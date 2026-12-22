//! Estado de un panel: lugar, historial, elementos y selección (PAN-01…). Ni filtra ni
//! busca: eso es cosa del panel «Buscar» de la barra lateral (`search_panel`).

use crate::chores::Load;
use crate::gestures::Band;
use egui::{Key, Pos2, Rect, Vec2};
use luna_core::collate::fold;
use luna_core::places::path_key;
use luna_core::view::GroupKey;
use luna_core::{Entry, Location};
use luna_integrations::git::RepoStatus;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

/// Segundos sin teclear tras los que lo escrito en la lista empieza otro nombre.
const TYPE_PAUSE: f64 = 1.0;

/// Por dónde empieza a verse la lista la próxima vez que se pinte.
#[derive(Clone, Debug, PartialEq)]
pub enum Start {
    /// A tanto del principio.
    At(f32),
    /// Con ese punto de ese elemento (`part`: de 0 a 1 en él) ahí, contado desde la esquina de la
    /// vista: lo que se está mirando sigue en su sitio al cambiar de tamaño o de vista.
    Keep { key: String, part: Vec2, at: Vec2 },
}

pub struct Rename {
    pub key: String,
    pub path: PathBuf,
    pub text: String,
    pub first: bool,
}

pub struct Pane {
    pub id: u64,
    pub loc: Location,
    pub back: Vec<Location>,
    pub fwd: Vec<Location>,
    pub mode: i64,
    pub entries: Vec<Entry>,
    /// Índices visibles, ordenados, con su grupo.
    pub visible: Vec<(usize, GroupKey)>,
    pub dirty: bool,
    /// Hay que mirar si falta por medir lo que ocupa alguna carpeta.
    pub measure: bool,
    pub selected: HashSet<String>,
    pub current: Option<String>,
    pub anchor: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    pub gen: u64,
    /// Lo tecleado en la lista para saltar a un nombre, y cuándo (segundos).
    pub typed: String,
    typed_at: f64,
    pub rename: Option<Rename>,
    /// Lo que hay que seleccionar cuando llegue el listado.
    pub pending_select: Vec<PathBuf>,
    pub pending_rename: Option<PathBuf>,
    pub free: Option<(u64, u64)>,
    pub scroll_to_current: bool,
    /// Dónde se ven sus archivos, y lo que se pintó la última vez (la posición y el sitio).
    pub area: Rect,
    pub drawn: Vec<(usize, Rect)>,
    /// ¿Hay algo que desplazar a los lados?
    pub sideways: bool,
    /// Cuánto se ha desplazado la lista, y cuánto lo estaba (y en qué vista) en cada carpeta
    /// de la que se ha salido.
    pub offset: f32,
    seen: HashMap<String, (i64, f32)>,
    pub start: Option<Start>,
    /// El recuadro que se está estirando.
    pub band: Option<Band>,
    pub path_edit: Option<String>,
    pub path_focus: bool,
    pub watched: Option<PathBuf>,
    /// Carpetas desplegadas (Árbol) y de las columnas que se vigilan además de la del panel (PAN-42).
    pub watched_extra: Vec<PathBuf>,
    pub reload_at: Option<Instant>,
    /// Filas por página de la última vez que se pintó (para las flechas).
    pub page_rows: usize,
    /// En la vista de iconos, los elementos de cada fila (dónde empieza y dónde acaba).
    pub rows: Vec<(usize, usize)>,
    pub(crate) icon_layout: Option<crate::views::IconLayout>,
    /// Elementos cortados (se pintan atenuados).
    pub cut: HashSet<String>,
    /// Elementos del listado propio de la carpeta (los siguientes son hijos desplegados del Árbol).
    pub base_len: usize,
    /// Profundidad de cada posición de `visible` (Árbol).
    pub depth: Vec<u8>,
    /// Carpetas desplegadas en el Árbol (claves) y su contenido ya leído.
    pub expanded: HashSet<String>,
    pub tree_children: HashMap<String, Vec<Entry>>,
    /// Columnas a la derecha de la primera (vista Columnas, PAN-43).
    pub columns: Vec<Column>,
    /// Estado git de la carpeta (PAN-75…79).
    pub git: Option<RepoStatus>,
    /// El que se está leyendo (y de qué carpeta), y si hay que pedir otro al acabar.
    pub git_load: Option<(PathBuf, Load<Option<RepoStatus>>)>,
    pub git_again: bool,
    /// Cuándo se pide otra vez, y la carpeta `.git` que se vigila para saberlo.
    pub git_at: Option<Instant>,
    pub git_watched: Option<PathBuf>,
    /// La carpeta cuya lista se ha leído como administrador (L20).
    pub as_admin: Option<PathBuf>,
}

pub struct Column {
    pub path: PathBuf,
    pub entries: Vec<Entry>,
    pub visible: Vec<usize>,
    pub loading: bool,
}

impl Pane {
    pub fn new(id: u64, loc: Location, mode: i64) -> Pane {
        Pane {
            id,
            loc,
            back: Vec::new(),
            fwd: Vec::new(),
            mode,
            entries: Vec::new(),
            visible: Vec::new(),
            dirty: true,
            measure: true,
            selected: HashSet::new(),
            current: None,
            anchor: None,
            loading: true,
            error: None,
            gen: 0,
            typed: String::new(),
            typed_at: 0.0,
            rename: None,
            pending_select: Vec::new(),
            pending_rename: None,
            free: None,
            scroll_to_current: false,
            area: Rect::NOTHING,
            drawn: Vec::new(),
            sideways: false,
            offset: 0.0,
            seen: HashMap::new(),
            start: None,
            band: None,
            path_edit: None,
            path_focus: false,
            watched: None,
            watched_extra: Vec::new(),
            reload_at: None,
            page_rows: 10,
            rows: Vec::new(),
            icon_layout: None,
            cut: HashSet::new(),
            base_len: 0,
            depth: Vec::new(),
            expanded: HashSet::new(),
            tree_children: HashMap::new(),
            columns: Vec::new(),
            git: None,
            git_load: None,
            git_again: false,
            git_at: None,
            git_watched: None,
            as_admin: None,
        }
    }

    /// Se va a salir de esta carpeta: se apunta por dónde se iba.
    pub fn leave(&mut self) {
        // Con muchas, se empieza de nuevo: solo es una comodidad.
        if self.seen.len() > 500 {
            self.seen.clear();
        }
        self.seen.insert(self.loc.uri(), (self.mode, self.offset));
    }

    /// Se ha vuelto a esta carpeta: por donde se iba, si se ve igual que entonces.
    pub fn come_back(&mut self) {
        if let Some((_, y)) = self.seen.get(&self.loc.uri()).filter(|(mode, _)| *mode == self.mode) {
            self.start = Some(Start::At(*y));
        }
    }

    /// Para que al cambiar de tamaño o de vista se siga viendo lo mismo: lo que hay en `at` o,
    /// sin él, lo señalado por las flechas, si se ve, o lo primero que se ve entero.
    pub fn hold(&mut self, at: Option<Pos2>) {
        let (view, cur) = (self.area, self.current_pos());
        let inside = |r: &Rect| r.top() >= view.top() - 1.0 && r.left() >= view.left() - 1.0;
        let found = match at {
            Some(at) => self.drawn.iter().min_by(|a, b| a.1.distance_to_pos(at).total_cmp(&b.1.distance_to_pos(at))),
            None => self.drawn.iter().find(|(pos, r)| Some(*pos) == cur && view.intersects(*r)).or_else(|| self.drawn.iter().find(|(_, r)| inside(r))),
        };
        let Some(&(pos, r)) = found else { return };
        let Some(key) = self.key_at(pos) else { return };
        let at = at.unwrap_or(r.min);
        let part = ((at - r.min) / r.size()).clamp(Vec2::ZERO, Vec2::splat(1.0));
        self.start = Some(Start::Keep { key, part, at: at - view.min });
    }

    /// Cuánto hay que desplazar la vista al pintarla, si acaba de llegar o de cambiar de tamaño.
    /// `side`: hacia dónde sigue la lista (0 = a la derecha, 1 = hacia abajo); `room` y `total`:
    /// lo que se ve y lo que mide entera; `place`: dónde empieza un elemento y lo que mide.
    pub fn begin(&mut self, side: usize, room: f32, total: f32, place: impl Fn(usize) -> (f32, f32)) -> Option<f32> {
        let mut y = match self.start.take()? {
            Start::At(y) => y,
            Start::Keep { key, part, at } => {
                let (from, size) = place(self.visible.iter().position(|(i, _)| path_key(&self.entries[*i].path) == key)?);
                from + part[side] * size - at[side]
            }
        };
        // Si hay que enseñar el de las flechas y no se iba a ver, en medio.
        if let Some(pos) = self.current_pos().filter(|_| std::mem::take(&mut self.scroll_to_current)) {
            let (from, size) = place(pos);
            if from < y || from + size > y + room {
                y = from + (size - room) * 0.5;
            }
        }
        Some(y.min(total - room).max(0.0))
    }

    pub fn entry_by_key(&self, key: &str) -> Option<&Entry> {
        let cols = self.columns.iter().flat_map(|c| c.entries.iter());
        self.visible.iter().map(|(i, _)| &self.entries[*i]).chain(cols).find(|e| path_key(&e.path) == key)
    }

    /// Posición en `visible` del elemento actual.
    pub fn current_pos(&self) -> Option<usize> {
        let k = self.current.as_ref()?;
        self.visible.iter().position(|(i, _)| &path_key(&self.entries[*i].path) == k)
    }

    pub fn key_at(&self, pos: usize) -> Option<String> {
        self.visible.get(pos).map(|(i, _)| path_key(&self.entries[*i].path))
    }

    /// Cuántos elementos hay en una columna de la vista Columnas (la 0, la carpeta del panel).
    pub fn level_rows(&self, level: usize) -> usize {
        level.checked_sub(1).map_or(self.visible.len(), |i| self.columns[i].visible.len())
    }

    /// El que está en la fila `pos` de esa columna.
    pub fn level_row(&self, level: usize, pos: usize) -> &Entry {
        match level.checked_sub(1) {
            None => &self.entries[self.visible[pos].0],
            Some(i) => &self.columns[i].entries[self.columns[i].visible[pos]],
        }
    }

    /// Elementos seleccionados, en el orden en que se ven (también los de las columnas).
    pub fn selection(&self) -> Vec<&Entry> {
        if self.selected.is_empty() {
            return Vec::new();
        }
        let first = self.visible.iter().map(|(i, _)| &self.entries[*i]);
        let cols = self.columns.iter().flat_map(|c| c.visible.iter().map(move |i| &c.entries[*i]));
        let mut seen = HashSet::new();
        first
            .chain(cols)
            .filter(|e| {
                let k = path_key(&e.path);
                self.selected.contains(&k) && seen.insert(k)
            })
            .collect()
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.selection().into_iter().map(|e| e.path.clone()).collect()
    }

    pub fn select_only(&mut self, key: String) {
        self.selected.clear();
        self.selected.insert(key.clone());
        self.anchor = Some(key.clone());
        self.current = Some(key);
    }

    /// ¿El espacio es del nombre que se está escribiendo? Si ninguno sigue así, no lo es.
    pub fn space_follows(&self, now: f64) -> bool {
        let want = fold(&format!("{} ", self.typed));
        let typing = !self.typed.is_empty() && now - self.typed_at <= TYPE_PAUSE;
        typing && self.visible.iter().any(|(i, _)| fold(&self.entries[*i].display).starts_with(&want))
    }

    /// Escribir en la lista salta al siguiente elemento cuyo nombre empieza así, sin mirar
    /// mayúsculas ni tildes (PAN-61). Las letras seguidas se suman; repetir la misma va
    /// pasando por los que empiezan por ella. `now`: segundos.
    pub fn jump_to_name(&mut self, text: &str, now: f64) {
        if now - self.typed_at > TYPE_PAUSE {
            self.typed.clear();
        }
        // Un espacio solo cuenta dentro de un nombre ya empezado.
        let mut text: String = text.chars().filter(|c| !c.is_control()).collect();
        if self.typed.is_empty() {
            text = text.trim_start().to_string();
        }
        if text.is_empty() {
            return;
        }
        self.typed.push_str(&text);
        self.typed_at = now;
        let typed = fold(&self.typed);
        let Some(first) = typed.chars().next() else { return };
        let same = typed.chars().all(|c| c == first);
        let want = if same { first.to_string() } else { typed };
        // Con una sola letra se busca a partir del siguiente; al seguir un nombre, el actual
        // también vale.
        let from = match self.current_pos() {
            Some(p) if same => p + 1,
            Some(p) => p,
            None => 0,
        };
        let n = self.visible.len();
        let hit = (from..from + n).map(|i| i % n).find(|i| fold(&self.entries[self.visible[*i].0].display).starts_with(&want));
        if let Some(key) = hit.and_then(|i| self.key_at(i)) {
            self.select_only(key);
            self.scroll_to_current = true;
        }
    }

    /// En la vista de iconos, el que queda `by` filas más abajo (o más arriba), en su misma
    /// columna: los grupos no acaban todos a lo ancho (PAN-37).
    fn rows_away(&self, pos: usize, by: i64) -> Option<usize> {
        let row = self.rows.iter().position(|(a, b)| (*a..*b).contains(&pos))?;
        let to = (row as i64 + by).clamp(0, self.rows.len() as i64 - 1) as usize;
        let (a, b) = self.rows[to];
        Some(if to == row { pos } else { (a + pos - self.rows[row].0).min(b - 1) })
    }

    /// Adónde llevan las flechas y compañía desde `pos` (KEY-46).
    pub fn step(&self, pos: usize, k: Key) -> usize {
        let last = self.visible.len().saturating_sub(1);
        let rows = self.page_rows.max(1);
        // Cuánto salta cada una: en Compacta la lista va de arriba abajo y sigue a la derecha.
        let (icons, side) = (self.mode == 0, if self.mode == 1 { rows as i64 } else { 0 });
        let by = match k {
            Key::Home => return 0,
            Key::End => return last,
            Key::ArrowUp => -1,
            Key::ArrowDown => 1,
            Key::PageUp => -(rows as i64),
            Key::PageDown => rows as i64,
            Key::ArrowLeft if icons => return pos.saturating_sub(1),
            Key::ArrowRight if icons => return (pos + 1).min(last),
            Key::ArrowLeft => -side,
            Key::ArrowRight => side,
            _ => 0,
        };
        if icons {
            return self.rows_away(pos, by).unwrap_or(pos);
        }
        (pos as i64 + by).clamp(0, last as i64) as usize
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
    }

    pub fn select_range(&mut self, to: usize, add: bool) {
        let from = self
            .anchor
            .as_ref()
            .and_then(|a| self.visible.iter().position(|(i, _)| &path_key(&self.entries[*i].path) == a))
            .unwrap_or(to);
        if !add {
            self.selected.clear();
        }
        let (a, b) = if from <= to { (from, to) } else { (to, from) };
        for p in a..=b {
            if let Some(k) = self.key_at(p) {
                self.selected.insert(k);
            }
        }
        self.current = self.key_at(to);
    }

    pub fn select_all(&mut self) {
        self.selected = self.visible.iter().map(|(i, _)| path_key(&self.entries[*i].path)).collect();
    }

    pub fn invert_selection(&mut self) {
        let all: HashSet<String> = self.visible.iter().map(|(i, _)| path_key(&self.entries[*i].path)).collect();
        self.selected = all.difference(&self.selected).cloned().collect();
    }

    /// Quita de la selección lo que ya no se ve.
    pub fn prune_selection(&mut self) {
        let mut all: HashSet<String> = self.visible.iter().map(|(i, _)| path_key(&self.entries[*i].path)).collect();
        all.extend(self.columns.iter().flat_map(|c| c.entries.iter().map(|e| path_key(&e.path))));
        self.selected.retain(|k| all.contains(k));
        if self.current.as_ref().map(|c| !all.contains(c)).unwrap_or(false) {
            self.current = None;
        }
    }

}
