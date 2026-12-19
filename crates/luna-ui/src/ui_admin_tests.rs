//! Window tests of `ui_admin.rs`. Nothing runs with more rights: the
//! «helper» of the tests ([`Fake`]) works on the test's own folder as the
//! plain user, and the pkexec command is only written down. «Root's
//! folder» here is the test's folder written as `admin:///…`.

use super::super::window_tests::{window, Window};
use super::*;
use egui::Modifiers;
use egui_kittest::kittest::Queryable as _;

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL: Modifiers = Modifiers::COMMAND;

fn go(w: &mut Window, place: &Path) {
    let ctx = w.h.ctx.clone();
    w.app_mut().go(&ctx, place.to_owned());
    w.settle();
}

/// The test's folder as root's, listed.
fn as_admin(w: &mut Window) -> PathBuf {
    let place = adm::to_admin(&w.dir);
    go(w, &place);
    assert_eq!(w.app().path, place);
    place
}

fn menu(w: &mut Window, item: &str) {
    w.h.get_by_label(item).click_secondary();
    w.h.step();
    w.h.step();
}

/// Closes the menu that is open (Esc is the window's own).
fn close_menu(w: &mut Window) {
    egui::Popup::close_all(&w.h.ctx);
    w.h.step();
    w.h.step();
}

fn has(w: &Window, label: &str) -> bool {
    w.h.query_by_label(label).is_some()
}

fn commands(w: &Window) -> Vec<Vec<String>> {
    w.app().ui_admin.fake.as_ref().map(|f| f.commands.lock().unwrap().clone()).unwrap_or_default()
}

fn refuse(w: &mut Window, why: Option<Why>) {
    w.app_mut().ui_admin_ops(); // the tests' helper, made now to be told
    *w.app_mut().ui_admin.fake.as_ref().unwrap().refuse.lock().unwrap() = why;
}

#[cfg(unix)]
fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::MetadataExt as _;
    std::fs::metadata(p).unwrap().mode() & 0o7777
}

#[test]
fn adm_20_typed_in_the_path_bar_it_is_listed_through_the_helper() {
    let mut w = window("admin-typed", 2, &["a.txt", "sub/", ".oculto"]);
    let place = adm::to_admin(&w.dir);
    let ctx = w.h.ctx.clone();
    w.app_mut().path_text = place.to_string_lossy().into_owned();
    w.app_mut().submit_path(&ctx);
    w.settle();
    assert_eq!(w.app().path, place);
    assert_eq!(w.shown(), "sub a.txt");
    assert!(w.app().shown.iter().all(|e| adm::is(&e.path)));
    // ADM-05: the helper would have been started with pkexec, once.
    let exe = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    assert_eq!(commands(&w), [vec!["pkexec".to_string(), exe, "--admin-helper".to_string()]]);
    // PATH-08: «Administrador» with the padlock, leading to `admin:///`.
    let crumbs = w.app().crumbs();
    assert_eq!((crumbs[0].label.as_str(), crumbs[0].icon), ("Administrador", Some("lock")));
    assert_eq!(crumbs[0].path.to_string_lossy(), "admin:///");
    assert_eq!(crumbs.last().unwrap().path, place);
    // VIRT-02, WIN-06: the name of the place.
    assert_eq!(w.app().place_name(&place), "carpeta");
    assert_eq!(w.app().place_name(Path::new("admin:///")), "/ (administrador)");
    // PAN-04: up stays in root's folders; at its root there is no up.
    w.key(Modifiers::ALT, Key::ArrowUp);
    w.settle();
    assert_eq!(w.app().path, adm::parent(&place).unwrap());
    assert!(w.app().shown.iter().any(|e| e.path == place), "the folder left is there");
    // A folder of the tree is listed the same way (MOD-21).
    let sub = adm::join(&place, std::ffi::OsStr::new("sub"));
    std::fs::write(w.dir.join("sub/dentro.txt"), b"x").unwrap();
    go(&mut w, &place);
    let ctx = w.h.ctx.clone();
    w.app_mut().toggle_expanded(&ctx, &sub);
    w.until("the sub-folder", |a| a.subs.get(&sub).is_some_and(|v| v.len() == 1));
    w.app_mut().path = PathBuf::from("admin:///");
    assert_eq!(w.app().ui_admin_up(), Some(None));
}

#[test]
fn adm_20_cli_02_given_to_the_program() {
    let mut w = window("admin-cli", 2, &["a.txt", "a b/"]);
    let address = format!("admin://{}", w.dir.join("a b").display());
    assert!(is_admin_arg(Path::new(&address)));
    assert!(!is_admin_arg(&w.dir) && !is_admin_arg(Path::new("sftp://x/y")));
    w.app_mut().ui_admin_later(vec![PathBuf::from(&address)]);
    w.h.step();
    w.settle();
    assert_eq!(w.app().path, adm::to_admin(&w.dir.join("a b")));
}

#[test]
fn adm_21_ops_82_the_menu_of_root_s_items() {
    let mut w = window("admin-menu", 2, &["a.txt", "b.txt", "sub/"]);
    as_admin(&mut w);
    w.click("a.txt", NONE);
    menu(&mut w, "a.txt");
    for row in [
        "Abrir una copia de solo lectura",
        "Vista previa",
        "Cortar",
        "Copiar",
        "Copiar ruta",
        "Copiar a",
        "Renombrar…",
        "Eliminar definitivamente",
    ] {
        assert!(has(&w, row), "{row}");
    }
    for row in [
        "Mover a la papelera",
        "Crear enlace",
        "Propiedades",
        "Abrir en pestaña nueva",
        "Mover a",
        "Pegar dentro",
    ] {
        assert!(!has(&w, row), "{row}");
    }
    close_menu(&mut w);
    // A folder: open, in a tab, in the other panel, and paste into it.
    w.click("sub", NONE);
    menu(&mut w, "sub");
    for row in ["Abrir", "Abrir en pestaña nueva", "Abrir en el otro panel", "Pegar dentro"] {
        assert!(has(&w, row), "{row}");
    }
    assert!(!has(&w, "Abrir una copia de solo lectura") && !has(&w, "Abrir como administrador"));
    close_menu(&mut w);
    // A mixture: none of those; several: no rename.
    w.click("a.txt", CTRL);
    menu(&mut w, "a.txt");
    assert!(!has(&w, "Abrir") && !has(&w, "Abrir una copia de solo lectura") && !has(&w, "Renombrar…"));
    assert!(has(&w, "Eliminar definitivamente"));
}

#[test]
fn adm_22_the_menu_of_root_s_folder_and_leaving() {
    let mut w = window("admin-folder-menu", 2, &["a.txt"]);
    let place = as_admin(&mut w);
    let area = w.h.get_by_label("a.txt").rect().center() + vec2(0.0, 200.0);
    w.h.hover_at(area);
    for pressed in [true, false] {
        w.h.event(egui::Event::PointerButton {
            pos: area,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: NONE,
        });
    }
    w.h.step();
    w.h.step();
    for row in [
        "Nueva carpeta",
        "Nuevo archivo vacío",
        "Pegar",
        "Copiar ruta de la carpeta",
        "Actualizar",
        "Salir del modo administrador",
        "Seleccionar todo",
    ] {
        assert!(has(&w, row), "{row}");
    }
    assert!(!has(&w, "Abrir terminal aquí") && !has(&w, "Buscar duplicados…") && !has(&w, "Abrir como administrador"));
    w.button("Salir del modo administrador");
    w.settle();
    assert_eq!(w.app().path, w.dir);
    assert_ne!(w.app().path, place);
}

#[test]
fn mnu_38_open_as_administrator_from_the_menus() {
    let mut w = window("admin-enter", 2, &["a.txt", "sub/"]);
    w.click("a.txt", NONE);
    menu(&mut w, "a.txt");
    assert!(!has(&w, "Abrir como administrador"), "not for a file");
    close_menu(&mut w);
    w.click("sub", NONE);
    menu(&mut w, "sub");
    w.button("Abrir como administrador");
    w.settle();
    assert_eq!(w.app().path, adm::to_admin(&w.dir.join("sub")));
}

#[test]
fn adm_30_pan_25_files_open_as_read_only_copies() {
    let mut w = window("admin-open", 2, &["a.txt", "b.txt"]);
    as_admin(&mut w);
    w.click("a.txt", NONE);
    w.key(NONE, Key::Enter);
    w.until("the copy", |a| !a.opened.is_empty());
    let copy = w.app().opened[0].clone();
    assert!(copy.starts_with(w.dir.parent().unwrap().join("copias")), "in the test's own folder");
    assert_eq!(copy.file_name().unwrap(), "a.txt");
    assert_eq!(std::fs::read(&copy).unwrap(), b"hola");
    #[cfg(unix)]
    assert_eq!(mode(&copy), 0o400);
    assert_eq!(
        w.app().note.as_deref(),
        Some("Abierto como copia de solo lectura: lo que cambies no llega a la carpeta de administrador.")
    );
    // VIRT-08: copies are not noted in Recientes.
    assert!(w.app().settings.list("recent/files").is_empty());
    // Several: one copy each, and what is said meanwhile.
    w.click("b.txt", CTRL);
    w.app_mut().acts.push(super::super::Act::OpenSelected);
    w.h.step();
    assert_eq!(w.app().note.as_deref(), Some("Copiando 2 archivos para abrirlos…"));
    w.until("the copies", |a| a.opened.len() == 3);
    // A file that went away meanwhile: «Abrir» says what happened.
    w.click("a.txt", NONE);
    std::fs::remove_file(w.dir.join("a.txt")).unwrap();
    w.app_mut().acts.push(super::super::Act::OpenSelected);
    w.h.step();
    assert_eq!(w.app().note.as_deref(), Some("Copiando «a.txt» para abrirlo…"));
    w.until("the message", |a| a.ui_admin.message.is_some());
    assert!(w.app().ui_admin.message.as_deref().unwrap().starts_with("«a.txt»: "));
    w.h.step();
    w.h.step();
    w.button("Aceptar");
    assert!(w.app().ui_admin.message.is_none());
}

#[test]
fn pan_27_space_previews_a_copy() {
    let mut w = window("admin-preview", 2, &["a.txt", "sub/"]);
    as_admin(&mut w);
    w.click("sub", NONE);
    w.key(NONE, Key::Space);
    w.settle();
    assert!(w.app().note.is_none(), "only files");
    w.click("a.txt", NONE);
    w.key(NONE, Key::Space);
    w.until("the copy", |a| a.note.as_deref().is_some_and(|n| n.starts_with("Abierto como copia")));
    // Previewed, not opened: the copy is in the test's folder.
    assert!(w.app().opened.is_empty());
    let copies = w.dir.parent().unwrap().join("copias");
    let made: Vec<_> = std::fs::read_dir(&copies).unwrap().flatten().map(|d| d.path().join("a.txt")).collect();
    assert!(made.len() == 1 && made[0].exists());
}

#[test]
fn adm_24_deleting_always_asks_and_there_is_no_trash() {
    let mut w = window("admin-delete", 2, &["a.txt", "sub/"]);
    std::fs::write(w.dir.join("sub/f"), b"f").unwrap();
    w.app_mut().confirm_delete_setting = false; // asked even so
    as_admin(&mut w);
    w.click("a.txt", NONE);
    w.key(NONE, Key::Delete); // Supr is deleting for good here
    assert_eq!(w.app().confirm_delete.as_ref().map(Vec::len), Some(1));
    w.key(NONE, Key::Enter); // «No» is the default
    assert!(w.dir.join("a.txt").exists());
    w.click("sub", CTRL);
    w.key(SHIFT, Key::Delete);
    w.button("Sí");
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "");
    assert_eq!(w.shown(), "");
    assert!(w.app().problems.is_empty(), "{:?}", w.app().problems);
    // OPS-71, UND-02: nothing to undo.
    assert!(w.app_mut().history.take_undo().is_none());
}

#[test]
fn adm_31_new_folder_and_file_are_made_and_named() {
    let mut w = window("admin-new", 2, &["a.txt"]);
    let place = as_admin(&mut w);
    w.key(CTRL | SHIFT, Key::N);
    w.until("the name being edited", |a| a.renaming.is_some());
    assert!(w.dir.join("Nueva carpeta").is_dir());
    let r = w.app().renaming.as_ref().unwrap();
    assert_eq!(r.path, adm::join(&place, std::ffi::OsStr::new("Nueva carpeta")));
    w.type_text("hecha");
    w.key(NONE, Key::Enter);
    w.until("the rename", |a| a.shown.iter().any(|e| e.name == "hecha"));
    assert!(w.dir.join("hecha").is_dir());
    assert_eq!(w.selected(), "hecha");
    // Empty files; a second one gets a free name.
    for _ in 0..2 {
        w.app_mut().acts.push(super::super::Act::NewFile);
        w.until("the file", |a| a.renaming.is_some());
        w.key(NONE, Key::Escape);
    }
    assert!(w.dir.join("Archivo nuevo.txt").is_file() && w.dir.join("Archivo nuevo (copia).txt").is_file());
    // Not made: the status bar says why.
    refuse(&mut w, Some(Why::Other));
    w.app_mut().acts.push(super::super::Act::NewFolder);
    w.until("the failure", |a| {
        a.note.as_deref().is_some_and(|n| n.starts_with("No se pudo crear la carpeta: "))
    });
    assert!(w.app_mut().history.take_undo().is_none(), "OPS-71");
}

#[test]
fn adm_11_mod_53_renaming() {
    let mut w = window("admin-rename", 2, &["a.txt", "b.txt"]);
    let place = as_admin(&mut w);
    let a = adm::join(&place, std::ffi::OsStr::new("a.txt"));
    for bad in ["..", "x/y"] {
        w.app_mut().acts.push(super::super::Act::RenameTo {
            path: a.clone(),
            name: bad.to_string(),
        });
        w.h.step();
        w.h.step();
        assert_eq!(w.app().note.as_deref(), Some("Ese nombre no vale."));
    }
    // Never over another.
    w.app_mut().acts.push(super::super::Act::RenameTo {
        path: a.clone(),
        name: "b.txt".to_string(),
    });
    w.until("the refusal", |a| a.note.as_deref() == Some("Ya existe «a.txt»."));
    assert_eq!(std::fs::read(w.dir.join("b.txt")).unwrap(), b"hola");
    // F2 in its place, as anywhere.
    w.click("a.txt", NONE);
    w.key(NONE, Key::F2);
    w.type_text("c.txt");
    w.key(NONE, Key::Enter);
    w.until("the rename", |a| a.shown.iter().any(|e| e.name == "c.txt"));
    assert_eq!(w.on_disk(), "b.txt c.txt");
    assert_eq!(w.selected(), "c.txt");
    assert!(w.app_mut().history.take_undo().is_none(), "MOD-53: not undone");
    // PAN-96: no batch rename.
    w.click("b.txt", CTRL);
    w.key(NONE, Key::F2);
    assert_eq!(w.app().note.as_deref(), Some(NOT_HERE));
}

#[test]
fn ops_70_copied_out_of_root_s_folder_and_into_it() {
    let mut w = window("admin-copy", 2, &["raiz/secreto.txt", "mio/", "propio.txt"]);
    let raiz = adm::to_admin(&w.dir.join("raiz"));
    go(&mut w, &raiz);
    w.click("secreto.txt", NONE);
    w.key(CTRL, Key::C);
    assert!(w.app().clip.as_ref().is_some_and(|c| adm::is(&c.paths[0])));
    // Pasted into a plain folder: through the helper, and not undone.
    let mio = w.dir.join("mio");
    go(&mut w, &mio);
    w.key(CTRL, Key::V);
    w.until_jobs_end();
    assert_eq!(std::fs::read(w.dir.join("mio/secreto.txt")).unwrap(), b"hola");
    assert_eq!(w.shown(), "secreto.txt");
    assert_eq!(w.selected(), "secreto.txt");
    assert!(w.app_mut().history.take_undo().is_none());
    // A plain file cut and pasted into root's folder: it moves.
    let dir = w.dir.clone();
    go(&mut w, &dir);
    w.click("propio.txt", NONE);
    w.key(CTRL, Key::X);
    go(&mut w, &raiz);
    w.key(CTRL, Key::V);
    w.until_jobs_end();
    assert!(w.dir.join("raiz/propio.txt").exists() && !w.dir.join("propio.txt").exists());
    assert_eq!(w.shown(), "propio.txt secreto.txt");
    assert!(w.app().clip.is_none(), "a cut is forgotten once it moved");
    // A conflict asks, as in any job.
    go(&mut w, &mio);
    w.click("secreto.txt", NONE);
    w.key(CTRL, Key::C);
    go(&mut w, &raiz);
    w.key(CTRL, Key::V);
    w.until("the question", |a| a.asking.is_some());
    w.button("Omitir");
    w.until_jobs_end();
    assert!(w.app().problems.is_empty(), "{:?}", w.app().problems);
}

#[test]
fn ops_54_dropping_into_root_s_folder_copies() {
    let mut w = window("admin-drop", 2, &["a.txt", "raiz/"]);
    let raiz = adm::to_admin(&w.dir.join("raiz"));
    let ctx = w.h.ctx.clone();
    let a = w.dir.join("a.txt");
    w.app_mut().dropped(&ctx, vec![a.clone()], raiz.clone(), NONE);
    w.until_jobs_end();
    assert!(a.exists() && w.dir.join("raiz/a.txt").exists(), "copied, not moved");
    // With Shift it moves.
    std::fs::remove_file(w.dir.join("raiz/a.txt")).unwrap();
    w.app_mut().dropped(&ctx, vec![a.clone()], raiz.clone(), SHIFT);
    w.until_jobs_end();
    assert!(!a.exists() && w.dir.join("raiz/a.txt").exists());
    // OPS-55: root's files are not starred, tagged or thrown away.
    let theirs = adm::join(&raiz, std::ffi::OsStr::new("a.txt"));
    w.app_mut().dropped(&ctx, vec![theirs.clone()], PathBuf::from("starred:///"), NONE);
    if let Some(trash) = w.app().trash.clone() {
        w.app_mut().dropped(&ctx, vec![theirs], trash, NONE);
    }
    w.h.step();
    assert!(w.app().jobs.is_empty());
    assert!(w.app().ui_places.starred.paths().is_empty());
    assert!(w.dir.join("raiz/a.txt").exists());
}

#[test]
fn adm_07_pan_51_no_password_and_trying_again() {
    let mut w = window("admin-refused", 2, &["a.txt"]);
    let place = adm::to_admin(&w.dir);
    refuse(&mut w, Some(Why::Cancelled));
    go(&mut w, &place);
    assert_eq!(w.app().error.as_deref(), Some("Cancelado."));
    w.h.step();
    assert!(has(&w, "Volver a intentarlo"));
    // Not authorised: Luna's own words.
    refuse(&mut w, Some(Why::Denied));
    w.button("Volver a intentarlo");
    w.settle();
    assert_eq!(w.app().error.as_deref(), Some("Sin la contraseña de administrador no se puede entrar."));
    // Given at last.
    refuse(&mut w, None);
    w.button("Volver a intentarlo");
    w.settle();
    assert!(w.app().error.is_none());
    assert_eq!(w.shown(), "a.txt");
    assert!(!has(&w, "Volver a intentarlo"));
}

#[cfg(unix)]
#[test]
fn pan_51_a_folder_that_cannot_be_read_offers_the_administrator() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut w = window("admin-locked", 2, &["cerrada/", "abierta/"]);
    let closed = w.dir.join("cerrada");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    // As root everything can be read, and there is nothing to offer.
    if luna_platform::admin::locked(&closed) {
        go(&mut w, &closed);
        assert!(w.app().error.is_some());
        w.h.step();
        w.button("Abrir como administrador");
        w.settle();
        assert_eq!(w.app().path, adm::to_admin(&closed));
    }
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o700)).unwrap();
    // A folder that fails for another reason (gone) has no button.
    let gone = w.dir.join("abierta");
    go(&mut w, &gone);
    std::fs::remove_dir(&gone).unwrap();
    w.key(NONE, Key::F5);
    w.settle();
    assert!(w.app().error.is_some());
    assert!(!has(&w, "Abrir como administrador"));
}

#[test]
fn adm_23_what_needs_a_local_path_only_says_so() {
    let mut w = window("admin-keys", 2, &["a.txt"]);
    as_admin(&mut w);
    w.click("a.txt", NONE);
    for (m, k) in [(SHIFT, Key::F4), (Modifiers::ALT, Key::Enter), (CTRL, Key::D)] {
        w.app_mut().note = None;
        w.key(m, k);
        assert_eq!(w.app().note.as_deref(), Some(NOT_HERE), "{k:?}");
    }
    assert!(w.app().opened.is_empty());
}

#[test]
fn win_81_the_session_keeps_the_plain_folder() {
    let mut w = window("admin-session", 2, &["a.txt"]);
    as_admin(&mut w);
    w.app_mut().save_session();
    let ini = luna_core::settings::Ini::load(&w.dir.parent().unwrap().join("luna.conf"));
    assert_eq!(ini.list("session/tabs"), [w.dir.to_string_lossy().into_owned()]);
}

#[test]
fn pan_65_no_search_below_roots_folder() {
    let mut w = window("admin-buscar", 2, &["a.txt", "sub/b.txt"]);
    w.key(CTRL, egui::Key::F);
    w.h.step();
    assert!(w.h.query_by_label("Subcarpetas").is_some(), "in a folder of one's own, it is there");
    as_admin(&mut w);
    w.key(CTRL, egui::Key::F);
    w.h.step();
    assert!(!w.app().searchable());
    assert!(w.h.query_by_label("Subcarpetas").is_none());
    assert!(w.h.query_by_label("Contenido").is_none());
    // Intro does not start a search that could find nothing.
    w.h.event(egui::Event::Text("b".into()));
    w.key(NONE, egui::Key::Enter);
    w.h.step();
    assert!(!w.app().ui_search_running());
}
