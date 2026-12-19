//! Remote servers and the network (REM, DSC, the «Red» section of the
//! sidebar, SID-11, SID-12, SID-24, SID-28, WIN-97, PATH-05, PATH-08,
//! CLI-02): «Conectar con un servidor», the questions of `gio mount`, the
//! servers mounted and those found on the network.
//!
//! Part of `App` (see `app.rs`): what this file keeps is in [`State`], what
//! it does later in the frame is an [`Act`], and the window calls the
//! `ui_remote_*` functions below at the places their names say.
//!
//! The servers are mounted by GVFS and browsed as the folders it shows
//! under `/run/user/<uid>/gvfs` (`luna_platform::remote`, Linux only). Each
//! program runs on a thread of its own; a question of `gio mount` comes back
//! here as [`Done::Ask`], and the answer goes to that thread through a
//! channel and from there to the program's standard input, never anywhere
//! else (REM-09). An answer that comes after its connection was given up is
//! dropped. In the tests (`fake_bin`) nothing is started: what would have
//! run is written down in `commands`, and the tests play the threads' part.

use super::*;
use luna_core::discovery::Services;
use luna_core::remote::{self as rem, Form, Kind, Mount, Prompt, Talk};
use luna_platform::remote::{self as gvfs, Connected};

#[cfg(test)]
#[path = "ui_remote_tests.rs"]
mod tests;

/// What the threads of this file send back.
enum Done {
    /// REM-04: the mounts of the listing with that number.
    Mounts(u64, Vec<Mount>),
    /// REM-12: `gio mount` of the connection `id` asks something.
    Ask {
        id: u64,
        prompt: Prompt,
    },
    Connected {
        id: u64,
        result: Connected,
    },
    /// REM-16.
    Unmounted(Result<(), String>),
    /// DSC-01: the servers found now.
    Found(Services),
}

/// A connection under way: one at a time.
struct Connecting {
    id: u64,
    uri: String,
    host: String,
    /// `[user@]host`, for «Contraseña de …».
    who: String,
    /// Where the answers to its questions go; `None` in the tests.
    answer: Option<Sender<Option<String>>>,
    /// The tests' stand-in for the thread's side of the conversation.
    talk: Option<Talk>,
}

/// A question of `gio mount` on screen, and what is being typed.
struct Question {
    id: u64,
    prompt: Prompt,
    text: String,
    fresh: bool,
}

/// «Conectar con un servidor» (REM-20).
struct Dialog {
    form: Form,
    recent: Vec<String>,
    picked: Option<usize>,
    /// The server field asks for the focus in the first frames (a new
    /// window is measured before it is shown).
    fresh: u8,
}

/// What this part of the window remembers (`App::ui_remote`).
pub(super) struct State {
    dialog: Option<Dialog>,
    connecting: Option<Connecting>,
    question: Option<Question>,
    /// A warning: its title and text, with «Aceptar».
    message: Option<(&'static str, String)>,
    pub(super) mounts: Vec<Mount>,
    found: Services,
    /// The listing of the mounts the answer must be for.
    scan: u64,
    /// The volumes of the last listing: when they change, the mounts are
    /// looked at again (SID-32).
    disks_seen: Option<Vec<PathBuf>>,
    started: bool,
    next_id: u64,
    /// CLI-02: addresses given to the program, connected one after another.
    pending: Vec<String>,
    /// REM-01: where GVFS shows its mounts; the tests give one of theirs.
    pub(super) root: Option<PathBuf>,
    /// What the tests would have run, instead of running it.
    pub(super) commands: Vec<Vec<String>>,
    /// What the tests would have written to `gio mount`; a password is
    /// written down as `<contraseña>`.
    pub(super) answers: Vec<String>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
}

impl Default for State {
    fn default() -> State {
        let (tx, rx) = channel();
        State {
            dialog: None,
            connecting: None,
            question: None,
            message: None,
            mounts: Vec::new(),
            found: Services::default(),
            scan: 0,
            disks_seen: None,
            started: false,
            next_id: 0,
            pending: Vec::new(),
            root: None,
            commands: Vec::new(),
            answers: Vec::new(),
            tx,
            rx,
        }
    }
}

/// What was asked for while drawing, done at the end of the frame.
pub(super) enum Act {
    /// REM-07: «Conectar con un servidor».
    Dialog,
    /// REM-08: an address, as typed or found.
    Connect(String),
    /// REM-06, SID-28: «Abrir» of a mount's menu.
    Go(PathBuf),
    /// REM-16; `leave` goes to the personal folder (the eject button).
    Unmount { uri: String, leave: bool },
    /// REM-06: «Añadir a marcadores» keeps the address.
    Bookmark(String),
}

/// CLI-02: an argument that is an address to connect to, not a folder.
pub(super) fn is_address(arg: &Path) -> bool {
    let s = arg.to_string_lossy();
    s.contains("://") && !s.starts_with("file://") && !s.starts_with("admin:")
}

/// A command as the tests write it down: the program and its arguments.
fn line(cmd: &luna_core::proc::Cmd) -> Vec<String> {
    std::iter::once(cmd.name()).chain(cmd.argv()).collect()
}

/// The field of a question: one, so that what it remembers can be wiped.
fn answer_field() -> egui::Id {
    egui::Id::unique("luna-respuesta-gio")
}

/// What a password is written down as in the tests.
const SECRET: &str = "<contraseña>";

impl App {
    /// At the end of the frame, for each act asked for.
    pub(super) fn ui_remote_act(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Dialog => self.ui_remote_open_dialog(ctx),
            Act::Connect(uri) => self.ui_remote_connect(ctx, &uri),
            Act::Go(path) => self.go(ctx, path),
            Act::Unmount { uri, leave } => {
                self.ui_remote_unmount(ctx, uri);
                if leave {
                    if let Some(home) = self.home.clone() {
                        self.go(ctx, home); // SID-24
                    }
                }
            }
            Act::Bookmark(uri) => {
                let file = if self.fake_bin.is_some() {
                    self.settings_file.as_deref().and_then(Path::parent).map(|d| d.join("bookmarks"))
                } else {
                    luna_platform::bookmarks_file()
                };
                if let Some(file) = file {
                    match gvfs::add_bookmark(&file, &uri) {
                        Ok(()) => self.server_bookmarks = luna_platform::server_bookmarks_in(&file),
                        Err(e) => self.note = Some(format!("{}: {e}", self.t("No se pudo añadir el marcador"))),
                    }
                }
            }
        }
    }

    /// CLI-02: addresses given to the program, connected once the window
    /// is up.
    pub(super) fn ui_remote_later(&mut self, addresses: Vec<PathBuf>) {
        self.ui_remote.pending = addresses.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    }

    /// At the start of each frame: what the threads have sent.
    pub(super) fn ui_remote_poll(&mut self, ctx: &egui::Context) {
        let test = self.fake_bin.is_some();
        if !self.ui_remote.started {
            self.ui_remote.started = true;
            if !test {
                self.ui_remote.root = gvfs::gvfs_root();
                if gvfs::SUPPORTED {
                    // DSC-01: one for the whole program.
                    let (tx, ctx) = (self.ui_remote.tx.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        gvfs::discover(|found| {
                            if tx.send(Done::Found(found.clone())).is_ok() {
                                ctx.request_repaint();
                            }
                        })
                    });
                }
            }
        }
        while let Ok(done) = self.ui_remote.rx.try_recv() {
            match done {
                Done::Mounts(scan, list) => {
                    if scan == self.ui_remote.scan {
                        self.ui_remote.mounts = list;
                    }
                }
                Done::Ask { id, prompt } => {
                    if self.ui_remote.connecting.as_ref().is_some_and(|c| c.id == id) {
                        let text = match prompt {
                            Prompt::User => std::env::var("USER").unwrap_or_default(),
                            Prompt::Domain => "WORKGROUP".to_string(),
                            _ => String::new(),
                        };
                        self.ui_remote.question = Some(Question { id, prompt, text, fresh: true });
                    }
                }
                Done::Connected { id, result } => self.ui_remote_connected(ctx, id, result),
                Done::Unmounted(result) => {
                    self.ui_remote_list(ctx);
                    if let Err(e) = result {
                        self.ui_remote.message = Some(("Desconectar", format!("{}{e}", self.t("No se pudo desconectar:\n"))));
                    }
                }
                Done::Found(found) => self.ui_remote.found = found,
            }
        }
        // SID-32: the mounts are looked at again when the volumes change.
        let disks: Vec<PathBuf> = self.disks.iter().map(|d| d.mount.clone()).collect();
        if self.ui_remote.disks_seen.as_ref() != Some(&disks) {
            self.ui_remote.disks_seen = Some(disks);
            self.ui_remote_list(ctx);
        }
        if self.ui_remote.connecting.is_none() && !self.ui_remote.pending.is_empty() {
            let next = self.ui_remote.pending.remove(0);
            self.ui_remote_connect(ctx, &next);
        }
    }

    /// Before the keys of the window. `true` while a dialog of this file is
    /// open and the keys are its own.
    pub(super) fn ui_remote_keys(&mut self, _ctx: &egui::Context) -> bool {
        let s = &self.ui_remote;
        s.dialog.is_some() || s.question.is_some() || s.message.is_some()
    }

    /// The dialogs of this file.
    pub(super) fn ui_remote_windows(&mut self, ctx: &egui::Context) {
        if self.ui_remote.message.is_some() {
            self.ui_remote_message(ctx);
        } else if self.ui_remote.question.is_some() {
            self.ui_remote_question(ctx);
        } else if self.ui_remote.dialog.is_some() {
            self.ui_remote_dialog(ctx);
        }
    }

    /// SID-33: the `avahi-browse` goes with the window.
    pub(super) fn ui_remote_exit(&mut self) {
        if self.fake_bin.is_none() {
            gvfs::stop_discovery();
        }
    }

    /// REM-01, REM-19: is this inside a server? For what is not done there.
    #[allow(dead_code)]
    pub(super) fn ui_remote_is_remote(&self, path: &Path) -> bool {
        self.ui_remote.root.as_deref().is_some_and(|root| rem::is_remote(path, root))
    }

    /// PATH-08: the first step of the path bar in a server is its
    /// description, and leads to its root.
    pub(super) fn ui_remote_crumb(&self, path: &Path) -> Option<String> {
        let root = self.ui_remote.root.as_deref()?;
        if rem::mount_of(path, root).as_deref() != Some(path) {
            return None;
        }
        let known = self.ui_remote.mounts.iter().find(|m| m.path == path);
        let name = path.file_name()?.to_string_lossy();
        Some(known.map_or_else(|| Mount::from_dir(root, &name).label, |m| m.label.clone()))
    }

    // ---- the mounts ----

    /// REM-04: the mounts, listed in another thread; a late answer is dropped.
    fn ui_remote_list(&mut self, ctx: &egui::Context) {
        self.ui_remote.scan += 1;
        let Some(root) = self.ui_remote.root.clone() else {
            self.ui_remote.mounts.clear();
            return;
        };
        let (scan, tx, ctx, test) = (self.ui_remote.scan, self.ui_remote.tx.clone(), ctx.clone(), self.fake_bin.is_some());
        std::thread::spawn(move || {
            // The tests never start the bridge.
            let list = if test { gvfs::mounts_in(&root) } else { gvfs::mounts(&root) };
            if tx.send(Done::Mounts(scan, list)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    /// REM-16: `gio mount -u`, in another thread.
    fn ui_remote_unmount(&mut self, ctx: &egui::Context, uri: String) {
        if self.fake_bin.is_some() {
            self.ui_remote.commands.push(line(&gvfs::unmount_command(&uri)));
            return;
        }
        let (tx, ctx) = (self.ui_remote.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            if tx.send(Done::Unmounted(gvfs::unmount(&uri))).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    // ---- connecting ----

    /// REM-07 to 12, WIN-97: an address typed in the path bar, given to the
    /// program, found on the network or made by the dialog.
    pub(super) fn ui_remote_connect(&mut self, ctx: &egui::Context, typed: &str) {
        if typed.trim_start().starts_with("admin:") {
            self.not_yet(); // the administrator's folders are not here
            return;
        }
        if !gvfs::SUPPORTED {
            self.note = Some(self.t("Conectar a servidores no está disponible en este sistema.").to_string());
            return;
        }
        if self.ui_remote.connecting.is_some() {
            return; // one at a time
        }
        let (address, uri) = match rem::prepare(typed) {
            Ok(ok) => ok,
            Err(shown) => {
                let text = self.t("La dirección «%1» no es válida.").replace("%1", &shown);
                self.ui_remote.message = Some(("Conectar", text));
                return;
            }
        };
        self.ui_remote.next_id += 1;
        let id = self.ui_remote.next_id;
        self.note = Some(self.t("Conectando con %1…").replace("%1", &address.host));
        let (host, who) = (address.host.clone(), rem::who(&address));
        // REM-09: in memory only, on its way to the first question for it.
        let password = address.password;
        if self.fake_bin.is_some() {
            self.ui_remote.commands.push(line(&gvfs::mount_command(&uri)));
            self.ui_remote.connecting = Some(Connecting {
                id,
                uri,
                host,
                who,
                answer: None,
                talk: Some(Talk::new(password)),
            });
            return;
        }
        let Some(root) = self.ui_remote.root.clone() else { return };
        let (answer_tx, answer_rx) = channel::<Option<String>>();
        let (tx, ctx) = (self.ui_remote.tx.clone(), ctx.clone());
        let mount_uri = uri.clone();
        std::thread::spawn(move || {
            let result = gvfs::connect(&mount_uri, password, &root, |prompt| {
                if tx.send(Done::Ask { id, prompt }).is_err() {
                    return None;
                }
                ctx.request_repaint();
                // Nobody to answer (the window went, or gave it up): cancel.
                answer_rx.recv().ok().flatten()
            });
            if tx.send(Done::Connected { id, result }).is_ok() {
                ctx.request_repaint();
            }
        });
        self.ui_remote.connecting = Some(Connecting {
            id,
            uri,
            host,
            who,
            answer: Some(answer_tx),
            talk: None,
        });
    }

    /// REM-12: the answer to the question on screen; `None` cancels.
    fn ui_remote_answer(&mut self, answer: Option<String>) {
        let secret = matches!(self.ui_remote.question.take(), Some(Question { prompt: Prompt::Password, .. }));
        let Some(c) = self.ui_remote.connecting.as_mut() else { return };
        if let Some(tx) = &c.answer {
            let _ = tx.send(answer);
            return;
        }
        // The tests: written down, and the conversation goes on.
        let (id, cancelled) = (c.id, answer.is_none());
        if let Some(talk) = c.talk.as_mut() {
            talk.answered();
        }
        if let Some(answer) = answer {
            self.ui_remote.answers.push(if secret { SECRET.to_string() } else { answer });
        }
        if cancelled {
            let _ = self.ui_remote.tx.send(Done::Connected {
                id,
                result: Connected::Cancelled,
            });
        }
    }

    /// REM-13 to 15, WIN-97: how a connection ended.
    fn ui_remote_connected(&mut self, ctx: &egui::Context, id: u64, result: Connected) {
        if self.ui_remote.connecting.as_ref().is_none_or(|c| c.id != id) {
            return; // given up meanwhile
        }
        let Some(c) = self.ui_remote.connecting.take() else { return };
        self.ui_remote.question = None;
        self.note = None;
        let root = self.ui_remote.root.as_deref().map(|r| r.display().to_string()).unwrap_or_default();
        let failed = |app: &App, reason: &str| {
            let reason = if reason.is_empty() { app.t("No se pudo conectar.") } else { reason };
            app.t("No se pudo conectar con %1:\n%2").replace("%1", &c.host).replace("%2", reason)
        };
        match result {
            Connected::Opened(path) => {
                self.ui_remote_add_recent(&c.uri);
                self.ui_remote_list(ctx);
                self.path_typing = false;
                ctx.memory_mut(|m| m.stop_text_input()); // REM-15: the panel takes the focus
                self.go(ctx, path);
            }
            Connected::NoFolder => {
                self.ui_remote_add_recent(&c.uri);
                self.ui_remote_list(ctx);
                let text = self
                    .t("Se ha conectado con %1, pero su carpeta no aparece en %2.")
                    .replace("%1", &c.host)
                    .replace("%2", &root);
                self.ui_remote.message = Some(("Conectar", text));
            }
            Connected::Failed(reason) => self.ui_remote.message = Some(("Conectar", failed(self, &reason))),
            Connected::TooLong => {
                let text = failed(self, self.t("El servidor no contestó a tiempo."));
                self.ui_remote.message = Some(("Conectar", text));
            }
            Connected::NoBridge => {
                let text = self
                    .t("No se pudo poner en marcha gvfsd-fuse, el puente de GVFS que Luna usa para abrir carpetas remotas en %1.")
                    .replace("%1", &root);
                self.ui_remote.message = Some(("Conectar", text));
            }
            Connected::Cancelled => {}
        }
    }

    /// REM-17: the recent servers, from the file as it is now; old entries
    /// with a password are cleaned there.
    fn ui_remote_recent(&mut self) -> Vec<String> {
        let ini = self.settings_file.as_deref().map(Ini::load).unwrap_or_else(|| self.settings.clone());
        let (list, changed) = rem::recent(&ini);
        if changed {
            self.ui_remote_store(|ini| {
                let (list, _) = rem::recent(ini);
                ini.set_list(rem::RECENT_KEY, &list);
            });
        }
        list
    }

    /// REM-15, REM-17.
    fn ui_remote_add_recent(&mut self, uri: &str) {
        self.ui_remote_store(|ini| rem::add_recent(ini, uri));
    }

    /// A change to the recent servers, saved at once on the file as it is
    /// on disk, and on the window's copy.
    fn ui_remote_store(&mut self, change: impl Fn(&mut Ini)) {
        change(&mut self.settings);
        if let Some(file) = self.settings_file.clone() {
            if let Err(e) = luna_core::settings::update(&file, |ini| {
                change(ini);
                true
            }) {
                self.note = Some(format!("{}: {e}", file.display()));
            }
        }
    }

    // ---- the dialogs ----

    /// REM-20: the dialog, empty, with the recent servers.
    fn ui_remote_open_dialog(&mut self, ctx: &egui::Context) {
        if !gvfs::SUPPORTED {
            self.note = Some(self.t("Conectar a servidores no está disponible en este sistema.").to_string());
            return;
        }
        let recent = self.ui_remote_recent();
        self.ui_remote.dialog = Some(Dialog {
            form: Form::default(),
            recent,
            picked: None,
            fresh: 2,
        });
        self.ui_remote_list(ctx);
    }

    /// REM-20 to 22: «Conectar con un servidor».
    fn ui_remote_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.ui_remote.dialog.take() else { return };
        let (enter, escape) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
            )
        });
        let mut connect = enter;
        let mut close = escape;
        let mut open = true;
        let user_hint = std::env::var("USER").unwrap_or_default();
        let default_port = self.t("predeterminado");
        let dim = c(self.theme.fg_dim);
        egui::Window::new(self.t("Conectar con un servidor"))
            .id(egui::Id::unique("conectar-servidor"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_size(vec2(480.0, 480.0))
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(self.dialog_frame())
            .show(ctx, |ui| {
                self.dialog_style(ui);
                let field_w = 330.0;
                egui::Grid::new("conectar-campos").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                    ui.label(self.t("Tipo:"));
                    egui::ComboBox::from_id_salt("conectar-tipo")
                        .selected_text(self.t(d.form.kind.name()))
                        .width(field_w)
                        .show_ui(ui, |ui| {
                            for kind in Kind::ALL {
                                ui.selectable_value(&mut d.form.kind, kind, self.t(kind.name()));
                            }
                        });
                    ui.end_row();

                    ui.label(self.t("Servidor:"));
                    let host = ui.add(
                        egui::TextEdit::singleline(&mut d.form.host)
                            .hint_text(self.t("servidor.ejemplo.com o 192.168.1.10"))
                            .desired_width(field_w),
                    );
                    if d.fresh > 0 {
                        host.request_focus();
                    }
                    ui.end_row();

                    ui.label(self.t("Puerto:"));
                    let shown = default_port.to_string();
                    ui.add(
                        egui::DragValue::new(&mut d.form.port)
                            .range(0..=65535)
                            .custom_formatter(move |n, _| if n == 0.0 { shown.clone() } else { format!("{n}") })
                            .custom_parser(move |s| if s.trim() == default_port { Some(0.0) } else { s.trim().parse().ok() }),
                    );
                    ui.end_row();

                    let kind = d.form.kind;
                    ui.label(self.t("Recurso:"));
                    ui.add_enabled(
                        kind.has_share(),
                        egui::TextEdit::singleline(&mut d.form.share)
                            .hint_text(self.t("nombre del recurso compartido"))
                            .desired_width(field_w),
                    );
                    ui.end_row();

                    ui.label(self.t("Usuario:"));
                    ui.add_enabled(
                        kind.has_user(),
                        egui::TextEdit::singleline(&mut d.form.user).hint_text(&user_hint).desired_width(field_w),
                    );
                    ui.end_row();

                    ui.label("");
                    ui.add_enabled(kind.may_be_anonymous(), egui::Checkbox::new(&mut d.form.anonymous, self.t("Acceso anónimo")));
                    ui.end_row();

                    ui.label(self.t("Carpeta:"));
                    ui.add(
                        egui::TextEdit::singleline(&mut d.form.folder)
                            .hint_text(self.t("/ (opcional)"))
                            .desired_width(field_w),
                    );
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(self.t(
                            "La contraseña se pide al conectar. También puedes escribir la dirección directamente en la barra de ruta: sftp://usuario@servidor/carpeta",
                        ))
                        .color(dim),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);
                ui.label(RichText::new(self.t("Recientes")).strong());
                let list_h = (ui.available_height() - 40.0).max(60.0);
                egui::Frame::NONE
                    .stroke(Stroke::new(1.0, c(self.theme.muted)))
                    .corner_radius(look::radius_small())
                    .inner_margin(4)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(list_h)
                            .show(ui, |ui| {
                                for (i, uri) in d.recent.clone().iter().enumerate() {
                                    let row = ui.selectable_label(d.picked == Some(i), uri.as_str());
                                    // REM-21: a click fills the fields; a double click connects.
                                    if row.clicked() || row.double_clicked() {
                                        d.picked = Some(i);
                                        d.form.fill(uri);
                                    }
                                    if row.double_clicked() {
                                        connect = true;
                                    }
                                }
                            });
                    });
                ui.add_space(6.0);
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(self.t("Cancelar")).clicked() {
                        close = true;
                    }
                    if ui.button(self.t("Conectar")).clicked() {
                        connect = true;
                    }
                });
            });
        d.fresh = d.fresh.saturating_sub(1);
        if !open || close {
            return;
        }
        if connect && d.form.ready() {
            self.acts.push(super::Act::UiRemote(Act::Connect(d.form.uri())));
            return;
        }
        self.ui_remote.dialog = Some(d); // REM-21: with no server, nothing
    }

    /// REM-12: a question of `gio mount`. Cancelling stops it; closing a
    /// question with buttons answers the last one.
    fn ui_remote_question(&mut self, ctx: &egui::Context) {
        let Some(mut q) = self.ui_remote.question.take() else { return };
        let Some((host, who)) = self
            .ui_remote
            .connecting
            .as_ref()
            .filter(|c| c.id == q.id)
            .map(|c| (c.host.clone(), c.who.clone()))
        else {
            return; // its connection is over
        };
        let (enter, escape) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
            )
        });
        // `Some(None)`: cancelled; `Some(Some(text))`: answered.
        let mut answer: Option<Option<String>> = None;
        egui::Modal::new(egui::Id::unique("pregunta-gio")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(420.0);
            ui.label(RichText::new(self.t("Conectar")).size(self.scaled(15.0)).strong());
            ui.add_space(6.0);
            if let Prompt::Choice { text, choices } = &q.prompt {
                let text = if text.is_empty() {
                    self.t("El servidor hace una pregunta:").to_string()
                } else {
                    text.clone()
                };
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    for (i, choice) in choices.iter().enumerate() {
                        let label = match rem::choice_label(choice) {
                            "Conectar de todos modos" => self.t("Conectar de todos modos"),
                            "Cancelar" => self.t("Cancelar"),
                            other => other,
                        };
                        if ui.button(label).clicked() {
                            answer = Some(Some((i + 1).to_string()));
                        }
                    }
                });
                if escape && answer.is_none() {
                    answer = Some(Some(choices.len().to_string())); // the last: cancel
                }
                return;
            }
            let (label, secret) = match q.prompt {
                Prompt::User => (self.t("Usuario para %1:").replace("%1", &host), false),
                Prompt::Domain => (self.t("Dominio (grupo de trabajo):").to_string(), false),
                _ => (self.t("Contraseña de %1:").replace("%1", &who), true),
            };
            ui.label(label);
            let field = ui.add(egui::TextEdit::singleline(&mut q.text).id(answer_field()).password(secret).desired_width(400.0));
            if q.fresh {
                field.request_focus();
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.t("Aceptar")).clicked() {
                    answer = Some(Some(q.text.clone()));
                }
                if ui.button(self.t("Cancelar")).clicked() {
                    answer = Some(None);
                }
            });
            if enter && answer.is_none() {
                answer = Some(Some(q.text.clone()));
            } else if escape && answer.is_none() {
                answer = Some(None);
            }
        });
        q.fresh = false;
        match answer {
            Some(answer) => {
                // What the field remembers (its undo steps) goes too.
                ctx.data_mut(|d| d.remove::<egui::text_edit::TextEditState>(answer_field()));
                self.ui_remote.question = Some(q);
                self.ui_remote_answer(answer); // takes the question, and what was typed goes with it
            }
            None => self.ui_remote.question = Some(q),
        }
    }

    /// A warning with «Aceptar».
    fn ui_remote_message(&mut self, ctx: &egui::Context) {
        let Some((title, text)) = self.ui_remote.message.take() else { return };
        let (enter, escape) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
            )
        });
        let mut done = enter || escape;
        egui::Modal::new(egui::Id::unique("aviso-remoto")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(420.0);
            ui.label(RichText::new(self.t(title)).size(self.scaled(15.0)).strong());
            ui.add_space(6.0);
            ui.add(egui::Label::new(text.as_str()).wrap());
            ui.add_space(8.0);
            if ui.button(self.t("Aceptar")).clicked() {
                done = true;
            }
        });
        if !done {
            self.ui_remote.message = Some((title, text));
        }
    }

    // ---- the sidebar ----

    /// REM-06, SID-11, SID-12, DSC-08: «Red»: the servers mounted, those
    /// found on the network that are not, and «Conectar a un servidor».
    /// Nothing where servers cannot be mounted.
    pub(super) fn ui_remote_sidebar(&mut self, ui: &mut egui::Ui, target: &mut Option<PathBuf>) {
        if !gvfs::SUPPORTED {
            return;
        }
        self.side_header(ui, "Red");
        for m in self.ui_remote.mounts.clone() {
            let (row, eject) = self.ui_remote_row(ui, "network-server-symbolic", "network", &m.label, self.path == m.path, &m.uri, true);
            if row.middle_clicked() {
                self.acts.push(super::Act::NewTab(m.path.clone())); // SID-23
            }
            egui::Popup::context_menu(&row).show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.set_min_width(240.0);
                if self.menu_row(ui, "open", self.t("Abrir"), "", true) {
                    self.acts.push(super::Act::UiRemote(Act::Go(m.path.clone())));
                }
                if self.menu_row(ui, "newtab", self.t("Abrir en pestaña nueva"), "", true) {
                    self.acts.push(super::Act::NewTab(m.path.clone()));
                }
                if self.menu_row(ui, "split", self.t("Abrir en el otro panel"), "", true) {
                    self.acts.push(super::Act::OpenInOther(m.path.clone()));
                }
                self.menu_line(ui);
                if self.menu_row(ui, "eject", self.t("Desconectar"), "", true) {
                    let uri = m.uri.clone();
                    self.acts.push(super::Act::UiRemote(Act::Unmount { uri, leave: false }));
                }
                if self.menu_row(ui, "star", self.t("Añadir a marcadores"), "", true) {
                    self.acts.push(super::Act::UiRemote(Act::Bookmark(m.uri.clone())));
                }
            });
            if eject {
                let uri = m.uri.clone();
                self.acts.push(super::Act::UiRemote(Act::Unmount { uri, leave: true }));
            } else if row.clicked() {
                *target = Some(m.path.clone());
            }
        }
        let mounted: Vec<String> = self.ui_remote.mounts.iter().map(|m| m.uri.clone()).collect();
        let found: Vec<_> = self.ui_remote.found.not_mounted(&mounted).cloned().collect();
        for s in found {
            let uri = s.uri();
            let (symbolic, drawing, tip) = if s.luna {
                ("phone-symbolic", "phone", self.t("Luna Android en %1 (SFTP)").replace("%1", &uri))
            } else {
                ("network-server-symbolic", "network", uri.clone())
            };
            let (row, _) = self.ui_remote_row(ui, symbolic, drawing, &s.name, false, &tip, false);
            if row.clicked() {
                self.acts.push(super::Act::UiRemote(Act::Connect(uri)));
            }
        }
        let (row, _) = self.ui_remote_row(ui, "list-add-symbolic", "add", self.t("Conectar a un servidor"), false, "", false);
        if row.clicked() {
            self.acts.push(super::Act::UiRemote(Act::Dialog)); // SID-21
        }
    }

    /// SID-03, SID-04: under «Marcadores», after the folders, the servers
    /// kept there; a click connects (REM-08), and a server already
    /// connected is simply entered.
    pub(super) fn ui_remote_bookmarks(&mut self, ui: &mut egui::Ui) {
        if !gvfs::SUPPORTED {
            return;
        }
        for b in self.server_bookmarks.clone() {
            let mount = self
                .ui_remote
                .mounts
                .iter()
                .find(|m| m.uri.trim_end_matches('/') == b.uri.trim_end_matches('/'));
            let here = mount.is_some_and(|m| self.path == m.path);
            let tip = rem::strip_password(&b.uri);
            let (row, _) = self.ui_remote_row(ui, "network-server-symbolic", "network", &b.label, here, &tip, false);
            if row.clicked() {
                self.acts.push(super::Act::UiRemote(Act::Connect(b.uri.clone())));
            }
            // SID-26: as Luna's, only the bookmark's own two rows.
            egui::Popup::context_menu(&row).show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let path = PathBuf::from(&b.uri);
                if self.menu_row(ui, "edit", self.t("Renombrar marcador…"), "", true) {
                    self.acts.push(super::Act::UiPlaces(super::ui_places::Act::RenameBookmark(path.clone())));
                }
                if self.menu_row(ui, "close", self.t("Quitar marcador"), "", true) {
                    self.acts.push(super::Act::UiPlaces(super::ui_places::Act::RemoveBookmark(path)));
                }
            });
        }
    }

    /// A row of «Red», as the sidebar's other rows, with an eject button in
    /// its last 34 px when `eject`. Says also whether that was clicked.
    #[allow(clippy::too_many_arguments)]
    fn ui_remote_row(&self, ui: &mut egui::Ui, symbolic: &str, drawing: &str, label: &str, here: bool, tip: &str, eject: bool) -> (Response, bool) {
        let icon_px = luna_core::setkeys::int(&self.settings, "sidebar/iconSize") as f32;
        let row = (icon_px + [4.0, 10.0, 16.0][luna_core::setkeys::int(&self.settings, "sidebar/spacing").clamp(0, 2) as usize])
            .max((self.side_text() * 1.5).round());
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let t = &self.theme;
        let p = ui.painter();
        let mark = Rect::from_min_max(rect.left_top() + vec2(5.0, 0.0), rect.right_bottom() - vec2(4.0, 0.0));
        if here {
            p.rect_filled(mark, look::radius_small(), alpha(t.accent, 70));
        } else if resp.hovered() {
            p.rect_filled(mark, look::radius_small(), alpha(t.fg, 18));
        }
        let middle = rect.top() + row / 2.0;
        let color = c(t.fg);
        let icon = Rect::from_center_size(pos2(rect.left() + 9.0 + icon_px / 2.0, middle), vec2(icon_px, icon_px));
        self.side_icon(p, icon, symbolic, drawing, color);
        let right = if eject { 34.0 } else { 8.0 };
        let text = Rect::from_min_max(pos2(rect.left() + 14.0 + icon_px, rect.top()), pos2(rect.right() - right, rect.bottom()));
        self.side_wants(ui, 14.0 + icon_px, label, self.side_text(), right);
        self.text_in(p, text, false, label, self.side_text(), color, PLAIN);
        let mut ejected = false;
        if eject {
            // SID-24: the last 34 px of the row.
            let button = Rect::from_center_size(pos2(rect.right() - 19.0, middle), vec2(24.0, 22.0));
            let b = ui.interact(button, ui.scope_id().with(("desconectar", label)), Sense::click());
            let name = self.t("Desconectar");
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            if b.hovered() {
                ui.painter().rect_filled(button, look::radius_small(), look::hover(t));
            }
            lineicons::paint(ui.painter(), Rect::from_center_size(button.center(), vec2(14.0, 14.0)), "eject", color);
            ejected = b.on_hover_text(name).clicked();
        }
        let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
        (resp, ejected)
    }
}
