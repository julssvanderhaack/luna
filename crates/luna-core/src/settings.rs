//! Ajustes de Luna con sus valores por defecto y límites (SET-01…09; parte G).
//!
//! En Windows viven en `%APPDATA%\Luna\luna.conf`, con las mismas claves que en Linux.

use crate::ini::Ini;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    // Vista
    pub view_mode: i64,
    pub icon_zoom: i64,
    pub list_zoom: i64,
    pub show_hidden: bool,
    /// Windows (WIN32-07): mostrar también los que son ocultos y de sistema.
    pub show_system: bool,
    pub folders_first: bool,
    pub sort_column: i64,
    pub sort_descending: bool,
    pub date_format: i64,
    pub size_iec: bool,
    pub show_item_counts: bool,
    /// Medir lo que ocupan las carpetas en las vistas de lista.
    pub folder_space: bool,
    pub group_by: i64,
    pub pathbar_text: bool,
    // Apariencia
    pub icon_style: i64,
    pub accent: String,
    pub corner_radius: i64,
    pub module_gap: i64,
    pub view_font_pt: f64,
    pub language: String,
    /// Tema de colores (los de Cid): vacío = el de Windows (claro u oscuro, acento y
    /// contraste alto del sistema, WIN32-40).
    pub theme: String,
    /// Tipografía de la interfaz: vacío = Segoe UI; «Ubuntu» = la que trae Luna; u otra instalada.
    pub ui_font: String,
    /// Tipografía monoespaciada (terminal, vista previa): vacío = Cascadia Mono o Consolas;
    /// «JetBrains Mono» = la que trae Luna; u otra instalada.
    pub mono_font: String,
    /// Tamaño de letra de la interfaz y de la monoespaciada, en puntos de egui (como Cid).
    pub ui_font_size: f64,
    pub mono_font_size: f64,
    /// 0 sistema, 1 oscuro, 2 claro (Windows: por defecto sigue al sistema).
    pub theme_mode: i64,
    /// Los botones de minimizar, maximizar y cerrar: la clave de un estilo de Cid («windows»…).
    pub window_buttons: String,
    pub window_button_position: WindowButtonPosition,
    /// Los iconos de los archivos: 0, los de Cid (dibujados con los colores del tema); 1, los
    /// de Windows.
    pub file_icons: i64,
    // Barra lateral
    pub sidebar_right: bool,
    pub sidebar_visible: bool,
    pub sidebar_auto_hide: bool,
    pub sidebar_places: bool,
    pub sidebar_bookmarks: bool,
    pub sidebar_devices: bool,
    pub sidebar_icon_size: i64,
    pub sidebar_font_pt: f64,
    pub sidebar_spacing: i64,
    // Comportamiento
    pub single_click: bool,
    pub confirm_trash: bool,
    pub confirm_delete: bool,
    pub middle_click_new_tab: bool,
    /// Lo que se abre desde fuera va a una pestaña de la ventana que ya hay.
    pub single_window: bool,
    pub smooth_scroll: bool,
    pub wheel_speed: i64,
    pub touch_speed: i64,
    pub restore_session: bool,
    pub executable_text: i64,
    pub trash_days: i64,
    pub preview_audio: bool,
    /// Dónde se ve lo que se transfiere: arriba (el icono) o abajo (el aviso).
    pub transfer_indicator: TransferIndicator,
    // Miniaturas
    pub thumbs_enabled: bool,
    pub thumbs_max_mb: i64,
    pub thumbs_videos: bool,
    pub thumbs_pdf: bool,
    pub thumbs_books: bool,
    // Barra superior
    pub toolbar_style: i64,
    pub toolbar_icon_size: i64,
    pub toolbar_luna_label: LunaLabel,
    pub toolbar_layout: Vec<String>,
    // Terminal
    pub terminal_command: String,
    /// Intérprete del terminal integrado (WIN32-28): vacío = PowerShell 7 si está, si no
    /// Windows PowerShell; o `powershell.exe`, `cmd.exe`, `wsl.exe` u otra orden.
    pub terminal_shell: String,
    pub terminal_height: i64,
    pub terminal_click_inserts: bool,
    /// El panel va a la carpeta a la que se va en el terminal.
    pub terminal_leads: bool,
    // Sesión
    pub session_tabs: Vec<String>,
    pub session_split: bool,
    // Listas que escriben otras partes (SET-05)
    pub starred: Vec<String>,
    pub tags: Vec<String>,
    pub recent: Vec<String>,
    pub transfer_recent: Vec<String>,
}

/// Tamaños de letra por defecto de la interfaz y de la monoespaciada (puntos de egui).
pub const DEFAULT_UI_FONT: f64 = 14.0;
pub const DEFAULT_MONO_FONT: f64 = 13.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowButtonPosition {
    Theme,
    Left,
    Right,
    Hidden,
}

impl WindowButtonPosition {
    fn from_key(key: &str) -> Self {
        match key {
            "left" => Self::Left,
            "right" => Self::Right,
            "hidden" => Self::Hidden,
            _ => Self::Theme,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Left => "left",
            Self::Right => "right",
            Self::Hidden => "hidden",
        }
    }
}

/// Dónde se enseña lo que se está transfiriendo: el icono de la barra superior, el aviso de la
/// barra inferior, o el icono arriba con un resumen (ficheros y velocidad) abajo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferIndicator {
    Top,
    Bottom,
    Both,
}

impl TransferIndicator {
    fn from_key(key: &str) -> Self {
        match key {
            "bottom" => Self::Bottom,
            "both" => Self::Both,
            _ => Self::Top,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Both => "both",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LunaLabel {
    Automatic,
    Icon,
    Text,
    Both,
}

impl LunaLabel {
    fn from_key(key: &str) -> Self {
        match key {
            "icon" => Self::Icon,
            "text" => Self::Text,
            "both" => Self::Both,
            _ => Self::Automatic,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Icon => "icon",
            Self::Text => "text",
            Self::Both => "both",
        }
    }
}

pub const DEFAULT_LAYOUT: [&str; 9] = ["menu", "|", "back", "forward", "up", "|", "path", "|", "search"];
const OLD_DEFAULT_LAYOUT: [&str; 8] = ["back", "forward", "up", "|", "path", "|", "search", "menu"];

/// Con qué iconos se enseñan los archivos: los de `look/iconStyle` y, en su lugar de los del
/// tema del escritorio de Linux, los de `look/fileIcons`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileIcons {
    Cid,
    Windows,
    /// Dibujos de líneas; en la vista de iconos, en tarjetas.
    Lines,
}

impl Settings {
    pub fn icons(&self) -> FileIcons {
        match (self.icon_style, self.file_icons) {
            (2, _) => FileIcons::Lines,
            (_, 1) => FileIcons::Windows,
            _ => FileIcons::Cid,
        }
    }

    pub fn set_icons(&mut self, icons: FileIcons) {
        self.icon_style = if icons == FileIcons::Lines { 2 } else { 0 };
        if icons != FileIcons::Lines {
            self.file_icons = i64::from(icons == FileIcons::Windows);
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings::from_ini(&Ini::default())
    }
}

/// Normaliza la disposición de la cabecera (SET-06).
pub fn normalize_layout(items: &[String]) -> Vec<String> {
    const VALID: [&str; 6] = ["back", "forward", "up", "path", "search", "menu"];
    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for raw in items {
        let it = raw.trim();
        if it == "|" {
            if !out.is_empty() && out.last().map(|s| s.as_str()) != Some("|") {
                out.push("|".into());
            }
            continue;
        }
        let (hidden, name) = match it.strip_prefix('-') {
            Some(n) => (true, n),
            None => (false, it),
        };
        let Some(v) = VALID.iter().find(|v| **v == name) else { continue };
        if seen.contains(v) {
            continue;
        }
        seen.push(v);
        let hidden = hidden && *v != "path" && *v != "menu";
        out.push(if hidden { format!("-{v}") } else { v.to_string() });
    }
    for v in VALID {
        if !seen.contains(&v) {
            out.push(if v == "path" || v == "menu" { v.to_string() } else { format!("-{v}") });
        }
    }
    while out.last().map(|s| s.as_str()) == Some("|") {
        out.pop();
    }
    out
}

/// Candado entre las ventanas de Luna: mientras se tiene, ninguna otra lee y escribe a la vez
/// `luna.conf` o `bookmarks` de esa carpeta (como `remote::remember`, L01). Al soltarlo, se
/// desbloquea.
pub struct ConfigLock(File);

impl ConfigLock {
    pub fn take(config_dir: &Path) -> io::Result<ConfigLock> {
        std::fs::create_dir_all(config_dir)?;
        let file = OpenOptions::new().create(true).truncate(false).write(true).open(config_dir.join("luna.lock"))?;
        file.lock()?;
        Ok(ConfigLock(file))
    }
}

impl Drop for ConfigLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Settings {
    pub fn path(config_dir: &Path) -> PathBuf {
        config_dir.join("luna.conf")
    }

    /// Cambia las listas compartidas (destacados, etiquetas, recientes y destinos de «Mover a»)
    /// sobre lo que hay en el fichero en este momento, que otra ventana pudo cambiar, y lo
    /// escribe, todo bajo el candado (L01). Lo demás del fichero no se toca. Devuelve el ajuste
    /// tal como ha quedado.
    pub fn change_on_disk(config_dir: &Path, change: impl FnOnce(&mut Settings)) -> io::Result<Settings> {
        let _lock = ConfigLock::take(config_dir).ok();
        let path = Settings::path(config_dir);
        let mut ini = Ini::read(&path)?;
        let mut s = Settings::from_ini(&ini);
        change(&mut s);
        s.write_shared(&mut ini);
        ini.save(&path)?;
        Ok(s)
    }

    /// Toma las listas compartidas de otra copia, la que hay en el fichero.
    pub fn take_shared_from(&mut self, other: &Settings) {
        self.starred = other.starred.clone();
        self.tags = other.tags.clone();
        self.recent = other.recent.clone();
        self.transfer_recent = other.transfer_recent.clone();
    }

    /// Las listas que escriben varias ventanas (SET-05).
    fn write_shared(&self, i: &mut Ini) {
        i.set_list("starred/paths", &self.starred);
        i.set_list("tags/paths", &self.tags);
        i.set_list("recent/files", &self.recent);
        i.set_list("transfer/recent", &self.transfer_recent);
    }

    pub fn load(config_dir: &Path) -> (Settings, Ini) {
        let ini = Ini::load(&Settings::path(config_dir));
        (Settings::from_ini(&ini), ini)
    }

    pub fn from_ini(i: &Ini) -> Settings {
        let s = |k: &str, d: &str| i.get_str(k).unwrap_or_else(|| d.to_string());
        // SET-08 y SET-09: migraciones de la cabecera.
        let mut layout = i.get_list("toolbar/layout");
        if layout.is_empty() || (layout.len() == 1 && layout[0].is_empty()) {
            layout = if i.raw("toolbar/forward").is_some() {
                let h = |k: &str, n: &str| if i.get_bool(k, true) { n.to_string() } else { format!("-{n}") };
                vec!["menu".into(), "|".into(), "back".into(), h("toolbar/forward", "forward"), h("toolbar/up", "up"), "|".into(), "path".into(), "|".into(), h("toolbar/search", "search")]
            } else {
                DEFAULT_LAYOUT.iter().map(|s| s.to_string()).collect()
            };
        }
        let mut layout = normalize_layout(&layout);
        if !i.get_bool("toolbar/logoFirst", false) && layout.iter().map(|s| s.as_str()).eq(OLD_DEFAULT_LAYOUT.iter().copied()) {
            layout = DEFAULT_LAYOUT.iter().map(|s| s.to_string()).collect();
        }
        let pt = |k: &str| {
            let v = i.get_f64(k, 0.0).clamp(0.0, 24.0);
            if v < 6.0 { 0.0 } else { v }
        };
        let size = |v: f64, def: f64, lo: f64, hi: f64| if v.is_finite() { v.clamp(lo, hi).round() } else { def };
        let list = |k: &str| {
            let v = i.get_list(k);
            if v.len() == 1 && v[0].is_empty() { Vec::new() } else { v }
        };
        Settings {
            view_mode: i.get_int("view/mode", 0, 0, 5),
            icon_zoom: i.get_int("view/iconZoom", 2, 0, 5),
            list_zoom: i.get_int("view/listZoom", 1, 0, 3),
            show_hidden: i.get_bool("view/showHidden", false),
            show_system: i.get_bool("view/showSystem", false),
            folders_first: i.get_bool("view/foldersFirst", true),
            sort_column: i.get_int("view/sortColumn", 0, 0, 5),
            sort_descending: i.get_bool("view/sortDescending", false),
            date_format: i.get_int("view/dateFormat", 0, 0, 2),
            size_iec: i.get_bool("view/sizeIEC", false),
            show_item_counts: i.get_bool("view/showItemCounts", true),
            folder_space: i.get_bool("view/folderSpace", false),
            group_by: i.get_int("view/groupBy", 0, 0, 2),
            pathbar_text: i.get_bool("view/pathbarText", false),
            icon_style: i.get_int("look/iconStyle", 0, 0, 2),
            accent: s("look/accent", ""),
            corner_radius: i.get_int("look/cornerRadius", 6, 0, 16),
            module_gap: i.get_int("look/moduleGap", 0, 0, 1),
            view_font_pt: pt("look/viewFontPt"),
            language: s("look/language", ""),
            theme_mode: i.get_int("look/themeMode", 0, 0, 2),
            window_buttons: s("look/windowButtons", "windows"),
            window_button_position: WindowButtonPosition::from_key(&s("look/windowButtonPosition", "")),
            file_icons: i.get_int("look/fileIcons", 0, 0, 1),
            theme: s("look/theme", ""),
            ui_font: s("look/uiFontFamily", ""),
            mono_font: s("look/monoFontFamily", ""),
            ui_font_size: size(i.get_f64("look/uiFontSize", DEFAULT_UI_FONT), DEFAULT_UI_FONT, 10.0, 24.0),
            mono_font_size: size(i.get_f64("look/monoFontSize", DEFAULT_MONO_FONT), DEFAULT_MONO_FONT, 8.0, 40.0),
            // WIN32-45: a la izquierda por defecto en Windows.
            sidebar_right: i.get_bool("sidebar/right", false),
            sidebar_visible: i.get_bool("sidebar/visible", true),
            sidebar_auto_hide: i.get_bool("sidebar/autoHide", false),
            sidebar_places: i.get_bool("sidebar/places", true),
            sidebar_bookmarks: i.get_bool("sidebar/bookmarks", true),
            sidebar_devices: i.get_bool("sidebar/devices", true),
            sidebar_icon_size: i.get_int("sidebar/iconSize", 16, 12, 32),
            sidebar_font_pt: pt("sidebar/fontPt"),
            sidebar_spacing: i.get_int("sidebar/spacing", 1, 0, 2),
            single_click: i.get_bool("behavior/singleClick", false),
            confirm_trash: i.get_bool("behavior/confirmTrash", false),
            confirm_delete: i.get_bool("behavior/confirmDelete", true),
            middle_click_new_tab: i.get_bool("behavior/middleClickNewTab", true),
            single_window: i.get_bool("behavior/singleWindow", true),
            smooth_scroll: i.get_bool("behavior/smoothScroll", true),
            wheel_speed: i.get_int("behavior/wheelSpeed", 100, 25, 500),
            touch_speed: i.get_int("behavior/touchSpeed", 250, 25, 500),
            restore_session: i.get_bool("behavior/restoreSession", true),
            executable_text: i.get_int("behavior/executableText", 0, 0, 2),
            trash_days: i.get_int("behavior/trashDays", 0, 0, 3650),
            preview_audio: i.get_bool("behavior/previewAudio", true),
            transfer_indicator: TransferIndicator::from_key(&s("transfer/indicator", "top")),
            thumbs_enabled: i.get_bool("thumbs/enabled", true),
            thumbs_max_mb: i.get_int("thumbs/maxMB", 50, 1, 2000),
            thumbs_videos: i.get_bool("thumbs/videos", true),
            thumbs_pdf: i.get_bool("thumbs/pdf", true),
            thumbs_books: i.get_bool("thumbs/books", true),
            toolbar_style: i.get_int("toolbar/style", 0, 0, 2),
            toolbar_icon_size: i.get_int("toolbar/iconSize", 1, 0, 2),
            toolbar_luna_label: LunaLabel::from_key(&s("toolbar/lunaLabel", "")),
            toolbar_layout: layout,
            terminal_command: s("terminal/command", if cfg!(windows) { "wt.exe" } else { "" }),
            terminal_shell: s("terminal/shell", ""),
            terminal_height: i.get_int("terminal/height", 200, 80, 4000),
            terminal_click_inserts: i.get_bool("terminal/clickInserts", true),
            terminal_leads: i.get_bool("terminal/panelFollows", true),
            session_tabs: list("session/tabs"),
            session_split: i.get_bool("session/split", false),
            starred: list("starred/paths"),
            tags: list("tags/paths"),
            recent: list("recent/files"),
            transfer_recent: list("transfer/recent"),
        }
    }

    /// Escribe todas las claves gestionadas sobre `ini`, sin tocar las desconocidas (SET-03).
    pub fn write_to(&self, i: &mut Ini) {
        i.set_int("view/mode", self.view_mode);
        i.set_int("view/iconZoom", self.icon_zoom);
        i.set_int("view/listZoom", self.list_zoom);
        i.set_bool("view/showHidden", self.show_hidden);
        i.set_bool("view/showSystem", self.show_system);
        i.set_bool("view/foldersFirst", self.folders_first);
        i.set_int("view/sortColumn", self.sort_column);
        i.set_bool("view/sortDescending", self.sort_descending);
        i.set_int("view/dateFormat", self.date_format);
        i.set_bool("view/sizeIEC", self.size_iec);
        i.set_bool("view/showItemCounts", self.show_item_counts);
        i.set_bool("view/folderSpace", self.folder_space);
        i.set_int("view/groupBy", self.group_by);
        i.set_bool("view/pathbarText", self.pathbar_text);
        i.set_int("look/iconStyle", self.icon_style);
        i.set_str("look/accent", &self.accent);
        i.set_int("look/cornerRadius", self.corner_radius);
        i.set_int("look/moduleGap", self.module_gap);
        i.set_f64("look/viewFontPt", self.view_font_pt);
        i.set_str("look/language", &self.language);
        i.set_int("look/themeMode", self.theme_mode);
        i.set_str("look/windowButtons", &self.window_buttons);
        i.set_str("look/windowButtonPosition", self.window_button_position.key());
        i.set_int("look/fileIcons", self.file_icons);
        i.set_str("look/theme", &self.theme);
        i.set_str("look/uiFontFamily", &self.ui_font);
        i.set_str("look/monoFontFamily", &self.mono_font);
        i.set_f64("look/uiFontSize", self.ui_font_size);
        i.set_f64("look/monoFontSize", self.mono_font_size);
        i.set_bool("sidebar/right", self.sidebar_right);
        i.set_bool("sidebar/visible", self.sidebar_visible);
        i.set_bool("sidebar/autoHide", self.sidebar_auto_hide);
        i.set_bool("sidebar/places", self.sidebar_places);
        i.set_bool("sidebar/bookmarks", self.sidebar_bookmarks);
        i.set_bool("sidebar/devices", self.sidebar_devices);
        i.set_int("sidebar/iconSize", self.sidebar_icon_size);
        i.set_f64("sidebar/fontPt", self.sidebar_font_pt);
        i.set_int("sidebar/spacing", self.sidebar_spacing);
        i.set_bool("behavior/singleClick", self.single_click);
        i.set_bool("behavior/confirmTrash", self.confirm_trash);
        i.set_bool("behavior/confirmDelete", self.confirm_delete);
        i.set_bool("behavior/middleClickNewTab", self.middle_click_new_tab);
        i.set_bool("behavior/singleWindow", self.single_window);
        i.set_bool("behavior/smoothScroll", self.smooth_scroll);
        i.set_int("behavior/wheelSpeed", self.wheel_speed);
        i.set_int("behavior/touchSpeed", self.touch_speed);
        i.set_bool("behavior/restoreSession", self.restore_session);
        i.set_int("behavior/executableText", self.executable_text);
        i.set_int("behavior/trashDays", self.trash_days);
        i.set_bool("behavior/previewAudio", self.preview_audio);
        i.set_str("transfer/indicator", self.transfer_indicator.key());
        i.set_bool("thumbs/enabled", self.thumbs_enabled);
        i.set_int("thumbs/maxMB", self.thumbs_max_mb);
        i.set_bool("thumbs/videos", self.thumbs_videos);
        i.set_bool("thumbs/pdf", self.thumbs_pdf);
        i.set_bool("thumbs/books", self.thumbs_books);
        i.set_int("toolbar/style", self.toolbar_style);
        i.set_int("toolbar/iconSize", self.toolbar_icon_size);
        i.set_str("toolbar/lunaLabel", self.toolbar_luna_label.key());
        i.set_list("toolbar/layout", &self.toolbar_layout);
        i.set_bool("toolbar/logoFirst", true);
        for k in ["forward", "up", "search"] {
            let visible = self.toolbar_layout.iter().any(|x| x == k);
            i.set_bool(&format!("toolbar/{k}"), visible);
        }
        i.set_str("terminal/command", &self.terminal_command);
        i.set_str("terminal/shell", &self.terminal_shell);
        i.set_int("terminal/height", self.terminal_height);
        i.set_bool("terminal/clickInserts", self.terminal_click_inserts);
        i.set_bool("terminal/panelFollows", self.terminal_leads);
        i.set_list("session/tabs", &self.session_tabs);
        i.set_bool("session/split", self.session_split);
        self.write_shared(i);
        // SET-07: restos de versiones viejas.
        for k in ["behavior/scrollSpeed", "toolbar/view", "toolbar/split", "toolbar/sidebar", "look/omarchyColors"] {
            i.remove(k);
        }
    }

    /// Tamaño en px del icono de la vista de iconos (PAN-31).
    pub fn icon_px(&self) -> f32 {
        [32.0, 48.0, 64.0, 96.0, 128.0, 192.0][self.icon_zoom.clamp(0, 5) as usize]
    }

    /// Tamaño en px del icono de las vistas de lista (PAN-31).
    pub fn list_px(&self) -> f32 {
        [16.0, 22.0, 32.0, 48.0][self.list_zoom.clamp(0, 3) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_06_normaliza() {
        let v: Vec<String> = ["|", "raro", "back", "back", "|", "|", "-path", "search", "|"].iter().map(|s| s.to_string()).collect();
        assert_eq!(normalize_layout(&v), ["back", "|", "path", "search", "|", "-forward", "-up", "menu"]);
    }

    #[test]
    fn set_09_migracion() {
        let ini = Ini::parse("[toolbar]\nlayout=back, forward, up, |, path, |, search, menu\n");
        let s = Settings::from_ini(&ini);
        assert_eq!(s.toolbar_layout, DEFAULT_LAYOUT);
    }

    #[test]
    fn set_04_por_defecto_y_limites() {
        let ini = Ini::parse("[view]\nmode=9\niconZoom=-3\n[look]\ncornerRadius=40\n");
        let s = Settings::from_ini(&ini);
        assert_eq!(s.view_mode, 5);
        assert_eq!(s.icon_zoom, 0);
        assert_eq!(s.corner_radius, 16);
        assert!(s.folders_first);
        assert_eq!(s.toolbar_layout, DEFAULT_LAYOUT);
    }

    #[test]
    fn ida_y_vuelta() {
        let mut s = Settings::default();
        s.starred = vec![r"C:\Users\a b".into(), r"D:\x,y".into()];
        s.view_mode = 3;
        let mut ini = Ini::default();
        s.write_to(&mut ini);
        assert_eq!(Settings::from_ini(&Ini::parse(&ini.to_text())), s);
    }

    /// L01: cada cambio de las listas se hace sobre lo que hay en el fichero, y lo demás del
    /// fichero queda como estaba.
    #[test]
    fn listas_compartidas_sobre_el_fichero() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(Settings::path(dir.path()), "[view]\nmode=3\n").unwrap();
        Settings::change_on_disk(dir.path(), |s| s.starred.insert(0, r"C:\uno".into())).unwrap();
        Settings::change_on_disk(dir.path(), |s| s.tags.insert(0, r"1|C:\dos".into())).unwrap();
        let ahora = Settings::change_on_disk(dir.path(), |s| s.recent.insert(0, format!("5|{}", r"C:\tres"))).unwrap();
        assert_eq!(ahora.starred, [r"C:\uno"]);
        assert_eq!(ahora.tags, [r"1|C:\dos"]);
        let (disco, _) = Settings::load(dir.path());
        assert_eq!(disco.starred, [r"C:\uno"]);
        assert_eq!(disco.recent, [r"5|C:\tres"]);
        assert_eq!(Ini::load(&Settings::path(dir.path())).get_int("view/mode", 0, 0, 5), 3);
    }

    /// L01: varias ventanas añadiendo a la vez no pierden nada (el candado).
    #[test]
    fn ventanas_a_la_vez_no_pierden_nada() {
        let dir = tempfile::tempdir().unwrap();
        let hilos: Vec<_> = (0..6)
            .map(|t| {
                let dir = dir.path().to_path_buf();
                std::thread::spawn(move || {
                    for i in 0..15 {
                        let item = format!(r"C:\hilo{t}\{i}");
                        Settings::change_on_disk(&dir, |s| s.starred.push(item)).unwrap();
                    }
                })
            })
            .collect();
        for h in hilos {
            h.join().unwrap();
        }
        let (disco, _) = Settings::load(dir.path());
        assert_eq!(disco.starred.len(), 90);
    }
}

#[cfg(test)]
mod tests_look {
    use super::*;

    /// Tema y tipografías: ida y vuelta, y tamaños fuera de límites o no numéricos.
    #[test]
    fn tema_y_letra() {
        let mut s = Settings::default();
        assert_eq!((s.theme.as_str(), s.ui_font.as_str(), s.mono_font.as_str()), ("", "", ""));
        assert_eq!((s.ui_font_size, s.mono_font_size), (DEFAULT_UI_FONT, DEFAULT_MONO_FONT));
        s.theme = "Rosé Pine Dawn".into();
        s.ui_font = "Ubuntu".into();
        s.mono_font = "JetBrains Mono".into();
        s.ui_font_size = 17.0;
        s.mono_font_size = 15.0;
        let mut ini = Ini::default();
        s.write_to(&mut ini);
        assert_eq!(Settings::from_ini(&Ini::parse(&ini.to_text())), s);
        let raro = Settings::from_ini(&Ini::parse("[look]\nuiFontSize=99\nmonoFontSize=nan\n"));
        assert_eq!(raro.ui_font_size, 24.0);
        assert_eq!(raro.mono_font_size, DEFAULT_MONO_FONT);
    }
}
