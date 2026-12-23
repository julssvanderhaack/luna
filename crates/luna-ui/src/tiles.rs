//! Lo que se dibuja en la vista de iconos y lo que mide: iconos sueltos (PAN-33) o tarjetas
//! (TIL, PAN-35), como las de la versión en C++ y las de Files: la carpeta, la imagen entera, las
//! primeras líneas de los textos y, de lo demás, el dibujo de su clase con su extensión.

use crate::app::LunaApp;
use crate::fileicons;
use crate::lineicons::{self, Icon};
use crate::sidebar::drive_icon;
use crate::theme::{alpha, mix, mono_font, Palette};
use crate::views::{name_font, State};
use egui::epaint::{PathShape, PathStroke, RectShape};
use egui::{pos2, vec2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2};
use luna_core::format;
use luna_core::i18n::{tr, trf};
use luna_core::mime::{class_of, FileClass};
use luna_core::names::ext_label;
use luna_core::places::{path_key, same_path};
use luna_core::settings::FileIcons;
use luna_core::Entry;
use std::f32::consts::FRAC_PI_2;

/// Lo que mide un elemento de la vista de iconos.
pub struct Grid {
    pub cell: Vec2,
    /// Las líneas del nombre, como mucho.
    pub rows: usize,
    /// En las tarjetas, la letra del detalle, el alto de su línea y lo que ocupa uno corriente.
    pub detail: Option<(FontId, f32, f32)>,
    /// Con iconos pequeños, el detalle es solo el tamaño: la fecha no cabe.
    pub short: bool,
    /// La caja del dibujo, y los huecos de encima y de debajo.
    art: Vec2,
    top: f32,
    gap: f32,
}

impl Grid {
    /// Con iconos de `px` y la letra de la vista.
    pub fn new(ui: &Ui, px: f32, tiles: bool) -> Grid {
        let font = name_font(ui, false);
        let line = ui.fonts_mut(|f| f.row_height(&font));
        if !tiles {
            // El hueco entre iconos crece con el tamaño del icono (a 64 px, el 100 %, la celda
            // mide 128 px): así, al achicarlos se juntan y al agrandarlos se separan.
            return Grid { cell: vec2(px * 1.75 + 16.0, px + 3.0 * line + 22.0), rows: 3, detail: None, short: false, art: Vec2::splat(px), top: 7.0, gap: 5.0 };
        }
        let small = FontId::new((font.size * 0.88).max(8.0), font.family.clone());
        let (h, digit) = ui.fonts_mut(|f| (f.row_height(&small), f.glyph_width(&small, '0')));
        let art = vec2((px * 4.0 / 3.0).round(), px);
        // Al achicar los iconos se juntan. Por debajo del 100 % la fecha obligaría a separarlos, así
        // que se queda el tamaño; con una letra grande, estas celdas también crecen.
        let short = px < 64.0;
        let detail = digit * if short { 12.0 } else { 19.0 };
        let width = if short {
            ((art.x * 1.15 + 30.0) * (font.size / 14.0).max(1.0)).round()
        } else {
            ((art.x * 1.4).round() + 8.0).max((detail + 20.0).ceil())
        };
        let below = (12.0 + px / 7.0).round().min(26.0);
        let cell = vec2(width, 10.0 + px + 9.0 + 2.0 * line + 2.0 + h + below);
        Grid { cell, rows: 2, detail: Some((small, h, detail)), short, art, top: 10.0, gap: 9.0 }
    }

    /// La caja del dibujo en su celda.
    pub fn art(&self, cell: Rect) -> Rect {
        Rect::from_min_size(pos2(cell.center().x - self.art.x * 0.5, cell.top() + self.top), self.art)
    }

    /// Dónde empieza el nombre.
    pub fn name_top(&self, cell: Rect) -> f32 {
        cell.top() + self.top + self.art.y + self.gap
    }

    /// Lo que ocupa el elemento en su celda, con el nombre de ese tamaño: lo de alrededor es hueco
    /// (PAN-16). El detalle cuenta aunque aún no se sepa, que el recuento llega después (TIL-13).
    pub fn back(&self, cell: Rect, name: Vec2) -> Rect {
        let (under, least) = self.detail.as_ref().map_or((0.0, 0.0), |(_, h, w)| (2.0 + h, *w));
        let w = (self.art.x.max(name.x).max(least) + 14.0).min(cell.width() - 6.0);
        let top = cell.top() + self.top - 4.0;
        Rect::from_min_max(pos2(cell.center().x - w * 0.5, top), pos2(cell.center().x + w * 0.5, self.name_top(cell) + name.y + under + 5.0))
    }
}

impl LunaApp {
    /// El icono de un elemento: su miniatura si la tiene; si no, el de Cid, el de su clase con
    /// líneas o el de Windows, según se haya elegido o si ese enseña más (los programas, los
    /// accesos directos).
    pub(crate) fn draw_icon(&mut self, ui: &Ui, e: &Entry, rect: Rect, dim: bool) {
        let (p, ppp, pal) = (ui.painter(), ui.ctx().pixels_per_point(), self.pal);
        let phys = rect.width() * ppp;
        let style = self.s.icons();
        let windows = style == FileIcons::Windows || fileicons::has_own(e);
        match self.icons.thumbnail(e, phys, &self.s).or_else(|| if windows { self.icons.icon(e, phys) } else { None }) {
            Some((id, size)) => {
                let scale = (rect.width() / size.x).min(rect.height() / size.y);
                // Los iconos pequeños no se agrandan más de 2× (se verían borrosos).
                let scale = if size.x * ppp >= phys * 0.9 { scale } else { scale.min(2.0) };
                let size = size * scale;
                let r = Rect::from_center_size(pos2(rect.center().x, rect.max.y - size.y * 0.5), size);
                p.image(id, r, WHOLE, if dim { Color32::from_white_alpha(130) } else { Color32::WHITE });
            }
            None => {
                let (side, half) = (rect.width().min(rect.height()), |c: Color32| if dim { mix(c, pal.bg, 0.5) } else { c });
                let place = self.place_of(e);
                match (self.drive_of(e), style) {
                    (Some(drive), _) => lineicons::draw(p, rect.center(), side, drive, half(pal.accent)),
                    (None, FileIcons::Lines) if e.is_dir => lineicons::draw(p, rect.center(), side, place.unwrap_or(Icon::Folder), half(pal.accent)),
                    (None, FileIcons::Lines) => lineicons::draw(p, rect.center(), side, Icon::of(class(e)), half(pal.fg_dim)),
                    _ => fileicons::draw(p, rect, e, place, &pal, dim),
                }
            }
        }
        if e.unreadable {
            let d = (rect.height() * 0.42).max(7.0);
            unreadable(p, Rect::from_min_size(rect.max - Vec2::splat(d), Vec2::splat(d)), &pal);
        }
    }

    /// El de un disco, si lo es.
    fn drive_of(&self, e: &Entry) -> Option<Icon> {
        e.path.parent().is_none().then(|| self.drives.iter().find(|d| same_path(&d.root, &e.path)).map_or(Icon::Drive, |d| drive_icon(d.kind)))
    }

    /// El de una carpeta con nombre propio: Descargas, Documentos, la personal… (ICO-23).
    fn place_of(&self, e: &Entry) -> Option<Icon> {
        if e.is_dir { self.known.get(&path_key(&e.path)).copied() } else { None }
    }

    /// El dibujo de una tarjeta, en la caja `art` (TIL-04…11). Dice lo que ocupa.
    pub(crate) fn draw_tile(&mut self, ui: &Ui, e: &Entry, art: Rect, st: State) -> Rect {
        let (p, ppp, pal) = (ui.painter(), ui.ctx().pixels_per_point(), self.pal);
        // Mezclado con el fondo, y no transparente: lo que se pisa no se nota.
        let ink = |c: Color32, a: f32| mix(pal.bg, c, if st.dim { a * 0.55 } else { a });
        let drawn = self.draw_art(ui, e, art, st, &ink, ppp);
        if e.unreadable {
            let d = (drawn.height() * 0.3).clamp(10.0, 30.0);
            unreadable(p, Rect::from_min_size(drawn.max - Vec2::splat(d * 0.8), Vec2::splat(d)), &pal);
        }
        drawn
    }

    fn draw_art(&mut self, ui: &Ui, e: &Entry, art: Rect, st: State, ink: &dyn Fn(Color32, f32) -> Color32, ppp: f32) -> Rect {
        let (p, pal) = (ui.painter(), self.pal);
        let drive = self.drive_of(e);
        if e.is_dir && drive.is_none() {
            let w = art.width().min(art.height() / 0.74);
            let r = Rect::from_center_size(art.center(), vec2(w, w * 0.74)).shrink(1.0);
            let fill = if st.sel { mix(pal.folder, pal.accent, 0.3) } else if st.hot { mix(pal.folder, pal.fg, 0.06) } else { pal.folder };
            let edge = if st.sel { Stroke::new(1.5, ink(pal.accent, 1.0)) } else { Stroke::NONE };
            p.add(folder(r, round(&pal, w * 0.5), ink(fill, 1.0), edge));
            if let Some(place) = self.place_of(e) {
                // En mitad del cuerpo, que empieza bajo la pestaña.
                lineicons::draw(p, r.center() + vec2(0.0, r.height() * 0.0375), w * 0.34, place, ink(mix(fill, pal.fg, 0.6), 1.0));
            }
            return r;
        }
        if let Some((id, size)) = self.icons.thumbnail(e, art.width() * ppp, &self.s) {
            let video = class_of(e.mime) == FileClass::Video;
            let space = if video { art.shrink2(vec2(0.0, art.height() * 0.03)) } else { art };
            let (r, uv) = fit(space, size, video);
            let corner = round(&pal, r.width().min(r.height()));
            let tint = if st.dim { Color32::from_white_alpha(140) } else { Color32::WHITE };
            p.add(RectShape::filled(r, corner, tint).with_texture(id, uv));
            if video {
                // Una chapa oscura con el triángulo de reproducir.
                let s = (r.height() * 0.33).max(14.0);
                p.rect_filled(Rect::from_center_size(r.center(), Vec2::splat(s)), round(&pal, s), alpha(pal.bg, 184));
                lineicons::draw(p, r.center(), (s * 0.56).max(8.0), Icon::Play, ink(pal.fg, 1.0));
            }
            if st.sel {
                p.rect_stroke(r, corner, Stroke::new(2.5, ink(pal.accent, 1.0)), StrokeKind::Inside);
            } else if st.hot {
                p.rect_stroke(r, corner, Stroke::new(1.0, alpha(pal.fg, 89)), StrokeKind::Inside);
            }
            return r;
        }
        // Todo lo demás, en un cuadro.
        let side = (art.height() * 0.94).min(art.width());
        let r = Rect::from_center_size(art.center(), Vec2::splat(side));
        let (fill, edge, width) = match (st.sel, st.hot) {
            (true, _) => (ink(pal.accent, 0.3), ink(pal.accent, 1.0), 2.0),
            (_, true) => (ink(pal.fg, 0.11), ink(pal.fg, 0.25), 1.0),
            _ => (ink(pal.fg, 0.06), ink(pal.fg, 0.145), 1.0),
        };
        p.rect(r, round(&pal, side), fill, Stroke::new(width, edge), StrokeKind::Inside);
        if let Some(text) = self.icons.peek(e, &self.s) {
            // Las primeras líneas, las que quepan enteras (TIL-07).
            let pad = side * 0.08;
            let page = Rect::from_min_max(r.min + Vec2::splat(pad), r.max - vec2(pad * 0.6, pad));
            let font = mono_font((side / 13.5).max(4.0));
            let h = ui.fonts_mut(|f| f.row_height(&font)).max(1.0);
            let n = ((page.height() + 1.0) / h).floor() as usize;
            let end = text.match_indices('\n').nth(n.max(1) - 1).map_or(text.len(), |(i, _)| i);
            let c = ink(pal.fg, 0.82);
            let g = p.layout_no_wrap(text[..end].to_string(), font, c);
            p.with_clip_rect(page.intersect(p.clip_rect())).galley(page.min, g, c);
            return r;
        }
        let middle = r.center() - vec2(0.0, if side >= 44.0 { side * 0.03 } else { 0.0 });
        let class = class(e);
        let color = if drive.is_some() { pal.accent } else { kind_color(class, &pal) };
        let own = if fileicons::has_own(e) { self.icons.icon(e, side * 0.5 * ppp) } else { None };
        match own {
            Some((id, size)) => {
                let s = size * (side * 0.5 / size.x.max(size.y)).min(2.0);
                p.image(id, Rect::from_center_size(middle, s), WHOLE, if st.dim { Color32::from_white_alpha(140) } else { Color32::WHITE });
            }
            None => lineicons::draw(p, middle, (side * 0.4).round().max(10.0), drive.unwrap_or(Icon::of(class)), ink(color, 1.0)),
        }
        if let Some(ext) = ext_label(&e.display).filter(|_| side >= 44.0 && drive.is_none()) {
            let font = FontId::new((side * 0.105).round().max(7.0), name_font(ui, true).family);
            let g = p.layout_no_wrap(ext, font, pal.bg);
            let size = vec2(g.size().x + (g.size().y + 2.0) * 0.7, g.size().y + 2.0);
            let tag = Rect::from_min_size(pos2(r.left() + 1.0, r.bottom() - size.y - side * 0.09), size);
            p.rect_filled(tag, if pal.r > 0 { 2.0 } else { 0.0 }, ink(color, 1.0));
            p.galley(tag.center() - g.size() * 0.5, g, pal.bg);
        }
        r
    }

    /// Lo que se lee debajo del nombre (TIL-03): de una carpeta, cuántos elementos tiene; de un
    /// archivo, su tamaño y su fecha; de un disco, lo que le queda.
    pub(crate) fn tile_detail(&self, e: &Entry) -> String {
        let iec = self.s.size_iec;
        if e.path.parent().is_none() {
            let free = self.drives.iter().find(|d| same_path(&d.root, &e.path) && d.total > 0).map(|d| format::size(d.free as i64, iec));
            return free.map(|f| trf("%1 libres", &[&f])).unwrap_or_default();
        }
        match e.size {
            n if !e.broken && !e.is_dir && e.mtime > 0 => format!("{} · {}", format::size(n, iec), format::short_date(e.mtime)),
            _ => self.tile_size(e),
        }
    }

    /// El detalle sin la fecha, para los iconos pequeños.
    pub(crate) fn tile_size(&self, e: &Entry) -> String {
        match e.size {
            _ if e.path.parent().is_none() => self.tile_detail(e),
            _ if e.broken => String::new(),
            0 if e.is_dir => tr("Vacía"),
            n if e.is_dir => format::item_count(n),
            n => format::size(n, self.s.size_iec),
        }
    }
}

const WHOLE: Rect = Rect { min: Pos2::ZERO, max: Pos2 { x: 1.0, y: 1.0 } };

/// La clase de un archivo, para elegir su dibujo: lo que se ejecuta, como programa (ICO-11).
fn class(e: &Entry) -> FileClass {
    if e.mime == "text/x-powershell" { FileClass::Program } else { class_of(e.mime) }
}

/// De qué color va cada clase (TIL-10).
fn kind_color(class: FileClass, pal: &Palette) -> Color32 {
    match class {
        FileClass::Package | FileClass::DiskImage => pal.yellow,
        FileClass::Archive | FileClass::Presentation | FileClass::Database => pal.orange,
        FileClass::Spreadsheet => pal.green,
        FileClass::Document => pal.blue,
        FileClass::Code => pal.cyan,
        FileClass::Image | FileClass::Music => pal.magenta,
        FileClass::Video | FileClass::Program => pal.red,
        _ => pal.fg_dim,
    }
}

/// La redondez de las esquinas de algo cuyo lado menor mide eso.
fn round(pal: &Palette, side: f32) -> f32 {
    if pal.r == 0 { 0.0 } else { (pal.r as f32 + 2.0).min(side * 0.12) }
}

/// Una imagen de ese tamaño en `space`: entera o, si `crop`, llenándolo y recortando lo que
/// sobra; pero nunca a más del doble, que se vería borrosa. Da su sitio y el trozo que se ve.
fn fit(space: Rect, size: Vec2, crop: bool) -> (Rect, Rect) {
    let (kx, ky) = (space.width() / size.x.max(1.0), space.height() / size.y.max(1.0));
    let full = size * if crop { kx.max(ky) } else { kx.min(ky) }.min(2.0);
    let seen = full.min(space.size());
    (Rect::from_center_size(space.center(), seen), Rect::from_center_size(pos2(0.5, 0.5), seen / full.max(Vec2::splat(0.01))))
}

/// La carpeta de Files (TIL-04): una pestaña que baja en diagonal hasta el cuerpo.
fn folder(r: Rect, round: f32, fill: Color32, edge: Stroke) -> Shape {
    let (tab, slope) = (vec2(r.width() * 0.34, r.height() * 0.075), r.height() * 0.0825);
    let k = round.min(tab.y).min(r.width() / 6.0);
    let body = r.top() + tab.y;
    let mut points = Vec::with_capacity(32);
    // Se empieza por la esquina de abajo a la izquierda, desde la que se ve todo el contorno: así
    // se rellena bien aunque tenga un entrante.
    turn(&mut points, pos2(r.left() + k, r.bottom() - k), k, 1);
    turn(&mut points, pos2(r.left() + k, r.top() + k), k, 2);
    points.extend([pos2(r.left() + tab.x, r.top()), pos2(r.left() + tab.x + slope, body)]);
    turn(&mut points, pos2(r.right() - k, body + k), k, 3);
    turn(&mut points, pos2(r.right() - k, r.bottom() - k), k, 0);
    PathShape { points, closed: true, fill, stroke: PathStroke::new(edge.width, edge.color) }.into()
}

/// Un cuarto de vuelta alrededor de `c`, desde el cuarto `from` (0 = a la derecha).
fn turn(points: &mut Vec<Pos2>, c: Pos2, k: f32, from: u8) {
    let steps = if k > 0.0 { 5 } else { 0 };
    for i in 0..=steps {
        let (sn, cs) = ((f32::from(from) + i as f32 / steps.max(1) as f32) * FRAC_PI_2).sin_cos();
        points.push(c + vec2(cs, sn) * k);
    }
}

/// Lo que no se puede leer (ICO-10, TIL-11): un disco rojo con un aspa.
fn unreadable(p: &Painter, disc: Rect, pal: &Palette) {
    let d = disc.width();
    p.circle(disc.center(), d * 0.5, pal.red, Stroke::new((d * 0.09).max(1.0), pal.bg));
    let (x, s) = (d * 0.19, Stroke::new((d * 0.14).max(1.2), pal.bg));
    for y in [x, -x] {
        p.line_segment([disc.center() - vec2(x, y), disc.center() + vec2(x, y)], s);
    }
}

/// El punto de una etiqueta, en la esquina de arriba a la derecha de `around` (PAN-34, TIL-11).
pub fn tag_dot(p: &Painter, around: Rect, share: f32, color: Color32, bg: Color32) {
    let d = (around.height() * share).clamp(8.0, 16.0);
    p.circle(around.right_top() + vec2(-d * 0.35, d * 0.35), d * 0.5, color, Stroke::new((d * 0.16).max(1.5), bg));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Action;
    use crate::keys_tests::{Win, CTRL};
    use egui::{Key, Modifiers};

    /// Una ventana con tarjetas.
    fn cards(files: &[&str]) -> Win {
        let mut w = Win::new(files);
        w.app.s.set_icons(FileIcons::Lines);
        let ctx = w.ctx.clone();
        w.app.apply(&ctx, Action::SetView(0));
        w.send(vec![]);
        w
    }

    #[test]
    fn til_01_lo_que_miden() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            for (px, art, w) in [(32.0, 43.0, 79.0), (48.0, 64.0, 104.0), (96.0, 128.0, 187.0), (192.0, 256.0, 366.0)] {
                let g = Grid::new(ui, px, true);
                assert_eq!((g.art, g.cell.x), (vec2(art, px), w));
                let cell = Rect::from_min_size(pos2(100.0, 50.0), g.cell);
                // Con el nombre más largo, no se sale de su celda; con uno corto, sitio para el detalle.
                let (long, short) = (g.back(cell, vec2(g.cell.x - 10.0, 40.0)), g.back(cell, vec2(10.0, 20.0)));
                assert!(cell.contains_rect(long) && long.contains_rect(short) && long.width() == w - 6.0, "{px}: {long:?} {short:?}");
                assert!(short.contains_rect(g.art(cell)) && g.name_top(cell) == g.art(cell).bottom() + 9.0);
            }
            // Al achicarlos, el hueco entre los dibujos también mengua, a lo ancho y a lo alto.
            for tiles in [true, false] {
                let gaps: Vec<Vec2> = [32.0, 48.0, 64.0, 96.0, 128.0, 192.0].map(|px| { let g = Grid::new(ui, px, tiles); g.cell - g.art }).into();
                assert!(gaps.windows(2).all(|g| g[0].x < g[1].x && g[0].y <= g[1].y), "{gaps:?}");
            }
            let g = Grid::new(ui, 48.0, false);
            assert_eq!((g.art, g.cell.x, g.rows, g.detail.is_none()), (Vec2::splat(48.0), 100.0, 3, true));
        });
        out.textures_delta.clear();
        out.textures_delta.clear();
    }

    /// La carpeta se rellena desde su primera esquina: todo el contorno tiene que verse desde ella.
    #[test]
    fn la_carpeta_se_rellena_bien() {
        for (w, h, k) in [(130.0, 96.0, 8.0), (130.0, 96.0, 0.0), (40.0, 30.0, 16.0)] {
            let r = Rect::from_min_size(pos2(10.0, 20.0), vec2(w, h));
            let Shape::Path(s) = folder(r, k, Color32::RED, Stroke::NONE) else { panic!("no es un contorno") };
            let o = s.points[0];
            let turn = |p: &[Pos2]| (p[0].x - o.x) * (p[1].y - o.y) - (p[0].y - o.y) * (p[1].x - o.x);
            let parts: Vec<f32> = s.points.windows(2).map(turn).collect();
            assert!(parts.iter().all(|a| *a >= -0.01), "{w} {k}: {parts:?}");
            let area = parts.iter().sum::<f32>() * 0.5;
            assert!(area > w * h * 0.93 && area < w * h, "{area}");
            assert!(s.points.iter().all(|p| r.expand(0.01).contains(*p)));
        }
    }

    #[test]
    fn la_imagen_entera_o_llenando() {
        let space = Rect::from_min_size(pos2(0.0, 0.0), vec2(128.0, 96.0));
        let at = |size: (f32, f32), crop: bool| {
            let (r, uv) = fit(space, vec2(size.0, size.1), crop);
            assert_eq!((r.center(), uv.center()), (space.center(), pos2(0.5, 0.5)));
            (r.size(), uv.size())
        };
        let whole = vec2(1.0, 1.0);
        assert_eq!(at((256.0, 96.0), false), (vec2(128.0, 48.0), whole));
        assert_eq!(at((96.0, 256.0), false), (vec2(36.0, 96.0), whole));
        assert_eq!(at((256.0, 96.0), true), (vec2(128.0, 96.0), vec2(0.5, 1.0)));
        // Una pequeña no se agranda más del doble.
        assert_eq!(at((16.0, 12.0), false), (vec2(32.0, 24.0), whole));
        assert_eq!(at((16.0, 12.0), true), (vec2(32.0, 24.0), whole));
    }

    #[test]
    fn lo_que_se_lee_en_ellas() {
        let mut w = cards(&["dos/", "dos/a", "dos/b", "vacía/", "nota.txt", "copia.zip"]);
        w.until("el recuento", |a| a.pane().entries.iter().all(|e| e.size >= 0));
        std::fs::write(w.path("nota.txt"), "primera\n\tsegunda\n").unwrap();
        let ctx = w.ctx.clone();
        w.app.apply(&ctx, Action::Refresh);
        w.wait_for("primera\n    segunda");
        for text in ["2 elementos", "Vacía", "ZIP"] {
            assert!(w.sees(text), "{text}");
        }
        let detail = |w: &Win, name: &str| {
            let e = w.app.pane().entries.iter().find(|e| e.display == name).unwrap();
            w.app.tile_detail(e)
        };
        let day = format::short_date(w.app.pane().entries[0].mtime);
        assert_eq!(detail(&w, "nota.txt"), format!("17 B · {day}"));
        let mut e = Entry::from_path(&w.path("nota.txt"));
        (e.broken, e.size, e.mtime) = (true, 0, 0);
        assert_eq!(w.app.tile_detail(&e), "");
        (e.broken, e.size) = (false, 5);
        assert_eq!(w.app.tile_detail(&e), "5 B");
        (e.is_dir, e.size) = (true, -1);
        assert_eq!(w.app.tile_detail(&e), "");
        // Al cambiar el nombre, el detalle deja sitio.
        w.pick("vacía");
        w.press(Key::F2, Modifiers::NONE);
        assert!(!w.sees("Vacía") && w.sees("2 elementos"));
    }

    /// Las flechas, el recuadro y las teclas van igual que con los iconos.
    #[test]
    fn se_manejan_igual() {
        let mut w = cards(&["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt", "h.txt"]);
        let cols = w.app.pane().rows[0].1;
        assert!((2..8).contains(&cols), "{cols}");
        w.pick("a.txt");
        w.press(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(w.chosen(), [w.names()[cols].clone()]);
        w.press(Key::A, CTRL);
        assert_eq!(w.chosen().len(), 8);
        // El tamaño se ve con cualquier zoom, y la fecha, desde el 100 %; el nombre sigue siendo el que se pulsa.
        for zoom in 0..=5 {
            w.app.s.icon_zoom = zoom;
            w.send(vec![]);
            w.pause();
            w.pick("b.txt");
            assert_eq!(w.chosen(), ["b.txt"], "{zoom}");
        }
    }

    /// PAN-33: bajo un icono, el nombre que no cabe se corta por el centro de su última línea: se
    /// ve cómo empieza y cómo acaba. En las tarjetas, por el final.
    #[test]
    fn los_nombres_largos_ensenan_el_final() {
        let long = "una carpeta con fotos del viaje de este verano a la playa con toda la familia y los perros 2024-07.txt";
        for (icons, rows, end) in [(FileIcons::Cid, 3, "07.txt"), (FileIcons::Lines, 2, "")] {
            let mut w = cards(&[long, "corto.txt"]);
            w.app.s.set_icons(icons);
            let seen = w.send(vec![]);
            let text = &seen.iter().find(|(t, _)| t.starts_with("una carpeta")).expect("el nombre").0;
            assert!(text.ends_with(end), "{text:?}");
            if rows == 3 {
                // Las dos primeras líneas, tal cual; y solo la última, cortada.
                let lines: Vec<&str> = text.lines().collect();
                assert!(lines.len() == rows && long.starts_with(&lines[..2].concat()) && lines[2].contains('…'), "{text:?}");
            }
            assert!(seen.iter().any(|(t, _)| t == "corto.txt"));
        }
    }

    #[test]
    fn el_estilo_se_guarda_como_en_linux() {
        let mut s = luna_core::Settings::default();
        assert_eq!(s.icons(), FileIcons::Cid);
        for icons in [FileIcons::Windows, FileIcons::Lines, FileIcons::Cid] {
            s.set_icons(icons);
            assert_eq!(s.icons(), icons);
        }
        // El 1 son los glifos de una letra que aquí no se sabe si está: los de Cid, que se parecen.
        s.icon_style = 1;
        assert_eq!(s.icons(), FileIcons::Cid);
    }
}
