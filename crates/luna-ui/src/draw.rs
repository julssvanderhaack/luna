//! Luna's own drawings: the folder and the sheet of paper, in the theme's
//! colours. No icon font and no image files.

use crate::look::{alpha, c};
use egui::{pos2, vec2, CornerRadius, Painter, Rect, Shape, Stroke};
use luna_core::{Entry, Theme};

/// Draws the item's icon inside `rect` (a square).
pub fn icon(p: &Painter, rect: Rect, e: &Entry, t: &Theme) {
    let dim = e.hidden;
    if e.is_dir {
        folder(p, rect, t, dim);
    } else {
        sheet(p, rect, t, dim);
    }
    if e.is_link {
        link_mark(p, rect, t);
    }
    if e.broken {
        let s = rect.width();
        let o = rect.right_bottom() - vec2(s * 0.28, s * 0.28);
        let stroke = Stroke::new((s * 0.09).max(1.5), c(t.red));
        let r = s * 0.14;
        p.line_segment([o - vec2(r, r), o + vec2(r, r)], stroke);
        p.line_segment([o + vec2(-r, r), o + vec2(r, -r)], stroke);
    }
}

pub fn folder(p: &Painter, rect: Rect, t: &Theme, dim: bool) {
    let s = rect.width();
    let a = if dim { 120 } else { 255 };
    let back = alpha(t.accent.mix(t.bg, 0.35), a);
    let front = alpha(t.accent, a);
    let r = CornerRadius::same((s * 0.10).clamp(1.0, 12.0) as u8);
    let body = Rect::from_min_max(rect.left_top() + vec2(s * 0.08, s * 0.24), rect.right_bottom() - vec2(s * 0.08, s * 0.14));
    // The tab behind, then the front a little lower.
    let tab = Rect::from_min_max(body.left_top() - vec2(0.0, s * 0.10), pos2(body.left() + s * 0.38, body.top() + s * 0.10));
    p.rect_filled(tab, r, back);
    p.rect_filled(body, r, back);
    let face = Rect::from_min_max(body.left_top() + vec2(0.0, s * 0.10), body.right_bottom());
    p.rect_filled(face, r, front);
}

pub fn sheet(p: &Painter, rect: Rect, t: &Theme, dim: bool) {
    let s = rect.width();
    let a = if dim { 110 } else { 255 };
    let paper = alpha(t.fg_dim.mix(t.bg, 0.55), a);
    let line = alpha(t.fg_dim, a);
    let body = Rect::from_min_max(rect.left_top() + vec2(s * 0.20, s * 0.08), rect.right_bottom() - vec2(s * 0.20, s * 0.08));
    let fold = s * 0.20;
    // A sheet with its top right corner folded.
    let outline = vec![
        body.left_top(),
        pos2(body.right() - fold, body.top()),
        pos2(body.right(), body.top() + fold),
        body.right_bottom(),
        body.left_bottom(),
    ];
    p.add(Shape::convex_polygon(outline, paper, Stroke::new(1.0, line)));
    p.line_segment(
        [pos2(body.right() - fold, body.top()), pos2(body.right() - fold, body.top() + fold)],
        Stroke::new(1.0, line),
    );
    p.line_segment(
        [pos2(body.right() - fold, body.top() + fold), pos2(body.right(), body.top() + fold)],
        Stroke::new(1.0, line),
    );
    if s >= 28.0 {
        for k in 0..3 {
            let y = body.top() + fold + s * 0.14 + k as f32 * s * 0.13;
            p.line_segment(
                [pos2(body.left() + s * 0.08, y), pos2(body.right() - s * 0.08, y)],
                Stroke::new(1.0, alpha(t.fg_dim, a / 2)),
            );
        }
    }
}

/// The little arrow of a link, at the bottom left.
fn link_mark(p: &Painter, rect: Rect, t: &Theme) {
    let s = rect.width();
    let r = (s * 0.17).max(4.0);
    let centre = rect.left_bottom() + vec2(r + 1.0, -r - 1.0);
    p.circle_filled(centre, r, c(t.bg));
    p.circle_stroke(centre, r, Stroke::new(1.0, c(t.fg_dim)));
    let d = r * 0.45;
    let stroke = Stroke::new(1.2, c(t.fg));
    p.line_segment([centre + vec2(-d, d), centre + vec2(d, -d)], stroke);
    p.line_segment([centre + vec2(d, -d), centre + vec2(-d * 0.2, -d)], stroke);
    p.line_segment([centre + vec2(d, -d), centre + vec2(d, d * 0.2)], stroke);
}

/// The drawings of the buttons: no font has to carry them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Back,
    Forward,
    Up,
    Reload,
    List,
    Grid,
}

pub fn glyph(p: &Painter, rect: Rect, g: Glyph, color: egui::Color32) {
    let m = rect.center();
    let r = rect.width().min(rect.height()) * 0.24;
    let s = Stroke::new(1.6, color);
    match g {
        Glyph::Back => {
            p.line_segment([m + vec2(-r * 0.2, -r), m + vec2(-r * 1.2, 0.0)], s);
            p.line_segment([m + vec2(-r * 1.2, 0.0), m + vec2(-r * 0.2, r)], s);
            p.line_segment([m + vec2(-r * 1.2, 0.0), m + vec2(r * 1.2, 0.0)], s);
        }
        Glyph::Forward => {
            p.line_segment([m + vec2(r * 0.2, -r), m + vec2(r * 1.2, 0.0)], s);
            p.line_segment([m + vec2(r * 1.2, 0.0), m + vec2(r * 0.2, r)], s);
            p.line_segment([m + vec2(r * 1.2, 0.0), m + vec2(-r * 1.2, 0.0)], s);
        }
        Glyph::Up => {
            p.line_segment([m + vec2(-r, -r * 0.2), m + vec2(0.0, -r * 1.2)], s);
            p.line_segment([m + vec2(0.0, -r * 1.2), m + vec2(r, -r * 0.2)], s);
            p.line_segment([m + vec2(0.0, -r * 1.2), m + vec2(0.0, r * 1.2)], s);
        }
        Glyph::Reload => {
            // Three quarters of a circle and an arrow head where it ends.
            let n = 20;
            let pts: Vec<egui::Pos2> = (0..=n)
                .map(|k| {
                    let a = std::f32::consts::TAU * (0.02 + 0.76 * k as f32 / n as f32);
                    m + vec2(a.cos(), a.sin()) * r * 1.15
                })
                .collect();
            let end = pts[0];
            p.add(Shape::line(pts, s));
            p.line_segment([end, end + vec2(-r * 0.75, -r * 0.15)], s);
            p.line_segment([end, end + vec2(r * 0.25, -r * 0.75)], s);
        }
        Glyph::List => {
            for k in -1..=1 {
                let y = k as f32 * r * 0.9;
                p.line_segment([m + vec2(-r * 1.2, y), m + vec2(r * 1.2, y)], s);
            }
        }
        Glyph::Grid => {
            let q = r * 0.95;
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let sq = Rect::from_center_size(m + vec2(dx * q * 0.68, dy * q * 0.68), vec2(q, q));
                p.rect_stroke(sq, 1, Stroke::new(1.4, color), egui::StrokeKind::Inside);
            }
        }
    }
}
