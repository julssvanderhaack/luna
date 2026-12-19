//! Interfaz de Luna para Windows con egui.

mod app;
mod appearance;
mod batch_dlg;
mod chores;
mod columns;
mod compare_dlg;
mod context;
mod crypt_dlg;
mod dialogs;
mod dupes_dlg;
mod fileicons;
mod frame;
#[cfg(test)]
mod i18n_tests;
mod gestures;
#[cfg(test)]
mod gestures_tests;
mod git_dlg;
mod git_ui;
mod icons;
mod jump;
#[cfg(test)]
mod keys_tests;
#[cfg(test)]
mod layout_tests;
mod lineicons;
/// Pública para `examples/luna_ico.rs`, que escribe el icono del programa.
pub mod logo;
mod markdown;
mod menus;
mod own_actions;
mod pack;
mod pane;
mod pathbar;
mod picker;
mod pictures;
mod preview;
mod props;
#[cfg(test)]
mod props_tests;
#[cfg(test)]
mod preview_tests;
mod search_panel;
mod settings_dlg;
#[cfg(test)]
mod shots;
mod sidebar;
mod spots;
mod statusbar;
mod term;
mod textview;
mod topbar;
mod transfer;
mod fonts;
mod themes;
mod tiles;
mod theme;
mod views;
#[cfg(test)]
mod views_tests;
mod widgets;
#[cfg(test)]
mod window_tests;
mod winbtn;

use luna_core::Location;

/// Abre la ventana. `args`: carpetas o lugares a abrir, cada uno en una pestaña.
pub fn run(args: Vec<String>) -> eframe::Result<()> {
    let start: Vec<Location> = args
        .iter()
        .filter_map(|a| {
            let l = Location::parse(a)?;
            match l {
                Location::Dir(p) => {
                    let p = std::path::absolute(&p).unwrap_or(p);
                    if p.is_dir() {
                        Some(Location::Dir(p))
                    } else {
                        p.parent().map(|x| Location::Dir(x.to_path_buf()))
                    }
                }
                l => Some(l),
            }
        })
        .collect();
    let viewport = egui::ViewportBuilder::default()
        .with_title("Luna")
        .with_inner_size([1100.0, 700.0])
        .with_min_inner_size([480.0, 320.0])
        .with_drag_and_drop(true)
        // Sin barra de título del sistema: los botones de la ventana van en la fila de la ruta.
        .with_decorations(false)
        // El icono de Luna (luna.svg), como en la versión en C++.
        .with_icon(std::sync::Arc::new(egui::IconData { rgba: logo::rgba(256), width: 256, height: 256 }));
    // Antes de crear la ventana: agrupa la barra de tareas y la lista de accesos (WIN32-30).
    luna_platform::set_app_user_model_id();
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Luna", options, Box::new(move |cc| Ok(Box::new(app::LunaApp::new(cc, start)))))
}
