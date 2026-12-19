//! «Abrir con…», programs and scripts, Properties, and the rest of the item and folder menus (APP, PAN-23, PRO, MNU).
//!
//! Part of `App` (see `app.rs`): what this file keeps is in [`State`], what
//! it does later in the frame is an [`Act`], and the window calls the
//! `ui_open_*` functions below at the places their names say.
//!
//! Every program Luna starts from here goes through `ui_open_start`: under
//! test it only notes what would have run (`State::launched`).

use super::*;
use luna_platform::apps::{self, Apps, Launch, Launcher, ProgramPolicy, XdgEnv};
use std::ffi::OsString;

#[path = "ui_open_dialogs.rs"]
mod dialogs;
#[path = "ui_open_props.rs"]
mod props;
#[cfg(test)]
#[path = "ui_open_tests.rs"]
mod tests;

/// Puts `values` where `text` says `%1`, `%2`…, as the translations of
/// Luna 1.5.1 are written. A value is never read again for marks: a file
/// called `%2` stays `%2`.
fn fill(text: &str, values: &[&str]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let digit = chars.peek().and_then(|d| d.to_digit(10)).filter(|d| c == '%' && (1..=9).contains(d));
        match digit.and_then(|d| values.get(d as usize - 1)) {
            Some(value) => {
                out.push_str(value);
                chars.next();
            }
            None => out.push(c),
        }
    }
    out
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// APP-10: the type of a file by its content and its name, where the
/// system has a MIME database; by its name alone elsewhere.
fn type_of(path: &Path) -> String {
    match kind::database() {
        Some(_) if path.is_dir() => luna_core::mime::DIRECTORY.to_string(),
        Some(db) => db.for_file(path).to_string(),
        None => kind::mime(&Entry::read(path)).to_string(),
    }
}

/// APP-04: the type, its other names and what it is a kind of.
fn chain_of(mime: &str) -> Vec<String> {
    if let Some(db) = kind::database() {
        return db.chain(mime);
    }
    let mut v = vec![mime.to_string()];
    if mime.starts_with("text/") && mime != "text/plain" {
        v.push("text/plain".to_string());
    }
    if mime != luna_core::mime::UNKNOWN {
        v.push(luna_core::mime::UNKNOWN.to_string());
    }
    v
}

/// The description of a type, as the Type column words it.
fn describe(path: &Path, mime: &str, lang: Lang) -> String {
    match kind::database() {
        Some(db) => db.description(mime, lang),
        None => kind::description(&Entry::read(path), lang),
    }
}

/// What this part of the window remembers (`App::ui_open`).
#[derive(Default)]
pub(super) struct State {
    /// Where the applications are; `None` where the system has no list of
    /// them (Windows, macOS, and the tests that do not make one).
    env: Option<XdgEnv>,
    apps: Option<Apps>,
    /// APP-01: the applications are read once, in a thread, at the start.
    loading: Option<Receiver<(Option<XdgEnv>, Apps)>>,
    load_started: bool,
    /// What the tests «started», instead of starting it.
    launched: Vec<Launch>,
    /// The type of the first item of the menu that is open, read once.
    menu_type: Option<(PathBuf, String)>,
    open_with: Option<dialogs::OpenWith>,
    /// PAN-23: programs waiting for the question, the first on screen.
    programs: Vec<PathBuf>,
    picker: Option<dialogs::Picker>,
    props: Vec<props::Props>,
    serial: u64,
    /// APP-30: Hyprland's workspaces for the submenu that is open: what
    /// came, the file and the frame they were last asked or shown for, and
    /// where the answer comes.
    workspaces: Option<luna_platform::workspaces::Workspaces>,
    workspaces_for: Option<(PathBuf, u64)>,
    workspaces_rx: Option<Receiver<luna_platform::workspaces::Workspaces>>,
    /// The tests: what `hyprctl -j` would answer (the current workspace,
    /// all of them). With it Hyprland is «there».
    pub(super) hyprctl: Option<(String, String)>,
}

/// What was asked for while drawing, done at the end of the frame.
pub(super) enum Act {
    /// MNU-30: this application on these files.
    OpenWith { id: String, files: Vec<PathBuf> },
    /// «Otra aplicación…» (APP-20); `always` when it must become the
    /// default (APP-23).
    OtherApp { files: Vec<PathBuf>, always: bool },
    /// APP-13: a terminal of its own in that folder.
    Terminal(PathBuf),
    /// MNU-06, MNU-45: these folders played in Sonata.
    Sonata(Vec<PathBuf>),
    /// MNU-07, MNU-46: julss.disk says what takes up the space of this folder.
    DiskUsage(PathBuf),
    /// MNU-33: with their default applications, on that workspace.
    Workspace { files: Vec<PathBuf>, id: i64 },
    /// PRO-01.
    Properties(Vec<PathBuf>),
    /// MNU-31: into a folder.
    Transfer { copy: bool, dest: PathBuf, sources: Vec<PathBuf> },
    /// OPS-61: «Elegir carpeta…».
    Choose { copy: bool, sources: Vec<PathBuf> },
}

impl App {
    /// At the end of the frame, for each act asked for.
    pub(super) fn ui_open_act(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::OpenWith { id, files } => self.ui_open_with_app(&id, &files),
            Act::Workspace { files, id } => self.ui_open_on_workspace(files, id),
            Act::OtherApp { files, always } => self.ui_open_other_app(files, always),
            Act::Terminal(dir) => {
                let launch = self.ui_open_launcher().terminal_here(&dir);
                self.ui_open_start(launch);
            }
            Act::Sonata(folders) => {
                // APP-32: `[uwsm-app --] sonata --play folders…`
                let launcher = self.ui_open_launcher();
                let mut argv: Vec<OsString> = Vec::new();
                if launcher.uwsm {
                    argv.extend(["uwsm-app".into(), "--".into()]);
                }
                argv.extend(["sonata".into(), "--play".into()]);
                argv.extend(folders.into_iter().map(PathBuf::into_os_string));
                self.ui_open_start(Launch { argv, dir: launcher.home });
            }
            Act::DiskUsage(folder) => {
                let ask = format!("{{\"path\":{},\"view\":\"treemap\"}}", json_text(&folder.to_string_lossy()));
                let argv = ["omarchy-shell", "shell", "summon", "julss.disk", &ask].iter().map(OsString::from).collect();
                let dir = self.ui_open_launcher().home;
                self.ui_open_start(Launch { argv, dir });
            }
            Act::Properties(paths) => self.ui_open_properties(ctx, paths),
            Act::Transfer { copy, dest, sources } => self.ui_open_transfer(ctx, copy, dest, sources),
            Act::Choose { copy, sources } => self.ui_open_picker(copy, sources),
        }
    }

    /// At the start of each frame: what worker threads have sent.
    pub(super) fn ui_open_poll(&mut self, ctx: &egui::Context) {
        if let Some(found) = self.ui_open.workspaces_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.ui_open.workspaces = Some(found);
            self.ui_open.workspaces_rx = None;
        }
        // The tests never read the system's applications: they hand theirs over.
        if !self.ui_open.load_started && self.fake_bin.is_none() {
            self.ui_open.load_started = true;
            let (tx, rx) = channel();
            let (lang, ctx2) = (self.lang.code(), ctx.clone());
            std::thread::spawn(move || {
                let env = XdgEnv::from_process();
                let apps = env.as_ref().map(|env| Apps::load(env, lang)).unwrap_or_default();
                if tx.send((env, apps)).is_ok() {
                    ctx2.request_repaint();
                }
            });
            self.ui_open.loading = Some(rx);
        }
        if let Some(rx) = &self.ui_open.loading {
            if let Ok((env, apps)) = rx.try_recv() {
                self.ui_open.env = env;
                self.ui_open.apps = Some(apps);
                self.ui_open.loading = None;
            }
        }
        self.ui_open_poll_props(ctx);
    }

    /// SET-13: the language changes at once, so the applications' names are
    /// read again in it (unless they are still being read).
    pub(super) fn ui_open_language_changed(&mut self) {
        if self.ui_open.loading.is_none() {
            self.ui_open.load_started = false;
        }
    }

    /// The applications, waiting for them if they are still being read
    /// (only right at the start). `None` where there is no list.
    fn ui_open_apps(&mut self) -> Option<&Apps> {
        if let Some(rx) = self.ui_open.loading.take() {
            if let Ok((env, apps)) = rx.recv() {
                self.ui_open.env = env;
                self.ui_open.apps = Some(apps);
            }
        }
        self.ui_open.env.as_ref()?;
        self.ui_open.apps.as_ref()
    }

    /// How programs are started here: `terminal/command`, and `uwsm-app`
    /// where it is installed.
    fn ui_open_launcher(&self) -> Launcher {
        let terminal = self.settings.text("terminal/command");
        match &self.ui_open.env {
            Some(env) => Launcher::new(env.home.clone(), env.find_program("uwsm-app").is_some(), &terminal),
            None if self.fake_bin.is_some() => Launcher::new(self.home.clone().unwrap_or_default(), false, &terminal),
            None => Launcher::system(&terminal),
        }
    }

    /// Is this program installed? In a test, only what its own list has.
    fn ui_open_program(&self, name: &str) -> bool {
        match &self.ui_open.env {
            Some(env) => env.find_program(name).is_some(),
            None if self.fake_bin.is_some() => false,
            None => luna_platform::run::find_program(name).is_some(),
        }
    }

    /// APP-32: julss.disk is a plugin of Omarchy's shell.
    fn ui_open_disk_plugin(&self) -> bool {
        let Some(env) = &self.ui_open.env else { return false };
        let config = env.config_home.clone().unwrap_or_else(|| env.home.join(".config"));
        config.join("omarchy/plugins/julss.disk").exists() && self.ui_open_program("omarchy-shell")
    }

    /// MNU-06, MNU-07 and MNU-45, MNU-46: Sonata for `folders`, and
    /// julss.disk when it is one. Nothing where they are not installed.
    fn ui_open_omarchy_rows(&mut self, ui: &mut egui::Ui, folders: Vec<PathBuf>, of_this_folder: bool) {
        if folders.is_empty() || self.ui_places_virtual_here() {
            return;
        }
        if self.ui_open_program("sonata") {
            let title = if of_this_folder {
                "Reproducir la carpeta en Sonata"
            } else {
                "Reproducir en Sonata"
            };
            if self.menu_row(ui, "music", self.t(title), "", true) {
                self.acts.push(super::Act::UiOpen(Act::Sonata(folders.clone())));
            }
        }
        if let [one] = folders.as_slice() {
            if self.ui_open_disk_plugin() && self.menu_row(ui, "drive", self.t("Ver qué ocupa espacio"), "", true) {
                self.acts.push(super::Act::UiOpen(Act::DiskUsage(one.clone())));
            }
        }
    }

    /// The one place a program is started. Under test it is only noted.
    fn ui_open_start(&mut self, launch: Launch) {
        if self.fake_bin.is_some() {
            self.ui_open.launched.push(launch);
            return;
        }
        if let Err(e) = apps::spawn(&launch) {
            self.note = Some(format!("{}: {e}", self.t("No se pudo abrir")));
        }
    }

    /// PAN-23, «Ejecutar»: in its folder, with no arguments.
    fn ui_open_run(&mut self, file: &Path) {
        if cfg!(windows) && self.fake_bin.is_none() {
            // Only the system knows what runs a `.ps1` or a `.py`.
            if let Err(e) = apps::run(file) {
                self.note = Some(format!("{} «{}»: {e}", self.t("No se pudo abrir"), file_name(file)));
            }
            return;
        }
        self.ui_open_start(apps::run_program(file));
    }

    /// Where there is no list of applications (Windows, macOS): the
    /// system's default. Under test it is only noted.
    fn ui_open_by_system(&mut self, file: &Path) {
        if self.fake_bin.is_some() {
            self.opened.push(file.to_owned());
        } else if let Err(err) = luna_platform::open(file) {
            self.note = Some(format!("{} «{}»: {err}", self.t("No se pudo abrir"), file_name(file)));
        }
    }

    /// VIRT-08: the files go to the front of Recientes.
    fn ui_open_note_recent(&mut self, files: &[PathBuf]) {
        self.ui_places_opened(files); // the one place that keeps the list
    }

    /// PAN-23, PAN-24, APP-10, APP-12: files to open (never folders).
    /// Programs are asked about, run or opened as `behavior/executableText`
    /// says; the rest open with the default application of their type,
    /// the files of one application together; what has none goes to
    /// «Abrir con…».
    pub(super) fn ui_open_files(&mut self, ctx: &egui::Context, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        // PAN-21: in the trash a file is not opened: its Properties are shown.
        if self.in_trash() {
            self.ui_open_properties(ctx, files);
            return;
        }
        let policy = ProgramPolicy::from_setting(self.settings.int("behavior/executableText", 0));
        let mut plain = Vec::new();
        for file in files {
            let e = Entry::read(&file);
            if !apps::is_program(&file, &type_of(&file), e.executable()) {
                plain.push(file);
                continue;
            }
            match policy {
                ProgramPolicy::Open => plain.push(file),
                ProgramPolicy::Run => self.ui_open_run(&file),
                ProgramPolicy::Ask => self.ui_open.programs.push(file),
            }
        }
        self.ui_open_plain(plain);
    }

    /// PAN-24: with the default applications.
    fn ui_open_plain(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        self.ui_open_note_recent(&files);
        if self.ui_open_apps().is_none() {
            for file in &files {
                self.ui_open_by_system(file);
            }
            return;
        }
        let typed: Vec<(PathBuf, Vec<String>)> = files.iter().map(|f| (f.clone(), chain_of(&type_of(f)))).collect();
        let launcher = self.ui_open_launcher();
        let Some(apps) = self.ui_open.apps.as_ref() else { return };
        let (groups, none) = apps.group_by_default(&typed);
        let mut launches = Vec::new();
        for (id, files) in groups {
            if let Some(app) = apps.by_id(&id) {
                launches.extend(launcher.open_with(app, &files));
            }
        }
        for launch in launches {
            self.ui_open_start(launch);
        }
        if !none.is_empty() {
            self.ui_open_other_app(none, false);
        }
    }

    /// MNU-30, APP-21: one application on the files.
    fn ui_open_with_app(&mut self, id: &str, files: &[PathBuf]) {
        let launcher = self.ui_open_launcher();
        let Some(app) = self.ui_open_apps().and_then(|apps| apps.by_id(id)).cloned() else {
            return;
        };
        self.ui_open_note_recent(files);
        let launches = launcher.open_with(&app, files);
        if launches.is_empty() {
            self.note = Some(format!("{} «{}»", self.t("No se pudo abrir"), app.name));
        }
        for launch in launches {
            self.ui_open_start(launch);
        }
    }

    /// APP-06: `id` becomes the default for `mime`.
    fn ui_open_set_default(&mut self, mime: &str, id: &str) {
        let Some(env) = self.ui_open.env.clone() else { return };
        if let Some(apps) = self.ui_open.apps.as_mut() {
            if let Err(e) = apps.set_default(&env, mime, id) {
                self.note = Some(format!("{}: {e}", env.user_mimeapps().display()));
            }
        }
    }

    /// The paths of the selection; with none, the folder.
    fn ui_open_selection_or_folder(&self) -> Vec<PathBuf> {
        let v: Vec<PathBuf> = self.ui_open_menu_selection().into_iter().map(|e| e.path).collect();
        if v.is_empty() {
            vec![self.path.clone()]
        } else {
            v
        }
    }

    /// The selection while a menu is drawn: the views hold `shown` aside
    /// then, so it is looked for in what was listed.
    fn ui_open_menu_selection(&self) -> Vec<Entry> {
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

    /// APP-13: the one folder selected, or this one.
    fn ui_open_terminal_dir(&self) -> PathBuf {
        match self.ui_open_menu_selection().as_slice() {
            [one] if one.is_dir => one.path.clone(),
            _ => self.path.clone(),
        }
    }

    /// Before the keys of the window. `true` when a dialog of this file is
    /// open and the keys are its own.
    pub(super) fn ui_open_keys(&mut self, ctx: &egui::Context) -> bool {
        let s = &self.ui_open;
        if s.open_with.is_some() || !s.programs.is_empty() || s.picker.is_some() {
            return true;
        }
        if ctx.text_edit_focused() {
            return false;
        }
        let pressed = |m: egui::Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(egui::Modifiers::ALT, Key::Enter) {
            // KEY-27: the selection or, with none, the folder.
            if self.error.is_none() {
                let paths = self.ui_open_selection_or_folder();
                self.acts.push(super::Act::UiOpen(Act::Properties(paths)));
            }
        } else if pressed(egui::Modifiers::SHIFT, Key::F4) && !self.in_trash() {
            // KEY-31, APP-13.
            let dir = self.ui_open_terminal_dir();
            self.acts.push(super::Act::UiOpen(Act::Terminal(dir)));
        }
        false
    }

    // ---- menus ----

    /// A menu row with the drawing of an application (ICO-12), or Luna's
    /// own when the theme has none.
    fn ui_open_app_row(&self, ui: &mut egui::Ui, app_icon: &str, text: &str) -> bool {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(250.0), self.menu_row_h()), Sense::click());
        let t = &self.theme;
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, look::radius_small(), look::selection(t));
        }
        let icon = Rect::from_center_size(rect.left_center() + vec2(16.0, 0.0), vec2(16.0, 16.0));
        if app_icon.is_empty() || !self.icons.paint(p, icon, &[app_icon], None) {
            lineicons::paint(p, icon, "executable", c(t.fg));
        }
        self.text(
            p,
            rect.left_center() + vec2(32.0, 0.0),
            Align2::LEFT_CENTER,
            text,
            self.ui_text(),
            c(t.fg),
            PLAIN,
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, true, text));
        let clicked = resp.clicked();
        if clicked {
            ui.close();
        }
        clicked
    }

    /// A row that opens a submenu at its side.
    fn ui_open_submenu(&mut self, ui: &mut egui::Ui, icon: &str, text: &str, content: impl FnOnce(&mut App, &mut egui::Ui)) {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(250.0), self.menu_row_h()), Sense::click());
        let t = &self.theme;
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, look::radius_small(), look::selection(t));
        }
        if !icon.is_empty() {
            lineicons::paint(p, Rect::from_center_size(rect.left_center() + vec2(16.0, 0.0), vec2(16.0, 16.0)), icon, c(t.fg));
        }
        self.text(
            p,
            rect.left_center() + vec2(32.0, 0.0),
            Align2::LEFT_CENTER,
            text,
            self.ui_text(),
            c(t.fg),
            PLAIN,
        );
        let arrow = Rect::from_center_size(rect.right_center() - vec2(14.0, 0.0), vec2(8.0, 8.0));
        p.add(egui::containers::menu::SubMenuButton::arrow_shape(arrow, c(t.fg_dim)));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, true, text));
        egui::containers::menu::SubMenu::new().show(ui, &resp, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.set_min_width(250.0);
            content(self, ui)
        });
    }

    /// The type of the first file of the selection, read once per menu.
    fn ui_open_menu_type(&mut self, first: &Path) -> String {
        if let Some((path, mime)) = &self.ui_open.menu_type {
            if path == first {
                return mime.clone();
            }
        }
        let mime = type_of(first);
        self.ui_open.menu_type = Some((first.to_owned(), mime.clone()));
        mime
    }

    /// MNU-10, MNU-11, in the place of «Abrir»: when nothing selected is a
    /// folder, «Abrir con <aplicación>» and the submenu «Abrir con».
    /// `false` when it is not for this selection.
    pub(super) fn ui_open_open_row(&mut self, ui: &mut egui::Ui) -> bool {
        let files: Vec<PathBuf> = self.ui_open_menu_selection().into_iter().filter(|e| !e.is_dir).map(|e| e.path).collect();
        if files.is_empty() || files.len() != self.selection.len() || self.in_trash() {
            return false;
        }
        let chain = chain_of(&self.ui_open_menu_type(&files[0]));
        // id, name, icon, whether it is the default
        let mut rows: Vec<(String, String, String, bool)> = Vec::new();
        if let Some(apps) = self.ui_open_apps() {
            let def = apps.default_for(&chain).map(|a| a.id.clone());
            for app in apps.recommended(&chain) {
                let is_default = def.as_deref() == Some(app.id.as_str());
                rows.push((app.id.clone(), app.name.clone(), app.icon.clone(), is_default));
            }
        }
        let opened = match rows.iter().find(|r| r.3) {
            Some((_, name, icon, _)) => self.ui_open_app_row(ui, icon, &fill(self.t("Abrir con %1"), &[name])),
            None => self.menu_row(ui, "open", self.t("Abrir"), "Intro", true),
        };
        if opened {
            self.acts.push(super::Act::OpenSelected);
        }
        if self.ui_open.env.is_none() {
            return true; // no list of applications here
        }
        self.ui_open_submenu(ui, "open", self.t("Abrir con"), |app, ui| {
            for (id, name, icon, is_default) in &rows {
                let text = if *is_default {
                    format!("{name}{}", app.t("  (predeterminada)"))
                } else {
                    name.clone()
                };
                if app.ui_open_app_row(ui, icon, &text) {
                    app.acts.push(super::Act::UiOpen(Act::OpenWith {
                        id: id.clone(),
                        files: files.clone(),
                    }));
                }
            }
            if !rows.is_empty() {
                app.menu_line(ui);
            }
            if app.menu_row(ui, "", app.t("Otra aplicación…"), "", true) {
                app.acts.push(super::Act::UiOpen(Act::OtherApp {
                    files: files.clone(),
                    always: false,
                }));
            }
        });
        self.ui_open_workspace_menu(ui, &files);
        true
    }

    /// Is this Hyprland (Omarchy's desktop), with its `hyprctl`?
    fn ui_open_hyprland(&self) -> bool {
        if self.fake_bin.is_some() {
            return self.ui_open.hyprctl.is_some();
        }
        std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() && self.ui_open_program("hyprctl")
    }

    /// MNU-33, APP-30: «Abrir en el escritorio», only on Hyprland. The
    /// workspaces are asked for when the submenu opens, in a thread; its
    /// rows are there when the answer is.
    fn ui_open_workspace_menu(&mut self, ui: &mut egui::Ui, files: &[PathBuf]) {
        if !self.ui_open_hyprland() {
            return;
        }
        let files = files.to_vec();
        self.ui_open_submenu(ui, "split", self.t("Abrir en el escritorio"), |app, ui| {
            app.ui_open_workspaces_ask(ui.ctx(), &files[0]);
            let Some(found) = app.ui_open.workspaces.clone() else {
                return;
            };
            let mut go = None;
            for (id, windows) in &found.others {
                let count = match windows {
                    1 => app.t("1 ventana").to_string(),
                    n => fill(app.t("%1 ventanas"), &[&n.to_string()]),
                };
                let label = fill(app.t("Escritorio %1  ·  %2"), &[&id.to_string(), &count]);
                if app.menu_row(ui, "", &label, "", true) {
                    go = Some(*id);
                }
            }
            if !found.others.is_empty() {
                app.menu_line(ui);
            }
            let label = fill(app.t("Escritorio nuevo (%1)"), &[&found.new.to_string()]);
            if app.menu_row(ui, "", &label, "", true) {
                go = Some(found.new);
            }
            if let Some(id) = go {
                app.acts.push(super::Act::UiOpen(Act::Workspace { files: files.clone(), id }));
            }
        });
    }

    /// APP-30: asks `hyprctl` once for each time the submenu opens (1 s for
    /// each question at most), never on the interface's thread.
    fn ui_open_workspaces_ask(&mut self, ctx: &egui::Context, first: &Path) {
        let frame = ctx.cumulative_pass_nr();
        let shown = matches!(&self.ui_open.workspaces_for, Some((path, at)) if path == first && frame <= at + 1);
        self.ui_open.workspaces_for = Some((first.to_owned(), frame));
        if shown {
            return;
        }
        self.ui_open.workspaces = None;
        if let Some((active, all)) = &self.ui_open.hyprctl {
            self.ui_open.workspaces = Some(luna_platform::workspaces::read(active, all));
            return;
        }
        let (tx, rx) = channel();
        self.ui_open.workspaces_rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let ask = |what: &str| {
                let cmd = luna_core::proc::Cmd::new("hyprctl").args(["-j", what]);
                luna_core::proc::run(&cmd, None, Some(Duration::from_secs(1)), None)
                    .map(|out| out.stdout_text())
                    .unwrap_or_default()
            };
            let found = luna_platform::workspaces::read(&ask("activeworkspace"), &ask("workspaces"));
            if tx.send(found).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    /// MNU-33, APP-31: the files with their default applications, started
    /// by Hyprland on workspace `id` while one stays here.
    fn ui_open_on_workspace(&mut self, files: Vec<PathBuf>, id: i64) {
        self.ui_open_note_recent(&files);
        let typed: Vec<(PathBuf, Vec<String>)> = files.iter().map(|f| (f.clone(), chain_of(&type_of(f)))).collect();
        let launcher = self.ui_open_launcher();
        let Some(apps) = self.ui_open.apps.as_ref() else { return };
        let (groups, none) = apps.group_by_default(&typed);
        let mut launches = Vec::new();
        for (app, files) in groups {
            if let Some(app) = apps.by_id(&app) {
                launches.extend(launcher.open_with(app, &files));
            }
        }
        if !none.is_empty() {
            self.note = Some(self.t("No hay una aplicación predeterminada para abrirlo.").to_string());
        }
        for launch in launches {
            let (first, second) = luna_platform::workspaces::commands(&launch, id);
            if self.fake_bin.is_some() {
                self.ui_open.launched.push(Launch { argv: first, dir: launch.dir });
                continue;
            }
            std::thread::spawn(move || {
                let run = |argv: &[OsString]| {
                    let cmd = luna_core::proc::Cmd::new(&argv[0]).args(&argv[1..]);
                    luna_core::proc::run(&cmd, None, Some(Duration::from_secs(2)), None)
                        .map(|out| out.stdout_text())
                        .unwrap_or_default()
                };
                // Hyprland 0.56+ answers `ok`; the one before does not know it.
                if run(&first).trim() != "ok" {
                    run(&second);
                }
            });
        }
    }

    /// MNU-05: after the rows that open, for folders.
    pub(super) fn ui_open_after_open(&mut self, ui: &mut egui::Ui) {
        let sel = self.ui_open_menu_selection();
        if sel.is_empty() || !sel.iter().all(|e| e.is_dir) || self.in_trash() {
            return;
        }
        if self.menu_row(ui, "terminal", self.t("Abrir terminal aquí"), "", true) {
            let dir = self.ui_open_terminal_dir();
            self.acts.push(super::Act::UiOpen(Act::Terminal(dir)));
        }
        self.ui_open_omarchy_rows(ui, sel.into_iter().map(|e| e.path).collect(), false);
    }

    /// MNU-45, MNU-46: after «Copiar la ruta de la carpeta».
    pub(super) fn ui_open_folder_omarchy_rows(&mut self, ui: &mut egui::Ui) {
        if !self.in_trash() && self.error.is_none() {
            self.ui_open_omarchy_rows(ui, vec![self.path.clone()], true);
        }
    }

    /// MNU-31: where «Mover a» and «Copiar a» offer to take `sources`, in
    /// groups that a line separates.
    fn ui_open_targets(&self, sources: &[PathBuf]) -> Vec<Vec<(String, PathBuf)>> {
        let mut seen: Vec<PathBuf> = vec![self.path.clone()];
        let mut fits = |p: &Path| {
            let ok = p.is_dir() && !seen.iter().any(|s| s == p) && !sources.iter().any(|s| p.starts_with(s));
            if ok {
                seen.push(p.to_owned());
            }
            ok
        };
        let mut groups: Vec<Vec<(String, PathBuf)>> = Vec::new();
        if let Some(other) = self.other_path().map(Path::to_owned) {
            if fits(&other) {
                groups.push(vec![(fill(self.t("Otro panel: %1"), &[&file_name(&other)]), other)]);
            }
        }
        let recent: Vec<(String, PathBuf)> = self
            .settings
            .list("transfer/recent")
            .into_iter()
            .map(PathBuf::from)
            .filter(|p| fits(p))
            .take(5)
            .map(|p| (file_name(&p), p))
            .collect();
        groups.push(recent);
        let order = [
            PlaceKind::Home,
            PlaceKind::Documents,
            PlaceKind::Downloads,
            PlaceKind::Music,
            PlaceKind::Pictures,
            PlaceKind::Videos,
            PlaceKind::Desktop,
        ];
        let mut places = Vec::new();
        for kind in order {
            let Some(place) = self.places.iter().find(|p| p.kind == kind) else { continue };
            // An XDG folder that is the home itself is not offered twice.
            let is_home = kind != PlaceKind::Home && Some(&place.path) == self.home.as_ref();
            if !is_home && fits(&place.path) {
                places.push((self.t(place.name).to_string(), place.path.clone()));
            }
        }
        groups.push(places);
        let marks = self
            .bookmarks
            .iter()
            .filter(|b| fits(&b.path))
            .map(|b| {
                let label = if b.label.is_empty() { file_name(&b.path) } else { b.label.clone() };
                (label, b.path.clone())
            })
            .collect();
        groups.push(marks);
        groups.retain(|g| !g.is_empty());
        groups
    }

    /// MNU-21: «Mover a ▸ · Copiar a ▸», after the rows of the item that
    /// are not this file's.
    pub(super) fn ui_open_item_menu(&mut self, ui: &mut egui::Ui, _e: &Entry) {
        let sources: Vec<PathBuf> = self.ui_open_menu_selection().into_iter().map(|e| e.path).collect();
        if sources.is_empty() || self.in_trash() {
            return;
        }
        self.menu_line(ui);
        for copy in [false, true] {
            let (icon, title) = if copy { ("copy", "Copiar a") } else { ("cut", "Mover a") };
            let sources = sources.clone();
            self.ui_open_submenu(ui, icon, self.t(title), move |app, ui| {
                for group in app.ui_open_targets(&sources) {
                    for (label, dest) in group {
                        if app.menu_row(ui, app.ui_look_folder_line(&dest), &label, "", true) {
                            app.acts.push(super::Act::UiOpen(Act::Transfer {
                                copy,
                                dest,
                                sources: sources.clone(),
                            }));
                        }
                    }
                    app.menu_line(ui);
                }
                if app.menu_row(ui, "", app.t("Elegir carpeta…"), "", true) {
                    app.acts.push(super::Act::UiOpen(Act::Choose {
                        copy,
                        sources: sources.clone(),
                    }));
                }
            });
        }
    }

    /// OPS-82: «Copiar a ▸» alone, for the items of an administrator's
    /// folder (ui_admin.rs).
    pub(super) fn ui_open_copy_to_menu(&mut self, ui: &mut egui::Ui, sources: Vec<PathBuf>) {
        self.ui_open_submenu(ui, "copy", self.t("Copiar a"), move |app, ui| {
            for group in app.ui_open_targets(&sources) {
                for (label, dest) in group {
                    if app.menu_row(ui, app.ui_look_folder_line(&dest), &label, "", true) {
                        app.acts.push(super::Act::UiOpen(Act::Transfer {
                            copy: true,
                            dest,
                            sources: sources.clone(),
                        }));
                    }
                }
                app.menu_line(ui);
            }
            if app.menu_row(ui, "", app.t("Elegir carpeta…"), "", true) {
                app.acts.push(super::Act::UiOpen(Act::Choose {
                    copy: true,
                    sources: sources.clone(),
                }));
            }
        });
    }

    /// MNU-29: the last row of the menu of an item.
    pub(super) fn ui_open_item_menu_end(&mut self, ui: &mut egui::Ui) {
        self.menu_line(ui);
        if self.menu_row(ui, "info", self.t("Propiedades"), "Alt+Intro", true) {
            let paths = self.ui_open_menu_selection().into_iter().map(|e| e.path).collect();
            self.acts.push(super::Act::UiOpen(Act::Properties(paths)));
        }
    }

    /// MNU-42: before «Copiar la ruta de la carpeta».
    pub(super) fn ui_open_terminal_row(&mut self, ui: &mut egui::Ui) {
        if self.in_trash() || self.error.is_some() {
            return;
        }
        if self.menu_row(ui, "terminal", self.t("Abrir terminal aquí"), "Mayús+F4", true) {
            self.acts.push(super::Act::UiOpen(Act::Terminal(self.path.clone())));
        }
    }

    /// MNU-56, «Propiedades de la carpeta».
    pub(super) fn ui_open_folder_menu(&mut self, ui: &mut egui::Ui) {
        if self.in_trash() || self.error.is_some() {
            return;
        }
        self.menu_line(ui);
        if self.menu_row(ui, "info", self.t("Propiedades de la carpeta"), "", true) {
            self.acts.push(super::Act::UiOpen(Act::Properties(vec![self.path.clone()])));
        }
    }

    // ---- moving and copying to a folder (MNU-31, OPS-60, OPS-61) ----

    /// Starts the job, after OPS-61's check; the folder goes to the front
    /// of `transfer/recent`.
    fn ui_open_transfer(&mut self, ctx: &egui::Context, copy: bool, dest: PathBuf, sources: Vec<PathBuf>) {
        if sources.is_empty() {
            return;
        }
        if let Some(inside) = sources.iter().find(|s| dest.starts_with(s)) {
            self.note = Some(fill(self.t("No se puede meter «%1» dentro de sí misma."), &[&file_name(inside)]));
            return;
        }
        let mut recent = self.settings.list("transfer/recent");
        let text = dest.to_string_lossy().into_owned();
        recent.retain(|r| *r != text);
        recent.insert(0, text);
        recent.truncate(8);
        self.settings.set_list("transfer/recent", &recent);
        self.save_settings();
        let doing = self.t(if copy { "Copiando" } else { "Moviendo" });
        let count = sources.len().to_string();
        self.note = Some(fill(self.t("%1 %2 elemento(s) a %3"), &[doing, &count, &file_name(&dest)]));
        let request = Request {
            kind: if copy { Kind::Copy } else { Kind::Move },
            sources,
            dest,
            lang: self.lang,
            exact: Vec::new(),
        };
        self.start_job(ctx, request, Purpose::Plain);
    }

    /// The dialogs and windows of this file, over the rest.
    pub(super) fn ui_open_windows(&mut self, ctx: &egui::Context) {
        self.ui_open_props_windows(ctx);
        self.ui_open_program_dialog(ctx);
        self.ui_open_with_dialog(ctx);
        self.ui_open_picker_dialog(ctx);
    }
}

/// A text as JSON writes it, quotes included.
fn json_text(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
