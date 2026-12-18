//! Archives (ARC-01 to 23): looking inside without unpacking, the tree the
//! preview shows, taking one file out, and the two jobs «Comprimir…» and
//! «Extraer aquí».
//!
//! Where this differs from Luna 1.5.1, on purpose:
//! - zip and tar (plain, gz, xz, zst, bz2) are read and written here, in
//!   Rust, with no `bsdtar` and no libarchive: the same on Linux, Windows and
//!   macOS, with progress and a way to stop (ARC-23 had neither). Only `.7z`
//!   and `.rar` go through the program `7z`, as ARC-21 and ARC-23 say, and
//!   when it is missing that is said (FALLO-36).
//! - Nothing an archive says is trusted as a place on disk (ARC-02): a path
//!   that is absolute, that climbs with `..`, that goes through a link, and a
//!   link that points outside the new folder are refused, one line each in
//!   the errors, and the rest is unpacked.
//! - Items from several folders are packed with their paths from the folder
//!   they share (FALLO-36).

use crate::format;
use crate::i18n::{tr, Lang};
use crate::i18n_tools::fill;
use crate::jobs::Control;
use crate::ops::{check_name, unique_name};
use crate::proc::{self, Cmd, RunError};
use crate::sort::NameOrder;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

/// ARC-01: data moves in blocks of 64 KiB.
pub const BLOCK: usize = 64 * 1024;
/// ARC-03: how many entries are listed at most.
pub const LIMIT: usize = 100_000;
pub const LIMIT_PREVIEW: usize = 50_000;
pub const LIMIT_THUMBNAILS: usize = 5_000;
/// ARC-06: how much of a member is read into memory at most.
pub const MEMBER_MAX: usize = 8 * 1024 * 1024;

// ───────────────────────────── formats ─────────────────────────────

/// What kind of archive a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Zip,
    Tar,
    TarGz,
    TarXz,
    TarZst,
    TarBz2,
    /// Read and written by the program `7z`.
    SevenZ,
    /// Read by `7z` (or unpacked by `unrar`).
    Rar,
}

impl Format {
    /// By the first bytes of the file: the name may lie.
    pub fn sniff(head: &[u8]) -> Option<Format> {
        let starts = |magic: &[u8]| head.starts_with(magic);
        if starts(b"PK\x03\x04") || starts(b"PK\x05\x06") || starts(b"PK\x07\x08") {
            Some(Format::Zip)
        } else if starts(&[0x1f, 0x8b]) {
            Some(Format::TarGz)
        } else if starts(&[0xfd, b'7', b'z', b'X', b'Z', 0]) {
            Some(Format::TarXz)
        } else if starts(&[0x28, 0xb5, 0x2f, 0xfd]) {
            Some(Format::TarZst)
        } else if starts(b"BZh") {
            Some(Format::TarBz2)
        } else if starts(&[b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c]) {
            Some(Format::SevenZ)
        } else if starts(b"Rar!\x1a\x07") {
            Some(Format::Rar)
        } else if head.len() >= 262 && &head[257..262] == b"ustar" {
            Some(Format::Tar)
        } else {
            None
        }
    }

    /// By the end of the name, capitals ignored.
    pub fn of_name(name: &str) -> Option<Format> {
        let n = name.to_lowercase();
        let ends = |list: &[&str]| list.iter().any(|e| n.ends_with(e));
        if ends(&[".tar.gz", ".tgz"]) {
            Some(Format::TarGz)
        } else if ends(&[".tar.xz", ".txz"]) {
            Some(Format::TarXz)
        } else if ends(&[".tar.zst", ".tzst"]) {
            Some(Format::TarZst)
        } else if ends(&[".tar.bz2", ".tbz2", ".tbz"]) {
            Some(Format::TarBz2)
        } else if ends(&[".tar"]) {
            Some(Format::Tar)
        } else if ends(&[".zip", ".jar", ".cbz", ".epub", ".apk", ".odt", ".ods", ".odp", ".docx", ".xlsx", ".pptx"]) {
            Some(Format::Zip)
        } else if ends(&[".7z"]) {
            Some(Format::SevenZ)
        } else if ends(&[".rar", ".cbr"]) {
            Some(Format::Rar)
        } else {
            None
        }
    }

    /// What the file holds, or what its name says when it cannot be told.
    pub fn of_file(path: &Path) -> Option<Format> {
        let mut head = Vec::new();
        if let Ok(f) = File::open(path) {
            let _ = f.take(512).read_to_end(&mut head);
        }
        Format::sniff(&head).or_else(|| Format::of_name(&path.to_string_lossy()))
    }

    fn external(self) -> bool {
        matches!(self, Format::SevenZ | Format::Rar)
    }
}

/// ARC-22: «Extraer aquí» is offered when the type of some selected file,
/// told by its extension, has one of these in it.
pub fn is_archive_mime(mime: &str) -> bool {
    ["zip", "tar", "compressed", "7z", "rar"].iter().any(|w| mime.contains(w))
}

/// The `7z` there is, under any of the names it is installed with.
pub fn seven_zip_program() -> Option<String> {
    ["7z", "7zz", "7za", "7zr"]
        .iter()
        .find(|n| proc::find_program(n).is_some())
        .map(|n| n.to_string())
}

fn missing(program: &str, lang: Lang) -> String {
    fill(tr(lang, "Falta el programa «%1»."), &[program])
}

// ───────────────────────── paths inside an archive ─────────────────────────

/// ARC-02: the path of an entry as it is shown: without the `./` and `/` it
/// starts with nor the `/` it ends with, as many as there are. `None` for
/// what is left empty or is `.`: those are not entries. `..` is **kept**:
/// this text is for showing and for finding a member, never for writing.
pub fn normalize(raw: &str) -> Option<String> {
    let mut p = raw;
    loop {
        let before = p;
        p = p.strip_prefix("./").unwrap_or(p);
        p = p.strip_prefix('/').unwrap_or(p);
        p = p.strip_suffix('/').unwrap_or(p);
        if p == before {
            break;
        }
    }
    (!p.is_empty() && p != ".").then(|| p.to_string())
}

/// Why an entry is not written to disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Empty or `.`: nothing to write, and nothing to say.
    Nothing,
    /// It starts at the root, or on Windows at a drive or a server.
    Absolute,
    /// It climbs out with `..`.
    Climbs,
    /// A name the system cannot hold (a NUL anywhere; on Windows `:`, `CON`…).
    BadName,
}

/// Where an entry may go below the folder being filled: its parts, safe to
/// join one by one. `windows` adds the rules of that system (`\` parts the
/// path too, drives, reserved names); outside the tests it is `cfg!(windows)`.
pub fn safe_path(raw: &str, windows: bool) -> Result<Vec<String>, Refused> {
    if raw.contains('\0') {
        return Err(Refused::BadName);
    }
    let seps: &[char] = if windows { &['/', '\\'] } else { &['/'] };
    if raw.starts_with(seps) {
        return Err(Refused::Absolute);
    }
    let bytes = raw.as_bytes();
    if windows && bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return Err(Refused::Absolute);
    }
    let mut parts = Vec::new();
    for part in raw.split(seps) {
        match part {
            "" | "." => {}
            ".." => return Err(Refused::Climbs),
            name => {
                // Trimmed names and the like would land somewhere else than said.
                if windows && check_name(name, true).as_deref() != Ok(name) {
                    return Err(Refused::BadName);
                }
                parts.push(name.to_string());
            }
        }
    }
    if parts.is_empty() {
        return Err(Refused::Nothing);
    }
    Ok(parts)
}

/// May a link at `parts` say `target`? Only when, read from the folder the
/// link is in, it never leaves the folder being filled.
pub fn safe_link(parts: &[String], target: &str, windows: bool) -> bool {
    let seps: &[char] = if windows { &['/', '\\'] } else { &['/'] };
    if target.is_empty() || target.contains('\0') || target.starts_with(seps) || (windows && target.contains(':')) {
        return false;
    }
    let mut depth = parts.len() as i64 - 1;
    for part in target.split(seps) {
        match part {
            "" | "." => {}
            ".." => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => depth += 1,
        }
    }
    true
}

/// ARC-08: the name a member taken out on its own gets: the last part of its
/// path, or «archivo» when that is nothing usable.
pub fn member_file_name(path: &str, windows: bool) -> String {
    let seps: &[char] = if windows { &['/', '\\'] } else { &['/'] };
    let last = path.trim_end_matches(seps).rsplit(seps).next().unwrap_or_default();
    let last: String = if windows { last.replace(':', "_") } else { last.to_string() };
    match check_name(&last, windows) {
        Ok(name) if !name.contains('\0') => name,
        _ => "archivo".to_string(),
    }
}

// ───────────────────────────── reading ─────────────────────────────

/// One entry of a listing (ARC-02).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Normalised, see [`normalize`].
    pub path: String,
    /// Bytes once unpacked; -1 when the archive does not say.
    pub size: i64,
    /// Seconds since 1970; 0 when the archive does not say.
    pub mtime: i64,
    pub is_dir: bool,
    pub encrypted: bool,
}

/// What an archive holds (ARC-02).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub items: Vec<Item>,
    /// There were more entries than the limit.
    pub truncated: bool,
    /// Some entry, or the whole archive, needs a password.
    pub encrypted: bool,
    /// Only when no entry could be read (ARC-04).
    pub error: String,
}

enum What {
    File,
    Dir,
    /// A symbolic link and what it says.
    Link(String),
    /// A hard link to another entry of the archive.
    Hard(String),
    /// Devices, pipes: nothing Luna unpacks.
    Other,
}

/// An entry as the archive gives it, before anything is believed.
struct Member {
    raw: String,
    size: Option<u64>,
    mtime: i64,
    what: What,
    encrypted: bool,
    mode: Option<u32>,
}

enum Flow {
    Go,
    Stop,
}

type Visit<'a> = dyn FnMut(&Member, &mut dyn Read) -> io::Result<Flow> + 'a;

fn zip_time(t: zip::DateTime) -> i64 {
    // A zip keeps the time of the clock on the wall where it was made.
    chrono::NaiveDate::from_ymd_opt(t.year() as i32, t.month() as u32, t.day() as u32)
        .and_then(|d| d.and_hms_opt(t.hour() as u32, t.minute() as u32, (t.second() as u32).min(59)))
        .and_then(|n| n.and_local_timezone(chrono::Local).earliest())
        .map_or(0, |t| t.timestamp())
}

fn zip_error(e: zip::result::ZipError) -> io::Error {
    match e {
        zip::result::ZipError::Io(e) => e,
        other => io::Error::other(other.to_string()),
    }
}

fn walk_zip(path: &Path, visit: &mut Visit) -> io::Result<()> {
    let mut zip = zip::ZipArchive::new(BufReader::with_capacity(BLOCK, File::open(path)?)).map_err(zip_error)?;
    for i in 0..zip.len() {
        // The raw entry first: it gives the name and sizes without the password.
        let (mut member, is_link) = {
            let e = zip.by_index_raw(i).map_err(zip_error)?;
            let raw = e
                .name()
                .map(|n| n.into_owned())
                .unwrap_or_else(|_| String::from_utf8_lossy(e.name_raw()).into_owned());
            let what = if e.is_dir() { What::Dir } else { What::File };
            let member = Member {
                raw,
                size: Some(e.size()),
                mtime: e.last_modified().map_or(0, zip_time),
                what,
                encrypted: e.encrypted(),
                mode: e.unix_mode(),
            };
            (member, e.is_symlink())
        };
        let flow = if member.encrypted {
            visit(&member, &mut io::empty())?
        } else {
            let mut data = zip.by_index(i).map_err(zip_error)?;
            if is_link {
                // What a link says is its content; nobody needs more than a path of it.
                let mut target = String::new();
                (&mut data).take(4096).read_to_string(&mut target)?;
                member.what = What::Link(target);
                member.size = Some(0);
                visit(&member, &mut io::empty())?
            } else {
                visit(&member, &mut data)?
            }
        };
        if matches!(flow, Flow::Stop) {
            break;
        }
    }
    Ok(())
}

/// A tar, plain or inside one of the compressions.
fn decoder<'a>(format: Format, r: impl Read + 'a) -> io::Result<Box<dyn Read + 'a>> {
    Ok(match format {
        Format::Tar => Box::new(r),
        Format::TarGz => Box::new(flate2::read::MultiGzDecoder::new(r)),
        Format::TarXz => Box::new(lzma_rust2::XzReader::new(r, true)),
        Format::TarZst => Box::new(ruzstd::decoding::StreamingDecoder::new(r).map_err(|e| io::Error::other(e.to_string()))?),
        Format::TarBz2 => Box::new(bzip2::read::MultiBzDecoder::new(r)),
        _ => return Err(io::Error::other("no es un tar")),
    })
}

fn walk_tar(reader: impl Read, visit: &mut Visit) -> io::Result<()> {
    let mut tar = tar::Archive::new(reader);
    for entry in tar.entries()? {
        let mut entry = entry?;
        let header = entry.header();
        let text = |b: std::borrow::Cow<[u8]>| String::from_utf8_lossy(&b).into_owned();
        let link = entry.link_name_bytes().map(text).unwrap_or_default();
        use tar::EntryType as T;
        let what = match header.entry_type() {
            T::Regular | T::Continuous | T::GNUSparse => What::File,
            T::Directory => What::Dir,
            T::Symlink => What::Link(link),
            T::Link => What::Hard(link),
            _ => What::Other,
        };
        let member = Member {
            raw: text(entry.path_bytes()),
            size: Some(entry.size()),
            mtime: header.mtime().map_or(0, |t| t.min(i64::MAX as u64) as i64),
            what,
            encrypted: false,
            mode: header.mode().ok(),
        };
        if matches!(visit(&member, &mut entry)?, Flow::Stop) {
            break;
        }
    }
    Ok(())
}

/// A tar that comes down a pipe (GPG-21): what compression it has is told
/// by its first bytes.
fn walk_stream(mut reader: impl Read, visit: &mut Visit) -> io::Result<()> {
    let mut head = vec![0u8; 512];
    let mut got = 0;
    while got < head.len() {
        match reader.read(&mut head[got..])? {
            0 => break,
            n => got += n,
        }
    }
    head.truncate(got);
    let format = match Format::sniff(&head) {
        Some(f @ (Format::TarGz | Format::TarXz | Format::TarZst | Format::TarBz2)) => f,
        _ => Format::Tar,
    };
    walk_tar(decoder(format, io::Cursor::new(head).chain(reader))?, visit)
}

fn walk_file(path: &Path, format: Format, visit: &mut Visit) -> io::Result<()> {
    match format {
        Format::Zip => walk_zip(path, visit),
        Format::SevenZ | Format::Rar => Err(io::Error::other("7z")),
        tar => walk_tar(decoder(tar, BufReader::with_capacity(BLOCK, File::open(path)?))?, visit),
    }
}

/// ARC-02 to 04: what `path` holds, `limit` entries at most. It never
/// fails: what could not be read is in `error`. Call it off the window's
/// thread (ARC-01).
pub fn list(path: &Path, limit: usize, lang: Lang) -> Listing {
    let mut l = Listing::default();
    let Some(format) = Format::of_file(path) else {
        l.error = tr(lang, "No es un comprimido que Luna sepa leer.").to_string();
        return l;
    };
    if format.external() {
        return list_external(path, limit, lang);
    }
    let result = walk_file(path, format, &mut |m, _| {
        let Some(shown) = normalize(&m.raw) else { return Ok(Flow::Go) };
        if l.items.len() >= limit {
            l.truncated = true;
            return Ok(Flow::Stop);
        }
        l.encrypted |= m.encrypted;
        l.items.push(Item {
            path: shown,
            size: m.size.map_or(-1, |s| s.min(i64::MAX as u64) as i64),
            mtime: m.mtime,
            is_dir: matches!(m.what, What::Dir),
            encrypted: m.encrypted,
        });
        Ok(Flow::Go)
    });
    // ARC-04: an error half way keeps what was read and says nothing.
    if let (Err(e), true) = (result, l.items.is_empty()) {
        l.error = e.to_string();
    }
    l
}

/// What `7z` is asked to list an archive, one block of `Key = value` lines
/// per entry.
pub fn seven_zip_list_args(archive: &Path) -> Vec<OsString> {
    let mut v: Vec<OsString> = ["l", "-slt", "-ba", "-sccUTF-8", "--"].iter().map(Into::into).collect();
    v.push(archive.into());
    v
}

/// Reads what [`seven_zip_list_args`] prints.
pub fn parse_seven_zip_list(text: &str, limit: usize) -> Listing {
    let mut l = Listing::default();
    let mut block: HashMap<&str, &str> = HashMap::new();
    fn flush(block: &mut HashMap<&str, &str>, l: &mut Listing, limit: usize) {
        // The block that describes the archive itself has a `Type`.
        if let (Some(path), false) = (block.get("Path").and_then(|p| normalize(&p.replace('\\', "/"))), block.contains_key("Type")) {
            if l.items.len() >= limit {
                l.truncated = true;
            } else {
                let is_dir = block.get("Folder") == Some(&"+") || block.get("Attributes").is_some_and(|a| a.starts_with('D'));
                let encrypted = block.get("Encrypted") == Some(&"+");
                let mtime = block
                    .get("Modified")
                    .and_then(|m| m.get(..19))
                    .and_then(|m| chrono::NaiveDateTime::parse_from_str(m, "%Y-%m-%d %H:%M:%S").ok())
                    .and_then(|n| n.and_local_timezone(chrono::Local).earliest())
                    .map_or(0, |t| t.timestamp());
                l.encrypted |= encrypted;
                l.items.push(Item {
                    path,
                    size: block.get("Size").and_then(|s| s.parse().ok()).unwrap_or(-1),
                    mtime,
                    is_dir,
                    encrypted,
                });
            }
        }
        block.clear();
    }
    for line in text.lines() {
        match line.split_once(" = ") {
            Some((key, value)) => {
                block.insert(key.trim(), value.trim_end());
            }
            None if line.trim().is_empty() => flush(&mut block, &mut l, limit),
            // `Packed Size =` with nothing after it, and the like.
            None => {}
        }
    }
    flush(&mut block, &mut l, limit);
    l
}

fn list_external(path: &Path, limit: usize, lang: Lang) -> Listing {
    let Some(program) = seven_zip_program() else {
        return Listing {
            error: missing("7z", lang),
            ..Listing::default()
        };
    };
    match proc::run(
        &Cmd::new(program).args(seven_zip_list_args(path)),
        None,
        Some(std::time::Duration::from_secs(60)),
        None,
    ) {
        Ok(out) => {
            let mut l = parse_seven_zip_list(&out.stdout_text(), limit);
            let said = out.stderr_text() + &out.stdout_text();
            if l.items.is_empty() {
                // With the names encrypted too, 7z cannot even list.
                l.encrypted = said.contains("encrypted") || said.contains("password") || said.contains("Wrong password");
                if !out.ok() {
                    l.error = proc::last_lines(&out.stderr_text(), 3);
                }
            }
            l
        }
        Err(RunError::Missing(p)) => Listing {
            error: missing(&p, lang),
            ..Listing::default()
        },
        Err(RunError::Io(e)) => Listing {
            error: e,
            ..Listing::default()
        },
    }
}

/// What `7z` is asked to send one member to its output. `-spd` so that the
/// member's name is a name and not a pattern.
pub fn seven_zip_member_args(archive: &Path, member: &str) -> Vec<OsString> {
    let mut v: Vec<OsString> = ["x", "-so", "-y", "-bd", "-spd", "--"].iter().map(Into::into).collect();
    v.push(archive.into());
    v.push(member.into());
    v
}

/// ARC-05: writes the **first** entry called `member` (as [`normalize`]
/// gives it) to `out`. On failure nothing is left at `out`.
pub fn extract_member(archive: &Path, member: &str, out: &Path, lang: Lang) -> Result<(), String> {
    let result = member_to(archive, member, lang, &mut |data| {
        let mut file = File::create(out)?;
        io::copy(&mut BufReader::with_capacity(BLOCK, data), &mut file)?;
        Ok(())
    });
    if result.is_err() {
        let _ = fs::remove_file(out);
    }
    result
}

/// ARC-06: the first `max` bytes of a member, for thumbnails and documents.
/// Empty when it is not there or cannot be read.
pub fn read_member(archive: &Path, member: &str, max: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    let result = member_to(archive, member, Lang::Es, &mut |data| data.take(max as u64).read_to_end(&mut bytes).map(|_| ()));
    if result.is_err() {
        bytes.clear();
    }
    bytes
}

fn member_to(archive: &Path, member: &str, lang: Lang, take: &mut dyn FnMut(&mut dyn Read) -> io::Result<()>) -> Result<(), String> {
    let encrypted = || tr(lang, "Está cifrado: hace falta la contraseña.").to_string();
    let absent = || tr(lang, "No está en el comprimido.").to_string();
    let format = Format::of_file(archive).ok_or_else(|| tr(lang, "No es un comprimido que Luna sepa leer.").to_string())?;
    if format.external() {
        let program = seven_zip_program().ok_or_else(|| missing("7z", lang))?;
        // Asked first: 7z says nothing useful about a member that is not there.
        let listing = list_external(archive, LIMIT, lang);
        let item = listing.items.iter().find(|i| i.path == member && !i.is_dir).ok_or_else(absent)?;
        if item.encrypted {
            return Err(encrypted());
        }
        let out = proc::run(&Cmd::new(program).args(seven_zip_member_args(archive, member)), None, None, None).map_err(|e| match e {
            RunError::Missing(p) => missing(&p, lang),
            RunError::Io(e) => e,
        })?;
        if !out.ok() {
            return Err(proc::last_lines(&out.stderr_text(), 3));
        }
        return take(&mut out.stdout.as_slice()).map_err(|e| e.to_string());
    }
    let mut found: Option<Result<(), String>> = None;
    let walked = walk_file(archive, format, &mut |m, data| {
        if !matches!(m.what, What::File) || normalize(&m.raw).as_deref() != Some(member) {
            return Ok(Flow::Go);
        }
        found = Some(if m.encrypted {
            Err(encrypted())
        } else {
            take(data).map_err(|e| e.to_string())
        });
        Ok(Flow::Stop)
    });
    match (found, walked) {
        (Some(result), _) => result,
        (None, Err(e)) => Err(e.to_string()),
        (None, Ok(())) => Err(absent()),
    }
}

/// ARC-12: what the status bar says around opening one member.
pub fn member_opening_text(name: &str, lang: Lang) -> String {
    fill(tr(lang, "Extrayendo «%1»…"), &[name])
}

pub fn member_opened_text(name: &str, lang: Lang) -> String {
    fill(tr(lang, "Abierto «%1» (copia temporal)"), &[name])
}

/// `error` is `None` when there was no private folder to put the copy in.
pub fn member_failed_text(error: Option<&str>, lang: Lang) -> String {
    fill(
        tr(lang, "No se pudo extraer: %1"),
        &[error.unwrap_or(tr(lang, "no hay sitio para la copia temporal"))],
    )
}

// ───────────────────────────── the tree ─────────────────────────────

/// ARC-10: a row of the tree in the preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    /// The path inside the archive: what [`extract_member`] is asked for.
    pub path: String,
    /// Of a folder, the sum of what it holds.
    pub size: i64,
    pub mtime: i64,
    pub is_dir: bool,
    pub encrypted: bool,
    pub children: Vec<Node>,
}

impl Node {
    /// The name as shown: a lock after what needs the password.
    pub fn label(&self) -> String {
        if self.encrypted {
            format!("{}  🔒", self.name)
        } else {
            self.name.clone()
        }
    }
}

/// ARC-10: the entries as a tree, by name. Folders the archive does not
/// list are made up from the paths. A tree with one root is shown open:
/// `tree.len() == 1`.
pub fn tree(listing: &Listing, order: &NameOrder) -> Vec<Node> {
    struct Raw {
        node: Node,
        children: Vec<usize>,
    }
    let mut all: Vec<Raw> = Vec::new();
    let mut roots: Vec<usize> = Vec::new();
    let mut by_path: HashMap<String, usize> = HashMap::new();
    for item in &listing.items {
        let mut parent: Option<usize> = None;
        let mut path = String::new();
        let parts: Vec<&str> = item.path.split('/').filter(|p| !p.is_empty()).collect();
        for (i, part) in parts.iter().enumerate() {
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(part);
            let last = i + 1 == parts.len();
            let at = match by_path.get(&path) {
                Some(&at) => at,
                None => {
                    all.push(Raw {
                        node: Node {
                            name: part.to_string(),
                            path: path.clone(),
                            size: 0,
                            mtime: 0,
                            is_dir: true,
                            encrypted: false,
                            children: Vec::new(),
                        },
                        children: Vec::new(),
                    });
                    let at = all.len() - 1;
                    by_path.insert(path.clone(), at);
                    match parent {
                        Some(p) => all[p].children.push(at),
                        None => roots.push(at),
                    }
                    at
                }
            };
            if last {
                // A folder that already has things inside stays a folder.
                let has_children = !all[at].children.is_empty();
                let n = &mut all[at].node;
                n.is_dir = item.is_dir || has_children;
                n.size = if n.is_dir { 0 } else { item.size };
                n.mtime = item.mtime;
                n.encrypted = item.encrypted;
            }
            parent = Some(at);
        }
    }
    fn build(at: usize, all: &mut Vec<Raw>, order: &NameOrder) -> Node {
        let children = std::mem::take(&mut all[at].children);
        let mut node = all[at].node.clone();
        node.children = children.into_iter().map(|c| build(c, all, order)).collect();
        node.children.sort_by(|a, b| order.compare(&a.name, &b.name));
        if node.is_dir {
            node.size = node.children.iter().map(|c| c.size.max(0)).sum();
        }
        node
    }
    let mut nodes: Vec<Node> = roots.into_iter().map(|r| build(r, &mut all, order)).collect();
    nodes.sort_by(|a, b| order.compare(&a.name, &b.name));
    nodes
}

/// ARC-11: the line under the tree; `iec` as in [`format::size`]. With no
/// entries, why there are none.
pub fn footer(listing: &Listing, lang: Lang, iec: bool) -> String {
    if listing.items.is_empty() {
        return if listing.encrypted {
            tr(lang, "Comprimido cifrado: hace falta la contraseña para ver su contenido").to_string()
        } else {
            format!("{} {}", tr(lang, "No se puede leer el contenido."), listing.error)
                .trim_end()
                .to_string()
        };
    }
    let files = listing.items.iter().filter(|i| !i.is_dir).count();
    let folders = {
        // The ones made up from the paths count too: they are in the tree.
        let mut seen: std::collections::HashSet<&str> = listing.items.iter().filter(|i| i.is_dir).map(|i| i.path.as_str()).collect();
        for item in &listing.items {
            let mut path = item.path.as_str();
            while let Some((up, _)) = path.rsplit_once('/') {
                seen.insert(up);
                path = up;
            }
        }
        seen.len()
    };
    let bytes: u64 = listing.items.iter().filter(|i| !i.is_dir).map(|i| i.size.max(0) as u64).sum();
    let mut parts = Vec::new();
    let count = |n: usize, one: &'static str, many: &'static str| {
        if n == 1 {
            tr(lang, one).to_string()
        } else {
            fill(tr(lang, many), &[&n.to_string()])
        }
    };
    if files > 0 {
        parts.push(count(files, "1 archivo", "%1 archivos"));
    }
    if folders > 0 {
        parts.push(count(folders, "1 carpeta", "%1 carpetas"));
    }
    if files > 0 {
        parts.push(fill(tr(lang, "%1 sin comprimir"), &[&format::size(bytes, iec, lang)]));
    }
    if listing.truncated {
        parts.push(fill(tr(lang, "solo los primeros %1"), &[&listing.items.len().to_string()]));
    }
    if listing.encrypted {
        parts.push(tr(lang, "🔒 con contraseña").to_string());
    }
    parts.join("  ·  ")
}

/// ARC-11: the hint under the footer.
pub fn footer_hint(lang: Lang) -> &'static str {
    tr(lang, "Doble clic abre un archivo sin extraer el resto")
}

// ───────────────────────────── the two jobs ─────────────────────────────

/// How «Comprimir…» and «Extraer aquí» ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The archive made, or the folder filled: what the view selects. A
    /// folder stays, and is selected, even when unpacking went wrong (ARC-23).
    pub created: Option<PathBuf>,
    /// One line per thing that went wrong or was refused.
    pub errors: Vec<String>,
    pub cancelled: bool,
    /// The work was done; with `errors`, not all of it.
    pub ok: bool,
}

/// The formats «Comprimir…» offers (ARC-20), `.zip` first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pack {
    Zip,
    TarGz,
    TarXz,
    TarZst,
    SevenZ,
}

impl Pack {
    pub const ALL: [Pack; 5] = [Pack::Zip, Pack::TarGz, Pack::TarXz, Pack::TarZst, Pack::SevenZ];

    pub fn extension(self) -> &'static str {
        match self {
            Pack::Zip => ".zip",
            Pack::TarGz => ".tar.gz",
            Pack::TarXz => ".tar.xz",
            Pack::TarZst => ".tar.zst",
            Pack::SevenZ => ".7z",
        }
    }
}

pub(crate) fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// ARC-20: what the archive is called before its extension: one item, its
/// name without the last extension; several, the name of the folder;
/// «archivo» when that leaves nothing.
pub fn pack_base_name(sources: &[PathBuf], folder: &Path, lang: Lang) -> String {
    let base = match sources {
        [one] => Path::new(&name_of(one))
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        _ => folder.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
    };
    if base.trim().is_empty() {
        tr(lang, "archivo").to_string()
    } else {
        base
    }
}

/// ARC-20: «Formato de «X»:», the question of the dialog.
pub fn pack_question(sources: &[PathBuf], folder: &Path, lang: Lang) -> String {
    fill(tr(lang, "Formato de «%1»:"), &[&pack_base_name(sources, folder, lang)])
}

/// The folder all of `sources` hang from: their paths inside the archive
/// start there (FALLO-36). With everything in one folder, that folder.
pub fn common_folder(sources: &[PathBuf]) -> PathBuf {
    let mut parents = sources.iter().map(|s| s.parent().unwrap_or(Path::new("")).to_path_buf());
    let Some(mut common) = parents.next() else { return PathBuf::new() };
    for p in parents {
        while !p.starts_with(&common) {
            if !common.pop() {
                break;
            }
        }
    }
    common
}

/// ARC-21: what `7z` is asked to pack; it runs in the common folder and is
/// given names, not paths.
pub fn seven_zip_add_args(output: &Path, names: &[String]) -> Vec<OsString> {
    let mut v: Vec<OsString> = vec!["a".into(), "-y".into(), "-bd".into(), output.into(), "--".into()];
    v.extend(names.iter().map(OsString::from));
    v
}

/// ARC-23: what `7z` is asked to unpack `.7z` and `.rar`. `-y` and `-bd`
/// because nobody is there to answer it.
pub fn seven_zip_extract_args(archive: &Path, folder: &Path) -> Vec<OsString> {
    let mut out = OsString::from("-o");
    out.push(folder);
    vec!["x".into(), "-y".into(), "-bd".into(), out, "--".into(), archive.into()]
}

/// The same for `unrar`, when there is no `7z` for a `.rar`. `-p-` never
/// asks for a password; the folder ends in a separator, which is how unrar
/// knows it is one.
pub fn unrar_extract_args(archive: &Path, folder: &Path) -> Vec<OsString> {
    let mut dest = folder.as_os_str().to_os_string();
    dest.push(std::path::MAIN_SEPARATOR_STR);
    vec!["x".into(), "-y".into(), "-p-".into(), "-idq".into(), "--".into(), archive.into(), dest]
}

/// ARC-21: the status bar while packing and after.
pub fn pack_status(outcome: Option<&Outcome>, lang: Lang) -> String {
    match outcome {
        None => tr(lang, "Comprimiendo…").to_string(),
        Some(Outcome {
            ok: true, created: Some(p), ..
        }) => fill(tr(lang, "Creado «%1»"), &[&name_of(p)]),
        Some(o) if o.cancelled => tr(lang, "Cancelado.").to_string(),
        Some(_) => tr(lang, "Error al comprimir").to_string(),
    }
}

/// ARC-23: the status bar while unpacking and after.
pub fn extract_status(outcome: Option<&Outcome>, lang: Lang) -> String {
    match outcome {
        None => tr(lang, "Extrayendo…").to_string(),
        Some(Outcome {
            ok: true, created: Some(p), ..
        }) => fill(tr(lang, "Extraído en «%1»"), &[&name_of(p)]),
        Some(o) if o.cancelled => tr(lang, "Cancelado.").to_string(),
        Some(_) => tr(lang, "Error al extraer").to_string(),
    }
}

/// Stops with an error when the job is cancelled, and counts what goes by.
struct Meter<'a, T> {
    inner: T,
    control: &'a Control,
}

fn stopped() -> io::Error {
    io::Error::other("cancelado")
}

impl<T: Write> Write for Meter<'_, T> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.control.cancelled() {
            return Err(stopped());
        }
        let n = self.inner.write(buf)?;
        self.control.update(|p| p.bytes_done += n as u64);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<T: Read> Read for Meter<'_, T> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.control.cancelled() {
            return Err(stopped());
        }
        let n = self.inner.read(buf)?;
        self.control.update(|p| p.bytes_done += n as u64);
        Ok(n)
    }
}

/// One thing to pack: where it is, and what it is called inside.
pub(crate) struct ToPack {
    path: PathBuf,
    name: String,
    meta: fs::Metadata,
}

pub(crate) fn gather(path: &Path, name: String, into: &mut Vec<ToPack>, control: &Control) -> io::Result<()> {
    if control.cancelled() {
        return Err(stopped());
    }
    // Never through a link: a link is packed as the link it is.
    let meta = fs::symlink_metadata(path)?;
    let is_dir = meta.is_dir();
    into.push(ToPack {
        path: path.to_path_buf(),
        name: name.clone(),
        meta,
    });
    if is_dir {
        let mut names: Vec<OsString> = fs::read_dir(path)?.filter_map(|e| e.ok().map(|e| e.file_name())).collect();
        names.sort();
        for child in names {
            gather(&path.join(&child), format!("{name}/{}", child.to_string_lossy()), into, control)?;
        }
    }
    Ok(())
}

fn unix_mode(meta: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.permissions().mode() & 0o777
    }
    #[cfg(not(unix))]
    {
        if meta.is_dir() {
            0o755
        } else {
            0o644
        }
    }
}

fn mtime_of(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

fn pack_zip(out: File, items: &[ToPack], control: &Control) -> io::Result<()> {
    use chrono::{Datelike as _, TimeZone as _, Timelike as _};
    let mut zip = zip::ZipWriter::new(BufWriter::with_capacity(BLOCK, out));
    let mut block = vec![0u8; BLOCK];
    for item in items {
        if control.cancelled() {
            return Err(stopped());
        }
        control.update(|p| p.current = name_of(&item.path));
        let when = chrono::Local
            .timestamp_opt(mtime_of(&item.meta), 0)
            .earliest()
            .and_then(|t| {
                zip::DateTime::from_date_and_time(
                    t.year() as u16,
                    t.month() as u8,
                    t.day() as u8,
                    t.hour() as u8,
                    t.minute() as u8,
                    t.second() as u8,
                )
                .ok()
            })
            .unwrap_or_default();
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(when)
            .unix_permissions(unix_mode(&item.meta));
        if item.meta.is_dir() {
            zip.add_directory(format!("{}/", item.name), options).map_err(zip_error)?;
        } else if item.meta.file_type().is_symlink() {
            let target = fs::read_link(&item.path)?;
            zip.add_symlink(item.name.as_str(), target.to_string_lossy(), options).map_err(zip_error)?;
        } else if item.meta.is_file() {
            zip.start_file(item.name.as_str(), options.large_file(item.meta.len() >= u32::MAX as u64))
                .map_err(zip_error)?;
            let mut file = File::open(&item.path)?;
            loop {
                if control.cancelled() {
                    return Err(stopped());
                }
                let n = file.read(&mut block)?;
                if n == 0 {
                    break;
                }
                zip.write_all(&block[..n])?;
                control.update(|p| p.bytes_done += n as u64);
            }
        }
        // Devices and pipes are left out: an archive is of files.
        control.update(|p| p.files_done += 1);
    }
    zip.finish().map_err(zip_error)?.flush()
}

/// Writes the tar of `items` into `out`, which may be a compressor or a pipe.
pub(crate) fn pack_tar<W: Write>(out: W, items: &[ToPack], control: &Control) -> io::Result<W> {
    let mut tar = tar::Builder::new(Meter { inner: out, control });
    tar.follow_symlinks(false);
    for item in items {
        if control.cancelled() {
            return Err(stopped());
        }
        control.update(|p| p.current = name_of(&item.path));
        let kind = item.meta.file_type();
        if kind.is_dir() || kind.is_file() || kind.is_symlink() {
            tar.append_path_with_name(&item.path, &item.name)?;
        }
        control.update(|p| p.files_done += 1);
    }
    Ok(tar.into_inner()?.inner)
}

fn pack_into(out: File, pack: Pack, items: &[ToPack], control: &Control) -> io::Result<()> {
    match pack {
        Pack::Zip => pack_zip(out, items, control),
        Pack::TarGz => {
            let gz = flate2::write::GzEncoder::new(BufWriter::with_capacity(BLOCK, out), flate2::Compression::default());
            pack_tar(gz, items, control)?.finish()?.flush()
        }
        Pack::TarXz => {
            let xz = lzma_rust2::XzWriter::new(BufWriter::with_capacity(BLOCK, out), lzma_rust2::XzOptions::with_preset(6))?;
            pack_tar(xz, items, control)?.finish()?.flush()
        }
        Pack::TarZst => {
            // The compressor pulls what it packs, the tar pushes what it
            // writes: a pipe and a thread between the two. It stops at
            // nothing on an error of the disk but a panic, which is why it
            // has a thread of its own to die in.
            let (from, to) = io::pipe()?;
            let packer = std::thread::spawn(move || ruzstd::encoding::compress(from, out, ruzstd::encoding::CompressionLevel::Fastest));
            // Dropping what comes back closes the pipe: the end of the data.
            let tar = pack_tar(to, items, control).map(drop);
            let packed = packer.join().map_err(|_| io::Error::other("no se pudo escribir el comprimido"));
            tar.and(packed)
        }
        Pack::SevenZ => Err(io::Error::other("7z")),
    }
}

/// ARC-20, ARC-21: packs `sources` into a new archive in `folder`, under a
/// name nothing has. Meant for a thread of its own: it reports through
/// `control` and stops when that is cancelled, leaving nothing behind.
pub fn compress(sources: &[PathBuf], folder: &Path, pack: Pack, lang: Lang, control: &Control) -> Outcome {
    let mut outcome = Outcome::default();
    if sources.is_empty() {
        return outcome;
    }
    let name = unique_name(folder, &format!("{}{}", pack_base_name(sources, folder, lang), pack.extension()), lang);
    let output = folder.join(name);
    let common = common_folder(sources);
    let inside = |s: &Path| -> String {
        let rel = s.strip_prefix(&common).unwrap_or(s);
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    };
    let result: Result<(), String> = (|| {
        if pack == Pack::SevenZ {
            let program = seven_zip_program().ok_or_else(|| missing("7z", lang))?;
            let names: Vec<String> = sources.iter().map(|s| inside(s)).collect();
            let cmd = Cmd::new(program).args(seven_zip_add_args(&output, &names)).dir(&common);
            let out = proc::run(&cmd, None, None, Some(control)).map_err(|e| match e {
                RunError::Missing(p) => missing(&p, lang),
                RunError::Io(e) => e,
            })?;
            return if out.ok() {
                Ok(())
            } else {
                Err(proc::last_lines(&(out.stderr_text() + &out.stdout_text()), 3))
            };
        }
        let mut items = Vec::new();
        for s in sources {
            gather(s, inside(s), &mut items, control).map_err(|e| format!("«{}»: {e}", name_of(s)))?;
        }
        control.update(|p| {
            p.files_total = items.len() as u64;
            p.bytes_total = items.iter().filter(|i| i.meta.is_file()).map(|i| i.meta.len()).sum();
        });
        // `create_new`: never over what another program made meanwhile.
        let file = fs::OpenOptions::new().write(true).create_new(true).open(&output).map_err(|e| e.to_string())?;
        pack_into(file, pack, &items, control).map_err(|e| e.to_string())
    })();
    outcome.cancelled = control.cancelled();
    match result {
        Ok(()) if !outcome.cancelled => {
            outcome.ok = true;
            outcome.created = Some(output);
        }
        other => {
            // Half an archive is worse than none.
            let _ = fs::remove_file(&output);
            if let (Err(e), false) = (other, outcome.cancelled) {
                outcome.errors.push(e);
            }
        }
    }
    outcome
}

/// ARC-22: the folder an archive is unpacked into is called as the archive
/// without its ending, capitals ignored.
pub fn extract_folder_name(file_name: &str) -> String {
    const ENDINGS: [&str; 9] = [".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tgz", ".zip", ".7z", ".rar", ".tar"];
    let lower = file_name.to_lowercase();
    for ending in ENDINGS {
        // Cut by characters of the lowered name only when they line up with
        // the name's own; a name whose lower case has another length keeps all.
        if lower.ends_with(ending) && lower.len() == file_name.len() && file_name.len() > ending.len() {
            return file_name[..file_name.len() - ending.len()].to_string();
        }
    }
    file_name.to_string()
}

/// Writes what an archive holds below `dest`, believing none of its paths.
struct Unpacker<'a> {
    dest: &'a Path,
    control: &'a Control,
    lang: Lang,
    windows: bool,
    /// Bytes are counted as written (zip) or as read from the archive (tar).
    count_output: bool,
    errors: Vec<String>,
    links: Vec<PathBuf>,
}

impl Unpacker<'_> {
    fn refusal(&self, raw: &str, why: &str) -> String {
        format!("{} {}", fill(tr(self.lang, "No se extrae «%1»:"), &[raw]), tr(self.lang, why_text(why)))
    }

    fn member(&mut self, m: &Member, data: &mut dyn Read) -> io::Result<Flow> {
        if self.control.cancelled() {
            return Ok(Flow::Stop);
        }
        let parts = match safe_path(&m.raw, self.windows) {
            Ok(parts) => parts,
            Err(Refused::Nothing) => return Ok(Flow::Go),
            Err(Refused::Absolute) => {
                self.errors.push(self.refusal(&m.raw, "absolute"));
                return Ok(Flow::Go);
            }
            Err(Refused::Climbs) => {
                self.errors.push(self.refusal(&m.raw, "climbs"));
                return Ok(Flow::Go);
            }
            Err(Refused::BadName) => {
                self.errors.push(self.refusal(&m.raw, "name"));
                return Ok(Flow::Go);
            }
        };
        self.control.update(|p| p.current = parts.last().cloned().unwrap_or_default());
        match self.write(m, &parts, data) {
            Ok(()) => self.control.update(|p| p.files_done += 1),
            Err(_) if self.control.cancelled() => return Ok(Flow::Stop),
            Err(e) => self.errors.push(format!("«{}»: {e}", m.raw)),
        }
        Ok(Flow::Go)
    }

    /// The place of `parts` below `dest`, with the folders on the way made.
    /// Nothing on the way may be a link: what an earlier entry planted
    /// would take the next ones anywhere.
    fn place(&self, parts: &[String]) -> io::Result<PathBuf> {
        let mut at = self.dest.to_path_buf();
        for part in &parts[..parts.len() - 1] {
            at.push(part);
            match fs::symlink_metadata(&at) {
                Ok(m) if m.file_type().is_symlink() => return Err(io::Error::other(tr(self.lang, why_text("through")))),
                Ok(m) if m.is_dir() => {}
                Ok(_) => return Err(io::Error::other(tr(self.lang, "hay un archivo donde iba una carpeta."))),
                Err(_) => fs::create_dir(&at)?,
            }
        }
        at.push(&parts[parts.len() - 1]);
        Ok(at)
    }

    /// Makes room at `at`: a file or a link there goes (a later entry of
    /// the same name wins, and nothing is ever written through a link); a
    /// real folder stays, and is an error for anything but a folder.
    fn clear(&self, at: &Path) -> io::Result<()> {
        match fs::symlink_metadata(at) {
            Ok(m) if m.is_dir() => Err(io::Error::other(tr(self.lang, "hay una carpeta donde iba un archivo."))),
            Ok(_) => fs::remove_file(at),
            Err(_) => Ok(()),
        }
    }

    fn write(&mut self, m: &Member, parts: &[String], data: &mut dyn Read) -> io::Result<()> {
        let at = self.place(parts)?;
        match &m.what {
            What::Dir => match fs::symlink_metadata(&at) {
                Ok(meta) if meta.is_dir() => Ok(()),
                Ok(_) => {
                    fs::remove_file(&at)?;
                    fs::create_dir(&at)
                }
                Err(_) => fs::create_dir(&at),
            },
            What::File => {
                if m.encrypted {
                    return Err(io::Error::other(tr(self.lang, "Está cifrado: hace falta la contraseña.")));
                }
                self.clear(&at)?;
                let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&at)?;
                let copied = self.copy(data, &mut file);
                if let Err(e) = copied {
                    drop(file);
                    let _ = fs::remove_file(&at);
                    return Err(e);
                }
                if m.mtime > 0 {
                    let _ = file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(m.mtime as u64));
                }
                #[cfg(unix)]
                if let Some(mode) = m.mode {
                    use std::os::unix::fs::PermissionsExt as _;
                    // Who may read, write and run it, and no more: setuid,
                    // setgid and the sticky bit do not come out of an archive.
                    let _ = file.set_permissions(fs::Permissions::from_mode(mode & 0o777));
                }
                Ok(())
            }
            What::Link(target) => {
                if self.count_output {
                    // In a zip what a link says is its content, and is in
                    // the total the archive gives.
                    self.control.update(|p| p.bytes_done += target.len() as u64);
                }
                if !safe_link(parts, target, self.windows) {
                    return Err(io::Error::other(tr(self.lang, why_text("link"))));
                }
                self.clear(&at)?;
                crate::jobs::symlink(Path::new(target), &at, false)?;
                self.links.push(at);
                Ok(())
            }
            What::Hard(target) => {
                // The other name of a file already unpacked: found the same
                // careful way, and it must be a plain file of ours.
                let Ok(other) = safe_path(target, self.windows) else {
                    return Err(io::Error::other(tr(self.lang, why_text("link"))));
                };
                let from = self.place(&other)?;
                if !fs::symlink_metadata(&from).is_ok_and(|m| m.is_file()) {
                    return Err(io::Error::other(tr(self.lang, why_text("link"))));
                }
                self.clear(&at)?;
                fs::hard_link(&from, &at).or_else(|_| fs::copy(&from, &at).map(|_| ()))
            }
            What::Other => Err(io::Error::other(tr(self.lang, "no es un archivo ni una carpeta."))),
        }
    }

    fn copy(&self, data: &mut dyn Read, file: &mut File) -> io::Result<()> {
        let mut block = vec![0u8; BLOCK];
        loop {
            if self.control.cancelled() {
                return Err(stopped());
            }
            let n = data.read(&mut block)?;
            if n == 0 {
                return Ok(());
            }
            file.write_all(&block[..n])?;
            if self.count_output {
                self.control.update(|p| p.bytes_done += n as u64);
            }
        }
    }

    /// The last look: a link that, as things ended up, leads out of the
    /// folder is taken away. The text of each was checked when it was made,
    /// but two links can add up to what neither says.
    fn drop_escaping_links(&mut self) {
        let Ok(root) = fs::canonicalize(self.dest) else { return };
        for link in std::mem::take(&mut self.links) {
            if fs::canonicalize(&link).is_ok_and(|real| !real.starts_with(&root)) {
                let _ = fs::remove_file(&link);
                let shown = link.strip_prefix(self.dest).unwrap_or(&link).to_string_lossy().into_owned();
                self.errors.push(self.refusal(&shown, "link"));
            }
        }
    }
}

fn why_text(why: &str) -> &'static str {
    match why {
        "absolute" => "su ruta es absoluta.",
        "climbs" => "su ruta sale de la carpeta con «..».",
        "name" => "su nombre no se puede usar en este sistema.",
        "through" => "su ruta pasa por un enlace.",
        _ => "es un enlace que apunta fuera de la carpeta.",
    }
}

fn links_below(dir: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        match e.file_type() {
            Ok(t) if t.is_symlink() => into.push(e.path()),
            Ok(t) if t.is_dir() => links_below(&e.path(), into),
            _ => {}
        }
    }
}

/// Unpacks the archive at `archive` into the folder `dest`, which is there
/// and is ours. Returns the lines of what went wrong.
fn unpack_file(archive: &Path, dest: &Path, lang: Lang, control: &Control) -> Vec<String> {
    let Some(format) = Format::of_file(archive) else {
        return vec![tr(lang, "No es un comprimido que Luna sepa leer.").to_string()];
    };
    let mut un = Unpacker {
        dest,
        control,
        lang,
        windows: cfg!(windows),
        count_output: format == Format::Zip,
        errors: Vec::new(),
        links: Vec::new(),
    };
    let size = fs::metadata(archive).map_or(0, |m| m.len());
    if format.external() {
        let found = match (seven_zip_program(), format) {
            (Some(p), _) => Some(Cmd::new(p).args(seven_zip_extract_args(archive, dest))),
            (None, Format::Rar) if proc::find_program("unrar").is_some() => Some(Cmd::new("unrar").args(unrar_extract_args(archive, dest))),
            _ => None,
        };
        let Some(cmd) = found else { return vec![missing("7z", lang)] };
        match proc::run(&cmd, None, None, Some(control)) {
            Ok(out) if out.ok() || out.cancelled => {}
            Ok(out) => un.errors.push(proc::last_lines(&(out.stdout_text() + &out.stderr_text()), 3)),
            Err(RunError::Missing(p)) => un.errors.push(missing(&p, lang)),
            Err(RunError::Io(e)) => un.errors.push(e),
        }
        // The program wrote the files, not us: at least no link of its
        // making is left pointing out of the folder.
        links_below(dest, &mut un.links);
    } else {
        let result = match format {
            Format::Zip => {
                // A zip says at its end what it holds: the totals are known.
                if let Ok(zip) = File::open(archive)
                    .map_err(zip::result::ZipError::Io)
                    .and_then(|f| zip::ZipArchive::new(BufReader::new(f)))
                {
                    let total = zip.len() as u64;
                    let bytes = zip.decompressed_size().map_or(0, |b| b.min(u64::MAX as u128) as u64);
                    control.update(|p| {
                        p.files_total = total;
                        p.bytes_total = bytes;
                    });
                }
                walk_zip(archive, &mut |m, data| un.member(m, data))
            }
            // A tar is read once from start to end: how far through the
            // file we are is all the progress there is.
            tar => File::open(archive).and_then(|f| {
                control.update(|p| p.bytes_total = size);
                let counted = Meter { inner: f, control };
                walk_tar(decoder(tar, BufReader::with_capacity(BLOCK, counted))?, &mut |m, data| un.member(m, data))
            }),
        };
        if let (Err(e), false) = (result, control.cancelled()) {
            un.errors.push(e.to_string());
        }
    }
    un.drop_escaping_links();
    un.errors
}

/// The same for a tar that comes down a pipe (GPG-21).
pub(crate) fn unpack_stream(reader: impl Read, dest: &Path, lang: Lang, control: &Control) -> Vec<String> {
    let mut un = Unpacker {
        dest,
        control,
        lang,
        windows: cfg!(windows),
        count_output: true,
        errors: Vec::new(),
        links: Vec::new(),
    };
    let result = walk_stream(reader, &mut |m, data| un.member(m, data));
    if let (Err(e), false) = (result, control.cancelled()) {
        un.errors.push(e.to_string());
    }
    un.drop_escaping_links();
    un.errors
}

/// GPG-22, and the same for «Extraer aquí»: a folder that holds nothing but
/// one real folder called `name` loses that level (`fotos/fotos` becomes
/// `fotos`), going through `NAME.luna-PID` beside it. `name` is what the
/// folder was meant to be called, which a `(copia)` may have changed.
pub fn unnest(folder: &Path, name: &str) -> io::Result<bool> {
    let mut entries = fs::read_dir(folder)?;
    let (Some(Ok(only)), None) = (entries.next(), entries.next()) else {
        return Ok(false);
    };
    if only.file_name().to_string_lossy() != name || !only.file_type()?.is_dir() {
        return Ok(false);
    }
    let mut aside = folder.as_os_str().to_os_string();
    aside.push(format!(".luna-{}", std::process::id()));
    let aside = PathBuf::from(aside);
    crate::jobs::rename_to_free(&only.path(), &aside)?;
    // If the rest fails the inner folder is put back: nothing is lost.
    if let Err(e) = fs::remove_dir(folder).and_then(|()| fs::rename(&aside, folder)) {
        if !folder.exists() {
            let _ = fs::create_dir(folder);
        }
        let _ = fs::rename(&aside, only.path());
        return Err(e);
    }
    Ok(true)
}

/// ARC-22, ARC-23: unpacks `archive` into a **new folder of its own** in
/// `into`, never scattered over it. Meant for a thread of its own: it
/// reports through `control` and stops when that is cancelled, leaving what
/// was already unpacked. Nothing is asked: what needs a password is an error.
pub fn extract(archive: &Path, into: &Path, lang: Lang, control: &Control) -> Outcome {
    let mut outcome = Outcome::default();
    let wanted = extract_folder_name(&name_of(archive));
    let dest = into.join(unique_name(into, &wanted, lang));
    if let Err(e) = fs::create_dir(&dest) {
        outcome.errors.push(e.to_string());
        return outcome;
    }
    outcome.errors = unpack_file(archive, &dest, lang, control);
    outcome.cancelled = control.cancelled();
    if !outcome.cancelled {
        let _ = unnest(&dest, &wanted);
    }
    // Something came out unless the folder is empty; refused entries are
    // errors, but what was unpacked was unpacked.
    let empty = fs::read_dir(&dest).map_or(true, |mut d| d.next().is_none());
    outcome.ok = !outcome.cancelled && !(empty && !outcome.errors.is_empty());
    outcome.created = Some(dest);
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-arc-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn s(v: &[OsString]) -> Vec<String> {
        v.iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    /// A folder with a bit of everything: text, a big file, a subfolder, a
    /// name with spaces and accents, and a link.
    fn sample(d: &Path) -> PathBuf {
        let src = d.join("cosas");
        fs::create_dir_all(src.join("sub/más honda")).unwrap();
        fs::write(src.join("a.txt"), b"hola").unwrap();
        fs::write(src.join("sub/b con espacios.txt"), b"adios").unwrap();
        fs::write(src.join("sub/más honda/grande.bin"), vec![7u8; 300_000]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("a.txt", src.join("enlace")).unwrap();
        src
    }

    /// A tar with whatever names and links are asked for: the `tar` crate
    /// refuses to write the dangerous ones, so the headers are filled by hand.
    fn evil_tar(entries: &[(&str, tar::EntryType, &str, &[u8])]) -> Vec<u8> {
        let mut b = tar::Builder::new(Vec::new());
        for (name, kind, link, data) in entries {
            let mut h = tar::Header::new_old();
            h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
            h.as_old_mut().linkname[..link.len()].copy_from_slice(link.as_bytes());
            h.set_entry_type(*kind);
            h.set_mode(0o644);
            h.set_mtime(1_700_000_000);
            h.set_size(data.len() as u64);
            h.set_cksum();
            b.append(&h, *data).unwrap();
        }
        b.into_inner().unwrap()
    }

    #[test]
    fn arc_01_formats_by_content_and_by_name() {
        assert_eq!(Format::sniff(b"PK\x03\x04...."), Some(Format::Zip));
        assert_eq!(Format::sniff(&[0x1f, 0x8b, 8]), Some(Format::TarGz));
        assert_eq!(Format::sniff(&[0xfd, b'7', b'z', b'X', b'Z', 0]), Some(Format::TarXz));
        assert_eq!(Format::sniff(&[0x28, 0xb5, 0x2f, 0xfd]), Some(Format::TarZst));
        assert_eq!(Format::sniff(b"BZh9"), Some(Format::TarBz2));
        assert_eq!(Format::sniff(&[b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c]), Some(Format::SevenZ));
        assert_eq!(Format::sniff(b"Rar!\x1a\x07\x01"), Some(Format::Rar));
        assert_eq!(Format::sniff(b"hola"), None);
        assert_eq!(Format::sniff(&evil_tar(&[("a", tar::EntryType::Regular, "", b"x")])), None); // an old tar has no mark
        assert_eq!(Format::of_name("Fotos.TAR.GZ"), Some(Format::TarGz));
        assert_eq!(Format::of_name("x.tgz"), Some(Format::TarGz));
        assert_eq!(Format::of_name("x.tar"), Some(Format::Tar));
        assert_eq!(Format::of_name("x.cbz"), Some(Format::Zip));
        assert_eq!(Format::of_name("x.rar"), Some(Format::Rar));
        assert_eq!(Format::of_name("x.txt"), None);
        // The content wins over a name that lies.
        let d = temp("formats");
        fs::write(d.join("mentira.zip"), [0x1f, 0x8b, 8, 0]).unwrap();
        assert_eq!(Format::of_file(&d.join("mentira.zip")), Some(Format::TarGz));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn arc_02_paths_as_shown() {
        assert_eq!(normalize("./a/b/").as_deref(), Some("a/b"));
        assert_eq!(normalize("/././/a").as_deref(), Some("a"));
        assert_eq!(normalize("a//").as_deref(), Some("a"));
        assert_eq!(normalize("./"), None);
        assert_eq!(normalize("."), None);
        assert_eq!(normalize(""), None);
        // `..` stays: the text is never used to write.
        assert_eq!(normalize("../../etc/passwd").as_deref(), Some("../../etc/passwd"));
        assert_eq!(normalize(".oculto").as_deref(), Some(".oculto"));
    }

    #[test]
    fn arc_23_paths_that_are_refused() {
        let ok = |v: &[&str]| Ok(v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(safe_path("a/b.txt", false), ok(&["a", "b.txt"]));
        assert_eq!(safe_path("./a//b/", false), ok(&["a", "b"]));
        assert_eq!(safe_path("/etc/passwd", false), Err(Refused::Absolute));
        assert_eq!(safe_path("../x", false), Err(Refused::Climbs));
        assert_eq!(safe_path("a/../../x", false), Err(Refused::Climbs));
        assert_eq!(safe_path("a/..", false), Err(Refused::Climbs));
        assert_eq!(safe_path("a\0b", false), Err(Refused::BadName));
        assert_eq!(safe_path("./", false), Err(Refused::Nothing));
        // On Linux these are odd names and no more.
        assert_eq!(safe_path("C:\\x", false), ok(&["C:\\x"]));
        assert_eq!(safe_path("..\\x", false), ok(&["..\\x"]));
        // On Windows they are a drive, a server, a climb and a device.
        assert_eq!(safe_path("C:\\Windows\\x", true), Err(Refused::Absolute));
        assert_eq!(safe_path("c:x", true), Err(Refused::Absolute));
        assert_eq!(safe_path("\\\\server\\share\\x", true), Err(Refused::Absolute));
        assert_eq!(safe_path("a\\..\\..\\x", true), Err(Refused::Climbs));
        assert_eq!(safe_path("a/NUL.txt", true), Err(Refused::BadName));
        assert_eq!(safe_path("a/b:stream", true), Err(Refused::BadName));
        assert_eq!(safe_path("a/fin./x", true), Err(Refused::BadName));
        assert_eq!(safe_path("a\\b.txt", true), ok(&["a", "b.txt"]));
    }

    #[test]
    fn arc_23_links_that_are_refused() {
        let at = |p: &str| p.split('/').map(String::from).collect::<Vec<_>>();
        assert!(safe_link(&at("enlace"), "a.txt", false));
        assert!(safe_link(&at("sub/enlace"), "../a.txt", false));
        assert!(safe_link(&at("sub/enlace"), "./otra/../b", false));
        assert!(!safe_link(&at("enlace"), "/etc/passwd", false));
        assert!(!safe_link(&at("enlace"), "../fuera", false));
        assert!(!safe_link(&at("sub/enlace"), "../../fuera", false));
        assert!(!safe_link(&at("sub/enlace"), "x/../../../fuera", false));
        assert!(!safe_link(&at("enlace"), "", false));
        assert!(!safe_link(&at("enlace"), "C:\\Windows", true));
        assert!(!safe_link(&at("enlace"), "\\\\server\\x", true));
        assert!(!safe_link(&at("enlace"), "..\\fuera", true));
    }

    #[test]
    fn arc_08_name_of_a_member_taken_out() {
        assert_eq!(member_file_name("a/b/informe.pdf", false), "informe.pdf");
        assert_eq!(member_file_name("informe.pdf", false), "informe.pdf");
        assert_eq!(member_file_name("a/b/", false), "b");
        assert_eq!(member_file_name("", false), "archivo");
        assert_eq!(member_file_name("a/..", false), "archivo");
        assert_eq!(member_file_name(".", false), "archivo");
        // Windows: `\` parts the path too, `:` goes, and reserved names.
        assert_eq!(member_file_name("a\\b\\c.txt", true), "c.txt");
        assert_eq!(member_file_name("a/b:c.txt", true), "b_c.txt");
        assert_eq!(member_file_name("a/NUL", true), "archivo");
        assert_eq!(member_file_name("a\\b\\c.txt", false), "a\\b\\c.txt");
    }

    /// ARC-20 to 23, every format written here: what goes in comes out the same.
    #[test]
    fn arc_21_23_pack_and_unpack_each_format() {
        for pack in [Pack::Zip, Pack::TarGz, Pack::TarXz, Pack::TarZst] {
            let d = temp(&format!("round{}", pack.extension()));
            let src = sample(&d);
            let control = Control::default();
            let packed = compress(std::slice::from_ref(&src), &d, pack, Lang::Es, &control);
            assert_eq!((packed.ok, &packed.errors, packed.cancelled), (true, &vec![], false), "{pack:?}");
            let archive = d.join(format!("cosas{}", pack.extension()));
            assert_eq!(packed.created.as_deref(), Some(archive.as_path()));
            assert_eq!(pack_status(Some(&packed), Lang::Es), format!("Creado «cosas{}»", pack.extension()));
            // The whole of it was counted.
            let p = control.progress();
            assert!(p.files_done == p.files_total && p.files_total >= 6 && p.bytes_done >= 300_009, "{pack:?} {p:?}");
            // Told by its content, whatever its name.
            assert_eq!(Format::of_file(&archive).map(|f| f == Format::of_name(pack.extension()).unwrap()), Some(true));

            let listing = list(&archive, LIMIT, Lang::Es);
            assert_eq!(listing.error, "");
            let paths: Vec<&str> = listing.items.iter().map(|i| i.path.as_str()).collect();
            assert!(paths.contains(&"cosas/sub/más honda/grande.bin") && paths.contains(&"cosas/a.txt"), "{paths:?}");
            let big = listing.items.iter().find(|i| i.path.ends_with("grande.bin")).unwrap();
            assert_eq!((big.size, big.is_dir, big.encrypted), (300_000, false, false));
            assert!(big.mtime > 1_600_000_000);
            assert!(listing.items.iter().any(|i| i.path == "cosas/sub" && i.is_dir));

            // Unpacked into a folder of its own; `cosas` was taken, and
            // `cosas (copia)/cosas` loses the repeated level.
            let control = Control::default();
            let out = extract(&archive, &d, Lang::Es, &control);
            assert_eq!((out.ok, &out.errors), (true, &vec![]), "{pack:?}");
            let dest = d.join("cosas (copia)");
            assert_eq!(out.created.as_deref(), Some(dest.as_path()));
            assert_eq!(extract_status(Some(&out), Lang::Es), "Extraído en «cosas (copia)»");
            assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"hola");
            assert_eq!(fs::read(dest.join("sub/b con espacios.txt")).unwrap(), b"adios");
            assert_eq!(fs::read(dest.join("sub/más honda/grande.bin")).unwrap(), vec![7u8; 300_000]);
            assert!(control.progress().bytes_done > 0);
            #[cfg(unix)]
            {
                // A link inside the folder comes out as the link it was.
                assert_eq!(fs::read_link(dest.join("enlace")).unwrap(), Path::new("a.txt"));
                // The date of the file is kept.
                let old = fs::metadata(src.join("a.txt")).unwrap().modified().unwrap();
                let new = fs::metadata(dest.join("a.txt")).unwrap().modified().unwrap();
                let apart = old.duration_since(new).or_else(|_| new.duration_since(old)).unwrap();
                assert!(apart.as_secs() <= 2, "{pack:?}");
            }
            fs::remove_dir_all(&d).unwrap();
        }
    }

    #[test]
    fn arc_20_names_of_the_new_archive() {
        let p = |v: &[&str]| v.iter().map(PathBuf::from).collect::<Vec<_>>();
        let folder = Path::new("/home/ana/Viaje a Roma");
        assert_eq!(pack_base_name(&p(&["/home/ana/Viaje a Roma/foto.final.jpg"]), folder, Lang::Es), "foto.final");
        assert_eq!(pack_base_name(&p(&["/x/carpeta"]), folder, Lang::Es), "carpeta");
        assert_eq!(pack_base_name(&p(&["/x/a", "/x/b"]), folder, Lang::Es), "Viaje a Roma");
        assert_eq!(pack_base_name(&p(&["/a", "/b"]), Path::new("/"), Lang::Es), "archivo");
        assert_eq!(pack_base_name(&p(&["/a", "/b"]), Path::new("/"), Lang::En), "archive");
        assert_eq!(pack_question(&p(&["/x/a", "/x/b"]), folder, Lang::Es), "Formato de «Viaje a Roma»:");
        // `.zip` is the one offered first.
        assert_eq!(Pack::ALL.map(Pack::extension), [".zip", ".tar.gz", ".tar.xz", ".tar.zst", ".7z"]);
        // The name is one nothing has.
        let d = temp("names");
        fs::write(d.join("a.txt"), b"1").unwrap();
        fs::write(d.join("a.zip"), b"ocupado").unwrap();
        let out = compress(&[d.join("a.txt")], &d, Pack::Zip, Lang::Es, &Control::default());
        assert_eq!(out.created, Some(d.join("a (copia).zip")));
        assert_eq!(fs::read(d.join("a.zip")).unwrap(), b"ocupado");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn arc_21_23_what_7z_and_unrar_are_asked() {
        assert_eq!(
            s(&seven_zip_add_args(Path::new("/d/sal ida.7z"), &["a b.txt".into(), "-rf".into()])),
            ["a", "-y", "-bd", "/d/sal ida.7z", "--", "a b.txt", "-rf"]
        );
        assert_eq!(
            s(&seven_zip_extract_args(Path::new("/d/x.rar"), Path::new("/d/x"))),
            ["x", "-y", "-bd", "-o/d/x", "--", "/d/x.rar"]
        );
        assert_eq!(
            s(&seven_zip_list_args(Path::new("-raro.7z"))),
            ["l", "-slt", "-ba", "-sccUTF-8", "--", "-raro.7z"]
        );
        assert_eq!(
            s(&seven_zip_member_args(Path::new("x.7z"), "a/*.txt")),
            ["x", "-so", "-y", "-bd", "-spd", "--", "x.7z", "a/*.txt"]
        );
        let unrar = s(&unrar_extract_args(Path::new("/d/x.rar"), Path::new("/d/x")));
        assert_eq!(&unrar[..6], ["x", "-y", "-p-", "-idq", "--", "/d/x.rar"]);
        assert!(unrar[6].starts_with("/d/x") && unrar[6].len() == 5);
    }

    #[test]
    fn arc_02_what_7z_lists() {
        let text = "Path = fotos\nFolder = +\nSize = 0\nPacked Size = 0\nModified = 2024-03-05 10:20:30\nAttributes = D_ drwxr-xr-x\nEncrypted = -\n\n\
                    Path = fotos\\a b.jpg\nFolder = -\nSize = 1234\nPacked Size = \nModified = 2024-03-05 10:20:31.1234567\nAttributes = A_ -rw-r--r--\nEncrypted = +\n\n\
                    Path = suelto.txt\nSize = 5\nAttributes = A\n";
        let l = parse_seven_zip_list(text, LIMIT);
        assert_eq!(l.items.len(), 3);
        assert_eq!((l.items[0].path.as_str(), l.items[0].is_dir, l.items[0].size), ("fotos", true, 0));
        assert_eq!(
            (l.items[1].path.as_str(), l.items[1].is_dir, l.items[1].size, l.items[1].encrypted),
            ("fotos/a b.jpg", false, 1234, true)
        );
        assert_eq!(l.items[1].mtime - l.items[0].mtime, 1);
        assert_eq!((l.items[2].path.as_str(), l.items[2].mtime, l.items[2].is_dir), ("suelto.txt", 0, false));
        assert!(l.encrypted && !l.truncated);
        // The block about the archive itself is not an entry; the limit holds.
        let with_header = format!("Path = x.7z\nType = 7z\nPhysical Size = 99\n\n{text}");
        assert_eq!(parse_seven_zip_list(&with_header, LIMIT).items.len(), 3);
        let cut = parse_seven_zip_list(text, 2);
        assert_eq!((cut.items.len(), cut.truncated), (2, true));
    }

    /// FALLO-36: with no `7z`, packing ends at once and says what is missing.
    #[test]
    fn fallo_36_7z_missing_is_said() {
        if seven_zip_program().is_some() {
            return; // there is one here: the other tests cover it
        }
        let d = temp("no7z");
        fs::write(d.join("a.txt"), b"1").unwrap();
        let out = compress(&[d.join("a.txt")], &d, Pack::SevenZ, Lang::Es, &Control::default());
        assert_eq!(
            (out.ok, out.created.clone(), out.errors.clone()),
            (false, None, vec!["Falta el programa «7z».".to_string()])
        );
        assert_eq!(pack_status(Some(&out), Lang::Es), "Error al comprimir");
        assert_eq!(pack_status(None, Lang::Es), "Comprimiendo…");
        assert!(!d.join("a.7z").exists());
        // The same unpacking: the folder is there, selected, and the reason said.
        fs::write(d.join("b.7z"), [b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, 0, 4]).unwrap();
        let out = extract(&d.join("b.7z"), &d, Lang::Es, &Control::default());
        assert_eq!(
            (out.ok, out.created.clone(), out.errors.clone()),
            (false, Some(d.join("b")), vec!["Falta el programa «7z».".to_string()])
        );
        assert_eq!(extract_status(Some(&out), Lang::Es), "Error al extraer");
        assert_eq!(list(&d.join("b.7z"), LIMIT, Lang::Es).error, "Falta el programa «7z».");
        fs::remove_dir_all(&d).unwrap();
    }

    /// FALLO-36: items of several folders keep their paths from the folder
    /// they share.
    #[test]
    fn fallo_36_items_of_several_folders() {
        let d = temp("several");
        fs::create_dir_all(d.join("uno/dentro")).unwrap();
        fs::create_dir_all(d.join("dos")).unwrap();
        fs::write(d.join("uno/dentro/a.txt"), b"a").unwrap();
        fs::write(d.join("dos/b.txt"), b"b").unwrap();
        let sources = [d.join("uno/dentro/a.txt"), d.join("dos/b.txt")];
        assert_eq!(common_folder(&sources), d);
        assert_eq!(common_folder(&[d.join("uno/x"), d.join("uno/y")]), d.join("uno"));
        let name = name_of(&d);
        let out = compress(&sources, &d, Pack::TarGz, Lang::Es, &Control::default());
        assert!(out.ok, "{:?}", out.errors);
        let listing = list(&d.join(format!("{name}.tar.gz")), LIMIT, Lang::Es);
        let paths: Vec<&str> = listing.items.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(paths, ["uno/dentro/a.txt", "dos/b.txt"]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn arc_22_folder_of_its_own() {
        assert_eq!(extract_folder_name("fotos.tar.gz"), "fotos");
        assert_eq!(extract_folder_name("Fotos.TAR.XZ"), "Fotos");
        assert_eq!(extract_folder_name("v1.2.zip"), "v1.2");
        assert_eq!(extract_folder_name("x.tgz"), "x");
        assert_eq!(extract_folder_name("x.tar"), "x");
        assert_eq!(extract_folder_name("x.7z"), "x");
        assert_eq!(extract_folder_name("x.rar"), "x");
        assert_eq!(extract_folder_name("libro.cbz"), "libro.cbz");
        assert_eq!(extract_folder_name(".zip"), ".zip");
        for mime in [
            "application/zip",
            "application/x-tar",
            "application/x-compressed-tar",
            "application/x-7z-compressed",
            "application/vnd.rar",
        ] {
            assert!(is_archive_mime(mime), "{mime}");
        }
        assert!(!is_archive_mime("text/plain") && !is_archive_mime("application/pdf"));

        // Loose files never land in the current folder.
        let d = temp("own-folder");
        fs::write(d.join("a.txt"), b"a").unwrap();
        fs::write(d.join("b.txt"), b"b").unwrap();
        let packed = compress(&[d.join("a.txt"), d.join("b.txt")], &d, Pack::Zip, Lang::Es, &Control::default());
        let archive = packed.created.unwrap();
        fs::rename(&archive, d.join("suelto.zip")).unwrap();
        let before: Vec<_> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name()).collect();
        let out = extract(&d.join("suelto.zip"), &d, Lang::Es, &Control::default());
        assert_eq!(out.created, Some(d.join("suelto")));
        assert!(d.join("suelto/a.txt").is_file() && d.join("suelto/b.txt").is_file());
        assert_eq!(fs::read_dir(&d).unwrap().count(), before.len() + 1);
        // A second time it is another folder, not a merge.
        let again = extract(&d.join("suelto.zip"), &d, Lang::Es, &Control::default());
        assert_eq!(again.created, Some(d.join("suelto (copia)")));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn gpg_22_one_level_less() {
        let d = temp("unnest");
        // Only one real folder of the same name: it comes up.
        fs::create_dir_all(d.join("fotos/fotos/roma")).unwrap();
        fs::write(d.join("fotos/fotos/a.jpg"), b"a").unwrap();
        assert!(unnest(&d.join("fotos"), "fotos").unwrap());
        assert!(d.join("fotos/a.jpg").is_file() && d.join("fotos/roma").is_dir() && !d.join("fotos/fotos").exists());
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "nothing is left beside it");
        // Another name, something beside it, or a file: it stays.
        fs::create_dir_all(d.join("b/otra")).unwrap();
        assert!(!unnest(&d.join("b"), "b").unwrap());
        fs::create_dir_all(d.join("c/c")).unwrap();
        fs::write(d.join("c/leeme.txt"), b"x").unwrap();
        assert!(!unnest(&d.join("c"), "c").unwrap());
        fs::create_dir_all(d.join("e")).unwrap();
        fs::write(d.join("e/e"), b"a file").unwrap();
        assert!(!unnest(&d.join("e"), "e").unwrap());
        #[cfg(unix)]
        {
            // A link to a folder is not a real folder.
            fs::create_dir_all(d.join("f")).unwrap();
            std::os::unix::fs::symlink(d.join("b"), d.join("f/f")).unwrap();
            assert!(!unnest(&d.join("f"), "f").unwrap());
        }
        fs::remove_dir_all(&d).unwrap();
    }

    /// The archive is the attacker: nothing it names lands outside the new
    /// folder, and the rest of it is unpacked.
    #[test]
    fn arc_23_tar_cannot_write_outside() {
        use tar::EntryType as T;
        let d = temp("evil-tar");
        fs::create_dir_all(d.join("fuera")).unwrap();
        let outside = d.join("fuera/secreto.txt");
        fs::write(&outside, b"intacto").unwrap();
        let abs = d.join("fuera/absoluto.txt");
        let abs_text = abs.to_string_lossy().into_owned();
        let outside_dir = d.join("fuera").to_string_lossy().into_owned();
        let bytes = evil_tar(&[
            ("bueno.txt", T::Regular, "", b"bien"),
            ("../fuera/trepa.txt", T::Regular, "", b"mal"),
            ("a/../../fuera/trepa2.txt", T::Regular, "", b"mal"),
            (abs_text.as_str(), T::Regular, "", b"mal"),
            // A link to outside, then a file «inside» it.
            ("puente", T::Symlink, outside_dir.as_str(), b""),
            ("puente/secreto.txt", T::Regular, "", b"pisado"),
            // The same with a relative link.
            ("puente2", T::Symlink, "../fuera", b""),
            ("puente2/secreto.txt", T::Regular, "", b"pisado"),
            // A hard link to a file outside, to read it or to write over it.
            ("duro", T::Link, "../fuera/secreto.txt", b""),
            ("duro2", T::Link, outside.to_string_lossy().as_ref(), b""),
            // Two links that only together lead out: `dentro/arriba` is
            // `..` of `dentro`, fine; `salida` goes through it once more.
            ("dentro/", T::Directory, "", b""),
            ("dentro/arriba", T::Symlink, "..", b""),
            ("salida", T::Symlink, "dentro/arriba/..", b""),
            // A device.
            ("disco", T::Block, "", b""),
            // A good link, and a file after everything else.
            ("enlace-bueno", T::Symlink, "bueno.txt", b""),
            ("dentro/ultimo.txt", T::Regular, "", b"fin"),
        ]);
        fs::write(d.join("malo.tar"), &bytes).unwrap();
        let out = extract(&d.join("malo.tar"), &d, Lang::Es, &Control::default());
        let dest = d.join("malo");
        assert_eq!(out.created.as_deref(), Some(dest.as_path()));
        // What is good came out.
        assert_eq!(fs::read(dest.join("bueno.txt")).unwrap(), b"bien");
        assert_eq!(fs::read(dest.join("dentro/ultimo.txt")).unwrap(), b"fin");
        assert!(out.ok);
        // Nothing outside was made or touched.
        assert_eq!(fs::read(&outside).unwrap(), b"intacto");
        let in_outside: Vec<_> = fs::read_dir(d.join("fuera")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(in_outside, ["secreto.txt"]);
        assert!(!abs.exists());
        assert_eq!(fs::read_dir(&d).unwrap().count(), 3, "fuera, malo.tar and malo");
        // No link that leads out is left, nor the hard links, nor the device.
        for gone in ["duro", "duro2", "disco", "salida"] {
            assert!(fs::symlink_metadata(dest.join(gone)).is_err(), "{gone} is there");
        }
        // The links were not made, so what came «inside» them is in plain
        // folders of ours, which is where the archive said after all.
        for bridge in ["puente", "puente2"] {
            assert!(fs::symlink_metadata(dest.join(bridge)).unwrap().file_type().is_dir(), "{bridge}");
            assert_eq!(fs::read(dest.join(bridge).join("secreto.txt")).unwrap(), b"pisado");
        }
        #[cfg(unix)]
        {
            assert_eq!(fs::read_link(dest.join("enlace-bueno")).unwrap(), Path::new("bueno.txt"));
            assert_eq!(fs::read_link(dest.join("dentro/arriba")).unwrap(), Path::new(".."));
        }
        // And each refusal is told.
        let all = out.errors.join("\n");
        for word in [
            "../fuera/trepa.txt",
            "trepa2.txt",
            "absoluto.txt",
            "«puente»",
            "«puente2»",
            "«duro»",
            "«duro2»",
            "«disco»",
            "«salida»",
        ] {
            assert!(all.contains(word), "{word} not in:\n{all}");
        }
        assert!(all.contains("sale de la carpeta con «..»") && all.contains("es absoluta") && all.contains("apunta fuera"));
        assert_eq!(out.errors.len(), 9, "{all}");
        fs::remove_dir_all(&d).unwrap();
    }

    /// The same for a zip, whose names are written as given.
    #[test]
    fn arc_23_zip_cannot_write_outside() {
        let d = temp("evil-zip");
        fs::create_dir_all(d.join("fuera")).unwrap();
        fs::write(d.join("fuera/secreto.txt"), b"intacto").unwrap();
        let abs = d.join("fuera/absoluto.txt").to_string_lossy().into_owned();
        let outside_dir = d.join("fuera").to_string_lossy().into_owned();
        let mut zip = zip::ZipWriter::new(File::create(d.join("malo.zip")).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (name, data) in [
            ("bueno.txt", "bien"),
            ("../fuera/trepa.txt", "mal"),
            (abs.as_str(), "mal"),
            ("x/../../fuera/trepa2.txt", "mal"),
        ] {
            zip.start_file(name, o).unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        zip.add_symlink("puente", outside_dir.as_str(), o).unwrap();
        zip.start_file("puente/secreto.txt", o).unwrap();
        zip.write_all(b"pisado").unwrap();
        zip.add_symlink("puente2", "../fuera", o).unwrap();
        zip.add_symlink("enlace-bueno", "bueno.txt", o).unwrap();
        zip.finish().unwrap();
        // The archive does hold those names: the test tests something.
        let listing = list(&d.join("malo.zip"), LIMIT, Lang::Es);
        assert!(listing.items.iter().any(|i| i.path == "../fuera/trepa.txt"), "{:?}", listing.items);

        let out = extract(&d.join("malo.zip"), &d, Lang::Es, &Control::default());
        let dest = d.join("malo");
        assert_eq!(fs::read(dest.join("bueno.txt")).unwrap(), b"bien");
        assert_eq!(fs::read(d.join("fuera/secreto.txt")).unwrap(), b"intacto");
        assert_eq!(fs::read_dir(d.join("fuera")).unwrap().count(), 1);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 3);
        assert!(fs::symlink_metadata(dest.join("puente")).unwrap().file_type().is_dir());
        assert!(fs::symlink_metadata(dest.join("puente2")).is_err());
        #[cfg(unix)]
        assert_eq!(fs::read_link(dest.join("enlace-bueno")).unwrap(), Path::new("bueno.txt"));
        assert_eq!(out.errors.len(), 5, "{:?}", out.errors);
        fs::remove_dir_all(&d).unwrap();
    }

    /// setuid does not come out of an archive.
    #[cfg(unix)]
    #[test]
    fn arc_23_no_setuid_from_an_archive() {
        use std::os::unix::fs::PermissionsExt as _;
        let d = temp("setuid");
        let mut b = tar::Builder::new(Vec::new());
        let mut h = tar::Header::new_gnu();
        h.set_path("programa").unwrap();
        h.set_mode(0o4755);
        h.set_size(2);
        h.set_cksum();
        b.append(&h, &b"#!"[..]).unwrap();
        fs::write(d.join("p.tar"), b.into_inner().unwrap()).unwrap();
        let out = extract(&d.join("p.tar"), &d, Lang::Es, &Control::default());
        assert!(out.ok && out.errors.is_empty());
        assert_eq!(fs::metadata(d.join("p/programa")).unwrap().permissions().mode() & 0o7777, 0o755);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn arc_23_cancel_and_progress() {
        let d = temp("cancel");
        let src = sample(&d);
        // Stopped before it starts: nothing is left of the archive.
        let control = Control::default();
        control.cancel();
        for pack in [Pack::Zip, Pack::TarGz, Pack::TarXz, Pack::TarZst] {
            let out = compress(std::slice::from_ref(&src), &d, pack, Lang::Es, &control);
            assert_eq!(
                (out.ok, out.cancelled, out.created.clone(), out.errors.len()),
                (false, true, None, 0),
                "{pack:?}"
            );
            assert!(!d.join(format!("cosas{}", pack.extension())).exists());
            assert_eq!(pack_status(Some(&out), Lang::Es), "Cancelado.");
        }
        // Stopped half way, from another thread, as the window does: a big
        // file of noise, so that packing it takes a while.
        let mut noise = vec![0u8; 24 * 1024 * 1024];
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        for b in noise.iter_mut() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = x as u8;
        }
        fs::write(src.join("ruido.bin"), &noise).unwrap();
        let control = std::sync::Arc::new(Control::default());
        let other = control.clone();
        let stopper = std::thread::spawn(move || {
            let started = std::time::Instant::now();
            while other.progress().bytes_done < 1024 * 1024 && started.elapsed().as_secs() < 120 {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            other.cancel();
        });
        let out = compress(std::slice::from_ref(&src), &d, Pack::TarXz, Lang::Es, &control);
        stopper.join().unwrap();
        assert!(out.cancelled && !out.ok && out.created.is_none());
        assert!(!d.join("cosas.tar.xz").exists());
        let p = control.progress();
        assert!(p.bytes_total > 24 * 1024 * 1024 && p.bytes_done < p.bytes_total, "{p:?}");

        // Unpacking: stopped before it starts, the folder is there and empty.
        let packed = compress(std::slice::from_ref(&src), &d, Pack::Zip, Lang::Es, &Control::default());
        let archive = packed.created.unwrap();
        let control = Control::default();
        control.cancel();
        let out = extract(&archive, &d, Lang::Es, &control);
        assert!(out.cancelled && !out.ok);
        assert_eq!(fs::read_dir(out.created.as_ref().unwrap()).unwrap().count(), 0);
        assert_eq!(extract_status(Some(&out), Lang::Es), "Cancelado.");
        assert_eq!(extract_status(None, Lang::Es), "Extrayendo…");
        // And the totals of a zip are known from the start.
        let control = Control::default();
        let out = extract(&archive, &d, Lang::Es, &control);
        let p = control.progress();
        assert!(
            out.ok && p.bytes_total == p.bytes_done && p.bytes_total > 24 * 1024 * 1024 && p.files_total >= 7,
            "{p:?}"
        );
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn arc_03_04_limit_and_broken_archives() {
        let d = temp("limit");
        let many: Vec<(String, tar::EntryType, &str, &[u8])> = (0..30).map(|i| (format!("f{i:02}.txt"), tar::EntryType::Regular, "", &b"x"[..])).collect();
        let refs: Vec<(&str, tar::EntryType, &str, &[u8])> = many.iter().map(|(n, k, l, b)| (n.as_str(), *k, *l, *b)).collect();
        let bytes = evil_tar(&refs);
        fs::write(d.join("muchos.tar"), &bytes).unwrap();
        let all = list(&d.join("muchos.tar"), LIMIT, Lang::Es);
        assert_eq!((all.items.len(), all.truncated), (30, false));
        let cut = list(&d.join("muchos.tar"), 10, Lang::Es);
        assert_eq!((cut.items.len(), cut.truncated, cut.error.as_str()), (10, true, ""));
        assert_eq!(
            (LIMIT, LIMIT_PREVIEW, LIMIT_THUMBNAILS, MEMBER_MAX, BLOCK),
            (100_000, 50_000, 5_000, 8 << 20, 65_536)
        );
        // ARC-04: cut in the middle, what was read stays and nothing is said…
        fs::write(d.join("cortado.tar"), &bytes[..512 * 7 + 100]).unwrap();
        let half = list(&d.join("cortado.tar"), LIMIT, Lang::Es);
        assert!(!half.items.is_empty() && half.items.len() < 30 && half.error.is_empty(), "{half:?}");
        // …and with nothing read there is an error.
        fs::write(d.join("roto.zip"), b"PK\x03\x04 esto no es un zip").unwrap();
        let broken = list(&d.join("roto.zip"), LIMIT, Lang::Es);
        assert!(broken.items.is_empty() && !broken.error.is_empty());
        assert!(footer(&broken, Lang::Es, false).starts_with("No se puede leer el contenido. "));
        fs::write(d.join("nada.bin"), b"hola").unwrap();
        assert_eq!(list(&d.join("nada.bin"), LIMIT, Lang::Es).error, "No es un comprimido que Luna sepa leer.");
        assert!(!list(&d.join("no-existe.zip"), LIMIT, Lang::Es).error.is_empty());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn arc_05_06_one_member() {
        let d = temp("member");
        let bytes = evil_tar(&[
            ("./doc/a.txt", tar::EntryType::Regular, "", b"primero"),
            ("doc/a.txt", tar::EntryType::Regular, "", b"segundo"),
            ("doc/", tar::EntryType::Directory, "", b""),
        ]);
        fs::write(d.join("x.tar"), bytes).unwrap();
        let out = d.join("salida.txt");
        // The first entry of that name, as normalised.
        extract_member(&d.join("x.tar"), "doc/a.txt", &out, Lang::Es).unwrap();
        assert_eq!(fs::read(&out).unwrap(), b"primero");
        assert_eq!(read_member(&d.join("x.tar"), "doc/a.txt", MEMBER_MAX), b"primero");
        assert_eq!(read_member(&d.join("x.tar"), "doc/a.txt", 3), b"pri");
        // Not there (a folder is not a member to take out): the error, and no file.
        fs::remove_file(&out).unwrap();
        assert_eq!(
            extract_member(&d.join("x.tar"), "doc/b.txt", &out, Lang::Es),
            Err("No está en el comprimido.".into())
        );
        assert_eq!(extract_member(&d.join("x.tar"), "doc", &out, Lang::Es), Err("No está en el comprimido.".into()));
        assert!(!out.exists());
        assert!(read_member(&d.join("x.tar"), "doc/b.txt", MEMBER_MAX).is_empty());
        assert!(read_member(&d.join("no-existe.tar"), "a", MEMBER_MAX).is_empty());
        // ARC-12: the words around it.
        assert_eq!(member_opening_text("a.txt", Lang::Es), "Extrayendo «a.txt»…");
        assert_eq!(member_opened_text("a.txt", Lang::Es), "Abierto «a.txt» (copia temporal)");
        assert_eq!(
            member_failed_text(Some("No está en el comprimido."), Lang::Es),
            "No se pudo extraer: No está en el comprimido."
        );
        assert_eq!(member_failed_text(None, Lang::Es), "No se pudo extraer: no hay sitio para la copia temporal");
        fs::remove_dir_all(&d).unwrap();
    }

    /// A zip with a password: listed with its lock, and not unpacked.
    #[test]
    fn arc_04_05_encrypted_zip() {
        // `claro.txt` in the clear and `oculto.txt` marked as encrypted,
        // put together by hand below: nothing here can write a zip with a
        // password, and reading one is all that is asked.
        let d = temp("encrypted");
        let archive = d.join("con-clave.zip");
        fs::write(&archive, encrypted_zip()).unwrap();
        let l = list(&archive, LIMIT, Lang::Es);
        assert_eq!(l.error, "");
        let found: Vec<(&str, bool)> = l.items.iter().map(|i| (i.path.as_str(), i.encrypted)).collect();
        assert_eq!(found, [("claro.txt", false), ("oculto.txt", true)]);
        assert!(l.encrypted);
        let nodes = tree(&l, &NameOrder::new(Lang::Es));
        assert_eq!(nodes[1].label(), "oculto.txt  🔒");
        assert!(footer(&l, Lang::Es, false).ends_with("  ·  🔒 con contraseña"));
        let out = d.join("o.txt");
        assert_eq!(
            extract_member(&archive, "oculto.txt", &out, Lang::Es),
            Err("Está cifrado: hace falta la contraseña.".into())
        );
        assert!(!out.exists());
        assert!(read_member(&archive, "oculto.txt", MEMBER_MAX).is_empty());
        assert_eq!(read_member(&archive, "claro.txt", MEMBER_MAX), b"hola\n");
        // Unpacking takes what it can and says what it could not.
        let done = extract(&archive, &d, Lang::Es, &Control::default());
        assert_eq!(fs::read(d.join("con-clave/claro.txt")).unwrap(), b"hola\n");
        assert!(!d.join("con-clave/oculto.txt").exists());
        assert_eq!(done.errors, ["«oculto.txt»: Está cifrado: hace falta la contraseña."]);
        // With nothing to list, the footer says why.
        let none = Listing {
            encrypted: true,
            ..Listing::default()
        };
        assert_eq!(
            footer(&none, Lang::Es, false),
            "Comprimido cifrado: hace falta la contraseña para ver su contenido"
        );
        fs::remove_dir_all(&d).unwrap();
    }

    /// A zip of two stored files; the second has the «encrypted» bit set
    /// and twelve bytes of ZipCrypto header before its data.
    fn encrypted_zip() -> Vec<u8> {
        fn entry(name: &str, data: &[u8], crc: u32, flags: u16, real_size: u32) -> (Vec<u8>, Vec<u8>) {
            let mut local = Vec::new();
            local.extend_from_slice(b"PK\x03\x04");
            let mut common = Vec::new();
            common.extend_from_slice(&20u16.to_le_bytes()); // version needed
            common.extend_from_slice(&flags.to_le_bytes());
            common.extend_from_slice(&0u16.to_le_bytes()); // stored
            common.extend_from_slice(&0x6000u16.to_le_bytes()); // 12:00:00
            common.extend_from_slice(&0x5821u16.to_le_bytes()); // 2024-01-01
            common.extend_from_slice(&crc.to_le_bytes());
            common.extend_from_slice(&(data.len() as u32).to_le_bytes());
            common.extend_from_slice(&real_size.to_le_bytes());
            common.extend_from_slice(&(name.len() as u16).to_le_bytes());
            common.extend_from_slice(&0u16.to_le_bytes()); // extra
            local.extend_from_slice(&common);
            local.extend_from_slice(name.as_bytes());
            local.extend_from_slice(data);
            let mut central = Vec::new();
            central.extend_from_slice(b"PK\x01\x02");
            central.extend_from_slice(&0x031eu16.to_le_bytes()); // made on Unix
            central.extend_from_slice(&common);
            central.extend_from_slice(&[0u8; 2]); // comment
            central.extend_from_slice(&[0u8; 2]); // disk
            central.extend_from_slice(&[0u8; 2]); // internal attributes
            central.extend_from_slice(&(0o100644u32 << 16).to_le_bytes());
            (local, central)
        }
        let mut crc = flate2::Crc::new();
        crc.update(b"hola\n");
        let (l1, mut c1) = entry("claro.txt", b"hola\n", crc.sum(), 0, 5);
        let secret = [0x5au8; 12 + 6];
        let (l2, mut c2) = entry("oculto.txt", &secret, 0x1234_5678, 1, 6);
        c1.extend_from_slice(&0u32.to_le_bytes());
        c1.extend_from_slice(b"claro.txt");
        c2.extend_from_slice(&(l1.len() as u32).to_le_bytes());
        c2.extend_from_slice(b"oculto.txt");
        let mut zip = [l1.clone(), l2.clone()].concat();
        let start = zip.len() as u32;
        zip.extend_from_slice(&c1);
        zip.extend_from_slice(&c2);
        zip.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        zip.extend_from_slice(&2u16.to_le_bytes());
        zip.extend_from_slice(&2u16.to_le_bytes());
        zip.extend_from_slice(&((c1.len() + c2.len()) as u32).to_le_bytes());
        zip.extend_from_slice(&start.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip
    }

    #[test]
    fn arc_10_11_tree_and_footer() {
        let item = |path: &str, size: i64, is_dir: bool| Item {
            path: path.to_string(),
            size,
            mtime: 5,
            is_dir,
            encrypted: false,
        };
        let listing = Listing {
            items: vec![
                item("viaje/roma/b10.jpg", 100, false),
                item("viaje/roma/b2.jpg", 50, false),
                item("viaje/Leeme.txt", 7, false),
                item("viaje", 0, true),
                item("viaje/vacía", 0, true),
                item("viaje/sin-tamaño.bin", -1, false),
            ],
            ..Listing::default()
        };
        let order = NameOrder::new(Lang::Es);
        let nodes = tree(&listing, &order);
        // One root: the view shows it open.
        assert_eq!(nodes.len(), 1);
        let root = &nodes[0];
        assert_eq!((root.name.as_str(), root.is_dir, root.size, root.mtime), ("viaje", true, 157, 5));
        let names: Vec<&str> = root.children.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Leeme.txt", "roma", "sin-tamaño.bin", "vacía"]);
        // `roma` is in no entry of its own: it is made up, with the sum of its files.
        let roma = &root.children[1];
        assert_eq!((roma.is_dir, roma.size, roma.path.as_str(), roma.mtime), (true, 150, "viaje/roma", 0));
        // By name as people read it: 2 before 10.
        assert_eq!(roma.children.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["b2.jpg", "b10.jpg"]);
        assert_eq!(roma.children[0].path, "viaje/roma/b2.jpg");
        assert_eq!(root.children[2].size, -1);
        assert_eq!(root.children[0].label(), "Leeme.txt");

        assert_eq!(footer(&listing, Lang::Es, false), "4 archivos  ·  3 carpetas  ·  157 B sin comprimir");
        assert_eq!(footer(&listing, Lang::En, false), "4 files  ·  3 folders  ·  157 B uncompressed");
        let one = Listing {
            items: vec![item("d/a.txt", 1, false)],
            truncated: true,
            encrypted: true,
            ..Listing::default()
        };
        assert_eq!(
            footer(&one, Lang::Es, false),
            "1 archivo  ·  1 carpeta  ·  1 B sin comprimir  ·  solo los primeros 1  ·  🔒 con contraseña"
        );
        assert_eq!(footer_hint(Lang::Es), "Doble clic abre un archivo sin extraer el resto");
        assert_eq!(tree(&Listing::default(), &order), vec![]);
        // Several roots: none is opened by itself.
        let two = Listing {
            items: vec![item("b.txt", 1, false), item("a.txt", 1, false)],
            ..Listing::default()
        };
        assert_eq!(tree(&two, &order).iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["a.txt", "b.txt"]);
    }
}
