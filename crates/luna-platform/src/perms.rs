//! Owner, group and permission bits of files, for Properties → Permisos
//! (PRO-10 to PRO-18), and the space of the volume a file is on (PRO-07).
//!
//! Only Unix has these bits: elsewhere [`owner`] is `None` and the window
//! hides the tab; changing them is an error.

use std::path::Path;

/// Who a file belongs to and its bits (`st_mode`, the type included).
/// Of the target, for a link: what `chmod` changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub uid: u32,
    pub gid: u32,
    pub mode: u32,
}

#[cfg(unix)]
pub fn owner(path: &Path) -> Option<Owner> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = std::fs::metadata(path).ok()?;
    Some(Owner {
        uid: meta.uid(),
        gid: meta.gid(),
        mode: meta.mode(),
    })
}

#[cfg(not(unix))]
pub fn owner(_path: &Path) -> Option<Owner> {
    None
}

/// The user Luna runs as.
#[cfg(unix)]
pub fn current_uid() -> Option<u32> {
    Some(uzers::get_current_uid())
}

#[cfg(not(unix))]
pub fn current_uid() -> Option<u32> {
    None
}

/// ICO-10: the groups the user is in (the main one and the others).
#[cfg(unix)]
pub fn current_groups() -> Vec<u32> {
    let mut groups: Vec<u32> = rustix::process::getgroups().unwrap_or_default().into_iter().map(|g| g.as_raw()).collect();
    groups.push(rustix::process::getegid().as_raw());
    groups
}

#[cfg(not(unix))]
pub fn current_groups() -> Vec<u32> {
    Vec::new()
}

#[cfg(unix)]
pub fn group_name(gid: u32) -> Option<String> {
    uzers::get_group_by_gid(gid).map(|g| g.name().to_string_lossy().into_owned())
}

#[cfg(not(unix))]
pub fn group_name(_gid: u32) -> Option<String> {
    None
}

/// PRO-10: the groups the user is in (at most 128), by number.
#[cfg(unix)]
pub fn user_groups() -> Vec<(u32, String)> {
    let mut v: Vec<(u32, String)> = uzers::group_access_list()
        .unwrap_or_default()
        .into_iter()
        .map(|g| (g.gid(), g.name().to_string_lossy().into_owned()))
        .collect();
    v.sort();
    v.dedup_by_key(|g| g.0);
    v.truncate(128);
    v
}

#[cfg(not(unix))]
pub fn user_groups() -> Vec<(u32, String)> {
    Vec::new()
}

/// Sets the bits of `mode & 0o7777`.
#[cfg(unix)]
pub fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & 0o7777))
}

#[cfg(not(unix))]
pub fn set_mode(_path: &Path, _mode: u32) -> std::io::Result<()> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "no permission bits here"))
}

/// PRO-10: `chown(-1, gid)`.
#[cfg(unix)]
pub fn set_group(path: &Path, gid: u32) -> std::io::Result<()> {
    std::os::unix::fs::chown(path, None, Some(gid))
}

#[cfg(not(unix))]
pub fn set_group(_path: &Path, _gid: u32) -> std::io::Result<()> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "no groups here"))
}

/// PRO-16: `new = ((now & 07777) | set) & !clear`. With `recursive`, also
/// everything inside a folder, hidden too; what is not a folder there gets
/// no execution added (`set & !0111`), though it keeps the one it had
/// unless that is cleared. Links are never followed nor changed. Returns
/// the first error; the rest goes on.
pub fn change_mode(path: &Path, set: u32, clear: u32, recursive: bool) -> std::io::Result<()> {
    let mut first: Option<std::io::Error> = None;
    let mut apply = |p: &Path, set: u32| {
        let Some(now) = owner(p) else { return };
        let new = ((now.mode & 0o7777) | set) & !clear;
        if new != now.mode & 0o7777 {
            if let Err(e) = set_mode(p, new) {
                first.get_or_insert(e);
            }
        }
    };
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) && recursive {
        return Ok(()); // the folder itself is a link: what it holds is not this folder's
    }
    apply(path, set);
    if recursive && path.is_dir() {
        let mut stack = vec![path.to_owned()];
        while let Some(dir) = stack.pop() {
            let Ok(items) = std::fs::read_dir(&dir) else { continue };
            for item in items.flatten() {
                let p = item.path();
                let Ok(kind) = item.file_type() else { continue };
                if kind.is_symlink() {
                    continue;
                }
                if kind.is_dir() {
                    apply(&p, set);
                    stack.push(p);
                } else {
                    apply(&p, set & !0o111);
                }
            }
        }
    }
    match first {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// PRO-07, «Espacio libre:»: what the user can still write, the size, and
/// the name of the volume `path` is on (the one with the longest mount
/// point that holds it).
pub fn space(path: &Path) -> Option<(u64, u64, String)> {
    let list = sysinfo::Disks::new_with_refreshed_list();
    let disk = list
        .list()
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())?;
    let mut name = disk.name().to_string_lossy().into_owned();
    if name.is_empty() || name.starts_with('/') {
        name = disk.mount_point().to_string_lossy().into_owned();
    }
    Some((disk.available_space(), disk.total_space(), name))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn pro_16_changing_bits_and_inside_a_folder() {
        let base = std::env::temp_dir().join(format!("luna-perms-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("d/sub")).unwrap();
        std::fs::write(base.join("d/f"), b"x").unwrap();
        std::fs::write(base.join("d/sub/g"), b"x").unwrap();
        std::os::unix::fs::symlink(base.join("d/f"), base.join("d/link")).unwrap();
        set_mode(&base.join("d/f"), 0o644).unwrap();
        set_mode(&base.join("d/sub/g"), 0o744).unwrap();
        set_mode(&base.join("d/sub"), 0o755).unwrap();
        set_mode(&base.join("d"), 0o700).unwrap();
        let mode = |p: &str| owner(&base.join(p)).unwrap().mode & 0o7777;
        // One bit on the folder alone.
        change_mode(&base.join("d"), 0o050, 0, false).unwrap();
        assert_eq!(mode("d"), 0o750);
        assert_eq!(mode("d/f"), 0o644);
        // Inside too: files get no execution added but keep theirs; what
        // is cleared goes everywhere; the link and its target are left.
        change_mode(&base.join("d"), 0o011, 0o040, true).unwrap();
        assert_eq!(mode("d"), 0o711);
        assert_eq!(mode("d/sub"), 0o715);
        assert_eq!(mode("d/f"), 0o604);
        assert_eq!(mode("d/sub/g"), 0o704);
        set_mode(&base.join("d"), 0o755).unwrap();
        assert!(current_uid().is_some());
        assert_eq!(owner(&base.join("d")).unwrap().uid, current_uid().unwrap());
        let _ = std::fs::remove_dir_all(&base);
    }
}
