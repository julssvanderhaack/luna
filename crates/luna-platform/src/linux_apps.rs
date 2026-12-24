//! Aplicaciones y asociaciones de archivos en escritorios freedesktop (Linux).
//!
//! Lee `.desktop`, `mimeapps.list` y los tipos MIME sin bibliotecas externas. El tipo de un
//! archivo se pregunta a `xdg-mime` y, si no está o falla, se deduce de los `globs2` de
//! shared-mime-info y de una tabla mínima de extensiones.

use crate::OpenWithApp;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

#[derive(Clone, Debug, Default)]
struct XdgEnv {
    home: PathBuf,
    data_home: Option<PathBuf>,
    data_dirs: Option<OsString>,
    config_home: Option<PathBuf>,
    config_dirs: Option<OsString>,
    current_desktop: Option<String>,
    path: Option<OsString>,
    flatpak_system: Option<PathBuf>,
}

fn nonempty_env(name: &str) -> Option<OsString> {
    std::env::var_os(name).filter(|v| !v.is_empty())
}

impl XdgEnv {
    fn from_process() -> Option<Self> {
        let home = nonempty_env("HOME").map(PathBuf::from)?;
        Some(Self {
            home,
            data_home: nonempty_env("XDG_DATA_HOME").map(PathBuf::from),
            data_dirs: nonempty_env("XDG_DATA_DIRS"),
            config_home: nonempty_env("XDG_CONFIG_HOME").map(PathBuf::from),
            config_dirs: nonempty_env("XDG_CONFIG_DIRS"),
            current_desktop: nonempty_env("XDG_CURRENT_DESKTOP").map(|v| v.to_string_lossy().into_owned()),
            path: nonempty_env("PATH"),
            flatpak_system: Some(PathBuf::from("/var/lib/flatpak/exports/share")),
        })
    }

    fn data_home(&self) -> PathBuf {
        self.data_home.clone().filter(|p| p.is_absolute()).unwrap_or_else(|| self.home.join(".local/share"))
    }

    fn config_home(&self) -> PathBuf {
        self.config_home.clone().filter(|p| p.is_absolute()).unwrap_or_else(|| self.home.join(".config"))
    }

    fn split_dirs(list: Option<&OsString>, default: &str) -> Vec<PathBuf> {
        let default = OsString::from(default);
        let mut out = Vec::new();
        for p in std::env::split_paths(list.unwrap_or(&default)).filter(|p| p.is_absolute()) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }

    fn data_dirs(&self) -> Vec<PathBuf> {
        let mut v = vec![self.data_home()];
        for p in Self::split_dirs(self.data_dirs.as_ref(), "/usr/local/share:/usr/share") {
            if !v.contains(&p) {
                v.push(p);
            }
        }
        v
    }

    fn app_data_dirs(&self) -> Vec<PathBuf> {
        let mut v = self.data_dirs();
        for p in [self.home.join(".local/share/flatpak/exports/share"), PathBuf::from("/var/lib/flatpak/exports/share")]
            .into_iter()
            .chain(self.flatpak_system.clone())
        {
            if p.is_absolute() && !v.contains(&p) {
                v.push(p);
            }
        }
        v
    }

    fn config_dirs(&self) -> Vec<PathBuf> {
        let mut v = vec![self.config_home()];
        for p in Self::split_dirs(self.config_dirs.as_ref(), "/etc/xdg") {
            if !v.contains(&p) {
                v.push(p);
            }
        }
        v
    }

    fn desktops(&self) -> Vec<String> {
        self.current_desktop.as_deref().unwrap_or("").split(':').filter(|s| !s.is_empty()).map(str::to_owned).collect()
    }

    fn mimeapp_files(&self) -> Vec<PathBuf> {
        let mut names: Vec<String> = self.desktops().iter().map(|d| format!("{}-mimeapps.list", d.to_lowercase())).collect();
        names.push("mimeapps.list".into());
        let config = self.config_dirs();
        let data: Vec<PathBuf> = self.app_data_dirs().into_iter().map(|d| d.join("applications")).collect();
        let mut out = Vec::new();
        for dir in config.iter().chain(&data) {
            for name in &names {
                let p = dir.join(name);
                if p.is_file() && !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        out
    }

    fn user_mimeapps(&self) -> PathBuf {
        self.config_home().join("mimeapps.list")
    }

    fn find_program(&self, name: &str) -> Option<PathBuf> {
        if name.is_empty() {
            return None;
        }
        if name.contains('/') {
            let p = PathBuf::from(name);
            return can_run(&p).then_some(p);
        }
        std::env::split_paths(self.path.as_ref()?).map(|d| d.join(name)).find(|p| can_run(p))
    }
}

fn can_run(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Cómo se ejecuta un archivo.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Program {
    /// Un binario: se lanza tal cual.
    Binary,
    /// Un guion, con su intérprete si no lo dice él: va en un terminal.
    Script(Option<&'static str>),
}

/// Qué se ejecuta al abrir `path`: tiene que tener el permiso y ser algo que se pueda ejecutar. El
/// permiso solo no basta: en un disco FAT o NTFS lo tienen todos, también las fotos.
fn program_of(path: &Path) -> Option<Program> {
    use std::io::Read;
    if !can_run(path) || rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_err() {
        return None;
    }
    let mut head = Vec::new();
    std::fs::File::open(path).ok()?.take(18).read_to_end(&mut head).ok()?;
    if head.starts_with(b"#!") {
        return Some(Program::Script(None));
    }
    if head.starts_with(b"\x7fELF") {
        // Las bibliotecas también son ELF y suelen llevar el permiso.
        let name = path.file_name()?.to_string_lossy();
        let library = name.ends_with(".so") || name.contains(".so.");
        // El tipo: 2 y 3 son programas; un `.o` no lo es.
        let kind = head.get(16..18).map(|b| b[0].max(b[1]));
        return (!library && matches!(kind, Some(2 | 3))).then_some(Program::Binary);
    }
    let shell = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "sh" => "sh",
        "bash" => "bash",
        "zsh" => "zsh",
        "fish" => "fish",
        _ => return None,
    };
    Some(Program::Script(Some(shell)))
}

/// ¿Abrirlo es ejecutarlo?
pub(crate) fn runs_on_open(path: &Path) -> bool {
    program_of(path).is_some()
}

/// Lo que se ejecuta en el terminal: en la carpeta del guion y sin cerrarse hasta pulsar Intro, para
/// que dé tiempo a leer lo que ha dicho. `$0` es lo que se dice al acabar.
const IN_TERMINAL: &str = r#"cd -- "$1"; shift; "$@"; printf '\n[%s] %s ' "$?" "$0"; read -r _"#;

fn script_argv(path: &Path, shell: Option<&str>, done: &str) -> Vec<OsString> {
    let dir = path.parent().unwrap_or(Path::new("/"));
    let mut argv: Vec<OsString> = ["sh", "-c", IN_TERMINAL, done].map(OsString::from).into();
    argv.push(dir.into());
    argv.extend(shell.map(OsString::from));
    argv.push(path.into());
    argv
}

/// Ejecuta `path` en su carpeta. `done`: lo que se lee en el terminal al acabar un guion.
pub(crate) fn run_program(path: &Path, done: &str) -> Result<(), String> {
    let dir = path.parent().unwrap_or(Path::new("/"));
    match program_of(path).ok_or_else(|| "No se puede ejecutar.".to_string())? {
        Program::Binary => spawn_argv(&[path.into()], dir),
        Program::Script(shell) => {
            const TERMINALS: [(&str, Option<&str>); 7] =
                [("xdg-terminal-exec", None), ("kitty", None), ("foot", None), ("alacritty", Some("-e")), ("gnome-terminal", Some("--")), ("konsole", Some("-e")), ("xterm", Some("-e"))];
            let env = XdgEnv::from_process().ok_or_else(|| "No se encuentra el entorno de escritorio.".to_string())?;
            let (terminal, flag) = TERMINALS.iter().find(|t| env.find_program(t.0).is_some()).ok_or_else(|| "No se encuentra ningún terminal.".to_string())?;
            let mut argv = vec![OsString::from(terminal)];
            argv.extend(flag.map(OsString::from));
            argv.extend(script_argv(path, shell, done));
            spawn_argv(&argv, dir)
        }
    }
}

#[derive(Clone, Debug, Default)]
struct App {
    id: String,
    name: String,
    exec: String,
    icon: String,
    terminal: bool,
    hidden: bool,
    mimes: Vec<String>,
    working_dir: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
struct DesktopEntry {
    kind: String,
    name: String,
    exec: String,
    try_exec: String,
    icon: String,
    path: String,
    terminal: bool,
    no_display: bool,
    hidden: bool,
    mimes: Vec<String>,
    only_show_in: Option<Vec<String>>,
    not_show_in: Vec<String>,
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
    } else {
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
    }
    out
}

fn list(value: &str) -> Vec<String> {
    value.split(';').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

fn parse_desktop(text: &str, lang: &str) -> Option<DesktopEntry> {
    let base = lang.split('_').next().unwrap_or_default();
    let mut e = DesktopEntry::default();
    let mut found = false;
    let mut in_entry = false;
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
            "Type" => e.kind = value.into(),
            "Name" => e.name = unescape(value),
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
    found.then_some(e)
}

#[derive(Default)]
struct Associations {
    defaults: HashMap<String, Vec<String>>,
    added: HashMap<String, Vec<String>>,
    removed: HashMap<String, Vec<String>>,
}

impl Associations {
    fn add(&mut self, text: &str) {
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
            if line.starts_with('#') {
                continue;
            }
            let (Some(map), Some((mime, ids))) = (into.as_deref_mut(), line.split_once('=')) else { continue };
            let of = map.entry(mime.trim().to_string()).or_default();
            for id in list(ids) {
                if !of.contains(&id) {
                    of.push(id);
                }
            }
        }
    }

    fn read(files: &[PathBuf]) -> Self {
        let mut all = Self::default();
        for file in files {
            if let Ok(bytes) = std::fs::read(file) {
                all.add(&String::from_utf8_lossy(&bytes));
            }
        }
        all
    }
}

struct Apps {
    apps: Vec<App>,
    by_id: HashMap<String, usize>,
    by_mime: HashMap<String, Vec<String>>,
    associations: Associations,
}

fn desktop_files(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        if meta.is_dir() {
            if depth < 8 {
                desktop_files(&path, &format!("{prefix}{name}-"), depth + 1, out);
            }
        } else if name.ends_with(".desktop") {
            out.push((format!("{prefix}{name}"), path));
        }
    }
}

impl Apps {
    fn load(env: &XdgEnv, lang: &str) -> Self {
        let mut all = Apps {
            apps: Vec::new(),
            by_id: HashMap::new(),
            by_mime: HashMap::new(),
            associations: Associations::default(),
        };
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
                let Some(entry) = std::fs::read(&path).ok().and_then(|b| parse_desktop(&String::from_utf8_lossy(&b), lang)) else { continue };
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
                let hidden = entry.hidden || (entry.no_display && entry.mimes.is_empty()) || !shown_here || !installed;
                all.by_id.insert(id.clone(), all.apps.len());
                all.apps.push(App {
                    id,
                    name: if entry.name.is_empty() { entry.exec.clone() } else { entry.name },
                    exec: entry.exec,
                    icon: entry.icon,
                    terminal: entry.terminal,
                    hidden,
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
        for dir in &dirs {
            let Ok(bytes) = std::fs::read(dir.join("mimeinfo.cache")) else { continue };
            for line in String::from_utf8_lossy(&bytes).lines() {
                let Some((mime, ids)) = line.split_once('=') else { continue };
                for id in list(ids) {
                    if all.by_id.get(&id).is_some_and(|i| !all.apps[*i].hidden) {
                        let of = all.by_mime.entry(mime.trim().to_string()).or_default();
                        if !of.contains(&id) {
                            of.push(id);
                        }
                    }
                }
            }
        }
        let mut files = env.mimeapp_files();
        files.extend(env.app_data_dirs().into_iter().map(|d| d.join("applications").join("defaults.list")));
        all.associations = Associations::read(&files);
        all
    }

    fn by_id(&self, id: &str) -> Option<&App> {
        self.by_id.get(id).map(|i| &self.apps[*i])
    }

    fn recommended(&self, chain: &[String]) -> Vec<&App> {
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

    fn default_for(&self, chain: &[String]) -> Option<&App> {
        let named = chain.iter().filter_map(|m| self.associations.defaults.get(m)).flatten();
        named.filter_map(|id| self.by_id(id)).next().or_else(|| self.recommended(chain).first().copied())
    }

    fn set_default(&mut self, env: &XdgEnv, mime: &str, id: &str) -> std::io::Result<()> {
        set_default(&env.user_mimeapps(), mime, id)?;
        let mut files = env.mimeapp_files();
        files.extend(env.app_data_dirs().into_iter().map(|d| d.join("applications").join("defaults.list")));
        self.associations = Associations::read(&files);
        Ok(())
    }

    fn icon_path(&self, env: &XdgEnv, app: &App) -> Option<PathBuf> {
        let icon = app.icon.trim();
        if icon.is_empty() {
            return None;
        }
        let p = Path::new(icon);
        if p.is_absolute() && p.exists() {
            return Some(p.to_owned());
        }
        let names = [format!("{icon}.png"), format!("{icon}.svg"), format!("{icon}.xpm")];
        let dirs = [
            env.data_home().join("icons"),
            env.home.join(".icons"),
            PathBuf::from("/usr/local/share/icons"),
            PathBuf::from("/usr/share/icons"),
            env.data_home().join("pixmaps"),
            PathBuf::from("/usr/share/pixmaps"),
        ];
        for dir in &dirs {
            for name in &names {
                let direct = dir.join(name);
                if direct.is_file() {
                    return Some(direct);
                }
            }
            let mut found = Vec::new();
            find_icons(dir, &names, 0, &mut found);
            found.sort();
            if let Some(p) = found.into_iter().next() {
                return Some(p);
            }
        }
        None
    }

    fn open_with_apps(&self, env: &XdgEnv, path: &Path, icons: bool) -> Vec<OpenWithApp> {
        let chain = mime_chain(env, path);
        let default = self.default_for(&chain).map(|a| a.id.clone());
        let mut out = Vec::new();
        for app in self.recommended(&chain) {
            if out.iter().any(|a: &OpenWithApp| a.id == app.id) {
                continue;
            }
            let icon = if icons {
                self.icon_path(env, app).or_else(|| {
                    let argv = expand_exec(app, &[])?;
                    let program = argv.first()?;
                    let p = Path::new(program);
                    if p.is_absolute() {
                        p.exists().then(|| p.to_owned())
                    } else {
                        env.find_program(&p.to_string_lossy())
                    }
                })
            } else {
                None
            };
            out.push(OpenWithApp {
                name: app.name.clone(),
                id: app.id.clone(),
                icon,
                default: default.as_deref() == Some(app.id.as_str()),
            });
        }
        if let Some(pos) = out.iter().position(|a| a.default) {
            let d = out.remove(pos);
            out.insert(0, d);
        } else if let Some(first) = out.first_mut() {
            first.default = true;
        }
        out
    }

    fn launch(&self, env: &XdgEnv, id: &str, paths: &[PathBuf]) -> Result<(), String> {
        let app = self.by_id(id).ok_or_else(|| "La aplicación ya no está registrada para este tipo.".to_string())?;
        if paths.is_empty() {
            return Err("No hay archivos que abrir.".into());
        }
        let multiple = app_takes_many(app);
        let groups: Vec<&[PathBuf]> = if multiple { vec![paths] } else { paths.chunks(1).collect() };
        let dir = app.working_dir.clone().unwrap_or_else(|| env.home.clone());
        for group in groups {
            let Some(own) = expand_exec(app, group) else { return Err(format!("No se entiende la orden de la aplicación: {}", app.exec)) };
            let mut argv: Vec<OsString> = Vec::new();
            if app.terminal {
                argv.push(OsString::from("xdg-terminal-exec"));
            }
            argv.extend(own);
            spawn_argv(&argv, &dir)?;
        }
        Ok(())
    }
}

static SYSTEM_APPS: OnceLock<Apps> = OnceLock::new();

fn system_apps() -> Option<(&'static XdgEnv, &'static Apps)> {
    static ENV: OnceLock<Option<XdgEnv>> = OnceLock::new();
    let env = ENV.get_or_init(XdgEnv::from_process).as_ref()?;
    // El idioma se elige antes de usar las aplicaciones; la caché se llena la primera vez.
    let lang = std::env::var("LANGUAGE")
        .ok()
        .and_then(|s| s.split(':').next().map(str::to_owned))
        .or_else(|| std::env::var("LC_ALL").ok())
        .or_else(|| std::env::var("LC_MESSAGES").ok())
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default();
    let lang = lang.split('.').next().unwrap_or_default().to_owned();
    let apps = SYSTEM_APPS.get_or_init(|| Apps::load(env, &lang));
    Some((env, apps))
}

fn xdg_mime(env: &XdgEnv, path: &Path) -> Option<String> {
    let mut cmd = Command::new("xdg-mime");
    cmd.arg("query").arg("filetype").arg(path);
    cmd.env("LC_ALL", "C").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    if let Some(path_env) = &env.path {
        cmd.env("PATH", path_env);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let mime = text.trim();
    mime.contains('/').then(|| mime.to_string())
}

fn builtin_mime(name: &str) -> String {
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mime = match ext.as_str() {
        "txt" | "text" | "md" | "log" | "csv" | "tsv" => "text/plain",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" => "application/javascript",
        "json" => "application/json",
        "xml" => "application/xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "tar" => "application/x-tar",
        "gz" => "application/gzip",
        "7z" => "application/x-7z-compressed",
        "rar" => "application/vnd.rar",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/vnd.microsoft.icon",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" | "oga" => "audio/ogg",
        "wav" => "audio/x-wav",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        "sh" => "application/x-shellscript",
        "py" => "text/x-python",
        "rs" => "text/rust",
        "c" => "text/x-csrc",
        "h" => "text/x-chdr",
        "cpp" | "cc" | "cxx" => "text/x-c++src",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" | "pps" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "ppsx" => "application/vnd.openxmlformats-officedocument.presentationml.slideshow",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "odp" => "application/vnd.oasis.opendocument.presentation",
        "epub" => "application/epub+zip",
        _ => "",
    };
    if mime.is_empty() { "application/octet-stream".into() } else { mime.into() }
}

fn find_icons(dir: &Path, names: &[String], depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        // read_dir ya trae el tipo de la mayoría de entradas. Solo hay que seguir los enlaces.
        let is_dir = depth < 3 && e.file_type().is_ok_and(|t| t.is_dir() || (t.is_symlink() && e.path().is_dir()));
        if is_dir {
            find_icons(&e.path(), names, depth + 1, out);
        } else {
            let name = e.file_name();
            if names.iter().any(|want| name == want.as_str()) {
                out.push(e.path());
            }
        }
    }
}

fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0usize, 0usize);
    let (mut star, mut mark) = (usize::MAX, 0usize);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ni;
            pi += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn mime_from_globs(env: &XdgEnv, path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy();
    let mut best: Option<(i32, String)> = None;
    for dir in env.data_dirs().into_iter().map(|d| d.join("mime")) {
        let Ok(text) = std::fs::read_to_string(dir.join("globs2")) else { continue };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.splitn(3, ':');
            let (Some(weight), Some(mime), Some(glob)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let weight: i32 = weight.parse().unwrap_or(0);
            let glob = glob.split(':').next().unwrap_or(glob);
            if glob_match(glob, &name) && best.as_ref().is_none_or(|(w, _)| weight > *w) {
                best = Some((weight, mime.to_string()));
            }
        }
        if best.as_ref().is_some_and(|(w, _)| *w >= 80) {
            break;
        }
    }
    best.map(|(_, m)| m)
}

fn file_mime(env: &XdgEnv, path: &Path) -> String {
    if path.is_dir() {
        return "inode/directory".into();
    }
    xdg_mime(env, path)
        .or_else(|| mime_from_globs(env, path))
        .unwrap_or_else(|| builtin_mime(&path.to_string_lossy()))
}

fn mime_chain(env: &XdgEnv, path: &Path) -> Vec<String> {
    let start = file_mime(env, path);
    let mut aliases: HashMap<String, String> = HashMap::new();
    let mut parents: HashMap<String, Vec<String>> = HashMap::new();
    for dir in env.data_dirs().into_iter().map(|d| d.join("mime")) {
        if let Ok(text) = std::fs::read_to_string(dir.join("aliases")) {
            for line in text.lines() {
                let mut it = line.split_whitespace();
                if let (Some(alias), Some(mime)) = (it.next(), it.next()) {
                    aliases.entry(alias.to_string()).or_insert_with(|| mime.to_string());
                }
            }
        }
        if let Ok(text) = std::fs::read_to_string(dir.join("subclasses")) {
            for line in text.lines() {
                let mut it = line.split_whitespace();
                if let (Some(child), Some(parent)) = (it.next(), it.next()) {
                    parents.entry(child.to_string()).or_default().push(parent.to_string());
                }
            }
        }
    }
    let mut chain = vec![start.clone()];
    let mut seen: HashSet<String> = HashSet::new();
    let mut i = 0;
    while i < chain.len() {
        let mime = chain[i].clone();
        i += 1;
        if !seen.insert(mime.clone()) {
            continue;
        }
        if let Some(parent) = aliases.get(&mime) {
            if !chain.contains(parent) {
                chain.push(parent.clone());
            }
        }
        if let Some(ps) = parents.get(&mime) {
            for p in ps {
                if !chain.contains(p) {
                    chain.push(p.clone());
                }
            }
        }
    }
    chain
}

pub(crate) fn open_with_apps(path: &Path, icons: bool) -> Vec<OpenWithApp> {
    let Some((env, apps)) = system_apps() else { return Vec::new() };
    apps.open_with_apps(env, path, icons)
}

pub(crate) fn open_with_app(paths: &[PathBuf], id: &str) -> Result<(), String> {
    let Some((env, apps)) = system_apps() else { return Err("No se encuentra el entorno de escritorio.".into()) };
    apps.launch(env, id, paths)
}

pub(crate) fn set_default_for_path(path: &Path, id: &str) -> Result<(), String> {
    let Some((env, _)) = system_apps() else { return Err("No se encuentra el entorno de escritorio.".into()) };
    let mime = file_mime(env, path);
    // Se carga de nuevo para respetar cambios hechos por otros programas desde el arranque.
    let mut fresh = Apps::load(env, "");
    fresh.set_default(env, &mime, id).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Exec

#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    Text(String),
    Code(char),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Arg {
    pieces: Vec<Piece>,
    quoted: bool,
}

impl Arg {
    fn text(&mut self, c: char) {
        match self.pieces.last_mut() {
            Some(Piece::Text(t)) => t.push(c),
            _ => self.pieces.push(Piece::Text(c.to_string())),
        }
    }

    fn is_list(&self) -> bool {
        matches!(self.pieces[..], [Piece::Code('F' | 'U')])
    }

    fn names_files(&self) -> bool {
        self.pieces.iter().any(|p| matches!(p, Piece::Code('f' | 'F' | 'u' | 'U')))
    }
}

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

fn app_takes_many(app: &App) -> bool {
    parse_exec(&app.exec).is_some_and(|args| args.iter().any(Arg::is_list))
}

fn file_url(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut url = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/!$&'()*+,=:@".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

fn expand_exec(app: &App, files: &[PathBuf]) -> Option<Vec<OsString>> {
    let args = parse_exec(&app.exec)?;
    let names_files = args.iter().any(Arg::names_files);
    let mut argv: Vec<OsString> = Vec::new();
    for arg in &args {
        match arg.pieces[..] {
            [Piece::Code('F')] => argv.extend(files.iter().map(|p| p.clone().into_os_string())),
            [Piece::Code('U')] => argv.extend(files.iter().map(|p| OsString::from(file_url(p)))),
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
                        Piece::Code('f' | 'F') => {
                            if let Some(first) = files.first() {
                                text.push(first.as_os_str());
                            }
                        }
                        Piece::Code('u' | 'U') => {
                            if let Some(first) = files.first() {
                                text.push(file_url(first));
                            }
                        }
                        Piece::Code('i') => text.push(&app.icon),
                        Piece::Code('c') => text.push(&app.name),
                        Piece::Code('k') => text.push(&app.id),
                        Piece::Code(_) => {}
                    }
                }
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

fn spawn_argv(argv: &[OsString], dir: &Path) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let (program, args) = argv.split_first().ok_or_else(|| "No se entiende la aplicación.".to_string())?;
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if dir.is_dir() {
        command.current_dir(dir);
    }
    command.process_group(0);
    let mut child = command.spawn().map_err(|e| format!("{}: {e}", Path::new(program).display()))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

// ---------------------------------------------------------------------------
// mimeapps.list

fn with_default(text: &str, mime: &str, id: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_defaults = false;
    let mut done = false;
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
                out.push("[Default Applications]".into());
                out.push(line);
            }
        }
    }
    out.join("\n") + "\n"
}

/// Lo contrario de `with_default`: quita `id` y deja las que hubiera detrás.
fn without_default(text: &str, mime: &str, id: &str) -> String {
    let mut in_defaults = false;
    let mut out = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_defaults = t == "[Default Applications]";
        } else if let Some((key, ids)) = t.split_once('=').filter(|(k, _)| in_defaults && k.trim() == mime) {
            let left: Vec<String> = list(ids).into_iter().filter(|other| other != id).collect();
            if !left.is_empty() {
                out.push_str(&format!("{}={};\n", key.trim(), left.join(";")));
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn set_default(file: &Path, mime: &str, id: &str) -> std::io::Result<()> {
    if mime.is_empty() || id.is_empty() || [mime, id].iter().any(|s| s.contains(['\n', '\r', '=', ';', '['])) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a type and an application id"));
    }
    change_list(file, |text| with_default(text, mime, id))
}

/// Cambia un `mimeapps.list` de una vez, aunque sea un enlace.
fn change_list(file: &Path, change: impl FnOnce(&str) -> String) -> std::io::Result<()> {
    let bad = |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidInput, what.to_string());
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
    std::fs::write(&temp, change(&before))?;
    std::fs::rename(&temp, &target).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

fn run_chooser(apps: &[OpenWithApp], title: &str) -> Option<String> {
    if let Some(zenity) = which("zenity") {
        let mut cmd = Command::new(zenity);
        cmd.args(["--list", "--title", title, "--column", "id", "--column", title, "--hide-column", "1", "--print-column", "1"]);
        for app in apps {
            cmd.arg(&app.id).arg(&app.name);
        }
        if let Ok(out) = cmd.stdin(Stdio::null()).stderr(Stdio::null()).output() {
            if out.status.success() {
                let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if apps.iter().any(|a| a.id == id) {
                    return Some(id);
                }
            } else {
                return None;
            }
        }
    }
    if let Some(kdialog) = which("kdialog") {
        let mut cmd = Command::new(kdialog);
        cmd.args(["--title", title, "--menu", title]);
        for app in apps {
            cmd.arg(&app.id).arg(&app.name);
        }
        if let Ok(out) = cmd.stdin(Stdio::null()).stderr(Stdio::null()).output() {
            if out.status.success() {
                let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if apps.iter().any(|a| a.id == id) {
                    return Some(id);
                }
            } else {
                return None;
            }
        }
    }
    None
}

fn which(program: &str) -> Option<PathBuf> {
    let env = XdgEnv::from_process()?;
    env.find_program(program)
}

pub(crate) fn open_with_dialog(path: &Path, change: bool, done: impl FnOnce() + Send + 'static) {
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        let apps = open_with_apps(&path, false);
        if apps.is_empty() {
            if !change {
                let _ = crate::open_path(&path);
            }
            done();
            return;
        }
        if let Some(id) = run_chooser(&apps, "Abrir con") {
            if change {
                // Se fija el tipo de este archivo; si la aplicación elegida no es la
                // predeterminada del tipo, manda sobre este archivo.
                let _ = set_default_for_path(&path, &id);
            }
            let _ = open_with_app(&[path.clone()], &id);
        } else if !change {
            let _ = crate::open_path(&path);
        }
        done();
    });
}

// ---------------------------------------------------------------------------
// Luna como explorador de archivos predeterminado

const LUNA: &str = "luna.desktop";
const FOLDER: &str = "inode/directory";
/// El lanzador que pone la instalación, con `Exec=luna`.
const LAUNCHER: &str = include_str!("../../../packaging/linux/luna.desktop");
const ICON: &[u8] = include_bytes!("../../luna-ui/assets/luna-256.png");
/// Lo que lleva un archivo que ha escrito Luna para este usuario: solo esos se quitan.
const OWN: &str = "X-Luna-Own=true";

/// Un programa en `Exec`: entre comillas y sin que nada de su ruta signifique otra cosa.
fn exec_word(program: &Path) -> String {
    let mut out = String::from("\"");
    for c in program.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' => out.extend(['\\', '\\', c]),
            '\\' => out.push_str("\\\\\\\\"),
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn launcher_for(exe: &Path) -> String {
    let exe = exec_word(exe);
    let own = format!("[Desktop Entry]\n{OWN}");
    LAUNCHER.replacen("[Desktop Entry]", &own, 1).lines().map(|l| match l.strip_prefix("Exec=luna") {
        Some(rest) => format!("Exec={exe}{rest}\n"),
        None => format!("{l}\n"),
    }).collect()
}

/// La orden del servicio, que el bus lee como un intérprete.
fn service_for(exe: &Path) -> String {
    let exe = exe.to_string_lossy().replace('\'', r"'\''").replace('\\', r"\\");
    format!("# {OWN}\n[D-BUS Service]\nName={}\nExec='{exe}' {}\n", crate::file_manager1::NAME, crate::default_manager::SERVICE)
}

fn is_own(file: &Path) -> bool {
    std::fs::read_to_string(file).is_ok_and(|t| t.lines().any(|l| l.trim_start_matches("# ") == OWN))
}

/// El programa que abre un `.desktop`.
fn launches(env: &XdgEnv, file: &Path) -> Option<PathBuf> {
    let entry = parse_desktop(&std::fs::read_to_string(file).ok()?, "")?;
    let app = App { exec: entry.exec, ..Default::default() };
    let program = PathBuf::from(expand_exec(&app, &[])?.into_iter().next()?);
    let program = if program.is_absolute() { program } else { env.find_program(&program.to_string_lossy())? };
    Some(std::fs::canonicalize(&program).unwrap_or(program))
}

impl XdgEnv {
    /// Donde puede estar el `.desktop` de una aplicación, por orden.
    fn launchers<'a>(&self, id: &'a str) -> impl Iterator<Item = PathBuf> + use<'a> {
        self.app_data_dirs().into_iter().map(move |d| d.join("applications").join(id)).filter(|p| p.is_file())
    }

    /// Los archivos del usuario que mandan en con qué se abren las carpetas.
    fn folder_lists(&self) -> Vec<PathBuf> {
        let config = self.config_home();
        let by_desktop = self.desktops().into_iter().map(|d| config.join(format!("{}-mimeapps.list", d.to_lowercase())));
        by_desktop.filter(|f| Associations::read(std::slice::from_ref(f)).defaults.contains_key(FOLDER)).chain([self.user_mimeapps()]).collect()
    }

    fn installed(&self, exe: &Path) -> bool {
        let own = self.data_home();
        self.launchers(LUNA).filter(|f| !f.starts_with(&own)).any(|f| launches(self, &f).as_deref() == Some(exe))
    }

    fn default_manager(&self, exe: &Path) -> crate::default_manager::DefaultManager {
        let lists = Associations::read(&self.mimeapp_files());
        let first = lists.defaults.get(FOLDER).and_then(|ids| ids.iter().find(|id| self.launchers(id).next().is_some()));
        let opens = first.filter(|id| *id == LUNA).and_then(|id| launches(self, &self.launchers(id).next()?));
        crate::default_manager::DefaultManager {
            folders: opens.as_deref() == Some(exe),
            win_e: false,
            other: opens.filter(|p| p != exe && p.is_file()),
            installed: self.installed(exe),
        }
    }

    fn set_default_manager(&self, exe: &Path, on: bool) -> std::io::Result<()> {
        let data = self.data_home();
        let launcher = data.join("applications").join(LUNA);
        let icon = data.join("icons/hicolor/256x256/apps/luna.png");
        let service = data.join("dbus-1/services").join(format!("{}.service", crate::file_manager1::NAME));
        let write = |file: &Path, what: &[u8]| {
            std::fs::create_dir_all(file.parent().unwrap_or(&data))?;
            std::fs::write(file, what)
        };
        let mine = is_own(&launcher);
        if on {
            if self.installed(exe) {
                // Basta con el lanzador de todos: el de una copia suelta lo taparía.
                if mine {
                    let _ = (std::fs::remove_file(&launcher), std::fs::remove_file(&icon));
                }
            } else if mine || !launcher.exists() {
                write(&icon, ICON)?;
                write(&launcher, launcher_for(exe).as_bytes())?;
            }
            // Uno que haya puesto el usuario se respeta.
            if is_own(&service) || !service.exists() {
                write(&service, service_for(exe).as_bytes())?;
            }
            for file in self.folder_lists() {
                set_default(&file, FOLDER, LUNA)?;
            }
            return Ok(());
        }
        for file in self.folder_lists().iter().filter(|f| f.is_file()) {
            change_list(file, |text| without_default(text, FOLDER, LUNA))?;
        }
        if is_own(&service) {
            std::fs::remove_file(&service)?;
        }
        if mine {
            let _ = std::fs::remove_file(&icon);
            std::fs::remove_file(&launcher)?;
        }
        Ok(())
    }
}

fn own_exe() -> std::io::Result<PathBuf> {
    std::fs::canonicalize(std::env::current_exe()?)
}

pub(crate) fn default_manager() -> crate::default_manager::DefaultManager {
    XdgEnv::from_process().zip(own_exe().ok()).map(|(env, exe)| env.default_manager(&exe)).unwrap_or_default()
}

pub(crate) fn set_default_manager(on: bool) -> Result<(), String> {
    let env = XdgEnv::from_process().ok_or("No se encuentra el entorno de escritorio.")?;
    own_exe().and_then(|exe| env.set_default_manager(&exe, on)).map_err(|e| crate::io_error_text(&e))?;
    crate::file_manager1::reload();
    if let Some(tool) = env.find_program("update-desktop-database") {
        let _ = Command::new(tool).arg("-q").arg(env.data_home().join("applications")).stdin(Stdio::null()).status();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temp(tag: &str) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("luna-apps-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Se ejecuta lo que tiene el permiso y se puede ejecutar; lo demás se abre con su aplicación.
    #[test]
    fn lo_que_se_ejecuta_al_abrirlo() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("ejecutar");
        let elf = |kind: u8| [b"\x7fELF".as_slice(), &[0; 12], &[kind, 0]].concat();
        let all: [(&str, Vec<u8>, Option<Program>); 9] = [
            ("guion.sh", b"#!/bin/sh\n".to_vec(), Some(Program::Script(None))),
            ("sin-extension", b"#!/usr/bin/env python3\n".to_vec(), Some(Program::Script(None))),
            ("notas.txt", b"#!/bin/sh\n".to_vec(), Some(Program::Script(None))),
            ("sin-cabecera.sh", b"echo hola\n".to_vec(), Some(Program::Script(Some("sh")))),
            ("programa", elf(3), Some(Program::Binary)),
            ("libcosas.so.1", elf(3), None),
            ("cosas.o", elf(1), None),
            ("foto.jpg", b"\xff\xd8\xff".to_vec(), None),
            ("LEEME.md", b"> una cita\n".to_vec(), None),
        ];
        for (name, bytes, want) in all {
            let f = d.join(name);
            std::fs::write(&f, bytes).unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(program_of(&f), None, "{name} sin permiso");
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert_eq!(program_of(&f), want, "{name}");
        }
        assert_eq!(program_of(&d), None, "una carpeta");
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Un guion corre en su carpeta, con nombres raros, y al final se dice cómo ha acabado.
    #[test]
    fn un_guion_en_el_terminal() {
        let d = temp("guion").join("a $b 'c'");
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("-mi guion;.sh");
        std::fs::write(&f, "pwd\nexit 3\n").unwrap();
        let argv = script_argv(&f, Some("sh"), "Listo %s");
        let out = Command::new(&argv[0]).args(&argv[1..]).stdin(Stdio::null()).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), format!("{}\n\n[3] Listo %s ", d.display()));
        std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
    }

    #[test]
    fn exec_se_respeta_sin_shell() {
        let app = App {
            id: "editor.desktop".into(),
            name: "Editor".into(),
            exec: r#"editor --name "%c" %F"#.into(),
            ..Default::default()
        };
        let files = vec![PathBuf::from("/tmp/a b;rm -rf ñ.txt"), PathBuf::from("/tmp/b")];
        let argv = expand_exec(&app, &files).unwrap();
        let got: Vec<String> = argv.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(got, ["editor", "--name", "Editor", "/tmp/a b;rm -rf ñ.txt", "/tmp/b"]);
        let one = App { exec: "ver --icon %i %u".into(), icon: "x".into(), ..Default::default() };
        let got: Vec<String> = expand_exec(&one, &[PathBuf::from("/tmp/a b")]).unwrap().iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(got, ["ver", "--icon", "--icon", "x", "file:///tmp/a%20b"]);
        assert!(parse_exec("\"sin cerrar").is_none());
    }

    #[test]
    fn desktop_lee_idioma_y_asociaciones() {
        let entry = parse_desktop("[Desktop Entry]\nType=Application\nName=Editor\nName[es]=Editor ES\nName[es_ES]=Editor ES_ES\nExec=ed %f\nMimeType=text/plain;\n", "es_ES")
            .unwrap();
        assert_eq!(entry.name, "Editor ES_ES");
        let entry = parse_desktop("[Desktop Entry]\nType=Application\nName=Editor\nName[es]=Editor ES\nExec=ed\n", "es_ES").unwrap();
        assert_eq!(entry.name, "Editor ES");
        let assoc = with_default("[Default Applications]\ntext/plain=old.desktop;\n", "text/plain", "new.desktop");
        assert!(assoc.contains("text/plain=new.desktop;old.desktop;\n"), "{assoc}");
    }

    #[test]
    fn carga_aplicaciones_y_prefiere_la_predeterminada() {
        let root = temp("load");
        let home = root.join("home");
        let data = root.join("data");
        let config = root.join("config");
        let apps_dir = data.join("applications");
        std::fs::create_dir_all(&apps_dir).unwrap();
        std::fs::write(apps_dir.join("a.desktop"), "[Desktop Entry]\nType=Application\nName=Alfa\nExec=alfa %F\nMimeType=text/plain;\nIcon=/no/existe/icono.png\n").unwrap();
        std::fs::write(apps_dir.join("b.desktop"), "[Desktop Entry]\nType=Application\nName=Beta\nExec=beta %u\nMimeType=text/plain;\n").unwrap();
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(config.join("mimeapps.list"), "[Default Applications]\ntext/plain=b.desktop;\n").unwrap();
        let env = XdgEnv {
            home: home.clone(),
            data_home: Some(data.clone()),
            data_dirs: Some(OsString::from(root.join("none").as_os_str())),
            config_home: Some(config.clone()),
            config_dirs: Some(OsString::from(root.join("none2").as_os_str())),
            path: Some(OsString::from("/bin:/usr/bin")),
            ..Default::default()
        };
        let apps = Apps::load(&env, "es");
        let file = root.join("nota.txt");
        std::fs::write(&file, "hola").unwrap();
        let got = apps.open_with_apps(&env, &file, true);
        assert_eq!(got.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["b.desktop", "a.desktop"]);
        assert!(got[0].default && !got[1].default);
        let app = apps.by_id("a.desktop").unwrap();
        assert_eq!(expand_exec(app, &[file.clone()]).unwrap().len(), 2);
        // Un glob de mime propio.
        let mime_dir = data.join("mime");
        std::fs::create_dir_all(&mime_dir).unwrap();
        std::fs::write(mime_dir.join("globs2"), "55:text/x-luna:*.luna\n").unwrap();
        assert_eq!(mime_from_globs(&env, Path::new("/tmp/a.luna")).as_deref(), Some("text/x-luna"));
        assert!(glob_match("*.luna", "a.luna"));
        assert!(!glob_match("*.luna", "a.txt"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn cadenas_de_tipos() {
        let root = temp("mime");
        let data = root.join("data");
        let mime = data.join("mime");
        std::fs::create_dir_all(&mime).unwrap();
        std::fs::write(mime.join("aliases"), "text/x-uno text/plain\n").unwrap();
        std::fs::write(mime.join("subclasses"), "application/x-uno text/plain\n").unwrap();
        let env = XdgEnv { home: root.clone(), data_home: Some(data), data_dirs: Some(OsString::from(root.join("none").as_os_str())), path: Some(OsString::from("/luna/sin-xdg-mime")), ..Default::default() };
        let f = root.join("a.uno");
        std::fs::write(&f, "x").unwrap();
        std::fs::write(mime.join("globs2"), "50:application/x-uno:*.uno\n").unwrap();
        let chain = mime_chain(&env, &f);
        assert!(chain.starts_with(&["application/x-uno".to_string()]));
        assert!(chain.contains(&"text/plain".to_string()));
        let _ = std::fs::remove_dir_all(root);
    }

    /// Un escritorio de mentira con Nautilus puesto para las carpetas.
    fn desk(name: &str) -> (PathBuf, XdgEnv, PathBuf) {
        let root = temp(name);
        let (data, config, system) = (root.join("data"), root.join("config"), root.join("usr"));
        std::fs::create_dir_all(system.join("applications")).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(system.join("applications/nautilus.desktop"), "[Desktop Entry]\nType=Application\nName=Archivos\nExec=nautilus %U\nMimeType=inode/directory;\n").unwrap();
        // Una ruta con todo lo que `Exec` entiende de otra manera.
        let bin = root.join("con espacios $y 100% \"raro\"");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("luna");
        std::fs::write(&exe, "").unwrap();
        std::fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let env = XdgEnv {
            home: root.join("home"),
            data_home: Some(data),
            data_dirs: Some(system.into_os_string()),
            config_home: Some(config),
            config_dirs: Some(root.join("none").into_os_string()),
            current_desktop: Some("Prueba".into()),
            path: Some(OsString::from("/luna/nada")),
            flatpak_system: None,
        };
        (root, env, std::fs::canonicalize(exe).unwrap())
    }

    #[test]
    fn predeterminada_y_como_estaba() {
        let (root, env, exe) = desk("manager");
        let list = env.user_mimeapps();
        let before = "[Default Applications]\ntext/plain=ed.desktop;\ninode/directory=nautilus.desktop;\n";
        std::fs::write(&list, before).unwrap();
        assert_eq!(env.default_manager(&exe), Default::default());
        for _ in 0..2 {
            env.set_default_manager(&exe, true).unwrap();
            let now = env.default_manager(&exe);
            assert!(now.folders && !now.installed && now.other.is_none(), "{now:?}");
            assert!(std::fs::read_to_string(&list).unwrap().contains("inode/directory=luna.desktop;nautilus.desktop;"));
        }
        // Se abre con esa ruta tal cual, y sin perder la carpeta.
        let text = std::fs::read_to_string(env.data_home().join("applications/luna.desktop")).unwrap();
        let app = App { exec: parse_desktop(&text, "").unwrap().exec, ..Default::default() };
        assert_eq!(expand_exec(&app, &[PathBuf::from("/a b")]).unwrap(), [exe.clone().into_os_string(), "file:///a%20b".into()]);
        assert!(text.contains("--new-window") && !text.contains("Exec=luna"));
        // Para otra copia, manda esta.
        assert_eq!(env.default_manager(Path::new("/opt/luna")).other, Some(exe.clone()));
        env.set_default_manager(&exe, false).unwrap();
        assert_eq!(std::fs::read_to_string(&list).unwrap(), before);
        assert_eq!(env.default_manager(&exe), Default::default());
        let left: Vec<_> = ["applications", "dbus-1/services", "icons/hicolor/256x256/apps"].iter().flat_map(|d| std::fs::read_dir(env.data_home().join(d)).unwrap()).collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn predeterminada_ya_instalada() {
        let (root, env, exe) = desk("installed");
        env.set_default_manager(&exe, true).unwrap();
        // Se instala después: el lanzador de todos sustituye al que se había puesto.
        std::fs::write(root.join("usr/applications/luna.desktop"), launcher_for(&exe).replace(OWN, "")).unwrap();
        // El de ese escritorio manda sobre el general.
        std::fs::write(env.config_home().join("prueba-mimeapps.list"), "[Default Applications]\ninode/directory=nautilus.desktop\n").unwrap();
        assert!(!env.default_manager(&exe).folders);
        env.set_default_manager(&exe, true).unwrap();
        let now = env.default_manager(&exe);
        assert!(now.folders && now.installed);
        assert!(!env.data_home().join("applications/luna.desktop").exists());
        // Un servicio que no es de Luna no se toca.
        let service = env.data_home().join("dbus-1/services/org.freedesktop.FileManager1.service");
        assert!(is_own(&service));
        std::fs::write(&service, "[D-BUS Service]\nExec=otro\n").unwrap();
        env.set_default_manager(&exe, true).unwrap();
        env.set_default_manager(&exe, false).unwrap();
        assert!(std::fs::read_to_string(&service).unwrap().contains("otro"));
        assert!(root.join("usr/applications/luna.desktop").exists() && !env.default_manager(&exe).folders);
        let _ = std::fs::remove_dir_all(root);
    }
}
