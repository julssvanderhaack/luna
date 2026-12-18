//! Tests that drive the window as a person would, with clicks and keys, on
//! a folder made for each one. There is no screen: `egui_kittest` draws the
//! frames in memory.

use super::*;
use egui::Modifiers;
use egui_kittest::kittest::Queryable as _;
use egui_kittest::Harness;

struct Window {
    h: Harness<'static, Option<App>>,
    dir: PathBuf,
}

/// A window on a new folder with `items` in it (a name ending in `/` is a
/// folder). `mode` is `view/mode`. Its settings are a file of its own.
fn window(test: &str, mode: i64, items: &[&str]) -> Window {
    let base = std::env::temp_dir().join(format!("luna-rs-ui-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("carpeta")).unwrap();
    let base = std::fs::canonicalize(&base).unwrap();
    let dir = base.join("carpeta");
    for item in items {
        match item.strip_suffix('/') {
            Some(folder) => std::fs::create_dir(dir.join(folder)).unwrap(),
            None => std::fs::write(dir.join(item), b"hola").unwrap(),
        }
    }
    let settings = base.join("luna.conf");
    std::fs::write(&settings, format!("[look]\nlanguage=es\ntheme=Indra\n\n[view]\nmode={mode}\n")).unwrap();
    let start = dir.clone();
    let bin = base.join("papelera");
    let h = Harness::builder().with_size(vec2(900.0, 600.0)).build_ui_state(
        move |ui, app: &mut Option<App>| match app {
            Some(app) => app.frame(ui),
            // The first frame only makes it: its fonts are there from the next one.
            None => {
                let mut made = App::with_settings(ui.ctx(), Some(start.clone()), Some(settings.clone()));
                // The trash of the tests is a folder of theirs, not the user's.
                made.fake_bin = Some(FakeBin {
                    dir: bin.clone(),
                    held: Vec::new(),
                });
                *app = Some(made);
            }
        },
        None,
    );
    let mut w = Window { h, dir };
    w.settle();
    w
}

impl Window {
    fn app(&self) -> &App {
        self.h.state().as_ref().expect("the first frame makes the window")
    }

    /// Draws frames until `done`, for what comes from other threads.
    fn until(&mut self, what: &str, done: impl Fn(&App) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            self.h.step();
            if self.h.state().as_ref().is_some_and(&done) {
                break;
            }
            assert!(Instant::now() < end, "waiting for: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
        self.h.step();
    }

    /// Until the folder is listed and nothing is left to do.
    fn settle(&mut self) {
        self.until("the listing", |a| !a.loading && !a.refreshing && a.acts.is_empty());
    }

    fn key(&mut self, modifiers: Modifiers, key: Key) {
        self.h.key_press_modifiers(modifiers, key);
        self.h.step();
        self.h.step();
    }

    fn click(&mut self, name: &str, modifiers: Modifiers) {
        self.h.get_by_label(name).click_modifiers(modifiers);
        self.h.step();
        self.h.step();
    }

    fn button(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.h.step();
        self.h.step();
    }

    /// Until the jobs are over and the folder is listed again.
    fn until_jobs_end(&mut self) {
        self.until("the jobs", |a| a.jobs.is_empty() && a.asking.is_none() && !a.loading && a.acts.is_empty());
    }

    /// Presses on `from`, carries it over `to` and lets go, with `held`
    /// down meanwhile.
    fn drag(&mut self, from: &str, to: &str, held: Modifiers) {
        let a = self.h.get_by_label(from).rect().center();
        let b = self.h.get_by_label(to).rect().center();
        self.h.hover_at(a);
        self.h.step();
        self.h.event(egui::Event::PointerButton {
            pos: a,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        self.h.step();
        for part in [0.3, 0.7, 1.0] {
            self.h.hover_at(a + (b - a) * part);
            self.h.step();
        }
        self.h.event(egui::Event::ModifiersChanged(held));
        self.h.step();
        self.h.event(egui::Event::PointerButton {
            pos: b,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: held,
        });
        self.h.step();
        self.h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
        self.h.step();
    }

    fn type_text(&mut self, text: &str) {
        self.h.event(egui::Event::Text(text.to_string()));
        self.h.step();
    }

    fn shown(&self) -> String {
        self.app().shown.iter().map(|e| e.display_name()).collect::<Vec<_>>().join(" ")
    }

    fn selected(&self) -> String {
        self.app().selected().iter().map(|e| e.display_name()).collect::<Vec<_>>().join(" ")
    }

    fn on_disk(&self) -> String {
        let mut v: Vec<String> = std::fs::read_dir(&self.dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v.join(" ")
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if let Some(base) = self.dir.parent() {
            let _ = std::fs::remove_dir_all(base);
        }
    }
}

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = Modifiers::SHIFT;

#[test]
fn pan_15_selecting_with_the_mouse() {
    let mut w = window("mouse", 2, &["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"]);
    assert_eq!(w.shown(), "a.txt b.txt c.txt d.txt e.txt");
    assert_eq!(w.app().status_text().split("  ·  ").next(), Some("5 elementos"));
    w.click("b.txt", NONE);
    assert_eq!(w.selected(), "b.txt");
    w.click("d.txt", CTRL);
    assert_eq!(w.selected(), "b.txt d.txt");
    assert!(w.app().status_text().starts_with("2 de 5 seleccionados (8 B)"), "{}", w.app().status_text());
    w.click("b.txt", CTRL);
    assert_eq!(w.selected(), "d.txt");
    // Shift stretches from the last item clicked (b, though it was taken out).
    w.click("a.txt", SHIFT);
    assert_eq!(w.selected(), "a.txt b.txt");
    w.click("e.txt", NONE);
    assert_eq!(w.selected(), "e.txt");
    // The same selection in another view.
    w.key(CTRL, Key::Num1);
    assert_eq!(w.selected(), "e.txt");
    w.click("c.txt", SHIFT);
    assert_eq!(w.selected(), "c.txt d.txt e.txt");
}

#[test]
fn key_46_selecting_with_the_keyboard() {
    let mut w = window("keys", 2, &["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"]);
    w.key(NONE, Key::ArrowDown);
    assert_eq!(w.selected(), "a.txt");
    w.key(NONE, Key::ArrowDown);
    w.key(SHIFT, Key::ArrowDown);
    w.key(SHIFT, Key::ArrowDown);
    assert_eq!(w.selected(), "b.txt c.txt d.txt");
    w.key(SHIFT, Key::ArrowUp);
    assert_eq!(w.selected(), "b.txt c.txt");
    w.key(NONE, Key::End);
    assert_eq!(w.selected(), "e.txt");
    w.key(SHIFT, Key::Home);
    assert_eq!(w.selected(), "a.txt b.txt c.txt d.txt e.txt");
    w.key(NONE, Key::Home);
    w.key(CTRL, Key::A);
    assert_eq!(w.app().selection.len(), 5);
    w.click("c.txt", CTRL);
    w.key(CTRL | SHIFT, Key::I);
    assert_eq!(w.selected(), "c.txt");
}

#[test]
fn key_46_in_the_grid_up_and_down_move_a_row() {
    let names: Vec<String> = (10..40).map(|n| format!("f{n}.txt")).collect();
    let mut w = window("grid", 0, &names.iter().map(String::as_str).collect::<Vec<_>>());
    let per_row = w.app().per_row;
    assert!((2..30).contains(&per_row), "a window 900 wide holds several per row: {per_row}");
    w.key(NONE, Key::Home);
    assert_eq!(w.selected(), "f10.txt");
    w.key(NONE, Key::ArrowDown);
    assert_eq!(w.selected(), format!("f{}.txt", 10 + per_row));
    w.key(NONE, Key::ArrowRight);
    assert_eq!(w.selected(), format!("f{}.txt", 11 + per_row));
    w.key(NONE, Key::ArrowUp);
    assert_eq!(w.selected(), "f11.txt");
}

#[test]
fn mod_51_renaming_in_place() {
    let mut w = window("rename", 2, &["a.txt", "b.txt", "sub/"]);
    w.click("a.txt", NONE);
    w.key(NONE, Key::F2);
    assert_eq!(w.app().renaming.as_ref().map(|r| r.text.as_str()), Some("a.txt"));
    // The name is selected whole: what is typed takes its place.
    w.type_text("notas.md");
    w.key(NONE, Key::Enter);
    assert!(w.app().renaming.is_none());
    assert_eq!(w.on_disk(), "b.txt notas.md sub");
    assert_eq!(w.selected(), "notas.md"); // MOD-52: still selected
    assert_eq!(w.shown(), "sub b.txt notas.md");

    // A name that is taken: nothing changes and the status bar says why.
    w.key(NONE, Key::F2);
    w.type_text("b.txt");
    w.key(NONE, Key::Enter);
    assert_eq!(w.on_disk(), "b.txt notas.md sub");
    assert_eq!(w.app().note.as_deref(), Some("Ya existe «b.txt»."));
    w.key(NONE, Key::F2);
    w.type_text("x/y");
    w.key(NONE, Key::Enter);
    assert_eq!(w.app().note.as_deref(), Some("El nombre no puede contener «/»."));

    // Esc leaves it as it was.
    w.key(NONE, Key::F2);
    w.type_text("otro.md");
    w.key(NONE, Key::Escape);
    assert!(w.app().renaming.is_none());
    assert_eq!(w.on_disk(), "b.txt notas.md sub");

    // From the menu of the item, and in the grid.
    w.key(CTRL, Key::Num1);
    w.h.get_by_label("sub").click_secondary();
    w.h.step();
    w.h.step();
    assert_eq!(w.selected(), "sub");
    w.h.get_by_label("Renombrar…").click();
    w.h.step();
    w.h.step();
    assert_eq!(w.app().renaming.as_ref().map(|r| r.text.as_str()), Some("sub"));
    w.type_text("Fotos");
    w.key(NONE, Key::Enter);
    assert_eq!(w.on_disk(), "Fotos b.txt notas.md");
}

#[test]
fn ops_33_new_folder() {
    let mut w = window("new", 2, &["a.txt"]);
    w.key(CTRL | SHIFT, Key::N);
    assert_eq!(w.on_disk(), "Nueva carpeta a.txt");
    assert_eq!(w.selected(), "Nueva carpeta");
    // Its name is being edited already.
    assert_eq!(w.app().renaming.as_ref().map(|r| r.text.as_str()), Some("Nueva carpeta"));
    w.type_text("Viaje");
    w.key(NONE, Key::Enter);
    assert_eq!(w.on_disk(), "Viaje a.txt");
    assert_eq!(w.selected(), "Viaje");
    // Ctrl+Shift+N did not also open a window (Ctrl+N), which would say so.
    assert!(w.app().note.is_none(), "{:?}", w.app().note);
    // Left unnamed, the second one takes a free name.
    w.key(CTRL | SHIFT, Key::N);
    w.key(NONE, Key::Enter);
    w.key(CTRL | SHIFT, Key::N);
    w.key(NONE, Key::Enter);
    assert_eq!(w.on_disk(), "Nueva carpeta Nueva carpeta (copia) Viaje a.txt");
}

#[test]
fn mod_22_the_folder_follows_what_others_do() {
    let mut w = window("watch", 2, &["a.txt", "b.txt"]);
    w.click("a.txt", NONE);
    std::fs::write(w.dir.join("llega.txt"), b"x").unwrap();
    w.until("the new file", |a| a.shown.iter().any(|e| e.display_name() == "llega.txt"));
    std::fs::remove_file(w.dir.join("b.txt")).unwrap();
    w.until("the deleted file", |a| a.shown.iter().all(|e| e.display_name() != "b.txt"));
    assert_eq!(w.shown(), "a.txt llega.txt");
    assert_eq!(w.selected(), "a.txt"); // MOD-25: the selection is kept
                                       // And it comes to rest: listing again is not taken for a change.
    w.settle();
    std::thread::sleep(Duration::from_millis(700));
    w.h.step();
    let generation = w.app().generation;
    std::thread::sleep(Duration::from_millis(700));
    w.h.step();
    w.h.step();
    assert_eq!(w.app().generation, generation, "it keeps listing with nothing changing");
}

#[test]
fn pan_20_enter_goes_into_a_folder() {
    let mut w = window("enter", 2, &["sub/", "a.txt"]);
    w.click("sub", NONE);
    w.key(NONE, Key::Enter);
    w.settle();
    assert_eq!(w.app().path, w.dir.join("sub"));
    assert!(w.app().selection.is_empty());
    // Back up: the folder we came from is the selected one.
    w.key(NONE, Key::Backspace);
    w.settle();
    assert_eq!(w.selected(), "sub");
}

#[test]
fn ops_31_deleting_for_good_asks_first() {
    let mut w = window("supr", 2, &["a.txt", "b.txt", "sub/"]);
    std::fs::write(w.dir.join("sub/dentro.txt"), b"x").unwrap();
    w.click("a.txt", NONE);
    w.key(SHIFT, Key::Delete);
    // Nothing goes until «Sí»; and Intro means «No».
    assert_eq!(w.on_disk(), "a.txt b.txt sub");
    assert_eq!(w.app().confirm_delete.as_ref().map(Vec::len), Some(1));
    w.key(NONE, Key::Enter);
    assert!(w.app().confirm_delete.is_none());
    assert_eq!(w.on_disk(), "a.txt b.txt sub");
    // «Sí»: a file and a folder with things in it.
    w.click("sub", CTRL);
    w.key(SHIFT, Key::Delete);
    w.button("Sí");
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "b.txt");
    assert_eq!(w.shown(), "b.txt");
    assert!(w.app().problems.is_empty(), "{:?}", w.app().problems);
}

#[test]
fn ops_10_copy_cut_and_paste() {
    let mut w = window("paste", 2, &["a.txt", "b.txt", "sub/"]);
    w.click("a.txt", NONE);
    w.click("b.txt", CTRL);
    w.key(CTRL, Key::C);
    // Pasted where they are: duplicates, and they are what is selected after.
    w.key(CTRL, Key::V);
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "a (copia).txt a.txt b (copia).txt b.txt sub");
    assert_eq!(w.selected(), "a (copia).txt b (copia).txt");
    // Cut and pasted into the folder: they move, and the cut is forgotten.
    w.key(CTRL, Key::X);
    assert!(w.app().clip.as_ref().is_some_and(|c| c.cut));
    w.click("sub", NONE);
    w.key(NONE, Key::Enter);
    w.settle();
    w.key(CTRL, Key::V);
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "a.txt b.txt sub");
    assert_eq!(w.shown(), "a (copia).txt b (copia).txt");
    assert_eq!(w.selected(), "a (copia).txt b (copia).txt");
    assert!(w.app().clip.is_none());
    w.key(CTRL, Key::V); // nothing left to paste
    assert!(w.app().jobs.is_empty());
}

#[test]
fn ops_23_a_conflict_asks_and_waits() {
    let mut w = window("ask", 2, &["a.txt", "b.txt", "sub/"]);
    std::fs::write(w.dir.join("sub/a.txt"), b"el viejo").unwrap();
    std::fs::write(w.dir.join("sub/b.txt"), b"el viejo").unwrap();
    w.key(CTRL, Key::A);
    w.click("sub", CTRL);
    assert_eq!(w.selected(), "a.txt b.txt");
    w.key(CTRL, Key::C);
    w.click("sub", NONE);
    w.key(NONE, Key::Enter);
    w.settle();
    w.key(CTRL, Key::V);
    w.until("the question", |a| a.asking.is_some());
    assert_eq!(w.app().asking.as_ref().map(|a| a.conflict.name.as_str()), Some("a.txt"));
    // The job waits: nothing has been written.
    assert_eq!(std::fs::read(w.dir.join("sub/a.txt")).unwrap(), b"el viejo");
    w.button("Omitir");
    w.until("the second question", |a| a.asking.as_ref().is_some_and(|q| q.conflict.name == "b.txt"));
    w.button("Reemplazar");
    w.until_jobs_end();
    assert_eq!(std::fs::read(w.dir.join("sub/a.txt")).unwrap(), b"el viejo");
    assert_eq!(std::fs::read(w.dir.join("sub/b.txt")).unwrap(), b"hola");
    assert!(w.app().problems.is_empty(), "{:?}", w.app().problems);
    // Esc on the question cancels the job, and a job only cancelled says nothing.
    w.key(CTRL, Key::V);
    w.until("the question again", |a| a.asking.is_some());
    w.h.key_press(Key::Escape);
    w.until_jobs_end();
    assert!(w.app().problems.is_empty() && w.app().asking.is_none());
    assert_eq!(std::fs::read(w.dir.join("sub/a.txt")).unwrap(), b"el viejo");
}

#[test]
fn und_rename_create_and_trash_are_undone_and_redone() {
    let mut w = window("undo", 2, &["a.txt", "b.txt"]);
    let note = |w: &Window| w.app().note.clone().unwrap_or_default();
    // Rename.
    w.click("a.txt", NONE);
    w.key(NONE, Key::F2);
    w.type_text("z.txt");
    w.key(NONE, Key::Enter);
    assert_eq!(w.on_disk(), "b.txt z.txt");
    w.key(CTRL, Key::Z);
    w.settle();
    assert_eq!(w.on_disk(), "a.txt b.txt");
    assert_eq!(note(&w), "Deshecho: renombrar «a.txt»");
    assert_eq!(w.selected(), "a.txt"); // it follows the item
    w.key(CTRL | SHIFT, Key::Z);
    w.settle();
    assert_eq!(w.on_disk(), "b.txt z.txt");
    assert_eq!(note(&w), "Rehecho: renombrar «a.txt»");
    // To the trash, back, and there again.
    w.click("b.txt", NONE);
    w.key(NONE, Key::Delete);
    w.settle();
    assert_eq!(w.on_disk(), "z.txt");
    w.key(CTRL, Key::Z);
    w.settle();
    assert_eq!(w.on_disk(), "b.txt z.txt");
    assert_eq!(note(&w), "Deshecho: mover a la papelera «b.txt»");
    w.key(CTRL, Key::Y);
    w.settle();
    assert_eq!(w.on_disk(), "z.txt");
    w.key(CTRL, Key::Z);
    w.settle();
    // A new folder: undoing sends it to the trash (UND-04), redoing makes it again.
    w.key(CTRL | SHIFT, Key::N);
    w.key(NONE, Key::Enter);
    assert_eq!(w.on_disk(), "Nueva carpeta b.txt z.txt");
    w.key(CTRL, Key::Z);
    w.settle();
    assert_eq!(w.on_disk(), "b.txt z.txt");
    assert_eq!(w.app().fake_bin.as_ref().map(|b| b.held.len()), Some(1));
    w.key(CTRL | SHIFT, Key::Z);
    w.settle();
    assert_eq!(w.on_disk(), "Nueva carpeta b.txt z.txt");
    // Back through what is left to undo, the folder and the rename (the
    // trash step went when the folder was made: it was only there to redo).
    for _ in 0..3 {
        w.key(CTRL, Key::Z);
        w.settle();
    }
    assert_eq!(w.on_disk(), "a.txt b.txt");
    assert!(w.app().history.undo_label(Lang::Es).is_none());
    // Doing something new leaves nothing to redo.
    assert!(w.app().history.redo_label(Lang::Es).is_some());
    w.key(CTRL | SHIFT, Key::N);
    w.key(NONE, Key::Enter);
    assert!(w.app().history.redo_label(Lang::Es).is_none());
}

#[test]
fn und_moves_and_copies_are_undone_and_redone() {
    let mut w = window("undo-jobs", 2, &["a.txt", "b.txt", "sub/"]);
    // A copy beside the original.
    w.click("a.txt", NONE);
    w.key(CTRL, Key::C);
    w.key(CTRL, Key::V);
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "a (copia).txt a.txt b.txt sub");
    w.key(CTRL, Key::Z);
    w.settle();
    assert_eq!(w.on_disk(), "a.txt b.txt sub");
    assert_eq!(w.app().note.as_deref(), Some("Deshecho: copiar «a.txt»"));
    w.key(CTRL | SHIFT, Key::Z);
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "a (copia).txt a.txt b.txt sub");
    assert_eq!(w.app().note.as_deref(), Some("Rehecho: copiar «a.txt»"));
    w.key(CTRL, Key::Z);
    w.settle();
    // A move into the folder.
    w.click("a.txt", NONE);
    w.click("b.txt", CTRL);
    w.key(CTRL, Key::X);
    w.click("sub", NONE);
    w.key(NONE, Key::Enter);
    w.settle();
    w.key(CTRL, Key::V);
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "sub");
    assert_eq!(w.app().history.undo_label(Lang::Es).as_deref(), Some("Deshacer mover 2 elementos"));
    w.key(CTRL, Key::Z);
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "a.txt b.txt sub");
    assert_eq!(w.shown(), "");
    assert!(!w.app().undo_busy);
    w.key(CTRL | SHIFT, Key::Z);
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "sub");
    assert_eq!(w.shown(), "a.txt b.txt");
    assert_eq!(w.selected(), "a.txt b.txt");
}

#[test]
fn dnd_dragging_onto_a_folder() {
    let mut w = window("drag", 2, &["a.txt", "b.txt", "c.txt", "sub/", "otra/"]);
    // An item that is not selected goes alone: onto a folder, it moves in.
    w.drag("a.txt", "sub", NONE);
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "b.txt c.txt otra sub");
    assert!(w.dir.join("sub/a.txt").is_file());
    // The selection goes together; with Ctrl it is copied (DND-05).
    w.click("b.txt", NONE);
    w.click("c.txt", CTRL);
    w.drag("c.txt", "otra", CTRL);
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "b.txt c.txt otra sub");
    assert!(w.dir.join("otra/b.txt").is_file() && w.dir.join("otra/c.txt").is_file());
    // DND-03: onto a file, or onto itself, nothing happens.
    w.drag("b.txt", "c.txt", NONE);
    w.drag("sub", "sub", NONE);
    assert!(w.app().jobs.is_empty() && w.app().dragging.is_none());
    assert_eq!(w.on_disk(), "b.txt c.txt otra sub");
    // A folder into another; and it is undone like any other move.
    w.drag("otra", "sub", NONE);
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "b.txt c.txt sub");
    w.key(CTRL, Key::Z);
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "b.txt c.txt otra sub");
    // Esc on the way leaves it where it was.
    let a = w.h.get_by_label("b.txt").rect().center();
    let b = w.h.get_by_label("sub").rect().center();
    w.h.hover_at(a);
    w.h.step();
    w.h.drag_at(a);
    w.h.step();
    w.h.hover_at(b);
    w.h.step();
    w.h.step();
    assert_eq!(w.app().dragging.as_ref().map(Vec::len), Some(1));
    w.h.key_press(Key::Escape);
    w.h.step();
    w.h.drop_at(b);
    w.h.step();
    w.h.step();
    assert!(w.app().jobs.is_empty());
    assert_eq!(w.on_disk(), "b.txt c.txt otra sub");
}

#[test]
fn dnd_04_files_dropped_by_another_program() {
    let mut w = window("foreign", 2, &["a.txt", "sub/"]);
    let outside = w.dir.parent().unwrap().join("fuera");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("llega.txt"), b"de fuera").unwrap();
    #[derive(Debug)]
    struct File(PathBuf);
    impl egui::DroppedFile for File {
        fn path(&self) -> &Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }
    let dropped = |path: PathBuf| -> Arc<dyn egui::DroppedFile + Send + Sync> { Arc::new(File(path)) };
    // Let go over the empty part of the view: into the folder shown. On
    // the same disk it moves (DND-05).
    w.h.input_mut().dropped_files = vec![dropped(outside.join("llega.txt")), dropped(w.dir.join("a.txt"))];
    w.h.step();
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "a.txt llega.txt sub");
    assert!(!outside.join("llega.txt").exists());
    assert_eq!(w.selected(), "llega.txt");
    // And it can be undone, back to where it came from.
    w.key(CTRL, Key::Z);
    w.until_jobs_end();
    assert!(outside.join("llega.txt").is_file());
    assert_eq!(w.on_disk(), "a.txt sub");
}

#[cfg(unix)]
#[test]
fn ops_32_links_from_the_menu_and_by_dragging() {
    let mut w = window("links", 2, &["a.txt", "sub/"]);
    w.h.get_by_label("a.txt").click_secondary();
    w.h.step();
    w.h.step();
    w.button("Crear enlace");
    w.settle();
    assert_eq!(w.on_disk(), "a (copia).txt a.txt sub");
    assert_eq!(std::fs::read_link(w.dir.join("a (copia).txt")).unwrap(), w.dir.join("a.txt"));
    assert_eq!(w.selected(), "a (copia).txt");
    // Undone: the link goes, the file stays.
    w.key(CTRL, Key::Z);
    w.settle();
    assert_eq!(w.on_disk(), "a.txt sub");
    assert_eq!(w.app().note.as_deref(), Some("Deshecho: crear enlace a «a (copia).txt»"));
    // Dragged with Ctrl+Shift onto a folder (DND-05).
    w.drag("a.txt", "sub", CTRL | SHIFT);
    w.settle();
    assert_eq!(w.on_disk(), "a.txt sub");
    assert_eq!(std::fs::read_link(w.dir.join("sub/a.txt")).unwrap(), w.dir.join("a.txt"));
    // «Pegar dentro» of the folder's menu.
    w.click("a.txt", NONE);
    w.key(CTRL, Key::C);
    std::fs::remove_file(w.dir.join("sub/a.txt")).unwrap();
    w.h.get_by_label("sub").click_secondary();
    w.h.step();
    w.h.step();
    w.button("Pegar dentro");
    w.until_jobs_end();
    assert_eq!(std::fs::read(w.dir.join("sub/a.txt")).unwrap(), b"hola");
    assert_eq!(w.on_disk(), "a.txt sub");
}

#[test]
fn ops_08_what_went_wrong_is_told() {
    let mut w = window("problems", 2, &["a.txt", "sub/"]);
    w.click("a.txt", NONE);
    w.key(CTRL, Key::C);
    std::fs::remove_file(w.dir.join("a.txt")).unwrap(); // gone before it is pasted
    w.click("sub", NONE);
    w.key(NONE, Key::Enter);
    w.settle();
    w.key(CTRL, Key::V);
    w.until_jobs_end();
    assert_eq!(w.app().problems, [format!("«{}» ya no existe.", w.dir.join("a.txt").display())]);
}
