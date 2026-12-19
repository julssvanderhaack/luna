//! Finding files that are the same (DUP-01 to 08): the search itself and
//! what the window needs to decide which copies go, with no window.
//!
//! Files are compared the cheap way first: only those of one size are
//! looked into, only their first 64 KiB are read, and only those that still
//! agree are read whole (DUP-02).
//!
//! Where Luna could be wrong (flaw 5 of part D, FALLO-05), this is not:
//! - a file that cannot be read whole is never a copy of anything, whether
//!   it fails when opened or halfway, or changes size meanwhile;
//! - several names of one file (hard links) are one copy, and the other
//!   names are told ([`Item::links`]): removing them frees nothing.

use crate::i18n::{tr, Lang};
use blake2::digest::consts::U32;
use blake2::{Blake2b, Digest};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// DUP-02: how much of each file is read before reading any of them whole.
pub const HEAD: u64 = 64 * 1024;
/// DUP-02: files are read this much at a time.
const BLOCK: usize = 1024 * 1024;
/// DUP-04: progress is told every this many files.
const EVERY: u64 = 500;

type Hash = [u8; 32];

/// DUP-04: the two options of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Also hidden files, and what hangs from hidden folders.
    pub include_hidden: bool,
    /// The smallest file looked at, in bytes. Empty files never count,
    /// whatever this says (DUP-01).
    pub min_size: u64,
}

impl Default for Options {
    /// DUP-04: no hidden files, from 1 KB.
    fn default() -> Self {
        Options::from_kb(false, 1)
    }
}

impl Options {
    /// «a partir de N KB», with 1 KB = 1024 bytes.
    pub fn from_kb(include_hidden: bool, kb: u64) -> Options {
        Options {
            include_hidden,
            min_size: kb.saturating_mul(1024),
        }
    }
}

/// One of the files that are the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    /// Seconds since 1970, for the «Modificado» column.
    pub mtime: i64,
    /// Other names of this very file (hard links), which were not counted
    /// as copies: taking them away frees no space.
    pub links: Vec<PathBuf>,
}

/// DUP-03: files with the same content, the oldest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// Bytes of each copy.
    pub size: u64,
    pub copies: Vec<Item>,
}

impl Group {
    /// What removing every copy but one would free.
    pub fn freed(&self) -> u64 {
        self.size.saturating_mul(self.copies.len().saturating_sub(1) as u64)
    }
}

/// How far the search has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// DUP-04: files seen so far while walking, every 500 and at the end.
    Seen(u64),
    /// Files read out of those that share their size with another.
    Compared { done: u64, of: u64 },
}

/// A file that may have a copy.
struct Candidate {
    path: PathBuf,
    modified: SystemTime,
    /// Which file it is, whatever its name (device and inode), where the
    /// system tells.
    id: Option<(u64, u64)>,
    links: Vec<PathBuf>,
}

#[cfg(unix)]
fn file_id(meta: &fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    // With one name only there is nothing to tell apart.
    (meta.nlink() > 1).then(|| (meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn file_id(_meta: &fs::Metadata) -> Option<(u64, u64)> {
    None
}

/// DUP-01, DUP-02, DUP-03: the groups of equal files below `root`, the one
/// that frees the most first. `None` if `cancel` was set: a search that was
/// stopped has no results (DUP-08). It returns when it is over; give it a
/// thread.
pub fn find(root: &Path, options: Options, cancel: &AtomicBool, progress: &mut dyn FnMut(Progress)) -> Option<Vec<Group>> {
    let stopped = || cancel.load(Ordering::Relaxed);
    let least = options.min_size.max(1);

    // By size. A tree, so that the result does not depend on chance.
    let mut by_size: BTreeMap<u64, Vec<Candidate>> = BTreeMap::new();
    let mut seen = 0u64;
    let mut folders = vec![root.to_owned()];
    while let Some(dir) = folders.pop() {
        let Ok(items) = fs::read_dir(&dir) else {
            continue;
        };
        for item in items.flatten() {
            if stopped() {
                return None;
            }
            if !options.include_hidden && crate::search::is_hidden(&item) {
                continue;
            }
            // Of the item itself: a link is neither followed nor counted.
            let Ok(kind) = item.file_type() else {
                continue;
            };
            if kind.is_dir() {
                folders.push(item.path());
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let Ok(meta) = item.metadata() else {
                continue;
            };
            if meta.len() < least {
                continue;
            }
            by_size.entry(meta.len()).or_default().push(Candidate {
                path: item.path(),
                modified: meta.modified().unwrap_or(UNIX_EPOCH),
                id: file_id(&meta),
                links: Vec::new(),
            });
            seen += 1;
            if seen.is_multiple_of(EVERY) {
                progress(Progress::Seen(seen));
            }
        }
    }
    progress(Progress::Seen(seen));

    // Only sizes that two different files share are worth reading.
    let mut sizes: Vec<(u64, Vec<Candidate>)> = Vec::new();
    for (size, files) in by_size {
        let files = one_per_file(files);
        if files.len() >= 2 {
            sizes.push((size, files));
        }
    }
    let of: u64 = sizes.iter().map(|(_, files)| files.len() as u64).sum();
    let mut done = 0u64;
    let mut buf = vec![0u8; BLOCK];
    let mut groups = Vec::new();
    for (size, files) in sizes {
        let mut by_head: HashMap<Hash, Vec<Candidate>> = HashMap::new();
        for file in files {
            if stopped() {
                return None;
            }
            // A file that cannot be read is left out here, for good.
            if let Some(hash) = hash_of(&file.path, size.min(HEAD), false, cancel, &mut buf) {
                by_head.entry(hash).or_default().push(file);
            }
            done += 1;
            if done.is_multiple_of(EVERY) || done == of {
                progress(Progress::Compared { done, of });
            }
        }
        for same_head in by_head.into_values().filter(|v| v.len() >= 2) {
            // The start was all there is: they are the same.
            if size <= HEAD {
                groups.push(group(size, same_head));
                continue;
            }
            let mut by_all: HashMap<Hash, Vec<Candidate>> = HashMap::new();
            for file in same_head {
                if stopped() {
                    return None;
                }
                if let Some(hash) = hash_of(&file.path, size, true, cancel, &mut buf) {
                    by_all.entry(hash).or_default().push(file);
                }
            }
            groups.extend(by_all.into_values().filter(|v| v.len() >= 2).map(|v| group(size, v)));
        }
    }
    if stopped() {
        return None;
    }
    // DUP-03: what frees the most first; then by path, so that two searches
    // give the same list.
    groups.sort_by(|a, b| b.freed().cmp(&a.freed()).then_with(|| a.copies[0].path.cmp(&b.copies[0].path)));
    Some(groups)
}

/// Several names of one file become one candidate that remembers the others.
fn one_per_file(mut files: Vec<Candidate>) -> Vec<Candidate> {
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let mut out: Vec<Candidate> = Vec::new();
    let mut first_of: HashMap<(u64, u64), usize> = HashMap::new();
    for file in files {
        match file.id.and_then(|id| first_of.get(&id).copied()) {
            Some(i) => out[i].links.push(file.path),
            None => {
                if let Some(id) = file.id {
                    first_of.insert(id, out.len());
                }
                out.push(file);
            }
        }
    }
    out
}

/// DUP-03: the oldest first, and by path among those of one date.
fn group(size: u64, mut files: Vec<Candidate>) -> Group {
    files.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| a.path.cmp(&b.path)));
    let copies = files
        .into_iter()
        .map(|f| Item {
            path: f.path,
            mtime: f.modified.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64),
            links: f.links,
        })
        .collect();
    Group { size, copies }
}

/// BLAKE2b-256 of the first `want` bytes of a file, or of all of it with
/// `whole`, when `want` is its size. `None` if the file cannot be opened,
/// fails while being read, or does not have exactly what was expected (it
/// changed meanwhile): what was not read whole is never a copy of anything.
fn hash_of(path: &Path, want: u64, whole: bool, cancel: &AtomicBool, buf: &mut [u8]) -> Option<Hash> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Blake2b::<U32>::new();
    let mut read = 0u64;
    loop {
        // DUP-08, HIL-03: looked at once per block.
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let left = if whole { buf.len() as u64 } else { (want - read).min(buf.len() as u64) };
        if left == 0 {
            break;
        }
        match file.read(&mut buf[..left as usize]) {
            Ok(0) => break,
            Ok(n) => {
                hasher.update(&buf[..n]);
                read += n as u64;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    (read == want).then(|| hasher.finalize().into())
}

// ------------------------------------------------------------------ for the window

/// DUP-05: what is ticked when the search ends: every copy but the oldest
/// of each group.
pub fn all_but_oldest(groups: &[Group]) -> HashSet<PathBuf> {
    groups.iter().flat_map(|g| g.copies.iter().skip(1).map(|c| c.path.clone())).collect()
}

/// DUP-06: may the ticked ones go to the trash? Not with nothing ticked,
/// and not if some group would be left without any of its copies.
pub fn may_trash(groups: &[Group], marked: &HashSet<PathBuf>) -> bool {
    !marked.is_empty() && groups.iter().all(|g| g.copies.iter().any(|c| !marked.contains(&c.path)))
}

/// DUP-06: how many are ticked and how many bytes they are, for
/// «Mover %1 a la papelera (%2)».
pub fn marked_total(groups: &[Group], marked: &HashSet<PathBuf>) -> (usize, u64) {
    let mut total = (0, 0u64);
    for g in groups {
        let n = g.copies.iter().filter(|c| marked.contains(&c.path)).count();
        total = (total.0 + n, total.1.saturating_add(g.size.saturating_mul(n as u64)));
    }
    total
}

/// DUP-07: the list once `gone` went to the trash: without them, and
/// without the groups left with fewer than two.
pub fn without(groups: Vec<Group>, gone: &HashSet<PathBuf>) -> Vec<Group> {
    groups
        .into_iter()
        .filter_map(|mut g| {
            g.copies.retain(|c| !gone.contains(&c.path));
            (g.copies.len() >= 2).then_some(g)
        })
        .collect()
}

/// DUP-04: the line above the list while the search runs.
pub fn searching(progress: Option<Progress>, lang: Lang) -> String {
    match progress {
        Some(Progress::Seen(n)) | Some(Progress::Compared { of: n, .. }) if n > 0 => tr(lang, "Buscando… %1 archivos vistos").replace("%1", &n.to_string()),
        _ => tr(lang, "Buscando…").to_string(),
    }
}

/// DUP-04: the line above the list when the search is over. `iec` is the
/// setting of how sizes are written.
pub fn summary(groups: &[Group], iec: bool, lang: Lang) -> String {
    if groups.is_empty() {
        return tr(lang, "No hay archivos repetidos.").to_string();
    }
    let freed = groups.iter().fold(0u64, |sum, g| sum.saturating_add(g.freed()));
    tr(lang, "%1 grupos de archivos iguales; quitando las copias se liberarían %2.")
        .replace("%1", &groups.len().to_string())
        .replace("%2", &crate::format::size(freed, iec, lang))
}

/// DUP-05: the heading of a group, «3 copias · 1,2 MB cada una».
pub fn heading(group: &Group, iec: bool, lang: Lang) -> String {
    tr(lang, "%1 copias · %2 cada una")
        .replace("%1", &group.copies.len().to_string())
        .replace("%2", &crate::format::size(group.size, iec, lang))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-dupes-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// A file with this content, last changed `age` days ago.
    fn put(path: &Path, content: &[u8], age: u64) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
        let when = SystemTime::now() - Duration::from_secs(age * 86_400);
        File::options().write(true).open(path).unwrap().set_modified(when).unwrap();
    }

    fn search(root: &Path, options: Options) -> Vec<Group> {
        find(root, options, &AtomicBool::new(false), &mut |_| ()).expect("nobody cancelled")
    }

    /// The groups as names below `root`, to compare with.
    fn names(root: &Path, groups: &[Group]) -> Vec<Vec<String>> {
        let rel = |p: &Path| p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        groups.iter().map(|g| g.copies.iter().map(|c| rel(&c.path)).collect()).collect()
    }

    const ANY_SIZE: Options = Options {
        include_hidden: false,
        min_size: 0,
    };

    #[test]
    fn dup_01_regular_files_below_the_folder_never_empty_ones() {
        let d = temp("walk");
        put(&d.join("a.txt"), b"igual", 3);
        put(&d.join("sub/honda/b.txt"), b"igual", 2);
        put(&d.join("distinto.txt"), b"otro!", 1);
        put(&d.join("solo.txt"), b"sin pareja", 1);
        // Empty files are all «the same», and never reported.
        put(&d.join("vacío 1"), b"", 1);
        put(&d.join("vacío 2"), b"", 1);
        let groups = search(&d, ANY_SIZE);
        assert_eq!(names(&d, &groups), [["a.txt", "sub/honda/b.txt"]]);
        assert_eq!(groups[0].size, 5);
        assert!(groups[0].copies[0].mtime > 0);
        // From 1 KB, the default, these five bytes are too small.
        assert_eq!(Options::default(), Options::from_kb(false, 1));
        assert_eq!(Options::default().min_size, 1024);
        assert!(search(&d, Options::default()).is_empty());
        put(&d.join("grande 1"), &[7u8; 1024], 1);
        put(&d.join("grande 2"), &[7u8; 1024], 1);
        put(&d.join("casi 1"), &[7u8; 1023], 1);
        put(&d.join("casi 2"), &[7u8; 1023], 1);
        assert_eq!(names(&d, &search(&d, Options::default())), [["grande 1", "grande 2"]]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn dup_01_hidden_files_and_folders_only_when_asked() {
        let d = temp("hidden");
        put(&d.join("a"), b"contenido", 5);
        put(&d.join(".a oculta"), b"contenido", 4);
        put(&d.join(".git/objects/a"), b"contenido", 3);
        put(&d.join("x"), b"otra cosa!", 2);
        put(&d.join(".cache/dentro/x"), b"otra cosa!", 1);
        assert!(search(&d, ANY_SIZE).is_empty());
        let all = search(
            &d,
            Options {
                include_hidden: true,
                min_size: 0,
            },
        );
        assert_eq!(names(&d, &all), [vec!["a", ".a oculta", ".git/objects/a"], vec!["x", ".cache/dentro/x"]]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn dup_01_links_are_not_followed_nor_counted() {
        let d = temp("symlinks");
        put(&d.join("real/a"), b"contenido", 2);
        put(&d.join("b"), b"contenido", 1);
        // A link to a file, and a link to the folder: one more name for
        // each, but no more copies.
        std::os::unix::fs::symlink(d.join("b"), d.join("enlace a b")).unwrap();
        std::os::unix::fs::symlink(d.join("real"), d.join("enlace a real")).unwrap();
        assert_eq!(names(&d, &search(&d, ANY_SIZE)), [["real/a", "b"]]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn dup_02_same_size_and_same_start_is_not_enough() {
        let d = temp("stages");
        let big = |last: u8| {
            let mut v = vec![1u8; HEAD as usize + 5000];
            *v.last_mut().unwrap() = last;
            v
        };
        // Three files of one size that start the same; only two end the same.
        put(&d.join("uno"), &big(1), 3);
        put(&d.join("dos"), &big(1), 2);
        put(&d.join("casi"), &big(2), 1);
        // The same size, another start.
        let mut other = big(1);
        other[0] = 9;
        put(&d.join("otro"), &other, 1);
        // Exactly 64 KiB: the start is all of it.
        put(&d.join("justo 1"), &vec![3u8; HEAD as usize], 2);
        put(&d.join("justo 2"), &vec![3u8; HEAD as usize], 1);
        let mut differs = vec![3u8; HEAD as usize];
        differs[HEAD as usize - 1] = 4;
        put(&d.join("justo distinto"), &differs, 1);
        // Larger than one block of reading (1 MiB), different only at the end.
        let huge = |last: u8| {
            let mut v = vec![5u8; BLOCK + 4321];
            *v.last_mut().unwrap() = last;
            v
        };
        put(&d.join("enorme 1"), &huge(0), 2);
        put(&d.join("enorme 2"), &huge(0), 1);
        put(&d.join("enorme casi"), &huge(1), 1);
        assert_eq!(
            names(&d, &search(&d, ANY_SIZE)),
            [["enorme 1", "enorme 2"], ["uno", "dos"], ["justo 1", "justo 2"]]
        );
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn dup_02_the_hash_is_blake2b_256() {
        let d = temp("hash");
        put(&d.join("abc"), b"abc", 0);
        let cancel = AtomicBool::new(false);
        let hash = hash_of(&d.join("abc"), 3, true, &cancel, &mut vec![0u8; BLOCK]).unwrap();
        let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        // The value everyone gives for BLAKE2b-256 of «abc».
        assert_eq!(hex, "bddd813c634239723171ef3fee98579b94964e3bb1cb3e427262c8c068d52319");
        // Only the start, when asked.
        let head = hash_of(&d.join("abc"), 2, false, &cancel, &mut vec![0u8; BLOCK]).unwrap();
        put(&d.join("ab"), b"ab", 0);
        assert_eq!(Some(head), hash_of(&d.join("ab"), 2, true, &cancel, &mut vec![0u8; BLOCK]));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn dup_03_oldest_first_and_the_group_that_frees_most_first() {
        let d = temp("order");
        // Two copies of 3000 bytes free 3000; four of 1500 free 4500.
        put(&d.join("grande b"), &[1u8; 3000], 1);
        put(&d.join("grande a"), &[1u8; 3000], 9);
        put(&d.join("z vieja"), &[2u8; 1500], 30);
        put(&d.join("a nueva"), &[2u8; 1500], 1);
        // The same date: by path.
        put(&d.join("m igual 2"), &[2u8; 1500], 7);
        put(&d.join("m igual 1"), &[2u8; 1500], 7);
        let when = SystemTime::now() - Duration::from_secs(7 * 86_400);
        for name in ["m igual 1", "m igual 2"] {
            File::options().write(true).open(d.join(name)).unwrap().set_modified(when).unwrap();
        }
        let groups = search(&d, ANY_SIZE);
        assert_eq!(
            names(&d, &groups),
            [vec!["z vieja", "m igual 1", "m igual 2", "a nueva"], vec!["grande a", "grande b"]]
        );
        assert_eq!((groups[0].freed(), groups[1].freed()), (4500, 3000));
        fs::remove_dir_all(&d).unwrap();
    }

    /// FALLO-05: several names of one file are one copy; the others are told.
    #[cfg(unix)]
    #[test]
    fn dup_02_hard_links_are_one_file() {
        let d = temp("hardlinks");
        put(&d.join("a"), b"lo mismo", 3);
        fs::hard_link(d.join("a"), d.join("b otro nombre")).unwrap();
        // Two names of one file and nothing else: there is no copy.
        assert!(search(&d, ANY_SIZE).is_empty());
        // A real copy: one group of two, and the other name is told.
        put(&d.join("copia"), b"lo mismo", 1);
        let groups = search(&d, ANY_SIZE);
        assert_eq!(names(&d, &groups), [["a", "copia"]]);
        assert_eq!(groups[0].copies[0].links, [d.join("b otro nombre")]);
        assert!(groups[0].copies[1].links.is_empty());
        assert_eq!(groups[0].freed(), 8);
        fs::remove_dir_all(&d).unwrap();
    }

    /// FALLO-05, flaw 5 of part D: files that cannot be read are not «the same».
    #[cfg(unix)]
    #[test]
    fn dup_02_what_cannot_be_read_is_never_a_copy() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("unreadable");
        put(&d.join("cerrado 1"), b"secreto", 1);
        put(&d.join("cerrado 2"), b"secreto", 1);
        for name in ["cerrado 1", "cerrado 2"] {
            fs::set_permissions(d.join(name), fs::Permissions::from_mode(0o000)).unwrap();
        }
        // (Whoever runs the tests as root reads everything: nothing to check.)
        if File::open(d.join("cerrado 1")).is_err() {
            assert!(search(&d, ANY_SIZE).is_empty());
            // And one that can be read is no copy of one that cannot.
            put(&d.join("abierto"), b"secreto", 1);
            assert!(search(&d, ANY_SIZE).is_empty());
        }
        fs::remove_dir_all(&d).unwrap();
    }

    /// A file that is not as long as it was said to be was not read whole.
    #[test]
    fn dup_02_a_file_that_changed_meanwhile_has_no_hash() {
        let d = temp("changed");
        put(&d.join("a"), &[1u8; 100], 0);
        let cancel = AtomicBool::new(false);
        let mut buf = vec![0u8; BLOCK];
        assert!(hash_of(&d.join("a"), 100, true, &cancel, &mut buf).is_some());
        // Shorter and longer than expected, whole and by its start.
        assert!(hash_of(&d.join("a"), 200, true, &cancel, &mut buf).is_none());
        assert!(hash_of(&d.join("a"), 50, true, &cancel, &mut buf).is_none());
        assert!(hash_of(&d.join("a"), 200, false, &cancel, &mut buf).is_none());
        assert!(hash_of(&d.join("no-existe"), 100, true, &cancel, &mut buf).is_none());
        // Cancelled: no hash either.
        assert!(hash_of(&d.join("a"), 100, true, &AtomicBool::new(true), &mut buf).is_none());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn dup_04_progress_every_500_files_and_at_the_end() {
        let d = temp("progress");
        for i in 0..1203 {
            fs::write(d.join(format!("f{i}")), format!("{:02}", i % 50)).unwrap();
        }
        let mut seen = Vec::new();
        let mut compared = Vec::new();
        let groups = find(&d, ANY_SIZE, &AtomicBool::new(false), &mut |p| match p {
            Progress::Seen(n) => seen.push(n),
            Progress::Compared { done, of } => compared.push((done, of)),
        })
        .unwrap();
        assert_eq!(seen, [500, 1000, 1203]);
        assert_eq!(compared, [(500, 1203), (1000, 1203), (1203, 1203)]);
        assert_eq!(groups.len(), 50);
        assert_eq!(searching(None, Lang::Es), "Buscando…");
        assert_eq!(searching(Some(Progress::Seen(0)), Lang::Es), "Buscando…");
        assert_eq!(searching(Some(Progress::Seen(500)), Lang::Es), "Buscando… 500 archivos vistos");
        assert_eq!(
            searching(Some(Progress::Compared { done: 3, of: 1203 }), Lang::En),
            "Searching… 1203 files looked at"
        );
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn dup_08_a_cancelled_search_has_no_results() {
        let d = temp("cancel");
        put(&d.join("a"), b"contenido", 2);
        put(&d.join("b"), b"contenido", 1);
        // Before it starts.
        assert_eq!(find(&d, ANY_SIZE, &AtomicBool::new(true), &mut |_| ()), None);
        // While it reads the files: the walk is over when the count is told.
        let cancel = AtomicBool::new(false);
        let stopped = find(&d, ANY_SIZE, &cancel, &mut |p| {
            if matches!(p, Progress::Seen(_)) {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(stopped, None);
        // Nobody cancels: there they are.
        assert_eq!(search(&d, ANY_SIZE).len(), 1);
        fs::remove_dir_all(&d).unwrap();
    }

    fn made_up(size: u64, paths: &[&str]) -> Group {
        Group {
            size,
            copies: paths
                .iter()
                .map(|p| Item {
                    path: PathBuf::from(p),
                    mtime: 0,
                    links: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn dup_05_06_07_marks_and_what_is_left() {
        let groups = vec![made_up(1000, &["/a/vieja", "/a/media", "/a/nueva"]), made_up(10, &["/b/1", "/b/2"])];
        let set = |paths: &[&str]| paths.iter().map(PathBuf::from).collect::<HashSet<_>>();
        // DUP-05: everything but the oldest of each group.
        let marked = all_but_oldest(&groups);
        assert_eq!(marked, set(&["/a/media", "/a/nueva", "/b/2"]));
        // DUP-06: how many and how much; and the button.
        assert_eq!(marked_total(&groups, &marked), (3, 2010));
        assert!(may_trash(&groups, &marked));
        assert!(!may_trash(&groups, &HashSet::new()));
        assert_eq!(marked_total(&groups, &HashSet::new()), (0, 0));
        // One copy of each group has to stay.
        assert!(!may_trash(&groups, &set(&["/b/1", "/b/2"])));
        assert!(may_trash(&groups, &set(&["/b/1"])));
        // DUP-07: what went is taken off the list, and so is a group of one.
        let left = without(groups.clone(), &set(&["/a/media", "/b/2"]));
        assert_eq!(left, [made_up(1000, &["/a/vieja", "/a/nueva"])]);
        assert!(without(groups, &marked).is_empty());
    }

    #[test]
    fn dup_04_05_what_the_window_says() {
        let groups = vec![made_up(1024 * 1024, &["/a/1", "/a/2", "/a/3"]), made_up(1024, &["/b/1", "/b/2"])];
        assert_eq!(summary(&[], true, Lang::Es), "No hay archivos repetidos.");
        let freed = crate::format::size(2 * 1024 * 1024 + 1024, true, Lang::Es);
        assert_eq!(
            summary(&groups, true, Lang::Es),
            format!("2 grupos de archivos iguales; quitando las copias se liberarían {freed}.")
        );
        let each = crate::format::size(1024 * 1024, true, Lang::Es);
        assert_eq!(heading(&groups[0], true, Lang::Es), format!("3 copias · {each} cada una"));
        assert!(summary(&groups, true, Lang::En).starts_with("2 groups of identical files"));
    }
}
