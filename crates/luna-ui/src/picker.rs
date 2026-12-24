//! Elegir una carpeta o un archivo, como la ventana «Abrir archivo» de Cid: los lugares a la
//! izquierda, la ruta que se puede escribir, un filtro que criba según se teclea y la lista,
//! que se ordena por sus cabeceras. Con las flechas, Intro y Retroceso se maneja sin ratón. El
//! clic derecho crea carpetas y cambia nombres (también Ctrl+Mayús+N y F2).

use crate::app::{Action, LunaApp};
use crate::fileicons;
use crate::frame::expand_env;
use crate::lineicons::{self, Icon};
use crate::sidebar::{drive_icon, place_icon};
use crate::theme::mix;
use crate::widgets::{self, line, Look};
use crossbeam_channel::Receiver;
use egui::text::{CCursor, CCursorRange};
use egui::{pos2, vec2, Align2, Id, Key, Modifiers, Popup, Rect, ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, Vec2};
use luna_core::bg::Waker;
use luna_core::collate::fold;
use luna_core::format::{self, DateStyle};
use luna_core::i18n::{tr, trf};
use luna_core::names::stem_and_ext;
use luna_core::places::same_path;
use luna_core::{Entry, Location};
use std::path::{Path, PathBuf};

/// Para qué se elige.
#[derive(Clone)]
pub enum Pick {
    /// La carpeta a la que se llevan `paths`.
    Transfer { moving: bool, paths: Vec<PathBuf> },
    /// La carpeta en la que se extraen esos comprimidos.
    Extract(Vec<PathBuf>),
    /// Una clave pública de GnuPG (GPG-32).
    Key,
}

impl Pick {
    /// ¿Se elige una carpeta, y no un archivo?
    fn folder(&self) -> bool {
        matches!(self, Pick::Transfer { .. } | Pick::Extract(_))
    }

    /// ¿Se enseña ese archivo?
    fn takes(&self, e: &Entry) -> bool {
        let ext = || e.path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        match self {
            Pick::Transfer { .. } | Pick::Extract(_) => false,
            Pick::Key => ["asc", "gpg", "pgp", "key"].contains(&ext().as_str()),
        }
    }

    fn title(&self) -> String {
        match self {
            Pick::Transfer { moving: true, paths } => trf("Mover %1 elemento(s) a…", &[&paths.len().to_string()]),
            Pick::Transfer { moving: false, paths } => trf("Copiar %1 elemento(s) a…", &[&paths.len().to_string()]),
            Pick::Extract(paths) => match paths.as_slice() {
                [one] => trf("Extraer «%1» en…", &[&one.file_name().unwrap_or_default().to_string_lossy()]),
                many => trf("Extraer %1 comprimidos en…", &[&many.len().to_string()]),
            },
            Pick::Key => tr("Importar clave pública"),
        }
    }

    fn ok(&self) -> String {
        match self {
            Pick::Transfer { moving: true, .. } => tr("Mover aquí"),
            Pick::Transfer { moving: false, .. } => tr("Copiar aquí"),
            Pick::Extract(_) => tr("Extraer aquí"),
            Pick::Key => tr("Importar"),
        }
    }

    fn done(&self, chosen: PathBuf) -> Action {
        match self {
            Pick::Transfer { moving, paths } => Action::TransferPaths { moving: *moving, paths: paths.clone(), dest: chosen },
            Pick::Extract(paths) => Action::ExtractInto(paths.clone(), chosen),
            Pick::Key => Action::ImportKey(chosen),
        }
    }
}

type Listing = Result<Vec<Entry>, String>;

pub struct Picker {
    pick: Pick,
    pub dir: PathBuf,
    path_text: String,
    filter: String,
    entries: Vec<Entry>,
    error: Option<String>,
    rx: Option<Receiver<Listing>>,
    /// Los que se ven, en orden; `None`, por calcular.
    view: Option<Vec<usize>>,
    sel: Option<usize>,
    /// El que hay que elegir cuando llegue la lista.
    select: Option<PathBuf>,
    hidden: bool,
    /// Por qué columna se ordena y si es de mayor a menor.
    sort: (u8, bool),
    reveal: bool,
    first: bool,
    /// Había algo en el filtro en el fotograma anterior: ese Retroceso aún lo borra.
    erased: bool,
    /// El nombre de la carpeta que se está creando, y si se acaba de empezar.
    creating: Option<(String, bool)>,
    /// Lo que se está renombrando, el nombre que se escribe y si se acaba de empezar.
    renaming: Option<(PathBuf, String, bool)>,
    /// El nombre ya aceptado, para cambiarlo al acabar de pintar.
    renamed: Option<(PathBuf, String)>,
    waker: Waker,
}

impl Picker {
    pub fn new(pick: Pick, dir: PathBuf, waker: Waker) -> Picker {
        let mut p = Picker {
            pick,
            dir: PathBuf::new(),
            path_text: String::new(),
            filter: String::new(),
            entries: Vec::new(),
            error: None,
            rx: None,
            view: None,
            sel: None,
            select: None,
            hidden: false,
            sort: (0, false),
            reveal: false,
            first: true,
            erased: false,
            creating: None,
            renaming: None,
            renamed: None,
            waker,
        };
        p.go(dir);
        p
    }

    /// Pasa a `dir`, que se lee en segundo plano. `\\servidor` y una unidad sin barra valen.
    fn go(&mut self, dir: PathBuf) {
        let dir = luna_core::entry::normalize(&dir);
        self.path_text = dir.to_string_lossy().into_owned();
        self.dir = dir.clone();
        self.entries.clear();
        self.error = None;
        self.view = None;
        self.sel = None;
        self.filter.clear();
        self.creating = None;
        self.renaming = None;
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.rx = Some(rx);
        let (waker, pick) = (self.waker.clone(), self.pick.clone());
        std::thread::spawn(move || {
            let list = luna_core::entry::list_dir(&dir).map_err(|e| match e {
                luna_core::ListError::PermissionDenied => tr("No tienes permiso para ver esta carpeta."),
                luna_core::ListError::NotFound => tr("Esta carpeta ya no existe."),
                luna_core::ListError::Other(m) => m,
            });
            let _ = tx.send(list.map(|v| v.into_iter().filter(|e| e.is_dir || pick.takes(e)).collect()));
            waker();
        });
    }

    fn up(&mut self) {
        if let Some(parent) = self.dir.parent().map(|p| p.to_path_buf()) {
            let from = self.dir.clone();
            self.go(parent);
            self.select = Some(from);
        }
    }

    pub fn loading(&self) -> bool {
        self.rx.is_some()
    }

    fn receive(&mut self) {
        let Some(list) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.rx = None;
        self.view = None;
        match list {
            Ok(v) => self.entries = v,
            Err(e) => self.error = Some(e),
        }
    }

    /// Lo que se ve: cribado y ordenado, con las carpetas delante.
    fn arrange(&mut self) {
        if self.view.is_some() {
            return;
        }
        let want = fold(self.filter.trim());
        let shown = |e: &Entry| (self.hidden || !(e.hidden || e.system)) && (want.is_empty() || fold(&e.display).contains(&want));
        let mut v: Vec<usize> = (0..self.entries.len()).filter(|i| shown(&self.entries[*i])).collect();
        let (col, down) = self.sort;
        v.sort_by(|a, b| {
            let (x, y) = (&self.entries[*a], &self.entries[*b]);
            let ord = match col {
                1 => x.size.cmp(&y.size),
                2 => x.mtime.cmp(&y.mtime),
                _ => x.key.cmp(&y.key),
            };
            y.is_dir.cmp(&x.is_dir).then(if down { ord.reverse() } else { ord })
        });
        if let Some(want) = self.select.take_if(|_| self.rx.is_none()) {
            self.sel = v.iter().position(|i| same_path(&self.entries[*i].path, &want));
            self.reveal = self.sel.is_some();
        }
        self.view = Some(v);
    }

    /// El elemento elegido de la lista.
    fn chosen(&self) -> Option<&Entry> {
        self.view.as_ref()?.get(self.sel?).map(|i| &self.entries[*i])
    }

    /// Los nombres que se ven.
    #[cfg(test)]
    fn names(&self) -> Vec<&str> {
        self.view.iter().flatten().map(|i| self.entries[*i].display.as_str()).collect()
    }

    /// Crea la carpeta que se estaba nombrando; si no se puede, dice por qué.
    fn create(&mut self) {
        let Some((name, _)) = &self.creating else { return };
        let name = name.trim().to_string();
        if name.is_empty() {
            self.creating = None;
            return;
        }
        let made = self.dir.join(&name);
        let r = match luna_core::names::validate(&name) {
            Err(b) => Err(b.message()),
            Ok(()) if std::fs::symlink_metadata(&made).is_ok() => Err(trf("Ya existe «%1».", &[&name])),
            Ok(()) => std::fs::create_dir(&made).map_err(|e| luna_platform::io_error_text(&e)),
        };
        match r {
            Ok(()) => {
                let dir = self.dir.clone();
                self.go(dir);
                self.select = Some(made);
            }
            Err(m) => self.error = Some(m),
        }
    }

    /// Empieza una carpeta nueva: su nombre se escribe encima de la lista.
    fn new_folder(&mut self) {
        self.renaming = None;
        self.creating = Some((tr("Nueva carpeta"), true));
    }

    /// Empieza a cambiar el nombre de `path`, en su fila.
    fn start_rename(&mut self, path: PathBuf) {
        let Some(name) = self.entries.iter().find(|e| e.path == path).map(|e| e.display.clone()) else { return };
        self.creating = None;
        self.error = None;
        self.renaming = Some((path, name, true));
        self.reveal = true;
    }

    /// Algo ha cambiado de nombre: lo que se iba a llevar lo sigue, y en la lista queda elegido
    /// con el nombre nuevo.
    pub fn follow(&mut self, pairs: &[(PathBuf, PathBuf)]) {
        for (old, new) in pairs {
            if let Pick::Transfer { paths, .. } | Pick::Extract(paths) = &mut self.pick {
                for p in paths {
                    if let Ok(rest) = p.strip_prefix(old) {
                        *p = if rest.as_os_str().is_empty() { new.clone() } else { new.join(rest) };
                    }
                }
            }
            if let Some(e) = self.entries.iter_mut().find(|e| e.path == *old) {
                if let (Some(name), Ok(meta)) = (new.file_name(), std::fs::symlink_metadata(new)) {
                    *e = Entry::from_meta(name.to_os_string(), new.clone(), &meta);
                    self.select = Some(new.clone());
                    self.filter.clear();
                    self.view = None;
                }
            }
        }
    }
}

impl LunaApp {
    /// Abre la ventana para elegir a dónde llevar lo seleccionado (PAN-90).
    pub fn pick_dest(&mut self, moving: bool) {
        let paths = self.pane().selected_paths();
        if paths.is_empty() {
            return;
        }
        let dir = self.pane().loc.dir().map(|d| d.to_path_buf()).unwrap_or_else(|| self.kf.home.clone());
        let waker = self.waker.clone();
        self.open_dialog(crate::app::Dialog::Pick(Box::new(Picker::new(Pick::Transfer { moving, paths }, dir, waker))));
    }

    /// Abre la ventana para elegir la clave pública que se importa.
    pub fn pick_key(&mut self) {
        let dir = self.kf.downloads.clone().filter(|d| d.is_dir()).unwrap_or_else(|| self.kf.home.clone());
        let waker = self.waker.clone();
        self.open_dialog(crate::app::Dialog::Pick(Box::new(Picker::new(Pick::Key, dir, waker))));
    }

    /// Pinta la ventana; devuelve si sigue abierta.
    pub fn picker_dialog(&mut self, ctx: &egui::Context, p: &mut Picker, acts: &mut Vec<Action>) -> bool {
        p.receive();
        let lk = self.look();
        let size = vec2(920.0, 640.0) * lk.k();
        let (mut done, mut close) = (None, false);
        let shown = widgets::modal_fixed(ctx, "elegir", &lk, size, &p.pick.title(), |ui, r| {
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            if (p.creating.is_some() || p.renaming.is_some()) && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                p.creating = None;
                p.renaming = None;
                p.error = None;
            }
            let (body, foot) = widgets::foot(&lk, r);
            let (top, body) = body.split_top_bottom_at_y(body.top() + lk.bh());
            let body = body.with_min_y(body.top() + 12.0);
            let mut open = p.top_row(ui, &lk, top, enter, &mut done);
            p.arrange();
            open |= p.keys(ui, enter);
            let places_w = (176.0 * lk.k()).min(r.width() * 0.24);
            let (side, list) = body.split_left_right_at_x(body.left() + places_w);
            if let Some(d) = self.pick_places(ui, &lk, side, &p.dir) {
                p.go(d);
            }
            let style = DateStyle::from_index(self.s.date_format);
            open |= p.list(ui, &lk, list.with_min_x(list.left() + 12.0), style, self.s.size_iec);
            p.foot(ui, &lk, foot, &mut done, &mut close);
            if open {
                // Intro o doble clic: se entra en la carpeta; un archivo se elige.
                match p.chosen().map(|e| (e.is_dir, e.path.clone())) {
                    Some((true, d)) => p.go(d),
                    Some((false, f)) => done = Some(f),
                    None => {}
                }
            }
        });
        if let Some((path, name)) = p.renamed.take() {
            // Como en la lista de archivos: se puede deshacer, y marcadores y etiquetas lo siguen.
            if let Some(new) = self.rename_path(path.clone(), &name) {
                done = done.map(|d| if d == path { new.clone() } else { d });
                p.follow(&[(path, new)]);
                self.reload_soon();
            }
        }
        if let Some(chosen) = done {
            acts.push(p.pick.done(chosen));
            return false;
        }
        !close && !shown.esc
    }

    /// A la izquierda, los lugares de siempre, los discos y los marcadores. Devuelve el pulsado.
    fn pick_places(&self, ui: &mut Ui, lk: &Look, r: Rect, here: &Path) -> Option<PathBuf> {
        let mut list: Vec<(String, PathBuf, Icon)> = Vec::new();
        for (name, loc) in self.known_places() {
            if let Location::Dir(d) = &loc {
                list.push((name, d.clone(), place_icon(&loc, &self.kf)));
            }
        }
        list.extend(self.drives.iter().map(|d| (crate::disks::drive_name(d), d.root.clone(), drive_icon(d.kind))));
        for b in self.bookmarks.items() {
            let name = b.label.clone().unwrap_or_else(|| crate::app::display_name(&Location::Dir(b.path.clone()), &self.kf));
            list.push((name, b.path, Icon::Bookmark));
        }
        let mut go = None;
        let mut child = ui.new_child(UiBuilder::new().max_rect(r).id_salt("elegir-lugares"));
        child.set_clip_rect(r.intersect(ui.clip_rect()));
        child.spacing_mut().item_spacing.y = 2.0;
        ScrollArea::vertical().id_salt("lugares").auto_shrink([false, false]).show(&mut child, |ui| {
            for (name, path, icon) in list {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), widgets::row_h(lk) - 2.0), Sense::click());
                let on = same_path(&path, here);
                let p = ui.painter();
                if on {
                    p.rect_filled(r, lk.radius.min(7.0), lk.raised);
                } else if resp.hovered() {
                    p.rect_filled(r, lk.radius.min(7.0), mix(lk.surface, lk.raised, 0.6));
                }
                lineicons::draw(p, pos2(r.left() + 16.0, r.center().y), lk.size, icon, if on { lk.accent } else { lk.muted });
                line(p, pos2(r.left() + 32.0, r.center().y), r.width() - 38.0, &name, lk.font(1.0), lk.fg);
                if resp.clicked() {
                    go = Some(path.clone());
                }
                resp.on_hover_text(path.to_string_lossy());
            }
        });
        go
    }
}

impl Picker {
    /// Subir, carpeta nueva, la ruta y el filtro. Devuelve si hay que abrir lo elegido.
    fn top_row(&mut self, ui: &mut Ui, lk: &Look, r: Rect, enter: bool, done: &mut Option<PathBuf>) -> bool {
        let h = r.height();
        let mut x = r.left();
        for (icon, tip) in [(Icon::Up, tr("Subir a la carpeta de arriba (Retroceso)")), (Icon::Plus, tr("Nueva carpeta"))] {
            let b = Rect::from_min_size(pos2(x, r.top()), Vec2::splat(h));
            x += h + 8.0;
            let resp = ui.interact(b, Id::unique(("elegir", icon)), Sense::click());
            crate::spots::mark(if icon == Icon::Up { "elegir-subir" } else { "elegir-nueva" }, b);
            ui.painter().rect_filled(b, lk.rad(h), if resp.hovered() { mix(lk.raised, lk.border, 0.6) } else { lk.raised });
            lineicons::draw(ui.painter(), b.center(), lk.size * 1.1, icon, lk.fg);
            if resp.clicked() {
                if icon == Icon::Up {
                    self.up();
                } else {
                    self.new_folder();
                }
            }
            resp.on_hover_text(tip);
        }
        let filter_w = (210.0 * lk.k()).min(r.width() * 0.28);
        let path = Rect::from_min_max(pos2(x, r.top()), pos2(r.right() - filter_w - 8.0, r.bottom()));
        let resp = widgets::field_at(ui, lk, path, Id::unique("elegir-ruta"), &mut self.path_text, &tr("Carpeta"));
        if resp.lost_focus() && enter {
            let typed = expand_env(self.path_text.trim());
            let to = if Path::new(&typed).is_relative() { self.dir.join(&typed) } else { PathBuf::from(&typed) };
            if to.is_dir() {
                self.go(to);
            } else if to.is_file() && !self.pick.folder() {
                *done = Some(to);
            } else {
                self.error = Some(trf("No existe «%1»", &[&typed]));
            }
            return false;
        }
        let id = Id::unique("elegir-filtro");
        let field = Rect::from_min_max(pos2(r.right() - filter_w, r.top()), r.max);
        let resp = widgets::field_at(ui, lk, field, id, &mut self.filter, &tr("Filtrar…"));
        if std::mem::take(&mut self.first) {
            resp.request_focus();
        }
        if resp.changed() {
            self.view = None;
            self.sel = None;
        }
        if resp.lost_focus() && enter {
            resp.request_focus();
            self.arrange();
            // Con un filtro, o con una sola cosa, la primera.
            let n = self.view.as_ref().map_or(0, |v| v.len());
            if self.sel.is_none() && n > 0 && (!self.filter.trim().is_empty() || n == 1) {
                self.sel = Some(0);
            }
            return true;
        }
        false
    }

    /// Las flechas, con el foco en el filtro o en nada; Retroceso sube. Devuelve si hay que
    /// abrir lo elegido.
    fn keys(&mut self, ui: &mut Ui, enter: bool) -> bool {
        let focused = ui.memory(|m| m.focused());
        let free = focused.is_none() || focused == Some(Id::unique("elegir-filtro"));
        if !free || self.creating.is_some() || self.renaming.is_some() || Popup::is_any_open(ui.ctx()) {
            return false;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::N)) {
            self.new_folder();
            return false;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F2)) {
            if let Some(path) = self.chosen().map(|e| e.path.clone()) {
                self.start_rename(path);
                return false;
            }
        }
        let n = self.view.as_ref().map_or(0, |v| v.len()) as i64;
        let step = ui.input_mut(|i| {
            let mut step = 0i64;
            for (k, d) in [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::PageDown, 12), (Key::PageUp, -12)] {
                step += d * i.count_and_consume_key(Modifiers::NONE, k) as i64;
            }
            step
        });
        if step != 0 && n > 0 {
            let cur = self.sel.map_or(if step > 0 { -1 } else { n }, |s| s as i64);
            self.sel = Some((cur + step).clamp(0, n - 1) as usize);
            self.reveal = true;
        }
        // Con algo escrito en el filtro, Retroceso borra.
        if self.filter.is_empty() && ui.input(|i| i.key_pressed(Key::Backspace)) && !std::mem::take(&mut self.erased) {
            self.up();
        }
        self.erased = !self.filter.is_empty();
        enter && focused.is_none()
    }

    /// La lista, con sus cabeceras. Devuelve si se ha hecho doble clic.
    fn list(&mut self, ui: &mut Ui, lk: &Look, r: Rect, style: DateStyle, iec: bool) -> bool {
        widgets::list_frame(ui, lk, r);
        let s = lk.size;
        let (head, mut body) = r.split_top_bottom_at_y(r.top() + (s * 1.9).round());
        let wide = r.width() > 430.0 * lk.k();
        let (size_w, date_w) = if !wide { (0.0, 0.0) } else if self.pick.folder() { (0.0, (s * 10.0).round()) } else { ((s * 6.5).round(), (s * 10.0).round()) };
        let (x_date, x_size) = (r.right() - date_w, r.right() - date_w - size_w);
        let cols = [(0, tr("Nombre"), r.left(), x_size), (1, tr("Tamaño"), x_size, x_date), (2, tr("Modificado"), x_date, r.right())];
        for (c, label, a, b) in cols.iter().filter(|c| c.3 > c.2) {
            let cell = Rect::from_min_max(pos2(*a, head.top()), pos2(*b, head.bottom()));
            let sort = (self.sort.0 == *c).then_some(self.sort.1);
            if widgets::column(ui, lk, cell, Id::unique(("elegir-columna", *c)), label, sort, *c == 1) {
                // Los nombres empiezan por la a; los tamaños y las fechas, por lo mayor.
                self.sort = (*c, sort.map_or(*c != 0, |down| !down));
                self.view = None;
                self.sel = None;
            }
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, lk.border));
        self.arrange();
        if self.creating.is_some() {
            let (row, rest) = body.split_top_bottom_at_y(body.top() + lk.bh() + 6.0);
            self.name_row(ui, lk, row.shrink2(vec2(6.0, 3.0)));
            body = rest;
        }
        // El clic derecho donde no hay nada: carpeta nueva. Va antes que las filas, que mandan
        // sobre él.
        let mut new = false;
        crate::spots::mark("elegir-fondo", body);
        let back = ui.interact(body, Id::unique("elegir-fondo"), Sense::click());
        crate::menus::context(lk, &back, |m| new = m.item(tr("Nueva carpeta"), "Ctrl+Mayús+N"));
        let view = self.view.clone().unwrap_or_default();
        if view.is_empty() {
            let text = if self.loading() {
                tr("Leyendo…")
            } else if let Some(e) = &self.error {
                e.clone()
            } else if !self.filter.trim().is_empty() {
                tr("Nada coincide con el filtro")
            } else if self.pick.folder() {
                tr("No tiene carpetas")
            } else {
                tr("Carpeta vacía")
            };
            let g = ui.painter().layout(text, lk.font(1.0), lk.muted, body.width() - 24.0);
            ui.painter().galley(body.center() - g.size() * 0.5, g, lk.muted);
            if new {
                self.new_folder();
            }
            return false;
        }
        let reveal = std::mem::take(&mut self.reveal).then_some(self.sel).flatten();
        let (mut picked, mut open) = (None, false);
        let (mut rename, mut named) = (None, false);
        widgets::rows(ui, body, Id::unique("elegir-lista").with(&self.dir), view.len(), widgets::row_h(lk), reveal, |ui, i, r| {
            let e = &self.entries[view[i]];
            let resp = ui.interact(r, Id::unique(("elegir-fila", &e.path)), Sense::click());
            widgets::row_back(ui, lk, r, self.sel == Some(i), resp.hovered());
            let side = (s * 1.15).round();
            let icon = Rect::from_center_size(pos2(r.left() + 12.0 + side * 0.5, r.center().y), Vec2::splat(side));
            let dim = e.hidden || e.system;
            fileicons::draw(ui.painter(), icon, e, None, &lk.pal, dim);
            let x = icon.right() + 9.0;
            match self.renaming.as_mut().filter(|n| n.0 == e.path) {
                Some((_, name, fresh)) => {
                    let field = Rect::from_min_max(pos2(x - 9.0, r.top()), pos2(x_size - 4.0, r.bottom()));
                    named |= name_field(ui, lk, field, name, fresh, e.is_dir);
                }
                None => {
                    let font = if e.is_dir { lk.bold(1.0) } else { lk.font(1.0) };
                    line(ui.painter(), pos2(x, r.center().y), x_size - x - 10.0, &e.display, font, if dim { lk.muted } else { lk.fg });
                }
            }
            let p = ui.painter();
            if size_w > 0.0 && !e.is_dir {
                p.text(pos2(x_date - 14.0, r.center().y), Align2::RIGHT_CENTER, format::size(e.size, iec), lk.font(0.92), lk.muted);
            }
            if date_w > 0.0 && e.mtime > 0 {
                line(p, pos2(x_date + 12.0, r.center().y), date_w - 18.0, &format::date(e.mtime, style), lk.font(0.92), lk.muted);
            }
            open |= resp.double_clicked();
            if resp.clicked() || resp.secondary_clicked() {
                picked = Some(i);
            }
            crate::menus::context(lk, &resp, |m| {
                new |= m.item(tr("Nueva carpeta"), "Ctrl+Mayús+N");
                if m.item(tr("Renombrar…"), "F2") {
                    rename = Some(e.path.clone());
                }
            });
        });
        if picked.is_some() {
            self.sel = picked;
        }
        if named {
            self.renamed = self.renaming.take().map(|(path, name, _)| (path, name));
        }
        if let Some(path) = rename {
            self.start_rename(path);
        }
        if new {
            self.new_folder();
        }
        open
    }

    /// El nombre de la carpeta que se está creando, encima de la lista.
    fn name_row(&mut self, ui: &mut Ui, lk: &Look, r: Rect) {
        let Some((name, fresh)) = &mut self.creating else { return };
        let id = Id::unique("elegir-nombre");
        let resp = widgets::field_at(ui, lk, r, id, name, &tr("Nombre de la carpeta"));
        if std::mem::take(fresh) {
            resp.request_focus();
            let mut st = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(name.chars().count()))));
            st.store(ui.ctx(), id);
        } else if resp.lost_focus() {
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                self.create();
                if self.creating.is_some() {
                    resp.request_focus();
                }
            } else {
                self.creating = None;
                self.error = None;
            }
        }
    }

    /// Los ocultos, lo que se va a elegir y los botones.
    fn foot(&mut self, ui: &mut Ui, lk: &Look, r: Rect, done: &mut Option<PathBuf>, close: &mut bool) {
        let dest = match self.chosen() {
            Some(e) if e.is_dir == self.pick.folder() => Some(e.path.clone()),
            None if self.pick.folder() && (!self.loading() && self.error.is_none() || self.creating.is_some()) => Some(self.dir.clone()),
            _ => None,
        };
        let left = widgets::foot_right(ui, r, |ui| {
            if widgets::outline_button_if(ui, lk, &self.pick.ok(), true, dest.is_some()).clicked() {
                done.clone_from(&dest);
            }
            *close = widgets::outline_button(ui, lk, &tr("Cancelar"), false).clicked();
        });
        let mut child = ui.new_child(UiBuilder::new().max_rect(r.with_max_x(left - 12.0)).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if widgets::checkbox_w(ui, lk, &tr("Ver los ocultos")) < left - r.left() && widgets::checkbox(&mut child, lk, &mut self.hidden, &tr("Ver los ocultos")).changed() {
            self.view = None;
            self.sel = None;
        }
        let x = child.min_rect().right() + 18.0;
        let room = left - 16.0 - x;
        if room > 60.0 {
            // Con la lista a la vista, lo que falla se dice aquí.
            let (text, color) = match &self.error {
                Some(e) if !self.entries.is_empty() || self.creating.is_some() => (e.clone(), lk.pal.red),
                _ => (dest.map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(), lk.muted),
            };
            line(ui.painter(), pos2(x, r.center().y), room, &text, lk.font(1.0), color);
        }
    }
}

/// La caja donde se escribe el nombre nuevo de una fila. Devuelve si ya está: con Intro o al
/// pulsar en otra parte.
fn name_field(ui: &mut Ui, lk: &Look, r: Rect, name: &mut String, fresh: &mut bool, folder: bool) -> bool {
    let id = Id::unique("elegir-renombrar");
    let resp = widgets::field_at(ui, lk, r, id, name, "");
    if !std::mem::take(fresh) {
        return resp.lost_focus();
    }
    resp.request_focus();
    // Elegido sin la extensión, salvo en las carpetas.
    let n = if folder { name.chars().count() } else { stem_and_ext(name).0.chars().count() };
    let mut st = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(n))));
    st.store(ui.ctx(), id);
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Dialog;
    use crate::keys_tests::Win;
    use egui::{Event, PointerButton};

    /// Luna con la ventana abierta para copiar «a.txt».
    fn win(files: &[&str]) -> Win {
        let mut w = Win::new(files);
        w.app.kf.home = w.tmp.path().join("carpeta");
        let key = luna_core::places::path_key(&w.tmp.path().join("carpeta").join("a.txt"));
        w.app.pane_mut().select_only(key);
        w.app.apply(&w.ctx.clone(), Action::PickDest(false));
        ready(&mut w);
        w
    }

    fn picker(a: &LunaApp) -> &Picker {
        match &a.dialog {
            Some(Dialog::Pick(p)) => p,
            _ => panic!("no está la ventana"),
        }
    }

    fn ready(w: &mut Win) {
        w.until("las carpetas", |a| matches!(&a.dialog, Some(Dialog::Pick(p)) if !p.loading() && p.view.is_some()));
        w.send(vec![]);
    }

    fn chosen(w: &Win) -> Option<String> {
        picker(&w.app).chosen().map(|e| e.display.clone())
    }

    fn at(w: &mut Win, text: &str) -> egui::Pos2 {
        let seen = w.send(vec![]);
        seen.iter().rev().find(|(s, _)| s == text).unwrap_or_else(|| panic!("no se ve «{text}»: {seen:?}")).1.center()
    }

    /// Solo carpetas; con las flechas, Intro y Retroceso se entra y se sale, y el filtro criba.
    #[test]
    fn con_el_teclado() {
        let mut w = win(&["a.txt", "dos/", "uno/", "uno/dentro/", "uno/x.txt", "Última/"]);
        let dir = w.tmp.path().join("carpeta");
        assert_eq!(picker(&w.app).names(), ["dos", "Última", "uno"]);
        assert_eq!(chosen(&w), None);
        for (key, want) in [(Key::ArrowDown, "dos"), (Key::ArrowDown, "Última"), (Key::PageDown, "uno"), (Key::ArrowUp, "Última"), (Key::PageUp, "dos")] {
            w.press(key, Modifiers::NONE);
            assert_eq!(chosen(&w).as_deref(), Some(want), "{key:?}");
        }
        // Lo escrito va al filtro, sin mirar tildes; Intro entra en la primera.
        w.write("u");
        assert_eq!(picker(&w.app).names(), ["Última", "uno"]);
        w.write("no");
        w.press(Key::Enter, Modifiers::NONE);
        ready(&mut w);
        assert_eq!((picker(&w.app).dir.clone(), picker(&w.app).names()), (dir.join("uno"), vec!["dentro"]));
        // Retroceso: sube, y deja elegida la carpeta de la que se viene.
        w.press(Key::Backspace, Modifiers::NONE);
        ready(&mut w);
        assert_eq!((picker(&w.app).dir.clone(), chosen(&w).as_deref()), (dir.clone(), Some("uno")));
        // Con algo en el filtro solo borra, también la última letra.
        w.write("d");
        w.press(Key::Backspace, Modifiers::NONE);
        assert_eq!((picker(&w.app).dir.clone(), picker(&w.app).filter.as_str()), (dir.clone(), ""));
        w.press(Key::Escape, Modifiers::NONE);
        assert!(w.app.dialog.is_none() && w.app.jobs.is_empty());
    }

    /// Doble clic entra; «Copiar aquí» copia a la carpeta elegida o, sin elegir, a la que se ve.
    #[test]
    #[cfg(windows)]
    fn con_el_raton() {
        let mut w = win(&["a.txt", "dos/", "dos/dentro/", "uno/"]);
        let dir = w.tmp.path().join("carpeta");
        let dos = at(&mut w, "dos");
        w.click(dos);
        assert_eq!(chosen(&w).as_deref(), Some("dos"));
        w.click(dos);
        ready(&mut w);
        assert_eq!(picker(&w.app).names(), ["dentro"]);
        let ok = at(&mut w, "Copiar aquí");
        w.click(ok);
        w.until("la copia", |a| a.jobs.is_empty());
        assert!(dir.join(r"dos\a.txt").exists() && dir.join("a.txt").exists() && w.app.dialog.is_none());
        // Lo de los menús: «Elegir carpeta…» de «Mover a».
        w.size = egui::vec2(1100.0, 1000.0);
        w.until("el listado", |a| !a.pane().loading && !a.pane().dirty);
        let a = at(&mut w, "a.txt");
        w.click_with(a, PointerButton::Secondary);
        let row = at(&mut w, "Mover a");
        w.send(vec![Event::PointerMoved(row)]);
        for _ in 0..4 {
            w.send(vec![]);
        }
        let pick = at(&mut w, "Elegir carpeta…");
        w.click(pick);
        ready(&mut w);
        let uno = at(&mut w, "uno");
        w.click(uno);
        let ok = at(&mut w, "Mover aquí");
        w.click(ok);
        w.until("el traslado", |a| a.jobs.is_empty());
        assert!(dir.join(r"uno\a.txt").exists() && !dir.join("a.txt").exists());
    }

    fn right_click(w: &mut Win, text: &str) {
        let pos = at(w, text);
        w.click_with(pos, PointerButton::Secondary);
    }

    /// Clic derecho en el hueco de la lista (debajo de las filas).
    fn right_click_empty(w: &mut Win) {
        let body = crate::spots::one("elegir-fondo");
        w.click_with(pos2(body.center().x, body.bottom() - 20.0), PointerButton::Secondary);
    }

    fn click_text(w: &mut Win, text: &str) {
        let pos = at(w, text);
        w.click(pos);
    }

    /// El clic derecho crea carpetas, también donde no hay ninguna: se escribe el nombre e Intro.
    #[test]
    fn carpeta_nueva_con_el_clic_derecho() {
        let mut w = win(&["a.txt"]);
        let dir = w.tmp.path().join("carpeta");
        right_click_empty(&mut w);
        click_text(&mut w, "Nueva carpeta");
        w.write("primera");
        w.press(Key::Enter, Modifiers::NONE);
        ready(&mut w);
        assert!(dir.join("primera").is_dir());
        assert_eq!(chosen(&w).as_deref(), Some("primera"));
        // Sobre una fila también.
        right_click(&mut w, "primera");
        click_text(&mut w, "Nueva carpeta");
        w.write("segunda");
        w.press(Key::Enter, Modifiers::NONE);
        ready(&mut w);
        assert_eq!(picker(&w.app).names(), ["primera", "segunda"]);
        // Esc deja de nombrar sin cerrar la ventana.
        right_click_empty(&mut w);
        click_text(&mut w, "Nueva carpeta");
        w.press(Key::Escape, Modifiers::NONE);
        assert!(picker(&w.app).creating.is_none() && !dir.join("Nueva carpeta").exists());
    }

    /// El nombre se cambia en la fila: Intro lo acepta, Esc lo deja, y lo que se iba a copiar
    /// sigue al nombre nuevo.
    #[test]
    fn renombrar_en_la_ventana() {
        let mut w = win(&["a.txt", "dos/", "uno/"]);
        let dir = w.tmp.path().join("carpeta");
        right_click(&mut w, "uno");
        click_text(&mut w, "Renombrar…");
        w.write("tres");
        w.press(Key::Enter, Modifiers::NONE);
        w.send(vec![]);
        assert!(dir.join("tres").is_dir() && !dir.join("uno").exists());
        assert_eq!((picker(&w.app).names(), chosen(&w).as_deref()), (vec!["dos", "tres"], Some("tres")));
        assert!(w.app.undo.can_undo());
        // F2 y Esc: se queda como estaba, y la ventana abierta.
        w.press(Key::F2, Modifiers::NONE);
        w.write("otra");
        w.press(Key::Escape, Modifiers::NONE);
        assert!(dir.join("tres").is_dir() && !dir.join("otra").exists() && picker(&w.app).renaming.is_none());
        // Pulsar en otra parte también lo acepta.
        w.press(Key::F2, Modifiers::NONE);
        w.write("cuatro");
        click_text(&mut w, "dos");
        w.send(vec![]);
        assert!(dir.join("cuatro").is_dir() && !dir.join("tres").exists());
        // Un nombre que ya está se dice, encima de la ventana.
        right_click(&mut w, "cuatro");
        click_text(&mut w, "Renombrar…");
        w.write("dos");
        w.press(Key::Enter, Modifiers::NONE);
        w.send(vec![]);
        assert!(matches!(&w.app.dialog, Some(Dialog::Errors { .. })) && dir.join("cuatro").is_dir());
        w.press(Key::Enter, Modifiers::NONE);
        w.send(vec![]);
        assert!(matches!(&w.app.dialog, Some(Dialog::Pick(_))));
    }

    /// Renombrar la carpeta que se está copiando: se copia con su nombre nuevo.
    #[test]
    #[cfg(windows)]
    fn lo_que_se_copia_sigue_al_nombre_nuevo() {
        let mut w = Win::new(&["dos/", "dos/x.txt", "uno/"]);
        let dir = w.tmp.path().join("carpeta");
        w.app.kf.home = dir.clone();
        w.app.pane_mut().select_only(luna_core::places::path_key(&dir.join("dos")));
        w.app.apply(&w.ctx.clone(), Action::PickDest(false));
        ready(&mut w);
        right_click(&mut w, "dos");
        click_text(&mut w, "Renombrar…");
        w.write("libros");
        w.press(Key::Enter, Modifiers::NONE);
        w.send(vec![]);
        click_text(&mut w, "uno");
        click_text(&mut w, "Copiar aquí");
        w.until("la copia", |a| a.jobs.is_empty());
        assert!(dir.join(r"uno\libros\x.txt").is_file());
    }

    /// La ruta se puede escribir (también a medias) y la carpeta se puede crear ahí mismo.
    #[test]
    #[cfg(windows)]
    fn ruta_escrita_y_carpeta_nueva() {
        let mut w = win(&["a.txt", "uno/", "uno/dentro/"]);
        let dir = w.tmp.path().join("carpeta");
        let go = |w: &mut Win, text: &str| {
            w.ctx.memory_mut(|m| m.request_focus(Id::unique("elegir-ruta")));
            w.send(vec![]);
            match &mut w.app.dialog {
                Some(Dialog::Pick(p)) => p.path_text = text.into(),
                _ => unreachable!(),
            }
            w.press(Key::Enter, Modifiers::NONE);
        };
        go(&mut w, r"uno\dentro");
        ready(&mut w);
        assert_eq!(picker(&w.app).dir, dir.join(r"uno\dentro"));
        go(&mut w, r"no\existe");
        assert_eq!(picker(&w.app).error.as_deref(), Some(r"No existe «no\existe»"));
        go(&mut w, "..");
        ready(&mut w);
        assert_eq!(picker(&w.app).dir, dir.join("uno"));
        // La nueva queda elegida; un nombre que ya está se dice y se puede corregir.
        for (name, ok) in [("dentro", false), ("nueva", true)] {
            if picker(&w.app).creating.is_none() {
                let plus = crate::spots::one("elegir-nueva").center();
                w.click(plus);
            }
            match &mut w.app.dialog {
                Some(Dialog::Pick(p)) => p.creating.as_mut().unwrap().0 = name.into(),
                _ => unreachable!(),
            }
            w.press(Key::Enter, Modifiers::NONE);
            assert_eq!(picker(&w.app).creating.is_none(), ok, "{name}");
        }
        ready(&mut w);
        assert_eq!(chosen(&w).as_deref(), Some("nueva"));
        assert!(dir.join(r"uno\nueva").is_dir());
    }
}
