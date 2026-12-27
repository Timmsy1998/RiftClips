use super::*;
mod timeline;

pub(super) struct Source {
    pub file: PathBuf,
    pub settings: Settings,
    pub queue: mpsc::SyncSender<Work>,
}

#[derive(Default)]
struct Mixer {
    pending: Option<mpsc::Receiver<Option<usize>>>,
    levels: Vec<u16>,
    custom: bool,
    error: bool,
}
impl Mixer {
    fn draw(&mut self, ui: &mut Ui, source: &Source) {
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
                Ok(Some(n @ 1..=8)) => {
                    self.levels = vec![0; n];
                    self.levels[0] = 100;
                }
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
        ui.checkbox(&mut self.custom, "Mix to one stereo track");
        if !self.custom {
            ui.small("Save all tracks separately.");
            return;
        }
        ui.small("Preview plays the original. Levels apply on save.");
        if self.levels.len() > 1 {
            ui.small("RiftClips split audio uses 1 for the full mix, 2 for game, then added sources. Set 1 to zero to remix.");
        }
        ui.spacing_mut().slider_width = (ui.available_width() - 150.).clamp(80., 260.);
        for (i, gain) in self.levels.iter_mut().enumerate() {
            ui.add(
                Slider::new(gain, 0..=200)
                    .suffix("%")
                    .text(format!("Track {}", i + 1)),
            );
        }
        if self.levels.iter().all(|v| *v == 0) {
            ui.label("Saving without audio");
        }
    }
}

pub(super) struct Editor {
    mixer: Mixer,
    source: Arc<Source>,
    events: Option<Vec<(f64, usize)>>,
    pub(super) expanded: bool,
    next_event: usize,
    start: f64,
    end: Option<f64>,
    preview: bool,
    notice: &'static str,
}
impl Editor {
    pub fn new(source: Arc<Source>) -> Self {
        Self {
            mixer: Mixer::default(),
            events: None,
            expanded: false,
            next_event: 0,
            source,
            start: 0.,
            end: None,
            preview: false,
            notice: "",
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, c: &mut Controls) {
        if !c.duration.is_finite() || c.duration <= 0. {
            return;
        }
        let end = self.end.unwrap_or(c.duration);
        if self.preview && (!c.playing || c.position >= end || c.position < self.start) {
            if c.position >= end {
                c.position = end;
                c.playing = false;
            }
            self.preview = false;
        }
        let events = self.events.get_or_insert_with(|| {
            media::markers(&self.source.file, c.duration).unwrap_or_default()
        });
        if let Some(time) = timeline::draw(ui, events, self.start, end, c, &mut self.next_event) {
            c.position = time;
            self.preview = false;
        }
        let expanded = self.expanded;
        ui.horizontal(|ui| {
            if ui
                .button(format!("Start  {}", clock(self.start)))
                .on_hover_text("Set start at playhead")
                .clicked()
            {
                self.start = c.position;
                self.preview = false;
                self.notice = "";
            }
            if ui
                .button(format!("End  {}", clock(end)))
                .on_hover_text("Set end at playhead")
                .clicked()
            {
                self.end = Some(c.position);
                self.preview = false;
                self.notice = "";
            }
            if ui
                .add(
                    Button::new(RichText::new("Edit").color(if expanded { SIDE } else { WHITE }))
                        .selected(expanded),
                )
                .clicked()
            {
                self.expanded = !expanded;
                ui.ctx().request_repaint();
            }
            let end = self.end.unwrap_or(c.duration);
            let valid = (1.0..=21600.).contains(&(end - self.start));
            if ui.add_enabled(valid, Button::new("Preview")).clicked() {
                self.preview = true;
                c.position = self.start;
                c.playing = true;
            }
            if ui
                .add_enabled(valid, Button::new("Save"))
                .on_hover_text("Save as a new clip in this match")
                .clicked()
            {
                self.notice = if self
                    .source
                    .queue
                    .try_send(Work::Cut(
                        self.source.file.clone(),
                        self.source.settings.clone(),
                        self.start,
                        end,
                        if self.mixer.custom {
                            self.mixer.levels.clone()
                        } else {
                            vec![]
                        },
                        media::Markers::selection(events, self.start, end),
                    ))
                    .is_ok()
                {
                    "Queued"
                } else {
                    "Busy"
                };
            }
            if !valid {
                ui.label("1 s–6 h");
            } else if self.notice.is_empty() {
                ui.label(format!("{:.1} s", end - self.start));
            } else {
                ui.label(self.notice);
            }
        });
        if expanded {
            ui.separator();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(136.);
                    let mut out = self.end.unwrap_or(c.duration);
                    for (label, value) in [("In", &mut self.start), ("Out", &mut out)] {
                        ui.horizontal(|ui| {
                            ui.add_sized([32., 20.], Label::new(label));
                            if ui
                                .add(
                                    DragValue::new(value)
                                        .speed(0.01)
                                        .range(0.0..=c.duration)
                                        .suffix(" s"),
                                )
                                .changed()
                            {
                                self.preview = false;
                                self.notice = "";
                            }
                        });
                    }
                    self.end = (out != c.duration).then_some(out);
                    if ui.button("Whole video").clicked() {
                        self.start = 0.;
                        self.end = None;
                        self.preview = false;
                        self.notice = "";
                    }
                });
                ui.separator();
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width());
                            self.mixer.draw(ui, &self.source);
                        });
                    });
            });
        }
    }
}

#[test]
fn preview_stops_at_selection_end_and_fits_window() {
    let (queue, _rx) = mpsc::sync_channel(1);
    let source = Arc::new(Source {
        settings: Settings::default(),
        file: PathBuf::new(),
        queue,
    });
    let mut edit = Editor {
        mixer: Mixer::default(),
        source,
        events: Some(vec![(2., 0)]),
        expanded: false,
        next_event: 0,
        start: 1.,
        end: Some(6.),
        preview: true,
        notice: "",
    };
    let mut c = Controls {
        playing: true,
        duration: 10.,
        position: 6.1,
        ..Default::default()
    };
    let ctx = Context::default();
    let _ = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(504., 68.))),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                edit.draw(ui, &mut c);
                assert!(ui.min_rect().width() <= 504.);
            });
        },
    );
    assert!(!c.playing && !edit.preview);
    assert_eq!(c.position, 6.);
}

#[test]
fn expanded_mixer_fits_minimum_transport() {
    let (queue, _rx) = mpsc::sync_channel(1);
    let mut edit = Editor::new(Arc::new(Source {
        settings: Settings::default(),
        file: PathBuf::new(),
        queue,
    }));
    edit.expanded = true;
    edit.events = Some(vec![(12., 0)]);
    edit.mixer.levels = vec![100; 8];
    edit.mixer.custom = true;
    let mut c = Controls {
        duration: 60.,
        volume: Some(1.),
        ..Default::default()
    };
    let ctx = Context::default();
    ctx.style_mut(|s| {
        s.spacing.button_padding = vec2(12., 7.);
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(15.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(14.));
    });
    for _ in 0..2 {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(540., 380.))),
                ..Default::default()
            },
            |ctx| {
                let panel = TopBottomPanel::bottom("transport")
                    .exact_height(280.)
                    .frame(Frame::new().inner_margin(Margin::symmetric(18, 8)))
                    .show(ctx, |ui| {
                        c.draw(ui, false, &mut None);
                        edit.draw(ui, &mut c);
                    });
                assert_eq!(panel.response.rect.min, pos2(0., 100.));
                assert_eq!(panel.response.rect.max, pos2(540., 380.));
            },
        );
    }
}
