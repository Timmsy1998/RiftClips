use super::*;
use std::{
    io::{Cursor, Read},
    thread::JoinHandle,
    time::Instant,
};

// Stable GitHub user ID, independent of the login and avatar revision.
const AVATAR: &str = "https://avatars.githubusercontent.com/u/59345798?s=160";
const REFRESH: Duration = Duration::from_secs(300);
const PORTRAIT: &[u8] = include_bytes!("../../assets/timmsy.png");
const ASH: &[u8] = include_bytes!("../../assets/ash-esports.png");

fn decode(bytes: &[u8]) -> anyhow::Result<ColorImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    anyhow::ensure!(matches!(
        reader.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
    ));
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(512);
    limits.max_image_height = Some(512);
    limits.max_alloc = Some(8 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode()?.into_rgba8();
    anyhow::ensure!(img.width() == img.height() && img.width() >= 32);
    Ok(ColorImage::from_rgba_unmultiplied(
        [img.width() as usize; 2],
        &img,
    ))
}

fn fetch_avatar() -> anyhow::Result<ColorImage> {
    const MAX: u64 = 512 * 1024;
    let mut bytes = Vec::new();
    reqwest::blocking::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(4))
        .build()?
        .get(AVATAR)
        .send()?
        .error_for_status()?
        .take(MAX + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() as u64 <= MAX);
    decode(&bytes)
}

#[derive(Default)]
pub(super) struct Artwork {
    portrait: Option<TextureHandle>,
    ash: Option<TextureHandle>,
    refresh_at: Option<Instant>,
    request: Option<JoinHandle<anyhow::Result<ColorImage>>>,
}

impl Artwork {
    fn refresh(&mut self, ctx: &Context) {
        let now = Instant::now();
        if let Some(request) = self.request.take_if(|request| request.is_finished()) {
            // Keep the last good image on transient failures.
            if let Ok(Ok(image)) = request.join() {
                self.portrait =
                    Some(ctx.load_texture("GitHub avatar", image, TextureOptions::LINEAR));
            }
        }
        if self.request.is_none() && self.refresh_at.is_none_or(|due| now >= due) {
            self.refresh_at = Some(now + REFRESH);
            self.request = std::thread::Builder::new()
                .name("about-avatar".into())
                .spawn(fetch_avatar)
                .ok();
        }
        let wait = if self.request.is_some() {
            Duration::from_millis(150)
        } else {
            self.refresh_at.unwrap().saturating_duration_since(now)
        };
        ctx.request_repaint_after(wait);
    }
}

impl Drop for Artwork {
    fn drop(&mut self) {
        if let Some(request) = self.request.take() {
            let _ = request.join();
        }
    }
}

fn picture(
    ui: &mut Ui,
    slot: &mut Option<TextureHandle>,
    data: &[u8],
    name: &str,
    size: f32,
    radius: u8,
) {
    let texture = slot.get_or_insert_with(|| {
        ui.ctx().load_texture(
            name,
            decode(data).expect("valid bundled About image"),
            TextureOptions::LINEAR,
        )
    });
    ui.add(
        Image::new((texture.id(), Vec2::splat(size)))
            .corner_radius(radius)
            .alt_text(name),
    );
}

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

pub(super) fn show(ui: &mut Ui, section: &mut Section, artwork: &mut Artwork) {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(7., 8.);
        ui.spacing_mut().item_spacing.x = if ui.available_width() < 650. { 5. } else { 16. };
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in TABS {
                let selected = tab == *section;
                let text =
                    RichText::new(label)
                        .size(14.)
                        .color(if selected { accent(ui) } else { WHITE });
                let response = ui.selectable_label(selected, text);
                if response.clicked() {
                    *section = tab;
                }
                if selected {
                    let r = response.rect.shrink2(vec2(7., 0.));
                    ui.painter()
                        .hline(r.x_range(), r.bottom(), Stroke::new(2_f32, accent(ui)));
                }
            }
        });
    });
    ui.separator();
    ScrollArea::vertical().id_salt(("about", *section)).show(ui, |ui| {
        ui.set_max_width(ui.available_width().min(680.));
        ui.visuals_mut().hyperlink_color = accent(ui);
        ui.add_space(14.);
        match section {
            Section::Developer => {
                ui.horizontal(|ui| {
                    artwork.refresh(ui.ctx());
                    picture(ui,&mut artwork.portrait,PORTRAIT,"James Timms",64.,32);
                    ui.add_space(6.);
                    ui.vertical(|ui| {
                        heading(ui, "James Timms");
                        ui.label(RichText::new("Timmsy  ·  Creator of RiftClips").color(SOFT));
                    });
                });
                block(ui,"Behind RiftClips","James is a full-stack web developer based in the UK. He builds and maintains RiftClips, an open-source Windows recorder for League of Legends and Teamfight Tactics.");
                paragraph(ui,"RiftClips saves recordings on your PC. You can review a fight, trim a clip and choose what to share.");
                links(ui, &[("GitHub profile","https://github.com/Timmsy1998"),("RiftClips source",REPO)]);
                ui.add_space(22.);
                heading(ui, "Timmsy Shoutouts");
                ui.add_space(8.);
                ui.horizontal_top(|ui| {
                    picture(ui,&mut artwork.ash,ASH,"ASH Esports logo",56.,0);
                    ui.add_space(6.);
                    ui.vertical(|ui| {
                        ui.hyperlink_to(RichText::new("ASH Esports").size(17.).color(accent(ui)), "https://ashesports.co.uk");
                        ui.label(RichText::new("League of Legends esports organisation").color(SOFT));
                    });
                });
                ui.add_space(4.);
                paragraph(ui, "Forging elite League of Legends rosters through pressure, discipline, and relentless execution.");
                paragraph(ui, "ASH Esports is building a high-performance ecosystem for serious competitors. We run structured teams, clear standards, and a culture that rewards adaptation under fire.");
                ui.add_space(22.);
                heading(ui, "Tech stack");
                paragraph(ui, "RiftClips is written in Rust. The desktop interface uses egui and eframe with OpenGL.");
                paragraph(ui, "Lightweight Recorder uses Windows Graphics Capture through FFmpeg. OBS mode connects to OBS Studio over WebSocket.");
                paragraph(ui, "Windows Media Foundation plays clips, with FFplay as a fallback. FFmpeg also handles trimming, audio mixing and exports.");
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
                ui.collapsing("llama.cpp licence", |ui| {
                    ui.label(include_str!("../../installer/llama-LICENSE.txt"));
                });
                links(ui, &[("Project credits",&format!("{REPO}#licence-and-credits"))]);
            }
            Section::Changelog => {
                heading(ui,"v2.0.0");
                block(ui,"Post-game Coach","Review a completed match on the Dashboard, compare recurring decisions and jump to the relevant moment in a recording. Correct your role to refine the review.");
                block(ui,"Local AI","Coach starts with RiftClips and downloads its 2.5 GB model when idle. Turn it off or remove the model in Settings → Coaching. Public reference updates are optional.");
                ui.add_space(18.);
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
    fn bundled_images_and_avatar_limits() {
        assert_eq!(decode(PORTRAIT).unwrap().size, [160, 160]);
        let logo = decode(ASH).unwrap();
        assert_eq!(logo.size, [256, 256]);
        assert_eq!(logo[(0, 0)].a(), 0);
        assert!(logo.pixels.iter().any(|pixel| pixel.a() == 255));
        assert!(decode(b"not an image").is_err());
        for (width, height) in [(513, 513), (160, 70), (1, 1)] {
            let mut bytes = Cursor::new(Vec::new());
            image::RgbImage::new(width, height)
                .write_to(&mut bytes, image::ImageFormat::Png)
                .unwrap();
            assert!(decode(bytes.get_ref()).is_err());
        }
    }

    #[test]
    fn failed_refresh_keeps_the_latest_portrait_until_next_check() {
        let ctx = Context::default();
        let due = Instant::now() + REFRESH;
        let mut art = Artwork {
            portrait: None,
            ash: None,
            refresh_at: Some(due),
            request: None,
        };
        for data in [PORTRAIT, &b"bad response"[..]] {
            art.request = Some(std::thread::spawn(move || decode(data)));
            while !art.request.as_ref().unwrap().is_finished() {
                std::thread::sleep(Duration::from_millis(1));
            }
            let previous = art.portrait.as_ref().map(TextureHandle::id);
            art.refresh(&ctx);
            let photo = art.portrait.as_ref().unwrap();
            assert_eq!(photo.size(), [160, 160]);
            if let Some(id) = previous {
                assert_eq!(id, photo.id());
            }
            assert!(art.request.is_none());
            assert_eq!(art.refresh_at, Some(due));
        }
    }

    fn offline_artwork() -> Artwork {
        Artwork {
            refresh_at: Some(Instant::now() + REFRESH),
            portrait: None,
            ash: None,
            request: None,
        }
    }

    #[test]
    fn developer_page_includes_tech_stack() {
        let ctx = Context::default();
        let mut artwork = offline_artwork();
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(580., 900.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    show(ui, &mut Section::Developer, &mut artwork);
                    assert!(ui.min_rect().width() <= 564.);
                });
            },
        );
        assert!(output.shapes.iter().any(|shape| {
            matches!(&shape.shape, Shape::Text(t) if t.galley.text() == "Tech stack")
        }));
    }

    #[test]
    fn about_tabs_fit_and_open_at_minimum_and_desktop_widths() {
        for width in [580., 950.] {
            let ctx = Context::default();
            let mut artwork = offline_artwork();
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
                            show(ui, &mut section, &mut artwork);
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
