use super::*;
use crate::replay::Health;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Panel {
    open: bool,
    sample: Option<Health>,
    checked: Option<Instant>,
    checking: Option<mpsc::Receiver<Option<u64>>>,
    free: Option<u64>,
}

impl Panel {
    pub(super) fn indicator(&mut self, ui: &mut Ui, state: &str, retrying: bool) {
        let (text, colour) = if retrying || state.starts_with("Capture stopped") {
            ("Check capture", Color32::LIGHT_RED)
        } else if state.ends_with("Buffer active") {
            ("Buffer active", accent(ui))
        } else if state.starts_with("Waiting") {
            ("Waiting for game", SOFT)
        } else {
            (state, SOFT)
        };
        let response = ui.add(Button::new(RichText::new(text).color(colour)).truncate());
        if response
            .on_hover_text(format!("Recording health\n{state}"))
            .clicked()
        {
            self.open = true;
        }
    }

    pub(super) fn show(
        &mut self,
        ctx: &Context,
        workers: &Workers,
        settings: &Settings,
        state: &str,
    ) {
        let active = settings.engine == Engine::Lightweight && state.ends_with("Buffer active");
        if let Ok(sample) = workers.health.try_recv() {
            self.sample = Some(sample);
        }
        if !active
            || self
                .sample
                .is_some_and(|s| s.sampled.elapsed() > Duration::from_secs(4))
        {
            self.sample = None;
        }
        if self.open && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.open = false;
        }
        if !self.open {
            self.checked = None;
            self.free = None;
            self.checking = None;
            return;
        }
        if self
            .checked
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(15))
            && self.checking.is_none()
        {
            let (tx, rx) = mpsc::sync_channel(1);
            self.checked = Some(Instant::now());
            self.free = None;
            if workers
                .media
                .try_send(Work::Space(settings.library.clone(), tx))
                .is_ok()
            {
                self.checking = Some(rx);
            }
        }
        if let Some(rx) = &self.checking {
            match rx.try_recv() {
                Ok(free) => {
                    self.free = free;
                    self.checking = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.checking = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        Window::new("Recording health")
            .open(&mut self.open)
            .collapsible(false)
            .default_width(350.)
            .show(ctx, |ui| {
                ui.strong(state);
                ui.separator();
                if settings.engine == Engine::Obs {
                    ui.label("OBS Replay Buffer");
                    muted(ui, "Check OBS for audio levels and dropped frames.");
                } else {
                    ui.label(format!(
                        "Lightweight   ·   {} FPS target",
                        settings.frame_rate.fps()
                    ));
                    if let Some(s) = self.sample {
                        let age = s.last_video.elapsed();
                        ui.label(format!(
                            "Replay buffer   {:.1} s   ·   {:.1} MB",
                            s.buffered.as_secs_f64(),
                            s.bytes as f64 / 1e6
                        ));
                        ui.colored_label(
                            if age.as_secs() >= 3 {
                                Color32::LIGHT_RED
                            } else {
                                WHITE
                            },
                            format!("Last video data   {:.1} s ago", age.as_secs_f64()),
                        );
                        ui.label(format!("Waiting for post-roll   {}", s.pending));
                        ui.label("Game audio worker running");
                        if s.audio_warning {
                            ui.colored_label(
                                Color32::LIGHT_RED,
                                "An additional audio source was unavailable.",
                            );
                        }
                    } else if active {
                        muted(ui, "Waiting for capture statistics…");
                    }
                }
                ui.separator();
                if let Some(free) = self.free {
                    ui.label(format!(
                        "Library drive   {:.2} GiB free",
                        free as f64 / 1_073_741_824.
                    ));
                    if free <= media::space::RESERVE {
                        ui.colored_label(
                            Color32::LIGHT_RED,
                            "Free up space. Saves need at least 1 GiB left over.",
                        );
                    }
                } else if self.checking.is_some() {
                    muted(ui, "Checking library drive…");
                } else {
                    muted(ui, "Free space unavailable");
                }
            });
    }
}
