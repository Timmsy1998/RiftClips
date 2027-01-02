use super::*;
use crate::coach::{
    self, Job,
    analysis::{self, clock},
    evidence::{Match, ROLES},
    knowledge::{self, SOURCES},
    model,
};
use std::sync::{Arc, atomic::Ordering};

pub(super) struct Panel {
    pub service: coach::Service,
    pub(super) video_index: Option<std::collections::HashMap<String, usize>>,
    confirm: Option<bool>,
    selected: Option<u64>,
    cache: Option<(Vec<Arc<Match>>, analysis::Review)>,
}
impl Panel {
    pub fn new(settings: &Settings) -> Self {
        Self {
            service: coach::Service::new(settings),
            video_index: None,
            confirm: None,
            selected: None,
            cache: None,
        }
    }
    pub fn settings(&mut self, ui: &mut Ui) {
        let s = &mut self.service;
        let mut p = s.prefs;
        ui.strong("Post-game review");
        ui.checkbox(&mut p.enabled, "Enable post-game coach");
        muted(
            ui,
            "Applies immediately. Private match samples and a hashed Riot ID stay on this PC. Reviews appear on the Dashboard after a confirmed end. Turning this off keeps your history and videos.",
        );
        let (working, installed, partial, runtime, status, error) = {
            let v = s.view.lock().unwrap();
            (
                v.working,
                v.installed,
                v.partial,
                v.runtime,
                v.status,
                v.error,
            )
        };
        ui.add_enabled_ui(p.enabled, |ui| {
            options(ui, s, &mut p, working, installed, runtime);
        });
        if p != s.prefs {
            if !p.enabled {
                self.video_index = None;
                self.cache = None;
                self.selected = None
            }
            s.configure(p)
        }
        if !status.is_empty() {
            muted(ui, status)
        }
        if !error.is_empty() {
            ui.label(error);
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Delete coaching history").clicked() {
                self.confirm = Some(false)
            }
            if (installed || partial)
                && ui
                    .add_enabled(!working, Button::new("Remove model"))
                    .clicked()
            {
                self.confirm = Some(true)
            }
        });
        if let Some(model) = self.confirm {
            ui.label(if model {
                "Remove the downloaded model from this PC?"
            } else {
                "Delete all coaching reviews and trends from this PC? Videos will be kept."
            });
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    self.confirm = None
                }
                if ui.button("Confirm deletion").clicked() {
                    if model {
                        p.ai = false;
                        s.configure(p);
                        s.job(Job::Remove)
                    } else {
                        s.delete();
                        self.cache = None;
                        self.selected = None
                    }
                    self.confirm = None
                }
            });
        }
    }
    pub fn dashboard(&mut self, ui: &mut Ui, clips: &[Clip], player: &mut Option<player::Player>) {
        let service = &self.service;
        if !service.prefs.enabled {
            return;
        }
        let Ok(view) = service.view.try_lock() else {
            return;
        };
        let Some(first) = view.games.first() else {
            return;
        };
        ui.separator();
        let mut id = self.selected.unwrap_or(first.id.game);
        let mut role = None;
        let mut run = None;
        let title = |m: &Match| format!("{} · {} · {}", m.date, m.id.champ, m.role);
        let m = view.games.iter().find(|m| m.id.game == id).unwrap_or(first);
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(self.selected.is_some(), "Coach")
                .clicked()
            {
                self.selected = if self.selected.is_some() {
                    None
                } else {
                    Some(id)
                }
            }
            ComboBox::from_id_salt("completed_coaching_games")
                .width(ui.available_width().clamp(120., 250.))
                .truncate()
                .selected_text(title(m))
                .show_ui(ui, |ui| {
                    for game in &view.games {
                        if ui
                            .selectable_value(&mut id, game.id.game, title(game))
                            .clicked()
                        {
                            self.selected = Some(id)
                        }
                    }
                });
        });
        if self.selected.is_none() || id != m.id.game {
            return;
        }
        if self.cache.as_ref().is_none_or(|(games, _)| {
            games.len() != view.games.len()
                || games.first().is_none_or(|g| !Arc::ptr_eq(g, m))
                || !games
                    .iter()
                    .all(|p| view.games.iter().any(|g| Arc::ptr_eq(p, g)))
        }) {
            let mut games = view.games.clone();
            games.sort_by_key(|g| g.id.game != m.id.game);
            let review = analysis::review(m, &games.iter().map(Arc::as_ref).collect::<Vec<_>>());
            self.cache = Some((games, review));
        }
        let r = &self.cache.as_ref().unwrap().1;
        let choice = view
            .choice
            .filter(|(game, c)| *game == m.id.game && c.evidence < r.findings.len())
            .map(|p| p.1);
        let focus = choice.map_or(0, |c| c.evidence);
        ui.label(format!(
            "{} · patch {} · queue {} · {} data gaps",
            clock(m.end),
            m.id.patch.as_deref().unwrap_or("unknown"),
            m.id.queue.map_or("unknown".to_owned(), |q| q.to_string()),
            m.gaps
        ));
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("role_override")
                .selected_text("Correct role")
                .show_ui(ui, |ui| {
                    for r in ROLES {
                        if ui.selectable_label(m.role == r, r).clicked() {
                            role = Some(r.to_owned())
                        }
                    }
                });
            muted(
                ui,
                if choice.is_some() {
                    "Local AI focus"
                } else {
                    "Rules-based"
                },
            );
        });
        if let Some(reason) = &r.strength {
            ui.label(format!("Strength · {reason}"));
        }
        if let Some(f) = r.findings.get(focus) {
            ui.strong("Next few games");
            ui.label(f.topic.options()[choice.map_or(0, |c| c.action)].1);
        } else {
            ui.label("Insufficient evidence for a specific practice goal.");
        }
        for (index, f) in r
            .findings
            .iter()
            .enumerate()
            .cycle()
            .skip(focus)
            .take(r.findings.len())
        {
            let advice = f.topic.options()[choice
                .filter(|c| c.evidence == index)
                .map_or(0, |c| c.action)]
            .0;
            ui.push_id(index, |ui| {
                CollapsingHeader::new(format!("{}   {}", clock(f.t), f.topic.title()))
                    .default_open(index == focus)
                    .show(ui, |ui| {
                        ui.label(&f.fact);
                        ui.label(advice);
                        muted(ui, format!("League local feed · {}", f.context));
                        let link = m.seek(f.t).and_then(|(id, t)| {
                            let key = &view.videos.iter().find(|p| p.0 == id)?.1;
                            let index = self.video_index.get_or_insert_with(|| {
                                clips
                                    .iter()
                                    .enumerate()
                                    .filter_map(|(i, c)| Some((c.video_key()?, i)))
                                    .collect()
                            });
                            let clip = clips.get(*index.get(key)?)?;
                            Some((clip, t, key))
                        });
                        let watch = ui.add_enabled(
                            link.is_some() && player.is_none(),
                            Button::new("Watch moment"),
                        );
                        if watch.clicked()
                            && let Some((clip, t, key)) = link
                            && media::marker_key(&clip.file).ok().as_ref() == Some(key)
                        {
                            let mut next =
                                player::Player::new(clip.file.clone(), clip.title.clone());
                            next.start = Some(t);
                            *player = Some(next)
                        }
                        if link.is_none() {
                            muted(ui, "No verified recording for this interval.")
                        }
                    });
            });
        }
        if let Some(metric) = r.practice.get(focus).filter(|s| !s.is_empty()) {
            muted(ui, metric);
        }
        ui.label(&r.trend);
        ui.strong("Build context");
        ui.label(&r.build);
        build(ui, m, &view.sources);
        if !r.inventory.is_empty() {
            ui.collapsing("Inventory timeline", |ui| {
                for (title, note) in &r.inventory {
                    ui.label(title);
                    muted(ui, note);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if service.prefs.online
                && ui
                    .add_enabled(!view.working, Button::new("Refresh sources"))
                    .clicked()
            {
                run = Some(Job::Refresh(m.id.game))
            }
            let hint = "Read OneTricks.html from the RiftClips data folder. See COACHING.md for export instructions.";
            if ui.add_enabled(!view.working,Button::new("Import OneTricks HTML")).on_hover_text(hint).clicked(){
                run=Some(Job::Import(m.id.game))
            }
            if service.prefs.ai
                && ui
                    .add_enabled(!view.working, Button::new("Choose focus locally"))
                    .clicked()
            {
                run = Some(Job::Review(m.id.game))
            }
        });
        ui.separator();
        if !view.status.is_empty() {
            muted(ui, view.status);
        }
        if !view.error.is_empty() {
            ui.label(view.error);
        }
        let game = m.id.game;
        drop(view);
        if let Some(r) = role {
            service.correct(game, r)
        }
        if let Some(job) = run {
            service.job(job)
        }
    }
}
fn options(
    ui: &mut Ui,
    s: &coach::Service,
    p: &mut coach::Preferences,
    working: bool,
    installed: bool,
    runtime: bool,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Keep recent matches");
        ui.add(DragValue::new(&mut p.limit).range(1..=10));
    });
    ui.checkbox(&mut p.online, "Refresh public references after play");
    muted(
        ui,
        "Requests champion and role pages from OneTricks and LoLalytics and patch notes from Riot. Sites receive your IP address. No match logs, account names or video are sent.",
    );
    ui.separator();
    ui.checkbox(&mut p.ai, "Use local AI to choose a focus and drill");
    if p.ai {
        if !installed {
            muted(
                ui,
                "Qwen3 4B downloads automatically from Hugging Face while idle (2.5 GB). Rules work offline during setup.",
            );
        } else if runtime {
            muted(ui, "Qwen3 4B installed. Reviews run locally after play.");
        }
        ui.checkbox(&mut p.vulkan, "Use Vulkan GPU acceleration");
        if p.vulkan && (!runtime || !s.prefs.vulkan) {
            muted(
                ui,
                "RiftClips downloads the Vulkan runtime from GitHub (31 MB).",
            );
        }
        if (!installed || !runtime) && !working && ui.button("Retry AI setup").clicked() {
            s.job(Job::Download)
        }
    }
    if working {
        let bytes = s.progress.load(Ordering::Relaxed);
        if bytes > 0 {
            ui.add(ProgressBar::new(bytes as f32 / model::SIZE as f32).show_percentage());
        }
        if ui.button("Cancel background job").clicked() {
            if !installed || !runtime {
                p.ai = false;
            }
            s.cancel()
        }
    }
}
fn build(ui: &mut Ui, m: &Match, cache: &knowledge::Cache) {
    let mut first = None;
    for name in SOURCES {
        let Some(s) = cache.find(m, name) else {
            muted(
                ui,
                format!("{name} · no verified reference for these filters"),
            );
            continue;
        };
        let stale = if s.old() { " · stale" } else { "" };
        let label = if name == "OneTricks" {
            "path options"
        } else {
            "core build"
        };
        if !s.core.is_empty() {
            ui.label(format!("{name}{stale} {label} · {}", s.core.join(", ")));
            if let Some(items) = m.samples.last().and_then(|s| s.items.as_ref()) {
                let shared = s.core.iter().filter(|x| items.contains(x)).count();
                muted(
                    ui,
                    format!(
                        "{shared}/{} listed items in your final sample. Completion depends on time and income.",
                        s.core.len()
                    ),
                );
            }
            if let Some(prev) = first
                && prev != &s.core[0]
            {
                muted(
                    ui,
                    "The first listed items differ. Specialists are selected players and can overlap the ranked population. Neither list establishes the best purchase.",
                )
            }
            first = s.core.first();
        }
        if let Some(rune) = &m.rune
            && !s.runes.is_empty()
        {
            let flag = if s.runes.contains(rune) {
                "was identified"
            } else {
                "was not identified"
            };
            ui.label(format!(
                "{rune} {flag} in the {name} rune excerpt{stale}. The list may be incomplete."
            ));
        }
        if let Some(first) = m.samples.first()
            && ROLES.contains(&m.role.as_str())
        {
            for (_, opponent, _) in first
                .opponents
                .iter()
                .filter(|o| o.0 == m.role && s.matchups.contains(&o.1))
            {
                muted(
                    ui,
                    format!(
                        "{name}{stale} lists {opponent} in this role. The overall build is not specific to this matchup."
                    ),
                );
            }
        }
        ui.collapsing(format!("{name} · {}{stale}", s.cohort), |ui| {
            reference(ui, s)
        });
    }
}

fn reference(ui: &mut Ui, s: &knowledge::Snapshot) {
    let origin = if s.imported {
        "user import, file modified"
    } else {
        "retrieved"
    };
    let date = jiff::Timestamp::from_second(s.at as i64)
        .map(|t| t.strftime("%F %R UTC").to_string())
        .unwrap_or_else(|_| "unknown".into());
    ui.label(format!("{} · parser {} · {origin} {date}", s.url, s.parser));
    if s.source == "Riot" {
        muted(
            ui,
            "Official excerpts for context only. Mid-patch changes may postdate your game.",
        );
        if s.changes.is_empty() {
            ui.label("No verified champion excerpt.");
        }
        for line in &s.changes {
            ui.label(line);
        }
    } else {
        let games = s.games.map_or("unknown".into(), |n| n.to_string());
        let rate = s.baseline.map_or("unknown".into(), |n| format!("{n:.2}%"));
        ui.label(format!(
            "Champion games {games} · choice sample unknown · bracket win rate {rate}"
        ));
        for (k, v) in [
            ("Runes", &s.runes),
            ("Spells", &s.spells),
            ("Skill priority", &s.skills),
            ("Matchups listed", &s.matchups),
        ] {
            ui.label(format!(
                "{k} · {}",
                if v.is_empty() {
                    "unknown".into()
                } else {
                    v.join(", ")
                }
            ));
        }
        muted(
            ui,
            "Small or unknown samples are uncertain. Players already ahead can finish more expensive items. Priority does not specify each level.",
        );
    }
}

#[test]
fn native_coach_panels() {
    use eframe::egui;
    // Start the worker with a fresh, disabled profile. Only the view gets
    // the fixture, so rendering cannot poll a player's client.
    let Some(dir) = std::env::var_os("RIFTCLIPS_COACH_UI_TEST") else {
        let root = tempfile::tempdir().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "ui::coaching::native_coach_panels",
                "--nocapture",
            ])
            .env("LOCALAPPDATA", root.path())
            .env("RIFTCLIPS_COACH_UI_TEST", root.path())
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        return;
    };
    assert_eq!(
        crate::config::data().parent(),
        Some(std::path::Path::new(&dir))
    );
    assert!(!crate::config::data().exists());
    std::fs::create_dir(crate::config::data()).unwrap();
    std::fs::write(
        crate::config::data().join("coach-settings.json"),
        br#"{"enabled":false,"ai":false}"#,
    )
    .unwrap();
    let mut panel = Panel::new(&Settings::default());
    panel.service.prefs.enabled = true;
    let m = coach::tests::replay("JUNGLE", true, "Win", 1140);
    panel.selected = Some(m.id.game);
    panel.service.view.lock().unwrap().games.push(Arc::new(m));
    for width in [360., 820.] {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 800.),
            )),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let content_width = ui.available_width();
                panel.settings(ui);
                assert!(
                    ui.min_rect().width() <= content_width,
                    "settings {:?}",
                    ui.min_rect()
                );
                panel.dashboard(ui, &[], &mut None);
                assert!(
                    ui.min_rect().width() <= content_width,
                    "dashboard {:?}",
                    ui.min_rect()
                );
            });
        });
        assert!(!output.shapes.is_empty());
        assert!(panel.cache.is_some());
    }
}
