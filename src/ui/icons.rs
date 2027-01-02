use super::*;

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Refresh,
    Close,
    Folder,
    Star,
    More,
    Share,
    MarkIn,
    MarkOut,
    Preview,
    Undo,
    Redo,
    Zoom,
    Repeat,
}

impl Icon {
    pub(super) fn button(self, ui: &mut Ui, label: &str) -> Response {
        self.draw(ui, label, None)
    }

    pub(super) fn toggle(self, ui: &mut Ui, label: &str, selected: &mut bool) {
        if self.draw(ui, label, Some(*selected)).clicked() {
            *selected = !*selected;
        }
    }

    fn draw(self, ui: &mut Ui, label: &str, selected: Option<bool>) -> Response {
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(32.), Sense::click());
        r.widget_info(|| match selected {
            Some(on) => WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), on, label),
            None => WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label),
        });
        let p = ui.painter();
        let hot = r.hovered() || r.has_focus();
        let on = selected.unwrap_or(false);
        if hot || on {
            p.rect_filled(
                rect,
                5,
                if hot {
                    LINE
                } else {
                    BG.lerp_to_gamma(accent(ui), 0.12)
                },
            );
        }
        if r.has_focus() {
            p.rect_stroke(rect, 5, Stroke::new(1.5_f32, WHITE), StrokeKind::Inside);
        }
        let c = rect.center();
        let color = if on {
            accent(ui)
        } else if hot {
            WHITE
        } else {
            SOFT
        };
        let stroke = Stroke::new(1.7_f32, color);
        let line = |pts: &[(f32, f32)]| {
            p.add(Shape::line(
                pts.iter().map(|&(x, y)| c + vec2(x, y)).collect(),
                stroke,
            ));
        };
        match self {
            Self::Close => {
                line(&[(-6., -6.), (6., 6.)]);
                line(&[(-6., 6.), (6., -6.)]);
            }
            Self::More => {
                for x in [-6., 0., 6.] {
                    p.circle_filled(c + vec2(x, 0.), 1.7, color);
                }
            }
            Self::Folder => line(&[
                (-9., 6.),
                (-9., -7.),
                (-2., -7.),
                (1., -4.),
                (9., -4.),
                (9., 6.),
                (-9., 6.),
            ]),
            Self::Star => {
                let points = (0..10)
                    .map(|i| {
                        let angle = std::f32::consts::PI * i as f32 / 5.;
                        c + vec2(angle.sin(), -angle.cos()) * if i % 2 == 0 { 10. } else { 5. }
                    })
                    .collect();
                p.add(Shape::closed_line(points, stroke));
            }
            Self::Share => {
                line(&[(-7., 0.), (6., -7.)]);
                line(&[(-7., 0.), (6., 7.)]);
                for v in [vec2(-7., 0.), vec2(6., -7.), vec2(6., 7.)] {
                    p.circle_filled(c + v, 3., color);
                }
            }
            Self::MarkIn | Self::MarkOut => {
                let d = if matches!(self, Self::MarkIn) {
                    1.
                } else {
                    -1.
                };
                line(&[(-4. * d, -8.), (-8. * d, -8.), (-8. * d, 8.), (-4. * d, 8.)]);
                line(&[(-4. * d, 0.), (8. * d, 0.)]);
                line(&[(3. * d, -5.), (8. * d, 0.), (3. * d, 5.)]);
            }
            Self::Preview => {
                for x in [-9., 9.] {
                    line(&[(x, -7.), (x, 7.)]);
                }
                p.add(Shape::convex_polygon(
                    vec![c + vec2(-4., -6.), c + vec2(6., 0.), c + vec2(-4., 6.)],
                    color,
                    Stroke::NONE,
                ));
            }
            Self::Undo | Self::Redo => {
                let d = if matches!(self, Self::Undo) { 1. } else { -1. };
                line(&[(-3. * d, -8.), (-8. * d, -3.), (-3. * d, 2.)]);
                line(&[
                    (-8. * d, -3.),
                    (3. * d, -3.),
                    (6. * d, -2.),
                    (8. * d, 1.),
                    (8. * d, 6.),
                ]);
            }
            Self::Zoom => {
                p.circle_stroke(c - vec2(2., 2.), 6., stroke);
                line(&[(2., 2.), (8., 8.)]);
                line(&[(-5., -2.), (1., -2.)]);
                line(&[(-2., -5.), (-2., 1.)]);
            }
            Self::Repeat => {
                for d in [-1., 1.] {
                    line(&[
                        (-8. * d, 1. * d),
                        (-8. * d, -3. * d),
                        (-6. * d, -5. * d),
                        (6. * d, -5. * d),
                    ]);
                    line(&[(3. * d, -9. * d), (7. * d, -5. * d), (3. * d, -d)]);
                }
            }
            Self::Refresh => {
                p.add(Shape::line(
                    (0..=24)
                        .map(|i| c + Vec2::angled(0.2 + i as f32 * 0.22) * 7.)
                        .collect(),
                    stroke,
                ));
                line(&[(6., -9.), (6., -4.), (1., -4.)]);
            }
        }
        r.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label)
    }
}
