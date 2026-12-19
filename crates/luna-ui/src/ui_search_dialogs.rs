//! The dialogs of `ui_search.rs`: «Ir a una carpeta» (Ctrl+P, JMP-01 to 05),
//! «Duplicados» (DUP-04 to 08) and «Renombrar %1 elementos» (REN-01 to 10).
//! Each is taken out of `State` while it is drawn and put back unless it
//! was closed, so that it can be drawn with the rest of `App` at hand.

use super::*;
use luna_core::batch::{self, CaseMode, NumberBy, Rule};
use luna_core::dupes::{self, Group, Progress};
use luna_core::jump::Place;
use std::collections::HashSet;

// ------------------------------------------------------------------ Ctrl+P

/// JMP-01: the palette.
pub(in super::super) struct Jump {
    text: String,
    places: Vec<Place>,
    /// The places, while they are being gathered.
    rx: Option<Receiver<Vec<Place>>>,
    current: usize,
    zoxide: bool,
    home: PathBuf,
    fresh: bool,
    /// The keys moved the current row: the list scrolls to it.
    scroll: bool,
}

impl Jump {
    /// The places are there (the tests wait for them).
    #[cfg(test)]
    pub(in super::super) fn gathered(&self) -> bool {
        self.rx.is_none()
    }

    /// What the list shows, in its order.
    #[cfg(test)]
    pub(in super::super) fn ranked(&self) -> Vec<PathBuf> {
        jump::rank(&self.places, &self.text).into_iter().map(|p| p.path.clone()).collect()
    }
}

impl App {
    pub(super) fn jump_open(&mut self, ctx: &egui::Context) {
        // A test never runs zoxide: what it would answer is given (or not).
        let fake = self.fake_bin.is_some().then(|| self.ui_search.fake_zoxide.clone());
        let zoxide = match &fake {
            Some(answer) => answer.is_some(),
            None => self.have("zoxide"),
        };
        let home = self.home.clone().unwrap_or_default();
        let bookmarks: Vec<PathBuf> = self.bookmarks.iter().map(|b| b.path.clone()).collect();
        let (tx, rx) = channel();
        let (ctx, at) = (ctx.clone(), home.clone());
        std::thread::spawn(move || {
            let answer = match fake {
                Some(answer) => answer,
                None if zoxide => jump::zoxide_list(run::background_command("zoxide"), jump::ZOXIDE_WAIT),
                None => None,
            };
            if tx.send(jump::gather(answer.as_deref(), &at, &bookmarks)).is_ok() {
                ctx.request_repaint();
            }
        });
        self.ui_search.jump = Some(Jump {
            text: String::new(),
            places: Vec::new(),
            rx: Some(rx),
            current: 0,
            zoxide,
            home,
            fresh: true,
            scroll: false,
        });
    }

    pub(super) fn jump_take(&mut self) {
        let Some(jump) = self.ui_search.jump.as_mut() else { return };
        if let Some(places) = jump.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            jump.places = places;
            jump.rx = None;
            jump.current = 0;
        }
    }

    /// JMP-05: the focus stays in the field; these keys are the list's.
    pub(super) fn jump_keys(&mut self, ctx: &egui::Context) {
        let Some(jump) = self.ui_search.jump.as_mut() else { return };
        let count = jump::rank(&jump.places, &jump.text).len();
        let none = egui::Modifiers::NONE;
        let (esc, enter, by) = ctx.input_mut(|i| {
            let mut by = 0isize;
            for (key, step) in [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::PageDown, 10), (Key::PageUp, -10)] {
                if i.consume_key(none, key) {
                    by += step;
                }
            }
            (i.consume_key(none, Key::Escape), i.consume_key(none, Key::Enter), by)
        });
        if by != 0 {
            jump.current = jump::step(jump.current, by, count);
            jump.scroll = true;
        }
        if esc {
            self.ui_search.jump = None;
        } else if enter {
            self.jump_go(ctx, None);
        }
    }

    /// The current place, or `row`, opens in the active panel.
    fn jump_go(&mut self, ctx: &egui::Context, row: Option<usize>) {
        let Some(jump) = self.ui_search.jump.take() else { return };
        let ranked = jump::rank(&jump.places, &jump.text);
        if let Some(place) = ranked.get(row.unwrap_or(jump.current)) {
            self.go(ctx, place.path.clone());
        }
    }

    pub(super) fn jump_window(&mut self, ctx: &egui::Context) {
        let Some(mut jump) = self.ui_search.jump.take() else { return };
        let t = self.theme.clone();
        let width = (ctx.content_rect().width() / 2.0).max(560.0);
        let mut open_row = None;
        let modal = egui::Modal::new(egui::Id::unique("ir-a-una-carpeta"))
            .frame(self.dialog_frame())
            .show(ctx, |ui| {
                self.dialog_style(ui);
                ui.set_width(width);
                ui.set_height(420.0);
                ui.label(RichText::new(self.t("Ir a una carpeta")).size(self.scaled(15.0)).strong());
                ui.add_space(4.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut jump.text)
                        .id(egui::Id::unique("ir-a-una-carpeta-campo"))
                        .desired_width(f32::INFINITY)
                        .hint_text(self.t("Escribe partes de la ruta, p. ej. «luna src»")),
                );
                // JMP-05: the focus never leaves the field.
                resp.request_focus();
                jump.fresh = false;
                if resp.changed() {
                    jump.current = 0;
                }
                ui.add_space(4.0);
                let ranked = jump::rank(&jump.places, &jump.text);
                let footer = 24.0;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .max_height(ui.available_height() - footer)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if ranked.is_empty() && jump.rx.is_none() {
                            ui.label(RichText::new(self.t("Sin coincidencias")).color(c(t.fg_dim)));
                        }
                        for (i, place) in ranked.iter().enumerate() {
                            let text = jump::tilde(&place.path, &jump.home);
                            let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                            row.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, i == jump.current, &text));
                            let p = ui.painter();
                            if i == jump.current {
                                p.rect_filled(rect, look::radius_small(), look::selection(&t));
                            } else if row.hovered() {
                                p.rect_filled(rect, look::radius_small(), look::hover(&t));
                            }
                            lineicons::paint(
                                p,
                                Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), vec2(16.0, 16.0)),
                                self.ui_look_folder_line(&place.path), // ICO-24
                                c(t.fg),
                            );
                            let room = Rect::from_min_max(rect.left_top() + vec2(30.0, 0.0), rect.right_bottom() - vec2(6.0, 0.0));
                            self.text_in(p, room, false, &text, self.ui_text(), c(t.fg), PLAIN);
                            if i == jump.current && jump.scroll {
                                row.scroll_to_me(None);
                            }
                            if row.clicked() {
                                jump.current = i;
                            }
                            if row.double_clicked() {
                                open_row = Some(i);
                            }
                        }
                    });
                jump.scroll = false;
                let hint = if jump.zoxide {
                    "Carpetas frecuentes de zoxide y tus marcadores  ·  Intro abre  ·  Esc cierra"
                } else {
                    "Tus marcadores (instala zoxide para recordar las carpetas que visitas)"
                };
                ui.add_space(4.0);
                ui.label(RichText::new(self.t(hint)).color(c(t.fg_dim)));
            });
        if modal.should_close() {
            return; // a click outside
        }
        self.ui_search.jump = Some(jump);
        if open_row.is_some() {
            self.jump_go(ctx, open_row);
        }
    }
}

// ------------------------------------------------------------------ duplicates

/// DUP-04: the window of repeated files.
pub(in super::super) struct Dupes {
    root: PathBuf,
    hidden: bool,
    kb: u64,
    cancel: Arc<AtomicBool>,
    rx: Option<Receiver<Found>>,
    progress: Option<Progress>,
    groups: Option<Vec<Group>>,
    marked: HashSet<PathBuf>,
    /// DUP-07: what the last trip to the trash did.
    note: Option<String>,
}

/// DUP-08: closed, or searched again, the old search stops.
impl Drop for Dupes {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
impl Dupes {
    pub(in super::super) fn groups(&self) -> Option<&[Group]> {
        self.groups.as_deref()
    }

    /// What is ticked, in order.
    pub(in super::super) fn marked(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = self.marked.iter().cloned().collect();
        v.sort();
        v
    }
}

enum Found {
    Progress(Progress),
    Over(Option<Vec<Group>>),
}

/// What a click in the window asks for.
enum DupesDo {
    Again,
    Trash,
    Close,
    Go(PathBuf),
}

impl App {
    pub(super) fn dupes_open(&mut self, ctx: &egui::Context, root: PathBuf) {
        self.ui_search.dupes = Some(Dupes {
            root,
            hidden: false,
            kb: 1,
            cancel: Arc::new(AtomicBool::new(false)),
            rx: None,
            progress: None,
            groups: None,
            marked: HashSet::new(),
            note: None,
        });
        self.dupes_start(ctx);
    }

    /// DUP-04: it starts by itself, and again with «Buscar de nuevo».
    fn dupes_start(&mut self, ctx: &egui::Context) {
        let Some(d) = self.ui_search.dupes.as_mut() else { return };
        d.cancel.store(true, Ordering::Relaxed);
        d.cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        d.rx = Some(rx);
        d.progress = None;
        d.groups = None;
        d.note = None;
        d.marked.clear();
        let (root, options, flag, ctx) = (d.root.clone(), dupes::Options::from_kb(d.hidden, d.kb), d.cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut told = |p: Progress| {
                if tx.send(Found::Progress(p)).is_ok() {
                    ctx.request_repaint();
                }
            };
            let groups = dupes::find(&root, options, &flag, &mut told);
            let _ = tx.send(Found::Over(groups));
            ctx.request_repaint();
        });
    }

    pub(super) fn dupes_take(&mut self) {
        let Some(d) = self.ui_search.dupes.as_mut() else { return };
        let Some(rx) = &d.rx else { return };
        let mut over = None;
        while let Ok(found) = rx.try_recv() {
            match found {
                Found::Progress(p) => d.progress = Some(p),
                Found::Over(groups) => over = Some(groups),
            }
        }
        if let Some(groups) = over {
            d.rx = None;
            if let Some(groups) = groups {
                d.marked = dupes::all_but_oldest(&groups); // DUP-05
                d.groups = Some(groups);
            }
        }
    }

    pub(super) fn dupes_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.ui_search.dupes.take() else { return };
        let (lang, iec, t) = (self.lang, self.size_iec, self.theme.clone());
        let name = d
            .root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| d.root.to_string_lossy().into_owned());
        let title = self.t("Duplicados en «%1»").replace("%1", &name);
        let mut open = true;
        let mut todo = None;
        egui::Window::new(title)
            .id(egui::Id::unique("duplicados"))
            .open(&mut open)
            .collapsible(false)
            .default_size(vec2(820.0, 600.0))
            .frame(self.dialog_frame())
            .show(ctx, |ui| {
                self.dialog_style(ui);
                ui.horizontal(|ui| {
                    ui.checkbox(&mut d.hidden, self.t("Incluir archivos ocultos"));
                    ui.add(
                        egui::DragValue::new(&mut d.kb)
                            .range(0..=1_048_576)
                            .prefix(self.t("a partir de "))
                            .suffix(" KB"),
                    );
                    if ui.button(self.t("Buscar de nuevo")).clicked() {
                        todo = Some(DupesDo::Again);
                    }
                });
                let status = match (&d.note, &d.groups) {
                    (Some(note), _) => note.clone(),
                    (None, Some(groups)) => dupes::summary(groups, iec, lang),
                    (None, None) => dupes::searching(d.progress, lang),
                };
                ui.label(status);
                ui.separator();
                let list_h = (ui.available_height() - 44.0).max(80.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(list_h).show(ui, |ui| {
                    let Some(groups) = &d.groups else { return };
                    for group in groups {
                        ui.add_space(4.0);
                        ui.label(RichText::new(dupes::heading(group, iec, lang)).strong());
                        for copy in &group.copies {
                            let rel = copy.path.strip_prefix(&d.root).unwrap_or(&copy.path).to_string_lossy().into_owned();
                            ui.horizontal(|ui| {
                                let mut ticked = d.marked.contains(&copy.path);
                                let resp = ui.checkbox(&mut ticked, rel.as_str()).on_hover_text(copy.path.to_string_lossy());
                                if resp.changed() {
                                    if ticked {
                                        d.marked.insert(copy.path.clone());
                                    } else {
                                        d.marked.remove(&copy.path);
                                    }
                                }
                                if resp.double_clicked() {
                                    todo = Some(DupesDo::Go(copy.path.clone()));
                                }
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(format::date(copy.mtime, self.dates, lang)).color(c(t.fg_dim)));
                                });
                            });
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    let groups = d.groups.as_deref().unwrap_or_default();
                    if ui.button(self.t("Marcar todos menos el más antiguo")).clicked() {
                        d.marked = dupes::all_but_oldest(groups);
                    }
                    if ui.button(self.t("No marcar ninguno")).clicked() {
                        d.marked.clear();
                    }
                    let (n, bytes) = dupes::marked_total(groups, &d.marked);
                    let label = if n > 0 {
                        self.t("Mover %1 a la papelera (%2)")
                            .replace("%1", &n.to_string())
                            .replace("%2", &format::size(bytes, iec, lang))
                    } else {
                        self.t("Mover a la papelera").to_string()
                    };
                    let may = dupes::may_trash(groups, &d.marked);
                    let mut resp = ui.add_enabled(may, egui::Button::new(label));
                    if n > 0 && !may {
                        resp = resp.on_disabled_hover_text(self.t("Deja al menos una copia de cada grupo sin marcar"));
                    }
                    if resp.clicked() {
                        todo = Some(DupesDo::Trash);
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(self.t("Cerrar")).clicked() {
                            todo = Some(DupesDo::Close);
                        }
                    });
                });
            });
        if !open {
            todo = Some(DupesDo::Close);
        }
        let again = matches!(todo, Some(DupesDo::Again));
        match todo {
            Some(DupesDo::Close) => {
                drop(d); // DUP-08: what it was doing stops
                self.reload(ctx); // PAN-97
                return;
            }
            Some(DupesDo::Go(path)) => {
                if let Some(folder) = path.parent() {
                    self.go(ctx, folder.to_owned());
                    self.select_after = vec![path];
                }
            }
            Some(DupesDo::Trash) => self.dupes_trash(ctx, &mut d),
            Some(DupesDo::Again) | None => {}
        }
        self.ui_search.dupes = Some(d);
        if again {
            self.dupes_start(ctx);
        }
    }

    /// DUP-07: one step that can be undone, with no question; then the
    /// list without what went.
    fn dupes_trash(&mut self, ctx: &egui::Context, d: &mut Dupes) {
        let Some(groups) = d.groups.take() else { return };
        let paths: Vec<PathBuf> = groups
            .iter()
            .flat_map(|g| &g.copies)
            .map(|c| c.path.clone())
            .filter(|p| d.marked.contains(p))
            .collect();
        let (gone, error) = self.send_to_trash(&paths);
        if !gone.is_empty() {
            self.history.record(Step::Trash(gone.clone()));
        }
        self.trash = luna_platform::trash_folder();
        let gone: HashSet<PathBuf> = gone.into_iter().collect();
        d.marked.retain(|p| !gone.contains(p));
        d.groups = Some(dupes::without(groups, &gone));
        d.note = Some(match error {
            None => self.t("%1 archivo(s) movidos a la papelera").replace("%1", &gone.len().to_string()),
            Some(e) => format!("{}: {e}", self.t("No se pudo mover a la papelera")),
        });
        self.reload(ctx);
    }
}

// ------------------------------------------------------------------ batch rename

/// REN-01: the dialog, with what each of its pages holds.
pub(in super::super) struct Batch {
    items: Vec<batch::Item>,
    /// 0 «Buscar y reemplazar», 1 «Plantilla y numeración», 2 «Añadir
    /// texto», 3 «Mayúsculas y minúsculas».
    pub(in super::super) mode: usize,
    pub(in super::super) find: String,
    pub(in super::super) replace: String,
    pub(in super::super) regex: bool,
    pub(in super::super) case_sensitive: bool,
    pub(in super::super) pattern: String,
    pub(in super::super) start: u32,
    pub(in super::super) digits: u8,
    pub(in super::super) prefix: String,
    pub(in super::super) suffix: String,
    pub(in super::super) case: CaseMode,
    pub(in super::super) keep_extension: bool,
    pub(in super::super) number_by: NumberBy,
    fresh: bool,
    /// The last preview and what it was made for: it reads the disk.
    cache: Option<(batch::Options, batch::Preview)>,
}

const MODES: [&str; 4] = ["Buscar y reemplazar", "Plantilla y numeración", "Añadir texto", "Mayúsculas y minúsculas"];

impl Batch {
    fn options(&self) -> batch::Options {
        let rule = match self.mode {
            0 => Rule::Replace {
                find: self.find.clone(),
                replace: self.replace.clone(),
                regex: self.regex,
                case_sensitive: self.case_sensitive,
            },
            1 => Rule::Template {
                pattern: self.pattern.clone(),
                start: self.start,
                digits: self.digits,
            },
            2 => Rule::Add {
                prefix: self.prefix.clone(),
                suffix: self.suffix.clone(),
            },
            _ => Rule::Case(self.case),
        };
        batch::Options {
            rule,
            keep_extension: self.keep_extension,
            number_by: self.number_by,
        }
    }

    /// REN-07, REN-08: made again only when something changed.
    pub(in super::super) fn preview(&mut self, names: &NameOrder) -> &batch::Preview {
        let options = self.options();
        if self.cache.as_ref().is_none_or(|(o, _)| *o != options) {
            let preview = batch::preview(&self.items, &options, names, batch::Checks::system());
            self.cache = Some((options, preview));
        }
        &self.cache.as_ref().expect("made above").1
    }
}

impl App {
    pub(super) fn batch_open(&mut self) {
        let items: Vec<batch::Item> = self.selected().iter().map(|e| batch::Item::read(&e.path)).collect();
        if items.len() < 2 {
            return;
        }
        let pattern = match Rule::default_template(self.lang) {
            Rule::Template { pattern, .. } => pattern,
            _ => String::new(),
        };
        self.ui_search.batch = Some(Batch {
            items,
            mode: 0,
            find: String::new(),
            replace: String::new(),
            regex: false,
            case_sensitive: false,
            pattern,
            start: 1,
            digits: 0,
            prefix: String::new(),
            suffix: String::new(),
            case: CaseMode::Lower,
            keep_extension: true,
            number_by: NumberBy::Name,
            fresh: true,
            cache: None,
        });
    }

    /// Intro renames, if it can; Esc leaves.
    pub(super) fn batch_keys(&mut self, ctx: &egui::Context) {
        let none = egui::Modifiers::NONE;
        let (esc, enter) = ctx.input_mut(|i| (i.consume_key(none, Key::Escape), i.consume_key(none, Key::Enter)));
        if esc {
            self.ui_search.batch = None;
        } else if enter {
            self.batch_apply(ctx);
        }
    }

    /// REN-09, REN-10: every name at once, one undo step, the renamed ones
    /// selected and what failed told.
    pub(super) fn batch_apply(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.ui_search.batch.take() else { return };
        let preview = b.preview(&self.names);
        if !preview.ready() {
            self.ui_search.batch = Some(b);
            return;
        }
        let applied = batch::rename_all(&preview.pairs());
        if !applied.renamed.is_empty() {
            self.history.record(Step::Rename(applied.renamed.clone()));
        }
        for (from, to) in &applied.renamed {
            self.selection.renamed(from, to);
        }
        self.select_after = applied.renamed.iter().map(|(_, to)| to.clone()).collect();
        if let Some(text) = applied.failures_text(self.lang) {
            self.problems = text.lines().map(str::to_string).collect();
        }
        self.note = None;
        self.reload(ctx);
    }

    pub(super) fn batch_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.ui_search.batch.take() else { return };
        let t = self.theme.clone();
        let (mut cancel, mut apply) = (false, false);
        let title = self.t("Renombrar %1 elementos").replace("%1", &b.items.len().to_string());
        let modal = egui::Modal::new(egui::Id::unique("renombrar-en-lote"))
            .frame(self.dialog_frame())
            .show(ctx, |ui| {
                self.dialog_style(ui);
                ui.set_width(720.0);
                ui.set_height(560.0);
                ui.label(RichText::new(&title).size(self.scaled(15.0)).strong());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(self.t("Cambiar:"));
                    for (k, mode) in MODES.into_iter().enumerate() {
                        if ui.selectable_label(b.mode == k, self.t(mode)).clicked() {
                            b.mode = k;
                            b.fresh = true;
                        }
                    }
                });
                ui.add_space(6.0);
                let bad = b.preview(&self.names).bad_pattern.clone();
                let fresh = std::mem::take(&mut b.fresh);
                egui::Grid::new("renombrar-campos").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                    let field = |ui: &mut egui::Ui, text: &mut String, id: &str, focus: bool| {
                        let resp = ui.add(egui::TextEdit::singleline(text).id(egui::Id::unique(("renombrar", id))).desired_width(420.0));
                        if focus {
                            resp.request_focus();
                        }
                        resp
                    };
                    match b.mode {
                        0 => {
                            ui.label(self.t("Buscar:"));
                            let resp = field(ui, &mut b.find, "buscar", fresh);
                            if let Some(why) = &bad {
                                // REN-03: a red border, and why in its tooltip.
                                ui.painter()
                                    .rect_stroke(resp.rect.expand(1.0), 2, Stroke::new(1.5, c(t.red)), egui::StrokeKind::Outside);
                                resp.on_hover_text(why);
                            }
                            ui.end_row();
                            ui.label(self.t("Reemplazar por:"));
                            field(ui, &mut b.replace, "reemplazar", false);
                            ui.end_row();
                            ui.label("");
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut b.regex, self.t("Expresión regular (\\1… en el reemplazo)"));
                                ui.checkbox(&mut b.case_sensitive, self.t("Distinguir mayúsculas"));
                            });
                            ui.end_row();
                        }
                        1 => {
                            ui.label(self.t("Plantilla:"));
                            field(ui, &mut b.pattern, "plantilla", fresh);
                            ui.end_row();
                            ui.label("");
                            ui.label(
                                RichText::new(self.t("{nombre}: el nombre actual · {n}: el número · {fecha}: la fecha de modificación (AAAA-MM-DD)"))
                                    .color(c(t.fg_dim)),
                            );
                            ui.end_row();
                            ui.label(self.t("Empezar en:"));
                            ui.add(egui::DragValue::new(&mut b.start).range(0..=999_999));
                            ui.end_row();
                            ui.label(self.t("Cifras:"));
                            let needed = self.t("Los necesarios");
                            ui.add(egui::DragValue::new(&mut b.digits).range(0..=9).custom_formatter(move |n, _| {
                                if n == 0.0 {
                                    needed.to_string()
                                } else {
                                    format!("{n}")
                                }
                            }));
                            ui.end_row();
                            ui.label(self.t("Numerar por:"));
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut b.number_by, NumberBy::Name, self.t("Nombre"));
                                ui.radio_value(&mut b.number_by, NumberBy::Modified, self.t("Fecha de modificación"));
                            });
                            ui.end_row();
                        }
                        2 => {
                            ui.label(self.t("Al principio:"));
                            field(ui, &mut b.prefix, "principio", fresh);
                            ui.end_row();
                            ui.label(self.t("Al final:"));
                            field(ui, &mut b.suffix, "final", false);
                            ui.end_row();
                        }
                        _ => {
                            ui.label(self.t("Poner:"));
                            ui.horizontal(|ui| {
                                for (mode, text) in [
                                    (CaseMode::Lower, "todo en minúsculas"),
                                    (CaseMode::Upper, "TODO EN MAYÚSCULAS"),
                                    (CaseMode::Title, "Cada Palabra Con Mayúscula"),
                                    (CaseMode::Sentence, "Como una frase"),
                                ] {
                                    ui.radio_value(&mut b.case, mode, self.t(text));
                                }
                            });
                            ui.end_row();
                        }
                    }
                });
                ui.checkbox(&mut b.keep_extension, self.t("No tocar la extensión"));
                ui.add_space(6.0);
                // REN-08: the preview, live.
                let preview = b.preview(&self.names).clone();
                let half = (ui.available_width() - 10.0) / 2.0;
                ui.horizontal(|ui| {
                    ui.add_sized(vec2(half, 20.0), egui::Label::new(RichText::new(self.t("Nombre actual")).color(c(t.fg_dim))));
                    ui.add_sized(vec2(half, 20.0), egui::Label::new(RichText::new(self.t("Nombre nuevo")).color(c(t.fg_dim))));
                });
                let list_h = (ui.available_height() - 44.0).max(60.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(list_h).show(ui, |ui| {
                    for line in &preview.lines {
                        ui.horizontal(|ui| {
                            ui.add_sized(vec2(half, 20.0), egui::Label::new(&line.old).truncate());
                            let new = match &line.state {
                                batch::State::Same => RichText::new(&line.new).color(c(t.fg_dim)),
                                batch::State::Changed => RichText::new(&line.new).color(c(t.accent)).strong(),
                                batch::State::Problem(_) => RichText::new(&line.new).color(c(t.red)),
                            };
                            let resp = ui.add_sized(vec2(half, 20.0), egui::Label::new(new).truncate());
                            if let batch::State::Problem(why) = &line.state {
                                resp.on_hover_text(why.text(self.lang));
                            }
                        });
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let resp = ui.add_enabled(preview.ready(), egui::Button::new(self.t("Renombrar")));
                        let resp = match preview.hint(self.lang) {
                            Some(hint) => resp.on_disabled_hover_text(hint),
                            None => resp,
                        };
                        if resp.clicked() {
                            apply = true;
                        }
                        if ui.button(self.t("Cancelar")).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
        if cancel || modal.should_close() {
            return;
        }
        self.ui_search.batch = Some(b);
        if apply {
            self.batch_apply(ctx);
        }
    }
}
