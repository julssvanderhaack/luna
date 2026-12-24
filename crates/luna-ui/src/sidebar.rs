//! La barra lateral, como la de Cid: pegada al borde, una columna de iconos que siempre está
//! (Lugares, Buscar y, abajo, Ajustes) y, a su lado, el panel elegido, que se puede esconder y
//! se estira por su borde.

use crate::app::{display_name, Action, DropZone, LunaApp};
use crate::disks::{drive_name, volume_name};
use crate::gestures::by_touch;
use crate::lineicons::{self, Icon};
use crate::menus::{self, Menu};
use crate::network::Command as NetworkCommand;
use crate::theme::{alpha, mix};
use crate::widgets::{flat_button, line, text_w, Look};
use egui::style::ScrollAnimation;
use egui::{pos2, vec2, Align, Align2, Color32, CursorIcon, Id, Key, Layout, PointerButton, Rect, Response, ScrollArea, Sense, Stroke, Ui, UiBuilder};
use luna_core::i18n::{tr, trf};
use luna_core::places::{self, path_key, same_path};
use crate::servers::{located, Neighbour, ServerCommand};
use luna_core::remote::{is_remote_path, RemoteLocation, Server};
use luna_core::remote::SmbAddress;
use luna_core::{format, Location};
use luna_platform::{Drive, DriveKind, KnownFolders};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// El ancho del panel con la letra de serie, al abrir Luna.
pub const PANEL_W: f32 = 230.0;

/// El ancho de la columna de iconos.
pub fn rail_width(lk: &Look) -> f32 {
    (lk.size * 3.3).round()
}

/// El icono de un sitio.
pub fn place_icon(loc: &Location, kf: &KnownFolders) -> Icon {
    let p = match loc {
        Location::Computer => return Icon::Computer,
        Location::Recent => return Icon::Recent,
        Location::Starred => return Icon::Star,
        Location::Tag(_) => return Icon::Tag,
        Location::Trash => return Icon::Trash,
        Location::Remote(_) => return Icon::Network,
        Location::Dir(p) => p,
    };
    let other = if p.parent().is_none() { Icon::Drive } else { Icon::Folder };
    own_places(kf).into_iter().find(|(d, _)| same_path(d, p)).map_or(other, |x| x.1)
}

/// La carpeta personal y las suyas, con su icono. Las que no existen apuntan a la personal.
fn own_places(kf: &KnownFolders) -> Vec<(&Path, Icon)> {
    let rest = [
        (&kf.desktop, Icon::Desktop),
        (&kf.documents, Icon::Documents),
        (&kf.downloads, Icon::Downloads),
        (&kf.music, Icon::Music),
        (&kf.pictures, Icon::Pictures),
        (&kf.videos, Icon::Videos),
    ];
    let home = std::iter::once((kf.home.as_path(), Icon::Home));
    home.chain(rest.into_iter().filter_map(|(d, i)| d.as_deref().map(|d| (d, i)))).collect()
}

/// Lo mismo, para buscarlas por su clave (ICO-23).
pub fn known_places(kf: &KnownFolders) -> HashMap<String, Icon> {
    own_places(kf).into_iter().rev().map(|(d, i)| (path_key(d), i)).collect()
}

pub fn drive_icon(kind: DriveKind) -> Icon {
    match kind {
        DriveKind::Removable => Icon::Usb,
        DriveKind::Network => Icon::Network,
        DriveKind::CdRom => Icon::Disc,
        _ => Icon::Drive,
    }
}

/// Lo que quita un disco: «Expulsar» o, en Linux, «Desmontar» los que no se desenchufan.
pub fn eject_item(m: &mut Menu, d: &Drive, acts: &mut Vec<Action>) {
    let text = match d.kind {
        DriveKind::Removable | DriveKind::CdRom => tr("Expulsar"),
        _ if luna_platform::computer_root().is_some() => tr("Desmontar"),
        _ => return,
    };
    if m.item(text, "") {
        acts.push(Action::Eject(d.root.clone()));
    }
}

/// Las secciones de la barra lateral que se muestran u ocultan desde su menú (L08).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Places,
    Bookmarks,
    Devices,
}

/// Cómo se llama un marcador en la barra lateral: su nombre, o el de la carpeta (L04).
pub fn bookmark_name(kf: &KnownFolders, b: &places::Bookmark) -> String {
    b.label.clone().unwrap_or_else(|| display_name(&located(Location::Dir(b.path.clone())), kf))
}

/// Lo que se hace con un lugar: abrirlo aquí, en una pestaña nueva o en el otro panel (L08).
fn open_items(m: &mut Menu, loc: &Location, acts: &mut Vec<Action>) {
    if m.item(tr("Abrir"), "") {
        acts.push(Action::Go(loc.clone()));
    }
    if m.item(tr("Abrir en pestaña nueva"), "") {
        acts.push(Action::GoNewTab(loc.clone()));
    }
    if m.item(tr("Abrir en el otro panel"), "") {
        acts.push(Action::GoOther(loc.clone()));
    }
}

/// Las secciones, con su casilla, al final del menú de cualquier parte de la barra lateral (L08).
/// `shown`: si se ven lugares, marcadores y dispositivos.
fn section_items(m: &mut Menu, shown: [bool; 3], acts: &mut Vec<Action>) {
    m.sep();
    if m.check(shown[0], tr("Mostrar lugares"), "") {
        acts.push(Action::Section(Section::Places));
    }
    if m.check(shown[1], tr("Mostrar marcadores"), "") {
        acts.push(Action::Section(Section::Bookmarks));
    }
    if m.check(shown[2], tr("Mostrar dispositivos"), "") {
        acts.push(Action::Section(Section::Devices));
    }
}

/// Lo que se dibuja delante del nombre de un sitio.
enum Lead {
    Icon(Icon),
    /// El de algo que aún no está: también el nombre va en gris.
    Faded(Icon),
    /// El punto de una etiqueta.
    Dot(Color32),
}

/// Las filas de los lugares: sus medidas y lo que necesitan para pintarse.
struct Rows<'a> {
    lk: Look,
    font: egui::FontId,
    icon: f32,
    height: f32,
    compact: bool,
    here: &'a Location,
    zones: &'a mut Vec<DropZone>,
}

impl Rows<'_> {
    fn row(&mut self, ui: &mut Ui, lead: Lead, label: &str, loc: Option<&Location>) -> Response {
        let lk = &self.lk;
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), self.height), Sense::click());
        let here = loc == Some(self.here);
        // Dónde se puede soltar algo: una carpeta, la Papelera, Destacados o una etiqueta (L07).
        if let Some(to @ (Location::Dir(_) | Location::Remote(_) | Location::Trash | Location::Starred | Location::Tag(_))) = loc {
            self.zones.push(DropZone { rect: r.intersect(ui.clip_rect()), to: to.clone() });
        }
        let p = ui.painter();
        let rad = lk.radius.min(7.0);
        if here {
            p.rect_filled(r, rad, lk.raised);
        } else if resp.hovered() {
            p.rect_filled(r, rad, mix(lk.pal.bg_dark, lk.raised, 0.6));
        }
        let inset = if self.compact { 0.0 } else { 8.0 };
        let at = pos2(r.left() + inset + self.icon * 0.5, r.center().y);
        let color = if matches!(lead, Lead::Faded(_)) { lk.muted } else { lk.fg };
        match lead {
            Lead::Faded(icon) => lineicons::draw(p, at, self.icon, icon, lk.muted),
            Lead::Icon(icon) => lineicons::draw(p, at, self.icon, icon, if here { lk.accent } else if self.compact { lk.fg } else { lk.muted }),
            Lead::Dot(color) => {
                p.circle_filled(at, self.icon * 0.32, color);
            }
        }
        let x = r.left() + self.icon + inset + 10.0;
        let (_, cut) = line(p, pos2(x, at.y), r.right() - x - 6.0, label, self.font.clone(), color);
        if cut { resp.on_hover_text(label) } else { resp }
    }

    /// Lo ocupado de un disco, en una barra bajo su nombre.
    fn usage(&self, ui: &Ui, row: Response, d: &Drive, iec: bool) {
        if d.total == 0 {
            return;
        }
        let (lk, r) = (&self.lk, row.rect);
        let used = (1.0 - d.free as f32 / d.total as f32).clamp(0.0, 1.0);
        let left = r.left() + self.icon + 18.0;
        let track = Rect::from_min_max(pos2(left, r.bottom() - 4.0), pos2((r.right() - 8.0).max(left + 10.0), r.bottom() - 2.0));
        ui.painter().rect_filled(track, 1.0, lk.border);
        let fill = Rect::from_min_size(track.min, vec2(track.width() * used, track.height()));
        ui.painter().rect_filled(fill, 1.0, if used > 0.9 { lk.pal.red } else { lk.accent });
        let mut tip = trf("%1 libres de %2", &[&format::size(d.free as i64, iec), &format::size(d.total as i64, iec)]);
        if cfg!(not(windows)) {
            // Su nombre no dice dónde está.
            tip = format!("{}\n{tip}", d.root.display());
        }
        row.on_hover_text(tip);
    }

    /// Una fila que lleva a `loc`: con clic, aquí; con el central, en otra pestaña.
    fn place(&mut self, ui: &mut Ui, lead: Lead, label: &str, loc: Location, acts: &mut Vec<Action>) -> Response {
        let resp = self.row(ui, lead, label, Some(&loc));
        if resp.clicked() {
            acts.push(Action::Go(loc));
        } else if resp.middle_clicked() {
            acts.push(Action::GoNewTab(loc));
        }
        resp
    }

    /// El nombre de un grupo de filas; dice dónde ha quedado.
    fn section(&self, ui: &mut Ui, name: &str) -> Rect {
        let h = (self.lk.size * 1.5).round();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + 8.0), Sense::hover());
        let label = if self.compact { name.to_uppercase() } else { name.to_owned() };
        ui.painter().text(pos2(r.left() + 8.0, r.bottom() - h * 0.5), Align2::LEFT_CENTER, label, self.lk.font(0.9), self.lk.muted);
        r
    }

    /// Lo que se ve en Marcadores cuando no hay ninguno: dónde soltar una carpeta (L06).
    fn drop_hint(&self, ui: &mut Ui, text: &str) -> Response {
        let lk = &self.lk;
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), self.height), Sense::click());
        let p = ui.painter();
        let b = r.shrink(1.0);
        let around = [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()];
        p.extend(egui::Shape::dashed_line(&around, Stroke::new(1.0, mix(lk.pal.bg_dark, lk.muted, 0.6)), 4.0, 3.0));
        lineicons::draw(p, pos2(r.left() + 8.0 + self.icon * 0.5, r.center().y), self.icon, Icon::Bookmark, lk.muted);
        let x = r.left() + self.icon + 18.0;
        let (_, cut) = line(p, pos2(x, r.center().y), r.right() - x - 6.0, text, self.font.clone(), lk.muted);
        if cut { resp.on_hover_text(text) } else { resp }
    }
}

impl LunaApp {
    /// La columna de iconos. Pinchar en el del panel que se ve lo esconde; en otro, lo enseña.
    pub fn rail(&mut self, ui: &mut Ui, rail: Rect, acts: &mut Vec<Action>) {
        let lk = self.look();
        let side = (rail.width() - 10.0).round();
        let mut y = rail.top() + 8.0;
        let tabs = [
            (0u8, Icon::Folder, "raíl-lugares", "Lugares"),
            (1, Icon::Search, "raíl-buscar", "Buscar (Ctrl+F)"),
            (2, Icon::Recent, "raíl-historial", "Historial de operaciones"),
        ];
        for (tab, icon, spot, tip) in tabs {
            let r = Rect::from_min_size(pos2(rail.left() + 5.0, y), vec2(side, side));
            let on = self.s.sidebar_visible && self.side_tab == tab;
            if r.bottom() > rail.bottom() {
                break;
            }
            crate::spots::mark(spot, r);
            let resp = flat_button(ui, &lk, r, Id::unique(("raíl", tab)), icon, on);
            if resp.clicked() {
                self.s.sidebar_visible = !on;
                self.side_tab = tab;
                self.search.focus = !on && tab == 1;
                self.touch_settings();
            }
            resp.on_hover_text(tr(tip));
            y += side + 6.0;
        }
        let git = Rect::from_min_size(pos2(rail.left() + 5.0, y), vec2(side, side));
        if git.bottom() <= rail.bottom() {
            self.sidebar_git_button(ui, &lk, git, acts);
            y += side + 6.0;
        }
        // Si no cabe debajo de los otros, los ajustes siguen en el menú.
        let gear = Rect::from_min_size(pos2(rail.left() + 5.0, rail.bottom() - side - 8.0), vec2(side, side));
        if gear.top() >= y {
            crate::spots::mark("raíl-ajustes", gear);
            let resp = flat_button(ui, &lk, gear, Id::unique("raíl-ajustes"), Icon::Gear, false);
            if resp.clicked() {
                acts.push(Action::Settings);
            }
            resp.on_hover_text(trf("%1 (%2)", &[&tr("Ajustes"), "Ctrl+,"]));
        }
    }

    fn sidebar_git_button(&self, ui: &mut Ui, lk: &Look, r: Rect, acts: &mut Vec<Action>) {
        crate::spots::mark("raíl-git", r);
        let response = flat_button(ui, lk, r, Id::unique("raíl-git"), Icon::Git, false);
        if response.clicked() {
            acts.push(Action::BrowseGit);
        }
        response.on_hover_text(tr("Ramas y commits de Git"));
    }

    /// El panel elegido en la columna, con su título.
    pub fn side_panel(&mut self, ui: &mut Ui, side: Rect, acts: &mut Vec<Action>) {
        let lk = self.look();
        let s = lk.size;
        let cur = self.pane().loc.dir().map(|d| d.to_path_buf());
        let searching = self.side_tab == 1;
        let compact = self.desktop_appearance();
        let history = self.side_tab == 2;
        let title = match self.side_tab {
            1 => tr("Buscar"),
            2 => tr("Historial de operaciones"),
            crate::transfers::TAB => tr("Transferencias"),
            _ => tr("Lugares"),
        };
        let title = if compact { title.to_uppercase() } else { title };
        let show_back = compact && self.side_tab != 0;
        let title_inset = if show_back { 34.0 } else if compact { 10.0 } else { 16.0 };
        let y = side.top() + s * 1.5;
        let head = ui.painter_at(side);
        if show_back {
            let back = Rect::from_center_size(pos2(side.left() + 17.0, y), vec2(s * 1.6, s * 1.6));
            let resp = flat_button(ui, &lk, back, Id::unique("volver-a-lugares"), Icon::ChevronLeft, false);
            if resp.clicked() {
                self.side_tab = 0;
            }
            resp.on_hover_text(tr("Lugares"));
        }
        let font = lk.font(if compact { 0.8 } else { 1.0 });
        let right = if compact && !searching {
            let size = vec2(s * 1.6, s * 1.6);
            let git = Rect::from_center_size(pos2(side.right() - s, y), size);
            let history_button = git.translate(vec2(-size.x, 0.0));
            self.sidebar_git_button(ui, &lk, git, acts);
            let response = flat_button(ui, &lk, history_button, Id::unique("historial-compacto"), Icon::Recent, history);
            if response.clicked() {
                self.side_tab = if history { 0 } else { 2 };
            }
            response.on_hover_text(tr("Historial de operaciones"));
            history_button.left()
        } else {
            side.right()
        };
        line(&head, pos2(side.left() + title_inset, y), right - side.left() - title_inset, &title, font.clone(), lk.muted);
        if let Some(root) = self.search.effective_root(cur.clone()).filter(|_| searching) {
            // En qué carpeta se busca.
            let name = display_name(&Location::Dir(root.clone()), &self.kf);
            let x = side.left() + title_inset + 14.0 + text_w(ui, &title, font);
            let (w, _) = line(&head, pos2(x, y), (side.right() - x - 10.0).max(10.0), &name, lk.bold(1.0), lk.pal.blue);
            let r = Rect::from_min_size(pos2(x, y - s * 0.8), vec2(w, s * 1.6));
            ui.interact(r, Id::unique("buscar-en"), Sense::hover()).on_hover_text(root.to_string_lossy());
        }
        let body = Rect::from_min_max(pos2(side.left(), side.top() + (s * if compact && !searching { 2.0 } else { 2.9 }).round()), side.max);
        let mut child = ui.new_child(UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)).id_salt(("panel-lateral", self.side_tab)));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        if searching {
            self.search_tab(&mut child, cur, acts);
        } else if self.side_tab == crate::transfers::TAB {
            egui::Frame::NONE.inner_margin(egui::Margin::same(7)).show(&mut child, |ui| self.transfers_panel(ui));
        } else if history {
            egui::Frame::NONE.inner_margin(egui::Margin::same(8)).show(&mut child, |ui| self.operations_panel(ui));
        } else {
            self.places(&mut child, acts);
        }
    }

    fn search_tab(&mut self, ui: &mut Ui, cur: Option<PathBuf>, acts: &mut Vec<Action>) {
        let lk = self.look();
        let mut asked = Vec::new();
        let cut = self.pane().cut.clone();
        if self.search.ui(ui, &lk, cur.as_deref(), &cut, &mut asked) {
            let root = self.search.effective_root(cur);
            self.search.start(root, self.s.show_hidden, self.waker.clone());
        }
        acts.extend(asked.into_iter().map(Action::Found));
    }

    /// El borde del panel: se arrastra para cambiar su ancho.
    pub fn side_grip(&mut self, ui: &mut Ui, side: Rect) {
        let lk = self.look();
        let right = self.s.sidebar_right;
        let x = if right { side.left() } else { side.right() };
        let resp = ui.interact(Rect::from_min_max(pos2(x - 3.0, side.top()), pos2(x + 3.0, side.bottom())), Id::unique("borde-lateral"), Sense::drag());
        crate::spots::mark("borde-lateral", resp.rect);
        let hot = resp.hovered() || resp.dragged();
        if hot {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if let Some(at) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
            let w = if right { side.right() - at.x } else { at.x - side.left() };
            self.side_w = (w / lk.k()).clamp(160.0, 700.0);
        }
        ui.painter().vline(x, side.y_range(), Stroke::new(1.0, if hot { lk.accent } else { lk.border }));
    }

    /// Los lugares de siempre, con su nombre: los de la barra lateral y los de la flecha del
    /// icono en la barra de ruta.
    pub fn known_places(&self) -> Vec<(String, Location)> {
        let kf = &self.kf;
        let mut v = vec![(tr("Carpeta personal"), Location::Dir(kf.home.clone()))];
        for (name, p) in [
            (tr("Escritorio"), &kf.desktop),
            (tr("Documentos"), &kf.documents),
            (tr("Descargas"), &kf.downloads),
            (tr("Música"), &kf.music),
            (tr("Imágenes"), &kf.pictures),
            (tr("Vídeos"), &kf.videos),
        ] {
            if let Some(p) = p {
                v.push((name, Location::Dir(p.clone())));
            }
        }
        v.push((tr("Recientes"), Location::Recent));
        v.push((tr("Destacados"), Location::Starred));
        v
    }

    /// Los lugares, las etiquetas en uso, los marcadores, los discos y las distribuciones de
    /// Linux, como la lista de la izquierda de «Abrir archivo» de Cid.
    fn places(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let lk = self.look();
        let kf = self.kf.clone();
        let here = self.pane().loc.clone();
        let known = self.known_places();
        let computer = self.computer_places();
        // La carpeta personal lleva su barra solo si está en otro disco que la raíz.
        let mut inside: Vec<Option<Drive>> = computer.iter().map(|(_, loc)| self.drive_holding(loc.dir()?).cloned()).collect();
        inside.dedup_by(|b, a| a.as_ref().map(|d| &d.root) == b.as_ref().map(|d| &d.root));
        let others: Vec<Drive> = self.other_drives().cloned().collect();
        let shown = [self.s.sidebar_places, self.s.sidebar_bookmarks, self.s.sidebar_devices];
        let visible = ui.max_rect();
        crate::spots::mark("barra-lugares", visible);
        // Su letra propia o la de la interfaz (los ajustes la dan en puntos tipográficos).
        let letter = if self.s.sidebar_font_pt > 0.0 { self.s.sidebar_font_pt as f32 * 4.0 / 3.0 } else { lk.size };
        let icon = (self.s.sidebar_icon_size as f32 * (letter / 14.0).max(1.0)).round();
        let compact = self.desktop_appearance();
        let spacing = self.s.sidebar_spacing.clamp(0, 2) as usize;
        let air = if compact { [3.0, 5.0, 11.0][spacing] } else { [7.0, 13.0, 19.0][spacing] };
        let mut rows = Rows {
            lk,
            font: egui::FontId::proportional(letter),
            icon,
            height: (icon + air).max(letter * 1.3 + air * 0.8).round(),
            compact,
            here: &here,
            zones: &mut self.drop_zones,
        };
        ScrollArea::vertical().id_salt("lugares").auto_shrink([false, false]).show(ui, |ui| {
            // Las filas, a 6 puntos de los bordes del panel.
            egui::Frame::NONE.inner_margin(egui::Margin { left: 6, right: 6, top: 0, bottom: 8 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if self.s.sidebar_places {
                    for (name, loc) in known {
                        let icon = place_icon(&loc, &kf);
                        let row = rows.place(ui, Lead::Icon(icon), &name, loc.clone(), acts);
                        menus::context(&lk, &row, |m| {
                            open_items(m, &loc, acts);
                            section_items(m, shown, acts);
                        });
                    }
                    let trash = rows.place(ui, Lead::Icon(Icon::Trash), &tr("Papelera"), Location::Trash, acts);
                    menus::context(&lk, &trash, |m| {
                        open_items(m, &Location::Trash, acts);
                        m.sep();
                        if m.item(tr("Vaciar la papelera"), "") {
                            acts.push(Action::EmptyTrash);
                        }
                        section_items(m, shown, acts);
                    });
                }
                let tags = places::tags_in_use(&self.s);
                if !tags.is_empty() {
                    rows.section(ui, &tr("Etiquetas"));
                    for n in tags {
                        let loc = Location::Tag(n);
                        let row = rows.place(ui, Lead::Dot(lk.pal.tag(n)), &tr(places::TAG_NAMES[n as usize]), loc.clone(), acts);
                        menus::context(&lk, &row, |m| {
                            open_items(m, &loc, acts);
                            section_items(m, shown, acts);
                        });
                    }
                }
                if self.s.sidebar_bookmarks {
                    // Se puede añadir una carpeta soltándola en toda la sección. Los archivos
                    // soltados sobre una fila entran en la carpeta de ese marcador.
                    let title = rows.section(ui, &tr("Marcadores"));
                    self.bookmark_zones.push(title.intersect(ui.clip_rect()));
                    let marks = self.bookmarks.items();
                    // Dónde queda cada fila, para la raya de dónde caería la arrastrada.
                    let mut rects = Vec::with_capacity(marks.len());
                    for b in &marks {
                        let loc = located(Location::Dir(b.path.clone()));
                        let name = bookmark_name(&kf, b);
                        let address = SmbAddress::from_unc(&b.path);
                        let row = if let Some(address) = &address {
                            let row = rows.row(ui, Lead::Icon(Icon::Network), &name, Some(&loc));
                            if row.clicked() || row.middle_clicked() {
                                acts.push(Action::Network(NetworkCommand::Connect { address: address.clone(), new_tab: row.middle_clicked() }));
                            }
                            row
                        } else {
                            let icon = if is_remote_path(&b.path) { Icon::Network } else { Icon::Bookmark };
                            rows.place(ui, Lead::Icon(icon), &name, loc.clone(), acts)
                        };
                        // Arrastrada, cambia de sitio (L05); con el dedo, la barra va detrás de él.
                        let row = row.interact(Sense::click_and_drag());
                        if by_touch(ui) {
                            if row.dragged() {
                                ui.scroll_with_delta_animation(row.drag_delta(), ScrollAnimation::none());
                            }
                        } else if row.drag_started_by(PointerButton::Primary) {
                            self.bookmark_drag = Some(b.path.clone());
                        }
                        rects.push(row.rect);
                        menus::context(&lk, &row, |m| {
                            match &address {
                                Some(address) => {
                                    if m.item(tr("Abrir"), "") {
                                        acts.push(Action::Network(NetworkCommand::Connect { address: address.clone(), new_tab: false }));
                                    }
                                    if m.item(tr("Abrir en pestaña nueva"), "") {
                                        acts.push(Action::Network(NetworkCommand::Connect { address: address.clone(), new_tab: true }));
                                    }
                                }
                                None => open_items(m, &loc, acts),
                            }
                            m.sep();
                            if m.item(tr("Renombrar marcador…"), "") {
                                acts.push(Action::RenameBookmark(b.path.clone()));
                            }
                            if m.item(tr("Quitar de marcadores"), "") {
                                acts.push(Action::RemoveBookmark(b.path.clone()));
                            }
                            section_items(m, shown, acts);
                        });
                    }
                    bookmark_drag(ui, &lk, &mut self.bookmark_drag, visible, &marks, &rects, acts);
                    // El hueco: con la lista vacía, dice para qué sirve.
                    let gap = if marks.is_empty() {
                        rows.drop_hint(ui, &tr("Arrastra carpetas aquí"))
                    } else {
                        ui.allocate_exact_size(vec2(ui.available_width(), (rows.height * 0.5).round()), Sense::click()).1
                    };
                    crate::spots::mark("hueco-marcadores", gap.rect);
                    self.bookmark_zones.push(gap.rect.intersect(ui.clip_rect()));
                    self.bookmark_section = Some(title.union(gap.rect).intersect(ui.clip_rect()));
                    menus::context(&lk, &gap, |m| section_items(m, shown, acts));
                }
                if !self.s.sidebar_devices {
                    network_rows(ui, &mut rows, &self.network, &self.bookmarks, (&self.servers.open(), &self.nearby.list), shown, acts);
                    return;
                }
                let iec = self.s.size_iec;
                rows.section(ui, &tr("Este equipo"));
                for (i, (name, loc)) in computer.into_iter().enumerate() {
                    let row = rows.place(ui, Lead::Icon(place_icon(&loc, &kf)), &name, loc.clone(), acts);
                    menus::context(&lk, &row, |m| {
                        open_items(m, &loc, acts);
                        m.sep();
                        if loc.dir().is_some() && m.item(tr("Propiedades"), "") {
                            acts.push(Action::PropertiesOf(loc.dir().map(Path::to_path_buf).into_iter().collect()));
                        }
                        section_items(m, shown, acts);
                    });
                    if let Some(Some(d)) = inside.get(i) {
                        rows.usage(ui, row, d, iec);
                    }
                }
                for d in &others {
                    let loc = Location::Dir(d.root.clone());
                    let row = rows.place(ui, Lead::Icon(drive_icon(d.kind)), &drive_name(d), loc.clone(), acts);
                    menus::context(&lk, &row, |m| {
                        open_items(m, &loc, acts);
                        m.sep();
                        eject_item(m, d, acts);
                        m.sep();
                        if m.item(tr("Propiedades"), "") {
                            let root = vec![d.root.clone()];
                            acts.push(if cfg!(windows) { Action::WindowsProperties(root) } else { Action::PropertiesOf(root) });
                        }
                        section_items(m, shown, acts);
                    });
                    rows.usage(ui, row, d, iec);
                }
                for v in &self.volumes {
                    let row = rows.row(ui, Lead::Faded(drive_icon(v.kind)), &volume_name(v), None);
                    if row.clicked() || row.middle_clicked() {
                        acts.push(Action::Mount(v.clone(), row.middle_clicked()));
                    }
                    menus::context(&lk, &row, |m| {
                        if m.item(tr("Montar y abrir"), "") {
                            acts.push(Action::Mount(v.clone(), false));
                        }
                        if m.item(tr("Abrir en pestaña nueva"), "") {
                            acts.push(Action::Mount(v.clone(), true));
                        }
                        section_items(m, shown, acts);
                    });
                    let size = format::size(v.total as i64, iec);
                    row.on_hover_text(if v.locked { trf("Cifrado y sin montar: %1", &[&size]) } else { trf("Sin montar: %1", &[&size]) });
                }
                if !self.wsl.is_empty() {
                    // Las distribuciones de WSL (WIN32-29).
                    rows.section(ui, &tr("Linux"));
                    for w in &self.wsl {
                        let path = w.to_string_lossy();
                        let name = path.trim_end_matches('\\').rsplit('\\').next().unwrap_or_default().to_string();
                        let loc = Location::Dir(w.clone());
                        let row = rows.place(ui, Lead::Icon(Icon::Drive), &name, loc.clone(), acts).on_hover_text(path);
                        menus::context(&lk, &row, |m| {
                            open_items(m, &loc, acts);
                            section_items(m, shown, acts);
                        });
                    }
                }
                network_rows(ui, &mut rows, &self.network, &self.bookmarks, (&self.servers.open(), &self.nearby.list), shown, acts);
            });
            // Lo que queda debajo de las filas: su menú solo tiene las secciones (L08), y soltar
            // carpetas ahí también las marca (L06).
            let rest = ui.allocate_response(vec2(ui.available_width(), (visible.bottom() - ui.cursor().top()).max(24.0)), Sense::click());
            self.bookmark_zones.push(rest.rect.intersect(ui.clip_rect()));
            menus::context(&lk, &rest, |m| section_items(m, shown, acts));
        });
    }
}

/// Mientras se arrastra un marcador, una raya enseña dónde caería; al soltarlo se queda ahí, y
/// con Esc o soltando fuera de la barra no se toca (L05). Como el orden de la cabecera.
fn bookmark_drag(ui: &Ui, lk: &Look, drag: &mut Option<PathBuf>, panel: Rect, marks: &[places::Bookmark], rows: &[Rect], acts: &mut Vec<Action>) {
    let Some(path) = drag.clone() else { return };
    let (at, down, released, esc) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down(), i.pointer.primary_released(), i.key_pressed(Key::Escape)));
    let from = marks.iter().position(|b| same_path(&b.path, &path));
    // El hueco en el que caería: cuántos marcadores quedan por encima del puntero.
    let gap = at.filter(|at| panel.contains(*at)).map(|at| rows.iter().filter(|r| r.center().y < at.y).count());
    if down && !esc {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if let (Some(from), Some(gap)) = (from, gap) {
            ui.painter().rect_filled(rows[from], lk.radius.min(7.0), alpha(lk.accent, 30));
            let y = rows.get(gap).map_or_else(|| rows[rows.len() - 1].bottom() + 1.0, |r| r.top() - 1.0);
            ui.painter().hline(rows[from].x_range(), y, Stroke::new(2.0, lk.accent));
        }
        return;
    }
    *drag = None;
    let (Some(from), Some(gap)) = (from, gap) else { return };
    // Encima o debajo de sí mismo se queda donde está.
    if released && !esc && gap != from && gap != from + 1 {
        acts.push(Action::MoveBookmark { path, before: marks.get(gap).map(|b| b.path.clone()) });
    }
}

#[allow(clippy::too_many_arguments)]
fn network_rows(ui: &mut Ui, rows: &mut Rows<'_>, network: &crate::network::Network, bookmarks: &places::Bookmarks, (servers, nearby): (&[Server], &[Neighbour]), shown: [bool; 3], acts: &mut Vec<Action>) {
    rows.section(ui, &tr("Red"));
    for share in &network.shares {
        let loc = Location::Dir(share.path().to_path_buf());
        let name = share.unc.to_string_lossy();
        let row = rows.place(ui, Lead::Icon(Icon::Network), &name, loc.clone(), acts);
        menus::context(&rows.lk, &row, |m| {
            open_items(m, &loc, acts);
            m.sep();
            if !bookmarks.contains(&share.unc) && m.item(tr("Añadir a marcadores"), "") {
                acts.push(Action::AddBookmark(share.unc.clone()));
            }
            if m.item_if(!network.busy, tr("Desconectar"), "") {
                acts.push(Action::Network(NetworkCommand::Disconnect(share.clone())));
            }
            section_items(m, shown, acts);
        });
        if let Some(drive) = &share.drive {
            row.on_hover_text(format!("{name} ({})", drive.display()));
        }
    }
    // Los servidores SFTP y FTP en los que se ha entrado.
    for server in servers {
        let at = RemoteLocation::new(server.clone(), "");
        let loc = Location::Remote(at.clone());
        let name = format!("{} ({})", server.authority(), server.protocol.scheme().to_uppercase());
        let row = rows.place(ui, Lead::Icon(Icon::Network), &name, loc.clone(), acts);
        menus::context(&rows.lk, &row, |m| {
            open_items(m, &loc, acts);
            m.sep();
            if !bookmarks.contains(&at.to_path()) && m.item(tr("Añadir a marcadores"), "") {
                acts.push(Action::AddBookmark(at.to_path()));
            }
            if m.item(tr("Desconectar"), "") {
                acts.push(Action::Server(ServerCommand::Disconnect(server.clone())));
            }
            section_items(m, shown, acts);
        });
    }
    // Los que se anuncian en la red local y en los que aún no se ha entrado.
    for found in nearby.iter().filter(|n| !servers.contains(&n.server)) {
        let at = RemoteLocation::new(found.server.clone(), "");
        let row = rows.row(ui, Lead::Icon(Icon::Network), &found.name, None);
        if row.clicked() || row.middle_clicked() {
            acts.push(Action::Server(ServerCommand::Connect { at: at.clone(), new_tab: row.middle_clicked() }));
        }
        menus::context(&rows.lk, &row, |m| {
            if m.item(tr("Abrir"), "") {
                acts.push(Action::Server(ServerCommand::Connect { at: at.clone(), new_tab: false }));
            }
            if m.item(tr("Abrir en pestaña nueva"), "") {
                acts.push(Action::Server(ServerCommand::Connect { at: at.clone(), new_tab: true }));
            }
            section_items(m, shown, acts);
        });
        row.on_hover_text(at.uri());
    }
    let text = if network.busy { tr("Operación de red en curso…") } else { tr("Conectar a un servidor…") };
    let row = rows.row(ui, Lead::Icon(Icon::Network), &text, None);
    if row.clicked() && !network.busy {
        acts.push(Action::Network(NetworkCommand::Dialog));
    }
    menus::context(&rows.lk, &row, |m| {
        if m.item(tr("Actualizar"), "") {
            acts.push(Action::Network(NetworkCommand::Refresh));
        }
        section_items(m, shown, acts);
    });
}
