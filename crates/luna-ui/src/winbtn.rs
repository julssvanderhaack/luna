//! Los botones de la ventana (minimizar, maximizar o restaurar, cerrar), al final de la
//! cabecera y en los mismos estilos que Cid: los de Windows 11 (los de serie), los de Windows
//! clásico, el semáforo de macOS, los de GNOME (en círculos o en caja), los de KDE, el de
//! Cid, el azul de Windows XP y el de Omarchy. Se eligen en Ajustes → Apariencia → Ventana.

use crate::theme::{alpha, ink_on, mix};
use crate::widgets::Look;
use egui::{pos2, vec2, Color32, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use luna_core::i18n::tr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Windows,
    Classic,
    MacOs,
    Gnome,
    GnomeBox,
    Kde,
    Cid,
    WinXp,
    Omarchy,
}

/// Cada estilo, su clave en los ajustes (las de Cid) y su nombre.
pub const STYLES: [(Style, &str, &str); 9] = [
    (Style::Windows, "windows", "Windows"),
    (Style::GnomeBox, "gnome_caja", "GNOME en caja"),
    (Style::Cid, "cid", "Cid"),
    (Style::Classic, "classic", "Windows clásico"),
    (Style::MacOs, "macos", "macOS"),
    (Style::WinXp, "winxp", "Windows XP"),
    (Style::Gnome, "gnome", "GNOME"),
    (Style::Kde, "kde", "KDE"),
    (Style::Omarchy, "omarchy", "Omarchy"),
];

impl Style {
    /// El de esa clave; con una que no es ninguna, el de serie.
    pub fn from_key(key: &str) -> Style {
        STYLES.iter().find(|(_, k, _)| *k == key).map(|x| x.0).unwrap_or(Style::Windows)
    }

    pub fn name(self) -> &'static str {
        STYLES.iter().find(|x| x.0 == self).map(|x| x.2).unwrap_or_default()
    }

    /// El ancho del hueco de cada botón (del alto de la barra) y lo que queda libre al final.
    fn cell(self) -> (f32, f32) {
        match self {
            Style::Windows => (40.0, 0.0),
            Style::Classic => (23.0, 6.0),
            Style::MacOs => (20.0, 10.0),
            Style::Gnome => (34.0, 4.0),
            Style::GnomeBox => (30.0, 2.0),
            Style::Kde => (28.0, 4.0),
            Style::Cid => (34.0, 4.0),
            Style::WinXp => (24.0, 6.0),
            Style::Omarchy => (32.0, 6.0),
        }
    }

    /// De izquierda a derecha: en macOS cerrar, minimizar y maximizar; en los demás
    /// minimizar, maximizar y cerrar.
    fn order(self) -> [Btn; 3] {
        if self == Style::MacOs {
            [Btn::Close, Btn::Minimize, Btn::Maximize]
        } else {
            [Btn::Minimize, Btn::Maximize, Btn::Close]
        }
    }

    /// Lo que ocupan los tres, con su margen.
    pub fn width(self) -> f32 {
        let (cell, margin) = self.cell();
        3.0 * cell + margin
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
    Minimize,
    Maximize,
    Close,
}

/// Los tres botones al final de la barra `bar`. Devuelve el que se ha pulsado.
pub fn window_buttons(ui: &mut Ui, bar: Rect, style: Style, lk: &Look, maximized: bool) -> Option<Btn> {
    let (cell, margin) = style.cell();
    let left = bar.right() - margin - 3.0 * cell;
    let cells: Vec<(Btn, Rect, egui::Response)> = style
        .order()
        .into_iter()
        .enumerate()
        .map(|(i, b)| {
            let r = Rect::from_min_size(pos2(left + i as f32 * cell, bar.top()), vec2(cell, bar.height()));
            (b, r, ui.interact(r, Id::unique(("luna-ventana", b as u8)), Sense::click()))
        })
        .collect();
    let group = cells.iter().any(|(_, _, r)| r.hovered());
    let mut clicked = None;
    for (b, r, resp) in cells {
        crate::spots::mark(["ventana-minimizar", "ventana-maximizar", "ventana-cerrar"][b as usize], r);
        draw(ui.painter(), style, lk, r, b, resp.hovered(), group, maximized);
        if resp.clicked() {
            clicked = Some(b);
        }
        resp.on_hover_text(match b {
            Btn::Minimize => tr("Minimizar"),
            Btn::Maximize if maximized => tr("Restaurar"),
            Btn::Maximize => tr("Maximizar"),
            Btn::Close => tr("Cerrar"),
        });
    }
    clicked
}

/// Una muestra de los tres (en Ajustes): como se ven sin el ratón encima.
pub fn preview(p: &Painter, bar: Rect, style: Style, lk: &Look) {
    let (cell, _) = style.cell();
    for (i, b) in style.order().into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(bar.left() + i as f32 * cell, bar.top()), vec2(cell, bar.height()));
        draw(p, style, lk, r, b, false, style == Style::MacOs, false);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(p: &Painter, style: Style, lk: &Look, rect: Rect, b: Btn, hover: bool, group: bool, maximized: bool) {
    let close = b == Btn::Close;
    match style {
        Style::Windows => draw_windows(p, lk, rect, b, hover, maximized),
        Style::Classic => draw_classic(p, lk, rect, b, hover, maximized),
        Style::MacOs => draw_macos(p, rect, b, group, maximized),
        Style::Gnome => {
            p.circle_filled(rect.center(), 12.0, alpha(lk.fg, if hover { 56 } else { 28 }));
            gnome_sign(p, rect.center(), b, maximized, lk.fg);
        }
        Style::GnomeBox => draw_gnome_box(p, lk, rect, b, hover, maximized),
        Style::Kde => draw_kde(p, lk, rect, b, hover, maximized),
        Style::Cid => {
            // Un fondo redondeado al pasar, rojo en cerrar.
            let r = Rect::from_center_size(rect.center(), vec2(rect.width() - 4.0, (rect.height() - 8.0).min(28.0)));
            if hover {
                p.rect_filled(r, 6.0f32.min(r.height() * 0.5), if close { lk.pal.red } else { lk.raised });
            }
            sign(p, b, maximized, r.center(), 10.0, Stroke::new(1.5, if hover && close { Color32::WHITE } else { lk.fg }));
        }
        Style::WinXp => draw_winxp(p, rect, b, hover, maximized),
        Style::Omarchy => {
            // Planos y de esquinas rectas; al pasar, el borde del acento (rojo en cerrar).
            let r = Rect::from_center_size(rect.center(), vec2(rect.width() - 4.0, (rect.height() - 8.0).min(28.0)));
            let col = if close { lk.pal.red } else { lk.accent };
            if hover {
                p.rect_stroke(r, 0.0, Stroke::new(2.0, col), StrokeKind::Inside);
            }
            sign(p, b, maximized, r.center(), (r.height() * 0.32).round(), Stroke::new(1.6, if hover { col } else { lk.muted }));
        }
    }
}

/// El signo de cada botón, centrado en `c` y de lado `d`.
fn sign(p: &Painter, b: Btn, maximized: bool, c: Pos2, d: f32, s: Stroke) {
    let at = |x: f32, y: f32| pos2(c.x + x * d * 0.5, c.y + y * d * 0.5);
    match b {
        Btn::Close => {
            p.line_segment([at(-1.0, -1.0), at(1.0, 1.0)], s);
            p.line_segment([at(-1.0, 1.0), at(1.0, -1.0)], s);
        }
        Btn::Minimize => {
            p.line_segment([at(-1.0, 0.0), at(1.0, 0.0)], s);
        }
        Btn::Maximize if maximized => {
            p.rect_stroke(Rect::from_min_max(at(-1.0, -0.5), at(0.5, 1.0)), 1.0, s, StrokeKind::Middle);
            p.line(vec![at(-0.5, -0.5), at(-0.5, -1.0), at(1.0, -1.0), at(1.0, 0.5), at(0.5, 0.5)], s);
        }
        Btn::Maximize => {
            p.rect_stroke(Rect::from_min_max(at(-1.0, -1.0), at(1.0, 1.0)), 1.0, s, StrokeKind::Middle);
        }
    }
}

fn line(p: &Painter, a: Pos2, b: Pos2, w: f32, color: Color32) {
    p.line_segment([a, b], Stroke::new(w, color));
}

fn stroke_rect(p: &Painter, x: f32, y: f32, w: f32, h: f32, radius: f32, width: f32, color: Color32) {
    p.rect_stroke(Rect::from_min_size(pos2(x, y), vec2(w, h)), radius, Stroke::new(width, color), StrokeKind::Middle);
}

fn fill_rect(p: &Painter, x: f32, y: f32, w: f32, h: f32, color: Color32) {
    p.rect_filled(Rect::from_min_size(pos2(x, y), vec2(w, h)), 0.0, color);
}

/// Windows 11: el signo fino en el centro de su hueco y, con el ratón encima, el hueco
/// entero relleno (sin tapar la línea de debajo de la barra): el de cerrar en rojo, los
/// otros dos en el color de lo que se levanta.
fn draw_windows(p: &Painter, lk: &Look, rect: Rect, b: Btn, hover: bool, maximized: bool) {
    let close = b == Btn::Close;
    if hover {
        p.rect_filled(Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - 1.0)), 0.0, if close { lk.pal.red } else { lk.raised });
    }
    let color = if hover && close { ink_on(lk.pal.red, Some(lk.on_accent)) } else { lk.fg };
    let (cx, cy) = (rect.center().x, rect.center().y);
    match b {
        Btn::Minimize => line(p, pos2(cx - 5.0, cy), pos2(cx + 5.0, cy), 1.2, color),
        Btn::Maximize if maximized => {
            stroke_rect(p, cx - 5.0, cy - 3.0, 8.0, 8.0, 1.0, 1.2, color);
            p.line(vec![pos2(cx - 3.0, cy - 5.0), pos2(cx + 5.0, cy - 5.0), pos2(cx + 5.0, cy + 3.0)], Stroke::new(1.2, color));
        }
        Btn::Maximize => stroke_rect(p, cx - 5.0, cy - 5.0, 10.0, 10.0, 1.0, 1.2, color),
        Btn::Close => {
            line(p, pos2(cx - 5.0, cy - 5.0), pos2(cx + 5.0, cy + 5.0), 1.2, color);
            line(p, pos2(cx + 5.0, cy - 5.0), pos2(cx - 5.0, cy + 5.0), 1.2, color);
        }
    }
}

/// Windows clásico, con los colores del tema: un cuadrado redondeado del acento (el de
/// cerrar, del rojo) con un degradado de arriba abajo, un borde más claro y signos gruesos.
fn draw_classic(p: &Painter, lk: &Look, rect: Rect, b: Btn, hover: bool, maximized: bool) {
    const SIDE: f32 = 21.0;
    const BANDS: usize = 12;
    let mut base = if b == Btn::Close { lk.pal.red } else { lk.accent };
    if hover {
        base = mix(base, Color32::WHITE, 0.18);
    }
    let shades = [mix(base, Color32::WHITE, 0.35), base, mix(base, Color32::BLACK, 0.22)];
    let bx = Rect::from_center_size(rect.center(), vec2(SIDE, SIDE));
    // El degradado: bandas del cuadrado, cada una de su color.
    for i in 0..BANDS {
        let amount = (i as f32 + 0.5) / BANDS as f32;
        let color = if amount < 0.5 { mix(shades[0], shades[1], amount * 2.0) } else { mix(shades[1], shades[2], (amount - 0.5) * 2.0) };
        let y = |i: usize| bx.top() + bx.height() * i as f32 / BANDS as f32;
        let band = Rect::from_min_max(pos2(bx.left() - 1.0, y(i)), pos2(bx.right() + 1.0, y(i + 1))).intersect(p.clip_rect());
        p.with_clip_rect(band).rect_filled(bx, 3.0, color);
    }
    p.rect_stroke(bx, 3.0, Stroke::new(1.0, mix(base, Color32::WHITE, 0.6)), StrokeKind::Middle);
    let ink = ink_on(base, None);
    let (x, y) = (bx.left(), bx.top());
    // Una ventanita: su contorno y su barra de título gruesa arriba.
    let window = |x: f32, y: f32, w: f32, h: f32| {
        stroke_rect(p, x, y, w, h, 0.0, 1.2, ink);
        fill_rect(p, x - 0.6, y - 0.6, w + 1.2, 2.6, ink);
    };
    match b {
        Btn::Minimize => fill_rect(p, x + 5.5, y + 13.5, 7.0, 2.6, ink),
        Btn::Maximize if maximized => {
            // Restaurar: la ventana de detrás, solo lo que deja ver la de delante.
            fill_rect(p, x + 7.4, y + 4.4, 9.2, 2.6, ink);
            line(p, pos2(x + 16.0, y + 5.0), pos2(x + 16.0, y + 12.0), 1.2, ink);
            line(p, pos2(x + 13.0, y + 12.0), pos2(x + 16.6, y + 12.0), 1.2, ink);
            line(p, pos2(x + 8.0, y + 5.0), pos2(x + 8.0, y + 8.0), 1.2, ink);
            window(x + 4.5, y + 8.5, 8.5, 7.5);
        }
        Btn::Maximize => window(x + 5.0, y + 5.0, 11.0, 11.0),
        Btn::Close => {
            line(p, pos2(x + 6.0, y + 6.0), pos2(x + 15.0, y + 15.0), 2.4, ink);
            line(p, pos2(x + 15.0, y + 6.0), pos2(x + 6.0, y + 15.0), 2.4, ink);
        }
    }
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// macOS: tres círculos (cerrar rojo, minimizar amarillo, maximizar verde) con sus signos
/// solo con el ratón sobre cualquiera de ellos.
fn draw_macos(p: &Painter, rect: Rect, b: Btn, signs: bool, maximized: bool) {
    let (fill, edge, ink) = match b {
        Btn::Close => (0xFF5F57, 0xE2463F, 0x8C1A10),
        Btn::Minimize => (0xFEBC2E, 0xE1A116, 0x9A5A00),
        Btn::Maximize => (0x28C840, 0x1AAB29, 0x0B6518),
    };
    let c = rect.center();
    p.circle_filled(c, 6.0, rgb(fill));
    p.circle_stroke(c, 6.0, Stroke::new(0.7, rgb(edge)));
    if !signs {
        return;
    }
    let ink = rgb(ink);
    let at = |x: f32, y: f32| c + vec2(x, y);
    let tri = |pts: [(f32, f32); 3]| {
        p.add(Shape::convex_polygon(pts.map(|(x, y)| at(x, y)).to_vec(), ink, Stroke::NONE));
    };
    match b {
        Btn::Close => {
            line(p, at(-2.8, -2.8), at(2.8, 2.8), 1.3, ink);
            line(p, at(2.8, -2.8), at(-2.8, 2.8), 1.3, ink);
        }
        Btn::Minimize => line(p, at(-3.6, 0.0), at(3.6, 0.0), 1.4, ink),
        Btn::Maximize if maximized => {
            tri([(-1.0, -1.0), (-4.4, -1.0), (-1.0, -4.4)]);
            tri([(1.0, 1.0), (4.4, 1.0), (1.0, 4.4)]);
        }
        Btn::Maximize => {
            tri([(-3.4, -3.4), (0.2, -3.4), (-3.4, 0.2)]);
            tri([(3.4, 3.4), (-0.2, 3.4), (3.4, -0.2)]);
        }
    }
}

/// El signo de un botón de GNOME (Adwaita), fino: − abajo, un cuadrado (o dos) y ×.
fn gnome_sign(p: &Painter, c: Pos2, b: Btn, maximized: bool, color: Color32) {
    let at = |x: f32, y: f32| c + vec2(x, y);
    match b {
        Btn::Minimize => line(p, at(-4.0, 3.0), at(4.0, 3.0), 1.5, color),
        Btn::Maximize if maximized => {
            stroke_rect(p, c.x - 4.5, c.y - 2.0, 6.5, 6.5, 1.2, 1.4, color);
            p.line(vec![at(-2.0, -4.5), at(4.5, -4.5), at(4.5, 2.0)], Stroke::new(1.4, color));
        }
        Btn::Maximize => stroke_rect(p, c.x - 4.0, c.y - 4.0, 8.0, 8.0, 0.8, 1.5, color),
        Btn::Close => {
            line(p, at(-3.6, -3.6), at(3.6, 3.6), 1.5, color);
            line(p, at(3.6, -3.6), at(-3.6, 3.6), 1.5, color);
        }
    }
}

/// GNOME en caja: los signos solos y, con el ratón encima, en una caja de esquinas
/// redondeadas: roja la de cerrar, amarilla la de maximizar (naranja la de restaurar) y
/// celeste la de minimizar.
fn draw_gnome_box(p: &Painter, lk: &Look, rect: Rect, b: Btn, hover: bool, maximized: bool) {
    let c = rect.center();
    let mut color = lk.fg;
    if hover {
        let yellow = lk.pal.ansi.map(|a| a[3]).unwrap_or(lk.pal.yellow);
        let fill = match b {
            Btn::Close => lk.pal.red,
            Btn::Maximize if maximized => mix(lk.pal.red, yellow, 0.5),
            Btn::Maximize => yellow,
            Btn::Minimize => lk.pal.ansi.map(|a| a[14]).unwrap_or(lk.pal.cyan),
        };
        let side = (rect.height() - 8.0).min(rect.width());
        p.rect_filled(Rect::from_center_size(c, vec2(side, side)), 4.0, fill);
        color = ink_on(fill, None);
    }
    gnome_sign(p, c, b, maximized, color);
}

/// KDE (Breeze): solo el signo, ˅ minimizar, ˄ maximizar, un rombo restaurar y ×; con el
/// ratón encima, en un círculo del color del texto (rojo el de cerrar).
fn draw_kde(p: &Painter, lk: &Look, rect: Rect, b: Btn, hover: bool, maximized: bool) {
    let c = rect.center();
    let close = b == Btn::Close;
    let mut color = lk.fg;
    if hover {
        p.circle_filled(c, 10.0, if close { lk.pal.red } else { lk.fg });
        color = if close { Color32::WHITE } else { lk.surface };
    }
    let s = Stroke::new(1.5, color);
    let at = |x: f32, y: f32| c + vec2(x, y);
    match b {
        Btn::Minimize => {
            p.line(vec![at(-4.0, -2.0), at(0.0, 2.0), at(4.0, -2.0)], s);
        }
        Btn::Maximize if maximized => {
            p.add(Shape::closed_line(vec![at(0.0, -4.5), at(4.5, 0.0), at(0.0, 4.5), at(-4.5, 0.0)], s));
        }
        Btn::Maximize => {
            p.line(vec![at(-4.0, 2.0), at(0.0, -2.0), at(4.0, 2.0)], s);
        }
        Btn::Close => {
            line(p, at(-4.0, -4.0), at(4.0, 4.0), 1.5, color);
            line(p, at(4.0, -4.0), at(-4.0, 4.0), 1.5, color);
        }
    }
}

/// Windows XP: cuadrados azules redondeados con brillo y borde blanco; cerrar, rojo anaranjado.
fn draw_winxp(p: &Painter, rect: Rect, b: Btn, hover: bool, maximized: bool) {
    let r = Rect::from_center_size(rect.center(), vec2(21.0, 21.0));
    let c = r.center();
    let (top, mid, bottom) = if b == Btn::Close { (0xf0a085, 0xe05a32, 0xc23512) } else { (0x8cb8ff, 0x3d7df0, 0x1f52d6) };
    let lift = |v: u32| if hover { mix(rgb(v), Color32::WHITE, 0.18) } else { rgb(v) };
    let gradient = |r: Rect, top: Color32, bottom: Color32| {
        let mut m = egui::Mesh::default();
        m.colored_vertex(r.left_top(), top);
        m.colored_vertex(r.right_top(), top);
        m.colored_vertex(r.left_bottom(), bottom);
        m.colored_vertex(r.right_bottom(), bottom);
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 2, 3);
        p.add(Shape::mesh(m));
    };
    p.rect_filled(r, 3.0, lift(mid));
    let inner = r.shrink(1.5);
    let half = pos2(inner.right(), inner.top() + inner.height() * 0.45);
    gradient(Rect::from_min_max(inner.left_top(), half), lift(top), lift(mid));
    gradient(Rect::from_min_max(pos2(inner.left(), half.y), inner.right_bottom()), lift(mid), lift(bottom));
    let w = Color32::WHITE;
    p.rect_stroke(r, 3.0, Stroke::new(1.0, w), StrokeKind::Inside);
    let d = (r.width() * 0.42).round();
    let at = |x: f32, y: f32| pos2(c.x + x * d * 0.5, c.y + y * d * 0.5);
    match b {
        Btn::Minimize => line(p, at(-0.8, 0.75), at(0.1, 0.75), 2.6, w),
        Btn::Maximize if maximized => {
            p.rect_stroke(Rect::from_min_max(at(-0.9, -0.2), at(0.4, 0.95)), 0.0, Stroke::new(1.2, w), StrokeKind::Middle);
            line(p, at(-0.9, -0.1), at(0.4, -0.1), 2.0, w);
            p.line(vec![at(-0.4, -0.2), at(-0.4, -0.9), at(0.95, -0.9), at(0.95, 0.35), at(0.4, 0.35)], Stroke::new(1.2, w));
        }
        Btn::Maximize => {
            p.rect_stroke(Rect::from_min_max(at(-0.9, -0.9), at(0.9, 0.9)), 0.0, Stroke::new(1.2, w), StrokeKind::Middle);
            line(p, at(-0.9, -0.75), at(0.9, -0.75), 2.4, w);
        }
        Btn::Close => sign(p, b, false, c, d * 0.9, Stroke::new(2.2, w)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estilos() {
        for (s, key, name) in STYLES {
            assert_eq!(Style::from_key(key), s);
            assert_eq!(s.name(), name);
        }
        // Una clave desconocida, el de serie.
        assert_eq!(Style::from_key("otra"), Style::Windows);
        assert_eq!(Style::from_key(&luna_core::Settings::default().window_buttons), Style::Windows);
        assert_eq!(Style::MacOs.order(), [Btn::Close, Btn::Minimize, Btn::Maximize]);
        assert_eq!(Style::Windows.width(), 120.0);
    }

    /// En cada estilo, los tres botones responden en su sitio, al final de la barra.
    #[test]
    fn cada_boton_en_su_sitio() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let lk = Look::new(crate::theme::Palette::system(luna_platform::SystemLook { dark: true, accent: [0, 120, 212], high_contrast: false }, &Default::default()), 14.0);
        let bar = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 42.0));
        for (style, key, _) in STYLES {
            let (cell, margin) = style.cell();
            for maximized in [false, true] {
                for (i, want) in style.order().into_iter().enumerate() {
                    let ctx = egui::Context::default();
                    let at = pos2(bar.right() - margin - 3.0 * cell + (i as f32 + 0.5) * cell, 20.0);
                    let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
                    let mut got = None;
                    for events in [vec![], vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)]] {
                        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0)));
                        let mut out = ctx.run_ui(RawInput { screen_rect, events, ..Default::default() }, |ui| got = got.or(window_buttons(ui, bar, style, &lk, maximized)));
                        out.textures_delta.clear();
                    }
                    assert_eq!(got, Some(want), "{key}");
                }
            }
        }
    }
}
