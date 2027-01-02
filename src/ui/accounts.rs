use super::*;
use crate::rank::accounts::{Action, Day, Key as AccountKey, SIDE as ICON, Snapshot, date, today};

#[derive(Default)]
pub(super) struct Panel {
    view: Snapshot,
    selected: Option<AccountKey>,
    confirm: bool,
    queue: usize,
    week: bool,
    icon: Option<TextureHandle>,
    inspected: Option<i32>,
    calendar: Option<(std::time::Instant, Option<i32>)>,
}

impl Panel {
    pub(super) fn update(&mut self, view: Snapshot) {
        let active = view.current.as_ref().map(|c| c.0);
        if self
            .selected
            .is_none_or(|key| !view.saved.iter().any(|a| a.key == key))
            || active != self.view.current.as_ref().map(|c| c.0)
                && view.saved.iter().any(|a| Some(a.key) == active)
            || view.saved.len() > self.view.saved.len()
        {
            self.selected = view
                .saved
                .iter()
                .find(|a| Some(a.key) == active)
                .or_else(|| view.saved.first())
                .map(|a| a.key);
            self.confirm = false;
            self.inspected = None;
        }
        self.icon = None;
        self.view = view;
    }

    pub(super) fn show(&mut self, ui: &mut Ui, tracking: bool) -> Option<Action> {
        let mut action = None;
        if let Some(error) = self.view.error {
            ui.colored_label(ui.visuals().warn_fg_color, error);
        }
        let records = &self.view.saved;
        let current = self.view.current.as_ref().filter(|_| tracking);
        if let Some((key, name)) = current.filter(|(key, _)| !records.iter().any(|a| a.key == *key))
        {
            ui.horizontal_wrapped(|ui| {
                ui.strong(name);
                if ui
                    .button("Remember account")
                    .on_hover_text(
                        "Save this name, icon and daily LP locally. Remove them here at any time.",
                    )
                    .clicked()
                {
                    action = Some(Action::Remember(*key));
                }
                muted(ui, "Save ranked progress on this PC");
            });
        }
        if records.is_empty() {
            if !tracking {
                muted(
                    ui,
                    "Enable LP tracking in League settings to remember Riot accounts.",
                );
            } else if current.is_none() {
                muted(
                    ui,
                    "Waiting for the local League client to identify your account.",
                );
            }
            return action;
        }
        ui.separator();
        let mut i = records
            .iter()
            .position(|a| Some(a.key) == self.selected)
            .unwrap_or(0);
        ui.horizontal_wrapped(|ui| {
            ui.heading(RichText::new("Ranked progress").strong());
            if self.icon.is_none()
                && let Some(pixels) = records[i].pixels()
            {
                self.icon = Some(ui.ctx().load_texture(
                    "profile",
                    ColorImage::from_rgba_unmultiplied([ICON, ICON], &pixels),
                    TextureOptions::LINEAR,
                ));
            }
            if let Some(texture) = &self.icon {
                ui.add(Image::new((texture.id(), vec2(32., 32.))).corner_radius(16));
            }
            ComboBox::from_id_salt("riot-account")
                .width(195.)
                .truncate()
                .show_index(ui, &mut i, records.len(), |n| &records[n].name);
            let a = &records[i];
            if self.selected != Some(a.key) {
                self.selected = Some(a.key);
                self.icon = None;
                self.confirm = false;
                self.inspected = None;
            }
            if current.is_some_and(|c| c.0 == a.key) {
                ui.colored_label(GREEN, "Connected");
            } else {
                muted(ui, format!("Seen {}", date(a.seen)));
            }
            if !self.confirm && ui.button("Remove").clicked() {
                self.confirm = true;
            }
        });
        let account = &records[i];
        if self.confirm {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "Remove {} and its LP history from this PC?",
                    account.name
                ));
                if ui.button("Cancel").clicked() {
                    self.confirm = false;
                }
                if ui.button("Remove account").clicked() {
                    self.confirm = false;
                    action = Some(Action::Remove(account.key));
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            for (n, label) in ["Solo/Duo", "Flex"].into_iter().enumerate() {
                if ui.selectable_value(&mut self.queue, n, label).changed() {
                    self.inspected = None;
                }
            }
            ui.add_space(12.);
            for (week, label) in [(true, "7 days"), (false, "30 days")] {
                if ui.selectable_value(&mut self.week, week, label).changed() {
                    self.inspected = None;
                }
            }
        });
        let now = std::time::Instant::now();
        let end = match self.calendar {
            Some((when, day)) if now.duration_since(when) < Duration::from_secs(30) => day,
            _ => {
                let day = today();
                self.calendar = Some((now, day));
                day
            }
        };
        let Some(end) = end else {
            muted(ui, "Check the system date to display rank history.");
            return action;
        };
        let start = end - if self.week { 6 } else { 29 };
        let history = &account.queues[self.queue];
        let days = window(history, start, end);
        if let (Some(first), Some(last)) = (days.first(), days.last()) {
            let change = last.last.total() - first.first.total();
            ui.horizontal_wrapped(|ui| {
                ui.strong(last.last.label());
                ui.label(format!("{change:+} LP")).on_hover_text(
                    "Change since the first reading in this period, including division changes.",
                );
                muted(
                    ui,
                    format!(
                        "Since {}   /   {} of {} days",
                        date(first.day).strftime("%d %b"),
                        days.len(),
                        end - start + 1
                    ),
                );
            });
            graph(ui, days, start, end, &mut self.inspected);
        } else if let Some(last) = history.last() {
            muted(
                ui,
                format!(
                    "No readings in this period. Last recorded {} on {}.",
                    last.last.label(),
                    date(last.day)
                ),
            );
        } else {
            muted(ui, "No rank recorded for this queue yet.");
        }
        ui.separator();
        muted(ui, "Recording library · All accounts");
        action
    }
}

fn window(history: &[Day], start: i32, end: i32) -> &[Day] {
    &history[history.partition_point(|d| d.day < start)..history.partition_point(|d| d.day <= end)]
}

fn graph(ui: &mut Ui, days: &[Day], start: i32, end: i32, inspected: &mut Option<i32>) {
    let baseline = days[0].first.total();
    let delta = |d: &Day| d.last.total() - baseline;
    let low = days.iter().map(delta).min().unwrap().min(0);
    let high = days.iter().map(delta).max().unwrap().max(0);
    let (low, high) = if low == high { (-1, 1) } else { (low, high) };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 100.), Sense::hover());
    let plot = Rect::from_min_max(rect.min + vec2(64., 12.), rect.max - vec2(24., 28.));
    let painter = ui.painter();
    let x = |day: i32| plot.left() + plot.width() * (day - start) as f32 / (end - start) as f32;
    let y = |value: i64| plot.bottom() - plot.height() * (value - low) as f32 / (high - low) as f32;
    let font = FontId::proportional(13.);
    for value in [low, high] {
        painter.hline(plot.x_range(), y(value), Stroke::new(1_f32, LINE));
        painter.text(
            pos2(plot.left() - 8., y(value)),
            Align2::RIGHT_CENTER,
            format!("{value:+}"),
            font.clone(),
            SOFT,
        );
    }
    if low < 0 && high > 0 {
        painter.hline(plot.x_range(), y(0), Stroke::new(1_f32, SOFT));
    }
    for day in [start, (start + end) / 2, end] {
        painter.text(
            pos2(x(day), plot.bottom() + 8.),
            Align2::CENTER_TOP,
            date(day).strftime("%d %b"),
            font.clone(),
            SOFT,
        );
    }
    let mut index = days
        .iter()
        .position(|d| Some(d.day) == *inspected)
        .unwrap_or(days.len() - 1);
    if let Some(p) = response.hover_pos() {
        index = days
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (p.x - x(a.day)).abs().total_cmp(&(p.x - x(b.day)).abs()))
            .unwrap()
            .0;
    }
    let mut prev = None;
    for (i, d) in days.iter().enumerate() {
        let point = pos2(x(d.day), y(delta(d)));
        if i == 0 && delta(d) != 0 {
            let opening = pos2(point.x, y(0));
            painter.line_segment([opening, point], Stroke::new(1.5_f32, accent(ui)));
            painter.circle_stroke(opening, 3., Stroke::new(1_f32, SOFT));
        }
        if let Some(left) = prev {
            painter.line_segment([left, point], Stroke::new(1.5_f32, accent(ui)));
        }
        painter.circle_filled(
            point,
            if i == index { 4.5 } else { 3. },
            if i == index { WHITE } else { accent(ui) },
        );
        prev = Some(point);
    }
    ui.horizontal_wrapped(|ui| {
        let picker = ComboBox::from_id_salt("rank-day").width(120.).show_index(
            ui,
            &mut index,
            days.len(),
            |i| date(days[i].day).to_string(),
        );
        let d = &days[index];
        ui.label(d.last.label());
        muted(
            ui,
            format!("{:+} LP that day", d.last.total() - d.first.total()),
        );
        if picker.changed() {
            *inspected = (index + 1 != days.len()).then_some(d.day);
        }
    });
}

#[test]
fn account_windows_use_calendar_days_and_exclude_future_readings() {
    let score = serde_json::from_value(serde_json::json!({"index":12,"lp":10})).unwrap();
    let history = [1, 2, 18, 25, 31, 32].map(|day| Day {
        day,
        first: score,
        last: score,
    });
    assert_eq!(window(&history, 2, 31).len(), 4);
    assert_eq!(window(&history, 25, 31).len(), 2);
    assert!(window(&history, 40, 46).is_empty());
    assert_eq!(date(0), jiff::civil::date(1970, 1, 1));
}
