//! Propiedades (PRO): una ventana por cada vez que se piden, suelta sobre los archivos, que se
//! pueden seguir usando. Lo que tarda (lo que ocupa una carpeta, los metadatos, los permisos) se
//! lee en otro hilo y se deja de leer al cerrarla.

use crate::app::{drive_kind, drive_name, Action, LunaApp};
use crate::chores::{Done, Feed, Load};
use crate::frame::pressed_once;
use crate::lineicons::{self, Icon};
use crate::theme::{alpha, mix};
use crate::widgets::{self, line, text_w, Button, Look};
use crossbeam_channel::TryRecvError;
use egui::{pos2, vec2, Align2, CursorIcon, Id, Key, Label, Modifiers, Popup, Rect, RichText, Sense, Stroke, Ui, Vec2};
use luna_core::bg::Waker;
use luna_core::format;
use luna_core::i18n::{tr, trf};
use luna_core::inside::{self, Weight};
use luna_core::ops;
use luna_core::places::{path_key, rebase, same_path, Location};
use luna_core::Entry;
use luna_integrations::media::{self, Section};
use luna_platform::{Attr, Rights, WebMark};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Lo que mide una recién abierta, con la letra de serie (PRO-01).
const SIZE: Vec2 = vec2(500.0, 600.0);
/// De cuántos archivos elegidos se mira si vienen de Internet.
const MARKS: usize = 2000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    General,
    Access,
    Details,
    Apps,
}

/// Lo que se lee aparte y llega enseguida.
#[derive(Default)]
struct Facts {
    /// Ya no está.
    gone: bool,
    /// Cuándo se creó, se cambió y se abrió por última vez, en segundos Unix (0: no se sabe).
    times: [i64; 3],
    /// Lo que queda y lo que cabe en su disco.
    space: Option<(u64, u64)>,
    /// Lo que mide una imagen.
    pixels: Option<(u32, u32)>,
    /// Si lo elegido está oculto; nada, si hay de todo.
    hidden: Option<bool>,
    /// Los archivos elegidos que vienen de Internet.
    marks: Vec<(PathBuf, WebMark)>,
}

/// Una ventana.
pub struct Props {
    id: u64,
    pub paths: Vec<PathBuf>,
    /// El primero, como es ahora mismo.
    first: Entry,
    /// Lo que se escribe en el campo del nombre, y por qué no ha podido ser.
    name: String,
    refused: String,
    /// Si tenía el teclado en el fotograma anterior.
    typing: bool,
    page: Page,
    /// Lo que ocupa todo: lo último que se sabe, y si ya es definitivo.
    weight: Option<Weight>,
    weighed: bool,
    /// Lo que llevan contado.
    count: Weight,
    weighing: Option<Feed<Weight>>,
    facts: Option<Facts>,
    reading: Option<Load<Facts>>,
    details: Option<Load<Vec<Section>>>,
    rights: Option<Load<Option<Rights>>>,
    /// Ocultar o mostrar, también lo que hay dentro (PRO-15).
    deep: bool,
    /// Lo que se está cambiando: su número entre lo que está en marcha.
    changing: Option<u64>,
    /// La aplicación elegida y los iconos de las que hay.
    app: String,
    icons: HashMap<String, Option<Entry>>,
    size: Vec2,
    /// Su sitio al abrirse: un poco más abajo que las que ya había.
    nth: usize,
}

fn area(id: u64) -> Id {
    Id::unique(("propiedades", id))
}

impl Props {
    /// Uno o varios discos enteros.
    fn is_drive(&self) -> bool {
        self.paths.iter().all(|p| p.parent().is_none() && !p.to_string_lossy().starts_with(r"\\"))
    }

    /// Si se le puede cambiar el nombre.
    fn renames(&self) -> bool {
        self.paths.len() == 1 && !self.first.broken && self.first.original.is_none() && self.first.path.file_name().is_some()
    }

    /// Las hojas que tiene (PRO-03).
    fn pages(&self) -> Vec<(Page, String)> {
        let mut out = vec![(Page::General, tr("General")), (Page::Access, tr("Permisos"))];
        let e = &self.first;
        if self.paths.len() == 1 && !e.is_dir && !e.broken {
            if ["image/", "video/", "audio/"].iter().any(|t| e.mime.starts_with(t)) {
                out.push((Page::Details, tr("Metadatos")));
            }
            if !luna_platform::is_executable_name(&e.display) {
                out.push((Page::Apps, tr("Abrir con")));
            }
        }
        out
    }

    /// Empieza a leerlo todo, o vuelve a leerlo.
    fn read(&mut self, waker: &Waker) {
        let (paths, first) = (self.paths.clone(), self.first.clone());
        self.reading = Some(Load::new(waker, move |_| facts(&paths, &first)));
        // De un disco entero ya se sabe lo que está ocupado.
        if !self.is_drive() {
            let paths = self.paths.clone();
            self.weighing = Some(Feed::new(waker, move |t, say| say(inside::weigh(&paths, t, say))));
        }
        (self.details, self.rights) = (None, None);
    }

    /// Recoge lo que haya llegado.
    fn receive(&mut self) {
        while let Some(feed) = &self.weighing {
            match feed.next() {
                Ok(w) => {
                    self.count = w;
                    // Si ya se sabía, se queda lo que había hasta saberlo otra vez del todo.
                    if !self.weighed {
                        self.weight = Some(w);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    (self.weight, self.weighed, self.weighing) = (Some(self.count), true, None);
                }
            }
        }
        if let Some(f) = self.reading.as_mut().and_then(|r| r.take()) {
            self.facts = Some(f);
            self.reading = None;
        }
    }

    /// Si todos los archivos son de solo lectura; nada, si hay de todo o aún no se sabe.
    fn readonly(&self) -> Option<bool> {
        let w = self.weight.filter(|_| self.weighed)?;
        if w.readonly == 0 { Some(false) } else { (w.readonly == w.files).then_some(true) }
    }

    #[cfg(test)]
    pub fn at_rest(&self) -> bool {
        self.weighed && self.weighing.is_none() && self.reading.is_none()
    }
}

/// Lo que se lee de lo elegido sin entrar en las carpetas.
fn facts(paths: &[PathBuf], first: &Entry) -> Facts {
    let secs = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
    let meta = std::fs::metadata(&first.path);
    let look = paths.len() == 1 && first.mime.starts_with("image/") && !first.online_only && !first.broken;
    let hidden: Vec<bool> = paths.iter().filter_map(|p| std::fs::symlink_metadata(p).ok()).map(|m| luna_platform::attrs(&m).hidden).collect();
    let n = hidden.iter().filter(|h| **h).count();
    Facts {
        gone: std::fs::symlink_metadata(&first.path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
        times: meta.map_or([0; 3], |m| [luna_platform::created_time(&m), secs(m.modified()), secs(m.accessed())]),
        space: luna_platform::disk_space(first.path.parent().unwrap_or(&first.path)),
        pixels: if look { luna_integrations::images::header(&first.path).map(|h| h.size).filter(|s| s.0 > 0) } else { None },
        hidden: if n == 0 { Some(false) } else { (n == hidden.len()).then_some(true) },
        marks: paths.iter().take(MARKS).filter_map(|p| Some((p.clone(), luna_platform::web_mark(p)?))).collect(),
    }
}

/// «3,4 MB  (3.412.345 bytes)» y, con carpetas, cuántas cosas hay (PRO-08).
fn weight_text(w: &Weight, iec: bool, folders: bool) -> String {
    let mut out = trf("%1  (%2 bytes)", &[&format::size(w.bytes as i64, iec), &format::thousands(w.bytes)]);
    if folders {
        let files = if w.files == 1 { tr("1 archivo") } else { trf("%1 archivos", &[&format::thousands(w.files)]) };
        let dirs = if w.dirs == 1 { tr("1 carpeta") } else { trf("%1 carpetas", &[&format::thousands(w.dirs)]) };
        out += &format!("\n{files}, {dirs}");
    }
    if w.closed > 0 {
        out += "\n";
        out += &if w.closed == 1 { tr("Hay una carpeta que no se deja ver") } else { trf("Hay %1 carpetas que no se dejan ver", &[&format::thousands(w.closed)]) };
    }
    out
}

/// Una fila «etiqueta: valor».
struct Row {
    label: String,
    value: String,
    link: bool,
}

fn row(label: String, value: impl Into<String>) -> Row {
    Row { label, value: value.into(), link: false }
}

/// Lo que ocupa la columna de las etiquetas.
fn labels_w<'a>(ui: &Ui, lk: &Look, list: impl Iterator<Item = &'a str>) -> f32 {
    let most = list.map(|l| text_w(ui, l, lk.font(1.0))).fold(0.0, f32::max);
    (most + 1.0).min(ui.available_width() * 0.42)
}

/// Las filas, con las etiquetas a la derecha de su columna y los valores partidos en líneas si no
/// caben; se pueden elegir con el ratón para copiarlos (PRO-04). Dice qué enlace se pulsa.
fn rows(ui: &mut Ui, lk: &Look, list: &[Row]) -> Option<usize> {
    let w = labels_w(ui, lk, list.iter().map(|r| r.label.as_str()));
    rows_at(ui, lk, w, list)
}

/// Las mismas, con las etiquetas en una columna de `w`.
fn rows_at(ui: &mut Ui, lk: &Look, w: f32, list: &[Row]) -> Option<usize> {
    let mut hit = None;
    let h = ui.fonts_mut(|f| f.row_height(&lk.font(1.0)));
    ui.spacing_mut().item_spacing = vec2(12.0, 7.0);
    for (i, r) in list.iter().enumerate() {
        ui.horizontal_top(|ui| {
            let (at, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let x = at.right() - text_w(ui, &r.label, lk.font(1.0)).min(w);
            line(ui.painter(), pos2(x, at.center().y), at.right() - x + 1.0, &r.label, lk.font(1.0), lk.muted);
            let text = RichText::new(&r.value).font(lk.font(1.0));
            if !r.link {
                ui.add(Label::new(text.color(lk.fg)).selectable(true).wrap());
            } else if ui.add(Label::new(text.color(lk.accent).underline()).selectable(false).sense(Sense::click()).wrap()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                hit = Some(i);
            }
        });
    }
    hit
}

/// Un texto en gris, o en el color de los avisos.
fn note(ui: &mut Ui, lk: &Look, text: &str, warn: bool) {
    ui.add(Label::new(RichText::new(text).font(lk.font(0.95)).color(if warn { lk.pal.red } else { lk.muted })).selectable(true).wrap());
}

/// El título de un apartado.
fn heading(ui: &mut Ui, lk: &Look, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).font(lk.bold(1.0)).color(lk.fg));
}

/// Una casilla del cuadro de los permisos, que solo se mira.
fn mark(p: &egui::Painter, lk: &Look, at: egui::Pos2, on: bool) {
    if on {
        lineicons::draw(p, at, lk.size, Icon::Check, lk.accent);
    } else {
        p.hline(at.x - 4.0..=at.x + 4.0, at.y, Stroke::new(1.0, lk.border));
    }
}

/// Lo que se pide desde una ventana. Se hace cuando ya se han pintado todas.
enum Ask {
    Rename,
    Attr(Attr, bool),
    Unblock,
    Act(Action),
}

impl LunaApp {
    /// Abre las de esas cosas (PRO-01); si ya lo están, se ponen delante.
    pub fn open_props(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let Some(path) = paths.first() else { return };
        // Las teclas pasan a ser suyas, también las de un campo o el terminal.
        ctx.memory_mut(|m| m.focused().into_iter().for_each(|id| m.surrender_focus(id)));
        if let Some(w) = self.props.iter().find(|w| w.paths == paths) {
            self.props_front = Some(w.id);
            return ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, area(w.id)));
        }
        let first = self.props_entry(path);
        self.last_props += 1;
        let mut w = Props {
            id: self.last_props,
            name: first.display.clone(),
            first,
            paths,
            refused: String::new(),
            typing: false,
            page: Page::General,
            weight: None,
            weighed: false,
            count: Weight::default(),
            weighing: None,
            facts: None,
            reading: None,
            details: None,
            rights: None,
            deep: false,
            changing: None,
            app: String::new(),
            icons: HashMap::new(),
            size: SIZE * self.look().k(),
            nth: (0..).find(|n| self.props.iter().all(|w| w.nth != *n)).unwrap_or(0),
        };
        w.read(&self.waker);
        self.props_front = Some(w.id);
        self.props.push(w);
    }

    /// Un elemento como es ahora mismo; si está en la papelera, con el nombre que tenía.
    fn props_entry(&self, path: &Path) -> Entry {
        let key = path_key(path);
        let mut trash = self.tabs.iter().flat_map(|t| &t.panes).filter(|p| p.loc == Location::Trash).flat_map(|p| &p.entries);
        let mut e = trash.find(|e| path_key(&e.path) == key).cloned().unwrap_or_else(|| Entry::from_path(path));
        if let Some(d) = self.drives.iter().find(|d| same_path(&d.root, path)) {
            e.display = drive_name(d);
        }
        if e.needs_sniff() {
            e.mime = luna_core::mime::of_file(path, e.mime);
        }
        e
    }

    /// Vuelve a leerlas todas: algo ha cambiado.
    pub fn reread_props(&mut self) {
        for i in 0..self.props.len() {
            let first = self.props_entry(&self.props[i].paths[0]);
            let w = &mut self.props[i];
            w.first = first;
            w.read(&self.waker);
        }
    }

    /// Lo que se ha movido o ha cambiado de nombre: las ventanas lo siguen.
    pub fn follow_props(&mut self, moves: &[(PathBuf, PathBuf)]) {
        for i in 0..self.props.len() {
            let mut moved = false;
            for p in &mut self.props[i].paths {
                if let Some(new) = moves.iter().find_map(|(old, new)| rebase(&p.to_string_lossy(), old, new)) {
                    (*p, moved) = (PathBuf::from(new), true);
                }
            }
            if moved {
                let first = self.props_entry(&self.props[i].paths[0]);
                let w = &mut self.props[i];
                w.name = first.display.clone();
                w.first = first;
                w.read(&self.waker);
            }
        }
    }

    /// La que está más arriba.
    fn top_props(&self, ctx: &egui::Context) -> Option<u64> {
        let order: Vec<Id> = ctx.memory(|m| m.layer_ids().map(|l| l.id).collect());
        self.props.iter().max_by_key(|w| order.iter().position(|id| *id == area(w.id))).map(|w| w.id)
    }

    /// Pinta las ventanas, que van sobre los archivos y debajo de las demás subventanas.
    pub fn props_windows(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        if self.props.is_empty() {
            return;
        }
        let free = self.dialog.is_none() && self.conflicts.is_empty();
        if let Some(at) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }).filter(|_| free) {
            // Al pulsar en una, las teclas son suyas; al pulsar fuera, vuelven a la lista.
            let top = ctx.layer_id_at(at).map(|l| l.id);
            self.props_front = self.props.iter().map(|w| w.id).find(|id| top == Some(area(*id)));
        }
        let keys = free && !Popup::is_any_open(ctx);
        let (mut asks, mut closed) = (Vec::new(), Vec::new());
        let mut all = std::mem::take(&mut self.props);
        for w in &mut all {
            let id = w.id;
            let mut mine = Vec::new();
            if !self.props_window(ctx, w, keys, &mut mine) {
                closed.push(id);
            }
            asks.extend(mine.into_iter().map(|a| (id, a)));
        }
        self.props = all;
        for (id, a) in asks {
            if let Some(i) = self.props.iter().position(|w| w.id == id) {
                self.props_do(i, a, closed.contains(&id), acts);
            }
        }
        self.props.retain(|w| !closed.contains(&w.id));
        if self.props_front.is_some_and(|id| closed.contains(&id)) {
            self.props_front = self.top_props(ctx);
        }
    }

    fn props_do(&mut self, i: usize, a: Ask, closed: bool, acts: &mut Vec<Action>) {
        match a {
            Ask::Act(a) => acts.push(a),
            Ask::Rename => self.rename_props(i, closed),
            Ask::Unblock => {
                let Some(f) = &mut self.props[i].facts else { return };
                let marks = std::mem::take(&mut f.marks);
                self.chore(tr("Desbloquear"), move |t| {
                    let each = |(p, _): &(PathBuf, WebMark)| luna_platform::remove_web_mark(p).err().map(|e| format!("{}: {}", p.to_string_lossy(), luna_platform::io_error_text(&e)));
                    let errors: Vec<String> = marks.iter().take_while(|_| !t.is_cancelled()).filter_map(each).collect();
                    if errors.is_empty() { Done::ok(tr("Desbloqueado")) } else { Done::failed(t, tr("Desbloquear"), tr("No se ha podido desbloquear todo"), errors) }
                });
                self.props[i].changing = self.chores.last().map(|c| c.id);
            }
            Ask::Attr(what, on) => {
                // Se ve ya como va a quedar; al acabar se vuelve a leer, por si no ha podido ser.
                let w = &mut self.props[i];
                match (what, &mut w.facts, &mut w.weight) {
                    (Attr::Hidden, Some(f), _) => f.hidden = Some(on),
                    (Attr::ReadOnly, _, Some(n)) => n.readonly = if on { n.files } else { 0 },
                    _ => {}
                }
                let (paths, deep) = (w.paths.clone(), w.deep);
                self.chore(tr("Cambiar los atributos"), move |t| {
                    let errors = inside::change_attr(&paths, what, on, deep, t);
                    if errors.is_empty() { Done::ok(tr("Atributos cambiados")) } else { Done::failed(t, tr("Cambiar los atributos"), tr("No se han podido cambiar todos los atributos"), errors) }
                });
                self.props[i].changing = self.chores.last().map(|c| c.id);
            }
        }
    }

    /// Cambia el nombre por el que se ha escrito (PRO-06). Si no puede ser, vuelve el que tenía y
    /// se dice por qué.
    fn rename_props(&mut self, i: usize, closed: bool) {
        let w = &mut self.props[i];
        let (old, name) = (w.paths[0].clone(), std::mem::replace(&mut w.name, w.first.display.clone()));
        w.refused.clear();
        match ops::rename_one(&old, &name) {
            Ok(Some(new)) => {
                if self.pane().selected.contains(&path_key(&old)) {
                    self.pane_mut().pending_select = vec![new.clone()];
                }
                self.renamed(old, new);
                self.reload_soon();
            }
            Ok(None) => {}
            Err(why) if self.ask_admin_rename(&old, &name, &why) => {}
            Err(why) if closed => self.errors(tr("No se pudo renombrar"), vec![why]),
            Err(why) => self.props[i].refused = why,
        }
    }

    /// Pinta una; devuelve si sigue abierta.
    fn props_window(&mut self, ctx: &egui::Context, w: &mut Props, keys: bool, asks: &mut Vec<Ask>) -> bool {
        let lk = self.look();
        w.receive();
        let front = keys && self.props_front == Some(w.id);
        let name = Id::unique(("propiedades-nombre", w.id));
        let typing = w.typing;
        let pages = w.pages();
        let mut at = pages.iter().position(|p| p.0 == w.page).unwrap_or(0);
        let (mut esc, mut enter) = (false, false);
        if front {
            (esc, enter) = (pressed_once(ctx, Key::Escape), pressed_once(ctx, Key::Enter) && ctx.input(|i| i.modifiers.is_none()));
            let turn = ctx.input_mut(|i| i.count_and_consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab) * (pages.len() - 1) + i.count_and_consume_key(Modifiers::CTRL, Key::Tab));
            at = (at + turn) % pages.len();
        }
        w.page = pages[at].0;
        let title = match w.paths.as_slice() {
            [_] => trf("Propiedades de «%1»", &[&w.first.display]),
            many => trf("Propiedades de %1 elementos", &[&many.len().to_string()]),
        };
        let mut size = w.size;
        let close = widgets::floating(ctx, area(w.id), &lk, &mut size, w.nth, &title, front, |ui, r| {
            let (windows, shut) = (tr("Propiedades de Windows…"), tr("Cerrar"));
            let buttons = [Button { label: &windows, left: true, ..Default::default() }, Button { label: &shut, primary: true, ..Default::default() }];
            // La hoja de Windows solo está en Windows.
            let skip = if cfg!(windows) { 0 } else { 1 };
            let foot = widgets::foot_buttons(ui, &lk, r, &buttons[skip..]);
            let hit = foot.hit.map(|i| i + skip);
            if hit == Some(0) {
                asks.push(Ask::Act(Action::WindowsProperties(w.paths.clone())));
            }
            let r = foot.above;
            let y = self.props_head(ui, &lk, w, r, name, esc, asks);
            // Las hojas, en botones como los de las páginas de Ajustes.
            let mut flow = widgets::Flow::new(&lk, Rect::from_min_max(pos2(r.left(), y + 12.0), r.max)).gap(8.0);
            for (page, label) in &pages {
                let at = flow.next(text_w(ui, label, lk.bold(1.0)) + 26.0);
                if widgets::fill_button_at(ui, &lk, at, name.with(*page as u8), label, *page == w.page).clicked() {
                    w.page = *page;
                }
            }
            let y = flow.bottom();
            ui.painter().hline(r.x_range(), y, Stroke::new(1.0, lk.border));
            // La barra de desplazamiento, en el margen: así no tapa nada.
            let body = Rect::from_min_max(pos2(r.left(), y + 10.0), pos2(r.right() + 14.0, r.bottom()));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("hoja", w.page as u8)));
            child.set_clip_rect(body.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical().id_salt("hoja").auto_shrink([false, false]).show(&mut child, |ui| {
                ui.set_width(r.width());
                match w.page {
                    Page::General => self.props_general(ui, &lk, w, asks),
                    Page::Access => self.props_access(ui, &lk, w, asks),
                    Page::Details => self.props_details(ui, &lk, w),
                    Page::Apps => self.props_apps(ui, &lk, w, asks),
                }
            });
            hit == Some(1)
        });
        w.size = size;
        // Mientras se escribe el nombre, Intro y Esc son suyas.
        !(close || (esc || enter) && !typing)
    }

    /// El dibujo, el nombre, que se cambia escribiendo, y qué es (PRO-05). Dice por dónde sigue lo
    /// de debajo.
    #[allow(clippy::too_many_arguments)]
    fn props_head(&mut self, ui: &mut Ui, lk: &Look, w: &mut Props, r: Rect, id: Id, esc: bool, asks: &mut Vec<Ask>) -> f32 {
        // La miniatura, a 96; si no la hay, el icono, a 64.
        let most = (r.height() * 0.26).clamp(40.0, 96.0);
        let thumb = self.icons.thumbnail(&w.first, most * ui.ctx().pixels_per_point(), &self.s).is_some();
        let art = Rect::from_min_size(r.min, Vec2::splat(if thumb { most } else { most * 2.0 / 3.0 }));
        self.draw_icon(ui, &w.first, art, false);
        let (x, e) = (art.right() + 14.0, &w.first);
        let room = (r.right() - x).max(60.0);
        let what = match self.drives.iter().find(|d| same_path(&d.root, &e.path)) {
            _ if w.paths.len() > 1 => String::new(),
            Some(d) => drive_kind(d.kind),
            None => format!("{}{}{}", self.type_desc(e), format::SEP, e.mime),
        };
        let what = ui.painter().layout(what, lk.font(0.95), lk.muted, room);
        let why = ui.painter().layout(w.refused.clone(), lk.font(0.95), lk.pal.red, room);
        let extra = [&what, &why].map(|g| if g.text().is_empty() { 0.0 } else { g.size().y + 6.0 });
        let top = (art.center().y - (lk.bh() + extra[0] + extra[1]) * 0.5).max(r.top());
        let field = Rect::from_min_size(pos2(x, top), vec2(room, lk.bh()));
        if w.renames() {
            let resp = widgets::field_font(ui, lk, field, id, &mut w.name, "", lk.font(1.15));
            crate::spots::mark("propiedades-nombre", field);
            if resp.changed() {
                w.refused.clear();
            }
            // `lost_focus` de egui dura dos fotogramas, y solo cuenta una vez.
            if std::mem::replace(&mut w.typing, resp.has_focus()) && !w.typing {
                if esc {
                    w.name = w.first.display.clone();
                } else {
                    asks.push(Ask::Rename);
                }
            }
        } else {
            let text = if w.paths.len() > 1 { format::item_count(w.paths.len() as i64) } else { e.display.clone() };
            line(ui.painter(), field.left_center(), room, &text, lk.bold(1.15), lk.fg);
        }
        let mut y = field.bottom();
        for (g, h) in [(what, extra[0]), (why, extra[1])] {
            if h > 0.0 {
                let color = g.job.sections.first().map_or(lk.muted, |s| s.format.color);
                ui.painter().galley(pos2(x, y + 6.0), g, color);
                y += h;
            }
        }
        y.max(art.bottom())
    }

    /// PRO-07.
    fn props_general(&mut self, ui: &mut Ui, lk: &Look, w: &Props, asks: &mut Vec<Ask>) {
        let iec = self.s.size_iec;
        if w.is_drive() {
            return self.props_drive(ui, lk, w);
        }
        if w.facts.as_ref().is_some_and(|f| f.gone) {
            return note(ui, lk, &tr("Ya no está aquí."), true);
        }
        let mut list = Vec::new();
        let folders = w.weight.is_some_and(|n| n.dirs > 0) || w.first.is_dir;
        list.push(row(tr("Tamaño:"), match &w.weight {
            None => tr("calculando…"),
            Some(n) if w.weighed => weight_text(n, iec, folders),
            Some(n) => trf("calculando… %1", &[&weight_text(n, iec, folders)]),
        }));
        let mut place = None;
        if let ([path], Some(f)) = (w.paths.as_slice(), &w.facts) {
            let e = &w.first;
            if let Some(dir) = path.parent().filter(|_| e.original.is_none()) {
                place = Some(list.len());
                list.push(Row { label: tr("Ubicación:"), value: dir.to_string_lossy().into_owned(), link: true });
            }
            if let Some((_, inside)) = luna_platform::wsl_split(path) {
                list.push(row(tr("En Linux:"), inside));
            }
            if let Some(t) = &e.link_target {
                list.push(row(tr("Enlace a:"), t.to_string_lossy()));
            }
            if let Some(o) = &e.original {
                list.push(row(tr("Ubicación original:"), o.to_string_lossy()));
            }
            for (label, t) in [tr("Creado:"), tr("Modificado:"), tr("Último acceso:")].into_iter().zip(f.times) {
                let when = format::moment_at(t, true);
                list.push(row(label, if when.is_empty() { tr("desconocida") } else { when }));
            }
            if let Some((x, y)) = f.pixels {
                list.push(row(tr("Dimensiones:"), trf("%1 píxeles", &[&format!("{x} × {y}")])));
            }
        }
        if let Some((free, total)) = w.facts.as_ref().and_then(|f| f.space) {
            let value = trf("%1 de %2 en %3", &[&format::size(free as i64, iec), &format::size(total as i64, iec), &self.volume(&w.first.path)]);
            list.push(row(tr("Espacio libre:"), value));
        }
        let hit = rows(ui, lk, &list);
        if hit.is_some() && hit == place {
            asks.push(Ask::Act(Action::ShowInFolder(w.paths[0].clone())));
        }
    }

    /// Cómo se llama el disco, o la carpeta de la red, en la que está.
    fn volume(&self, path: &Path) -> String {
        let drive = self.drives.iter().find(|d| path.starts_with(&d.root)).map(drive_name);
        drive.unwrap_or_else(|| path.ancestors().last().map_or_else(String::new, |p| p.to_string_lossy().trim_end_matches('\\').to_string()))
    }

    /// Discos enteros: lo que tienen ocupado y lo que les queda.
    fn props_drive(&self, ui: &mut Ui, lk: &Look, w: &Props) {
        let list: Vec<_> = self.drives.iter().filter(|d| d.total > 0 && w.paths.iter().any(|p| same_path(&d.root, p))).collect();
        let total: u64 = list.iter().map(|d| d.total).sum();
        if total == 0 {
            return note(ui, lk, &tr("No hay ningún disco."), false);
        }
        let free = list.iter().map(|d| d.free).sum::<u64>().min(total);
        let mut kinds: Vec<&str> = list.iter().map(|d| d.filesystem.as_str()).collect();
        kinds.dedup();
        let size = |n: u64| trf("%1  (%2 bytes)", &[&format::size(n as i64, self.s.size_iec), &format::thousands(n)]);
        rows(ui, lk, &[row(tr("Sistema de archivos:"), kinds.join(", ")), row(tr("Ocupado:"), size(total - free)), row(tr("Libre:"), size(free)), row(tr("Capacidad:"), size(total))]);
        ui.add_space(8.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::hover());
        let (part, rad) = ((total - free) as f32 / total as f32, lk.rad(10.0));
        ui.painter().rect_filled(r, rad, lk.raised);
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * part, r.height())), rad, if part > 0.9 { lk.pal.red } else { lk.accent });
    }

    /// Lo que en Windows hace de permisos: los atributos, de quién es y qué puede hacer cada cual.
    fn props_access(&mut self, ui: &mut Ui, lk: &Look, w: &mut Props, asks: &mut Vec<Ask>) {
        if let Some(f) = w.facts.as_ref().filter(|f| !f.gone && !w.is_drive()) {
            // Mientras se cambia uno, los demás esperan.
            let busy = w.changing.is_some_and(|id| self.chores.iter().any(|c| c.id == id));
            let folders = w.weight.is_some_and(|n| n.dirs > 0) || w.first.is_dir;
            let (readonly, files) = (w.readonly(), w.weighed && w.weight.is_some_and(|n| n.files > 0));
            let label = if folders { tr("Solo lectura (solo para los archivos que contiene)") } else { tr("Solo lectura") };
            ui.spacing_mut().item_spacing.y = 0.0;
            if widgets::checkbox3(ui, lk, readonly.filter(|_| files).or(if files { None } else { Some(false) }), &label, busy || !files) {
                asks.push(Ask::Attr(Attr::ReadOnly, readonly != Some(true)));
            }
            // En Linux se oculta con un punto delante del nombre: no es un atributo.
            if cfg!(windows) && widgets::checkbox3(ui, lk, f.hidden, &tr("Oculto"), busy) {
                asks.push(Ask::Attr(Attr::Hidden, f.hidden != Some(true)));
            }
            if cfg!(windows) && folders {
                widgets::checkbox(ui, lk, &mut w.deep, &tr("Ocultar o mostrar también todo lo que contiene"));
            }
            ui.spacing_mut().item_spacing.y = 6.0;
            if w.first.system && w.paths.len() == 1 {
                note(ui, lk, &tr("Es del sistema: Windows lo protege."), false);
            }
            if let Some((_, mark)) = f.marks.first() {
                ui.add_space(6.0);
                let text = if f.marks.len() == 1 { tr("Viene de Internet: Windows puede avisar o negarse a abrirlo.") } else { trf("%1 archivos vienen de Internet: Windows puede avisar o negarse a abrirlos.", &[&f.marks.len().to_string()]) };
                note(ui, lk, &text, false);
                if f.marks.len() == 1 && !mark.from.is_empty() {
                    note(ui, lk, &mark.from, false);
                }
                if widgets::fill_button(ui, lk, &tr("Desbloquear"), false).clicked() && !busy {
                    asks.push(Ask::Unblock);
                }
            }
            ui.add_space(6.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
            ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, lk.border));
        }
        let (path, dir) = (w.first.path.clone(), w.first.is_dir);
        let read = w.rights.get_or_insert_with(|| Load::new(&self.waker, move |_| luna_platform::rights(&path)));
        match read.get() {
            None => note(ui, lk, &tr("Leyendo los permisos…"), false),
            Some(None) => note(ui, lk, &tr("No se pueden leer los permisos, o su disco no los guarda."), false),
            Some(Some(r)) => {
                // De varios, se enseñan los del primero (PRO-18).
                if w.paths.len() > 1 {
                    heading(ui, lk, &trf("De «%1»", &[&w.first.display]));
                }
                let m = &r.mine;
                let can: Vec<String> = [(m.read, tr("leer")), (m.write, tr("escribir")), (m.run, if dir { tr("entrar") } else { tr("ejecutar") })].into_iter().filter(|c| c.0).map(|c| c.1).collect();
                rows(ui, lk, &[row(tr("Propietario:"), r.owner.as_str()), row(tr("Tú puedes:"), if can.is_empty() { tr("nada") } else { can.join(", ") })]);
                ui.add_space(6.0);
                access_table(ui, lk, r, dir);
            }
        }
        if cfg!(windows) {
            ui.add_space(8.0);
            if widgets::fill_button(ui, lk, &tr("Cambiar los permisos en Windows…"), false).clicked() {
                asks.push(Ask::Act(Action::WindowsSecurity(w.first.path.clone())));
            }
        }
        ui.add_space(6.0);
    }

    /// PRO-19.
    fn props_details(&mut self, ui: &mut Ui, lk: &Look, w: &mut Props) {
        if w.first.online_only {
            return note(ui, lk, &tr("Solo está en la nube: al abrirlo se descarga."), false);
        }
        let (path, mime) = (w.first.path.clone(), w.first.mime);
        let read = w.details.get_or_insert_with(|| Load::new(&self.waker, move |_| media::details(&path, mime)));
        let Some(list) = read.get() else { return note(ui, lk, &tr("Leyendo metadatos…"), false) };
        if list.is_empty() {
            return note(ui, lk, &tr("Este archivo no tiene metadatos legibles."), false);
        }
        // Los datos de todos los apartados, en la misma columna.
        let all: Vec<Vec<Row>> = list.iter().map(|s| s.rows.iter().map(|r| Row { label: format!("{}:", r.label), value: r.value.clone(), link: !r.link.is_empty() }).collect()).collect();
        let w = labels_w(ui, lk, all.iter().flatten().map(|r| r.label.as_str()));
        for (s, rows) in list.iter().zip(&all) {
            heading(ui, lk, &s.title);
            if let Some(i) = rows_at(ui, lk, w, rows) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&s.rows[i].link));
            }
            ui.add_space(6.0);
        }
    }

    /// Las aplicaciones que lo abren (PRO-46, PRO-47). La predeterminada solo la deja cambiar Windows,
    /// en su diálogo.
    fn props_apps(&mut self, ui: &mut Ui, lk: &Look, w: &mut Props, asks: &mut Vec<Ask>) {
        let Some(apps) = self.apps_for(&w.first, true) else {
            return note(ui, lk, &tr("Cargando…"), false);
        };
        let path = w.first.path.clone();
        if apps.is_empty() {
            note(ui, lk, &tr(if cfg!(windows) { "Windows no conoce ninguna aplicación que lo abra." } else { "No hay ninguna aplicación conocida que lo abra." }), false);
        } else {
            note(ui, lk, &trf("Aplicaciones que abren «%1»:", &[&self.type_desc(&w.first)]), false);
            ui.add_space(2.0);
        }
        if !apps.iter().any(|a| a.id == w.app) {
            w.app = apps.iter().find(|a| a.default).or(apps.first()).map(|a| a.id.clone()).unwrap_or_default();
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        for a in &apps {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (lk.size * 2.5).max(32.0)), Sense::click());
            let on = a.id == w.app;
            if on || resp.hovered() {
                ui.painter().rect_filled(r, lk.radius.min(6.0), if on { alpha(lk.accent, 51) } else { lk.raised });
            }
            let icon = Rect::from_center_size(pos2(r.left() + 21.0, r.center().y), Vec2::splat(26.0));
            match w.icons.entry(a.id.clone()).or_insert_with(|| a.icon.as_deref().map(Entry::from_path).filter(|e| !e.broken)) {
                Some(e) => self.draw_icon(ui, e, icon, false),
                None => lineicons::draw(ui.painter(), icon.center(), 22.0, Icon::Executable, lk.muted),
            }
            let usual = if a.default { format!("✓ {}", tr("predeterminada")) } else { String::new() };
            let end = r.right() - 10.0 - text_w(ui, &usual, lk.font(0.92));
            let x = r.left() + 42.0;
            line(ui.painter(), pos2(x, r.center().y), end - x - 10.0, &a.name, if on { lk.bold(1.0) } else { lk.font(1.0) }, lk.fg);
            line(ui.painter(), pos2(end, r.center().y), r.right() - end, &usual, lk.font(0.92), lk.muted);
            if resp.clicked() {
                w.app = a.id.clone();
            }
            if resp.double_clicked() {
                asks.push(Ask::Act(Action::OpenWithApp(vec![path.clone()], a.id.clone())));
            }
        }
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
            if !apps.is_empty() && widgets::outline_button(ui, lk, &tr("Abrir"), true).clicked() {
                asks.push(Ask::Act(Action::OpenWithApp(vec![path.clone()], w.app.clone())));
            }
            let label = if apps.is_empty() { tr("Elegir una aplicación…") } else { tr("Cambiar la predeterminada…") };
            if widgets::outline_button(ui, lk, &label, apps.is_empty()).clicked() {
                asks.push(Ask::Act(Action::DefaultApp(path.clone())));
            }
        });
        ui.add_space(6.0);
    }
}

/// Qué puede hacer cada cual: una fila por cada uno.
fn access_table(ui: &mut Ui, lk: &Look, r: &Rights, dir: bool) {
    if r.list.is_empty() {
        return note(ui, lk, &tr("Todos pueden hacer de todo."), false);
    }
    let heads = [tr("Lectura"), tr("Escritura"), if dir { tr("Acceso") } else { tr("Ejecución") }];
    let cols: Vec<f32> = heads.iter().map(|h| text_w(ui, h, lk.font(0.92)) + 18.0).collect();
    let (all, h) = (cols.iter().sum::<f32>(), (lk.size * 1.75).round());
    ui.spacing_mut().item_spacing.y = 0.0;
    for i in 0..=r.list.len() {
        let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let mut x = at.right() - all;
        let who = i.checked_sub(1).map(|i| &r.list[i]);
        if let Some(a) = who {
            line(ui.painter(), at.left_center(), x - at.left() - 8.0, &a.who, lk.font(1.0), lk.fg);
        }
        let can = who.map_or([false; 3], |a| [a.read, a.write, a.run]);
        for k in 0..3 {
            let c = pos2(x + cols[k] * 0.5, at.center().y);
            match who {
                None => drop(ui.painter().text(c, Align2::CENTER_CENTER, &heads[k], lk.font(0.92), lk.muted)),
                Some(_) => mark(ui.painter(), lk, c, can[k]),
            }
            x += cols[k];
        }
        ui.painter().hline(at.x_range(), at.bottom() - 0.5, Stroke::new(1.0, mix(lk.surface, lk.border, 0.5)));
    }
}
