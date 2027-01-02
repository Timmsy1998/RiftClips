use super::*;

use config::Accent;

fn colour(accent: Accent) -> Color32 {
    match accent {
        Accent::Lime => GREEN,
        Accent::Sky => Color32::from_rgb(120, 211, 255),
        Accent::Violet => Color32::from_rgb(202, 176, 255),
        Accent::Peach => Color32::from_rgb(255, 181, 137),
    }
}

pub(super) fn appearance(ui: &mut Ui, draft: &mut Settings) {
    let before = (draft.accent, draft.high_contrast);
    ui.horizontal_wrapped(|ui| {
        ui.strong("Accent colour");
        for (value, label) in [
            (Accent::Lime, "Lime"),
            (Accent::Sky, "Sky"),
            (Accent::Violet, "Violet"),
            (Accent::Peach, "Peach"),
        ] {
            ui.selectable_value(
                &mut draft.accent,
                value,
                RichText::new(label).color(colour(value)),
            );
        }
    });
    ui.checkbox(&mut draft.high_contrast, "High contrast controls");
    if before != (draft.accent, draft.high_contrast) {
        contrast(ui.ctx(), draft.high_contrast, draft.accent);
    }
}

pub(super) fn contrast(ctx: &Context, enabled: bool, choice: Accent) {
    let tint = colour(choice);
    ctx.style_mut(|style| {
        let visuals = &mut style.visuals;
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
        ] {
            widget.corner_radius = CornerRadius::same(5);
        }
        visuals.widgets.inactive.bg_stroke = if enabled {
            Stroke::new(1.5_f32, WHITE)
        } else {
            Stroke::new(1_f32, Color32::from_rgb(66, 73, 86))
        };
        visuals.widgets.hovered.bg_stroke = if enabled {
            Stroke::new(2_f32, tint)
        } else {
            Visuals::dark().widgets.hovered.bg_stroke
        };
        visuals.selection.stroke = Stroke::new(1_f32, tint);
        visuals.selection.bg_fill = BG.lerp_to_gamma(tint, if enabled { 0.30 } else { 0.21 });
        visuals.override_text_color = Some(if enabled { Color32::WHITE } else { WHITE });
    });
}

pub(super) fn events(ui: &mut Ui, draft: &mut Settings) {
    if draft.other_game() {
        use crate::banners::Game;
        ui.checkbox(&mut draft.banners, "Save automatic highlights");
        if draft.game == Game::Tft {
            muted(
                ui,
                "TFT match end when local game data or a matching placement is available.",
            );
        } else {
            muted(
                ui,
                "Automatic highlights for this game currently require English Windows OCR.",
            );
        }
        ui.add_enabled(
            draft.banners,
            Checkbox::new(
                &mut draft.ocr_fallback,
                "Use local OCR for missing events across supported games",
            ),
        );
        ui.label(match draft.game {
            Game::Valorant => {
                "Round results, spike planted, ace, clutch, flawless and match results"
            }
            Game::Tft => "Augment and portal selection, victory and defeat",
            Game::Siege => "Round results, defuser planted and match results",
            Game::League => unreachable!(),
        });
        muted(
            ui,
            "OCR clips use 20 s before · 5 s after. English Windows OCR can miss or misread banners. No text is saved.",
        );
        if draft.record_match() {
            ui.checkbox(
                &mut draft.match_clips,
                "Save event clips during full recordings",
            );
        }
        return;
    }

    muted(
        ui,
        "Set the time before and after each event. Clips must be 1 to 90 seconds long.",
    );
    ui.checkbox(&mut draft.dynamic_clips,"Dynamic clip length").on_hover_text("Include the lead-in to nearby combat and allow at least five seconds after a play. Up to 90 seconds, subject to available replay history.");
    ui.checkbox(
        &mut draft.allied_objectives,
        "Include allied objective captures",
    )
    .on_hover_text(
        "Use enabled objective and structure timings for teammates too. Steals remain personal.",
    );
    let width = (ui.available_width() * 0.36).clamp(155., 300.);
    for (group, indices) in [
        ("Combat", 0..7),
        ("Steals", 7..9),
        ("Milestones", 9..11),
        ("Objectives", 11..14),
        ("Structures", 14..16),
        ("Key moments", 16..EVENTS.len()),
    ] {
        ui.add_space(14.);
        Grid::new(("rules", group))
            .min_col_width(82.)
            .spacing([18., 10.])
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_min_width(width);
                    ui.strong(group);
                });
                for title in ["Before", "After", "Duration"] {
                    muted(ui, title);
                }
                ui.end_row();
                for &key in &EVENTS[indices] {
                    let Some(r) = draft.rules.get_mut(key) else {
                        ui.colored_label(ui.visuals().error_fg_color, format!("{key} unavailable"));
                        ui.end_row();
                        continue;
                    };
                    let response = ui.checkbox(&mut r.enabled, key);
                    let hint = match key {
                        "Fight" => Some("Two different victims within 12 seconds. You must be involved in both plays."),
                        "Shutdown" => Some("End an enemy streak of at least three kills. Gold bounties are unavailable."),
                        "Comeback" => Some("Help secure two kills within 20 seconds without dying, cutting a deficit of at least five team kills by two or more."),
                        "Close escape" => Some("Drop from at least 25% health to 10% or less in three seconds, then survive five seconds without further damage."),
                        _ => None,
                    };
                    if let Some(hint) = hint {
                        response.on_hover_text(hint);
                    }
                    for (value, max, side) in [
                        (&mut r.before, 75, "before"),
                        (&mut r.after, 30, "after"),
                    ] {
                        let control = ui.add_sized(
                            [76., 32.],
                            DragValue::new(value).range(0..=max).suffix(" s"),
                        );
                        control.on_hover_text(format!("{key} seconds {side}"));
                    }
                    let total = r.before + r.after;
                    if (1..=90).contains(&total) {
                        ui.label(format!("{total} s"));
                    } else {
                        ui.colored_label(ui.visuals().error_fg_color, format!("{total} s (invalid)"));
                    }
                    ui.end_row();
                }
            });
    }
}

pub(super) fn windows(ui: &mut Ui, draft: &mut Settings, tray_available: bool, logon_failed: bool) {
    ui.strong("Windows sign-in");
    ui.add_enabled(
        !cfg!(debug_assertions),
        Checkbox::new(
            &mut draft.start_with_windows,
            "Start RiftClips with Windows",
        ),
    );
    if cfg!(debug_assertions) {
        muted(ui, "Development builds leave Windows startup unchanged.");
    } else if logon_failed {
        ui.label("Windows startup could not be updated. Check permissions or another RiftClips startup entry, then save again.");
    }
    ui.add_space(14.);
    ui.strong("Closing the window");
    ui.checkbox(&mut draft.close_to_tray, "Close to system tray");
    muted(
        ui,
        if !tray_available {
            "The tray is unavailable. Closing the window will quit RiftClips."
        } else if draft.close_to_tray {
            "Recording continues in the background. Choose Quit RiftClips to exit."
        } else {
            "Closing the window quits RiftClips and stops recording."
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_options_fit_narrow_settings_and_setup() {
        let mut draft = Settings::default();
        for width in [360., 560.] {
            let output = Context::default().run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 400.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        windows(ui, &mut draft, true, true);
                        assert!(ui.min_rect().width() <= width);
                    });
                },
            );
            for label in ["Start RiftClips with Windows", "Close to system tray"] {
                assert!(
                    output
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == label))
                );
            }
        }
    }

    #[test]
    fn missing_rule_does_not_block_event_settings() {
        let ctx = Context::default();
        let mut draft = Settings::default();
        assert!(draft.rules.remove(EVENTS[0]).is_some());
        let output = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| events(ui, &mut draft));
        });
        assert!(
            output.shapes.iter().any(
                |shape| matches!(&shape.shape, Shape::Text(t) if t.galley.text() == EVENTS[1])
            )
        );
    }

    #[test]
    fn event_timings_fit_narrow_windows() {
        let ctx = Context::default();
        let mut draft = Settings::default();
        for pass in 0..2 {
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(560., 1600.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        events(ui, &mut draft);
                        assert!(ui.min_rect().width() <= 560.);
                    });
                },
            );
            let headings: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    Shape::Text(t) if t.galley.text() == "Before" => Some(t.pos.x),
                    _ => None,
                })
                .collect();
            if pass == 1 {
                assert_eq!(headings.len(), 6);
                assert!(headings.iter().all(|left| *left == headings[0]));
            }
        }
    }

    #[test]
    fn contrast_can_be_previewed_and_restored() {
        let ctx = Context::default();
        ctx.set_visuals(Visuals::dark());
        contrast(&ctx, false, Accent::Lime);
        let initial = ctx.style().visuals.clone();
        contrast(&ctx, true, Accent::Sky);
        assert_eq!(
            ctx.style().visuals.selection.stroke.color,
            colour(Accent::Sky)
        );
        assert_ne!(
            initial.widgets.inactive.bg_stroke,
            ctx.style().visuals.widgets.inactive.bg_stroke
        );
        contrast(&ctx, false, Accent::Lime);
        assert_eq!(initial, ctx.style().visuals);
    }

    #[test]
    fn save_shortcut_respects_open_popups() {
        let ctx = Context::default();
        let input = RawInput {
            modifiers: Modifiers::CTRL,
            events: vec![Event::Key {
                key: Key::S,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::CTRL,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            let popup = Id::new("options");
            Popup::open_id(ctx, popup);
            assert!(!shortcut(ctx, Key::S));
            Popup::close_id(ctx, popup);
            assert!(shortcut(ctx, Key::S));
            assert!(!shortcut(ctx, Key::S));
        });
    }
}
