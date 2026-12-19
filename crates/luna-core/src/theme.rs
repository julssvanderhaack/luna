//! Colour themes. A theme is the set of colours Luna paints with (the roles
//! of src/theme.h in the C++ version). They come from four places:
//!
//! - the live Omarchy theme (`colors.toml`), as Luna has always done;
//! - Julio's own themes and the terminal palettes he ships with Cid;
//! - well-known open themes (Catppuccin, Nord, Tokyo Night, Gruvbox…);
//! - any theme folder installed for Omarchy.

use crate::themes_base16::BASE16;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);
    pub const WHITE: Rgb = Rgb(255, 255, 255);

    pub const fn hex(v: u32) -> Rgb {
        Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    /// «#rrggbb» or «rrggbb».
    pub fn parse(s: &str) -> Option<Rgb> {
        let h = s.trim().trim_start_matches('#');
        if h.len() != 6 || !h.is_ascii() {
            return None;
        }
        u32::from_str_radix(h, 16).ok().map(Rgb::hex)
    }

    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    /// `self + (to - self) * amount`, per channel.
    pub fn mix(self, to: Rgb, amount: f32) -> Rgb {
        let ch = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount + 0.5) as u8;
        Rgb(ch(self.0, to.0), ch(self.1, to.1), ch(self.2, to.2))
    }

    /// Relative luminance (WCAG 2), 0 to 1.
    pub fn luminance(self) -> f32 {
        let lin = |c: u8| {
            let c = c as f32 / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.0) + 0.7152 * lin(self.1) + 0.0722 * lin(self.2)
    }

    /// Contrast ratio (WCAG 2), 1 to 21.
    pub fn contrast(self, other: Rgb) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// The desktop's own theme, followed live.
    System,
    /// Julio's own: Indra (light and dark) and CWP.
    Julio,
    /// Well-known open themes.
    Open,
    /// Themes made for Omarchy: the palettes Cid ships, and any theme folder
    /// installed on this machine.
    Omarchy,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    pub family: Family,
    pub light: bool,
    /// Views and text fields.
    pub bg: Rgb,
    /// Window and sidebar.
    pub bg_dark: Rgb,
    /// Buttons, menus, tabs.
    pub bg_light: Rgb,
    pub fg: Rgb,
    /// Secondary text and hidden files.
    pub fg_dim: Rgb,
    pub accent: Rgb,
    /// Text on top of the accent: whichever of `bg` and `fg` reads better (FALLO-39).
    pub accent_text: Rgb,
    /// Borders and scrollbar handles.
    pub muted: Rgb,
    pub red: Rgb,
    pub yellow: Rgb,
    pub green: Rgb,
    pub cyan: Rgb,
    pub blue: Rgb,
    pub magenta: Rgb,
    pub orange: Rgb,
    /// TER-22: the terminal's 16 colours. As Luna 1.5.1: the eight of the
    /// theme, then muted, the same six and the text again; an Omarchy
    /// theme's `bright_*` colours and its `ghostty.conf` palette win.
    pub ansi: [Rgb; 16],
}

/// The name of the theme that follows the desktop.
pub const SYSTEM: &str = "Sistema";

struct Parts {
    light: bool,
    bg: Rgb,
    bg_dark: Rgb,
    bg_light: Rgb,
    fg: Rgb,
    fg_dim: Rgb,
    accent: Rgb,
    muted: Rgb,
    colors: [Rgb; 7], // red yellow green cyan blue magenta orange
}

fn build(name: &str, family: Family, p: Parts) -> Theme {
    let [red, yellow, green, cyan, blue, magenta, orange] = p.colors;
    // Two colours are adjusted when a palette leaves them unreadable: the dim
    // text is brought towards the text, and the text on the accent falls back
    // to black or white.
    let mut fg_dim = p.fg_dim;
    for _ in 0..8 {
        if fg_dim.contrast(p.bg) >= 3.0 {
            break;
        }
        fg_dim = fg_dim.mix(p.fg, 0.2);
    }
    let on = |c: Rgb| c.contrast(p.accent);
    let mut accent_text = if on(p.bg) >= on(p.fg) { p.bg } else { p.fg };
    if on(accent_text) < 3.0 {
        accent_text = if on(Rgb::BLACK) >= on(Rgb::WHITE) { Rgb::BLACK } else { Rgb::WHITE };
    }
    let base = [p.bg_dark, red, green, yellow, blue, magenta, cyan, p.fg];
    let mut ansi = [Rgb::BLACK; 16];
    for (i, rgb) in base.iter().enumerate() {
        ansi[i] = *rgb;
        ansi[i + 8] = *rgb;
    }
    ansi[8] = p.muted;
    Theme {
        ansi,
        name: name.to_string(),
        family,
        light: p.light,
        bg: p.bg,
        bg_dark: p.bg_dark,
        bg_light: p.bg_light,
        fg: p.fg,
        fg_dim,
        accent: p.accent,
        accent_text,
        muted: p.muted,
        red,
        yellow,
        green,
        cyan,
        blue,
        magenta,
        orange,
    }
}

/// How far the window is darkened from the view's background.
fn deeper(bg: Rgb, light: bool) -> Rgb {
    bg.mix(Rgb::BLACK, if light { 0.06 } else { 0.30 })
}

/// From Cid's tokens: bg surface raised border fg muted accent ssh vnc green
/// warn red blue onAccent. Cid has no magenta: it is given apart.
fn tokens(name: &str, family: Family, light: bool, t: [u32; 14], magenta: u32) -> Theme {
    let c = t.map(Rgb::hex);
    build(
        name,
        family,
        Parts {
            light,
            bg: c[1],
            bg_dark: c[0],
            bg_light: c[2],
            fg: c[4],
            fg_dim: c[5],
            accent: c[6],
            muted: c[3],
            colors: [c[11], c[10], c[9], c[7], c[12], Rgb::hex(magenta), c[8]],
        },
    )
}

/// From a terminal palette: background, text, accent and the 16 ANSI colours.
fn seed(name: &str, family: Family, light: bool, bg: Rgb, fg: Rgb, accent: Rgb, a: [Rgb; 16]) -> Theme {
    build(
        name,
        family,
        Parts {
            light,
            bg,
            bg_dark: deeper(bg, light),
            bg_light: bg.mix(fg, 0.08),
            fg,
            fg_dim: fg.mix(bg, 0.38),
            accent,
            muted: bg.mix(fg, 0.22),
            colors: [a[1], a[3], a[2], a[6], a[4], a[5], a[1].mix(a[3], 0.5)],
        },
    )
}

/// From a base16 scheme (tinted-theming).
fn base16(name: &str, light: bool, accent: usize, text: usize, b: [u32; 16]) -> Theme {
    let c = b.map(Rgb::hex);
    build(
        name,
        Family::Open,
        Parts {
            light,
            bg: c[0],
            bg_dark: deeper(c[0], light),
            bg_light: c[1],
            fg: c[text],
            fg_dim: c[4],
            accent: c[accent],
            muted: c[2],
            colors: [c[0x8], c[0xA], c[0xB], c[0xC], c[0xD], c[0xE], c[0x9]],
        },
    )
}

/// The themes that come with Luna, in the order they are offered.
#[rustfmt::skip]
pub fn builtin() -> Vec<Theme> {
    use Family::{Julio, Open};
    let mut v = vec![
        tokens("Tokyo Night", Open, false, [0x16161e, 0x1a1b26, 0x24283b, 0x3b4261, 0xc0caf5, 0x9aa5ce, 0x7aa2f7, 0x73daca, 0xff9e64, 0x9ece6a, 0xe0af68, 0xf7768e, 0x7aa2f7, 0x16161e], 0xbb9af7),
        tokens("Catppuccin Mocha", Open, false, [0x11111b, 0x1e1e2e, 0x313244, 0x45475a, 0xcdd6f4, 0xa6adc8, 0xcba6f7, 0x94e2d5, 0xfab387, 0xa6e3a1, 0xf9e2af, 0xf38ba8, 0x89b4fa, 0x11111b], 0xcba6f7),
        tokens("Catppuccin Latte", Open, true, [0xdce0e8, 0xeff1f5, 0xe6e9ef, 0xbcc0cc, 0x4c4f69, 0x5c5f77, 0x8839ef, 0x137a7f, 0xc94f0a, 0x2f7d1f, 0xa86a10, 0xd20f39, 0x1e66f5, 0xeff1f5], 0x8839ef),
        tokens("Gruvbox", Open, false, [0x1d2021, 0x282828, 0x3c3836, 0x504945, 0xebdbb2, 0xbdae93, 0xfabd2f, 0x8ec07c, 0xfe8019, 0xb8bb26, 0xfabd2f, 0xfb4934, 0x83a598, 0x1d2021], 0xd3869b),
        tokens("Nord", Open, false, [0x242933, 0x2e3440, 0x3b4252, 0x4c566a, 0xeceff4, 0xc0c8d6, 0x88c0d0, 0x8fbcbb, 0xd08770, 0xa3be8c, 0xebcb8b, 0xbf616a, 0x81a1c1, 0x242933], 0xb48ead),
        tokens("Everforest", Open, false, [0x232a2e, 0x2d353b, 0x3d484d, 0x4f5b58, 0xd3c6aa, 0xa7b0a5, 0xa7c080, 0x83c092, 0xe69875, 0xa7c080, 0xdbbc7f, 0xe67e80, 0x7fbbb3, 0x232a2e], 0xd699b6),
        tokens("Matte Black", Open, false, [0x0a0a0a, 0x121212, 0x1e1e1e, 0x333333, 0xeaeaea, 0xa0a0a0, 0xd6d6d6, 0x8fb8a8, 0xe0a043, 0x8fbf7f, 0xe0b050, 0xe06c6c, 0x8fa8c8, 0x0a0a0a], 0xb89fc8),
        // Indra's brand, light and dark; and CWP, an air traffic control position.
        tokens("Indra Claro", Julio, true, [0xe3e2da, 0xffffff, 0xf1f0eb, 0xcfcdc3, 0x00475d, 0x6e7073, 0x6b6959, 0x00798c, 0xb5602a, 0x2e7d32, 0x9a6700, 0xb3261e, 0x00639a, 0xffffff], 0x7b3f8c),
        tokens("Indra Oscuro", Julio, false, [0x00242f, 0x00161e, 0x073140, 0x164756, 0xe3e2da, 0x93a5a9, 0xb3b09b, 0x5fc9d3, 0xf4a261, 0x8bc48a, 0xe9c46a, 0xf07167, 0x6cb4ee, 0x00161e], 0xc39bd3),
        tokens("CWP", Julio, false, [0x222222, 0x181a1c, 0x2c3134, 0x3a4549, 0x8ab0b9, 0x5e7f87, 0x45e6f0, 0x3dc0ca, 0xe3ea2c, 0x1db31d, 0xff9a1a, 0xdc2222, 0x3a7ee6, 0x181a1c], 0xc58af0),
    ];
    v.extend(BASE16.iter().map(|&(name, light, accent, text, b)| base16(name, light, accent, text, b)));
    v.extend(SEEDS.iter().map(|&(name, family, light, bg, fg, accent, ansi)| {
        seed(name, family, light, Rgb::hex(bg), Rgb::hex(fg), Rgb::hex(accent), ansi.map(Rgb::hex))
    }));
    v
}

/// name, family, light, background, text, accent and the 16 ANSI colours.
type Seed = (&'static str, Family, bool, u32, u32, u32, [u32; 16]);

const M: Family = Family::Omarchy;
const O: Family = Family::Open;

/// Terminal palettes, as in Cid's src/theme.rs: a few well-known ones and
/// the ones made for Omarchy.
#[rustfmt::skip]
const SEEDS: &[Seed] = &[
    ("Kanagawa", O, false, 0x1f1f28, 0xdcd7ba, 0x7e9cd8,
     [0x090618, 0xc34043, 0x76946a, 0xc0a36e, 0x7e9cd8, 0x957fb8, 0x6a9589, 0xc8c093, 0x727169, 0xe82424, 0x98bb6c, 0xe6c384, 0x7fb4ca, 0x938aa9, 0x7aa89f, 0xdcd7ba]),
    ("Rosé Pine Dawn", O, true, 0xfaf4ed, 0x575279, 0x56949f,
     [0xf2e9e1, 0xb4637a, 0x286983, 0xea9d34, 0x56949f, 0x907aa9, 0xd7827e, 0x575279, 0x9893a5, 0xb4637a, 0x286983, 0xea9d34, 0x56949f, 0x907aa9, 0xd7827e, 0x575279]),
    ("Flexoki Light", O, true, 0xfffcf0, 0x100f0f, 0x205ea6,
     [0xdad8ce, 0xd14d41, 0x879a39, 0xd0a215, 0x205ea6, 0xce5d97, 0x3aa99f, 0xb7b5ac, 0x100f0f, 0xd14d41, 0x879a39, 0xd0a215, 0x4385be, 0xce5d97, 0x3aa99f, 0xcecdc3]),
    ("Cobalt2", O, false, 0x193549, 0xffffff, 0xffc600,
     [0x000000, 0xff628c, 0x3ad900, 0xffc600, 0x0088ff, 0xfb94ff, 0x80fcff, 0xffffff, 0x0050a4, 0xff628c, 0x3ad900, 0xffc600, 0x0088ff, 0xfb94ff, 0x80fcff, 0xffffff]),
    ("Osaka Jade", O, false, 0x111c18, 0xc1c497, 0x509475,
     [0x23372b, 0xff5345, 0x549e6a, 0xc9a43a, 0x5b8fb5, 0xd2689c, 0x2dd5b7, 0xf6f5dd, 0x53685b, 0xdb9f9c, 0x63b07a, 0xe5c736, 0x8cb4d6, 0xe08ab4, 0x8cd3cb, 0x9eebb3]),
    ("Ristretto", O, false, 0x2c2525, 0xe6d9db, 0xf38d70,
     [0x72696a, 0xfd6883, 0xadda78, 0xf9cc6c, 0xf38d70, 0xa8a9eb, 0x85dacc, 0xe6d9db, 0x948a8b, 0xff8297, 0xc8e292, 0xfcd675, 0xf8a788, 0xbebffd, 0x9bf1e1, 0xf1e5e7]),
    ("Amber Console", M, false, 0x100600, 0xff6b08, 0xffa86d,
     [0x1b0c02, 0xff3b1f, 0xa8c44a, 0xffc23d, 0x6f9fd8, 0xe070a0, 0x5fc4b0, 0xffa86d, 0xdd5800, 0xff6a4d, 0xc4dc6a, 0xffd876, 0x9dbde6, 0xf09cc0, 0x8edccb, 0xffa86d]),
    ("Amberbyte", M, false, 0x1b1112, 0xf2e8e8, 0xe87f7f,
     [0x1a0e0e, 0xd9585a, 0x9fbf7f, 0xe6b36e, 0x8a9fd9, 0xd17fb5, 0x7fbfbf, 0xf2e8e8, 0x7a5f5f, 0xe87f7f, 0xb8d49a, 0xf2c98e, 0xa9b9ea, 0xe3a0cc, 0x9fd6d4, 0xfff1f1]),
    ("Beirut", M, false, 0x171118, 0xf0e5d3, 0xe8a63f,
     [0x3e3141, 0xd9744e, 0xa3af62, 0xe8a63f, 0x92a0b9, 0xcd87a2, 0x88ada2, 0xcbbfab, 0x6d6478, 0xe88a63, 0xb5c077, 0xf2b855, 0xa5b3ca, 0xdc9bb4, 0x9cbfb4, 0xfff8ea]),
    ("Commit", M, false, 0x0b0f14, 0x7cffb2, 0x5af78e,
     [0x1b2635, 0xff5c57, 0x5af78e, 0xf3f99d, 0x57c7ff, 0xff6ac1, 0x9aedfe, 0xa9ffcd, 0x5c739b, 0xff8a85, 0x8dffb4, 0xfaffc8, 0x8fdbff, 0xff9bd6, 0xc4f5ff, 0xf1f1f0]),
    ("dotrb", M, false, 0x121212, 0xf5f5f5, 0xb14242,
     [0x121212, 0xd65a4a, 0x8fae6a, 0xf0be66, 0x5a7fb0, 0xb07aa1, 0x5fa8a8, 0xd5d5d5, 0x949494, 0xe07a6a, 0xa8c486, 0xf0be66, 0x7899c4, 0xc896b9, 0x82c0c0, 0xd5d5d5]),
    ("Ethereal", M, false, 0x060b1e, 0xffcead, 0x7d82d9,
     [0x3c486d, 0xed5b5a, 0x92a593, 0xe9bb4f, 0x7d82d9, 0xc89dc1, 0xa3bfd1, 0xf99957, 0x6d7db6, 0xfaaaa9, 0xc4cfc4, 0xf7dc9c, 0xc2c4f0, 0xead7e7, 0xdfeaf0, 0xffcead]),
    ("Hackerman", M, false, 0x0b0c16, 0xddf7ff, 0x82fb9c,
     [0x3e4058, 0xff5c7a, 0x4fe88f, 0xe8e26a, 0x829dd4, 0xc78bf2, 0x7cf8f7, 0x85e1fb, 0x6a6e95, 0xff8599, 0x9cf7c2, 0xf2ee9c, 0xc4d2ed, 0xdbb3fa, 0xd1fffe, 0xddf7ff]),
    ("Harbor", M, true, 0xdfe4c4, 0x1c2d28, 0x5e81ac,
     [0xdfe4c4, 0xb14752, 0x556753, 0xdc8164, 0x4c6c94, 0x8a5b81, 0x3d727d, 0x384f54, 0x7d8794, 0xb14752, 0x556753, 0xdc8164, 0x4c6c94, 0x8a5b81, 0x3d727d, 0x1c2d28]),
    ("Ingolstadt 1792", M, false, 0x1c1226, 0xcbbfe8, 0xa78bfa,
     [0x1c1226, 0xff6b7f, 0xa0dc7e, 0xf0b45e, 0x86a6f6, 0xc39cf2, 0x76d0ec, 0xcbbfe8, 0x584a7c, 0xff8b9b, 0xbcef9c, 0xffc97a, 0xa3bcff, 0xd6b6ff, 0x9be4f7, 0xebe4fa]),
    ("Living Ink", M, true, 0xeee8da, 0x161715, 0xb43e32,
     [0xd3c9b8, 0xb43e32, 0x5f7d54, 0xa67d24, 0x526f8b, 0x7f5a75, 0x4e807a, 0x3d3e39, 0x77766f, 0xcb5548, 0x76936b, 0xbb9137, 0x6a87a2, 0x96708b, 0x669892, 0x050605]),
    ("Lumon", M, false, 0x16242d, 0xd6e2ee, 0x8bc9eb,
     [0x1b2d40, 0xd9707a, 0x7fc4a0, 0xd9c27a, 0x6fb8e3, 0xa99be0, 0x6fd0d6, 0xd6e2ee, 0x304860, 0xe8939b, 0xa3d9bc, 0xe8d6a0, 0x9ccfee, 0xc4b9ee, 0xa0e2e6, 0xffffff]),
    ("Miasma", M, false, 0x222222, 0xc2c2b0, 0x78824b,
     [0x000000, 0xa65d4b, 0x5f875f, 0xc9a554, 0x6f8794, 0xa06a7e, 0x7a9a86, 0xd7c483, 0x666666, 0xbf7360, 0x76a076, 0xd7b96a, 0x8aa0ab, 0xb8879a, 0x95b3a0, 0xd7c483]),
    ("Munch Solen Light", M, true, 0xf7eed7, 0x1a1e32, 0xc44838,
     [0xf7eed7, 0xb84838, 0x5e7241, 0x7a6e3a, 0x4f5a72, 0x795669, 0x5e6778, 0x1a1e32, 0x7c6c5b, 0xc44838, 0x6a8144, 0x94843c, 0x6a7a92, 0x795669, 0x6f798a, 0x0e101c]),
    ("Neon Dusk", M, false, 0x16122a, 0xcfc7e8, 0xe85faf,
     [0x38265c, 0xf2596c, 0x4be09a, 0xeec06a, 0x7b8ff2, 0xc77df5, 0x5cc8f5, 0xb3a9d2, 0x7c719c, 0xff7c88, 0x7df0bd, 0xffd894, 0x9dabff, 0xdca5ff, 0x8adcf7, 0xf0eaff]),
    ("Reds Not Dead", M, false, 0x000000, 0xf60101, 0xf60101,
     [0x4d0000, 0xf60101, 0x8fce5c, 0xffb02e, 0x6f8dff, 0xff4fa3, 0x45cfd6, 0xf60101, 0x800000, 0xff4a3d, 0xb0e08a, 0xffcb66, 0x9db2ff, 0xff85c0, 0x86e3e8, 0xffffff]),
    ("Retro 82", M, false, 0x05182e, 0xf6dcac, 0xfaa968,
     [0x303442, 0xf85525, 0x7fb069, 0xe8b04a, 0x5d8fd6, 0xc76a9e, 0x2aa1ad, 0xa7c9c6, 0x134e5a, 0xff7a50, 0x9cc786, 0xf6cc72, 0x85abe6, 0xdb8fb8, 0x8cbfb8, 0xf6dcac]),
    ("Roadster", M, false, 0x121214, 0xf4f1ec, 0xd4b56e,
     [0x3a2428, 0xff3340, 0x7dbe8a, 0xe7c48a, 0x7f97b8, 0xd08aa0, 0x8ec8c6, 0xe4e0da, 0x9c9894, 0xff5a63, 0x9ad4a4, 0xf3d7a4, 0xa3b8d4, 0xe4b0c0, 0xb4e4e2, 0xfbfbfb]),
    ("Sadame", M, false, 0x181a2f, 0xe6dac6, 0xe8798f,
     [0x2f3263, 0xe5566f, 0xa8c48c, 0xeab56c, 0x8496ec, 0xd683d6, 0x7fc0c8, 0xefe4d1, 0x8e89ad, 0xf27a8d, 0xc0dba5, 0xf6d08f, 0xa6b4f6, 0xeaa3e6, 0xa2d8de, 0xfbefdc]),
    ("TempleOS", M, true, 0xffffff, 0x0000aa, 0x0000aa,
     [0xe4e4e4, 0xaa0000, 0x00aa00, 0xaa5500, 0x0000aa, 0xaa00aa, 0x00aaaa, 0x000000, 0x555555, 0xff5555, 0x55ff55, 0xffff55, 0x5555ff, 0xff55ff, 0x55ffff, 0x000000]),
    ("Vantablack", M, false, 0x000000, 0xffffff, 0x8d8d8d,
     [0x404040, 0xd07a7a, 0x8cc08c, 0xd0bf7a, 0x7f9bd0, 0xc28ac2, 0x7fc0c0, 0xececec, 0x5c5c5c, 0xe09a9a, 0xaad4aa, 0xe0d49a, 0xa0b6e0, 0xd6a8d6, 0xa0d6d6, 0xffffff]),
    ("White", M, true, 0xffffff, 0x000000, 0x6e6e6e,
     [0xc0c0c0, 0xa03434, 0x2f7a34, 0x8a6512, 0x2f55a0, 0x86358a, 0x1f7878, 0x000000, 0xc0c0c0, 0xb84a4a, 0x418f46, 0xa07a20, 0x456bb5, 0x9c4aa0, 0x318d8d, 0x000000]),
];

/// `key = "value"` lines of a colors.toml: flat, sections ignored, the last
/// one wins (as src/theme.cpp reads it).
fn flat_toml(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((key, rest)) = line.split_once('=') else { continue };
        let key = key.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphabetic() || c == '_') {
            continue;
        }
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix('"') else { continue };
        let Some(end) = rest.find('"') else { continue };
        out.push((key.to_string(), rest[..end].to_string()));
    }
    out
}

/// A theme from the text of an Omarchy `colors.toml`. `light` is what the
/// folder says (a `light.mode` file); without it, a light background decides.
pub fn from_colors_toml(name: &str, family: Family, text: &str, light_file: bool) -> Option<Theme> {
    let pairs = flat_toml(text);
    let get = |k: &str| pairs.iter().rev().find(|(key, _)| key == k).and_then(|(_, v)| Rgb::parse(v));
    let bg = get("background")?;
    let fg = get("foreground")?;
    let light = light_file || pairs.iter().any(|(k, v)| k == "mode" && v == "light") || bg.luminance() > 0.5;
    let red = get("red").unwrap_or(Rgb::hex(0xf7768e));
    let yellow = get("yellow").unwrap_or(Rgb::hex(0xe0af68));
    let blue = get("blue").unwrap_or(Rgb::hex(0x7aa2f7));
    let bg_light = get("lighter_background").unwrap_or(bg.mix(fg, 0.08));
    let mut theme = build(
        name,
        family,
        Parts {
            light,
            bg,
            bg_dark: get("dark_background").unwrap_or(deeper(bg, light)),
            bg_light,
            fg,
            fg_dim: get("dark_foreground").unwrap_or(fg.mix(bg, 0.38)),
            accent: get("accent").unwrap_or(blue),
            muted: get("muted").unwrap_or(bg.mix(fg, 0.22)),
            colors: [
                red,
                yellow,
                get("green").unwrap_or(Rgb::hex(0x9ece6a)),
                get("cyan").unwrap_or(blue),
                blue,
                get("magenta").unwrap_or(blue),
                get("orange").unwrap_or(red.mix(yellow, 0.5)),
            ],
        },
    );
    // TER-22: the bright ones, where the file has them.
    let bright = [
        "bright_red",
        "bright_green",
        "bright_yellow",
        "bright_blue",
        "bright_magenta",
        "bright_cyan",
        "bright_foreground",
    ];
    for (k, key) in bright.iter().enumerate() {
        if let Some(rgb) = get(key) {
            theme.ansi[9 + k] = rgb;
        }
    }
    Some(theme)
}

/// TER-22: `palette = N=#rrggbb` lines of a ghostty.conf, for N under 16.
pub fn ghostty_palette(text: &str) -> Vec<(usize, Rgb)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        if key.trim() != "palette" {
            continue;
        }
        let Some((n, colour)) = value.split_once('=') else { continue };
        let (Ok(n), Some(rgb)) = (n.trim().parse::<usize>(), Rgb::parse(colour.trim())) else {
            continue;
        };
        if n < 16 && colour.trim().len() == 7 {
            out.push((n, rgb));
        }
    }
    out
}

/// Where Omarchy keeps the theme in use: the first that exists wins.
pub fn system_theme_files(home: &Path) -> [PathBuf; 2] {
    [
        home.join(".local/state/omarchy/current/theme/colors.toml"),
        home.join(".config/omarchy/current/theme/colors.toml"),
    ]
}

/// The desktop's theme, if this is Omarchy.
pub fn system(home: &Path) -> Option<Theme> {
    system_theme_files(home)
        .iter()
        .find_map(|f| {
            let text = std::fs::read_to_string(f).ok()?;
            let light = f.with_file_name("light.mode").exists();
            from_colors_toml(SYSTEM, Family::System, &text, light)
        })
        .map(|mut theme| {
            // TER-22: the terminal's palette Omarchy ships for ghostty, the
            // first of the two folders that has one.
            let ghostty = system_theme_files(home)
                .iter()
                .find_map(|f| std::fs::read_to_string(f.with_file_name("ghostty.conf")).ok());
            for (n, rgb) in ghostty.as_deref().map(ghostty_palette).unwrap_or_default() {
                theme.ansi[n] = rgb;
            }
            theme
        })
}

/// THM-12: the folder to watch for a change of the desktop's theme.
pub fn system_watch_folder(home: &Path) -> Option<PathBuf> {
    system_theme_files(home)
        .iter()
        .filter_map(|f| Some(f.parent()?.parent()?.to_path_buf()))
        .find(|d| d.is_dir())
}

/// THM-14: what tells one state of the desktop's theme from another: the
/// name in `theme.name` and when `colors.toml` was written. Omarchy touches
/// the same folder to change the wallpaper, and that must reload nothing.
pub fn system_fingerprint(home: &Path) -> String {
    let Some(colors) = system_theme_files(home).into_iter().find(|f| f.exists()) else {
        return String::new();
    };
    let name = colors
        .parent()
        .and_then(Path::parent)
        .and_then(|current| std::fs::read_to_string(current.join("theme.name")).ok())
        .unwrap_or_default();
    let written = std::fs::metadata(&colors)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis());
    format!("{}\n{written}", name.trim())
}

/// «tokyo-night» → «Tokyo Night».
fn pretty(dir: &str) -> String {
    dir.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The themes installed for Omarchy: the user's first, then the system's.
pub fn installed(home: &Path) -> Vec<Theme> {
    let dirs = [
        home.join(".config/omarchy/themes"),
        PathBuf::from("/usr/share/omarchy/themes"),
        PathBuf::from("/usr/local/share/omarchy/themes"),
    ];
    let mut out: Vec<Theme> = Vec::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let mut folders: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        folders.sort();
        for p in folders {
            let Some(name) = p.file_name().map(|n| pretty(&n.to_string_lossy())) else {
                continue;
            };
            let Ok(text) = std::fs::read_to_string(p.join("colors.toml")) else { continue };
            if let Some(t) = from_colors_toml(&name, Family::Omarchy, &text, p.join("light.mode").exists()) {
                out.push(t);
            }
        }
    }
    out
}

/// Every theme on offer: the desktop's (if any), Luna's own, and the
/// installed ones whose name is not already there.
pub fn all(home: Option<&Path>) -> Vec<Theme> {
    let mut v = Vec::new();
    if let Some(t) = home.and_then(system) {
        v.push(t);
    }
    v.extend(builtin());
    for t in home.map(installed).unwrap_or_default() {
        if !v.iter().any(|b| b.name.eq_ignore_ascii_case(&t.name)) {
            v.push(t);
        }
    }
    v
}

/// The theme with that name; without it, the desktop's; without that, Tokyo
/// Night (the colours Luna has always fallen back to).
pub fn find(all: &[Theme], name: &str) -> Theme {
    let by = |n: &str| all.iter().find(|t| t.name.eq_ignore_ascii_case(n)).cloned();
    by(name).or_else(|| by(SYSTEM)).or_else(|| by("Tokyo Night")).unwrap_or_else(|| all[0].clone())
}

impl Theme {
    /// THM-07: `folderFill`, the fill of the folders of the line style: the
    /// lighter background (`bg_light`, which is `lighter_background` when the
    /// theme has it) unless it is the background itself, then the background
    /// with 8 % of the text; and taken towards black (light themes) or white
    /// by the least that gives a contrast of 1.4 with the background.
    pub fn folder_fill(&self) -> Rgb {
        let base = if (self.bg_light.luminance() - self.bg.luminance()).abs() > 0.004 {
            self.bg_light
        } else {
            self.bg.mix(self.fg, 0.08)
        };
        if base.contrast(self.bg) >= 1.4 {
            return base;
        }
        let to = if self.bg.luminance() > 0.179 { Rgb::BLACK } else { Rgb::WHITE };
        let exact = |f: f32| {
            let ch = |a: u8, b: u8| a as f32 + (b as f32 - a as f32) * f;
            (ch(base.0, to.0), ch(base.1, to.1), ch(base.2, to.2))
        };
        let lum = |(r, g, b): (f32, f32, f32)| {
            let lin = |v: f32| {
                let v = v / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
        };
        let bg = lum((self.bg.0 as f32, self.bg.1 as f32, self.bg.2 as f32));
        let contrast = |c: (f32, f32, f32)| {
            let l = lum(c);
            (l.max(bg) + 0.05) / (l.min(bg) + 0.05)
        };
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..18 {
            let mid = (lo + hi) / 2.0;
            if contrast(exact(mid)) >= 1.4 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let mut f = hi;
        let round = |f: f32| {
            let (r, g, b) = exact(f);
            Rgb(
                r.round().clamp(0.0, 255.0) as u8,
                g.round().clamp(0.0, 255.0) as u8,
                b.round().clamp(0.0, 255.0) as u8,
            )
        };
        let as_f = |c: Rgb| (c.0 as f32, c.1 as f32, c.2 as f32);
        let mut out = round(f);
        for _ in 0..255 {
            if contrast(as_f(out)) >= 1.4 || f >= 1.0 {
                break;
            }
            f = (f + 1.0 / 255.0).min(1.0);
            out = round(f);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// THM-07: the folders' fill stands out from the background by 1.4,
    /// and is the lighter background as is when that is enough.
    #[test]
    fn thm_07_folder_fill() {
        let lum = |c: Rgb| {
            let lin = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2)
        };
        let contrast = |a: Rgb, b: Rgb| (lum(a).max(lum(b)) + 0.05) / (lum(a).min(lum(b)) + 0.05);
        for t in builtin() {
            let fill = t.folder_fill();
            assert!(contrast(fill, t.bg) >= 1.4, "{}: {fill:?} on {:?}", t.name, t.bg);
        }
        // Already enough: kept as it is.
        let mut t = find(&builtin(), "Tokyo Night");
        t.bg = Rgb(0x10, 0x10, 0x10);
        t.bg_light = Rgb(0x50, 0x50, 0x50);
        assert_eq!(t.folder_fill(), Rgb(0x50, 0x50, 0x50));
        // A light background goes darker, a dark one lighter.
        t.bg_light = t.bg;
        t.fg = t.bg;
        assert!(lum(t.folder_fill()) > lum(t.bg));
        t.bg = Rgb(0xf0, 0xf0, 0xf0);
        t.bg_light = t.bg;
        t.fg = t.bg;
        assert!(lum(t.folder_fill()) < lum(t.bg));
        assert!(contrast(t.folder_fill(), t.bg) >= 1.4);
    }

    #[test]
    fn names_are_unique_and_the_usual_ones_are_there() {
        let all = builtin();
        for (i, t) in all.iter().enumerate() {
            assert!(!all[..i].iter().any(|o| o.name.eq_ignore_ascii_case(&t.name)), "repeated: {}", t.name);
        }
        for wanted in [
            "Tokyo Night",
            "Tokyo Night Storm",
            "Catppuccin Mocha",
            "Catppuccin Latte",
            "Catppuccin Frappé",
            "Catppuccin Macchiato",
            "Nord",
            "Gruvbox",
            "Dracula",
            "Solarized Oscuro",
            "Rosé Pine",
            "One Dark",
            "Indra Claro",
            "Indra Oscuro",
            "CWP",
        ] {
            assert!(all.iter().any(|t| t.name == wanted), "missing: {wanted}");
        }
    }

    /// Text must be readable in every theme: on the view, on the window and on the accent.
    #[test]
    fn every_theme_is_readable() {
        // 4.5 is WCAG AA. The window is allowed 4.0: Solarized's own light
        // palette gives 4.4 there and it is shipped as its authors made it.
        let mut bad = Vec::new();
        for t in builtin() {
            let checks = [
                ("text on background", t.fg.contrast(t.bg), 4.5),
                ("text on window", t.fg.contrast(t.bg_dark), 4.0),
                ("text on accent", t.accent_text.contrast(t.accent), 3.0),
                ("dim text", t.fg_dim.contrast(t.bg), 3.0),
            ];
            for (what, got, min) in checks {
                if got < min {
                    bad.push(format!("{}: {what} {got:.2} < {min}", t.name));
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn light_flag_matches_the_background() {
        for t in builtin() {
            assert_eq!(t.light, t.bg.luminance() > 0.4, "{}: light flag against background {}", t.name, t.bg.to_hex());
        }
    }

    #[test]
    fn colors_toml_as_omarchy_writes_it() {
        let text = "# tema\naccent = \"#7aa2f7\"\nbackground = \"#1a1b26\"\nforeground = \"#c0caf5\"\nred = \"#f7768e\"\n[otra]\nred = \"#ff0000\"\nmal = 3\n";
        let t = from_colors_toml("X", Family::Omarchy, text, false).unwrap();
        assert_eq!(t.bg, Rgb::hex(0x1a1b26));
        assert_eq!(t.red, Rgb::hex(0xff0000)); // flat: the last one wins
        assert!(!t.light);
        assert_eq!(t.accent_text, t.bg);
        assert!(from_colors_toml("X", Family::Omarchy, "foreground = \"#ffffff\"", false).is_none());
    }

    #[test]
    fn ter_22_the_terminals_sixteen_colours() {
        // A built-in theme: the eight, then muted, the same six and the text.
        let t = find(&builtin(), "nord");
        assert_eq!(t.ansi[0], t.bg_dark);
        assert_eq!(t.ansi[1], t.red);
        assert_eq!(t.ansi[6], t.cyan);
        assert_eq!(t.ansi[7], t.fg);
        assert_eq!(t.ansi[8], t.muted);
        assert_eq!(t.ansi[9], t.red);
        assert_eq!(t.ansi[15], t.fg);
        // An Omarchy theme's bright colours.
        let text = "background = \"#1a1b26\"\nforeground = \"#c0caf5\"\nred = \"#f7768e\"\nbright_red = \"#ff7a93\"\nbright_foreground = \"#ffffff\"\n";
        let t = from_colors_toml("X", Family::Omarchy, text, false).unwrap();
        assert_eq!((t.ansi[1], t.ansi[9], t.ansi[15]), (Rgb::hex(0xf7768e), Rgb::hex(0xff7a93), Rgb::hex(0xffffff)));
        assert_eq!(t.ansi[10], t.green, "no bright_green: the green");
        // Its ghostty.conf, as Omarchy ships it.
        let conf = "theme = x\npalette = 0=#15161e\npalette=12 = #7da6ff\npalette = 16=#123456\npalette = 3=#fff\n# palette = 4=#000000\n";
        assert_eq!(ghostty_palette(conf), vec![(0, Rgb::hex(0x15161e)), (12, Rgb::hex(0x7da6ff))]);
    }

    #[test]
    fn ter_22_the_desktops_ghostty_palette_wins() {
        let home = std::env::temp_dir().join(format!("luna-rs-ghostty-{}", std::process::id()));
        let dir = home.join(".config/omarchy/current/theme");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("colors.toml"),
            "background = \"#1a1b26\"\nforeground = \"#c0caf5\"\nbright_blue = \"#000001\"\n",
        )
        .unwrap();
        std::fs::write(dir.join("ghostty.conf"), "palette = 12=#7da6ff\npalette = 8=#414868\n").unwrap();
        let t = system(&home).unwrap();
        assert_eq!((t.ansi[12], t.ansi[8]), (Rgb::hex(0x7da6ff), Rgb::hex(0x414868)));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn hex_round_trip_and_fallback() {
        assert_eq!(Rgb::parse("#7aa2f7"), Some(Rgb(0x7a, 0xa2, 0xf7)));
        assert_eq!(Rgb::parse("7AA2F7").unwrap().to_hex(), "#7aa2f7");
        assert_eq!(Rgb::parse("#fff"), None);
        assert_eq!(Rgb::parse("ñandú"), None);
        let all = builtin();
        assert_eq!(find(&all, "nord").name, "Nord");
        assert_eq!(find(&all, "no existe").name, "Tokyo Night");
    }
}
