//! One item of a folder and how a folder is listed (MOD-01 to MOD-04).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// A file name is not text (GEN-08): it is kept as the system gave it and
/// only turned into text to show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: OsString,
    pub path: PathBuf,
    /// A folder, or a link to one (MOD-02).
    pub is_dir: bool,
    pub is_link: bool,
    /// A link whose target is not there, or an item that could not be read at all (MOD-03).
    pub broken: bool,
    pub hidden: bool,
    /// Bytes of a file. A folder has none.
    pub size: Option<u64>,
    /// How many items a folder has (hidden ones too); `None` until counted
    /// or when it cannot be read.
    pub items: Option<u64>,
    /// Unix permission bits and file type (`st_mode`), the target's for a
    /// link; 0 where the system has none.
    pub mode: u32,
    /// The owner's number; `None` where the system has none.
    pub uid: Option<u32>,
    /// The group that owns it (ICO-10), where there are groups.
    pub gid: Option<u32>,
    /// Seconds since 1970; 0 when unknown.
    pub mtime: i64,
    pub link_target: Option<PathBuf>,
}

impl Entry {
    /// The name as text, for showing it.
    pub fn display_name(&self) -> String {
        self.name.to_string_lossy().into_owned()
    }

    /// What the Size column sorts by: bytes, a folder's number of items, and
    /// -1 for what is not known (MOD-43).
    pub fn sort_size(&self) -> i64 {
        let v = if self.is_dir { self.items } else { self.size };
        v.map(|s| s.min(i64::MAX as u64) as i64).unwrap_or(-1)
    }

    /// The extension in lower case, without the dot; empty if there is none.
    pub fn extension(&self) -> String {
        Path::new(&self.name)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    }

    /// May the owner run it? (ICO-11)
    pub fn executable(&self) -> bool {
        !self.is_dir && self.mode & 0o100 != 0
    }

    /// ICO-10: may the user `me` read it (a folder: list it and go in)? Only
    /// from the bits and the owner the listing already has; nothing is
    /// opened. The item's group is not kept, so a user who is not the owner
    /// is refused only when neither its group nor the others may: never an
    /// emblem on what may be readable. Root reads everything; where the
    /// system has no such bits (`mode` 0, no owner) everything is readable,
    /// and so is a broken link (it has its own look).
    pub fn readable_by(&self, me: Option<u32>, groups: &[u32]) -> bool {
        let (Some(me), Some(owner)) = (me, self.uid) else { return true };
        if self.broken || self.mode == 0 || me == 0 {
            return true;
        }
        let need = if self.is_dir { 0o5 } else { 0o4 };
        // As the system decides it: the owner's bits, else the group's if
        // the user is in it, else the others' — only one of them.
        let shift = if owner == me {
            6
        } else if self.gid.is_some_and(|g| groups.contains(&g)) {
            3
        } else {
            0
        };
        (self.mode >> shift) & need == need
    }

    /// Reads one item. It never fails: what cannot be read comes back `broken` (MOD-03).
    pub fn read(path: &Path) -> Entry {
        let name = path.file_name().map(OsString::from).unwrap_or_else(|| path.as_os_str().to_owned());
        let mut e = Entry {
            hidden: is_hidden_name(&name),
            name,
            path: path.to_owned(),
            is_dir: false,
            is_link: false,
            broken: false,
            size: None,
            items: None,
            mode: 0,
            uid: None,
            gid: None,
            mtime: 0,
            link_target: None,
        };
        let Ok(own) = std::fs::symlink_metadata(path) else {
            e.broken = true;
            return e;
        };
        e.hidden = e.hidden || hidden_attribute(&own);
        let mut meta = own;
        if meta.file_type().is_symlink() {
            e.is_link = true;
            e.link_target = std::fs::read_link(path).ok();
            // Size, date and "is a folder" are the target's (MOD-02).
            match std::fs::metadata(path) {
                Ok(target) => meta = target,
                Err(_) => e.broken = true,
            }
        }
        e.is_dir = meta.is_dir();
        e.mode = mode_of(&meta);
        e.uid = uid_of(&meta);
        e.gid = gid_of(&meta);
        if !e.is_dir {
            e.size = Some(meta.len());
        }
        e.mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        e
    }
}

#[cfg(unix)]
fn mode_of(meta: &std::fs::Metadata) -> u32 {
    use std::os::unix::fs::MetadataExt;
    meta.mode()
}

#[cfg(not(unix))]
fn mode_of(_meta: &std::fs::Metadata) -> u32 {
    0
}

#[cfg(unix)]
fn uid_of(meta: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.uid())
}

#[cfg(not(unix))]
fn uid_of(_meta: &std::fs::Metadata) -> Option<u32> {
    None
}

#[cfg(unix)]
fn gid_of(meta: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.gid())
}

#[cfg(not(unix))]
fn gid_of(_meta: &std::fs::Metadata) -> Option<u32> {
    None
}

/// How many items a folder has, hidden ones included; `None` if it cannot be read.
pub fn count_items(dir: &Path) -> Option<u64> {
    Some(std::fs::read_dir(dir).ok()?.count() as u64)
}

/// Hidden by name: it starts with a dot (MOD-04).
fn is_hidden_name(name: &std::ffi::OsStr) -> bool {
    name.as_encoded_bytes().first() == Some(&b'.')
}

/// On Windows, hidden is also the file's attribute (WIN32-07).
#[cfg(windows)]
fn hidden_attribute(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}

#[cfg(not(windows))]
fn hidden_attribute(_meta: &std::fs::Metadata) -> bool {
    false
}

/// The items of a folder, in the order the system gives them. `.` and `..`
/// are never listed. Fails only if the folder itself cannot be read. Folders
/// come without their item count: see `count_items`.
pub fn list_dir(dir: &Path) -> std::io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    // One item that fails does not hide the rest.
    for item in std::fs::read_dir(dir)?.flatten() {
        out.push(Entry::read(&item.path()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-core-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn mod_04_lists_everything_but_dot_entries() {
        let d = temp("list");
        std::fs::write(d.join("a.txt"), b"hola").unwrap();
        std::fs::write(d.join(".oculto"), b"").unwrap();
        std::fs::write(d.join("con espacio y ñ.txt"), b"").unwrap();
        std::fs::create_dir(d.join("sub")).unwrap();
        let mut v = list_dir(&d).unwrap();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        let names: Vec<String> = v.iter().map(Entry::display_name).collect();
        assert_eq!(names, [".oculto", "a.txt", "con espacio y ñ.txt", "sub"]);
        assert!(v[0].hidden && !v[1].hidden);
        assert_eq!(v[1].size, Some(4));
        assert!(v[3].is_dir && v[3].size.is_none());
        assert_eq!(count_items(&d), Some(4));
        assert_eq!(v[1].extension(), "txt");
        assert!(v[1].mtime > 0);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn mod_02_links_take_the_target_and_broken_ones_are_kept() {
        let d = temp("links");
        std::fs::create_dir(d.join("real")).unwrap();
        std::os::unix::fs::symlink("real", d.join("a-carpeta")).unwrap();
        std::os::unix::fs::symlink("no-existe", d.join("roto")).unwrap();
        let dir_link = Entry::read(&d.join("a-carpeta"));
        assert!(dir_link.is_link && dir_link.is_dir && !dir_link.broken);
        assert_eq!(dir_link.link_target.as_deref(), Some(Path::new("real")));
        let broken = Entry::read(&d.join("roto"));
        assert!(broken.is_link && broken.broken && !broken.is_dir);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn gen_08_names_that_are_not_utf8_survive() {
        use std::os::unix::ffi::OsStrExt;
        let d = temp("bytes");
        let raw = std::ffi::OsStr::from_bytes(b"caf\xe9.txt");
        if std::fs::write(d.join(raw), b"x").is_err() {
            return; // a file system that refuses such names
        }
        let v = list_dir(&d).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name.as_bytes(), b"caf\xe9.txt");
        assert!(v[0].path.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// ICO-10: who may read what, by the bits, the owner and the group,
    /// as the system decides it (Luna's `FsModel::mayRead`).
    #[test]
    fn ico_10_readable_by_the_bits_the_owner_and_the_group() {
        let e = |is_dir: bool, mode: u32, uid: u32, gid: u32| Entry {
            is_dir,
            mode,
            uid: Some(uid),
            gid: Some(gid),
            broken: false,
            ..Entry::read(Path::new("/no/existe/de/ninguna/manera"))
        };
        let (me, mine) = (Some(1000), &[100, 27][..]);
        // The owner: its own bits, whatever the others may.
        assert!(e(false, 0o100400, 1000, 0).readable_by(me, mine));
        assert!(!e(false, 0o100044, 1000, 100).readable_by(me, mine));
        // A folder needs r and x.
        assert!(e(true, 0o40700, 1000, 0).readable_by(me, mine));
        assert!(!e(true, 0o40600, 1000, 0).readable_by(me, mine));
        assert!(!e(true, 0o40300, 1000, 0).readable_by(me, mine));
        // Someone else's, of one of my groups: the group's bits only.
        assert!(e(false, 0o100640, 0, 27).readable_by(me, mine));
        assert!(!e(false, 0o100604, 0, 27).readable_by(me, mine), "the group may not, so neither may I");
        // Someone else's, of a group I am not in: the others' bits only.
        assert!(e(false, 0o100604, 0, 5).readable_by(me, mine));
        assert!(!e(false, 0o100640, 0, 5).readable_by(me, mine));
        assert!(!e(false, 0o100600, 0, 5).readable_by(me, mine));
        assert!(!e(true, 0o40744, 0, 5).readable_by(me, mine));
        // Root reads everything; no bits or no user: no emblem; nor on a broken link.
        assert!(e(false, 0o100000, 1000, 0).readable_by(Some(0), &[]));
        assert!(e(false, 0, 1000, 0).readable_by(me, mine));
        assert!(e(false, 0o100000, 1000, 0).readable_by(None, &[]));
        let mut broken = e(false, 0o100000, 1000, 0);
        broken.broken = true;
        assert!(broken.readable_by(me, mine));
    }

    /// ICO-10: a real file whose owner took away its own reading, read
    /// back from the disk as the listing does.
    #[cfg(unix)]
    #[test]
    fn ico_10_a_file_without_reading() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let d = temp("ilegible");
        let f = d.join("secreto.txt");
        std::fs::write(&f, b"x").unwrap();
        let me = Some(std::fs::metadata(&f).unwrap().uid());
        assert!(Entry::read(&f).readable_by(me, &[]));
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o200)).unwrap();
        let e = Entry::read(&f);
        assert!(!e.readable_by(me, &[]) || me == Some(0));
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn mod_03_an_unreadable_item_is_listed_as_broken() {
        let e = Entry::read(Path::new("/no/existe/de/ninguna/manera"));
        assert!(e.broken && !e.is_dir && e.mtime == 0);
    }
}
