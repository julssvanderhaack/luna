//! A Luna theme turned into egui's colours.

use egui::{Color32, CornerRadius, Stroke};
use luna_core::{Rgb, Theme};

pub fn c(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.0, rgb.1, rgb.2)
}

pub fn alpha(rgb: Rgb, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, a)
}

pub const RADIUS: u8 = 6;

pub fn apply(ctx: &egui::Context, t: &Theme) {
    ctx.set_theme(if t.light { egui::Theme::Light } else { egui::Theme::Dark });
    let mut v = if t.light { egui::Visuals::light() } else { egui::Visuals::dark() };
    let radius = CornerRadius::same(RADIUS);
    v.override_text_color = Some(c(t.fg));
    v.panel_fill = c(t.bg_dark);
    v.window_fill = c(t.bg_light);
    v.window_stroke = Stroke::new(1.0, c(t.muted));
    v.extreme_bg_color = c(t.bg);
    v.faint_bg_color = alpha(t.bg_light, 60);
    v.hyperlink_color = c(t.accent);
    v.selection.bg_fill = alpha(t.accent, 90);
    v.selection.stroke = Stroke::new(1.0, c(t.fg));
    v.text_cursor.stroke = Stroke::new(2.0, c(t.accent));
    v.warn_fg_color = c(t.yellow);
    v.error_fg_color = c(t.red);
    v.window_corner_radius = radius;
    v.menu_corner_radius = radius;

    let hover = t.bg_light.mix(t.fg, if t.light { 0.06 } else { 0.10 });
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = c(t.bg_dark);
    w.noninteractive.weak_bg_fill = c(t.bg_dark);
    w.noninteractive.bg_stroke = Stroke::new(1.0, alpha(t.muted, 160));
    w.noninteractive.fg_stroke = Stroke::new(1.0, c(t.fg));
    w.inactive.bg_fill = c(t.bg_light);
    w.inactive.weak_bg_fill = c(t.bg_light);
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, c(t.fg));
    w.hovered.bg_fill = c(hover);
    w.hovered.weak_bg_fill = c(hover);
    w.hovered.bg_stroke = Stroke::new(1.0, c(t.muted));
    w.hovered.fg_stroke = Stroke::new(1.0, c(t.fg));
    w.active.bg_fill = c(t.accent);
    w.active.weak_bg_fill = c(t.accent);
    w.active.bg_stroke = Stroke::NONE;
    w.active.fg_stroke = Stroke::new(1.0, c(t.accent_text));
    w.open.bg_fill = c(hover);
    w.open.weak_bg_fill = c(hover);
    w.open.bg_stroke = Stroke::new(1.0, c(t.muted));
    w.open.fg_stroke = Stroke::new(1.0, c(t.fg));
    for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.corner_radius = radius;
    }
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(6.0, 4.0);
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
    });
}
