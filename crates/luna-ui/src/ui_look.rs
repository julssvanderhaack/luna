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
    /// ICO-10: the user Luna runs as, asked once.
    me: std::cell::OnceCell<(Option<u32>, Vec<u32>)>,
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
        text_px: points.map(ui_font::points_to_px),
        blink: ui_font::cursor_blink(&pairs),
        glyphs,
    }
}

impl App {
    /// ICO-01.
    pub(super) fn ui_look_style(&self) -> Style {
        Style::from_setting(luna_core::setkeys::int(&self.settings, Style::KEY))
    }

    /// THM-17, THM-21, THM-22: the size of the interface's text, in px: the
    /// desktop's when it gives one, otherwise the usual 12.
    /// Whole pixels, so the letters stay sharp (11 pt is 14.67 px: 15).
    pub(super) fn ui_text(&self) -> f32 {
        self.ui_look.text_px.map_or(TEXT, |px| px.round().max(6.0))
    }

    /// A size that is `usual` px with the usual text, in the same proportion
    /// to the text there is: every text follows the one size.
    pub(super) fn scaled(&self, usual: f32) -> f32 {
        let text = self.ui_text();
        if text == TEXT {
            usual
        } else {
            usual * text / TEXT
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
        let blink = self.ui_look.blink;
        // THM-22: the toolkit's own texts (menus, buttons, fields) too, and
        // back to the usual ones when the desktop gives no size.
        let sizes = [
            (egui::TextStyle::Body, FontId::proportional(self.scaled(12.0))),
            (egui::TextStyle::Button, FontId::proportional(self.scaled(12.0))),
            (egui::TextStyle::Small, FontId::proportional(self.scaled(10.0))),
            (egui::TextStyle::Heading, FontId::proportional(self.scaled(18.0))),
            (egui::TextStyle::Monospace, FontId::monospace(self.scaled(11.5))),
        ];
        ctx.all_styles_mut(|s| {
            for (style, font) in &sizes {
                s.text_styles.insert(style.clone(), font.clone());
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
        let Some(measure) = self.ui_look_measure(ui) else {
            return false;
        };
        let cell = measure.cell;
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

    /// TIL-01, TIL-02, TIL-13: the measures of the tiles of this frame;
    /// `None` unless `look/iconStyle` is 2 (the grouped view lays them out
    /// too, GRP-05).
    pub(super) fn ui_look_measure(&self, ui: &egui::Ui) -> Option<Measure> {
        if self.ui_look_style() != Style::Lines {
            return None;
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
        Some(Measure {
            icon,
            cell: vec2(cw, ch.round()),
            art: vec2(aw, ah),
            line_h,
            detail_h,
            detail_px,
            char_w,
            text_px,
        })
    }

    /// One tile in its cell `space`: the drawing, the name on up to two
    /// lines and the detail under it (TIL-03). The grouped view paints its
    /// items with it too (GRP-05); `at` tells them apart.
    pub(super) fn ui_look_tile(&mut self, ui: &mut egui::Ui, space: Rect, m: &Measure, e: &Entry, shown: &[Entry], at: (usize, usize)) {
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
        if !self.ui_look_readable(e) {
            self.ui_look_paint_unreadable(p, drawn, true); // TIL-11
        }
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
        let picture = std::cell::Cell::new(None);
        let paint = |p: &Painter, art: Rect, tex: &egui::TextureHandle| picture.set(Some(self.ui_look_picture(p, art, tex, e, selected, hover)));
        if self.ui_media_icon_with(p, art, e, &paint) {
            if let Some(drawn) = picture.get() {
                return drawn;
            }
            // TIL-07, TIL-09: the page of first lines, marked as the square of the others.
            let side = (art.height() * 0.94).min(art.width());
            let square = Rect::from_center_size(art.center(), vec2(side, side));
            if selected || hover {
                let corner = look::radius_small();
                if selected {
                    p.rect_filled(square, corner, alpha(t.accent, 40));
                }
                let (width, color) = if selected { (2.0, c(t.accent)) } else { (1.0, alpha(t.fg, 41)) };
                p.rect_stroke(square, corner, Stroke::new(width, color), egui::StrokeKind::Inside);
            }
            return square;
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

/// WIN-05, THM-30: the room around and between the cards, in px.
pub(super) const GAP: f32 = 6.0;

/// The bands of the window (WIN-02), each with its frame (`ui_look_band`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Band {
    Header,
    Tabs,
    Status,
    Jobs,
    Side,
    Center,
}

impl App {
    // ---- the modules together or as cards (WIN-05, THM-29, THM-30)

    /// `look/moduleGap`: 0 together, with thin lines between the bands
    /// (THM-29); 1 apart, every band a card (THM-30). Read every frame, so
    /// a change is seen at once.
    pub(super) fn ui_look_cards(&self) -> bool {
        luna_core::setkeys::int(&self.settings, "look/moduleGap") == 1
    }

    /// The frame of a band: `together` as it is with the modules together;
    /// as cards, fill `bg`, a border of 1 px `muted` and the radius R, with
    /// 6 px of window around (6, 6, 6 and, under the status bar, nothing:
    /// it keeps 2 px above it and no line, THM-30). The sidebar keeps its
    /// `bgDark` (requirements, doubt 15: its own sheet wins in Luna 1.5.1)
    /// and has 4 px inside; the middle is not a card, its panes are.
    pub(super) fn ui_look_band(&self, band: Band, together: egui::Frame) -> egui::Frame {
        if !self.ui_look_cards() {
            return together;
        }
        let t = &self.theme;
        let g = GAP as i8;
        let card = |inner: egui::Margin, outer: egui::Margin| {
            egui::Frame::NONE
                .fill(c(t.bg))
                .stroke(Stroke::new(1.0, c(t.muted)))
                .corner_radius(look::radius())
                .inner_margin(inner)
                .outer_margin(outer)
        };
        let above = egui::Margin {
            left: g,
            right: g,
            top: g,
            bottom: 0,
        };
        match band {
            Band::Header => card(
                egui::Margin {
                    left: 6,
                    right: 6,
                    top: 4,
                    bottom: 4,
                },
                above,
            ),
            Band::Tabs => card(egui::Margin::ZERO, above),
            Band::Jobs => card(egui::Margin::symmetric(8, 3), above),
            Band::Status => together.outer_margin(egui::Margin { top: 2, ..egui::Margin::ZERO }),
            Band::Side => card(egui::Margin::same(4), above).fill(c(t.bg_dark)),
            Band::Center => {
                let (left, right) = match (self.sidebar_shown(), self.sidebar_right) {
                    (false, _) => (g, g),
                    (true, true) => (g, 0),
                    (true, false) => (0, g),
                };
                egui::Frame::NONE.outer_margin(egui::Margin {
                    left,
                    right,
                    top: g,
                    bottom: 0,
                })
            }
        }
    }

    /// As cards, the window under them is `bgDark` (the gaps between them).
    pub(super) fn ui_look_window_back(&self, ui: &egui::Ui) {
        if self.ui_look_cards() {
            ui.painter().rect_filled(ui.max_rect(), 0.0, c(self.theme.bg_dark));
        }
    }

    /// WIN-60 as cards: what the sidebar's panel has around its rows (the
    /// window's 6 px, the gap of 6, the border and the 4 px inside, on
    /// both sides), so that the rows keep the width they ask for.
    pub(super) fn ui_look_side_extra(&self) -> f32 {
        if self.ui_look_cards() {
            2.0 * GAP + 2.0 * 4.0 + 2.0
        } else {
            0.0
        }
    }

    /// WIN-04, WIN-05: where the sidebar's divider is in its panel `r`:
    /// together, the line against the content; as cards, the middle of the
    /// gap (no line).
    pub(super) fn ui_look_side_edge(&self, r: Rect) -> f32 {
        let inset = if self.ui_look_cards() { GAP / 2.0 } else { 0.5 };
        if self.sidebar_right {
            r.left() + inset
        } else {
            r.right() - inset
        }
    }

    /// WIN-60: the sidebar's width when its divider is dragged to `asked`
    /// px from the window's edge (as cards, the card's outside up to the
    /// middle of the gap is not the sidebar's).
    pub(super) fn ui_look_side_asked(&self, asked: f32) -> f32 {
        asked - (self.ui_look_side_extra() - if self.ui_look_cards() { GAP / 2.0 } else { 0.0 })
    }

    /// THM-30: as cards, paints a card on `rect` and returns what is
    /// inside its border and `margin`; together, `rect` as it is.
    pub(super) fn ui_look_card(&self, p: &Painter, rect: Rect, margin: f32) -> Rect {
        if !self.ui_look_cards() {
            return rect;
        }
        let t = &self.theme;
        let line = Stroke::new(1.0, c(t.muted));
        p.add(egui::epaint::RectShape::new(rect, look::radius(), c(t.bg), line, egui::StrokeKind::Inside));
        rect.shrink(1.0 + margin)
    }

    /// WIN-53 as cards: a lone pane is a card with 3 px inside. `false`
    /// together (the pane fills the middle).
    pub(super) fn ui_look_lone_pane(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.ui_look_cards() {
            return false;
        }
        let whole = ui.available_rect_before_wrap();
        let body = self.ui_look_card(ui.painter(), whole, 3.0);
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("panel", 0usize)).max_rect(body));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        self.view(&mut child);
        ui.advance_cursor_after_rect(whole);
        true
    }

    /// WIN-54, THM-29, THM-30: the room around the two panes of a split
    /// tab and between them: 6 and 8 together; 0 and 6 as cards. As cards
    /// the middle is not filled: each pane fills its own card.
    pub(super) fn ui_look_split(&self) -> (f32, f32) {
        if self.ui_look_cards() {
            (0.0, GAP)
        } else {
            (6.0, 8.0)
        }
    }

    /// THM-30: a pane of a split tab is filled `bg` as cards.
    pub(super) fn ui_look_pane_back(&self, p: &Painter, rect: Rect) {
        if self.ui_look_cards() {
            p.rect_filled(rect, look::radius(), c(self.theme.bg));
        }
    }

    /// The header's fields as cards: the path bar and the groups of
    /// buttons go `bgDark` on the `bg` card (THM-30); together, `bg`.
    pub(super) fn ui_look_field(&self) -> Color32 {
        c(if self.ui_look_cards() { self.theme.bg_dark } else { self.theme.bg })
    }

    // ---- thumbnails on tiles (TIL-05, TIL-06)

    /// TIL-05, TIL-06: a thumbnail in the box `art` of a tile: whole and
    /// centred; a video fills the box (3 % less above and below), cut to
    /// it, with a play mark on a plate. Rounded corners; a border when
    /// under the pointer or selected, around the picture. Returns what it
    /// covers.
    fn ui_look_picture(&self, p: &Painter, art: Rect, tex: &egui::TextureHandle, e: &Entry, selected: bool, hover: bool) -> Rect {
        let t = &self.theme;
        let video = super::ui_media::mime_of(e).starts_with("video/");
        let space = if video { art.shrink2(vec2(0.0, art.height() * 0.03)) } else { art };
        let (_, drawn, uv) = picture_rects(space, tex.resolution(), video);
        let corner = style::tile_radius(look::radius(), drawn.width().min(drawn.height()));
        p.add(egui::epaint::RectShape::filled(drawn, corner, Color32::WHITE).with_texture(tex.id(), uv));
        if video {
            let s = (drawn.height() * 0.33).max(14.0);
            let plate = Rect::from_center_size(drawn.center(), vec2(s, s));
            p.rect_filled(plate, style::tile_radius(look::radius(), s), alpha(t.bg, 184));
            let g = (s * 0.56).round().max(8.0);
            lineicons::paint(p, Rect::from_center_size(plate.center(), vec2(g, g)), "play", c(t.fg));
        }
        if selected || hover {
            let (width, color) = if selected { (2.5, c(t.accent)) } else { (1.0, alpha(t.fg, 89)) };
            p.rect_stroke(drawn, corner, Stroke::new(width, color), egui::StrokeKind::Inside);
        }
        drawn
    }

    // ---- «no read permission» (ICO-10, TIL-11)

    /// ICO-10: may the user read the item? From what the listing already
    /// has (bits and owner); an administrator's folder reads everything.
    pub(super) fn ui_look_readable(&self, e: &Entry) -> bool {
        let (me, groups) = self
            .ui_look
            .me
            .get_or_init(|| (luna_platform::perms::current_uid(), luna_platform::perms::current_groups()));
        luna_core::admin::is(&e.path) || e.readable_by(*me, groups)
    }

    /// ICO-10: the emblem over an item's icon in `rect`, if it cannot be read.
    pub(super) fn ui_look_unreadable(&self, p: &Painter, rect: Rect, e: &Entry) {
        if !self.ui_look_readable(e) {
            self.ui_look_paint_unreadable(p, rect, false);
        }
    }

    /// ICO-10, TIL-11: a red disc with a rim and an X of the background
    /// colour, round ends, at the lower right of `icon`.
    fn ui_look_paint_unreadable(&self, p: &Painter, icon: Rect, tile: bool) {
        let t = &self.theme;
        let (x, y, d) = style::unreadable_disc((icon.left(), icon.top(), icon.width(), icon.height()), tile);
        let disc = Rect::from_min_size(pos2(x, y), vec2(d, d));
        let rim = (d * 0.09).max(1.0);
        p.circle(disc.center(), (d - rim) / 2.0, c(t.red), Stroke::new(rim, c(t.bg)));
        let (inset, width) = (d * 0.31, (d * 0.14).max(1.2));
        let lines = [
            (disc.min + vec2(inset, inset), disc.max - vec2(inset, inset)),
            (pos2(disc.right() - inset, disc.top() + inset), pos2(disc.left() + inset, disc.bottom() - inset)),
        ];
        for (a, b) in lines {
            p.line_segment([a, b], Stroke::new(width, c(t.bg)));
            p.circle_filled(a, width / 2.0, c(t.bg));
            p.circle_filled(b, width / 2.0, c(t.bg));
        }
    }

    // ---- special folders and places (ICO-23, ICO-24)

    /// ICO-23: the kind of place of a folder (`home`, `documents`, …,
    /// `trash`), only by its exact path; the user's folders are those of
    /// the sidebar's «Lugares».
    pub(super) fn ui_look_special(&self, e: &Entry) -> Option<&'static str> {
        e.is_dir.then(|| self.ui_look_special_path(&e.path, e.items)).flatten()
    }

    /// ICO-23 for a folder's path (`items`: how many it has, for the trash).
    fn ui_look_special_path(&self, path: &Path, items: Option<u64>) -> Option<&'static str> {
        let xdg: Vec<(&'static str, &Path)> = self
            .places
            .iter()
            .filter_map(|place| {
                let kind = match place.kind {
                    PlaceKind::Home => "home",
                    PlaceKind::Desktop => "desktop",
                    PlaceKind::Documents => "documents",
                    PlaceKind::Downloads => "downloads",
                    PlaceKind::Music => "music",
                    PlaceKind::Pictures => "pictures",
                    PlaceKind::Videos => "videos",
                    PlaceKind::Computer => return None,
                };
                Some((kind, place.path.as_path()))
            })
            .collect();
        style::special_kind(path, self.home.as_deref(), &xdg, self.trash.as_deref(), items)
    }

    /// ICO-23, ICO-24: paints a special folder's own icon in every style
    /// and says so; `false` for any other item (or, in style 0, when the
    /// icon theme has none of its names: then it is a folder).
    pub(super) fn ui_look_place_icon(&self, p: &Painter, rect: Rect, e: &Entry) -> bool {
        let Some(kind) = self.ui_look_special(e) else { return false };
        let accent = if e.hidden { alpha(self.theme.accent, 140) } else { c(self.theme.accent) };
        self.ui_look_place(p, rect, kind, accent)
    }

    /// ICO-24: the icon of a place: the theme's (style 0), the glyph in
    /// `color` (style 1, the lines without a Nerd Font) or the drawing of
    /// the same name, else a folder (style 2).
    fn ui_look_place(&self, p: &Painter, rect: Rect, kind: &str, color: Color32) -> bool {
        match self.ui_look_style() {
            Style::Theme => self.icons.paint(p, rect, style::place_theme_names(kind), None),
            Style::Glyphs if self.ui_look_place_glyph(p, rect, kind, color) => true,
            _ => {
                lineicons::paint(p, rect, Self::ui_look_place_line(kind), color);
                true
            }
        }
    }

    fn ui_look_place_glyph(&self, p: &Painter, rect: Rect, kind: &str, color: Color32) -> bool {
        if !self.ui_look.glyphs {
            return false;
        }
        let ch = style::place_glyph(kind);
        let font = FontId::new(style::glyph_px(rect.height()), FontFamily::Name(fonts::GLYPHS.into()));
        if !p.ctx().fonts_mut(|f| f.has_glyph(&font, ch)) {
            return false;
        }
        p.text(rect.center(), Align2::CENTER_CENTER, ch, font, color);
        true
    }

    /// ICO-24: the drawing of a place in style 2: its own, else a folder.
    fn ui_look_place_line(kind: &str) -> &str {
        if lineicons::path(kind, true).is_empty() {
            "folder"
        } else {
            kind
        }
    }

    /// ICO-24: the line drawing of a folder in a menu or a list of
    /// folders: its place's if it is a special one (ICO-23), else a folder.
    /// A folder's icon where menus list places: the kind of place it is (or
    /// a folder), in the icon style and the accent (ICO-19).
    pub(super) fn ui_look_folder_icon(&self, p: &Painter, rect: Rect, path: &Path) {
        let kind = self.ui_look_special_path(path, None).unwrap_or("folder");
        let accent = c(self.theme.accent);
        if !self.ui_look_place(p, rect, kind, accent) {
            lineicons::paint(p, rect, Self::ui_look_place_line(kind), accent);
        }
    }

    /// PATH-08, ICO-24: the icon of the first step of the path bar: a
    /// place (home, the disk, the trash, a server, recent, starred) in the
    /// icon style, in the accent; anything else (the administrator's lock)
    /// is drawn in `fg` as before.
    pub(super) fn ui_look_crumb_icon(&self, p: &Painter, rect: Rect, icon: &str, fg: Color32) {
        let kind = if icon == "star" { "starred" } else { icon };
        if style::place_theme_names(kind) == ["folder"] || !self.ui_look_place(p, rect, kind, c(self.theme.accent)) {
            lineicons::paint(p, rect, icon, fg);
        }
    }
}

/// TIL-05: a picture of `size` px in `space`: where it is drawn whole
/// (`target`), the part of it that shows and which part of the texture
/// that is. A photo shows whole; a video (`crop`) fills `space`, cut.
pub(super) fn picture_rects(space: Rect, size: [usize; 2], crop: bool) -> (Rect, Rect, Rect) {
    let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let (sx, sy) = (space.width() / w, space.height() / h);
    let s = if crop { sx.max(sy) } else { sx.min(sy) };
    let target = Rect::from_center_size(space.center(), vec2(w * s, h * s));
    let drawn = target.intersect(space);
    let uv = Rect::from_min_max(
        pos2((drawn.left() - target.left()) / target.width(), (drawn.top() - target.top()) / target.height()),
        pos2(
            (drawn.right() - target.left()) / target.width(),
            (drawn.bottom() - target.top()) / target.height(),
        ),
    );
    (target, drawn, uv)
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
