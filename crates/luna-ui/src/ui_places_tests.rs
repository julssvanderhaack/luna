//! Window tests of `ui_places.rs`: tags, starred, Recientes, the trash as
//! a place, grouping, bookmarks and devices, each in a folder of its own
//! with its own settings, bookmarks and trash (see `app_tests.rs`).

use super::super::window_tests::{window, Window};
use super::*;
use egui::Modifiers;
use egui_kittest::kittest::Queryable as _;

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = Modifiers::SHIFT;

/// The settings file of the test, as it is on disk now.
fn on_file(w: &Window) -> Ini {
    Ini::load(&w.dir.parent().unwrap().join("luna.conf"))
}

/// A right click on an item and a click on a row of its menu.
fn menu(w: &mut Window, item: &str, row: &str) {
    w.h.get_by_label(item).click_secondary();
    w.h.step();
    w.h.step();
    w.h.get_by_label(row).click();
    w.h.step();
    w.h.step();
}

/// To a place, and until it is listed.
fn go(w: &mut Window, place: &str) {
    let ctx = w.h.ctx.clone();
    w.app_mut().go(&ctx, PathBuf::from(place));
    w.settle();
}

fn act(w: &mut Window, act: Act) {
    w.app_mut().acts.push(super::super::Act::UiPlaces(act));
    w.h.step();
    w.settle();
}

#[test]
fn tag_01_to_07_a_tag_from_the_menu() {
    let mut w = window("places-tag", 2, &["a.txt", "b.txt"]);
    let a = w.dir.join("a.txt");
    w.click("a.txt", NONE);
    // TAG-05: «Etiqueta ▸» and its colours.
    w.h.get_by_label("a.txt").click_secondary();
    w.h.step();
    w.h.step();
    w.h.get_by_label_contains("Etiqueta").click();
    w.h.step();
    w.h.step();
    w.h.get_by_label("Rojo").click();
    w.h.step();
    w.h.step();
    assert_eq!(w.app().ui_places.tags.of(&a), Some(Colour::Red));
    // TAG-02: saved at once, as Luna writes it.
    assert_eq!(on_file(&w).list(marks::TAGS_KEY), [format!("0|{}", a.display())]);
    // TAG-06: the sidebar has the colour, and it leads to `tag:///0`.
    w.until("the sidebar's colour", |app| app.ui_places.tag_colours == [Colour::Red]);
    w.click("Rojo", NONE);
    w.settle();
    assert_eq!(w.app().path, PathBuf::from("tag:///0"));
    assert_eq!(w.shown(), "a.txt");
    assert_eq!(w.app().place_name(&w.app().path.clone()), "Rojo"); // VIRT-02
                                                                   // VIRT-03: the Type column is the place where it is.
    let e = w.app().shown[0].clone();
    assert_eq!(w.app().ui_places_type(&e), Some(w.dir.to_string_lossy().into_owned()));
    // TAG-04, UND-08: it follows a rename, and its undoing.
    w.click("a.txt", NONE);
    w.key(NONE, Key::F2);
    w.type_text("z.txt");
    w.key(NONE, Key::Enter);
    let z = w.dir.join("z.txt");
    assert_eq!(w.app().ui_places.tags.of(&z), Some(Colour::Red));
    assert_eq!(w.app().ui_places.tags.of(&a), None);
    w.until("the place listed again", |app| app.shown.iter().any(|e| e.path == z));
    w.key(CTRL, Key::Z);
    w.settle();
    assert_eq!(w.app().ui_places.tags.of(&a), Some(Colour::Red));
    assert_eq!(w.app().ui_places.tags.of(&z), None);
    assert_eq!(on_file(&w).list(marks::TAGS_KEY), [format!("0|{}", a.display())]);
    // «Quitar etiqueta»: the place says why it is empty (VIRT-05).
    w.click("a.txt", NONE);
    act(&mut w, Act::Tag(None));
    w.until("the place emptied", |app| app.shown.is_empty());
    assert!(w.app().central_message().unwrap().starts_with("Nada lleva esta etiqueta: clic derecho "));
    // VIRT-06: up from a virtual place is the home folder.
    w.key(NONE, Key::Backspace);
    w.settle();
    assert_eq!(Some(w.app().path.clone()), w.app().home);
}

#[test]
fn tag_04_a_move_takes_the_tag_with_it() {
    let mut w = window("places-move", 2, &["a.txt", "sub/"]);
    let a = w.dir.join("a.txt");
    w.click("a.txt", NONE);
    act(&mut w, Act::Tag(Some(Colour::Blue)));
    w.key(CTRL, Key::X);
    w.click("sub", NONE);
    w.key(NONE, Key::Enter);
    w.settle();
    w.key(CTRL, Key::V);
    w.until_jobs_end();
    let moved = w.dir.join("sub/a.txt");
    assert_eq!(w.app().ui_places.tags.of(&moved), Some(Colour::Blue));
    // And back with the undoing of the move.
    w.key(CTRL, Key::Z);
    w.until_jobs_end();
    assert_eq!(w.app().ui_places.tags.of(&a), Some(Colour::Blue));
    assert_eq!(w.app().ui_places.tags.of(&moved), None);
}

#[test]
fn virt_13_to_16_starred() {
    let mut w = window("places-star", 2, &["a.txt", "b.txt", "sub/"]);
    w.click("b.txt", NONE);
    menu(&mut w, "b.txt", "Destacar");
    let b = w.dir.join("b.txt");
    assert!(w.app().ui_places.starred.contains(&b));
    assert_eq!(on_file(&w).list(marks::STARRED_KEY), [b.to_string_lossy().into_owned()]);
    // The sidebar row leads there.
    w.click("Destacados", NONE);
    w.settle();
    assert_eq!(w.app().path, PathBuf::from("starred:///"));
    assert_eq!(w.shown(), "b.txt");
    // VIRT-07: nothing is made in it.
    w.key(CTRL | SHIFT, Key::N);
    assert_eq!(w.on_disk(), "a.txt b.txt sub");
    // VIRT-14: all of it is starred, so the menu takes it away; VIRT-16:
    // the place is listed again.
    w.click("b.txt", NONE);
    menu(&mut w, "b.txt", "Quitar de destacados");
    w.until("the place emptied", |app| app.shown.is_empty());
    assert!(on_file(&w).list(marks::STARRED_KEY).is_empty());
    assert!(w.app().central_message().unwrap().starts_with("Nada destacado todavía: clic derecho "));
    // VIRT-07: «Abrir la carpeta que lo contiene».
    let ctx = w.h.ctx.clone();
    w.app_mut().go_back(&ctx);
    w.settle();
    w.click("a.txt", NONE);
    menu(&mut w, "a.txt", "Destacar");
    go(&mut w, "starred:///");
    w.click("a.txt", NONE);
    menu(&mut w, "a.txt", "Abrir la carpeta que lo contiene");
    w.settle();
    assert_eq!(w.app().path, w.dir);
    assert_eq!(w.selected(), "a.txt");
}

#[test]
fn virt_08_opening_a_file_puts_it_in_recientes() {
    let mut w = window("places-recent", 2, &["a.txt", "b.txt", "sub/"]);
    w.click("b.txt", NONE);
    w.key(NONE, Key::Enter);
    let b = w.dir.join("b.txt");
    assert_eq!(w.app().opened, std::slice::from_ref(&b));
    let list = on_file(&w).list(recent::KEY);
    assert!(list.len() == 1 && list[0].ends_with(&format!("|{}", b.display())), "{list:?}");
    // Folders are not noted.
    w.click("sub", NONE);
    w.key(NONE, Key::Enter);
    w.settle();
    assert_eq!(on_file(&w).list(recent::KEY).len(), 1);
    w.click("Recientes", NONE);
    w.settle();
    assert_eq!(w.app().path, PathBuf::from("recent:///"));
    assert_eq!(w.shown(), "b.txt");
    assert_eq!(w.app().ui_places_crumb().map(|c| c.label), Some("Recientes".to_string()));
}

#[test]
fn virt_17_to_20_the_trash_as_a_place() {
    let mut w = window("places-trash", 2, &["a.txt", "b.txt"]);
    w.click("b.txt", NONE);
    w.key(NONE, Key::Delete);
    w.settle();
    assert_eq!(w.on_disk(), "a.txt");
    // SID-02: full now. Its own trash, not the user's.
    let bin = w.dir.parent().unwrap().join("papelera").join("files");
    assert_eq!(w.app().trash.as_deref(), Some(bin.as_path()));
    assert!(w.app().ui_places.trash_full);
    w.click("Papelera", NONE);
    w.settle();
    assert_eq!(w.app().path, bin);
    assert_eq!(w.shown(), "b.txt");
    // VIRT-20: where it came from.
    let e = w.app().shown[0].clone();
    assert_eq!(w.app().ui_places_type(&e), Some(w.dir.to_string_lossy().into_owned()));
    assert!(w.app().ui_places_tip(&e).unwrap().contains(&*w.dir.join("b.txt").to_string_lossy()));
    // PRO-07: what Properties show (ui_open_tests.rs).
    assert_eq!(w.app().ui_places_original(&e.path), Some(w.dir.join("b.txt")));
    // OPS-80, OPS-43: «Restaurar» takes it back; UND-02: it can be undone.
    w.click("b.txt", NONE);
    menu(&mut w, "b.txt", "Restaurar");
    w.until("the restore", |app| !app.ui_places.busy && app.shown.is_empty() && !app.loading);
    assert_eq!(w.on_disk(), "a.txt b.txt");
    assert_eq!(w.app().history.undo_label(Lang::Es).as_deref(), Some("Deshacer restaurar «b.txt»"));
    assert_eq!(w.app().central_message().as_deref(), Some("La papelera está vacía"));
    w.key(CTRL, Key::Z);
    w.settle();
    assert_eq!(w.on_disk(), "a.txt");
    w.until("listed again", |app| app.shown.len() == 1);
    // VIRT-18: «Vaciar papelera» asks, and «No» leaves it.
    w.button("Vaciar papelera");
    assert!(w.app().ui_places.confirm_empty);
    w.settle();
    w.button("No");
    assert!(!w.app().ui_places.confirm_empty);
    assert_eq!(w.shown(), "b.txt");
    w.button("Vaciar papelera");
    w.settle();
    w.button("Sí");
    w.until("the emptying", |app| !app.ui_places.busy && app.shown.is_empty() && !app.loading);
    assert!(std::fs::read_dir(&bin).unwrap().next().is_none());
    assert!(std::fs::read_dir(bin.with_file_name("info")).unwrap().next().is_none());
    assert!(!w.app().ui_places.trash_full);
    assert_eq!(w.on_disk(), "a.txt");
}

/// OPS-04, OPS-07: a restore or an emptying has its row in the list of
/// jobs, with a ✕ that stops it; cancelled, it says nothing (OPS-08).
#[test]
fn ops_07_the_trash_jobs_have_a_row() {
    let mut w = window("places-trash-row", 2, &["a.txt"]);
    let control = Arc::new(Control::default());
    control.update(|p| {
        p.files_total = 4;
        p.files_done = 1;
    });
    w.app_mut().ui_places.job = Some(("Vaciando la papelera".into(), control.clone(), Instant::now()));
    w.settle();
    // The title and «1 de 4» are painted; the ✕ is a button.
    w.button("Cancelar");
    assert!(control.cancelled());
    // What the thread then sends: «Cancelado.», and no notice.
    w.app_mut().ui_places.busy = true;
    let _ = w.app().ui_places.tx.send(Done::Emptied {
        errors: vec!["Cancelado.".into()],
    });
    w.settle();
    assert!(w.app().ui_places.job.is_none() && w.app().problems.is_empty());
    assert!(w.h.query_by_label("Cancelar").is_none(), "the row is gone");
}

#[test]
fn ops_45_deleting_for_good_in_the_trash() {
    let mut w = window("places-purge", 2, &["a.txt"]);
    w.click("a.txt", NONE);
    w.key(NONE, Key::Delete);
    w.settle();
    w.click("Papelera", NONE);
    w.settle();
    // OPS-42: in the trash, Supr deletes for good, after asking.
    w.click("a.txt", NONE);
    w.key(NONE, Key::Delete);
    w.button("Sí");
    w.until_jobs_end();
    let bin = w.dir.parent().unwrap().join("papelera");
    assert!(std::fs::read_dir(bin.join("files")).unwrap().next().is_none());
    assert!(std::fs::read_dir(bin.join("info")).unwrap().next().is_none());
}

#[test]
fn grp_02_to_07_grouping_by_kind() {
    let mut w = window("places-group", 0, &["c.txt", "b.png", "sub/", "d.txt"]);
    act(&mut w, Act::GroupBy(GroupBy::Kind));
    assert_eq!(on_file(&w).int(GroupBy::KEY, 0), 1);
    assert_eq!(w.shown(), "sub b.png c.txt d.txt");
    assert_eq!(w.app().levels, [0, 1, 2, 2]);
    // The headings, in order from the top.
    let y = |w: &Window, name: &str| w.h.get_by_label(name).rect().top();
    assert!(y(&w, "Carpetas") < y(&w, "Imágenes") && y(&w, "Imágenes") < y(&w, "Documentos"));
    assert!(y(&w, "Imágenes") > y(&w, "sub"));
    // GRP-07: ↓ goes to the next row, in the next group.
    w.click("sub", NONE);
    w.key(NONE, Key::ArrowDown);
    assert_eq!(w.selected(), "b.png");
    w.key(NONE, Key::ArrowDown);
    assert_eq!(w.selected(), "c.txt");
    w.key(NONE, Key::ArrowRight);
    assert_eq!(w.selected(), "d.txt");
    w.key(NONE, Key::ArrowUp);
    assert_eq!(w.selected(), "b.png");
    // GRP-01: the other views ignore it.
    w.key(CTRL, Key::Num3);
    assert_eq!(w.app().levels, [0, 0, 0, 0]);
}

/// GRP-10: a folder, a PNG and a text of today and a text of 2001 are three
/// groups by kind and two by date, «Hoy» and «2001».
#[test]
fn grp_10_grouping_by_date() {
    let mut w = window("places-group-date", 0, &["sub/", "b.png", "c.txt", "viejo.txt"]);
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(990_000_000); // May 2001
    let file = std::fs::File::options().write(true).open(w.dir.join("viejo.txt")).unwrap();
    file.set_modified(old).unwrap();
    drop(file);
    w.key(NONE, Key::F5);
    w.settle();
    act(&mut w, Act::GroupBy(GroupBy::Kind));
    w.h.get_by_label("Carpetas");
    w.h.get_by_label("Imágenes");
    w.h.get_by_label("Documentos");
    assert_eq!(w.app().levels, [0, 1, 2, 2]);
    act(&mut w, Act::GroupBy(GroupBy::Date));
    assert_eq!(on_file(&w).int(GroupBy::KEY, 0), 2);
    w.h.get_by_label("Hoy");
    w.h.get_by_label("2001");
    assert!(w.h.query_by_label("Carpetas").is_none());
    assert_eq!(w.app().levels, [0, 0, 0, 1]);
    assert_eq!(w.shown().split(' ').next_back(), Some("viejo.txt"));
}

#[test]
fn sid_05_06_26_bookmarks() {
    let mut w = window("places-bookmarks", 2, &["a.txt", "sub/"]);
    let file = w.dir.parent().unwrap().join("bookmarks");
    // SID-06: Ctrl+D, at the end, once.
    w.key(CTRL, Key::D);
    w.key(CTRL, Key::D);
    let uri = format!("file://{}", w.dir.display());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{uri}\n"));
    // From the menu of a folder.
    // A folder's whole menu (MNU-01 to 29) is taller than the tests' 600 px.
    w.h.set_size(egui::vec2(900.0, 800.0));
    w.h.step();
    w.click("sub", NONE);
    menu(&mut w, "sub", "Añadir a marcadores");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{uri}\n{uri}/sub\n"));
    // SID-31: the second before the first.
    let (dir, sub) = (w.dir.clone(), w.dir.join("sub"));
    act(&mut w, Act::MoveBookmark { from: sub, before: Some(dir) });
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{uri}/sub\n{uri}\n"));
    // SID-26: renamed from the sidebar's menu.
    menu(&mut w, "carpeta", "Renombrar marcador…");
    assert!(w.app().ui_places.renaming.is_some());
    w.key(CTRL, Key::A);
    w.type_text("  Trabajo ");
    w.key(NONE, Key::Enter);
    assert!(w.app().ui_places.renaming.is_none());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{uri}/sub\n{uri} Trabajo\n"));
    // SID-25: removed, with no question.
    menu(&mut w, "Trabajo", "Quitar marcador");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{uri}/sub\n"));
    // Not in a virtual place.
    go(&mut w, "starred:///");
    w.key(CTRL, Key::D);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{uri}/sub\n"));
}

#[test]
fn sid_22_24_mounting_records_the_command() {
    let mut w = window("places-mount", 2, &["a.txt"]);
    w.h.set_size(vec2(900.0, 1400.0));
    w.h.step();
    // The tests never run lsblk: they note it.
    assert!(w.app().ui_places.commands.contains(&devices::lsblk_command()));
    w.app_mut().ui_places.unmounted = vec![Unmounted {
        device: "/dev/sdz1".into(),
        label: "MEMORIA".into(),
        size: 8_000_000_000,
    }];
    w.h.step();
    w.click("MEMORIA", NONE);
    assert_eq!(w.app().ui_places.commands.last(), Some(&devices::mount_command("/dev/sdz1")));
    // And from the menu of the row.
    w.app_mut().ui_places.commands.clear();
    menu(&mut w, "MEMORIA", "Montar");
    assert_eq!(w.app().ui_places.commands, [devices::mount_command("/dev/sdz1")]);
    act(
        &mut w,
        Act::Eject {
            device: "/dev/sdz1".into(),
            leave: false,
        },
    );
    assert_eq!(w.app().ui_places.commands.last(), Some(&devices::unmount_command("/dev/sdz1")));
}

/// FALLO-38: a mount or an eject that fails says why.
#[test]
fn fallo_38_a_failed_mount_or_eject_says_why() {
    let mut w = window("places-mount-fails", 2, &["a.txt"]);
    let here = w.app().path.clone();
    w.app().ui_places.tx.send(Done::Mounted(Err("No se pudo montar: ocupado".into()))).unwrap();
    w.h.step();
    w.h.step();
    assert_eq!(w.app().note.as_deref(), Some("No se pudo montar: ocupado"));
    assert_eq!(w.app().path, here);
    w.app()
        .ui_places
        .tx
        .send(Done::Ejected {
            result: Err("No se pudo expulsar: en uso".into()),
            leave: true,
        })
        .unwrap();
    w.h.step();
    w.h.step();
    assert_eq!(w.app().note.as_deref(), Some("No se pudo expulsar: en uso"));
    assert_eq!(w.app().path, here); // and it does not leave the folder
}
