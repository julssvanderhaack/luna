//! What changes between operating systems (ARQ-02): the rest of Luna asks
//! here and never looks at the system itself.
//!
//! For now the three systems share one implementation, built on crates that
//! already cover Linux, Windows and macOS. Each function is the seam where a
//! system-specific one goes when Luna needs more than the crate gives.

use std::path::{Path, PathBuf};

/// A folder the sidebar offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The Spanish name; the interface translates it.
    pub name: &'static str,
    pub kind: PlaceKind,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Home,
    Desktop,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
    Computer,
}

pub fn home() -> Option<PathBuf> {
    dirs::home_dir()
}

/// The user's folders that exist, in the sidebar's order, and the root of the system.
pub fn places() -> Vec<Place> {
    let candidates: [(&'static str, PlaceKind, Option<PathBuf>); 7] = [
        ("Carpeta personal", PlaceKind::Home, dirs::home_dir()),
        ("Escritorio", PlaceKind::Desktop, dirs::desktop_dir()),
        ("Documentos", PlaceKind::Documents, dirs::document_dir()),
        ("Descargas", PlaceKind::Downloads, dirs::download_dir()),
        ("Música", PlaceKind::Music, dirs::audio_dir()),
        ("Imágenes", PlaceKind::Pictures, dirs::picture_dir()),
        ("Vídeos", PlaceKind::Videos, dirs::video_dir()),
    ];
    let mut out: Vec<Place> = Vec::new();
    for (name, kind, path) in candidates {
        if let Some(path) = path.filter(|p| p.is_dir()) {
            if !out.iter().any(|p| p.path == path) {
                out.push(Place { name, kind, path });
            }
        }
    }
    out.push(Place {
        name: "Equipo",
        kind: PlaceKind::Computer,
        path: root(),
    });
    out
}

/// Where «up» ends: `/`, or the drive Luna was started from on Windows
/// (the list of drives, WIN32-02, is not there yet).
pub fn root() -> PathBuf {
    let here = std::env::current_dir().unwrap_or_default();
    here.ancestors()
        .last()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_owned)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// Where Luna's settings live. While both versions coexist the Rust one keeps
/// its own folder, so it cannot damage the settings of the C++ one.
pub fn config_file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("luna-rs").join("luna.conf"))
}

/// Opens a file with the application the system has for it. It does not wait.
pub fn open(path: &Path) -> Result<(), String> {
    open::that_detached(path).map_err(|e| e.to_string())
}

/// Sends items to the system's trash, where its own file manager also sees them.
pub fn trash(paths: &[PathBuf]) -> Result<(), String> {
    trash::delete_all(paths).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_exist_and_end_at_the_root() {
        let v = places();
        assert!(v.iter().all(|p| p.path.is_dir()));
        assert_eq!(v.last().unwrap().kind, PlaceKind::Computer);
        assert!(root().parent().is_none());
    }

    #[test]
    fn settings_have_their_own_folder() {
        if let Some(f) = config_file() {
            assert!(f.ends_with("luna-rs/luna.conf"));
        }
    }
}
