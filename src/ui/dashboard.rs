use super::*;
mod trends;

struct Game {
    summary: crate::events::Summary,
    // Indices into the current library snapshot, in playback order.
    rows: Vec<usize>,
    title: String,
    result: String,
}

#[derive(Default)]
pub(super) struct Dashboard {
    pub(super) bytes: u64,
    trends: trends::Trends,
    clips: usize,
    matches: usize,
    recent: Vec<usize>,
    games: Vec<Game>,
    // Zero follows the latest game. Older selections follow their folder across scans.
    selected: usize,
}

impl Dashboard {
    pub(super) fn refresh(&mut self, old: &[Clip], clips: &[Clip]) {
        let pinned = (self.selected != 0).then(|| &old[self.games[self.selected].rows[0]].group);
        *self = Self {
            trends: std::mem::take(&mut self.trends),
            ..Default::default()
        };
        let mut start = 0;
        for group in clips.chunk_by(|a, b| a.group == b.group) {
            let mut rows = Vec::new();
            for (offset, clip) in group.iter().enumerate() {
                if clip.export {
                    continue;
                }
                self.bytes = self.bytes.saturating_add(clip.bytes);
                if clip.is_match() {
                    self.matches += 1;
                } else {
                    self.clips += 1;
                }
                let index = start + offset;
                if self.recent.len() < 12 {
                    self.recent.push(index);
                }
                if clip.summary.is_some() {
                    rows.push(index);
                }
            }
            start += group.len();
            let Some(&index) = rows.first() else { continue };
            let clip = &clips[index];
            let Some(summary) = clip.summary else {
                continue;
            };
            if pinned == Some(&clip.group) {
                self.selected = self.games.len();
            }
            rows.reverse();
            // Keep every full recording accessible, including numbered duplicates.
            rows.sort_by_key(|&i| !clips[i].is_match());
            let d = &clip.details;
            self.games.push(Game {
                summary,
                rows,
                title: format!(
                    "{}    {}    {}    {}",
                    d.match_name, d.queue, d.day, d.started
                ),
                result: summary.label(),
            });
        }
        self.trends.rebuild(&self.games);
    }

    fn header(
        &mut self,
        ui: &mut Ui,
        clips: &[Clip],
        sheets: &mut HashMap<usize, TextureHandle>,
        page: &mut Page,
    ) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("Clips    {}", self.clips)).clicked() {
                *page = Page::Clips;
            }
            if ui
                .button(format!("Full matches    {}", self.matches))
                .clicked()
            {
                *page = Page::Matches;
            }
        });
        ui.separator();
        self.trends.show(ui, &self.games);
        ui.separator();
        if self.games.is_empty() {
            ui.heading(RichText::new("Recent recordings").strong());
            return;
        }
        ui.horizontal(|ui| {
            ui.heading(
                RichText::new(if self.selected == 0 {
                    "Latest match"
                } else {
                    "Match history"
                })
                .strong(),
            );
            if self.selected != 0 && ui.button("Back to latest").clicked() {
                self.selected = 0;
            }
        });
        ui.horizontal(|ui| {
            if let Some(c) = clips[self.games[self.selected].rows[0]].details.portrait {
                portrait(ui, sheets, c);
            }
            ComboBox::from_id_salt("match-picker")
                .width(ui.available_width().min(560.))
                .truncate()
                .show_index(ui, &mut self.selected, self.games.len(), |i| {
                    &self.games[i].title
                });
        });
        ui.strong(&self.games[self.selected].result);
        ui.add_space(4.);
        ui.heading(
            RichText::new(format!(
                "Match recordings    {}",
                self.games[self.selected].rows.len()
            ))
            .strong(),
        );
    }
}

impl App {
    pub(super) fn dashboard_page(&mut self, ui: &mut Ui) {
        ScrollArea::vertical()
            .id_salt("dashboard")
            .show(ui, |ui| self.dashboard_content(ui));
    }
    fn dashboard_content(&mut self, ui: &mut Ui) {
        // A just-finished game can arrive before its library scan. Show the
        // transient recap until the same result is visible in the match view.
        let mut hidden = String::new();
        let recap = if self
            .dashboard
            .games
            .get(self.dashboard.selected)
            .is_some_and(|game| {
                let d = &self.clips[game.rows[0]].details;
                self.recap.starts_with(&d.match_name) && self.recap.ends_with(&game.result)
            }) {
            &mut hidden
        } else {
            &mut self.recap
        };
        session_summary(ui, &self.session, &self.points, recap);
        if let Some(action) = self
            .accounts
            .show(ui, self.settings.track_lp && !self.settings.other_game())
            && !self.workers.as_ref().is_some_and(|w| w.account(action))
        {
            self.notice = "Account update unavailable. Try again.".into();
        }
        if self.dashboard.recent.is_empty() {
            if self.loading {
                ui.spinner();
                muted(ui, "Loading recordings...");
            } else {
                ui.heading("No recordings yet");
                muted(
                    ui,
                    "Choose which events to capture or save a test clip in Settings.",
                );
                ui.horizontal_wrapped(|ui| {
                    if primary(ui, "Capture events") {
                        self.page = Page::Events;
                    }
                    if ui.button("Settings").clicked() {
                        self.page = Page::Settings;
                    }
                });
            }
            return;
        }
        self.dashboard
            .header(ui, &self.clips, &mut self.sheets, &mut self.page);
        let rows = self
            .dashboard
            .games
            .get(self.dashboard.selected)
            .map_or(&self.dashboard.recent, |game| &game.rows);
        let stride = 72. + ui.spacing().item_spacing.y;
        let top = ui.next_widget_position().y;
        let start = ((ui.clip_rect().top() - top) / stride).floor() as usize;
        let end = ((ui.clip_rect().bottom() - top) / stride).ceil() as usize;
        let visible = start.min(rows.len())..end.min(rows.len());
        ui.add_space(visible.start as f32 * stride);
        ui.skip_ahead_auto_ids(visible.start);
        for &i in &rows[visible.clone()] {
            let clip = &self.clips[i];
            if recording(ui, clip, self.player.is_none(), |ui, rect| {
                self.thumbs.paint(ui, &self.settings, &clip.file, rect);
            }) {
                self.player = Some(player::Player::new(
                    clip.file.clone(),
                    clip.details.headline.clone(),
                ));
            }
        }
        ui.add_space((rows.len() - visible.end) as f32 * stride);
    }
}

fn recording(ui: &mut Ui, clip: &Clip, enabled: bool, preview: impl FnOnce(&mut Ui, Rect)) -> bool {
    let d = &clip.details;
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 72.),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            enabled,
            format!("Play {} {}", d.headline, d.captured),
        )
    });
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 4, LINE);
    }
    preview(ui, Rect::from_min_size(rect.min, vec2(128., 72.)));
    let text_rect = Rect::from_min_max(rect.min + vec2(144., 10.), rect.max);
    {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(text_rect));
        ui.add(
            Label::new(RichText::new(&d.headline).strong())
                .truncate()
                .selectable(false),
        );
        ui.add(
            Label::new(RichText::new(&d.captured).color(SOFT))
                .truncate()
                .selectable(false),
        );
    }
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, 4, Stroke::new(2_f32, GREEN), StrokeKind::Inside);
    }
    response
        .on_hover_text(if enabled {
            "Play recording"
        } else {
            "Close the player to open another recording"
        })
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> anyhow::Result<Vec<Clip>> {
        let dir = tempfile::tempdir()?;
        for label in [
            "14-00-00 - Full match",
            "14-01-00 - Ahri - Kill",
            "14-02-00 - Ahri - Fight",
        ] {
            std::fs::write(dir.path().join(format!("{label}.mkv")), [])?;
        }
        media::scan(dir.path())
    }

    #[test]
    fn dashboard_recording_rows_keep_spacing_and_play_on_click() -> anyhow::Result<()> {
        let ctx = Context::default();
        let clips = library()?;
        let mut played = false;
        for down in [None, Some(true), Some(false)] {
            let pos = pos2(180., 32.);
            let mut input = RawInput::default();
            input.events.push(Event::PointerMoved(pos));
            if let Some(pressed) = down {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut previous = None;
                    let spacing = ui.spacing().item_spacing.y;
                    for (index, c) in clips.iter().enumerate() {
                        if recording(ui, c, true, |_, rect| {
                            if let Some(bottom) = previous {
                                assert_eq!(rect.top(), bottom + spacing);
                            }
                            previous = Some(rect.bottom());
                        }) {
                            assert_eq!(index, 0);
                            played = true;
                        }
                    }
                });
            });
        }
        assert!(played);
        Ok(())
    }

    #[test]
    fn dashboard_without_results_excludes_exports() -> anyhow::Result<()> {
        let mut clips = library()?;
        clips[0].export = true;
        let mut home = Dashboard::default();
        home.refresh(&[], &clips);
        assert!(home.games.is_empty());
        assert_eq!(home.recent, [1, 2]);
        assert_eq!((home.clips, home.matches), (1, 1));
        Ok(())
    }

    #[test]
    fn dashboard_tracks_history_and_recovers_after_removal() -> anyhow::Result<()> {
        let mut clips = library()?;
        for clip in &mut clips {
            clip.summary = Some(serde_json::from_str(
                r#"{"kills":7,"deaths":2,"assists":3,"seconds":749,"win":true}"#,
            )?);
        }
        clips[0].group = "new".into();
        let mut home = Dashboard::default();
        home.refresh(&[], &clips[1..]);
        assert_eq!(home.games[0].rows, [1, 0]);
        home.refresh(&clips[1..], &clips);
        assert_eq!(home.selected, 0);
        home.selected = 1;
        home.refresh(&clips, &clips);
        assert_eq!(home.selected, 1);
        home.refresh(&clips, &clips[..1]);
        assert_eq!(home.selected, 0);
        home.refresh(&clips[..1], &[]);
        assert!(home.recent.is_empty());
        Ok(())
    }
}
