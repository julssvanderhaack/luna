//! The thumbnail of a type face (THB-24): a light card with «Aa» set in
//! it and, below, the name of its family.
//!
//! The outlines are read with `ttf-parser` and filled with `tiny-skia`.
//! TrueType, OpenType and collections of them are read; WOFF and WOFF2 are
//! packed and are not (no thumbnail, and no mark of failure).

use crate::decode::from_pixmap;
use crate::Image;
use resvg::tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};
use std::path::Path;
use ttf_parser::{Face, GlyphId};

/// THB-01: a type face larger than this gets no sample.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

const SIDE: u32 = crate::cache::SIZE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontError {
    /// WOFF, WOFF2 or something else this build does not read.
    Unknown,
    /// Too large, unreadable, or with no family name.
    Failed(String),
}

/// The family a face belongs to: the typographic family if it names one,
/// else the plain one; in English when there is a choice.
pub fn family_name(face: &Face) -> String {
    use ttf_parser::name_id::{FAMILY, TYPOGRAPHIC_FAMILY};
    for id in [TYPOGRAPHIC_FAMILY, FAMILY] {
        let mut names: Vec<(bool, String)> = face
            .names()
            .into_iter()
            .filter(|n| n.name_id == id)
            .filter_map(|n| {
                let text = n.to_string().or_else(|| {
                    // Old Macintosh names: one byte a letter.
                    (!n.is_unicode()).then(|| n.name.iter().map(|b| if b.is_ascii() { *b as char } else { '?' }).collect())
                })?;
                // 0x0409 is English (United States) on Windows; 0 on a Mac.
                Some((n.language_id == 0x0409 || n.language_id == 0, text.trim().to_string()))
            })
            .filter(|(_, t)| !t.is_empty())
            .collect();
        names.sort_by_key(|(english, _)| !english);
        if let Some((_, name)) = names.into_iter().next() {
            return name;
        }
    }
    String::new()
}

/// Feeds the outline of a glyph to a path, scaled and placed: fonts
/// measure upwards from the baseline, pictures downwards from the top.
struct Outline<'a> {
    path: &'a mut PathBuilder,
    scale: f32,
    x: f32,
    baseline: f32,
}

impl Outline<'_> {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.scale, self.baseline - y * self.scale)
    }
}

impl ttf_parser::OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.line_to(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ((x1, y1), (x, y)) = (self.at(x1, y1), self.at(x, y));
        self.path.quad_to(x1, y1, x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let ((x1, y1), (x2, y2), (x, y)) = (self.at(x1, y1), self.at(x2, y2), self.at(x, y));
        self.path.cubic_to(x1, y1, x2, y2, x, y);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

/// A face at a size in pixels.
struct Sized<'a> {
    face: &'a Face<'a>,
    scale: f32,
}

impl Sized<'_> {
    fn new<'a>(face: &'a Face<'a>, px: f32) -> Sized<'a> {
        Sized {
            face,
            scale: px / f32::from(face.units_per_em().max(1)),
        }
    }

    fn glyph(&self, c: char) -> GlyphId {
        self.face.glyph_index(c).unwrap_or(GlyphId(0))
    }

    fn advance(&self, c: char) -> f32 {
        f32::from(self.face.glyph_hor_advance(self.glyph(c)).unwrap_or(0)) * self.scale
    }

    fn width(&self, text: &str) -> f32 {
        text.chars().map(|c| self.advance(c)).sum()
    }

    fn ascent(&self) -> f32 {
        f32::from(self.face.ascender()) * self.scale
    }

    /// From the top of a line to the top of the next.
    fn line_height(&self) -> f32 {
        f32::from(self.face.ascender() - self.face.descender() + self.face.line_gap()) * self.scale
    }

    /// The height of a line of text itself: what is centred.
    fn height(&self) -> f32 {
        f32::from(self.face.ascender() - self.face.descender()) * self.scale
    }

    /// Draws `text` starting at `x` with its baseline at `baseline`.
    fn draw(&self, pixmap: &mut Pixmap, text: &str, mut x: f32, baseline: f32, colour: Color) {
        let mut path = PathBuilder::new();
        for c in text.chars() {
            let mut outline = Outline {
                path: &mut path,
                scale: self.scale,
                x,
                baseline,
            };
            self.face.outline_glyph(self.glyph(c), &mut outline);
            x += self.advance(c);
        }
        if let Some(path) = path.finish() {
            let mut paint = Paint::default();
            paint.set_color(colour);
            paint.anti_alias = true;
            pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    /// `text` cut with «…» at the end so as not to be wider than `max`.
    fn elided(&self, text: &str, max: f32) -> String {
        if self.width(text) <= max {
            return text.to_string();
        }
        // A face with no «…» of its own gets three dots.
        let dots = if self.face.glyph_index('…').is_some() { "…" } else { "..." };
        let mut kept: Vec<char> = text.chars().collect();
        while !kept.is_empty() {
            kept.pop();
            let candidate: String = kept.iter().collect::<String>().trim_end().to_string() + dots;
            if self.width(&candidate) <= max {
                return candidate;
            }
        }
        dots.to_string()
    }

    /// `text` in lines no wider than `max`, broken at spaces; a word wider
    /// than a line is broken where it has to be.
    fn wrapped(&self, text: &str, max: f32) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut line = String::new();
        for word in text.split(' ').filter(|w| !w.is_empty()) {
            let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if self.width(&candidate) <= max {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            for c in word.chars() {
                if !line.is_empty() && self.width(&line) + self.advance(c) > max {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }
}

/// The two lines at most that the name takes under the sample: cut to
/// what fits in two lines of `width`, then broken at spaces.
fn name_lines(small: &Sized, name: &str, width: f32) -> Vec<String> {
    let mut lines = small.wrapped(&small.elided(name, width * 2.0), width);
    if lines.len() > 2 {
        // The breaks wasted room: what is left over goes into the second
        // line, cut again.
        let rest = lines.split_off(1).join(" ");
        lines.push(small.elided(&rest, width));
    }
    lines
}

/// THB-24: the card of a face already parsed.
pub fn card(face: &Face) -> Result<Image, FontError> {
    let name = family_name(face);
    if name.is_empty() {
        return Err(FontError::Failed("no family name".into()));
    }
    let side = SIDE as f32;
    let mut pixmap = Pixmap::new(SIDE, SIDE).ok_or_else(|| FontError::Failed("no memory".into()))?;
    pixmap.fill(Color::from_rgba8(0xf6, 0xf5, 0xf1, 0xff));

    // «Aa» at 46 % of the side (117 px), centred in the top 72 % (184 px).
    let big = Sized::new(face, (SIDE * 46 / 100) as f32);
    let top = (SIDE * 72 / 100) as f32;
    let x = (side - big.width("Aa")) / 2.0;
    let baseline = (top - big.height()) / 2.0 + big.ascent();
    big.draw(&mut pixmap, "Aa", x, baseline, Color::from_rgba8(0x22, 0x22, 0x22, 0xff));

    // The name at a eleventh of the side (23 px), centred in the box
    // 224 × 51 at (16, 184).
    let small = Sized::new(face, (SIDE / 11) as f32);
    let (box_x, box_w, box_h) = ((SIDE / 16) as f32, (SIDE - SIDE / 8) as f32, (SIDE / 5) as f32);
    let lines = name_lines(&small, &name, box_w);
    let block = small.height() + small.line_height() * (lines.len().saturating_sub(1)) as f32;
    let mut baseline = top + (box_h - block) / 2.0 + small.ascent();
    for line in &lines {
        let x = box_x + (box_w - small.width(line)) / 2.0;
        small.draw(&mut pixmap, line, x, baseline, Color::from_rgba8(0x55, 0x55, 0x55, 0xff));
        baseline += small.line_height();
    }
    Ok(from_pixmap(&pixmap))
}

/// THB-24: the card of the face in `data` (the first of a collection).
pub fn sample_of(data: &[u8]) -> Result<Image, FontError> {
    if data.starts_with(b"wOFF") || data.starts_with(b"wOF2") {
        return Err(FontError::Unknown);
    }
    let face = Face::parse(data, 0).map_err(|e| FontError::Failed(e.to_string()))?;
    card(&face)
}

/// THB-24: the card of a font file, 256 × 256.
pub fn sample(path: &Path) -> Result<Image, FontError> {
    let io = |e: std::io::Error| FontError::Failed(e.to_string());
    if std::fs::metadata(path).map_err(io)?.len() > MAX_BYTES {
        return Err(FontError::Failed("larger than 64 MiB".into()));
    }
    sample_of(&std::fs::read(path).map_err(io)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use epaint_default_fonts::{HACK_REGULAR, UBUNTU_LIGHT};

    /// How many pixels in a rectangle are not the colour of the card.
    fn ink(img: &Image, x0: u32, y0: u32, x1: u32, y1: u32) -> usize {
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                if img.pixel(x, y) != [0xf6, 0xf5, 0xf1, 0xff] {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn thb_24_card_of_a_type_face() {
        let img = sample_of(UBUNTU_LIGHT).unwrap();
        assert_eq!((img.width, img.height), (256, 256));
        // The card: its colour at the corners, nothing see-through.
        for (x, y) in [(0, 0), (255, 0), (0, 255), (255, 255)] {
            assert_eq!(img.pixel(x, y), [0xf6, 0xf5, 0xf1, 0xff]);
        }
        // «Aa» in the top 184 pixels, about centred: ink on both sides of
        // the middle, none in a margin of 20 pixels at either side.
        assert!(ink(&img, 60, 30, 128, 160) > 300);
        assert!(ink(&img, 128, 30, 196, 160) > 300);
        assert_eq!(ink(&img, 0, 0, 20, 184), 0);
        assert_eq!(ink(&img, 236, 0, 256, 184), 0);
        // The darkest pixel of the sample is its colour, #222222.
        let darkest = (40..150)
            .flat_map(|y| (60..196).map(move |x| (x, y)))
            .map(|(x, y)| img.pixel(x, y))
            .min()
            .unwrap();
        assert_eq!(darkest, [0x22, 0x22, 0x22, 0xff]);
        // The name below, inside its box (16, 184, 224 × 51), in #555555.
        assert!(ink(&img, 16, 184, 240, 235) > 100);
        assert_eq!(ink(&img, 0, 184, 16, 256), 0);
        assert_eq!(ink(&img, 240, 184, 256, 256), 0);
        assert_eq!(ink(&img, 0, 240, 256, 256), 0);
        let name_darkest = (184..235)
            .flat_map(|y| (16..240).map(move |x| (x, y)))
            .map(|(x, y)| img.pixel(x, y))
            .min()
            .unwrap();
        assert_eq!(name_darkest, [0x55, 0x55, 0x55, 0xff]);
        // Another face gives another card.
        assert_ne!(sample_of(HACK_REGULAR).unwrap(), img);
    }

    #[test]
    fn thb_24_family_names() {
        // The typographic family, where the face names one: «Ubuntu», of
        // which Light is a weight.
        assert_eq!(family_name(&Face::parse(UBUNTU_LIGHT, 0).unwrap()), "Ubuntu");
        assert_eq!(family_name(&Face::parse(HACK_REGULAR, 0).unwrap()), "Hack");
    }

    #[test]
    fn thb_24_long_names_take_two_lines_at_most() {
        let face = Face::parse(HACK_REGULAR, 0).unwrap();
        let small = Sized::new(&face, 23.0);
        // Hack is monospaced: every letter is as wide as the next.
        let per_line = (224.0 / small.advance('a')) as usize;
        assert_eq!(name_lines(&small, "Hack", 224.0), ["Hack"]);
        let two = name_lines(&small, "Una Familia De Letras Bastante Larga", 224.0);
        assert_eq!(two.len(), 2);
        assert!(two.iter().all(|l| small.width(l) <= 224.0));
        let long = "Nombre ".repeat(30);
        let lines = name_lines(&small, long.trim(), 224.0);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with('…') || lines[1].ends_with("..."));
        assert!(lines.iter().all(|l| small.width(l) <= 224.0));
        // One endless word is broken where the line ends.
        let word = "x".repeat(200);
        let lines = name_lines(&small, &word, 224.0);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].chars().count(), per_line);
        // Cut to 448 pixels: two full lines, the dots included.
        assert!(small.width(&small.elided(&word, 448.0)) <= 448.0);
    }

    #[test]
    fn thb_24_what_is_not_a_type_face() {
        assert_eq!(sample_of(b"wOF2 packed font"), Err(FontError::Unknown));
        assert_eq!(sample_of(b"wOFF packed font"), Err(FontError::Unknown));
        assert!(matches!(sample_of(b"not a font at all"), Err(FontError::Failed(_))));
        assert!(matches!(sample(Path::new("/no/such/font.ttf")), Err(FontError::Failed(_))));
        assert_eq!(MAX_BYTES, 64 << 20);
    }
}
