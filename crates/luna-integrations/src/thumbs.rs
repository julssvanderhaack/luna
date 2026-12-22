//! Las miniaturas (THB): la que tiene Windows y, cuando no sabe hacerla, la de Luna. La portada
//! de los cómics y de los libros (THB-21…23), la muestra de un tipo de letra (THB-24), la primera
//! página de un PDF (THB-19), los dibujos de líneas y la que llevan dentro los documentos.

use crate::{archive, images, office, video};
use image::RgbaImage;
use luna_core::bg::Task;
use luna_core::mime::{class_of, FileClass};
use luna_platform::ImageMode;
use resvg::tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};
use std::cmp::Ordering;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use ttf_parser::{name_id, Face};

/// Lo que se lee, como mucho, de una portada, y cuántas entradas del comprimido se miran.
const COVER: usize = 40 << 20;
const ENTRIES: usize = 5000;
/// Un tipo de letra más grande no se enseña.
const FONT: u64 = 64 << 20;

/// ¿Es un cómic? (THB-02)
pub fn is_comic(mime: &str) -> bool {
    matches!(mime, "application/vnd.comicbook+zip" | "application/vnd.comicbook-rar" | "application/x-cbz" | "application/x-cbr" | "application/x-cb7" | "application/x-cbt")
}

pub fn is_book(mime: &str) -> bool {
    mime == "application/epub+zip"
}

/// La miniatura de un archivo, de `side` píxeles como mucho. `local`: está entero en el equipo;
/// si solo está en la nube, nunca se descarga por esto (WIN32-11). Se llama desde un hilo.
pub fn make(path: &Path, mime: &str, side: u32, local: bool, task: &Task) -> Option<RgbaImage> {
    let class = class_of(mime);
    let special = is_comic(mime) || is_book(mime) || class == FileClass::Font;
    let root = luna_platform::thumbnail_cache_dir();
    if special && local {
        if let Some(img) = root.as_deref().and_then(|r| cache_get(r, path, side)) {
            return Some(img);
        }
        let made = match class {
            FileClass::Font => font_sample(path, side),
            _ => cover(path, mime, task).and_then(|bytes| picture(&bytes, side)),
        };
        if let (Some(r), Some(img)) = (root.as_deref(), &made) {
            cache_put(r, path, side, img);
        }
        if made.is_some() {
            return made;
        }
    }
    let from = |i: luna_platform::RgbaImage| RgbaImage::from_raw(i.width, i.height, i.pixels);
    if let Some(i) = luna_platform::shell_image(path, side, ImageMode::Thumbnail, local).and_then(from) {
        return Some(i);
    }
    if !local || task.is_cancelled() {
        return None;
    }
    if let Some(img) = root.as_deref().and_then(|r| cache_get(r, path, side)) {
        return Some(img);
    }
    let made = match class {
        FileClass::Image => images::open(path, (side, side)).map(|s| s.image),
        FileClass::Video => video::frame(path, (side, side), 0.0, task),
        _ if mime == "application/pdf" => luna_platform::pdf_raster(path, 0, (side, side)).and_then(from),
        _ if office::is_office(mime) => {
            office::thumbnail(path).map(|i| reduced(i.into(), side)).or_else(|| {
                if !office::has_pages(mime) { return None; }
                let cache = root.as_deref()?.parent()?;
                let pdf = office::convert(path, cache, task).ok()?;
                luna_platform::pdf_raster(&pdf, 0, (side, side)).and_then(from)
            })
        },
        _ => None,
    };
    if let (Some(r), Some(img)) = (root.as_deref(), &made) {
        cache_put(r, path, side, img);
    }
    made
}

/// Tamaño y modificación con precisión de la caché (THB-04).
fn revision(path: &Path) -> Option<(u64, u128)> {
    let info = std::fs::metadata(path).ok()?;
    Some((info.len(), info.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos()))
}

/// El fichero de la caché: md5 de la ruta (sin distinguir mayúsculas, como compara
/// Windows), la modificación y el lado pedido.
fn cache_file(root: &Path, path: &Path, revision: (u64, u128), side: u32) -> PathBuf {
    use md5::Digest as _;
    let mut h = md5::Md5::new();
    h.update(luna_core::places::path_key(path).as_bytes());
    root.join(format!("{:x}_{}_{}_{side}.png", h.finalize(), revision.0, revision.1))
}

/// Una miniatura ya disponible para mostrar mientras se lee la vista previa grande.
pub fn cached_preview(path: &Path) -> Option<RgbaImage> {
    let root = luna_platform::thumbnail_cache_dir()?;
    [512, 256, 96].into_iter().find_map(|side| cache_get(&root, path, side))
}

/// La miniatura ya hecha, si sigue valiendo para este archivo. Si solo la hay más grande, se
/// reduce y se guarda: cuesta mucho menos que volver a leer la foto, el vídeo o el documento.
fn cache_get(root: &Path, path: &Path, side: u32) -> Option<RgbaImage> {
    let revision = revision(path)?;
    if let Some(img) = cache_read(&cache_file(root, path, revision, side), side) {
        return Some(img);
    }
    let img = [256, 512].into_iter().filter(|s| *s > side).find_map(|s| cache_read(&cache_file(root, path, revision, s), side))?;
    cache_put(root, path, side, &img);
    Some(img)
}

fn cache_read(file: &Path, side: u32) -> Option<RgbaImage> {
    let mut r = image::ImageReader::open(file).ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 << 20);
    r.limits(limits);
    Some(reduced(r.decode().ok()?, side))
}

/// Guarda la miniatura recién hecha (temporal y renombrar: nadie ve una a medias).
fn cache_put(root: &Path, path: &Path, side: u32, img: &RgbaImage) {
    let Some(revision) = revision(path) else { return };
    if std::fs::create_dir_all(root).is_err() {
        return;
    }
    let file = cache_file(root, path, revision, side);
    if file.exists() {
        return;
    }
    use image::ImageEncoder as _;
    let mut buf = Vec::new();
    let enc = image::codecs::png::PngEncoder::new(&mut buf);
    if enc.write_image(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8).is_err() {
        return;
    }
    use std::sync::atomic::{AtomicU64, Ordering};
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let id = WRITES.fetch_add(1, Ordering::Relaxed);
    let tmp = file.with_extension(format!("tmp{}-{id}", std::process::id()));
    if std::fs::write(&tmp, &buf).is_ok() {
        let _ = std::fs::rename(&tmp, &file);
        let _ = std::fs::remove_file(&tmp);
    }
    if id % 64 == 0 {
        trim_cache(root);
    }
}

fn trim_cache(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    let mut files: Vec<_> = entries.flatten().filter_map(|entry| {
        let path = entry.path();
        if path.extension()?.to_str()? != "png" { return None; }
        let m = entry.metadata().ok()?;
        Some((m.modified().ok()?, m.len(), path))
    }).collect();
    let mut bytes: u64 = files.iter().map(|(_, size, _)| *size).sum();
    const LIMIT: u64 = 192 << 20;
    if bytes <= LIMIT { return; }
    files.sort_unstable();
    for (_, size, path) in files {
        if std::fs::remove_file(path).is_ok() { bytes -= size; }
        if bytes <= LIMIT { break; }
    }
}

/// Reducida para que quepa en un cuadrado de ese lado; nunca ampliada.
fn reduced(i: image::DynamicImage, side: u32) -> RgbaImage {
    if i.width() <= side && i.height() <= side { i.into_rgba8() } else { i.thumbnail(side, side).into_rgba8() }
}

fn picture(bytes: &[u8], side: u32) -> Option<RgbaImage> {
    let mut r = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    // Una imagen que dice medir una barbaridad no se lleva toda la memoria.
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 << 20);
    r.limits(limits);
    Some(reduced(r.decode().ok()?, side))
}

// ---------------------------------------------------------------------------------------------
// Cómics y libros
// ---------------------------------------------------------------------------------------------

/// La imagen de la portada, tal como está dentro del archivo.
pub fn cover(path: &Path, mime: &str, task: &Task) -> Option<Vec<u8>> {
    let read = |inner: &str, max: usize| archive::read_member(path, inner, max, task);
    let pictures = || -> Vec<String> {
        let list = archive::list(path, ENTRIES, task).map(|l| l.entries).unwrap_or_default();
        list.into_iter().filter(|e| !e.is_dir && !e.encrypted && is_picture(&e.path) && !e.path.contains("__MACOSX")).map(|e| e.path).collect()
    };
    if !is_book(mime) {
        return read(pictures().iter().min_by(|a, b| natural(a, b))?, COVER);
    }
    let text = |inner: &str, max: usize| read(inner, max).map(|b| String::from_utf8_lossy(&b).into_owned());
    let named = text("META-INF/container.xml", 1 << 20).and_then(|c| package_of(&c)).and_then(|opf| cover_of(&opf, &text(&opf, 4 << 20)?));
    if let Some(bytes) = named.filter(|n| is_picture(n)).and_then(|n| read(&n, COVER)) {
        return Some(bytes);
    }
    // No dice cuál es (o no está): la que se llame así o, si no, la primera.
    let all = pictures();
    read(all.iter().find(|n| n.to_lowercase().contains("cover")).or(all.first())?, COVER)
}

fn is_picture(name: &str) -> bool {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    ["jpg", "jpeg", "png", "webp", "gif", "bmp", "avif", "jxl"].contains(&ext.as_str())
}

/// El orden de las páginas (THB-22): `page2` antes que `page10`, en cualquier idioma.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        let (x, y) = match (a.chars().next(), b.chars().next()) {
            (Some(x), Some(y)) => (x, y),
            (x, y) => return x.is_some().cmp(&y.is_some()),
        };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let split = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let (i, j) = (split(a), split(b));
            let (n, m) = (a[..i].trim_start_matches('0'), b[..j].trim_start_matches('0'));
            let by = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
            if by != Ordering::Equal {
                return by;
            }
            (a, b) = (&a[i..], &b[j..]);
        } else {
            let by = x.to_lowercase().cmp(y.to_lowercase());
            if by != Ordering::Equal {
                return by;
            }
            (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]);
        }
    }
}

fn xml(text: &str) -> Option<roxmltree::Document<'_>> {
    roxmltree::Document::parse_with_options(text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).ok()
}

/// Dónde está, dentro del libro, el archivo que lo describe.
fn package_of(container: &str) -> Option<String> {
    let doc = xml(container)?;
    let root = doc.descendants().find(|n| n.tag_name().name() == "rootfile")?;
    root.attribute("full-path").filter(|p| !p.is_empty()).map(str::to_string)
}

/// La portada que dice ese archivo, `opf`: la marcada como tal o, en los libros antiguos, la del
/// «meta» `cover`.
fn cover_of(opf: &str, text: &str) -> Option<String> {
    let doc = xml(text)?;
    let named = |name: &'static str| doc.descendants().filter(move |n| n.tag_name().name() == name);
    let marked = named("item").find(|n| n.attribute("properties").is_some_and(|p| p.split_whitespace().any(|p| p == "cover-image")));
    let item = marked.or_else(|| {
        let id = named("meta").find(|n| n.attribute("name") == Some("cover"))?.attribute("content")?;
        named("item").find(|n| n.attribute("id") == Some(id))
    })?;
    let dir = opf.rsplit_once('/').map_or("", |x| x.0);
    let mut parts: Vec<&str> = Vec::new();
    let full = format!("{dir}/{}", unescape(item.attribute("href")?));
    for p in full.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

/// `%20` y los demás, como letras.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = |at: usize| b.get(at).and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------------------------------------
// Tipos de letra
// ---------------------------------------------------------------------------------------------

/// «Aa» y su nombre, escritos con él, en una tarjeta clara (THB-24).
/// La muestra de un tipo de letra: sus iniciales grandes y el nombre de la familia (THB-24).
/// Pública también para la vista previa (PRV), que la enseña a mayor tamaño.
pub fn font_sample(path: &Path, side: u32) -> Option<RgbaImage> {
    let path = luna_platform::long_path(path);
    if std::fs::metadata(&path).ok()?.len() > FONT {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let face = Face::parse(&bytes, 0).ok()?;
    let k = side as f32 / 256.0;
    let mut pm = Pixmap::new(side, side)?;
    pm.fill(Color::from_rgba8(0xf6, 0xf5, 0xf1, 255));
    // Las de símbolos no tienen letras: se enseñan los dos primeros que tengan.
    let has = |c: char| face.glyph_index(c).is_some_and(|g| face.glyph_bounding_box(g).is_some());
    let sample: String = if "Aa".chars().all(has) { "Aa".into() } else { some_glyphs(&face).into_iter().filter(|c| has(*c)).take(2).collect() };
    if sample.is_empty() {
        return None;
    }
    let big = Letters::new(&face, 117.0 * k);
    // Si es muy ancha, más pequeña, para que no se salga.
    let big = Letters::new(&face, 117.0 * k * (240.0 * k / big.width(&sample).max(1.0)).min(1.0));
    big.draw(&mut pm, &sample, 128.0 * k, 92.0 * k, Color::from_rgba8(0x22, 0x22, 0x22, 255));
    let name = family(&face).unwrap_or_default();
    if !name.is_empty() && name.chars().all(|c| c == ' ' || has(c)) {
        let small = Letters::new(&face, 23.0 * k);
        let lines = small.lines(&name, 224.0 * k);
        for (i, l) in lines.iter().enumerate() {
            let y = (184.0 + 51.0 / 2.0) * k + (i as f32 - (lines.len() as f32 - 1.0) / 2.0) * 25.0 * k;
            small.draw(&mut pm, l, 128.0 * k, y, Color::from_rgba8(0x55, 0x55, 0x55, 255));
        }
    }
    RgbaImage::from_raw(side, side, pm.take())
}

/// Las primeras letras que trae.
fn some_glyphs(face: &Face) -> Vec<char> {
    let mut all = Vec::new();
    for t in face.tables().cmap.iter().flat_map(|c| c.subtables).filter(|t| t.is_unicode()) {
        t.codepoints(|c| {
            if let Some(c) = char::from_u32(c).filter(|c| !c.is_whitespace() && !c.is_control() && all.len() < 200) {
                all.push(c);
            }
        });
    }
    all
}

/// El nombre de la familia: el de verdad antes que el que se le da a programas antiguos, y en
/// inglés si lo hay.
fn family(face: &Face) -> Option<String> {
    [name_id::TYPOGRAPHIC_FAMILY, name_id::FAMILY].iter().find_map(|id| {
        let names = || face.names().into_iter().filter(|n| n.name_id == *id);
        names().find(|n| n.language_id == 0x0409).and_then(|n| n.to_string()).or_else(|| names().find_map(|n| n.to_string())).filter(|s| !s.trim().is_empty())
    })
}

/// Un tipo de letra a un tamaño.
struct Letters<'a> {
    face: &'a Face<'a>,
    k: f32,
}

impl<'a> Letters<'a> {
    fn new(face: &'a Face<'a>, px: f32) -> Letters<'a> {
        Letters { face, k: px / f32::from(face.units_per_em()) }
    }

    fn width(&self, text: &str) -> f32 {
        text.chars().filter_map(|c| self.face.glyph_hor_advance(self.face.glyph_index(c)?)).map(|w| f32::from(w) * self.k).sum()
    }

    /// Escribe `text` con el centro en (`x`, `y`).
    fn draw(&self, pm: &mut Pixmap, text: &str, x: f32, y: f32, color: Color) {
        let middle = f32::from(self.face.ascender()) + f32::from(self.face.descender());
        let mut pen = Pen { path: PathBuilder::new(), k: self.k, x: x - self.width(text) / 2.0, y: y + middle / 2.0 * self.k };
        for g in text.chars().filter_map(|c| self.face.glyph_index(c)) {
            self.face.outline_glyph(g, &mut pen);
            pen.x += f32::from(self.face.glyph_hor_advance(g).unwrap_or(0)) * self.k;
        }
        let Some(path) = pen.path.finish() else { return };
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(color);
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    /// `text` en dos líneas como mucho, cortado con «…» si no cabe.
    fn lines(&self, text: &str, max: f32) -> Vec<String> {
        let mut lines = vec![String::new()];
        for word in text.split_whitespace() {
            let last = lines.last_mut().expect("siempre hay una");
            let longer = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
            if last.is_empty() || self.width(&longer) <= max || lines.len() == 2 {
                *lines.last_mut().expect("siempre hay una") = longer;
            } else {
                lines.push(word.to_string());
            }
        }
        let dots = if self.face.glyph_index('…').is_some() { "…" } else { "..." };
        for l in &mut lines {
            if self.width(l) > max {
                while !l.is_empty() && self.width(l) + self.width(dots) > max {
                    l.pop();
                }
                l.push_str(dots);
            }
        }
        lines
    }
}

/// Pasa el contorno de una letra a un dibujo: el de la letra crece hacia arriba.
struct Pen {
    path: PathBuilder,
    k: f32,
    x: f32,
    y: f32,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.k, self.y - y * self.k)
    }
}

impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.line_to(x, y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        let ((a, b), (x, y)) = (self.at(a, b), self.at(x, y));
        self.path.quad_to(a, b, x, y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        let ((a, b), (c, d), (x, y)) = (self.at(a, b), self.at(c, d), self.at(x, y));
        self.path.cubic_to(a, b, c, d, x, y);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba};
    use std::io::Write;
    use std::path::PathBuf;

    const RED: [u8; 4] = [200, 10, 10, 255];
    const BLUE: [u8; 4] = [10, 10, 200, 255];

    fn png(color: [u8; 4]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        RgbaImage::from_pixel(600, 900, Rgba(color)).write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn zipped(dir: &Path, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let p = dir.join(name);
        let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        for (name, data) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
        p
    }

    /// La miniatura es la de ese color, reducida y sin deformar.
    fn is(path: &Path, color: [u8; 4]) {
        let mime = luna_core::mime::from_name(&path.file_name().unwrap().to_string_lossy());
        let i = make(path, mime, 256, true, &Task::default()).expect("hay portada");
        assert_eq!((i.dimensions(), i.get_pixel(80, 80).0), ((171, 256), color), "{}", path.display());
    }

    #[test]
    fn thb_22_el_orden_de_las_paginas() {
        let mut v = ["page10.png", "b/1.png", "Page2.png", "page02b.png", "page1.png", "page", "ñu.png", "a.png"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["a.png", "b/1.png", "page", "page1.png", "Page2.png", "page02b.png", "page10.png", "ñu.png"]);
        assert_eq!((natural("007", "7"), natural("", "a"), natural("12345678901234567890123", "9")), (Ordering::Equal, Ordering::Less, Ordering::Greater));
    }

    #[test]
    fn thb_21_la_primera_pagina_de_un_comic() {
        let d = tempfile::tempdir().unwrap();
        let (red, blue) = (png(RED), png(BLUE));
        let pages: [(&str, &[u8]); 5] = [("notas.txt", b"hola"), ("tomo/10.png", &blue), ("__MACOSX/tomo/1.png", &blue), ("tomo/2.PNG", &red), ("tomo/3.png", &blue)];
        is(&zipped(d.path(), "a.cbz", &pages), RED);
        // Y en un tar.
        let p = d.path().join("a.cbt");
        let mut t = tar::Builder::new(std::fs::File::create(&p).unwrap());
        for (name, data) in [("2.png", &blue), ("1.png", &red)] {
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_cksum();
            t.append_data(&mut h, name, &data[..]).unwrap();
        }
        t.finish().unwrap();
        drop(t);
        is(&p, RED);
        // Sin páginas, o sin ser un cómic, no hay portada.
        let no = |p: &Path| cover(p, "application/vnd.comicbook+zip", &Task::default()).is_none();
        assert!(no(&zipped(d.path(), "b.cbz", &[("notas.txt", b"hola")])));
        std::fs::write(d.path().join("c.cbz"), b"nada").unwrap();
        assert!(no(&d.path().join("c.cbz")) && no(&d.path().join("no existe.cbz")));
    }

    #[test]
    fn thb_23_la_portada_de_un_libro() {
        let d = tempfile::tempdir().unwrap();
        let (red, blue) = (png(RED), png(BLUE));
        let container = br#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/x/libro.opf"/></rootfiles></container>"#;
        let opf = |inside: &str| format!("<?xml version=\"1.0\"?>\n<!DOCTYPE package>\n<package xmlns=\"http://www.idpf.org/2007/opf\">{inside}</package>");
        let book = |name: &str, inside: &str| {
            let opf = opf(inside);
            zipped(d.path(), name, &[("a.png", &blue), ("META-INF/container.xml", container), ("OEBPS/x/libro.opf", opf.as_bytes()), ("OEBPS/img/la portada.png", &red)])
        };
        // La marcada, con la ruta respecto a la del archivo que lo dice.
        is(&book("1.epub", r#"<manifest><item id="a" href="../../a.png"/><item id="b" properties="svg cover-image" href="../img/la%20portada.png"/></manifest>"#), RED);
        // Como la dicen los antiguos.
        is(&book("2.epub", r#"<metadata><meta name="cover" content="b"/></metadata><manifest><item id="a" href="../../a.png"/><item id="b" href="../img/la%20portada.png"/></manifest>"#), RED);
        // No lo dice, o lo dice mal: la primera.
        is(&book("3.epub", "<manifest/>"), BLUE);
        is(&book("4.epub", r#"<manifest><item properties="cover-image" href="../../../../no está.png"/></manifest>"#), BLUE);
        is(&book("5.epub", r#"<manifest><item properties="cover-image" href="portada.xhtml"/></manifest>"#), BLUE);
        // O la que se llame así.
        is(&zipped(d.path(), "6.epub", &[("a.png", &blue), ("img/Cover.png", &red), ("META-INF/container.xml", b"<roto")]), RED);
    }

    #[test]
    #[cfg(windows)]
    fn thb_24_la_muestra_de_una_letra() {
        let fonts = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("Fonts");
        let i = make(&fonts.join("arial.ttf"), "font/ttf", 256, true, &Task::default()).unwrap();
        assert_eq!((i.dimensions(), i.get_pixel(2, 2).0), ((256, 256), [0xf6, 0xf5, 0xf1, 255]));
        // Las filas en las que hay tinta: las letras grandes arriba y el nombre debajo, centrados.
        let ink = |rows: std::ops::Range<u32>| {
            let dark: Vec<(u32, u32)> = rows.flat_map(|y| (0..256).map(move |x| (x, y))).filter(|(x, y)| i.get_pixel(*x, *y).0[0] < 0xa0).collect();
            let side = |v: Vec<u32>| (*v.iter().min().unwrap(), *v.iter().max().unwrap());
            (side(dark.iter().map(|p| p.0).collect()), side(dark.iter().map(|p| p.1).collect()))
        };
        let ((l, r), (t, b)) = ink(0..184);
        assert!((l as i32 - (255 - r) as i32).abs() < 12 && r - l > 100 && t > 30 && b < 150, "{l} {r} {t} {b}");
        let ((l, r), (t, b)) = ink(184..256);
        assert!((l as i32 - (255 - r) as i32).abs() < 12 && r - l > 30 && t > 190 && b < 235, "{l} {r} {t} {b}");
        // Un archivo que no lo es.
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.ttf"), b"no es una letra").unwrap();
        assert!(font_sample(&d.path().join("a.ttf"), 256).is_none());
    }

    #[test]
    #[cfg(windows)]
    fn el_nombre_en_dos_lineas_como_mucho() {
        let fonts = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("Fonts");
        let bytes = std::fs::read(fonts.join("arial.ttf")).unwrap();
        let face = Face::parse(&bytes, 0).unwrap();
        let l = Letters::new(&face, 23.0);
        assert_eq!(family(&face).as_deref(), Some("Arial"));
        assert_eq!(l.lines("Arial", 224.0), ["Arial"]);
        assert_eq!(l.lines("Una letra de nombre largo", 224.0), ["Una letra de nombre", "largo"]);
        let long = l.lines("Una letra con un nombre que no se acaba nunca jamás", 224.0);
        assert!(long.len() == 2 && long[1].ends_with('…') && long.iter().all(|x| l.width(x) <= 224.0), "{long:?}");
        let word = l.lines("Supercalifragilisticoespialidoso", 224.0);
        assert!(word.len() == 1 && word[0].ends_with('…') && l.width(&word[0]) <= 224.0, "{word:?}");
    }

    /// Lo que Windows no sabe hacer lo hace Luna; y lo que no está en el equipo, no se lee.
    #[test]
    fn con_windows_o_sin_el() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.svg");
        std::fs::write(&p, r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#c80a0a"/></svg>"##).unwrap();
        assert!(make(&p, "image/svg+xml", 96, true, &Task::default()).is_some());
        let p = zipped(d.path(), "a.odt", &[("mimetype", b"application/vnd.oasis.opendocument.text"), ("Thumbnails/thumbnail.png", &png(RED))]);
        assert!(make(&p, "application/vnd.oasis.opendocument.text", 96, true, &Task::default()).is_some());
        let p = zipped(d.path(), "b.cbz", &[("1.png", &png(RED))]);
        assert!(make(&p, "application/vnd.comicbook+zip", 96, false, &Task::default()).is_none());
    }

    /// La caché guarda y devuelve la misma miniatura; otra modificación, otro nombre.
    #[test]
    fn la_cache_guarda_y_devuelve() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.txt");
        std::fs::write(&src, b"hola").unwrap();
        let root = d.path().join("cache");
        let mtime = revision(&src).unwrap();
        let changed = (mtime.0, mtime.1 + 1);
        assert_ne!(cache_file(&root, &src, mtime, 96), cache_file(&root, &src, changed, 96));
        assert_ne!(cache_file(&root, &src, mtime, 96), cache_file(&root, &src, mtime, 48));
        assert!(cache_get(&root, &src, 96).is_none());
        let img = RgbaImage::from_pixel(4, 3, image::Rgba([200u8, 10, 30, 255]));
        cache_put(&root, &src, 96, &img);
        let got = cache_get(&root, &src, 96).expect("recién guardada");
        assert_eq!((got.width(), got.height()), (4, 3));
        assert_eq!(got.get_pixel(1, 1).0, [200, 10, 30, 255]);
    }
}
