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
    // Luna's own translations first: they are the ones its users know.
    if let Some(en) = from_luna(es) {
        return en;
    }
    EN.iter()
        .chain(crate::i18n_tools::EN)
        .chain(crate::i18n_ui_open::EN)
        .chain(crate::i18n_ui_places::EN)
        .chain(crate::i18n_ui_search::EN)
        .chain(crate::i18n_ui_media::EN)
        .chain(crate::i18n_ui_tools::EN)
        .chain(crate::i18n_ui_term::EN)
        .chain(crate::i18n_ui_remote::EN)
        .chain(crate::i18n_ui_admin::EN)
        .chain(crate::i18n_ui_chooser::EN)
        .chain(crate::i18n_errors::EN)
        .find(|(k, _)| *k == es)
        .map(|(_, v)| *v)
        .unwrap_or(es)
}

/// The translations of Luna 1.5.1 (`i18n/luna_en_US.ts`), read once. What
/// that file does not have is in the tables of this crate.
fn luna_ts() -> &'static std::collections::HashMap<&'static str, &'static str> {
    static TABLE: std::sync::OnceLock<std::collections::HashMap<&'static str, &'static str>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| parse_ts(include_str!("../../../i18n/luna_en_US.ts")).into_iter().collect())
}

/// What Luna's own file says for a text, if it has it.
pub fn from_luna(es: &str) -> Option<&'static str> {
    luna_ts().get(es).copied()
}

/// The pairs (source, translation) of a Qt `.ts` file. Messages with no
/// translation, or with one per number, are left out.
fn parse_ts(ts: &'static str) -> Vec<(&'static str, &'static str)> {
    // The texts of the file are kept for as long as the program runs.
    fn text(raw: &'static str) -> &'static str {
        if !raw.contains('&') {
            return raw;
        }
        let plain = raw
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&");
        plain.leak()
    }
    fn between(s: &'static str, open: &str, close: &str) -> Option<&'static str> {
        let from = s.find(open)? + open.len();
        let to = from + s[from..].find(close)?;
        Some(&s[from..to])
    }
    let mut pairs = Vec::new();
    for message in ts.split("<message").skip(1) {
        let Some(source) = between(message, "<source>", "</source>") else { continue };
        let Some(rest) = message.find("<translation").map(|at| &message[at..]) else {
            continue;
        };
        let Some(translation) = between(rest, ">", "</translation>") else { continue };
        if translation.is_empty() || translation.contains("<numerusform>") {
            continue;
        }
        pairs.push((text(source), text(translation)));
    }
    pairs
}

const EN: &[(&str, &str)] = &[
    // Texts of luna-rs that Luna 1.5.1 does not have.
    ("Ajustes…", "Settings…"),
    ("Tema:", "Theme:"),
    ("Del sistema", "System"),
    ("La de Omarchy, como Files", "Omarchy's, like Files"),
    ("nuevo grupo", "new group"),
    (
        "De arriba abajo = de izquierda a derecha. Marca para mostrar y usa las separaciones para formar grupos (con el estilo «Iconos juntos» cada grupo va unido).",
        "Top to bottom = left to right. Tick to show and use separators to form groups (with the “Grouped icons” style each group is joined).",
    ),
    (
        "Acciones propias: los programas ejecutables de la carpeta de acciones salen en el menú contextual (Acciones) y reciben los archivos seleccionados. El ejemplo de esa carpeta explica cómo limitarlas a ciertos tipos.",
        "Custom actions: the executable programs in the actions folder appear in the context menu (Actions) and receive the selected files. The example in that folder explains how to limit them to certain types.",
    ),
    (
        "Las miniaturas se guardan en la caché de miniaturas del sistema (compartida con otros gestores de archivos) y se generan con pocos hilos para no cargar la CPU.",
        "Thumbnails are kept in the system's thumbnail cache (shared with other file managers) and are made with few threads so as not to load the CPU.",
    ),
    ("Terminal aparte, en la carpeta actual (Mayús+F4).", "Separate terminal, in the current folder (Shift+F4)."),
    ("Terminal aparte", "Separate terminal"),
    ("Hace falta bsdtar (libarchive) para leer este formato.", "bsdtar (libarchive) is needed to read this format."),
    ("\n\n… (solo los primeros 512 KB)", "\n\n… (only the first 512 KB)"),
    ("automático", "automatic"),
    ("desactivado", "off"),
    ("forzado", "forced"),
    ("manual", "manual"),
    ("reducción de ojos rojos", "red-eye reduction"),
    ("sin flash", "no flash"),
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
    ("Marcadores", "Bookmarks"),
    ("Dispositivos", "Devices"),
    ("Red", "Network"),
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
    ("copia", "copy"),
    ("Archivo nuevo.txt", "New file.txt"),
    ("El nombre no puede contener", "The name cannot contain"),
    ("Ese nombre está reservado por el sistema.", "That name is reserved by the system."),
    (
        "El nombre no puede acabar en punto ni en espacio.",
        "The name cannot end with a dot or a space.",
    ),
    ("Ya existe", "There is already"),
    ("No se pudo renombrar", "Could not rename"),
    ("No se pudo crear la carpeta (¿sin permisos?).", "Could not create the folder (no permission?)."),
    ("No se pudo crear el archivo (¿sin permisos?).", "Could not create the file (no permission?)."),
    ("Nuevo archivo vacío", "New empty file"),
    ("Renombrar…", "Rename…"),
    ("Seleccionar todo", "Select all"),
    ("Actualizar", "Refresh"),
    ("seleccionados", "selected"),
    ("de", "of"),
    ("Copiar la ruta de la carpeta", "Copy the folder's path"),
    (
        "Varias carpetas a la vez se abrirán en pestañas, que aún no hay.",
        "Several folders at once will open in tabs, which do not exist yet.",
    ),
    ("Copiando", "Copying"),
    ("Moviendo", "Moving"),
    ("Eliminando", "Deleting"),
    ("Enlazando", "Linking"),
    ("Cancelado.", "Cancelled."),
    ("ya no existe.", "is no longer there."),
    ("No se puede copiar", "Cannot copy"),
    ("dentro de sí misma.", "into itself."),
    ("No se puede reemplazar", "Cannot replace"),
    ("contiene lo que se está copiando.", "it holds what is being copied."),
    ("No se pudo reemplazar", "Could not replace"),
    ("No se pudo mover", "Could not move"),
    ("No se pudo crear", "Could not create"),
    ("No se pudo leer", "Could not read"),
    ("No se pudo escribir", "Could not write"),
    ("No se pudo eliminar", "Could not delete"),
    ("No se pudo copiar el enlace", "Could not copy the link"),
    ("no es un archivo normal.", "it is not a plain file."),
    ("Error copiando", "Error copying"),
    ("Cortar", "Cut"),
    ("Copiar", "Copy"),
    ("Pegar", "Paste"),
    ("Eliminar definitivamente", "Delete for good"),
    ("En el destino ya hay un elemento llamado", "The destination already has an item called"),
    ("Nuevo", "New"),
    ("Existente", "Existing"),
    ("Reemplazar", "Replace"),
    ("Omitir", "Skip"),
    ("Mantener ambos", "Keep both"),
    ("Cancelar", "Cancel"),
    ("Hacer lo mismo con los demás conflictos", "Do the same for the other conflicts"),
    ("¿Eliminar definitivamente", "Delete for good"),
    ("elementos? No se puede deshacer.", "items? This cannot be undone."),
    ("No se puede deshacer.", "This cannot be undone."),
    ("Sí", "Yes"),
    ("No", "No"),
    ("Hubo problemas", "There were problems"),
    ("… y", "… and"),
    ("más", "more"),
    ("Cerrar", "Close"),
    ("copiar", "copy"),
    ("mover", "move"),
    ("renombrar", "rename"),
    ("mover a la papelera", "move to the trash"),
    ("crear", "create"),
    ("Deshecho:", "Undone:"),
    ("Rehecho:", "Redone:"),
    ("con errores:", "with errors:"),
    ("No se pudo restaurar", "Could not restore"),
    ("crear enlace a", "create link to"),
    ("Crear enlace", "Create link"),
    ("No se pudo crear el enlace a", "Could not create the link to"),
    ("No se pudo quitar el enlace", "Could not remove the link"),
    ("Pegar dentro", "Paste into"),
    ("Abrir en pestaña nueva", "Open in a new tab"),
    ("Abrir en el otro panel", "Open in the other panel"),
    ("Cerrar pestaña (Ctrl+W)", "Close tab (Ctrl+W)"),
    // Search (SRCH), the «Filtros» menu (PAN-67).
    ("Buscando… %1 resultados", "Searching… %1 results"),
    ("%1 resultados", "%1 results"),
    ("%1 resultados o más", "%1 results or more"),
    ("Sin resultados", "No results"),
    (
        "Para buscar dentro de los archivos hace falta ripgrep (rg).",
        "Searching inside files needs ripgrep (rg).",
    ),
    ("Filtros", "Filters"),
    ("En cualquier fecha", "Any date"),
    ("Hoy", "Today"),
    ("Últimos 7 días", "Last 7 days"),
    ("Últimos 30 días", "Last 30 days"),
    ("Este año", "This year"),
    ("7 días", "7 days"),
    ("30 días", "30 days"),
    ("este año", "this year"),
    ("Cualquier tamaño", "Any size"),
    ("Menos de 1 MB", "Less than 1 MB"),
    ("Más de 1 MB", "More than 1 MB"),
    ("Más de 100 MB", "More than 100 MB"),
    ("Más de 1 GB", "More than 1 GB"),
    // Duplicates (DUP).
    ("Buscando…", "Searching…"),
    ("Buscando… %1 archivos vistos", "Searching… %1 files looked at"),
    ("No hay archivos repetidos.", "There are no repeated files."),
    (
        "%1 grupos de archivos iguales; quitando las copias se liberarían %2.",
        "%1 groups of identical files; removing the copies would free %2.",
    ),
    ("%1 copias · %2 cada una", "%1 copies · %2 each"),
    // Batch rename (REN).
    ("Foto {n}", "Photo {n}"),
    ("El nombre queda vacío.", "The name ends up empty."),
    ("Ese nombre no se puede usar.", "That name cannot be used."),
    ("Dos elementos acabarían con el mismo nombre.", "Two items would end up with the same name."),
    ("Hay nombres que no se pueden usar (en rojo)", "Some names cannot be used (in red)"),
    ("No se pudieron renombrar:", "Couldn't rename:"),
    ("ahora se llama", "it is now called"),
    // Colour tags (TAG-01).
    ("Rojo", "Red"),
    ("Naranja", "Orange"),
    ("Amarillo", "Yellow"),
    ("Verde", "Green"),
    ("Azul", "Blue"),
    ("Morado", "Purple"),
    ("Gris", "Grey"),
    // Virtual places (VIRT-05).
    ("No has abierto archivos últimamente", "You have not opened any files lately"),
    ("Nada destacado todavía: clic derecho → Destacar", "Nothing starred yet: right click → Star"),
    ("Nada lleva esta etiqueta: clic derecho → Etiqueta", "Nothing has this tag: right click → Tag"),
    // Grouping the icon view (GRP-01 to 03).
    ("Sin agrupar", "No grouping"),
    ("Fecha de modificación", "Date modified"),
    ("Carpetas", "Folders"),
    ("Hojas de cálculo", "Spreadsheets"),
    ("Presentaciones", "Presentations"),
    ("Código", "Code"),
    ("Comprimidos", "Archives"),
    ("Imágenes de disco", "Disk images"),
    ("Paquetes", "Packages"),
    ("Programas", "Programs"),
    ("Tipos de letra", "Fonts"),
    ("Bases de datos", "Databases"),
    ("Otros", "Other"),
    ("Hoy", "Today"),
    ("Ayer", "Yesterday"),
    ("Esta semana", "This week"),
    ("Este mes", "This month"),
    ("Este año", "This year"),
    ("Sin fecha", "No date"),
    // The trash as a place (VIRT-18, OPS-43, OPS-44).
    (
        "Papelera: los elementos se pueden restaurar a su ubicación original.",
        "Trash: items can be restored to where they were.",
    ),
    ("Vaciar papelera", "Empty the trash"),
    (
        "¿Eliminar definitivamente todo lo que hay en la papelera?",
        "Delete for good everything in the trash?",
    ),
    ("La papelera está vacía", "The trash is empty"),
    ("Restaurar", "Restore"),
    ("No se sabe de dónde vino", "Nothing says where this came from:"),
    ("Vaciando la papelera", "Emptying the trash"),
    ("Restaurando", "Restoring"),
    (
        "Este sistema no deja a los programas hacer eso con su papelera.",
        "This system does not let programs do that with its trash.",
    ),
    ("Nunca", "Never"),
    ("Lo que lleve más de", "What has been there for more than"),
    ("días", "days"),
    // Devices (SID-08, SID-09, SID-22, SID-24).
    ("Volumen de", "Volume of"),
    ("sin montar (clic para montar)", "not mounted (click to mount)"),
    ("No se pudo montar", "Could not mount"),
    ("No se pudo expulsar", "Could not eject"),
    (
        "Montar y expulsar dispositivos no está disponible en este sistema.",
        "Mounting and ejecting devices is not available on this system.",
    ),
    ("no es un dispositivo.", "is not a device."),
];

#[cfg(test)]
mod ts_tests {
    use super::{parse_ts, tr, Lang};

    #[test]
    fn the_translations_of_luna_are_read() {
        let pairs = parse_ts(include_str!("../../../i18n/luna_en_US.ts"));
        assert!(pairs.len() > 800, "{}", pairs.len());
        assert_eq!(tr(Lang::En, "Mover a la papelera"), "Move to Trash");
        // An entity of the file, written out; a message with nothing, left out.
        let pairs = parse_ts(
            "<message><source>a &amp; b &lt;c&gt;</source><translation>x &amp; y</translation></message>\
             <message><source>sin</source><translation type=\"unfinished\"></translation></message>",
        );
        assert_eq!(pairs, vec![("a & b <c>", "x & y")]);
    }
}
