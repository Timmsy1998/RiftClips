mod editor;
mod fallback;
mod preview;
use super::*;
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

// Deferred viewport callbacks are Send + Sync, but the COM player must
// stay on the native event loop thread. Only one clip can be open.
thread_local! {
    static VIDEO: RefCell<Option<Session>> = const { RefCell::new(None) };
}

struct Session {
    start: Option<f64>,
    editor: editor::Editor,
    video: native::Video,
    preview: preview::ScrubPreview,
    scrub: Option<f64>,
    last: Option<Controls>,
}

const OPEN: u8 = 0;
const CLOSED: u8 = 1;
const FAILED: u8 = 2;

pub(super) struct Player {
    pub(super) start: Option<f64>,
    file: PathBuf,
    title: String,
    status: Arc<AtomicU8>,
    fallback: fallback::Playback,
    source: Option<Arc<editor::Source>>,
}
impl Player {
    pub fn new(file: PathBuf, title: String) -> Self {
        Self {
            start: None,
            file,
            title,
            fallback: fallback::Playback::Idle,
            source: None,
            status: Arc::new(AtomicU8::new(OPEN)),
        }
    }
    pub fn poll(
        &mut self,
        ctx: &Context,
        logo: &TextureHandle,
        settings: &Settings,
        queue: &mpsc::SyncSender<Work>,
        previews: &mpsc::SyncSender<ThumbJob>,
    ) -> anyhow::Result<bool> {
        self.source.get_or_insert_with(|| {
            Arc::new(editor::Source {
                file: self.file.clone(),
                settings: settings.clone(),
                queue: queue.clone(),
            })
        });
        match self.status.load(Ordering::Acquire) {
            CLOSED => Ok(true),
            FAILED => self.fallback.finished(&self.file),
            _ => {
                self.show(ctx, logo, previews.clone());
                Ok(false)
            }
        }
    }

    fn show(&self, ctx: &Context, logo: &TextureHandle, previews: mpsc::SyncSender<ThumbJob>) {
        let (file, title, status, logo) = (
            self.file.clone(),
            self.title.clone(),
            self.status.clone(),
            logo.clone(),
        );
        let source = self.source.as_ref().unwrap().clone();
        let start = self.start;
        ctx.show_viewport_deferred(
            ViewportId::from_hash_of("player"),
            ViewportBuilder::default()
                .with_title(native::TITLE)
                .with_decorations(false)
                .with_inner_size([960., 732.])
                .with_min_inner_size([540., 380.]),
            move |ctx, _| {
                if status.load(Ordering::Acquire) != OPEN {
                    return;
                }
                let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                let close = ctx.input(|i| {
                    i.viewport().close_requested() || (!fullscreen && i.key_pressed(Key::Escape))
                });
                let result = VIDEO.with_borrow_mut(|video| {
                    if close {
                        return Ok(());
                    }
                    let session = match video {
                        Some(session) => session,
                        None => video.insert(Session {
                            start,
                            video: native::Video::open(&file)?,
                            editor: editor::Editor::new(source.clone()),
                            preview: preview::ScrubPreview::default(),
                            scrub: None,
                            last: None,
                        }),
                    };
                    render(ctx, session, &logo, &title, fullscreen, &previews)
                });
                if close || result.is_err() {
                    VIDEO.set(None);
                    status.store(if close { CLOSED } else { FAILED }, Ordering::Release);
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
            },
        );
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.status.store(CLOSED, Ordering::Release);
        VIDEO.set(None);
    }
}

fn render(
    ctx: &Context,
    session: &mut Session,
    logo: &TextureHandle,
    title: &str,
    fullscreen: bool,
    previews: &mpsc::SyncSender<ThumbJob>,
) -> anyhow::Result<()> {
    if !fullscreen {
        chrome::window_bar(ctx, logo, title);
    }
    // The native video child window always paints over egui. Reserve space
    // for the expanded editor in both the video bounds and the transport.
    let height = session.editor.height(ctx.available_rect().height());
    let mut area = ctx.available_rect();
    area.max.y -= height;
    let defer = native::in_send_message();
    if !defer {
        session.last = session.video.update(area, ctx.pixels_per_point())?;
    }
    let before = session.last;
    let mut controls = before.unwrap_or_default();
    if !defer
        && controls.duration > 0.0
        && let Some(t) = session.start.take()
        && t < controls.duration
    {
        controls.position = t;
    }
    if !defer && before.is_some() && session.video.take_ended() {
        session.editor.playback_ended(&mut controls);
    }
    let mut toggle =
        ctx.input(|i| i.key_pressed(Key::F) || (fullscreen && i.key_pressed(Key::Escape)));
    TopBottomPanel::bottom("transport")
        .exact_height(height)
        .frame(
            Frame::new()
                .fill(SIDE)
                .inner_margin(Margin::symmetric(18, 8)),
        )
        .show(ctx, |ui| {
            ui.add_enabled_ui(before.is_some(), |ui| {
                ui.spacing_mut().item_spacing.y = 6.;
                session.editor.markers(ui, &mut controls);
                let (fullscreen_clicked, target) =
                    controls.draw(ui, fullscreen, &mut session.scrub);
                toggle |= fullscreen_clicked;
                session
                    .preview
                    .show(ui, target, &session.editor.source, previews);
                session.editor.draw(ui, &mut controls);
            });
        });
    CentralPanel::default()
        .frame(Frame::new().fill(Color32::BLACK))
        .show(ctx, |ui| {
            if before.is_none() {
                ui.centered_and_justified(|ui| ui.spinner());
            } else if ui
                .interact(ui.max_rect(), ui.id().with("video"), Sense::click())
                .clicked()
            {
                controls.playing = !controls.playing;
            }
        });
    if toggle {
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!fullscreen));
    }
    if defer {
        ctx.request_repaint_after(Duration::from_millis(16));
    } else if let Some(before) = before
        && !session.video.apply(&before, &controls)?
    {
        session.editor.notice = "Unsupported";
    }
    ctx.request_repaint_after(Duration::from_millis(100));
    Ok(())
}

#[derive(Default, Clone, Copy)]
pub(super) struct Controls {
    pub playing: bool,
    pub rate: f32,
    pub step: bool,
    pub position: f64,
    pub duration: f64,
    pub volume: Option<f32>,
    pub muted: bool,
}

fn clock(seconds: f64) -> String {
    let seconds = seconds as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn icon(
    ui: &mut Ui,
    label: &str,
    primary: bool,
    draw: impl FnOnce(&Painter, Pos2, Stroke),
) -> bool {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(36.), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let p = ui.painter();
    if primary || r.hovered() || r.has_focus() {
        p.rect_filled(rect, 7, if primary { accent(ui) } else { LINE });
    }
    if r.has_focus() {
        p.rect_stroke(
            rect.expand(2.),
            8,
            Stroke::new(1_f32, WHITE),
            StrokeKind::Outside,
        );
    }
    draw(
        p,
        rect.center(),
        Stroke::new(1.8_f32, if primary { SIDE } else { WHITE }),
    );
    r.on_hover_text(label)
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
}

impl Controls {
    fn seek(&mut self, delta: f64) {
        if self.duration > 0. {
            self.position = (self.position + delta).clamp(0., self.duration);
        }
    }
    fn toggle_mute(&mut self) {
        if let Some(volume) = &mut self.volume {
            if *volume == 0. {
                *volume = 0.5;
                self.muted = false;
            } else {
                self.muted = !self.muted;
            }
        }
    }

    fn draw(
        &mut self,
        ui: &mut Ui,
        fullscreen: bool,
        scrub: &mut Option<f64>,
    ) -> (bool, Option<(Rect, f64)>) {
        let focus = ui.memory(|m| m.focused().is_some());
        if !focus && ui.input(|i| i.key_pressed(Key::Space)) {
            self.playing = !self.playing;
        }
        if !focus && ui.input(|i| i.key_pressed(Key::ArrowLeft)) {
            self.seek(-5.);
        }
        if !focus && ui.input(|i| i.key_pressed(Key::ArrowRight)) {
            self.seek(5.);
        }
        if ui.input(|i| i.key_pressed(Key::M)) {
            self.toggle_mute();
        }
        ui.spacing_mut().item_spacing = vec2(8., 6.);
        ui.spacing_mut().interact_size.y = 20.;
        ui.spacing_mut().slider_width = ui.available_width();
        let visuals = ui.visuals_mut();
        let selection = visuals.selection.bg_fill;
        visuals.selection.bg_fill = visuals.selection.stroke.color;
        visuals.widgets.inactive.bg_fill = LINE;
        visuals.widgets.inactive.fg_stroke.color = WHITE;
        let mut position = scrub.unwrap_or(self.position);
        let seek = ui.add_enabled(
            self.duration > 0.,
            Slider::new(&mut position, 0.0..=self.duration.max(0.))
                .show_value(false)
                .handle_shape(style::HandleShape::Circle)
                .smart_aim(false)
                .trailing_fill(true),
        );
        seek.widget_info(|| WidgetInfo::slider(ui.is_enabled(), position, "Playback position"));
        // Preview while dragging, issue a single native seek on release.
        if seek.is_pointer_button_down_on() {
            *scrub = Some(position);
        } else if scrub.take().is_some() || seek.changed() {
            self.position = position;
        }
        let target = if self.duration <= 0. || seek.rect.width() <= seek.rect.height() {
            None
        } else if scrub.is_some() {
            Some((seek.rect, position))
        } else {
            seek.hover_pos().map(|pos| {
                let track = seek.rect.shrink2(vec2(seek.rect.height() / 2., 0.));
                let fraction = remap_clamp(pos.x, track.x_range(), 0.0..=1.0);
                (seek.rect, f64::from(fraction) * self.duration)
            })
        };
        let toggle = ui
            .horizontal(|ui| {
                self.playback_buttons(ui);
                ui.label(
                    RichText::new(format!("{}  /  {}", clock(position), clock(self.duration)))
                        .monospace()
                        .color(SOFT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let toggle = fullscreen_button(ui, fullscreen);
                    self.audio_controls(ui);
                    toggle
                })
                .inner
            })
            .inner;
        ui.visuals_mut().selection.bg_fill = selection;
        // There is no frame at the exclusive end of the stream.
        let target = target.map(|(rect, t)| (rect, t.min((self.duration - 0.05).max(0.))));
        (toggle, target)
    }
    fn playback_buttons(&mut self, ui: &mut Ui) {
        let playing = self.playing;
        if icon(
            ui,
            if playing {
                "Pause (Space)"
            } else {
                "Play (Space)"
            },
            true,
            |p, c, s| {
                if playing {
                    for x in [-3.5, 3.5] {
                        p.rect_filled(
                            Rect::from_center_size(c + vec2(x, 0.), vec2(4., 15.)),
                            1,
                            s.color,
                        );
                    }
                } else {
                    p.add(Shape::convex_polygon(
                        vec![c + vec2(-5., -8.), c + vec2(8., 0.), c + vec2(-5., 8.)],
                        s.color,
                        Stroke::NONE,
                    ));
                }
            },
        ) {
            self.playing = !playing;
        }
        for (dir, label) in [(-1., "Back 5 seconds"), (1., "Forward 5 seconds")] {
            if icon(ui, label, false, |p, c, s| {
                for x in [-4., 3.] {
                    p.add(Shape::line(
                        vec![
                            c + vec2(dir * (x - 3.), -6.),
                            c + vec2(dir * (x + 3.), 0.),
                            c + vec2(dir * (x - 3.), 6.),
                        ],
                        s,
                    ));
                }
            }) {
                self.seek(dir as f64 * 5.);
            }
        }
    }

    fn audio_controls(&mut self, ui: &mut Ui) {
        if let Some(volume) = &mut self.volume {
            ui.spacing_mut().slider_width = (ui.available_width() - 44.).clamp(40., 94.);
            let mut level = if self.muted { 0. } else { *volume };
            let r = ui.add(
                Slider::new(&mut level, 0.0..=1.)
                    .show_value(false)
                    .handle_shape(style::HandleShape::Circle)
                    .smart_aim(false)
                    .trailing_fill(true),
            );
            r.widget_info(|| WidgetInfo::slider(ui.is_enabled(), level as f64, "Volume"));
            if r.changed() {
                *volume = level;
                self.muted = false;
            }
            let silent = self.muted || *volume == 0.;
            if icon(
                ui,
                if silent { "Unmute (M)" } else { "Mute (M)" },
                false,
                |p, c, s| {
                    p.rect_filled(
                        Rect::from_center_size(c - vec2(7., 0.), vec2(5., 7.)),
                        1,
                        s.color,
                    );
                    p.add(Shape::convex_polygon(
                        vec![
                            c + vec2(-7., -3.),
                            c + vec2(0., -8.),
                            c + vec2(0., 8.),
                            c + vec2(-7., 3.),
                        ],
                        s.color,
                        Stroke::NONE,
                    ));
                    if silent {
                        for y in [-3., 3.] {
                            p.line_segment([c + vec2(4., y), c + vec2(10., -y)], s);
                        }
                    } else {
                        for r in [5., 9.] {
                            p.add(Shape::line(
                                (-4..=4)
                                    .map(|i| c + Vec2::angled(i as f32 * 0.18) * r)
                                    .collect(),
                                s,
                            ));
                        }
                    }
                },
            ) {
                self.toggle_mute();
            }
        }
    }
}

fn fullscreen_button(ui: &mut Ui, fullscreen: bool) -> bool {
    icon(
        ui,
        if fullscreen {
            "Exit fullscreen (Esc)"
        } else {
            "Fullscreen (F)"
        },
        false,
        |p, c, s| {
            for x in [-1., 1.] {
                for y in [-1., 1.] {
                    let (a, b) = if fullscreen { (3., 8.) } else { (8., 3.) };
                    p.add(Shape::line(
                        vec![
                            c + vec2(x * b, y * a),
                            c + vec2(x * a, y * a),
                            c + vec2(x * a, y * b),
                        ],
                        s,
                    ));
                }
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_and_mute_respect_limits() {
        let mut c = Controls {
            duration: 3.,
            volume: Some(0.8),
            ..Default::default()
        };
        c.seek(5.);
        assert_eq!(c.position, 3.);
        c.seek(-5.);
        assert_eq!(c.position, 0.);
        c.toggle_mute();
        assert!(c.muted);
        c.toggle_mute();
        assert_eq!(c.volume, Some(0.8));
        c.volume = Some(0.);
        c.toggle_mute();
        assert!(!c.muted && c.volume.unwrap() > 0.);
        c.volume = None;
        c.toggle_mute();
        assert!(!c.muted);
    }

    #[test]
    fn controls_fit_and_respond_at_minimum_width() {
        let ctx = Context::default();
        let mut scrub = None;
        let mut controls = Controls {
            duration: 60.,
            volume: Some(1.),
            ..Default::default()
        };
        let mut frame = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 80.))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default()
                    .frame(Frame::new().inner_margin(Margin::symmetric(18, 8)))
                    .show(ctx, |ui| {
                        controls.draw(ui, false, &mut scrub);
                        assert!(ui.min_rect().width() <= 444.);
                        assert!(ui.min_rect().height() <= 64.);
                    });
            });
            controls
        };
        frame(vec![]);
        let mut click = |x, y| {
            let pos = pos2(x, y);
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(vec![Event::PointerMoved(pos)]);
            let down = frame(vec![button(true)]);
            (down, frame(vec![button(false)]))
        };
        assert!(click(36., 52.).1.playing);
        let (down, up) = click(240., 18.);
        assert_eq!(down.position, 0.);
        assert!((up.position - 30.).abs() < 0.2);
        assert!(click(298., 52.).1.muted);
        let adjusted = click(370., 52.).1;
        assert!(!adjusted.muted);
        assert!((0.3..0.7).contains(&adjusted.volume.unwrap()));

        // A fast drag may deliver its last motion and release in one frame.
        let button = |x, pressed| Event::PointerButton {
            pos: pos2(x, 18.),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let start = adjusted.position;
        frame(vec![Event::PointerMoved(pos2(100., 18.))]);
        assert_eq!(frame(vec![button(100., true)]).position, start);
        assert_eq!(
            frame(vec![Event::PointerMoved(pos2(200., 18.))]).position,
            start
        );
        let end = frame(vec![
            Event::PointerMoved(pos2(346., 18.)),
            button(346., false),
        ]);
        assert!((end.position - 45.).abs() < 0.3, "{}", end.position);
    }
}
