use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};

#[derive(Clone, Copy)]
pub(super) struct Wizard {
    step: usize,
    motion: bool,
}

pub(super) fn motion_enabled() -> bool {
    let mut enabled: windows_sys::core::BOOL = 0;
    // SAFETY: For SPI_GETCLIENTAREAANIMATION, Windows writes one BOOL during
    // the call and does not retain the pointer. We provide an aligned, exclusively
    // writable local that lives through the call. On failure, keep motion off.
    (unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0) != 0
    }) && enabled != 0
}

impl Wizard {
    pub(super) fn first_run() -> Option<Self> {
        if !matches!(config::data().join("settings.json").try_exists(), Ok(false)) {
            return None;
        }
        let motion = motion_enabled();
        Some(Self { step: 0, motion })
    }
}

impl App {
    fn setup_fields(&mut self, ui: &mut Ui, step: usize) {
        match step {
            0 => {
                self.choose_engine(ui);
                ui.add_space(12.);
                if self.draft.engine == Engine::Obs {
                    muted(
                        ui,
                        "Enable the OBS WebSocket server and Replay Buffer. OBS captures your scene and its audio, including any active microphones.",
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Port");
                        ui.add(DragValue::new(&mut self.draft.port).range(1..=65535));
                        ui.add(
                            TextEdit::singleline(&mut self.password)
                                .password(true)
                                .hint_text("OBS password"),
                        );
                        if ui.button("Import from OBS").clicked() {
                            match config::import() {
                                Ok((port, pwd)) => {
                                    self.draft.port = port;
                                    self.password = pwd;
                                    self.notice = "Imported OBS connection.".into()
                                }
                                Err(_) => {
                                    self.notice =
                                        "Check the WebSocket server settings in OBS.".into()
                                }
                            }
                        }
                    });
                    muted(
                        ui,
                        "Finish saves the password in Windows Credential Manager.",
                    );
                } else {
                    muted(
                        ui,
                        "Capture the League game window and game audio using your graphics card.",
                    );
                    ui.checkbox(
                        &mut self.draft.full_match,
                        "Record entire matches (about 2 GB per hour)",
                    );
                    if self.draft.full_match {
                        ui.checkbox(&mut self.draft.match_clips, "Also save highlights");
                    }
                }
            }
            1 => {
                for (label, path, exe) in [
                    ("Library folder", &mut self.draft.library, None),
                    (
                        "FFmpeg executable",
                        &mut self.draft.ffmpeg,
                        Some("ffmpeg.exe"),
                    ),
                ] {
                    ui.strong(label);
                    ui.horizontal(|ui| {
                        if ui.button("Browse…").clicked() {
                            match native::browse(exe) {
                                Ok(Some(p)) => *path = p,
                                Ok(None) => (),
                                Err(_) => self.notice = format!("Choose a local {label}."),
                            }
                        }
                        ui.add(Label::new(path.display().to_string()).wrap());
                    });
                    ui.add_space(12.);
                }
                muted(
                    ui,
                    "FFmpeg prepares videos for playback and sharing. Choose ffmpeg.exe from a trusted installation.",
                );
            }
            _ => {
                if self.draft.record_match() && !self.draft.match_clips {
                    ui.label("Only full matches will be saved.");
                } else {
                    muted(ui, "Change clip lengths later in Events.");
                    Grid::new("setup-events")
                        .num_columns(3)
                        .spacing([24., 10.])
                        .show(ui, |ui| {
                            for (i, key) in EVENTS.into_iter().enumerate() {
                                if let Some(r) = self.draft.rules.get_mut(key) {
                                    ui.checkbox(&mut r.enabled, key);
                                }
                                if i % 3 == 2 {
                                    ui.end_row();
                                }
                            }
                        });
                }
                ui.add_space(14.);
                ui.checkbox(
                    &mut self.draft.rpc,
                    "Download and start LeagueRPC by Haze to share activity on Discord",
                );
                ui.checkbox(
                    &mut self.draft.rpc_updates,
                    "Keep LeagueRPC updated independently",
                );
                ui.checkbox(
                    &mut self.draft.check_updates,
                    "Automatically check for updates on GitHub",
                );
                ui.add_space(14.);
                preferences::windows(ui, &mut self.draft, self.tray.is_some(), self.logon_failed);
                muted(
                    ui,
                    "Finish applies these settings. Try a test clip from Settings before your first game.",
                );
            }
        }
    }

    pub(super) fn welcome(&mut self, ctx: &Context) {
        let Some(mut wizard) = self.setup else { return };
        let titles = [
            "Choose your recorder",
            "Choose where to save",
            "Pick your highlights",
        ];
        let step = wizard.step;
        let progress = if wizard.motion {
            ctx.animate_value_with_time(Id::new("setup-progress"), step as f32, 0.22)
        } else {
            step as f32
        };
        let margin = ((ctx.available_rect().width() - 620.) * 0.5).clamp(32., 127.) as i8;
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(margin, 32)),
            )
            .show(ctx, |ui| {
                ui.add_space(16.);
                ui.label(
                    RichText::new(format!(
                        "Welcome to RiftClips     ·     Step {} of 3",
                        step + 1
                    ))
                    .color(accent(ui)),
                );
                ui.add_space(12.);
                ui.add(
                    ProgressBar::new((progress + 1.) / 3.)
                        .fill(accent(ui))
                        .desired_height(4.)
                        .animate(false),
                );
                ui.add_space(20.);
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .max_height((ui.available_height() - 95.).max(120.))
                    .show(ui, |ui| {
                        ui.set_opacity(1. - (progress - step as f32).abs().min(1.) * 0.55);
                        ui.heading(titles[step]);
                        ui.add_space(14.);
                        self.setup_fields(ui, step);
                    });
                ui.add_space(16.);
                if !self.notice.is_empty() {
                    ui.label(&self.notice);
                }
                ui.horizontal_wrapped(|ui| {
                    if step > 0 && ui.button("Back").clicked() {
                        wizard.step -= 1;
                        self.notice.clear();
                    }
                    if primary(ui, if step == 2 { "Finish" } else { "Continue" }) {
                        self.notice.clear();
                        if step == 2 {
                            self.save();
                        } else if step == 1 && !self.draft.ffmpeg.is_file() {
                            self.notice = "Choose ffmpeg.exe to continue.".into();
                        } else {
                            wizard.step += 1;
                        }
                    }
                    if ui.button("Skip for now").clicked() {
                        self.password.clear();
                        self.draft = self.settings.clone();
                        self.setup = None;
                        self.notice.clear();
                    }
                });
            });
        if self.setup.is_some() {
            self.setup = Some(wizard);
        }
    }
}
