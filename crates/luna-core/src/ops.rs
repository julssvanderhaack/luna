//! Changes to files that need no progress window: names, new folders and
//! files, renaming. (Copying and moving come with their own module.)

use crate::i18n::{tr, Lang};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Is there anything by that name, a broken link included?
fn taken(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// OPS-25: `name` if it is free in `dir`; else the first free of
/// `base (copia).ext`, `base (copia 2).ext`…
pub fn unique_name(dir: &Path, name: &str, lang: Lang) -> String {
    unique_name_where(name, lang, |n| taken(&dir.join(n)))
}

/// The same, asking `taken` instead of the disk: what the tests use.
pub fn unique_name_where(name: &str, lang: Lang, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    // The extension is all that follows the first dot (`.tar.gz`), unless
    // that is too long to be one; a hidden name has none.
    let mut ext = "";
    if !name.starts_with('.') {
        let last = name.rfind('.').filter(|i| i + 1 < name.len());
        if let (Some(first), Some(last)) = (name.find('.'), last) {
            ext = &name[first..];
            if ext.chars().count() > 10 {
                ext = &name[last..];
            }
        }
    }
    let mut base = &name[..name.len() - ext.len()];
    // A copy of a copy does not pile suffixes up.
    let word = tr(lang, "copia");
    if let Some(open) = base.rfind(" (") {
        let inside = base[open + 2..].strip_suffix(')').and_then(|s| s.strip_prefix(word));
        let is_copy = match inside {
            Some("") => true,
            Some(rest) => rest.strip_prefix(' ').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())),
            None => false,
        };
        if is_copy {
            base = &base[..open];
        }
    }
    (1u64..)
        .map(|i| {
            if i == 1 {
                format!("{base} ({word}){ext}")
            } else {
                format!("{base} ({word} {i}){ext}")
            }
        })
        .find(|n| !taken(n))
        .expect("some number is free")
}

/// Why a name cannot be given to a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameError {
    /// Empty once trimmed: nothing is done and nothing is said.
    Empty,
    /// It has a character no name may have on this system.
    Forbidden(char),
    /// A name Windows keeps for itself (`CON`, `NUL`…).
    Reserved,
    /// Windows does not take a name that ends in a dot or a space.
    BadEnd,
}

impl NameError {
    /// What the status bar says (MOD-51).
    pub fn text(&self, lang: Lang) -> String {
        match self {
            NameError::Empty => String::new(),
            NameError::Forbidden(c) => format!("{} «{c}».", tr(lang, "El nombre no puede contener")),
            NameError::Reserved => tr(lang, "Ese nombre está reservado por el sistema.").to_string(),
            NameError::BadEnd => tr(lang, "El nombre no puede acabar en punto ni en espacio.").to_string(),
        }
    }
}

/// MOD-51: the name as it will be given, trimmed; `windows` adds the rules
/// of that system (what `cfg!(windows)` says outside the tests).
pub fn check_name(name: &str, windows: bool) -> Result<String, NameError> {
    // Trimmed before anything, so on Windows only a final dot is left to refuse.
    let name = name.trim();
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    let forbidden: &[char] = if windows { &['/', '\\', ':', '*', '?', '"', '<', '>', '|'] } else { &['/'] };
    if let Some(c) = name.chars().find(|c| forbidden.contains(c) || *c == '\0') {
        return Err(NameError::Forbidden(c));
    }
    if name == "." || name == ".." {
        return Err(NameError::Reserved);
    }
    if windows {
        if name.ends_with('.') {
            return Err(NameError::BadEnd);
        }
        let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
        let numbered = |p: &str| {
            stem.strip_prefix(p)
                .is_some_and(|n| n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit() && b != b'0'))
        };
        if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT") {
            return Err(NameError::Reserved);
        }
    }
    Ok(name.to_string())
}

/// What went wrong changing something on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpError {
    Name(NameError),
    /// «Ya existe «X».»
    Exists(String),
    /// The system's own words.
    System(String),
}

/// Renames `path` to `new_name` in the same folder (MOD-51). `Ok(None)` when
/// there is nothing to do: the name is empty or the same. Never replaces
/// what is there.
pub fn rename(path: &Path, new_name: &str) -> Result<Option<PathBuf>, OpError> {
    let name = match check_name(new_name, cfg!(windows)) {
        Ok(n) => n,
        Err(NameError::Empty) => return Ok(None),
        Err(e) => return Err(OpError::Name(e)),
    };
    if path.file_name() == Some(OsStr::new(&name)) {
        return Ok(None);
    }
    let target = path.with_file_name(&name);
    // On Windows and macOS a change of case alone is the same file, and is allowed.
    let same_file = path.file_name().is_some_and(|old| old.to_string_lossy().to_lowercase() == name.to_lowercase())
        && std::fs::canonicalize(&target).ok() == std::fs::canonicalize(path).ok();
    if taken(&target) && !same_file {
        return Err(OpError::Exists(name));
    }
    std::fs::rename(path, &target).map_err(|e| OpError::System(e.to_string()))?;
    Ok(Some(target))
}

/// For undo and redo: `from` becomes exactly `to`, which must be free.
pub fn rename_exact(from: &Path, to: &Path) -> Result<(), OpError> {
    crate::jobs::rename_to_free(from, to).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => OpError::Exists(to.file_name().unwrap_or(to.as_os_str()).to_string_lossy().into_owned()),
        _ => OpError::System(e.to_string()),
    })
}

/// OPS-32: a symbolic link to `source` in `folder`, with the absolute path
/// of the source and a free name (beside the original, `name (copia).ext`).
pub fn link(source: &Path, folder: &Path, lang: Lang) -> std::io::Result<PathBuf> {
    let name = source.file_name().unwrap_or(source.as_os_str()).to_string_lossy();
    let at = folder.join(unique_name(folder, &name, lang));
    link_at(source, &at)?;
    Ok(at)
}

/// The same at an exact path, which must be free: what redo uses.
pub fn link_at(source: &Path, at: &Path) -> std::io::Result<()> {
    crate::jobs::symlink(source, at, source.is_dir())
}

/// UND-04: takes a link away, only if it still is one.
pub fn unlink(at: &Path) -> std::io::Result<()> {
    if !std::fs::symlink_metadata(at)?.file_type().is_symlink() {
        return Err(std::io::Error::other("ya no es un enlace"));
    }
    // A link to a folder is a folder to Windows, and goes as one.
    std::fs::remove_file(at).or_else(|_| std::fs::remove_dir(at))
}

/// OPS-33: a new folder with a free name of «Nueva carpeta».
pub fn new_folder(dir: &Path, lang: Lang) -> std::io::Result<PathBuf> {
    let path = dir.join(unique_name(dir, tr(lang, "Nueva carpeta"), lang));
    std::fs::create_dir(&path)?;
    Ok(path)
}

/// OPS-33: a new empty file with a free name of «Archivo nuevo.txt».
pub fn new_file(dir: &Path, lang: Lang) -> std::io::Result<PathBuf> {
    let path = dir.join(unique_name(dir, tr(lang, "Archivo nuevo.txt"), lang));
    // `create_new` never writes over what another program made meanwhile.
    std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-ops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The examples of OPS-25.
    #[test]
    fn ops_25_unique_names() {
        let with = |taken: &[&str], name: &str| {
            let taken: Vec<String> = taken.iter().map(|s| s.to_string()).collect();
            unique_name_where(name, Lang::Es, move |n| taken.iter().any(|t| t == n))
        };
        assert_eq!(with(&[], "a.txt"), "a.txt");
        assert_eq!(with(&["a.txt"], "a.txt"), "a (copia).txt");
        assert_eq!(with(&["a.txt", "a (copia).txt"], "a.txt"), "a (copia 2).txt");
        assert_eq!(with(&["a (copia).txt", "a (copia 2).txt"], "a (copia).txt"), "a (copia 3).txt");
        assert_eq!(with(&["a (copia 2).txt"], "a (copia 2).txt"), "a (copia).txt");
        assert_eq!(with(&["foto.tar.gz"], "foto.tar.gz"), "foto (copia).tar.gz");
        assert_eq!(with(&[".bashrc"], ".bashrc"), ".bashrc (copia)");
        assert_eq!(with(&["Nueva carpeta"], "Nueva carpeta"), "Nueva carpeta (copia)");
        // More than ten characters after the first dot is no extension: the last one is.
        assert_eq!(
            with(&["v1.informe de ventas.pdf"], "v1.informe de ventas.pdf"),
            "v1.informe de ventas (copia).pdf"
        );
        // A dot at the end is no extension either.
        assert_eq!(with(&["fin."], "fin."), "fin. (copia)");
        // «(copia x)» is not a copy's suffix.
        assert_eq!(with(&["a (copia x)"], "a (copia x)"), "a (copia x) (copia)");
        let en = unique_name_where("a.txt", Lang::En, |n| n == "a.txt" || n == "a (copy).txt");
        assert_eq!(en, "a (copy 2).txt");
    }

    #[test]
    fn mod_51_names() {
        assert_eq!(check_name("  notas.md ", false), Ok("notas.md".into()));
        assert_eq!(check_name("   ", false), Err(NameError::Empty));
        assert_eq!(check_name("a/b", false), Err(NameError::Forbidden('/')));
        assert_eq!(check_name("..", false), Err(NameError::Reserved));
        assert_eq!(check_name("a:b?", false), Ok("a:b?".into()));
        assert_eq!(NameError::Forbidden('/').text(Lang::Es), "El nombre no puede contener «/».");
        // Windows.
        assert_eq!(check_name("a:b", true), Err(NameError::Forbidden(':')));
        assert_eq!(check_name("nul.txt", true), Err(NameError::Reserved));
        assert_eq!(check_name("COM1", true), Err(NameError::Reserved));
        assert_eq!(check_name("COM0", true), Ok("COM0".into()));
        assert_eq!(check_name("console.txt", true), Ok("console.txt".into()));
        assert_eq!(check_name("fin.", true), Err(NameError::BadEnd));
    }

    #[test]
    fn mod_51_rename_never_replaces() {
        let d = temp("rename");
        std::fs::write(d.join("a.txt"), b"a").unwrap();
        std::fs::write(d.join("b.txt"), b"b").unwrap();
        assert_eq!(rename(&d.join("a.txt"), "b.txt"), Err(OpError::Exists("b.txt".into())));
        assert_eq!(std::fs::read(d.join("b.txt")).unwrap(), b"b");
        assert_eq!(rename(&d.join("a.txt"), " a.txt "), Ok(None));
        assert_eq!(rename(&d.join("a.txt"), ""), Ok(None));
        assert_eq!(rename(&d.join("a.txt"), "x/y"), Err(OpError::Name(NameError::Forbidden('/'))));
        assert_eq!(rename(&d.join("a.txt"), " c.txt"), Ok(Some(d.join("c.txt"))));
        assert!(!d.join("a.txt").exists() && std::fs::read(d.join("c.txt")).unwrap() == b"a");
        assert!(matches!(rename(&d.join("no-existe"), "z"), Err(OpError::System(_))));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn ops_32_links() {
        let d = temp("link");
        std::fs::write(d.join("a.txt"), b"hola").unwrap();
        std::fs::create_dir(d.join("otra")).unwrap();
        // Beside the original it takes the name of a copy; elsewhere, its own.
        let beside = link(&d.join("a.txt"), &d, Lang::Es).unwrap();
        let away = link(&d.join("a.txt"), &d.join("otra"), Lang::Es).unwrap();
        assert_eq!((beside.clone(), away.clone()), (d.join("a (copia).txt"), d.join("otra/a.txt")));
        // The absolute path of the source, so that it works from anywhere.
        assert_eq!(std::fs::read_link(&away).unwrap(), d.join("a.txt"));
        assert_eq!(std::fs::read(&away).unwrap(), b"hola");
        assert!(link_at(&d.join("a.txt"), &away).is_err()); // taken
                                                            // Only a link is taken away: never the file itself.
        assert!(unlink(&d.join("a.txt")).is_err());
        unlink(&away).unwrap();
        assert!(d.join("a.txt").exists() && !away.exists() && beside.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ops_33_new_folder_and_file() {
        let d = temp("new");
        assert_eq!(new_folder(&d, Lang::Es).unwrap(), d.join("Nueva carpeta"));
        assert_eq!(new_folder(&d, Lang::Es).unwrap(), d.join("Nueva carpeta (copia)"));
        assert_eq!(new_folder(&d, Lang::Es).unwrap(), d.join("Nueva carpeta (copia 2)"));
        assert_eq!(new_file(&d, Lang::Es).unwrap(), d.join("Archivo nuevo.txt"));
        assert_eq!(new_file(&d, Lang::Es).unwrap(), d.join("Archivo nuevo (copia).txt"));
        assert_eq!(new_folder(&d, Lang::En).unwrap(), d.join("New folder"));
        assert!(d.join("Nueva carpeta").is_dir() && d.join("Archivo nuevo.txt").is_file());
        assert!(new_folder(&d.join("no-existe"), Lang::Es).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
