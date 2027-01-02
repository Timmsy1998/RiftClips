use super::*;
use std::time::Instant;

pub(super) struct Splash {
    pub recorder_ready: bool,
    started: Instant,
    motion: bool,
}

impl Splash {
    pub fn new() -> Self {
        Self {
            recorder_ready: false,
            started: Instant::now(),
            motion: setup::motion_enabled(),
        }
    }

    pub fn status(&self, scanning: bool) -> Option<&'static str> {
        match (scanning, self.recorder_ready) {
            (true, false) => Some("Preparing your library and recorder"),
            (true, true) => Some("Loading your library"),
            (false, false) => Some("Starting the recorder"),
            (false, true) => None,
        }
    }

    pub fn show(&self, ctx: &Context, logo: &TextureHandle, status: &str) {
        let frame = Frame::new().fill(SIDE).inner_margin(12);
        CentralPanel::default().frame(frame).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                let drag =
                    ui.allocate_response(vec2(ui.available_width() - 44., 36.), Sense::drag());
                if drag.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                if Icon::Close.button(ui, "Quit RiftClips").clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            });
            let center = ui.max_rect().center();
            ui.vertical_centered(|ui| {
                ui.add_space((center.y - ui.cursor().top() - 112.).max(0.));
                ui.image((logo.id(), Vec2::splat(84.)));
                ui.label(RichText::new("RiftClips").size(32.).color(WHITE));
                ui.add_space(14.);
                let (track, _) = ui.allocate_exact_size(vec2(248., 4.), Sense::hover());
                ui.painter().rect_filled(track, 2, LINE);
                let elapsed = self.started.elapsed();
                let phase = if self.motion {
                    ctx.request_repaint_after(Duration::from_millis(40));
                    0.5 - 0.5 * (elapsed.as_secs_f32() * 4.).cos()
                } else {
                    0.5
                };
                let bar = Rect::from_min_size(
                    track.min + vec2(phase * (track.width() - 64.), 0.),
                    vec2(64., track.height()),
                );
                ui.painter().rect_filled(bar, 2, accent(ui));
                ui.add_space(4.);
                ui.label(RichText::new(status).color(SOFT));
                if elapsed >= Duration::from_secs(15) {
                    ui.label("Startup is taking longer than usual.");
                }
            });
            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .size(13.)
                        .color(SOFT),
                );
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_both_workers_in_either_order() {
        let mut splash = Splash::new();
        assert!(splash.status(true).is_some());
        assert!(splash.status(false).is_some());
        splash.recorder_ready = true;
        assert!(splash.status(true).is_some());
        assert!(splash.status(false).is_none());
    }
}
