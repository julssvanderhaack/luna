//! The administrator's paths and what travels to and from the helper. The
//! copy engine is tried on real files in `luna-platform` (admin_tests.rs).

use super::*;

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

#[test]
fn adm_01_the_form_of_a_path() {
    assert!(is(&p("admin:///etc")));
    assert!(!is(&p("/etc")));
    assert!(!is(&p("sftp://host/etc")));
    assert_eq!(local_part(&p("admin:///etc")), p("/etc"));
    assert_eq!(local_part(&p("admin://")), p("/"));
    assert_eq!(local_part(&p("admin:///")), p("/"));
    assert_eq!(local_part(&p("/home/j")), p("/home/j"));
    assert!(is_root(&p("admin://")) && is_root(&p("admin:///")) && !is_root(&p("admin:///etc")));
}

#[test]
fn adm_02_conversions_and_cleaning() {
    assert_eq!(to_admin(&p("/etc/ssl/")).to_string_lossy(), "admin:///etc/ssl");
    assert_eq!(clean(&p("admin:///etc//ssl/../x/")).to_string_lossy(), "admin:///etc/x");
    assert_eq!(clean(&p("admin:///../..")).to_string_lossy(), "admin:///");
    assert_eq!(parent(&p("admin:///etc")).unwrap().to_string_lossy(), "admin:///");
    assert_eq!(parent(&p("admin:///etc/ssl")).unwrap().to_string_lossy(), "admin:///etc");
    assert_eq!(parent(&p("admin:///")), None);
    // A local path goes through the same functions.
    assert_eq!(clean(&p("/etc//ssl/../x/")), p("/etc/x"));
    assert_eq!(parent(&p("/etc/ssl")), Some(p("/etc")));
    assert_eq!(parent(&p("/")), None);
    assert_eq!(file_name(&p("admin:///etc/hosts")), "hosts");
    assert_eq!(file_name(&p("admin:///")), "");
    assert_eq!(join(&p("admin:///"), OsStr::new("etc")).to_string_lossy(), "admin:///etc");
    assert_eq!(join(&p("admin:///etc"), OsStr::new("hosts")).to_string_lossy(), "admin:///etc/hosts");
    assert_eq!(join(&p("/etc"), OsStr::new("hosts")), p("/etc/hosts"));
    assert_eq!(for_session(&p("admin:///etc")), p("/etc"));
}

#[test]
fn adm_03_urls_both_ways() {
    assert_eq!(url(&p("admin:///root/mis cosas")), "admin:///root/mis%20cosas");
    assert_eq!(url(&p("/tmp/ñ")), "file:///tmp/%C3%B1");
    assert_eq!(from_url("admin:///root/mis%20cosas/").unwrap().to_string_lossy(), "admin:///root/mis cosas");
    assert_eq!(from_url("admin:/etc").unwrap().to_string_lossy(), "admin:///etc");
    assert_eq!(from_url("admin://").unwrap().to_string_lossy(), "admin:///");
    assert_eq!(from_url("file:///tmp/%C3%B1"), Some(p("/tmp/ñ")));
    // With a host, or another scheme: nothing.
    assert_eq!(from_url("admin://host/etc"), None);
    assert_eq!(from_url("sftp://host/etc"), None);
    assert_eq!(from_url("/etc"), None);
    // And back again.
    let odd = p("admin:///tmp/a b%c/ñ");
    assert_eq!(from_url(&url(&odd)), Some(odd));
}

fn roundtrip(op: Op) {
    let fields = op.fields();
    assert_eq!(Op::parse(&fields), Some(op.clone()), "{op:?}");
    let refs: Vec<&[u8]> = fields.iter().map(Vec::as_slice).collect();
    let mut wire = Vec::new();
    write_frame(&mut wire, &refs).unwrap();
    let back = read_frame(&mut wire.as_slice()).unwrap().unwrap();
    assert_eq!(Op::parse(&back), Some(op));
}

#[test]
fn every_request_survives_the_pipe() {
    roundtrip(Op::List(p("/etc")));
    roundtrip(Op::Stat(p("/etc/a b\nc")));
    roundtrip(Op::Remove(p("/-rf")));
    roundtrip(Op::Rename(p("/etc/a"), p("/etc/$(b)")));
    roundtrip(Op::MakeDir(p("/x")));
    roundtrip(Op::MakeFile(p("/x/'y'")));
    roundtrip(Op::Symlink {
        target: p("../rel"),
        at: p("/etc/l"),
    });
    roundtrip(Op::CopyFile(p("/a"), p("/b")));
    roundtrip(Op::Finish {
        path: p("/a"),
        mode: 0o1755,
        mtime: -5,
    });
    roundtrip(Op::Give(p("/home/j/x")));
}

#[test]
fn the_paths_go_after_two_dashes_and_separate() {
    assert_eq!(
        Op::Rename(p("/a b"), p("/c")).fields(),
        vec![b"rename".to_vec(), b"--".to_vec(), b"/a b".to_vec(), b"/c".to_vec()]
    );
    assert_eq!(
        Op::Finish {
            path: p("/d"),
            mode: 0o755,
            mtime: 7
        }
        .fields()[..4],
        [b"finish".to_vec(), b"755".to_vec(), b"7".to_vec(), b"--".to_vec()]
    );
}

#[test]
fn what_is_not_exactly_a_request_is_refused() {
    let f = |v: &[&str]| -> Vec<Vec<u8>> { v.iter().map(|s| s.as_bytes().to_vec()).collect() };
    assert_eq!(Op::parse(&f(&["list", "/etc"])), None, "no --");
    assert_eq!(Op::parse(&f(&["list", "--", "etc"])), None, "relative");
    assert_eq!(Op::parse(&f(&["list", "--", "-rf"])), None, "an option");
    assert_eq!(Op::parse(&f(&["list", "--", "/a", "/b"])), None, "one too many");
    assert_eq!(Op::parse(&f(&["rename", "--", "/a"])), None, "one too few");
    assert_eq!(Op::parse(&f(&["chmod", "--", "/etc/shadow"])), None, "not an operation");
    assert_eq!(Op::parse(&f(&["sh", "-c", "--", "/x"])), None);
    assert_eq!(Op::parse(&f(&["finish", "7777777", "0", "--", "/a"])), None, "mode out of range");
    assert_eq!(Op::parse(&f(&["finish", "755", "x", "--", "/a"])), None);
    assert_eq!(Op::parse(&[b"list".to_vec(), b"--".to_vec(), b"/a\0b".to_vec()]), None, "NUL");
    assert_eq!(Op::parse(&f(&[])), None);
    // A frame that says it is larger than allowed is not read.
    let mut huge = Vec::new();
    huge.extend_from_slice(&1000u32.to_le_bytes());
    assert!(read_frame(&mut huge.as_slice()).is_err());
    let mut long = Vec::new();
    long.extend_from_slice(&1u32.to_le_bytes());
    long.extend_from_slice(&u32::MAX.to_le_bytes());
    assert!(read_frame(&mut long.as_slice()).is_err());
    // A cut frame is an error; nothing at all is the end.
    assert!(read_frame(&mut [1u8, 0].as_slice()).is_err());
    assert!(read_frame(&mut [].as_slice()).unwrap().is_none());
}

fn item(name: &str, kind: Type) -> Item {
    Item {
        name: OsString::from(name),
        kind,
        is_dir: kind == Type::Dir,
        broken: false,
        size: 3,
        mode: 0o100644,
        uid: 0,
        mtime: 1_700_000_000,
        link_target: None,
    }
}

#[test]
fn adm_08_items_become_entries() {
    let mut link = item(".enlace", Type::Link);
    link.broken = true;
    link.link_target = Some(p("/no/está"));
    for i in [item("hosts", Type::File), item("ssl", Type::Dir), link.clone()] {
        let fields = Reply::Item(i.clone()).fields();
        assert_eq!(Reply::parse(&fields), Some(Reply::Item(i)));
    }
    let e = link.entry(&p("admin:///etc"));
    assert_eq!(e.path.to_string_lossy(), "admin:///etc/.enlace");
    assert!(e.hidden && e.is_link && e.broken && !e.is_dir);
    assert_eq!(e.link_target, Some(p("/no/está")));
    let d = item("ssl", Type::Dir).entry(&p("admin:///etc"));
    assert!(d.is_dir && d.size.is_none() && !d.hidden);
    assert_eq!(d.uid, Some(0));
    // A name that is a path is no item.
    let mut bad = Reply::Item(item("x", Type::File)).fields();
    bad[1] = b"../x".to_vec();
    assert_eq!(Reply::parse(&bad), None);
}

#[test]
fn adm_07_failures_keep_their_reason() {
    for why in [
        Why::Denied,
        Why::Exists,
        Why::NotSupported,
        Why::NotFound,
        Why::Cancelled,
        Why::Helper,
        Why::Other,
    ] {
        let r = Reply::Failed(Failure::new(why, "texto"));
        assert_eq!(Reply::parse(&r.fields()), Some(r));
    }
    assert_eq!(Failure::of(&io::Error::from(io::ErrorKind::PermissionDenied)).why, Why::Denied);
    assert_eq!(Failure::of(&io::Error::from(io::ErrorKind::CrossesDevices)).why, Why::NotSupported);
    assert_eq!(Failure::new(Why::Cancelled, "x").message(Lang::Es), "Cancelado.");
    assert_eq!(Failure::new(Why::Other, "lo que dice").message(Lang::Es), "lo que dice");
}

#[test]
fn adm_11_names_that_cannot_be_given() {
    for bad in ["", ".", "..", "a/b", "/"] {
        assert!(!valid_name(bad), "{bad:?}");
    }
    assert!(valid_name("...") && valid_name(".oculto") && valid_name("a b"));
}

/// The helper's own loop of requests over memory: what `perform` writes
/// is what `ByWire` reads.
struct Echo<'a>(&'a dyn Ops);

impl Wire for Echo<'_> {
    fn ask(&self, op: &Op, each: &mut dyn FnMut(&Reply)) -> Result<(), Failure> {
        let parsed = Op::parse(&op.fields()).expect("a valid request");
        let mut result = Ok(());
        perform(self.0, &parsed, &mut |r| {
            let r = Reply::parse(&r.fields()).expect("a valid reply");
            match &r {
                Reply::Failed(f) => result = Err(f.clone()),
                Reply::Done => {}
                _ => each(&r),
            }
        });
        result
    }
}

/// Answers from a fixed list, and fails what it does not know.
struct Fixed;

impl Ops for Fixed {
    fn list(&self, dir: &Path) -> Result<Vec<Item>, Failure> {
        if dir == Path::new("/root") {
            return Err(Failure::new(Why::Denied, "no"));
        }
        Ok(vec![item("a", Type::File), item("b", Type::Dir)])
    }
    fn stat(&self, path: &Path) -> Result<Option<Item>, Failure> {
        Ok((path == Path::new("/etc/a")).then(|| item("a", Type::File)))
    }
    fn remove(&self, _: &Path) -> Result<(), Failure> {
        Ok(())
    }
    fn rename(&self, _: &Path, _: &Path) -> Result<(), Failure> {
        Err(Failure::new(Why::Exists, "ya"))
    }
    fn make_dir(&self, _: &Path) -> Result<(), Failure> {
        Ok(())
    }
    fn make_file(&self, _: &Path) -> Result<(), Failure> {
        Ok(())
    }
    fn symlink(&self, _: &Path, _: &Path) -> Result<(), Failure> {
        Ok(())
    }
    fn copy_file(&self, _: &Path, _: &Path, progress: &mut dyn FnMut(u64)) -> Result<(), Failure> {
        progress(4 << 20);
        progress(1);
        Ok(())
    }
    fn finish(&self, _: &Path, _: u32, _: i64) -> Result<(), Failure> {
        Ok(())
    }
    fn give(&self, _: &Path) -> Result<(), Failure> {
        Ok(())
    }
}

#[test]
fn requests_and_replies_go_through_the_frames() {
    let fixed = Fixed;
    let ops = ByWire(Echo(&fixed));
    let names: Vec<_> = ops.list(Path::new("/etc")).unwrap().into_iter().map(|i| i.name).collect();
    assert_eq!(names, ["a", "b"]);
    assert_eq!(ops.list(Path::new("/root")).unwrap_err().why, Why::Denied);
    assert!(ops.stat(Path::new("/etc/a")).unwrap().is_some());
    assert!(ops.stat(Path::new("/etc/z")).unwrap().is_none());
    assert!(exists(&ops, Path::new("/etc/a")) && !exists(&ops, Path::new("/etc/z")));
    assert_eq!(free_name(&ops, Path::new("admin:///etc"), "a", Lang::Es), "a (copia)");
    assert_eq!(ops.rename(Path::new("/a"), Path::new("/b")).unwrap_err().why, Why::Exists);
    let mut got = Vec::new();
    ops.copy_file(Path::new("/a"), Path::new("/b"), &mut |n| got.push(n)).unwrap();
    assert_eq!(got, [4 << 20, 1]);
}
