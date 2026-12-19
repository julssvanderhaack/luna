//! The icon styles, the tiles and the interface font, driven with no
//! screen. No test runs gsettings nor reads the desktop's settings: the
//! thread of the fonts never starts while `fake_bin` is set, and what it
//! would find is handed in by hand.

use super::super::window_tests::{window, Window};
use super::super::*;
use super::{Fonts, GAP};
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
    w.app_mut().settings.set("look/viewFontPt", 0.0);
    // THM-22: everything else follows the one size too: the interface's
    // text, the sidebar's, dialog titles, the toolkit's own small and
    // fixed-width texts.
    let app = w.app();
    assert_eq!(app.ui_text(), px);
    assert_eq!(app.side_text(), 10.67 * px / TEXT);
    assert_eq!(app.scaled(15.0), 15.0 * px / TEXT);
    let style = ctx.style_of(ctx.theme());
    assert_eq!(style.text_styles[&egui::TextStyle::Small].size, 10.0 * px / TEXT);
    assert_eq!(style.text_styles[&egui::TextStyle::Monospace].size, 11.5 * px / TEXT);
    // The window still draws at the bigger size, and the columns of the
    // list are wider by as much as the letters.
    w.app_mut().view = View::List;
    w.h.step();
    w.h.get_by_label("a.txt");
    assert_eq!(w.app().col_layout.width(Col::Size), 130.0 * px / TEXT);
    w.app_mut().col_layout.resize(Col::Size, 10.0, 500.0);
    let given = w.app().col_layout.width(Col::Size);
    assert_eq!(given, 130.0 * px / TEXT + 10.0); // one given by hand stays
                                                 // Back to no size from the desktop: every one is the usual again.
    let mut defs = egui::FontDefinitions::default();
    let sans = defs.families[&FontFamily::Proportional].clone();
    defs.families.insert(FontFamily::Name(fonts::BOLD.into()), sans);
    let found = Fonts {
        defs,
        bold_by_axis: false,
        text_px: None,
        blink: Blink::Never,
        glyphs: false,
    };
    w.app_mut().ui_look_fonts(&ctx, found);
    w.h.step();
    assert_eq!((w.app().ui_text(), w.app().side_text(), w.app().scaled(15.0)), (TEXT, 10.67, 15.0));
    assert_eq!(ctx.style_of(ctx.theme()).text_styles[&egui::TextStyle::Body].size, TEXT);
}

/// THM-18: the tests never look the fonts up: no thread, nothing waiting.
#[test]
fn thm_18_no_gsettings_in_the_tests() {
    let mut w = window("aspecto-sin-gsettings", 0, &["a.txt"]);
    w.app_mut().settings.set(luna_core::ui_font::KEY, 1i64);
    w.h.step();
    assert!(w.app().ui_look.fonts_rx.is_none() && w.app().ui_look.fonts_for.is_none());
}

// ---- the modules together or as cards (WIN-05, THM-29, THM-30)

/// Every shape painted in the last frame, the nested ones too.
fn shapes(w: &mut Window) -> Vec<egui::Shape> {
    w.h.step();
    w.h.step();
    fn walk(s: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            s => out.push(s.clone()),
        }
    }
    let mut out = Vec::new();
    for c in &w.h.output().shapes {
        walk(&c.shape, &mut out);
    }
    out
}

fn rects(w: &mut Window) -> Vec<egui::epaint::RectShape> {
    shapes(w)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) => Some(r),
            _ => None,
        })
        .collect()
}

fn set_gap(w: &mut Window, value: i64) {
    w.app_mut().settings.set("look/moduleGap", value);
    w.h.step();
    w.h.step();
}

/// Where the window's frame is drawn in the harness (its own margin
/// around it): together, the header's band begins there and the status
/// bar ends there.
fn window_rect(w: &mut Window) -> Rect {
    let gap = w.app().settings.int("look/moduleGap", 0);
    set_gap(w, 0);
    let dark = c(w.app().theme.bg_dark);
    let bands: Vec<Rect> = rects(w)
        .into_iter()
        .filter(|r| r.fill == dark && r.stroke.width == 0.0)
        .map(|r| r.rect)
        .collect();
    let top = bands.iter().map(|r| r.top()).fold(f32::INFINITY, f32::min);
    let header = bands.iter().find(|r| r.top() == top && r.height() < 100.0).copied().expect("the header");
    let bottom = bands.iter().map(|r| r.bottom()).fold(f32::NEG_INFINITY, f32::max);
    set_gap(w, gap);
    Rect::from_min_max(header.min, pos2(header.right(), bottom))
}

/// The cards of the window: a border of 1 px `muted` and the radius R.
fn cards(w: &mut Window) -> Vec<egui::epaint::RectShape> {
    let t = w.app().theme.clone();
    let line = Stroke::new(1.0, c(t.muted));
    rects(w)
        .into_iter()
        .filter(|r| r.stroke == line && r.corner_radius == egui::CornerRadius::same(look::radius()))
        .collect()
}

/// WIN-05, THM-29, THM-30: together, the bands go from edge to edge with
/// lines between them; with `look/moduleGap` = 1 the header, the sidebar
/// and the pane are cards with 6 px of window around and between them,
/// 2 px above the status bar; the sidebar keeps the width its rows ask
/// for and its divider is the gap. Changing the setting is seen at once.
#[test]
fn win_05_thm_29_30_the_modules_together_and_as_cards() {
    let mut w = window("aspecto-tarjetas", 2, &["a.txt", "c/"]);
    let t = w.app().theme.clone();
    let (bg, dark, muted) = (c(t.bg), c(t.bg_dark), c(t.muted));
    let is_line = |s: &egui::Shape| matches!(s, egui::Shape::LineSegment { stroke, .. } if stroke.color == muted);
    let window = window_rect(&mut w);
    assert!(w.app().sidebar_shown() && w.app().sidebar_right, "the sidebar at the right, as by default");

    // Together (the default): the header from edge to edge on bgDark, a line under it, no cards.
    let together = rects(&mut w);
    let header = together
        .iter()
        .find(|r| r.rect.min == window.min && r.fill == dark && r.rect.height() < 100.0)
        .expect("the header's band")
        .rect;
    assert_eq!(header.width(), window.width());
    assert!(cards(&mut w).iter().all(|r| r.rect.min != window.min + vec2(GAP, GAP)));
    let under = |s: &egui::Shape| {
        matches!(s, egui::Shape::LineSegment { points, stroke } if stroke.color == muted
            && points[0].y == header.bottom() - 0.5 && points[1].y == points[0].y
            && points[0].x == header.left() && points[1].x == header.right())
    };
    assert!(shapes(&mut w).iter().any(under), "a line under the header");

    // As cards.
    set_gap(&mut w, 1);
    let all = cards(&mut w);
    let header = all
        .iter()
        .find(|r| r.rect.min == window.min + vec2(GAP, GAP) && r.fill == bg)
        .expect("the header's card")
        .rect;
    assert_eq!(header.right(), window.right() - GAP);
    let side = all.iter().find(|r| r.fill == dark).expect("the sidebar's card").rect;
    assert_eq!((side.top(), side.right()), (header.bottom() + GAP, window.right() - GAP));
    let pane = all
        .iter()
        .find(|r| r.fill == bg && r.rect.min == pos2(window.left() + GAP, header.bottom() + GAP))
        .expect("the pane's card")
        .rect;
    assert_eq!(pane.right(), side.left() - GAP, "6 px between the pane and the sidebar");
    assert_eq!(pane.bottom(), side.bottom());
    // The status bar: the whole width, 2 px under the cards, no line over it.
    let status = rects(&mut w)
        .into_iter()
        .find(|r| r.fill == dark && r.rect.bottom() == window.bottom() && r.rect.width() == window.width() && r.rect.height() < 60.0)
        .expect("the status bar")
        .rect;
    assert_eq!(status.top(), pane.bottom() + 2.0);
    // (The list's own line under its titles is inside the pane.)
    let inside = |s: &egui::Shape| matches!(s, egui::Shape::LineSegment { points, .. } if points.iter().all(|p| pane.contains(*p)));
    let left: Vec<egui::Shape> = shapes(&mut w).into_iter().filter(|s| is_line(s) && !inside(s)).collect();
    assert_eq!(left.len(), 0, "no lines between cards: {left:?}");
    // WIN-60: the rows keep their width (the card adds its border and 4 px a side).
    let width = w.app().side_width();
    assert_eq!(side.width(), width + 2.0 + 8.0);
    // The divider is the middle of the gap: dragged there, the width stays.
    let grip = side.left() - GAP / 2.0;
    assert_eq!(w.app().ui_look_side_asked(window.right() - grip), width);
    // The files are inside the card, 3 px from its border.
    let a = rect_of(&w, "c");
    assert!(pane.shrink(4.0).contains_rect(a), "{a:?} in {pane:?}");

    // Back together at once.
    set_gap(&mut w, 0);
    assert!(rects(&mut w)
        .iter()
        .any(|r| r.rect.min == window.min && r.fill == dark && r.rect.height() < 100.0));
    assert!(cards(&mut w).iter().all(|r| r.rect.min != window.min + vec2(GAP, GAP)));
}

/// WIN-53, WIN-54, THM-30: split, together 6 px around the panes and 8
/// between them; as cards none around (the window gives it) and 6 between,
/// each pane a card of its own with its 2 px border.
#[test]
fn win_54_thm_30_the_split_panes_as_cards() {
    let mut w = window("aspecto-tarjetas-division", 2, &["a.txt"]);
    w.key(egui::Modifiers::NONE, Key::F3);
    let radius = egui::CornerRadius::same(look::radius());
    let panes = |w: &mut Window| -> Vec<Rect> {
        let mut v: Vec<Rect> = rects(w)
            .into_iter()
            .filter(|r| r.stroke.width == 2.0 && r.corner_radius == radius)
            .map(|r| r.rect)
            .collect();
        v.sort_by(|a, b| a.left().total_cmp(&b.left()));
        v
    };
    let window = window_rect(&mut w);
    let together = panes(&mut w);
    assert_eq!(together.len(), 2, "{together:?}");
    assert_eq!(together[1].left() - together[0].right(), 8.0);
    assert_eq!(together[0].left(), window.left() + 6.0);
    set_gap(&mut w, 1);
    let apart = panes(&mut w);
    assert_eq!(apart.len(), 2, "{apart:?}");
    assert_eq!(apart[1].left() - apart[0].right(), GAP);
    assert_eq!(apart[0].left(), window.left() + GAP, "the window's margin, nothing more");
    // Each pane filled with bg under its border.
    let bg = c(w.app().theme.bg);
    let filled = rects(&mut w).into_iter().filter(|r| r.fill == bg && apart.contains(&r.rect)).count();
    assert_eq!(filled, 2);
}

// ---- the grouped view with tiles (GRP-05, PAN-35)

/// GRP-05, PAN-35: grouped, with style 2 the items are the tiles of the
/// icon view: the same size, the same cells; with style 0, the usual
/// grouped cells.
#[test]
fn grp_05_pan_35_the_grouped_view_lays_out_tiles() {
    let mut w = window("aspecto-grupos-mosaicos", 0, &["a.txt", "b.txt", "c/"]);
    set_style(&mut w, 2);
    let (a, b) = (rect_of(&w, "a.txt"), rect_of(&w, "b.txt"));
    w.app_mut().acts.push(super::super::Act::UiPlaces(super::super::ui_places::Act::GroupBy(
        luna_core::group::GroupBy::Kind,
    )));
    w.h.step();
    w.settle();
    assert!(w.app().ui_places_grouping());
    let (ga, gb) = (rect_of(&w, "a.txt"), rect_of(&w, "b.txt"));
    assert!((ga.size() - a.size()).length() < 0.01, "the same tile: {ga:?} {a:?}");
    assert!(((gb.center().x - ga.center().x) - (b.center().x - a.center().x)).abs() < 0.01, "the same cells");
    assert!((gb.center().x - ga.center().x - 152.0).abs() < 0.01);
    w.h.get_by_label("Documentos"); // still grouped, with its heading
                                    // The folder is drawn as a tile too (TIL-04: a convex tab over its body).
    let tab = shapes(&mut w)
        .iter()
        .any(|s| matches!(s, egui::Shape::Path(p) if p.closed && p.fill == c(w.app().theme.folder_fill())));
    assert!(tab, "the folder of a tile");
    set_style(&mut w, 0);
    assert_ne!(rect_of(&w, "a.txt").size(), ga.size(), "style 0: the usual grouped cells");
}

// ---- thumbnails on tiles (TIL-05, TIL-06)

/// Paints a picture of `size` as a tile would, in a context of its own,
/// and returns what was painted and what it covers.
fn picture(app: &App, name: &str, size: [usize; 2], selected: bool, hover: bool) -> (Vec<egui::Shape>, Rect, egui::TextureId) {
    let ctx = egui::Context::default();
    let tex = ctx.load_texture("prueba", egui::ColorImage::filled(size, Color32::RED), Default::default());
    let e = Entry::read(&app.path.join(name));
    let art = Rect::from_min_size(pos2(10.0, 10.0), vec2(128.0, 96.0));
    let mut drawn = Rect::NOTHING;
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        drawn = app.ui_look_picture(ui.painter(), art, &tex, &e, selected, hover);
    });
    let shapes = std::mem::take(&mut out.shapes).into_iter().map(|c| c.shape).collect();
    out.drop_without_applying_deltas();
    (shapes, drawn, tex.id())
}

/// TIL-05, TIL-06: a photo whole and centred in the box with rounded
/// corners; a video filling it (3 % less above and below), cut, with a
/// plate and a play mark; the border around the picture, not the box.
#[test]
fn til_05_06_thumbnails_on_tiles() {
    let w = window("aspecto-miniaturas", 0, &["foto.png", "peli.mp4"]);
    let app = w.app();
    assert!(super::super::ui_media::mime_of(&Entry::read(&app.path.join("peli.mp4"))).starts_with("video/"));
    let art = Rect::from_min_size(pos2(10.0, 10.0), vec2(128.0, 96.0));
    let r = look::radius();
    // A tall photo: whole, 96 high and 48 wide, in the middle.
    let (shapes, drawn, tex) = picture(app, "foto.png", [50, 100], false, false);
    assert_eq!(drawn, Rect::from_center_size(art.center(), vec2(48.0, 96.0)));
    let image = shapes
        .iter()
        .find_map(|s| match s {
            egui::Shape::Rect(x) if x.brush.as_ref().is_some_and(|b| b.fill_texture_id == tex) => Some(x.clone()),
            _ => None,
        })
        .expect("the picture");
    assert_eq!(image.rect, drawn);
    assert_eq!(image.corner_radius, egui::CornerRadius::same(style::tile_radius(r, 48.0).round() as u8));
    assert!(
        !shapes.iter().any(|s| matches!(s, egui::Shape::Rect(x) if x.stroke.width > 0.0)),
        "no border at rest"
    );
    // Selected: 2.5 px of accent around the picture.
    let (shapes, drawn, _) = picture(app, "foto.png", [50, 100], true, false);
    let border = shapes.iter().find_map(|s| match s {
        egui::Shape::Rect(x) if x.stroke.width == 2.5 => Some(x.clone()),
        _ => None,
    });
    assert_eq!(border.map(|b| (b.rect, b.stroke.color)), Some((drawn, c(app.theme.accent))));
    // Under the pointer: 1 px of the text at 35 %.
    let (shapes, _, _) = picture(app, "foto.png", [50, 100], false, true);
    assert!(shapes
        .iter()
        .any(|s| matches!(s, egui::Shape::Rect(x) if x.stroke.width == 1.0 && x.stroke.color == alpha(app.theme.fg, 89))));
    // A video: the box less 3 % above and below, the uv cut to fit.
    let (shapes, drawn, tex) = picture(app, "peli.mp4", [160, 90], false, false);
    assert_eq!(drawn, art.shrink2(vec2(0.0, 96.0 * 0.03)));
    let image = shapes
        .iter()
        .find_map(|s| match s {
            egui::Shape::Rect(x) if x.brush.as_ref().is_some_and(|b| b.fill_texture_id == tex) => Some(x.clone()),
            _ => None,
        })
        .expect("the frame");
    let uv = image.brush.as_ref().unwrap().uv;
    assert!(
        uv.min.x > 0.05 && uv.max.x < 0.95 && uv.min.y.abs() < 1e-4 && (uv.max.y - 1.0).abs() < 1e-4,
        "{uv:?}"
    );
    // TIL-06: the plate, square, max(14, 33 % of the height), bg at 72 %.
    let side = (drawn.height() * 0.33).max(14.0);
    let plate = shapes
        .iter()
        .any(|s| matches!(s, egui::Shape::Rect(x) if x.fill == alpha(app.theme.bg, 184) && x.rect == Rect::from_center_size(drawn.center(), vec2(side, side))));
    assert!(plate, "the plate of a video");
}

/// TIL-05: the arithmetic of the picture's place.
#[test]
fn til_05_picture_rects() {
    let space = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 50.0));
    let (target, drawn, uv) = super::picture_rects(space, [100, 100], false);
    assert_eq!((target, drawn), (Rect::from_min_size(pos2(25.0, 0.0), vec2(50.0, 50.0)), target));
    assert_eq!(uv, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
    let (target, drawn, uv) = super::picture_rects(space, [100, 100], true);
    assert_eq!((target.width(), drawn), (100.0, space));
    assert_eq!(uv, Rect::from_min_max(pos2(0.0, 0.25), pos2(1.0, 0.75)));
}

// ---- «no read permission» (ICO-10, TIL-11)

/// The red discs painted in the last frame: (centre, radius).
fn red_discs(w: &mut Window) -> Vec<(Pos2, f32)> {
    let red = c(w.app().theme.red);
    shapes(w)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Circle(x) if x.fill == red => Some((x.center, x.radius)),
            _ => None,
        })
        .collect()
}

/// ICO-10, TIL-11: what the user may not read wears a red disc with an X,
/// in every view and style; at the lower right of its icon, and bigger on
/// tiles. Only the bits and the owner of the listing decide it.
#[cfg(unix)]
#[test]
fn ico_10_til_11_the_unreadable_emblem() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut w = window("aspecto-ilegible", 2, &["secreto.txt", "libre.txt", "cerrada/"]);
    if luna_platform::perms::current_uid() == Some(0) {
        return; // root reads everything: nothing to show
    }
    let mode = |w: &Window, name: &str, m: u32| std::fs::set_permissions(w.dir.join(name), std::fs::Permissions::from_mode(m)).unwrap();
    mode(&w, "secreto.txt", 0o200);
    mode(&w, "cerrada", 0o600);
    let ctx = w.h.ctx.clone();
    w.app_mut().reload(&ctx);
    w.settle();
    let unreadable: Vec<String> = w
        .app()
        .shown
        .iter()
        .filter(|e| !w.app().ui_look_readable(e))
        .map(|e| e.display_name())
        .collect();
    assert_eq!(unreadable, ["cerrada", "secreto.txt"]);
    for view in 0..6i64 {
        for value in [0i64, 1, 2] {
            w.app_mut().settings.set("view/mode", view);
            w.app_mut().settings.set(Style::KEY, value);
            w.app_mut().apply_settings(&ctx);
            let discs = red_discs(&mut w);
            assert_eq!(discs.len(), 2, "view {view}, style {value}: {discs:?}");
        }
    }
    // The list: a disc of max(7, 42 %) of the icon at its lower right, inside its row.
    w.app_mut().settings.set("view/mode", 2i64);
    w.app_mut().settings.set(Style::KEY, 0i64);
    w.app_mut().apply_settings(&ctx);
    w.h.step();
    w.h.step();
    let row = rect_of(&w, "secreto.txt");
    let (centre, radius) = red_discs(&mut w).into_iter().find(|(p, _)| row.contains(*p)).expect("the disc of secreto.txt");
    assert!(radius * 2.0 >= 7.0 - 1.0 && centre.x < row.left() + 40.0, "{centre:?} {radius} in {row:?}");
    // Tiles (TIL-11): 30 % of the drawing's height from 10 to 30 px.
    w.app_mut().settings.set("view/mode", 0i64);
    w.app_mut().settings.set(Style::KEY, 2i64);
    w.app_mut().apply_settings(&ctx);
    w.h.step();
    w.h.step();
    let tile = rect_of(&w, "secreto.txt");
    let (_, radius) = red_discs(&mut w)
        .into_iter()
        .find(|(p, _)| tile.expand(10.0).contains(*p))
        .expect("the disc of the tile");
    let d = (64.0f32 * 0.94 * 0.3).clamp(10.0, 30.0);
    assert!((radius * 2.0 + (d * 0.09).max(1.0) - d).abs() < 0.01, "{radius}");
    // Readable again: no disc.
    mode(&w, "secreto.txt", 0o644);
    mode(&w, "cerrada", 0o755);
    w.app_mut().reload(&ctx);
    w.settle();
    assert!(red_discs(&mut w).is_empty());
}

// ---- special folders (ICO-23, ICO-24)

/// ICO-23, ICO-24: the user's folders (as the sidebar knows them), the
/// trash, `~/Projects` and `~/Dropbox` have an icon of their own in the
/// views in every style, in the path bar and in the menus; any other
/// folder, the folder's.
#[test]
fn ico_23_24_special_folders() {
    let mut w = window("aspecto-especiales", 2, &["Documentos/", "Projects/", "otra/", "papelera/"]);
    let dir = w.dir.clone();
    let painted_plain = (0..3i64)
        .map(|s| {
            set_style(&mut w, s);
            painted(&mut w)
        })
        .collect::<Vec<_>>();
    {
        let app = w.app_mut();
        app.home = Some(dir.clone());
        app.places = vec![
            Place {
                name: "Carpeta personal",
                kind: PlaceKind::Home,
                path: dir.clone(),
            },
            Place {
                name: "Documentos",
                kind: PlaceKind::Documents,
                path: dir.join("Documentos"),
            },
            // A user's folder that is the home itself is the home.
            Place {
                name: "Escritorio",
                kind: PlaceKind::Desktop,
                path: dir.clone(),
            },
        ];
        app.trash = Some(dir.join("papelera"));
    }
    let app = w.app();
    let of = |name: &str| app.shown.iter().find(|e| e.display_name() == name).unwrap().clone();
    assert_eq!(app.ui_look_special(&of("Documentos")), Some("documents"));
    assert_eq!(app.ui_look_special(&of("Projects")), Some("projects"));
    assert_eq!(app.ui_look_special(&of("papelera")), Some("trash"));
    assert_eq!(app.ui_look_special(&of("otra")), None);
    assert_eq!(app.ui_look_special_path(&dir, None), Some("home"));
    assert_eq!(app.ui_look_special_path(&dir.join("otra"), None), None);
    // The views paint them otherwise, in the three styles (style 0: the
    // theme's, if it has them; the lines and glyphs always).
    for s in 1..3i64 {
        set_style(&mut w, s);
        assert_ne!(painted(&mut w), painted_plain[s as usize], "style {s}");
    }
    // The path bar: the home's first step has the home's icon.
    assert_eq!(w.app().crumbs()[0].icon, Some("home"));
    w.h.get_by_label("Documentos");
}
