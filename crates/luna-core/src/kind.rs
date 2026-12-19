//! What kind of file something is, as far as its name tells: which icon it
//! takes and what the Type column says.
//!
//! Where the system has a MIME database (`mime.rs`, MOD-16 to 20) and the
//! program handed it over with [`use_database`], the answers come from it.
//! Elsewhere (Windows, macOS, the tests) from the short table below, which
//! looks at the extension only.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant};

use crate::i18n::Lang;
use crate::mime::{MimeDb, NameCache};
use crate::Entry;

static SYSTEM: OnceLock<MimeDb> = OnceLock::new();

thread_local! {
    /// MOD-19: one memory of names for each thread that lists.
    static NAMES: RefCell<NameCache> = RefCell::default();
}

/// Hands over the system's database, once, at the start. An empty one (no
/// database on this system) is not taken.
pub fn use_database(db: MimeDb) {
    if !db.is_empty() {
        let _ = SYSTEM.set(db);
    }
}

/// The database in use, if the system has one.
pub fn database() -> Option<&'static MimeDb> {
    SYSTEM.get()
}

/// MOD-17: what the content of files with no extension told, by path.
/// [`look_inside`] fills it off the interface's thread; [`mime`] reads it.
static INSIDE: RwLock<Option<HashMap<PathBuf, &'static str>>> = RwLock::new(None);

/// What [`look_inside`] learnt of the file at `path`, if anything.
pub(crate) fn told_by_content(path: &std::path::Path) -> Option<&'static str> {
    let inside = INSIDE.read().unwrap_or_else(|e| e.into_inner());
    inside.as_ref().and_then(|known| known.get(path)).copied()
}

/// Is this an item whose content is worth a look? A regular file (a link
/// is typed by its own name) with no dot in its name that the names of the
/// database do not know (MOD-16).
fn unnamed(db: &MimeDb, e: &Entry) -> bool {
    !e.is_dir && !e.is_link && !e.broken && NAMES.with(|names| db.listed(&mut names.borrow_mut(), e).look_inside)
}

/// MOD-08, the second step of a listing: looks at the content of the files
/// of `entries` whose name tells nothing, for `budget` at most (MOD-09:
/// checked after each one; what there is no time for stays as it was).
/// Says whether any type was learnt or changed. **Not for the interface's
/// thread**: it reads the disk.
pub fn look_inside(entries: &[Entry], budget: Duration) -> bool {
    database().is_some_and(|db| look_inside_with(db, entries, budget))
}

/// [`look_inside`] with a database given (the tests have their own).
pub(crate) fn look_inside_with(db: &'static MimeDb, entries: &[Entry], budget: Duration) -> bool {
    let started = Instant::now();
    let mut changed = false;
    for e in entries.iter().filter(|e| unnamed(db, e)) {
        let found = db.by_content(&e.path);
        let mut inside = INSIDE.write().unwrap_or_else(|e| e.into_inner());
        let known = inside.get_or_insert_with(HashMap::new);
        if known.len() > 50_000 {
            known.clear(); // a long session: start again rather than grow for ever
        }
        let before = match found {
            Some(mime) => known.insert(e.path.clone(), mime),
            None => known.remove(&e.path),
        };
        changed |= before != found;
        drop(inside);
        if started.elapsed() >= budget {
            break;
        }
    }
    changed
}

/// (extensions, MIME type, description in Spanish, in English)
const KINDS: &[(&[&str], &str, &str, &str)] = &[
    (
        &["txt", "text", "log", "conf", "cfg", "ini"],
        "text/plain",
        "documento de texto sin formato",
        "plain text document",
    ),
    (&["md", "markdown"], "text/markdown", "documento Markdown", "Markdown document"),
    (&["pdf"], "application/pdf", "documento PDF", "PDF document"),
    (&["png"], "image/png", "imagen PNG", "PNG image"),
    (&["jpg", "jpeg"], "image/jpeg", "imagen JPEG", "JPEG image"),
    (&["gif"], "image/gif", "imagen GIF", "GIF image"),
    (&["webp"], "image/webp", "imagen WebP", "WebP image"),
    (&["svg"], "image/svg+xml", "imagen SVG", "SVG image"),
    (&["bmp"], "image/bmp", "imagen BMP", "BMP image"),
    (&["mp3"], "audio/mpeg", "sonido MP3", "MP3 audio"),
    (&["flac"], "audio/flac", "sonido FLAC", "FLAC audio"),
    (&["ogg", "oga", "opus"], "audio/x-vorbis+ogg", "sonido Ogg", "Ogg audio"),
    (&["wav"], "audio/x-wav", "sonido WAV", "WAV audio"),
    (&["m4a", "aac"], "audio/x-generic", "sonido", "audio"),
    (&["mp4", "m4v"], "video/mp4", "vídeo MPEG-4", "MPEG-4 video"),
    (&["mkv"], "video/x-matroska", "vídeo Matroska", "Matroska video"),
    (&["webm"], "video/webm", "vídeo WebM", "WebM video"),
    (&["avi", "mov"], "video/x-generic", "vídeo", "video"),
    (&["zip"], "application/zip", "archivador Zip", "Zip archive"),
    (&["tar"], "application/x-tar", "archivador Tar", "Tar archive"),
    (&["gz", "tgz"], "application/gzip", "archivador Gzip", "Gzip archive"),
    (&["xz", "bz2", "zst"], "application/x-archive", "archivador comprimido", "compressed archive"),
    (&["7z"], "application/x-7z-compressed", "archivador 7-zip", "7-zip archive"),
    (&["rar"], "application/vnd.rar", "archivador RAR", "RAR archive"),
    (
        &["sh", "bash", "zsh"],
        "application/x-shellscript",
        "secuencia de órdenes de consola",
        "shell script",
    ),
    (&["py"], "text/x-python", "programa en Python", "Python script"),
    (&["rs"], "text/rust", "código fuente en Rust", "Rust source code"),
    (&["c", "h"], "text/x-csrc", "código fuente en C", "C source code"),
    (&["cpp", "cc", "hpp"], "text/x-c++src", "código fuente en C++", "C++ source code"),
    (&["js", "mjs"], "application/javascript", "programa en JavaScript", "JavaScript program"),
    (&["json"], "application/json", "documento JSON", "JSON document"),
    (&["toml"], "application/toml", "documento TOML", "TOML document"),
    (&["yaml", "yml"], "application/yaml", "documento YAML", "YAML document"),
    (&["xml"], "application/xml", "documento XML", "XML document"),
    (&["html", "htm"], "text/html", "documento HTML", "HTML document"),
    (&["css"], "text/css", "hoja de estilo CSS", "CSS stylesheet"),
    (&["csv"], "text/csv", "documento CSV", "CSV document"),
    (&["odt"], "application/vnd.oasis.opendocument.text", "documento ODT", "ODT document"),
    (
        &["ods"],
        "application/vnd.oasis.opendocument.spreadsheet",
        "hoja de cálculo ODS",
        "ODS spreadsheet",
    ),
    (
        &["odp"],
        "application/vnd.oasis.opendocument.presentation",
        "presentación ODP",
        "ODP presentation",
    ),
    (
        &["docx"],
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "documento de Word",
        "Word document",
    ),
    (
        &["xlsx"],
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "hoja de cálculo de Excel",
        "Excel spreadsheet",
    ),
    (
        &["pptx"],
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "presentación de PowerPoint",
        "PowerPoint presentation",
    ),
    (&["doc"], "application/msword", "documento de Word", "Word document"),
    (&["ttf"], "font/ttf", "tipo de letra TrueType", "TrueType font"),
    (&["otf"], "font/otf", "tipo de letra OpenType", "OpenType font"),
    (&["iso", "img"], "application/x-cd-image", "imagen de disco", "disk image"),
    (&["deb"], "application/vnd.debian.binary-package", "paquete Debian", "Debian package"),
    (&["exe", "msi"], "application/x-ms-dos-executable", "programa de Windows", "Windows program"),
    (&["desktop"], "application/x-desktop", "lanzador", "launcher"),
];

/// The MIME type, by name only. A folder is `inode/directory`, a broken link
/// `inode/symlink`, and what is not recognised `application/octet-stream`.
pub fn mime(e: &Entry) -> &'static str {
    if e.is_dir {
        return "inode/directory";
    }
    if e.broken {
        return "inode/symlink";
    }
    if let Some(db) = database() {
        let name = e.name.to_string_lossy();
        let by_name = NAMES.with(|names| db.for_name_cached(&mut names.borrow_mut(), &name));
        if by_name == crate::mime::UNKNOWN && !name.contains('.') && !e.is_link {
            // MOD-17: what its content told, once that is known.
            if let Some(mime) = told_by_content(&e.path) {
                return mime;
            }
        }
        return by_name;
    }
    let ext = e.extension();
    KINDS
        .iter()
        .find(|(exts, ..)| exts.contains(&ext.as_str()))
        .map(|k| k.1)
        .unwrap_or("application/octet-stream")
}

/// The text of the Type column.
pub fn description(e: &Entry, lang: Lang) -> String {
    let es = lang == Lang::Es;
    if e.is_dir {
        return if es { "Carpeta" } else { "Folder" }.to_string();
    }
    if e.broken {
        return if es { "enlace simbólico" } else { "symbolic link" }.to_string();
    }
    if let Some(db) = database() {
        return db.description(mime(e), lang);
    }
    let ext = e.extension();
    match KINDS.iter().find(|(exts, ..)| exts.contains(&ext.as_str())) {
        Some(k) if es => k.2,
        Some(k) => k.3,
        None if es => "desconocido",
        None => "unknown",
    }
    .to_string()
}

/// The names to try in an icon theme, best first (freedesktop naming: the
/// MIME type with a dash, then the generic icon of its family).
pub fn icon_names(e: &Entry) -> Vec<String> {
    let m = mime(e);
    if let (Some(db), false) = (database(), e.is_dir || e.broken) {
        let mut v = db.icon_names(m);
        v.push(if m == "application/octet-stream" { "unknown" } else { "text-x-generic" }.to_string());
        return v;
    }
    let mut v = vec![m.replace('/', "-")];
    let family = m.split('/').next().unwrap_or_default();
    let generic = match family {
        "inode" if e.is_dir => "folder",
        "inode" => "inode-symlink",
        "image" | "audio" | "video" | "font" => "",
        "text" => "text-x-generic",
        _ if m.contains("zip") || m.contains("tar") || m.contains("archive") || m.contains("rar") || m.contains("7z") => "package-x-generic",
        _ if m.contains("opendocument.text") || m.contains("word") => "x-office-document",
        _ if m.contains("spreadsheet") || m.contains("excel") => "x-office-spreadsheet",
        _ if m.contains("presentation") => "x-office-presentation",
        _ if m.contains("script") || m.contains("json") || m.contains("xml") || m.contains("yaml") || m.contains("toml") => "text-x-script",
        _ => "",
    };
    if generic.is_empty() && matches!(family, "image" | "audio" | "video" | "font") {
        v.push(format!("{family}-x-generic"));
    } else if !generic.is_empty() {
        v.push(generic.to_string());
    }
    if e.is_dir {
        v.insert(0, "inode-directory".to_string());
    } else if m == "application/octet-stream" {
        v.push("unknown".to_string());
    } else {
        v.push("text-x-generic".to_string());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn named(name: &str) -> Entry {
        let mut e = Entry::read(&Path::new("/no-existe").join(name));
        e.broken = false;
        e
    }

    #[test]
    fn kinds_by_extension() {
        assert_eq!(mime(&named("Foto.PNG")), "image/png");
        assert_eq!(description(&named("notas.md"), Lang::Es), "documento Markdown");
        assert_eq!(description(&named("sin-extension"), Lang::Es), "desconocido");
        assert_eq!(description(&named("a.pdf"), Lang::En), "PDF document");
        let mut d = named("carpeta.txt");
        d.is_dir = true;
        assert_eq!(description(&d, Lang::Es), "Carpeta");
        assert_eq!(icon_names(&d)[0], "inode-directory");
    }

    #[test]
    fn icon_names_end_in_something_generic() {
        assert_eq!(icon_names(&named("a.png")), ["image-png", "image-x-generic", "text-x-generic"]);
        assert_eq!(icon_names(&named("a.sh"))[0], "application-x-shellscript");
        assert_eq!(icon_names(&named("raro")).last().unwrap(), "unknown");
        assert!(icon_names(&named("a.zip")).contains(&"package-x-generic".to_string()));
    }
}
