//! Applications: which ones open a type, which one is the default, how one
//! is started, and what running a program means (APP-01 to APP-13, PAN-23).
//!
//! On Linux and the other free desktops this is the freedesktop way, read
//! here with no library and no helper program: `.desktop` entries,
//! `mimeapps.list`, and the `Exec` line turned into arguments **without a
//! shell**. Everything takes its folders and its environment as values
//! ([`XdgEnv`]), so the tests run on made-up folders; only [`spawn`] and
//! what calls it start anything.
//!
//! Windows and macOS keep their applications where only their own
//! interfaces reach (`SHAssocEnumHandlers`, Launch Services), which needs
//! code that is not written yet. There [`XdgEnv::from_process`] is `None`,
//! [`Apps::system`] is empty — no «Open with» list, no way to change the
//! default — and what works is opening with the system's default
//! application ([`crate::open`]), running a program and opening a terminal.
//!
//! Where REQUISITOS-RUST.md and the freedesktop rules differ, the code says
//! which one it follows and why.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// What the environment says about where things are. A variable that is
/// empty counts as not set, and a path that is not absolute is ignored, as
/// the XDG rules ask.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct XdgEnv {
    pub home: PathBuf,
    /// `XDG_DATA_HOME`
    pub data_home: Option<PathBuf>,
    /// `XDG_DATA_DIRS`, as it is written
    pub data_dirs: Option<OsString>,
    /// `XDG_CONFIG_HOME`
    pub config_home: Option<PathBuf>,
    /// `XDG_CONFIG_DIRS`, as it is written
    pub config_dirs: Option<OsString>,
    /// `XDG_CURRENT_DESKTOP`: `GNOME`, `Hyprland`, `ubuntu:GNOME`
    pub current_desktop: Option<String>,
    /// `PATH`
    pub path: Option<OsString>,
    /// What Flatpak exports for every user: `/var/lib/flatpak/exports/share`.
    pub flatpak_system: Option<PathBuf>,
}

fn without_repeats(dirs: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for d in dirs {
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

fn split_dirs(list: Option<&OsString>, default: &str) -> Vec<PathBuf> {
    let default = OsString::from(default);
    std::env::split_paths(list.unwrap_or(&default)).filter(|p| p.is_absolute()).collect()
}

impl XdgEnv {
    /// This process's. `None` on Windows and macOS, which have none of this.
    pub fn from_process() -> Option<XdgEnv> {
        if cfg!(any(windows, target_os = "macos")) {
            return None;
        }
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
        Some(XdgEnv {
            home: dirs::home_dir()?,
            data_home: var("XDG_DATA_HOME").map(PathBuf::from),
            data_dirs: var("XDG_DATA_DIRS"),
            config_home: var("XDG_CONFIG_HOME").map(PathBuf::from),
            config_dirs: var("XDG_CONFIG_DIRS"),
            current_desktop: var("XDG_CURRENT_DESKTOP").map(|v| v.to_string_lossy().into_owned()),
            path: var("PATH"),
            flatpak_system: Some(PathBuf::from("/var/lib/flatpak/exports/share")),
        })
    }

    pub fn data_home(&self) -> PathBuf {
        let given = self.data_home.clone().filter(|p| p.is_absolute());
        given.unwrap_or_else(|| self.home.join(".local").join("share"))
    }

    pub fn config_home(&self) -> PathBuf {
        let given = self.config_home.clone().filter(|p| p.is_absolute());
        given.unwrap_or_else(|| self.home.join(".config"))
    }

    /// The data folders, the user's first: `XDG_DATA_HOME`, then each of
    /// `XDG_DATA_DIRS` (`/usr/local/share:/usr/share` when not set).
    pub fn data_dirs(&self) -> Vec<PathBuf> {
        let mut v = vec![self.data_home()];
        v.extend(split_dirs(self.data_dirs.as_ref(), "/usr/local/share:/usr/share"));
        without_repeats(v)
    }

    /// MOD-16: where the MIME database is, the most important folder first.
    pub fn mime_dirs(&self) -> Vec<PathBuf> {
        self.data_dirs().into_iter().map(|d| d.join("mime")).collect()
    }

    /// APP-01: where applications are looked for: the data folders and then
    /// what Flatpak exports, for a session that did not put it in `XDG_DATA_DIRS`.
    pub fn app_data_dirs(&self) -> Vec<PathBuf> {
        let mut v = self.data_dirs();
        v.push(self.home.join(".local/share/flatpak/exports/share"));
        v.extend(self.flatpak_system.clone());
        without_repeats(v)
    }

    /// `XDG_CONFIG_HOME`, then each of `XDG_CONFIG_DIRS` (`/etc/xdg`).
    pub fn config_dirs(&self) -> Vec<PathBuf> {
        let mut v = vec![self.config_home()];
        v.extend(split_dirs(self.config_dirs.as_ref(), "/etc/xdg"));
        without_repeats(v)
    }

    /// The names of the running desktop, as `OnlyShowIn` writes them.
    pub fn desktops(&self) -> Vec<String> {
        let all = self.current_desktop.as_deref().unwrap_or_default();
        all.split(':').filter(|d| !d.is_empty()).map(str::to_string).collect()
    }

    /// APP-03: every file of associations, the one that counts most first.
    /// In each folder the desktop's own (`gnome-mimeapps.list`) goes before
    /// the plain one, as the freedesktop rules say.
    pub fn mimeapps_files(&self) -> Vec<PathBuf> {
        let mut names: Vec<String> = self.desktops().iter().map(|d| format!("{}-mimeapps.list", d.to_lowercase())).collect();
        names.push("mimeapps.list".to_string());
        let config = self.config_dirs();
        let data: Vec<PathBuf> = self.app_data_dirs().into_iter().map(|d| d.join("applications")).collect();
        let mut out = Vec::new();
        for dir in config.iter().chain(&data) {
            out.extend(names.iter().map(|n| dir.join(n)));
        }
        out
    }

    /// The file a new default is written to: the user's own.
    pub fn user_mimeapps(&self) -> PathBuf {
        self.config_home().join("mimeapps.list")
    }

    /// Where `PATH` has a program of that name; a name with a folder in it
    /// is looked at where it says.
    pub fn find_program(&self, name: &str) -> Option<PathBuf> {
        if name.is_empty() {
            return None;
        }
        if name.contains(std::path::MAIN_SEPARATOR) || name.contains('/') {
            return Some(PathBuf::from(name)).filter(|p| can_run(p));
        }
        std::env::split_paths(self.path.as_ref()?).map(|d| d.join(name)).find(|p| can_run(p))
    }
}

/// A file somebody may execute. Where there are no permission bits, any file.
fn can_run(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// An application, as its `.desktop` entry describes it (APP-02).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct App {
    /// `firefox.desktop`; in a subfolder, `kde-okular.desktop`.
    pub id: String,
    /// The entry it was read from.
    pub path: PathBuf,
    /// In Luna's language where the entry has it.
    pub name: String,
    pub comment: String,
    /// The `Exec` line, as written.
    pub exec: String,
    /// A name of the icon theme or the path of a picture (ICO-12).
    pub icon: String,
    /// It wants a terminal to run in.
    pub terminal: bool,
    /// Not offered in any list, though it can still be asked for by its id.
    pub hidden: bool,
    /// The types it says it opens.
    pub mimes: Vec<String>,
    /// `Path`: the folder it wants to be started in.
    pub working_dir: Option<PathBuf>,
}

impl App {
    /// APP-20: does the search box's text find it? By name or id, any case.
    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        q.is_empty() || self.name.to_lowercase().contains(&q) || self.id.to_lowercase().contains(&q)
    }

    /// APP-11: does one start take every file (`%F`, `%U`)? If not, it is
    /// started once per file.
    pub fn takes_many(&self) -> bool {
        parse_exec(&self.exec).is_some_and(|args| args.iter().any(Arg::is_list))
    }
}

/// What a `.desktop` file says, before deciding whether it is an application.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopEntry {
    pub kind: String,
    pub name: String,
    pub comment: String,
    pub exec: String,
    pub try_exec: String,
    pub icon: String,
    pub path: String,
    pub terminal: bool,
    pub no_display: bool,
    pub hidden: bool,
    pub mimes: Vec<String>,
    /// `None` when the key is not there: shown everywhere.
    pub only_show_in: Option<Vec<String>>,
    pub not_show_in: Vec<String>,
}

/// `\s`, `\n`, `\t`, `\r` and `\\`, as values of a desktop entry write them.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn list(value: &str) -> Vec<String> {
    value.split(';').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()
}

/// APP-02: the `[Desktop Entry]` group of a file. `lang` is Luna's
/// language (`es`, `es_ES`, `en_US`): `Name[es_ES]` is taken before
/// `Name[es]`, and that before `Name`. `None` if the group is not there.
pub fn parse_desktop(text: &str, lang: &str) -> Option<DesktopEntry> {
    let base = lang.split('_').next().unwrap_or_default();
    let mut e = DesktopEntry::default();
    let mut found = false;
    let mut in_entry = false;
    // [exact, language alone] for each of the two texts that are translated.
    let (mut names, mut comments): ([Option<String>; 2], [Option<String>; 2]) = Default::default();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if in_entry {
                break;
            }
            in_entry = line == "[Desktop Entry]";
            found |= in_entry;
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim(), value.trim());
        let localized = |into: &mut [Option<String>; 2], locale: &str| {
            let locale = locale.trim_end_matches(']');
            if !lang.is_empty() && locale == lang {
                into[0] = Some(unescape(value));
            } else if !base.is_empty() && locale == base {
                into[1] = Some(unescape(value));
            }
        };
        match key {
            "Type" => e.kind = value.to_string(),
            "Name" => e.name = unescape(value),
            "Comment" => e.comment = unescape(value),
            "Exec" => e.exec = unescape(value),
            "TryExec" => e.try_exec = unescape(value),
            "Icon" => e.icon = unescape(value),
            "Path" => e.path = unescape(value),
            "Terminal" => e.terminal = value == "true",
            "NoDisplay" => e.no_display = value == "true",
            "Hidden" => e.hidden = value == "true",
            "MimeType" => e.mimes = list(value),
            "OnlyShowIn" => e.only_show_in = Some(list(value)),
            "NotShowIn" => e.not_show_in = list(value),
            _ => {
                if let Some(locale) = key.strip_prefix("Name[") {
                    localized(&mut names, locale);
                } else if let Some(locale) = key.strip_prefix("Comment[") {
                    localized(&mut comments, locale);
                }
            }
        }
    }
    let [exact, by_language] = names;
    if let Some(name) = exact.or(by_language).filter(|n| !n.is_empty()) {
        e.name = name;
    }
    let [exact, by_language] = comments;
    if let Some(comment) = exact.or(by_language).filter(|c| !c.is_empty()) {
        e.comment = comment;
    }
    found.then_some(e)
}

/// The three lists of `mimeapps.list`, each by type (APP-03).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Associations {
    pub defaults: HashMap<String, Vec<String>>,
    pub added: HashMap<String, Vec<String>>,
    pub removed: HashMap<String, Vec<String>>,
}

impl Associations {
    /// Adds what one file says after what is already there, with no
    /// repeats: files are given the most important first.
    pub fn add(&mut self, text: &str) {
        let mut into: Option<&mut HashMap<String, Vec<String>>> = None;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                into = match line {
                    "[Default Applications]" => Some(&mut self.defaults),
                    "[Added Associations]" => Some(&mut self.added),
                    "[Removed Associations]" => Some(&mut self.removed),
                    _ => None,
                };
                continue;
            }
            let (Some(map), Some((mime, ids))) = (into.as_deref_mut(), line.split_once('=')) else {
                continue;
            };
            if line.starts_with('#') {
                continue;
            }
            let of = map.entry(mime.trim().to_string()).or_default();
            for id in list(ids) {
                if !of.contains(&id) {
                    of.push(id);
                }
            }
        }
    }

    /// APP-03: what all those files say together; the ones that are not
    /// there are skipped.
    pub fn read(files: &[PathBuf]) -> Associations {
        let mut all = Associations::default();
        for file in files {
            if let Ok(bytes) = std::fs::read(file) {
                all.add(&String::from_utf8_lossy(&bytes));
            }
        }
        all
    }
}

/// Every application of the system and what opens what.
#[derive(Clone, Debug, Default)]
pub struct Apps {
    /// In the order they were found.
    apps: Vec<App>,
    by_id: HashMap<String, usize>,
    /// Type → the ids of the visible applications that declare it.
    by_mime: HashMap<String, Vec<String>>,
    associations: Associations,
}

/// Every `.desktop` under `dir`, with its id: the path from `dir` with `-`
/// for `/`. By name, so the order is the same each time.
fn desktop_files(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        // Followed if it is a link: on NixOS nearly all of them are.
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        if meta.is_dir() {
            // A folder linked into itself must not go on for ever.
            if depth < 8 {
                desktop_files(&path, &format!("{prefix}{name}-"), depth + 1, out);
            }
        } else if name.ends_with(".desktop") {
            out.push((format!("{prefix}{name}"), path));
        }
    }
}

impl Apps {
    /// The applications of this system, in that language. Empty on Windows
    /// and macOS (see the top of this file). Reading takes a moment: once
    /// per process is enough (APP-01).
    pub fn system(lang: &str) -> Apps {
        XdgEnv::from_process().map(|env| Apps::load(&env, lang)).unwrap_or_default()
    }

    /// APP-01, APP-02: reads every entry of the application folders. The
    /// first folder that has an id wins.
    ///
    /// Beyond REQUISITOS-RUST.md, from the freedesktop rules: an entry not
    /// meant for the running desktop (`OnlyShowIn`, `NotShowIn`) or whose
    /// `TryExec` program is not installed is hidden like a `Hidden` one; and
    /// an entry with `Hidden=true` takes its id even if it is not a valid
    /// application, which is how a user removes one the system installs.
    pub fn load(env: &XdgEnv, lang: &str) -> Apps {
        let mut all = Apps::default();
        let dirs: Vec<PathBuf> = env.app_data_dirs().into_iter().map(|d| d.join("applications")).collect();
        let desktops = env.desktops();
        let mut taken: HashSet<String> = HashSet::new();
        for dir in &dirs {
            let mut files = Vec::new();
            desktop_files(dir, "", 0, &mut files);
            for (id, path) in files {
                if taken.contains(&id) {
                    continue;
                }
                let Some(entry) = std::fs::read(&path).ok().and_then(|b| parse_desktop(&String::from_utf8_lossy(&b), lang)) else {
                    continue;
                };
                let valid = entry.kind == "Application" && !entry.exec.is_empty();
                if entry.hidden {
                    taken.insert(id.clone());
                }
                if !valid {
                    continue;
                }
                let shown_here = entry.only_show_in.as_ref().is_none_or(|only| only.iter().any(|d| desktops.contains(d)))
                    && !entry.not_show_in.iter().any(|d| desktops.contains(d));
                let installed = entry.try_exec.is_empty() || env.find_program(&entry.try_exec).is_some();
                taken.insert(id.clone());
                all.by_id.insert(id.clone(), all.apps.len());
                all.apps.push(App {
                    id,
                    path,
                    name: entry.name,
                    comment: entry.comment,
                    exec: entry.exec,
                    icon: entry.icon,
                    terminal: entry.terminal,
                    hidden: entry.hidden || (entry.no_display && entry.mimes.is_empty()) || !shown_here || !installed,
                    mimes: entry.mimes,
                    working_dir: Some(PathBuf::from(entry.path)).filter(|p| p.is_absolute()),
                });
            }
        }
        for app in all.apps.iter().filter(|a| !a.hidden) {
            for mime in &app.mimes {
                let of = all.by_mime.entry(mime.clone()).or_default();
                if !of.contains(&app.id) {
                    of.push(app.id.clone());
                }
            }
        }
        // `mimeinfo.cache` is the same list written down by
        // update-desktop-database. It can only name entries that were just
        // read, so all it adds is one whose file changed after the cache.
        for dir in &dirs {
            let Ok(bytes) = std::fs::read(dir.join("mimeinfo.cache")) else { continue };
            for line in String::from_utf8_lossy(&bytes).lines() {
                let Some((mime, ids)) = line.split_once('=') else { continue };
                for id in list(ids) {
                    if all.by_id(&id).is_some_and(|a| !a.hidden) {
                        let of = all.by_mime.entry(mime.trim().to_string()).or_default();
                        if !of.contains(&id) {
                            of.push(id);
                        }
                    }
                }
            }
        }
        all.reload_associations(env);
        all
    }

    /// APP-03, and APP-06 after a change: reads the `mimeapps.list` files
    /// again. The `defaults.list` of each application folder, which is what
    /// there was before `mimeapps.list`, counts last.
    pub fn reload_associations(&mut self, env: &XdgEnv) {
        let mut files = env.mimeapps_files();
        files.extend(env.app_data_dirs().into_iter().map(|d| d.join("applications").join("defaults.list")));
        self.associations = Associations::read(&files);
    }

    pub fn associations(&self) -> &Associations {
        &self.associations
    }

    /// By id, hidden ones too.
    pub fn by_id(&self, id: &str) -> Option<&App> {
        self.by_id.get(id).map(|i| &self.apps[*i])
    }

    /// APP-20, «Todas las aplicaciones»: the ones that are not hidden, by name.
    pub fn all(&self) -> Vec<&App> {
        let mut v: Vec<&App> = self.apps.iter().filter(|a| !a.hidden).collect();
        v.sort_by_cached_key(|a| (a.name.to_lowercase(), a.id.clone()));
        v
    }

    /// APP-05: the applications for a type, given its chain (APP-04: the
    /// type, its other names and what it is a kind of —
    /// `luna_core::mime::MimeDb::chain`). The defaults of the whole chain,
    /// then the added ones, then those that declare the type; no repeats,
    /// none that was removed, only what is installed.
    pub fn recommended(&self, chain: &[String]) -> Vec<&App> {
        let a = &self.associations;
        let mut ids: Vec<&String> = Vec::new();
        for map in [&a.defaults, &a.added, &self.by_mime] {
            for id in chain.iter().filter_map(|m| map.get(m)).flatten() {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        let removed: HashSet<&String> = chain.iter().filter_map(|m| a.removed.get(m)).flatten().collect();
        ids.into_iter().filter(|id| !removed.contains(id)).filter_map(|id| self.by_id(id)).collect()
    }

    /// APP-05: the default for a type: the first installed one that a
    /// `Default Applications` names for the chain; with none, the first
    /// recommended.
    pub fn default_for(&self, chain: &[String]) -> Option<&App> {
        let named = chain.iter().filter_map(|m| self.associations.defaults.get(m)).flatten();
        named
            .filter_map(|id| self.by_id(id))
            .next()
            .or_else(|| self.recommended(chain).first().copied())
    }

    /// APP-10: files, each with the chain of its type, by the application
    /// that opens them, in the order they first appear; and those nothing
    /// opens, which go to «Abrir con…» together.
    pub fn group_by_default(&self, files: &[(PathBuf, Vec<String>)]) -> (Vec<(String, Vec<PathBuf>)>, Vec<PathBuf>) {
        let mut groups: Vec<(String, Vec<PathBuf>)> = Vec::new();
        let mut none = Vec::new();
        for (path, chain) in files {
            match self.default_for(chain) {
                None => none.push(path.clone()),
                Some(app) => match groups.iter_mut().find(|(id, _)| *id == app.id) {
                    Some((_, of)) => of.push(path.clone()),
                    None => groups.push((app.id.clone(), vec![path.clone()])),
                },
            }
        }
        (groups, none)
    }

    /// APP-06: makes `id` the default for `mime` in the user's
    /// `mimeapps.list` and reads the associations again.
    pub fn set_default(&mut self, env: &XdgEnv, mime: &str, id: &str) -> std::io::Result<()> {
        set_default(&env.user_mimeapps(), mime, id)?;
        self.reload_associations(env);
        Ok(())
    }
}

/// APP-06: the text of a `mimeapps.list` with `id` as the first default of
/// `mime`. Nothing else of the file changes: other types, other sections,
/// comments and the applications that were already there for this type,
/// which stay behind the new one.
///
/// REQUISITOS-RUST.md has `xdg-mime default` do this; writing the file here
/// needs no program installed and gives the same result.
pub fn with_default(text: &str, mime: &str, id: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_defaults = false;
    let mut done = false;
    // Where a new line goes: after the last line of the section.
    let mut insert_at: Option<usize> = None;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_defaults = t == "[Default Applications]";
            out.push(line.to_string());
            if in_defaults && insert_at.is_none() {
                insert_at = Some(out.len());
            }
            continue;
        }
        if in_defaults {
            if let Some((key, ids)) = t.split_once('=').filter(|(k, _)| k.trim() == mime) {
                // Written twice in a damaged file: the first line is the
                // one that changes, the rest stay as they are.
                if !done {
                    let mut all = vec![id.to_string()];
                    all.extend(list(ids).into_iter().filter(|other| other != id));
                    out.push(format!("{}={};", key.trim(), all.join(";")));
                    done = true;
                    continue;
                }
            }
            if !t.is_empty() && !done {
                insert_at = Some(out.len() + 1);
            }
        }
        out.push(line.to_string());
    }
    if !done {
        let line = format!("{mime}={id};");
        match insert_at {
            Some(at) => out.insert(at, line),
            None => {
                if out.last().is_some_and(|l| !l.trim().is_empty()) {
                    out.push(String::new());
                }
                out.push("[Default Applications]".to_string());
                out.push(line);
            }
        }
    }
    out.join("\n") + "\n"
}

/// APP-06: writes that to `file`, whole or not at all: a file with a new
/// name, then a rename. A `mimeapps.list` that is a link is written where it
/// points to, so whoever manages it (a dotfiles folder) sees the change —
/// and if that place cannot be written, this fails and says so.
pub fn set_default(file: &Path, mime: &str, id: &str) -> std::io::Result<()> {
    let bad = |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidInput, what.to_string());
    // What could not be read back as one line would damage the file.
    if mime.is_empty() || id.is_empty() || [mime, id].iter().any(|s| s.contains(['\n', '\r', '=', ';', '['])) {
        return Err(bad("not a type and an application id"));
    }
    let target = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_owned());
    let before = match std::fs::read(&target) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let dir = target.parent().ok_or_else(|| bad("no folder"))?;
    std::fs::create_dir_all(dir)?;
    let name = target.file_name().ok_or_else(|| bad("no name"))?.to_string_lossy();
    let temp = dir.join(format!(".{name}.luna-{}", std::process::id()));
    std::fs::write(&temp, with_default(&before, mime, id))?;
    std::fs::rename(&temp, &target).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

/// A piece of an argument of `Exec`.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    Text(String),
    /// `%f` is `Code('f')`.
    Code(char),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Arg {
    pieces: Vec<Piece>,
    /// It had quotes, so it is an argument even when empty.
    quoted: bool,
}

impl Arg {
    fn text(&mut self, c: char) {
        match self.pieces.last_mut() {
            Some(Piece::Text(t)) => t.push(c),
            _ => self.pieces.push(Piece::Text(c.to_string())),
        }
    }

    /// `%F` or `%U` and nothing else: it becomes one argument per file.
    fn is_list(&self) -> bool {
        matches!(self.pieces[..], [Piece::Code('F' | 'U')])
    }

    fn names_files(&self) -> bool {
        self.pieces.iter().any(|p| matches!(p, Piece::Code('f' | 'F' | 'u' | 'U')))
    }
}

/// The `Exec` line as arguments, by the rules of the desktop entry
/// specification: spaces separate; double quotes keep spaces, and inside
/// them a backslash goes before `"`, `` ` ``, `$` and `\`; `%%` is a percent
/// sign. `None` if a quote is never closed. No shell is involved, so
/// nothing else is special.
fn parse_exec(exec: &str) -> Option<Vec<Arg>> {
    let mut args: Vec<Arg> = Vec::new();
    let mut current: Option<Arg> = None;
    let mut in_quotes = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
                current.get_or_insert_with(Arg::default).quoted = true;
            }
            '\\' if in_quotes => match chars.next()? {
                n @ ('"' | '`' | '$' | '\\') => current.get_or_insert_with(Arg::default).text(n),
                n => {
                    let arg = current.get_or_insert_with(Arg::default);
                    arg.text('\\');
                    arg.text(n);
                }
            },
            ' ' | '\t' | '\n' if !in_quotes => args.extend(current.take()),
            '%' => {
                let arg = current.get_or_insert_with(Arg::default);
                match chars.next() {
                    Some('%') | None => arg.text('%'),
                    Some(code) => arg.pieces.push(Piece::Code(code)),
                }
            }
            c => current.get_or_insert_with(Arg::default).text(c),
        }
    }
    args.extend(current);
    (!in_quotes).then_some(args)
}

/// A file as a `file://` address, for `%u` and `%U`.
pub fn file_url(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    #[cfg(unix)]
    let bytes: Vec<u8> = {
        use std::os::unix::ffi::OsStrExt as _;
        path.as_os_str().as_bytes().to_vec()
    };
    #[cfg(not(unix))]
    let bytes: Vec<u8> = format!("/{}", path.to_string_lossy().replace('\\', "/")).into_bytes();
    let mut url = String::from("file://");
    for b in bytes {
        if b.is_ascii_alphanumeric() || b"-._~/!$&'()*+,=:@".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// APP-11: the arguments that start `app` on `files`, the program first.
/// Each file is one argument whatever its name has in it — spaces, quotes,
/// `$(…)`, a leading `%` — because no shell ever reads this.
///
/// `%f` and `%u` take the first file; `%F` and `%U` alone take all of them;
/// `%i` is `--icon` and the icon; `%c` the name; `%k` the entry's own path;
/// the codes that are no longer used (`%d %D %n %N %v %m`) are nothing. An
/// `Exec` that names no file gets the files at the end: the user asked to
/// open them with it. `None` if `Exec` cannot be understood or is empty.
pub fn expand_exec(app: &App, files: &[PathBuf]) -> Option<Vec<OsString>> {
    let args = parse_exec(&app.exec)?;
    let names_files = args.iter().any(Arg::names_files);
    let as_url = |p: &PathBuf| OsString::from(file_url(p));
    let mut argv: Vec<OsString> = Vec::new();
    for arg in &args {
        match arg.pieces[..] {
            [Piece::Code('F')] => argv.extend(files.iter().map(|p| p.clone().into_os_string())),
            [Piece::Code('U')] => argv.extend(files.iter().map(as_url)),
            [Piece::Code('i')] => {
                if !app.icon.is_empty() {
                    argv.extend([OsString::from("--icon"), OsString::from(&app.icon)]);
                }
            }
            _ => {
                let mut text = OsString::new();
                for piece in &arg.pieces {
                    match piece {
                        Piece::Text(t) => text.push(t),
                        Piece::Code('f' | 'F') => text.push(files.first().map(|p| p.as_os_str()).unwrap_or_default()),
                        Piece::Code('u' | 'U') => text.push(files.first().map(as_url).unwrap_or_default()),
                        Piece::Code('i') => text.push(&app.icon),
                        Piece::Code('c') => text.push(&app.name),
                        Piece::Code('k') => text.push(&app.path),
                        Piece::Code(_) => {}
                    }
                }
                // `%f` with no file leaves no argument, not an empty one.
                if !text.is_empty() || arg.quoted {
                    argv.push(text);
                }
            }
        }
    }
    if argv.is_empty() {
        return None;
    }
    if !names_files {
        argv.extend(files.iter().map(|p| p.clone().into_os_string()));
    }
    Some(argv)
}

/// A program to start: its arguments, itself first, and the folder to start it in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub argv: Vec<OsString>,
    pub dir: PathBuf,
}

/// A command as the settings write it, cut into arguments as Qt's
/// `splitCommand` cuts it (ACT-07): by spaces, double quotes keeping them
/// together, three quotes in a row for a quote. A backslash is nothing
/// special, so a Windows path stays whole.
pub fn split_command(command: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let (mut quotes, mut in_quote) = (0, false);
    for c in command.chars() {
        if c == '"' {
            quotes += 1;
            if quotes == 3 {
                quotes = 0;
                current.push(c);
            }
            continue;
        }
        if quotes == 1 {
            in_quote = !in_quote;
        }
        quotes = 0;
        if !in_quote && c.is_whitespace() {
            if !current.is_empty() {
                args.push(std::mem::take(&mut current));
            }
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

/// How programs are started on this desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launcher {
    /// Where applications start (APP-11).
    pub home: PathBuf,
    /// `uwsm-app` is installed: applications go through it, so the session
    /// manager knows them (APP-11, APP-13).
    pub uwsm: bool,
    /// The terminal's command, already cut: the setting `terminal/command`.
    pub terminal: Vec<String>,
    /// The setting was empty, so `terminal` is this system's usual one.
    usual_terminal: bool,
}

impl Launcher {
    /// `terminal_setting` is `terminal/command`; empty means the system's
    /// usual one: `xdg-terminal-exec`, Windows Terminal, or Terminal on macOS.
    pub fn new(home: PathBuf, uwsm: bool, terminal_setting: &str) -> Launcher {
        let mut terminal = split_command(terminal_setting);
        let usual_terminal = terminal.is_empty();
        if usual_terminal {
            let usual: &[&str] = if cfg!(windows) {
                &["wt.exe"]
            } else if cfg!(target_os = "macos") {
                &["open", "-a", "Terminal"]
            } else {
                &["xdg-terminal-exec"]
            };
            terminal = usual.iter().map(|s| s.to_string()).collect();
        }
        Launcher {
            home,
            uwsm,
            terminal,
            usual_terminal,
        }
    }

    /// From this process's environment.
    pub fn system(terminal_setting: &str) -> Launcher {
        let uwsm = XdgEnv::from_process().is_some_and(|env| env.find_program("uwsm-app").is_some());
        Launcher::new(dirs::home_dir().unwrap_or_default(), uwsm, terminal_setting)
    }

    fn terminal_argv(&self) -> Vec<OsString> {
        self.terminal.iter().map(OsString::from).collect()
    }

    /// APP-11: what to start so that `app` opens `files`: one program for
    /// all of them if it takes many (`%F`, `%U`), else one per file. In the
    /// user's folder, or the one the entry asks for.
    ///
    /// With `uwsm-app` it is `uwsm-app -- ID.desktop files…`, which reads
    /// the entry itself. Without it REQUISITOS-RUST.md calls `gtk-launch`;
    /// here the `Exec` line is expanded instead ([`expand_exec`]), behind
    /// the terminal's command if the entry wants a terminal, so nothing has
    /// to be installed. Empty if `Exec` cannot be understood.
    pub fn open_with(&self, app: &App, files: &[PathBuf]) -> Vec<Launch> {
        let groups: Vec<&[PathBuf]> = if files.is_empty() || app.takes_many() {
            vec![files]
        } else {
            files.chunks(1).collect()
        };
        let dir = app.working_dir.clone().unwrap_or_else(|| self.home.clone());
        let mut out = Vec::new();
        for group in groups {
            let argv = if self.uwsm {
                let mut v = vec![OsString::from("uwsm-app"), OsString::from("--"), OsString::from(&app.id)];
                v.extend(group.iter().map(|p| p.clone().into_os_string()));
                v
            } else {
                let Some(own) = expand_exec(app, group) else {
                    return Vec::new();
                };
                let mut v = if app.terminal { self.terminal_argv() } else { Vec::new() };
                v.extend(own);
                v
            };
            out.push(Launch { argv, dir: dir.clone() });
        }
        out
    }

    /// APP-13: a terminal of its own in `dir`, through `uwsm-app` where there is one.
    pub fn terminal_here(&self, dir: &Path) -> Launch {
        let mut argv = Vec::new();
        if self.uwsm {
            argv.extend([OsString::from("uwsm-app"), OsString::from("--")]);
        }
        argv.extend(self.terminal_argv());
        // These two do not open where they are started unless told to.
        if self.usual_terminal && cfg!(windows) {
            argv.extend([OsString::from("-d"), OsString::from(".")]);
        } else if self.usual_terminal && cfg!(target_os = "macos") {
            argv.push(OsString::from("."));
        }
        Launch { argv, dir: dir.to_owned() }
    }

    /// PAN-23, «Ejecutar en terminal»: the terminal's command and the file,
    /// in the file's folder.
    pub fn run_in_terminal(&self, file: &Path) -> Launch {
        let mut launch = run_program(file);
        let mut argv = self.terminal_argv();
        argv.append(&mut launch.argv);
        launch.argv = argv;
        launch
    }

    /// Starts `app` on `files`. Not run by the tests.
    pub fn launch(&self, app: &App, files: &[PathBuf]) -> Result<(), String> {
        let launches = self.open_with(app, files);
        if launches.is_empty() {
            return Err(format!("Exec: {}", app.exec));
        }
        launches.iter().try_for_each(spawn)
    }
}

/// PAN-23, «Ejecutar»: the file itself, with no arguments, in its folder.
pub fn run_program(file: &Path) -> Launch {
    let dir = file.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_owned();
    // A bare name would be looked for in `PATH` and run something else.
    let program = if file.parent().is_some_and(|d| !d.as_os_str().is_empty()) {
        file.as_os_str().to_owned()
    } else {
        Path::new(".").join(file).into_os_string()
    };
    Launch { argv: vec![program], dir }
}

/// Starts it and lets it go: Luna does not wait for it, takes nothing from
/// it, and it goes on when Luna closes. The tests never call this.
pub fn spawn(launch: &Launch) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let (program, args) = launch.argv.split_first().ok_or("nothing to run")?;
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if launch.dir.is_dir() {
        command.current_dir(&launch.dir);
    }
    #[cfg(unix)]
    {
        // A group of its own: what is sent to Luna's (Ctrl+C in the
        // terminal it was started from) does not reach it.
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|e| format!("{}: {e}", Path::new(program).display()))?;
    // Somebody has to collect it when it ends, or it stays listed as a
    // dead process for as long as Luna runs.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// PAN-23, «Ejecutar», for real. On Windows the system starts it, as a
/// double click in the Explorer would: only it knows what runs a `.ps1`
/// or a `.py`. Not run by the tests.
pub fn run(file: &Path) -> Result<(), String> {
    if cfg!(windows) {
        return crate::open(file);
    }
    spawn(&run_program(file))
}

/// PAN-23: what «Programas y scripts» is set to (`behavior/executableText`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgramPolicy {
    /// 0: «Preguntar qué hacer»
    #[default]
    Ask,
    /// 1: «Abrirlos como texto»
    Open,
    /// 2: «Ejecutarlos»
    Run,
}

impl ProgramPolicy {
    /// A number that is none of the three asks (flaw 13 of part H: the
    /// value was not limited when read).
    pub fn from_setting(value: i64) -> ProgramPolicy {
        match value {
            1 => ProgramPolicy::Open,
            2 => ProgramPolicy::Run,
            _ => ProgramPolicy::Ask,
        }
    }
}

/// What kind of program a type is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramKind {
    /// Machine code: there is nothing to read in it.
    Binary,
    /// Text that an interpreter runs: «Abrir» shows it in an editor.
    Script,
}

/// PAN-23, APP-12: the types that are programs. `text/x-shellscript` is
/// not in REQUISITOS-RUST.md, but it is the name shared-mime-info 2.x
/// gives a shell script (`application/x-shellscript` is now its alias), so
/// without it no shell script would be one.
pub fn program_kind(mime: &str) -> Option<ProgramKind> {
    match mime {
        "application/x-executable" | "application/x-pie-executable" | "application/x-sharedlib" => Some(ProgramKind::Binary),
        "application/x-shellscript" | "text/x-shellscript" | "text/x-python" | "text/x-python3" => Some(ProgramKind::Script),
        _ => None,
    }
}

/// PAN-23 on Windows, where no permission says what can run: the
/// extensions of `PATHEXT` (`.COM;.EXE;.BAT;.CMD`), and `.ps1` and `.py`.
pub fn is_program_by_extension(name: &str, pathext: &str) -> bool {
    let name = name.to_lowercase();
    let known = pathext
        .split(';')
        .map(|e| e.trim().to_lowercase())
        .filter(|e| e.len() > 1 && e.starts_with('.'));
    known
        .chain([".ps1".to_string(), ".py".to_string()])
        .any(|ext| name.len() > ext.len() && name.ends_with(&ext))
}

/// PAN-23: is this file a program, to be asked about or run instead of
/// opened? `executable` is its permission to run (`Entry::executable`).
pub fn is_program(path: &Path, mime: &str, executable: bool) -> bool {
    if cfg!(windows) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
        return is_program_by_extension(&name, &pathext);
    }
    executable && program_kind(mime).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A made-up home, with its data and configuration folders.
    struct World {
        root: PathBuf,
        env: XdgEnv,
    }

    impl World {
        fn new(tag: &str) -> World {
            static N: AtomicU32 = AtomicU32::new(0);
            let root = std::env::temp_dir().join(format!("luna-apps-{}-{tag}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            let _ = std::fs::remove_dir_all(&root);
            let env = XdgEnv {
                home: root.join("home"),
                data_home: Some(root.join("home/.local/share")),
                data_dirs: Some(std::env::join_paths([root.join("usr-local"), root.join("usr")]).unwrap()),
                config_home: Some(root.join("home/.config")),
                config_dirs: Some(root.join("etc-xdg").into_os_string()),
                current_desktop: Some("Hyprland".to_string()),
                path: Some(root.join("bin").into_os_string()),
                flatpak_system: Some(root.join("var-flatpak")),
            };
            World { root, env }
        }

        fn write(&self, relative: &str, text: &str) -> PathBuf {
            let path = self.root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        }

        /// An application in the system's folder.
        fn app(&self, id: &str, body: &str) {
            self.write(&format!("usr/applications/{id}"), &format!("[Desktop Entry]\nType=Application\n{body}\n"));
        }

        fn apps(&self) -> Apps {
            Apps::load(&self.env, "es_ES")
        }
    }

    impl Drop for World {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn chain(types: &[&str]) -> Vec<String> {
        types.iter().map(|t| t.to_string()).collect()
    }

    fn ids(apps: &[&App]) -> Vec<String> {
        apps.iter().map(|a| a.id.clone()).collect()
    }

    fn strings(argv: &[OsString]) -> Vec<String> {
        argv.iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    fn with_exec(exec: &str) -> App {
        App {
            id: "visor.desktop".into(),
            path: "/usr/share/applications/visor.desktop".into(),
            name: "Visor de cosas".into(),
            exec: exec.into(),
            icon: "visor".into(),
            ..App::default()
        }
    }

    #[cfg(unix)]
    #[test]
    fn app_01_folders_in_order_with_no_repeats() {
        let home = PathBuf::from("/home/ana");
        let mut env = XdgEnv {
            home: home.clone(),
            flatpak_system: Some("/var/lib/flatpak/exports/share".into()),
            ..XdgEnv::default()
        };
        // Nothing set: the usual places.
        assert_eq!(
            env.app_data_dirs(),
            [
                home.join(".local/share"),
                "/usr/local/share".into(),
                "/usr/share".into(),
                home.join(".local/share/flatpak/exports/share"),
                "/var/lib/flatpak/exports/share".into(),
            ]
        );
        assert_eq!(
            env.mime_dirs(),
            [home.join(".local/share/mime"), "/usr/local/share/mime".into(), "/usr/share/mime".into()]
        );
        assert_eq!(env.config_dirs(), [home.join(".config"), "/etc/xdg".into()]);
        // Set: those, in their order, each once; what is not absolute is ignored.
        env.data_home = Some("/datos".into());
        env.data_dirs = Some(std::env::join_paths(["/a", "/b", "relativa", "/a", "/var/lib/flatpak/exports/share", "/datos"]).unwrap());
        env.config_home = Some("relativa".into());
        assert_eq!(
            env.app_data_dirs(),
            [
                PathBuf::from("/datos"),
                "/a".into(),
                "/b".into(),
                "/var/lib/flatpak/exports/share".into(),
                home.join(".local/share/flatpak/exports/share"),
            ]
        );
        assert_eq!(env.config_home(), home.join(".config"));
    }

    #[test]
    fn app_01_ids_come_from_the_path_and_the_first_folder_wins() {
        let w = World::new("ids");
        w.app("visor.desktop", "Name=Visor del sistema\nExec=visor %f");
        w.app("kde/okular.desktop", "Name=Okular\nExec=okular %U");
        w.app("notas.txt", "Name=No es una entrada\nExec=nada");
        w.write(
            "home/.local/share/applications/visor.desktop",
            "[Desktop Entry]\nType=Application\nName=Visor mío\nExec=mi-visor %f\n",
        );
        // Not valid (no Exec), so the next folder's entry is the one.
        w.write(
            "home/.local/share/applications/kde-okular.desktop",
            "[Desktop Entry]\nType=Application\nName=Roto\n",
        );
        w.write(
            "usr-local/applications/editor.desktop",
            "[Desktop Entry]\nType=Application\nName=Editor\nExec=editor\n",
        );
        w.write(
            "home/.local/share/flatpak/exports/share/applications/org.ejemplo.Fotos.desktop",
            "[Desktop Entry]\nType=Application\nName=Fotos\nExec=flatpak run org.ejemplo.Fotos @@u %U @@\n",
        );
        let apps = w.apps();
        assert_eq!(apps.by_id("visor.desktop").unwrap().name, "Visor mío");
        assert_eq!(apps.by_id("kde-okular.desktop").unwrap().name, "Okular");
        assert!(apps.by_id("notas.txt").is_none());
        assert_eq!(
            ids(&apps.all()),
            ["editor.desktop", "org.ejemplo.Fotos.desktop", "kde-okular.desktop", "visor.desktop"]
        );
    }

    #[test]
    fn app_02_keys_of_the_entry_and_the_language() {
        let text = "# un comentario\n[Otro grupo]\nName=No\n[Desktop Entry]\nType=Application\nName=Files\nName[es]=Archivos\nName[es_ES]=Ficheros\n\
                    Name[fr]=Fichiers\nComment=Browse\nComment[es]=Explora\\stus cosas\nExec=nautilus --new-window %U\nIcon=org.gnome.Nautilus\n\
                    Terminal=true\nMimeType=inode/directory;application/x-7z-compressed;\nPath=/opt/n\n\n[Desktop Action new]\nName=Otra\nExec=otra\n";
        let e = parse_desktop(text, "es_ES").unwrap();
        assert_eq!((e.name.as_str(), e.comment.as_str()), ("Ficheros", "Explora tus cosas"));
        assert_eq!(
            (e.kind.as_str(), e.exec.as_str(), e.icon.as_str()),
            ("Application", "nautilus --new-window %U", "org.gnome.Nautilus")
        );
        assert!(e.terminal && !e.no_display && !e.hidden);
        assert_eq!(e.mimes, ["inode/directory", "application/x-7z-compressed"]);
        // The language alone, then no language.
        assert_eq!(parse_desktop(text, "es").unwrap().name, "Archivos");
        assert_eq!(parse_desktop(text, "es_MX").unwrap().name, "Archivos");
        assert_eq!(parse_desktop(text, "en_US").unwrap().name, "Files");
        assert_eq!(parse_desktop(text, "en_US").unwrap().comment, "Browse");
        assert!(parse_desktop("Name=Sin grupo\nExec=x\n", "es").is_none());
    }

    #[test]
    fn app_02_what_is_not_an_application_is_left_out_and_what_is_hidden_is_not_listed() {
        let w = World::new("hidden");
        w.app("bien.desktop", "Name=Bien\nExec=bien %f\nMimeType=text/plain;");
        w.write(
            "usr/applications/enlace.desktop",
            "[Desktop Entry]\nType=Link\nName=Enlace\nURL=https://example.org\n",
        );
        w.app("sin-exec.desktop", "Name=Sin Exec");
        w.app("oculta.desktop", "Name=Oculta\nExec=oculta\nHidden=true\nMimeType=text/plain;");
        w.app("servicio.desktop", "Name=Servicio\nExec=servicio\nNoDisplay=true");
        // NoDisplay but it opens a type: it is offered for that type.
        w.app("manejador.desktop", "Name=Manejador\nExec=manejador %u\nNoDisplay=true\nMimeType=text/plain;");
        let apps = w.apps();
        assert!(apps.by_id("enlace.desktop").is_none());
        assert!(apps.by_id("sin-exec.desktop").is_none());
        // Hidden ones can still be used by their id.
        assert!(apps.by_id("oculta.desktop").unwrap().hidden);
        assert!(apps.by_id("servicio.desktop").unwrap().hidden);
        assert!(!apps.by_id("manejador.desktop").unwrap().hidden);
        assert_eq!(ids(&apps.all()), ["bien.desktop", "manejador.desktop"]);
        assert_eq!(ids(&apps.recommended(&chain(&["text/plain"]))), ["bien.desktop", "manejador.desktop"]);
    }

    #[test]
    fn app_02_other_desktops_missing_programs_and_removed_entries() {
        let w = World::new("showin");
        w.app("solo-gnome.desktop", "Name=Solo GNOME\nExec=a\nOnlyShowIn=GNOME;Unity;");
        w.app("solo-hypr.desktop", "Name=Solo Hyprland\nExec=b\nOnlyShowIn=Hyprland;");
        w.app("no-hypr.desktop", "Name=No en Hyprland\nExec=c\nNotShowIn=KDE;Hyprland;");
        w.app("no-kde.desktop", "Name=No en KDE\nExec=d\nNotShowIn=KDE;");
        w.app("falta.desktop", "Name=Falta\nExec=falta\nTryExec=no-instalado");
        w.app("esta.desktop", "Name=Está\nExec=esta\nTryExec=instalado");
        w.app("quitada.desktop", "Name=Quitada por el usuario\nExec=quitada");
        let program = w.write("bin/instalado", "#!/bin/sh\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            // There, but nobody may run it.
            let not = w.write("bin/sin-permiso", "#!/bin/sh\n");
            std::fs::set_permissions(&not, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(w.env.find_program("sin-permiso"), None);
        }
        assert_eq!(w.env.find_program("instalado"), Some(program.clone()));
        assert_eq!(w.env.find_program(&program.to_string_lossy()), Some(program));
        assert_eq!(w.env.find_program("no-instalado"), None);
        // How a user takes away an application of the system.
        w.write("home/.local/share/applications/quitada.desktop", "[Desktop Entry]\nHidden=true\n");
        let apps = w.apps();
        assert_eq!(ids(&apps.all()), ["esta.desktop", "no-kde.desktop", "solo-hypr.desktop"]);
        assert!(apps.by_id("solo-gnome.desktop").unwrap().hidden);
        assert!(apps.by_id("falta.desktop").unwrap().hidden);
        assert!(apps.by_id("quitada.desktop").is_none());
    }

    #[test]
    fn app_03_association_files_in_order_and_their_lists_add_up() {
        let w = World::new("assoc");
        let files = w.env.mimeapps_files();
        let expected: Vec<PathBuf> = [
            "home/.config/hyprland-mimeapps.list",
            "home/.config/mimeapps.list",
            "etc-xdg/hyprland-mimeapps.list",
            "etc-xdg/mimeapps.list",
            "home/.local/share/applications/hyprland-mimeapps.list",
            "home/.local/share/applications/mimeapps.list",
            "usr-local/applications/hyprland-mimeapps.list",
        ]
        .iter()
        .map(|f| w.root.join(f))
        .collect();
        assert_eq!(files[..7], expected[..]);
        assert_eq!(files.len(), 14);
        assert_eq!(files[13], w.root.join("var-flatpak/applications/mimeapps.list"));

        w.write(
            "home/.config/mimeapps.list",
            "[Default Applications]\ntext/plain=mio.desktop;\n# nota\n\n[Added Associations]\ntext/plain=extra.desktop;mio.desktop;\n\
             [Removed Associations]\ntext/plain=fuera.desktop\n[Otra cosa]\ntext/plain=ruido.desktop\n",
        );
        w.write(
            "home/.config/hyprland-mimeapps.list",
            "[Default Applications]\ntext/plain=del-escritorio.desktop\n",
        );
        w.write(
            "etc-xdg/mimeapps.list",
            "[Default Applications]\ntext/plain=sistema.desktop;mio.desktop\nimage/png=visor.desktop\n",
        );
        w.write("usr/applications/mimeapps.list", "[Added Associations]\ntext/plain=del-paquete.desktop\n");
        w.write(
            "usr/applications/defaults.list",
            "[Default Applications]\ntext/plain=antiguo.desktop\nimage/gif=gifs.desktop\n",
        );
        let mut apps = Apps::default();
        apps.reload_associations(&w.env);
        let a = apps.associations();
        assert_eq!(
            a.defaults["text/plain"],
            ["del-escritorio.desktop", "mio.desktop", "sistema.desktop", "antiguo.desktop"]
        );
        assert_eq!(a.defaults["image/png"], ["visor.desktop"]);
        assert_eq!(a.defaults["image/gif"], ["gifs.desktop"]);
        assert_eq!(a.added["text/plain"], ["extra.desktop", "mio.desktop", "del-paquete.desktop"]);
        assert_eq!(a.removed["text/plain"], ["fuera.desktop"]);
        assert_eq!(a.defaults.len() + a.added.len() + a.removed.len(), 5);
    }

    #[test]
    fn app_05_recommended_and_default() {
        let w = World::new("recommended");
        for (id, mimes) in [
            ("editor.desktop", "text/plain;"),
            ("ide.desktop", "text/x-python;text/plain;"),
            ("hex.desktop", "application/octet-stream;"),
            ("fuera.desktop", "text/x-python;"),
            ("añadida.desktop", ""),
            ("pred-padre.desktop", ""),
        ] {
            w.app(id, &format!("Name={id}\nExec={id} %f\nMimeType={mimes}"));
        }
        w.app("invisible.desktop", "Name=Invisible\nExec=x\nHidden=true\nMimeType=text/x-python;");
        w.write(
            "home/.config/mimeapps.list",
            "[Default Applications]\ntext/x-python=no-instalada.desktop;\ntext/plain=pred-padre.desktop;\n\
             [Added Associations]\ntext/x-python=añadida.desktop;editor.desktop;\n\
             [Removed Associations]\ntext/x-python=fuera.desktop;\n",
        );
        let apps = w.apps();
        let python = chain(&["text/x-python", "text/plain", "application/octet-stream"]);
        // Defaults of the chain, added, declared; once each; not the removed
        // one, not the one that is not installed, not the hidden one.
        assert_eq!(
            ids(&apps.recommended(&python)),
            ["pred-padre.desktop", "añadida.desktop", "editor.desktop", "ide.desktop", "hex.desktop"]
        );
        // The default named for the type is not installed: the next of the chain.
        assert_eq!(apps.default_for(&python).unwrap().id, "pred-padre.desktop");
        // No default anywhere in the chain: the first recommended.
        let bytes = chain(&["application/octet-stream"]);
        assert_eq!(apps.default_for(&bytes).unwrap().id, "hex.desktop");
        assert!(apps.default_for(&chain(&["image/png"])).is_none());
        assert!(apps.recommended(&chain(&["image/png"])).is_empty());
        // The search of the dialogue (APP-20): name or id, any case.
        let ide = apps.by_id("ide.desktop").unwrap();
        assert!(ide.matches("IDE") && ide.matches(" .desk ") && ide.matches("") && !ide.matches("editor"));
    }

    #[test]
    fn app_05_the_cache_of_update_desktop_database_adds_but_never_invents() {
        let w = World::new("cache");
        w.app("a.desktop", "Name=A\nExec=a %f\nMimeType=text/plain;");
        w.app("b.desktop", "Name=B\nExec=b %f");
        w.app("c.desktop", "Name=C\nExec=c %f\nHidden=true");
        w.write(
            "usr/applications/mimeinfo.cache",
            "[MIME Cache]\ntext/plain=a.desktop;b.desktop;c.desktop;no-existe.desktop;\n",
        );
        assert_eq!(ids(&w.apps().recommended(&chain(&["text/plain"]))), ["a.desktop", "b.desktop"]);
    }

    #[test]
    fn app_06_a_new_default_changes_one_line() {
        // An empty file, or none.
        assert_eq!(with_default("", "text/plain", "a.desktop"), "[Default Applications]\ntext/plain=a.desktop;\n");
        let before = "# mío\n[Added Associations]\ntext/plain=x.desktop;\n\n[Default Applications]\nimage/png=visor.desktop\n\
                      text/plain=viejo.desktop;otro.desktop;\ninode/directory=luna.desktop\n\n[Removed Associations]\ntext/plain=y.desktop;\n";
        // The type is there: its line changes, the old ones stay behind.
        assert_eq!(
            with_default(before, "text/plain", "nuevo.desktop"),
            before.replace("text/plain=viejo.desktop;otro.desktop;", "text/plain=nuevo.desktop;viejo.desktop;otro.desktop;")
        );
        // Already in the list: it moves to the front.
        assert_eq!(
            with_default(before, "text/plain", "otro.desktop"),
            before.replace("text/plain=viejo.desktop;otro.desktop;", "text/plain=otro.desktop;viejo.desktop;")
        );
        // The type is new: a line at the end of the section, not of the file.
        assert_eq!(
            with_default(before, "video/mp4", "mpv.desktop"),
            before.replace("inode/directory=luna.desktop\n", "inode/directory=luna.desktop\nvideo/mp4=mpv.desktop;\n")
        );
        // No such section: it is added at the end.
        assert_eq!(
            with_default("[Added Associations]\na/b=c.desktop", "a/b", "d.desktop"),
            "[Added Associations]\na/b=c.desktop\n\n[Default Applications]\na/b=d.desktop;\n"
        );
        // The same line twice: the first changes. Doing it again changes nothing.
        let twice = with_default("[Default Applications]\na/b=c.desktop\na/b=e.desktop\n", "a/b", "d.desktop");
        assert_eq!(twice, "[Default Applications]\na/b=d.desktop;c.desktop;\na/b=e.desktop\n");
        assert_eq!(with_default(&twice, "a/b", "d.desktop"), twice);
    }

    #[test]
    fn app_06_the_users_file_is_written_and_read_again() {
        let w = World::new("setdefault");
        w.app("a.desktop", "Name=A\nExec=a %f\nMimeType=text/plain;");
        w.app("b.desktop", "Name=B\nExec=b %f\nMimeType=text/plain;");
        let mut apps = w.apps();
        let plain = chain(&["text/plain"]);
        assert_eq!(apps.default_for(&plain).unwrap().id, "a.desktop");
        // No file and no folder yet.
        apps.set_default(&w.env, "text/plain", "b.desktop").unwrap();
        assert_eq!(apps.default_for(&plain).unwrap().id, "b.desktop");
        assert_eq!(ids(&apps.recommended(&plain)), ["b.desktop", "a.desktop"]);
        let file = w.env.user_mimeapps();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[Default Applications]\ntext/plain=b.desktop;\n");
        apps.set_default(&w.env, "text/plain", "a.desktop").unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "[Default Applications]\ntext/plain=a.desktop;b.desktop;\n"
        );
        // Nothing is left beside it.
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        // What would break the file is refused and nothing is written.
        assert!(apps.set_default(&w.env, "text/plain", "x.desktop\n[Otra]").is_err());
        assert!(apps.set_default(&w.env, "", "a.desktop").is_err());
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "[Default Applications]\ntext/plain=a.desktop;b.desktop;\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn app_06_a_linked_file_is_written_where_it_points() {
        let w = World::new("link");
        let real = w.write("dotfiles/mimeapps.list", "[Default Applications]\nimage/png=visor.desktop\n");
        std::fs::create_dir_all(w.env.config_home()).unwrap();
        std::os::unix::fs::symlink(&real, w.env.user_mimeapps()).unwrap();
        set_default(&w.env.user_mimeapps(), "text/plain", "a.desktop").unwrap();
        assert!(std::fs::symlink_metadata(w.env.user_mimeapps()).unwrap().file_type().is_symlink());
        assert_eq!(
            std::fs::read_to_string(&real).unwrap(),
            "[Default Applications]\nimage/png=visor.desktop\ntext/plain=a.desktop;\n"
        );
    }

    #[test]
    fn app_10_files_are_grouped_by_the_application_that_opens_them() {
        let w = World::new("groups");
        w.app("editor.desktop", "Name=Editor\nExec=editor %F\nMimeType=text/plain;");
        w.app("visor.desktop", "Name=Visor\nExec=visor %f\nMimeType=image/png;");
        let apps = w.apps();
        let file = |name: &str, types: &[&str]| (PathBuf::from(name), chain(types));
        let (groups, none) = apps.group_by_default(&[
            file("/a.txt", &["text/plain"]),
            file("/b.png", &["image/png"]),
            file("/c.raro", &["application/x-raro", "application/octet-stream"]),
            file("/d.py", &["text/x-python", "text/plain"]),
            file("/e", &["application/octet-stream"]),
        ]);
        assert_eq!(
            groups,
            [
                ("editor.desktop".to_string(), vec![PathBuf::from("/a.txt"), PathBuf::from("/d.py")]),
                ("visor.desktop".to_string(), vec![PathBuf::from("/b.png")]),
            ]
        );
        assert_eq!(none, [PathBuf::from("/c.raro"), PathBuf::from("/e")]);
    }

    #[test]
    fn app_11_exec_becomes_arguments_without_a_shell() {
        let files = [PathBuf::from("/tmp/uno dos.txt"), PathBuf::from("/tmp/$(rm -rf ~); `x` \"y\" 'z' %f.txt")];
        let run = |exec: &str, files: &[PathBuf]| expand_exec(&with_exec(exec), files).map(|v| strings(&v));
        // One file, all of them, and nothing but the files is ever cut or read.
        assert_eq!(run("visor %f", &files[..1]).unwrap(), ["visor", "/tmp/uno dos.txt"]);
        assert_eq!(run("visor %f", &files[1..]).unwrap(), ["visor", "/tmp/$(rm -rf ~); `x` \"y\" 'z' %f.txt"]);
        assert_eq!(
            run("visor --nuevo %F --fin", &files).unwrap(),
            ["visor", "--nuevo", "/tmp/uno dos.txt", "/tmp/$(rm -rf ~); `x` \"y\" 'z' %f.txt", "--fin"]
        );
        // As addresses (a Windows path gets its drive, so only tried here).
        if cfg!(unix) {
            assert_eq!(run("visor %u", &files[..1]).unwrap(), ["visor", "file:///tmp/uno%20dos.txt"]);
            assert_eq!(
                run("visor %U", &[PathBuf::from("/tmp/año #1?.txt"), PathBuf::from("/b")]).unwrap(),
                ["visor", "file:///tmp/a%C3%B1o%20%231%3F.txt", "file:///b"]
            );
        }
        // Icon, name, the entry's path, a percent sign, and the codes of the past.
        assert_eq!(
            run("visor %i --titulo %c --entrada=%k 100%% %d%D%n%N%v%m %f", &files[..1]).unwrap(),
            [
                "visor",
                "--icon",
                "visor",
                "--titulo",
                "Visor de cosas",
                "--entrada=/usr/share/applications/visor.desktop",
                "100%",
                "/tmp/uno dos.txt"
            ]
        );
        let mut plain = with_exec("visor %i %f");
        plain.icon.clear();
        assert_eq!(strings(&expand_exec(&plain, &[]).unwrap()), ["visor"]);
        // Quotes: spaces kept, the four escapes, an empty argument stays.
        assert_eq!(
            run(r#""/opt/Mi Visor/visor" --nombre "a \"b\" \$c \`d\` \\e" "" --archivo=%f"#, &files[..1]).unwrap(),
            ["/opt/Mi Visor/visor", "--nombre", "a \"b\" $c `d` \\e", "", "--archivo=/tmp/uno dos.txt"]
        );
        // What a shell would do something with is plain text here.
        assert_eq!(
            run("sh -c 'echo $HOME' ; rm -rf * > /dev/null &", &[]).unwrap(),
            ["sh", "-c", "'echo", "$HOME'", ";", "rm", "-rf", "*", ">", "/dev/null", "&"]
        );
        // No code for files: they go at the end. No files: nothing is added.
        assert_eq!(run("visor --abrir", &files[..1]).unwrap(), ["visor", "--abrir", "/tmp/uno dos.txt"]);
        assert_eq!(run("visor --abrir", &[]).unwrap(), ["visor", "--abrir"]);
        assert_eq!(run("visor %f %U", &[]).unwrap(), ["visor"]);
        // Not understood.
        assert_eq!(run("visor \"sin cerrar", &files), None);
        assert_eq!(run("", &files), None);
        assert_eq!(run("%f", &[]), None);
    }

    #[test]
    fn app_11_one_start_for_all_or_one_per_file_in_the_users_folder() {
        let files = [PathBuf::from("/a b.txt"), PathBuf::from("/c.txt")];
        let direct = Launcher::new("/home/ana".into(), false, "xdg-terminal-exec");
        let argvs = |l: &[Launch]| l.iter().map(|x| strings(&x.argv)).collect::<Vec<_>>();
        // `%F`: one start.
        let many = with_exec("editor %F");
        assert!(many.takes_many());
        let launches = direct.open_with(&many, &files);
        assert_eq!(argvs(&launches), [["editor", "/a b.txt", "/c.txt"]]);
        assert_eq!(launches[0].dir, PathBuf::from("/home/ana"));
        // `%f`, `%u` or nothing: one per file.
        for exec in ["visor %f", "visor"] {
            let one = with_exec(exec);
            assert!(!one.takes_many());
            assert_eq!(argvs(&direct.open_with(&one, &files)), [["visor", "/a b.txt"], ["visor", "/c.txt"]]);
        }
        if cfg!(unix) {
            assert_eq!(argvs(&direct.open_with(&with_exec("visor %u"), &files[..1])), [["visor", "file:///a%20b.txt"]]);
        }
        // No files: it is just started.
        assert_eq!(argvs(&direct.open_with(&with_exec("visor %f"), &[])), [["visor"]]);
        assert!(direct.open_with(&with_exec("visor \"roto"), &files).is_empty());
        // The folder the entry asks for.
        let mut there = with_exec("juego");
        there.working_dir = Some("/opt/juego".into());
        assert_eq!(direct.open_with(&there, &[])[0].dir, PathBuf::from("/opt/juego"));
        // Terminal=true: behind the terminal's command.
        let mut text = with_exec("htop %f");
        text.terminal = true;
        assert_eq!(argvs(&direct.open_with(&text, &files[..1])), [["xdg-terminal-exec", "htop", "/a b.txt"]]);
        let kitty = Launcher::new("/home/ana".into(), false, "kitty --title \"Mi terminal\" -e");
        assert_eq!(
            argvs(&kitty.open_with(&text, &files[..1])),
            [["kitty", "--title", "Mi terminal", "-e", "htop", "/a b.txt"]]
        );
        // With uwsm-app the entry is given by its id, grouped the same way.
        let uwsm = Launcher::new("/home/ana".into(), true, "");
        assert_eq!(
            argvs(&uwsm.open_with(&many, &files)),
            [["uwsm-app", "--", "visor.desktop", "/a b.txt", "/c.txt"]]
        );
        assert_eq!(
            argvs(&uwsm.open_with(&with_exec("visor %f"), &files)),
            [["uwsm-app", "--", "visor.desktop", "/a b.txt"], ["uwsm-app", "--", "visor.desktop", "/c.txt"]]
        );
    }

    /// Reads this system's real applications and associations, changing
    /// nothing, only when asked for
    /// (`cargo test -p luna-platform -- --ignored the_system --nocapture`).
    #[test]
    #[ignore]
    fn the_system_applications_are_read() {
        let env = XdgEnv::from_process().expect("a freedesktop system");
        let apps = Apps::load(&env, "es_ES");
        let all = apps.all();
        assert!(!all.is_empty());
        let unreadable: Vec<&str> = apps.apps.iter().filter(|a| parse_exec(&a.exec).is_none()).map(|a| a.id.as_str()).collect();
        eprintln!("{} applications, {} listed; Exec not understood: {unreadable:?}", apps.apps.len(), all.len());
        for mime in ["text/plain", "inode/directory", "image/png", "application/pdf"] {
            let chain = vec![mime.to_string()];
            let names: Vec<&str> = apps.recommended(&chain).iter().map(|a| a.id.as_str()).collect();
            eprintln!("{mime}: default {:?}; {names:?}", apps.default_for(&chain).map(|a| &a.id));
        }
        let launcher = Launcher::system("");
        if let Some(app) = apps.default_for(&["text/plain".to_string()]) {
            eprintln!("{:?}", launcher.open_with(app, &[PathBuf::from("/tmp/a b.txt")]));
        }
    }

    #[test]
    fn app_13_a_terminal_in_a_folder() {
        let dir = Path::new("/home/ana/Mis cosas");
        let plain = Launcher::new("/home/ana".into(), false, "  ");
        let here = plain.terminal_here(dir);
        assert_eq!(here.dir, dir);
        if cfg!(all(unix, not(target_os = "macos"))) {
            // Empty setting: the usual one.
            assert_eq!(strings(&here.argv), ["xdg-terminal-exec"]);
        }
        let uwsm = Launcher::new("/home/ana".into(), true, "foot --app-id=luna");
        assert_eq!(strings(&uwsm.terminal_here(dir).argv), ["uwsm-app", "--", "foot", "--app-id=luna"]);
        assert_eq!(strings(&Launcher::new("/".into(), false, "foot -e").terminal_here(dir).argv), ["foot", "-e"]);
        // ACT-07: the command is cut as Qt cuts it.
        assert_eq!(split_command("a  \"b c\"d \"\"\"e\"\"\" f\\g"), ["a", "b cd", "\"e\"", "f\\g"]);
        assert!(split_command("   ").is_empty());
    }

    #[test]
    fn pan_23_what_is_a_program_and_how_it_is_run() {
        // Permission to run and one of the types (APP-12).
        for mime in [
            "application/x-executable",
            "application/x-pie-executable",
            "application/x-sharedlib",
            "application/x-shellscript",
            "text/x-shellscript",
            "text/x-python",
            "text/x-python3",
        ] {
            assert!(program_kind(mime).is_some(), "{mime}");
        }
        assert_eq!(program_kind("application/x-sharedlib"), Some(ProgramKind::Binary));
        assert_eq!(program_kind("text/x-python"), Some(ProgramKind::Script));
        assert_eq!(program_kind("text/plain"), None);
        assert_eq!(program_kind("application/x-perl"), None);
        if !cfg!(windows) {
            let script = Path::new("/home/ana/bin/copia.sh");
            assert!(is_program(script, "application/x-shellscript", true));
            assert!(!is_program(script, "application/x-shellscript", false));
            assert!(!is_program(script, "text/plain", true));
        }
        // Windows: the extension says.
        let pathext = ".COM;.EXE;.BAT;.CMD";
        for (name, yes) in [
            ("Juego.EXE", true),
            ("a.bat", true),
            ("a.ps1", true),
            ("a.py", true),
            ("a.txt", false),
            (".exe", false),
            ("exe", false),
        ] {
            assert_eq!(is_program_by_extension(name, pathext), yes, "{name}");
        }
        // The setting: 0 asks, 1 opens, 2 runs, anything else asks.
        let policies: Vec<ProgramPolicy> = [0, 1, 2, 3, -1].into_iter().map(ProgramPolicy::from_setting).collect();
        assert_eq!(
            policies,
            [
                ProgramPolicy::Ask,
                ProgramPolicy::Open,
                ProgramPolicy::Run,
                ProgramPolicy::Ask,
                ProgramPolicy::Ask
            ]
        );
        assert_eq!(ProgramPolicy::default(), ProgramPolicy::Ask);
        // Run: the file, no arguments, in its folder.
        let file = Path::new("/home/ana/Mis cosas/copia de seguridad.sh");
        let run = run_program(file);
        assert_eq!(strings(&run.argv), ["/home/ana/Mis cosas/copia de seguridad.sh"]);
        assert_eq!(run.dir, Path::new("/home/ana/Mis cosas"));
        // A bare name is not looked for in PATH.
        let bare = run_program(Path::new("ls"));
        assert_eq!((Path::new(&bare.argv[0]), bare.dir.as_path()), (Path::new("./ls"), Path::new(".")));
        // In a terminal: the terminal's command, then the file.
        let launcher = Launcher::new("/home/ana".into(), true, "");
        let in_terminal = launcher.run_in_terminal(file);
        assert_eq!(in_terminal.dir, Path::new("/home/ana/Mis cosas"));
        assert_eq!(in_terminal.argv.last().unwrap(), file.as_os_str());
        if cfg!(all(unix, not(target_os = "macos"))) {
            assert_eq!(strings(&in_terminal.argv), ["xdg-terminal-exec", "/home/ana/Mis cosas/copia de seguridad.sh"]);
        }
        let own = Launcher::new("/home/ana".into(), false, "alacritty -e");
        assert_eq!(
            strings(&own.run_in_terminal(file).argv),
            ["alacritty", "-e", "/home/ana/Mis cosas/copia de seguridad.sh"]
        );
    }
}
