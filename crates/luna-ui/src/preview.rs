//! La vista previa con Espacio (PRV): ver un archivo sin abrirlo, y pasar a los demás con las
//! flechas. Todo se lee en otro hilo; lo que llega tarde, cuando ya se mira otro, se tira.

use crate::app::{Action, Dialog, LunaApp};
use crate::chores::{Feed, Load};
use crate::lineicons::{self, Icon};
use crate::markdown::Doc;
use crate::textview::{Keys, Text};
use crate::widgets::{self, line, Look};
use crate::fileicons;
use crossbeam_channel::TryRecvError;
use egui::text::{LayoutJob, TextFormat};
use egui::{pos2, vec2, Align, Align2, Color32, ColorImage, Id, Key, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, Vec2};
use luna_core::bg::{Task, Waker};
use luna_core::format::{self, DateStyle};
use luna_core::i18n::{tr, trf};
use luna_core::places::path_key;
use luna_core::{mime, Entry};
use luna_integrations::tree::{Order, Tree};
use luna_integrations::{archive, images, media, office, text, thumbs, video};
use luna_platform::{AudioClip, ClipState, ComGuard, ImageMode};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Lo más que se lee de un texto (PRV-41).
const TEXT: usize = 512 * 1024;
/// Lo más que se enseña de un comprimido (PRV-32).
const MEMBERS: usize = 50_000;
/// Lo que mide el icono cuando no hay otra cosa que enseñar.
const ICON: f32 = 160.0;
/// Con una flecha pulsada se pasa deprisa por muchos: no se lee ninguno hasta que se para en él.
const HURRY: Duration = Duration::from_millis(200);
const SETTLE: Duration = Duration::from_millis(120);
/// Lo que sigue un vídeo sin que se pinte ningún fotograma suyo.
const UNSEEN: Duration = Duration::from_secs(2);
/// Lo que suena de una canción, en segundos.
const CLIP: f64 = 30.0;

/// Lo que va llegando del hilo que lee.
enum Found {
    Image(ColorImage),
    VideoInfo(f64),
    /// Una página de ese PDF: cuál es y cuántas tiene.
    Page(ColorImage, PathBuf, u32, u32),
    Text(Text),
    Markdown(Doc),
    Archive(Tree),
    /// Los datos de debajo: etiqueta y valor, o solo un valor.
    Facts(Vec<(String, String)>),
}

/// Un dato suelto, o un aviso.
fn note(text: String) -> Found {
    Found::Facts(vec![(String::new(), text)])
}

enum Body {
    /// Nada todavía, o nada más que el icono.
    Icon,
    Image(TextureHandle),
    Text(Text),
    Markdown(Doc),
    Archive(Contents),
}

/// Lo que hay en un comprimido, con su orden y su fila elegida.
struct Contents {
    tree: Tree,
    by: Order,
    down: bool,
    sel: Option<usize>,
    rows: Vec<(usize, usize)>,
}

pub struct Preview {
    entry: Entry,
    /// «tipo  ·  tamaño  ·  modificado…»
    about: String,
    body: Body,
    facts: Vec<(String, String)>,
    reading: Option<Feed<Found>>,
    since: Instant,
    /// Cuándo se empieza a leer, si se ha llegado deprisa.
    start: Option<Instant>,
    hurried: bool,
    /// El PDF que se ve (el suyo, o el de un documento), la página y cuántas tiene.
    pdf: Option<(PathBuf, u32, u32)>,
    clip: Option<AudioClip>,
    video: Option<Video>,
    /// Lo que se está sacando de un comprimido para abrirlo.
    pub member: Option<(String, Load<Result<PathBuf, String>>)>,
    /// Los puntos que hay para una imagen.
    fit: (u32, u32),
    /// ¿Se abrió desde lo encontrado en el panel «Buscar»? Entonces las flechas pasan por ahí.
    found: bool,
}

#[derive(Default)]
struct Video {
    duration: f64,
    at: f64,
    seeking: Option<f64>,
    work: Option<VideoWork>,
}

type NextFrame = Arc<Mutex<Option<(ColorImage, f64)>>>;

struct VideoWork {
    next: NextFrame,
    done: Load<bool>,
    playing: bool,
}

impl Video {
    fn request(&mut self, waker: &Waker, path: PathBuf, fit: (u32, u32), playing: bool) {
        let next = NextFrame::default();
        let slot = next.clone();
        let wake = waker.clone();
        let at = self.at;
        let done = Load::new(waker, move |task| {
            let put = |image, at| {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((image, at));
                wake();
            };
            if playing {
                // Si nadie recoge los fotogramas (ventana tapada o minimizada), se queda en pausa.
                let mut taken = Instant::now();
                let mut unseen = false;
                let played = video::play(&path, at, task, |pixels, at| {
                    if slot.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
                        taken = Instant::now();
                    } else if taken.elapsed() > UNSEEN {
                        unseen = true;
                        return task.cancel.cancel();
                    }
                    put(color(video::SIZE, pixels), at);
                });
                played || unseen
            } else if let Some(frame) = video::frame(&path, fit, at, task) {
                put(color(frame.dimensions(), frame.as_raw()), at);
                true
            } else {
                false
            }
        });
        self.work = Some(VideoWork { next, done, playing });
    }
}

/// Lo que hace falta para leer un archivo.
struct Job {
    path: PathBuf,
    is_dir: bool,
    size: u64,
    mime: &'static str,
    fit: (u32, u32),
    cache: PathBuf,
}

#[derive(PartialEq, Eq)]
struct PictureKey {
    path: PathBuf,
    modified: std::time::SystemTime,
    length: u64,
    fit: (u32, u32),
    page: u32,
}

type PreviewPicture = (ColorImage, (u32, u32));
static RECENT_PICTURES: Mutex<VecDeque<(PictureKey, PreviewPicture)>> = Mutex::new(VecDeque::new());

fn picture_key(path: &Path, fit: (u32, u32), page: u32) -> Option<PictureKey> {
    let metadata = std::fs::metadata(luna_platform::long_path(path)).ok()?;
    Some(PictureKey { path: path.to_path_buf(), modified: metadata.modified().ok()?, length: metadata.len(), fit, page })
}

/// ¿Está ya hecha, de haberla visto hace un momento?
fn is_recent(path: &Path, fit: (u32, u32)) -> bool {
    let Some(key) = picture_key(path, fit, 0) else { return false };
    RECENT_PICTURES.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(id, _)| id == &key)
}

fn preview_picture(
    path: &Path,
    fit: (u32, u32),
    page: u32,
    render: impl FnOnce() -> Option<PreviewPicture>,
) -> Option<PreviewPicture> {
    let identity = || picture_key(path, fit, page);
    let Some(key) = identity() else { return render() };
    {
        let mut cache = RECENT_PICTURES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = cache.iter().position(|(id, _)| id == &key) {
            let item = cache.remove(i)?;
            let image = item.1.clone();
            cache.push_back(item);
            return Some(image);
        }
    }
    let picture = render()?;
    const PIXELS: usize = 8 * 1024 * 1024;
    if picture.0.pixels().len() <= PIXELS && identity().as_ref() == Some(&key) {
        let mut cache = RECENT_PICTURES.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|(id, _)| id != &key);
        while cache.iter().map(|(_, (image, _))| image.pixels().len()).sum::<usize>() + picture.0.pixels().len() > PIXELS || cache.len() >= 8 {
            cache.pop_front();
        }
        cache.push_back((key, picture.clone()));
    }
    Some(picture)
}

/// Lee un archivo y va diciendo lo que encuentra; si no dice nada, se queda su icono (PRV-15).
fn read(job: &Job, task: &Task, say: &(dyn Fn(Found) + Sync)) {
    let path = job.path.as_path();
    if job.is_dir {
        return say(note(format::item_count(luna_core::entry::count_items(path, true))));
    }
    let mime = mime::of_file(path, job.mime);
    let visual = matches!(mime::class_of(mime), mime::FileClass::Image | mime::FileClass::Video)
        || mime == "application/pdf" || office::is_office(job.mime);
    // Si la grande ya está hecha, la miniatura sería un trabajo de más.
    if visual && !task.is_cancelled() && !is_recent(path, job.fit) {
        if let Some(thumb) = thumbs::cached_preview(path) {
            say(Found::Image(color(thumb.dimensions(), thumb.as_raw())));
        }
    }
    if mime.starts_with("image/") {
        // Se ha pasado a otro mientras se buscaba la miniatura: la grande ya no la espera nadie.
        if task.is_cancelled() {
            return;
        }
        let image = preview_picture(path, job.fit, 0, || {
            let i = images::open(path, job.fit)?;
            Some((color(i.image.dimensions(), i.image.as_raw()), i.full))
        });
        if let Some((image, (w, h))) = image {
            say(Found::Image(image));
            return say(note(format!("{w} × {h}")));
        }
    }
    if mime == "application/pdf" {
        return page(path, 0, job.fit, None, say);
    }
    if mime.starts_with("video/") || mime.starts_with("audio/") {
        // Lo que tarde uno no retrasa al otro.
        return std::thread::scope(|s| {
            s.spawn(|| {
                let _com = ComGuard::new();
                let (facts, duration) = media::preview_info(path);
                if mime.starts_with("video/") {
                    say(Found::VideoInfo(duration));
                }
                if !facts.is_empty() {
                    say(Found::Facts(facts));
                }
            });
            if mime.starts_with("video/") {
                if let Some(frame) = video::frame(path, job.fit, 0.0, task) {
                    say(Found::Image(color(frame.dimensions(), frame.as_raw())));
                    return;
                }
            }
            if let Some(i) = luna_platform::shell_image(path, job.fit.0.max(job.fit.1).min(1600), ImageMode::Thumbnail, true) {
                say(Found::Image(color((i.width, i.height), &i.pixels)));
            }
        });
    }
    // Un tipo de letra (PRV): su muestra, como la miniatura pero a mayor tamaño.
    if mime::class_of(mime) == mime::FileClass::Font {
        if let Some(img) = thumbs::font_sample(path, job.fit.0.max(job.fit.1).min(1024)) {
            return say(Found::Image(color(img.dimensions(), img.as_raw())));
        }
    }
    // Antes que los comprimidos: un .docx es un zip por dentro.
    if office::is_office(mime) || office::is_office(job.mime) {
        return document(job, mime, task, say);
    }
    if archive::is_archive(path) {
        say(note(tr("Leyendo el contenido…")));
        return say(match archive::list(path, MEMBERS, task) {
            Ok(l) if !l.entries.is_empty() => Found::Archive(Tree::new(l)),
            Ok(_) => note(tr("Está vacío.")),
            Err(e) if archive::is_locked(&e) => note(tr("Comprimido cifrado: hace falta la contraseña para ver su contenido")),
            Err(e) => note(format!("{}\n{e}", tr("No se puede leer el contenido."))),
        });
    }
    // También lo que no se sabe qué es: muchos son textos.
    if job.size > 0 && (mime::is_texty(mime) || mime::class_of(mime) == mime::FileClass::Other) {
        let Some(t) = text::read(path, TEXT) else { return };
        if mime == "text/markdown" && !t.cut {
            return say(Found::Markdown(Doc::new(&t.text)));
        }
        let mut lines: Vec<String> = t.text.lines().map(String::from).collect();
        if t.cut {
            lines.extend([String::new(), tr("… (solo los primeros 512 KB)")]);
        }
        let syntax = crate::preview_syntax::highlight(path, &lines, || task.is_cancelled());
        say(Found::Text(Text::code(lines, syntax)));
    } else if job.size == 0 {
        say(note(tr("Está vacío.")));
    }
}

/// Un documento de oficina (PRV-25): su miniatura, si la lleva, mientras se prepara el PDF.
fn document(job: &Job, mime: &str, task: &Task, say: &(dyn Fn(Found) + Sync)) {
    if let Some(pdf) = office::cached(&job.path, &job.cache) {
        return page(&pdf, 0, job.fit, None, say);
    }
    let thumb = office::thumbnail(&job.path);
    if let Some(i) = &thumb {
        say(Found::Image(color(i.dimensions(), i.as_raw())));
    }
    if !office::has_pages(mime) {
        if thumb.is_none() {
            say(note(tr("Esta base de datos no incluye una miniatura.")));
        }
        return;
    }
    if !office::available() {
        return say(note(tr("Instala LibreOffice para ver las páginas")));
    }
    say(note(tr("Preparando las páginas con LibreOffice…")));
    match office::convert(&job.path, &job.cache, task) {
        Ok(pdf) => page(&pdf, 0, job.fit, None, say),
        Err(e) => say(note(e)),
    }
}

fn page(pdf: &Path, n: u32, fit: (u32, u32), pages: Option<u32>, say: &(dyn Fn(Found) + Sync)) {
    let result = preview_picture(pdf, fit, n, || {
        let (image, pages) = if let Some(pages) = pages {
            (luna_platform::pdf_raster(pdf, n, fit)?, pages)
        } else {
            let p = luna_platform::pdf_page(pdf, n, fit)?;
            (p.image, p.pages)
        };
        Some((color((image.width, image.height), &image.pixels), (pages, 0)))
    });
    match result {
        Some((image, (pages, _))) => say(Found::Page(image, pdf.to_path_buf(), n, pages)),
        None => say(note(tr("No se puede mostrar (¿protegido?)"))),
    }
}

fn color((w, h): (u32, u32), pixels: &[u8]) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([w as usize, h as usize], pixels)
}

/// «1:47»
fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Los datos se parten de línea detrás del punto que los separa, no por la mitad de uno: «44.1 kHz»
/// va junto. Los largos, por donde haga falta.
const TIED: &str = "\u{a0}\u{a0}·  ";
fn tied(text: &str) -> String {
    let part = |s: &str| if s.chars().count() <= 40 { s.replace(' ', "\u{a0}") } else { s.into() };
    text.split(format::SEP).map(part).collect::<Vec<_>>().join(TIED)
}

/// Lo que mide la ventana (PRV-03).
fn size(ctx: &egui::Context) -> Vec2 {
    let s = ctx.content_rect().size();
    vec2((s.x * 0.7).max(520.0), (s.y * 0.8).max(400.0))
}

impl Preview {
    /// Recoge lo que haya llegado.
    fn collect(&mut self, ctx: &egui::Context) {
        loop {
            let Some(r) = &self.reading else { break };
            match r.next() {
                Ok(Found::Image(i)) => {
                    if self.video.as_ref().is_none_or(|v| v.work.is_none() && v.at == 0.0) {
                        self.body = self.image(ctx, i);
                    }
                }
                Ok(Found::VideoInfo(duration)) => {
                    self.video.get_or_insert_with(Video::default).duration = duration.max(0.0);
                }
                Ok(Found::Page(i, pdf, n, all)) => {
                    self.body = self.image(ctx, i);
                    self.pdf = Some((pdf, n, all));
                    self.page_note();
                }
                Ok(Found::Text(t)) => self.body = Body::Text(t),
                Ok(Found::Markdown(d)) => self.body = Body::Markdown(d),
                Ok(Found::Archive(t)) => self.contents(t),
                Ok(Found::Facts(f)) => self.facts = f,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.reading = None,
            }
        }
        let Some(video) = &mut self.video else { return };
        let Some(work) = &mut video.work else { return };
        let result = work.done.get().copied();
        let next = work.next.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((frame, at)) = next {
            video.at = at;
            if let Body::Image(texture) = &mut self.body {
                texture.set(frame, TextureOptions::LINEAR);
            } else {
                self.body = Body::Image(ctx.load_texture("vista-previa", frame, TextureOptions::LINEAR));
            }
        }
        if let Some(ok) = result {
            video.work = None;
            if !ok {
                self.facts.push((String::new(), tr("No se puede reproducir la vista previa. Comprueba que FFmpeg esté disponible.")));
            }
        }
    }

    fn image(&self, ctx: &egui::Context, i: ColorImage) -> Body {
        Body::Image(ctx.load_texture("vista-previa", i, TextureOptions::LINEAR))
    }

    fn page_note(&mut self) {
        self.facts = match &self.pdf {
            Some((_, n, all)) if *all > 1 => vec![(String::new(), trf("Página %1 de %2  ·  RePág/AvPág para pasar", &[&(n + 1).to_string(), &all.to_string()]))],
            _ => Vec::new(),
        };
    }

    /// PRV-35.
    fn contents(&mut self, tree: Tree) {
        let count = |n: usize, one: String, many: &str| if n == 1 { one } else { trf(many, &[&format::thousands(n as u64)]) };
        let mut parts = vec![
            count(tree.files, tr("1 archivo"), "%1 archivos"),
            count(tree.dirs, tr("1 carpeta"), "%1 carpetas"),
            trf("%1 sin comprimir", &[&format::size(tree.size, false)]),
        ];
        if tree.truncated {
            parts.push(trf("solo los primeros %1", &[&format::thousands(MEMBERS as u64)]));
        }
        if tree.encrypted {
            parts.push(tr("con contraseña"));
        }
        let text = format!("{}\n{}", parts.join(format::SEP), tr("Doble clic abre un archivo sin extraer el resto"));
        self.facts = vec![(String::new(), text)];
        self.body = Body::Archive(Contents { rows: tree.rows(), tree, by: Order::Name, down: false, sel: None });
    }

    /// Cómo va la canción, si se oye.
    fn playing(&self) -> Option<luna_platform::ClipNow> {
        self.clip.as_ref().map(|c| c.now()).filter(|n| !matches!(n.state, ClipState::Loading | ClipState::Failed))
    }

    #[cfg(test)]
    pub fn shows(&self) -> String {
        let facts: Vec<String> = self.facts.iter().map(|(l, v)| if l.is_empty() { v.clone() } else { format!("{l}: {v}") }).collect();
        let what = match &self.body {
            Body::Icon => "icono".into(),
            Body::Image(t) => format!("imagen {}×{}", t.resolution()[0], t.resolution()[1]),
            Body::Text(t) => format!("texto {:?}", t.lines()),
            Body::Markdown(d) => format!("markdown {:?}", d.text()),
            Body::Archive(c) => format!("comprimido {:?}", c.rows.iter().map(|(i, l)| format!("{}{}", "  ".repeat(*l), c.tree.node(*i).name)).collect::<Vec<_>>()),
        };
        format!("{}: {what} | {}", self.entry.display, facts.join(" · "))
    }

    #[cfg(test)]
    pub fn sound(&self) -> Option<luna_platform::ClipNow> {
        self.clip.as_ref().map(|c| c.now())
    }

    #[cfg(test)]
    pub fn is_reading(&self) -> bool {
        self.start.is_some() || self.reading.is_some() || self.member.is_some()
    }
}

impl LunaApp {
    /// Espacio: la del elemento actual, si está elegido, o la del primero de los elegidos.
    pub fn preview(&mut self, ctx: &egui::Context) {
        let p = self.pane();
        let sel = p.selection();
        let current = sel.iter().find(|e| p.current.as_deref() == Some(path_key(&e.path).as_str())).or(sel.first());
        let Some(e) = current.map(|e| (*e).clone()) else { return };
        if luna_core::remote::is_remote_path(&e.path) {
            // Se baja una copia y se enseña.
            if !e.is_dir {
                self.open_remote(vec![e.path], true);
            }
            return;
        }
        self.pane_mut().typed.clear();
        let w = self.preview_of(ctx, e, false);
        self.open_dialog(Dialog::Preview(Box::new(w)));
    }

    /// La de algo encontrado en el panel «Buscar»: las flechas pasan por los demás resultados.
    pub fn preview_found(&mut self, ctx: &egui::Context, path: PathBuf) {
        let mut w = self.preview_of(ctx, Entry::from_path(&path), false);
        w.found = true;
        self.open_dialog(Dialog::Preview(Box::new(w)));
    }

    fn preview_of(&self, ctx: &egui::Context, entry: Entry, hurried: bool) -> Preview {
        let mut about = vec![self.type_desc(&entry)];
        if !entry.is_dir {
            about.push(format::size(entry.size, self.s.size_iec));
        }
        if entry.mtime > 0 {
            about.push(trf("modificado %1", &[&format::date(entry.mtime, DateStyle::from_index(self.s.date_format))]));
        }
        let (room, k) = (size(ctx) - vec2(56.0, 130.0), ctx.pixels_per_point());
        let fit = ((room.x.max(64.0) * k) as u32, (room.y.max(64.0) * k) as u32);
        let mut w = Preview {
            about: about.join(format::SEP),
            body: Body::Icon,
            facts: Vec::new(),
            reading: None,
            since: Instant::now(),
            start: hurried.then(|| Instant::now() + SETTLE),
            hurried,
            pdf: None,
            clip: None,
            video: None,
            member: None,
            fit,
            found: false,
            entry,
        };
        if w.entry.online_only {
            // Mirarlo haría que se descargara (WIN32-11).
            w.facts = vec![(String::new(), tr("Solo está en la nube: al abrirlo se descarga."))];
            w.start = None;
        } else if !hurried {
            self.begin(&mut w);
        }
        w
    }

    /// Empieza a leerlo, y a oírlo si es una canción.
    fn begin(&self, w: &mut Preview) {
        w.start = None;
        let (e, fit) = (&w.entry, w.fit);
        let job = Job { path: e.path.clone(), is_dir: e.is_dir, size: e.size.max(0) as u64, mime: e.mime, fit, cache: self.kf.cache.clone() };
        w.reading = Some(Feed::new(&self.waker, move |t, say| read(&job, t, say)));
        w.clip = (self.s.preview_audio && e.mime.starts_with("audio/")).then(|| self.clip(e));
    }

    fn clip(&self, e: &Entry) -> AudioClip {
        // Las pruebas no hacen ruido.
        let volume = if cfg!(test) { 0.0 } else { 1.0 };
        AudioClip::new(&e.path, if e.mime == "audio/x-wav" { "audio/wav" } else { e.mime }, CLIP, volume, self.waker.clone())
    }

    /// El que va antes o después en la lista, que pasa a ser el elegido; nada en los extremos.
    /// Con varios elegidos se pasa de uno a otro sin perder la selección.
    fn neighbour(&mut self, key: &str, by: isize) -> Option<Entry> {
        let p = self.pane_mut();
        if p.selected.len() > 1 && p.selected.contains(key) {
            let chosen: Vec<Entry> = p.selection().into_iter().cloned().collect();
            let at = chosen.iter().position(|e| path_key(&e.path) == key)?;
            let next = chosen.into_iter().nth(at.checked_add_signed(by)?)?;
            p.current = Some(path_key(&next.path));
            p.scroll_to_current = true;
            return Some(next);
        }
        let main: Vec<&Entry> = p.visible.iter().map(|(i, _)| &p.entries[*i]).collect();
        let columns = p.columns.iter().map(|c| c.visible.iter().map(|i| &c.entries[*i]).collect());
        let next = std::iter::once(main).chain(columns).find_map(|list: Vec<&Entry>| {
            let at = list.iter().position(|e| path_key(&e.path) == key)?;
            list.get(at.checked_add_signed(by)?).map(|e| (*e).clone())
        })?;
        p.select_only(path_key(&next.path));
        p.scroll_to_current = true;
        Some(next)
    }

    /// Pinta la ventana; devuelve si sigue abierta.
    pub fn preview_dialog(&mut self, ctx: &egui::Context, w: &mut Preview, acts: &mut Vec<Action>) -> bool {
        let lk = self.look();
        w.collect(ctx);
        self.member_ready(w);
        let key = |k: Key| ctx.input(|i| i.modifiers.is_none() && i.key_pressed(k));
        // Dejarla pulsada no la abre y la cierra sin parar.
        let space = crate::frame::pressed_once(ctx, Key::Space);
        let by = if key(Key::ArrowLeft) || key(Key::ArrowUp) { -1 } else if key(Key::ArrowRight) || key(Key::ArrowDown) { 1 } else { 0 };
        if by != 0 {
            let next = if w.found {
                self.search.neighbour(&w.entry.path, by).map(|p| Entry::from_path(&p))
            } else {
                self.neighbour(&path_key(&w.entry.path), by)
            };
            if let Some(e) = next {
                let found = w.found;
                *w = self.preview_of(ctx, e, w.since.elapsed() < HURRY);
                w.found = found;
            }
        }
        if let Some(at) = w.start {
            match at.checked_duration_since(Instant::now()) {
                Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
                _ => self.begin(w),
            }
        }
        let paged = w.pdf.as_ref().is_some_and(|p| p.2 > 1);
        if paged {
            if key(Key::PageDown) {
                w.turn(1, &self.waker);
            } else if key(Key::PageUp) {
                w.turn(-1, &self.waker);
            }
        }
        if key(Key::P) {
            if w.video.is_some() {
                self.video_toggle(w);
            } else {
                self.play_pause(w);
            }
        }
        let mut close = space;
        if key(Key::Enter) {
            acts.push(Action::Open(vec![w.entry.path.clone()]));
            close = true;
        }
        let title = w.entry.display.clone();
        let shown = widgets::modal_fixed(ctx, "vista-previa", &lk, size(ctx), &title, |ui, r| {
            let (at, hit) = widgets::corner_button(ui, &lk, r, Id::unique("vista-cerrar"), Icon::Close, &tr("Cerrar"));
            crate::spots::mark("cerrar-vista", at);
            close |= hit;
            ui.interact(widgets::title_rect(ui, &lk, r), Id::unique("vista-nombre"), Sense::hover()).on_hover_text(w.entry.path.to_string_lossy());
            self.preview_inside(ui, &lk, w, r, if paged { Keys::None } else { Keys::Pages });
        });
        !close && !shown.esc
    }

    fn video_toggle(&self, w: &mut Preview) {
        let Some(video) = &mut w.video else { return };
        if video.work.as_ref().is_some_and(|job| job.playing) {
            video.work = None;
        } else {
            if video.duration > 0.0 && video.at >= video.duration - 0.1 {
                video.at = 0.0;
            }
            video.request(&self.waker, w.entry.path.clone(), w.fit, true);
        }
    }

    fn play_pause(&mut self, w: &mut Preview) {
        let Some(now) = w.playing() else { return };
        match now.state {
            ClipState::Finished => w.clip = Some(self.clip(&w.entry)),
            s => w.clip.iter().for_each(|c| c.pause(s == ClipState::Playing)),
        }
    }

    /// Lo que se ha sacado de un comprimido se abre, si aún se está mirando (PRV-37).
    fn member_ready(&mut self, w: &mut Preview) {
        let Some((name, load)) = &mut w.member else { return };
        let Some(res) = load.get() else { return };
        let text = match res {
            Ok(p) => match self.launch(p) {
                Ok(()) => trf("Abierto «%1» (copia temporal)", &[name]),
                Err(e) => trf("No se pudo abrir: %1", &[&e]),
            },
            Err(e) => trf("No se pudo extraer: %1", &[e]),
        };
        w.facts = vec![(String::new(), text)];
        w.member = None;
    }

    /// De abajo arriba: la ayuda, los datos y el reproductor; y lo que sobra, para el contenido.
    fn preview_inside(&mut self, ui: &mut Ui, lk: &Look, w: &mut Preview, r: Rect, keys: Keys) {
        let (now, p) = (w.playing(), ui.painter().clone());
        let about_h = (lk.size * 1.5).round();
        line(&p, pos2(r.left(), r.top() - 8.0 + about_h * 0.5), r.width(), &w.about, lk.font(0.95), lk.muted);
        let help = if now.is_some_and(|n| n.state != ClipState::Finished) {
            tr("P pausa  ·  ←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar")
        } else {
            tr("←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar")
        };
        let mut bottom = r.bottom();
        let mut centered = |text: &[(String, String)], k: f32| {
            let mut job = LayoutJob { halign: Align::Center, ..Default::default() };
            // Si es muy largo, hasta donde quepa.
            job.wrap.max_rows = ((r.height() * 0.4 / (lk.size * k * 1.4)) as usize).max(1);
            job.wrap.max_width = r.width();
            for (i, (label, value)) in text.iter().enumerate() {
                let dim = TextFormat::simple(lk.font(k), lk.muted);
                if i > 0 {
                    job.append(TIED, 0.0, dim.clone());
                }
                if label.is_empty() {
                    job.append(&tied(value), 0.0, dim);
                } else {
                    job.append(&tied(&format!("{label}: ")), 0.0, dim);
                    job.append(&tied(value), 0.0, TextFormat::simple(lk.font(k), lk.fg));
                }
            }
            let g = p.layout_job(job);
            bottom -= g.size().y;
            p.galley(pos2(r.center().x, bottom), g, lk.muted);
            bottom -= 10.0;
        };
        // En una ventana muy baja, la ayuda le deja su sitio a lo demás.
        if r.height() > lk.size * 16.0 {
            centered(&[(String::new(), help)], 0.85);
        }
        let slow = w.reading.is_some() && w.since.elapsed() > Duration::from_millis(600);
        if !w.facts.is_empty() {
            centered(&w.facts, 0.95);
        } else if slow && matches!(w.body, Body::Icon) {
            centered(&[(String::new(), tr("Cargando…"))], 0.95);
        }
        if let Some(n) = now {
            let h = (34.0 * lk.k()).round();
            if player(ui, lk, Rect::from_min_max(pos2(r.left(), bottom - h), pos2(r.right(), bottom)), n) {
                self.play_pause(w);
            }
            bottom -= h + 10.0;
        }
        if let Some(video) = &mut w.video {
            let h = (34.0 * lk.k()).round();
            let rect = Rect::from_min_max(pos2(r.left(), bottom - h), pos2(r.right(), bottom));
            let mut controls = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(Align::Center)));
            let playing = video.work.as_ref().is_some_and(|job| job.playing);
            let toggle = controls.button(if playing { tr("Pausar") } else { tr("Reproducir sin sonido") }).clicked();
            if video.duration > 0.0 {
                let mut at = video.seeking.unwrap_or(video.at);
                let response = controls.add(egui::Slider::new(&mut at, 0.0..=(video.duration - 0.04).max(0.0)).show_value(false).trailing_fill(true));
                if response.dragged() {
                    video.seeking = Some(at);
                } else if response.drag_stopped() || response.changed() {
                    video.seeking = None;
                    video.at = at;
                    video.request(&self.waker, w.entry.path.clone(), w.fit, playing);
                }
                controls.label(format!("{} / {}", clock(video.at), clock(video.duration)));
            }
            if toggle {
                self.video_toggle(w);
            }
            bottom -= h + 8.0;
        }
        let area = Rect::from_min_max(pos2(r.left(), r.top() + about_h), pos2(r.right(), bottom));
        crate::spots::mark("contenido", area);
        if area.height() < lk.size * 2.0 {
            return;
        }
        let id = |what: &str| Id::unique(("vista-previa", what, &w.entry.path));
        let mut open = None;
        match &mut w.body {
            Body::Icon => {
                // Lo que se lee enseguida no pasa por su icono: sería un parpadeo.
                let left = |ms: u64| Duration::from_millis(ms).saturating_sub(w.since.elapsed());
                if w.reading.is_some() && !w.entry.is_dir && !w.hurried && !left(150).is_zero() {
                    ui.ctx().request_repaint_after(left(150));
                } else {
                    self.draw_icon(ui, &w.entry, Rect::from_center_size(area.center(), Vec2::splat(ICON.min(area.height()))), false);
                }
                if w.reading.is_some() && !slow {
                    ui.ctx().request_repaint_after(left(620));
                }
            }
            Body::Image(t) => {
                let natural = t.resolution_vec2() / ui.ctx().pixels_per_point();
                let k = (area.width() / natural.x).min(area.height() / natural.y).min(1.0);
                let spot = Rect::from_center_size(area.center(), natural * k);
                ui.painter().image(t.id(), spot, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
            }
            Body::Text(t) => {
                widgets::list_frame(ui, lk, area);
                t.show(ui, lk, area, id("texto"), keys);
            }
            Body::Markdown(d) => {
                widgets::list_frame(ui, lk, area);
                d.show(ui, lk, area, id("markdown"), keys);
            }
            Body::Archive(c) => open = c.show(ui, lk, area, id("comprimido"), keys, &self.s),
        }
        if let Some(inner) = open {
            let name = inner.rsplit('/').next().unwrap_or_default().to_string();
            let (path, cache) = (w.entry.path.clone(), self.kf.cache.clone());
            w.facts = vec![(String::new(), trf("Extrayendo «%1»…", &[&name]))];
            w.member = Some((name, Load::new(&self.waker, move |t| archive::extract_member(&path, &inner, &cache, t))));
        }
    }
}

impl Preview {
    /// Pasa de página, sin salirse.
    fn turn(&mut self, by: i32, waker: &Waker) {
        let Some((pdf, n, all)) = &mut self.pdf else { return };
        let Some(to) = n.checked_add_signed(by).filter(|t| t < all) else { return };
        *n = to;
        // Con la tecla pulsada solo se lee la página en la que se para.
        let wait = if std::mem::replace(&mut self.since, Instant::now()).elapsed() < HURRY { SETTLE } else { Duration::ZERO };
        let (pdf, fit, pages) = (pdf.clone(), self.fit, *all);
        self.reading = Some(Feed::new(waker, move |t, say| {
            std::thread::sleep(wait);
            if !t.is_cancelled() {
                page(&pdf, to, fit, Some(pages), say);
            }
        }));
        self.page_note();
    }
}

/// El fragmento de la canción: el botón, por dónde va y qué trozo es. Devuelve si se ha pulsado.
fn player(ui: &mut Ui, lk: &Look, r: Rect, now: luna_platform::ClipNow) -> bool {
    let (icon, tip) = match now.state {
        ClipState::Playing => (Icon::Pause, tr("Pausa (P)")),
        ClipState::Paused => (Icon::Play, tr("Seguir (P)")),
        _ => (Icon::Again, tr("Escuchar otra vez (P)")),
    };
    if now.state == ClipState::Playing {
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
    let button = Rect::from_min_size(r.min, Vec2::splat(r.height()));
    crate::spots::mark("sonido", button);
    let hit = widgets::flat_button(ui, lk, button, Id::unique("vista-sonido"), icon, false).on_hover_text(tip).clicked();
    let (from, to) = (clock(now.start), clock(now.start + now.length));
    let text = trf("%1 · fragmento %2–%3", &[&clock(now.start + now.at), &from, &to]);
    // El sitio del texto no cambia con las cifras.
    let w = widgets::text_w(ui, &trf("%1 · fragmento %2–%3", &[&to, &from, &to]), lk.font(0.95)).ceil() + 4.0;
    ui.painter().text(pos2(r.right(), r.center().y), Align2::RIGHT_CENTER, text, lk.font(0.95), lk.muted);
    let bar = Rect::from_min_max(pos2(button.right() + 12.0, r.center().y - 2.0), pos2(r.right() - w - 14.0, r.center().y + 2.0));
    if bar.width() > 20.0 {
        let done = (now.at / now.length.max(0.01)).clamp(0.0, 1.0) as f32;
        let radius = lk.radius.min(2.0);
        ui.painter().rect_filled(bar, radius, lk.raised);
        ui.painter().rect_filled(bar.with_max_x(bar.left() + bar.width() * done), radius, lk.accent);
        ui.interact(bar.expand(6.0), Id::unique("vista-barra"), Sense::hover()).on_hover_text(trf("Fragmento de %1 a %2", &[&from, &to]));
    }
    hit
}

impl Contents {
    /// El árbol, con sus columnas. Devuelve el archivo que se quiere abrir.
    fn show(&mut self, ui: &mut Ui, lk: &Look, r: Rect, id: Id, keys: Keys, s: &luna_core::Settings) -> Option<String> {
        widgets::list_frame(ui, lk, r);
        let (head, body) = r.split_top_bottom_at_y(r.top() + (lk.size * 1.9).round());
        let wide = r.width() > 460.0 * lk.k();
        let (size_w, date_w) = ((lk.size * 7.5).round(), if wide { (lk.size * 11.0).round() } else { 0.0 });
        let x = [r.left(), r.right() - size_w - date_w, r.right() - date_w, r.right()];
        for (k, (label, by)) in [(tr("Nombre"), Order::Name), (tr("Tamaño"), Order::Size), (tr("Modificado"), Order::Date)].into_iter().enumerate().take(if wide { 3 } else { 2 }) {
            let spot = Rect::from_min_max(pos2(x[k], head.top()), pos2(x[k + 1], head.bottom()));
            if widgets::column(ui, lk, spot, id.with(("columna", k)), &label, (self.by == by).then_some(self.down), by == Order::Size) {
                (self.down, self.by) = (self.by == by && !self.down, by);
                self.tree.sort(self.by, self.down);
                self.rows = self.tree.rows();
            }
        }
        ui.painter().hline(head.x_range(), head.bottom(), egui::Stroke::new(1.0, lk.border));

        let (h, n, style) = (widgets::row_h(lk), self.rows.len(), DateStyle::from_index(s.date_format));
        let (mut open, mut toggle) = (None, None);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(id));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        egui::ScrollArea::vertical().id_salt("filas").auto_shrink([false, false]).show_viewport(&mut child, |ui, view| {
            ui.set_width(ui.available_width());
            ui.set_height(n as f32 * h);
            crate::textview::scroll_keys(ui, keys, h, view.height(), n as f32 * h);
            let top = ui.max_rect().top();
            let first = (view.top() / h).floor().max(0.0) as usize;
            for k in first..((view.bottom() / h).ceil().max(0.0) as usize).min(n) {
                let (i, level) = self.rows[k];
                let node = self.tree.node(i);
                let row = Rect::from_min_size(pos2(body.left(), top + k as f32 * h), vec2(body.width(), h));
                let resp = ui.interact(row, id.with(("fila", i)), Sense::click());
                widgets::row_back(ui, lk, row, self.sel == Some(i), resp.hovered());
                let (y, step) = (row.center().y, lk.size * 1.3);
                let left = row.left() + 10.0 + level as f32 * step;
                if node.is_dir {
                    let arrow = Rect::from_center_size(pos2(left + step * 0.5, y), Vec2::splat(step * 1.2));
                    lineicons::draw(ui.painter(), arrow.center(), lk.size * 0.8, if node.open { Icon::ChevronDown } else { Icon::ChevronRight }, lk.muted);
                    if ui.interact(arrow, id.with(("flecha", i)), Sense::click()).clicked() || resp.double_clicked() {
                        toggle = Some(i);
                    }
                } else if resp.double_clicked() {
                    open = Some(node.path.clone());
                }
                if resp.clicked() {
                    self.sel = Some(i);
                }
                let side = (lk.size * 1.35).round();
                let icon = Rect::from_center_size(pos2(left + step * 1.2 + side * 0.5, y), Vec2::splat(side));
                fileicons::draw_named(ui.painter(), icon, &node.name, node.is_dir, &lk.pal);
                let name_x = icon.right() + 8.0;
                let lock = if node.encrypted { side } else { 0.0 };
                let (w, cut) = line(ui.painter(), pos2(name_x, y), x[1] - name_x - 8.0 - lock, &node.name, lk.font(1.0), lk.fg);
                if node.encrypted {
                    let at = Rect::from_center_size(pos2(name_x + w + 6.0 + side * 0.4, y), Vec2::splat(side * 0.8));
                    fileicons::draw_named(ui.painter(), at, "x.lock", false, &lk.pal);
                }
                if node.size >= 0 {
                    ui.painter().text(pos2(x[2] - 14.0, y), Align2::RIGHT_CENTER, format::size(node.size, s.size_iec), lk.font(0.95), lk.muted);
                }
                if wide && node.mtime > 0 {
                    line(ui.painter(), pos2(x[2] + 12.0, y), date_w - 16.0, &format::date(node.mtime, style), lk.font(0.95), lk.muted);
                }
                if cut {
                    resp.on_hover_text(&node.name);
                }
            }
        });
        if let Some(i) = toggle {
            self.tree.toggle(i);
            self.rows = self.tree.rows();
        }
        open
    }
}
