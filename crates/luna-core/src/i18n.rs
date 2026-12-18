//! Texts. The source language is Spanish (GEN-11); English is the first
//! translation. A text with no translation is shown as it is.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Es,
    En,
}

impl Lang {
    /// `look/language` (`es`, `en_US`); empty or unknown: the system's.
    pub fn from_setting(code: &str) -> Lang {
        Lang::parse(code).unwrap_or_else(Lang::system)
    }

    fn parse(code: &str) -> Option<Lang> {
        let c = code.trim().to_ascii_lowercase();
        if c.starts_with("es") {
            Some(Lang::Es)
        } else if c.starts_with("en") {
            Some(Lang::En)
        } else {
            None
        }
    }

    /// From LC_ALL, LC_MESSAGES or LANG. Anything that is not Spanish reads English.
    pub fn system() -> Lang {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(v) = std::env::var(var) {
                if !v.is_empty() {
                    return Lang::parse(&v).unwrap_or(Lang::En);
                }
            }
        }
        Lang::En
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Es => "es",
            Lang::En => "en_US",
        }
    }
}

/// The text in `lang`.
pub fn tr(lang: Lang, es: &'static str) -> &'static str {
    if lang == Lang::Es {
        return es;
    }
    EN.iter().find(|(k, _)| *k == es).map(|(_, v)| *v).unwrap_or(es)
}

const EN: &[(&str, &str)] = &[
    ("Nombre", "Name"),
    ("Tamaño", "Size"),
    ("Modificado", "Modified"),
    ("hoy", "today"),
    ("ayer", "yesterday"),
    ("1 elemento", "1 item"),
    ("elementos", "items"),
    ("Carpeta personal", "Home"),
    ("Escritorio", "Desktop"),
    ("Documentos", "Documents"),
    ("Descargas", "Downloads"),
    ("Música", "Music"),
    ("Imágenes", "Pictures"),
    ("Vídeos", "Videos"),
    ("Equipo", "Computer"),
    ("Lugares", "Places"),
    ("Atrás", "Back"),
    ("Adelante", "Forward"),
    ("Subir", "Up"),
    ("Recargar", "Reload"),
    ("Filtrar", "Filter"),
    ("Tema", "Theme"),
    ("Mostrar ocultos", "Show hidden files"),
    ("Carpetas primero", "Folders first"),
    ("Iconos", "Icons"),
    ("Lista", "List"),
    ("Abrir", "Open"),
    ("Mover a la papelera", "Move to trash"),
    ("Copiar la ruta", "Copy path"),
    ("Esta carpeta está vacía.", "This folder is empty."),
    ("Nada coincide con el filtro.", "Nothing matches the filter."),
    ("Cargando…", "Loading…"),
    ("No se pudo abrir la carpeta", "Could not open the folder"),
    ("No se pudo abrir", "Could not open"),
    ("No se pudo mover a la papelera", "Could not move to trash"),
    ("seleccionado", "selected"),
    ("Idioma", "Language"),
    ("Sistema (Omarchy)", "System (Omarchy)"),
    ("Temas de Julio", "Julio's themes"),
    ("Temas libres", "Open themes"),
    ("Temas de Omarchy", "Omarchy themes"),
    ("Claros", "Light"),
    ("Oscuros", "Dark"),
    ("Acerca de Luna", "About Luna"),
    ("Adelante (Alt+→)", "Forward (Alt+→)"),
    ("Ajustes", "Settings"),
    ("Atajos de teclado", "Keyboard shortcuts"),
    ("Atrás (Alt+←)", "Back (Alt+←)"),
    ("Barra lateral (F9)", "Sidebar (F9)"),
    ("Barra lateral a la derecha", "Sidebar on the right"),
    ("Barra superior…", "Top bar…"),
    ("Buscar (Ctrl+F)", "Search (Ctrl+F)"),
    ("Carpeta superior (Alt+↑)", "Parent folder (Alt+↑)"),
    ("Columnas", "Columns"),
    ("Compacta", "Compact"),
    ("Conectar a un servidor", "Connect to a server"),
    ("Conectar a un servidor (SSH, FTP, SMB…)", "Connect to a server (SSH, FTP, SMB…)"),
    ("Conectar a un servidor…", "Connect to a server…"),
    ("Deshacer", "Undo"),
    ("Destacados", "Starred"),
    ("Escribir la ruta (Ctrl+L)", "Type the path (Ctrl+L)"),
    ("Esto todavía no está en la versión en Rust.", "This is not in the Rust version yet."),
    ("Filtrar por nombre", "Filter by name"),
    (
        "Gestor de archivos. Reescritura en Rust, en desarrollo.",
        "File manager. Rust rewrite, in development.",
    ),
    ("Iconos más grandes", "Bigger icons"),
    ("Iconos más pequeños", "Smaller icons"),
    ("Ir a la papelera", "Go to the trash"),
    ("Ir a una carpeta…", "Go to a folder…"),
    ("Lista detallada", "Detailed list"),
    ("Menú de Luna", "Luna's menu"),
    ("Modo de vista", "View mode"),
    ("Mostrar archivos ocultos", "Show hidden files"),
    ("Mostrar la ruta como botones", "Show the path as buttons"),
    ("Nueva carpeta", "New folder"),
    ("Papelera", "Trash"),
    ("Permisos", "Permissions"),
    ("Pestaña nueva", "New tab"),
    ("Propietario", "Owner"),
    ("Recientes", "Recent"),
    ("Rehacer", "Redo"),
    (
        "Ruta o dirección (sftp://usuario@servidor, smb://, ftp://)",
        "Path or address (sftp://user@server, smb://, ftp://)",
    ),
    ("Sistema de archivos", "File system"),
    ("Terminal (F4)", "Terminal (F4)"),
    ("Tipo", "Type"),
    ("Ventana nueva", "New window"),
    ("Vista dividida (F3)", "Split view (F3)"),
    ("libres", "free"),
    ("libres de", "free of"),
    ("modificado", "modified"),
    ("Árbol", "Tree"),
];
