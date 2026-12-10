// No console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod fonts;
mod glass;
mod i18n;
mod paths;
mod reveal;
mod settings;

const APP_TITLE: &str = concat!("xbolt v", env!("CARGO_PKG_VERSION"));

fn main() -> eframe::Result {
    let (settings, load_error) = settings::Settings::load();
    let d = &settings.display;
    // Linux (glutin) may fail to find a config for transparent windows.
    let transparent = cfg!(not(target_os = "linux")) && d.transparent;
    // The main window where it was, unless that was a minimized window's.
    let window = settings
        .window
        .clone()
        .filter(settings::WindowGeometry::usable)
        .unwrap_or(settings::WindowGeometry::MAIN);
    let viewport = window
        .to_builder(egui::ViewportBuilder::default())
        .with_title(APP_TITLE)
        .with_app_id("xbolt")
        .with_min_inner_size([720.0, 440.0])
        .with_drag_and_drop(true)
        .with_transparent(transparent)
        .with_decorations(!d.custom_title_bar)
        .with_resizable(true);
    // The window and taskbar icon (assets/icon.svg rendered at 256 px).
    let viewport = match eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon-256.png")) {
        Ok(icon) => viewport.with_icon(icon),
        Err(_) => viewport,
    };
    // The settings keep the window (eframe's own copy could keep a minimized one).
    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        APP_TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, settings, load_error)))),
    )
}
