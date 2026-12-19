//! What Luna shows of the inside of a file: thumbnails (THB), media data for
//! the status bar and Properties (STA-04, STA-05, PRO-19 to 45), what the
//! preview needs before drawing (PRV) and the 30 seconds of a song (CLP).
//!
//! Nothing here knows the window toolkit: pictures come out as plain RGBA
//! ([`Image`]) and everything else as structs and texts. Nothing here starts
//! threads of its own either, apart from reading the output of a program it
//! runs: every function that can take long takes a [`Cancel`] and is meant to
//! be called from a worker (GEN-02).
//!
//! Where Luna 1.5.1 used a C library (poppler, FFmpeg, libarchive), this
//! calls the program of the same project if it is installed (`pdftoppm`,
//! `ffprobe`, `ffmpeg`, `bsdtar`) and does without when it is not; each
//! command line is built by a function of its own, which is what the tests
//! check.

pub mod archive;
pub mod av;
pub mod cache;
pub mod clip;
pub mod decode;
pub mod exif;
pub mod font;
mod i18n;
pub mod markdown;
pub mod meta;
pub mod office;
pub mod pdf;
pub mod player;
pub mod preview;
pub mod run;
#[cfg(feature = "sound")]
pub mod sound;
#[cfg(all(feature = "sound", target_os = "linux"))]
mod sound_pw;
pub mod text;
pub mod thumb;
pub mod uri;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub use thumb::{thumbnail, Why};

/// A decoded picture: `width * height * 4` bytes, red first, alpha not
/// premultiplied.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}×{})", self.width, self.height)
    }
}

impl Image {
    /// THB-07: what it weighs in the memory cache, in KB, at least 1.
    pub fn cost_kb(&self) -> u64 {
        (u64::from(self.width) * u64::from(self.height) * 4 / 1024).max(1)
    }

    /// The colour at (x, y); what the tests look at.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }
}

/// What whoever asked and the worker share, so that the first can call the
/// work off. Cloning gives another handle to the same switch.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// A line of Properties → Metadatos: «label: value». `link` is where the
/// value leads when clicked (the coordinates of a photo, PRO-24).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub value: String,
    pub link: Option<String>,
}

/// A titled group of rows (PRO-19). One with no rows is never handed out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub title: String,
    pub rows: Vec<Row>,
}

impl Section {
    pub(crate) fn new(title: &str) -> Section {
        Section {
            title: title.to_string(),
            rows: Vec::new(),
        }
    }

    /// PRO-19: a row with an empty value is never shown.
    pub(crate) fn add(&mut self, label: &str, value: impl Into<String>) {
        let value = value.into();
        if !value.trim().is_empty() {
            self.rows.push(Row {
                label: label.to_string(),
                value,
                link: None,
            });
        }
    }

    /// The value of the first row with that label.
    pub fn get(&self, label: &str) -> Option<&str> {
        self.rows.iter().find(|r| r.label == label).map(|r| r.value.as_str())
    }
}

/// When a file was last modified, in seconds: what a thumbnail is checked
/// against (THB-04, THB-11).
pub fn mtime_of(meta: &std::fs::Metadata) -> i64 {
    match meta.modified().map(|t| t.duration_since(std::time::UNIX_EPOCH)) {
        Ok(Ok(d)) => d.as_secs() as i64,
        // Before 1970.
        Ok(Err(e)) => -(e.duration().as_secs() as i64),
        Err(_) => 0,
    }
}

#[cfg(test)]
pub(crate) mod testing {
    //! Folders and small files for the tests, under the system's temporary
    //! folder and removed when the test ends.
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(tag: &str) -> TempDir {
            static N: AtomicU32 = AtomicU32::new(0);
            let n = N.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("luna-media-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }

        pub fn join(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A picture with a different colour in each quarter, so that turning it
    /// can be told: red top left, green top right, blue bottom left, white
    /// bottom right.
    pub fn quarters(w: u32, h: u32) -> image::RgbImage {
        image::RgbImage::from_fn(w, h, |x, y| match (x < w / 2, y < h / 2) {
            (true, true) => image::Rgb([255, 0, 0]),
            (false, true) => image::Rgb([0, 255, 0]),
            (true, false) => image::Rgb([0, 0, 255]),
            (false, false) => image::Rgb([255, 255, 255]),
        })
    }

    /// Which of the four colours of [`quarters`] a pixel is nearest to.
    pub fn colour(p: [u8; 4]) -> char {
        match (p[0] > 128, p[1] > 128, p[2] > 128) {
            (true, false, false) => 'r',
            (false, true, false) => 'g',
            (false, false, true) => 'b',
            (true, true, true) => 'w',
            _ => '?',
        }
    }

    /// EXIF data as a camera writes it, for the tests: the given fields.
    pub fn exif_bytes(fields: &[::exif::Field]) -> Vec<u8> {
        let mut w = ::exif::experimental::Writer::new();
        for f in fields {
            w.push_field(f);
        }
        let mut out = std::io::Cursor::new(Vec::new());
        w.write(&mut out, false).unwrap();
        out.into_inner()
    }

    /// A JPEG of [`quarters`] carrying that EXIF data.
    pub fn jpeg_with_exif(w: u32, h: u32, exif: Vec<u8>) -> Vec<u8> {
        use image::ImageEncoder as _;
        let img = quarters(w, h);
        let mut out = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
        enc.set_exif_metadata(exif).unwrap();
        enc.write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgb8).unwrap();
        out
    }

    pub fn png_bytes(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(quarters(w, h))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    /// A zip archive with those members.
    pub fn zip_bytes(members: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write as _;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in members {
            if name.ends_with('/') {
                z.add_directory(name.trim_end_matches('/'), zip::write::SimpleFileOptions::default()).unwrap();
            } else {
                z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(data).unwrap();
            }
        }
        z.finish().unwrap().into_inner()
    }
}
