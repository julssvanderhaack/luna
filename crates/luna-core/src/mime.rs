//! The type of a file as the system's MIME database tells it (MOD-16 to
//! MOD-20): the freedesktop shared-mime-info files, read here with no
//! library. Where there is no such database (Windows, macOS, a bare system)
//! [`MimeDb::is_empty`] says so and `kind.rs`, the table of extensions, is
//! what is left.
//!
//! The caller says which folders hold the database (`luna-platform` knows:
//! `…/share/mime` of each data directory, the most important first), so the
//! tests run against a made-up one.
//!
//! What is read of each folder: `globs2` (or the older `globs`), `magic`,
//! `aliases`, `subclasses`, `generic-icons`, `icons`, and the comment of a
//! type from its own `<media>/<subtype>.xml` the first time it is asked for.
//!
//! Where the rules are not written in REQUISITOS-RUST.md they are the ones
//! of Qt's `QMimeDatabase`, which is what Luna 1.5.1 asks.

use crate::i18n::Lang;
use crate::Entry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What is not recognised.
pub const UNKNOWN: &str = "application/octet-stream";
pub const DIRECTORY: &str = "inode/directory";
/// A file with nothing in it and no name that tells (MOD-18).
pub const EMPTY: &str = "application/x-zerosize";
const PLAIN_TEXT: &str = "text/plain";

/// How much of a file is read to tell its type by content: what Qt reads.
pub const SNIFF_BYTES: usize = 16384;

/// MOD-19: the cache of names is emptied when it grows past this.
const NAME_CACHE_MAX: usize = 4096;

/// How deep the rules of `magic` may nest and how far up a chain of parents
/// is followed: a damaged database must not hang or overflow anything.
const MAX_DEPTH: usize = 32;

/// A type, as its place in [`MimeDb::types`].
type Ty = u32;

/// One pattern that matched a name.
#[derive(Clone, Copy, Debug)]
struct Glob {
    weight: u32,
    /// Characters of the pattern: of two with the same weight the longer wins.
    len: u32,
    ty: Ty,
}

/// A pattern that is neither a whole name nor `*.ext`: `*~`, `readme*`,
/// `*.so.[0-9]*`. Each is tried on every name.
#[derive(Debug)]
struct Wild {
    glob: Glob,
    /// In lower case unless `cs`.
    pattern: Vec<char>,
    /// Told apart by case (the `cs` flag of `globs2`).
    cs: bool,
    /// `*` and then plain text.
    suffix: bool,
}

/// One line of `magic`: these bytes, somewhere from `start`.
#[derive(Debug, Default)]
struct Rule {
    start: usize,
    /// How many places it may start at; 1 is «only at `start`».
    range: usize,
    value: Vec<u8>,
    mask: Option<Vec<u8>>,
    /// If there are any, one of them has to match too.
    children: Vec<Rule>,
}

impl Rule {
    fn matches(&self, data: &[u8]) -> bool {
        let len = self.value.len();
        let Some(last) = data.len().checked_sub(len).filter(|_| len > 0) else {
            return false;
        };
        let end = self.start.saturating_add(self.range.max(1) - 1).min(last);
        let here = |at: usize| match &self.mask {
            None => data[at..at + len] == self.value[..],
            Some(mask) => (0..len).all(|i| data[at + i] & mask[i] == self.value[i] & mask[i]),
        };
        (self.start..=end).any(here) && (self.children.is_empty() || self.children.iter().any(|c| c.matches(data)))
    }
}

#[derive(Debug)]
struct Magic {
    priority: u32,
    ty: Ty,
    rules: Vec<Rule>,
}

/// The names already looked up by one thread (MOD-19). It belongs to the
/// database it was filled from: a new database takes a new cache.
#[derive(Debug, Default)]
pub struct NameCache {
    by_tail: HashMap<String, Option<Ty>>,
    /// How many answers came from the cache, for the tests.
    hits: u64,
}

impl NameCache {
    pub fn len(&self) -> usize {
        self.by_tail.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_tail.is_empty()
    }
}

/// What the listing knows of an item before opening anything (MOD-16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed<'a> {
    pub mime: &'a str,
    /// The name did not tell and has no dot: [`MimeDb::by_content`] is to be
    /// asked later, with the folder already on screen (MOD-08, step 2).
    pub look_inside: bool,
}

/// The database, read once. Asking it changes nothing but the cache of
/// descriptions, so it can be shared between threads.
#[derive(Debug, Default)]
pub struct MimeDb {
    dirs: Vec<PathBuf>,
    types: Vec<Box<str>>,
    /// Whole names, as written and in lower case.
    literal_cs: HashMap<String, Vec<Glob>>,
    literal_ci: HashMap<String, Vec<Glob>>,
    /// `*.ext` patterns by what follows the star, the dot included.
    suffix_cs: HashMap<String, Vec<Glob>>,
    suffix_ci: HashMap<String, Vec<Glob>>,
    wild: Vec<Wild>,
    /// The highest priority first.
    magic: Vec<Magic>,
    /// Another name of a type → the name it is known by.
    aliases: HashMap<String, String>,
    parents: HashMap<String, Vec<String>>,
    generic_icons: HashMap<String, String>,
    icons: HashMap<String, String>,
    /// MOD-20: by type and language.
    descriptions: Mutex<HashMap<(String, &'static str), String>>,
}

fn intern(types: &mut Vec<Box<str>>, ids: &mut HashMap<String, Ty>, name: &str) -> Ty {
    if let Some(ty) = ids.get(name) {
        return *ty;
    }
    let ty = types.len() as Ty;
    types.push(name.into());
    ids.insert(name.to_string(), ty);
    ty
}

fn read_text(path: &Path) -> Option<String> {
    std::fs::read(path).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

impl MimeDb {
    /// Reads the database of those folders (each a `…/mime`), the first one
    /// winning where two disagree. Folders that are not there are skipped.
    pub fn load(dirs: &[PathBuf]) -> MimeDb {
        let mut db = MimeDb {
            dirs: dirs.to_vec(),
            ..MimeDb::default()
        };
        let mut ids: HashMap<String, Ty> = HashMap::new();
        // A folder may say «forget what the less important folders say of
        // this type» (`__NOGLOBS__`, `__NOMAGIC__`).
        let mut no_globs: HashSet<String> = HashSet::new();
        let mut no_magic: HashSet<String> = HashSet::new();
        for dir in dirs {
            // `globs2` has the weights and the flags; `globs` is what older
            // databases have, every pattern weighing 50.
            if let Some(text) = read_text(&dir.join("globs2")) {
                db.add_globs(&text, true, &mut ids, &mut no_globs);
            } else if let Some(text) = read_text(&dir.join("globs")) {
                db.add_globs(&text, false, &mut ids, &mut no_globs);
            }
            if let Ok(bytes) = std::fs::read(dir.join("magic")) {
                let mut sealed = Vec::new();
                for (priority, mime, rules) in parse_magic(&bytes) {
                    if no_magic.contains(&mime) {
                        continue;
                    }
                    if rules.first().is_some_and(|r| r.value == b"__NOMAGIC__") {
                        sealed.push(mime);
                        continue;
                    }
                    let ty = intern(&mut db.types, &mut ids, &mime);
                    db.magic.push(Magic { priority, ty, rules });
                }
                no_magic.extend(sealed);
            }
            for line in read_text(&dir.join("aliases")).unwrap_or_default().lines() {
                if let Some((alias, real)) = line.trim().split_once(char::is_whitespace) {
                    db.aliases.entry(alias.to_string()).or_insert_with(|| real.trim().to_string());
                }
            }
            for line in read_text(&dir.join("subclasses")).unwrap_or_default().lines() {
                if let Some((child, parent)) = line.trim().split_once(char::is_whitespace) {
                    let of = db.parents.entry(child.to_string()).or_default();
                    if !of.iter().any(|p| p == parent.trim()) {
                        of.push(parent.trim().to_string());
                    }
                }
            }
            for (file, into) in [("generic-icons", &mut db.generic_icons), ("icons", &mut db.icons)] {
                for line in read_text(&dir.join(file)).unwrap_or_default().lines() {
                    if let Some((mime, icon)) = line.trim().split_once(':') {
                        into.entry(mime.to_string()).or_insert_with(|| icon.to_string());
                    }
                }
            }
        }
        // Stable: of two with the same priority the more important folder stays first.
        db.magic.sort_by_key(|m| std::cmp::Reverse(m.priority));
        db
    }

    /// Nothing was found to read: there is no database on this system.
    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }

    fn add_globs(&mut self, text: &str, with_weights: bool, ids: &mut HashMap<String, Ty>, no_globs: &mut HashSet<String>) {
        let mut sealed = Vec::new();
        for line in text.lines() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            // `weight:type:pattern[:flags]`, or `type:pattern` in the old file.
            let (weight, mime, pattern, flags) = if with_weights {
                let mut parts = line.splitn(4, ':');
                let (Some(w), Some(m), Some(p)) = (parts.next(), parts.next(), parts.next()) else {
                    continue;
                };
                let Ok(w) = w.trim().parse::<u32>() else { continue };
                (w, m, p, parts.next().unwrap_or_default())
            } else {
                let Some((m, p)) = line.split_once(':') else { continue };
                (50, m, p, "")
            };
            if pattern.is_empty() || no_globs.contains(mime) {
                continue;
            }
            if pattern == "__NOGLOBS__" {
                sealed.push(mime.to_string());
                continue;
            }
            let cs = flags.split(',').any(|f| f.trim() == "cs");
            let pattern = if cs { pattern.to_string() } else { pattern.to_lowercase() };
            let glob = Glob {
                weight,
                len: pattern.chars().count() as u32,
                ty: intern(&mut self.types, ids, mime),
            };
            let has_wildcards = |s: &str| s.contains(['*', '?', '[']);
            let after_star = pattern.strip_prefix('*').filter(|rest| !has_wildcards(rest));
            if !has_wildcards(&pattern) {
                let map = if cs { &mut self.literal_cs } else { &mut self.literal_ci };
                map.entry(pattern).or_default().push(glob);
            } else if let Some(ext) = after_star.filter(|rest| rest.starts_with('.')) {
                let map = if cs { &mut self.suffix_cs } else { &mut self.suffix_ci };
                map.entry(ext.to_string()).or_default().push(glob);
            } else {
                self.wild.push(Wild {
                    glob,
                    suffix: after_star.is_some(),
                    pattern: pattern.chars().collect(),
                    cs,
                });
            }
        }
        no_globs.extend(sealed);
    }

    fn name_of(&self, ty: Option<Ty>) -> &str {
        ty.map(|t| &*self.types[t as usize]).unwrap_or(UNKNOWN)
    }

    /// The patterns that look at the whole name: literals and what is not `*.ext`.
    fn whole_name_hits(&self, name: &str, lower: &str, hits: &mut Vec<Glob>) {
        hits.extend(self.literal_cs.get(name).into_iter().flatten());
        hits.extend(self.literal_ci.get(lower).into_iter().flatten());
        if self.wild.is_empty() {
            return;
        }
        let as_written: Vec<char> = name.chars().collect();
        let lowered: Vec<char> = lower.chars().collect();
        for w in &self.wild {
            let text = if w.cs { &as_written } else { &lowered };
            let matched = if w.suffix {
                // The star stands for something: `*~` is not for a file named `~`.
                text.len() >= w.pattern.len() && text.ends_with(&w.pattern[1..])
            } else {
                fnmatch(&w.pattern, text)
            };
            if matched {
                hits.push(w.glob);
            }
        }
    }

    /// The `*.ext` patterns: one look per dot of the name. A dot that opens
    /// the name is no extension (MOD-18: `.old` is not a `*.old`).
    fn suffix_hits(&self, name: &str, lower: &str, hits: &mut Vec<Glob>) {
        for (map, text) in [(&self.suffix_cs, name), (&self.suffix_ci, lower)] {
            if map.is_empty() {
                continue;
            }
            for (at, _) in text.match_indices('.').filter(|(at, _)| *at > 0) {
                hits.extend(map.get(&text[at..]).into_iter().flatten());
            }
        }
    }

    /// The types of the heaviest patterns and, of those, the longest; by
    /// name, so that the same one is always picked among equals.
    fn best(&self, hits: &[Glob]) -> Vec<Ty> {
        let Some(top) = hits.iter().map(|g| (g.weight, g.len)).max() else {
            return Vec::new();
        };
        let mut v: Vec<Ty> = hits.iter().filter(|g| (g.weight, g.len) == top).map(|g| g.ty).collect();
        v.sort_by(|a, b| self.types[*a as usize].cmp(&self.types[*b as usize]));
        v.dedup();
        v
    }

    fn hits(&self, name: &str) -> Vec<Glob> {
        let lower = name.to_lowercase();
        let mut hits = Vec::new();
        self.whole_name_hits(name, &lower, &mut hits);
        self.suffix_hits(name, &lower, &mut hits);
        hits
    }

    /// MOD-16: the type the name tells, never looking at the file.
    pub fn for_name(&self, name: &str) -> &str {
        self.name_of(self.best(&self.hits(name)).first().copied())
    }

    /// The same answer as [`MimeDb::for_name`], remembered by what follows
    /// the first dot of the name (MOD-19): `a.tar.gz` and `b.tar.gz` are one
    /// question. Names a whole-name pattern applies to are not remembered,
    /// and a name that starts with a dot only shares with itself.
    pub fn for_name_cached(&self, cache: &mut NameCache, name: &str) -> &str {
        let lower = name.to_lowercase();
        let mut hits = Vec::new();
        self.whole_name_hits(name, &lower, &mut hits);
        if !hits.is_empty() {
            self.suffix_hits(name, &lower, &mut hits);
            return self.name_of(self.best(&hits).first().copied());
        }
        let Some(dot) = name.find('.') else {
            return UNKNOWN;
        };
        // `/` is in no name, so this key is nobody else's.
        let tail = if dot == 0 { format!("/{name}") } else { name[dot..].to_string() };
        if let Some(known) = cache.by_tail.get(&tail) {
            cache.hits += 1;
            return self.name_of(*known);
        }
        self.suffix_hits(name, &lower, &mut hits);
        let ty = self.best(&hits).first().copied();
        if cache.by_tail.len() > NAME_CACHE_MAX {
            cache.by_tail.clear();
        }
        cache.by_tail.insert(tail, ty);
        self.name_of(ty)
    }

    /// The type the first bytes of a file tell: [`EMPTY`] for none at all,
    /// what `magic` recognises, plain text if it reads as text, else [`UNKNOWN`].
    pub fn for_data(&self, data: &[u8]) -> &str {
        if data.is_empty() {
            return EMPTY;
        }
        if let Some(m) = self.magic.iter().find(|m| m.rules.iter().any(|r| r.matches(data))) {
            return &self.types[m.ty as usize];
        }
        if looks_like_text(data) {
            PLAIN_TEXT
        } else {
            UNKNOWN
        }
    }

    /// Name and content together, as «open» needs it (APP-10). A name that
    /// tells one type is believed; the content settles a name that tells
    /// several or none.
    pub fn for_name_and_data(&self, name: &str, data: &[u8]) -> &str {
        let hits = self.hits(name);
        let best = self.best(&hits);
        if let [only] = best[..] {
            return &self.types[only as usize];
        }
        let inside = self.for_data(data);
        if inside != UNKNOWN {
            if best.iter().any(|t| &*self.types[*t as usize] == inside) {
                return inside;
            }
            // The name says something more precise than the content does.
            let mut all: Vec<&str> = hits.iter().map(|g| &*self.types[g.ty as usize]).collect();
            all.sort_unstable();
            if let Some(m) = all.into_iter().find(|m| self.is_a(m, inside)) {
                return m;
            }
            if hits.is_empty() {
                return inside;
            }
        }
        self.name_of(best.first().copied())
    }

    /// The type of what is at `path`, following a link: a folder, a pipe or
    /// a device by what it is, a file by its name and its first bytes.
    /// Only a normal file is opened (MOD-17): opening a pipe would wait for ever.
    pub fn for_file(&self, path: &Path) -> &str {
        let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        match std::fs::metadata(path) {
            Ok(meta) => match special_type(&meta) {
                Some(special) => special,
                None => match read_head(path) {
                    Ok(head) => self.for_name_and_data(&name, &head),
                    Err(_) => self.for_name(&name),
                },
            },
            Err(_) => self.for_name(&name),
        }
    }

    /// MOD-16, the first step of a listing: a folder is a folder; anything
    /// else is what its name tells, a link by its own name (MOD-17). The
    /// content is asked for only when the name has no dot and tells nothing.
    pub fn listed(&self, cache: &mut NameCache, e: &Entry) -> Listed<'_> {
        if e.is_dir {
            return Listed {
                mime: DIRECTORY,
                look_inside: false,
            };
        }
        let name = e.name.to_string_lossy();
        let mime = self.for_name_cached(cache, &name);
        Listed {
            mime,
            look_inside: mime == UNKNOWN && !name.contains('.'),
        }
    }

    /// MOD-17, the second step, off the interface's thread: what the content
    /// tells, or `None` when that is nothing better than [`UNKNOWN`] (the
    /// type the item already has stays). Pipes, sockets and devices are
    /// named for what they are and never opened.
    pub fn by_content(&self, path: &Path) -> Option<&str> {
        let meta = std::fs::metadata(path).ok()?;
        if let Some(special) = special_type(&meta) {
            return Some(special);
        }
        let found = self.for_data(&read_head(path).ok()?);
        Some(found).filter(|m| *m != UNKNOWN)
    }

    /// The name a type is known by, if `mime` is another name of it.
    pub fn canonical<'a>(&'a self, mime: &'a str) -> &'a str {
        self.aliases.get(mime).map(String::as_str).unwrap_or(mime)
    }

    /// The other names of a type.
    pub fn aliases_of(&self, mime: &str) -> Vec<&str> {
        let real = self.canonical(mime);
        let mut v: Vec<&str> = self.aliases.iter().filter(|(_, r)| *r == real).map(|(a, _)| a.as_str()).collect();
        v.sort_unstable();
        v
    }

    /// What a type is a kind of, one step up: what `subclasses` says, and
    /// what the freedesktop rules take for granted (every `text/*` is plain
    /// text; what has no parent is a stream of bytes, unless it is no file).
    pub fn parents_of(&self, mime: &str) -> Vec<&str> {
        let mime = self.canonical(mime);
        let mut v: Vec<&str> = Vec::new();
        for p in self.parents.get(mime).into_iter().flatten() {
            let p = self.canonical(p);
            if p != mime && !v.contains(&p) {
                v.push(p);
            }
        }
        let media = mime.split('/').next().unwrap_or_default();
        if media == "text" && mime != PLAIN_TEXT {
            if !v.contains(&PLAIN_TEXT) {
                v.push(PLAIN_TEXT);
            }
        } else if v.is_empty() && mime != UNKNOWN && !matches!(media, "inode" | "all" | "fonts" | "print" | "uri") {
            v.push(UNKNOWN);
        }
        v
    }

    /// Everything a type is a kind of, the nearest first and
    /// [`UNKNOWN`], which says the least, last.
    pub fn ancestors(&self, mime: &str) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        let mut queue: VecDeque<(&str, usize)> = VecDeque::from([(self.canonical(mime), 0)]);
        while let Some((m, depth)) = queue.pop_front() {
            if !seen.insert(m) || depth >= MAX_DEPTH {
                continue;
            }
            for p in self.parents_of(m) {
                if !out.contains(&p) {
                    out.push(p);
                }
                queue.push_back((p, depth + 1));
            }
        }
        if let Some(at) = out.iter().position(|m| *m == UNKNOWN) {
            let last = out.remove(at);
            out.push(last);
        }
        out
    }

    /// Is `mime` a `parent`, or a kind of it? (`text/x-python` is a `text/plain`.)
    pub fn is_a(&self, mime: &str, parent: &str) -> bool {
        let (mime, parent) = (self.canonical(mime), self.canonical(parent));
        mime == parent || self.ancestors(mime).contains(&parent)
    }

    /// APP-04: the names under which an application may have been given for
    /// this type: itself, its other names and everything it is a kind of.
    pub fn chain(&self, mime: &str) -> Vec<String> {
        let mut v: Vec<&str> = vec![mime, self.canonical(mime)];
        v.extend(self.aliases_of(mime));
        v.extend(self.ancestors(mime));
        let mut out: Vec<String> = Vec::new();
        for m in v {
            if !out.iter().any(|o| o == m) {
                out.push(m.to_string());
            }
        }
        out
    }

    /// The comment of a type in that language (`es`, `en_US`, `pt-BR`): the
    /// exact one, else that of the language alone, else the one with no
    /// language. `None` if the database does not know the type.
    pub fn comment(&self, mime: &str, lang: &str) -> Option<String> {
        let mime = self.canonical(mime);
        let (media, subtype) = mime.split_once('/')?;
        // No name of a type has these; with them it would leave the folder.
        if [media, subtype]
            .iter()
            .any(|p| p.is_empty() || p.contains(['\\', '/']) || *p == ".." || *p == ".")
        {
            return None;
        }
        let xml = self.dirs.iter().find_map(|d| read_text(&d.join(media).join(format!("{subtype}.xml"))))?;
        let wanted = lang.replace('_', "-").to_lowercase();
        let base = wanted.split('-').next().unwrap_or_default().to_string();
        let (mut exact, mut by_language, mut plain) = (None, None, None);
        for (of, text) in xml_comments(&xml) {
            let of = of.replace('_', "-").to_lowercase();
            let slot = if of.is_empty() {
                &mut plain
            } else if of == wanted {
                &mut exact
            } else if of == base {
                &mut by_language
            } else {
                continue;
            };
            slot.get_or_insert(text);
        }
        exact.or(by_language).or(plain).filter(|c| !c.is_empty())
    }

    /// MOD-20: what the Type column says. «Carpeta» for a folder; the
    /// database's comment in Luna's language; the type itself where there is
    /// none. Remembered, as the files are only read the first time.
    pub fn description(&self, mime: &str, lang: Lang) -> String {
        if mime == DIRECTORY {
            return if lang == Lang::Es { "Carpeta" } else { "Folder" }.to_string();
        }
        let key = (mime.to_string(), lang.code());
        if let Some(known) = self.descriptions.lock().ok().and_then(|c| c.get(&key).cloned()) {
            return known;
        }
        let text = self.comment(mime, lang.code()).unwrap_or_else(|| mime.to_string());
        if let Ok(mut cache) = self.descriptions.lock() {
            cache.insert(key, text.clone());
        }
        text
    }

    /// The names to try in an icon theme, best first: the one the database
    /// gives the type (`icons`), the type with a dash, and the icon of its
    /// family (`generic-icons`, else `<media>-x-generic`).
    pub fn icon_names(&self, mime: &str) -> Vec<String> {
        let mime = self.canonical(mime);
        let mut v: Vec<String> = Vec::new();
        v.extend(self.icons.get(mime).cloned());
        v.push(mime.replace('/', "-"));
        let media = mime.split('/').next().unwrap_or_default();
        v.push(self.generic_icons.get(mime).cloned().unwrap_or_else(|| format!("{media}-x-generic")));
        v.dedup();
        v
    }
}

/// `inode/…` for what is not a normal file; `None` for one.
fn special_type(meta: &std::fs::Metadata) -> Option<&'static str> {
    let kind = meta.file_type();
    if kind.is_dir() {
        return Some(DIRECTORY);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt as _;
        if kind.is_fifo() {
            return Some("inode/fifo");
        }
        if kind.is_socket() {
            return Some("inode/socket");
        }
        if kind.is_char_device() {
            return Some("inode/chardevice");
        }
        if kind.is_block_device() {
            return Some("inode/blockdevice");
        }
    }
    None
}

/// The first [`SNIFF_BYTES`] of a file.
pub fn read_head(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut head = Vec::new();
    std::fs::File::open(path)?.take(SNIFF_BYTES as u64).read_to_end(&mut head)?;
    Ok(head)
}

/// Qt's rule: a UTF-16 mark, or no control character in the first 128 bytes
/// other than tab, new line and carriage return.
fn looks_like_text(data: &[u8]) -> bool {
    if data.starts_with(&[0xFE, 0xFF]) || data.starts_with(&[0xFF, 0xFE]) {
        return true;
    }
    data.iter().take(128).all(|b| *b >= 32 || matches!(b, 9 | 10 | 13))
}

/// A shell pattern against a name: `*`, `?` and `[a-z]`, `[!a-z]`. A name
/// has no `/`, so nothing is special about it.
fn fnmatch(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    // Where the last star was and how much of the text it has taken so far.
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        let next = match pattern.get(p) {
            Some('*') => {
                star = Some((p, t));
                p += 1;
                continue;
            }
            Some('?') => Some(p + 1),
            Some('[') => match class(pattern, p, text[t]) {
                Some((true, after)) => Some(after),
                Some((false, _)) => None,
                // Never closed: a bracket like any other character.
                None => (text[t] == '[').then_some(p + 1),
            },
            Some(c) => (*c == text[t]).then_some(p + 1),
            None => None,
        };
        match (next, star) {
            (Some(next), _) => {
                p = next;
                t += 1;
            }
            (None, Some((at, taken))) => {
                p = at + 1;
                t = taken + 1;
                star = Some((at, taken + 1));
            }
            (None, None) => return false,
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

/// The `[…]` that opens at `pattern[at]`: whether `c` is in it and where the
/// pattern goes on. `None` if it is never closed.
fn class(pattern: &[char], at: usize, c: char) -> Option<(bool, usize)> {
    let mut i = at + 1;
    let negated = matches!(pattern.get(i), Some('!' | '^'));
    if negated {
        i += 1;
    }
    let mut found = false;
    let mut first = true;
    loop {
        let low = *pattern.get(i)?;
        if low == ']' && !first {
            return Some((found != negated, i + 1));
        }
        first = false;
        match (pattern.get(i + 1), pattern.get(i + 2)) {
            (Some('-'), Some(high)) if *high != ']' => {
                found |= low <= c && c <= *high;
                i += 3;
            }
            _ => {
                found |= low == c;
                i += 1;
            }
        }
    }
}

/// Reads through the bytes of `magic`.
struct Cursor<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn peek(&self) -> Option<u8> {
        self.data.get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        if found {
            self.at += 1;
        }
        found
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let v = self.data.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(v)
    }

    /// Up to `byte`, which is passed over.
    fn until(&mut self, byte: u8) -> Option<&'a [u8]> {
        let len = self.data[self.at..].iter().position(|b| *b == byte)?;
        let v = self.take(len)?;
        self.at += 1;
        Some(v)
    }

    fn number(&mut self) -> Option<usize> {
        let digits = self.data[self.at..].iter().take_while(|b| b.is_ascii_digit()).count();
        std::str::from_utf8(self.take(digits)?).ok()?.parse().ok()
    }
}

/// A `[priority:type]` of `magic` and the rules under it, each with how far
/// it is indented.
struct Section {
    priority: u32,
    mime: String,
    rules: Vec<(usize, Rule)>,
}

/// The sections of a `magic` file: priority, type and rules. What follows a
/// damaged place is left out; what came before is kept.
fn parse_magic(bytes: &[u8]) -> Vec<(u32, String, Vec<Rule>)> {
    let mut sections: Vec<Section> = Vec::new();
    if let Some(body) = bytes.strip_prefix(b"MIME-Magic\0\n") {
        let mut c = Cursor { data: body, at: 0 };
        while c.peek().is_some() {
            if parse_magic_line(&mut c, &mut sections).is_none() {
                break;
            }
        }
    }
    sections
        .into_iter()
        .map(|s| {
            let mut flat = s.rules.into_iter().peekable();
            (s.priority, s.mime, nest(&mut flat, 0))
        })
        .collect()
}

/// Either `[priority:type]` or a rule:
/// `[indent]>start=` + two bytes of length + value `[&mask][~word][+range]`.
/// The value is not text: it may hold a new line, so nothing is split by lines.
fn parse_magic_line(c: &mut Cursor, sections: &mut Vec<Section>) -> Option<()> {
    if c.eat(b'[') {
        let head = String::from_utf8_lossy(c.until(b']')?).into_owned();
        c.until(b'\n')?;
        let (priority, mime) = head.split_once(':')?;
        sections.push(Section {
            priority: priority.trim().parse().ok()?,
            mime: mime.to_string(),
            rules: Vec::new(),
        });
        return Some(());
    }
    let indent = if c.peek()?.is_ascii_digit() { c.number()? } else { 0 };
    if !c.eat(b'>') {
        return None;
    }
    let start = c.number()?;
    if !c.eat(b'=') {
        return None;
    }
    let len = u16::from_be_bytes([c.take(1)?[0], c.take(1)?[0]]) as usize;
    let mut value = c.take(len)?.to_vec();
    let mut mask = if c.eat(b'&') { Some(c.take(len)?.to_vec()) } else { None };
    let word = if c.eat(b'~') { c.number()? } else { 1 };
    let range = if c.eat(b'+') { c.number()? } else { 1 };
    // Whatever a newer format adds after that.
    c.until(b'\n')?;
    // Numbers of more than one byte are written big end first and compared
    // with the file as this machine would read them.
    if word > 1 && len.is_multiple_of(word) && cfg!(target_endian = "little") {
        for bytes in [Some(&mut value), mask.as_mut()].into_iter().flatten() {
            bytes.chunks_mut(word).for_each(<[u8]>::reverse);
        }
    }
    let rule = Rule {
        start,
        range,
        value,
        mask,
        children: Vec::new(),
    };
    sections.last_mut()?.rules.push((indent, rule));
    Some(())
}

/// Turns the list of (indent, rule) into a tree: a rule belongs to the last
/// one before it that is one step less indented.
fn nest(flat: &mut std::iter::Peekable<impl Iterator<Item = (usize, Rule)>>, depth: usize) -> Vec<Rule> {
    let mut out: Vec<Rule> = Vec::new();
    while let Some((indent, _)) = flat.peek() {
        let indent = *indent;
        if indent < depth {
            break;
        }
        if indent == depth {
            if let Some((_, rule)) = flat.next() {
                out.push(rule);
            }
        } else if indent == depth + 1 && depth < MAX_DEPTH && !out.is_empty() {
            let children = nest(flat, depth + 1);
            if let Some(parent) = out.last_mut() {
                parent.children.extend(children);
            }
        } else {
            // Indented under nothing, or too deep: it cannot be asked.
            flat.next();
        }
    }
    out
}

/// Every `<comment>` of a type's XML file: its language (empty if none) and its text.
fn xml_comments(xml: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find("<comment") {
        rest = &rest[at + "<comment".len()..];
        let Some(close) = rest.find('>') else { break };
        let attributes = &rest[..close];
        // `<comments>` or the like is another element.
        if !attributes.is_empty() && !attributes.starts_with(char::is_whitespace) {
            continue;
        }
        let Some(end) = rest.find("</comment>") else { break };
        let lang = attributes
            .split_once("xml:lang=")
            .and_then(|(_, v)| {
                let quote = v.chars().next().filter(|q| matches!(q, '"' | '\''))?;
                v[1..].split_once(quote).map(|(lang, _)| lang.to_string())
            })
            .unwrap_or_default();
        if close < end {
            out.push((lang, xml_text(rest[close + 1..end].trim())));
        }
        rest = &rest[end..];
    }
    out
}

/// `&amp;` back to `&`, and so on.
fn xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest.find(';').filter(|end| *end <= 10).map(|end| &rest[1..end]);
        let decoded = entity.and_then(|e| match e {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => {
                let number = e.strip_prefix('#')?;
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => number.parse().ok()?,
                };
                char::from_u32(code)
            }
        });
        match (decoded, entity) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e.len() + 2..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A made-up database folder under the system's temporary one.
    fn folder(tag: &str) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("luna-mime-{}-{tag}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const GLOBS: &str = "# made up for the tests\n\
        50:image/jpeg:*.jpg\n\
        50:image/jpeg:*.jpeg\n\
        50:application/gzip:*.gz\n\
        50:application/x-compressed-tar:*.tar.gz\n\
        50:application/x-trash:*.old\n\
        50:application/x-trash:*~\n\
        50:text/x-makefile:makefile\n\
        10:text/x-makefile:makefile.*\n\
        10:text/x-readme:readme*\n\
        50:text/x-csrc:*.c:cs\n\
        50:text/x-c++src:*.C:cs\n\
        50:text/x-python:*.py\n\
        50:text/x-python3:*.py3\n\
        50:text/plain:*.txt\n\
        50:application/pdf:*.pdf\n\
        60:application/x-sharedlib:*.so.[0-9]*\n\
        50:video/mpeg:[0-9][0-9][0-9].vdr\n\
        50:application/x-core:core:cs\n\
        50:text/x-matlab:*.m\n\
        50:text/x-objcsrc:*.m\n\
        80:application/x-doom-wad:*.wad\n\
        50:application/x-other-wad:*.wad\n";

    /// One line of `magic`, as update-mime-database writes it.
    fn rule(indent: usize, start: usize, value: &[u8], mask: Option<&[u8]>, word: usize, range: usize) -> Vec<u8> {
        let mut v = Vec::new();
        if indent > 0 {
            v.extend(indent.to_string().bytes());
        }
        v.extend(format!(">{start}=").bytes());
        v.extend((value.len() as u16).to_be_bytes());
        v.extend(value);
        if let Some(mask) = mask {
            v.push(b'&');
            v.extend(mask);
        }
        if word > 1 {
            v.extend(format!("~{word}").bytes());
        }
        if range > 1 {
            v.extend(format!("+{range}").bytes());
        }
        v.push(b'\n');
        v
    }

    fn magic_file() -> Vec<u8> {
        let mut m = b"MIME-Magic\0\n".to_vec();
        m.extend(b"[50:application/pdf]\n");
        m.extend(rule(0, 0, b"%PDF-", None, 1, 1024));
        m.extend(b"[50:image/jpeg]\n");
        m.extend(rule(0, 0, &[0xFF, 0xD8, 0xFF], None, 1, 1));
        m.extend(b"[50:text/x-shellscript]\n");
        // A value with a new line in it: the file cannot be read by lines.
        m.extend(rule(0, 0, b"#!/bin/sh\n", None, 1, 1));
        m.extend(rule(0, 2, b"/bin/bash", None, 1, 16));
        m.extend(b"[50:application/x-executable]\n");
        m.extend(rule(0, 0, b"\x7fELF", None, 1, 1));
        m.extend(rule(1, 5, &[1], None, 1, 1));
        m.extend(rule(2, 16, &[0, 2], None, 2, 1));
        m.extend(rule(1, 5, &[2], None, 1, 1));
        m.extend(rule(2, 16, &[2, 0], None, 1, 1));
        // Above the plain ELF rule only by its priority.
        m.extend(b"[60:application/x-sharedlib]\n");
        m.extend(rule(0, 0, b"\x7fELF", None, 1, 1));
        m.extend(rule(1, 16, &[0, 3], None, 2, 1));
        m.extend(b"[40:text/x-matlab]\n");
        m.extend(rule(0, 0, b"function", None, 1, 1));
        m.extend(b"[40:audio/x-masked]\n");
        m.extend(rule(0, 0, &[0xFF, 0xE0], Some(&[0xFF, 0xE0]), 1, 1));
        m
    }

    fn sample() -> (MimeDb, PathBuf) {
        let dir = folder("db");
        std::fs::write(dir.join("globs2"), GLOBS).unwrap();
        std::fs::write(dir.join("magic"), magic_file()).unwrap();
        std::fs::write(
            dir.join("aliases"),
            "application/x-shellscript text/x-shellscript\napplication/acrobat application/pdf\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("subclasses"),
            "text/x-python3 text/x-python\ntext/x-python application/x-executable\ntext/x-shellscript application/x-executable\n\
             application/x-compressed-tar application/gzip\n",
        )
        .unwrap();
        std::fs::write(dir.join("generic-icons"), "text/x-python:text-x-script\n").unwrap();
        std::fs::write(dir.join("icons"), "application/pdf:x-office-pdf\n").unwrap();
        std::fs::create_dir_all(dir.join("text")).unwrap();
        std::fs::write(
            dir.join("text/x-python.xml"),
            "<?xml version=\"1.0\"?>\n<mime-type type=\"text/x-python\">\n  <comment>Python script</comment>\n  \
             <comment xml:lang=\"es\">programa en Python &amp; m&#225;s</comment>\n  <comment xml:lang=\"pt-BR\">Script Python</comment>\n  \
             <comment xml:lang=\"pt\">script Python</comment>\n</mime-type>\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("text/x-readme.xml"),
            "<mime-type type=\"text/x-readme\"><comment></comment></mime-type>",
        )
        .unwrap();
        (MimeDb::load(std::slice::from_ref(&dir)), dir)
    }

    fn entry(path: &Path) -> Entry {
        Entry::read(path)
    }

    #[test]
    fn mod_16_the_name_decides_and_only_a_dotless_unknown_looks_inside() {
        let (db, dir) = sample();
        let mut cache = NameCache::default();
        let files = dir.join("files");
        std::fs::create_dir_all(files.join("sub.jpg")).unwrap();
        for name in ["foto.JPG", "raro.xyz", "sinpunto", "notas.txt"] {
            std::fs::write(files.join(name), b"%PDF-1.7").unwrap();
        }
        // A folder is a folder whatever its name says.
        let d = db.listed(&mut cache, &entry(&files.join("sub.jpg")));
        assert_eq!((d.mime, d.look_inside), (DIRECTORY, false));
        // Case does not matter, and the content (a PDF) is not looked at.
        let f = db.listed(&mut cache, &entry(&files.join("foto.JPG")));
        assert_eq!((f.mime, f.look_inside), ("image/jpeg", false));
        // An extension nobody knows stays unknown: it is never opened.
        let x = db.listed(&mut cache, &entry(&files.join("raro.xyz")));
        assert_eq!((x.mime, x.look_inside), (UNKNOWN, false));
        // No dot and no pattern: the content is asked for, later.
        let s = db.listed(&mut cache, &entry(&files.join("sinpunto")));
        assert_eq!((s.mime, s.look_inside), (UNKNOWN, true));
        assert_eq!(db.by_content(&files.join("sinpunto")), Some("application/pdf"));
        // Marked `cs`: told apart by case. The rest are not.
        assert_eq!(db.for_name("a.c"), "text/x-csrc");
        assert_eq!(db.for_name("a.C"), "text/x-c++src");
        assert_eq!(db.for_name("core"), "application/x-core");
        assert_eq!(db.for_name("Core"), UNKNOWN);
        assert_eq!(db.for_name("A.PDF"), "application/pdf");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mod_16_weight_then_length_then_name_pick_among_patterns() {
        let (db, dir) = sample();
        // The heavier pattern wins over the longer one.
        assert_eq!(db.for_name("libz.so.1"), "application/x-sharedlib");
        assert_eq!(db.for_name("doom.wad"), "application/x-doom-wad");
        // Same weight: the longer one.
        assert_eq!(db.for_name("Makefile.old"), "application/x-trash");
        assert_eq!(db.for_name("001.vdr"), "video/mpeg");
        assert_eq!(db.for_name("abc.vdr"), UNKNOWN);
        // Two types for one pattern: always the same one, the first by name.
        assert_eq!(db.for_name("a.m"), "text/x-matlab");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mod_16_every_folder_is_read_and_the_first_can_silence_the_rest() {
        let (user, system) = (folder("user"), folder("system"));
        std::fs::write(
            user.join("globs2"),
            "50:text/x-mine:*.mio\n0:application/pdf:__NOGLOBS__\n50:image/x-own:*.jpg\n",
        )
        .unwrap();
        std::fs::write(system.join("globs2"), GLOBS).unwrap();
        let mut none = b"MIME-Magic\0\n[0:image/jpeg]\n".to_vec();
        none.extend(rule(0, 0, b"__NOMAGIC__", None, 1, 1));
        std::fs::write(user.join("magic"), none).unwrap();
        std::fs::write(system.join("magic"), magic_file()).unwrap();
        // A folder that is not there is no problem.
        let db = MimeDb::load(&[user.clone(), user.join("no-existe"), system.clone()]);
        assert_eq!(db.for_name("a.mio"), "text/x-mine");
        assert_eq!(db.for_name("a.gz"), "application/gzip");
        assert_eq!(db.for_name("a.pdf"), UNKNOWN);
        assert_eq!(db.for_data(b"%PDF-1.4"), "application/pdf");
        assert_eq!(db.for_data(&[0xFF, 0xD8, 0xFF, 0xE0, 0]), UNKNOWN);
        // Both folders give `*.jpg` a type of the same weight and length.
        assert_eq!(db.for_name("a.jpg"), "image/jpeg");
        assert_eq!(db.for_name_and_data("a.jpg", b"texto"), "image/jpeg");
        // The old file, with no weights, is read where there is no `globs2`.
        let old = folder("old");
        std::fs::write(old.join("globs"), "# viejo\ntext/x-old:*.viejo\n").unwrap();
        let db = MimeDb::load(std::slice::from_ref(&old));
        assert_eq!(db.for_name("a.VIEJO"), "text/x-old");
        assert!(!db.is_empty());
        assert!(MimeDb::load(&[old.join("nada")]).is_empty());
        assert_eq!(MimeDb::load(&[]).for_name("a.jpg"), UNKNOWN);
        for d in [user, system, old] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    /// MOD-08, MOD-17: the second step of a listing, as the window runs it.
    #[test]
    fn mod_08_the_second_step_types_the_files_with_no_extension() {
        let (db, dir) = sample();
        let db: &'static MimeDb = Box::leak(Box::new(db));
        let files = dir.join("second");
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join("guion"), b"#!/bin/sh\necho hola\n").unwrap();
        std::fs::write(files.join("ruido"), [0u8, 1, 2, 3, 200, 201]).unwrap();
        std::fs::write(files.join("guion.raro"), b"#!/bin/sh\n").unwrap();
        let entries: Vec<Entry> = ["guion", "ruido", "guion.raro"].iter().map(|n| Entry::read(&files.join(n))).collect();
        let long = std::time::Duration::from_secs(3);
        assert!(crate::kind::look_inside_with(db, &entries, long));
        assert_eq!(crate::kind::told_by_content(&files.join("guion")), Some("text/x-shellscript"));
        // Nothing recognised, or a name with a dot: as the name left it.
        assert_eq!(crate::kind::told_by_content(&files.join("ruido")), None);
        assert_eq!(crate::kind::told_by_content(&files.join("guion.raro")), None);
        // Again with nothing new: nothing changed.
        assert!(!crate::kind::look_inside_with(db, &entries, long));
        // The file is something else now.
        std::fs::write(files.join("guion"), b"%PDF-1.7\n").unwrap();
        assert!(crate::kind::look_inside_with(db, &entries, long));
        assert_eq!(crate::kind::told_by_content(&files.join("guion")), Some("application/pdf"));
        // MOD-09: with no time left, only the first is looked at.
        std::fs::write(files.join("otro"), b"%PDF-1.7\n").unwrap();
        std::fs::write(files.join("guion"), b"#!/bin/sh\n").unwrap();
        let two: Vec<Entry> = ["guion", "otro"].iter().map(|n| Entry::read(&files.join(n))).collect();
        assert!(crate::kind::look_inside_with(db, &two, std::time::Duration::ZERO));
        assert_eq!(crate::kind::told_by_content(&files.join("otro")), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mod_17_content_is_for_normal_files_and_unknown_is_not_an_answer() {
        let (db, dir) = sample();
        let files = dir.join("files");
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join("guion"), b"#!/bin/sh\necho hola\n").unwrap();
        std::fs::write(files.join("ruido"), [0u8, 1, 2, 3, 200, 201]).unwrap();
        std::fs::write(files.join("vacio"), b"").unwrap();
        assert_eq!(db.by_content(&files.join("guion")), Some("text/x-shellscript"));
        // Nothing recognised: the type the item had stays.
        assert_eq!(db.by_content(&files.join("ruido")), None);
        assert_eq!(db.by_content(&files.join("no-existe")), None);
        assert_eq!(db.by_content(&files.join("vacio")), Some(EMPTY));
        assert_eq!(db.by_content(&files), Some(DIRECTORY));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn mod_17_pipes_and_sockets_are_named_without_opening_them_and_a_link_goes_by_its_name() {
        let (db, dir) = sample();
        let files = dir.join("files");
        std::fs::create_dir_all(&files).unwrap();
        // A socket is the special file std can make with no `unsafe`; had it
        // been opened as a file, this would fail instead of answering.
        let _socket = std::os::unix::net::UnixListener::bind(files.join("enchufe")).unwrap();
        let mut cache = NameCache::default();
        let s = db.listed(&mut cache, &entry(&files.join("enchufe")));
        assert_eq!((s.mime, s.look_inside), (UNKNOWN, true));
        assert_eq!(db.by_content(&files.join("enchufe")), Some("inode/socket"));
        assert_eq!(db.for_file(&files.join("enchufe")), "inode/socket");
        // With a dot the name is asked and nothing else.
        let _other = std::os::unix::net::UnixListener::bind(files.join("enchufe.txt")).unwrap();
        let t = db.listed(&mut cache, &entry(&files.join("enchufe.txt")));
        assert_eq!((t.mime, t.look_inside), ("text/plain", false));
        // A link called `.jpg` to a PDF is listed as a JPEG.
        std::fs::write(files.join("doc.pdf"), b"%PDF-1.7").unwrap();
        std::os::unix::fs::symlink(files.join("doc.pdf"), files.join("enlace.jpg")).unwrap();
        std::os::unix::fs::symlink(files.join("doc.pdf"), files.join("enlace")).unwrap();
        let l = db.listed(&mut cache, &entry(&files.join("enlace.jpg")));
        assert_eq!((l.mime, l.look_inside), ("image/jpeg", false));
        // Without a dot, the content is that of what it points to.
        assert!(db.listed(&mut cache, &entry(&files.join("enlace"))).look_inside);
        assert_eq!(db.by_content(&files.join("enlace")), Some("application/pdf"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mod_17_magic_ranges_masks_nested_rules_and_priorities() {
        let (db, dir) = sample();
        // A range: the mark may come after some rubbish, up to a point.
        assert_eq!(db.for_data(b"basura\n%PDF-1.7"), "application/pdf");
        let mut late = vec![b' '; 1024];
        late.extend(b"%PDF-1.7");
        assert_eq!(db.for_data(&late), PLAIN_TEXT);
        assert_eq!(db.for_data(b"#!/bin/bash\n"), "text/x-shellscript");
        // A mask: only the bits it names count.
        assert_eq!(db.for_data(&[0xFF, 0xFB, 0x90, 0x00]), "audio/x-masked");
        assert_eq!(db.for_data(&[0xFF, 0x1B, 0x90, 0x00]), UNKNOWN);
        // Nested: ELF, then the byte order, then the kind in that order.
        let elf = |order: u8, kind: [u8; 2]| {
            let mut v = b"\x7fELF\x02".to_vec();
            v.push(order);
            v.resize(16, 0);
            v.extend(kind);
            v.extend([0u8; 8]);
            v
        };
        assert_eq!(db.for_data(&elf(2, [2, 0])), "application/x-executable");
        // The parent matches and no child does: no match.
        assert_eq!(db.for_data(&elf(2, [9, 9])), UNKNOWN);
        assert_eq!(db.for_data(&elf(7, [2, 0])), UNKNOWN);
        // A number of two bytes is read as this machine reads it.
        let native = |n: u16| n.to_ne_bytes();
        assert_eq!(db.for_data(&elf(1, native(2))), "application/x-executable");
        // The higher priority is asked first.
        assert_eq!(db.for_data(&elf(1, native(3))), "application/x-sharedlib");
        // Too short for the value: no match and no panic.
        assert_eq!(db.for_data(b"\x7f\x00"), UNKNOWN);
        assert_eq!(db.for_data(b"hola\tmundo\r\n"), PLAIN_TEXT);
        assert_eq!(db.for_data(&[0xFE, 0xFF, 0x00, 0x41]), PLAIN_TEXT);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mod_17_a_damaged_magic_file_keeps_what_was_read_before() {
        let dir = folder("broken");
        let mut m = b"MIME-Magic\0\n[50:text/x-a]\n".to_vec();
        m.extend(rule(0, 0, b"AAA", None, 1, 1));
        // Under nothing: left out.
        m.extend(b"[50:text/x-b]\n");
        m.extend(rule(3, 0, b"BBB", None, 1, 1));
        // A length that runs past the end of the file.
        m.extend(b"[50:text/x-c]\n>0=\xff\xffCCC");
        std::fs::write(dir.join("magic"), m).unwrap();
        let db = MimeDb::load(std::slice::from_ref(&dir));
        assert_eq!(db.for_data(b"AAA\x01"), "text/x-a");
        assert_eq!(db.for_data(b"BBB\x01"), UNKNOWN);
        assert_eq!(db.for_data(b"CCC\x01"), UNKNOWN);
        std::fs::write(dir.join("magic"), b"no es magia").unwrap();
        assert_eq!(MimeDb::load(std::slice::from_ref(&dir)).for_data(b"AAA\x01"), UNKNOWN);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mod_18_the_examples() {
        let (db, dir) = sample();
        let mut cache = NameCache::default();
        for (name, mime) in [
            ("README", "text/x-readme"),
            ("Makefile", "text/x-makefile"),
            ("X.JPG", "image/jpeg"),
            ("a.tar.gz", "application/x-compressed-tar"),
            ("x.old", "application/x-trash"),
            ("x~", "application/x-trash"),
            (".old", UNKNOWN),
            (".bashrc", UNKNOWN),
        ] {
            assert_eq!(db.for_name(name), mime, "{name}");
            // Twice, so the second answer is the remembered one.
            assert_eq!(db.for_name_cached(&mut cache, name), mime, "{name}");
            assert_eq!(db.for_name_cached(&mut cache, name), mime, "{name}");
        }
        // An empty file with no extension.
        let empty = dir.join("vacio");
        std::fs::write(&empty, b"").unwrap();
        assert!(db.listed(&mut cache, &entry(&empty)).look_inside);
        assert_eq!(db.by_content(&empty), Some(EMPTY));
        assert_eq!(db.for_file(&empty), EMPTY);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mod_19_names_are_remembered_by_what_follows_their_first_dot() {
        let (db, dir) = sample();
        let mut cache = NameCache::default();
        assert_eq!(db.for_name_cached(&mut cache, "a.tar.gz"), "application/x-compressed-tar");
        assert_eq!((cache.len(), cache.hits), (1, 0));
        assert_eq!(db.for_name_cached(&mut cache, "otro.tar.gz"), "application/x-compressed-tar");
        assert_eq!((cache.len(), cache.hits), (1, 1));
        // A pattern that looks at the whole name: asked every time, never kept.
        assert_eq!(db.for_name_cached(&mut cache, "makefile.gz"), "application/gzip");
        assert_eq!(db.for_name_cached(&mut cache, "libz.so.1"), "application/x-sharedlib");
        assert_eq!(db.for_name_cached(&mut cache, "README.gz"), "application/gzip");
        assert_eq!(db.for_name_cached(&mut cache, "001.vdr"), "video/mpeg");
        assert_eq!(db.for_name_cached(&mut cache, "x.vdr"), UNKNOWN);
        assert_eq!((cache.len(), cache.hits), (2, 1));
        // And it does not answer for the names it would be wrong for.
        assert_eq!(db.for_name_cached(&mut cache, "002.vdr"), "video/mpeg");
        assert_eq!(db.for_name_cached(&mut cache, "y.vdr"), UNKNOWN);
        assert_eq!((cache.len(), cache.hits), (2, 2));
        // No dot: nothing to remember.
        assert_eq!(db.for_name_cached(&mut cache, "sinpunto"), UNKNOWN);
        assert_eq!(cache.len(), 2);
        // A hidden name shares with nobody: `x.old` must not answer for `.old`.
        assert_eq!(db.for_name_cached(&mut cache, "x.old"), "application/x-trash");
        assert_eq!(db.for_name_cached(&mut cache, ".old"), UNKNOWN);
        assert_eq!(db.for_name_cached(&mut cache, ".old"), UNKNOWN);
        assert_eq!((cache.len(), cache.hits), (4, 3));
        // Case is part of the key: `cs` patterns tell `.c` from `.C`.
        assert_eq!(db.for_name_cached(&mut cache, "a.c"), "text/x-csrc");
        assert_eq!(db.for_name_cached(&mut cache, "a.C"), "text/x-c++src");
        // Past 4096 it is emptied, not grown.
        for i in 0..(NAME_CACHE_MAX + 10) {
            db.for_name_cached(&mut cache, &format!("a.e{i}"));
        }
        assert!(cache.len() <= NAME_CACHE_MAX + 1);
        assert_eq!(db.for_name_cached(&mut cache, "z.tar.gz"), "application/x-compressed-tar");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mod_20_the_description_is_the_translated_comment_or_the_type() {
        let (db, dir) = sample();
        assert_eq!(db.description(DIRECTORY, Lang::Es), "Carpeta");
        assert_eq!(db.description(DIRECTORY, Lang::En), "Folder");
        assert_eq!(db.description("text/x-python", Lang::Es), "programa en Python & más");
        // `en_US` has no comment of its own: the one with no language.
        assert_eq!(db.description("text/x-python", Lang::En), "Python script");
        assert_eq!(db.comment("text/x-python", "pt_BR").as_deref(), Some("Script Python"));
        assert_eq!(db.comment("text/x-python", "pt_PT").as_deref(), Some("script Python"));
        // An empty comment, a type with no file and a name that is no type.
        assert_eq!(db.description("text/x-readme", Lang::Es), "text/x-readme");
        assert_eq!(db.description("image/jpeg", Lang::Es), "image/jpeg");
        assert_eq!(db.description("../../etc/passwd", Lang::Es), "../../etc/passwd");
        assert_eq!(db.comment("text/../x-python", "es"), None);
        // Remembered: the file is gone and the answer is the same.
        std::fs::remove_file(dir.join("text/x-python.xml")).unwrap();
        assert_eq!(db.description("text/x-python", Lang::Es), "programa en Python & más");
        assert_eq!(db.comment("text/x-python", "es"), None);
        assert_eq!(
            xml_text("a &lt;b&gt; &#x41; &quot;c&quot; &desconocida; & d"),
            "a <b> A \"c\" &desconocida; & d"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn app_04_a_type_its_other_names_and_what_it_is_a_kind_of() {
        let (db, dir) = sample();
        assert_eq!(
            db.chain("text/x-python3"),
            ["text/x-python3", "text/x-python", "text/plain", "application/x-executable", UNKNOWN]
        );
        // Asked by another name: the real one and every other name come along.
        assert_eq!(
            db.chain("application/x-shellscript"),
            [
                "application/x-shellscript",
                "text/x-shellscript",
                "application/x-executable",
                "text/plain",
                UNKNOWN
            ]
        );
        assert_eq!(db.chain("application/pdf"), ["application/pdf", "application/acrobat", UNKNOWN]);
        assert_eq!(db.chain(DIRECTORY), [DIRECTORY]);
        assert!(db.is_a("text/x-python3", "text/plain"));
        assert!(db.is_a("text/x-python3", "application/x-executable"));
        assert!(db.is_a("application/x-shellscript", "text/x-shellscript"));
        assert!(db.is_a("application/acrobat", UNKNOWN));
        assert!(db.is_a("image/jpeg", "image/jpeg"));
        assert!(!db.is_a("text/plain", "text/x-python"));
        assert!(!db.is_a(DIRECTORY, UNKNOWN));
        assert_eq!(db.canonical("application/acrobat"), "application/pdf");
        // A database that goes round in circles does not hang.
        std::fs::write(dir.join("subclasses"), "a/b c/d\nc/d a/b\n").unwrap();
        let round = MimeDb::load(std::slice::from_ref(&dir));
        assert_eq!(round.ancestors("a/b"), ["c/d", "a/b"]);
        assert!(!round.is_a("a/b", "x/y"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn app_10_name_and_content_together() {
        let (db, dir) = sample();
        // One type by name: believed, whatever is inside.
        assert_eq!(db.for_name_and_data("a.pdf", b"hola"), "application/pdf");
        // Two types by name: the content picks one of them.
        assert_eq!(db.for_name_and_data("a.m", b"function f()"), "text/x-matlab");
        assert_eq!(db.for_name_and_data("a.m", b"#import <x.h>"), "text/x-matlab");
        // No type by name: the content.
        assert_eq!(db.for_name_and_data("a.xyz", b"%PDF-1.7"), "application/pdf");
        assert_eq!(db.for_name_and_data("sinpunto", b""), EMPTY);
        assert_eq!(db.for_name_and_data("a.xyz", &[0, 1, 2]), UNKNOWN);
        let file = dir.join("informe");
        std::fs::write(&file, b"%PDF-1.7").unwrap();
        assert_eq!(db.for_file(&file), "application/pdf");
        assert_eq!(db.for_file(&dir), DIRECTORY);
        assert_eq!(db.for_file(&dir.join("no-existe.jpg")), "image/jpeg");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn icon_names_come_from_the_database() {
        let (db, dir) = sample();
        assert_eq!(db.icon_names("text/x-python"), ["text-x-python", "text-x-script"]);
        assert_eq!(
            db.icon_names("application/acrobat"),
            ["x-office-pdf", "application-pdf", "application-x-generic"]
        );
        assert_eq!(db.icon_names("image/jpeg"), ["image-jpeg", "image-x-generic"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shell_patterns() {
        let m = |p: &str, t: &str| fnmatch(&p.chars().collect::<Vec<_>>(), &t.chars().collect::<Vec<_>>());
        assert!(m("readme*", "readme"));
        assert!(m("*.so.[0-9]*", "libz.so.1.2"));
        assert!(!m("*.so.[0-9]*", "libz.so.x"));
        assert!(m("a?c", "abc") && !m("a?c", "ac"));
        assert!(m("[!a-c]x", "dx") && !m("[!a-c]x", "bx"));
        assert!(m("[]a]", "]") && m("[a", "[a") && !m("[a", "a"));
        assert!(m("*a*b", "xxaxxaxb") && !m("*a*b", "xxaxxaxbc"));
        assert!(m("", "") && !m("", "a") && m("***", ""));
    }

    /// Against a real database, only when asked for: `LUNA_MIME_DIRS` is the
    /// list of `…/mime` folders, separated like `PATH`
    /// (`cargo test -p luna-core -- --ignored the_system`).
    #[test]
    #[ignore]
    fn the_system_database_is_understood() {
        let dirs: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("LUNA_MIME_DIRS").expect("LUNA_MIME_DIRS")).collect();
        let db = MimeDb::load(&dirs);
        assert!(!db.is_empty());
        let mut cache = NameCache::default();
        for (name, mime) in [
            ("README", "text/x-readme"),
            ("Makefile", "text/x-makefile"),
            ("X.JPG", "image/jpeg"),
            ("a.tar.gz", "application/x-compressed-tar"),
            ("x.old", "application/x-trash"),
            ("x~", "application/x-trash"),
            (".old", UNKNOWN),
            (".bashrc", UNKNOWN),
        ] {
            assert_eq!(db.for_name(name), mime, "{name}");
            assert_eq!(db.for_name_cached(&mut cache, name), mime, "{name}");
        }
        assert_eq!(db.for_data(b"%PDF-1.7\n"), "application/pdf");
        assert_eq!(db.for_data(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D]), "image/png");
        assert!(db.is_a(db.for_data(b"#!/bin/sh\necho\n"), "application/x-executable"));
        assert!(db.is_a("text/x-python", "text/plain"));
        assert_eq!(db.description("application/pdf", Lang::Es), "documento PDF");
        let own = std::env::current_exe().unwrap();
        assert!(db.is_a(db.for_file(&own), "application/x-executable"), "{}", db.for_file(&own));
        let started = std::time::Instant::now();
        for i in 0..100_000 {
            db.for_name_cached(&mut cache, if i % 2 == 0 { "foto.jpeg" } else { "notas.txt" });
        }
        eprintln!("{} sections of magic; {:?} per cached name", db.magic.len(), started.elapsed() / 100_000);
    }
}
