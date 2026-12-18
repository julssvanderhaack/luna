//! What a camera wrote into a photo: the rows of Properties → Metadatos
//! (PRO-21 to 25), the small picture it embeds (THB-17), the date it was
//! taken (STA-05) and the summary of the status bar for pictures (STA-04).
//!
//! Luna 1.5.1 shows the values as exiv2 prints them. There is no exiv2
//! here: the common ones are written the same way («1/125 s», «F2.8»,
//! «50.0 mm»), and flash and white balance are worded by this module.

use crate::decode;
use crate::i18n::{long_date, short_date, tr};
use crate::{Image, Row, Section};
use ::exif::{Exif, In, Tag, Value};
use chrono::{NaiveDate, NaiveDateTime};
use luna_core::i18n::Lang;
use std::path::Path;

/// The EXIF data of a file, or nothing: an error of the reader is not told
/// (PRO-25).
pub fn read(path: &Path) -> Option<Exif> {
    let file = std::fs::File::open(path).ok()?;
    ::exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file)).ok()
}

fn text(exif: &Exif, tag: Tag) -> String {
    match exif.get_field(tag, In::PRIMARY).map(|f| &f.value) {
        Some(Value::Ascii(parts)) => parts
            .iter()
            .map(|p| String::from_utf8_lossy(p).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

/// A number stored as a fraction, as (numerator, denominator).
fn fraction(exif: &Exif, tag: Tag, i: usize) -> Option<(f64, f64)> {
    match &exif.get_field(tag, In::PRIMARY)?.value {
        Value::Rational(v) => v.get(i).map(|r| (f64::from(r.num), f64::from(r.denom))),
        Value::SRational(v) => v.get(i).map(|r| (f64::from(r.num), f64::from(r.denom))),
        Value::Short(v) => v.get(i).map(|n| (f64::from(*n), 1.0)),
        Value::Long(v) => v.get(i).map(|n| (f64::from(*n), 1.0)),
        _ => None,
    }
}

fn number(exif: &Exif, tag: Tag) -> Option<u32> {
    exif.get_field(tag, In::PRIMARY)?.value.get_uint(0)
}

/// «1/125 s», «2 s», «0.3 s»; «(0/0)»-like nonsense gives nothing.
fn exposure(exif: &Exif) -> String {
    match fraction(exif, Tag::ExposureTime, 0) {
        Some((n, d)) if n > 0.0 && d > 0.0 => {
            if n >= d {
                format!("{} s", trim_number(n / d, 1))
            } else if (d / n).fract() == 0.0 {
                format!("1/{} s", d / n)
            } else if d / n >= 4.0 {
                // 10/601 is 1/60 to anyone reading it.
                format!("1/{} s", (d / n).round())
            } else {
                format!("{} s", trim_number(n / d, 2))
            }
        }
        _ => String::new(),
    }
}

/// A number with at most `decimals` decimals and no zeros at the end.
fn trim_number(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn ratio(exif: &Exif, tag: Tag) -> Option<f64> {
    fraction(exif, tag, 0).filter(|(_, d)| *d != 0.0).map(|(n, d)| n / d)
}

/// PRO-23: the eight EXIF orientations in words.
pub fn orientation_text(n: u32, lang: Lang) -> &'static str {
    let es = match n {
        1 => "normal",
        2 => "volteada en horizontal",
        3 => "girada 180°",
        4 => "volteada en vertical",
        5 => "traspuesta",
        6 => "girada 90° (vertical)",
        7 => "transversa",
        8 => "girada 270° (vertical)",
        _ => return "",
    };
    tr(lang, es)
}

/// Whether the flash went off and how it was set, from the bits of the
/// EXIF field.
fn flash_text(bits: u32, lang: Lang) -> String {
    if bits & 0x20 != 0 {
        return tr(lang, "sin flash").to_string();
    }
    let mut parts = vec![tr(lang, if bits & 1 != 0 { "disparado" } else { "no disparado" })];
    match (bits >> 3) & 3 {
        1 => parts.push(tr(lang, "forzado")),
        2 => parts.push(tr(lang, "desactivado")),
        3 => parts.push(tr(lang, "automático")),
        _ => {}
    }
    if bits & 0x40 != 0 {
        parts.push(tr(lang, "reducción de ojos rojos"));
    }
    parts.join(", ")
}

/// `yyyy:MM:dd HH:mm:ss`, as cameras write dates.
fn parse_date(s: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s.trim(), "%Y:%m:%d %H:%M:%S").ok()
}

/// PRO-24: degrees = d + m/60 + s/3600, negative south and west.
fn coordinate(exif: &Exif, tag: Tag, ref_tag: Tag) -> Option<f64> {
    let part = |i| fraction(exif, tag, i).filter(|(_, d)| *d != 0.0).map(|(n, d)| n / d);
    let v = part(0)? + part(1)? / 60.0 + part(2)? / 3600.0;
    let r = text(exif, ref_tag);
    Some(if r == "S" || r == "W" { -v } else { v })
}

/// PRO-24: where the coordinates of a photo lead.
pub fn map_link(lat: f64, lon: f64) -> String {
    format!("https://www.openstreetmap.org/?mlat={lat:.6}&mlon={lon:.6}#map=16/{lat:.6}/{lon:.6}")
}

/// PRO-21 to 24: «Cámara», «Toma» and «Ubicación», those that have rows.
pub fn sections(exif: &Exif, lang: Lang) -> Vec<Section> {
    let t = |s| tr(lang, s);
    let mut cam = Section::new(t("Cámara"));
    let (make, model) = (text(exif, Tag::Make), text(exif, Tag::Model));
    // «Canon» + «Canon EOS 5D» is «Canon EOS 5D», not the make twice.
    let camera = if model.is_empty() {
        make
    } else if model.to_lowercase().starts_with(&make.to_lowercase()) {
        model
    } else {
        format!("{make} {model}")
    };
    cam.add(t("Cámara"), camera);
    cam.add(t("Objetivo"), text(exif, Tag::LensModel));
    cam.add("Software", text(exif, Tag::Software));

    let mut shot = Section::new(t("Toma"));
    let taken = text(exif, Tag::DateTimeOriginal);
    // A date that cannot be understood is shown as it came.
    shot.add(t("Fecha de la foto"), parse_date(&taken).map_or(taken, |d| long_date(d, lang)));
    shot.add(t("Exposición"), exposure(exif));
    shot.add(
        t("Apertura"),
        ratio(exif, Tag::FNumber)
            .filter(|f| *f > 0.0)
            .map(|f| format!("F{}", trim_number(f, 1)))
            .unwrap_or_default(),
    );
    shot.add(
        "ISO",
        number(exif, Tag::PhotographicSensitivity)
            .filter(|n| *n > 0)
            .map(|n| n.to_string())
            .unwrap_or_default(),
    );
    let mm = |v: Option<f64>| v.filter(|f| *f > 0.0).map(|f| format!("{f:.1} mm")).unwrap_or_default();
    shot.add(t("Distancia focal"), mm(ratio(exif, Tag::FocalLength)));
    shot.add(t("Focal equivalente 35 mm"), mm(number(exif, Tag::FocalLengthIn35mmFilm).map(f64::from)));
    shot.add(t("Flash"), number(exif, Tag::Flash).map(|b| flash_text(b, lang)).unwrap_or_default());
    shot.add(
        t("Balance de blancos"),
        match number(exif, Tag::WhiteBalance) {
            Some(0) => t("automático"),
            Some(1) => t("manual"),
            _ => "",
        },
    );
    shot.add(
        t("Orientación"),
        number(exif, Tag::Orientation).map(|n| orientation_text(n, lang)).unwrap_or_default(),
    );

    let mut gps = Section::new(t("Ubicación"));
    let lat = coordinate(exif, Tag::GPSLatitude, Tag::GPSLatitudeRef);
    let lon = coordinate(exif, Tag::GPSLongitude, Tag::GPSLongitudeRef);
    if let (Some(lat), Some(lon)) = (lat, lon) {
        gps.rows.push(Row {
            label: t("Coordenadas").to_string(),
            value: format!("{lat:.6}, {lon:.6}"),
            link: Some(map_link(lat, lon)),
        });
        // Reference 1 is below sea level.
        let below = number(exif, Tag::GPSAltitudeRef) == Some(1);
        let alt = ratio(exif, Tag::GPSAltitude).map(|a| format!("{:.1} m", if below { -a } else { a }));
        gps.add(t("Altitud"), alt.unwrap_or_default());
    }
    [cam, shot, gps].into_iter().filter(|s| !s.rows.is_empty()).collect()
}

/// PRO-20: the section «Imagen» of a picture file.
pub fn image_section(path: &Path, lang: Lang) -> Option<Section> {
    let h = decode::header(path)?;
    let mut s = Section::new(tr(lang, "Imagen"));
    s.add(tr(lang, "Formato"), h.format);
    s.add(tr(lang, "Dimensiones"), format!("{} × {}{}", h.width, h.height, tr(lang, " píxeles")));
    if let Some(n) = decode::frame_count(path) {
        s.add(tr(lang, "Fotogramas"), n.to_string());
    }
    Some(s)
}

/// PRO-19, PRO-20: everything Metadatos shows of a picture: «Imagen» and
/// then what the camera wrote. Empty when nothing can be read.
pub fn image_sections(path: &Path, lang: Lang) -> Vec<Section> {
    let mut out: Vec<Section> = image_section(path, lang).into_iter().collect();
    if let Some(exif) = read(path) {
        out.extend(sections(&exif, lang));
    }
    out
}

/// PRO-07: «W × H píxeles», for the row «Dimensiones:» of General.
pub fn dimensions_text(path: &Path, lang: Lang) -> Option<String> {
    let h = decode::header(path)?;
    Some(format!("{} × {}{}", h.width, h.height, tr(lang, " píxeles")))
}

/// STA-04, PRO-44: «4000 × 3000» from the header alone, the two swapped
/// when the photo was taken upright.
pub fn brief(path: &Path) -> Option<String> {
    let (w, h) = decode::header(path)?.shown();
    Some(format!("{w} × {h}"))
}

/// THB-17: the small picture the camera embedded, if its longer side has
/// at least 96 pixels, turned for orientations 3, 6 and 8. It is shown while
/// the real thumbnail is made and never stored.
pub fn preview(path: &Path) -> Option<Image> {
    let exif = read(path)?;
    let at = |tag| exif.get_field(tag, In::THUMBNAIL).and_then(|f| f.value.get_uint(0));
    let start = at(Tag::JPEGInterchangeFormat)? as usize;
    let len = at(Tag::JPEGInterchangeFormatLength)? as usize;
    let data = exif.buf().get(start..start.checked_add(len)?)?;
    let small = decode::load_bytes(data, u32::MAX, u32::MAX).ok()?.image;
    if small.width.max(small.height) < 96 {
        return None;
    }
    let orientation = number(&exif, Tag::Orientation).unwrap_or(1);
    Some(decode::turned(small, orientation as u8, true))
}

/// THB-17: the kinds of file that may carry such a picture.
pub fn may_have_preview(mime: &str) -> bool {
    mime == "image/jpeg" || mime == "image/tiff" || mime.starts_with("image/x-")
}

/// STA-05: the day a photo was taken: `DateTimeOriginal`, else `DateTime`,
/// else the date of the file.
pub fn photo_day(path: &Path) -> Option<NaiveDate> {
    if let Some(exif) = read(path) {
        for tag in [Tag::DateTimeOriginal, Tag::DateTime] {
            if let Some(d) = parse_date(&text(&exif, tag)) {
                return Some(d.date());
            }
        }
    }
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(chrono::DateTime::<chrono::Local>::from(modified).date_naive())
}

/// STA-05, PRO-45: «fotos todas del 3 mar 2024» or «fotos del 3 mar 2024
/// al 9 ene 2025». Empty when no date is known. The caller checks that
/// there are 2 to 2000 files, all pictures and all local.
pub fn photo_range(paths: &[&Path], lang: Lang, cancel: &crate::Cancel) -> String {
    let mut days = Vec::new();
    for p in paths {
        if cancel.cancelled() {
            return String::new();
        }
        days.extend(photo_day(p));
    }
    range_text(&days, lang)
}

/// The text of [`photo_range`], given the days.
pub fn range_text(days: &[NaiveDate], lang: Lang) -> String {
    let (Some(first), Some(last)) = (days.iter().min(), days.iter().max()) else {
        return String::new();
    };
    let rest = if first == last {
        tr(lang, "todas del %1").replace("%1", &short_date(*first, lang))
    } else {
        tr(lang, "del %1 al %2")
            .replace("%1", &short_date(*first, lang))
            .replace("%2", &short_date(*last, lang))
    };
    format!("{}{rest}", tr(lang, "fotos "))
}

/// STA-05: how many files a selection may have for its dates to be read.
pub const RANGE_MIN: usize = 2;
pub const RANGE_MAX: usize = 2000;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{colour, exif_bytes, jpeg_with_exif, png_bytes, TempDir};
    use ::exif::{Field, Rational};

    fn field(tag: Tag, value: Value) -> Field {
        Field {
            tag,
            ifd_num: In::PRIMARY,
            value,
        }
    }

    fn ascii(tag: Tag, s: &str) -> Field {
        field(tag, Value::Ascii(vec![s.as_bytes().to_vec()]))
    }

    fn rational(tag: Tag, parts: &[(u32, u32)]) -> Field {
        field(tag, Value::Rational(parts.iter().map(|(n, d)| Rational { num: *n, denom: *d }).collect()))
    }

    fn short(tag: Tag, n: u16) -> Field {
        field(tag, Value::Short(vec![n]))
    }

    fn parsed(fields: &[Field]) -> Exif {
        ::exif::Reader::new().read_raw(exif_bytes(fields)).unwrap()
    }

    fn photo() -> Vec<Field> {
        vec![
            ascii(Tag::Make, "Canon"),
            ascii(Tag::Model, "Canon EOS 5D"),
            ascii(Tag::Software, "darktable 4.6"),
            ascii(Tag::LensModel, "EF50mm f/1.8"),
            ascii(Tag::DateTimeOriginal, "2024:03:03 14:05:09"),
            rational(Tag::ExposureTime, &[(1, 125)]),
            rational(Tag::FNumber, &[(28, 10)]),
            short(Tag::PhotographicSensitivity, 400),
            rational(Tag::FocalLength, &[(50, 1)]),
            short(Tag::FocalLengthIn35mmFilm, 80),
            short(Tag::Flash, 0x19),
            short(Tag::WhiteBalance, 0),
            short(Tag::Orientation, 6),
        ]
    }

    #[test]
    fn pro_21_camera_section() {
        let s = sections(&parsed(&photo()), Lang::Es);
        assert_eq!(s[0].title, "Cámara");
        // The model already starts with the make: the make is not repeated.
        assert_eq!(s[0].get("Cámara"), Some("Canon EOS 5D"));
        assert_eq!(s[0].get("Objetivo"), Some("EF50mm f/1.8"));
        assert_eq!(s[0].get("Software"), Some("darktable 4.6"));
        let other = sections(&parsed(&[ascii(Tag::Make, "NIKON CORPORATION"), ascii(Tag::Model, "D750")]), Lang::Es);
        assert_eq!(other[0].get("Cámara"), Some("NIKON CORPORATION D750"));
        let make_only = sections(&parsed(&[ascii(Tag::Make, "Leica")]), Lang::Es);
        assert_eq!(make_only[0].get("Cámara"), Some("Leica"));
        // Compared without minding capitals.
        let caps = sections(&parsed(&[ascii(Tag::Make, "SONY"), ascii(Tag::Model, "Sony A7")]), Lang::Es);
        assert_eq!(caps[0].get("Cámara"), Some("Sony A7"));
    }

    #[test]
    fn pro_22_shot_section() {
        let s = sections(&parsed(&photo()), Lang::Es);
        let shot = &s[1];
        assert_eq!(shot.title, "Toma");
        let labels: Vec<&str> = shot.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Fecha de la foto",
                "Exposición",
                "Apertura",
                "ISO",
                "Distancia focal",
                "Focal equivalente 35 mm",
                "Flash",
                "Balance de blancos",
                "Orientación"
            ]
        );
        assert_eq!(shot.get("Fecha de la foto"), Some("3 de marzo de 2024, 14:05:09"));
        assert_eq!(shot.get("Exposición"), Some("1/125 s"));
        assert_eq!(shot.get("Apertura"), Some("F2.8"));
        assert_eq!(shot.get("ISO"), Some("400"));
        assert_eq!(shot.get("Distancia focal"), Some("50.0 mm"));
        assert_eq!(shot.get("Focal equivalente 35 mm"), Some("80.0 mm"));
        assert_eq!(shot.get("Flash"), Some("disparado, automático"));
        assert_eq!(shot.get("Balance de blancos"), Some("automático"));
        let en = sections(&parsed(&photo()), Lang::En);
        assert_eq!(en[1].title, "Shot");
        assert_eq!(en[1].get("Date Taken"), Some("March 3, 2024, 2:05:09 PM"));
    }

    #[test]
    fn pro_22_odd_values() {
        // A date that is not one is shown as it came; zeros give no row.
        let e = parsed(&[
            ascii(Tag::DateTimeOriginal, "ayer por la tarde"),
            rational(Tag::ExposureTime, &[(0, 0)]),
            rational(Tag::FNumber, &[(0, 1)]),
            short(Tag::PhotographicSensitivity, 0),
        ]);
        let s = sections(&e, Lang::Es);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].rows.len(), 1);
        assert_eq!(s[0].get("Fecha de la foto"), Some("ayer por la tarde"));
        let long = parsed(&[rational(Tag::ExposureTime, &[(5, 2)]), rational(Tag::FNumber, &[(11, 1)])]);
        let s = sections(&long, Lang::Es);
        assert_eq!(s[0].get("Exposición"), Some("2.5 s"));
        assert_eq!(s[0].get("Apertura"), Some("F11"));
        let odd = parsed(&[rational(Tag::ExposureTime, &[(10, 601)])]);
        assert_eq!(sections(&odd, Lang::Es)[0].get("Exposición"), Some("1/60 s"));
    }

    #[test]
    fn pro_19_no_empty_rows_or_sections() {
        // Only blanks in a field: no row, and so no section.
        assert!(sections(&parsed(&[ascii(Tag::Make, "  "), ascii(Tag::Software, "")]), Lang::Es).is_empty());
        for s in sections(&parsed(&photo()), Lang::Es) {
            assert!(!s.rows.is_empty());
            assert!(s.rows.iter().all(|r| !r.value.trim().is_empty()));
        }
    }

    #[test]
    fn pro_23_orientations() {
        let all: Vec<&str> = (1..=8).map(|n| orientation_text(n, Lang::Es)).collect();
        assert_eq!(
            all,
            [
                "normal",
                "volteada en horizontal",
                "girada 180°",
                "volteada en vertical",
                "traspuesta",
                "girada 90° (vertical)",
                "transversa",
                "girada 270° (vertical)"
            ]
        );
        assert_eq!(orientation_text(9, Lang::Es), "");
        let s = sections(&parsed(&photo()), Lang::Es);
        assert_eq!(s[1].get("Orientación"), Some("girada 90° (vertical)"));
    }

    #[test]
    fn pro_24_coordinates_and_altitude() {
        let gps = |lat_ref: &str, lon_ref: &str| {
            parsed(&[
                rational(Tag::GPSLatitude, &[(40, 1), (25, 1), (3, 1)]),
                ascii(Tag::GPSLatitudeRef, lat_ref),
                rational(Tag::GPSLongitude, &[(3, 1), (42, 1), (126, 10)]),
                ascii(Tag::GPSLongitudeRef, lon_ref),
                rational(Tag::GPSAltitude, &[(6675, 10)]),
            ])
        };
        let s = sections(&gps("N", "W"), Lang::Es);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].title, "Ubicación");
        // 40 + 25/60 + 3/3600 and −(3 + 42/60 + 12.6/3600), six decimals.
        assert_eq!(s[0].get("Coordenadas"), Some("40.417500, -3.703500"));
        assert_eq!(
            s[0].rows[0].link.as_deref(),
            Some("https://www.openstreetmap.org/?mlat=40.417500&mlon=-3.703500#map=16/40.417500/-3.703500")
        );
        assert_eq!(s[0].get("Altitud"), Some("667.5 m"));
        let south = sections(&gps("S", "E"), Lang::Es);
        assert_eq!(south[0].get("Coordenadas"), Some("-40.417500, 3.703500"));
        // Latitude alone is no place: no section, the altitude neither.
        let half = parsed(&[rational(Tag::GPSLatitude, &[(40, 1), (25, 1), (3, 1)]), rational(Tag::GPSAltitude, &[(10, 1)])]);
        assert!(sections(&half, Lang::Es).is_empty());
    }

    #[test]
    fn pro_25_a_file_without_exif_gives_nothing() {
        let dir = TempDir::new("exif-none");
        let file = dir.join("a.png");
        std::fs::write(&file, png_bytes(10, 10)).unwrap();
        assert!(read(&file).is_none());
        std::fs::write(&file, b"not a picture").unwrap();
        assert!(read(&file).is_none());
        assert!(image_sections(&file, Lang::Es).is_empty());
        assert!(read(&dir.join("missing.jpg")).is_none());
    }

    #[test]
    fn pro_20_image_section_then_exif() {
        let dir = TempDir::new("exif-image");
        let file = dir.join("foto.jpg");
        std::fs::write(&file, jpeg_with_exif(320, 200, exif_bytes(&photo()))).unwrap();
        let s = image_sections(&file, Lang::Es);
        let titles: Vec<&str> = s.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Imagen", "Cámara", "Toma"]);
        assert_eq!(s[0].get("Formato"), Some("JPEG"));
        assert_eq!(s[0].get("Dimensiones"), Some("320 × 200 píxeles"));
        assert_eq!(s[0].get("Fotogramas"), None);
        assert_eq!(image_sections(&file, Lang::En)[0].get("Dimensions"), Some("320 × 200 pixels"));
        // PRO-07 gives the same text for General.
        assert_eq!(dimensions_text(&file, Lang::Es).as_deref(), Some("320 × 200 píxeles"));
    }

    #[test]
    fn sta_04_picture_size_with_the_orientation_applied() {
        let dir = TempDir::new("exif-brief");
        let file = dir.join("vertical.jpg");
        std::fs::write(&file, jpeg_with_exif(400, 300, exif_bytes(&[short(Tag::Orientation, 6)]))).unwrap();
        assert_eq!(brief(&file).as_deref(), Some("300 × 400"));
        std::fs::write(&file, jpeg_with_exif(400, 300, exif_bytes(&[short(Tag::Orientation, 3)]))).unwrap();
        assert_eq!(brief(&file).as_deref(), Some("400 × 300"));
        std::fs::write(&file, b"no").unwrap();
        assert_eq!(brief(&file), None);
    }

    /// A photo of 64 × 48 whose EXIF data embeds a smaller copy of w × h.
    fn with_embedded(w: u32, h: u32, orientation: u16) -> Vec<u8> {
        let small = jpeg_with_exif(w, h, exif_bytes(&[short(Tag::Orientation, 1)]));
        let mut writer = ::exif::experimental::Writer::new();
        let o = short(Tag::Orientation, orientation);
        writer.push_field(&o);
        writer.set_jpeg(&small, In::THUMBNAIL);
        let mut out = std::io::Cursor::new(Vec::new());
        writer.write(&mut out, false).unwrap();
        jpeg_with_exif(64, 48, out.into_inner())
    }

    #[test]
    fn thb_17_embedded_preview() {
        let dir = TempDir::new("exif-preview");
        let file = dir.join("foto.jpg");
        std::fs::write(&file, with_embedded(160, 120, 1)).unwrap();
        let p = preview(&file).unwrap();
        assert_eq!((p.width, p.height), (160, 120));
        assert_eq!(colour(p.pixel(5, 5)), 'r');
        // 6: turned 90° clockwise, the bottom left goes to the top left.
        std::fs::write(&file, with_embedded(160, 120, 6)).unwrap();
        let p = preview(&file).unwrap();
        assert_eq!((p.width, p.height), (120, 160));
        assert_eq!(colour(p.pixel(5, 5)), 'b');
        // 8: turned 270°; 3: upside down.
        std::fs::write(&file, with_embedded(160, 120, 8)).unwrap();
        assert_eq!(colour(preview(&file).unwrap().pixel(5, 5)), 'g');
        std::fs::write(&file, with_embedded(160, 120, 3)).unwrap();
        assert_eq!(colour(preview(&file).unwrap().pixel(5, 5)), 'w');
        // 2 is a mirror, not a turn: left as it is.
        std::fs::write(&file, with_embedded(160, 120, 2)).unwrap();
        assert_eq!(colour(preview(&file).unwrap().pixel(5, 5)), 'r');
        // Too small to be worth showing (under 96 on its longer side).
        std::fs::write(&file, with_embedded(80, 60, 1)).unwrap();
        assert!(preview(&file).is_none());
        // No embedded picture at all.
        std::fs::write(&file, jpeg_with_exif(64, 48, exif_bytes(&photo()))).unwrap();
        assert!(preview(&file).is_none());
    }

    #[test]
    fn thb_17_which_kinds_are_asked() {
        assert!(may_have_preview("image/jpeg"));
        assert!(may_have_preview("image/tiff"));
        assert!(may_have_preview("image/x-canon-cr2"));
        assert!(!may_have_preview("image/png"));
        assert!(!may_have_preview("video/mp4"));
    }

    #[test]
    fn sta_05_range_of_days() {
        let d = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert_eq!(range_text(&[d(2024, 3, 3), d(2024, 3, 3)], Lang::Es), "fotos todas del 3 mar 2024");
        assert_eq!(
            range_text(&[d(2025, 1, 9), d(2024, 3, 3), d(2024, 12, 1)], Lang::Es),
            "fotos del 3 mar 2024 al 9 ene 2025"
        );
        assert_eq!(range_text(&[d(2024, 3, 3), d(2025, 1, 9)], Lang::En), "photos from Mar 3, 2024 to Jan 9, 2025");
        assert_eq!(range_text(&[d(2024, 3, 3)], Lang::En), "photos all from Mar 3, 2024");
        assert_eq!(range_text(&[], Lang::Es), "");
    }

    #[test]
    fn sta_05_where_the_day_comes_from() {
        let dir = TempDir::new("exif-day");
        let d = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        // DateTimeOriginal wins over DateTime.
        let both = dir.join("a.jpg");
        let fields = [ascii(Tag::DateTime, "2025:01:09 10:00:00"), ascii(Tag::DateTimeOriginal, "2024:03:03 14:05:09")];
        std::fs::write(&both, jpeg_with_exif(16, 16, exif_bytes(&fields))).unwrap();
        assert_eq!(photo_day(&both), Some(d(2024, 3, 3)));
        // DateTime alone.
        let edited = dir.join("b.jpg");
        std::fs::write(&edited, jpeg_with_exif(16, 16, exif_bytes(&[ascii(Tag::DateTime, "2025:01:09 10:00:00")]))).unwrap();
        assert_eq!(photo_day(&edited), Some(d(2025, 1, 9)));
        // Neither: the date of the file, which is today's.
        let plain = dir.join("c.png");
        std::fs::write(&plain, png_bytes(4, 4)).unwrap();
        let today = chrono::Local::now().date_naive();
        let got = photo_day(&plain).unwrap();
        assert!((today - got).num_days().abs() <= 1);
        let text = photo_range(&[&both, &edited], Lang::Es, &crate::Cancel::new());
        assert_eq!(text, "fotos del 3 mar 2024 al 9 ene 2025");
        // Called off: nothing is said.
        let cancel = crate::Cancel::new();
        cancel.cancel();
        assert_eq!(photo_range(&[&both, &edited], Lang::Es, &cancel), "");
    }
}
