mod about;
mod accounts;
mod chrome;
mod coaching;
mod dashboard;
mod editor;
mod health;
mod icons;
use icons::Icon;
mod extensions;
mod logon;
mod native;
mod player;
mod preferences;
mod setup;
mod source_picker;
mod startup;
use crate::{
    catalog,
    config::{self, Engine, Settings},
    events::EVENTS,
    media::{self, Clip},
    updater::{self, Status, Updater},
    worker::{Task, Update, Work, Workers},
};
use eframe::egui::*;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};
use tray_icon::{
    TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};

fn accent(ui: &Ui) -> Color32 {
    ui.visuals().selection.stroke.color
}

const GREEN: Color32 = Color32::from_rgb(191, 248, 114);
const BG: Color32 = Color32::from_rgb(23, 25, 31);
const SIDE: Color32 = Color32::from_rgb(16, 18, 23);
const SOFT: Color32 = Color32::from_rgb(167, 173, 187);
const LINE: Color32 = Color32::from_rgb(50, 54, 64);
const WHITE: Color32 = Color32::from_rgb(238, 241, 244);

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Dashboard,
    Clips,
    Matches,
    Events,
    Settings,
    About,
}
impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::Clips => "Clips",
            Self::Matches => "Full matches",
            Self::Events => "Capture events",
            Self::Settings => "Settings",
            Self::About => "About",
        }
    }
}
fn shortcut(ctx: &Context, key: Key) -> bool {
    ctx.memory(|m| m.top_modal_layer().is_none())
        && !Popup::is_any_open(ctx)
        && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, key))
}

fn primary(ui: &mut Ui, title: &str) -> bool {
    ui.add(
        Button::new(RichText::new(title).color(SIDE).strong())
            .fill(accent(ui))
            .min_size(vec2(112., 32.)),
    )
    .clicked()
}
fn muted(ui: &mut Ui, t: impl Into<String>) {
    ui.label(RichText::new(t).color(SOFT));
}

fn loading_recordings(ui: &mut Ui) {
    ui.add(Spinner::new().size(24.).color(accent(ui)));
    ui.strong("Loading recordings…");
    muted(ui, "Scanning the local library");
}

fn session_summary(ui: &mut Ui, session: &str, points: &str, recap: &mut String) {
    if !recap.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.strong("Last match");
            ui.add(Label::new(recap.as_str()).wrap());
            if ui.small_button("Dismiss").clicked() {
                recap.clear();
            }
        });
    }
    if session.is_empty() && points.is_empty() {
        return;
    }
    // Lay out the whole summary together so wrapped text reserves its full height.
    let mut line = text::LayoutJob::default();
    let mut append = |value: RichText| {
        value.append_to(&mut line, ui.style(), FontSelection::Default, Align::Center);
    };
    append(RichText::new("This session").strong());
    for value in [session, points] {
        if !value.is_empty() {
            append(RichText::new(format!("   {value}")));
        }
    }
    ui.add(Label::new(line).wrap()).on_hover_text(
        "Completed League matches since RiftClips opened. LP changes start at the first available reading.",
    );
}

fn watermark_controls(ui: &mut Ui, draft: &mut Settings, notice: &mut String) {
    use config::{Corner, MarkStyle};
    let mark = &mut draft.mark;
    ui.horizontal_wrapped(|ui| {
        ui.strong("Discord watermark");
        for (style, label) in [
            (MarkStyle::Off, "Off"),
            (MarkStyle::Label, "Label"),
            (MarkStyle::Outline, "Outline"),
            (MarkStyle::Image, "Image"),
        ] {
            ui.selectable_value(&mut mark.style, style, label);
        }
    });
    match mark.style {
        MarkStyle::Off => return,
        MarkStyle::Image => {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Choose PNG...").clicked() {
                    match native::browse(Some("*.png")) {
                        Ok(Some(path)) => mark.image = path,
                        Ok(None) => (),
                        Err(_) => *notice = "Choose a local PNG file.".into(),
                    }
                }
                if let Some(name) = mark.image.file_name() {
                    ui.label(name.to_string_lossy());
                }
            });
            muted(
                ui,
                "Keep the PNG in place. Transparency supported, up to 2048 × 2048 and 4 MiB.",
            );
        }
        _ => {
            ui.horizontal_wrapped(|ui| {
                let name = ui.label("Text");
                ui.add(
                    TextEdit::singleline(&mut draft.watermark)
                        .char_limit(32)
                        .hint_text("Leave blank to hide"),
                )
                .labelled_by(name.id);
            });
            if draft.watermark.trim().is_empty() {
                return;
            }
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("Position");
        for (corner, label) in [
            (Corner::TopLeft, "Top left"),
            (Corner::TopRight, "Top right"),
            (Corner::BottomLeft, "Bottom left"),
            (Corner::BottomRight, "Bottom right"),
        ] {
            ui.selectable_value(&mut mark.corner, corner, label);
        }
    });
    ui.vertical(|ui| {
        ui.add(
            Slider::new(&mut mark.size, 50..=150)
                .suffix("%")
                .text("Size"),
        );
        ui.add(
            Slider::new(&mut mark.opacity, 10..=100)
                .suffix("%")
                .text("Opacity"),
        );
    });
}

#[test]
fn watermark_controls_fit_narrow_settings() {
    let mut draft = Settings {
        watermark: "Channel".into(),
        ..Default::default()
    };
    for (width, scale) in [(360., 1.5), (560., 1.)] {
        for style in [config::MarkStyle::Label, config::MarkStyle::Image] {
            draft.mark.style = style;
            let ctx = Context::default();
            preferences::contrast(&ctx, scale > 1., config::Accent::default());
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 400.))),
                ..Default::default()
            };
            input
                .viewports
                .entry(ViewportId::ROOT)
                .or_default()
                .native_pixels_per_point = Some(scale);
            let output = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    watermark_controls(ui, &mut draft, &mut String::new());
                    assert!(
                        ui.min_rect().width() <= width,
                        "{width} {:?}",
                        ui.min_rect()
                    );
                });
            });
            for label in ["Top left", "Bottom right", "Size", "Opacity"] {
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,Shape::Text(t) if t.galley.text()==label && t.visual_bounding_rect().right()<=width)), "{label}");
            }
        }
    }
}

#[test]
fn dashboard_session_text_stays_above_controls() {
    let ctx = Context::default();
    let stats = "12W 10L   120/100/205 K/D/A   659m";
    let waiting = "Waiting for League client";
    for width in [300., 600., 940.] {
        for (session, points) in [
            ("", waiting),
            (stats, waiting),
            (stats, "Solo/Duo +12 LP   Flex -8 LP"),
        ] {
            let mut controls = 0.;
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 200.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let mut recap = String::from("Ahri    Ranked Solo/Duo    Victory   32:15    ·    10/2/8 K/D/A    ·    256 CS");
                        session_summary(ui, session, points, &mut recap);
                        controls = ui.button("Favourites").rect.top();
                    });
                },
            );
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, Shape::Text(text)
                if text.galley.text().contains("256 CS") && text.visual_bounding_rect().bottom() < controls
                && text.visual_bounding_rect().right() <= width)));
            assert!(output.shapes.iter().any(|shape| {
                let Shape::Text(text) = &shape.shape else {
                    return false;
                };
                text.galley.text().contains(session)
                    && text.galley.text().contains(points)
                    && text.visual_bounding_rect().bottom() < controls
                    && text.visual_bounding_rect().right() <= width
            }));
        }
    }
}

fn portrait(ui: &mut Ui, sheets: &mut HashMap<usize, TextureHandle>, c: &catalog::Champion) {
    let texture = sheets.entry(c.sheet).or_insert_with(|| {
        let img = image::load_from_memory(catalog::SHEETS[c.sheet])
            .expect("bundled sprite")
            .into_rgba8();
        ui.ctx().load_texture(
            format!("portraits-{}", c.sheet),
            ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img),
            TextureOptions::LINEAR,
        )
    });
    let size = texture.size_vec2();
    let uv = Rect::from_min_size(
        (vec2(c.x as f32, c.y as f32) / size).to_pos2(),
        Vec2::splat(48.) / size,
    );
    ui.add(
        Image::new((texture.id(), Vec2::splat(42.)))
            .uv(uv)
            .corner_radius(4),
    )
    .on_hover_text(&c.name);
}
#[derive(Default)]
struct GroupState {
    default_open: bool,
    exceptions: std::collections::HashSet<String>,
}

impl GroupState {
    fn open(&self, group: &str) -> bool {
        self.default_open != self.exceptions.contains(group)
    }

    fn toggle(&mut self, group: &str) {
        if !self.exceptions.remove(group) {
            self.exceptions.insert(group.to_owned());
        }
    }

    fn set_all(&mut self, open: bool) {
        self.default_open = open;
        self.exceptions.clear();
    }
}

#[test]
fn groups_start_closed_and_support_filtered_results() {
    let mut groups = GroupState::default();
    assert!(!groups.open("first"));
    groups.toggle("first");
    assert!(groups.open("first") && !groups.open("second"));
    groups.set_all(true);
    assert!(groups.open("first") && groups.open("second"));
    groups.toggle("first");
    assert!(!groups.open("first") && groups.open("second"));
    groups.set_all(false);
    assert!(!groups.open("first") && !groups.open("second"));
}

fn group_header(
    ui: &mut Ui,
    sheets: &mut HashMap<usize, TextureHandle>,
    clip: &Clip,
    count: usize,
    expanded: bool,
) -> bool {
    let d = &clip.details;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 64.), Sense::click());
    let labels = std::cell::LazyCell::new(|| {
        let count = format!("{count} {}", if count == 1 { "clip" } else { "clips" });
        let summary = clip.summary.map(|s| s.label()).unwrap_or_default();
        let details = [d.started.as_str(), d.queue.as_str(), summary.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty() && *s != "Queue unavailable")
            .collect::<Vec<_>>()
            .join("    ");
        (count, details)
    });
    let label = || {
        let (count, details) = &*labels;
        format!("{}    {details}    {count}", d.match_name)
    };
    r.widget_info(|| WidgetInfo::selected(WidgetType::CollapsingHeader, true, expanded, label()));
    if ui.is_rect_visible(rect) {
        let (count, details) = &*labels;
        let p = ui.painter();
        p.rect_filled(
            rect,
            6,
            if r.hovered() || r.has_focus() {
                LINE
            } else {
                Color32::from_rgb(33, 37, 45)
            },
        );
        if r.has_focus() {
            p.rect_stroke(rect, 6, Stroke::new(2_f32, accent(ui)), StrokeKind::Inside);
        }
        let c = rect.left_center() + vec2(20., 0.);
        let points = if expanded {
            [vec2(-5., -2.), vec2(0., 3.), vec2(5., -2.)]
        } else {
            [vec2(-2., -5.), vec2(3., 0.), vec2(-2., 5.)]
        };
        p.add(Shape::line(
            points.map(|v| c + v).to_vec(),
            Stroke::new(2_f32, if expanded { accent(ui) } else { SOFT }),
        ));
        p.text(
            rect.right_center() - vec2(16., 0.),
            Align2::RIGHT_CENTER,
            count,
            FontId::proportional(14.),
            SOFT,
        );
        let mut area = rect.shrink2(vec2(40., 0.));
        area.max.x -= 60.;
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(area)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                if let Some(c) = d.portrait {
                    portrait(ui, sheets, c);
                }
                ui.vertical(|ui| {
                    ui.add_space(if details.is_empty() { 21. } else { 11. });
                    ui.spacing_mut().item_spacing.y = 3.;
                    ui.add(
                        Label::new(RichText::new(&d.match_name).size(17.).color(WHITE)).truncate(),
                    );
                    if !details.is_empty() {
                        ui.add(Label::new(RichText::new(details).size(14.).color(SOFT)).truncate());
                    }
                });
            },
        );
    }
    r.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_ui(|ui| {
            ui.set_max_width(ui.spacing().tooltip_width);
            ui.label(label());
        })
        .clicked()
}
fn tray(ctx: &Context, icon: &IconData) -> anyhow::Result<TrayIcon> {
    let menu = Menu::new();
    let open = MenuItem::new("Open RiftClips", true, None);
    let quit = MenuItem::new("Quit RiftClips", true, None);
    menu.append_items(&[&open, &quit])?;
    let ctx = ctx.clone();
    let open_id = open.id().clone();
    let quit_id = quit.id().clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        let quit = event.id == quit_id;
        if !quit && event.id != open_id {
            return;
        }
        if quit {
            ctx.data_mut(|d| d.insert_temp(Id::new("quit"), true));
        }
        // Native restore wakes the hidden window, but winit also needs to
        // record that it is visible or it skips the next hide request.
        if native::tray_action(quit).is_err() || !quit {
            for cmd in [
                ViewportCommand::Visible(true),
                ViewportCommand::Minimized(false),
                if quit {
                    ViewportCommand::Close
                } else {
                    ViewportCommand::Focus
                },
            ] {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, cmd);
            }
        }
        ctx.request_repaint_of(ViewportId::ROOT);
    })));
    Ok(TrayIconBuilder::new()
        .with_tooltip(crate::TITLE)
        .with_icon(tray_icon::Icon::from_rgba(
            icon.rgba.clone(),
            icon.width,
            icon.height,
        )?)
        .with_menu(Box::new(menu))
        .build()?)
}

type Preview = (PathBuf, Option<ColorImage>);
struct ThumbJob {
    settings: Settings,
    path: PathBuf,
    seek: Option<(u64, mpsc::SyncSender<Option<ColorImage>>)>,
}

struct Thumbs {
    queue: mpsc::SyncSender<ThumbJob>,
    results: mpsc::Receiver<Preview>,
    cache: HashMap<PathBuf, (u64, Option<TextureHandle>)>,
}
impl Thumbs {
    fn new() -> Self {
        let (queue, jobs) = mpsc::sync_channel::<ThumbJob>(12);
        let (out, results) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(ThumbJob {
                settings: s,
                path,
                seek,
            }) = jobs.recv()
            {
                let image = if let Some((tick, _)) = &seek {
                    media::library_video(&s, &path)
                        .and_then(|_| media::thumbnail_at(&s, &path, *tick))
                } else {
                    media::thumbnail(&s, &path)
                };
                let img = image
                    .ok()
                    .map(|im| ColorImage::from_rgba_unmultiplied([320, 180], &im));
                if let Some((_, response)) = seek {
                    let _ = response.try_send(img);
                } else if out.send((path, img)).is_err() {
                    break;
                }
            }
        });
        Self {
            queue,
            results,
            cache: HashMap::new(),
        }
    }
    fn paint(&mut self, ui: &mut Ui, s: &Settings, path: &Path, r: Rect) {
        for (p, img) in self.results.try_iter() {
            if let Some((_, t)) = self.cache.get_mut(&p) {
                *t = img.map(|im| ui.ctx().load_texture("preview", im, TextureOptions::LINEAR));
            }
        }
        let frame = ui.ctx().cumulative_frame_nr();
        if let Some((last, Some(t))) = self.cache.get_mut(path) {
            *last = frame;
            ui.painter().image(
                t.id(),
                r,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                WHITE,
            );
        } else {
            ui.painter().rect_filled(r, 4, LINE);
            if !self.cache.contains_key(path)
                && self
                    .queue
                    .try_send(ThumbJob {
                        settings: s.clone(),
                        path: path.into(),
                        seek: None,
                    })
                    .is_ok()
            {
                if self.cache.len() >= 128
                    && let Some(old) = self
                        .cache
                        .iter()
                        .min_by_key(|(_, (last, _))| *last)
                        .map(|(path, _)| path.clone())
                {
                    self.cache.remove(&old);
                }
                self.cache.insert(path.into(), (frame, None));
            }
        }
        let c = r.center();
        ui.painter()
            .circle_filled(c, 14., Color32::from_black_alpha(155));
        ui.painter().add(Shape::convex_polygon(
            vec![c + vec2(-4., -6.), c + vec2(6., 0.), c + vec2(-4., 6.)],
            WHITE,
            Stroke::NONE,
        ));
    }
}

fn favourite_button(ui: &mut Ui, clip: &Clip, starred: &mut bool) {
    ui.add_enabled_ui(clip.protection.is_some() && clip.name.is_some(), |ui| {
        Icon::Star.toggle(ui, "Favourite", starred);
    });
}

fn toggle_favourite(
    workers: Option<&Workers>,
    settings: &Settings,
    clip: &Clip,
    notice: &mut String,
) {
    if let (Some((path, _)), Some(old)) = (&clip.name, &clip.protection) {
        let job = Work::Favourite(
            settings.library.clone(),
            clip.file.clone(),
            path.clone(),
            old.clone(),
        );
        if let Err(reason) = queue_media(workers.map(|w| &w.media), job) {
            *notice = format!("{reason} Favourite unchanged.");
        }
    }
}

fn queue_media(queue: Option<&mpsc::SyncSender<Work>>, job: Work) -> Result<(), &'static str> {
    const UNAVAILABLE: &str = "Media worker unavailable.";
    queue
        .ok_or(UNAVAILABLE)?
        .try_send(job)
        .map_err(|err| match err {
            mpsc::TrySendError::Full(_) => "Queue busy.",
            mpsc::TrySendError::Disconnected(_) => UNAVAILABLE,
        })
}

#[derive(Default, Clone, Copy, PartialEq)]
struct Archive {
    days: u32,
    result: Option<bool>,
    notes: bool,
}
impl Archive {
    fn show(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("age")
                .selected_text(if self.days == 0 {
                    "All dates".into()
                } else {
                    format!("Last {} days", self.days)
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.days, 0, "All dates");
                    for days in [7, 30, 90, 365] {
                        ui.selectable_value(&mut self.days, days, format!("Last {days} days"));
                    }
                });
            for (value, label) in [
                (None, "Any result"),
                (Some(true), "Wins"),
                (Some(false), "Losses"),
            ] {
                ui.selectable_value(&mut self.result, value, label);
            }
            ui.checkbox(&mut self.notes, "With notes");
        });
    }
    fn accepts(self, clip: &crate::media::Clip) -> bool {
        clip.recent(self.days)
            && (self.result.is_none() || self.result == clip.summary.and_then(|s| s.outcome()))
            && (!self.notes
                || clip
                    .note
                    .as_ref()
                    .is_some_and(|(_, s)| !s.trim().is_empty()))
    }
}
#[test]
fn archive_filters_exclude_missing_information() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("play.mkv"), [0; 512]).unwrap();
    let clips = crate::media::scan(root.path()).unwrap();
    let mut filter = Archive {
        days: 7,
        ..Default::default()
    };
    assert!(filter.accepts(&clips[0]));
    filter.notes = true;
    assert!(!filter.accepts(&clips[0]));
    filter.notes = false;
    filter.result = Some(false);
    assert!(!filter.accepts(&clips[0]));
}
pub struct App {
    rpc: crate::rpc::Service,
    setup: Option<setup::Wizard>,
    updater: Updater,
    development: crate::development::Launcher,
    workers: Option<Workers>,
    coach: coaching::Panel,
    section: usize,
    page: Page,
    previous_page: Page,
    transition: Option<f64>,
    about: about::Section,
    artwork: about::Artwork,
    settings: Settings,
    draft: Settings,
    password: String,
    retrying: bool,
    health: health::Panel,
    state: String,
    notice: String,
    session: String,
    recap: String,
    points: String,
    rank: String,
    overlay_ready: bool,
    logo: TextureHandle,
    sheets: HashMap<usize, TextureHandle>,
    tray: Option<TrayIcon>,
    logon_failed: bool,
    dashboard: dashboard::Dashboard,
    accounts: accounts::Panel,
    clips: Vec<Clip>,
    views: extensions::Views,
    source_picker_open: bool,
    device_scan: Option<std::thread::JoinHandle<(Vec<crate::audio::Source>, bool)>>,
    applications: Vec<crate::audio::Source>,
    search: [String; 2],
    groups: GroupState,
    filter: usize,
    archive: Archive,
    reverse: bool,
    player: Option<player::Player>,
    favourites: bool,
    cleanup: Vec<media::Removal>,
    removal: Option<media::Removal>,
    thumbs: Thumbs,
    loading: bool,
    startup: Option<startup::Splash>,
    benchmark: Option<mpsc::Receiver<String>>,
    benchmark_result: String,
    editor: Option<editor::Editor>,
}
fn apply_style(ctx: &Context, settings: &Settings) {
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(10., 9.);
        s.spacing.button_padding = vec2(12., 7.);
        s.spacing.interact_size.y = 30.;
        s.visuals.widgets.inactive.weak_bg_fill = LINE;
        s.visuals.widgets.inactive.fg_stroke.color = WHITE;
        s.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(62, 67, 77);
        s.visuals.extreme_bg_color = SIDE;
        s.visuals.widgets.active.fg_stroke = Stroke::new(2_f32, WHITE);
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(15.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(14.));
    });
    preferences::contrast(ctx, settings.high_contrast, settings.accent);
}

impl App {
    pub fn new(ctx: &Context, icon: IconData, settings: Settings) -> Self {
        ctx.set_visuals(Visuals::dark());
        ctx.on_end_pass(
            "keyboard focus",
            std::sync::Arc::new(|ctx| {
                if let Some(id) = ctx.memory(|m| m.focused())
                    && let Some(control) = ctx.read_response(id)
                    && control.has_focus()
                    && control.interact_rect.is_positive()
                {
                    ctx.layer_painter(control.layer_id).rect_stroke(
                        control.interact_rect.expand(1.),
                        4,
                        Stroke::new(2_f32, WHITE),
                        StrokeKind::Inside,
                    );
                }
            }),
        );
        apply_style(ctx, &settings);
        let logo = ctx.load_texture(
            "mark",
            ColorImage::from_rgba_unmultiplied([128, 128], &icon.rgba),
            TextureOptions::LINEAR,
        );
        let coach = coaching::Panel::new(&settings);
        let workers = Workers::start(settings.clone(), coach.service.feed.clone());
        let tray = tray(ctx, &icon).ok();
        let setup = setup::Wizard::first_run();
        let rpc = crate::rpc::Service::new(setup.is_none().then_some(&settings));
        let mut app = Self {
            logon_failed: logon::sync(settings.start_with_windows).is_err(),
            setup,
            rpc,
            updater: Updater::default(),
            development: crate::development::Launcher::new(),
            coach,
            workers: Some(workers),
            section: 0,
            page: Page::Dashboard,
            previous_page: Page::Dashboard,
            transition: None,
            dashboard: Default::default(),
            accounts: Default::default(),
            about: about::Section::default(),
            artwork: about::Artwork::default(),
            draft: settings.clone(),
            settings,
            password: String::new(),
            retrying: false,
            health: health::Panel::default(),
            state: "Starting".into(),
            notice: if tray.is_none() {
                "Tray unavailable. Closing exits RiftClips.".into()
            } else {
                String::new()
            },
            session: String::new(),
            recap: String::new(),
            points: String::new(),
            rank: String::new(),
            overlay_ready: false,
            logo,
            sheets: HashMap::new(),
            tray,
            clips: vec![],
            views: extensions::load(&crate::config::data().join("Extensions")),
            source_picker_open: false,
            device_scan: None,
            applications: vec![],
            search: Default::default(),
            groups: Default::default(),
            filter: 0,
            archive: Default::default(),
            reverse: false,
            player: None,
            favourites: false,
            cleanup: vec![],
            removal: None,
            thumbs: Thumbs::new(),
            loading: false,
            startup: Some(startup::Splash::new()),
            benchmark: None,
            benchmark_result: String::new(),
            editor: None,
        };
        app.refresh();
        app
    }
    fn refresh(&mut self) {
        self.loading = self
            .workers
            .as_ref()
            .unwrap()
            .media
            .try_send(Work::Scan(self.settings.library.clone()))
            .is_ok();
        if !self.loading {
            self.notice = "Media queue busy".into();
        }
    }
    fn command(&mut self, task: Task, msg: &str) {
        self.notice = if self.workers.as_ref().unwrap().tx.try_send(task).is_ok() {
            msg
        } else {
            "Capture worker unavailable"
        }
        .into();
    }
    fn save(&mut self) {
        let window_only = self.setup.is_none()
            && self.password.is_empty()
            && self.draft.only_window_changes(&self.settings);
        let result = if window_only {
            self.draft.save_window_preferences(&self.settings)
        } else {
            self.draft.save(&self.password)
        };
        if let Err(e) = result {
            self.notice = e.to_string();
            return;
        }
        self.setup = None;
        self.password = String::new();
        if self.draft.start_with_windows != self.settings.start_with_windows || self.logon_failed {
            self.logon_failed = logon::sync(self.draft.start_with_windows).is_err();
        }
        if self.settings.library != self.draft.library || self.settings.engine != self.draft.engine
        {
            self.health = health::Panel::default();
        }
        self.settings = self.draft.clone();
        self.coach.service.league(&self.settings);
        let message = if self.logon_failed {
            "Preferences saved, but Windows startup could not be updated."
        } else {
            "Settings saved"
        };
        if window_only {
            self.notice = message.into();
            return;
        }
        self.rpc.configure(&self.settings);
        self.command(Task::Configure(Box::new(self.settings.clone())), message);
        self.thumbs.cache.clear();
        self.refresh();
    }
    fn sidebar(&mut self, ui: &mut Ui) {
        ui.add_space(6.);
        for (page, key) in [
            (Page::Dashboard, Key::Home),
            (Page::Clips, Key::Num1),
            (Page::Matches, Key::Num2),
            (Page::Events, Key::Num3),
            (Page::Settings, Key::Num4),
            (Page::About, Key::Num5),
        ] {
            if page == Page::Events {
                ui.add_space(8.);
                ui.separator();
                ui.add_space(8.);
            }
            let active = page == self.page;
            let color = if active { accent(ui) } else { SOFT };
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 41.), Sense::click());
            r.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, true, active, page.title())
            });
            if active || r.hovered() || r.has_focus() {
                ui.painter().rect_filled(
                    rect,
                    5,
                    if active {
                        BG.lerp_to_gamma(accent(ui), 0.1)
                    } else {
                        LINE
                    },
                );
            }
            if r.has_focus() {
                ui.painter().rect_stroke(
                    rect,
                    5,
                    Stroke::new(2_f32, accent(ui)),
                    StrokeKind::Inside,
                );
            }
            let c = rect.left_center() + vec2(19., 0.);
            let p = ui.painter();
            let pen = Stroke::new(1.6_f32, color);
            match page {
                Page::Dashboard => {
                    let outline = [
                        (-9., -1.),
                        (0., -9.),
                        (9., -1.),
                        (7., -1.),
                        (7., 8.),
                        (2., 8.),
                        (2., 2.),
                        (-2., 2.),
                        (-2., 8.),
                        (-7., 8.),
                        (-7., -1.),
                    ];
                    p.add(Shape::closed_line(
                        outline.into_iter().map(|(x, y)| c + vec2(x, y)).collect(),
                        pen,
                    ));
                }
                Page::Clips => {
                    for x in [-4.5, 4.5] {
                        for y in [-4.5, 4.5] {
                            p.rect_stroke(
                                Rect::from_center_size(c + vec2(x, y), vec2(6., 6.)),
                                1,
                                pen,
                                StrokeKind::Middle,
                            );
                        }
                    }
                }
                Page::Matches => {
                    p.rect_stroke(
                        Rect::from_center_size(c, vec2(18., 14.)),
                        2,
                        pen,
                        StrokeKind::Middle,
                    );
                    p.add(Shape::convex_polygon(
                        vec![c + vec2(-2., -3.5), c + vec2(4., 0.), c + vec2(-2., 3.5)],
                        color,
                        Stroke::NONE,
                    ));
                }
                Page::Events => {
                    p.circle_stroke(c, 8., pen);
                    p.circle_filled(c, 3.5, color);
                }
                Page::About => {
                    p.circle_stroke(c, 8., pen);
                    p.circle_filled(c - vec2(0., 3.5), 1.1, color);
                    p.line_segment([c - vec2(0., 0.5), c + vec2(0., 4.)], pen);
                }
                Page::Settings => {
                    for y in [-4., 4.] {
                        p.line_segment([c + vec2(-8., y), c + vec2(8., y)], pen);
                        p.circle_filled(c + vec2(-y, y), 3., color);
                    }
                }
            }
            p.text(
                rect.left_center() + vec2(39., 0.),
                Align2::LEFT_CENTER,
                page.title(),
                FontId::proportional(15.),
                color,
            );
            if active {
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.left_center() - vec2(0., 10.), vec2(3., 20.)),
                    1,
                    accent(ui),
                );
            }
            if r.clicked() || shortcut(ui.ctx(), key) {
                self.page = page;
            }
            r.on_hover_text(format!("Ctrl+{}", key.name()));
        }
        if ui.available_height() < 260. {
            ScrollArea::vertical()
                .id_salt("sidebar-status")
                .show(ui, |ui| self.sidebar_status(ui));
        } else {
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| self.sidebar_status(ui));
        }
    }

    fn sidebar_status(&mut self, ui: &mut Ui) {
        if ui.button("Quit RiftClips").clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(Id::new("quit"), true));
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        if matches!(self.updater.status, Some(Status::Available(..)))
            && primary(ui, "Update available")
        {
            self.section = 4;
            self.page = Page::Settings;
        }
        if cfg!(debug_assertions) {
            if let Some(name) = &self.development.branch
                && name != concat!("v", env!("CARGO_PKG_VERSION"))
            {
                ui.add(Label::new(name).truncate()).on_hover_text(name);
            }
            ui.label(RichText::new("Development").strong().color(accent(ui)));
        }
        ui.add_space(6.);
        muted(
            ui,
            format!("{:.2} GB in library", self.dashboard.bytes as f64 / 1e9),
        );
        if self.retrying && ui.button("Retry capture now").clicked() {
            self.command(Task::Retry, "Retrying capture...");
        }
        self.health.indicator(ui, &self.state, self.retrying);
        ui.separator();
    }
    fn updates(&mut self, ui: &mut Ui) {
        // Surface a pending installer on the recording page before a game starts.
        if self.section != 4 && !matches!(self.updater.status, Some(Status::Available(..))) {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong(concat!("RiftClips v", env!("CARGO_PKG_VERSION")));
            if ui
                .add_enabled(!self.updater.busy(), Button::new("Check for updates"))
                .clicked()
            {
                self.updater.start();
            }
            ui.hyperlink_to("GitHub Releases", updater::RELEASES);
        });
        ui.checkbox(
            &mut self.draft.check_updates,
            if Updater::installed() {
                "Automatically check GitHub and download updates"
            } else {
                "Automatically check GitHub for updates"
            },
        );
        if self.updater.busy() {
            muted(
                ui,
                "Checking for updates and preparing any new installer...",
            );
        }
        match &self.updater.status {
            Some(Status::Available(version, Some(setup))) => {
                ui.label(format!(
                    "RiftClips {version} is ready. Finish your game and save settings first."
                ));
                if primary(ui, "Quit and open setup") {
                    if setup.launch() {
                        ui.ctx().data_mut(|d| d.insert_temp(Id::new("quit"), true));
                        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                    } else {
                        self.notice = "Setup did not open. RiftClips is still running.".into();
                    }
                }
            }
            Some(Status::Available(version, None)) => {
                ui.label(format!("RiftClips {version} is available. Download the portable ZIP or standalone app from GitHub Releases."));
            }
            Some(Status::Current) => muted(ui, "No newer stable release."),
            Some(Status::Failed(message)) => {
                ui.label(*message);
            }
            None => {}
        }
        ui.separator();
    }
    fn audio_settings(&mut self, ui: &mut Ui) {
        use crate::audio::LIMIT;
        if self.device_scan.as_ref().is_some_and(|h| h.is_finished()) {
            match self.device_scan.take().unwrap().join() {
                Ok((list, ok)) => {
                    self.applications = list;
                    if !ok {
                        self.notice =
                            "Unable to list Windows audio devices. Try Refresh devices.".into();
                    }
                }
                Err(_) => self.notice = "Audio device scan stopped.".into(),
            }
        }
        let mut refresh = false;
        let sources = &mut self.draft.audio_sources;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Audio");
            muted(
                ui,
                format!("Game audio on, {} of {LIMIT} added", sources.len()),
            );
            if ui
                .add_enabled(sources.len() < LIMIT, Button::new("Add source"))
                .clicked()
            {
                self.source_picker_open = true;
                refresh = true;
            }
            if self.device_scan.is_some() {
                ui.spinner();
            } else if ui.button("Refresh devices").clicked() {
                refresh = true;
            }
        });
        ui.add_enabled(
            !sources.is_empty(),
            Checkbox::new(
                &mut self.draft.separate_audio,
                "Keep separate tracks for editing",
            ),
        );
        if !sources.is_empty() && self.draft.separate_audio {
            muted(
                ui,
                "Track 1 is the full mix, track 2 is game audio, then one per source in order. Discord copies use the full mix.",
            );
        }
        if self.source_picker_open {
            self.source_picker_open = source_picker::show(
                ui.ctx(),
                sources,
                &self.applications,
                self.device_scan.is_some(),
                &mut refresh,
            );
        }
        if refresh && self.device_scan.is_none() {
            self.device_scan = Some(std::thread::spawn(|| {
                let devices = crate::audio::devices();
                let ok = devices.is_ok();
                let mut list = devices.unwrap_or_default();
                list.extend(crate::audio::applications());
                (list, ok)
            }));
        }
        let mut remove = None;
        for (i, source) in sources.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [(ui.available_width() - 85.).max(80.), 22.],
                    Label::new(format!("{}. {}", i + 1, source.label())).truncate(),
                )
                .on_hover_text(source.label());
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            sources.remove(i);
        }
        muted(
            ui,
            "Outputs include all playback, including calls and possibly duplicate game sound. All sources mix into clips and Discord copies.",
        );
    }
    fn settings(&mut self, ui: &mut Ui) {
        let obs = self.draft.engine == Engine::Obs;
        match self.section {
            0 => {
                self.recording(ui);
                if obs && self.settings.engine == Engine::Obs {
                    self.obs_setup(ui);
                }
            }
            1 if obs => muted(
                ui,
                "Choose recording devices in OBS under Settings → Audio.",
            ),
            1 => self.audio_settings(ui),
            2 => self.sharing(ui, obs),
            3 => self.league(ui, obs),
            7 => self.coach.settings(ui),
            6 => preferences::windows(ui, &mut self.draft, self.tray.is_some(), self.logon_failed),
            5 => {
                preferences::appearance(ui, &mut self.draft);
                ui.add_space(14.);
                ui.strong("Keyboard shortcuts");
                Grid::new("shortcuts").spacing([26., 12.]).show(ui, |ui| {
                    for (keys, action) in [
                        ("Ctrl+Home", "Dashboard"),
                        ("Ctrl+1 / Ctrl+2", "Clips / Full matches"),
                        ("Ctrl+3 / Ctrl+4", "Capture events / Settings"),
                        ("Ctrl+5", "About RiftClips"),
                        ("Ctrl+F", "Search the library"),
                        ("Escape", "Clear filters while searching"),
                        ("Ctrl+S", "Save pending settings"),
                        ("Tab / Shift+Tab", "Next / previous control"),
                    ] {
                        ui.strong(keys);
                        ui.label(action);
                        ui.end_row();
                    }
                });
            }
            _ => {
                self.updates(ui);
                self.development.show(ui);
                ui.separator();
                ui.label("Local report includes version, capture settings, audio input count and availability checks. Paths and logs are excluded.");
                if ui.button("Export diagnostic report").clicked() {
                    self.notice = match queue_media(
                        self.workers.as_ref().map(|w| &w.media),
                        Work::Diagnostics(self.settings.clone()),
                    ) {
                        Ok(()) => "Saving report…".into(),
                        Err(e) => e.into(),
                    };
                }
            }
        }
    }
    fn recording(&mut self, ui: &mut Ui) {
        ui.strong("Capture source");
        self.choose_engine(ui);
        self.recording_options(ui);
        ui.add_space(14.);
        ui.strong("Test recording");
        let obs = self.draft.engine == Engine::Obs;
        ui.horizontal_wrapped(|ui| {
            if obs && self.settings.engine == Engine::Obs && ui.button("Check connection").clicked()
            {
                self.command(Task::Check, "Checking saved connection...");
            }
            if ui
                .add_enabled(
                    self.draft.engine == self.settings.engine,
                    Button::new("Save test clip"),
                )
                .clicked()
            {
                self.command(Task::Test, "Preparing an 8 second replay...");
            }
        });
        muted(
            ui,
            if self.draft.engine != self.settings.engine {
                "Save the capture source before testing."
            } else if self.settings.engine == Engine::Obs {
                "Tests use saved settings and record the current OBS scene and audio."
            } else {
                "Tests use saved settings. Start a Practice Tool game to test game video and sound."
            },
        );
        ui.add_space(8.);
    }
    fn choose_engine(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.draft.engine, Engine::Obs, "OBS Replay Buffer");
            ui.selectable_value(
                &mut self.draft.engine,
                Engine::Lightweight,
                "Lightweight Recorder",
            );
        });
    }
    fn recording_options(&mut self, ui: &mut Ui) {
        let obs = self.draft.engine == Engine::Obs;
        if !obs {
            use crate::banners::Game;
            ui.checkbox(&mut self.draft.auto_detect, "Automatically detect the game");
            if self.draft.auto_detect {
                muted(
                    ui,
                    "Captures one visible supported game at a time, including menus outside League. Full recording applies to all games. Choose a game below to edit event settings.",
                );
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(if self.draft.auto_detect {
                    "Edit settings for"
                } else {
                    "Game"
                });
                for game in [Game::League, Game::Tft, Game::Valorant, Game::Siege] {
                    ui.selectable_value(&mut self.draft.game, game, game.label());
                }
            });
            if self.draft.auto_detect {
                muted(
                    ui,
                    "League and TFT require local game mode data. Valorant and Siege highlights require OCR.",
                );
            } else if self.draft.other_game() {
                muted(
                    ui,
                    "Experimental · Captures the selected window including menus.",
                );
                if self.draft.game == Game::Tft {
                    muted(
                        ui,
                        "TFT shares the League game window. Switch back before playing League.",
                    );
                }
            } else {
                muted(
                    ui,
                    "League game window only   ·   Game audio   ·   Hardware video encoding",
                );
            }
        }
        ui.horizontal_wrapped(|ui| {
            if !obs {
                ui.checkbox(&mut self.draft.force_hdr, "Force HDR tone mapping")
                    .on_hover_text(
                        "Use only when Windows HDR is on and automatic detection fails.",
                    );
                let label=if self.draft.other_game(){"Record whole window session"}else{"Record full matches"};ui.checkbox(&mut self.draft.full_match,label);
                if self.draft.full_match {
                    ui.checkbox(&mut self.draft.match_clips, "Save event clips too");
                }
            } else {
                muted(ui, "Event clips use the OBS replay buffer. Set resolution and FPS in OBS under Settings → Video.");
            }
            if obs && ui.button("Import from OBS").clicked() {
                match config::import() {
                    Ok((p, pass)) => {
                        self.draft.port = p;
                        self.password = pass;
                        self.notice =
                            "Imported. Save to store in Windows Credential Manager.".into()
                    }
                    Err(_) => self.notice = "Check OBS WebSocket configuration.".into(),
                }
            }
        });
        if !obs {
            use crate::config::{FrameRate, Quality, Resolution};
            ui.checkbox(&mut self.draft.quick_sync, "Require Intel Quick Sync")
                .on_hover_text(
                    "When off, automatically try NVIDIA, AMD and Intel hardware in order.",
                );
            ui.horizontal_wrapped(|ui| {
                ui.label("Recording codec");
                ui.selectable_value(&mut self.draft.hevc, false, "H.264");
                ui.selectable_value(&mut self.draft.hevc, true, "HEVC")
                    .on_hover_text("Requires a hardware HEVC encoder and a compatible player.");
            });
            if let Some(rx) = &self.benchmark {
                match rx.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => {}
                    result => {
                        self.benchmark_result =
                            result.unwrap_or_else(|_| "Benchmark interrupted.".into());
                        self.benchmark = None;
                    }
                }
            }
            let busy = self.benchmark.is_some();
            if ui.add_enabled(!busy, Button::new(if busy { "Testing encoders…" } else { "Benchmark encoders" }))
                .on_hover_text("Encode 120 synthetic frames per encoder at the selected settings using saved FFmpeg. Includes startup time. Run outside a match to avoid GPU contention.")
                .clicked() {
                let (tx, rx) = mpsc::channel();
                let mut s = self.settings.clone();
                s.resolution = self.draft.resolution;
                s.frame_rate = self.draft.frame_rate;
                s.quality = self.draft.quality;
                match queue_media(self.workers.as_ref().map(|w| &w.editor), Work::Benchmark(s, tx)) {
                    Ok(()) => { self.benchmark = Some(rx); self.benchmark_result.clear(); }
                    Err(reason) => self.benchmark_result = reason.into(),
                }
            }
            if !self.benchmark_result.is_empty() {
                muted(ui, &self.benchmark_result);
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Resolution");
                for resolution in Resolution::ALL {
                    let (width, height) = resolution.dimensions();
                    ui.selectable_value(
                        &mut self.draft.resolution,
                        resolution,
                        format!("{height}p"),
                    )
                    .on_hover_text(format!("{width} × {height}"));
                }
                ui.separator();
                ui.label("FPS");
                for rate in FrameRate::ALL {
                    ui.selectable_value(&mut self.draft.frame_rate, rate, rate.fps().to_string());
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Video quality");
                for (level, label) in [
                    (Quality::Compact, "Compact · 2 Mbps"),
                    (Quality::Balanced, "Balanced · 4 Mbps"),
                    (Quality::High, "High · 5 Mbps"),
                ] {
                    ui.selectable_value(&mut self.draft.quality, level, label);
                }
            });
        }
        if self.draft.record_match() {
            muted(
                ui,
                format!(
                    "Allow about {} GB per hour plus temporary space. Saving settings splits a recording.",
                    match self.draft.quality {
                        config::Quality::Compact => "1",
                        config::Quality::Balanced => "2",
                        config::Quality::High => "2.5",
                    }
                ),
            );
        } else {
            muted(ui, "Choose which plays to save in Events.");
        }
        if self.setup.is_none() {
            ui.add_space(14.);
            ui.strong(if obs { "Connection and paths" } else { "Paths" });
        }
        let field_width = (ui.available_width() - 187.).clamp(180., 620.);
        Grid::new("settings").spacing([18., 12.]).show(ui, |ui| {
            if obs {
                let port = ui.label("WebSocket port");
                ui.add(DragValue::new(&mut self.draft.port).range(1..=65535))
                    .labelled_by(port.id);
                ui.end_row();
                let password = ui.label("OBS password");
                ui.add(
                    TextEdit::singleline(&mut self.password)
                        .vertical_align(Align::Center)
                        .min_size(vec2(field_width, 32.))
                        .password(true)
                        .hint_text("Blank keeps saved password"),
                )
                .labelled_by(password.id);
                ui.end_row();
            }
            for (label, path, exe) in [
                ("Library", &mut self.draft.library, None),
                ("FFmpeg", &mut self.draft.ffmpeg, Some("ffmpeg.exe")),
                ("OBS Studio", &mut self.draft.obs, Some("obs64.exe")),
                ("League folder", &mut self.draft.league, None),
            ] {
                if !obs && label == "OBS Studio" {
                    continue;
                }
                let mut text = path.to_string_lossy().to_string();
                let name = ui.label(label);
                if ui
                    .add(
                        TextEdit::singleline(&mut text)
                            .desired_width(field_width)
                            .vertical_align(Align::Center)
                            .min_size(vec2(field_width, 32.)),
                    )
                    .labelled_by(name.id)
                    .changed()
                {
                    *path = text.into();
                }
                let browse = Icon::Folder.button(ui, &format!("Browse for {label}"));
                if browse.clicked() {
                    match native::browse(exe) {
                        Ok(Some(selected)) => *path = selected,
                        Ok(None) => (),
                        Err(_) => {
                            self.notice =
                                format!("Choose a local {} for {label}.", exe.unwrap_or("folder"))
                        }
                    }
                }
                ui.end_row();
            }
        });
        if self.setup.is_none() {
            ui.add_space(14.);
            ui.strong("Storage");
            if ui
                .add_enabled(
                    self.draft.library == self.settings.library,
                    Button::new("Recover interrupted matches"),
                )
                .on_hover_text(
                    "Try to rebuild unfinished full matches. Original .ts files are kept.",
                )
                .clicked()
            {
                self.notice = match queue_media(
                    self.workers.as_ref().map(|w| &w.media),
                    Work::Recover(self.settings.clone()),
                ) {
                    Ok(()) => "Checking unfinished matches…".into(),
                    Err(e) => e.into(),
                };
            }
        }
        ui.horizontal_wrapped(|ui| {
            let bytes = self.clips.iter().map(|c| c.bytes).sum::<u64>();
            ui.label(format!("Library {:.1} GB", bytes as f64 / 1e9));
            let limit_label = ui.label("Storage limit");
            ui.add(
                DragValue::new(&mut self.draft.limit_gb)
                    .range(0..=100000)
                    .suffix(" GB"),
            )
            .labelled_by(limit_label.id);
            let limit = u64::from(self.draft.limit_gb) * 1_000_000_000;
            if limit == 0 {
                self.draft.auto_clean = false;
                ui.label("Unlimited");
            } else if bytes > limit
                && ui
                    .add_enabled(
                        self.player.is_none() && self.draft.library == self.settings.library,
                        Button::new("Review cleanup"),
                    )
                    .clicked()
            {
                self.cleanup = media::plan(&self.settings.library, &self.clips, limit, None);
                if self.cleanup.is_empty() {
                    self.notice = "No eligible recordings. Check favourites and exports.".into();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            use crate::config::Cadence::*;
            ui.label("Automatic recaps");
            ui.selectable_value(&mut self.draft.recaps, Off, "Off");
            ui.selectable_value(&mut self.draft.recaps, Weekly, "Weekly");
            ui.selectable_value(&mut self.draft.recaps, Monthly, "Monthly");
        });
        if self.draft.recaps != crate::config::Cadence::Off {
            muted(
                ui,
                "Checks hourly while open. Saves stats and up to five clips with first-track audio from the previous calendar period in Compilations.",
            );
        }
        if self.draft.limit_gb > 0 {
            ui.checkbox(
                &mut self.draft.auto_clean,
                "Automatically delete oldest non-favourites after recording",
            );
            muted(
                ui,
                "Permanent deletion. Automatic cleanup only removes new RiftClips recordings. Favourites and Discord exports count toward the limit but are kept.",
            );
        }
    }
    fn sharing(&mut self, ui: &mut Ui, obs: bool) {
        muted(
            ui,
            "Choose your Discord plan for exported copies. Originals stay in your library.",
        );
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut self.draft.auto_export,
                "Prepare Discord copies automatically",
            );
            for (cap, plan) in [(10, "Free"), (50, "Nitro Classic"), (500, "Nitro")] {
                ui.selectable_value(&mut self.draft.cap, cap, plan);
            }
        });
        if obs {
            muted(
                ui,
                "Exports include the first audio track, which may contain voice chat.",
            );
        }
        ui.add_space(8.);
        watermark_controls(ui, &mut self.draft, &mut self.notice);
        if let Err(e) = self.draft.brand() {
            ui.colored_label(ui.visuals().error_fg_color, e.to_string());
        }
        ui.separator();
        self.rpc.settings(ui, &mut self.draft);
    }
    fn league(&mut self, ui: &mut Ui, obs: bool) {
        ui.checkbox(
            &mut self.draft.track_lp,
            "Track Solo/Duo and Flex LP (remember accounts on Dashboard)",
        );
        ui.checkbox(
            &mut self.draft.exact_queue,
            "Read exact queue from the local League client at match start",
        );
        ui.add_space(8.);
        ui.checkbox(
            &mut self.draft.rank,
            if obs {
                "Show my rank in OBS (460 \u{d7} 128 browser source)"
            } else {
                "Show my rank in the bottom-left of game clips"
            },
        );
        if self.draft.rank {
            ui.checkbox(
                &mut self.draft.rank_avg,
                "Include average rank of visible players during games",
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button("Copy browser URL").clicked() {
                    ui.ctx().copy_text(crate::overlay::URL.to_owned());
                }
                ui.add_enabled_ui(self.settings.rank && self.overlay_ready, |ui| {
                    if obs
                        && self.settings.engine == Engine::Obs
                        && ui.button("Add to OBS").clicked()
                    {
                        self.command(Task::AddRank, "Adding rank to the current scene...");
                    }
                    if ui.button("Sample").clicked() {
                        ui.ctx().open_url(OpenUrl::new_tab(
                            crate::overlay::URL.replace("/rank", "/sample"),
                        ));
                    }
                    if ui.button("Live preview").clicked() {
                        ui.ctx().open_url(OpenUrl::new_tab(crate::overlay::URL));
                    }
                });
            });
            ui.horizontal(|ui| {
                if ui.button("Copy text file path").clicked() {
                    ui.ctx()
                        .copy_text(config::data().join("rank.txt").display().to_string());
                }
                muted(
                    ui,
                    if self.rank.is_empty() {
                        "Waiting for League"
                    } else {
                        &self.rank
                    },
                );
            });
        }
    }
    fn obs_setup(&mut self, ui: &mut Ui) {
        ui.add_space(10.);
        muted(
            ui,
            "Setup switches to a new RiftClips profile and scene in OBS. Global audio devices stay active. Save connection settings first.",
        );
        if ui
            .add_enabled(
                !self.settings.rank || self.overlay_ready,
                Button::new("Create OBS profile and scene"),
            )
            .clicked()
        {
            self.command(Task::SetupObs, "Configuring OBS...");
        }
    }
    fn settings_page(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding.x = 8.;
            for (index, title) in [
                "Recording & paths",
                "Audio",
                "Discord",
                "League & rank",
                "Updates",
                "Accessibility",
                "Windows",
                "Coaching",
            ]
            .iter()
            .enumerate()
            {
                ui.selectable_value(&mut self.section, index, *title);
            }
        });
        ui.separator();
        ScrollArea::vertical()
            .id_salt(("preferences", self.section))
            .show(ui, |ui| self.settings(ui));
    }
    fn confirm_cleanup(&mut self, ctx: &Context) {
        if self.cleanup.is_empty() {
            return;
        }
        let mut delete = false;
        let mut cancel = false;
        let modal = Modal::new(Id::new("cleanup")).show(ctx, |ui| {
            ui.set_width(440.);
            let bytes = self.cleanup.iter().map(|c| c.bytes).sum::<u64>();
            ui.heading(format!(
                "Delete {} videos ({:.2} GB)?",
                self.cleanup.len(),
                bytes as f64 / 1e9
            ));
            ui.label("Review all videos, including imports. Deletion skips the Recycle Bin.");
            ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                for c in &self.cleanup {
                    ui.label(c.file.display().to_string());
                }
            });
            ui.horizontal(|ui| {
                cancel = ui.button("Cancel").clicked();
                delete = ui
                    .button(RichText::new("Delete permanently").color(Color32::LIGHT_RED))
                    .clicked();
            });
        });
        if delete {
            let job = Work::Cleanup(
                self.settings.library.clone(),
                std::mem::take(&mut self.cleanup),
            );
            self.notice = if self.workers.as_ref().unwrap().media.try_send(job).is_ok() {
                "Cleaning library..."
            } else {
                "Queue busy. Videos kept."
            }
            .into();
        } else if cancel || modal.should_close() {
            self.cleanup.clear();
        }
    }
    fn confirm_removal(&mut self, ctx: &Context) {
        let Some(request) = self.removal.as_ref() else {
            return;
        };
        let mut cancel = false;
        let mut delete = false;
        let dialog = Modal::new(Id::new("delete-recording")).show(ctx, |ui| {
            ui.set_width(400.);
            ui.heading("Permanently delete this video?");
            ui.label(request.file.display().to_string());
            muted(
                ui,
                "This removes the file from disk and skips the Recycle Bin. Other copies are kept.",
            );
            ui.horizontal(|ui| {
                cancel = ui.button("Cancel").clicked();
                delete = ui
                    .button(RichText::new("Delete permanently").color(Color32::LIGHT_RED))
                    .clicked();
            });
        });
        if delete {
            let request = self.removal.take().unwrap();
            self.notice = if self
                .workers
                .as_ref()
                .unwrap()
                .media
                .try_send(Work::Remove(request))
                .is_ok()
            {
                "Deleting video…"
            } else {
                "Queue busy. Video kept."
            }
            .into();
        } else if cancel || dialog.should_close() {
            self.removal = None;
        }
    }
    fn gallery(&mut self, ui: &mut Ui, focus_search: bool) {
        let matches = self.page == Page::Matches;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 34.;

            let search = ui
                .add(
                    TextEdit::singleline(&mut self.search[usize::from(matches)])
                        .desired_width(
                            (ui.available_width() - if matches { 218. } else { 378. })
                                .clamp(145., 520.),
                        )
                        .min_size(vec2(0., 34.))
                        .vertical_align(Align::Center)
                        .hint_text("Search library   Ctrl+F"),
                )
                .on_hover_text(
                    "Combine champion, event, date, victory or defeat and #tags from notes",
                );
            if focus_search {
                search.request_focus();
            }
            if (self.archive != Archive::default()
                || self.favourites
                || !self.search[usize::from(matches)].is_empty()
                || (!matches && self.filter != 0))
                && (Icon::Close.button(ui, "Clear filters").clicked()
                    || (search.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape))))
            {
                self.archive = Archive::default();
                self.favourites = false;
                self.search[usize::from(matches)].clear();
                if !matches {
                    self.filter = 0;
                }
            }
            if !matches {
                let filter = ComboBox::from_id_salt("filter")
                    .width(148.)
                    .selected_text(if self.filter == 0 {
                        "All events"
                    } else {
                        EVENTS[self.filter - 1]
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.filter, 0, "All events");
                        for (i, e) in EVENTS.iter().enumerate() {
                            ui.selectable_value(&mut self.filter, i + 1, *e);
                        }
                    });
                filter.response.on_hover_text("Filter by event");
            }
            if !self.views.items.is_empty() || self.views.invalid {
                ui.menu_button("Views", |ui| {
                    for view in &self.views.items {
                        if ui.button(&view.name).clicked() {
                            self.search[usize::from(matches)].clone_from(&view.query);
                            self.favourites = view.favourites;
                            if !matches {
                                self.filter = 0;
                            }
                            ui.close();
                        }
                    }
                    if self.views.invalid {
                        ui.label("Some view extensions could not be loaded.");
                    }
                });
            }
            Icon::Star.toggle(ui, "Favourites only", &mut self.favourites);
            if ui
                .button(if self.reverse {
                    "Oldest first"
                } else {
                    "Newest first"
                })
                .clicked()
            {
                self.reverse = !self.reverse;
            }
        });
        self.archive.show(ui);
        let query = self.search[usize::from(matches)].trim().to_lowercase();
        let terms: Vec<_> = query.split_whitespace().collect();
        let event =
            (!matches && self.filter > 0).then(|| format!(" - {}", EVENTS[self.filter - 1]));
        let mut rows = self
            .clips
            .iter()
            .filter(|c| {
                !c.export
                    && (!self.favourites || c.favourite())
                    && c.is_match() == matches
                    && event.as_ref().is_none_or(|name| c.title.contains(name))
                    && self.archive.accepts(c)
                    && c.matches_terms(&terms)
            })
            .collect::<Vec<_>>();
        if self.reverse {
            rows.reverse();
        }
        if !rows.is_empty() {
            muted(
                ui,
                format!(
                    "{} recordings · {:.1} MB",
                    rows.len(),
                    rows.iter().map(|c| c.bytes as f64).sum::<f64>() / 1e6
                ),
            );
        }
        if rows.is_empty() {
            ui.add_space((ui.available_height() * 0.27).max(0.));
            ui.vertical_centered(|ui| {
                if self.loading {
                    loading_recordings(ui);
                    return;
                }
                if self.archive != Archive::default()
                    || self.favourites
                    || !query.is_empty()
                    || (!matches && self.filter != 0)
                {
                    ui.heading(if self.favourites {
                        "No favourites found"
                    } else {
                        "No results"
                    });
                    muted(
                        ui,
                        if self.favourites {
                            "Star a recording to find it here."
                        } else {
                            "Try another search or clear your filters."
                        },
                    );
                    if ui.button("Clear filters").clicked() {
                        self.archive = Archive::default();
                        self.favourites = false;
                        self.search[usize::from(matches)].clear();
                        if !matches {
                            self.filter = 0;
                        }
                    }
                } else {
                    let (r, _) = ui.allocate_exact_size(vec2(164., 58.), Sense::hover());
                    let c = r.center();
                    for i in -16i32..=16 {
                        let h = if i == 0 {
                            27.
                        } else {
                            (2. + ((i * 37).abs() % 13) as f32) * (1. - i.abs() as f32 / 24.)
                        };
                        let x = i as f32 * 5.;
                        ui.painter().line_segment(
                            [c + vec2(x, -h), c + vec2(x, h)],
                            Stroke::new(2_f32, if i.abs() < 7 { accent(ui) } else { LINE }),
                        );
                    }
                    ui.add_space(8.);
                    if matches {
                        ui.label(RichText::new("No full matches yet").size(21.));
                        muted(ui, "Full matches appear here after recording ends.");
                    } else {
                        ui.label(RichText::new("Ready for your first clip").size(21.));
                        muted(ui, "Choose a capture source and save a test replay.");
                    }
                    ui.add_space(6.);
                    let action = if matches {
                        "Recording settings"
                    } else {
                        "Set up capture"
                    };
                    if primary(ui, action) {
                        self.page = Page::Settings;
                    }
                }
            });
            return;
        }
        let id = self.page.title();
        let mut scroll = ScrollArea::vertical().id_salt(id);
        let filtered = self.archive != Archive::default()
            || !query.is_empty()
            || self.filter != 0
            || self.favourites;
        let changed = ui.data_mut(|data| {
            let key = Id::new(("filters", id));
            let current = (
                query,
                self.filter,
                self.reverse,
                self.favourites,
                self.archive,
            );
            let old = data.get_temp::<(String, usize, bool, bool, Archive)>(key);
            let changed = old.as_ref() != Some(&current);
            if changed {
                data.insert_temp(key, current);
            }
            changed
        });
        if changed {
            if !matches {
                self.groups.set_all(filtered);
            }
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let count = rows.len();
        ui.horizontal(|ui| {
            let unit = match (matches, count) {
                (true, 1) => "match",
                (true, _) => "matches",
                (false, 1) => "clip",
                _ => "clips",
            };
            muted(ui, format!("{count} {unit}"));
            if !matches {
                let all = rows.iter().all(|c| self.groups.open(&c.group));
                if ui
                    .add(Button::new(if all { "Collapse all" } else { "Expand all" }).frame(false))
                    .clicked()
                {
                    self.groups.set_all(!all);
                }
            }
            if self.loading {
                ui.spinner();
            }
        });
        scroll.show(ui, |ui| {
            let mut day = None;
            for group in rows.chunk_by(|a, b| a.group == b.group) {
                let first = group[0];
                let d = &first.details;
                if day != Some(&d.day) {
                    day = Some(&d.day);
                    ui.add_space(8.);
                    ui.label(RichText::new(&d.day).size(16.).color(SOFT));
                }
                let expanded = self.groups.open(&first.group);
                if matches {
                    muted(
                        ui,
                        format!(
                            "{}    {}    {}    {}",
                            d.match_name,
                            d.queue,
                            d.started,
                            first.summary.map(|s| s.label()).unwrap_or_default()
                        ),
                    );
                } else {
                    if group_header(ui, &mut self.sheets, first, group.len(), expanded) {
                        self.groups.toggle(&first.group);
                        ui.ctx().request_repaint();
                    }
                    if !expanded {
                        continue;
                    }
                }
                for &clip in group {
                    let d = &clip.details;
                    if !ui.is_rect_visible(Rect::from_min_size(
                        ui.next_widget_position(),
                        vec2(ui.available_width(), 100.),
                    )) {
                        ui.allocate_space(vec2(ui.available_width(), 100.));
                        continue;
                    }
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 100.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let (r, response) =
                                ui.allocate_exact_size(vec2(144., 81.), Sense::click());
                            self.thumbs.paint(ui, &self.settings, &clip.file, r);
                            response.widget_info(|| {
                                WidgetInfo::labeled(
                                    WidgetType::Button,
                                    true,
                                    format!("Play {}", d.headline),
                                )
                            });
                            if response.has_focus() {
                                ui.painter().rect_stroke(
                                    r,
                                    3,
                                    Stroke::new(2_f32, accent(ui)),
                                    StrokeKind::Inside,
                                );
                            }
                            let mut play = false;
                            let mut share = false;
                            let mut conversion = None;
                            let mut favourite = false;
                            let mut remove = false;
                            let mut folder = false;
                            let mut menu = |ui: &mut Ui| {
                                ui.set_min_width(158.);
                                if ui
                                    .add_enabled(
                                        clip.protection.is_some() && clip.name.is_some(),
                                        Button::new(if clip.favourite() {
                                            "Remove favourite"
                                        } else {
                                            "Add favourite"
                                        }),
                                    )
                                    .clicked()
                                {
                                    favourite = true;
                                    ui.close();
                                }
                                if ui.button("Play").clicked() {
                                    play = true;
                                    ui.close();
                                }
                                editor::Editor::button(
                                    &mut self.editor,
                                    ui,
                                    clip,
                                    media::annotation::Field::Name,
                                );
                                editor::Editor::button(
                                    &mut self.editor,
                                    ui,
                                    clip,
                                    media::annotation::Field::Note,
                                );
                                if ui.button("Open folder").clicked() {
                                    folder = true;
                                    ui.close();
                                }
                                let action=if clip.file.extension().is_some_and(|e|e.eq_ignore_ascii_case("mkv")) {"Remux to MP4"}else{"Remux to MKV"};
if ui.button(action).on_hover_text("Copy every stream to a new file without re-encoding. Keeps the original.").clicked(){
conversion=Some(media::Conversion::Remux);
ui.close();
}
if ui.button("Encode AV1 copy…").on_hover_text("Save an MKV at the selected recording bitrate with all audio tracks. Requires AV1 hardware.").clicked() {
                                    conversion = Some(media::Conversion::Av1);
                                    ui.close();
                                }
                                if !matches && ui.button("Copy for Discord").clicked() {
                                    share = true;
                                    ui.close();
                                }
                                ui.separator();
                                if ui
                                    .button(
                                        RichText::new("Delete video…").color(Color32::LIGHT_RED),
                                    )
                                    .clicked()
                                {
                                    remove = true;
                                    ui.close();
                                }
                            };
                            response.context_menu(&mut menu);
                            let clicked = response
                                .on_hover_text(if matches { "Play match" } else { "Play clip" })
                                .clicked();
                            if matches && let Some(c) = d.portrait {
                                portrait(ui, &mut self.sheets, c);
                            }
                            ui.allocate_ui_with_layout(
                                vec2((ui.available_width() - 126.).max(110.), 77.),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.spacing_mut().item_spacing.y = 5.;
                                    let note = clip
                                        .note
                                        .as_ref()
                                        .map(|(_, s)| s)
                                        .filter(|s| !s.is_empty());
                                    ui.add_space(if note.is_some() { 6. } else { 17. });
                                    let title = &d.headline;
                                    ui.add(
                                        Label::new(RichText::new(title).size(17.).strong())
                                            .truncate(),
                                    )
                                    .on_hover_text(&clip.title)
                                    .context_menu(&mut menu);
                                    let info = {
                                        let size = if clip.bytes < 1_000_000 {
                                            format!("{} KB", clip.bytes.div_ceil(1000))
                                        } else {
                                            format!("{:.1} MB", clip.bytes as f64 / 1e6)
                                        };
                                        format!("{}    {size}", d.captured)
                                    };
                                    ui.add(
                                        Label::new(RichText::new(&info).size(13.).color(SOFT))
                                            .truncate(),
                                    )
                                    .on_hover_text(info);
                                    if let Some(text) = note {
                                        ui.add(
                                            Label::new(
                                                RichText::new(
                                                    text.lines().next().unwrap_or_default(),
                                                )
                                                .size(13.)
                                                .color(SOFT),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(text);
                                    }
                                },
                            );
                            let mut starred = clip.favourite();
                            let copy = ui
                                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let more = Icon::More.button(ui, "More actions");
                                    Popup::menu(&more).show(menu);
                                    favourite_button(ui, clip, &mut starred);
                                    !matches && Icon::Share.button(ui, "Copy for Discord").clicked()
                                })
                                .inner;

                            if play || clicked {
                                if self.player.is_some() {
                                    self.notice =
                                        "Close the current player to open another recording."
                                            .into();
                                } else {
                                    self.player = Some(player::Player::new(
                                        clip.file.clone(),
                                        d.headline.clone(),
                                    ));
                                }
                            }
                            if favourite || starred != clip.favourite() {
                                toggle_favourite(self.workers.as_ref(), &self.settings, clip, &mut self.notice);
                            }
                            if remove {
                                if self.player.is_some() {
                                    self.notice =
                                        "Close the player before deleting a video.".into();
                                } else {
                                    self.removal =
                                        Some(media::Removal::new(&self.settings.library, clip));
                                }
                            }
                            if folder && media::open_folder(&clip.file).is_err() {
                                self.notice = "Cannot open folder".into();
                            }
                            if let Some(mode) = conversion {
                                let job = Work::Convert(clip.file.clone(), self.settings.clone(), mode);
                                self.notice = match queue_media(self.workers.as_ref().map(|w| &w.media), job) {
                                    Ok(()) => "Preparing video copy…".into(),
                                    Err(reason) => reason.into(),
                                };
                            }
                            if copy || share {
                                let job = Work::Export(clip.file.clone(), self.settings.clone());
                                self.notice =
                                    match queue_media(self.workers.as_ref().map(|w| &w.media), job)
                                    {
                                        Ok(()) => "Preparing MP4...".into(),
                                        Err(reason) => reason.into(),
                                    };
                            }
                        },
                    );
                }
            }
        });
    }
}

fn close_to_tray(ctx: &Context, enabled: bool, tray_available: bool) {
    if enabled
        && tray_available
        && ctx.input(|i| i.viewport().close_requested())
        && !ctx.data(|d| d.get_temp::<bool>(Id::new("quit")).unwrap_or_default())
    {
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }
}

#[test]
fn closing_only_hides_when_enabled_and_quit_was_not_requested() {
    for (enabled, tray, quit, hide) in [
        (true, true, false, true),
        (false, true, false, false),
        (true, false, false, false),
        (true, true, true, false),
    ] {
        let mut input = RawInput::default();
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .events
            .push(ViewportEvent::Close);
        let output = Context::default().run(input, |ctx| {
            ctx.data_mut(|d| d.insert_temp(Id::new("quit"), quit));
            close_to_tray(ctx, enabled, tray);
        });
        let commands = &output.viewport_output[&ViewportId::ROOT].commands;
        assert_eq!(commands.contains(&ViewportCommand::CancelClose), hide);
        assert_eq!(commands.contains(&ViewportCommand::Visible(false)), hide);
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if self.startup.is_none() {
            close_to_tray(ctx, self.settings.close_to_tray, self.tray.is_some());
        }
        ctx.request_repaint_after(Duration::from_millis(300));
        self.updater.poll(self.settings.check_updates);
        self.rpc.poll();
        let mut exported = false;
        for msg in self.workers.as_ref().unwrap().rx.try_iter() {
            match msg {
                Update::Notice(n) => self.notice = n,
                Update::CoachVideo(id, key) => self.coach.service.video(id, key),
                Update::Exported => exported = true,
                Update::ScanFailed(n) => {
                    self.notice = n;
                    self.loading = false;
                }
                Update::Rank(r) => self.rank = r,
                Update::Overlay(ready) => self.overlay_ready = ready,
                Update::Session { totals, recap } => {
                    self.session = totals;
                    self.recap = recap;
                }
                Update::Points(s) => self.points = s,
                Update::Accounts(snapshot) => self.accounts.update(snapshot),
                Update::State(s, retrying) => {
                    if let Some(splash) = &mut self.startup {
                        splash.recorder_ready = true;
                    }
                    self.state = s;
                    self.retrying = retrying;
                }
                Update::Library(c) => {
                    self.dashboard.refresh(&self.clips, &c);
                    self.coach.video_index = None;
                    self.clips = c;
                    self.loading = false;
                }
            }
        }
        if exported {
            self.refresh();
        }
        if let Some(splash) = &self.startup {
            if let Some(status) = splash.status(self.loading) {
                splash.show(ctx, &self.logo, status);
                return;
            }
            self.startup = None;
        }
        if let Some(player) = &mut self.player {
            match player.poll(
                ctx,
                &self.logo,
                &self.settings,
                &self.workers.as_ref().unwrap().editor,
                &self.thumbs.queue,
            ) {
                Ok(false) => {}
                Ok(true) => self.player = None,
                Err(_) => {
                    self.player = None;
                    self.notice = "Cannot play this recording. Check the file and restore the media folder from the installer or portable ZIP.".into();
                }
            }
        }
        chrome::titlebar(ctx, &self.logo);
        if self.setup.is_some() {
            self.welcome(ctx);
            return;
        }
        SidePanel::left("nav")
            .resizable(false)
            .exact_width(200.)
            .frame(
                Frame::new()
                    .fill(SIDE)
                    .inner_margin(Margin::symmetric(14, 22)),
            )
            .show(ctx, |ui| self.sidebar(ui));
        self.health.show(
            ctx,
            self.workers.as_ref().unwrap(),
            &self.settings,
            &self.state,
        );
        self.edit_recording(ctx);
        let focus_search = matches!(self.page, Page::Dashboard | Page::Clips | Page::Matches)
            && shortcut(ctx, Key::F);
        if focus_search && self.page == Page::Dashboard {
            self.page = Page::Clips;
        }
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(30, 24)),
            )
            .show(ctx, |ui| {
                if self.previous_page != self.page {
                    self.previous_page = self.page;
                    self.transition = (!self.draft.high_contrast && setup::motion_enabled())
                        .then(|| ui.input(|i| i.time));
                }
                if let Some(start) = self.transition {
                    let t = ((ui.input(|i| i.time) - start) / 0.14).clamp(0., 1.) as f32;
                    if t < 1. {
                        ui.set_opacity(1. - 0.25 * (1. - t).powi(2));
                        ui.ctx().request_repaint();
                    } else {
                        self.transition = None;
                    }
                }
                ui.horizontal(|ui| {
                    ui.heading(RichText::new(self.page.title()).size(25.).strong());
                    let pending = self
                        .workers
                        .as_ref()
                        .unwrap()
                        .pending
                        .load(std::sync::atomic::Ordering::Relaxed);
                    if pending > 0 {
                        muted(ui, format!("MP4 exports · {pending}"));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if matches!(self.page, Page::Dashboard | Page::Clips | Page::Matches) {
                            if Icon::Refresh.button(ui, "Refresh library").clicked() {
                                self.refresh();
                            }
                        } else if self.page == Page::About {
                            muted(ui, concat!("RiftClips v", env!("CARGO_PKG_VERSION")));
                        } else {
                            let dirty = self.settings != self.draft
                                || !self.password.is_empty()
                                || self.logon_failed;
                            let save = ui.add_enabled_ui(dirty, |ui| primary(ui, "Save settings"));
                            if save.inner || (dirty && shortcut(ctx, Key::S)) {
                                self.save();
                            } else if dirty {
                                muted(ui, "Unsaved changes");
                            }
                            save.response.on_hover_text("Ctrl+S");
                        }
                    });
                });
                ui.add_space(12.);
                if !self.notice.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        if Icon::Close.button(ui, "Dismiss notification").clicked() {
                            self.notice.clear();
                        }
                        ui.label(&self.notice);
                    });
                }
                match self.page {
                    Page::Events => {
                        ScrollArea::vertical()
                            .show(ui, |ui| preferences::events(ui, &mut self.draft));
                    }
                    Page::Settings => {
                        self.settings_page(ui);
                    }
                    Page::About => about::show(ui, &mut self.about, &mut self.artwork),
                    Page::Dashboard => self.dashboard_page(ui),
                    Page::Clips | Page::Matches => self.gallery(ui, focus_search),
                }
            });
        self.confirm_removal(ctx);
        self.confirm_cleanup(ctx);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        drop(self.player.take());
        self.workers.take().unwrap().shutdown();
    }
}

#[test]
fn library_headers_show_counts_only_inside_the_viewport() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("test.mkv"), [0; 512]).unwrap();
    let clip = media::scan(dir.path()).unwrap().pop().unwrap();
    let mut sheets = HashMap::new();
    let output = Context::default().run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600., 120.))),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    for count in 1..=10 {
                        group_header(ui, &mut sheets, &clip, count, false);
                    }
                });
            });
        },
    );
    let painted = |label| {
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Text(text) if text.galley.text() == label))
    };
    assert!(painted("1 clip"));
    assert!(painted("2 clips"));
    assert!(!painted("10 clips"));
}

#[cfg(test)]
mod media_queue_tests {
    use super::*;

    #[test]
    fn handles_missing_busy_and_disconnected_media_queue() {
        let job = || {
            Work::Favourite(
                PathBuf::new(),
                PathBuf::new(),
                PathBuf::new(),
                String::new(),
            )
        };
        let (tx, rx) = mpsc::sync_channel(1);
        let missing = queue_media(None, job()).unwrap_err();
        assert!(queue_media(Some(&tx), job()).is_ok());
        let busy = queue_media(Some(&tx), job()).unwrap_err();
        assert_ne!(busy, missing);
        drop(rx);
        assert_eq!(queue_media(Some(&tx), job()), Err(missing));
    }
}
