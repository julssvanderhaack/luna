//! Hacer como administrador lo que Windows no deja sin permiso (L20): leer una carpeta, copiar,
//! mover, eliminar, crear y cambiar de nombre.
//!
//! Cada vez se pide el permiso (UAC) y se lanza un auxiliar (`luna --admin-helper`) que hace solo
//! eso, va contando cómo va y se cierra. La petición y la respuesta son líneas de texto por una
//! tubería privada ([`luna_platform::talk_helper`]); las rutas van tal cual son (en hexadecimal).
//!
//! Lo que se hace así no se apunta para deshacer.

use crate::app::{Action, JobSpecBox, LunaApp};
use crate::chores::Done;
use luna_core::bg::Task;
use luna_core::i18n::{tr, trf};
use luna_core::names::unique_name;
use luna_core::ops::{self, Answer, JobEvent, JobKind, JobSpec};
use luna_core::{Entry, Location};
use luna_platform::ElevateError;
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// El argumento que hace de `luna.exe` el auxiliar.
pub const HELPER: &str = "--admin-helper";

/// Lo que se le pide al auxiliar.
#[derive(Debug, Clone)]
pub enum Work {
    /// Leer una carpeta.
    List(PathBuf),
    /// Hacer un trabajo y, después, volver a leer la carpeta que se esté viendo así.
    Job(JobSpec, Option<PathBuf>),
}

/// Lo que ha contestado.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub errors: Vec<String>,
    pub pairs: Vec<(PathBuf, PathBuf)>,
    /// La carpeta leída, si se ha podido, y lo que tiene.
    pub listed: Option<PathBuf>,
    pub entries: Vec<Entry>,
    pub cancelled: bool,
    /// Ha llegado hasta el final.
    done: bool,
}

/// Quién lleva la petición al auxiliar y trae sus líneas.
pub type Launcher = Arc<dyn Fn(&str, &(dyn Fn() -> bool + Sync), &mut dyn FnMut(&str)) -> Result<(), ElevateError> + Send + Sync>;

/// El de verdad: con la ventana de permiso de Windows.
#[cfg(not(test))]
pub fn launcher() -> Launcher {
    Arc::new(|request, cancelled, on_line| {
        let exe = std::env::current_exe().map_err(|e| ElevateError::Other(luna_platform::io_error_text(&e)))?;
        luna_platform::talk_helper(&exe, &[HELPER.to_string()], "runas", request, cancelled, on_line)
    })
}

/// En las pruebas nunca se pide permiso: cada una pone el suyo de mentira.
#[cfg(test)]
pub fn launcher() -> Launcher {
    Arc::new(|_, _, _| Err(ElevateError::Refused))
}

/// ¿Se puede repetir como administrador?
pub fn handles(kind: &JobKind) -> bool {
    use JobKind::*;
    matches!(kind, Copy(_) | Move(_) | CopyExact(_) | MoveExact(_) | Delete | Trash | Rename(_) | Create(_))
}

/// El mismo trabajo, solo con lo que hay en las posiciones `keep`.
pub fn only(spec: &JobSpec, keep: &[usize]) -> JobSpec {
    fn pick<T: Clone>(v: &[T], keep: &[usize]) -> Vec<T> {
        keep.iter().filter_map(|i| v.get(*i).cloned()).collect()
    }
    let kind = match &spec.kind {
        JobKind::CopyExact(v) => JobKind::CopyExact(pick(v, keep)),
        JobKind::MoveExact(v) => JobKind::MoveExact(pick(v, keep)),
        JobKind::Rename(v) => JobKind::Rename(pick(v, keep)),
        JobKind::Create(v) => JobKind::Create(pick(v, keep)),
        k => k.clone(),
    };
    JobSpec { kind, sources: pick(&spec.sources, keep), replace_all: spec.replace_all, from_undo: false }
}

// -------------------------------------------------------------------------------------------------
// Las líneas
// -------------------------------------------------------------------------------------------------

/// Una ruta (o un texto) en una sola palabra, sin perder nada.
fn hex(s: impl AsRef<OsStr>) -> String {
    #[cfg(windows)]
    let units: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(s.as_ref()).collect();
    #[cfg(not(windows))]
    let units: Vec<u16> = s.as_ref().to_string_lossy().encode_utf16().collect();
    units.iter().map(|u| format!("{u:04x}")).collect()
}

fn unhex(s: &str) -> Option<OsString> {
    if s.len() % 4 != 0 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let units: Vec<u16> = (0..s.len()).step_by(4).filter_map(|i| u16::from_str_radix(&s[i..i + 4], 16).ok()).collect();
    #[cfg(windows)]
    return Some(std::os::windows::ffi::OsStringExt::from_wide(&units));
    #[cfg(not(windows))]
    return Some(String::from_utf16_lossy(&units).into());
}

fn text(s: &str) -> String {
    unhex(s).map(|t| t.to_string_lossy().into_owned()).unwrap_or_default()
}

fn encode(work: &Work, lang: &str, user: &str) -> String {
    let mut s = format!("lang {lang}\nuser {user}\n");
    let mut line = |key: &str, value: String| s += &format!("{key} {value}\n");
    match work {
        Work::List(dir) => {
            line("what", "list".into());
            line("dir", hex(dir));
        }
        Work::Job(spec, show) => {
            let paths = |v: &[PathBuf]| v.iter().map(hex).collect::<Vec<_>>();
            // Lo que acompaña a cada origen: adónde va, o si es una carpeta.
            let (what, dir, with) = match &spec.kind {
                JobKind::Copy(d) => ("copy", Some(d), Vec::new()),
                JobKind::Move(d) => ("move", Some(d), Vec::new()),
                JobKind::CopyExact(v) => ("copyexact", None, paths(v)),
                JobKind::MoveExact(v) => ("moveexact", None, paths(v)),
                JobKind::Delete => ("delete", None, Vec::new()),
                JobKind::Trash => ("trash", None, Vec::new()),
                JobKind::Rename(v) => ("rename", None, paths(v)),
                JobKind::Create(v) => ("create", None, v.iter().map(|folder| u8::from(*folder).to_string()).collect()),
                _ => ("", None, Vec::new()),
            };
            line("what", what.into());
            if let Some(d) = dir {
                line("dir", hex(d));
            }
            if spec.replace_all {
                line("replace", "1".into());
            }
            for (i, src) in spec.sources.iter().enumerate() {
                line("item", format!("{} {}", hex(src), with.get(i).map_or("", String::as_str)));
            }
            if let Some(d) = show {
                line("show", hex(d));
            }
        }
    }
    s + "end\n"
}

/// La petición, el idioma y quién la hace.
fn decode(request: &str) -> Option<(Work, String, String)> {
    let (mut lang, mut user, mut what) = (String::new(), String::new(), "");
    let (mut dir, mut show, mut replace) = (None, None, false);
    let (mut sources, mut with) = (Vec::new(), Vec::new());
    let path = |s: &str| unhex(s).map(PathBuf::from);
    let mut ended = false;
    for l in request.lines() {
        let (key, value) = l.split_once(' ').unwrap_or((l, ""));
        match key {
            "lang" => lang = value.into(),
            "user" => user = value.into(),
            "what" => what = value,
            "dir" => dir = Some(path(value)?),
            "show" => show = Some(path(value)?),
            "replace" => replace = value == "1",
            "item" => {
                let (src, rest) = value.split_once(' ').unwrap_or((value, ""));
                sources.push(path(src)?);
                with.push(rest);
            }
            "end" => ended = true,
            _ => return None,
        }
    }
    // A medias no se hace nada.
    if !ended {
        return None;
    }
    let paths = || with.iter().map(|w| path(w)).collect::<Option<Vec<_>>>();
    let kind = match what {
        "list" => return Some((Work::List(dir?), lang, user)),
        "copy" => JobKind::Copy(dir?),
        "move" => JobKind::Move(dir?),
        "copyexact" => JobKind::CopyExact(paths()?),
        "moveexact" => JobKind::MoveExact(paths()?),
        "delete" => JobKind::Delete,
        "trash" => JobKind::Trash,
        "rename" => JobKind::Rename(paths()?),
        "create" => JobKind::Create(with.iter().map(|w| *w == "1").collect()),
        _ => return None,
    };
    let spec = JobSpec { kind, sources, replace_all: replace, from_undo: false };
    Some((Work::Job(spec, show), lang, user))
}

// -------------------------------------------------------------------------------------------------
// El auxiliar
// -------------------------------------------------------------------------------------------------

/// `luna --admin-helper TUBERÍA PID AVISO`: hace lo que le pidan por la tubería y se va.
pub fn helper(args: &[String]) -> i32 {
    let [pipe, parent, stop] = args else { return 2 };
    let Ok(parent) = parent.parse() else { return 2 };
    let Ok(file) = luna_platform::open_parent_pipe(pipe, parent) else { return 2 };
    let mut request = String::new();
    let mut from = BufReader::new(&file);
    while !request.ends_with("\nend\n") {
        if from.read_line(&mut request).map_or(true, |n| n == 0) || request.len() > 64 << 20 {
            return 2;
        }
    }
    if let Some(lang) = request.lines().find_map(|l| l.strip_prefix("lang ")) {
        luna_core::i18n::init(lang);
    }
    let stop = luna_platform::stop_signal(stop);
    let _com = luna_platform::ComGuard::new();
    serve(&request, &stop, &mut &file);
    0
}

/// Hace lo pedido con los permisos que se tengan y lo cuenta por `out`.
pub(crate) fn serve(request: &str, stop: &dyn Fn() -> bool, out: &mut dyn Write) {
    let mut say = |line: String| {
        let _ = writeln!(out, "{line}");
    };
    match decode(request) {
        None => say(format!("error {}", hex(tr("Petición no válida.")))),
        Some((Work::List(dir), ..)) => list(&dir, &mut say),
        Some((Work::Job(spec, show), _, user)) => {
            job(spec, &user, stop, &mut say);
            if let Some(d) = show {
                list(&d, &mut say);
            }
        }
    }
    say("done".into());
}

fn list(dir: &Path, say: &mut dyn FnMut(String)) {
    match luna_core::entry::list_dir(dir) {
        Ok(entries) => {
            say(format!("listed {}", hex(dir)));
            for e in entries {
                let flags = [e.is_dir, e.is_link, e.broken, e.hidden, e.system, e.readonly, e.online_only];
                let flags = flags.iter().enumerate().fold(0u32, |n, (i, on)| n | (u32::from(*on) << i));
                say(format!("entry {} {} {} {flags} {}", hex(&e.name), e.size, e.mtime, e.link_target.as_ref().map(hex).unwrap_or_default()));
            }
        }
        Err(e) => {
            let why = match e {
                luna_core::ListError::PermissionDenied => tr("No tienes permiso para ver esta carpeta."),
                luna_core::ListError::NotFound => tr("Esta carpeta ya no existe."),
                luna_core::ListError::Other(m) => m,
            };
            say(format!("error {}", hex(why)));
        }
    }
}

fn job(mut spec: JobSpec, user: &str, stop: &dyn Fn() -> bool, say: &mut dyn FnMut(String)) {
    // Con la contraseña de otra cuenta, lo tirado iría a parar a su papelera.
    if matches!(spec.kind, JobKind::Trash) && luna_platform::user_sid().unwrap_or_default() != user {
        say(format!("error {}", hex(tr("La papelera sería la de otro usuario: no se ha movido nada."))));
        return;
    }
    // Lo que se crea no pisa nada: si ya está, con otro nombre.
    if matches!(spec.kind, JobKind::Create(_)) {
        for p in &mut spec.sources {
            if std::fs::symlink_metadata(&*p).is_ok() {
                if let (Some(dir), Some(name)) = (p.parent(), p.file_name()) {
                    *p = dir.join(unique_name(dir, &name.to_string_lossy()));
                }
            }
        }
    }
    let moving = matches!(spec.kind, JobKind::Move(_) | JobKind::MoveExact(_));
    let (tx, rx) = crossbeam_channel::unbounded();
    let handle = ops::start(spec, 0, tx, Arc::new(|| {}));
    loop {
        if stop() {
            handle.cancel.cancel();
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(JobEvent::Conflict(q)) => {
                // Aquí no se pregunta, y nada distinto se pierde. Uno igual es que ya se copió en
                // el primer intento: al mover, falta quitar el de origen.
                let same = !q.old_is_dir && !q.new_is_dir && q.old_size == q.new_size && q.old_mtime == q.new_mtime;
                let answer = match (same, moving) {
                    (true, true) => Answer::Replace,
                    (true, false) => Answer::Skip,
                    _ => Answer::KeepBoth,
                };
                let _ = q.reply.send((answer, false));
            }
            Ok(JobEvent::Finished(r)) => {
                for (a, b) in &r.pairs {
                    say(format!("pair {} {}", hex(a), hex(b)));
                }
                for e in &r.errors {
                    say(format!("error {}", hex(e)));
                }
                if r.cancelled {
                    say("cancelled".into());
                }
                return;
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                if let Ok(p) = handle.progress.lock() {
                    if let Some(file) = &p.transfer {
                        say(format!("transfer {} {} {}", u8::from(file.moving), hex(&file.source), hex(&file.destination)));
                    }
                    say(format!("progress {} {} {} {}", p.bytes_done, p.bytes_total, p.files_done, p.files_total));
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
        }
    }
}

// -------------------------------------------------------------------------------------------------
// Quien pide
// -------------------------------------------------------------------------------------------------

impl Report {
    fn read(&mut self, line: &str, task: &Task) {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        let mut words = value.split(' ');
        let mut word = || words.next().unwrap_or("");
        match key {
            "transfer" => {
                let moving = word() == "1";
                if let (Some(a), Some(b)) = (unhex(word()), unhex(word())) {
                    task.set_transfer(luna_core::bg::TransferFile { source: a.into(), destination: b.into(), moving });
                }
            }
            "progress" => {
                let n: Vec<u64> = (0..4).map(|_| word().parse().unwrap_or(0)).collect();
                // Por bytes si los hay; si no, por cosas.
                let (done, total) = if n[1] > 0 { (n[0], n[1]) } else { (n[2], n[3]) };
                task.set_total(total);
                task.set_done(done);
            }
            "pair" => {
                if let (Some(a), Some(b)) = (unhex(word()), unhex(word())) {
                    self.pairs.push((a.into(), b.into()));
                }
            }
            "error" => self.errors.push(text(value)),
            "listed" => self.listed = unhex(value).map(PathBuf::from),
            "entry" => {
                let (Some(dir), Some(name)) = (&self.listed, unhex(word())) else { return };
                let (size, mtime) = (word().parse().unwrap_or(-1), word().parse().unwrap_or(0));
                let flags: u32 = word().parse().unwrap_or(0);
                let on = |i: u32| flags & (1 << i) != 0;
                let mut e = Entry::broken(name.clone(), dir.join(&name));
                (e.size, e.mtime) = (size, mtime);
                (e.is_dir, e.is_link, e.broken) = (on(0), on(1), on(2));
                (e.hidden, e.system, e.readonly, e.online_only) = (on(3), on(4), on(5), on(6));
                e.link_target = unhex(word()).filter(|t| !t.is_empty()).map(PathBuf::from);
                e.mime = if e.is_dir {
                    luna_core::mime::DIRECTORY
                } else if e.broken {
                    luna_core::mime::SYMLINK
                } else {
                    luna_core::mime::by_size(luna_core::mime::from_name(&e.display), size.max(0) as u64)
                };
                self.entries.push(e);
            }
            "cancelled" => self.cancelled = true,
            "done" => self.done = true,
            _ => {}
        }
    }
}

/// Manda `work` al auxiliar y recoge lo que contesta.
fn ask_helper(launch: &Launcher, work: &Work, lang: &str, task: &Task) -> Result<Report, ElevateError> {
    let request = encode(work, lang, &luna_platform::user_sid().unwrap_or_default());
    let mut report = Report::default();
    launch(&request, &|| task.is_cancelled(), &mut |line| report.read(line, task))?;
    if !report.done && !task.is_cancelled() {
        return Err(ElevateError::Other(tr("El auxiliar de administrador ha terminado antes de tiempo.")));
    }
    Ok(report)
}

/// Lo que se dice cuando no se ha llegado a hacer.
fn not_done(task: &Task, why: ElevateError) -> Done {
    match why {
        ElevateError::Refused => Done::ok(tr("No se han concedido permisos de administrador.")),
        ElevateError::Other(why) => Done::failed(task, tr("Como administrador"), tr("No se ha podido hacer como administrador"), vec![why]),
    }
}

impl LunaApp {
    /// Pregunta si se hace `spec` como administrador; `why` es lo que ha fallado sin serlo.
    pub(crate) fn ask_admin(&mut self, spec: JobSpec, why: String) {
        let keeps = matches!(spec.kind, JobKind::Copy(_) | JobKind::Move(_) | JobKind::CopyExact(_) | JobKind::MoveExact(_)) && !spec.replace_all;
        let mut said = why;
        if spec.sources.len() > 1 {
            said = format!("{said}\n{}", trf("Afecta a %1 elementos.", &[&spec.sources.len().to_string()]));
        }
        said = format!("{said}\n\n{}", tr(if cfg!(windows) { "Luna puede repetirlo como administrador: Windows te pedirá permiso." } else { "Luna puede repetirlo como administrador: el sistema te pedirá permiso." }));
        if keeps {
            said = format!("{said} {}", tr("Lo que ya exista y sea distinto no se reemplaza: se guardan los dos."));
        }
        self.confirm(tr("Hace falta permiso de administrador"), said, tr("Continuar como administrador"), Action::Elevate(JobSpecBox(spec)));
    }

    /// Si no se ha podido cambiar el nombre por falta de permisos, lo ofrece como administrador.
    pub(crate) fn ask_admin_rename(&mut self, path: &Path, name: &str, why: &str) -> bool {
        let folder = path.is_dir();
        let denied = luna_platform::delete_denied(path) || path.parent().is_some_and(|d| luna_platform::create_denied(d, folder));
        if denied {
            self.ask_admin(JobSpec::new(JobKind::Rename(vec![path.with_file_name(name)]), vec![path.to_path_buf()]), why.to_string());
        }
        denied
    }

    /// La carpeta que se está viendo como administrador, si la hay; primero la del panel activo.
    fn admin_view(&self) -> Option<PathBuf> {
        let shown = |p: &crate::pane::Pane| p.as_admin.clone().filter(|d| p.loc.dir() == Some(d.as_path()));
        shown(self.pane()).or_else(|| self.tabs.iter().flat_map(|t| &t.panes).find_map(shown))
    }

    /// Hace `spec` como administrador.
    pub(crate) fn run_admin(&mut self, spec: JobSpec) {
        self.note_folders(&spec);
        let (launch, work) = (self.elevator.clone(), Work::Job(spec.clone(), self.admin_view()));
        let lang = luna_core::i18n::current();
        self.chore(trf("%1 (como administrador)", &[&ops::title(&spec)]), move |t| match ask_helper(&launch, &work, lang, t) {
            Ok(report) => Done { after: Some(Action::AdminDone(JobSpecBox(spec), Box::new(report))), ..Default::default() },
            Err(why) => not_done(t, why),
        });
    }

    /// Lo que ha contestado el auxiliar tras un trabajo.
    pub(crate) fn admin_done(&mut self, spec: JobSpec, mut report: Report) {
        if let Some(dir) = report.listed.take() {
            self.show_admin_listing(&dir, std::mem::take(&mut report.entries));
        }
        if report.errors.is_empty() && !report.cancelled {
            self.set_status(tr("Hecho como administrador."));
        }
        let r = ops::JobResult { id: 0, spec, errors: report.errors, pairs: report.pairs, cancelled: report.cancelled, denied: Vec::new(), denied_errors: 0 };
        self.finish_job(r, true);
    }

    /// «Abrir como administrador»: lee la carpeta con permiso, una vez.
    pub(crate) fn list_as_admin(&mut self, dir: PathBuf) {
        let (launch, work) = (self.elevator.clone(), Work::List(dir.clone()));
        let lang = luna_core::i18n::current();
        let name = crate::app::display_name(&Location::Dir(dir), &self.kf);
        self.chore(trf("Leyendo «%1» como administrador…", &[&name]), move |t| match ask_helper(&launch, &work, lang, t) {
            Ok(report) if report.listed.is_some() => Done { after: Some(Action::AdminListed(Box::new(report))), ..Default::default() },
            Ok(report) => not_done(t, ElevateError::Other(report.errors.join("\n"))),
            Err(why) => not_done(t, why),
        });
    }

    pub(crate) fn admin_listed(&mut self, report: Report) {
        let Some(dir) = report.listed else { return };
        self.show_admin_listing(&dir, report.entries);
        self.set_status(tr("Leído como administrador. La lista no se actualiza sola."));
    }

    /// Pone en los paneles que están en `dir` lo que ha leído el auxiliar.
    fn show_admin_listing(&mut self, dir: &Path, entries: Vec<Entry>) {
        for p in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
            if p.loc.dir() == Some(dir) {
                p.entries = entries.clone();
                p.base_len = p.entries.len();
                p.error = None;
                p.as_admin = Some(dir.to_path_buf());
                p.dirty = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use crate::app::Dialog;
    #[cfg(windows)]
    use crate::keys_tests::Win;
    #[cfg(windows)]
    use egui::{Key, Modifiers};
    #[cfg(windows)]
    use std::sync::Mutex;

    /// Quita a este usuario unos permisos sobre algo de las pruebas, y los devuelve al soltarlo.
    /// `WD,AD`: crear dentro; `RD`: ver lo que hay; `DE`: quitarlo; `DC`: quitar lo de dentro.
    #[cfg(windows)]
    struct Locked(PathBuf, &'static str);

    #[cfg(windows)]
    fn icacls(path: &Path, args: &[String]) {
        // Lo que se ha quitado o cambiado de nombre ya no está; al soltar, no se falla.
        if !path.exists() {
            return;
        }
        let out = std::process::Command::new("icacls").arg(path).args(args).output().unwrap();
        assert!(out.status.success() || std::thread::panicking(), "{}", String::from_utf8_lossy(&out.stdout));
    }

    #[cfg(windows)]
    fn me() -> String {
        format!("*{}", luna_platform::user_sid().unwrap())
    }

    #[cfg(windows)]
    impl Locked {
        fn new(path: PathBuf, rights: &'static str) -> Locked {
            let l = Locked(path, rights);
            l.close();
            l
        }
        fn close(&self) {
            icacls(&self.0, &["/deny".into(), format!("{}:({})", me(), self.1)]);
        }
        fn open(&self) {
            icacls(&self.0, &["/remove:d".into(), me()]);
        }
    }

    #[cfg(windows)]
    impl Drop for Locked {
        fn drop(&mut self) {
            self.open();
        }
    }

    /// Un auxiliar de mentira: hace lo pedido sin esos impedimentos, que es lo que tiene de más un
    /// administrador. Devuelve cuántas veces se le ha llamado.
    #[cfg(windows)]
    fn admin(w: &mut Win, locks: Vec<Locked>) -> Arc<Mutex<usize>> {
        let asked = Arc::new(Mutex::new(0));
        let count = asked.clone();
        w.app.elevator = Arc::new(move |request, cancelled, on_line| {
            *count.lock().unwrap() += 1;
            locks.iter().for_each(Locked::open);
            let mut out = Vec::new();
            serve(request, &|| cancelled(), &mut out);
            locks.iter().for_each(Locked::close);
            String::from_utf8(out).unwrap().lines().for_each(on_line);
            Ok(())
        });
        asked
    }

    /// El título y el texto de la pregunta que está abierta.
    #[cfg(windows)]
    fn asked(w: &Win) -> (String, String) {
        match &w.app.dialog {
            Some(Dialog::Confirm { title, text, .. }) => (title.clone(), text.clone()),
            _ => panic!("no hay ninguna pregunta: {:?}", w.app.status),
        }
    }

    #[cfg(windows)]
    const TITLE: &str = "Hace falta permiso de administrador";
    #[cfg(windows)]
    const GO: &str = "Continuar como administrador";

    #[cfg(windows)]
    fn accept(w: &mut Win) -> String {
        w.send(vec![]);
        w.pick(GO);
        w.finish()
    }

    /// Las rutas y los textos llegan tal cual, y a medias no se hace nada.
    #[test]
    fn la_peticion() {
        let odd = PathBuf::from(r"C:\Archivos de programa\año Ω 日本\x [1].txt");
        let spec = JobSpec { kind: JobKind::Rename(vec![odd.with_file_name("y z.txt")]), sources: vec![odd.clone()], replace_all: true, from_undo: false };
        let request = encode(&Work::Job(spec, Some(odd.clone())), "en", "S-1-5-21");
        let (work, lang, user) = decode(&request).unwrap();
        assert_eq!((lang.as_str(), user.as_str()), ("en", "S-1-5-21"));
        let Work::Job(back, show) = work else { panic!() };
        assert_eq!((back.sources, back.replace_all, show), (vec![odd.clone()], true, Some(odd.clone())));
        assert!(matches!(back.kind, JobKind::Rename(d) if d == [odd.with_file_name("y z.txt")]));
        for bad in [request.trim_end_matches("end\n").to_string(), request.replace("what rename", "what format"), request.replace("item ", "item zz")] {
            assert!(decode(&bad).is_none(), "{bad}");
        }
    }

    /// Copiar y mover a una carpeta protegida: se pregunta y, si se acepta, lo hace el auxiliar.
    #[test]
    #[cfg(windows)]
    fn copiar_y_mover() {
        let mut w = Win::new(&["a.txt", "b.txt", "protegida/"]);
        let dest = w.path("protegida");
        let times = admin(&mut w, vec![Locked::new(dest.clone(), "WD,AD")]);
        w.app.apply(&w.ctx.clone(), Action::TransferPaths { moving: false, paths: vec![w.path("a.txt")], dest: dest.clone() });
        w.finish();
        let (title, text) = asked(&w);
        assert_eq!(title, TITLE);
        assert!(text.contains("a.txt") && text.contains("se guardan los dos"), "{text}");
        assert!(!dest.join("a.txt").exists() && w.app.windows().count() == 1, "solo la pregunta, sin ventana de errores");

        // Decir que no lo deja como estaba.
        w.press(Key::Escape, Modifiers::NONE);
        assert!(w.app.dialog.is_none() && *times.lock().unwrap() == 0);

        w.app.apply(&w.ctx.clone(), Action::TransferPaths { moving: false, paths: vec![w.path("a.txt")], dest: dest.clone() });
        w.finish();
        assert_eq!(accept(&mut w), "Hecho como administrador.");
        assert!(dest.join("a.txt").exists() && w.path("a.txt").exists());

        w.app.apply(&w.ctx.clone(), Action::TransferPaths { moving: true, paths: vec![w.path("b.txt")], dest: dest.clone() });
        w.finish();
        let status = accept(&mut w);
        assert!(status.starts_with("Archivo «b.txt» movido a"), "{status}");
        assert!(dest.join("b.txt").exists() && !w.path("b.txt").exists());
        assert!(w.app.dialog.is_none() && *times.lock().unwrap() == 2);
    }

    /// Crear y cambiar de nombre donde no dejan.
    #[test]
    #[cfg(windows)]
    fn crear_y_renombrar() {
        let mut w = Win::new(&["cerrada/", "cerrada/viejo.txt"]);
        let dir = w.path("cerrada");
        let file = dir.join("viejo.txt");
        let locks = vec![Locked::new(dir.clone(), "WD,AD,DC"), Locked::new(file.clone(), "DE")];
        admin(&mut w, locks);
        w.app.apply(&w.ctx.clone(), Action::Go(Location::Dir(dir.clone())));
        w.until("la carpeta", |a| !a.pane().loading && !a.pane().entries.is_empty());

        w.app.apply(&w.ctx.clone(), Action::NewFolder);
        assert_eq!(asked(&w).0, TITLE);
        assert_eq!(accept(&mut w), "Hecho como administrador.");
        assert!(dir.join("Nueva carpeta").is_dir());

        w.app.apply(&w.ctx.clone(), Action::RenameTo(file.clone(), "nuevo.txt".into()));
        assert_eq!(asked(&w).0, TITLE);
        assert_eq!(accept(&mut w), "Hecho como administrador.");
        assert!(dir.join("nuevo.txt").exists() && !file.exists());
    }

    /// Eliminar del todo lo que no se deja. (La papelera no se prueba: sería la de verdad.)
    #[test]
    #[cfg(windows)]
    fn eliminar() {
        let mut w = Win::new(&["cerrada/", "cerrada/fijo.txt"]);
        let dir = w.path("cerrada");
        let file = dir.join("fijo.txt");
        let locks = vec![Locked::new(dir.clone(), "DC"), Locked::new(file.clone(), "DE")];
        admin(&mut w, locks);
        w.app.run_job(JobSpec::new(JobKind::Delete, vec![file.clone()]));
        w.finish();
        assert!(file.exists());
        assert_eq!(asked(&w).0, TITLE);
        assert_eq!(accept(&mut w), "Hecho como administrador.");
        assert!(!file.exists());
    }

    /// Sin el permiso de Windows no se hace nada, y se dice.
    #[test]
    #[cfg(windows)]
    fn sin_permiso() {
        let mut w = Win::new(&["a.txt", "protegida/"]);
        let dest = w.path("protegida");
        let _lock = Locked::new(dest.clone(), "WD,AD");
        w.app.apply(&w.ctx.clone(), Action::TransferPaths { moving: false, paths: vec![w.path("a.txt")], dest: dest.clone() });
        w.finish();
        assert_eq!(accept(&mut w), "No se han concedido permisos de administrador.");
        assert!(!dest.join("a.txt").exists() && w.app.dialog.is_none());

        // Lo que falla por otra cosa no ofrece nada.
        w.app.apply(&w.ctx.clone(), Action::TransferPaths { moving: false, paths: vec![w.path("no-está")], dest: w.path("") });
        w.finish();
        assert!(matches!(&w.app.dialog, Some(Dialog::Errors { .. })) && w.app.windows().count() == 1);
    }

    /// Una carpeta que no se puede ver se lee como administrador, y la lista se queda.
    #[test]
    #[cfg(windows)]
    fn leer_una_carpeta() {
        let mut w = Win::new(&["secreta/", "secreta/dentro.txt", "secreta/sub/"]);
        let dir = w.path("secreta");
        let times = admin(&mut w, vec![Locked::new(dir.clone(), "RD")]);
        w.app.apply(&w.ctx.clone(), Action::Go(Location::Dir(dir.clone())));
        w.until("el aviso", |a| a.pane().error.is_some());
        w.send(vec![]);
        assert!(w.sees("No tienes permiso para ver esta carpeta."));
        w.pick("Abrir como administrador");
        assert_eq!(w.finish(), "Leído como administrador. La lista no se actualiza sola.");
        w.send(vec![]);
        assert_eq!(w.names(), ["sub", "dentro.txt"]);
        assert!(w.app.pane().error.is_none());
        // Actualizar no la pierde.
        w.app.apply(&w.ctx.clone(), Action::Refresh);
        w.until("que se vuelva a leer", |a| !a.pane().loading && !a.pane().dirty);
        w.send(vec![]);
        assert_eq!(w.names(), ["sub", "dentro.txt"]);
        assert_eq!(*times.lock().unwrap(), 1);
        // Al salir y volver, hay que pedirlo otra vez.
        w.app.apply(&w.ctx.clone(), Action::Up);
        w.until("la de arriba", |a| !a.pane().loading);
        w.app.apply(&w.ctx.clone(), Action::Back);
        w.until("el aviso otra vez", |a| a.pane().error.is_some());
    }
}
