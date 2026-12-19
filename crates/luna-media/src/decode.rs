//! Reading pictures: any format the `image` crate was built with, and SVG
//! through `resvg`. The EXIF orientation is applied (THB-18, PRV-18), a
//! picture larger than the box asked for comes out reduced, and none is
//! ever enlarged.

use crate::Image;
use image::{DynamicImage, ImageDecoder as _, ImageReader};
use std::io::{BufRead, Cursor, Seek};
use std::path::Path;

/// The most memory decoding one picture may take. A file of a few bytes can
/// claim to be 60 000 pixels wide: it is refused instead of filling the RAM.
pub const MAX_DECODE_BYTES: u64 = 1024 * 1024 * 1024;
/// The largest SVG file read.
const MAX_SVG_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Not a format this build reads (AVIF, JXL, HEIF, RAW…): no picture,
    /// and no reason to think the file is broken.
    Unknown,
    /// It should have been readable and was not.
    Failed(String),
}

/// A picture and what its file says of itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    /// Turned as the EXIF orientation says, and no larger than asked.
    pub image: Image,
    /// The size in the file, before turning (PRV-18).
    pub width: u32,
    pub height: u32,
    /// The EXIF orientation, 1 to 8; 1 when the file has none.
    pub orientation: u8,
    /// `PNG`, `JPEG`, `SVG`… (PRO-20).
    pub format: &'static str,
}

/// The size (w, h) scaled to fit in the box, keeping its shape. Never
/// larger than it is; never less than one pixel a side.
pub fn fit(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if w == 0 || h == 0 || (w <= max_w && h <= max_h) {
        return (w, h);
    }
    let scale = (f64::from(max_w) / f64::from(w)).min(f64::from(max_h) / f64::from(h));
    let side = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    (side(w).min(max_w.max(1)), side(h).min(max_h.max(1)))
}

fn format_name(f: image::ImageFormat) -> &'static str {
    use image::ImageFormat as F;
    match f {
        F::Png => "PNG",
        F::Jpeg => "JPEG",
        F::Gif => "GIF",
        F::WebP => "WEBP",
        F::Tiff => "TIFF",
        F::Bmp => "BMP",
        F::Ico => "ICO",
        _ => "",
    }
}

fn is_svg(path: &Path, head: &[u8]) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if ext == "svg" || ext == "svgz" {
        return true;
    }
    // By content too: a name is not to be trusted (MOD-17).
    let text = String::from_utf8_lossy(head);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with("<svg") || ((text.starts_with("<?xml") || text.starts_with("<!--")) && text.contains("<svg"))
}

fn limits() -> image::Limits {
    let mut l = image::Limits::default();
    l.max_alloc = Some(MAX_DECODE_BYTES);
    l
}

fn to_image(img: DynamicImage) -> Image {
    let rgba = img.into_rgba8();
    Image {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    }
}

/// Reduced to the box if larger. `thumbnail` averages the pixels it drops,
/// which is what makes a small copy of a photo look right.
fn shrink(img: DynamicImage, max_w: u32, max_h: u32) -> DynamicImage {
    let (w, h) = fit(img.width(), img.height(), max_w, max_h);
    if (w, h) == (img.width(), img.height()) {
        img
    } else {
        img.thumbnail_exact(w, h)
    }
}

fn load_raster<R: BufRead + Seek>(reader: ImageReader<R>, max_w: u32, max_h: u32) -> Result<Loaded, DecodeError> {
    let mut reader = reader.with_guessed_format().map_err(|e| DecodeError::Failed(e.to_string()))?;
    let format = reader.format().map(format_name).filter(|n| !n.is_empty()).ok_or(DecodeError::Unknown)?;
    reader.limits(limits());
    let failed = |e: image::ImageError| DecodeError::Failed(e.to_string());
    let mut decoder = reader.into_decoder().map_err(failed)?;
    let (width, height) = decoder.dimensions();
    // The decoder's own limits do not cover the picture it hands out.
    if decoder.total_bytes() > MAX_DECODE_BYTES {
        return Err(DecodeError::Failed(format!("{width} × {height}: too large to decode")));
    }
    let orientation = decoder.orientation().map_or(1, |o| o.to_exif());
    let mut img = DynamicImage::from_decoder(decoder).map_err(failed)?;
    // Reduced before turning: turning a small picture is cheaper, and the
    // box is swapped so that the result still fits.
    let (bw, bh) = if orientation >= 5 { (max_h, max_w) } else { (max_w, max_h) };
    img = shrink(img, bw, bh);
    if let Some(o) = image::metadata::Orientation::from_exif(orientation) {
        img.apply_orientation(o);
    }
    Ok(Loaded {
        image: to_image(img),
        width,
        height,
        orientation,
        format,
    })
}

fn load_svg(data: &[u8], max_w: u32, max_h: u32) -> Result<Loaded, DecodeError> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(data, &usvg::Options::default(), &usvg::Resolvers::default()).map_err(|e| DecodeError::Failed(e.to_string()))?;
    let size = tree.size();
    let (width, height) = (size.width().ceil() as u32, size.height().ceil() as u32);
    let (w, h) = fit(width, height, max_w, max_h);
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or_else(|| DecodeError::Failed("empty picture".into()))?;
    let (sx, sy) = (w as f32 / size.width(), h as f32 / size.height());
    resvg::render(&tree, tiny_skia::Transform::from_scale(sx, sy), &mut pixmap.as_mut());
    Ok(Loaded {
        image: from_pixmap(&pixmap),
        width,
        height,
        orientation: 1,
        format: "SVG",
    })
}

/// A drawing surface as an [`Image`]: its colours come multiplied by alpha.
pub(crate) fn from_pixmap(pixmap: &resvg::tiny_skia::Pixmap) -> Image {
    let mut rgba = Vec::with_capacity(pixmap.data().len());
    for p in pixmap.pixels() {
        let c = p.demultiply();
        rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Image {
        width: pixmap.width(),
        height: pixmap.height(),
        rgba,
    }
}

/// THB-18, PRV-18: the picture in `path`, no larger than the box.
pub fn load(path: &Path, max_w: u32, max_h: u32) -> Result<Loaded, DecodeError> {
    let failed = |e: std::io::Error| DecodeError::Failed(e.to_string());
    let head = read_head(path, 1024).map_err(failed)?;
    if is_svg(path, &head) {
        let meta = std::fs::metadata(path).map_err(failed)?;
        if meta.len() > MAX_SVG_BYTES {
            return Err(DecodeError::Failed("SVG too large".into()));
        }
        return load_svg(&std::fs::read(path).map_err(failed)?, max_w, max_h);
    }
    load_raster(ImageReader::open(path).map_err(failed)?, max_w, max_h)
}

/// The same for a picture already in memory (a cover taken out of an
/// archive, the output of a program).
pub fn load_bytes(data: &[u8], max_w: u32, max_h: u32) -> Result<Loaded, DecodeError> {
    if is_svg(Path::new(""), &data[..data.len().min(1024)]) {
        return load_svg(data, max_w, max_h);
    }
    load_raster(ImageReader::new(Cursor::new(data)), max_w, max_h)
}

fn read_head(path: &Path, n: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;
    let mut head = Vec::new();
    std::fs::File::open(path)?.take(n).read_to_end(&mut head)?;
    Ok(head)
}

/// What the header of a picture says, with nothing decoded (STA-04,
/// PRO-07): its size as stored, its EXIF orientation and its format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub width: u32,
    pub height: u32,
    pub orientation: u8,
    pub format: &'static str,
}

impl Header {
    /// The size as it is seen: swapped when the orientation lays it on its
    /// side (5 to 8).
    pub fn shown(&self) -> (u32, u32) {
        if self.orientation >= 5 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }
}

pub fn header(path: &Path) -> Option<Header> {
    let head = read_head(path, 1024).ok()?;
    if is_svg(path, &head) {
        use resvg::usvg;
        if std::fs::metadata(path).ok()?.len() > MAX_SVG_BYTES {
            return None;
        }
        let data = std::fs::read(path).ok()?;
        let tree = usvg::Tree::from_data(&data, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
        return Some(Header {
            width: tree.size().width().ceil() as u32,
            height: tree.size().height().ceil() as u32,
            orientation: 1,
            format: "SVG",
        });
    }
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let format = reader.format().map(format_name).filter(|n| !n.is_empty())?;
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    Some(Header {
        width,
        height,
        orientation: decoder.orientation().map_or(1, |o| o.to_exif()),
        format,
    })
}

/// PRV-15, step 2: can the picture in `path` be read at all?
pub fn can_read(path: &Path) -> bool {
    header(path).is_some()
}

/// PRO-20: how many frames an animation has; `None` when it is a still
/// picture or cannot be told. Every frame has to be gone through, so files
/// over 64 MiB are not counted.
pub fn frame_count(path: &Path) -> Option<usize> {
    use image::AnimationDecoder as _;
    if std::fs::metadata(path).ok()?.len() > 64 * 1024 * 1024 {
        return None;
    }
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let file = reader.into_inner();
    let head = read_head(path, 16).ok()?;
    let n = match image::guess_format(&head).ok()? {
        image::ImageFormat::Gif => image::codecs::gif::GifDecoder::new(file).ok()?.into_frames().take(100_000).count(),
        image::ImageFormat::WebP => {
            let d = image::codecs::webp::WebPDecoder::new(file).ok()?;
            if !d.has_animation() {
                return None;
            }
            d.into_frames().take(100_000).count()
        }
        image::ImageFormat::Png => {
            let d = image::codecs::png::PngDecoder::new(file).ok()?;
            if !d.is_apng().ok()? {
                return None;
            }
            d.apng().ok()?.into_frames().take(100_000).count()
        }
        _ => return None,
    };
    (n > 1).then_some(n)
}

/// A picture turned as an EXIF orientation says. Only 3, 6 and 8 (the
/// turns) when `turns_only`: what THB-17 asks of the embedded preview.
pub(crate) fn turned(image: Image, orientation: u8, turns_only: bool) -> Image {
    if orientation <= 1 || (turns_only && ![3, 6, 8].contains(&orientation)) {
        return image;
    }
    let Some(o) = image::metadata::Orientation::from_exif(orientation) else {
        return image;
    };
    let Some(buf) = image::RgbaImage::from_raw(image.width, image.height, image.rgba.clone()) else {
        return image;
    };
    let mut img = DynamicImage::ImageRgba8(buf);
    img.apply_orientation(o);
    to_image(img)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{colour, exif_bytes, jpeg_with_exif, png_bytes, quarters, TempDir};

    fn orientation(n: u16) -> Vec<u8> {
        exif_bytes(&[::exif::Field {
            tag: ::exif::Tag::Orientation,
            ifd_num: ::exif::In::PRIMARY,
            value: ::exif::Value::Short(vec![n]),
        }])
    }

    /// The colours at the four corners, clockwise from the top left.
    fn corners(i: &Image) -> String {
        let (w, h) = (i.width - 1, i.height - 1);
        [i.pixel(2, 2), i.pixel(w - 2, 2), i.pixel(w - 2, h - 2), i.pixel(2, h - 2)]
            .into_iter()
            .map(colour)
            .collect()
    }

    #[test]
    fn thb_18_never_enlarged_and_shape_kept() {
        assert_eq!(fit(800, 600, 256, 256), (256, 192));
        assert_eq!(fit(600, 800, 256, 256), (192, 256));
        assert_eq!(fit(100, 50, 256, 256), (100, 50));
        assert_eq!(fit(256, 256, 256, 256), (256, 256));
        assert_eq!(fit(10_000, 3, 256, 256), (256, 1));
        assert_eq!(fit(1000, 1000, 300, 100), (100, 100));
    }

    #[test]
    fn thb_18_a_large_picture_comes_reduced() {
        let dir = TempDir::new("decode");
        let file = dir.join("grande.png");
        std::fs::write(&file, png_bytes(800, 600)).unwrap();
        let l = load(&file, 256, 256).unwrap();
        assert_eq!((l.image.width, l.image.height), (256, 192));
        assert_eq!((l.width, l.height, l.orientation, l.format), (800, 600, 1, "PNG"));
        assert_eq!(corners(&l.image), "rgwb");
        // A small one is left as it is.
        let small = dir.join("chica.png");
        std::fs::write(&small, png_bytes(40, 30)).unwrap();
        assert_eq!(load(&small, 256, 256).unwrap().image.width, 40);
    }

    #[test]
    fn thb_18_exif_orientation_is_applied() {
        let dir = TempDir::new("decode-exif");
        // 6: the camera was held upright; the picture has to be turned 90°
        // clockwise, so what was at the bottom left ends at the top left.
        let file = dir.join("vertical.jpg");
        std::fs::write(&file, jpeg_with_exif(400, 200, orientation(6))).unwrap();
        let l = load(&file, 100, 100).unwrap();
        assert_eq!((l.image.width, l.image.height), (50, 100));
        assert_eq!((l.width, l.height, l.orientation, l.format), (400, 200, 6, "JPEG"));
        assert_eq!(corners(&l.image), "brgw");
        // 3: upside down.
        std::fs::write(&file, jpeg_with_exif(400, 200, orientation(3))).unwrap();
        assert_eq!(corners(&load(&file, 100, 100).unwrap().image), "wbrg");
        // 1 and none at all: as stored.
        std::fs::write(&file, jpeg_with_exif(400, 200, orientation(1))).unwrap();
        assert_eq!(corners(&load(&file, 100, 100).unwrap().image), "rgwb");
    }

    #[test]
    fn sta_04_header_without_decoding() {
        let dir = TempDir::new("header");
        let file = dir.join("vertical.jpg");
        std::fs::write(&file, jpeg_with_exif(400, 200, orientation(6))).unwrap();
        let h = header(&file).unwrap();
        assert_eq!((h.width, h.height, h.orientation), (400, 200, 6));
        assert_eq!(h.shown(), (200, 400));
        // Only the start of the file is needed: the rest can be missing.
        let data = png_bytes(640, 480);
        let cut = dir.join("cortada.png");
        std::fs::write(&cut, &data[..64]).unwrap();
        assert_eq!(header(&cut).map(|h| h.shown()), Some((640, 480)));
        assert!(load(&cut, 100, 100).is_err());
    }

    #[test]
    fn thb_18_svg_is_drawn() {
        let dir = TempDir::new("svg");
        let svg = r##"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" width="512" height="256"><rect width="256" height="256" fill="#ff0000"/><rect x="256" width="256" height="256" fill="#0000ff"/></svg>"##;
        // Recognised by what it holds, whatever it is called.
        let file = dir.join("dibujo");
        std::fs::write(&file, svg).unwrap();
        let l = load(&file, 256, 256).unwrap();
        assert_eq!((l.image.width, l.image.height, l.format), (256, 128, "SVG"));
        assert_eq!(colour(l.image.pixel(10, 60)), 'r');
        assert_eq!(colour(l.image.pixel(250, 60)), 'b');
        assert_eq!(header(&file).unwrap().shown(), (512, 256));
    }

    #[test]
    fn thb_18_what_cannot_be_read_says_why() {
        let dir = TempDir::new("decode-bad");
        // Not a picture this build knows: no failure is to be recorded.
        let odd = dir.join("foto.heic");
        std::fs::write(&odd, b"\0\0\0\x18ftypheic not really").unwrap();
        assert_eq!(load(&odd, 256, 256), Err(DecodeError::Unknown));
        assert!(!can_read(&odd));
        // A PNG cut short is a failure.
        let cut = dir.join("cortada.png");
        std::fs::write(&cut, &png_bytes(300, 300)[..80]).unwrap();
        assert!(matches!(load(&cut, 256, 256), Err(DecodeError::Failed(_))));
    }

    #[test]
    fn prv_18_limits_refuse_a_picture_that_would_fill_the_memory() {
        // A PNG that claims 60000 × 60000 pixels (14 GB decoded) and
        // holds next to nothing: its header and the start of its data.
        let mut whole = Vec::new();
        drop(png::Encoder::new(&mut whole, 60_000, 60_000).write_header().unwrap());
        let mut png = whole[..33].to_vec(); // the signature and IHDR
        png.extend_from_slice(&4u32.to_be_bytes());
        png.extend_from_slice(b"IDAT\x78\x01\x00\x00\0\0\0\0");
        let Err(DecodeError::Failed(why)) = load_bytes(&png, 256, 256) else {
            panic!("it was decoded");
        };
        assert!(why.contains("too large"), "{why}");
    }

    #[test]
    fn pro_20_frames_of_an_animation() {
        use image::codecs::gif::GifEncoder;
        let dir = TempDir::new("frames");
        let file = dir.join("anim.gif");
        {
            let mut enc = GifEncoder::new(std::fs::File::create(&file).unwrap());
            for _ in 0..3 {
                let frame = image::Frame::new(image::DynamicImage::ImageRgb8(quarters(8, 8)).into_rgba8());
                enc.encode_frame(frame).unwrap();
            }
        }
        assert_eq!(frame_count(&file), Some(3));
        let still = dir.join("fija.png");
        std::fs::write(&still, png_bytes(8, 8)).unwrap();
        assert_eq!(frame_count(&still), None);
    }
}
