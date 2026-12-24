//! Los documentos de Word, Excel, PowerPoint y LibreOffice, para mirarlos (PRV-24…29): se ven
//! convertidos a PDF por LibreOffice, si está, y lo convertido se guarda para la próxima vez.

use crate::exec;
use image::RgbaImage;
use luna_core::bg::Task;
use luna_core::i18n::tr;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, UNIX_EPOCH};

/// Lo que tarda como mucho en convertirse uno.
const PATIENCE: Duration = Duration::from_secs(120);
/// Lo que ocupan como mucho los guardados.
const CACHE: u64 = 300 << 20;

pub fn is_office(mime: &str) -> bool {
    let starts = [
        "application/vnd.openxmlformats-officedocument.", "application/vnd.oasis.opendocument.", "application/vnd.ms-word",
        "application/vnd.ms-excel", "application/vnd.ms-powerpoint", "application/vnd.sun.xml.",
    ];
    starts.iter().any(|s| mime.starts_with(s)) || ["application/msword", "application/rtf", "text/rtf"].contains(&mime)
}

/// Las bases de datos pueden llevar una miniatura, pero no se exportan como páginas.
pub fn has_pages(mime: &str) -> bool {
    !matches!(mime, "application/vnd.oasis.opendocument.base" | "application/vnd.oasis.opendocument.database")
}

/// La miniatura que algunos llevan dentro.
pub fn thumbnail(path: &Path) -> Option<RgbaImage> {
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(fs::File::open(luna_platform::long_path(path)).ok()?)).ok()?;
    ["docProps/thumbnail.jpeg", "docProps/thumbnail.jpg", "docProps/thumbnail.png", "Thumbnails/thumbnail.png"].iter().find_map(|name| {
        let mut bytes = Vec::new();
        z.by_name(name).ok()?.take(8 << 20).read_to_end(&mut bytes).ok()?;
        Some(image::load_from_memory(&bytes).ok()?.into_rgba8())
    })
}

fn soffice() -> Option<&'static Path> {
    static AT: OnceLock<Option<PathBuf>> = OnceLock::new();
    AT.get_or_init(|| {
        let dirs: Vec<PathBuf> = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)", "LocalAppData"].iter().filter_map(|v| exec::env_dir(v, r"LibreOffice\program")).collect();
        let exe = exec::find_program("soffice", &dirs, |_| false)?;
        // Al lado está el que espera a acabar y cuenta lo que ha pasado.
        let console = exe.with_extension("com");
        Some(if console.is_file() { console } else { exe })
    })
    .as_deref()
}

pub fn available() -> bool {
    soffice().is_some()
}

/// Dónde va el PDF de un documento: otro si cambia.
fn slot(path: &Path, cache: &Path) -> Option<PathBuf> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let m = fs::metadata(luna_platform::long_path(path)).ok()?;
    let when = m.modified().ok()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let mut h = DefaultHasher::new();
    (path, m.len(), when).hash(&mut h);
    Some(cache.join("office").join(format!("{:016x}.pdf", h.finish())))
}

/// El PDF de un documento, si ya se hizo.
pub fn cached(path: &Path, cache: &Path) -> Option<PathBuf> {
    slot(path, cache).filter(|p| p.is_file())
}

/// Lo convierte a PDF. Van de uno en uno; y si, al tocarle, ya no hace falta, no se hace. Una
/// vez empezado, se acaba: queda para la próxima.
pub fn convert(path: &Path, cache: &Path, task: &Task) -> Result<PathBuf, String> {
    let exe = soffice().ok_or_else(|| tr("Instala LibreOffice para ver las páginas"))?;
    convert_with(exe, path, cache, task, PATIENCE)
}

fn convert_with(exe: &Path, path: &Path, cache: &Path, task: &Task, patience: Duration) -> Result<PathBuf, String> {
    static TURN: Mutex<()> = Mutex::new(());
    let failed = || tr("LibreOffice no pudo abrirlo");
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    if task.is_cancelled() {
        return Err(String::new());
    }
    if let Some(p) = cached(path, cache) {
        return Ok(p);
    }
    let dest = slot(path, cache).ok_or_else(failed)?;
    let dir = cache.join("office");
    let out = dir.join(format!("convert-{}", std::process::id()));
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out).map_err(|e| luna_platform::io_error_text(&e))?;
    let mut c = exec::command(exe, true);
    // Con sus propios ajustes: no choca con un LibreOffice que esté abierto.
    c.arg(format!("-env:UserInstallation={}", file_url(&dir.join("profile"))));
    c.args(["--headless", "--norestore", "--nolockcheck", "--convert-to", "pdf", "--outdir"]).arg(&out).arg(path);
    let res = exec::capture_whole(c, patience);
    let made = fs::read_dir(&out).ok().and_then(|d| d.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pdf"))));
    let end = match (res, made) {
        (Ok(r), _) if r.status.is_none() => Err(tr("LibreOffice tardó demasiado.")),
        (Ok(_), Some(pdf)) => fs::rename(&pdf, &dest).map(|()| dest).map_err(|e| luna_platform::io_error_text(&e)),
        (Ok(r), None) => {
            let said: String = r.stderr_text().trim().chars().take(200).collect();
            Err(if said.is_empty() { failed() } else { said })
        }
        (Err(e), _) => Err(luna_platform::io_error_text(&e)),
    };
    let _ = fs::remove_dir_all(&out);
    trim(&dir, CACHE);
    end
}

/// Si lo guardado pasa de `max` bytes, se borra lo más antiguo.
fn trim(dir: &Path, max: u64) {
    let Ok(list) = fs::read_dir(dir) else { return };
    let mut all: Vec<_> = list.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "pdf")).filter_map(|e| {
        let m = e.metadata().ok()?;
        Some((m.modified().ok()?, m.len(), e.path()))
    }).collect();
    all.sort();
    let mut total: u64 = all.iter().map(|f| f.1).sum();
    for (_, size, path) in all {
        if total <= max {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

/// La dirección de una carpeta, como la quiere LibreOffice.
fn file_url(path: &Path) -> String {
    let mut out = String::from("file:///");
    for b in path.to_string_lossy().replace('\\', "/").trim_start_matches('/').bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn cuales_son() {
        let of = |n: &str| is_office(luna_core::mime::from_name(n));
        assert!(["a.docx", "a.docm", "a.dotx", "a.dotm", "a.doc", "a.dot", "a.ott", "a.fodt", "a.xlsx", "a.xlsm", "a.xlsb", "a.xls", "a.odt", "a.ods", "a.rtf"].iter().all(|n| of(n)));
        // Todas las presentaciones: de PowerPoint, de LibreOffice y del antiguo OpenOffice.
        assert!(["a.pptx", "a.pptm", "a.ppsx", "a.ppsm", "a.potx", "a.potm", "a.ppt", "a.pps", "a.odp", "a.otp", "a.fodp", "a.sxi", "a.sti"].iter().all(|n| of(n)));
        assert!(!["a.pdf", "a.zip", "a.txt", "a.epub", "a.pot", "a"].iter().any(|n| of(n)));
        assert_eq!(file_url(Path::new(r"C:\Mis cosas\año")), "file:///C:/Mis%20cosas/a%C3%B1o");
    }

    #[test]
    fn la_miniatura() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("carta.docx");
        let mut png = std::io::Cursor::new(Vec::new());
        RgbaImage::from_pixel(30, 40, image::Rgba([1, 2, 3, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let make = |name: &str| {
            let mut z = zip::ZipWriter::new(fs::File::create(&p).unwrap());
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(png.get_ref()).unwrap();
            z.finish().unwrap();
        };
        make("docProps/thumbnail.png");
        assert_eq!(thumbnail(&p).unwrap().dimensions(), (30, 40));
        make("otra/cosa.png");
        assert!(thumbnail(&p).is_none());
        fs::write(&p, "no es un zip").unwrap();
        assert!(thumbnail(&p).is_none());
    }

    /// Con un programa que hace como LibreOffice: deja un PDF donde se le dice.
    #[cfg(windows)]
    #[test]
    fn convertir_y_guardar() {
        let d = tempfile::tempdir().unwrap();
        let (doc, cache, runs) = (d.path().join("mi carta.docx"), d.path().join("caché"), d.path().join("veces.txt"));
        fs::write(&doc, "hola").unwrap();
        let fake = |name: &str, body: &str| {
            let p = d.path().join(name);
            fs::write(&p, format!("@echo off\r\n{body}\r\n")).unwrap();
            p
        };
        let good = fake("bueno.cmd", &format!("echo x>>\"{}\"\r\necho %%PDF>\"%~8\\mi carta.pdf\"", runs.display()));
        let task = Task::default();
        assert_eq!(cached(&doc, &cache), None);
        let pdf = convert_with(&good, &doc, &cache, &task, PATIENCE).unwrap();
        assert!(fs::read_to_string(&pdf).unwrap().starts_with("%PDF") && cached(&doc, &cache) == Some(pdf.clone()));
        // A la segunda, ya está hecho; si el documento cambia, otra vez.
        assert_eq!(convert_with(&good, &doc, &cache, &task, PATIENCE).unwrap(), pdf);
        assert_eq!(fs::read_to_string(&runs).unwrap().lines().count(), 1);
        fs::write(&doc, "hola otra vez").unwrap();
        assert_ne!(convert_with(&good, &doc, &cache, &task, PATIENCE).unwrap(), pdf);
        // No queda nada a medias.
        assert!(fs::read_dir(cache.join("office")).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with("convert")));

        luna_core::i18n::init("es");
        let doc = d.path().join("otra.docx");
        fs::write(&doc, "x").unwrap();
        let err = |exe: &Path, patience: u64| convert_with(exe, &doc, &cache, &task, Duration::from_millis(patience)).unwrap_err();
        assert_eq!(err(&fake("mudo.cmd", "exit /b 1"), 60_000), "LibreOffice no pudo abrirlo");
        assert_eq!(err(&fake("queja.cmd", "echo no me gusta 1>&2"), 60_000), "no me gusta");
        // Al que tarda se le corta, y a los que haya lanzado él.
        let late = d.path().join("tarde.txt");
        let slow = fake("lento.cmd", &format!("start /b cmd /c \"ping -n 3 127.0.0.1 >nul & echo x>{}\"\r\nping -n 9 127.0.0.1 >nul", late.display()));
        assert_eq!(err(&slow, 300), "LibreOffice tardó demasiado.");
        std::thread::sleep(Duration::from_millis(2500));
        assert!(!late.exists());
        // Si ya no hace falta, ni se empieza.
        task.cancel.cancel();
        assert!(convert_with(&good, &doc, &cache, &task, PATIENCE).is_err());
        assert_eq!(fs::read_to_string(&runs).unwrap().lines().count(), 2);
    }

    #[test]
    fn no_crece_sin_fin() {
        let d = tempfile::tempdir().unwrap();
        for (i, name) in ["c.pdf", "a.pdf", "b.pdf", "otro.txt"].iter().enumerate() {
            let f = fs::File::create(d.path().join(name)).unwrap();
            f.set_len(100).unwrap();
            f.set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000 + i as u64)).unwrap();
        }
        trim(d.path(), 250);
        let mut left: Vec<_> = fs::read_dir(d.path()).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["a.pdf", "b.pdf", "otro.txt"]);
    }
}
