//! Ajustes, como los de Cid: el marco de las subventanas, las páginas en botones arriba con
//! el buscador «Buscar en Ajustes» a la derecha, en Apariencia sus secciones en una columna
//! a la izquierda, y abajo «Se guarda al momento · Esc: cerrar» y «Cerrar». Todo se aplica
//! en caliente.

use crate::app::{Action, LunaApp};
use crate::lineicons::{self, Icon};
use crate::theme::alpha;
use crate::widgets::{self, Look};
use egui::{pos2, vec2, Align, Align2, Layout, Rect, RichText, Sense, Stroke, Ui};
use luna_core::i18n::tr;
use luna_core::settings::TransferIndicator;
use std::time::Instant;

pub const PAGES: [&str; 6] = ["Vista", "Apariencia", "Barra lateral", "Comportamiento", "Miniaturas", "Terminal"];

/// Las secciones de Apariencia, con su icono.
pub const APPEARANCE_SECTIONS: [(&str, Icon); 4] = [("Tema y colores", Icon::Eye), ("Texto e idioma", Icon::Edit), ("Ventana", Icon::Split), ("Barra superior", Icon::Gear)];

/// Todas las opciones de Ajustes, para buscarlas: (página, sección de Apariencia, texto).
/// Una prueba mira que no falte ninguna de las que se dibujan.
pub const INDEX: &[(u8, u8, &str)] = &[
    (0, 0, "Mostrar archivos ocultos"),
    (0, 0, "Mostrar también los archivos de sistema protegidos"),
    (0, 0, "Carpetas primero"),
    (0, 0, "Tamaños en KiB, MiB… (base 1024)"),
    (0, 0, "Contar los elementos de las carpetas"),
    (0, 0, "Medir lo que ocupan las carpetas en las vistas de lista"),
    (0, 0, "Formato de fecha"),
    (0, 0, "Agrupar (vista de iconos)"),
    (1, 0, "Tema"),
    (1, 0, "Claro u oscuro"),
    (1, 0, "Color de acento"),
    (1, 0, "Temas propios"),
    (1, 1, "Tipografía de la interfaz"),
    (1, 1, "Tipografía monoespaciada"),
    (1, 1, "Tamaño de letra de la interfaz"),
    (1, 1, "Tamaño de letra monoespaciada"),
    (1, 1, "Letra de las vistas"),
    (1, 1, "Idioma"),
    (1, 2, "Redondez de las esquinas"),
    (1, 2, "Posición de los botones"),
    (1, 2, "Botones de la ventana"),
    (1, 2, "Iconos de los archivos"),
    (1, 3, "Estilo de la barra"),
    (1, 3, "Tamaño de los iconos"),
    (1, 3, "Botón de Luna"),
    (1, 3, "Orden de los botones"),
    (2, 0, "Mostrar la barra lateral"),
    (2, 0, "A la derecha"),
    (2, 0, "Lugares"),
    (2, 0, "Marcadores"),
    (2, 0, "Este equipo"),
    (2, 0, "Tamaño de los iconos"),
    (2, 0, "Espaciado"),
    (3, 0, "Abrir las carpetas y las unidades con Luna"),
    (3, 0, "Abrir Luna con Win+E"),
    (3, 0, "Abrir en una pestaña de la ventana que ya está abierta"),
    (3, 0, "Abrir con un solo clic"),
    (3, 0, "Clic central en una carpeta: pestaña nueva"),
    (3, 0, "Preguntar antes de mover a la papelera"),
    (3, 0, "Preguntar antes de eliminar definitivamente"),
    (3, 0, "Caducidad de la papelera"),
    (3, 0, "Recordar las pestañas al cerrar"),
    (3, 0, "En la vista previa de una canción, escuchar 30 segundos de la mitad"),
    (3, 0, "Transferencias"),
    (3, 0, "Repositorios git de confianza"),
    (4, 0, "Mostrar miniaturas"),
    (4, 0, "Tamaño máximo de las imágenes y los PDF"),
    (4, 0, "De vídeos y carátulas de música"),
    (4, 0, "De PDF y documentos de Office"),
    (4, 0, "De libros, cómics y tipos de letra"),
    (5, 0, "Intérprete"),
    (5, 0, "Orden del intérprete"),
    (5, 0, "Al hacer clic en un archivo, escribir su nombre en el terminal"),
    (5, 0, "Al cambiar de carpeta en el terminal, ir también a ella"),
    (5, 0, "Alto del terminal"),
    (5, 0, "Terminal externo (Mayús+F4)"),
];

/// Minúsculas y sin tildes, para buscar.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// Las opciones que casan con todas las palabras buscadas (en español o traducidas).
pub fn search(query: &str) -> Vec<(u8, u8, &'static str)> {
    let words: Vec<String> = fold(query).split_whitespace().map(String::from).collect();
    INDEX
        .iter()
        .copied()
        .filter(|e| cfg!(windows) || e.2 != "Abrir Luna con Win+E")
        .filter(|(page, sec, text)| {
            let mut hay = format!("{text} {} {}", tr(text), tr(PAGES[*page as usize]));
            if *page == 1 {
                hay.push(' ');
                hay.push_str(&tr(APPEARANCE_SECTIONS[*sec as usize].0));
            }
            let hay = fold(&hay);
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}

/// Las filas de una página: la etiqueta en su columna y el control a su derecha (si la
/// etiqueta no cabe, sigue en otra línea; si el control no cabe, también). Con poco ancho
/// (`stacked`), la etiqueta va encima del control. La opción buscada se ilumina un momento
/// y se lleva a la vista.
pub struct Rows {
    pub lk: Look,
    pub label_w: f32,
    pub stacked: bool,
    pub flash: Option<(String, f32)>,
    pub scrolled: bool,
}

/// Una fila: los controles en su columna (a `w` del borde) y la etiqueta a su izquierda,
/// centrada en la primera línea de los controles. Devuelve también lo que ocupa.
fn beside<R>(ui: &mut Ui, lk: &Look, w: f32, label: &str, add: impl FnOnce(&mut Ui) -> R) -> (R, Rect) {
    let at = ui.cursor().min;
    let g = ui.painter().layout(label.to_string(), lk.font(1.0), lk.fg, (w - 14.0).max(40.0));
    let (bh, gh) = (lk.bh(), g.size().y);
    // Con una etiqueta de varias líneas, los controles bajan hasta su mitad.
    let top = at.y + ((gh - bh) * 0.5).max(0.0);
    let left = at.x + w + ui.spacing().item_spacing.x;
    let room = Rect::from_min_max(pos2(left, top), pos2(ui.max_rect().right().max(left + 40.0), top + bh));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(Layout::left_to_right(Align::Center).with_main_wrap(true)));
    let r = add(&mut c);
    let ctl = c.min_rect();
    let mid = if ctl.height() < bh * 1.7 { ctl.center().y } else { top + bh * 0.5 };
    let text = pos2(at.x, (mid - gh * 0.5).max(at.y));
    ui.painter().galley(text, g, lk.fg);
    let rect = Rect::from_min_max(at, pos2(ctl.right(), ctl.bottom().max(text.y + gh).max(at.y + bh)));
    ui.advance_cursor_after_rect(rect);
    (r, rect)
}

impl Rows {
    fn lit(&mut self, ui: &mut Ui, keys: &[&str], slot: egui::layers::ShapeIdx, rect: Rect) {
        let Some((want, k)) = &self.flash else { return };
        if !keys.iter().any(|t| !t.is_empty() && *t == want.as_str()) {
            return;
        }
        let r = Rect::from_min_max(pos2(rect.left() - 12.0, rect.top() - 3.0), pos2(ui.max_rect().right(), rect.bottom() + 3.0));
        ui.painter().set(slot, egui::Shape::rect_filled(r, self.lk.radius, alpha(self.lk.accent, (0.22 * k * 255.0) as u8)));
        if !self.scrolled {
            ui.scroll_to_rect(r, Some(Align::Center));
            self.scrolled = true;
        }
    }

    /// La etiqueta y lo suyo: al lado o, con poco ancho, debajo.
    fn place<R>(&self, ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> (R, Rect) {
        let lk = self.lk;
        if !self.stacked {
            return beside(ui, &lk, self.label_w, &tr(label), add);
        }
        let r = ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if !label.is_empty() {
                ui.add(egui::Label::new(RichText::new(tr(label)).font(lk.font(1.0)).color(lk.fg)).wrap());
            }
            ui.horizontal_wrapped(add).inner
        });
        (r.inner, r.response.rect)
    }

    /// Una fila con su etiqueta y su control.
    pub fn row<R>(&mut self, ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui, &Look) -> R) -> R {
        let slot = ui.painter().add(egui::Shape::Noop);
        let lk = self.lk;
        let (r, rect) = self.place(ui, label, |ui| add(ui, &lk));
        self.lit(ui, &[label], slot, rect);
        r
    }

    /// Una casilla en la columna de los controles; `group`, si no está vacío, a su izquierda.
    pub fn check(&mut self, ui: &mut Ui, group: &str, text: &str, v: &mut bool) -> bool {
        let slot = ui.painter().add(egui::Shape::Noop);
        let lk = self.lk;
        let (changed, rect) = self.place(ui, group, |ui| widgets::checkbox(ui, &lk, v, &tr(text)).changed());
        self.lit(ui, &[group, text], slot, rect);
        changed
    }

    /// Una nota en gris debajo de los controles.
    pub fn note(&mut self, ui: &mut Ui, text: &str) {
        let lk = self.lk;
        ui.horizontal(|ui| {
            if !self.stacked {
                ui.add_space(self.label_w + ui.spacing().item_spacing.x);
            }
            ui.add(egui::Label::new(RichText::new(tr(text)).font(lk.font(0.9)).color(lk.muted)).wrap());
        });
    }
}

/// Lo que lista el desplegable de las páginas cuando no caben sus botones: cada página y,
/// en Apariencia, cada sección («Apariencia › Tema y colores»).
pub fn compact_entries() -> Vec<(usize, u8, String)> {
    let mut v = Vec::new();
    for (i, page) in PAGES.iter().enumerate() {
        if i == 1 {
            v.extend(APPEARANCE_SECTIONS.iter().enumerate().map(|(s, (name, _))| (i, s as u8, format!("{} › {}", tr(page), tr(name)))));
        } else {
            v.push((i, 0, tr(page)));
        }
    }
    v
}

/// Los pasos del tamaño máximo de las miniaturas (MB).
const MAX_MB: [i64; 11] = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000];

/// El paso siguiente (`d` = 1), el anterior (−1) o el de serie (0) del tamaño máximo.
fn step_mb(cur: i64, d: i32) -> i64 {
    match d {
        0 => 50,
        1 => MAX_MB.iter().copied().find(|m| *m > cur).unwrap_or(MAX_MB[MAX_MB.len() - 1]),
        _ => MAX_MB.iter().rev().copied().find(|m| *m < cur).unwrap_or(MAX_MB[0]),
    }
}

impl LunaApp {
    /// La ventana de Ajustes. Devuelve `false` al cerrarse.
    ///
    /// Tiene el tamaño de la de Cid (960 de ancho y unas quince filas de alto) a la escala de
    /// la letra, recortado a la ventana de Luna; lo de dentro se recoloca con el tamaño: si los
    /// botones de las páginas no caben, la página se elige en un desplegable; las secciones
    /// de Apariencia pasan de columna a botones y las filas ponen la etiqueta encima.
    pub(crate) fn settings_dialog(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) -> bool {
        let lk = self.look();
        let k = lk.k();
        let bh = lk.bh();
        let before = self.s.clone();
        // Esc cierra antes un desplegable abierto que la ventana.
        let pages_id = egui::Id::unique("luna-ajustes-paginas");
        let pages_open = ctx.data(|d| d.get_temp::<bool>(pages_id).unwrap_or(false));
        let drop_open = self.theme_drop || self.winbtn_drop || self.font_pick.is_some() || pages_open || self.header_edit.busy();
        let row_h = (lk.size * 2.9).round();
        let size = vec2(960.0 * k, 70.0 + bh + 24.0 + 15.5 * row_h + bh + 62.0);
        // Lo que hay que iluminar: la opción buscada, durante 1,8 s.
        let flash = self.settings_flash.as_ref().map(|(t, at, _)| (t.clone(), (1.0 - at.elapsed().as_secs_f32() / 1.8).clamp(0.0, 1.0))).filter(|f| f.1 > 0.0);
        if flash.is_some() {
            ctx.request_repaint();
        } else {
            self.settings_flash = None;
        }
        let mut rows = Rows { lk, label_w: 0.0, stacked: false, flash, scrolled: self.settings_flash.as_ref().is_some_and(|f| f.2) };
        let mut close = false;
        let title = tr("Ajustes");
        let shown = widgets::modal_fixed(ctx, "ajustes", &lk, size, &title, |ui, rect| {
            // Las páginas, en botones (las de Cid) y el buscador a su derecha; si no caben en
            // una fila, un desplegable elige la página (y en Apariencia, la sección) y el
            // buscador ocupa el resto.
            let gap = 10.0;
            let searching = !self.settings_query.trim().is_empty();
            let names: Vec<String> = PAGES.iter().map(|n| tr(n)).collect();
            let widths: Vec<f32> = names.iter().map(|n| widgets::text_w(ui, n, lk.bold(1.0)) + 30.0).collect();
            let total = widths.iter().sum::<f32>() + gap * (names.len() - 1) as f32;
            let compact = total + gap + 150.0 * k > rect.width();
            let mut y = rect.top();
            let mut pick: Option<(usize, u8)> = None;
            let x = if !compact {
                ui.data_mut(|d| d.remove::<bool>(pages_id));
                let mut x = rect.left();
                for (i, name) in names.iter().enumerate() {
                    let on = self.settings_tab == i && !searching;
                    if ui.put(Rect::from_min_size(pos2(x, y), vec2(widths[i], bh)), |ui: &mut Ui| widgets::fill_button(ui, &lk, name, on)).clicked() {
                        pick = Some((i, self.settings_sub));
                    }
                    x += widths[i] + gap;
                }
                x
            } else {
                let entries = compact_entries();
                let labels: Vec<String> = entries.iter().map(|e| e.2.clone()).collect();
                let current = entries.iter().position(|e| e.0 == self.settings_tab && (e.0 != 1 || e.1 == self.settings_sub));
                let longest = labels.iter().map(|l| widgets::text_w(ui, l, lk.bold(1.0))).fold(0.0, f32::max);
                let w = (longest + 50.0).min(rect.width() * 0.6);
                let button = Rect::from_min_size(pos2(rect.left(), y), vec2(w, bh));
                let shown_label = current.map(|i| labels[i].clone()).unwrap_or_default();
                if widgets::combo_at(ui, &lk, button, pages_id.with("boton"), &shown_label).clicked() {
                    ui.data_mut(|d| d.insert_temp(pages_id, !pages_open));
                    self.close_drops();
                }
                if ui.data(|d| d.get_temp::<bool>(pages_id).unwrap_or(false)) {
                    let current = current.filter(|_| !searching);
                    let height = widgets::drop_list_h(&lk, labels.len());
                    let (chosen, close) = widgets::drop_down(&ui.ctx().clone(), &lk, pages_id.with("lista"), button, w.max(214.0 * k), height, |ui| widgets::drop_list(ui, &lk, &labels, current));
                    if let Some(i) = chosen {
                        pick = Some((entries[i].0, entries[i].1));
                    }
                    if close || chosen.is_some() {
                        ui.data_mut(|d| d.insert_temp(pages_id, false));
                    }
                }
                button.right() + gap
            };
            if let Some((tab, sub)) = pick {
                self.settings_tab = tab;
                self.settings_sub = sub;
                self.settings_query.clear();
                self.close_drops();
            }
            // El buscador, en lo que queda de la fila (hasta 230 de ancho).
            let qid = egui::Id::unique("luna-ajustes-buscar");
            let qw = (rect.right() - x).min(230.0 * k).max(80.0);
            let qr = Rect::from_min_size(pos2(rect.right() - qw, y), vec2(qw, bh));
            widgets::field_at(ui, &lk, qr, qid, &mut self.settings_query, &tr("Buscar en Ajustes"));
            if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
                ui.memory_mut(|m| m.request_focus(qid));
            }
            y += bh + 10.0;
            ui.painter().hline(rect.left() - 10.0..=rect.right() + 10.0, y, Stroke::new(1.0, lk.border));
            y += 14.0;
            // El pie: «Cerrar» a la derecha y la pista a la izquierda (la corta si no cabe).
            let close_label = tr("Cerrar");
            let cw = (widgets::text_w(ui, &close_label, lk.bold(1.0)) + 34.0).max(110.0);
            let cr = Rect::from_min_size(pos2(rect.right() - cw, rect.bottom() - bh), vec2(cw, bh));
            if ui.put(cr, |ui: &mut Ui| widgets::outline_button(ui, &lk, &close_label, true)).clicked() {
                close = true;
            }
            let room = cr.left() - rect.left() - 16.0;
            if let Some(hint) = [tr("Se guarda al momento · Esc: cerrar"), tr("Esc: cerrar")].into_iter().find(|h| widgets::text_w(ui, h, lk.font(1.0)) <= room) {
                ui.painter().text(pos2(rect.left(), cr.center().y), Align2::LEFT_CENTER, hint, lk.font(1.0), lk.muted);
            }
            // El cuerpo, entre la raya y el pie.
            let body = Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), (cr.top() - 12.0).max(y + 40.0)));
            let query = self.settings_query.trim().to_string();
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            // La zona de las opciones empieza 12 px antes, para el fondo de la iluminada.
            let mut area = Rect::from_min_max(pos2(body.left() - 12.0, body.top() - 4.0), pos2(body.right() + 10.0, body.bottom()));
            // Las secciones de Apariencia, en una columna a la izquierda (la de Cid) o, si no
            // cabe, en botones encima de las opciones; con el desplegable, ya van en él.
            let sections = query.is_empty() && self.settings_tab == 1 && !compact;
            if sections {
                let col_w = 186.0 * k;
                if body.width() >= col_w + 18.0 + 440.0 * k {
                    // En una columna a la izquierda, desde el borde (la de Cid).
                    let col = Rect::from_min_max(pos2(rect.left() - 10.0, body.top() - 6.0), pos2(rect.left() - 10.0 + col_w, body.bottom()));
                    self.sections_column(ui, &lk, col);
                    area.min.x = col.right() + 6.0;
                } else {
                    // Sin sitio para la columna: en botones encima de las opciones.
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(Layout::left_to_right(Align::Min).with_main_wrap(true)));
                    c.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    let mut sub = self.settings_sub;
                    let opts: Vec<(u8, String)> = APPEARANCE_SECTIONS.iter().enumerate().map(|(i, (n, _))| (i as u8, tr(n))).collect();
                    if widgets::choice(&mut c, &lk, &mut sub, &opts) {
                        self.settings_sub = sub;
                        self.close_drops();
                    }
                    area.min.y = c.min_rect().bottom() + 10.0;
                }
            }
            // Las filas: la etiqueta en su columna (la de Cid: 215 con las secciones al lado y
            // 260 sin ellas) o, con poco ancho, encima.
            let rows_w = area.width() - 22.0;
            rows.label_w = (if sections { 215.0 } else { 260.0 } * k).min(rows_w * 0.42);
            rows.stacked = rows_w < 460.0 * k;
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)));
            c.set_clip_rect(area.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical()
                .id_salt(("ajustes", self.settings_tab, self.settings_sub, query.is_empty()))
                .auto_shrink([false, false])
                .max_height(area.height())
                .show(&mut c, |ui| {
                    egui::Frame::NONE.inner_margin(egui::Margin { left: 12, right: 10, top: 4, bottom: 8 }).show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                        if !query.is_empty() {
                            self.search_results(ui, &lk, &query, enter);
                            return;
                        }
                        match self.settings_tab {
                            0 => self.page_view(ui, &mut rows),
                            1 => self.appearance_page(ui, &mut rows, acts),
                            2 => self.page_sidebar(ui, &mut rows),
                            3 => self.page_behavior(ui, &mut rows, acts),
                            4 => self.page_thumbs(ui, &mut rows),
                            _ => self.page_terminal(ui, &mut rows),
                        }
                    });
                });
        });
        if let Some(f) = &mut self.settings_flash {
            f.2 = rows.scrolled;
        }
        if shown.esc && !drop_open {
            close = true;
        }
        if self.s != before {
            let restyle = self.s.theme_mode != before.theme_mode
                || self.s.accent != before.accent
                || self.s.corner_radius != before.corner_radius
                || self.s.view_font_pt != before.view_font_pt
                || self.s.theme != before.theme
                || self.s.ui_font != before.ui_font
                || self.s.mono_font != before.mono_font
                || self.s.ui_font_size != before.ui_font_size
                || self.s.mono_font_size != before.mono_font_size;
            if restyle {
                self.restyle(ctx);
            }
            for t in &mut self.tabs {
                for p in &mut t.panes {
                    p.dirty = true;
                }
            }
            self.touch_settings();
        }
        if close {
            self.close_drops();
            self.settings_query.clear();
            self.settings_flash = None;
            self.default_manager = None;
        }
        !close
    }

    /// La columna de las secciones de Apariencia (la de Cid, como los ajustes de GNOME).
    fn sections_column(&mut self, ui: &mut Ui, lk: &Look, col: Rect) {
        ui.painter().rect_filled(col, lk.radius, crate::theme::mix(lk.surface, lk.raised, 0.5));
        let row = lk.bh();
        for (k, (name, icon)) in APPEARANCE_SECTIONS.iter().enumerate() {
            let r = Rect::from_min_size(pos2(col.left() + 6.0, col.top() + 6.0 + k as f32 * (row + 4.0)), vec2(col.width() - 12.0, row));
            let resp = ui.interact(r, egui::Id::unique(("luna-ajustes-seccion", k)), Sense::click());
            let on = self.settings_sub as usize == k;
            if on {
                ui.painter().rect_filled(r, lk.radius, alpha(lk.accent, 51));
            } else if resp.hovered() {
                ui.painter().rect_filled(r, lk.radius, lk.raised);
            }
            let isz = (lk.size * 1.15).round();
            lineicons::draw(ui.painter(), pos2(r.left() + 10.0 + isz * 0.5, r.center().y), isz, *icon, if on { lk.accent } else { lk.muted });
            let text_x = r.left() + 18.0 + isz;
            let clip = Rect::from_min_max(pos2(text_x, r.top()), pos2(r.right() - 4.0, r.bottom()));
            ui.painter().with_clip_rect(clip).text(pos2(text_x, r.center().y), Align2::LEFT_CENTER, tr(name), if on { lk.bold(1.0) } else { lk.font(1.0) }, lk.fg);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                self.settings_sub = k as u8;
                self.close_drops();
            }
        }
    }

    /// Lo encontrado con el buscador, en vez de la página: al pulsarlo se va a su sitio.
    fn search_results(&mut self, ui: &mut Ui, lk: &Look, query: &str, enter: bool) {
        let hits = search(query);
        if hits.is_empty() {
            ui.label(RichText::new(tr("No hay ninguna opción así")).font(lk.font(1.0)).color(lk.muted));
            return;
        }
        for (n, (page, sec, text)) in hits.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), lk.bh() + 6.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, lk.radius, lk.raised);
            }
            // Dónde está, a la derecha; la opción, recortada si no cabe a su lado.
            let mut place = tr(PAGES[*page as usize]);
            if *page == 1 {
                place = format!("{place} › {}", tr(APPEARANCE_SECTIONS[*sec as usize].0));
            }
            let pg = ui.painter().layout_no_wrap(place, lk.font(0.9), lk.muted);
            let px = r.right() - 12.0 - pg.size().x;
            ui.painter().galley(pos2(px, r.center().y - pg.size().y * 0.5), pg, lk.muted);
            let clip = Rect::from_min_max(r.min, pos2(px - 12.0, r.bottom()));
            ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())).text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, tr(text), lk.font(1.0), lk.fg);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() || (enter && n == 0) {
                self.settings_tab = *page as usize;
                if *page == 1 {
                    self.settings_sub = *sec;
                }
                self.settings_query.clear();
                self.settings_flash = Some((text.to_string(), Instant::now(), false));
                ui.memory_mut(|m| m.surrender_focus(egui::Id::unique("luna-ajustes-buscar")));
            }
        }
    }

    fn page_view(&mut self, ui: &mut Ui, rows: &mut Rows) {
        let s = &mut self.s;
        rows.check(ui, "Archivos ocultos", "Mostrar archivos ocultos", &mut s.show_hidden);
        rows.check(ui, "", "Mostrar también los archivos de sistema protegidos", &mut s.show_system);
        rows.check(ui, "Orden", "Carpetas primero", &mut s.folders_first);
        rows.check(ui, "Tamaños", "Tamaños en KiB, MiB… (base 1024)", &mut s.size_iec);
        rows.check(ui, "", "Contar los elementos de las carpetas", &mut s.show_item_counts);
        rows.check(ui, "", "Medir lo que ocupan las carpetas en las vistas de lista", &mut s.folder_space);
        rows.row(ui, "Formato de fecha", |ui, lk| {
            widgets::choice(ui, lk, &mut s.date_format, &[(0, tr("Relativa")), (1, tr("Corta")), (2, tr("Larga"))]);
        });
        rows.row(ui, "Agrupar (vista de iconos)", |ui, lk| {
            widgets::choice(ui, lk, &mut s.group_by, &[(0, tr("Nada")), (1, tr("Tipo")), (2, tr("Fecha"))]);
        });
    }

    fn page_sidebar(&mut self, ui: &mut Ui, rows: &mut Rows) {
        let s = &mut self.s;
        rows.check(ui, "Barra lateral", "Mostrar la barra lateral", &mut s.sidebar_visible);
        rows.check(ui, "", "A la derecha", &mut s.sidebar_right);
        rows.check(ui, "Secciones", "Lugares", &mut s.sidebar_places);
        rows.check(ui, "", "Marcadores", &mut s.sidebar_bookmarks);
        rows.check(ui, "", "Este equipo", &mut s.sidebar_devices);
        rows.row(ui, "Tamaño de los iconos", |ui, lk| {
            let v = format!("{} px", s.sidebar_icon_size);
            if let Some(d) = widgets::stepper(ui, lk, &v, s.sidebar_icon_size == 16) {
                s.sidebar_icon_size = if d == 0 { 16 } else { (s.sidebar_icon_size + 2 * d as i64).clamp(12, 32) };
            }
        });
        rows.row(ui, "Espaciado", |ui, lk| {
            widgets::choice(ui, lk, &mut s.sidebar_spacing, &[(0, tr("Compacto")), (1, tr("Normal")), (2, tr("Amplio"))]);
        });
    }

    /// Luna como explorador predeterminado: lo elige cada usuario, y se hace al momento.
    fn default_manager_rows(&mut self, ui: &mut Ui, rows: &mut Rows, acts: &mut Vec<Action>) {
        // Las pruebas no miran lo que tenga puesto quien las pasa.
        let read = if cfg!(test) { Default::default } else { luna_platform::default_manager::default_manager };
        let now = self.default_manager.get_or_insert_with(read);
        let mut folders = now.folders;
        if rows.check(ui, "Explorador predeterminado", "Abrir las carpetas y las unidades con Luna", &mut folders) {
            acts.push(Action::DefaultManager(folders));
        }
        #[cfg(windows)]
        {
            let mut keys = now.win_e;
            if rows.check(ui, "", "Abrir Luna con Win+E", &mut keys) {
                acts.push(Action::WinE(keys));
            }
        }
        if let Some(other) = &now.other {
            rows.note(ui, &luna_core::i18n::trf("Ahora las abre otra copia de Luna: %1", &[&other.to_string_lossy()]));
        } else if (now.folders || now.win_e) && !now.installed {
            rows.note(ui, "Esta copia de Luna no está instalada: si la mueves o la borras, tendrás que volver a marcarlo.");
        } else {
            rows.note(ui, "Solo cambia para tu usuario. Al desmarcarlo vuelve el que había.");
        }
    }

    fn page_behavior(&mut self, ui: &mut Ui, rows: &mut Rows, acts: &mut Vec<Action>) {
        self.default_manager_rows(ui, rows, acts);
        let s = &mut self.s;
        rows.check(ui, "Desde otros programas", "Abrir en una pestaña de la ventana que ya está abierta", &mut s.single_window);
        rows.check(ui, "Abrir", "Abrir con un solo clic", &mut s.single_click);
        rows.check(ui, "", "Clic central en una carpeta: pestaña nueva", &mut s.middle_click_new_tab);
        rows.check(ui, "Preguntar", "Preguntar antes de mover a la papelera", &mut s.confirm_trash);
        rows.check(ui, "", "Preguntar antes de eliminar definitivamente", &mut s.confirm_delete);
        rows.row(ui, "Caducidad de la papelera", |ui, lk| {
            widgets::choice(ui, lk, &mut s.trash_days, &[(0, tr("Nunca")), (7, tr("7 días")), (30, tr("30 días")), (60, tr("60 días")), (90, tr("90 días"))]);
        });
        rows.note(ui, "Vaciar sola lo que lleve en la papelera más de esos días.");
        rows.check(ui, "Sesión", "Recordar las pestañas al cerrar", &mut s.restore_session);
        rows.check(ui, "Vista previa", "En la vista previa de una canción, escuchar 30 segundos de la mitad", &mut s.preview_audio);
        rows.row(ui, "Transferencias", |ui, lk| {
            widgets::choice(ui, lk, &mut s.transfer_indicator, &[
                (TransferIndicator::Top, tr("Icono en la barra superior")),
                (TransferIndicator::Bottom, tr("Aviso en la barra inferior")),
                (TransferIndicator::Both, tr("Icono arriba y resumen abajo")),
            ]);
        });
        if self.has_git {
            let n = self.trust.len();
            let mut forget = false;
            rows.row(ui, "Repositorios git de confianza", |ui, lk| {
                ui.label(RichText::new(if n == 0 { tr("Ninguno") } else { n.to_string() }).font(lk.font(1.0)).color(lk.muted));
                forget = widgets::outline_button_if(ui, lk, &tr("Olvidarlos"), false, n > 0).clicked();
            });
            if forget {
                self.forget_trust();
            }
        }
    }

    fn page_thumbs(&mut self, ui: &mut Ui, rows: &mut Rows) {
        let s = &mut self.s;
        rows.check(ui, "Miniaturas", "Mostrar miniaturas", &mut s.thumbs_enabled);
        rows.row(ui, "Tamaño máximo de las imágenes y los PDF", |ui, lk| {
            let v = format!("{} MB", s.thumbs_max_mb);
            if let Some(d) = widgets::stepper(ui, lk, &v, s.thumbs_max_mb == 50) {
                s.thumbs_max_mb = step_mb(s.thumbs_max_mb, d);
            }
        });
        rows.check(ui, "Además", "De vídeos y carátulas de música", &mut s.thumbs_videos);
        rows.check(ui, "", "De PDF y documentos de Office", &mut s.thumbs_pdf);
        rows.check(ui, "", "De libros, cómics y tipos de letra", &mut s.thumbs_books);
    }

    fn page_terminal(&mut self, ui: &mut Ui, rows: &mut Rows) {
        let s = &mut self.s;
        // Las de siempre; otra orden se escribe en la fila de abajo.
        rows.row(ui, "Intérprete", |ui, lk| {
            #[cfg(windows)]
            let opts = [
                (String::new(), tr("Automático")),
                ("pwsh.exe".to_string(), "PowerShell 7".to_string()),
                ("powershell.exe".to_string(), "Windows PowerShell".to_string()),
                ("cmd.exe".to_string(), tr("Símbolo del sistema")),
                ("wsl.exe".to_string(), "WSL".to_string()),
            ];
            #[cfg(not(windows))]
            let opts = [
                (String::new(), tr("Automático")),
                ("bash".to_string(), "Bash".to_string()),
                ("zsh".to_string(), "Zsh".to_string()),
                ("fish".to_string(), "Fish".to_string()),
                ("sh".to_string(), "sh".to_string()),
            ];
            widgets::choice(ui, lk, &mut s.terminal_shell, &opts);
        });
        rows.row(ui, "Orden del intérprete", |ui, lk| {
            let hint = if cfg!(windows) { "Vacío: PowerShell 7 si está; si no, Windows PowerShell" } else { "Vacío: intérprete predeterminado del usuario" };
            widgets::field(ui, lk, egui::Id::unique("luna-ajustes-shell"), &mut s.terminal_shell, &tr(hint), 420.0);
        });
        rows.note(ui, "El intérprete nuevo se usa al abrir otro terminal.");
        rows.check(ui, "Clic", "Al hacer clic en un archivo, escribir su nombre en el terminal", &mut s.terminal_click_inserts);
        rows.check(ui, "Carpeta", "Al cambiar de carpeta en el terminal, ir también a ella", &mut s.terminal_leads);
        rows.row(ui, "Alto del terminal", |ui, lk| {
            let v = format!("{} px", s.terminal_height);
            if let Some(d) = widgets::stepper(ui, lk, &v, s.terminal_height == 200) {
                s.terminal_height = if d == 0 { 200 } else { (s.terminal_height + 20 * d as i64).clamp(80, 4000) };
            }
        });
        rows.row(ui, "Terminal externo (Mayús+F4)", |ui, lk| {
            widgets::field(ui, lk, egui::Id::unique("luna-ajustes-wt"), &mut s.terminal_command, if cfg!(windows) { "wt.exe" } else { "xdg-terminal-exec" }, 420.0);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cada opción que se dibuja está en el índice del buscador.
    #[test]
    fn indice_completo() {
        let src = [include_str!("settings_dlg.rs"), include_str!("appearance.rs"), include_str!("header.rs")].concat();
        let re = regex::Regex::new(r#"rows\.(row|check)\(ui, "([^"]*)"(?:, "([^"]+)")?"#).unwrap();
        let mut n = 0;
        for c in re.captures_iter(&src) {
            let text = if &c[1] == "check" { c.get(3).map(|m| m.as_str()).unwrap_or("") } else { &c[2] };
            if text.is_empty() {
                continue;
            }
            n += 1;
            assert!(INDEX.iter().any(|e| e.2 == text), "falta en INDEX: {text}");
        }
        assert!(n >= 30, "solo {n} opciones");
    }

    #[test]
    fn pasos_de_las_miniaturas() {
        assert_eq!(step_mb(50, 1), 100);
        assert_eq!(step_mb(50, -1), 20);
        assert_eq!(step_mb(70, -1), 50);
        assert_eq!(step_mb(70, 1), 100);
        assert_eq!(step_mb(2000, 1), 2000);
        assert_eq!(step_mb(1, -1), 1);
        assert_eq!(step_mb(7, 0), 50);
    }

    #[test]
    fn busca_sin_tildes() {
        assert!(search("tipografia").iter().any(|e| e.2 == "Tipografía de la interfaz"));
        assert!(search("TERMINAL alto").iter().any(|e| e.2 == "Alto del terminal"));
        assert!(search("papelera").iter().any(|e| e.2 == "Preguntar antes de mover a la papelera"));
        assert!(search("nada que se parezca").is_empty());
    }
}
