//! LeagueRPC runs independently in its own tray process. The editor and daemon
//! always come from the same signed release.
mod profile;
mod release;
use crate::config::Settings;
use eframe::egui::{self, Ui};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Start,
    Open,
    Check,
}

pub struct Service {
    enabled: bool,
    updates: bool,
    job: Option<JoinHandle<String>>,
    cancelled: Arc<AtomicBool>,
    next: Option<Instant>,
    pending: Option<Action>,
    status: String,
}

impl Service {
    pub fn new(settings: Option<&Settings>) -> Self {
        let mut s = Self {
            enabled: false,
            updates: false,
            job: None,
            cancelled: Arc::default(),
            next: None,
            pending: None,
            status: String::new(),
        };
        if let Some(settings) = settings {
            s.configure(settings);
        }
        s
    }
    pub fn configure(&mut self, s: &Settings) {
        if s.rpc && !self.enabled {
            self.pending = Some(Action::Start);
        }
        if !s.rpc {
            self.cancelled.store(true, Ordering::Release);
            self.pending = None;
            self.status.clear();
        }
        if !self.updates && s.rpc_updates {
            self.next = None;
        }
        self.enabled = s.rpc;
        self.updates = s.rpc_updates;
    }

    fn start(&mut self, action: Action) {
        let check = action == Action::Check || (action == Action::Start && self.updates);
        if check {
            self.next = Some(Instant::now() + Duration::from_secs(12 * 3600));
        }
        self.status = "Verifying LeagueRPC…".into();
        self.cancelled = Arc::default();
        let cancelled = self.cancelled.clone();
        self.job = Some(thread::spawn(move || match release::prepare(check) {
            Ok(ready) if !cancelled.load(Ordering::Acquire) => launch(action, ready, &cancelled),
            Ok(_) => String::new(),
            Err(_) => "Could not verify LeagueRPC. Check your connection and try again.".into(),
        }));
    }

    pub fn poll(&mut self) {
        if let Some(handle) = &self.job {
            if !handle.is_finished() {
                return;
            }
            let result = self.job.take().unwrap().join();
            if self.enabled && self.pending.is_none() {
                self.status =
                    result.unwrap_or_else(|_| "LeagueRPC check stopped unexpectedly.".into());
            }
        }
        if !self.enabled {
            return;
        }
        if let Some(action) = self.pending.take() {
            self.start(action);
        } else if self.updates && self.next.is_none_or(|time| Instant::now() >= time) {
            self.start(Action::Check);
        }
    }

    pub fn settings(&mut self, ui: &mut Ui, draft: &mut Settings) {
        ui.strong("LeagueRPC by Haze");
        ui.checkbox(
            &mut draft.rpc,
            "Download and start LeagueRPC with RiftClips",
        );
        ui.add_enabled(
            draft.rpc,
            egui::Checkbox::new(
                &mut draft.rpc_updates,
                "Update LeagueRPC independently every 12 hours",
            ),
        );
        let available = self.enabled && draft.rpc && self.job.is_none();
        ui.label("Shares League and TFT activity on Discord. Pause or quit from the LeagueRPC tray icon. Turning off startup leaves a running session open.");
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(available, egui::Button::new("Customize presence"))
                .clicked()
            {
                self.pending = Some(Action::Open);
            }
            if ui
                .add_enabled(available, egui::Button::new("Check for LeagueRPC updates"))
                .clicked()
            {
                self.pending = Some(Action::Check);
            }
        });
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to("LeagueRPC", "https://leaguerpc.app/");
            ui.hyperlink_to("Source", "https://github.com/Its-Haze/league-rpc");
            ui.hyperlink_to("Haze on GitHub", "https://github.com/Its-Haze");
            ui.hyperlink_to("haze.sh", "https://haze.sh/");
        });
        ui.collapsing("LeagueRPC license", |ui| {
            ui.small(include_str!("../LICENSE-LeagueRPC"));
        });
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

fn launch(action: Action, ready: release::Ready, cancelled: &AtomicBool) -> String {
    let v = ready.version;
    if action == Action::Check {
        return if ready.offline {
            format!("Update check failed. Verified copy {v} retained.")
        } else {
            format!("LeagueRPC {v} ready. Quit LeagueRPC and reopen to apply.")
        };
    }
    if action == Action::Start {
        match profile::running() {
            Ok(true) => {
                return format!("LeagueRPC already running. Version {v} available locally.");
            }
            Err(_) => return "Could not check for a running LeagueRPC session.".into(),
            _ => {}
        }
    }
    if profile::prepare().is_err() {
        return "Check your LeagueRPC profile or open it from the tray. Disable its Windows startup option to let RiftClips launch it.".into();
    }
    if cancelled.load(Ordering::Acquire) {
        return String::new();
    }
    let ok = if action == Action::Start {
        ready.binary.launch_hidden()
    } else {
        ready.binary.launch()
    };
    if !ok {
        return "Windows could not open LeagueRPC.".into();
    }
    if ready.offline {
        format!("Opened verified LeagueRPC {v}. Update check failed.")
    } else {
        format!("LeagueRPC {v} launch requested.")
    }
}

#[test]
fn settings_fit_narrow_and_wide_panels() {
    for width in [320., 640.] {
        let ctx = egui::Context::default();
        let mut service = Service::new(None);
        let mut draft = Settings {
            rpc: true,
            ..Default::default()
        };
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 700.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let right = ui.max_rect().right();
                    service.settings(ui, &mut draft);
                    assert!(ui.min_rect().right() <= right + 1.);
                });
            },
        );
        assert!(service.pending.is_none());
    }
}

#[test]
fn disabled_and_first_run_never_launch() {
    let mut service = Service::new(None);
    service.poll();
    assert!(service.job.is_none());
    let mut config = Settings {
        rpc: true,
        ..Default::default()
    };
    service.configure(&config);
    assert!(service.pending == Some(Action::Start));
    config.rpc = false;
    service.configure(&config);
    service.poll();
    assert!(service.job.is_none());
}
