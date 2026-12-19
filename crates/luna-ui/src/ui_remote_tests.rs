//! Window tests of `ui_remote.rs`. Nothing is started and nothing goes to
//! the network: the commands are written down, and the tests play the part
//! of the threads (what `gio mount` says, how it ends, what `avahi-browse`
//! found) by sending what those would. The passwords are made up.

use super::super::window_tests::{window, Window};
use super::*;
use egui::Modifiers;
use egui_kittest::kittest::Queryable as _;
use luna_core::discovery::Services;

const NONE: Modifiers = Modifiers::NONE;

fn act(w: &mut Window, act: Act) {
    w.app_mut().acts.push(super::super::Act::UiRemote(act));
    w.h.step();
    w.h.step();
    w.h.step();
}

/// What `gio mount` writes, as the connection's thread would take it.
fn said(w: &mut Window, chunk: &str) {
    let app = w.app_mut();
    let c = app.ui_remote.connecting.as_mut().expect("a connection under way");
    let id = c.id;
    match c.talk.as_mut().unwrap().feed(chunk) {
        Some(rem::Step::Reply(_)) => {
            c.talk.as_mut().unwrap().answered();
            app.ui_remote.answers.push(SECRET.to_string());
        }
        Some(rem::Step::Ask(prompt)) => app.ui_remote.tx.send(Done::Ask { id, prompt }).unwrap(),
        None => {}
    }
    w.h.step();
    w.h.step();
    w.h.step();
}

/// How the connection under way ended.
fn ended(w: &mut Window, result: Connected) {
    let id = w.app().ui_remote.connecting.as_ref().expect("a connection under way").id;
    w.app_mut().ui_remote.tx.send(Done::Connected { id, result }).unwrap();
    w.h.step();
    w.settle();
}

fn connect(w: &mut Window, typed: &str) {
    let ctx = w.h.ctx.clone();
    w.app_mut().ui_remote_connect(&ctx, typed);
    w.h.step();
}

fn settings_text(w: &Window) -> String {
    std::fs::read_to_string(w.dir.parent().unwrap().join("luna.conf")).unwrap()
}

/// A folder of the test as GVFS's root, with these mounts in it.
fn gvfs(w: &mut Window, mounts: &[&str]) -> PathBuf {
    let root = w.dir.parent().unwrap().join("gvfs");
    for m in mounts {
        std::fs::create_dir_all(root.join(m)).unwrap();
    }
    let ctx = w.h.ctx.clone();
    w.app_mut().ui_remote.root = Some(root.clone());
    w.app_mut().ui_remote_list(&ctx);
    w.until("the mounts", |app| app.ui_remote.mounts.len() == mounts.len());
    root
}

#[test]
fn rem_20_21_22_the_dialog_connects_to_what_it_says() {
    let mut w = window("remote-dialog", 2, &["a.txt"]);
    // SID-21: the sidebar's last row of «Red» opens it.
    w.click("Conectar a un servidor", NONE);
    w.h.step();
    assert!(w.app().ui_remote.dialog.is_some());
    for label in [
        "Conectar con un servidor",
        "Tipo:",
        "Servidor:",
        "Puerto:",
        "Recurso:",
        "Usuario:",
        "Carpeta:",
        "Cancelar",
    ] {
        w.h.get_by_label(label);
    }
    // The server field has the focus.
    w.type_text("NAS.local");
    assert_eq!(w.app().ui_remote.dialog.as_ref().unwrap().form.host, "NAS.local");
    // REM-21: with no server «Conectar» does nothing.
    w.app_mut().ui_remote.dialog.as_mut().unwrap().form.host = "  ".into();
    w.button("Conectar");
    assert!(w.app().ui_remote.dialog.is_some());
    assert!(w.app().ui_remote.commands.is_empty());
    let d = w.app_mut().ui_remote.dialog.as_mut().unwrap();
    d.form.host = "NAS.local".into();
    d.form.user = "ana".into();
    d.form.port = 2222;
    d.form.folder = "fotos".into();
    w.h.step();
    w.button("Conectar");
    w.h.step();
    // REM-22, REM-12: the address, as `gio mount` gets it; WIN-97: the status.
    assert!(w.app().ui_remote.dialog.is_none());
    assert_eq!(w.app().ui_remote.commands, [vec!["gio", "mount", "sftp://ana@nas.local:2222/fotos"]]);
    assert_eq!(w.app().note.as_deref(), Some("Conectando con nas.local…"));
}

#[test]
fn rem_20_cancel_and_escape_close_it() {
    let mut w = window("remote-cancel", 2, &[]);
    act(&mut w, Act::Dialog);
    w.button("Cancelar");
    assert!(w.app().ui_remote.dialog.is_none());
    act(&mut w, Act::Dialog);
    w.key(NONE, Key::Escape);
    assert!(w.app().ui_remote.dialog.is_none());
    assert!(w.app().ui_remote.commands.is_empty());
}

#[test]
fn rem_09_12_15_17_questions_a_password_and_a_folder() {
    let mut w = window("remote-ask", 2, &["sub/"]);
    // REM-09: the password of the address answers the first question.
    connect(&mut w, " sftp://ana:secreto@casa/ ");
    assert_eq!(w.app().ui_remote.commands, [vec!["gio", "mount", "sftp://ana@casa/"]]);
    said(&mut w, "Password: ");
    assert_eq!(w.app().ui_remote.answers, [SECRET]);
    assert!(w.app().ui_remote.question.is_none());
    // A second time it is asked, hidden.
    said(&mut w, "Password: ");
    w.h.get_by_label("Contraseña de ana@casa:");
    w.type_text("otra");
    w.key(NONE, Key::Enter);
    assert!(w.app().ui_remote.question.is_none());
    assert_eq!(w.app().ui_remote.answers, [SECRET, SECRET]);
    // The user, offered as `$USER`; the domain as WORKGROUP.
    said(&mut w, "User: ");
    w.h.get_by_label("Usuario para casa:");
    let q = w.app_mut().ui_remote.question.as_mut().unwrap();
    assert_eq!(q.text, std::env::var("USER").unwrap_or_default());
    q.text = "ana".into();
    w.button("Aceptar");
    said(&mut w, "Domain: ");
    w.h.get_by_label("Dominio (grupo de trabajo):");
    w.button("Aceptar");
    assert_eq!(w.app().ui_remote.answers[2..], ["ana", "WORKGROUP"]);
    // REM-15: mounted; the panel goes in and the server is a recent one.
    let folder = w.dir.join("sub");
    ended(&mut w, Connected::Opened(folder.clone()));
    assert_eq!(w.app().path, folder);
    assert!(w.app().ui_remote.connecting.is_none());
    assert_eq!(w.app().note, None);
    assert_eq!(rem::recent(&Ini::load(&w.dir.parent().unwrap().join("luna.conf"))).0, ["sftp://ana@casa/"]);
    // REM-09: the password is nowhere.
    assert!(!settings_text(&w).contains("secreto"));
    assert!(!settings_text(&w).contains("otra"));
}

#[test]
fn rem_12_a_question_with_buttons() {
    let mut w = window("remote-choice", 2, &[]);
    connect(&mut w, "nuevo.local");
    let key = "The identity of the remote computer (nuevo.local) is unknown.\n[1] Log In Anyway\n[2] Cancel Login\nChoice: ";
    said(&mut w, key);
    w.h.get_by_label("The identity of the remote computer (nuevo.local) is unknown.");
    w.button("Conectar de todos modos");
    assert_eq!(w.app().ui_remote.answers, ["1"]);
    // Closed without a button: the last one, cancel.
    said(&mut w, key);
    w.key(NONE, Key::Escape);
    assert_eq!(w.app().ui_remote.answers, ["1", "2"]);
    // A question with no text has one of Luna's.
    said(&mut w, "[1] Sí\n[2] No\nChoice: ");
    w.h.get_by_label("El servidor hace una pregunta:");
    w.button("No");
    assert_eq!(w.app().ui_remote.answers, ["1", "2", "2"]);
}

#[test]
fn rem_12_cancelling_a_question_gives_it_up() {
    let mut w = window("remote-give-up", 2, &[]);
    connect(&mut w, "sftp://casa/");
    said(&mut w, "Password: ");
    w.button("Cancelar");
    w.settle();
    assert!(w.app().ui_remote.connecting.is_none());
    assert!(w.app().ui_remote.answers.is_empty());
    assert_eq!(w.app().note, None); // WIN-97
    assert!(!settings_text(&w).contains("remote"));
}

#[test]
fn rem_08_14_what_went_wrong_is_told() {
    let mut w = window("remote-fail", 2, &[]);
    // REM-08: not valid, said without its password.
    w.app_mut().path_text = "sftp://ana:secreto@/x".into();
    let ctx = w.h.ctx.clone();
    w.app_mut().submit_path(&ctx);
    w.h.step();
    w.h.step();
    w.h.get_by_label("La dirección «sftp://ana@/x» no es válida.");
    assert!(w.app().ui_remote.commands.is_empty());
    w.button("Aceptar");
    assert!(w.app().ui_remote.message.is_none());
    // REM-14: the reason, or a text of Luna's when there is none.
    connect(&mut w, "casa");
    ended(&mut w, Connected::Failed("Permission denied".into()));
    w.h.get_by_label("No se pudo conectar con casa:\nPermission denied");
    w.key(NONE, Key::Enter);
    connect(&mut w, "casa");
    ended(&mut w, Connected::Failed(String::new()));
    w.h.get_by_label("No se pudo conectar con casa:\nNo se pudo conectar.");
    w.key(NONE, Key::Escape);
    connect(&mut w, "casa");
    ended(&mut w, Connected::NoFolder);
    w.h.get_by_label_contains("Se ha conectado con casa, pero su carpeta no aparece en");
    w.button("Aceptar");
    // Connected all the same: it is a recent one.
    assert!(settings_text(&w).contains("recent=sftp://casa\n"));
    connect(&mut w, "casa");
    ended(&mut w, Connected::NoBridge);
    w.h.get_by_label_contains("No se pudo poner en marcha gvfsd-fuse");
}

#[test]
fn rem_12_a_late_answer_is_dropped() {
    let mut w = window("remote-late", 2, &["sub/"]);
    connect(&mut w, "casa");
    let id = w.app().ui_remote.connecting.as_ref().unwrap().id;
    // For a connection that is not this one: nothing.
    let tx = w.app().ui_remote.tx.clone();
    tx.send(Done::Ask {
        id: id + 7,
        prompt: Prompt::Password,
    })
    .unwrap();
    tx.send(Done::Connected {
        id: id + 7,
        result: Connected::Opened(w.dir.join("sub")),
    })
    .unwrap();
    w.h.step();
    w.h.step();
    assert!(w.app().ui_remote.question.is_none());
    assert!(w.app().ui_remote.connecting.is_some());
    assert_eq!(w.app().path, w.dir);
    // One at a time: another address meanwhile starts nothing.
    connect(&mut w, "otra");
    assert_eq!(w.app().ui_remote.commands.len(), 1);
}

#[test]
fn rem_06_sid_24_28_the_mounts_in_the_sidebar() {
    let mut w = window("remote-side", 2, &[]);
    let home = w.dir.clone();
    w.app_mut().home = Some(home.clone());
    let root = gvfs(&mut w, &["sftp:host=example.org,user=julio,port=2222", "smb-share:server=nas,share=fotos"]);
    let mount = root.join("sftp:host=example.org,user=julio,port=2222");
    w.h.step();
    // A click opens its folder.
    w.click("julio@example.org (SSH)", NONE);
    w.settle();
    assert_eq!(w.app().path, mount);
    // PATH-08: the path bar's first step is the server.
    assert_eq!(w.app().crumbs()[0].label, "julio@example.org (SSH)");
    assert_eq!(w.app().crumbs()[0].path, mount);
    assert!(w.app().ui_remote_is_remote(&mount));
    // Its menu: «Añadir a marcadores» keeps the address.
    w.h.get_by_label("julio@example.org (SSH)").click_secondary();
    w.h.step();
    w.h.step();
    w.button("Añadir a marcadores");
    w.settle();
    let bookmarks = std::fs::read_to_string(w.dir.parent().unwrap().join("bookmarks")).unwrap();
    assert_eq!(bookmarks, "sftp://julio@example.org:2222/\n");
    // SID-03, SID-04: it is a row under «Marcadores», server + path, and
    // a click connects to it (in a test, the command is only recorded).
    w.click("example.org:2222", NONE);
    w.settle();
    assert_eq!(w.app().ui_remote.commands, [vec!["gio", "mount", "sftp://julio@example.org:2222/"]]);
    w.app_mut().ui_remote.commands.clear();
    w.app_mut().ui_remote.connecting = None;
    // SID-26: its menu renames it (the label goes in the file) and takes it out.
    let file = w.dir.parent().unwrap().join("bookmarks");
    w.h.get_by_label("example.org:2222").click_secondary();
    w.h.step();
    w.h.step();
    w.button("Renombrar marcador…");
    w.h.step();
    let (path, _, _) = w.app_mut().ui_places.renaming.take().expect("the dialog");
    w.app_mut().ui_places.renaming = Some((path, "  El servidor ".to_string(), false));
    w.h.step();
    w.key(NONE, egui::Key::Enter);
    w.h.step();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "sftp://julio@example.org:2222/ El servidor\n");
    w.h.get_by_label("El servidor").click_secondary();
    w.h.step();
    w.h.step();
    w.button("Quitar marcador");
    w.h.step();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
    assert!(w.h.query_by_label("El servidor").is_none());
    // «Desconectar» of the menu: unmounted, the folder stays.
    w.h.get_by_label("julio@example.org (SSH)").click_secondary();
    w.h.step();
    w.h.step();
    // The menu's row is the widest of those so called.
    let row = w.h.get_all_by_label("Desconectar").max_by_key(|n| n.rect().width() as i32).unwrap();
    row.click();
    w.h.step();
    w.settle();
    assert_eq!(w.app().ui_remote.commands, [vec!["gio", "mount", "-u", "sftp://julio@example.org:2222/"]]);
    assert_eq!(w.app().path, mount);
    // SID-24: its eject button disconnects and goes to the personal folder.
    let smb = w.h.get_by_label("nas/fotos (SMB)").rect().center().y;
    let button = w.h.get_all_by_label("Desconectar").find(|n| n.rect().y_range().contains(smb)).unwrap();
    button.click();
    w.h.step();
    w.settle();
    assert_eq!(w.app().ui_remote.commands[1], ["gio", "mount", "-u", "smb://nas/fotos/"]);
    assert_eq!(w.app().path, home);
}

#[test]
fn rem_16_a_failed_unmount_is_told() {
    let mut w = window("remote-unmount", 2, &[]);
    w.app().ui_remote.tx.send(Done::Unmounted(Err("gio: sftp://h/: not mounted".into()))).unwrap();
    w.h.step();
    w.h.step();
    w.h.get_by_label("No se pudo desconectar:\ngio: sftp://h/: not mounted");
}

#[test]
fn dsc_08_the_servers_found_on_the_network() {
    let mut w = window("remote-found", 2, &[]);
    gvfs(&mut w, &["sftp:host=10.0.0.2"]);
    let mut found = Services::default();
    let own = "esta-maquina";
    found.feed(
        b"=;wlan0;IPv4;Luna\\032en\\032Pixel;_sftp-ssh._tcp;local;pixel.local;192.168.1.5;2222;\"luna=1\" \"user=julss\"",
        own,
    );
    found.feed(b"=;eth0;IPv4;nas;_sftp-ssh._tcp;local;nas.local;10.0.0.2;22;", own);
    found.feed(b"=;eth0;IPv4;servidor;_sftp-ssh._tcp;local;srv.local;10.0.0.3;22;", own);
    w.app().ui_remote.tx.send(Done::Found(found)).unwrap();
    w.h.step();
    w.h.step();
    // The one already mounted is not there twice.
    w.h.get_by_label("Luna en Pixel");
    w.h.get_by_label("servidor");
    assert!(w.h.query_by_label("nas").is_none());
    // A click connects to it.
    w.click("Luna en Pixel", NONE);
    w.h.step();
    assert_eq!(w.app().ui_remote.commands, [vec!["gio", "mount", "sftp://julss@192.168.1.5:2222/"]]);
}

#[test]
fn rem_17_21_the_recent_servers_in_the_dialog() {
    let mut w = window("remote-recent", 2, &[]);
    let file = w.dir.parent().unwrap().join("luna.conf");
    luna_core::settings::update(&file, |ini| {
        let old = [
            "sftp://ana:secreto@casa/".to_string(),
            "sftp://ana@casa/".to_string(),
            "smb://nas/fotos/2024".to_string(),
        ];
        ini.set_list(rem::RECENT_KEY, &old);
        true
    })
    .unwrap();
    act(&mut w, Act::Dialog);
    // REM-17: cleaned in the file as it is read.
    assert!(!settings_text(&w).contains("secreto"));
    assert_eq!(w.app().ui_remote.dialog.as_ref().unwrap().recent, ["sftp://ana@casa/", "smb://nas/fotos/2024"]);
    // REM-21, REM-22: a click fills the fields.
    w.click("smb://nas/fotos/2024", NONE);
    let form = w.app().ui_remote.dialog.as_ref().unwrap().form.clone();
    assert_eq!(form.kind, Kind::Smb);
    assert_eq!((form.host.as_str(), form.share.as_str(), form.folder.as_str()), ("nas", "fotos", "/2024"));
    w.button("Conectar");
    assert_eq!(w.app().ui_remote.commands, [vec!["gio", "mount", "smb://nas/fotos/2024"]]);
}

#[test]
fn cli_02_addresses_given_to_the_program() {
    assert!(is_address(Path::new("sftp://casa/")));
    assert!(!is_address(Path::new("file:///tmp")));
    assert!(!is_address(Path::new("admin:///etc")));
    assert!(!is_address(Path::new("/tmp")));
    let mut w = window("remote-cli", 2, &[]);
    w.app_mut().ui_remote_later(vec![PathBuf::from("sftp://uno/"), PathBuf::from("ftp://dos/")]);
    w.h.step();
    assert_eq!(w.app().ui_remote.commands, [vec!["gio", "mount", "sftp://uno/"]]);
    ended(&mut w, Connected::Cancelled);
    w.h.step();
    assert_eq!(w.app().ui_remote.commands[1], ["gio", "mount", "ftp://dos/"]);
}

/// REM-19: the folders of a server are not counted (a local one's are).
#[test]
fn rem_19_folders_of_a_server_are_not_counted() {
    let mut w = window("remote-counts", 2, &["local/a.txt"]);
    w.settle();
    let items = |w: &Window, name: &str| w.app().shown.iter().find(|e| e.display_name() == name).and_then(|e| e.items);
    w.until("the local folder is counted", |app| app.shown.iter().any(|e| e.items == Some(1)));
    assert_eq!(items(&w, "local"), Some(1));
    let root = gvfs(&mut w, &["sftp:host=example.org,user=julio"]);
    let mount = root.join("sftp:host=example.org,user=julio");
    std::fs::create_dir_all(mount.join("lejos")).unwrap();
    std::fs::write(mount.join("lejos/a.txt"), b"a").unwrap();
    let ctx = w.h.ctx.clone();
    w.app_mut().go(&ctx, mount);
    w.settle();
    for _ in 0..20 {
        w.h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(w.shown(), "lejos");
    assert_eq!(items(&w, "lejos"), None);
}
