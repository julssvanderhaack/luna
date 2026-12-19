//! Tests of `remote.rs`. The passwords here are made up for the tests.

use super::*;

#[test]
fn rem_18_the_password_is_taken_out() {
    assert_eq!(strip_password("sftp://ana:secreto@host/x"), "sftp://ana@host/x");
    assert_eq!(strip_password("ftp://ana:s3cr%40to@host:2121/"), "ftp://ana@host:2121/");
    // Without one, byte for byte the same.
    for same in [
        "sftp://ana@host/x",
        "smb://host/share/a%20b",
        "sftp://host:22/",
        "nfs://h/",
        "no es una dirección",
        "sftp://h/a:b@c",
    ] {
        assert_eq!(strip_password(same), same);
    }
    let (clean, password) = split_password("ftp://ana:s3cr%40to@host:2121/");
    assert_eq!(clean, "ftp://ana@host:2121/");
    assert_eq!(password.as_deref(), Some("s3cr@to"));
    assert_eq!(split_password("sftp://ana@host/").1, None);
}

#[test]
fn rem_08_addresses_are_read() {
    let a = parse("sftp://Ana%20M@Example.org:2222/home/ana").unwrap();
    assert_eq!(a.scheme, "sftp");
    assert_eq!(a.user, "Ana M");
    assert_eq!(a.host, "example.org");
    assert_eq!(a.port, Some(2222));
    assert_eq!(a.path, "/home/ana");
    assert_eq!(a.password, None);
    let v6 = parse("sftp://[fe80::1]:22/").unwrap();
    assert_eq!((v6.host.as_str(), v6.port), ("[fe80::1]", Some(22)));
    assert_eq!(parse("smb://nas").unwrap().path, "");
    // Not valid, or with no host.
    for bad in [
        "sftp://",
        "sftp:///x",
        "sftp://ana@/x",
        "sftp://host:99999/",
        "sftp://host:2a/",
        "1x://host/",
        "sftp://ho st/",
        "host",
    ] {
        assert!(parse(bad).is_none(), "{bad}");
    }
    // The password is never in what Debug shows.
    let with = parse("sftp://ana:secreto@host/").unwrap();
    assert!(!format!("{with:?}").contains("secreto"));
}

#[test]
fn rem_08_09_what_was_typed() {
    let (a, uri) = prepare("  ana@casa.local/fotos ").unwrap();
    assert_eq!(uri, "sftp://ana@casa.local/fotos");
    assert_eq!(who(&a), "ana@casa.local");
    let (a, uri) = prepare("ftp://ana:secreto@host:2121/").unwrap();
    assert_eq!(uri, "ftp://ana@host:2121/");
    assert_eq!(a.password.as_deref(), Some("secreto"));
    assert_eq!(who(&parse("smb://nas/x").unwrap()), "nas");
    // What is shown of a bad one has no password.
    assert_eq!(prepare("sftp://ana:secreto@/x").unwrap_err(), "sftp://ana@/x");
}

#[test]
fn rem_22_the_address_of_the_form() {
    let mut f = Form {
        host: " Servidor.Ejemplo.com ".into(),
        user: "julio".into(),
        ..Form::default()
    };
    assert_eq!(f.uri(), "sftp://julio@servidor.ejemplo.com/");
    f.port = 2222;
    f.folder = "datos/2024".into();
    assert_eq!(f.uri(), "sftp://julio@servidor.ejemplo.com:2222/datos/2024");
    // Anonymous FTP is the user «anonymous».
    f.kind = Kind::Ftp;
    f.anonymous = true;
    f.port = 0;
    f.folder.clear();
    assert_eq!(f.uri(), "ftp://anonymous@servidor.ejemplo.com/");
    // Anonymous SMB: no user; the share first.
    f.kind = Kind::Smb;
    f.share = "fotos".into();
    f.folder = "/2024/enero".into();
    assert_eq!(f.uri(), "smb://servidor.ejemplo.com/fotos/2024/enero");
    // NFS never has a user.
    f.kind = Kind::Nfs;
    f.anonymous = false;
    f.folder.clear();
    assert_eq!(f.uri(), "nfs://servidor.ejemplo.com/fotos");
    // Spaces are escaped; an IPv6 address goes in brackets.
    let g = Form {
        host: "fe80::1".into(),
        folder: "/mis cosas".into(),
        ..Form::default()
    };
    assert_eq!(g.uri(), "sftp://[fe80::1]/mis%20cosas");
    // REM-21.
    assert!(!Form::default().ready());
    assert!(f.ready());
}

#[test]
fn rem_22_the_form_from_a_recent_one() {
    let mut f = Form::default();
    f.fill("smb://ana@nas:4455/fotos/2024/enero");
    assert_eq!(f.kind, Kind::Smb);
    assert_eq!((f.host.as_str(), f.port, f.user.as_str()), ("nas", 4455, "ana"));
    assert_eq!((f.share.as_str(), f.folder.as_str()), ("fotos", "/2024/enero"));
    assert_eq!(f.uri(), "smb://ana@nas:4455/fotos/2024/enero");
    f.fill("sftp://julio@casa/");
    assert_eq!(f.kind, Kind::Sftp);
    assert_eq!((f.host.as_str(), f.port, f.share.as_str(), f.folder.as_str()), ("casa", 0, "", ""));
    f.fill("nfs://srv/export");
    assert_eq!((f.share.as_str(), f.folder.as_str()), ("export", ""));
    f.fill("sftp://[fe80::1]:2222/x");
    assert_eq!(f.uri(), "sftp://[fe80::1]:2222/x");
}

#[test]
fn rem_20_what_each_type_has() {
    assert_eq!(Kind::ALL.map(Kind::scheme), ["sftp", "ftp", "ftps", "smb", "nfs"]);
    assert_eq!(Kind::ALL.map(Kind::has_share), [false, false, false, true, true]);
    assert_eq!(Kind::ALL.map(Kind::may_be_anonymous), [false, true, true, true, false]);
    assert_eq!(Kind::ALL.map(Kind::has_user), [true, true, true, true, false]);
}

#[test]
fn rem_04_05_the_names_of_the_mounts() {
    let root = Path::new("/run/user/1000/gvfs");
    let m = Mount::from_dir(root, "sftp:host=example.org,user=julio,port=2222");
    assert_eq!(m.label, "julio@example.org (SSH)");
    assert_eq!(m.uri, "sftp://julio@example.org:2222/");
    assert_eq!(m.path, root.join("sftp:host=example.org,user=julio,port=2222"));
    let s = Mount::from_dir(root, "smb-share:server=nas.local,share=mis%20fotos,user=ana");
    assert_eq!(s.label, "ana@nas.local/mis fotos (SMB)");
    assert_eq!(s.uri, "smb://ana@nas.local/mis fotos/");
    assert_eq!(Mount::from_dir(root, "ftps:host=f").label, "f (FTPS)");
    assert_eq!(Mount::from_dir(root, "ftpis:host=f").label, "f (FTPS)");
    assert_eq!(Mount::from_dir(root, "nfs:host=n").label, "n (NFS)");
    assert_eq!(Mount::from_dir(root, "dav:host=d,ssl=true").label, "d (DAV)");
    assert_eq!(Mount::from_dir(root, "ftp:host=f").uri, "ftp://f/");
    let names = vec!["sftp:host=b".to_string(), "ftp:host=a".to_string()];
    assert_eq!(mounts(root, names).iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), ["a (FTP)", "b (SSH)"]);
}

#[test]
fn rem_01_02_11_paths_of_gvfs() {
    let root = Path::new("/run/user/1000/gvfs");
    let inside = root.join("sftp:host=x/datos/a");
    assert!(is_remote(&inside, root));
    assert!(!is_remote(root, root));
    assert!(!is_remote(Path::new("/run/user/1000/gvfsx/a"), root));
    assert_eq!(mount_of(&inside, root), Some(root.join("sftp:host=x")));
    assert_eq!(mount_of(Path::new("/home"), root), None);
    let mounts = "proc /proc proc rw 0 0\ngvfsd-fuse /run/user/1000/gvfs fuse.gvfsd-fuse rw,nosuid 0 0\n";
    assert!(fuse_running(mounts, root));
    assert!(!fuse_running(mounts, Path::new("/run/user/1001/gvfs")));
    let info = "display name: x\nlocal path: /run/user/1000/gvfs/sftp:host=x/\nuri: sftp://x/\n";
    assert_eq!(local_path(info), Some(PathBuf::from("/run/user/1000/gvfs/sftp:host=x/")));
    assert_eq!(local_path("uri: sftp://x/\n"), None);
}

#[test]
fn rem_17_recent_servers() {
    let mut ini = Ini::default();
    // Old entries with a password are cleaned, and what then repeats goes.
    ini.set_list(
        RECENT_KEY,
        &["sftp://ana:secreto@h/".to_string(), "sftp://ana@h/".to_string(), "smb://nas/x".to_string()],
    );
    let (list, changed) = recent(&ini);
    assert_eq!(list, ["sftp://ana@h/", "smb://nas/x"]);
    assert!(changed);
    ini.set_list(RECENT_KEY, &list);
    assert!(!recent(&ini).1);
    // The newest first, once, without password.
    add_recent(&mut ini, "smb://nas/x");
    add_recent(&mut ini, "ftp://u:clave@f/");
    assert_eq!(recent(&ini).0, ["ftp://u@f/", "smb://nas/x", "sftp://ana@h/"]);
    // Twelve at most.
    for i in 0..20 {
        add_recent(&mut ini, &format!("sftp://h{i}/"));
    }
    let (list, _) = recent(&ini);
    assert_eq!(list.len(), RECENT_MAX);
    assert_eq!(list[0], "sftp://h19/");
    assert!(!ini.text(RECENT_KEY).contains("clave"));
}

#[test]
fn rem_12_the_questions_of_gio_mount() {
    let mut t = Talk::new(None);
    assert_eq!(t.feed("Authentication Required\nEnter user and password for share “x” on “nas”:\nUs"), None);
    assert_eq!(t.feed("er: "), Some(Step::Ask(Prompt::User)));
    t.answered();
    assert_eq!(t.feed("Domain: "), Some(Step::Ask(Prompt::Domain)));
    t.answered();
    assert_eq!(t.feed("Password: "), Some(Step::Ask(Prompt::Password)));
    t.answered();
    let key = "The identity of the remote computer (h) is unknown.\nThis happens when you log in to a computer the first time.\n\n\
               The identity sent by the remote computer is SHA256:abc. If you want to be absolutely sure it is safe to continue, \
               contact the system administrator.\n[1] Log In Anyway\n[2] Cancel Login\nChoice: ";
    match t.feed(key) {
        Some(Step::Ask(Prompt::Choice { text, choices })) => {
            assert_eq!(choices, ["Log In Anyway", "Cancel Login"]);
            assert!(text.starts_with("The identity of the remote computer"));
            assert!(text.ends_with("contact the system administrator."));
            assert_eq!(
                choices.iter().map(|c| choice_label(c)).collect::<Vec<_>>(),
                ["Conectar de todos modos", "Cancelar"]
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(choice_label("Cancel"), "Cancelar");
    assert_eq!(choice_label("Otra"), "Otra");
}

#[test]
fn rem_09_the_typed_password_answers_once() {
    let mut t = Talk::new(Some("secreto".into()));
    assert_eq!(t.feed("Password: "), Some(Step::Reply("secreto".into())));
    // Wrong: the second time it is asked.
    assert_eq!(t.feed("Password: "), Some(Step::Ask(Prompt::Password)));
    // Debug never shows it.
    assert_eq!(format!("{:?}", Step::Reply("secreto".into())), "Reply(…)");
    // An empty one is no password.
    assert_eq!(Talk::new(Some(String::new())).feed("Password:"), Some(Step::Ask(Prompt::Password)));
}

#[test]
fn rem_13_14_how_it_ended() {
    let mut t = Talk::new(None);
    assert_eq!(t.outcome(true), Ok(()));
    t.feed("gio: sftp://h/: Error mounting location: Location is already mounted\n");
    assert_eq!(t.outcome(false), Ok(()));
    t.answered();
    t.feed("gio: sftp://h/: Error al montar: El sitio ya está montado\n");
    assert_eq!(t.outcome(false), Ok(()));
    t.answered();
    t.feed("Password: ");
    t.answered();
    t.feed("gio: sftp://h/: Error mounting location: Permission denied\n");
    assert_eq!(t.outcome(false), Err("Permission denied".into()));
    t.answered();
    assert_eq!(t.outcome(false), Err(String::new()));
}
