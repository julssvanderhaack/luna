//! The system's file chooser (CHO-07 to 15): the window of one request,
//! which is the main window in a mode of its own, so that its sidebar and
//! its panel of files are the very same (CHO-07); and the setting that
//! makes Luna the desktop's chooser (SET-19, CHO-16 to 21).
//!
//! Each request is a process of its own (`luna-rs --chooser-dialog`,
//! started by the service, `luna_platform::chooser_bus`): the toolkit can
//! make one event loop per process and cannot hide a window on Wayland,
//! so a service with no window of its own (CHO-01) shows each dialog
//! apart, and closing one (CHO-05) is ending its process.
//!
//! In the mode the header has only back, forward, up and the path bar;
//! the foot has the name, the filters, accept and cancel; there are no
//! tabs, no second panel and no terminal (CHO-09); opening a file is
//! choosing it (CHO-12); nothing is saved in the settings or the session.

use super::*;
use luna_core::chooser::{self as cho, Answer, Decision, Kind, Now, Request};
use luna_platform::chooser::Setup;
use std::sync::Mutex;

/// Where the dialog leaves its answer: None is cancelled.
pub(super) type Slot = Arc<Mutex<Option<Answer>>>;

/// What this part of the window remembers (`App::ui_chooser`).
#[derive(Default)]
pub(super) struct State {
    /// The request this window shows; None in the main window.
    pub(super) dialog: Option<Box<Dialog>>,
    /// SET-19: the portal's setup, looked for once; None hides the setting.
    pub(super) setup: Option<Option<Setup>>,
    /// CHO-16: what went wrong turning it on or off.
    pub(super) error: Option<String>,
}

pub(super) struct Dialog {
    pub(super) kind: Kind,
    pub(super) title: String,
    pub(super) options: cho::Options,
    /// CHO-10: the filter chosen, by its place.
    pub(super) filter: Option<usize>,
    /// SaveFile's «Nombre:».
    pub(super) name: String,
    /// CHO-08: the name gets the focus on the first frame.
    focus_name: bool,
    /// The selection of the last frame, to see it change (CHO-12).
    seen: Vec<PathBuf>,
    /// The selection the dialog starts with, until it is there.
    started: Vec<PathBuf>,
    /// CHO-14, 15: «Reemplazar», with the paths a yes gives.
    pub(super) ask: Option<(String, Vec<PathBuf>)>,
    answer: Slot,
    /// Accepted or cancelled: the window is closing.
    pub(super) over: bool,
}

/// The texts of CHO-07 in the language of the window; what the
/// application asked for, as it came.
fn fixed(lang: Lang, text: &str) -> String {
    match text {
        "Abrir" => tr(lang, "Abrir"),
        "Guardar" => tr(lang, "Guardar"),
        "Elegir" => tr(lang, "Elegir"),
        other => other,
    }
    .to_string()
}

impl App {
    /// Turns this window into the dialog of `request`; its answer goes to
    /// `answer` when it ends. Nothing it changes is saved from now on.
    pub(crate) fn ui_chooser_begin(&mut self, ctx: &egui::Context, request: Request, answer: Slot) {
        let home = self.home.clone().unwrap_or_else(luna_platform::root);
        let start = cho::start(&request.options, &home, &|p| p.is_dir());
        // The items' paths are made from the folder's: both as the disk says.
        let folder = std::fs::canonicalize(&start.folder).unwrap_or(start.folder);
        let select: Vec<PathBuf> = start.select.iter().filter_map(|s| s.file_name()).map(|n| folder.join(n)).collect();
        self.settings_file = None;
        self.other = None;
        if self.fake_bin.is_none() {
            // Only the real window: the tests must not touch the user's clipboard.
            self.system_clip = luna_platform::clipboard::Clipboard::new();
        }
        self.ui_chooser.dialog = Some(Box::new(Dialog {
            kind: request.kind,
            title: fixed(self.lang, cho::title(request.kind, &request.title)),
            filter: request.options.first_filter(),
            focus_name: request.kind == Kind::Save,
            name: start.name,
            seen: Vec::new(),
            // The file selected at the start does not lend its name over
            // `current_name` (CHO-08).
            started: select.clone(),
            ask: None,
            answer,
            over: false,
            options: request.options,
        }));
        self.back.clear();
        self.forward.clear();
        self.select_after = select;
        self.enter(ctx, folder);
    }

    /// CHO-10, from `arrange`: is this item shown?
    pub(super) fn ui_chooser_shows(&self, e: &Entry) -> bool {
        match &self.ui_chooser.dialog {
            Some(d) => d.options.shows(d.filter, &e.name.to_string_lossy(), kind::mime(e), e.is_dir),
            None => true,
        }
    }

    /// CHO-12: in the dialog, opening files is choosing them and
    /// accepting; no program is started. False in the main window.
    pub(super) fn ui_chooser_files(&mut self, ctx: &egui::Context, files: &[PathBuf]) -> bool {
        let Some(d) = self.ui_chooser.dialog.as_mut() else { return false };
        if files.is_empty() {
            return true;
        }
        if d.kind == Kind::Save {
            if let Some(name) = files[0].file_name() {
                d.name = name.to_string_lossy().into_owned();
            }
        }
        self.selection.only_these(&self.shown, files);
        self.ui_chooser_accept(ctx);
        true
    }

    /// CHO-09: «Abrir en pestaña nueva» and «otro panel» go there in the
    /// same dialog. False in the main window.
    pub(super) fn ui_chooser_go(&mut self, ctx: &egui::Context, path: &Path) -> bool {
        if self.ui_chooser.dialog.is_none() {
            return false;
        }
        self.go(ctx, path.to_path_buf());
        true
    }

    fn ui_chooser_selected(&self) -> Vec<(PathBuf, bool)> {
        self.selected().iter().map(|e| (e.path.clone(), e.is_dir)).collect()
    }

    /// CHO-11.
    fn ui_chooser_can_accept(&self) -> bool {
        let Some(d) = &self.ui_chooser.dialog else { return false };
        let selected = self.ui_chooser_selected();
        let now = Now {
            here: &self.path,
            here_real: self.path.is_dir(),
            selected: &selected,
            name: &d.name,
        };
        cho::can_accept(d.kind, &d.options, &now)
    }

    /// CHO-13 to 15.
    pub(super) fn ui_chooser_accept(&mut self, ctx: &egui::Context) {
        let selected = self.ui_chooser_selected();
        let Some(d) = self.ui_chooser.dialog.as_mut() else { return };
        let now = Now {
            here: &self.path,
            here_real: self.path.is_dir(),
            selected: &selected,
            name: &d.name,
        };
        let exists = |p: &Path| p.symlink_metadata().is_ok();
        match cho::accept(d.kind, &d.options, &now, &exists, &|p| p.is_dir(), self.lang) {
            Decision::Stay => {}
            Decision::Enter(folder, clear) => {
                if clear {
                    d.name.clear();
                }
                self.go(ctx, folder);
            }
            Decision::Ask(text, paths) => d.ask = Some((text, paths)),
            Decision::Give(paths) => self.ui_chooser_end(ctx, Some(paths)),
        }
    }

    /// Accepted with `paths` (CHO-04), or cancelled with None: the answer
    /// is left and the window closes.
    pub(super) fn ui_chooser_end(&mut self, ctx: &egui::Context, paths: Option<Vec<PathBuf>>) {
        let Some(d) = self.ui_chooser.dialog.as_mut() else { return };
        if let Some(paths) = paths {
            if let Ok(mut slot) = d.answer.lock() {
                *slot = Some(Answer {
                    uris: cho::uris(&paths),
                    filter: d.filter,
                });
            }
        }
        d.ask = None;
        d.over = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// CHO-12: while saving, a file picked lends its name.
    fn ui_chooser_name_from_selection(&mut self) {
        let selected = self.ui_chooser_selected();
        let Some(d) = self.ui_chooser.dialog.as_mut() else { return };
        let paths: Vec<PathBuf> = selected.iter().map(|(p, _)| p.clone()).collect();
        if paths == d.seen {
            return;
        }
        if !d.started.is_empty() && paths == d.started {
            d.started.clear();
            d.seen = paths;
            return;
        }
        d.seen = paths;
        if let Some(name) = cho::name_from_selection(d.kind, &selected) {
            d.name = name;
        }
    }

    /// The keys of the dialog, before the window's: true while the
    /// question owns them.
    fn ui_chooser_keys(&mut self, ctx: &egui::Context) -> bool {
        let Some(d) = &self.ui_chooser.dialog else { return false };
        if d.ask.is_some() {
            return true;
        }
        let (none, shift, ctrl) = (egui::Modifiers::NONE, egui::Modifiers::SHIFT, egui::Modifiers::COMMAND);
        // What would open tabs, panels, terminals, windows or the settings.
        ctx.input_mut(|i| {
            for (m, k) in [
                (none, Key::F3),
                (none, Key::F4),
                (shift, Key::F4),
                (none, Key::F6),
                (ctrl, Key::T),
                (ctrl, Key::W),
                (ctrl, Key::N),
                (ctrl, Key::Tab),
                (ctrl, Key::Comma),
            ] {
                i.consume_key(m, k);
            }
        });
        // Esc cancels, unless it is undoing something else first.
        let busy = self.dragging.is_some() || self.renaming.is_some() || self.path_typing || self.filter_open;
        if !busy && ctx.input_mut(|i| i.consume_key(none, Key::Escape)) {
            self.ui_chooser_end(ctx, None);
            return true;
        }
        false
    }

    /// One frame of the dialog (CHO-07), in place of the main window's.
    pub(super) fn ui_chooser_frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.window_w = ui.max_rect().width();
        self.take_listings(&ctx);
        self.poll_jobs(&ctx);
        self.ui_settings_poll(&ctx);
        self.ui_open_poll(&ctx);
        self.ui_places_poll(&ctx);
        self.ui_search_poll(&ctx);
        self.ui_media_poll(&ctx);
        self.ui_tools_poll(&ctx);
        self.ui_look_poll(&ctx);
        self.ui_remote_poll(&ctx);
        self.ui_admin_poll(&ctx);
        self.refresh_when_due(&ctx);
        self.ui_chooser_name_from_selection();
        if !self.ui_chooser_keys(&ctx) {
            self.keys(&ctx);
        }
        self.renaming_drawn = false;
        let title = self.ui_chooser.dialog.as_ref().map(|d| d.title.clone()).unwrap_or_default();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));

        let t = self.theme.clone();
        let line = Stroke::new(1.0, c(t.muted));
        let dark = egui::Frame::NONE.fill(c(t.bg_dark));
        let cards = self.ui_look_cards();
        self.ui_look_window_back(ui);
        let header = egui::Panel::top("cabecera")
            .frame(self.ui_look_band(
                ui_look::Band::Header,
                dark.inner_margin(egui::Margin {
                    left: 6,
                    right: 6,
                    top: 4,
                    bottom: 5,
                }),
            ))
            .show_separator_line(false)
            .resizable(false)
            .show(ui, |ui| self.ui_chooser_header(ui));
        let r = header.response.rect;
        if !cards {
            ui.painter().hline(r.x_range(), r.bottom() - 0.5, line);
        }
        let foot = egui::Panel::bottom("pie-selector")
            .frame(dark.inner_margin(egui::Margin::symmetric(10, 8)))
            .show_separator_line(false)
            .resizable(false)
            .show(ui, |ui| self.ui_chooser_foot(ui));
        let r = foot.response.rect;
        ui.painter().hline(r.x_range(), r.top() + 0.5, line);
        if self.sidebar_shown() {
            let side = if self.sidebar_right {
                egui::Panel::right("lateral")
            } else {
                egui::Panel::left("lateral")
            };
            let width = self.side_width();
            self.side_need.set(0.0);
            let shown = side
                .frame(self.ui_look_band(ui_look::Band::Side, dark))
                .resizable(false)
                .exact_size(width + self.ui_look_side_extra())
                .show_separator_line(false)
                .show(ui, |ui| self.sidebar(ui));
            let fit = self.side_need.get().ceil();
            if fit > 0.0 && fit != self.side_fit {
                self.side_fit = fit;
                ctx.request_repaint();
            }
            let r = shown.response.rect;
            if !cards {
                ui.painter().vline(self.ui_look_side_edge(r), r.y_range(), line);
            }
        }
        egui::CentralPanel::default()
            .frame(self.ui_look_band(ui_look::Band::Center, egui::Frame::NONE.fill(c(t.bg))))
            .show(ui, |ui| self.panels(ui));
        self.drag_and_drop(&ctx);
        self.conflict_dialog(&ctx);
        self.confirm_delete_dialog(&ctx);
        if !self.problems.is_empty() {
            self.problems_window(&ctx);
        }
        self.ui_open_windows(&ctx);
        self.ui_places_windows(&ctx);
        self.ui_search_windows(&ctx);
        self.ui_media_windows(&ctx);
        self.ui_tools_windows(&ctx);
        self.ui_remote_windows(&ctx);
        self.ui_admin_windows(&ctx);
        self.ui_chooser_question(&ctx);
        if !self.renaming_drawn {
            self.renaming = None;
        }
        self.run_acts(&ctx);
    }

    /// CHO-07: back, forward, up and the path bar, as the main window has them.
    fn ui_chooser_header(&mut self, ui: &mut egui::Ui) {
        let h = self.toolbar_icon() + 16.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let mut x = rect.left();
        for item in ["back", "forward", "up"] {
            let place = Rect::from_min_size(pos2(x, rect.top()), vec2(h + 4.0, h));
            self.header_item(ui, item, place, false, false, false);
            x = place.right();
        }
        let bar = Rect::from_min_max(pos2(x + 5.0, rect.top()), rect.max);
        if bar.width() > 60.0 {
            self.path_bar(ui, bar);
        }
    }

    /// CHO-07: «Nombre:» (SaveFile), the filters, accept and Cancelar.
    fn ui_chooser_foot(&mut self, ui: &mut egui::Ui) {
        let can = self.ui_chooser_can_accept();
        let (lang, ctx) = (self.lang, ui.ctx().clone());
        self.dialog_style(ui);
        let Some(d) = self.ui_chooser.dialog.as_mut() else { return };
        let (mut accept, mut cancel, mut refilter) = (false, false, false);
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if ui.button(tr(lang, "Cancelar")).clicked() {
                cancel = true;
            }
            let label = fixed(lang, cho::accept_label(d.kind, &d.options));
            if ui.add_enabled(can, egui::Button::new(label)).clicked() {
                accept = true;
            }
            if !d.options.filters.is_empty() {
                let names: Vec<String> = d.options.filters.iter().map(|f| f.name.clone()).collect();
                let mut at = d.filter.unwrap_or(0);
                let changed = egui::ComboBox::from_id_salt("filtro-selector")
                    .width(200.0)
                    .selected_text(names[at].clone())
                    .show_index(ui, &mut at, names.len(), |i| names[i].clone())
                    .changed();
                if changed {
                    d.filter = Some(at);
                    refilter = true;
                }
            }
            if d.kind == Kind::Save {
                let id = egui::Id::unique("nombre-selector");
                let width = (ui.available_width() - 70.0).max(80.0);
                let out = egui::TextEdit::singleline(&mut d.name).id(id).desired_width(width).show(ui);
                if d.focus_name {
                    d.focus_name = false;
                    out.response.request_focus();
                    // CHO-08: the name without its extension, ready to type over.
                    let range = cho::name_selection(&d.name);
                    let mut state = out.state;
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(range.start),
                        egui::text::CCursor::new(range.end),
                    )));
                    state.store(&ctx, id);
                }
                // The default button: Intro in the name accepts.
                if out.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && can {
                    accept = true;
                }
                ui.label(tr(lang, "Nombre:"));
            }
        });
        if refilter {
            self.arrange();
        }
        if cancel {
            self.ui_chooser_end(&ctx, None);
        } else if accept {
            self.ui_chooser_accept(&ctx);
        }
    }

    /// CHO-14, 15: «Reemplazar»; with No the dialog stays.
    fn ui_chooser_question(&mut self, ctx: &egui::Context) {
        let Some((text, paths)) = self.ui_chooser.dialog.as_ref().and_then(|d| d.ask.clone()) else {
            return;
        };
        let mut answer = ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                Some(false)
            } else if i.consume_key(egui::Modifiers::NONE, Key::Enter) {
                Some(true)
            } else {
                None
            }
        });
        egui::Modal::new(egui::Id::unique("reemplazar-selector"))
            .frame(self.dialog_frame())
            .show(ctx, |ui| {
                self.dialog_style(ui);
                ui.set_width(400.0);
                ui.label(RichText::new(self.t("Reemplazar")).size(15.0).strong());
                ui.add_space(4.0);
                ui.label(&text);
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
        match answer {
            Some(true) => self.ui_chooser_end(ctx, Some(paths)),
            Some(false) => {
                if let Some(d) = self.ui_chooser.dialog.as_mut() {
                    d.ask = None;
                }
            }
            None => {}
        }
    }

    // ---- SET-19 ----

    /// The portal's setup if the setting is offered: Linux, built with the
    /// chooser, and the portal and D-Bus able to start it. A test never
    /// looks at the user's (it gives its own).
    fn ui_chooser_setup(&mut self) -> Option<Setup> {
        if !cfg!(all(target_os = "linux", feature = "chooser")) {
            return None;
        }
        let testing = self.fake_bin.is_some();
        self.ui_chooser
            .setup
            .get_or_insert_with(|| if testing { None } else { Setup::user().filter(Setup::works) })
            .clone()
    }

    /// SET-19, CHO-16: the tick and its note, at the end of «Comportamiento».
    /// It shows the real state (the file), not a key of the settings.
    pub(super) fn ui_chooser_setting(&mut self, ui: &mut egui::Ui) {
        let Some(setup) = self.ui_chooser_setup() else { return };
        ui.add_space(8.0);
        let mut on = setup.enabled();
        if ui
            .checkbox(&mut on, self.t("Usar Luna para abrir y guardar archivos en las demás apps"))
            .changed()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Wait);
            if let Err(e) = setup.set_enabled(on, self.lang) {
                self.ui_chooser.error = Some(e);
            }
        }
        let file = setup.preferences();
        let shown = match self.home.as_deref().and_then(|h| file.strip_prefix(h).ok()) {
            Some(rest) => format!("~/{}", rest.display()),
            None => file.display().to_string(),
        };
        let note = self.t("Los diálogos «Abrir» y «Guardar» de las apps que usan el portal del escritorio (Firefox, Chromium, las de GTK y Qt…) pasan a ser Luna. Cambia la línea del selector en %1; vale desde la próxima vez que arranque el portal (al volver a entrar en la sesión). Al quitarlo vuelve el selector de antes.");
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(note.replace("%1", &shown)).color(c(self.theme.fg_dim))).wrap());
        // CHO-16: the warning, while the page is there.
        let Some(error) = self.ui_chooser.error.clone() else { return };
        let mut close = false;
        egui::Window::new(self.t("Selector de archivos"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(self.dialog_frame())
            .show(ui.ctx(), |ui| {
                self.dialog_style(ui);
                ui.set_max_width(420.0);
                ui.label(&error);
                ui.add_space(8.0);
                if ui.button(self.t("Aceptar")).clicked() {
                    close = true;
                }
            });
        if close {
            self.ui_chooser.error = None;
        }
    }
}

#[cfg(test)]
#[path = "ui_chooser_tests.rs"]
mod tests;
