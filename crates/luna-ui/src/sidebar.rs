//! La barra lateral, como la de Cid: pegada al borde, una columna de iconos que siempre está
//! (Lugares, Buscar y, abajo, Ajustes) y, a su lado, el panel elegido, que se puede esconder y
//! se estira por su borde.

use crate::app::{display_name, drive_name, Action, DropZone, LunaApp};
use crate::lineicons::{self, Icon};
use crate::menus;
use crate::search_panel::SearchRequest;
use crate::theme::mix;
use crate::widgets::{flat_button, line, text_w, Look};
use egui::{pos2, vec2, Align, Align2, Color32, CursorIcon, Id, Layout, Rect, Response, ScrollArea, Sense, Stroke, Ui, UiBuilder};
use luna_core::i18n::{tr, trf};
use luna_core::places::{self, path_key, same_path};
use luna_core::{format, Location};
use luna_platform::{DriveKind, KnownFolders};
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

/// ¿Se puede expulsar un disco así?
pub fn ejectable(kind: DriveKind) -> bool {
    matches!(kind, DriveKind::Removable | DriveKind::CdRom)
}

/// Lo que se dibuja delante del nombre de un sitio.
enum Lead {
    Icon(Icon),
    /// El punto de una etiqueta.
    Dot(Color32),
}

/// Las filas de los lugares: sus medidas y lo que necesitan para pintarse.
struct Rows<'a> {
    lk: Look,
    font: egui::FontId,
    icon: f32,
    height: f32,
    here: &'a Location,
    zones: &'a mut Vec<DropZone>,
}

impl Rows<'_> {
    /// Una fila que lleva a `loc`: con clic, aquí; con el central, en otra pestaña.
    fn place(&mut self, ui: &mut Ui, lead: Lead, label: &str, loc: Location, acts: &mut Vec<Action>) -> Response {
        let lk = &self.lk;
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), self.height), Sense::click());
        let here = loc == *self.here;
        if let Location::Dir(d) = &loc {
            self.zones.push(DropZone { rect: r.intersect(ui.clip_rect()), dir: d.clone() });
        }
        let p = ui.painter();
        let rad = lk.radius.min(7.0);
        if here {
            p.rect_filled(r, rad, lk.raised);
        } else if resp.hovered() {
            p.rect_filled(r, rad, mix(lk.pal.bg_dark, lk.raised, 0.6));
        }
        let at = pos2(r.left() + 8.0 + self.icon * 0.5, r.center().y);
        match lead {
            Lead::Icon(icon) => lineicons::draw(p, at, self.icon, icon, if here { lk.accent } else { lk.muted }),
            Lead::Dot(color) => {
                p.circle_filled(at, self.icon * 0.32, color);
            }
        }
        let x = r.left() + self.icon + 18.0;
        let (_, cut) = line(p, pos2(x, at.y), r.right() - x - 6.0, label, self.font.clone(), lk.fg);
        if resp.clicked() {
            acts.push(Action::Go(loc));
        } else if resp.middle_clicked() {
            acts.push(Action::GoNewTab(loc));
        }
        if cut {
            return resp.on_hover_text(label);
        }
        resp
    }

    /// El nombre de un grupo de filas.
    fn section(&self, ui: &mut Ui, name: &str) {
        let h = (self.lk.size * 1.5).round();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + 8.0), Sense::hover());
        ui.painter().text(pos2(r.left() + 8.0, r.bottom() - h * 0.5), Align2::LEFT_CENTER, name, self.lk.font(0.9), self.lk.muted);
    }
}

impl LunaApp {
    /// La columna de iconos. Pinchar en el del panel que se ve lo esconde; en otro, lo enseña.
    pub fn rail(&mut self, ui: &mut Ui, rail: Rect, acts: &mut Vec<Action>) {
        let lk = self.look();
        let side = (rail.width() - 10.0).round();
        let mut y = rail.top() + 8.0;
        let tabs = [(0u8, Icon::Folder, tr("Lugares")), (1, Icon::Search, tr("Buscar (Ctrl+F)"))];
        for (tab, icon, tip) in tabs {
            let r = Rect::from_min_size(pos2(rail.left() + 5.0, y), vec2(side, side));
            let on = self.s.sidebar_visible && self.side_tab == tab;
            crate::spots::mark(if tab == 0 { "raíl-lugares" } else { "raíl-buscar" }, r);
            let resp = flat_button(ui, &lk, r, Id::unique(("raíl", tab)), icon, on);
            if resp.clicked() {
                self.s.sidebar_visible = !on;
                self.side_tab = tab;
                self.search.focus = !on && tab == 1;
                self.touch_settings();
            }
            resp.on_hover_text(tip);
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

    /// El panel elegido en la columna, con su título.
    pub fn side_panel(&mut self, ui: &mut Ui, side: Rect, acts: &mut Vec<Action>) {
        let lk = self.look();
        let s = lk.size;
        let cur = self.pane().loc.dir().map(|d| d.to_path_buf());
        let searching = self.side_tab == 1;
        let title = if searching { tr("Buscar") } else { tr("Lugares") };
        let y = side.top() + s * 1.5;
        let head = ui.painter_at(side);
        head.text(pos2(side.left() + 16.0, y), Align2::LEFT_CENTER, &title, lk.font(1.0), lk.muted);
        if let Some(root) = self.search.effective_root(cur.clone()).filter(|_| searching) {
            // En qué carpeta se busca.
            let name = display_name(&Location::Dir(root.clone()), &self.kf);
            let x = side.left() + 30.0 + text_w(ui, &title, lk.font(1.0));
            let (w, _) = line(&head, pos2(x, y), (side.right() - x - 10.0).max(10.0), &name, lk.bold(1.0), lk.pal.blue);
            let r = Rect::from_min_size(pos2(x, y - s * 0.8), vec2(w, s * 1.6));
            ui.interact(r, Id::unique("buscar-en"), Sense::hover()).on_hover_text(root.to_string_lossy());
        }
        let body = Rect::from_min_max(pos2(side.left(), side.top() + (s * 2.9).round()), side.max);
        let mut child = ui.new_child(UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)).id_salt(("panel-lateral", self.side_tab)));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        if searching {
            self.search_tab(&mut child, cur, acts);
        } else {
            self.places(&mut child, acts);
        }
    }

    fn search_tab(&mut self, ui: &mut Ui, cur: Option<PathBuf>, acts: &mut Vec<Action>) {
        let lk = self.look();
        let mut asked = Vec::new();
        if self.search.ui(ui, &lk, cur.as_deref(), &mut asked) {
            let root = self.search.effective_root(cur);
            self.search.start(root, self.s.show_hidden, self.waker.clone());
        }
        for r in asked {
            match r {
                SearchRequest::Open(p) => acts.push(Action::Open(vec![p])),
                SearchRequest::Reveal(p) => acts.push(Action::ShowInFolder(p)),
                SearchRequest::OpenWith(p) => acts.push(Action::OpenWith(p)),
                SearchRequest::Properties(p) => acts.push(Action::PropertiesOf(vec![p])),
                SearchRequest::CopyPath(p) => {
                    ui.ctx().copy_text(p.to_string_lossy().into_owned());
                    self.set_status(tr("Ruta copiada"));
                }
            }
        }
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
        // Su letra propia o la de la interfaz (los ajustes la dan en puntos tipográficos).
        let letter = if self.s.sidebar_font_pt > 0.0 { self.s.sidebar_font_pt as f32 * 4.0 / 3.0 } else { lk.size };
        let icon = (self.s.sidebar_icon_size as f32 * (letter / 14.0).max(1.0)).round();
        let air = [7.0, 13.0, 19.0][self.s.sidebar_spacing.clamp(0, 2) as usize];
        let mut rows = Rows {
            lk,
            font: egui::FontId::proportional(letter),
            icon,
            height: (icon + air).max(letter * 1.3 + air * 0.8).round(),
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
                        rows.place(ui, Lead::Icon(icon), &name, loc, acts);
                    }
                    let trash = rows.place(ui, Lead::Icon(Icon::Trash), &tr("Papelera"), Location::Trash, acts);
                    menus::context(&lk, &trash, |m| {
                        if m.item(tr("Vaciar la papelera"), "") {
                            acts.push(Action::EmptyTrash);
                        }
                    });
                }
                let tags = places::tags_in_use(&self.s);
                if !tags.is_empty() {
                    rows.section(ui, &tr("Etiquetas"));
                    for n in tags {
                        rows.place(ui, Lead::Dot(lk.pal.tag(n)), &tr(places::TAG_NAMES[n as usize]), Location::Tag(n), acts);
                    }
                }
                if self.s.sidebar_bookmarks && !self.bookmarks.items().is_empty() {
                    rows.section(ui, &tr("Marcadores"));
                    for b in self.bookmarks.items() {
                        let loc = Location::Dir(b.path.clone());
                        let name = b.label.clone().unwrap_or_else(|| display_name(&loc, &kf));
                        let row = rows.place(ui, Lead::Icon(Icon::Bookmark), &name, loc.clone(), acts);
                        menus::context(&lk, &row, |m| {
                            if m.item(tr("Abrir en pestaña nueva"), "") {
                                acts.push(Action::GoNewTab(loc));
                            }
                            if m.item(tr("Quitar de marcadores"), "") {
                                acts.push(Action::RemoveBookmark(b.path.clone()));
                            }
                        });
                    }
                }
                if !self.s.sidebar_devices {
                    return;
                }
                rows.section(ui, &tr("Este equipo"));
                rows.place(ui, Lead::Icon(Icon::Computer), &tr("Este equipo"), Location::Computer, acts);
                for d in &self.drives {
                    let loc = Location::Dir(d.root.clone());
                    let row = rows.place(ui, Lead::Icon(drive_icon(d.kind)), &drive_name(d), loc.clone(), acts);
                    menus::context(&lk, &row, |m| {
                        if m.item(tr("Abrir en pestaña nueva"), "") {
                            acts.push(Action::GoNewTab(loc));
                        }
                        if ejectable(d.kind) && m.item(tr("Expulsar"), "") {
                            acts.push(Action::Eject(d.root.clone()));
                        }
                        m.sep();
                        if m.item(tr("Propiedades"), "") {
                            acts.push(Action::WindowsProperties(vec![d.root.clone()]));
                        }
                    });
                    if d.total > 0 {
                        // Lo ocupado, en una barra bajo el nombre.
                        let used = (1.0 - d.free as f32 / d.total as f32).clamp(0.0, 1.0);
                        let r = row.rect;
                        let track = Rect::from_min_max(pos2(r.left() + icon + 18.0, r.bottom() - 4.0), pos2((r.right() - 8.0).max(r.left() + icon + 28.0), r.bottom() - 2.0));
                        ui.painter().rect_filled(track, 1.0, lk.border);
                        let fill = Rect::from_min_size(track.min, vec2(track.width() * used, track.height()));
                        ui.painter().rect_filled(fill, 1.0, if used > 0.9 { lk.pal.red } else { lk.accent });
                        let iec = self.s.size_iec;
                        row.on_hover_text(trf("%1 libres de %2", &[&format::size(d.free as i64, iec), &format::size(d.total as i64, iec)]));
                    }
                }
                if !self.wsl.is_empty() {
                    // Las distribuciones de WSL (WIN32-29).
                    rows.section(ui, &tr("Linux"));
                    for w in &self.wsl {
                        let path = w.to_string_lossy();
                        let name = path.trim_end_matches('\\').rsplit('\\').next().unwrap_or_default().to_string();
                        rows.place(ui, Lead::Icon(Icon::Drive), &name, Location::Dir(w.clone()), acts).on_hover_text(path);
                    }
                }
            });
        });
    }
}
