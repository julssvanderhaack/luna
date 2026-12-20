//! Los menús desplegables, como los de Cid: un panel del color de las listas con el borde
//! fino, filas altas con el atajo a la derecha en gris, la marca de lo que está encendido a
//! la izquierda y los submenús a un lado. Si no caben a lo alto de la ventana, se desplazan.

use crate::lineicons::{self, Icon};
use crate::widgets::{text_w, Look};
use egui::containers::menu::{menu_style, MenuConfig, MenuState, SubMenu};
use egui::text::{LayoutJob, TextWrapping};
use egui::{pos2, vec2, Align, Align2, Color32, Context, Id, Key, LayerId, Layout, Order, Painter, Popup, PopupCloseBehavior, PopupKind, Pos2, Rect, Response, ScrollArea, Sense, SetOpenCommand, Stroke, StrokeKind, Ui, Vec2};

/// El margen de un menú, con su borde.
const PAD: f32 = 6.0;
/// Donde empieza el texto de una fila, sin marca y con ella.
const TEXT: f32 = 16.0;
const MARKED: f32 = 34.0;
/// Segundos sin mover la rueda para abrir un submenú.
const STILL: f32 = 0.25;

/// Lo que lleva una fila delante del texto.
#[derive(Clone)]
enum Mark<'m> {
    None,
    /// Se enciende y se apaga: una casilla.
    Check(bool),
    /// Una entre varias: la elegida, con su palomita.
    Pick(bool),
    /// Un punto de color, con un aro si es el elegido.
    Dot(Color32, bool),
    /// Un dibujo propio (el icono de una carpeta, ICO-24): pinta en el rectángulo de 16 px
    /// del hueco de la marca, con el color de acento.
    Paint(&'m dyn Fn(&Painter, Rect, Color32)),
}

/// Un menú abierto: cada fila se añade con una llamada, que dice si se ha elegido (y entonces
/// el menú se cierra).
pub struct Menu<'a> {
    pub ui: &'a mut Ui,
    lk: Look,
    /// Hay que poner una raya antes de la fila siguiente.
    sep: bool,
    empty: bool,
    /// Dónde se ha abierto, si ha sido con el teclado.
    spot: Option<Pos2>,
    /// Se ha abierto con el teclado y el ratón aún no se ha movido: lo que haya debajo no cuenta.
    still: bool,
    /// Recién abierto con el teclado: la primera fila queda señalada.
    focus: bool,
}

impl Menu<'_> {
    /// Una fila con su atajo (o nada) a la derecha.
    pub fn item(&mut self, label: impl AsRef<str>, hint: &str) -> bool {
        self.item_if(true, label, hint)
    }

    /// Una fila que puede no valer ahora: en gris y sin responder.
    pub fn item_if(&mut self, on: bool, label: impl AsRef<str>, hint: &str) -> bool {
        self.choose(label.as_ref(), hint, Mark::None, on)
    }

    /// Una fila que también responde a Mayús+F10 mientras el menú está abierto.
    pub fn item_f10(&mut self, label: impl AsRef<str>) -> bool {
        let pressed = crate::frame::pressed_once(self.ui.ctx(), Key::F10) && self.ui.input(|i| i.modifiers.shift_only());
        if pressed {
            self.ui.close();
        }
        self.item(label, "Mayús+F10") || pressed
    }

    /// Dónde se abre lo que sale de él: donde está el ratón o, si se abrió con el teclado, donde
    /// el menú.
    pub fn at(&self) -> Pos2 {
        self.spot.or_else(|| self.ui.input(|i| i.pointer.interact_pos())).unwrap_or(self.ui.min_rect().min)
    }

    /// Una fila con dibujo propio delante (ICO-24) y `tip` al pararse en ella.
    pub fn item_tip_painted(&mut self, label: impl AsRef<str>, tip: &str, paint: &dyn Fn(&Painter, Rect, Color32)) -> bool {
        let resp = self.row(label.as_ref(), "", Mark::Paint(paint), true, false).on_hover_text(tip);
        if resp.clicked() {
            self.ui.close();
        }
        resp.clicked()
    }

    /// Un interruptor, con su casilla.
    pub fn check(&mut self, on: bool, label: impl AsRef<str>, hint: &str) -> bool {
        self.choose(label.as_ref(), hint, Mark::Check(on), true)
    }

    /// Una opción de un grupo, con la palomita en la elegida.
    pub fn pick(&mut self, on: bool, label: impl AsRef<str>, hint: &str) -> bool {
        self.choose(label.as_ref(), hint, Mark::Pick(on), true)
    }

    /// Una fila con un punto de color, con un aro si es la elegida.
    pub fn dot(&mut self, color: Color32, on: bool, label: impl AsRef<str>) -> bool {
        self.choose(label.as_ref(), "", Mark::Dot(color, on), true)
    }

    /// Una raya antes de la fila siguiente (si la hay, y si no es la primera).
    pub fn sep(&mut self) {
        self.sep = true;
    }

    /// El título de las filas que siguen, en gris y con una raya delante si no es el primero.
    pub fn title(&mut self, label: impl AsRef<str>) {
        self.sep();
        let (lk, font) = (self.lk, self.lk.bold(0.85));
        let want = text_w(self.ui, label.as_ref(), font.clone()) + 2.0 * TEXT;
        let (r, _) = self.next(want, (lk.size * 1.75).round(), Sense::hover());
        self.ui.painter().text(pos2(r.left() + TEXT, r.center().y), Align2::LEFT_CENTER, label.as_ref(), font, lk.muted);
    }

    /// Un submenú, que se abre al pasar por su fila.
    pub fn sub(&mut self, label: impl AsRef<str>, add: impl FnOnce(&mut Menu)) {
        let resp = self.row(label.as_ref(), "", Mark::None, true, true);
        // Con la rueda las filas pasan por debajo del ratón: no se abre ninguno hasta que para.
        if self.still && !is_open(self.ui, &resp) && !resp.clicked() {
            return;
        }
        if !is_open(self.ui, &resp) && !resp.clicked() && self.ui.input(|i| i.time_since_last_scroll()) < STILL {
            self.ui.ctx().request_repaint_after(std::time::Duration::from_secs_f32(STILL));
            return;
        }
        let lk = self.lk;
        // Pegado al panel, montando 3 puntos sobre él (como en Cid).
        let config = MenuConfig::new().style(look).close_behavior(PopupCloseBehavior::CloseOnClickOutside).submenu_gap(-3.0);
        let (spot, still) = (self.spot, self.still);
        SubMenu::new().config(config).show(self.ui, &resp, |ui| fill(ui, lk, spot, still, false, add));
    }

    fn choose(&mut self, label: &str, hint: &str, mark: Mark<'_>, on: bool) -> bool {
        let chosen = self.row(label, hint, mark, on, false).clicked();
        if chosen {
            self.ui.close();
        }
        chosen
    }

    /// El sitio de la fila siguiente, que pide `want` de ancho, con la raya de antes si toca.
    fn next(&mut self, want: f32, h: f32, sense: Sense) -> (Rect, Response) {
        let ui = &mut *self.ui;
        let want = want.clamp(190.0 - 2.0 * PAD, 560.0 - 2.0 * PAD).min(ui.ctx().content_rect().width() - 2.0 * PAD - 8.0);
        // El menú es tan ancho como la fila que más pide (la vez que solo se mide, aún no se
        // sabe cuál es).
        let w = if ui.is_sizing_pass() { want } else { want.max(ui.available_width()) };
        if std::mem::take(&mut self.sep) && !self.empty {
            let (r, _) = ui.allocate_exact_size(vec2(w, 9.0), Sense::hover());
            ui.painter().hline(r.left() + 14.0 - PAD..=r.right() - 14.0 + PAD, r.top() + 4.0, Stroke::new(1.0, self.lk.border));
        }
        self.empty = false;
        ui.allocate_exact_size(vec2(w, h), sense)
    }

    fn row(&mut self, label: &str, hint: &str, mark: Mark<'_>, on: bool, sub: bool) -> Response {
        let (lk, still) = (self.lk, self.still);
        let hint = &*luna_core::i18n::keys(hint);
        let font = lk.font(1.0);
        let left = if matches!(mark, Mark::None) { TEXT } else { MARKED };
        let hint_w = if hint.is_empty() { 0.0 } else { text_w(self.ui, hint, font.clone()) + 34.0 };
        let want = text_w(self.ui, label, font.clone()) + hint_w + left + 48.0;
        let (r, resp) = self.next(want, (lk.size * 2.25).round(), if on { Sense::click() } else { Sense::hover() });
        let (ui, w) = (&mut *self.ui, r.width());
        if on && std::mem::take(&mut self.focus) {
            resp.request_focus();
        }
        if !ui.is_rect_visible(r) {
            return resp;
        }
        let open = sub && is_open(ui, &resp);
        let p = ui.painter();
        if on && (resp.hovered() && !still || resp.has_focus() || open) {
            p.rect_filled(r, lk.radius.min(6.0), lk.raised);
        }
        let at = pos2(r.left() + 19.0, r.center().y);
        match mark {
            Mark::None | Mark::Pick(false) => {}
            Mark::Check(true) => {
                let b = Rect::from_center_size(at, Vec2::splat(14.0));
                p.rect_filled(b, 3.0, lk.accent);
                lineicons::draw(p, at, 10.0, Icon::Check, lk.on_accent);
            }
            Mark::Check(false) => {
                p.rect_stroke(Rect::from_center_size(at, Vec2::splat(14.0)), 3.0, Stroke::new(1.2, lk.muted), StrokeKind::Inside);
            }
            Mark::Pick(true) => lineicons::draw(p, at, 11.0, Icon::Check, lk.accent),
            Mark::Dot(color, on) => {
                p.circle_filled(at, 5.0, color);
                if on {
                    p.circle_stroke(at, 8.0, Stroke::new(1.5, lk.accent));
                }
            }
            Mark::Paint(paint) => paint(p, Rect::from_center_size(at, Vec2::splat(16.0)), lk.accent),
        }
        let color = if on { lk.fg } else { lk.muted };
        let mut job = LayoutJob::simple_singleline(label.to_string(), font.clone(), color);
        job.wrap = TextWrapping::truncate_at_width((w - left - hint_w.max(26.0) - 4.0).max(40.0));
        let text = p.layout_job(job);
        p.galley(pos2(r.left() + left, r.center().y - text.size().y * 0.5), text, color);
        if sub {
            lineicons::draw(p, pos2(r.right() - 14.0, r.center().y), 10.0, Icon::ChevronRight, lk.muted);
        } else if !hint.is_empty() {
            p.text(pos2(r.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, hint, font, lk.muted);
        }
        resp
    }
}

/// ¿Está abierto el submenú de esa fila?
fn is_open(ui: &Ui, row: &Response) -> bool {
    MenuState::from_ui(ui, |state, _| state.open_item == Some(SubMenu::id_from_widget_id(row.id)))
}

/// El estilo de lo que va en un menú: las filas, seguidas.
pub fn look(st: &mut egui::Style) {
    menu_style(st);
    st.spacing.item_spacing = Vec2::ZERO;
}

fn fill(ui: &mut Ui, lk: Look, spot: Option<Pos2>, still: bool, focus: bool, add: impl FnOnce(&mut Menu)) {
    let room = (ui.ctx().content_rect().height() - 2.0 * PAD - 8.0).max(60.0);
    let mut area = ScrollArea::vertical().max_height(room).min_scrolled_height(room);
    // Recién abierto, desde el principio: no donde se dejó la otra vez.
    let (id, pass) = (ui.scope_id().with("visto"), ui.ctx().cumulative_pass_nr());
    let last: Option<u64> = ui.data_mut(|d| {
        let last = d.get_temp(id);
        d.insert_temp(id, pass);
        last
    });
    if last.is_none_or(|l| l + 1 < pass) {
        area = area.vertical_scroll_offset(0.0);
    }
    area.show(ui, |ui| add(&mut Menu { ui, lk, sep: false, empty: true, spot, still, focus }));
}

/// Un desplegable de Luna, con el menú que pinta `add`.
pub fn show(lk: &Look, popup: Popup<'_>, add: impl FnOnce(&mut Menu)) {
    open(lk, popup, None, (false, false), add);
}

/// Lo mismo; dice si está abierto.
fn open(lk: &Look, popup: Popup<'_>, spot: Option<Pos2>, (still, focus): (bool, bool), add: impl FnOnce(&mut Menu)) -> bool {
    let lk = *lk;
    let shown = popup.style(look).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| fill(ui, lk, spot, still, focus, add));
    shown.is_some_and(|r| !r.response.should_close())
}

/// Un menú en `pos` que no es de ninguna pieza. `first`: hay que abrirlo. Dice si sigue abierto.
pub fn at(lk: &Look, ctx: &Context, id: Id, pos: Pos2, first: bool, add: impl FnOnce(&mut Menu)) -> bool {
    let popup = Popup::new(id, ctx.clone(), pos, LayerId::new(Order::Foreground, id)).kind(PopupKind::Menu).layout(Layout::top_down_justified(Align::Min));
    open(lk, popup.open_memory(first.then_some(SetOpenCommand::Bool(true))), None, (false, false), add)
}

/// El menú del clic derecho sobre `resp`.
pub fn context(lk: &Look, resp: &Response, add: impl FnOnce(&mut Menu)) {
    show(lk, Popup::context_menu(resp), add);
}

/// El mismo menú, pedido con el teclado: en `at`. `first`: hay que abrirlo. Dice si sigue abierto.
pub fn context_at(lk: &Look, resp: &Response, at: Pos2, first: bool, add: impl FnOnce(&mut Menu)) -> bool {
    let popup = Popup::context_menu(resp).at_position(at);
    let popup = if first { popup.open_memory(Some(SetOpenCommand::Bool(true))) } else { popup };
    // Dónde estaba el ratón al abrirlo, hasta que se mueva de ahí.
    let rest = Id::unique("ratón al abrir el menú");
    let mouse = resp.ctx.input(|i| i.pointer.latest_pos());
    let still = resp.ctx.data_mut(|d| {
        if first {
            d.insert_temp(rest, mouse);
        } else if d.get_temp(rest) != Some(mouse) {
            d.remove::<Option<Pos2>>(rest);
        }
        d.get_temp::<Option<Pos2>>(rest).is_some()
    });
    open(lk, popup, Some(at), (still, first), add)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys_tests::Win;
    use egui::{Event, Key, Modifiers};

    const VIEWS: [&str; 6] = ["Iconos", "Compacta", "Lista", "Lista detallada", "Árbol", "Columnas"];

    fn find(seen: &[(String, Rect)], text: &str) -> Option<Rect> {
        seen.iter().find(|(s, _)| s == text).map(|x| x.1)
    }

    /// El menú de Luna, abierto, y lo que se ve.
    fn opened(w: &mut Win) -> Vec<(String, Rect)> {
        w.send(vec![]);
        let seen = w.send(vec![]);
        let logo = find(&seen, "Luna").expect("el botón del menú");
        w.click(logo.center());
        w.send(vec![])
    }

    /// Entero dentro de la ventana (o, si no cabe, con lo que se desplaza) a cualquier tamaño y
    /// con cualquier letra; y los atajos, sin pisar a los nombres.
    #[test]
    fn caben_en_la_ventana() {
        let mut w = Win::new(&["informe.txt"]);
        for font in [14.0, 24.0] {
            w.app.s.ui_font_size = font;
            w.app.restyle(&w.ctx.clone());
            for (width, height) in [(1100.0, 900.0), (700.0, 420.0), (480.0, 320.0)] {
                w.size = vec2(width, height);
                let before = {
                    w.send(vec![]);
                    w.send(vec![])
                };
                // Con la ventana estrecha el logo va sin nombre.
                let logo = crate::spots::one("logo");
                w.click(logo.center());
                let menu = crate::layout_tests::added(w.send(vec![]), &before);
                let at = format!("{width}×{height}, letra {font}: {menu:?}");
                let screen = Rect::from_min_size(egui::Pos2::ZERO, w.size);
                assert!(find(&menu, "Pestaña nueva").is_some(), "{at}");
                for (a, r) in &menu {
                    assert!(screen.contains_rect(*r), "{at}: «{a}» se sale");
                }
                crate::layout_tests::apart(&at, &menu);
                if find(&menu, "Salir").is_none() {
                    // No cabe entero: con la rueda se llega al final.
                    let at_row = find(&menu, "Ventana nueva").unwrap().center();
                    w.send(vec![Event::PointerMoved(at_row)]);
                    for _ in 0..20 {
                        w.send(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -300.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE }]);
                    }
                    let end = w.send(vec![]);
                    assert!(find(&end, "Salir").is_some_and(|r| screen.contains_rect(r)), "{width}×{height}, letra {font}: no se llega a «Salir»: {end:?}");
                }
                w.press(Key::Escape, Modifiers::NONE);
                assert!(find(&w.send(vec![]), "Salir").is_none());
            }
        }
    }

    /// Un submenú se abre al pasar por su fila, pegado al panel, y elegir en él lo cierra todo.
    #[test]
    fn los_submenus() {
        let mut w = Win::new(&["informe.txt"]);
        w.size = vec2(1100.0, 900.0);
        let before = w.send(vec![]);
        let menu = opened(&mut w);
        let view = find(&crate::layout_tests::added(menu, &before), "Vista").expect("la fila «Vista»");
        w.send(vec![Event::PointerMoved(view.center())]);
        for _ in 0..3 {
            w.send(vec![]);
        }
        let seen = w.send(vec![]);
        let rows: Vec<Rect> = VIEWS.iter().map(|v| find(&seen, v).unwrap_or_else(|| panic!("no está «{v}»: {seen:?}"))).collect();
        // La primera, a la altura de su fila; todas, a la derecha del menú.
        assert!((rows[0].center().y - view.center().y).abs() <= 1.5, "{:?} y {view:?}", rows[0]);
        assert!(rows.iter().all(|r| r.left() > view.right() && r.left() == rows[0].left()));
        w.send(vec![Event::PointerMoved(rows[1].center())]);
        w.click(rows[1].center());
        assert_eq!(w.app.pane().mode, 1);
        let after = w.send(vec![]);
        assert!(find(&after, "Salir").is_none() && find(&after, "Columnas").is_none(), "el menú sigue abierto: {after:?}");
    }

    /// Lo que no vale ahora no hace nada ni cierra el menú.
    #[test]
    fn lo_apagado_no_responde() {
        let mut w = Win::new(&["informe.txt"]);
        w.size = vec2(1100.0, 900.0);
        let menu = opened(&mut w);
        let undo = find(&menu, "Ctrl+Z").expect("la fila de deshacer");
        let after = w.click(undo.center());
        assert!(find(&after, "Salir").is_some(), "el menú se ha cerrado");
        // Y con el teclado: las flechas pasan de una fila a otra e Intro la elige, sin mover
        // ni abrir nada de la lista.
        w.press(Key::ArrowDown, Modifiers::NONE);
        w.press(Key::Enter, Modifiers::NONE);
        assert_eq!(w.app.tabs.len(), 2, "Intro no ha elegido «Pestaña nueva»");
        assert!(find(&w.send(vec![]), "Salir").is_none());
        assert!(w.app.pane().selected.is_empty());
    }
}
