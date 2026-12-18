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
];
