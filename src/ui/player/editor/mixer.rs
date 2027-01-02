use super::*;
#[derive(Default)]
pub(super) struct Mixer {
    muted: [bool; 8],
    solo: Option<usize>,
    wave: Option<mpsc::Receiver<Option<Vec<u8>>>>,
    peaks: Vec<u8>,
    track: usize,
    start: f64,
    failed: bool,
    pending: Option<mpsc::Receiver<Option<usize>>>,
    pub(super) levels: Vec<u16>,
    stereo: bool,
    other_mutes: [bool; 8],
    error: bool,
}
impl Mixer {
    fn set_tracks(&mut self, count: usize) {
        self.levels = vec![100; count];
        // The first track already contains the mix for split recordings.
        self.other_mutes[1..count].fill(true);
    }

    fn change_mode(&mut self, stereo: bool) {
        if stereo != self.stereo {
            self.stereo = stereo;
            std::mem::swap(&mut self.muted, &mut self.other_mutes);
            self.solo = None;
        }
    }

    pub(super) fn audio(&self) -> media::AudioEdit {
        if self.stereo {
            media::AudioEdit::Stereo(self.mix())
        } else {
            media::AudioEdit::Separate(self.mix())
        }
    }

    fn mix(&self) -> Vec<u16> {
        self.levels
            .iter()
            .enumerate()
            .map(|(i, &gain)| {
                if self.solo.map_or(self.muted[i], |only| only != i) {
                    0
                } else {
                    gain
                }
            })
            .collect()
    }
    pub(super) fn draw(&mut self, ui: &mut Ui, source: &Source, c: &mut Controls) {
        if self.levels.is_empty() && self.pending.is_none() && !self.error {
            let (tx, rx) = mpsc::channel();
            self.error = source
                .queue
                .try_send(Work::Probe(
                    source.file.clone(),
                    source.settings.clone(),
                    tx,
                ))
                .is_err();
            if !self.error {
                self.pending = Some(rx);
            }
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Some(n @ 1..=8)) => self.set_tracks(n),
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                }
                _ => self.error = true,
            }
            self.pending = None;
        }
        if self.error {
            ui.label("Mixer needs 1–8 readable audio tracks.");
            if ui.button("Retry").clicked() {
                self.error = false;
            }
            return;
        }
        let mut stereo = self.stereo;
        ui.checkbox(&mut stereo, "Mix to one stereo track");
        self.change_mode(stereo);
        muted(ui, "Preview plays the original. Levels apply on save.");
        if self.levels.len() > 1 {
            muted(
                ui,
                "RiftClips split audio uses 1 for the full mix, 2 for game, then added sources. Mute 1 to remix.",
            );
        }
        ui.spacing_mut().slider_width = (ui.available_width() - 340.).clamp(80., 260.);
        for (i, gain) in self.levels.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    Slider::new(gain, 0..=200)
                        .suffix("%")
                        .text(format!("Track {}", i + 1)),
                );
                ui.add_enabled_ui(self.solo.is_none(), |ui| {
                    ui.checkbox(&mut self.muted[i], "Mute");
                });
                if studio::choice(ui, self.solo == Some(i), "Solo") {
                    self.solo = (self.solo != Some(i)).then_some(i);
                }
                if ui
                    .add_enabled(self.wave.is_none(), Button::new("Waveform"))
                    .on_hover_text("Analyse up to 60 seconds from the playhead")
                    .clicked()
                {
                    self.track = i;
                    self.start = c.position;
                    self.peaks.clear();
                    let (tx, rx) = mpsc::channel();
                    self.failed = source
                        .queue
                        .try_send(Work::Waveform(
                            source.file.clone(),
                            source.settings.clone(),
                            i,
                            c.position,
                            tx,
                        ))
                        .is_err();
                    if !self.failed {
                        self.wave = Some(rx);
                    }
                }
            });
        }
        if self.mix().iter().all(|v| *v == 0) {
            ui.label(if self.stereo {
                "Saving without audio"
            } else {
                "All tracks will be silent"
            });
        }
        if let Some(rx) = &self.wave {
            match rx.try_recv() {
                Ok(Some(data)) => self.peaks = data,
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    return;
                }
                _ => self.failed = true,
            }
            self.wave = None;
        }
        if self.failed {
            ui.label("Waveform unavailable. Try again from an earlier position.");
        }
        if !self.peaks.is_empty() {
            let span = self.peaks.len() as f64 / 10.;
            ui.label(format!(
                "Track {}    {} - {}    Click to seek",
                self.track + 1,
                clock(self.start),
                clock(self.start + span)
            ));
            let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::click());
            let x = |t: f64| r.left() + r.width() * (t / span) as f32;
            for (i, &p) in self.peaks.iter().enumerate() {
                let h = (p as f32 * 24. / 128.).max(0.5);
                ui.painter().vline(
                    x(i as f64 / 10.),
                    r.center().y - h..=r.center().y + h,
                    Stroke::new(1_f32, accent(ui)),
                );
            }
            if r.x_range().contains(x(c.position - self.start)) {
                ui.painter().vline(
                    x(c.position - self.start),
                    r.y_range(),
                    Stroke::new(2_f32, WHITE),
                );
            }
            if hit.clicked()
                && let Some(p) = hit.interact_pointer_pos()
            {
                c.position = (self.start + span * ((p.x - r.left()) / r.width()) as f64)
                    .clamp(0., c.duration);
            }
        }
    }
}

#[test]
fn separate_tracks_start_at_unity_and_keep_edits_across_modes() {
    let mut mixer = Mixer::default();
    mixer.set_tracks(3);
    assert!(matches!(mixer.audio(), media::AudioEdit::Separate(v) if v == [100,100,100]));
    mixer.muted[0] = true;
    mixer.levels[1] = 65;
    mixer.change_mode(true);
    assert!(matches!(mixer.audio(), media::AudioEdit::Stereo(v) if v == [100,0,0]));
    mixer.change_mode(false);
    assert!(matches!(mixer.audio(), media::AudioEdit::Separate(v) if v == [0,65,100]));
}

#[test]
fn solo_overrides_mutes_without_destroying_gains() {
    let mut m = Mixer {
        levels: vec![100, 60],
        ..Default::default()
    };
    m.muted[0] = true;
    assert_eq!(m.mix(), [0, 60]);
    m.solo = Some(0);
    assert_eq!(m.mix(), [100, 0]);
    m.solo = None;
    assert_eq!(m.mix(), [0, 60]);
}
