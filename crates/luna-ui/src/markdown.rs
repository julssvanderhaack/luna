//! Un texto Markdown con su formato (PRV-39): se pone en columna una vez y luego solo se pinta lo
//! que se ve.

use crate::lineicons::{self, Icon};
use crate::textview::{scroll_keys, Keys};
use crate::widgets::Look;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{pos2, vec2, CursorIcon, Galley, Id, Label, OpenUrl, Painter, Pos2, Rect, ScrollArea, Stroke, StrokeKind, Ui, UiBuilder, Vec2};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::ops::Range;
use std::sync::Arc;

/// Unas letras seguidas con el mismo aspecto.
#[derive(Debug, Clone, Default, PartialEq)]
struct Span {
    text: String,
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    /// A dónde lleva, si es un enlace.
    link: Option<Arc<str>>,
}

/// Lo que va delante de un elemento de una lista.
#[derive(Debug, Clone, PartialEq)]
enum Mark {
    /// A qué nivel está.
    Bullet(usize),
    Number(u64),
    Task(bool),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Indent {
    List,
    Quote,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Text,
    Heading(u8),
    Code,
    Rule,
    /// Las filas de la tabla, con la cabecera primero.
    Table(Vec<Alignment>, Vec<Vec<Vec<Span>>>),
}

#[derive(Debug, Clone, PartialEq)]
struct Block {
    kind: Kind,
    inside: Vec<Indent>,
    mark: Option<Mark>,
    spans: Vec<Span>,
    /// En una lista sin líneas en blanco, todo va más junto.
    tight: bool,
}

/// Un trozo ya colocado, respecto a la esquina del texto.
struct Part {
    at: Pos2,
    galley: Arc<Galley>,
    /// Qué letras son un enlace, y a dónde.
    links: Vec<(Range<usize>, Arc<str>)>,
}

struct Laid {
    block: usize,
    top: f32,
    bottom: f32,
    left: f32,
    right: f32,
    parts: Vec<Part>,
    /// En una tabla, dónde acaba cada fila.
    lines: Vec<f32>,
}

pub struct Doc {
    blocks: Vec<Block>,
    /// Para qué ancho, letra y colores está puesto.
    laid: Option<((i32, String), Vec<Laid>)>,
}

impl Doc {
    pub fn new(text: &str) -> Doc {
        let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
        let mut b = Builder::default();
        Parser::new_ext(text, options).for_each(|e| b.event(e));
        b.flush(Kind::Text);
        Doc { blocks: b.blocks, laid: None }
    }

    pub fn show(&mut self, ui: &mut Ui, lk: &Look, r: Rect, id: Id, keys: Keys) {
        let mut child = ui.new_child(UiBuilder::new().max_rect(r).id_salt(id));
        child.set_clip_rect(r.intersect(ui.clip_rect()));
        let (side, top) = ((lk.size * 1.2).round(), (lk.size * 0.8).round());
        let width = (r.width() - side * 2.0 - 8.0).max(80.0);
        let want = (width as i32, format!("{:?}{:?}{:?}", lk.font(1.0), lk.fg, lk.accent));
        if self.laid.as_ref().map(|l| &l.0) != Some(&want) {
            self.laid = Some((want, self.lay(ui.painter(), lk, width)));
        }
        let Some((_, laid)) = &self.laid else { return };
        let all = laid.last().map_or(0.0, |l| l.bottom) + top * 2.0;
        ScrollArea::vertical().id_salt("markdown").auto_shrink([false, false]).show_viewport(&mut child, |ui, view| {
            ui.set_width(ui.available_width());
            ui.set_height(all);
            scroll_keys(ui, keys, lk.size * 3.0, view.height(), all);
            let origin = ui.max_rect().min + vec2(side, top);
            let (from, to) = (view.top() - top, view.bottom() - top);
            let first = laid.partition_point(|l| l.bottom < from);
            for l in laid[first..].iter().take_while(|l| l.top <= to) {
                self.frame(ui.painter(), lk, l, origin);
                let seen = l.parts.iter().enumerate().filter(|(_, p)| p.at.y <= to && p.at.y + p.galley.size().y >= from);
                for (i, p) in seen {
                    part(ui, lk, p, origin, (l.block, i));
                }
            }
        });
    }

    /// Lo que no son letras: la caja del código, las rayas de las citas y las tablas, las viñetas.
    fn frame(&self, p: &Painter, lk: &Look, l: &Laid, origin: Pos2) {
        let b = &self.blocks[l.block];
        let o = origin.to_vec2();
        let mut x = 0.0;
        for i in &b.inside {
            if *i == Indent::Quote {
                let bar = Rect::from_min_max(pos2(x, l.top - 2.0), pos2(x + 3.0, l.bottom + 2.0)).translate(o);
                p.rect_filled(bar, 0.0, lk.border);
            }
            x += step(lk, *i);
        }
        let area = Rect::from_min_max(pos2(l.left, l.top), pos2(l.right, l.bottom)).translate(o);
        match &b.kind {
            Kind::Code => {
                p.rect_filled(area, lk.radius.min(6.0), lk.raised);
            }
            Kind::Rule => {
                p.hline(area.x_range(), area.center().y, Stroke::new(1.0, lk.border));
            }
            Kind::Heading(1 | 2) => {
                p.hline(area.x_range(), area.bottom(), Stroke::new(1.0, lk.border));
            }
            Kind::Table(..) => {
                let head = area.with_max_y(origin.y + l.lines.first().copied().unwrap_or(l.bottom));
                p.rect_filled(head, 0.0, lk.raised);
                for y in &l.lines {
                    p.hline(area.x_range(), origin.y + y, Stroke::new(1.0, lk.border));
                }
                p.rect_stroke(area, 0.0, Stroke::new(1.0, lk.border), StrokeKind::Inside);
            }
            _ => {}
        }
        let (Some(mark), Some(text)) = (&b.mark, l.parts.first()) else { return };
        let y = origin.y + text.at.y + text.galley.rows.first().map_or(lk.size, |r| r.rect().height()) * 0.5;
        let c = pos2(origin.x + l.left - lk.size * 0.85, y);
        match mark {
            Mark::Number(n) => {
                p.text(pos2(origin.x + l.left - lk.size * 0.45, y), egui::Align2::RIGHT_CENTER, format!("{n}."), lk.font(1.0), lk.muted);
            }
            Mark::Bullet(level) => {
                let s = lk.size * 0.18;
                match level % 3 {
                    0 => p.circle_filled(c, s, lk.muted),
                    1 => p.circle_stroke(c, s, Stroke::new(1.0, lk.muted)),
                    _ => p.rect_filled(Rect::from_center_size(c, Vec2::splat(s * 1.8)), 0.0, lk.muted),
                };
            }
            Mark::Task(done) => {
                let box_ = Rect::from_center_size(c, Vec2::splat(lk.size * 0.85));
                p.rect_stroke(box_, lk.radius.min(3.0), Stroke::new(1.0, if *done { lk.accent } else { lk.muted }), StrokeKind::Inside);
                if *done {
                    lineicons::draw(p, c, lk.size * 0.7, Icon::Check, lk.accent);
                }
            }
        }
    }

    fn lay(&self, p: &Painter, lk: &Look, width: f32) -> Vec<Laid> {
        let (mut out, mut y, em) = (Vec::new(), 0.0, lk.size);
        for (n, b) in self.blocks.iter().enumerate() {
            let left: f32 = b.inside.iter().map(|i| step(lk, *i)).sum();
            let room = (width - left).max(60.0);
            y += if n == 0 { 0.0 } else { (em * match b.kind {
                Kind::Heading(_) => 1.2,
                _ if b.tight => 0.25,
                _ => 0.75,
            }).round() };
            let mut l = Laid { block: n, top: y, bottom: y, left, right: left + room, parts: Vec::new(), lines: Vec::new() };
            let pad = match &b.kind {
                Kind::Code => (em * 0.7).round(),
                _ => 0.0,
            };
            match &b.kind {
                Kind::Rule => l.bottom += em,
                Kind::Table(aligns, rows) => table(p, lk, aligns, rows, &mut l),
                kind => {
                    let (galley, links) = letters(p, lk, &b.spans, kind, room - pad * 2.0);
                    l.bottom += galley.size().y + pad * 2.0;
                    if matches!(kind, Kind::Heading(1 | 2)) {
                        l.bottom += (em * 0.35).round();
                    }
                    l.parts.push(Part { at: pos2(left + pad, y + pad), galley, links });
                }
            }
            y = l.bottom;
            out.push(l);
        }
        out
    }

    #[cfg(test)]
    pub fn text(&self) -> Vec<String> {
        self.blocks.iter().map(|b| b.spans.iter().map(|s| s.text.as_str()).collect()).collect()
    }
}

/// Lo que entra cada lista o cada cita.
fn step(lk: &Look, i: Indent) -> f32 {
    (lk.size * if i == Indent::List { 1.7 } else { 1.1 }).round()
}

/// Coloca unas letras, y dice cuáles son enlaces.
fn letters(p: &Painter, lk: &Look, spans: &[Span], kind: &Kind, width: f32) -> (Arc<Galley>, Vec<(Range<usize>, Arc<str>)>) {
    let (mut job, mut links, mut n) = (LayoutJob::default(), Vec::new(), 0);
    job.wrap = TextWrapping { max_width: width, ..Default::default() };
    let k = match kind {
        Kind::Heading(1) => 1.75,
        Kind::Heading(2) => 1.45,
        Kind::Heading(3) => 1.2,
        Kind::Heading(_) => 1.05,
        _ => 1.0,
    };
    let head = matches!(kind, Kind::Heading(_));
    for s in spans {
        let whole = *kind == Kind::Code;
        let mut f = TextFormat::simple(if s.code || whole { lk.mono(k * 0.95) } else if s.bold || head { lk.bold(k) } else { lk.font(k) }, lk.fg);
        // Un poco de aire entre las líneas, menos en el código.
        f.line_height = (!whole).then(|| (lk.size * k * 1.5).round());
        f.italics = s.italic;
        if s.code && !whole {
            f.background = lk.raised;
        }
        if s.strike {
            f.strikethrough = Stroke::new(1.0, lk.fg);
        }
        let len = s.text.chars().count();
        if let Some(to) = &s.link {
            f.color = lk.accent;
            f.underline = Stroke::new(1.0, lk.accent);
            links.push((n..n + len, to.clone()));
        }
        n += len;
        job.append(&s.text, 0.0, f);
    }
    (p.layout_job(job), links)
}

fn table(p: &Painter, lk: &Look, aligns: &[Alignment], rows: &[Vec<Vec<Span>>], l: &mut Laid) {
    let (px, py) = ((lk.size * 0.8).round(), (lk.size * 0.35).round());
    let n = rows.iter().map(Vec::len).max().unwrap_or(0);
    let room = l.right - l.left;
    let bold = |cell: &Vec<Span>, head: bool| -> Vec<Span> { cell.iter().map(|s| Span { bold: s.bold || head, ..s.clone() }).collect() };
    // Cada columna, lo que pida; y si no caben, las anchas ceden.
    let mut w = vec![0.0f32; n];
    for (i, row) in rows.iter().enumerate() {
        for (k, cell) in row.iter().enumerate() {
            w[k] = w[k].max(letters(p, lk, &bold(cell, i == 0), &Kind::Text, f32::INFINITY).0.size().x + px * 2.0 + 1.0);
        }
    }
    let fair = room / n.max(1) as f32;
    let (small, big): (f32, f32) = w.iter().fold((0.0, 0.0), |(s, b), w| if *w <= fair { (s + w, b) } else { (s, b + w) });
    if small + big > room {
        w.iter_mut().filter(|w| **w > fair).for_each(|w| *w *= ((room - small) / big).max(0.05));
    }
    l.right = l.left + w.iter().sum::<f32>();
    for (i, row) in rows.iter().enumerate() {
        let (mut x, mut h) = (l.left, 0.0f32);
        for (k, cell) in row.iter().enumerate() {
            let (galley, links) = letters(p, lk, &bold(cell, i == 0), &Kind::Text, (w[k] - px * 2.0).max(8.0));
            let free = (w[k] - px * 2.0 - galley.size().x).max(0.0);
            let shift = match aligns.get(k) {
                Some(Alignment::Right) => free,
                Some(Alignment::Center) => free * 0.5,
                _ => 0.0,
            };
            h = h.max(galley.size().y);
            l.parts.push(Part { at: pos2(x + px + shift, l.bottom + py), galley, links });
            x += w[k];
        }
        l.bottom += h + py * 2.0;
        l.lines.push(l.bottom);
    }
}

/// ¿Se puede abrir al pulsarlo? Solo páginas y correos: nada que esté en este equipo.
fn safe(link: &str) -> bool {
    let l = link.trim_start().to_lowercase();
    ["http://", "https://", "mailto:"].iter().any(|s| l.starts_with(s))
}

/// Las letras de un trozo, que se pueden copiar, y sus enlaces.
fn part(ui: &mut Ui, lk: &Look, p: &Part, origin: Pos2, id: (usize, usize)) {
    let spot = Rect::from_min_size(p.at + origin.to_vec2(), p.galley.size());
    let resp = ui
        .scope_builder(UiBuilder::new().max_rect(spot).id_salt(id).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
            ui.visuals_mut().override_text_color = Some(lk.fg);
            ui.add(Label::new(p.galley.clone()).selectable(true))
        })
        .inner;
    if p.links.is_empty() {
        return;
    }
    let Some(at) = resp.hover_pos() else { return };
    let letter = p.galley.cursor_from_pos(at - spot.min).index;
    let Some((_, to)) = p.links.iter().find(|(r, _)| r.contains(&letter.0)) else { return };
    let opens = safe(to);
    if opens {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if resp.clicked() {
            ui.ctx().open_url(OpenUrl::new_tab(to));
        }
    }
    resp.on_hover_text_at_pointer(to.as_ref());
}

/// Junta lo que va diciendo el lector en bloques.
#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    spans: Vec<Span>,
    look: Span,
    /// Cuántos hay abiertos de cada uno: pueden ir unos dentro de otros.
    bold: usize,
    italic: usize,
    strike: usize,
    inside: Vec<Indent>,
    /// El número que toca en cada lista abierta, si es de números.
    lists: Vec<Option<u64>>,
    mark: Option<Mark>,
    /// Se ha visto un párrafo en la lista: lleva líneas en blanco.
    loose: bool,
    table: Option<(Vec<Alignment>, Vec<Vec<Vec<Span>>>)>,
    html: String,
}

impl Builder {
    fn event(&mut self, e: Event) {
        match e {
            Event::Start(t) => self.start(t),
            Event::End(t) => self.end(t),
            Event::Text(t) => self.add(&t, false),
            Event::Code(t) => self.add(&t, true),
            Event::SoftBreak => self.add(" ", false),
            Event::HardBreak => self.add("\n", false),
            Event::Rule => {
                self.flush(Kind::Text);
                self.push(Kind::Rule, Vec::new());
            }
            Event::TaskListMarker(done) => self.mark = Some(Mark::Task(done)),
            Event::InlineHtml(t) => {
                let tag = t.trim_start_matches('<').to_lowercase();
                if tag.starts_with("br") {
                    self.add("\n", false);
                }
            }
            Event::Html(t) => self.html += &t,
            _ => {}
        }
    }

    fn add(&mut self, text: &str, code: bool) {
        let s = Span { text: text.into(), code, bold: self.bold > 0, italic: self.italic > 0, strike: self.strike > 0, link: self.look.link.clone() };
        self.spans.push(s);
    }

    fn start(&mut self, t: Tag) {
        match t {
            Tag::Strong => self.bold += 1,
            Tag::Emphasis => self.italic += 1,
            Tag::Strikethrough => self.strike += 1,
            Tag::Link { dest_url, .. } => self.look.link = Some(dest_url.as_ref().into()),
            // De una imagen se lee su descripción.
            Tag::Image { .. } => self.italic += 1,
            Tag::Table(a) => {
                self.flush(Kind::Text);
                self.table = Some((a, Vec::new()));
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(t) = &mut self.table {
                    t.1.push(Vec::new());
                }
            }
            Tag::TableCell => self.spans.clear(),
            Tag::BlockQuote(_) => {
                self.flush(Kind::Text);
                self.inside.push(Indent::Quote);
            }
            Tag::List(from) => {
                self.flush(Kind::Text);
                self.lists.push(from);
                self.inside.push(Indent::List);
            }
            Tag::Item => {
                let level = self.lists.len().saturating_sub(1);
                self.loose = false;
                self.mark = Some(match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        Mark::Number(*n - 1)
                    }
                    _ => Mark::Bullet(level),
                });
            }
            Tag::Paragraph => {
                self.flush(Kind::Text);
                self.loose = true;
            }
            Tag::CodeBlock(CodeBlockKind::Indented | CodeBlockKind::Fenced(_)) | Tag::Heading { .. } | Tag::MetadataBlock(_) => self.flush(Kind::Text),
            Tag::HtmlBlock => {
                self.flush(Kind::Text);
                self.html.clear();
            }
            _ => {}
        }
    }

    fn end(&mut self, t: TagEnd) {
        match t {
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Emphasis | TagEnd::Image => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strikethrough => self.strike = self.strike.saturating_sub(1),
            TagEnd::Link => self.look.link = None,
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.spans);
                if let Some(row) = self.table.as_mut().and_then(|t| t.1.last_mut()) {
                    row.push(cell);
                }
            }
            TagEnd::Table => {
                if let Some((a, rows)) = self.table.take() {
                    self.push(Kind::Table(a, rows), Vec::new());
                }
            }
            TagEnd::Paragraph => self.flush(Kind::Text),
            TagEnd::Heading(level) => self.flush(Kind::Heading(match level {
                HeadingLevel::H1 => 1,
                HeadingLevel::H2 => 2,
                HeadingLevel::H3 => 3,
                _ => 4,
            })),
            TagEnd::CodeBlock | TagEnd::MetadataBlock(_) => {
                if let Some(s) = self.spans.last_mut() {
                    s.text.truncate(s.text.trim_end().len());
                }
                self.flush(Kind::Code);
            }
            TagEnd::Item => {
                self.flush(Kind::Text);
                self.mark = None;
            }
            TagEnd::List(_) | TagEnd::BlockQuote(_) => {
                self.flush(Kind::Text);
                self.inside.pop();
                if matches!(t, TagEnd::List(_)) {
                    self.lists.pop();
                }
            }
            TagEnd::HtmlBlock => {
                let text = plain(&std::mem::take(&mut self.html));
                if !text.is_empty() {
                    self.add(&text, false);
                    self.flush(Kind::Text);
                }
            }
            _ => {}
        }
    }

    /// Cierra lo que se estaba escribiendo.
    fn flush(&mut self, kind: Kind) {
        let spans = std::mem::take(&mut self.spans);
        if spans.iter().any(|s| !s.text.trim().is_empty()) {
            self.push(kind, spans);
        }
    }

    fn push(&mut self, kind: Kind, spans: Vec<Span>) {
        let tight = self.inside.last() == Some(&Indent::List) && !self.loose;
        self.blocks.push(Block { kind, inside: self.inside.clone(), mark: self.mark.take(), spans, tight });
    }
}

/// Lo que se lee de un trozo de HTML: lo que no son etiquetas ni comentarios.
fn plain(html: &str) -> String {
    let (mut out, mut rest) = (String::new(), html);
    while let Some(i) = rest.find('<') {
        out += &rest[..i];
        let end = if rest[i..].starts_with("<!--") { rest[i..].find("-->").map(|e| e + 3) } else { rest[i..].find('>').map(|e| e + 1) };
        let Some(end) = end else { return out.trim().into() };
        if rest[i..].to_lowercase().starts_with("<br") {
            out.push('\n');
        }
        rest = &rest[i + end..];
    }
    out += rest;
    let lines: Vec<&str> = out.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines.join("\n").replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}
