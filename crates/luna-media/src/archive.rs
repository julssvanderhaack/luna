//! Looking inside an archive without unpacking it (ARC-01 to 12, PRV-31
//! to 38): its list of entries, one member read into memory or written to a
//! file, the tree the preview shows, and the covers of comics and EPUB
//! books (THB-21 to 23).
//!
//! Luna 1.5.1 used libarchive for every format. Here zip (and what is a
//! zip inside: EPUB, CBZ, JAR, office documents), tar and tar.gz are read in
//! Rust; anything else (7z, rar, tar.xz, iso…) is handed to `bsdtar`,
//! libarchive's own program, when it is installed, which gives the names
//! but not sizes or dates. Without it those say they cannot be read.

use crate::i18n::tr;
use crate::run::{run, Cmd, RunError};
use crate::Cancel;
use luna_core::i18n::Lang;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// ARC-03: how many entries are listed at most.
pub const CAP_DEFAULT: usize = 100_000;
pub const CAP_PREVIEW: usize = 50_000;
pub const CAP_THUMBS: usize = 5_000;
/// ARC-06: how much of a member is read into memory unless told otherwise.
pub const READ_DEFAULT: u64 = 8 * 1024 * 1024;
/// THB-21, THB-23: how much of a cover is read.
pub const COVER_MAX: u64 = 40 * 1024 * 1024;

/// ARC-02: one entry of an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Normalised (see [`clean_path`]). It may still hold `..`: never use
    /// it to write to disk.
    pub path: String,
    /// −1 when the archive does not say.
    pub size: i64,
    /// Seconds; 0 when the archive does not say.
    pub mtime: i64,
    pub is_dir: bool,
    pub encrypted: bool,
}

/// ARC-02: what listing an archive gives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// ARC-03: there were more entries than asked for.
    pub truncated: bool,
    /// ARC-04: some entry, or the list itself, needs a password.
    pub encrypted: bool,
    /// ARC-04: only when not one entry could be read.
    pub error: String,
    /// The format is one only `bsdtar` reads, and it is not installed.
    pub needs_bsdtar: bool,
}

/// ARC-02: no `./` or `/` at the start, no `/` at the end, however many.
/// `..` stays.
pub fn clean_path(raw: &str) -> String {
    let mut p = raw;
    loop {
        if let Some(rest) = p.strip_prefix("./") {
            p = rest;
        } else if let Some(rest) = p.strip_prefix('/') {
            p = rest;
        } else {
            break;
        }
    }
    p.trim_end_matches('/').to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Zip,
    Tar,
    TarGz,
    /// Not read here: `bsdtar` is asked.
    Other,
}

fn format_of(path: &Path) -> io::Result<Format> {
    let mut f = File::open(path)?;
    let mut head = [0u8; 512];
    let mut n = 0;
    while n < head.len() {
        match f.read(&mut head[n..])? {
            0 => break,
            k => n += k,
        }
    }
    let head = &head[..n];
    Ok(if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        Format::Zip
    } else if head.starts_with(&[0x1f, 0x8b]) {
        Format::TarGz
    } else if head.len() >= 262 && &head[257..262] == b"ustar" {
        Format::Tar
    } else {
        Format::Other
    })
}

fn zip_mtime(t: Option<zip::DateTime>) -> i64 {
    use chrono::TimeZone as _;
    // Zip keeps the time of day of wherever it was made, with no zone:
    // taken as local, like every other program does.
    t.and_then(|t| {
        chrono::Local
            .with_ymd_and_hms(
                i32::from(t.year()),
                u32::from(t.month()),
                u32::from(t.day()),
                u32::from(t.hour()),
                u32::from(t.minute()),
                u32::from(t.second()),
            )
            .earliest()
    })
    .map_or(0, |d| d.timestamp())
}

fn list_zip(path: &Path, cap: usize, cancel: &Cancel, out: &mut Listing) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(BufReader::new(File::open(path).map_err(|e| e.to_string())?)).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        if cancel.cancelled() {
            break;
        }
        let Ok(f) = zip.by_index_raw(i) else {
            continue;
        };
        let p = clean_path(&f.name().unwrap_or_default());
        if p.is_empty() || p == "." {
            continue;
        }
        out.encrypted |= f.encrypted();
        out.entries.push(Entry {
            path: p,
            size: f.size() as i64,
            mtime: zip_mtime(f.last_modified()),
            is_dir: f.is_dir(),
            encrypted: f.encrypted(),
        });
        if out.entries.len() >= cap {
            out.truncated = true;
            break;
        }
    }
    Ok(())
}

fn open_tar(path: &Path, gz: bool) -> io::Result<tar::Archive<Box<dyn Read>>> {
    let file = BufReader::with_capacity(64 * 1024, File::open(path)?);
    let reader: Box<dyn Read> = if gz { Box::new(flate2::read::GzDecoder::new(file)) } else { Box::new(file) };
    Ok(tar::Archive::new(reader))
}

fn list_tar(path: &Path, gz: bool, cap: usize, cancel: &Cancel, out: &mut Listing) -> Result<(), String> {
    let mut tar = open_tar(path, gz).map_err(|e| e.to_string())?;
    for entry in tar.entries().map_err(|e| e.to_string())? {
        if cancel.cancelled() {
            break;
        }
        // ARC-04: an error half way keeps what was read.
        let entry = entry.map_err(|e| e.to_string())?;
        let p = clean_path(&String::from_utf8_lossy(&entry.path_bytes()));
        if p.is_empty() || p == "." {
            continue;
        }
        let h = entry.header();
        out.entries.push(Entry {
            path: p,
            size: h.size().map_or(-1, |s| s as i64),
            mtime: h.mtime().map_or(0, |t| t as i64),
            is_dir: h.entry_type().is_dir(),
            encrypted: false,
        });
        if out.entries.len() >= cap {
            out.truncated = true;
            break;
        }
    }
    Ok(())
}

/// The command that lists the names in an archive of any format
/// libarchive knows. Folders come with a `/` at the end.
pub fn bsdtar_list_command(path: &Path) -> Cmd {
    Cmd::new("bsdtar").arg("-tf").path(path)
}

/// The command that writes one member to the output. `raw_name` is the
/// name as listed, not the normalised one. bsdtar takes it for a pattern,
/// so what would mean something in one (`*`, `?`, `[`, `\`) is escaped.
pub fn bsdtar_read_command(path: &Path, raw_name: &str) -> Cmd {
    let mut exact = String::with_capacity(raw_name.len());
    for c in raw_name.chars() {
        if matches!(c, '*' | '?' | '[' | '\\') {
            exact.push('\\');
        }
        exact.push(c);
    }
    Cmd::new("bsdtar").arg("-xOf").path(path).arg("--").arg(exact)
}

const BSDTAR_TIME: Duration = Duration::from_secs(60);

fn bsdtar_names(path: &Path, cancel: &Cancel) -> Result<Vec<String>, RunError> {
    let out = run(&bsdtar_list_command(path), BSDTAR_TIME, cancel, 64 * 1024 * 1024)?;
    Ok(String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect())
}

fn list_other(path: &Path, cap: usize, cancel: &Cancel, out: &mut Listing) -> Result<(), String> {
    let names = bsdtar_names(path, cancel).map_err(|e| match e {
        RunError::Missing => {
            out.needs_bsdtar = true;
            String::new()
        }
        RunError::Failed { stderr, .. } => {
            if stderr.to_lowercase().contains("passphrase") || stderr.to_lowercase().contains("encrypt") {
                out.encrypted = true;
            }
            stderr
        }
        RunError::Timeout | RunError::Cancelled => String::new(),
    })?;
    for raw in names {
        let p = clean_path(&raw);
        if p.is_empty() || p == "." {
            continue;
        }
        out.entries.push(Entry {
            path: p,
            size: -1,
            mtime: 0,
            is_dir: raw.ends_with('/'),
            encrypted: false,
        });
        if out.entries.len() >= cap {
            out.truncated = true;
            break;
        }
    }
    Ok(())
}

/// ARC-02 to 04: the entries of the archive, at most `cap`.
pub fn list(path: &Path, cap: usize, cancel: &Cancel) -> Listing {
    let mut out = Listing::default();
    let result = match format_of(path) {
        Ok(Format::Zip) => list_zip(path, cap, cancel, &mut out),
        Ok(Format::Tar) => list_tar(path, false, cap, cancel, &mut out),
        Ok(Format::TarGz) => list_tar(path, true, cap, cancel, &mut out),
        Ok(Format::Other) => list_other(path, cap, cancel, &mut out),
        Err(e) => Err(e.to_string()),
    };
    if let Err(e) = result {
        // ARC-04: what was read stays, and then nothing is said.
        if out.entries.is_empty() {
            out.error = e;
        }
    }
    out
}

/// ARC-05: why a member could not be taken out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberError {
    /// «Está cifrado: hace falta la contraseña.»
    Encrypted,
    /// «No está en el comprimido.»
    NotThere,
    /// What the reader or the disk said.
    Other(String),
}

impl MemberError {
    pub fn text(&self, lang: Lang) -> String {
        match self {
            MemberError::Encrypted => tr(lang, "Está cifrado: hace falta la contraseña.").to_string(),
            MemberError::NotThere => tr(lang, "No está en el comprimido.").to_string(),
            MemberError::Other(e) => e.clone(),
        }
    }
}

/// Copies the first member whose normalised path is `inner` into `to`,
/// at most `max` bytes of it.
fn copy_member(path: &Path, inner: &str, max: u64, cancel: &Cancel, to: &mut dyn io::Write) -> Result<(), MemberError> {
    let other = |e: io::Error| MemberError::Other(e.to_string());
    match format_of(path).map_err(other)? {
        Format::Zip => {
            let file = BufReader::new(File::open(path).map_err(other)?);
            let mut zip = zip::ZipArchive::new(file).map_err(|e| MemberError::Other(e.to_string()))?;
            let index = (0..zip.len())
                .find(|i| zip.name_for_index(*i).is_some_and(|n| n.is_ok_and(|n| clean_path(&n) == inner)))
                .ok_or(MemberError::NotThere)?;
            let encrypted = zip.by_index_raw(index).map(|f| f.encrypted()).unwrap_or(false);
            if encrypted {
                return Err(MemberError::Encrypted);
            }
            let member = zip.by_index(index).map_err(|e| MemberError::Other(e.to_string()))?;
            io::copy(&mut member.take(max), to).map_err(other)?;
            Ok(())
        }
        f @ (Format::Tar | Format::TarGz) => {
            let mut tar = open_tar(path, f == Format::TarGz).map_err(other)?;
            for entry in tar.entries().map_err(other)? {
                if cancel.cancelled() {
                    return Err(MemberError::Other(String::new()));
                }
                let entry = entry.map_err(other)?;
                if clean_path(&String::from_utf8_lossy(&entry.path_bytes())) == inner {
                    io::copy(&mut entry.take(max), to).map_err(other)?;
                    return Ok(());
                }
            }
            Err(MemberError::NotThere)
        }
        Format::Other => {
            let failed = |e: RunError| match e {
                RunError::Missing => MemberError::Other("bsdtar".into()),
                RunError::Failed { stderr, .. } if stderr.to_lowercase().contains("passphrase") => MemberError::Encrypted,
                RunError::Failed { stderr, .. } => MemberError::Other(stderr),
                RunError::Timeout | RunError::Cancelled => MemberError::Other(String::new()),
            };
            let names = bsdtar_names(path, cancel).map_err(failed)?;
            let raw = names.iter().find(|n| clean_path(n) == inner).ok_or(MemberError::NotThere)?;
            let out = run(&bsdtar_read_command(path, raw), BSDTAR_TIME, cancel, max).map_err(failed)?;
            to.write_all(&out.stdout).map_err(other)
        }
    }
}

/// ARC-06: a member read into memory, at most `max` bytes. Empty when it
/// is not there or cannot be read.
pub fn read_member(path: &Path, inner: &str, max: u64, cancel: &Cancel) -> Vec<u8> {
    let mut out = Vec::new();
    match copy_member(path, inner, max, cancel, &mut out) {
        Ok(()) => out,
        Err(_) => Vec::new(),
    }
}

/// ARC-05: one member written to `dest`. A copy left half way is removed.
pub fn extract_member(path: &Path, inner: &str, dest: &Path, cancel: &Cancel) -> Result<(), MemberError> {
    let mut file = File::create(dest).map_err(|e| MemberError::Other(e.to_string()))?;
    let done = copy_member(path, inner, u64::MAX, cancel, &mut file);
    drop(file);
    if done.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    done
}

/// ARC-08: the name the extracted copy takes: the last part of the path
/// inside, never one that could climb out of the folder.
pub fn member_file_name(inner: &str) -> String {
    let name = inner.rsplit('/').next().unwrap_or("");
    // On Windows `\` and `:` separate too, and some names are the system's.
    let bad = name.is_empty() || name == "." || name == ".." || (cfg!(windows) && name.contains(['\\', ':']));
    if bad || luna_core::ops::check_name(name, cfg!(windows)).is_err() {
        "archivo".to_string()
    } else {
        name.to_string()
    }
}

fn set_private(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// ARC-07: a new folder nobody else can read, `<cache>/luna/members/XXXXXX`,
/// for the copy of a member that an application will open. Folders left
/// there over a day ago are removed first. It is not removed afterwards:
/// the application is reading it.
pub fn private_dir(cache: &Path) -> io::Result<PathBuf> {
    let luna = cache.join("luna");
    let base = luna.join("members");
    std::fs::create_dir_all(&base)?;
    // The cache may be shared with other tools: ours stays private.
    set_private(&luna);
    set_private(&base);
    let day = Duration::from_secs(24 * 3600);
    for entry in std::fs::read_dir(&base)?.flatten() {
        // `file_type` does not follow links, so a link is never taken for a folder.
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > day);
        if is_dir && old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    for _ in 0..16 {
        let dir = base.join(crate::run::random_tag());
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            b.mode(0o700);
        }
        match b.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("no free name"))
}

/// THB-21: is this the name of a picture a cover can be?
pub fn is_picture_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".jpg", ".jpeg", ".png", ".webp", ".gif", ".bmp", ".avif", ".jxl"]
        .iter()
        .any(|e| lower.ends_with(e))
}

/// THB-22: is `a` before `b` in natural order? Runs of digits compare as
/// numbers (`page2` before `page10`), the rest letter by letter without
/// minding capitals, whatever the language of the system.
pub fn natural_less(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let run = |s: &[char], from: usize| from + s[from..].iter().take_while(|c| c.is_ascii_digit()).count();
            let (ei, ej) = (run(&a, i), run(&b, j));
            let digits = |s: &[char]| -> Vec<char> { s.iter().copied().skip_while(|c| *c == '0').collect() };
            let (na, nb) = (digits(&a[i..ei]), digits(&b[j..ej]));
            // With no zeros in front, the longer number is the larger.
            if na.len() != nb.len() {
                return na.len() < nb.len();
            }
            if na != nb {
                return na < nb;
            }
            i = ei;
            j = ej;
            continue;
        }
        let (ca, cb) = (a[i].to_lowercase().next().unwrap_or(a[i]), b[j].to_lowercase().next().unwrap_or(b[j]));
        if ca != cb {
            return ca < cb;
        }
        i += 1;
        j += 1;
    }
    a.len() - i < b.len() - j
}

/// The same as an order for sorting.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    if natural_less(a, b) {
        Ordering::Less
    } else if natural_less(b, a) {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// THB-21: the first page of a comic: the first picture in natural order,
/// leaving out encrypted entries and what macOS adds. The bytes of the
/// picture, or empty.
pub fn comic_cover(path: &Path, cancel: &Cancel) -> Vec<u8> {
    let listing = list(path, CAP_THUMBS, cancel);
    let mut pages: Vec<&str> = listing
        .entries
        .iter()
        .filter(|e| !e.is_dir && !e.encrypted && is_picture_name(&e.path) && !e.path.contains("__MACOSX"))
        .map(|e| e.path.as_str())
        .collect();
    pages.sort_by(|a, b| natural_cmp(a, b));
    match pages.first() {
        Some(first) => read_member(path, first, COVER_MAX, cancel),
        None => Vec::new(),
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `a/b/../c` → `a/c`; `./` and doubled slashes gone.
fn clean_inner(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in p.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn parse_xml(data: &[u8]) -> Option<String> {
    (!data.is_empty()).then(|| String::from_utf8_lossy(data).into_owned())
}

/// THB-23: which member the package file of an EPUB names as its cover:
/// the item with `cover-image` among its properties (EPUB 3), else the one
/// `<meta name="cover">` points to (EPUB 2). Relative to the folder of the
/// package file, `%XX` decoded. Empty when it names none.
pub fn epub_cover_href(opf_path: &str, opf: &str) -> String {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let Ok(doc) = roxmltree::Document::parse_with_options(opf, options) else {
        return String::new();
    };
    let mut by_id: HashMap<&str, &str> = HashMap::new();
    let (mut href, mut cover_id) = ("", "");
    for node in doc.descendants().filter(|n| n.is_element()) {
        let attr = |name| node.attribute(name).unwrap_or("");
        match node.tag_name().name() {
            "item" => {
                by_id.insert(attr("id"), attr("href"));
                if attr("properties").split(' ').any(|p| p == "cover-image") {
                    href = attr("href");
                }
            }
            "meta" if attr("name") == "cover" => cover_id = attr("content"),
            _ => {}
        }
    }
    if href.is_empty() && !cover_id.is_empty() {
        href = by_id.get(cover_id).copied().unwrap_or("");
    }
    if href.is_empty() {
        return String::new();
    }
    let base = opf_path.rsplit_once('/').map_or(String::new(), |(dir, _)| format!("{dir}/"));
    clean_inner(&format!("{base}{}", percent_decode(href)))
}

/// THB-23: the package file `META-INF/container.xml` points to.
pub fn epub_package_path(container: &str) -> String {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let Ok(doc) = roxmltree::Document::parse_with_options(container, options) else {
        return String::new();
    };
    doc.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "rootfile")
        .and_then(|n| n.attribute("full-path"))
        .unwrap_or("")
        .to_string()
}

/// THB-23: the cover of an EPUB: the one its package file names; if it
/// names none, or not a picture, the first picture with «cover» in its
/// name; if there is none, the first picture. The bytes, or empty.
pub fn epub_cover(path: &Path, cancel: &Cancel) -> Vec<u8> {
    let mut href = String::new();
    if let Some(container) = parse_xml(&read_member(path, "META-INF/container.xml", 1 << 20, cancel)) {
        let opf_path = epub_package_path(&container);
        if !opf_path.is_empty() {
            if let Some(opf) = parse_xml(&read_member(path, &opf_path, 4 << 20, cancel)) {
                href = epub_cover_href(&opf_path, &opf);
            }
        }
    }
    if href.is_empty() || !is_picture_name(&href) {
        let listing = list(path, CAP_THUMBS, cancel);
        let pictures = || listing.entries.iter().filter(|e| !e.is_dir && is_picture_name(&e.path));
        let pick = pictures().find(|e| e.path.to_lowercase().contains("cover")).or_else(|| pictures().next());
        href = pick.map(|e| e.path.clone()).unwrap_or_default();
    }
    if href.is_empty() {
        Vec::new()
    } else {
        read_member(path, &href, COVER_MAX, cancel)
    }
}

/// ARC-10, PRV-33: a line of the tree of an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    /// The path inside the archive: what a double click extracts.
    pub path: String,
    pub is_dir: bool,
    /// Of a file, its size, or −1 when not known; of a folder, the sum of
    /// what it holds.
    pub size: i64,
    /// 0 when not known.
    pub mtime: i64,
    pub encrypted: bool,
    pub children: Vec<Node>,
}

impl Node {
    /// PRV-34: the name, with a padlock when it needs a password.
    pub fn label(&self) -> String {
        if self.encrypted {
            format!("{}  🔒", self.name)
        } else {
            self.name.clone()
        }
    }
}

/// The column the tree is sorted by (PRV-33).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Name,
    Size,
    Modified,
}

/// ARC-10: the tree of an archive and its totals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    pub roots: Vec<Node>,
    pub files: usize,
    /// Folders, those the archive does not list included.
    pub folders: usize,
    /// The sum of the sizes that are known.
    pub bytes: u64,
}

impl Tree {
    /// PRV-34: a single item at the top is shown open.
    pub fn open_first(&self) -> bool {
        self.roots.len() == 1
    }

    /// PRV-33: sorted by a column, every level of it.
    pub fn sort(&mut self, by: Column, descending: bool) {
        sort_nodes(&mut self.roots, by, descending);
    }
}

fn sort_nodes(nodes: &mut [Node], by: Column, descending: bool) {
    let name = |a: &Node, b: &Node| a.name.to_lowercase().cmp(&b.name.to_lowercase());
    nodes.sort_by(|a, b| {
        // Folders first; by name without minding capitals; by size with
        // the name to break ties; by date as a number.
        let order = b.is_dir.cmp(&a.is_dir).then_with(|| match by {
            Column::Name => name(a, b),
            Column::Size => a.size.max(0).cmp(&b.size.max(0)).then_with(|| name(a, b)),
            Column::Modified => a.mtime.cmp(&b.mtime),
        });
        // Descending turns everything round, «folders first» too.
        if descending {
            order.reverse()
        } else {
            order
        }
    });
    for n in nodes {
        sort_nodes(&mut n.children, by, descending);
    }
}

/// ARC-10, PRV-34: the entries as a tree, sorted by name. Folders the
/// archive does not list are made from the paths.
pub fn tree(listing: &Listing) -> Tree {
    struct Flat {
        node: Node,
        parent: Option<usize>,
    }
    fn folder(dir: &str, flat: &mut Vec<Flat>, dirs: &mut HashMap<String, usize>) -> Option<usize> {
        if dir.is_empty() {
            return None;
        }
        if let Some(i) = dirs.get(dir) {
            return Some(*i);
        }
        let (parent_path, name) = dir.rsplit_once('/').unwrap_or(("", dir));
        let parent = folder(parent_path, flat, dirs);
        flat.push(Flat {
            node: Node {
                name: name.to_string(),
                path: dir.to_string(),
                is_dir: true,
                size: 0,
                mtime: 0,
                encrypted: false,
                children: Vec::new(),
            },
            parent,
        });
        dirs.insert(dir.to_string(), flat.len() - 1);
        Some(flat.len() - 1)
    }

    let mut flat: Vec<Flat> = Vec::new();
    let mut dirs: HashMap<String, usize> = HashMap::new();
    let mut t = Tree::default();
    for e in &listing.entries {
        if e.is_dir {
            if let Some(i) = folder(&e.path, &mut flat, &mut dirs) {
                if e.mtime != 0 {
                    flat[i].node.mtime = e.mtime;
                }
            }
            continue;
        }
        let (parent_path, name) = e.path.rsplit_once('/').unwrap_or(("", &e.path));
        let parent = folder(parent_path, &mut flat, &mut dirs);
        let bytes = e.size.max(0);
        flat.push(Flat {
            node: Node {
                name: name.to_string(),
                path: e.path.clone(),
                is_dir: false,
                size: e.size,
                mtime: e.mtime,
                encrypted: e.encrypted,
                children: Vec::new(),
            },
            parent,
        });
        // Every folder above weighs what it holds.
        let mut up = parent;
        while let Some(i) = up {
            flat[i].node.size += bytes;
            up = flat[i].parent;
        }
        t.bytes += bytes as u64;
        t.files += 1;
    }
    t.folders = dirs.len();
    // Children are always after their parent in `flat`: going backwards,
    // each node is complete by the time it is hung from its own.
    let mut slots: Vec<Option<Flat>> = flat.into_iter().map(Some).collect();
    for i in (0..slots.len()).rev() {
        let Some(f) = slots[i].take() else {
            continue;
        };
        match f.parent {
            Some(p) => {
                if let Some(parent) = slots[p].as_mut() {
                    parent.node.children.push(f.node);
                }
            }
            None => t.roots.push(f.node),
        }
    }
    t.sort(Column::Name, false);
    t
}

/// ARC-11, PRV-35: what is said under the tree, in two lines.
pub fn facts(listing: &Listing, tree: &Tree, iec: bool, lang: Lang) -> String {
    let count = |n: usize, one: &'static str, many: &'static str| {
        if n == 1 {
            tr(lang, one).to_string()
        } else {
            tr(lang, many).replace("%1", &n.to_string())
        }
    };
    let mut parts = vec![
        count(tree.files, "1 archivo", "%1 archivos"),
        count(tree.folders, "1 carpeta", "%1 carpetas"),
        tr(lang, "%1 sin comprimir").replace("%1", &luna_core::format::size(tree.bytes, iec, lang)),
    ];
    if listing.truncated {
        parts.push(tr(lang, "solo los primeros %1").replace("%1", &listing.entries.len().to_string()));
    }
    if listing.encrypted {
        parts.push(tr(lang, "🔒 con contraseña").to_string());
    }
    format!("{}\n{}", parts.join("  ·  "), tr(lang, "Doble clic abre un archivo sin extraer el resto"))
}

/// PRV-36: what is said instead of the tree when there are no entries.
pub fn empty_text(listing: &Listing, lang: Lang) -> String {
    if listing.encrypted {
        tr(lang, "Comprimido cifrado: hace falta la contraseña para ver su contenido").to_string()
    } else if listing.needs_bsdtar {
        // Not in Luna 1.5.1, which read every format itself.
        format!(
            "{}\n{}",
            tr(lang, "No se puede leer el contenido."),
            tr(lang, "Hace falta bsdtar (libarchive) para leer este formato.")
        )
    } else if listing.error.is_empty() {
        tr(lang, "No se puede leer el contenido.").to_string()
    } else {
        format!("{}\n{}", tr(lang, "No se puede leer el contenido."), listing.error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{png_bytes, zip_bytes, TempDir};

    fn tar_bytes(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut b = tar::Builder::new(Vec::new());
        for (name, data) in members {
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(0o644);
            h.set_mtime(1_700_000_000);
            if name.ends_with('/') {
                h.set_entry_type(tar::EntryType::Directory);
            }
            b.append_data(&mut h, name, *data).unwrap();
        }
        b.into_inner().unwrap()
    }

    fn gz(data: &[u8]) -> Vec<u8> {
        use std::io::Write as _;
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    fn paths(l: &Listing) -> Vec<&str> {
        l.entries.iter().map(|e| e.path.as_str()).collect()
    }

    #[test]
    fn arc_02_paths_are_normalised() {
        assert_eq!(clean_path("./a/b/"), "a/b");
        assert_eq!(clean_path("././/a"), "a");
        assert_eq!(clean_path("/./a//"), "a");
        assert_eq!(clean_path("./"), "");
        assert_eq!(clean_path("."), ".");
        // `..` is kept: the path is never used to write.
        assert_eq!(clean_path("../../etc/passwd"), "../../etc/passwd");
        assert_eq!(clean_path("a/./b"), "a/./b");
    }

    #[test]
    fn arc_02_listing_a_zip() {
        let dir = TempDir::new("arc-zip");
        let file = dir.join("a.zip");
        std::fs::write(&file, zip_bytes(&[("docs/", b""), ("docs/uno.txt", b"hola"), ("./dos.txt", b"adios!")])).unwrap();
        let l = list(&file, CAP_DEFAULT, &Cancel::new());
        assert_eq!(paths(&l), ["docs", "docs/uno.txt", "dos.txt"]);
        assert!(l.entries[0].is_dir);
        assert_eq!((l.entries[1].size, l.entries[1].is_dir, l.entries[1].encrypted), (4, false, false));
        assert_eq!(l.entries[2].size, 6);
        assert!(l.entries[1].mtime > 0);
        assert_eq!((l.truncated, l.encrypted, l.error.as_str(), l.needs_bsdtar), (false, false, "", false));
    }

    #[test]
    fn arc_02_listing_tar_and_tar_gz() {
        let dir = TempDir::new("arc-tar");
        let data = tar_bytes(&[("./pkg/", b""), ("./pkg/a.txt", b"12345"), ("pkg/sub/b.bin", b"xy")]);
        let plain = dir.join("a.tar");
        std::fs::write(&plain, &data).unwrap();
        let packed = dir.join("a.tgz");
        std::fs::write(&packed, gz(&data)).unwrap();
        for file in [&plain, &packed] {
            let l = list(file, CAP_DEFAULT, &Cancel::new());
            assert_eq!(paths(&l), ["pkg", "pkg/a.txt", "pkg/sub/b.bin"]);
            assert_eq!((l.entries[1].size, l.entries[1].mtime), (5, 1_700_000_000));
            assert!(l.entries[0].is_dir);
            assert_eq!(read_member(file, "pkg/sub/b.bin", READ_DEFAULT, &Cancel::new()), b"xy");
        }
    }

    #[test]
    fn arc_03_the_list_is_cut_at_the_cap() {
        let dir = TempDir::new("arc-cap");
        let file = dir.join("a.zip");
        std::fs::write(&file, zip_bytes(&[("a", b"1"), ("b", b"2"), ("c", b"3"), ("d", b"4")])).unwrap();
        let l = list(&file, 3, &Cancel::new());
        assert_eq!(l.entries.len(), 3);
        assert!(l.truncated);
        assert!(!list(&file, 5, &Cancel::new()).truncated);
        assert_eq!((CAP_DEFAULT, CAP_PREVIEW, CAP_THUMBS), (100_000, 50_000, 5_000));
    }

    #[test]
    fn arc_04_errors_only_when_nothing_was_read() {
        let dir = TempDir::new("arc-err");
        // A tar cut in the middle of its second member: the first stays.
        let data = tar_bytes(&[("uno.txt", b"1111"), ("dos.txt", &[7u8; 4000])]);
        let cut = dir.join("cortado.tar");
        std::fs::write(&cut, &data[..1024 + 700]).unwrap();
        let l = list(&cut, CAP_DEFAULT, &Cancel::new());
        assert!(paths(&l).contains(&"uno.txt"));
        assert_eq!(l.error, "");
        // Not an archive at all: an error, and no entries.
        let bad = dir.join("falso.zip");
        std::fs::write(&bad, b"PK\x03\x04 this is not a zip").unwrap();
        let l = list(&bad, CAP_DEFAULT, &Cancel::new());
        assert!(l.entries.is_empty());
        assert!(!l.error.is_empty());
        let l = list(&dir.join("no-existe.zip"), CAP_DEFAULT, &Cancel::new());
        assert!(!l.error.is_empty());
    }

    /// Marks every entry of a zip as needing a password, by setting that
    /// bit in the header before each member and in the list at the end.
    fn locked(mut zip: Vec<u8>) -> Vec<u8> {
        for i in 0..zip.len().saturating_sub(10) {
            match &zip[i..i + 4] {
                b"PK\x03\x04" => zip[i + 6] |= 1,
                b"PK\x01\x02" => zip[i + 8] |= 1,
                _ => {}
            }
        }
        zip
    }

    #[test]
    fn arc_04_entries_that_need_a_password_are_marked() {
        let dir = TempDir::new("arc-locked");
        let file = dir.join("secreto.cbz");
        std::fs::write(&file, locked(zip_bytes(&[("a/p1.png", &png_bytes(8, 8))]))).unwrap();
        let l = list(&file, CAP_DEFAULT, &Cancel::new());
        assert!(l.encrypted);
        assert_eq!((l.entries.len(), l.entries[0].encrypted), (1, true));
        assert_eq!(tree(&l).roots[0].children[0].label(), "p1.png  🔒");
        assert!(facts(&l, &tree(&l), false, Lang::Es).contains("  ·  🔒 con contraseña\n"));
        // ARC-05: it cannot be taken out, and says why.
        let out = dir.join("p1.png");
        assert_eq!(extract_member(&file, "a/p1.png", &out, &Cancel::new()), Err(MemberError::Encrypted));
        assert!(!out.exists());
        assert!(read_member(&file, "a/p1.png", READ_DEFAULT, &Cancel::new()).is_empty());
        // THB-21: a page that needs a password is no cover.
        assert!(comic_cover(&file, &Cancel::new()).is_empty());
    }

    #[test]
    fn arc_05_one_member_is_written_out() {
        let dir = TempDir::new("arc-extract");
        let file = dir.join("a.zip");
        // Two entries normalise to the same path: the first is the one.
        std::fs::write(&file, zip_bytes(&[("./x/a.txt", b"primero"), ("x/a.txt", b"segundo"), ("b.txt", b"b")])).unwrap();
        let dest = dir.join("fuera.txt");
        extract_member(&file, "x/a.txt", &dest, &Cancel::new()).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"primero");
        let missing = dir.join("nada.txt");
        let e = extract_member(&file, "no/esta", &missing, &Cancel::new()).unwrap_err();
        assert_eq!(e, MemberError::NotThere);
        assert_eq!(e.text(Lang::Es), "No está en el comprimido.");
        assert_eq!(MemberError::Encrypted.text(Lang::Es), "Está cifrado: hace falta la contraseña.");
        // What was left half way is removed.
        assert!(!missing.exists());
    }

    #[test]
    fn arc_06_a_member_in_memory_up_to_a_limit() {
        let dir = TempDir::new("arc-read");
        let file = dir.join("a.zip");
        std::fs::write(&file, zip_bytes(&[("grande.bin", &[9u8; 5000]), ("chico", b"abc")])).unwrap();
        assert_eq!(read_member(&file, "chico", READ_DEFAULT, &Cancel::new()), b"abc");
        assert_eq!(read_member(&file, "grande.bin", 1000, &Cancel::new()).len(), 1000);
        assert!(read_member(&file, "otro", READ_DEFAULT, &Cancel::new()).is_empty());
        assert!(read_member(&dir.join("no.zip"), "chico", READ_DEFAULT, &Cancel::new()).is_empty());
        assert_eq!(READ_DEFAULT, 8 << 20);
    }

    #[test]
    fn arc_07_private_folder() {
        let dir = TempDir::new("arc-private");
        let made = private_dir(dir.path()).unwrap();
        assert_eq!(made.parent().unwrap(), dir.path().join("luna").join("members"));
        assert_eq!(made.file_name().unwrap().len(), 6);
        assert!(made.is_dir());
        let again = private_dir(dir.path()).unwrap();
        assert_ne!(made, again);
        // A fresh sibling is not touched by the clean-up.
        assert!(made.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&made), 0o700);
            assert_eq!(mode(&dir.path().join("luna")), 0o700);
            assert_eq!(mode(&dir.path().join("luna/members")), 0o700);
        }
    }

    #[test]
    fn arc_08_name_of_the_copy() {
        assert_eq!(member_file_name("a/b/c.txt"), "c.txt");
        assert_eq!(member_file_name("c.txt"), "c.txt");
        assert_eq!(member_file_name("a/.."), "archivo");
        assert_eq!(member_file_name("a/."), "archivo");
        assert_eq!(member_file_name(""), "archivo");
        assert_eq!(member_file_name("../../etc/passwd"), "passwd");
    }

    #[test]
    fn arc_10_tree_with_folders_the_archive_does_not_list() {
        let entry = |path: &str, size: i64, is_dir: bool| Entry {
            path: path.to_string(),
            size,
            mtime: if is_dir { 0 } else { 100 },
            is_dir,
            encrypted: path.ends_with("secreto.txt"),
        };
        let l = Listing {
            entries: vec![
                entry("pkg/src/b.rs", 30, false),
                entry("pkg/src/A.rs", 10, false),
                entry("pkg/README", 5, false),
                entry("pkg/vacia", 0, true),
                entry("pkg/src/secreto.txt", -1, false),
            ],
            ..Listing::default()
        };
        let t = tree(&l);
        assert_eq!((t.files, t.folders, t.bytes), (4, 3, 45));
        assert!(t.open_first());
        let pkg = &t.roots[0];
        assert_eq!((pkg.name.as_str(), pkg.is_dir, pkg.size), ("pkg", true, 45));
        // Folders first, then by name without minding capitals.
        let names: Vec<&str> = pkg.children.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["src", "vacia", "README"]);
        let src = &pkg.children[0];
        assert_eq!((src.path.as_str(), src.size), ("pkg/src", 40));
        let inside: Vec<String> = src.children.iter().map(Node::label).collect();
        assert_eq!(inside, ["A.rs", "b.rs", "secreto.txt  🔒"]);
        assert_eq!(src.children[2].size, -1);
        assert_eq!(src.children[0].path, "pkg/src/A.rs");
    }

    #[test]
    fn prv_33_sorting_the_tree() {
        let file = |name: &str, size: i64, mtime: i64| Entry {
            path: name.to_string(),
            size,
            mtime,
            is_dir: false,
            encrypted: false,
        };
        let l = Listing {
            entries: vec![
                file("b.txt", 10, 300),
                file("A.txt", 10, 200),
                file("c.txt", 5, 100),
                Entry {
                    path: "dir".into(),
                    size: 0,
                    mtime: 50,
                    is_dir: true,
                    encrypted: false,
                },
            ],
            ..Listing::default()
        };
        let mut t = tree(&l);
        let names = |t: &Tree| t.roots.iter().map(|n| n.name.clone()).collect::<Vec<_>>().join(" ");
        assert_eq!(names(&t), "dir A.txt b.txt c.txt");
        t.sort(Column::Name, true);
        assert_eq!(names(&t), "c.txt b.txt A.txt dir"); // folders go last too
        t.sort(Column::Size, false);
        assert_eq!(names(&t), "dir c.txt A.txt b.txt"); // equal sizes: by name
        t.sort(Column::Modified, false);
        assert_eq!(names(&t), "dir c.txt A.txt b.txt");
        t.sort(Column::Modified, true);
        assert_eq!(names(&t), "b.txt A.txt c.txt dir");
        assert!(!t.open_first());
    }

    #[test]
    fn prv_35_facts_under_the_tree() {
        let dir = TempDir::new("arc-facts");
        let file = dir.join("a.zip");
        std::fs::write(&file, zip_bytes(&[("d/uno.txt", &[0u8; 1500]), ("dos.txt", &[0u8; 500])])).unwrap();
        let l = list(&file, CAP_PREVIEW, &Cancel::new());
        let t = tree(&l);
        assert_eq!(
            facts(&l, &t, false, Lang::Es),
            "2 archivos  ·  1 carpeta  ·  2,0 kB sin comprimir\nDoble clic abre un archivo sin extraer el resto"
        );
        let cut = list(&file, 1, &Cancel::new());
        let mut one = cut.clone();
        one.encrypted = true;
        assert_eq!(
            facts(&one, &tree(&one), false, Lang::Es),
            "1 archivo  ·  1 carpeta  ·  1,5 kB sin comprimir  ·  solo los primeros 1  ·  🔒 con contraseña\nDoble clic abre un archivo sin extraer el resto"
        );
        assert!(facts(&l, &t, false, Lang::En).starts_with("2 files  ·  1 folder  ·  2.0 kB uncompressed\n"));
    }

    #[test]
    fn prv_36_nothing_to_show() {
        let mut l = Listing::default();
        // An empty archive says the same as one that cannot be read.
        assert_eq!(empty_text(&l, Lang::Es), "No se puede leer el contenido.");
        l.error = "Unrecognized archive format".into();
        assert_eq!(empty_text(&l, Lang::Es), "No se puede leer el contenido.\nUnrecognized archive format");
        l.encrypted = true;
        assert_eq!(empty_text(&l, Lang::Es), "Comprimido cifrado: hace falta la contraseña para ver su contenido");
    }

    #[test]
    fn arc_01_other_formats_go_through_bsdtar() {
        let c = bsdtar_list_command(Path::new("/x/a b.7z"));
        assert_eq!(
            (c.program.as_str(), c.args_lossy()),
            ("bsdtar", vec!["-tf".to_string(), "/x/a b.7z".to_string()])
        );
        let c = bsdtar_read_command(Path::new("/x/a.rar"), "./-rf.png");
        assert_eq!(c.args_lossy(), ["-xOf", "/x/a.rar", "--", "./-rf.png"]);
        // A name is a name, not a pattern.
        let c = bsdtar_read_command(Path::new("a.7z"), "p[1]*?.png");
        assert_eq!(c.args_lossy()[3], "p\\[1]\\*\\?.png");
        // A format not read here: either bsdtar lists it or there is an
        // error to show, never a crash and never a wrong list.
        let dir = TempDir::new("arc-other");
        let file = dir.join("a.7z");
        std::fs::write(&file, b"7z\xbc\xaf\x27\x1c not really").unwrap();
        let l = list(&file, CAP_DEFAULT, &Cancel::new());
        assert!(l.entries.is_empty());
        assert!(l.needs_bsdtar || !l.error.is_empty());
        assert!(empty_text(&l, Lang::Es).starts_with("No se puede leer el contenido.\n"));
    }

    #[test]
    fn thb_22_natural_order() {
        assert!(natural_less("page2", "page10"));
        assert!(!natural_less("page10", "page2"));
        assert!(natural_less("page02", "page10"));
        assert!(natural_less("page9.jpg", "page010.jpg"));
        // Capitals do not count.
        assert!(natural_less("Apple", "banana"));
        assert!(natural_less("apple", "Banana"));
        // The one that ends first goes first.
        assert!(natural_less("ab", "abc"));
        assert!(!natural_less("abc", "ab"));
        assert!(!natural_less("a1", "a1"));
        // Numbers far larger than any integer type.
        assert!(natural_less("n99999999999999999999999", "n100000000000000000000000"));
        let mut pages = vec!["c/10.png", "c/2.png", "c/1.png", "C/03.png", "b/99.png"];
        pages.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(pages, ["b/99.png", "c/1.png", "c/2.png", "C/03.png", "c/10.png"]);
    }

    #[test]
    fn thb_21_first_page_of_a_comic() {
        let dir = TempDir::new("comic");
        let (p1, p2) = (png_bytes(8, 8), png_bytes(9, 9));
        let file = dir.join("tebeo.cbz");
        std::fs::write(
            &file,
            zip_bytes(&[
                ("tebeo/page10.png", &p2),
                ("__MACOSX/tebeo/._page1.png", b"junk"),
                ("tebeo/notas.txt", b"1"),
                ("tebeo/Page2.PNG", &p1),
            ]),
        )
        .unwrap();
        assert_eq!(comic_cover(&file, &Cancel::new()), p1);
        // The same in a tar (CBT).
        let cbt = dir.join("tebeo.cbt");
        std::fs::write(&cbt, tar_bytes(&[("b.png", &p2), ("a.png", &p1)])).unwrap();
        assert_eq!(comic_cover(&cbt, &Cancel::new()), p1);
        // No pictures: no cover.
        let empty = dir.join("vacio.cbz");
        std::fs::write(&empty, zip_bytes(&[("leeme.txt", b"1")])).unwrap();
        assert!(comic_cover(&empty, &Cancel::new()).is_empty());
        for name in ["a.JPG", "a.jpeg", "a.webp", "a.gif", "a.bmp", "a.avif", "a.jxl"] {
            assert!(is_picture_name(name));
        }
        assert!(!is_picture_name("a.txt") && !is_picture_name("png"));
    }

    const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;

    #[test]
    fn thb_23_cover_named_by_the_package() {
        assert_eq!(epub_package_path(CONTAINER), "OEBPS/content.opf");
        // EPUB 3: the item with `cover-image` among its properties.
        let v3 = r#"<package xmlns="http://www.idpf.org/2007/opf"><manifest>
            <item id="a" href="text/ch1.xhtml"/>
            <item id="img" href="images/la%20portada.jpg" properties="svg cover-image"/>
            </manifest></package>"#;
        assert_eq!(epub_cover_href("OEBPS/content.opf", v3), "OEBPS/images/la portada.jpg");
        // EPUB 2: <meta name="cover"> gives the id, wherever it comes.
        let v2 = r#"<?xml version="1.0"?><!DOCTYPE package>
            <package xmlns="http://www.idpf.org/2007/opf"><manifest>
            <item id="portada" href="../img/c.png"/><item id="x" href="x.png"/></manifest>
            <metadata><meta name="cover" content="portada"/></metadata></package>"#;
        assert_eq!(epub_cover_href("OEBPS/content.opf", v2), "img/c.png");
        assert_eq!(epub_cover_href("content.opf", v2), "img/c.png");
        // `cover-image` wins over the meta.
        let both = r#"<package><metadata><meta name="cover" content="x"/></metadata><manifest>
            <item id="x" href="x.png"/><item id="y" href="y.png" properties="cover-image"/></manifest></package>"#;
        assert_eq!(epub_cover_href("p.opf", both), "y.png");
        assert_eq!(epub_cover_href("p.opf", "<package><manifest/></package>"), "");
        assert_eq!(epub_cover_href("p.opf", "not xml"), "");
    }

    #[test]
    fn thb_23_cover_of_an_epub() {
        let dir = TempDir::new("epub");
        let (cover, other) = (png_bytes(10, 14), png_bytes(4, 4));
        let opf = br#"<package xmlns="http://www.idpf.org/2007/opf"><manifest>
            <item id="c" href="img/tapa.png" properties="cover-image"/></manifest></package>"#;
        let book = dir.join("libro.epub");
        std::fs::write(
            &book,
            zip_bytes(&[
                ("mimetype", b"application/epub+zip"),
                ("OEBPS/img/aaa.png", &other),
                ("META-INF/container.xml", CONTAINER.as_bytes()),
                ("OEBPS/content.opf", opf),
                ("OEBPS/img/tapa.png", &cover),
            ]),
        )
        .unwrap();
        assert_eq!(epub_cover(&book, &Cancel::new()), cover);
        // The package names none: the first picture called «cover».
        let plain = br#"<package><manifest><item id="t" href="t.xhtml"/></manifest></package>"#;
        std::fs::write(
            &book,
            zip_bytes(&[
                ("META-INF/container.xml", CONTAINER.as_bytes()),
                ("OEBPS/content.opf", plain),
                ("OEBPS/img/aaa.png", &other),
                ("OEBPS/img/Cover.png", &cover),
            ]),
        )
        .unwrap();
        assert_eq!(epub_cover(&book, &Cancel::new()), cover);
        // The package names something that is not a picture, and nothing
        // is called «cover»: the first picture.
        let page = br#"<package><manifest><item id="t" href="t.xhtml" properties="cover-image"/></manifest></package>"#;
        std::fs::write(
            &book,
            zip_bytes(&[
                ("META-INF/container.xml", CONTAINER.as_bytes()),
                ("OEBPS/content.opf", page),
                ("OEBPS/t.xhtml", b"<html/>"),
                ("OEBPS/img/aaa.png", &other),
                ("OEBPS/img/zzz.png", &cover),
            ]),
        )
        .unwrap();
        assert_eq!(epub_cover(&book, &Cancel::new()), other);
        // No pictures at all.
        std::fs::write(&book, zip_bytes(&[("mimetype", b"application/epub+zip")])).unwrap();
        assert!(epub_cover(&book, &Cancel::new()).is_empty());
    }
}
