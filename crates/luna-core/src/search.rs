//! Searching below a folder (SRCH-02 to 19), by name and inside files, and
//! the date and size limits of the «Filtros» menu (MOD-47, MOD-48, PAN-67).
//!
//! Both searches run wherever they are called from — the window gives each
//! one a thread of its own, never one that is used again (SRCH-07: lowering
//! a thread's priority cannot be taken back) — stop when the flag they are
//! given is set, and hand the results over in batches as they are found.
//!
//! Where Luna 1.5.1 left something to be desired (the «Dudas» of that part of
//! REQUISITOS-RUST.md) this does not copy it:
//! - a small batch does not wait for the next result: it goes out once it is
//!   150 ms old, whatever the walk is doing;
//! - reaching the limit is told ([`Outcome::more`]), and so is a missing `rg`
//!   ([`Outcome::no_program`]);
//! - the place of a result found from `/` is «./etc», not «.etc».

use crate::filter::fold;
use crate::i18n::{tr, Lang};
use crate::Entry;
use chrono::{DateTime, Datelike, Days, TimeZone};
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// SRCH-14: no search gives more results than this.
pub const LIMIT: usize = 20_000;
/// SRCH-13: a batch goes out when it has this many…
pub const BATCH: usize = 300;
/// …or when this long has gone by since the last one.
pub const BATCH_WAIT: Duration = Duration::from_millis(150);
/// SRCH-02: how long after the last key the search starts.
pub const TYPING_WAIT: Duration = Duration::from_millis(350);
/// SRCH-19: how often the wait for `rg` looks at the cancel flag.
const RG_SLICE: Duration = Duration::from_millis(200);
/// SRCH-19: how long a killed `rg` is waited for.
const RG_KILL_WAIT: Duration = Duration::from_secs(1);

/// SRCH-02, SRCH-03: is the text enough to search with? Typing needs two
/// characters (three inside files) once trimmed; Enter searches with any.
pub fn worth_searching(text: &str, contents: bool, enter: bool) -> bool {
    let n = text.trim().chars().count();
    if enter {
        n > 0
    } else {
        n >= if contents { 3 } else { 2 }
    }
}

// ------------------------------------------------------------------ matching

/// One piece of a glob.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    /// `*`
    Any,
    /// `?`
    One,
    /// A character, in lower case.
    Is(char),
    /// `[a-z_]`, `[!0-9]`: the ranges as written, and whether it is negated.
    Class(bool, Vec<(char, char)>),
}

/// SRCH-10: how a name is compared with what was typed.
#[derive(Clone, Debug)]
pub struct Matcher(How);

#[derive(Clone, Debug)]
enum How {
    /// With `*`, `?` or `[`: the whole name, capitals ignored, accents not.
    Glob(Vec<Piece>),
    /// Otherwise: a part of the name, capitals and accents ignored (SRCH-11).
    Part { folded: String, ascii: bool },
}

/// One lower-case character for one character: enough to compare with, and
/// it keeps `?` meaning one character of the name.
fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn upper(c: char) -> char {
    c.to_uppercase().next().unwrap_or(c)
}

impl Matcher {
    pub fn new(pattern: &str) -> Matcher {
        if pattern.contains(['*', '?', '[']) {
            Matcher(How::Glob(parse_glob(pattern)))
        } else {
            let folded = fold(pattern);
            Matcher(How::Part {
                ascii: folded.is_ascii(),
                folded,
            })
        }
    }

    pub fn is_glob(&self) -> bool {
        matches!(self.0, How::Glob(_))
    }

    /// A name is not text (GEN-08): it is only decoded when it has to be.
    pub fn matches(&self, name: &OsStr) -> bool {
        match &self.0 {
            How::Glob(pieces) => {
                let name: Vec<char> = name.to_string_lossy().chars().map(lower).collect();
                glob_matches(pieces, &name)
            }
            How::Part { folded, ascii } => {
                let bytes = name.as_encoded_bytes();
                // SRCH-11: plain ASCII on both sides is compared as bytes.
                if *ascii && bytes.is_ascii() {
                    let needle = folded.as_bytes();
                    needle.is_empty() || bytes.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
                } else {
                    fold(&name.to_string_lossy()).contains(folded.as_str())
                }
            }
        }
    }
}

/// The glob of `fnmatch`: `*`, `?`, `[…]` with ranges and `!` or `^` to
/// negate, and `\` before a character to take it as it is. A `[` that is
/// never closed is just a `[`.
fn parse_glob(pattern: &str) -> Vec<Piece> {
    let p: Vec<char> = pattern.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < p.len() {
        match p[i] {
            '*' => {
                // Several in a row are one.
                if out.last() != Some(&Piece::Any) {
                    out.push(Piece::Any);
                }
            }
            '?' => out.push(Piece::One),
            '\\' if i + 1 < p.len() => {
                i += 1;
                out.push(Piece::Is(lower(p[i])));
            }
            '[' => match parse_class(&p, i) {
                Some((class, end)) => {
                    out.push(class);
                    i = end;
                }
                None => out.push(Piece::Is('[')),
            },
            c => out.push(Piece::Is(lower(c))),
        }
        i += 1;
    }
    out
}

/// The class that opens at `p[open]`, and where its `]` is.
fn parse_class(p: &[char], open: usize) -> Option<(Piece, usize)> {
    let mut i = open + 1;
    let negated = matches!(p.get(i), Some('!' | '^'));
    if negated {
        i += 1;
    }
    let first = i;
    let mut ranges = Vec::new();
    loop {
        let c = *p.get(i)?;
        // A `]` right at the start is one of the characters.
        if c == ']' && i > first {
            return Some((Piece::Class(negated, ranges), i));
        }
        match (p.get(i + 1), p.get(i + 2)) {
            (Some('-'), Some(&end)) if end != ']' => {
                ranges.push((c, end));
                i += 3;
            }
            _ => {
                ranges.push((c, c));
                i += 1;
            }
        }
    }
}

fn piece_matches(piece: &Piece, c: char) -> bool {
    match piece {
        Piece::Any => true,
        Piece::One => true,
        Piece::Is(want) => *want == c,
        Piece::Class(negated, ranges) => {
            // Capitals are ignored: either form of the character may be in a range.
            let (lo, up) = (lower(c), upper(c));
            let inside = ranges
                .iter()
                .any(|&(a, b)| (a..=b).contains(&lo) || (a..=b).contains(&up) || (lower(a)..=lower(b)).contains(&lo));
            inside != *negated
        }
    }
}

/// `name` in lower case against the whole glob; a `*` is retried longer
/// each time what follows it does not fit.
fn glob_matches(pieces: &[Piece], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match pieces.get(p) {
            Some(Piece::Any) => {
                star = Some((p, n));
                p += 1;
            }
            Some(piece) if piece_matches(piece, name[n]) => {
                p += 1;
                n += 1;
            }
            _ => match star {
                Some((sp, sn)) => {
                    star = Some((sp, sn + 1));
                    p = sp + 1;
                    n = sn + 1;
                }
                None => return false,
            },
        }
    }
    pieces[p..].iter().all(|piece| *piece == Piece::Any)
}

// ------------------------------------------------------------------ the search

/// What to look for, and where.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub root: PathBuf,
    /// A name or a glob; for the search inside files, the text itself.
    pub pattern: String,
    /// SRCH-08: hidden files, and whole hidden folders, only if the view shows them.
    pub show_hidden: bool,
    /// SRCH-09: folders never entered, nor anything below them, unless the
    /// search starts inside one. Which ones is the system's business
    /// (`luna_platform::run::search_skips`).
    pub skip: Vec<PathBuf>,
}

/// How a search ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// How many results were handed over.
    pub total: usize,
    /// It was stopped: whoever asked wants nothing more from it (SRCH-15).
    pub cancelled: bool,
    /// It stopped at [`LIMIT`]: there may be more.
    pub more: bool,
    /// The search inside files could not start because `rg` is not installed.
    pub no_program: bool,
    /// `rg` is there but could not be started: the system's words.
    pub error: Option<String>,
}

/// SRCH-13: «Buscando… 12 resultados» while it runs; then «12 resultados»,
/// or «Sin resultados» for the middle of the view.
pub fn status(total: usize, outcome: Option<&Outcome>, lang: Lang) -> String {
    match outcome {
        None => tr(lang, "Buscando… %1 resultados").replace("%1", &total.to_string()),
        Some(o) if o.no_program => tr(lang, "Para buscar dentro de los archivos hace falta ripgrep (rg).").to_string(),
        Some(o) if o.total == 0 => tr(lang, "Sin resultados").to_string(),
        Some(o) if o.more => tr(lang, "%1 resultados o más").replace("%1", &o.total.to_string()),
        Some(o) => tr(lang, "%1 resultados").replace("%1", &o.total.to_string()),
    }
}

/// PAN-70: what the «Ubicación» column says of a result: its folder seen
/// from where the search started, `.` or `./sub/otra`.
pub fn location(root: &Path, path: &Path) -> String {
    let folder = path.parent().unwrap_or(path);
    let sep = std::path::MAIN_SEPARATOR;
    match folder.strip_prefix(root) {
        Ok(rest) if rest.as_os_str().is_empty() => ".".to_string(),
        Ok(rest) => format!(".{sep}{}", rest.to_string_lossy()),
        // Not below the root (it should not happen): the whole folder.
        Err(_) => folder.to_string_lossy().into_owned(),
    }
}

/// Hidden for a search: the name starts with a dot, or (Windows) the file
/// carries the attribute.
pub(crate) fn is_hidden(item: &std::fs::DirEntry) -> bool {
    item.file_name().as_encoded_bytes().first() == Some(&b'.') || hidden_attribute(item)
}

#[cfg(windows)]
fn hidden_attribute(item: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    // On Windows this comes with the listing: no extra call per file.
    item.metadata().is_ok_and(|m| m.file_attributes() & 0x2 != 0)
}

#[cfg(not(windows))]
fn hidden_attribute(_item: &std::fs::DirEntry) -> bool {
    false
}

/// Gathers results and hands them over as SRCH-13 says.
struct Batches<'a> {
    deliver: &'a mut dyn FnMut(Vec<Entry>),
    batch: Vec<Entry>,
    last: Instant,
    total: usize,
}

impl<'a> Batches<'a> {
    fn new(deliver: &'a mut dyn FnMut(Vec<Entry>)) -> Self {
        Batches {
            deliver,
            batch: Vec::new(),
            last: Instant::now(),
            total: 0,
        }
    }

    fn push(&mut self, entry: Entry) {
        self.batch.push(entry);
        self.total += 1;
        if self.batch.len() >= BATCH {
            self.flush();
        } else {
            self.tick();
        }
    }

    /// Called often: a batch that has waited long enough goes out, even if
    /// nothing else is found (a lone early result must not wait for the end).
    fn tick(&mut self) {
        if !self.batch.is_empty() && self.last.elapsed() > BATCH_WAIT {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if !self.batch.is_empty() {
            (self.deliver)(std::mem::take(&mut self.batch));
        }
        self.last = Instant::now();
    }

    fn full(&self) -> bool {
        self.total >= LIMIT
    }
}

/// SRCH-06 to 15: every item below `request.root` whose name matches, the
/// nearest first. `deliver` gets them in batches; nothing is delivered after
/// `cancel` is seen set, and what was not yet delivered is dropped.
pub fn by_name(request: &Request, cancel: &AtomicBool, deliver: &mut dyn FnMut(Vec<Entry>)) -> Outcome {
    let matcher = Matcher::new(&request.pattern);
    let stopped = || cancel.load(Ordering::Relaxed);
    let skipped = |path: &Path| request.skip.iter().any(|s| path.starts_with(s));
    // SRCH-09: starting inside one of them, the user means it.
    let skip_none = skipped(&request.root);
    let mut out = Batches::new(deliver);
    // SRCH-08: a queue, not a stack: what is near comes first.
    let mut queue = VecDeque::from([request.root.clone()]);
    'walk: while let Some(dir) = queue.pop_front() {
        if stopped() || out.full() {
            break;
        }
        // A folder that cannot be opened is passed by without a word.
        let Ok(items) = std::fs::read_dir(&dir) else {
            continue;
        };
        for item in items.flatten() {
            if stopped() || out.full() {
                break 'walk;
            }
            out.tick();
            if !request.show_hidden && is_hidden(&item) {
                continue;
            }
            let name = item.file_name();
            // The kind comes with the listing where the system gives it. A
            // link to a folder is not a folder here: it is never entered
            // (no loops), though it may itself be a result.
            if item.file_type().is_ok_and(|t| t.is_dir()) {
                let sub = dir.join(&name);
                if skip_none || !skipped(&sub) {
                    queue.push_back(sub);
                }
            }
            if matcher.matches(&name) {
                // SRCH-12: size and date are read only for what matches.
                out.push(Entry::read(&dir.join(&name)));
            }
        }
    }
    finish(out, stopped())
}

fn finish(mut out: Batches, cancelled: bool) -> Outcome {
    // SRCH-15: a cancelled search does not finish, it just stops.
    if !cancelled {
        out.flush();
    }
    Outcome {
        total: out.total,
        cancelled,
        more: !cancelled && out.full(),
        ..Outcome::default()
    }
}

// ------------------------------------------------------------------ inside files

/// SRCH-18: what `rg` is called with. The text is taken as it is, not as an
/// expression; capitals are ignored, accents are not.
pub fn rg_args(text: &str, root: &Path, show_hidden: bool) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "--files-with-matches",
        "--null",
        "--ignore-case",
        "--fixed-strings",
        "--no-messages",
        "--max-filesize",
        "50M",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    if show_hidden {
        args.push("--hidden".into());
    }
    // After `--` nothing is an option, whatever the text starts with.
    args.push("--".into());
    args.push(text.into());
    args.push(root.into());
    args
}

/// SRCH-19: `rg --null` writes one path after another, each ended by a NUL
/// byte; they arrive in pieces cut anywhere.
#[derive(Debug, Default)]
pub struct NulPaths {
    pending: Vec<u8>,
}

impl NulPaths {
    /// The paths completed by these bytes.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<PathBuf> {
        self.pending.extend_from_slice(bytes);
        let mut out = Vec::new();
        let mut start = 0;
        while let Some(len) = self.pending[start..].iter().position(|b| *b == 0) {
            if len > 0 {
                out.push(path_from_bytes(&self.pending[start..start + len]));
            }
            start += len + 1;
        }
        self.pending.drain(..start);
        out
    }
}

#[cfg(unix)]
fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(OsStr::from_bytes(bytes))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    // `rg` writes paths as UTF-8 here.
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

/// SRCH-18, SRCH-19: the files below `request.root` whose text holds
/// `request.pattern`, as `rg` finds them. `program` is `rg` as this system
/// wants it started (`luna_platform::run::background_command("rg")`); the
/// arguments are added here. `rg` leaves out binary files and what a
/// `.gitignore` hides. Without `rg`, [`Outcome::no_program`] says so.
pub fn by_contents(request: &Request, mut program: Command, cancel: &AtomicBool, deliver: &mut dyn FnMut(Vec<Entry>)) -> Outcome {
    program
        .args(rg_args(&request.pattern, &request.root, request.show_hidden))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = match program.spawn() {
        Ok(child) => child,
        Err(e) => {
            return Outcome {
                no_program: e.kind() == std::io::ErrorKind::NotFound,
                error: (e.kind() != std::io::ErrorKind::NotFound).then(|| e.to_string()),
                ..Outcome::default()
            }
        }
    };
    // A pipe cannot be read «for 200 ms at most», so another thread reads it
    // and this one waits for the pieces, looking at the flag in between.
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(16);
    let mut pipe = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut buf = vec![0u8; 64 * 1024];
        while let Some(Ok(n)) = pipe.as_mut().map(|p| p.read(&mut buf)) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let stopped = || cancel.load(Ordering::Relaxed);
    let mut out = Batches::new(deliver);
    let mut paths = NulPaths::default();
    let mut ended = false;
    while !stopped() && !out.full() {
        match rx.recv_timeout(RG_SLICE) {
            Ok(bytes) => {
                for path in paths.feed(&bytes) {
                    if stopped() || out.full() {
                        break;
                    }
                    out.push(Entry::read(&path));
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => out.tick(),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                ended = true;
                break;
            }
        }
    }
    // Closing our end lets the reading thread go if it is waiting to send.
    drop(rx);
    if ended {
        let _ = child.wait();
    } else {
        // Cancelled, or enough: `rg` is killed and waited for a second at most.
        let _ = child.kill();
        let until = Instant::now() + RG_KILL_WAIT;
        while matches!(child.try_wait(), Ok(None)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let _ = reader.join();
    finish(out, stopped())
}

// ------------------------------------------------------------------ limits

/// MOD-47: «Modificado» in the «Filtros» menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateLimit {
    #[default]
    Any,
    Today,
    Week,
    Month,
    Year,
}

/// MOD-48: «Tamaño» in the «Filtros» menu. 1 MB is always 1 048 576 bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SizeLimit {
    #[default]
    Any,
    Under1Mb,
    Over1Mb,
    Over100Mb,
    Over1Gb,
}

const MB: u64 = 1024 * 1024;

impl DateLimit {
    /// In the order of the menu (SRCH-05).
    pub const ALL: [DateLimit; 5] = [DateLimit::Any, DateLimit::Today, DateLimit::Week, DateLimit::Month, DateLimit::Year];

    /// The entry of the menu.
    pub fn text(self, lang: Lang) -> &'static str {
        tr(
            lang,
            match self {
                DateLimit::Any => "En cualquier fecha",
                DateLimit::Today => "Hoy",
                DateLimit::Week => "Últimos 7 días",
                DateLimit::Month => "Últimos 30 días",
                DateLimit::Year => "Este año",
            },
        )
    }

    /// The first second that passes, or `None` if any does. «Today» and
    /// «this year» start at midnight; the other two go back that many days
    /// on the calendar, to the same time of day (as Luna 1.5.1 does).
    pub fn since<Tz: TimeZone>(self, now: &DateTime<Tz>) -> Option<i64> {
        let midnight = |year: i32, month: u32, day: u32| now.timezone().with_ymd_and_hms(year, month, day, 0, 0, 0).earliest().map(|t| t.timestamp());
        match self {
            DateLimit::Any => None,
            DateLimit::Today => midnight(now.year(), now.month(), now.day()),
            DateLimit::Week => now.clone().checked_sub_days(Days::new(7)).map(|t| t.timestamp()),
            DateLimit::Month => now.clone().checked_sub_days(Days::new(30)).map(|t| t.timestamp()),
            DateLimit::Year => midnight(now.year(), 1, 1),
        }
    }
}

impl SizeLimit {
    /// In the order of the menu (SRCH-05).
    pub const ALL: [SizeLimit; 5] = [
        SizeLimit::Any,
        SizeLimit::Under1Mb,
        SizeLimit::Over1Mb,
        SizeLimit::Over100Mb,
        SizeLimit::Over1Gb,
    ];

    /// The entry of the menu.
    pub fn text(self, lang: Lang) -> &'static str {
        tr(
            lang,
            match self {
                SizeLimit::Any => "Cualquier tamaño",
                SizeLimit::Under1Mb => "Menos de 1 MB",
                SizeLimit::Over1Mb => "Más de 1 MB",
                SizeLimit::Over100Mb => "Más de 100 MB",
                SizeLimit::Over1Gb => "Más de 1 GB",
            },
        )
    }

    /// The comparisons are strict: a file of exactly 1 MB is neither
    /// «less than» nor «more than» 1 MB.
    pub fn accepts(self, bytes: u64) -> bool {
        match self {
            SizeLimit::Any => true,
            SizeLimit::Under1Mb => bytes < MB,
            SizeLimit::Over1Mb => bytes > MB,
            SizeLimit::Over100Mb => bytes > 100 * MB,
            SizeLimit::Over1Gb => bytes > 1024 * MB,
        }
    }
}

/// The two limits of the «Filtros» menu. They add to the quick filter and
/// to a search (MOD-49), and are applied to what is shown, not to the walk:
/// changing them does not search again (SRCH-17).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub date: DateLimit,
    pub size: SizeLimit,
}

impl Limits {
    pub fn is_any(&self) -> bool {
        *self == Limits::default()
    }

    /// PAN-67: what the button says, «Filtros» or «Filtros: 7 días · > 1 MB».
    pub fn label(&self, lang: Lang) -> String {
        let date = match self.date {
            DateLimit::Any => "",
            DateLimit::Today => tr(lang, "hoy"),
            DateLimit::Week => tr(lang, "7 días"),
            DateLimit::Month => tr(lang, "30 días"),
            DateLimit::Year => tr(lang, "este año"),
        };
        let size = match self.size {
            SizeLimit::Any => "",
            SizeLimit::Under1Mb => "< 1 MB",
            SizeLimit::Over1Mb => "> 1 MB",
            SizeLimit::Over100Mb => "> 100 MB",
            SizeLimit::Over1Gb => "> 1 GB",
        };
        let on: Vec<&str> = [date, size].into_iter().filter(|s| !s.is_empty()).collect();
        if on.is_empty() {
            tr(lang, "Filtros").to_string()
        } else {
            format!("{}: {}", tr(lang, "Filtros"), on.join(" · "))
        }
    }

    /// The limits as they stand at `now`, ready to try many items against.
    pub fn at<Tz: TimeZone>(&self, now: &DateTime<Tz>) -> Cut {
        Cut {
            since: self.date.since(now),
            size: self.size,
        }
    }

    /// The limits as they stand now, in the local time (what the window uses).
    pub fn now(&self) -> Cut {
        self.at(&chrono::Local::now())
    }
}

/// [`Limits`] with the date worked out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    since: Option<i64>,
    size: SizeLimit,
}

impl Cut {
    pub fn accepts(&self, e: &Entry) -> bool {
        // MOD-47: folders too, by their own date.
        if self.since.is_some_and(|from| e.mtime < from) {
            return false;
        }
        match self.size {
            SizeLimit::Any => true,
            // MOD-48: with a size limit no folder is shown.
            _ if e.is_dir => false,
            limit => limit.accepts(e.size.unwrap_or(0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;
    use std::sync::atomic::AtomicBool;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-search-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn request(root: &Path, pattern: &str) -> Request {
        Request {
            root: root.to_owned(),
            pattern: pattern.to_string(),
            ..Request::default()
        }
    }

    /// Runs a search by name to its end: the names found, in the order they came.
    fn find(request: &Request) -> (Vec<String>, Outcome) {
        let mut found = Vec::new();
        let outcome = by_name(request, &AtomicBool::new(false), &mut |batch| found.extend(batch));
        let names = found
            .iter()
            .map(|e| (location(&request.root, &e.path) + "/" + &e.display_name()).replace('\\', "/"))
            .collect();
        (names, outcome)
    }

    fn matches(pattern: &str, name: &str) -> bool {
        Matcher::new(pattern).matches(OsStr::new(name))
    }

    #[test]
    fn srch_02_03_when_the_text_is_enough() {
        assert!(!worth_searching("a", false, false));
        assert!(worth_searching("ab", false, false));
        assert!(!worth_searching("  ab ", true, false));
        assert!(worth_searching("abc", true, false));
        // Spaces around do not count.
        assert!(!worth_searching(" a  ", false, false));
        // Enter searches with whatever there is, but not with nothing.
        assert!(worth_searching("a", true, true));
        assert!(!worth_searching("   ", false, true));
        assert_eq!(TYPING_WAIT, Duration::from_millis(350));
    }

    #[test]
    fn srch_10_11_a_part_of_the_name_without_case_or_accents() {
        assert!(matches("musica", "Música 2024"));
        assert!(matches("MÚSICA", "musica.txt"));
        assert!(matches("nino", "El niño.pdf"));
        assert!(matches("ÑU", "ñu"));
        assert!(matches("report", "Annual-REPORT.odt"));
        assert!(!matches("reports", "Annual-REPORT.odt"));
        // An ASCII text against a name that is not, and the other way round.
        assert!(matches("cafe", "Café.txt"));
        assert!(!matches("café", "cofee.txt"));
        assert!(matches("", "cualquiera"));
        assert!(!Matcher::new("musica").is_glob());
    }

    #[test]
    fn srch_10_a_glob_is_the_whole_name_with_accents_told_apart() {
        assert!(Matcher::new("*.txt").is_glob());
        assert!(matches("*.TXT", "notas.txt"));
        assert!(matches("*.txt", "NOTAS.TXT"));
        // The whole name, not a part of it.
        assert!(!matches("*.txt", "notas.txt.bak"));
        assert!(!matches("nota?", "notas.txt"));
        assert!(matches("nota?.*", "notas.txt"));
        // Accents count in a glob.
        assert!(!matches("musica*", "Música 2024"));
        assert!(matches("música*", "MÚSICA 2024"));
        // `?` is one character, not one byte.
        assert!(matches("ni?o", "niño"));
        assert!(matches("*", ".oculto"));
        assert!(matches("a**b", "a-b"));
        assert!(!matches("a*b", "a-c"));
        assert!(matches("*a*b*c*", "xxaxxbxxcxx"));
        assert!(!matches("*a*b*c*", "xxaxxcxxbxx"));
    }

    #[test]
    fn srch_10_glob_classes() {
        assert!(matches("foto[0-9].jpg", "FOTO7.JPG"));
        assert!(!matches("foto[0-9].jpg", "fotoX.jpg"));
        assert!(matches("[a-c]*", "Barco"));
        assert!(matches("[A-C]*", "barco"));
        assert!(!matches("[!a-c]*", "barco"));
        assert!(matches("[^a-c]*", "zorro"));
        assert!(matches("[]x]", "]"));
        assert!(matches("[a-]", "-"));
        // Never closed: it is just a character.
        assert!(matches("a[b", "A[B"));
        // A backslash takes the next character as it is.
        assert!(matches(r"\*.txt", "*.txt"));
        assert!(!matches(r"\*.txt", "a.txt"));
    }

    #[cfg(unix)]
    #[test]
    fn gen_08_a_name_that_is_not_text_can_still_match() {
        use std::os::unix::ffi::OsStrExt;
        let name = OsStr::from_bytes(b"caf\xe9-notas.txt");
        assert!(Matcher::new("notas").matches(name));
        assert!(Matcher::new("*.txt").matches(name));
        assert!(!Matcher::new("café").matches(name));
    }

    #[test]
    fn srch_08_nearest_first_and_hidden_only_when_shown() {
        let d = temp("walk");
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::create_dir_all(d.join(".git/objects")).unwrap();
        std::fs::write(d.join("a/b/nota honda.txt"), b"").unwrap();
        std::fs::write(d.join("a/nota media.txt"), b"").unwrap();
        std::fs::write(d.join("nota.txt"), b"12345").unwrap();
        std::fs::write(d.join(".nota oculta"), b"").unwrap();
        std::fs::write(d.join(".git/objects/nota"), b"").unwrap();
        std::fs::write(d.join("otra cosa"), b"").unwrap();

        let (names, outcome) = find(&request(&d, "nota"));
        assert_eq!(names, ["./nota.txt", "./a/nota media.txt", "./a/b/nota honda.txt"]);
        assert_eq!(
            outcome,
            Outcome {
                total: 3,
                ..Outcome::default()
            }
        );

        let mut all = request(&d, "nota");
        all.show_hidden = true;
        let (names, _) = find(&all);
        assert_eq!(names.len(), 5);
        // The first level comes before anything deeper.
        assert!(names[..2].contains(&"./nota.txt".to_string()) && names[..2].contains(&"./.nota oculta".to_string()));
        assert!(names.contains(&"./.git/objects/nota".to_string()));

        // A folder is a result too, and what matches is read: size and date.
        let mut found = Vec::new();
        by_name(&request(&d, "*"), &AtomicBool::new(false), &mut |b| found.extend(b));
        let folder = found.iter().find(|e| e.path == d.join("a")).unwrap();
        let file = found.iter().find(|e| e.path == d.join("nota.txt")).unwrap();
        assert!(folder.is_dir && !file.is_dir);
        assert_eq!(file.size, Some(5));
        assert!(file.mtime > 0);
        // An empty result.
        assert_eq!(find(&request(&d, "no-hay-nada-así")).1.total, 0);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn srch_08_links_to_folders_are_results_but_are_not_entered() {
        let d = temp("links");
        std::fs::create_dir(d.join("real")).unwrap();
        std::fs::write(d.join("real/dato"), b"").unwrap();
        // A loop: a link to the folder that holds it.
        std::os::unix::fs::symlink(&d, d.join("real/dato-vuelta")).unwrap();
        std::os::unix::fs::symlink("real", d.join("dato-enlace")).unwrap();
        let (mut names, _) = find(&request(&d, "dato"));
        names.sort();
        assert_eq!(names, ["./dato-enlace", "./real/dato", "./real/dato-vuelta"]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn srch_08_a_folder_that_cannot_be_opened_is_passed_by() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("closed");
        std::fs::create_dir(d.join("cerrada")).unwrap();
        std::fs::write(d.join("cerrada/dato"), b"").unwrap();
        std::fs::write(d.join("dato"), b"").unwrap();
        std::fs::set_permissions(d.join("cerrada"), std::fs::Permissions::from_mode(0o000)).unwrap();
        let (names, outcome) = find(&request(&d, "dato"));
        std::fs::set_permissions(d.join("cerrada"), std::fs::Permissions::from_mode(0o755)).unwrap();
        // (Whoever runs the tests as root opens everything.)
        assert!(names == ["./dato"] || names == ["./dato", "./cerrada/dato"]);
        assert!(!outcome.cancelled && outcome.error.is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn srch_09_folders_that_are_not_entered_unless_the_search_starts_there() {
        let d = temp("skip");
        std::fs::create_dir_all(d.join("proc/1")).unwrap();
        std::fs::create_dir_all(d.join("process")).unwrap();
        std::fs::write(d.join("proc/1/dato"), b"").unwrap();
        std::fs::write(d.join("process/dato"), b"").unwrap();
        let mut r = request(&d, "dato");
        r.skip = vec![d.join("proc")];
        // «process» only starts like «proc»: it is another folder.
        assert_eq!(find(&r).0, ["./process/dato"]);
        // The folder itself can still be found: it is its inside that is left alone.
        r.pattern = "proc".into();
        assert_eq!(find(&r).0, ["./proc", "./process"]);
        // Starting inside, nothing is left out.
        r.root = d.join("proc");
        r.pattern = "dato".into();
        assert_eq!(find(&r).0, ["./1/dato"]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn srch_13_14_batches_of_300_and_no_more_than_the_limit() {
        let d = temp("many");
        // More files than the limit, spread over folders.
        let per_folder = 1_000;
        let folders = LIMIT / per_folder + 1;
        for f in 0..folders {
            let sub = d.join(format!("c{f:02}"));
            std::fs::create_dir(&sub).unwrap();
            for i in 0..per_folder {
                std::fs::write(sub.join(format!("f{i}")), b"").unwrap();
            }
        }
        let mut sizes = Vec::new();
        let outcome = by_name(&request(&d, "f*"), &AtomicBool::new(false), &mut |batch| sizes.push(batch.len()));
        assert_eq!(outcome.total, LIMIT);
        assert!(outcome.more && !outcome.cancelled);
        assert_eq!(sizes.iter().sum::<usize>(), LIMIT);
        assert!(sizes.iter().all(|n| (1..=BATCH).contains(n)));
        // Below the limit nothing says there is more.
        let outcome = by_name(&request(&d, "f1?"), &AtomicBool::new(false), &mut |_| ());
        assert_eq!((outcome.total, outcome.more), (10 * folders, false));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The first «Duda» of the part: a lone result must not wait for the end
    /// of the walk.
    #[test]
    fn srch_13_a_small_batch_goes_out_by_time() {
        let mut got: Vec<usize> = Vec::new();
        let mut deliver = |batch: Vec<Entry>| got.push(batch.len());
        let mut out = Batches::new(&mut deliver);
        out.push(Entry::read(Path::new("/no-existe/a")));
        out.tick();
        std::thread::sleep(BATCH_WAIT + Duration::from_millis(30));
        // Nothing else was found, and still it goes out.
        out.tick();
        out.tick();
        out.push(Entry::read(Path::new("/no-existe/b")));
        let outcome = finish(out, false);
        assert_eq!(got, [1, 1]);
        assert_eq!(outcome.total, 2);
    }

    #[test]
    fn srch_15_cancelling_stops_it_and_delivers_nothing_more() {
        let d = temp("cancel");
        for f in 0..5 {
            let sub = d.join(format!("c{f}"));
            std::fs::create_dir(&sub).unwrap();
            for i in 0..400 {
                std::fs::write(sub.join(format!("f{i}")), b"").unwrap();
            }
        }
        // Cancelled before it starts: nothing at all.
        let cancel = AtomicBool::new(true);
        let mut batches = 0;
        let outcome = by_name(&request(&d, "f*"), &cancel, &mut |_| batches += 1);
        assert!(outcome.cancelled && !outcome.more);
        assert_eq!((batches, outcome.total), (0, 0));
        // Cancelled when the first batch arrives: that one is the last.
        let cancel = AtomicBool::new(false);
        let mut delivered = 0;
        let outcome = by_name(&request(&d, "f*"), &cancel, &mut |batch| {
            delivered += batch.len();
            cancel.store(true, Ordering::Relaxed);
        });
        assert!(outcome.cancelled);
        assert!((1..=BATCH).contains(&delivered));
        assert_eq!(outcome.total, delivered);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn srch_13_what_the_status_bar_says() {
        let done = |total, more| Outcome {
            total,
            more,
            ..Outcome::default()
        };
        assert_eq!(status(12, None, Lang::Es), "Buscando… 12 resultados");
        assert_eq!(status(12, Some(&done(12, false)), Lang::Es), "12 resultados");
        assert_eq!(status(0, Some(&done(0, false)), Lang::Es), "Sin resultados");
        assert_eq!(status(0, Some(&done(0, false)), Lang::En), "No results");
        assert_eq!(status(3, None, Lang::En), "Searching… 3 results");
        // Told, which Luna 1.5.1 does not: there may be more, and `rg` is missing.
        assert_eq!(status(LIMIT, Some(&done(LIMIT, true)), Lang::Es), "20000 resultados o más");
        let missing = Outcome {
            no_program: true,
            ..Outcome::default()
        };
        assert!(status(0, Some(&missing), Lang::Es).contains("ripgrep"));
    }

    #[test]
    fn pan_70_the_place_of_a_result() {
        let sep = std::path::MAIN_SEPARATOR;
        let root = Path::new("/home/ana");
        assert_eq!(location(root, &root.join("nota.txt")), ".");
        assert_eq!(
            location(root, &root.join("docs").join("viejo").join("nota.txt")),
            format!(".{sep}docs{sep}viejo")
        );
        // From the root of the disk it is «./etc», not «.etc».
        #[cfg(unix)]
        assert_eq!(location(Path::new("/"), Path::new("/etc/hosts")), "./etc");
        #[cfg(unix)]
        assert_eq!(location(Path::new("/"), Path::new("/vmlinuz")), ".");
    }

    #[test]
    fn srch_18_how_rg_is_called() {
        let text = |args: Vec<OsString>| args.iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ");
        assert_eq!(
            text(rg_args("hola mundo", Path::new("/home/ana"), false)),
            "--files-with-matches --null --ignore-case --fixed-strings --no-messages --max-filesize 50M -- hola mundo /home/ana"
        );
        let hidden = rg_args("-e", Path::new("/x"), true);
        // `--hidden` only when hidden files are shown; the text is one
        // argument, after `--`, whatever it looks like.
        assert_eq!(
            text(hidden.clone()),
            "--files-with-matches --null --ignore-case --fixed-strings --no-messages --max-filesize 50M --hidden -- -e /x"
        );
        assert_eq!(hidden.len(), 11);
        assert_eq!(rg_args("a b", Path::new("/x"), false)[8], OsString::from("a b"));
    }

    #[test]
    fn srch_19_paths_between_nul_bytes_cut_anywhere() {
        let mut p = NulPaths::default();
        assert_eq!(p.feed(b"/a/uno.txt\0/a/d"), [PathBuf::from("/a/uno.txt")]);
        assert!(p.feed(b"os").is_empty());
        assert_eq!(p.feed(b".txt\0/a/con\nsalto\0"), [PathBuf::from("/a/dos.txt"), PathBuf::from("/a/con\nsalto")]);
        assert!(p.feed(b"").is_empty());
        // What never got its NUL is not a path.
        assert!(p.feed(b"/a/a-medias").is_empty());
        assert_eq!(p.feed(b"\0\0"), [PathBuf::from("/a/a-medias")]);
    }

    #[cfg(unix)]
    #[test]
    fn srch_19_paths_that_are_not_text_survive() {
        use std::os::unix::ffi::OsStrExt;
        let mut p = NulPaths::default();
        let got = p.feed(b"/a/caf\xe9.txt\0");
        assert_eq!(got[0].as_os_str().as_bytes(), b"/a/caf\xe9.txt");
    }

    /// What Luna 1.5.1 did not tell: without `rg` the search says so.
    #[test]
    fn srch_18_without_rg_it_says_so() {
        let d = temp("no-rg");
        let mut batches = 0;
        let program = Command::new("luna-rs-no-existe-este-programa");
        let outcome = by_contents(&request(&d, "hola"), program, &AtomicBool::new(false), &mut |_| batches += 1);
        assert!(outcome.no_program && !outcome.cancelled && outcome.error.is_none());
        assert_eq!((outcome.total, batches), (0, 0));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// With the real `rg`, where there is one.
    #[test]
    fn srch_18_19_rg_finds_the_text_inside_files() {
        if Command::new("rg")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            eprintln!("rg is not installed: the search inside files was not tried");
            return;
        }
        let d = temp("rg");
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("uno.txt"), "primera línea\nAquí está la CLAVE secreta\n").unwrap();
        std::fs::write(d.join("sub/dos.md"), "otra clave.*\n").unwrap();
        std::fs::write(d.join("tres.txt"), "nada que ver\n").unwrap();
        std::fs::write(d.join(".oculto.txt"), "clave escondida\n").unwrap();
        let run = |r: &Request| {
            let mut found = Vec::new();
            let outcome = by_contents(r, Command::new("rg"), &AtomicBool::new(false), &mut |b| found.extend(b));
            let mut names: Vec<String> = found
                .iter()
                .map(|e| e.path.strip_prefix(&d).unwrap().to_string_lossy().replace('\\', "/"))
                .collect();
            names.sort();
            (names, outcome, found)
        };
        // Capitals are ignored.
        let (names, outcome, found) = run(&request(&d, "clave"));
        assert_eq!(names, ["sub/dos.md", "uno.txt"]);
        assert_eq!((outcome.total, outcome.cancelled, outcome.no_program), (2, false, false));
        assert!(found.iter().all(|e| !e.broken && e.size.is_some()));
        // Hidden files only when they are shown.
        let mut hidden = request(&d, "clave");
        hidden.show_hidden = true;
        assert_eq!(run(&hidden).0, [".oculto.txt", "sub/dos.md", "uno.txt"]);
        // The text is taken as it is: «.*» is a dot and an asterisk.
        assert_eq!(run(&request(&d, "clave.*")).0, ["sub/dos.md"]);
        // Accents are told apart, and a text that starts like an option is a text.
        assert_eq!(run(&request(&d, "linea")).0, Vec::<String>::new());
        assert_eq!(run(&request(&d, "--null")).2.len(), 0);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A stand-in for `rg` that writes one path and then hangs: cancelling
    /// must kill it instead of waiting for it.
    #[cfg(unix)]
    #[test]
    fn srch_19_cancelling_kills_the_program() {
        let d = temp("kill");
        std::fs::write(d.join("uno.txt"), b"x").unwrap();
        // The folder is the last argument it is given.
        let mut program = Command::new("sh");
        program.args(["-c", r#"for last; do :; done; printf '%s/uno.txt\0' "$last"; exec sleep 30"#, "sh"]);
        let cancel = AtomicBool::new(false);
        let mut found = Vec::new();
        let started = Instant::now();
        let outcome = by_contents(&request(&d, "x"), program, &cancel, &mut |batch| {
            found.extend(batch);
            cancel.store(true, Ordering::Relaxed);
        });
        assert!(started.elapsed() < Duration::from_secs(10), "it waited for the program");
        assert!(outcome.cancelled && !outcome.more);
        // The lone result came by time, before the program ended.
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, d.join("uno.txt"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    fn entry(is_dir: bool, size: u64, mtime: i64) -> Entry {
        let mut e = Entry::read(Path::new("/no-existe/x"));
        e.is_dir = is_dir;
        e.size = (!is_dir).then_some(size);
        e.mtime = mtime;
        e
    }

    #[test]
    fn mod_47_date_limits() {
        // 15 March 2026, 10:30, two hours east of Greenwich.
        let zone = FixedOffset::east_opt(2 * 3600).unwrap();
        let now = zone.with_ymd_and_hms(2026, 3, 15, 10, 30, 0).unwrap();
        let at = |y, m, d, h, min| zone.with_ymd_and_hms(y, m, d, h, min, 0).unwrap().timestamp();
        assert_eq!(DateLimit::Any.since(&now), None);
        assert_eq!(DateLimit::Today.since(&now), Some(at(2026, 3, 15, 0, 0)));
        assert_eq!(DateLimit::Week.since(&now), Some(at(2026, 3, 8, 10, 30)));
        assert_eq!(DateLimit::Month.since(&now), Some(at(2026, 2, 13, 10, 30)));
        assert_eq!(DateLimit::Year.since(&now), Some(at(2026, 1, 1, 0, 0)));

        let today = Limits {
            date: DateLimit::Today,
            ..Limits::default()
        }
        .at(&now);
        assert!(today.accepts(&entry(false, 1, at(2026, 3, 15, 0, 0))));
        assert!(!today.accepts(&entry(false, 1, at(2026, 3, 14, 23, 59))));
        // Folders too, by their own date.
        assert!(today.accepts(&entry(true, 0, at(2026, 3, 15, 9, 0))));
        assert!(!today.accepts(&entry(true, 0, at(2026, 3, 1, 9, 0))));
        // No limit lets everything through, also what has no date.
        assert!(Limits::default().at(&now).accepts(&entry(false, 0, 0)));
        assert!(Limits::default().is_any());
    }

    #[test]
    fn mod_48_size_limits_are_strict_and_hide_folders() {
        let now = FixedOffset::east_opt(0).unwrap().with_ymd_and_hms(2026, 3, 15, 10, 30, 0).unwrap();
        let cut = |size| Limits { size, ..Limits::default() }.at(&now);
        let file = |bytes| entry(false, bytes, 1);
        assert!(cut(SizeLimit::Under1Mb).accepts(&file(MB - 1)));
        assert!(!cut(SizeLimit::Under1Mb).accepts(&file(MB)));
        assert!(!cut(SizeLimit::Over1Mb).accepts(&file(MB)));
        assert!(cut(SizeLimit::Over1Mb).accepts(&file(MB + 1)));
        assert!(!cut(SizeLimit::Over100Mb).accepts(&file(100 * MB)));
        assert!(cut(SizeLimit::Over100Mb).accepts(&file(100 * MB + 1)));
        assert!(!cut(SizeLimit::Over1Gb).accepts(&file(1024 * MB)));
        assert!(cut(SizeLimit::Over1Gb).accepts(&file(1024 * MB + 1)));
        // 1 MB is 1 048 576 bytes, not a million.
        assert!(cut(SizeLimit::Under1Mb).accepts(&file(1_000_001)));
        for limit in SizeLimit::ALL {
            assert_eq!(cut(limit).accepts(&entry(true, 0, 1)), limit == SizeLimit::Any);
        }
    }

    #[test]
    fn mod_49_both_limits_add_up() {
        let zone = FixedOffset::east_opt(0).unwrap();
        let now = zone.with_ymd_and_hms(2026, 3, 15, 10, 30, 0).unwrap();
        let cut = Limits {
            date: DateLimit::Week,
            size: SizeLimit::Over1Mb,
        }
        .at(&now);
        let recent = now.timestamp() - 3600;
        let old = now.timestamp() - 30 * 86400;
        assert!(cut.accepts(&entry(false, 2 * MB, recent)));
        assert!(!cut.accepts(&entry(false, 2 * MB, old)));
        assert!(!cut.accepts(&entry(false, 10, recent)));
    }

    #[test]
    fn pan_67_the_button_and_the_menu() {
        let limits = |date, size| Limits { date, size };
        assert_eq!(Limits::default().label(Lang::Es), "Filtros");
        assert_eq!(limits(DateLimit::Today, SizeLimit::Over1Mb).label(Lang::Es), "Filtros: hoy · > 1 MB");
        assert_eq!(limits(DateLimit::Week, SizeLimit::Any).label(Lang::Es), "Filtros: 7 días");
        assert_eq!(limits(DateLimit::Any, SizeLimit::Over1Gb).label(Lang::Es), "Filtros: > 1 GB");
        assert_eq!(limits(DateLimit::Year, SizeLimit::Under1Mb).label(Lang::En), "Filters: this year · < 1 MB");
        let dates: Vec<&str> = DateLimit::ALL.iter().map(|d| d.text(Lang::Es)).collect();
        assert_eq!(dates, ["En cualquier fecha", "Hoy", "Últimos 7 días", "Últimos 30 días", "Este año"]);
        let sizes: Vec<&str> = SizeLimit::ALL.iter().map(|s| s.text(Lang::Es)).collect();
        assert_eq!(sizes, ["Cualquier tamaño", "Menos de 1 MB", "Más de 1 MB", "Más de 100 MB", "Más de 1 GB"]);
        assert_eq!(DateLimit::Month.text(Lang::En), "Last 30 days");
    }
}
