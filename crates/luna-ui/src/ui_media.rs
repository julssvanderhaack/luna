//! Thumbnails, the preview of the space bar and the media facts of the status bar (THB, PRV, CLP, STA-04, 05).
//!
//! Part of `App` (see `app.rs`): what this file keeps is in [`State`], what
//! it does later in the frame is an [`Act`], and the window calls the
//! `ui_media_*` functions below at the places their names say.
//!
//! What a file holds is read by `luna-media`; this file decides when to
//! ask, runs it on other threads and draws the answers. The preview window
//! is in `ui_media_preview.rs`.
//!
//! Everything that runs another program (`pdftoppm`, `ffmpegthumbnailer`,
//! `ffprobe`, `soffice`, `bsdtar`) goes through [`Programs`]: in the tests
//! (`App::fake_bin` set) it says «not installed» without starting anything.

use super::*;
use luna_media::{av, meta, thumb, Cancel, Image};
use std::cell::OnceCell;
use std::collections::HashSet;
use std::sync::{Condvar, Mutex};

#[path = "ui_media_preview.rs"]
mod preview;

#[cfg(test)]
#[path = "ui_media_tests.rs"]
mod tests;

/// What this part of the window remembers (`App::ui_media`).
pub(super) struct State {
    /// THB-04: what the views paint. Behind a `RefCell` because the icons
    /// are drawn from `&self`.
    thumbs: RefCell<Thumbs>,
    /// PRV-39: the link of a Markdown preview clicked this frame (drawn
    /// from `&self` too).
    pub(super) md_link: RefCell<Option<String>>,
    /// PRV-39, in the tests: the links that would have been opened.
    pub(super) md_opened: Vec<String>,
    /// THB-01: the page «Miniaturas» of the settings, read each frame.
    options: thumb::Options,
    /// Where the caches are, decided the first time one is needed (the
    /// tests have theirs next to their settings).
    folders: OnceCell<Option<Folders>>,
    /// The preview of the space bar, while it is open (PRV).
    preview: Option<preview::Preview>,
    /// PRV-12: the number of the preview's request in force.
    requests: Arc<luna_media::preview::Requests>,
    /// STA-04: the key (`ruta|fecha`) of the selected file, and what was
    /// read of it: `None` while reading, then the summary or nothing.
    brief: Option<(String, Option<Option<String>>)>,
    /// STA-05: the selection of photos it was asked for, and the answer.
    photos: Option<(u64, Option<String>)>,
    /// CLP: the 30 seconds of a song (see [`Player`]); chosen the first
    /// time a preview loads (`sound_chosen`).
    player: Box<dyn Player>,
    sound_chosen: bool,
    /// The tests' stand-in for the sound output, which they play by hand.
    #[cfg_attr(not(test), allow(dead_code))]
    recorder: Option<luna_media::player::Recorder>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl Default for State {
    fn default() -> State {
        let (tx, rx) = channel();
        State {
            thumbs: RefCell::new(Thumbs::default()),
            md_link: RefCell::new(None),
            md_opened: Vec::new(),
            options: thumb::Options::default(),
            folders: OnceCell::new(),
            preview: None,
            requests: Arc::default(),
            brief: None,
            photos: None,
            player: Box::new(Silent),
            sound_chosen: false,
            recorder: None,
            tx,
            rx,
        }
    }
}

/// What was asked for while drawing, done at the end of the frame.
pub(super) enum Act {
    /// PRV-01: Space over the view.
    Open,
    /// PRV-08: Space or Esc in the preview.
    Close,
    /// PRV-08: the previous (−1) or next (+1) item of the view.
    Step(i64),
    /// PRV-08: Intro: the file shown opens with its application.
    OpenShown,
    /// PRV-08: RePág (false) and AvPág (true).
    Page(bool),
    /// PRV-37: a double click on a member of the archive shown.
    Extract(String),
    /// PRV-33: a click on a title of the tree of an archive.
    Sort(luna_media::archive::Column),
}

/// What other threads send back.
enum Msg {
    Brief {
        key: String,
        text: Option<String>,
    },
    Photos {
        key: u64,
        text: String,
    },
    Preview {
        request: u64,
        loaded: preview::Loaded,
    },
    /// PRV-37: a member of `archive` was taken out to `result`.
    Extracted {
        archive: PathBuf,
        name: String,
        result: Result<PathBuf, String>,
    },
}

/// The two cache folders.
#[derive(Clone, Debug)]
struct Folders {
    /// THB-09: the shared freedesktop one, `~/.cache/thumbnails`.
    thumbs: PathBuf,
    /// The user's (`~/.cache`): `luna/office` (THB-26) and `luna/members` (PRV-38).
    user: PathBuf,
}

/// The one seam where another program can be started. In the tests every
/// kind that needs one is taken as «not installed», and nothing runs.
#[derive(Clone, Copy, Debug)]
struct Programs {
    real: bool,
}

impl Programs {
    /// THB-19, THB-20: kinds whose thumbnail a program makes. An office
    /// document may need `pdftoppm` for the PDF a preview made.
    fn thumb_needs_one(mime: &str) -> bool {
        mime == "application/pdf" || luna_media::office::is_office(mime) || mime.starts_with("video/") || mime.starts_with("audio/")
    }

    fn may_thumb(self, mime: &str) -> bool {
        self.real || !Programs::thumb_needs_one(mime)
    }

    /// STA-04: images are read here; films and songs by `ffprobe`.
    fn brief(self, path: &Path, mime: &str, cancel: &Cancel) -> Option<String> {
        if !self.real && !mime.starts_with("image/") {
            return None;
        }
        meta::brief(path, mime, cancel)
    }

    fn probe(self, path: &Path, cancel: &Cancel) -> Option<av::Probe> {
        if !self.real {
            return None;
        }
        av::probe(path, cancel)
    }

    /// PRV-21, PRV-22.
    fn frame(self, path: &Path, area: (u32, u32), cancel: &Cancel) -> Option<Image> {
        if !self.real {
            return None;
        }
        luna_media::preview::frame(path, area, cancel)
    }

    /// PRV-19: page `page` (from 1) to fit `area`.
    fn page(self, path: &Path, page: u32, area: (u32, u32), cancel: &Cancel) -> Result<(Image, luna_media::pdf::PdfInfo), luna_media::pdf::PdfError> {
        if !self.real {
            return Err(luna_media::pdf::PdfError::Missing("pdftoppm"));
        }
        luna_media::pdf::render(path, page, |i| luna_media::pdf::preview_dpi(i, area.0, area.1), cancel)
    }

    /// PRV-25 to 29.
    fn office_pdf(self, cache: &Path, path: &Path, wanted: &dyn Fn() -> bool, cancel: &Cancel) -> Result<PathBuf, luna_media::office::OfficeError> {
        if !self.real {
            return Err(luna_media::office::OfficeError::NotInstalled);
        }
        luna_media::office::to_pdf(cache, path, wanted, cancel)
    }

    /// PRV-32: zip and tar are read here; the rest by `bsdtar`.
    fn list(self, path: &Path, cancel: &Cancel) -> luna_media::archive::Listing {
        if !self.real && !read_here(path) {
            return luna_media::archive::Listing {
                needs_bsdtar: true,
                ..Default::default()
            };
        }
        luna_media::archive::list(path, luna_media::archive::CAP_PREVIEW, cancel)
    }
}

/// Whether `luna-media` reads this archive itself (zip, tar, tar.gz), by
/// its first bytes, as it decides.
fn read_here(path: &Path) -> bool {
    use std::io::Read as _;
    let mut head = Vec::new();
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(512).read_to_end(&mut head);
    }
    head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") || head.starts_with(&[0x1f, 0x8b]) || head.get(257..262) == Some(b"ustar")
}

/// The MIME type of an item. The system's database when there is one;
/// without it (Windows, macOS, the tests) the short table of `kind` knows
/// too few of the kinds the preview and the thumbnails care about, so
/// these are added by extension.
pub(super) fn mime_of(e: &Entry) -> String {
    let m = kind::mime(e);
    if kind::database().is_some() || e.is_dir || e.broken {
        return m.to_string();
    }
    let name = e.display_name().to_lowercase();
    const MORE: [(&str, &str); 35] = [
        (".tar.gz", "application/x-compressed-tar"),
        (".tgz", "application/x-compressed-tar"),
        (".tar.xz", "application/x-xz-compressed-tar"),
        (".tar.zst", "application/x-zstd-compressed-tar"),
        (".tar.bz2", "application/x-bzip2-compressed-tar"),
        (".tar", "application/x-tar"),
        (".zip", "application/zip"),
        (".7z", "application/x-7z-compressed"),
        (".rar", "application/vnd.rar"),
        (".iso", "application/x-cd-image"),
        (".jar", "application/x-java-archive"),
        (".rpm", "application/x-rpm"),
        (".epub", "application/epub+zip"),
        (".cbz", "application/vnd.comicbook+zip"),
        (".cbr", "application/vnd.comicbook-rar"),
        (".ttf", "font/ttf"),
        (".otf", "font/otf"),
        (".ttc", "font/collection"),
        (".woff", "font/woff"),
        (".woff2", "font/woff2"),
        (".json", "application/json"),
        (".xml", "application/xml"),
        (".toml", "application/toml"),
        (".yaml", "application/x-yaml"),
        (".yml", "application/x-yaml"),
        (".sh", "application/x-shellscript"),
        (".js", "application/javascript"),
        (".sql", "application/sql"),
        (".docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
        (".xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        (".pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
        (".odt", "application/vnd.oasis.opendocument.text"),
        (".ods", "application/vnd.oasis.opendocument.spreadsheet"),
        (".tif", "image/tiff"),
        (".tiff", "image/tiff"),
    ];
    const TEXT: [&str; 9] = ["rs", "py", "c", "h", "cpp", "csv", "html", "css", "ts"];
    if let Some((_, m)) = MORE.iter().find(|(ext, _)| name.ends_with(ext)) {
        return m.to_string();
    }
    if m != "application/octet-stream" {
        return m.to_string();
    }
    if TEXT.contains(&e.extension().as_str()) {
        return "text/plain".into();
    }
    m.to_string()
}

// ---- the 30 seconds of a song (CLP) ----

/// CLP-01: what plays the clip of a song. Luna 1.5.1 had it as an option
/// at build time (PRV-51): with the feature `sound` it is [`Sound`];
/// without it, [`Silent`], which never sounds, so the player stays hidden
/// and the preview works the same without it.
pub(super) trait Player {
    /// PRV-42: starts the clip of a song as the preview shows it.
    fn start(&mut self, path: &Path);
    /// PRV-47: stops without waiting.
    fn stop(&mut self);
    /// PRV-08: P.
    fn toggle(&mut self);
    /// What is shown while it sounds: state, position in the song and the
    /// clip's plan. `None` hides the player.
    fn status(&self) -> Option<(luna_media::clip::State, f64, luna_media::clip::Plan)>;
    /// CLP-06: in how many milliseconds the window should look again.
    fn poll_ms(&self) -> Option<u64> {
        None
    }
}

/// No sound at all.
pub(super) struct Silent;

impl Player for Silent {
    fn start(&mut self, _path: &Path) {}
    fn stop(&mut self) {}
    fn toggle(&mut self) {}
    fn status(&self) -> Option<(luna_media::clip::State, f64, luna_media::clip::Plan)> {
        None
    }
}

/// What a song is played from and into: in the program, `ffmpeg` and the
/// system's output; in the tests, a constant level into a recorder.
type Opener = Box<dyn Fn(&Path) -> (luna_media::player::Source, luna_media::player::Device)>;

/// CLP-05 to 10: the clip through `luna_media::player`, on a thread for
/// each song; the window only reads its state.
pub(super) struct Sound {
    open: Opener,
    ctx: egui::Context,
    clip: Option<luna_media::player::Clip>,
    path: Option<PathBuf>,
}

impl Sound {
    fn new(ctx: &egui::Context, open: Opener) -> Sound {
        Sound {
            open,
            ctx: ctx.clone(),
            clip: None,
            path: None,
        }
    }
}

impl Player for Sound {
    fn start(&mut self, path: &Path) {
        self.stop();
        let (source, device) = (self.open)(path);
        let ctx = self.ctx.clone();
        let (clip, worker) = luna_media::player::Clip::new(source, device, Box::new(move || ctx.request_repaint()));
        std::thread::spawn(move || worker.run());
        self.clip = Some(clip);
        self.path = Some(path.to_path_buf());
    }

    fn stop(&mut self) {
        // CLP-07: never waits; the worker closes the output on its thread.
        if let Some(clip) = self.clip.take() {
            clip.stop();
        }
    }

    fn toggle(&mut self) {
        let Some(clip) = &self.clip else { return };
        if clip.toggle() {
            return;
        }
        // CLP-09: P after the end plays it again from its start.
        if let (Some(luna_media::clip::State::Finished), Some(path)) = (self.status().map(|s| s.0), self.path.clone()) {
            self.start(&path);
        }
    }

    fn status(&self) -> Option<(luna_media::clip::State, f64, luna_media::clip::Plan)> {
        match self.clip.as_ref()?.status() {
            luna_media::player::Status::Sounding { state, position, plan } => Some((state, position, plan)),
            _ => None,
        }
    }

    fn poll_ms(&self) -> Option<u64> {
        self.clip.as_ref()?.status().poll_ms()
    }
}

impl App {
    /// CLP-01: the player of this build, chosen once. The tests never open
    /// a sound output nor start `ffmpeg`: they get two seconds of a constant
    /// level at 100 Hz into a recorder they play by hand.
    pub(super) fn ui_media_choose_sound(&mut self, ctx: &egui::Context) {
        if std::mem::replace(&mut self.ui_media.sound_chosen, true) || !cfg!(feature = "sound") {
            return;
        }
        if self.fake_bin.is_some() {
            let rec = luna_media::player::Recorder::default();
            self.ui_media.recorder = Some(rec.clone());
            let open: Opener = Box::new(move |_| (luna_media::player::constant_source(2.0, 100, 1.0), rec.device()));
            self.ui_media.player = Box::new(Sound::new(ctx, open));
        } else {
            #[cfg(feature = "sound")]
            {
                let open: Opener = Box::new(|path| (luna_media::player::song(path.to_path_buf()), luna_media::sound::device()));
                self.ui_media.player = Box::new(Sound::new(ctx, open));
            }
        }
    }
}

// ---- thumbnails (THB) ----

/// One job for the threads of thumbnails.
struct Req {
    key: String,
    path: PathBuf,
    mime: String,
    /// THB-31: the first lines of a text instead of a picture.
    peek: bool,
}

/// What the threads of thumbnails send back.
enum Done {
    /// A picture to show: the camera's own first (THB-17), then the thumbnail.
    Picture { key: String, image: Image },
    /// The job is over.
    End { key: String, end: End },
    /// THB-31.
    Peek { key: String, lines: Vec<String> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Made,
    /// THB-06: nobody painted it lately: asked again at the next paint.
    Again,
    /// No thumbnail: not asked again while the window lives (THB-14).
    None,
}

/// What the threads share with the window.
struct Shared {
    /// THB-05: the latest request is served first.
    queue: Mutex<Vec<Req>>,
    wake: Condvar,
    /// THB-06: when each pending key was last painted, in ms from `epoch`.
    painted: Mutex<HashMap<String, u64>>,
    epoch: Instant,
    /// THB-08: set when the window goes.
    cancel: Cancel,
    folders: Folders,
    programs: Programs,
}

impl Shared {
    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    fn touch(&self, key: &str) {
        let now = self.now_ms();
        self.painted.lock().unwrap_or_else(|p| p.into_inner()).insert(key.to_string(), now);
    }

    fn forget(&self, key: &str) {
        self.painted.lock().unwrap_or_else(|p| p.into_inner()).remove(key);
    }

    fn wanted(&self, key: &str) -> bool {
        let painted = self.painted.lock().unwrap_or_else(|p| p.into_inner()).get(key).copied();
        painted.is_some_and(|at| thumb::still_wanted(self.now_ms(), at))
    }

    /// THB-15, through `luna-media`'s job.
    fn make(&self, req: &Req, tx: &Sender<Done>, ctx: &egui::Context) -> End {
        if !self.programs.may_thumb(&req.mime) {
            return End::None;
        }
        let job = thumb::Job {
            path: &req.path,
            mime: &req.mime,
            cache: &self.folders.thumbs,
            office_cache: Some(&self.folders.user),
            cancel: &self.cancel,
        };
        let result = job.run(&|| self.wanted(&req.key), &mut |image, _stage| {
            let _ = tx.send(Done::Picture {
                key: req.key.clone(),
                image: image.clone(),
            });
            ctx.request_repaint();
        });
        match result {
            Ok(_) => End::Made,
            Err(thumb::Why::NotWanted | thumb::Why::Cancelled) => End::Again,
            Err(_) => End::None,
        }
    }
}

/// THB-05: the threads that make thumbnails and read first lines.
struct Pool {
    shared: Arc<Shared>,
    rx: Receiver<Done>,
}

impl Pool {
    fn new(ctx: &egui::Context, folders: Folders, programs: Programs) -> Pool {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Vec::new()),
            wake: Condvar::new(),
            painted: Mutex::new(HashMap::new()),
            epoch: Instant::now(),
            cancel: Cancel::new(),
            folders,
            programs,
        });
        let (tx, rx) = channel();
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
        for _ in 0..thumb::worker_threads(cores) {
            let (shared, tx, ctx) = (shared.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || work(&shared, &tx, &ctx));
        }
        Pool { shared, rx }
    }

    fn push(&self, req: Req) {
        self.shared.touch(&req.key);
        self.shared.queue.lock().unwrap_or_else(|p| p.into_inner()).push(req);
        self.shared.wake.notify_one();
    }
}

impl Drop for Pool {
    /// THB-08: the queue is emptied and what is running called off; the
    /// threads end by themselves (the window does not wait for them).
    fn drop(&mut self) {
        self.shared.cancel.cancel();
        self.shared.queue.lock().unwrap_or_else(|p| p.into_inner()).clear();
        self.shared.wake.notify_all();
    }
}

fn work(shared: &Shared, tx: &Sender<Done>, ctx: &egui::Context) {
    luna_platform::set_thread_niceness(thumb::NICE);
    loop {
        let req = {
            let mut queue = shared.queue.lock().unwrap_or_else(|p| p.into_inner());
            loop {
                if shared.cancel.cancelled() {
                    return;
                }
                if let Some(req) = queue.pop() {
                    break req;
                }
                queue = shared.wake.wait(queue).unwrap_or_else(|p| p.into_inner());
            }
        };
        let done = if req.peek {
            Done::Peek {
                lines: luna_media::text::peek(&req.path),
                key: req.key,
            }
        } else {
            let end = shared.make(&req, tx, ctx);
            Done::End { key: req.key, end }
        };
        if tx.send(done).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

/// THB-04, THB-07, THB-32: what is in memory and what was asked.
struct Thumbs {
    /// THB-07: the pictures, as textures, 96 MB at most; one that goes is
    /// freed with its handle.
    pictures: thumb::MemCache<egui::TextureHandle>,
    /// THB-14: keys with no thumbnail.
    failed: HashSet<String>,
    /// Keys asked for and not answered yet.
    asked: HashSet<String>,
    /// THB-32: first lines of texts, empty answers too.
    peeks: thumb::MemCache<Vec<String>>,
    pool: Option<Pool>,
}

impl Default for Thumbs {
    fn default() -> Thumbs {
        Thumbs {
            pictures: thumb::MemCache::new(thumb::MEMORY_KB),
            failed: HashSet::new(),
            asked: HashSet::new(),
            peeks: thumb::MemCache::new(luna_media::text::PEEK_CACHE_FILES),
            pool: None,
        }
    }
}

impl Thumbs {
    /// THB-04: asks for it once, and says it is still being painted.
    fn ask(&mut self, ctx: &egui::Context, folders: &Folders, programs: Programs, req: Req) {
        let pool = self.pool.get_or_insert_with(|| Pool::new(ctx, folders.clone(), programs));
        if self.asked.contains(&req.key) {
            pool.shared.touch(&req.key);
        } else {
            self.asked.insert(req.key.clone());
            pool.push(req);
        }
    }
}

/// The picture fitted in `rect`, centred, its proportion kept.
fn paint_texture(p: &Painter, rect: Rect, tex: &egui::TextureHandle) {
    let [w, h] = tex.resolution();
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let s = (rect.width() / w).min(rect.height() / h);
    let r = Rect::from_center_size(rect.center(), vec2(w * s, h * s));
    p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// A picture of `luna-media` as a texture of the window.
fn texture(ctx: &egui::Context, name: String, image: &Image) -> egui::TextureHandle {
    let size = [image.width as usize, image.height as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &image.rgba);
    ctx.load_texture(name, pixels, egui::TextureOptions::LINEAR)
}

impl App {
    /// Where the caches are: the user's, or for a test a folder next to its
    /// settings, so that it never writes in the user's cache.
    fn media_folders(&self) -> Option<Folders> {
        self.ui_media
            .folders
            .get_or_init(|| {
                if self.fake_bin.is_some() {
                    let base = self.settings_file.as_deref()?.parent()?.join("cache");
                    Some(Folders {
                        thumbs: base.join("thumbnails"),
                        user: base,
                    })
                } else {
                    Some(Folders {
                        thumbs: luna_platform::thumbnail_cache()?,
                        user: luna_platform::user_cache()?,
                    })
                }
            })
            .clone()
    }

    fn programs(&self) -> Programs {
        Programs { real: self.fake_bin.is_none() }
    }

    /// MOD-39, THB-04: draws the thumbnail of `e` in `rect` if there is one
    /// in memory, or its first lines (THB-30, TIL-07); asks for what is
    /// missing. `false`: the icon of its kind is to be drawn.
    pub(super) fn ui_media_icon(&self, p: &Painter, rect: Rect, e: &Entry) -> bool {
        self.ui_media_icon_with(p, rect, e, &paint_texture)
    }

    /// PRO-05: is the thumbnail of `e` made already?
    pub(super) fn ui_media_thumb_ready(&self, e: &Entry) -> bool {
        !e.is_dir && !e.broken && self.ui_media.thumbs.borrow_mut().pictures.get(&thumb::key(&e.path, e.mtime)).is_some()
    }

    /// `ui_media_icon`, with `paint` drawing the thumbnail (the tiles round
    /// it and frame it, TIL-05, ui_look.rs).
    pub(super) fn ui_media_icon_with(&self, p: &Painter, rect: Rect, e: &Entry, paint: &dyn Fn(&Painter, Rect, &egui::TextureHandle)) -> bool {
        if e.is_dir || e.broken {
            return false;
        }
        let o = self.ui_media.options;
        let size = e.size.unwrap_or(0);
        // REM-19: no thumbnails on a server. (Administrator places do not
        // exist in this version yet.)
        let (remote, readable) = (self.ui_remote_is_remote(&e.path), self.ui_look_readable(e));
        let mime = mime_of(e);
        let key = thumb::key(&e.path, e.mtime);
        let Some(folders) = self.media_folders() else {
            return false;
        };
        let mut thumbs = self.ui_media.thumbs.borrow_mut();
        if thumb::may_ask(false, remote, readable, &o) && thumb::can_thumb(&mime, size, &o) {
            if let Some(tex) = thumbs.pictures.get(&key) {
                paint(p, rect, tex);
                return true;
            }
            if !thumbs.failed.contains(&key) {
                let req = Req {
                    key,
                    path: e.path.clone(),
                    mime,
                    peek: false,
                };
                thumbs.ask(p.ctx(), &folders, self.programs(), req);
            }
            return false;
        }
        // TIL-07: first lines on icons big enough to read them.
        if rect.height() < 48.0 || !luna_media::text::may_peek(&mime, size, o.enabled, readable, remote) {
            return false;
        }
        match thumbs.peeks.get(&key) {
            Some(lines) if !lines.is_empty() => {
                self.paint_page(p, rect, lines);
                true
            }
            Some(_) => false,
            None => {
                let req = Req {
                    key,
                    path: e.path.clone(),
                    mime,
                    peek: true,
                };
                thumbs.ask(p.ctx(), &folders, self.programs(), req);
                false
            }
        }
    }

    /// TIL-07, TIL-09: a square of side min(94 % of the height, width) with
    /// the lines in monospace of max(4, side / 13.5) px, the text at 82 %,
    /// margins of 8 % (4.8 % at the right); only lines that fit whole.
    fn paint_page(&self, p: &Painter, rect: Rect, lines: &[String]) {
        let t = &self.theme;
        let side = (rect.height() * 0.94).min(rect.width());
        let page = Rect::from_center_size(rect.center(), vec2(side, side));
        p.rect_filled(page, look::radius_small(), alpha(t.fg, 15));
        p.rect_stroke(page, look::radius_small(), Stroke::new(1.0, alpha(t.fg, 23)), egui::StrokeKind::Inside);
        let size = (side / 13.5).max(4.0);
        let inner = Rect::from_min_max(page.min + vec2(side * 0.08, side * 0.08), page.max - vec2(side * 0.048, side * 0.08));
        let clipped = p.with_clip_rect(inner.intersect(p.clip_rect()));
        let color = alpha(t.fg, 209);
        let mut y = inner.top();
        for line in lines {
            let g = self.galley(&clipped, line, size, color, Face { mono: true, ..PLAIN });
            let h = g.size().y;
            if y + h > inner.bottom() {
                break;
            }
            clipped.galley(pos2(inner.left(), y), g, color);
            y += h;
        }
    }

    /// The answers of the threads of thumbnails, made textures.
    fn take_thumbs(&mut self, ctx: &egui::Context) {
        let mut thumbs = self.ui_media.thumbs.borrow_mut();
        let thumbs = &mut *thumbs;
        let Some(pool) = &thumbs.pool else { return };
        while let Ok(done) = pool.rx.try_recv() {
            match done {
                Done::Picture { key, image } => {
                    let tex = texture(ctx, format!("miniatura:{key}"), &image);
                    thumbs.pictures.insert(key, tex, image.cost_kb());
                }
                Done::End { key, end } => {
                    pool.shared.forget(&key);
                    thumbs.asked.remove(&key);
                    if end == End::None {
                        thumbs.failed.insert(key);
                    }
                }
                Done::Peek { key, lines } => {
                    pool.shared.forget(&key);
                    thumbs.asked.remove(&key);
                    thumbs.peeks.insert(key, lines, 1);
                }
            }
        }
    }

    // ---- the status bar (STA-04, STA-05) ----

    /// STA-04: what the status bar says of the one selected item instead
    /// of its date: «  ·  4000 × 3000», nothing while it is read, `None`
    /// to say the date.
    pub(super) fn ui_media_brief_text(&self, e: &Entry) -> Option<String> {
        let (key, state) = self.ui_media.brief.as_ref()?;
        if *key != thumb::key(&e.path, e.mtime) {
            return None;
        }
        match state {
            None => Some(String::new()),
            Some(Some(text)) => Some(format!("  ·  {text}")),
            Some(None) => None,
        }
    }

    /// STA-05: «  ·  fotos del 3 mar 2024 al 9 ene 2025» for a selection
    /// of photos, once read; empty otherwise.
    pub(super) fn ui_media_photos_text(&self, picked: &[Entry]) -> String {
        match &self.ui_media.photos {
            Some((key, Some(text))) if *key == photos_key(picked) && !text.is_empty() => format!("  ·  {text}"),
            _ => String::new(),
        }
    }

    /// Asks for the media facts of the selection when it changed.
    fn ask_status(&mut self, ctx: &egui::Context) {
        let count = self.selection.len();
        let picked = if (1..=luna_media::exif::RANGE_MAX).contains(&count) {
            self.selected()
        } else {
            Vec::new()
        };
        // STA-04: one local, readable file with something to say.
        let one = match picked.as_slice() {
            [e] if !e.is_dir && !e.broken && e.size.unwrap_or(0) > 0 && meta::has_metadata(&mime_of(e)) => Some(e.clone()),
            _ => None,
        };
        match one {
            Some(e) => {
                let key = thumb::key(&e.path, e.mtime);
                if self.ui_media.brief.as_ref().map(|b| &b.0) != Some(&key) {
                    self.ui_media.brief = Some((key.clone(), None));
                    let (tx, ctx, programs, mime) = (self.ui_media.tx.clone(), ctx.clone(), self.programs(), mime_of(&e));
                    std::thread::spawn(move || {
                        let text = programs.brief(&e.path, &mime, &Cancel::new());
                        if tx.send(Msg::Brief { key, text }).is_ok() {
                            ctx.request_repaint();
                        }
                    });
                }
            }
            None => self.ui_media.brief = None,
        }
        // STA-05: 2 to 2000 pictures.
        let photos = picked.len() >= luna_media::exif::RANGE_MIN && picked.iter().all(|e| !e.is_dir && mime_of(e).starts_with("image/"));
        if !photos {
            self.ui_media.photos = None;
            return;
        }
        let key = photos_key(&picked);
        if self.ui_media.photos.as_ref().map(|p| p.0) == Some(key) {
            return;
        }
        self.ui_media.photos = Some((key, None));
        let (tx, ctx, lang) = (self.ui_media.tx.clone(), ctx.clone(), self.lang);
        let paths: Vec<PathBuf> = picked.into_iter().map(|e| e.path).collect();
        std::thread::spawn(move || {
            let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
            let text = luna_media::exif::photo_range(&refs, lang, &Cancel::new());
            if tx.send(Msg::Photos { key, text }).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    // ---- the hooks the window calls ----

    /// At the end of the frame, for each act asked for.
    pub(super) fn ui_media_act(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Open => self.open_preview(ctx),
            Act::Close => self.close_preview(),
            Act::Step(by) => self.step_preview(ctx, by),
            Act::OpenShown => {
                if let Some(p) = self.ui_media.preview.take() {
                    self.ui_media.player.stop();
                    self.open_all(ctx, vec![p.entry.clone()]);
                }
            }
            Act::Page(forward) => self.turn_preview_page(ctx, forward),
            Act::Extract(inner) => self.extract_member(ctx, inner),
            Act::Sort(column) => self.sort_preview_tree(column),
        }
    }

    /// At the start of each frame: what worker threads have sent.
    pub(super) fn ui_media_poll(&mut self, ctx: &egui::Context) {
        let s = &self.settings;
        self.ui_media.options = thumb::Options {
            enabled: s.bool("thumbs/enabled", true),
            pdf: s.bool("thumbs/pdf", true),
            books: s.bool("thumbs/books", true),
            videos: s.bool("thumbs/videos", true),
            max_mb: s.int("thumbs/maxMB", 50).clamp(1, 2000) as u64,
        };
        self.take_thumbs(ctx);
        while let Ok(msg) = self.ui_media.rx.try_recv() {
            match msg {
                Msg::Brief { key, text } => {
                    if let Some(brief) = self.ui_media.brief.as_mut().filter(|b| b.0 == key) {
                        brief.1 = Some(text);
                    }
                }
                Msg::Photos { key, text } => {
                    if let Some(photos) = self.ui_media.photos.as_mut().filter(|p| p.0 == key) {
                        photos.1 = Some(text);
                    }
                }
                Msg::Preview { request, loaded } => {
                    if self.ui_media.requests.is_current(request) {
                        self.preview_loaded(ctx, loaded);
                    }
                }
                Msg::Extracted { archive, name, result } => self.extracted(ctx, &archive, &name, result),
            }
        }
        self.ask_status(ctx);
    }

    /// Before the keys of the window. `true` when a dialog of this file is
    /// open and the keys are its own.
    pub(super) fn ui_media_keys(&mut self, ctx: &egui::Context) -> bool {
        if ctx.text_edit_focused() || self.renaming.is_some() {
            return false;
        }
        if self.ui_media.preview.is_some() {
            // PRV-09: its keys walk the folder whatever has the focus; the
            // rest of the window's still work.
            self.preview_keys(ctx);
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Space)) {
            self.acts.push(super::Act::UiMedia(Act::Open));
        }
        false
    }

    /// Rows for the menu of the selection; `e` is the item under the pointer.
    pub(super) fn ui_media_item_menu(&mut self, _ui: &mut egui::Ui, _e: &Entry) {}

    /// Rows for the menu of the folder's empty space.
    pub(super) fn ui_media_folder_menu(&mut self, _ui: &mut egui::Ui) {}

    /// The dialogs and windows of this file, over the rest.
    pub(super) fn ui_media_windows(&mut self, ctx: &egui::Context) {
        self.preview_window(ctx);
    }
}

/// STA-05: which selection an answer belongs to.
fn photos_key(picked: &[Entry]) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for e in picked {
        e.path.hash(&mut h);
        e.mtime.hash(&mut h);
    }
    h.finish()
}
