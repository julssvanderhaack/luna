//! Search by name and inside files, Ctrl+P, repeated files, batch rename, typing to jump (SRCH, JMP, DUP, REN).
//!
//! Part of `App` (see `app.rs`): what this file keeps is in [`State`], what
//! it does later in the frame is an [`Act`], and the window calls the
//! `ui_search_*` functions below at the places their names say.
//!
//! A search belongs to its panel ([`Search`], kept in `App::search` and in
//! each `Pane`): while it has results, `arrange` takes them instead of the
//! folder's listing, which goes on being kept up to date underneath, so
//! closing the search shows the folder again as it is. The dialogs (Ctrl+P,
//! duplicates, batch rename) are in `ui_search_dialogs.rs`.

use super::*;
use luna_core::filter::fold;
use luna_core::jump::{self, Visits};
use luna_core::search::{self, DateLimit, Limits, Outcome, SizeLimit};
use luna_platform::run;
use std::sync::atomic::{AtomicBool, Ordering};

#[path = "ui_search_dialogs.rs"]
mod dialogs;

/// PAN-61 with `behavior/typeToSearch` off: letters typed within this time
/// of each other make one name to jump to (Qt's `keyboardInputInterval`,
/// which Luna 1.5.1 leaves as it comes).
const TYPE_RESET: Duration = Duration::from_millis(400);

/// «Desplazamiento»: a view's scroll area, put back where it was when
/// there is an offset to give it.
pub(super) trait Restored {
    fn restored(self, y: Option<f32>) -> Self;
}

impl Restored for egui::ScrollArea {
    fn restored(self, y: Option<f32>) -> Self {
        match y {
            Some(y) => self.vertical_scroll_offset(y),
            None => self,
        }
    }
}

/// What this part of the window remembers (`App::ui_search`).
#[derive(Default)]
pub(super) struct State {
    jump: Option<dialogs::Jump>,
    dupes: Option<dialogs::Dupes>,
    batch: Option<dialogs::Batch>,
    /// JMP-06: the last folder told to zoxide, and the one the user is in
    /// since when (and whether it was already looked at).
    visits: Visits,
    visit: Option<(PathBuf, Instant, bool)>,
    /// Whether each program is installed, asked once.
    have: HashMap<&'static str, bool>,
    /// The tests: what would have been told to zoxide, what its list says,
    /// and the program that stands for `rg`.
    pub(super) told_zoxide: Vec<PathBuf>,
    pub(super) fake_zoxide: Option<String>,
    pub(super) rg: Option<PathBuf>,
    /// PAN-61 without typeToSearch: what was typed, and when last.
    typed: String,
    typed_at: Option<Instant>,
    /// «Desplazamiento»: where the view of each folder was scrolled to, and
    /// the offset to give the view of the folder being entered.
    pub(super) offsets: HashMap<PathBuf, f32>,
    restore: Option<(PathBuf, f32)>,
    /// The folder is entered by going back or forward: its offset comes back.
    returning: bool,
    /// The text fields of the filter bars, for ↓ (PAN-69).
    fields: Vec<egui::Id>,
}

/// What was asked for while drawing, done at the end of the frame.
pub(super) enum Act {
    /// MNU-18: the folder of a result, with it selected.
    Reveal(PathBuf),
    /// DUP-04: the window of repeated files below this folder.
    Dupes(PathBuf),
    /// JMP-01.
    Jump,
}

/// A search of one panel (SRCH-01 to 19).
#[derive(Default)]
pub(super) struct Search {
    /// «Subcarpetas» and «Contenido» (SRCH-01).
    pub(super) subfolders: bool,
    pub(super) contents: bool,
    /// The «Filtros» menu (PAN-67); also over the folder's listing (MOD-49).
    pub(super) limits: Limits,
    /// SRCH-02: when the text last changed, with «Subcarpetas» on.
    typed_at: Option<Instant>,
    running: Option<Running>,
    /// While `Some`, the panel shows these and not its folder (SRCH-06).
    pub(super) results: Option<Vec<Entry>>,
    /// Where the search started, for the «Ubicación» column (PAN-70).
    root: PathBuf,
    /// How it ended; `None` while it runs.
    pub(super) outcome: Option<Outcome>,
    /// The listing the results were last checked against (items that went away).
    generation: u64,
}

/// A search on its thread. Dropping it stops it (SRCH-15).
struct Running {
    cancel: Arc<AtomicBool>,
    rx: Receiver<Found>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

enum Found {
    Batch(Vec<Entry>),
    Over(Outcome),
}

impl App {
    /// At the end of the frame, for each act asked for.
    pub(super) fn ui_search_act(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Reveal(path) => {
                if let Some(folder) = path.parent() {
                    self.go(ctx, folder.to_owned());
                    self.select_after = vec![path];
                }
            }
            Act::Dupes(root) => self.dupes_open(ctx, root),
            Act::Jump => self.jump_open(ctx),
        }
    }

    /// At the start of each frame: what worker threads have sent.
    pub(super) fn ui_search_poll(&mut self, ctx: &egui::Context) {
        self.search_take(ctx);
        self.each_other(|app| app.search_take(ctx));
        if !self.filter_open && self.search.results.is_none() {
            // PAN-66: «Subcarpetas» starts as the setting says.
            self.search.subfolders = self.settings.bool("behavior/searchRecursive", false);
        }
        if self.ui_search.restore.as_ref().is_some_and(|(p, _)| *p != self.path) {
            self.ui_search.restore = None;
        }
        self.visit_tick(ctx);
        self.jump_take();
        self.dupes_take();
    }

    /// Before the keys of the window. `true` when a dialog of this file is
    /// open and the keys are its own.
    pub(super) fn ui_search_keys(&mut self, ctx: &egui::Context) -> bool {
        if self.ui_search.jump.is_some() {
            self.jump_keys(ctx);
            return true;
        }
        if self.ui_search.batch.is_some() {
            self.batch_keys(ctx);
            return true;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::P)) {
            self.jump_open(ctx); // KEY-11
            return true;
        }
        // PAN-69: ↓ in the filter goes to the view and, with nothing
        // selected, selects the first item.
        let fields = self.ui_search.fields.clone();
        if let Some(id) = fields.into_iter().find(|id| ctx.memory(|m| m.has_focus(*id))) {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)) {
                ctx.memory_mut(|m| m.surrender_focus(id));
                if self.selection.is_empty() {
                    if let Some(first) = self.shown.first().map(|e| e.path.clone()) {
                        self.selection.only(&first);
                        self.scroll_to_current = true;
                    }
                }
            }
            return false;
        }
        if !ctx.text_edit_focused() && self.renaming.is_none() && !self.path_typing {
            self.typed_in_view(ctx);
        }
        false
    }

    /// Rows for the menu of the selection; `e` is the item under the pointer.
    /// MNU-18, for the results of a search.
    pub(super) fn ui_search_item_reveal(&mut self, ui: &mut egui::Ui, e: &Entry) {
        let one = self.selection.len() == 1;
        if one && self.search.results.is_some() && self.menu_row(ui, "open", self.t("Abrir la carpeta que lo contiene"), "", true) {
            self.acts.push(super::Act::UiSearch(Act::Reveal(e.path.clone())));
        }
    }

    /// MNU-08.
    pub(super) fn ui_search_item_dupes(&mut self, ui: &mut egui::Ui, e: &Entry) {
        let one = self.selection.len() == 1;
        if one && e.is_dir && !self.in_trash() && self.menu_row(ui, "search", self.t("Buscar duplicados…"), "", true) {
            self.acts.push(super::Act::UiSearch(Act::Dupes(e.path.clone())));
        }
    }

    /// Rows for the menu of the folder's empty space.
    pub(super) fn ui_search_folder_menu(&mut self, ui: &mut egui::Ui) {
        // MNU-47.
        if !self.in_trash() && self.error.is_none() && self.menu_row(ui, "search", self.t("Buscar duplicados…"), "", true) {
            self.acts.push(super::Act::UiSearch(Act::Dupes(self.path.clone())));
        }
    }

    /// The dialogs and windows of this file, over the rest.
    pub(super) fn ui_search_windows(&mut self, ctx: &egui::Context) {
        self.jump_window(ctx);
        self.dupes_window(ctx);
        self.batch_window(ctx);
    }

    // ---- hooks of app.rs ----

    /// `arrange`: the results, while there is a search; else the folder.
    pub(super) fn ui_search_source(&self) -> &[Entry] {
        self.search.results.as_deref().unwrap_or(&self.listed)
    }

    /// `arrange`: the limits of the «Filtros» menu (MOD-47 to 49), if any.
    pub(super) fn ui_search_cut(&self) -> Option<search::Cut> {
        (!self.search.limits.is_any()).then(|| self.search.limits.now())
    }

    /// `close_filter` (SRCH-04, PAN-68): no text, no limits, no «Contenido»,
    /// «Subcarpetas» as the setting says, and the folder again.
    pub(super) fn ui_search_closed(&mut self) {
        self.search_stop();
        self.search.limits = Limits::default();
        self.search.contents = false;
        self.search.subfolders = self.settings.bool("behavior/searchRecursive", false);
    }

    /// `enter`: going to another folder closes the filter and the search
    /// (PAN-01, PAN-68, SRCH-15). Its view starts at the top, or where it
    /// was left when going back or forward.
    pub(super) fn ui_search_left(&mut self, to: &Path) {
        self.ui_search_closed();
        self.filter_open = false;
        let y = if std::mem::take(&mut self.ui_search.returning) {
            self.ui_search.offsets.get(to).copied().unwrap_or(0.0)
        } else {
            0.0
        };
        self.ui_search.restore = Some((to.to_owned(), y));
    }

    /// `go_back`, `go_forward`: the folder entered next keeps its offset.
    pub(super) fn ui_search_returning(&mut self) {
        self.ui_search.returning = true;
    }

    /// The views: the offset to scroll to once, now that the folder is there.
    pub(super) fn ui_search_scroll_back(&mut self) -> Option<f32> {
        match &self.ui_search.restore {
            Some((p, y)) if *p == self.path && !self.loading => {
                let y = *y;
                self.ui_search.restore = None;
                Some(y)
            }
            _ => None,
        }
    }

    /// The views: where they are scrolled to now.
    pub(super) fn ui_search_scrolled(&mut self, y: f32) {
        if !self.loading && self.ui_search.restore.is_none() {
            self.ui_search.offsets.insert(self.path.clone(), y);
        }
    }

    /// The status bar (SRCH-13): «Buscando… 12 resultados», «12 resultados».
    pub(super) fn ui_search_status(&self) -> Option<String> {
        let results = self.search.results.as_ref()?;
        if !self.selection.is_empty() {
            return None;
        }
        Some(match &self.search.outcome {
            Some(Outcome { error: Some(e), .. }) => e.clone(),
            outcome => search::status(results.len(), outcome.as_ref(), self.lang),
        })
    }

    /// The middle of an empty view (PAN-50): `Some` when it is this file's
    /// to say, with nothing to say while a search runs.
    pub(super) fn ui_search_message(&self) -> Option<Option<String>> {
        if !self.shown.is_empty() || self.error.is_some() {
            return None;
        }
        if let Some(results) = &self.search.results {
            return Some(match &self.search.outcome {
                None => None,
                Some(Outcome { error: Some(e), .. }) => Some(e.clone()),
                Some(o) if o.no_program || results.is_empty() => Some(search::status(0, Some(o), self.lang)),
                Some(_) => Some(self.t("Nada coincide con los filtros").to_string()),
            });
        }
        if !self.search.limits.is_any() && !self.filter.has_text() && !self.loading && !self.listed.is_empty() {
            return Some(Some(self.t("Nada coincide con los filtros").to_string()));
        }
        None
    }

    /// PAN-70: the title of a column; in results, «Tipo» is «Ubicación».
    pub(super) fn ui_search_column(&self, col: Col) -> &'static str {
        let results = col == Col::Type && self.search.results.is_some();
        self.t(if results { "Ubicación" } else { col.title() })
    }

    /// PAN-70: what the «Tipo» column says of a result, its place.
    pub(super) fn ui_search_location(&self, e: &Entry) -> Option<String> {
        self.search.results.as_ref()?;
        Some(search::location(&self.search.root, &e.path))
    }

    /// F2 with several selected (REN-01).
    pub(super) fn ui_search_batch_rename(&mut self) {
        self.batch_open();
    }

    // ---- the search ----

    /// PAN-65: there is no search in the trash, the virtual places nor
    /// root's folders: «Subcarpetas» and «Contenido» are not there, and
    /// Intro does nothing (Luna 1.5.1 still searched with Intro there,
    /// a search that could find nothing).
    pub(super) fn searchable(&self) -> bool {
        !self.in_trash() && !self.ui_places_virtual_here() && !self.ui_admin_here()
    }

    /// Is a search below the folder running now?
    #[cfg(test)]
    pub(super) fn ui_search_running(&self) -> bool {
        self.search.running.is_some()
    }

    fn have(&mut self, program: &'static str) -> bool {
        *self.ui_search.have.entry(program).or_insert_with(|| run::have_program(program))
    }

    /// SRCH-06, SRCH-07: a search of the text of the filter, on a thread of
    /// its own, in place of the one there was. `enter` searches with any
    /// length (SRCH-03).
    fn search_start(&mut self, ctx: &egui::Context, enter: bool) {
        self.search.typed_at = None;
        let contents = self.search.contents;
        if !self.searchable() || !search::worth_searching(&self.filter_text, contents, enter) {
            return;
        }
        let request = search::Request {
            root: self.path.clone(),
            pattern: self.filter_text.trim().to_string(),
            show_hidden: self.filter.show_hidden,
            skip: run::search_skips(&self.path),
        };
        let program = contents.then(|| match &self.ui_search.rg {
            Some(fake) => std::process::Command::new(fake),
            None => run::background_command("rg"),
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let (flag, ctx) = (cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            run::lower_thread_priority(); // a thread of its own, thrown away after
            let mut deliver = |batch: Vec<Entry>| {
                if tx.send(Found::Batch(batch)).is_ok() {
                    ctx.request_repaint();
                }
            };
            let outcome = match program {
                Some(program) => search::by_contents(&request, program, &flag, &mut deliver),
                None => search::by_name(&request, &flag, &mut deliver),
            };
            let _ = tx.send(Found::Over(outcome));
            ctx.request_repaint();
        });
        self.search.running = Some(Running { cancel, rx });
        self.search.results = Some(Vec::new());
        self.search.outcome = None;
        self.search.root = self.path.clone();
        self.search.generation = self.generation;
        self.filter.set_text("");
        self.selection.clear();
        self.arrange();
    }

    /// Back to the folder: the search is stopped and its results dropped.
    fn search_stop(&mut self) {
        self.search.running = None;
        self.search.typed_at = None;
        self.search.outcome = None;
        if self.search.results.take().is_some() {
            self.arrange();
        }
    }

    /// The text of the filter changed (SRCH-02).
    fn search_typed(&mut self) {
        if self.search.subfolders && self.searchable() {
            self.search.running = None; // what it was looking for is not wanted any more
            self.search.typed_at = Some(Instant::now());
            self.filter.set_text("");
        } else {
            self.filter.set_text(&self.filter_text);
            self.arrange();
        }
    }

    /// The text again, at once, as it is now (a switch was turned).
    fn search_again(&mut self, ctx: &egui::Context) {
        if self.filter_text.trim().is_empty() {
            self.search_stop();
        } else {
            self.search_start(ctx, true);
        }
    }

    /// One panel: the 350 ms after the last key, and what its search found.
    fn search_take(&mut self, ctx: &egui::Context) {
        if let Some(at) = self.search.typed_at {
            let left = search::TYPING_WAIT.saturating_sub(at.elapsed());
            if left.is_zero() {
                if search::worth_searching(&self.filter_text, self.search.contents, false) {
                    self.search_start(ctx, false);
                } else if self.filter_text.trim().is_empty() {
                    self.search_stop();
                } else {
                    self.search.typed_at = None;
                }
            } else {
                ctx.request_repaint_after(left);
            }
        }
        let mut found = Vec::new();
        if let Some(running) = &self.search.running {
            while let Ok(f) = running.rx.try_recv() {
                found.push(f);
            }
        }
        let mut changed = false;
        for f in found {
            match f {
                Found::Batch(batch) => {
                    if let Some(results) = self.search.results.as_mut() {
                        results.extend(batch);
                        changed = true;
                    }
                }
                Found::Over(outcome) => {
                    self.search.running = None;
                    if !outcome.cancelled {
                        self.search.outcome = Some(outcome);
                    }
                }
            }
        }
        // SRCH-17: results are not watched, but what Luna itself took away
        // (to the trash, renamed) goes from the list once the folder is
        // listed again.
        if self.search.results.is_some() && self.search.generation != self.generation && !self.loading {
            self.search.generation = self.generation;
            if let Some(results) = self.search.results.as_mut() {
                results.retain(|e| std::fs::symlink_metadata(&e.path).is_ok());
            }
            changed = true;
        }
        if changed {
            self.arrange();
        }
    }

    // ---- the bar (PAN-60 to 70) ----

    /// The bar under the folder while the filter is open: lens, field,
    /// «Subcarpetas», «Contenido», «Filtros» and the cross.
    pub(super) fn ui_search_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let y = rect.center().y;
        let mut right = rect.right() - 6.0;
        let close = Rect::from_center_size(pos2(right - 13.0, y), vec2(26.0, 26.0));
        right -= 30.0;
        if self.tool(ui, close, "close", 10.0, true, false, self.t("Cerrar (Esc)")).clicked() {
            self.close_filter();
            return;
        }
        let label = self.search.limits.label(self.lang);
        let resp = self.bar_button(ui, &mut right, y, &label, !self.search.limits.is_any());
        egui::Popup::menu(&resp).show(|ui| self.limits_menu(ui));
        let searchable = self.searchable();
        let have_rg = self.ui_search.rg.is_some() || self.have("rg");
        if searchable && have_rg && self.bar_button(ui, &mut right, y, self.t("Contenido"), self.search.contents).clicked() {
            // SRCH-03: «Contenido» brings «Subcarpetas» with it.
            self.search.contents = !self.search.contents;
            if self.search.contents {
                self.search.subfolders = true;
                self.filter.set_text("");
            }
            self.search_again(&ctx);
        }
        if searchable && self.bar_button(ui, &mut right, y, self.t("Subcarpetas"), self.search.subfolders).clicked() {
            self.search.subfolders = !self.search.subfolders;
            if self.search.subfolders {
                self.filter.set_text("");
                self.search_again(&ctx);
            } else {
                // SRCH-03: back to the folder, with the text as the quick filter.
                self.search.contents = false;
                self.search_stop();
                self.filter.set_text(&self.filter_text);
                self.arrange();
            }
        }

        let field = Rect::from_min_max(pos2(rect.left() + 6.0, rect.top() + 4.0), pos2(right - 2.0, rect.bottom() - 4.0));
        let p = ui.painter();
        p.rect_filled(field, look::radius(), c(self.theme.bg_dark));
        p.rect_stroke(field, look::radius(), Stroke::new(1.0, c(self.theme.accent)), egui::StrokeKind::Inside);
        lineicons::paint(
            p,
            Rect::from_center_size(field.left_center() + vec2(14.0, 0.0), vec2(16.0, 16.0)),
            "search",
            c(self.theme.fg_dim),
        );
        let hint = self.t(if self.search.contents {
            "Texto que contienen los archivos (aquí y en subcarpetas)"
        } else if searchable {
            "Filtrar por nombre (Intro busca en subcarpetas)"
        } else {
            "Filtrar por nombre"
        });
        let id = ui.scope_id().with("filtro");
        if !self.ui_search.fields.contains(&id) {
            self.ui_search.fields.push(id);
        }
        let size = self.ui_text();
        let edit = egui::TextEdit::singleline(&mut self.filter_text)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(size))
            .text_color(c(self.theme.fg))
            .hint_text(hint);
        let inner = Rect::from_min_max(field.left_top() + vec2(28.0, 0.0), field.right_bottom() - vec2(8.0, 0.0));
        let resp = ui.put(Rect::from_center_size(inner.center(), vec2(inner.width(), 22.0)), edit);
        if self.filter_focus {
            self.filter_focus = false;
            resp.request_focus();
            // What was typed in the view (PAN-61) goes on from the end.
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
                let end = egui::text::CCursor::new(self.filter_text.chars().count());
                state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
                state.store(ui.ctx(), id);
            }
        }
        if resp.changed() {
            self.search_typed();
        }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && searchable {
            // SRCH-03: Intro searches below, now, whatever the length.
            self.search.subfolders = true;
            self.filter.set_text("");
            self.search_start(&ctx, true);
        }
    }

    /// A button of the bar, with text, laid from the right.
    fn bar_button(&self, ui: &mut egui::Ui, right: &mut f32, y: f32, text: &str, checked: bool) -> Response {
        let w = self.galley(ui.painter(), text, self.ui_text(), Color32::WHITE, PLAIN).size().x + 22.0;
        let rect = Rect::from_min_size(pos2(*right - w, y - 13.0), vec2(w, 26.0));
        *right -= w + 4.0;
        ui.put(rect, egui::Button::selectable(checked, RichText::new(text).size(self.ui_text())))
    }

    /// SRCH-05, PAN-67: «Modificado» and «Tamaño», one choice in each.
    fn limits_menu(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.set_min_width(220.0);
        let dim = c(self.theme.fg_dim);
        ui.label(RichText::new(self.t("Modificado")).small().color(dim));
        for date in DateLimit::ALL {
            let on = self.search.limits.date == date;
            if self.menu_row(ui, if on { "check" } else { "" }, date.text(self.lang), "", true) {
                self.search.limits.date = date;
                self.arrange();
            }
        }
        self.menu_line(ui);
        ui.label(RichText::new(self.t("Tamaño")).small().color(dim));
        for size in SizeLimit::ALL {
            let on = self.search.limits.size == size;
            if self.menu_row(ui, if on { "check" } else { "" }, size.text(self.lang), "", true) {
                self.search.limits.size = size;
                self.arrange();
            }
        }
    }

    // ---- typing in the view (PAN-61) ----

    /// A printable character typed in the view, not a space, without Ctrl
    /// or Alt: into the filter, or (`behavior/typeToSearch` off) to the
    /// first item whose name starts with what was typed.
    fn typed_in_view(&mut self, ctx: &egui::Context) {
        let typed = ctx.input_mut(|i| {
            let mut typed = String::new();
            if i.modifiers.command || i.modifiers.ctrl || i.modifiers.alt {
                return typed;
            }
            i.events.retain(|event| match event {
                egui::Event::Text(t) if t.chars().next().is_some_and(|c| !c.is_whitespace() && !c.is_control()) => {
                    typed.push_str(t);
                    false
                }
                _ => true,
            });
            typed
        });
        if typed.is_empty() {
            return;
        }
        if self.settings.bool("behavior/typeToSearch", true) {
            self.filter_open = true;
            self.filter_focus = true;
            self.filter_text.push_str(&typed);
            self.search_typed();
            return;
        }
        let now = Instant::now();
        if self.ui_search.typed_at.is_none_or(|at| now.duration_since(at) > TYPE_RESET) {
            self.ui_search.typed.clear();
        }
        self.ui_search.typed_at = Some(now);
        self.ui_search.typed.push_str(&typed);
        let find = |shown: &[Entry], text: &str| {
            let text = fold(text);
            shown.iter().find(|e| fold(&e.display_name()).starts_with(&text)).map(|e| e.path.clone())
        };
        let hit = find(&self.shown, &self.ui_search.typed).or_else(|| {
            // Not that: a new name from this letter on.
            self.ui_search.typed = typed.clone();
            find(&self.shown, &typed)
        });
        if let Some(path) = hit {
            self.selection.only(&path);
            self.scroll_to_current = true;
        }
    }

    // ---- visits (JMP-06, PAN-09) ----

    fn visit_tick(&mut self, ctx: &egui::Context) {
        if self.ui_search.visits.never.is_empty() {
            if let Some(trash) = &self.trash {
                self.ui_search.visits.never.push(trash.clone());
            }
        }
        let here = self.path.clone();
        let due = match &mut self.ui_search.visit {
            Some((at_path, since, done)) if *at_path == here => {
                if *done {
                    false
                } else {
                    let left = jump::VISIT_WAIT.saturating_sub(since.elapsed());
                    if left.is_zero() && !self.loading {
                        *done = true;
                    } else {
                        ctx.request_repaint_after(left.max(Duration::from_millis(50)));
                    }
                    *done
                }
            }
            _ => {
                self.ui_search.visit = Some((here.clone(), Instant::now(), false));
                ctx.request_repaint_after(jump::VISIT_WAIT);
                false
            }
        };
        if due && self.error.is_none() && self.ui_search.visits.should_record(&here) {
            if self.fake_bin.is_some() {
                self.ui_search.told_zoxide.push(here); // a test: no program is started
            } else if self.have("zoxide") {
                run::zoxide_add(&here);
            }
        }
    }
}

#[cfg(test)]
#[path = "ui_search_tests.rs"]
mod tests;
