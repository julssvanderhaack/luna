//! Thumbnails (THB-01 to 25): which files get one, the order a job
//! follows, and the makers for each kind. The cache on disk is in
//! [`crate::cache`]; the pool of threads that runs the jobs belongs to
//! whoever draws, and finds here what it needs to decide (THB-04 to 08).

use crate::decode::{self, DecodeError};
use crate::run::{run, temp_name, Cmd, RunError};
use crate::{archive, cache, exif, font, mtime_of, office, pdf, Cancel, Image};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

/// THB-01: the settings of the page «Miniaturas».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// `thumbs/enabled`: the switch of them all, in a listing.
    pub enabled: bool,
    /// `thumbs/pdf`: PDF and office documents.
    pub pdf: bool,
    /// `thumbs/books`: EPUB, comics and type faces.
    pub books: bool,
    /// `thumbs/videos`: video, and the covers of songs.
    pub videos: bool,
    /// `thumbs/maxMB`: pictures and documents over this get none.
    pub max_mb: u64,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            enabled: true,
            pdf: true,
            books: true,
            videos: true,
            max_mb: 50,
        }
    }
}

/// THB-02.
pub fn is_comic(mime: &str) -> bool {
    matches!(
        mime,
        "application/vnd.comicbook+zip"
            | "application/vnd.comicbook-rar"
            | "application/x-cbz"
            | "application/x-cbr"
            | "application/x-cb7"
            | "application/x-cbt"
    )
}

/// THB-02.
pub fn is_font(mime: &str) -> bool {
    matches!(
        mime,
        "font/ttf" | "font/otf" | "font/collection" | "font/woff" | "font/woff2" | "application/x-font-ttf" | "application/x-font-otf"
    )
}

/// THB-02.
pub fn is_epub(mime: &str) -> bool {
    mime == "application/epub+zip"
}

/// THB-01: does a file of this kind and size get a thumbnail? As in Luna
/// 1.5.1, `thumbs/enabled` is not looked at here but in [`may_ask`]: it
/// turns every kind off in a listing, and Properties shows the thumbnail
/// of a file whatever it says.
pub fn can_thumb(mime: &str, size: u64, o: &Options) -> bool {
    let small = size <= o.max_mb.saturating_mul(1024 * 1024);
    if mime.starts_with("image/") {
        small && mime != "image/x-xcf"
    } else if mime == "application/pdf" || office::is_office(mime) {
        o.pdf && small
    } else if is_epub(mime) || is_comic(mime) || is_font(mime) {
        o.books
    } else if mime.starts_with("video/") {
        o.videos
    } else {
        o.videos && matches!(mime, "audio/mpeg" | "audio/flac" | "audio/mp4" | "audio/x-m4a")
    }
}

/// THB-03: in a listing, thumbnails are never asked for folders, for
/// remote or administrator paths, or for files that cannot be read (an old
/// thumbnail would hide the red cross); and for nothing at all with
/// `thumbs/enabled` off.
pub fn may_ask(is_dir: bool, remote_or_admin: bool, readable: bool, o: &Options) -> bool {
    o.enabled && !is_dir && !remote_or_admin && readable
}

/// THB-04: what a thumbnail is known by in memory: the path and the date
/// of the file in seconds.
pub fn key(path: &Path, mtime: i64) -> String {
    format!("{}|{mtime}", path.display())
}

/// THB-05: how many threads make thumbnails: one less than there are
/// cores, two at least. The latest request is served first.
pub fn worker_threads(cores: usize) -> usize {
    cores.saturating_sub(1).max(2)
}

/// THB-05: the niceness those threads run at.
pub const NICE: i32 = 10;
/// THB-06: a job nobody has painted for this long is dropped when its
/// turn comes, without being marked as failed.
pub const STALE_MS: u64 = 2500;
/// THB-07: the memory cache holds this many KB of pictures.
pub const MEMORY_KB: u64 = 96 * 1024;
/// THB-07: how long after the queue empties freed memory is handed back.
pub const TRIM_AFTER_MS: u64 = 2000;
/// THB-08: how long quitting waits for the jobs in hand.
pub const QUIT_WAIT_MS: u64 = 5000;

/// THB-06: is a job last painted at `painted_ms` still worth doing at
/// `now_ms`?
pub fn still_wanted(now_ms: u64, painted_ms: u64) -> bool {
    now_ms.saturating_sub(painted_ms) < STALE_MS
}

/// THB-07, THB-32: a cache that forgets what was used longest ago once it
/// holds more than it may. Each entry weighs what the caller says (KB of
/// pixels for thumbnails, 1 for the first lines of a text).
#[derive(Debug)]
pub struct MemCache<V> {
    max: u64,
    total: u64,
    tick: u64,
    items: HashMap<String, (V, u64, u64)>,
}

impl<V> MemCache<V> {
    pub fn new(max_cost: u64) -> MemCache<V> {
        MemCache {
            max: max_cost,
            total: 0,
            tick: 0,
            items: HashMap::new(),
        }
    }

    /// The value, which is now the most recently used.
    pub fn get(&mut self, key: &str) -> Option<&V> {
        self.tick += 1;
        let tick = self.tick;
        self.items.get_mut(key).map(|e| {
            e.2 = tick;
            &e.0
        })
    }

    /// Keeps the value. One that weighs more than the whole cache is not kept.
    pub fn insert(&mut self, key: String, value: V, cost: u64) {
        let cost = cost.max(1);
        if let Some(old) = self.items.remove(&key) {
            self.total -= old.1;
        }
        if cost > self.max {
            return;
        }
        self.tick += 1;
        self.items.insert(key, (value, cost, self.tick));
        self.total += cost;
        while self.total > self.max {
            let Some(oldest) = self.items.iter().min_by_key(|(_, e)| e.2).map(|(k, _)| k.clone()) else {
                break;
            };
            if let Some(e) = self.items.remove(&oldest) {
                self.total -= e.1;
            }
        }
    }

    pub fn total_cost(&self) -> u64 {
        self.total
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Why there is no thumbnail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    Cancelled,
    /// THB-06: nobody was looking any more. Ask again at the next paint.
    NotWanted,
    /// THB-14: this version of the file already failed.
    FailedBefore,
    /// A kind or a format this build makes no thumbnail of. Nothing is
    /// recorded: Luna 1.5.1, which shares the cache, may well make it.
    Unsupported,
    /// The program that makes it is not installed. Nothing is recorded
    /// either (FALLO-34): it may be installed tomorrow.
    MissingProgram(&'static str),
    /// An office document with no picture inside and no PDF made yet:
    /// there may be one once it has been previewed (THB-25).
    NotYet,
    /// It was tried and did not work. This is recorded (THB-14).
    Failed(String),
}

/// THB-20: the command that takes a frame of a film, or the cover of a
/// song, 15 % in.
pub fn video_command(path: &Path, out: &Path) -> Cmd {
    Cmd::new("ffmpegthumbnailer")
        .arg("-i")
        .path(path)
        .arg("-o")
        .path(out)
        .arg("-s")
        .arg(cache::SIZE.to_string())
        .arg("-c")
        .arg("png")
        .arg("-t")
        .arg("15%")
}

/// THB-20: how long that may take.
pub const VIDEO_TIME: Duration = Duration::from_secs(15);

/// A picture already in memory, as a thumbnail.
fn from_bytes(data: &[u8]) -> Result<Image, Why> {
    if data.is_empty() {
        return Err(Why::Failed("no picture inside".into()));
    }
    match decode::load_bytes(data, cache::SIZE, cache::SIZE) {
        Ok(l) => Ok(l.image),
        // A cover in AVIF or JXL: not read here.
        Err(DecodeError::Unknown) => Err(Why::Unsupported),
        Err(DecodeError::Failed(e)) => Err(Why::Failed(e)),
    }
}

fn fit(image: Image) -> Image {
    let (w, h) = decode::fit(image.width, image.height, cache::SIZE, cache::SIZE);
    if (w, h) == (image.width, image.height) {
        return image;
    }
    match image::RgbaImage::from_raw(image.width, image.height, image.rgba) {
        Some(buf) => {
            let small = image::imageops::thumbnail(&buf, w, h);
            Image {
                width: w,
                height: h,
                rgba: small.into_raw(),
            }
        }
        None => Image {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        },
    }
}

/// The cover a song carries, read here: what is done for audio when
/// `ffmpegthumbnailer` is not installed.
fn embedded_cover(path: &Path) -> Option<Image> {
    use lofty::file::TaggedFileExt as _;
    let file = lofty::read_from_path(path).ok()?;
    let picture = file.tags().iter().find_map(|t| t.pictures().first())?;
    decode::load_bytes(picture.data(), cache::SIZE, cache::SIZE).ok().map(|l| l.image)
}

fn video(path: &Path, mime: &str, cancel: &Cancel) -> Result<Image, Why> {
    let out = temp_name(&std::env::temp_dir(), "luna-thumb-", ".png");
    let ran = run(&video_command(path, &out), VIDEO_TIME, cancel, 1024);
    let result = match ran {
        Ok(_) => decode::load(&out, cache::SIZE, cache::SIZE)
            .map(|l| l.image)
            .map_err(|_| Why::Failed("no frame".into())),
        Err(RunError::Missing) if mime.starts_with("audio/") => embedded_cover(path).ok_or(Why::MissingProgram("ffmpegthumbnailer")),
        Err(RunError::Missing) => Err(Why::MissingProgram("ffmpegthumbnailer")),
        Err(RunError::Cancelled) => Err(Why::Cancelled),
        Err(RunError::Timeout) => Err(Why::Failed("too slow".into())),
        Err(RunError::Failed { stderr, .. }) => Err(Why::Failed(stderr)),
    };
    let _ = std::fs::remove_file(&out);
    result
}

fn of_pdf(path: &Path, cancel: &Cancel) -> Result<Image, Why> {
    match pdf::thumbnail(path, cancel) {
        Ok(image) => Ok(fit(image)),
        Err(pdf::PdfError::Missing(program)) => Err(Why::MissingProgram(program)),
        Err(pdf::PdfError::Cancelled) => Err(Why::Cancelled),
        Err(pdf::PdfError::Unreadable) => Err(Why::Failed("locked or without pages".into())),
    }
}

/// THB-17 to 25: makes the thumbnail of a file, 256 pixels at most on
/// its longer side, never enlarged. `office_cache` is the user's cache
/// folder, where the preview keeps the PDFs of office documents.
pub fn generate(path: &Path, mime: &str, office_cache: Option<&Path>, cancel: &Cancel) -> Result<Image, Why> {
    if is_epub(mime) {
        return from_bytes(&archive::epub_cover(path, cancel));
    }
    if is_comic(mime) {
        return from_bytes(&archive::comic_cover(path, cancel));
    }
    if is_font(mime) {
        return font::sample(path).map_err(|e| match e {
            font::FontError::Unknown => Why::Unsupported,
            font::FontError::Failed(e) => Why::Failed(e),
        });
    }
    if mime.starts_with("image/") {
        return match decode::load(path, cache::SIZE, cache::SIZE) {
            Ok(l) => Ok(l.image),
            Err(DecodeError::Unknown) => Err(Why::Unsupported),
            Err(DecodeError::Failed(e)) => Err(Why::Failed(e)),
        };
    }
    if mime == "application/pdf" {
        return of_pdf(path, cancel);
    }
    if office::is_office(mime) {
        // Never LibreOffice here: the picture the file carries, or the
        // PDF a preview already made.
        if let Some(image) = office::embedded_thumbnail(path, cancel) {
            return Ok(fit(image));
        }
        return match office_cache.and_then(|c| office::cached_pdf(c, path)) {
            Some(made) => of_pdf(&made, cancel),
            None => Err(Why::NotYet),
        };
    }
    if mime.starts_with("video/") || mime.starts_with("audio/") {
        return video(path, mime, cancel);
    }
    Err(Why::Unsupported)
}

/// Which picture [`Job::run`] is handing over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// THB-17: the one embedded by the camera, to show meanwhile.
    Quick,
    /// The thumbnail itself.
    Final,
}

/// One thumbnail to make.
#[derive(Clone, Copy, Debug)]
pub struct Job<'a> {
    pub path: &'a Path,
    pub mime: &'a str,
    /// The folder of the shared cache (`~/.cache/thumbnails`).
    pub cache: &'a Path,
    /// The user's cache folder (`~/.cache`), for the PDFs of office
    /// documents; `None` not to look there.
    pub office_cache: Option<&'a Path>,
    pub cancel: &'a Cancel,
}

impl Job<'_> {
    /// THB-15: the job in its order: is it still wanted? → the cache on
    /// disk → the mark of failure → the embedded preview → make it → hand
    /// it over → write it. `deliver` gets each picture as soon as there is
    /// one, the final one before it is written (THB-13).
    pub fn run(&self, wanted: &dyn Fn() -> bool, deliver: &mut dyn FnMut(&Image, Stage)) -> Result<Image, Why> {
        if self.cancel.cancelled() {
            return Err(Why::Cancelled);
        }
        if !wanted() {
            return Err(Why::NotWanted);
        }
        let meta = std::fs::metadata(self.path).map_err(|e| Why::Failed(e.to_string()))?;
        let (mtime, size) = (mtime_of(&meta), meta.len());
        if let Some((image, _)) = cache::lookup(self.cache, self.path, mtime) {
            deliver(&image, Stage::Final);
            return Ok(image);
        }
        if cache::failed_before(self.cache, self.path, mtime) {
            return Err(Why::FailedBefore);
        }
        if exif::may_have_preview(self.mime) {
            if let Some(quick) = exif::preview(self.path) {
                deliver(&quick, Stage::Quick);
            }
        }
        let made = generate(self.path, self.mime, self.office_cache, self.cancel);
        // Called off while it was being made: neither shown nor recorded.
        if self.cancel.cancelled() {
            return Err(Why::Cancelled);
        }
        match made {
            Ok(image) => {
                deliver(&image, Stage::Final);
                // Not being able to write it is no reason to hide it.
                let _ = cache::store(self.cache, self.path, mtime, size, &image);
                Ok(image)
            }
            Err(why) => {
                if matches!(why, Why::Failed(_)) {
                    let _ = cache::store_failure(self.cache, self.path, mtime, size);
                }
                Err(why)
            }
        }
    }
}

/// The thumbnail of `path`: from the shared cache in `cache` if somebody
/// already made it, else made now and left there. There is no size to
/// choose: Luna makes and keeps the 256-pixel one (`large`) and takes any
/// other it finds (THB-11, THB-13).
pub fn thumbnail(path: &Path, mime: &str, cache: &Path, cancel: &Cancel) -> Result<Image, Why> {
    let job = Job {
        path,
        mime,
        cache,
        office_cache: None,
        cancel,
    };
    job.run(&|| true, &mut |_, _| {})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{colour, exif_bytes, jpeg_with_exif, png_bytes, zip_bytes, TempDir};

    const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

    #[test]
    fn thb_01_what_gets_a_thumbnail() {
        let o = Options::default();
        assert_eq!(
            o,
            Options {
                enabled: true,
                pdf: true,
                books: true,
                videos: true,
                max_mb: 50
            }
        );
        let mb = 1024 * 1024;
        assert!(can_thumb("image/png", 50 * mb, &o));
        assert!(!can_thumb("image/png", 50 * mb + 1, &o));
        assert!(!can_thumb("image/x-xcf", 10, &o));
        assert!(can_thumb("application/pdf", 10, &o) && !can_thumb("application/pdf", 51 * mb, &o));
        assert!(can_thumb(DOCX, 10, &o) && !can_thumb(DOCX, 51 * mb, &o));
        // No size limit for books, type faces, video and songs.
        for m in [
            "application/epub+zip",
            "application/x-cbz",
            "font/ttf",
            "video/mp4",
            "audio/mpeg",
            "audio/flac",
            "audio/mp4",
            "audio/x-m4a",
        ] {
            assert!(can_thumb(m, 5000 * mb, &o), "{m}");
        }
        // Other sound has no cover to show.
        assert!(!can_thumb("audio/x-wav", 10, &o));
        assert!(!can_thumb("audio/x-vorbis+ogg", 10, &o));
        assert!(!can_thumb("text/plain", 10, &o));
        // Each setting turns its own kinds off, and only those.
        let off = |f: fn(&mut Options)| {
            let mut o = Options::default();
            f(&mut o);
            o
        };
        // `thumbs/enabled` is the switch of them all, where files are listed.
        let none = off(|o| o.enabled = false);
        assert!(can_thumb("image/png", 10, &none) && !may_ask(false, false, true, &none));
        let no_pdf = off(|o| o.pdf = false);
        assert!(!can_thumb("application/pdf", 10, &no_pdf) && !can_thumb(DOCX, 10, &no_pdf) && can_thumb("image/png", 10, &no_pdf));
        let no_books = off(|o| o.books = false);
        assert!(!can_thumb("application/epub+zip", 10, &no_books) && !can_thumb("font/otf", 10, &no_books) && !can_thumb("application/x-cbr", 10, &no_books));
        let no_videos = off(|o| o.videos = false);
        assert!(!can_thumb("video/mp4", 10, &no_videos) && !can_thumb("audio/mpeg", 10, &no_videos));
        let small = off(|o| o.max_mb = 1);
        assert!(can_thumb("image/png", mb, &small) && !can_thumb("image/png", mb + 1, &small));
    }

    #[test]
    fn thb_02_comics_fonts_and_epub() {
        for m in [
            "application/vnd.comicbook+zip",
            "application/vnd.comicbook-rar",
            "application/x-cbz",
            "application/x-cbr",
            "application/x-cb7",
            "application/x-cbt",
        ] {
            assert!(is_comic(m), "{m}");
        }
        for m in [
            "font/ttf",
            "font/otf",
            "font/collection",
            "font/woff",
            "font/woff2",
            "application/x-font-ttf",
            "application/x-font-otf",
        ] {
            assert!(is_font(m), "{m}");
        }
        assert!(is_epub("application/epub+zip"));
        assert!(!is_comic("application/zip") && !is_font("font/sfnt") && !is_epub("application/zip"));
    }

    #[test]
    fn thb_03_never_asked_in_a_listing() {
        let o = Options::default();
        assert!(may_ask(false, false, true, &o));
        assert!(!may_ask(true, false, true, &o));
        assert!(!may_ask(false, true, true, &o));
        assert!(!may_ask(false, false, false, &o));
    }

    #[test]
    fn thb_04_key() {
        assert_eq!(key(Path::new("/a/b c.png"), 1_700_000_000), "/a/b c.png|1700000000");
    }

    #[test]
    fn thb_05_threads() {
        assert_eq!(worker_threads(1), 2);
        assert_eq!(worker_threads(2), 2);
        assert_eq!(worker_threads(4), 3);
        assert_eq!(worker_threads(12), 11);
        assert_eq!(NICE, 10);
    }

    #[test]
    fn thb_06_a_job_nobody_looks_at_is_dropped_without_a_mark() {
        assert!(still_wanted(10_000, 9_000));
        assert!(still_wanted(10_000, 7_501));
        assert!(!still_wanted(10_000, 7_500));
        let dir = TempDir::new("thumb-stale");
        let cache = dir.join("thumbnails");
        let file = dir.join("a.png");
        std::fs::write(&file, png_bytes(40, 40)).unwrap();
        let cancel = Cancel::new();
        let job = Job {
            path: &file,
            mime: "image/png",
            cache: &cache,
            office_cache: None,
            cancel: &cancel,
        };
        let mut delivered = 0;
        assert_eq!(job.run(&|| false, &mut |_, _| delivered += 1), Err(Why::NotWanted));
        assert_eq!(delivered, 0);
        // Nothing was written, so the next paint can ask again.
        assert!(!cache.exists());
        assert!(job.run(&|| true, &mut |_, _| {}).is_ok());
    }

    #[test]
    fn thb_07_memory_cache() {
        assert_eq!(MEMORY_KB, 96 * 1024);
        let img = |w, h| Image {
            width: w,
            height: h,
            rgba: Vec::new(),
        };
        assert_eq!(img(256, 256).cost_kb(), 256);
        assert_eq!(img(256, 192).cost_kb(), 192);
        assert_eq!(img(4, 4).cost_kb(), 1); // never nothing
        let mut c: MemCache<&str> = MemCache::new(10);
        c.insert("a".into(), "A", 4);
        c.insert("b".into(), "B", 4);
        assert_eq!(c.get("a"), Some(&"A")); // now `b` is the oldest
        c.insert("c".into(), "C", 4);
        assert_eq!(c.get("b"), None);
        assert_eq!(c.get("a").copied(), Some("A"));
        assert_eq!(c.get("c").copied(), Some("C"));
        assert_eq!((c.total_cost(), c.len()), (8, 2));
        // Putting a key again replaces it and its weight.
        c.insert("a".into(), "A2", 1);
        assert_eq!((c.get("a").copied(), c.total_cost()), (Some("A2"), 5));
        // What does not fit at all is not kept, and pushes nothing out.
        c.insert("huge".into(), "H", 11);
        assert_eq!((c.get("huge").copied(), c.len()), (None, 2));
        assert_eq!((TRIM_AFTER_MS, QUIT_WAIT_MS), (2000, 5000));
    }

    fn inode(p: &Path) -> u64 {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            std::fs::metadata(p).unwrap().ino()
        }
        #[cfg(not(unix))]
        {
            let _ = p;
            0
        }
    }

    #[test]
    fn thb_16_made_once_reused_and_remade_when_the_file_changes() {
        let dir = TempDir::new("thumb-16");
        let cache = dir.join("thumbnails");
        let file = dir.join("foto.png");
        std::fs::write(&file, png_bytes(800, 600)).unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(1000);
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(old).unwrap();

        // An 800 × 600 picture gives a thumbnail 256 wide in `large`.
        let first = thumbnail(&file, "image/png", &cache, &Cancel::new()).unwrap();
        assert_eq!((first.width, first.height), (256, 192));
        let stored = cache::file_for(&cache, "large", &file);
        assert_eq!(image::image_dimensions(&stored).unwrap(), (256, 192));
        let mtime = mtime_of(&std::fs::metadata(&file).unwrap());
        assert_eq!(cache::png_mtime(&stored), Some(mtime));
        let (ino, written) = (inode(&stored), std::fs::metadata(&stored).unwrap().modified().unwrap());

        // A second visit with nothing in memory uses that very file: to
        // prove nothing is decoded again, the original is made unreadable
        // as a picture, keeping its date.
        std::fs::write(&file, b"no longer a picture").unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(old).unwrap();
        let second = thumbnail(&file, "image/png", &cache, &Cancel::new()).unwrap();
        assert_eq!(second, first);
        assert_eq!(inode(&stored), ino);
        assert_eq!(std::fs::metadata(&stored).unwrap().modified().unwrap(), written);

        // The date of the original changes: it is made again.
        std::fs::write(&file, png_bytes(300, 600)).unwrap();
        let newer = std::time::SystemTime::now() - Duration::from_secs(500);
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(newer).unwrap();
        let third = thumbnail(&file, "image/png", &cache, &Cancel::new()).unwrap();
        assert_eq!((third.width, third.height), (128, 256));
        assert_eq!(image::image_dimensions(&stored).unwrap(), (128, 256));
        assert_eq!(cache::png_mtime(&stored), Some(mtime_of(&std::fs::metadata(&file).unwrap())));
    }

    #[test]
    fn thb_15_order_of_a_job() {
        let dir = TempDir::new("thumb-15");
        let cache = dir.join("thumbnails");
        // A photo with a smaller copy embedded: the copy comes first, then
        // the real one, and the real one is handed over before it is
        // written (THB-13).
        let upright = ::exif::Field {
            tag: ::exif::Tag::Orientation,
            ifd_num: ::exif::In::PRIMARY,
            value: ::exif::Value::Short(vec![1]),
        };
        let small = jpeg_with_exif(160, 120, exif_bytes(std::slice::from_ref(&upright)));
        let mut w = ::exif::experimental::Writer::new();
        w.push_field(&upright);
        w.set_jpeg(&small, ::exif::In::THUMBNAIL);
        let mut data = std::io::Cursor::new(Vec::new());
        w.write(&mut data, false).unwrap();
        let file = dir.join("foto.jpg");
        std::fs::write(&file, jpeg_with_exif(640, 480, data.into_inner())).unwrap();
        let cancel = Cancel::new();
        let job = Job {
            path: &file,
            mime: "image/jpeg",
            cache: &cache,
            office_cache: None,
            cancel: &cancel,
        };
        let stored = cache::file_for(&cache, "large", &file);
        let mut seen: Vec<(Stage, u32, bool)> = Vec::new();
        let made = job.run(&|| true, &mut |img, stage| seen.push((stage, img.width, stored.exists()))).unwrap();
        assert_eq!(seen, [(Stage::Quick, 160, false), (Stage::Final, 256, false)]);
        assert_eq!((made.width, made.height), (256, 192));
        assert!(stored.exists());
        // From the cache now: one delivery, the final one; the embedded
        // copy is not even looked for.
        let mut seen: Vec<Stage> = Vec::new();
        job.run(&|| true, &mut |_, stage| seen.push(stage)).unwrap();
        assert_eq!(seen, [Stage::Final]);
        // A PNG is not asked for an embedded copy at all.
        let png = dir.join("a.png");
        std::fs::write(&png, png_bytes(300, 300)).unwrap();
        let job = Job {
            path: &png,
            mime: "image/png",
            cache: &cache,
            office_cache: None,
            cancel: &cancel,
        };
        let mut seen: Vec<Stage> = Vec::new();
        job.run(&|| true, &mut |_, stage| seen.push(stage)).unwrap();
        assert_eq!(seen, [Stage::Final]);
    }

    #[test]
    fn thb_14_a_failure_is_marked_and_not_tried_again() {
        let dir = TempDir::new("thumb-14");
        let cache = dir.join("thumbnails");
        let file = dir.join("rota.png");
        std::fs::write(&file, &png_bytes(300, 300)[..90]).unwrap();
        let r = thumbnail(&file, "image/png", &cache, &Cancel::new());
        assert!(matches!(r, Err(Why::Failed(_))), "{r:?}");
        let mark = cache::file_for(&cache, cache::FAIL_DIR, &file);
        assert_eq!(image::image_dimensions(&mark).unwrap(), (1, 1));
        assert!(!cache::file_for(&cache, "large", &file).exists());
        assert_eq!(thumbnail(&file, "image/png", &cache, &Cancel::new()), Err(Why::FailedBefore));
        // FALLO-34: the download ends, the file changes, and it is tried
        // again.
        std::fs::write(&file, png_bytes(300, 300)).unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(later).unwrap();
        assert!(thumbnail(&file, "image/png", &cache, &Cancel::new()).is_ok());
    }

    #[test]
    fn thb_14_no_mark_when_it_is_not_the_file_that_failed() {
        let dir = TempDir::new("thumb-nomark");
        let cache = dir.join("thumbnails");
        let fail = |p: &Path| cache::file_for(&cache, cache::FAIL_DIR, p).exists();
        // A format this build does not read.
        let heic = dir.join("a.heic");
        std::fs::write(&heic, b"\0\0\0\x18ftypheic").unwrap();
        assert_eq!(thumbnail(&heic, "image/heif", &cache, &Cancel::new()), Err(Why::Unsupported));
        assert!(!fail(&heic));
        // A packed type face.
        let woff = dir.join("a.woff2");
        std::fs::write(&woff, b"wOF2....").unwrap();
        assert_eq!(thumbnail(&woff, "font/woff2", &cache, &Cancel::new()), Err(Why::Unsupported));
        assert!(!fail(&woff));
        // A kind with no thumbnail at all.
        let txt = dir.join("a.txt");
        std::fs::write(&txt, b"hola").unwrap();
        assert_eq!(thumbnail(&txt, "text/plain", &cache, &Cancel::new()), Err(Why::Unsupported));
        // An office document with no picture inside: maybe later (THB-25).
        let doc = dir.join("a.docx");
        std::fs::write(&doc, zip_bytes(&[("word/document.xml", b"<a/>")])).unwrap();
        assert_eq!(thumbnail(&doc, DOCX, &cache, &Cancel::new()), Err(Why::NotYet));
        assert!(!fail(&doc));
        // Called off.
        let png = dir.join("a.png");
        std::fs::write(&png, png_bytes(300, 300)).unwrap();
        let cancel = Cancel::new();
        cancel.cancel();
        assert_eq!(thumbnail(&png, "image/png", &cache, &cancel), Err(Why::Cancelled));
        assert!(!cache.join("large").exists());
    }

    #[test]
    fn thb_20_frame_of_a_video() {
        let c = video_command(Path::new("/v/mi vídeo.mkv"), Path::new("/tmp/luna-thumb-abc123.png"));
        assert_eq!(c.program, "ffmpegthumbnailer");
        assert_eq!(
            c.args_lossy(),
            [
                "-i",
                "/v/mi vídeo.mkv",
                "-o",
                "/tmp/luna-thumb-abc123.png",
                "-s",
                "256",
                "-c",
                "png",
                "-t",
                "15%"
            ]
        );
        assert_eq!(VIDEO_TIME, Duration::from_secs(15));
        // Something that is no video: the program fails and that is
        // recorded; or it is not installed, and then nothing is (FALLO-34).
        let dir = TempDir::new("thumb-video");
        let cache = dir.join("thumbnails");
        let file = dir.join("falso.mp4");
        std::fs::write(&file, b"not a video").unwrap();
        let r = thumbnail(&file, "video/mp4", &cache, &Cancel::new());
        let marked = cache::file_for(&cache, cache::FAIL_DIR, &file).exists();
        match r {
            Err(Why::MissingProgram("ffmpegthumbnailer")) => assert!(!marked),
            Err(Why::Failed(_)) => assert!(marked),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn thb_21_and_23_covers_as_thumbnails() {
        let dir = TempDir::new("thumb-covers");
        let cache = dir.join("thumbnails");
        let comic = dir.join("tebeo.cbz");
        std::fs::write(&comic, zip_bytes(&[("p10.png", &png_bytes(50, 50)), ("p2.png", &png_bytes(600, 900))])).unwrap();
        let t = thumbnail(&comic, "application/vnd.comicbook+zip", &cache, &Cancel::new()).unwrap();
        // The first page in natural order, reduced.
        assert_eq!((t.width, t.height), (171, 256));
        let container = br#"<container><rootfiles><rootfile full-path="c.opf"/></rootfiles></container>"#;
        let opf = br#"<package><manifest><item id="c" href="tapa.png" properties="cover-image"/></manifest></package>"#;
        let book = dir.join("libro.epub");
        std::fs::write(
            &book,
            zip_bytes(&[("META-INF/container.xml", container), ("c.opf", opf), ("tapa.png", &png_bytes(100, 160))]),
        )
        .unwrap();
        let t = thumbnail(&book, "application/epub+zip", &cache, &Cancel::new()).unwrap();
        // Small covers are not enlarged.
        assert_eq!((t.width, t.height), (100, 160));
        // A comic with no pages is a failure, and is recorded.
        let empty = dir.join("vacio.cbz");
        std::fs::write(&empty, zip_bytes(&[("leeme.txt", b"1")])).unwrap();
        assert!(matches!(thumbnail(&empty, "application/x-cbz", &cache, &Cancel::new()), Err(Why::Failed(_))));
        assert!(cache::failed_before(&cache, &empty, mtime_of(&std::fs::metadata(&empty).unwrap())));
    }

    #[test]
    fn thb_24_and_25_fonts_and_office_documents() {
        let dir = TempDir::new("thumb-misc");
        let cache = dir.join("thumbnails");
        let face = dir.join("Hack.ttf");
        std::fs::write(&face, epaint_default_fonts::HACK_REGULAR).unwrap();
        let t = thumbnail(&face, "font/ttf", &cache, &Cancel::new()).unwrap();
        assert_eq!((t.width, t.height), (256, 256));
        assert_eq!(t.pixel(0, 0), [0xf6, 0xf5, 0xf1, 0xff]);
        // The picture an office document carries, reduced to 256.
        let doc = dir.join("a.odt");
        std::fs::write(&doc, zip_bytes(&[("Thumbnails/thumbnail.png", &png_bytes(512, 724))])).unwrap();
        let t = thumbnail(&doc, "application/vnd.oasis.opendocument.text", &cache, &Cancel::new()).unwrap();
        assert_eq!((t.width, t.height), (181, 256));
        assert_eq!(colour(t.pixel(2, 2)), 'r');
    }
}
