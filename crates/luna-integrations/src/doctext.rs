//! El texto de los documentos, para buscar dentro de ellos: PDF, Word, Excel, PowerPoint y
//! LibreOffice. Todo dentro de Luna, sin depender de que estén esos programas.

use calamine::{open_workbook, open_workbook_auto, Data, Reader, Xlsx};
use hayro_interpret::font::{Glyph, GlyphRun};
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::kurbo::{Affine, BezPath, Point, Rect, Vec2};
use hayro_interpret::util::TransformExt;
use hayro_interpret::{interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask};
use luna_core::bg::Cancel;
use luna_core::i18n::is_spanish;
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

/// Los documentos más grandes no se leen.
const MAX_FILE: u64 = 64 << 20;
/// Cada pieza de dentro (un XML, un flujo), descomprimida.
const MAX_ENTRY: u64 = 32 << 20;
/// El texto que se saca de un documento, como mucho.
const MAX_TEXT: usize = 8 << 20;
const MAX_PAGES: usize = 3000;
/// Lo ya leído se guarda, hasta esto, para no rehacerlo a cada letra que se escribe.
const MAX_CACHE: usize = 64 << 20;

const EXTENSIONS: [&str; 25] = [
    "pdf", "docx", "docm", "dotx", "dotm", "doc", "xlsx", "xlsm", "xlsb", "xls", "pptx", "pptm", "ppsx", "ppsm", "potx", "potm", "odt", "ott",
    "fodt", "ods", "odp", "otp", "fodp", "sxi", "sti",
];

/// Dónde está un trozo de texto dentro del documento.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Página de un PDF.
    Page(u32),
    /// Párrafo del texto; 0, fuera de él (cabeceras, pies, notas).
    Paragraph(u32),
    /// Fila de una hoja; con su nombre si el libro tiene varias.
    Row { sheet: String, row: u32 },
    Slide(u32),
}

/// Una línea de un documento (o un párrafo, o una fila).
#[derive(Clone, Debug)]
pub struct Piece {
    pub place: Place,
    pub text: String,
}

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// ¿Es un documento de los que hay que abrir para leerlo?
pub fn is_document(path: &Path) -> bool {
    EXTENSIONS.contains(&extension(path).as_str())
}

type Key = (PathBuf, Option<SystemTime>, u64);
/// Lo leído y lo que ocupa.
static CACHE: LazyLock<Mutex<(HashMap<Key, Arc<Vec<Piece>>>, usize)>> = LazyLock::new(Default::default);

/// El texto de un documento. `None` si no se puede leer (con contraseña, estropeado, demasiado
/// grande) o se ha cancelado.
pub fn read(path: &Path, cancel: &Cancel) -> Option<Arc<Vec<Piece>>> {
    let meta = std::fs::metadata(path).ok()?;
    if !is_document(path) || meta.len() > MAX_FILE {
        return None;
    }
    let key = (path.to_path_buf(), meta.modified().ok(), meta.len());
    if let Some(found) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).0.get(&key) {
        return Some(found.clone());
    }
    let mut out = Out { pieces: Vec::new(), size: 0, cancel };
    // Un documento estropeado no puede llevarse por delante la búsqueda.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| extract(path, &mut out))).ok()??;
    if cancel.is_cancelled() {
        return None;
    }
    let size = out.size;
    let pieces = Arc::new(out.pieces);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.1 + size > MAX_CACHE {
        *cache = Default::default();
    }
    cache.0.insert(key, pieces.clone());
    cache.1 += size;
    Some(pieces)
}

/// Lo que se va sacando.
struct Out<'a> {
    pieces: Vec<Piece>,
    size: usize,
    cancel: &'a Cancel,
}

impl Out<'_> {
    /// Apunta una línea; `false` si ya no caben más o se ha cancelado.
    fn push(&mut self, place: Place, text: &str) -> bool {
        let text = tidy(text);
        if !text.is_empty() {
            self.size += text.len() + size_of::<Piece>();
            self.pieces.push(Piece { place, text });
        }
        self.size < MAX_TEXT && !self.cancel.is_cancelled()
    }
}

/// Los espacios de cualquier clase, como uno normal, y las ligaduras, en sus letras: así lo
/// que se escribe en el buscador coincide con lo que se lee en el documento.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{ad}' => {}
            '\u{fb00}' => out.push_str("ff"),
            '\u{fb01}' => out.push_str("fi"),
            '\u{fb02}' => out.push_str("fl"),
            '\u{fb03}' => out.push_str("ffi"),
            '\u{fb04}' => out.push_str("ffl"),
            c if c.is_whitespace() || c.is_control() => {
                if !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }
    out.truncate(out.trim_end().len());
    out
}

fn extract(path: &Path, out: &mut Out) -> Option<()> {
    match extension(path).as_str() {
        "pdf" => pdf(path, out),
        "docx" | "docm" | "dotx" | "dotm" => word(path, out),
        "doc" => old_word(path, out),
        "xlsx" | "xlsm" => xlsx(path, out),
        "xls" | "xlsb" | "ods" => sheets(path, out),
        "pptx" | "pptm" | "ppsx" | "ppsm" | "potx" | "potm" => slides(path, out),
        "odt" | "ott" | "fodt" => open_text(path, out),
        "odp" | "otp" | "fodp" | "sxi" | "sti" => open_slides(path, out),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// PDF

/// Junta en líneas las letras que se van dibujando.
#[derive(Default)]
struct TextDev {
    lines: Vec<String>,
    line: String,
    /// Dónde acabó la letra anterior (a lo largo de su línea), a qué altura iba y su tamaño.
    last: Option<(f64, f64, f64)>,
}

impl TextDev {
    fn end_line(&mut self) {
        if !self.line.is_empty() {
            self.lines.push(std::mem::take(&mut self.line));
        }
    }

    fn letter(&mut self, start: Point, end: Point, size: f64, text: &str) {
        // La dirección de la línea es la del avance de la letra: vale con el texto girado.
        let d = end - start;
        let d = if d.hypot() > 0.0 { d / d.hypot() } else { Vec2::new(1.0, 0.0) };
        let along = |p: Point| p.x * d.x + p.y * d.y;
        let across = start.y * d.x - start.x * d.y;
        if let Some((last_end, last_across, last_size)) = self.last {
            let size = size.max(last_size);
            let gap = along(start) - last_end;
            if (across - last_across).abs() > size * 0.5 || gap < -size * 2.0 {
                self.end_line();
            } else if gap > size * 0.15 && !self.line.ends_with(' ') {
                // Hay PDF que no dibujan los espacios.
                self.line.push(' ');
            }
        }
        self.line.push_str(text);
        self.last = Some((along(end), across, size));
    }
}

impl<'a> Device<'a> for TextDev {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        // También el texto invisible: es el que llevan los escaneados con reconocimiento.
        for g in run.glyphs() {
            let Some(unicode) = g.as_unicode() else { continue };
            let text = match unicode {
                BfString::Char(c) => c.to_string(),
                BfString::String(s) => s,
            };
            let advance = match &**g {
                Glyph::Outline(o) => o.advance_width(),
                Glyph::Type3(t) => t.advance_width(),
            };
            let advance = advance.filter(|a| *a > 0.0).unwrap_or(500.0) as f64;
            let t: Affine = props.transform * g.transform();
            let (start, end, up) = (t * Point::ZERO, t * Point::new(advance, 0.0), t * Point::new(0.0, 1000.0));
            self.letter(start, end, (up - start).hypot().max(0.1), &text);
        }
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

fn pdf(path: &Path, out: &mut Out) -> Option<()> {
    let pdf = Pdf::new(std::fs::read(path).ok()?).ok()?;
    let cache = InterpreterCache::new();
    for (n, page) in pdf.pages().iter().enumerate().take(MAX_PAGES) {
        if out.cancel.is_cancelled() {
            return None;
        }
        let (w, h) = page.render_dimensions();
        let area = Rect::new(0.0, 0.0, w as f64, h as f64);
        let mut context = Context::new(page.initial_transform(true).to_kurbo(), area, &cache, page.xref(), InterpreterSettings::default());
        let mut dev = TextDev::default();
        interpret_page(page, &mut context, &mut dev);
        dev.end_line();
        for line in &dev.lines {
            if !out.push(Place::Page(n as u32 + 1), line) {
                return Some(());
            }
        }
    }
    Some(())
}

// ---------------------------------------------------------------------------
// Los que son un zip con XML dentro

type Zip = zip::ZipArchive<File>;

fn zip(path: &Path) -> Option<Zip> {
    zip::ZipArchive::new(File::open(path).ok()?).ok()
}

fn entry(zip: &mut Zip, name: &str) -> Option<String> {
    let mut text = String::new();
    zip.by_name(name).ok()?.take(MAX_ENTRY).read_to_string(&mut text).ok()?;
    Some(text)
}

/// Los párrafos de un XML de Office.
fn office_paragraphs(xml: &str) -> Vec<String> {
    let Ok(doc) = roxmltree::Document::parse(xml) else { return Vec::new() };
    let mut out = vec![String::new()];
    for n in doc.descendants().filter(|n| n.is_element()) {
        // Lo de reserva para programas viejos repite lo mismo.
        if n.ancestors().any(|a| a.tag_name().name() == "Fallback") {
            continue;
        }
        let current = out.last_mut().expect("siempre hay uno");
        match n.tag_name().name() {
            "p" => out.push(String::new()),
            "t" => current.push_str(n.text().unwrap_or("")),
            "tab" | "br" | "cr" => current.push(' '),
            _ => {}
        }
    }
    out.retain(|p| !p.trim().is_empty());
    out
}

/// Los de LibreOffice, por debajo de `root`.
fn open_paragraphs(root: roxmltree::Node) -> Vec<String> {
    let paragraph = |name: &str| matches!(name, "p" | "h");
    let mut out = vec![String::new()];
    for n in root.descendants() {
        let current = out.last_mut().expect("siempre hay uno");
        if n.is_element() {
            match n.tag_name().name() {
                name if paragraph(name) => out.push(String::new()),
                "s" | "tab" | "line-break" => current.push(' '),
                _ => {}
            }
        } else if n.is_text() && n.ancestors().any(|a| paragraph(a.tag_name().name())) {
            current.push_str(n.text().unwrap_or(""));
        }
    }
    out.retain(|p| !p.trim().is_empty());
    out
}

fn word(path: &Path, out: &mut Out) -> Option<()> {
    let mut zip = zip(path)?;
    let body = entry(&mut zip, "word/document.xml")?;
    for (n, p) in office_paragraphs(&body).iter().enumerate() {
        if !out.push(Place::Paragraph(n as u32 + 1), p) {
            return Some(());
        }
    }
    let mut others: Vec<String> = zip
        .file_names()
        .filter(|n| n.ends_with(".xml") && ["word/header", "word/footer", "word/footnotes", "word/endnotes"].iter().any(|k| n.starts_with(k)))
        .map(String::from)
        .collect();
    others.sort();
    for name in others {
        for p in office_paragraphs(&entry(&mut zip, &name)?) {
            if !out.push(Place::Paragraph(0), &p) {
                return Some(());
            }
        }
    }
    Some(())
}

fn slides(path: &Path, out: &mut Out) -> Option<()> {
    let mut zip = zip(path)?;
    let mut all: Vec<(u32, String)> = zip.file_names().filter_map(|n| Some((n.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse().ok()?, n.to_string()))).collect();
    all.sort();
    for (n, name) in all {
        for p in office_paragraphs(&entry(&mut zip, &name)?) {
            if !out.push(Place::Slide(n), &p) {
                return Some(());
            }
        }
    }
    Some(())
}

/// El XML de uno de LibreOffice: va dentro de un zip, menos en los planos (`.fodt`, `.fodp`).
fn open_xml(path: &Path) -> Option<String> {
    if extension(path).starts_with('f') {
        let mut text = String::new();
        File::open(path).ok()?.take(MAX_ENTRY).read_to_string(&mut text).ok()?;
        return Some(text);
    }
    entry(&mut zip(path)?, "content.xml")
}

/// Los del antiguo OpenOffice (`.sxi`) dicen cuál es su DTD.
fn open_tree(xml: &str) -> Option<roxmltree::Document<'_>> {
    roxmltree::Document::parse_with_options(xml, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).ok()
}

fn open_text(path: &Path, out: &mut Out) -> Option<()> {
    let xml = open_xml(path)?;
    let doc = open_tree(&xml)?;
    for (n, p) in open_paragraphs(doc.root()).iter().enumerate() {
        if !out.push(Place::Paragraph(n as u32 + 1), p) {
            break;
        }
    }
    Some(())
}

fn open_slides(path: &Path, out: &mut Out) -> Option<()> {
    let xml = open_xml(path)?;
    let doc = open_tree(&xml)?;
    for (n, page) in doc.descendants().filter(|n| n.tag_name().name() == "page").enumerate() {
        for p in open_paragraphs(page) {
            if !out.push(Place::Slide(n as u32 + 1), &p) {
                return Some(());
            }
        }
    }
    Some(())
}

// ---------------------------------------------------------------------------
// Hojas de cálculo: una línea por fila, con sus celdas separadas

const BETWEEN: &str = " · ";

fn number(f: f64) -> String {
    let text = if f.fract() == 0.0 && f.abs() < 1e15 { format!("{f:.0}") } else { format!("{}", (f * 1e10).round() / 1e10) };
    if is_spanish() {
        text.replace('.', ",")
    } else {
        text
    }
}

/// Una fecha como se escribe en Excel en español; la hora, solo si la tiene.
fn date(d: chrono::NaiveDateTime) -> String {
    let (date, time) = (d.format("%d/%m/%Y").to_string(), d.format("%H:%M").to_string());
    // Una hora sola viene como del día en que Excel empieza a contar.
    if date.ends_with("/1899") {
        time
    } else if time == "00:00" {
        date
    } else {
        format!("{date} {time}")
    }
}

fn cell(value: &Data) -> Option<String> {
    Some(match value {
        Data::Empty | Data::Error(_) => return None,
        Data::Float(f) => number(*f),
        Data::Bool(b) if is_spanish() => if *b { "VERDADERO" } else { "FALSO" }.to_string(),
        Data::DateTime(d) => date(d.as_datetime()?),
        // Las de LibreOffice vienen escritas: «2026-03-14T00:00:00».
        Data::DateTimeIso(s) => chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").map(date).unwrap_or_else(|_| s.clone()),
        other => other.to_string(),
    })
}

fn add_cell(line: &mut String, value: &Data) {
    if let Some(text) = cell(value).filter(|t| !t.is_empty()) {
        if !line.is_empty() {
            line.push_str(BETWEEN);
        }
        line.push_str(&text);
    }
}

/// Las de ahora, celda a celda: sin montar la hoja entera en memoria.
fn xlsx(path: &Path, out: &mut Out) -> Option<()> {
    let mut book: Xlsx<_> = open_workbook(path).ok()?;
    let names = book.sheet_names();
    let several = names.len() > 1;
    for name in names {
        let sheet = if several { name.clone() } else { String::new() };
        // Una hoja que es solo un gráfico no tiene celdas.
        let Ok(mut cells) = book.worksheet_cells_reader(&name) else { continue };
        let (mut row, mut line) = (0u32, String::new());
        while let Ok(Some(c)) = cells.next_cell() {
            let at = c.get_position().0 + 1;
            if at != row {
                if !out.push(Place::Row { sheet: sheet.clone(), row }, &line) {
                    return Some(());
                }
                line.clear();
                row = at;
            }
            add_cell(&mut line, &c.get_value().clone().into());
        }
        if !out.push(Place::Row { sheet, row }, &line) {
            return Some(());
        }
    }
    Some(())
}

fn sheets(path: &Path, out: &mut Out) -> Option<()> {
    let mut book = open_workbook_auto(path).ok()?;
    let names = book.sheet_names();
    let several = names.len() > 1;
    for name in names {
        let sheet = if several { name.clone() } else { String::new() };
        let Ok(range) = book.worksheet_range(&name) else { continue };
        let first = range.start().map_or(0, |s| s.0);
        for (i, cells) in range.rows().enumerate() {
            let mut line = String::new();
            cells.iter().for_each(|c| add_cell(&mut line, c));
            if !out.push(Place::Row { sheet: sheet.clone(), row: first + i as u32 + 1 }, &line) {
                return Some(());
            }
        }
    }
    Some(())
}

// ---------------------------------------------------------------------------
// Los .doc de Word 97 a 2003 ([MS-DOC]): el texto va a trozos, y una tabla dice dónde

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// Windows-1252, que solo se aparta de Latin-1 entre 0x80 y 0x9F.
fn windows_1252(byte: u8) -> char {
    const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    match byte {
        0x80..=0x9f => HIGH.chars().nth(byte as usize - 0x80).unwrap_or(' '),
        _ => byte as char,
    }
}

fn pieces_of_text(word: &[u8], clx: &[u8]) -> Option<String> {
    let mut at = 0;
    while *clx.get(at)? == 1 {
        at += 3 + u16_at(clx, at + 1)? as usize;
    }
    if *clx.get(at)? != 2 {
        return None;
    }
    let len = u32_at(clx, at + 1)? as usize;
    let table = clx.get(at + 5..)?.get(..len)?;
    let count = len.checked_sub(4)? / 12;
    let mut text = String::new();
    for k in 0..count {
        let chars = u32_at(table, 4 * (k + 1))?.checked_sub(u32_at(table, 4 * k)?)? as usize;
        let place = u32_at(table, 4 * (count + 1) + 8 * k + 2)?;
        let start = (place & 0x3fff_ffff) as usize;
        if place & 0x4000_0000 != 0 {
            text.extend(word.get(start / 2..)?.get(..chars)?.iter().map(|&b| windows_1252(b)));
        } else {
            let bytes = word.get(start..)?.get(..chars.checked_mul(2)?)?;
            let units = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]));
            text.extend(char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}')));
        }
        if text.len() > MAX_TEXT {
            break;
        }
    }
    Some(text)
}

fn old_word(path: &Path, out: &mut Out) -> Option<()> {
    let mut file = cfb::open(path).ok()?;
    let mut stream = |name: &str| {
        let mut data = Vec::new();
        file.open_stream(name).ok()?.take(MAX_ENTRY).read_to_end(&mut data).ok()?;
        Some(data)
    };
    let word = stream("/WordDocument")?;
    let flags = u16_at(&word, 0x0a)?;
    // Otra cosa, o cifrado.
    if u16_at(&word, 0)? != 0xa5ec || flags & 0x0100 != 0 {
        return None;
    }
    let table = stream(if flags & 0x0200 != 0 { "/1Table" } else { "/0Table" })?;
    let (at, len) = (u32_at(&word, 0x01a2)? as usize, u32_at(&word, 0x01a6)? as usize);
    let text = pieces_of_text(&word, table.get(at..at.checked_add(len)?)?)?;

    // Lo que mide el cuerpo; detrás van las notas, las cabeceras y los pies.
    let body = u32_at(&word, 0x4c)? as usize;
    let (mut line, mut number, mut at) = (String::new(), 1, 0);
    // Los campos (un enlace, un número de página) llevan sus órdenes antes de lo que se ve.
    let mut fields: Vec<bool> = Vec::new();
    for c in text.chars().chain(['\r']) {
        at += c.len_utf16();
        match c {
            '\u{13}' => fields.push(true),
            '\u{14}' => fields.last_mut().into_iter().for_each(|orders| *orders = false),
            '\u{15}' => {
                fields.pop();
            }
            _ if fields.contains(&true) => {}
            // Fin de párrafo, de celda o de página.
            '\r' | '\u{7}' | '\u{c}' => {
                // Las marcas sueltas que no se ven no cuentan como párrafo.
                if !tidy(&line).is_empty() {
                    let outside = at > body;
                    if !out.push(Place::Paragraph(if outside { 0 } else { number }), &line) {
                        break;
                    }
                    number += 1;
                }
                line.clear();
            }
            c => line.push(c),
        }
    }
    Some(())
}

#[cfg(test)]
#[path = "doctext_tests.rs"]
mod tests;
