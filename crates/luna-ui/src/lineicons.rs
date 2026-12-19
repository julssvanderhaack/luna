//! The line drawings of Luna's buttons and menus, taken from
//! `src/lineicons.cpp` (ICO-14): stroke data in a 24×24 box, no fill.
//! Many are those of Folio, Omarchy's file manager
//! (https://github.com/omacom/folio), under:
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

use egui::{pos2, Color32, Painter, Pos2, Rect, Stroke};
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::PI;

fn circle(cx: f32, cy: f32, r: f32) -> String {
    format!("M{} {}a{r} {r} 0 1 0 {} 0a{r} {r} 0 1 0 {} 0", cx - r, cy, 2.0 * r, -2.0 * r)
}

/// A rectangle whose corners are rounded by `rad` (quadratic curves).
fn boxed(x: f32, y: f32, w: f32, h: f32, rad: f32) -> String {
    if rad <= 0.0 {
        return format!("M{x} {y}h{w}v{h}h{}z", -w);
    }
    let (x2, y2) = (x + w, y + h);
    format!(
        "M{} {y}H{}Q{x2} {y} {x2} {}V{}Q{x2} {y2} {} {y2}H{}Q{x} {y2} {x} {}V{}Q{x} {y} {} {y}Z",
        x + rad,
        x2 - rad,
        y + rad,
        y2 - rad,
        x2 - rad,
        x + rad,
        y2 - rad,
        y + rad,
        x + rad
    )
}

fn page(r: f32) -> String {
    if r <= 0.0 {
        "M6 3h8l4 4v14H6zM14 3v4h4"
    } else {
        "M8 3H14L18 7V19Q18 21 16 21H8Q6 21 6 19V5Q6 3 8 3ZM14 3v4h4"
    }
    .to_string()
}

fn folder_box(r: f32) -> String {
    if r <= 0.0 {
        "M3 6h7l2 2h9v11H3z"
    } else {
        "M3 8Q3 6 5 6H10L12 8H19Q21 8 21 10V17Q21 19 19 19H5Q3 19 3 17Z"
    }
    .to_string()
}

/// The stroke of a drawing, as SVG path data; empty if there is none by that name (ICO-16).
pub fn path(n: &str, rounded: bool) -> String {
    let r = if rounded { 2.0 } else { 0.0 };
    let s = |x: &str| x.to_string();
    match n {
        // ---- Folio's own drawings
        "documents" => page(r) + "M9 12h6M9 16h6",
        "downloads" => s("M12 4v11M7 10l5 5 5-5M4 20h16"),
        "pictures" | "image" => boxed(3., 5., 18., 14., r) + "M3 16l5-5 4 4 3-3 6 6" + &circle(16., 9., 1.5),
        "music" => s("M9 17V5l11-2v12") + &circle(6.5, 17., 2.5) + &circle(17.5, 15., 2.5),
        "videos" => boxed(3., 5., 18., 14., r) + "M10 9v6l5-3z",
        "archive" => boxed(3., 4., 18., 16., r) + "M3 9h18M12 9v8M9.5 12h2.5M12 15h2.5",
        "disc" => circle(12., 12., 9.) + &circle(12., 12., 2.5) + "M6.7 10.6A5.5 5.5 0 0 1 10.6 6.7M17.3 13.4A5.5 5.5 0 0 1 13.4 17.3",
        "code" | "projects" => s("M8 8l-4 4 4 4M16 8l4 4-4 4M13.5 6l-3 12"),
        "spreadsheet" => boxed(3., 4., 18., 16., r) + "M3 9.5h18M3 14.5h18M9 9.5v10.5M15 9.5v10.5",
        "presentation" => boxed(3., 4., 18., 12., r) + "M12 16v3M8 21l4-2 4 2M7.5 13v-2M12 13v-5M16.5 13v-3.5",
        "font" => s("M5.5 20L12 4l6.5 16M7.5 15h9M4 20h3.5M16.5 20h3.5"),
        "database" => s("M4.5 6.5a7.5 2.5 0 1 0 15 0a7.5 2.5 0 1 0 -15 0M4.5 6.5v11M19.5 6.5v11M4.5 12a7.5 2.5 0 0 0 15 0M4.5 17.5a7.5 2.5 0 0 0 15 0"),
        "package" => s("M12 3l8 4.5v9L12 21l-8-4.5v-9zM12 12l8-4.5M12 12v9M12 12L4 7.5"),
        "executable" => boxed(3., 4., 18., 16., r) + "M7 10l3 2.5L7 15M12 15h5",
        "recent" => circle(12., 12., 9.) + "M12 7v5l3 2",
        "trash" => s("M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"),
        "drive" | "disk" | "root" => boxed(3., 6., 18., 12., r) + "M7 14h2",
        "eject" => s("M12 5l7 8H5zM5 18h14"),
        "mount" => s("M12 14l7-8H5zM5 18h14"),
        "desktop" | "peer" => boxed(4., 4., 16., 11., r) + "M9 20h6M12 15v5",
        "network" => circle(12., 5., 2.5) + &circle(5., 18., 2.5) + &circle(19., 18., 2.5) + "M10.8 7.2L6.2 15.8M13.2 7.2l4.6 8.6M7.5 18h9",
        "folder" | "bookmark-folder" => folder_box(r),
        "back" => s("M15 6l-6 6 6 6"),
        "forward" => s("M9 6l6 6-6 6"),
        "filter" => s("M4 5h16l-6 7v6l-4 2v-8z"),
        "icons" | "grid" => {
            boxed(4., 4., 6., 6., r / 2.) + &boxed(14., 4., 6., 6., r / 2.) + &boxed(4., 14., 6., 6., r / 2.) + &boxed(14., 14., 6., 6., r / 2.)
        }
        "list" | "menu" => s("M4 6h16M4 12h16M4 18h16"),
        "columns" => boxed(3., 4., 18., 16., r) + "M9 4v16M15 4v16",
        "sort" => s("M6 4v16M3 17l3 3 3-3M12 11l3-7 3 7M13.2 8.4h3.6M12 14h6l-6 6h6"),
        "play" => s("M8 5v14l11-7z"),
        "pause" => s("M8 5v14M16 5v14"),
        "open" => s("M14 4h6v6M20 4l-9 9M18 14v6H4V6h6"),
        "audio" => s("M4 10v4M8 7v10M12 4v16M16 8v8M20 11v2"),
        "check" => s("M5 12l5 5 9-10"),
        "close" => s("M6 6l12 12M18 6L6 18"),
        // ---- Luna's, drawn the same way
        "up" => s("M6 15l6-6 6 6"),
        "chevron" => s("M6 9l6 6 6-6"),
        "search" => circle(11., 11., 6.5) + "M16 16l4.5 4.5",
        "zoomin" => circle(11., 11., 6.5) + "M16 16l4.5 4.5M8 11h6M11 8v6",
        "zoomout" => circle(11., 11., 6.5) + "M16 16l4.5 4.5M8 11h6",
        "compact" => s("M4 6h7M13 6h7M4 12h7M13 12h7M4 18h7M13 18h7"),
        "details" => boxed(3., 4., 18., 16., r) + "M3 9h18M3 14.5h18M10 9v11",
        "tree" => s("M6 3v13Q6 19 9 19h3M6 8h6") + &boxed(13., 5., 7., 6., r / 2.) + &boxed(13., 16., 7., 6., r / 2.),
        "split" => boxed(3., 4., 18., 16., r) + "M12 4v16",
        "sidebar" => boxed(3., 4., 18., 16., r) + "M9 4v16",
        "refresh" => s("M20 11A8 8 0 1 0 17.7 16.7M20 5v6h-6"),
        "newfolder" => folder_box(r) + "M12 10.5v5M9.5 13h5",
        "plus" | "newtab" | "add" | "bookmark-add" => s("M12 5v14M5 12h14"),
        "terminal" => s("M5 7l5 5-5 5M12 18h7"),
        "settings" => s("M4 7h9M17 7h3M4 17h3M11 17h9") + &circle(15., 7., 2.) + &circle(9., 17., 2.),
        "edit" => s("M4 20h4L19 9l-4-4L4 16zM13.5 6.5l4 4"),
        "copy" => boxed(8., 8., 12., 12., r) + "M16 8V4H4v12h4",
        "cut" => circle(6., 18., 2.5) + &circle(18., 18., 2.5) + "M8.1 16.3L19 4M15.9 16.3L5 4",
        "paste" => boxed(5., 5., 14., 16., r) + "M9 5V3h6v2M9 11h6M9 15h4",
        "info" => circle(12., 12., 9.) + "M12 11v6M12 7.5v.5",
        "lock" => boxed(5., 11., 14., 10., r) + "M8 11V8a4 4 0 0 1 8 0v3",
        "unlock" => boxed(5., 11., 14., 10., r) + "M8 11V8a4 4 0 0 1 7.5-2",
        "star" | "starred" => s("M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8L3.5 9.7l5.9-.9z"),
        "restore" => s("M9 14L4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3"),
        "history" => s("M3.5 12A8.5 8.5 0 1 0 6 6M3.5 4v4h4M12 7.5V12l3 2"),
        "crumbs" => s("M5 8l4 4-4 4M12 8l4 4-4 4"),
        "hidden" => s("M3 12Q7 6 12 6T21 12Q17 18 12 18T3 12") + &circle(12., 12., 2.5) + "M4 4l16 16",
        "cancel" => circle(12., 12., 9.) + "M5.6 5.6l12.8 12.8",
        "phone" => boxed(7., 3., 10., 18., r) + "M11 17.5h2",
        "git" | "branch" => circle(6., 6., 2.) + &circle(6., 18., 2.) + &circle(18., 6., 2.) + "M6 8v8M18 8Q18 14 8 16.5",
        "home" => s("M4 11l8-7 8 7M6 9.5V20h12V9.5M10 20v-5h4v5"),
        "trash-full" => s("M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6"),
        "usb" => boxed(9., 3., 6., 5., r / 2.) + &boxed(7., 8., 10., 13., r),
        "bookmark" => s("M6 4h12v17l-6-4-6 4z"),
        "cloud" => s("M7 18A4.5 4.5 0 0 1 6.5 9A6 6 0 0 1 18 10.5A3.75 3.75 0 0 1 17.5 18Z"),
        "dropbox" => s("M7 4l5 3.2-5 3.2-5-3.2zM17 4l5 3.2-5 3.2-5-3.2zM7 10.4l5 3.2-5 3.2-5-3.2zM17 10.4l5 3.2-5 3.2-5-3.2zM7 18.4l5 3 5-3"),
        "games" => boxed(3., 7., 18., 11., r) + "M7 12.5h4M9 10.5v4" + &circle(15.5, 11.5, 0.8) + &circle(17.5, 13.5, 0.8),
        "books" => s("M5 4h13v14H7a2 2 0 0 0 0 4h11M5 4v16"),
        "work" => boxed(3., 7., 18., 13., r) + "M9 7V5h6v2M3 12h18",
        "templates" => boxed(4., 4., 16., 16., r) + "M4 10h16M10 10v10",
        "public" => circle(12., 12., 9.) + "M3 12h18M12 3Q17 7.5 12 21M12 3Q7 7.5 12 21",
        "file" => page(r),
        _ => String::new(),
    }
}

/// One continuous stroke, in the 24×24 box.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub points: Vec<Pos2>,
    pub closed: bool,
}

/// Turns SVG path data into straight pieces. Understands what the drawings
/// use: M L H V Q T A Z, absolute and relative.
pub fn flatten(d: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut cur: Vec<Pos2> = Vec::new();
    let (mut pos, mut start, mut last_ctrl) = (pos2(0.0, 0.0), pos2(0.0, 0.0), None::<Pos2>);
    let bytes = d.as_bytes();
    let mut i = 0;
    let mut cmd = b' ';
    // The next number at or after `i`, if one comes before the next letter.
    let number = |i: &mut usize| -> Option<f32> {
        while *i < bytes.len() && (bytes[*i] == b' ' || bytes[*i] == b',') {
            *i += 1;
        }
        let from = *i;
        if *i < bytes.len() && (bytes[*i] == b'-' || bytes[*i] == b'+') {
            *i += 1;
        }
        let mut dot = false;
        while *i < bytes.len() && (bytes[*i].is_ascii_digit() || (bytes[*i] == b'.' && !dot)) {
            dot |= bytes[*i] == b'.';
            *i += 1;
        }
        d[from..*i].parse().ok()
    };
    let finish = |cur: &mut Vec<Pos2>, out: &mut Vec<Line>, closed: bool| {
        if cur.len() > 1 {
            out.push(Line {
                points: std::mem::take(cur),
                closed,
            });
        } else {
            cur.clear();
        }
    };
    loop {
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i].is_ascii_alphabetic() {
            cmd = bytes[i];
            i += 1;
            if cmd == b'Z' || cmd == b'z' {
                finish(&mut cur, &mut out, true);
                pos = start;
                last_ctrl = None;
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { pos } else { pos2(0.0, 0.0) };
        let mut ctrl = None;
        match cmd.to_ascii_uppercase() {
            b'M' => {
                let (Some(x), Some(y)) = (number(&mut i), number(&mut i)) else { break };
                finish(&mut cur, &mut out, false);
                pos = pos2(base.x + x, base.y + y);
                start = pos;
                cur.push(pos);
                cmd = if rel { b'l' } else { b'L' }; // what follows are lines
            }
            b'L' => {
                let (Some(x), Some(y)) = (number(&mut i), number(&mut i)) else { break };
                pos = pos2(base.x + x, base.y + y);
                cur.push(pos);
            }
            b'H' => {
                let Some(x) = number(&mut i) else { break };
                pos.x = base.x + x;
                cur.push(pos);
            }
            b'V' => {
                let Some(y) = number(&mut i) else { break };
                pos.y = base.y + y;
                cur.push(pos);
            }
            b'Q' | b'T' => {
                let c1 = if cmd.eq_ignore_ascii_case(&b'Q') {
                    let (Some(x), Some(y)) = (number(&mut i), number(&mut i)) else { break };
                    pos2(base.x + x, base.y + y)
                } else {
                    // The mirror of the last control point.
                    last_ctrl.map(|c: Pos2| pos2(2.0 * pos.x - c.x, 2.0 * pos.y - c.y)).unwrap_or(pos)
                };
                let (Some(x), Some(y)) = (number(&mut i), number(&mut i)) else { break };
                let end = pos2(base.x + x, base.y + y);
                for k in 1..=8 {
                    let t = k as f32 / 8.0;
                    let u = 1.0 - t;
                    cur.push(pos2(
                        u * u * pos.x + 2.0 * u * t * c1.x + t * t * end.x,
                        u * u * pos.y + 2.0 * u * t * c1.y + t * t * end.y,
                    ));
                }
                pos = end;
                ctrl = Some(c1);
            }
            b'A' => {
                let v: Vec<f32> = (0..7).map_while(|_| number(&mut i)).collect();
                if v.len() < 7 {
                    break;
                }
                let end = pos2(base.x + v[5], base.y + v[6]);
                arc(&mut cur, pos, end, v[0], v[1], v[2], v[3] != 0.0, v[4] != 0.0);
                pos = end;
            }
            _ => break,
        }
        last_ctrl = ctrl;
    }
    finish(&mut cur, &mut out, false);
    out
}

/// An SVG elliptical arc from `a` to `b`, added to `out` as short lines.
#[allow(clippy::too_many_arguments)]
fn arc(out: &mut Vec<Pos2>, a: Pos2, b: Pos2, rx: f32, ry: f32, turn_deg: f32, large: bool, sweep: bool) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || a == b {
        out.push(b);
        return;
    }
    let phi = turn_deg.to_radians();
    let (sin, cos) = phi.sin_cos();
    let (dx, dy) = ((a.x - b.x) / 2.0, (a.y - b.y) / 2.0);
    let (x1, y1) = (cos * dx + sin * dy, -sin * dx + cos * dy);
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = (num.max(0.0) / den).sqrt();
    if large == sweep {
        k = -k;
    }
    let (cxp, cyp) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let (cx, cy) = (cos * cxp - sin * cyp + (a.x + b.x) / 2.0, sin * cxp + cos * cyp + (a.y + b.y) / 2.0);
    let angle = |ux: f32, uy: f32| uy.atan2(ux);
    let t1 = angle((x1 - cxp) / rx, (y1 - cyp) / ry);
    let mut dt = angle((-x1 - cxp) / rx, (-y1 - cyp) / ry) - t1;
    if sweep && dt < 0.0 {
        dt += 2.0 * PI;
    } else if !sweep && dt > 0.0 {
        dt -= 2.0 * PI;
    }
    let steps = ((dt.abs() / (PI / 12.0)).ceil() as usize).max(2);
    for s in 1..=steps {
        let t = t1 + dt * s as f32 / steps as f32;
        let (st, ct) = t.sin_cos();
        out.push(pos2(cx + cos * rx * ct - sin * ry * st, cy + sin * rx * ct + cos * ry * st));
    }
}

thread_local! {
    static LINES: RefCell<HashMap<(String, bool), Vec<Line>>> = RefCell::new(HashMap::new());
}

/// Paints the drawing `name` in the largest square that fits in `rect`. An
/// unknown name paints the blank page (ICO-16).
pub fn paint(p: &Painter, rect: Rect, name: &str, color: Color32) {
    let side = rect.width().min(rect.height());
    let origin = rect.center() - egui::vec2(side / 2.0, side / 2.0);
    let scale = side / 24.0;
    // ICO-17: the stroke grows with the icon, within limits.
    let stroke = Stroke::new((side * 0.068).clamp(1.4, 3.2), color);
    LINES.with(|cache| {
        let mut cache = cache.borrow_mut();
        // ICO-18: with no roundness the boxes of the drawings are square too.
        let rounded = crate::look::radius() > 0;
        let lines = cache.entry((name.to_string(), rounded)).or_insert_with(|| {
            let d = path(name, rounded);
            flatten(if d.is_empty() {
                "M8 3H14L18 7V19Q18 21 16 21H8Q6 21 6 19V5Q6 3 8 3ZM14 3v4h4"
            } else {
                &d
            })
        });
        for line in lines.iter() {
            let points: Vec<Pos2> = line.points.iter().map(|q| origin + q.to_vec2() * scale).collect();
            p.add(if line.closed {
                egui::Shape::closed_line(points, stroke)
            } else {
                egui::Shape::line(points, stroke)
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every drawing the window asks for exists and parses into something
    /// that stays inside the box (ICO-16).
    #[test]
    fn ico_16_the_drawings_the_window_uses() {
        let names = [
            "back",
            "forward",
            "up",
            "search",
            "network",
            "edit",
            "crumbs",
            "sidebar",
            "split",
            "icons",
            "compact",
            "list",
            "details",
            "tree",
            "columns",
            "terminal",
            "newtab",
            "newfolder",
            "restore",
            "hidden",
            "trash",
            "refresh",
            "star",
            "settings",
            "info",
            "zoomin",
            "zoomout",
            "open",
            "copy",
            "home",
            "documents",
            "downloads",
            "music",
            "pictures",
            "videos",
            "desktop",
            "recent",
            "drive",
            "usb",
            "add",
            "folder",
            "eject",
            "check",
            "close",
            "trash-full",
            "starred",
            "chevron",
            "file",
        ];
        for n in names {
            let lines = flatten(&path(n, true));
            assert!(!lines.is_empty(), "{n} has no drawing");
            for l in &lines {
                for q in &l.points {
                    assert!((-0.5..=24.5).contains(&q.x) && (-0.5..=24.5).contains(&q.y), "{n} leaves the box at {q:?}");
                }
            }
        }
        assert!(path("no-existe", true).is_empty());
    }

    #[test]
    fn paths_are_read_as_svg_does() {
        let l = flatten("M2 3h4v5H2z");
        assert_eq!(l.len(), 1);
        assert!(l[0].closed);
        assert_eq!(l[0].points, vec![pos2(2., 3.), pos2(6., 3.), pos2(6., 8.), pos2(2., 8.)]);
        // Numbers glued together, and a line implied after a move.
        let l = flatten("M9 17V5l11-2v12M1 1 3 3");
        assert_eq!(l[0].points, vec![pos2(9., 17.), pos2(9., 5.), pos2(20., 3.), pos2(20., 15.)]);
        assert_eq!(l[1].points, vec![pos2(1., 1.), pos2(3., 3.)]);
        // A full circle from two half arcs ends where it began.
        let l = flatten(&circle(12., 12., 9.));
        let (first, last) = (l[0].points[0], *l[0].points.last().unwrap());
        assert!((first - last).length() < 0.01);
        assert!(l[0].points.iter().all(|q| ((*q - pos2(12., 12.)).length() - 9.0).abs() < 0.05));
    }
}
