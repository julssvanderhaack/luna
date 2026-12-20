//! Dibujo de la rejilla (TER-21…23): fondos agrupados en rectángulos y texto agrupado en
//! tramos del mismo estilo (un `Galley` por tramo, que egui guarda en caché).

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::Term;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2, pos2, vec2};

/// Colores del tema: fondo, texto, cursor, selección y los 16 ANSI.
#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub ansi: [Color32; 16],
    pub fg: Color32,
    pub bg: Color32,
    pub cursor: Color32,
    pub sel_bg: Color32,
    pub sel_fg: Color32,
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// 16 colores para tema oscuro (los del terminal de VS Code).
const DARK: [Color32; 16] = [
    hex(0x000000),
    hex(0xCD3131),
    hex(0x0DBC79),
    hex(0xE5E510),
    hex(0x2472C8),
    hex(0xBC3FBC),
    hex(0x11A8CD),
    hex(0xE5E5E5),
    hex(0x666666),
    hex(0xF14C4C),
    hex(0x23D18B),
    hex(0xF5F543),
    hex(0x3B8EEA),
    hex(0xD670D6),
    hex(0x29B8DB),
    hex(0xFFFFFF),
];

/// 16 colores para tema claro (legibles sobre blanco).
const LIGHT: [Color32; 16] = [
    hex(0x000000),
    hex(0xCD3131),
    hex(0x00A000),
    hex(0x949800),
    hex(0x0451A5),
    hex(0xBC05BC),
    hex(0x0598BC),
    hex(0x555555),
    hex(0x666666),
    hex(0xCD3131),
    hex(0x14A014),
    hex(0xA0A500),
    hex(0x0451A5),
    hex(0xBC05BC),
    hex(0x0598BC),
    hex(0x8A8A8A),
];

impl Palette {
    /// Paleta a partir del tema de egui (se recalcula cada fotograma: cambia en caliente).
    pub fn from_visuals(v: &egui::Visuals) -> Palette {
        let fg = v.text_color();
        Palette {
            ansi: if v.dark_mode { DARK } else { LIGHT },
            fg,
            bg: v.extreme_bg_color,
            cursor: fg,
            sel_bg: v.selection.bg_fill,
            sel_fg: v.selection.stroke.color,
        }
    }

    pub fn to_rgb_table(&self) -> [Rgb; 19] {
        let rgb = |c: Color32| Rgb { r: c.r(), g: c.g(), b: c.b() };
        let mut t = [Rgb { r: 0, g: 0, b: 0 }; 19];
        for (i, c) in self.ansi.iter().enumerate() {
            t[i] = rgb(*c);
        }
        t[16] = rgb(self.fg);
        t[17] = rgb(self.bg);
        t[18] = rgb(self.cursor);
        t
    }

    /// Color de una celda: primero lo que haya cambiado el programa (OSC 4/10/11), luego
    /// el tema; 16‥255 con el cubo y la rampa de grises de xterm.
    pub fn resolve(&self, c: Color, colors: &Colors) -> Color32 {
        let from = |rgb: Rgb| Color32::from_rgb(rgb.r, rgb.g, rgb.b);
        match c {
            Color::Spec(rgb) => from(rgb),
            Color::Indexed(i) => match colors[i as usize] {
                Some(rgb) => from(rgb),
                None => self.indexed(i),
            },
            Color::Named(n) => {
                if let Some(rgb) = colors[n] {
                    return from(rgb);
                }
                let i = n as usize;
                match n {
                    NamedColor::Foreground | NamedColor::BrightForeground => self.fg,
                    NamedColor::Background => self.bg,
                    NamedColor::Cursor => self.cursor,
                    NamedColor::DimForeground => dim(self.fg),
                    _ if i < 16 => self.ansi[i],
                    _ => {
                        // Dim* = 259‥266 → atenuado de 0‥7.
                        let base = i.saturating_sub(NamedColor::DimBlack as usize).min(7);
                        dim(self.ansi[base])
                    }
                }
            }
        }
    }

    fn indexed(&self, i: u8) -> Color32 {
        match i {
            0..=15 => self.ansi[i as usize],
            16..=231 => {
                let i = i - 16;
                let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                Color32::from_rgb(level(i / 36), level((i / 6) % 6), level(i % 6))
            }
            _ => {
                let g = 8 + (i - 232) * 10;
                Color32::from_rgb(g, g, g)
            }
        }
    }
}

fn dim(c: Color32) -> Color32 {
    Color32::from_rgb(
        (c.r() as u16 * 2 / 3) as u8,
        (c.g() as u16 * 2 / 3) as u8,
        (c.b() as u16 * 2 / 3) as u8,
    )
}

/// Estilo de un tramo de texto.
#[derive(Clone, Copy, PartialEq)]
struct Style {
    fg: Color32,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
}

/// Geometría de la rejilla en pantalla.
#[derive(Clone, Copy)]
pub struct Geometry {
    pub origin: Pos2,
    pub cell: Vec2,
}

impl Geometry {
    fn cell_rect(&self, row: usize, col: usize, width: usize) -> Rect {
        Rect::from_min_size(
            pos2(
                self.origin.x + col as f32 * self.cell.x,
                self.origin.y + row as f32 * self.cell.y,
            ),
            vec2(self.cell.x * width as f32, self.cell.y),
        )
    }
}

/// Pinta el contenido visible de `term`.
pub fn paint<T: alacritty_terminal::event::EventListener>(
    painter: &Painter,
    geo: Geometry,
    font: &FontId,
    term: &Term<T>,
    pal: &Palette,
    focused: bool,
) {
    let content = term.renderable_content();
    let offset = content.display_offset;
    let colors = content.colors;
    let selection = content.selection;
    let cursor = content.cursor;
    let grid = term.grid();
    let rows = grid.screen_lines();
    let cols = grid.columns();

    // Cursor visible: no oculto por el programa ni con la vista subida en el historial.
    let cursor_row = (cursor.shape != CursorShape::Hidden && offset == 0)
        .then(|| cursor.point.line.0)
        .filter(|l| *l >= 0 && (*l as usize) < rows)
        .map(|l| l as usize);
    let block_cursor = focused && cursor.shape == CursorShape::Block;

    let px = 1.0 / painter.ctx().pixels_per_point();
    let mut texts: Vec<(Pos2, std::sync::Arc<egui::Galley>, bool)> = Vec::new();

    for vrow in 0..rows {
        let line = Line(vrow as i32 - offset as i32);
        let row = &grid[line];
        let y = geo.origin.y + vrow as f32 * geo.cell.y;

        // Tramo de fondo en curso: (columna inicial, columnas, color).
        let mut bg_run: Option<(usize, usize, Color32)> = None;
        // Tramo de texto en curso.
        let mut text = String::new();
        let mut text_col = 0usize;
        let mut text_style: Option<Style> = None;

        let flush_bg = |run: &mut Option<(usize, usize, Color32)>| {
            if let Some((c0, n, color)) = run.take() {
                painter.rect_filled(geo.cell_rect(vrow, c0, n), 0.0, color);
            }
        };
        let mut flush_text = |text: &mut String, col: usize, style: Option<Style>| {
            let visible = |s: &Style, t: &str| s.underline || s.strike || t.chars().any(|c| c != ' ');
            if let Some(s) = style.filter(|s| !text.is_empty() && visible(s, text)) {
                let stroke = |on: bool| if on { Stroke::new(1.0, s.fg) } else { Stroke::NONE };
                let job = LayoutJob::single_section(
                    std::mem::take(text),
                    TextFormat {
                        font_id: font.clone(),
                        color: s.fg,
                        italics: s.italic,
                        underline: stroke(s.underline),
                        strikethrough: stroke(s.strike),
                        ..Default::default()
                    },
                );
                let galley = painter.layout_job(job);
                texts.push((pos2(geo.origin.x + col as f32 * geo.cell.x, y), galley, s.bold));
            }
            text.clear();
        };

        for col in 0..cols {
            let cell = &row[Column(col)];
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let wide = cell.flags.contains(Flags::WIDE_CHAR);
            let width = if wide { 2 } else { 1 };

            let mut fg = pal.resolve(cell.fg, colors);
            let mut bg = pal.resolve(cell.bg, colors);
            if cell.flags.contains(Flags::DIM) {
                fg = dim(fg);
            }
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if cell.flags.contains(Flags::HIDDEN) {
                fg = bg;
            }
            let point = Point::new(line, Column(col));
            if selection.is_some_and(|s| s.contains(point)) {
                bg = pal.sel_bg;
                fg = pal.sel_fg;
            }
            if block_cursor && cursor_row == Some(vrow) && cursor.point.column.0 == col {
                fg = bg;
                bg = pal.cursor;
            }

            // Fondo.
            if bg == pal.bg {
                flush_bg(&mut bg_run);
            } else {
                match &mut bg_run {
                    Some((c0, n, color)) if *color == bg && *c0 + *n == col => *n += width,
                    _ => {
                        flush_bg(&mut bg_run);
                        bg_run = Some((col, width, bg));
                    }
                }
            }

            // Texto.
            let style = Style {
                fg,
                bold: cell.flags.contains(Flags::BOLD),
                italic: cell.flags.contains(Flags::ITALIC),
                underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
                strike: cell.flags.contains(Flags::STRIKEOUT),
            };
            let c = if cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) { ' ' } else { cell.c };
            let zw = cell.zerowidth();
            if c.is_ascii() && !wide && zw.is_none() {
                if text_style != Some(style) {
                    flush_text(&mut text, text_col, text_style);
                    text_col = col;
                    text_style = Some(style);
                }
                text.push(c);
            } else {
                // Cada glifo no ASCII va en su celda: no descuadra la rejilla.
                flush_text(&mut text, text_col, text_style);
                text.push(c);
                if let Some(zw) = zw {
                    text.extend(zw.iter());
                }
                flush_text(&mut text, col, Some(style));
                text_style = None;
            }
        }
        flush_bg(&mut bg_run);
        flush_text(&mut text, text_col, text_style);
    }

    for (pos, galley, bold) in texts {
        if bold {
            painter.galley(pos + vec2(px, 0.0), galley.clone(), Color32::PLACEHOLDER);
        }
        painter.galley(pos, galley, Color32::PLACEHOLDER);
    }

    // Cursor sin foco o con otra forma.
    if let Some(vrow) = cursor_row {
        let col = cursor.point.column.0.min(cols.saturating_sub(1));
        let wide = grid[Line(vrow as i32)][Column(col)].flags.contains(Flags::WIDE_CHAR);
        let r = geo.cell_rect(vrow, col, if wide { 2 } else { 1 });
        let w = (2.0 * px).max(1.0);
        let thin = Stroke::new(px, pal.cursor);
        let dimmed = Stroke::new(1.0, pal.cursor.gamma_multiply(0.5));
        match (focused, cursor.shape) {
            (true, CursorShape::Block) | (_, CursorShape::Hidden) => {}
            (true, CursorShape::Beam) => {
                painter.rect_filled(Rect::from_min_size(r.min, vec2(w, r.height())), 0.0, pal.cursor);
            }
            (true, CursorShape::Underline) => {
                let bar = Rect::from_min_max(pos2(r.min.x, r.max.y - w), r.max);
                painter.rect_filled(bar, 0.0, pal.cursor);
            }
            (true, CursorShape::HollowBlock) => {
                painter.rect_stroke(r.shrink(px / 2.0), 0.0, thin, egui::StrokeKind::Inside);
            }
            (false, _) => {
                painter.rect_stroke(r.shrink(px / 2.0), 0.0, dimmed, egui::StrokeKind::Inside);
            }
        }
    }
}
