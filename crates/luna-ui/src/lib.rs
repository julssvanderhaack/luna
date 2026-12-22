//! Interfaz de Luna para Windows con egui.

mod admin;
mod app;
mod appearance;
mod batch_dlg;
#[cfg(test)]
mod busqueda_tests;
#[cfg(test)]
mod fondo_tests;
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
mod header;
mod icons;
mod jump;
#[cfg(test)]
mod keys_tests;
#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod lugares_tests;
mod lineicons;
/// Pública para `examples/luna_ico.rs`, que escribe el icono del programa.
pub mod logo;
mod markdown;
mod menus;
mod network;
mod operation_history;
mod own_actions;
mod palette;
mod pack;
mod pane;
mod pathbar;
#[cfg(test)]
mod pestanas_tests;
#[cfg(test)]
mod productividad_tests;
mod picker;
mod pictures;
mod preview;
mod preview_syntax;
mod props;
#[cfg(test)]
mod props_tests;
#[cfg(test)]
mod preview_tests;
#[cfg(test)]
mod remote_tests;
mod search_panel;
mod servers;
mod sessions;
mod settings_dlg;
#[cfg(test)]
mod shots;
mod sidebar;
mod spaces;
mod spots;
mod statusbar;
mod term;
mod textview;
mod topbar;
mod transfer;
mod transfers;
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
use std::path::{Path, PathBuf};

/// El argumento que hace de Luna el auxiliar de administrador.
pub use admin::HELPER as ADMIN_HELPER;

/// El auxiliar de administrador (L20): hace una cosa que le piden y se va, sin ventana.
pub fn admin_helper(args: &[String]) -> i32 {
    admin::helper(args)
}

/// Abre la ventana. `args`: carpetas, archivos o lugares a abrir, cada uno en una pestaña
/// (CLI-01…04): un archivo abre su carpeta con él seleccionado.
pub fn run(args: Vec<String>) -> eframe::Result<()> {
    let start: Vec<(Location, Option<PathBuf>)> = args.iter().filter_map(|a| start_place(a)).collect();
    let viewport = egui::ViewportBuilder::default()
        .with_title("Luna")
        .with_inner_size([1100.0, 700.0])
        .with_min_inner_size([480.0, 320.0])
        .with_drag_and_drop(true)
        // Sin barra de título del sistema: los botones de la ventana van en la fila de la ruta.
        .with_decorations(false)
        .with_app_id("luna")
        // El mismo icono que enseña el botón del menú.
        .with_icon(std::sync::Arc::new(egui::IconData { rgba: logo::rgba(256), width: 256, height: 256 }));
    // Antes de crear la ventana: agrupa la barra de tareas y la lista de accesos (WIN32-30).
    luna_platform::set_app_user_model_id();
    // Ctrl+C, Ctrl+X, Ctrl+V y Mayús+Supr llegan como teclas; para el texto, `clipboard_keys`.
    let options = eframe::NativeOptions { viewport, clipboard_shortcuts: false, ..Default::default() };
    eframe::run_native("Luna", options, Box::new(move |cc| Ok(Box::new(app::LunaApp::new(cc, start)))))
}

/// CLI-01: lo que abre un argumento: su lugar y, si es un archivo, el archivo a seleccionar
/// en su carpeta. `file://` es una ruta; una relativa, desde la carpeta actual; lo que no
/// está se deja fuera. El archivo no se resuelve: un acceso directo se selecciona como tal.
fn start_place(arg: &str) -> Option<(Location, Option<PathBuf>)> {
    if arg.starts_with('-') {
        return None;
    }
    if let Some(loc) = Location::parse(arg) {
        if !matches!(loc, Location::Dir(_)) {
            return Some((loc, None));
        }
    }
    let path = file_url_to_path(arg).unwrap_or_else(|| PathBuf::from(arg));
    if std::fs::metadata(&path).ok()?.is_dir() {
        let dir = std::fs::canonicalize(&path).ok()?;
        return Some((Location::Dir(dir), None));
    }
    let name = path.file_name()?.to_owned();
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let dir = std::fs::canonicalize(parent).ok()?;
    Some((Location::Dir(dir.clone()), Some(dir.join(name))))
}

/// `file:///C:/Mis%20fotos` → `C:/Mis fotos`. Lo que no es `file://`, `None`.
fn file_url_to_path(s: &str) -> Option<PathBuf> {
    let rest = s.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    #[cfg(windows)]
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    #[cfg(unix)]
    if !rest.starts_with('/') { return None; }
    let bytes = rest.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    #[cfg(unix)]
    { use std::os::unix::ffi::OsStringExt; Some(PathBuf::from(std::ffi::OsString::from_vec(out))) }
    #[cfg(not(unix))]
    { Some(PathBuf::from(String::from_utf8_lossy(&out).into_owned())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_url_becomes_a_path() {
        let p = file_url_to_path("file:///C:/Mis%20fotos/a%C3%B1o.txt").unwrap();
        #[cfg(windows)]
        assert_eq!(p.to_string_lossy().replace('\\', "/"), "C:/Mis fotos/año.txt");
        #[cfg(unix)]
        assert_eq!(p, PathBuf::from("/C:/Mis fotos/año.txt"));
        assert!(file_url_to_path("file://localhost/D:/x").is_some());
        assert!(file_url_to_path(r"C:\fotos").is_none());
    }

    #[test]
    fn cli_01_a_file_opens_its_folder_selected() {
        let dir = std::env::temp_dir().join(format!("luna-cli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let file = sub.join("f.txt");
        std::fs::write(&file, b"x").unwrap();

        let canon = std::fs::canonicalize(&sub).unwrap();
        assert_eq!(start_place(&file.to_string_lossy()), Some((Location::Dir(canon.clone()), Some(canon.join("f.txt")))));
        assert_eq!(start_place(&sub.to_string_lossy()), Some((Location::Dir(canon), None)));
        assert!(start_place(&dir.join("nope").to_string_lossy()).is_none());
        assert!(start_place("--version").is_none());
        assert_eq!(start_place("trash:///"), Some((Location::Trash, None)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
