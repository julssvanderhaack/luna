//! The trash as a place (VIRT-17 to 20, OPS-40 to 47): what is in it, where
//! each thing came from and when, taking things back, deleting them for
//! good, emptying it and letting old things expire.
//!
//! On Linux and the other systems that follow the freedesktop trash
//! specification this is done here, on the folders themselves: every
//! function takes the trash folder it works on ([`TrashDir`]), so the tests
//! use folders of their own; only the functions named `…_all` (and
//! [`system_dirs`]) know where the real ones are. Each disk's own trash
//! (`.Trash-$uid`, `.Trash/$uid`) is treated like the personal one
//! (FALLO-35). On Windows the `…_all` functions go through the `trash`
//! crate to the Recycle Bin; on macOS the system gives programs no way to
//! list or restore, and they say so.
//!
//! Where Luna 1.5.1 could leave an item without its origin (flaw 10 of part
//! D), this does not: a `.trashinfo` is removed only once its item is gone
//! or back in place.

use chrono::{DateTime, Days, Local, NaiveDateTime, TimeZone};
use luna_core::i18n::{tr, Lang};
use luna_core::jobs::{self, Answer, Choice, Control, Kind, Request};
use luna_core::ops::unique_name;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// One trash folder (OPS-40): `files/` holds the items and `info/` one
/// `.trashinfo` for each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashDir {
    pub files: PathBuf,
    pub info: PathBuf,
    /// For a disk's own trash, where that disk is mounted: the paths in
    /// its `.trashinfo` files are relative to it. `None` for the personal one.
    pub top: Option<PathBuf>,
}

impl TrashDir {
    /// The personal trash: `dir` is `$XDG_DATA_HOME/Trash`.
    pub fn home(dir: &Path) -> TrashDir {
        TrashDir {
            files: dir.join("files"),
            info: dir.join("info"),
            top: None,
        }
    }

    /// The trash `dir` of the disk mounted at `top`.
    pub fn volume(top: &Path, dir: &Path) -> TrashDir {
        TrashDir {
            top: Some(top.to_owned()),
            ..TrashDir::home(dir)
        }
    }

    /// `info/<name>.trashinfo`.
    pub fn info_file(&self, name: &OsStr) -> PathBuf {
        let mut file = name.to_owned();
        file.push(".trashinfo");
        self.info.join(file)
    }
}

/// Something in the trash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trashed {
    /// Its name in the trash, which may not be the one it had (`foto.2.jpg`).
    pub name: OsString,
    /// Where it is now. Empty on Windows, where the trash is no folder.
    pub path: PathBuf,
    /// Its `.trashinfo`, whether or not there is one. On Windows, the
    /// system's identifier of the item.
    pub info: PathBuf,
    /// VIRT-20: where it was; `None` when nothing says.
    pub original: Option<PathBuf>,
    /// When it was thrown away, in seconds since 1970; `None` when nothing says.
    pub deleted: Option<i64>,
}

impl Trashed {
    /// The name it had, for showing it: the original's, or the one in the trash.
    pub fn display_name(&self) -> String {
        let name = self.original.as_deref().and_then(Path::file_name).unwrap_or(&self.name);
        name.to_string_lossy().into_owned()
    }
}

/// `%41` → `A`, as bytes: a name need not be text.
fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: Option<&u8>| c.and_then(|c| (*c as char).to_digit(16));
        if let (b'%', Some(h), Some(l)) = (b[i], hex(b.get(i + 1)), hex(b.get(i + 2))) {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// The other way: everything but letters, digits and `-_.~/` as `%XX`.
fn percent_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(unix)]
fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(OsString::from_vec(bytes))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(unix)]
fn path_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().replace('\\', "/").into_bytes()
}

/// `2026-12-18T10:30:00`, in local time as the specification says; a `Z`
/// or an offset at the end is obeyed.
fn deletion_date(s: &str) -> Option<i64> {
    let s = s.trim();
    let naive = NaiveDateTime::parse_from_str(s.get(..19)?, "%Y-%m-%dT%H:%M:%S").ok()?;
    match &s[19..] {
        "" => Local.from_local_datetime(&naive).earliest().map(|t| t.timestamp()),
        "Z" | "z" => Some(naive.and_utc().timestamp()),
        _ => DateTime::parse_from_rfc3339(s)
            .map(|t| t.timestamp())
            .ok()
            .or_else(|| Local.from_local_datetime(&naive).earliest().map(|t| t.timestamp())),
    }
}

/// OPS-40, VIRT-20: what a `.trashinfo` says: the original path (`Path=`,
/// with its `%XX` decoded) and the date (`DeletionDate=`). A path that is
/// not absolute belongs to a disk's own trash and hangs from `top`; one
/// that tries to leave it with `..` is not believed.
pub fn parse_info(text: &str, top: Option<&Path>) -> (Option<PathBuf>, Option<i64>) {
    let (mut path, mut date) = (None, None);
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("Path=") {
            if path.is_none() {
                path = Some(path_from_bytes(percent_decode(value)));
            }
        } else if let Some(value) = line.strip_prefix("DeletionDate=") {
            date = deletion_date(value).or(date);
        }
    }
    let original = path.and_then(|p| {
        if p.as_os_str().is_empty() {
            None
        } else if p.is_absolute() {
            Some(p)
        } else if p.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
            top.map(|top| top.join(p))
        } else {
            None
        }
    });
    (original, date)
}

/// VIRT-17, VIRT-20: everything in one trash folder, hidden items too, in
/// the order the system gives them. What has no `.trashinfo` is listed
/// with no origin and no date. A trash that is not there is an empty one.
pub fn list(dir: &TrashDir) -> Vec<Trashed> {
    let Ok(items) = std::fs::read_dir(&dir.files) else {
        return Vec::new();
    };
    items
        .flatten()
        .map(|item| {
            let name = item.file_name();
            let info = dir.info_file(&name);
            // The file is read as bytes: a path in it need not be UTF-8.
            let text = std::fs::read(&info).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            let (original, deleted) = parse_info(&text, dir.top.as_deref());
            Trashed {
                name,
                path: item.path(),
                info,
                original,
                deleted,
            }
        })
        .collect()
}

/// SID-02: is there nothing at all in it, hidden items included?
pub fn is_empty(dir: &TrashDir) -> bool {
    std::fs::read_dir(&dir.files).map_or(true, |mut items| items.next().is_none())
}

/// OPS-41, for one given trash: moves `path` into `dir` and writes its
/// `.trashinfo`; gives back the item, whose `path` is what undoing needs.
/// Only by renaming: the trash must be on the same disk (the personal one
/// for the home disk, a disk's own for that disk). [`crate::trash`] sends
/// to the system's trash without having to choose.
pub fn put(dir: &TrashDir, path: &Path, now: i64) -> std::io::Result<Trashed> {
    use std::io::Write;
    let name = path.file_name().ok_or_else(|| std::io::Error::other("sin nombre"))?;
    // The whole path, without following a link that is itself being thrown away.
    let absolute = match path.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(parent) => std::fs::canonicalize(parent)?.join(name),
        None => std::env::current_dir()?.join(name),
    };
    let written = match &dir.top {
        Some(top) => absolute.strip_prefix(top).unwrap_or(&absolute).to_owned(),
        None => absolute.clone(),
    };
    for folder in [&dir.files, &dir.info] {
        make_private(folder)?;
    }
    let when = Local.timestamp_opt(now, 0).earliest().unwrap_or_else(Local::now).format("%Y-%m-%dT%H:%M:%S");
    let text = format!("[Trash Info]\nPath={}\nDeletionDate={when}\n", percent_encode(&path_bytes(&written)));
    // The `.trashinfo` is made first, and only if there is none by that
    // name: that is what keeps two items from taking the same name.
    let (stem, ext) = (Path::new(name).file_stem().unwrap_or(name), Path::new(name).extension());
    for n in 1u32.. {
        let mut in_trash = if n == 1 { name.to_owned() } else { stem.to_owned() };
        if n > 1 {
            in_trash.push(format!(".{n}"));
            if let Some(ext) = ext {
                in_trash.push(".");
                in_trash.push(ext);
            }
        }
        let info = dir.info_file(&in_trash);
        let to = dir.files.join(&in_trash);
        if std::fs::symlink_metadata(&to).is_ok() {
            continue;
        }
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&info) {
            Ok(mut file) => file.write_all(text.as_bytes())?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
        if let Err(e) = luna_core::ops::rename_exact(path, &to) {
            let _ = std::fs::remove_file(&info);
            return Err(std::io::Error::other(match e {
                luna_core::ops::OpError::System(why) => why,
                other => format!("{other:?}"),
            }));
        }
        return Ok(Trashed {
            name: in_trash,
            path: to,
            info,
            original: Some(absolute),
            deleted: Some(now),
        });
    }
    unreachable!("some number is free")
}

/// The specification asks for folders only the user can read.
fn make_private(folder: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(folder)
}

/// OPS-04: what the list of jobs calls each of these.
pub fn empty_title(lang: Lang) -> String {
    tr(lang, "Vaciando la papelera").to_string()
}

pub fn restore_title(items: &[Trashed], lang: Lang) -> String {
    let what = match items {
        [one] => format!("«{}»", one.display_name()),
        many => format!("{} {}", many.len(), tr(lang, "elementos")),
    };
    format!("{} {what}", tr(lang, "Restaurando"))
}

/// OPS-43: puts an item back where it was and says where it ended up. The
/// folders above it are made if they are gone; if something took its place
/// meanwhile it comes back under a free name beside it (`a (copia).txt`):
/// nothing is ever replaced. To another disk, it is copied and then
/// deleted. Its `.trashinfo` goes only once the item is back.
pub fn restore(item: &Trashed, lang: Lang, control: &Control) -> Result<PathBuf, String> {
    let shown = item.name.to_string_lossy();
    let original = item
        .original
        .as_deref()
        .filter(|o| o.file_name().is_some())
        .ok_or_else(|| format!("{} «{shown}».", tr(lang, "No se sabe de dónde vino")))?;
    let mut to = original.to_owned();
    if std::fs::symlink_metadata(original).is_ok() {
        if let (Some(folder), Some(name)) = (original.parent(), original.file_name()) {
            to = folder.join(unique_name(folder, &name.to_string_lossy(), lang));
        }
    }
    let request = Request {
        kind: Kind::Move,
        sources: vec![item.path.clone()],
        dest: PathBuf::new(),
        lang,
        exact: vec![to],
    };
    // Should something take the name between looking and moving: both stay.
    let outcome = jobs::run(&request, control, &mut |_| Answer {
        choice: Choice::KeepBoth,
        for_all: true,
    });
    match outcome.done.first() {
        Some(done) => {
            let _ = std::fs::remove_file(&item.info);
            Ok(done.to.clone())
        }
        None => Err(format!("{} «{shown}»: {}", tr(lang, "No se pudo restaurar"), outcome.errors.join(" "))),
    }
}

/// OPS-45: deletes items of the trash for good, each with its
/// `.trashinfo` — which stays if the item could not be deleted or the job
/// was stopped. Gives back what went wrong, one line each.
pub fn delete(items: &[Trashed], lang: Lang, control: &Control) -> Vec<String> {
    let request = Request {
        kind: Kind::Delete,
        sources: items.iter().map(|i| i.path.clone()).collect(),
        dest: PathBuf::new(),
        lang,
        exact: Vec::new(),
    };
    let outcome = jobs::run(&request, control, &mut |_| Answer {
        choice: Choice::Skip,
        for_all: true,
    });
    for done in &outcome.done {
        if let Some(item) = items.iter().find(|i| i.path == done.from) {
            let _ = std::fs::remove_file(&item.info);
        }
    }
    outcome.errors
}

/// OPS-44: deletes everything in one trash, hidden items included, and
/// their `.trashinfo`; also those left behind by items that are no longer
/// there. Asking first (always: FALLO-12) is the window's.
pub fn empty(dir: &TrashDir, lang: Lang, control: &Control) -> Vec<String> {
    let errors = delete(&list(dir), lang, control);
    if !control.cancelled() {
        for info in info_files(dir) {
            if let Some(name) = info.file_stem() {
                if std::fs::symlink_metadata(dir.files.join(name)).is_err() {
                    let _ = std::fs::remove_file(&info);
                }
            }
        }
    }
    errors
}

/// Every `info/*.trashinfo`, hidden ones included.
fn info_files(dir: &TrashDir) -> Vec<PathBuf> {
    let Ok(items) = std::fs::read_dir(&dir.info) else {
        return Vec::new();
    };
    items
        .flatten()
        .map(|i| i.path())
        .filter(|p| p.extension() == Some(OsStr::new("trashinfo")) && p.file_stem().is_some())
        .collect()
}

/// The moment `days` whole days before `now`, by the calendar.
fn days_before(now: i64, days: u32) -> i64 {
    Local
        .timestamp_opt(now, 0)
        .earliest()
        .and_then(|t| t.checked_sub_days(Days::new(u64::from(days))))
        .map_or(now - i64::from(days) * 86_400, |t| t.timestamp())
}

/// OPS-47: deletes for good what has been in one trash for more than
/// `days` days at `now` (seconds since 1970), and says how many went. It
/// goes by the `.trashinfo` files: one with no date, a date that cannot be
/// read or a later one is left alone, and so is anything that has no
/// `.trashinfo`. A link is deleted, never followed. The `.trashinfo` goes
/// only if its item did, or was already gone. It asks and tells nothing;
/// 0 days is «never» (OPS-46).
pub fn expire(dir: &TrashDir, days: u32, now: i64) -> usize {
    if days == 0 {
        return 0;
    }
    let limit = days_before(now, days);
    let mut gone = 0;
    for info in info_files(dir) {
        let Ok(bytes) = std::fs::read(&info) else {
            continue;
        };
        let (_, date) = parse_info(&String::from_utf8_lossy(&bytes), None);
        if date.is_none_or(|d| d > limit) {
            continue;
        }
        let Some(name) = info.file_stem() else {
            continue;
        };
        let item = dir.files.join(name);
        let removed = match std::fs::symlink_metadata(&item) {
            Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&item),
            Ok(_) => std::fs::remove_file(&item),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        };
        if removed.is_ok() && std::fs::remove_file(&info).is_ok() {
            gone += 1;
        }
    }
    gone
}

/// OPS-46: `behavior/trashDays`, how old something in the trash gets
/// before it is deleted by itself; 0 is never.
pub const DAYS_KEY: &str = "behavior/trashDays";

/// OPS-46, WIN-85: the trash is looked at this long after starting, and
/// then this often; once per program, not per window.
pub const FIRST_CHECK: std::time::Duration = std::time::Duration::from_secs(20);
pub const CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(6 * 3600);

/// The setting, kept between 0 and 3650.
pub fn days_setting(ini: &luna_core::settings::Ini) -> u32 {
    ini.int(DAYS_KEY, 0).clamp(0, 3650) as u32
}

/// What «Vaciar la papelera sola:» offers: never, 7, 30, 60 and 90 days,
/// and the number in the file at the end if it is another.
pub fn day_choices(current: u32) -> Vec<u32> {
    let mut choices = vec![0, 7, 30, 60, 90];
    if !choices.contains(&current) {
        choices.push(current);
    }
    choices
}

/// «Nunca», «Lo que lleve más de 30 días».
pub fn days_label(days: u32, lang: Lang) -> String {
    if days == 0 {
        tr(lang, "Nunca").to_string()
    } else {
        format!("{} {days} {}", tr(lang, "Lo que lleve más de"), tr(lang, "días"))
    }
}

/// OPS-41: the trash folders user `uid` has on the disk mounted at `top`:
/// `.Trash/$uid` — believed only if `.Trash` is a real folder with the
/// sticky bit, as the specification asks — and `.Trash-$uid`. Only those
/// that exist.
pub fn volume_dirs(top: &Path, uid: u32) -> Vec<TrashDir> {
    let mut out = Vec::new();
    let shared = top.join(".Trash");
    if shared_is_safe(&shared) {
        out.push(shared.join(uid.to_string()));
    }
    out.push(top.join(format!(".Trash-{uid}")));
    out.into_iter()
        .filter(|dir| std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) && dir.join("files").is_dir())
        .map(|dir| TrashDir::volume(top, &dir))
        .collect()
}

#[cfg(unix)]
fn shared_is_safe(shared: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(shared).is_ok_and(|m| m.is_dir() && m.mode() & 0o1000 != 0)
}

#[cfg(not(unix))]
fn shared_is_safe(_shared: &Path) -> bool {
    false
}

/// Does this system keep its trash in folders Luna can work on?
pub const FREEDESKTOP: bool = cfg!(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")));

/// Can the trash be listed, restored from and emptied here? Not on macOS:
/// the window hides those entries there.
pub const BROWSABLE: bool = FREEDESKTOP || cfg!(windows);

/// The real trash folders: the personal one first (whether or not it has
/// been made yet), then those of the other mounted disks. Empty where the
/// trash is not kept in folders.
pub fn system_dirs() -> Vec<TrashDir> {
    let mut out: Vec<TrashDir> = Vec::new();
    if !FREEDESKTOP {
        return out;
    }
    if let Some(data) = dirs::data_dir() {
        out.push(TrashDir::home(&data.join("Trash")));
    }
    #[cfg(unix)]
    {
        let uid = uzers::get_current_uid();
        let disks = sysinfo::Disks::new_with_refreshed_list();
        for disk in disks.list() {
            for dir in volume_dirs(disk.mount_point(), uid) {
                if !out.iter().any(|o| o.files == dir.files) {
                    out.push(dir);
                }
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn unsupported<T>(lang: Lang) -> Result<T, String> {
    Err(tr(lang, "Este sistema no deja a los programas hacer eso con su papelera.").to_string())
}

/// Everything in the system's trash, every disk's included.
pub fn list_all(lang: Lang) -> Result<Vec<Trashed>, String> {
    #[cfg(windows)]
    {
        let _ = lang;
        let items = trash::os_limited::list().map_err(|e| e.to_string())?;
        Ok(items
            .into_iter()
            .map(|item| Trashed {
                original: Some(item.original_path()),
                deleted: Some(item.time_deleted),
                path: PathBuf::new(),
                info: PathBuf::from(&item.id),
                name: item.name,
            })
            .collect())
    }
    #[cfg(not(windows))]
    {
        if !FREEDESKTOP {
            return unsupported(lang);
        }
        Ok(system_dirs().iter().flat_map(list).collect())
    }
}

/// The Recycle Bin's own items for ours, found again by their identifier.
#[cfg(windows)]
fn recycled(items: &[Trashed]) -> Result<Vec<trash::TrashItem>, String> {
    let all = trash::os_limited::list().map_err(|e| e.to_string())?;
    Ok(all
        .into_iter()
        .filter(|a| items.iter().any(|i| i.info.as_os_str() == a.id.as_os_str()))
        .collect())
}

/// Restores an item of the system's trash ([`restore`]). On Windows the
/// Recycle Bin does it, and refuses if the place is taken.
pub fn restore_one(item: &Trashed, lang: Lang, control: &Control) -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        let _ = control;
        let found = recycled(std::slice::from_ref(item))?;
        if found.is_empty() {
            return Err(format!("{} «{}».", tr(lang, "No se sabe de dónde vino"), item.name.to_string_lossy()));
        }
        trash::os_limited::restore_all(found).map_err(|e| format!("{} «{}»: {e}", tr(lang, "No se pudo restaurar"), item.name.to_string_lossy()))?;
        Ok(item.original.clone().unwrap_or_default())
    }
    #[cfg(not(windows))]
    {
        if !FREEDESKTOP {
            return unsupported(lang);
        }
        restore(item, lang, control)
    }
}

/// Deletes items of the system's trash for good ([`delete`]).
pub fn delete_some(items: &[Trashed], lang: Lang, control: &Control) -> Vec<String> {
    #[cfg(windows)]
    {
        let _ = (lang, control);
        match recycled(items).and_then(|found| trash::os_limited::purge_all(found).map_err(|e| e.to_string())) {
            Ok(()) => Vec::new(),
            Err(e) => vec![e],
        }
    }
    #[cfg(not(windows))]
    {
        if !FREEDESKTOP {
            return vec![tr(lang, "Este sistema no deja a los programas hacer eso con su papelera.").to_string()];
        }
        delete(items, lang, control)
    }
}

/// Empties the system's trash, every disk's included ([`empty`]).
pub fn empty_all(lang: Lang, control: &Control) -> Vec<String> {
    #[cfg(windows)]
    {
        match list_all(lang) {
            Ok(items) => delete_some(&items, lang, control),
            Err(e) => vec![e],
        }
    }
    #[cfg(not(windows))]
    {
        if !FREEDESKTOP {
            return vec![tr(lang, "Este sistema no deja a los programas hacer eso con su papelera.").to_string()];
        }
        system_dirs().iter().flat_map(|dir| empty(dir, lang, control)).collect()
    }
}

/// OPS-46, OPS-47: lets what is older than `days` days expire in the
/// system's trash, every disk's included; says how many items went.
/// When to call it (20 s after starting, every 6 h, when the setting
/// changes: WIN-85) is the window's.
pub fn expire_all(days: u32, now: i64) -> usize {
    if days == 0 {
        return 0;
    }
    #[cfg(windows)]
    {
        let limit = days_before(now, days);
        let Ok(items) = trash::os_limited::list() else {
            return 0;
        };
        let old: Vec<trash::TrashItem> = items.into_iter().filter(|i| i.time_deleted <= limit).collect();
        let count = old.len();
        if count > 0 && trash::os_limited::purge_all(old).is_ok() {
            count
        } else {
            0
        }
    }
    #[cfg(not(windows))]
    {
        system_dirs().iter().map(|dir| expire(dir, days, now)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-trash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::canonicalize(&d).unwrap()
    }

    /// A trash of the test's own, and a folder of things to throw away.
    fn setup(name: &str) -> (PathBuf, TrashDir, PathBuf) {
        let root = temp(name);
        let dir = TrashDir::home(&root.join("Trash"));
        let work = root.join("trabajo");
        std::fs::create_dir_all(&work).unwrap();
        (root, dir, work)
    }

    fn write(path: &Path, text: &str) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        path.to_owned()
    }

    /// Puts an item in the trash by hand, as another program would have.
    fn plant(dir: &TrashDir, name: &str, info: Option<&str>) -> PathBuf {
        let item = write(&dir.files.join(name), name);
        if let Some(info) = info {
            write(&dir.info_file(OsStr::new(name)), info);
        }
        item
    }

    fn local(y: i32, m: u32, d: u32, h: u32) -> i64 {
        Local.with_ymd_and_hms(y, m, d, h, 0, 0).earliest().unwrap().timestamp()
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn ops_40_what_a_trashinfo_says() {
        let text = "[Trash Info]\nPath=/home/ana/Mis%20cosas/a%C3%B1o%201.txt\nDeletionDate=2026-12-18T10:30:00\n";
        let (path, date) = parse_info(text, None);
        assert_eq!(path, Some(PathBuf::from("/home/ana/Mis cosas/año 1.txt")));
        assert_eq!(date, Some(Local.with_ymd_and_hms(2026, 12, 18, 10, 30, 0).earliest().unwrap().timestamp()));
        // A disk's own trash: relative to where the disk is, and never out of it.
        let top = Path::new("/run/media/ana/USB");
        assert_eq!(parse_info("Path=fotos/a.jpg\n", Some(top)).0, Some(top.join("fotos/a.jpg")));
        assert_eq!(parse_info("Path=../../etc/passwd\n", Some(top)).0, None);
        assert_eq!(parse_info("Path=fotos/a.jpg\n", None).0, None);
        // Nothing, or nothing that can be read.
        assert_eq!(parse_info("", None), (None, None));
        assert_eq!(parse_info("Path=\nDeletionDate=ayer por la tarde\n", None), (None, None));
        // A date with its zone is obeyed.
        assert_eq!(parse_info("DeletionDate=1970-01-02T00:00:00Z", None).1, Some(86_400));
        assert_eq!(parse_info("DeletionDate=1970-01-02T01:00:00+01:00", None).1, Some(86_400));
        assert_eq!(percent_decode("a%2"), b"a%2");
    }

    #[test]
    fn ops_41_into_the_trash_with_its_trashinfo() {
        let (root, dir, work) = setup("put");
        let first = write(&work.join("año 1.txt"), "uno");
        let now = local(2026, 12, 18, 10);
        let item = put(&dir, &first, now).unwrap();
        // The pair undoing needs: where it was, where it is.
        assert_eq!((item.original.clone(), item.path.clone()), (Some(first.clone()), dir.files.join("año 1.txt")));
        assert!(!first.exists() && std::fs::read(&item.path).unwrap() == b"uno");
        let text = std::fs::read_to_string(&item.info).unwrap();
        assert!(text.starts_with("[Trash Info]\nPath="), "{text}");
        assert!(text.contains("a%C3%B1o%201.txt\nDeletionDate=2026-12-18T10:00:00\n"), "{text}");
        // Another by the same name takes a name of its own (`foto.2.jpg`).
        let second = write(&work.join("año 1.txt"), "dos");
        let again = put(&dir, &second, now + 60).unwrap();
        assert_eq!(again.name, OsString::from("año 1.2.txt"));
        // Read back, each says where it came from and when.
        let mut listed = list(&dir);
        listed.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(listed, [again, item]);
        assert_eq!(listed[0].display_name(), "año 1.txt");
        // What is not there cannot be thrown away, and leaves no `.trashinfo`.
        assert!(put(&dir, &work.join("no-existe"), now).is_err());
        assert_eq!(names(&dir.info), ["año 1.2.txt.trashinfo", "año 1.txt.trashinfo"]);
        // A disk's own trash writes the path from the top of the disk.
        let usb = TrashDir::volume(&root, &root.join(".Trash-1000"));
        let on_usb = put(&usb, &write(&work.join("b.txt"), "b"), now).unwrap();
        assert!(std::fs::read_to_string(&on_usb.info).unwrap().contains("\nPath=trabajo/b.txt\n"));
        assert_eq!(list(&usb)[0].original, Some(work.join("b.txt")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn virt_17_20_listing_with_origin_and_date() {
        let (root, dir, _) = setup("list");
        plant(
            &dir,
            "foto.2.jpg",
            Some("[Trash Info]\nPath=/home/ana/foto.jpg\nDeletionDate=2026-01-02T03:04:05\n"),
        );
        plant(&dir, ".oculto", Some("[Trash Info]\nPath=/home/ana/.oculto\n"));
        plant(&dir, "huérfano", None);
        std::fs::create_dir(dir.files.join("carpeta")).unwrap();
        write(&dir.files.join("carpeta/dentro.txt"), "x");
        let mut listed = list(&dir);
        listed.sort_by(|a, b| a.name.cmp(&b.name));
        let seen: Vec<(String, Option<PathBuf>, bool)> = listed
            .iter()
            .map(|i| (i.name.to_string_lossy().into_owned(), i.original.clone(), i.deleted.is_some()))
            .collect();
        assert_eq!(
            seen,
            [
                (".oculto".to_string(), Some(PathBuf::from("/home/ana/.oculto")), false),
                ("carpeta".to_string(), None, false),
                ("foto.2.jpg".to_string(), Some(PathBuf::from("/home/ana/foto.jpg")), true),
                ("huérfano".to_string(), None, false),
            ]
        );
        // The name it had, not the one the trash gave it.
        assert_eq!(
            (listed[2].display_name(), listed[3].display_name()),
            ("foto.jpg".to_string(), "huérfano".to_string())
        );
        assert_eq!(listed[2].path, dir.files.join("foto.2.jpg"));
        assert_eq!(
            listed[2].deleted,
            Some(Local.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).earliest().unwrap().timestamp())
        );
        // SID-02: full with anything in it; a trash never made is empty.
        assert!(!is_empty(&dir));
        let never = TrashDir::home(&root.join("no-hay"));
        assert!(is_empty(&never) && list(&never).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn ops_43_restore_to_where_it_was() {
        let (root, dir, work) = setup("restore");
        let control = Control::default();
        let now = local(2026, 12, 18, 10);
        // Its folder is gone: it is made again.
        let deep = write(&work.join("a/b/nota.txt"), "nota");
        let item = put(&dir, &deep, now).unwrap();
        std::fs::remove_dir_all(work.join("a")).unwrap();
        assert_eq!(restore(&item, Lang::Es, &control), Ok(deep.clone()));
        assert_eq!(std::fs::read(&deep).unwrap(), b"nota");
        assert!(!item.info.exists() && !item.path.exists());
        // Something took its place: both stay, the one coming back with a free name.
        let item = put(&dir, &deep, now).unwrap();
        write(&deep, "la nueva");
        let back = restore(&item, Lang::Es, &control).unwrap();
        assert_eq!(back, work.join("a/b/nota (copia).txt"));
        assert_eq!(
            (std::fs::read(&deep).unwrap(), std::fs::read(&back).unwrap()),
            (b"la nueva".to_vec(), b"nota".to_vec())
        );
        assert!(names(&dir.files).is_empty() && names(&dir.info).is_empty());
        // A whole folder comes back with what it had.
        write(&work.join("carpeta/dentro/x.txt"), "x");
        let item = put(&dir, &work.join("carpeta"), now).unwrap();
        assert_eq!(restore(&item, Lang::Es, &control), Ok(work.join("carpeta")));
        assert_eq!(std::fs::read(work.join("carpeta/dentro/x.txt")).unwrap(), b"x");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn ops_43_restore_says_what_went_wrong() {
        let (root, dir, work) = setup("restore-errors");
        let control = Control::default();
        // No `.trashinfo`: nobody knows where it came from, and it stays.
        plant(&dir, "huérfano", None);
        let orphan = list(&dir).remove(0);
        assert_eq!(restore(&orphan, Lang::Es, &control), Err("No se sabe de dónde vino «huérfano».".to_string()));
        assert!(orphan.path.exists());
        // It cannot go back (a file is where its folder was): it stays in
        // the trash with its `.trashinfo`, to be tried again.
        write(&work.join("estorbo"), "soy un archivo");
        let info = format!("[Trash Info]\nPath={}/estorbo/dentro.txt\nDeletionDate=2026-01-01T00:00:00\n", work.display());
        plant(&dir, "dentro.txt", Some(&info));
        let stuck = list(&dir).into_iter().find(|i| i.name == "dentro.txt").unwrap();
        let error = restore(&stuck, Lang::Es, &control).unwrap_err();
        assert!(error.starts_with("No se pudo restaurar «dentro.txt»: "), "{error}");
        assert!(stuck.path.exists() && stuck.info.exists());
        assert_eq!(restore_title(std::slice::from_ref(&stuck), Lang::Es), "Restaurando «dentro.txt»");
        assert_eq!(restore_title(&[stuck.clone(), orphan], Lang::En), "Restoring 2 items");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// FALLO-35: what went to another disk's trash comes back too.
    #[test]
    fn fallo_35_the_trash_of_another_disk() {
        let root = temp("volume");
        let usb = root.join("usb");
        // `.Trash-1000` of the disk, and `.Trash/1000`, which needs the sticky bit.
        let own = usb.join(".Trash-1000");
        std::fs::create_dir_all(own.join("files")).unwrap();
        std::fs::create_dir_all(usb.join(".Trash/1000/files")).unwrap();
        let found = volume_dirs(&usb, 1000);
        assert_eq!(found, [TrashDir::volume(&usb, &own)]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(usb.join(".Trash"), std::fs::Permissions::from_mode(0o1777)).unwrap();
            assert_eq!(
                volume_dirs(&usb, 1000),
                [TrashDir::volume(&usb, &usb.join(".Trash/1000")), TrashDir::volume(&usb, &own)]
            );
        }
        assert!(volume_dirs(&usb, 1001).is_empty());
        // Thrown away there, listed with its place on the disk, and restored.
        let file = write(&usb.join("fotos/a.jpg"), "a");
        let item = put(&found[0], &file, local(2026, 12, 18, 10)).unwrap();
        let listed = list(&found[0]);
        assert_eq!(listed, [item]);
        assert_eq!(restore(&listed[0], Lang::Es, &Control::default()), Ok(file.clone()));
        assert!(file.exists() && names(&own.join("info")).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn ops_45_deleting_one_item_for_good() {
        let (root, dir, work) = setup("delete");
        let now = local(2026, 12, 18, 10);
        let a = put(&dir, &write(&work.join("a.txt"), "a"), now).unwrap();
        write(&work.join("carpeta/x.txt"), "x");
        let folder = put(&dir, &work.join("carpeta"), now).unwrap();
        let stays = put(&dir, &write(&work.join("se queda.txt"), "b"), now).unwrap();
        assert_eq!(delete(&[a, folder], Lang::Es, &Control::default()), Vec::<String>::new());
        assert_eq!(names(&dir.files), ["se queda.txt"]);
        assert_eq!(names(&dir.info), ["se queda.txt.trashinfo"]);
        // Flaw 10 of part D: a job that is stopped deletes no `.trashinfo`.
        let stopped = Control::default();
        stopped.cancel();
        assert!(!delete(std::slice::from_ref(&stays), Lang::Es, &stopped).is_empty());
        assert!(stays.path.exists() && stays.info.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn ops_44_emptying_the_trash() {
        let (root, dir, work) = setup("empty");
        let now = local(2026, 12, 18, 10);
        put(&dir, &write(&work.join("a.txt"), "a"), now).unwrap();
        write(&work.join("carpeta/sub/x.txt"), "x");
        put(&dir, &work.join("carpeta"), now).unwrap();
        plant(&dir, ".oculto", Some("[Trash Info]\nPath=/x/.oculto\n"));
        plant(&dir, "huérfano", None);
        // A `.trashinfo` whose item is no longer there goes as well.
        write(&dir.info_file(OsStr::new("ya no está")), "[Trash Info]\nPath=/x/ya no está\n");
        // What the trash keeps for itself is not Luna's to delete.
        write(&dir.files.parent().unwrap().join("directorysizes"), "");
        let outside = write(&work.join("fuera.txt"), "no se toca");
        assert_eq!(empty(&dir, Lang::Es, &Control::default()), Vec::<String>::new());
        assert!(names(&dir.files).is_empty() && names(&dir.info).is_empty() && is_empty(&dir));
        assert!(outside.exists() && dir.files.parent().unwrap().join("directorysizes").exists());
        assert_eq!(empty_title(Lang::Es), "Vaciando la papelera");
        // Emptying an empty trash, or one that was never made, is no error.
        assert!(empty(&dir, Lang::Es, &Control::default()).is_empty());
        assert!(empty(&TrashDir::home(&root.join("no-hay")), Lang::Es, &Control::default()).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn ops_44_a_link_in_the_trash_is_deleted_not_followed() {
        let (root, dir, work) = setup("empty-link");
        let kept = write(&work.join("importante/datos.txt"), "datos");
        std::fs::create_dir_all(&dir.files).unwrap();
        std::os::unix::fs::symlink(work.join("importante"), dir.files.join("enlace")).unwrap();
        write(
            &dir.info_file(OsStr::new("enlace")),
            "[Trash Info]\nPath=/x/enlace\nDeletionDate=2000-01-01T00:00:00\n",
        );
        // Another with no `.trashinfo`, which never expires: one goes by
        // expiry, the other by emptying.
        std::os::unix::fs::symlink(work.join("importante"), dir.files.join("otro")).unwrap();
        assert_eq!(expire(&dir, 7, local(2026, 12, 18, 10)), 1);
        assert_eq!(names(&dir.files), ["otro"]);
        assert!(empty(&dir, Lang::Es, &Control::default()).is_empty());
        assert!(names(&dir.files).is_empty());
        assert_eq!(std::fs::read(&kept).unwrap(), b"datos");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn ops_46_the_expiry_setting() {
        use luna_core::settings::Ini;
        assert_eq!(days_setting(&Ini::default()), 0);
        assert_eq!(days_setting(&Ini::parse("[behavior]\ntrashDays=30\n")), 30);
        assert_eq!(days_setting(&Ini::parse("[behavior]\ntrashDays=99999\n")), 3650);
        assert_eq!(days_setting(&Ini::parse("[behavior]\ntrashDays=-4\n")), 0);
        assert_eq!(day_choices(30), [0, 7, 30, 60, 90]);
        assert_eq!(day_choices(45), [0, 7, 30, 60, 90, 45]);
        assert_eq!(days_label(0, Lang::Es), "Nunca");
        assert_eq!(days_label(30, Lang::Es), "Lo que lleve más de 30 días");
        assert_eq!(days_label(7, Lang::En), "What has been there for more than 7 days");
        assert_eq!((FIRST_CHECK.as_secs(), CHECK_EVERY.as_secs()), (20, 6 * 3600));
        // Never means never, also for every trash at once.
        assert_eq!(expire_all(0, i64::MAX), 0);
    }

    #[test]
    fn ops_47_expiry_after_n_days() {
        let (root, dir, _) = setup("expire");
        let now = local(2026, 12, 18, 12);
        let info = |name: &str, date: &str| format!("[Trash Info]\nPath=/x/{name}\n{date}");
        plant(&dir, "vieja.txt", Some(&info("vieja.txt", "DeletionDate=2026-11-01T00:00:00\n")));
        plant(&dir, ".oculta-vieja", Some(&info(".oculta-vieja", "DeletionDate=2020-01-01T00:00:00\n")));
        // Exactly 30 days ago: no later than the limit, so it goes.
        plant(&dir, "justa.txt", Some(&info("justa.txt", "DeletionDate=2026-11-18T12:00:00\n")));
        plant(&dir, "reciente.txt", Some(&info("reciente.txt", "DeletionDate=2026-11-18T12:00:01\n")));
        plant(&dir, "sin-fecha.txt", Some(&info("sin-fecha.txt", "")));
        plant(&dir, "fecha-rara.txt", Some(&info("fecha-rara.txt", "DeletionDate=el otro día\n")));
        plant(&dir, "sin-info.txt", None);
        // A whole folder goes with what it holds.
        std::fs::create_dir_all(dir.files.join("carpeta/sub")).unwrap();
        write(&dir.files.join("carpeta/sub/x.txt"), "x");
        write(&dir.info_file(OsStr::new("carpeta")), &info("carpeta", "DeletionDate=2026-01-01T00:00:00\n"));
        // An old `.trashinfo` whose item is already gone goes too.
        write(
            &dir.info_file(OsStr::new("ya no está")),
            &info("ya no está", "DeletionDate=2026-01-01T00:00:00\n"),
        );
        // 0 is «never».
        assert_eq!(expire(&dir, 0, now), 0);
        assert_eq!(names(&dir.files).len(), 8);
        assert_eq!(expire(&dir, 30, now), 5);
        assert_eq!(names(&dir.files), ["fecha-rara.txt", "reciente.txt", "sin-fecha.txt", "sin-info.txt"]);
        assert_eq!(
            names(&dir.info),
            ["fecha-rara.txt.trashinfo", "reciente.txt.trashinfo", "sin-fecha.txt.trashinfo"]
        );
        // Nothing more to do the second time; a trash never made is fine.
        assert_eq!(expire(&dir, 30, now), 0);
        assert_eq!(expire(&TrashDir::home(&root.join("no-hay")), 30, now), 0);
        // A second later, the next one is due.
        assert_eq!(expire(&dir, 30, now + 1), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The `.trashinfo` goes only if the item did (OPS-47).
    #[cfg(unix)]
    #[test]
    fn ops_47_what_cannot_be_deleted_keeps_its_trashinfo() {
        use std::os::unix::fs::PermissionsExt;
        let (root, dir, _) = setup("expire-stuck");
        std::fs::create_dir_all(dir.files.join("cerrada")).unwrap();
        write(&dir.files.join("cerrada/x.txt"), "x");
        write(
            &dir.info_file(OsStr::new("cerrada")),
            "[Trash Info]\nPath=/x/cerrada\nDeletionDate=2000-01-01T00:00:00\n",
        );
        std::fs::set_permissions(dir.files.join("cerrada"), std::fs::Permissions::from_mode(0o500)).unwrap();
        // Root deletes it anyway: there is nothing to check then.
        let stuck = std::fs::remove_file(dir.files.join("cerrada/x.txt")).is_err();
        if stuck {
            assert_eq!(expire(&dir, 1, local(2026, 12, 18, 12)), 0);
            assert!(dir.info_file(OsStr::new("cerrada")).exists() && dir.files.join("cerrada/x.txt").exists());
        }
        std::fs::set_permissions(dir.files.join("cerrada"), std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }
}
