//! Los iconos de línea de la interfaz: los de Cid (`draw_icon`) y, para lo que Cid no tiene
//! (lugares, discos y modos de vista), los de la versión en C++ de Luna (`lineicons.cpp`),
//! con el mismo trazo. Muchos de estos últimos son de Folio, el gestor de archivos de Omarchy
//! (https://github.com/omacom/folio), con esta licencia:
//!
//! MIT License
//!
//! Copyright (c) 2026 David Heinemeier Hansson
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy
//! of this software and associated documentation files (the "Software"), to deal
//! in the Software without restriction, including without limitation the rights
//! to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//! copies of the Software, and to permit persons to whom the Software is
//! furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in all
//! copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
//! SOFTWARE.

use egui::{pos2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};
use luna_core::mime::FileClass;
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icon {
    // Los de Cid.
    Sidebar,
    Split,
    Folder,
    Search,
    Terminal,
    Gear,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    Close,
    Minus,
    Plus,
    Check,
    Left,
    Right,
    Up,
    Down,
    Eye,
    Edit,
    Git,
    // Los de Luna: los lugares y los discos.
    Home,
    Desktop,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
    Recent,
    Star,
    Tag,
    Trash,
    Computer,
    Drive,
    Usb,
    Network,
    Disc,
    Bookmark,
    /// La chincheta de las pestañas fijas.
    Pin,
    // Y los modos de vista.
    Icons,
    Compact,
    List,
    Details,
    Tree,
    Columns,
    // Los de oír.
    Play,
    Pause,
    Again,
    // Las clases de archivo que no son ya un lugar.
    File,
    Archive,
    Code,
    Spreadsheet,
    Presentation,
    Font,
    Database,
    Package,
    Executable,
}

/// Todos, para las pruebas.
#[cfg(test)]
pub const ALL: [Icon; 56] = [
    Icon::Sidebar,
    Icon::Split,
    Icon::Folder,
    Icon::Search,
    Icon::Terminal,
    Icon::Gear,
    Icon::ChevronDown,
    Icon::ChevronRight,
    Icon::ChevronLeft,
    Icon::Close,
    Icon::Minus,
    Icon::Plus,
    Icon::Check,
    Icon::Left,
    Icon::Right,
    Icon::Up,
    Icon::Down,
    Icon::Eye,
    Icon::Edit,
    Icon::Git,
    Icon::Home,
    Icon::Desktop,
    Icon::Documents,
    Icon::Downloads,
    Icon::Music,
    Icon::Pictures,
    Icon::Videos,
    Icon::Recent,
    Icon::Star,
    Icon::Tag,
    Icon::Trash,
    Icon::Computer,
    Icon::Drive,
    Icon::Usb,
    Icon::Network,
    Icon::Disc,
    Icon::Bookmark,
    Icon::Pin,
    Icon::Icons,
    Icon::Compact,
    Icon::List,
    Icon::Details,
    Icon::Tree,
    Icon::Columns,
    Icon::Play,
    Icon::Pause,
    Icon::Again,
    Icon::File,
    Icon::Archive,
    Icon::Code,
    Icon::Spreadsheet,
    Icon::Presentation,
    Icon::Font,
    Icon::Database,
    Icon::Package,
    Icon::Executable,
];

impl Icon {
    /// El de una clase de archivo (ICO-20).
    pub fn of(class: FileClass) -> Icon {
        match class {
            FileClass::Folder => Icon::Folder,
            FileClass::Image => Icon::Pictures,
            FileClass::Video => Icon::Videos,
            FileClass::Music => Icon::Music,
            FileClass::Document => Icon::Documents,
            FileClass::Spreadsheet => Icon::Spreadsheet,
            FileClass::Presentation => Icon::Presentation,
            FileClass::Code => Icon::Code,
            FileClass::Archive => Icon::Archive,
            FileClass::DiskImage => Icon::Disc,
            FileClass::Package => Icon::Package,
            FileClass::Program => Icon::Executable,
            FileClass::Font => Icon::Font,
            FileClass::Database => Icon::Database,
            FileClass::Other => Icon::File,
        }
    }
}

/// El icono de cada modo de vista, en su orden (Ctrl+1…6).
pub const VIEWS: [Icon; 6] = [Icon::Icons, Icon::Compact, Icon::List, Icon::Details, Icon::Tree, Icon::Columns];

/// Dibuja `icon` en un cuadrado de lado `side` centrado en `c`. El trazo es siempre el de
/// Cid (1,6); solo engorda con los dibujos grandes.
pub fn draw(p: &Painter, c: Pos2, side: f32, icon: Icon, color: Color32) {
    let s = Stroke::new((side * 0.068).clamp(1.6, 4.0), color);
    let r = side * 0.5;
    // Los de Cid, en una rejilla de −1 a 1.
    let at = |x: f32, y: f32| pos2(c.x + x * r, c.y + y * r);
    let path = |pts: &[(f32, f32)]| {
        p.line(pts.iter().map(|&(x, y)| at(x, y)).collect::<Vec<_>>(), s);
    };
    let frame = |x: f32, y: f32| {
        p.rect_stroke(Rect::from_min_max(at(-x, -y), at(x, y)), 3.0f32.max(side * 0.12), s, StrokeKind::Inside);
    };
    // Los de Luna, en una de 0 a 24 que ocupan de 3 a 21: se agrandan para que llenen lo mismo.
    let u = side / 24.0 * 1.2;
    let pt = |x: f32, y: f32| pos2(c.x + (x - 12.0) * u, c.y + (y - 12.0) * u);
    let line = |pts: &[(f32, f32)]| {
        p.line(pts.iter().map(|&(x, y)| pt(x, y)).collect::<Vec<_>>(), s);
    };
    let closed = |pts: &[(f32, f32)]| {
        p.add(Shape::closed_line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), s));
    };
    let ring = |x: f32, y: f32, rad: f32| {
        p.circle_stroke(pt(x, y), rad * u, s);
    };
    let boxed = |x: f32, y: f32, w: f32, h: f32, rad: f32| {
        p.rect_stroke(Rect::from_min_max(pt(x, y), pt(x + w, y + h)), rad * u, s, StrokeKind::Middle);
    };
    match icon {
        Icon::Sidebar => {
            frame(0.9, 0.65);
            path(&[(-0.25, -0.65), (-0.25, 0.65)]);
        }
        Icon::Split => {
            frame(0.9, 0.65);
            path(&[(0.0, -0.65), (0.0, 0.65)]);
        }
        Icon::Folder => path(&[(-0.9, -0.6), (-0.3, -0.6), (-0.05, -0.3), (0.9, -0.3), (0.9, 0.65), (-0.9, 0.65), (-0.9, -0.6)]),
        Icon::Git => {
            path(&[(-0.45, -0.45), (-0.45, 0.45)]);
            for (x, y) in [(-0.45, -0.68), (-0.45, 0.68), (0.5, -0.35)] {
                p.circle_stroke(at(x, y), r * 0.2, s);
            }
            path(&[(0.5, -0.15), (0.5, 0.05), (-0.45, 0.3)]);
        }
        Icon::Search => {
            p.circle_stroke(at(-0.15, -0.15), r * 0.55, s);
            path(&[(0.27, 0.27), (0.85, 0.85)]);
        }
        Icon::Terminal => {
            frame(0.95, 0.7);
            path(&[(-0.55, -0.3), (-0.2, 0.0), (-0.55, 0.3)]);
            path(&[(0.0, 0.32), (0.5, 0.32)]);
        }
        Icon::Gear => {
            p.circle_stroke(c, r * 0.32, s);
            for i in 0..8 {
                let (sn, cs) = (i as f32 * TAU / 8.0).sin_cos();
                path(&[(cs * 0.58, sn * 0.58), (cs * 0.9, sn * 0.9)]);
            }
            p.circle_stroke(c, r * 0.6, s);
        }
        Icon::Play => {
            p.add(Shape::convex_polygon([(-0.45, -0.7), (0.75, 0.0), (-0.45, 0.7)].map(|(x, y)| at(x, y)).to_vec(), color, Stroke::NONE));
        }
        Icon::Pause => {
            for x in [-0.55, 0.15] {
                p.rect_filled(Rect::from_min_max(at(x, -0.7), at(x + 0.4, 0.7)), 0.0, color);
            }
        }
        Icon::Again => {
            // Casi una vuelta entera, con la punta de flecha donde acaba.
            let turn: Vec<(f32, f32)> = (0..=20).map(|i| (-0.9 + i as f32 / 20.0 * TAU * 0.8).sin_cos()).map(|(y, x)| (x * 0.7, y * 0.7)).collect();
            path(&turn);
            let (x, y) = turn[0];
            path(&[(x - 0.42, y + 0.02), (x, y), (x + 0.02, y - 0.42)]);
        }
        Icon::ChevronDown => path(&[(-0.5, -0.25), (0.0, 0.3), (0.5, -0.25)]),
        Icon::ChevronRight => path(&[(-0.25, -0.5), (0.3, 0.0), (-0.25, 0.5)]),
        Icon::ChevronLeft => path(&[(0.25, -0.5), (-0.3, 0.0), (0.25, 0.5)]),
        Icon::Close => {
            path(&[(-0.6, -0.6), (0.6, 0.6)]);
            path(&[(-0.6, 0.6), (0.6, -0.6)]);
        }
        Icon::Minus => path(&[(-0.65, 0.0), (0.65, 0.0)]),
        Icon::Plus => {
            path(&[(-0.6, 0.0), (0.6, 0.0)]);
            path(&[(0.0, -0.6), (0.0, 0.6)]);
        }
        Icon::Check => {
            let pts = [(-0.7, 0.05), (-0.2, 0.55), (0.75, -0.5)];
            p.line(pts.iter().map(|&(x, y)| at(x, y)).collect::<Vec<_>>(), Stroke::new(s.width.max(2.0), color));
        }
        // Las flechas, la de subir de Cid girada.
        Icon::Up | Icon::Down | Icon::Left | Icon::Right => {
            let turn = |(x, y): (f32, f32)| match icon {
                Icon::Up => (x, y),
                Icon::Down => (x, -y),
                Icon::Left => (y, x),
                _ => (-y, x),
            };
            path(&[(0.0, 0.6), (0.0, -0.6)].map(turn));
            path(&[(-0.45, -0.15), (0.0, -0.6), (0.45, -0.15)].map(turn));
        }
        Icon::Eye => {
            path(&[(-0.95, 0.0), (-0.5, -0.42), (0.0, -0.58), (0.5, -0.42), (0.95, 0.0), (0.5, 0.42), (0.0, 0.58), (-0.5, 0.42), (-0.95, 0.0)]);
            p.circle_stroke(c, r * 0.24, s);
        }
        Icon::Edit => {
            path(&[(-0.75, 0.75), (-0.7, 0.35), (0.45, -0.8), (0.8, -0.45), (-0.35, 0.7), (-0.75, 0.75)]);
            path(&[(0.25, -0.6), (0.6, -0.25)]);
        }

        Icon::Home => {
            line(&[(4.0, 11.0), (12.0, 4.0), (20.0, 11.0)]);
            line(&[(6.0, 9.5), (6.0, 20.0), (18.0, 20.0), (18.0, 9.5)]);
            line(&[(10.0, 20.0), (10.0, 15.0), (14.0, 15.0), (14.0, 20.0)]);
        }
        Icon::Desktop => {
            boxed(4.0, 4.0, 16.0, 11.0, 2.0);
            line(&[(9.0, 20.0), (15.0, 20.0)]);
            line(&[(12.0, 15.0), (12.0, 20.0)]);
        }
        Icon::Documents => {
            closed(&[(6.0, 3.0), (14.0, 3.0), (18.0, 7.0), (18.0, 21.0), (6.0, 21.0)]);
            line(&[(14.0, 3.0), (14.0, 7.0), (18.0, 7.0)]);
            line(&[(9.0, 12.0), (15.0, 12.0)]);
            line(&[(9.0, 16.0), (15.0, 16.0)]);
        }
        Icon::Downloads => {
            line(&[(12.0, 4.0), (12.0, 15.0)]);
            line(&[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)]);
            line(&[(4.0, 20.0), (20.0, 20.0)]);
        }
        Icon::Music => {
            line(&[(9.0, 17.0), (9.0, 5.0), (20.0, 3.0), (20.0, 15.0)]);
            ring(6.5, 17.0, 2.5);
            ring(17.5, 15.0, 2.5);
        }
        Icon::Pictures => {
            boxed(3.0, 5.0, 18.0, 14.0, 2.0);
            line(&[(3.5, 16.0), (8.0, 11.0), (12.0, 15.0), (15.0, 12.0), (20.5, 17.5)]);
            ring(16.0, 9.0, 1.2);
        }
        Icon::Videos => {
            boxed(3.0, 5.0, 18.0, 14.0, 2.0);
            closed(&[(10.0, 9.0), (10.0, 15.0), (15.0, 12.0)]);
        }
        Icon::Recent => {
            ring(12.0, 12.0, 9.0);
            line(&[(12.0, 7.0), (12.0, 12.0), (15.0, 14.0)]);
        }
        Icon::Star => closed(&[(12.0, 3.5), (14.6, 8.8), (20.5, 9.7), (16.2, 13.8), (17.2, 19.6), (12.0, 16.9), (6.8, 19.6), (7.8, 13.8), (3.5, 9.7), (9.4, 8.8)]),
        Icon::Tag => {
            closed(&[(4.0, 4.0), (12.0, 4.0), (20.5, 12.5), (12.5, 20.5), (4.0, 12.0)]);
            ring(8.2, 8.2, 1.2);
        }
        Icon::Trash => {
            line(&[(4.0, 7.0), (20.0, 7.0)]);
            line(&[(9.0, 7.0), (9.0, 4.0), (15.0, 4.0), (15.0, 7.0)]);
            line(&[(6.0, 7.0), (7.0, 20.0), (17.0, 20.0), (18.0, 7.0)]);
        }
        Icon::Computer => {
            // Un portátil: la pantalla y la base (el escritorio ya es un monitor).
            boxed(5.0, 5.0, 14.0, 10.0, 1.5);
            closed(&[(5.0, 15.0), (19.0, 15.0), (21.0, 19.0), (3.0, 19.0)]);
        }
        Icon::Drive => {
            boxed(3.0, 6.0, 18.0, 12.0, 2.0);
            line(&[(7.0, 14.0), (9.0, 14.0)]);
        }
        Icon::Usb => {
            boxed(9.0, 3.0, 6.0, 5.0, 1.0);
            boxed(7.0, 8.0, 10.0, 13.0, 2.0);
        }
        Icon::Network => {
            ring(12.0, 5.0, 2.5);
            ring(5.0, 18.0, 2.5);
            ring(19.0, 18.0, 2.5);
            line(&[(10.8, 7.2), (6.2, 15.8)]);
            line(&[(13.2, 7.2), (17.8, 15.8)]);
            line(&[(7.5, 18.0), (16.5, 18.0)]);
        }
        Icon::Disc => {
            ring(12.0, 12.0, 9.0);
            ring(12.0, 12.0, 2.5);
            // Los dos brillos.
            for from in [194.8f32, 14.8] {
                let arc: Vec<(f32, f32)> = (0..=6)
                    .map(|i| {
                        let (sn, cs) = (from + i as f32 * 60.4 / 6.0).to_radians().sin_cos();
                        (12.0 + 5.5 * cs, 12.0 + 5.5 * sn)
                    })
                    .collect();
                line(&arc);
            }
        }
        Icon::Bookmark => closed(&[(6.0, 4.0), (18.0, 4.0), (18.0, 21.0), (12.0, 17.0), (6.0, 21.0)]),

        Icon::Pin => {
            closed(&[(9.0, 3.5), (15.0, 3.5), (15.0, 10.0), (18.0, 14.0), (6.0, 14.0), (9.0, 10.0)]);
            line(&[(12.0, 14.0), (12.0, 20.5)]);
        }
        Icon::Icons => {
            for (x, y) in [(4.0, 4.0), (14.0, 4.0), (4.0, 14.0), (14.0, 14.0)] {
                boxed(x, y, 6.0, 6.0, 1.0);
            }
        }
        Icon::Compact => {
            for y in [6.0, 12.0, 18.0] {
                line(&[(4.0, y), (10.5, y)]);
                line(&[(13.5, y), (20.0, y)]);
            }
        }
        Icon::List => {
            for y in [6.0, 12.0, 18.0] {
                line(&[(4.0, y), (20.0, y)]);
            }
        }
        Icon::Details => {
            boxed(3.0, 4.0, 18.0, 16.0, 2.0);
            line(&[(3.0, 9.0), (21.0, 9.0)]);
            line(&[(3.0, 14.5), (21.0, 14.5)]);
            line(&[(10.0, 9.0), (10.0, 20.0)]);
        }
        Icon::Tree => {
            line(&[(6.0, 3.0), (6.0, 19.0), (12.0, 19.0)]);
            line(&[(6.0, 8.0), (12.0, 8.0)]);
            boxed(13.0, 5.0, 7.0, 6.0, 1.0);
            boxed(13.0, 16.0, 7.0, 6.0, 1.0);
        }
        Icon::Columns => {
            boxed(3.0, 4.0, 18.0, 16.0, 2.0);
            line(&[(9.0, 4.0), (9.0, 20.0)]);
            line(&[(15.0, 4.0), (15.0, 20.0)]);
        }

        Icon::File => {
            closed(&[(6.0, 3.0), (14.0, 3.0), (18.0, 7.0), (18.0, 21.0), (6.0, 21.0)]);
            line(&[(14.0, 3.0), (14.0, 7.0), (18.0, 7.0)]);
        }
        Icon::Archive => {
            boxed(3.0, 4.0, 18.0, 16.0, 2.0);
            line(&[(3.0, 9.0), (21.0, 9.0)]);
            line(&[(12.0, 9.0), (12.0, 17.0)]);
            line(&[(9.5, 12.0), (12.0, 12.0)]);
            line(&[(12.0, 15.0), (14.5, 15.0)]);
        }
        Icon::Code => {
            line(&[(8.0, 8.0), (4.0, 12.0), (8.0, 16.0)]);
            line(&[(16.0, 8.0), (20.0, 12.0), (16.0, 16.0)]);
            line(&[(13.5, 6.0), (10.5, 18.0)]);
        }
        Icon::Spreadsheet => {
            boxed(3.0, 4.0, 18.0, 16.0, 2.0);
            for y in [9.5, 14.5] {
                line(&[(3.0, y), (21.0, y)]);
            }
            for x in [9.0, 15.0] {
                line(&[(x, 9.5), (x, 20.0)]);
            }
        }
        Icon::Presentation => {
            boxed(3.0, 4.0, 18.0, 12.0, 2.0);
            line(&[(12.0, 16.0), (12.0, 19.0)]);
            line(&[(8.0, 21.0), (12.0, 19.0), (16.0, 21.0)]);
            for (x, y) in [(7.5, 11.0), (12.0, 8.0), (16.5, 9.5)] {
                line(&[(x, 13.0), (x, y)]);
            }
        }
        Icon::Font => {
            line(&[(5.5, 20.0), (12.0, 4.0), (18.5, 20.0)]);
            line(&[(7.5, 15.0), (16.5, 15.0)]);
            for x in [4.0, 16.5] {
                line(&[(x, 20.0), (x + 3.5, 20.0)]);
            }
        }
        Icon::Database => {
            // Un cilindro: la tapa entera y, de las demás, la mitad de delante.
            let half = |y: f32, from: f32, to: f32| -> Vec<(f32, f32)> {
                let turn = |i: i32| (from + (to - from) * i as f32 / 24.0).sin_cos();
                (0..=24).map(turn).map(|(sn, cs)| (12.0 + 7.5 * cs, y + 2.5 * sn)).collect()
            };
            line(&half(6.5, 0.0, TAU));
            line(&half(12.0, 0.0, TAU / 2.0));
            line(&half(17.5, 0.0, TAU / 2.0));
            for x in [4.5, 19.5] {
                line(&[(x, 6.5), (x, 17.5)]);
            }
        }
        Icon::Package => {
            closed(&[(12.0, 3.0), (20.0, 7.5), (20.0, 16.5), (12.0, 21.0), (4.0, 16.5), (4.0, 7.5)]);
            line(&[(4.0, 7.5), (12.0, 12.0), (20.0, 7.5)]);
            line(&[(12.0, 12.0), (12.0, 21.0)]);
        }
        Icon::Executable => {
            boxed(3.0, 4.0, 18.0, 16.0, 2.0);
            line(&[(7.0, 10.0), (10.0, 12.5), (7.0, 15.0)]);
            line(&[(12.0, 15.0), (17.0, 15.0)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cada icono pinta algo, centrado y sin salirse de su cuadrado.
    #[test]
    fn todos_se_dibujan_en_su_sitio() {
        let ctx = egui::Context::default();
        for side in [8.0f32, 16.0, 64.0] {
            for icon in ALL {
                let c = pos2(100.0, 100.0);
                let mut out = ctx.run_ui(Default::default(), |ui| draw(ui.painter(), c, side, icon, Color32::RED));
                out.textures_delta.clear();
                let seen = out.shapes.iter().filter(|s| !matches!(s.shape, Shape::Noop)).fold(Rect::NOTHING, |r, s| r.union(s.shape.visual_bounding_rect()));
                let room = Rect::from_center_size(c, egui::Vec2::splat(side * 1.02 + 4.0));
                assert!(seen.is_positive() || icon == Icon::Minus, "{icon:?} a {side}: no pinta nada");
                assert!(room.contains_rect(seen), "{icon:?} a {side}: {seen:?} se sale de {room:?}");
                assert!((seen.center() - c).length() <= side * 0.2, "{icon:?} a {side}: no está centrado: {seen:?}");
            }
        }
    }
}
