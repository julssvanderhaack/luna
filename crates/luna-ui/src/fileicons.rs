//! Los iconos de los archivos, los de Cid: una carpeta de dos tonos o, según el tipo, una
//! hoja, una imagen, un paquete… o una chapita con las letras del lenguaje, en su color de
//! siempre. Aquí crecen hasta los tamaños de la vista de iconos.

use crate::lineicons::{self, Icon};
use crate::theme::{mix, Palette};
use egui::{pos2, vec2, Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};
use luna_core::mime::{class_of, FileClass};
use luna_core::Entry;
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Glyph {
    /// Unas letras sobre una chapita de color.
    Badge(&'static str),
    /// Una hoja con la esquina doblada y unas rayas (texto, documentos).
    Page,
    /// Un cuadro con un monte y un sol.
    Image,
    /// Una caja (comprimidos, paquetes).
    Archive,
    /// La rama de git.
    Git,
    /// Una rueda dentada (configuración, programas y bibliotecas).
    Gear,
    /// Un candado (los .lock).
    Lock,
    /// Un triángulo de reproducir (audio y vídeo).
    Media,
    /// La terminal: `>_`.
    Shell,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const GREY: Color32 = rgb(0x8a8f98);

/// Qué dibujo y de qué color lleva un archivo, por su nombre y, si no dice nada, por su tipo.
fn kind(name: &str, mime: &str) -> (Glyph, Color32) {
    use Glyph::*;
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    // Por el nombre entero.
    match lower.as_str() {
        "makefile" | "gnumakefile" | "cmakelists.txt" | "justfile" | "meson.build" => return (Gear, rgb(0x6d8086)),
        "dockerfile" | "containerfile" | "compose.yaml" | "docker-compose.yml" | "docker-compose.yaml" => return (Badge("D"), rgb(0x2496ed)),
        ".gitignore" | ".gitattributes" | ".gitmodules" | ".gitkeep" => return (Git, rgb(0xf05032)),
        "license" | "licence" | "copying" | "license.md" | "license.txt" => return (Page, rgb(0xd4a72c)),
        "cargo.lock" | "package-lock.json" | "yarn.lock" | "pnpm-lock.yaml" | "poetry.lock" | "uv.lock" | "flake.lock" => return (Lock, GREY),
        "cargo.toml" => return (Badge("rs"), rgb(0xdea584)),
        "package.json" => return (Badge("{}"), rgb(0x8bc34a)),
        "pkgbuild" => return (Badge("A"), rgb(0x1793d1)),
        _ => {}
    }
    if lower.starts_with("readme") {
        return (Page, rgb(0x42a5f5));
    }
    if lower.starts_with(".env") {
        return (Gear, rgb(0xd4a72c));
    }
    match ext {
        "c" => (Badge("C"), rgb(0x5c8dd6)),
        "h" | "hh" | "hpp" | "hxx" | "inl" => (Badge("h"), rgb(0xa074c4)),
        "cpp" | "cc" | "cxx" | "c++" => (Badge("C+"), rgb(0xf34b7d)),
        "rs" => (Badge("rs"), rgb(0xdea584)),
        "py" | "pyi" | "pyw" => (Badge("py"), rgb(0x3776ab)),
        "ipynb" => (Badge("nb"), rgb(0xf37626)),
        "js" | "mjs" | "cjs" => (Badge("JS"), rgb(0xd8b80f)),
        "jsx" => (Badge("JX"), rgb(0x61dafb)),
        "ts" | "mts" | "cts" => (Badge("TS"), rgb(0x3178c6)),
        "tsx" => (Badge("TX"), rgb(0x3178c6)),
        "go" => (Badge("go"), rgb(0x00add8)),
        "java" => (Badge("J"), rgb(0xb07219)),
        "kt" | "kts" => (Badge("K"), rgb(0xa97bff)),
        "cs" => (Badge("C#"), rgb(0x178600)),
        "adb" | "ads" | "ada" | "gpr" => (Badge("A"), rgb(0x02a8ef)),
        "f" | "f90" | "f95" | "f03" | "f08" | "for" => (Badge("F"), rgb(0x734f96)),
        "zig" => (Badge("Z"), rgb(0xf7a41d)),
        "swift" => (Badge("S"), rgb(0xf05138)),
        "rb" => (Badge("rb"), rgb(0xcc342d)),
        "php" => (Badge("php"), rgb(0x777bb4)),
        "lua" => (Badge("lua"), rgb(0x000080)),
        "pl" | "pm" => (Badge("pl"), rgb(0x39457e)),
        "r" => (Badge("R"), rgb(0x198ce7)),
        "jl" => (Badge("jl"), rgb(0x9558b2)),
        "hs" => (Badge("hs"), rgb(0x5e5086)),
        "ex" | "exs" => (Badge("ex"), rgb(0x6e4a7e)),
        "erl" => (Badge("er"), rgb(0xb83998)),
        "scala" => (Badge("sc"), rgb(0xc22d40)),
        "dart" => (Badge("D"), rgb(0x00b4ab)),
        "vue" => (Badge("V"), rgb(0x41b883)),
        "svelte" => (Badge("S"), rgb(0xff3e00)),
        "nix" => (Badge("nix"), rgb(0x7e7eff)),
        "sql" => (Badge("sql"), rgb(0xe38c00)),
        "vhd" | "vhdl" | "v" | "sv" => (Badge("hdl"), rgb(0x8e8e3a)),
        "asm" | "s" => (Badge("asm"), rgb(0x6e4c13)),
        "sh" | "bash" | "zsh" | "fish" | "ps1" | "bat" | "cmd" => (Shell, rgb(0x89e051)),
        "html" | "htm" | "xhtml" => (Badge("<>"), rgb(0xe34c26)),
        "css" => (Badge("#"), rgb(0x563d7c)),
        "scss" | "sass" | "less" => (Badge("#"), rgb(0xc6538c)),
        "json" | "jsonc" | "json5" => (Badge("{}"), rgb(0xcbcb41)),
        "xml" | "svg" | "xsl" | "plist" => (Badge("<>"), rgb(0xe37933)),
        "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "properties" | "desktop" | "editorconfig" | "reg" | "inf" => (Gear, GREY),
        "md" | "markdown" | "mdown" | "mkd" | "rst" | "adoc" => (Badge("M"), rgb(0x42a5f5)),
        "tex" | "bib" | "sty" | "cls" => (Badge("TeX"), rgb(0x3d6117)),
        "pdf" => (Page, rgb(0xe5252a)),
        "doc" | "dot" | "docx" | "docm" | "dotx" | "dotm" | "odt" | "ott" | "fodt" | "rtf" => (Badge("W"), rgb(0x2b579a)),
        "xls" | "xlsx" | "xlsm" | "xlsb" | "ods" => (Badge("X"), rgb(0x21a366)),
        "csv" | "tsv" => (Page, rgb(0x21a366)),
        "txt" | "log" | "out" => (Page, GREY),
        "ttf" | "otf" | "woff" | "woff2" => (Badge("Aa"), rgb(0xe53935)),
        "lock" => (Lock, GREY),
        "zip" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "7z" | "rar" | "deb" | "rpm" | "jar" | "whl" | "cab" | "msi" | "msix" | "iso" | "img" | "vhdx" => (Archive, rgb(0xaf8b5a)),
        "o" | "a" | "so" | "dll" | "exe" | "bin" | "elf" | "wasm" | "class" | "pyc" | "sys" | "dat" => (Gear, rgb(0x6d6d6d)),
        // Los demás, por su clase: imágenes, vídeos, presentaciones y comprimidos de cualquier formato.
        _ => match class_of(mime) {
            FileClass::Image => (Image, rgb(0x26a69a)),
            FileClass::Video | FileClass::Music => (Media, rgb(0xab47bc)),
            FileClass::Archive | FileClass::Package | FileClass::DiskImage => (Archive, rgb(0xaf8b5a)),
            FileClass::Program => (Gear, rgb(0x6d6d6d)),
            FileClass::Font => (Badge("Aa"), rgb(0xe53935)),
            FileClass::Presentation => (Page, rgb(0xd24726)),
            FileClass::Spreadsheet => (Badge("X"), rgb(0x21a366)),
            _ => (Page, GREY),
        },
    }
}

/// Lo que enseña el icono de Windows mejor que ninguno: programas, accesos directos e iconos.
pub fn has_own(e: &Entry) -> bool {
    let ext = e.path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    !e.is_dir && matches!(ext.as_str(), "exe" | "lnk" | "ico" | "url" | "msc" | "cpl" | "scr" | "appref-ms")
}

/// El icono de `e` en `rect` (cuadrado). `place`: es una carpeta con nombre propio, y lleva su
/// dibujo encima si es lo bastante grande para que se entienda.
pub fn draw(p: &Painter, rect: Rect, e: &Entry, place: Option<Icon>, pal: &Palette, dim: bool) {
    let col = of(p, rect, &e.display, e.mime, e.is_dir, pal, dim);
    let side = rect.width().min(rect.height());
    if let Some(icon) = place.filter(|_| side >= 28.0) {
        lineicons::draw(p, rect.center() + vec2(0.0, side * 0.05), side * 0.4, icon, mix(col, Color32::BLACK, 0.55));
    }
}

/// El de un archivo o una carpeta del que solo se sabe el nombre.
pub fn draw_named(p: &Painter, rect: Rect, name: &str, is_dir: bool, pal: &Palette) {
    of(p, rect, name, luna_core::mime::from_name(name), is_dir, pal, false);
}

/// Dice de qué color lo ha hecho.
fn of(p: &Painter, rect: Rect, name: &str, mime: &str, is_dir: bool, pal: &Palette, dim: bool) -> Color32 {
    let fade = |c: Color32| if dim { mix(c, pal.bg, 0.5) } else { c };
    if is_dir {
        let col = fade(if name.starts_with('.') { mix(pal.accent, pal.fg_dim, 0.6) } else { mix(pal.accent, pal.yellow, 0.35) });
        folder(p, rect, col, pal.bg_dark);
        return col;
    }
    let (glyph, col) = kind(name, mime);
    // En los temas claros, un poco más oscuro para que se lea.
    let col = fade(if pal.dark { col } else { mix(col, Color32::BLACK, 0.12) });
    file(p, rect, glyph, col);
    col
}

/// La carpeta: una pestaña arriba a la izquierda y el cuerpo.
pub fn folder(p: &Painter, rect: Rect, col: Color32, bg: Color32) {
    let (c, r, u) = grid(rect);
    let at = |x: f32, y: f32| pos2(c.x + x * r, c.y + y * r);
    p.rect_filled(Rect::from_min_max(at(-0.95, -0.78), at(-0.1, -0.4)), 1.5 * u, mix(col, bg, 0.25));
    p.rect_filled(Rect::from_min_max(at(-0.95, -0.55), at(0.95, 0.75)), 1.5 * u, col);
}

/// El centro, el medio lado y la escala respecto a los 15 puntos de Cid.
fn grid(rect: Rect) -> (Pos2, f32, f32) {
    let side = rect.width().min(rect.height());
    (rect.center(), side * 0.5, side / 15.0)
}

fn file(p: &Painter, rect: Rect, glyph: Glyph, col: Color32) {
    let (c, r, u) = grid(rect);
    let at = |x: f32, y: f32| pos2(c.x + x * r, c.y + y * r);
    // El trazo engorda menos que el dibujo: grande no queda basto.
    let thick = |w: f32| Stroke::new(w * u.powf(0.65).max(1.0), col);
    let s = thick(1.3);
    let line = |pts: &[(f32, f32)], s: Stroke| {
        p.line(pts.iter().map(|&(x, y)| at(x, y)).collect::<Vec<_>>(), s);
    };
    let fill = |pts: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(pts.iter().map(|&(x, y)| at(x, y)).collect(), col, Stroke::NONE));
    };
    match glyph {
        Glyph::Badge(text) => {
            let n = text.chars().count();
            let w = if n >= 3 { 1.0 } else { 0.85 };
            p.rect_filled(Rect::from_min_max(at(-w, -0.8), at(w, 0.8)), 2.5 * u, col);
            let size = r * if n >= 3 { 0.95 } else if n == 2 { 1.15 } else { 1.4 };
            let luma = 0.299 * col.r() as f32 + 0.587 * col.g() as f32 + 0.114 * col.b() as f32;
            let ink = if luma > 150.0 { rgb(0x1b1b1b) } else { Color32::WHITE };
            let font = FontId::new((size * 2.0).round() / 2.0, FontFamily::Name("bold".into()));
            p.text(c + vec2(0.0, 0.5), Align2::CENTER_CENTER, text, font, ink);
        }
        Glyph::Page => {
            p.add(Shape::closed_line([(-0.65, -0.9), (0.25, -0.9), (0.7, -0.45), (0.7, 0.9), (-0.65, 0.9)].map(|(x, y)| at(x, y)).to_vec(), s));
            line(&[(0.25, -0.9), (0.25, -0.45), (0.7, -0.45)], s);
            for y in [-0.1, 0.25, 0.6] {
                line(&[(-0.35, y), (0.4, y)], thick(1.0));
            }
        }
        Glyph::Image => {
            p.rect_stroke(Rect::from_min_max(at(-0.9, -0.75), at(0.9, 0.75)), 2.0 * u, s, StrokeKind::Inside);
            fill(&[(-0.75, 0.6), (-0.2, -0.05), (0.25, 0.6)]);
            fill(&[(0.05, 0.6), (0.4, 0.15), (0.75, 0.6)]);
            p.circle_filled(at(0.4, -0.35), r * 0.17, col);
        }
        Glyph::Archive => {
            p.rect_stroke(Rect::from_min_max(at(-0.8, -0.45), at(0.8, 0.85)), 1.5 * u, s, StrokeKind::Inside);
            p.rect_filled(Rect::from_min_max(at(-0.9, -0.85), at(0.9, -0.45)), 1.5 * u, col);
            line(&[(0.0, -0.45), (0.0, 0.4)], s);
        }
        Glyph::Git => {
            line(&[(-0.35, -0.75), (-0.35, 0.75)], s);
            line(&[(0.4, -0.35), (0.4, 0.0), (-0.35, 0.45)], s);
            for (x, y) in [(-0.35, -0.75), (-0.35, 0.75), (0.4, -0.45)] {
                p.circle_filled(at(x, y), r * 0.22, col);
            }
        }
        Glyph::Gear => {
            for k in 0..6 {
                let (sn, cs) = (k as f32 * PI / 3.0).sin_cos();
                line(&[(0.5 * cs, 0.5 * sn), (0.9 * cs, 0.9 * sn)], thick(2.2));
            }
            p.circle_stroke(c, r * 0.55, thick(1.6));
        }
        Glyph::Lock => {
            p.rect_filled(Rect::from_min_max(at(-0.7, -0.1), at(0.7, 0.85)), 2.0 * u, col);
            let arc: Vec<(f32, f32)> = (0..=10)
                .map(|i| {
                    let (sn, cs) = (PI * (1.0 + i as f32 / 10.0)).sin_cos();
                    (0.42 * cs, -0.1 + 0.6 * sn)
                })
                .collect();
            line(&arc, s);
        }
        Glyph::Media => fill(&[(-0.5, -0.75), (0.8, 0.0), (-0.5, 0.75)]),
        Glyph::Shell => {
            p.rect_stroke(Rect::from_min_max(at(-0.95, -0.8), at(0.95, 0.8)), 2.0 * u, s, StrokeKind::Inside);
            line(&[(-0.6, -0.35), (-0.2, 0.0), (-0.6, 0.35)], s);
            line(&[(0.0, 0.4), (0.55, 0.4)], s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(name: &str) -> Glyph {
        kind(name, luna_core::mime::from_name(name)).0
    }

    #[test]
    fn cada_tipo_tiene_su_dibujo() {
        assert_eq!(of("main.rs"), Glyph::Badge("rs"));
        assert_eq!(of("Makefile"), Glyph::Gear);
        assert_eq!(of("foto.JPG"), Glyph::Image);
        assert_eq!(of(".gitignore"), Glyph::Git);
        assert_eq!(of("informe.pdf"), Glyph::Page);
        assert_eq!(of("copia.zip"), Glyph::Archive);
        assert_eq!(of("canción.mp3"), Glyph::Media);
        assert_eq!(of("película.mkv"), Glyph::Media);
        assert_eq!(of("instalar.ps1"), Glyph::Shell);
        assert_eq!(of("sin extensión"), Glyph::Page);
        // Las presentaciones, todas del mismo color.
        let color = |name: &str| kind(name, luna_core::mime::from_name(name));
        assert!(["a.ppt", "a.ppsx", "a.potm", "a.odp", "a.sxi"].iter().all(|n| color(n) == color("a.pptx")) && color("a.pptx").1 != GREY);
    }

    /// Los programas y los accesos directos llevan el suyo, el de Windows.
    #[test]
    fn los_programas_llevan_el_suyo() {
        let e = |name: &str| Entry::from_path(std::path::Path::new(name));
        assert!(has_own(&e(r"C:\no-existe\juego.EXE")));
        assert!(has_own(&e(r"C:\no-existe\juego.lnk")));
        assert!(!has_own(&e(r"C:\no-existe\juego.txt")));
    }

    /// A cualquier tamaño, dentro de su cuadrado.
    #[test]
    fn no_se_salen_de_su_sitio() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, "", "");
        let all = [
            Glyph::Badge("TeX"),
            Glyph::Badge("rs"),
            Glyph::Badge("M"),
            Glyph::Page,
            Glyph::Image,
            Glyph::Archive,
            Glyph::Git,
            Glyph::Gear,
            Glyph::Lock,
            Glyph::Media,
            Glyph::Shell,
        ];
        for side in [16.0f32, 32.0, 96.0, 192.0] {
            let rect = Rect::from_center_size(pos2(200.0, 200.0), vec2(side, side));
            for g in all {
                let mut seen = Rect::NOTHING;
                for _ in 0..2 {
                    let mut out = ctx.run_ui(Default::default(), |ui| file(ui.painter(), rect, g, Color32::RED));
                    out.textures_delta.clear();
                    seen = out.shapes.iter().filter(|s| !matches!(s.shape, Shape::Noop)).fold(Rect::NOTHING, |r, s| r.union(s.shape.visual_bounding_rect()));
                }
                assert!(seen.is_positive() && rect.expand(side * 0.06 + 1.0).contains_rect(seen), "{g:?} a {side}: {seen:?} en {rect:?}");
            }
        }
    }
}
