//! The icon styles and the «Files» look (ICO-01, ICO-11, ICO-14 to ICO-21,
//! TIL-01 to TIL-14, PAN-35) and the interface font (THM-17 to THM-22).
//!
//! Part of `App` (see `app.rs`): what this file keeps is in [`State`]; the
//! window calls `ui_look_icon` where it paints an item's icon (every view),
//! `ui_look_tiles` at the start of the icon view, `ui_look_poll` at the
//! start of each frame and `ui_look_apply` after the theme is applied.
//! What does not draw (kinds, colours, glyphs, the measures of a tile, the
//! reading of the desktop's font) is `luna_core::icon_style` and
//! `luna_core::ui_font`.
//!
//! The desktop's font is looked up on a thread (gsettings is a program, and
//! reading the system's fonts takes a moment); never in the tests.

use super::*;
use luna_core::group::Class;
use luna_core::icon_style::{self as style, Style};
use luna_core::ui_font::{self, Blink};

#[cfg(test)]
#[path = "ui_look_tests.rs"]
mod tests;

/// What this part of the window keeps (`App::ui_look`).
#[derive(Default)]
pub(super) struct State {
    /// What the fonts were last looked up for: `look/uiFont`, whether the
    /// glyphs of style 1 are wanted, and the theme (THM-18: once per theme).
    fonts_for: Option<(i64, bool, String)>,
    fonts_rx: Option<Receiver<Fonts>>,
    /// THM-17, THM-21: the size of the interface text the desktop gives, in px.
    text_px: Option<f32>,
    /// THM-19.
    blink: Option<Blink>,
    /// ICO-21: a Nerd Font is installed as `fonts::GLYPHS`.
    glyphs: bool,
}

/// What the thread of the fonts found.
pub(super) struct Fonts {
    pub(super) defs: egui::FontDefinitions,
    pub(super) bold_by_axis: bool,
    pub(super) text_px: Option<f32>,
    pub(super) blink: Blink,
    pub(super) glyphs: bool,
}

/// Looks up the interface font and the glyph font, as `look/uiFont` says.
/// Runs gsettings and reads the system's fonts: only on a thread.
fn find_fonts(ui_font: i64, glyphs: bool) -> Fonts {
    let pairs = ui_font::parse_gsettings(&luna_platform::desktop_interface());
    let desktop = ui_font::desktop_font(&pairs);
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let (family, points) = if ui_font == 1 {
        // THM-21: the family of «monospace» in fonts.conf, the size of shell.toml.
        let files = luna_platform::omarchy_font_files();
        let read = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
        let family = files
            .as_ref()
            .and_then(|(conf, _)| ui_font::fonts_conf_monospace(&read(conf)))
            .unwrap_or_else(|| db.family_name(&fontdb::Family::Monospace).to_string());
        let size = files.as_ref().and_then(|(_, shell)| ui_font::shell_toml_base_size(&read(shell)));
        (Some(family), size.or(desktop.as_ref().map(|d| d.1)))
    } else {
        // THM-17: `font-name` of gsettings.
        (desktop.as_ref().map(|d| d.0.clone()), desktop.as_ref().map(|d| d.1))
    };
    let nerd = if glyphs {
        style::nerd_family(db.faces().flat_map(|f| f.families.iter().map(|(name, _)| name.as_str())))
    } else {
        None
    };
    let (defs, bold_by_axis) = fonts::definitions(&db, family.as_deref(), nerd.as_deref());
    let glyphs = defs.families.contains_key(&FontFamily::Name(fonts::GLYPHS.into()));
    Fonts {
        defs,
        bold_by_axis,
        // Decision (docs/DECISIONS.md): the desktop gives the family, not
        // the size. Only the views and the sidebar would follow its size,
        // and the header, the path and the status bar would stay as they are.
        text_px: {
            let _ = points;
            None
        },
        blink: ui_font::cursor_blink(&pairs),
        glyphs,
    }
}

impl App {
    /// ICO-01.
    pub(super) fn ui_look_style(&self) -> Style {
        Style::from_setting(luna_core::setkeys::int(&self.settings, Style::KEY))
    }

    /// THM-17, THM-21: the text of the views and the sidebar when their
    /// settings say 0: the desktop's size, or `usual`.
    pub(super) fn ui_look_text(&self, usual: f32) -> f32 {
        match self.ui_look.text_px {
            Some(px) => (px * usual / TEXT).round().max(6.0),
            None => usual,
        }
    }

    /// Start of each frame: the fonts are looked up again when what they
    /// depend on changed, and installed when the thread has them.
    pub(super) fn ui_look_poll(&mut self, ctx: &egui::Context) {
        let want = (
            luna_core::setkeys::int(&self.settings, ui_font::KEY),
            self.ui_look_style() == Style::Glyphs,
            self.theme.name.clone(),
        );
        // The tests never run gsettings nor read the system's fonts.
        if self.fake_bin.is_none() && self.ui_look.fonts_for.as_ref() != Some(&want) {
            let (tx, rx) = channel();
            let (ui_font, glyphs, ctx2) = (want.0, want.1, ctx.clone());
            let spawned = std::thread::Builder::new().name("luna-fonts".into()).spawn(move || {
                if tx.send(find_fonts(ui_font, glyphs)).is_ok() {
                    ctx2.request_repaint();
                }
            });
            if spawned.is_ok() {
                self.ui_look.fonts_rx = Some(rx);
            }
            self.ui_look.fonts_for = Some(want);
        }
        let Some(rx) = &self.ui_look.fonts_rx else { return };
        match rx.try_recv() {
            Ok(found) => {
                self.ui_look.fonts_rx = None;
                self.ui_look_fonts(ctx, found);
            }
            Err(TryRecvError::Disconnected) => self.ui_look.fonts_rx = None,
            Err(TryRecvError::Empty) => {}
        }
    }

    /// THM-22: the font found reaches every control from the next frame.
    pub(super) fn ui_look_fonts(&mut self, ctx: &egui::Context, found: Fonts) {
        ctx.set_fonts(found.defs);
        self.bold_by_axis = found.bold_by_axis;
        self.ui_look.text_px = found.text_px;
        self.ui_look.blink = Some(found.blink);
        self.ui_look.glyphs = found.glyphs;
        self.ui_look_apply(ctx);
    }

    /// After `look::apply`: the toolkit's text sizes from the desktop's
    /// (THM-17), and the cursor's blinking (THM-19).
    pub(super) fn ui_look_apply(&mut self, ctx: &egui::Context) {
        let (px, blink) = (self.ui_look.text_px, self.ui_look.blink);
        if px.is_none() && blink.is_none() {
            return;
        }
        ctx.all_styles_mut(|s| {
            if let Some(px) = px {
                for (text, usual) in [
                    (egui::TextStyle::Body, 12.0),
                    (egui::TextStyle::Button, 12.0),
                    (egui::TextStyle::Small, 10.0),
                    (egui::TextStyle::Heading, 18.0),
                ] {
                    s.text_styles.insert(text, FontId::proportional((px * usual / TEXT).round()));
                }
            }
            match blink {
                Some(Blink::Never) => s.visuals.text_cursor.blink = false,
                Some(Blink::Every(ms)) => {
                    s.visuals.text_cursor.blink = true;
                    s.visuals.text_cursor.on_duration = ms as f32 / 2000.0;
                    s.visuals.text_cursor.off_duration = ms as f32 / 2000.0;
                }
                _ => {}
            }
        });
    }

    // ---- icons of the items (every view)

    /// The MIME type an item's icon is chosen by in styles 1 and 2 (ICO-11).
    fn ui_look_mime(e: &Entry) -> String {
        style::icon_mime(e, &super::ui_media::mime_of(e))
    }

    /// ICO-01: paints the item's icon in styles 1 and 2 and says so; with
    /// style 0 (the icon theme) it paints nothing. Thumbnails go first: the
    /// caller asks for them before.
    pub(super) fn ui_look_icon(&self, p: &Painter, rect: Rect, e: &Entry) -> bool {
        match self.ui_look_style() {
            Style::Theme => false,
            Style::Glyphs => {
                // ICO-21: without a Nerd Font, the lines of style 2.
                if !self.ui_look_glyph(p, rect, e) {
                    self.ui_look_line(p, rect, e);
                }
                true
            }
            Style::Lines => {
                self.ui_look_line(p, rect, e);
                true
            }
        }
    }

    /// ICO-19: the drawing of its kind, folders in the accent and files in
    /// the dimmer text colour.
    fn ui_look_line(&self, p: &Painter, rect: Rect, e: &Entry) {
        let class = if e.is_dir { Class::Folders } else { Class::of_mime(&Self::ui_look_mime(e)) };
        let color = style::line_color(class, &self.theme);
        let color = if e.hidden { alpha(color, 140) } else { c(color) };
        lineicons::paint(p, rect, style::kind_name(class), color);
    }

    /// ICO-21: the Nerd Font glyph in its colour of the palette; `false`
    /// if there is no such font or it lacks the glyph.
    fn ui_look_glyph(&self, p: &Painter, rect: Rect, e: &Entry) -> bool {
        if !self.ui_look.glyphs {
            return false;
        }
        let mime = if e.is_dir { "inode/directory".to_string() } else { Self::ui_look_mime(e) };
        let (ch, role) = style::glyph(&mime);
        let font = FontId::new(style::glyph_px(rect.height()), FontFamily::Name(fonts::GLYPHS.into()));
        if !p.ctx().fonts_mut(|f| f.has_glyph(&font, ch)) {
            return false;
        }
        let rgb = role.rgb(&self.theme);
        let color = if e.hidden { alpha(rgb, 140) } else { c(rgb) };
        p.text(rect.center(), Align2::CENTER_CENTER, ch, font, color);
        true
    }

    // ---- the tiles of the icon view (style 2)

    /// PAN-35: with `look/iconStyle` = 2 the icon view is a grid of tiles;
    /// `false` with the other styles (the usual grid).
    pub(super) fn ui_look_tiles(&mut self, ui: &mut egui::Ui) -> bool {
        if self.ui_look_style() != Style::Lines {
            return false;
        }
        let icon = ICON_SIZES[self.icon_zoom];
        let text_px = self.view_text();
        let detail_px = style::detail_px(text_px);
        let line_h = self.galley(ui.painter(), "Ág", text_px, Color32::WHITE, PLAIN).size().y;
        let detail_h = self.galley(ui.painter(), "Ág", detail_px, Color32::WHITE, PLAIN).size().y;
        // TIL-13: a short detail («3,9 MB · 12/12/26») is 19 average characters.
        let char_w = self.galley(ui.painter(), "0123456789", detail_px, Color32::WHITE, PLAIN).size().x / 10.0;
        let (aw, ah) = style::art_size(icon);
        let (cw, ch) = style::cell_size(icon, line_h, detail_h);
        let cell = vec2(cw, ch.round());
        let measure = Measure {
            icon,
            cell,
            art: vec2(aw, ah),
            line_h,
            detail_h,
            detail_px,
            char_w,
            text_px,
        };
        let per_row = (((ui.available_width() - 12.0) / cell.x).floor() as usize).max(1);
        let rows = self.shown.len().div_ceil(per_row);

        let shown = std::mem::take(&mut self.shown);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.add_space(2.0);
        self.per_row = per_row;
        self.across = 1;
        self.page_rows = ((ui.available_height() / cell.y) as usize).max(1);
        let current = self.selection.current().and_then(|c| shown.iter().position(|e| e.path == c));
        let back = self.ui_search_scroll_back();
        let scrolled = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .restored(back)
            .show_rows(ui, cell.y, rows, |ui, range| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let top = ui.max_rect().top() - range.start as f32 * cell.y;
                if let (true, Some(at)) = (self.scroll_to_current, current) {
                    self.scroll_to(ui, top, at / per_row, cell.y);
                }
                if let Some(band) = self.band_rect(ui, top) {
                    // PAN-16, TIL-13: an item is its tile, its name and its detail.
                    let left = ui.max_rect().left();
                    let hits = (0..shown.len()).filter(|i| {
                        let space = Rect::from_min_size(pos2(left + (i % per_row) as f32 * cell.x, top + (i / per_row) as f32 * cell.y), cell);
                        band.intersects(measure.item(space, 0.0, 1))
                    });
                    let kept = self.band.as_ref().map(|b| b.kept.clone()).unwrap_or_default();
                    self.selection.band(&shown, &kept, hits);
                }
                for row in range {
                    let (band, _) = ui.allocate_exact_size(vec2(ui.available_width(), cell.y), Sense::hover());
                    for (k, e) in shown.iter().skip(row * per_row).take(per_row).enumerate() {
                        let space = Rect::from_min_size(pos2(band.left() + k as f32 * cell.x, band.top()), cell);
                        self.ui_look_tile(ui, space, &measure, e, &shown, (row, k));
                    }
                }
            });
        self.ui_search_scrolled(scrolled.state.clamped_offset().y);
        self.shown = shown;
        true
    }

    /// One tile in its cell `space`: the drawing, the name on up to two
    /// lines and the detail under it (TIL-03).
    fn ui_look_tile(&mut self, ui: &mut egui::Ui, space: Rect, m: &Measure, e: &Entry, shown: &[Entry], at: (usize, usize)) {
        let t = self.theme.clone();
        let selected = self.selection.contains(&e.path);
        let editing = self.renaming.as_ref().is_some_and(|r| r.path == e.path);
        // TIL-03: the name in the accent when selected, elided at the end on the second line.
        let color = if selected { c(t.accent) } else { self.name_color(e) };
        let mut job = self.job(&e.display_name(), m.text_px, color, PLAIN);
        job.halign = Align::Center;
        job.wrap = TextWrapping {
            max_width: m.cell.x - 14.0,
            max_rows: 2,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        let name = ui.painter().layout_job(job);
        let item = m.item(space, name.size().x, name.rows.len().max(1));
        let resp = ui.interact(item, ui.scope_id().with(("icono", at.0, at.1)), Sense::click_and_drag());
        let p = ui.painter();
        self.current_mark(p, item, e);
        let inner = item.shrink(2.0);
        let art = Rect::from_min_size(pos2(inner.center().x - m.art.x / 2.0, inner.top() + style::ART_TOP), m.art);
        // TIL-11: hidden items at 55 %.
        let mut faded = p.clone();
        if e.hidden {
            faded.multiply_opacity(0.55);
        }
        let drawn = self.ui_look_art(&faded, art, e, selected, resp.hovered());
        self.ui_places_dot(p, drawn, e); // TAG-07, TIL-11
        let name_top = art.bottom() + style::ART_GAP;
        if editing {
            let field = Rect::from_min_size(pos2(space.left() + 3.0, name_top - 3.0), vec2(m.cell.x - 6.0, m.line_h + 6.0));
            self.rename_field(ui, field, true);
            return;
        }
        let lines = name.rows.len().max(1) as f32;
        p.galley(pos2(inner.center().x, name_top), name, color);
        let detail = self.ui_look_detail(e);
        if !detail.is_empty() {
            let mut job = self.job(&detail, m.detail_px, c(t.fg_dim), PLAIN);
            job.halign = Align::Center;
            job.wrap = TextWrapping {
                max_width: inner.width() - 8.0,
                max_rows: 1,
                break_anywhere: true,
                overflow_character: Some('…'),
            };
            let g = p.layout_job(job);
            p.galley(pos2(inner.center().x, name_top + lines * m.line_h + style::DETAIL_GAP), g, c(t.fg_dim));
        }
        let resp = resp.on_hover_text(self.tip(e));
        self.item_clicks(&resp, e, shown);
    }

    /// TIL-03: a folder says how many items it has («Vacía»; nothing until
    /// counted); a file its size and date, `tamaño · dd/MM/yy`.
    fn ui_look_detail(&self, e: &Entry) -> String {
        if e.is_dir {
            return match e.items {
                Some(0) => self.t("Vacía").to_string(),
                n => format::item_count(n, self.lang),
            };
        }
        let Some(size) = e.size else { return String::new() };
        let size = format::size(size, self.size_iec, self.lang);
        match style::short_date(e.mtime) {
            d if d.is_empty() => size,
            d => format!("{size} · {d}"),
        }
    }

    /// The drawing of a tile in the box `art`; returns what it covers.
    fn ui_look_art(&self, p: &Painter, art: Rect, e: &Entry, selected: bool, hover: bool) -> Rect {
        let t = &self.theme;
        let r = look::radius();
        if e.is_dir {
            return self.ui_look_folder(p, art, selected, hover);
        }
        // TIL-05, TIL-07: the thumbnail or the first lines, where there are.
        if self.ui_media_icon(p, art, e) {
            if selected || hover {
                let (width, color) = if selected { (2.5, c(t.accent)) } else { (1.0, alpha(t.fg, 89)) };
                let corner = style::tile_radius(r, art.width().min(art.height()));
                p.rect_stroke(art, corner, Stroke::new(width, color), egui::StrokeKind::Inside);
            }
            return art;
        }
        // TIL-08, TIL-09: the drawing of its kind on a square, the extension on a badge.
        let side = (art.height() * 0.94).min(art.width());
        let square = Rect::from_center_size(art.center(), vec2(side, side));
        let corner = style::tile_radius(r, side);
        let (fill, edge, width) = if selected {
            (alpha(t.accent, 77), c(t.accent), 2.0)
        } else if hover {
            (alpha(t.fg, 28), alpha(t.fg, 41), 1.0)
        } else {
            (alpha(t.fg, 15), alpha(t.fg, 23), 1.0)
        };
        p.rect_filled(square, corner, fill);
        p.rect_stroke(square, corner, Stroke::new(width, edge), egui::StrokeKind::Inside);
        let class = Class::of_mime(&Self::ui_look_mime(e));
        let color = style::kind_color(class, t);
        let g = (side * 0.40).round().max(10.0);
        let lift = if side >= 44.0 { side * 0.03 } else { 0.0 };
        lineicons::paint(
            p,
            Rect::from_center_size(square.center() - vec2(0.0, lift), vec2(g, g)),
            style::kind_name(class),
            c(color),
        );
        if let (Some(ext), true) = (style::badge(&e.display_name()), side >= 44.0) {
            let px = (side * 0.105).round().max(7.0);
            let text = self.galley(p, &ext, px, c(t.bg), BOLD);
            let bh = text.size().y + 2.0;
            let bw = text.size().x + bh * 0.7;
            let badge = Rect::from_min_size(pos2(square.left() + 1.0, square.bottom() - bh - side * 0.09), vec2(bw, bh));
            p.rect_filled(badge, if r > 0 { 2 } else { 0 }, c(color));
            p.galley(badge.center() - text.size() / 2.0, text, c(t.bg));
        }
        square
    }

    /// TIL-04: a folder in Files' way, filled with `folderFill` (THM-07).
    fn ui_look_folder(&self, p: &Painter, art: Rect, selected: bool, hover: bool) -> Rect {
        let t = &self.theme;
        let (x, y, w, h) = style::folder_box((art.left(), art.top(), art.width(), art.height()));
        let radius = style::folder_radius(look::radius(), w);
        let (outline, yb) = style::folder_outline(x, y, w, h, radius);
        let base = t.folder_fill();
        let fill = if selected {
            base.mix(t.accent, 0.3)
        } else if hover {
            base.mix(t.fg, 0.06)
        } else {
            base
        };
        let rad = radius.min(h * 0.075).min(w / 6.0);
        // The body, then the tab over it (the toolkit fills convex shapes only).
        let body = Rect::from_min_max(pos2(x, yb), pos2(x + w, y + h));
        let round = rad.round() as u8;
        p.rect_filled(
            body,
            egui::CornerRadius {
                nw: 0,
                ne: round,
                sw: round,
                se: round,
            },
            c(fill),
        );
        let (tab_w, tab_h) = (w * 0.34, h * 0.075);
        let slope = tab_h * 1.1;
        let tab = if rad > 0.0 {
            format!(
                "M{x} {}L{x} {}Q{x} {y} {} {y}L{} {y}Q{} {y} {} {}L{} {}Z",
                yb + 0.5,
                y + rad,
                x + rad,
                x + tab_w - rad,
                x + tab_w,
                x + tab_w + slope * 0.5,
                y + tab_h * 0.5,
                x + tab_w + slope,
                yb + 0.5
            )
        } else {
            format!("M{x} {}L{x} {y}L{} {y}L{} {}Z", yb + 0.5, x + tab_w, x + tab_w + slope, yb + 0.5)
        };
        for line in lineicons::flatten(&tab) {
            p.add(egui::Shape::convex_polygon(line.points, c(fill), Stroke::NONE));
        }
        if selected {
            for line in lineicons::flatten(&outline) {
                p.add(egui::Shape::closed_line(line.points, Stroke::new(1.5, c(t.accent))));
            }
        }
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }
}

/// The measures of the tiles of one frame (TIL-01, TIL-02).
pub(super) struct Measure {
    pub(super) icon: f32,
    pub(super) cell: egui::Vec2,
    pub(super) art: egui::Vec2,
    pub(super) line_h: f32,
    pub(super) detail_h: f32,
    pub(super) detail_px: f32,
    pub(super) char_w: f32,
    pub(super) text_px: f32,
}

impl Measure {
    /// TIL-13: the item in its cell, centred at the top.
    pub(super) fn item(&self, space: Rect, name_w: f32, lines: usize) -> Rect {
        let (w, h) = style::item_size(self.icon, (self.cell.x, self.cell.y), name_w, lines, self.line_h, self.char_w, self.detail_h);
        Rect::from_min_size(pos2(space.center().x - w / 2.0, space.top()), vec2(w, h))
    }
}
