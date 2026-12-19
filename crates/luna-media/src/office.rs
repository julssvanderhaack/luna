//! Office documents (THB-25 to 29, PRV-24 to 30): the picture they carry
//! inside, and their pages as a PDF that LibreOffice makes and Luna keeps.
//!
//! A thumbnail never starts LibreOffice (a folder of documents would take
//! minutes): only the preview converts, one document at a time.

use crate::i18n::tr;
use crate::run::{run, Cmd, RunError};
use crate::uri::file_uri;
use crate::{archive, decode, Cancel, Image};
use luna_core::i18n::Lang;
use sha1::{Digest as _, Sha1};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// THB-28: how long a conversion may take.
pub const CONVERT_TIME: Duration = Duration::from_secs(120);
/// THB-29: how much the converted documents may take on disk.
pub const CACHE_MAX: u64 = 300 * 1024 * 1024;

/// THB-25, PRV-24: is this the kind of a document LibreOffice opens?
pub fn is_office(mime: &str) -> bool {
    mime.starts_with("application/vnd.openxmlformats-officedocument.")
        || mime.starts_with("application/vnd.oasis.opendocument.")
        || mime.starts_with("application/vnd.ms-word")
        || mime.starts_with("application/vnd.ms-excel")
        || mime.starts_with("application/vnd.ms-powerpoint")
        || matches!(mime, "application/msword" | "application/rtf" | "text/rtf")
}

/// THB-25: the picture the document carries of its first page: the first
/// of these that is there and is a picture. At most 8 MiB of each is read.
pub fn embedded_thumbnail(path: &Path, cancel: &Cancel) -> Option<Image> {
    const NAMES: [&str; 4] = [
        "docProps/thumbnail.jpeg",
        "docProps/thumbnail.jpg",
        "docProps/thumbnail.png",
        "Thumbnails/thumbnail.png",
    ];
    NAMES.iter().find_map(|inner| {
        let data = archive::read_member(path, inner, archive::READ_DEFAULT, cancel);
        if data.is_empty() {
            return None;
        }
        decode::load_bytes(&data, u32::MAX, u32::MAX).ok().map(|l| l.image)
    })
}

/// THB-26: where converted documents are kept.
pub fn cache_dir(cache: &Path) -> PathBuf {
    cache.join("luna").join("office")
}

/// THB-26: the name of a converted document: the sha1 of
/// `absolute path|size|date in milliseconds`, so that a document that
/// changes is converted again.
pub fn cache_name(path_bytes: &[u8], size: u64, mtime_ms: i128) -> String {
    let mut key = path_bytes.to_vec();
    key.extend_from_slice(format!("|{size}|{mtime_ms}").as_bytes());
    let hex: String = Sha1::digest(&key).iter().map(|b| format!("{b:02x}")).collect();
    format!("{hex}.pdf")
}

fn cache_file(cache: &Path, path: &Path) -> Option<PathBuf> {
    let meta = std::fs::metadata(path).ok()?;
    let ms = match meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i128,
        Err(e) => -(e.duration().as_millis() as i128),
    };
    Some(cache_dir(cache).join(cache_name(&crate::uri::path_bytes(path), meta.len(), ms)))
}

/// THB-26: the PDF already made of this document, if there is one.
pub fn cached_pdf(cache: &Path, path: &Path) -> Option<PathBuf> {
    cache_file(cache, path).filter(|f| f.is_file())
}

/// THB-27: the command that converts a document. LibreOffice gets a
/// profile of its own, so as not to clash with one the user has open.
pub fn convert_command(cache: &Path, out_dir: &Path, path: &Path) -> Cmd {
    Cmd::new("soffice")
        .arg(format!("-env:UserInstallation={}", file_uri(&cache_dir(cache).join("profile"))))
        .arg("--headless")
        .arg("--norestore")
        .arg("--nolockcheck")
        .arg("--convert-to")
        .arg("pdf")
        .arg("--outdir")
        .path(out_dir)
        .path(path)
}

/// Why there are no pages (PRV-26).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfficeError {
    /// «Instala LibreOffice para ver las páginas».
    NotInstalled,
    /// The preview had moved on when its turn came (THB-28): nothing to say.
    Skipped,
    /// «LibreOffice tardó demasiado.»
    TooSlow,
    /// What LibreOffice wrote, or nothing.
    Failed(String),
}

impl OfficeError {
    /// PRV-26: what the preview says.
    pub fn text(&self, lang: Lang) -> String {
        match self {
            OfficeError::NotInstalled => tr(lang, "Instala LibreOffice para ver las páginas").to_string(),
            OfficeError::Skipped => String::new(),
            OfficeError::TooSlow => tr(lang, "LibreOffice tardó demasiado.").to_string(),
            OfficeError::Failed(e) if e.trim().is_empty() => tr(lang, "LibreOffice no pudo abrirlo").to_string(),
            OfficeError::Failed(e) => e.chars().take(200).collect(),
        }
    }
}

/// PRV-26: what the preview says while a document is being converted.
pub fn preparing_text(lang: Lang) -> &'static str {
    tr(lang, "Preparando las páginas con LibreOffice…")
}

/// THB-27: LibreOffice locks its profile, so there is never more than one
/// conversion in the whole program.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// THB-26 to 29: the document as a PDF, from the cache or converted now.
/// `still_wanted` is asked once its turn comes: a preview that has moved
/// on to another file gives its turn up.
pub fn to_pdf(cache: &Path, path: &Path, still_wanted: &dyn Fn() -> bool, cancel: &Cancel) -> Result<PathBuf, OfficeError> {
    to_pdf_with(cache, path, still_wanted, cancel, CONVERT_TIME, &convert_command)
}

/// The same with the command and the time limit given: what the tests use.
pub fn to_pdf_with(
    cache: &Path,
    path: &Path,
    still_wanted: &dyn Fn() -> bool,
    cancel: &Cancel,
    time: Duration,
    command: &dyn Fn(&Path, &Path, &Path) -> Cmd,
) -> Result<PathBuf, OfficeError> {
    let io = |e: std::io::Error| OfficeError::Failed(e.to_string());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let out = cache_file(cache, path).ok_or_else(|| OfficeError::Failed(String::new()))?;
    // THB-28: looked at again after waiting: another preview of the same
    // document may have made it meanwhile.
    if out.is_file() {
        return Ok(out);
    }
    if !still_wanted() {
        return Err(OfficeError::Skipped);
    }
    let dir = cache_dir(cache);
    std::fs::create_dir_all(&dir).map_err(io)?;
    let tmp = crate::run::temp_name(&dir, "convert-", "");
    std::fs::create_dir(&tmp).map_err(io)?;
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let result = (|| {
        let ran = run(&command(cache, &tmp, &abs), time, cancel, 1024 * 1024);
        let stderr = match ran {
            Ok(o) => o.stderr,
            Err(RunError::Missing) => return Err(OfficeError::NotInstalled),
            Err(RunError::Timeout) => return Err(OfficeError::TooSlow),
            Err(RunError::Cancelled) => return Err(OfficeError::Skipped),
            Err(RunError::Failed { stderr, .. }) => stderr,
        };
        // LibreOffice names the PDF after the document, less its last extension.
        let mut name = abs.file_stem().unwrap_or_default().to_owned();
        name.push(".pdf");
        let made = tmp.join(name);
        if !made.is_file() {
            return Err(OfficeError::Failed(stderr));
        }
        std::fs::rename(&made, &out).map_err(io)?;
        prune(&dir, CACHE_MAX);
        Ok(out.clone())
    })();
    // THB-29: the temporary folder goes whatever happened.
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

/// THB-29: when the PDFs in `dir` add up to more than `max` bytes, the
/// oldest go until they do not.
pub fn prune(dir: &Path, max: u64) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = read
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "pdf"))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), e.path()))
        })
        .collect();
    files.sort(); // oldest first
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (_, size, file) in files {
        if total <= max {
            break;
        }
        if std::fs::remove_file(&file).is_ok() {
            total -= size;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{png_bytes, zip_bytes, TempDir};

    #[test]
    fn thb_25_which_kinds_are_office() {
        for m in [
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "application/vnd.oasis.opendocument.text",
            "application/msword",
            "application/vnd.ms-word.document.macroEnabled.12",
            "application/vnd.ms-excel",
            "application/vnd.ms-powerpoint.presentation.macroEnabled.12",
            "application/rtf",
            "text/rtf",
        ] {
            assert!(is_office(m), "{m}");
        }
        for m in ["application/pdf", "application/zip", "text/plain", "application/vnd.ms-fontobject"] {
            assert!(!is_office(m), "{m}");
        }
    }

    #[test]
    fn thb_25_embedded_picture() {
        let dir = TempDir::new("office-thumb");
        let doc = dir.join("a.odt");
        // The first of the list that is a picture: the .jpeg is broken,
        // the .png is good, the one of OpenDocument is not reached.
        std::fs::write(
            &doc,
            zip_bytes(&[
                ("docProps/thumbnail.jpeg", b"not a picture"),
                ("docProps/thumbnail.png", &png_bytes(20, 30)),
                ("Thumbnails/thumbnail.png", &png_bytes(50, 60)),
            ]),
        )
        .unwrap();
        let img = embedded_thumbnail(&doc, &Cancel::new()).unwrap();
        assert_eq!((img.width, img.height), (20, 30));
        std::fs::write(&doc, zip_bytes(&[("Thumbnails/thumbnail.png", &png_bytes(50, 60)), ("content.xml", b"<a/>")])).unwrap();
        assert_eq!(embedded_thumbnail(&doc, &Cancel::new()).unwrap().width, 50);
        std::fs::write(&doc, zip_bytes(&[("content.xml", b"<a/>")])).unwrap();
        assert!(embedded_thumbnail(&doc, &Cancel::new()).is_none());
        // An old .doc is no zip at all.
        std::fs::write(&doc, b"\xd0\xcf\x11\xe0 old word").unwrap();
        assert!(embedded_thumbnail(&doc, &Cancel::new()).is_none());
    }

    #[test]
    fn thb_26_name_in_the_cache() {
        // sha1("/home/u/a.docx|1234|1700000000123"), worked out with sha1sum.
        assert_eq!(
            cache_name(b"/home/u/a.docx", 1234, 1_700_000_000_123),
            "ab7cb34be8a55af28936942e384e3068c8342a8b.pdf"
        );
        // The sha1 itself, on the example everybody knows.
        let abc: String = Sha1::digest(b"abc").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(abc, "a9993e364706816aba3e25717850c26c9cd0d89d");
        // Size and date are part of the name.
        assert_ne!(cache_name(b"/a", 1, 5), cache_name(b"/a", 2, 5));
        assert_ne!(cache_name(b"/a", 1, 5), cache_name(b"/a", 1, 6));
        assert_eq!(cache_dir(Path::new("/c")), Path::new("/c/luna/office"));
    }

    #[cfg(unix)]
    #[test]
    fn thb_27_command() {
        let c = convert_command(
            Path::new("/home/u/.cache"),
            Path::new("/home/u/.cache/luna/office/convert-abc"),
            Path::new("/d/mi doc.odt"),
        );
        assert_eq!(c.program, "soffice");
        assert_eq!(
            c.args_lossy(),
            [
                "-env:UserInstallation=file:///home/u/.cache/luna/office/profile",
                "--headless",
                "--norestore",
                "--nolockcheck",
                "--convert-to",
                "pdf",
                "--outdir",
                "/home/u/.cache/luna/office/convert-abc",
                "/d/mi doc.odt"
            ]
        );
    }

    /// A stand-in for LibreOffice: a shell line that writes
    /// `<outdir>/<name>.pdf`, or does something else.
    #[cfg(unix)]
    fn fake(script: &'static str) -> impl Fn(&Path, &Path, &Path) -> Cmd {
        move |_cache, out_dir, path| {
            let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
            Cmd::new("sh").arg("-c").arg(script).arg("soffice").path(out_dir).arg(stem)
        }
    }

    #[cfg(unix)]
    #[test]
    fn thb_28_convert_keep_and_reuse() {
        let dir = TempDir::new("office-convert");
        let cache = dir.join("cache");
        let doc = dir.join("informe.final.odt");
        std::fs::write(&doc, b"doc").unwrap();
        let good = fake(r#"printf '%%PDF-1.4 fake' > "$1/$2.pdf""#);
        let cancel = Cancel::new();
        assert!(cached_pdf(&cache, &doc).is_none());
        let pdf = to_pdf_with(&cache, &doc, &|| true, &cancel, CONVERT_TIME, &good).unwrap();
        assert_eq!(std::fs::read(&pdf).unwrap(), b"%PDF-1.4 fake");
        assert_eq!(pdf.parent().unwrap(), cache_dir(&cache));
        assert_eq!(cached_pdf(&cache, &doc), Some(pdf.clone()));
        // The temporary folder is gone.
        let left: Vec<String> = std::fs::read_dir(cache_dir(&cache))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, [pdf.file_name().unwrap().to_string_lossy().into_owned()]);
        // In the cache: nothing is run, wanted or not.
        let never = fake("exit 9");
        assert_eq!(to_pdf_with(&cache, &doc, &|| false, &cancel, CONVERT_TIME, &never), Ok(pdf.clone()));
        // The document changed (its size): it is converted again.
        std::fs::write(&doc, b"doc, edited").unwrap();
        assert!(cached_pdf(&cache, &doc).is_none());
        // The preview is elsewhere by now: the turn is given up.
        assert_eq!(to_pdf_with(&cache, &doc, &|| false, &cancel, CONVERT_TIME, &good), Err(OfficeError::Skipped));
    }

    #[cfg(unix)]
    #[test]
    fn prv_26_what_is_said_when_it_fails() {
        let dir = TempDir::new("office-fail");
        let cache = dir.join("cache");
        let doc = dir.join("a.docx");
        std::fs::write(&doc, b"doc").unwrap();
        let cancel = Cancel::new();
        // No PDF appears: what it wrote to its error output.
        let bad = fake("echo 'Error: source file could not be loaded' >&2");
        let e = to_pdf_with(&cache, &doc, &|| true, &cancel, CONVERT_TIME, &bad).unwrap_err();
        assert_eq!(e.text(Lang::Es), "Error: source file could not be loaded");
        // …or nothing at all.
        let mute = fake("true");
        let e = to_pdf_with(&cache, &doc, &|| true, &cancel, CONVERT_TIME, &mute).unwrap_err();
        assert_eq!(e.text(Lang::Es), "LibreOffice no pudo abrirlo");
        // Too slow: killed.
        let slow = fake("sleep 30");
        let e = to_pdf_with(&cache, &doc, &|| true, &cancel, Duration::from_millis(80), &slow).unwrap_err();
        assert_eq!(e, OfficeError::TooSlow);
        assert_eq!(e.text(Lang::Es), "LibreOffice tardó demasiado.");
        // Not installed.
        let none = |_: &Path, _: &Path, _: &Path| Cmd::new("luna-no-such-soffice");
        let e = to_pdf_with(&cache, &doc, &|| true, &cancel, CONVERT_TIME, &none).unwrap_err();
        assert_eq!(e.text(Lang::Es), "Instala LibreOffice para ver las páginas");
        // Long complaints are cut at 200 characters.
        assert_eq!(OfficeError::Failed("é".repeat(500)).text(Lang::Es).chars().count(), 200);
        assert_eq!(preparing_text(Lang::Es), "Preparando las páginas con LibreOffice…");
        // Nothing is left behind by any of them.
        assert_eq!(std::fs::read_dir(cache_dir(&cache)).unwrap().count(), 0);
    }

    #[test]
    fn thb_29_oldest_go_when_the_cache_is_full() {
        let dir = TempDir::new("office-prune");
        let now = std::time::SystemTime::now();
        for (name, age) in [("viejo.pdf", 300), ("medio.pdf", 200), ("nuevo.pdf", 100), ("otro.txt", 400)] {
            let f = dir.join(name);
            std::fs::write(&f, vec![0u8; 1000]).unwrap();
            let file = std::fs::File::options().write(true).open(&f).unwrap();
            file.set_modified(now - Duration::from_secs(age)).unwrap();
        }
        // 3000 bytes of PDF and room for 2500: one has to go, the oldest.
        prune(dir.path(), 2500);
        assert!(!dir.join("viejo.pdf").exists());
        assert!(dir.join("medio.pdf").exists() && dir.join("nuevo.pdf").exists());
        // What is not a PDF is not ours to remove.
        assert!(dir.join("otro.txt").exists());
        prune(dir.path(), 2000);
        assert!(dir.join("medio.pdf").exists());
        prune(dir.path(), 0);
        assert!(!dir.join("nuevo.pdf").exists());
        assert_eq!(CACHE_MAX, 300 << 20);
    }
}
