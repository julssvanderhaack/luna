//! Comprimidos (ARC-*).
//!
//! - `.zip` y los que lo son por dentro (`.jar`, `.epub`, `.cbz`…) y los `.tar` de todas clases: se
//!   leen y se escriben dentro de Luna (crate `zip` y `tarball`).
//! - Los sueltos (`.gz`, `.xz`, `.bz2`, `.zst`): se descomprimen dentro de Luna.
//! - El resto (`.7z`, `.rar`, `.iso`, `.cab`, `.deb`…): con 7-Zip si está y, si no, con el `tar.exe`
//!   del sistema (bsdtar/libarchive, viene con Windows 10/11), que solo entiende los nombres que
//!   caben en la página de códigos de Windows.
//! - Nunca se usa una ruta interna para escribir sin comprobarla: las absolutas, con unidad o con
//!   `..` hacen que se rechace el comprimido entero (ARC-02, Windows).

use crate::exec;
use crate::links::{self, Left, Links};
use crate::tarball::{self, Metered, Packing};
use luna_core::bg::Task;
use luna_core::i18n::{tr, trf};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq)]
pub struct ArchiveEntry {
    /// Ruta dentro del comprimido, con `/`.
    pub path: String,
    /// Lo que ocupa sin comprimir; −1 si no se sabe.
    pub size: i64,
    pub is_dir: bool,
    /// Segundos Unix; 0 si no se sabe.
    pub mtime: i64,
    /// Hace falta la contraseña para sacarlo.
    pub encrypted: bool,
}

/// Lo que hay en un comprimido.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listing {
    pub entries: Vec<ArchiveEntry>,
    /// Hay más de lo que se ha pedido.
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    TarGz,
    TarXz,
    TarZst,
    SevenZ,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::TarGz => "tar.gz",
            Format::TarXz => "tar.xz",
            Format::TarZst => "tar.zst",
            Format::SevenZ => "7z",
        }
    }
}

/// Lo que ha salido de un comprimido.
#[derive(Debug, Clone, PartialEq)]
pub struct Extracted {
    /// La carpeta nueva (o el archivo, si era uno suelto comprimido).
    pub path: PathBuf,
    /// Cuántas cosas no se pueden guardar en Windows (enlaces que no se pueden recrear,
    /// dispositivos).
    pub skipped: usize,
    /// Cuántos enlaces han salido como una unión, un enlace duro o una copia.
    pub replaced: usize,
}

/// Tope de entradas al listar (ARC-03).
const MAX_ENTRIES: usize = 100_000;

/// Las extensiones que se conocen.
const ZIPS: &[&str] = &[".zip", ".jar", ".war", ".apk", ".xpi", ".cbz", ".epub", ".whl", ".nupkg", ".vsix"];
const TARS: &[&str] = &[".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tgz", ".txz", ".tbz2", ".tbz", ".tzst", ".tar", ".cbt"];
const OTHERS: &[&str] = &[".7z", ".rar", ".cb7", ".cbr", ".iso", ".cab", ".deb", ".rpm", ".cpio", ".lzh", ".lha", ".arj", ".wim", ".xar", ".dmg"];
const SINGLE: &[&str] = &[".gz", ".xz", ".bz2", ".zst"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Zip,
    /// `.tar` y sus variantes comprimidas.
    Tar,
    /// Con 7-Zip o con el `tar.exe` de Windows.
    Other,
    /// Un solo archivo comprimido.
    Single,
}

/// Qué clase de comprimido es, por su nombre, y cuánto mide su extensión.
fn kind(path: &Path) -> Option<(Kind, usize)> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    [(ZIPS, Kind::Zip), (TARS, Kind::Tar), (OTHERS, Kind::Other), (SINGLE, Kind::Single)]
        .into_iter()
        .find_map(|(list, k)| list.iter().find(|s| name.ends_with(*s)).map(|s| (k, s.len())))
}

// ---------------------------------------------------------------------------------------------
// Herramientas externas (se buscan una vez, WIN32-52)
// ---------------------------------------------------------------------------------------------

/// `tar.exe` del sistema (bsdtar). No se usa el `tar` de GNU/MSYS que pueda haber en el PATH:
/// no entiende las rutas de Windows igual ni lee 7z/rar.
fn tar_exe() -> Option<&'static Path> {
    static TAR: OnceLock<Option<PathBuf>> = OnceLock::new();
    TAR.get_or_init(|| {
        let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let p = root.join("System32").join("tar.exe");
        if !p.is_file() {
            return None;
        }
        // Debe ser bsdtar (libarchive).
        let mut c = exec::command(&p, false);
        c.arg("--version");
        let out = exec::capture(c, None, Some(std::time::Duration::from_secs(5)), None).ok()?;
        out.stdout_text().contains("bsdtar").then_some(p)
    })
    .as_deref()
}

/// `7z.exe` de 7-Zip (PATH o `%ProgramFiles%\7-Zip`).
fn sevenz_exe() -> Option<&'static Path> {
    static SZ: OnceLock<Option<PathBuf>> = OnceLock::new();
    SZ.get_or_init(|| {
        let dirs: Vec<PathBuf> = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"].iter().filter_map(|v| exec::env_dir(v, "7-Zip")).collect();
        exec::find_program("7z", &dirs, |_| false)
    })
    .as_deref()
}

/// Con qué se leen los que Luna no sabe leer sola.
#[derive(Clone, Copy)]
enum Tool {
    SevenZip(&'static Path),
    Tar(&'static Path),
}

fn tool() -> Result<Tool, String> {
    if let Some(p) = sevenz_exe() {
        return Ok(Tool::SevenZip(p));
    }
    tar_exe().map(Tool::Tar).ok_or_else(|| tr("No hay ningún programa para leer este comprimido."))
}

/// ¿Es un comprimido que se sabe leer?
pub fn is_archive(path: &Path) -> bool {
    match kind(path) {
        Some((Kind::Other, _)) => tool().is_ok(),
        k => k.is_some(),
    }
}

/// Formatos con los que se puede comprimir en este equipo.
pub fn formats() -> Vec<Format> {
    let mut v = vec![Format::Zip, Format::TarGz, Format::TarXz, Format::TarZst];
    if sevenz_exe().is_some() {
        v.push(Format::SevenZ);
    }
    v
}

// ---------------------------------------------------------------------------------------------
// Rutas internas
// ---------------------------------------------------------------------------------------------

/// Normaliza una ruta interna (ARC-02): `/` como separador; quita `./` y `/` iniciales y `/`
/// finales, repetidamente. Las `..` se conservan (se ven, pero nunca se escriben).
pub(crate) fn normalize(raw: &str) -> String {
    let mut s = raw.replace('\\', "/");
    loop {
        let before = s.len();
        while let Some(rest) = s.strip_prefix("./") {
            s = rest.to_string();
        }
        s = s.trim_start_matches('/').trim_end_matches('/').to_string();
        if s.len() == before {
            break;
        }
    }
    s
}

/// Nombres reservados de Windows.
fn reserved(stem: &str) -> bool {
    let up = stem.to_ascii_uppercase();
    matches!(up.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ((up.starts_with("COM") || up.starts_with("LPT")) && up.len() == 4 && up.as_bytes()[3].is_ascii_digit() && up.as_bytes()[3] != b'0')
}

/// Ruta relativa segura para escribir dentro de la carpeta de destino.
/// `Err` si la ruta es peligrosa (absoluta, con unidad o con `..`): entonces no se extrae nada.
/// Los caracteres que Windows no admite se cambian por `_`.
pub(crate) fn safe_relative(raw: &str) -> Result<Option<PathBuf>, String> {
    let s = raw.replace('\\', "/");
    if s.starts_with('/') || s.starts_with("//") {
        return Err(raw.to_string());
    }
    let b = s.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        return Err(raw.to_string());
    }
    let mut out = PathBuf::new();
    for comp in s.split('/') {
        match comp {
            "" | "." => continue,
            ".." => return Err(raw.to_string()),
            _ => {}
        }
        out.push(safe_name(comp));
    }
    Ok(if out.as_os_str().is_empty() { None } else { Some(out) })
}

/// Un nombre de una ruta, como se puede guardar en Windows.
pub(crate) fn safe_name(comp: &str) -> String {
    let mut c: String = comp
        .chars()
        .map(|ch| if (ch as u32) < 32 || "<>:\"|?*".contains(ch) { '_' } else { ch })
        .collect();
    // Windows quita los puntos y espacios finales: se cambian para no perder el nombre.
    let keep = c.trim_end_matches(['.', ' ']).len();
    if keep < c.len() {
        c = format!("{}{}", &c[..keep], "_".repeat(c.len() - keep));
    }
    let stem = c.split('.').next().unwrap_or("");
    if reserved(stem.trim_end()) {
        c.insert(0, '_');
    }
    c
}

/// El nombre de lo que sale: el del comprimido sin su extensión (ARC-22).
fn out_name(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = kind(path).map_or(0, |k| k.1);
    let base = name[..name.len() - ext].trim().trim_end_matches('.').to_string();
    if base.is_empty() { tr("archivo") } else { base }
}

// ---------------------------------------------------------------------------------------------
// Escribir lo que se saca
// ---------------------------------------------------------------------------------------------

/// Una carpeta en la que se van dejando las cosas que salen de un comprimido.
pub(crate) struct Out<'a> {
    dest: &'a Path,
    buf: Vec<u8>,
}

impl<'a> Out<'a> {
    pub fn new(dest: &'a Path) -> Out<'a> {
        Out { dest, buf: vec![0u8; 64 * 1024] }
    }

    pub fn dir(&self, rel: &Path) -> Result<(), String> {
        fs::create_dir_all(luna_platform::long_path(&self.dest.join(rel))).map_err(|e| luna_platform::io_error_text(&e))
    }

    /// Guarda en `rel` lo que da `data`, con su fecha; si ya hay otro con ese nombre (dos que en
    /// Windows se llaman igual), con un nombre que no se repita. Devuelve dónde ha quedado.
    pub fn file(&mut self, rel: &Path, data: &mut dyn Read, mtime: i64, task: &Task) -> Result<PathBuf, String> {
        let fail = |e: std::io::Error| {
            let text = tarball::why(task, &e);
            if task.is_cancelled() { text } else { format!("{}: {text}", rel.display()) }
        };
        let long = self.room(rel).map_err(fail)?;
        let mut out = fs::OpenOptions::new().write(true).create_new(true).open(&long).map_err(fail)?;
        loop {
            if task.is_cancelled() {
                return Err(cancelled());
            }
            let n = data.read(&mut self.buf).map_err(fail)?;
            if n == 0 {
                break;
            }
            out.write_all(&self.buf[..n]).map_err(fail)?;
        }
        if mtime > 0 {
            let _ = out.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(mtime as u64));
        }
        Ok(long)
    }

    /// Deja en `rel` otro nombre del archivo `from` (un enlace duro). Devuelve dónde ha quedado, o
    /// nada si el disco no sabe de eso.
    pub fn hard_link(&mut self, rel: &Path, from: &Path) -> Option<PathBuf> {
        let long = self.room(rel).ok()?;
        fs::hard_link(from, &long).is_ok().then_some(long)
    }

    /// El sitio de `rel`, con sus carpetas hechas y sin pisar nada.
    fn room(&self, rel: &Path) -> std::io::Result<PathBuf> {
        let target = self.dest.join(rel);
        let parent = target.parent().unwrap_or(self.dest).to_path_buf();
        fs::create_dir_all(luna_platform::long_path(&parent))?;
        let long = luna_platform::long_path(&target);
        if !long.exists() {
            return Ok(long);
        }
        let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(luna_platform::long_path(&parent.join(luna_core::names::unique_name(&parent, &name))))
    }
}

pub(crate) fn cancelled() -> String {
    tr("Cancelado.")
}

pub(crate) fn dangerous(p: &str) -> String {
    trf("El comprimido tiene rutas peligrosas («%1»): no se extrae nada.", &[p])
}

/// ¿Ese error es porque falta la contraseña?
pub fn is_locked(error: &str) -> bool {
    error == locked()
}

fn locked() -> String {
    tr("Está cifrado: hace falta la contraseña.")
}

/// La marca de «descargado de Internet» que Windows pone a los archivos: lo que sale de un
/// comprimido que la lleva también la lleva, para que Windows avise antes de ejecutarlo.
fn web_mark(path: &Path) -> Option<Vec<u8>> {
    fs::read(stream_path(&luna_platform::long_path(path))).ok().filter(|b| !b.is_empty() && b.len() < 64 * 1024)
}

fn stream_path(path: &Path) -> std::ffi::OsString {
    let mut s = path.as_os_str().to_os_string();
    s.push(":Zone.Identifier");
    s
}

/// Pone la marca a un archivo, o a todos los de una carpeta.
fn set_web_mark(path: &Path, mark: &[u8]) {
    let Ok(meta) = fs::symlink_metadata(path) else { return };
    if meta.is_dir() {
        for e in fs::read_dir(path).into_iter().flatten().flatten() {
            set_web_mark(&e.path(), mark);
        }
    } else if meta.is_file() && fs::write(stream_path(path), mark).is_ok() {
        // Escribir la marca cambia la fecha del archivo.
        if let (Ok(t), Ok(f)) = (meta.modified(), fs::OpenOptions::new().write(true).open(path)) {
            let _ = f.set_modified(t);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Listar
// ---------------------------------------------------------------------------------------------

/// Contenido sin extraer; como mucho, `max` entradas (ARC-03).
pub fn list(path: &Path, max: usize, task: &Task) -> Result<Listing, String> {
    let max = max.min(MAX_ENTRIES);
    match kind(path) {
        Some((Kind::Zip, _)) => list_zip(path, max, task),
        Some((Kind::Tar, _)) => list_tar(path, max, task),
        Some((Kind::Other, _)) => list_external(tool()?, path, max, task),
        Some((Kind::Single, _)) => {
            let entry = ArchiveEntry { path: out_name(path), size: single_size(path), is_dir: false, mtime: single_time(path), encrypted: false };
            Ok(Listing { entries: vec![entry], truncated: false })
        }
        None => Err(tr("No es un comprimido conocido.")),
    }
}

/// Lo que ocupará un `.gz`: lo dice al final (hasta 4 GiB). Los demás no lo dicen.
fn single_size(path: &Path) -> i64 {
    use std::io::{Seek, SeekFrom};
    let read = || -> std::io::Result<i64> {
        let mut f = fs::File::open(path)?;
        let packed = f.seek(SeekFrom::End(0))?;
        f.seek(SeekFrom::End(-4))?;
        let mut b = [0; 4];
        f.read_exact(&mut b)?;
        let size = u32::from_le_bytes(b) as i64;
        // Si sale más pequeño que comprimido, es que pasa de 4 GiB (o que hay varios seguidos).
        Ok(if size + 64 < packed as i64 { -1 } else { size })
    };
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gz")) { read().unwrap_or(-1) } else { -1 }
}

/// Uno suelto tiene la fecha de su comprimido.
fn single_time(path: &Path) -> i64 {
    let time = fs::metadata(path).and_then(|m| m.modified()).ok();
    time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
}

fn zip_time(dt: Option<zip::DateTime>) -> i64 {
    use chrono::TimeZone;
    dt.and_then(|d| chrono::NaiveDateTime::try_from(d).ok())
        .and_then(|n| chrono::Local.from_local_datetime(&n).earliest())
        .map(|t| t.timestamp())
        .unwrap_or(0)
}

type Zip = zip::ZipArchive<std::io::BufReader<fs::File>>;

fn open_zip(path: &Path) -> Result<Zip, String> {
    let f = fs::File::open(luna_platform::long_path(path)).map_err(|e| luna_platform::io_error_text(&e))?;
    zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| zip_error(&e))
}

fn zip_error(e: &zip::result::ZipError) -> String {
    match e {
        zip::result::ZipError::Io(e) => luna_platform::io_error_text(e),
        zip::result::ZipError::InvalidArchive(_) => tr("El archivo está dañado o no es un comprimido."),
        e => e.to_string(),
    }
}

/// El nombre de un elemento de un zip: en UTF-8 o, si no, en la página de códigos de MS-DOS, que
/// es en la que lo guardan los programas antiguos.
fn zip_name(raw: &[u8]) -> String {
    std::str::from_utf8(raw).map(str::to_string).unwrap_or_else(|_| luna_platform::decode_oem(raw))
}

fn list_zip(path: &Path, max: usize, task: &Task) -> Result<Listing, String> {
    let mut z = open_zip(path)?;
    let mut out = Listing { entries: Vec::new(), truncated: z.len() > max };
    for i in 0..z.len().min(max) {
        if task.is_cancelled() {
            return Err(cancelled());
        }
        // ARC-04: un error a mitad conserva lo leído.
        let Ok(f) = z.by_index_raw(i) else {
            if out.entries.is_empty() {
                return Err(tr("No se puede leer el contenido."));
            }
            break;
        };
        let p = normalize(&zip_name(f.name_raw()));
        if p.is_empty() || p == "." {
            continue;
        }
        out.entries.push(ArchiveEntry { path: p, size: f.size() as i64, is_dir: f.is_dir(), mtime: zip_time(f.last_modified()), encrypted: f.encrypted() });
    }
    Ok(out)
}

fn open_tar<'a>(path: &Path, task: &'a Task) -> Result<Metered<'a, std::io::BufReader<fs::File>>, String> {
    let f = fs::File::open(luna_platform::long_path(path)).map_err(|e| luna_platform::io_error_text(&e))?;
    task.set_total(f.metadata().map_or(0, |m| m.len()));
    Ok(Metered { inner: std::io::BufReader::with_capacity(256 * 1024, f), task, quiet: false })
}

fn list_tar(path: &Path, max: usize, task: &Task) -> Result<Listing, String> {
    let mut out = Listing::default();
    let res = tarball::each(open_tar(path, task)?, task, |m, _| {
        let p = normalize(&m.raw);
        if p.is_empty() || p == "." {
            return Ok(true);
        }
        if out.entries.len() == max {
            out.truncated = true;
            return Ok(false);
        }
        out.entries.push(ArchiveEntry { path: p, size: m.size as i64, is_dir: matches!(m.what, tarball::What::Dir), mtime: m.mtime, encrypted: false });
        Ok(true)
    });
    match res {
        // ARC-04: un error a mitad conserva lo leído.
        Err(e) if out.entries.is_empty() || task.is_cancelled() => Err(e),
        _ => Ok(out),
    }
}

/// Lo que dice el programa que hay en el comprimido.
fn list_external(tool: Tool, path: &Path, max: usize, task: &Task) -> Result<Listing, String> {
    let (c, seven) = match tool {
        // `-p` vacío: si hace falta la contraseña, falla en vez de pedirla.
        Tool::SevenZip(exe) => {
            let mut c = exec::command(exe, true);
            c.args(["l", "-slt", "-ba", "-sccUTF-8", "-p", "--"]).arg(path);
            (c, true)
        }
        // bsdtar escribe en la página de códigos ANSI con escapes `\ooo` y la fecha con los meses
        // del idioma del sistema: se decodifica lo mejor posible (fecha 0 si no se entiende).
        Tool::Tar(exe) => {
            let mut c = exec::command(exe, true);
            c.arg("-tvf").arg(path);
            (c, false)
        }
    };
    let out = exec::capture(c, None, None, Some(&task.cancel)).map_err(|e| e.to_string())?;
    if task.is_cancelled() {
        return Err(cancelled());
    }
    let mut entries = if seven { parse_7z_slt(&out.stdout_text()) } else { parse_tar_tv(&decode_bsdtar(&out.stdout)) };
    if entries.is_empty() && !out.ok() {
        return Err(error_text(&out));
    }
    let truncated = entries.len() > max;
    entries.truncate(max);
    Ok(Listing { entries, truncated })
}

/// `7z l -slt`: bloques `Clave = valor` separados por líneas vacías.
pub(crate) fn parse_7z_slt(text: &str) -> Vec<ArchiveEntry> {
    let mut out: Vec<ArchiveEntry> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let Some((k, v)) = line.split_once(" = ").or_else(|| line.strip_suffix(" =").map(|k| (k, ""))) else {
            continue;
        };
        if k == "Path" {
            if out.len() > MAX_ENTRIES {
                break;
            }
            out.push(ArchiveEntry { path: normalize(v), size: -1, is_dir: false, mtime: 0, encrypted: false });
            continue;
        }
        let Some(e) = out.last_mut() else { continue };
        let v = v.trim();
        match k {
            "Size" => e.size = v.parse().unwrap_or(-1),
            "Folder" => e.is_dir |= v == "+",
            "Attributes" => e.is_dir |= v.starts_with('D'),
            "Encrypted" => e.encrypted = v == "+",
            "Modified" => e.mtime = parse_local_time(v),
            _ => {}
        }
    }
    out.retain(|e| !e.path.is_empty() && e.path != ".");
    out
}

fn parse_local_time(s: &str) -> i64 {
    use chrono::TimeZone;
    let s = s.split('.').next().unwrap_or(s);
    chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S")
        .ok()
        .and_then(|n| chrono::Local.from_local_datetime(&n).earliest())
        .map(|t| t.timestamp())
        .unwrap_or(0)
}

/// Un texto en la página de códigos de Windows en español (Windows-1252).
pub(crate) fn latin(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    let char_of = |b: u8| if (0x80..=0x9f).contains(&b) { HIGH[(b - 0x80) as usize] } else { b as char };
    bytes.iter().map(|b| char_of(*b)).collect()
}

/// Decodifica la salida de bsdtar: escapes octales `\ooo` y `\\`, y Windows-1252.
pub(crate) fn decode_bsdtar(bytes: &[u8]) -> String {
    let mut raw = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 4 <= bytes.len() && bytes[i + 1..i + 4].iter().all(|b| (b'0'..=b'7').contains(b)) {
            let v = (bytes[i + 1] - b'0') as u32 * 64 + (bytes[i + 2] - b'0') as u32 * 8 + (bytes[i + 3] - b'0') as u32;
            raw.push(v as u8);
            i += 4;
        } else if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'\\') {
            raw.push(b'\\');
            i += 2;
        } else {
            raw.push(bytes[i]);
            i += 1;
        }
    }
    std::str::from_utf8(&raw).map(str::to_string).unwrap_or_else(|_| latin(&raw))
}

fn month_number(tok: &str) -> Option<u32> {
    let t: String = tok.trim_end_matches('.').to_lowercase().chars().take(3).collect();
    let names = [
        ["jan", "ene"],
        ["feb", "feb"],
        ["mar", "mar"],
        ["apr", "abr"],
        ["may", "may"],
        ["jun", "jun"],
        ["jul", "jul"],
        ["aug", "ago"],
        ["sep", "sep"],
        ["oct", "oct"],
        ["nov", "nov"],
        ["dec", "dic"],
    ];
    names.iter().position(|n| n.contains(&t.as_str())).map(|i| i as u32 + 1)
}

/// Líneas tipo `ls -l`: `modo enlaces uid gid tamaño MES DÍA HORA|AÑO nombre`.
pub(crate) fn parse_tar_tv(text: &str) -> Vec<ArchiveEntry> {
    use chrono::{Datelike, TimeZone};
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let mut rest = line;
        let mut fields = Vec::with_capacity(8);
        for _ in 0..8 {
            let r = rest.trim_start();
            let end = r.find(' ').unwrap_or(r.len());
            fields.push(&r[..end]);
            rest = &r[end..];
        }
        if fields.len() < 8 || fields[0].len() < 10 {
            continue;
        }
        let mut name = rest.strip_prefix(' ').unwrap_or(rest).to_string();
        if let Some(i) = name.find(" -> ") {
            name.truncate(i);
        } else if let Some(i) = name.find(" link to ") {
            name.truncate(i);
        }
        let is_dir = fields[0].starts_with('d') || name.ends_with('/');
        let p = normalize(&name);
        if p.is_empty() || p == "." {
            continue;
        }
        let size = fields[4].parse().unwrap_or(-1);
        let mtime = (|| {
            let month = month_number(fields[5])?;
            let day: u32 = fields[6].parse().ok()?;
            let now = chrono::Local::now();
            let (year, h, m) = if let Some((h, m)) = fields[7].split_once(':') {
                let mut y = now.year();
                // Sin año: los últimos 6 meses; si saliera futuro, es del año anterior.
                if month > now.month() + 1 {
                    y -= 1;
                }
                (y, h.parse().ok()?, m.parse().ok()?)
            } else {
                (fields[7].parse().ok()?, 0, 0)
            };
            let n = chrono::NaiveDate::from_ymd_opt(year, month, day)?.and_hms_opt(h, m, 0)?;
            chrono::Local.from_local_datetime(&n).earliest().map(|t| t.timestamp())
        })()
        .unwrap_or(0);
        out.push(ArchiveEntry { path: p, size, is_dir, mtime, encrypted: false });
        if out.len() > MAX_ENTRIES {
            break;
        }
    }
    out
}

/// Por qué ha fallado un programa, según lo último que ha dicho.
fn error_text(out: &exec::Captured) -> String {
    let err = exec::last_lines(&decode_bsdtar(&out.stderr), 6);
    let text = if err.is_empty() { exec::last_lines(&out.stdout_text(), 6) } else { err };
    let low = text.to_lowercase();
    if low.contains("password") || low.contains("encrypt") { locked() } else { text }
}

// ---------------------------------------------------------------------------------------------
// Extraer
// ---------------------------------------------------------------------------------------------

/// Extrae en una carpeta nueva junto al comprimido (nombre sin repetir). Si algo falla, no queda
/// nada a medias.
pub fn extract(path: &Path, task: &Task) -> Result<Extracted, String> {
    let parent = path.parent().ok_or_else(|| tr("No es un comprimido conocido."))?;
    extract_into(path, parent, task)
}

/// Como [`extract`], pero la carpeta nueva se crea dentro de `parent`.
pub fn extract_into(path: &Path, parent: &Path, task: &Task) -> Result<Extracted, String> {
    let (k, _) = kind(path).ok_or_else(|| tr("No es un comprimido conocido."))?;
    let name = out_name(path);
    let (at, res) = if k == Kind::Single {
        // Uno suelto: sale el archivo, sin carpeta.
        let at = parent.join(luna_core::names::unique_name(parent, &name));
        let res = open_tar(path, task).and_then(|r| {
            let mut r = tarball::decoder(r).map_err(|e| tarball::why(task, &e))?;
            Out::new(parent).file(Path::new(at.file_name().unwrap_or_default()), &mut r, single_time(path), task).map(|_| Left::default())
        });
        (at, res)
    } else {
        let dest = create_unique_dir(parent, &name)?;
        let res = match k {
            Kind::Zip => extract_zip(path, &dest, task),
            Kind::Tar => open_tar(path, task).and_then(|r| tarball::unpack(r, &dest, task)),
            _ => extract_external(path, &dest, task),
        };
        (dest, res)
    };
    let long = luna_platform::long_path(&at);
    match res {
        Ok(left) => {
            if let Some(m) = web_mark(path) {
                set_web_mark(&long, &m);
            }
            Ok(Extracted { path: at, skipped: left.skipped, replaced: left.replaced })
        }
        Err(e) => {
            // Lo creado es solo nuestro: no se deja una extracción a medias.
            let _ = if k == Kind::Single { fs::remove_file(&long) } else { fs::remove_dir_all(&long) };
            Err(e)
        }
    }
}

fn create_unique_dir(parent: &Path, base: &str) -> Result<PathBuf, String> {
    let mut last = String::new();
    for _ in 0..5 {
        let name = luna_core::names::unique_name(parent, base);
        let p = parent.join(&name);
        match fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => last = luna_platform::io_error_text(&e),
        }
        if !last.is_empty() {
            break;
        }
    }
    Err(if last.is_empty() { tr("No se pudo crear la carpeta de destino.") } else { last })
}

fn extract_zip(path: &Path, dest: &Path, task: &Task) -> Result<Left, String> {
    let mut z = open_zip(path)?;
    // Primera pasada: comprobar todas las rutas antes de escribir nada.
    let mut plan = Vec::with_capacity(z.len());
    let (mut total, mut linked) = (0, Vec::new());
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(|e| zip_error(&e))?;
        let rel = safe_relative(&zip_name(f.name_raw())).map_err(|p| dangerous(&p))?;
        if f.encrypted() {
            return Err(locked());
        }
        let Some(rel) = rel else { continue };
        // Los enlaces, al final, cuando ya está aquello a lo que llevan.
        if f.is_symlink() {
            linked.push((i, rel));
            continue;
        }
        total += f.size();
        plan.push((i, rel, f.is_dir(), zip_time(f.last_modified())));
    }
    task.set_total(total);
    let mut out = Out::new(dest);
    for (i, rel, is_dir, mtime) in plan {
        if task.is_cancelled() {
            return Err(cancelled());
        }
        if is_dir {
            out.dir(&rel)?;
            continue;
        }
        match z.by_index(i) {
            Ok(f) => {
                out.file(&rel, &mut Metered { inner: f, task, quiet: false }, mtime, task)?;
            }
            // Comprimido de alguna forma rara: lo hace el programa que haya, desde el principio.
            Err(zip::result::ZipError::UnsupportedArchive(_)) if tool().is_ok() => {
                for e in fs::read_dir(luna_platform::long_path(dest)).into_iter().flatten().flatten() {
                    let dir = e.file_type().is_ok_and(|t| t.is_dir());
                    let _ = if dir { fs::remove_dir_all(e.path()) } else { fs::remove_file(e.path()) };
                }
                return extract_external(path, dest, task);
            }
            Err(e) => return Err(zip_error(&e)),
        }
    }
    // Lo que dice un enlace en un zip es su contenido.
    let mut links = Links::default();
    for (i, rel) in linked {
        let mut target = String::new();
        z.by_index(i).map_err(|e| zip_error(&e))?.take(4096).read_to_string(&mut target).map_err(|e| tarball::why(task, &e))?;
        links.add(&rel, &target);
    }
    Ok(links.create(dest, &luna_platform::symlink))
}

fn extract_external(path: &Path, dest: &Path, task: &Task) -> Result<Left, String> {
    // Se lista antes para rechazar rutas peligrosas (bsdtar y 7-Zip también se protegen,
    // pero no se confía solo en ellos).
    let tool = tool()?;
    for e in &list_external(tool, path, MAX_ENTRIES, task)?.entries {
        safe_relative(&e.path).map_err(|p| dangerous(&p))?;
    }
    let mut c;
    match tool {
        Tool::SevenZip(exe) => {
            c = exec::command(exe, true);
            let mut o = std::ffi::OsString::from("-o");
            o.push(dest.as_os_str());
            c.args(["x", "-y", "-bso0", "-bsp1", "-sccUTF-8", "-p"]).arg(o).arg("--").arg(path);
        }
        Tool::Tar(exe) => {
            c = exec::command(exe, true);
            c.current_dir(dest).arg("-xf").arg(path);
        }
    }
    run_tool(c, task, &tr("Error al extraer"))?;
    // Los enlaces los ha creado el otro programa: ninguno puede salirse de la carpeta.
    Ok(Left { skipped: links::prune(dest), replaced: 0 })
}

/// Ejecuta el programa hasta el final, o hasta que se cancele. 7-Zip va diciendo el porcentaje.
fn run_tool(c: std::process::Command, task: &Task, failed: &str) -> Result<(), String> {
    task.set_total(0);
    let progress = task.clone();
    let out = exec::capture_live(c, &task.cancel, move |chunk| {
        if let Some(n) = last_percent(chunk) {
            if progress.progress().1 == 0 {
                progress.set_total(100);
            }
            progress.set_done(n);
        }
    })
    .map_err(|e| e.to_string())?;
    if out.status.is_none() || task.is_cancelled() {
        return Err(cancelled());
    }
    if !out.ok() {
        let t = error_text(&out);
        return Err(if t.is_empty() { failed.to_string() } else { t });
    }
    Ok(())
}

/// El último «N%» de un trozo de la salida de 7-Zip.
fn last_percent(chunk: &[u8]) -> Option<u64> {
    let end = chunk.iter().rposition(|b| *b == b'%')?;
    let start = chunk[..end].iter().rposition(|b| !b.is_ascii_digit()).map_or(0, |i| i + 1);
    std::str::from_utf8(&chunk[start..end]).ok()?.parse().ok().filter(|n| *n <= 100)
}

// ---------------------------------------------------------------------------------------------
// Un solo elemento (ARC-05…08)
// ---------------------------------------------------------------------------------------------

/// Saca el elemento `inner` a una carpeta privada de la caché de Luna, para abrirlo. Devuelve el
/// archivo. La carpeta no se borra al terminar (la está leyendo quien lo abre), sino al día
/// siguiente, la próxima vez que se saque algo.
pub fn extract_member(path: &Path, inner: &str, cache: &Path, task: &Task) -> Result<PathBuf, String> {
    let dir = private_dir(cache).map_err(|_| tr("no hay sitio para la copia temporal"))?;
    let name = inner.rsplit('/').next().unwrap_or("");
    let rel = safe_relative(name).ok().flatten().unwrap_or_else(|| PathBuf::from(tr("archivo")));
    let mut out = Out::new(&dir);
    match with_member(path, inner, task, |data, mtime| out.file(&rel, data, mtime, task)) {
        Ok(p) => {
            if let Some(m) = web_mark(path) {
                set_web_mark(&p, &m);
            }
            Ok(dir.join(rel))
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

/// Lee el elemento `inner` en memoria, si no pasa de `max` bytes (ARC-06).
pub fn read_member(path: &Path, inner: &str, max: usize, task: &Task) -> Option<Vec<u8>> {
    let read = |data: &mut dyn Read, _: i64| {
        let mut v = Vec::new();
        data.take(max as u64 + 1).read_to_end(&mut v).map_err(|e| e.to_string())?;
        if v.len() > max { Err(String::new()) } else { Ok(v) }
    };
    with_member(path, inner, task, read).ok()
}

/// Busca la primera entrada que se llama `inner` y le da a `f` su contenido y su fecha.
fn with_member<T>(path: &Path, inner: &str, task: &Task, f: impl FnOnce(&mut dyn Read, i64) -> Result<T, String>) -> Result<T, String> {
    let missing = || tr("No está en el comprimido.");
    match kind(path).map(|k| k.0) {
        Some(Kind::Zip) => {
            let mut z = open_zip(path)?;
            let mut at = None;
            for i in 0..z.len() {
                let e = z.by_index_raw(i).map_err(|e| zip_error(&e))?;
                if !e.is_dir() && normalize(&zip_name(e.name_raw())) == inner {
                    if e.encrypted() {
                        return Err(locked());
                    }
                    task.set_total(e.size());
                    at = Some((i, zip_time(e.last_modified())));
                    break;
                }
            }
            let (i, mtime) = at.ok_or_else(missing)?;
            let e = z.by_index(i).map_err(|e| zip_error(&e))?;
            let got = f(&mut Metered { inner: e, task, quiet: false }, mtime);
            got
        }
        Some(Kind::Tar) => {
            let (mut f, mut out) = (Some(f), None);
            let res = tarball::each(open_tar(path, task)?, task, |m, data| {
                if !matches!(m.what, tarball::What::File) || normalize(&m.raw) != inner {
                    return Ok(true);
                }
                if let Some(f) = f.take() {
                    out = Some(f(data, m.mtime));
                }
                Ok(false)
            });
            match out {
                Some(r) => r,
                None => res.and_then(|()| Err(missing())),
            }
        }
        Some(Kind::Single) => {
            let mut r = tarball::decoder(open_tar(path, task)?).map_err(|e| tarball::why(task, &e))?;
            f(&mut r, single_time(path))
        }
        Some(Kind::Other) => {
            let mut c;
            match tool()? {
                Tool::SevenZip(exe) => {
                    c = exec::command(exe, false);
                    c.args(["e", "-so", "-spd", "-bd", "-sccUTF-8", "-p", "--"]).arg(path).arg(inner.replace('/', "\\"));
                }
                Tool::Tar(exe) => {
                    // Los comodines, entre corchetes: aquí son parte del nombre.
                    let exact: String = inner.chars().map(|c| if "[*?".contains(c) { format!("[{c}]") } else { c.to_string() }).collect();
                    c = exec::command(exe, false);
                    c.arg("-xOqf").arg(path).arg("--").arg(exact);
                }
            }
            let count = task.child();
            let (res, done) = exec::stream(c, &task.cancel, |out| f(&mut Metered { inner: out, task: &count, quiet: false }, 0)).map_err(|e| e.to_string())?;
            if task.is_cancelled() {
                return Err(cancelled());
            }
            if !done.ok() {
                let t = error_text(&done);
                return Err(if t.is_empty() { missing() } else { t });
            }
            // 7-Zip no avisa si no está: no sale nada, como si estuviera vacío.
            if count.progress().0 == 0 && !list(path, MAX_ENTRIES, task)?.entries.iter().any(|e| e.path == inner) {
                return Err(missing());
            }
            res
        }
        None => Err(tr("No es un comprimido conocido.")),
    }
}

/// Una carpeta nueva en `<caché>\members`; de paso se borran las de hace más de un día (ARC-07).
fn private_dir(cache: &Path) -> std::io::Result<PathBuf> {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    let root = cache.join("members");
    fs::create_dir_all(&root)?;
    for e in fs::read_dir(&root)?.flatten() {
        let age = e.metadata().ok().filter(|m| m.is_dir()).and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok());
        if age.is_some_and(|a| a > Duration::from_secs(86_400)) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    for i in 0..100u128 {
        let dir = root.join(format!("{:x}-{:x}", std::process::id(), seed + i));
        match fs::create_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            r => return r.map(|()| dir),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

// ---------------------------------------------------------------------------------------------
// Comprimir
// ---------------------------------------------------------------------------------------------

/// El nombre de un comprimido con `paths` dentro, sin la extensión (ARC-20): el suyo si es uno, y
/// si no el de la carpeta.
pub fn suggested_name(paths: &[PathBuf]) -> String {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let base = match paths {
        [one] if one.is_dir() => name(one),
        [one] => {
            let n = name(one);
            match n.rfind('.') {
                Some(i) if i > 0 => n[..i].to_string(),
                _ => n,
            }
        }
        _ => paths.first().and_then(|p| p.parent()).map(name).unwrap_or_default(),
    };
    if base.trim().is_empty() { tr("archivo") } else { base }
}

/// La carpeta en la que están todos; error si no es la misma.
pub(crate) fn common_parent(paths: &[PathBuf]) -> Result<PathBuf, String> {
    let parent = paths.first().and_then(|p| p.parent()).ok_or_else(|| tr("No hay nada que comprimir."))?;
    let key = luna_core::places::path_key(parent);
    if paths.iter().any(|p| p.parent().map(luna_core::places::path_key).as_deref() != Some(key.as_str())) {
        return Err(tr("Los elementos deben estar en la misma carpeta."));
    }
    Ok(parent.to_path_buf())
}

/// Algo corto y distinto para cada texto, para los nombres temporales.
fn short_hash(s: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// Comprime `paths` (todos de la misma carpeta) en `dest`.
///
/// Un enlace a algo que también va dentro se guarda como enlace. Devuelve cuántos se han quedado
/// fuera: los que llevan a una carpeta de otro sitio o a nada.
///
/// Nunca sobrescribe: si `dest` ya existe da error. Se escribe en un temporal junto a `dest` y se
/// renombra al final, así un fallo o una cancelación no dejan un comprimido a medias.
pub fn compress(paths: &[PathBuf], dest: &Path, format: Format, task: &Task) -> Result<usize, String> {
    let parent = common_parent(paths)?;
    if dest.exists() {
        return Err(trf("Ya existe «%1».", &[&dest.file_name().unwrap_or_default().to_string_lossy()]));
    }
    let dest_dir = dest.parent().ok_or_else(|| tr("Destino no válido."))?;
    // El temporal conserva la extensión: 7-Zip elige el formato por ella.
    let tmp = dest_dir.join(format!(".luna-{}-{:x}.{}", std::process::id(), short_hash(&dest.to_string_lossy()), format.extension()));
    let _ = fs::remove_file(&tmp);
    let packed = |p: Packing| -> Result<usize, String> {
        task.set_total(tarball::measure(paths, &parent, task)?);
        let mut left = 0;
        tarball::encode(p, create(&tmp)?, |w| tarball::pack(paths, &parent, Some(&tmp), w, task).map(|n| left = n))?;
        Ok(left)
    };
    let res = match format {
        Format::Zip => compress_zip(paths, &parent, &tmp, task),
        Format::SevenZ => compress_7z(paths, &parent, &tmp, task).map(|()| 0),
        Format::TarGz => packed(Packing::Gz),
        Format::TarXz => packed(Packing::Xz),
        Format::TarZst => packed(Packing::Zst),
    };
    let res = res.and_then(|left| luna_platform::rename_noreplace(&tmp, dest).map(|()| left).map_err(|e| luna_platform::io_error_text(&e)));
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

fn create(tmp: &Path) -> Result<std::io::BufWriter<fs::File>, String> {
    let f = fs::OpenOptions::new().write(true).create_new(true).open(luna_platform::long_path(tmp)).map_err(|e| luna_platform::io_error_text(&e))?;
    Ok(std::io::BufWriter::with_capacity(256 * 1024, f))
}

fn compress_7z(paths: &[PathBuf], parent: &Path, tmp: &Path, task: &Task) -> Result<(), String> {
    let exe = sevenz_exe().ok_or_else(|| tr("Falta 7-Zip para este formato."))?;
    // Los nombres, en un archivo: en la orden no caben miles.
    let names: String = paths.iter().filter_map(|p| p.file_name()).map(|n| format!("{}\r\n", n.to_string_lossy())).collect();
    let list = std::env::temp_dir().join(format!("luna-7z-{}-{:x}.txt", std::process::id(), short_hash(&tmp.to_string_lossy())));
    fs::write(&list, names).map_err(|e| luna_platform::io_error_text(&e))?;
    let mut at = std::ffi::OsString::from("@");
    at.push(&list);
    let mut c = exec::command(exe, true);
    c.current_dir(parent).args(["a", "-t7z", "-bso0", "-bsp1", "-sccUTF-8", "-scsUTF-8", "-spd"]).arg(tmp).arg(at);
    let res = run_tool(c, task, &tr("Error al comprimir"));
    let _ = fs::remove_file(&list);
    res
}

fn to_zip_time(t: std::time::SystemTime) -> zip::DateTime {
    let local: chrono::DateTime<chrono::Local> = t.into();
    zip::DateTime::try_from(local.naive_local()).unwrap_or_default()
}

fn compress_zip(paths: &[PathBuf], parent: &Path, tmp: &Path, task: &Task) -> Result<usize, String> {
    use zip::write::SimpleFileOptions;
    task.set_total(tarball::measure(paths, parent, task)?);
    let mut w = zip::ZipWriter::new(create(tmp)?);
    let mut buf = vec![0u8; 64 * 1024];
    let left = tarball::walk(paths, parent, Some(tmp), task, |item| {
        let name = item.name;
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(to_zip_time(item.modified));
        if let Some(to) = &item.link {
            return w.add_symlink(name, to.as_str(), opts).map_err(|e| zip_error(&e));
        }
        let Some(size) = item.size else { return w.add_directory(format!("{name}/"), opts).map_err(|e| zip_error(&e)) };
        let fail = |e: std::io::Error| if task.is_cancelled() { cancelled() } else { format!("{name}: {}", luna_platform::io_error_text(&e)) };
        let mut src = Metered { inner: fs::File::open(&item.path).map_err(fail)?, task, quiet: false };
        w.start_file(name.clone(), opts.large_file(size >= 0xFFFF_FFFF)).map_err(|e| zip_error(&e))?;
        loop {
            let n = src.read(&mut buf).map_err(fail)?;
            if n == 0 {
                return Ok(());
            }
            w.write_all(&buf[..n]).map_err(|e| luna_platform::io_error_text(&e))?;
        }
    })?;
    let mut inner = w.finish().map_err(|e| zip_error(&e))?;
    inner.flush().map_err(|e| luna_platform::io_error_text(&e))?;
    Ok(left)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    fn go() -> Task {
        Task::default()
    }

    #[test]
    fn por_la_extension() {
        assert!(is_archive(Path::new("a.ZIP")));
        assert!(!is_archive(Path::new("a.txt")));
        assert!(!is_archive(Path::new("a.docx")));
        let k = |n: &str| kind(Path::new(n)).map(|k| k.0);
        assert_eq!(k("x.tar.gz"), Some(Kind::Tar));
        assert_eq!(k("x.tgz"), Some(Kind::Tar));
        assert_eq!(k("x.gz"), Some(Kind::Single));
        assert_eq!(k("x.rar"), Some(Kind::Other));
        assert_eq!(k("libro.epub"), Some(Kind::Zip));
        assert!(formats().contains(&Format::TarZst));
    }

    #[test]
    #[cfg(windows)]
    fn nombres() {
        assert_eq!(out_name(Path::new("C:/x/fotos.tar.gz")), "fotos");
        assert_eq!(out_name(Path::new("C:/x/Fotos.ZIP")), "Fotos");
        assert_eq!(out_name(Path::new("C:/x/a.b.7z")), "a.b");
        assert_eq!(out_name(Path::new("C:/x/nota.txt.gz")), "nota.txt");
        assert_eq!(out_name(Path::new("C:/x/.zip")), "archivo");
        let name = |v: &[&str]| suggested_name(&v.iter().map(PathBuf::from).collect::<Vec<_>>());
        assert_eq!(name(&["C:/x/informe.final.pdf"]), "informe.final");
        assert_eq!(name(&["C:/x/.config"]), ".config");
        assert_eq!(name(&["C:/x/a", "C:/x/b"]), "x");
        assert_eq!(name(&["C:/a", "C:/b"]), "archivo");
    }

    #[test]
    fn rutas() {
        assert_eq!(normalize("./a/b/"), "a/b");
        assert_eq!(normalize("/./x"), "x");
        assert_eq!(normalize("../x"), "../x");
        assert!(safe_relative("../evil").is_err());
        assert!(safe_relative("a/../../evil").is_err());
        assert!(safe_relative("/abs").is_err());
        assert!(safe_relative("C:/Windows/x").is_err());
        assert!(safe_relative("c:x").is_err());
        assert!(safe_relative("a\\..\\b").is_err());
        assert_eq!(safe_relative("a/b:c?.txt").unwrap().unwrap(), PathBuf::from("a").join("b_c_.txt"));
        assert_eq!(safe_relative("con.txt").unwrap().unwrap(), PathBuf::from("_con.txt"));
        assert_eq!(safe_relative("x.").unwrap().unwrap(), PathBuf::from("x_"));
        assert_eq!(safe_relative("./").unwrap(), None);
    }

    /// Todos los formatos, con nombres de cualquier idioma y raros: se comprime, se lista, se saca
    /// entero y se saca uno solo.
    #[test]
    #[cfg(windows)]
    fn ida_y_vuelta() {
        for f in formats() {
            let t = tempfile::tempdir().unwrap();
            let src = t.path().join("src");
            let files = [("carpeta/sub/ñandú €.txt", "contenido"), ("Ωμέγα 日本 [1].txt", "letras"), ("@arroba.txt", "@"), ("-raro.txt", "x")];
            for (p, s) in files {
                write(&src.join(p), s);
            }
            fs::create_dir(src.join("vacía")).unwrap();
            let paths: Vec<PathBuf> = ["carpeta", "Ωμέγα 日本 [1].txt", "@arroba.txt", "-raro.txt", "vacía"].iter().map(|n| src.join(n)).collect();
            let dest = src.join(format!("salida 日.{}", f.extension()));
            let task = go();
            compress(&paths, &dest, f, &task).unwrap_or_else(|e| panic!("{f:?}: {e}"));
            // Se sabe por dónde va, y acaba en el total.
            let (done, total) = task.progress();
            assert!(total > 0 && done <= total, "{f:?}: {done} de {total}");
            // Nunca sobrescribe, ni deja temporales.
            assert!(compress(&paths, &dest, f, &go()).is_err());
            assert!(!fs::read_dir(&src).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".luna-")));
            let l = list(&dest, 1000, &go()).unwrap();
            assert!(!l.truncated);
            for (p, s) in files {
                assert!(l.entries.iter().any(|e| e.path == p && e.size == s.len() as i64 && !e.is_dir && !e.encrypted && e.mtime > 0), "{f:?}: falta «{p}» en {l:?}");
            }
            assert!(l.entries.iter().any(|e| e.path == "vacía" && e.is_dir), "{f:?}: {l:?}");
            let some = list(&dest, 2, &go()).unwrap();
            assert!(some.truncated && some.entries.len() == 2);

            let out = extract(&dest, &go()).unwrap_or_else(|e| panic!("{f:?}: {e}"));
            assert_eq!((out.path.file_name().unwrap().to_str(), out.skipped), (Some("salida 日"), 0));
            for (p, s) in files {
                assert_eq!(fs::read_to_string(out.path.join(p)).unwrap(), s, "{f:?}: «{p}»");
            }
            assert!(out.path.join("vacía").is_dir());
            assert_ne!(extract(&dest, &go()).unwrap().path, out.path);

            let cache = t.path().join("caché");
            for (p, s) in files {
                assert_eq!(read_member(&dest, p, 100, &go()).as_deref(), Some(s.as_bytes()), "{f:?}: «{p}»");
            }
            assert_eq!(read_member(&dest, "carpeta/sub/ñandú €.txt", 3, &go()), None);
            let one = extract_member(&dest, "Ωμέγα 日本 [1].txt", &cache, &go()).unwrap();
            assert_eq!(one.file_name().unwrap(), "Ωμέγα 日本 [1].txt");
            assert_eq!(fs::read_to_string(one).unwrap(), "letras");
            assert!(extract_member(&dest, "no está.txt", &cache, &go()).is_err(), "{f:?}");
            assert_eq!(fs::read_dir(cache.join("members")).unwrap().count(), 1, "{f:?}: la carpeta del que falla se borra");
        }
    }

    /// Lo descargado de Internet sigue avisando al salir del comprimido, y con su fecha.
    #[test]
    fn la_marca_de_internet() {
        let t = tempfile::tempdir().unwrap();
        write(&t.path().join("a.txt"), "a");
        let dest = t.path().join("a.zip");
        compress(&[t.path().join("a.txt")], &dest, Format::Zip, &go()).unwrap();
        let mark = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        fs::write(stream_path(&dest), mark).unwrap();
        let out = extract(&dest, &go()).unwrap().path.join("a.txt");
        assert_eq!(web_mark(&out).as_deref(), Some(&mark[..]));
        let secs = |p: &Path| single_time(p);
        // Los zip guardan la fecha de dos en dos segundos.
        assert!((secs(&out) - secs(&t.path().join("a.txt"))).abs() <= 2);
        assert_eq!(fs::read_to_string(&out).unwrap(), "a");
        let one = extract_member(&dest, "a.txt", &t.path().join("caché"), &go()).unwrap();
        assert_eq!(web_mark(&one).as_deref(), Some(&mark[..]));
    }

    /// Uno suelto sale como archivo, sin carpeta y sin pisar al que haya.
    #[test]
    fn sueltos() {
        let t = tempfile::tempdir().unwrap();
        let mut w = flate2::write::GzEncoder::new(fs::File::create(t.path().join("nota.txt.gz")).unwrap(), flate2::Compression::default());
        w.write_all(b"hola").unwrap();
        w.finish().unwrap();
        let gz = t.path().join("nota.txt.gz");
        assert_eq!(list(&gz, 10, &go()).unwrap().entries[0].size, 4);
        assert_eq!(extract(&gz, &go()).unwrap().path, t.path().join("nota.txt"));
        let again = extract(&gz, &go()).unwrap().path;
        assert_eq!(again, t.path().join("nota (copia).txt"));
        assert_eq!(fs::read_to_string(again).unwrap(), "hola");
        // Uno roto no deja nada.
        let bad = t.path().join("rota.gz");
        fs::write(&bad, [&[0x1f, 0x8b, 8, 0][..], &[0xff; 40]].concat()).unwrap();
        assert!(extract(&bad, &go()).is_err());
        assert!(!t.path().join("rota").exists());
    }

    #[test]
    fn un_zip_que_se_sale() {
        use zip::write::SimpleFileOptions;
        let t = tempfile::tempdir().unwrap();
        let inner = t.path().join("dentro");
        fs::create_dir(&inner).unwrap();
        let z = inner.join("malo.zip");
        let mut w = zip::ZipWriter::new(fs::File::create(&z).unwrap());
        w.start_file("bien.txt", SimpleFileOptions::default()).unwrap();
        w.write_all(b"ok").unwrap();
        w.start_file("../fuera.txt", SimpleFileOptions::default()).unwrap();
        w.write_all(b"mal").unwrap();
        w.finish().unwrap();
        let err = extract(&z, &go()).unwrap_err();
        assert!(err.contains("peligrosas"), "{err}");
        assert!(!t.path().join("fuera.txt").exists());
        assert!(!inner.join("malo").exists(), "la carpeta a medias se borra");
        // El listado sí la muestra (con `..`).
        assert!(list(&z, 10, &go()).unwrap().entries.iter().any(|e| e.path == "../fuera.txt"));
        // Y lo que no es un comprimido se dice.
        fs::write(inner.join("falso.zip"), "no").unwrap();
        assert!(extract(&inner.join("falso.zip"), &go()).is_err() && !inner.join("falso").exists());
    }

    #[test]
    fn cancelar() {
        let t = tempfile::tempdir().unwrap();
        write(&t.path().join("a.txt"), "a");
        for f in formats() {
            let task = go();
            let dest = t.path().join(format!("a.{}", f.extension()));
            compress(&[t.path().join("a.txt")], &dest, f, &go()).unwrap();
            task.cancel.cancel();
            assert_eq!(extract(&dest, &task), Err(cancelled()), "{f:?}");
            assert!(!t.path().join("a").exists());
            fs::remove_file(&dest).unwrap();
            assert_eq!(compress(&[t.path().join("a.txt")], &dest, f, &task), Err(cancelled()), "{f:?}");
            assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1, "{f:?}: queda algo a medias");
        }
    }

    #[test]
    fn salida_de_bsdtar() {
        let raw = b"drwxrwxrwx  0 0      0           0 dic. 17 22:45 d/\r\n-rw-rw-rw-  0 0      0           3 Jan  2  2020 d/\\361and\\372 \\200.txt\r\nlrwxrwxrwx  0 0 0 0 Jan 2 2020 l -> x\r\n";
        let l = parse_tar_tv(&decode_bsdtar(raw));
        assert_eq!(l.len(), 3);
        assert!(l[0].is_dir && l[0].path == "d" && l[0].mtime > 0);
        assert_eq!(l[1].path, "d/ñandú €.txt");
        assert_eq!(l[1].size, 3);
        assert_eq!(l[2].path, "l");
    }

    #[test]
    fn salida_de_7zip() {
        let t = "Path = d\\a.txt\nSize = 3\nModified = 2026-12-17 22:45:55.31\nAttributes = A -rw-rw-rw-\nEncrypted = +\n\nPath = d\nSize = 0\nModified = \nAttributes = D drwx\n";
        let l = parse_7z_slt(t);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].path, "d/a.txt");
        assert!(l[0].mtime > 0 && !l[0].is_dir && l[0].encrypted);
        assert!(l[1].is_dir && !l[1].encrypted);
        assert_eq!(last_percent(b"\x08\x08\x08 12% 3 + a.txt\x08\x08 47%"), Some(47));
        assert_eq!(last_percent(b"nada"), None);
    }
}
