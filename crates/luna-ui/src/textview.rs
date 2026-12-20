//! Un texto que se mira y del que se copia, de cualquier largo: solo se pintan las líneas que se
//! ven. El de las ventanas de git y el de la vista previa.

use crate::widgets::Look;
use egui::{vec2, Color32, FontId, Id, Key, Label, Modifiers, Rect, RichText, ScrollArea, Ui, UiBuilder};

pub struct Text {
    lines: Vec<String>,
    /// Lo que mide la más larga, en letras.
    wide: usize,
    /// Son cambios de git: con sus colores.
    diff: bool,
    syntax: Option<crate::preview_syntax::Spans>,
}

/// Qué teclas lo mueven.
#[derive(Clone, Copy, PartialEq)]
pub enum Keys {
    None,
    /// Re Pág, Av Pág, Inicio y Fin: las flechas son de quien lo enseña.
    Pages,
    All,
}

/// De una línea más larga que esto solo se enseña el principio.
const LONGEST: usize = 2000;

impl Text {
    pub fn new(lines: Vec<String>) -> Text {
        // Las letras chinas o japonesas ocupan el doble.
        let width = |l: &String| l.chars().take(LONGEST).map(|c| if c as u32 >= 0x2e80 { 2 } else if c == '\t' { 4 } else { 1 }).sum();
        Text { wide: lines.iter().map(width).max().unwrap_or(0), lines, diff: false, syntax: None }
    }

    pub fn diff(lines: Vec<String>) -> Text {
        Text { diff: true, ..Text::new(lines) }
    }

    pub fn code(lines: Vec<String>, syntax: Option<crate::preview_syntax::Spans>) -> Self {
        Self { syntax, ..Self::new(lines) }
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Los colores de los cambios son los del terminal (GIT-19).
    fn paint(&self, lk: &Look, text: &str) -> (FontId, Color32) {
        let ansi = |i: usize, other: Color32| lk.pal.ansi.map_or(other, |a| a[i]);
        let starts = |s: &str| self.diff && text.starts_with(s);
        let color = if starts("+++") || starts("---") || starts("diff ") || starts("commit ") {
            ansi(3, lk.pal.yellow)
        } else if starts("+") {
            ansi(2, lk.pal.green)
        } else if starts("-") {
            ansi(1, lk.pal.red)
        } else if starts("@@") {
            ansi(6, lk.accent)
        } else {
            lk.fg
        };
        (lk.mono(1.0), color)
    }

    /// Pinta el texto en `r`.
    pub fn show(&self, ui: &mut Ui, lk: &Look, r: Rect, id: Id, keys: Keys) {
        let font = lk.mono(1.0);
        let (letter, row) = ui.fonts_mut(|f| (f.glyph_width(&font, 'm'), f.row_height(&font)));
        let row = (row * 1.1).round();
        let mut child = ui.new_child(UiBuilder::new().max_rect(r).id_salt(id));
        child.set_clip_rect(r.intersect(ui.clip_rect()));
        ScrollArea::both().id_salt("texto").auto_shrink([false, false]).show_viewport(&mut child, |ui, view| {
            let n = self.lines.len();
            let size = vec2((self.wide as f32 * letter + 24.0).max(r.width()), n as f32 * row + 16.0);
            ui.set_min_size(size);
            scroll_keys(ui, keys, row, view.height(), size.y);
            let at = ui.max_rect().min + vec2(12.0, 8.0);
            let first = ((view.top() - 8.0) / row).floor().max(0.0) as usize;
            let last = (((view.bottom() - 8.0) / row).ceil().max(0.0) as usize).min(n);
            for (i, text) in self.lines.iter().enumerate().take(last).skip(first) {
                let spot = Rect::from_min_size(at + vec2(0.0, i as f32 * row), vec2(size.x, row));
                let (font, color) = self.paint(lk, text);
                let cut: String;
                let text = match text.char_indices().nth(LONGEST) {
                    Some((end, _)) => {
                        cut = format!("{}…", &text[..end]);
                        &cut
                    }
                    None => text,
                };
                ui.scope_builder(UiBuilder::new().max_rect(spot).id_salt(i).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                    if let Some(spans) = self.syntax.as_ref().and_then(|lines| lines.get(i)).filter(|_| text.len() == self.lines[i].len()) {
                        let colors = [lk.fg, lk.muted, lk.pal.green, lk.pal.yellow, lk.pal.magenta, lk.pal.cyan, lk.pal.blue];
                        let mut job = egui::text::LayoutJob::default();
                        for (range, ink) in spans {
                            job.append(&text[range.clone()], 0.0, egui::TextFormat::simple(font.clone(), colors.get(*ink as usize).copied().unwrap_or(lk.fg)));
                        }
                        ui.add(Label::new(job).selectable(true).extend())
                    } else {
                        ui.add(Label::new(RichText::new(text).font(font).color(color)).selectable(true).extend())
                    }
                });
            }
        });
    }
}

/// Dentro de algo que se desplaza: las teclas lo mueven. `row`: lo que mide una línea; `view`, lo
/// que se ve; y `all`, todo.
pub fn scroll_keys(ui: &mut Ui, keys: Keys, row: f32, view: f32, all: f32) {
    let page = (view - row).max(row);
    let list = [(Key::PageDown, page), (Key::PageUp, -page), (Key::Home, -all), (Key::End, all), (Key::ArrowDown, row), (Key::ArrowUp, -row)];
    let mine = &list[..match keys {
        Keys::None => 0,
        Keys::Pages => 4,
        Keys::All => 6,
    }];
    let step: f32 = ui.input_mut(|i| mine.iter().map(|(k, d)| d * i.count_and_consume_key(Modifiers::NONE, *k) as f32).sum());
    if step != 0.0 {
        ui.scroll_with_delta(vec2(0.0, -step));
    }
}
