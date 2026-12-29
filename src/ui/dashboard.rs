use super::*;
use crate::media::Clip;

fn games(clips: &[Clip]) -> impl Iterator<Item = &[Clip]> {
    clips
        .chunk_by(|a, b| a.group == b.group)
        .filter(|g| g.iter().any(|c| !c.export && c.summary.is_some()))
}
pub(super) fn show(ui: &mut Ui, clips: &[Clip], player: &mut Option<player::Player>) {
    let Some(latest) = games(clips).next() else {
        return;
    };
    ui.collapsing("Match dashboard", |ui| {
        let id = ui.make_persistent_id("dashboard-group");
        let mut selected = ui.data_mut(|d| d.get_temp::<Option<String>>(id).flatten());
        ComboBox::from_id_salt("match-picker")
            .width(ui.available_width().min(460.))
            .selected_text(selected.as_deref().unwrap_or("Latest match"))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut selected, None, "Latest match");
                for group in games(clips) {
                    ui.selectable_value(
                        &mut selected,
                        Some(group[0].group.clone()),
                        &group[0].group,
                    );
                }
            });
        let group = selected
            .as_ref()
            .and_then(|key| games(clips).find(|g| &g[0].group == key))
            .unwrap_or_else(|| {
                selected = None;
                latest
            });
        ui.data_mut(|d| d.insert_temp(id, selected));
        let Some(summary) = group.iter().find_map(|c| c.summary) else {
            return;
        };
        ui.strong(summary.label());
        muted(ui, group[0].group.clone());
        let mut play = |ui: &mut Ui, c: &Clip| {
            if ui
                .add_enabled(
                    player.is_none(),
                    Button::new(if c.is_match() {
                        "Play full match".into()
                    } else {
                        format!("Play · {}", c.details.headline)
                    }),
                )
                .clicked()
            {
                *player = Some(player::Player::new(
                    c.file.clone(),
                    c.details.headline.clone(),
                ));
            }
        };
        if let Some(full) = group.iter().find(|c| !c.export && c.is_match()) {
            play(ui, full);
        }
        let highlights = group.iter().rev().filter(|c| !c.export && !c.is_match());
        if highlights.clone().next().is_none() {
            muted(ui, "No highlights recorded");
        }
        ScrollArea::vertical()
            .max_height(125.)
            .id_salt("match-plays")
            .show(ui, |ui| {
                for clip in highlights {
                    play(ui, clip);
                }
            });
    });
}
#[test]
fn skip_groups_without_results() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("play.mkv"), []).unwrap();
    assert_eq!(games(&crate::media::scan(dir.path()).unwrap()).count(), 0);
}
