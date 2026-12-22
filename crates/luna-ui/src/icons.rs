//! Iconos y miniaturas del sistema (WIN32-24) y primeras líneas de los textos (THB-30), en
//! segundo plano (THB-04…08).
//!
//! Se piden al pintar; la última petición se atiende primero; lo que lleva más de 2,5 s
//! sin pintarse se abandona sin marcarlo como fallido. Caché en memoria con tope.

use egui::{ColorImage, TextureHandle, TextureId, TextureOptions};
use luna_core::bg::{Cancel, Task, Waker};
use luna_core::mime::{class_of, is_texty, FileClass};
use luna_core::remote::is_remote_path;
use luna_core::{Entry, Settings};
use luna_integrations::{office, text, thumbs};
use luna_platform::ImageMode;
use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

enum Job {
    Icon(u32),
    /// De qué tipo es, a qué tamaño, y si está en el equipo (y no solo en la nube).
    Thumb(&'static str, u32, bool),
    Lines,
}

struct Req {
    key: String,
    path: PathBuf,
    job: Job,
}

enum Got {
    /// Ya nadie lo esperaba.
    Skipped,
    Picture(Option<ColorImage>),
    Lines(String),
}

#[derive(Default)]
struct Queue {
    /// Lo que se pide, en montones: los iconos, lo rápido, lo que puede tardar y lo de LibreOffice.
    jobs: [Vec<Req>; 4],
    /// Cuándo se pintó por última vez lo que aún no está.
    wanted: HashMap<String, (Instant, u64)>,
    /// Lo que se está haciendo: cómo pararlo y en qué fotograma se pintó por última vez.
    running: HashMap<String, (Cancel, u64)>,
    stop: bool,
}

impl Queue {
    /// Retira lo que sigue en cola y ya no se ve, y pide parar lo empezado: un vídeo o un
    /// documento que ya no se mira no sigue gastando. Lo que no sabe parar envía su resultado.
    fn discard_hidden(&mut self, frame: u64, pending: &mut HashSet<String>) {
        for pile in &mut self.jobs {
            pile.retain(|req| {
                if self.wanted.get(&req.key).is_some_and(|(_, last)| frame.saturating_sub(*last) <= 2) {
                    return true;
                }
                self.wanted.remove(&req.key);
                pending.remove(&req.key);
                false
            });
        }
        for (cancel, last) in self.running.values() {
            if frame.saturating_sub(*last) > 2 {
                cancel.cancel();
            }
        }
    }
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    cv: Condvar,
}

pub struct IconCache {
    shared: Arc<Shared>,
    rx: crossbeam_channel::Receiver<(String, Got)>,
    workers: Vec<JoinHandle<()>>,
    tex: HashMap<String, (Option<TextureHandle>, u64, usize)>,
    lines: HashMap<String, (Arc<str>, u64)>,
    pending: HashSet<String>,
    frame: u64,
    bytes: usize,
}

const MAX_BYTES: usize = 96 * 1024 * 1024;
/// Lo que se sube a la gráfica, como mucho, en un fotograma: que desplazarse no dé tirones.
const UPLOAD: usize = 8 * 1024 * 1024;
/// Las miniaturas que llegan seguidas se pintan juntas: cada fotograma cuesta batería.
pub const GATHER: Duration = Duration::from_millis(50);
const MAX_PICTURES: usize = 10_000;
/// De cuántos archivos se guardan las primeras líneas (THB-32).
const MAX_LINES: usize = 4000;

/// Textura y su tamaño en píxeles.
pub type Tex = (TextureId, egui::Vec2);

/// Lo que hace cada hilo: coger la última petición de los primeros `piles` montones.
fn work(sh: &Shared, piles: usize, done: impl Fn(String, Got) -> bool) {
    loop {
        let (req, fresh, task) = {
            let mut q = sh.queue.lock().unwrap();
            loop {
                if q.stop {
                    return;
                }
                if let Some(r) = q.jobs[..piles].iter_mut().find_map(Vec::pop) {
                    let seen = q.wanted.remove(&r.key);
                    let task = Task::default();
                    if let Some((_, frame)) = seen {
                        q.running.insert(r.key.clone(), (task.cancel.clone(), frame));
                    }
                    break (r, seen.is_some_and(|(t, _)| t.elapsed() < Duration::from_millis(2500)), task);
                }
                q = sh.cv.wait(q).unwrap();
            }
        };
        // Un archivo estropeado puede hacer fallar a quien lo lee: se queda sin nada, y se sigue.
        let nothing = || if matches!(req.job, Job::Lines) { Got::Lines(String::new()) } else { Got::Picture(None) };
        let got = if fresh { catch_unwind(AssertUnwindSafe(|| make(&req, &task))).unwrap_or_else(|_| nothing()) } else { Got::Skipped };
        sh.queue.lock().unwrap().running.remove(&req.key);
        let got = settled(got, task.is_cancelled());
        if !done(req.key, got) {
            return;
        }
    }
}

/// Parado a medias no es que no se pueda: se queda sin hacer.
fn settled(got: Got, stopped: bool) -> Got {
    if stopped && matches!(got, Got::Picture(None)) { Got::Skipped } else { got }
}

fn make(req: &Req, task: &Task) -> Got {
    let picture = |w: u32, h: u32, rgba: &[u8]| ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba);
    match req.job {
        Job::Icon(size) => Got::Picture(luna_platform::shell_image(&req.path, size, ImageMode::Icon, false).map(|i| picture(i.width, i.height, &i.pixels))),
        Job::Thumb(mime, size, local) => Got::Picture(thumbs::make(&req.path, mime, size, local, task).map(|i| picture(i.width(), i.height(), i.as_raw()))),
        Job::Lines => Got::Lines(text::first_lines(&req.path).join("\n")),
    }
}

impl IconCache {
    pub fn new(waker: Waker) -> IconCache {
        let shared = Arc::new(Shared::default());
        let (tx, rx) = crossbeam_channel::unbounded();
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).saturating_sub(1).clamp(2, 4);
        let workers = (0..n)
            .map(|i| {
                let (sh, tx, waker) = (shared.clone(), tx.clone(), waker.clone());
                // Uno no coge lo que puede tardar, para que lo demás siga saliendo.
                // Y LibreOffice va de uno en uno: con un hilo que lo espere sobra. Ese no baja su
                // prioridad, que la vista previa puede estar aguardando su turno.
                let office = i + 1 == n;
                let piles = if i == 0 { 2 } else if office { 4 } else { 3 };
                let run = move || {
                    if !office {
                        luna_platform::lower_thread_priority();
                    }
                    let _com = luna_platform::ComGuard::new();
                    work(&sh, piles, |key, got| {
                        let sent = tx.send((key, got)).is_ok();
                        waker();
                        sent
                    });
                };
                std::thread::Builder::new().name(format!("miniaturas-{i}")).spawn(run).expect("hilo de miniaturas")
            })
            .collect();
        IconCache { shared, rx, workers, tex: HashMap::new(), lines: HashMap::new(), pending: HashSet::new(), frame: 0, bytes: 0 }
    }

    /// Recoge lo terminado y crea las texturas. Una vez por fotograma.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        if !self.pending.is_empty() {
            self.shared.queue.lock().unwrap().discard_hidden(self.frame, &mut self.pending);
        }
        let mut uploaded = 0;
        while uploaded < UPLOAD {
            let Ok((key, got)) = self.rx.try_recv() else { break };
            self.pending.remove(&key);
            self.shared.queue.lock().unwrap().wanted.remove(&key);
            match got {
                Got::Skipped => {}
                Got::Picture(img) => {
                    let size = img.as_ref().map_or(0, |i| i.pixels().len() * 4);
                    let tex = img.map(|i| ctx.load_texture(&key, i, TextureOptions::LINEAR));
                    self.bytes += size;
                    uploaded += size;
                    self.tex.insert(key, (tex, self.frame, size));
                }
                Got::Lines(l) => {
                    self.lines.insert(key, (l.into(), self.frame));
                }
            }
        }
        if !self.rx.is_empty() {
            ctx.request_repaint();
        }
        // Lo que sobra se quita empezando por lo que hace más que no se pinta.
        let old = |ages: Vec<(&String, u64)>| -> Vec<String> {
            let mut v = ages;
            v.sort_by_key(|x| x.1);
            v.into_iter().filter(|(_, at)| at + 1 < self.frame).map(|(k, _)| k.clone()).collect()
        };
        if self.bytes > MAX_BYTES || self.tex.len() > MAX_PICTURES {
            for k in old(self.tex.iter().map(|(k, v)| (k, v.1)).collect()) {
                if self.bytes <= MAX_BYTES / 4 * 3 && self.tex.len() <= MAX_PICTURES / 4 * 3 {
                    break;
                }
                self.bytes -= self.tex.remove(&k).map_or(0, |t| t.2);
            }
        }
        if self.lines.len() > MAX_LINES {
            let extra = self.lines.len() - MAX_LINES / 4 * 3;
            for k in old(self.lines.iter().map(|(k, v)| (k, v.1)).collect()).into_iter().take(extra) {
                self.lines.remove(&k);
            }
        }
    }

    /// Lo que ya se tiene de `key`: nada si no está; `Some(None)` si no se pudo hacer.
    fn have(&mut self, key: &str) -> Option<Option<Tex>> {
        let t = self.tex.get_mut(key)?;
        t.1 = self.frame;
        Some(t.0.as_ref().map(|h| (h.id(), h.resolution_vec2())))
    }

    fn ask(&mut self, key: String, path: &Path, job: Job) {
        let mut q = self.shared.queue.lock().unwrap();
        if let Some((_, last)) = q.running.get_mut(&key) {
            *last = self.frame;
            return;
        }
        q.wanted.insert(key.clone(), (Instant::now(), self.frame));
        if self.pending.insert(key.clone()) {
            let pile = match job {
                Job::Icon(_) => 0,
                Job::Thumb(mime, ..) if thumbs::is_comic(mime) || thumbs::is_book(mime) || mime.starts_with("video/") => 2,
                Job::Thumb(mime, ..) if office::is_office(mime) => 3,
                _ => 1,
            };
            q.jobs[pile].push(Req { key, path: path.to_path_buf(), job });
            // Con uno basta, salvo lo lento: podría despertar justo al hilo que no lo coge.
            if pile >= 2 { self.shared.cv.notify_all() } else { self.shared.cv.notify_one() }
        }
    }

    /// Icono del tipo de `e` a `px` píxeles físicos.
    pub fn icon(&mut self, e: &Entry, px: f32) -> Option<Tex> {
        // De un servidor no hay nada que pedirle a Windows: se dibuja el de su tipo.
        if is_remote_path(&e.path) {
            return None;
        }
        let size = bucket(px);
        let lower = e.display.to_lowercase();
        let ext = lower.rsplit_once('.').map(|(_, x)| x.to_string()).unwrap_or_default();
        let per_path = e.is_dir && (e.readonly || e.system)
            || e.path.parent().is_none()
            || e.path.to_string_lossy().len() <= 3
            || matches!(ext.as_str(), "exe" | "lnk" | "ico" | "url" | "msc" | "cpl" | "scr" | "appref-ms" | "")
            || e.broken;
        let key = if per_path {
            format!("i|{}|{size}", e.path.to_string_lossy())
        } else if e.is_dir {
            format!("d|{size}")
        } else {
            format!("e|{ext}|{size}")
        };
        self.have(&key).unwrap_or_else(|| {
            self.ask(key, &e.path, Job::Icon(size));
            None
        })
    }

    /// Miniatura, si el tipo la tiene y los ajustes lo permiten (THB-01). Se guarda también por el
    /// tamaño: uno que aún se está escribiendo cambia sin que pase de segundo su fecha.
    pub fn thumbnail(&mut self, e: &Entry, px: f32, s: &Settings) -> Option<Tex> {
        if !wants_thumbnail(e, s) {
            return None;
        }
        const SIZES: [u32; 3] = [96, 256, 512];
        let size = SIZES.into_iter().find(|b| px <= *b as f32).unwrap_or(512);
        let key = |size: u32| format!("t|{}|{}|{}|{size}", e.path.to_string_lossy(), e.mtime, e.size);
        if let Some(t) = self.have(&key(size)) {
            return t;
        }
        self.ask(key(size), &e.path, Job::Thumb(e.mime, size, !e.online_only));
        // Mientras llega, la de otro tamaño, si está: al cambiar el zoom no parpadea.
        SIZES.into_iter().rev().filter(|b| *b != size).find_map(|b| self.have(&key(b)).flatten())
    }

    /// Las primeras líneas de un texto (THB-30); nada si no lo es, o si aún no se han leído.
    pub fn peek(&mut self, e: &Entry, s: &Settings) -> Option<Arc<str>> {
        if !s.thumbs_enabled || e.is_dir || e.broken || e.unreadable || e.online_only || e.size <= 0 || !is_texty(e.mime) || is_remote_path(&e.path) {
            return None;
        }
        let key = format!("l|{}|{}|{}", e.path.to_string_lossy(), e.mtime, e.size);
        if let Some((lines, at)) = self.lines.get_mut(&key) {
            *at = self.frame;
            return (!lines.is_empty()).then(|| lines.clone());
        }
        self.ask(key, &e.path, Job::Lines);
        None
    }

    /// Olvida las peticiones pendientes (al cambiar de carpeta).
    pub fn clear_queue(&mut self) {
        let mut q = self.shared.queue.lock().unwrap();
        q.wanted.clear();
        q.running.values().for_each(|(cancel, _)| cancel.cancel());
        for r in q.jobs.iter_mut().flat_map(|j| j.drain(..)) {
            self.pending.remove(&r.key);
        }
    }
}

impl Drop for IconCache {
    /// Al salir se vacía la cola y se espera a los hilos, pero no más de 5 s (THB-08): una
    /// miniatura que no acaba no impide cerrar Luna.
    fn drop(&mut self) {
        self.clear_queue();
        self.shared.queue.lock().unwrap().stop = true;
        self.shared.cv.notify_all();
        luna_core::bg::join_within(&mut self.workers, Duration::from_secs(5));
    }
}

fn bucket(px: f32) -> u32 {
    [16u32, 24, 32, 48, 64, 96, 128].into_iter().find(|b| px <= *b as f32).unwrap_or(256)
}

fn wants_thumbnail(e: &Entry, s: &Settings) -> bool {
    if !s.thumbs_enabled || e.is_dir || e.broken || e.unreadable || e.size <= 0 || is_remote_path(&e.path) {
        return false;
    }
    let fits = e.size <= s.thumbs_max_mb.max(1) * 1_048_576;
    match class_of(e.mime) {
        FileClass::Image => fits,
        FileClass::Video => s.thumbs_videos,
        FileClass::Music => s.thumbs_videos && matches!(e.mime, "audio/mpeg" | "audio/flac" | "audio/mp4" | "audio/x-m4a"),
        FileClass::Font => s.thumbs_books,
        _ if thumbs::is_comic(e.mime) || thumbs::is_book(e.mime) => s.thumbs_books,
        _ => s.thumbs_pdf && fits && (e.mime == "application/pdf" || office::is_office(e.mime)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pide hasta que llegue, como hace la vista al pintar.
    fn wait<T>(c: &mut IconCache, ctx: &egui::Context, mut ask: impl FnMut(&mut IconCache) -> Option<T>) -> Option<T> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            c.poll(ctx);
            if let Some(t) = ask(c) {
                return Some(t);
            }
            if c.pending.is_empty() {
                return None;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("no llega");
    }

    #[test]
    fn al_desplazar_se_descarta_solo_lo_que_sigue_en_cola_y_ya_no_se_ve() {
        let mut q = Queue::default();
        let mut pending = HashSet::from(["en curso".to_owned()]);
        for (name, frame) in [("oculto", 1), ("visible", 3)] {
            pending.insert(name.to_owned());
            q.wanted.insert(name.to_owned(), (Instant::now(), frame));
            q.jobs[1].push(Req { key: name.to_owned(), path: name.into(), job: Job::Lines });
        }
        q.discard_hidden(4, &mut pending);
        assert_eq!(q.jobs[1].len(), 1);
        assert_eq!(q.jobs[1][0].key, "visible");
        assert!(!q.wanted.contains_key("oculto"));
        assert_eq!(pending, HashSet::from(["visible".to_owned(), "en curso".to_owned()]));
        // De lo empezado se para solo lo que ya no se ve.
        let (gone, seen) = (Cancel::default(), Cancel::default());
        q.running = HashMap::from([("ido".to_owned(), (gone.clone(), 1)), ("a la vista".to_owned(), (seen.clone(), 3))]);
        q.discard_hidden(4, &mut pending);
        assert!(gone.is_cancelled() && !seen.is_cancelled());
    }

    /// Lo que se para al desplazarse no queda como imposible: al volver se pide otra vez.
    #[test]
    fn lo_parado_se_puede_volver_a_pedir() {
        assert!(matches!(settled(Got::Picture(None), true), Got::Skipped));
        assert!(matches!(settled(Got::Picture(None), false), Got::Picture(None)));
        // Si le dio tiempo a acabar, vale.
        assert!(matches!(settled(Got::Picture(Some(ColorImage::example())), true), Got::Picture(Some(_))));
    }

    #[test]
    fn se_pide_al_pintar() {
        let d = tempfile::tempdir().unwrap();
        let at = |name: &str, text: &str| {
            std::fs::write(d.path().join(name), text).unwrap();
            Entry::from_path(&d.path().join(name))
        };
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="200"><rect width="400" height="200" fill="#c80a0a"/></svg>"##;
        let (note, drawing, broken, empty) = (at("nota.txt", "\nhola\n\tqué tal\n"), at("dibujo.svg", svg), at("mala.png", "no es una imagen"), at("vacío.txt", ""));
        let (ctx, mut s) = (egui::Context::default(), Settings::default());
        let mut c = IconCache::new(Arc::new(|| {}));
        assert_eq!(wait(&mut c, &ctx, |c| c.peek(&note, &s)).as_deref(), Some("hola\n    qué tal"));
        let (_, size) = wait(&mut c, &ctx, |c| c.thumbnail(&drawing, 200.0, &s)).expect("miniatura");
        assert!(size.x >= 200.0 && (size.x / size.y - 2.0).abs() < 0.05, "{size:?}");
        // Más grande: mientras se hace, vale la que había.
        assert!(c.thumbnail(&drawing, 400.0, &s).is_some_and(|t| t.1 == size) && !c.pending.is_empty());
        // Lo que no se puede hacer no se vuelve a pedir.
        assert!(wait(&mut c, &ctx, |c| c.thumbnail(&broken, 96.0, &s)).is_none());
        assert!(c.thumbnail(&broken, 96.0, &s).is_none() && c.pending.is_empty());
        // Ni lo que no toca: un vacío, una imagen como texto o todo, si se ha quitado.
        assert!(c.peek(&empty, &s).is_none() && c.peek(&drawing, &s).is_none() && c.thumbnail(&note, 96.0, &s).is_none() && c.pending.is_empty());
        s.thumbs_enabled = false;
        assert!(c.peek(&note, &s).is_none() && c.thumbnail(&drawing, 200.0, &s).is_none());
        // Al cambiar el archivo, se lee otra vez, aunque sea en el mismo segundo.
        s.thumbs_enabled = true;
        let changed = at("nota.txt", "adiós");
        assert_eq!(wait(&mut c, &ctx, |c| c.peek(&changed, &s)).as_deref(), Some("adiós"));
        assert!(c.shared.queue.lock().unwrap().wanted.is_empty());
    }

    /// Segundos de procesador que lleva gastados el proceso (con los programas que ya han acabado).
    #[cfg(target_os = "linux")]
    fn cpu() -> f64 {
        let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
        let fields: Vec<f64> = stat.rsplit_once(')').unwrap().1.split_whitespace().skip(11).take(4).map(|x| x.parse().unwrap()).collect();
        fields.iter().sum::<f64>() / 100.0
    }

    /// Una carpeta de fotos con Luna entera: cuántas veces se pinta y cuánto procesador cuesta
    /// que salgan todas sus miniaturas, sin caché en disco y con ella. A mano.
    #[test]
    #[ignore = "medición manual"]
    #[cfg(target_os = "linux")]
    fn rendimiento_carpeta_de_fotos() {
        use crate::keys_tests::Win;
        const VSYNC: Duration = Duration::from_micros(16_667);
        let mut w = Win::new(&[]);
        let photo = image::RgbImage::from_fn(3000, 2000, |x, y| image::Rgb([((x * 7) ^ (y * 3)) as u8, (x / 9) as u8, (y / 5) as u8]));
        photo.save(w.path("0.jpg")).unwrap();
        for i in 1..120 {
            std::fs::copy(w.path("0.jpg"), w.path(&format!("{i}.jpg"))).unwrap();
        }
        w.size = egui::vec2(1900.0, 2600.0);
        w.app.s.icon_zoom = 1;
        let (tx, rx) = crossbeam_channel::unbounded();
        w.ctx.set_request_repaint_callback(move |info| {
            let _ = tx.send(Instant::now() + info.delay.min(Duration::from_secs(1)));
        });
        for pass in ["sin caché", "con caché"] {
            // Como en la aplicación: lo que llega junto se pinta junto.
            let ctx = w.ctx.clone();
            w.app.icons = IconCache::new(Arc::new(move || ctx.request_repaint_after(GATHER)));
            w.app.refresh_all();
            w.until("el listado", |a| !a.pane().loading && a.pane().visible.len() == 120);
            let (start, before, mut frames, mut last) = (Instant::now(), cpu(), 0, Instant::now());
            w.send(vec![]);
            while w.app.icons.tex.values().filter(|t| t.0.is_some()).count() < 120 {
                assert!(start.elapsed() < Duration::from_secs(120), "{} de 120", w.app.icons.tex.len());
                // El siguiente fotograma: cuando se pide, y no antes de que la pantalla refresque.
                let mut due = rx.recv_timeout(Duration::from_secs(20)).unwrap();
                while let Ok(at) = rx.recv_deadline(due.max(last + VSYNC)) {
                    due = due.min(at);
                }
                last = Instant::now();
                w.send(vec![]);
                frames += 1;
            }
            println!("{pass}: {:.0} ms, {frames} fotogramas, {:.2} s de procesador", start.elapsed().as_secs_f64() * 1000.0, cpu() - before);
        }
    }

    /// De las primeras líneas se guardan las de los últimos; lo que se está pintando no se quita.
    #[test]
    fn se_olvida_lo_mas_viejo() {
        let ctx = egui::Context::default();
        let mut c = IconCache::new(Arc::new(|| {}));
        c.frame = 10;
        for i in 0..MAX_LINES as u64 + 100 {
            c.lines.insert(format!("{i}"), ("a".into(), if i < 2000 { 1 } else { 10 }));
        }
        c.poll(&ctx);
        assert_eq!(c.lines.len(), MAX_LINES / 4 * 3);
        assert!(c.lines.contains_key("4050") && c.lines.keys().filter(|k| k.parse::<u64>().unwrap() < 2000).count() == 900);
    }
}
