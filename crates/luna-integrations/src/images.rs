//! Girar, reducir y convertir imágenes (PAN-93 y PAN-94), sin programas de fuera. De una en una,
//! y nunca se escribe encima de otra cosa: las copias buscan un nombre libre.

use image::codecs::gif::{GifDecoder, GifEncoder, Repeat};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngDecoder, PngEncoder};
use image::codecs::webp::WebPDecoder;
use image::imageops::FilterType;
use image::metadata::{LoopCount, Orientation};
use image::{AnimationDecoder, DynamicImage, ExtendedColorType, Frame, GrayImage, ImageDecoder, ImageEncoder, ImageError, ImageFormat, ImageReader, RgbImage, RgbaImage};
use luna_core::bg::Task;
use luna_core::i18n::tr;
use luna_core::names;
use std::fs;
use std::io::{BufReader, Cursor, Write};
use std::path::{Path, PathBuf};

/// Qué se hace con cada imagen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Un cuarto de vuelta, en el propio archivo.
    Rotate { right: bool },
    /// En una copia: que no pase de estos píxeles de lado…
    Fit(u32),
    /// …o la mitad.
    Half,
    /// En una copia, en otro formato.
    Convert(Kind),
}

/// Los formatos a los que se convierte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Jpg,
    Png,
    Webp,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Jpg, Kind::Png, Kind::Webp];

    pub fn extension(self) -> &'static str {
        match self {
            Kind::Jpg => "jpg",
            Kind::Png => "png",
            Kind::Webp => "webp",
        }
    }

    /// ¿Es ya de este formato? (por la extensión)
    pub fn is(self, path: &Path) -> bool {
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        ext == self.extension() || (self == Kind::Jpg && ["jpeg", "jpe", "jfif"].contains(&ext.as_str()))
    }

    fn format(self) -> ImageFormat {
        match self {
            Kind::Jpg => ImageFormat::Jpeg,
            Kind::Png => ImageFormat::Png,
            Kind::Webp => ImageFormat::WebP,
        }
    }
}

/// Cómo ha ido: las copias nuevas, cuántas han salido bien y qué ha pasado con las demás.
#[derive(Debug, Default)]
pub struct Edited {
    pub created: Vec<PathBuf>,
    pub done: usize,
    pub errors: Vec<String>,
}

/// Hace `what` con cada imagen; al convertir se salta las que ya son de ese formato.
pub fn edit(paths: &[PathBuf], what: Edit, task: &Task) -> Edited {
    let todo: Vec<&PathBuf> = paths.iter().filter(|p| !matches!(what, Edit::Convert(k) if k.is(p))).collect();
    task.set_total(todo.len() as u64);
    let mut out = Edited::default();
    for p in todo {
        if task.is_cancelled() {
            break;
        }
        let one = match what {
            Edit::Rotate { right } => rotate(p, right).map(|()| None),
            _ => copy(p, what).map(Some),
        };
        match one {
            Ok(new) => {
                out.created.extend(new);
                out.done += 1;
            }
            Err(why) => out.errors.push(format!("{}: {why}", p.file_name().unwrap_or_default().to_string_lossy())),
        }
        task.add(1);
    }
    out
}

fn io(e: std::io::Error) -> String {
    luna_platform::io_error_text(&e)
}

fn why(e: ImageError) -> String {
    match e {
        ImageError::IoError(e) if e.kind() != std::io::ErrorKind::UnexpectedEof => io(e),
        ImageError::Limits(_) => tr("La imagen es demasiado grande."),
        ImageError::Encoding(_) | ImageError::Parameter(_) => tr("No se puede guardar así la imagen."),
        ImageError::Unsupported(_) => tr("Formato de imagen desconocido."),
        _ => tr("El archivo está dañado o no es una imagen."),
    }
}

// ---------------------------------------------------------------------------------------------
// Leer
// ---------------------------------------------------------------------------------------------

/// Una imagen leída, ya derecha, con lo que la acompaña en el archivo.
struct Picture {
    image: DynamicImage,
    /// Su perfil de color.
    icc: Option<Vec<u8>>,
    exif: Option<Vec<u8>>,
    /// Qué era; sin nada, algo que solo sabe leer Windows.
    format: Option<ImageFormat>,
    /// Se guardó con pérdida: volver a hacerlo no la estropea más de lo que se nota.
    lossy: bool,
}

/// Con qué se lee; `None` de formato si no se reconoce por lo que tiene dentro ni por el nombre.
fn reader(path: &Path) -> Result<ImageReader<BufReader<fs::File>>, ImageError> {
    let mut r = ImageReader::open(luna_platform::long_path(path))?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(2 << 30);
    r.limits(limits);
    Ok(r)
}

fn read(path: &Path) -> Result<Picture, String> {
    let known = || -> Result<Picture, ImageError> {
        let r = reader(path)?;
        let format = r.format();
        let mut d = r.into_decoder()?;
        let turn = d.orientation().unwrap_or(Orientation::NoTransforms);
        let (icc, mut exif) = (d.icc_profile().ok().flatten(), d.exif_metadata().ok().flatten());
        let mut image = DynamicImage::from_decoder(d)?;
        image.apply_orientation(turn);
        if let Some(mut t) = exif.as_mut().and_then(Tiff::new) {
            t.upright();
        }
        let lossy = match format {
            Some(ImageFormat::Jpeg) => true,
            Some(ImageFormat::WebP) => !fs::read(luna_platform::long_path(path)).is_ok_and(|b| riff(&b).iter().any(|c| c.0 == *b"VP8L")),
            _ => false,
        };
        Ok(Picture { image, icc, exif, format, lossy })
    };
    known().or_else(|e| {
        // Lo que no se conoce, o no del todo, puede que Windows sepa leerlo.
        let d = luna_platform::decode_image(path, 0).ok_or_else(|| why(e))?;
        let px = RgbaImage::from_raw(d.image.width, d.image.height, d.image.pixels).unwrap_or_default();
        Ok(Picture { image: px.into(), icc: None, exif: None, format: None, lossy: true })
    })
}

/// ¿Se mueve? (y guardarla como una imagen suelta la dejaría quieta)
fn animated(path: &Path, format: Option<ImageFormat>) -> bool {
    let Ok(f) = fs::File::open(luna_platform::long_path(path)) else { return false };
    let f = BufReader::new(f);
    match format {
        Some(ImageFormat::Png) => PngDecoder::new(f).and_then(|d| d.is_apng()).unwrap_or(false),
        Some(ImageFormat::WebP) => WebPDecoder::new(f).is_ok_and(|d| d.has_animation()),
        _ => false,
    }
}

// ---------------------------------------------------------------------------------------------
// Mirarlas
// ---------------------------------------------------------------------------------------------

/// Una imagen lista para pintar, y lo que mide la de verdad (ya derecha).
pub struct Shown {
    pub image: RgbaImage,
    pub full: (u32, u32),
}

/// Los dibujos hechos de líneas: no tienen puntos, así que se pintan al tamaño que haga falta.
fn is_vector(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["svg", "svgz"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn vector(path: &Path) -> Option<resvg::usvg::Tree> {
    use resvg::usvg::{fontdb::Database, ImageHrefResolver, Options, Tree};
    static FONTS: std::sync::OnceLock<std::sync::Arc<Database>> = std::sync::OnceLock::new();
    let bytes = fs::read(luna_platform::long_path(path)).ok()?;
    // Las imágenes que lleve dentro, sí; las de fuera, no: podrían estar en otro equipo.
    let inside = ImageHrefResolver { resolve_data: ImageHrefResolver::default_data_resolver(), resolve_string: Box::new(|_, _| None) };
    let mut options = Options { image_href_resolver: inside, ..Default::default() };
    if bytes.starts_with(&[0x1f, 0x8b]) || bytes.windows(5).any(|w| w == b"<text") {
        // Buscar los tipos de letra tarda, y casi ninguno los lleva.
        options.fontdb = FONTS
            .get_or_init(|| {
                let mut db = Database::new();
                db.load_system_fonts();
                db.into()
            })
            .clone();
    }
    Tree::from_data(&bytes, &options).ok()
}

fn draw_vector(path: &Path, fit: (u32, u32)) -> Option<Shown> {
    let tree = vector(path)?;
    let size = tree.size();
    let k = (fit.0 as f32 / size.width()).min(fit.1 as f32 / size.height());
    let (w, h) = ((size.width() * k).round().max(1.0) as u32, (size.height() * k).round().max(1.0) as u32);
    let mut pm = resvg::tiny_skia::Pixmap::new(w, h)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(k, k), &mut pm.as_mut());
    let px = pm.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    Some(Shown { image: RgbaImage::from_raw(w, h, px)?, full: (size.width().round() as u32, size.height().round() as u32) })
}

/// Las fotos grandes se descodifican a escala antes de materializar sus píxeles.
#[cfg(not(windows))]
fn jpeg_preview(path: &Path, fit: (u32, u32)) -> Option<Shown> {
    use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    use zune_jpeg::{JpegDecoder, JpegScale};
    let path = luna_platform::long_path(path);
    if fs::metadata(&path).ok()?.len() > 64 << 20 { return None; }
    let bytes = fs::read(path).ok()?;
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes.as_slice()), options);
    decoder.decode_headers().ok()?;
    let info = decoder.info()?;
    let turn = decoder.exif().and_then(|bytes| Orientation::from_exif_chunk(bytes)).unwrap_or(Orientation::NoTransforms);
    let swap = matches!(turn, Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH);
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    let full = if swap { (h, w) } else { (w, h) };
    let need = (f64::from(fit.0) / f64::from(full.0)).min(f64::from(fit.1) / f64::from(full.1));
    let scale = [JpegScale::Eighth, JpegScale::Quarter, JpegScale::Half, JpegScale::ThreeQuarters, JpegScale::SevenEighths]
        .into_iter().find(|s| s.numerator() as f64 / s.denominator() as f64 >= need)?;
    let (w, h) = decoder.scaled_dimensions(scale)?;
    let bytes = decoder.scaled_output_buffer_size(scale)?;
    if bytes > 128 << 20 { return None; }
    let mut pixels = vec![0; bytes];
    decoder.decode_scaled_into(scale, &mut pixels).ok()?;
    let mut image = DynamicImage::ImageRgba8(RgbaImage::from_raw(w as u32, h as u32, pixels)?);
    image.apply_orientation(turn);
    let image = image.thumbnail(fit.0.max(1), fit.1.max(1)).into_rgba8();
    Some(Shown { image, full })
}

/// Lee la imagen, ya derecha y reducida para que quepa en `fit` (nunca ampliada, salvo los
/// dibujos de líneas); `None` si no se puede.
pub fn open(path: &Path, fit: (u32, u32)) -> Option<Shown> {
    if is_vector(path) {
        return draw_vector(path, fit);
    }
    #[cfg(not(windows))]
    {
        let input = reader(path).ok()?;
        if input.format() == Some(ImageFormat::Jpeg) {
            if let Some(photo) = jpeg_preview(path, fit) {
                return Some(photo);
            }
        }
        let mut decoder = input.into_decoder().ok()?;
        let orientation = decoder.orientation().ok();
        let mut image = DynamicImage::from_decoder(decoder).ok()?;
        if let Some(orientation) = orientation {
            image.apply_orientation(orientation);
        }
        let full = (image.width(), image.height());
        if full.0 > fit.0 || full.1 > fit.1 {
            image = image.thumbnail(fit.0.max(1), fit.1.max(1));
        }
        Some(Shown { image: image.into_rgba8(), full })
    }
    #[cfg(windows)]
    {
    // Windows reduce las fotos mientras las lee, que es mucho más rápido. Pero de un icono coge
    // el primero que lleve, y de un GIF animado, el primer trozo.
    let ours = reader(path).ok().and_then(|r| r.format()).is_some_and(|f| matches!(f, ImageFormat::Gif | ImageFormat::Ico));
    let (image, full) = (!ours)
        .then(|| luna_platform::decode_image(path, fit.0.max(fit.1)))
        .flatten()
        .and_then(|d| Some((DynamicImage::from(RgbaImage::from_raw(d.image.width, d.image.height, d.image.pixels)?), d.full)))
        .or_else(|| read(path).ok().map(|p| { let full = (p.image.width(), p.image.height()); (p.image, full) }))?;
    let k = (f64::from(fit.0) / f64::from(full.0)).min(f64::from(fit.1) / f64::from(full.1));
    let size = |v: u32| ((f64::from(v) * k).round() as u32).max(1);
    let image = if k < 1.0 { resize(image, (size(full.0), size(full.1))) } else { image };
    Some(Shown { image: image.into_rgba8(), full })
    }
}

/// Lo que dice una imagen de sí misma, sin leerla entera.
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    /// «JPEG», «PNG»…
    pub format: String,
    /// Como se ve: ya derecha.
    pub size: (u32, u32),
    /// Cuántas imágenes tiene, si se mueve; si no, 1.
    pub frames: usize,
}

pub fn header(path: &Path) -> Option<Header> {
    let by_name = || path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
    if is_vector(path) {
        let size = vector(path)?.size();
        return Some(Header { format: "SVG".into(), size: (size.width().round() as u32, size.height().round() as u32), frames: 1 });
    }
    let known = || {
        let r = reader(path).ok()?;
        let format = r.format()?;
        let mut d = r.into_decoder().ok()?;
        let side = d.orientation().is_ok_and(|o| o.to_exif() >= 5);
        Some((format!("{format:?}").to_uppercase(), d.dimensions(), side, frames(path, format)))
    };
    let (format, (w, h), side, frames) = known().or_else(|| luna_platform::image_size(path).map(|(size, o)| (by_name(), size, o >= 5, 1)))?;
    Some(Header { format, size: if side { (h, w) } else { (w, h) }, frames })
}

/// Cuántas imágenes tiene una que se mueve; 1 si no.
fn frames(path: &Path, format: ImageFormat) -> usize {
    let bytes = || fs::read(luna_platform::long_path(path)).unwrap_or_default();
    let n = match format {
        ImageFormat::Gif => gif_count(&bytes()),
        ImageFormat::WebP => riff(&bytes()).iter().filter(|c| c.0 == *b"ANMF").count(),
        ImageFormat::Png => fs::File::open(luna_platform::long_path(path)).ok().and_then(|f| PngDecoder::new(BufReader::new(f)).ok()?.apng().ok()).map_or(0, |d| d.into_frames().count()),
        _ => 1,
    };
    n.max(1)
}

/// Cuenta las imágenes de un GIF saltando de trozo en trozo, sin descomprimir ninguna.
fn gif_count(b: &[u8]) -> usize {
    let table = |flags: u8| if flags & 0x80 != 0 { 3usize << ((flags & 7) + 1) } else { 0 };
    let Some(flags) = b.get(10) else { return 0 };
    let (mut at, mut n) = (13 + table(*flags), 0);
    // Los datos van en trozos, cada uno con lo que mide delante; el último mide cero.
    let blocks = |mut at: usize| loop {
        match b.get(at) {
            Some(0) | None => return at + 1,
            Some(len) => at += 1 + usize::from(*len),
        }
    };
    while let Some(kind) = b.get(at) {
        at = match kind {
            0x21 => blocks(at + 2),
            0x2C => {
                n += 1;
                let Some(flags) = b.get(at + 9) else { break };
                blocks(at + 11 + table(*flags))
            }
            _ => break,
        };
    }
    n
}

// ---------------------------------------------------------------------------------------------
// Girar
// ---------------------------------------------------------------------------------------------

/// Gira la imagen en su propio archivo. Las fotos (y los TIFF) no pierden nada: solo cambia su
/// marca de orientación.
fn rotate(path: &Path, right: bool) -> Result<(), String> {
    let format = reader(path).map_err(why)?.format();
    let marked = match format {
        Some(ImageFormat::Jpeg) => turn_jpeg(&fs::read(luna_platform::long_path(path)).map_err(io)?, right),
        Some(ImageFormat::Tiff) => {
            let mut bytes = fs::read(luna_platform::long_path(path)).map_err(io)?;
            Tiff::new(&mut bytes).and_then(|mut t| t.turn(right)).map(|()| bytes)
        }
        _ => None,
    };
    let bytes = match marked {
        Some(b) => b,
        None => {
            let turn = |i: DynamicImage| if right { i.rotate90() } else { i.rotate270() };
            if format == Some(ImageFormat::Gif) {
                redo_gif(path, turn)?
            } else if animated(path, format) {
                return Err(tr("Es una imagen animada, y se quedaría quieta."));
            } else {
                let mut p = read(path)?;
                let format = p.format.ok_or_else(|| tr("Luna sabe leer este formato, pero no guardarlo."))?;
                p.image = turn(p.image);
                encode(&p, format)?
            }
        }
    };
    let dir = path.parent().unwrap_or(Path::new("."));
    let tmp = dir.join(format!(".luna-{}-{}.tmp", std::process::id(), names::unique_name(dir, "girada")));
    let res = write_new(&tmp, &bytes).and_then(|()| luna_platform::replace_file(path, &tmp));
    if res.is_err() {
        let _ = fs::remove_file(luna_platform::long_path(&tmp));
    }
    res.map_err(io)
}

/// La marca de orientación EXIF que queda al dar un cuarto de vuelta a una con la marca `o`.
fn turned(o: u16, right: bool) -> u16 {
    // Las reflejadas giran al revés.
    let ring = if matches!(o, 2 | 4 | 5 | 7) { [2, 7, 4, 5] } else { [1, 6, 3, 8] };
    let i = ring.iter().position(|x| *x == o).unwrap_or(0);
    ring[(i + if right { 1 } else { 3 }) % 4]
}

/// Dónde está el EXIF de un JPEG (su segmento entero); `Err`: no tiene, y dónde iría.
fn jpeg_exif(j: &[u8]) -> Option<Result<(usize, usize), usize>> {
    if !j.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let (mut i, mut place) = (2, 2);
    loop {
        // Entre segmentos puede haber relleno.
        while j.get(i..i + 2)? == [0xFF, 0xFF] {
            i += 1;
        }
        let (0xFF, marker) = (*j.get(i)?, *j.get(i + 1)?) else { return None };
        // A partir de aquí es ya la imagen.
        if matches!(marker, 0xD9 | 0xDA) || (matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC)) {
            return Some(Err(place));
        }
        let len = u16::from_be_bytes([*j.get(i + 2)?, *j.get(i + 3)?]) as usize;
        let end = i + 2 + len;
        let body = j.get(i + 4..end)?;
        if marker == 0xE1 && body.starts_with(b"Exif\0\0") {
            return Some(Ok((i, end)));
        }
        // El de JFIF, si está, tiene que ser el primero.
        if marker == 0xE0 && i == 2 {
            place = end;
        }
        i = end;
    }
}

/// El JPEG con la marca de orientación cambiada; `None` si no se puede y hay que girar los puntos.
fn turn_jpeg(j: &[u8], right: bool) -> Option<Vec<u8>> {
    let (at, end, mut block) = match jpeg_exif(j)? {
        Ok((at, end)) => (at, end, j.get(at + 10..end)?.to_vec()),
        // Uno vacío: cabecera y un directorio sin entradas.
        Err(at) => (at, at, b"II*\0\x08\0\0\0\0\0\0\0\0\0".to_vec()),
    };
    Tiff::new(&mut block)?.turn(right)?;
    let len = u16::try_from(block.len() + 8).ok()?;
    Some([&j[..at], &[0xFF, 0xE1], &len.to_be_bytes(), b"Exif\0\0", &block, &j[end..]].concat())
}

/// Un bloque TIFF: el EXIF de una foto, o un `.tif` entero.
struct Tiff<'a> {
    data: &'a mut Vec<u8>,
    /// Los números, con el byte grande delante.
    big: bool,
}

const ORIENTATION: u16 = 0x112;

impl<'a> Tiff<'a> {
    fn new(data: &'a mut Vec<u8>) -> Option<Tiff<'a>> {
        let big = match data.get(..4)? {
            b"II*\0" => false,
            b"MM\0*" => true,
            _ => return None,
        };
        Some(Tiff { data, big })
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.data.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b = self.data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    }

    fn bytes16(&self, v: u16) -> [u8; 2] {
        if self.big { v.to_be_bytes() } else { v.to_le_bytes() }
    }

    fn bytes32(&self, v: u32) -> [u8; 4] {
        if self.big { v.to_be_bytes() } else { v.to_le_bytes() }
    }

    /// El primer directorio: dónde empieza y dónde acaban sus entradas (12 bytes cada una).
    fn first(&self) -> Option<(usize, usize)> {
        let at = self.u32(4)? as usize;
        let end = at.checked_add(2 + 12 * self.u16(at)? as usize)?;
        (end + 4 <= self.data.len()).then_some((at, end))
    }

    /// Dónde está la entrada de la orientación.
    fn entry(&self) -> Option<usize> {
        let (at, end) = self.first()?;
        (at + 2..end).step_by(12).find(|e| self.u16(*e) == Some(ORIENTATION))
    }

    /// Un cuarto de vuelta más.
    fn turn(&mut self, right: bool) -> Option<()> {
        let now = self.entry().and_then(|e| self.u16(e + 8)).unwrap_or(1);
        self.set(turned(now, right))
    }

    fn set(&mut self, o: u16) -> Option<()> {
        // Etiqueta, tipo (entero corto), cuántos, y el valor.
        let new: Vec<u8> = [&self.bytes16(ORIENTATION)[..], &self.bytes16(3), &self.bytes32(1), &self.bytes16(o), &[0, 0]].concat();
        if let Some(e) = self.entry() {
            self.data[e..e + 12].copy_from_slice(&new);
            return Some(());
        }
        // No está: se copia el directorio al final, con la entrada en su sitio (van en orden), y
        // así no se mueve nada de lo demás.
        let (at, end) = self.first()?;
        let place = (at + 2..end).step_by(12).find(|e| self.u16(*e) > Some(ORIENTATION)).unwrap_or(end);
        let count = self.bytes16(self.u16(at)?.checked_add(1)?);
        let dir = [&count[..], &self.data[at + 2..place], &new, &self.data[place..end + 4]].concat();
        if self.data.len() % 2 == 1 {
            self.data.push(0);
        }
        let at = self.bytes32(u32::try_from(self.data.len()).ok()?);
        self.data.extend(dir);
        self.data[4..8].copy_from_slice(&at);
        Some(())
    }

    /// Para cuando la imagen ya se ha puesto derecha: lo dice, y se olvida de la miniatura de
    /// dentro, que seguiría girada.
    fn upright(&mut self) {
        if let Some(e) = self.entry() {
            let one = self.bytes16(1);
            self.data[e + 8..e + 10].copy_from_slice(&one);
        }
        if let Some((_, end)) = self.first() {
            self.data[end..end + 4].fill(0);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Copias
// ---------------------------------------------------------------------------------------------

/// Lo que mide al reducirla. Nunca crece.
fn reduced((w, h): (u32, u32), what: Edit) -> (u32, u32) {
    let scale = |k: f64| (((f64::from(w) * k).round() as u32).max(1), ((f64::from(h) * k).round() as u32).max(1));
    match what {
        Edit::Fit(side) if w.max(h) > side => scale(f64::from(side) / f64::from(w.max(h))),
        Edit::Half => scale(0.5),
        _ => (w, h),
    }
}

/// La imagen a ese tamaño.
fn resize(image: DynamicImage, (w, h): (u32, u32)) -> DynamicImage {
    if (image.width(), image.height()) == (w, h) {
        return image;
    }
    if !image.color().has_alpha() {
        return image.resize_exact(w, h, FilterType::Lanczos3);
    }
    // Con transparencia, el color de cada punto cuenta según lo opaco que sea: si no, asoma en
    // los bordes el de los que no se ven.
    let mut px = image.into_rgba32f();
    for p in px.pixels_mut() {
        let a = p.0[3];
        p.0[..3].iter_mut().for_each(|c| *c *= a);
    }
    let mut px = image::imageops::resize(&px, w, h, FilterType::Lanczos3);
    for p in px.pixels_mut() {
        let a = p.0[3].clamp(0.0, 1.0);
        p.0[3] = a;
        p.0[..3].iter_mut().for_each(|c| *c = if a > 0.0 { (*c / a).clamp(0.0, 1.0) } else { 0.0 });
    }
    DynamicImage::ImageRgba32F(px).into_rgba8().into()
}

/// Una copia reducida o en otro formato, al lado; devuelve su ruta.
fn copy(path: &Path, what: Edit) -> Result<PathBuf, String> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let base = path.file_stem().unwrap_or_default().to_string_lossy();
    let suffix = match what {
        Edit::Fit(side) => format!(" ({side} px)"),
        Edit::Half => " (50 %)".to_string(),
        _ => String::new(),
    };
    let format = reader(path).map_err(why)?.format();
    let gif = format == Some(ImageFormat::Gif);
    let (bytes, ext) = match what {
        Edit::Convert(Kind::Webp) if gif => (gif_to_webp(path)?, "webp".to_string()),
        Edit::Convert(kind) => (encode(&read(path)?, kind.format())?, kind.extension().to_string()),
        _ => {
            if animated(path, format) {
                return Err(tr("Es una imagen animada, y se quedaría quieta."));
            }
            let same = path.extension().map(|e| e.to_string_lossy().into_owned());
            if gif {
                (redo_gif(path, |i| { let to = reduced((i.width(), i.height()), what); resize(i, to) })?, same.unwrap_or("gif".into()))
            } else {
                let mut p = read(path)?;
                let to = reduced((p.image.width(), p.image.height()), what);
                p.image = resize(p.image, to);
                match p.format {
                    Some(f) => (encode(&p, f)?, same.unwrap_or_else(|| f.extensions_str().first().unwrap_or(&"img").to_string())),
                    // Lo que solo lee Windows no se puede guardar igual.
                    None if opaque(&p.image) => (encode(&p, ImageFormat::Jpeg)?, "jpg".into()),
                    None => (encode(&p, ImageFormat::Png)?, "png".into()),
                }
            }
        }
    };
    let mut n = 1;
    loop {
        let again = if n == 1 { String::new() } else { format!(" ({n})") };
        let name = format!("{base}{suffix}{again}.{ext}");
        let new = dir.join(&name);
        if !names::occupied(dir, &name) {
            match write_new(&new, &bytes) {
                Ok(()) => return Ok(new),
                Err(e) if luna_platform::is_exists_error(&e) => {}
                Err(e) => return Err(io(e)),
            }
        }
        n += 1;
    }
}

/// Crea el archivo con eso; si no cabe o falla, no deja un trozo.
fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let path = luna_platform::long_path(path);
    let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
    let res = f.write_all(bytes).and_then(|()| f.sync_data());
    drop(f);
    if res.is_err() {
        let _ = fs::remove_file(&path);
    }
    res
}

// ---------------------------------------------------------------------------------------------
// Guardar
// ---------------------------------------------------------------------------------------------

fn opaque(image: &DynamicImage) -> bool {
    !image.color().has_alpha() || image.to_rgba8().pixels().all(|p| p.0[3] == 255)
}

/// El perfil de color, si es para imágenes como esta (el de una foto CMYK no vale ya en color RGB).
fn profile(icc: &Option<Vec<u8>>, gray: bool) -> Option<Vec<u8>> {
    let want: &[u8] = if gray { b"GRAY" } else { b"RGB " };
    icc.clone().filter(|p| p.get(16..20) == Some(want))
}

fn encode(p: &Picture, format: ImageFormat) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let gray = !p.image.color().has_color();
    match format {
        ImageFormat::Jpeg => {
            // Lo transparente, sobre blanco.
            let over = |c: u8, a: u8| ((u32::from(c) * u32::from(a) + 255 * (255 - u32::from(a)) + 127) / 255) as u8;
            let mut e = JpegEncoder::new_with_quality(&mut out, 92);
            attach(&mut e, p, gray);
            if gray {
                let px = p.image.to_luma_alpha8();
                let flat = GrayImage::from_fn(px.width(), px.height(), |x, y| { let c = px.get_pixel(x, y).0; image::Luma([over(c[0], c[1])]) });
                e.write_image(&flat, flat.width(), flat.height(), ExtendedColorType::L8).map_err(why)?;
            } else {
                let flat = if p.image.color().has_alpha() {
                    let px = p.image.to_rgba8();
                    RgbImage::from_fn(px.width(), px.height(), |x, y| { let c = px.get_pixel(x, y).0; image::Rgb([0, 1, 2].map(|i| over(c[i], c[3]))) })
                } else {
                    p.image.to_rgb8()
                };
                e.write_image(&flat, flat.width(), flat.height(), ExtendedColorType::Rgb8).map_err(why)?;
            }
        }
        ImageFormat::Png => {
            let mut e = PngEncoder::new_with_quality(&mut out, CompressionType::Default, PngFilter::Adaptive);
            attach(&mut e, p, gray);
            p.image.write_with_encoder(e).map_err(why)?;
        }
        ImageFormat::WebP => {
            let (w, h) = (p.image.width(), p.image.height());
            if w.max(h) > 16383 {
                return Err(tr("La imagen es demasiado grande."));
            }
            // Con pérdida solo si ya la había: una captura de pantalla se queda tal cual.
            let plain = opaque(&p.image);
            let px = if plain { p.image.to_rgb8().into_raw() } else { p.image.to_rgba8().into_raw() };
            let e = webp::Encoder::new(&px, if plain { webp::PixelLayout::Rgb } else { webp::PixelLayout::Rgba }, w, h);
            let body = e.encode_simple(!p.lossy, if p.lossy { 85.0 } else { 75.0 }).map_err(|_| tr("No se puede guardar así la imagen."))?;
            out = with_metadata(&body, (w, h), !plain, profile(&p.icc, false), p.exif.clone());
        }
        // Los demás, como los guarda la biblioteca.
        other => p.image.write_to(&mut Cursor::new(&mut out), other).map_err(why)?,
    }
    Ok(out)
}

/// El perfil de color y los datos de la foto, con ella.
fn attach(e: &mut impl ImageEncoder, p: &Picture, gray: bool) {
    if let Some(icc) = profile(&p.icc, gray) {
        let _ = e.set_icc_profile(icc);
    }
    // En un JPEG no cabe más en un segmento.
    if let Some(exif) = p.exif.clone().filter(|x| x.len() < 65000) {
        let _ = e.set_exif_metadata(exif);
    }
}

/// Los trozos de un archivo WebP: su nombre y lo que tienen.
fn riff(b: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut v = Vec::new();
    if !(b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP")) {
        return v;
    }
    let mut i = 12;
    while let Some(head) = b.get(i..i + 8) {
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let Some(body) = (i + 8).checked_add(len).and_then(|end| b.get(i + 8..end)) else { break };
        v.push(([head[0], head[1], head[2], head[3]], body));
        i += 8 + len + len % 2;
    }
    v
}

/// El WebP `body`, con su perfil de color y sus datos (van en trozos aparte).
fn with_metadata(body: &[u8], (w, h): (u32, u32), alpha: bool, icc: Option<Vec<u8>>, exif: Option<Vec<u8>>) -> Vec<u8> {
    if icc.is_none() && exif.is_none() {
        return body.to_vec();
    }
    let mut flags = 0;
    for (on, bit) in [(icc.is_some(), 0x20u32), (alpha, 0x10), (exif.is_some(), 0x08)] {
        flags |= if on { bit } else { 0 };
    }
    let head: Vec<u8> = [&flags.to_le_bytes()[..], &(w - 1).to_le_bytes()[..3], &(h - 1).to_le_bytes()[..3]].concat();
    let mut out = b"RIFF\0\0\0\0WEBP".to_vec();
    let mut add = |name: &[u8; 4], data: &[u8]| {
        out.extend(name);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out.resize(out.len() + data.len() % 2, 0);
    };
    add(b"VP8X", &head);
    if let Some(icc) = &icc {
        add(b"ICCP", icc);
    }
    for (name, data) in riff(body).iter().filter(|c| c.0 != *b"VP8X") {
        add(name, data);
    }
    if let Some(exif) = &exif {
        add(b"EXIF", exif);
    }
    let len = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&len.to_le_bytes());
    out
}

/// Los fotogramas de un GIF, ya completos, y cuántas veces se repite tras la primera (`None`,
/// sin parar).
fn gif_frames(path: &Path) -> Result<(image::Frames<'static>, Option<u32>), String> {
    let bytes = fs::read(luna_platform::long_path(path)).map_err(io)?;
    // Sin este aviso, al principio, se ve una sola vez (la biblioteca lo da por «sin parar»).
    let again = bytes[..bytes.len().min(4096)].windows(11).any(|w| w == b"NETSCAPE2.0");
    let d = GifDecoder::new(Cursor::new(bytes)).map_err(why)?;
    let times = match d.loop_count() {
        _ if !again => Some(0),
        LoopCount::Infinite => None,
        LoopCount::Finite(n) => Some(n.get()),
    };
    Ok((d.into_frames(), times))
}

/// El GIF con `change` hecho a cada fotograma: se sigue moviendo igual.
fn redo_gif(path: &Path, change: impl Fn(DynamicImage) -> DynamicImage) -> Result<Vec<u8>, String> {
    let (frames, times) = gif_frames(path)?;
    let mut out = Vec::new();
    {
        let mut e = GifEncoder::new_with_speed(&mut out, 10);
        match times {
            None => e.set_repeat(Repeat::Infinite).map_err(why)?,
            Some(0) => {}
            Some(n) => e.set_repeat(Repeat::Finite(u16::try_from(n).unwrap_or(u16::MAX))).map_err(why)?,
        }
        for f in frames {
            let f = f.map_err(why)?;
            let delay = f.delay();
            let px = change(DynamicImage::ImageRgba8(f.into_buffer())).into_rgba8();
            e.encode_frame(Frame::from_parts(px, 0, 0, delay)).map_err(why)?;
        }
    }
    Ok(out)
}

/// Un GIF como WebP, que también se mueve.
fn gif_to_webp(path: &Path) -> Result<Vec<u8>, String> {
    let bad = || tr("No se puede guardar así la imagen.");
    let (frames, times) = gif_frames(path)?;
    let (mut all, mut size) = (Vec::new(), 0);
    let mut at = 0.0f64;
    for f in frames {
        let f = f.map_err(why)?;
        let (num, den) = f.delay().numer_denom_ms();
        size += f.buffer().as_raw().len();
        if size > 1 << 30 {
            return Err(tr("La imagen es demasiado grande."));
        }
        all.push((f.into_buffer(), at as i32));
        at += f64::from(num) / f64::from(den.max(1));
    }
    let (w, h) = all.first().map(|f| f.0.dimensions()).ok_or_else(bad)?;
    let mut config = webp::WebPConfig::new().map_err(|()| bad())?;
    config.lossless = 1;
    config.quality = 60.0;
    let mut e = webp::AnimEncoder::new(w, h, &config);
    e.set_loop_count(times.map_or(0, |n| (n + 1).min(65535) as i32));
    for (px, ms) in &all {
        e.add_frame(webp::AnimFrame::from_rgba(px, w, h, *ms));
    }
    e.try_encode().map(|m| m.to_vec()).map_err(|_| bad())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, Rgba as Px};

    const RED: [u8; 4] = [220, 30, 30, 255];
    const BLUE: [u8; 4] = [20, 40, 230, 255];
    const GREEN: [u8; 4] = [20, 200, 60, 255];

    /// 40×20: la mitad izquierda roja, la derecha azul, y arriba a la izquierda una esquina verde.
    fn sample() -> RgbaImage {
        RgbaImage::from_fn(40, 20, |x, y| Px(if x < 8 && y < 8 { GREEN } else if x < 20 { RED } else { BLUE }))
    }

    fn near(a: [u8; 4], b: [u8; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| x.abs_diff(y) < 40)
    }

    /// Qué color tiene en cada esquina, desde arriba a la izquierda y como el reloj.
    fn corners(i: &DynamicImage) -> [&'static str; 4] {
        let (px, r, b) = (i.to_rgba8(), i.width() - 3, i.height() - 3);
        [(2, 2), (r, 2), (r, b), (2, b)].map(|(x, y)| {
            let c = px.get_pixel(x, y).0;
            if near(c, GREEN) { "verde" } else if near(c, RED) { "rojo" } else if near(c, BLUE) { "azul" } else { "?" }
        })
    }

    fn jpg(path: &Path, exif: Option<Vec<u8>>) {
        let mut out = Vec::new();
        let mut e = JpegEncoder::new_with_quality(&mut out, 95);
        if let Some(x) = exif {
            e.set_exif_metadata(x).unwrap();
        }
        let px = DynamicImage::from(sample()).to_rgb8();
        e.write_image(&px, 40, 20, ExtendedColorType::Rgb8).unwrap();
        fs::write(path, out).unwrap();
    }

    /// Un EXIF con el modelo de la cámara, con la orientación (o sin ella) y con otro directorio
    /// detrás, que es donde va la miniatura.
    fn exif(big: bool, o: Option<u16>) -> Vec<u8> {
        let w16 = |v: u16| if big { v.to_be_bytes() } else { v.to_le_bytes() };
        let w32 = |v: u32| if big { v.to_be_bytes() } else { v.to_le_bytes() };
        let mut t: Vec<u8> = if big { b"MM\0*".to_vec() } else { b"II*\0".to_vec() };
        let n = 1 + u16::from(o.is_some()) + 1;
        let after = 8 + 2 + 12 * u32::from(n) + 4;
        t.extend(w32(8));
        t.extend(w16(n));
        for (tag, kind, count, value) in [(0x110u16, 2u16, 6u32, w32(after).to_vec())].into_iter().chain(o.map(|o| (ORIENTATION, 3, 1, [&w16(o)[..], &[0, 0]].concat()))).chain([(0x128, 3, 1, [&w16(2)[..], &[0, 0]].concat())]) {
            t.extend([&w16(tag)[..], &w16(kind), &w32(count), &value].concat());
        }
        t.extend(w32(after + 6));
        t.extend(b"Luna1\0");
        t.extend([&w16(0)[..], &w32(0)].concat());
        t
    }

    fn one(p: &Path, what: Edit) -> Result<Option<PathBuf>, String> {
        let mut out = edit(&[p.to_path_buf()], what, &Task::default());
        match out.errors.pop() {
            Some(e) => Err(e),
            None => Ok(out.created.pop()),
        }
    }

    const RIGHT: Edit = Edit::Rotate { right: true };
    const LEFT: Edit = Edit::Rotate { right: false };

    #[test]
    fn las_fotos_giran_sin_perder_nada() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("foto.JPG");
        for (what, x) in [("sin datos", None), ("derecha", Some(exif(false, Some(1)))), ("sin decirla", Some(exif(false, None))), ("al revés", Some(exif(true, Some(1)))), ("al revés y sin decirla", Some(exif(true, None)))] {
            jpg(&p, x.clone());
            let before = fs::read(&p).unwrap();
            let data = |b: &[u8]| { let i = b.windows(2).position(|w| w == [0xFF, 0xDB]).unwrap(); b[i..].to_vec() };
            assert_eq!(one(&p, RIGHT), Ok(None), "{what}");
            let now = read(&p).unwrap();
            assert_eq!((now.image.width(), now.image.height()), (20, 40), "{what}");
            assert_eq!(corners(&now.image), ["rojo", "verde", "azul", "azul"], "{what}");
            // Los puntos son los mismos: solo ha cambiado la marca.
            assert_eq!(data(&fs::read(&p).unwrap()), data(&before), "{what}");
            assert!(now.exif.unwrap().windows(5).any(|w| w == b"Luna1") == x.is_some(), "{what}");
            // Y con los códecs de Windows se ve igual.
            let _com = luna_platform::ComGuard::new();
            let win = luna_platform::decode_image(&p, 0).unwrap();
            assert_eq!(win.full, (20, 40), "{what}");
            assert_eq!(corners(&RgbaImage::from_raw(20, 40, win.image.pixels).unwrap().into()), ["rojo", "verde", "azul", "azul"], "{what}");
            // Dos a la izquierda desde aquí es una a la izquierda de como estaba; y otra vuelta.
            one(&p, LEFT).unwrap();
            one(&p, LEFT).unwrap();
            assert_eq!(corners(&read(&p).unwrap().image), ["azul", "azul", "rojo", "verde"], "{what}");
            one(&p, RIGHT).unwrap();
            assert_eq!(corners(&read(&p).unwrap().image), ["verde", "azul", "azul", "rojo"], "{what}");
        }
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1, "queda algo suelto");
    }

    /// Las ocho orientaciones, giradas, son lo que se ve girado (también en un TIFF).
    #[test]
    fn todas_las_orientaciones() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.tif");
        for o in 1..=8 {
            for right in [true, false] {
                DynamicImage::from(sample()).to_rgb8().save(&p).unwrap();
                let mut b = fs::read(&p).unwrap();
                Tiff::new(&mut b).unwrap().set(o).unwrap();
                fs::write(&p, &b).unwrap();
                let before = read(&p).unwrap().image;
                one(&p, Edit::Rotate { right }).unwrap();
                let want = if right { before.rotate90() } else { before.rotate270() };
                assert_eq!(read(&p).unwrap().image.to_rgb8(), want.to_rgb8(), "{o}, {right}");
                let _com = luna_platform::ComGuard::new();
                let win = luna_platform::decode_image(&p, 0).unwrap();
                assert_eq!(win.image.pixels, want.to_rgba8().into_raw(), "{o}, {right}: Windows");
            }
        }
    }

    #[test]
    #[cfg(windows)]
    fn girar_los_demas() {
        let t = tempfile::tempdir().unwrap();
        for ext in ["png", "bmp", "webp", "tga", "ppm", "qoi"] {
            let p = t.path().join(format!("a.{ext}"));
            DynamicImage::from(sample()).to_rgb8().save(&p).unwrap();
            let born = fs::metadata(&p).unwrap().created().unwrap();
            one(&p, RIGHT).unwrap_or_else(|e| panic!("{e}"));
            let now = read(&p).unwrap();
            assert_eq!(corners(&now.image), ["rojo", "verde", "azul", "azul"], "{ext}");
            assert_eq!(now.image.to_rgb8(), DynamicImage::from(sample()).rotate90().to_rgb8(), "{ext}");
            assert_eq!(fs::metadata(&p).unwrap().created().unwrap(), born, "{ext}");
        }
        // Con 16 bits y con transparencia, igual.
        let deep = DynamicImage::from(sample()).to_rgba16();
        let p = t.path().join("hondo.png");
        deep.save(&p).unwrap();
        one(&p, LEFT).unwrap();
        assert_eq!(read(&p).unwrap().image, DynamicImage::from(deep).rotate270());
    }

    /// El GIF de tres fotogramas sigue teniendo tres, con su ritmo.
    fn gif(p: &Path, repeat: Option<Repeat>) {
        let mut out = Vec::new();
        let mut e = GifEncoder::new(&mut out);
        if let Some(r) = repeat {
            e.set_repeat(r).unwrap();
        }
        for (i, c) in [RED, GREEN, BLUE].into_iter().enumerate() {
            let px = RgbaImage::from_fn(40, 20, |x, _| Rgba(if x < 20 { c } else { [0, 0, 0, 0] }));
            e.encode_frame(Frame::from_parts(px, 0, 0, image::Delay::from_numer_denom_ms(100 * (i as u32 + 1), 1))).unwrap();
        }
        drop(e);
        fs::write(p, out).unwrap();
    }

    #[test]
    fn los_gif_se_siguen_moviendo() {
        let t = tempfile::tempdir().unwrap();
        for (repeat, times) in [(None, Some(0)), (Some(Repeat::Infinite), None), (Some(Repeat::Finite(4)), Some(4))] {
            let p = t.path().join("a.gif");
            gif(&p, repeat);
            assert_eq!(gif_frames(&p).unwrap().1, times);
            one(&p, RIGHT).unwrap();
            let small = one(&p, Edit::Half).unwrap().unwrap();
            assert!(small.file_name().unwrap().to_string_lossy().starts_with("a (50 %)"));
            for (p, size) in [(&p, (20, 40)), (&small, (10, 20))] {
                let (frames, again) = gif_frames(p).unwrap();
                let frames: Vec<Frame> = frames.map(|f| f.unwrap()).collect();
                assert_eq!((frames.len(), again), (3, times));
                for (i, (f, c)) in frames.iter().zip([RED, GREEN, BLUE]).enumerate() {
                    assert_eq!(f.delay().numer_denom_ms(), (100 * (i as u32 + 1), 1));
                    assert_eq!(f.buffer().dimensions(), size);
                    assert!(near(f.buffer().get_pixel(2, 2).0, c) && f.buffer().get_pixel(2, size.1 - 2).0[3] == 0);
                }
            }
        }
        // A WebP, también moviéndose; y girar ese no lo deja quieto: no se gira.
        let webp = one(&t.path().join("a.gif"), Edit::Convert(Kind::Webp)).unwrap().unwrap();
        let d = WebPDecoder::new(BufReader::new(fs::File::open(&webp).unwrap())).unwrap();
        assert!(d.has_animation() && d.dimensions() == (20, 40));
        assert_eq!(d.into_frames().count(), 3);
        let before = fs::read(&webp).unwrap();
        for what in [RIGHT, Edit::Half] {
            assert_eq!(one(&webp, what), Err("a.webp: Es una imagen animada, y se quedaría quieta.".into()));
        }
        assert_eq!(fs::read(&webp).unwrap(), before);
    }

    #[test]
    fn tamanos() {
        assert_eq!(reduced((4000, 3000), Edit::Fit(1920)), (1920, 1440));
        assert_eq!(reduced((3000, 4000), Edit::Fit(1280)), (960, 1280));
        assert_eq!(reduced((800, 600), Edit::Fit(1280)), (800, 600));
        assert_eq!(reduced((10000, 3), Edit::Fit(1280)), (1280, 1));
        assert_eq!(reduced((5, 1), Edit::Half), (3, 1));
    }

    #[test]
    fn copias() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("de.casa.jpg");
        jpg(&p, Some(exif(false, Some(6))));
        let before = fs::read(&p).unwrap();
        // Sale ya derecha, y con sus datos.
        let small = one(&p, Edit::Fit(20)).unwrap().unwrap();
        assert_eq!(small.file_name().unwrap(), "de.casa (20 px).jpg");
        let now = read(&small).unwrap();
        assert_eq!((now.image.width(), now.image.height()), (10, 20));
        let mut x = now.exif.unwrap();
        let t2 = Tiff::new(&mut x).unwrap();
        assert_eq!(t2.entry().and_then(|e| t2.u16(e + 8)), Some(1));
        assert!(x.windows(5).any(|w| w == b"Luna1"));
        // Otra vez, con otro nombre; la primera no se toca.
        assert_eq!(one(&p, Edit::Fit(20)).unwrap().unwrap().file_name().unwrap(), "de.casa (20 px) (2).jpg");
        let png = one(&p, Edit::Convert(Kind::Png)).unwrap().unwrap();
        assert_eq!(png.file_name().unwrap(), "de.casa.png");
        assert_eq!(corners(&read(&png).unwrap().image), ["rojo", "verde", "azul", "azul"]);
        assert_eq!(fs::read(&p).unwrap(), before);
        // Las que ya son de ese formato se saltan.
        let all = edit(&[p.clone(), png.clone(), t.path().join("x.JPEG")], Edit::Convert(Kind::Jpg), &Task::default());
        assert_eq!((all.done, all.errors.len()), (1, 0));
        assert_eq!(all.created[0].file_name().unwrap(), "de.casa (2).jpg");
        // Con la foto, sus datos, también en WebP, que pierde un poco y ocupa poco.
        let webp = one(&p, Edit::Convert(Kind::Webp)).unwrap().unwrap();
        let now = read(&webp).unwrap();
        assert!(now.lossy && now.exif.is_some_and(|x| x.windows(5).any(|w| w == b"Luna1")));
        assert_eq!(corners(&now.image), ["rojo", "verde", "azul", "azul"]);
        assert!(one(&webp, RIGHT).is_ok() && corners(&read(&webp).unwrap().image) == ["azul", "rojo", "verde", "azul"]);
    }

    #[test]
    fn transparencia() {
        let t = tempfile::tempdir().unwrap();
        // Rojo a medias sobre un negro que no se ve.
        let px = RgbaImage::from_fn(40, 40, |x, _| Rgba(if x < 20 { [255, 0, 0, 255] } else { [0, 0, 0, 0] }));
        let p = t.path().join("a.png");
        px.save(&p).unwrap();
        let flat = read(&one(&p, Edit::Convert(Kind::Jpg)).unwrap().unwrap()).unwrap().image.to_rgb8();
        assert!(flat.get_pixel(35, 20).0.iter().all(|c| *c > 245), "{:?}", flat.get_pixel(35, 20));
        // A WebP, sin perder nada.
        let webp = read(&one(&p, Edit::Convert(Kind::Webp)).unwrap().unwrap()).unwrap();
        assert!(!webp.lossy && webp.image.to_rgba8().pixels().zip(px.pixels()).all(|(a, b)| a.0[3] == b.0[3] && (b.0[3] == 0 || a == b)));
        // Al reducirla, en el borde no asoma el negro.
        let small = read(&one(&p, Edit::Half).unwrap().unwrap()).unwrap().image.to_rgba8();
        assert!(small.pixels().all(|c| c.0[3] == 0 || c.0[0] > 250), "{small:?}");
    }

    #[test]
    fn perfiles() {
        let icc = |space: &[u8; 4]| { let mut v = vec![0u8; 128]; v[16..20].copy_from_slice(space); Some(v) };
        assert!(profile(&icc(b"RGB "), false).is_some() && profile(&icc(b"GRAY"), true).is_some());
        assert!(profile(&icc(b"CMYK"), false).is_none() && profile(&icc(b"RGB "), true).is_none() && profile(&None, false).is_none());
        // El de una imagen va con su copia, en los tres formatos.
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.png");
        let mut out = Vec::new();
        let mut e = PngEncoder::new(&mut out);
        e.set_icc_profile(icc(b"RGB ").unwrap()).unwrap();
        e.write_image(&sample(), 40, 20, ExtendedColorType::Rgba8).unwrap();
        fs::write(&p, out).unwrap();
        for what in [Edit::Half, Edit::Convert(Kind::Jpg), Edit::Convert(Kind::Webp)] {
            let new = one(&p, what).unwrap().unwrap();
            assert_eq!(read(&new).unwrap().icc, icc(b"RGB "), "{what:?}");
        }
    }

    /// Lo que no es una imagen se dice, no deja nada y no para a las demás.
    #[test]
    #[cfg(windows)]
    fn estropeadas() {
        let t = tempfile::tempdir().unwrap();
        let (bad, cut, good) = (t.path().join("mal.png"), t.path().join("cortada.jpg"), t.path().join("bien.png"));
        fs::write(&bad, "esto es texto").unwrap();
        jpg(&cut, None);
        fs::write(&cut, &fs::read(&cut).unwrap()[..30]).unwrap();
        sample().save(&good).unwrap();
        let list = [bad.clone(), cut.clone(), good.clone(), t.path().join("no está.png")];
        let out = edit(&list, Edit::Convert(Kind::Webp), &Task::default());
        assert_eq!((out.done, out.created.len(), out.errors.len()), (1, 1, 3), "{out:?}");
        assert!(out.errors[0] == "mal.png: El archivo está dañado o no es una imagen." && out.errors[1].starts_with("cortada.jpg: "), "{out:?}");
        let out = edit(&list[..1], RIGHT, &Task::default());
        assert!(out.errors.len() == 1 && fs::read_to_string(&bad).unwrap() == "esto es texto");
        // Un archivo de solo lectura no se toca.
        let mut perms = fs::metadata(&good).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&good, perms.clone()).unwrap();
        let before = fs::read(&good).unwrap();
        assert_eq!(edit(std::slice::from_ref(&good), RIGHT, &Task::default()).errors.len(), 1);
        assert_eq!(fs::read(&good).unwrap(), before);
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&good, perms).unwrap();
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 4, "queda algo suelto");
        // Parado antes de empezar, no hace nada.
        let task = Task::default();
        task.cancel.cancel();
        assert_eq!(edit(&[good], RIGHT, &task).done, 0);
    }

    /// Con los códecs de Windows, reducida de una vez.
    #[test]
    fn con_windows() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.jpg");
        jpg(&p, Some(exif(true, Some(8))));
        let _com = luna_platform::ComGuard::new();
        let d = luna_platform::decode_image(&p, 10).unwrap();
        assert_eq!((d.image.width, d.image.height, d.full), (5, 10, (20, 40)));
        // Los colores son los suyos, entera o reducida, y la transparencia también.
        let shown = |path: &Path, max: u32| {
            let d = luna_platform::decode_image(path, max).unwrap().image;
            corners(&DynamicImage::from(RgbaImage::from_raw(d.width, d.height, d.pixels).unwrap()))
        };
        let want = corners(&DynamicImage::from(sample()));
        let png = t.path().join("a.png");
        sample().save(&png).unwrap();
        jpg(&p, None);
        for max in [0, 20] {
            assert_eq!((shown(&p, max), shown(&png, max)), (want, want), "{max}");
        }
        RgbaImage::from_pixel(40, 20, image::Rgba([200, 100, 0, 128])).save(&png).unwrap();
        let half = luna_platform::decode_image(&png, 20).unwrap().image;
        assert!(near([half.pixels[0], half.pixels[1], half.pixels[2], 255], [200, 100, 0, 255]) && half.pixels[3].abs_diff(128) < 2, "{:?}", &half.pixels[..4]);
        fs::write(&p, "nada").unwrap();
        assert!(luna_platform::decode_image(&p, 10).is_none());
    }
}
