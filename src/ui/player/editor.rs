use super::*;
mod timeline;

pub(super) struct Source {
    pub file: PathBuf,
    pub settings: Settings,
    pub queue: mpsc::SyncSender<Work>,
}

mod mixer;
mod studio;
use mixer::Mixer;
use studio::Studio;

pub(super) struct Editor {
    mixer: Mixer,
    studio: Studio,
    source: Arc<Source>,
    events: Option<Vec<(f64, usize)>>,
    pub(super) expanded: bool,
    next_event: usize,
    start: f64,
    end: Option<f64>,
    preview: bool,
    pub(super) notice: &'static str,
}
impl Editor {
    pub fn new(source: Arc<Source>) -> Self {
        Self {
            mixer: Mixer::default(),
            studio: Studio::default(),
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
        let previous = (self.start, self.end);
        let end = self.end.unwrap_or(c.duration);
        if self.preview && self.studio.looping && c.position >= end {
            c.position = self.start;
            c.playing = true;
        } else if self.preview && (!c.playing || c.position >= end || c.position < self.start) {
            if c.position >= end {
                c.position = end;
                c.playing = false;
            }
            self.preview = false;
        }
        let events = self.events.get_or_insert_with(|| {
            media::markers(&self.source.file, c.duration).unwrap_or_default()
        });
        if let Some(time) = timeline::draw(
            ui,
            self.studio.filtered(events, c.duration),
            self.start,
            end,
            c,
            &mut self.next_event,
        ) {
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
                            self.mixer.mix()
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
            let studio = &mut self.studio;
            ui.horizontal_wrapped(|ui| {
                for (i, label) in ["Trim", "Playback", "Audio", "Highlights"]
                    .iter()
                    .enumerate()
                {
                    if studio::choice(ui, studio.tab == i, label) {
                        studio.tab = i;
                    }
                }
            });
            ScrollArea::vertical()
                .id_salt(studio.tab)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match studio.tab {
                        0 => studio.trim(ui, c, &mut self.start, &mut self.end),
                        1 => studio.playback(ui, c),
                        2 => self.mixer.draw(ui, &self.source, c),
                        _ => {
                            if let Some(m) =
                                studio.highlights(ui, c, events, &self.source, &mut self.notice)
                            {
                                self.start = m.start;
                                self.end = Some(m.end);
                                c.position = m.start;
                                c.playing = false;
                                self.preview = false;
                            }
                        }
                    }
                });
        }
        self.studio.remember(
            previous,
            previous != (self.start, self.end),
            ui.input(|i| i.pointer.primary_down()),
        );
        if previous != (self.start, self.end) {
            self.preview = false;
            self.notice = "";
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
    let mut edit = Editor::new(source);
    edit.events = Some(vec![(2., 0)]);
    edit.start = 1.;
    edit.end = Some(6.);
    edit.preview = true;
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
    edit.studio.looping = true;
    edit.preview = true;
    let _ = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| edit.draw(ui, &mut c));
    });
    assert_eq!(c.position, 1.);
    assert!(c.playing && edit.preview);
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
    for i in 0..8 {
        edit.studio.tab = i / 2;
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
