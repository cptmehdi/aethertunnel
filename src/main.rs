#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod core;
mod firefox;
mod foxart;
mod settings;
mod sys;
mod theme;
mod tray;

use eframe::egui;

pub const APP_NAME: &str = "Aether VPN";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DESIGN_W: f32 = 390.0;
pub const DESIGN_H: f32 = 568.0;

fn app_icon() -> egui::IconData {
    let bytes = include_bytes!("../assets/icon.png");
    let image = image::load_from_memory(bytes)
        .expect("embedded app icon")
        .to_rgba8();
    let (width, height) = image.dimensions();
    egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    }
}

fn main() -> eframe::Result<()> {
    sys::init_process();
    if sys::elevate_and_restart() {
        return Ok(());
    }

    let paths = settings::Paths::discover();
    let startup_error = paths.prepare().err();
    sys::restore_system_proxy(&paths.data_dir);

    let fit = sys::fit_window(DESIGN_W, DESIGN_H);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_inner_size(fit.size)
        .with_min_inner_size(fit.size)
        .with_max_inner_size(fit.size)
        .with_resizable(false)
        .with_decorations(false)
        .with_transparent(false)
        .with_icon(app_icon());
    if let Some(position) = fit.position {
        viewport = viewport.with_position(position);
    }

    let options = eframe::NativeOptions {
        viewport,
        vsync: true,
        multisampling: 4,
        ..Default::default()
    };

    let zoom = fit.zoom;
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, paths, zoom, startup_error)))),
    )
}
