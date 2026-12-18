//! The same functions the unit tests check with made-up output, here run
//! against the real programs: `pdfinfo` and `pdftoppm` (poppler), `ffprobe`
//! and `ffmpeg`, `bsdtar` (libarchive). They are skipped unless asked for,
//! because a machine that builds Luna need not have them:
//!
//! ```sh
//! cargo test -p luna-media --test programs -- --ignored
//! ```

use luna_core::i18n::Lang;
use luna_media::{archive, av, clip, pdf, thumb, Cancel};
use std::path::{Path, PathBuf};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("luna-media-programs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A PDF of `pages` empty pages of 200 × 100 points.
fn pdf_bytes(pages: usize) -> Vec<u8> {
    let kids: String = (0..pages).map(|i| format!("{} 0 R ", 3 + i)).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!("<< /Type /Pages /Kids [{kids}] /Count {pages} >>"),
    ];
    for _ in 0..pages {
        objects.push("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >>".to_string());
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    out
}

/// A WAV of a 440 Hz tone: mono, 16 bits, 8000 Hz.
fn wav_bytes(seconds: u32) -> Vec<u8> {
    let rate = 8000u32;
    let data: Vec<u8> = (0..rate * seconds)
        .flat_map(|n| (((n as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 12_000.0) as i16).to_le_bytes())
        .collect();
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}

fn sh(program: &str, args: &[&str]) {
    let status = std::process::Command::new(program)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("{program}: {e}"));
    assert!(status.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&status.stderr));
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
#[ignore = "needs pdfinfo and pdftoppm"]
fn thb_19_and_prv_19_with_poppler() {
    let dir = TempDir::new("pdf");
    let file = dir.join("dos páginas.pdf");
    std::fs::write(&file, pdf_bytes(2)).unwrap();
    let cancel = Cancel::new();
    let info = pdf::info(&file, 2, &cancel).unwrap();
    assert_eq!(
        info,
        pdf::PdfInfo {
            pages: 2,
            width: 200.0,
            height: 100.0
        }
    );
    // THB-19: 256 pixels on the longer side.
    let small = pdf::thumbnail(&file, &cancel).unwrap();
    assert_eq!((small.width, small.height), (256, 128));
    // An empty page is white paper.
    assert_eq!(small.pixel(100, 60), [255, 255, 255, 255]);
    // PRV-19: enlarged to fill a box of 1000 × 400: the height limits.
    let (big, _) = pdf::render(&file, 2, |i| pdf::preview_dpi(i, 1000, 400), &cancel).unwrap();
    assert_eq!((big.width, big.height), (800, 400));
    // A page that is not there, and a file that is no PDF.
    assert_eq!(pdf::render(&file, 3, pdf::thumb_dpi, &cancel).unwrap_err(), pdf::PdfError::Unreadable);
    let bad = dir.join("falso.pdf");
    std::fs::write(&bad, b"not a pdf").unwrap();
    assert_eq!(pdf::thumbnail(&bad, &cancel).unwrap_err(), pdf::PdfError::Unreadable);
    // The whole way: made, stored in the shared cache, and a failure marked.
    let cache = dir.join("thumbnails");
    let made = thumb::thumbnail(&file, "application/pdf", &cache, &cancel).unwrap();
    assert_eq!((made.width, made.height), (256, 128));
    assert!(matches!(thumb::thumbnail(&bad, "application/pdf", &cache, &cancel), Err(thumb::Why::Failed(_))));
    assert_eq!(thumb::thumbnail(&bad, "application/pdf", &cache, &cancel), Err(thumb::Why::FailedBefore));
}

#[test]
#[ignore = "needs ffprobe and ffmpeg"]
fn pro_30_to_40_with_ffprobe() {
    let dir = TempDir::new("av");
    let cancel = Cancel::new();
    let wav = dir.join("tono.wav");
    std::fs::write(&wav, wav_bytes(3)).unwrap();
    let p = av::probe(&wav, &cancel).unwrap();
    let sections = av::sections(&p, "wav", Lang::Es);
    assert_eq!(sections[0].get("Contenedor"), Some("WAV"));
    assert_eq!(sections[0].get("Duración"), Some("0:03"));
    assert_eq!(sections[1].title, "Audio");
    assert_eq!(sections[1].get("Códec"), Some("PCM"));
    assert_eq!(sections[1].get("Canales"), Some("1 (mono)"));
    assert_eq!(sections[1].get("Frecuencia de muestreo"), Some("8 kHz"));
    assert_eq!(sections[1].get("Tasa de bits"), Some("128 kb/s"));
    assert_eq!(sections[1].get("Profundidad"), Some("16 bits"));
    assert_eq!(av::brief(&p, false), "128 kb/s · 0:03");

    // A film made by ffmpeg itself: two seconds of a test card with the tone.
    let film = dir.join("carta.mkv");
    sh(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=320x240:rate=25",
            "-i",
            s(&wav),
            "-shortest",
            "-c:v",
            "mpeg4",
            "-c:a",
            "pcm_s16le",
            "-metadata",
            "title=Carta de ajuste",
            s(&film),
        ],
    );
    let p = av::probe(&film, &cancel).unwrap();
    let sections = av::sections(&p, "mkv", Lang::Es);
    let titles: Vec<&str> = sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["General", "Vídeo", "Audio"]);
    assert_eq!(sections[0].get("Título"), Some("Carta de ajuste"));
    assert_eq!(sections[0].get("Contenedor"), Some("Matroska"));
    assert_eq!(sections[0].get("Duración"), Some("0:02"));
    assert_eq!(sections[0].get("Año"), None);
    assert!(sections[1].get("Códec").unwrap().starts_with("MPEG-4 Visual"));
    assert_eq!(sections[1].get("Resolución"), Some("320 × 240"));
    assert_eq!(sections[1].get("Relación de aspecto"), Some("4:3"));
    assert_eq!(sections[1].get("Fotogramas por segundo"), Some("25"));
    assert_eq!(sections[1].get("Profundidad de color"), Some("8 bits"));
    assert_eq!(av::brief(&p, true), "320 × 240 · 0:02");
    let line = av::preview_line(&sections, Lang::Es);
    assert!(
        line.starts_with("Título: Carta de ajuste  ·  Duración: 0:02  ·  Códec: MPEG-4 Visual"),
        "{line}"
    );
    // A text called .mp4 is nothing.
    let fake = dir.join("notas.mp4");
    std::fs::write(&fake, "un texto\n").unwrap();
    assert_eq!(av::probe(&fake, &cancel), None);
}

#[test]
#[ignore = "needs ffprobe and ffmpeg"]
fn clp_02_to_04_with_ffmpeg() {
    let dir = TempDir::new("clip");
    let cancel = Cancel::new();
    let wav = dir.join("cuarenta.wav");
    std::fs::write(&wav, wav_bytes(40)).unwrap();
    let probe = av::probe(&wav, &cancel).unwrap();
    let mut d = clip::Decoder::open(&wav, &probe).unwrap();
    // CLP-02: the middle 30 of 40 seconds, at the rate of the file.
    assert_eq!((d.plan, d.rate), (clip::Plan { start: 5.0, length: 30.0 }, 8000));
    let mut samples = Vec::new();
    while d.read(&mut samples, 4096) > 0 {}
    assert!(d.finished());
    // CLP-03: stereo, and exactly the length asked.
    assert_eq!(samples.len(), 2 * 30 * 8000);
    assert!(samples.as_chunks::<2>().0.iter().all(|f| f[0] == f[1]));
    // CLP-04: silent at both ends, loud in the middle.
    let peak = |from: usize, to: usize| samples[2 * from..2 * to].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak(0, 20) < 0.01);
    // A mono song goes to both sides 3 dB lower (FFmpeg's way, and so
    // Luna's): the tone peaks at 12000/32768 × 0.707 = 0.26.
    let full = 12_000.0 / 32_768.0 * std::f32::consts::FRAC_1_SQRT_2;
    let half = peak(1000, 1100); // half way up the 0.25 s
    assert!((half - full * 0.5).abs() < 0.03, "{half}");
    assert!((peak(100_000, 100_100) - full).abs() < 0.01);
    assert!(peak(240_000 - 20, 240_000) < 0.01);
    // CLP-03: exact seek: the tone starts where 5.000 s of it would be.
    // 440 Hz at 8000 Hz repeats every 200 samples (11 periods), and 5 s is
    // a whole number of those, so past the fade the clip equals the tone
    // from its start.
    let expect = |n: usize| (n as f32 * 440.0 * std::f32::consts::TAU / 8000.0).sin() * full;
    for n in [50_000usize, 50_003, 50_017] {
        assert!((samples[2 * n] - expect(n)).abs() < 0.01, "{n}: {} vs {}", samples[2 * n], expect(n));
    }
    // CLP-10: a file with no sound has no clip.
    let silent = av::Probe::default();
    assert_eq!(clip::Decoder::open(&wav, &silent).err(), Some(clip::ClipError::NoAudio));
}

#[test]
#[ignore = "needs bsdtar"]
fn arc_01_other_formats_with_bsdtar() {
    let dir = TempDir::new("bsdtar");
    let cancel = Cancel::new();
    std::fs::create_dir(dir.join("tebeo")).unwrap();
    std::fs::write(dir.join("tebeo").join("uno.txt"), b"contenido uno").unwrap();
    std::fs::write(dir.join("tebeo").join("dos [2].txt"), b"contenido dos").unwrap();
    let packed = dir.join("a.7z");
    sh("bsdtar", &["-cf", s(&packed), "--format", "7zip", "-C", s(&dir.0), "tebeo"]);
    let l = archive::list(&packed, archive::CAP_PREVIEW, &cancel);
    assert_eq!(l.error, "");
    let mut paths: Vec<&str> = l.entries.iter().map(|e| e.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["tebeo", "tebeo/dos [2].txt", "tebeo/uno.txt"]);
    assert!(l.entries.iter().find(|e| e.path == "tebeo").unwrap().is_dir);
    assert_eq!(archive::read_member(&packed, "tebeo/uno.txt", archive::READ_DEFAULT, &cancel), b"contenido uno");
    assert_eq!(
        archive::read_member(&packed, "tebeo/dos [2].txt", archive::READ_DEFAULT, &cancel),
        b"contenido dos"
    );
    assert!(archive::read_member(&packed, "tebeo/tres.txt", archive::READ_DEFAULT, &cancel).is_empty());
    let t = archive::tree(&l);
    assert_eq!((t.files, t.folders, t.open_first()), (2, 1, true));
    // A tar.xz goes the same way.
    let xz = dir.join("a.tar.xz");
    sh("bsdtar", &["-cJf", s(&xz), "-C", s(&dir.0), "tebeo"]);
    let l = archive::list(&xz, archive::CAP_PREVIEW, &cancel);
    assert_eq!(l.entries.len(), 3);
    let out = dir.join("fuera.txt");
    archive::extract_member(&xz, "tebeo/uno.txt", &out, &cancel).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), b"contenido uno");
}
