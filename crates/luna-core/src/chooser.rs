//! The system's file chooser (CHO), the part that is only logic: what an
//! application asks for (CHO-06), what the dialog lets through and gives
//! back (CHO-08, 10 to 15) and the lines of the desktop's preferences that
//! make Luna the chooser (CHO-17 to 21). The D-Bus service and the dialog
//! itself are not here: nothing in this file reads the disk or the bus,
//! what it needs to know about files comes in through its arguments.

use std::path::{Path, PathBuf};

/// The portal's name for Luna: its `.portal` file and its word in the
/// portals' preferences. `luna-rs`, not Luna 1.5.1's `luna`, while both
/// can be installed side by side (see DECISIONS.md).
pub const PORTAL: &str = "luna-rs";
/// CHO-01: the names on the bus (Luna 1.5.1's ends in `.luna`).
pub const SERVICE: &str = "org.freedesktop.impl.portal.desktop.luna_rs";
pub const OBJECT: &str = "/org/freedesktop/portal/desktop";
pub const INTERFACE: &str = "org.freedesktop.impl.portal.FileChooser";
/// CHO-02: it ends after this long with no dialog open.
pub const IDLE: std::time::Duration = std::time::Duration::from_secs(2 * 60);
/// CHO-20: where the portal looks for `.portal` files.
pub const SYSTEM_PORTALS: &str = "/usr/share/xdg-desktop-portal/portals";
pub const SYSTEM_PREFERENCES: &str = "/usr/share/xdg-desktop-portal";

/// CHO-03: the three methods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Open,
    Save,
    SaveFiles,
}

/// CHO-06: one rule of a filter: 0 is a wildcard, 1 a MIME type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    Glob(String),
    Mime(String),
}

impl Rule {
    /// As the portal gives it, `(us)`; other numbers are not rules.
    pub fn from_wire(kind: u32, pattern: &str) -> Option<Rule> {
        match kind {
            0 => Some(Rule::Glob(pattern.to_string())),
            1 => Some(Rule::Mime(pattern.to_string())),
            _ => None,
        }
    }

    pub fn to_wire(&self) -> (u32, String) {
        match self {
            Rule::Glob(p) => (0, p.clone()),
            Rule::Mime(p) => (1, p.clone()),
        }
    }
}

/// CHO-06: a filter, `(sa(us))`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub name: String,
    pub rules: Vec<Rule>,
}

impl Filter {
    /// CHO-10: a file passes if it fits **any** rule: a wildcard against
    /// the whole name, whatever the case, or a MIME type (`text/*`).
    pub fn passes(&self, name: &str, mime: &str) -> bool {
        self.rules.iter().any(|r| match r {
            Rule::Glob(p) => glob(p, name),
            Rule::Mime(p) => crate::actions::mime_matches(p, mime),
        })
    }
}

/// CHO-10: `*` any run, `?` one character, `[…]` one of a set (`!` or `^`
/// first for none of it); letters whatever their case.
pub fn glob(pattern: &str, name: &str) -> bool {
    fn set(p: &[char], c: char) -> Option<(bool, usize)> {
        let mut i = 1;
        let negate = matches!(p.get(1), Some('!') | Some('^'));
        if negate {
            i += 1;
        }
        let mut hit = false;
        let mut first = true;
        while i < p.len() && (first || p[i] != ']') {
            first = false;
            if i + 2 < p.len() && p[i + 1] == '-' && p[i + 2] != ']' {
                let (lo, hi) = (p[i].to_lowercase().next()?, p[i + 2].to_lowercase().next()?);
                hit |= (lo..=hi).contains(&c);
                i += 3;
            } else {
                hit |= p[i].to_lowercase().eq(std::iter::once(c));
                i += 1;
            }
        }
        (i < p.len()).then_some((hit != negate, i + 1))
    }
    fn go(p: &[char], n: &[char]) -> bool {
        match p.first() {
            None => n.is_empty(),
            Some('*') => (0..=n.len()).any(|i| go(&p[1..], &n[i..])),
            Some('?') => !n.is_empty() && go(&p[1..], &n[1..]),
            Some('[') => match (set(p, *n.first().unwrap_or(&'\0')), n.is_empty()) {
                (Some((hit, used)), false) => hit && go(&p[used..], &n[1..]),
                (Some(_), true) => false,
                (None, _) => n.first() == Some(&'[') && go(&p[1..], &n[1..]),
            },
            Some(c) => n.first().is_some_and(|d| c.to_lowercase().eq(std::iter::once(*d))) && go(&p[1..], &n[1..]),
        }
    }
    let lower: Vec<char> = name.chars().flat_map(char::to_lowercase).collect();
    go(&pattern.chars().collect::<Vec<_>>(), &lower)
}

/// CHO-06: a path the portal gives as bytes, with its closing zero.
pub fn bytes_path(bytes: &[u8]) -> Option<PathBuf> {
    let end = bytes.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    let bytes = &bytes[..end];
    if bytes.is_empty() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
    }
    #[cfg(not(unix))]
    {
        Some(PathBuf::from(String::from_utf8_lossy(bytes).into_owned()))
    }
}

/// CHO-06: what Luna takes from the options of a request. What a method
/// does not read stays empty (`multiple` and `directory` only for
/// OpenFile, no filters in SaveFiles, `current_name` only in SaveFile).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub multiple: bool,
    pub directory: bool,
    pub filters: Vec<Filter>,
    pub current_filter: Option<String>,
    pub current_name: String,
    pub current_folder: Option<PathBuf>,
    pub current_file: Option<PathBuf>,
    pub accept_label: String,
    /// SaveFiles: only the name of each.
    pub files: Vec<std::ffi::OsString>,
}

/// The options as they come, before each method keeps what it reads.
#[derive(Clone, Debug, Default)]
pub struct Given {
    pub multiple: Option<bool>,
    pub directory: Option<bool>,
    pub filters: Vec<Filter>,
    pub current_filter: Option<Filter>,
    pub current_name: Option<String>,
    pub current_folder: Option<Vec<u8>>,
    pub current_file: Option<Vec<u8>>,
    pub accept_label: Option<String>,
    pub files: Vec<Vec<u8>>,
}

impl Options {
    pub fn read(kind: Kind, given: Given) -> Options {
        let open = kind == Kind::Open;
        Options {
            multiple: open && given.multiple.unwrap_or(false),
            directory: open && given.directory.unwrap_or(false),
            filters: if kind == Kind::SaveFiles { Vec::new() } else { given.filters },
            current_filter: given.current_filter.map(|f| f.name),
            current_name: if kind == Kind::Save {
                given.current_name.unwrap_or_default()
            } else {
                String::new()
            },
            current_folder: given.current_folder.as_deref().and_then(bytes_path),
            current_file: given.current_file.as_deref().and_then(bytes_path),
            accept_label: given.accept_label.unwrap_or_default().replace('_', ""),
            files: given
                .files
                .iter()
                .filter_map(|b| bytes_path(b))
                .filter_map(|p| p.file_name().map(|n| n.to_os_string()))
                .collect(),
        }
    }

    /// CHO-10: the filter shown first: the one named as `current_filter`,
    /// or the first. None without filters.
    pub fn first_filter(&self) -> Option<usize> {
        if self.filters.is_empty() {
            return None;
        }
        let named = self.current_filter.as_ref().and_then(|c| self.filters.iter().position(|f| &f.name == c));
        Some(named.unwrap_or(0))
    }

    /// CHO-10: is this item shown, with the filter `filter` chosen?
    /// Folders always; with `directory`, no files.
    pub fn shows(&self, filter: Option<usize>, name: &str, mime: &str, is_dir: bool) -> bool {
        if is_dir {
            return true;
        }
        if self.directory {
            return false;
        }
        match filter.and_then(|i| self.filters.get(i)) {
            Some(f) => f.passes(name, mime),
            None => true,
        }
    }
}

/// CHO-07: the title of the window and of the button.
pub fn title(kind: Kind, asked: &str) -> &str {
    if !asked.is_empty() {
        asked
    } else if kind == Kind::Open {
        "Abrir"
    } else {
        "Guardar"
    }
}

pub fn accept_label(kind: Kind, options: &Options) -> &str {
    if !options.accept_label.is_empty() {
        &options.accept_label
    } else if kind != Kind::Open {
        "Guardar"
    } else if options.directory {
        "Elegir"
    } else {
        "Abrir"
    }
}

/// CHO-08: where the dialog starts, what is selected there and the name
/// in the field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub folder: PathBuf,
    pub select: Option<PathBuf>,
    pub name: String,
}

/// `is_dir` says if a folder exists (the caller looks).
pub fn start(options: &Options, home: &Path, is_dir: &dyn Fn(&Path) -> bool) -> Start {
    let mut name = options.current_name.clone();
    let mut folder = options.current_folder.clone();
    let mut select = None;
    if let Some(file) = &options.current_file {
        folder = file.parent().map(Path::to_path_buf);
        select = Some(file.clone());
        if name.is_empty() {
            name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        }
    }
    let folder = folder.filter(|f| is_dir(f)).unwrap_or_else(|| home.to_path_buf());
    Start { folder, select, name }
}

/// CHO-08: what is selected in the name at first, in characters: what is
/// before the last dot, or all if there is none or it is the first.
pub fn name_selection(name: &str) -> std::ops::Range<usize> {
    let chars: Vec<char> = name.chars().collect();
    match chars.iter().rposition(|&c| c == '.') {
        Some(dot) if dot > 0 => 0..dot,
        _ => 0..chars.len(),
    }
}

/// What the dialog knows when deciding: the folder shown (`here_real`:
/// it is a real folder), the selection with whether each is a folder,
/// and the name typed (SaveFile).
pub struct Now<'a> {
    pub here: &'a Path,
    pub here_real: bool,
    pub selected: &'a [(PathBuf, bool)],
    pub name: &'a str,
}

/// CHO-11: is the accept button active?
pub fn can_accept(kind: Kind, options: &Options, now: &Now) -> bool {
    match kind {
        Kind::Save => now.here_real && !now.name.trim().is_empty(),
        Kind::SaveFiles => now.here_real || !now.selected.is_empty(),
        Kind::Open if options.directory => now.here_real || !now.selected.is_empty(),
        Kind::Open => !now.selected.is_empty(),
    }
}

/// CHO-12: a file picked while saving lends its name.
pub fn name_from_selection(kind: Kind, selected: &[(PathBuf, bool)]) -> Option<String> {
    match selected {
        [(path, false)] if kind == Kind::Save => path.file_name().map(|n| n.to_string_lossy().into_owned()),
        _ => None,
    }
}

/// CHO-13 to 15: what accepting does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Nothing happens.
    Stay,
    /// Into this folder, and (SaveFile) the name field is emptied.
    Enter(PathBuf, bool),
    /// Ask «Reemplazar» with this text; yes gives these paths.
    Ask(String, Vec<PathBuf>),
    /// Done: these paths, as URIs, are the answer.
    Give(Vec<PathBuf>),
}

/// `exists` and `is_dir` look at the disk for the caller.
pub fn accept(kind: Kind, options: &Options, now: &Now, exists: &dyn Fn(&Path) -> bool, is_dir: &dyn Fn(&Path) -> bool, lang: crate::i18n::Lang) -> Decision {
    let tr = |s: &'static str| crate::i18n::tr(lang, s);
    match kind {
        Kind::Open => {
            if let [(only, true)] = now.selected {
                if !options.directory {
                    return Decision::Enter(only.clone(), false);
                }
            }
            let mut paths: Vec<PathBuf> = now.selected.iter().filter(|(_, d)| *d == options.directory).map(|(p, _)| p.clone()).collect();
            if options.directory && paths.is_empty() && now.here_real {
                paths.push(now.here.to_path_buf());
            }
            if !options.multiple {
                paths.truncate(1);
            }
            if paths.is_empty() {
                Decision::Stay
            } else {
                Decision::Give(paths)
            }
        }
        Kind::Save => {
            let name = now.name.trim();
            if name.is_empty() {
                return Decision::Stay;
            }
            let target = now.here.join(name); // an absolute name stays itself
            if is_dir(&target) {
                return Decision::Enter(target, true);
            }
            if exists(&target) {
                let shown = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                return Decision::Ask(tr("Ya existe «%1». ¿Reemplazarlo?").replace("%1", &shown), vec![target]);
            }
            Decision::Give(vec![target])
        }
        Kind::SaveFiles => {
            let dir = match now.selected {
                [(only, true)] => only.clone(),
                _ => now.here.to_path_buf(),
            };
            if !is_dir(&dir) {
                return Decision::Stay;
            }
            let paths: Vec<PathBuf> = options.files.iter().map(|n| dir.join(n)).collect();
            let taken: Vec<String> = options
                .files
                .iter()
                .filter(|n| exists(&dir.join(n)))
                .map(|n| n.to_string_lossy().into_owned())
                .collect();
            if taken.is_empty() {
                Decision::Give(paths)
            } else {
                Decision::Ask(tr("Ya existen en esa carpeta: %1. ¿Reemplazarlos?").replace("%1", &taken.join(", ")), paths)
            }
        }
    }
}

/// CHO-04: the answer's `uris`, `file://` with everything escaped.
pub fn uris(paths: &[PathBuf]) -> Vec<String> {
    paths.iter().map(|p| crate::admin::url(p)).collect()
}

// ---- from the service to the dialog and back ----

/// One request, as the service hands it to the window that shows it
/// (`luna-rs --chooser-dialog`, which reads it on its standard input).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub kind: Kind,
    pub title: String,
    pub options: Options,
}

/// What the window answers when accepted: the URIs (CHO-04) and the
/// filter chosen, by its place in `Options::filters`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub uris: Vec<String>,
    pub filter: Option<usize>,
}

/// Text on one line: `\` and the line's end escaped.
fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r")
}

fn unesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// A path as the hexadecimal of its bytes: any byte gets through.
fn hex_path(p: &Path) -> String {
    p.as_os_str().as_encoded_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

impl Request {
    /// One `key value` per line.
    pub fn encode(&self) -> String {
        let o = &self.options;
        let kind = match self.kind {
            Kind::Open => "open",
            Kind::Save => "save",
            Kind::SaveFiles => "savefiles",
        };
        let mut out = format!("kind {kind}\ntitle {}\n", esc(&self.title));
        out += &format!("multiple {}\ndirectory {}\n", u8::from(o.multiple), u8::from(o.directory));
        for f in &o.filters {
            out += &format!("filter {}\n", esc(&f.name));
            for r in &f.rules {
                let (kind, pattern) = r.to_wire();
                out += &format!("rule {kind} {}\n", esc(&pattern));
            }
        }
        if let Some(c) = &o.current_filter {
            out += &format!("current_filter {}\n", esc(c));
        }
        out += &format!("current_name {}\n", esc(&o.current_name));
        if let Some(p) = &o.current_folder {
            out += &format!("current_folder {}\n", hex_path(p));
        }
        if let Some(p) = &o.current_file {
            out += &format!("current_file {}\n", hex_path(p));
        }
        out += &format!("accept_label {}\n", esc(&o.accept_label));
        for n in &o.files {
            out += &format!("file {}\n", hex_path(Path::new(n)));
        }
        out
    }

    /// None if the kind is missing or a line is not understood.
    pub fn decode(text: &str) -> Option<Request> {
        let mut kind = None;
        let mut title = String::new();
        let mut o = Options::default();
        let path = |v: &str| unhex(v).and_then(|b| bytes_path(&b));
        for line in text.lines().filter(|l| !l.is_empty()) {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "kind" => {
                    kind = Some(match value {
                        "open" => Kind::Open,
                        "save" => Kind::Save,
                        "savefiles" => Kind::SaveFiles,
                        _ => return None,
                    })
                }
                "title" => title = unesc(value),
                "multiple" => o.multiple = value == "1",
                "directory" => o.directory = value == "1",
                "filter" => o.filters.push(Filter {
                    name: unesc(value),
                    rules: Vec::new(),
                }),
                "rule" => {
                    let (k, pattern) = value.split_once(' ').unwrap_or((value, ""));
                    let rule = Rule::from_wire(k.parse().ok()?, &unesc(pattern))?;
                    o.filters.last_mut()?.rules.push(rule);
                }
                "current_filter" => o.current_filter = Some(unesc(value)),
                "current_name" => o.current_name = unesc(value),
                "current_folder" => o.current_folder = Some(path(value)?),
                "current_file" => o.current_file = Some(path(value)?),
                "accept_label" => o.accept_label = unesc(value),
                "file" => o.files.push(path(value)?.into_os_string()),
                _ => return None,
            }
        }
        Some(Request {
            kind: kind?,
            title,
            options: o,
        })
    }
}

/// Every line of the answer starts so, to tell it from anything else a
/// library might print.
const ANSWER: &str = "luna-chooser";

impl Answer {
    pub fn encode(&self) -> String {
        let mut out = String::new();
        if let Some(f) = self.filter {
            out += &format!("{ANSWER} filter {f}\n");
        }
        for u in &self.uris {
            out += &format!("{ANSWER} uri {}\n", esc(u));
        }
        out + &format!("{ANSWER} ok\n")
    }

    /// None (cancelled) unless the answer ends in `ok`.
    pub fn decode(text: &str) -> Option<Answer> {
        let mut answer = Answer::default();
        let mut ok = false;
        for line in text.lines() {
            let Some(rest) = line.strip_prefix(ANSWER).and_then(|r| r.strip_prefix(' ')) else {
                continue;
            };
            let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
            match key {
                "filter" => answer.filter = value.parse().ok(),
                "uri" => answer.uris.push(unesc(value)),
                "ok" => ok = true,
                _ => {}
            }
        }
        ok.then_some(answer)
    }
}

// ---- turning it on (CHO-17 to 21) ----

/// CHO-17: the desktop's name: the first part of `XDG_CURRENT_DESKTOP`,
/// in small letters, or `hyprland`.
pub fn desktop(current: Option<&str>) -> String {
    let first = current.unwrap_or("").split(':').next().unwrap_or("").trim().to_lowercase();
    if first.is_empty() {
        "hyprland".to_string()
    } else {
        first
    }
}

/// CHO-17: the preferences file in `dir` (`~/.config/xdg-desktop-portal`):
/// `<desktop>-portals.conf`, unless it is missing and `portals.conf` is
/// there.
pub fn preferences(dir: &Path, desktop: &str, exists: &dyn Fn(&Path) -> bool) -> PathBuf {
    let own = dir.join(format!("{desktop}-portals.conf"));
    let shared = dir.join("portals.conf");
    if exists(&own) || !exists(&shared) {
        own
    } else {
        shared
    }
}

/// CHO-19: the `.portal` file, exactly.
pub fn portal_file() -> String {
    format!("[portal]\nDBusName={SERVICE}\nInterfaces={INTERFACE};\n")
}

/// CHO-20: the D-Bus service file that starts `exe --chooser`.
pub fn service_file(exe: &Path) -> String {
    format!("[D-BUS Service]\nName={SERVICE}\nExec={} --chooser\n", exe.display())
}

/// The `.portal` file's name.
pub fn portal_name() -> String {
    format!("{PORTAL}.portal")
}

pub fn service_name() -> String {
    format!("{SERVICE}.service")
}

fn split_list(v: &str) -> Vec<String> {
    v.split(';').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()
}

fn key_of(line: &str) -> &str {
    line.split('=').next().unwrap_or("").trim()
}

/// The value of the chooser's line in `[preferred]`.
fn chooser_value(text: &str) -> Option<String> {
    let mut preferred = false;
    for l in text.lines().map(str::trim) {
        if l.starts_with('[') {
            preferred = l == "[preferred]";
        } else if preferred && key_of(l) == INTERFACE {
            return Some(l.split_once('=').map(|(_, v)| v.to_string()).unwrap_or_default());
        }
    }
    None
}

/// CHO-18: Luna is first for the chooser.
pub fn enabled(text: &str) -> bool {
    chooser_value(text).is_some_and(|v| split_list(&v).first().map(String::as_str) == Some(PORTAL))
}

/// CHO-20, 21: the file with `luna` first in the chooser's line (or out
/// of it), every other line kept. A missing key goes at the end of
/// `[preferred]` before its blank lines; a missing section at the end.
pub fn set_enabled(text: &str, on: bool) -> String {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let mut list = split_list(&chooser_value(text).unwrap_or_default());
    list.retain(|s| s != PORTAL);
    if on {
        list.insert(0, PORTAL.to_string());
    }
    let new_line = (!list.is_empty()).then(|| format!("{INTERFACE}={}", list.join(";")));
    let (mut section, mut end, mut at) = (None, lines.len(), None);
    for (i, l) in lines.iter().enumerate() {
        let l = l.trim();
        if l.starts_with('[') {
            if section.is_some() && end == lines.len() {
                end = i;
            }
            if l == "[preferred]" && section.is_none() {
                section = Some(i);
            }
        } else if section.is_some() && end == lines.len() && key_of(l) == INTERFACE {
            at = Some(i);
        }
    }
    match (at, new_line) {
        (Some(i), Some(line)) => lines[i] = line,
        (Some(i), None) => {
            lines.remove(i);
        }
        (None, Some(line)) => match section {
            None => {
                lines.push("[preferred]".to_string());
                lines.push(line);
            }
            Some(s) => {
                while end > s + 1 && lines[end - 1].trim().is_empty() {
                    end -= 1;
                }
                lines.insert(end, line);
            }
        },
        (None, None) => {}
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
#[path = "chooser_tests.rs"]
mod tests;
