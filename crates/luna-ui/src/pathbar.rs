//! La barra de ruta, como la del Explorador de Windows y con los colores de Cid: el icono del
//! sitio, una miga por carpeta con aire a los lados y, tras cada una, una flecha que abre la
//! lista de lo que hay dentro. Si no caben, las primeras se guardan en «…». Pinchar en el
//! hueco (o Ctrl+L) deja escribir la ruta.

use crate::app::{display_name, Action, DropZone, LunaApp};
use crate::disks::{computer, drive_name};
use crate::fileicons;
use crate::frame::expand_env;
use crate::lineicons::{self, Icon};
use crate::menus::{self, Menu};
use crate::sidebar::{drive_icon, place_icon};
use crate::spots;
use crate::theme::ui_scale;
use crate::widgets::{self, line, text_w};
use egui::text::{CCursor, CCursorRange};
use egui::{pos2, vec2, Align2, Color32, Id, Key, Popup, PopupCloseBehavior, Rect, Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2};
use luna_core::i18n::{tr, trf};
use crate::servers::ServerCommand;
use luna_core::remote::RemoteLocation;
use luna_core::places::same_path;
use luna_core::Location;
use std::path::{Path, PathBuf};

// Las medidas de la barra del Explorador, en puntos y con la letra de 14.
/// De los bordes de la barra a lo de dentro.
const EDGE: f32 = 4.0;
const ICON: f32 = 35.0;
const ARROW: f32 = 26.0;
/// El hueco de «…».
const DOTS: f32 = 30.0;
/// Aire a cada lado de un nombre.
const PAD: f32 = 8.0;
/// Lo que queda siempre libre a la derecha, para pinchar y escribir la ruta.
const FREE: f32 = 40.0;

/// Crecen con la letra, sin bajar de las de serie.
fn scale() -> f32 {
    ui_scale().clamp(1.0, 1.5)
}

/// Lo que hay dentro de la miga cuya flecha está abierta; se lee en segundo plano.
pub struct Below {
    pub of: PathBuf,
    pub dirs: Option<Result<Vec<(String, Location)>, String>>,
    /// La lista ya se ha llevado hasta la carpeta del camino.
    revealed: bool,
}

impl Below {
    pub fn new(of: PathBuf) -> Below {
        Below { of, dirs: None, revealed: false }
    }
}

/// Lo que cabe en la barra.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fit {
    /// El icono, con su flecha.
    icon: bool,
    dots: bool,
    /// La primera miga que se ve; las de antes van en «…».
    first: usize,
    /// Ancho para el nombre de la última.
    last: f32,
}

/// Reparte `avail` entre las migas (`names`: el ancho de cada nombre; `tail`: hay flecha tras
/// la última). Se guardan las primeras, nunca la última (PATH-10); si aun así no cabe, se
/// quitan el icono y «…», y al final se recorta el nombre.
fn fit(names: &[f32], tail: bool, avail: f32, k: f32) -> Fit {
    let n = names.len();
    let width = |icon: bool, dots: bool, first: usize| {
        let shown = (n - first) as f32;
        let arrows = shown - if tail { 0.0 } else { 1.0 };
        let fixed = if icon { ICON + ARROW } else { 0.0 } + if dots { DOTS } else { 0.0 } + shown * 2.0 * PAD + arrows * ARROW;
        fixed * k + names[first..].iter().sum::<f32>()
    };
    let room = avail - (2.0 * EDGE + FREE) * k;
    let mut first = 0;
    while first + 1 < n && width(true, first > 0, first) > room {
        first += 1;
    }
    let mut dots = first > 0;
    let icon = width(true, dots, first) <= room;
    dots &= icon || width(false, dots, first) <= room;
    let last = names[n - 1];
    let last = (last - (width(icon, dots, first) - room).max(0.0)).max(40.0 * k).min(last);
    Fit { icon, dots, first, last }
}

/// El mismo sitio, sin mirar mayúsculas en las rutas.
fn same(a: &Location, b: &Location) -> bool {
    match (a, b) {
        (Location::Dir(a), Location::Dir(b)) => same_path(a, b),
        _ => a == b,
    }
}

/// `\\servidor\recurso` (y las carpetas de WSL).
fn is_remote(p: &Path) -> bool {
    p.to_string_lossy().starts_with(r"\\")
}

/// La lista de «…». Las demás son las de las flechas: 0, la del icono; i + 1, la de la miga i.
const HIDDEN: usize = usize::MAX;

/// Lo que abre la lista `i` y la propia lista, como las llama egui.
fn list_ids(ui: &Ui, i: usize) -> (Id, Id) {
    let id = ui.scope_id().with(("lista", i));
    (id, id.with("popup"))
}

/// La lista que abre `resp`, debajo de la barra, con el aspecto de los menús.
fn list_of(resp: &Response) -> Popup<'_> {
    Popup::menu(resp).gap(5.0).style(menus::look).close_behavior(PopupCloseBehavior::CloseOnClickOutside)
}

impl LunaApp {
    /// La barra en `bar`: las migas o, al escribir la ruta, su campo.
    pub fn path_bar(&mut self, ui: &mut Ui, bar: Rect, acts: &mut Vec<Action>) {
        if self.pane().path_edit.is_some() {
            self.path_field(ui, bar, acts);
            return;
        }
        let (lk, k) = (self.look(), scale());
        let s = lk.size;
        // El hueco, debajo de todo lo demás: pinchado, escribe la ruta (y arrastrar por él no
        // mueve la ventana).
        let back = ui.interact(bar, ui.scope_id().with("ruta"), Sense::click_and_drag());
        ui.painter().rect(bar, lk.rad(bar.height()), lk.surface, Stroke::new(1.0, lk.border), StrokeKind::Inside);
        if back.clicked() {
            acts.push(Action::EditPath);
        }
        menus::context(&lk, &back, |m| self.path_menu(m, acts));

        let crumbs = self.crumbs();
        let n = crumbs.len();
        let desktop = self.desktop_appearance();
        let crumb_font = |last| if desktop && last { lk.bold(1.0) } else { lk.font(1.0) };
        let names: Vec<f32> = crumbs.iter().enumerate()
            .map(|(i, (name, _))| text_w(ui, name, crumb_font(i + 1 == n)))
            .collect();
        let tail = self.has_folders();
        let fit = fit(&names, tail, bar.width(), k);
        // Con una lista abierta, pasar por otra flecha abre la suya.
        let browsing = (0..=n).chain([HIDDEN]).any(|i| Popup::is_id_open(ui.ctx(), list_ids(ui, i).1));
        let mut x = bar.left() + EDGE * k;
        let mut cell = |w: f32| {
            let r = Rect::from_min_max(pos2(x, bar.top() + 3.0), pos2(x + w, bar.bottom() - 3.0));
            x += w;
            r
        };
        if fit.icon {
            let icon = match &self.pane().loc {
                Location::Dir(d) if is_remote(d) => Icon::Network,
                Location::Dir(_) => Icon::Computer,
                l => place_icon(l, &self.kf),
            };
            let r = cell(ICON * k);
            let side = (s * 1.2).round();
            spots::mark("ruta-icono", Rect::from_center_size(r.center(), Vec2::splat(side)));
            lineicons::draw(ui.painter(), r.center(), side, icon, lk.accent);
            self.arrow(ui, cell(ARROW * k), 0, browsing, None, crumbs.first().map(|c| &c.1), acts);
        }
        if fit.dots {
            let r = cell(DOTS * k);
            let (resp, open, fresh) = self.opener(ui, r, HIDDEN, browsing);
            let color = if open || resp.hovered() { lk.fg } else { lk.muted };
            spots::mark("ruta-puntos", Rect::from_center_size(r.center(), vec2(s * 0.81, s * 0.17)));
            for step in [-1.0, 0.0, 1.0] {
                ui.painter().circle_filled(r.center() + vec2(step * s * 0.32, 0.5), s * 0.085, color);
            }
            list_of(&resp).show(|ui| self.stops(ui, &crumbs[..fit.first], None, fresh, acts));
        }
        for (i, (name, loc)) in crumbs.iter().enumerate().skip(fit.first) {
            let last = i + 1 == n;
            let w = if last { fit.last } else { names[i] };
            let r = cell(w + 2.0 * PAD * k);
            let resp = ui.interact(r, ui.scope_id().with(("miga", i)), Sense::click());
            self.highlight(ui, r, &resp, false);
            // Las de antes, en gris; la carpeta en la que se está, con la letra de siempre.
            let color = if desktop && last { lk.accent } else if desktop || last || resp.hovered() { lk.fg } else { lk.muted };
            let (_, cut) = line(ui.painter(), pos2(r.left() + PAD * k, r.center().y), w + 0.5, name, crumb_font(last), color);
            if resp.clicked() {
                // La actual se vuelve a leer (PATH-09).
                acts.push(if last { Action::Refresh } else { Action::Go(loc.clone()) });
            }
            if resp.middle_clicked() {
                acts.push(Action::GoNewTab(loc.clone()));
            }
            if let Location::Dir(_) | Location::Remote(_) = loc {
                self.drop_zones.push(DropZone { rect: r, to: loc.clone() });
            }
            menus::context(&lk, &resp, |m| self.path_menu(m, acts));
            if cut {
                resp.on_hover_text(name);
            }
            if !last || tail {
                self.arrow(ui, cell(ARROW * k), i + 1, browsing, Some(loc), crumbs.get(i + 1).map(|c| &c.1), acts);
            }
        }
    }

    /// Una miga por carpeta, desde «Este equipo»; en los demás sitios, solo su nombre (PATH-08). En
    /// Linux la primera es la raíz.
    fn crumbs(&self) -> Vec<(String, Location)> {
        let loc = &self.pane().loc;
        let first = Some(computer()).filter(|c| *c == Location::Computer).map(|c| (tr("Este equipo"), c));
        if let Location::Remote(r) = loc {
            // El servidor y sus carpetas.
            let mut v: Vec<(String, Location)> = std::iter::successors(Some(r.clone()), |r| r.parent())
                .map(|r| (if r.name().is_empty() { r.server.authority() } else { r.name().to_string() }, Location::Remote(r)))
                .collect();
            v.extend(first);
            v.reverse();
            return v;
        }
        let Some(dir) = loc.dir() else { return vec![(display_name(loc, &self.kf), loc.clone())] };
        let mut v: Vec<(String, Location)> = dir
            .ancestors()
            .map(|d| {
                let loc = Location::Dir(d.to_path_buf());
                let name = match d.file_name() {
                    Some(n) => n.to_string_lossy().into_owned(),
                    None => self.drives.iter().find(|x| same_path(&x.root, d)).map(drive_name).unwrap_or_else(|| display_name(&loc, &self.kf)),
                };
                (name, loc)
            })
            .collect();
        v.extend(first);
        v.reverse();
        v
    }

    /// ¿Se ve alguna carpeta en el sitio abierto? (Entonces hay flecha tras la última miga.)
    fn has_folders(&self) -> bool {
        let p = self.pane();
        matches!(p.loc, Location::Dir(_) | Location::Remote(_) | Location::Computer) && p.visible.iter().any(|(i, _)| p.entries[*i].is_dir)
    }

    /// El fondo de una pieza con el ratón encima, pulsada o con su lista abierta.
    fn highlight(&self, ui: &Ui, r: Rect, resp: &Response, open: bool) {
        if open || resp.hovered() || resp.is_pointer_button_down_on() {
            let lk = self.look();
            ui.painter().rect_filled(r, lk.radius.min(4.0), lk.raised);
        }
    }

    /// Lo que abre la lista `i` (una flecha o «…»): al pulsarlo o, con otra lista ya abierta,
    /// al pasar por encima. Devuelve también si está abierta y si se acaba de abrir.
    fn opener(&self, ui: &Ui, r: Rect, i: usize, browsing: bool) -> (Response, bool, bool) {
        let (id, list) = list_ids(ui, i);
        let resp = ui.interact(r, id, Sense::click());
        let was_open = Popup::is_id_open(ui.ctx(), list);
        if browsing && !was_open && resp.hovered() && !resp.clicked() {
            Popup::open_id(ui.ctx(), list);
        }
        // Pulsarla la abre o la cierra (en cuanto se pinta la lista).
        let open = Popup::is_id_open(ui.ctx(), list) != resp.clicked();
        self.highlight(ui, r, &resp, open);
        (resp, open, open && !was_open)
    }

    /// La flecha que sigue al icono (`of` = `None`: los lugares de siempre) o a una miga: la
    /// lista de lo que hay dentro. `next`: lo que viene detrás en el camino.
    #[allow(clippy::too_many_arguments)]
    fn arrow(&mut self, ui: &mut Ui, r: Rect, i: usize, browsing: bool, of: Option<&Location>, next: Option<&Location>, acts: &mut Vec<Action>) {
        let (resp, open, fresh) = self.opener(ui, r, i, browsing);
        if fresh {
            self.below = None;
        }
        let lk = self.look();
        let icon = if open { Icon::ChevronDown } else { Icon::ChevronRight };
        let side = (lk.size * 0.6).round();
        spots::mark(if open { "flecha-abierta" } else { "flecha" }, Rect::from_center_size(r.center(), Vec2::splat(side)));
        let color = if open || resp.hovered() { lk.fg } else { lk.muted };
        if self.desktop_appearance() && of.is_some() && next.is_some() && !open {
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "/", lk.font(1.0), color);
        } else {
            lineicons::draw(ui.painter(), r.center(), side, icon, color);
        }
        list_of(&resp).show(|ui| match of {
            None => {
                let mut v = self.known_places();
                v.push((display_name(&computer(), &self.kf), computer()));
                if computer() != Location::Computer {
                    // En Windows salen en la flecha de «Este equipo».
                    v.extend(self.other_drives().map(|d| (drive_name(d), Location::Dir(d.root.clone()))));
                }
                v.push((tr("Papelera"), Location::Trash));
                self.stops(ui, &v, next, fresh, acts);
            }
            Some(Location::Dir(d)) => self.folders(ui, d, next, acts),
            Some(Location::Remote(r)) => self.folders(ui, &r.to_path(), next, acts),
            Some(_) => {
                let v: Vec<(String, Location)> = self.drives.iter().map(|d| (drive_name(d), Location::Dir(d.root.clone()))).collect();
                self.stops(ui, &v, next, fresh, acts);
            }
        });
    }

    /// Las carpetas de `dir`, en cuanto se han leído.
    fn folders(&mut self, ui: &mut Ui, dir: &Path, next: Option<&Location>, acts: &mut Vec<Action>) {
        if self.below.as_ref().is_none_or(|b| b.of != dir) {
            self.load_below(dir.to_path_buf());
        }
        // Se saca mientras se pinta, para no copiarla en cada fotograma.
        let Some(mut b) = self.below.take() else { return };
        let lk = self.look();
        let note = |ui: &mut Ui, text: &str, color: Color32| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.set_min_width(170.0 * scale());
                ui.add(egui::Label::new(RichText::new(text).font(lk.font(1.0)).color(color)).wrap());
            });
        };
        match &b.dirs {
            None => note(ui, &tr("Leyendo…"), lk.muted),
            Some(Err(e)) => note(ui, e, lk.pal.red),
            Some(Ok(v)) if v.is_empty() => note(ui, &tr("No tiene carpetas"), lk.muted),
            Some(Ok(v)) => {
                self.stops(ui, v, next, !b.revealed, acts);
                b.revealed = true;
            }
        }
        self.below = Some(b);
    }

    /// Una lista de sitios a los que ir. `here`: el que ya está en el camino, en negrita.
    /// `reveal`: se lleva la lista hasta él (o al principio).
    fn stops(&self, ui: &mut Ui, list: &[(String, Location)], here: Option<&Location>, reveal: bool, acts: &mut Vec<Action>) {
        let (lk, k) = (self.look(), scale());
        let row = (lk.size * 2.25).round();
        let is_here = |loc: &Location| here.is_some_and(|h| same(h, loc));
        // Lo que pide el nombre más largo, con un tope; y a lo alto, hasta 16 filas.
        let name_w = list.iter().take(300).map(|(name, _)| text_w(ui, name, lk.bold(1.0))).fold(0.0, f32::max);
        let screen = ui.ctx().content_rect();
        let side = (lk.size * 1.15).round();
        let left = 10.0 + side + 10.0;
        ui.set_width((name_w + left + 24.0).clamp(190.0 * k, 420.0 * k).min(screen.width() - 24.0));
        let room = screen.bottom() - ui.min_rect().top() - 12.0;
        let h = (list.len() as f32 * row).min(16.0 * row).min(room).max(row);
        let mut area = ScrollArea::vertical().max_height(h).min_scrolled_height(h).auto_shrink([false, true]);
        if reveal {
            let i = list.iter().position(|s| is_here(&s.1)).unwrap_or(0);
            area = area.vertical_scroll_offset(((i as f32 + 0.5) * row - h / 2.0).max(0.0));
        }
        area.show_rows(ui, row, list.len(), |ui, range| {
            for (name, loc) in &list[range] {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::click());
                if resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(r, lk.radius.min(6.0), lk.raised);
                }
                let at = pos2(r.left() + 10.0 + side * 0.5, r.center().y);
                self.stop_icon(ui, Rect::from_center_size(at, Vec2::splat(side)), name, loc);
                let font = if is_here(loc) { lk.bold(1.0) } else { lk.font(1.0) };
                let (_, cut) = line(ui.painter(), pos2(r.left() + left, r.center().y), r.width() - left - 8.0, name, font, lk.fg);
                if resp.clicked() {
                    acts.push(Action::Go(loc.clone()));
                    ui.close();
                }
                if resp.middle_clicked() {
                    acts.push(Action::GoNewTab(loc.clone()));
                    ui.close();
                }
                if cut {
                    resp.on_hover_text(name);
                }
            }
        });
    }

    /// El icono de un sitio de una lista: el suyo en el acento o, si es una carpeta
    /// cualquiera, el de las carpetas.
    fn stop_icon(&self, ui: &Ui, r: Rect, name: &str, loc: &Location) {
        let drive = loc.dir().and_then(|p| self.drives.iter().find(|d| same_path(&d.root, p)));
        match drive.map_or_else(|| place_icon(loc, &self.kf), |d| drive_icon(d.kind)) {
            Icon::Folder => fileicons::draw_named(ui.painter(), r, name, true, &self.pal),
            icon => lineicons::draw(ui.painter(), r.center(), r.width(), icon, self.pal.accent),
        }
    }

    /// Clic derecho en la barra, también en una miga: copiar o escribir la ruta y el menú de
    /// la carpeta (PATH-12).
    fn path_menu(&mut self, m: &mut Menu, acts: &mut Vec<Action>) {
        let here = match &self.pane().loc {
            loc @ (Location::Dir(_) | Location::Remote(_)) => Some(loc.uri()),
            _ => None,
        };
        if let Some(path) = here {
            if m.item(tr("Copiar la ruta"), "") {
                m.ui.copy_text(path);
                self.set_status(tr("Ruta copiada"));
            }
        }
        if m.item(tr("Escribir la ruta"), "Ctrl+L") {
            acts.push(Action::EditPath);
        }
        m.sep();
        self.background_menu(m, self.pane(), acts);
    }

    /// La ruta como texto (Ctrl+L, PATH-03…05): Intro va; Esc, o salir del campo, la deja.
    fn path_field(&mut self, ui: &mut Ui, bar: Rect, acts: &mut Vec<Action>) {
        let lk = self.look();
        let p = self.pane_mut();
        let Some(text) = &mut p.path_edit else { return };
        let id = Id::unique("ruta");
        let field = widgets::field_at(ui, &lk, bar, id, text, "");
        if p.path_focus {
            field.request_focus();
            let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()))));
            st.store(ui.ctx(), id);
            p.path_focus = false;
        }
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if enter {
            // Una dirección SFTP o FTP se abre en la ventana.
            if let Some(at) = RemoteLocation::parse(text) {
                acts.push(Action::Server(ServerCommand::Connect { at, new_tab: false }));
                p.path_edit = None;
                return;
            }
            if luna_core::remote::is_server_uri(text.trim()) {
                acts.push(Action::Network(crate::network::from_uri(text.trim())));
                p.path_edit = None;
                return;
            }
            let t = expand_env(text.trim());
            p.path_edit = None;
            if let Some(address) = luna_core::remote::SmbAddress::from_unc(Path::new(&t)) {
                acts.push(Action::Network(crate::network::Command::Connect { address, new_tab: false }));
                return;
            }
            // En un servidor, una ruta escrita a secas es de ese servidor.
            if let Location::Remote(r) = &p.loc {
                if !t.is_empty() && !t.contains(":") && !t.starts_with(r"\\") {
                    let at = if t.starts_with('/') { RemoteLocation::new(r.server.clone(), &t) } else { r.join(&t) };
                    acts.push(Action::Server(ServerCommand::Connect { at, new_tab: false }));
                    return;
                }
            }
            match Location::parse(&t) {
                Some(Location::Dir(d)) => {
                    let d = if d.is_relative() { p.loc.dir().map(|b| b.join(&d)).unwrap_or(d) } else { d };
                    if d.is_dir() {
                        acts.push(Action::Go(Location::Dir(d)));
                    } else if d.exists() {
                        acts.push(Action::ShowInFolder(d));
                    } else {
                        self.set_status(trf("No existe «%1»", &[&t]));
                    }
                }
                Some(l) => acts.push(Action::Go(l)),
                None => {}
            }
        } else if field.lost_focus() || ui.input(|i| i.key_pressed(Key::Escape)) {
            p.path_edit = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys_tests::Win;
    use crate::layout_tests::added;
    use egui::{Event, Modifiers, PointerButton};

    type Seen = Vec<(String, Rect)>;

    // Lo que no es texto: el icono del sitio y las flechas.
    const PLACE: &str = "ruta-icono";
    const NEXT: &str = "flecha";
    const OPEN: &str = "flecha-abierta";
    const DOTS: &str = "ruta-puntos";

    /// Una ventana de ese ancho sin barra lateral (que enseña los mismos sitios).
    fn window(files: &[&str], width: f32) -> Win {
        let mut w = Win::new(files);
        w.app.s.sidebar_visible = false;
        w.size.x = width;
        w
    }

    /// Lo que se ve en la barra, de izquierda a derecha, y la barra.
    fn bar(seen: &[(String, Rect)]) -> (Seen, Rect) {
        let room = spots::one("ruta");
        let mut v: Seen = seen.iter().filter(|(_, r)| room.contains(r.center())).cloned().collect();
        for name in [PLACE, NEXT, OPEN, DOTS] {
            v.extend(spots::all(name).into_iter().map(|r| (name.to_string(), r)));
        }
        v.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
        (v, room)
    }

    fn texts(seen: &[(String, Rect)]) -> Vec<&str> {
        seen.iter().map(|(s, _)| s.as_str()).collect()
    }

    /// Los nombres de la lista abierta: lo nuevo que hay por debajo de la barra.
    fn listed(w: &mut Win, before: &Seen) -> Seen {
        let bottom = bar(before).1.bottom();
        added(w.send(vec![]), before).into_iter().filter(|(_, r)| r.top() > bottom).collect()
    }

    fn loaded(a: &LunaApp) -> bool {
        a.below.as_ref().is_some_and(|b| b.dirs.is_some())
    }

    fn opened(a: &LunaApp, dir: &str) -> bool {
        a.pane().loc.dir().is_some_and(|d| d.ends_with(dir)) && !a.pane().loading && !a.pane().dirty
    }

    #[test]
    fn lo_que_no_cabe_se_guarda() {
        let names = [75.0, 105.0, 36.0, 32.0];
        // Todo: 4 + 35 + 26 + 4 × (8 + nombre + 8 + 26) + 4, y 40 libres.
        let all = 4.0 + 61.0 + 4.0 * 42.0 + 248.0 + 4.0 + 40.0;
        assert_eq!(fit(&names, true, all, 1.0), Fit { icon: true, dots: false, first: 0, last: 32.0 });
        assert_eq!(fit(&names, true, all - 1.0, 1.0), Fit { icon: true, dots: true, first: 1, last: 32.0 });
        assert_eq!(fit(&names, false, all - 26.0, 1.0), Fit { icon: true, dots: false, first: 0, last: 32.0 });
        // Queda la última, con «…»; luego se van el icono, «…» y parte del nombre.
        let long = [75.0, 105.0, 300.0];
        assert_eq!(fit(&long, true, 481.0, 1.0), Fit { icon: true, dots: true, first: 2, last: 300.0 });
        assert_eq!(fit(&long, true, 480.0, 1.0), Fit { icon: false, dots: true, first: 2, last: 300.0 });
        assert_eq!(fit(&long, true, 419.0, 1.0), Fit { icon: false, dots: false, first: 2, last: 300.0 });
        assert_eq!(fit(&long, true, 300.0, 1.0), Fit { icon: false, dots: false, first: 2, last: 210.0 });
        assert_eq!(fit(&long, true, 50.0, 1.0), Fit { icon: false, dots: false, first: 2, last: 40.0 });
        // Un nombre corto no se estira, y una sola miga no se guarda nunca.
        assert_eq!(fit(&[20.0], false, 50.0, 1.0), Fit { icon: false, dots: false, first: 0, last: 20.0 });
    }

    /// A cualquier tamaño y con cualquier letra: en orden, dentro de la barra, con aire entre
    /// las piezas, centradas a lo alto y siempre con la carpeta actual.
    #[test]
    fn con_aire_a_cualquier_tamano() {
        let mut w = window(&["fotos/", "informe.txt"], 1600.0);
        for font in [14.0, 20.0, 24.0] {
            w.app.s.ui_font_size = font;
            w.app.restyle(&w.ctx.clone());
            for width in [2000.0, 1100.0, 720.0, 480.0] {
                w.size.x = width;
                w.send(vec![]);
                let seen = w.send(vec![]);
                let (pieces, room) = bar(&seen);
                let at = format!("{width} de ancho, letra {font}: {pieces:?} en {room:?}");
                let names: Vec<String> = w.app.crumbs().into_iter().map(|c| c.0).collect();
                let shown: Vec<&str> = texts(&pieces).into_iter().filter(|s| ![PLACE, NEXT, DOTS].contains(s)).collect();
                // Las últimas migas, en orden; si falta alguna, «…» delante (si cabe).
                assert!(!shown.is_empty() && names.ends_with(&shown.iter().map(|s| s.to_string()).collect::<Vec<_>>()), "{at}");
                let mut want = vec![];
                if pieces[0].0 == PLACE {
                    want.extend([PLACE, NEXT]);
                }
                if shown.len() < names.len() && (width > 480.0 || texts(&pieces).contains(&DOTS)) {
                    want.push(DOTS);
                }
                want.extend(shown.iter().flat_map(|s| [*s, NEXT]));
                assert_eq!(texts(&pieces), want, "{at}");
                assert!(width < 2000.0 || font > 14.0 || shown.len() == names.len(), "{at}");
                let k = (font as f32 / 14.0).min(1.5);
                for p in pieces.windows(2) {
                    let gap = p[1].1.left() - p[0].1.right();
                    assert!(gap >= 11.0 * k, "{at}: {gap} entre {:?} y {:?}", p[0].0, p[1].0);
                }
                // Y el hueco para pinchar, que en la ventana más estrecha encoge.
                let free = if width > 480.0 { 40.0 * k } else { 0.0 };
                assert!(pieces[0].1.left() >= room.left() && pieces.last().unwrap().1.right() + free <= room.right(), "{at}");
                for (s, r) in &pieces {
                    assert!((r.center().y - room.center().y).abs() <= 2.5, "{at}: {s:?} no está a la altura de la barra");
                }
            }
        }
    }

    #[test]
    fn las_flechas_abren_lo_que_hay_dentro() {
        let mut w = window(&["fotos/", "viajes/", "informe.txt"], 2000.0);
        for i in 0..40 {
            std::fs::create_dir(w.tmp.path().join(format!("a{i:02}"))).unwrap();
        }
        w.send(vec![]);
        let before = w.send(vec![]);
        let pieces = bar(&before).0;
        let n = pieces.len();
        assert_eq!(texts(&pieces[n - 3..]), [NEXT, "carpeta", NEXT]);
        // La última: las carpetas de la abierta, sin los archivos.
        w.click(pieces[n - 1].1.center());
        w.until("las carpetas de dentro", loaded);
        w.send(vec![]);
        assert_eq!(texts(&listed(&mut w, &before)), ["fotos", "viajes"]);
        assert_eq!(spots::one(OPEN).center(), pieces[n - 1].1.center());
        // Con una lista abierta, pasar por la flecha de al lado abre la suya: las carpetas de
        // encima, desplazadas hasta la del camino.
        w.send(vec![Event::PointerMoved(pieces[n - 3].1.center())]);
        w.until("las carpetas de encima", |a| loaded(a) && a.below.as_ref().is_some_and(|b| !b.of.ends_with("carpeta")));
        w.send(vec![]);
        let list = listed(&mut w, &before);
        assert!(texts(&list).contains(&"carpeta") && texts(&list).contains(&"a39"), "{list:?}");
        assert!(!texts(&list).contains(&"a00") && !texts(&list).contains(&"viajes"), "{list:?}");
        assert!(list.len() <= 17, "{} filas", list.len());
        // Y elegir una lleva a ella.
        let a39 = list.iter().find(|(s, _)| s == "a39").unwrap().1;
        w.click(a39.center());
        w.until("la carpeta elegida", |a| opened(a, "a39"));
        let after = w.send(vec![]);
        // Vacía: no hay flecha tras ella, ni lista abierta.
        assert_eq!(bar(&after).0.last().unwrap().0, "a39");
        assert!(spots::all(OPEN).is_empty());
    }

    #[test]
    #[cfg(windows)]
    fn los_puntos_guardan_las_primeras() {
        let mut w = window(&["fotos/"], 620.0);
        w.send(vec![]);
        let before = w.send(vec![]);
        let pieces = bar(&before).0;
        let dots = pieces.iter().find(|(s, _)| s == DOTS).unwrap_or_else(|| panic!("sin «…»: {pieces:?}")).1;
        w.click(dots.center());
        let list = listed(&mut w, &before);
        let names: Vec<String> = w.app.crumbs().into_iter().map(|c| c.0).collect();
        assert!(list.len() >= 2 && texts(&list) == names[..list.len()], "{list:?}");
        w.click(list[0].1.center());
        w.until("Este equipo", |a| a.pane().loc == Location::Computer);
    }

    #[test]
    fn el_hueco_deja_escribir() {
        let mut w = window(&["fotos/"], 2000.0);
        let seen = w.send(vec![]);
        let (_, room) = bar(&seen);
        let free = pos2(room.right() - 45.0, room.center().y);
        w.click(free);
        let here = w.app.pane().loc.dir().unwrap().to_path_buf();
        assert_eq!(w.app.pane().path_edit.as_deref(), here.to_str());
        w.press(Key::Escape, Modifiers::NONE);
        assert_eq!(w.app.pane().path_edit, None);
        // Está entera seleccionada: lo que se escribe la sustituye.
        w.click(free);
        w.send(vec![Event::Text("fotos".into())]);
        assert_eq!(w.app.pane().path_edit.as_deref(), Some("fotos"));
        w.press(Key::Enter, Modifiers::NONE);
        w.until("la carpeta escrita", |a| opened(a, "fotos"));
        assert_eq!(w.app.pane().path_edit, None);
    }

    #[test]
    fn el_clic_derecho_es_el_menu_de_la_carpeta() {
        let mut w = window(&["fotos/"], 2000.0);
        w.size.y = 1000.0;
        w.send(vec![]);
        let seen = w.send(vec![]);
        let crumb = bar(&seen).0.iter().find(|(s, _)| s == "carpeta").unwrap().1;
        let menu = w.click_with(crumb.center(), PointerButton::Secondary);
        for t in ["Copiar la ruta", "Escribir la ruta", "Nueva carpeta", "Propiedades de la carpeta"] {
            assert!(texts(&menu).contains(&t), "no está «{t}»: {:?}", texts(&menu));
        }
        let copy = menu.iter().find(|(s, _)| s == "Copiar la ruta").unwrap().1;
        w.click(copy.center());
        assert_eq!(w.app.status.as_ref().map(|s| s.0.as_str()), Some("Ruta copiada"));
    }

    /// La raíz es la primera y no se repite; y de su lista cuelgan los demás discos.
    #[test]
    #[cfg(target_os = "linux")]
    fn en_linux_todo_cuelga_de_la_raiz() {
        let mut w = window(&["fotos/"], 1100.0);
        let names = |w: &Win| w.app.crumbs().into_iter().map(|c| c.0).collect::<Vec<_>>();
        w.app.pane_mut().loc = Location::Dir("/run/media/ana".into());
        assert_eq!(names(&w), ["Raíz", "run", "media", "ana"]);
        w.app.apply(&w.ctx.clone(), Action::Go(Location::Computer));
        w.until("la raíz", |a| a.pane().loc == Location::Dir("/".into()) && !a.pane().loading);
        assert_eq!(names(&w), ["Raíz"]);
    }

    #[test]
    #[cfg(windows)]
    fn los_demas_sitios_tienen_una_miga() {
        let mut w = window(&["fotos/"], 1100.0);
        w.app.apply(&w.ctx.clone(), Action::Go(Location::Starred));
        w.until("Destacados", |a| a.pane().loc == Location::Starred && !a.pane().loading && !a.pane().dirty);
        let seen = w.send(vec![]);
        assert_eq!(texts(&bar(&seen).0), [PLACE, NEXT, "Destacados"]);
        // Un recurso de red no es un disco (sin pintarlo, que no existe).
        w.app.pane_mut().loc = Location::Dir(PathBuf::from(r"\\servidor\recurso\fotos"));
        assert_eq!(w.app.crumbs().into_iter().map(|c| c.0).collect::<Vec<_>>(), ["Este equipo", r"\\servidor\recurso", "fotos"]);
    }
}
