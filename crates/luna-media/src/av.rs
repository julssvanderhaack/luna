//! What an audio or video file says of itself (PRO-30 to 43), the summary
//! for the status bar (STA-04) and the line of the preview (PRV-23).
//!
//! Luna 1.5.1 asked FFmpeg's libraries. Here `ffprobe`, of the same
//! project, is run when it is installed; without it audio files are still
//! read, in Rust, through `lofty` (tags, duration, bit rate), and video
//! files give nothing. Either way the result is a [`Probe`], and every text
//! is made from that by functions that touch no file.

use crate::i18n::{long_date, tr};
use crate::run::{run, Cmd};
use crate::{Cancel, Section};
use luna_core::i18n::Lang;
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StreamKind {
    Video,
    Audio,
    Subtitle,
    #[default]
    Other,
}

/// One stream of a file, as ffprobe names things. Zero and empty mean
/// «not known».
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stream {
    pub kind: StreamKind,
    /// FFmpeg's short name: `h264`, `aac`, `pcm_s16le`…
    pub codec: String,
    pub profile: String,
    pub width: u32,
    pub height: u32,
    /// The shape of a pixel, (1, 1) when square.
    pub pixel_aspect: (u32, u32),
    /// Frames per second as a fraction.
    pub frame_rate: (u64, u64),
    pub bit_rate: f64,
    pub bits_per_raw_sample: u32,
    pub bits_per_sample: u32,
    pub pix_fmt: String,
    pub color_transfer: String,
    pub dolby_vision: bool,
    pub duration: f64,
    pub channels: u32,
    pub sample_rate: u32,
    /// PRO-31: a cover embedded in a song is not a video.
    pub attached_pic: bool,
    pub tags: Vec<(String, String)>,
}

/// A file as ffprobe (or lofty) describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    /// FFmpeg's name of the container: `mov,mp4,m4a,3gp,3g2,mj2`, `mp3`…
    pub format: String,
    pub format_long: String,
    /// Seconds.
    pub duration: f64,
    /// Bits per second, of the whole file.
    pub bit_rate: f64,
    pub tags: Vec<(String, String)>,
    pub streams: Vec<Stream>,
}

/// PRO-32: tags are looked up without minding capitals.
fn tag_in<'a>(tags: &'a [(String, String)], key: &str) -> &'a str {
    tags.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map_or("", |(_, v)| v.trim())
}

impl Probe {
    /// Real video streams: covers left out (PRO-31).
    pub fn videos(&self) -> Vec<&Stream> {
        self.streams.iter().filter(|s| s.kind == StreamKind::Video && !s.attached_pic).collect()
    }

    pub fn audios(&self) -> Vec<&Stream> {
        self.streams.iter().filter(|s| s.kind == StreamKind::Audio).collect()
    }

    /// PRO-32: from the container and, failing that, from the first audio
    /// stream, where Ogg keeps them.
    pub fn tag(&self, key: &str) -> &str {
        let v = tag_in(&self.tags, key);
        if !v.is_empty() {
            return v;
        }
        self.audios().first().map_or("", |a| tag_in(&a.tags, key))
    }
}

/// PRO-30: ffprobe bounded to 2 MiB of probing and 2 s of analysis, so
/// that a file on a slow server does not hold a worker for long.
pub fn ffprobe_command(path: &Path) -> Cmd {
    Cmd::new("ffprobe")
        .arg("-v")
        .arg("error")
        .arg("-probesize")
        .arg("2097152")
        .arg("-analyzeduration")
        .arg("2000000")
        .arg("-show_format")
        .arg("-show_streams")
        .arg("-of")
        .arg("default=noprint_wrappers=0:nokey=0")
        .arg("-i")
        .path(path)
}

fn fraction(s: &str, sep: char) -> (u64, u64) {
    let mut parts = s.split(sep);
    let n = parts.next().and_then(|p| p.trim().parse().ok()).unwrap_or(0);
    let d = parts.next().and_then(|p| p.trim().parse().ok()).unwrap_or(0);
    (n, d)
}

fn num<T: std::str::FromStr + Default>(s: &str) -> T {
    s.trim().parse().unwrap_or_default()
}

/// The output of [`ffprobe_command`] as a [`Probe`]: `[STREAM]` and
/// `[FORMAT]` blocks of `key=value` lines. `None` when there is no format
/// block, which is what a file ffprobe cannot open gives.
pub fn parse_ffprobe(text: &str) -> Option<Probe> {
    let mut probe = Probe::default();
    let mut stream: Option<Stream> = None;
    let mut rates = ((0, 0), (0, 0)); // average and nominal frame rate
    let (mut in_format, mut seen_format, mut in_side) = (false, false, false);
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        match line {
            "[STREAM]" => {
                stream = Some(Stream::default());
                rates = ((0, 0), (0, 0));
                continue;
            }
            "[/STREAM]" => {
                if let Some(mut s) = stream.take() {
                    // What FFmpeg guesses: the average rate, else the nominal one.
                    s.frame_rate = if rates.0 .0 > 0 && rates.0 .1 > 0 { rates.0 } else { rates.1 };
                    probe.streams.push(s);
                }
                continue;
            }
            "[FORMAT]" => {
                in_format = true;
                seen_format = true;
                continue;
            }
            "[/FORMAT]" => {
                in_format = false;
                continue;
            }
            "[SIDE_DATA]" => {
                in_side = true;
                continue;
            }
            "[/SIDE_DATA]" => {
                in_side = false;
                continue;
            }
            _ => {}
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let known = |v: &str| if v == "N/A" || v == "unknown" { String::new() } else { v.to_string() };
        if let Some(s) = stream.as_mut() {
            if in_side {
                if key == "side_data_type" && value.contains("DOVI") {
                    s.dolby_vision = true;
                }
                continue;
            }
            if let Some(tag) = key.strip_prefix("TAG:") {
                s.tags.push((tag.to_string(), value.to_string()));
                continue;
            }
            match key {
                "codec_type" => {
                    s.kind = match value {
                        "video" => StreamKind::Video,
                        "audio" => StreamKind::Audio,
                        "subtitle" => StreamKind::Subtitle,
                        _ => StreamKind::Other,
                    }
                }
                "codec_name" => s.codec = known(value),
                "profile" => s.profile = known(value),
                "width" => s.width = num(value),
                "height" => s.height = num(value),
                "sample_aspect_ratio" => {
                    let (n, d) = fraction(value, ':');
                    s.pixel_aspect = (n as u32, d as u32);
                }
                "avg_frame_rate" => rates.0 = fraction(value, '/'),
                "r_frame_rate" => rates.1 = fraction(value, '/'),
                "bit_rate" => s.bit_rate = num(value),
                "bits_per_raw_sample" => s.bits_per_raw_sample = num(value),
                "bits_per_sample" => s.bits_per_sample = num(value),
                "pix_fmt" => s.pix_fmt = known(value),
                "color_transfer" => s.color_transfer = known(value),
                "duration" => s.duration = num(value),
                "channels" => s.channels = num(value),
                "sample_rate" => s.sample_rate = num(value),
                "DISPOSITION:attached_pic" => s.attached_pic = value == "1",
                _ => {}
            }
        } else if in_format {
            if let Some(tag) = key.strip_prefix("TAG:") {
                probe.tags.push((tag.to_string(), value.to_string()));
                continue;
            }
            match key {
                "format_name" => probe.format = known(value),
                "format_long_name" => probe.format_long = known(value),
                "duration" => probe.duration = num(value),
                "bit_rate" => probe.bit_rate = num(value),
                _ => {}
            }
        }
    }
    seen_format.then_some(probe)
}

/// The file through lofty: audio only, one stream, the tags under the
/// names FFmpeg gives them.
fn probe_with_lofty(path: &Path) -> Option<Probe> {
    use lofty::config::ParseOptions;
    use lofty::file::{AudioFile as _, FileType, TaggedFileExt as _};
    use lofty::tag::{Accessor as _, ItemKey};
    // Covers are not read: they can be megabytes and nothing here shows them.
    let file = lofty::probe::Probe::open(path)
        .ok()?
        .options(ParseOptions::new().read_cover_art(false))
        .guess_file_type()
        .ok()?
        .read()
        .ok()?;
    let (format, codec) = match file.file_type() {
        FileType::Mpeg => ("mp3", "mp3"),
        FileType::Flac => ("flac", "flac"),
        FileType::Vorbis => ("ogg", "vorbis"),
        FileType::Opus => ("ogg", "opus"),
        FileType::Speex => ("ogg", "speex"),
        FileType::Wav => ("wav", "pcm_s16le"),
        FileType::Aiff => ("aiff", "pcm_s16be"),
        FileType::Mp4 => ("mov,mp4,m4a,3gp,3g2,mj2", "aac"),
        FileType::Aac => ("aac", "aac"),
        FileType::Ape => ("ape", "ape"),
        FileType::WavPack => ("wv", "wavpack"),
        FileType::Mpc => ("mpc", "musepack"),
        _ => ("", ""),
    };
    let p = file.properties();
    let mut tags = Vec::new();
    if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
        let mut put = |key: &str, value: Option<String>| {
            if let Some(v) = value.filter(|v| !v.trim().is_empty()) {
                tags.push((key.to_string(), v));
            }
        };
        put("title", tag.title().map(|s| s.to_string()));
        put("artist", tag.artist().map(|s| s.to_string()));
        put("album", tag.album().map(|s| s.to_string()));
        put("album_artist", tag.get_string(&ItemKey::AlbumArtist).map(str::to_string));
        put("track", tag.track().map(|n| n.to_string()));
        put("tracktotal", tag.track_total().map(|n| n.to_string()));
        put("genre", tag.genre().map(|s| s.to_string()));
        let date = tag.get_string(&ItemKey::RecordingDate).map(str::to_string);
        put("date", date.or_else(|| tag.year().map(|y| y.to_string())));
        put("composer", tag.get_string(&ItemKey::Composer).map(str::to_string));
        put("encoder", tag.get_string(&ItemKey::EncoderSoftware).map(str::to_string));
        put("encoded_by", tag.get_string(&ItemKey::EncodedBy).map(str::to_string));
        put("comment", tag.comment().map(|s| s.to_string()));
    }
    let lossless = matches!(
        file.file_type(),
        FileType::Flac | FileType::Wav | FileType::Aiff | FileType::Ape | FileType::WavPack
    );
    let stream = Stream {
        kind: StreamKind::Audio,
        codec: codec.to_string(),
        bit_rate: f64::from(p.audio_bitrate().unwrap_or(0)) * 1000.0,
        bits_per_sample: if lossless { u32::from(p.bit_depth().unwrap_or(0)) } else { 0 },
        channels: u32::from(p.channels().unwrap_or(0)),
        sample_rate: p.sample_rate().unwrap_or(0),
        duration: p.duration().as_secs_f64(),
        ..Stream::default()
    };
    Some(Probe {
        format: format.to_string(),
        format_long: String::new(),
        duration: p.duration().as_secs_f64(),
        bit_rate: f64::from(p.overall_bitrate().unwrap_or(0)) * 1000.0,
        tags,
        streams: vec![stream],
    })
}

/// PRO-30: what the file is. `None` when it cannot be opened or is not
/// audio or video at all (a text called `.mp4` gives nothing).
pub fn probe(path: &Path, cancel: &Cancel) -> Option<Probe> {
    use crate::run::RunError;
    match run(&ffprobe_command(path), Duration::from_secs(20), cancel, 4 * 1024 * 1024) {
        Ok(out) => parse_ffprobe(&String::from_utf8_lossy(&out.stdout)).filter(|p| !p.streams.is_empty()),
        // Not installed: audio can still be read here.
        Err(RunError::Missing) => probe_with_lofty(path),
        Err(_) => None,
    }
}

/// PRO-36: rounded to the second, `m:ss` or `h:mm:ss`; nothing for zero.
pub fn duration_text(seconds: f64) -> String {
    if seconds <= 0.0 || !seconds.is_finite() {
        return String::new();
    }
    let s = (seconds + 0.5) as u64;
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

/// PRO-36: «N.N Mb/s» from a million bits a second, «N kb/s» below.
pub fn bitrate_text(bps: f64) -> String {
    if bps <= 0.0 || !bps.is_finite() {
        String::new()
    } else if bps >= 1e6 {
        format!("{:.1} Mb/s", bps / 1e6)
    } else {
        format!("{} kb/s", (bps / 1000.0).round())
    }
}

/// A number with `digits` significant digits and no zeros at the end:
/// «25», «23.976», «44.1».
pub fn significant(v: f64, digits: i32) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".to_string();
    }
    let exp = v.abs().log10().floor() as i32;
    let decimals = (digits - 1 - exp).max(0) as usize;
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// PRO-38: the shape of the picture: «16:9», or «2.39:1» when the simplest
/// fraction has a denominator over 16 (1920 × 804 would be «160:67»).
pub fn aspect_text(width: u32, height: u32, pixel_aspect: (u32, u32)) -> String {
    let (pw, ph) = if pixel_aspect.0 == 0 || pixel_aspect.1 == 0 { (1, 1) } else { pixel_aspect };
    let (n, d) = (u64::from(width) * u64::from(pw), u64::from(height) * u64::from(ph));
    if n == 0 || d == 0 {
        return String::new();
    }
    let g = gcd(n, d);
    let (n, d) = (n / g, d / g);
    if d > 16 {
        format!("{:.2}:1", n as f64 / d as f64)
    } else {
        format!("{n}:{d}")
    }
}

/// PRO-42: the names people know codecs by.
pub fn codec_text(codec: &str, profile: &str) -> String {
    const NAMES: &[(&str, &str)] = &[
        ("h264", "H.264 (AVC)"),
        ("hevc", "H.265 (HEVC)"),
        ("vvc", "H.266 (VVC)"),
        ("av1", "AV1"),
        ("vp8", "VP8"),
        ("vp9", "VP9"),
        ("mpeg4", "MPEG-4 Visual"),
        ("mpeg2video", "MPEG-2"),
        ("mpeg1video", "MPEG-1"),
        ("prores", "ProRes"),
        ("theora", "Theora"),
        ("mjpeg", "Motion JPEG"),
        ("aac", "AAC"),
        ("mp3", "MP3"),
        ("mp2", "MP2"),
        ("flac", "FLAC"),
        ("opus", "Opus"),
        ("vorbis", "Vorbis"),
        ("alac", "ALAC"),
        ("ac3", "AC-3"),
        ("eac3", "E-AC-3"),
        ("truehd", "Dolby TrueHD"),
        ("dts", "DTS"),
        ("wmav1", "WMA"),
        ("wmav2", "WMA"),
        ("wmapro", "WMA Pro"),
        ("wmalossless", "WMA Lossless"),
        ("wavpack", "WavPack"),
        ("ape", "Monkey's Audio"),
        ("amr_nb", "AMR"),
        ("subrip", "SubRip"),
        ("ass", "ASS"),
        ("hdmv_pgs_subtitle", "PGS"),
        ("mov_text", "MP4 Timed Text"),
        ("dvd_subtitle", "VobSub"),
        ("webvtt", "WebVTT"),
    ];
    if codec.is_empty() {
        return String::new();
    }
    if codec.starts_with("pcm_") {
        return "PCM".to_string(); // and no profile
    }
    let name = NAMES
        .iter()
        .find(|(k, _)| *k == codec)
        .map_or_else(|| codec.to_uppercase(), |(_, v)| v.to_string());
    // ffprobe prints a number when it does not know the profile's name.
    if profile.is_empty() || profile.parse::<i64>().is_ok() {
        name
    } else {
        format!("{name} · {profile}")
    }
}

/// PRO-35: the container by a name people use.
pub fn container_text(format: &str, format_long: &str, extension: &str) -> String {
    let ext = extension.to_ascii_lowercase();
    if format.starts_with("mov,") {
        return match ext.as_str() {
            "mov" => "QuickTime",
            "3gp" => "3GP",
            _ => "MPEG-4",
        }
        .to_string();
    }
    if format.starts_with("matroska") {
        return if ext == "webm" { "WebM" } else { "Matroska" }.to_string();
    }
    let name = match format {
        "mp3" => "MP3",
        "flac" => "FLAC",
        "ogg" => "Ogg",
        "wav" => "WAV",
        "asf" => "ASF (Windows Media)",
        "avi" => "AVI",
        "mpegts" => "MPEG-TS",
        "mpeg" => "MPEG-PS",
        "aac" => "ADTS (AAC)",
        "flv" => "Flash Video",
        "aiff" => "AIFF",
        "ape" => "Monkey's Audio",
        "wv" => "WavPack",
        "amr" => "AMR",
        "dsf" => "DSD (DSF)",
        _ => "",
    };
    if !name.is_empty() {
        name.to_string()
    } else if !format_long.is_empty() {
        format_long.to_string()
    } else {
        format.to_string()
    }
}

/// PRO-43: a language by its own name; nothing for none or `und`, and the
/// code itself when it is not known.
pub fn language_text(code: &str) -> String {
    const NAMES: &[(&[&str], &str)] = &[
        (&["es", "spa"], "español"),
        (&["en", "eng"], "English"),
        (&["fr", "fre", "fra"], "français"),
        (&["de", "ger", "deu"], "Deutsch"),
        (&["it", "ita"], "italiano"),
        (&["pt", "por"], "português"),
        (&["ca", "cat"], "català"),
        (&["gl", "glg"], "galego"),
        (&["eu", "baq", "eus"], "euskara"),
        (&["nl", "dut", "nld"], "Nederlands"),
        (&["sv", "swe"], "svenska"),
        (&["da", "dan"], "dansk"),
        (&["no", "nor"], "norsk"),
        (&["nb", "nob"], "norsk bokmål"),
        (&["fi", "fin"], "suomi"),
        (&["is", "ice", "isl"], "íslenska"),
        (&["pl", "pol"], "polski"),
        (&["cs", "cze", "ces"], "čeština"),
        (&["sk", "slo", "slk"], "slovenčina"),
        (&["hu", "hun"], "magyar"),
        (&["ro", "rum", "ron"], "română"),
        (&["bg", "bul"], "български"),
        (&["hr", "hrv"], "hrvatski"),
        (&["sr", "srp"], "српски"),
        (&["sl", "slv"], "slovenščina"),
        (&["el", "gre", "ell"], "Ελληνικά"),
        (&["tr", "tur"], "Türkçe"),
        (&["ru", "rus"], "русский"),
        (&["uk", "ukr"], "українська"),
        (&["he", "heb"], "עברית"),
        (&["ar", "ara"], "العربية"),
        (&["fa", "per", "fas"], "فارسی"),
        (&["hi", "hin"], "हिन्दी"),
        (&["th", "tha"], "ไทย"),
        (&["vi", "vie"], "Tiếng Việt"),
        (&["id", "ind"], "Indonesia"),
        (&["ja", "jpn"], "日本語"),
        (&["ko", "kor"], "한국어"),
        (&["zh", "chi", "zho"], "中文"),
        (&["la", "lat"], "Latina"),
    ];
    let c = code.trim().to_ascii_lowercase();
    if c.is_empty() || c == "und" {
        return String::new();
    }
    NAMES
        .iter()
        .find(|(codes, _)| codes.contains(&c.as_str()))
        .map_or_else(|| code.trim().to_string(), |(_, n)| n.to_string())
}

/// PRO-34: `3/12` → «3 de 12»; the total may come apart; none or 0 → «3».
pub fn track_text(track: &str, total: &str, lang: Lang) -> String {
    let (mut track, mut total) = (track.trim(), total.trim());
    if let Some((n, t)) = track.split_once('/') {
        track = n.trim();
        total = t.trim();
    }
    if !track.is_empty() && !total.is_empty() && total != "0" {
        format!("{track}{}{total}", tr(lang, " de "))
    } else {
        track.to_string()
    }
}

/// How many bits a sample of a pixel format has: `yuv420p10le` → 10.
fn pixel_depth(pix_fmt: &str) -> u32 {
    if pix_fmt.is_empty() {
        return 0;
    }
    let name = pix_fmt.trim_end_matches("le").trim_end_matches("be");
    let digits: String = name
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let n: u32 = digits.parse().unwrap_or(0);
    if name.starts_with("rgb") || name.starts_with("bgr") {
        // `rgb48`, `rgba64`: all the channels together.
        return match n {
            48 | 64 => 16,
            _ => 8,
        };
    }
    // `yuv420p` ends in a letter, `yuv420p10` in its depth, `gray16` too;
    // a `p` must come right before the number for it to be a depth.
    let before = name.len() - digits.len();
    let depth_here = name[..before].ends_with('p') || name.starts_with("gray") || name.starts_with("ya");
    if depth_here && (9..=16).contains(&n) {
        n
    } else {
        8
    }
}

fn is_lossless(codec: &str) -> bool {
    codec.starts_with("pcm_") || matches!(codec, "flac" | "alac" | "ape" | "wavpack" | "truehd" | "mlp" | "tta" | "wmalossless")
}

/// PRO-39.
fn hdr_text(s: &Stream) -> String {
    let base = match s.color_transfer.as_str() {
        "smpte2084" => "HDR10 (PQ)",
        "arib-std-b67" => "HLG",
        _ => "",
    };
    match (s.dolby_vision, base.is_empty()) {
        (true, true) => "Dolby Vision".to_string(),
        (true, false) => format!("Dolby Vision, {base}"),
        (false, _) => base.to_string(),
    }
}

/// PRO-33 to 43: the sections of Metadatos for an audio or video file.
/// `extension` is that of the file, which tells QuickTime from MPEG-4.
pub fn sections(p: &Probe, extension: &str, lang: Lang) -> Vec<Section> {
    sections_at(p, extension, lang, |utc| utc.with_timezone(&chrono::Local).naive_local())
}

/// The same, with the conversion to local time given: what the tests use.
pub fn sections_at(p: &Probe, extension: &str, lang: Lang, local: impl Fn(chrono::DateTime<chrono::Utc>) -> chrono::NaiveDateTime) -> Vec<Section> {
    use chrono::Datelike as _;
    let t = |s| tr(lang, s);
    let (videos, audios) = (p.videos(), p.audios());
    let subs: Vec<&Stream> = p.streams.iter().filter(|s| s.kind == StreamKind::Subtitle).collect();
    let mut out = Vec::new();

    let mut g = Section::new(t("General"));
    g.add(t("Título"), p.tag("title"));
    g.add(t("Artista"), p.tag("artist"));
    g.add(t("Álbum"), p.tag("album"));
    g.add(t("Artista del álbum"), p.tag("album_artist"));
    let total = if p.tag("tracktotal").is_empty() {
        p.tag("totaltracks")
    } else {
        p.tag("tracktotal")
    };
    g.add(t("Pista"), track_text(p.tag("track"), total, lang));
    g.add(t("Género"), p.tag("genre"));
    if videos.is_empty() {
        g.add(t("Año"), if p.tag("date").is_empty() { p.tag("year") } else { p.tag("date") });
    }
    g.add(t("Compositor"), p.tag("composer"));
    g.add(t("Contenedor"), container_text(&p.format, &p.format_long, extension));
    g.add(t("Duración"), duration_text(p.duration));
    g.add(t("Tasa de bits total"), bitrate_text(p.bit_rate));
    if !videos.is_empty() {
        if let Ok(made) = chrono::DateTime::parse_from_rfc3339(p.tag("creation_time")) {
            if made.year() > 1970 {
                g.add(t("Fecha de codificación"), long_date(local(made.with_timezone(&chrono::Utc)), lang));
            }
        }
    }
    g.add(
        t("Aplicación"),
        if p.tag("encoder").is_empty() { p.tag("encoded_by") } else { p.tag("encoder") },
    );
    g.add(t("Comentario"), p.tag("comment"));
    out.push(g);

    // Matroska writes the rate of a stream as a tag.
    let rate = |s: &Stream| {
        if s.bit_rate > 0.0 {
            s.bit_rate
        } else {
            tag_in(&s.tags, "BPS").parse().unwrap_or(0.0)
        }
    };
    let numbered = |name: &'static str, i: usize, many: bool| {
        if many {
            format!("{} {}", t(name), i + 1)
        } else {
            t(name).to_string()
        }
    };
    for (i, s) in videos.iter().enumerate() {
        let mut v = Section::new(&numbered("Vídeo", i, videos.len() > 1));
        v.add(t("Códec"), codec_text(&s.codec, &s.profile));
        if s.width > 0 && s.height > 0 {
            v.add(t("Resolución"), format!("{} × {}", s.width, s.height));
            v.add(t("Relación de aspecto"), aspect_text(s.width, s.height, s.pixel_aspect));
        }
        if s.frame_rate.0 > 0 && s.frame_rate.1 > 0 {
            v.add(t("Fotogramas por segundo"), significant(s.frame_rate.0 as f64 / s.frame_rate.1 as f64, 5));
        }
        v.add(t("Tasa de bits"), bitrate_text(rate(s)));
        let depth = if s.pix_fmt.is_empty() {
            s.bits_per_raw_sample
        } else {
            pixel_depth(&s.pix_fmt)
        };
        if depth > 0 {
            v.add(t("Profundidad de color"), format!("{depth} bits"));
        }
        v.add("HDR", hdr_text(s));
        v.add(t("Duración"), duration_text(s.duration));
        out.push(v);
    }
    for (i, s) in audios.iter().enumerate() {
        let mut a = Section::new(&numbered("Audio", i, audios.len() > 1));
        a.add(t("Códec"), codec_text(&s.codec, &s.profile));
        match s.channels {
            0 => {}
            1 => a.add(t("Canales"), t("1 (mono)")),
            2 => a.add(t("Canales"), t("2 (estéreo)")),
            n => a.add(t("Canales"), n.to_string()),
        }
        if s.sample_rate > 0 {
            a.add(
                t("Frecuencia de muestreo"),
                format!("{} kHz", significant(f64::from(s.sample_rate) / 1000.0, 4)),
            );
        }
        let mut br = rate(s);
        if br <= 0.0 && audios.len() == 1 && videos.is_empty() {
            br = p.bit_rate; // FLAC, Ogg…: the rate of the file
        }
        a.add(t("Tasa de bits"), bitrate_text(br));
        let mut depth = s.bits_per_raw_sample;
        if depth == 0 && is_lossless(&s.codec) {
            depth = s.bits_per_sample;
        }
        if depth > 0 {
            a.add(t("Profundidad"), format!("{depth} bits"));
        }
        a.add(t("Idioma"), language_text(tag_in(&s.tags, "language")));
        out.push(a);
    }
    if !subs.is_empty() {
        let mut s = Section::new(t("Subtítulos"));
        let langs: Vec<String> = subs
            .iter()
            .map(|st| {
                let l = language_text(tag_in(&st.tags, "language"));
                if l.is_empty() {
                    codec_text(&st.codec, "")
                } else {
                    l
                }
            })
            .collect();
        s.add(t("Pistas"), langs.join(", "));
        out.push(s);
    }
    out.retain(|s| !s.rows.is_empty());
    out
}

/// STA-04, PRO-44: video «W × H · duration», audio «bit rate · duration»;
/// with one of the two unknown, the other alone. The dot here has one space
/// each side, as in Luna.
pub fn brief(p: &Probe, video: bool) -> String {
    let length = duration_text(p.duration);
    let main = if video {
        p.videos()
            .first()
            .filter(|v| v.width > 0 && v.height > 0)
            .map(|v| format!("{} × {}", v.width, v.height))
            .unwrap_or_default()
    } else {
        let audios = p.audios();
        match audios.first() {
            Some(a) => {
                let mut br = if a.bit_rate > 0.0 {
                    a.bit_rate
                } else {
                    tag_in(&a.tags, "BPS").parse().unwrap_or(0.0)
                };
                if br <= 0.0 && audios.len() == 1 && p.videos().is_empty() {
                    br = p.bit_rate;
                }
                bitrate_text(br)
            }
            None => String::new(),
        }
    };
    match (main.is_empty(), length.is_empty()) {
        (true, _) => length,
        (false, true) => main,
        (false, false) => format!("{main} · {length}"),
    }
}

/// PRV-23: what the preview says under a song or a film: these labels
/// only, in the order they come in [`sections`], the first of each. The
/// window writes them «label: **value**» joined with «  ·  ».
pub fn preview_facts(sections: &[Section], lang: Lang) -> Vec<(String, String)> {
    const LABELS: [&str; 10] = [
        "Título",
        "Artista",
        "Álbum",
        "Duración",
        "Resolución",
        "Códec",
        "Fotogramas por segundo",
        "Canales",
        "Frecuencia de muestreo",
        "Tasa de bits",
    ];
    let wanted: Vec<&str> = LABELS.iter().map(|l| tr(lang, l)).collect();
    let mut out: Vec<(String, String)> = Vec::new();
    for row in sections.iter().flat_map(|s| &s.rows) {
        if wanted.contains(&row.label.as_str()) && !out.iter().any(|(l, _)| *l == row.label) {
            out.push((row.label.clone(), row.value.clone()));
        }
    }
    out
}

/// The same as one line of plain text.
pub fn preview_line(sections: &[Section], lang: Lang) -> String {
    preview_facts(sections, lang)
        .iter()
        .map(|(l, v)| format!("{l}: {v}"))
        .collect::<Vec<_>>()
        .join("  ·  ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    /// What ffprobe prints for a film with two sounds, subtitles and a cover.
    const FILM: &str = "[STREAM]
index=0
codec_name=hevc
codec_long_name=H.265 / HEVC (High Efficiency Video Coding)
profile=Main 10
codec_type=video
width=3840
height=1608
sample_aspect_ratio=1:1
display_aspect_ratio=160:67
pix_fmt=yuv420p10le
color_transfer=smpte2084
r_frame_rate=24000/1001
avg_frame_rate=24000/1001
duration=N/A
bit_rate=N/A
bits_per_raw_sample=N/A
DISPOSITION:attached_pic=0
TAG:BPS=14500000
[SIDE_DATA]
side_data_type=DOVI configuration record
dv_profile=8
[/SIDE_DATA]
[/STREAM]
[STREAM]
index=1
codec_name=eac3
profile=unknown
codec_type=audio
sample_rate=48000
channels=6
bits_per_sample=0
r_frame_rate=0/0
avg_frame_rate=0/0
bit_rate=640000
TAG:language=eng
[/STREAM]
[STREAM]
index=2
codec_name=aac
profile=LC
codec_type=audio
sample_rate=44100
channels=2
bit_rate=128000
TAG:language=spa
[/STREAM]
[STREAM]
index=3
codec_name=subrip
codec_type=subtitle
TAG:language=fre
[/STREAM]
[STREAM]
index=4
codec_name=hdmv_pgs_subtitle
codec_type=subtitle
[/STREAM]
[STREAM]
index=5
codec_name=mjpeg
codec_type=video
width=600
height=600
DISPOSITION:attached_pic=1
[/STREAM]
[FORMAT]
filename=film.mkv
nb_streams=6
format_name=matroska,webm
format_long_name=Matroska / WebM
duration=7325.400000
size=1000
bit_rate=15400000
TAG:title=La película
TAG:ENCODER=libebml v1.4.4
TAG:creation_time=2024-03-03T13:05:09.000000Z
TAG:date=2023
[/FORMAT]
";

    fn utc(d: chrono::DateTime<chrono::Utc>) -> chrono::NaiveDateTime {
        d.naive_utc()
    }

    fn rows(s: &Section) -> Vec<(&str, &str)> {
        s.rows.iter().map(|r| (r.label.as_str(), r.value.as_str())).collect()
    }

    #[test]
    fn pro_30_command_is_bounded() {
        let c = ffprobe_command(Path::new("/m/a b.mkv"));
        assert_eq!(c.program, "ffprobe");
        assert_eq!(
            c.args_lossy(),
            [
                "-v",
                "error",
                "-probesize",
                "2097152",
                "-analyzeduration",
                "2000000",
                "-show_format",
                "-show_streams",
                "-of",
                "default=noprint_wrappers=0:nokey=0",
                "-i",
                "/m/a b.mkv"
            ]
        );
    }

    #[test]
    fn pro_30_what_cannot_be_read_gives_nothing() {
        assert_eq!(parse_ffprobe(""), None);
        assert_eq!(parse_ffprobe("garbage\n"), None);
        // A text called .mp4, whether or not ffprobe is installed.
        let dir = TempDir::new("av-text");
        let file = dir.join("notas.mp4");
        std::fs::write(&file, "esto es un texto\n").unwrap();
        assert_eq!(probe(&file, &Cancel::new()), None);
    }

    #[test]
    fn pro_31_a_cover_is_not_video() {
        let p = parse_ffprobe(FILM).unwrap();
        assert_eq!(p.streams.len(), 6);
        assert_eq!(p.videos().len(), 1);
        let song = "[STREAM]\ncodec_name=mp3\ncodec_type=audio\nbit_rate=320000\n[/STREAM]\n[STREAM]\ncodec_name=mjpeg\ncodec_type=video\nwidth=500\nheight=500\nDISPOSITION:attached_pic=1\n[/STREAM]\n[FORMAT]\nformat_name=mp3\nduration=200.0\nbit_rate=321000\n[/FORMAT]\n";
        let p = parse_ffprobe(song).unwrap();
        let s = sections(&p, "mp3", Lang::Es);
        let titles: Vec<&str> = s.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["General", "Audio"]);
    }

    #[test]
    fn pro_32_tags_ignore_case_and_fall_back_to_the_audio_stream() {
        let p = parse_ffprobe(FILM).unwrap();
        assert_eq!(p.tag("encoder"), "libebml v1.4.4");
        let ogg = "[STREAM]\ncodec_name=vorbis\ncodec_type=audio\nTAG:TITLE=Canción\nTAG:ARTIST=Ella\n[/STREAM]\n[FORMAT]\nformat_name=ogg\n[/FORMAT]\n";
        let p = parse_ffprobe(ogg).unwrap();
        assert_eq!(p.tag("title"), "Canción");
        assert_eq!(sections(&p, "ogg", Lang::Es)[0].get("Artista"), Some("Ella"));
    }

    #[test]
    fn pro_33_general_section_of_a_film() {
        let p = parse_ffprobe(FILM).unwrap();
        let s = sections_at(&p, "mkv", Lang::Es, utc);
        assert_eq!(s[0].title, "General");
        assert_eq!(
            rows(&s[0]),
            [
                ("Título", "La película"),
                ("Contenedor", "Matroska"),
                ("Duración", "2:02:05"),
                ("Tasa de bits total", "15.4 Mb/s"),
                ("Fecha de codificación", "3 de marzo de 2024, 13:05:09"),
                ("Aplicación", "libebml v1.4.4"),
            ]
        );
    }

    #[test]
    fn pro_33_general_section_of_a_song() {
        let song = "[STREAM]\ncodec_name=flac\ncodec_type=audio\nsample_rate=96000\nchannels=2\nbits_per_raw_sample=24\n[/STREAM]\n[FORMAT]\nformat_name=flac\nduration=185.4\nbit_rate=2900000\nTAG:TITLE=Uno\nTAG:ARTIST=Dos\nTAG:ALBUM=Tres\nTAG:album_artist=Cuatro\nTAG:track=3\nTAG:TRACKTOTAL=12\nTAG:GENRE=Pop\nTAG:DATE=2019\nTAG:COMPOSER=Cinco\nTAG:encoded_by=Seis\nTAG:comment=Siete\nTAG:creation_time=2024-03-03T13:05:09.000000Z\n[/FORMAT]\n";
        let p = parse_ffprobe(song).unwrap();
        let s = sections_at(&p, "flac", Lang::Es, utc);
        assert_eq!(
            rows(&s[0]),
            [
                ("Título", "Uno"),
                ("Artista", "Dos"),
                ("Álbum", "Tres"),
                ("Artista del álbum", "Cuatro"),
                ("Pista", "3 de 12"),
                ("Género", "Pop"),
                ("Año", "2019"),
                ("Compositor", "Cinco"),
                ("Contenedor", "FLAC"),
                ("Duración", "3:05"),
                ("Tasa de bits total", "2.9 Mb/s"),
                // No encoding date: that is for video only.
                ("Aplicación", "Seis"),
                ("Comentario", "Siete"),
            ]
        );
        // PRO-40: the rate of the file when the stream has none.
        assert_eq!(
            rows(&s[1]),
            [
                ("Códec", "FLAC"),
                ("Canales", "2 (estéreo)"),
                ("Frecuencia de muestreo", "96 kHz"),
                ("Tasa de bits", "2.9 Mb/s"),
                ("Profundidad", "24 bits"),
            ]
        );
        let en = sections_at(&p, "flac", Lang::En, utc);
        assert_eq!(en[0].get("Track"), Some("3 of 12"));
        assert_eq!(en[1].get("Channels"), Some("2 (stereo)"));
    }

    #[test]
    fn pro_34_track_numbers() {
        assert_eq!(track_text("3/12", "", Lang::Es), "3 de 12");
        assert_eq!(track_text("3", "12", Lang::Es), "3 de 12");
        assert_eq!(track_text(" 3 / 12 ", "99", Lang::Es), "3 de 12");
        assert_eq!(track_text("3", "", Lang::Es), "3");
        assert_eq!(track_text("3", "0", Lang::Es), "3");
        assert_eq!(track_text("3/0", "", Lang::Es), "3");
        assert_eq!(track_text("", "12", Lang::Es), "");
        // `totaltracks` is the other name of the total.
        let p = parse_ffprobe("[FORMAT]\nformat_name=ogg\nTAG:track=7\nTAG:TOTALTRACKS=9\n[/FORMAT]\n").unwrap();
        assert_eq!(sections(&p, "ogg", Lang::Es)[0].get("Pista"), Some("7 de 9"));
    }

    #[test]
    fn pro_35_containers() {
        let mov = "mov,mp4,m4a,3gp,3g2,mj2";
        assert_eq!(container_text(mov, "QuickTime / MOV", "MOV"), "QuickTime");
        assert_eq!(container_text(mov, "QuickTime / MOV", "3gp"), "3GP");
        assert_eq!(container_text(mov, "QuickTime / MOV", "m4a"), "MPEG-4");
        assert_eq!(container_text("matroska,webm", "", "webm"), "WebM");
        assert_eq!(container_text("matroska,webm", "", "mka"), "Matroska");
        for (f, name) in [
            ("mp3", "MP3"),
            ("flac", "FLAC"),
            ("ogg", "Ogg"),
            ("wav", "WAV"),
            ("asf", "ASF (Windows Media)"),
            ("avi", "AVI"),
            ("mpegts", "MPEG-TS"),
            ("mpeg", "MPEG-PS"),
            ("aac", "ADTS (AAC)"),
            ("flv", "Flash Video"),
            ("aiff", "AIFF"),
            ("ape", "Monkey's Audio"),
            ("wv", "WavPack"),
            ("amr", "AMR"),
            ("dsf", "DSD (DSF)"),
        ] {
            assert_eq!(container_text(f, "x", ""), name);
        }
        assert_eq!(container_text("nut", "NUT", "nut"), "NUT");
    }

    #[test]
    fn pro_36_durations_and_rates() {
        assert_eq!(duration_text(0.0), "");
        assert_eq!(duration_text(0.4), "0:00");
        assert_eq!(duration_text(59.5), "1:00");
        assert_eq!(duration_text(185.4), "3:05");
        assert_eq!(duration_text(3599.6), "1:00:00");
        assert_eq!(duration_text(7325.4), "2:02:05");
        assert_eq!(bitrate_text(0.0), "");
        assert_eq!(bitrate_text(128_000.0), "128 kb/s");
        assert_eq!(bitrate_text(999_400.0), "999 kb/s");
        assert_eq!(bitrate_text(1_000_000.0), "1.0 Mb/s");
        assert_eq!(bitrate_text(15_440_000.0), "15.4 Mb/s");
    }

    #[test]
    fn pro_37_video_section() {
        let p = parse_ffprobe(FILM).unwrap();
        let s = sections_at(&p, "mkv", Lang::Es, utc);
        assert_eq!(s[1].title, "Vídeo");
        assert_eq!(
            rows(&s[1]),
            [
                ("Códec", "H.265 (HEVC) · Main 10"),
                ("Resolución", "3840 × 1608"),
                ("Relación de aspecto", "2.39:1"),
                ("Fotogramas por segundo", "23.976"),
                ("Tasa de bits", "14.5 Mb/s"), // from the BPS tag
                ("Profundidad de color", "10 bits"),
                ("HDR", "Dolby Vision, HDR10 (PQ)"),
            ]
        );
        // Several of a kind are numbered.
        assert_eq!(s[2].title, "Audio 1");
        assert_eq!(s[3].title, "Audio 2");
        let two = "[STREAM]\ncodec_type=video\ncodec_name=h264\n[/STREAM]\n[STREAM]\ncodec_type=video\ncodec_name=vp9\n[/STREAM]\n[FORMAT]\nformat_name=nut\n[/FORMAT]\n";
        let s = sections(&parse_ffprobe(two).unwrap(), "nut", Lang::Es);
        assert_eq!((s[1].title.as_str(), s[2].title.as_str()), ("Vídeo 1", "Vídeo 2"));
        assert_eq!(significant(25.0, 5), "25");
        assert_eq!(significant(24000.0 / 1001.0, 5), "23.976");
        assert_eq!(significant(30000.0 / 1001.0, 5), "29.97");
        assert_eq!(pixel_depth("yuv420p"), 8);
        assert_eq!(pixel_depth("yuv422p12be"), 12);
        assert_eq!(pixel_depth("gray16le"), 16);
        assert_eq!(pixel_depth("rgb24"), 8);
        assert_eq!(pixel_depth("rgb48le"), 16);
        assert_eq!(pixel_depth("nv12"), 8);
    }

    #[test]
    fn pro_38_aspect() {
        assert_eq!(aspect_text(1920, 1080, (1, 1)), "16:9");
        assert_eq!(aspect_text(1440, 1080, (4, 3)), "16:9"); // pixels that are not square
        assert_eq!(aspect_text(640, 480, (0, 1)), "4:3");
        assert_eq!(aspect_text(1920, 804, (1, 1)), "2.39:1");
        assert_eq!(aspect_text(1080, 1920, (1, 1)), "9:16");
        assert_eq!(aspect_text(0, 0, (1, 1)), "");
    }

    #[test]
    fn pro_39_hdr() {
        let mut s = Stream::default();
        assert_eq!(hdr_text(&s), "");
        s.color_transfer = "smpte2084".into();
        assert_eq!(hdr_text(&s), "HDR10 (PQ)");
        s.color_transfer = "arib-std-b67".into();
        assert_eq!(hdr_text(&s), "HLG");
        s.dolby_vision = true;
        assert_eq!(hdr_text(&s), "Dolby Vision, HLG");
        s.color_transfer = "bt709".into();
        assert_eq!(hdr_text(&s), "Dolby Vision");
    }

    #[test]
    fn pro_40_audio_sections() {
        let p = parse_ffprobe(FILM).unwrap();
        let s = sections_at(&p, "mkv", Lang::Es, utc);
        assert_eq!(
            rows(&s[2]),
            [
                ("Códec", "E-AC-3"),
                ("Canales", "6"),
                ("Frecuencia de muestreo", "48 kHz"),
                ("Tasa de bits", "640 kb/s"),
                ("Idioma", "English"),
            ]
        );
        assert_eq!(
            rows(&s[3]),
            [
                ("Códec", "AAC · LC"),
                ("Canales", "2 (estéreo)"),
                ("Frecuencia de muestreo", "44.1 kHz"),
                ("Tasa de bits", "128 kb/s"),
                ("Idioma", "español"),
            ]
        );
        // Mono, and the depth of PCM from the coded sample.
        let wav = "[STREAM]\ncodec_name=pcm_s16le\nprofile=unknown\ncodec_type=audio\nsample_rate=22050\nchannels=1\nbits_per_sample=16\nbits_per_raw_sample=N/A\nbit_rate=352800\n[/STREAM]\n[FORMAT]\nformat_name=wav\n[/FORMAT]\n";
        let s = sections(&parse_ffprobe(wav).unwrap(), "wav", Lang::Es);
        assert_eq!(
            rows(&s[1]),
            [
                ("Códec", "PCM"),
                ("Canales", "1 (mono)"),
                ("Frecuencia de muestreo", "22.05 kHz"),
                ("Tasa de bits", "353 kb/s"),
                ("Profundidad", "16 bits"),
            ]
        );
        // A lossy codec has no depth to tell.
        let mp3 = "[STREAM]\ncodec_name=mp3\ncodec_type=audio\nbits_per_sample=16\n[/STREAM]\n[FORMAT]\nformat_name=mp3\n[/FORMAT]\n";
        assert_eq!(sections(&parse_ffprobe(mp3).unwrap(), "mp3", Lang::Es)[1].get("Profundidad"), None);
    }

    #[test]
    fn pro_41_subtitles() {
        let p = parse_ffprobe(FILM).unwrap();
        let s = sections_at(&p, "mkv", Lang::Es, utc);
        let subs = s.last().unwrap();
        assert_eq!(subs.title, "Subtítulos");
        // A language by its name; with none, the codec.
        assert_eq!(rows(subs), [("Pistas", "français, PGS")]);
    }

    #[test]
    fn pro_42_codec_names() {
        assert_eq!(codec_text("h264", "High"), "H.264 (AVC) · High");
        assert_eq!(codec_text("hevc", ""), "H.265 (HEVC)");
        assert_eq!(codec_text("vvc", ""), "H.266 (VVC)");
        assert_eq!(codec_text("wmav1", ""), "WMA");
        assert_eq!(codec_text("wmav2", ""), "WMA");
        assert_eq!(codec_text("pcm_s24le", "whatever"), "PCM");
        assert_eq!(codec_text("cinepak", ""), "CINEPAK");
        // ffprobe prints a number for a profile it has no name for.
        assert_eq!(codec_text("aac", "-99"), "AAC");
        assert_eq!(codec_text("", ""), "");
        for (c, n) in [
            ("mov_text", "MP4 Timed Text"),
            ("dvd_subtitle", "VobSub"),
            ("truehd", "Dolby TrueHD"),
            ("amr_nb", "AMR"),
        ] {
            assert_eq!(codec_text(c, ""), n);
        }
    }

    #[test]
    fn pro_43_languages() {
        assert_eq!(language_text("spa"), "español");
        assert_eq!(language_text("es"), "español");
        assert_eq!(language_text("eng"), "English");
        assert_eq!(language_text("fre"), "français");
        assert_eq!(language_text("FRA"), "français");
        assert_eq!(language_text(""), "");
        assert_eq!(language_text("und"), "");
        assert_eq!(language_text("tlh"), "tlh");
    }

    #[test]
    fn sta_04_summary_for_the_status_bar() {
        let film = parse_ffprobe(FILM).unwrap();
        assert_eq!(brief(&film, true), "3840 × 1608 · 2:02:05");
        let song = parse_ffprobe("[STREAM]\ncodec_type=audio\nbit_rate=320000\n[/STREAM]\n[FORMAT]\nformat_name=mp3\nduration=200\n[/FORMAT]\n").unwrap();
        assert_eq!(brief(&song, false), "320 kb/s · 3:20");
        // One of the two unknown: the other alone.
        let no_len = parse_ffprobe("[STREAM]\ncodec_type=audio\nbit_rate=320000\n[/STREAM]\n[FORMAT]\nformat_name=mp3\n[/FORMAT]\n").unwrap();
        assert_eq!(brief(&no_len, false), "320 kb/s");
        let no_rate = parse_ffprobe("[STREAM]\ncodec_type=audio\n[/STREAM]\n[FORMAT]\nformat_name=ogg\nduration=61\n[/FORMAT]\n").unwrap();
        assert_eq!(brief(&no_rate, false), "1:01");
        // The rate of the file stands in for that of its only stream.
        let flac = parse_ffprobe("[STREAM]\ncodec_type=audio\n[/STREAM]\n[FORMAT]\nformat_name=flac\nduration=61\nbit_rate=900000\n[/FORMAT]\n").unwrap();
        assert_eq!(brief(&flac, false), "900 kb/s · 1:01");
    }

    #[test]
    fn prv_23_line_of_the_preview() {
        let p = parse_ffprobe(FILM).unwrap();
        let s = sections_at(&p, "mkv", Lang::Es, utc);
        let facts = preview_facts(&s, Lang::Es);
        let labels: Vec<&str> = facts.iter().map(|(l, _)| l.as_str()).collect();
        // The first of each: the codec, the rate and the duration are the
        // video's and the file's, not those of the sounds.
        assert_eq!(
            labels,
            [
                "Título",
                "Duración",
                "Códec",
                "Resolución",
                "Fotogramas por segundo",
                "Tasa de bits",
                "Canales",
                "Frecuencia de muestreo"
            ]
        );
        assert_eq!(facts[2].1, "H.265 (HEVC) · Main 10");
        assert_eq!(preview_line(&s[..1], Lang::Es), "Título: La película  ·  Duración: 2:02:05");
    }

    /// A WAV of one second of silence with a title in its INFO chunk.
    fn wav_with_title() -> Vec<u8> {
        let (rate, channels, bits) = (8000u32, 1u16, 16u16);
        let data = vec![0u8; (rate * u32::from(channels) * u32::from(bits) / 8) as usize];
        let mut info = b"INFO".to_vec();
        for (id, text) in [(b"INAM", "Silencio\0\0"), (b"IART", "Nadie\0")] {
            info.extend_from_slice(id);
            info.extend_from_slice(&(text.len() as u32).to_le_bytes());
            info.extend_from_slice(text.as_bytes());
        }
        let mut body = b"WAVEfmt ".to_vec();
        body.extend_from_slice(&16u32.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&channels.to_le_bytes());
        body.extend_from_slice(&rate.to_le_bytes());
        body.extend_from_slice(&(rate * u32::from(channels) * u32::from(bits) / 8).to_le_bytes());
        body.extend_from_slice(&(channels * bits / 8).to_le_bytes());
        body.extend_from_slice(&bits.to_le_bytes());
        body.extend_from_slice(b"data");
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(&data);
        body.extend_from_slice(b"LIST");
        body.extend_from_slice(&(info.len() as u32).to_le_bytes());
        body.extend_from_slice(&info);
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn pro_33_audio_is_read_without_ffprobe() {
        let dir = TempDir::new("av-lofty");
        let file = dir.join("silencio.wav");
        std::fs::write(&file, wav_with_title()).unwrap();
        let p = probe_with_lofty(&file).unwrap();
        assert_eq!(p.format, "wav");
        assert!((p.duration - 1.0).abs() < 0.01);
        let s = sections(&p, "wav", Lang::Es);
        assert_eq!(s[0].get("Título"), Some("Silencio"));
        assert_eq!(s[0].get("Artista"), Some("Nadie"));
        assert_eq!(s[0].get("Contenedor"), Some("WAV"));
        assert_eq!(s[0].get("Duración"), Some("0:01"));
        assert_eq!(s[1].get("Códec"), Some("PCM"));
        assert_eq!(s[1].get("Canales"), Some("1 (mono)"));
        assert_eq!(s[1].get("Frecuencia de muestreo"), Some("8 kHz"));
        assert_eq!(s[1].get("Tasa de bits"), Some("128 kb/s"));
        assert_eq!(s[1].get("Profundidad"), Some("16 bits"));
        assert_eq!(brief(&p, false), "128 kb/s · 0:01");
        // Whatever is installed, the public way in reads it too.
        let any = probe(&file, &Cancel::new()).unwrap();
        assert_eq!(sections(&any, "wav", Lang::Es)[0].get("Contenedor"), Some("WAV"));
    }
}
