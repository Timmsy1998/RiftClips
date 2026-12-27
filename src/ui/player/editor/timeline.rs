use super::*;
use crate::events::marker_label;

const SIZE: f32 = 24.;

pub(super) fn draw(
    ui: &mut Ui,
    events: &[(f64, usize)],
    start: f64,
    end: f64,
    c: &Controls,
    next: &mut usize,
) -> Option<f64> {
    let (rect, bar) = ui.allocate_exact_size(vec2(ui.available_width(), SIZE), Sense::click());
    if rect.width() < SIZE {
        return None;
    }
    let x = |t: f64| rect.left() + rect.width() * (t / c.duration).clamp(0., 1.) as f32;
    let p = ui.painter();
    let rail = rect.shrink2(vec2(0., 5.));
    p.rect_filled(rail, 2, LINE);
    if end > start {
        p.rect_filled(
            Rect::from_x_y_ranges(x(start)..=x(end), rail.y_range()),
            2,
            Color32::from_rgb(59, 85, 57),
        );
    }
    let mut jump = None;
    let mut i = 0;
    while i < events.len() {
        let center = x(events[i].0).clamp(rect.left() + SIZE / 2., rect.right() - SIZE / 2.);
        let mut limit = i + 1;
        // Keep a full hit target at both edges. Repeated clicks step through a cluster.
        while limit < events.len()
            && x(events[limit].0).min(rect.right() - SIZE / 2.) < center + SIZE
        {
            limit += 1;
        }
        let index = if (i..limit).contains(next) { *next } else { i };
        let (time, kind) = events[index];
        let name = marker_label(kind).unwrap_or("Event");
        let point = pos2(center, rect.center().y);
        let hit = Rect::from_center_size(point, Vec2::splat(SIZE));
        let r = ui.interact(hit, bar.id.with(i), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
        p.circle_filled(point, 11., SIDE);
        if r.hovered() || r.has_focus() {
            p.circle_stroke(point, 11., Stroke::new(1.5_f32, WHITE));
        }
        glyph(p, point, kind, name);
        if limit - i > 1 {
            p.circle_filled(point + vec2(8., -8.), 3., GREEN);
        }
        if r.clicked() {
            jump = Some(time);
            *next = if index + 1 == limit { i } else { index + 1 };
        }
        r.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_ui(|ui| {
                ui.label(format!("{}  {name}", clock(time)));
                if limit - i > 1 {
                    ui.small(format!(
                        "{} of {} · Click to cycle",
                        index - i + 1,
                        limit - i
                    ));
                }
            });
        i = limit;
    }
    p.vline(x(c.position), rect.y_range(), Stroke::new(1.5_f32, WHITE));
    if bar.clicked()
        && jump.is_none()
        && let Some(pos) = bar.interact_pointer_pos()
    {
        jump = Some(((pos.x - rect.left()) / rect.width()).clamp(0., 1.) as f64 * c.duration);
    }
    jump
}

fn glyph(p: &Painter, c: Pos2, kind: usize, name: &str) {
    let gold = Color32::from_rgb(255, 201, 96);
    let red = Color32::from_rgb(255, 125, 120);
    let blue = Color32::from_rgb(125, 203, 255);
    let line = |a, b, color| {
        p.line_segment([c + a, c + b], Stroke::new(2_f32, color));
    };
    match name {
        "Kill" | "First blood" | "Shutdown" | "Ace" => {
            let color = match name {
                "First blood" => red,
                "Shutdown" => gold,
                _ => GREEN,
            };
            for d in [-1., 1.] {
                line(vec2(-6. * d, 6.), vec2(6. * d, -6.), color);
                line(vec2(-6. * d, 1.), vec2(-d, 6.), color);
            }
        }
        "Double kill" | "Triple kill" | "Quadra kill" | "Pentakill" => {
            p.text(
                c,
                Align2::CENTER_CENTER,
                format!("{}×", kind + 1),
                FontId::proportional(13.),
                GREEN,
            );
        }
        "Death" | "Round lost" | "Match defeat" | "Defeat" => {
            p.circle_filled(c - vec2(0., 1.), 6., red);
            for x in [-2.5, 2.5] {
                p.circle_filled(c + vec2(x, 0.), 1.6, SIDE);
                line(vec2(x, 3.), vec2(x, 7.), red);
            }
        }
        "Assist" => {
            line(vec2(-6., 0.), vec2(6., 0.), blue);
            line(vec2(0., -6.), vec2(0., 6.), blue);
        }
        "Turret kill" => {
            for x in [-5., 0., 5.] {
                line(vec2(x, -6.), vec2(x, -2.), gold);
            }
            line(vec2(-6., -2.), vec2(6., -2.), gold);
            p.rect_filled(
                Rect::from_center_size(c + vec2(0., 2.), vec2(7., 8.)),
                1,
                gold,
            );
        }
        "Dragon kill" | "Dragon steal" | "Baron kill" | "Baron steal" | "Herald kill" => {
            let color = if name.ends_with("steal") { GREEN } else { gold };
            for d in [-1., 1.] {
                line(vec2(d * 6., -6.), vec2(d * 3., -2.), color);
            }
            p.text(
                c + vec2(0., 1.),
                Align2::CENTER_CENTER,
                &name[..1],
                FontId::proportional(13.),
                color,
            );
        }
        "Round won" | "Match victory" | "Victory" | "Flawless" | "Clutch" => {
            line(vec2(-6., 0.), vec2(-2., 5.), GREEN);
            line(vec2(-2., 5.), vec2(6., -5.), GREEN);
        }
        _ => {
            p.add(Shape::convex_polygon(
                vec![
                    c + vec2(0., -7.),
                    c + vec2(6., 0.),
                    c + vec2(0., 7.),
                    c + vec2(-6., 0.),
                ],
                gold,
                Stroke::NONE,
            ));
        }
    }
}

#[test]
fn click_each_cluster_member_and_seek_between_icons() {
    let ctx = Context::default();
    let mut next = 0;
    let mut click = |x| {
        let pos = pos2(x, 12.);
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut jump = None;
        for event in [Event::PointerMoved(pos), button(true), button(false)] {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500., 40.))),
                    events: vec![event],
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        jump = draw(
                            ui,
                            &[(0., 0), (1., 5), (85., 3), (100., 7)],
                            0.,
                            100.,
                            &Controls {
                                duration: 100.,
                                ..Default::default()
                            },
                            &mut next,
                        );
                    });
                },
            );
        }
        jump.unwrap()
    };
    assert_eq!(click(10.), 0.);
    assert_eq!(click(10.), 1.);
    assert_eq!(click(10.), 0.);
    assert_eq!(click(250.), 50.);
    assert_eq!(click(426.), 85.);
    assert_eq!(click(494.), 100.);
}
