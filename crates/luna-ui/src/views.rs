//! Vistas de un panel (PAN-30…45), con el aspecto de las listas de Cid: Iconos, Compacta,
//! Lista, Lista detallada, Árbol y Columnas; y los menús del clic derecho.

use crate::app::{Action, DropZone, LunaApp};
use crate::columns::{cell_font, Col};
use crate::gestures::by_touch;
use crate::lineicons::{self, Icon};
use crate::menus::{self, Menu};
use crate::pane::Pane;
use crate::tiles::{tag_dot, Grid};
use crate::theme::{alpha, mix};

use crate::widgets::{field_at, line, text_w, Look};
use egui::containers::scroll_area::State as Scrolled;
use egui::style::ScrollAnimation;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextWrapping};
use egui::{pos2, vec2, Align, Align2, Color32, FontFamily, FontId, Galley, Id, IdSalt, Key, PointerButton, Pos2, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextStyle, Ui, UiBuilder, Vec2};
use luna_core::i18n::tr;
use luna_core::names::stem_and_ext;
use luna_core::places::{self, path_key};
use luna_core::settings::FileIcons;
use luna_core::{Entry, Location};
use luna_integrations::git::Mark;
use std::sync::Arc;
use std::time::Duration;

enum Row {
    Header(String, usize),
    Items(usize, usize),
}

pub(crate) struct IconLayout {
    geometry: (usize, usize, f32, f32, bool),
    rows: Vec<(f32, f32, Row)>,
    total: f32,
}

impl IconLayout {
    fn intersecting(&self, top: f32, bottom: f32) -> &[(f32, f32, Row)] {
        let start = self.rows.partition_point(|(y, h, _)| y + h < top);
        let end = self.rows.partition_point(|(y, _, _)| *y <= bottom);
        &self.rows[start..end.max(start)]
    }
}

/// Cómo está un elemento en su vista.
#[derive(Clone, Copy)]
pub(crate) struct State {
    pub sel: bool,
    pub hot: bool,
    /// Es el de las flechas y no el único elegido: lleva un borde fino.
    ring: bool,
    /// Oculto o cortado: en gris.
    pub dim: bool,
    renaming: bool,
}

impl State {
    /// `hot` se sabe después.
    fn of(ui: &Ui, p: &Pane, e: &Entry, key: &str) -> State {
        let sel = p.selected.contains(key);
        let current = p.current.as_deref() == Some(key);
        // Sin nada elegido, solo mientras se va con Ctrl y las flechas.
        let ring = match p.selected.len() {
            0 => current && ui.input(|i| i.modifiers.ctrl),
            1 => current && !sel,
            _ => current,
        };
        State { sel, hot: false, ring, dim: e.hidden || p.cut.contains(key), renaming: p.rename.as_ref().is_some_and(|r| r.key == key) }
    }
}

/// El alto de una fila con iconos de `icon` y esa letra.
fn row_height(icon: f32, letter: f32) -> f32 {
    (icon + 9.0).max((letter * 2.05).round())
}

/// Los nombres llevan la letra de las vistas; en las listas, los de las carpetas, en negrita.
pub(crate) fn name_font(ui: &Ui, strong: bool) -> FontId {
    let font = TextStyle::Body.resolve(ui.style());
    if strong { FontId::new(font.size, FontFamily::Name("bold".into())) } else { font }
}

/// Corta el nombre por el centro para que quepa en `w` (PAN-38).
pub(crate) fn elide_middle(ui: &Ui, s: &str, font: &FontId, w: f32) -> String {
    let width = |t: &str| text_w(ui, t, font.clone());
    if width(s) <= w {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let cut = |n: usize| -> String {
        let a = n / 2;
        chars[..a].iter().chain(std::iter::once(&'…')).chain(chars[chars.len() - (n - a)..].iter()).collect()
    };
    // Búsqueda binaria de cuántos caracteres caben.
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width(&cut(mid)) <= w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    cut(lo)
}

/// La zona por la que se desplaza una vista. Con `from`, empieza por ahí y sin nada a medias de
/// lo que enseñaba antes. `side`: hacia dónde sigue la lista (0 = a la derecha, 1 = hacia abajo).
fn scroller(ui: &Ui, area: ScrollArea, salt: IdSalt, side: usize, from: Option<f32>) -> ScrollArea {
    let area = area.id_salt(salt).auto_shrink([false, false]);
    let Some(from) = from else { return area };
    Scrolled::default().store(ui.ctx(), ui.make_persistent_id(salt));
    if side == 0 { area.horizontal_scroll_offset(from) } else { area.vertical_scroll_offset(from) }
}

/// Arrastrar un elemento se lo lleva; pero en el hueco de una fila (fuera de `grab`: el icono y el
/// nombre) que no está elegida, empieza un recuadro, como en el Explorador. Dice si ha empezado.
fn drag_item(ui: &Ui, p: &mut Pane, resp: &Response, key: &str, grab: Rect, level: usize, acts: &mut Vec<Action>) -> bool {
    if by_touch(ui) {
        // Con el dedo, la lista va detrás de él.
        if resp.dragged() {
            ui.scroll_with_delta_animation(resp.drag_delta(), ScrollAnimation::none());
        }
        return false;
    }
    // Con los demás botones no: Windows lo daría por soltado donde está.
    let left = resp.drag_started_by(PointerButton::Primary);
    if !left && !resp.drag_started_by(PointerButton::Secondary) {
        return false;
    }
    if !p.selected.contains(key) {
        if let Some(from) = ui.input(|i| i.pointer.press_origin()).filter(|at| left && !grab.contains(*at)) {
            p.band_start(ui, from, Some(level));
            return true;
        }
        p.select_only(key.to_string());
    }
    acts.push(Action::DragOut);
    false
}

impl LunaApp {
    pub fn pane_ui(&mut self, ui: &mut Ui, idx: usize, acts: &mut Vec<Action>) {
        let t = self.cur_tab;
        let mut p = std::mem::replace(&mut self.tabs[t].panes[idx], Pane::new(0, Location::Computer, 0));
        let active = self.tabs[t].active == idx;
        let lk = self.look();
        let full = ui.max_rect();
        match &p.loc {
            Location::Dir(_) => self.drop_zones.push(DropZone { rect: full, to: p.loc.clone() }),
            Location::Remote(r) if !r.path.is_empty() => self.drop_zones.push(DropZone { rect: full, to: p.loc.clone() }),
            _ => {}
        }
        let mut ui3 = ui.new_child(UiBuilder::new().max_rect(full).id_salt(("vista", p.id)));
        ui3.set_clip_rect(full.intersect(ui.clip_rect()));
        // Fondo: clic en vacío, recuadro, menú y soltar.
        let bg = ui3.interact(full, ui3.scope_id().with("fondo"), Sense::click_and_drag());
        let drag = bg.drag_started_by(PointerButton::Primary) && !by_touch(ui);
        if (bg.clicked() || bg.secondary_clicked() || drag) && !active {
            acts.push(Action::FocusPane(idx));
        }
        if bg.clicked() && !ui.input(|i| i.modifiers.ctrl || i.modifiers.shift) {
            p.clear_selection();
        }
        if let Some(from) = ui.input(|i| i.pointer.press_origin()).filter(|at| drag && p.area.contains(*at)) {
            p.band_start(ui, from, (p.mode != 5).then_some(0));
        }
        if p.band.is_some() && ui.input(|i| i.key_pressed(Key::Escape)) {
            p.band_undo();
        }
        // El menú pedido con el teclado sale cuando se ve lo elegido, aunque la lista se mueva.
        if let Some(k) = self.key_menu.as_ref().filter(|k| !k.shown && k.pane == p.id) {
            if k.since.elapsed() < Duration::from_secs(2) {
                p.scroll_to_current |= k.of.is_some();
            } else {
                self.key_menu = None;
            }
        }
        self.view_menu(&p, None, &bg, full.left_top() + vec2(16.0, 8.0), |app, m| app.background_menu(m, &p, acts));
        p.area = full;
        p.drawn.clear();
        p.typed.over = None;
        p.sideways = false;
        if p.visible.is_empty() {
            p.offset = 0.0;
            let msg = if let Some(e) = &p.error {
                e.clone()
            } else if p.loading {
                String::new()
            } else if p.loc == Location::Trash {
                tr("La papelera está vacía")
            } else {
                tr("Carpeta vacía")
            };
            let denied = p.error.is_some() && p.error.as_deref() == Some(tr("No tienes permiso para ver esta carpeta.").as_str());
            let g = ui3.painter().layout(msg, lk.font(1.0), lk.muted, (full.width() - 40.0).max(60.0));
            let below = full.center().y + g.size().y * 0.5 + 12.0;
            ui3.painter().galley(full.center() - g.size() * 0.5, g, lk.muted);
            // Si es por falta de permisos, se puede leer como administrador (L20).
            if let Some(dir) = p.loc.dir().filter(|_| denied) {
                let r = Rect::from_min_size(pos2(full.left(), below), vec2(full.width(), lk.bh()));
                let mut at = ui3.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(Align::Center)));
                if crate::widgets::outline_button(&mut at, &lk, &tr("Abrir como administrador"), true).clicked() {
                    acts.push(Action::ListAsAdmin(dir.to_path_buf()));
                }
            }
        } else {
            match p.mode {
                0 => self.icons_view(&mut ui3, &mut p, idx, acts),
                1 => self.compact_view(&mut ui3, &mut p, idx, acts),
                5 => self.columns_view(&mut ui3, &mut p, idx, acts),
                m => self.list_view(&mut ui3, &mut p, idx, m == 3, acts),
            }
        }
        p.scroll_to_current = false;
        // Al soltar, lo elegido se queda como está.
        if ui.input(|i| i.pointer.primary_down()) {
            p.band_paint(&ui3, &lk);
        } else {
            p.band = None;
        }
        if active {
            self.draw_typed(&ui3, &p);
        }
        self.tabs[t].panes[idx] = p;
    }

    /// El menú de un elemento (o, sin `key`, el de la carpeta): con el clic derecho, donde esté el
    /// ratón; y si se pidió con el teclado, en `spot`.
    fn view_menu(&mut self, p: &Pane, key: Option<&str>, resp: &Response, spot: Pos2, add: impl FnOnce(&LunaApp, &mut Menu)) {
        let lk = self.look();
        if resp.secondary_clicked() {
            self.key_menu = None;
        }
        let mine = self.key_menu.as_ref().filter(|k| k.pane == p.id && k.of.as_deref() == key);
        let Some(shown) = mine.map(|k| k.shown) else { return menus::context(&lk, resp, |m| add(self, m)) };
        let open = menus::context_at(&lk, resp, spot, !shown, |m| add(self, m));
        if let Some(k) = self.key_menu.as_mut().filter(|_| open) {
            k.shown = true;
        } else {
            self.key_menu = None;
        }
    }

    // -----------------------------------------------------------------------
    // Lo que comparten las vistas

    /// El fondo de un elemento: el elegido, del color de lo que sobresale; el señalado, a medio
    /// camino.
    fn draw_back(&self, ui: &Ui, r: Rect, st: State, radius: f32) {
        let lk = self.look();
        let (p, rad) = (ui.painter(), lk.radius.min(radius));
        if st.sel {
            p.rect_filled(r, rad, lk.raised);
        } else if st.hot {
            p.rect_filled(r, rad, mix(lk.surface, lk.raised, 0.5));
        }
        if st.ring {
            p.rect_stroke(r, rad, Stroke::new(1.0, alpha(lk.accent, 150)), StrokeKind::Inside);
        }
    }

    /// Color del nombre (PAN-45): rojo si está roto, el de git, gris si está oculto o cortado
    /// y, en el panel activo, el del acento si está elegido.
    fn name_color(&self, p: &Pane, active: bool, e: &Entry, key: &str, st: State) -> Color32 {
        let pal = &self.pal;
        match p.git.as_ref().and_then(|g| g.marks.get(key)) {
            _ if e.broken => pal.red,
            Some(Mark::Untracked | Mark::Added) => pal.green,
            Some(Mark::Modified | Mark::Renamed | Mark::Dirty) => pal.yellow,
            Some(Mark::Conflict | Mark::Deleted) => pal.red,
            _ if st.dim => pal.fg_dim,
            _ if st.sel && active => pal.accent,
            _ => pal.fg,
        }
    }

    /// El nombre en una fila, cortado por el centro si no cabe, con el punto de su etiqueta
    /// detrás (PAN-44). Dice dónde acaba.
    #[allow(clippy::too_many_arguments)]
    fn draw_name(&self, ui: &Ui, p: &Pane, r: Rect, e: &Entry, key: &str, st: State, active: bool) -> f32 {
        let font = name_font(ui, e.is_dir);
        let tag = places::tag_of(&self.s, &e.path);
        let dot = (r.height() * 0.42).clamp(6.0, 10.0);
        let name = elide_middle(ui, &e.display, &font, r.width() - if tag.is_some() { dot + 6.0 } else { 0.0 });
        let color = self.name_color(p, active, e, key, st);
        let mut job = LayoutJob::simple_singleline(name, font, color);
        job.sections[0].format.italics = e.is_link;
        let g = ui.painter().layout_job(job);
        let end = r.left() + g.size().x;
        ui.painter().galley(pos2(r.left(), r.center().y - g.size().y * 0.5), g, color);
        if let Some(n) = tag {
            ui.painter().circle_filled(pos2(end + 6.0 + dot * 0.5, r.center().y), dot * 0.5, self.pal.tag(n));
            return end + 6.0 + dot;
        }
        end
    }

    // -----------------------------------------------------------------------
    // Interacción común con un elemento

    /// `grab`: por dónde se coge para llevárselo (el icono y el nombre).
    #[allow(clippy::too_many_arguments)]
    fn item_response(&mut self, ui: &Ui, p: &mut Pane, idx: usize, pos: usize, resp: &Response, grab: Rect, acts: &mut Vec<Action>) {
        let Some(key) = p.key_at(pos) else { return };
        let active = self.tabs[self.cur_tab].active == idx;
        let m = ui.input(|i| i.modifiers);
        if resp.clicked() || resp.secondary_clicked() || resp.double_clicked() || resp.drag_started() || resp.middle_clicked() {
            if !active {
                acts.push(Action::FocusPane(idx));
            }
        }
        if resp.clicked() {
            if m.ctrl {
                if !p.selected.remove(&key) {
                    p.selected.insert(key.clone());
                }
                p.current = Some(key.clone());
                p.anchor = Some(key.clone());
            } else if m.shift {
                p.select_range(pos, false);
            } else {
                p.select_only(key.clone());
                if self.s.single_click {
                    acts.push(Action::OpenSelected);
                } else if self.terms.open && self.s.terminal_click_inserts && !p.loc.is_virtual() && !m.any() {
                    // Con el terminal visible, el clic escribe su nombre (TER-11, WIN-73).
                    if let Some(e) = p.entry_by_key(&key) {
                        acts.push(Action::TermClick(e.path.clone()));
                    }
                }
            }
        }
        if resp.double_clicked() && !self.s.single_click {
            p.select_only(key.clone());
            acts.push(Action::OpenSelected);
        }
        if resp.secondary_clicked() && !p.selected.contains(&key) {
            p.select_only(key.clone());
        }
        if resp.middle_clicked() {
            if let Some(e) = p.entry_by_key(&key) {
                if e.is_dir && self.s.middle_click_new_tab {
                    acts.push(Action::GoNewTab(Location::Dir(e.path.clone())));
                }
            }
        }
        if drag_item(ui, p, resp, &key, grab, 0, acts) && p.mode == 5 {
            acts.push(Action::OpenColumn(idx, 0, None));
        }
    }

    /// Lo que se lee al pararse en un elemento (PAN-45): la ruta entera (en la papelera, la que
    /// tenía) y, si es un enlace, adónde lleva.
    fn tip(resp: Response, e: &Entry, more: Option<String>) -> Response {
        resp.on_hover_ui_at_pointer(|ui| {
            let mut text = e.original.as_ref().unwrap_or(&e.path).to_string_lossy().into_owned();
            if let Some(to) = &e.link_target {
                text.push_str(&format!("\n→ {}", to.display()));
            }
            if e.unreadable {
                text.push('\n');
                text.push_str(&if e.is_dir { tr("No tienes permiso para ver esta carpeta.") } else { tr("No tienes permiso para leer este archivo.") });
            }
            if let Some(more) = &more {
                text.push('\n');
                text.push_str(more);
            }
            ui.set_max_width(560.0);
            ui.label(text);
        })
    }

    /// Nombre editable (renombrar en el sitio, KEY-52).
    fn rename_field(&self, ui: &mut Ui, p: &mut Pane, idx: usize, rect: Rect, acts: &mut Vec<Action>) {
        let Some(r) = &mut p.rename else { return };
        // Con la letra de las vistas.
        let lk = Look { size: name_font(ui, false).size, ..self.look() };
        let id = Id::unique(("renombrar", p.id));
        let field = field_at(ui, &lk, rect, id, &mut r.text, "");
        if std::mem::take(&mut r.first) {
            field.request_focus();
            // Elegido sin la extensión, salvo en las carpetas.
            let n = if r.path.is_dir() { r.text.chars().count() } else { stem_and_ext(&r.text).0.chars().count() };
            let mut st = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(n))));
            st.store(ui.ctx(), id);
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            acts.push(Action::FocusPane(idx));
            acts.push(Action::CancelRename);
        } else if field.lost_focus() {
            acts.push(Action::FocusPane(idx));
            acts.push(Action::CommitRename);
        }
    }

    // -----------------------------------------------------------------------
    // Iconos (PAN-33, PAN-37)

    fn icons_view(&mut self, ui: &mut Ui, p: &mut Pane, idx: usize, acts: &mut Vec<Action>) {
        let lk = self.look();
        let grid = Grid::new(ui, self.s.icon_px(), self.s.icons() == FileIcons::Lines);
        let cell = grid.cell;
        let avail = ui.available_width() - 12.0;
        let cols = ((avail / cell.x).floor() as usize).max(1);
        let margin = ((avail - cols as f32 * cell.x) / 2.0).max(0.0) + 6.0;
        p.page_rows = ((ui.available_height() / cell.y).floor() as usize).max(1);
        // Filas (con encabezados de grupo si se agrupa).
        let grouping = self.s.group_by != 0;
        let head_h = (lk.size * 2.6).round();
        let n = p.visible.len();
        let geometry = (cols, n, cell.y, head_h, grouping);
        // arrange invalida las filas cuando cambian los elementos o sus grupos.
        let layout = p.icon_layout.take().filter(|l| l.geometry == geometry).unwrap_or_else(|| {
            let mut rows: Vec<(f32, f32, Row)> = Vec::new();
            let mut y = 6.0;
            let mut i = 0;
            while i < n {
                let mut j = i;
                if grouping {
                    let g = &p.visible[i].1;
                    while j < n && p.visible[j].1.order == g.order && p.visible[j].1.label == g.label {
                        j += 1;
                    }
                    rows.push((y, head_h, Row::Header(g.label.clone(), j - i)));
                    y += head_h;
                } else {
                    j = n;
                }
                let mut k = i;
                while k < j {
                    let e = (k + cols).min(j);
                    rows.push((y, cell.y, Row::Items(k, e)));
                    y += cell.y;
                    k = e;
                }
                i = j;
            }
            p.rows.clear();
            p.rows.extend(rows.iter().filter_map(|(.., r)| if let Row::Items(a, b) = r { Some((*a, *b)) } else { None }));
            IconLayout { geometry, rows, total: y + 12.0 }
        });
        let rows = &layout.rows;
        let total = layout.total;
        let from = p.begin(1, ui.available_height(), total, |pos| {
            let row = rows.iter().find(|(.., r)| matches!(r, Row::Items(a, b) if (*a..*b).contains(&pos)));
            (row.map_or(0.0, |r| r.0), cell.y)
        });
        let cur = if p.scroll_to_current { p.current_pos() } else { None };
        let out = scroller(ui, ScrollArea::vertical(), IdSalt::new(("iconos", p.id)), 1, from).show_viewport(ui, |ui, vp| {
            ui.set_height(total);
            ui.set_width(ui.available_width());
            let origin = ui.max_rect().min;
            let at = |col: usize, y: f32| Rect::from_min_size(origin + vec2(margin + col as f32 * cell.x, y), cell);
            if let Some(band) = p.band_at(ui, 0, 1) {
                let mut hits = Vec::new();
                for (y, _, row) in layout.intersecting(band.top() - origin.y, band.bottom() - origin.y) {
                    let Row::Items(a, b) = row else { continue };
                    for pos in *a..*b {
                        let cell = at(pos - a, *y);
                        if !cell.intersects(band) {
                            continue;
                        }
                        // Si ya toca el icono, no hace falta medir el nombre.
                        let e = &p.entries[p.visible[pos].0];
                        if grid.back(cell, Vec2::ZERO).intersects(band) || grid.back(cell, icon_name(ui, e, cell.width(), &grid, lk.fg).size()).intersects(band) {
                            hits.push(path_key(&e.path));
                        }
                    }
                }
                p.band_pick(hits);
            }
            // Las flechas pueden llevar a una celda fuera de la zona pintada.
            if let Some(pos) = cur {
                if let Some(i) = rows.iter().position(|(.., row)| matches!(row, Row::Items(a, b) if (*a..*b).contains(&pos))) {
                    if let (y, _, Row::Items(a, _)) = &rows[i] {
                        let top = if i > 0 && matches!(rows[i - 1].2, Row::Header(..)) { rows[i - 1].0 } else { *y };
                        ui.scroll_to_rect(at(pos - a, *y).with_min_y(origin.y + top), None);
                    }
                }
            }
            for (ry, rh, row) in layout.intersecting(vp.min.y, vp.max.y) {
                match row {
                    Row::Header(label, count) => {
                        let r = Rect::from_min_size(origin + vec2(margin, *ry), vec2(cols as f32 * cell.x, *rh));
                        let painter = ui.painter();
                        let x = r.left() + 6.0;
                        let (w, _) = line(painter, pos2(x, r.center().y), r.width(), &tr(label), lk.bold(1.0), lk.fg);
                        let x = x + w + 8.0;
                        let (w, _) = line(painter, pos2(x, r.center().y), r.width(), &count.to_string(), lk.font(0.92), lk.muted);
                        painter.hline(x + w + 10.0..=r.right(), r.center().y, Stroke::new(1.0, lk.border));
                    }
                    Row::Items(a, b) => {
                        for pos in *a..*b {
                            let cell = at(pos - a, *ry);
                            p.drawn.push((pos, cell));
                            self.icon_cell(ui, p, idx, pos, cell, &grid, acts);
                        }
                    }
                }
            }
        });
        p.icon_layout = Some(layout);
        p.offset = out.state.clamped_offset().y;
    }

    #[allow(clippy::too_many_arguments)]
    fn icon_cell(&mut self, ui: &mut Ui, p: &mut Pane, idx: usize, pos: usize, cell: Rect, grid: &Grid, acts: &mut Vec<Action>) {
        let lk = self.look();
        let active = self.tabs[self.cur_tab].active == idx;
        let e = &p.entries[p.visible[pos].0];
        let key = path_key(&e.path);
        let mut st = State::of(ui, p, e, &key);
        let color = self.name_color(p, active, e, &key, st);
        let name = icon_name(ui, e, cell.width(), grid, color);
        // El elemento es solo lo que se pinta: lo de alrededor es hueco (PAN-16).
        let back = grid.back(cell, name.size());
        let resp = Self::tip(ui.interact(back, ui.scope_id().with(("e", &key)), Sense::click_and_drag()), e, None);
        st.hot = resp.hovered();
        let (art, top) = (grid.art(cell), grid.name_top(cell));
        let tag = places::tag_of(&self.s, &e.path);
        if let Some((small, ..)) = &grid.detail {
            // En una tarjeta, es el dibujo el que dice si está elegida.
            self.draw_back(ui, back, State { sel: false, hot: false, ..st }, 7.0);
            let drawn = self.draw_tile(ui, e, art, st);
            if let Some(n) = tag {
                tag_dot(ui.painter(), drawn, 0.16, self.pal.tag(n), lk.surface);
            }
            if !st.renaming {
                let mut job = LayoutJob::simple_singleline(if grid.short { self.tile_size(e) } else { self.tile_detail(e) }, small.clone(), lk.muted);
                job.wrap = TextWrapping::truncate_at_width(back.width() - if grid.short { 2.0 } else { 8.0 });
                let g = ui.painter().layout_job(job);
                ui.painter().galley(pos2(cell.center().x - g.size().x * 0.5, top + name.size().y + 2.0), g, lk.muted);
            }
        } else {
            self.draw_back(ui, back, st, 7.0);
            self.draw_icon(ui, e, art, st.dim);
            if let Some(n) = tag {
                tag_dot(ui.painter(), art, 0.18, self.pal.tag(n), lk.surface);
            }
        }
        if e.is_dir && p.loc != Location::Trash {
            self.drop_zones.push(DropZone { rect: back, to: Location::Dir(e.path.clone()) });
        }
        if st.renaming {
            let h = (name_font(ui, false).size * 1.3 + 8.0).round();
            self.rename_field(ui, p, idx, Rect::from_min_size(pos2(cell.left() + 2.0, top), vec2(cell.width() - 4.0, h)), acts);
        } else {
            ui.painter().galley(pos2(cell.center().x, top), name, color);
        }
        self.item_response(ui, p, idx, pos, &resp, back, acts);
        self.view_menu(p, Some(&key), &resp, back.center(), |app, m| app.item_menu(m, p, acts));
    }

    // -----------------------------------------------------------------------
    // Compacta (PAN-38)

    fn compact_view(&mut self, ui: &mut Ui, p: &mut Pane, idx: usize, acts: &mut Vec<Action>) {
        let active = self.tabs[self.cur_tab].active == idx;
        let px = self.s.list_px();
        let letter = name_font(ui, false).size;
        let cell_h = row_height(px, letter);
        let cell_w = (260.0 * (letter / 14.0).clamp(1.0, 2.0)).round();
        let per_col = (((ui.available_height() - 16.0) / cell_h).floor() as usize).max(1);
        p.page_rows = per_col;
        let n = p.visible.len();
        let total_w = n.div_ceil(per_col) as f32 * cell_w + 12.0;
        let from = p.begin(0, ui.available_width(), total_w, |pos| ((pos / per_col) as f32 * cell_w + 6.0, cell_w));
        let cur = if p.scroll_to_current { p.current_pos() } else { None };
        // Solo hay hacia los lados: la rueda también va por ahí (SCR-08).
        ui.style_mut().always_scroll_the_only_direction = true;
        let out = scroller(ui, ScrollArea::horizontal(), IdSalt::new(("compacta", p.id)), 0, from).show_viewport(ui, |ui, vp| {
            ui.set_width(total_w);
            ui.set_height(ui.available_height());
            let origin = ui.max_rect().min + vec2(6.0, 6.0);
            let at = |pos: usize| Rect::from_min_size(origin + vec2((pos / per_col) as f32 * cell_w, (pos % per_col) as f32 * cell_h), vec2(cell_w - 4.0, cell_h));
            let columns = |left: f32, right: f32| {
                let first = (left / cell_w).floor() as usize;
                let last = (right / cell_w).floor() as usize;
                first.saturating_mul(per_col).min(n)..last.saturating_add(1).saturating_mul(per_col).min(n)
            };
            if let Some(band) = p.band_at(ui, 0, 0) {
                let hits = columns(band.left() - origin.x, band.right() - origin.x)
                    .filter(|pos| at(*pos).intersects(band)).filter_map(|pos| p.key_at(pos)).collect();
                p.band_pick(hits);
            }
            if let Some(pos) = cur {
                ui.scroll_to_rect(at(pos), None);
            }
            for pos in columns(vp.min.x - 6.0, vp.max.x - 6.0) {
                let cell = at(pos);
                p.drawn.push((pos, cell));
                let e = &p.entries[p.visible[pos].0];
                let key = path_key(&e.path);
                let resp = Self::tip(ui.interact(cell, ui.scope_id().with(("e", &key)), Sense::click_and_drag()), e, None);
                let st = State { hot: resp.hovered(), ..State::of(ui, p, e, &key) };
                self.draw_back(ui, cell, st, 6.0);
                let icon = Rect::from_center_size(pos2(cell.left() + 6.0 + px * 0.5, cell.center().y), Vec2::splat(px));
                self.draw_icon(ui, e, icon, st.dim);
                let name = Rect::from_min_max(pos2(icon.right() + 8.0, cell.top()), pos2(cell.right() - 6.0, cell.bottom()));
                let mut end = name.right();
                if e.is_dir && p.loc != Location::Trash {
                    self.drop_zones.push(DropZone { rect: cell, to: Location::Dir(e.path.clone()) });
                }
                if st.renaming {
                    self.rename_field(ui, p, idx, edit_rect(name), acts);
                } else {
                    end = self.draw_name(ui, p, name, e, &key, st, active);
                }
                self.item_response(ui, p, idx, pos, &resp, grab(icon, end), acts);
                self.view_menu(p, Some(&key), &resp, under(icon), |app, m| app.item_menu(m, p, acts));
            }
        });
        p.offset = out.state.clamped_offset().x;
        p.sideways = out.content_size.x > out.inner_rect.width() + 1.0;
    }

    // -----------------------------------------------------------------------
    // Lista, Lista detallada y Árbol (PAN-39, PAN-42)

    fn list_view(&mut self, ui: &mut Ui, p: &mut Pane, idx: usize, detailed: bool, acts: &mut Vec<Action>) {
        let lk = self.look();
        let active = self.tabs[self.cur_tab].active == idx;
        let px = self.s.list_px();
        // Crece con la letra de las vistas (Ajustes → Apariencia).
        let letter = name_font(ui, false).size;
        let row_h = row_height(px, letter);
        let tree = p.mode == 4;
        let in_trash = p.loc == Location::Trash;
        let full = ui.max_rect();

        // Los encabezados: pulsar uno ordena por él (PAN-41).
        let (head, body) = full.split_top_bottom_at_y(full.top() + (lk.size * 1.9).round());
        let small = FontId::proportional((letter * 0.92 * 2.0).round() / 2.0);
        let n = p.visible.len();
        let top = (p.offset / row_h) as usize;
        let near = top.saturating_sub(500).min(n)..(top + 500).min(n);
        let cols = self.list_head(ui, p, head, detailed, (letter / 14.0).clamp(0.8, 2.0), &small, near, acts);
        // Lo que ocupan las carpetas, si está la columna en la que se ve.
        let scale = if cols.iter().any(|c| c.col == Col::Size) {
            self.measure_spaces(ui, p);
            self.space_scale(p)
        } else {
            None
        };

        let body = body.with_min_y(body.top() + 1.0);
        let mut bui = ui.new_child(UiBuilder::new().max_rect(body));
        bui.set_clip_rect(body.intersect(ui.clip_rect()));
        p.area = body;
        p.page_rows = ((body.height() / row_h).floor() as usize).max(1);
        let total = n as f32 * row_h + 8.0;
        let from = p.begin(1, body.height(), total, |pos| (3.0 + pos as f32 * row_h, row_h));
        let cur = if p.scroll_to_current { p.current_pos() } else { None };
        let out = scroller(&bui, ScrollArea::vertical(), IdSalt::new(("lista", p.id)), 1, from).show_viewport(&mut bui, |ui, vp| {
            ui.set_height(total);
            ui.set_width(ui.available_width());
            let origin = ui.max_rect().min + vec2(4.0, 3.0);
            if let Some(c) = cur {
                ui.scroll_to_rect(Rect::from_min_size(origin + vec2(0.0, c as f32 * row_h), vec2(10.0, row_h)), None);
            }
            if let Some(band) = p.band_at(ui, 0, 1) {
                let hits = rows_in(band, origin.y, row_h, n).filter_map(|pos| p.key_at(pos)).collect();
                p.band_pick(hits);
            }
            let first = (vp.min.y / row_h).floor().max(0.0) as usize;
            let last = ((vp.max.y / row_h).ceil() as usize + 1).min(n);
            for pos in first..last {
                let row = Rect::from_min_size(origin + vec2(0.0, pos as f32 * row_h), vec2(ui.max_rect().width() - 8.0, row_h));
                p.drawn.push((pos, row));
                let e = p.entries[p.visible[pos].0].clone();
                let key = path_key(&e.path);
                let resp = Self::tip(ui.interact(row, ui.scope_id().with(("e", &key)), Sense::click_and_drag()), &e, scale.and_then(|s| self.space_tip(&e, s.1)));
                let st = State { hot: resp.hovered(), ..State::of(ui, p, &e, &key) };
                self.draw_back(ui, row, st, 6.0);
                let mut held = Rect::NOTHING;
                let mut x = row.left() + 4.0;
                for c in &cols {
                    let cell = Rect::from_min_size(pos2(x, row.top()), vec2(c.w, row_h));
                    x += c.w;
                    if c.col != Col::Name {
                        self.draw_cell(ui, c.col, &e, cell, in_trash, &small);
                        if let Some((most, _)) = scale.filter(|_| c.col == Col::Size) {
                            self.draw_space(ui, &e, cell, most);
                        }
                        continue;
                    }
                    let mut left = cell.left() + 6.0;
                    if tree {
                        left += p.depth.get(pos).copied().unwrap_or(0) as f32 * 18.0;
                        if e.is_dir {
                            let arrow = Rect::from_min_size(pos2(left - 4.0, row.top()), vec2(18.0, row_h));
                            let ar = ui.interact(arrow, ui.scope_id().with(("flecha", &key)), Sense::click());
                            let icon = if p.expanded.contains(&key) { Icon::ChevronDown } else { Icon::ChevronRight };
                            crate::spots::mark("desplegar", arrow);
                            lineicons::draw(ui.painter(), arrow.center(), 9.0, icon, if ar.hovered() { lk.fg } else { lk.muted });
                            if ar.clicked() {
                                acts.push(Action::ToggleExpand(idx, e.path.clone(), None));
                            }
                        }
                        left += 18.0;
                    }
                    let icon = Rect::from_center_size(pos2(left + px * 0.5, row.center().y), Vec2::splat(px));
                    self.draw_icon(ui, &e, icon, st.dim);
                    let name = Rect::from_min_max(pos2(icon.right() + 8.0, row.top()), pos2(cell.right() - 6.0, row.bottom()));
                    let mut end = name.right();
                    if st.renaming {
                        self.rename_field(ui, p, idx, edit_rect(name), acts);
                    } else {
                        end = self.draw_name(ui, p, name, &e, &key, st, active);
                    }
                    held = grab(icon, end);
                }
                if e.is_dir && !in_trash {
                    self.drop_zones.push(DropZone { rect: row, to: Location::Dir(e.path.clone()) });
                }
                self.item_response(ui, p, idx, pos, &resp, held, acts);
                self.view_menu(p, Some(&key), &resp, under(held), |app, m| app.item_menu(m, p, acts));
            }
        });
        p.offset = out.state.clamped_offset().y;
    }

    /// Lo que dice una columna que no es el nombre, en gris.
    fn draw_cell(&self, ui: &Ui, c: Col, e: &Entry, cell: Rect, in_trash: bool, small: &FontId) {
        let text = self.cell_text(c, e, in_trash);
        let font = cell_font(c, small);
        let room = cell.width() - 14.0;
        let text = if c == Col::Location { elide_middle(ui, &text, &font, room - 2.0) } else { text };
        let left = match c {
            Col::Size => cell.right() - 14.0 - text_w(ui, &text, font.clone()).min(room - 4.0),
            _ => cell.left() + 6.0,
        };
        line(ui.painter(), pos2(left, cell.center().y), room, &text, font, self.pal.fg_dim);
    }

    // -----------------------------------------------------------------------
    // Columnas (PAN-43)

    fn columns_view(&mut self, ui: &mut Ui, p: &mut Pane, idx: usize, acts: &mut Vec<Action>) {
        let lk = self.look();
        let active = self.tabs[self.cur_tab].active == idx;
        let px = self.s.list_px();
        // Crece con la letra de las vistas (Ajustes → Apariencia).
        let letter = name_font(ui, false).size;
        let row_h = row_height(px, letter);
        let k = (letter / 14.0).clamp(1.0, 2.0);
        self.cols.settle(ui, k);
        let ncols = 1 + p.columns.len();
        let full = ui.max_rect();
        p.page_rows = ((full.height() / row_h).floor() as usize).max(1);
        let from = p.begin(1, full.height() - 8.0, p.visible.len() as f32 * row_h + 4.0, |pos| (pos as f32 * row_h, row_h));
        let cur = if p.scroll_to_current { p.current_at() } else { None };
        // Mientras se ensancha una de en medio, nada se mueve por su cuenta.
        let stick = !self.cols.stretching(ncols - 1);
        let out = scroller(ui, ScrollArea::horizontal(), IdSalt::new(("columnas", p.id)), 0, None).stick_to_right(stick).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for level in 0..ncols {
                    let (rect, _) = ui.allocate_exact_size(vec2(self.cols.step(level, k), full.height() - 2.0), Sense::hover());
                    ui.painter().vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, lk.border));
                    if self.cols.step_edge(ui, &lk, level, rect, k) {
                        let wide = |e: &Entry| text_w(ui, &e.display, name_font(ui, e.is_dir)) + if e.is_dir { 22.0 } else { 6.0 } + if places::tag_of(&self.s, &e.path).is_some() { 16.0 } else { 0.0 };
                        let widest = (0..p.level_rows(level).min(1000)).map(|pos| wide(p.level_row(level, pos))).fold(0.0, f32::max);
                        self.cols.set_step(level, widest + px + 23.0, k);
                    }
                    if p.band_level(level, rect, level + 1 == ncols) {
                        acts.push(Action::OpenColumn(idx, level, None));
                    }
                    let mut cui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(4.0, 3.0))).id_salt(("col", level)));
                    let count = p.level_rows(level);
                    let open_child = p.columns.get(level).map(|c| path_key(&c.path));
                    if level > 0 && count == 0 {
                        let msg = if p.columns[level - 1].loading { String::new() } else { tr("Carpeta vacía") };
                        cui.painter().text(rect.center(), Align2::CENTER_CENTER, msg, lk.font(1.0), lk.muted);
                        continue;
                    }
                    // Cada carpeta, con su desplazamiento.
                    let salt = match level.checked_sub(1) {
                        None => IdSalt::new(("colv", p.id)),
                        Some(i) => IdSalt::new(("colv", p.id, &p.columns[i].path)),
                    };
                    let out = scroller(&cui, ScrollArea::vertical(), salt, 1, from.filter(|_| level == 0)).show_viewport(&mut cui, |ui, vp| {
                        ui.set_height(count as f32 * row_h + 4.0);
                        ui.set_width(ui.available_width());
                        let origin = ui.max_rect().min;
                        let first = (vp.min.y / row_h).floor().max(0.0) as usize;
                        let last = ((vp.max.y / row_h).ceil() as usize + 1).min(count);
                        if let Some((_, c)) = cur.filter(|c| c.0 == level) {
                            let row = Rect::from_min_size(origin + vec2(0.0, c as f32 * row_h), vec2(10.0, row_h));
                            // Si no se ve, en medio; en la primera, de eso se ocupa `begin`.
                            let view = ui.clip_rect();
                            let hidden = row.top() < view.top() || row.bottom() > view.bottom();
                            ui.scroll_to_rect(row, (level > 0 && hidden).then_some(Align::Center));
                        }
                        if let Some(band) = p.band_at(ui, level, 1) {
                            let here = band.x_range().intersects(rect.x_range());
                            let hits = rows_in(band, origin.y, row_h, count).filter(|_| here).map(|pos| path_key(&p.level_row(level, pos).path)).collect();
                            p.band_pick(hits);
                        }
                        for pos in first..last {
                            let e = &p.level_row(level, pos).clone();
                            let key = path_key(&e.path);
                            let row = Rect::from_min_size(origin + vec2(0.0, pos as f32 * row_h), vec2(ui.max_rect().width(), row_h));
                            if level == 0 {
                                p.drawn.push((pos, row));
                            } else if p.current.as_deref() == Some(key.as_str()) {
                                p.typed.over = Some(row);
                            }
                            let resp = Self::tip(ui.interact(row, ui.scope_id().with(("e", &key)), Sense::click_and_drag()), e, None);
                            let st = State { hot: resp.hovered(), ..State::of(ui, p, e, &key) };
                            if !st.sel && open_child.as_deref() == Some(key.as_str()) {
                                // La que está abierta en la columna siguiente.
                                ui.painter().rect_filled(row, lk.radius.min(6.0), mix(lk.surface, lk.raised, 0.75));
                            }
                            self.draw_back(ui, row, st, 6.0);
                            let icon = Rect::from_center_size(pos2(row.left() + 6.0 + px * 0.5, row.center().y), Vec2::splat(px));
                            self.draw_icon(ui, e, icon, st.dim);
                            let right = row.right() - if e.is_dir { 22.0 } else { 6.0 };
                            let name = Rect::from_min_max(pos2(icon.right() + 8.0, row.top()), pos2(right, row.bottom()));
                            let mut end = name.right();
                            if level == 0 && st.renaming {
                                self.rename_field(ui, p, idx, edit_rect(name), acts);
                            } else {
                                end = self.draw_name(ui, p, name, e, &key, st, active);
                            }
                            let held = grab(icon, end);
                            if e.is_dir {
                                lineicons::draw(ui.painter(), pos2(row.right() - 11.0, row.center().y), 9.0, Icon::ChevronRight, lk.muted);
                                self.drop_zones.push(DropZone { rect: row, to: Location::Dir(e.path.clone()) });
                            }
                            if level == 0 {
                                self.item_response(ui, p, idx, pos, &resp, held, acts);
                            } else {
                                if resp.clicked() || resp.secondary_clicked() || resp.drag_started() {
                                    if !active {
                                        acts.push(Action::FocusPane(idx));
                                    }
                                    if resp.clicked() || resp.secondary_clicked() && !st.sel {
                                        p.select_only(key.clone());
                                    }
                                }
                                if resp.double_clicked() && !e.is_dir {
                                    acts.push(Action::Open(vec![e.path.clone()]));
                                }
                                if drag_item(ui, p, &resp, &key, held, level, acts) {
                                    acts.push(Action::OpenColumn(idx, level, None));
                                }
                            }
                            if resp.clicked() {
                                // Elegir una carpeta abre la siguiente columna; un archivo cierra las de detrás.
                                let path = if e.is_dir { Some(e.path.clone()) } else { None };
                                acts.push(Action::OpenColumn(idx, level, path));
                            }
                            self.view_menu(p, Some(&key), &resp, under(held), |app, m| app.item_menu(m, p, acts));
                        }
                    });
                    if level == 0 {
                        p.offset = out.state.clamped_offset().y;
                    }
                }
            });
        });
        p.sideways = out.content_size.x > out.inner_rect.width() + 1.0;
    }
}

/// Por dónde se coge una fila para llevársela: el icono y el nombre, que acaba en `end`.
fn grab(icon: Rect, end: f32) -> Rect {
    Rect::from_min_max(pos2(icon.left() - 4.0, icon.top() - 40.0), pos2(end + 4.0, icon.bottom() + 40.0))
}

/// Dónde se abre el menú de una fila pedido con el teclado: al pie de su icono.
fn under(icon: Rect) -> Pos2 {
    pos2(icon.left() + 16.0, icon.center().y + 8.0)
}

/// Las filas que toca un recuadro, de `n` que miden `row_h` y empiezan en `top`.
fn rows_in(band: Rect, top: f32, row_h: f32, n: usize) -> std::ops::Range<usize> {
    let row = |y: f32| ((y - top) / row_h).floor().max(0.0) as usize;
    if band.bottom() < top { 0..0 } else { row(band.top())..(row(band.bottom()) + 1).min(n) }
}

/// El nombre bajo un icono, centrado. Si no cabe en sus líneas, se corta la última: en las
/// tarjetas, por el final; en los iconos, por el centro, que así se ve cómo acaba (PAN-33).
fn icon_name(ui: &Ui, e: &Entry, width: f32, grid: &Grid, color: Color32) -> Arc<Galley> {
    let (font, width) = (name_font(ui, false), width - 10.0);
    let lay = |text: String| {
        let mut job = LayoutJob::simple(text, font.clone(), color, width);
        job.sections[0].format.italics = e.is_link;
        job.wrap.max_rows = grid.rows;
        job.halign = Align::Center;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let g = lay(e.display.clone());
    if !g.elided || grid.detail.is_some() {
        return g;
    }
    // Las primeras, como estaban; en la última, el principio y el final de lo que queda.
    let mut rest = e.display.chars();
    let mut text = String::new();
    for row in &g.rows[..grid.rows - 1] {
        text.extend(rest.by_ref().take(row.char_count_excluding_newline().0));
        text.push('\n');
    }
    lay(text + &elide_middle(ui, rest.as_str().trim_start(), &font, width))
}

/// El campo para cambiar el nombre que va en `name`: el texto se queda donde estaba.
fn edit_rect(name: Rect) -> Rect {
    Rect::from_min_max(pos2(name.left() - 7.0, name.top() + 1.0), pos2(name.right() + 4.0, name.bottom() - 1.0))
}
