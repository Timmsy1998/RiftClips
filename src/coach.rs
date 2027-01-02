//! Only the collector can turn a live snapshot into a completed match.
//! The UI receives immutable, confirmed history. Recording never waits for it.
pub mod analysis;
pub mod evidence;
pub mod knowledge;
pub mod model;
mod runtime;
#[cfg(test)]
pub(crate) mod tests;

use crate::{
    config::{self, Settings},
    league,
};
use evidence::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::Read,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

const PREFS: &str = "coach-settings.json";
const HISTORY: &str = "coach-history-v1.json";
const CACHE: &str = "coach-sources-v1.json";
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub enabled: bool,
    pub online: bool,
    pub limit: usize,
    pub ai: bool,
    pub vulkan: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: true,
            online: false,
            limit: 5,
            ai: true,
            vulkan: false,
        }
    }
}
fn read<T: for<'a> Deserialize<'a> + Default>(file: &str, max: u64) -> anyhow::Result<T> {
    let input = match std::fs::File::open(config::data().join(file)) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(e) => return Err(e.into()),
    };
    anyhow::ensure!(input.metadata()?.len() <= max);
    Ok(serde_json::from_reader(input.take(max))?)
}
fn write<T: Serialize>(file: &str, data: &T) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec(data)?;
    anyhow::ensure!(bytes.len() <= 64 * 1024 * 1024);
    config::write(file, &bytes)
}
// Keep cancellation responsive even when a server stalls before sending headers.
fn interruptible<T>(
    stop: &impl Fn() -> bool,
    transfer: impl Future<Output = anyhow::Result<T>>,
) -> anyhow::Result<T> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut transfer = std::pin::pin!(transfer);
        loop {
            anyhow::ensure!(!stop());
            if let Ok(result) =
                tokio::time::timeout(Duration::from_millis(150), &mut transfer).await
            {
                return result;
            }
        }
    })
}

struct Frame {
    value: Value,
    video: Option<(String, f64)>,
    time: Instant,
    epoch: u64,
}
#[derive(Clone)]
pub struct Feed {
    tx: SyncSender<Frame>,
    enabled: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
    busy: Arc<AtomicBool>,
}
impl Feed {
    pub fn send(&self, value: Value, recorder: Option<&crate::replay::Recorder>, time: Instant) {
        let epoch = self.epoch.load(Ordering::Acquire);
        if self.enabled.load(Ordering::Acquire) {
            self.busy.store(true, Ordering::Release);
            let _ = self.tx.try_send(Frame {
                value,
                video: recorder.and_then(|r| r.coaching_offset(time)),
                time,
                epoch,
            });
        }
    }
}
#[derive(Default)]
pub struct View {
    pub games: Vec<Arc<Match>>,
    pub sources: knowledge::Cache,
    pub videos: Vec<(String, String)>,
    pub choice: Option<(u64, model::Choice)>,
    pub status: &'static str,
    pub error: &'static str,
    pub working: bool,
    pub installed: bool,
    pub runtime: bool,
    pub partial: bool,
}
#[derive(Clone, Copy)]
pub enum Job {
    Review(u64),
    Download,
    Remove,
    Refresh(u64),
    Import(u64),
}
enum Action {
    Role(u64, String),
    Delete,
    Video(String, String),
    League(std::path::PathBuf),
    Run(Job, u64),
    Cancel,
    Wake,
    Quit,
}
pub struct Service {
    pub feed: Feed,
    pub prefs: Preferences,
    pub progress: Arc<AtomicU64>,
    pub view: Arc<Mutex<View>>,
    pending: Arc<Mutex<Option<Preferences>>>,
    tx: SyncSender<Action>,
    handle: Option<thread::JoinHandle<()>>,
    cancel: Arc<AtomicU64>,
}
impl Service {
    pub fn new(settings: &Settings) -> Self {
        let (tx, rx) = mpsc::sync_channel(24);
        let (send, frames) = mpsc::sync_channel(2);
        let prefs = read::<Preferences>(PREFS, 4096);
        let bad = prefs.is_err();
        let mut prefs = prefs.unwrap_or(Preferences {
            enabled: false,
            ai: false,
            ..Default::default()
        });
        prefs.limit = prefs.limit.clamp(1, 10);
        let feed = Feed {
            tx: send,
            enabled: Arc::new(AtomicBool::new(prefs.enabled)),
            busy: Arc::default(),
            epoch: Arc::default(),
        };
        let view = Arc::new(Mutex::new(View {
            error: if bad {
                "Could not load coaching preferences. Coach disabled."
            } else {
                ""
            },
            ..Default::default()
        }));
        let progress = Arc::default();
        let cancel = Arc::default();
        let pending = Arc::default();
        let runner = Runner {
            pending: Arc::clone(&pending),
            epoch: 0,
            prefs,
            settings: Settings {
                league: settings.league.clone(),
                ..Default::default()
            },
            view: view.clone(),
            feed: feed.clone(),
            cancel: Arc::clone(&cancel),
            progress: Arc::clone(&progress),
            history: vec![],
            videos: vec![],
            pending_videos: vec![],
            loaded: false,
            collector: Collector::default(),
            job: None,
            scheduled: None,
            setup_pending: prefs.enabled && prefs.ai,
        };
        let handle = thread::spawn(move || runner.run(rx, frames));
        Self {
            feed,
            prefs,
            progress,
            view,
            tx,
            pending,
            handle: Some(handle),
            cancel,
        }
    }
    fn send(&self, action: Action) {
        if self.tx.try_send(action).is_err() {
            self.view.lock().unwrap().error = "Coach busy. Try again."
        }
    }
    pub fn league(&self, s: &Settings) {
        self.send(Action::League(s.league.clone()))
    }
    pub fn video(&self, id: String, key: String) {
        if self.prefs.enabled {
            self.send(Action::Video(id, key))
        }
    }
    pub fn correct(&self, id: u64, role: String) {
        self.cancel();
        self.send(Action::Role(id, role))
    }
    pub fn delete(&self) {
        self.cancel();
        self.send(Action::Delete)
    }
    pub fn job(&self, job: Job) {
        self.send(Action::Run(job, self.cancel.load(Ordering::Acquire)))
    }
    pub fn cancel(&self) {
        self.cancel.fetch_add(1, Ordering::AcqRel);
        self.send(Action::Cancel);
    }
    pub fn configure(&mut self, prefs: Preferences) {
        let mut pending = self.pending.lock().unwrap();
        if prefs.enabled != self.prefs.enabled {
            self.feed.enabled.store(false, Ordering::Release);
            self.feed.epoch.fetch_add(1, Ordering::AcqRel);
        }
        self.prefs = prefs;
        self.feed.enabled.store(prefs.enabled, Ordering::Release);
        // Coalesce rapid changes. Even if the command queue is full the
        // worker sees the latest preferences on its next iteration.
        *pending = Some(prefs);
        self.cancel.fetch_add(1, Ordering::AcqRel);
        drop(pending);
        self.send(Action::Wake);
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        self.feed.enabled.store(false, Ordering::Release);
        self.cancel();
        let _ = self.tx.send(Action::Quit);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
#[derive(Default, Serialize, Deserialize)]
struct History {
    games: Vec<Match>,
    videos: Vec<(String, String)>,
}
struct Runner {
    pending: Arc<Mutex<Option<Preferences>>>,
    epoch: u64,
    settings: Settings,
    prefs: Preferences,
    view: Arc<Mutex<View>>,
    feed: Feed,
    cancel: Arc<AtomicU64>,
    progress: Arc<AtomicU64>,
    history: Vec<Arc<Match>>,
    videos: Vec<(String, String)>,
    pending_videos: Vec<(String, String)>,
    loaded: bool,
    collector: Collector,
    job: Option<thread::JoinHandle<()>>,
    scheduled: Option<Job>,
    setup_pending: bool,
}
impl Runner {
    fn error(&self, msg: &'static str) {
        self.view.lock().unwrap().error = msg
    }
    fn publish(&self) {
        let mut view = self.view.lock().unwrap();
        view.games = self.history.clone();
        view.videos = self.videos.clone();
    }
    fn load(&mut self) {
        if self.loaded {
            return;
        }
        match read::<History>(HISTORY, 64 * 1024 * 1024) {
            Ok(h) if h.games.len() <= 10 && h.games.iter().all(Match::valid) => {
                self.loaded = true;
                self.history = h.games.into_iter().map(Arc::new).collect();
                self.videos = h.videos;
                if self.history.len() > self.prefs.limit {
                    self.save()
                } else {
                    self.publish()
                }
            }
            _ => self.error("History unavailable. Back up the file before clearing it."),
        }
        match read(CACHE, 8 * 1024 * 1024) {
            Ok(s) => self.view.lock().unwrap().sources = s,
            Err(_) => self.error("Could not read public reference cache."),
        }
    }
    fn save(&mut self) {
        if !self.loaded {
            return;
        }
        self.history.truncate(self.prefs.limit);
        self.videos
            .retain(|(key, _)| self.history.iter().any(|m| m.uses(key)));
        self.pending_videos.retain(|(key, value)| {
            if self.history.iter().any(|m| m.uses(key)) {
                self.videos.push((key.clone(), value.clone()));
                false
            } else {
                self.collector.uses(key)
            }
        });
        #[derive(Serialize)]
        struct Save<'a> {
            games: Vec<&'a Match>,
            videos: &'a [(String, String)],
        }
        let data = Save {
            games: self.history.iter().map(Arc::as_ref).collect(),
            videos: &self.videos,
        };
        if write(HISTORY, &data).is_err() {
            self.error("Could not save history. Changes are in memory only.")
        }
        self.publish();
    }
    fn frame(&mut self, http: &reqwest::blocking::Client, frame: Frame) {
        if !self.loaded
            || frame.epoch != self.epoch
            || frame.epoch != self.feed.epoch.load(Ordering::Acquire)
            || frame.time.elapsed() > Duration::from_secs(4)
        {
            return;
        }
        let v = &frame.value;
        let end = v["events"]["Events"]
            .as_array()
            .and_then(|a| a.last())
            .is_some_and(|e| e["EventName"] == "GameEnd");
        let reset = self.collector.restart(v);
        let (game, queue, version) = if let Some(id) =
            self.collector.current().filter(|_| !end && !reset)
        {
            (id.game, id.queue, id.patch.clone())
        } else {
            let Ok(session) = league::lcu(http, &self.settings, "/lol-gameflow/v1/session") else {
                return;
            };
            let data = &session["gameData"];
            let Some(game) = data["gameId"].as_u64().filter(|g| *g != 0) else {
                return;
            };
            if self.history.iter().any(|m| m.id.game == game) {
                return;
            }
            let version = self
                .collector
                .current()
                .filter(|i| i.game == game)
                .and_then(|i| i.patch.clone())
                .or_else(|| data["gameVersion"].as_str().and_then(patch))
                .or_else(|| v["gameData"]["gameVersion"].as_str().and_then(patch))
                .or_else(|| {
                    patch(
                        league::lcu(http, &self.settings, "/lol-patch/v1/game-version")
                            .ok()?
                            .as_str()?,
                    )
                });
            (game, crate::catalog::queue_id(data), version)
        };
        if let Some(m) = self.collector.observe(v, game, queue, version, frame.video)
            && self.feed.enabled.load(Ordering::Acquire)
            && frame.epoch == self.feed.epoch.load(Ordering::Acquire)
            && !self.history.iter().any(|old| old.id.game == m.id.game)
        {
            self.view.lock().unwrap().choice = None;
            self.scheduled = (self.prefs.online || self.prefs.ai).then_some(Job::Review(game));
            self.history.insert(0, Arc::new(m));
            self.save();
        }
    }
    fn launch(&mut self, job: Job) {
        let prefs = self.prefs;
        if (!prefs.enabled || !self.feed.enabled.load(Ordering::Acquire))
            && !matches!(job, Job::Remove)
        {
            return;
        }
        if matches!(job, Job::Download) && !prefs.ai {
            return;
        }
        let games = self.history.clone();
        let view = self.view.clone();
        let token = self.cancel.clone();
        let epoch = token.load(Ordering::Acquire);
        let feed = self.feed.clone();
        let progress = self.progress.clone();
        progress.store(0, Ordering::Relaxed);
        {
            let mut state = self.view.lock().unwrap();
            state.working = true;
            state.status = match job {
                Job::Download => "Setting up local AI…",
                Job::Remove => "Removing model…",
                _ => "Preparing review…",
            };
        }
        self.job = Some(thread::spawn(move || {
            let stop = || {
                token.load(Ordering::Acquire) != epoch
                    || !feed.enabled.load(Ordering::Acquire)
                    || feed.busy.load(Ordering::Acquire)
            };
            let status = match job {
                Job::Remove => {
                    if model::remove().is_ok() {
                        "Model removed."
                    } else {
                        "Could not remove model."
                    }
                }
                Job::Download => {
                    if model::prepare(prefs.vulkan, &stop, &progress).is_ok() {
                        "Local AI is ready."
                    } else if stop() {
                        "Download interrupted."
                    } else {
                        "AI setup failed. Check your connection and free space, then retry."
                    }
                }
                Job::Import(id) | Job::Refresh(id) | Job::Review(id) => {
                    let m = games.iter().find(|m| m.id.game == id);
                    let mut status = "Rules-based review.";
                    if let Some(m) = m {
                        let import = matches!(job, Job::Import(_));
                        if (import || prefs.online) && !stop() {
                            let mut cache = view.lock().unwrap().sources.clone();
                            let result = if import {
                                cache.import(m)
                            } else {
                                cache.refresh(m, &stop)
                            };
                            // Persist rate limits already received, even if a subsequent
                            // request is interrupted by new gameplay.
                            if result.is_err() || write(CACHE, &cache).is_err() {
                                status =
                                    "Reference update failed. Check source, filters and storage.";
                            } else {
                                status = if stop() {
                                    "Reference update interrupted."
                                } else if import {
                                    "Imported specialist reference."
                                } else {
                                    "Checked public references. Missing or stale sources are marked below."
                                };
                                view.lock().unwrap().sources = cache;
                            }
                        }
                        if prefs.ai && !stop() && matches!(job, Job::Review(_)) {
                            let review = analysis::review(
                                m,
                                &games.iter().map(Arc::as_ref).collect::<Vec<_>>(),
                            );
                            let notes = view.lock().unwrap().sources.find(m, "Riot").cloned();
                            if model::prepare(prefs.vulkan, &stop, &progress).is_ok()
                                && let Ok(c) = model::choose(
                                    &review,
                                    &m.role,
                                    m.id.patch.as_deref(),
                                    notes.as_ref(),
                                    prefs.vulkan,
                                    &stop,
                                )
                                && !stop()
                            {
                                view.lock().unwrap().choice = Some((id, c));
                                status = "Local model selected the focus."
                            } else {
                                status = "Model unavailable or output rejected. Using rules."
                            }
                        }
                    }
                    status
                }
            };
            let installed = model::path().is_file();
            let partial = model::partial().is_file();
            let runtime = runtime::present(prefs.vulkan);
            let mut state = view.lock().unwrap();
            state.status = status;
            state.installed = installed;
            state.partial = partial;
            state.runtime = runtime;
            state.working = false;
        }));
    }
    fn apply_preferences(&mut self) {
        let next = self
            .pending
            .lock()
            .unwrap()
            .take()
            .map(|p| (p, self.feed.epoch.load(Ordering::Acquire)));
        if let Some((p, epoch)) = next {
            {
                let mut view = self.view.lock().unwrap();
                view.choice = None;
                if p.ai != self.prefs.ai || p.enabled != self.prefs.enabled {
                    view.status = "";
                }
            }
            self.scheduled = None;
            if epoch != self.epoch || p.enabled != self.prefs.enabled {
                self.epoch = epoch;
                self.collector = Collector::default();
                self.pending_videos.clear();
            }
            self.prefs = p;
            self.setup_pending = p.enabled && p.ai;
            if write(PREFS, &p).is_err() {
                self.error("Could not save coaching settings. Check disk access.")
            }
            if p.enabled {
                self.load()
            }

            if self.history.len() > p.limit {
                self.save()
            }
            if !p.enabled {
                self.feed.busy.store(false, Ordering::Release);
            }
        }
    }
    fn action(&mut self, action: Action) {
        match action {
            Action::Cancel => {
                self.setup_pending = false;
                self.scheduled = None;
            }
            Action::Delete => {
                self.scheduled = None;
                self.collector = Collector::default();
                self.history.clear();
                self.pending_videos.clear();
                self.view.lock().unwrap().choice = None;
                self.videos.clear();
                self.loaded = true;
                self.save();
            }
            Action::Role(game, r) if ROLES.contains(&r.as_str()) => {
                if let Some(m) = self.history.iter_mut().find(|m| m.id.game == game) {
                    self.view.lock().unwrap().choice = None;
                    Arc::make_mut(m).role = r;
                    self.save();
                    if self.prefs.online || self.prefs.ai {
                        self.scheduled = Some(Job::Review(game))
                    }
                }
            }
            Action::Video(id, key) if self.prefs.enabled => {
                if self.collector.uses(&id) {
                    if self.pending_videos.len() < 128 {
                        self.pending_videos.push((id, key));
                    }
                } else if self.history.iter().any(|m| m.uses(&id)) {
                    self.videos.push((id, key));
                    self.save();
                }
            }
            Action::League(path) => self.settings.league = path,
            Action::Run(job, epoch) if self.cancel.load(Ordering::Acquire) == epoch => {
                self.scheduled = Some(job)
            }
            _ => {}
        }
    }
    fn check_setup(&mut self) {
        let installed = model::path().is_file();
        let partial = model::partial().is_file();
        let runtime = runtime::present(self.prefs.vulkan);
        let mut view = self.view.lock().unwrap();
        view.installed = installed;
        view.partial = partial;
        view.runtime = runtime;
        if self.setup_pending {
            self.setup_pending = false;
            if !installed || !runtime {
                self.scheduled = Some(Job::Download);
            }
        }
    }
    fn run(mut self, rx: Receiver<Action>, frames: Receiver<Frame>) {
        let mut client = None;
        if self.prefs.enabled {
            self.load()
        }
        self.check_setup();
        let mut last = Instant::now();
        loop {
            let wait = if self.prefs.enabled || self.job.is_some() {
                Duration::from_millis(250)
            } else {
                Duration::from_secs(3600)
            };
            match rx.recv_timeout(wait) {
                Ok(Action::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(a) => self.action(a),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            self.apply_preferences();
            let enabled = self.prefs.enabled && self.feed.enabled.load(Ordering::Acquire);
            let http = if enabled {
                client.get_or_insert_with(|| league::client().ok()).as_ref()
            } else {
                None
            };
            if let Some(http) = http {
                if let Ok(frame) = frames.try_recv() {
                    last = Instant::now();
                    self.frame(http, frame)
                } else if last.elapsed() >= Duration::from_secs(2) {
                    last = Instant::now();
                    if let Ok(value) = league::live(http) {
                        self.feed.busy.store(true, Ordering::Release);
                        self.frame(
                            http,
                            Frame {
                                value,
                                video: None,
                                time: last,
                                epoch: self.epoch,
                            },
                        )
                    } else {
                        self.feed.busy.store(
                            (self.job.is_some() || self.scheduled.is_some())
                                && crate::audio::any_game_visible(),
                            Ordering::Release,
                        );
                    }
                }
            } else {
                while frames.try_recv().is_ok() {}
            }
            if self.job.is_some()
                && self.feed.busy.load(Ordering::Acquire)
                && enabled
                && self.prefs.ai
            {
                self.setup_pending = true;
            }
            if self.job.as_ref().is_some_and(|j| j.is_finished())
                && self.job.take().unwrap().join().is_err()
            {
                self.error("Coach job interrupted.");
                self.view.lock().unwrap().working = false;
            }
            if self.job.is_none() && self.scheduled.is_none() && self.setup_pending {
                self.check_setup();
            }
            if self.job.is_none() {
                let mut view = self.view.lock().unwrap();
                if self.scheduled.is_some() {
                    view.working = true;
                    view.status = "Waiting for gameplay to end.";
                } else if view.working {
                    view.working = false;
                    view.status = "Background job cancelled.";
                }
            }
            if self.job.is_none()
                && self.scheduled.is_some()
                && !self.feed.busy.load(Ordering::Acquire)
                && (!enabled
                    || !crate::audio::any_game_visible()
                        && http
                            .as_ref()
                            .is_some_and(|h| league::game_stats(h).is_err()))
            {
                let job = self.scheduled.take().unwrap();
                self.launch(job)
            }
        }
        self.cancel.fetch_add(1, Ordering::AcqRel);
        if let Some(j) = self.job.take() {
            let _ = j.join();
        }
    }
}
