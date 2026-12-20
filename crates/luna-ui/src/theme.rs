//! Tema: tokens de color de Luna (THM-04, THM-06) a partir del aspecto de Windows
//! (WIN32-40: claro/oscuro, acento y contraste alto) o de uno de los temas de Cid
//! (`themes`), tamaños de letra y estilo de egui.

use crate::themes::Theme;
use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke};
use luna_core::Settings;
use luna_platform::SystemLook;
use std::cell::Cell;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub bg_dark: Color32,
    pub bg_light: Color32,
    pub fg: Color32,
    pub fg_dim: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub muted: Color32,
    pub red: Color32,
    pub orange: Color32,
    pub yellow: Color32,
    pub green: Color32,
    pub cyan: Color32,
    pub blue: Color32,
    pub magenta: Color32,
    /// El relleno de las carpetas de las tarjetas (THM-07).
    pub folder: Color32,
    /// La redondez de las esquinas (THM-26).
    pub r: u8,
    /// Los 16 colores ANSI del terminal (los del tema; sin tema, los de serie del terminal).
    pub ansi: Option<[Color32; 16]>,
}

fn hex(s: &str) -> Option<Color32> {
    let s = s.trim().strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

fn lin(v: u8) -> f32 {
    let v = v as f32 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Luminancia WCAG (THM-07).
pub fn luminance(c: Color32) -> f32 {
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

pub fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// Una carpeta que se distingue del fondo sin gritar (THM-07): del color de lo que sobresale o,
/// si apenas contrasta, lo justo más clara (en los temas claros, más oscura).
fn folder_fill(bg: Color32, raised: Color32, fg: Color32) -> Color32 {
    const ENOUGH: f32 = 1.4;
    let base = if (luminance(raised) - luminance(bg)).abs() > 0.004 { raised } else { mix(bg, fg, 0.08) };
    let far = if luminance(bg) > 0.179 { Color32::BLACK } else { Color32::WHITE };
    (0..=255).map(|i| mix(base, far, i as f32 / 255.0)).find(|c| contrast(*c, bg) >= ENOUGH).unwrap_or(far)
}

/// Texto sobre el acento: el del tema si se lee bien; si no, negro o blanco, el de más
/// contraste (FALLO-39).
pub fn ink_on(accent: Color32, preferred: Option<Color32>) -> Color32 {
    if let Some(p) = preferred.filter(|p| contrast(*p, accent) >= 3.0) {
        return p;
    }
    if contrast(Color32::BLACK, accent) >= contrast(Color32::WHITE, accent) { Color32::BLACK } else { Color32::WHITE }
}

impl Palette {
    /// La paleta del tema elegido o, sin tema (`None`), la del aspecto de Windows.
    pub fn new(look: SystemLook, s: &Settings, theme: Option<&Theme>) -> Palette {
        match theme {
            Some(t) => Palette::from_theme(t, s),
            None => Palette::system(look, s),
        }
    }

    /// Los tokens de Luna a partir de los de un tema de Cid: el fondo de las listas es su
    /// `surface`, el de la ventana su `bg` y el de lo que sobresale su `raised`.
    pub fn from_theme(t: &Theme, s: &Settings) -> Palette {
        let dark = !t.light;
        let custom = hex(&s.accent);
        let accent = custom.unwrap_or(t.accent);
        let accent_text = ink_on(accent, if custom.is_some() { None } else { Some(t.on_accent) });
        let r = s.corner_radius.clamp(0, 16) as u8;
        Palette {
            dark,
            bg: t.surface,
            bg_dark: t.bg,
            bg_light: t.raised,
            fg: t.fg,
            fg_dim: t.muted,
            accent,
            accent_text,
            muted: t.border,
            red: t.red,
            orange: t.vnc,
            yellow: t.warn,
            green: t.green,
            cyan: t.ssh,
            blue: t.blue,
            magenta: if t.light { t.ansi[5] } else { t.ansi[13] },
            folder: folder_fill(t.surface, t.raised, t.fg),
            r,
            ansi: Some(t.ansi),
        }
    }

    /// La del aspecto de Windows (WIN32-40).
    pub fn system(look: SystemLook, s: &Settings) -> Palette {
        let dark = match s.theme_mode {
            1 => true,
            2 => false,
            _ => look.dark,
        };
        let sys_accent = Color32::from_rgb(look.accent[0], look.accent[1], look.accent[2]);
        // En oscuro, Windows usa una variante clara del acento para que se lea.
        let mut accent = hex(&s.accent).unwrap_or(sys_accent);
        if hex(&s.accent).is_none() {
            let bgref = if dark { Color32::from_rgb(0x1c, 0x1c, 0x1c) } else { Color32::WHITE };
            let target = if dark { Color32::WHITE } else { Color32::BLACK };
            let mut t = 0.0;
            while contrast(accent, bgref) < 3.0 && t < 0.9 {
                t += 0.1;
                accent = mix(sys_accent, target, t);
            }
        }
        let (bg, bg_dark, bg_light, fg, fg_dim, muted) = if dark {
            (
                Color32::from_rgb(0x1c, 0x1c, 0x1c),
                Color32::from_rgb(0x20, 0x20, 0x20),
                Color32::from_rgb(0x2d, 0x2d, 0x2d),
                Color32::from_rgb(0xf3, 0xf3, 0xf3),
                Color32::from_rgb(0x9e, 0x9e, 0x9e),
                Color32::from_rgb(0x40, 0x40, 0x40),
            )
        } else {
            (
                Color32::from_rgb(0xff, 0xff, 0xff),
                Color32::from_rgb(0xf3, 0xf3, 0xf3),
                Color32::from_rgb(0xe8, 0xe8, 0xe8),
                Color32::from_rgb(0x1b, 0x1b, 0x1b),
                Color32::from_rgb(0x60, 0x60, 0x60),
                Color32::from_rgb(0xd0, 0xd0, 0xd0),
            )
        };
        let (bg, bg_dark, fg, muted) = if look.high_contrast && s.theme_mode == 0 {
            (Color32::BLACK, Color32::BLACK, Color32::WHITE, Color32::WHITE)
        } else {
            (bg, bg_dark, fg, muted)
        };
        // FALLO-39: el texto sobre el acento, el de más contraste.
        let accent_text = ink_on(accent, None);
        let r = s.corner_radius.clamp(0, 16) as u8;
        let (red, orange, yellow, green, cyan, blue, magenta) = if dark {
            (
                Color32::from_rgb(0xff, 0x6b, 0x6b),
                Color32::from_rgb(0xff, 0x9e, 0x64),
                Color32::from_rgb(0xe8, 0xc0, 0x5a),
                Color32::from_rgb(0x7c, 0xc6, 0x6a),
                Color32::from_rgb(0x6c, 0xcf, 0xf6),
                Color32::from_rgb(0x60, 0xa5, 0xfa),
                Color32::from_rgb(0xc0, 0x8c, 0xf5),
            )
        } else {
            (
                Color32::from_rgb(0xc4, 0x2b, 0x1c),
                Color32::from_rgb(0xca, 0x5a, 0x00),
                Color32::from_rgb(0x9d, 0x76, 0x00),
                Color32::from_rgb(0x10, 0x7c, 0x10),
                Color32::from_rgb(0x00, 0x78, 0x8a),
                Color32::from_rgb(0x00, 0x5f, 0xb8),
                Color32::from_rgb(0x88, 0x17, 0x98),
            )
        };
        Palette {
            dark,
            bg,
            bg_dark,
            bg_light,
            fg,
            fg_dim,
            accent,
            accent_text,
            muted,
            red,
            orange,
            yellow,
            green,
            cyan,
            blue,
            magenta,
            folder: folder_fill(bg, bg_light, fg),
            r,
            ansi: None,
        }
    }

    /// Color de cada etiqueta (TAG-01).
    pub fn tag(&self, n: u8) -> Color32 {
        match n {
            0 => self.red,
            1 => self.orange,
            2 => self.yellow,
            3 => self.green,
            4 => self.blue,
            5 => self.magenta,
            _ => self.fg_dim,
        }
    }

    /// Aplica el estilo a egui (THM-25, THM-27) y los tamaños de letra de los ajustes.
    pub fn apply(&self, ctx: &egui::Context, s: &Settings) {
        let p = *self;
        let ui_px = s.ui_font_size as f32;
        let mono_px = s.mono_font_size as f32;
        set_scales(ui_px / luna_core::settings::DEFAULT_UI_FONT as f32, mono_px / luna_core::settings::DEFAULT_MONO_FONT as f32);
        // Las vistas: su tamaño propio (en puntos tipográficos) o el de la interfaz.
        let view_px = if s.view_font_pt > 0.0 { s.view_font_pt as f32 * 4.0 / 3.0 } else { ui_px };
        ctx.all_styles_mut(move |st| {
            let v = &mut st.visuals;
            *v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
            v.override_text_color = Some(p.fg);
            v.panel_fill = p.bg_dark;
            v.extreme_bg_color = p.bg;
            v.faint_bg_color = alpha(p.bg_light, 60);
            // Los menús y las ayudas, como los paneles de Cid: del color de las listas, con un
            // borde fino y una sombra seca, sin difuminar.
            v.window_fill = p.bg;
            v.window_stroke = Stroke::new(1.0, p.muted);
            v.window_corner_radius = CornerRadius::same(p.r);
            v.menu_corner_radius = CornerRadius::same(p.r);
            let shadow = egui::Shadow { offset: [0, 3], blur: 0, spread: 2, color: alpha(Color32::BLACK, if p.dark { 64 } else { 26 }) };
            v.window_shadow = shadow;
            v.popup_shadow = shadow;
            v.selection.bg_fill = alpha(p.accent, 89);
            v.selection.stroke = Stroke::new(1.0, p.fg);
            v.text_cursor.stroke = Stroke::new(2.0, p.accent);
            v.hyperlink_color = p.accent;
            v.weak_text_color = Some(p.fg_dim);
            let rs = CornerRadius::same(p.r.min(4));
            for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
                w.corner_radius = rs;
                w.fg_stroke.color = p.fg;
            }
            v.widgets.noninteractive.bg_fill = p.bg_dark;
            v.widgets.noninteractive.weak_bg_fill = p.bg_dark;
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.muted);
            v.widgets.inactive.bg_fill = p.bg_light;
            v.widgets.inactive.weak_bg_fill = p.bg_light;
            v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.muted);
            let hover = mix(p.bg_light, p.muted, 0.6);
            v.widgets.hovered.bg_fill = hover;
            v.widgets.hovered.weak_bg_fill = hover;
            v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.muted);
            v.widgets.active.bg_fill = alpha(p.accent, 90);
            v.widgets.active.weak_bg_fill = alpha(p.accent, 90);
            v.widgets.open.bg_fill = hover;
            v.widgets.open.weak_bg_fill = hover;
            st.spacing.item_spacing = egui::vec2(6.0, 4.0);
            st.spacing.button_padding = egui::vec2(8.0, 4.0);
            // Con el punto del borde, los 6 de margen de los menús de Cid.
            st.spacing.menu_margin = egui::Margin::same(5);
            // Las barras de desplazamiento, separadas del borde: ahí se estira la ventana.
            st.spacing.scroll.bar_width = 8.0;
            st.spacing.scroll.bar_outer_margin = crate::frame::RESIZE_EDGE;
            st.spacing.scroll.floating = true;
            st.interaction.selectable_labels = false;
            st.text_styles.insert(egui::TextStyle::Body, FontId::proportional(view_px));
            st.text_styles.insert(egui::TextStyle::Button, FontId::proportional(ui_px));
            st.text_styles.insert(egui::TextStyle::Small, FontId::proportional(ui_px - 2.0));
            st.text_styles.insert(egui::TextStyle::Heading, FontId::new(ui_px + 6.0, FontFamily::Name("bold".into())));
            st.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(mono_px));
        });
    }
}

thread_local! {
    /// Escala de la letra de la interfaz y de la monoespaciada respecto a la de serie (los
    /// tamaños que se escriben en el código son los de 14 y 13 puntos). Es de cada hilo:
    /// solo pinta el de la ventana.
    static SCALES: Cell<(f32, f32)> = const { Cell::new((1.0, 1.0)) };
}

pub fn set_scales(ui: f32, mono: f32) {
    let ok = |v: f32| if v.is_finite() && v > 0.0 { v } else { 1.0 };
    SCALES.set((ok(ui), ok(mono)));
}

pub fn ui_scale() -> f32 {
    SCALES.get().0
}

pub fn mono_scale() -> f32 {
    SCALES.get().1
}

/// Letra monoespaciada (terminal, números de línea…), escalada con su ajuste; a medio punto:
/// tamaños estables para la caché de glifos.
pub fn mono_font(size: f32) -> FontId {
    FontId::monospace((size * mono_scale() * 2.0).round() / 2.0)
}
