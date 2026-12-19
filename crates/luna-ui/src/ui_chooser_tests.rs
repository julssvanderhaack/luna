//! Window tests of the chooser's dialog (CHO-07 to 15) and of its setting
//! (SET-19). The dialog is the window of the tests turned into one; its
//! answer is read from the slot the service would read. Nothing here
//! touches the bus, the user's portal files or starts a program.

use super::super::window_tests::{window, Window};
use super::*;
use egui::Modifiers;
use egui_kittest::kittest::Queryable as _;
use luna_core::chooser::{Filter, Options, Rule};

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;

fn dialog(test: &str, items: &[&str], kind: Kind, options: impl FnOnce(&Path) -> Options) -> (Window, Slot) {
    let mut w = window(test, 2, items);
    let options = options(&w.dir);
    let slot = Slot::default();
    let ctx = w.h.ctx.clone();
    let request = Request {
        kind,
        title: String::new(),
        options,
    };
    w.app_mut().ui_chooser_begin(&ctx, request, slot.clone());
    w.settle();
    w.h.step();
    (w, slot)
}

fn in_dir(dir: &Path) -> Options {
    Options {
        current_folder: Some(dir.to_path_buf()),
        ..Default::default()
    }
}

fn uris(slot: &Slot) -> Option<Vec<String>> {
    slot.lock().unwrap().as_ref().map(|a| a.uris.clone())
}

fn uri(p: &Path) -> String {
    luna_core::chooser::uris(&[p.to_path_buf()]).remove(0)
}

fn over(w: &Window) -> bool {
    w.app().ui_chooser.dialog.as_ref().is_some_and(|d| d.over)
}

fn has(w: &Window, label: &str) -> bool {
    w.h.query_by_label(label).is_some()
}

fn images() -> Vec<Filter> {
    vec![
        Filter {
            name: "Imágenes".into(),
            rules: vec![Rule::Glob("*.png".into()), Rule::Mime("image/jpeg".into())],
        },
        Filter {
            name: "Textos".into(),
            rules: vec![Rule::Mime("text/*".into())],
        },
    ]
}

#[test]
fn cho_07_the_dialog_its_bars_and_no_tabs_nor_panels() {
    let (mut w, _) = dialog("cho-ventana", &["a.txt", "sub/"], Kind::Open, in_dir);
    assert_eq!(w.app().path, w.dir);
    assert_eq!(w.app().ui_chooser.dialog.as_ref().unwrap().title, "Abrir");
    assert!(has(&w, "Cancelar"));
    // OpenFile with nothing selected: «Abrir» is off (CHO-11).
    assert!(!w.app().ui_chooser_can_accept());
    // The main window's header is not drawn: no «Luna» menu, no search.
    assert!(!has(&w, "Luna"));
    // CHO-09: tabs and a second panel go to the folder in the dialog.
    let ctx = w.h.ctx.clone();
    let sub = w.dir.join("sub");
    w.app_mut().new_tab(&ctx, sub.clone(), true);
    w.settle();
    assert_eq!(w.app().path, sub);
    assert_eq!(w.app().tab_count(), 1);
    let dir = w.dir.clone();
    w.app_mut().open_in_other(&ctx, dir);
    w.settle();
    assert_eq!(w.app().path, w.dir);
    assert!(w.app().other.is_none());
    // The keys of tabs and panels do nothing here.
    w.key(CTRL, Key::T);
    w.key(NONE, Key::F3);
    assert_eq!(w.app().tab_count(), 1);
    assert!(w.app().other.is_none());
    // Nothing it changes is saved.
    assert!(w.app().settings_file.is_none());
}

#[test]
fn cho_10_the_filters_choose_what_is_shown() {
    let items = ["a.png", "B.PNG", "c.txt", "d.jpg", "sub/"];
    let (mut w, _) = dialog("cho-filtros", &items, Kind::Open, |dir| Options {
        filters: images(),
        ..in_dir(dir)
    });
    assert_eq!(w.shown(), "sub a.png B.PNG d.jpg");
    // The list of the foot changes it.
    w.h.get_by_role(egui::accesskit::Role::ComboBox).click();
    w.h.step();
    w.h.step();
    w.button("Textos");
    assert_eq!(w.shown(), "sub c.txt");
    // `current_filter` chooses the first one shown.
    let (w, _) = dialog("cho-filtros-2", &items, Kind::Open, |dir| Options {
        filters: images(),
        current_filter: Some("Textos".into()),
        ..in_dir(dir)
    });
    assert_eq!(w.shown(), "sub c.txt");
    // Asking for folders, files are not shown.
    let (w, _) = dialog("cho-carpetas", &items, Kind::Open, |dir| Options {
        directory: true,
        ..in_dir(dir)
    });
    assert_eq!(w.shown(), "sub");
}

#[test]
fn cho_12_13_opening_a_file_chooses_it_and_a_folder_is_entered() {
    let (mut w, slot) = dialog("cho-abrir", &["a.png", "sub/", "sub/dentro.txt"], Kind::Open, |dir| Options {
        filters: images(),
        current_filter: Some("Imágenes".into()),
        ..in_dir(dir)
    });
    // A folder selected and «Abrir»: into it (CHO-13).
    w.click("sub", NONE);
    w.button("Abrir");
    assert_eq!(w.app().path, w.dir.join("sub"));
    assert!(uris(&slot).is_none());
    w.key(egui::Modifiers::ALT, Key::ArrowUp);
    w.settle();
    // Intro on a file is choosing it: no program starts (CHO-12).
    w.click("a.png", NONE);
    w.key(NONE, Key::Enter);
    assert_eq!(uris(&slot), Some(vec![uri(&w.dir.join("a.png"))]));
    assert_eq!(slot.lock().unwrap().as_ref().unwrap().filter, Some(0));
    assert!(over(&w));
    assert!(w.app().opened.is_empty());
}

#[test]
fn cho_13_several_only_with_multiple_and_folders_when_asked() {
    let (mut w, slot) = dialog("cho-varios", &["a.txt", "b.txt"], Kind::Open, |dir| Options { multiple: true, ..in_dir(dir) });
    w.key(CTRL, Key::A);
    w.button("Abrir");
    assert_eq!(uris(&slot), Some(vec![uri(&w.dir.join("a.txt")), uri(&w.dir.join("b.txt"))]));
    // Asking for a folder with none selected: the one shown («Elegir»).
    let (mut w, slot) = dialog("cho-elegir", &["sub/"], Kind::Open, |dir| Options {
        directory: true,
        ..in_dir(dir)
    });
    w.button("Elegir");
    assert_eq!(uris(&slot), Some(vec![uri(&w.dir)]));
    assert_eq!(slot.lock().unwrap().as_ref().unwrap().filter, None, "no filters, no current_filter");
}

#[test]
fn cho_08_saving_starts_on_the_file_with_the_name_ready() {
    let (w, _) = dialog("cho-inicio", &["sub/", "sub/informe.final.txt"], Kind::Save, |dir| Options {
        current_file: Some(dir.join("sub/informe.final.txt")),
        ..Default::default()
    });
    assert_eq!(w.app().path, w.dir.join("sub"));
    assert_eq!(w.selected(), "informe.final.txt");
    let d = w.app().ui_chooser.dialog.as_ref().unwrap();
    assert_eq!(d.name, "informe.final.txt");
    assert_eq!(d.title, "Guardar");
    // The focus in the name, what is before the last dot selected.
    let state = egui::TextEdit::load_state(&w.h.ctx, egui::Id::unique("nombre-selector")).expect("the name field");
    let range = state.cursor.char_range().expect("a selection");
    assert_eq!(
        (range.primary.index.min(range.secondary.index), range.primary.index.max(range.secondary.index)),
        (egui::text::CCursor::new(0).index, egui::text::CCursor::new(13).index)
    );
    assert!(w.h.ctx.memory(|m| m.has_focus(egui::Id::unique("nombre-selector"))));
    // With a name given, the file selected does not change it.
    let (w, _) = dialog("cho-inicio-nombre", &["a.txt"], Kind::Save, |dir| Options {
        current_file: Some(dir.join("a.txt")),
        current_name: "copia.txt".into(),
        ..Default::default()
    });
    assert_eq!(w.selected(), "a.txt");
    assert_eq!(w.app().ui_chooser.dialog.as_ref().unwrap().name, "copia.txt");
    // A folder that is not there: the home.
    let (w, _) = dialog("cho-inicio-casa", &[], Kind::Save, |dir| Options {
        current_folder: Some(dir.join("no-existe")),
        current_name: "x".into(),
        ..Default::default()
    });
    assert_eq!(Some(w.app().path.clone()), w.app().home.clone().map(|h| std::fs::canonicalize(&h).unwrap_or(h)));
}

#[test]
fn cho_12_14_saving_a_picked_name_asks_before_replacing() {
    let (mut w, slot) = dialog("cho-guardar", &["a.txt", "sub/"], Kind::Save, |dir| Options {
        current_name: "nuevo.txt".into(),
        ..in_dir(dir)
    });
    // A file picked lends its name (CHO-12).
    w.click("a.txt", NONE);
    assert_eq!(w.app().ui_chooser.dialog.as_ref().unwrap().name, "a.txt");
    w.button("Guardar");
    w.h.step();
    assert!(has(&w, "Ya existe «a.txt». ¿Reemplazarlo?"));
    w.button("No");
    assert!(uris(&slot).is_none() && !over(&w), "No: the dialog stays");
    w.button("Guardar");
    w.h.step();
    w.button("Sí");
    assert_eq!(uris(&slot), Some(vec![uri(&w.dir.join("a.txt"))]));
    assert!(w.on_disk() == "a.txt sub", "nothing is written: the application writes");
}

#[test]
fn cho_14_a_folders_name_goes_in_and_a_path_is_taken_as_it_is() {
    let (mut w, slot) = dialog("cho-guardar-carpeta", &["sub/"], Kind::Save, |dir| Options {
        current_name: "sub".into(),
        ..in_dir(dir)
    });
    w.button("Guardar");
    w.settle();
    assert_eq!(w.app().path, w.dir.join("sub"));
    assert_eq!(w.app().ui_chooser.dialog.as_ref().unwrap().name, "", "the field is emptied");
    assert!(uris(&slot).is_none());
    // A whole path written in the name.
    let elsewhere = w.dir.join("otra.txt");
    w.app_mut().ui_chooser.dialog.as_mut().unwrap().name = elsewhere.to_string_lossy().into_owned();
    w.h.step();
    w.button("Guardar");
    assert_eq!(uris(&slot), Some(vec![uri(&elsewhere)]));
}

#[test]
fn cho_15_save_files_one_question_and_a_uri_for_each_in_order() {
    let (mut w, slot) = dialog("cho-varios-guardar", &["b.txt", "a.txt"], Kind::SaveFiles, |dir| Options {
        files: vec!["b.txt".into(), "nuevo.txt".into(), "a.txt".into()],
        ..in_dir(dir)
    });
    w.button("Guardar");
    w.h.step();
    assert!(has(&w, "Ya existen en esa carpeta: b.txt, a.txt. ¿Reemplazarlos?"));
    w.key(NONE, Key::Enter);
    let d = &w.dir;
    assert_eq!(uris(&slot), Some(vec![uri(&d.join("b.txt")), uri(&d.join("nuevo.txt")), uri(&d.join("a.txt"))]));
}

#[test]
fn cho_03_esc_and_cancelar_answer_nothing() {
    let (mut w, slot) = dialog("cho-esc", &["a.txt"], Kind::Open, in_dir);
    w.key(NONE, Key::Escape);
    assert!(over(&w) && uris(&slot).is_none());
    let (mut w, slot) = dialog("cho-cancelar", &["a.txt"], Kind::Open, in_dir);
    w.click("a.txt", NONE);
    w.button("Cancelar");
    assert!(over(&w) && uris(&slot).is_none());
}

#[test]
fn cho_07_the_accept_label_the_application_gave() {
    let (w, _) = dialog("cho-etiqueta", &["a.txt"], Kind::Save, |dir| Options {
        accept_label: "Exportar".into(),
        current_name: "x.txt".into(),
        ..in_dir(dir)
    });
    assert!(has(&w, "Exportar"));
    assert!(has(&w, "Nombre:"));
}

// ---- SET-19 ----

fn setup(dir: &Path) -> Setup {
    Setup {
        config_dir: dir.join("config/xdg-desktop-portal"),
        system_dir: dir.join("system"),
        portal_dirs: vec![dir.join("portals")],
        service_dirs: vec![dir.join("services")],
        desktop: "hyprland".into(),
    }
}

const TICK: &str = "Usar Luna para abrir y guardar archivos en las demás apps";

fn behaviour(w: &mut Window) {
    w.app_mut().open_settings(4);
    w.h.step();
    w.h.step();
}

/// The tick is at the end of a long page: brought into view first.
fn tick(w: &mut Window) {
    w.h.get_by_label(TICK).scroll_to_me();
    for _ in 0..4 {
        w.h.step();
    }
    w.button(TICK);
}

#[test]
fn set_19_cho_18_20_21_the_tick_changes_only_the_line() {
    let mut w = window("cho-ajuste", 2, &["a.txt"]);
    // A test is never shown the user's: with no setup, no tick.
    behaviour(&mut w);
    assert!(has(&w, "Abrir con un solo clic"));
    assert!(!has(&w, TICK));
    let base = w.dir.parent().unwrap().join("portal");
    let s = setup(&base);
    let file = s.config_dir.join("hyprland-portals.conf");
    std::fs::create_dir_all(&s.config_dir).unwrap();
    std::fs::write(&file, "[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser=folio;gtk\n").unwrap();
    w.app_mut().ui_chooser.setup = Some(Some(s));
    w.h.step();
    w.h.step();
    if !cfg!(all(target_os = "linux", feature = "chooser")) {
        assert!(!has(&w, TICK));
        return;
    }
    tick(&mut w);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser=luna-rs;folio;gtk\n"
    );
    tick(&mut w);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser=folio;gtk\n"
    );
    // Only that file: nothing else appeared next to the test's folders.
    let mut made: Vec<String> = std::fs::read_dir(&base)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    made.sort();
    assert_eq!(made, vec!["config"]);
    assert!(w.app().opened.is_empty(), "no program was started");
}

#[cfg(unix)]
#[test]
fn cho_16_a_failure_is_said_and_the_tick_shows_the_real_state() {
    if !cfg!(all(target_os = "linux", feature = "chooser")) {
        return;
    }
    let mut w = window("cho-ajuste-error", 2, &["a.txt"]);
    let base = w.dir.parent().unwrap().join("portal");
    let s = setup(&base);
    // Where its folder should be there is a file: it cannot be written.
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("config"), "").unwrap();
    w.app_mut().ui_chooser.setup = Some(Some(s.clone()));
    behaviour(&mut w);
    tick(&mut w);
    w.h.step();
    assert!(has(&w, "Selector de archivos"));
    assert!(w.app().ui_chooser.error.as_deref().is_some_and(|e| e.starts_with("No se pudo escribir ")));
    assert!(!s.enabled(), "the tick goes back to the real state");
    w.button("Aceptar");
    assert!(w.app().ui_chooser.error.is_none());
}
