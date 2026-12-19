//! Copying, moving and deleting for good (OPS-01 to 30): what a job does to
//! the disk, with no window. It runs wherever it is called from — the window
//! gives it a thread — reports through [`Control`] and asks what to do about
//! each conflict of names through a function.
//!
//! Where Luna 1.5.1 could lose data, this does not do the same (part D of
//! REQUISITOS-RUST.md, «Dudas y posibles fallos», 1 to 3):
//! - Replace builds the new item under a temporary name and swaps it in at
//!   the end, so a copy that fails or is cancelled leaves the old one.
//! - «The same folder» and «inside itself» are decided on the real files,
//!   not on the text of the paths, so a link on the way does not fool them.
//! - A folder that holds what is being copied is never replaced.

use crate::i18n::{tr, Lang};
use crate::ops::unique_name;
use std::fs::{self, Metadata};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Copy,
    Move,
    /// Deleting for good; `dest` is not used.
    Delete,
    /// A link to each source in `dest`, under a free name (OPS-01).
    Link,
}

/// What to do: `sources` into the folder `dest`.
#[derive(Clone, Debug)]
pub struct Request {
    pub kind: Kind,
    pub sources: Vec<PathBuf>,
    pub dest: PathBuf,
    pub lang: Lang,
    /// OPS-01, «to an exact path»: when not empty, where each source goes,
    /// name included, instead of into `dest`. Undo and redo use it.
    pub exact: Vec<PathBuf>,
}

impl Request {
    /// OPS-04: «Copiando «a.txt»», «Moviendo 3 elementos»…
    pub fn title(&self) -> String {
        let verb = match self.kind {
            Kind::Copy => "Copiando",
            Kind::Move => "Moviendo",
            Kind::Delete => "Eliminando",
            Kind::Link => "Enlazando",
        };
        let what = match self.sources.as_slice() {
            [one] => format!("«{}»", name_of(one)),
            many => format!("{} {}", many.len(), tr(self.lang, "elementos")),
        };
        format!("{} {what}", tr(self.lang, verb))
    }
}

/// How far a job has got (OPS-06).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub files_total: u64,
    pub bytes_total: u64,
    pub files_done: u64,
    pub bytes_done: u64,
    /// The name of the file in hand.
    pub current: String,
}

/// What the job and whoever started it share: one stops it, the other
/// tells how far it is.
#[derive(Debug, Default)]
pub struct Control {
    cancel: AtomicBool,
    progress: Mutex<Progress>,
}

impl Control {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn progress(&self) -> Progress {
        self.progress.lock().map(|p| p.clone()).unwrap_or_default()
    }

    /// Also for jobs the window runs itself (a restore, OPS-07).
    pub fn update(&self, change: impl FnOnce(&mut Progress)) {
        if let Ok(mut p) = self.progress.lock() {
            change(&mut p);
        }
    }
}

/// One side of a conflict: its size (files only) and when it was modified.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    pub size: Option<u64>,
    pub mtime: i64,
}

impl Stat {
    fn of(meta: &Metadata) -> Stat {
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        Stat {
            size: meta.is_file().then_some(meta.len()),
            mtime,
        }
    }
}

/// OPS-20: the destination already has something by that name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub name: String,
    pub new: Stat,
    pub old: Stat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Replace,
    Skip,
    KeepBoth,
    /// Stops the whole job.
    Cancel,
}

/// OPS-21: the answer, and whether it stands for the conflicts to come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    pub choice: Choice,
    pub for_all: bool,
}

/// OPS-03: an item of the first level that was done in full, and where it
/// ended up. `merged` says it went into a folder that was already there:
/// undoing must then take back only what came, not the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub from: PathBuf,
    pub to: PathBuf,
    pub merged: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// One line per thing that went wrong; «Cancelado.» if it was stopped.
    pub errors: Vec<String>,
    pub done: Vec<Done>,
    pub cancelled: bool,
}

/// Does the job. It returns when it is over; `ask` is called, and waited
/// for, at each conflict.
pub fn run(request: &Request, control: &Control, ask: &mut dyn FnMut(&Conflict) -> Answer) -> Outcome {
    let mut job = Job {
        request,
        control,
        ask,
        for_all: None,
        landed: None,
        out: Outcome::default(),
    };
    // OPS-05: how much there is, before starting. A link is one each.
    let (mut files, mut bytes) = (0, 0);
    if request.kind == Kind::Link {
        files = request.sources.len() as u64;
    } else {
        for source in &request.sources {
            job.count(source, &mut files, &mut bytes);
        }
    }
    control.update(|p| {
        p.files_total = files;
        p.bytes_total = bytes;
    });
    let mut deleted = 0;
    for (i, source) in request.sources.iter().enumerate() {
        if job.stopped() {
            break;
        }
        match request.kind {
            Kind::Copy | Kind::Move if !request.exact.is_empty() => {
                if let Some(dest) = request.exact.get(i) {
                    job.source_exact(source, dest);
                }
            }
            Kind::Copy | Kind::Move => job.source_into(source),
            Kind::Link => {
                match crate::ops::link(source, &request.dest, request.lang) {
                    Ok(to) => job.out.done.push(Done {
                        from: source.clone(),
                        to,
                        merged: false,
                    }),
                    Err(e) => job
                        .out
                        .errors
                        .push(format!("{} «{}»: {e}", tr(request.lang, "No se pudo crear el enlace a"), name_of(source))),
                }
                control.update(|p| p.files_done += 1);
            }
            Kind::Delete => {
                if job.delete(source, &mut deleted) {
                    job.out.done.push(Done {
                        from: source.clone(),
                        to: PathBuf::new(),
                        merged: false,
                    });
                }
            }
        }
    }
    if request.kind == Kind::Delete {
        control.update(|p| p.files_done = deleted);
    }
    if job.stopped() {
        job.out.cancelled = true;
        job.out.errors.push(tr(request.lang, "Cancelado.").to_string());
    }
    job.out
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// Are both the same file or folder, by whatever path? `follow` looks at
/// what a link points to instead of at the link.
fn same(a: &Path, b: &Path, follow: bool) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = |p: &Path| if follow { fs::metadata(p) } else { fs::symlink_metadata(p) };
        matches!((meta(a), meta(b)), (Ok(a), Ok(b)) if a.dev() == b.dev() && a.ino() == b.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = follow;
        matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
    }
}

/// Is `inner` the folder `outer` or something inside it, on the disk?
fn inside(inner: &Path, outer: &Path) -> bool {
    match (fs::canonicalize(inner), fs::canonicalize(outer)) {
        (Ok(inner), Ok(outer)) => inner.starts_with(outer),
        _ => inner.starts_with(outer),
    }
}

/// A name nothing has, beside `dest`, for what is built before it takes
/// `dest`'s place. Hidden, and unlikely to be anyone's.
fn temporary(dest: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!(".{}.luna-{}-{n}.tmp", name_of(dest), std::process::id());
        let path = dest.with_file_name(name);
        if fs::symlink_metadata(&path).is_err() {
            return path;
        }
    }
}

/// Renames only if `to` is free. Where the system can do both at once
/// (Linux) nothing can slip in between; elsewhere it looks first.
pub(crate) fn rename_to_free(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{renameat_with, RenameFlags, CWD};
        match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
            Ok(()) => return Ok(()),
            // A file system that cannot do it: the way of the other systems.
            Err(e) if e == rustix::io::Errno::INVAL || e == rustix::io::Errno::NOSYS => {}
            Err(e) => return Err(e.into()),
        }
    }
    if fs::symlink_metadata(to).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}

fn copy_link(from: &Path, to: &Path) -> io::Result<()> {
    let target = fs::read_link(from)?;
    symlink(&target, to, fs::metadata(from).is_ok_and(|m| m.is_dir()))
}

/// A symbolic link at `at` that says `target`. Windows tells links to
/// folders from links to files, and asks for a privilege or developer mode.
pub(crate) fn symlink(target: &Path, at: &Path, to_folder: bool) -> io::Result<()> {
    #[cfg(unix)]
    {
        let _ = to_folder;
        std::os::unix::fs::symlink(target, at)
    }
    #[cfg(windows)]
    {
        if to_folder {
            std::os::windows::fs::symlink_dir(target, at)
        } else {
            std::os::windows::fs::symlink_file(target, at)
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (target, at, to_folder);
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// OPS-16: the permissions of the copy. setuid and setgid are lost; a
/// folder keeps its sticky bit.
fn copy_mode(meta: &Metadata, to: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let keep = if meta.is_dir() { 0o1777 } else { 0o777 };
        let _ = fs::set_permissions(to, fs::Permissions::from_mode(meta.mode() & keep));
    }
    #[cfg(not(unix))]
    {
        let _ = (meta, to); // inherited from the folder, as the Explorer does
    }
}

/// OPS-16: the copy keeps when the original was read and modified.
fn copy_times(meta: &Metadata, to: &Path) {
    let mut times = fs::FileTimes::new();
    if let Ok(t) = meta.modified() {
        times = times.set_modified(t);
    }
    if let Ok(t) = meta.accessed() {
        times = times.set_accessed(t);
    }
    // A folder cannot be opened like this on Windows; it keeps today's date.
    if let Ok(file) = fs::File::open(to) {
        let _ = file.set_times(times);
    }
}

/// How an item ended.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    /// All of it is at the destination (and, moving, none at the source).
    Whole { merged: bool },
    /// Left out, in whole or in part: by choice, by an error or by stopping.
    Not,
}

struct Job<'a> {
    request: &'a Request,
    control: &'a Control,
    ask: &'a mut dyn FnMut(&Conflict) -> Answer,
    /// OPS-21: the answer given «for the rest of the conflicts».
    for_all: Option<Choice>,
    /// Where the item in hand went, when it is not where it was sent
    /// («keep both» gives it another name).
    landed: Option<PathBuf>,
    out: Outcome,
}

impl Job<'_> {
    fn stopped(&self) -> bool {
        self.control.cancelled()
    }

    fn t(&self, es: &'static str) -> &'static str {
        tr(self.request.lang, es)
    }

    /// «No se pudo leer «X»: why».
    fn fail(&mut self, what: &'static str, of: impl std::fmt::Display, why: impl std::fmt::Display) {
        self.out.errors.push(format!("{} «{of}»: {why}", self.t(what)));
    }

    /// OPS-05: files, links and special files count one each; folders do
    /// not. Only plain files add bytes. Links are not followed.
    fn count(&self, path: &Path, files: &mut u64, bytes: &mut u64) {
        let Ok(meta) = fs::symlink_metadata(path) else { return };
        if meta.is_dir() {
            for child in fs::read_dir(path).into_iter().flatten().flatten() {
                if self.stopped() {
                    return;
                }
                self.count(&child.path(), files, bytes);
            }
        } else {
            *files += 1;
            if meta.is_file() {
                *bytes += meta.len();
            }
        }
    }

    // ---- copying and moving ----

    /// OPS-10: one source into the folder of the request.
    fn source_into(&mut self, source: &Path) {
        let lang = self.request.lang;
        let folder = &self.request.dest;
        let moving = self.request.kind == Kind::Move;
        let Ok(meta) = fs::symlink_metadata(source) else {
            self.out.errors.push(format!("«{}» {}", source.display(), self.t("ya no existe.")));
            return;
        };
        let Some(name) = source.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return;
        };
        let mut dest = folder.join(&name);
        // Step 2: it is already in that folder.
        if source.parent().is_some_and(|parent| same(parent, folder, true)) {
            if moving {
                return;
            }
            dest = folder.join(unique_name(folder, &name, lang));
        }
        // Step 3.
        if meta.is_dir() && inside(folder, source) {
            self.out
                .errors
                .push(format!("{} «{name}» {}", self.t("No se puede copiar"), self.t("dentro de sí misma.")));
            return;
        }
        if let End::Whole { merged } = self.place(source, &meta, &dest, moving) {
            // `place` may have given it another name (keep both).
            let to = self.landed.take().unwrap_or(dest);
            self.out.done.push(Done {
                from: source.to_owned(),
                to,
                merged,
            });
        }
        self.landed = None;
    }

    /// OPS-11: one source to an exact path.
    fn source_exact(&mut self, source: &Path, dest: &Path) {
        if dest.as_os_str().is_empty() || dest == source {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(source) else {
            self.out.errors.push(format!("«{}» {}", source.display(), self.t("ya no existe.")));
            return;
        };
        let parent = dest.parent().unwrap_or(Path::new(""));
        if let Err(e) = fs::create_dir_all(parent) {
            self.fail("No se pudo crear", parent.display(), e);
            return;
        }
        if meta.is_dir() && inside(parent, source) {
            self.out.errors.push(format!(
                "{} «{}» {}",
                self.t("No se puede copiar"),
                name_of(source),
                self.t("dentro de sí misma.")
            ));
            return;
        }
        if let End::Whole { merged } = self.place(source, &meta, dest, self.request.kind == Kind::Move) {
            let to = self.landed.take().unwrap_or_else(|| dest.to_owned());
            self.out.done.push(Done {
                from: source.to_owned(),
                to,
                merged,
            });
        }
        self.landed = None;
    }

    /// Steps 4 to 6: puts `source` at `dest`, settling the conflict if
    /// there is something there.
    fn place(&mut self, source: &Path, meta: &Metadata, dest: &Path, moving: bool) -> End {
        if self.stopped() {
            return End::Not;
        }
        let lang = self.request.lang;
        let name = name_of(dest);
        self.control.update(|p| p.current = name_of(source));
        let Ok(old) = fs::symlink_metadata(dest) else {
            return self.put(source, meta, dest, moving);
        };
        // The same file reached by another path: there is nothing to
        // replace. Moving it there is done; a copy gets a name of its own.
        if same(source, dest, false) {
            if moving {
                return End::Not;
            }
            let free = dest.with_file_name(unique_name(dest.parent().unwrap_or(Path::new("")), &name, lang));
            self.landed = Some(free.clone());
            return self.put(source, meta, &free, false);
        }
        // OPS-20: a folder over a real folder is merged, with no question.
        if meta.is_dir() && old.is_dir() {
            return self.folder(source, meta, dest, moving, true);
        }
        let choice = match self.for_all {
            Some(choice) => choice,
            None => {
                let answer = (self.ask)(&Conflict {
                    name: name.clone(),
                    new: Stat::of(meta),
                    old: Stat::of(&old),
                });
                if answer.for_all {
                    self.for_all = Some(answer.choice);
                }
                answer.choice
            }
        };
        match choice {
            Choice::Skip => End::Not,
            Choice::Cancel => {
                self.control.cancel();
                End::Not
            }
            Choice::KeepBoth => {
                let free = dest.with_file_name(unique_name(dest.parent().unwrap_or(Path::new("")), &name, lang));
                self.landed = Some(free.clone());
                self.put(source, meta, &free, moving)
            }
            Choice::Replace => self.replace(source, meta, dest, &old, moving),
        }
    }

    /// OPS-21, without its flaw: the new item is built beside the old one
    /// under another name, and takes its place only once it is whole.
    fn replace(&mut self, source: &Path, meta: &Metadata, dest: &Path, old: &Metadata, moving: bool) -> End {
        let name = name_of(dest);
        if old.is_dir() && inside(source, dest) {
            self.fail("No se puede reemplazar", &name, self.t("contiene lo que se está copiando."));
            return End::Not;
        }
        // Until the swap the source is whole: moving, it is renamed (and
        // can be renamed back) or, from another disk, copied; it is only
        // deleted once the new item is in its place.
        let new = temporary(dest);
        let mut renamed = false;
        // Only a move renames the source; a copy never touches it.
        let built = match moving.then(|| rename_to_free(source, &new)) {
            Some(Ok(())) => {
                renamed = true;
                End::Whole { merged: false }
            }
            Some(Err(e)) if e.kind() != io::ErrorKind::CrossesDevices => {
                self.fail("No se pudo mover", name_of(source), e);
                End::Not
            }
            _ => self.copy(source, meta, &new),
        };
        if built == End::Not {
            self.delete_quietly(&new);
            return End::Not;
        }
        let swapped = if meta.is_dir() || old.is_dir() {
            // A folder cannot be renamed over a file, nor a file over a
            // folder: the old one steps aside first, and goes once the new
            // one is in.
            let aside = temporary(dest);
            let done = fs::rename(dest, &aside).and_then(|()| {
                fs::rename(&new, dest).inspect_err(|_| {
                    let _ = fs::rename(&aside, dest);
                })
            });
            if done.is_ok() {
                self.delete_quietly(&aside);
            }
            done
        } else {
            // OPS-22: over a link it is the link that goes, not what it points to.
            fs::rename(&new, dest)
        };
        if let Err(e) = swapped {
            // Back to how it was.
            if renamed {
                let _ = fs::rename(&new, source);
            } else {
                self.delete_quietly(&new);
            }
            self.fail("No se pudo reemplazar", &name, e);
            return End::Not;
        }
        if moving && !renamed {
            let mut seen = 0;
            if !self.delete(source, &mut seen) {
                return End::Not; // it is there, but also where it was
            }
        }
        End::Whole { merged: false }
    }

    /// A copy of `source` at `dest`, which is free; the source stays.
    fn copy(&mut self, source: &Path, meta: &Metadata, dest: &Path) -> End {
        if meta.is_dir() {
            self.folder(source, meta, dest, false, false)
        } else {
            self.file(source, meta, dest, false)
        }
    }

    /// Puts `source` at `dest`, which is free.
    fn put(&mut self, source: &Path, meta: &Metadata, dest: &Path, moving: bool) -> End {
        if moving {
            // Step 5: the system's own rename, when both are on one disk.
            let (mut files, mut bytes) = (0, 0);
            self.count(source, &mut files, &mut bytes);
            match rename_to_free(source, dest) {
                Ok(()) => {
                    self.control.update(|p| {
                        p.files_done += files;
                        p.bytes_done += bytes;
                    });
                    return End::Whole { merged: false };
                }
                Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {} // step 6
                Err(e) => {
                    self.fail("No se pudo mover", name_of(source), e);
                    return End::Not;
                }
            }
        }
        if meta.is_dir() {
            self.folder(source, meta, dest, moving, false)
        } else {
            self.file(source, meta, dest, moving)
        }
    }

    /// OPS-12, OPS-13: a folder, child by child. `merging` says it was there.
    fn folder(&mut self, source: &Path, meta: &Metadata, dest: &Path, moving: bool, merging: bool) -> End {
        if !merging {
            if let Err(e) = fs::create_dir(dest) {
                self.fail("No se pudo crear", name_of(dest), e);
                return End::Not;
            }
        }
        let children = match fs::read_dir(source) {
            Ok(children) => children,
            Err(e) => {
                self.fail("No se pudo leer", source.display(), e);
                return End::Not;
            }
        };
        let mut whole = true;
        for child in children {
            if self.stopped() {
                return End::Not;
            }
            let landed = self.landed.take(); // a child's other name is not the folder's
            let end = match child.and_then(|c| Ok((c.path(), fs::symlink_metadata(c.path())?, c.file_name()))) {
                Ok((path, child_meta, name)) => self.place(&path, &child_meta, &dest.join(name), moving),
                Err(e) => {
                    self.fail("No se pudo leer", source.display(), e);
                    End::Not
                }
            };
            self.landed = landed;
            whole &= end != End::Not;
        }
        copy_mode(meta, dest);
        copy_times(meta, dest);
        // OPS-13: the source goes only if everything in it went.
        if whole && moving {
            if let Err(e) = fs::remove_dir(source) {
                self.fail("No se pudo eliminar", source.display(), e);
                whole = false;
            }
        }
        if whole {
            End::Whole { merged: merging }
        } else {
            End::Not
        }
    }

    /// OPS-14 to 18: one file, link or special file.
    fn file(&mut self, source: &Path, meta: &Metadata, dest: &Path, moving: bool) -> End {
        let name = name_of(source);
        if meta.file_type().is_symlink() {
            if let Err(e) = copy_link(source, dest) {
                self.fail("No se pudo copiar el enlace", &name, e);
                return End::Not;
            }
        } else if !meta.is_file() {
            // A pipe would wait for ever for someone to write into it.
            self.fail("No se puede copiar", &name, self.t("no es un archivo normal."));
            return End::Not;
        } else if !self.data(source, meta, dest) {
            return End::Not;
        }
        self.control.update(|p| p.files_done += 1);
        if moving {
            if let Err(e) = fs::remove_file(source) {
                self.fail("No se pudo eliminar", source.display(), e);
                return End::Not;
            }
        }
        End::Whole { merged: false }
    }

    /// The bytes of a file. Says whether all of them got there; if not,
    /// nothing is left at `dest` (OPS-18).
    fn data(&mut self, source: &Path, meta: &Metadata, dest: &Path) -> bool {
        let from = match fs::File::open(source) {
            Ok(file) => file,
            Err(e) => {
                self.fail("No se pudo leer", source.display(), e);
                return false;
            }
        };
        // OPS-15: it must not be there, and nothing is written through a link.
        let to = match fs::File::options().write(true).create_new(true).open(dest) {
            Ok(file) => file,
            Err(e) => {
                self.fail("No se pudo escribir", dest.display(), e);
                return false;
            }
        };
        // OPS-17: 8 MiB at a time, looking between them whether to stop.
        // `io::copy` lets the system copy inside itself where it can, and
        // share the blocks instead of copying them on disks that do so.
        const BLOCK: u64 = 8 * 1024 * 1024;
        let result = loop {
            if self.stopped() {
                break Err(None);
            }
            match io::copy(&mut (&from).take(BLOCK), &mut &to) {
                Ok(0) => break Ok(()),
                Ok(n) => self.control.update(|p| p.bytes_done += n),
                Err(e) => break Err(Some(e)),
            }
        };
        drop(to);
        match result {
            Ok(()) => {
                copy_mode(meta, dest);
                copy_times(meta, dest);
                true
            }
            Err(why) => {
                let _ = fs::remove_file(dest);
                if let Some(e) = why {
                    self.fail("Error copiando", name_of(source), e);
                }
                false
            }
        }
    }

    // ---- deleting ----

    /// OPS-30: a whole tree, without following links. What is no longer
    /// there is not an error; an item that cannot go does not stop the rest.
    /// Says whether all of it went.
    fn delete(&mut self, path: &Path, seen: &mut u64) -> bool {
        if self.stopped() {
            return false;
        }
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return true,
            Err(e) => {
                self.fail("No se pudo eliminar", path.display(), e);
                return false;
            }
        };
        let mut whole = true;
        let removed = if meta.is_dir() {
            match fs::read_dir(path) {
                Ok(children) => {
                    for child in children.flatten() {
                        whole &= self.delete(&child.path(), seen);
                    }
                }
                Err(e) => {
                    self.fail("No se pudo eliminar", path.display(), e);
                    return false;
                }
            }
            if !whole {
                return false; // what is left inside has said why
            }
            fs::remove_dir(path)
        } else {
            // OPS-06: one notice every 50 files.
            *seen += 1;
            if (*seen).is_multiple_of(50) {
                self.control.update(|p| p.files_done += 50);
            }
            fs::remove_file(path)
        };
        match removed {
            Ok(()) => true,
            Err(e) if e.kind() == io::ErrorKind::NotFound => true,
            Err(e) => {
                self.fail("No se pudo eliminar", path.display(), e);
                false
            }
        }
    }

    /// For what the job itself made and must not leave: says nothing.
    fn delete_quietly(&mut self, path: &Path) {
        let errors = self.out.errors.len();
        let cancel = self.control.cancel.swap(false, Ordering::Relaxed);
        let mut seen = 0;
        self.delete(path, &mut seen);
        self.control.cancel.store(cancel, Ordering::Relaxed);
        self.out.errors.truncate(errors);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-jobs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::canonicalize(&d).unwrap()
    }

    /// Makes what `items` names under `root`: `a/` a folder, `a/b.txt=hola`
    /// a file with that text, `a.txt` one with its own name as text.
    fn make(root: &Path, items: &[&str]) {
        for item in items {
            if let Some(folder) = item.strip_suffix('/') {
                fs::create_dir_all(root.join(folder)).unwrap();
            } else {
                let (path, text) = item.split_once('=').unwrap_or((item, item));
                let path = root.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
        }
    }

    /// Everything under `root`, sorted: `a/`, `a/b.txt=hola`, `l->target`.
    fn tree(root: &Path) -> Vec<String> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
            for e in fs::read_dir(dir).unwrap().flatten() {
                let path = e.path();
                let rel = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                let meta = fs::symlink_metadata(&path).unwrap();
                if meta.file_type().is_symlink() {
                    out.push(format!("{rel}->{}", fs::read_link(&path).unwrap().display()));
                } else if meta.is_dir() {
                    out.push(format!("{rel}/"));
                    walk(root, &path, out);
                } else {
                    out.push(format!("{rel}={}", fs::read_to_string(&path).unwrap_or_default()));
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort();
        out
    }

    struct Ran {
        out: Outcome,
        asked: Vec<String>,
        progress: Progress,
    }

    /// Runs a job answering every conflict with `answers` in turn (the last
    /// one for the rest).
    fn run_job(kind: Kind, sources: &[PathBuf], dest: &Path, answers: &[(Choice, bool)]) -> Ran {
        let request = Request {
            kind,
            sources: sources.to_vec(),
            dest: dest.to_owned(),
            lang: Lang::Es,
            exact: Vec::new(),
        };
        let control = Control::default();
        let mut asked = Vec::new();
        let out = run(&request, &control, &mut |conflict| {
            let (choice, for_all) = answers.get(asked.len()).or(answers.last()).copied().expect("a conflict nobody expected");
            asked.push(conflict.name.clone());
            Answer { choice, for_all }
        });
        Ran {
            out,
            asked,
            progress: control.progress(),
        }
    }

    /// OPS-01, OPS-04, OPS-05: a link job counts one per item, makes each
    /// under a free name, and tells what failed without stopping.
    #[cfg(unix)]
    #[test]
    fn ops_01_linking_as_a_job() {
        let d = temp("link-job");
        fs::create_dir(d.join("dest")).unwrap();
        fs::write(d.join("a.txt"), "a").unwrap();
        fs::write(d.join("dest/a.txt"), "taken").unwrap();
        fs::create_dir(d.join("dir")).unwrap();
        let request = |dest: &Path| Request {
            kind: Kind::Link,
            sources: vec![d.join("a.txt"), d.join("dir")],
            dest: dest.to_owned(),
            lang: Lang::Es,
            exact: Vec::new(),
        };
        assert_eq!(request(&d).title(), "Enlazando 2 elementos");
        let r = run_job(Kind::Link, &[d.join("a.txt"), d.join("dir")], &d.join("dest"), &[]);
        assert!(r.out.errors.is_empty() && r.asked.is_empty(), "{:?}", r.out.errors);
        assert_eq!((r.progress.files_total, r.progress.files_done, r.progress.bytes_total), (2, 2, 0));
        let made: Vec<_> = r.out.done.iter().map(|done| done.to.clone()).collect();
        assert_eq!(made, [d.join("dest/a (copia).txt"), d.join("dest/dir")]);
        assert_eq!(fs::read_link(&made[0]).unwrap(), d.join("a.txt"));
        assert_eq!(fs::read_to_string(d.join("dest/a.txt")).unwrap(), "taken");
        // Into a folder that is not there: each fails, and says so.
        let r = run_job(Kind::Link, &[d.join("a.txt"), d.join("dir")], &d.join("no-esta"), &[]);
        assert!(r.out.done.is_empty());
        assert_eq!(r.out.errors.len(), 2);
        assert!(r.out.errors[0].starts_with("No se pudo crear el enlace a «a.txt»: "), "{:?}", r.out.errors);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ops_10_copy_a_file_and_a_tree() {
        let d = temp("copy");
        make(&d, &["o/a.txt=hola", "o/sub/b.txt", "o/sub/hondo/c.txt", "o/sub/.oculto", "o/vacia/", "dest/"]);
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        fs::File::options().write(true).open(d.join("o/a.txt")).unwrap().set_modified(old).unwrap();
        let r = run_job(Kind::Copy, &[d.join("o/a.txt"), d.join("o/sub"), d.join("o/vacia")], &d.join("dest"), &[]);
        assert_eq!(
            r.out,
            Outcome {
                errors: vec![],
                done: ["a.txt", "sub", "vacia"]
                    .iter()
                    .map(|n| Done {
                        from: d.join("o").join(n),
                        to: d.join("dest").join(n),
                        merged: false
                    })
                    .collect(),
                cancelled: false,
            }
        );
        assert_eq!(
            tree(&d.join("dest")),
            [
                "a.txt=hola",
                "sub/",
                "sub/.oculto=o/sub/.oculto",
                "sub/b.txt=o/sub/b.txt",
                "sub/hondo/",
                "sub/hondo/c.txt=o/sub/hondo/c.txt",
                "vacia/"
            ]
        );
        // OPS-05, OPS-06: four files (folders do not count) and their bytes, all done.
        assert_eq!((r.progress.files_total, r.progress.files_done), (4, 4));
        assert_eq!(r.progress.bytes_total, r.progress.bytes_done);
        assert_eq!(r.progress.bytes_total, 4 + 13 + 11 + 17);
        // OPS-16: the copy keeps the date; the source is as it was.
        assert_eq!(fs::metadata(d.join("dest/a.txt")).unwrap().modified().unwrap(), old);
        assert_eq!(tree(&d.join("o")).len(), 7);
        fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn ops_14_16_links_and_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("links");
        make(&d, &["o/real.txt", "o/dir/x.txt", "fuera/secreto.txt", "dest/"]);
        std::os::unix::fs::symlink("real.txt", d.join("o/enlace")).unwrap();
        std::os::unix::fs::symlink("no-existe", d.join("o/roto")).unwrap();
        std::os::unix::fs::symlink(d.join("fuera"), d.join("o/dir/a-fuera")).unwrap();
        fs::set_permissions(d.join("o/real.txt"), fs::Permissions::from_mode(0o640)).unwrap();
        fs::set_permissions(d.join("o/dir"), fs::Permissions::from_mode(0o1750)).unwrap();
        let sources: Vec<PathBuf> = ["real.txt", "enlace", "roto", "dir"].iter().map(|n| d.join("o").join(n)).collect();
        let r = run_job(Kind::Copy, &sources, &d.join("dest"), &[]);
        assert_eq!(r.out.errors, Vec::<String>::new());
        // Links are copied as links, with their text as it was, broken or not, and never followed.
        assert_eq!(
            tree(&d.join("dest")),
            [
                "dir/".to_string(),
                format!("dir/a-fuera->{}", d.join("fuera").display()),
                "dir/x.txt=o/dir/x.txt".to_string(),
                "enlace->real.txt".to_string(),
                "real.txt=o/real.txt".to_string(),
                "roto->no-existe".to_string(),
            ]
        );
        let mode = |p: &str| fs::metadata(d.join(p)).unwrap().permissions().mode() & 0o7777;
        assert_eq!((mode("dest/real.txt"), mode("dest/dir")), (0o640, 0o1750));

        // Deleting the copy does not go through the link either.
        let r = run_job(Kind::Delete, &[d.join("dest/dir"), d.join("dest/roto"), d.join("no-esta")], Path::new(""), &[]);
        assert_eq!(r.out.errors, Vec::<String>::new());
        assert_eq!(r.out.done.len(), 3); // what is not there is not an error (OPS-30)
        assert_eq!(tree(&d.join("fuera")), ["secreto.txt=fuera/secreto.txt"]);
        assert_eq!(tree(&d.join("dest")), ["enlace->real.txt", "real.txt=o/real.txt"]);
        let _ = fs::set_permissions(d.join("o/dir"), fs::Permissions::from_mode(0o755));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ops_10_the_same_folder_and_inside_itself() {
        let d = temp("same");
        make(&d, &["a.txt", "foto.tar.gz", "carpeta/x.txt", "carpeta/dentro/"]);
        // Copying where it already is makes a duplicate, with no question.
        let r = run_job(Kind::Copy, &[d.join("a.txt"), d.join("foto.tar.gz"), d.join("carpeta")], &d, &[]);
        assert!(r.asked.is_empty() && r.out.errors.is_empty(), "{:?}", r.out.errors);
        assert_eq!(r.out.done[0].to, d.join("a (copia).txt"));
        let r = run_job(Kind::Copy, &[d.join("a.txt")], &d, &[]);
        assert_eq!(r.out.done[0].to, d.join("a (copia 2).txt"));
        assert!(d.join("foto (copia).tar.gz").is_file() && d.join("carpeta (copia)/x.txt").is_file());
        // Moving where it already is does nothing.
        let before = tree(&d);
        let r = run_job(Kind::Move, &[d.join("a.txt"), d.join("carpeta")], &d, &[]);
        assert_eq!((r.out.done.len(), r.out.errors.len(), tree(&d) == before), (0, 0, true));
        // A folder does not go inside itself, at any depth.
        for kind in [Kind::Copy, Kind::Move] {
            let r = run_job(kind, &[d.join("carpeta")], &d.join("carpeta/dentro"), &[]);
            assert_eq!(r.out.errors, ["No se puede copiar «carpeta» dentro de sí misma."]);
            assert_eq!(tree(&d), before);
        }
        // «carpeta-2» is not inside «carpeta», though its path starts the same.
        make(&d, &["carpeta-2/"]);
        let r = run_job(Kind::Copy, &[d.join("carpeta")], &d.join("carpeta-2"), &[]);
        assert!(r.out.errors.is_empty() && d.join("carpeta-2/carpeta/x.txt").is_file());
        fs::remove_dir_all(&d).unwrap();
    }

    /// «Dudas y posibles fallos» 2: by the text of the paths these looked
    /// like other folders, and Replace deleted the only original.
    #[cfg(unix)]
    #[test]
    fn fallo_2_the_same_file_by_another_path() {
        let d = temp("alias");
        make(&d, &["real/a.txt=unico", "real/carpeta/x.txt"]);
        std::os::unix::fs::symlink(d.join("real"), d.join("atajo")).unwrap();
        // The same folder, reached through a link: a duplicate, not a conflict.
        let r = run_job(Kind::Copy, &[d.join("atajo/a.txt")], &d.join("real"), &[(Choice::Replace, false)]);
        assert!(r.asked.is_empty() && r.out.errors.is_empty());
        assert_eq!(
            tree(&d.join("real")),
            ["a (copia).txt=unico", "a.txt=unico", "carpeta/", "carpeta/x.txt=real/carpeta/x.txt"]
        );
        // Moving it «there» leaves it alone.
        let r = run_job(Kind::Move, &[d.join("atajo/a.txt")], &d.join("real"), &[(Choice::Replace, false)]);
        assert!(r.asked.is_empty() && fs::read_to_string(d.join("real/a.txt")).unwrap() == "unico");
        // A folder into itself through the link: refused instead of copying for ever.
        let r = run_job(Kind::Copy, &[d.join("real/carpeta")], &d.join("atajo/carpeta"), &[]);
        assert_eq!(r.out.errors, ["No se puede copiar «carpeta» dentro de sí misma."]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ops_20_21_conflicts() {
        let d = temp("conflict");
        let fresh = |d: &Path| {
            let _ = fs::remove_dir_all(d.join("o"));
            let _ = fs::remove_dir_all(d.join("dest"));
            make(
                d,
                &[
                    "o/a.txt=nuevo a",
                    "o/b.txt=nuevo b",
                    "o/c.txt=nuevo c",
                    "dest/a.txt=viejo a",
                    "dest/b.txt=viejo b",
                    "dest/c.txt=viejo c",
                ],
            );
        };
        let sources: Vec<PathBuf> = ["a.txt", "b.txt", "c.txt"].iter().map(|n| d.join("o").join(n)).collect();

        // One answer each.
        fresh(&d);
        let r = run_job(
            Kind::Copy,
            &sources,
            &d.join("dest"),
            &[(Choice::Replace, false), (Choice::Skip, false), (Choice::KeepBoth, false)],
        );
        assert_eq!(r.asked, ["a.txt", "b.txt", "c.txt"]);
        assert_eq!(
            tree(&d.join("dest")),
            ["a.txt=nuevo a", "b.txt=viejo b", "c (copia).txt=nuevo c", "c.txt=viejo c"]
        );
        // A copy leaves its sources where they were, whatever the answer.
        assert_eq!(tree(&d.join("o")), ["a.txt=nuevo a", "b.txt=nuevo b", "c.txt=nuevo c"]);
        // What was skipped is not among what was done; «keep both» says its real name.
        assert_eq!(r.out.done.iter().map(|x| name_of(&x.to)).collect::<Vec<_>>(), ["a.txt", "c (copia).txt"]);
        assert!(r.out.errors.is_empty());

        // «The same for the rest» asks once.
        fresh(&d);
        let r = run_job(Kind::Copy, &sources, &d.join("dest"), &[(Choice::Replace, true)]);
        assert_eq!(r.asked, ["a.txt"]);
        assert_eq!(tree(&d.join("dest")), ["a.txt=nuevo a", "b.txt=nuevo b", "c.txt=nuevo c"]);

        // Cancel stops the job there: what was done stays, the rest is not touched (OPS-09).
        fresh(&d);
        let r = run_job(Kind::Move, &sources, &d.join("dest"), &[(Choice::Replace, false), (Choice::Cancel, false)]);
        assert_eq!(r.asked, ["a.txt", "b.txt"]);
        assert_eq!((r.out.cancelled, r.out.errors.as_slice()), (true, ["Cancelado.".to_string()].as_slice()));
        assert_eq!(tree(&d.join("dest")), ["a.txt=nuevo a", "b.txt=viejo b", "c.txt=viejo c"]);
        assert_eq!(tree(&d.join("o")), ["b.txt=nuevo b", "c.txt=nuevo c"]);

        // The conflict says what there is on each side (OPS-23).
        fresh(&d);
        let request = Request {
            kind: Kind::Copy,
            sources: vec![d.join("o/a.txt")],
            dest: d.join("dest"),
            lang: Lang::Es,
            exact: Vec::new(),
        };
        let mut seen = None;
        run(&request, &Control::default(), &mut |c| {
            seen = Some(c.clone());
            Answer {
                choice: Choice::Skip,
                for_all: false,
            }
        });
        let seen = seen.unwrap();
        assert_eq!((seen.name.as_str(), seen.new.size, seen.old.size), ("a.txt", Some(7), Some(7)));
        assert!(seen.new.mtime > 1_600_000_000 && seen.old.mtime > 1_600_000_000);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ops_20_folders_merge_and_ops_13_what_is_left_stays() {
        let d = temp("merge");
        make(
            &d,
            &[
                "o/fotos/nueva.jpg",
                "o/fotos/repe.jpg=nueva",
                "o/fotos/sub/x.txt",
                "dest/fotos/vieja.jpg",
                "dest/fotos/repe.jpg=vieja",
                "dest/fotos/sub/y.txt",
            ],
        );
        // Folder over folder: no question for them, only for the file inside that clashes.
        let r = run_job(Kind::Move, &[d.join("o/fotos")], &d.join("dest"), &[(Choice::Skip, false)]);
        assert_eq!(r.asked, ["repe.jpg"]);
        assert_eq!(
            tree(&d.join("dest")),
            [
                "fotos/",
                "fotos/nueva.jpg=o/fotos/nueva.jpg",
                "fotos/repe.jpg=vieja",
                "fotos/sub/",
                "fotos/sub/x.txt=o/fotos/sub/x.txt",
                "fotos/sub/y.txt=dest/fotos/sub/y.txt",
                "fotos/vieja.jpg=dest/fotos/vieja.jpg"
            ]
        );
        // OPS-13: the folder stays at the source with what did not go, and is not «done».
        assert_eq!(tree(&d.join("o")), ["fotos/", "fotos/repe.jpg=nueva"]);
        assert!(r.out.done.is_empty() && r.out.errors.is_empty());
        // Now all of it goes: the source folder goes too, and it is marked as merged.
        let r = run_job(Kind::Move, &[d.join("o/fotos")], &d.join("dest"), &[(Choice::Replace, false)]);
        assert_eq!(
            r.out.done,
            [Done {
                from: d.join("o/fotos"),
                to: d.join("dest/fotos"),
                merged: true
            }]
        );
        assert_eq!(tree(&d.join("o")), Vec::<String>::new());
        assert_eq!(fs::read_to_string(d.join("dest/fotos/repe.jpg")).unwrap(), "nueva");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ops_21_replace_between_files_and_folders() {
        let d = temp("replace");
        make(
            &d,
            &[
                "o/cosa/dentro.txt",
                "o/otra=soy un archivo",
                "dest/cosa=era un archivo",
                "dest/otra/era.txt",
                "dest/otra/mas/y.txt",
            ],
        );
        let r = run_job(Kind::Copy, &[d.join("o/cosa"), d.join("o/otra")], &d.join("dest"), &[(Choice::Replace, true)]);
        assert_eq!(r.out.errors, Vec::<String>::new());
        assert_eq!(tree(&d.join("dest")), ["cosa/", "cosa/dentro.txt=o/cosa/dentro.txt", "otra=soy un archivo"]);
        assert_eq!(tree(&d.join("o")), ["cosa/", "cosa/dentro.txt=o/cosa/dentro.txt", "otra=soy un archivo"]);
        // Moving: the same, and the sources are gone.
        make(&d, &["dest2/cosa=era un archivo", "dest2/otra/era.txt"]);
        let r = run_job(Kind::Move, &[d.join("o/cosa"), d.join("o/otra")], &d.join("dest2"), &[(Choice::Replace, true)]);
        assert_eq!(r.out.errors, Vec::<String>::new());
        assert_eq!(tree(&d.join("dest2")), ["cosa/", "cosa/dentro.txt=o/cosa/dentro.txt", "otra=soy un archivo"]);
        assert_eq!(tree(&d.join("o")), Vec::<String>::new());
        fs::remove_dir_all(&d).unwrap();
    }

    /// «Dudas y posibles fallos» 1: the old one went before the copy began.
    #[cfg(unix)]
    #[test]
    fn fallo_1_a_replace_that_fails_keeps_the_old_one() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("replace-fails");
        make(
            &d,
            &["o/a.txt=nuevo", "o/dir/ok.txt", "o/dir/no.txt", "dest/a.txt=viejo", "dest/dir=viejo archivo"],
        );
        fs::set_permissions(d.join("o/a.txt"), fs::Permissions::from_mode(0o000)).unwrap();
        fs::set_permissions(d.join("o/dir/no.txt"), fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(d.join("o/a.txt")).is_ok() {
            return; // root reads everything: nothing to try
        }
        let r = run_job(Kind::Copy, &[d.join("o/a.txt"), d.join("o/dir")], &d.join("dest"), &[(Choice::Replace, true)]);
        assert_eq!(r.out.errors.len(), 2, "{:?}", r.out.errors);
        assert!(
            r.out.errors[0].starts_with(&format!("No se pudo leer «{}»: ", d.join("o/a.txt").display())),
            "{:?}",
            r.out.errors
        );
        // Both old ones are there, and no half-made copy beside them.
        assert_eq!(tree(&d.join("dest")), ["a.txt=viejo", "dir=viejo archivo"]);
        assert!(r.out.done.is_empty());
        fs::remove_dir_all(&d).unwrap();
    }

    /// «Dudas y posibles fallos» 3: moving /x/d/d to /x offered to replace
    /// the folder /x/d, which went with the source inside.
    #[test]
    fn fallo_3_a_folder_that_holds_the_source_is_not_replaced() {
        let d = temp("holds");
        make(&d, &["x/d/d=el unico", "x/d/otro.txt"]);
        for kind in [Kind::Move, Kind::Copy] {
            let r = run_job(kind, &[d.join("x/d/d")], &d.join("x"), &[(Choice::Replace, false)]);
            assert_eq!(r.out.errors, ["No se puede reemplazar «d»: contiene lo que se está copiando."]);
            assert_eq!(tree(&d.join("x")), ["d/", "d/d=el unico", "d/otro.txt=x/d/otro.txt"]);
        }
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ops_09_stopped_before_starting_and_ops_04_titles() {
        let d = temp("stop");
        make(&d, &["a.txt", "b.txt", "dest/"]);
        let request = Request {
            kind: Kind::Copy,
            sources: vec![d.join("a.txt"), d.join("b.txt")],
            dest: d.join("dest"),
            lang: Lang::Es,
            exact: Vec::new(),
        };
        let control = Control::default();
        control.cancel();
        let out = run(&request, &control, &mut |_| unreachable!());
        assert_eq!((out.cancelled, out.errors, out.done.len()), (true, vec!["Cancelado.".to_string()], 0));
        assert_eq!(tree(&d.join("dest")), Vec::<String>::new());
        assert_eq!(request.title(), "Copiando 2 elementos");
        let one = Request {
            kind: Kind::Delete,
            sources: vec![d.join("a.txt")],
            ..request.clone()
        };
        assert_eq!(one.title(), "Eliminando «a.txt»");
        assert_eq!(
            Request {
                kind: Kind::Move,
                lang: Lang::En,
                ..one
            }
            .title(),
            "Moving «a.txt»"
        );
        // A source that is gone says so and does not stop the others.
        let r = run_job(Kind::Copy, &[d.join("no-esta.txt"), d.join("a.txt")], &d.join("dest"), &[]);
        assert_eq!(r.out.errors, [format!("«{}» ya no existe.", d.join("no-esta.txt").display())]);
        assert_eq!(tree(&d.join("dest")), ["a.txt=a.txt"]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ops_11_to_exact_paths() {
        let d = temp("exact");
        make(&d, &["a.txt=hola", "dir/x.txt", "ya/esta.txt=vieja"]);
        let request = Request {
            kind: Kind::Move,
            sources: vec![d.join("a.txt"), d.join("dir"), d.join("no-esta"), d.join("ya/esta.txt")],
            dest: PathBuf::new(),
            lang: Lang::Es,
            exact: vec![
                d.join("lejos/y/mas/otro nombre.txt"),
                d.join("lejos/carpeta"),
                d.join("z"),
                d.join("ya/esta.txt"),
            ],
        };
        let out = run(&request, &Control::default(), &mut |_| unreachable!());
        // The folders on the way are made; the same path is left alone.
        assert_eq!(
            tree(&d),
            [
                "lejos/",
                "lejos/carpeta/",
                "lejos/carpeta/x.txt=dir/x.txt",
                "lejos/y/",
                "lejos/y/mas/",
                "lejos/y/mas/otro nombre.txt=hola",
                "ya/",
                "ya/esta.txt=vieja"
            ]
        );
        assert_eq!(out.errors, [format!("«{}» ya no existe.", d.join("no-esta").display())]);
        assert_eq!(
            out.done.iter().map(|x| x.to.clone()).collect::<Vec<_>>(),
            [d.join("lejos/y/mas/otro nombre.txt"), d.join("lejos/carpeta")]
        );
        fs::remove_dir_all(&d).unwrap();
    }

    /// Step 6 of OPS-10: to another disk a move is a copy and then a delete.
    /// Only runs where the machine has a second one at hand (/dev/shm).
    #[cfg(target_os = "linux")]
    #[test]
    fn ops_10_moving_to_another_disk() {
        use std::os::unix::fs::MetadataExt;
        let d = temp("disk");
        let other = PathBuf::from(format!("/dev/shm/luna-rs-jobs-disk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&other);
        if fs::create_dir_all(&other).is_err() || fs::metadata(&other).unwrap().dev() == fs::metadata(&d).unwrap().dev() {
            let _ = fs::remove_dir_all(&other);
            eprintln!("no second disk here: not tried");
            return;
        }
        make(&d, &["o/a.txt=hola", "o/dir/x.txt", "o/dir/sub/y.txt", "o/b.txt=nuevo"]);
        make(&other, &["b.txt=viejo", "dir/ya.txt"]);
        let sources: Vec<PathBuf> = ["a.txt", "dir", "b.txt"].iter().map(|n| d.join("o").join(n)).collect();
        let r = run_job(Kind::Move, &sources, &other, &[(Choice::Replace, false)]);
        assert_eq!(r.out.errors, Vec::<String>::new());
        assert_eq!(r.asked, ["b.txt"]);
        assert_eq!(
            tree(&other),
            [
                "a.txt=hola",
                "b.txt=nuevo",
                "dir/",
                "dir/sub/",
                "dir/sub/y.txt=o/dir/sub/y.txt",
                "dir/x.txt=o/dir/x.txt",
                "dir/ya.txt=dir/ya.txt"
            ]
        );
        assert_eq!(tree(&d.join("o")), Vec::<String>::new());
        assert_eq!(r.out.done.len(), 3);
        fs::remove_dir_all(&d).unwrap();
        fs::remove_dir_all(&other).unwrap();
    }
}
