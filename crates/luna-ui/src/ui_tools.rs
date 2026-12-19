//! Archives, GnuPG, git, image tools, comparing the panels and own actions (ARC, GPG, GIT, PAN-93, CMP, ACT).
//!
//! Part of `App` (see `app.rs`): what this file keeps is in [`State`], what
//! it does later in the frame is an [`Act`], and the window calls the
//! `ui_tools_*` functions below at the places their names say.
//!
//! What these tools do is worked out in luna-core; here are the menus, the
//! dialogs, and the threads they run in. **Every other program is started
//! through [`Runner`]**, the one door: in the tests it lets git through
//! (with the user's own git settings kept out) and only writes down
//! everything else — gpg, magick, 7z, lazygit, a terminal, the user's
//! actions — without starting it. git's own part (marks, status bar, the
//! submenu and its windows) is in `ui_tools_git.rs`.

use super::*;
use luna_core::archive::{self, Pack};
use luna_core::gpg::{self, Gpg, Protect};
use luna_core::proc::{self as run, Cmd, Output, RunError};
use luna_core::{actions, compare, images};
use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;

#[path = "ui_tools_git.rs"]
mod git_part;
pub(super) use git_part::GitAct;

#[cfg(test)]
#[path = "ui_tools_tests.rs"]
mod tests;

/// `%1`, `%2`… of a text filled with `values` (luna-core keeps its own to itself).
pub(super) fn fill(text: &str, values: &[&str]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let digit = chars.peek().and_then(|d| d.to_digit(10)).filter(|d| ch == '%' && (1..=9).contains(d));
        match digit.and_then(|d| values.get(d as usize - 1)) {
            Some(value) => {
                out.push_str(value);
                chars.next();
            }
            None => out.push(ch),
        }
    }
    out
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// GPG-03: a password while a dialog holds it. Its bytes are written over
/// when it goes, and it never prints.
#[derive(Default)]
pub(super) struct Secret(pub(super) String);

impl Drop for Secret {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.fill(0);
        std::hint::black_box(&bytes);
    }
}

// ───────────────────────────── the one door ─────────────────────────────

/// What starts other programs, for every thread of this file. With `test`
/// (the folder of a test) only git is started, told to read no settings of
/// the user's; every command, started or not, is written in `log` as the
/// program and its arguments, so that a test can see what was asked.
/// Passwords never go in a command (they go down its input), so never here.
#[derive(Clone)]
pub(super) struct Runner {
    test: Option<PathBuf>,
    pub(super) log: Arc<Mutex<Vec<String>>>,
}

/// What a test sees instead of a program it may not start.
const NOT_IN_TESTS: &str = "no se ejecuta en las pruebas";

impl Runner {
    fn write_down(&self, line: String) {
        if let Ok(mut log) = self.log.lock() {
            log.push(line);
        }
    }

    fn line(cmd: &Cmd) -> String {
        std::iter::once(cmd.program.to_string_lossy().into_owned())
            .chain(cmd.argv())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// May this be started? Everything in the real window; only git in a test.
    fn allowed(&self, cmd: &Cmd) -> bool {
        self.test.is_none() || cmd.program == "git"
    }

    /// In a test, git reads neither the user's settings nor the system's.
    fn prepared(&self, cmd: &Cmd) -> Cmd {
        let Some(dir) = &self.test else { return cmd.clone() };
        let home = dir.join("casa");
        let _ = std::fs::create_dir_all(&home);
        let mut cmd = cmd.clone();
        for (k, v) in [
            ("HOME", home.to_string_lossy().as_ref()),
            ("XDG_CONFIG_HOME", home.to_string_lossy().as_ref()),
            ("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" }),
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_AUTHOR_NAME", "Luna"),
            ("GIT_AUTHOR_EMAIL", "luna@example.org"),
            ("GIT_COMMITTER_NAME", "Luna"),
            ("GIT_COMMITTER_EMAIL", "luna@example.org"),
        ] {
            cmd = cmd.env(k, v);
        }
        cmd
    }

    /// Runs `cmd` to its end (see `proc::run`). Off the window's thread.
    pub(super) fn run(&self, cmd: &Cmd, stdin: Option<Vec<u8>>, timeout: Option<Duration>, control: Option<&Control>) -> Result<Output, RunError> {
        self.write_down(Runner::line(cmd));
        if !self.allowed(cmd) {
            return Err(RunError::Io(NOT_IN_TESTS.into()));
        }
        run::run(&self.prepared(cmd), stdin, timeout, control)
    }

    /// Starts `cmd` and does not wait for it (a terminal, lazygit).
    pub(super) fn start(&self, cmd: &Cmd) -> Result<(), String> {
        self.write_down(Runner::line(cmd));
        if !self.allowed(cmd) {
            return Ok(());
        }
        let null = std::process::Stdio::null;
        let mut child = self.prepared(cmd).spawn(null(), null(), null()).map_err(|e| match e {
            RunError::Missing(p) => p,
            RunError::Io(e) => e,
        })?;
        // Waited for on a thread of its own, so that it leaves nothing behind.
        std::thread::spawn(move || drop(child.wait()));
        Ok(())
    }

    /// For what starts its own program inside luna-core (gpg, 7z): `what`
    /// is written down, and the answer says whether it may go ahead.
    pub(super) fn task(&self, what: String) -> bool {
        self.write_down(what);
        self.test.is_none()
    }
}

// ───────────────────────────── state ─────────────────────────────

/// A thread of this file at work. The ones `shown` have a row in the list
/// of jobs (OPS-07), with their progress and a button to stop them.
struct Busy {
    id: u64,
    title: String,
    control: Arc<Control>,
    started: Instant,
    shown: bool,
}

/// What a thread sends back when it is over.
pub(super) enum Done {
    Packed(archive::Outcome),
    Extracted(Vec<archive::Outcome>),
    Encrypted(Result<PathBuf, String>),
    NeedsPass {
        file: PathBuf,
        needs: bool,
    },
    Decrypted(Result<gpg::Decrypted, String>),
    Keys(Vec<gpg::Key>),
    /// The status bar's text after making or importing a key.
    KeyMade(Result<String, String>),
    Images {
        task: images::Task,
        outcome: images::Outcome,
    },
    /// An own action ended: what to say, if anything (ACT-08).
    Action(Option<String>),
    Compared(Vec<compare::Row>),
    Git(git_part::GitDone),
}

/// «Comprimir…» (ARC-20).
struct CompressAsk {
    sources: Vec<PathBuf>,
    folder: PathBuf,
    pack: Pack,
}

/// «Extraer en…»: the folder is written, there is no folder chooser here.
struct ExtractAsk {
    archives: Vec<PathBuf>,
    folder: String,
    focus: bool,
}

/// «Comprimir y cifrar…» (GPG-12 to 14).
struct EncryptAsk {
    sources: Vec<PathBuf>,
    folder: PathBuf,
    heading: String,
    name: String,
    by_password: bool,
    password: Secret,
    repeat: Secret,
    show: bool,
    /// `None` until the keys are asked for, the first time «personas» is chosen.
    keys: Option<Vec<gpg::Key>>,
    loading_keys: bool,
    ticked: HashSet<String>,
    sign_with: Option<String>,
    error: Option<String>,
    focus: bool,
}

/// «Crear mi par de claves» (GPG-31).
struct KeyAsk {
    name: String,
    email: String,
    password: Secret,
    repeat: Secret,
    focus: bool,
}

/// GPG-20: «Contraseña de «X»:».
struct PassAsk {
    file: PathBuf,
    password: Secret,
    focus: bool,
}

/// The window «Comparar «A» con «B»» (CMP).
struct CompareWin {
    a: PathBuf,
    b: PathBuf,
    rows: Option<Vec<compare::Row>>,
    hidden: bool,
    show_same: bool,
    /// The rows that can be copied start ticked; these were unticked.
    unticked: HashSet<String>,
    /// The copies under way, one per direction (CMP-07).
    copying: Vec<Arc<Control>>,
}

/// What this part of the window remembers (`App::ui_tools`).
pub(super) struct State {
    tx: Sender<(u64, Done)>,
    rx: Receiver<(u64, Done)>,
    next_id: u64,
    busy: Vec<Busy>,
    log: Arc<Mutex<Vec<String>>>,
    gpg: Option<bool>,
    images: Option<bool>,
    /// Of the signs the tools' texts use, those the interface font cannot
    /// draw (found once): they are written another way.
    missing: Option<Vec<char>>,
    compress: Option<CompressAsk>,
    extract_to: Option<ExtractAsk>,
    encrypt: Option<EncryptAsk>,
    new_key: Option<KeyAsk>,
    import_key: Option<ExtractAsk>,
    passphrase: Option<PassAsk>,
    /// GPG-26: the files of «Descifrar aquí», one after another.
    decrypting: VecDeque<PathBuf>,
    /// ACT-01: what the actions folder held, and when it was read.
    actions: Option<(Instant, Vec<actions::Action>)>,
    compare: Option<CompareWin>,
    pub(super) git: git_part::GitState,
}

impl Default for State {
    fn default() -> State {
        let (tx, rx) = channel();
        State {
            tx,
            rx,
            next_id: 0,
            busy: Vec::new(),
            log: Arc::default(),
            gpg: None,
            images: None,
            missing: None,
            compress: None,
            extract_to: None,
            encrypt: None,
            new_key: None,
            import_key: None,
            passphrase: None,
            decrypting: VecDeque::new(),
            actions: None,
            compare: None,
            git: Default::default(),
        }
    }
}

/// What was asked for while drawing, done at the end of the frame.
pub(super) enum Act {
    Compress,
    ExtractHere,
    ExtractTo,
    Encrypt,
    Decrypt,
    Image(images::Task),
    RunAction(actions::Action),
    OpenActions,
    Compare,
    Git(GitAct),
}

impl App {
    /// At the end of the frame, for each act asked for.
    pub(super) fn ui_tools_act(&mut self, ctx: &egui::Context, act: Act) {
        let picked: Vec<PathBuf> = self.selected().into_iter().map(|e| e.path).collect();
        match act {
            Act::Compress if !picked.is_empty() => {
                self.ui_tools.compress = Some(CompressAsk {
                    sources: picked,
                    folder: self.path.clone(),
                    pack: Pack::Zip,
                });
            }
            Act::ExtractHere => {
                let folder = self.path.clone();
                self.tools_extract(ctx, self.archives_of(&picked), folder);
            }
            Act::ExtractTo => {
                let start = self.other_path().unwrap_or(&self.path).to_string_lossy().into_owned();
                self.ui_tools.extract_to = Some(ExtractAsk {
                    archives: self.archives_of(&picked),
                    folder: start,
                    focus: true,
                });
            }
            Act::Encrypt if !picked.is_empty() => self.open_encrypt(picked),
            Act::Decrypt => {
                let files = picked.into_iter().filter(|p| gpg::is_encrypted_name(&name_of(p)) && p.is_file());
                self.ui_tools.decrypting.extend(files);
                self.next_decrypt(ctx);
            }
            Act::Image(task) => self.tools_images(ctx, picked, task),
            Act::RunAction(action) => self.tools_action(ctx, action, picked),
            Act::OpenActions => self.open_actions_folder(),
            Act::Compare => self.open_compare(ctx),
            Act::Git(act) => self.git_act(ctx, act),
            Act::Compress | Act::Encrypt => {}
        }
    }

    /// The runner for a new thread (see [`Runner`]).
    fn runner(&self) -> Runner {
        Runner {
            test: self
                .fake_bin
                .as_ref()
                .map(|bin| bin.dir.parent().map_or_else(|| bin.dir.clone(), Path::to_path_buf)),
            log: self.ui_tools.log.clone(),
        }
    }

    /// Every thread of this file starts here. `title` is its row in the list
    /// of jobs when `shown`; `work` runs on the thread and its answer comes
    /// back to `ui_tools_poll`.
    fn tools_spawn(&mut self, ctx: &egui::Context, title: String, shown: bool, work: impl FnOnce(&Runner, &Control) -> Done + Send + 'static) -> u64 {
        let id = self.ui_tools.next_id;
        self.ui_tools.next_id += 1;
        let control = Arc::new(Control::default());
        let (runner, tx, ctx, shared) = (self.runner(), self.ui_tools.tx.clone(), ctx.clone(), control.clone());
        std::thread::spawn(move || {
            let done = work(&runner, &shared);
            if tx.send((id, done)).is_ok() {
                ctx.request_repaint();
            }
        });
        self.ui_tools.busy.push(Busy {
            id,
            title,
            control,
            started: Instant::now(),
            shown,
        });
        id
    }

    /// The control of a thread still at work, to stop it.
    fn tools_control(&self, id: u64) -> Option<Arc<Control>> {
        self.ui_tools.busy.iter().find(|b| b.id == id).map(|b| b.control.clone())
    }

    /// The text with the signs the font has no drawing for written another way.
    pub(super) fn drawable(&self, text: &str) -> String {
        let missing = self.ui_tools.missing.as_deref().unwrap_or(&[]);
        let mut out = String::with_capacity(text.len());
        for ch in text.chars() {
            if !missing.contains(&ch) {
                out.push(ch);
                continue;
            }
            out.push_str(match ch {
                '←' => "<-",
                '→' => "->",
                '↑' => "+",
                '↓' => "-",
                '⚠' => "!",
                _ => "",
            });
        }
        out
    }

    /// At the start of each frame: what worker threads have sent.
    pub(super) fn ui_tools_poll(&mut self, ctx: &egui::Context) {
        if self.ui_tools.missing.is_none() {
            let font = FontId::proportional(self.ui_text());
            let missing = ctx.fonts_mut(|f| ['←', '→', '↑', '↓', '⚠', '🔒'].into_iter().filter(|ch| !f.has_glyph(&font, *ch)).collect());
            self.ui_tools.missing = Some(missing);
        }
        while let Ok((id, done)) = self.ui_tools.rx.try_recv() {
            self.ui_tools.busy.retain(|b| b.id != id);
            self.tools_done(ctx, id, done);
        }
        if self.ui_tools.busy.iter().any(|b| b.shown) {
            ctx.request_repaint_after(Duration::from_millis(100)); // the bars move
        }
        // CMP-07: once every copy of the comparison is over, it compares again.
        let jobs: Vec<Arc<Control>> = self.jobs.iter().map(|j| j.control.clone()).collect();
        if let Some(win) = &mut self.ui_tools.compare {
            if !win.copying.is_empty() && !win.copying.iter().any(|c| jobs.iter().any(|j| Arc::ptr_eq(c, j))) {
                win.copying.clear();
                self.start_compare(ctx);
            }
        }
        self.git_poll(ctx);
    }

    fn tools_done(&mut self, ctx: &egui::Context, id: u64, done: Done) {
        match done {
            Done::Packed(out) => {
                self.note = Some(archive::pack_status(Some(&out), self.lang));
                if !out.errors.is_empty() {
                    self.problems = out.errors.clone();
                }
                self.made(ctx, out.created.into_iter().collect());
            }
            Done::Extracted(outs) => {
                // ARC-23: the folder is selected even when something failed.
                self.note = Some(archive::extract_status(outs.last(), self.lang));
                let errors: Vec<String> = outs.iter().flat_map(|o| o.errors.clone()).collect();
                if !errors.is_empty() {
                    self.problems = errors;
                }
                self.made(ctx, outs.into_iter().filter_map(|o| o.created).collect());
            }
            Done::Encrypted(result) => match result {
                Ok(path) => {
                    self.note = Some(gpg::encrypted_text(&path, self.lang));
                    self.made(ctx, vec![path]);
                }
                Err(e) => self.note = Some(e),
            },
            Done::NeedsPass { file, needs } => {
                if needs {
                    self.ui_tools.passphrase = Some(PassAsk {
                        file,
                        password: Secret::default(),
                        focus: true,
                    });
                } else {
                    self.start_decrypt(ctx, file, None);
                }
            }
            Done::Decrypted(result) => {
                match result {
                    Ok(done) => {
                        self.note = Some(self.drawable(&gpg::decrypted_text(&done, self.lang)));
                        self.made(ctx, vec![done.path]);
                    }
                    Err(e) => self.note = Some(e),
                }
                self.next_decrypt(ctx);
            }
            Done::Keys(keys) => {
                if let Some(ask) = &mut self.ui_tools.encrypt {
                    // GPG-13: what was ticked stays ticked; at first, your own.
                    if ask.keys.is_none() {
                        ask.ticked = keys.iter().filter(|k| gpg::ticked_at_start(k)).map(|k| k.fingerprint.clone()).collect();
                        ask.sign_with = keys.iter().find(|k| k.own).map(|k| k.fingerprint.clone());
                    }
                    ask.ticked.retain(|f| keys.iter().any(|k| &k.fingerprint == f && k.valid));
                    ask.keys = Some(keys);
                    ask.loading_keys = false;
                }
            }
            Done::KeyMade(result) => {
                self.note = Some(result.unwrap_or_else(|e| e));
                if self.ui_tools.encrypt.as_ref().is_some_and(|a| a.keys.is_some()) {
                    self.load_keys(ctx);
                }
            }
            Done::Images { task, outcome } => {
                self.note = Some(images::status(task, &outcome, self.lang));
                self.made(ctx, outcome.created);
            }
            Done::Action(said) => {
                if let Some(said) = said {
                    self.note = Some(said);
                }
                self.reload(ctx);
            }
            Done::Compared(rows) => {
                if let Some(win) = &mut self.ui_tools.compare {
                    win.rows = Some(rows);
                }
            }
            Done::Git(done) => self.git_done(ctx, id, done),
        }
    }

    /// What a tool made in this folder is selected once it is listed, and
    /// every panel is listed again.
    fn made(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        self.select_after = paths.into_iter().filter(|p| p.parent() == Some(self.path.as_path())).collect();
        self.reload(ctx);
        self.each_other(|app| app.refresh(ctx));
    }

    /// Is a job of this file in the list of jobs?
    pub(super) fn ui_tools_has_jobs(&self) -> bool {
        self.ui_tools.busy.iter().any(|b| b.shown)
    }

    /// OPS-07: the rows of this file's jobs, as the copies have them.
    pub(super) fn ui_tools_job_rows(&mut self, ui: &mut egui::Ui) {
        let mut cancel = None;
        for b in self.ui_tools.busy.iter().filter(|b| b.shown) {
            if self.job_row(ui, &b.title, &b.control.progress(), b.started) {
                cancel = Some(b.control.clone());
            }
        }
        if let Some(control) = cancel {
            control.cancel();
        }
    }

    /// Before the keys of the window. `true` when a dialog of this file is
    /// open and the keys are its own.
    pub(super) fn ui_tools_keys(&mut self, _ctx: &egui::Context) -> bool {
        let s = &self.ui_tools;
        s.compress.is_some()
            || s.extract_to.is_some()
            || s.encrypt.is_some()
            || s.new_key.is_some()
            || s.import_key.is_some()
            || s.passphrase.is_some()
            || self.git_keys()
    }

    // ---- menus ----

    /// A submenu of the item and folder menus, its text where the others
    /// have theirs.
    fn tools_submenu(&mut self, ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut App, &mut egui::Ui)) {
        ui.spacing_mut().button_padding = vec2(10.0, 6.0);
        ui.menu_button(self.menu_text(label), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            add(self, ui)
        });
    }

    /// Is the item an archive «Extraer aquí» takes (ARC-22)?
    fn is_archive(e: &Entry) -> bool {
        !e.is_dir && archive::is_archive_mime(kind::mime(e))
    }

    fn archives_of(&self, paths: &[PathBuf]) -> Vec<PathBuf> {
        self.shown
            .iter()
            .filter(|e| paths.contains(&e.path) && App::is_archive(e))
            .map(|e| e.path.clone())
            .collect()
    }

    /// GPG-01: is there a gpg? Asked once. The tests always have one: what
    /// it is asked is written down and never run.
    fn gpg_here(&mut self) -> bool {
        let test = self.fake_bin.is_some();
        *self.ui_tools.gpg.get_or_insert_with(|| test || gpg::installed())
    }

    /// MNU-32: is there a `magick`? As with gpg.
    fn images_here(&mut self) -> bool {
        let test = self.fake_bin.is_some();
        *self.ui_tools.images.get_or_insert_with(|| test || images::installed())
    }

    /// Rows for the menu of the selection; `e` is the item under the pointer.
    /// MNU-13, 14: «Imagen ▸» and «Acciones ▸», at the end of the rows
    /// that open.
    pub(super) fn ui_tools_item_open_rows(&mut self, ui: &mut egui::Ui, e: &Entry) {
        let picked = self.menu_selection(e);
        let here = !self.in_trash();
        // MNU-32: all of them images ImageMagick takes.
        if here && picked.iter().all(|e| !e.is_dir && images::editable(kind::mime(e))) && self.images_here() {
            let n = picked.len();
            self.tools_submenu(ui, self.t("Imagen"), |app, ui| app.image_menu(ui, n));
        }
        // ACT-05: always there.
        let types: Vec<(String, bool)> = picked.iter().map(|e| (kind::mime(e).to_string(), e.is_dir)).collect();
        self.tools_submenu(ui, actions::menu_texts(self.lang)[0], |app, ui| app.actions_menu(ui, &types));
    }

    /// MNU-23 to 26: extract, compress, decrypt, compress and encrypt.
    pub(super) fn ui_tools_item_file_rows(&mut self, ui: &mut egui::Ui, e: &Entry) {
        let picked = self.menu_selection(e);
        let here = !self.in_trash();
        if here && picked.iter().any(App::is_archive) {
            if self.menu_row(ui, "folder", self.t("Extraer aquí"), "", true) {
                self.acts.push(super::Act::UiTools(Act::ExtractHere));
            }
            if self.menu_row(ui, "folder", self.t("Extraer en…"), "", true) {
                self.acts.push(super::Act::UiTools(Act::ExtractTo));
            }
        }
        if self.menu_row(ui, "file", self.t("Comprimir…"), "", here) {
            self.acts.push(super::Act::UiTools(Act::Compress));
        }
        if here && self.gpg_here() {
            if picked.iter().any(|e| !e.is_dir && gpg::is_encrypted_name(&e.display_name())) && self.menu_row(ui, "open", self.t("Descifrar aquí"), "", true) {
                self.acts.push(super::Act::UiTools(Act::Decrypt));
            }
            if self.menu_row(ui, "file", self.t("Comprimir y cifrar…"), "", true) {
                self.acts.push(super::Act::UiTools(Act::Encrypt));
            }
        }
    }

    /// MNU-36: a line and «Git ▸», inside a repository.
    pub(super) fn ui_tools_item_git(&mut self, ui: &mut egui::Ui, e: &Entry) {
        if !self.in_trash() {
            let picked = self.menu_selection(e);
            self.git_item_menu(ui, &picked);
        }
    }

    /// The selection while a view is drawn: the view holds `shown` meanwhile,
    /// so it is looked for in what was listed (with the item itself when
    /// it is deeper, in the tree or the columns).
    fn menu_selection(&self, e: &Entry) -> Vec<Entry> {
        let mut picked: Vec<Entry> = self.selection.entries(&self.listed).cloned().collect();
        if !picked.iter().any(|p| p.path == e.path) {
            picked.push(e.clone());
        }
        picked
    }

    /// Rows for the menu of the folder's empty space.
    pub(super) fn ui_tools_folder_menu(&mut self, ui: &mut egui::Ui) {
        self.menu_line(ui);
        if self.menu_row(ui, "split", self.t("Comparar con el otro panel…"), "", self.can_compare()) {
            self.acts.push(super::Act::UiTools(Act::Compare));
        }
        if !self.in_trash() && self.error.is_none() {
            self.git_folder_menu(ui);
        }
    }

    /// The dialogs and windows of this file, over the rest.
    pub(super) fn ui_tools_windows(&mut self, ctx: &egui::Context) {
        self.compress_dialog(ctx);
        self.extract_to_dialog(ctx);
        self.encrypt_dialog(ctx);
        self.new_key_dialog(ctx);
        self.import_key_dialog(ctx);
        self.passphrase_dialog(ctx);
        self.compare_window(ctx);
        self.git_windows(ctx);
    }

    // ---- a few pieces the dialogs share ----

    /// A dialog's title.
    fn heading(&self, ui: &mut egui::Ui, text: &str) {
        ui.label(RichText::new(text).size(self.scaled(15.0)).strong());
        ui.add_space(4.0);
    }

    /// Intro and Esc while a dialog is open: `Some(true)` to accept, `Some(false)` to cancel.
    fn dialog_keys(ctx: &egui::Context, enter: bool) -> Option<bool> {
        ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                Some(false)
            } else if enter && i.consume_key(egui::Modifiers::NONE, Key::Enter) {
                Some(true)
            } else {
                None
            }
        })
    }

    /// A text field of a dialog, which takes the focus when `focus` says so.
    fn field(ui: &mut egui::Ui, text: &mut String, id: &str, password: bool, focus: &mut bool) -> Response {
        let resp = ui.add(
            egui::TextEdit::singleline(text)
                .id(egui::Id::unique(("herramientas", id)))
                .password(password)
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(focus) {
            resp.request_focus();
        }
        resp
    }

    /// GPG-03: what egui remembers of a password field (its undo keeps the
    /// text) is forgotten with the dialog.
    fn forget_field(ctx: &egui::Context, id: &str) {
        ctx.data_mut(|d| d.remove::<egui::text_edit::TextEditState>(egui::Id::unique(("herramientas", id))));
    }

    // ---- compress and extract (ARC-20 to 23) ----

    fn compress_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.ui_tools.compress.take() else { return };
        let mut answer = App::dialog_keys(ctx, true);
        let question = archive::pack_question(&ask.sources, &ask.folder, self.lang);
        egui::Modal::new(egui::Id::unique("comprimir")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(380.0);
            self.heading(ui, self.t("Comprimir"));
            ui.label(question);
            ui.add_space(4.0);
            for pack in Pack::ALL {
                ui.radio_value(&mut ask.pack, pack, pack.extension());
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.t("Comprimir")).clicked() {
                    answer = Some(true);
                }
                if ui.button(self.t("Cancelar")).clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => self.tools_compress(ctx, ask),
            Some(false) => {}
            None => self.ui_tools.compress = Some(ask),
        }
    }

    fn tools_compress(&mut self, ctx: &egui::Context, ask: CompressAsk) {
        let lang = self.lang;
        self.note = Some(archive::pack_status(None, lang));
        let title = format!(
            "{} {}",
            archive::pack_status(None, lang),
            archive::pack_base_name(&ask.sources, &ask.folder, lang)
        );
        self.tools_spawn(ctx, title, true, move |runner, control| {
            // `.7z` goes through the program 7z, which luna-core starts.
            if ask.pack == Pack::SevenZ && !runner.task(format!("7z a {}", ask.folder.display())) {
                return Done::Packed(archive::Outcome {
                    errors: vec![NOT_IN_TESTS.into()],
                    ..Default::default()
                });
            }
            Done::Packed(archive::compress(&ask.sources, &ask.folder, ask.pack, lang, control))
        });
    }

    /// ARC-22, ARC-23: each archive into a folder of its own in `into`.
    fn tools_extract(&mut self, ctx: &egui::Context, archives: Vec<PathBuf>, into: PathBuf) {
        if archives.is_empty() {
            return;
        }
        let lang = self.lang;
        self.note = Some(archive::extract_status(None, lang));
        let title = format!("{} {}", archive::extract_status(None, lang), name_of(&archives[0]));
        self.tools_spawn(ctx, title, true, move |runner, control| {
            let mut outs = Vec::new();
            for a in &archives {
                if control.cancelled() {
                    break;
                }
                let external = matches!(archive::Format::of_file(a), Some(archive::Format::SevenZ | archive::Format::Rar));
                if external && !runner.task(format!("7z x {}", a.display())) {
                    outs.push(archive::Outcome {
                        errors: vec![NOT_IN_TESTS.into()],
                        ..Default::default()
                    });
                    continue;
                }
                outs.push(archive::extract(a, &into, lang, control));
            }
            Done::Extracted(outs)
        });
    }

    fn extract_to_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.ui_tools.extract_to.take() else { return };
        let mut answer = App::dialog_keys(ctx, true);
        egui::Modal::new(egui::Id::unique("extraer en")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(460.0);
            self.heading(ui, self.t("Extraer en…"));
            ui.label(self.t("Carpeta:"));
            App::field(ui, &mut ask.folder, "extraer", false, &mut ask.focus);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.t("Extraer")).clicked() {
                    answer = Some(true);
                }
                if ui.button(self.t("Cancelar")).clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                let typed = PathBuf::from(ask.folder.trim());
                match std::fs::canonicalize(&typed) {
                    Ok(folder) if folder.is_dir() => self.tools_extract(ctx, ask.archives, folder),
                    _ => {
                        self.note = Some(format!("{}: {}", self.t("No existe la carpeta"), typed.display()));
                        self.ui_tools.extract_to = Some(ask);
                    }
                }
            }
            Some(false) => {}
            None => self.ui_tools.extract_to = Some(ask),
        }
    }

    // ---- GnuPG (GPG-10 to 32) ----

    fn open_encrypt(&mut self, sources: Vec<PathBuf>) {
        let names: Vec<(String, bool)> = sources.iter().map(|p| (name_of(p), p.is_dir())).collect();
        let plain: Vec<String> = names.iter().map(|n| n.0.clone()).collect();
        self.ui_tools.encrypt = Some(EncryptAsk {
            heading: gpg::encrypt_heading(&plain, self.lang),
            name: gpg::encrypted_name(&names, self.lang),
            folder: self.path.clone(),
            sources,
            by_password: true,
            password: Secret::default(),
            repeat: Secret::default(),
            show: false,
            keys: None,
            loading_keys: false,
            ticked: HashSet::new(),
            sign_with: None,
            error: None,
            focus: true,
        });
    }

    /// GPG-30: the keys, on a thread (each question may take ten seconds).
    fn load_keys(&mut self, ctx: &egui::Context) {
        if let Some(ask) = &mut self.ui_tools.encrypt {
            ask.loading_keys = true;
        }
        self.tools_spawn(ctx, String::new(), false, |runner, _| {
            if !runner.task("gpg --list-keys".into()) {
                return Done::Keys(Vec::new());
            }
            Done::Keys(Gpg::default().keys())
        });
    }

    fn encrypt_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.ui_tools.encrypt.take() else { return };
        let mut answer = App::dialog_keys(ctx, false);
        let (mut want_keys, mut new_key, mut import) = (false, false, false);
        let lang = self.lang;
        egui::Modal::new(egui::Id::unique("cifrar")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(528.0);
            self.heading(ui, &ask.heading);
            ui.label(self.t("Guardar como:"));
            let mut focus = std::mem::take(&mut ask.focus);
            App::field(ui, &mut ask.name, "cifrar-nombre", false, &mut focus);
            ui.add_space(6.0);
            ui.radio_value(&mut ask.by_password, true, self.t("Con una contraseña"));
            ui.add_enabled_ui(ask.by_password, |ui| {
                ui.indent("contraseña", |ui| {
                    ui.label(self.t("Contraseña:"));
                    App::field(ui, &mut ask.password.0, "cifrar-contraseña", !ask.show, &mut false);
                    ui.label(self.t("Repítela:"));
                    App::field(ui, &mut ask.repeat.0, "cifrar-repetida", !ask.show, &mut false);
                    ui.checkbox(&mut ask.show, self.t("Mostrar"));
                    ui.label(
                        RichText::new(self.t("Cifrado AES-256. Quien tenga la contraseña podrá abrirlo (también con Kleopatra o gpg)."))
                            .color(c(self.theme.fg_dim)),
                    );
                });
            });
            if ui
                .radio_value(&mut ask.by_password, false, self.t("Para estas personas (con sus claves públicas)"))
                .clicked()
                && ask.keys.is_none()
            {
                want_keys = !ask.loading_keys;
            }
            ui.add_enabled_ui(!ask.by_password, |ui| {
                ui.indent("claves", |ui| {
                    egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| match &ask.keys {
                        None if ask.loading_keys => drop(ui.label(self.t("Cargando…"))),
                        None => {}
                        Some(keys) if keys.is_empty() => drop(ui.label(gpg::no_keys_text(lang))),
                        Some(keys) => {
                            for k in keys {
                                let mut on = ask.ticked.contains(&k.fingerprint);
                                if ui.add_enabled(k.valid, egui::Checkbox::new(&mut on, gpg::key_label(k, lang))).changed() {
                                    if on {
                                        ask.ticked.insert(k.fingerprint.clone());
                                    } else {
                                        ask.ticked.remove(&k.fingerprint);
                                    }
                                }
                            }
                        }
                    });
                    let own: Vec<&gpg::Key> = ask.keys.iter().flatten().filter(|k| k.own).collect();
                    ui.horizontal(|ui| {
                        ui.label(self.t("Firmar con mi clave:"));
                        let shown = own
                            .iter()
                            .find(|k| Some(&k.fingerprint) == ask.sign_with.as_ref())
                            .map(|k| gpg::key_label(k, lang))
                            .unwrap_or_else(|| "—".to_string());
                        ui.add_enabled_ui(!own.is_empty(), |ui| {
                            egui::ComboBox::from_id_salt("firmar").selected_text(shown).show_ui(ui, |ui| {
                                ui.selectable_value(&mut ask.sign_with, None, "—");
                                for k in &own {
                                    ui.selectable_value(&mut ask.sign_with, Some(k.fingerprint.clone()), gpg::key_label(k, lang));
                                }
                            });
                        });
                    });
                    ui.horizontal(|ui| {
                        import = ui.button(self.t("Importar clave…")).clicked();
                        new_key = ui.button(self.t("Crear mi par de claves…")).clicked();
                    });
                });
            });
            if let Some(error) = &ask.error {
                ui.label(RichText::new(error).color(c(self.theme.red)));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.t("Cifrar")).clicked() {
                    answer = Some(true);
                }
                if ui.button(self.t("Cancelar")).clicked() {
                    answer = Some(false);
                }
            });
        });
        if want_keys {
            self.ui_tools.encrypt = Some(ask);
            self.load_keys(ctx);
            return;
        }
        if new_key {
            self.ui_tools.new_key = Some(KeyAsk {
                name: std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default(),
                email: String::new(),
                password: Secret::default(),
                repeat: Secret::default(),
                focus: true,
            });
        }
        if import {
            let picked = self.selected().into_iter().find(|e| !e.is_dir).map(|e| e.path.to_string_lossy().into_owned());
            self.ui_tools.import_key = Some(ExtractAsk {
                archives: Vec::new(),
                folder: picked.unwrap_or_default(),
                focus: true,
            });
        }
        match answer {
            Some(true) => {
                let recipients: Vec<String> = ask
                    .keys
                    .iter()
                    .flatten()
                    .filter(|k| k.valid && ask.ticked.contains(&k.fingerprint))
                    .map(|k| k.fingerprint.clone())
                    .collect();
                let password = ask.by_password.then_some((ask.password.0.as_str(), ask.repeat.0.as_str()));
                match gpg::check_encrypt_form(&ask.name, password, recipients.len()) {
                    Ok(()) => {
                        let protect = if ask.by_password {
                            Protect::Password(ask.password.0.clone())
                        } else {
                            Protect::Keys {
                                recipients,
                                sign_with: ask
                                    .sign_with
                                    .clone()
                                    .filter(|f| ask.keys.iter().flatten().any(|k| k.own && &k.fingerprint == f)),
                            }
                        };
                        self.tools_encrypt(ctx, &ask, protect);
                        App::forget_encrypt_fields(ctx);
                    }
                    Err(e) => {
                        let text = e.text(lang);
                        ask.error = (!text.is_empty()).then(|| text.to_string());
                        self.ui_tools.encrypt = Some(ask);
                    }
                }
            }
            Some(false) => App::forget_encrypt_fields(ctx),
            None => self.ui_tools.encrypt = Some(ask),
        }
    }

    fn forget_encrypt_fields(ctx: &egui::Context) {
        App::forget_field(ctx, "cifrar-contraseña");
        App::forget_field(ctx, "cifrar-repetida");
    }

    fn tools_encrypt(&mut self, ctx: &egui::Context, ask: &EncryptAsk, protect: Protect) {
        let (sources, folder, name, lang) = (ask.sources.clone(), ask.folder.clone(), ask.name.trim().to_string(), self.lang);
        let title = format!("{} {}", self.t("Cifrando"), name);
        self.tools_spawn(ctx, title, true, move |runner, control| {
            let protect = protect; // dropped, password and all, when the thread ends
            if !runner.task(format!("gpg --encrypt {}", folder.join(&name).display())) {
                return Done::Encrypted(Err(NOT_IN_TESTS.into()));
            }
            Done::Encrypted(Gpg::default().encrypt(&sources, &folder, &name, &protect, lang, control))
        });
    }

    /// GPG-26: the next file of «Descifrar aquí»; first, whether it asks
    /// for a password (GPG-20).
    fn next_decrypt(&mut self, ctx: &egui::Context) {
        let waiting = self.ui_tools.passphrase.is_some() || self.ui_tools.busy.iter().any(|b| b.title.starts_with(self.t("Descifrando")));
        if waiting {
            return;
        }
        let Some(file) = self.ui_tools.decrypting.pop_front() else { return };
        let title = format!("{} {}", self.t("Descifrando"), name_of(&file));
        self.tools_spawn(ctx, title, false, move |runner, _| {
            let needs = runner.task(format!("gpg --list-packets {}", file.display())) && Gpg::default().needs_passphrase(&file);
            Done::NeedsPass { file, needs }
        });
    }

    fn start_decrypt(&mut self, ctx: &egui::Context, file: PathBuf, password: Option<Secret>) {
        let lang = self.lang;
        let title = format!("{} {}", self.t("Descifrando"), name_of(&file));
        self.tools_spawn(ctx, title, true, move |runner, control| {
            if !runner.task(format!("gpg --decrypt {}", file.display())) {
                return Done::Decrypted(Err(NOT_IN_TESTS.into()));
            }
            let password = password; // written over when the thread ends
            Done::Decrypted(Gpg::default().decrypt(&file, password.as_ref().map(|p| p.0.as_str()), lang, control))
        });
    }

    fn passphrase_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.ui_tools.passphrase.take() else { return };
        let mut answer = App::dialog_keys(ctx, true);
        let question = gpg::passphrase_question(&name_of(&ask.file), self.lang);
        egui::Modal::new(egui::Id::unique("contraseña")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(400.0);
            self.heading(ui, self.t("Descifrar"));
            ui.label(question);
            App::field(ui, &mut ask.password.0, "descifrar", true, &mut ask.focus);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.t("Descifrar")).clicked() {
                    answer = Some(true);
                }
                if ui.button(self.t("Cancelar")).clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            // GPG-20: cancelled or empty, nothing.
            Some(true) if !ask.password.0.is_empty() => {
                App::forget_field(ctx, "descifrar");
                let password = std::mem::take(&mut ask.password);
                self.start_decrypt(ctx, ask.file.clone(), Some(password));
            }
            Some(_) => {
                App::forget_field(ctx, "descifrar");
                self.next_decrypt(ctx);
            }
            None => self.ui_tools.passphrase = Some(ask),
        }
    }

    fn new_key_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.ui_tools.new_key.take() else { return };
        let mut answer = App::dialog_keys(ctx, false);
        egui::Modal::new(egui::Id::unique("crear clave")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(400.0);
            self.heading(ui, self.t("Crear mi par de claves"));
            ui.label(self.t("Nombre:"));
            App::field(ui, &mut ask.name, "clave-nombre", false, &mut ask.focus);
            ui.label(self.t("Correo:"));
            App::field(ui, &mut ask.email, "clave-correo", false, &mut false);
            ui.label(self.t("Contraseña:"));
            App::field(ui, &mut ask.password.0, "clave-contraseña", true, &mut false);
            ui.label(self.t("Repítela:"));
            App::field(ui, &mut ask.repeat.0, "clave-repetida", true, &mut false);
            ui.add_space(8.0);
            let ok = gpg::check_new_key_form(&ask.name, &ask.password.0, &ask.repeat.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(ok, egui::Button::new(self.t("Crear"))).clicked() {
                    answer = Some(true);
                }
                if ui.button(self.t("Cancelar")).clicked() {
                    answer = Some(false);
                }
            });
        });
        let forget = |ctx: &egui::Context| {
            App::forget_field(ctx, "clave-contraseña");
            App::forget_field(ctx, "clave-repetida");
        };
        match answer {
            Some(true) => {
                forget(ctx);
                let (name, email, password, lang) = (ask.name.clone(), ask.email.clone(), std::mem::take(&mut ask.password), self.lang);
                self.tools_spawn(ctx, self.t("Creando la clave…").to_string(), false, move |runner, _| {
                    if !runner.task(format!("gpg --quick-generate-key {name}")) {
                        return Done::KeyMade(Err(NOT_IN_TESTS.into()));
                    }
                    Done::KeyMade(Gpg::default().generate_key(&name, &email, &password.0, lang))
                });
            }
            Some(false) => forget(ctx),
            None => self.ui_tools.new_key = Some(ask),
        }
    }

    /// GPG-32, with the file written: there is no file chooser here.
    fn import_key_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.ui_tools.import_key.take() else { return };
        let mut answer = App::dialog_keys(ctx, true);
        egui::Modal::new(egui::Id::unique("importar clave")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(460.0);
            self.heading(ui, self.t("Importar clave pública"));
            ui.label(format!("{} ({})", self.t("Archivo:"), gpg::KEY_FILE_PATTERNS.join(" ")));
            App::field(ui, &mut ask.folder, "importar", false, &mut ask.focus);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.t("Importar")).clicked() {
                    answer = Some(true);
                }
                if ui.button(self.t("Cancelar")).clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                let (file, lang) = (PathBuf::from(ask.folder.trim()), self.lang);
                self.tools_spawn(ctx, String::new(), false, move |runner, _| {
                    if !runner.task(format!("gpg --import {}", file.display())) {
                        return Done::KeyMade(Err(NOT_IN_TESTS.into()));
                    }
                    Done::KeyMade(Gpg::default().import_key(&file, lang))
                });
            }
            Some(false) => {}
            None => self.ui_tools.import_key = Some(ask),
        }
    }

    // ---- images (PAN-93, PAN-94, MNU-32) ----

    fn image_menu(&mut self, ui: &mut egui::Ui, n: usize) {
        let act = |t| super::Act::UiTools(Act::Image(t));
        if self.menu_row(ui, "redo", &images::turn_label(true, n, self.lang), "", true) {
            self.acts.push(act(images::Task::Turn(true)));
        }
        if self.menu_row(ui, "undo", &images::turn_label(false, n, self.lang), "", true) {
            self.acts.push(act(images::Task::Turn(false)));
        }
        self.menu_line(ui);
        self.tools_submenu(ui, self.t("Reducir tamaño (copia)"), |app, ui| {
            for s in images::Shrink::ALL {
                if app.menu_row(ui, "", s.label(app.lang), "", true) {
                    app.acts.push(act(images::Task::Shrink(s)));
                }
            }
        });
        self.tools_submenu(ui, self.t("Convertir a (copia)"), |app, ui| {
            for f in images::Format::ALL {
                if app.menu_row(ui, "", f.name(), "", true) {
                    app.acts.push(act(images::Task::Convert(f)));
                }
            }
        });
    }

    /// PAN-93: one command at a time, through the runner (as `images::run`
    /// does it, which starts magick by itself).
    fn tools_images(&mut self, ctx: &egui::Context, files: Vec<PathBuf>, task: images::Task) {
        if files.is_empty() {
            return;
        }
        let title = format!("{} ({})", self.t("Imagen"), files.len());
        self.tools_spawn(ctx, title, true, move |runner, control| {
            let mut outcome = images::Outcome::default();
            for file in &files {
                if control.cancelled() {
                    break;
                }
                let folder = file.parent().unwrap_or(Path::new("")).to_path_buf();
                let Some((cmd, copy)) = images::plan(file, task, &|name| std::fs::symlink_metadata(folder.join(name)).is_ok()) else {
                    continue; // already of that format
                };
                match runner.run(&cmd, None, None, Some(control)) {
                    Ok(out) if out.ok() => {
                        outcome.done += 1;
                        outcome.created.extend(copy);
                    }
                    Ok(out) => {
                        if let Some(copy) = copy {
                            let _ = std::fs::remove_file(copy);
                        }
                        outcome.failed += usize::from(!out.cancelled);
                    }
                    Err(RunError::Missing(_)) => {
                        outcome.missing = true;
                        break;
                    }
                    Err(RunError::Io(_)) => outcome.failed += 1,
                }
            }
            Done::Images { task, outcome }
        });
    }

    // ---- own actions (ACT-01 to 08) ----

    /// ACT-01: the folder of actions: the user's, or the test's own.
    fn actions_dir(&self) -> Option<PathBuf> {
        match &self.fake_bin {
            Some(bin) => bin.dir.parent().map(|base| base.join("acciones")),
            None => luna_platform::private::actions_folder(),
        }
    }

    /// ACT-01: read again each time the menu opens (here: when what was read
    /// is more than a second old, since the menu is drawn in every frame).
    fn current_actions(&mut self) -> Vec<actions::Action> {
        if let Some((when, list)) = &self.ui_tools.actions {
            if when.elapsed() < Duration::from_secs(1) {
                return list.clone();
            }
        }
        let list = match self.actions_dir() {
            Some(dir) => {
                let _ = actions::ensure_folder(&dir); // ACT-02
                actions::discover(&dir, self.lang)
            }
            None => Vec::new(),
        };
        self.ui_tools.actions = Some((Instant::now(), list.clone()));
        list
    }

    fn actions_menu(&mut self, ui: &mut egui::Ui, types: &[(String, bool)]) {
        let all = self.current_actions();
        let types: Vec<(&str, bool)> = types.iter().map(|(m, d)| (m.as_str(), *d)).collect();
        let fit = actions::for_selection(&all, &types);
        let [_, none, open] = actions::menu_texts(self.lang);
        if fit.is_empty() {
            self.menu_row(ui, "", none, "", false);
        }
        for action in fit {
            if self.menu_row(ui, "terminal", &action.name, "", true) {
                self.acts.push(super::Act::UiTools(Act::RunAction(action.clone())));
            }
        }
        self.menu_line(ui);
        if self.menu_row(ui, "folder", open, "", true) {
            self.acts.push(super::Act::UiTools(Act::OpenActions));
        }
    }

    /// ACT-06 to 08: in the folder shown, with the selection as arguments.
    fn tools_action(&mut self, ctx: &egui::Context, action: actions::Action, paths: Vec<PathBuf>) {
        let (folder, terminal, lang) = (self.path.clone(), self.settings.text("terminal/command"), self.lang);
        self.tools_spawn(ctx, action.name.clone(), false, move |runner, _| {
            let said = match actions::command(&action, &paths, &folder, &terminal, cfg!(windows)) {
                Some(cmd) => actions::failure_text(&action, &runner.run(&cmd, None, None, None), lang),
                None => Some(fill(tr(lang, "No se pudo abrir el terminal para «%1»"), &[&action.name])),
            };
            // In a test nothing ran, and that is no failure to tell.
            Done::Action(said.filter(|_| runner.test.is_none()))
        });
    }

    fn open_actions_folder(&mut self) {
        let Some(dir) = self.actions_dir() else { return };
        let _ = actions::ensure_folder(&dir);
        if self.fake_bin.is_some() {
            self.opened.push(dir);
        } else if let Err(e) = luna_platform::open(&dir) {
            self.note = Some(format!("{} «{}»: {e}", self.t("No se pudo abrir"), dir.display()));
        }
    }

    // ---- comparing the two panels (CMP-01 to 07) ----

    /// CMP-01: split, two different folders, neither the trash.
    fn can_compare(&self) -> bool {
        let Some(other) = self.other_path() else { return false };
        let special = |p: &Path| self.trash.as_deref().is_some_and(|t| p.starts_with(t));
        compare::can_compare(self.is_split(), &self.path, other, special(&self.path), special(other))
    }

    fn open_compare(&mut self, ctx: &egui::Context) {
        if !self.can_compare() {
            return;
        }
        let Some(b) = self.other_path().map(Path::to_path_buf) else { return };
        self.ui_tools.compare = Some(CompareWin {
            a: self.path.clone(),
            b,
            rows: None,
            hidden: false,
            show_same: false,
            unticked: HashSet::new(),
            copying: Vec::new(),
        });
        self.start_compare(ctx);
    }

    fn start_compare(&mut self, ctx: &egui::Context) {
        let Some(win) = &mut self.ui_tools.compare else { return };
        win.rows = None;
        let (a, b, hidden, lang) = (win.a.clone(), win.b.clone(), win.hidden, self.lang);
        self.tools_spawn(ctx, String::new(), false, move |_, control| {
            Done::Compared(compare::compare(&a, &b, hidden, lang, control))
        });
    }

    fn compare_window(&mut self, ctx: &egui::Context) {
        let Some(mut win) = self.ui_tools.compare.take() else { return };
        let lang = self.lang;
        let (na, nb) = compare::names(&win.a, &win.b);
        let mut open = true;
        let (mut again, mut close) = (false, false);
        let mut copy: Vec<compare::Direction> = Vec::new();
        let t = self.theme.clone();
        let role = |r: &str| match r {
            "green" => c(t.green),
            "yellow" => c(t.yellow),
            "red" => c(t.red),
            _ => c(t.fg_dim),
        };
        egui::Window::new(compare::title(&win.a, &win.b, lang))
            .id(egui::Id::unique("comparar"))
            .open(&mut open)
            .collapsible(false)
            .default_size([900.0, 620.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut win.hidden, self.t("Incluir archivos ocultos")).changed() {
                        again = true;
                    }
                    ui.checkbox(&mut win.show_same, self.t("Mostrar también los iguales"));
                    if ui.button(self.t("Comparar de nuevo")).clicked() {
                        again = true;
                    }
                });
                ui.separator();
                let rows = win.rows.clone().unwrap_or_default();
                let shown = compare::visible(&rows, win.show_same);
                egui::ScrollArea::vertical()
                    .max_height(ui.available_height() - 90.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("filas").striped(true).num_columns(5).show(ui, |ui| {
                            ui.label("");
                            ui.strong(self.t("Archivo"));
                            ui.strong(&na);
                            ui.strong(&nb);
                            ui.strong(self.t("Diferencia"));
                            ui.end_row();
                            for row in shown {
                                if row.copyable() {
                                    let mut on = !win.unticked.contains(&row.path);
                                    if ui.checkbox(&mut on, "").on_hover_text(row.label()).changed() {
                                        if on {
                                            win.unticked.remove(&row.path);
                                        } else {
                                            win.unticked.insert(row.path.clone());
                                        }
                                    }
                                } else {
                                    ui.label("");
                                }
                                ui.label(row.label());
                                ui.label(compare::side_text(row.a.as_ref(), lang, self.size_iec));
                                ui.label(compare::side_text(row.b.as_ref(), lang, self.size_iec));
                                let color = role(row.state.colour_role().unwrap_or(""));
                                let resp = ui.label(RichText::new(row.state.text(&na, &nb, lang)).color(color));
                                if let Some(hint) = row.state.hint(lang) {
                                    resp.on_hover_text(hint);
                                }
                                ui.end_row();
                            }
                        });
                    });
                ui.separator();
                ui.label(compare::summary(win.rows.as_deref(), &na, &nb, lang));
                ui.label(RichText::new(compare::note(lang)).color(c(t.fg_dim)));
                let free = win.copying.is_empty() && win.rows.is_some();
                let ticked = |r: &compare::Row| !win.unticked.contains(&r.path);
                let any = |d| !compare::plan(&win.a, &win.b, &rows, &ticked, d).is_empty();
                let (to_a, to_b) = (any(compare::Direction::ToA), any(compare::Direction::ToB));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            free && to_a,
                            egui::Button::new(self.drawable(&compare::button_text(Some(compare::Direction::ToA), &na, &nb, lang))),
                        )
                        .clicked()
                    {
                        copy.push(compare::Direction::ToA);
                    }
                    if ui
                        .add_enabled(
                            free && to_b,
                            egui::Button::new(self.drawable(&compare::button_text(Some(compare::Direction::ToB), &na, &nb, lang))),
                        )
                        .clicked()
                    {
                        copy.push(compare::Direction::ToB);
                    }
                    if ui
                        .add_enabled(
                            free && (to_a || to_b),
                            egui::Button::new(self.drawable(&compare::button_text(None, &na, &nb, lang))),
                        )
                        .clicked()
                    {
                        copy.extend([compare::Direction::ToA, compare::Direction::ToB]);
                    }
                    close = ui.button(self.t("Cerrar")).clicked();
                });
            });
        for direction in copy {
            let rows = win.rows.clone().unwrap_or_default();
            let pairs = compare::plan(&win.a, &win.b, &rows, &|r| !win.unticked.contains(&r.path), direction);
            if pairs.is_empty() {
                continue;
            }
            // CMP-07: one job per direction, as any copy (OPS-02).
            self.start_job(ctx, compare::request(&pairs, lang), Purpose::Plain);
            if let Some(job) = self.jobs.last() {
                win.copying.push(job.control.clone());
            }
        }
        if !open || close {
            // CMP-07: both panels are listed again.
            self.reload(ctx);
            self.each_other(|app| app.refresh(ctx));
            return;
        }
        self.ui_tools.compare = Some(win);
        if again {
            self.start_compare(ctx);
        }
    }
}
