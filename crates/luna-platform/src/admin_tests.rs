//! The operations on real files and the copy engine over them, as the
//! plain user in a folder of the test's own: nothing here is ever run
//! with more rights, and pkexec is never started.

use super::*;
use luna_core::admin::run;
use luna_core::jobs::{Answer, Choice, Conflict, Control, Kind, Request};
use luna_core::Lang;
use std::sync::atomic::{AtomicU64, Ordering};

fn temp(name: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let d = std::env::temp_dir().join(format!("luna-admin-{name}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn admin(p: &Path) -> PathBuf {
    adm::to_admin(p)
}

fn request(kind: Kind, sources: Vec<PathBuf>, dest: PathBuf) -> Request {
    Request {
        kind,
        sources,
        dest,
        lang: Lang::Es,
        exact: Vec::new(),
    }
}

fn never(_: &Conflict) -> Answer {
    panic!("no question was expected")
}

fn answer(choice: Choice) -> impl FnMut(&Conflict) -> Answer {
    move |_| Answer { choice, for_all: false }
}

#[cfg(unix)]
fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::MetadataExt as _;
    std::fs::symlink_metadata(p).unwrap().mode() & 0o7777
}

#[test]
fn adm_08_listing_gives_what_the_view_needs() {
    let d = temp("list");
    std::fs::write(d.join("a.txt"), b"hola").unwrap();
    std::fs::create_dir(d.join("sub")).unwrap();
    std::fs::write(d.join(".oculto"), b"").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("sub", d.join("al-dir")).unwrap();
        std::os::unix::fs::symlink("no-está", d.join("roto")).unwrap();
    }
    let mut items = Local::default().list(&d).unwrap();
    items.sort_by(|a, b| a.name.cmp(&b.name));
    let entries: Vec<_> = items.iter().map(|i| i.entry(&admin(&d))).collect();
    let find = |n: &str| entries.iter().find(|e| e.name == n).unwrap();
    assert_eq!(find("a.txt").size, Some(4));
    assert!(find(".oculto").hidden);
    assert!(find("sub").is_dir);
    assert!(adm::is(&find("a.txt").path));
    #[cfg(unix)]
    {
        let l = find("al-dir");
        assert!(l.is_link && l.is_dir && !l.broken, "a link takes its target's data");
        let r = find("roto");
        assert!(r.is_link && r.broken && !r.is_dir);
        assert_eq!(r.link_target.as_deref(), Some(Path::new("no-está")));
    }
    // ADM-09: a broken link exists; what is not there does not.
    #[cfg(unix)]
    assert!(adm::exists(&Local::default(), &d.join("roto")));
    assert!(!adm::exists(&Local::default(), &d.join("nada")));
    assert!(Local::default().list(&d.join("nada")).is_err());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn adm_10_to_12_remove_rename_and_make() {
    let d = temp("ops");
    let ops = Local::default();
    std::fs::create_dir_all(d.join("árbol/hondo")).unwrap();
    std::fs::write(d.join("árbol/hondo/f"), b"x").unwrap();
    std::fs::create_dir(d.join("fuera")).unwrap();
    std::fs::write(d.join("fuera/vale"), b"no se toca").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(d.join("fuera"), d.join("árbol/enlace")).unwrap();
    // ADM-10: the whole tree; the link goes, never what it points to.
    ops.remove(&d.join("árbol")).unwrap();
    assert!(!d.join("árbol").exists());
    assert_eq!(std::fs::read(d.join("fuera/vale")).unwrap(), b"no se toca");
    // ADM-11 (the window refuses bad names before asking): never over another.
    std::fs::write(d.join("a"), b"a").unwrap();
    std::fs::write(d.join("b"), b"b").unwrap();
    assert_eq!(ops.rename(&d.join("a"), &d.join("b")).unwrap_err().why, Why::Exists);
    assert_eq!(std::fs::read(d.join("b")).unwrap(), b"b");
    ops.rename(&d.join("a"), &d.join("c")).unwrap();
    assert!(d.join("c").exists() && !d.join("a").exists());
    // ADM-12: never over what is there.
    assert_eq!(ops.make_dir(&d.join("b")).unwrap_err().why, Why::Exists);
    assert_eq!(ops.make_file(&d.join("b")).unwrap_err().why, Why::Exists);
    assert_eq!(std::fs::read(d.join("b")).unwrap(), b"b");
    ops.make_dir(&d.join("nueva")).unwrap();
    ops.make_file(&d.join("nuevo.txt")).unwrap();
    assert!(d.join("nueva").is_dir() && d.join("nuevo.txt").is_file());
    std::fs::remove_dir_all(&d).unwrap();
}

#[cfg(unix)]
#[test]
fn adm_13_a_copy_loses_setuid_keeps_the_date_and_links_stay_links() {
    use std::os::unix::fs::PermissionsExt as _;
    let d = temp("copy");
    let (from, to) = (d.join("de"), d.join("a"));
    std::fs::create_dir_all(from.join("pegajosa")).unwrap();
    std::fs::create_dir(&to).unwrap();
    std::fs::write(from.join("prog"), b"#!/bin/sh\n").unwrap();
    // Where a setuid file may not be made (the Nix build sandbox), the rest
    // is still checked with a plain one.
    if std::fs::set_permissions(from.join("prog"), std::fs::Permissions::from_mode(0o4755)).is_err() {
        std::fs::set_permissions(from.join("prog"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::set_permissions(from.join("pegajosa"), std::fs::Permissions::from_mode(0o1777)).unwrap();
    let old = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    std::fs::File::options().write(true).open(from.join("prog")).unwrap().set_modified(old).unwrap();
    std::os::unix::fs::symlink("prog", from.join("enlace")).unwrap();
    let ops = Local::default();
    let out = run(
        &request(Kind::Copy, vec![admin(&from)], admin(&to)),
        &Control::default(),
        &ops,
        &ops,
        &mut never,
    );
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let copy = to.join("de");
    assert_eq!(mode(&copy.join("prog")), 0o755, "no setuid");
    assert_eq!(mode(&copy.join("pegajosa")), 0o1777, "a folder keeps its sticky bit");
    assert_eq!(std::fs::metadata(copy.join("prog")).unwrap().modified().unwrap(), old);
    assert_eq!(std::fs::read_link(copy.join("enlace")).unwrap(), Path::new("prog"));
    assert_eq!(out.done.len(), 1);
    assert_eq!(out.done[0].to, admin(&copy));
    // A pipe is not read for ever.
    let pipe = d.join("tubo");
    let made = rustix::fs::mknodat(
        rustix::fs::CWD,
        &pipe,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        0,
    );
    made.unwrap();
    let e = ops.copy_file(&pipe, &d.join("otro"), &mut |_| {}).unwrap_err();
    assert_eq!(e.why, Why::NotSupported);
    assert!(!d.join("otro").exists());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn adm_14_a_move_is_a_rename_when_it_can_be() {
    let d = temp("move");
    std::fs::create_dir_all(d.join("de/carpeta")).unwrap();
    std::fs::write(d.join("de/carpeta/f"), b"f").unwrap();
    std::fs::create_dir(d.join("a")).unwrap();
    let ops = Local::default();
    let req = request(Kind::Move, vec![admin(&d.join("de/carpeta"))], admin(&d.join("a")));
    let out = run(&req, &Control::default(), &ops, &ops, &mut never);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert!(d.join("a/carpeta/f").exists() && !d.join("de/carpeta").exists());
    // Into the folder it is already in: nothing.
    let out = run(
        &request(Kind::Move, vec![admin(&d.join("a/carpeta"))], admin(&d.join("a"))),
        &Control::default(),
        &ops,
        &ops,
        &mut never,
    );
    assert!(out.done.is_empty() && out.errors.is_empty());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn adm_15_folders_merge_and_each_conflict_is_asked() {
    let d = temp("merge");
    std::fs::create_dir_all(d.join("de/x")).unwrap();
    std::fs::write(d.join("de/x/uno"), b"nuevo").unwrap();
    std::fs::write(d.join("de/x/dos"), b"nuevo").unwrap();
    std::fs::create_dir_all(d.join("a/x")).unwrap();
    std::fs::write(d.join("a/x/uno"), b"viejo").unwrap();
    std::fs::write(d.join("a/x/tres"), b"suyo").unwrap();
    let ops = Local::default();
    let mut asked = Vec::new();
    let mut ask = |c: &Conflict| {
        asked.push(c.name.clone());
        Answer {
            choice: Choice::Skip,
            for_all: false,
        }
    };
    let out = run(
        &request(Kind::Move, vec![admin(&d.join("de/x"))], admin(&d.join("a"))),
        &Control::default(),
        &ops,
        &ops,
        &mut ask,
    );
    assert_eq!(asked, ["uno"]);
    // Skipping one leaves the whole not complete, the rest goes.
    assert!(out.done.is_empty());
    assert_eq!(std::fs::read(d.join("a/x/uno")).unwrap(), b"viejo");
    assert_eq!(std::fs::read(d.join("a/x/dos")).unwrap(), b"nuevo");
    assert!(d.join("a/x/tres").exists());
    // The source folder stays: not everything in it moved.
    assert!(d.join("de/x/uno").exists() && !d.join("de/x/dos").exists());
    // Replace, and keep both.
    let out = run(
        &request(Kind::Copy, vec![admin(&d.join("de/x/uno"))], admin(&d.join("a/x"))),
        &Control::default(),
        &ops,
        &ops,
        &mut answer(Choice::KeepBoth),
    );
    assert!(out.errors.is_empty());
    assert_eq!(std::fs::read(d.join("a/x/uno (copia)")).unwrap(), b"nuevo");
    assert_eq!(out.done[0].to, admin(&d.join("a/x/uno (copia)")));
    let out = run(
        &request(Kind::Copy, vec![admin(&d.join("de/x/uno"))], admin(&d.join("a/x"))),
        &Control::default(),
        &ops,
        &ops,
        &mut answer(Choice::Replace),
    );
    assert!(out.errors.is_empty());
    assert_eq!(std::fs::read(d.join("a/x/uno")).unwrap(), b"nuevo");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn adm_16_errors_pile_up_and_cancel_stops_quietly() {
    let d = temp("errors");
    std::fs::write(d.join("bueno"), b"b").unwrap();
    std::fs::create_dir(d.join("a")).unwrap();
    let ops = Local::default();
    let req = request(Kind::Copy, vec![admin(&d.join("no-está")), admin(&d.join("bueno"))], admin(&d.join("a")));
    let out = run(&req, &Control::default(), &ops, &ops, &mut never);
    assert_eq!(out.errors.len(), 1, "{:?}", out.errors);
    assert!(d.join("a/bueno").exists(), "a failure does not stop its siblings");
    let control = Control::default();
    control.cancel();
    let out = run(&req, &control, &ops, &ops, &mut never);
    assert!(out.cancelled && out.errors.is_empty());
    // Cancel as the answer to a conflict.
    let out = run(&req, &Control::default(), &ops, &ops, &mut answer(Choice::Cancel));
    assert!(out.cancelled && out.done.is_empty());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn adm_17_progress_in_bytes() {
    let d = temp("bytes");
    std::fs::write(d.join("grande"), vec![7u8; (9 << 20) + 5]).unwrap();
    let mut steps = Vec::new();
    Local::default().copy_file(&d.join("grande"), &d.join("copia"), &mut |n| steps.push(n)).unwrap();
    assert_eq!(steps.iter().sum::<u64>(), (9 << 20) + 5);
    assert!(steps.len() <= 3 && steps[0] >= 4 << 20, "{steps:?}");
    let control = Control::default();
    let ops = Local::default();
    std::fs::create_dir(d.join("a")).unwrap();
    run(
        &request(Kind::Copy, vec![admin(&d.join("grande"))], admin(&d.join("a"))),
        &control,
        &ops,
        &ops,
        &mut never,
    );
    let p = control.progress();
    assert_eq!((p.files_total, p.files_done, p.bytes_done), (1, 1, (9 << 20) + 5));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn adm_18_not_into_itself_and_deleting() {
    let d = temp("itself");
    std::fs::create_dir_all(d.join("x/y")).unwrap();
    let ops = Local::default();
    let out = run(
        &request(Kind::Copy, vec![admin(&d.join("x"))], admin(&d.join("x/y"))),
        &Control::default(),
        &ops,
        &ops,
        &mut never,
    );
    assert_eq!(out.errors, ["No se puede copiar «x» dentro de sí misma."]);
    // A plain path inside an administrator's one is the same folder.
    let out = run(
        &request(Kind::Copy, vec![d.join("x")], admin(&d.join("x/y"))),
        &Control::default(),
        &ops,
        &ops,
        &mut never,
    );
    assert_eq!(out.errors.len(), 1);
    // In the same folder a copy takes a free name.
    let out = run(
        &request(Kind::Copy, vec![admin(&d.join("x"))], admin(&d)),
        &Control::default(),
        &ops,
        &ops,
        &mut never,
    );
    assert!(out.errors.is_empty() && d.join("x (copia)/y").is_dir());
    let out = run(
        &request(Kind::Delete, vec![admin(&d.join("x")), admin(&d.join("nada"))], PathBuf::new()),
        &Control::default(),
        &ops,
        &ops,
        &mut never,
    );
    assert!(!d.join("x").exists());
    assert_eq!(out.done.len(), 1);
    assert!(out.errors[0].starts_with("No se pudo eliminar «nada»: "), "{:?}", out.errors);
    std::fs::remove_dir_all(&d).unwrap();
}

/// Counts what each side was asked, to tell which did the work.
struct Counting<'a>(&'a Local, AtomicU64);

impl Ops for Counting<'_> {
    fn list(&self, dir: &Path) -> Result<Vec<Item>, Failure> {
        self.1.fetch_add(1, Ordering::Relaxed);
        self.0.list(dir)
    }
    fn stat(&self, path: &Path) -> Result<Option<Item>, Failure> {
        self.1.fetch_add(1, Ordering::Relaxed);
        self.0.stat(path)
    }
    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.1.fetch_add(1, Ordering::Relaxed);
        self.0.remove(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.1.fetch_add(1, Ordering::Relaxed);
        self.0.rename(from, to)
    }
    fn make_dir(&self, path: &Path) -> Result<(), Failure> {
        self.1.fetch_add(1, Ordering::Relaxed);
        self.0.make_dir(path)
    }
    fn make_file(&self, path: &Path) -> Result<(), Failure> {
        self.1.fetch_add(1, Ordering::Relaxed);
        self.0.make_file(path)
    }
    fn symlink(&self, target: &Path, at: &Path) -> Result<(), Failure> {
        self.1.fetch_add(1, Ordering::Relaxed);
        self.0.symlink(target, at)
    }
    fn copy_file(&self, from: &Path, to: &Path, progress: &mut dyn FnMut(u64)) -> Result<(), Failure> {
        self.1.fetch_add(1, Ordering::Relaxed);
        self.0.copy_file(from, to, progress)
    }
    fn finish(&self, path: &Path, mode: u32, mtime: i64) -> Result<(), Failure> {
        self.1.fetch_add(1, Ordering::Relaxed);
        self.0.finish(path, mode, mtime)
    }
    fn give(&self, path: &Path) -> Result<(), Failure> {
        self.1.fetch_add(10_000, Ordering::Relaxed);
        self.0.give(path)
    }
}

#[test]
fn ops_70_only_what_touches_root_goes_to_the_helper_and_what_leaves_is_given() {
    let d = temp("sides");
    std::fs::write(d.join("local"), b"l").unwrap();
    std::fs::write(d.join("suyo"), b"r").unwrap();
    std::fs::create_dir(d.join("a")).unwrap();
    let plain = Local::default();
    let (root, user) = (Counting(&plain, AtomicU64::new(0)), Counting(&plain, AtomicU64::new(0)));
    // Into a plain folder: one from root's, one plain.
    let req = request(Kind::Copy, vec![admin(&d.join("suyo")), d.join("local")], d.join("a"));
    let out = run(&req, &Control::default(), &root, &user, &mut never);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let (r, u) = (root.1.load(Ordering::Relaxed), user.1.load(Ordering::Relaxed));
    assert!(r >= 10_000, "what came out of root's folder is given to the user");
    assert!(u > 0 && u < 10_000, "the plain copy is not the helper's, and is not given");
    assert_eq!(out.done[0].to, d.join("a/suyo"));
    // Into root's folder nothing is given away.
    let root = Counting(&plain, AtomicU64::new(0));
    run(
        &request(Kind::Copy, vec![d.join("local")], admin(&d)),
        &Control::default(),
        &root,
        &plain,
        &mut never,
    );
    assert!(root.1.load(Ordering::Relaxed) < 10_000);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn adm_04_the_helper_answers_only_its_requests() {
    let d = temp("serve");
    std::fs::write(d.join("f"), b"f").unwrap();
    let mut input = Vec::new();
    for op in [Op::List(d.clone()), Op::MakeDir(d.join("n")), Op::MakeDir(d.join("n"))] {
        let fields = op.fields();
        let refs: Vec<&[u8]> = fields.iter().map(Vec::as_slice).collect();
        adm::write_frame(&mut input, &refs).unwrap();
    }
    let mut output = Vec::new();
    let code = serve(Box::new(io::Cursor::new(input.clone())), &mut output, &Local::default(), Duration::from_secs(5));
    assert_eq!(code, 0, "the end of the pipe ends it");
    let mut replies = Vec::new();
    let mut r = output.as_slice();
    while let Some(f) = adm::read_frame(&mut r).unwrap() {
        replies.push(Reply::parse(&f).unwrap());
    }
    assert_eq!(replies[0], Reply::Ready);
    assert!(matches!(&replies[1], Reply::Item(i) if i.name == "f"));
    assert_eq!(replies[2], Reply::Done);
    assert_eq!(replies[3], Reply::Done);
    assert!(matches!(&replies[4], Reply::Failed(f) if f.why == Why::Exists));
    assert_eq!(replies.len(), 5);
    // Something that is not a request: it stops, and does nothing more.
    let mut input = Vec::new();
    adm::write_frame(&mut input, &[b"sh", b"-c", b"--", b"/tmp/x"]).unwrap();
    adm::write_frame(&mut input, &[b"mkdir", b"--", d.join("no").as_os_str().as_encoded_bytes()]).unwrap();
    let mut output = Vec::new();
    assert_eq!(
        serve(Box::new(io::Cursor::new(input)), &mut output, &Local::default(), Duration::from_secs(5)),
        2
    );
    assert!(!d.join("no").exists());
    // Nothing asked: it goes after the time it waits.
    let (reader, _keep) = std::io::pipe().unwrap();
    let mut output = Vec::new();
    assert_eq!(serve(Box::new(reader), &mut output, &Local::default(), Duration::from_millis(50)), 0);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn adm_05_the_command_is_pkexec_with_separate_arguments() {
    let cmd = helper_command(Path::new("/nix/store/x/bin/luna rs"));
    assert_eq!(cmd.name(), "pkexec");
    assert_eq!(cmd.argv(), ["/nix/store/x/bin/luna rs", "--admin-helper"]);
    assert_eq!(refused(Some(126)).why, Why::Cancelled);
    assert_eq!(refused(Some(127)).why, Why::Denied);
}

#[test]
fn adm_30_a_read_only_copy() {
    let d = temp("ro");
    std::fs::write(d.join("secreto"), b"s").unwrap();
    std::fs::create_dir(d.join("privada")).unwrap();
    let copy = read_only_copy(&Local::default(), &d.join("secreto"), &d.join("privada")).unwrap();
    assert_eq!(copy, d.join("privada/secreto"));
    assert_eq!(std::fs::read(&copy).unwrap(), b"s");
    #[cfg(unix)]
    assert_eq!(mode(&copy), 0o400);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    std::fs::remove_dir_all(&d).unwrap();
}

#[cfg(unix)]
#[test]
fn pan_51_a_folder_that_cannot_be_entered() {
    use std::os::unix::fs::PermissionsExt as _;
    let d = temp("locked");
    let closed = d.join("cerrada");
    std::fs::create_dir(&closed).unwrap();
    assert!(!locked(&closed));
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    // root reads everything: there the test says nothing.
    let am_root = uzers::get_current_uid() == 0;
    assert_eq!(locked(&closed), !am_root);
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::remove_dir_all(&d).unwrap();
}
