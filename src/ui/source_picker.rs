use crate::audio::{LIMIT, Source};
use eframe::egui::*;

pub(super) fn show(
    ctx: &Context,
    sources: &mut Vec<Source>,
    available: &[Source],
    scanning: bool,
    refresh: &mut bool,
) -> bool {
    let dialog = Modal::new(Id::new("audio-sources")).show(ctx, |ui| {
        let screen = ctx.content_rect();
        ui.set_width((screen.width() - 64.).clamp(280., 540.));
        ui.set_height((screen.height() - 64.).clamp(180., 560.));
        ui.horizontal_wrapped(|ui| {
            ui.heading("Add audio source");
            if scanning || *refresh {
                ui.spinner();
                ui.label("Scanning devices…");
            } else if ui.button("Refresh devices").clicked() {
                *refresh = true;
            }
            if ui.button("Cancel").clicked() {
                ui.close();
            }
        });
        ui.separator();
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysVisible)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 5.;
                for source in std::iter::once(&Source::Microphone).chain(available) {
                    let ready = matches!(source, Source::Microphone) || !(scanning || *refresh);
                    let enabled = ready && sources.len() < LIMIT && !source.selected(sources);
                    let button = Button::new((source.label(), Atom::grow()))
                        .wrap()
                        .min_size(vec2(
                            ui.available_width() - ui.spacing().scroll.bar_width,
                            34.,
                        ));
                    let response = ui.add_enabled(enabled, button);
                    let response = if let Source::Application(path) = source {
                        response.on_hover_text(path.display().to_string())
                    } else {
                        response
                    };
                    if response.clicked() {
                        sources.push(source.clone());
                        ui.close();
                        break;
                    }
                }
            });
    });
    !dialog.should_close()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimum_window_shows_multiple_complete_device_rows() {
        let ctx = Context::default();
        ctx.style_mut(|style| {
            style.spacing.item_spacing = vec2(10., 9.);
            style.spacing.button_padding = vec2(12., 7.);
            style.spacing.interact_size.y = 30.;
        });
        let devices: Vec<_> = (0..24)
            .map(|i| Source::Endpoint {
                id: i.to_string(),
                label: format!("Input {i} · Microphone"),
                output: false,
            })
            .collect();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(860., 560.));
        let frame = || {
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    assert!(show(ctx, &mut vec![], &devices, false, &mut false));
                },
            )
        };
        // Allow the centered area to measure and position itself.
        frame();
        frame();
        let output = frame();
        let visible = output
            .shapes
            .iter()
            .filter(|shape| {
                matches!(&shape.shape, epaint::Shape::Text(text)
                if text.galley.text().starts_with("Input ")
                && screen.intersect(shape.clip_rect).contains_rect(text.visual_bounding_rect()))
            })
            .count();
        assert!(visible >= 8, "only {visible} device labels fit");
    }
}
