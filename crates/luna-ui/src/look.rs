//! A Luna theme turned into egui's colours (THM-25 to THM-27).

use egui::{Color32, CornerRadius, Stroke};
use luna_core::{Rgb, Theme};

pub fn c(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.0, rgb.1, rgb.2)
}

pub fn alpha(rgb: Rgb, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, a)
}

static CORNER: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(6);

/// THM-26: R, for fields and bars: `look/cornerRadius`, from 0 to 16.
pub fn radius() -> u8 {
    CORNER.load(std::sync::atomic::Ordering::Relaxed)
}

/// THM-26: RS = min(R, 4), for small things (buttons, rows, entries of a
/// menu), so that they do not end up as pills.
pub fn radius_small() -> u8 {
    radius().min(4)
}

/// Takes `look/cornerRadius`; [`apply`] must follow for the toolkit's own
/// controls to have it.
pub fn set_radius(value: i64) {
    CORNER.store(value.clamp(0, 16) as u8, std::sync::atomic::Ordering::Relaxed);
}

/// What is under the pointer: the button colour, a little lighter.
pub fn hover(t: &Theme) -> Color32 {
    c(t.bg_light.mix(t.fg, if t.light { 0.06 } else { 0.10 }))
}

/// A pressed or checked button, a chosen menu entry.
pub fn selection(t: &Theme) -> Color32 {
    c(t.bg_light.mix(t.accent, 0.30))
}

pub fn apply(ctx: &egui::Context, t: &Theme) {
    ctx.set_theme(if t.light { egui::Theme::Light } else { egui::Theme::Dark });
    let mut v = if t.light { egui::Visuals::light() } else { egui::Visuals::dark() };
    let radius = CornerRadius::same(radius_small());
    v.override_text_color = Some(c(t.fg));
    v.panel_fill = c(t.bg_dark);
    v.window_fill = c(t.bg_light);
    v.window_stroke = Stroke::new(1.0, c(t.muted));
    v.extreme_bg_color = c(t.bg);
    v.faint_bg_color = alpha(t.bg_light, 60);
    v.hyperlink_color = c(t.accent);
    v.selection.bg_fill = selection(t);
    v.selection.stroke = Stroke::new(1.0, c(t.fg));
    v.text_cursor.stroke = Stroke::new(1.5, c(t.fg));
    v.warn_fg_color = c(t.yellow);
    v.error_fg_color = c(t.red);
    v.window_corner_radius = CornerRadius::same(self::radius());
    v.menu_corner_radius = CornerRadius::ZERO;
    v.popup_shadow = egui::Shadow::NONE;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = c(t.bg_dark);
    w.noninteractive.weak_bg_fill = c(t.bg_dark);
    w.noninteractive.bg_stroke = Stroke::new(1.0, c(t.muted));
    w.noninteractive.fg_stroke = Stroke::new(1.0, c(t.fg));
    w.inactive.bg_fill = c(t.bg_light);
    w.inactive.weak_bg_fill = c(t.bg_light);
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, c(t.fg));
    w.hovered.bg_fill = hover(t);
    w.hovered.weak_bg_fill = hover(t);
    w.hovered.bg_stroke = Stroke::NONE;
    w.hovered.fg_stroke = Stroke::new(1.0, c(t.fg));
    w.active.bg_fill = selection(t);
    w.active.weak_bg_fill = selection(t);
    w.active.bg_stroke = Stroke::NONE;
    w.active.fg_stroke = Stroke::new(1.0, c(t.fg));
    w.open.bg_fill = selection(t);
    w.open.weak_bg_fill = selection(t);
    w.open.bg_stroke = Stroke::NONE;
    w.open.fg_stroke = Stroke::new(1.0, c(t.fg));
    for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.corner_radius = radius;
    }
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(6.0, 4.0);
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
        s.spacing.menu_margin = egui::Margin::same(4);
        // THM-27: thin bars with no arrows.
        s.spacing.scroll.bar_width = 6.0;
        s.spacing.scroll.floating = true;
        for (style, size) in [
            (egui::TextStyle::Body, 12.0),
            (egui::TextStyle::Button, 12.0),
            (egui::TextStyle::Small, 10.0),
            (egui::TextStyle::Heading, 18.0),
        ] {
            s.text_styles.insert(style, egui::FontId::proportional(size));
        }
        s.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(11.5));
    });
}
