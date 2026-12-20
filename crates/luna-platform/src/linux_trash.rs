//! Caducidad de la papelera según la especificación freedesktop: lee los `.trashinfo` de la
//! papelera personal y de las de cada disco montado, y borra lo que tiene más días.

use chrono::{DateTime, Days, Local, NaiveDateTime, TimeZone};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf};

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

/// Devuelve la ruta original y la fecha de borrado de un `.trashinfo`.
/// `top` es el punto de montaje cuando el `.trashinfo` es de una papelera de disco.
pub fn parse_info(text: &str, top: Option<&Path>) -> (Option<PathBuf>, Option<i64>) {
    let (mut path, mut date) = (None, None);
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("Path=") {
            if path.is_none() {
                path = Some(PathBuf::from(std::ffi::OsString::from_vec(percent_decode(value))));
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
        } else if p.components().all(|c| matches!(c, Component::Normal(_))) {
            top.map(|top| top.join(p))
        } else {
            None
        }
    });
    (original, date)
}

fn days_before(now: i64, days: u32) -> i64 {
    Local
        .timestamp_opt(now, 0)
        .earliest()
        .and_then(|t| t.checked_sub_days(Days::new(u64::from(days))))
        .map_or(now - i64::from(days) * 86_400, |t| t.timestamp())
}

fn info_files(info: &Path) -> Vec<PathBuf> {
    let Ok(items) = std::fs::read_dir(info) else {
        return Vec::new();
    };
    items
        .flatten()
        .map(|i| i.path())
        .filter(|p| p.extension() == Some(OsStr::new("trashinfo")) && p.file_stem().is_some())
        .collect()
}

/// Borra lo caducado en una carpeta de papelera (`root/files` y `root/info`).
fn expire_dir(root: &Path, days: u32, now: i64) -> usize {
    if days == 0 {
        return 0;
    }
    let files = root.join("files");
    let info = root.join("info");
    let limit = days_before(now, days);
    let mut gone = 0;
    for info_file in info_files(&info) {
        let Ok(bytes) = std::fs::read(&info_file) else {
            continue;
        };
        let (_, date) = parse_info(&String::from_utf8_lossy(&bytes), None);
        if date.is_none_or(|d| d > limit) {
            continue;
        }
        let Some(name) = info_file.file_stem() else {
            continue;
        };
        let item = files.join(name);
        let removed = match std::fs::symlink_metadata(&item) {
            Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&item),
            Ok(_) => std::fs::remove_file(&item),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        };
        if removed.is_ok() && std::fs::remove_file(&info_file).is_ok() {
            gone += 1;
        }
    }
    gone
}

fn volume_dirs(top: &Path, uid: u32) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let shared = top.join(".Trash");
    use std::os::unix::fs::MetadataExt;
    let safe = std::fs::symlink_metadata(&shared).is_ok_and(|m| m.is_dir() && m.mode() & 0o1000 != 0);
    if safe {
        out.push(shared.join(uid.to_string()));
    }
    out.push(top.join(format!(".Trash-{uid}")));
    out.into_iter()
        .filter(|d| std::fs::symlink_metadata(d).is_ok_and(|m| m.is_dir()) && d.join("files").is_dir())
        .collect()
}

fn system_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").filter(|s| !s.is_empty()).map(|h| PathBuf::from(h).join(".local/share")));
    if let Some(data) = data {
        out.push(data.join("Trash"));
    }
    let uid = rustix::process::getuid().as_raw();
    for drive in crate::drives() {
        for dir in volume_dirs(&drive.root, uid) {
            if !out.iter().any(|o| o == &dir) {
                out.push(dir);
            }
        }
    }
    out
}

pub fn expire_recycled(days: i64) -> usize {
    if days <= 0 {
        return 0;
    }
    let days = days.min(u32::MAX as i64) as u32;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    system_dirs().iter().map(|d| expire_dir(d, days, now)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-trash-expire-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn parse_info_decodes_paths_and_dates() {
        let text = "[Trash Info]\nPath=/home/ana/Mis%20cosas/a%C3%B1o%201.txt\nDeletionDate=2026-12-18T10:30:00\n";
        let (path, date) = parse_info(text, None);
        assert_eq!(path.unwrap().to_string_lossy(), "/home/ana/Mis cosas/año 1.txt");
        assert!(date.is_some());
        assert_eq!(parse_info("Path=fotos/a.jpg\n", Some(Path::new("/media/usb"))).0, Some(PathBuf::from("/media/usb/fotos/a.jpg")));
        assert_eq!(parse_info("Path=../../etc/passwd\n", Some(Path::new("/media/usb"))).0, None);
        assert_eq!(parse_info("Path=fotos/a.jpg\n", None).0, None);
        assert_eq!(parse_info("Path=\nDeletionDate=ayer\n", None), (None, None));
        assert_eq!(deletion_date("1970-01-02T00:00:00Z"), Some(86_400));
    }

    #[test]
    fn expires_only_old_items_and_their_trashinfo() {
        let root = temp("dir");
        let files = root.join("files");
        let info = root.join("info");
        std::fs::create_dir_all(&files).unwrap();
        std::fs::create_dir_all(&info).unwrap();
        let make = |name: &str, date: &str| {
            std::fs::write(files.join(name), b"x").unwrap();
            std::fs::write(info.join(format!("{name}.trashinfo")), format!("[Trash Info]\nPath=/{name}\nDeletionDate={date}\n")).unwrap();
        };
        make("viejo.txt", "2000-01-01T00:00:00");
        make("nuevo.txt", "2099-01-01T00:00:00");
        // Un enlace dentro de la papelera se borra sin seguirse.
        let target = root.join("fuera");
        std::fs::write(&target, b"no").unwrap();
        std::os::unix::fs::symlink(&target, files.join("enlace")).unwrap();
        std::fs::write(info.join("enlace.trashinfo"), "[Trash Info]\nPath=/enlace\nDeletionDate=2000-01-01T00:00:00\n").unwrap();
        let now = 2_000_000_000;
        assert_eq!(expire_dir(&root, 30, now), 2);
        assert!(!files.join("viejo.txt").exists());
        assert!(!info.join("viejo.txt.trashinfo").exists());
        assert!(!files.join("enlace").exists());
        assert!(target.exists());
        assert!(files.join("nuevo.txt").exists());
        assert!(info.join("nuevo.txt.trashinfo").exists());
        // 0 días es nunca.
        assert_eq!(expire_dir(&root, 0, now), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn volume_dirs_respects_sticky_shared_trash() {
        let root = temp("volume");
        let uid = 4242;
        let own = root.join(format!(".Trash-{uid}"));
        std::fs::create_dir_all(own.join("files")).unwrap();
        assert_eq!(volume_dirs(&root, uid), [own.clone()]);
        let shared = root.join(".Trash");
        std::fs::create_dir_all(shared.join(uid.to_string()).join("files")).unwrap();
        // Sin sticky no se cree que es la papelera compartida.
        assert_eq!(volume_dirs(&root, uid), [own.clone()]);
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o1777)).unwrap();
        assert_eq!(volume_dirs(&root, uid), [root.join(format!(".Trash/{uid}")), own]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
