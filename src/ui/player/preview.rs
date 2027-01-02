use super::*;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct ScrubPreview {
    hovered: Option<(u64, f64)>,
    pending: Option<(u64, mpsc::Receiver<Option<ColorImage>>)>,
    frames: VecDeque<(u64, Option<TextureHandle>)>,
}

impl ScrubPreview {
    pub(super) fn show(
        &mut self,
        ui: &Ui,
        target: Option<(Rect, f64)>,
        source: &editor::Source,
        queue: &mpsc::SyncSender<ThumbJob>,
    ) {
        if let Some((tick, rx)) = &self.pending
            && let Ok(image) = rx.try_recv().or_else(|e| match e {
                mpsc::TryRecvError::Disconnected => Ok(None),
                e => Err(e),
            })
        {
            let texture = image.map(|im| ui.ctx().load_texture("seek", im, TextureOptions::LINEAR));
            if self.frames.len() == 12 {
                self.frames.pop_front();
            }
            self.frames.push_back((*tick, texture));
            self.pending = None;
        }
        let Some((slider, seconds)) = target.filter(|(r, _)| r.width() >= 136.) else {
            self.hovered = None;
            return;
        };
        let tick = (seconds * 2.) as u64;
        let now = ui.input(|i| i.time);
        if self.hovered.is_none_or(|(last, _)| last != tick) {
            self.hovered = Some((tick, now));
        }
        // Native video covers egui above the transport. Paint below the rail
        // without intercepting input or moving the playback buttons.
        let x = ui.input(|i| i.pointer.latest_pos().map_or(slider.center().x, |p| p.x));
        let centre = x.clamp(slider.left() + 68., slider.right() - 68.);
        let rect = Rect::from_min_size(pos2(centre - 64., slider.bottom() + 3.), vec2(128., 72.));
        let p = ui
            .ctx()
            .layer_painter(LayerId::new(Order::Tooltip, ui.id().with("scrub")));
        let frame = self.frames.iter().find(|(key, _)| *key == tick);
        if frame.is_some() {
            p.rect_filled(rect.expand(2.), 3, BG);
        }
        match frame {
            Some((_, Some(texture))) => {
                p.image(
                    texture.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            Some((_, None)) => {
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "No preview",
                    FontId::proportional(13.),
                    SOFT,
                );
            }
            None => {
                // Coalesce pointer motion. At most one decode per player can
                // occupy the shared thumbnail queue. Never paint a stale frame.
                if self.pending.is_none()
                    && self.hovered.is_some_and(|(_, start)| now - start >= 0.12)
                {
                    let (tx, rx) = mpsc::sync_channel(1);
                    let job = ThumbJob {
                        path: source.file.clone(),
                        settings: source.settings.clone(),
                        seek: Some((tick, tx)),
                    };
                    if queue.try_send(job).is_ok() {
                        self.pending = Some((tick, rx));
                    }
                }
            }
        }
        let label = if frame.is_some() {
            rect.center_bottom() - vec2(0., 11.)
        } else {
            rect.center_top() + vec2(0., 11.)
        };
        p.rect_filled(
            Rect::from_center_size(label, vec2(86., 20.)),
            3,
            Color32::from_black_alpha(205),
        );
        p.text(
            label,
            Align2::CENTER_CENTER,
            format!("{}.{:01}", clock(seconds), (seconds.fract() * 10.) as u8),
            FontId::monospace(13.),
            WHITE,
        );
    }
}

#[test]
fn scrub_preview_coalesces_motion_and_reuses_frames() {
    let ctx = Context::default();
    let (tx, rx) = mpsc::sync_channel(1);
    let source = editor::Source {
        settings: Settings::default(),
        file: PathBuf::new(),
        queue: mpsc::sync_channel(1).0,
    };
    let mut preview = ScrubPreview::default();
    let mut draw = |time, width, position| {
        let input = RawInput {
            time: Some(time),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let rail = Rect::from_min_size(Pos2::ZERO, vec2(width, 20.));
                preview.show(ui, Some((rail, position)), &source, &tx);
            });
        });
    };
    draw(0., 100., 2.);
    draw(0.2, 420., 2.);
    draw(0.3, 420., 2.1);
    assert!(rx.try_recv().is_err());
    draw(0.34, 420., 2.3);
    let (tick, response) = rx.try_recv().unwrap().seek.unwrap();
    assert_eq!(tick, 4);
    draw(0.4, 420., 5.);
    draw(0.6, 420., 5.);
    assert!(rx.try_recv().is_err());
    response
        .try_send(Some(ColorImage::new([1, 1], vec![WHITE])))
        .unwrap();
    draw(0.7, 420., 5.);
    let (tick, response) = rx.try_recv().unwrap().seek.unwrap();
    assert_eq!(tick, 10);
    drop(response);
    draw(0.8, 420., 2.);
    draw(1., 420., 2.);
    assert!(rx.try_recv().is_err());
    assert!(preview.pending.is_none());
    assert_eq!(preview.frames.len(), 2);
}
