//! Luna's window. Everything the user sees is drawn here; what it shows is
//! worked out in `luna-core` and asked of the system through `luna-platform`.

mod app;
mod draw;
mod fonts;
mod icons;
mod lineicons;
mod look;

use std::path::PathBuf;

/// Opens the window on `start` (or the user's home) and returns when it closes.
pub fn run(start: Option<PathBuf>) -> Result<(), String> {
    let viewport = egui::ViewportBuilder::default()
        .with_title("Luna")
        .with_app_id("luna-rs")
        .with_inner_size([1100.0, 700.0])
        .with_min_inner_size([480.0, 320.0]);
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native("luna-rs", options, Box::new(move |cc| Ok(Box::new(app::App::new(&cc.egui_ctx, start))))).map_err(|e| e.to_string())
}
