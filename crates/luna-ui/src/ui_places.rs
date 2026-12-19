//! Recientes, Destacados, the colour tags, the trash as a place, grouping, the bookmarks and devices of the sidebar (VIRT, TAG, GRP, OPS-40 on, SID).
//!
//! Part of `App` (see `app.rs`): what this file keeps is in [`State`], what
//! it does later in the frame is an [`Act`], and the window calls the
//! `ui_places_*` functions below at the places their names say.
//!
//! A virtual place (`recent:///`, `starred:///`, `tag:///N`) is a panel
//! whose `path` is that text: the listing thread gives the items of its
//! list instead of those of a folder, and everything else (history, tabs,
//! selection) works as for a folder. The trash is its real folder, listed
//! from the trash's own records so that each item knows where it came from.

use super::*;
use luna_core::group::{self, GroupBy};
use luna_core::marks::{self, Colour, Starred, Tags};
use luna_core::recent;
use luna_core::settings;
use luna_core::undo::Pair;
use luna_core::virt::Virtual;
use luna_platform::devices::{self, Unmounted};
use luna_platform::trashbin::{self, TrashDir, Trashed};
use std::sync::Mutex;

/// What the threads of this file send back.
enum Done {
    Restored {
        back: Vec<PathBuf>,
        errors: Vec<String>,
    },
    Emptied {
        errors: Vec<String>,
    },
    /// SID-09: the partitions not mounted, for the scan with that number.
    Unmounted(u64, Vec<Unmounted>),
    Mounted(Result<PathBuf, String>),
    Ejected {
        result: Result<(), String>,
        leave: bool,
    },
}

/// What this part of the window remembers (`App::ui_places`).
pub(super) struct State {
    /// The marks are read from the settings the first time they are needed.
    ready: bool,
    pub(super) tags: Tags,
    pub(super) starred: Starred,
    /// TAG-06: the colours the sidebar shows, those with something there.
    tag_colours: Vec<Colour>,
    /// The panels showing a virtual place list it again (VIRT-16, TAG-09).
    relist: bool,
    /// VIRT-20: each item of the trash by where it is now, with where it
    /// came from and when; filled by the listing thread.
    trashed: Arc<Mutex<HashMap<PathBuf, Trashed>>>,
    /// SID-02: the trash has something in it.
    trash_full: bool,
    /// VIRT-18: «¿Eliminar definitivamente todo lo que hay en la papelera?»
    confirm_empty: bool,
    /// A restore or an emptying is under way.
    busy: bool,
    /// OPS-04, OPS-07: the row of a restore or an emptying in the list of
    /// jobs: its title, how far it is (and its ✕), and since when.
    job: Option<(String, Arc<Control>, Instant)>,
    /// SID-03: where the bookmarks are kept (a file of its own in the tests).
    bookmarks_file: Option<PathBuf>,
    /// SID-26: the bookmark being renamed, the name being typed, and
    /// whether the dialog has just opened.
    pub(super) renaming: Option<(PathBuf, String, bool)>,
    /// SID-31: the bookmark being dragged, and the one it is over.
    moving: Option<PathBuf>,
    moving_over: Option<PathBuf>,
    /// SID-09.
    unmounted: Vec<Unmounted>,
    scan: u64,
    scanned_disks: Option<Vec<String>>,
    /// What the tests would have run, instead of running it.
    pub(super) commands: Vec<devices::Command>,
    /// The interface's font has «→».
    arrow: bool,
    tx: Sender<Done>,
    rx: Receiver<Done>,
}

impl Default for State {
    fn default() -> State {
        let (tx, rx) = channel();
        State {
            ready: false,
            tags: Tags::default(),
            starred: Starred::default(),
            tag_colours: Vec::new(),
            relist: false,
            trashed: Arc::default(),
            trash_full: false,
            confirm_empty: false,
            busy: false,
            job: None,
            bookmarks_file: None,
            renaming: None,
            moving: None,
            moving_over: None,
            unmounted: Vec::new(),
            scan: 0,
            scanned_disks: None,
            commands: Vec::new(),
            arrow: true,
            tx,
            rx,
        }
    }
}

/// What was asked for while drawing, done at the end of the frame.
pub(super) enum Act {
    /// TAG-03: the selection gets this colour; `None` takes it away.
    Tag(Option<Colour>),
    /// VIRT-14: the selection is starred, or no longer.
    Star(bool),
    /// VIRT-07: its folder, with it selected.
    OpenLocation(PathBuf),
    /// SID-21: «Abrir» of the sidebar's menu.
    Go(PathBuf),
    /// VIRT-19, OPS-43.
    Restore,
    /// VIRT-18: asks first.
    EmptyTrash,
    /// GRP-01.
    GroupBy(GroupBy),
    /// SID-06.
    AddBookmark(PathBuf),
    RemoveBookmark(PathBuf),
    RenameBookmark(PathBuf),
    /// SID-31: before that one, or the last.
    MoveBookmark {
        from: PathBuf,
        before: Option<PathBuf>,
    },
    /// SID-22.
    Mount(String),
    /// SID-24, SID-28: `leave` goes to the home folder after (the button).
    Eject {
        device: String,
        leave: bool,
    },
    /// SID-25: a section of the sidebar shown or hidden.
    Section(&'static str),
}

/// What a row of the sidebar is, for its menu (SID-25).
#[derive(Clone, PartialEq)]
enum Row {
    Place,
    Bookmark,
    Trash,
    Disk(String),
    Unmounted(String),
}

/// What a row of the sidebar shows at its left.
enum Mark<'a> {
    Icon(&'a str, &'a str),
    Dot(Colour),
}

/// A run of items: its first and its end, or its first and how many.
type Span = (usize, usize);

/// What the Marcadores header and the empty sidebar take, as a place to
/// let things go on.
const BOOKMARK_DROP: &str = "bookmark:///";

/// Seconds since 1970.
fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// OPS-46, WIN-85: the trash expires from one thread for the whole program.
static EXPIRY: std::sync::Once = std::sync::Once::new();

impl App {
    /// At the end of the frame, for each act asked for.
    pub(super) fn ui_places_act(&mut self, ctx: &egui::Context, act: Act) {
        self.ui_places_ready(ctx);
        match act {
            Act::Tag(colour) => {
                let paths: Vec<PathBuf> = self.selected().into_iter().map(|e| e.path).collect();
                self.ui_places_store(|ini| {
                    let mut tags = Tags::load(ini);
                    let changed = tags.set(&paths, colour);
                    tags.save(ini);
                    changed
                });
            }
            Act::Star(on) => {
                let paths: Vec<PathBuf> = self.selected().into_iter().map(|e| e.path).collect();
                self.ui_places_store(|ini| {
                    let mut starred = Starred::load(ini);
                    let changed = if on { starred.add(&paths) } else { starred.remove(&paths) };
                    starred.save(ini);
                    changed
                });
            }
            Act::OpenLocation(item) => {
                if let Some(folder) = item.parent() {
                    self.go(ctx, folder.to_owned());
                    self.select_after = vec![item];
                }
            }
            Act::Go(path) => self.go(ctx, path),
            Act::Restore => self.ui_places_restore(ctx),
            Act::EmptyTrash => self.ui_places.confirm_empty = true,
            Act::GroupBy(by) => {
                self.settings.set(GroupBy::KEY, by.setting());
                self.save_settings();
                self.arrange_all();
            }
            Act::AddBookmark(path) => {
                if !self.bookmarks.iter().any(|b| b.path == path) {
                    let label = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.bookmarks.push(Bookmark { label, path });
                    self.ui_places_save_bookmarks();
                }
            }
            Act::RemoveBookmark(path) if is_address(&path) => self.ui_places_edit_server(&path, None),
            Act::RemoveBookmark(path) => {
                self.bookmarks.retain(|b| b.path != path);
                self.ui_places_save_bookmarks();
            }
            Act::RenameBookmark(path) => {
                let uri = path.to_string_lossy();
                let label = match self.bookmarks.iter().find(|b| b.path == path) {
                    Some(b) => Some(b.label.clone()),
                    None => self.server_bookmarks.iter().find(|b| b.uri == uri).map(|b| b.label.clone()),
                };
                if let Some(label) = label {
                    self.ui_places.renaming = Some((path, label, true));
                }
            }
            Act::MoveBookmark { from, before } => {
                if before.as_ref() == Some(&from) {
                    return;
                }
                let Some(at) = self.bookmarks.iter().position(|b| b.path == from) else {
                    return;
                };
                let moved = self.bookmarks.remove(at);
                let to = before
                    .and_then(|b| self.bookmarks.iter().position(|x| x.path == b))
                    .unwrap_or(self.bookmarks.len());
                self.bookmarks.insert(to, moved);
                self.ui_places_save_bookmarks();
            }
            Act::Mount(device) => self.ui_places_device(ctx, devices::mount_command(&device), device, false),
            Act::Eject { device, leave } => self.ui_places_device(ctx, devices::unmount_command(&device), device, leave),
            Act::Section(key) => {
                let shown = self.ui_places_section(key);
                self.settings.set(key, !shown);
                self.save_settings();
            }
        }
    }

    /// At the start of each frame: what worker threads have sent.
    pub(super) fn ui_places_poll(&mut self, ctx: &egui::Context) {
        self.ui_places_ready(ctx);
        self.ui_places.arrow = ctx.fonts_mut(|f| f.has_glyph(&FontId::proportional(15.0), '→'));
        while let Ok(done) = self.ui_places.rx.try_recv() {
            match done {
                Done::Restored { back, errors } => {
                    self.ui_places.busy = false;
                    self.ui_places.job = None;
                    self.history.record(luna_core::undo::Step::Restore(back)); // UND-02
                    self.ui_places_after(ctx, errors);
                }
                Done::Emptied { errors } => {
                    self.ui_places.busy = false;
                    self.ui_places.job = None;
                    self.ui_places_after(ctx, errors);
                }
                Done::Unmounted(scan, list) => {
                    if scan == self.ui_places.scan {
                        self.ui_places.unmounted = list; // SID-09: a late answer is dropped
                    }
                }
                Done::Mounted(result) => {
                    self.disks = luna_platform::disks();
                    match result {
                        Ok(at) => self.go(ctx, at),
                        Err(e) => self.note = Some(e),
                    }
                }
                Done::Ejected { result, leave } => {
                    self.disks = luna_platform::disks();
                    match result {
                        Ok(()) if leave => {
                            if let Some(home) = self.home.clone() {
                                self.go(ctx, home);
                            }
                        }
                        Ok(()) => {}
                        Err(e) => self.note = Some(e),
                    }
                }
            }
        }
        // SID-09, SID-32: the partitions are looked at again when what is
        // mounted changes.
        let mounted: Vec<String> = self.disks.iter().map(|d| d.device.clone()).collect();
        if self.ui_places.scanned_disks.as_ref() != Some(&mounted) {
            self.ui_places.scanned_disks = Some(mounted);
            self.ui_places_scan(ctx);
        }
        if std::mem::take(&mut self.ui_places.relist) {
            let relist = |app: &mut App| {
                if Virtual::parse(&app.path.to_string_lossy()).is_some() {
                    app.refresh(ctx);
                }
            };
            relist(self);
            self.each_other(relist);
            self.ui_places_tag_colours();
        }
    }

    /// Before the keys of the window. `true` when a dialog of this file is
    /// open and the keys are its own.
    pub(super) fn ui_places_keys(&mut self, ctx: &egui::Context) -> bool {
        if self.ui_places.renaming.is_some() || self.ui_places.confirm_empty {
            return true;
        }
        // SID-06: Ctrl+D, not in a virtual place.
        if !ctx.text_edit_focused() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::D)) && !self.ui_places_no_new() && self.error.is_none() {
            self.acts.push(super::Act::UiPlaces(Act::AddBookmark(self.path.clone())));
        }
        false
    }

    /// Rows for the menu of the selection; `e` is the item under the pointer.
    /// MNU-18 to 20: «Abrir la carpeta que lo contiene», «Destacar» and
    /// «Etiqueta ▸».
    pub(super) fn ui_places_item_marks(&mut self, ui: &mut egui::Ui, e: &Entry) {
        // The view is being drawn: `shown` is not at hand, the selection is.
        let mut paths: Vec<PathBuf> = self.selection.paths().cloned().collect();
        paths.sort();
        let one = paths.len() == 1;
        if one && self.ui_places_virtual_here() {
            // VIRT-07.
            if self.menu_row(ui, "open", self.t("Abrir la carpeta que lo contiene"), "", true) {
                self.acts.push(super::Act::UiPlaces(Act::OpenLocation(e.path.clone())));
            }
        }
        // VIRT-14: «Quitar de destacados» only if all of them are.
        let all = self.ui_places.starred.all(&paths);
        let text = if all { "Quitar de destacados" } else { "Destacar" };
        if self.menu_row(ui, "star", self.t(text), "", !paths.is_empty()) {
            self.acts.push(super::Act::UiPlaces(Act::Star(!all)));
        }
        self.ui_places_tag_menu(ui, &paths);
    }

    /// MNU-28.
    pub(super) fn ui_places_item_bookmark(&mut self, ui: &mut egui::Ui, e: &Entry) {
        if self.selection.len() == 1 && e.is_dir && self.menu_row(ui, "bookmark", self.t("Añadir a marcadores"), "Ctrl+D", true) {
            self.acts.push(super::Act::UiPlaces(Act::AddBookmark(e.path.clone())));
        }
    }

    /// Rows for the menu of the folder's empty space.
    pub(super) fn ui_places_folder_menu(&mut self, ui: &mut egui::Ui) {
        self.ui_places_group_menu(ui);
    }

    /// The dialogs and windows of this file, over the rest.
    pub(super) fn ui_places_windows(&mut self, ctx: &egui::Context) {
        self.ui_places_empty_dialog(ctx);
        self.ui_places_rename_dialog(ctx);
    }

    // ---- the marks and where they are kept ----

    /// The first time: the marks from the settings, where the bookmarks
    /// are, how full the trash is, and the thread of the whole program.
    fn ui_places_ready(&mut self, ctx: &egui::Context) {
        if self.ui_places.ready {
            return;
        }
        self.ui_places.ready = true;
        self.ui_places.tags = Tags::load(&self.settings);
        self.ui_places.starred = Starred::load(&self.settings);
        self.ui_places_tag_colours();
        let test = self.fake_bin.is_some();
        self.ui_places.bookmarks_file = if test {
            self.settings_file.as_deref().and_then(Path::parent).map(|d| d.join("bookmarks"))
        } else {
            luna_platform::bookmarks_file()
        };
        if test {
            self.bookmarks = self.ui_places_bookmarks();
            self.server_bookmarks = self.ui_places_server_bookmarks();
        }
        self.ui_places_trash_changed();
        // OPS-46, OPS-47: 20 s after starting and every 6 h, in the background.
        if !test && trashbin::BROWSABLE {
            let file = self.settings_file.clone();
            EXPIRY.call_once(|| {
                std::thread::spawn(move || {
                    std::thread::sleep(trashbin::FIRST_CHECK);
                    loop {
                        let days = file.as_deref().map(|f| trashbin::days_setting(&Ini::load(f))).unwrap_or(0);
                        trashbin::expire_all(days, now_secs());
                        std::thread::sleep(trashbin::CHECK_EVERY);
                    }
                });
            });
        }
        ctx.request_repaint();
    }

    /// TAG-02, VIRT-09, VIRT-13: a change to the lists of the settings file,
    /// saved at once. It is made on the file as it is now on disk, so that
    /// what another window wrote meanwhile is kept, and on the window's own
    /// copy, which then takes the lists from the file.
    fn ui_places_store(&mut self, change: impl Fn(&mut Ini) -> bool) -> bool {
        let mut changed = change(&mut self.settings);
        if let Some(file) = self.settings_file.clone() {
            let mut on_disk = false;
            if let Err(e) = settings::update(&file, |ini| {
                on_disk = change(ini);
                on_disk
            }) {
                self.note = Some(format!("{}: {e}", file.display()));
            }
            changed |= on_disk;
            let fresh = Ini::load(&file);
            for key in [marks::TAGS_KEY, marks::STARRED_KEY, recent::KEY] {
                if let Some(value) = fresh.get(key) {
                    self.settings.set(key, value);
                }
            }
        }
        self.ui_places.tags = Tags::load(&self.settings);
        self.ui_places.starred = Starred::load(&self.settings);
        if changed {
            self.ui_places.relist = true;
        }
        changed
    }

    /// TAG-06: the colours that lead somewhere.
    fn ui_places_tag_colours(&mut self) {
        self.ui_places.tag_colours = self.ui_places.tags.used_where(|p| std::fs::symlink_metadata(p).is_ok());
    }

    /// TAG-04, VIRT-15, UND-08: the marks go with what was moved or
    /// renamed. Only the moves that did happen count.
    pub(super) fn ui_places_moved(&mut self, mut moves: Vec<Pair>) {
        moves.retain(|(from, to)| std::fs::symlink_metadata(to).is_ok() && (std::fs::symlink_metadata(from).is_err() || cfg!(windows)));
        if moves.is_empty() {
            return;
        }
        let (mut tags, mut starred) = (self.ui_places.tags.clone(), self.ui_places.starred.clone());
        if tags.follow(&moves) | starred.follow(&moves) {
            self.ui_places_store(|ini| {
                let (mut tags, mut starred) = (Tags::load(ini), Starred::load(ini));
                let changed = tags.follow(&moves) | starred.follow(&moves);
                tags.save(ini);
                starred.save(ini);
                changed
            });
        }
    }

    /// VIRT-08: the files opened from Luna go to Recientes.
    pub(super) fn ui_places_opened(&mut self, files: &[PathBuf]) {
        if files.is_empty() {
            return;
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        self.ui_places_store(|ini| recent::add(ini, files, now_ms));
    }

    /// After a job: the marks follow what moved; what was deleted from the
    /// trash loses its record (OPS-45); the trash may be full or empty now.
    pub(super) fn ui_places_job_over(&mut self, request: &Request, out: &Outcome) {
        match request.kind {
            Kind::Move => self.ui_places_moved(out.done.iter().map(|d| (d.from.clone(), d.to.clone())).collect()),
            Kind::Delete => {
                let trashed = self.ui_places.trashed.lock().map(|m| m.clone()).unwrap_or_default();
                for d in &out.done {
                    if let Some(item) = trashed.get(&d.from) {
                        let _ = std::fs::remove_file(&item.info);
                    }
                }
            }
            _ => {}
        }
        self.ui_places_trash_changed();
        self.ui_places_tag_colours();
    }

    /// SID-30, TAG-06, VIRT-14: what is let go on Destacados is starred,
    /// on a tag takes its colour, on Recientes does nothing; folders let go
    /// on the Marcadores header or the empty sidebar become bookmarks
    /// (SID-29). Says whether it was one of these.
    pub(super) fn ui_places_dropped(&mut self, paths: &[PathBuf], folder: &Path) -> bool {
        let place = folder.to_string_lossy();
        if place == BOOKMARK_DROP {
            for p in paths.iter().filter(|p| p.is_dir()) {
                self.acts.push(super::Act::UiPlaces(Act::AddBookmark(p.clone())));
            }
            return true;
        }
        let Some(virt) = Virtual::parse(&place) else { return false };
        let paths = paths.to_vec();
        match virt {
            Virtual::Recent => {}
            Virtual::Starred => {
                self.ui_places_store(|ini| {
                    let mut starred = Starred::load(ini);
                    let changed = starred.add(&paths);
                    starred.save(ini);
                    changed
                });
            }
            Virtual::Tag(colour) => {
                self.ui_places_store(|ini| {
                    let mut tags = Tags::load(ini);
                    let changed = tags.set(&paths, Some(colour));
                    tags.save(ini);
                    changed
                });
            }
        }
        true
    }

    // ---- virtual places ----

    /// The virtual place the panel shows, if it shows one.
    fn ui_places_virtual(&self) -> Option<Virtual> {
        Virtual::parse(&self.path.to_string_lossy())
    }

    pub(super) fn ui_places_virtual_here(&self) -> bool {
        self.ui_places_virtual().is_some()
    }

    /// The panel shows the trash itself (not a folder inside it).
    fn ui_places_at_trash(&self) -> bool {
        self.trash.as_deref() == Some(self.path.as_path())
    }

    /// VIRT-07: nothing new can be made here: no paste, no new folder or
    /// file, no link; nothing let go on it.
    pub(super) fn ui_places_no_new(&self) -> bool {
        self.in_trash() || self.ui_places_virtual_here()
    }

    /// VIRT-06: up from a virtual place or the trash is the home folder.
    pub(super) fn ui_places_up_home(&self) -> bool {
        self.ui_places_virtual_here() || self.ui_places_at_trash()
    }

    /// VIRT-02: the name of a virtual place or of the trash.
    pub(super) fn ui_places_name(&self, path: &Path) -> Option<String> {
        if self.trash.as_deref() == Some(path) {
            return Some(self.t("Papelera").to_string());
        }
        Virtual::parse(&path.to_string_lossy()).map(|v| v.name(self.lang).to_string())
    }

    /// PATH-08, VIRT-02: the path bar of a virtual place or the trash is
    /// one step with its name.
    pub(super) fn ui_places_crumb(&self) -> Option<Crumb> {
        let label = self.ui_places_name(&self.path)?;
        let icon = match self.ui_places_virtual() {
            Some(Virtual::Recent) => Some("recent"),
            Some(Virtual::Starred) => Some("star"),
            Some(Virtual::Tag(_)) => None,
            None => Some("trash"),
        };
        Some(Crumb {
            label,
            path: self.path.clone(),
            icon,
        })
    }

    /// VIRT-01: what is typed in the path bar can be a virtual place.
    pub(super) fn ui_places_typed(&mut self, ctx: &egui::Context, typed: &str) -> bool {
        if typed == "trash:///" {
            if let Some(trash) = self.trash.clone() {
                self.go(ctx, trash);
            }
            return true;
        }
        match Virtual::parse(typed) {
            Some(v) => {
                self.go(ctx, PathBuf::from(v.uri()));
                true
            }
            None => false,
        }
    }

    /// VIRT-03, VIRT-17: a virtual place or the trash is listed in another
    /// thread, as a folder is, and answers as a folder's listing does.
    /// `false` for a folder.
    pub(super) fn ui_places_request(&mut self, ctx: &egui::Context, path: &Path) -> bool {
        let virt = Virtual::parse(&path.to_string_lossy());
        if virt.is_none() && self.trash.as_deref() != Some(path) {
            return false;
        }
        self.ui_places_ready(ctx);
        self.free = None;
        let (generation, tx, ctx) = (self.generation, self.tx.clone(), ctx.clone());
        let path = path.to_owned();
        let test = self.fake_bin.is_some();
        let lang = self.lang;
        let bin = self.ui_places_test_bin();
        let trashed = self.ui_places.trashed.clone();
        let (ini, starred, tags) = (self.settings.clone(), self.ui_places.starred.clone(), self.ui_places.tags.clone());
        std::thread::spawn(move || {
            let started = Instant::now();
            let result = match virt {
                Some(Virtual::Recent) => {
                    // VIRT-10: never the user's own list in the tests.
                    let xbel = match luna_platform::recent_xbel().filter(|_| !test) {
                        Some(file) => std::fs::read_to_string(file).unwrap_or_default(),
                        None => String::new(),
                    };
                    Ok(luna_core::virt::present(&recent::files(&ini, &xbel)))
                }
                Some(Virtual::Starred) => Ok(luna_core::virt::present(&starred.paths())),
                Some(Virtual::Tag(colour)) => Ok(luna_core::virt::present(&tags.paths(colour))),
                None => {
                    let items = match &bin {
                        Some(dir) => Ok(trashbin::list(dir)),
                        None => trashbin::list_all(lang),
                    };
                    items.map(|items| {
                        // Where the trash is no folder (Windows) there is no item to show yet.
                        let entries = items.iter().filter(|i| !i.path.as_os_str().is_empty()).map(|i| Entry::read(&i.path)).collect();
                        if let Ok(mut map) = trashed.lock() {
                            *map = items.into_iter().map(|i| (i.path.clone(), i)).collect();
                        }
                        entries
                    })
                }
            };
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

    /// VIRT-05, VIRT-18: what an empty virtual place or trash says.
    pub(super) fn ui_places_empty_text(&self) -> Option<String> {
        if self.ui_places_at_trash() {
            return Some(self.t("La papelera está vacía").to_string());
        }
        let text = self.ui_places_virtual()?.empty_text(self.lang);
        // «→» where the font has it; the system's font may not.
        Some(if self.ui_places.arrow { text.to_string() } else { text.replace('→', "->") })
    }

    /// VIRT-03: in a virtual place the Type column says where each item
    /// is; in the trash, where it came from (VIRT-20).
    pub(super) fn ui_places_type(&self, e: &Entry) -> Option<String> {
        if self.ui_places_virtual_here() {
            return e.path.parent().map(|p| p.to_string_lossy().into_owned());
        }
        if self.ui_places_at_trash() {
            let map = self.ui_places.trashed.lock().ok()?;
            let original = map.get(&e.path)?.original.clone()?;
            return original.parent().map(|p| p.to_string_lossy().into_owned());
        }
        None
    }

    /// PRO-07, VIRT-20: where an item of the trash came from.
    pub(super) fn ui_places_original(&self, path: &Path) -> Option<PathBuf> {
        let map = self.ui_places.trashed.lock().ok()?;
        map.get(path)?.original.clone()
    }

    /// VIRT-03: the Type column is «Ubicación» in a virtual place.
    pub(super) fn ui_places_col_title(&self, col: Col) -> &'static str {
        if col == Col::Type && self.ui_places_virtual_here() {
            self.t("Ubicación")
        } else if col == Col::Type && self.ui_places_at_trash() {
            self.t("Ubicación original")
        } else {
            self.t(col.title())
        }
    }

    /// VIRT-20: the item of the trash, where it came from and when it went.
    pub(super) fn ui_places_tip(&self, e: &Entry) -> Option<String> {
        if !self.ui_places_at_trash() {
            return None;
        }
        let map = self.ui_places.trashed.lock().ok()?;
        let item = map.get(&e.path)?;
        let mut tip = e.path.to_string_lossy().into_owned();
        if let Some(original) = &item.original {
            tip.push_str(&format!("\n{} {}", self.t("Ubicación original:"), original.display()));
        }
        if let Some(when) = item.deleted {
            tip.push_str(&format!("\n{} {}", self.t("Eliminado:"), format::date_full(when, self.lang)));
        }
        Some(tip)
    }

    // ---- the trash ----

    /// In the tests, the trash folder of their own (see `FakeBin`).
    fn ui_places_test_bin(&self) -> Option<TrashDir> {
        self.fake_bin.as_ref().map(|bin| TrashDir::home(&bin.dir))
    }

    /// Where the trash is and whether it has anything (SID-02): after
    /// something went to it or left it. Where the system keeps no trash
    /// folder but lets it be listed (Windows), it is the place `trash:///`.
    pub(super) fn ui_places_trash_changed(&mut self) {
        match self.ui_places_test_bin() {
            Some(bin) => {
                self.ui_places.trash_full = !trashbin::is_empty(&bin);
                self.trash = Some(bin.files);
            }
            None => {
                self.trash = luna_platform::trash_folder().or_else(|| trashbin::BROWSABLE.then(|| PathBuf::from("trash:///")));
                self.ui_places.trash_full = trashbin::system_dirs().first().is_some_and(|d| !trashbin::is_empty(d));
            }
        }
    }

    /// VIRT-19, OPS-43: the selected items go back where they were, in
    /// another thread; the step can be undone (UND-02).
    fn ui_places_restore(&mut self, ctx: &egui::Context) {
        if self.ui_places.busy || !self.ui_places_at_trash() {
            return;
        }
        let items: Vec<Trashed> = {
            let Ok(map) = self.ui_places.trashed.lock() else { return };
            self.selected().iter().filter_map(|e| map.get(&e.path).cloned()).collect()
        };
        if items.is_empty() {
            return;
        }
        self.ui_places.busy = true;
        // OPS-04: «Restaurando «a.txt»» or «Restaurando 3 elementos».
        let what = match items.as_slice() {
            [one] => format!("«{}»", one.name.to_string_lossy()),
            many => format!("{} {}", many.len(), self.t("elementos")),
        };
        let control = Arc::new(Control::default());
        control.update(|p| p.files_total = items.len() as u64);
        self.ui_places.job = Some((format!("{} {what}", self.t("Restaurando")), control.clone(), Instant::now()));
        let (tx, ctx, lang, test) = (self.ui_places.tx.clone(), ctx.clone(), self.lang, self.fake_bin.is_some());
        std::thread::spawn(move || {
            let (mut back, mut errors) = (Vec::new(), Vec::new());
            for item in &items {
                // OPS-09: only cancelling stops it, between items.
                if control.cancelled() {
                    errors.push(luna_core::i18n::tr(lang, "Cancelado.").to_string());
                    break;
                }
                let restored = if test {
                    trashbin::restore(item, lang, &control)
                } else {
                    trashbin::restore_one(item, lang, &control)
                };
                match restored {
                    Ok(at) => back.push(at),
                    Err(e) => errors.push(e),
                }
                control.update(|p| p.files_done += 1);
                ctx.request_repaint();
            }
            let _ = tx.send(Done::Restored { back, errors });
            ctx.request_repaint();
        });
    }

    /// OPS-44: everything in the trash goes for good, in another thread.
    fn ui_places_empty(&mut self, ctx: &egui::Context) {
        if self.ui_places.busy {
            return;
        }
        self.ui_places.busy = true;
        let control = Arc::new(Control::default());
        self.ui_places.job = Some((self.t("Vaciando la papelera").to_string(), control.clone(), Instant::now()));
        let (tx, ctx, lang, bin) = (self.ui_places.tx.clone(), ctx.clone(), self.lang, self.ui_places_test_bin());
        std::thread::spawn(move || {
            let errors = match bin {
                Some(dir) => trashbin::empty(&dir, lang, &control),
                None => trashbin::empty_all(lang, &control),
            };
            let _ = tx.send(Done::Emptied { errors });
            ctx.request_repaint();
        });
    }

    /// OPS-07: the row of a restore or an emptying, as a copy's.
    pub(super) fn ui_places_job_rows(&mut self, ui: &mut egui::Ui) {
        let Some((title, control, started)) = self.ui_places.job.clone() else {
            return;
        };
        if self.job_row(ui, &title, &control.progress(), started) {
            control.cancel();
        }
    }

    pub(super) fn ui_places_has_job(&self) -> bool {
        self.ui_places.job.is_some()
    }

    /// After a restore or an emptying: every panel is listed again and
    /// what went wrong is told (WIN-92).
    fn ui_places_after(&mut self, ctx: &egui::Context, errors: Vec<String>) {
        // OPS-08: one that was only cancelled says nothing.
        let only_cancelled = errors.len() == 1 && errors[0] == self.t("Cancelado.");
        if !errors.is_empty() && !only_cancelled {
            self.problems = errors;
        }
        self.ui_places_trash_changed();
        self.reload(ctx);
        self.each_other(|app| app.refresh(ctx));
    }

    /// VIRT-18: over the list of the trash, what it is and «Vaciar papelera».
    pub(super) fn ui_places_bar(&mut self, ui: &mut egui::Ui) {
        if !self.ui_places_at_trash() {
            return;
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let t = self.theme.clone();
        let button_w = 150.0;
        let text = Rect::from_min_max(rect.left_top() + vec2(10.0, 0.0), pos2(rect.right() - button_w - 12.0, rect.bottom()));
        let label = self.t("Papelera: los elementos se pueden restaurar a su ubicación original.");
        self.text_in(ui.painter(), text, false, label, self.ui_text(), c(t.fg_dim), PLAIN);
        let button = Rect::from_min_size(pos2(rect.right() - button_w - 6.0, rect.top() + 4.0), vec2(button_w, 26.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(button));
        self.dialog_style(&mut child);
        child.spacing_mut().button_padding = vec2(8.0, 3.0);
        let clicked = child.add_sized(button.size(), egui::Button::new(self.t("Vaciar papelera"))).clicked();
        ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, c(t.muted)));
        if clicked {
            self.acts.push(super::Act::UiPlaces(Act::EmptyTrash));
        }
    }

    /// OPS-80: the menu of the trash's items. `true` when it was drawn.
    pub(super) fn ui_places_trash_item_menu(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.ui_places_at_trash() {
            return false;
        }
        if self.menu_row(ui, "restore", self.t("Restaurar"), "", !self.ui_places.busy) {
            self.acts.push(super::Act::UiPlaces(Act::Restore));
        }
        if self.menu_row(ui, "cancel", self.t("Eliminar definitivamente"), "Supr", true) {
            self.acts.push(super::Act::DeleteForGood);
        }
        self.menu_line(ui);
        self.menu_row(ui, "info", self.t("Propiedades"), "Alt+Intro", false);
        true
    }

    /// OPS-80: on the empty part of the trash, only «Vaciar papelera».
    pub(super) fn ui_places_trash_folder_menu(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.ui_places_at_trash() {
            return false;
        }
        if self.menu_row(ui, "trash", self.t("Vaciar papelera"), "", !self.ui_places.busy) {
            self.acts.push(super::Act::UiPlaces(Act::EmptyTrash));
        }
        true
    }

    /// VIRT-18, FALLO-12: emptying always asks first; «No» is the default.
    fn ui_places_empty_dialog(&mut self, ctx: &egui::Context) {
        if !self.ui_places.confirm_empty {
            return;
        }
        let mut answer =
            ctx.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, Key::Enter) || i.consume_key(egui::Modifiers::NONE, Key::Escape)).then_some(false));
        egui::Modal::new(egui::Id::unique("vaciar papelera"))
            .frame(self.dialog_frame())
            .show(ctx, |ui| {
                self.dialog_style(ui);
                ui.set_width(400.0);
                ui.label(RichText::new(self.t("Vaciar papelera")).size(self.scaled(15.0)).strong());
                ui.add_space(4.0);
                ui.label(self.t("¿Eliminar definitivamente todo lo que hay en la papelera?"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(self.t("Sí")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(self.t("No")).clicked() {
                        answer = Some(false);
                    }
                });
            });
        if let Some(yes) = answer {
            self.ui_places.confirm_empty = false;
            if yes {
                self.ui_places_empty(ctx);
            }
        }
    }

    // ---- tags and the menu ----

    /// TAG-07: the dot of a tag, at the upper right of the icon, a circle
    /// with a ring of the background's colour.
    pub(super) fn ui_places_dot(&self, p: &Painter, rect: Rect, e: &Entry) {
        let Some(colour) = self.ui_places.tags.of(&e.path) else { return };
        let side = rect.width().min(rect.height());
        let d = (side * 0.18).clamp(8.0, 16.0).min(side * 0.6);
        let centre = pos2(rect.right() - 2.0 - d / 2.0, rect.top() + 2.0 + d / 2.0);
        self.ui_places_paint_dot(p, centre, d, colour);
    }

    /// TAG-07: in the views of rows (compact, lists, tree, columns) the dot
    /// goes 6 px after the name, 42 % of the text's size (6 to 10 px), and
    /// never out of the name's cell.
    pub(super) fn ui_places_dot_after_name(&self, p: &Painter, cell: Rect, text: &str, size: f32, face: super::Face, e: &Entry) {
        let Some(colour) = self.ui_places.tags.of(&e.path) else { return };
        let d = (size * 0.42).clamp(6.0, 10.0);
        let width = p.layout_job(self.job(text, size, Color32::WHITE, face)).size().x;
        let x = (cell.left() + width + 6.0 + d / 2.0).min(cell.right() - d / 2.0);
        self.ui_places_paint_dot(p, pos2(x, cell.center().y), d, colour);
    }

    fn ui_places_paint_dot(&self, p: &Painter, centre: Pos2, d: f32, colour: Colour) {
        let ring = (d * 0.16).max(1.5);
        p.circle_filled(centre, d / 2.0, c(self.theme.bg));
        p.circle_filled(centre, d / 2.0 - ring, c(colour.rgb(&self.theme)));
    }

    /// A row of a menu with the dot of a colour as its icon (TAG-08: 60 %
    /// of the side) and a tick when the whole selection has it.
    fn ui_places_dot_row(&self, ui: &mut egui::Ui, colour: Colour, checked: bool) -> bool {
        let text = colour.name(self.lang);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(200.0), self.menu_row_h()), Sense::click());
        let t = &self.theme;
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, look::radius_small(), look::selection(t));
        }
        self.ui_places_paint_dot(p, rect.left_center() + vec2(16.0, 0.0), 16.0 * 0.6 + 2.0, colour);
        self.text(
            p,
            rect.left_center() + vec2(32.0, 0.0),
            Align2::LEFT_CENTER,
            text,
            self.ui_text(),
            c(t.fg),
            PLAIN,
        );
        if checked {
            lineicons::paint(
                p,
                Rect::from_center_size(rect.right_center() - vec2(18.0, 0.0), vec2(14.0, 14.0)),
                "check",
                c(t.fg),
            );
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::MenuItem, true, checked, text));
        let clicked = resp.clicked();
        if clicked {
            ui.close();
        }
        clicked
    }

    /// TAG-05: «Etiqueta ▸»: the seven colours, the one all the selection
    /// has ticked, and «Quitar etiqueta» if any has one.
    fn ui_places_tag_menu(&mut self, ui: &mut egui::Ui, paths: &[PathBuf]) {
        let common = self.ui_places.tags.common(paths);
        let any = self.ui_places.tags.any(paths);
        ui.spacing_mut().button_padding = vec2(10.0, 6.0);
        let label = self.menu_text(self.t("Etiqueta"));
        let mut chosen = None;
        let resp = ui.menu_button(label, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for colour in Colour::ALL {
                if self.ui_places_dot_row(ui, colour, common == Some(colour)) {
                    chosen = Some(Act::Tag(Some(colour)));
                }
            }
            self.menu_line(ui);
            if self.menu_row(ui, "", self.t("Quitar etiqueta"), "", any) {
                chosen = Some(Act::Tag(None));
            }
        });
        // The icon of the submenu: the common colour, or blue.
        let at = resp.response.rect.left_center() + vec2(16.0, 0.0);
        self.ui_places_paint_dot(ui.painter(), at, 16.0 * 0.6 + 2.0, common.unwrap_or(Colour::Blue));
        if let Some(act) = chosen {
            self.acts.push(super::Act::UiPlaces(act));
            ui.close();
        }
    }

    // ---- grouping the icon view (GRP) ----

    fn ui_places_group_by(&self) -> GroupBy {
        GroupBy::from_setting(self.settings.int(GroupBy::KEY, 0))
    }

    /// GRP-01: only the icon view groups.
    pub(super) fn ui_places_grouping(&self) -> bool {
        self.view == View::Icons && self.ui_places_group_by() != GroupBy::Nothing
    }

    /// GRP-01: «Agrupar por ▸», in the icon view only.
    pub(super) fn ui_places_group_menu(&mut self, ui: &mut egui::Ui) {
        if self.view != View::Icons {
            return;
        }
        let now = self.ui_places_group_by();
        ui.spacing_mut().button_padding = vec2(10.0, 6.0);
        let label = self.menu_text(self.t("Agrupar por"));
        let mut chosen = None;
        ui.menu_button(label, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for by in [GroupBy::Nothing, GroupBy::Kind, GroupBy::Date] {
                if self.menu_row(ui, if by == now { "check" } else { "" }, by.name(self.lang), "", true) {
                    chosen = Some(by);
                }
            }
        });
        if let Some(by) = chosen {
            self.acts.push(super::Act::UiPlaces(Act::GroupBy(by)));
            ui.close();
        }
    }

    /// GRP-02 to 04: the items one group after another, and of each item
    /// the number of its group.
    pub(super) fn ui_places_lay_out(&self, top: Vec<Entry>) -> (Vec<Entry>, Vec<u16>) {
        let groups = group::groups(&top, self.ui_places_group_by(), self.order, &self.names, self.lang);
        let (mut shown, mut levels) = (Vec::new(), Vec::new());
        for (k, g) in groups.into_iter().enumerate() {
            levels.extend(std::iter::repeat_n(k.min(u16::MAX as usize) as u16, g.entries.len()));
            shown.extend(g.entries);
        }
        (shown, levels)
    }

    /// The groups of the grouped view (their first item and how many they
    /// have) and its rows of `per_row` items at most (first, end).
    fn ui_places_group_rows(levels: &[u16], per_row: usize) -> (Vec<Span>, Vec<Span>) {
        let (mut heads, mut rows) = (Vec::new(), Vec::new());
        let mut start = 0;
        while start < levels.len() {
            let end = (start..levels.len()).find(|&i| levels[i] != levels[start]).unwrap_or(levels.len());
            heads.push((start, end - start));
            let mut at = start;
            while at < end {
                rows.push((at, (at + per_row).min(end)));
                at += per_row;
            }
            start = end;
        }
        (heads, rows)
    }

    /// GRP-07: ↑ and ↓ to the next row, which may be in the next group,
    /// to the item of the nearest column; the page keys, a window's height.
    pub(super) fn ui_places_group_keys(&mut self, ctx: &egui::Context) -> bool {
        if !self.ui_places_grouping() || self.shown.is_empty() {
            return false;
        }
        let page = self.page_rows.max(1) as i64;
        let pressed = ctx.input_mut(|i| {
            let extend = i.modifiers.shift;
            [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::PageDown, page), (Key::PageUp, -page)]
                .into_iter()
                .find_map(|(key, by)| i.consume_key(egui::Modifiers::NONE, key).then_some((by, extend)))
        });
        let Some((by, extend)) = pressed else { return false };
        let (_, rows) = App::ui_places_group_rows(&self.levels, self.per_row.max(1));
        let at = self.selection.current().and_then(|c| self.shown.iter().position(|e| e.path == c));
        let Some(at) = at else {
            self.selection.step(&self.shown, i64::MIN, false); // GRP-07: to the first
            return true;
        };
        let Some(row) = rows.iter().position(|&(s, e)| (s..e).contains(&at)) else {
            return false;
        };
        let column = at - rows[row].0;
        let to_row = (row as i64 + by).clamp(0, rows.len() as i64 - 1) as usize;
        let (start, end) = rows[to_row];
        let to = (start + column).min(end - 1);
        self.selection.step(&self.shown, to as i64 - at as i64, extend);
        true
    }

    /// GRP-05, GRP-06, GRP-08, GRP-09: the icon view by groups: a heading
    /// over each, its items in rows of their own, centred.
    pub(super) fn ui_places_icon_groups(&mut self, ui: &mut egui::Ui) {
        let t = self.theme.clone();
        let icon = ICON_SIZES[self.icon_zoom];
        let line_h = self
            .galley(ui.painter(), "Ág", self.ui_text(), Color32::WHITE, PLAIN)
            .size()
            .y
            .max((self.ui_text() * 1.42).round());
        // PAN-35: with `look/iconStyle` = 2, the tiles of the icon view (ui_look.rs).
        let tiles = self.ui_look_measure(ui);
        let cell = tiles
            .as_ref()
            .map_or(vec2((icon + 60.0).max(128.0), (icon + 3.0 * line_h + 22.0).round()), |m| m.cell);
        let margin = 4.0;
        let per_row = (((ui.available_width() - 12.0 - 2.0 * margin) / cell.x).floor() as usize).max(1);
        let head_h = 2.0 * line_h + 8.0;
        let (heads, rows) = App::ui_places_group_rows(&self.levels, per_row);
        // Where each row starts, from the top of everything: a heading
        // before the first row of each group.
        let (mut ys, mut head_ys, mut first_rows) = (Vec::new(), Vec::new(), Vec::new());
        let mut y = 0.0;
        for &(start, _) in &rows {
            let first = heads.iter().any(|h| h.0 == start);
            if first {
                head_ys.push(y);
                y += head_h;
            }
            first_rows.push(first);
            ys.push(y);
            y += cell.y;
        }
        let total = y + 4.0;
        let shown = std::mem::take(&mut self.shown);
        let levels = std::mem::take(&mut self.levels);
        self.per_row = per_row;
        self.across = 1;
        self.page_rows = ((ui.available_height() / cell.y) as usize).max(1);
        let current = self.selection.current().and_then(|c| shown.iter().position(|e| e.path == c));
        let by = self.ui_places_group_by();
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_viewport(ui, |ui, viewport| {
            ui.set_min_size(vec2(ui.available_width(), total));
            let origin = ui.min_rect().min;
            let full_w = ui.max_rect().width();
            let left = origin.x + ((full_w - per_row as f32 * cell.x) / 2.0).max(margin);
            let row_of = |i: usize| rows.iter().position(|&(s, e)| (s..e).contains(&i));
            let place = |i: usize| row_of(i).map(|r| Rect::from_min_size(pos2(left + (i - rows[r].0) as f32 * cell.x, origin.y + ys[r]), cell));
            if let (true, Some(at)) = (self.scroll_to_current, current) {
                if let (Some(r), Some(mut rect)) = (row_of(at), place(at)) {
                    if first_rows[r] {
                        rect.min.y -= head_h; // GRP-08: with its heading
                    }
                    ui.scroll_to_rect(rect, None);
                }
                self.scroll_to_current = false;
            }
            if let Some(band) = self.band_rect(ui, origin.y) {
                let hits = (0..shown.len()).filter(|&i| {
                    place(i).is_some_and(|space| {
                        let item = match &tiles {
                            Some(m) => m.item(space, 0.0, 1),
                            None => Rect::from_min_size(pos2(space.center().x - icon / 2.0 - 7.0, space.top()), vec2(icon + 14.0, icon + 14.0 + line_h)),
                        };
                        band.intersects(item)
                    })
                });
                let kept = self.band.as_ref().map(|b| b.kept.clone()).unwrap_or_default();
                self.selection.band(&shown, &kept, hits);
            }
            let seen = viewport.y_range();
            // GRP-06: the name in bold, the count dimmed 10 px after it, a line under them.
            for (k, &(start, count)) in heads.iter().enumerate() {
                let top = head_ys[k];
                if top > seen.max || top + head_h < seen.min {
                    continue;
                }
                let title = group::groups(&shown[start..start + 1], by, self.order, &self.names, self.lang)
                    .into_iter()
                    .next()
                    .map(|g| g.title)
                    .unwrap_or_default();
                // Only seen by screen readers (and the tests); a click on it is one on the empty part (GRP-09).
                let head = Rect::from_min_size(pos2(origin.x, origin.y + top), vec2(full_w, head_h));
                let resp = ui.interact(head, ui.scope_id().with(("encabezado", k)), Sense::hover());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &title));
                let p = ui.painter();
                let at = pos2(origin.x + 6.0, origin.y + top + line_h * 0.5 + 2.0);
                let name = self.text(p, at, Align2::LEFT_TOP, &title, self.ui_text(), c(t.fg), BOLD);
                self.text(
                    p,
                    pos2(name.right() + 10.0, name.top()),
                    Align2::LEFT_TOP,
                    &count.to_string(),
                    self.ui_text(),
                    c(t.fg_dim),
                    PLAIN,
                );
                let line_y = (name.bottom() + 4.0).round() + 0.5;
                p.hline(origin.x + 6.0..=origin.x + full_w - 6.0, line_y, Stroke::new(1.0, c(t.muted)));
            }
            for (r, &(start, end)) in rows.iter().enumerate() {
                let top = ys[r];
                if top > seen.max || top + cell.y < seen.min {
                    continue;
                }
                for i in start..end {
                    let space = Rect::from_min_size(pos2(left + (i - start) as f32 * cell.x, origin.y + top), cell);
                    match &tiles {
                        Some(m) => self.ui_look_tile(ui, space, m, &shown[i], &shown, (r, i - start)),
                        None => self.ui_places_icon_cell(ui, &shown, i, space, icon, line_h),
                    }
                }
            }
        });
        self.shown = shown;
        self.levels = levels;
    }

    /// One item of the grouped view, drawn as the icon view draws its own.
    #[allow(clippy::too_many_arguments)]
    fn ui_places_icon_cell(&mut self, ui: &mut egui::Ui, shown: &[Entry], i: usize, space: Rect, icon: f32, line_h: f32) {
        let t = self.theme.clone();
        let e = &shown[i];
        let selected = self.selection.contains(&e.path);
        let editing = self.renaming.as_ref().is_some_and(|r| r.path == e.path);
        let mut job = self.job(&e.display_name(), self.ui_text(), self.name_color(e), PLAIN);
        job.halign = Align::Center;
        job.wrap = TextWrapping {
            max_width: space.width() - 14.0,
            max_rows: 3,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        let name = ui.painter().layout_job(job);
        let w = (icon.max(name.size().x) + 14.0).min(space.width() - 6.0);
        let item = Rect::from_min_size(pos2(space.center().x - w / 2.0, space.top()), vec2(w, icon + 14.0 + name.size().y));
        let resp = ui.interact(item, ui.scope_id().with(("grupo", i)), Sense::click_and_drag());
        let p = ui.painter();
        if selected {
            p.rect_filled(item, 3, alpha(t.accent, 75));
        } else if resp.hovered() {
            p.rect_filled(item, 3, alpha(t.accent, 28));
        }
        self.current_mark(p, item, e);
        self.file_icon(
            p,
            Rect::from_min_size(pos2(space.center().x - icon / 2.0, space.top() + 6.0), vec2(icon, icon)),
            e,
        );
        if editing {
            let field = Rect::from_min_size(pos2(space.left() + 3.0, space.top() + icon + 8.0), vec2(space.width() - 6.0, line_h + 6.0));
            self.rename_field(ui, field, true);
        } else {
            p.galley(pos2(space.center().x, space.top() + icon + 10.0), name, self.name_color(e));
            let resp = resp.on_hover_text(self.tip(e));
            self.item_clicks(&resp, e, shown);
        }
    }

    // ---- the sidebar ----

    /// SID-25: a section of the sidebar is shown (`sidebar/places`,
    /// `sidebar/bookmarks`, `sidebar/devices`).
    pub(super) fn ui_places_section(&self, key: &str) -> bool {
        self.settings.bool(key, true)
    }

    /// SID-03: the bookmarks of the file this window uses.
    pub(super) fn ui_places_bookmarks(&self) -> Vec<Bookmark> {
        match &self.ui_places.bookmarks_file {
            Some(file) => luna_platform::bookmarks_in(file),
            None if self.ui_places.ready => Vec::new(),
            None => luna_platform::bookmarks(),
        }
    }

    /// SID-03: the bookmarks of servers, from the same file.
    pub(super) fn ui_places_server_bookmarks(&self) -> Vec<luna_platform::ServerBookmark> {
        match &self.ui_places.bookmarks_file {
            Some(file) => luna_platform::server_bookmarks_in(file),
            None if self.ui_places.ready => Vec::new(),
            None => luna_platform::server_bookmarks(),
        }
    }

    /// SID-05: the whole file again; nothing is said if it cannot be written.
    fn ui_places_save_bookmarks(&mut self) {
        if let Some(file) = &self.ui_places.bookmarks_file {
            let _ = luna_platform::save_bookmarks(file, &self.bookmarks);
        }
    }

    /// A row of the sidebar: 26 px (32 with a usage bar), its mark, its
    /// name, and an eject button in its last 34 px when there is one.
    /// Says also whether that button was clicked.
    #[allow(clippy::too_many_arguments)]
    fn ui_places_row(
        &self,
        ui: &mut egui::Ui,
        mark: Mark,
        label: &str,
        here: bool,
        dim: bool,
        usage: Option<f32>,
        tip: &str,
        drag: bool,
        eject: Option<&str>,
    ) -> (Response, bool) {
        // SID-14: icon + {4, 10, 16} by `sidebar/spacing`, never less than the text.
        let icon_px = luna_core::setkeys::int(&self.settings, "sidebar/iconSize") as f32;
        let row = (icon_px + [4.0, 10.0, 16.0][luna_core::setkeys::int(&self.settings, "sidebar/spacing").clamp(0, 2) as usize])
            .max((self.side_text() * 1.5).round());
        let height = if usage.is_some() { row + 6.0 } else { row };
        let sense = if drag { Sense::click_and_drag() } else { Sense::click() };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let t = &self.theme;
        let p = ui.painter();
        let mark_rect = Rect::from_min_max(rect.left_top() + vec2(5.0, 0.0), rect.right_bottom() - vec2(4.0, 0.0));
        if here {
            p.rect_filled(mark_rect, look::radius_small(), alpha(t.accent, 70));
        } else if resp.hovered() {
            p.rect_filled(mark_rect, look::radius_small(), alpha(t.fg, 18));
        }
        let middle = rect.top() + row / 2.0;
        let color = c(if dim { t.fg_dim } else { t.fg });
        let icon = Rect::from_center_size(pos2(rect.left() + 9.0 + icon_px / 2.0, middle), vec2(icon_px, icon_px));
        match mark {
            Mark::Icon(symbolic, drawing) => self.side_icon(p, icon, symbolic, drawing, color),
            Mark::Dot(colour) => self.ui_places_paint_dot(p, icon.center(), icon_px * 0.6 + 2.0, colour),
        }
        let right = if eject.is_some() { 34.0 } else { 8.0 };
        let text = Rect::from_min_max(pos2(rect.left() + 14.0 + icon_px, rect.top()), pos2(rect.right() - right, rect.top() + row));
        self.side_wants(ui, 14.0 + icon_px, label, self.side_text(), right);
        self.text_in(p, text, false, label, self.side_text(), color, PLAIN);
        if let Some(used) = usage {
            // SID-10: 3 px, from under the text to 36 px before the edge; red when over 90 %.
            let track = Rect::from_min_max(
                pos2(rect.left() + 20.0 + icon_px, rect.top() + row - 3.0),
                pos2((rect.right() - 36.0).max(rect.left() + 30.0 + icon_px), rect.top() + row),
            );
            p.rect_filled(track, 1.5, c(t.muted));
            let mut fill = track;
            fill.set_width(track.width() * used.clamp(0.0, 1.0));
            p.rect_filled(fill, 1.5, c(if used > 0.9 { t.red } else { t.accent }));
        }
        let mut ejected = false;
        if let Some(device) = eject {
            // SID-24: the last 34 px of the row.
            let button = Rect::from_center_size(pos2(rect.right() - 19.0, middle), vec2(24.0, 22.0));
            let b = ui.interact(button, ui.scope_id().with(("expulsar", device)), Sense::click());
            let tip = self.t("Expulsar");
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
            if b.hovered() {
                ui.painter().rect_filled(button, look::radius_small(), look::hover(t));
            }
            lineicons::paint(ui.painter(), Rect::from_center_size(button.center(), vec2(14.0, 14.0)), "eject", color);
            ejected = b.on_hover_text(tip).clicked();
        }
        let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
        (resp, ejected)
    }

    /// Recientes, Destacados and Papelera (SID-02); the bookmarks (SID-03
    /// to 06, SID-31), the tags (SID-07, TAG-06) and the devices (SID-08,
    /// SID-09, SID-22, SID-24).
    pub(super) fn ui_places_sidebar(&mut self, ui: &mut egui::Ui, target: &mut Option<PathBuf>, dropping: &mut Option<(PathBuf, Rect)>) {
        let places = self.ui_places_section("sidebar/places");
        if places {
            for (uri, symbolic, drawing, name) in [
                ("recent:///", "document-open-recent-symbolic", "recent", "Recientes"),
                ("starred:///", "starred-symbolic", "starred", "Destacados"),
            ] {
                let path = PathBuf::from(uri);
                let (row, _) = self.ui_places_row(ui, Mark::Icon(symbolic, drawing), self.t(name), self.path == path, false, None, "", false, None);
                // VIRT-12: nothing is let go on Recientes; on Destacados it is starred.
                let row = if uri == "starred:///" {
                    self.dropping_on(row, Some(&path), dropping)
                } else {
                    row
                };
                self.ui_places_side_menu_of(&row, Some(&path), Row::Place);
                if row.clicked() {
                    *target = Some(path);
                }
            }
            let trash = self.trash.clone();
            let (symbolic, drawing) = if self.ui_places.trash_full {
                ("user-trash-full-symbolic", "trash-full")
            } else {
                ("user-trash-symbolic", "trash")
            };
            let here = trash.as_ref() == Some(&self.path);
            let (row, _) = self.ui_places_row(ui, Mark::Icon(symbolic, drawing), self.t("Papelera"), here, false, None, "", false, None);
            let row = self.dropping_on(row, trash.as_ref(), dropping);
            self.ui_places_side_menu_of(&row, trash.as_ref(), Row::Trash);
            if row.clicked() {
                if let Some(t) = trash {
                    *target = Some(t);
                }
            }
        }

        if self.ui_places_section("sidebar/bookmarks") {
            let top = ui.cursor().top();
            self.side_header(ui, "Marcadores");
            let header = Rect::from_min_max(pos2(ui.max_rect().left(), top), pos2(ui.max_rect().right(), ui.cursor().top()));
            self.ui_places_bookmark_drop(ui, header, dropping);
            self.ui_places.moving_over = None;
            for b in self.bookmarks.clone() {
                if self.places.iter().any(|p| p.path == b.path) {
                    continue; // SID-04: already under Lugares
                }
                let missing = !b.path.is_dir();
                let tip = b.path.to_string_lossy().into_owned();
                let mark = Mark::Icon("folder-symbolic", "folder");
                let (row, _) = self.ui_places_row(ui, mark, &b.label, self.path == b.path, missing, None, &tip, true, None);
                // SID-31: dragged onto another, it goes before it.
                if row.drag_started_by(egui::PointerButton::Primary) {
                    self.ui_places.moving = Some(b.path.clone());
                }
                if let Some(moving) = self.ui_places.moving.clone() {
                    if row.contains_pointer() {
                        self.ui_places.moving_over = Some(b.path.clone());
                        if moving != b.path {
                            ui.painter()
                                .hline(row.rect.x_range(), row.rect.top() + 0.5, Stroke::new(2.0, c(self.theme.accent)));
                        }
                    }
                }
                let row = self.dropping_on(row, Some(&b.path), dropping);
                self.ui_places_side_menu_of(&row, Some(&b.path), Row::Bookmark);
                if row.clicked() && !missing {
                    *target = Some(b.path.clone());
                }
            }
            self.ui_remote_bookmarks(ui);
        }

        // SID-07: a row for each colour in use, while Lugares is shown.
        let colours = self.ui_places.tag_colours.clone();
        if places && !colours.is_empty() {
            self.side_header(ui, "Etiquetas");
            for colour in colours {
                let path = PathBuf::from(Virtual::Tag(colour).uri());
                let (row, _) = self.ui_places_row(ui, Mark::Dot(colour), colour.name(self.lang), self.path == path, false, None, "", false, None);
                let row = self.dropping_on(row, Some(&path), dropping);
                self.ui_places_side_menu_of(&row, Some(&path), Row::Place);
                if row.clicked() {
                    *target = Some(path);
                }
            }
        }

        if self.ui_places_section("sidebar/devices") {
            self.side_header(ui, "Dispositivos");
            for d in self.disks.clone() {
                let system = d.mount.parent().is_none();
                let name = if d.name.is_empty() {
                    self.t("Sistema de archivos").to_string()
                } else {
                    d.name.clone()
                };
                let tip = devices::tip(&d, self.lang);
                let mark = if system || !d.removable {
                    Mark::Icon("drive-harddisk-symbolic", "drive")
                } else {
                    Mark::Icon("drive-removable-media-symbolic", "usb")
                };
                let eject = devices::ejectable(&d).then_some(d.device.as_str());
                let (row, ejected) = self.ui_places_row(ui, mark, &name, self.path == d.mount, false, Some(d.usage()), &tip, false, eject);
                let row = self.dropping_on(row, Some(&d.mount), dropping);
                let kind = if eject.is_some() { Row::Disk(d.device.clone()) } else { Row::Place };
                self.ui_places_side_menu_of(&row, Some(&d.mount), kind);
                if ejected {
                    self.acts.push(super::Act::UiPlaces(Act::Eject {
                        device: d.device.clone(),
                        leave: true,
                    }));
                } else if row.clicked() {
                    *target = Some(d.mount.clone());
                }
            }
            // SID-09: what is plugged in and not mounted, dimmed; a click mounts it.
            for u in self.ui_places.unmounted.clone() {
                let mark = Mark::Icon("drive-removable-media-symbolic", "usb");
                let (row, _) = self.ui_places_row(ui, mark, &u.name(self.lang), false, true, None, &u.tip(self.lang), false, None);
                self.ui_places_side_menu_of(&row, None, Row::Unmounted(u.device.clone()));
                if row.clicked() {
                    self.acts.push(super::Act::UiPlaces(Act::Mount(u.device.clone())));
                }
            }
        }
    }

    /// The empty part of the sidebar under the last row: its menu (SID-25),
    /// folders let go there become bookmarks (SID-29), and a bookmark
    /// dragged there goes last (SID-31).
    pub(super) fn ui_places_side_rest(&mut self, ui: &mut egui::Ui, dropping: &mut Option<(PathBuf, Rect)>) {
        let size = vec2(ui.available_width(), ui.available_height().max(24.0));
        let rest = ui.allocate_response(size, Sense::click());
        self.ui_places_bookmark_drop(ui, rest.rect, dropping);
        self.ui_places_side_menu_of(&rest, None, Row::Place);
        if let Some(from) = self.ui_places.moving.clone() {
            if ui.input(|i| i.pointer.any_released() || !i.pointer.any_down()) {
                self.ui_places.moving = None;
                let before = self.ui_places.moving_over.take();
                self.acts.push(super::Act::UiPlaces(Act::MoveBookmark { from, before }));
            }
        }
    }

    /// SID-29: folders dragged over `rect` would become bookmarks.
    fn ui_places_bookmark_drop(&self, ui: &egui::Ui, rect: Rect, dropping: &mut Option<(PathBuf, Rect)>) {
        let folders = self.dragging.as_ref().is_some_and(|d| d.iter().any(|p| p.is_dir()));
        let over = ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| rect.contains(p));
        if folders && over && self.ui_places_section("sidebar/bookmarks") {
            *dropping = Some((PathBuf::from(BOOKMARK_DROP), rect));
        }
    }

    /// SID-23, SID-25 for the rows of `app.rs`: a place with its folder.
    pub(super) fn ui_places_side_menu(&mut self, row: &Response, path: Option<&PathBuf>) {
        self.ui_places_side_menu_of(row, path, Row::Place);
    }

    /// SID-23: the middle button opens it in a new tab. SID-25: the menu
    /// of a row of the sidebar, or of its empty part (`path` `None`).
    fn ui_places_side_menu_of(&mut self, row: &Response, path: Option<&PathBuf>, kind: Row) {
        if let Some(path) = path {
            if row.middle_clicked() {
                self.acts.push(super::Act::NewTab(path.clone()));
            }
        }
        egui::Popup::context_menu(row).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.set_min_width(240.0);
            let mut more = false;
            if let Some(path) = path {
                if self.menu_row(ui, "open", self.t("Abrir"), "", true) {
                    self.acts.push(super::Act::UiPlaces(Act::Go(path.clone())));
                }
                if self.menu_row(ui, "newtab", self.t("Abrir en pestaña nueva"), "", true) {
                    self.acts.push(super::Act::NewTab(path.clone()));
                }
                if self.menu_row(ui, "split", self.t("Abrir en el otro panel"), "", true) {
                    self.acts.push(super::Act::OpenInOther(path.clone()));
                }
                more = true;
            }
            match (&kind, path) {
                (Row::Bookmark, Some(path)) => {
                    self.menu_line(ui);
                    if self.menu_row(ui, "edit", self.t("Renombrar marcador…"), "", true) {
                        self.acts.push(super::Act::UiPlaces(Act::RenameBookmark(path.clone())));
                    }
                    if self.menu_row(ui, "close", self.t("Quitar marcador"), "", true) {
                        self.acts.push(super::Act::UiPlaces(Act::RemoveBookmark(path.clone())));
                    }
                }
                (Row::Disk(device), _) => {
                    self.menu_line(ui);
                    if self.menu_row(ui, "eject", self.t("Expulsar"), "", true) {
                        let device = device.clone();
                        self.acts.push(super::Act::UiPlaces(Act::Eject { device, leave: false }));
                    }
                }
                (Row::Unmounted(device), _) => {
                    if self.menu_row(ui, "mount", self.t("Montar"), "", true) {
                        self.acts.push(super::Act::UiPlaces(Act::Mount(device.clone())));
                    }
                    more = true;
                }
                (Row::Trash, Some(_)) => {
                    self.menu_line(ui);
                    if self.menu_row(ui, "trash", self.t("Vaciar papelera"), "", !self.ui_places.busy) {
                        self.acts.push(super::Act::UiPlaces(Act::EmptyTrash));
                    }
                }
                _ => {}
            }
            if more {
                self.menu_line(ui);
            }
            for (key, text) in [
                ("sidebar/places", "Mostrar lugares"),
                ("sidebar/bookmarks", "Mostrar marcadores"),
                ("sidebar/devices", "Mostrar dispositivos"),
            ] {
                let on = self.ui_places_section(key);
                if self.menu_row(ui, if on { "check" } else { "" }, self.t(text), "", true) {
                    self.acts.push(super::Act::UiPlaces(Act::Section(key)));
                }
            }
        });
    }

    /// SID-26 for a server's bookmark (kept as its address): renamed, or
    /// taken out with `None`; nothing is said if the file cannot be written.
    fn ui_places_edit_server(&mut self, uri: &Path, label: Option<&str>) {
        if let Some(file) = self.ui_places.bookmarks_file.clone() {
            let _ = luna_platform::remote::edit_bookmark(&file, &uri.to_string_lossy(), label);
            self.server_bookmarks = luna_platform::server_bookmarks_in(&file);
        }
    }

    /// SID-26: «Renombrar marcador»: «Nombre:» with the name it has.
    fn ui_places_rename_dialog(&mut self, ctx: &egui::Context) {
        let Some((path, mut text, fresh)) = self.ui_places.renaming.take() else {
            return;
        };
        let (enter, escape) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
            )
        });
        let mut answer = if escape {
            Some(false)
        } else if enter {
            Some(true)
        } else {
            None
        };
        egui::Modal::new(egui::Id::unique("renombrar marcador"))
            .frame(self.dialog_frame())
            .show(ctx, |ui| {
                self.dialog_style(ui);
                ui.set_width(380.0);
                ui.label(RichText::new(self.t("Renombrar marcador")).size(self.scaled(15.0)).strong());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(self.t("Nombre:"));
                    let field = ui.add(egui::TextEdit::singleline(&mut text).desired_width(280.0));
                    if fresh {
                        field.request_focus();
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(self.t("Aceptar")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(self.t("Cancelar")).clicked() {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            Some(true) if is_address(&path) => self.ui_places_edit_server(&path, Some(text.trim())),
            Some(true) => {
                // Trimmed; empty or the folder's own name takes the label away.
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let label = text.trim();
                let label = if label.is_empty() { name } else { label.to_string() };
                if let Some(b) = self.bookmarks.iter_mut().find(|b| b.path == path) {
                    b.label = label;
                }
                self.ui_places_save_bookmarks();
            }
            Some(false) => {}
            None => self.ui_places.renaming = Some((path, text, false)),
        }
    }

    // ---- devices ----

    /// SID-09: the partitions not mounted, looked for in another thread.
    /// The tests only note the command.
    fn ui_places_scan(&mut self, ctx: &egui::Context) {
        if !devices::SUPPORTED {
            return;
        }
        self.ui_places.scan += 1;
        if self.fake_bin.is_some() {
            self.ui_places.commands.push(devices::lsblk_command());
            return;
        }
        let (scan, tx, ctx) = (self.ui_places.scan, self.ui_places.tx.clone(), ctx.clone());
        let mounted = self.ui_places.scanned_disks.clone().unwrap_or_default();
        std::thread::spawn(move || {
            let list = devices::unmounted(&mounted);
            if tx.send(Done::Unmounted(scan, list)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    /// SID-22, SID-24: mounting or ejecting, in another thread; the one
    /// place where those programs are started, and where the tests only
    /// note what would have run.
    fn ui_places_device(&mut self, ctx: &egui::Context, command: devices::Command, device: String, leave: bool) {
        if !devices::SUPPORTED {
            return;
        }
        if self.fake_bin.is_some() {
            self.ui_places.commands.push(command);
            return;
        }
        let mount = command == devices::mount_command(&device);
        let (tx, ctx, lang) = (self.ui_places.tx.clone(), ctx.clone(), self.lang);
        std::thread::spawn(move || {
            let done = if mount {
                Done::Mounted(devices::mount(&device, lang))
            } else {
                Done::Ejected {
                    result: devices::eject(&device, lang),
                    leave,
                }
            };
            if tx.send(done).is_ok() {
                ctx.request_repaint();
            }
        });
    }
}

#[cfg(test)]
#[path = "ui_places_tests.rs"]
mod tests;

/// A bookmark of a server is kept by its address (`sftp://…`), not a path.
fn is_address(path: &Path) -> bool {
    path.to_string_lossy().contains("://")
}
