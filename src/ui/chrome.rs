use super::*;

pub(super) fn titlebar(ctx: &Context, logo: &TextureHandle, engine: Engine) {
    let source = match engine {
        Engine::Obs => "OBS Replay Buffer",
        Engine::Amd => "Game capture   /   AMD",
        Engine::Nvidia => "Game capture   /   NVIDIA",
    };
    let suffix = if cfg!(debug_assertions) {
        "    ·    Development"
    } else {
        ""
    };
    window_bar(ctx, logo, &format!("{source}{suffix}"));
}

pub(super) fn window_bar(ctx: &Context, logo: &TextureHandle, caption: &str) {
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    TopBottomPanel::top("chrome")
        .exact_height(44.)
        .frame(Frame::new().fill(SIDE))
        .show(ctx, |ui| {
            let bar = ui.max_rect();
            let p = ui.painter();
            let left = bar.left_center();
            let logo_rect = Rect::from_center_size(left + vec2(30., 0.), Vec2::splat(28.));
            p.image(
                logo.id(),
                logo_rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                WHITE,
            );
            p.text(
                left + vec2(53., 0.),
                Align2::LEFT_CENTER,
                "RiftClips",
                FontId::proportional(19.),
                WHITE,
            );
            let shift = if bar.width() < 650. { 44. } else { 0. };
            for x in [185. - shift, 191. - shift] {
                p.line_segment(
                    [left + vec2(x, -8.), left + vec2(x - 7., 8.)],
                    Stroke::new(2_f32, GREEN),
                );
            }
            let mut job = text::LayoutJob::simple_singleline(
                caption.to_owned(),
                FontId::proportional(14.),
                SOFT,
            );
            job.wrap.max_width = (bar.width() - 375. + shift).max(1.);
            job.wrap.max_rows = 1;
            let galley = p.layout_job(job);
            p.galley(
                left + vec2(230. - shift, -galley.size().y / 2.),
                galley,
                SOFT,
            );
            let mut drag = bar.shrink(5.);
            drag.max.x = bar.right() - 138.;
            let r = ui.interact(drag, Id::new("drag window"), Sense::click_and_drag());
            if r.double_clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized))
            } else if r.drag_started_by(PointerButton::Primary) {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag)
            }
            for (i, (label, cmd)) in [
                ("Close", ViewportCommand::Close),
                (
                    if maximized { "Restore" } else { "Maximize" },
                    ViewportCommand::Maximized(!maximized),
                ),
                ("Minimize", ViewportCommand::Minimized(true)),
            ]
            .into_iter()
            .enumerate()
            {
                let c = bar.right_center() - vec2(23. + 46. * i as f32, 0.);
                let rect = Rect::from_center_size(c, vec2(46., 44.));
                let button = ui.interact(rect, Id::new(("window", i)), Sense::click());
                button.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
                if button.hovered() || button.has_focus() {
                    p.rect_filled(
                        rect,
                        0.,
                        if i == 0 {
                            Color32::from_rgb(177, 46, 57)
                        } else {
                            LINE
                        },
                    );
                }
                let pen = Stroke::new(1.35_f32, WHITE);
                let square = Rect::from_center_size(c, Vec2::splat(11.));
                match i {
                    0 => {
                        p.line_segment([square.left_top(), square.right_bottom()], pen);
                        p.line_segment([square.left_bottom(), square.right_top()], pen);
                    }
                    1 => {
                        if maximized {
                            p.rect_stroke(
                                square.translate(vec2(2., -2.)),
                                0.,
                                pen,
                                StrokeKind::Inside,
                            );
                        }
                        p.rect_stroke(square, 0., pen, StrokeKind::Inside);
                    }
                    _ => {
                        p.line_segment([square.left_center(), square.right_center()], pen);
                    }
                }
                if button.clicked() {
                    ctx.send_viewport_cmd(cmd)
                }
            }
        });
    if !maximized {
        resize(ctx)
    }
}

fn resize(ctx: &Context) {
    use ResizeDirection::*;
    let Some(pos) = ctx.pointer_hover_pos() else {
        return;
    };
    let r = ctx.viewport_rect();
    let (edge, cursor) = match (
        pos.x - r.left() < 5.,
        r.right() - pos.x < 5.,
        pos.y - r.top() < 5.,
        r.bottom() - pos.y < 5.,
    ) {
        (true, _, true, _) => (NorthWest, CursorIcon::ResizeNwSe),
        (_, true, true, _) => (NorthEast, CursorIcon::ResizeNeSw),
        (true, _, _, true) => (SouthWest, CursorIcon::ResizeNeSw),
        (_, true, _, true) => (SouthEast, CursorIcon::ResizeNwSe),
        (true, _, _, _) => (West, CursorIcon::ResizeHorizontal),
        (_, true, _, _) => (East, CursorIcon::ResizeHorizontal),
        (_, _, true, _) => (North, CursorIcon::ResizeVertical),
        (_, _, _, true) => (South, CursorIcon::ResizeVertical),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(edge));
    }
}
