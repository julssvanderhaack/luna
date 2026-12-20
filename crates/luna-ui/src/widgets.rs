//! Las piezas de las subventanas, dibujadas como en Cid con los colores del tema: el
//! marco (fondo oscurecido, panel con borde de acento y título en negrita), botones
//! rellenos y con borde, campos, casillas, botones de elección, pasos y enlaces.

use crate::app::LunaApp;
use crate::lineicons::{self, Icon};
use crate::theme::{alpha, mix, Palette};
use egui::{pos2, vec2, Align2, Color32, FontFamily, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use luna_core::i18n::tr;

/// Los colores de Cid sobre la paleta de Luna, la letra de la interfaz y la redondez.
#[derive(Clone, Copy)]
pub struct Look {
    pub pal: Palette,
    /// Tamaño de la letra de la interfaz (puntos de egui).
    pub size: f32,
    pub radius: f32,
    pub surface: Color32,
    pub raised: Color32,
    pub border: Color32,
    pub fg: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
}

impl Look {
    pub fn new(pal: Palette, size: f32) -> Look {
        let surface = pal.bg;
        Look {
            pal,
            size,
            radius: pal.r as f32,
            surface,
            raised: pal.bg_light,
            border: pal.muted,
            fg: pal.fg,
            muted: pal.fg_dim,
            accent: pal.accent,
            on_accent: pal.accent_text,
        }
    }

    /// El alto de los botones y los campos (el de Cid: 2,5 veces la letra).
    pub fn bh(&self) -> f32 {
        (self.size * 2.5).round()
    }

    pub fn font(&self, k: f32) -> FontId {
        FontId::proportional((self.size * k * 2.0).round() / 2.0)
    }

    pub fn bold(&self, k: f32) -> FontId {
        FontId::new((self.size * k * 2.0).round() / 2.0, FontFamily::Name("bold".into()))
    }

    pub fn mono(&self, k: f32) -> FontId {
        FontId::monospace((self.size * k * 2.0).round() / 2.0)
    }

    /// La redondez de una pieza de alto `h`: la de los ajustes, sin pasar de la píldora.
    pub fn rad(&self, h: f32) -> f32 {
        self.radius.min(h * 0.5)
    }

    /// La escala de la letra respecto a la de serie (14 pt), para los anchos fijos.
    pub fn k(&self) -> f32 {
        (self.size / 14.0).clamp(0.8, 2.0)
    }
}

impl LunaApp {
    /// El aspecto de las subventanas con el tema y la letra de ahora.
    pub fn look(&self) -> Look {
        Look::new(self.pal, self.s.ui_font_size as f32)
    }
}

pub fn text_w(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), font, Color32::WHITE).size().x
}

/// Lo que devuelve una subventana: si se pulsó Esc (siendo la de arriba y sin desplegables).
pub struct Shown {
    pub esc: bool,
}

/// Las partes de una subventana: la cabecera (fija), el cuerpo (que se desplaza si no cabe
/// a lo alto de la ventana) y el pie (fijo, con los botones).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Head,
    Body,
    Foot,
}

/// Los márgenes del panel (los de Cid) y el grosor de su borde.
const MARGIN: egui::Margin = egui::Margin { left: 26, right: 26, top: 20, bottom: 22 };
const EDGE: f32 = 2.0;

fn panel(lk: &Look) -> egui::Frame {
    egui::Frame::new().fill(lk.surface).stroke(Stroke::new(EDGE, lk.accent)).corner_radius((lk.radius + 2.0).min(255.0) as u8).inner_margin(MARGIN)
}

/// Lo que sobra del panel alrededor de lo de dentro, a lo ancho y a lo alto.
fn chrome() -> egui::Vec2 {
    vec2(MARGIN.sum().x + 2.0 * EDGE, MARGIN.sum().y + 2.0 * EDGE)
}

fn backdrop(lk: &Look) -> Color32 {
    alpha(Color32::BLACK, if lk.pal.dark { 128 } else { 64 })
}

/// El marco de una subventana, como el de Cid: el resto de la ventana oscurecido y sin
/// responder, y el panel en el centro, del color de las listas y con el borde de acento.
/// `width` (a la letra de 14 pt) crece con la letra y nunca pasa de la ventana; si lo de
/// dentro no cabe a lo alto, el cuerpo se desplaza y la cabecera y el pie se quedan.
/// `add` se llama una vez por cada parte.
pub fn modal(ctx: &egui::Context, id: &str, lk: &Look, width: f32, title: &str, mut add: impl FnMut(&mut Ui, Part)) -> Shown {
    let screen = ctx.content_rect();
    let width = (width * lk.k()).min(screen.width() - 30.0).max(200.0);
    let r = egui::Modal::new(egui::Id::unique(("luna-dialogo", id))).frame(panel(lk)).backdrop_color(backdrop(lk)).show(ctx, |ui| {
        ui.set_width(width - chrome().x);
        ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
        let top = ui.cursor().top();
        if !title.is_empty() {
            ui.add(egui::Label::new(RichText::new(title).font(lk.bold(1.15)).color(lk.fg)).wrap());
            ui.add_space(6.0);
        }
        add(ui, Part::Head);
        // Lo que queda para el cuerpo: la ventana menos el resto del panel y el pie.
        let used = ui.cursor().top() - top;
        let max_h = (screen.height() - 30.0 - chrome().y - used - (lk.bh() + 24.0)).max(60.0);
        egui::ScrollArea::vertical().id_salt("cuerpo").max_height(max_h).auto_shrink([false, true]).show(ui, |ui| add(ui, Part::Body));
        add(ui, Part::Foot);
    });
    let esc = r.is_top_modal && !r.any_popup_open && ctx.input(|i| i.key_pressed(egui::Key::Escape));
    Shown { esc }
}

/// Lo que hay entre el título de una subventana de tamaño fijo y lo de debajo.
const TITLE_GAP: f32 = 16.0;

fn title_h(ui: &Ui, lk: &Look) -> f32 {
    ui.fonts_mut(|f| f.row_height(&lk.bold(1.15)))
}

/// Dónde va el título, sobre el sitio `r` que da `modal_fixed`.
pub fn title_rect(ui: &Ui, lk: &Look, r: Rect) -> Rect {
    let bottom = r.top() - TITLE_GAP;
    Rect::from_min_max(pos2(r.left(), bottom - title_h(ui, lk)), pos2(r.right() - lk.bh() - 8.0, bottom))
}

/// Un botón en la esquina de arriba a la derecha, a la altura del título. `r`: el sitio que da
/// `modal_fixed`.
pub fn corner_button(ui: &mut Ui, lk: &Look, r: Rect, id: egui::Id, icon: Icon, tip: &str) -> (Rect, bool) {
    let side = (lk.bh() * 0.8).round();
    let at = pos2(r.right() - side * 0.5, r.top() - TITLE_GAP - title_h(ui, lk) * 0.5);
    let spot = Rect::from_center_size(at, vec2(side, side));
    (spot, flat_button(ui, lk, spot, id, icon, false).on_hover_text(tip).clicked())
}

/// Una subventana de tamaño fijo (la de Ajustes, para que no salte de una página a otra):
/// `size` se recorta a la ventana y `add` coloca lo suyo en el rectángulo de debajo del
/// título, que cambia con la ventana.
pub fn modal_fixed(ctx: &egui::Context, id: &str, lk: &Look, size: egui::Vec2, title: &str, add: impl FnOnce(&mut Ui, Rect)) -> Shown {
    let screen = ctx.content_rect();
    let size = vec2(size.x.min(screen.width() - 30.0).max(240.0), size.y.min(screen.height() - 30.0).max(200.0));
    let r = egui::Modal::new(egui::Id::unique(("luna-dialogo", id))).frame(panel(lk)).backdrop_color(backdrop(lk)).show(ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(size - chrome(), Sense::hover());
        let mut top = rect.top();
        if !title.is_empty() {
            // Cortado si no cabe, y dejando sitio a un botón en la esquina.
            let h = title_h(ui, lk);
            line(ui.painter(), pos2(rect.left(), rect.top() + h * 0.5), rect.width() - lk.bh() - 8.0, title, lk.bold(1.15), lk.fg);
            top += h + TITLE_GAP;
        }
        let inner = Rect::from_min_max(pos2(rect.left(), top), rect.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(rect.expand2(vec2(MARGIN.left as f32, MARGIN.top as f32)).intersect(ui.clip_rect()));
        child.spacing_mut().item_spacing = vec2(10.0, 8.0);
        add(&mut child, inner);
    });
    let esc = r.is_top_modal && !r.any_popup_open && ctx.input(|i| i.key_pressed(egui::Key::Escape));
    Shown { esc }
}

/// Cuánto se aparta cada subventana suelta de la anterior, y el borde por el que se estiran.
const STEP: f32 = 26.0;
const GRIP: f32 = 6.0;

/// Una subventana suelta, que deja seguir usando lo de debajo: se mueve cogiéndola por donde no
/// haya nada y se estira por la derecha y por abajo. `size` es lo que mide (en pantalla, lo que
/// quepa); `nth`, cuántas se habían abierto antes; `front`, si es la que tiene el teclado. Devuelve
/// si hay que cerrarla: porque lo dice `add` o por la × .
#[allow(clippy::too_many_arguments)]
pub fn floating(ctx: &egui::Context, id: egui::Id, lk: &Look, size: &mut egui::Vec2, nth: usize, title: &str, front: bool, add: impl FnOnce(&mut Ui, Rect) -> bool) -> bool {
    let screen = ctx.content_rect();
    let most = (screen.size() - Vec2::splat(24.0)).max(Vec2::splat(120.0));
    let least = vec2(300.0 * lk.k(), 260.0).min(most);
    let now = size.clamp(least, most).floor();
    let at = screen.center() - now * 0.5 + Vec2::splat((nth % 6) as f32 * STEP);
    let shadow = egui::Shadow { offset: [0, 6], blur: 22, spread: 0, color: alpha(Color32::BLACK, if lk.pal.dark { 120 } else { 60 }) };
    let frame = panel(lk).stroke(Stroke::new(EDGE, if front { lk.accent } else { lk.border })).shadow(shadow);
    let shown = egui::Area::new(id).order(egui::Order::Middle).default_pos(at).show(ctx, |ui| {
        let shown = frame.show(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(now - chrome(), Sense::hover());
            let h = title_h(ui, lk);
            line(ui.painter(), pos2(rect.left(), rect.top() + h * 0.5), rect.width() - lk.bh() - 8.0, title, lk.bold(1.15), lk.fg);
            let inner = Rect::from_min_max(pos2(rect.left(), rect.top() + h + TITLE_GAP), rect.max);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
            child.set_clip_rect(rect.expand2(vec2(MARGIN.left as f32, MARGIN.top as f32)).intersect(ui.clip_rect()));
            child.spacing_mut().item_spacing = vec2(10.0, 8.0);
            let (spot, hit) = corner_button(&mut child, lk, inner, id.with("cerrar"), Icon::Close, &tr("Cerrar"));
            crate::spots::mark("suelta-cerrar", spot);
            add(&mut child, inner) | hit
        });
        // Los bordes por los que se estira.
        let r = shown.response.rect;
        let edges = [("derecha", Rect::from_min_max(pos2(r.right() - GRIP, r.top()), r.max), egui::CursorIcon::ResizeHorizontal), ("abajo", Rect::from_min_max(pos2(r.left(), r.bottom() - GRIP), r.max), egui::CursorIcon::ResizeVertical), ("esquina", Rect::from_min_max(r.max - Vec2::splat(GRIP * 2.5), r.max), egui::CursorIcon::ResizeNwSe)];
        for (i, (name, edge, cursor)) in edges.into_iter().enumerate() {
            let resp = ui.interact(edge, id.with(name), Sense::drag()).on_hover_and_drag_cursor(cursor);
            if let Some(to) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
                // Sin pasar de la ventana: si no, al crecer se movería hacia el otro lado.
                let want = (to - r.min + Vec2::splat(GRIP * 0.5)).clamp(least, (screen.max - r.min).max(least));
                *size = vec2(if i == 1 { now.x } else { want.x }, if i == 0 { now.y } else { want.y });
            }
        }
        shown.inner
    });
    crate::spots::mark("suelta", shown.response.rect);
    shown.inner
}

/// ¿Hay algo suelto encima de la ventana en ese punto?
pub fn covered(ctx: &egui::Context, at: egui::Pos2) -> bool {
    ctx.layer_id_at(at).is_some_and(|l| l.order != egui::Order::Background)
}

/// La fila de botones de abajo, a la derecha (se añaden de derecha a izquierda); si no
/// caben, siguen en otra fila.
pub fn buttons_right<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(8.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true), |ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
        add(ui)
    })
    .inner
}

/// El botón que deja una subventana en la barra de estado, para seguir con otra cosa.
pub fn park_button(ui: &mut Ui, lk: &Look, r: Rect) -> bool {
    let (at, hit) = corner_button(ui, lk, r, egui::Id::unique("guardar-ventana"), Icon::Minus, &tr("Dejarla en la barra de estado"));
    crate::spots::mark("guardar", at);
    hit
}

/// Un botón relleno, como los de las páginas de Ajustes. `on`: encendido, en el acento.
pub fn fill_button(ui: &mut Ui, lk: &Look, label: &str, on: bool) -> Response {
    let w = text_w(ui, label, lk.bold(1.0)) + 30.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, lk.bh()), Sense::click());
    filled(ui, lk, rect, resp, label, on)
}

/// El mismo, en un sitio fijo.
pub fn fill_button_at(ui: &mut Ui, lk: &Look, rect: Rect, id: egui::Id, label: &str, on: bool) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    filled(ui, lk, rect, resp, label, on)
}

fn filled(ui: &Ui, lk: &Look, rect: Rect, resp: Response, label: &str, on: bool) -> Response {
    let (bg, fg) = if on {
        (lk.accent, lk.on_accent)
    } else if resp.is_pointer_button_down_on() {
        (lk.border, lk.fg)
    } else if resp.hovered() {
        (mix(lk.raised, lk.border, 0.6), lk.fg)
    } else {
        (lk.raised, lk.fg)
    };
    ui.painter().rect_filled(rect, lk.rad(rect.height()), bg);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, if on { lk.bold(1.0) } else { lk.font(1.0) }, fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Un botón con borde: el de acento es el principal («Aceptar», «Cerrar»); el otro, neutro.
pub fn outline_button(ui: &mut Ui, lk: &Look, label: &str, primary: bool) -> Response {
    outline_button_if(ui, lk, label, primary, true)
}

/// El mismo, que puede no valer ahora (`on` = falso): en gris y sin responder.
pub fn outline_button_if(ui: &mut Ui, lk: &Look, label: &str, primary: bool, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(outline_w(ui, lk, label), lk.bh()), if on { Sense::click() } else { Sense::hover() });
    outlined(ui, lk, rect, resp, label, primary, on)
}

/// El mismo, neutro, a la derecha de `area` y con su alto, para las barras estrechas.
pub fn outline_button_right(ui: &mut Ui, lk: &Look, area: Rect, id: egui::Id, label: &str, on: bool) -> Response {
    let rect = Rect::from_min_max(pos2(area.right() - outline_w(ui, lk, label), area.top()), area.max);
    let resp = ui.interact(rect, id, if on { Sense::click() } else { Sense::hover() });
    outlined(ui, lk, rect, resp, label, false, on)
}

/// Lo que mide un botón con borde.
fn outline_w(ui: &Ui, lk: &Look, label: &str) -> f32 {
    (text_w(ui, label, lk.bold(1.0)) + 34.0).max(110.0)
}

fn outlined(ui: &Ui, lk: &Look, rect: Rect, resp: Response, label: &str, primary: bool, on: bool) -> Response {
    let color = if primary && on { lk.accent } else { lk.border };
    let rad = lk.rad(rect.height());
    if on && resp.hovered() {
        ui.painter().rect_filled(rect, rad, mix(lk.surface, color, 0.25));
    }
    let faint = |c: Color32| if on { c } else { mix(lk.surface, c, 0.55) };
    ui.painter().rect_stroke(rect, rad, Stroke::new(1.5, faint(color)), StrokeKind::Inside);
    let ink = if !on { faint(lk.muted) } else if primary { lk.accent } else { lk.fg };
    let w = text_w(ui, label, lk.bold(1.0)).min(rect.width() - 16.0);
    line(ui.painter(), pos2(rect.center().x - w * 0.5, rect.center().y), w + 1.0, label, lk.bold(1.0), ink);
    if on { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// Un botón del pie de una subventana de tamaño fijo.
#[derive(Default)]
pub struct Button<'a> {
    pub label: &'a str,
    pub primary: bool,
    /// No vale ahora; `tip` puede decir por qué.
    pub off: bool,
    pub tip: &'a str,
    /// En la punta de la izquierda, y no en la derecha.
    pub left: bool,
}

/// Cómo queda un pie: el botón que se pulsa, el sitio de encima y lo que sobra a la izquierda de
/// los botones de la fila de abajo.
pub struct Foot {
    pub hit: Option<usize>,
    pub above: Rect,
    pub free: Rect,
}

/// Los botones del pie de `r`, en una fila o en las que hagan falta si no caben.
pub fn foot_buttons(ui: &mut Ui, lk: &Look, r: Rect, list: &[Button]) -> Foot {
    const GAP: f32 = 10.0;
    let scope = ui.scope_id();
    let widths: Vec<f32> = list.iter().map(|b| outline_w(ui, lk, b.label).min(r.width())).collect();
    // Las filas, cada una con los que le caben: de abajo arriba, para que los últimos (los de
    // aceptar y cancelar) vayan siempre abajo.
    let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
    let mut used = 0.0;
    for i in (0..list.len()).rev() {
        if used > 0.0 && used + GAP + widths[i] > r.width() {
            lines.push(Vec::new());
            used = 0.0;
        }
        used += widths[i] + if used > 0.0 { GAP } else { 0.0 };
        lines.last_mut().unwrap().insert(0, i);
    }
    let mut hit = None;
    let mut free = Rect::NOTHING;
    let mut y = r.bottom();
    for ids in &lines {
        let (mut x, mut end) = (r.left(), r.right());
        let mut place = |i: usize, at: f32| {
            let b = &list[i];
            let rect = Rect::from_min_size(pos2(at, y - lk.bh()), vec2(widths[i], lk.bh()));
            let resp = ui.interact(rect, scope.with(("boton-pie", i, b.label)), if b.off { Sense::hover() } else { Sense::click() });
            let resp = outlined(ui, lk, rect, resp, b.label, b.primary, !b.off);
            if resp.clicked() {
                hit = Some(i);
            }
            if !b.tip.is_empty() {
                resp.on_hover_text(b.tip);
            }
        };
        for &i in ids.iter().filter(|i| list[**i].left) {
            place(i, x);
            x += widths[i] + GAP;
        }
        for &i in ids.iter().rev().filter(|i| !list[**i].left) {
            end -= widths[i];
            place(i, end);
            end -= GAP;
        }
        if y == r.bottom() {
            free = Rect::from_min_max(pos2(x, y - lk.bh()), pos2(end.max(x), y));
        }
        y -= lk.bh() + 8.0;
    }
    Foot { hit, above: Rect::from_min_max(r.min, pos2(r.right(), y - 6.0)), free }
}

/// Una caja de texto de una línea con el borde de acento mientras tiene el teclado.
/// `width` (a la letra de 14 pt) crece con la letra, sin pasar del ancho que queda.
pub fn field(ui: &mut Ui, lk: &Look, id: egui::Id, text: &mut String, hint: &str, width: f32) -> Response {
    let width = (width * lk.k()).min(ui.available_width()).max(80.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, lk.bh()), Sense::hover());
    field_at(ui, lk, rect, id, text, hint)
}

pub fn field_at(ui: &mut Ui, lk: &Look, rect: Rect, id: egui::Id, text: &mut String, hint: &str) -> Response {
    field_font(ui, lk, rect, id, text, hint, lk.font(1.0))
}

/// Para una contraseña: lo escrito sale como puntos.
pub fn secret_field(ui: &mut Ui, lk: &Look, id: egui::Id, text: &mut String) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), lk.bh()), Sense::hover());
    boxed_field(ui, lk, rect, id, text, "", lk.font(1.0), true)
}

/// El mismo con otra letra.
pub fn field_font(ui: &mut Ui, lk: &Look, rect: Rect, id: egui::Id, text: &mut String, hint: &str, font: FontId) -> Response {
    boxed_field(ui, lk, rect, id, text, hint, font, false)
}

#[allow(clippy::too_many_arguments)]
fn boxed_field(ui: &mut Ui, lk: &Look, rect: Rect, id: egui::Id, text: &mut String, hint: &str, font: FontId, secret: bool) -> Response {
    let focused = ui.memory(|m| m.has_focus(id));
    let rad = lk.rad(rect.height());
    ui.painter().rect_filled(rect, rad, lk.surface);
    ui.painter().rect_stroke(rect, rad, Stroke::new(if focused { 1.5 } else { 1.0 }, if focused { lk.accent } else { lk.border }), StrokeKind::Inside);
    let inner = rect.shrink2(vec2(9.0, 2.0));
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(font)
        .text_color(lk.fg)
        .hint_text(RichText::new(hint).color(lk.muted))
        .desired_width(inner.width())
        .align(Align2::LEFT_CENTER)
        .password(secret)
        .margin(egui::Margin::ZERO);
    ui.put(inner, edit)
}

/// Una caja de texto de varias líneas, que se desplaza si no cabe lo escrito.
pub fn text_area(ui: &mut Ui, lk: &Look, rect: Rect, id: egui::Id, text: &mut String, hint: &str) -> Response {
    let focused = ui.memory(|m| m.has_focus(id));
    ui.painter().rect_filled(rect, lk.radius, lk.surface);
    ui.painter().rect_stroke(rect, lk.radius, Stroke::new(if focused { 1.5 } else { 1.0 }, if focused { lk.accent } else { lk.border }), StrokeKind::Inside);
    let inner = rect.shrink2(vec2(9.0, 7.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(id));
    child.set_clip_rect(inner.expand(2.0).intersect(ui.clip_rect()));
    let edit = |ui: &mut Ui| {
        let edit = egui::TextEdit::multiline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(lk.font(1.0))
            .text_color(lk.fg)
            .hint_text(RichText::new(hint).color(lk.muted))
            .desired_width(f32::INFINITY)
            .min_size(inner.size())
            .margin(egui::Margin::ZERO);
        ui.add(edit)
    };
    egui::ScrollArea::vertical().id_salt("texto").auto_shrink([false, false]).show(&mut child, edit).inner
}

/// El lado de la caja de una casilla.
fn box_side(lk: &Look) -> f32 {
    (lk.size * 1.15).round()
}

/// Lo que ocupa una casilla a lo ancho con su texto en una línea.
pub fn checkbox_w(ui: &Ui, lk: &Look, label: &str) -> f32 {
    box_side(lk) + 8.0 + text_w(ui, label, lk.font(1.0))
}

/// La caja de una casilla.
fn tick(p: &egui::Painter, lk: &Look, b: Rect, on: bool, hot: bool) {
    let (side, rad) = (b.width(), (lk.radius * 0.6).min(4.0));
    if !on {
        p.rect_filled(b, rad, lk.surface);
        p.rect_stroke(b, rad, Stroke::new(1.0, if hot { lk.muted } else { lk.border }), StrokeKind::Inside);
        return;
    }
    p.rect_filled(b, rad, lk.accent);
    let at = [pos2(b.left() + side * 0.22, b.center().y), pos2(b.left() + side * 0.42, b.bottom() - side * 0.26), pos2(b.right() - side * 0.2, b.top() + side * 0.26)];
    p.line(at.to_vec(), Stroke::new(2.0, lk.on_accent));
}

/// Una casilla con su texto (la de Cid: cuadrada, rellena de acento al marcarla). Si el
/// texto no cabe en lo que queda de ancho, sigue en otra línea.
pub fn checkbox(ui: &mut Ui, lk: &Look, value: &mut bool, label: &str) -> Response {
    let font = lk.font(1.0);
    let side = box_side(lk);
    let wrap = (ui.available_width() - side - 8.0).max(60.0);
    let galley = ui.painter().layout(label.to_string(), font, lk.fg, wrap);
    let gh = galley.size().y;
    let first = galley.rows.first().map(|r| r.rect().height()).unwrap_or(gh);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(side + 8.0 + galley.size().x, (gh + 8.0).max(lk.bh())), Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    let p = ui.painter();
    // La caja, a la altura de la primera línea del texto.
    let text_top = rect.center().y - gh * 0.5;
    let b = Rect::from_min_size(pos2(rect.left(), text_top + first * 0.5 - side * 0.5), vec2(side, side));
    tick(p, lk, b, *value, resp.hovered());
    p.galley(pos2(b.right() + 8.0, text_top), galley, lk.fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// La misma en un sitio fijo, con el texto en una línea. `off`: no vale ahora.
pub fn checkbox_at(ui: &mut Ui, lk: &Look, rect: Rect, id: egui::Id, value: &mut bool, label: &str, off: bool) -> Response {
    let mut resp = ui.interact(rect, id, if off { Sense::hover() } else { Sense::click() });
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    let side = box_side(lk);
    let b = Rect::from_min_size(pos2(rect.left(), rect.center().y - side * 0.5), vec2(side, side));
    tick(ui.painter(), lk, b, *value, resp.hovered() && !off);
    let ink = if off { lk.muted } else { lk.fg };
    line(ui.painter(), pos2(b.right() + 8.0, rect.center().y), rect.right() - b.right() - 7.0, label, lk.font(1.0), ink);
    if off { resp } else { resp.on_hover_cursor(egui::CursorIcon::PointingHand) }
}

/// Una casilla que puede estar a medias (`None`: unos sí y otros no). `off`: no vale ahora.
/// Devuelve si se pulsa.
pub fn checkbox3(ui: &mut Ui, lk: &Look, value: Option<bool>, label: &str, off: bool) -> bool {
    let w = checkbox_w(ui, lk, label).min(ui.available_width());
    let (rect, _) = ui.allocate_exact_size(vec2(w, lk.bh()), Sense::hover());
    let resp = checkbox_at(ui, lk, rect, ui.scope_id().with(("casilla", label)), &mut (value == Some(true)), label, off);
    if value.is_none() && !off {
        let side = box_side(lk);
        let c = pos2(rect.left() + side * 0.5, rect.center().y);
        ui.painter().rect_filled(Rect::from_center_size(c, Vec2::splat((side * 0.5).round())), 1.0, lk.accent);
    }
    resp.clicked()
}

/// La casilla de una fila de una lista, sin texto, con `at` en el centro. Devuelve si se pulsa.
pub fn check_at(ui: &mut Ui, lk: &Look, at: egui::Pos2, id: egui::Id, on: bool) -> bool {
    let side = box_side(lk);
    // Se acierta también un poco fuera de la caja.
    let resp = ui.interact(Rect::from_center_size(at, vec2(side + 8.0, side + 8.0)), id, Sense::click());
    tick(ui.painter(), lk, Rect::from_center_size(at, vec2(side, side)), on, resp.hovered());
    resp.clicked()
}


/// Una elección entre pocas opciones: un botón por opción, el elegido en el acento (como
/// el idioma en los ajustes de Cid). Devuelve si cambió.
pub fn choice<T: PartialEq + Clone>(ui: &mut Ui, lk: &Look, value: &mut T, options: &[(T, String)]) -> bool {
    let mut changed = false;
    ui.spacing_mut().item_spacing.x = 8.0;
    for (v, label) in options {
        let on = *value == *v;
        if fill_button(ui, lk, label, on).clicked() && !on {
            *value = v.clone();
            changed = true;
        }
    }
    changed
}

/// Menos, el valor, más y «Por defecto» (como el de Cid): −1, +1 o 0 (volver al de serie).
pub fn stepper(ui: &mut Ui, lk: &Look, value: &str, is_default: bool) -> Option<i32> {
    let mut out = None;
    let h = lk.bh();
    let rad = lk.rad(h);
    ui.spacing_mut().item_spacing.x = 0.0;
    for (icon, d) in [(Icon::Minus, -1), (Icon::Minus, 0), (Icon::Plus, 1)] {
        if d == 0 {
            let (r, _) = ui.allocate_exact_size(vec2(110.0, h), Sense::hover());
            ui.painter().text(r.center(), Align2::CENTER_CENTER, value, lk.bold(1.0), lk.fg);
            continue;
        }
        let (r, resp) = ui.allocate_exact_size(vec2(h, h), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, rad, lk.raised);
        }
        ui.painter().rect_stroke(r, rad, Stroke::new(1.3, lk.accent), StrokeKind::Inside);
        lineicons::draw(ui.painter(), r.center(), (lk.size * 0.8).round(), icon, lk.fg);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            out = Some(d);
        }
    }
    ui.add_space(18.0);
    let label = tr("Por defecto");
    let w = text_w(ui, &label, lk.font(1.0));
    let (r, resp) = ui.allocate_exact_size(vec2(w + 8.0, h), if is_default { Sense::hover() } else { Sense::click() });
    let c = if is_default { lk.muted } else if resp.hovered() { lk.accent } else { lk.fg };
    ui.painter().text(r.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, label, lk.font(1.0), c);
    if !is_default && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        out = Some(0);
    }
    out
}

/// Lo que mide a lo ancho `number`, con sitio para `text`.
pub fn number_w(ui: &Ui, lk: &Look, text: &str) -> f32 {
    2.0 * lk.bh() + 12.0 + text_w(ui, text, lk.font(1.0)) + 26.0
}

/// Un número de 0 a `max` entre menos y más, que también se escribe. `zero`: lo que se lee en
/// lugar del cero. Devuelve si cambia.
pub fn number(ui: &mut Ui, lk: &Look, rect: Rect, id: egui::Id, value: &mut u32, max: u32, zero: &str) -> bool {
    let before = *value;
    let typed = id.with("escrito");
    let focused = ui.memory(|m| m.has_focus(id));
    // Mientras se escribe se ve lo escrito, aunque esté a medias.
    let mut text = ui.data(|d| d.get_temp::<String>(typed)).filter(|_| focused).unwrap_or_else(|| if *value == 0 && !focused && !zero.is_empty() { zero.to_string() } else { value.to_string() });
    let h = rect.height();
    for (icon, x, up) in [(Icon::Minus, rect.left(), false), (Icon::Plus, rect.right() - h, true)] {
        let b = Rect::from_min_size(pos2(x, rect.top()), vec2(h, h));
        let resp = ui.interact(b, id.with(up), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(b, lk.rad(h), lk.raised);
        }
        ui.painter().rect_stroke(b, lk.rad(h), Stroke::new(1.3, lk.accent), StrokeKind::Inside);
        lineicons::draw(ui.painter(), b.center(), (lk.size * 0.8).round(), icon, lk.fg);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *value = if up { value.saturating_add(1).min(max) } else { value.saturating_sub(1) };
            text = value.to_string();
        }
    }
    let field = Rect::from_min_max(pos2(rect.left() + h + 6.0, rect.top()), pos2(rect.right() - h - 6.0, rect.bottom()));
    let resp = field_at(ui, lk, field, id, &mut text, "");
    if resp.changed() {
        text.retain(|c| c.is_ascii_digit());
        *value = text.parse::<u64>().unwrap_or(0).min(max as u64) as u32;
    }
    if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(typed, text));
    } else {
        ui.data_mut(|d| d.remove::<String>(typed));
    }
    *value != before
}

/// Un enlace: en el acento, subrayado.
pub fn link(ui: &mut Ui, lk: &Look, text: &str) -> Response {
    let w = text_w(ui, text, lk.font(1.0));
    let (r, resp) = ui.allocate_exact_size(vec2(w, lk.size * 1.6), Sense::click());
    let color = if resp.hovered() { lk.fg } else { lk.accent };
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, text, lk.font(1.0), color);
    ui.painter().hline(r.left()..=r.right(), r.center().y + lk.size * 0.65, Stroke::new(1.0, color));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// La línea que separa la cabecera de una subventana de su contenido.
pub fn separator(ui: &mut Ui, lk: &Look) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(r.left() - 6.0..=r.right() + 6.0, r.center().y, Stroke::new(1.0, lk.border));
}

// ---- Desplegables (los de Cid) ----

/// Un botón de desplegable (el de Cid: relleno, sin borde, con la flecha a la derecha),
/// con `paint` para su contenido.
pub fn combo_button(ui: &mut Ui, lk: &Look, width: f32, paint: impl FnOnce(&egui::Painter, Rect)) -> (Rect, egui::Response) {
    let (r, resp) = ui.allocate_exact_size(vec2(width, lk.bh()), Sense::click());
    let rad = lk.radius.min(r.height() * 0.5);
    let p = ui.painter();
    p.rect_filled(r, rad, if resp.hovered() { mix(lk.raised, lk.border, 0.6) } else { lk.raised });
    paint(p, r);
    lineicons::draw(p, pos2(r.right() - 16.0, r.center().y + 1.0), 9.0, Icon::ChevronDown, lk.muted);
    (r, resp.on_hover_cursor(egui::CursorIcon::PointingHand))
}

/// Cierra un desplegable al pulsar fuera de él (y de su botón) o con Esc.
pub fn closes(ctx: &egui::Context, area: Rect, button: Rect) -> bool {
    let (pressed, esc, pos) = ctx.input(|i| (i.pointer.any_pressed(), i.key_pressed(egui::Key::Escape), i.pointer.interact_pos()));
    esc || (pressed && pos.is_some_and(|p| !area.contains(p) && !button.contains(p)))
}

/// El marco de un desplegable (el de Cid: del color de las listas, con borde).
pub fn drop_frame(lk: &Look) -> egui::Frame {
    egui::Frame::new().fill(lk.surface).stroke(Stroke::new(1.0, lk.border)).corner_radius(8).inner_margin(6)
}

/// Dónde abrir un desplegable que quiere `want` de alto: debajo de `button` o, si ahí no
/// cabe y encima hay más sitio, encima. Devuelve la esquina, cuál es y el alto que cabe.
pub fn drop_place(ctx: &egui::Context, button: Rect, want: f32) -> (egui::Pos2, Align2, f32) {
    let screen = ctx.content_rect();
    let below = screen.bottom() - button.bottom() - 16.0;
    let above = button.top() - screen.top() - 16.0;
    if below >= want.min(260.0) || below >= above {
        (button.left_bottom() + vec2(0.0, 4.0), Align2::LEFT_TOP, below.min(want).max(90.0))
    } else {
        (button.left_top() - vec2(0.0, 4.0), Align2::LEFT_BOTTOM, above.min(want).max(90.0))
    }
}

/// La lista de un desplegable que cuelga de `button`: mide `height` (si no cabe, se desplaza)
/// y `add` pone sus filas. Devuelve lo que diga `add` y si hay que cerrarla.
pub fn drop_down<R>(ctx: &egui::Context, lk: &Look, id: egui::Id, button: Rect, width: f32, height: f32, add: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let (pos, pivot, room) = drop_place(ctx, button, height + 16.0);
    let vis = height.min(room - 16.0);
    let area = egui::Area::new(id).order(egui::Order::Tooltip).pivot(pivot).fixed_pos(pos).show(ctx, |ui| {
        let list = |ui: &mut Ui| {
            // Sin los márgenes y el borde del marco.
            ui.set_width(width - 14.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            egui::ScrollArea::vertical().max_height(vis).min_scrolled_height(vis).show(ui, add).inner
        };
        drop_frame(lk).show(ui, list).inner
    });
    (area.inner, closes(ctx, area.response.rect, button))
}

/// Un botón de desplegable en un sitio fijo, con su texto.
pub fn combo_at(ui: &mut Ui, lk: &Look, rect: Rect, id: egui::Id, label: &str) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    let rad = lk.radius.min(rect.height() * 0.5);
    let p = ui.painter();
    p.rect_filled(rect, rad, if resp.hovered() { mix(lk.raised, lk.border, 0.6) } else { lk.raised });
    let clip = Rect::from_min_max(rect.min, pos2(rect.right() - 28.0, rect.bottom()));
    p.with_clip_rect(clip.intersect(ui.clip_rect())).text(pos2(rect.left() + 14.0, rect.center().y), Align2::LEFT_CENTER, label, lk.bold(1.0), lk.fg);
    lineicons::draw(p, pos2(rect.right() - 16.0, rect.center().y + 1.0), 9.0, Icon::ChevronDown, lk.muted);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Un desplegable entero en un sitio fijo: el botón con lo elegido y, abierto, su lista (Esc
/// lo cierra a él, y no a la subventana). Devuelve la opción que se elige.
pub fn combo(ui: &mut Ui, lk: &Look, rect: Rect, id: egui::Id, items: &[String], current: usize) -> Option<usize> {
    let open: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let mut stays = open;
    if combo_at(ui, lk, rect, id.with("boton"), items.get(current).map_or("", |s| s.as_str())).clicked() {
        stays = !open;
    }
    let mut chosen = None;
    if open {
        let (pick, close) = drop_down(&ui.ctx().clone(), lk, id.with("lista"), rect, rect.width(), drop_list_h(lk, items.len()), |ui| drop_list(ui, lk, items, Some(current)));
        if close || pick.is_some() {
            stays = false;
            ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        }
        chosen = pick;
    }
    if stays != open {
        ui.data_mut(|d| d.insert_temp(id, stays));
    }
    chosen
}

/// La lista de un desplegable con texto (la de las tipografías): una fila por opción, la
/// elegida resaltada. Devuelve la pulsada.
pub fn drop_list(ui: &mut Ui, lk: &Look, items: &[String], current: Option<usize>) -> Option<usize> {
    let rh = drop_row_h(lk);
    let mut chosen = None;
    for (i, label) in items.iter().enumerate() {
        let (r, rr) = ui.allocate_exact_size(vec2(ui.available_width(), rh), Sense::click());
        let on = current == Some(i);
        let p = ui.painter();
        if on {
            p.rect_filled(r, 4.0, alpha(lk.accent, 51));
        } else if rr.hovered() {
            p.rect_filled(r, 4.0, lk.raised);
        }
        p.text(pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, label, if on { lk.bold(1.0) } else { lk.font(1.0) }, lk.fg);
        if rr.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            chosen = Some(i);
        }
    }
    chosen
}

/// El alto de una fila de un desplegable.
pub fn drop_row_h(lk: &Look) -> f32 {
    (lk.size * 2.1).round()
}

/// Lo que miden las `n` filas de un desplegable.
pub fn drop_list_h(lk: &Look, n: usize) -> f32 {
    n as f32 * (drop_row_h(lk) + 2.0)
}

// ---- Piezas de la ventana (las de Cid) ----

/// Un botón plano con un icono: sin fondo hasta que se pasa por encima; `on`, encendido, con
/// el icono del acento.
pub fn flat_button(ui: &mut Ui, lk: &Look, rect: Rect, id: egui::Id, icon: Icon, on: bool) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    let p = ui.painter();
    if on || resp.hovered() {
        p.rect_filled(rect, lk.rad(rect.height()), lk.raised);
    }
    let color = if on { lk.accent } else if resp.hovered() { lk.fg } else { lk.muted };
    let side = (rect.width().min(rect.height()) * 0.62).min(lk.size * 1.4);
    lineicons::draw(p, rect.center(), side, icon, color);
    resp
}

/// Un texto en una línea, desde `at` (su borde izquierdo, a media altura) y con «…» si pasa
/// de `room`. Devuelve lo que ocupa y si se ha cortado.
pub fn line(p: &egui::Painter, at: egui::Pos2, room: f32, text: &str, font: FontId, color: Color32) -> (f32, bool) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    let g = p.layout_job(job);
    let out = (g.size().x, g.elided);
    p.galley(pos2(at.x, at.y - g.size().y * 0.5), g, color);
    out
}

// ---- Listas dentro de una subventana (las de «Abrir archivo» de Cid) ----

/// El alto de una fila de una lista.
pub fn row_h(lk: &Look) -> f32 {
    (lk.size * 2.05).round()
}

/// El marco de una lista, por fuera de `r`.
pub fn list_frame(ui: &Ui, lk: &Look, r: Rect) {
    ui.painter().rect_stroke(r, lk.radius, Stroke::new(1.0, lk.border), StrokeKind::Outside);
}

/// `n` filas de alto `h` en `r`, que se desplazan si no caben: `row` pinta cada una de las que
/// se ven (cuál es y dónde va). `reveal`: la que hay que llevar a la vista.
pub fn rows(ui: &mut Ui, r: Rect, id: egui::Id, n: usize, h: f32, reveal: Option<usize>, mut row: impl FnMut(&mut Ui, usize, Rect)) {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(id));
    child.set_clip_rect(r.intersect(ui.clip_rect()));
    let key = id.with("desplazado");
    let mut area = egui::ScrollArea::vertical().id_salt("filas").auto_shrink([false, false]);
    if let Some(i) = reveal {
        let last: f32 = ui.data(|d| d.get_temp(key)).unwrap_or(0.0);
        let (top, bottom) = (i as f32 * h, (i + 1) as f32 * h);
        // Lo justo para que se vea entera.
        let to = if bottom > last + r.height() { bottom - r.height() } else { last }.min(top);
        if to != last {
            area = area.vertical_scroll_offset(to);
        }
    }
    let out = area.show_viewport(&mut child, |ui, view| {
        ui.set_width(ui.available_width());
        ui.set_height(n as f32 * h);
        let at = ui.max_rect().min;
        let first = (view.top() / h).floor().max(0.0) as usize;
        let last = ((view.bottom() / h).ceil().max(0.0) as usize).min(n);
        for i in first..last {
            row(ui, i, Rect::from_min_size(at + vec2(0.0, i as f32 * h), vec2(ui.max_rect().width(), h)));
        }
    });
    ui.data_mut(|d| d.insert_temp(key, out.state.clamped_offset().y));
}

/// El fondo de una fila: la elegida, del color de lo que sobresale; la señalada, a medio camino.
pub fn row_back(ui: &Ui, lk: &Look, r: Rect, on: bool, hot: bool) {
    if on {
        ui.painter().rect_filled(r, 0.0, lk.raised);
    } else if hot {
        ui.painter().rect_filled(r, 0.0, mix(lk.surface, lk.raised, 0.5));
    }
}

/// El nombre de una columna, en su cabecera. `sort`: es la que ordena (`true`, de mayor a menor).
/// `right`: la de los tamaños, a la derecha como ellos y con la flecha antes. Devuelve si se ha
/// pulsado.
pub fn column(ui: &mut Ui, lk: &Look, r: Rect, id: egui::Id, label: &str, sort: Option<bool>, right: bool) -> bool {
    let resp = ui.interact(r, id, Sense::click());
    let color = if sort.is_some() || resp.hovered() { lk.fg } else { lk.muted };
    let room = r.width() - 30.0;
    let w = text_w(ui, label, lk.font(0.92)).min(room);
    let (at, arrow) = if right { (r.right() - 14.0 - w, r.right() - 24.0 - w) } else { (r.left() + 12.0, r.left() + 22.0 + w) };
    line(ui.painter(), pos2(at, r.center().y), room + 1.0, label, lk.font(0.92), color);
    if let Some(down) = sort {
        lineicons::draw(ui.painter(), pos2(arrow, r.center().y), 7.0, if down { Icon::Down } else { Icon::Up }, lk.muted);
    }
    resp.clicked()
}

/// El nombre de una columna por la que no se ordena.
pub fn heading(p: &egui::Painter, lk: &Look, r: Rect, label: &str) {
    line(p, pos2(r.left() + 12.0, r.center().y), r.width() - 20.0, label, lk.font(0.92), lk.muted);
}

/// Parte el sitio de una subventana de tamaño fijo en lo de arriba y la fila de los botones.
pub fn foot(lk: &Look, r: Rect) -> (Rect, Rect) {
    let y = r.bottom() - lk.bh();
    (Rect::from_min_max(r.min, pos2(r.right(), y - 14.0)), Rect::from_min_max(pos2(r.left(), y), r.max))
}

/// Pone `add` en `r`, de derecha a izquierda (los botones de un pie), y dice hasta dónde llega
/// por la izquierda.
pub fn foot_right(ui: &mut Ui, r: Rect, add: impl FnOnce(&mut Ui)) -> f32 {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
    child.spacing_mut().item_spacing = vec2(10.0, 8.0);
    add(&mut child);
    child.min_rect().left()
}

/// Pone `add` en `r`; si es más bajo que `min_h`, en un sitio de ese alto que se desplaza.
pub fn at_least(ui: &mut Ui, r: Rect, id: egui::Id, min_h: f32, add: impl FnOnce(&mut Ui, Rect)) {
    if r.height() >= min_h {
        return add(ui, r);
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(id));
    child.set_clip_rect(r.expand2(vec2(4.0, 0.0)).intersect(ui.clip_rect()));
    egui::ScrollArea::vertical().id_salt("cuerpo").auto_shrink([false, false]).show(&mut child, |ui| {
        // Sin la barra de desplazamiento encima de lo de la derecha.
        let (inner, _) = ui.allocate_exact_size(vec2((ui.available_width() - 12.0).max(60.0), min_h), Sense::hover());
        add(ui, inner);
    });
}

/// Piezas de izquierda a derecha, que pasan a otra fila cuando no caben.
pub struct Flow {
    r: Rect,
    at: egui::Pos2,
    h: f32,
    gap: f32,
}

impl Flow {
    pub fn new(lk: &Look, r: Rect) -> Flow {
        Flow { r, at: r.min, h: lk.bh(), gap: 18.0 }
    }

    /// Con otro hueco entre una y otra.
    pub fn gap(self, gap: f32) -> Flow {
        Flow { gap, ..self }
    }

    /// El sitio de la siguiente, de `w` de ancho.
    pub fn next(&mut self, w: f32) -> Rect {
        let w = w.min(self.r.width());
        if self.at.x > self.r.left() && self.at.x + w > self.r.right() {
            self.at = pos2(self.r.left(), self.at.y + self.h + 4.0);
        }
        let out = Rect::from_min_size(self.at, vec2(w, self.h));
        self.at.x += w + self.gap;
        out
    }

    /// El de la última: a la derecha del todo, si cabe en la fila.
    pub fn last(&mut self, w: f32) -> Rect {
        let out = self.next(w);
        Rect::from_min_size(pos2(self.r.right() - out.width(), out.top()), out.size())
    }

    /// Por dónde sigue lo de debajo.
    pub fn bottom(&self) -> f32 {
        self.at.y + self.h + 8.0
    }
}

/// Lo que está pasando, en gris, con la ruedecita delante mientras se trabaja. Devuelve por
/// dónde sigue lo de debajo.
pub fn status_line(ui: &mut Ui, lk: &Look, r: Rect, busy: bool, text: &str) -> f32 {
    let side = if busy { lk.size * 1.2 } else { 0.0 };
    let x = r.left() + if busy { side + 10.0 } else { 0.0 };
    let g = ui.painter().layout(text.to_string(), lk.font(1.0), lk.muted, r.right() - x);
    let h = g.size().y.max(lk.size * 1.5);
    if busy {
        let first = g.rows.first().map_or(h, |r| r.rect().height());
        ui.put(Rect::from_min_size(pos2(r.left(), r.top() + (h - g.size().y) * 0.5 + (first - side) * 0.5), vec2(side, side)), egui::Spinner::new().size(side).color(lk.accent));
    }
    ui.painter().galley(pos2(x, r.top() + (h - g.size().y) * 0.5), g, lk.muted);
    r.top() + h + 8.0
}

/// Las flechas, Re Pág, Av Pág, Inicio y Fin en una lista de `n` filas, si no se está
/// escribiendo. Devuelve si se mueve la elegida.
pub fn list_keys(ui: &mut Ui, sel: &mut Option<usize>, n: usize, page: usize) -> bool {
    use egui::{Key, Modifiers as M};
    if n == 0 || ui.ctx().text_edit_focused() {
        return false;
    }
    let (n, page) = (n as i64, page.max(1) as i64);
    let step = ui.input_mut(|i| [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::PageDown, page), (Key::PageUp, -page), (Key::Home, -n), (Key::End, n)].iter().map(|(k, d)| d * i.count_and_consume_key(M::NONE, *k) as i64).sum::<i64>());
    if step == 0 {
        return false;
    }
    let from = sel.map_or(if step > 0 { -1 } else { n }, |s| s as i64);
    *sel = Some((from + step).clamp(0, n - 1) as usize);
    true
}
