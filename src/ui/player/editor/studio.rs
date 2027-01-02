use super::*;
use crate::events::marker_label;
use media::highlights::{self, Moment};

#[derive(Default)]
pub(super) struct Studio {
    pub tab: usize,
    pub looping: bool,
    filter: usize,
    fights: bool,
    visible: Vec<(f64, usize)>,
    ranked: Vec<Moment>,
    custom: Vec<Moment>,
    cached: Option<(usize, bool, f64)>,
    zoom: bool,
    undo: Vec<(f64, Option<f64>)>,
    redo: Vec<(f64, Option<f64>)>,
    restoring: bool,
    dragging: bool,
}

pub(super) fn choice(ui: &mut Ui, on: bool, text: &str) -> bool {
    let r = ui.add(
        Button::new(RichText::new(text).color(if on { accent(ui) } else { SOFT }))
            .frame(false)
            .min_size(vec2(0., 30.)),
    );
    if on {
        ui.painter().hline(
            r.rect.x_range(),
            r.rect.bottom(),
            Stroke::new(2_f32, accent(ui)),
        );
    }
    r.clicked()
}

fn insert_trim(
    picks: &mut Vec<Moment>,
    (start, end): (f64, f64),
    duration: f64,
) -> Result<(), &'static str> {
    if picks.len() >= 5 {
        return Err("Reel full");
    }
    if !(0.0..=duration.min(86400.)).contains(&end)
        || start < 0.
        || !(1.0..=35.).contains(&(end - start))
    {
        return Err("Use 1–35 s");
    }
    if picks.iter().any(|m| start < m.end && end > m.start) {
        return Err("Overlapping trim");
    }
    let index = picks.partition_point(|m| m.start < start);
    picks.insert(
        index,
        Moment {
            start,
            end,
            score: 0,
            peak: 0,
            fight: false,
        },
    );
    Ok(())
}

#[test]
fn custom_reels_keep_disjoint_trims_in_order() {
    let mut picks = vec![];
    for range in [(20., 25.), (0., 20.), (35., 36.), (40., 75.)] {
        insert_trim(&mut picks, range, 80.).unwrap();
    }
    for range in [(24., 27.), (30., 30.5), (36., 81.), (-1., 0.), (76., 81.)] {
        assert!(insert_trim(&mut picks, range, 80.).is_err());
    }
    insert_trim(&mut picks, (25., 30.), 80.).unwrap();
    assert!(insert_trim(&mut picks, (30., 32.), 80.).is_err());
    assert_eq!(
        picks.iter().map(|m| m.start).collect::<Vec<_>>(),
        [0., 20., 25., 35., 40.]
    );
}

fn queue_reel(source: &Source, events: &[(f64, usize)], picks: Vec<Moment>) -> &'static str {
    let markers = highlights::rebase(events, &picks);
    match source.queue.try_send(Work::Reel(
        source.file.clone(),
        source.settings.clone(),
        picks,
        markers,
    )) {
        Ok(()) => "Queued",
        Err(std::sync::mpsc::TrySendError::Full(_)) => "Busy",
        Err(std::sync::mpsc::TrySendError::Disconnected(_)) => "Export unavailable",
    }
}

impl Studio {
    pub fn new() -> Self {
        Self {
            looping: true,
            ..Default::default()
        }
    }

    pub fn filtered(&mut self, events: &[(f64, usize)], duration: f64) -> &[(f64, usize)] {
        let key = (self.filter, self.fights, duration);
        if self.cached != Some(key) {
            self.visible.clear();
            self.visible
                .extend(events.iter().copied().filter(|&(_, k)| match self.filter {
                    1 => matches!(k,0..=6|9|10|18..=20),
                    2 => matches!(k, 7 | 8 | 11..=13 | 21 | 24),
                    3 => matches!(k, 14 | 15),
                    4 => k >= 16,
                    _ => true,
                }));
            if self.fights {
                self.ranked = highlights::moments(events, duration);
                self.ranked.retain(|m| {
                    let first = self.visible.partition_point(|e| e.0 < m.start);
                    self.visible.get(first).is_some_and(|e| e.0 < m.end)
                });
                self.ranked.retain(|m| m.fight);
                let mut spans = self.ranked.clone();
                spans.sort_by(|a, b| a.start.total_cmp(&b.start));
                let mut i = 0;
                self.visible.retain(|&(t, _)| {
                    while i < spans.len() && spans[i].end <= t {
                        i += 1;
                    }
                    i < spans.len() && spans[i].start <= t
                });
            } else {
                self.ranked = highlights::moments(&self.visible, duration);
            }
            self.cached = Some(key);
        }
        &self.visible
    }

    pub fn highlights(
        &mut self,
        ui: &mut Ui,
        c: &mut Controls,
        events: &[(f64, usize)],
        source: &Source,
        notice: &mut &'static str,
        trim: (f64, f64),
    ) -> Option<Moment> {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Add current trim").clicked() {
                *notice = insert_trim(&mut self.custom, trim, c.duration)
                    .err()
                    .unwrap_or("");
            }
            if ui
                .add_enabled(
                    !self.custom.is_empty(),
                    Button::new(format!("Save custom reel ({}/5)", self.custom.len())),
                )
                .clicked()
            {
                *notice = queue_reel(source, events, self.custom.clone());
            }
        });
        ui.small("Choose a moment or set In and Out in Trim. Add up to five separate sections of 1–35 s in video order.");
        let mut selected = None;
        self.custom.retain(|m| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(format!("{} – {}", clock(m.start), clock(m.end)))
                    .clicked()
                {
                    selected = Some(*m);
                }
                !ui.small_button("Remove").clicked()
            })
            .inner
        });
        if events.is_empty() {
            return selected;
        }
        ui.horizontal_wrapped(|ui| {
            for (i, name) in ["All", "Combat", "Objectives", "Structures", "Other games"]
                .iter()
                .enumerate()
            {
                if choice(ui, self.filter == i, name) {
                    self.filter = i;
                }
            }
            ui.checkbox(&mut self.fights, "Fights only").on_hover_text(
                "Two combat events within 12 seconds, excluding simultaneous awards",
            );
        });
        self.filtered(events, c.duration);
        if self.ranked.is_empty() {
            ui.label("No matching highlights. Try another filter.");
            return selected;
        }
        ui.horizontal_wrapped(|ui| {
            let prev = self.visible.iter().rev().find(|e| e.0 < c.position - 0.1);
            let next = self.visible.iter().find(|e| e.0 > c.position + 0.1);
            for (name, target) in [("Previous event", prev), ("Next event", next)] {
                if ui
                    .add_enabled(target.is_some(), Button::new(name))
                    .clicked()
                    && let Some(&(time, _)) = target
                {
                    c.position = time;
                    c.playing = false;
                }
            }
            if ui
                .button(format!("Save top {} as reel", self.ranked.len().min(5)))
                .clicked()
            {
                *notice = queue_reel(source, events, highlights::best(&self.ranked));
            }
        });
        ui.small("Reels keep the original audio tracks.");
        for m in &self.ranked {
            let label = marker_label(m.peak).unwrap_or("Event");
            let tag = if m.fight { "Fight / " } else { "" };
            if ui
                .button(format!(
                    "{} - {}     {tag}{label}     {} pts",
                    clock(m.start),
                    clock(m.end),
                    m.score
                ))
                .clicked()
            {
                selected = Some(*m);
            }
        }
        selected
    }

    pub fn playback(&mut self, ui: &mut Ui, c: &mut Controls) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Speed");
            for rate in [0.25, 0.5, 1., 1.5, 2.] {
                if choice(ui, c.rate == rate, &format!("{rate}x")) {
                    c.rate = rate;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Back 1 s").clicked() {
                c.seek(-1.);
            }
            if ui.button("Forward 1 s").clicked() {
                c.seek(1.);
            }
            c.step = ui
                .add_enabled(!c.playing, Button::new("Next frame"))
                .on_hover_text("Pause to step one frame")
                .clicked();
            Icon::Repeat.toggle(ui, "Loop playback", &mut self.looping);
        });
    }
    pub fn remember(&mut self, previous: (f64, Option<f64>), changed: bool, down: bool) {
        if changed && !self.restoring && !self.dragging {
            if self.undo.len() == 64 {
                self.undo.remove(0);
            }
            self.undo.push(previous);
            self.redo.clear();
        }
        self.restoring = false;
        self.dragging = down && (changed || self.dragging);
    }
    pub fn trim(&mut self, ui: &mut Ui, c: &Controls, start: &mut f64, end: &mut Option<f64>) {
        let mut out = end.unwrap_or(c.duration);
        ui.horizontal_wrapped(|ui| {
            for (label, value) in [("In", &mut *start), ("Out", &mut out)] {
                ui.label(label);
                ui.add(
                    DragValue::new(value)
                        .speed(0.01)
                        .range(0.0..=c.duration)
                        .suffix(" s"),
                );
            }
            if ui
                .add_enabled(!self.undo.is_empty(), |ui: &mut Ui| {
                    Icon::Undo.button(ui, "Undo trim")
                })
                .clicked()
                && let Some(prev) = self.undo.pop()
            {
                self.redo.push((*start, *end));
                (*start, *end) = prev;
                out = end.unwrap_or(c.duration);
                self.restoring = true;
            }
            if ui
                .add_enabled(!self.redo.is_empty(), |ui: &mut Ui| {
                    Icon::Redo.button(ui, "Redo trim")
                })
                .clicked()
                && let Some(next) = self.redo.pop()
            {
                self.undo.push((*start, *end));
                (*start, *end) = next;
                out = end.unwrap_or(c.duration);
                self.restoring = true;
            }
            Icon::Repeat.toggle(ui, "Loop playback", &mut self.looping);
            if ui.button("Whole video").clicked() {
                *start = 0.;
                out = c.duration;
            }
            Icon::Zoom.toggle(ui, "Zoom to playhead", &mut self.zoom);
        });
        let span = if self.zoom {
            c.duration.min(30.)
        } else {
            c.duration
        };
        let left = (c.position - span / 2.).clamp(0., c.duration - span);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
        let rail = r.shrink2(vec2(8., 8.));
        let x = |t: f64| rail.left() + rail.width() * ((t - left) / span).clamp(0., 1.) as f32;
        ui.painter().rect_filled(rail, 2, LINE);
        if out > *start {
            ui.painter().rect_filled(
                Rect::from_x_y_ranges(x(*start)..=x(out), rail.y_range()),
                2,
                Color32::from_rgb(59, 85, 57),
            );
        }
        ui.painter()
            .vline(x(c.position), r.y_range(), Stroke::new(1_f32, WHITE));
        for (label, t) in [("In", &mut *start), ("Out", &mut out)] {
            let handle = Rect::from_center_size(pos2(x(*t), r.center().y), vec2(14., 28.));
            let hit = ui
                .interact(handle, ui.id().with(label), Sense::drag())
                .on_hover_cursor(CursorIcon::ResizeHorizontal);
            ui.painter()
                .rect_filled(handle, 2, if hit.hovered() { WHITE } else { accent(ui) });
            if hit.dragged()
                && let Some(p) = hit.interact_pointer_pos()
            {
                *t = left + span * ((p.x - rail.left()) / rail.width()).clamp(0., 1.) as f64;
            }
        }
        *end = (out != c.duration).then_some(out);
    }
}

#[test]
fn filters_keep_objectives_inside_fights() {
    let events = [(2., 0), (5., 1), (6., 11), (32., 11), (55., 14)];
    let mut studio = Studio {
        filter: 2,
        ..Default::default()
    };
    assert_eq!(studio.filtered(&events, 60.), [(6., 11), (32., 11)]);
    studio.fights = true;
    assert_eq!(studio.filtered(&events, 60.), [(6., 11)]);
    assert_eq!(studio.ranked.len(), 1);
    studio.filter = 3;
    assert!(studio.filtered(&events, 60.).is_empty());
    assert!(studio.ranked.is_empty());
}
#[test]
fn trim_history_coalesces_drag_and_clears_redo() {
    let mut s = Studio::default();
    s.redo.push((5., None));
    s.remember((0., None), true, true);
    s.remember((1., None), true, true);
    s.remember((2., None), false, false);
    assert_eq!(s.undo, [(0., None)]);
    assert!(s.redo.is_empty());
    s.remember((2., None), true, false);
    assert_eq!(s.undo.len(), 2);
}
