//! The icon styles, the tiles and the interface font, driven with no
//! screen. No test runs gsettings nor reads the desktop's settings: the
//! thread of the fonts never starts while `fake_bin` is set, and what it
//! would find is handed in by hand.

use super::super::window_tests::{window, Window};
use super::super::*;
use super::Fonts;
use egui_kittest::kittest::Queryable;
use luna_core::group::Class;
use luna_core::icon_style::{self as style, Style};
use luna_core::ui_font::Blink;

fn set_style(w: &mut Window, value: i64) {
    w.app_mut().settings.set(Style::KEY, value);
    w.h.step();
    w.h.step();
}

fn rect_of(w: &Window, name: &str) -> Rect {
    w.h.get_by_label(name).rect()
}

/// What was painted in the last frame, as text.
fn painted(w: &mut Window) -> String {
    w.h.step();
    w.h.step();
    format!("{:?}", w.h.output().shapes)
}

/// ICO-14 to ICO-16: every name of ICO-15, aliases included, has a drawing
/// that stays in its box, and so has every kind of file (ICO-20); an
/// unknown one has none (the blank page is painted for it).
#[test]
fn ico_15_16_every_name_and_alias_has_a_drawing() {
    let names = "documents downloads pictures image music videos archive disc code projects spreadsheet presentation font \
                 database package executable recent trash drive disk root eject mount desktop peer network folder \
                 bookmark-folder back forward filter icons grid list menu columns sort play pause open audio check close \
                 up chevron search zoomin zoomout compact details tree split sidebar refresh newfolder plus newtab add \
                 bookmark-add terminal settings edit copy cut paste info lock unlock star starred restore history crumbs \
                 hidden cancel phone git branch home trash-full usb bookmark cloud dropbox games books work templates \
                 public file";
    let kinds = Class::ALL.map(style::kind_name);
    for name in names.split_whitespace().chain(kinds) {
        for rounded in [true, false] {
            let lines = lineicons::flatten(&lineicons::path(name, rounded));
            assert!(!lines.is_empty(), "{name} has no drawing");
            for q in lines.iter().flat_map(|l| &l.points) {
                assert!((-0.5..=24.5).contains(&q.x) && (-0.5..=24.5).contains(&q.y), "{name} leaves the box at {q:?}");
            }
        }
    }
    // Aliases are the same drawing.
    for (a, b) in [
        ("image", "pictures"),
        ("projects", "code"),
        ("root", "drive"),
        ("peer", "desktop"),
        ("add", "plus"),
        ("branch", "git"),
    ] {
        assert_eq!(lineicons::path(a, true), lineicons::path(b, true));
    }
    assert!(lineicons::path("no-existe", true).is_empty());
}

/// PAN-35, TIL-01, TIL-02, TIL-13: with style 2 the icon view lays out
/// tiles: cells of max(round(1.4 × 4s/3) + 8, 152) px, and items one box
/// higher when the icons are bigger; never wider than their cell.
#[test]
fn pan_35_the_tiles_of_the_icon_view() {
    let mut w = window("aspecto-mosaicos", 0, &["a.txt", "b.txt", "c/"]);
    let usual = rect_of(&w, "a.txt");
    set_style(&mut w, 2);
    let (a, b) = (rect_of(&w, "a.txt"), rect_of(&w, "b.txt"));
    // «c» (a folder) comes first, then a.txt and b.txt side by side.
    let c = rect_of(&w, "c");
    assert_eq!((c.top(), a.top()), (b.top(), b.top()));
    assert_eq!(b.center().x - a.center().x, 152.0, "the cell at 64 px");
    assert_ne!(a, usual, "the tiles are not the usual grid");
    let (art_w, art_h) = style::art_size(64.0);
    assert!(a.width() >= art_w + 14.0 && a.width() <= 152.0 - 6.0, "{a:?}");
    // 2 + 10 + box + 9 + a line of name + 2 + the detail + 4.
    assert!(a.height() > 2.0 + 10.0 + art_h + 9.0 + 2.0 + 4.0 + 16.0, "{a:?}");

    // Two levels more: 128 px, a box of 171 × 128 and cells of 247.
    w.app_mut().settings.set("view/iconZoom", 4i64);
    let ctx = w.h.ctx.clone();
    w.app_mut().apply_settings(&ctx);
    w.h.step();
    w.h.step();
    let (c2, a2) = (rect_of(&w, "c"), rect_of(&w, "a.txt"));
    assert_eq!(a2.center().x - c2.center().x, 247.0, "the cell at 128 px");
    assert_eq!(a2.height() - a.height(), 128.0 - 64.0, "one box higher");
    assert!(a2.width() >= 171.0 + 14.0 && a2.width() <= 247.0 - 6.0, "{a2:?}");

    // Back to style 0, the usual grid comes back at once.
    set_style(&mut w, 0);
    assert_ne!(rect_of(&w, "a.txt").width(), a2.width());
}

/// TIL-03: what a tile says under its name.
#[test]
fn til_03_the_detail_line() {
    let mut w = window("aspecto-detalle", 0, &["llena/x.txt", "vacia/", "a.txt"]);
    w.until("the counts", |a| a.shown.iter().filter(|e| e.is_dir).all(|e| e.items.is_some()));
    let app = w.app();
    let of = |name: &str| app.shown.iter().find(|e| e.display_name() == name).unwrap();
    assert_eq!(app.ui_look_detail(of("vacia")), "Vacía");
    assert_eq!(app.ui_look_detail(of("llena")), "1 elemento");
    let file = app.ui_look_detail(of("a.txt"));
    assert!(file.starts_with("4 B · ") && file.len() == "4 B · ".len() + 8, "{file}");
    let mut uncounted = of("vacia").clone();
    uncounted.items = None;
    assert_eq!(app.ui_look_detail(&uncounted), "", "nothing until counted");
}

/// ICO-01: the style changes what is painted at once, without starting
/// again, and back.
#[test]
fn ico_01_the_style_changes_while_running() {
    let mut w = window("aspecto-cambio", 2, &["a.txt", "b.png", "c/"]);
    let theme = painted(&mut w);
    set_style(&mut w, 2);
    let lines = painted(&mut w);
    assert_ne!(theme, lines, "style 2 paints other icons");
    set_style(&mut w, 1);
    let glyphs = painted(&mut w);
    // With no Nerd Font (as in the tests), style 1 is drawn as style 2.
    assert_eq!(glyphs, lines);
    set_style(&mut w, 0);
    assert_eq!(painted(&mut w), theme, "and back as it was");
}

/// Every view with each style, the hidden and the executable too: nothing
/// panics, and every item is there.
#[test]
fn ico_01_every_view_with_every_style() {
    let mut w = window("aspecto-vistas", 0, &["a.txt", "b.png", "c/", "d.zip", ".oculto", "programa.sh"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(w.dir.join("programa.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let ctx = w.h.ctx.clone();
    w.app_mut().settings.set("view/showHidden", true);
    w.app_mut().apply_settings(&ctx);
    for view in 0..6i64 {
        for value in [0i64, 1, 2] {
            w.app_mut().settings.set("view/mode", view);
            w.app_mut().settings.set(Style::KEY, value);
            w.app_mut().apply_settings(&ctx);
            w.h.step();
            w.h.step();
            w.h.get_by_label("a.txt");
            w.h.get_by_label("c");
        }
    }
}

/// ICO-11: in styles 1 and 2 a text its owner may run is a program.
#[cfg(unix)]
#[test]
fn ico_11_an_executable_text_is_a_program() {
    use std::os::unix::fs::PermissionsExt as _;
    let w = window("aspecto-programa", 2, &["guion.txt"]);
    let path = w.dir.join("guion.txt");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let e = Entry::read(&path);
    assert_eq!(Class::of_mime(&App::ui_look_mime(&e)), Class::Programs);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let e = Entry::read(&path);
    assert_eq!(Class::of_mime(&App::ui_look_mime(&e)), Class::Documents);
}

/// THM-17, THM-19, THM-22: what the thread of the fonts finds reaches the
/// views, the sidebar and the toolkit's controls; a glyph font that lacks
/// the glyphs falls back to the lines, without panicking.
#[test]
fn thm_17_22_the_font_found_is_applied() {
    let mut w = window("aspecto-fuente", 0, &["a.txt", "c/"]);
    assert_eq!(w.app().view_text(), TEXT);
    let mut defs = egui::FontDefinitions::default();
    // A «glyph font» without the Nerd Font's glyphs: egui's own monospace.
    let hack = defs.families[&FontFamily::Monospace][0].clone();
    defs.families.insert(FontFamily::Name(fonts::GLYPHS.into()), vec![hack]);
    let sans = defs.families[&FontFamily::Proportional].clone();
    defs.families.insert(FontFamily::Name(fonts::BOLD.into()), sans);
    let found = Fonts {
        defs,
        bold_by_axis: false,
        text_px: Some(luna_core::ui_font::points_to_px(11.0)),
        blink: Blink::Never,
        glyphs: true,
    };
    let ctx = w.h.ctx.clone();
    w.app_mut().ui_look_fonts(&ctx, found);
    w.h.step();
    let px = (11.0f32 * 4.0 / 3.0).round();
    assert_eq!(w.app().view_text(), px);
    assert!(w.app().side_text() < w.app().view_text());
    assert_eq!(ctx.style_of(ctx.theme()).text_styles[&egui::TextStyle::Body].size, px);
    assert!(!ctx.style_of(ctx.theme()).visuals.text_cursor.blink);
    // A change of settings applies the theme again: the size stays.
    w.app_mut().apply_settings(&ctx);
    assert_eq!(ctx.style_of(ctx.theme()).text_styles[&egui::TextStyle::Body].size, px);
    set_style(&mut w, 1);
    w.h.get_by_label("a.txt");
    set_style(&mut w, 2);
    w.h.get_by_label("a.txt");
    // The setting of the views still wins.
    w.app_mut().settings.set("look/viewFontPt", 12.0);
    assert_eq!(w.app().view_text(), 16.0);
}

/// THM-18: the tests never look the fonts up: no thread, nothing waiting.
#[test]
fn thm_18_no_gsettings_in_the_tests() {
    let mut w = window("aspecto-sin-gsettings", 0, &["a.txt"]);
    w.app_mut().settings.set(luna_core::ui_font::KEY, 1i64);
    w.h.step();
    assert!(w.app().ui_look.fonts_rx.is_none() && w.app().ui_look.fonts_for.is_none());
}
