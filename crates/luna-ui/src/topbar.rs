//! La cabecera, como la de Cid: en una sola fila el logo con su menú, los botones de navegar,
//! la barra de ruta y los botones de la ventana; y debajo, con más de una carpeta abierta, la
//! fila de las pestañas, cada una del color de lo que es.

use crate::app::{display_name, Action, LunaApp};
use crate::lineicons::{self, Icon};
use crate::menus::{self, Menu};
use crate::theme::{alpha, ink_on, mix};
use crate::widgets::{flat_button, line, text_w, Look};
use crate::winbtn::{self, Btn};
use egui::{pos2, vec2, Align2, Color32, Id, Popup, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, ViewportCommand};
use luna_core::i18n::tr;
use luna_core::Location;

/// Entre una pestaña y la siguiente.
const TAB_GAP: f32 = 5.0;

/// El alto de la barra de arriba (`large`: con los iconos grandes).
pub fn bar_height(lk: &Look, large: bool) -> f32 {
    if large { (lk.size * 3.3).round().max(46.0) } else { (lk.size * 2.9).round().max(42.0) }
}

/// El alto de la fila de las pestañas.
pub fn tabs_height(lk: &Look) -> f32 {
    (lk.size * 2.7).round()
}

/// El clic derecho abre el menú de la cabecera (WIN-31).
fn ask_menu(resp: &Response, acts: &mut Vec<Action>) {
    if let Some(at) = resp.interact_pointer_pos().filter(|_| resp.secondary_clicked()) {
        acts.push(Action::HeaderMenu(at));
    }
}

/// La fila de las pestañas cuando no caben todas.
#[derive(Default)]
pub struct TabScroll {
    offset: f32,
    /// La última que se ha llevado a la vista (la identifica su primer panel).
    shown: u64,
    drag: Option<TabDrag>,
}

/// La pestaña que se está llevando a otro sitio de la fila (L09).
#[derive(Clone, Copy)]
struct TabDrag {
    /// Su primer panel, que la identifica.
    pane: u64,
    /// Por dónde se cogió, desde su borde izquierdo.
    grab: f32,
}

/// Dónde empieza cada pestaña si van seguidas.
fn starts_of(widths: &[f32]) -> Vec<f32> {
    widths
        .iter()
        .scan(0.0, |at, w| {
            let start = *at;
            *at += w + TAB_GAP;
            Some(start)
        })
        .collect()
}

// Las pruebas miran lo que se le pide a la ventana, y no deben tocar las del escritorio.
fn minimize(ctx: &egui::Context) {
    if cfg!(test) || !luna_platform::hyprland::minimize() {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
}

fn toggle_maximized(ctx: &egui::Context, maximized: bool) {
    if cfg!(test) || !luna_platform::hyprland::toggle_maximized() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
}

impl LunaApp {
    /// Arrastrar una zona libre de la cabecera mueve la ventana; el doble clic la maximiza.
    fn title_area(&self, ui: &Ui, r: Rect, id: &str, maximized: bool) -> Response {
        let resp = ui.interact(r, Id::unique(id), Sense::click_and_drag());
        if resp.double_clicked() {
            toggle_maximized(ui.ctx(), maximized);
        } else if resp.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        resp
    }

    pub fn top_bar(&mut self, ui: &mut Ui, bar: Rect, acts: &mut Vec<Action>) {
        let lk = self.look();
        let ctx = ui.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        ask_menu(&self.title_area(ui, bar, "barra-titulo", maximized), acts);
        let style = winbtn::Style::from_key(&self.s.window_buttons);
        let desktop = self.desktop_appearance();
        use luna_core::settings::WindowButtonPosition::{Hidden, Left, Right, Theme};
        let position = match self.s.window_button_position {
            Theme if desktop => Hidden,
            Theme => Right,
            position => position,
        };
        let buttons_width = if position == Hidden { 0.0 } else { style.width() };
        let button_rect = if position == Left { bar.with_max_x(bar.left() + buttons_width) } else { bar };
        let repaint = ctx.clone();
        let show_restore = luna_platform::hyprland::hypr_maximized(maximized, move || repaint.request_repaint());
        let button = (position != Hidden).then(|| winbtn::window_buttons(ui, button_rect, style, &lk, show_restore)).flatten();
        match button {
            Some(Btn::Close) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Some(Btn::Maximize) => toggle_maximized(&ctx, maximized),
            Some(Btn::Minimize) => minimize(&ctx),
            None => {}
        }

        let h = (bar.height() - 10.0).round();
        let size = self.s.toolbar_icon_size.clamp(0, 2) as usize;
        let (icon_w, tool_w) = (lk.size * [1.0, 1.2, 1.5][size], (h * [1.05, 1.2, 1.3][size]).round());
        use luna_core::settings::LunaLabel::{Automatic, Both, Icon as IconOnly, Text as TextOnly};
        let (logo_icon, logo_text) = match self.s.toolbar_luna_label {
            Automatic => (true, bar.width() >= 560.0 * lk.k()),
            IconOnly => (true, false),
            TextOnly => (false, true),
            Both => (true, true),
        };
        let logo_w = 28.0 + if logo_icon { h } else { 0.0 }
            + if logo_text { text_w(ui, "Luna", lk.bold(1.08)) + 8.0 } else { 0.0 };
        let names = [("back", tr("Atrás")), ("forward", tr("Adelante")), ("up", tr("Subir")), ("search", tr("Buscar"))];
        let name = |it: &str| names.iter().find(|n| n.0 == it).map(|n| n.1.as_str()).unwrap_or_default();
        let texts_w = names.each_ref().map(|n| text_w(ui, &n.1, lk.font(1.0)));
        let width = |it: &str, texts: bool| match names.iter().position(|n| n.0 == it) {
            Some(i) if texts => (icon_w + texts_w[i] + 29.0).round(),
            Some(_) => tool_w,
            None if it == "menu" => logo_w,
            None => TAB_GAP,
        };
        // Juntos: los botones de un grupo van pegados, en una pastilla.
        let joined = self.s.toolbar_style == 2;
        let together = |a: &String, b: &String| !name(a).is_empty() && !name(b).is_empty();
        let gap = |a: &String, b: &String| if joined && together(a, b) { 0.0 } else { 3.0 };
        let known = ["menu", "|", "back", "forward", "up", "path", "search"];
        let mut items: Vec<String> = if desktop && self.s.toolbar_layout.iter().map(String::as_str).eq(luna_core::settings::DEFAULT_LAYOUT) {
            known.iter().copied().filter(|&item| item != "menu" && item != "|")
                .chain(["menu"]).map(str::to_owned).collect()
        } else {
            self.s.toolbar_layout.iter().filter(|x| known.contains(&x.as_str())).cloned().collect()
        };
        // La ruta se queda con lo que dejan los demás; si es poco, se van primero los textos y
        // luego los botones que están también en otro sitio.
        let left = bar.left() + 6.0 + if position == Left { buttons_width } else { 0.0 };
        let content_right = bar.right() - 8.0 - if position == Right { buttons_width } else { 0.0 };
        // El icono de las transferencias va al lado de la ruta, al final de la barra; con algo
        // en marcha, la ruta deja sitio para él.
        let show_top = matches!(self.s.transfer_indicator, luna_core::settings::TransferIndicator::Top | luna_core::settings::TransferIndicator::Both);
        let transfer_w = if show_top && self.transfers.active() { h } else { 0.0 };
        let transfer_gap = if transfer_w > 0.0 { 3.0 } else { 0.0 };
        let right = content_right - transfer_w - transfer_gap;
        let path_room = |items: &[String], texts: bool| {
            let others: f32 = items.iter().filter(|x| *x != "path").map(|x| width(x, texts)).sum();
            right - left - others - items.windows(2).map(|w| gap(&w[0], &w[1])).sum::<f32>()
        };
        let enough = 200.0 * lk.k().min(1.5);
        let texts = self.s.toolbar_style == 1 && bar.width() >= 720.0 * lk.k() && path_room(&items, true) >= enough;
        for extra in ["search", "up", "forward", "back"] {
            if path_room(&items, texts) < enough {
                items.retain(|x| x != extra);
            }
        }
        let path_w = path_room(&items, texts).max(60.0);
        let mut x = left;
        let rects: Vec<Rect> = (0..items.len())
            .map(|i| {
                let w = if items[i] == "path" { path_w } else { width(&items[i], texts) };
                let r = Rect::from_min_size(pos2(x, bar.top() + 5.0), vec2(w, h));
                x += w + items.get(i + 1).map_or(0.0, |next| gap(&items[i], next));
                r
            })
            .collect();
        if joined {
            let mut first = 0;
            for group in items.chunk_by(together) {
                if !name(&group[0]).is_empty() {
                    let r = rects[first].union(rects[first + group.len() - 1]);
                    ui.painter().rect(r, lk.rad(h), lk.surface, Stroke::new(1.0, lk.border), StrokeKind::Outside);
                }
                first += group.len();
            }
        }

        let p = self.pane();
        let (can_back, can_forward, can_up) = (!p.back.is_empty(), !p.fwd.is_empty(), p.loc != crate::disks::computer());
        for (it, r) in items.iter().zip(rects) {
            let mut tool = |ui: &mut Ui, spot: &'static str, icon: Icon, tip: String, enabled: bool, act: Action| {
                crate::spots::mark(spot, r);
                let resp = ui.interact(r, Id::unique(("herramienta", icon)), if enabled { Sense::click() } else { Sense::hover() });
                let hot = enabled && resp.hovered();
                if hot {
                    ui.painter().rect_filled(r, lk.rad(h), lk.raised);
                }
                let color = if !enabled { mix(lk.muted, lk.pal.bg_dark, 0.55) } else if hot { lk.fg } else { mix(lk.fg, lk.muted, 0.35) };
                let at = if texts { pos2(r.left() + 10.0 + icon_w * 0.5, r.center().y) } else { r.center() };
                lineicons::draw(ui.painter(), at, icon_w, icon, color);
                if texts {
                    ui.painter().text(pos2(r.left() + 17.0 + icon_w, r.center().y), Align2::LEFT_CENTER, name(it), lk.font(1.0), color);
                }
                if resp.clicked() {
                    acts.push(act);
                }
                ask_menu(&resp, acts);
                resp.on_hover_text(tip);
            };
            match it.as_str() {
                "menu" => self.logo_button(ui, r, logo_icon, logo_text, acts),
                "back" => tool(ui, "botón-atrás", Icon::Left, tr("Atrás (Alt+←)"), can_back, Action::Back),
                "forward" => tool(ui, "botón-adelante", Icon::Right, tr("Adelante (Alt+→)"), can_forward, Action::Forward),
                "up" => tool(ui, "botón-subir", Icon::Up, tr("Carpeta superior (Alt+↑)"), can_up, Action::Up),
                "search" => tool(ui, "botón-buscar", Icon::Search, tr("Buscar (Ctrl+F)"), true, Action::SidebarSearch),
                "path" => {
                    crate::spots::mark("ruta", r);
                    self.path_bar(ui, r, acts);
                }
                _ => {}
            }
        }
        if transfer_w > 0.0 {
            let r = Rect::from_min_size(pos2(content_right - transfer_w, bar.top() + 5.0), vec2(transfer_w, h));
            self.transfer_button(ui, r, "cabecera-transferencias");
        }
    }

    /// El logo, que abre el menú de Luna.
    fn logo_button(&mut self, ui: &mut Ui, r: Rect, show_icon: bool, show_text: bool, acts: &mut Vec<Action>) {
        let lk = self.look();
        let h = r.height();
        crate::spots::mark("logo", r);
        let resp = ui.interact(r, Id::unique("logo"), Sense::click());
        let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&resp));
        if resp.hovered() || open {
            ui.painter().rect_filled(r, lk.rad(h), lk.raised);
        }
        if show_icon {
            let side = h * 0.82;
            let tex = self.logo_texture(ui.ctx(), side);
            let icon = Rect::from_center_size(pos2(r.left() + 6.0 + h * 0.5, r.center().y), Vec2::splat(side));
            crate::spots::mark("logo-icono", icon);
            ui.painter().image(tex, icon, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if show_text {
            let inset = if show_icon { h + 8.0 } else { 8.0 };
            ui.painter().text(pos2(r.left() + inset, r.center().y), Align2::LEFT_CENTER, "Luna", lk.bold(1.08), lk.fg);
        }
        lineicons::draw(ui.painter(), pos2(r.right() - 13.0, r.center().y + 1.0), 11.0, Icon::ChevronDown, lk.muted);
        ask_menu(&resp, acts);
        // Debajo de la barra.
        menus::show(&lk, Popup::menu(&resp).gap(7.0), |m| self.main_menu(m, acts));
        if !open {
            resp.on_hover_text(tr("Menú de Luna"));
        }
    }

    fn main_menu(&self, m: &mut Menu, acts: &mut Vec<Action>) {
        if m.item(tr("Pestaña nueva"), "Ctrl+T") {
            acts.push(Action::NewTab);
        }
        if m.item(tr("Ventana nueva"), "Ctrl+N") {
            acts.push(Action::NewWindow);
        }
        if m.item(tr("Nueva carpeta"), "Ctrl+Mayús+N") {
            acts.push(Action::NewFolder);
        }
        m.sub(tr("Pestañas y espacios de trabajo"), |m| {
            if m.item_if(!self.closed.is_empty(), tr("Recuperar la pestaña cerrada"), "Ctrl+Mayús+T") {
                acts.push(Action::ReopenTab);
            }
            m.sep();
            if m.item(tr("Guardar espacio de trabajo…"), "") {
                acts.push(Action::SaveWorkspace);
            }
            m.sep();
            for w in &self.workspaces {
                if m.pick(self.workspace.as_ref() == Some(&w.name), &w.name, "") {
                    acts.push(Action::OpenWorkspace(w.name.clone()));
                }
            }
            if !self.workspaces.is_empty() {
                m.sep();
                m.sub(tr("Eliminar"), |m| {
                    for w in &self.workspaces {
                        if m.item(&w.name, "") {
                            acts.push(crate::palette::remove_action(&w.name));
                        }
                    }
                });
            }
        });
        m.sep();
        self.undo_items(m, acts);
        m.sep();
        m.sub(tr("Vista"), |m| {
            view_modes(m, self.pane().mode, acts);
            m.sep();
            if m.item(tr("Iconos más grandes"), "Ctrl++") {
                acts.push(Action::Zoom(1));
            }
            if m.item(tr("Iconos más pequeños"), "Ctrl+−") {
                acts.push(Action::Zoom(-1));
            }
            m.sep();
            self.space_items(m, acts);
            if m.check(self.tab().panes.len() > 1, tr("Vista dividida"), "F3") {
                acts.push(Action::ToggleSplit);
            }
            if m.check(self.s.sidebar_visible, tr("Barra lateral"), "F9") {
                acts.push(Action::ToggleSidebar);
            }
            if m.check(self.terms.open, tr("Terminal"), "F4") {
                acts.push(Action::ToggleTerminal);
            }
        });
        self.order_menus(m, self.pane().mode, acts);
        if m.check(self.s.show_hidden, tr("Mostrar archivos ocultos"), "Ctrl+H") {
            acts.push(Action::ToggleHidden);
        }
        m.sep();
        if m.item(tr("Paleta de comandos…"), "Ctrl+Mayús+P") {
            acts.push(Action::Palette);
        }
        if m.item(tr("Ir a una carpeta…"), "Ctrl+P") {
            acts.push(Action::Jump);
        }
        if m.item(tr("Conectar a un servidor…"), "") {
            acts.push(Action::Network(crate::network::Command::Dialog));
        }
        // Están también en la barra lateral: en un submenú, para que el menú quepa en la ventana.
        m.sub(tr("Ir a"), |m| {
            for (name, loc) in [(tr("Recientes"), Location::Recent), (tr("Destacados"), Location::Starred), (tr("Papelera"), Location::Trash)] {
                if m.item(name, "") {
                    acts.push(Action::Go(loc));
                }
            }
        });
        m.sep();
        if m.item(tr("Barra superior…"), "") {
            acts.push(Action::HeaderMenu(m.at()));
        }
        if m.item(tr("Historial de operaciones"), "") {
            acts.push(Action::OperationHistory);
        }
        if m.item(tr("Ramas y commits de Git"), "") {
            acts.push(Action::BrowseGit);
        }
        if m.item(tr("Ajustes"), "Ctrl+,") {
            acts.push(Action::Settings);
        }
        if m.item(tr("Atajos de teclado"), "") {
            acts.push(Action::Shortcuts);
        }
        if m.item(tr("Acerca de Luna"), "") {
            acts.push(Action::About);
        }
        m.sep();
        if m.item(tr("Salir"), "Ctrl+Q") {
            acts.push(Action::Quit);
        }
    }

    /// De qué color es la pestaña de un sitio: las carpetas, celestes; los discos, amarillas;
    /// lo demás (recientes, destacados, papelera…), magenta.
    fn tab_color(&self, loc: &Location) -> Color32 {
        let pal = &self.pal;
        let pick = |dark: usize, light: usize, plain: Color32| pal.ansi.map(|a| a[if pal.dark { dark } else { light }]).unwrap_or(plain);
        match loc {
            Location::Computer => pick(11, 3, pal.yellow),
            Location::Dir(p) if p.parent().is_none() => pick(11, 3, pal.yellow),
            Location::Dir(_) => pick(14, 6, pal.cyan),
            _ => pick(13, 5, pal.magenta),
        }
    }

    /// La fila de las pestañas. Si no caben no se encogen: la fila se desplaza (con las flechas
    /// de los lados o con la rueda).
    pub fn tab_row(&mut self, ui: &mut Ui, bar: Rect, acts: &mut Vec<Action>) {
        let lk = self.look();
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        self.title_area(ui, bar, "fila-pestañas", maximized);
        let h = (bar.height() - 8.0).round();
        let y = bar.top() + 4.0;
        let right = bar.right() - 8.0;
        let mut names: Vec<String> = self.tabs.iter().map(|t| display_name(&t.panes[t.active].loc, &self.kf)).collect();
        let mut widths: Vec<f32> = names.iter().map(|n| (text_w(ui, n, lk.bold(1.0)) + 58.0).clamp(96.0, 260.0)).collect();
        let starts = starts_of(&widths);
        let total = widths.iter().sum::<f32>() + TAB_GAP * widths.len() as f32;
        let overflow = total > (right - bar.left() - 8.0 - h - 6.0).max(60.0);
        let arrow = vec2((h * 0.85).round(), h);
        let clip = if overflow {
            Rect::from_min_max(pos2(bar.left() + 6.0 + arrow.x + 4.0, bar.top()), pos2(right - arrow.x - 4.0, bar.bottom()))
        } else {
            Rect::from_min_max(pos2(bar.left() + 8.0, bar.top()), pos2(right, bar.bottom()))
        };
        let max = if overflow { (total - TAB_GAP - clip.width()).max(0.0) } else { 0.0 };
        let shown = self.tab().panes[0].id;
        let st = &mut self.tab_scroll;
        if overflow {
            if ui.rect_contains_pointer(bar) {
                let d = ui.input(|i| i.smooth_scroll_delta());
                st.offset -= if d.x.abs() > d.y.abs() { d.x } else { d.y };
            }
            for (at, icon) in [(bar.left() + 6.0, Icon::ChevronLeft), (right - arrow.x, Icon::ChevronRight)] {
                let back = icon == Icon::ChevronLeft;
                let r = Rect::from_min_size(pos2(at, y), arrow);
                crate::spots::mark(if back { "pestañas-antes" } else { "pestañas-después" }, r);
                let can = if back { st.offset > 0.5 } else { st.offset < max - 0.5 };
                let resp = ui.interact(r, Id::unique(("pestañas", icon)), if can { Sense::click() } else { Sense::hover() });
                if can && resp.hovered() {
                    ui.painter().rect_filled(r, lk.rad(h), lk.raised);
                }
                lineicons::draw(ui.painter(), r.center(), 12.0, icon, if can { lk.fg } else { mix(lk.fg, lk.pal.bg_dark, 0.65) });
                if resp.clicked() {
                    // Hasta la siguiente (o la anterior) que no se ve entera.
                    let mut ends = starts.iter().zip(&widths).map(|(a, w)| a + w - clip.width());
                    st.offset = if back { starts.iter().rev().copied().find(|a| *a < st.offset - 1.0) } else { ends.find(|e| *e > st.offset + 1.0) }.unwrap_or(0.0);
                }
            }
        }
        // La recién elegida o abierta, a la vista.
        if shown != st.shown {
            st.shown = shown;
            let (a, b) = (starts[self.cur_tab], starts[self.cur_tab] + widths[self.cur_tab]);
            st.offset = st.offset.min(a).max(b - clip.width());
        }
        // L09: la arrastrada va con el puntero y las demás le hacen sitio.
        let mut floating = None;
        if let Some(d) = st.drag {
            let (at, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
            let from = self.tabs.iter().position(|t| t.panes[0].id == d.pane);
            if let (Some(from), Some(at)) = (from, at) {
                // Junto a un lado, la fila corre.
                if overflow && down {
                    let near = 24.0;
                    st.offset += if at.x < clip.left() + near { -8.0 } else if at.x > clip.right() - near { 8.0 } else { 0.0 };
                    ui.ctx().request_repaint();
                }
                st.offset = st.offset.clamp(0.0, max);
                let x = (at.x - d.grab).min(clip.right() - widths[from]).max(clip.left());
                // El hueco, entre las otras, que le queda más cerca: no depende de dónde esté
                // ahora, así que no va y viene.
                let want = x - clip.left() + st.offset;
                let others = widths.iter().enumerate().filter(|(i, _)| *i != from).map(|(_, w)| w + TAB_GAP);
                let slots = std::iter::once(0.0).chain(others.scan(0.0, |sum, w| {
                    *sum += w;
                    Some(*sum)
                }));
                let to = slots.enumerate().min_by(|a, b| (a.1 - want).abs().total_cmp(&(b.1 - want).abs())).map_or(from, |s| s.0);
                // Las fijas no se mezclan con las otras.
                let pinned = self.tabs.iter().enumerate().filter(|(i, t)| *i != from && t.pinned).count();
                let to = if self.tabs[from].pinned { to.min(pinned) } else { to.max(pinned) };
                if to != from {
                    let current = self.tabs[self.cur_tab].panes[0].id;
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(to, tab);
                    self.cur_tab = self.tabs.iter().position(|t| t.panes[0].id == current).unwrap_or(0);
                    let (name, w) = (names.remove(from), widths.remove(from));
                    names.insert(to, name);
                    widths.insert(to, w);
                }
                if down {
                    floating = Some((to, x));
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
            }
            if !down || from.is_none() {
                self.tab_scroll.drag = None;
                self.touch_settings();
            }
        }
        let starts = starts_of(&widths);
        let offset = self.tab_scroll.offset.clamp(0.0, max);
        self.tab_scroll.offset = offset;
        // La que se arrastra, la última: encima de las demás.
        let order = (0..names.len()).filter(|i| floating.is_none_or(|f| f.0 != *i)).chain(floating.map(|f| f.0));
        for i in order {
            let left = floating.filter(|f| f.0 == i).map_or(clip.left() + starts[i] - offset, |f| f.1);
            let r = Rect::from_min_size(pos2(left, y), vec2(widths[i], h));
            if r.intersects(clip) {
                if let Some(grab) = self.tab_button(ui, &lk, i, &names[i], r, clip, acts) {
                    self.tab_scroll.drag = Some(TabDrag { pane: self.tabs[i].panes[0].id, grab });
                    acts.push(Action::SelectTab(i));
                }
            }
        }
        if !overflow {
            let plus = Rect::from_min_size(pos2(clip.left() + total + 2.0, y), vec2(h, h));
            if flat_button(ui, &lk, plus, Id::unique("pestaña-nueva"), Icon::Plus, false).on_hover_text(tr("Pestaña nueva (Ctrl+T)")).clicked() {
                acts.push(Action::NewTab);
            }
        }
    }

    /// Una pestaña: del color de lo que es, con su × si es la de ahora o se pasa por encima.
    /// Si se empieza a arrastrar, devuelve por dónde se ha cogido.
    #[allow(clippy::too_many_arguments)]
    fn tab_button(&self, ui: &mut Ui, lk: &Look, i: usize, name: &str, r: Rect, clip: Rect, acts: &mut Vec<Action>) -> Option<f32> {
        let pal = &self.pal;
        crate::spots::mark("pestaña", r);
        let t = &self.tabs[i];
        let color = self.tab_color(&t.panes[t.active].loc);
        let active = i == self.cur_tab;
        let id = Id::unique(("pestaña", t.panes[0].id));
        let resp = ui.interact(r.intersect(clip), id, Sense::click_and_drag());
        // Sobre la × sigue siendo esta la que se señala.
        let over = resp.contains_pointer();
        let (bg, fg) = if active {
            (color, ink_on(color, Some(if pal.dark { Color32::from_rgb(0x14, 0x18, 0x1a) } else { Color32::WHITE })))
        } else if over {
            (mix(pal.bg_dark, color, 0.45), pal.fg)
        } else {
            (mix(pal.bg_dark, color, 0.24), mix(pal.fg, pal.bg_dark, 0.15))
        };
        let p = ui.painter().with_clip_rect(clip);
        p.rect_filled(r, lk.rad(r.height()), bg);
        let room = r.width() - 12.0 - if active || over || t.pinned { 26.0 } else { 8.0 };
        line(&p, pos2(r.left() + 12.0, r.center().y), room, name, if active { lk.bold(1.0) } else { lk.font(1.0) }, fg);
        let close = Rect::from_center_size(pos2(r.right() - 15.0, r.center().y), Vec2::splat(20.0));
        let mut closed = resp.middle_clicked();
        if t.pinned && clip.contains_rect(close) {
            // En vez de la ×, la chincheta, que la suelta.
            crate::spots::mark("desfijar-pestaña", close);
            let c = ui.interact(close, id.with("desfijar"), Sense::click());
            if c.hovered() {
                p.rect_filled(close, 4.0, alpha(fg, 56));
            }
            lineicons::draw(&p, close.center(), 11.0, Icon::Pin, fg);
            if c.on_hover_text(tr("Desfijar la pestaña")).clicked() {
                acts.push(Action::PinTab(i));
            }
        } else if (active || over) && clip.contains_rect(close) {
            crate::spots::mark("cerrar-pestaña", close);
            let c = ui.interact(close, id.with("cerrar"), Sense::click());
            if c.hovered() {
                p.rect_filled(close, 4.0, alpha(fg, 56));
            }
            lineicons::draw(&p, close.center(), 9.0, Icon::Close, fg);
            closed |= c.clicked();
        }
        if closed {
            acts.push(Action::CloseTab(i));
        } else if resp.clicked() {
            acts.push(Action::SelectTab(i));
        }
        menus::context(lk, &resp, |m| {
            if m.item(if t.pinned { tr("Desfijar la pestaña") } else { tr("Fijar la pestaña") }, "") {
                acts.push(Action::PinTab(i));
            }
            m.sep();
            if m.item_if(!t.pinned, tr("Cerrar la pestaña"), if active { "Ctrl+W" } else { "" }) {
                acts.push(Action::CloseTab(i));
            }
            if m.item_if(self.tabs.iter().enumerate().any(|(j, t)| j != i && !t.pinned), tr("Cerrar las demás pestañas"), "") {
                acts.push(Action::CloseOthers(i));
            }
            if m.item_if(!self.closed.is_empty(), tr("Recuperar la pestaña cerrada"), "Ctrl+Mayús+T") {
                acts.push(Action::ReopenTab);
            }
            m.sep();
            if m.item(tr("Guardar espacio de trabajo…"), "") {
                acts.push(Action::SaveWorkspace);
            }
        });
        let from = ui.input(|i| i.pointer.press_origin())?;
        resp.drag_started_by(egui::PointerButton::Primary).then(|| from.x - r.left())
    }
}

/// Las filas de los modos de vista, con la palomita en el de ahora.
pub fn view_modes(m: &mut Menu, mode: i64, acts: &mut Vec<Action>) {
    for (i, name) in view_names().iter().enumerate() {
        if m.pick(mode == i as i64, name, &format!("Ctrl+{}", i + 1)) {
            acts.push(Action::SetView(i as i64));
        }
    }
}

pub fn view_names() -> [String; 6] {
    [tr("Iconos"), tr("Compacta"), tr("Lista"), tr("Lista detallada"), tr("Árbol"), tr("Columnas")]
}
