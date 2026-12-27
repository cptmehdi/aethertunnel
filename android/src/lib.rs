mod app;
mod bridge;
mod firefox;
mod foxart;
mod settings;
mod theme;

use eframe::egui;
use winit::platform::android::EventLoopBuilderExtAndroid;
use winit::platform::android::activity::AndroidApp;

pub const APP_NAME: &str = "Aether VPN";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DESIGN_W: f32 = 390.0;
pub const DESIGN_H: f32 = 568.0;

fn run_app(app: &AndroidApp, data_dir: &std::path::Path) -> eframe::Result {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(APP_NAME),
        vsync: true,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let event_app = app.clone();
    options.event_loop_builder = Some(Box::new(move |builder| {
        builder.with_android_app(event_app);
    }));
    let data_dir = data_dir.to_path_buf();
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, data_dir)))),
    )
}

#[no_mangle]
pub fn android_main(app: AndroidApp) {
    bridge::init(app.vm_as_ptr(), app.activity_as_ptr());
    let data_dir = app
        .internal_data_path()
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    // A new Activity can start while the previous event loop is still
    // finishing its shutdown (e.g. during a fast re-create). Wait briefly for
    // it to release the process-wide event loop instead of finishing the
    // Activity immediately.
    let mut result = Ok(());
    for attempt in 0..60 {
        result = run_app(&app, &data_dir);
        match &result {
            Err(eframe::Error::WinitEventLoop(
                winit::error::EventLoopError::RecreationAttempt,
            )) if attempt < 59 => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            _ => break,
        }
    }
    if let Err(err) = result {
        bridge::log(&format!("android_main: {err}"));
    }
    // The Activity is gone: drop the JNI refs tied to it. The process can stay
    // alive (VPN service), and a new Activity starts `android_main` again.
    bridge::release();
}
