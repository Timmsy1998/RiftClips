use crate::{
    config::{self, Settings},
    events::{Job, Tracker},
    league, media,
    obs::Obs,
};
use anyhow::{Context, Result};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};

pub enum Task {
    Configure(Settings),
    Test,
    Check,
    Quit,
}
pub enum Work {
    Trim(PathBuf, Job, Settings),
    Export(PathBuf, Settings),
    Scan(PathBuf),
}
pub enum Update {
    Notice(String),
    State(String),
    Library(Vec<media::Clip>),
    Rank(String),
}
pub struct Workers {
    pub tx: SyncSender<Task>,
    pub media: SyncSender<Work>,
    pub rx: Receiver<Update>,
    handles: Vec<thread::JoinHandle<()>>,
}
impl Workers {
    pub fn start(settings: Settings) -> Self {
        let (tx, rx) = mpsc::sync_channel(8);
        let (media, jobs) = mpsc::sync_channel(32);
        let (updates, inbox) = mpsc::channel();
        let mut handles = vec![];
        let ui = updates.clone();
        handles.push(thread::spawn(move || {
            while let Ok(job) = jobs.recv() {
                let result = process(job, &ui);
                if let Err(e) = result {
                    let _ = ui.send(Update::Notice(e.to_string()));
                }
            }
        }));
        let output = media.clone();
        let (rank_tx, rank_rx) = mpsc::sync_channel(8);
        let rank_ui = updates.clone();
        handles.push(thread::spawn(move || rank_loop(rank_rx, rank_ui)));
        handles.push(thread::spawn(move || {
            if let Err(err) = capture(settings, rx, output, &updates, rank_tx) {
                let _ = updates.send(Update::Notice(format!("Capture stopped. {err}")));
            }
        }));
        Self {
            tx,
            media,
            rx: inbox,
            handles,
        }
    }
    pub fn shutdown(self) {
        let _ = self.tx.send(Task::Quit);
        drop(self.media);
        for handle in self.handles.into_iter().rev() {
            if handle.join().is_err() {
                eprintln!("Worker failed")
            }
        }
    }
}
type Ui = mpsc::Sender<Update>;
fn process(job: Work, ui: &Ui) -> Result<()> {
    let root = match job {
        Work::Scan(root) => root,
        Work::Trim(raw, job, s) => {
            let clip = media::trim(&s, &raw, &job)
                .context("Trim failed. The original is in the OBS recording folder.")?;
            let _ = ui.send(Update::Notice(format!("Saved {}", job.title)));
            if s.auto_export
                && let Err(e) = media::export(&s, &clip)
            {
                let _ = ui.send(Update::Notice(e.to_string()));
            }
            s.library
        }
        Work::Export(src, s) => {
            let path = media::export(&s, &src)?;
            let result = arboard::Clipboard::new().and_then(|mut c| c.set().file_list(&[path]));
            let _ = ui.send(Update::Notice(
                if result.is_ok() {
                    "MP4 copied. Paste in Discord."
                } else {
                    "MP4 saved. Clipboard unavailable."
                }
                .into(),
            ));
            s.library
        }
    };
    let _ = ui.send(Update::Library(media::scan(&root)?));
    Ok(())
}

fn rank_loop(rx: Receiver<Settings>, ui: Ui) {
    let Ok(http) = league::client() else { return };
    let mut last = None;
    if let Ok(mut s) = rx.recv() {
        loop {
            let text = if s.rank {
                league::rank(&http, &s).unwrap_or_default()
            } else {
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
            match rx.recv_timeout(Duration::from_secs(10)) {
                Ok(new) => s = new,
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
    let path = Obs::connect(port)?.save()?;
    work.try_send(Work::Trim(path, job, s.clone()))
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

fn capture(
    mut s: Settings,
    rx: Receiver<Task>,
    work: SyncSender<Work>,
    ui: &Ui,
    rank: SyncSender<Settings>,
) -> Result<()> {
    let http = league::client()?;
    let mut tracker = Tracker::default();
    let mut owned = None;
    let mut ready = false;
    let mut checked = Instant::now();
    let mut last_seen = None;
    let mut launched = false;
    let mut test = None;
    let mut previous = String::new();
    rank.send(s.clone())?;
    loop {
        match rx.recv_timeout(Duration::from_millis(750)) {
            Ok(Task::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Task::Configure(next)) => {
                stop(&mut owned, ui);
                tracker = Tracker::default();
                last_seen = None;
                launched = false;
                ready = false;
                test = None;
                s = next;
                rank.send(s.clone())?;
            }
            Ok(Task::Check) => {
                let msg = match Obs::connect(s.port).and_then(|mut obs| obs.active()) {
                    Ok(true) => "Connected. Replay buffer running.".into(),
                    Ok(false) => "Connected. Replay buffer idle.".into(),
                    Err(e) => format!("OBS connection failed. {e}"),
                };
                let _ = ui.send(Update::Notice(msg));
            }
            Ok(Task::Test) => {
                if !s.ffmpeg.is_file() {
                    let _ = ui.send(Update::Notice("Save a valid FFmpeg path first.".into()));
                    continue;
                }
                test = Some(Instant::now() + Duration::from_secs(30));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        let champ = if s.automatic {
            league::live(&http)
                .ok()
                .and_then(|v| tracker.update(&v, &s, now))
        } else {
            None
        };
        if champ.is_some() {
            last_seen = Some(now)
        }
        if test.is_some_and(|t| now >= t) {
            test = None;
            let _ = ui.send(Update::Notice("Test timed out. Check OBS settings.".into()));
        }
        let playing = last_seen.is_some_and(|t| now.duration_since(t) < Duration::from_secs(15));
        let state = if playing || test.is_some() || !tracker.pending.is_empty() {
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
                    let err = format!("OBS unavailable. {e}");
                    if err != previous {
                        let _ = ui.send(Update::State(err.clone()));
                        previous = err;
                    }
                    tracker
                        .pending
                        .retain(|j| now <= j.due + Duration::from_secs(5));
                    continue;
                }
            }
            if test.take().is_some() {
                let mut job = Job::test();
                job.due = Instant::now() + Duration::from_secs(8);
                tracker.pending.push(job);
            }
            while let Some(i) = tracker.pending.iter().position(|j| j.due <= Instant::now()) {
                let job = tracker.pending.remove(i);
                if let Err(e) = save(s.port, job, &work, &s) {
                    ready = false;
                    let _ = ui.send(Update::Notice(format!("Save failed. {e}")));
                }
            }
            if ready {
                format!("{}  /  Buffer active", champ.as_deref().unwrap_or("OBS"))
            } else {
                "Reconnecting to OBS".into()
            }
        } else {
            stop(&mut owned, ui);
            ready = false;
            launched = false;
            tracker = Tracker::default();
            if s.automatic {
                "Waiting for League"
            } else {
                "Capture off"
            }
            .into()
        };
        if previous != state {
            let _ = ui.send(Update::State(state.clone()));
            previous = state;
        }
    }
    stop(&mut owned, ui);
    Ok(())
}
