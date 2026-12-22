//! Las columnas de las listas (PAN-39…41) y las de la vista Columnas (PAN-43): cuáles caben, en
//! qué orden van y lo que miden. Un título ordena por él al pulsarlo y cambia de sitio al
//! arrastrarlo; la raya que separa dos se arrastra para repartir el ancho y, con doble clic, lo
//! ajusta a lo que se lee. Vale para toda la ventana y, como en la versión en C, no se guarda.

use crate::app::{Action, LunaApp};
use crate::lineicons::{self, Icon};
use crate::pane::Pane;
use crate::theme::{alpha, mono_font};
use crate::widgets::{line, text_w, Look};
use egui::{pos2, vec2, CursorIcon, FontId, Key, PointerButton, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo};
use luna_core::format::{self, DateStyle};
use luna_core::i18n::tr;
use luna_core::view::SortColumn;
use luna_core::{Entry, Location};
use std::ops::Range;

/// Lo que le queda al nombre, como poco, si hay otras columnas (PAN-40).
const NAME: f32 = 200.0;
/// Lo menos que mide cualquier otra.
const LEAST: f32 = 48.0;
/// Las de la vista Columnas: lo que miden de primeras y entre cuánto pueden estar.
const STEP: f32 = 260.0;
const STEPS: std::ops::RangeInclusive<f32> = 120.0..=800.0;
/// La zona por la que se coge una raya.
const GRIP: f32 = 8.0;
/// Lo que va a los lados de un título, con su flecha.
const TITLE: f32 = 32.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Col {
    Name,
    Location,
    Size,
    Type,
    Modified,
    Attrs,
}

impl Col {
    const REST: [Col; 5] = [Col::Location, Col::Size, Col::Type, Col::Modified, Col::Attrs];

    fn sort(self) -> SortColumn {
        match self {
            Col::Name => SortColumn::Name,
            Col::Size => SortColumn::Size,
            Col::Type => SortColumn::Type,
            Col::Modified => SortColumn::Modified,
            Col::Attrs => SortColumn::Attributes,
            Col::Location => SortColumn::Location,
        }
    }

    /// Lo que mide de primeras con la letra de siempre (la del nombre, lo que queda).
    fn usual(self) -> f32 {
        match self {
            Col::Name => 0.0,
            Col::Location => 220.0,
            Col::Size => 104.0,
            Col::Type | Col::Modified => 150.0,
            Col::Attrs => 96.0,
        }
    }

    fn title(self, in_trash: bool) -> String {
        match self {
            Col::Name => tr("Nombre"),
            Col::Location if in_trash => tr("Ubicación original"),
            Col::Location => tr("Ubicación"),
            Col::Size => tr("Tamaño"),
            Col::Type => tr("Tipo"),
            Col::Modified if in_trash => tr("Eliminado"),
            Col::Modified => tr("Modificado"),
            Col::Attrs => tr("Atributos"),
        }
    }
}

/// Una columna de una lista, con su ancho de ahora.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shown {
    pub col: Col,
    pub w: f32,
}

/// En qué orden van las que siguen al nombre y los anchos puestos a mano, medidos con la letra
/// de siempre (crecen con ella, como los demás).
#[derive(Clone, PartialEq, Debug)]
struct Layout {
    order: [Col; 5],
    widths: [Option<f32>; 6],
}

impl Layout {
    fn width(&self, c: Col, k: f32) -> f32 {
        (self.widths[c as usize].unwrap_or(c.usual()) * k).round()
    }

    fn set(&mut self, c: Col, w: f32, k: f32) {
        self.widths[c as usize] = Some(w.round() / k);
    }

    /// Las que caben en `width`. En un panel estrecho se esconden hasta que al nombre le queden
    /// 200 px (PAN-40).
    fn shown(&self, loc: &Location, detailed: bool, width: f32, k: f32) -> Vec<Shown> {
        let elsewhere = matches!(loc, Location::Recent | Location::Starred | Location::Tag(_) | Location::Trash);
        let has = |c: &Col| match c {
            Col::Location => elsewhere,
            Col::Type | Col::Attrs => detailed,
            _ => true,
        };
        let mut cols = vec![Shown { col: Col::Name, w: 0.0 }];
        cols.extend(self.order.iter().copied().filter(has).map(|col| Shown { col, w: self.width(col, k) }));
        let left = |cols: &[Shown]| width - cols.iter().map(|c| c.w).sum::<f32>();
        for c in [Col::Attrs, Col::Type, Col::Location, Col::Modified, Col::Size] {
            if left(&cols) >= NAME {
                break;
            }
            cols.retain(|x| x.col != c);
        }
        cols[0].w = left(&cols).max(160.0);
        cols
    }

    /// Pone `c` justo antes de `by` o, con `after`, justo después.
    fn place(&mut self, c: Col, by: Col, after: bool) {
        let mut rest: Vec<Col> = self.order.iter().copied().filter(|x| *x != c).collect();
        if let Some(i) = rest.iter().position(|x| *x == by) {
            rest.insert(i + after as usize, c);
            self.order.copy_from_slice(&rest);
        }
    }
}

/// Los anchos `w` al llevar `by` puntos hacia la derecha la raya que hay antes de la columna
/// `at`: crece la de un lado y encoge la del otro; cuando esa ya no puede más, la siguiente.
fn pushed(w: &[f32], at: usize, by: f32, least: f32) -> Vec<f32> {
    let mut w = w.to_vec();
    let (grows, gives): (usize, Vec<usize>) = if by > 0.0 { (at - 1, (at..w.len()).collect()) } else { (at, (0..at).rev().collect()) };
    let mut need = by.abs();
    for i in gives {
        // Con unos puntos de más para el nombre: los demás anchos se redondean.
        let spare = (w[i] - if i == 0 { NAME + 3.0 } else { least }).clamp(0.0, need);
        w[i] -= spare;
        w[grows] += spare;
        need -= spare;
    }
    w
}

/// Lo que se está arrastrando.
enum Held {
    /// Un título: a qué distancia de su borde se cogió, y cómo estaba todo, por si se pulsa Esc.
    Title(Col, f32, Layout),
    /// La raya que hay antes de una columna: desde dónde, y lo que medía cada una.
    Edge(Col, f32, Vec<f32>, Layout),
    /// El borde de una de la vista Columnas: cuál, desde dónde y lo que medía.
    Step(usize, f32, f32),
}

pub struct Columns {
    now: Layout,
    /// Los anchos puestos a mano en la vista Columnas, con la letra de siempre.
    steps: Vec<Option<f32>>,
    held: Option<Held>,
}

impl Default for Columns {
    fn default() -> Self {
        Columns { now: Layout { order: Col::REST, widths: [None; 6] }, steps: vec![], held: None }
    }
}

impl Columns {
    /// Lo que mide la columna `level` de la vista Columnas.
    pub fn step(&self, level: usize, k: f32) -> f32 {
        let w = self.steps.get(level).copied().flatten().unwrap_or(STEP);
        (w * k).round()
    }

    pub fn set_step(&mut self, level: usize, w: f32, k: f32) {
        if self.steps.len() <= level {
            self.steps.resize(level + 1, None);
        }
        self.steps[level] = Some(w.round().clamp(*STEPS.start(), *STEPS.end()) / k);
    }

    /// ¿Se está cambiando el ancho de una que no es la `last`?
    pub fn stretching(&self, last: usize) -> bool {
        matches!(self.held, Some(Held::Step(level, ..)) if level != last)
    }

    /// Esc deja como estaba lo que se arrastraba; al soltarlo, se queda como se ve.
    pub fn settle(&mut self, ui: &Ui, k: f32) {
        let (esc, down) = ui.input(|i| (i.key_pressed(Key::Escape), i.pointer.primary_down()));
        if !esc && down {
            return;
        }
        match self.held.take() {
            Some(Held::Title(_, _, before) | Held::Edge(_, _, _, before)) if esc => self.now = before,
            Some(Held::Step(level, _, w)) if esc => self.set_step(level, w, k),
            _ => {}
        }
    }

    /// El borde derecho de una columna de la vista Columnas, que está en `r`: arrastrarlo cambia
    /// su ancho. Dice si hay que ajustarla a lo que enseña.
    pub fn step_edge(&mut self, ui: &Ui, lk: &Look, level: usize, r: Rect, k: f32) -> bool {
        let resp = grip(ui, r.right(), r, ui.scope_id().with(("borde", level)));
        let (mouse, pressed) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.press_origin()));
        if let Some(at) = pressed.filter(|_| resp.drag_started_by(PointerButton::Primary)) {
            self.held = Some(Held::Step(level, at.x, r.width()));
        }
        if let (Some(Held::Step(held, from, w)), Some(at)) = (&self.held, mouse) {
            if *held == level && resp.dragged() {
                self.set_step(level, w + at.x - from, k);
            }
        }
        paint_grip(ui, lk, r.right() - 0.5, r, &resp);
        resp.double_clicked()
    }
}

/// La zona por la que se coge la raya vertical que pasa por `x`.
fn grip(ui: &Ui, x: f32, r: Rect, id: egui::Id) -> Response {
    let zone = Rect::from_center_size(pos2(x, r.center().y), vec2(GRIP, r.height()));
    crate::spots::mark("raya", zone);
    ui.interact(zone, id, Sense::click_and_drag()).on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal)
}

/// Esa raya, en color si se coge o se puede coger.
fn paint_grip(ui: &Ui, lk: &Look, x: f32, r: Rect, resp: &Response) {
    if resp.hovered() || resp.dragged() {
        ui.painter().vline(x, r.y_range(), Stroke::new(2.0, alpha(lk.accent, if resp.dragged() { 255 } else { 160 })));
    }
}

/// Dónde va el título de cada columna.
fn cells(cols: &[Shown], left: f32, head: Rect) -> Vec<Rect> {
    let mut x = left;
    let cell = |c: &Shown| {
        x += c.w;
        Rect::from_x_y_ranges(x - c.w..=x, head.y_range())
    };
    cols.iter().map(cell).collect()
}

impl LunaApp {
    /// Los títulos de una lista, en `head`, y las columnas que van debajo (la primera, la del
    /// nombre). `rows`: las filas que se miran para ajustar un ancho a lo que se lee.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn list_head(&mut self, ui: &Ui, p: &Pane, head: Rect, detailed: bool, k: f32, small: &FontId, rows: Range<usize>, acts: &mut Vec<Action>) -> Vec<Shown> {
        let lk = self.look();
        let in_trash = p.loc == Location::Trash;
        // A los lados queda sitio para el borde de las filas y la barra.
        let (left, room) = (head.left() + 8.0, head.width() - 24.0);
        self.cols.settle(ui, k);
        let cols = self.cols.now.shown(&p.loc, detailed, room, k);
        let was = cells(&cols, left, head);
        let (mouse, pressed) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.press_origin()));

        // Los títulos: pulsar uno ordena por él; llevado más allá de la mitad del de al lado,
        // cambia con él de sitio. El del nombre es siempre el primero.
        let mut near = false;
        let mut hot = None;
        for (i, (c, r)) in cols.iter().zip(&was).enumerate() {
            let resp = ui.interact(*r, ui.scope_id().with(("col", c.col as u8)), if i == 0 { Sense::click() } else { Sense::click_and_drag() });
            resp.widget_info(|| WidgetInfo::labeled(Role::ColumnHeader, true, c.col.title(in_trash)));
            near |= resp.contains_pointer();
            if resp.hovered() {
                hot = Some(c.col);
            }
            if resp.clicked() {
                acts.push(Action::Sort(c.col.sort()));
            }
            if let Some(at) = pressed.filter(|_| i > 0 && resp.drag_started_by(PointerButton::Primary)) {
                self.cols.held = Some(Held::Title(c.col, at.x - r.left(), self.cols.now.clone()));
            }
            if let (Some(Held::Title(held, ..)), Some(at)) = (&self.cols.held, mouse) {
                let mid = |j: usize| was[j].center().x;
                if *held != c.col || !resp.dragged() {
                } else if i > 1 && at.x < mid(i - 1) {
                    self.cols.now.place(c.col, cols[i - 1].col, false);
                } else if i + 1 < cols.len() && at.x > mid(i + 1) {
                    self.cols.now.place(c.col, cols[i + 1].col, true);
                }
            }
        }
        // Las rayas que los separan van con el ratón.
        let mut edges = vec![];
        for i in 1..cols.len() {
            let resp = grip(ui, was[i].left(), head, ui.scope_id().with(("raya", cols[i].col as u8)));
            near |= resp.contains_pointer() || resp.dragged();
            if let Some(at) = pressed.filter(|_| resp.drag_started_by(PointerButton::Primary)) {
                self.cols.held = Some(Held::Edge(cols[i].col, at.x, cols.iter().map(|c| c.w).collect(), self.cols.now.clone()));
            }
            if let (Some(Held::Edge(held, from, widths, _)), Some(at)) = (&self.cols.held, mouse) {
                if *held == cols[i].col && resp.dragged() && widths.len() == cols.len() {
                    let new = pushed(widths, i, at.x - from, (LEAST * k).round());
                    for (c, w) in cols.iter().zip(new).skip(1) {
                        self.cols.now.set(c.col, w, k);
                    }
                }
            }
            if resp.double_clicked() {
                // Con doble clic, la de su izquierda mide lo que pide; en la raya del nombre, todas.
                let these = if i == 1 { 1..cols.len() } else { i - 1..i };
                let mut spare = (cols[0].w - NAME - 3.0).max(0.0);
                for c in &cols[these] {
                    let w = self.fit(ui, p, c.col, small, rows.clone()).max((LEAST * k).round()).min(c.w + spare);
                    spare -= w - c.w;
                    self.cols.now.set(c.col, w, k);
                }
            }
            edges.push((cols[i].col, resp));
        }

        // Y se pintan ya como han quedado.
        let cols = self.cols.now.shown(&p.loc, detailed, room, k);
        let now = cells(&cols, left, head);
        let moving = match self.cols.held {
            Some(Held::Title(c, grab, _)) => Some((c, grab)),
            _ => None,
        };
        for (c, r) in cols.iter().zip(&now) {
            crate::spots::mark("columna", *r);
            if moving.is_some_and(|m| m.0 == c.col) {
                // Su hueco: el título va con el ratón.
                ui.painter().rect_filled(r.shrink2(vec2(1.0, 3.0)), lk.radius.min(6.0), alpha(lk.raised, 130));
            } else {
                self.paint_title(ui, c.col, *r, in_trash, moving.is_none() && hot == Some(c.col));
            }
        }
        for (c, r) in cols.iter().zip(&now).skip(1).filter(|_| near || moving.is_some()) {
            ui.painter().vline(r.left(), head.shrink2(vec2(0.0, 6.0)).y_range(), Stroke::new(1.0, lk.border));
            if let Some((_, resp)) = edges.iter().find(|e| e.0 == c.col && moving.is_none()) {
                paint_grip(ui, &lk, r.left(), head, resp);
            }
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, lk.border));
        let place = moving.and_then(|(c, _)| cols.iter().zip(&now).find(|x| x.0.col == c));
        if let (Some((c, grab)), Some((_, r)), Some(at)) = (moving, place, mouse) {
            let x = (at.x - grab).min(now[now.len() - 1].right() - r.width()).max(now[1].left());
            let r = Rect::from_min_size(pos2(x, head.top() + 2.0), vec2(r.width(), head.height() - 4.0));
            ui.painter().rect(r, lk.radius.min(6.0), lk.raised, Stroke::new(1.0, alpha(lk.accent, 160)), StrokeKind::Inside);
            self.paint_title(ui, c, r, in_trash, true);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        cols
    }

    /// El título de una columna, con la flecha si se ordena por ella.
    fn paint_title(&self, ui: &Ui, c: Col, r: Rect, in_trash: bool, hot: bool) {
        let lk = self.look();
        let label = c.title(in_trash);
        let sorted = c.sort() as i64 == self.s.sort_column;
        let font = lk.font(0.92);
        let side = if sorted { TITLE } else { TITLE - 20.0 } + if c == Col::Size { 8.0 } else { 0.0 };
        let label_w = text_w(ui, &label, font.clone()).min((r.width() - side).max(0.0));
        // El de los tamaños, a la derecha como ellos, con la flecha antes.
        let (at, arrow) = match c {
            Col::Size => (r.right() - 14.0 - label_w, r.right() - 24.0 - label_w),
            _ => (r.left() + 6.0, r.left() + 16.0 + label_w),
        };
        let y = r.center().y;
        line(ui.painter(), pos2(at, y), label_w + 1.0, &label, font, if sorted || hot { lk.fg } else { lk.muted });
        if sorted {
            lineicons::draw(ui.painter(), pos2(arrow, y), 7.0, if self.s.sort_descending { Icon::Down } else { Icon::Up }, lk.muted);
        }
    }

    /// Lo que ha de medir una columna para que se lea entera en esas filas, y su título.
    fn fit(&self, ui: &Ui, p: &Pane, c: Col, small: &FontId, rows: Range<usize>) -> f32 {
        let in_trash = p.loc == Location::Trash;
        let font = cell_font(c, small);
        let wide = |pos: usize| text_w(ui, &self.cell_text(c, &p.entries[p.visible[pos].0], in_trash), font.clone());
        let side = if c == Col::Size { 8.0 } else { 0.0 };
        let title = text_w(ui, &c.title(in_trash), self.look().font(0.92)) + TITLE;
        (rows.map(wide).fold(0.0, f32::max) + 16.0).max(title).ceil() + side
    }

    /// Lo que dice una columna que no es la del nombre.
    pub(crate) fn cell_text(&self, c: Col, e: &Entry, in_trash: bool) -> String {
        match c {
            Col::Name => e.display.clone(),
            Col::Size if !e.is_dir => format::size(e.size, self.s.size_iec),
            Col::Size if e.occupied.is_some() => format::size(e.occupied.unwrap_or(0) as i64, self.s.size_iec),
            Col::Size if self.measuring_text(e).is_some() => self.measuring_text(e).unwrap_or_default(),
            Col::Size if e.size >= 0 => format::item_count(e.size),
            Col::Type => self.type_desc(e),
            Col::Modified if e.mtime > 0 => format::date(e.mtime, DateStyle::from_index(self.s.date_format)),
            Col::Size | Col::Modified => String::new(),
            Col::Attrs => [(e.readonly, 'R'), (e.hidden, 'H'), (e.system, 'S'), (e.is_link, 'L'), (e.online_only, 'O')].iter().filter(|a| a.0).map(|a| a.1).collect(),
            Col::Location => {
                let dir = if in_trash { e.original.as_ref().and_then(|o| o.parent()) } else { e.location.as_deref() };
                dir.map(|d| d.to_string_lossy().into_owned()).unwrap_or_default()
            }
        }
    }
}

/// La letra de esas columnas.
pub fn cell_font(c: Col, small: &FontId) -> FontId {
    if c == Col::Attrs { mono_font(12.0) } else { small.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gestures_tests::{at, drag, drop_at, few, window};
    use crate::keys_tests::Win;
    use crate::spots;
    use egui::{Event, Modifiers, Pos2};

    const NO: Modifiers = Modifiers::NONE;

    fn cols(of: &[Shown]) -> Vec<Col> {
        of.iter().map(|c| c.col).collect()
    }

    #[test]
    fn empujar_una_raya() {
        let w = [400.0, 100.0, 150.0, 150.0];
        // Solo cambian las de los lados, y entre todas miden siempre lo mismo.
        assert_eq!(pushed(&w, 2, 30.0, 48.0), [400.0, 130.0, 120.0, 150.0]);
        assert_eq!(pushed(&w, 2, -30.0, 48.0), [400.0, 70.0, 180.0, 150.0]);
        assert_eq!(pushed(&w, 1, 20.0, 48.0), [420.0, 80.0, 150.0, 150.0]);
        // Si la de al lado ya no puede más, la siguiente; y al nombre le queda lo suyo.
        assert_eq!(pushed(&w, 2, -100.0, 48.0), [352.0, 48.0, 250.0, 150.0]);
        assert_eq!(pushed(&w, 2, -999.0, 48.0), [203.0, 48.0, 399.0, 150.0]);
        assert_eq!(pushed(&w, 1, 999.0, 48.0), [656.0, 48.0, 48.0, 48.0]);
        assert_eq!(pushed(&w, 3, 0.0, 48.0), w);
        // Una que ya era más estrecha no crece por eso.
        assert_eq!(pushed(&[180.0, 40.0, 100.0], 2, -50.0, 48.0), [180.0, 40.0, 100.0]);
    }

    /// En un panel estrecho se esconden por su orden (PAN-40), también con anchos a mano.
    #[test]
    fn las_que_caben() {
        let dir = Location::Dir("C:\\".into());
        let mut c = Columns::default().now;
        let see = |c: &Layout, detailed: bool, w: f32| cols(&c.shown(&dir, detailed, w, 1.0))[1..].to_vec();
        use Col::{Attrs, Modified, Name, Size, Type};
        assert_eq!(see(&c, true, 1000.0), [Size, Type, Modified, Attrs]);
        assert_eq!(see(&c, true, 690.0), [Size, Type, Modified]);
        assert_eq!(see(&c, true, 600.0), [Size, Modified]);
        assert_eq!(see(&c, true, 400.0), [Size]);
        assert_eq!(see(&c, true, 250.0), []);
        assert_eq!(see(&c, false, 1000.0), [Size, Modified]);
        assert_eq!(see(&c, false, 450.0), [Size]);
        assert_eq!(cols(&c.shown(&Location::Trash, false, 1000.0, 1.0)), [Name, Col::Location, Size, Modified]);
        // Cambiadas de sitio en una vista, en las demás las que no se veían siguen detrás de las suyas.
        c.place(Modified, Size, false);
        assert_eq!(see(&c, true, 1000.0), [Modified, Size, Type, Attrs]);
        c.place(Modified, Attrs, true);
        assert_eq!(see(&c, true, 1000.0), [Size, Type, Attrs, Modified]);
        // El nombre se lleva lo que sobra, y los anchos crecen con la letra.
        c.set(Size, 80.0, 1.0);
        for (w, k) in [(1000.0, 1.0), (1500.0, 1.5), (777.0, 0.8)] {
            let all = c.shown(&dir, true, w, k);
            assert!((all.iter().map(|c| c.w).sum::<f32>() - w).abs() < 0.01 && all[0].w >= NAME);
            assert_eq!(all[1].w, (80.0 * k).round());
        }
    }

    /// Los títulos de ahora, con su sitio, de izquierda a derecha.
    fn heads(w: &mut Win) -> Vec<(String, Rect)> {
        w.send(vec![]);
        let seen = w.send(vec![]);
        let all = spots::all("columna");
        let name = |r: &Rect| seen.iter().find(|(_, t)| r.contains(t.center()) && t.width() > 0.0).map(|x| x.0.clone());
        all.iter().map(|r| (name(r).unwrap_or_default(), *r)).collect()
    }

    fn names(w: &mut Win) -> Vec<String> {
        heads(w).into_iter().map(|h| h.0).collect()
    }

    fn widths(w: &mut Win) -> Vec<f32> {
        heads(w).into_iter().map(|h| h.1.width()).collect()
    }

    fn edge(i: usize) -> Pos2 {
        spots::all("raya")[i].center()
    }

    #[test]
    fn una_raya_va_con_el_raton() {
        for mode in [2, 3, 4] {
            let mut w = few(mode);
            let was = widths(&mut w);
            let n = was.len();
            // La que hay detrás de los tamaños, 40 a la derecha.
            let from = edge(1);
            drag(&mut w, from, from + vec2(40.0, 3.0), NO);
            assert!((edge(1).x - from.x - 40.0).abs() <= 1.0, "vista {mode}: {:?} y {from:?}", edge(1));
            drop_at(&mut w, from + vec2(40.0, 3.0), NO);
            let now = widths(&mut w);
            assert_eq!(now.len(), n);
            assert_eq!((now[0], now[1], now[2]), (was[0], was[1] + 40.0, was[2] - 40.0), "vista {mode}");
            // Lo de debajo va con ella: el tamaño, pegado a su derecha.
            let right = heads(&mut w)[1].1.right();
            let size = w.send(vec![]).into_iter().find(|(s, _)| s == "6 B").unwrap().1;
            assert!((right - 14.0 - size.right()).abs() < 2.0, "vista {mode}: {right} y {size:?}");
            // Ni ha ordenado ni ha elegido nada.
            assert!(w.app.s.sort_column == 0 && w.chosen().is_empty() && w.app.pane().band.is_none());
        }
    }

    /// Por más que se lleve, ninguna desaparece: se queda en lo menos que puede medir.
    #[test]
    fn ninguna_se_esconde_al_empujar() {
        let mut w = few(3);
        for (i, to) in [(3, -3000.0), (0, 3000.0), (2, 3000.0), (1, -3000.0), (0, -3000.0)] {
            let from = edge(i);
            drag(&mut w, from, from + vec2(to, 0.0), NO);
            drop_at(&mut w, from + vec2(to, 0.0), NO);
            let now = widths(&mut w);
            assert!(now.len() == 5 && now[0] >= NAME && now[1..].iter().all(|x| *x >= LEAST), "{i}, {to}: {now:?}");
        }
        assert_eq!(names(&mut w).len(), 5);
    }

    #[test]
    fn esc_las_deja_como_estaban() {
        let mut w = few(3);
        let was = heads(&mut w);
        let from = edge(1);
        drag(&mut w, from, from + vec2(-50.0, 0.0), NO);
        assert_ne!(heads(&mut w), was);
        w.press(Key::Escape, NO);
        assert_eq!(heads(&mut w), was);
        drop_at(&mut w, from, NO);
        // Y lo mismo al mover un título.
        let (a, b) = (was[1].1.center(), was[4].1.center());
        drag(&mut w, a, b, NO);
        w.press(Key::Escape, NO);
        drop_at(&mut w, b, NO);
        assert_eq!(heads(&mut w), was);
        assert_eq!(w.app.s.sort_column, 0);
    }

    #[test]
    fn doble_clic_en_una_raya() {
        let mut w = window(3, &["un documento.txt", "b.zip"]);
        w.app.s.date_format = 1;
        let was = widths(&mut w);
        let twice = |w: &mut Win, i: usize| {
            w.pause();
            let pos = edge(i);
            for pressed in [true, false, true, false] {
                w.send(vec![Event::PointerMoved(pos), Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NO }]);
            }
        };
        // La del tipo, a lo que dice la más larga, con todo a la vista.
        twice(&mut w, 2);
        let now = widths(&mut w);
        assert!(now[2] != was[2] && (now[1], now[3], now[4]) == (was[1], was[3], was[4]), "{was:?} y {now:?}");
        let cut = |w: &mut Win| {
            w.send(vec![]);
            w.cut.clone()
        };
        assert!(cut(&mut w).is_empty(), "{:?}", w.cut);
        // Junto al nombre, todas: al nombre le queda más y nada se corta.
        let from = edge(3);
        drag(&mut w, from, from + vec2(60.0, 0.0), NO);
        drop_at(&mut w, from + vec2(60.0, 0.0), NO);
        assert!(!cut(&mut w).is_empty());
        twice(&mut w, 0);
        let all = widths(&mut w);
        assert!(all[0] > was[0] && cut(&mut w).is_empty(), "{was:?} y {all:?}: {:?}", w.cut);
        assert_eq!(w.app.s.sort_column, 0);
    }

    #[test]
    fn un_titulo_cambia_de_sitio() {
        let mut w = few(3);
        assert_eq!(names(&mut w), ["Nombre", "Tamaño", "Tipo", "Modificado", "Atributos"]);
        // «Modificado», hasta más acá de la mitad de «Tamaño».
        let h = heads(&mut w);
        let (from, to) = (h[3].1.center(), h[1].1.center() - vec2(20.0, 0.0));
        drag(&mut w, from, to, NO);
        // Mientras, su título va con el ratón.
        let ghost = at_title(&mut w, "Modificado");
        assert!((ghost.x - to.x).abs() < 90.0, "{ghost:?} y {to:?}");
        drop_at(&mut w, to, NO);
        assert_eq!(names(&mut w), ["Nombre", "Modificado", "Tamaño", "Tipo", "Atributos"]);
        assert_eq!(w.app.s.sort_column, 0, "arrastrarlo no ordena");
        // Y las celdas, debajo del suyo.
        let h = heads(&mut w);
        let size = w.send(vec![]).into_iter().find(|(s, _)| s == "6 B").unwrap().1;
        assert!(h[2].1.x_range().contains(size.center().x));
        // El nombre no se mueve de su sitio, ni nada se pone delante de él.
        let (from, to) = (h[0].1.center(), h[3].1.center());
        drag(&mut w, from, to, NO);
        drop_at(&mut w, to, NO);
        let (from, to) = (h[3].1.center(), h[0].1.center());
        drag(&mut w, from, to, NO);
        drop_at(&mut w, to, NO);
        assert_eq!(names(&mut w), ["Nombre", "Tipo", "Modificado", "Tamaño", "Atributos"]);
        // Pulsarlo sigue ordenando; y en la otra lista, el mismo orden.
        w.pause();
        let at = heads(&mut w)[3].1.center();
        w.click(at);
        assert_eq!(w.app.s.sort_column, SortColumn::Size as i64);
        w.app.apply(&w.ctx.clone(), Action::SetView(2));
        assert_eq!(names(&mut w), ["Nombre", "Modificado", "Tamaño"]);
        w.app.apply(&w.ctx.clone(), Action::NewTab);
        w.until("la otra pestaña", |a| !a.pane().loading && !a.pane().dirty);
        w.app.apply(&w.ctx.clone(), Action::SetView(2));
        assert_eq!(names(&mut w), ["Nombre", "Modificado", "Tamaño"]);
    }

    fn at_title(w: &mut Win, text: &str) -> Pos2 {
        w.at(text)
    }

    // En la vista Columnas, cada una con su borde.
    #[test]
    fn el_ancho_de_cada_columna() {
        let mut w = few(5);
        let name = at(&mut w, "fotos");
        w.click(name);
        w.until("la carpeta", |a| a.pane().columns.first().is_some_and(|c| !c.loading));
        w.send(vec![]);
        let was = [edge(0), edge(1)];
        let width = was[1].x - was[0].x;
        drag(&mut w, was[0], was[0] + vec2(90.0, 0.0), NO);
        drop_at(&mut w, was[0] + vec2(90.0, 0.0), NO);
        w.send(vec![]);
        // La segunda se corre, sin cambiar de ancho.
        assert!((edge(0).x - was[0].x - 90.0).abs() <= 1.0 && (edge(1).x - edge(0).x - width).abs() <= 1.0);
        assert_eq!(w.chosen(), ["fotos"]);
        // Entre 120 y 800.
        for (to, want) in [(-2000.0, 120.0), (2000.0, 800.0)] {
            let from = edge(0);
            drag(&mut w, from, from + vec2(to, 0.0), NO);
            drop_at(&mut w, from + vec2(to, 0.0), NO);
            assert_eq!(w.app.cols.step(0, 1.0), want);
            assert_eq!(w.app.cols.step(1, 1.0), STEP);
        }
        // Esc lo deja; y con doble clic, lo que piden sus nombres.
        w.app.cols.set_step(0, 300.0, 1.0);
        w.send(vec![]);
        let from = edge(0);
        drag(&mut w, from, from + vec2(70.0, 0.0), NO);
        assert_eq!(w.app.cols.step(0, 1.0), 370.0);
        w.press(Key::Escape, NO);
        drop_at(&mut w, from, NO);
        assert_eq!(w.app.cols.step(0, 1.0), 300.0);
        w.pause();
        let pos = edge(0);
        for pressed in [true, false, true, false] {
            w.send(vec![Event::PointerMoved(pos), Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NO }]);
        }
        let fit = w.app.cols.step(0, 1.0);
        w.send(vec![]);
        assert!((120.0..300.0).contains(&fit) && !w.cut.iter().any(|s| s.contains("inf")), "{fit}: {:?}", w.cut);
    }
}
