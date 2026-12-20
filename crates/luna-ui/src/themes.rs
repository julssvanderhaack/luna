//! Los temas de Cid, los mismos en Luna: unos tokens de color de los que salen la
//! interfaz y los colores ANSI del terminal. Hay 56 de serie (los mismos que la rama
//! luna-rust: tokens, esquemas base16 y paletas de terminal) y se añaden los de las
//! carpetas de temas (formato de Omarchy: `colors.toml` o `alacritty.toml`):
//! `%APPDATA%\Luna\themes\<tema>` y `~\.config\omarchy\themes\<tema>`.

use egui::Color32;
use std::path::{Path, PathBuf};

/// Clave persistida del aspecto del escritorio.
pub(crate) const SYSTEM: &str = "@system";

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    pub light: bool,
    /// El fondo más hondo (el de la ventana).
    pub bg: Color32,
    /// El de las listas, los campos y el terminal.
    pub surface: Color32,
    /// Botones y lo que sobresale.
    pub raised: Color32,
    pub border: Color32,
    pub fg: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub ssh: Color32,
    pub vnc: Color32,
    pub green: Color32,
    pub warn: Color32,
    pub red: Color32,
    pub blue: Color32,
    pub on_accent: Color32,
    pub ansi: [Color32; 16],
}

impl Theme {
    /// Las seis muestras que enseña el selector (como en Cid).
    pub fn swatches(&self) -> [Color32; 6] {
        [self.accent, self.red, self.green, self.warn, self.blue, self.ssh]
    }
}

pub fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn to_u(c: Color32) -> u32 {
    ((c.r() as u32) << 16) | ((c.g() as u32) << 8) | c.b() as u32
}

/// from + (to - from) * amount, por canal.
pub fn mix(from: Color32, to: Color32, amount: f32) -> Color32 {
    let ch = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount + 0.5) as u8;
    Color32::from_rgb(ch(from.r(), to.r()), ch(from.g(), to.g()), ch(from.b(), to.b()))
}

/// Orden de los tokens: bg surface raised border fg muted accent ssh vnc green warn red blue onAccent.
fn tokens(name: &str, light: bool, t: [u32; 14], ansi: Option<[u32; 16]>) -> Theme {
    let c = t.map(rgb);
    let mut th = Theme {
        name: name.to_string(),
        light,
        bg: c[0],
        surface: c[1],
        raised: c[2],
        border: c[3],
        fg: c[4],
        muted: c[5],
        accent: c[6],
        ssh: c[7],
        vnc: c[8],
        green: c[9],
        warn: c[10],
        red: c[11],
        blue: c[12],
        on_accent: c[13],
        ansi: [Color32::BLACK; 16],
    };
    th.ansi = match ansi {
        Some(a) => a.map(rgb),
        // Sin paleta propia: sale de sus tokens.
        None => [
            if light { th.fg } else { th.raised },
            th.red,
            th.green,
            th.warn,
            th.blue,
            th.accent,
            th.ssh,
            if light { th.raised } else { th.muted },
            th.border,
            th.red,
            th.green,
            th.warn,
            th.blue,
            th.accent,
            th.ssh,
            if light { th.surface } else { th.fg },
        ],
    };
    th
}

/// Un tema a partir de una paleta de terminal.
fn seed(name: &str, light: bool, background: u32, foreground: u32, accent: u32, ansi: [u32; 16]) -> Theme {
    let (bgc, fgc) = (rgb(background), rgb(foreground));
    let a = ansi.map(rgb);
    Theme {
        name: name.to_string(),
        light,
        surface: bgc,
        bg: mix(bgc, Color32::BLACK, if light { 0.06 } else { 0.30 }),
        raised: mix(bgc, fgc, 0.08),
        border: mix(bgc, fgc, 0.22),
        fg: fgc,
        muted: mix(fgc, bgc, 0.38),
        accent: rgb(accent),
        ssh: a[6],
        vnc: mix(a[1], a[3], 0.5),
        green: a[2],
        warn: a[3],
        red: a[1],
        blue: a[4],
        on_accent: bgc,
        ansi: a,
    }
}

/// Un tema de un esquema base16 (tinted-theming), como en luna-rust
/// (`luna-core::theme::base16`): `accent` y `text` dicen qué ranuras de base00…base0F
/// son el acento y el texto; el resto de tokens y los 16 ANSI salen del esquema.
fn base16(name: &str, light: bool, accent: usize, text: usize, b: [u32; 16]) -> Theme {
    let c = b.map(rgb);
    // El fondo de la ventana, más hondo que el de las listas (como `deeper` allí).
    let bg = mix(c[0], Color32::BLACK, if light { 0.06 } else { 0.30 });
    // El texto atenuado se acerca al texto hasta leerse sobre el fondo (THM-06).
    let mut muted = c[4];
    for _ in 0..8 {
        if crate::theme::contrast(muted, c[0]) >= 3.0 {
            break;
        }
        muted = mix(muted, c[text], 0.2);
    }
    // Texto sobre el acento: el fondo o el texto, el de más contraste; si ninguno se
    // lee, negro o blanco (FALLO-39, como `build` allí).
    let mut on_accent = if crate::theme::contrast(c[0], c[accent]) >= crate::theme::contrast(c[text], c[accent]) { c[0] } else { c[text] };
    if crate::theme::contrast(on_accent, c[accent]) < 3.0 {
        on_accent = if crate::theme::contrast(Color32::BLACK, c[accent]) >= crate::theme::contrast(Color32::WHITE, c[accent]) { Color32::BLACK } else { Color32::WHITE };
    }
    let magenta = c[0x0E];
    Theme {
        name: name.to_string(),
        light,
        bg,
        surface: c[0],
        raised: c[1],
        border: c[2],
        fg: c[text],
        muted,
        accent: c[accent],
        ssh: c[0x0C],
        vnc: c[9],
        green: c[0x0B],
        warn: c[0x0A],
        red: c[8],
        blue: c[0x0D],
        on_accent,
        // Como `build` allí: los ocho normales y los mismos brillantes, salvo el
        // negro brillante, que es el base02; el magenta del esquema va de verdad.
        ansi: [bg, c[8], c[0x0B], c[0x0A], c[0x0D], magenta, c[0x0C], c[text], c[2], c[8], c[0x0B], c[0x0A], c[0x0D], magenta, c[0x0C], c[text]],
    }
}

/// Los temas de serie, en el orden de luna-rust: los que tienen todos sus tokens,
/// detrás los esquemas base16 y detrás los que salen de una paleta de terminal.
pub fn builtin() -> Vec<Theme> {
    let mut v = vec![
        tokens(
            "Tokyo Night",
            false,
            [0x16161e, 0x1a1b26, 0x24283b, 0x3b4261, 0xc0caf5, 0x9aa5ce, 0x7aa2f7, 0x73daca, 0xff9e64, 0x9ece6a, 0xe0af68, 0xf7768e, 0x7aa2f7, 0x16161e],
            Some([0x15161e, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6, 0x414868, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xc0caf5]),
        ),
        tokens(
            "Catppuccin Mocha",
            false,
            [0x11111b, 0x1e1e2e, 0x313244, 0x45475a, 0xcdd6f4, 0xa6adc8, 0xcba6f7, 0x94e2d5, 0xfab387, 0xa6e3a1, 0xf9e2af, 0xf38ba8, 0x89b4fa, 0x11111b],
            None,
        ),
        tokens(
            "Gruvbox",
            false,
            [0x1d2021, 0x282828, 0x3c3836, 0x504945, 0xebdbb2, 0xbdae93, 0xfabd2f, 0x8ec07c, 0xfe8019, 0xb8bb26, 0xfabd2f, 0xfb4934, 0x83a598, 0x1d2021],
            None,
        ),
        tokens(
            "Nord",
            false,
            [0x242933, 0x2e3440, 0x3b4252, 0x4c566a, 0xeceff4, 0xc0c8d6, 0x88c0d0, 0x8fbcbb, 0xd08770, 0xa3be8c, 0xebcb8b, 0xbf616a, 0x81a1c1, 0x242933],
            None,
        ),
        tokens(
            "Everforest",
            false,
            [0x232a2e, 0x2d353b, 0x3d484d, 0x4f5b58, 0xd3c6aa, 0xa7b0a5, 0xa7c080, 0x83c092, 0xe69875, 0xa7c080, 0xdbbc7f, 0xe67e80, 0x7fbbb3, 0x232a2e],
            None,
        ),
        tokens(
            "Matte Black",
            false,
            [0x0a0a0a, 0x121212, 0x1e1e1e, 0x333333, 0xeaeaea, 0xa0a0a0, 0xd6d6d6, 0x8fb8a8, 0xe0a043, 0x8fbf7f, 0xe0b050, 0xe06c6c, 0x8fa8c8, 0x0a0a0a],
            None,
        ),
        tokens(
            "Catppuccin Latte",
            true,
            [0xdce0e8, 0xeff1f5, 0xe6e9ef, 0xbcc0cc, 0x4c4f69, 0x5c5f77, 0x8839ef, 0x137a7f, 0xc94f0a, 0x2f7d1f, 0xa86a10, 0xd20f39, 0x1e66f5, 0xeff1f5],
            None,
        ),
        // Los de la marca de Indra: el petróleo de su texto y su logo sobre blanco y
        // gris cálido; y el oscuro, con las terminales en el petróleo más hondo.
        tokens(
            "Indra Claro",
            true,
            [0xe3e2da, 0xffffff, 0xf1f0eb, 0xcfcdc3, 0x00475d, 0x6e7073, 0x6b6959, 0x00798c, 0xb5602a, 0x2e7d32, 0x9a6700, 0xb3261e, 0x00639a, 0xffffff],
            Some([0x00475d, 0xb3261e, 0x2e7d32, 0x9a6700, 0x00639a, 0x7b3f8c, 0x00798c, 0x8a877a, 0x6e7073, 0xd13438, 0x3d8b40, 0xb7791f, 0x0078b4, 0x9154a3, 0x00899e, 0x6b6959]),
        ),
        tokens(
            "Indra Oscuro",
            false,
            [0x00242f, 0x00161e, 0x073140, 0x164756, 0xe3e2da, 0x93a5a9, 0xb3b09b, 0x5fc9d3, 0xf4a261, 0x8bc48a, 0xe9c46a, 0xf07167, 0x6cb4ee, 0x00161e],
            Some([0x073140, 0xf07167, 0x8bc48a, 0xe9c46a, 0x6cb4ee, 0xc39bd3, 0x5fc9d3, 0xc9c7bd, 0x5f7f88, 0xff8a80, 0xa8d5a2, 0xf4d58d, 0x90caf9, 0xd7b4e2, 0x8edce3, 0xf2f1ec]),
        ),
        // CWP: una posición de control de tráfico aéreo.
        tokens(
            "CWP",
            false,
            [0x222222, 0x181a1c, 0x2c3134, 0x3a4549, 0x8ab0b9, 0x5e7f87, 0x45e6f0, 0x3dc0ca, 0xe3ea2c, 0x1db31d, 0xff9a1a, 0xdc2222, 0x3a7ee6, 0x181a1c],
            Some([0x2c3134, 0xdc2222, 0x1db31d, 0xe3ea2c, 0x3a7ee6, 0xc58af0, 0x3dc0ca, 0x8ab0b9, 0x5e7f87, 0xff4a4a, 0x3ee03e, 0xf2f81b, 0x6aa2ff, 0xdcaaff, 0x45e6f0, 0xf2f4f4]),
        ),
    ];
    v.extend(BASE16.iter().map(|&(name, light, accent, text, b)| base16(name, light, accent, text, b)));
    v.extend(SEEDS.iter().map(|&(name, light, bg, fg, accent, ansi)| seed(name, light, bg, fg, accent, ansi)));
    v
}

/// Las paletas de terminal (nombre, si es claro, fondo, texto, acento y los 16 ANSI).
#[rustfmt::skip]
const SEEDS: &[(&str, bool, u32, u32, u32, [u32; 16])] = &[
    ("Amber Console", false, 0x100600, 0xff6b08, 0xffa86d,
     [0x1b0c02, 0xff3b1f, 0xa8c44a, 0xffc23d, 0x6f9fd8, 0xe070a0, 0x5fc4b0, 0xffa86d, 0xdd5800, 0xff6a4d, 0xc4dc6a, 0xffd876, 0x9dbde6, 0xf09cc0, 0x8edccb, 0xffa86d]),
    ("Amberbyte", false, 0x1b1112, 0xf2e8e8, 0xe87f7f,
     [0x1a0e0e, 0xd9585a, 0x9fbf7f, 0xe6b36e, 0x8a9fd9, 0xd17fb5, 0x7fbfbf, 0xf2e8e8, 0x7a5f5f, 0xe87f7f, 0xb8d49a, 0xf2c98e, 0xa9b9ea, 0xe3a0cc, 0x9fd6d4, 0xfff1f1]),
    ("Beirut", false, 0x171118, 0xf0e5d3, 0xe8a63f,
     [0x3e3141, 0xd9744e, 0xa3af62, 0xe8a63f, 0x92a0b9, 0xcd87a2, 0x88ada2, 0xcbbfab, 0x6d6478, 0xe88a63, 0xb5c077, 0xf2b855, 0xa5b3ca, 0xdc9bb4, 0x9cbfb4, 0xfff8ea]),
    ("Cobalt2", false, 0x193549, 0xffffff, 0xffc600,
     [0x000000, 0xff628c, 0x3ad900, 0xffc600, 0x0088ff, 0xfb94ff, 0x80fcff, 0xffffff, 0x0050a4, 0xff628c, 0x3ad900, 0xffc600, 0x0088ff, 0xfb94ff, 0x80fcff, 0xffffff]),
    ("Commit", false, 0x0b0f14, 0x7cffb2, 0x5af78e,
     [0x1b2635, 0xff5c57, 0x5af78e, 0xf3f99d, 0x57c7ff, 0xff6ac1, 0x9aedfe, 0xa9ffcd, 0x5c739b, 0xff8a85, 0x8dffb4, 0xfaffc8, 0x8fdbff, 0xff9bd6, 0xc4f5ff, 0xf1f1f0]),
    ("dotrb", false, 0x121212, 0xf5f5f5, 0xb14242,
     [0x121212, 0xd65a4a, 0x8fae6a, 0xf0be66, 0x5a7fb0, 0xb07aa1, 0x5fa8a8, 0xd5d5d5, 0x949494, 0xe07a6a, 0xa8c486, 0xf0be66, 0x7899c4, 0xc896b9, 0x82c0c0, 0xd5d5d5]),
    ("Ethereal", false, 0x060b1e, 0xffcead, 0x7d82d9,
     [0x3c486d, 0xed5b5a, 0x92a593, 0xe9bb4f, 0x7d82d9, 0xc89dc1, 0xa3bfd1, 0xf99957, 0x6d7db6, 0xfaaaa9, 0xc4cfc4, 0xf7dc9c, 0xc2c4f0, 0xead7e7, 0xdfeaf0, 0xffcead]),
    ("Flexoki Light", true, 0xfffcf0, 0x100f0f, 0x205ea6,
     [0xdad8ce, 0xd14d41, 0x879a39, 0xd0a215, 0x205ea6, 0xce5d97, 0x3aa99f, 0xb7b5ac, 0x100f0f, 0xd14d41, 0x879a39, 0xd0a215, 0x4385be, 0xce5d97, 0x3aa99f, 0xcecdc3]),
    ("Hackerman", false, 0x0b0c16, 0xddf7ff, 0x82fb9c,
     [0x3e4058, 0xff5c7a, 0x4fe88f, 0xe8e26a, 0x829dd4, 0xc78bf2, 0x7cf8f7, 0x85e1fb, 0x6a6e95, 0xff8599, 0x9cf7c2, 0xf2ee9c, 0xc4d2ed, 0xdbb3fa, 0xd1fffe, 0xddf7ff]),
    ("Harbor", true, 0xdfe4c4, 0x1c2d28, 0x5e81ac,
     [0xdfe4c4, 0xb14752, 0x556753, 0xdc8164, 0x4c6c94, 0x8a5b81, 0x3d727d, 0x384f54, 0x7d8794, 0xb14752, 0x556753, 0xdc8164, 0x4c6c94, 0x8a5b81, 0x3d727d, 0x1c2d28]),
    ("Ingolstadt 1792", false, 0x1c1226, 0xcbbfe8, 0xa78bfa,
     [0x1c1226, 0xff6b7f, 0xa0dc7e, 0xf0b45e, 0x86a6f6, 0xc39cf2, 0x76d0ec, 0xcbbfe8, 0x584a7c, 0xff8b9b, 0xbcef9c, 0xffc97a, 0xa3bcff, 0xd6b6ff, 0x9be4f7, 0xebe4fa]),
    ("Kanagawa", false, 0x1f1f28, 0xdcd7ba, 0x7e9cd8,
     [0x090618, 0xc34043, 0x76946a, 0xc0a36e, 0x7e9cd8, 0x957fb8, 0x6a9589, 0xc8c093, 0x727169, 0xe82424, 0x98bb6c, 0xe6c384, 0x7fb4ca, 0x938aa9, 0x7aa89f, 0xdcd7ba]),
    ("Living Ink", true, 0xeee8da, 0x161715, 0xb43e32,
     [0xd3c9b8, 0xb43e32, 0x5f7d54, 0xa67d24, 0x526f8b, 0x7f5a75, 0x4e807a, 0x3d3e39, 0x77766f, 0xcb5548, 0x76936b, 0xbb9137, 0x6a87a2, 0x96708b, 0x669892, 0x050605]),
    ("Lumon", false, 0x16242d, 0xd6e2ee, 0x8bc9eb,
     [0x1b2d40, 0xd9707a, 0x7fc4a0, 0xd9c27a, 0x6fb8e3, 0xa99be0, 0x6fd0d6, 0xd6e2ee, 0x304860, 0xe8939b, 0xa3d9bc, 0xe8d6a0, 0x9ccfee, 0xc4b9ee, 0xa0e2e6, 0xffffff]),
    ("Miasma", false, 0x222222, 0xc2c2b0, 0x78824b,
     [0x000000, 0xa65d4b, 0x5f875f, 0xc9a554, 0x6f8794, 0xa06a7e, 0x7a9a86, 0xd7c483, 0x666666, 0xbf7360, 0x76a076, 0xd7b96a, 0x8aa0ab, 0xb8879a, 0x95b3a0, 0xd7c483]),
    ("Munch Solen Light", true, 0xf7eed7, 0x1a1e32, 0xc44838,
     [0xf7eed7, 0xb84838, 0x5e7241, 0x7a6e3a, 0x4f5a72, 0x795669, 0x5e6778, 0x1a1e32, 0x7c6c5b, 0xc44838, 0x6a8144, 0x94843c, 0x6a7a92, 0x795669, 0x6f798a, 0x0e101c]),
    ("Neon Dusk", false, 0x16122a, 0xcfc7e8, 0xe85faf,
     [0x38265c, 0xf2596c, 0x4be09a, 0xeec06a, 0x7b8ff2, 0xc77df5, 0x5cc8f5, 0xb3a9d2, 0x7c719c, 0xff7c88, 0x7df0bd, 0xffd894, 0x9dabff, 0xdca5ff, 0x8adcf7, 0xf0eaff]),
    ("Osaka Jade", false, 0x111c18, 0xc1c497, 0x509475,
     [0x23372b, 0xff5345, 0x549e6a, 0xc9a43a, 0x5b8fb5, 0xd2689c, 0x2dd5b7, 0xf6f5dd, 0x53685b, 0xdb9f9c, 0x63b07a, 0xe5c736, 0x8cb4d6, 0xe08ab4, 0x8cd3cb, 0x9eebb3]),
    ("Reds Not Dead", false, 0x000000, 0xf60101, 0xf60101,
     [0x4d0000, 0xf60101, 0x8fce5c, 0xffb02e, 0x6f8dff, 0xff4fa3, 0x45cfd6, 0xf60101, 0x800000, 0xff4a3d, 0xb0e08a, 0xffcb66, 0x9db2ff, 0xff85c0, 0x86e3e8, 0xffffff]),
    ("Retro 82", false, 0x05182e, 0xf6dcac, 0xfaa968,
     [0x303442, 0xf85525, 0x7fb069, 0xe8b04a, 0x5d8fd6, 0xc76a9e, 0x2aa1ad, 0xa7c9c6, 0x134e5a, 0xff7a50, 0x9cc786, 0xf6cc72, 0x85abe6, 0xdb8fb8, 0x8cbfb8, 0xf6dcac]),
    ("Ristretto", false, 0x2c2525, 0xe6d9db, 0xf38d70,
     [0x72696a, 0xfd6883, 0xadda78, 0xf9cc6c, 0xf38d70, 0xa8a9eb, 0x85dacc, 0xe6d9db, 0x948a8b, 0xff8297, 0xc8e292, 0xfcd675, 0xf8a788, 0xbebffd, 0x9bf1e1, 0xf1e5e7]),
    ("Roadster", false, 0x121214, 0xf4f1ec, 0xd4b56e,
     [0x3a2428, 0xff3340, 0x7dbe8a, 0xe7c48a, 0x7f97b8, 0xd08aa0, 0x8ec8c6, 0xe4e0da, 0x9c9894, 0xff5a63, 0x9ad4a4, 0xf3d7a4, 0xa3b8d4, 0xe4b0c0, 0xb4e4e2, 0xfbfbfb]),
    ("Rosé Pine Dawn", true, 0xfaf4ed, 0x575279, 0x56949f,
     [0xf2e9e1, 0xb4637a, 0x286983, 0xea9d34, 0x56949f, 0x907aa9, 0xd7827e, 0x575279, 0x9893a5, 0xb4637a, 0x286983, 0xea9d34, 0x56949f, 0x907aa9, 0xd7827e, 0x575279]),
    ("Sadame", false, 0x181a2f, 0xe6dac6, 0xe8798f,
     [0x2f3263, 0xe5566f, 0xa8c48c, 0xeab56c, 0x8496ec, 0xd683d6, 0x7fc0c8, 0xefe4d1, 0x8e89ad, 0xf27a8d, 0xc0dba5, 0xf6d08f, 0xa6b4f6, 0xeaa3e6, 0xa2d8de, 0xfbefdc]),
    ("TempleOS", true, 0xffffff, 0x0000aa, 0x0000aa,
     [0xe4e4e4, 0xaa0000, 0x00aa00, 0xaa5500, 0x0000aa, 0xaa00aa, 0x00aaaa, 0x000000, 0x555555, 0xff5555, 0x55ff55, 0xffff55, 0x5555ff, 0xff55ff, 0x55ffff, 0x000000]),
    ("Vantablack", false, 0x000000, 0xffffff, 0x8d8d8d,
     [0x404040, 0xd07a7a, 0x8cc08c, 0xd0bf7a, 0x7f9bd0, 0xc28ac2, 0x7fc0c0, 0xececec, 0x5c5c5c, 0xe09a9a, 0xaad4aa, 0xe0d49a, 0xa0b6e0, 0xd6a8d6, 0xa0d6d6, 0xffffff]),
    ("White", true, 0xffffff, 0x000000, 0x6e6e6e,
     [0xc0c0c0, 0xa03434, 0x2f7a34, 0x8a6512, 0x2f55a0, 0x86358a, 0x1f7878, 0x000000, 0xc0c0c0, 0xb84a4a, 0x418f46, 0xa07a20, 0x456bb5, 0x9c4aa0, 0x318d8d, 0x000000]),
];

/// Los esquemas base16 de tinted-theming (MIT), los mismos que luna-rust
/// (`luna-core/src/themes_base16.rs`, generados por `tools/gen_base16_themes.py`):
/// nombre, si es claro, ranura del acento, ranura del texto, base00…base0F.
#[rustfmt::skip]
const BASE16: &[(&str, bool, usize, usize, [u32; 16])] = &[
    ("Catppuccin Frappé", false, 0x0E, 0x05, [0x303446, 0x414559, 0x51576d, 0x737994, 0xa5adce, 0xc6d0f5, 0xf2d5cf, 0xbabbf1, 0xe78284, 0xef9f76, 0xe5c890, 0xa6d189, 0x81c8be, 0x8caaee, 0xca9ee6, 0xeebebe]),
    ("Catppuccin Macchiato", false, 0x0E, 0x05, [0x24273a, 0x363a4f, 0x494d64, 0x6e738d, 0xa5adcb, 0xcad3f5, 0xf4dbd6, 0xb7bdf8, 0xed8796, 0xf5a97f, 0xeed49f, 0xa6da95, 0x8bd5ca, 0x8aadf4, 0xc6a0f6, 0xf0c6c6]),
    ("Tokyo Night Storm", false, 0x0D, 0x06, [0x24283b, 0x1a1b26, 0x343a52, 0x444b6a, 0x787c99, 0x787c99, 0xcbccd1, 0xd5d6db, 0xf7768e, 0xff9e64, 0xe0af68, 0x41a6b5, 0x7dcfff, 0x7aa2f7, 0xbb9af7, 0xd18616]),
    ("Tokyo Night Moon", false, 0x0D, 0x05, [0x222436, 0x1e2030, 0x2d3f76, 0x3b4261, 0x636da6, 0x828bb8, 0xaeb4d1, 0xc8d3f5, 0xff757f, 0xffc777, 0xffdf77, 0xc3e88d, 0x86e1fc, 0x82aaff, 0xfca7ea, 0xc53b53]),
    ("Tokyo Night Light", true, 0x0D, 0x05, [0xd5d6db, 0xcbccd1, 0xdfe0e5, 0x9699a3, 0x4c505e, 0x4c505e, 0x1a1b26, 0x1a1b26, 0x8c4351, 0x965027, 0x8f5e15, 0x33635c, 0x0f4b6e, 0x34548a, 0x5a4a78, 0x655259]),
    ("Nord Claro", true, 0x0D, 0x05, [0xe5e9f0, 0xc2d0e7, 0xb8c5db, 0xaebacf, 0x60728c, 0x2e3440, 0x3b4252, 0x29838d, 0x99324b, 0xac4426, 0x9a7500, 0x4f894c, 0x398eac, 0x3b6ea8, 0x97365b, 0x5272af]),
    ("Gruvbox Claro", true, 0x09, 0x05, [0xfbf1c7, 0xebdbb2, 0xd5c4a1, 0xbdae93, 0x665c54, 0x504945, 0x3c3836, 0x282828, 0x9d0006, 0xaf3a03, 0xb57614, 0x79740e, 0x427b58, 0x076678, 0x8f3f71, 0xd65d0e]),
    ("Dracula", false, 0x0E, 0x05, [0x282a36, 0x363447, 0x44475a, 0x6272a4, 0x9ea8c7, 0xf8f8f2, 0xf0f1f4, 0xffffff, 0xff5555, 0xffb86c, 0xf1fa8c, 0x50fa7b, 0x8be9fd, 0x80bfff, 0xff79c6, 0xbd93f9]),
    ("Solarized Oscuro", false, 0x0D, 0x05, [0x002b36, 0x073642, 0x586e75, 0x657b83, 0x839496, 0x93a1a1, 0xeee8d5, 0xfdf6e3, 0xdc322f, 0xcb4b16, 0xb58900, 0x859900, 0x2aa198, 0x268bd2, 0x6c71c4, 0xd33682]),
    ("Solarized Claro", true, 0x0D, 0x05, [0xfdf6e3, 0xeee8d5, 0x93a1a1, 0x839496, 0x657b83, 0x586e75, 0x073642, 0x002b36, 0xdc322f, 0xcb4b16, 0xb58900, 0x859900, 0x2aa198, 0x268bd2, 0x6c71c4, 0xd33682]),
    ("Rosé Pine", false, 0x0C, 0x05, [0x191724, 0x1f1d2e, 0x26233a, 0x6e6a86, 0x908caa, 0xe0def4, 0xe0def4, 0x524f67, 0xeb6f92, 0xf6c177, 0xebbcba, 0x31748f, 0x9ccfd8, 0xc4a7e7, 0xf6c177, 0x524f67]),
    ("Rosé Pine Moon", false, 0x0C, 0x05, [0x232136, 0x2a273f, 0x393552, 0x6e6a86, 0x908caa, 0xe0def4, 0xe0def4, 0x56526e, 0xeb6f92, 0xf6c177, 0xea9a97, 0x3e8fb0, 0x9ccfd8, 0xc4a7e7, 0xf6c177, 0x56526e]),
    ("One Dark", false, 0x0D, 0x05, [0x282c34, 0x353b45, 0x3e4451, 0x545862, 0x565c64, 0xabb2bf, 0xb6bdca, 0xc8ccd4, 0xe06c75, 0xd19a66, 0xe5c07b, 0x98c379, 0x56b6c2, 0x61afef, 0xc678dd, 0xbe5046]),
    ("One Light", true, 0x0D, 0x05, [0xfafafa, 0xf0f0f1, 0xe5e5e6, 0xa0a1a7, 0x696c77, 0x383a42, 0x202227, 0x090a0b, 0xca1243, 0xd75f00, 0xc18401, 0x50a14f, 0x0184bc, 0x4078f2, 0xa626a4, 0x986801]),
    ("Monokai", false, 0x0B, 0x05, [0x272822, 0x383830, 0x49483e, 0x75715e, 0xa59f85, 0xf8f8f2, 0xf5f4f1, 0xf9f8f5, 0xf92672, 0xfd971f, 0xf4bf75, 0xa6e22e, 0xa1efe4, 0x66d9ef, 0xae81ff, 0xcc6633]),
    ("Ayu Oscuro", false, 0x09, 0x05, [0x0b0e14, 0x131721, 0x202229, 0x3e4b59, 0xbfbdb6, 0xe6e1cf, 0xece8db, 0xf2f0e7, 0xf07178, 0xff8f40, 0xffb454, 0xaad94c, 0x95e6cb, 0x59c2ff, 0xd2a6ff, 0xe6b450]),
    ("Ayu Mirage", false, 0x09, 0x05, [0x1f2430, 0x242936, 0x323844, 0x4a5059, 0x707a8c, 0xcccac2, 0xd9d7ce, 0xf3f4f5, 0xf28779, 0xffad66, 0xffd173, 0xd5ff80, 0x95e6cb, 0x73d0ff, 0xd4bfff, 0xf27983]),
    ("Ayu Claro", true, 0x09, 0x05, [0xf8f9fa, 0xedeff1, 0xd2d4d8, 0xa0a6ac, 0x8a9199, 0x5c6166, 0x4e5257, 0x404447, 0xf07171, 0xfa8d3e, 0xf2ae49, 0x6cbf49, 0x4cbf99, 0x399ee6, 0xa37acc, 0xe6ba7e]),
    ("Kanagawa Dragon", false, 0x0D, 0x05, [0x181616, 0x282727, 0x393836, 0x625e5a, 0x737c73, 0xc5c9c5, 0xc8c093, 0xc5c9c5, 0xc4746e, 0xb6927b, 0xc4b28a, 0x8a9a7b, 0x8ea4a2, 0x8ba4b0, 0xa292a3, 0xb98d7b]),
];

/// «#7aa2f7» → color.
fn hex(v: Option<&toml::Value>) -> Option<Color32> {
    let s = v?.as_str()?.trim().trim_start_matches('#');
    let n = u32::from_str_radix(s.get(..6)?, 16).ok()?;
    Some(rgb(n))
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

/// Un tema de una carpeta, por su `colors.toml` (o, si no tiene, su `alacritty.toml`).
pub fn folder_theme(dir: &Path) -> Option<Theme> {
    let name = pretty(&dir.file_name()?.to_string_lossy());
    if name.is_empty() {
        return None;
    }
    let light_file = dir.join("light.mode").exists();
    if let Some(v) = std::fs::read_to_string(dir.join("colors.toml")).ok().and_then(|t| t.parse::<toml::Table>().ok()) {
        let g = |k: &str| hex(v.get(k));
        let bgc = g("background")?;
        let fgc = g("foreground")?;
        let light = light_file || v.get("mode").and_then(|m| m.as_str()) == Some("light");
        let red = g("red").unwrap_or(rgb(0xdc2222));
        let green = g("green").unwrap_or(rgb(0x1db31d));
        let yellow = g("yellow").unwrap_or(rgb(0xe3ea2c));
        let blue = g("blue").unwrap_or(rgb(0x3a7ee6));
        let magenta = g("magenta").unwrap_or(blue);
        let cyan = g("cyan").unwrap_or(blue);
        let br = |k: &str, d: Color32| g(k).unwrap_or(d);
        let raised = g("lighter_background").unwrap_or(mix(bgc, fgc, 0.08));
        let ansi = [
            if light { fgc } else { raised },
            red,
            green,
            yellow,
            blue,
            magenta,
            cyan,
            br("light_foreground", fgc),
            br("dark_foreground", mix(fgc, bgc, 0.4)),
            br("bright_red", red),
            br("bright_green", green),
            br("bright_yellow", yellow),
            br("bright_blue", blue),
            br("bright_magenta", magenta),
            br("bright_cyan", cyan),
            br("bright_foreground", fgc),
        ];
        return Some(Theme {
            name,
            light,
            surface: bgc,
            bg: g("dark_background").unwrap_or(mix(bgc, Color32::BLACK, if light { 0.06 } else { 0.30 })),
            raised,
            border: g("muted").unwrap_or(mix(bgc, fgc, 0.22)),
            fg: fgc,
            muted: g("dark_foreground").unwrap_or(mix(fgc, bgc, 0.38)),
            accent: g("accent").unwrap_or(blue),
            ssh: cyan,
            vnc: g("orange").unwrap_or(mix(red, yellow, 0.5)),
            green,
            warn: g("orange").unwrap_or(yellow),
            red,
            blue,
            on_accent: bgc,
            ansi,
        });
    }
    // Solo alacritty.toml: su paleta de terminal.
    let v = std::fs::read_to_string(dir.join("alacritty.toml")).ok()?.parse::<toml::Table>().ok()?;
    let c = v.get("colors")?;
    let bgc = hex(c.get("primary")?.get("background"))?;
    let fgc = hex(c.get("primary")?.get("foreground"))?;
    let names = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
    let mut ansi = [Color32::BLACK; 16];
    for (k, part) in ["normal", "bright"].iter().enumerate() {
        for (i, n) in names.iter().enumerate() {
            ansi[k * 8 + i] = hex(c.get(part).and_then(|p| p.get(n))).unwrap_or(if i == 7 { fgc } else { bgc });
        }
    }
    let light = light_file || bgc.r() as u32 + bgc.g() as u32 + bgc.b() as u32 > 384;
    let accent = hex(c.get("cursor").and_then(|p| p.get("cursor"))).unwrap_or(ansi[4]);
    Some(seed(&name, light, to_u(bgc), to_u(fgc), to_u(accent), ansi.map(to_u)))
}

/// La paleta activa de Omarchy, con compatibilidad para la ubicación anterior.
pub fn desktop_theme() -> Option<Theme> {
    #[cfg(target_os = "linux")]
    {
        let home = std::env::var_os("HOME")?;
        luna_platform::desktop_theme_dirs(Path::new(&home)).iter().find_map(|dir| folder_theme(dir))
    }
    #[cfg(not(target_os = "linux"))]
    None
}

/// Las carpetas de temas: la de Luna (`<config>\themes`) y la de Omarchy en la carpeta
/// personal (`~\.config\omarchy\themes`, como Cid).
pub fn theme_dirs(cfg_dir: &Path) -> Vec<PathBuf> {
    let mut v = vec![cfg_dir.join("themes")];
    if let Some(h) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        v.push(PathBuf::from(h).join(".config").join("omarchy").join("themes"));
    }
    v
}

/// Los temas de las carpetas; si se llaman igual, gana el de la primera.
pub fn from_dirs(dirs: &[PathBuf]) -> Vec<Theme> {
    let mut out: Vec<Theme> = Vec::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        entries.sort();
        for p in entries {
            if let Some(t) = folder_theme(&p) {
                if !out.iter().any(|o| o.name.eq_ignore_ascii_case(&t.name)) {
                    out.push(t);
                }
            }
        }
    }
    out.sort_by_key(|t| t.name.to_lowercase());
    out
}

/// Los de serie y, detrás, los de las carpetas (sin repetir los que ya hay).
pub fn all(cfg_dir: &Path) -> Vec<Theme> {
    let mut v = builtin();
    for t in from_dirs(&theme_dirs(cfg_dir)) {
        if !v.iter().any(|b| b.name.eq_ignore_ascii_case(&t.name)) {
            v.push(t);
        }
    }
    v
}

/// El tema con ese nombre (sin distinguir mayúsculas), si lo hay.
pub fn find<'a>(all: &'a [Theme], name: &str) -> Option<&'a Theme> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    all.iter().find(|t| t.name.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_de_serie() {
        let v = builtin();
        assert_eq!(v.len(), 56);
        assert_eq!(v[0].name, "Tokyo Night");
        assert!(find(&v, "cwp").is_some());
        assert!(find(&v, "Catppuccin Latte").is_some_and(|t| t.light));
        // Los nombres no se repiten.
        for (i, t) in v.iter().enumerate() {
            assert!(!v[..i].iter().any(|o| o.name == t.name), "{} repetido", t.name);
        }
        // Las semillas: el fondo de la paleta es el de las listas.
        let cobalt = find(&v, "Cobalt2").unwrap();
        assert_eq!(cobalt.surface, rgb(0x193549));
        assert_eq!(cobalt.accent, rgb(0xffc600));
        assert_eq!(cobalt.ansi[4], rgb(0x0088ff));
        // Los base16 de luna-rust: el acento y el texto son las ranuras del esquema,
        // y el magenta del esquema va al terminal (no el acento, como en los de tokens).
        let one = find(&v, "One Dark").unwrap();
        assert_eq!(one.accent, rgb(0x61afef));
        assert_eq!(one.fg, rgb(0xabb2bf));
        assert_eq!(one.ansi[5], rgb(0xc678dd));
        assert_eq!(one.ansi[13], rgb(0xc678dd));
        assert!(find(&v, "Solarized Claro").is_some_and(|t| t.light));
        assert!(find(&v, "Tokyo Night Storm").is_some());
        assert!(find(&v, "Kanagawa Dragon").is_some());
        assert!(find(&v, "Rosé Pine Moon").is_some());
    }

    /// THM-06: en los base16 el texto y el atenuado se leen sobre el fondo de las
    /// listas, y el texto sobre el acento se lee (el ajuste de `base16`, como en luna-rust).
    #[test]
    fn los_base16_se_leen() {
        for &(name, light, accent, text, b) in BASE16 {
            let t = base16(name, light, accent, text, b);
            assert!(crate::theme::contrast(t.fg, t.surface) >= 3.0, "{name}: el texto");
            assert!(crate::theme::contrast(t.muted, t.surface) >= 3.0, "{name}: el atenuado");
            assert!(crate::theme::contrast(t.on_accent, t.accent) >= 3.0, "{name}: sobre el acento");
        }
    }

    #[test]
    fn de_una_carpeta() {
        let dir = tempfile::tempdir().unwrap();
        let t1 = dir.path().join("mi-tema_claro");
        std::fs::create_dir(&t1).unwrap();
        std::fs::write(
            t1.join("colors.toml"),
            "accent = \"#ff0000\"\nbackground = \"#ffffff\"\nforeground = \"#000000\"\nmode = \"light\"\nred = \"#aa0000\"\n",
        )
        .unwrap();
        let t2 = dir.path().join("solo-alacritty");
        std::fs::create_dir(&t2).unwrap();
        std::fs::write(
            t2.join("alacritty.toml"),
            "[colors.primary]\nbackground = \"#101010\"\nforeground = \"#e0e0e0\"\n[colors.normal]\nblue = \"#3355ff\"\n",
        )
        .unwrap();
        // Una carpeta sin tema y un fichero suelto no cuentan.
        std::fs::create_dir(dir.path().join("vacia")).unwrap();
        std::fs::write(dir.path().join("suelto.toml"), "x = 1").unwrap();
        let v = from_dirs(&[dir.path().to_path_buf()]);
        assert_eq!(v.len(), 2);
        let a = find(&v, "Mi Tema Claro").unwrap();
        assert!(a.light);
        assert_eq!(a.accent, rgb(0xff0000));
        assert_eq!(a.surface, rgb(0xffffff));
        assert_eq!(a.red, rgb(0xaa0000));
        let b = find(&v, "Solo Alacritty").unwrap();
        assert!(!b.light);
        assert_eq!(b.surface, rgb(0x101010));
        assert_eq!(b.accent, rgb(0x3355ff));
    }
}
