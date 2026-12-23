//! Implementación mínima para otros sistemas: solo lo necesario para que `luna-core`
//! compile y pase sus pruebas fuera de Windows (ARQ-01). La versión de Linux de verdad
//! vivirá aquí cuando se porte.

use crate::*;
use std::io;
use std::path::{Path, PathBuf};

pub fn long_path(p: &Path) -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        if let Some(local) = crate::network::unc_to_local(p) {
            return local;
        }
    }
    p.to_path_buf()
}

pub struct ComGuard;
impl ComGuard {
    pub fn new() -> Self {
        ComGuard
    }
}
impl Default for ComGuard {
    fn default() -> Self {
        Self::new()
    }
}

pub fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    std::process::Command::new(program)
}

/// En Linux la prioridad es de cada hilo, y los programas que lanza la heredan.
pub fn lower_thread_priority() {
    #[cfg(target_os = "linux")]
    let _ = rustix::process::setpriority_process(None, 10);
}

pub(crate) fn cache_dir() -> PathBuf {
    std::env::var_os("LUNA_CACHE_DIR").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| {
            std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/")).join(".cache")
        }).join("luna-rs")
    })
}

pub fn known_folders() -> KnownFolders {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"));
    let config = std::env::var_os("LUNA_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config")).join("luna-rs"));
    let cache = cache_dir();
    let user_dir = |name: &str| {
        let output = std::process::Command::new("xdg-user-dir").arg(name).output().ok()?;
        if !output.status.success() { return None; }
        let path = PathBuf::from(String::from_utf8(output.stdout).ok()?.trim());
        (path.is_absolute() && path != home).then_some(path)
    };
    KnownFolders { desktop: user_dir("DESKTOP"), documents: user_dir("DOCUMENTS"), downloads: user_dir("DOWNLOAD"), music: user_dir("MUSIC"), pictures: user_dir("PICTURES"), videos: user_dir("VIDEOS"), home, config, cache }
}

/// La ruta de verdad de algo que existe.
pub fn full_path(p: &Path) -> io::Result<PathBuf> {
    std::fs::canonicalize(p)
}

pub fn drives() -> Vec<Drive> {
    #[cfg(target_os = "linux")]
    {
        return crate::linux_devices::drives();
    }
    #[cfg(not(target_os = "linux"))]
    {
        let (free, total) = disk_space(Path::new("/")).unwrap_or_default();
        vec![Drive { root: PathBuf::from("/"), label: String::new(), kind: DriveKind::Fixed, total, free, filesystem: String::new() }]
    }
}

/// Adónde lleva «Este equipo»: en Linux, a la raíz del disco en lugar de a una lista de unidades.
/// `None` deja el comportamiento de siempre (la lista de unidades).
pub fn computer_root() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        Some(PathBuf::from("/"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    #[cfg(target_os = "linux")]
    {
        let stat = rustix::fs::statvfs(path).ok()?;
        Some((stat.f_bavail.saturating_mul(stat.f_frsize), stat.f_blocks.saturating_mul(stat.f_frsize)))
    }
    #[cfg(not(target_os = "linux"))]
    { let _ = path; None }
}

pub fn file_id(path: &Path, follow: bool) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt;
    let m = if follow { std::fs::metadata(path) } else { std::fs::symlink_metadata(path) }.ok()?;
    Some(FileId { volume: m.dev(), index: m.ino() })
}

pub fn volume_serial(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    let mut p = Some(path);
    while let Some(c) = p {
        if let Ok(m) = std::fs::metadata(c) {
            return Some(m.dev());
        }
        p = c.parent();
    }
    None
}

pub fn hard_link_count(path: &Path) -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).map(|m| m.nlink() as u32).unwrap_or(1)
}

pub fn attrs(meta: &std::fs::Metadata) -> Attrs {
    Attrs { readonly: meta.permissions().readonly(), ..Default::default() }
}

pub fn created_time(meta: &std::fs::Metadata) -> i64 {
    meta.created()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn set_attrs(path: &Path, readonly: bool, _hidden: bool) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut p = std::fs::metadata(path)?.permissions();
    let mode = p.mode();
    p.set_mode(if readonly { mode & !0o222 } else { mode | 0o200 });
    std::fs::set_permissions(path, p)
}

pub fn set_attr(path: &Path, what: Attr, on: bool) -> io::Result<()> {
    if what == Attr::ReadOnly { set_attrs(path, on, false) }
    else { Err(io::Error::new(io::ErrorKind::Unsupported, "En Linux se oculta renombrando el archivo con un punto inicial")) }
}

pub fn copy_dir_metadata(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = std::fs::metadata(src)?;
    std::fs::set_permissions(dst, meta.permissions())
}

pub fn copy_file(src: &Path, dst: &Path, progress: CopyProgress) -> Result<(), CopyError> {
    use std::io::{Read, Write};
    let meta = std::fs::symlink_metadata(src).map_err(CopyError::Io)?;
    if meta.file_type().is_symlink() {
        let t = std::fs::read_link(src).map_err(CopyError::Io)?;
        return std::os::unix::fs::symlink(t, dst).map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists { CopyError::Exists } else { CopyError::Io(e) }
        });
    }
    let mut inp = std::fs::File::open(src).map_err(CopyError::Io)?;
    let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(dst).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists { CopyError::Exists } else { CopyError::Io(e) }
    })?;
    let total = meta.len();
    let mut done = 0u64;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = match inp.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                let _ = std::fs::remove_file(dst);
                return Err(CopyError::Io(e));
            }
        };
        if let Err(e) = out.write_all(&buf[..n]) {
            let _ = std::fs::remove_file(dst);
            return Err(CopyError::Io(e));
        }
        done += n as u64;
        if !progress(done, total) {
            drop(out);
            let _ = std::fs::remove_file(dst);
            return Err(CopyError::Cancelled);
        }
    }
    let _ = std::fs::set_permissions(dst, meta.permissions());
    if let Ok(m) = meta.modified() {
        let _ = out.set_modified(m);
    }
    Ok(())
}

pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        return rustix::fs::renameat_with(rustix::fs::CWD, from, rustix::fs::CWD, to, rustix::fs::RenameFlags::NOREPLACE).map_err(Into::into);
    }
    #[cfg(not(target_os = "linux"))]
    {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    std::fs::rename(from, to)
    }
}

pub fn rename_replace(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::rename(from, to)
}

pub fn replace_file(old: &Path, new: &Path) -> io::Result<()> {
    std::fs::rename(new, old)
}
pub fn is_cross_device(e: &io::Error) -> bool {
    e.raw_os_error() == Some(18)
}

pub fn is_exists_error(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::AlreadyExists
}

pub fn symlink(target: &Path, link: &Path, _is_dir: bool) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

pub fn junction(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

pub fn create_shortcut(target: &Path, lnk: &Path) -> io::Result<()> {
    symlink(target, lnk, false)
}

#[cfg(target_os = "linux")]
pub fn recycle(paths: &[PathBuf]) -> Vec<Result<(), String>> {
    paths.iter().map(|p| trash::delete(p).map_err(|e| e.to_string())).collect()
}
#[cfg(not(target_os = "linux"))]
pub fn recycle(paths: &[PathBuf]) -> Vec<Result<(), String>> {
    paths.iter().map(|_| Err("Papelera no disponible".to_string())).collect()
}
#[cfg(target_os = "linux")]
pub fn recycle_bin_items() -> Vec<RecycledItem> {
    trash::os_limited::list().unwrap_or_default().into_iter().filter_map(|item| {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        let info = PathBuf::from(&item.id);
        let filename = std::ffi::OsString::from_vec(info.file_name()?.as_bytes().strip_suffix(b".trashinfo")?.to_vec());
        let real_path = info.parent()?.parent()?.join("files").join(filename);
        std::fs::symlink_metadata(&real_path).ok()?;
        Some(RecycledItem { original: item.original_path(), name: item.name, real_path, deleted: item.time_deleted })
    }).collect()
}
#[cfg(not(target_os = "linux"))]
pub fn recycle_bin_items() -> Vec<RecycledItem> { Vec::new() }
pub fn find_recycled(original: &Path) -> Option<RecycledItem> {
    recycle_bin_items().into_iter().filter(|item| item.original == original).max_by_key(|item| item.deleted)
}
pub fn restore_recycled(real: &Path, dest: &Path) -> io::Result<()> {
    rename_noreplace(real, dest)?;
    forget_recycled(real);
    Ok(())
}
pub fn delete_recycled(real: &Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(real)?;
    if meta.is_dir() && !meta.file_type().is_symlink() { std::fs::remove_dir_all(real)?; } else { std::fs::remove_file(real)?; }
    forget_recycled(real);
    Ok(())
}
pub fn forget_recycled(real: &Path) {
    #[cfg(target_os = "linux")]
    if let Some(name) = real.file_name() {
        if real.parent().and_then(Path::file_name).is_some_and(|p| p == "files") {
            let mut info = name.to_os_string();
            info.push(".trashinfo");
            if let Some(root) = real.parent().and_then(Path::parent) { let _ = std::fs::remove_file(root.join("info").join(info)); }
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = real;
}
pub fn recycle_bin_changed() {}
#[cfg(target_os = "linux")]
pub fn expire_recycled(days: i64) -> usize {
    crate::linux_trash::expire_recycled(days)
}
#[cfg(not(target_os = "linux"))]
pub fn expire_recycled(_days: i64) -> usize {
    0
}

#[cfg(not(target_os = "linux"))]
pub fn clipboard_set_files(_paths: &[PathBuf], _cut: bool) -> Result<(), String> {
    Err("no disponible".into())
}
#[cfg(not(target_os = "linux"))]
pub fn clipboard_has_files() -> bool {
    false
}
#[cfg(not(target_os = "linux"))]
pub fn clipboard_get_files() -> Option<(Vec<PathBuf>, bool)> {
    None
}
#[cfg(not(target_os = "linux"))]
pub fn clipboard_clear() {}
#[cfg(target_os = "linux")]
pub use crate::linux_clipboard::{clipboard_set_files, clipboard_has_files, clipboard_get_files, clipboard_clear, clipboard_set_text, clipboard_sequence};

pub fn open_path(path: &Path) -> Result<(), String> {
    std::process::Command::new("xdg-open").arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
}
pub fn run_as_admin(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("pkexec")
            .arg(path)
            .stdin(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("No se pudo iniciar pkexec: {e}"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        Err("Ejecutar como administrador no está disponible en este sistema".into())
    }
}
pub fn relaunch_elevated(dir: &Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        std::process::Command::new("pkexec")
            .arg(exe)
            .current_dir(dir)
            .stdin(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("No se pudo iniciar pkexec: {e}"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = dir;
        Err("no disponible".into())
    }
}
#[cfg(target_os = "linux")]
pub fn open_with_dialog(path: &Path, change: bool, done: impl FnOnce() + Send + 'static) {
    crate::linux_apps::open_with_dialog(path, change, done)
}
#[cfg(not(target_os = "linux"))]
pub fn open_with_dialog(_path: &Path, _change: bool, _done: impl FnOnce() + Send + 'static) {}
pub fn show_properties(_path: &Path) {}
pub fn open_terminal(dir: &Path, command: &str) -> Result<(), String> {
    let cmd = if command.is_empty() || command == "wt.exe" { "xdg-terminal-exec" } else { command };
    std::process::Command::new(cmd).current_dir(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
}
pub fn is_executable_name(_name: &str) -> bool {
    false
}
/// ¿Abrirlo es ejecutarlo? En Linux, lo que tiene permiso de ejecución y se puede ejecutar.
pub fn runs_on_open(path: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::linux_apps::runs_on_open(path)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        false
    }
}
/// Ejecuta un archivo. `done`: lo que se lee al acabar un guion, que va en un terminal.
pub fn run_program(path: &Path, done: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        crate::linux_apps::run_program(path, done)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = done;
        open_path(path)
    }
}
pub fn type_description(_name: &str, _is_dir: bool) -> Option<String> {
    None
}
pub fn shell_image(_path: &Path, _size: u32, _mode: ImageMode, _allow_download: bool) -> Option<RgbaImage> {
    None
}
pub fn system_look() -> SystemLook {
    #[cfg(target_os = "linux")]
    {
        let mut look = SystemLook { dark: true, accent: [0x7a, 0xa2, 0xf7], high_contrast: false };
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
            if let Some(scheme) = gsettings_get("org.gnome.desktop.interface", "color-scheme") {
                look.dark = scheme != "prefer-light";
            }
            if let Some(acc) = gsettings_get("org.gnome.desktop.interface", "accent-color") {
                if let Some(c) = parse_rgb(&acc) {
                    look.accent = c;
                }
            }
        } else if let Some(theme) = std::env::var_os("GTK_THEME") {
            look.dark = theme.to_string_lossy().to_ascii_lowercase().contains("dark");
        }
        look
    }
    #[cfg(not(target_os = "linux"))]
    {
        SystemLook { dark: true, accent: [0x7a, 0xa2, 0xf7], high_contrast: false }
    }
}

#[cfg(target_os = "linux")]
fn gsettings_get(schema: &str, key: &str) -> Option<String> {
    let out = std::process::Command::new("gsettings")
        .args(["get", schema, key])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
    Some(text.trim_matches('\'').to_string())
}

#[cfg(target_os = "linux")]
fn parse_rgb(text: &str) -> Option<[u8; 3]> {
    let inside = text.strip_prefix("rgb(")?.strip_suffix(')')?;
    let mut parts = inside.split(',');
    let r = parts.next()?.trim().parse::<u8>().ok()?;
    let g = parts.next()?.trim().parse::<u8>().ok()?;
    let b = parts.next()?.trim().parse::<u8>().ok()?;
    Some([r, g, b])
}
pub fn cursor_client_pos() -> Option<(f32, f32)> {
    None
}
pub fn key_mods() -> KeyMods {
    KeyMods::default()
}
pub fn ui_languages() -> Vec<String> {
    ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .flat_map(|s| s.split(':').map(|x| x.split('.').next().unwrap_or("").to_string()).collect::<Vec<_>>())
        .filter(|s| !s.is_empty() && s != "C" && s != "POSIX")
        .collect()
}

pub fn message_box(title: &str, text: &str) {
    eprintln!("{title}: {text}");
}

/// Un texto en la página de códigos de MS-DOS de este equipo.
pub fn decode_oem(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Un texto antiguo, sin decir en qué página de códigos está.
pub fn decode_ansi(bytes: &[u8]) -> String {
    bytes.iter().map(|b| *b as char).collect()
}

/// Un proceso y los que él lance.
pub struct ProcessGroup;

impl ProcessGroup {
    pub fn of(_child: &std::process::Child) -> Option<ProcessGroup> {
        None
    }
}

pub fn user_sid() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        Some(rustix::process::getuid().as_raw().to_string())
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(not(target_os = "linux"))]
pub fn clipboard_set_text(_text: &str) -> Result<(), String> {
    Err("sin portapapeles".into())
}

#[cfg(not(target_os = "linux"))]
pub fn clipboard_sequence() -> u32 {
    0
}

pub fn open_console(_program: &std::path::Path, _args: &[String]) -> Result<(), String> {
    Err("sin consola".into())
}

#[cfg(all(test, target_os = "linux"))]
mod linux_tests {
    use super::*;

    #[test]
    fn rename_noreplace_preserves_existing_destination() {
        let dir = std::env::temp_dir().join(format!("luna-rename-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source");
        let target = dir.join("target");
        std::fs::write(&source, b"source").unwrap();
        std::fs::write(&target, b"target").unwrap();
        assert_eq!(rename_noreplace(&source, &target).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&source).unwrap(), b"source");
        assert_eq!(std::fs::read(&target).unwrap(), b"target");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "requiere HOME y XDG_DATA_HOME temporales"]
    fn trash_round_trip() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let original = home.join(format!("luna-trash-test-{}", std::process::id()));
        std::fs::write(&original, b"luna").unwrap();
        assert!(recycle(std::slice::from_ref(&original)).pop().unwrap().is_ok());
        assert!(!original.exists());
        let item = find_recycled(&original).expect("el archivo debe estar en la papelera");
        assert_eq!(std::fs::read(&item.real_path).unwrap(), b"luna");
        restore_recycled(&item.real_path, &original).unwrap();
        assert_eq!(std::fs::read(&original).unwrap(), b"luna");
        assert!(find_recycled(&original).is_none());
        std::fs::remove_file(original).unwrap();
    }
}
