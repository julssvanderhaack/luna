//! Todo lo que cambia entre sistemas (REQUISITOS-RUST B.2).
//!
//! ARQ-02: `#[cfg(target_os)]` solo aparece aquí y en el arranque de `luna`.
//! Las funciones son libres y sin estado; las de COM inicializan el apartamento
//! del hilo que las llama si hace falta.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

mod extra;
#[cfg(target_os = "linux")]
mod linux_apps;
#[cfg(target_os = "linux")]
mod linux_clipboard;
#[cfg(target_os = "linux")]
mod linux_copy;
#[cfg(target_os = "linux")]
mod linux_devices;
#[cfg(target_os = "linux")]
mod linux_index;
#[cfg(target_os = "linux")]
pub mod wayland_drag;
#[cfg(target_os = "linux")]
mod linux_trash;
mod media;
mod network;
mod perms;
mod system;
#[cfg(any(windows, test))]
mod taskbar;
mod wsl;
pub use extra::*;
pub use media::*;
pub use network::*;
pub use perms::*;
pub use system::*;
pub use wsl::*;
pub mod default_manager;
pub mod discover;
#[cfg(target_os = "linux")]
pub mod file_manager1;
pub mod instance;
mod elevate;
pub use elevate::*;

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;

/// Carpetas conocidas del usuario (Lugares / Acceso rápido).
#[derive(Debug, Clone, Default)]
pub struct KnownFolders {
    pub home: PathBuf,
    pub desktop: Option<PathBuf>,
    pub documents: Option<PathBuf>,
    pub downloads: Option<PathBuf>,
    pub music: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
    pub videos: Option<PathBuf>,
    /// Carpeta de ajustes de Luna (`%APPDATA%\Luna`, WIN32-53).
    pub config: PathBuf,
    /// Carpeta de cachés de Luna (`%LOCALAPPDATA%\Luna`).
    pub cache: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    CdRom,
    Ram,
    Unknown,
}

/// Una unidad de «Este equipo» (WIN32-02).
#[derive(Debug, Clone)]
pub struct Drive {
    /// `C:\`
    pub root: PathBuf,
    /// Etiqueta del volumen; vacía si no tiene.
    pub label: String,
    pub kind: DriveKind,
    pub total: u64,
    pub free: u64,
    pub filesystem: String,
}

/// Un disco o una partición que está puesta, pero sin montar. Solo en Linux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    /// `/dev/sdb1`
    pub device: PathBuf,
    /// Etiqueta; vacía si no tiene.
    pub label: String,
    pub kind: DriveKind,
    pub total: u64,
    /// Cifrado: para abrirlo hace falta su contraseña.
    pub locked: bool,
}

/// Los discos que hay.
#[derive(Debug, Clone, Default)]
pub struct Disks {
    pub mounted: Vec<Drive>,
    pub unmounted: Vec<Volume>,
}

/// Por qué no se ha podido montar o quitar un disco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiskError {
    /// Se ha cerrado la ventana que pedía permiso.
    Cancelled,
    Failed(String),
}

/// Lo que se le pregunta al índice de archivos del escritorio, que solo lo hay en Linux. Encuentra
/// palabras por su principio, sin mirar mayúsculas ni tildes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexQuery {
    /// Qué archivos y carpetas se llaman así.
    Name(String),
    /// Qué documentos lo dicen.
    Text(String),
    /// Qué documentos tiene leídos.
    Documents,
}

/// Un archivo o una carpeta del índice.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Indexed {
    pub path: PathBuf,
    /// De un documento, la fecha que tenía al leerlo: segundos desde 1970.
    pub mtime: i64,
    /// Al preguntar por un texto, todo lo que dice el documento si es de los que Luna no lee.
    pub text: String,
}

#[cfg(target_os = "linux")]
pub use linux_index::ask_index;

/// Fuera de Linux no hay índice al que preguntar.
#[cfg(not(target_os = "linux"))]
pub fn ask_index(_root: &Path, _query: &IndexQuery, _stop: &dyn Fn() -> bool) -> Vec<Indexed> {
    Vec::new()
}

/// Identidad real de un archivo: volumen + identificador (FALLO-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileId {
    pub volume: u64,
    pub index: u64,
}

/// Atributos que la versión de Windows usa en lugar del modo POSIX.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Attrs {
    pub hidden: bool,
    pub system: bool,
    pub readonly: bool,
    pub archive: bool,
    /// Archivo de la nube que no está en el disco (WIN32-11): no se lee nunca su contenido.
    pub online_only: bool,
    pub reparse: bool,
}

/// Los atributos que se pueden poner y quitar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attr {
    ReadOnly,
    Hidden,
}

/// Elemento de la Papelera de reciclaje.
#[derive(Debug, Clone)]
pub struct RecycledItem {
    /// Nombre original.
    pub name: OsString,
    /// Ruta real dentro de `$Recycle.Bin` (`$Rxxxxx.ext`).
    pub real_path: PathBuf,
    /// Ruta original completa (carpeta de origen + nombre).
    pub original: PathBuf,
    /// Fecha de borrado en segundos Unix (0 si no se sabe).
    pub deleted: i64,
}

/// Imagen RGBA sin premultiplicar.
#[derive(Debug, Clone)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageMode {
    /// Solo el icono del tipo.
    Icon,
    /// Miniatura si la hay; si no, el icono.
    Thumbnail,
}

/// Aspecto del sistema (WIN32-40).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemLook {
    pub dark: bool,
    pub accent: [u8; 3],
    pub high_contrast: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyMods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// Resultado de un arrastre que empezó en Luna.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragResult {
    None,
    Copy,
    Move,
    Link,
}

/// Progreso de una copia de archivo: (bytes copiados del archivo, total del archivo).
/// Devuelve `false` para cancelar.
pub type CopyProgress<'a> = &'a mut dyn FnMut(u64, u64) -> bool;

/// Error de una copia: si fue por cancelación o por otro motivo.
#[derive(Debug)]
pub enum CopyError {
    Cancelled,
    Exists,
    Io(std::io::Error),
}

impl std::fmt::Display for CopyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CopyError::Cancelled => write!(f, "cancelado"),
            CopyError::Exists => write!(f, "ya existe"),
            CopyError::Io(e) => write!(f, "{}", io_error_text(e)),
        }
    }
}

/// Texto del sistema para un error de E/S, sin el «(os error N)» de Rust.
pub fn io_error_text(e: &std::io::Error) -> String {
    let s = e.to_string();
    match s.rfind(" (os error") {
        Some(i) => s[..i].trim_end_matches('.').to_string(),
        None => s,
    }
}

/// Una ruta de Windows como se escribe, sin el `\\?\` con que la dan algunas funciones y que el
/// Shell no entiende. Las que solo existen con él se dejan.
pub fn plain_path(p: PathBuf) -> PathBuf {
    let text = p.to_string_lossy().into_owned();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.get(1..2) == Some(":") => rest.into(),
        Some(rest) => rest.strip_prefix(r"UNC\").map_or(p, |rest| format!(r"\\{rest}").into()),
        None => p,
    }
}

/// ¿Están `a` y `b` en el mismo volumen? (OPS-54: mover si es el mismo).
pub fn same_volume(a: &Path, b: &Path) -> bool {
    match (volume_serial(a), volume_serial(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}
