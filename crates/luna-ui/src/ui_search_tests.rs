//! Window tests of ui_search.rs: the search, Ctrl+P, duplicates, batch
//! rename, typing in the view and the scroll kept per folder. Nothing here
//! starts a real program: `rg` is a script of the test or a path with
//! nothing there, zoxide is never run, and the trash is the tests' own.

use super::super::window_tests::{window, Window, CTRL, NONE};
use super::*;
use egui_kittest::kittest::Queryable as _;

/// Until the search of the active panel is over.
fn until_found(w: &mut Window) {
    w.until("the search", |a| a.search.results.is_some() && a.search.outcome.is_some());
}

fn base(w: &Window) -> PathBuf {
    w.dir.parent().unwrap().to_owned()
}

fn age(path: &Path, days: u64) {
    let when = std::time::SystemTime::now() - Duration::from_secs(days * 24 * 3600);
    std::fs::File::options().write(true).open(path).unwrap().set_modified(when).unwrap();
}

#[test]
fn srch_02_06_typing_searches_below_and_esc_brings_the_folder_back() {
    let mut w = window(
        "srch-name",
        3,
        &["a.txt", "otro.txt", "sub/nota-uno.txt", "sub/hondo/Nóta-dos.md", "sub/hondo/x.txt"],
    );
    assert_eq!(w.shown(), "sub a.txt otro.txt");
    // Ctrl+F; without «Subcarpetas» the text filters the folder at once.
    w.key(CTRL, Key::F);
    assert!(w.app().filter_open);
    w.type_text("otro");
    assert_eq!(w.shown(), "otro.txt");
    // PAN-69: ↓ goes to the view and selects the first item.
    w.key(NONE, Key::ArrowDown);
    assert_eq!(w.selected(), "otro.txt");
    w.key(NONE, Key::Escape);
    assert!(!w.app().filter_open);
    assert_eq!(w.shown(), "sub a.txt otro.txt");

    // With «Subcarpetas», what is typed is looked for below, 350 ms after
    // the last key; capitals and accents do not count (SRCH-10, 11).
    w.key(CTRL, Key::F);
    w.button("Subcarpetas");
    assert!(w.app().search.subfolders);
    w.type_text("nota");
    assert!(w.app().search.results.is_none(), "it waits for the typing to stop");
    until_found(&mut w);
    assert_eq!(w.shown(), "Nóta-dos.md nota-uno.txt");
    assert_eq!(w.app().status_text(), "2 resultados");
    // PAN-70: the «Tipo» column is «Ubicación», with the place of each.
    let places: Vec<String> = w.app().shown.iter().map(|e| w.app().cell_text(Col::Type, e)).collect();
    assert_eq!(places, ["./sub/hondo", "./sub"]);
    let _ = w.h.get_by_label("Ubicación");
    // A result opens as an item of a folder would (here, recorded).
    w.click("nota-uno.txt", NONE);
    w.key(NONE, Key::Enter);
    assert_eq!(w.app().opened, [w.dir.join("sub/nota-uno.txt")]);

    // Esc: the folder again, the search gone.
    w.key(NONE, Key::Escape);
    assert!(w.app().search.results.is_none() && !w.app().filter_open);
    assert_eq!(w.shown(), "sub a.txt otro.txt");
}

#[test]
fn srch_03_enter_searches_at_once_and_the_place_of_a_result_opens() {
    let mut w = window("srch-enter", 2, &["a.txt", "sub/x.md", "sub/y.txt"]);
    w.key(CTRL, Key::F);
    w.type_text("m");
    // One letter is too little to search while typing, but Intro searches.
    w.key(NONE, Key::Enter);
    until_found(&mut w);
    assert!(w.app().search.subfolders);
    assert_eq!(w.shown(), "x.md");
    // MNU-18: its folder, with it selected.
    let x = w.dir.join("sub/x.md");
    w.app_mut().acts.push(super::super::Act::UiSearch(Act::Reveal(x)));
    w.settle();
    assert_eq!(w.app().path, w.dir.join("sub"));
    assert!(w.app().search.results.is_none() && !w.app().filter_open);
    assert_eq!(w.selected(), "x.md");
}

#[test]
fn mod_47_48_the_limits_hide_items_and_results() {
    let mut w = window("srch-limits", 2, &["dir/", "dir/viejo.txt", "nuevo.txt", "viejo.txt"]);
    std::fs::write(w.dir.join("grande.bin"), vec![0u8; 1024 * 1024 + 1]).unwrap();
    age(&w.dir.join("viejo.txt"), 40);
    age(&w.dir.join("dir/viejo.txt"), 40);
    w.key(NONE, Key::F5);
    w.settle();
    assert_eq!(w.shown(), "dir grande.bin nuevo.txt viejo.txt");
    w.key(CTRL, Key::F);
    // MOD-48: «Más de 1 MB» leaves the big file, and no folder.
    w.button("Filtros");
    w.button("Más de 1 MB");
    assert_eq!(w.shown(), "grande.bin");
    w.button("Filtros: > 1 MB");
    w.button("Cualquier tamaño");
    assert_eq!(w.shown(), "dir grande.bin nuevo.txt viejo.txt");
    // A search, and a date limit over its results (MOD-49).
    w.type_text("txt");
    w.key(NONE, Key::Enter);
    until_found(&mut w);
    assert_eq!(w.shown(), "nuevo.txt viejo.txt viejo.txt");
    w.button("Filtros");
    w.button("Últimos 7 días");
    assert_eq!(w.shown(), "nuevo.txt");
    // Closing the bar takes the limits away too (SRCH-04).
    w.key(NONE, Key::Escape);
    assert!(w.app().search.limits.is_any());
    assert_eq!(w.shown(), "dir grande.bin nuevo.txt viejo.txt");
}

#[cfg(unix)]
#[test]
fn srch_18_inside_files_with_rg() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut w = window("srch-rg", 2, &["a.txt", "recetas/pan.txt", "recetas/otra.txt"]);
    // A stand-in for rg: it says that the file with the text is pan.txt,
    // and keeps what it was asked.
    let script = base(&w).join("rg");
    let asked = base(&w).join("asked");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho \"$@\" > '{}'\nfor last; do :; done\nprintf '%s\\0' \"$last/recetas/pan.txt\"\n",
            asked.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    w.app_mut().ui_search.rg = Some(script);
    w.key(CTRL, Key::F);
    w.button("Contenido");
    // «Contenido» brings «Subcarpetas» with it (SRCH-03).
    assert!(w.app().search.contents && w.app().search.subfolders);
    w.type_text("harina");
    until_found(&mut w);
    assert_eq!(w.shown(), "pan.txt");
    let asked = std::fs::read_to_string(asked).unwrap();
    assert!(asked.contains("--fixed-strings") && asked.contains("-- harina"), "{asked}");
}

#[test]
fn srch_18_without_rg_it_says_so() {
    let mut w = window("srch-no-rg", 2, &["a.txt"]);
    let nowhere = base(&w).join("no-hay-rg");
    w.app_mut().ui_search.rg = Some(nowhere);
    w.key(CTRL, Key::F);
    w.button("Contenido");
    w.type_text("harina");
    until_found(&mut w);
    let says = "Para buscar dentro de los archivos hace falta ripgrep (rg).";
    assert_eq!(w.app().status_text(), says);
    assert_eq!(w.app().central_message().as_deref(), Some(says));
}

#[test]
fn jmp_01_06_ctrl_p_ranks_and_goes_and_visits_are_told() {
    let mut w = window("jump", 2, &["a.txt", "sub/"]);
    let base = base(&w);
    let luna = base.join("proyectos/luna");
    let lunar = base.join("proyectos/lunares");
    std::fs::create_dir_all(&luna).unwrap();
    std::fs::create_dir_all(&lunar).unwrap();
    {
        let app = w.app_mut();
        app.home = Some(base.clone());
        app.bookmarks = vec![luna_platform::Bookmark {
            label: "luna".into(),
            path: luna.clone(),
        }];
        // zoxide knows `lunares` better; but `luna` is called just so.
        app.ui_search.fake_zoxide = Some(format!("  9.0 {}\n", lunar.display()));
    }
    w.key(CTRL, Key::P);
    w.until("the places", |a| a.ui_search.jump.as_ref().is_some_and(|j| j.gathered()));
    w.type_text("luna");
    let ranked = w.app().ui_search.jump.as_ref().unwrap().ranked();
    assert_eq!(ranked.first(), Some(&luna));
    assert_eq!(ranked.get(1), Some(&lunar));
    let _ = w.h.get_by_label("~/proyectos/luna");
    let _ = w.h.get_by_label("Carpetas frecuentes de zoxide y tus marcadores  ·  Intro abre  ·  Esc cierra");
    // ↑ at the top stays there (no going round); Intro goes.
    w.key(NONE, Key::ArrowUp);
    w.key(NONE, Key::Enter);
    w.settle();
    assert!(w.app().ui_search.jump.is_none());
    assert_eq!(w.app().path, luna);
    // JMP-06: once the user stays, zoxide is told (here, recorded).
    w.until("the visit", |a| a.ui_search.told_zoxide.contains(&luna));
    // Esc closes it, going nowhere.
    w.key(CTRL, Key::P);
    w.key(NONE, Key::Escape);
    assert!(w.app().ui_search.jump.is_none());
    assert_eq!(w.app().path, luna);
}

#[test]
fn dup_04_07_finding_ticking_and_trashing_copies() {
    let mut w = window("dupes", 2, &["a/", "b/"]);
    let data = vec![7u8; 4096];
    std::fs::write(w.dir.join("a/uno.bin"), &data).unwrap();
    std::fs::write(w.dir.join("b/dos.bin"), &data).unwrap();
    std::fs::write(w.dir.join("otro.bin"), vec![8u8; 4096]).unwrap();
    age(&w.dir.join("a/uno.bin"), 3);
    let dir = w.dir.clone();
    w.app_mut().acts.push(super::super::Act::UiSearch(Act::Dupes(dir)));
    w.until("the duplicates", |a| a.ui_search.dupes.as_ref().is_some_and(|d| d.groups().is_some()));
    let size = |n: u64| format::size(n, false, Lang::Es);
    let _ =
        w.h.get_by_label(&format!("1 grupos de archivos iguales; quitando las copias se liberarían {}.", size(4096)));
    // DUP-05: all but the oldest are ticked.
    let marked = |w: &Window| w.app().ui_search.dupes.as_ref().unwrap().marked();
    assert_eq!(marked(&w), [w.dir.join("b/dos.bin")]);
    // DUP-06: with every copy of a group ticked, nothing goes.
    w.click("a/uno.bin", NONE);
    assert_eq!(marked(&w).len(), 2);
    w.button(&format!("Mover 2 a la papelera ({})", size(8192)));
    assert!(w.dir.join("a/uno.bin").exists() && w.dir.join("b/dos.bin").exists());
    w.button("Marcar todos menos el más antiguo");
    w.button(&format!("Mover 1 a la papelera ({})", size(4096)));
    w.settle();
    assert!(!w.dir.join("b/dos.bin").exists() && w.dir.join("a/uno.bin").exists());
    let _ = w.h.get_by_label("1 archivo(s) movidos a la papelera");
    assert!(w.app().ui_search.dupes.as_ref().unwrap().groups().unwrap().is_empty());
    w.button("Cerrar");
    assert!(w.app().ui_search.dupes.is_none());
    // One step that can be undone (DUP-07).
    w.key(CTRL, Key::Z);
    w.settle();
    assert!(w.dir.join("b/dos.bin").exists());
}

#[test]
fn ren_01_10_batch_rename_previews_refuses_applies_and_undoes() {
    let mut w = window("batch", 2, &["a.txt", "b.txt", "c.txt"]);
    w.click("a.txt", NONE);
    w.click("b.txt", CTRL);
    w.key(NONE, Key::F2);
    assert!(w.app().ui_search.batch.is_some());
    let _ = w.h.get_by_label("Renombrar 2 elementos");
    // The focus starts in «Buscar:».
    w.type_text("a");
    assert_eq!(w.app().ui_search.batch.as_ref().unwrap().find, "a");
    w.app_mut().ui_search.batch.as_mut().unwrap().replace = "b".into();
    w.h.step();
    let ready = |w: &mut Window| {
        let app = w.app_mut();
        let names = &app.names;
        app.ui_search.batch.as_mut().unwrap().preview(names).ready()
    };
    // a.txt → b.txt clashes with b.txt (REN-07): nothing to press.
    assert!(!ready(&mut w));
    w.button("Renombrar");
    assert_eq!(w.on_disk(), "a.txt b.txt c.txt");
    // The template numbers them (REN-04).
    w.button("Plantilla y numeración");
    assert!(ready(&mut w));
    let _ = w.h.get_by_label("Foto 1.txt");
    w.button("Renombrar");
    w.settle();
    assert!(w.app().ui_search.batch.is_none());
    assert_eq!(w.on_disk(), "Foto 1.txt Foto 2.txt c.txt");
    assert_eq!(w.selected(), "Foto 1.txt Foto 2.txt");
    // REN-10: one undo step for all.
    w.key(CTRL, Key::Z);
    w.settle();
    assert_eq!(w.on_disk(), "a.txt b.txt c.txt");
    // One item: F2 is still the name edited in its place.
    w.click("c.txt", NONE);
    w.key(NONE, Key::F2);
    assert!(w.app().ui_search.batch.is_none() && w.app().renaming.is_some());
}

/// FALLO 16: a batch that swapped two names is undone and redone (Luna
/// 1.5.1 stopped at «Ya existe»).
#[test]
fn ren_09_undoing_a_swap_of_names() {
    let mut w = window("batch-swap", 2, &["a.txt", "b.txt", "c.txt"]);
    let (a, b, c) = (w.dir.join("a.txt"), w.dir.join("b.txt"), w.dir.join("c.txt"));
    std::fs::write(&a, "A").unwrap();
    std::fs::write(&b, "B").unwrap();
    std::fs::write(&c, "C").unwrap();
    let read = |p: &std::path::Path| std::fs::read_to_string(p).unwrap();
    // a → b, b → c, c → a: a ring, made as the batch window makes it.
    let applied = luna_core::batch::rename_all(&[(a.clone(), b.clone()), (b.clone(), c.clone()), (c.clone(), a.clone())]);
    assert_eq!(applied.renamed.len(), 3);
    w.app_mut().history.record(Step::Rename(applied.renamed));
    assert_eq!((read(&a), read(&b), read(&c)), ("C".into(), "A".into(), "B".into()));
    w.key(CTRL, Key::Z);
    w.settle();
    assert_eq!((read(&a), read(&b), read(&c)), ("A".into(), "B".into(), "C".into()));
    assert!(
        w.app().problems.is_empty() && w.app().note.as_deref().is_none_or(|n| !n.contains("Ya existe")),
        "{:?}",
        w.app().note
    );
    w.key(CTRL | egui::Modifiers::SHIFT, Key::Z);
    w.settle();
    assert_eq!((read(&a), read(&b), read(&c)), ("C".into(), "A".into(), "B".into()));
    assert_eq!(w.on_disk(), "a.txt b.txt c.txt", "no temporary names left");
}

#[test]
fn pan_61_typing_in_the_view() {
    let mut w = window("typing", 2, &["a.txt", "banana.txt", "berro.txt"]);
    // typeToSearch (the default): the filter opens with the letter.
    w.type_text("b");
    assert!(w.app().filter_open);
    assert_eq!(w.app().filter_text, "b");
    assert_eq!(w.shown(), "banana.txt berro.txt");
    w.key(NONE, Key::Escape);
    assert_eq!(w.shown(), "a.txt banana.txt berro.txt");
    // Without it, the letters jump to the name.
    w.app_mut().settings.set("behavior/typeToSearch", false);
    w.type_text("be");
    assert!(!w.app().filter_open);
    assert_eq!(w.selected(), "berro.txt");
    std::thread::sleep(TYPE_RESET + Duration::from_millis(50));
    w.type_text("a");
    assert_eq!(w.selected(), "a.txt");
}

/// «Desplazamiento», in the list (it scrolls down) and in the compact view
/// (it scrolls sideways).
#[test]
fn scroll_kept_per_folder_going_back() {
    for mode in [2, 1, 5] {
        let names: Vec<String> = (0..600).map(|i| format!("f{i:03}.txt")).chain(["sub/s.txt".to_string()]).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut w = window(&format!("scroll{mode}"), mode, &refs);
        w.key(NONE, Key::End);
        w.h.step();
        let dir = w.dir.clone();
        let offset = |w: &Window| w.app().ui_search.offsets.get(&dir).copied();
        w.h.step();
        w.h.step();
        let before = offset(&w).unwrap_or(0.0);
        assert!(before > 100.0, "view {mode}: {before}");
        let ctx = w.h.ctx.clone();
        w.app_mut().go(&ctx, dir.join("sub"));
        w.settle();
        w.h.step();
        // The view of the short folder is at the top, as a new one starts.
        assert_eq!(w.app().ui_search.offsets.get(&dir.join("sub")).copied(), Some(0.0));
        w.key(egui::Modifiers::ALT, Key::ArrowLeft);
        w.settle();
        w.h.step();
        assert_eq!(w.app().path, dir);
        let after = offset(&w).unwrap_or(0.0);
        assert!((after - before).abs() < 1.0, "{before} → {after}");
        // A folder entered anew starts at the top.
        w.app_mut().go(&ctx, dir.join("sub"));
        w.settle();
        w.app_mut().go(&ctx, dir.clone());
        w.settle();
        w.h.step();
        assert_eq!(offset(&w), Some(0.0));
    }
}

#[test]
fn i18n_texts_of_the_search_in_english() {
    assert_eq!(tr(Lang::En, "Subcarpetas"), "Subfolders");
    assert_eq!(tr(Lang::En, "Renombrar %1 elementos"), "Rename %1 items");
}
