use super::*;
use crate::media::annotation::Field::Review as FIELD;
use anyhow::{Result, ensure};
use eframe::egui;
use std::path::Path;

#[derive(Default)]
pub(super) struct Review {
    loaded: Option<Result<Book>>,
    draft: String,
    deaths: Option<Vec<f64>>,
    selected: usize,
    confirm: Option<usize>,
    failed: bool,
}
struct Book {
    path: PathBuf,
    original: String,
    entries: Vec<(f64, String)>,
}
fn validate(entries: &[(f64, String)]) -> Result<()> {
    ensure!(
        entries.len() <= 64
            && entries.iter().all(|(t, s)| t.is_finite()
                && *t >= 0.
                && !s.trim().is_empty()
                && s.chars().count() <= 160
                && !s.chars().any(char::is_control)),
        "Invalid review notes"
    );
    Ok(())
}
impl Book {
    fn load(file: &Path) -> Result<Self> {
        let path = FIELD.location(file, &file.metadata()?)?;
        let original = FIELD.read(&path)?;
        let entries: Vec<(f64, String)> = if original.is_empty() {
            Vec::new()
        } else {
            serde_json::from_str(&original)?
        };
        validate(&entries)?;
        Ok(Self {
            path,
            original,
            entries,
        })
    }
    fn save(&mut self, file: &Path, mut entries: Vec<(f64, String)>) -> Result<()> {
        validate(&entries)?;
        entries.sort_by(|a, b| a.0.total_cmp(&b.0));
        let next = serde_json::to_string(&entries)?;
        FIELD.save(file, &self.path, &self.original, &next)?;
        self.original = next;
        self.entries = entries;
        Ok(())
    }
}
// Keep categories readable in older versions as ordinary timestamped notes.
// Only the exact preset at this marker can be replaced when reclassifying.
const CAUSES: [&str; 6] = [
    "Death · Positioning",
    "Death · Gank",
    "Death · Vision",
    "Death · Dive",
    "Death · Teamfight",
    "Death · Solo duel",
];

fn category(entries: &[(f64, String)], time: f64) -> Option<usize> {
    entries
        .iter()
        .position(|(t, note)| (t - time).abs() < 0.000_001 && CAUSES.contains(&note.as_str()))
}

impl Review {
    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        file: &Path,
        c: &mut Controls,
        events: &[(f64, usize)],
    ) -> bool {
        let Ok(book) = self.loaded.get_or_insert_with(|| Book::load(file)) else {
            ui.label("Cannot read review notes. Reopen the recording to retry.");
            return false;
        };
        let mut change = None;
        let mut jumped = false;
        let mut bookmark = false;
        let deaths = self.deaths.get_or_insert_with(|| {
            events
                .iter()
                .filter_map(|&(time, kind)| {
                    (crate::events::marker_label(kind) == Some("Death")).then_some(time)
                })
                .collect()
        });
        if deaths.is_empty() {
            muted(ui, "No death markers in this recording.");
        } else {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.selected > 0, Button::new("Previous death"))
                    .clicked()
                {
                    self.selected -= 1;
                }
                if ui
                    .add_enabled(self.selected + 1 < deaths.len(), Button::new("Next death"))
                    .clicked()
                {
                    self.selected += 1;
                }
                let time = deaths[self.selected];
                ui.strong(format!(
                    "Death {} of {}   {}",
                    self.selected + 1,
                    deaths.len(),
                    clock(time)
                ));
                if ui.button("Review lead-up").clicked() {
                    c.position = (time - 10.).max(0.);
                    c.playing = false;
                    jumped = true;
                }
            });
            let time = deaths[self.selected];
            let existing = category(&book.entries, time);
            if existing.is_none() && book.entries.len() >= 64 {
                muted(ui, "Remove a bookmark to make room for a death category.");
            } else {
                ui.horizontal_wrapped(|ui| {
                    for cause in CAUSES {
                        let active = existing.is_some_and(|i| book.entries[i].1 == cause);
                        if ui
                            .selectable_label(active, cause.trim_start_matches("Death · "))
                            .clicked()
                            && !active
                        {
                            let mut next = book.entries.clone();
                            if let Some(i) = existing {
                                next[i].1 = cause.into();
                            } else {
                                next.push((time, cause.into()));
                            }
                            change = Some(next);
                        }
                    }
                });
            }
            ui.separator();
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.draft)
                    .hint_text("Note at playhead")
                    .char_limit(160),
            );
            if ui
                .add_enabled(
                    book.entries.len() < 64
                        && !self.draft.trim().is_empty()
                        && c.position.is_finite()
                        && c.position >= 0.
                        && c.position <= c.duration,
                    egui::Button::new(format!("Bookmark ({}/64)", book.entries.len())),
                )
                .clicked()
            {
                let mut next = book.entries.clone();
                bookmark = true;
                next.push((c.position, self.draft.trim().into()));
                change = Some(next);
            }
        });
        for (i, (t, text)) in book.entries.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        *t <= c.duration,
                        egui::Button::new(format!("{}:{:02}", *t as u64 / 60, *t as u64 % 60)),
                    )
                    .clicked()
                {
                    c.position = *t;
                    c.playing = false;
                    jumped = true;
                }
                if self.confirm == Some(i) {
                    if ui.small_button("Confirm removal").clicked() {
                        let mut next = book.entries.clone();
                        next.remove(i);
                        change = Some(next);
                    }
                    if ui.small_button("Cancel").clicked() {
                        self.confirm = None;
                    }
                } else if ui.small_button("Remove").clicked() {
                    self.confirm = Some(i);
                }
                ui.label(text);
            });
        }
        if let Some(next) = change {
            self.failed = book.save(file, next).is_err();
            if !self.failed && bookmark {
                self.draft.clear();
            }
            self.confirm = None;
        }
        if self.failed {
            ui.label("Could not save. Check disk space or reopen if the recording changed.");
        }
        jumped
    }
}
#[test]
fn reject_invalid_bookmarks() {
    assert!(validate(&[(0., "Lane".into())]).is_ok());
    for time in [-1., f64::NAN, f64::INFINITY] {
        assert!(validate(&[(time, "Lane".into())]).is_err());
    }
    assert!(validate(&vec![(1., "a".into()); 65]).is_err());
    assert!(validate(&[(1., " ".into())]).is_err());
}

#[test]
fn death_categories_preserve_notes_and_other_markers() {
    let entries = vec![
        (8., "Death · custom".into()),
        (8., CAUSES[0].into()),
        (9., CAUSES[1].into()),
    ];
    assert_eq!(category(&entries, 8.), Some(1));
    assert_eq!(category(&entries, 9.), Some(2));
    assert_eq!(category(&entries, 10.), None);
    assert!(validate(&entries).is_ok());
}
