use super::*;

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
    events: Vec<(f64, usize)>,
    start: f64,
    end: Option<f64>,
    preview: bool,
    notice: &'static str,
}
impl Editor {
    pub fn new(source: Arc<Source>) -> Self {
        Self {
            mixer: Mixer::default(),
            events: media::markers(&source.file).unwrap_or_default(),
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
        let (rect, bar) = ui.allocate_exact_size(vec2(ui.available_width(), 16.), Sense::click());
        let x = |t: f64| rect.left() + rect.width() * (t / c.duration).clamp(0., 1.) as f32;
        ui.painter().rect_filled(rect, 2, LINE);
        if end > self.start {
            ui.painter().rect_filled(
                Rect::from_x_y_ranges(x(self.start)..=x(end), rect.y_range()),
                2,
                Color32::from_rgb(59, 85, 57),
            );
        }
        let cursor = bar.hover_pos().or_else(|| bar.interact_pointer_pos());
        let mut nearest = None;
        let mut distance = 8.;
        for &(time, kind) in &self.events {
            if time > c.duration {
                continue;
            }
            let point = pos2(x(time), rect.center().y);
            ui.painter().circle_filled(point, 4., GREEN);
            if let Some(p) = cursor
                && (p.x - point.x).abs() < distance
            {
                nearest = Some((time, kind));
                distance = (p.x - point.x).abs();
            }
        }
        ui.painter()
            .vline(x(c.position), rect.y_range(), Stroke::new(2_f32, WHITE));
        bar.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Jump to match event"));
        if let Some(p) = cursor {
            let time = nearest.map_or_else(
                || ((p.x - rect.left()) / rect.width()).clamp(0., 1.) as f64 * c.duration,
                |e| e.0,
            );
            if bar.clicked() {
                c.position = time;
                self.preview = false;
            }
            bar.on_hover_text(format!(
                "{}  {}",
                clock(time),
                nearest.map_or("Seek", |e| EVENTS[e.1])
            ));
        }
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
            ui.menu_button("Edit", |ui| {
                ui.set_width(275.);
                ui.horizontal(|ui| {
                    ui.label("In");
                    ui.add(
                        DragValue::new(&mut self.start)
                            .speed(0.01)
                            .range(0.0..=c.duration)
                            .suffix(" s"),
                    );
                    ui.label("Out");
                    ui.add(
                        DragValue::new(self.end.get_or_insert(c.duration))
                            .speed(0.01)
                            .range(0.0..=c.duration)
                            .suffix(" s"),
                    );
                });
                if ui.button("Whole video").clicked() {
                    self.start = 0.;
                    self.end = None;
                    self.preview = false;
                }
                ui.separator();
                self.mixer.draw(ui, &self.source);
            });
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
        events: vec![(2., 0)],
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
