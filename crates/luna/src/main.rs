//! Luna's executable: reads the arguments and opens the window.

// No console window on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

fn main() {
    // ADM-04: the helper of the administrator's folders, started by
    // pkexec. Nothing else is read: not the settings, not the window.
    if std::env::args_os().nth(1).is_some_and(|a| a == "--admin-helper") {
        std::process::exit(luna_ui::admin_helper());
    }
    // CHO-01: the desktop's file chooser, started by D-Bus; and the window
    // of each of its requests. No main window.
    if std::env::args_os().nth(1).is_some_and(|a| a == "--chooser") {
        std::process::exit(luna_ui::chooser());
    }
    if std::env::args_os().nth(1).is_some_and(|a| a == "--chooser-dialog") {
        std::process::exit(luna_ui::chooser_dialog());
    }
    let mut start: Vec<PathBuf> = Vec::new();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("--version") | Some("-V") => {
                println!("luna-rs {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            Some("--help") | Some("-h") => {
                println!("luna-rs [CARPETA…]\n\n  --version   la versión\n  --help      esta ayuda");
                return;
            }
            // CLI-03: any other option is left out.
            Some(other) if other.starts_with('-') => {}
            _ => start.push(PathBuf::from(arg)),
        }
    }
    if let Err(e) = luna_ui::run(start) {
        eprintln!("luna-rs: {e}");
        std::process::exit(1);
    }
}
