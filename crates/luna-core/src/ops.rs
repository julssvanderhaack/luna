//! Trabajos con archivos (OPS-01…47): copiar, mover, enlazar, eliminar, papelera,
//! restaurar, a rutas exactas (deshacer y rehacer), renombrar y crear.
//!
//! Cada trabajo corre en su propio hilo (OPS-02) y habla con la interfaz por un canal:
//! pregunta los conflictos (el hilo espera la respuesta) y avisa al terminar.
//! El progreso se lee de un estado compartido.

use crate::bg::{Cancel, TransferFile, Waker};
use crate::i18n::{tr, trf};
use crate::names::unique_name;
use crate::places::{is_inside, same_path};
use crossbeam_channel::{bounded, Sender};
use luna_platform::{io_error_text, CopyError};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq)]
pub enum JobKind {
    Copy(PathBuf),
    Move(PathBuf),
    Link(PathBuf),
    Delete,
    Trash,
    /// Restaurar desde la papelera: las fuentes son las rutas reales en `$Recycle.Bin`.
    RestoreRecycled,
    /// Restaurar por ruta original (deshacer «papelera»).
    RestoreOriginal,
    EmptyTrash,
    /// Eliminar definitivamente elementos de la papelera (rutas reales).
    DeleteRecycled,
    /// Un destino completo por origen (OPS-11).
    CopyExact(Vec<PathBuf>),
    MoveExact(Vec<PathBuf>),
    /// Renombrar cada origen a su destino (deshacer/rehacer de renombrar).
    Rename(Vec<PathBuf>),
    /// Quitar enlaces (deshacer «crear enlace»): solo si siguen siendo enlaces.
    Unlink,
    /// Crear vacíos (rehacer «crear»): `true` = carpeta.
    Create(Vec<bool>),
}

#[derive(Debug, Clone)]
pub struct JobSpec {
    pub kind: JobKind,
    pub sources: Vec<PathBuf>,
    /// OPS-24: reemplazar sin preguntar.
    pub replace_all: bool,
    /// Lo lanza deshacer/rehacer: no se registra (UND-03).
    pub from_undo: bool,
}

impl JobSpec {
    pub fn new(kind: JobKind, sources: Vec<PathBuf>) -> JobSpec {
        JobSpec { kind, sources, replace_all: false, from_undo: false }
    }
}

/// Progreso compartido (OPS-03, OPS-06).
#[derive(Debug, Clone, Default)]
pub struct Progress {
    pub title: String,
    pub files_total: u64,
    pub files_done: u64,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub counting: bool,
    pub transfer: Option<Arc<TransferFile>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Replace,
    Skip,
    KeepBoth,
    Cancel,
}

/// Pregunta de conflicto (OPS-23). El trabajo espera la respuesta.
#[derive(Debug)]
pub struct ConflictQuestion {
    pub job: u64,
    pub name: String,
    pub new_size: i64,
    pub new_mtime: i64,
    pub new_is_dir: bool,
    pub old_size: i64,
    pub old_mtime: i64,
    pub old_is_dir: bool,
    pub reply: Sender<(Answer, bool)>,
}

#[derive(Debug, Clone)]
pub struct JobResult {
    pub id: u64,
    pub spec: JobSpec,
    pub errors: Vec<String>,
    /// Pares `origen → destino real` de lo terminado del todo (OPS-03).
    pub pairs: Vec<(PathBuf, PathBuf)>,
    pub cancelled: bool,
    /// Las posiciones en `spec.sources` de lo que no se ha podido por falta de permisos (L20).
    pub denied: Vec<usize>,
    /// Cuántos de `errors` son por eso.
    pub denied_errors: usize,
}

#[derive(Debug)]
pub enum JobEvent {
    Conflict(ConflictQuestion),
    Finished(JobResult),
}

/// Lo que la interfaz guarda de un trabajo en marcha.
#[derive(Clone)]
pub struct JobHandle {
    pub id: u64,
    pub cancel: Cancel,
    pub progress: Arc<Mutex<Progress>>,
    pub started: Instant,
    /// Ventana que lo lanzó: solo ella pregunta (FALLO-30).
    pub owner: u64,
}

fn quoted(p: &Path) -> String {
    format!("«{}»", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned()))
}

/// Título de la lista de trabajos (OPS-04).
pub fn title(spec: &JobSpec) -> String {
    let what = if spec.sources.len() == 1 {
        quoted(&spec.sources[0])
    } else {
        trf("%1 elementos", &[&spec.sources.len().to_string()])
    };
    match &spec.kind {
        JobKind::Copy(_) | JobKind::CopyExact(_) => trf("Copiando %1", &[&what]),
        JobKind::Move(_) | JobKind::MoveExact(_) => trf("Moviendo %1", &[&what]),
        JobKind::Link(_) => trf("Enlazando %1", &[&what]),
        JobKind::Delete | JobKind::DeleteRecycled | JobKind::Unlink => trf("Eliminando %1", &[&what]),
        JobKind::Trash => trf("Moviendo a la papelera %1", &[&what]),
        JobKind::EmptyTrash => tr("Vaciando la papelera"),
        JobKind::RestoreRecycled | JobKind::RestoreOriginal => trf("Restaurando %1", &[&what]),
        JobKind::Rename(_) => trf("Renombrando %1", &[&what]),
        JobKind::Create(_) => trf("Creando %1", &[&what]),
    }
}

/// Lanza un trabajo en su propio hilo.
pub fn start(spec: JobSpec, owner: u64, events: Sender<JobEvent>, waker: Waker) -> JobHandle {
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let transfer = spec.sources.first().and_then(|src| {
        let destination = match &spec.kind {
            JobKind::Copy(dir) | JobKind::Move(dir) => dir.join(src.file_name()?),
            JobKind::CopyExact(paths) | JobKind::MoveExact(paths) => paths.first()?.clone(),
            _ => return None,
        };
        let moving = matches!(spec.kind, JobKind::Move(_) | JobKind::MoveExact(_));
        Some(Arc::new(TransferFile { source: src.clone(), destination, moving }))
    });
    let handle = JobHandle {
        id,
        cancel: Cancel::default(),
        progress: Arc::new(Mutex::new(Progress { title: title(&spec), counting: true, transfer, ..Default::default() })),
        started: Instant::now(),
        owner,
    };
    let h = handle.clone();
    std::thread::Builder::new()
        .name(format!("trabajo-{id}"))
        .spawn(move || {
            let _com = luna_platform::ComGuard::new();
            let mut job = Job::new(id, h.cancel.clone(), h.progress.clone(), events.clone(), waker.clone());
            job.sticky = spec.replace_all.then_some(Answer::Replace);
            job.run(&spec);
            let cancelled = job.cancel.is_cancelled();
            if cancelled && !job.errors.iter().any(|e| e == &tr("Cancelado.")) {
                job.errors.push(tr("Cancelado."));
            }
            let _ = events.send(JobEvent::Finished(JobResult { id, spec, errors: job.errors, pairs: job.pairs, cancelled, denied: job.denied, denied_errors: job.denied_errors }));
            waker();
        })
        .expect("no se pudo crear el hilo del trabajo");
    handle
}

/// Ejecuta un trabajo en el hilo actual, respondiendo a los conflictos con `answer`
/// (para pruebas y para usos sin interfaz).
pub fn run_blocking(spec: JobSpec, answer: Answer) -> JobResult {
    let (tx, rx) = crossbeam_channel::unbounded();
    let waker: Waker = Arc::new(|| {});
    let h = start(spec, 0, tx, waker);
    let _ = h;
    loop {
        match rx.recv().expect("el trabajo terminó sin avisar") {
            JobEvent::Conflict(q) => {
                let _ = q.reply.send((answer, false));
            }
            JobEvent::Finished(r) => return r,
        }
    }
}

struct Job {
    id: u64,
    cancel: Cancel,
    progress: Arc<Mutex<Progress>>,
    events: Sender<JobEvent>,
    waker: Waker,
    errors: Vec<String>,
    pairs: Vec<(PathBuf, PathBuf)>,
    sticky: Option<Answer>,
    last_report: u64,
    move_counts: Vec<(u64, u64)>,
    denied: Vec<usize>,
    denied_errors: usize,
    /// Por cuál de los pedidos va.
    current: usize,
    /// Los originales por borrar: los de lo que se ha movido copiándolo y las carpetas ya vacías.
    copied: Vec<Copied>,
    /// Cuándo se borraron los últimos, las carpetas en las que se ha quedado alguno y cuántos de
    /// `denied_errors` son de ellos.
    settled: Instant,
    stuck: HashSet<PathBuf>,
    denied_late: usize,
}

/// Cada cuánto se borran los originales al mover a otro disco.
const SETTLE: Duration = Duration::from_secs(10);

struct Copied {
    from: PathBuf,
    /// La copia, que tiene que estar en el disco antes de borrar el original. Una carpeta que ya
    /// estaba allí no es copia de nada.
    to: Option<PathBuf>,
    what: Original,
    /// Cuál de los pedidos es, o cuál lo contiene.
    of: usize,
}

enum Original {
    /// Un archivo: lo que medía y su fecha antes de copiarlo.
    File(u64, Option<SystemTime>),
    /// Una carpeta. Lo de dentro va aparte.
    Folder,
    /// Un enlace, o una carpeta con todo lo de dentro.
    Whole,
}

impl Original {
    fn of(meta: &std::fs::Metadata) -> Original {
        if meta.is_file() { Original::File(meta.len(), meta.modified().ok()) } else { Original::Whole }
    }
}

enum Resolution {
    /// Escribir en este destino (que no existe).
    Write(PathBuf),
    /// Fusionar carpeta con carpeta.
    Merge(PathBuf),
    /// Reemplazar el destino existente al final (FALLO-01).
    Replace(PathBuf),
    Skip,
    Cancel,
}

/// Resultado de copiar un elemento: si quedó completo y qué se creó (FALLO-04).
struct Outcome {
    complete: bool,
    created: Vec<(PathBuf, PathBuf)>,
}

fn mtime_of(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn is_real_dir(m: &std::fs::Metadata) -> bool {
    m.is_dir() && !m.file_type().is_symlink() && !luna_platform::attrs(m).reparse
}

/// ¿`dest` es `src` o está dentro? Se compara la identidad real (FALLO-02), no solo el texto.
fn dest_inside_source(src: &Path, dest_dir: &Path) -> bool {
    if is_inside(dest_dir, src) {
        return true;
    }
    let Some(sid) = luna_platform::file_id(src, false) else { return false };
    let mut cur = Some(dest_dir);
    while let Some(c) = cur {
        if luna_platform::file_id(c, true) == Some(sid) {
            return true;
        }
        cur = c.parent();
    }
    false
}

fn same_object(a: &Path, b: &Path) -> bool {
    match (luna_platform::file_id(a, true), luna_platform::file_id(b, true)) {
        (Some(x), Some(y)) => x == y,
        _ => same_path(a, b),
    }
}

/// Nombre temporal libre junto a `dest`.
fn temp_beside(dest: &Path) -> PathBuf {
    let dir = dest.parent().unwrap_or(Path::new("."));
    let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    for i in 0u32.. {
        let cand = dir.join(format!(".luna-tmp-{}-{i}-{name}", std::process::id()));
        if std::fs::symlink_metadata(&cand).is_err() {
            return cand;
        }
    }
    unreachable!()
}

// read_dir también puede fallar después de devolver algunas entradas.
fn children_of(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::read_dir(dir)?.map(|entry| entry.map(|e| e.path())).collect()
}

/// Borra un árbol sin seguir enlaces; quita el atributo de solo lectura si estorba. Lo que no se
/// deja no impide seguir con el resto (OPS-30): va a `failed`, con su motivo. `on_file` recibe si cada
/// cosa se ha ido y dice si se sigue. Devuelve si `p` se ha ido entero.
fn remove_all(p: &Path, on_file: &mut dyn FnMut(bool) -> bool, failed: &mut Vec<(PathBuf, std::io::Error)>) -> bool {
    let removed = match std::fs::symlink_metadata(p) {
        Ok(meta) => {
            if luna_platform::attrs(&meta).readonly {
                let _ = luna_platform::set_attrs(p, false, luna_platform::attrs(&meta).hidden);
            }
            if is_real_dir(&meta) {
                let children = children_of(p);
                match children {
                    Ok(children) => {
                        let mut whole = true;
                        for c in children {
                            let gone = remove_all(&c, on_file, failed);
                            whole &= gone;
                            if !on_file(gone) {
                                return false;
                            }
                        }
                        if !whole {
                            // Lo que queda dentro ya ha dicho por qué.
                            return false;
                        }
                        std::fs::remove_dir(p)
                    }
                    Err(e) => Err(e),
                }
            } else if meta.is_dir() {
                // Enlace o unión a carpeta: se quita el enlace, no lo de dentro.
                std::fs::remove_dir(p)
            } else {
                std::fs::remove_file(p)
            }
        }
        Err(e) => Err(e),
    };
    match removed {
        Ok(()) => true,
        // Ya no estaba.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            failed.push((p.to_path_buf(), e));
            false
        }
    }
}

/// Lo mismo cuando basta con saber si ha ido bien; si no, el primer motivo.
pub fn remove_tree(p: &Path) -> std::io::Result<()> {
    let mut failed = Vec::new();
    if remove_all(p, &mut |_| true, &mut failed) {
        return Ok(());
    }
    Err(failed.into_iter().next().map(|f| f.1).unwrap_or_else(|| std::io::ErrorKind::Other.into()))
}

/// Cuántas cosas hay que borrar para que se vaya `p`: archivos, enlaces y carpetas.
fn entries(p: &Path, cancel: &Cancel) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(p) else { return 0 };
    let mut n = 1;
    if is_real_dir(&meta) {
        if let Ok(rd) = std::fs::read_dir(p) {
            for c in rd.flatten() {
                if cancel.is_cancelled() {
                    break;
                }
                n += entries(&c.path(), cancel);
            }
        }
    }
    n
}

/// Recuento previo (OPS-05): archivos (no carpetas) y bytes, sin seguir enlaces.
fn count(p: &Path, cancel: &Cancel) -> (u64, u64) {
    let Ok(meta) = std::fs::symlink_metadata(p) else { return (0, 0) };
    if is_real_dir(&meta) {
        let mut f = 0;
        let mut b = 0;
        if let Ok(rd) = std::fs::read_dir(p) {
            for c in rd.flatten() {
                if cancel.is_cancelled() {
                    break;
                }
                let (cf, cb) = count(&c.path(), cancel);
                f += cf;
                b += cb;
            }
        }
        (f, b)
    } else if meta.file_type().is_symlink() {
        (1, 0)
    } else {
        (1, meta.len())
    }
}

impl Job {
    fn new(id: u64, cancel: Cancel, progress: Arc<Mutex<Progress>>, events: Sender<JobEvent>, waker: Waker) -> Job {
        Job {
            id,
            cancel,
            progress,
            events,
            waker,
            errors: Vec::new(),
            pairs: Vec::new(),
            sticky: None,
            last_report: 0,
            move_counts: Vec::new(),
            denied: Vec::new(),
            denied_errors: 0,
            current: 0,
            copied: Vec::new(),
            settled: Instant::now(),
            stuck: HashSet::new(),
            denied_late: 0,
        }
    }

    fn report(&mut self, force: bool) {
        let done = self.progress.lock().map(|p| p.bytes_done).unwrap_or(0);
        if force || done.saturating_sub(self.last_report) > 4 * 1_048_576 {
            self.last_report = done;
            (self.waker)();
        }
    }

    /// El origen que no se puede ni mirar: porque ya no está, o porque no dejan.
    fn unreachable(&mut self, src: &Path, e: &std::io::Error) {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            self.failed(e, trf("No se pudo leer «%1»: %2", &[&src.to_string_lossy(), &io_error_text(e)]));
        } else {
            self.errors.push(trf("«%1» ya no existe.", &[&src.to_string_lossy()]));
        }
    }

    /// Apunta un error; si es por falta de permisos, se cuenta aparte.
    fn failed(&mut self, e: &std::io::Error, text: String) {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            self.denied_errors += 1;
        }
        self.errors.push(text);
    }

    /// Si desde `before` ha faltado permiso, es en lo que hay en la posición `i`.
    fn mark(&mut self, i: usize, before: usize) {
        if self.denied_errors > before && !self.denied.contains(&i) {
            self.denied.push(i);
        }
    }

    fn tracked(&mut self, i: usize, work: impl FnOnce(&mut Self)) {
        self.current = i;
        let (before, late) = (self.denied_errors, self.denied_late);
        work(self);
        // Lo que no se ha podido borrar mientras tanto es de los de antes, y ya está apuntado.
        self.mark(i, before + self.denied_late - late);
    }

    fn add_files(&mut self, n: u64) {
        if let Ok(mut p) = self.progress.lock() {
            p.files_done += n;
        }
        self.report(true);
    }

    fn run(&mut self, spec: &JobSpec) {
        // Un disco (o un recurso de red) no es un elemento de ninguna carpeta: ni se mueve, ni
        // se borra, ni se copia entero.
        if let Some(root) = spec.sources.iter().find(|s| s.file_name().is_none()) {
            self.errors.push(trf("«%1» es un disco entero: no se puede mover, copiar ni eliminar.", &[&root.to_string_lossy()]));
            return;
        }
        // Recuento previo.
        let counts = matches!(spec.kind, JobKind::Copy(_) | JobKind::Delete | JobKind::CopyExact(_));
        let (mut files, mut bytes) = (0u64, 0u64);
        if counts {
            for s in &spec.sources {
                let (f, b) = count(s, &self.cancel);
                files += f;
                bytes += b;
            }
        } else {
            files = spec.sources.len() as u64;
        }
        if let Ok(mut p) = self.progress.lock() {
            p.files_total = files;
            p.bytes_total = bytes;
            p.counting = false;
        }
        (self.waker)();

        match &spec.kind {
            JobKind::Copy(dir) => self.transfer_to_dir(&spec.sources, dir, false),
            JobKind::Move(dir) => self.transfer_to_dir(&spec.sources, dir, true),
            JobKind::CopyExact(dsts) => self.transfer_exact(&spec.sources, dsts, false),
            JobKind::MoveExact(dsts) => self.transfer_exact(&spec.sources, dsts, true),
            JobKind::Link(dir) => self.link(&spec.sources, dir),
            JobKind::Delete => self.delete(&spec.sources),
            JobKind::Trash => self.trash(&spec.sources),
            JobKind::RestoreRecycled => self.restore_recycled(&spec.sources),
            JobKind::RestoreOriginal => self.restore_original(&spec.sources),
            JobKind::EmptyTrash => {
                let items: Vec<PathBuf> = luna_platform::recycle_bin_items().into_iter().map(|i| i.real_path).collect();
                self.empty_trash(&items);
                luna_platform::recycle_bin_changed();
            }
            JobKind::DeleteRecycled => {
                for s in &spec.sources {
                    if self.cancel.is_cancelled() {
                        break;
                    }
                    if let Err(e) = luna_platform::delete_recycled(s) {
                        self.errors.push(trf("No se pudo eliminar «%1»: %2", &[&s.to_string_lossy(), &io_error_text(&e)]));
                    }
                    self.add_files(1);
                }
            }
            JobKind::Rename(dsts) => self.rename_list(&spec.sources, dsts),
            JobKind::Unlink => self.unlink(&spec.sources),
            JobKind::Create(dirs) => self.create(&spec.sources, dirs),
        }
    }

    // ----- conflictos -----------------------------------------------------

    fn ask(&mut self, src: &Path, src_meta: &std::fs::Metadata, dest: &Path, dest_meta: &std::fs::Metadata) -> Answer {
        if let Some(a) = self.sticky {
            return a;
        }
        let (tx, rx) = bounded(1);
        let q = ConflictQuestion {
            job: self.id,
            name: dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            new_size: if src_meta.is_dir() { -1 } else { src_meta.len() as i64 },
            new_mtime: mtime_of(src_meta),
            new_is_dir: src_meta.is_dir(),
            old_size: if dest_meta.is_dir() { -1 } else { dest_meta.len() as i64 },
            old_mtime: mtime_of(dest_meta),
            old_is_dir: dest_meta.is_dir(),
            reply: tx,
        };
        if self.events.send(JobEvent::Conflict(q)).is_err() {
            return Answer::Cancel;
        }
        (self.waker)();
        let _ = src;
        loop {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok((a, all)) => {
                    if all {
                        self.sticky = Some(a);
                    }
                    return a;
                }
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                    if self.cancel.is_cancelled() {
                        return Answer::Cancel;
                    }
                }
                Err(_) => return Answer::Cancel,
            }
        }
    }

    /// OPS-20: decide qué hacer con `dest`.
    fn resolve(&mut self, src: &Path, src_meta: &std::fs::Metadata, dest: &Path) -> Resolution {
        let Ok(dmeta) = std::fs::symlink_metadata(dest) else { return Resolution::Write(dest.to_path_buf()) };
        // Carpeta sobre carpeta real: se fusiona sin preguntar.
        if is_real_dir(src_meta) && is_real_dir(&dmeta) {
            if same_object(src, dest) {
                self.errors.push(trf("No se puede copiar «%1» dentro de sí misma.", &[&src.to_string_lossy()]));
                return Resolution::Skip;
            }
            return Resolution::Merge(dest.to_path_buf());
        }
        // Cambiar solo mayúsculas al mover en la misma carpeta (WIN32-05).
        if same_object(src, dest) && !same_path(src, dest) {
            return Resolution::Write(dest.to_path_buf());
        }
        match self.ask(src, src_meta, dest, &dmeta) {
            Answer::Replace => {
                // FALLO-02 y FALLO-03: nunca reemplazar el propio origen ni lo que lo contiene.
                if same_object(src, dest) || is_inside(src, dest) {
                    self.errors.push(trf("No se puede reemplazar «%1» por sí mismo.", &[&dest.to_string_lossy()]));
                    return Resolution::Skip;
                }
                Resolution::Replace(dest.to_path_buf())
            }
            Answer::Skip => Resolution::Skip,
            Answer::KeepBoth => {
                let dir = dest.parent().unwrap_or(Path::new("."));
                let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                Resolution::Write(dir.join(unique_name(dir, &name)))
            }
            Answer::Cancel => {
                self.cancel.cancel();
                Resolution::Cancel
            }
        }
    }

    // ----- copiar y mover ---------------------------------------------------

    fn transfer_to_dir(&mut self, sources: &[PathBuf], dir: &Path, is_move: bool) {
        for (i, src) in sources.iter().enumerate() {
            if self.cancel.is_cancelled() {
                break;
            }
            let Some(name) = src.file_name() else { continue };
            let mut dest = dir.join(name);
            let same_dir = src.parent().map(|p| same_object(p, dir)).unwrap_or(false);
            if same_dir {
                if is_move {
                    continue;
                }
                dest = dir.join(unique_name(dir, &name.to_string_lossy()));
            }
            if dest_inside_source(src, dir) {
                self.errors.push(trf("No se puede copiar «%1» dentro de sí misma.", &[&src.to_string_lossy()]));
                continue;
            }
            self.tracked(i, |job| job.transfer_one(&sources[i..], &dest, is_move));
        }
        self.remove_originals();
    }

    fn transfer_exact(&mut self, sources: &[PathBuf], dsts: &[PathBuf], is_move: bool) {
        for (i, (src, dest)) in sources.iter().zip(dsts).enumerate() {
            if self.cancel.is_cancelled() {
                break;
            }
            if dest.as_os_str().is_empty() || same_path(src, dest) {
                continue;
            }
            if let Some(parent) = dest.parent() {
                if dest_inside_source(src, parent) {
                    self.errors.push(trf("No se puede copiar «%1» dentro de sí misma.", &[&src.to_string_lossy()]));
                    continue;
                }
                let _ = std::fs::create_dir_all(parent);
            }
            self.tracked(i, |job| job.transfer_one(&sources[i..], dest, is_move));
        }
        self.remove_originals();
    }

    /// Apunta un original que hay que borrar, y su copia si la tiene.
    fn moved(&mut self, from: &Path, to: Option<&Path>, what: Original) {
        self.copied.push(Copied { from: from.to_path_buf(), to: to.map(Path::to_path_buf), what, of: self.current });
        if self.settled.elapsed() > SETTLE {
            self.remove_originals();
        }
    }

    /// Borra los originales de lo que se ha movido copiándolo. Antes espera a que las copias estén en
    /// el disco: recién escritas pueden estar solo en memoria, y un USB se quita en cualquier momento.
    fn remove_originals(&mut self) {
        let mut copied = std::mem::take(&mut self.copied);
        if let Err(e) = luna_platform::settle(copied.iter().filter_map(|c| c.to.as_deref())) {
            self.stuck.extend(copied.drain(..).filter_map(|c| c.from.parent().map(Path::to_path_buf)));
            self.errors.push(trf("No se ha podido guardar en el disco lo copiado: %1. Los originales siguen en su sitio.", &[&io_error_text(&e)]));
        }
        let start = self.denied_errors;
        for c in copied {
            let before = self.denied_errors;
            let gone = match c.what {
                // Queda algo dentro, y ya se ha dicho por qué.
                Original::Folder if self.stuck.contains(&c.from) => false,
                Original::Folder => match std::fs::remove_dir(&c.from) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        self.failed(&e, trf("No se pudo eliminar «%1»: %2", &[&c.from.to_string_lossy(), &io_error_text(&e)]));
                        false
                    }
                    _ => true,
                },
                // Alguien ha seguido escribiendo en él: eso no está en la copia.
                Original::File(len, modified) if std::fs::symlink_metadata(&c.from).is_ok_and(|m| m.len() != len || m.modified().ok() != modified) => {
                    self.errors.push(trf("«%1» ha cambiado mientras se movía: sigue también donde estaba.", &[&c.from.to_string_lossy()]));
                    false
                }
                _ => self.remove(&c.from, &mut |_| true),
            };
            if !gone {
                self.stuck.extend(c.from.parent().map(Path::to_path_buf));
            }
            self.mark(c.of, before);
        }
        self.denied_late += self.denied_errors - start;
        self.settled = Instant::now();
    }

    // Al primer movimiento que necesita copiar, contar también los orígenes que
    // faltan. Así la barra no vuelve al 0 % al empezar cada archivo del lote.
    fn count_move(&mut self, remaining: &[PathBuf]) {
        if !self.move_counts.is_empty() {
            return;
        }
        if let Ok(mut p) = self.progress.lock() {
            p.counting = true;
        }
        self.move_counts = remaining.iter().rev().map(|s| count(s, &self.cancel)).collect();
        if let Ok(mut p) = self.progress.lock() {
            p.files_total = p.files_done + self.move_counts.iter().map(|c| c.0).sum::<u64>();
            p.bytes_total = self.move_counts.iter().map(|c| c.1).sum();
            p.counting = false;
        }
        (self.waker)();
    }

    // Los saltos y renombrados instantáneos no deben producir picos de velocidad.
    fn no_copy(&mut self, (files, bytes): (u64, u64)) {
        if let Ok(mut p) = self.progress.lock() {
            p.bytes_total = p.bytes_total.saturating_sub(bytes).max(p.bytes_done);
        }
        self.add_files(files);
    }

    fn transfer_one(&mut self, remaining: &[PathBuf], dest: &Path, is_move: bool) {
        let src = remaining[0].as_path();
        let planned = self.move_counts.get(remaining.len() - 1).copied().unwrap_or((1, 0));
        let smeta = match std::fs::symlink_metadata(src) {
            Ok(m) => m,
            Err(e) => return self.unreachable(src, &e),
        };
        let res = self.resolve(src, &smeta, dest);
        match res {
            Resolution::Skip | Resolution::Cancel => {
                self.no_copy(if is_move { planned } else { count(src, &self.cancel) });
            }
            Resolution::Write(d) => {
                if is_move {
                    match luna_platform::rename_noreplace(src, &d) {
                        Ok(()) => {
                            self.no_copy(planned);
                            self.pairs.push((src.to_path_buf(), d));
                            return;
                        }
                        Err(e) if luna_platform::is_cross_device(&e) || luna_platform::is_exists_error(&e) => {}
                        Err(e) => {
                            self.failed(&e, trf("No se pudo mover «%1»: %2", &[&src.to_string_lossy(), &io_error_text(&e)]));
                            return;
                        }
                    }
                }
                if is_move { self.count_move(remaining); }
                let out = self.copy_tree(src, &d, is_move, None);
                self.pairs.extend(out.created);
            }
            Resolution::Merge(d) => {
                if is_move { self.count_move(remaining); }
                let out = self.copy_tree(src, &d, is_move, None);
                self.pairs.extend(out.created);
            }
            Resolution::Replace(d) => {
                if self.replace(remaining, &smeta, &d, &d, is_move) {
                    self.pairs.push((src.to_path_buf(), d));
                }
            }
        }
    }

    /// Pone el primero de `remaining` en el sitio de `dest`: lo trae aparte y los cambia al final
    /// (FALLO-01). Lo que se mueve por el mismo disco no se copia. `shown` es donde acabará, por si
    /// `dest` también es provisional. Devuelve si está hecho; si no, todo sigue como estaba.
    fn replace(&mut self, remaining: &[PathBuf], meta: &std::fs::Metadata, dest: &Path, shown: &Path, is_move: bool) -> bool {
        let src = remaining[0].as_path();
        let tmp = temp_beside(dest);
        let renamed = is_move && luna_platform::rename_noreplace(src, &tmp).is_ok();
        if is_move && !renamed {
            self.count_move(remaining);
        }
        let whole = renamed || self.copy_tree(src, &tmp, false, Some(shown)).complete;
        let put = (whole && !self.cancel.is_cancelled()).then(|| self.swap_in(&tmp, dest));
        if !matches!(put, Some(Ok(()))) {
            if renamed {
                let _ = luna_platform::rename_noreplace(&tmp, src);
            } else {
                let _ = remove_tree(&tmp);
            }
            if let Some(Err(e)) = put {
                self.failed(&e, trf("No se pudo escribir «%1»: %2", &[&dest.to_string_lossy(), &io_error_text(&e)]));
            }
            return false;
        }
        if renamed {
            // Mientras no se cuente lo de dentro, cada pedido es uno.
            self.no_copy(if self.move_counts.is_empty() { (1, 0) } else { count(dest, &self.cancel) });
        } else if is_move {
            self.moved(src, Some(dest), Original::of(meta));
        }
        true
    }

    /// Pone `tmp` en el sitio de `dest`. Si algo falla, `dest` sigue intacto.
    fn swap_in(&mut self, tmp: &Path, dest: &Path) -> std::io::Result<()> {
        let tmeta = std::fs::symlink_metadata(tmp)?;
        let dmeta = std::fs::symlink_metadata(dest)?;
        if !tmeta.is_dir() && !dmeta.is_dir() {
            if luna_platform::attrs(&dmeta).readonly {
                let _ = luna_platform::set_attrs(dest, false, luna_platform::attrs(&dmeta).hidden);
            }
            return luna_platform::rename_replace(tmp, dest);
        }
        let backup = temp_beside(dest);
        luna_platform::rename_noreplace(dest, &backup)?;
        if let Err(e) = luna_platform::rename_noreplace(tmp, dest) {
            let _ = luna_platform::rename_noreplace(&backup, dest);
            return Err(e);
        }
        let _ = remove_tree(&backup);
        Ok(())
    }

    /// Copia recursiva (OPS-12…18). Al mover, apunta los originales para borrarlos después.
    fn copy_tree(&mut self, src: &Path, dest: &Path, is_move: bool, final_path: Option<&Path>) -> Outcome {
        let fail = Outcome { complete: false, created: Vec::new() };
        if self.cancel.is_cancelled() {
            return fail;
        }
        let meta = match std::fs::symlink_metadata(src) {
            Ok(m) => m,
            Err(e) => {
                self.unreachable(src, &e);
                return fail;
            }
        };
        if meta.file_type().is_symlink() || (meta.is_dir() && !is_real_dir(&meta)) {
            // OPS-14: los enlaces se copian como enlaces, con el destino literal.
            let r = std::fs::read_link(src).and_then(|t| luna_platform::symlink(&t, dest, meta.is_dir()));
            if let Err(e) = r {
                self.failed(&e, trf("No se pudo copiar el enlace «%1»: %2", &[&src.to_string_lossy(), &io_error_text(&e)]));
                return fail;
            }
            self.add_files(1);
            if is_move {
                self.moved(src, Some(dest), Original::Whole);
            }
            return Outcome { complete: true, created: vec![(src.to_path_buf(), dest.to_path_buf())] };
        }
        if meta.is_dir() {
            let children = match children_of(src) {
                Ok(children) => children,
                Err(e) => {
                    self.failed(&e, trf("No se pudo leer «%1»: %2", &[&src.to_string_lossy(), &io_error_text(&e)]));
                    return fail;
                }
            };
            let existed = std::fs::symlink_metadata(dest).is_ok();
            if !existed {
                if let Err(e) = std::fs::create_dir(dest) {
                    self.failed(&e, trf("No se pudo crear «%1»: %2", &[&dest.to_string_lossy(), &io_error_text(&e)]));
                    return fail;
                }
            }
            let mut complete = true;
            let mut created = Vec::new();
            for child in children {
                if self.cancel.is_cancelled() {
                    complete = false;
                    break;
                }
                let name = child.file_name().unwrap_or_default().to_owned();
                let cdest = dest.join(&name);
                let shown = final_path.map(|dir| dir.join(&name));
                let cmeta = match std::fs::symlink_metadata(&child) {
                    Ok(meta) => meta,
                    Err(e) => {
                        self.failed(&e, trf("No se pudo leer «%1»: %2", &[&child.to_string_lossy(), &io_error_text(&e)]));
                        complete = false;
                        continue;
                    }
                };
                match self.resolve(&child, &cmeta, &cdest) {
                    // Al fusionar carpetas del mismo disco no hay nada que copiar.
                    Resolution::Write(d) if is_move && luna_platform::rename_noreplace(&child, &d).is_ok() => {
                        self.no_copy(count(&d, &self.cancel));
                        created.push((child, d));
                    }
                    Resolution::Write(d) | Resolution::Merge(d) => {
                        let o = self.copy_tree(&child, &d, is_move, shown.as_deref());
                        complete &= o.complete;
                        created.extend(o.created);
                    }
                    Resolution::Replace(d) => {
                        if self.replace(std::slice::from_ref(&child), &cmeta, &d, shown.as_deref().unwrap_or(&d), is_move) {
                            created.push((child, d));
                        } else {
                            complete = false;
                        }
                    }
                    Resolution::Skip | Resolution::Cancel => {
                        complete = false;
                        self.no_copy(count(&child, &self.cancel));
                    }
                }
            }
            if !existed {
                let _ = luna_platform::copy_dir_metadata(src, dest);
            }
            // OPS-13: al mover, la carpeta solo se borra si se movió entera.
            if is_move && complete {
                self.moved(src, (!existed).then_some(dest), Original::Folder);
            }
            // En una fusión o una copia parcial, deshacer solo lo que se terminó.
            if complete && !existed {
                created = vec![(src.to_path_buf(), dest.to_path_buf())];
            }
            return Outcome { complete, created };
        }
        // Archivo normal.
        let progress = self.progress.clone();
        let cancel = self.cancel.clone();
        let waker = self.waker.clone();
        let base = progress.lock().map(|mut p| {
            if let Some(file) = &p.transfer {
                let destination = final_path.unwrap_or(dest);
                if file.source != src || file.destination != destination {
                    p.transfer = Some(Arc::new(TransferFile {
                        source: src.to_path_buf(), destination: destination.to_path_buf(), moving: file.moving,
                    }));
                }
            }
            p.bytes_done
        }).unwrap_or(0);
        let mut last_tick = base;
        let r = luna_platform::copy_file(src, dest, &mut |done, _total| {
            if let Ok(mut p) = progress.lock() {
                p.bytes_done = base + done;
            }
            if base + done - last_tick > 4 * 1_048_576 {
                last_tick = base + done;
                waker();
            }
            !cancel.is_cancelled()
        });
        match r {
            Ok(()) => {
                if let Ok(mut p) = self.progress.lock() {
                    p.bytes_done = base + meta.len();
                }
                self.add_files(1);
                if is_move {
                    self.moved(src, Some(dest), Original::of(&meta));
                }
                Outcome { complete: true, created: vec![(src.to_path_buf(), dest.to_path_buf())] }
            }
            Err(CopyError::Cancelled) => {
                let _ = std::fs::remove_file(dest);
                fail
            }
            Err(CopyError::Exists) => {
                self.errors.push(trf("Ya existe «%1».", &[&dest.to_string_lossy()]));
                fail
            }
            Err(CopyError::Io(e)) => {
                let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.failed(&e, trf("Error copiando «%1»: %2", &[&name, &io_error_text(&e)]));
                fail
            }
        }
    }

    // ----- eliminar, enlazar, papelera ---------------------------------------

    fn delete(&mut self, sources: &[PathBuf]) {
        let (progress, cancel, waker) = (self.progress.clone(), self.cancel.clone(), self.waker.clone());
        let mut n = 0u64;
        let mut on_file = |_| {
            n += 1;
            if let Ok(mut p) = progress.lock() {
                p.files_done += 1;
            }
            if n % 50 == 0 {
                waker();
            }
            !cancel.is_cancelled()
        };
        for (i, s) in sources.iter().enumerate() {
            if self.cancel.is_cancelled() {
                break;
            }
            let before = self.denied_errors;
            if self.remove(s, &mut on_file) {
                self.pairs.push((s.clone(), PathBuf::new()));
            }
            self.mark(i, before);
            self.add_files(1);
        }
    }

    /// Elimina `p` con todo lo de dentro y apunta lo que no se haya dejado. Devuelve si se ha ido
    /// entero.
    fn remove(&mut self, p: &Path, on_file: &mut dyn FnMut(bool) -> bool) -> bool {
        let mut failed = Vec::new();
        let whole = remove_all(p, on_file, &mut failed);
        for (p, e) in &failed {
            self.failed(e, trf("No se pudo eliminar «%1»: %2", &[&p.to_string_lossy(), &io_error_text(e)]));
        }
        whole
    }

    fn link(&mut self, sources: &[PathBuf], dir: &Path) {
        for s in sources {
            if self.cancel.is_cancelled() {
                break;
            }
            let name = s.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let link = dir.join(unique_name(dir, &name));
            let is_dir = s.is_dir();
            match luna_platform::symlink(s, &link, is_dir) {
                Ok(()) => self.pairs.push((s.clone(), link)),
                Err(_) => {
                    // WIN32-10: sin privilegio para enlaces, un acceso directo.
                    let lnk = dir.join(unique_name(dir, &format!("{name}.lnk")));
                    match luna_platform::create_shortcut(s, &lnk) {
                        Ok(()) => self.pairs.push((s.clone(), lnk)),
                        Err(e) => self.errors.push(trf("No se pudo crear el enlace a «%1»: %2", &[&s.to_string_lossy(), &io_error_text(&e)])),
                    }
                }
            }
            self.add_files(1);
        }
    }

    /// Borra uno a uno lo que hay en la papelera (L15): se puede parar entre un archivo y
    /// otro, y lo contado es lo que de verdad se ha ido. `items`: sus rutas reales.
    fn empty_trash(&mut self, items: &[PathBuf]) {
        if let Ok(mut p) = self.progress.lock() {
            p.counting = true;
        }
        let total = items.iter().map(|s| entries(s, &self.cancel)).sum();
        if let Ok(mut p) = self.progress.lock() {
            (p.files_total, p.files_done, p.counting) = (total, 0, false);
        }
        (self.waker)();
        let (progress, cancel, waker) = (self.progress.clone(), self.cancel.clone(), self.waker.clone());
        let mut n = 0u64;
        let mut on_file = |gone: bool| {
            if gone {
                n += 1;
                if let Ok(mut p) = progress.lock() {
                    p.files_done += 1;
                }
                if n % 50 == 0 {
                    waker();
                }
            }
            !cancel.is_cancelled()
        };
        for s in items {
            if self.cancel.is_cancelled() {
                break;
            }
            // A medias (parado, o algo que no se deja) sigue en la papelera, con su `$I`.
            let gone = self.remove(s, &mut on_file);
            if gone {
                luna_platform::forget_recycled(s);
            }
            self.add_files(u64::from(gone));
        }
    }

    fn trash(&mut self, sources: &[PathBuf]) {
        for (i, s) in sources.iter().enumerate() {
            if self.cancel.is_cancelled() {
                break;
            }
            match luna_platform::recycle(std::slice::from_ref(s)).pop() {
                Some(Ok(())) => self.pairs.push((s.clone(), s.clone())),
                Some(Err(e)) => {
                    let before = self.denied_errors;
                    if luna_platform::delete_denied(s) {
                        self.denied_errors += 1;
                    }
                    self.errors.push(trf("No se pudo mover a la papelera «%1»: %2", &[&s.to_string_lossy(), &e]));
                    self.mark(i, before);
                }
                None => {}
            }
            self.add_files(1);
        }
    }

    fn restore_to(&mut self, real: &Path, original: &Path) {
        let dir = original.parent().unwrap_or(Path::new("."));
        let name = original.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let _ = std::fs::create_dir_all(dir);
        let dest = dir.join(unique_name(dir, &name));
        match luna_platform::restore_recycled(real, &dest) {
            Ok(()) => self.pairs.push((original.to_path_buf(), dest)),
            Err(e) if luna_platform::is_cross_device(&e) => {
                let out = self.copy_tree(real, &dest, false, None);
                if out.complete {
                    let _ = luna_platform::delete_recycled(real);
                    self.pairs.push((original.to_path_buf(), dest));
                }
            }
            Err(e) => self.errors.push(trf("No se pudo restaurar «%1»: %2", &[&name, &io_error_text(&e)])),
        }
    }

    fn restore_recycled(&mut self, sources: &[PathBuf]) {
        let items = luna_platform::recycle_bin_items();
        for s in sources {
            if self.cancel.is_cancelled() {
                break;
            }
            match items.iter().find(|i| same_path(&i.real_path, s)) {
                Some(i) => self.restore_to(&i.real_path, &i.original),
                None => self.errors.push(trf("No se sabe de dónde vino «%1».", &[&s.to_string_lossy()])),
            }
            self.add_files(1);
        }
    }

    fn restore_original(&mut self, sources: &[PathBuf]) {
        for s in sources {
            if self.cancel.is_cancelled() {
                break;
            }
            match luna_platform::find_recycled(s) {
                Some(i) => self.restore_to(&i.real_path, s),
                None => self.errors.push(trf("«%1» ya no está en la papelera.", &[&s.to_string_lossy()])),
            }
            self.add_files(1);
        }
    }

    fn rename_list(&mut self, sources: &[PathBuf], dsts: &[PathBuf]) {
        // Por nombres temporales, para que los intercambios funcionen (REN-02).
        let mut staged: Vec<(usize, PathBuf, PathBuf, PathBuf)> = Vec::new();
        for (i, (s, d)) in sources.iter().zip(dsts).enumerate() {
            if same_path(s, d) && s == d {
                continue;
            }
            let tmp = temp_beside(s);
            match luna_platform::rename_noreplace(s, &tmp) {
                Ok(()) => staged.push((i, s.clone(), tmp, d.clone())),
                Err(e) => {
                    let before = self.denied_errors;
                    self.failed(&e, trf("No se pudo renombrar «%1»: %2", &[&s.to_string_lossy(), &io_error_text(&e)]));
                    self.mark(i, before);
                }
            }
        }
        for (i, s, tmp, d) in staged {
            let before = self.denied_errors;
            match luna_platform::rename_noreplace(&tmp, &d) {
                Ok(()) => self.pairs.push((s, d)),
                Err(e) => {
                    let _ = luna_platform::rename_noreplace(&tmp, &s);
                    if luna_platform::is_exists_error(&e) {
                        self.errors.push(trf("Ya existe «%1».", &[&d.to_string_lossy()]));
                    } else {
                        self.failed(&e, trf("No se pudo renombrar «%1»: %2", &[&s.to_string_lossy(), &io_error_text(&e)]));
                    }
                }
            }
            self.mark(i, before);
            self.add_files(1);
        }
    }

    fn unlink(&mut self, links: &[PathBuf]) {
        for l in links {
            let is_link = std::fs::symlink_metadata(l).map(|m| m.file_type().is_symlink()).unwrap_or(false)
                || l.extension().map(|e| e.eq_ignore_ascii_case("lnk")).unwrap_or(false);
            if !is_link {
                continue;
            }
            match remove_tree(l) {
                Ok(()) => self.pairs.push((PathBuf::new(), l.clone())),
                Err(e) => self.errors.push(trf("No se pudo quitar el enlace «%1»: %2", &[&l.to_string_lossy(), &io_error_text(&e)])),
            }
        }
    }

    fn create(&mut self, paths: &[PathBuf], dirs: &[bool]) {
        for (i, (p, is_dir)) in paths.iter().zip(dirs).enumerate() {
            let r = if *is_dir {
                std::fs::create_dir(p)
            } else {
                std::fs::OpenOptions::new().write(true).create_new(true).open(p).map(|_| ())
            };
            match r {
                Ok(()) => self.pairs.push((PathBuf::new(), p.clone())),
                Err(e) => {
                    let before = self.denied_errors;
                    self.failed(&e, trf("No se pudo crear «%1».", &[&p.to_string_lossy()]));
                    self.mark(i, before);
                }
            }
        }
    }
}

/// Crea una carpeta o un archivo vacío con nombre libre (OPS-33). Devuelve la ruta.
pub fn create_new(dir: &Path, folder: bool) -> Result<PathBuf, String> {
    let base = if folder { tr("Nueva carpeta") } else { tr("Archivo nuevo.txt") };
    let p = dir.join(unique_name(dir, &base));
    let r = if folder {
        std::fs::create_dir(&p)
    } else {
        std::fs::OpenOptions::new().write(true).create_new(true).open(&p).map(|_| ())
    };
    r.map(|_| p).map_err(|_| {
        if folder {
            tr("No se pudo crear la carpeta (¿sin permisos?).")
        } else {
            tr("No se pudo crear el archivo (¿sin permisos?).")
        }
    })
}

/// Renombrar uno en el sitio (OPS-34, MOD-51). Devuelve la ruta nueva.
pub fn rename_one(path: &Path, new_name: &str) -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    let t = new_name.trim();
    #[cfg(not(windows))]
    let t = new_name;
    let old = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if t.is_empty() || t == old {
        return Ok(None);
    }
    crate::names::validate(t).map_err(|e| e.message())?;
    let dest = path.with_file_name(t);
    // Cambiar solo mayúsculas es el mismo archivo (WIN32-05).
    let case_only = cfg!(windows) && t.to_lowercase() == old.to_lowercase();
    if !case_only && std::fs::symlink_metadata(&dest).is_ok() {
        return Err(trf("Ya existe «%1».", &[t]));
    }
    match luna_platform::rename_noreplace(path, &dest) {
        Ok(()) => Ok(Some(dest)),
        Err(e) if luna_platform::is_exists_error(&e) => Err(trf("Ya existe «%1».", &[t])),
        Err(e) => Err(trf("No se pudo renombrar: %1", &[&io_error_text(&e)])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(p: &Path, s: &str) {
        std::fs::write(p, s).unwrap();
    }
    fn r(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    /// L15: el vaciado va cosa a cosa, cuenta lo que se ha ido y se puede parar. Con una
    /// papelera de mentira: la de verdad no se toca.
    #[test]
    #[cfg(windows)]
    fn vaciar_cuenta_lo_borrado_y_se_puede_parar() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let (folder, file) = (d.path().join("$RA"), d.path().join("$RB.txt"));
        let fill = || {
            std::fs::create_dir_all(folder.join("dentro")).unwrap();
            for i in 0..60 {
                w(&folder.join("dentro").join(format!("{i}.txt")), "x");
            }
            for name in ["$IA", "$IB.txt"] {
                w(&d.path().join(name), "de dónde vino");
            }
            w(&file, "x");
        };
        let job = |cancel: Cancel, waker: Waker| Job::new(1, cancel, Default::default(), crossbeam_channel::unbounded().0, waker);
        let items = [folder.clone(), file.clone()];
        let done = |j: &Job| j.progress.lock().map(|p| (p.files_done, p.files_total)).unwrap();

        // Entero: se va todo, con sus `$I`. Son 60, las dos carpetas y el otro archivo.
        fill();
        let mut whole = job(Cancel::default(), std::sync::Arc::new(|| {}));
        whole.empty_trash(&items);
        assert_eq!(done(&whole), (63, 63));
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);

        // Parado a media carpeta (al segundo aviso, que llega a las 50): lo demás se queda,
        // con su `$I`, y lo contado es lo que falta de menos.
        fill();
        let cancel = Cancel::default();
        let (stop, calls) = (cancel.clone(), std::sync::atomic::AtomicU32::new(0));
        let mut half = job(cancel, std::sync::Arc::new(move || {
            if calls.fetch_add(1, Ordering::SeqCst) == 1 {
                stop.cancel();
            }
        }));
        half.empty_trash(&items);
        assert_eq!(done(&half), (50, 63));
        assert_eq!(std::fs::read_dir(folder.join("dentro")).unwrap().count(), 10);
        assert!(d.path().join("$IA").exists() && file.exists() && d.path().join("$IB.txt").exists());
        assert!(half.errors.is_empty(), "{:?}", half.errors);
    }

    #[test]
    fn ops_10_copia_en_la_misma_carpeta_duplica() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        w(&d.path().join("a.txt"), "x");
        let res = run_blocking(JobSpec::new(JobKind::Copy(d.path().into()), vec![d.path().join("a.txt")]), Answer::Cancel);
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        assert_eq!(r(&d.path().join("a (copia).txt")), "x");
    }

    #[cfg(unix)]
    #[test]
    fn fusion_conserva_permisos_del_destino() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("datos");
        let dst = d.path().join("destino/datos");
        for (dir, mode) in [(&src, 0o755), (&dst, 0o700)] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        w(&src.join("nuevo"), "contenido");
        let result = run_blocking(JobSpec::new(JobKind::Copy(d.path().join("destino")), vec![src]), Answer::Skip);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(dst.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(r(&dst.join("nuevo")), "contenido");
    }

    #[cfg(unix)]
    #[test]
    fn copia_parcial_registra_solo_lo_copiado() {
        use crate::undo::{Direction, UndoStep};
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        let dst = d.path().join("dst");
        std::fs::create_dir(&src).unwrap();
        std::fs::create_dir(&dst).unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(src.join("socket")).unwrap();
        w(&src.join("ok"), "bien");
        let result = run_blocking(JobSpec::new(JobKind::Copy(dst.clone()), vec![src.clone()]), Answer::Skip);
        assert_eq!(result.errors.len(), 1);
        let step = UndoStep::from_job(&result).unwrap();
        assert_eq!(step.job(Direction::Undo).sources, vec![dst.join("src/ok")]);
        assert_eq!(step.job(Direction::Redo).sources, vec![src.join("ok")]);
        assert_eq!(r(&dst.join("src/ok")), "bien");
    }

    #[cfg(unix)]
    #[test]
    fn mover_no_reemplaza_si_no_puede_leer_un_hijo() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("datos");
        let dst = d.path().join("destino/datos");
        let folder = src.join("privado");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        w(&folder.join("secreto"), "nuevo");
        w(&dst.join("privado"), "viejo");
        // Se puede enumerar el directorio, pero no consultar sus hijos.
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o400)).unwrap();
        let restricted = folder.join("secreto").symlink_metadata().is_err();
        let result = restricted.then(|| run_blocking(JobSpec::new(JobKind::Move(d.path().join("destino")), vec![src]), Answer::Replace));
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
        let Some(result) = result else { return }; // root puede atravesarlo.
        assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
        assert!(result.pairs.is_empty());
        assert_eq!(r(&folder.join("secreto")), "nuevo");
        assert_eq!(r(&dst.join("privado")), "viejo");
        assert_eq!(std::fs::read_dir(dst).unwrap().count(), 1);
    }

    #[test]
    #[ignore = "medición manual de rendimiento"]
    fn rendimiento_mover_carpeta() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        let dst = d.path().join("dst");
        std::fs::create_dir(&src).unwrap();
        std::fs::create_dir(&dst).unwrap();
        for i in 0..20_000 {
            std::fs::File::create(src.join(i.to_string())).unwrap();
        }
        for _ in 0..4 {
            let start = Instant::now();
            let result = run_blocking(JobSpec::new(JobKind::Move(dst.clone()), vec![src.clone()]), Answer::Skip);
            let elapsed = start.elapsed();
            assert!(result.errors.is_empty(), "{:?}", result.errors);
            let start = Instant::now();
            std::fs::rename(dst.join("src"), &src).unwrap();
            println!("20.000 archivos: Luna {elapsed:?}, rename {:?}", start.elapsed());
        }
    }

    /// Un trabajo sin su hilo, para mirarlo por dentro.
    fn job(sticky: Answer) -> Job {
        let mut job = Job::new(1, Cancel::default(), Default::default(), crossbeam_channel::unbounded().0, Arc::new(|| {}));
        job.sticky = Some(sticky);
        // Que no le toque borrar originales a medias, por lenta que vaya la máquina.
        job.settled += Duration::from_secs(3600);
        job
    }

    /// Si tarda más es que se ha quedado colgado. No es lo que tiene que tardar: en un disco ocupado,
    /// hasta borrar un archivo puede llevar unos segundos.
    const HUNG: Duration = Duration::from_secs(60);

    /// Lo que se enseña al sustituir un archivo suelto y el de dos carpetas que ya están allí: el
    /// lote entero, sin volver atrás, y dónde acabará cada uno en vez del nombre provisional.
    #[test]
    fn progreso_de_lote_y_destino_final_al_sustituir() {
        let check = |kind: fn(PathBuf) -> JobKind, from: &Path, dst: &Path| {
            for (at, data) in [(from, ["12", "123", "45678"]), (dst, ["viejo"; 3])] {
                std::fs::create_dir(at.join("a")).unwrap();
                std::fs::create_dir(at.join("b")).unwrap();
                for (name, data) in ["suelto", "a/dato", "b/dato"].iter().zip(data) {
                    w(&at.join(name), data);
                }
            }
            let (tx, rx) = crossbeam_channel::unbounded();
            let sources = ["suelto", "a", "b"].map(|name| from.join(name)).to_vec();
            let h = start(JobSpec::new(kind(dst.into()), sources), 0, tx, Arc::new(|| {}));
            for expected in [0, 2, 5] {
                let JobEvent::Conflict(q) = rx.recv_timeout(HUNG).unwrap() else { panic!("falta el conflicto") };
                let p = h.progress.lock().unwrap().clone();
                // Al mover no se cuenta hasta que haga falta copiar.
                let counted = expected > 0 || !p.transfer.as_ref().unwrap().moving;
                assert_eq!((p.bytes_done, p.bytes_total), (expected, if counted { 10 } else { 0 }));
                q.reply.send((Answer::Replace, false)).unwrap();
            }
            let JobEvent::Finished(done) = rx.recv_timeout(HUNG).unwrap() else { panic!("no terminó") };
            assert!(done.errors.is_empty(), "{:?}", done.errors);
            let p = h.progress.lock().unwrap();
            assert_eq!((p.bytes_done, p.bytes_total), (10, 10));
            let current = p.transfer.as_ref().unwrap();
            assert_eq!((&current.source, &current.destination), (&from.join("b/dato"), &dst.join("b/dato")));
            assert_eq!((current.moving, r(&dst.join("b/dato"))), (from.join("b/dato").symlink_metadata().is_err(), "45678".into()));
            current.moving
        };
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        assert!(!check(JobKind::Copy, a.path(), b.path()));
        // Al mover por el mismo disco no se copia nada: para verlo hacen falta dos.
        #[cfg(target_os = "linux")]
        if let Some((a, b)) = two_disks() {
            assert!(check(JobKind::Move, a.path(), b.path()));
        }
    }

    /// Dos carpetas en discos distintos, si los hay: la de siempre y otra en memoria.
    #[cfg(target_os = "linux")]
    fn two_disks() -> Option<(tempfile::TempDir, tempfile::TempDir)> {
        use std::os::unix::fs::MetadataExt;
        let (a, b) = (tempfile::tempdir_in("/var/tmp").ok()?, tempfile::tempdir_in("/dev/shm").ok()?);
        let disk = |d: &tempfile::TempDir| d.path().metadata().unwrap().dev();
        (disk(&a) != disk(&b)).then_some((a, b))
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn mover_a_otro_disco() {
        use std::os::unix::fs::PermissionsExt;
        let Some((a, b)) = two_disks() else { return };
        let src = a.path().join("viaje");
        std::fs::create_dir_all(src.join("fotos/vacía")).unwrap();
        w(&src.join("notas"), "hola");
        w(&src.join("fotos/una"), "1");
        std::os::unix::fs::symlink("../notas", src.join("fotos/enlace")).unwrap();
        w(&a.path().join("suelto"), "s");
        std::fs::set_permissions(src.join("fotos"), std::fs::Permissions::from_mode(0o750)).unwrap();
        let when = UNIX_EPOCH + Duration::from_secs(1_234_567_890);
        for p in ["fotos", "notas", ""] {
            std::fs::File::open(src.join(p)).unwrap().set_modified(when).unwrap();
        }
        let sources = vec![src.clone(), a.path().join("suelto")];
        let done = run_blocking(JobSpec::new(JobKind::Move(b.path().into()), sources), Answer::Skip);
        assert!(done.errors.is_empty() && done.denied.is_empty(), "{:?}", done.errors);
        let dst = b.path().join("viaje");
        assert_eq!(done.pairs, [(src.clone(), dst.clone()), (a.path().join("suelto"), b.path().join("suelto"))]);
        // Está todo allí, con su fecha y sus permisos, y aquí no queda nada.
        assert_eq!((r(&dst.join("notas")), r(&dst.join("fotos/una"))), ("hola".into(), "1".into()));
        assert_eq!(std::fs::read_link(dst.join("fotos/enlace")).unwrap(), Path::new("../notas"));
        assert!(dst.join("fotos/vacía").is_dir());
        assert_eq!(dst.join("fotos").metadata().unwrap().permissions().mode() & 0o777, 0o750);
        assert!(["fotos", "notas", ""].iter().all(|p| dst.join(p).metadata().unwrap().modified().unwrap() == when));
        assert_eq!(std::fs::read_dir(a.path()).unwrap().count(), 0);
        // Y de vuelta, como al deshacer.
        let (back, there): (Vec<_>, Vec<_>) = done.pairs.into_iter().unzip();
        let undone = run_blocking(JobSpec::new(JobKind::MoveExact(back), there), Answer::Skip);
        assert!(undone.errors.is_empty(), "{:?}", undone.errors);
        assert_eq!((r(&src.join("fotos/una")), std::fs::read_dir(b.path()).unwrap().count()), ("1".into(), 0));
    }

    /// Mientras se pregunta por «choca» ya está copiado lo anterior, y su original sigue ahí.
    #[cfg(target_os = "linux")]
    #[test]
    fn mover_a_otro_disco_no_borra_lo_que_no_ha_copiado() {
        crate::i18n::init("es");
        let Some((a, b)) = two_disks() else { return };
        let (src, dst) = (a.path().join("datos"), b.path().join("datos"));
        for dir in ["uno", "dos"] {
            std::fs::create_dir_all(src.join(dir)).unwrap();
            w(&src.join(dir).join("quieto"), "q");
        }
        w(&src.join("uno/registro"), "primera línea");
        w(&a.path().join("z choca"), "nuevo");
        w(&b.path().join("z choca"), "viejo");
        let run = |answer: Answer, meanwhile: &dyn Fn()| {
            let (tx, rx) = crossbeam_channel::unbounded();
            start(JobSpec::new(JobKind::Move(b.path().into()), vec![src.clone(), a.path().join("z choca")]), 0, tx, Arc::new(|| {}));
            loop {
                match rx.recv_timeout(HUNG).unwrap() {
                    JobEvent::Conflict(q) => {
                        meanwhile();
                        q.reply.send((answer, false)).unwrap();
                    }
                    JobEvent::Finished(done) => return done,
                }
            }
        };
        let done = run(Answer::Skip, &|| {
            assert!(src.join("dos/quieto").exists() && dst.join("dos/quieto").exists(), "se borró antes de tiempo");
            // Alguien sigue escribiendo en uno, y en la otra carpeta aparece algo.
            w(&src.join("uno/registro"), "primera línea y segunda");
            w(&src.join("dos/recién llegado"), "x");
        });
        // Lo que no estaba en la copia se queda; lo demás se ha ido.
        assert_eq!((r(&src.join("uno/registro")), r(&src.join("dos/recién llegado"))), ("primera línea y segunda".into(), "x".into()));
        assert_eq!(r(&dst.join("uno/registro")), "primera línea");
        assert!(!src.join("uno/quieto").exists() && !src.join("dos/quieto").exists());
        assert_eq!(done.errors.len(), 2, "{:?}", done.errors);
        assert!(done.errors.iter().any(|e| e.contains("registro» ha cambiado mientras se movía")));
        assert!(done.errors.iter().any(|e| e.contains("dos»: ") && e.contains("eliminar")), "{:?}", done.errors);

        // Al cancelar, cada cosa queda en un solo sitio: lo copiado, allí; lo demás, aquí.
        std::fs::remove_dir_all(&src).unwrap();
        std::fs::remove_dir_all(&dst).unwrap();
        std::fs::create_dir(&src).unwrap();
        w(&src.join("ya"), "copiado");
        let done = run(Answer::Cancel, &|| {});
        assert!(done.cancelled);
        assert_eq!((r(&dst.join("ya")), src.exists()), ("copiado".into(), false));
        assert_eq!((r(&a.path().join("z choca")), r(&b.path().join("z choca"))), ("nuevo".into(), "viejo".into()));
        // Y al reemplazar, también se borra el original.
        std::fs::create_dir(&src).unwrap();
        let done = run(Answer::Replace, &|| {});
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        assert_eq!((r(&b.path().join("z choca")), a.path().join("z choca").exists()), ("nuevo".into(), false));
    }

    /// Donde no dejan borrar, se dice de qué era y no se pierde nada.
    #[cfg(target_os = "linux")]
    #[test]
    fn mover_a_otro_disco_lo_que_no_se_deja_borrar() {
        use std::os::unix::fs::PermissionsExt;
        let Some((a, b)) = two_disks() else { return };
        for dir in ["fijo", "libre"] {
            std::fs::create_dir_all(a.path().join(dir)).unwrap();
            w(&a.path().join(dir).join("dato"), dir);
        }
        let lock = |at: &Path, mode| std::fs::set_permissions(at.join("fijo"), std::fs::Permissions::from_mode(mode)).unwrap();
        lock(a.path(), 0o555);
        if std::fs::write(a.path().join("fijo/otro"), "").is_ok() {
            return; // root puede con todo.
        }
        let done = run_blocking(JobSpec::new(JobKind::Move(b.path().into()), vec![a.path().join("fijo"), a.path().join("libre")]), Answer::Skip);
        // La copia es igual: sin esto, ninguna de las dos se podría borrar.
        lock(a.path(), 0o755);
        lock(b.path(), 0o755);
        // Un solo aviso, por el archivo; de la carpeta no hace falta otro.
        assert_eq!((done.errors.len(), done.denied, done.denied_errors), (1, vec![0], 1), "{:?}", done.errors);
        assert_eq!((r(&a.path().join("fijo/dato")), r(&b.path().join("fijo/dato"))), ("fijo".into(), "fijo".into()));
        assert!(!a.path().join("libre").exists() && b.path().join("libre/dato").exists());
    }

    /// Fusionar carpetas del mismo disco no copia nada, tampoco lo que reemplaza: se cambia de sitio.
    /// Y sin copias no hay que esperar a que el disco guarde nada.
    #[test]
    fn fusionar_al_mover_en_el_mismo_disco_no_copia() {
        let d = tempfile::tempdir().unwrap();
        let (src, dst) = (d.path().join("de/datos"), d.path().join("a/datos"));
        for dir in [src.join("nueva"), src.join("común"), src.join("carpeta"), dst.join("común")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let moved = ["nueva/dentro", "suelto", "común/choca", "carpeta/dentro"];
        for name in moved {
            w(&src.join(name), "nuevo");
        }
        for name in ["suyo", "común/choca", "carpeta"] {
            w(&dst.join(name), "viejo");
        }
        let ids = |at: &Path| moved.map(|name| luna_platform::file_id(&at.join(name), false).unwrap());
        let before = ids(&src);
        let mut job = job(Answer::Replace);
        job.transfer_one(std::slice::from_ref(&src), &dst, true);
        assert!(job.copied.len() == 2 && job.copied.iter().all(|c| c.to.is_none()), "espera al disco sin haber copiado");
        job.remove_originals();
        assert!(job.errors.is_empty(), "{:?}", job.errors);
        assert_eq!(ids(&dst), before);
        assert_eq!((src.exists(), r(&dst.join("suyo"))), (false, "viejo".into()));
        // Ni queda nada por medio.
        assert_eq!([&dst, &dst.join("común")].map(|dir| std::fs::read_dir(dir).unwrap().count()), [5, 1]);
        // Se cuenta todo, y como no se copia nada, no quedan bytes por copiar.
        let p = job.progress.lock().unwrap();
        assert_eq!((p.files_done, p.files_total, p.bytes_done, p.bytes_total), (4, 4, 0, 0));
        // Deshacer devuelve lo que ha llegado y deja lo que ya estaba.
        let mut from: Vec<_> = job.pairs.iter().map(|p| p.0.clone()).collect();
        from.sort();
        assert_eq!(from, ["carpeta", "común/choca", "nueva", "suelto"].map(|name| src.join(name)));
    }

    /// Al ir a otro disco, en cambio, ningún original se borra sin esperar a que esté su copia, ni
    /// siquiera una carpeta vacía. Por la que ya estaba allí no hay nada que esperar.
    #[cfg(target_os = "linux")]
    #[test]
    fn mover_a_otro_disco_espera_por_todo_lo_copiado() {
        let Some((a, b)) = two_disks() else { return };
        let (src, dst) = (a.path().join("datos"), b.path().join("datos"));
        std::fs::create_dir_all(src.join("vacía")).unwrap();
        std::fs::create_dir(&dst).unwrap();
        w(&src.join("suelto"), "s");
        w(&src.join("choca"), "nuevo");
        w(&dst.join("choca"), "viejo");
        std::os::unix::fs::symlink("suelto", src.join("enlace")).unwrap();
        let mut job = job(Answer::Replace);
        job.transfer_one(std::slice::from_ref(&src), &dst, true);
        assert!(["vacía", "suelto", "choca", "enlace"].iter().all(|name| src.join(name).symlink_metadata().is_ok()));
        let mut waits: Vec<_> = job.copied.iter().map(|c| (c.from.clone(), c.to.clone())).collect();
        waits.sort();
        let mut all = vec![(src.clone(), None)];
        all.extend(["choca", "enlace", "suelto", "vacía"].map(|name| (src.join(name), Some(dst.join(name)))));
        assert_eq!(waits, all);
        job.remove_originals();
        assert!(job.errors.is_empty() && !src.exists(), "{:?}", job.errors);
    }

    /// Si al final no se pueden cambiar, o se cancela, cada uno sigue en su sitio.
    #[test]
    fn reemplazar_sin_copiar_se_deshace_si_falla() {
        crate::i18n::init("es");
        for cancelled in [false, true] {
            let d = tempfile::tempdir().unwrap();
            let (src, dir) = (d.path().join("dato"), d.path().join("a"));
            let dest = dir.join("dato");
            std::fs::create_dir(&dir).unwrap();
            w(&src, "nuevo");
            let mut job = job(Answer::Replace);
            // Sin cancelar, falla porque el otro ha desaparecido mientras se preguntaba.
            if cancelled {
                w(&dest, "viejo");
                job.cancel.cancel();
            }
            let meta = src.symlink_metadata().unwrap();
            assert!(!job.replace(std::slice::from_ref(&src), &meta, &dest, &dest, true));
            assert_eq!((r(&src), job.copied.len()), ("nuevo".into(), 0));
            let there: Vec<_> = children_of(&dir).unwrap().iter().map(|p| r(p)).collect();
            assert_eq!((there, job.errors.len()), if cancelled { (vec!["viejo".to_string()], 0) } else { (vec![], 1) });
        }
    }

    #[test]
    fn mover_directamente_cuenta_un_origen() {
        for there in [false, true] {
            let d = tempfile::tempdir().unwrap();
            let src = d.path().join("src");
            let dst = d.path().join("dst");
            std::fs::create_dir(&src).unwrap();
            std::fs::create_dir(&dst).unwrap();
            w(&src.join("a"), "uno");
            w(&src.join("b"), "dos");
            if there {
                w(&dst.join("src"), "viejo");
            }
            let (tx, rx) = crossbeam_channel::unbounded();
            let spec = JobSpec { replace_all: true, ..JobSpec::new(JobKind::Move(dst.clone()), vec![src.clone()]) };
            let h = start(spec, 0, tx, Arc::new(|| {}));
            let JobEvent::Finished(done) = rx.recv().unwrap() else { panic!("conflicto inesperado") };
            assert_eq!((done.pairs, r(&dst.join("src/b"))), (vec![(src, dst.join("src"))], "dos".into()));
            let p = h.progress.lock().unwrap();
            assert_eq!((p.files_total, p.files_done, p.bytes_total), (1, 1, 0));
        }
    }

    #[test]
    fn ops_12_fusiona_y_pregunta_por_dentro() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let (src, dst) = (d.path().join("src"), d.path().join("dst"));
        std::fs::create_dir_all(src.join("c")).unwrap();
        std::fs::create_dir_all(dst.join("c")).unwrap();
        w(&src.join("c").join("nuevo"), "n");
        w(&src.join("c").join("choca"), "nuevo");
        w(&dst.join("c").join("choca"), "viejo");
        w(&dst.join("c").join("ya"), "y");
        let res = run_blocking(JobSpec::new(JobKind::Copy(dst.clone()), vec![src.join("c")]), Answer::Skip);
        assert_eq!(r(&dst.join("c").join("nuevo")), "n");
        assert_eq!(r(&dst.join("c").join("choca")), "viejo");
        // FALLO-04: solo cuenta lo creado, no la carpeta que ya existía.
        assert_eq!(res.pairs.len(), 1);
        assert!(res.pairs[0].1.ends_with("nuevo"));
    }

    #[test]
    fn fallo_01_reemplazar_no_pierde_el_viejo_si_falla() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        w(&a.join("f.txt"), "nuevo");
        w(&b.join("f.txt"), "viejo");
        let res = run_blocking(JobSpec::new(JobKind::Copy(b.clone()), vec![a.join("f.txt")]), Answer::Replace);
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        assert_eq!(r(&b.join("f.txt")), "nuevo");
        // Sin restos temporales.
        assert_eq!(std::fs::read_dir(&b).unwrap().count(), 1);
    }

    #[test]
    fn fallo_03_no_reemplaza_lo_que_contiene_el_origen() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let x = d.path().join("x");
        std::fs::create_dir_all(x.join("d")).unwrap();
        // Mover el archivo x\d\d a x choca con la carpeta x\d, que lo contiene.
        w(&x.join("d").join("d"), "importante");
        let res = run_blocking(JobSpec::new(JobKind::Move(x.clone()), vec![x.join("d").join("d")]), Answer::Replace);
        assert_eq!(r(&x.join("d").join("d")), "importante");
        assert_eq!(res.errors.len(), 1, "{:?}", res.errors);
    }

    #[test]
    fn ops_10_dentro_de_si_misma() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let c = d.path().join("c");
        std::fs::create_dir_all(c.join("sub")).unwrap();
        let res = run_blocking(JobSpec::new(JobKind::Copy(c.join("sub")), vec![c.clone()]), Answer::Cancel);
        assert_eq!(res.errors.len(), 1);
        assert!(res.errors[0].contains("dentro de sí misma"));
    }

    #[test]
    fn mover_y_cancelar_conflicto() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        w(&a.join("1"), "1");
        w(&a.join("2"), "2");
        w(&b.join("2"), "viejo");
        let res = run_blocking(JobSpec::new(JobKind::Move(b.clone()), vec![a.join("1"), a.join("2")]), Answer::Cancel);
        assert!(res.cancelled);
        assert_eq!(r(&b.join("1")), "1");
        assert_eq!(r(&b.join("2")), "viejo");
        assert!(a.join("2").exists());
    }

    #[test]
    fn mover_exacto_y_mantener_ambos() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        w(&d.path().join("a"), "a");
        w(&d.path().join("b"), "b");
        let res = run_blocking(JobSpec::new(JobKind::MoveExact(vec![d.path().join("sub").join("b")]), vec![d.path().join("a")]), Answer::KeepBoth);
        assert_eq!(r(&d.path().join("sub").join("b")), "a");
        assert_eq!(res.pairs.len(), 1);
    }

    #[test]
    fn rename_intercambio() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        w(&a, "A");
        w(&b, "B");
        let res = run_blocking(JobSpec::new(JobKind::Rename(vec![b.clone(), a.clone()]), vec![a.clone(), b.clone()]), Answer::Cancel);
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        assert_eq!(r(&a), "B");
        assert_eq!(r(&b), "A");
    }

    #[test]
    fn fallo_11_renombrar_no_pisa() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        w(&d.path().join("a"), "A");
        w(&d.path().join("b"), "B");
        assert!(rename_one(&d.path().join("a"), "b").is_err());
        assert_eq!(r(&d.path().join("b")), "B");
        // Solo mayúsculas (WIN32-05).
        let p = rename_one(&d.path().join("a"), "A").unwrap().unwrap();
        assert_eq!(p.file_name().unwrap(), "A");
        #[cfg(windows)]
        assert!(rename_one(&d.path().join("A"), "con").is_err());
        #[cfg(unix)]
        assert!(rename_one(&d.path().join("A"), "con").is_ok());
    }

    #[test]
    fn ops_33_crear() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let a = create_new(d.path(), true).unwrap();
        let b = create_new(d.path(), true).unwrap();
        assert!(a.ends_with("Nueva carpeta"));
        assert!(b.ends_with("Nueva carpeta (copia)"));
    }

    #[test]
    fn eliminar_definitivamente() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("c").join("d")).unwrap();
        w(&d.path().join("c").join("d").join("x"), "x");
        let res = run_blocking(JobSpec::new(JobKind::Delete, vec![d.path().join("c")]), Answer::Cancel);
        assert!(res.errors.is_empty());
        assert!(!d.path().join("c").exists());
    }

    /// Lo que está en uso no impide que se vaya el resto, y se dice qué ha sido (OPS-30).
    #[cfg(windows)]
    #[test]
    fn eliminar_sigue_con_el_resto() {
        use std::os::windows::fs::OpenOptionsExt;
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let c = d.path().join("c");
        for dir in ["", "a", "m", "z"] {
            std::fs::create_dir_all(c.join(dir)).unwrap();
            for f in ["1.txt", "2.txt", "3.txt"] {
                w(&c.join(dir).join(f), "x");
            }
        }
        let other = d.path().join("otro.txt");
        w(&other, "x");
        let busy = std::fs::OpenOptions::new().read(true).share_mode(0).open(c.join("m").join("2.txt")).unwrap();
        let res = run_blocking(JobSpec::new(JobKind::Delete, vec![c.clone(), other.clone()]), Answer::Cancel);
        assert_eq!(res.errors.len(), 1, "{:?}", res.errors);
        assert!(res.errors[0].contains(r"c\m\2.txt"), "{:?}", res.errors);
        let names = |p: &Path| std::fs::read_dir(p).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!((names(&c), names(&c.join("m"))), (vec!["m".to_string()], vec!["2.txt".to_string()]));
        // Solo cuenta como eliminado lo que se ha ido entero.
        assert_eq!(res.pairs, vec![(other, PathBuf::new())]);
        drop(busy);
        let res = run_blocking(JobSpec::new(JobKind::Delete, vec![c.clone()]), Answer::Cancel);
        assert!(res.errors.is_empty() && !c.exists());
    }

    /// Un disco entero se rechaza antes de mirar siquiera lo que tiene. Con una letra sin disco:
    /// ni fallando esto se tocaría nada.
    #[test]
    #[cfg(windows)]
    fn ni_mover_ni_borrar_un_disco() {
        crate::i18n::init("es");
        let root = ('A'..='Z').map(|c| PathBuf::from(format!("{c}:\\"))).find(|p| !p.exists()).expect("una letra libre");
        let d = tempfile::tempdir().unwrap();
        for kind in [JobKind::Copy(d.path().into()), JobKind::Move(d.path().into()), JobKind::Trash, JobKind::Delete] {
            let res = run_blocking(JobSpec::new(kind, vec![root.clone()]), Answer::Cancel);
            assert!(res.errors.len() == 1 && res.errors[0].contains("es un disco entero"), "{:?}", res.errors);
            assert!(res.pairs.is_empty());
        }
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    }
}
