use super::*;
use crate::events::Summary;

#[derive(Default, Clone, Copy)]
struct Stats {
    wins: usize,
    count: usize,
    kills: u64,
    deaths: u64,
    assists: u64,
    cs: u64,
    seconds: u64,
}

impl Stats {
    fn add(&mut self, game: Summary) {
        let Some(win) = game.outcome() else { return };
        self.count += 1;
        self.wins += usize::from(win);
        let (k, d, a) = game.kda();
        self.kills += u64::from(k);
        self.deaths += u64::from(d);
        self.assists += u64::from(a);
        if let Some((cs, seconds)) = game.farm() {
            self.cs += u64::from(cs);
            self.seconds += u64::from(seconds);
        }
    }

    fn value(self, metric: Metric) -> Option<f64> {
        match metric {
            Metric::Wins => Some(100. * self.wins as f64 / self.count as f64),
            Metric::Kda => Some((self.kills + self.assists) as f64 / self.deaths.max(1) as f64),
            Metric::Farm => (self.seconds > 0).then(|| self.cs as f64 * 60. / self.seconds as f64),
        }
    }

    fn label(self, metric: Metric) -> String {
        let Some(value) = self.value(metric) else {
            return "No CS data".into();
        };
        match metric {
            Metric::Wins => format!("{value:.0}% wins"),
            Metric::Kda => format!("{value:.2} KDA"),
            Metric::Farm => format!("{value:.1} CS/min"),
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Metric {
    #[default]
    Wins,
    Kda,
    Farm,
}

#[derive(Default)]
pub(super) struct Trends {
    limit: usize,
    cursor: usize,
    metric: Metric,
    total: Stats,
    bars: Vec<(Stats, String)>,
    record: String,
}

impl Trends {
    pub(super) fn rebuild(&mut self, games: &[Game]) {
        if self.limit == 0 {
            self.limit = 10;
        }
        let completed: Vec<_> = games
            .iter()
            .filter(|g| g.summary.outcome().is_some())
            .take(self.limit)
            .collect();
        self.total = Stats::default();
        self.bars.clear();
        let Some(latest) = completed.first() else {
            return;
        };
        let streak = completed
            .iter()
            .take_while(|g| g.summary.outcome() == latest.summary.outcome())
            .count();
        let outcome = if latest.summary.outcome() == Some(true) {
            "W"
        } else {
            "L"
        };
        // Keep the chart bounded even when the library spans years.
        for chunk in completed.chunks(completed.len().div_ceil(20)).rev() {
            let mut stats = Stats::default();
            for game in chunk {
                self.total.add(game.summary);
                stats.add(game.summary);
            }
            let Some((first, rest)) = chunk.split_first() else {
                continue;
            };
            let title = if let Some(last) = rest.last() {
                format!(
                    "{} to\n{}\n{}W  {}L",
                    last.title,
                    first.title,
                    stats.wins,
                    stats.count - stats.wins
                )
            } else {
                format!("{}\n{}", first.title, first.result)
            };
            self.bars.push((stats, title));
        }
        self.cursor = self.bars.len() - 1;
        let t = self.total;
        self.record = format!(
            "{}W  {}L     Streak  {streak}{outcome}     {}/{}/{} K/D/A",
            t.wins,
            t.count - t.wins,
            t.kills,
            t.deaths,
            t.assists
        );
    }

    pub(super) fn show(&mut self, ui: &mut Ui, games: &[Game]) {
        if self.total.count == 0 {
            muted(ui, "Trends appear after a saved match with a known result.");
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.heading(RichText::new("Performance").strong());
            for (n, name) in [(10, "Last 10"), (20, "Last 20"), (usize::MAX, "All saved")] {
                if ui.selectable_value(&mut self.limit, n, name).changed() {
                    self.rebuild(games);
                }
            }
        });
        ui.label(RichText::new(&self.record).color(SOFT)).on_hover_text("Completed saved matches in this range. Each match counts once, regardless of clip count.");
        ui.horizontal_wrapped(|ui| {
            for (metric, tip) in [
                (Metric::Wins, "Wins as a share of completed matches"),
                (
                    Metric::Kda,
                    "Kills plus assists divided by deaths, using one for zero deaths",
                ),
                (
                    Metric::Farm,
                    "Total CS divided by minutes in matches with a creep score",
                ),
            ] {
                ui.selectable_value(&mut self.metric, metric, self.total.label(metric))
                    .on_hover_text(tip);
            }
        });
        if self.total.value(self.metric).is_none() {
            return;
        }
        let max = if self.metric == Metric::Wins {
            100.
        } else {
            self.bars
                .iter()
                .filter_map(|(s, _)| s.value(self.metric))
                .fold(1_f64, f64::max)
                .ceil()
        };
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 98.));
        let response = ui.interact(
            rect,
            ui.make_persistent_id("performance-chart"),
            Sense::focusable_noninteractive(),
        );
        response.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Label,
                true,
                "Performance graph. Use left and right arrows to inspect matches.",
            )
        });
        if response.has_focus() {
            ui.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    response.id,
                    EventFilter {
                        horizontal_arrows: true,
                        ..Default::default()
                    },
                )
            });
            ui.input_mut(|input| {
                if input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                    self.cursor = self.cursor.saturating_sub(1);
                }
                if input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                    self.cursor = (self.cursor + 1).min(self.bars.len() - 1);
                }
            });
            ui.painter()
                .rect_stroke(rect, 3, Stroke::new(1_f32, accent(ui)), StrokeKind::Inside);
        }
        let painter = ui.painter();
        let plot = Rect::from_min_max(rect.min + vec2(48., 20.), rect.max - vec2(4., 24.));
        let step = plot.width() / self.bars.len() as f32;
        let font = FontId::proportional(13.);
        for fraction in [0., 0.5, 1.] {
            let y = plot.bottom() - fraction * plot.height();
            painter.hline(plot.x_range(), y, Stroke::new(1_f32, LINE));
            let value = max * f64::from(fraction);
            let unit = if self.metric == Metric::Wins { "%" } else { "" };
            painter.text(
                pos2(plot.left() - 8., y),
                Align2::RIGHT_CENTER,
                format!("{value}{unit}"),
                font.clone(),
                SOFT,
            );
        }
        let mut hover = None;
        let mut running = Stats::default();
        for (i, (stats, title)) in self.bars.iter().enumerate() {
            let x = plot.left() + step * (i as f32 + 0.5);
            running.wins += stats.wins;
            running.count += stats.count;
            let sample = if self.metric == Metric::Wins {
                running
            } else {
                *stats
            };
            let active = response
                .hover_pos()
                .map_or(response.has_focus() && self.cursor == i, |p| {
                    (p.x - x).abs() <= step / 2.
                });
            if active {
                hover = Some(format!("{title}\n{}", sample.label(self.metric)));
            }
            let Some(value) = sample.value(self.metric) else {
                painter.text(
                    pos2(x, plot.center().y),
                    Align2::CENTER_CENTER,
                    "-",
                    font.clone(),
                    SOFT,
                );
                continue;
            };
            let height = (plot.height() * (value / max) as f32).max(2.);
            let bar = Rect::from_center_size(
                pos2(x, plot.bottom() - height / 2.),
                vec2((step * 0.68).min(44.), height),
            );
            painter.rect_filled(
                bar,
                2,
                if active {
                    WHITE
                } else if value == 0. {
                    SOFT
                } else {
                    accent(ui)
                },
            );
            if self.metric == Metric::Wins && stats.count == 1 && step > 16. {
                painter.text(
                    pos2(x, plot.bottom() - height - 1.),
                    Align2::CENTER_BOTTOM,
                    if stats.wins == 1 { "W" } else { "L" },
                    font.clone(),
                    WHITE,
                );
            }
        }
        painter.text(
            plot.left_bottom() + vec2(0., 6.),
            Align2::LEFT_TOP,
            "Oldest",
            font.clone(),
            SOFT,
        );
        painter.text(
            plot.right_bottom() + vec2(0., 6.),
            Align2::RIGHT_TOP,
            "Latest",
            font.clone(),
            SOFT,
        );
        let caption = if self.metric == Metric::Wins {
            "Running win rate".into()
        } else if self.total.count == self.bars.len() {
            "One bar per match".into()
        } else {
            format!("Up to {} matches per bar", self.total.count.div_ceil(20))
        };
        painter.text(
            plot.center_bottom() + vec2(0., 6.),
            Align2::CENTER_TOP,
            caption,
            font,
            SOFT,
        );
        if let Some(text) = hover {
            if response.has_focus() {
                ui.label(text);
            } else {
                response.on_hover_text(text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn game(win: Option<bool>, cs: Option<u16>, seconds: u32) -> Game {
        let summary=serde_json::from_value(serde_json::json!({"kills":4,"deaths":0,"assists":3,"win":win,"seconds":seconds,"cs":cs})).unwrap();
        Game {
            summary,
            rows: vec![0, 1, 2],
            title: "Match".into(),
            result: summary.label(),
        }
    }

    #[test]
    fn dashboard_counts_each_completed_match_once_and_weights_farm_by_time() {
        let games = [
            game(None, Some(300), 60),
            game(Some(true), Some(10), 60),
            game(Some(false), Some(20), 180),
            game(Some(true), None, 600),
            game(Some(true), Some(5), 0),
        ];
        let mut trends = Trends::default();
        trends.rebuild(&games);
        assert_eq!(trends.total.count, 4);
        assert_eq!(trends.total.value(Metric::Wins), Some(75.));
        assert_eq!(trends.total.value(Metric::Farm), Some(7.5));
        assert_eq!(trends.total.value(Metric::Kda), Some(28.));
        assert_eq!(trends.bars[0].0.value(Metric::Farm), None);
        assert_eq!(trends.bars.last().unwrap().0.value(Metric::Farm), Some(10.));
    }

    #[test]
    fn dashboard_graph_keeps_focus_while_inspecting_history() {
        let ctx = Context::default();
        let games = [game(Some(true), None, 60), game(Some(false), None, 60)];
        let mut trends = Trends::default();
        trends.rebuild(&games);
        let mut graph = Id::NULL;
        for (frame, key) in [None, None, Some(Key::ArrowLeft), Some(Key::ArrowRight)]
            .into_iter()
            .enumerate()
        {
            let mut input = RawInput::default();
            if let Some(key) = key {
                input.events.push(Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    graph = ui.make_persistent_id("performance-chart");
                    if frame == 0 {
                        ui.memory_mut(|m| m.request_focus(graph));
                    }
                    trends.show(ui, &games);
                });
            });
            assert!(ctx.memory(|m| m.has_focus(graph)));
            assert_eq!(trends.cursor, usize::from(frame != 2));
        }
    }

    #[test]
    fn dashboard_limits_history_and_bounds_chart_work() {
        let games: Vec<_> = (0..101).map(|i| game(Some(i < 10), None, 50)).collect();
        let mut trends = Trends::default();
        for (limit, count) in [(0, 10), (20, 20), (usize::MAX, 101)] {
            trends.limit = limit;
            trends.rebuild(&games);
            assert_eq!(trends.total.count, count);
            assert_eq!(trends.total.wins, 10);
            assert!(trends.bars.len() <= 20);
            assert_eq!(
                trends.bars.iter().map(|(s, _)| s.count).sum::<usize>(),
                count
            );
        }
        trends.rebuild(&[]);
        assert!(trends.bars.is_empty());
        assert_eq!(trends.total.count, 0);
    }
}
