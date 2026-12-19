use super::*;
use crate::i18n::Lang;

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn images() -> Filter {
    Filter {
        name: "Imágenes".into(),
        rules: vec![Rule::Glob("*.png".into()), Rule::Mime("image/jpeg".into())],
    }
}

fn texts() -> Filter {
    Filter {
        name: "Textos".into(),
        rules: vec![Rule::Mime("text/*".into())],
    }
}

fn now<'a>(here: &'a Path, selected: &'a [(PathBuf, bool)], name: &'a str) -> Now<'a> {
    Now {
        here,
        here_real: true,
        selected,
        name,
    }
}

#[test]
fn cho_01_02_the_names_on_the_bus() {
    assert_eq!(SERVICE, "org.freedesktop.impl.portal.desktop.luna_rs");
    assert_eq!(OBJECT, "/org/freedesktop/portal/desktop");
    assert_eq!(INTERFACE, "org.freedesktop.impl.portal.FileChooser");
    assert_eq!(IDLE.as_secs(), 120);
}

#[test]
fn cho_06_each_method_reads_its_options() {
    let given = || Given {
        multiple: Some(true),
        directory: Some(true),
        filters: vec![images(), texts()],
        current_filter: Some(texts()),
        current_name: Some("informe.txt".into()),
        current_folder: Some(b"/home/ana/Documentos\0".to_vec()),
        current_file: None,
        accept_label: Some("_Subir".into()),
        files: vec![b"/tmp/x/uno.txt\0".to_vec(), b"dos.txt".to_vec()],
    };
    let open = Options::read(Kind::Open, given());
    assert!(open.multiple && open.directory);
    assert_eq!(open.filters.len(), 2);
    assert_eq!(open.current_filter.as_deref(), Some("Textos"));
    assert_eq!(open.current_name, "", "only in SaveFile");
    assert_eq!(open.current_folder, Some(p("/home/ana/Documentos")), "without its zero");
    assert_eq!(open.accept_label, "Subir");
    let save = Options::read(Kind::Save, given());
    assert!(!save.multiple && !save.directory, "only in OpenFile");
    assert_eq!(save.current_name, "informe.txt");
    let many = Options::read(Kind::SaveFiles, given());
    assert!(many.filters.is_empty(), "no filters in SaveFiles");
    assert_eq!(many.files, ["uno.txt", "dos.txt"], "only the names");
    // Rules on the wire: 0 a wildcard, 1 a MIME type, nothing else.
    assert_eq!(Rule::from_wire(0, "*.c"), Some(Rule::Glob("*.c".into())));
    assert_eq!(Rule::from_wire(1, "text/x-c"), Some(Rule::Mime("text/x-c".into())));
    assert_eq!(Rule::from_wire(7, "x"), None);
    assert_eq!(Rule::Mime("a/b".into()).to_wire(), (1, "a/b".into()));
    assert_eq!(bytes_path(b"\0\0"), None);
    assert_eq!(bytes_path(b"/a b\0"), Some(p("/a b")));
}

#[test]
fn cho_07_titles_and_the_button() {
    let mut o = Options::default();
    assert_eq!(title(Kind::Open, ""), "Abrir");
    assert_eq!(title(Kind::SaveFiles, ""), "Guardar");
    assert_eq!(title(Kind::Save, "Exportar"), "Exportar");
    assert_eq!(accept_label(Kind::Open, &o), "Abrir");
    assert_eq!(accept_label(Kind::Save, &o), "Guardar");
    o.directory = true;
    assert_eq!(accept_label(Kind::Open, &o), "Elegir");
    o.accept_label = "Subir".into();
    assert_eq!(accept_label(Kind::Open, &o), "Subir");
}

#[test]
fn cho_08_where_it_starts() {
    let home = p("/home/ana");
    let real = |d: &Path| d == Path::new("/srv/fotos") || d == Path::new("/home/ana/Documentos");
    let mut o = Options {
        current_folder: Some(p("/home/ana/Documentos")),
        ..Default::default()
    };
    assert_eq!(start(&o, &home, &real).folder, p("/home/ana/Documentos"));
    // `current_file` wins, is selected and lends its name.
    o.current_file = Some(p("/srv/fotos/playa.jpg"));
    let s = start(&o, &home, &real);
    assert_eq!(
        (s.folder, s.select, s.name.as_str()),
        (p("/srv/fotos"), Some(p("/srv/fotos/playa.jpg")), "playa.jpg")
    );
    o.current_name = "otra.jpg".into();
    assert_eq!(start(&o, &home, &real).name, "otra.jpg");
    // A folder that is not there: home.
    let o = Options {
        current_folder: Some(p("/no/hay")),
        ..Default::default()
    };
    assert_eq!(start(&o, &home, &real).folder, home);
    // The name ready to type over.
    assert_eq!(name_selection("foto.final.png"), 0..10);
    assert_eq!(name_selection(".bashrc"), 0..7);
    assert_eq!(name_selection("LÉAME"), 0..5);
    assert_eq!(name_selection("año.txt"), 0..3, "characters, not bytes");
}

#[test]
fn cho_10_filters() {
    assert!(glob("*.png", "FOTO2.PNG"));
    assert!(glob("*.PNG", "foto.png"));
    assert!(!glob("*.png", "foto.png.txt"), "the whole name");
    assert!(glob("informe-??.odt", "informe-07.odt"));
    assert!(glob("*.[ch]", "main.c") && glob("*.[ch]", "MAIN.H") && !glob("*.[ch]", "main.o"));
    assert!(glob("[!.]*", "a") && !glob("[!.]*", ".a"));
    assert!(glob("[a-c]*", "Beta"));
    assert!(glob("[", "["), "an unclosed set is itself");
    let f = images();
    assert!(f.passes("x.png", "image/png"));
    assert!(f.passes("x.jfif", "image/jpeg"), "by type");
    assert!(!f.passes("x.gif", "image/gif"));
    assert!(texts().passes("notas", "text/plain"));
    // Folders always pass; with `directory`, no files at all.
    let mut o = Options {
        filters: vec![images(), texts()],
        current_filter: Some("Textos".into()),
        ..Default::default()
    };
    assert_eq!(o.first_filter(), Some(1));
    assert!(o.shows(Some(0), "fotos", "inode/directory", true));
    assert!(!o.shows(Some(0), "a.txt", "text/plain", false));
    assert!(o.shows(Some(1), "a.txt", "text/plain", false));
    o.current_filter = Some("Ninguno".into());
    assert_eq!(o.first_filter(), Some(0));
    o.directory = true;
    assert!(!o.shows(Some(1), "a.txt", "text/plain", false));
    assert!(o.shows(None, "sub", "inode/directory", true));
    assert_eq!(Options::default().first_filter(), None);
    assert!(Options::default().shows(None, "lo-que-sea", "application/octet-stream", false));
}

#[test]
fn cho_11_12_when_it_can_accept() {
    let here = p("/home/ana");
    let none: Vec<(PathBuf, bool)> = vec![];
    let file = vec![(p("/home/ana/a.txt"), false)];
    let open = Options::default();
    let dirs = Options {
        directory: true,
        ..Default::default()
    };
    assert!(!can_accept(Kind::Open, &open, &now(&here, &none, "")));
    assert!(can_accept(Kind::Open, &open, &now(&here, &file, "")));
    assert!(can_accept(Kind::Open, &dirs, &now(&here, &none, "")), "the folder shown");
    assert!(can_accept(Kind::SaveFiles, &open, &now(&here, &none, "")));
    assert!(!can_accept(Kind::Save, &open, &now(&here, &none, "  ")));
    assert!(can_accept(Kind::Save, &open, &now(&here, &none, "x")));
    let mut virt = now(&here, &none, "x");
    virt.here_real = false; // Recientes, Papelera…
    assert!(!can_accept(Kind::Save, &open, &virt));
    assert!(!can_accept(Kind::SaveFiles, &open, &virt));
    assert!(!can_accept(Kind::Open, &dirs, &virt));
    // CHO-12: a file picked while saving lends its name.
    assert_eq!(name_from_selection(Kind::Save, &file).as_deref(), Some("a.txt"));
    assert_eq!(name_from_selection(Kind::Open, &file), None);
    assert_eq!(name_from_selection(Kind::Save, &[(p("/home/ana/sub"), true)]), None);
}

#[test]
fn cho_13_accepting_to_open() {
    let here = p("/home/ana");
    let never = |_: &Path| false;
    let files = Options::default();
    let one = vec![(p("/home/ana/sub"), true)];
    let d = accept(Kind::Open, &files, &now(&here, &one, ""), &never, &never, Lang::Es);
    assert_eq!(d, Decision::Enter(p("/home/ana/sub"), false), "a folder alone: into it");
    let mixed = vec![(p("/home/ana/sub"), true), (p("/home/ana/b"), false), (p("/home/ana/a"), false)];
    let d = accept(Kind::Open, &files, &now(&here, &mixed, ""), &never, &never, Lang::Es);
    assert_eq!(d, Decision::Give(vec![p("/home/ana/b")]), "files only, the first without `multiple`");
    let many = Options {
        multiple: true,
        ..Default::default()
    };
    let d = accept(Kind::Open, &many, &now(&here, &mixed, ""), &never, &never, Lang::Es);
    assert_eq!(d, Decision::Give(vec![p("/home/ana/b"), p("/home/ana/a")]));
    let dirs = Options {
        directory: true,
        ..Default::default()
    };
    let d = accept(Kind::Open, &dirs, &now(&here, &one, ""), &never, &never, Lang::Es);
    assert_eq!(d, Decision::Give(vec![p("/home/ana/sub")]));
    let d = accept(Kind::Open, &dirs, &now(&here, &[], ""), &never, &never, Lang::Es);
    assert_eq!(d, Decision::Give(vec![here.clone()]), "no folder picked: this one");
    let d = accept(Kind::Open, &files, &now(&here, &[], ""), &never, &never, Lang::Es);
    assert_eq!(d, Decision::Stay);
}

#[test]
fn cho_14_accepting_to_save() {
    let here = p("/home/ana");
    let o = Options::default();
    let exists = |x: &Path| x == Path::new("/home/ana/a.txt") || x == Path::new("/home/ana/sub");
    let is_dir = |x: &Path| x == Path::new("/home/ana/sub");
    let d = accept(Kind::Save, &o, &now(&here, &[], " nuevo.txt "), &exists, &is_dir, Lang::Es);
    assert_eq!(d, Decision::Give(vec![p("/home/ana/nuevo.txt")]));
    let d = accept(Kind::Save, &o, &now(&here, &[], "sub"), &exists, &is_dir, Lang::Es);
    assert_eq!(d, Decision::Enter(p("/home/ana/sub"), true), "a folder's name: in, and the field empty");
    let d = accept(Kind::Save, &o, &now(&here, &[], "a.txt"), &exists, &is_dir, Lang::Es);
    assert_eq!(d, Decision::Ask("Ya existe «a.txt». ¿Reemplazarlo?".into(), vec![p("/home/ana/a.txt")]));
    let d = accept(Kind::Save, &o, &now(&here, &[], "a.txt"), &exists, &is_dir, Lang::En);
    assert!(matches!(d, Decision::Ask(q, _) if q == "“a.txt” already exists. Replace it?"));
    let d = accept(Kind::Save, &o, &now(&here, &[], "/tmp/fuera.txt"), &exists, &is_dir, Lang::Es);
    assert_eq!(d, Decision::Give(vec![p("/tmp/fuera.txt")]), "an absolute path typed");
    assert_eq!(accept(Kind::Save, &o, &now(&here, &[], ""), &exists, &is_dir, Lang::Es), Decision::Stay);
}

#[test]
fn cho_15_accepting_several_names() {
    let here = p("/home/ana");
    let o = Options {
        files: vec!["a.txt".into(), "b.txt".into(), "c.txt".into()],
        ..Default::default()
    };
    let exists = |x: &Path| x == Path::new("/home/ana/a.txt") || x == Path::new("/home/ana/c.txt");
    let is_dir = |x: &Path| x == Path::new("/home/ana") || x == Path::new("/home/ana/sub");
    let all = vec![p("/home/ana/a.txt"), p("/home/ana/b.txt"), p("/home/ana/c.txt")];
    let d = accept(Kind::SaveFiles, &o, &now(&here, &[], ""), &exists, &is_dir, Lang::Es);
    assert_eq!(d, Decision::Ask("Ya existen en esa carpeta: a.txt, c.txt. ¿Reemplazarlos?".into(), all));
    let sub = vec![(p("/home/ana/sub"), true)];
    let d = accept(Kind::SaveFiles, &o, &now(&here, &sub, ""), &exists, &is_dir, Lang::Es);
    assert_eq!(
        d,
        Decision::Give(vec![p("/home/ana/sub/a.txt"), p("/home/ana/sub/b.txt"), p("/home/ana/sub/c.txt")])
    );
    let gone = p("/no/hay");
    assert_eq!(accept(Kind::SaveFiles, &o, &now(&gone, &[], ""), &exists, &is_dir, Lang::Es), Decision::Stay);
}

#[test]
fn cho_04_uris_are_escaped() {
    assert_eq!(uris(&[p("/home/ana/mis fotos/año#1.png")]), ["file:///home/ana/mis%20fotos/a%C3%B1o%231.png"]);
}

#[test]
fn cho_17_which_preferences_file() {
    assert_eq!(desktop(Some("Hyprland")), "hyprland");
    assert_eq!(desktop(Some("ubuntu:GNOME")), "ubuntu");
    assert_eq!(desktop(Some("")), "hyprland");
    assert_eq!(desktop(None), "hyprland");
    let dir = p("/home/ana/.config/xdg-desktop-portal");
    let nothing = |_: &Path| false;
    assert_eq!(preferences(&dir, "kde", &nothing), dir.join("kde-portals.conf"));
    let shared = |x: &Path| x.ends_with("portals.conf") && x.file_name().unwrap() == "portals.conf";
    assert_eq!(preferences(&dir, "kde", &shared), dir.join("portals.conf"));
    let both = |_: &Path| true;
    assert_eq!(preferences(&dir, "kde", &both), dir.join("kde-portals.conf"));
}

#[test]
fn cho_19_20_the_files_luna_writes() {
    assert_eq!(
        portal_file(),
        "[portal]\nDBusName=org.freedesktop.impl.portal.desktop.luna_rs\nInterfaces=org.freedesktop.impl.portal.FileChooser;\n"
    );
    assert_eq!(
        service_file(Path::new("/nix/store/x/bin/luna-rs")),
        "[D-BUS Service]\nName=org.freedesktop.impl.portal.desktop.luna_rs\nExec=/nix/store/x/bin/luna-rs --chooser\n"
    );
    assert_eq!(service_name(), "org.freedesktop.impl.portal.desktop.luna_rs.service");
    assert_eq!(portal_name(), "luna-rs.portal");
    // The file the package installs is the same one.
    assert_eq!(include_str!("../../../data/luna-rs.portal"), portal_file());
}

#[test]
fn the_chooser_line_of_luna_1_5_1_is_not_ours() {
    let julio = "[preferred]\norg.freedesktop.impl.portal.FileChooser=luna;gtk\n";
    assert!(!enabled(julio));
    // Turning ours on puts it first and leaves his where it was.
    assert_eq!(
        set_enabled(julio, true),
        "[preferred]\norg.freedesktop.impl.portal.FileChooser=luna-rs;luna;gtk\n"
    );
    assert_eq!(set_enabled(&set_enabled(julio, true), false), julio);
}

#[test]
fn cho_18_20_21_the_chooser_line() {
    let before = "[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=folio;gtk\n";
    let after = "[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=luna-rs;folio;gtk\n";
    assert!(!enabled(before) && enabled(after));
    assert_eq!(set_enabled(before, true), after);
    assert_eq!(set_enabled(after, false), before, "the example of CHO-21");
    assert_eq!(set_enabled(after, true), after, "once is enough");
    // Second in the list is not «enabled»; turning it on puts it first.
    let second = "[preferred]\norg.freedesktop.impl.portal.FileChooser=gtk;luna-rs\n";
    assert!(!enabled(second));
    assert_eq!(set_enabled(second, true), "[preferred]\norg.freedesktop.impl.portal.FileChooser=luna-rs;gtk\n");
    // Only Luna: the line goes away.
    let alone = "[preferred]\norg.freedesktop.impl.portal.FileChooser=luna-rs\n";
    assert_eq!(set_enabled(alone, false), "[preferred]\n");
    // No key: at the end of [preferred], before its blank lines; other
    // sections and lines as they were.
    let other = "# mío\n[preferred]\ndefault=gtk\n\n[otra]\norg.freedesktop.impl.portal.FileChooser=gtk\n";
    assert_eq!(
        set_enabled(other, true),
        "# mío\n[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser=luna-rs\n\n[otra]\norg.freedesktop.impl.portal.FileChooser=gtk\n"
    );
    assert!(!enabled(other), "a key outside [preferred] is not the one");
    // No section, or no file: it is made at the end.
    assert_eq!(set_enabled("", true), "[preferred]\norg.freedesktop.impl.portal.FileChooser=luna-rs\n");
    assert_eq!(set_enabled("", false), "\n");
}

#[test]
fn a_request_goes_to_the_dialog_and_comes_back_the_same() {
    let request = Request {
        kind: Kind::Save,
        title: "Guardar\ncomo \\ algo".into(),
        options: Options {
            multiple: false,
            directory: false,
            filters: vec![images(), texts()],
            current_filter: Some("Textos".into()),
            current_name: "nota.txt".into(),
            current_folder: Some(p("/tmp/una carpeta")),
            current_file: Some(p("/tmp/una carpeta/ñandú.txt")),
            accept_label: "Guardar".into(),
            files: vec!["a b".into(), "c".into()],
        },
    };
    assert_eq!(Request::decode(&request.encode()), Some(request.clone()));
    let open = Request {
        kind: Kind::Open,
        title: String::new(),
        options: Options {
            multiple: true,
            directory: true,
            ..Default::default()
        },
    };
    assert_eq!(Request::decode(&open.encode()), Some(open));
    assert_eq!(Request::decode("title x\n"), None, "no kind");
    assert_eq!(Request::decode("kind open\nwhat 1\n"), None, "a line not understood");
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_text_gets_through() {
    use std::os::unix::ffi::OsStrExt as _;
    let odd = PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff\xfe"));
    let request = Request {
        kind: Kind::Open,
        title: String::new(),
        options: Options {
            current_folder: Some(odd.clone()),
            ..Default::default()
        },
    };
    assert_eq!(Request::decode(&request.encode()).unwrap().options.current_folder, Some(odd));
}

#[test]
fn cho_04_the_answer_of_the_dialog() {
    let answer = Answer {
        uris: vec!["file:///tmp/a%20b".into(), "file:///tmp/c".into()],
        filter: Some(1),
    };
    let text = format!("algo que imprimió otra biblioteca\n{}", answer.encode());
    assert_eq!(Answer::decode(&text), Some(answer));
    // Cut short (the window was closed or killed): cancelled.
    assert_eq!(Answer::decode("luna-chooser uri file:///tmp/a\n"), None);
    assert_eq!(Answer::decode(""), None);
}
