use crate::{
    config::{self, Engine, Settings},
    events::{Job, Tracker},
    league, media,
    obs::Obs,
    rank::accounts,
    replay::{Health, Recorder, Snapshot},
    tft,
};
use anyhow::{Context, Result};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};

fn diagnostic_report(s: &Settings) -> serde_json::Value {
    serde_json::json!({
    "schema":1,"version":env!("CARGO_PKG_VERSION"),"engine":s.engine,
    "resolution":s.resolution,"fps":s.frame_rate.fps(),"quality":s.quality,
    "audio_inputs":s.audio_sources.len(),"full_match":s.full_match,
    "library_available":s.library.is_dir(),"ffmpeg_available":s.ffmpeg_executable().is_ok()
    })
}
#[test]
fn diagnostics_exclude_private_fields() {
    let mut s = Settings {
        library: "private-user".into(),
        ffmpeg: "private-file.exe".into(),
        obs: "private-token".into(),
        ..Default::default()
    };
    s.rules.insert(
        "private-event".into(),
        s.rules.values().next().unwrap().clone(),
    );
    let report = diagnostic_report(&s);
    assert_eq!(report.as_object().unwrap().len(), 10);
    assert!(!report.to_string().contains("private"));
}

pub enum Task {
    Configure(Box<Settings>),
    Retry,
    Test,
    Check,
    SetupObs,
    AddRank,
    Quit,
}
pub enum Source {
    Obs(PathBuf, Instant),
    Game(Snapshot),
}
pub enum Work {
    Summary(PathBuf, String, crate::events::Summary),
    Trim(Source, Job, Settings),
    Convert(PathBuf, Settings, media::Conversion),
    Export(PathBuf, Settings),
    Waveform(PathBuf, Settings, usize, f64, mpsc::Sender<Option<Vec<u8>>>),
    Recover(Settings),
    Probe(PathBuf, Settings, mpsc::Sender<Option<usize>>),
    Reel(
        PathBuf,
        Settings,
        Vec<media::highlights::Moment>,
        media::Markers,
    ),
    Cut(
        PathBuf,
        Settings,
        f64,
        f64,
        media::AudioEdit,
        media::Markers,
    ),
    Match {
        link: std::sync::Arc<std::sync::OnceLock<String>>,
        timeline: media::Timeline,
        raw: PathBuf,
        folder: String,
        title: String,
        settings: Settings,
    },
    Benchmark(Settings, mpsc::Sender<String>),
    Diagnostics(Settings),
    Favourite(PathBuf, PathBuf, PathBuf, String),
    Cleanup(PathBuf, Vec<media::Removal>),
    Remove(media::Removal),
    Space(PathBuf, SyncSender<Option<u64>>),
    Scan(PathBuf),
    Refresh(PathBuf, Option<(PathBuf, u32, bool)>),
}
pub enum Update {
    CoachVideo(String, String),
    Notice(String),
    State(String, bool),
    Session { totals: String, recap: String },
    Points(String),
    Accounts(accounts::Snapshot),
    Library(Vec<media::Clip>),
    ScanFailed(String),
    Exported,
    Rank(String),
    Overlay(bool),
}
mod exports;
pub struct Workers {
    pub health: Receiver<Health>,
    pub pending: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub tx: SyncSender<Task>,
    rank: SyncSender<RankMessage>,
    pub media: SyncSender<Work>,
    pub editor: SyncSender<Work>,
    pub rx: Receiver<Update>,
    handles: Vec<thread::JoinHandle<()>>,
    stop_recaps: mpsc::Sender<()>,
}
impl Workers {
    pub fn start(settings: Settings, coach: crate::coach::Feed) -> Self {
        let (tx, rx) = mpsc::sync_channel(8);
        let (media, jobs) = mpsc::sync_channel(32);
        let (updates, inbox) = mpsc::channel();
        let (exports, encoder) = exports::start(updates.clone());
        let pending = exports.pending.clone();
        let mut handles = vec![encoder];
        let (output, saves) = mpsc::sync_channel(8);
        let (editor, edits) = mpsc::sync_channel(8);
        // Only the library lane publishes snapshots or performs retention cleanup.
        // Join in reverse producer order so every accepted recording can drain.
        for (jobs, library) in [
            (jobs, None),
            (edits, Some(media.clone())),
            (saves, Some(media.clone())),
        ] {
            let exports = exports.clone();
            let ui = updates.clone();
            handles.push(thread::spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let result = process(job, &ui, &exports, library.as_ref());
                    if let Err(e) = result {
                        let _ = ui.send(Update::Notice(e.to_string()));
                    }
                }
            }));
        }
        let (rank_tx, rank_rx) = mpsc::sync_channel(8);
        let (stop_recaps, stop) = mpsc::channel();
        let recap_ui = updates.clone();
        let refresh = media.clone();
        handles.push(thread::spawn(move || {
            loop {
                let result = Settings::load().and_then(|s| {
                    if media::recaps::generate(&s, jiff::Zoned::now().date())? {
                        let _ = recap_ui.send(Update::Notice(
                            "Gameplay recap saved in Compilations".into(),
                        ));
                        let _ = refresh.try_send(Work::Scan(s.library));
                    }
                    Ok::<_, anyhow::Error>(())
                });
                if result.is_err() {
                    let _ = recap_ui.send(Update::Notice(
                        "Could not check or save gameplay recap. Retrying in an hour.".into(),
                    ));
                }
                if !matches!(
                    stop.recv_timeout(Duration::from_secs(3600)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    break;
                }
            }
        }));
        let (sample, health) = mpsc::sync_channel(1);
        let rank = rank_tx.clone();
        let rank_ui = updates.clone();
        handles.push(thread::spawn(move || rank_loop(rank_rx, rank_ui)));
        handles.push(thread::spawn(move || {
            if let Err(err) = capture(settings, rx, output, &updates, rank_tx, sample, coach) {
                let _ = updates.send(Update::State(format!("Capture stopped. {err}"), false));
            }
        }));
        Self {
            tx,
            rank,
            media,
            editor,
            pending,
            health,
            rx: inbox,
            stop_recaps,
            handles,
        }
    }
    pub fn account(&self, action: accounts::Action) -> bool {
        self.rank.try_send(RankMessage::Account(action)).is_ok()
    }
    pub fn shutdown(self) {
        drop(self.rank);
        drop(self.stop_recaps);
        let _ = self.tx.send(Task::Quit);
        drop(self.media);
        drop(self.editor);
        for handle in self.handles.into_iter().rev() {
            if handle.join().is_err() {
                eprintln!("Worker failed")
            }
        }
    }
}
type Ui = mpsc::Sender<Update>;
fn cleanup(items: Vec<media::Removal>, ui: &Ui) {
    let total = items.len();
    if total == 0 {
        return;
    }
    let mut removed = 0;
    for item in items {
        if item.execute().is_err() {
            break;
        }
        removed += 1;
    }
    let msg = if removed == total {
        format!("Deleted {total} recordings")
    } else {
        format!("Cleanup stopped after {removed} of {total}. Check locked or changed files.")
    };
    let _ = ui.send(Update::Notice(msg));
}
fn process(
    job: Work,
    ui: &Ui,
    exports: &exports::Queue,
    library: Option<&SyncSender<Work>>,
) -> Result<()> {
    let mut saved = None;
    let root = match job {
        Work::Benchmark(s, reply) => {
            let result = crate::encoder::benchmark(&s)
                .unwrap_or_else(|_| "Benchmark failed. Check the saved FFmpeg path.".into());
            let _ = reply.send(result);
            return Ok(());
        }
        Work::Diagnostics(s) => {
            let dir = config::data().join("Diagnostics");
            let save = || -> Result<PathBuf> {
                std::fs::create_dir_all(&dir)?;
                let mut file = tempfile::Builder::new()
                    .prefix("riftclips-")
                    .suffix(".json")
                    .tempfile_in(dir)?;
                serde_json::to_writer_pretty(&mut file, &diagnostic_report(&s))?;
                file.as_file().sync_all()?;
                Ok(file.keep()?.1)
            };
            let file = save().context("Cannot save diagnostic report")?;
            media::open_folder(&file)
                .context("Report saved in Diagnostics. Cannot open folder.")?;
            let _ = ui.send(Update::Notice("Diagnostic report saved locally".into()));
            return Ok(());
        }
        Work::Favourite(root, file, path, old) => {
            media::annotation::toggle(&file, &path, &old)
                .context("Cannot update favourite. Refresh the library.")?;
            root
        }
        Work::Cleanup(root, items) => {
            cleanup(items, ui);
            root
        }
        Work::Remove(request) => {
            let root = request
                .execute()
                .context("Cannot delete. Close the video and refresh the library.")?;
            let _ = ui.send(Update::Notice("Recording deleted".into()));
            root
        }
        Work::Space(root, response) => {
            let free = if crate::config::local(&root) {
                media::space::available(&root).ok()
            } else {
                None
            };
            let _ = response.try_send(free);
            return Ok(());
        }
        Work::Scan(root) => root,
        Work::Refresh(root, item) => {
            saved = item;
            root
        }
        Work::Waveform(file, s, track, start, reply) => {
            let _ = reply.send(media::waveform(&s, &file, track, start).ok());
            return Ok(());
        }
        Work::Recover(s) => {
            let report = media::recovery::recover(&s)
                .context("Cannot scan the library for interrupted recordings")?;
            let _ = ui.send(Update::Notice(report));
            s.library
        }
        Work::Probe(file, s, reply) => {
            let _ = reply.send(media::tracks(&s, &file).ok());
            return Ok(());
        }
        Work::Reel(file, s, picks, markers) => {
            let path = media::highlights::reel(&s, &file, &picks)
                .context("Cannot render highlights. Check the source video and free space.")?;
            let msg = if markers.save(&path).is_ok() {
                "Highlight reel saved to Clips"
            } else {
                "Reel saved without event markers"
            };
            let _ = ui.send(Update::Notice(msg.into()));
            s.library
        }
        Work::Cut(file, s, start, end, audio, events) => {
            let path = media::cut(&s, &file, start, end, audio)
                .context("Cannot save selection. Check the recording and FFmpeg.")?;
            let msg = if events.save(&path).is_ok() {
                "Selection saved to Clips"
            } else {
                "Selection saved without event markers"
            };
            let _ = ui.send(Update::Notice(msg.into()));
            s.library
        }
        Work::Match {
            link,
            timeline,
            raw,
            folder,
            title,
            settings,
        } => {
            let path = media::finish_match(&settings, &raw, &folder, &title)?;
            if let Some(id) = link.get().filter(|id| !id.is_empty())
                && let Ok(key) = media::marker_key(&path)
            {
                let _ = ui.send(Update::CoachVideo(id.clone(), key));
            }
            let msg = if media::save_markers(&path, &timeline).is_err() {
                "Match saved without event markers"
            } else {
                "Full match saved"
            };
            let _ = ui.send(Update::Notice(msg.into()));
            saved = Some((path, settings.limit_gb, settings.auto_clean));
            settings.library
        }
        Work::Summary(root, folder, summary) => {
            summary
                .save(&root, &folder)
                .context("Could not save match summary")?;
            root
        }
        Work::Trim(raw, job, s) => {
            let events = match &raw {
                Source::Obs(_, end) => media::Markers::from_end(&job.events, *end),
                Source::Game(snapshot) => media::Markers::from_start(&job.events, snapshot.start),
            };
            let clip = match raw {
                Source::Obs(path, _) => media::trim(&s, &path, &job)
                    .context("Trim failed. The original is in the OBS recording folder.")?,
                Source::Game(snapshot) => media::save_replay(&s, snapshot, &job)
                    .context("Cannot save game replay. Check FFmpeg and free space.")?,
            };
            let msg = if events.save(&clip).is_ok() {
                format!("Saved {}", job.title)
            } else {
                format!("Saved {} without event markers", job.title)
            };
            let _ = ui.send(Update::Notice(msg));
            if s.auto_export
                && let Err(e) = exports.push(clip.clone(), s.clone(), false)
            {
                let _ = ui.send(Update::Notice(e.to_string()));
            }
            saved = Some((clip, s.limit_gb, s.auto_clean));
            s.library
        }
        Work::Convert(src, s, mode) => {
            exports.convert(src, s, mode)?;
            return Ok(());
        }
        Work::Export(src, s) => {
            exports.push(src, s, true)?;
            return Ok(());
        }
    };
    if let Some(tx) = library {
        return tx
            .send(Work::Refresh(root, saved))
            .map_err(|_| anyhow::anyhow!("Library worker unavailable"));
    }
    if let Some((path, limit, enabled)) = saved {
        if media::annotation::register(&path).is_err() {
            let _ = ui.send(Update::Notice(
                "Saved video excluded from automatic cleanup".into(),
            ));
        } else if enabled
            && limit > 0
            && Settings::load()
                .is_ok_and(|s| s.library == root && s.auto_clean && s.limit_gb == limit)
        {
            let clips = media::scan(&root)?;
            let items = media::plan(&root, &clips, u64::from(limit) * 1_000_000_000, Some(&path));
            if items.is_empty() {
                let _ = ui.send(Update::Library(clips));
                return Ok(());
            }
            cleanup(items, ui);
        }
    }
    let _ = ui.send(match media::scan(&root) {
        Ok(clips) => Update::Library(clips),
        Err(err) => Update::ScanFailed(format!("Library scan failed. {err}")),
    });
    Ok(())
}

#[test]
fn producer_forwards_refresh_without_scanning() -> Result<()> {
    let (ui, updates) = mpsc::channel();
    let (queue, handle) = exports::start(ui.clone());
    let (library, rx) = mpsc::sync_channel(1);
    let dir = tempfile::tempdir()?;
    process(Work::Scan(dir.path().into()), &ui, &queue, Some(&library))?;
    assert!(updates.try_recv().is_err());
    let refresh = rx.try_recv()?;
    assert!(matches!(refresh, Work::Refresh(_, None)));
    process(refresh, &ui, &queue, None)?;
    assert!(matches!(updates.try_recv()?, Update::Library(_)));
    drop(queue);
    handle.join().unwrap();
    Ok(())
}

enum RankMessage {
    Configure(Box<RankConfig>),
    Account(accounts::Action),
}
type RankConfig = (Settings, Option<std::sync::Arc<tempfile::TempDir>>);

fn configure_rank(
    s: &Settings,
    tx: &SyncSender<RankMessage>,
) -> Result<Option<std::sync::Arc<tempfile::TempDir>>> {
    let mut settings = s.clone();
    if s.other_game() {
        settings.rank = false;
    }
    let dir = if settings.rank && s.engine != Engine::Obs {
        let dir = tempfile::tempdir()?;
        crate::overlay::card::publish(&dir.path().join("rank.png"), &serde_json::Value::Null)?;
        Some(std::sync::Arc::new(dir))
    } else {
        None
    };
    tx.send(RankMessage::Configure(Box::new((settings, dir.clone()))))?;
    Ok(dir)
}

fn rank_loop(rx: Receiver<RankMessage>, ui: Ui) {
    let Ok(http) = league::client() else { return };
    let mut last = None;
    let mut points = crate::rank::Points::default();
    let mut previous_points = String::new();
    let mut feed = crate::rank::Feed::default();
    let mut server = None;
    let mut rendered = None;
    // Account controls only become available after this initial snapshot.
    if let Ok(RankMessage::Configure(initial)) = rx.recv() {
        let (mut s, mut dir) = *initial;
        let mut history = accounts::History::load();
        let _ = ui.send(Update::Accounts(history.snapshot()));
        let mut action = None;
        loop {
            let poll_lp = s.track_lp && !s.other_game();
            let change = if poll_lp {
                points.read(|path| league::lcu(&http, &s, path).unwrap_or_default())
            } else {
                // Preserve the session baseline when temporarily switching games.
                if !s.track_lp {
                    points = crate::rank::Points::default();
                }
                String::new()
            };
            if history.poll(
                if poll_lp {
                    points.observation.as_ref()
                } else {
                    None
                },
                action.take(),
                |id| league::profile_icon(&http, &s, id).ok(),
            ) {
                let _ = ui.send(Update::Accounts(history.snapshot()));
            }
            if previous_points != change {
                let _ = ui.send(Update::Points(change.clone()));
                previous_points = change;
            }
            let text = if s.rank {
                if server.is_none() {
                    match crate::overlay::Server::start(17846) {
                        Ok(listener) => {
                            server = Some(listener);
                            let _ = ui.send(Update::Overlay(true));
                        }
                        Err(_) => {
                            let _ = ui.send(Update::Notice(
                                "Rank browser preview unavailable. Check port 17846.".into(),
                            ));
                        }
                    }
                }
                let mut pending = None;
                let (data, text) = feed.read(
                    |path| {
                        if pending.is_none() {
                            let next = rx.try_recv();
                            if !matches!(next, Err(mpsc::TryRecvError::Empty)) {
                                pending = Some(next);
                            }
                        }
                        if pending.is_some() {
                            return serde_json::Value::Null;
                        }
                        league::rank_data(&http, &s, path).unwrap_or_default()
                    },
                    s.rank_avg,
                );
                if let Some(next) = pending {
                    if let Ok(next) = next {
                        match next {
                            RankMessage::Configure(settings) => (s, dir) = *settings,
                            RankMessage::Account(cmd) => action = Some(cmd),
                        }
                        continue;
                    }
                    let _ = config::write("rank.txt", b"");
                    return;
                }
                if let Some(dir) = &dir {
                    let key = (dir.path().join("rank.png"), data.clone());
                    if rendered.as_ref() != Some(&key) {
                        match crate::overlay::card::publish(&key.0, &data) {
                            Ok(()) => rendered = Some(key),
                            Err(_) => {
                                let _ =
                                    ui.send(Update::Notice("Cannot update rank in clips".into()));
                            }
                        }
                    }
                }
                if let Some(listener) = &server {
                    *listener.data.lock().unwrap() = data.to_string();
                }
                text
            } else {
                if server.take().is_some() {
                    let _ = ui.send(Update::Overlay(false));
                }
                feed = crate::rank::Feed::default();
                String::new()
            };
            if last.as_ref() != Some(&text) {
                if config::write("rank.txt", text.as_bytes()).is_ok() {
                    let _ = ui.send(Update::Rank(text.clone()));
                    last = Some(text);
                } else {
                    let _ = ui.send(Update::Notice("Cannot write rank.txt".into()));
                }
            }
            let next = if s.rank || poll_lp {
                rx.recv_timeout(Duration::from_secs(10))
            } else {
                rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            };
            match next {
                Ok(RankMessage::Configure(new)) => (s, dir) = *new,
                Ok(RankMessage::Account(cmd)) => action = Some(cmd),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => {
                    if s.rank {
                        let _ = config::write("rank.txt", b"");
                    }
                    return;
                }
            }
        }
    }
}

fn save(port: u16, job: Job, work: &SyncSender<Work>, s: &Settings) -> Result<()> {
    let mut obs = Obs::connect(port)?;
    let end = Instant::now();
    let path = obs.save()?;
    work.try_send(Work::Trim(Source::Obs(path, end), job, s.clone()))
        .map_err(|_| anyhow::anyhow!("Queue full. Replay kept in OBS folder."))
}
fn stop(owned: &mut Option<Obs>, ui: &Ui) {
    if let Some(mut obs) = owned.take()
        && obs.stop().is_err()
    {
        let _ = ui.send(Update::Notice(
            "Check OBS. Could not stop replay buffer.".into(),
        ));
    }
}

struct TestRequest {
    deadline: Instant,
    folder: Option<String>,
}

fn queue_clip(work: &SyncSender<Work>, s: &Settings, job: Job, data: Snapshot) -> Result<()> {
    work.try_send(Work::Trim(Source::Game(data), job, s.clone()))
        .map_err(|_| anyhow::anyhow!("Media queue full"))
}

fn save_tft(
    outcome: tft::Outcome,
    tracker: &mut Tracker,
    rec: &mut Recorder,
    result: &mut Option<tft::Pending>,
    work: &SyncSender<Work>,
    s: &Settings,
    closing: bool,
) -> Result<()> {
    let at = if outcome == tft::Outcome::Live {
        Some(Instant::now())
    } else {
        tracker.tft.banner_time()
    };
    let job = tracker.highlight(
        match outcome {
            tft::Outcome::Banner(name) => name,
            _ => "TFT match end",
        },
        at,
    );
    rec.mark(&mut tracker.markers);
    // Only a new live event still needs post-roll. OCR already waited five seconds.
    if outcome == tft::Outcome::Live && !closing {
        tracker.pending.push(job);
        return Ok(());
    }
    let data = rec.snapshot(job.length)?;
    if let tft::Outcome::Check(id, fallback) = outcome {
        anyhow::ensure!(result.is_none(), "Waiting for previous TFT result");
        *result = Some(tft::Pending::new(id, fallback, job, data));
        return Ok(());
    }
    queue_clip(work, s, job, data)
}

fn game_capture(
    badge: Option<&tempfile::TempDir>,
    recorder: &mut Option<Recorder>,
    tracker: &mut Tracker,
    test: &mut Option<TestRequest>,
    work: &SyncSender<Work>,
    s: &Settings,
    ui: &Ui,
) -> Result<bool> {
    let folder = tracker.folder();
    if recorder.as_ref().is_some_and(|r| r.folder != folder) {
        *recorder = None;
    }
    let rec = match recorder {
        Some(r) => r,
        None => recorder.insert(Recorder::start(
            s,
            badge.map(|dir| dir.path().join("rank.png")).as_deref(),
            folder,
            work,
            ui,
        )?),
    };
    if let Some(detector) = &rec.detector {
        for event in detector.events.try_iter() {
            if !s.tft_events() || tracker.tft.banner(event, Instant::now()) {
                tracker.banner(event);
            }
        }
        if detector.stopped() {
            rec.detector = None;
            let _ = ui.send(Update::Notice(
                "OCR stopped. Check Windows English OCR and FFmpeg.".into(),
            ));
        }
    }
    rec.mark(&mut tracker.markers);
    let status = rec.ready();
    if matches!(status, Ok(false)) {
        return Ok(false);
    }
    for i in rec.audio_warnings.try_iter() {
        rec.audio_warning = true;
        let _ = ui.send(Update::Notice(format!(
            "Audio source {} unavailable. Game audio continues.",
            i + 1
        )));
    }
    if status.is_ok()
        && let Some(request) = test.take()
    {
        tracker
            .pending
            .push(Job::test(request.folder, "Game capture"));
    }
    // Save partial tails when the game closes before post-roll completes.
    while let Some(i) = tracker
        .pending
        .iter()
        .position(|j| status.is_err() || j.due <= Instant::now())
    {
        let job = tracker.take_job(i);
        let result = rec
            .snapshot(job.length)
            .and_then(|data| queue_clip(work, s, job, data));
        if let Err(err) = result {
            let _ = ui.send(Update::Notice(format!("Save failed. {err}")));
        }
    }
    status
}

#[derive(Default)]
struct Recovery {
    failures: u32,
    until: Option<Instant>,
}

impl Recovery {
    fn failed(&mut self, now: Instant, reason: &str) -> String {
        self.failures = self.failures.saturating_add(1);
        let seconds = (1u64 << self.failures.min(5)).min(30);
        self.until = Some(now + Duration::from_secs(seconds));
        format!(
            "{reason}. Retrying in {seconds}s (attempt {}).",
            self.failures
        )
    }
    fn waiting(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now < until)
    }
    fn healthy(&mut self, ui: &Ui) {
        if self.failures != 0 {
            let _ = ui.send(Update::Notice(
                "Capture restored. Footage during the interruption may be missing.".into(),
            ));
            *self = Self::default();
        }
    }
}

#[test]
fn recovery_backs_off_and_announces_once() {
    let mut r = Recovery::default();
    let now = Instant::now();
    for delay in [2, 4, 8, 16, 30, 30] {
        r.failed(now, "Offline");
        assert!(r.waiting(now + Duration::from_secs(delay - 1)));
        assert!(!r.waiting(now + Duration::from_secs(delay)));
    }
    let (tx, rx) = mpsc::channel();
    r.healthy(&tx);
    r.healthy(&tx);
    assert_eq!(rx.try_iter().count(), 1);
    assert!(!r.waiting(now));
    assert_eq!(r.failures, 0);
}

fn resolve_game(
    game: crate::banners::Game,
    stats: impl FnOnce() -> Option<serde_json::Value>,
) -> Option<crate::banners::Game> {
    use crate::banners::Game;
    if game != Game::League {
        return Some(game);
    }
    let data = stats()?;
    match data["gameMode"].as_str()?.trim() {
        "" => None,
        "TFT" => Some(Game::Tft),
        _ => Some(Game::League),
    }
}

#[test]
fn auto_detection_resolves_shared_window_and_respects_settings() {
    use crate::banners::Game::*;
    assert!(resolve_game(League, || None).is_none());
    assert!(resolve_game(League, || Some(serde_json::json!({"gameMode":"TFT"}))) == Some(Tft));
    assert!(
        resolve_game(League, || Some(serde_json::json!({"gameMode":"CLASSIC"}))) == Some(League)
    );
    assert!(resolve_game(Siege, || panic!("unexpected Riot lookup")) == Some(Siege));
    let mut s = Settings {
        engine: Engine::Lightweight,
        game: Siege,
        ..Settings::default()
    };
    assert!(!s.detecting() && !s.capture_enabled());
    s.auto_detect = true;
    assert!(s.detecting() && s.capture_enabled() && !s.events_enabled());
    s.engine = Engine::Obs;
    assert!(!s.detecting());
}

fn capture(
    mut s: Settings,
    rx: Receiver<Task>,
    work: SyncSender<Work>,
    ui: &Ui,
    rank: SyncSender<RankMessage>,
    sample: SyncSender<Health>,
    coach: crate::coach::Feed,
) -> Result<()> {
    let http = league::client()?;
    let mut tracker = Tracker::default();
    let mut session = crate::events::Session::default();
    let mut finish = |tracker: &mut Tracker, s: &Settings| {
        if let Some(game) = tracker.summary
            && let Some(totals) = session.add(game)
        {
            let group = tracker.folder().replace('/', "-");
            let details = crate::catalog::Details::parse(&group, "");
            let recap = format!(
                "{}    {}    {}",
                details.match_name,
                details.queue,
                game.label()
            );
            let totals = format!("{totals}   {}", session.highlights());
            let _ = ui.send(Update::Session { totals, recap });
        }
        if let Some(summary) = tracker.summary.take()
            && work
                .try_send(Work::Summary(
                    s.library.clone(),
                    tracker.folder().to_owned(),
                    summary,
                ))
                .is_err()
        {
            let _ = ui.send(Update::Notice(
                "Media queue busy. Match summary could not be saved.".into(),
            ));
        }
    };
    let mut owned = None;
    let mut recorder = None;
    let mut result = None;
    let mut recovery = Recovery::default();
    let mut ready = false;
    let mut checked = Instant::now();
    let mut feed_missing = false;
    let mut last_seen: Option<Instant> = None;
    let mut launched = false;
    let mut test = None;
    let mut previous = String::new();
    let mut presence = crate::audio::Presence::default();
    let mut badge = configure_rank(&s, &rank)?;
    loop {
        match rx.recv_timeout(Duration::from_millis(750)) {
            Ok(Task::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Task::Configure(next)) => {
                stop(&mut owned, ui);
                recorder = None;
                result = None;
                recovery = Recovery::default();
                finish(&mut tracker, &s);
                tracker = Tracker::default();
                last_seen = None;
                launched = false;
                ready = false;
                test = None;
                s = *next;
                badge = configure_rank(&s, &rank)?;
            }
            Ok(task @ (Task::SetupObs | Task::AddRank)) => {
                let msg = if owned.is_some()
                    || recorder.is_some()
                    || test.is_some()
                    || !tracker.pending.is_empty()
                    || last_seen.is_some_and(|t| t.elapsed() < Duration::from_secs(15))
                {
                    "Wait until capture is idle before changing OBS.".to_owned()
                } else {
                    let result = Obs::connect(s.port).and_then(|mut obs| match task {
                        Task::AddRank if s.rank => obs.add_rank(),
                        Task::SetupObs if s.engine == Engine::Obs => obs.setup(s.rank),
                        _ => anyhow::bail!("Save settings first."),
                    });
                    match result {
                        Ok(message) => message.into(),
                        Err(error) => format!("OBS setup stopped. {error}"),
                    }
                };
                let _ = ui.send(Update::Notice(msg));
            }
            Ok(Task::Check) => {
                let msg = match Obs::connect(s.port).and_then(|mut obs| obs.active()) {
                    Ok(true) => "Connected. Replay buffer running.".into(),
                    Ok(false) => "Connected. Replay buffer idle.".into(),
                    Err(e) => format!("OBS connection failed. {e}"),
                };
                let _ = ui.send(Update::Notice(msg));
            }
            Ok(Task::Retry) => recovery.until = None,
            Ok(Task::Test) => {
                recovery.until = None;
                if !s.ffmpeg.is_file() {
                    let _ = ui.send(Update::Notice("Save a valid FFmpeg path first.".into()));
                    continue;
                }
                test = Some(TestRequest {
                    deadline: Instant::now() + Duration::from_secs(30),
                    folder: None,
                });
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        if let Some((job, data)) = tft::Pending::resolve(&mut result, &http, &s, now)
            && queue_clip(&work, &s, job, data).is_err()
        {
            let _ = ui.send(Update::Notice(
                "Media queue full. TFT highlight could not be saved.".into(),
            ));
        }
        if test.as_ref().is_some_and(|t| now >= t.deadline) {
            test = None;
            let _ = ui.send(Update::Notice(
                "Test timed out. Check capture settings.".into(),
            ));
        }
        // Keep the runtime choice through post-roll, recovery and the usual
        // disconnect grace period. Never overwrite the saved manual choice.
        if s.detecting() && last_seen.is_none() && recorder.is_none() && tracker.pending.is_empty()
        {
            let enabled = s.capture_enabled() || test.is_some();
            let game = enabled
                .then(crate::audio::detect_game)
                .flatten()
                .and_then(|g| resolve_game(g, || league::game_stats(&http).ok()));
            let Some(game) = game else {
                let waiting = if enabled {
                    "Waiting for one supported game and its mode"
                } else {
                    "No events selected"
                };
                if previous != waiting {
                    previous = waiting.to_owned();
                    let _ = ui.send(Update::State(previous.clone(), false));
                }
                continue;
            };
            if s.game != game {
                s.game = game;
                recovery = Recovery::default();
                badge = configure_rank(&s, &rank)?;
            }
        }
        let other = s.other_game();
        let live = if other {
            None
        } else {
            league::live(&http).ok()
        };
        let champ = if other {
            ((s.record_match() || s.events_enabled() || test.is_some())
                && presence.available(s.game))
            .then(|| tracker.window(s.game.label()))
        } else {
            live.as_ref()
                .and_then(|v| tracker.update(v, &s, now, || league::queue(&http, &s).ok()))
        };
        if !other && last_seen.is_some() && feed_missing != champ.is_none() {
            feed_missing = champ.is_none();
            let _=ui.send(Update::Notice(if feed_missing {
                "League data interrupted. Retrying for 15 seconds. Check the client version if this persists."
            }else{"League data restored."}.into()));
        } else if other || last_seen.is_none() {
            feed_missing = false;
        }
        if champ.is_none()
            && let Some(request) = &mut test
            && request.folder.is_none()
        {
            request.folder = live
                .as_ref()
                .and_then(|v| crate::events::test_folder(v, &s, || league::queue(&http, &s).ok()));
        }
        if let Some(v) = live {
            coach.send(v, recorder.as_ref(), now);
        }
        if champ.is_some() {
            last_seen = Some(now);
            if let Some(request) = &mut test {
                request.folder = Some(tracker.folder().to_owned());
            }
        }
        let playing = last_seen.is_some_and(|t| now.duration_since(t) < Duration::from_secs(15));
        if !playing && test.is_none() && tracker.pending.is_empty() {
            last_seen = None;
            finish(&mut tracker, &s);
            tracker = Tracker::default();
        }
        if s.tft_events() && champ.is_some() {
            tracker.tft.poll(&http, &s, now);
        }
        let automatic = s.events_enabled() && !tracker.tft.other_mode();
        let active = (playing && (s.record_match() || automatic))
            || test.is_some()
            || !tracker.pending.is_empty();
        let state = if active && s.engine != Engine::Obs {
            // Events from a gap cannot be recovered by the next encoder.
            if recorder.is_none() && !tracker.pending.is_empty() {
                tracker.pending.clear();
                let _ = ui.send(Update::Notice(
                    "Skipped an event while game capture was unavailable.".into(),
                ));
            }
            if recovery.waiting(now) {
                continue;
            }
            let status = game_capture(
                badge.as_deref(),
                &mut recorder,
                &mut tracker,
                &mut test,
                &work,
                &s,
                ui,
            );
            let closing = champ.is_none() || status.is_err();
            if s.tft_events()
                && let Some(rec) = recorder.as_mut()
                && let Some(outcome) = tracker.tft.outcome(closing, Instant::now())
                && let Err(err) =
                    save_tft(outcome, &mut tracker, rec, &mut result, &work, &s, closing)
            {
                let _ = ui.send(Update::Notice(format!("Save failed. {err}")));
            }
            match status {
                Ok(true) => {
                    if let Some(health) = recorder
                        .as_ref()
                        .and_then(|r| r.health(tracker.pending.len()))
                    {
                        let _ = sample.try_send(health);
                    }
                    recovery.healthy(ui);
                    format!("{}  /  Buffer active", champ.as_deref().unwrap_or("Game"))
                }
                Ok(false) => "Starting game capture".into(),
                Err(err) => {
                    recorder = None;

                    if test.take().is_some() {
                        let _ = ui.send(Update::Notice(format!("Test failed. {err}")));
                    }
                    if !tracker.pending.is_empty() {
                        tracker.pending.clear();
                        let _ = ui.send(Update::Notice(
                            "Game capture unavailable. Pending clips could not be saved.".into(),
                        ));
                    }
                    recovery.failed(Instant::now(), &err.to_string())
                }
            }
        } else if active {
            if recovery.waiting(now) {
                tracker
                    .pending
                    .retain(|j| now <= j.due + Duration::from_secs(5));
                continue;
            }
            if ready && checked.elapsed() >= Duration::from_secs(5) {
                checked = now;
                ready = match &mut owned {
                    Some(obs) => obs.active(),
                    None => Obs::connect(s.port).and_then(|mut obs| obs.active()),
                }
                .unwrap_or(false);
                if !ready {
                    stop(&mut owned, ui);
                }
            }
            if !ready {
                checked = now;
                let result = (|| -> Result<()> {
                    let mut obs = match Obs::connect(s.port) {
                        Ok(o) => o,
                        Err(e) => {
                            if !launched
                                && e.downcast_ref::<std::io::Error>().is_some_and(|e| {
                                    e.kind() == std::io::ErrorKind::ConnectionRefused
                                })
                            {
                                launched = true;
                                media::start_obs(&s)?;
                            }
                            return Err(e);
                        }
                    };
                    if !obs.active()? {
                        obs.start()?;
                        owned = Some(obs);
                    }
                    Ok(())
                })();
                ready = result.is_ok();
                if let Err(e) = result {
                    let err = recovery.failed(Instant::now(), &format!("OBS unavailable. {e}"));
                    if err != previous {
                        let _ = ui.send(Update::State(err.clone(), true));
                        previous = err;
                    }
                    tracker
                        .pending
                        .retain(|j| now <= j.due + Duration::from_secs(5));
                    continue;
                }
            }
            if let Some(request) = test.take() {
                tracker.pending.push(Job::test(request.folder, "OBS"));
            }
            while let Some(i) = tracker.pending.iter().position(|j| j.due <= Instant::now()) {
                let job = tracker.take_job(i);
                if let Err(e) = save(s.port, job, &work, &s) {
                    ready = false;
                    let _ = ui.send(Update::Notice(format!("Save failed. {e}")));
                }
            }
            if ready {
                recovery.healthy(ui);
                format!("{}  /  Buffer active", champ.as_deref().unwrap_or("OBS"))
            } else {
                "Reconnecting to OBS".into()
            }
        } else {
            recovery = Recovery::default();
            stop(&mut owned, ui);
            recorder = None;
            ready = false;
            launched = false;
            if tracker.tft.other_mode() {
                "Waiting for TFT. A different League mode is running.".into()
            } else if s.detecting() && !s.events_enabled() && !s.record_match() {
                format!("{} detected / Capture disabled", s.game.label())
            } else if other && (s.events_enabled() || s.record_match()) {
                format!("Waiting for {}", s.game.label())
            } else if s.events_enabled() || s.record_match() {
                "Waiting for League".to_owned()
            } else {
                "No events selected".into()
            }
        };
        if previous != state {
            let _ = ui.send(Update::State(
                state.clone(),
                recovery.waiting(Instant::now()),
            ));
            previous = state;
        }
    }
    finish(&mut tracker, &s);
    stop(&mut owned, ui);
    Ok(())
}
