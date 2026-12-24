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
mod disks;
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
mod typed;
mod views;
#[cfg(test)]
mod views_tests;
mod widgets;
#[cfg(test)]
mod window_tests;
mod winbtn;

use luna_core::Location;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// El argumento que hace de Luna el auxiliar de administrador.
pub use admin::HELPER as ADMIN_HELPER;

/// El auxiliar de administrador (L20): hace una cosa que le piden y se va, sin ventana.
pub fn admin_helper(args: &[String]) -> i32 {
    admin::helper(args)
}

/// Lo que se abre en una pestaña: el lugar y lo que se selecciona en él.
pub(crate) type Start = (Location, Vec<PathBuf>);

/// Las opciones de la línea de órdenes.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// En una ventana aparte, aunque ya haya una.
    pub new_window: bool,
    /// Enseñar cada cosa en su carpeta, también las carpetas («Mostrar en la carpeta»).
    pub select: bool,
}

/// Abre la ventana o, si ya hay una y se pide algo concreto, se lo da a ella; sin `args`, siempre
/// una ventana nueva. `args`: carpetas, archivos o lugares a
/// abrir, cada uno en una pestaña (CLI-01…04): un archivo abre su carpeta con él seleccionado.
pub fn run(args: Vec<String>, options: Options) -> eframe::Result<()> {
    luna_platform::default_manager::free_win_e();
    let start = if options.select { shown_places(&args) } else { args.iter().filter_map(|a| start_place(a)).collect() };
    let kf = luna_platform::known_folders();
    // El turno se suelta con la ventana ya lista: varias carpetas abiertas a la vez van a la misma.
    let turn = (!options.new_window && luna_core::Settings::load(&kf.config).0.single_window).then(luna_platform::instance::opening);
    if turn.is_some() && !args.is_empty() && luna_platform::instance::hand_over(&to_words(&start)) {
        return Ok(());
    }
    // La carpeta desde la que se abre Luna no se queda en uso: Windows no dejaría borrarla ni
    // expulsar su unidad mientras la ventana siguiera abierta.
    let _ = std::env::set_current_dir(&kf.home);
    luna_platform::instance::mark_running();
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
    eframe::run_native("Luna", options, Box::new(move |cc| {
        let app = app::LunaApp::new(cc, start);
        drop(turn);
        Ok(Box::new(app))
    }))
}

/// Lo que hay que abrir, para dárselo a otra ventana: de cada lugar, qué es, cuál es, cuántos
/// seleccionar y cuáles.
fn to_words(start: &[Start]) -> Vec<OsString> {
    let mut out = Vec::new();
    for (loc, select) in start {
        match loc {
            Location::Dir(p) => out.extend(["dir".into(), p.clone().into_os_string()]),
            other => out.extend(["uri".into(), other.uri().into()]),
        }
        out.push(select.len().to_string().into());
        out.extend(select.iter().map(|p| p.clone().into_os_string()));
    }
    out
}

/// Al revés. Lo que no se entienda se deja fuera.
pub(crate) fn from_words(words: Vec<OsString>) -> Vec<Start> {
    let mut words = words.into_iter();
    let mut out = Vec::new();
    while let (Some(kind), Some(place), Some(n)) = (words.next(), words.next(), words.next()) {
        let n = n.to_str().and_then(|n| n.parse().ok()).unwrap_or(0);
        let select: Vec<PathBuf> = words.by_ref().take(n).map(PathBuf::from).collect();
        let loc = if kind == "dir" { Some(Location::Dir(place.into())) } else { place.to_str().and_then(Location::parse) };
        out.extend(loc.map(|loc| (loc, select)));
    }
    out
}

/// CLI-01: lo que abre un argumento: su lugar y, si es un archivo, el archivo a seleccionar
/// en su carpeta. `file://` es una ruta; una relativa, desde la carpeta actual; lo que no
/// está se deja fuera. El archivo no se resuelve: un acceso directo se selecciona como tal.
fn start_place(arg: &str) -> Option<Start> {
    if arg.starts_with('-') {
        return None;
    }
    let arg = &*whole(arg);
    if let Some(loc) = Location::parse(arg) {
        if !matches!(loc, Location::Dir(_)) {
            return Some((loc, Vec::new()));
        }
    }
    let path = file_url_to_path(arg).unwrap_or_else(|| PathBuf::from(arg));
    if std::fs::metadata(&path).ok()?.is_dir() {
        return Some((Location::Dir(luna_platform::full_path(&path).ok()?), Vec::new()));
    }
    let (dir, file) = in_its_folder(&path)?;
    Some((Location::Dir(dir), vec![file]))
}

/// La carpeta en la que está algo y dónde está dentro de ella.
fn in_its_folder(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let name = path.file_name()?;
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let dir = luna_platform::full_path(parent).ok()?;
    let file = dir.join(name);
    Some((dir, file))
}

/// `--select`: cada cosa, seleccionada en su carpeta; las de la misma, juntas en una pestaña.
fn shown_places(args: &[String]) -> Vec<Start> {
    let mut out: Vec<Start> = Vec::new();
    for arg in args {
        let whole = whole(arg);
        let path = file_url_to_path(&whole).unwrap_or_else(|| PathBuf::from(&*whole));
        let found = std::fs::symlink_metadata(&path).ok().and_then(|_| in_its_folder(&path));
        // Una unidad no está en ninguna carpeta: se abre, igual que un lugar de Luna.
        let Some((dir, file)) = found else {
            out.extend(start_place(arg));
            continue;
        };
        let loc = Location::Dir(dir);
        match out.iter_mut().find(|(l, _)| *l == loc) {
            Some((_, select)) => select.push(file),
            None => out.push((loc, vec![file])),
        }
    }
    out
}

/// Una unidad entre comillas, `"C:\"`, llega como `C:"`: para Windows, esa barra escapa la
/// comilla. Como ninguna ruta puede llevar una, se sabe lo que era. Si detrás había un espacio
/// (PowerShell lo pone), viene también.
fn whole(arg: &str) -> std::borrow::Cow<'_, str> {
    match arg.trim_end().strip_suffix('"') {
        Some(rest) if cfg!(windows) => format!("{rest}\\").into(),
        _ => arg.into(),
    }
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

        let canon = luna_platform::full_path(&sub).unwrap();
        assert_eq!(start_place(&file.to_string_lossy()), Some((Location::Dir(canon.clone()), vec![canon.join("f.txt")])));
        assert_eq!(start_place(&sub.to_string_lossy()), Some((Location::Dir(canon.clone()), vec![])));
        assert!(start_place(&dir.join("nope").to_string_lossy()).is_none());
        assert!(start_place("--version").is_none());
        assert_eq!(start_place("trash:///"), Some((Location::Trash, vec![])));
        // «Mostrar en la carpeta»: también una carpeta se enseña en la suya, y las de la misma, juntas.
        let up = luna_platform::full_path(&dir).unwrap();
        std::fs::write(sub.join("g.txt"), b"x").unwrap();
        let args = [file.clone(), sub.clone(), sub.join("g.txt"), dir.join("nope")].map(|p| p.to_string_lossy().into_owned());
        assert_eq!(shown_places(&args), [
            (Location::Dir(canon.clone()), vec![canon.join("f.txt"), canon.join("g.txt")]),
            (Location::Dir(up.clone()), vec![up.join("sub")]),
        ]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lo_que_va_a_otra_ventana_llega_igual() {
        let start: Vec<Start> = vec![
            (Location::Dir("/con espacios/ñ".into()), vec!["/con espacios/ñ/a".into(), "/con espacios/ñ/b".into()]),
            (Location::Trash, vec![]),
            (Location::Dir("trash:///".into()), vec![]),
        ];
        assert_eq!(from_words(to_words(&start)), start);
        assert!(from_words(to_words(&[])).is_empty());
        assert!(from_words(vec!["dir".into()]).is_empty());
    }

    /// Lo que da el Explorador llega con una ruta que entiende el Shell.
    #[test]
    #[cfg(windows)]
    fn rutas_para_el_shell() {
        let drive = std::env::var("SystemDrive").unwrap();
        let root = Some((Location::Dir(format!("{drive}\\").into()), vec![]));
        for arg in [format!("{drive}\""), format!("{drive}\" "), format!("{drive}\\"), format!("{}\\", drive.to_lowercase()), format!(r"\\?\{drive}\")] {
            assert_eq!(start_place(&arg), root, "{arg}");
        }
        let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let (loc, select) = start_place(&format!(r"\\?\{}\notepad.exe", windows.display())).unwrap();
        assert!(luna_core::places::same_path(loc.dir().unwrap(), &windows), "{loc:?}");
        assert!(luna_core::places::same_path(&select[0], &windows.join("notepad.exe")), "{select:?}");
    }
}
