//! Folders as administrator (ADM, PAN-25, PAN-27, PAN-51, PAN-96, OPS-70,
//! OPS-71, OPS-82, MNU-38 «Abrir como administrador», PATH-08, VIRT-02,
//! WIN-81, CLI-02 for `admin:`).
//!
//! Part of `App` (see `app.rs`): what this file keeps is in [`State`], what
//! it does later in the frame is an [`Act`], and the window calls the
//! `ui_admin_*` functions below at the places their names say.
//!
//! A panel on root's files has the path `admin:///etc`, and its items
//! `admin:///etc/hosts`; history, tabs and selection work as for any
//! folder. Everything that reads or changes them goes through
//! `luna_core::admin::Ops`, on a thread: in the real window the one helper
//! of the program, started with pkexec the first time it is needed
//! (`luna_platform::admin`); in the tests ([`Fake`]) the test's own folder
//! as the plain user, with the pkexec command written down instead of run.
//! Nothing elevated is ever started by a test.

use super::*;
use luna_core::admin::{self as adm, Failure, Item, Ops, Why};
use luna_platform::admin as elev;
use std::sync::Mutex;

#[cfg(test)]
#[path = "ui_admin_tests.rs"]
mod tests;

/// What the threads of this file send back.
enum Done {
    /// ADM-31: made in the folder `at` (folder or file).
    Made {
        at: PathBuf,
        folder: bool,
        result: Result<PathBuf, Failure>,
    },
    /// MOD-53: renamed in the folder `at`.
    Renamed {
        at: PathBuf,
        from: PathBuf,
        result: Result<PathBuf, Failure>,
    },
    /// ADM-30: the read-only copies made, and what went wrong.
    Copies { copies: Vec<PathBuf>, errors: Vec<String>, preview: bool },
}

/// Stands in for the helper in the tests: the operations on the test's own
/// folder, as the plain user. The first request writes down the command
/// that would have started the helper; `refuse` plays a password not given.
pub(super) struct Fake {
    local: elev::Local,
    pub(super) commands: Mutex<Vec<Vec<String>>>,
    pub(super) refuse: Mutex<Option<Why>>,
}

impl Fake {
    fn check(&self) -> Result<(), Failure> {
        if let Ok(mut commands) = self.commands.lock() {
            if commands.is_empty() {
                let exe = std::env::current_exe().unwrap_or_default();
                let cmd = elev::helper_command(&exe);
                commands.push(std::iter::once(cmd.name()).chain(cmd.argv()).collect());
            }
        }
        match self.refuse.lock().ok().and_then(|r| *r) {
            Some(why) => Err(Failure::new(why, "pkexec")),
            None => Ok(()),
        }
    }
}

impl Ops for Fake {
    fn list(&self, dir: &Path) -> Result<Vec<Item>, Failure> {
        self.check()?;
        self.local.list(dir)
    }
    fn stat(&self, path: &Path) -> Result<Option<Item>, Failure> {
        self.check()?;
        self.local.stat(path)
    }
    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.check()?;
        self.local.remove(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.check()?;
        self.local.rename(from, to)
    }
    fn make_dir(&self, path: &Path) -> Result<(), Failure> {
        self.check()?;
        self.local.make_dir(path)
    }
    fn make_file(&self, path: &Path) -> Result<(), Failure> {
        self.check()?;
        self.local.make_file(path)
    }
    fn symlink(&self, target: &Path, at: &Path) -> Result<(), Failure> {
        self.check()?;
        self.local.symlink(target, at)
    }
    fn copy_file(&self, from: &Path, to: &Path, progress: &mut dyn FnMut(u64)) -> Result<(), Failure> {
        self.check()?;
        self.local.copy_file(from, to, progress)
    }
    fn finish(&self, path: &Path, mode: u32, mtime: i64) -> Result<(), Failure> {
        self.check()?;
        self.local.finish(path, mode, mtime)
    }
    fn give(&self, path: &Path) -> Result<(), Failure> {
        self.check()?;
        self.local.give(path)
    }
}

/// What this part of the window remembers (`App::ui_admin`).
pub(super) struct State {
    /// The tests' helper, made the first time one is needed.
    pub(super) fake: Option<Arc<Fake>>,
    /// CLI-02: `admin:` addresses given to the program, opened once the
    /// window is up.
    later: Vec<PathBuf>,
    /// PAN-51: of the folder that failed, whether it was for lack of
    /// permission (asked once per folder, not each frame).
    locked: Option<(PathBuf, bool)>,
    /// ADM-31: what was just made, to be selected and named once listed.
    edit_after: Option<PathBuf>,
    /// ADM-30: what went wrong making the copies, shown in «Abrir».
    pub(super) message: Option<String>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
}

impl Default for State {
    fn default() -> State {
        let (tx, rx) = channel();
        State {
            fake: None,
            later: Vec::new(),
            locked: None,
            edit_after: None,
            message: None,
            tx,
            rx,
        }
    }
}

/// What was asked for while drawing, done at the end of the frame.
pub(super) enum Act {
    /// MNU-38, PAN-51: this local folder, as administrator.
    Enter(PathBuf),
    /// ADM-22: «Salir del modo administrador».
    Leave,
    /// PAN-51: «Volver a intentarlo».
    Retry,
    /// ADM-30, PAN-27: read-only copies of the selected files, opened or
    /// previewed.
    Copies { preview: bool },
}

/// ADM-23, PAN-96: what a key asks for that needs a real local path.
const NOT_HERE: &str = "Eso no está disponible en una carpeta de administrador.";

/// CLI-02: an argument that is an administrator's folder.
pub(super) fn is_admin_arg(arg: &Path) -> bool {
    let text = arg.to_string_lossy();
    text.starts_with("admin:") && adm::from_url(&text).is_some_and(|p| adm::is(&p))
}

impl App {
    /// At the end of the frame, for each act asked for.
    pub(super) fn ui_admin_act(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Enter(dir) => self.go(ctx, adm::to_admin(&dir)),
            Act::Leave => {
                let local = adm::local_part(&self.path);
                self.go(ctx, local);
            }
            Act::Retry => {
                self.ui_admin.locked = None;
                self.reload(ctx);
            }
            Act::Copies { preview } => {
                let files: Vec<PathBuf> = self.selected().into_iter().filter(|e| !e.is_dir).map(|e| e.path).collect();
                if preview {
                    self.ui_admin_copies(ctx, files.into_iter().take(1).collect(), true);
                } else {
                    self.ui_admin_copies(ctx, files, false);
                }
            }
        }
    }

    /// CLI-02: addresses given to the program, opened once the window is up.
    pub(super) fn ui_admin_later(&mut self, addresses: Vec<PathBuf>) {
        self.ui_admin.later = addresses;
    }

    /// The panel shows one of root's folders.
    pub(super) fn ui_admin_here(&self) -> bool {
        adm::is(&self.path)
    }

    /// Whatever does the operations: the helper, or the tests' stand-in.
    fn ui_admin_ops(&mut self) -> Arc<dyn Ops> {
        if self.fake_bin.is_some() {
            let fake = self.ui_admin.fake.get_or_insert_with(|| {
                Arc::new(Fake {
                    local: elev::Local::default(),
                    commands: Mutex::new(Vec::new()),
                    refuse: Mutex::new(None),
                })
            });
            return fake.clone();
        }
        elev::elevated()
    }

    /// At the start of each frame: what the threads have sent.
    pub(super) fn ui_admin_poll(&mut self, ctx: &egui::Context) {
        for address in std::mem::take(&mut self.ui_admin.later) {
            self.ui_admin_typed(ctx, &address.to_string_lossy());
        }
        while let Ok(done) = self.ui_admin.rx.try_recv() {
            match done {
                Done::Made { at, folder, result } => match result {
                    Ok(path) if at == self.path => {
                        self.note = None;
                        self.select_after = vec![path.clone()];
                        self.ui_admin.edit_after = Some(path);
                        self.refresh(ctx);
                    }
                    Ok(_) => {}
                    Err(f) => {
                        let text = if folder {
                            "No se pudo crear la carpeta: %1"
                        } else {
                            "No se pudo crear el archivo: %1"
                        };
                        self.note = Some(self.t(text).replace("%1", &f.message(self.lang)));
                    }
                },
                Done::Renamed { at, from, result } => match result {
                    Ok(new) => {
                        self.note = None;
                        if at == self.path {
                            self.selection.renamed(&from, &new);
                            self.select_after = vec![new];
                            self.refresh(ctx);
                        }
                    }
                    Err(f) if f.why == Why::Exists => {
                        let name = adm::file_name(&from);
                        self.note = Some(format!("{} «{name}».", self.t("Ya existe")));
                    }
                    Err(f) => self.note = Some(format!("{}: {}", self.t("No se pudo renombrar"), f.message(self.lang))),
                },
                Done::Copies { copies, errors, preview } => self.ui_admin_opened(ctx, copies, errors, preview),
            }
        }
        // ADM-31: what was made is selected and its name edited once listed.
        if let Some(made) = self.ui_admin.edit_after.clone() {
            if self.path.as_path() != adm::parent(&made).as_deref().unwrap_or(Path::new("")) {
                self.ui_admin.edit_after = None;
            } else if !self.loading && !self.refreshing && self.shown.iter().any(|e| e.path == made) {
                self.ui_admin.edit_after = None;
                self.selection.only(&made);
                self.start_rename();
            }
        }
    }

    // ---- the listing ----

    /// ADM-08, MOD-13: root's folder is listed by the helper on a thread,
    /// and answers as a folder's listing does. `false` for anything else.
    pub(super) fn ui_admin_request(&mut self, ctx: &egui::Context, path: &Path) -> bool {
        if !adm::is(path) {
            return false;
        }
        self.free = None; // PAN-06: not asked here
        let ops = self.ui_admin_ops();
        let (generation, tx, ctx, lang) = (self.generation, self.tx.clone(), ctx.clone(), self.lang);
        let path = path.to_owned();
        std::thread::spawn(move || {
            let started = Instant::now();
            let result = ops
                .list(&adm::local_part(&path))
                .map(|items| items.iter().map(|i| i.entry(&path)).collect())
                .map_err(|f| f.message(lang));
            let took = started.elapsed();
            if tx
                .send(Msg::Listed {
                    generation,
                    path,
                    result,
                    took,
                })
                .is_ok()
            {
                ctx.request_repaint();
            }
        });
        true
    }

    /// MOD-21: a folder under root's one, for the tree and the columns.
    pub(super) fn ui_admin_sub(&mut self, ctx: &egui::Context, path: &Path) -> bool {
        if !adm::is(path) {
            return false;
        }
        let ops = self.ui_admin_ops();
        let (generation, tx, ctx, lang) = (self.generation, self.tx.clone(), ctx.clone(), self.lang);
        let path = path.to_owned();
        std::thread::spawn(move || {
            let result = ops
                .list(&adm::local_part(&path))
                .map(|items| items.iter().map(|i| i.entry(&path)).collect())
                .map_err(|f| f.message(lang));
            if tx.send(Msg::Sub { generation, path, result }).is_ok() {
                ctx.request_repaint();
            }
        });
        true
    }

    // ---- names and the path bar ----

    /// VIRT-02, WIN-06: «/ (administrador)» for the root, else the folder's name.
    pub(super) fn ui_admin_name(&self, path: &Path) -> Option<String> {
        if !adm::is(path) {
            return None;
        }
        Some(if adm::is_root(path) {
            self.t("/ (administrador)").to_string()
        } else {
            adm::file_name(path)
        })
    }

    /// PATH-08, ADM-20: «Administrador» with a padlock, leading to
    /// `admin:///`, then one step for each folder.
    pub(super) fn ui_admin_crumbs(&self) -> Option<Vec<Crumb>> {
        if !self.ui_admin_here() {
            return None;
        }
        let mut out = vec![Crumb {
            label: self.t("Administrador").to_string(),
            path: adm::to_admin(Path::new("/")),
            icon: Some("lock"),
        }];
        let mut at = PathBuf::from("/");
        for part in adm::local_part(&self.path).components().skip(1) {
            at.push(part);
            out.push(Crumb {
                label: part.as_os_str().to_string_lossy().into_owned(),
                path: adm::to_admin(&at),
                icon: None,
            });
        }
        Some(out)
    }

    /// PAN-04, WIN-27: up from root's folder stays in root's folders;
    /// `Some(None)` at its root. `None` elsewhere.
    pub(super) fn ui_admin_up(&self) -> Option<Option<PathBuf>> {
        self.ui_admin_here().then(|| adm::parent(&self.path))
    }

    /// ADM-20, WIN-97: `admin:///ruta` typed in the path bar (or given to
    /// the program) goes there; nothing is mounted first.
    pub(super) fn ui_admin_typed(&mut self, ctx: &egui::Context, typed: &str) -> bool {
        if !typed.starts_with("admin:") {
            return false;
        }
        match adm::from_url(typed).filter(|p| adm::is(p)) {
            Some(path) if elev::SUPPORTED => self.go(ctx, path),
            Some(_) => self.not_yet(),
            None => self.note = Some(format!("{typed}: {}", self.t("Ese nombre no vale."))),
        }
        true
    }

    // ---- what the window asks for ----

    /// The acts of the window that are done otherwise in root's folders
    /// (ADM-21 to 31). `None` when it was done here.
    pub(super) fn ui_admin_take(&mut self, ctx: &egui::Context, act: super::Act) -> Option<super::Act> {
        use super::Act as A;
        if let A::RenameTo { path, name } = &act {
            if adm::is(path) {
                self.ui_admin_rename(ctx, path.clone(), name);
                return None;
            }
        }
        if !self.ui_admin_here() {
            return Some(act);
        }
        match act {
            // PAN-25: files open as read-only copies; folders as always.
            A::Open(e) if !e.is_dir => {
                let files = if self.selection.contains(&e.path) {
                    self.selected().into_iter().filter(|e| !e.is_dir).map(|e| e.path).collect()
                } else {
                    vec![e.path]
                };
                self.ui_admin_copies(ctx, files, false);
                None
            }
            A::OpenSelected | A::OpenInTabs => {
                let tabs = matches!(act, A::OpenInTabs);
                let picked = self.selected();
                let (dirs, files): (Vec<Entry>, Vec<Entry>) = picked.into_iter().partition(|e| e.is_dir);
                self.ui_admin_copies(ctx, files.into_iter().map(|e| e.path).collect(), false);
                match dirs.as_slice() {
                    [one] if !tabs => self.go(ctx, one.path.clone()),
                    _ => dirs.into_iter().for_each(|d| self.new_tab(ctx, d.path, false)),
                }
                None
            }
            // ADM-24, PAN-85, PAN-86: no trash; deleting always asks.
            A::TrashSelected | A::DeleteForGood => {
                let paths: Vec<PathBuf> = self.selected().into_iter().map(|e| e.path).collect();
                if !paths.is_empty() {
                    self.confirm_delete = Some(paths);
                }
                None
            }
            // PAN-87: the paths without `admin://`.
            A::CopyPaths => {
                let paths: Vec<String> = self
                    .selected()
                    .iter()
                    .map(|e| adm::local_part(&e.path).to_string_lossy().into_owned())
                    .collect();
                ctx.copy_text(paths.join("\n"));
                None
            }
            A::Copy | A::Cut => {
                self.ui_admin_clip(matches!(act, A::Cut));
                None
            }
            A::NewFolder | A::NewFile => {
                self.ui_admin_create(ctx, matches!(act, A::NewFolder));
                None
            }
            // PAN-80: several at once would be the batch rename (PAN-96).
            A::Rename if self.selection.len() > 1 => {
                self.note = Some(self.t(NOT_HERE).to_string());
                None
            }
            A::Link => {
                self.note = Some(self.t(NOT_HERE).to_string());
                None
            }
            // PAN-27: Space previews a copy of one file.
            A::UiMedia(ui_media::Act::Open) => {
                let one = self
                    .selection
                    .current()
                    .map(Path::to_path_buf)
                    .filter(|c| self.selection.contains(c))
                    .or_else(|| self.selected().first().map(|e| e.path.clone()));
                let file = one.filter(|p| self.shown.iter().any(|e| &e.path == p && !e.is_dir));
                if let Some(file) = file {
                    self.ui_admin_copies(ctx, vec![file], true);
                }
                None
            }
            other => Some(other),
        }
    }

    /// OPS-50: Luna keeps what was copied; the system's clipboard gets the
    /// URLs as text, which other programs cannot paste as files.
    fn ui_admin_clip(&mut self, cut: bool) {
        let paths: Vec<PathBuf> = self.selected().into_iter().map(|e| e.path).collect();
        if paths.is_empty() {
            return;
        }
        if let Some(system) = &mut self.system_clip {
            let urls: Vec<String> = paths.iter().map(|p| adm::url(p)).collect();
            system.set_text(&urls.join("\n"));
        }
        self.clip = Some(Clip {
            paths,
            cut,
            published: Vec::new(),
        });
    }

    /// OPS-70: a job that touches root's folders goes through the helper,
    /// with the same window (progress, conflicts, problems) and no undo
    /// (OPS-71). `false` for any other job.
    pub(super) fn ui_admin_job(&mut self, ctx: &egui::Context, request: &Request) -> bool {
        let touches = adm::is(&request.dest) || request.sources.iter().chain(&request.exact).any(|p| adm::is(p));
        if !touches {
            return false;
        }
        if !elev::SUPPORTED {
            self.not_yet();
            return true;
        }
        let ops = self.ui_admin_ops();
        let control = Arc::new(Control::default());
        let (ask_tx, asks) = channel::<(Conflict, Sender<Answer>)>();
        let (over_tx, over) = channel();
        let (job, shared, ctx) = (request.clone(), control.clone(), ctx.clone());
        std::thread::spawn(move || {
            let stop = Answer {
                choice: Choice::Cancel,
                for_all: false,
            };
            let local = elev::Local::default();
            let out = adm::run(&job, &shared, &*ops, &local, &mut |conflict| {
                let (reply, answer) = channel();
                if ask_tx.send((conflict.clone(), reply)).is_err() {
                    return stop;
                }
                ctx.request_repaint();
                answer.recv().unwrap_or(stop)
            });
            let _ = over_tx.send(out);
            ctx.request_repaint();
        });
        self.jobs.push(Running {
            request: request.clone(),
            purpose: Purpose::Admin,
            control,
            started: Instant::now(),
            asks,
            over,
        });
        true
    }

    /// OPS-54, OPS-55: with root's files on either side, dropping copies
    /// (moves with Shift); never a link, the trash, a star or a tag.
    /// `false` when no root's file is involved.
    pub(super) fn ui_admin_dropped(&mut self, ctx: &egui::Context, paths: &[PathBuf], folder: &Path, modifiers: egui::Modifiers) -> bool {
        if !adm::is(folder) && !paths.iter().any(|p| adm::is(p)) {
            return false;
        }
        let to_trash = self.trash.as_deref().is_some_and(|t| folder.starts_with(t));
        if to_trash || (!adm::is(folder) && !folder.is_dir()) {
            return true; // a virtual place, the trash, the bookmarks
        }
        let request = Request {
            kind: if modifiers.shift { Kind::Move } else { Kind::Copy },
            sources: paths.to_vec(),
            dest: folder.to_owned(),
            lang: self.lang,
            exact: Vec::new(),
        };
        self.start_job(ctx, request, Purpose::Admin);
        true
    }

    /// ADM-31: a new folder or empty file, made on a thread; once there it
    /// is selected with its name ready to be typed over.
    fn ui_admin_create(&mut self, ctx: &egui::Context, folder: bool) {
        if self.error.is_some() || self.search.results.is_some() {
            return;
        }
        let ops = self.ui_admin_ops();
        let (at, tx, ctx, lang) = (self.path.clone(), self.ui_admin.tx.clone(), ctx.clone(), self.lang);
        std::thread::spawn(move || {
            let base = tr(lang, if folder { "Nueva carpeta" } else { "Archivo nuevo.txt" });
            let name = adm::free_name(&*ops, &at, base, lang);
            let local = adm::local_part(&at).join(&name);
            let made = if folder { ops.make_dir(&local) } else { ops.make_file(&local) };
            let result = made.map(|()| adm::join(&at, std::ffi::OsStr::new(&name)));
            if tx.send(Done::Made { at, folder, result }).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    /// MOD-53, ADM-11: renamed on a thread, never over another; not undone.
    fn ui_admin_rename(&mut self, ctx: &egui::Context, path: PathBuf, typed: &str) {
        let name = typed.trim();
        if name.is_empty() || name == adm::file_name(&path) {
            return;
        }
        if !adm::valid_name(name) {
            self.note = Some(self.t("Ese nombre no vale.").to_string());
            return;
        }
        let Some(at) = adm::parent(&path) else { return };
        let ops = self.ui_admin_ops();
        let (tx, ctx, name) = (self.ui_admin.tx.clone(), ctx.clone(), name.to_string());
        std::thread::spawn(move || {
            let from = adm::local_part(&path);
            let to = from.with_file_name(&name);
            let result = ops.rename(&from, &to).map(|()| adm::join(&at, std::ffi::OsStr::new(&name)));
            if tx.send(Done::Renamed { at, from: path, result }).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    // ---- opening (ADM-30, PAN-25, PAN-27) ----

    /// Copies `files` (root's) to a private folder, read only, on a thread.
    fn ui_admin_copies(&mut self, ctx: &egui::Context, files: Vec<PathBuf>, preview: bool) {
        if files.is_empty() {
            return;
        }
        self.note = Some(match files.as_slice() {
            [one] => self.t("Copiando «%1» para abrirlo…").replace("%1", &adm::file_name(one)),
            many => self.t("Copiando %1 archivos para abrirlos…").replace("%1", &many.len().to_string()),
        });
        // The tests keep the copies in their own folder.
        let root = match &self.fake_bin {
            Some(_) => self.settings_file.as_deref().and_then(Path::parent).map(|d| d.join("copias")),
            None => luna_platform::private::members_root(),
        };
        let ops = self.ui_admin_ops();
        let (tx, ctx, lang) = (self.ui_admin.tx.clone(), ctx.clone(), self.lang);
        std::thread::spawn(move || {
            let (mut copies, mut errors) = (Vec::new(), Vec::new());
            match root.and_then(|r| luna_platform::private::private_folder(&r).ok()) {
                None => errors.push(tr(lang, "No hay sitio para la copia temporal.").to_string()),
                Some(dir) => {
                    for file in &files {
                        match elev::read_only_copy(&*ops, &adm::local_part(file), &dir) {
                            Ok(copy) => copies.push(copy),
                            Err(f) => errors.push(format!("«{}»: {}", adm::file_name(file), f.message(lang))),
                        }
                    }
                }
            }
            if tx.send(Done::Copies { copies, errors, preview }).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    /// The copies are there: opened with their applications (never noted
    /// in Recientes, VIRT-08), or the one previewed.
    fn ui_admin_opened(&mut self, ctx: &egui::Context, copies: Vec<PathBuf>, errors: Vec<String>, preview: bool) {
        if !errors.is_empty() {
            self.ui_admin.message = Some(errors.join("\n"));
        }
        if copies.is_empty() {
            self.note = None;
            return;
        }
        self.note = Some(
            self.t("Abierto como copia de solo lectura: lo que cambies no llega a la carpeta de administrador.")
                .to_string(),
        );
        if preview {
            self.ui_media_preview_copy(ctx, Entry::read(&copies[0]));
            return;
        }
        for copy in copies {
            if self.fake_bin.is_some() {
                self.opened.push(copy); // a test starts nothing
            } else if let Err(err) = luna_platform::open(&copy) {
                let name = copy.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.note = Some(format!("{} «{name}»: {err}", self.t("No se pudo abrir")));
            }
        }
    }

    // ---- keys, menus, the button ----

    /// ADM-23: in root's folders the shortcuts of what needs a local path
    /// (terminal, Properties, bookmarks) only say so. Never takes the keys.
    pub(super) fn ui_admin_keys(&mut self, ctx: &egui::Context) -> bool {
        if !self.ui_admin_here() || ctx.text_edit_focused() || self.renaming.is_some() {
            return false;
        }
        let blocked = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::SHIFT, Key::F4) || i.consume_key(egui::Modifiers::ALT, Key::Enter) || i.consume_key(egui::Modifiers::COMMAND, Key::D)
        });
        if blocked {
            self.note = Some(self.t(NOT_HERE).to_string());
        }
        false
    }

    /// OPS-82, ADM-21: the whole menu of the items of root's folder.
    /// `false` elsewhere.
    pub(super) fn ui_admin_item_menu(&mut self, ui: &mut egui::Ui, e: &Entry) -> bool {
        if !self.ui_admin_here() {
            return false;
        }
        let picked = self.ui_admin_menu_selection();
        let one = picked.len() == 1;
        let all_dirs = picked.iter().all(|p| p.is_dir);
        let no_dirs = picked.iter().all(|p| !p.is_dir);
        if all_dirs {
            if self.menu_row(ui, "open", self.t("Abrir"), "Intro", true) {
                self.acts.push(super::Act::OpenSelected);
            }
            if self.menu_row(ui, "newtab", self.t("Abrir en pestaña nueva"), "Ctrl+Intro", true) {
                self.acts.push(super::Act::OpenInTabs);
            }
            if one && self.menu_row(ui, "split", self.t("Abrir en el otro panel"), "", true) {
                self.acts.push(super::Act::OpenInOther(e.path.clone()));
            }
        } else if no_dirs {
            if self.menu_row(ui, "open", self.t("Abrir una copia de solo lectura"), "", true) {
                self.acts.push(super::Act::UiAdmin(Act::Copies { preview: false }));
            }
            if one && self.menu_row(ui, "info", self.t("Vista previa"), "Espacio", true) {
                self.acts.push(super::Act::UiAdmin(Act::Copies { preview: true }));
            }
        }
        self.menu_line(ui);
        if self.menu_row(ui, "cut", self.t("Cortar"), "Ctrl+X", true) {
            self.acts.push(super::Act::Cut);
        }
        if self.menu_row(ui, "copy", self.t("Copiar"), "Ctrl+C", true) {
            self.acts.push(super::Act::Copy);
        }
        if one && all_dirs {
            let files = self.clip.is_some() || self.system_clip.as_mut().is_some_and(|clip| !clip.files().is_empty());
            if self.menu_row(ui, "paste", self.t("Pegar dentro"), "", files) {
                self.acts.push(super::Act::PasteInto);
            }
        }
        if self.menu_row(ui, "crumbs", self.t("Copiar ruta"), "Ctrl+Mayús+C", true) {
            self.acts.push(super::Act::CopyPaths);
        }
        self.menu_line(ui);
        self.ui_open_copy_to_menu(ui, picked.iter().map(|p| p.path.clone()).collect());
        self.menu_line(ui);
        if one && self.menu_row(ui, "edit", self.t("Renombrar…"), "F2", true) {
            self.acts.push(super::Act::Rename);
        }
        if self.menu_row(ui, "cancel", self.t("Eliminar definitivamente"), "Mayús+Supr", true) {
            self.acts.push(super::Act::DeleteForGood);
        }
        true
    }

    /// The selection while a menu is drawn: the items shown are out of
    /// their place then, and are looked for in what was listed.
    fn ui_admin_menu_selection(&self) -> Vec<Entry> {
        if !self.shown.is_empty() {
            return self.selected();
        }
        let mut out: Vec<Entry> = Vec::new();
        for e in self.listed.iter().chain(self.subs.values().flatten()) {
            if self.selection.contains(&e.path) && !out.iter().any(|o| o.path == e.path) {
                out.push(e.clone());
            }
        }
        out
    }

    /// MNU-38 (OPS-81, row 8): «Abrir como administrador» for one local
    /// folder, not in a server, the trash or a virtual place.
    pub(super) fn ui_admin_item_rows(&mut self, ui: &mut egui::Ui, e: &Entry) {
        if !elev::SUPPORTED || self.selection.len() != 1 || !e.is_dir || !self.ui_admin_can(&e.path) {
            return;
        }
        if self.menu_row(ui, "lock", self.t("Abrir como administrador"), "", true) {
            self.acts.push(super::Act::UiAdmin(Act::Enter(e.path.clone())));
        }
    }

    /// Can this folder be opened as administrator? A local one, not in the
    /// trash, a server or a virtual place.
    fn ui_admin_can(&self, path: &Path) -> bool {
        path.is_absolute()
            && !adm::is(path)
            && !self.in_trash()
            && !self.trash.as_deref().is_some_and(|t| path.starts_with(t))
            && !self.ui_places_virtual_here()
            && !self.ui_remote_is_remote(path)
    }

    /// ADM-22: the whole menu of the empty part of root's folder. `false`
    /// elsewhere.
    pub(super) fn ui_admin_folder_menu(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.ui_admin_here() {
            return false;
        }
        self.undo_rows(ui);
        self.menu_line(ui);
        let here = self.error.is_none();
        if self.menu_row(ui, "newfolder", self.t("Nueva carpeta"), "Ctrl+Mayús+N", here) {
            self.acts.push(super::Act::NewFolder);
        }
        if self.menu_row(ui, "file", self.t("Nuevo archivo vacío"), "", here) {
            self.acts.push(super::Act::NewFile);
        }
        let files = self.clip.is_some() || self.system_clip.as_mut().is_some_and(|clip| !clip.files().is_empty());
        if self.menu_row(ui, "paste", self.t("Pegar"), "Ctrl+V", here && files) {
            self.acts.push(super::Act::Paste);
        }
        self.menu_line(ui);
        if self.menu_row(ui, "copy", self.t("Copiar ruta de la carpeta"), "", true) {
            ui.ctx().copy_text(adm::local_part(&self.path).to_string_lossy().into_owned());
        }
        if self.menu_row(ui, "refresh", self.t("Actualizar"), "F5", true) {
            self.acts.push(super::Act::Reload);
        }
        if self.menu_row(ui, "unlock", self.t("Salir del modo administrador"), "", true) {
            self.acts.push(super::Act::UiAdmin(Act::Leave));
        }
        if self.menu_row(ui, "check", self.t("Seleccionar todo"), "Ctrl+A", true) {
            self.acts.push(super::Act::SelectAll);
        }
        self.ui_places_folder_menu(ui); // the view's own rows (grouping)
        true
    }

    /// OPS-83: «Abrir como administrador» in the menu of a local folder.
    pub(super) fn ui_admin_folder_rows(&mut self, ui: &mut egui::Ui) {
        if !elev::SUPPORTED || self.error.is_some() || !self.ui_admin_can(&self.path.clone()) {
            return;
        }
        if self.menu_row(ui, "lock", self.t("Abrir como administrador"), "", true) {
            self.acts.push(super::Act::UiAdmin(Act::Enter(self.path.clone())));
        }
    }

    /// PAN-51, ADM-19: under the message of a folder that failed, centred
    /// 24 px below the middle: «Abrir como administrador» for a local one
    /// that cannot be read or entered; «Volver a intentarlo» for root's.
    pub(super) fn ui_admin_button(&mut self, ui: &mut egui::Ui, area: Rect) {
        if !elev::SUPPORTED || self.error.is_none() {
            return;
        }
        let text = if self.ui_admin_here() {
            "Volver a intentarlo"
        } else {
            let path = self.path.clone();
            let known = self.ui_admin.locked.as_ref().filter(|(p, _)| *p == path).map(|(_, l)| *l);
            let locked = known.unwrap_or_else(|| {
                let locked = self.ui_admin_can(&path) && elev::locked(&path);
                self.ui_admin.locked = Some((path, locked));
                locked
            });
            if !locked {
                return;
            }
            "Abrir como administrador"
        };
        let label = self.t(text);
        // The icon at the left, then the text, as Luna's QPushButton.
        let size = vec2(self.galley(ui.painter(), label, self.ui_text(), Color32::WHITE, PLAIN).size().x + 52.0, 30.0);
        let rect = Rect::from_center_size(pos2(area.center().x, area.center().y + 24.0 + size.y / 2.0), size);
        let resp = ui.interact(rect, egui::Id::unique("luna-boton-administrador"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let t = &self.theme;
        let p = ui.painter();
        let fill = if resp.hovered() { t.muted } else { t.bg_light };
        p.rect_filled(rect, look::radius_small(), c(fill));
        p.rect_stroke(rect, look::radius_small(), Stroke::new(1.0, c(t.muted)), egui::StrokeKind::Inside);
        let icon = if self.ui_admin_here() { "refresh" } else { "lock" };
        lineicons::paint(
            p,
            Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(14.0, 14.0)),
            icon,
            c(t.fg),
        );
        self.text(
            p,
            pos2(rect.left() + 32.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            self.ui_text(),
            c(t.fg),
            PLAIN,
        );
        if resp.clicked() {
            let act = if self.ui_admin_here() { Act::Retry } else { Act::Enter(self.path.clone()) };
            self.acts.push(super::Act::UiAdmin(act));
        }
    }

    /// ADM-30: what went wrong making the copies to open (title «Abrir»).
    pub(super) fn ui_admin_windows(&mut self, ctx: &egui::Context) {
        let Some(text) = self.ui_admin.message.clone() else { return };
        let mut close = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter) || i.consume_key(egui::Modifiers::NONE, Key::Escape));
        egui::Window::new(self.t("Abrir"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(self.dialog_frame())
            .show(ctx, |ui| {
                self.dialog_style(ui);
                ui.set_max_width(480.0);
                ui.label(text);
                ui.add_space(8.0);
                if ui.button(self.t("Aceptar")).clicked() {
                    close = true;
                }
            });
        if close {
            self.ui_admin.message = None;
        }
    }
}
