//! What changes between operating systems (ARQ-02): the rest of Luna asks
//! here and never looks at the system itself.
//!
//! For now the three systems share one implementation, built on crates that
//! already cover Linux, Windows and macOS. Each function is the seam where a
//! system-specific one goes when Luna needs more than the crate gives.

pub mod admin;
pub mod apps;
pub mod chooser;
#[cfg(all(target_os = "linux", feature = "chooser"))]
pub mod chooser_bus;
pub mod clipboard;
pub mod devices;
pub mod perms;
pub mod private;
pub mod pty;
pub mod remote;
pub mod run;
pub mod trashbin;
pub mod watch;
pub mod workspaces;

use std::path::{Path, PathBuf};

/// A folder the sidebar offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The Spanish name; the interface translates it.
    pub name: &'static str,
    pub kind: PlaceKind,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Home,
    Desktop,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
    Computer,
}

pub fn home() -> Option<PathBuf> {
    dirs::home_dir()
}

/// The user's folders that exist, in the sidebar's order, and the root of the system.
pub fn places() -> Vec<Place> {
    // Where the system names no folder, the usual one in the home (what Qt does too).
    let usual = |found: Option<PathBuf>, name: &str| found.or_else(|| dirs::home_dir().map(|h| h.join(name)));
    let candidates: [(&'static str, PlaceKind, Option<PathBuf>); 7] = [
        ("Carpeta personal", PlaceKind::Home, dirs::home_dir()),
        ("Escritorio", PlaceKind::Desktop, usual(dirs::desktop_dir(), "Desktop")),
        ("Documentos", PlaceKind::Documents, usual(dirs::document_dir(), "Documents")),
        ("Descargas", PlaceKind::Downloads, usual(dirs::download_dir(), "Downloads")),
        ("Música", PlaceKind::Music, usual(dirs::audio_dir(), "Music")),
        ("Imágenes", PlaceKind::Pictures, usual(dirs::picture_dir(), "Pictures")),
        ("Vídeos", PlaceKind::Videos, usual(dirs::video_dir(), "Videos")),
    ];
    let mut out: Vec<Place> = Vec::new();
    for (name, kind, path) in candidates {
        if let Some(path) = path.filter(|p| p.is_dir()) {
            if !out.iter().any(|p| p.path == path) {
                out.push(Place { name, kind, path });
            }
        }
    }
    out.push(Place {
        name: "Equipo",
        kind: PlaceKind::Computer,
        path: root(),
    });
    out
}

/// Where «up» ends: `/`, or the drive Luna was started from on Windows
/// (the list of drives, WIN32-02, is not there yet).
pub fn root() -> PathBuf {
    let here = std::env::current_dir().unwrap_or_default();
    here.ancestors()
        .last()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_owned)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// A mounted volume, for the Devices section of the sidebar.
#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub name: String,
    pub mount: PathBuf,
    /// What is mounted there (`/dev/sdb1`): what unmounting asks for
    /// (SID-24). Empty where the system does not say.
    pub device: String,
    pub total: u64,
    /// What the user can still write.
    pub available: u64,
    pub removable: bool,
}

impl Disk {
    /// How full it is, 0 to 1 (SID-10).
    pub fn usage(&self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        1.0 - self.available as f32 / self.total as f32
    }
}

/// The volumes worth showing: the system's own first, then what is mounted
/// where removable media go (SID-08). On Windows and macOS, every volume.
pub fn disks() -> Vec<Disk> {
    let list = sysinfo::Disks::new_with_refreshed_list();
    let mut out: Vec<Disk> = Vec::new();
    for d in list.list() {
        let mount = d.mount_point().to_owned();
        let is_root = mount.parent().is_none();
        let shown = if cfg!(target_os = "linux") {
            is_root || ["/run/media", "/media", "/mnt"].iter().any(|p| mount.starts_with(p))
        } else if cfg!(target_os = "macos") {
            is_root || mount.starts_with("/Volumes")
        } else {
            true
        };
        if !shown || d.total_space() == 0 || out.iter().any(|o| o.mount == mount) {
            continue;
        }
        let name = match mount.file_name() {
            // SID-08: the volume's label, or the name of its folder.
            Some(n) if !is_root => volume_label(d.name()).unwrap_or_else(|| n.to_string_lossy().into_owned()),
            _ if cfg!(windows) => mount.to_string_lossy().trim_end_matches('\\').to_string(),
            _ => String::new(), // the system's own: the interface names it
        };
        out.push(Disk {
            name,
            mount,
            device: d.name().to_string_lossy().into_owned(),
            total: d.total_space(),
            available: d.available_space(),
            removable: d.is_removable(),
        });
    }
    out.sort_by_key(|d| (d.mount.parent().is_some(), d.mount.clone()));
    out
}

/// The label of the volume on `device`, as `/dev/disk/by-label` tells it.
#[cfg(target_os = "linux")]
fn volume_label(device: &std::ffi::OsStr) -> Option<String> {
    let device = std::fs::canonicalize(device).ok()?;
    for entry in std::fs::read_dir("/dev/disk/by-label").ok()?.flatten() {
        if std::fs::canonicalize(entry.path()).ok().as_ref() == Some(&device) {
            return Some(unescape_label(&entry.file_name().to_string_lossy()));
        }
    }
    None
}

#[cfg(not(target_os = "linux"))]
fn volume_label(_device: &std::ffi::OsStr) -> Option<String> {
    None
}

/// udev writes what is not plain in a label as `\x20`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn unescape_label(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1] == b'x' {
            if let Ok(v) = u8::from_str_radix(&s[i + 2..i + 4], 16) {
                out.push(v);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The icon theme the desktop uses (ICO-02): `icon-theme` of gsettings, else
/// `gtk-icon-theme-name` of GTK 3's settings. `None` where neither says.
pub fn desktop_icon_theme() -> Option<String> {
    if !cfg!(all(unix, not(target_os = "macos"))) {
        return None;
    }
    let from_gsettings = || {
        // THM-18: never wait for it more than a second and a half.
        let mut child = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "icon-theme"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok()?;
        let started = std::time::Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if started.elapsed() < std::time::Duration::from_millis(1500) => std::thread::sleep(std::time::Duration::from_millis(10)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        let out = child.wait_with_output().ok()?;
        let name = String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_string();
        Some(name).filter(|n| !n.is_empty())
    };
    let from_gtk = || {
        let text = std::fs::read_to_string(dirs::config_dir()?.join("gtk-3.0").join("settings.ini")).ok()?;
        gtk_icon_theme(&text)
    };
    from_gsettings().or_else(from_gtk)
}

/// THM-18: what `gsettings list-recursively org.gnome.desktop.interface`
/// says, waiting for it 1500 ms at most; empty without gsettings. Slow:
/// call it from a thread, never from the window's.
pub fn desktop_interface() -> String {
    if !cfg!(all(unix, not(target_os = "macos"))) {
        return String::new();
    }
    let Ok(mut child) = std::process::Command::new("gsettings")
        .args(["list-recursively", "org.gnome.desktop.interface"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return String::new();
    };
    // The output is read meanwhile, so that a full pipe cannot stop it.
    let mut out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(out) = out.as_mut() {
            let _ = std::io::Read::read_to_string(out, &mut text);
        }
        text
    });
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < std::time::Duration::from_millis(1500) => std::thread::sleep(std::time::Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
    reader.join().unwrap_or_default()
}

/// THM-21: Omarchy's `fontconfig/fonts.conf` and `omarchy/shell.toml` in
/// the user's configuration folder. `None` where there is none (Windows,
/// macOS).
pub fn omarchy_font_files() -> Option<(PathBuf, PathBuf)> {
    if !cfg!(all(unix, not(target_os = "macos"))) {
        return None;
    }
    let cfg = dirs::config_dir()?;
    Some((cfg.join("fontconfig").join("fonts.conf"), cfg.join("omarchy").join("shell.toml")))
}

fn gtk_icon_theme(settings_ini: &str) -> Option<String> {
    settings_ini
        .lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == "gtk-icon-theme-name")
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
        .filter(|v| !v.is_empty())
}

/// Free space where `path` lives: that of the volume with the longest mount
/// point that contains it.
pub fn free_space(path: &Path) -> Option<u64> {
    let list = sysinfo::Disks::new_with_refreshed_list();
    list.list()
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

/// The folder where trashed files are kept, where the system has one that
/// can be browsed (the freedesktop trash).
pub fn trash_folder() -> Option<PathBuf> {
    if cfg!(any(windows, target_os = "macos")) {
        return None;
    }
    Some(dirs::data_dir()?.join("Trash").join("files")).filter(|p| p.is_dir())
}

/// GTK's list of the files other programs opened (VIRT-10), which Luna
/// reads and never writes. `None` where the system keeps no such file:
/// on Windows the list is a folder of shortcuts, which is not read yet.
pub fn recent_xbel() -> Option<PathBuf> {
    if cfg!(any(windows, target_os = "macos")) {
        return None;
    }
    Some(dirs::data_dir()?.join("recently-used.xbel"))
}

/// The settings file of Luna 1.5.1, where it keeps its tags, starred items
/// and recent files (`[tags]`, `[starred]`, `[recent]`): what GEN-12 asks
/// the Rust version to share. See [`config_file`] for where the rest lives
/// meanwhile.
pub fn luna_1_config_file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("luna").join("luna.conf"))
}

/// The name of the user with that number, as the Owner column shows it.
#[cfg(unix)]
pub fn user_name(uid: u32) -> Option<String> {
    uzers::get_user_by_uid(uid).map(|u| u.name().to_string_lossy().into_owned())
}

#[cfg(not(unix))]
pub fn user_name(_uid: u32) -> Option<String> {
    None
}

/// A folder the user bookmarked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub label: String,
    pub path: PathBuf,
}

/// The bookmarks shared with the GTK file managers (SID-03): one `URI[ label]`
/// per line in `gtk-3.0/bookmarks`. Only local folders are read for now.
pub fn bookmarks() -> Vec<Bookmark> {
    bookmarks_file().map(|file| bookmarks_in(&file)).unwrap_or_default()
}

/// SID-03: `gtk-3.0/bookmarks` in the user's configuration folder.
pub fn bookmarks_file() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("gtk-3.0").join("bookmarks"))
}

/// SID-03, SID-04: a bookmark of a server, kept as its address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerBookmark {
    pub uri: String,
    /// Its label or, with none, the server and the path.
    pub label: String,
}

/// SID-03: the lines of the bookmarks file with an address that is not a
/// local folder (`sftp://`, `smb://`…), in their order.
pub fn server_bookmarks_in(file: &Path) -> Vec<ServerBookmark> {
    parse_server_bookmarks(&std::fs::read_to_string(file).unwrap_or_default())
}

/// The server bookmarks of the user's file.
pub fn server_bookmarks() -> Vec<ServerBookmark> {
    bookmarks_file().map(|file| server_bookmarks_in(&file)).unwrap_or_default()
}

fn parse_server_bookmarks(text: &str) -> Vec<ServerBookmark> {
    let mut out: Vec<ServerBookmark> = Vec::new();
    for line in text.lines() {
        let (uri, label) = match line.trim().split_once(' ') {
            Some((u, l)) => (u, l.trim()),
            None => (line.trim(), ""),
        };
        let Some((scheme, rest)) = uri.split_once("://") else {
            continue;
        };
        if scheme.eq_ignore_ascii_case("file") || out.iter().any(|b| b.uri == uri) {
            continue;
        }
        let label = if label.is_empty() {
            // Server + path, with no user nor password.
            let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
            let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
            let path = percent_decode(path.trim_end_matches('/'));
            if path.is_empty() {
                host.to_string()
            } else {
                format!("{host}/{path}")
            }
        } else {
            label.to_string()
        };
        out.push(ServerBookmark { uri: uri.to_string(), label });
    }
    out
}

/// The bookmarks of a given file (the tests use one of their own).
pub fn bookmarks_in(file: &Path) -> Vec<Bookmark> {
    parse_bookmarks(&std::fs::read_to_string(file).unwrap_or_default())
}

/// SID-05: writes the whole file again, `file://` URI and, when the label
/// is not just the folder's name, a space and the label. The folder is
/// made if it is missing. The lines that are not local folders (servers,
/// which Luna does not show yet) are kept after them, as they were.
pub fn save_bookmarks(file: &Path, list: &[Bookmark]) -> std::io::Result<()> {
    let old = std::fs::read_to_string(file).unwrap_or_default();
    let mut text = String::new();
    for b in list {
        text.push_str("file://");
        text.push_str(&percent_encode(&b.path.to_string_lossy()));
        let name = b.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !b.label.is_empty() && b.label != name {
            text.push(' ');
            text.push_str(&b.label);
        }
        text.push('\n');
    }
    for line in old.lines().filter(|l| !l.trim().is_empty() && !l.trim().starts_with("file://")) {
        text.push_str(line);
        text.push('\n');
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Whole or not at all: other programs read this file too. A link (a
    // file kept elsewhere, as home-manager does) is written where it points.
    let target = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let mut temp = target.clone().into_os_string();
    temp.push(format!(".luna-{}", std::process::id()));
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, &target).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

/// The other way from [`percent_decode`]: all but letters, digits and
/// `-_.~/` as `%XX`, as GTK writes a path in a URI.
fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn parse_bookmarks(text: &str) -> Vec<Bookmark> {
    let mut out: Vec<Bookmark> = Vec::new();
    for line in text.lines() {
        let (uri, label) = match line.trim().split_once(' ') {
            Some((u, l)) => (u, l.trim()),
            None => (line.trim(), ""),
        };
        let Some(rest) = uri.strip_prefix("file://") else {
            continue;
        };
        let path = PathBuf::from(percent_decode(rest));
        let label = if label.is_empty() {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned())
        } else {
            label.to_string()
        };
        if !out.iter().any(|b| b.path == path) {
            out.push(Bookmark { label, path });
        }
    }
    out
}

/// `%41` back to `A`. What is not a valid escape stays as it is.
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

/// The folders of the system's MIME database (MOD-16), the most important
/// first: `mime` in `XDG_DATA_HOME` and in each of `XDG_DATA_DIRS`, there or
/// not. Empty on Windows and macOS, which have no such database: there the
/// type of a file is what its extension says (`luna_core::kind`).
pub fn mime_dirs() -> Vec<PathBuf> {
    apps::XdgEnv::from_process().map(|env| env.mime_dirs()).unwrap_or_default()
}

/// Where Luna's settings live. While both versions coexist the Rust one keeps
/// its own folder, so it cannot damage the settings of the C++ one.
pub fn config_file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("luna-rs").join("luna.conf"))
}

/// The user's cache folder (`$XDG_CACHE_HOME`, `%LOCALAPPDATA%`, the
/// caches folder on macOS): where `luna/office` and `luna/members` go.
pub fn user_cache() -> Option<PathBuf> {
    dirs::cache_dir()
}

/// THB-09: the shared freedesktop thumbnail cache, `$XDG_CACHE_HOME/thumbnails`
/// (Nautilus uses it too). Windows and macOS have none: a folder of Luna's
/// own with the same layout.
pub fn thumbnail_cache() -> Option<PathBuf> {
    let cache = dirs::cache_dir()?;
    Some(if cfg!(any(windows, target_os = "macos")) {
        cache.join("luna").join("thumbnails")
    } else {
        cache.join("thumbnails")
    })
}

/// THB-05: the thread that calls it runs at niceness `n` (Linux). A
/// thread that is used again keeps it. Elsewhere it does nothing yet.
pub fn set_thread_niceness(n: i32) {
    #[cfg(target_os = "linux")]
    {
        let _ = rustix::process::setpriority_process(Some(rustix::thread::gettid()), n);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = n;
}

/// Opens a file with the application the system has for it. It does not wait.
pub fn open(path: &Path) -> Result<(), String> {
    open::that_detached(path).map_err(|e| e.to_string())
}

/// PRV-39: a link (a web address, `mailto:`, a file) with what the system
/// has for it. It does not wait.
pub fn open_uri(uri: &str) -> Result<(), String> {
    open::that_detached(uri).map_err(|e| e.to_string())
}

/// Sends items to the system's trash, where its own file manager also sees them.
pub fn trash(paths: &[PathBuf]) -> Result<(), String> {
    trash::delete_all(paths).map_err(|e| e.to_string())
}

/// DND-05: are both on the same disk? A drop moves there and copies to
/// another one.
pub fn same_disk(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!((std::fs::metadata(a), std::fs::metadata(b)), (Ok(a), Ok(b)) if a.dev() == b.dev())
    }
    #[cfg(not(unix))]
    {
        // The drive letter, or the share.
        let root = |p: &Path| {
            std::fs::canonicalize(p)
                .ok()
                .and_then(|p| p.components().next().map(|c| c.as_os_str().to_ascii_lowercase()))
        };
        matches!((root(a), root(b)), (Some(a), Some(b)) if a == b)
    }
}

/// Takes back out of the trash what was at each of `originals`, the last
/// one thrown if there are several; says which came back. Other disks'
/// trashes are looked at too.
#[cfg(any(windows, all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))))]
pub fn restore(originals: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    use trash::os_limited::{list, restore_all};
    let mut items = list().map_err(|e| e.to_string())?;
    items.sort_by_key(|item| std::cmp::Reverse(item.time_deleted));
    let mut back = Vec::new();
    for original in originals {
        if let Some(at) = items.iter().position(|item| &item.original_path() == original) {
            if restore_all([items.remove(at)]).is_ok() {
                back.push(original.clone());
            }
        }
    }
    Ok(back)
}

/// macOS gives no way to take things back out of its trash.
#[cfg(not(any(windows, all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))))]
pub fn restore(_originals: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    Err("this system does not let programs restore from its trash".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uses the real trash, so it only runs when asked for
    /// (`cargo test -- --ignored`, with `LUNA_TRASH_TEST_DIR` a folder of
    /// the home disk): a file goes to the trash and comes back.
    #[test]
    #[ignore]
    fn the_trash_gives_back_what_it_took() {
        let dir = PathBuf::from(std::env::var_os("LUNA_TRASH_TEST_DIR").expect("LUNA_TRASH_TEST_DIR"));
        let file = dir.join(format!("luna-rs-prueba-{}.txt", std::process::id()));
        std::fs::write(&file, b"vuelve").unwrap();
        trash(std::slice::from_ref(&file)).unwrap();
        assert!(!file.exists());
        assert_eq!(restore(std::slice::from_ref(&file)), Ok(vec![file.clone()]));
        assert_eq!(std::fs::read(&file).unwrap(), b"vuelve");
        // Nothing of that name is left in the trash to give back.
        assert_eq!(restore(std::slice::from_ref(&file)), Ok(vec![]));
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn places_exist_and_end_at_the_root() {
        let v = places();
        assert!(v.iter().all(|p| p.path.is_dir()));
        assert_eq!(v.last().unwrap().kind, PlaceKind::Computer);
        assert!(root().parent().is_none());
    }

    #[test]
    fn the_system_volume_is_listed_first() {
        let v = disks();
        if let Some(first) = v.first() {
            assert!(first.total >= first.available);
            assert!((0.0..=1.0).contains(&first.usage()));
        }
        if !v.is_empty() {
            assert!(free_space(&root()).is_some());
        }
    }

    #[test]
    fn sid_05_bookmarks_are_written_back() {
        let d = std::env::temp_dir().join(format!("luna-rs-bookmarks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let file = d.join("gtk-3.0").join("bookmarks");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "file:///viejo\nsftp://servidor/casa Servidor\n").unwrap();
        let list = [
            Bookmark {
                label: "Fotos".into(),
                path: PathBuf::from("/home/ana/Mis fotos"),
            },
            Bookmark {
                label: "proyectos".into(),
                path: PathBuf::from("/srv/proyectos"),
            },
        ];
        save_bookmarks(&file, &list).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "file:///home/ana/Mis%20fotos Fotos\nfile:///srv/proyectos\nsftp://servidor/casa Servidor\n"
        );
        assert_eq!(bookmarks_in(&file), list);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn sid_03_04_server_bookmarks() {
        let v = parse_server_bookmarks(
            "file:///home/ana/Fotos\nsftp://ana@nas.local/home/ana/Mis%20cosas/\nsmb://caja/compartido Caja\nftp://srv:2121/\nnada\nsmb://caja/compartido otra\n",
        );
        let got: Vec<(&str, &str)> = v.iter().map(|b| (b.uri.as_str(), b.label.as_str())).collect();
        assert_eq!(
            got,
            [
                ("sftp://ana@nas.local/home/ana/Mis%20cosas/", "nas.local/home/ana/Mis cosas"),
                ("smb://caja/compartido", "Caja"),
                ("ftp://srv:2121/", "srv:2121"),
            ]
        );
    }

    #[test]
    fn sid_03_bookmarks_file() {
        let v = parse_bookmarks(
            "file:///home/ana/Mis%20cosas\nfile:///srv/datos Datos del trabajo\nsftp://ana@casa/ Casa\nsin-esquema\nfile:///srv/datos otra vez\n",
        );
        assert_eq!(v.len(), 2);
        assert_eq!(
            v[0],
            Bookmark {
                label: "Mis cosas".into(),
                path: "/home/ana/Mis cosas".into()
            }
        );
        assert_eq!(v[1].label, "Datos del trabajo");
        assert_eq!(percent_decode("a%2"), "a%2");
        assert_eq!(percent_decode("%C3%B1"), "ñ");
    }

    #[test]
    fn ico_02_gtk_settings_name_the_icon_theme() {
        assert_eq!(
            gtk_icon_theme("[Settings]\ngtk-decoration-layout=icon:minimize\ngtk-icon-theme-name=breeze-dark\n").as_deref(),
            Some("breeze-dark")
        );
        assert_eq!(gtk_icon_theme("[Settings]\ngtk-theme-name=Adwaita\n"), None);
        assert_eq!(unescape_label("Mis\\x20datos"), "Mis datos");
        assert_eq!(unescape_label("dashrootvol"), "dashrootvol");
    }

    #[test]
    fn mod_16_the_mime_database_is_looked_for_only_where_there_is_one() {
        let dirs = mime_dirs();
        if cfg!(any(windows, target_os = "macos")) {
            assert!(dirs.is_empty());
        } else {
            assert!(!dirs.is_empty() && dirs.iter().all(|d| d.is_absolute() && d.ends_with("mime")));
        }
    }

    #[test]
    fn settings_have_their_own_folder() {
        if let Some(f) = config_file() {
            assert!(f.ends_with("luna-rs/luna.conf"));
        }
    }
}
