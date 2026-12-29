use super::*;

const REPO: &str = "https://github.com/Timmsy1998/RiftClips";

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(super) enum Section {
    #[default]
    Developer,
    Contributions,
    Collaborations,
    Partnerships,
    Changelog,
}

const TABS: [(Section, &str); 5] = [
    (Section::Developer, "Developer"),
    (Section::Contributions, "Contributions"),
    (Section::Collaborations, "Collaborations"),
    (Section::Partnerships, "Partnerships"),
    (Section::Changelog, "Changelog"),
];

pub(super) fn show(ui: &mut Ui, section: &mut Section, logo: &TextureHandle) {
    ui.scope(|ui| {
        ui.visuals_mut().selection.bg_fill = Color32::from_rgb(36, 45, 35);
        ui.spacing_mut().button_padding = vec2(7., 8.);
        ui.spacing_mut().item_spacing.x = if ui.available_width() < 650. { 5. } else { 16. };
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in TABS {
                let selected = tab == *section;
                let text =
                    RichText::new(label)
                        .size(14.)
                        .color(if selected { GREEN } else { WHITE });
                let response = ui.selectable_label(selected, text);
                if response.clicked() {
                    *section = tab;
                }
                if selected {
                    let r = response.rect.shrink2(vec2(7., 0.));
                    ui.painter()
                        .hline(r.x_range(), r.bottom(), Stroke::new(2_f32, GREEN));
                }
            }
        });
    });
    ui.separator();
    ScrollArea::vertical().id_salt(("about", *section)).show(ui, |ui| {
        ui.set_max_width(ui.available_width().min(680.));
        ui.visuals_mut().hyperlink_color = GREEN;
        ui.add_space(14.);
        match section {
            Section::Developer => {
                ui.horizontal(|ui| {
                    ui.image((logo.id(), Vec2::splat(64.)));
                    ui.add_space(6.);
                    ui.vertical(|ui| {
                        heading(ui, "James Timms");
                        ui.label(RichText::new("Timmsy  ·  Creator of RiftClips").color(SOFT));
                    });
                });
                block(ui,"Behind RiftClips","James is a full-stack web developer based in the UK. He builds and maintains RiftClips, an open-source Windows recorder for League of Legends and Teamfight Tactics.");
                paragraph(ui,"RiftClips saves recordings on your PC. You can review a fight, trim a clip and choose what to share.");
                links(ui, &[("GitHub profile","https://github.com/Timmsy1998"),("RiftClips source",REPO)]);
            }
            Section::Contributions => {
                heading(ui,"Contributing to RiftClips");
                paragraph(ui,"You can help by testing a recording, reporting a bug or improving the code and documentation.");
                block(ui,"Report a problem","Include your RiftClips version, Windows version, recording mode and steps to reproduce the issue. Remove account details and credentials before posting.");
                links(ui, &[("GitHub issues",&format!("{REPO}/issues")),("Security policy",&format!("{REPO}/blob/master/SECURITY.md"))]);
                block(ui,"Code and documentation","Check the contributor guide for build instructions, local tests and the branch to target with your changes.");
                links(ui, &[("Contributor guide",&format!("{REPO}/blob/master/CONTRIBUTING.md")),("All contributors",&format!("{REPO}/graphs/contributors"))]);
            }
            Section::Collaborations => {
                heading(ui,"LeagueRPC");
                paragraph(ui,"Created and maintained by Haze, LeagueRPC lets players customise how League of Legends and TFT appear on Discord.");
                block(ui,"Working with Haze","In Settings, open Discord and select Customize presence to choose artwork, badges and text. LeagueRPC updates independently of RiftClips.");
                links(ui, &[("LeagueRPC website","https://leaguerpc.app/"),("LeagueRPC source","https://github.com/Its-Haze/league-rpc")]);
                links(ui, &[("Haze’s website","https://haze.sh/"),("Haze on GitHub","https://github.com/Its-Haze")]);
            }
            Section::Partnerships => {
                heading(ui,"Project partnerships");
                paragraph(ui,"RiftClips is an independent project. There are no formal partnerships to announce at this time.");
                block(ui,"Third-party tools","RiftClips works with League of Legends, OBS Studio and Discord. Riot Games, OBS and Discord do not endorse RiftClips.");
                links(ui, &[("Project credits",&format!("{REPO}#licence-and-credits"))]);
            }
            Section::Changelog => {
                heading(ui,"v1.6.0");
                for (topic, detail) in [
                    ("Highlights and review", "Capture fights automatically, build a reel or schedule weekly and monthly recaps. Review match results, KDA and CS alongside timestamped notes."),
                    ("Recording and encoding", "Detect games automatically, recover interrupted matches and reserve disk space. Benchmark encoders, record with HEVC or Intel Quick Sync, and save AV1 copies."),
                    ("Sharing and Discord", "Customise your presence with LeagueRPC by Haze. Queue exports, add a watermark and choose your Discord plan."),
                    ("Library and support", "Filter the archive, add local extensions, switch between MKV and MP4 without re-encoding, and export privacy-safe diagnostics."),
                ] {
                    ui.add_space(9.);
                    ui.strong(RichText::new(topic).size(16.).color(SOFT));
                    paragraph(ui, detail);
                }
                block(ui,"v1.5.0","Clips are grouped by game. The editor ranks fights and includes timeline and audio tools. Keyboard navigation and grouped searches make it easier to find a clip.");
                block(ui,"v1.4.1","Fixed the rank overlay staying open after capture and improved frame handling for HDR recordings.");
                links(ui, &[("All releases on GitHub",updater::RELEASES)]);
            }
        }
        ui.add_space(24.);
    });
}

fn heading(ui: &mut Ui, text: &str) {
    ui.heading(RichText::new(text).size(21.).color(WHITE));
}

fn paragraph(ui: &mut Ui, text: &str) {
    ui.add_space(2.);
    ui.label(RichText::new(text).size(16.).color(WHITE));
}

fn block(ui: &mut Ui, title: &str, text: &str) {
    ui.add_space(18.);
    heading(ui, title);
    paragraph(ui, text);
}

fn links(ui: &mut Ui, links: &[(&str, &str)]) {
    ui.add_space(5.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 24.;
        for &(label, url) in links {
            ui.hyperlink_to(label, url);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_tabs_fit_and_open_at_minimum_and_desktop_widths() {
        for width in [580., 950.] {
            let ctx = Context::default();
            let logo = ctx.load_texture(
                "mark",
                ColorImage::filled([1, 1], WHITE),
                TextureOptions::default(),
            );
            let mut section = Section::default();
            let mut events = Vec::new();
            for (index, (tab, _)) in TABS.iter().enumerate() {
                let output = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 400.))),
                        events: std::mem::take(&mut events),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            show(ui, &mut section, &logo);
                            assert!(ui.min_rect().width() <= width);
                        });
                    },
                );
                assert!(section == *tab);
                if let Some((_, label)) = TABS.get(index + 1) {
                    let pos = output
                        .shapes
                        .iter()
                        .find_map(|shape| match &shape.shape {
                            Shape::Text(t) if t.galley.text() == *label => {
                                Some(t.pos + t.galley.size() * 0.5)
                            }
                            _ => None,
                        })
                        .unwrap();
                    assert!(pos.y < 32.);
                    events.push(Event::PointerMoved(pos));
                    for pressed in [true, false] {
                        events.push(Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        });
                    }
                }
            }
        }
    }
}
