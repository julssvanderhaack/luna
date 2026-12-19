//! The settings window and the shortcuts, driven with no screen.

use super::super::window_tests::window;
use super::super::*;
use super::PAGE_TOOLBAR;
use egui::Modifiers;
use egui_kittest::kittest::Queryable;
use luna_core::setkeys;

const NONE: Modifiers = Modifiers::NONE;

#[test]
fn set_10_11_the_window_its_pages_and_esc() {
    let mut w = window("ajustes", 2, &["a.txt"]);
    w.key(Modifiers::COMMAND, Key::Comma);
    w.h.get_by_label("Ajustes");
    w.h.get_by_label("Vista predeterminada:");
    for page in ["Apariencia", "Barra superior", "Barra lateral", "Comportamiento", "Miniaturas", "Terminal"] {
        w.h.get_by_label(page);
    }
    w.button("Comportamiento");
    w.h.get_by_label("Abrir con un solo clic");
    // Esc closes it, and nothing else.
    w.key(NONE, Key::Escape);
    assert!(w.h.query_by_label("Abrir con un solo clic").is_none());
    assert_eq!(w.shown(), "a.txt");
}

#[test]
fn set_02_03_a_change_is_applied_at_once_and_saved_in_a_moment() {
    let mut w = window("ajustes-guardar", 2, &["b.txt", "a.txt", ".oculto"]);
    w.key(Modifiers::COMMAND, Key::Comma);
    assert_eq!(w.shown(), "a.txt b.txt");
    w.button("Mostrar archivos ocultos");
    // At once in the window…
    assert_eq!(w.shown(), ".oculto a.txt b.txt");
    w.button("Orden descendente");
    assert_eq!(w.shown(), "b.txt a.txt .oculto");
    // …and in the file half a second later, with every key (SET-03).
    let file = w.app().settings_file.clone().unwrap();
    w.until("the settings to be saved", |_| Ini::load(&file).bool("view/showHidden", false));
    let saved = Ini::load(&file);
    assert!(saved.bool("view/sortDescending", false));
    for (key, _) in setkeys::KEYS {
        assert!(saved.get(key).is_some(), "{key}");
    }
    assert_eq!(saved.get("toolbar/logoFirst"), Some("true"));
}

#[test]
fn set_13_the_icon_theme_is_chosen_from_a_list() {
    let mut w = window("ajustes-iconos", 2, &["a.txt"]);
    w.app_mut().open_settings(1);
    w.h.step();
    w.h.step();
    // In a test the system's list is not read: it is handed over.
    w.app_mut().ui_settings.icon_themes = Some(("Yaru".to_string(), vec![("Papirus".to_string(), false), ("Solo".to_string(), true)]));
    w.h.step();
    let open_list = |w: &mut super::super::window_tests::Window| {
        let row = w.h.get_by_label("Tema de iconos GTK:").rect().center().y;
        let list =
            w.h.get_all_by_role(egui::accesskit::Role::ComboBox)
                .find(|n| n.rect().y_range().contains(row))
                .unwrap();
        list.click();
        w.h.step();
        w.h.step();
    };
    open_list(&mut w);
    assert!(w.h.query_by_label("Seguir al sistema (Yaru)").is_some());
    assert!(w.h.query_by_label("Papirus").is_some());
    w.button("Solo (incluido en Luna)");
    w.h.step();
    assert_eq!(w.app().settings.text("look/iconTheme"), "Solo");
    open_list(&mut w);
    w.button("Seguir al sistema (Yaru)");
    w.h.step();
    assert_eq!(w.app().settings.text("look/iconTheme"), "");
}

#[test]
fn set_13_the_language_changes_at_once() {
    let mut w = window("ajustes-idioma", 2, &["a.txt", "b.txt"]);
    assert!(w.h.query_by_label("Buscar (Ctrl+F)").is_some());
    let ctx = w.h.ctx.clone();
    w.app_mut().settings.set("look/language", "en_US");
    w.app_mut().settings_changed(&ctx);
    w.h.step();
    w.h.step();
    // No restart: the window speaks the new language in the next frame.
    assert!(w.h.query_by_label("Search (Ctrl+F)").is_some());
    assert!(w.h.query_by_label("Buscar (Ctrl+F)").is_none());
}

#[test]
fn set_15_the_editor_of_the_header() {
    let mut w = window("ajustes-barra", 2, &["a.txt"]);
    w.app_mut().open_settings(PAGE_TOOLBAR);
    w.h.step();
    w.h.step(); // a new window is measured first and drawn on the next frame
    let layout = |w: &super::super::window_tests::Window| setkeys::toolbar::read(&w.app().settings).join(" ");
    assert_eq!(layout(&w), "menu | back forward up | path | search");
    // «Luna (menú)» is the first row: down one place, it goes after the separator.
    w.button("Luna (menú)");
    w.button("Bajar");
    assert_eq!(layout(&w), "menu back forward up | path | search", "a separator cannot come first (SET-06)");
    w.button("Restablecer");
    assert_eq!(layout(&w), "menu | back forward up | path | search");
    w.button("Buscar");
    w.button("Separar grupo");
    assert_eq!(
        layout(&w),
        "menu | back forward up | path | search",
        "a separator at the end is dropped (SET-06)"
    );
    // Dragged: «Buscar» taken up above «Atrás».
    let (from, to) = (w.h.get_by_label("Buscar").rect().center(), w.h.get_by_label("Atrás").rect());
    let to = egui::pos2(to.center().x, to.top() + 2.0);
    w.h.hover_at(from);
    w.h.step();
    w.h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: NONE,
    });
    w.h.step();
    for part in [0.2, 0.5, 0.8, 1.0] {
        w.h.hover_at(from + (to - from) * part);
        w.h.step();
    }
    w.h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: NONE,
    });
    w.h.step();
    w.h.step();
    assert_eq!(layout(&w), "menu | search back forward up | path");
}

#[test]
fn set_17_behaviour_that_is_obeyed() {
    let mut w = window("ajustes-obedece", 3, &["sub/dentro.txt", "a.txt"]);
    // `view/showItemCounts` off: a folder says nothing in the size column.
    w.until("the count", |a| a.shown.iter().any(|e| e.is_dir && e.items.is_some()));
    let sub = w.app().shown.iter().find(|e| e.is_dir).cloned().unwrap();
    assert_eq!(w.app().cell_text(Col::Size, &sub), "1 elemento");
    w.app_mut().settings.set("view/showItemCounts", false);
    assert_eq!(w.app().cell_text(Col::Size, &sub), "");
    // `behavior/singleClick`: one click on a folder goes in.
    w.click("sub", NONE);
    assert_eq!(w.app().path, w.dir, "a plain click only selects");
    w.app_mut().settings.set("behavior/singleClick", true);
    w.click("sub", NONE);
    let sub = w.dir.join("sub");
    w.until("the folder to open", move |a| a.path == sub);
}

#[test]
fn set_06_the_header_follows_its_layout() {
    let mut w = window("ajustes-cabecera", 2, &["a.txt"]);
    let x = |w: &super::super::window_tests::Window, label: &str| w.h.get_by_label(label).rect().center().x;
    // As Luna has it: the menu first, search at the right end.
    // (A button that cannot be pressed, like «Atrás» here, is not found.)
    assert!(x(&w, "Menú de Luna") < x(&w, "Carpeta superior (Alt+↑)"));
    assert!(x(&w, "Buscar (Ctrl+F)") > 800.0);
    // Search first, the menu last.
    let layout = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<String>>();
    w.app_mut()
        .settings
        .set_list("toolbar/layout", &layout(&["search", "|", "up", "|", "path", "|", "menu"]));
    w.h.step();
    assert!(x(&w, "Buscar (Ctrl+F)") < x(&w, "Carpeta superior (Alt+↑)"));
    assert!(x(&w, "Menú de Luna") > 800.0);
    // And what is hidden is not there.
    w.app_mut()
        .settings
        .set_list("toolbar/layout", &layout(&["search", "|", "-up", "|", "path", "|", "menu"]));
    w.h.step();
    assert!(w.h.query_by_label("Carpeta superior (Alt+↑)").is_none());
}

#[test]
fn pan_85_the_trash_asks_only_when_told_to() {
    let mut w = window("ajustes-papelera", 2, &["a.txt", "b.txt"]);
    w.app_mut().settings.set("behavior/confirmTrash", true);
    w.click("a.txt", NONE);
    w.key(NONE, Key::Delete);
    w.h.step();
    w.h.get_by_label("¿Mover 1 elemento(s) a la papelera?");
    assert!(w.dir.join("a.txt").exists(), "nothing goes before the answer");
    w.button("No");
    w.h.step();
    assert!(w.dir.join("a.txt").exists());
    assert!(w.app().confirm_trash.is_none());
    w.key(NONE, Key::Delete);
    w.h.step();
    w.button("Sí");
    w.until("the file to go", |a| !a.shown.iter().any(|e| e.name == "a.txt"));
}

#[test]
fn sid_14_win_23_sizes_from_the_settings() {
    let mut w = window("ajustes-medidas", 2, &["a.txt"]);
    let height = |w: &super::super::window_tests::Window, label: &str| w.h.get_by_label(label).rect().height();
    assert_eq!(height(&w, "Recientes"), 26.0);
    assert_eq!(height(&w, "Buscar (Ctrl+F)"), 36.0);
    assert_eq!((w.app().view_text(), w.app().side_text()), (12.0, 10.67));
    w.app_mut().settings.set("look/viewFontPt", 12.0);
    w.app_mut().settings.set("sidebar/fontPt", 3.0); // too small to read: as 0
    assert_eq!((w.app().view_text(), w.app().side_text()), (16.0, 10.67));
    w.app_mut().settings.set("sidebar/fontPt", 15.0);
    assert_eq!(w.app().side_text(), 20.0);
    w.h.step();
    w.app_mut().settings.set("sidebar/fontPt", 0.0);
    w.app_mut().settings.set("sidebar/iconSize", 24);
    w.app_mut().settings.set("sidebar/spacing", 2);
    w.app_mut().settings.set("toolbar/iconSize", 2);
    w.h.step();
    assert_eq!(height(&w, "Recientes"), 40.0);
    assert_eq!(height(&w, "Buscar (Ctrl+F)"), 40.0);
}

#[test]
fn thm_14_the_theme_of_the_desktop_is_followed() {
    let mut w = window("ajustes-tema-vivo", 2, &["a.txt"]);
    let home = w.dir.join("casa");
    let current = home.join(".local/state/omarchy/current");
    std::fs::create_dir_all(current.join("theme")).unwrap();
    let colors = |bg: &str| format!("background = \"{bg}\"\nforeground = \"#eeeeee\"\naccent = \"#88aaff\"\n");
    std::fs::write(current.join("theme/colors.toml"), colors("#101010")).unwrap();
    std::fs::write(current.join("theme.name"), "uno\n").unwrap();
    let ctx = w.h.ctx.clone();
    w.app_mut().settings.set("look/theme", theme::SYSTEM);
    assert!(w.app_mut().reload_theme(&ctx, &home));
    assert_eq!(w.app().theme.bg, luna_core::Rgb(0x10, 0x10, 0x10));
    // The wallpaper changes, the theme does not: nothing is read again.
    std::fs::write(current.join("fondo.jpg"), "x").unwrap();
    assert!(!w.app_mut().reload_theme(&ctx, &home));
    // Another theme.
    std::fs::write(current.join("theme/colors.toml"), colors("#f0f0f0")).unwrap();
    std::fs::write(current.join("theme.name"), "dos\n").unwrap();
    assert!(w.app_mut().reload_theme(&ctx, &home));
    assert_eq!(w.app().theme.bg, luna_core::Rgb(0xf0, 0xf0, 0xf0));
}

#[test]
fn win_24_the_styles_of_the_header() {
    let mut w = window("ajustes-estilo", 2, &["a.txt"]);
    let width = |w: &super::super::window_tests::Window| w.h.get_by_label("Buscar (Ctrl+F)").rect().width();
    assert_eq!(width(&w), 38.0);
    // With text the button is wider; together it is as wide as high.
    w.app_mut().settings.set("toolbar/style", 1);
    w.h.step();
    assert!(width(&w) > 70.0, "{}", width(&w));
    w.app_mut().settings.set("toolbar/style", 2);
    w.h.step();
    assert_eq!(width(&w), 36.0);
    assert_eq!(w.h.get_by_label("Buscar (Ctrl+F)").rect().height(), 34.0);
}

#[test]
fn mnu_70_win_31_the_menu_of_the_header() {
    let mut w = window("menu-cabecera", 2, &["a.txt"]);
    let open = |w: &mut super::super::window_tests::Window, on: &str| {
        w.h.get_by_label(on).click_secondary();
        w.h.step();
        w.h.step();
    };
    // A right click on a button: the three sections, as Luna has them.
    open(&mut w, "Buscar (Ctrl+F)");
    for title in ["Estilo de la barra", "Tamaño de los iconos", "Botones", "Ordenar y agrupar botones…"] {
        assert!(w.h.query_by_label(title).is_some(), "{title}");
    }
    w.button("Iconos juntos");
    w.h.step();
    assert_eq!(setkeys::int(&w.app().settings, "toolbar/style"), 2);
    assert!(w.h.query_by_label("Estilo de la barra").is_none(), "a choice closes it");
    // On the logo too; the size.
    open(&mut w, "Menú de Luna");
    w.button("Grandes");
    w.h.step();
    assert_eq!(setkeys::int(&w.app().settings, "toolbar/iconSize"), 2);
    // A button hidden keeps its place in the layout, and comes back to it.
    open(&mut w, "Carpeta superior (Alt+↑)");
    w.button("Buscar");
    w.h.step();
    let layout = || ["menu", "|", "back", "forward", "up", "|", "path", "|"].map(String::from).to_vec();
    assert_eq!(setkeys::toolbar::read(&w.app().settings), [layout(), vec!["-search".to_string()]].concat());
    assert!(w.h.query_by_label("Buscar (Ctrl+F)").is_none());
    open(&mut w, "Carpeta superior (Alt+↑)");
    w.button("Buscar");
    w.h.step();
    assert_eq!(setkeys::toolbar::read(&w.app().settings), [layout(), vec!["search".to_string()]].concat());
    // On the path, its own menu, not this one.
    let (up, search) = (w.h.get_by_label("Carpeta superior (Alt+↑)").rect(), w.h.get_by_label("Buscar (Ctrl+F)").rect());
    let path = egui::pos2((up.right() + search.left()) / 2.0, up.center().y);
    w.h.hover_at(path);
    w.h.event(egui::Event::PointerButton {
        pos: path,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: NONE,
    });
    w.h.event(egui::Event::PointerButton {
        pos: path,
        button: egui::PointerButton::Secondary,
        pressed: false,
        modifiers: NONE,
    });
    w.h.step();
    w.h.step();
    assert!(w.h.query_by_label("Estilo de la barra").is_none());
    w.key(NONE, egui::Key::Escape);
    // MNU-60: «Barra superior…» of Luna's menu opens it too.
    w.h.get_by_label("Menú de Luna").click();
    w.h.step();
    w.h.step();
    w.button("Barra superior…");
    w.h.step();
    w.h.step();
    assert!(w.h.query_by_label("Estilo de la barra").is_some());
    w.button("Ordenar y agrupar botones…");
    w.h.step();
    assert!(w.app().ui_settings.open);
    assert_eq!(w.app().ui_settings.page, PAGE_TOOLBAR);
}

#[test]
fn thm_26_the_roundness_of_the_corners() {
    let mut w = window("ajustes-redondez", 2, &["a.txt"]);
    let ctx = w.h.ctx.clone();
    // The value is one for the whole program: this test sets it back.
    let before = look::radius();
    w.app_mut().settings.set("look/cornerRadius", 12);
    w.app_mut().apply_settings(&ctx);
    assert_eq!((look::radius(), look::radius_small()), (12, 4));
    w.app_mut().settings.set("look/cornerRadius", 0);
    w.app_mut().apply_settings(&ctx);
    assert_eq!((look::radius(), look::radius_small()), (0, 0));
    w.app_mut().settings.set("look/cornerRadius", 99);
    w.app_mut().apply_settings(&ctx);
    assert_eq!(look::radius(), 16);
    look::set_radius(before as i64);
}

#[test]
fn win_62_the_sidebar_hides_in_a_narrow_window() {
    let mut w = window("ajustes-estrecha", 2, &["a.txt"]);
    w.app_mut().settings.set("sidebar/autoHide", true);
    w.h.step();
    assert!(w.app().sidebar_shown(), "a wide window keeps it");
    w.h.set_size(vec2(640.0, 600.0));
    w.h.step();
    w.h.step();
    assert!(!w.app().sidebar_shown());
    assert!(w.h.query_by_label("Recientes").is_none());
    // F9 shows it for now, and the setting does not change.
    w.key(NONE, Key::F9);
    w.h.step();
    assert!(w.app().sidebar_shown() && w.app().sidebar_visible);
    w.h.get_by_label("Recientes");
    w.key(NONE, Key::F9);
    assert!(!w.app().sidebar_shown() && w.app().sidebar_visible);
    // Wide again: it is back, and what F9 said is forgotten.
    w.key(NONE, Key::F9);
    w.h.set_size(vec2(1000.0, 600.0));
    w.h.step();
    w.h.step();
    assert!(w.app().sidebar_shown() && w.app().narrow_sidebar.is_none());
    // Without the setting a narrow window keeps the sidebar.
    w.app_mut().settings.set("sidebar/autoHide", false);
    w.h.set_size(vec2(640.0, 600.0));
    w.h.step();
    w.h.step();
    assert!(w.app().sidebar_shown());
}

#[test]
fn win_95_the_shortcuts() {
    let mut w = window("atajos", 2, &["a.txt"]);
    w.app_mut().open_shortcuts();
    w.h.step();
    w.h.step(); // a new window is measured first and drawn on the next frame
    w.h.get_by_label("Ctrl+Mayús+N");
    w.h.get_by_label("Copiar / mover / enlazar");
    w.key(NONE, Key::Escape);
    assert!(w.h.query_by_label("Ctrl+Mayús+N").is_none());
}

#[test]
fn set_13_an_accent_of_ones_own() {
    let mut w = window("ajustes-acento", 2, &["a.txt"]);
    let theme = w.app().theme.accent;
    w.app_mut().settings.set("look/accent", "#102030");
    let ctx = w.h.ctx.clone();
    w.app_mut().apply_settings(&ctx);
    assert_eq!(w.app().theme.accent, luna_core::Rgb(0x10, 0x20, 0x30));
    w.app_mut().settings.set("look/accent", "");
    w.app_mut().apply_settings(&ctx);
    assert_eq!(w.app().theme.accent, theme);
}

/// WIN-60, WIN-61: the sidebar is as wide as its widest line asks, again
/// when the text changes, until the divider is moved; in a narrow window it
/// never starts wider than half of it.
#[test]
fn win_60_61_the_sidebar_fits_its_text_until_the_divider_is_moved() {
    let mut w = window("side-width", 2, &["a.txt"]);
    w.h.set_size(vec2(1000.0, 700.0));
    w.settle();
    let fit = w.app().side_width();
    assert!((120.0..=300.0).contains(&fit), "{fit}");
    assert_eq!(w.h.get_by_label("Recientes").rect().width().round(), fit);
    w.app_mut().settings.set("sidebar/fontPt", 15.0);
    w.settle();
    let big = w.app().side_width();
    assert!(big > fit, "{big} > {fit}");
    w.app_mut().settings.set("sidebar/fontPt", 0.0);
    w.settle();
    assert_eq!(w.app().side_width(), fit);
    // The divider, 50 px to the left: wider, and now it stays.
    let row = w.h.get_by_label("Recientes").rect();
    let edge = if row.left() < 500.0 { row.right() } else { row.left() };
    let from = egui::pos2(edge, 300.0);
    w.h.hover_at(from);
    w.h.step();
    w.h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: NONE,
    });
    w.h.step();
    for dx in [10.0, 30.0, 50.0] {
        w.h.hover_at(from - vec2(dx, 0.0));
        w.h.step();
    }
    w.h.event(egui::Event::PointerButton {
        pos: from - vec2(50.0, 0.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: NONE,
    });
    w.settle();
    let moved = w.app().side_width();
    assert!((moved - (fit + 50.0)).abs() <= 2.0, "{moved} against {fit} + 50");
    w.app_mut().settings.set("sidebar/fontPt", 15.0);
    w.settle();
    assert_eq!(w.app().side_width(), moved);
    // WIN-61: a narrow window.
    let mut w = window("side-width-narrow", 2, &["a.txt"]);
    w.app_mut().settings.set("sidebar/fontPt", 15.0);
    w.h.set_size(vec2(300.0, 600.0));
    w.settle();
    assert!(w.app().side_width() <= 150.0, "{}", w.app().side_width());
}

/// SCR-02: with `behavior/smoothScroll` a notch of the wheel is spread over
/// some frames; without it, it is all there in the first one.
#[test]
fn scr_02_the_wheel_is_smooth_or_at_once() {
    use eframe::App as _;
    let moved_in_the_first_frame = |name: &str, smooth: bool| {
        let mut w = window(name, 2, &["a.txt"]);
        w.app_mut().settings.set("behavior/smoothScroll", smooth);
        w.h.step();
        // What the window makes of a notch, given to the toolkit.
        let mut raw = egui::RawInput {
            events: vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, -1.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: NONE,
            }],
            ..Default::default()
        };
        let ctx = w.h.ctx.clone();
        w.app_mut().raw_input_hook(&ctx, &mut raw);
        assert_eq!(raw.events.len(), if smooth { 1 } else { 2 });
        // In one frame, as they come (the harness would give each event a
        // frame of its own, a quarter of a second apart).
        w.h.input_mut().events.extend(raw.events);
        w.h.step();
        let notch = w.h.ctx.options(|o| o.input_options.line_scroll_speed);
        // SCR-03: a notch is the toolkit's, by `behavior/wheelSpeed`.
        let speed = luna_core::setkeys::int(&w.app().settings, "behavior/wheelSpeed") as f32 / 100.0;
        (w.h.ctx.input(|i| i.smooth_scroll_delta().y), -notch * speed)
    };
    let (first, whole) = moved_in_the_first_frame("wheel-smooth", true);
    assert!(first.abs() < whole.abs(), "{first} of {whole}");
    let (first, whole) = moved_in_the_first_frame("wheel-at-once", false);
    assert_eq!(first, whole);
}

/// KEY-65, SCR-10: two fingers to a side go back and forward, once.
#[test]
fn key_65_scr_10_two_fingers_to_a_side() {
    let mut w = window("swipe", 2, &["sub/dentro.txt", "a.txt"]);
    let ctx = w.h.ctx.clone();
    let (top, sub) = (w.dir.clone(), w.dir.join("sub"));
    w.app_mut().go(&ctx, sub.clone());
    w.settle();
    let swipe = |w: &mut crate::app::window_tests::Window, at: f64, phase, x: f32, y: f32| {
        let mut raw = egui::RawInput {
            time: Some(at),
            events: vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(x, y),
                phase,
                source: egui::MouseWheelSource::Unknown,
                modifiers: NONE,
            }],
            ..Default::default()
        };
        w.app_mut().take_swipe(&ctx, &mut raw);
        w.settle();
        raw.events.len()
    };
    let (start, moving) = (egui::TouchPhase::Start, egui::TouchPhase::Move);
    // Not far enough yet: nothing, and the event is left to scroll.
    assert_eq!(swipe(&mut w, 10.0, start, 60.0, 0.0), 1);
    assert_eq!(w.app().path, sub);
    // 100 px to the right: back, once; the rest of the gesture is dropped.
    assert_eq!(swipe(&mut w, 10.05, moving, 50.0, 5.0), 0);
    assert_eq!(w.app().path, top);
    assert_eq!(swipe(&mut w, 10.1, moving, 200.0, 0.0), 0);
    assert_eq!(w.app().path, top);
    // A new gesture (300 ms later), to the left: forward.
    assert_eq!(swipe(&mut w, 11.0, moving, -120.0, 0.0), 0);
    assert_eq!(w.app().path, sub);
    // Mostly down: it is scrolling, not a swipe.
    assert_eq!(swipe(&mut w, 12.0, start, 120.0, 90.0), 1);
    assert_eq!(w.app().path, sub);
}
