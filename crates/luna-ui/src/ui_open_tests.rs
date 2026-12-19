//! Window tests of `ui_open.rs`: opening with applications made up in a
//! folder of the test (never the system's), programs, Properties, and
//! «Mover a» / «Copiar a». Nothing is ever started: what would be is in
//! `State::launched`.

use super::super::window_tests::{window, Window};
use super::*;
use egui::Modifiers;
use egui_kittest::kittest::Queryable as _;
use std::ffi::OsString;

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;

/// A folder of applications beside the window's: «Editor» opens text and
/// is its default; «Visor» opens text and Markdown, one file at a time.
fn xdg(w: &Window) -> XdgEnv {
    let base = w.dir.parent().unwrap().join("xdg");
    let apps = base.join("data/applications");
    std::fs::create_dir_all(&apps).unwrap();
    std::fs::create_dir_all(base.join("config")).unwrap();
    std::fs::write(
        apps.join("editor.desktop"),
        "[Desktop Entry]\nType=Application\nName=Editor\nComment=Edita texto\nExec=editor --new %F\nMimeType=text/plain;\n",
    )
    .unwrap();
    std::fs::write(
        apps.join("visor.desktop"),
        "[Desktop Entry]\nType=Application\nName=Visor\nExec=visor %f\nMimeType=text/plain;text/markdown;\n",
    )
    .unwrap();
    std::fs::write(base.join("config/mimeapps.list"), "[Default Applications]\ntext/plain=editor.desktop;\n").unwrap();
    XdgEnv {
        home: base.clone(),
        data_home: Some(base.join("data")),
        // Nothing of the system's own folders.
        data_dirs: Some(base.join("none").into_os_string()),
        config_home: Some(base.join("config")),
        config_dirs: Some(base.join("none").into_os_string()),
        current_desktop: None,
        path: None,
        flatpak_system: None,
    }
}

/// The window with those applications.
fn with_apps(test: &str, items: &[&str]) -> (Window, XdgEnv) {
    let mut w = window(test, 2, items);
    let env = xdg(&w);
    let app = w.app_mut();
    app.ui_open.apps = Some(Apps::load(&env, "es"));
    app.ui_open.env = Some(env.clone());
    (w, env)
}

fn argv(v: &[&str]) -> Vec<OsString> {
    v.iter().map(OsString::from).collect()
}

fn launched(w: &Window) -> Vec<Launch> {
    w.app().ui_open.launched.clone()
}

/// Opens the menu of `item`.
fn menu(w: &mut Window, item: &str) {
    w.h.get_by_label(item).click_secondary();
    w.h.step();
    w.h.step();
}

/// Opens `item` alone, as Intro does.
/// A row of a menu: what it asks for is there two frames later.
fn pick(w: &mut Window, label: &str) {
    w.button(label);
    w.h.step();
    w.h.step();
}

fn double_click(w: &mut Window, item: &str) {
    w.click(item, NONE);
    w.key(NONE, Key::Enter);
}

#[test]
fn app_10_the_default_application_and_its_files_together() {
    let (mut w, env) = with_apps("open-default", &["a.txt", "b.txt", "c.md", "d.bin"]);
    let at = |n: &str| w.dir.join(n).into_os_string();
    let (a, b, md) = (at("a.txt"), at("b.txt"), at("c.md"));
    // Two text files: one start of the default with both (`%F`).
    w.click("a.txt", NONE);
    w.click("b.txt", CTRL);
    w.key(NONE, Key::Enter);
    let mut want = argv(&["editor", "--new"]);
    want.extend([a, b]);
    assert_eq!(
        launched(&w),
        [Launch {
            argv: want,
            dir: env.home.clone()
        }]
    );
    // APP-05: Markdown has no default of its own; that of what it is a
    // kind of (text) comes before the one that declares Markdown.
    double_click(&mut w, "c.md");
    assert_eq!(
        launched(&w)[1],
        Launch {
            argv: vec!["editor".into(), "--new".into(), md],
            dir: env.home.clone()
        }
    );
    // Noted in Recientes.
    assert!(w.app().settings.text("recent/files").contains("c.md"));
    // What nothing opens asks with «Abrir con…».
    double_click(&mut w, "d.bin");
    assert_eq!(launched(&w).len(), 2);
    let d = w.app().ui_open.open_with.as_ref().expect("the dialog");
    assert_eq!(d.files, [w.dir.join("d.bin")]);
    w.h.get_by_label("Elige la aplicación para abrir «d.bin»");
    w.key(NONE, Key::Escape);
    assert!(w.app().ui_open.open_with.is_none());
    assert_eq!(launched(&w).len(), 2);
}

#[test]
fn mnu_30_open_with_lists_the_recommended() {
    let (mut w, env) = with_apps("open-with-menu", &["a.txt", "sub/"]);
    menu(&mut w, "a.txt");
    // MNU-10: the default by name, in the place of «Abrir».
    w.h.get_by_label("Abrir con Editor");
    w.button("Abrir con");
    w.h.get_by_label("Editor  (predeterminada)");
    w.h.get_by_label("Otra aplicación…");
    w.button("Visor");
    let a = w.dir.join("a.txt").into_os_string();
    assert_eq!(
        launched(&w),
        [Launch {
            argv: vec!["visor".into(), a],
            dir: env.home
        }]
    );
    // A folder has «Abrir» and «Abrir terminal aquí», and no «Abrir con».
    menu(&mut w, "sub");
    w.h.get_by_label("Abrir");
    assert!(w.h.query_by_label("Abrir con").is_none());
    w.button("Abrir terminal aquí");
    assert_eq!(
        launched(&w)[1],
        Launch {
            argv: argv(&["xdg-terminal-exec"]),
            dir: w.dir.join("sub")
        }
    );
}

#[test]
fn app_20_other_application_used_always() {
    let (mut w, env) = with_apps("open-with-dialog", &["a.txt"]);
    menu(&mut w, "a.txt");
    w.button("Abrir con");
    pick(&mut w, "Otra aplicación…");
    // The recommended first; the first is chosen to begin with.
    assert_eq!(w.app().ui_open.open_with.as_ref().unwrap().chosen.as_deref(), Some("editor.desktop"));
    w.h.get_by_label("Recomendadas");
    w.button("Visor");
    w.button("Usar siempre para «documento de texto sin formato»");
    w.button("Abrir");
    assert!(w.app().ui_open.open_with.is_none());
    let a = w.dir.join("a.txt").into_os_string();
    assert_eq!(
        launched(&w),
        [Launch {
            argv: vec!["visor".into(), a],
            dir: env.home.clone()
        }]
    );
    // APP-06: written in the user's file of the test, before what was there.
    let list = std::fs::read_to_string(env.user_mimeapps()).unwrap();
    assert!(list.contains("text/plain=visor.desktop;editor.desktop;"), "{list}");
    // And from now on it is the default.
    w.click("a.txt", NONE);
    w.key(NONE, Key::Enter);
    assert_eq!(launched(&w)[1].argv[0], "visor");
    // The search box leaves only what matches; Intro opens.
    menu(&mut w, "a.txt");
    w.button("Abrir con");
    pick(&mut w, "Otra aplicación…");
    w.type_text("edi");
    w.h.step();
    assert!(w.h.query_by_label("Visor  (predeterminada)").is_none());
    w.h.get_by_label("Editor");
    w.key(NONE, Key::Enter);
    assert_eq!(launched(&w)[2].argv[0], "editor");
}

#[cfg(unix)]
#[test]
fn pan_23_programs_ask_what_to_do() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut w = window("programs", 2, &["prog.sh", "notes.txt"]);
    let prog = w.dir.join("prog.sh");
    std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
    w.key(NONE, Key::F5);
    w.settle();
    // «Ejecutar»: the file itself in its folder, no arguments.
    double_click(&mut w, "prog.sh");
    w.h.get_by_label("«prog.sh» es un programa. ¿Qué quieres hacer?");
    w.button("Ejecutar");
    assert_eq!(
        launched(&w),
        [Launch {
            argv: vec![prog.clone().into()],
            dir: w.dir.clone()
        }]
    );
    // «Ejecutar en terminal»: the terminal's command, then the file.
    double_click(&mut w, "prog.sh");
    w.button("Ejecutar en terminal");
    assert_eq!(launched(&w)[1].argv, [OsString::from("xdg-terminal-exec"), prog.clone().into()]);
    // «Abrir»: as any file (here, with no list of applications, the system's way).
    double_click(&mut w, "prog.sh");
    w.button("Abrir");
    assert_eq!(w.app().opened, std::slice::from_ref(&prog));
    // «Cancelar», and Esc: nothing.
    double_click(&mut w, "prog.sh");
    w.button("Cancelar");
    double_click(&mut w, "prog.sh");
    w.key(NONE, Key::Escape);
    assert!(w.app().ui_open.programs.is_empty());
    assert_eq!((launched(&w).len(), w.app().opened.len()), (2, 1));
    // `behavior/executableText`: 2 runs, 1 opens, without asking.
    w.app_mut().settings.set("behavior/executableText", 2);
    double_click(&mut w, "prog.sh");
    assert_eq!(launched(&w).len(), 3);
    w.app_mut().settings.set("behavior/executableText", 1);
    double_click(&mut w, "prog.sh");
    assert_eq!(w.app().opened.len(), 2);
    assert!(w.app().ui_open.programs.is_empty());
    // A file that cannot run is never asked about.
    double_click(&mut w, "notes.txt");
    assert!(w.app().ui_open.programs.is_empty());
    assert_eq!(w.app().opened.last(), Some(&w.dir.join("notes.txt")));
}

#[test]
fn app_13_a_terminal_here() {
    let mut w = window("terminal", 2, &["a.txt"]);
    w.key(Modifiers::SHIFT, Key::F4);
    assert_eq!(
        launched(&w),
        [Launch {
            argv: argv(&["xdg-terminal-exec"]),
            dir: w.dir.clone()
        }]
    );
    // The terminal of the settings, from the menu of the folder.
    w.app_mut().settings.set("terminal/command", "foot -D .");
    let empty = w.h.get_by_label("a.txt").rect().center() + vec2(0.0, 200.0);
    w.h.hover_at(empty);
    w.h.event(egui::Event::PointerButton {
        pos: empty,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: NONE,
    });
    w.h.event(egui::Event::PointerButton {
        pos: empty,
        button: egui::PointerButton::Secondary,
        pressed: false,
        modifiers: NONE,
    });
    w.h.step();
    w.h.step();
    w.button("Abrir terminal aquí");
    assert_eq!(launched(&w)[1].argv, argv(&["foot", "-D", "."]));
    assert_eq!(launched(&w)[1].dir, w.dir);
}

fn props(w: &Window) -> &props::Props {
    w.app().ui_open.props.last().expect("a Properties window")
}

fn general(w: &Window) -> Vec<(String, String)> {
    let p = props(w);
    w.app().ui_open_general_rows(p).into_iter().map(|r| (r.0, r.1)).collect()
}

fn row(w: &Window, label: &str) -> String {
    let rows = general(w);
    rows.iter()
        .find(|r| r.0 == label)
        .map(|r| r.1.clone())
        .unwrap_or_else(|| panic!("no {label} in {rows:?}"))
}

fn sized(w: &mut Window) {
    w.until("the size", |a| a.ui_open.props.last().is_some_and(|p| p.size.is_some()));
}

#[test]
fn pro_07_properties_say_what_the_file_is() {
    let mut w = window("properties", 2, &["a.txt", "sub/b.txt", "sub/c/d.txt"]);
    w.click("a.txt", NONE);
    w.key(Modifiers::ALT, Key::Enter);
    sized(&mut w);
    w.h.get_by_label("Propiedades de «a.txt»");
    assert_eq!(row(&w, "Tamaño:"), "4 B  (4 bytes)");
    assert_eq!(row(&w, "Ubicación:"), w.dir.to_string_lossy());
    let mtime = Entry::read(&w.dir.join("a.txt")).mtime;
    assert_eq!(row(&w, "Modificado:"), format::date_long(mtime, Lang::Es));
    assert_eq!(props(&w).first.display_name(), "a.txt");
    w.button("Cerrar");
    assert!(w.app().ui_open.props.is_empty());
    // With nothing selected, the folder: what is inside, the folder not counted.
    w.click("sub", NONE);
    w.key(NONE, Key::Enter);
    w.settle();
    w.key(Modifiers::ALT, Key::Enter);
    sized(&mut w);
    w.h.get_by_label("Propiedades de «sub»");
    assert_eq!(row(&w, "Tamaño:"), "8 B  (8 bytes)\n2 archivos, 1 carpetas");
    // Several: how many, and the folders count.
    w.key(CTRL, Key::A);
    w.key(Modifiers::ALT, Key::Enter);
    sized(&mut w);
    w.h.get_by_label("Propiedades de 2 elementos");
    assert_eq!(row(&w, "Tamaño:"), "8 B  (8 bytes)\n2 archivos, 1 carpetas");
    assert!(general(&w).iter().all(|r| r.0 != "Ubicación:"));
    assert_eq!(w.app().ui_open.props.len(), 2); // not modal: both are there
}

/// Clicks the text field showing `value` and presses Intro in it.
fn enter_in_field(w: &mut Window, value: &str) {
    let at = w.h.query_all_by_value(value).next().expect("the field").rect().center();
    for pressed in [true, false] {
        w.h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: NONE,
        });
    }
    w.h.step();
    w.key(NONE, Key::Enter);
}

#[cfg(unix)]
#[test]
fn pro_11_changing_permissions_changes_the_file() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut w = window("permissions", 2, &["a.txt"]);
    let file = w.dir.join("a.txt");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
    let mode = |file: &Path| std::fs::metadata(file).unwrap().permissions().mode() & 0o7777;
    menu(&mut w, "a.txt");
    pick(&mut w, "Propiedades");
    w.button("Permisos");
    assert_eq!(props(&w).octal, "0640");
    // PRO-12: execution where it can be read, and the owner's.
    w.button("Permitir ejecutar el archivo como un programa");
    assert_eq!(mode(&file), 0o750);
    assert_eq!(props(&w).octal, "0750");
    w.button("Permitir ejecutar el archivo como un programa");
    assert_eq!(mode(&file), 0o640);
    w.button("Bit pegajoso (sticky): solo el dueño puede borrar");
    assert_eq!(mode(&file), 0o1640);
    // PRO-14: the octal value, given with Intro.
    w.app_mut().ui_open.props[0].octal = "604".to_string();
    w.h.step();
    enter_in_field(&mut w, "604");
    assert_eq!(mode(&file), 0o604);
    // PRO-06: the name, from its field.
    w.button("General");
    w.app_mut().ui_open.props[0].name = "b.txt".to_string();
    w.h.step();
    enter_in_field(&mut w, "b.txt");
    w.settle();
    assert_eq!(w.on_disk(), "b.txt");
    w.h.get_by_label("Propiedades de «b.txt»");
}

/// Chooses `folder` in «Elegir carpeta…» of the menu of `item`.
fn transfer(w: &mut Window, item: &str, title: &str, folder: &Path, button: &str) {
    menu(w, item);
    w.button(title);
    pick(w, "Elegir carpeta…");
    w.app_mut().ui_open.picker.as_mut().expect("the chooser").text = folder.to_string_lossy().into_owned();
    w.h.step();
    w.button(button);
}

#[test]
fn ops_61_move_to_and_copy_to_can_be_undone() {
    let mut w = window("transfer", 2, &["a.txt", "sub/"]);
    let sub = w.dir.join("sub");
    // Copy into the folder.
    transfer(&mut w, "a.txt", "Copiar a", &sub, "Copiar aquí");
    w.until_jobs_end();
    assert_eq!(std::fs::read(sub.join("a.txt")).unwrap(), b"hola");
    assert_eq!(w.on_disk(), "a.txt sub");
    assert_eq!(w.app().settings.list("transfer/recent"), [sub.to_string_lossy()]);
    w.key(CTRL, Key::Z);
    w.settle();
    assert!(!sub.join("a.txt").exists());
    // Move, now from the recent folders of the menu.
    menu(&mut w, "a.txt");
    w.button("Mover a");
    assert_eq!(w.h.query_all_by_label("sub").count(), 2, "the item and the recent folder");
    w.h.query_all_by_label("sub").last().unwrap().click();
    w.h.step();
    w.h.step();
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "sub");
    assert!(sub.join("a.txt").is_file());
    w.key(CTRL, Key::Z);
    w.until_jobs_end();
    assert_eq!(w.on_disk(), "a.txt sub");
    // A folder into itself is refused, and the chooser stays.
    transfer(&mut w, "sub", "Mover a", &sub, "Mover aquí");
    w.h.get_by_label("No se puede meter «sub» dentro de sí misma.");
    assert!(w.app().ui_open.picker.is_some());
    w.key(NONE, Key::Escape);
    assert!(w.app().ui_open.picker.is_none());
    assert_eq!(w.on_disk(), "a.txt sub");
}

#[test]
fn fill_leaves_what_it_puts_alone() {
    assert_eq!(fill("«%1» de %2", &["%2", "b"]), "«%2» de b");
    assert_eq!(fill("100%", &[]), "100%");
}

/// MNU-06, MNU-07, APP-32: Sonata and julss.disk only where they are installed.
#[test]
fn mnu_06_07_sonata_and_julss_disk_when_installed() {
    let (mut bare, _) = with_apps("sonata-sin", &["musica/uno.ogg"]);
    menu(&mut bare, "musica");
    bare.h.get_by_label("Abrir terminal aquí");
    assert!(bare.h.query_by_label("Reproducir en Sonata").is_none(), "not installed, not offered");
    assert!(bare.h.query_by_label("Ver qué ocupa espacio").is_none());

    let (mut w, mut env) = with_apps("sonata", &["musica/uno.ogg", "a.txt"]);

    // Installed now: the two programs and the plugin of Omarchy's shell.
    let bin = env.home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for program in ["sonata", "omarchy-shell"] {
        std::fs::write(bin.join(program), "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(bin.join(program), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    std::fs::create_dir_all(env.home.join("config/omarchy/plugins/julss.disk")).unwrap();
    env.path = Some(bin.into_os_string());
    w.app_mut().ui_open.env = Some(env.clone());

    let folder = w.dir.join("musica");
    menu(&mut w, "musica");
    pick(&mut w, "Reproducir en Sonata");
    menu(&mut w, "musica");
    pick(&mut w, "Ver qué ocupa espacio");
    let ask = format!("{{\"path\":\"{}\",\"view\":\"treemap\"}}", folder.display());
    assert_eq!(
        launched(&w).iter().map(|l| l.argv.clone()).collect::<Vec<_>>(),
        vec![
            argv(&["sonata", "--play", folder.to_str().unwrap()]),
            argv(&["omarchy-shell", "shell", "summon", "julss.disk", &ask]),
        ]
    );
    assert_eq!(super::json_text("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
}

/// FALLO-08: going through the octal field with several files chosen leaves
/// each one's permissions as they were.
#[cfg(unix)]
#[test]
fn fallo_08_passing_through_the_octal_field_changes_nothing() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut w = window("permissions-several", 2, &["a.txt", "b.txt"]);
    let (a, b) = (w.dir.join("a.txt"), w.dir.join("b.txt"));
    std::fs::set_permissions(&a, std::fs::Permissions::from_mode(0o640)).unwrap();
    std::fs::set_permissions(&b, std::fs::Permissions::from_mode(0o600)).unwrap();
    let mode = |file: &Path| std::fs::metadata(file).unwrap().permissions().mode() & 0o7777;
    w.key(CTRL, Key::A);
    w.key(Modifiers::ALT, Key::Enter);
    w.h.step();
    w.h.step();
    w.button("Permisos");
    let shown = props(&w).octal.clone();
    enter_in_field(&mut w, &shown);
    w.settle();
    assert_eq!((mode(&a), mode(&b)), (0o640, 0o600));
}

/// MNU-33, APP-30, APP-31: «Abrir en el escritorio», only on Hyprland.
#[test]
fn mnu_33_open_on_another_workspace() {
    // Not on Hyprland: no such row.
    let (mut w, _) = with_apps("open-workspace-none", &["a.txt"]);
    menu(&mut w, "a.txt");
    assert!(w.h.query_by_label("Abrir en el escritorio").is_none());
    let (mut w, env) = with_apps("open-workspace", &["a.txt"]);
    w.app_mut().ui_open.hyprctl = Some((
        r#"{"id": 2, "windows": 3}"#.to_string(),
        r#"[{"id": 3, "windows": 1}, {"id": 1, "windows": 4}, {"id": 2, "windows": 3}, {"id": -98, "windows": 1}]"#.to_string(),
    ));
    let w = &mut w;
    menu(w, "a.txt");
    w.button("Abrir en el escritorio");
    w.h.step();
    w.h.get_by_label("Escritorio 1  ·  4 ventanas");
    w.h.get_by_label("Escritorio 3  ·  1 ventana");
    assert!(w.h.query_by_label("Escritorio 2  ·  3 ventanas").is_none()); // the one we are on
    w.button("Escritorio nuevo (4)");
    let a = w.dir.join("a.txt");
    let line = format!("hl.dsp.exec_cmd(\"editor '--new' '{}'\", {{ workspace = \"4 silent\" }})", a.display());
    assert_eq!(
        launched(w),
        [Launch {
            argv: vec!["hyprctl".into(), "dispatch".into(), line.into()],
            dir: env.home
        }]
    );
}

#[test]
fn pro_07_in_the_trash_the_original_location() {
    let mut w = window("properties-trash", 2, &["a.txt", "b.txt"]);
    w.click("b.txt", NONE);
    w.key(NONE, Key::Delete);
    w.settle();
    w.click("Papelera", NONE);
    w.settle();
    assert_eq!(w.shown(), "b.txt");
    w.click("b.txt", NONE);
    w.key(Modifiers::ALT, Key::Enter);
    sized(&mut w);
    assert_eq!(row(&w, "Ubicación original:"), w.dir.join("b.txt").to_string_lossy());
    // Outside the trash there is no such row.
    w.button("Cerrar");
    w.key(Modifiers::ALT, Key::ArrowLeft);
    w.settle();
    w.click("a.txt", NONE);
    w.key(Modifiers::ALT, Key::Enter);
    sized(&mut w);
    assert!(general(&w).iter().all(|r| r.0 != "Ubicación original:"));
}
