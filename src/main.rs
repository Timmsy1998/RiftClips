#![cfg_attr(all(not(test), not(debug_assertions)), windows_subsystem = "windows")]
mod audio;
mod banners;
mod catalog;
mod coach;
mod config;
mod development;
mod encoder;
mod events;
mod league;
mod media;
mod obs;
mod overlay;
mod rank;
mod replay;
mod rpc;
mod tft;
mod ui;
mod updater;
mod worker;

const TITLE: &str = if cfg!(debug_assertions) {
    "RiftClips Dev"
} else {
    "RiftClips"
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = config::data();
    std::fs::create_dir_all(&dir)?;
    let lock = std::fs::File::create(dir.join("app.lock"))?;
    if lock.try_lock().is_err() {
        if cfg!(debug_assertions) {
            return Err("RiftClips Dev is already running. Quit it from the tray first.".into());
        }
        return Ok(());
    }
    let settings = config::Settings::load()?;
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/mark.png"))?;
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_icon(icon.clone())
            .with_inner_size([1050., 700.])
            .with_min_inner_size([860., 560.]),
        ..Default::default()
    };
    eframe::run_native(
        "RiftClips",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(&cc.egui_ctx, icon, settings)))),
    )?;
    Ok(())
}
