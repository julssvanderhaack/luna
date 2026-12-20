//! Lo que se sabe de las fotos, las canciones y los vídeos (PRO-19…45, PRV-23).
//!
//! Las marcas de las fotos las lee `exif`; las etiquetas de las canciones, `lofty`; y lo de los
//! vídeos, Windows. Nada se descodifica entero. Se llama desde un hilo con `ComGuard`.

use crate::images;
use chrono::{DateTime, Local, NaiveDateTime};
use exif::{In, Tag, Value};
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::tag::ItemKey;
use luna_core::bg::Task;
use luna_core::format;
use luna_core::i18n::{tr, trf};
use luna_platform::{AudioTrack, Details, Hdr, MediaInfo, VideoTrack};
use std::fs::File;
use std::io::{BufReader, Read};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

/// Un dato, y la página que lo amplía, si la hay.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub label: String,
    pub value: String,
    pub link: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: String,
    pub rows: Vec<Row>,
}

impl Section {
    fn new(title: String) -> Section {
        Section { title, rows: Vec::new() }
    }

    /// Lo que no se sabe no se enseña (PRO-19).
    fn add(&mut self, label: String, value: impl Into<String>) {
        let value = value.into().trim().to_string();
        if !value.is_empty() {
            self.rows.push(Row { label, value, link: String::new() });
        }
    }
}

/// Todo lo que se sabe, por apartados; ninguno si no tiene nada legible.
pub fn details(path: &Path, mime: &str) -> Vec<Section> {
    let mut out = safely(|| if mime.starts_with("image/") { photo(path) } else { av(path).map(sections).unwrap_or_default() });
    out.retain(|s| !s.rows.is_empty());
    out
}

/// Lo que cabe en una línea: de cada etiqueta, su primera aparición (PRV-23).
pub fn preview_info(path: &Path) -> (Vec<(String, String)>, f64) {
    let Some(av) = safely(|| av(path)) else { return (Vec::new(), 0.0) };
    let duration = av.info.duration;
    let keep = [
        tr("Título"), tr("Artista"), tr("Álbum"), tr("Duración"), tr("Resolución"), tr("Códec"), tr("Fotogramas por segundo"),
        tr("Canales"), tr("Frecuencia de muestreo"), tr("Tasa de bits"),
    ];
    let mut out: Vec<(String, String)> = Vec::new();
    for r in sections(av).into_iter().flat_map(|s| s.rows) {
        if keep.contains(&r.label) && !out.iter().any(|o| o.0 == r.label) {
            out.push((r.label, r.value));
        }
    }
    (out, duration)
}

/// Lo más importante, para la barra de estado: lo que mide, o cómo suena, y cuánto dura (PRO-44).
pub fn brief(path: &Path, mime: &str) -> Option<String> {
    if mime.starts_with("image/") {
        return safely(|| images::header(path)).map(|h| dimensions(h.size));
    }
    let av = safely(|| av(path))?;
    let what = match av.info.video.first() {
        Some(v) if mime.starts_with("video/") => dimensions(v.size),
        _ => bitrate(av.sound_rate(0)),
    };
    let parts: Vec<String> = [what, duration(av.info.duration)].into_iter().filter(|s| !s.is_empty()).collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// De cuándo son unas fotos: cuándo se hicieron o, si la cámara no lo dice, la fecha del archivo
/// (PRO-45).
pub fn photo_range(paths: &[PathBuf], task: &Task) -> Option<String> {
    let mut days = Vec::new();
    for p in paths {
        if task.is_cancelled() {
            return None;
        }
        let taken = safely(|| marks(p)).and_then(|m| [Tag::DateTimeOriginal, Tag::DateTime].iter().find_map(|t| moment(&text(&m, *t))));
        let file = || std::fs::metadata(luna_platform::long_path(p)).and_then(|m| m.modified()).ok().map(|t| DateTime::<Local>::from(t).naive_local());
        days.extend(taken.or_else(file).map(|d| d.date()));
    }
    let (first, last) = (*days.iter().min()?, *days.iter().max()?);
    Some(if first == last { trf("todas del %1", &[&format::day(first)]) } else { trf("del %1 al %2", &[&format::day(first), &format::day(last)]) })
}

/// Un archivo estropeado puede con cualquier lector: si uno falla, es como si no supiera nada.
fn safely<T: Default>(f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// Cómo se escribe cada cosa
// ---------------------------------------------------------------------------------------------

fn dimensions((w, h): (u32, u32)) -> String {
    if w == 0 || h == 0 { String::new() } else { format!("{w} × {h}") }
}

/// «3:07», «1:02:03» (PRO-36).
pub fn duration(seconds: f64) -> String {
    if !(seconds > 0.0) {
        return String::new();
    }
    let s = (seconds + 0.5) as u64;
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

fn bitrate(bits: u64) -> String {
    match bits {
        0 => String::new(),
        1_000_000.. => format!("{:.1} Mb/s", bits as f64 / 1e6),
        _ => format!("{} kb/s", (bits as f64 / 1000.0).round()),
    }
}

/// Con `n` cifras como mucho, y sin ceros de más: «25», «23.976», «44.1».
fn digits(x: f64, n: i32) -> String {
    if !(x > 0.0) {
        return String::new();
    }
    let after = (n - 1 - x.log10().floor() as i32).max(0) as usize;
    let s = format!("{x:.after$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// «16:9»; y cuando no da unos números redondos, «2.39:1» (PRO-38).
fn aspect((w, h): (u32, u32), (pw, ph): (u32, u32)) -> String {
    let (pw, ph) = if pw == 0 || ph == 0 { (1, 1) } else { (pw, ph) };
    let (a, b) = (u64::from(w) * u64::from(pw), u64::from(h) * u64::from(ph));
    if a == 0 || b == 0 {
        return String::new();
    }
    let gcd = |mut a: u64, mut b: u64| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    let g = gcd(a, b);
    if b / g > 16 { format!("{:.2}:1", a as f64 / b as f64) } else { format!("{}:{}", a / g, b / g) }
}

/// El nombre de un idioma, en ese idioma (PRO-43).
fn language(code: &str) -> String {
    const NAMES: &[(&str, &str, &str)] = &[
        ("es", "spa", "español"), ("en", "eng", "English"), ("fr", "fre fra", "français"), ("de", "ger deu", "Deutsch"),
        ("it", "ita", "italiano"), ("pt", "por", "português"), ("ca", "cat", "català"), ("gl", "glg", "galego"),
        ("eu", "baq eus", "euskara"), ("ja", "jpn", "日本語"), ("zh", "chi zho", "中文"), ("ko", "kor", "한국어"),
        ("ru", "rus", "русский"), ("ar", "ara", "العربية"), ("nl", "dut nld", "Nederlands"), ("sv", "swe", "svenska"),
        ("no", "nor", "norsk"), ("nb", "nob", "norsk bokmål"), ("da", "dan", "dansk"), ("fi", "fin", "suomi"),
        ("is", "ice isl", "íslenska"), ("pl", "pol", "polski"), ("cs", "cze ces", "čeština"), ("sk", "slo slk", "slovenčina"),
        ("hu", "hun", "magyar"), ("ro", "rum ron", "română"), ("bg", "bul", "български"), ("el", "gre ell", "Ελληνικά"),
        ("tr", "tur", "Türkçe"), ("he", "heb", "עברית"), ("hi", "hin", "हिन्दी"), ("uk", "ukr", "українська"),
        ("hr", "hrv", "hrvatski"), ("sr", "srp", "српски"), ("sl", "slv", "slovenščina"), ("et", "est", "eesti"),
        ("lt", "lit", "lietuvių"), ("lv", "lav", "latviešu"), ("vi", "vie", "Tiếng Việt"), ("th", "tha", "ไทย"),
        ("id", "ind", "Indonesia"), ("ms", "may msa", "Melayu"), ("fa", "per fas", "فارسی"), ("la", "lat", "latina"),
    ];
    let code = code.trim().trim_end_matches('\0');
    let base = code.split(['-', '_']).next().unwrap_or("").to_lowercase();
    if base.is_empty() || base == "und" {
        return String::new();
    }
    let found = NAMES.iter().find(|(two, three, _)| *two == base || three.split(' ').any(|t| t == base));
    found.map_or_else(|| code.to_string(), |n| n.2.to_string())
}

// ---------------------------------------------------------------------------------------------
// Fotos
// ---------------------------------------------------------------------------------------------

/// Lo que apuntó la cámara.
fn marks(path: &Path) -> Option<exif::Exif> {
    let mut f = BufReader::new(File::open(luna_platform::long_path(path)).ok()?);
    let mut r = exif::Reader::new();
    // Si algo está mal, lo demás vale.
    r.continue_on_error(true);
    r.read_from_container(&mut f).or_else(|e| e.distill_partial_result(|_| {})).ok()
}

fn text(m: &exif::Exif, tag: Tag) -> String {
    match m.get_field(tag, In::PRIMARY).map(|f| &f.value) {
        Some(Value::Ascii(v)) => {
            let parts: Vec<String> = v.iter().map(|b| String::from_utf8_lossy(b).trim_matches(['\0', ' ']).to_string()).collect();
            parts.join(" ").trim().to_string()
        }
        _ => String::new(),
    }
}

/// Los números de una marca (las coordenadas son tres).
fn numbers(m: &exif::Exif, tag: Tag) -> Vec<f64> {
    let v = match m.get_field(tag, In::PRIMARY).map(|f| &f.value) {
        Some(Value::Rational(v)) => v.iter().map(|r| r.to_f64()).collect(),
        Some(Value::SRational(v)) => v.iter().map(|r| r.to_f64()).collect(),
        Some(v) => v.iter_uint().map(|i| i.map(f64::from).collect()).unwrap_or_default(),
        None => Vec::new(),
    };
    if v.iter().all(|x: &f64| x.is_finite()) { v } else { Vec::new() }
}

/// Una fecha como la escriben las cámaras.
fn moment(s: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s, "%Y:%m:%d %H:%M:%S").ok()
}

/// «1/125 s», «2,5 s».
fn exposure(seconds: f64) -> String {
    let n = (1.0 / seconds).round();
    let exact = seconds > 0.0 && n >= 2.0 && (1.0 / seconds - n).abs() / n < 0.03;
    if exact { format!("1/{n} s") } else { with(digits(seconds, 3), " s") }
}

/// Un número con su unidad, si se sabe.
fn with(number: String, unit: &str) -> String {
    if number.is_empty() { number } else { number + unit }
}

fn flash(code: u32) -> String {
    if code & 0x20 != 0 {
        return tr("no tiene");
    }
    let mut parts = vec![if code & 1 != 0 { tr("disparado") } else { tr("no disparado") }];
    if code >> 3 & 3 == 3 {
        parts.push(tr("automático"));
    }
    if code & 0x40 != 0 {
        parts.push(tr("con reducción de ojos rojos"));
    }
    parts.join(", ")
}

fn orientation(o: u32) -> String {
    match o {
        1 => tr("normal"),
        2 => tr("volteada en horizontal"),
        3 => tr("girada 180°"),
        4 => tr("volteada en vertical"),
        5 => tr("traspuesta"),
        6 => tr("girada 90° (vertical)"),
        7 => tr("transversa"),
        8 => tr("girada 270° (vertical)"),
        _ => String::new(),
    }
}

/// Grados, minutos y segundos, en grados (PRO-24).
fn degrees(m: &exif::Exif, tag: Tag, side: Tag) -> Option<f64> {
    let v = numbers(m, tag);
    let [d, min, s] = v[..] else { return None };
    let v = d + min / 60.0 + s / 3600.0;
    Some(if ["S", "W"].contains(&text(m, side).as_str()) { -v } else { v })
}

fn photo(path: &Path) -> Vec<Section> {
    let mut im = Section::new(tr("Imagen"));
    if let Some(h) = images::header(path) {
        im.add(tr("Formato"), h.format);
        if h.size.0 > 0 {
            im.add(tr("Dimensiones"), trf("%1 píxeles", &[&dimensions(h.size)]));
        }
        if h.frames > 1 {
            im.add(tr("Fotogramas"), h.frames.to_string());
        }
    }
    let Some(m) = safely(|| marks(path)) else { return vec![im] };
    let one = |tag| numbers(&m, tag).first().copied().unwrap_or(0.0);
    let code = |tag| numbers(&m, tag).first().map(|v| *v as u32);

    let mut cam = Section::new(tr("Cámara"));
    let (make, mut model) = (text(&m, Tag::Make), text(&m, Tag::Model));
    if !model.is_empty() && !model.to_lowercase().starts_with(&make.to_lowercase()) {
        model = format!("{make} {model}");
    }
    cam.add(tr("Cámara"), if model.is_empty() { make } else { model });
    cam.add(tr("Objetivo"), text(&m, Tag::LensModel));
    cam.add(tr("Software"), text(&m, Tag::Software));

    let mut shot = Section::new(tr("Toma"));
    let taken = text(&m, Tag::DateTimeOriginal);
    shot.add(tr("Fecha de la foto"), moment(&taken).map_or(taken, |d| format::moment(d, false)));
    shot.add(tr("Exposición"), exposure(one(Tag::ExposureTime)));
    shot.add(tr("Apertura"), Some(digits(one(Tag::FNumber), 2)).filter(|f| !f.is_empty()).map_or(String::new(), |f| format!("f/{f}")));
    shot.add(tr("ISO"), digits(one(Tag::PhotographicSensitivity), 9));
    shot.add(tr("Distancia focal"), with(digits(one(Tag::FocalLength), 4), " mm"));
    shot.add(tr("Focal equivalente 35 mm"), with(digits(one(Tag::FocalLengthIn35mmFilm), 4), " mm"));
    shot.add(tr("Flash"), code(Tag::Flash).map(flash).unwrap_or_default());
    let white = code(Tag::WhiteBalance).map(|w| if w == 0 { tr("automático") } else { tr("manual") });
    shot.add(tr("Balance de blancos"), white.unwrap_or_default());
    shot.add(tr("Orientación"), code(Tag::Orientation).map(orientation).unwrap_or_default());

    let mut place = Section::new(tr("Ubicación"));
    if let (Some(lat), Some(lon)) = (degrees(&m, Tag::GPSLatitude, Tag::GPSLatitudeRef), degrees(&m, Tag::GPSLongitude, Tag::GPSLongitudeRef)) {
        place.rows.push(Row {
            label: tr("Coordenadas"),
            value: format!("{lat:.6}, {lon:.6}"),
            link: format!("https://www.openstreetmap.org/?mlat={lat:.6}&mlon={lon:.6}#map=16/{lat:.6}/{lon:.6}"),
        });
        let below = m.get_field(Tag::GPSAltitudeRef, In::PRIMARY).is_some_and(|f| f.value.get_uint(0) == Some(1));
        let high = digits(one(Tag::GPSAltitude), 5);
        place.add(tr("Altitud"), with(if below && !high.is_empty() { format!("−{high}") } else { high }, " m"));
    }
    vec![im, cam, shot, place]
}

// ---------------------------------------------------------------------------------------------
// Canciones y vídeos
// ---------------------------------------------------------------------------------------------

/// Lo que dicen sus etiquetas.
#[derive(Default)]
struct Tags {
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    track: String,
    genre: String,
    year: String,
    composer: String,
    app: String,
    comment: String,
    /// Cuándo se grabó, en segundos Unix.
    made: Option<i64>,
}

/// Una canción o un vídeo.
struct Av {
    info: MediaInfo,
    tags: Tags,
    container: &'static str,
    /// Bits por segundo de todo el archivo.
    total: u64,
}

impl Av {
    /// Bits por segundo de la pista `i` de audio: si no lo dice y no hay nada más, los del
    /// archivo (PRO-40).
    fn sound_rate(&self, i: usize) -> u64 {
        match self.info.audio.get(i) {
            Some(a) if a.bitrate == 0 && self.info.audio.len() == 1 && self.info.video.is_empty() => self.total,
            Some(a) => a.bitrate,
            None => 0,
        }
    }
}

fn av(path: &Path) -> Option<Av> {
    let mut info = luna_platform::media_info(path).unwrap_or_default();
    // Las etiquetas de una canción las sabe leer Luna; las de un vídeo, Windows.
    let tags = info.video.is_empty().then(|| song(path, &mut info)).flatten();
    if info.video.is_empty() && info.audio.is_empty() {
        return None;
    }
    let size = std::fs::metadata(luna_platform::long_path(path)).map_or(0, |m| m.len());
    let total = if info.duration > 0.0 { (size as f64 * 8.0 / info.duration) as u64 } else { 0 };
    Some(Av { info, tags: tags.unwrap_or_else(|| properties(path)), container: container(path), total })
}

/// Las etiquetas de una canción. Y completa lo que se sabe de cómo suena, que Windows no abre
/// todos los formatos ni calcula bien los de calidad variable.
fn song(path: &Path, info: &mut MediaInfo) -> Option<Tags> {
    let f = BufReader::new(File::open(luna_platform::long_path(path)).ok()?);
    let probe = lofty::probe::Probe::new(f).guess_file_type().ok()?;
    let kind = probe.file_type()?;
    let file = probe.options(lofty::config::ParseOptions::new().read_cover_art(false)).read().ok()?;
    let p = file.properties();
    if info.audio.is_empty() {
        info.audio.push(AudioTrack::default());
    }
    let a = &mut info.audio[0];
    if a.codec.is_empty() {
        a.codec = match kind {
            FileType::Aac | FileType::Mp4 => "AAC",
            FileType::Aiff | FileType::Wav => "PCM",
            FileType::Ape => "Monkey's Audio",
            FileType::Dff | FileType::Dsf => "DSD",
            FileType::Flac => "FLAC",
            FileType::Mpeg => "MP3",
            FileType::Mpc => "Musepack",
            FileType::Opus => "Opus",
            FileType::Vorbis => "Vorbis",
            FileType::Speex => "Speex",
            FileType::WavPack => "WavPack",
            _ => "",
        }
        .into();
    }
    a.rate = p.sample_rate().filter(|v| *v > 0).unwrap_or(a.rate);
    a.channels = p.channels().filter(|v| *v > 0).map_or(a.channels, u32::from);
    a.bitrate = p.audio_bitrate().filter(|v| *v > 0).map_or(a.bitrate, |v| u64::from(v) * 1000);
    if ["PCM", "FLAC", "ALAC", "WavPack", "Monkey's Audio"].contains(&a.codec.as_str()) {
        a.depth = p.bit_depth().filter(|v| *v > 0).map_or(a.depth, u32::from);
    }
    if !p.duration().is_zero() {
        info.duration = p.duration().as_secs_f64();
    }

    // Puede llevar etiquetas de varias clases: primero, las propias de su formato.
    let main = file.primary_tag();
    let all: Vec<&lofty::tag::Tag> = main.into_iter().chain(file.tags().iter().filter(|t| main.is_none_or(|m| m.tag_type() != t.tag_type()))).collect();
    let get = |keys: &[ItemKey]| {
        let of = |t: &&lofty::tag::Tag, k: ItemKey| t.get_strings(k).map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("; ");
        keys.iter().flat_map(|k| all.iter().map(move |t| of(t, *k))).find(|s| !s.is_empty()).unwrap_or_default()
    };
    let (track, total) = (get(&[ItemKey::TrackNumber]), get(&[ItemKey::TrackTotal]));
    // iTunes guarda cosas suyas (el volumen, los silencios) como comentarios con nombre.
    let notes = |t: &&lofty::tag::Tag| {
        let own = t.get_items(ItemKey::Comment).filter(|i| !i.description().starts_with("iTun"));
        own.filter_map(|i| i.value().text()).map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("; ")
    };
    Some(Tags {
        title: get(&[ItemKey::TrackTitle]),
        artist: get(&[ItemKey::TrackArtist]),
        album: get(&[ItemKey::AlbumTitle]),
        album_artist: get(&[ItemKey::AlbumArtist]),
        track: if track.is_empty() || total.is_empty() || total == "0" { track } else { trf("%1 de %2", &[&track, &total]) },
        genre: get(&[ItemKey::Genre]),
        year: get(&[ItemKey::RecordingDate, ItemKey::Year, ItemKey::ReleaseDate]),
        composer: get(&[ItemKey::Composer]),
        app: get(&[ItemKey::EncoderSoftware, ItemKey::EncoderSettings, ItemKey::EncodedBy]),
        comment: all.iter().map(notes).find(|s| !s.is_empty()).unwrap_or_default(),
        made: None,
    })
}

/// Las de un vídeo, o una canción de las que solo conoce Windows (WMA).
fn properties(path: &Path) -> Tags {
    let Some(d) = Details::open(path) else { return Tags::default() };
    let any = |names: &[&str]| names.iter().map(|n| d.text(n)).find(|s| !s.is_empty()).unwrap_or_default();
    Tags {
        title: any(&["System.Title"]),
        artist: any(&["System.Music.Artist", "System.Author"]),
        album: any(&["System.Music.AlbumTitle"]),
        album_artist: any(&["System.Music.AlbumArtist"]),
        track: any(&["System.Music.TrackNumber"]),
        genre: any(&["System.Music.Genre"]),
        year: any(&["System.Media.Year"]),
        composer: any(&["System.Music.Composer"]),
        app: any(&["System.Media.EncodedBy", "System.ApplicationName"]),
        comment: any(&["System.Comment"]),
        made: d.time("System.Media.DateEncoded"),
    }
}

/// Cómo se llama el formato del archivo, que no siempre es el de su extensión (PRO-35).
fn container(path: &Path) -> &'static str {
    let mut head = [0u8; 512];
    let n = File::open(luna_platform::long_path(path)).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    let h = &head[..n];
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let at = |i: usize, s: &[u8]| h.get(i..i + s.len()) == Some(s);
    if [b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip"].iter().any(|s| at(4, *s)) {
        return match ext.as_str() {
            "mov" => "QuickTime",
            "3gp" | "3g2" => "3GP",
            _ => "MPEG-4",
        };
    }
    let adts = h.len() > 1 && h[0] == 0xFF && h[1] & 0xF6 == 0xF0;
    match h {
        _ if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) => if ext == "webm" { "WebM" } else { "Matroska" },
        _ if (at(0, b"RIFF") || at(0, b"RF64")) && at(8, b"WAVE") => "WAV",
        _ if at(0, b"RIFF") && at(8, b"AVI ") => "AVI",
        _ if at(0, b"fLaC") => "FLAC",
        _ if at(0, b"OggS") => "Ogg",
        _ if at(0, &[0x30, 0x26, 0xB2, 0x75]) => "ASF (Windows Media)",
        _ if at(0, b"FLV") => "Flash Video",
        _ if at(0, b"FORM") => "AIFF",
        _ if at(0, b"MAC ") => "Monkey's Audio",
        _ if at(0, b"wvpk") => "WavPack",
        _ if at(0, b"MPCK") || at(0, b"MP+") => "Musepack",
        _ if at(0, b"#!AMR") => "AMR",
        _ if at(0, b"DSD ") => "DSD (DSF)",
        _ if at(0, &[0, 0, 1, 0xBA]) => "MPEG-PS",
        _ if (at(0, b"G") && at(188, b"G")) || (at(4, b"G") && at(196, b"G")) => "MPEG-TS",
        _ if adts || (at(0, b"ID3") && ext == "aac") => "ADTS (AAC)",
        [0xFF, b, ..] if b & 0xE0 == 0xE0 => "MP3",
        _ if at(0, b"ID3") => "MP3",
        _ => "",
    }
}

fn codec(name: &str, profile: &str) -> String {
    if profile.is_empty() { name.into() } else { format!("{name} · {profile}") }
}

fn sections(av: Av) -> Vec<Section> {
    let (t, info) = (&av.tags, &av.info);
    let film = !info.video.is_empty();
    let mut g = Section::new(tr("General"));
    g.add(tr("Título"), &t.title);
    g.add(tr("Artista"), &t.artist);
    g.add(tr("Álbum"), &t.album);
    g.add(tr("Artista del álbum"), &t.album_artist);
    g.add(tr("Pista"), &t.track);
    g.add(tr("Género"), &t.genre);
    if !film {
        g.add(tr("Año"), &t.year);
    }
    g.add(tr("Compositor"), &t.composer);
    g.add(tr("Contenedor"), av.container);
    g.add(tr("Duración"), duration(info.duration));
    g.add(tr("Tasa de bits total"), bitrate(av.total));
    if film {
        // Las cámaras sin la hora puesta empiezan a contar en 1904 o en 1970.
        g.add(tr("Fecha de codificación"), t.made.filter(|s| *s > 366 * 86_400).map(|s| format::moment_at(s, false)).unwrap_or_default());
    }
    g.add(tr("Aplicación"), &t.app);
    g.add(tr("Comentario"), &t.comment);
    let mut out = vec![g];

    for (i, v) in info.video.iter().enumerate() {
        out.push(picture(v, if info.video.len() > 1 { trf("Vídeo %1", &[&(i + 1).to_string()]) } else { tr("Vídeo") }));
    }
    for (i, a) in info.audio.iter().enumerate() {
        let mut s = Section::new(if info.audio.len() > 1 { trf("Audio %1", &[&(i + 1).to_string()]) } else { tr("Audio") });
        s.add(tr("Códec"), codec(&a.codec, &a.profile));
        s.add(tr("Canales"), match a.channels {
            0 => String::new(),
            1 => tr("1 (mono)"),
            2 => tr("2 (estéreo)"),
            n => n.to_string(),
        });
        s.add(tr("Frecuencia de muestreo"), with(digits(f64::from(a.rate) / 1000.0, 4), " kHz"));
        s.add(tr("Tasa de bits"), bitrate(av.sound_rate(i)));
        if a.depth > 0 {
            s.add(tr("Profundidad"), trf("%1 bits", &[&a.depth.to_string()]));
        }
        s.add(tr("Idioma"), language(&a.language));
        out.push(s);
    }
    let mut s = Section::new(tr("Subtítulos"));
    let names: Vec<String> = info.subtitles.iter().map(|(code, kind)| Some(language(code)).filter(|l| !l.is_empty()).unwrap_or_else(|| kind.clone())).filter(|s| !s.is_empty()).collect();
    s.add(tr("Pistas"), names.join(", "));
    out.push(s);
    out
}

fn picture(v: &VideoTrack, title: String) -> Section {
    let mut s = Section::new(title);
    s.add(tr("Códec"), codec(&v.codec, &v.profile));
    s.add(tr("Resolución"), dimensions(v.size));
    s.add(tr("Relación de aspecto"), aspect(v.size, v.pixel));
    s.add(tr("Fotogramas por segundo"), digits(v.fps, 5));
    s.add(tr("Tasa de bits"), bitrate(v.bitrate));
    if v.depth > 0 {
        s.add(tr("Profundidad de color"), trf("%1 bits", &[&v.depth.to_string()]));
    }
    s.add("HDR".into(), match v.hdr {
        Some(Hdr::Pq) => "HDR10 (PQ)",
        Some(Hdr::Hlg) => "HLG",
        None => "",
    });
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::jpeg::JpegEncoder;
    use image::ImageEncoder;
    use luna_core::i18n;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    fn rows(s: &[Section]) -> Vec<(String, Vec<(String, String)>)> {
        s.iter().map(|s| (s.title.clone(), s.rows.iter().map(|r| (r.label.clone(), r.value.clone())).collect())).collect()
    }

    fn of<'a>(all: &'a [(String, Vec<(String, String)>)], title: &str) -> Vec<(&'a str, &'a str)> {
        let s = all.iter().find(|s| s.0 == title).unwrap_or_else(|| panic!("falta «{title}» en {all:?}"));
        s.1.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect()
    }

    /// Una foto con las marcas que se digan.
    fn jpg(path: &Path, marks: &[(Tag, Value)]) {
        let fields: Vec<exif::Field> = marks.iter().map(|(tag, value)| exif::Field { tag: *tag, ifd_num: In::PRIMARY, value: match value {
            Value::Ascii(v) => Value::Ascii(v.clone()),
            Value::Short(v) => Value::Short(v.clone()),
            Value::Byte(v) => Value::Byte(v.clone()),
            Value::Rational(v) => Value::Rational(v.clone()),
            _ => unreachable!(),
        } }).collect();
        let mut w = exif::experimental::Writer::new();
        fields.iter().for_each(|f| w.push_field(f));
        let mut tiff = std::io::Cursor::new(Vec::new());
        w.write(&mut tiff, false).unwrap();
        let mut out = Vec::new();
        let mut e = JpegEncoder::new(&mut out);
        e.set_exif_metadata(tiff.into_inner()).unwrap();
        e.write_image(&[90; 40 * 30 * 3], 40, 30, image::ExtendedColorType::Rgb8).unwrap();
        std::fs::write(path, out).unwrap();
    }

    fn ascii(s: &str) -> Value {
        Value::Ascii(vec![s.as_bytes().to_vec()])
    }

    fn ratio(v: &[(u32, u32)]) -> Value {
        Value::Rational(v.iter().map(|(num, denom)| exif::Rational { num: *num, denom: *denom }).collect())
    }

    /// PRO-20…24.
    #[test]
    fn una_foto() {
        i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("año 1.jpg");
        jpg(&p, &[
            (Tag::Make, ascii("NIKON CORPORATION")), (Tag::Model, ascii("D750")), (Tag::LensModel, ascii("50mm f/1.8")),
            (Tag::DateTimeOriginal, ascii("2024:03:07 14:05:09")), (Tag::ExposureTime, ratio(&[(10, 1250)])), (Tag::FNumber, ratio(&[(28, 10)])),
            (Tag::PhotographicSensitivity, Value::Short(vec![400])), (Tag::FocalLength, ratio(&[(50, 1)])),
            (Tag::FocalLengthIn35mmFilm, Value::Short(vec![75])), (Tag::Flash, Value::Short(vec![0x59])), (Tag::WhiteBalance, Value::Short(vec![0])),
            (Tag::Orientation, Value::Short(vec![6])),
            (Tag::GPSLatitudeRef, ascii("N")), (Tag::GPSLatitude, ratio(&[(40, 1), (25, 1), (30, 1)])),
            (Tag::GPSLongitudeRef, ascii("W")), (Tag::GPSLongitude, ratio(&[(3, 1), (42, 1), (0, 1)])),
            (Tag::GPSAltitudeRef, Value::Byte(vec![0])), (Tag::GPSAltitude, ratio(&[(6675, 10)])),
        ]);
        let s = details(&p, "image/jpeg");
        let r = rows(&s);
        // Se dan las medidas de como se ve: está girada.
        assert_eq!(of(&r, "Imagen"), [("Formato", "JPEG"), ("Dimensiones", "30 × 40 píxeles")]);
        assert_eq!(of(&r, "Cámara"), [("Cámara", "NIKON CORPORATION D750"), ("Objetivo", "50mm f/1.8")]);
        assert_eq!(of(&r, "Toma"), [
            ("Fecha de la foto", "7 de marzo de 2024, 14:05:09"), ("Exposición", "1/125 s"), ("Apertura", "f/2.8"), ("ISO", "400"),
            ("Distancia focal", "50 mm"), ("Focal equivalente 35 mm", "75 mm"), ("Flash", "disparado, automático, con reducción de ojos rojos"),
            ("Balance de blancos", "automático"), ("Orientación", "girada 90° (vertical)"),
        ]);
        assert_eq!(of(&r, "Ubicación"), [("Coordenadas", "40.425000, -3.700000"), ("Altitud", "667.5 m")]);
        assert_eq!(s[3].rows[0].link, "https://www.openstreetmap.org/?mlat=40.425000&mlon=-3.700000#map=16/40.425000/-3.700000");
        assert_eq!(brief(&p, "image/jpeg").unwrap(), "30 × 40");

        // Ni marca repetida ni apartados vacíos. Y lo que no es una foto no tiene nada.
        let q = d.path().join("b.jpg");
        jpg(&q, &[(Tag::Make, ascii("Canon")), (Tag::Model, ascii("Canon EOS R6")), (Tag::DateTimeOriginal, ascii("2025:01:09 08:00:00")), (Tag::ExposureTime, ratio(&[(5, 2)]))]);
        let r = rows(&details(&q, "image/jpeg"));
        assert_eq!((of(&r, "Cámara"), r.len()), (vec![("Cámara", "Canon EOS R6")], 3));
        assert_eq!(of(&r, "Toma")[1], ("Exposición", "2.5 s"));
        let bad = d.path().join("c.jpg");
        std::fs::write(&bad, "no es una foto").unwrap();
        assert!(details(&bad, "image/jpeg").is_empty() && brief(&bad, "image/jpeg").is_none());

        // PRO-45: las que no dicen cuándo se hicieron llevan la fecha del archivo.
        let t = Task::default();
        assert_eq!(photo_range(&[p.clone(), q.clone()], &t).unwrap(), "del 7 mar 2024 al 9 ene 2025");
        assert_eq!(photo_range(&[p.clone(), p.clone()], &t).unwrap(), "todas del 7 mar 2024");
        assert_eq!(photo_range(&[bad], &t).unwrap(), format!("todas del {}", format::day(Local::now().date_naive())));
        t.cancel.cancel();
        assert_eq!(photo_range(&[p, q], &t), None);
    }

    /// Un WAV de silencio de `seconds` segundos.
    fn wav(path: &Path, seconds: u32) {
        let (rate, data) = (44_100u32, 44_100 * 4 * seconds);
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend((36 + data).to_le_bytes());
        b.extend(b"WAVEfmt ");
        for v in [16u32.to_le_bytes(), [1, 0, 2, 0], rate.to_le_bytes(), (rate * 4).to_le_bytes(), [4, 0, 16, 0]] {
            b.extend(v);
        }
        b.extend(b"data");
        b.extend(data.to_le_bytes());
        b.resize(b.len() + data as usize, 0);
        std::fs::write(path, b).unwrap();
    }

    /// PRO-33…40, PRV-23.
    #[test]
    #[cfg(windows)]
    fn una_cancion() {
        use lofty::config::WriteOptions;
        use lofty::tag::{ItemValue, Tag, TagExt, TagItem, TagType};
        i18n::init("es");
        let _com = luna_platform::ComGuard::new();
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("canción.wav");
        wav(&p, 3);
        let mut t = Tag::new(TagType::Id3v2);
        for (k, v) in [
            (ItemKey::TrackTitle, "Una"), (ItemKey::TrackArtist, "Nadie"), (ItemKey::AlbumTitle, "Ninguno"), (ItemKey::AlbumArtist, "Varios"),
            (ItemKey::TrackNumber, "3"), (ItemKey::TrackTotal, "12"), (ItemKey::Genre, "Folclore"), (ItemKey::RecordingDate, "2016"),
            (ItemKey::Composer, "Alguien"), (ItemKey::Comment, "De prueba"),
        ] {
            assert!(t.insert_text(k, v.into()), "{k:?}");
        }
        let mut own = TagItem::new(ItemKey::Comment, ItemValue::Text(" 00000000 00000210 00000A5C".into()));
        own.set_description("iTunSMPB".into());
        assert!(t.push(own));
        t.save_to_path(&p, WriteOptions::default()).unwrap();
        assert!(std::fs::read(&p).unwrap().windows(8).any(|w| w == b"iTunSMPB"));
        let r = rows(&details(&p, "audio/x-wav"));
        let g = of(&r, "General");
        assert_eq!(g[..10], [
            ("Título", "Una"), ("Artista", "Nadie"), ("Álbum", "Ninguno"), ("Artista del álbum", "Varios"), ("Pista", "3 de 12"), ("Género", "Folclore"),
            ("Año", "2016"), ("Compositor", "Alguien"), ("Contenedor", "WAV"), ("Duración", "0:03"),
        ]);
        assert_eq!(g[10..], [("Tasa de bits total", "1.4 Mb/s"), ("Comentario", "De prueba")]);
        assert_eq!(of(&r, "Audio"), [("Códec", "PCM"), ("Canales", "2 (estéreo)"), ("Frecuencia de muestreo", "44.1 kHz"), ("Tasa de bits", "1.4 Mb/s"), ("Profundidad", "16 bits")]);
        assert_eq!(r.len(), 2);
        let s: Vec<String> = summary(&p, "audio/x-wav").into_iter().map(|(a, b)| format!("{a}: {b}")).collect();
        assert_eq!(s.join(" | "), "Título: Una | Artista: Nadie | Álbum: Ninguno | Duración: 0:03 | Códec: PCM | Canales: 2 (estéreo) | Frecuencia de muestreo: 44.1 kHz | Tasa de bits: 1.4 Mb/s");
        assert_eq!(brief(&p, "audio/x-wav").unwrap(), "1.4 Mb/s · 0:03");
    }

    /// Un vídeo sin comprimir, de `n` fotogramas de un color.
    fn avi(path: &Path, (w, h): (u32, u32), n: u32) {
        let chunk = |id: &[u8], body: &[u8]| [id, &(body.len() as u32).to_le_bytes(), body, &[0][..body.len() % 2]].concat();
        let list = |id: &[u8], body: &[u8]| chunk(b"LIST", &[id, body].concat());
        let nums = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let frame = [200u8, 120, 40, 0].repeat((w * h) as usize);
        let avih = nums(&[40_000, frame.len() as u32 * 25, 0, 0x10, n, 0, 1, frame.len() as u32, w, h, 0, 0, 0, 0]);
        let strh = [b"vidsDIB ".to_vec(), nums(&[0, 0, 0, 1, 25, 0, n, frame.len() as u32, u32::MAX, 0, 0, w | h << 16])].concat();
        let strf = nums(&[40, w, h, 1 | 32 << 16, 0, frame.len() as u32, 0, 0, 0, 0]);
        let hdrl = list(b"hdrl", &[chunk(b"avih", &avih), list(b"strl", &[chunk(b"strh", &strh), chunk(b"strf", &strf)].concat())].concat());
        let movi = list(b"movi", &(0..n).flat_map(|_| chunk(b"00db", &frame)).collect::<Vec<u8>>());
        let index: Vec<u8> = (0..n).flat_map(|i| [b"00db".to_vec(), nums(&[0x10, 4 + i * (frame.len() as u32 + 8), frame.len() as u32])].concat()).collect();
        std::fs::write(path, chunk(b"RIFF", &[&b"AVI "[..], &hdrl, &movi, &chunk(b"idx1", &index)].concat())).unwrap();
    }

    /// PRO-37, PRO-38. Lo que no es un vídeo, aunque se llame así, no tiene nada (PRO-30).
    #[test]
    fn un_video() {
        i18n::init("es");
        let _com = luna_platform::ComGuard::new();
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("vídeo.avi");
        avi(&p, (320, 180), 50);
        let r = rows(&details(&p, "video/x-msvideo"));
        let g = of(&r, "General");
        assert!(g.contains(&("Contenedor", "AVI")) && g.contains(&("Duración", "0:02")), "{g:?}");
        let v = of(&r, "Vídeo");
        assert!([("Resolución", "320 × 180"), ("Relación de aspecto", "16:9"), ("Fotogramas por segundo", "25")].iter().all(|x| v.contains(x)), "{v:?}");
        assert_eq!(brief(&p, "video/x-msvideo").unwrap(), "320 × 180 · 0:02");
        let bad = d.path().join("texto.mp4");
        std::fs::write(&bad, "no es un vídeo").unwrap();
        assert!(details(&bad, "video/mp4").is_empty() && brief(&bad, "video/mp4").is_none());
    }

    #[test]
    fn como_se_escribe() {
        assert_eq!([0.0, 59.6, 187.2, 3723.0].map(duration), ["", "1:00", "3:07", "1:02:03"]);
        assert_eq!([0, 192_400, 1_000_000, 4_350_000].map(bitrate), ["", "192 kb/s", "1.0 Mb/s", "4.3 Mb/s"]);
        assert_eq!([(25.0, 5), (23.976_02, 5), (59.94, 5), (44.1, 4), (96.0, 4), (11.025, 4), (0.0, 4)].map(|(x, n)| digits(x, n)), ["25", "23.976", "59.94", "44.1", "96", "11.03", ""]);
        assert_eq!([((1920, 1080), (1, 1)), ((1920, 804), (0, 0)), ((720, 576), (16, 15)), ((0, 5), (1, 1))].map(|(s, p)| aspect(s, p)), ["16:9", "2.39:1", "4:3", ""]);
        assert_eq!(["spa", "es-ES", "en", "ger", "und", "", "tlh"].map(language), ["español", "español", "English", "Deutsch", "", "", "tlh"]);
        assert_eq!([0.008, 0.5, 0.4, 2.5, 30.0, 0.0].map(exposure), ["1/125 s", "1/2 s", "0.4 s", "2.5 s", "30 s", ""]);
    }

    /// Un PDF de una página por color, cada una de 200 × 100 puntos.
    fn pdf(path: &Path, colors: &[&str]) {
        let kids: Vec<String> = (0..colors.len()).map(|i| format!("{} 0 R", 3 + i * 2)).collect();
        let mut objects = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_string(), format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), colors.len())];
        for (i, c) in colors.iter().enumerate() {
            let body = format!("{c} rg 0 0 100 100 re f");
            objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources << >> /Contents {} 0 R >>", 4 + i * 2));
            objects.push(format!("<< /Length {} >>\nstream\n{body}\nendstream", body.len()));
        }
        let (mut out, mut at) = ("%PDF-1.4\n".to_string(), Vec::new());
        for (i, o) in objects.iter().enumerate() {
            at.push(out.len());
            out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let xref = out.len();
        out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        at.iter().for_each(|a| out += &format!("{a:010} 00000 n \n"));
        out += &format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
        std::fs::write(path, out).unwrap();
    }

    /// PRV-19, PRV-20.
    #[test]
    fn las_paginas_de_un_pdf() {
        let _com = luna_platform::ComGuard::new();
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("informe nº 1.pdf");
        pdf(&p, &["1 0 0", "0 0 1"]);
        let at = |i: &luna_platform::RgbaImage, x: u32, y: u32| { let k = ((y * i.width + x) * 4) as usize; [i.pixels[k], i.pixels[k + 1], i.pixels[k + 2], i.pixels[k + 3]] };
        // Cabe justo en el hueco, aunque la página sea más pequeña.
        let a = luna_platform::pdf_page(&p, 0, (800, 800)).unwrap();
        assert_eq!((a.pages, a.image.width, a.image.height), (2, 800, 400));
        assert_eq!((at(&a.image, 100, 200), at(&a.image, 700, 200)), ([255, 0, 0, 255], [255, 255, 255, 255]));
        let b = luna_platform::pdf_page(&p, 1, (800, 100)).unwrap();
        assert_eq!((b.image.width, b.image.height, at(&b.image, 20, 50)), (200, 100, [0, 0, 255, 255]));
        std::fs::write(&p, "%PDF-1.4\nestropeado").unwrap();
        assert!(luna_platform::pdf_page(&p, 0, (800, 800)).is_none());
    }

    /// PRV-42…50, sin volumen: ninguna prueba hace ruido.
    #[test]
    fn un_fragmento() {
        use luna_platform::{AudioClip, ClipState};
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.wav");
        wav(&p, 6);
        let clip = AudioClip::new(&p, "audio/wav", 2.0, 0.0, Arc::new(|| {}));
        let until = |what: ClipState| {
            let t = Instant::now();
            while clip.now().state != what && clip.now().state != ClipState::Failed {
                assert!(t.elapsed() < Duration::from_secs(20), "esperando {what:?}: {:?}", clip.now());
                std::thread::sleep(Duration::from_millis(5));
            }
            clip.now()
        };
        let n = until(ClipState::Playing);
        if n.state == ClipState::Failed {
            return eprintln!("sin sonido en este equipo");
        }
        // El trozo de en medio.
        assert_eq!((n.start, n.length), (2.0, 2.0));
        let t = Instant::now();
        while clip.now().at < 0.2 {
            assert!(t.elapsed() < Duration::from_secs(10), "no avanza: {:?}", clip.now());
            std::thread::sleep(Duration::from_millis(5));
        }
        clip.pause(true);
        // La orden tarda un poco en llegar; a partir de ahí, quieto.
        let quiet = || {
            let before = clip.now();
            std::thread::sleep(Duration::from_millis(700));
            before == clip.now()
        };
        assert!((0..6).any(|_| quiet()) && clip.now().state == ClipState::Paused, "{:?}", clip.now());
        clip.pause(false);
        let end = until(ClipState::Finished);
        assert!(end.at > 1.9, "{end:?}");

        // Lo que no suena, se dice.
        std::fs::write(&p, "no es una canción").unwrap();
        let clip = AudioClip::new(&p, "audio/wav", 2.0, 0.0, Arc::new(|| {}));
        let t = Instant::now();
        while clip.now().state != ClipState::Failed {
            assert!(t.elapsed() < Duration::from_secs(20), "{:?}", clip.now());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Para mirar a mano lo que se saca de un archivo, y lo que tarda en verse: `LUNA_MEDIA=ruta`.
    #[test]
    #[ignore]
    fn a_mano() {
        i18n::init("es");
        let _com = luna_platform::ComGuard::new();
        for p in std::env::var("LUNA_MEDIA").unwrap().split('|') {
            let mime = luna_core::mime::from_name(p);
            println!("== {p} ({mime}): {:?}", brief(Path::new(p), mime));
            let start = Instant::now();
            if let Some(i) = crate::images::open(Path::new(p), (1200, 800)) {
                eprintln!("{:?} de {:?}, en {:?}", i.image.dimensions(), i.full, start.elapsed());
            }
            // Si suena, y qué trozo: sin volumen.
            if mime.starts_with("audio/") {
                let clip = luna_platform::AudioClip::new(Path::new(p), mime, 30.0, 0.0, Arc::new(|| {}));
                let start = Instant::now();
                while clip.now().at < 0.5 && clip.now().state != luna_platform::ClipState::Failed && start.elapsed().as_secs() < 10 {
                    std::thread::sleep(Duration::from_millis(10));
                }
                println!("  suena: {:?}", clip.now());
            }
            for s in details(Path::new(p), mime) {
                println!("  [{}] {}", s.title, s.rows.iter().map(|r| format!("{}: {}", r.label, r.value)).collect::<Vec<_>>().join(" | "));
            }
        }
    }
}
