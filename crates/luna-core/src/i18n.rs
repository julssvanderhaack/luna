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
];
