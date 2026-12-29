use super::*;
mod review;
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
    review: review::Review,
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
            review: Default::default(),
            mixer: Mixer::default(),
            studio: Studio::new(),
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

    pub(super) fn playback_ended(&mut self, c: &mut Controls) {
        if self.studio.looping {
            c.position = if self.preview { self.start } else { 0. };
            c.playing = true;
        } else {
            self.preview = false;
            c.playing = false;
        }
    }

    pub(super) fn markers(&mut self, ui: &mut Ui, c: &mut Controls) {
        if !c.duration.is_finite() || c.duration <= 0. {
            return;
        }
        let events = self.events.get_or_insert_with(|| {
            media::markers(&self.source.file, c.duration).unwrap_or_default()
        });
        if let Some(time) = timeline::draw(
            ui,
            self.studio.filtered(events, c.duration),
            c,
            &mut self.next_event,
        ) {
            c.position = time;
            self.preview = false;
        }
    }

    pub(super) fn height(&self, available: f32) -> f32 {
        let markers = if self.events.as_ref().is_none_or(|e| !e.is_empty()) {
            30.
        } else {
            0.
        };
        markers
            + if self.expanded {
                if self.studio.tab == 0 {
                    250.
                } else {
                    (available * 0.4).clamp(240., 350.)
                }
            } else {
                126.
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
        let events = self.events.as_deref().unwrap_or_default();
        let expanded = self.expanded;
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 32.;
            if Icon::MarkIn.button(ui, "Set start at playhead").clicked() {
                self.start = c.position;
                self.preview = false;
                self.notice = "";
            }
            ui.label(
                RichText::new(format!("{}  -  {}", clock(self.start), clock(end)))
                    .monospace()
                    .color(SOFT),
            );
            if Icon::MarkOut.button(ui, "Set end at playhead").clicked() {
                self.end = Some(c.position);
                self.preview = false;
                self.notice = "";
            }
            ui.visuals_mut().selection.bg_fill = Color32::from_rgb(54, 82, 49);
            if ui
                .selectable_label(expanded, "Edit")
                .on_hover_text("Show or hide editing tools")
                .clicked()
            {
                self.expanded = !expanded;
                ui.ctx().request_repaint();
            }
            let end = self.end.unwrap_or(c.duration);
            let valid = (1.0..=21600.).contains(&(end - self.start));
            if ui
                .add_enabled(valid, |ui: &mut Ui| {
                    Icon::Preview.button(ui, "Preview selection")
                })
                .clicked()
            {
                self.preview = true;
                c.position = self.start;
                c.playing = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        valid,
                        Button::new(RichText::new("Save clip").color(SIDE))
                            .fill(GREEN)
                            .min_size(vec2(86., 32.)),
                    )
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
                            self.mixer.audio(),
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
                    muted(ui, format!("{:.1} s", end - self.start));
                } else {
                    ui.label(self.notice);
                }
            });
        });
        if expanded {
            ui.separator();
            let studio = &mut self.studio;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 22.;
                for (i, label) in ["Trim", "Playback", "Audio", "Highlights", "Review"]
                    .iter()
                    .enumerate()
                {
                    if studio::choice(ui, studio.tab == i, label) {
                        studio.tab = i;
                    }
                }
            });
            ui.add_space(4.);
            ScrollArea::vertical()
                .id_salt(studio.tab)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match studio.tab {
                        0 => studio.trim(ui, c, &mut self.start, &mut self.end),
                        1 => studio.playback(ui, c),
                        4 => {
                            if self.review.draw(ui, &self.source.file, c) {
                                self.preview = false;
                            }
                        }
                        2 => self.mixer.draw(ui, &self.source, c),
                        _ => {
                            if let Some(m) = studio.highlights(
                                ui,
                                c,
                                events,
                                &self.source,
                                &mut self.notice,
                                (self.start, self.end.unwrap_or(c.duration)),
                            ) {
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
    let mut eof = Controls {
        position: 10.,
        duration: 10.,
        ..Default::default()
    };
    edit.playback_ended(&mut eof);
    assert!(eof.playing && eof.position == 0.);
    edit.studio.looping = false;
    edit.playback_ended(&mut eof);
    assert!(!eof.playing);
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
    for i in 0..10 {
        edit.studio.tab = i / 2;
        let height = edit.height(380.);
        assert!(height <= 280.);
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(540., 380.))),
                ..Default::default()
            },
            |ctx| {
                let panel = TopBottomPanel::bottom("transport")
                    .exact_height(height)
                    .frame(Frame::new().inner_margin(Margin::symmetric(18, 8)))
                    .show(ctx, |ui| {
                        edit.markers(ui, &mut c);
                        c.draw(ui, false, &mut None);
                        edit.draw(ui, &mut c);
                    });
                assert_eq!(panel.response.rect.min, pos2(0., 380. - height));
                assert_eq!(panel.response.rect.max, pos2(540., 380.));
            },
        );
    }
}
