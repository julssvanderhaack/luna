//! Implementación mínima para otros sistemas: solo lo necesario para que `luna-core`
//! compile y pase sus pruebas fuera de Windows (ARQ-01). La versión de Linux de verdad
//! vivirá aquí cuando se porte.

use crate::*;
use std::io;
use std::path::{Path, PathBuf};

pub fn long_path(p: &Path) -> PathBuf {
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

pub fn lower_thread_priority() {}

pub fn known_folders() -> KnownFolders {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"));
    let config = std::env::var_os("LUNA_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| home.join(".config/luna-rs"));
    let cache = std::env::var_os("LUNA_CACHE_DIR").map(PathBuf::from).unwrap_or_else(|| home.join(".cache/luna-rs"));
    KnownFolders { home, config, cache, ..Default::default() }
}

pub fn drives() -> Vec<Drive> {
    vec![Drive { root: PathBuf::from("/"), label: String::new(), kind: DriveKind::Fixed, total: 0, free: 0, filesystem: String::new() }]
}

pub fn disk_space(_path: &Path) -> Option<(u64, u64)> {
    None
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
    let mut p = std::fs::metadata(path)?.permissions();
    p.set_readonly(readonly);
    std::fs::set_permissions(path, p)
}

pub fn set_attr(path: &Path, what: Attr, on: bool) -> io::Result<()> {
    if what == Attr::ReadOnly { set_attrs(path, on, false) } else { Ok(()) }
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
    let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(dst).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists { CopyError::Exists } else { CopyError::Io(e) }
    })?;
    let mut inp = std::fs::File::open(src).map_err(CopyError::Io)?;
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
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    std::fs::rename(from, to)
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

pub fn recycle(paths: &[PathBuf]) -> Vec<Result<(), String>> {
    paths.iter().map(|_| Err("Papelera no disponible".to_string())).collect()
}
pub fn recycle_bin_items() -> Vec<RecycledItem> {
    Vec::new()
}
pub fn find_recycled(_original: &Path) -> Option<RecycledItem> {
    None
}
pub fn restore_recycled(real: &Path, dest: &Path) -> io::Result<()> {
    rename_noreplace(real, dest)
}
pub fn delete_recycled(real: &Path) -> io::Result<()> {
    std::fs::remove_file(real)
}
pub fn forget_recycled(_real: &Path) {}
pub fn recycle_bin_changed() {}
pub fn expire_recycled(_days: i64) -> usize {
    0
}

pub fn clipboard_set_files(_paths: &[PathBuf], _cut: bool) -> Result<(), String> {
    Err("no disponible".into())
}
pub fn clipboard_has_files() -> bool {
    false
}
pub fn clipboard_get_files() -> Option<(Vec<PathBuf>, bool)> {
    None
}
pub fn clipboard_clear() {}

pub fn open_path(path: &Path) -> Result<(), String> {
    std::process::Command::new("xdg-open").arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
}
pub fn run_as_admin(path: &Path) -> Result<(), String> {
    open_path(path)
}
pub fn relaunch_elevated(_dir: &Path) -> Result<(), String> {
    Err("no disponible".into())
}
pub fn open_with_dialog(_path: &Path, _change: bool, _done: impl FnOnce() + Send + 'static) {}
pub fn show_properties(_path: &Path) {}
pub fn open_terminal(dir: &Path, command: &str) -> Result<(), String> {
    let cmd = if command.is_empty() { "xdg-terminal-exec" } else { command };
    std::process::Command::new(cmd).current_dir(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
}
pub fn is_executable_name(_name: &str) -> bool {
    false
}
pub fn type_description(_name: &str, _is_dir: bool) -> Option<String> {
    None
}
pub fn shell_image(_path: &Path, _size: u32, _mode: ImageMode, _allow_download: bool) -> Option<RgbaImage> {
    None
}
pub fn system_look() -> SystemLook {
    SystemLook { dark: true, accent: [0x7a, 0xa2, 0xf7], high_contrast: false }
}
pub fn start_drag(_paths: &[PathBuf]) -> DragResult {
    DragResult::None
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
    None
}

pub fn clipboard_set_text(_text: &str) -> Result<(), String> {
    Err("sin portapapeles".into())
}

pub fn clipboard_sequence() -> u32 {
    0
}

pub fn open_console(_program: &std::path::Path, _args: &[String]) -> Result<(), String> {
    Err("sin consola".into())
}
