//! Luna para Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = luna_ui::run(args) {
        luna_platform::message_box("Luna", &format!("No se pudo abrir la ventana: {e}"));
        std::process::exit(1);
    }
}
