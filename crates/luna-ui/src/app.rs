//! The window: header, sidebar, the view of the folder and the status bar.

use crate::draw;
use crate::look::{self, alpha, c};
use egui::{vec2, Align, Align2, FontId, Key, Layout, Rect, RichText, Sense, Stroke};
use luna_core::filter::Filter;
use luna_core::format::{self, DateStyle};
use luna_core::i18n::tr;
use luna_core::settings::Ini;
use luna_core::sort::{self, Column, NameOrder, Order};
use luna_core::theme::{self, Family};
use luna_core::{Entry, Lang, Theme};
use luna_platform::Place;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

/// `view/mode`: only two of the six views exist yet (PAN-30).
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Icons,
    List,
}

/// What a listing thread sends back: which request it answers, and the result.
struct Listed {
    generation: u64,
    path: PathBuf,
    result: Result<Vec<Entry>, String>,
}

pub struct App {
    lang: Lang,
    themes: Vec<Theme>,
    theme: Theme,
    settings: Ini,
    settings_file: Option<PathBuf>,
    places: Vec<Place>,

    path: PathBuf,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,

    /// The folder as listed, and what is shown of it, in order.
    listed: Vec<Entry>,
    shown: Vec<Entry>,
    selected: Option<PathBuf>,
    loading: bool,
    error: Option<String>,
    /// Each request has a number; an answer with an old one is dropped (GEN-03).
    generation: u64,
    tx: Sender<Listed>,
    rx: Receiver<Listed>,

    filter: Filter,
    filter_text: String,
    order: Order,
    names: NameOrder,
    view: View,
    size_iec: bool,
    dates: DateStyle,
    sidebar_right: bool,
    /// A message for the status bar (an error opening a file, for instance).
    note: Option<String>,
}

impl App {
    pub fn new(ctx: &egui::Context, start: Option<PathBuf>) -> App {
        let settings_file = luna_platform::config_file();
        let settings = settings_file.as_deref().map(Ini::load).unwrap_or_default();
        let lang = Lang::from_setting(&settings.text("look/language"));
        let home = luna_platform::home();
        let themes = theme::all(home.as_deref());
        let theme = theme::find(&themes, &settings.text("look/theme"));
        look::apply(ctx, &theme);

        let (tx, rx) = channel();
        let start = start
            .and_then(|p| std::fs::canonicalize(&p).ok())
            .filter(|p| p.is_dir())
            .or(home)
            .unwrap_or_else(luna_platform::root);
        let mut app = App {
            lang,
            themes,
            theme,
            places: luna_platform::places(),
            path: PathBuf::new(),
            back: Vec::new(),
            forward: Vec::new(),
            listed: Vec::new(),
            shown: Vec::new(),
            selected: None,
            loading: false,
            error: None,
            generation: 0,
            tx,
            rx,
            filter: Filter::new(settings.bool("view/showHidden", false)),
            filter_text: String::new(),
            order: Order {
                column: Column::from_setting(settings.int("view/sortColumn", 0)),
                descending: settings.bool("view/sortDescending", false),
                folders_first: settings.bool("view/foldersFirst", true),
            },
            names: NameOrder::new(lang),
            view: if settings.int("view/mode", 0) == 0 { View::Icons } else { View::List },
            size_iec: settings.bool("view/sizeIEC", false),
            dates: DateStyle::from_setting(settings.int("view/dateFormat", 0)),
            sidebar_right: settings.bool("sidebar/right", true),
            note: None,
            settings,
            settings_file,
        };
        app.load(ctx, start);
        app
    }

    fn t(&self, es: &'static str) -> &'static str {
        tr(self.lang, es)
    }

    // ---- settings ----

    fn save_settings(&mut self) {
        let s = &mut self.settings;
        s.set("look/theme", &self.theme.name);
        s.set("look/language", self.lang.code());
        s.set("view/showHidden", self.filter.show_hidden);
        s.set("view/foldersFirst", self.order.folders_first);
        s.set("view/sortColumn", self.order.column.setting());
        s.set("view/sortDescending", self.order.descending);
        s.set("view/mode", if self.view == View::Icons { 0 } else { 2 });
        s.set("sidebar/right", self.sidebar_right);
        if let Some(file) = &self.settings_file {
            if let Err(e) = self.settings.save(file) {
                self.note = Some(format!("{}: {e}", file.display()));
            }
        }
    }

    fn set_theme(&mut self, ctx: &egui::Context, name: &str) {
        self.theme = theme::find(&self.themes, name);
        look::apply(ctx, &self.theme);
        self.save_settings();
    }

    // ---- the folder ----

    /// Asks for a folder's items in another thread (GEN-02): the window never waits.
    fn load(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.generation += 1;
        self.loading = true;
        self.error = None;
        self.path = path.clone();
        let (generation, tx, ctx) = (self.generation, self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = luna_core::list_dir(&path).map_err(|e| e.to_string());
            if tx.send(Listed { generation, path, result }).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn take_listings(&mut self) {
        while let Ok(l) = self.rx.try_recv() {
            if l.generation != self.generation || l.path != self.path {
                continue; // the user is already somewhere else
            }
            self.loading = false;
            match l.result {
                Ok(v) => self.listed = v,
                Err(e) => {
                    self.listed.clear();
                    self.error = Some(e);
                }
            }
            self.arrange();
        }
    }

    /// Filters and sorts what was listed.
    fn arrange(&mut self) {
        self.shown = self.listed.iter().filter(|e| self.filter.accepts(e)).cloned().collect();
        sort::sort(&mut self.shown, self.order, &self.names);
        if let Some(sel) = &self.selected {
            if !self.shown.iter().any(|e| &e.path == sel) {
                self.selected = None;
            }
        }
    }

    fn go(&mut self, ctx: &egui::Context, path: PathBuf) {
        if path == self.path {
            return;
        }
        self.back.push(self.path.clone());
        self.forward.clear();
        self.enter(ctx, path);
    }

    fn enter(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.selected = None;
        self.filter_text.clear();
        self.filter.set_text("");
        self.listed.clear();
        self.shown.clear();
        self.note = None;
        self.load(ctx, path);
    }

    fn go_back(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.back.pop() {
            self.forward.push(self.path.clone());
            self.enter(ctx, p);
        }
    }

    fn go_forward(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.forward.pop() {
            self.back.push(self.path.clone());
            self.enter(ctx, p);
        }
    }

    fn go_up(&mut self, ctx: &egui::Context) {
        if let Some(parent) = self.path.parent().map(Path::to_owned) {
            let from = self.path.clone();
            self.go(ctx, parent);
            self.selected = Some(from); // the folder we came from stays marked
        }
    }

    fn activate(&mut self, ctx: &egui::Context, e: &Entry) {
        if e.is_dir {
            self.go(ctx, e.path.clone());
        } else if let Err(err) = luna_platform::open(&e.path) {
            self.note = Some(format!("{} «{}»: {err}", self.t("No se pudo abrir"), e.display_name()));
        }
    }

    fn trash(&mut self, ctx: &egui::Context, path: PathBuf) {
        match luna_platform::trash(&[path]) {
            Ok(()) => {
                let here = self.path.clone();
                self.load(ctx, here);
            }
            Err(err) => self.note = Some(format!("{}: {err}", self.t("No se pudo mover a la papelera"))),
        }
    }

    fn selected_entry(&self) -> Option<Entry> {
        let sel = self.selected.as_ref()?;
        self.shown.iter().find(|e| &e.path == sel).cloned()
    }

    // ---- keyboard ----

    fn keys(&mut self, ctx: &egui::Context) {
        // Keys go to a text field while one has the focus.
        if ctx.text_edit_focused() {
            return;
        }
        let pressed = |m: egui::Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let (none, alt, ctrl) = (egui::Modifiers::NONE, egui::Modifiers::ALT, egui::Modifiers::COMMAND);
        if pressed(alt, Key::ArrowLeft) {
            self.go_back(ctx);
        } else if pressed(alt, Key::ArrowRight) {
            self.go_forward(ctx);
        } else if pressed(alt, Key::ArrowUp) || pressed(none, Key::Backspace) {
            self.go_up(ctx);
        } else if pressed(none, Key::F5) {
            let here = self.path.clone();
            self.load(ctx, here);
        } else if pressed(ctrl, Key::H) {
            self.filter.show_hidden = !self.filter.show_hidden;
            self.arrange();
            self.save_settings();
        } else if pressed(ctrl, Key::Num1) {
            self.view = View::Icons;
            self.save_settings();
        } else if pressed(ctrl, Key::Num3) {
            self.view = View::List;
            self.save_settings();
        } else if pressed(none, Key::Enter) {
            if let Some(e) = self.selected_entry() {
                self.activate(ctx, &e);
            }
        } else if pressed(none, Key::Delete) {
            if let Some(e) = self.selected_entry() {
                self.trash(ctx, e.path);
            }
        }
        let step = ctx.input_mut(|i| {
            if i.consume_key(none, Key::ArrowDown) || i.consume_key(none, Key::ArrowRight) {
                1
            } else if i.consume_key(none, Key::ArrowUp) || i.consume_key(none, Key::ArrowLeft) {
                -1
            } else {
                0
            }
        });
        if step != 0 && !self.shown.is_empty() {
            let at = self.selected.as_ref().and_then(|s| self.shown.iter().position(|e| &e.path == s));
            let next = match at {
                Some(i) => (i as i64 + step).clamp(0, self.shown.len() as i64 - 1) as usize,
                None => 0,
            };
            self.selected = Some(self.shown[next].path.clone());
        }
    }

    // ---- header ----

    /// A button with one of Luna's drawings on it.
    fn glyph_button(&self, ui: &mut egui::Ui, g: draw::Glyph, enabled: bool, on: bool, tip: &str) -> bool {
        let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 26.0), if enabled { Sense::click() } else { Sense::hover() });
        let t = &self.theme;
        let p = ui.painter();
        if on {
            p.rect_filled(rect, look::RADIUS, alpha(t.accent, 90));
        } else if enabled && resp.hovered() {
            p.rect_filled(rect, look::RADIUS, alpha(t.fg, 24));
        }
        let color = if enabled { c(t.fg) } else { alpha(t.fg_dim, 110) };
        draw::glyph(p, rect, g, color);
        resp.on_hover_text(tip).clicked()
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            use draw::Glyph;
            if self.glyph_button(ui, Glyph::Back, !self.back.is_empty(), false, self.t("Atrás")) {
                self.go_back(&ctx);
            }
            if self.glyph_button(ui, Glyph::Forward, !self.forward.is_empty(), false, self.t("Adelante")) {
                self.go_forward(&ctx);
            }
            if self.glyph_button(ui, Glyph::Up, self.path.parent().is_some(), false, self.t("Subir")) {
                self.go_up(&ctx);
            }
            if self.glyph_button(ui, Glyph::Reload, true, false, self.t("Recargar")) {
                let here = self.path.clone();
                self.load(&ctx, here);
            }
            ui.add_space(6.0);

            // From the right: the menu, the views and the filter. The path takes what is left.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.menu(ui);
                let (icons, list) = (self.t("Iconos"), self.t("Lista"));
                if self.glyph_button(ui, Glyph::List, true, self.view == View::List, list) {
                    self.view = View::List;
                    self.save_settings();
                }
                if self.glyph_button(ui, Glyph::Grid, true, self.view == View::Icons, icons) {
                    self.view = View::Icons;
                    self.save_settings();
                }
                let hint = self.t("Filtrar");
                let edit = egui::TextEdit::singleline(&mut self.filter_text).hint_text(hint).desired_width(150.0);
                if ui.add(edit).changed() {
                    self.filter.set_text(&self.filter_text);
                    self.arrange();
                }
                ui.add_space(6.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.path_bar(ui));
            });
        });
    }

    /// The path as buttons, one per folder; a long path loses its start, not
    /// its middle.
    fn path_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let parts: Vec<PathBuf> = {
            let mut v: Vec<PathBuf> = self.path.ancestors().map(Path::to_owned).collect();
            v.reverse();
            v
        };
        let label = |p: &Path| match p.file_name() {
            Some(n) => n.to_string_lossy().into_owned(),
            None => p.to_string_lossy().into_owned(), // the root: «/» or «C:\»
        };
        // How many of the last folders fit.
        let font = egui::TextStyle::Button.resolve(ui.style());
        let pad = ui.spacing().button_padding.x * 2.0 + 14.0;
        let width_of = |ui: &egui::Ui, s: &str| ui.fonts_mut(|f| f.layout_no_wrap(s.to_owned(), font.clone(), egui::Color32::WHITE).size().x) + pad;
        let mut room = ui.available_width() - 30.0;
        let mut first = parts.len();
        while first > 0 {
            let w = width_of(ui, &label(&parts[first - 1]));
            if w > room && first < parts.len() {
                break;
            }
            room -= w;
            first -= 1;
        }
        let mut target = None;
        ui.spacing_mut().item_spacing.x = 2.0;
        if first > 0 {
            ui.label(RichText::new("…").color(c(self.theme.fg_dim)));
        }
        for (k, p) in parts.iter().enumerate().skip(first) {
            let last = k + 1 == parts.len();
            let text = RichText::new(label(p));
            let text = text.color(c(if last { self.theme.fg } else { self.theme.fg_dim }));
            if ui.add(egui::Button::new(text).frame_when_inactive(false)).clicked() && !last {
                target = Some(p.clone());
            }
            if !last {
                ui.label(RichText::new("›").color(c(self.theme.fg_dim)));
            }
        }
        if let Some(p) = target {
            self.go(&ctx, p);
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Luna", |ui| {
            let theme_label = self.t("Tema");
            ui.menu_button(theme_label, |ui| self.theme_menu(ui));
            ui.separator();
            let mut hidden = self.filter.show_hidden;
            if ui.checkbox(&mut hidden, self.t("Mostrar ocultos")).changed() {
                self.filter.show_hidden = hidden;
                self.arrange();
                self.save_settings();
            }
            let mut first = self.order.folders_first;
            if ui.checkbox(&mut first, self.t("Carpetas primero")).changed() {
                self.order.folders_first = first;
                self.arrange();
                self.save_settings();
            }
            ui.separator();
            ui.menu_button(self.t("Idioma"), |ui| {
                for (lang, name) in [(Lang::Es, "Español"), (Lang::En, "English")] {
                    if ui.radio(self.lang == lang, name).clicked() {
                        self.lang = lang;
                        self.names = NameOrder::new(lang);
                        self.arrange();
                        self.save_settings();
                        ui.close();
                    }
                }
            });
        });
    }

    /// The themes, by where they come from; inside each group, dark and light apart.
    fn theme_menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut chosen: Option<String> = None;
        let current = self.theme.name.clone();
        let swatch = |ui: &mut egui::Ui, t: &Theme, label: &str, chosen: &mut Option<String>| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(34.0, 14.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, 3, c(t.bg));
                p.rect_stroke(rect, 3, Stroke::new(1.0, c(t.muted)), egui::StrokeKind::Inside);
                for (k, col) in [t.accent, t.red, t.green, t.blue].into_iter().enumerate() {
                    p.circle_filled(rect.left_center() + vec2(6.0 + k as f32 * 7.5, 0.0), 2.6, c(col));
                }
                if ui.selectable_label(t.name == current, label).clicked() {
                    *chosen = Some(t.name.clone());
                }
            });
        };
        if let Some(sys) = self.themes.iter().find(|t| t.family == Family::System).cloned() {
            swatch(ui, &sys, self.t("Sistema (Omarchy)"), &mut chosen);
            ui.separator();
        }
        let groups = [
            (Family::Open, "Temas libres"),
            (Family::Julio, "Temas de Julio"),
            (Family::Omarchy, "Temas de Omarchy"),
        ];
        for (family, title) in groups {
            let of: Vec<Theme> = self.themes.iter().filter(|t| t.family == family).cloned().collect();
            if of.is_empty() {
                continue;
            }
            ui.menu_button(self.t(title), |ui| {
                egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
                    for (light, sub) in [(false, "Oscuros"), (true, "Claros")] {
                        if !of.iter().any(|t| t.light == light) {
                            continue;
                        }
                        ui.label(RichText::new(self.t(sub)).small().color(c(self.theme.fg_dim)));
                        for t in of.iter().filter(|t| t.light == light) {
                            swatch(ui, t, &t.name, &mut chosen);
                        }
                        ui.add_space(4.0);
                    }
                });
            });
        }
        if let Some(name) = chosen {
            self.set_theme(&ctx, &name);
        }
    }

    // ---- sidebar ----

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.add_space(6.0);
        ui.label(RichText::new(self.t("Lugares")).small().color(c(self.theme.fg_dim)));
        ui.add_space(2.0);
        let mut target = None;
        for place in &self.places {
            let here = self.path == place.path;
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
            let p = ui.painter();
            if here {
                p.rect_filled(rect, look::RADIUS, alpha(self.theme.accent, 70));
            } else if resp.hovered() {
                p.rect_filled(rect, look::RADIUS, alpha(self.theme.fg, 18));
            }
            let icon = Rect::from_center_size(rect.left_center() + vec2(15.0, 0.0), vec2(16.0, 16.0));
            draw::folder(p, icon, &self.theme, false);
            p.text(
                rect.left_center() + vec2(30.0, 0.0),
                Align2::LEFT_CENTER,
                tr(self.lang, place.name),
                FontId::proportional(13.5),
                c(self.theme.fg),
            );
            if resp.clicked() {
                target = Some(place.path.clone());
            }
        }
        if let Some(p) = target {
            self.go(&ctx, p);
        }
    }

    // ---- status bar ----

    fn status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let dim = c(self.theme.fg_dim);
            if let Some(note) = &self.note {
                ui.label(RichText::new(note).color(c(self.theme.red)));
                return;
            }
            if self.loading {
                ui.label(RichText::new(self.t("Cargando…")).color(dim));
                return;
            }
            let count = format::item_count(Some(self.shown.len() as u64), self.lang);
            ui.label(RichText::new(count).color(dim));
            if let Some(e) = self.selected_entry() {
                ui.label(RichText::new("·").color(dim));
                let mut text = format!("«{}» {}", e.display_name(), self.t("seleccionado"));
                if let Some(size) = e.size {
                    text.push_str(&format!(" ({})", format::size(size, self.size_iec, self.lang)));
                }
                ui.label(RichText::new(text).color(dim));
            }
        });
    }

    // ---- the view ----

    fn view(&mut self, ui: &mut egui::Ui) {
        if let Some(message) = self.central_message() {
            ui.centered_and_justified(|ui| ui.label(RichText::new(message).color(c(self.theme.fg_dim)).size(15.0)));
            return;
        }
        match self.view {
            View::List => self.list_view(ui),
            View::Icons => self.icon_view(ui),
        }
    }

    fn central_message(&self) -> Option<String> {
        if let Some(e) = &self.error {
            return Some(format!("{}\n{e}", self.t("No se pudo abrir la carpeta")));
        }
        if self.loading && self.shown.is_empty() {
            return Some(self.t("Cargando…").to_string());
        }
        if self.shown.is_empty() {
            let text = if self.filter.has_text() {
                "Nada coincide con el filtro."
            } else {
                "Esta carpeta está vacía."
            };
            return Some(self.t(text).to_string());
        }
        None
    }

    /// What a click on an item does; shared by both views.
    fn item_clicks(&mut self, resp: &egui::Response, e: &Entry, activated: &mut Option<Entry>, trashed: &mut Option<PathBuf>) {
        if resp.clicked() || resp.secondary_clicked() {
            self.selected = Some(e.path.clone());
        }
        if resp.double_clicked() {
            *activated = Some(e.clone());
        }
        let (open, copy, bin) = (self.t("Abrir"), self.t("Copiar la ruta"), self.t("Mover a la papelera"));
        resp.context_menu(|ui| {
            if ui.button(open).clicked() {
                *activated = Some(e.clone());
                ui.close();
            }
            if ui.button(copy).clicked() {
                ui.ctx().copy_text(e.path.to_string_lossy().into_owned());
                ui.close();
            }
            ui.separator();
            if ui.button(bin).clicked() {
                *trashed = Some(e.path.clone());
                ui.close();
            }
        });
    }

    fn name_color(&self, e: &Entry) -> egui::Color32 {
        // MOD-38: red if broken, dim if hidden.
        if e.broken {
            c(self.theme.red)
        } else if e.hidden {
            c(self.theme.fg_dim)
        } else {
            c(self.theme.fg)
        }
    }

    fn list_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        const ROW: f32 = 26.0;
        let (size_w, date_w) = (96.0, 170.0);
        let full = ui.available_width();
        let name_w = (full - size_w - date_w - 16.0).max(120.0);

        // The header, at the same positions as the rows: a click sorts by
        // that column, another one reverses it.
        let mut clicked_column = None;
        let (head, _) = ui.allocate_exact_size(vec2(full, 22.0), Sense::hover());
        let columns = [
            (Column::Name, "Nombre", head.left() + 36.0, name_w - 36.0, Align2::LEFT_CENTER),
            (Column::Size, "Tamaño", head.left() + name_w, size_w - 8.0, Align2::RIGHT_CENTER),
            (
                Column::Modified,
                "Modificado",
                head.left() + name_w + size_w + 8.0,
                date_w - 8.0,
                Align2::LEFT_CENTER,
            ),
        ];
        for (column, title, x, width, align) in columns {
            let cell = Rect::from_min_size(egui::pos2(x, head.top()), vec2(width, head.height()));
            let resp = ui.interact(cell, ui.scope_id().with(("columna", title)), Sense::click());
            let active = self.order.column == column;
            let color = c(if active || resp.hovered() { self.theme.fg } else { self.theme.fg_dim });
            let at = if align == Align2::RIGHT_CENTER {
                cell.right_center()
            } else {
                cell.left_center()
            };
            let text = ui.painter().text(at, align, self.t(title), FontId::proportional(12.0), color);
            if active {
                // A small arrow beside the title: down when descending.
                let side = if align == Align2::RIGHT_CENTER {
                    text.left() - 9.0
                } else {
                    text.right() + 9.0
                };
                let m = egui::pos2(side, cell.center().y);
                let d = if self.order.descending { 1.0 } else { -1.0 };
                let st = Stroke::new(1.4, color);
                ui.painter().line_segment([m + vec2(-3.5, -2.0 * d), m + vec2(0.0, 2.0 * d)], st);
                ui.painter().line_segment([m + vec2(0.0, 2.0 * d), m + vec2(3.5, -2.0 * d)], st);
            }
            if resp.clicked() {
                clicked_column = Some(column);
            }
        }
        if let Some(column) = clicked_column {
            if self.order.column == column {
                self.order.descending = !self.order.descending;
            } else {
                self.order.column = column;
                self.order.descending = false;
            }
            self.arrange();
            self.save_settings();
        }
        ui.separator();

        let mut activated = None;
        let mut trashed = None;
        let shown = std::mem::take(&mut self.shown);
        // Only the rows in sight are built (UI-02).
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, ROW, shown.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for i in range {
                    let e = &shown[i];
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                    let selected = self.selected.as_ref() == Some(&e.path);
                    let p = ui.painter();
                    if selected {
                        p.rect_filled(rect, look::RADIUS, alpha(self.theme.accent, 70));
                    } else if resp.hovered() {
                        p.rect_filled(rect, look::RADIUS, alpha(self.theme.fg, 18));
                    } else if i % 2 == 1 {
                        p.rect_filled(rect, look::RADIUS, alpha(self.theme.bg_light, 60));
                    }
                    let icon = Rect::from_center_size(rect.left_center() + vec2(18.0, 0.0), vec2(18.0, 18.0));
                    draw::icon(p, icon, e, &self.theme);
                    let dim = c(self.theme.fg_dim);
                    let font = FontId::proportional(13.5);
                    let name_rect = Rect::from_min_max(rect.left_top() + vec2(36.0, 0.0), rect.left_bottom() + vec2(name_w - 6.0, 0.0));
                    let name = egui::Label::new(RichText::new(e.display_name()).font(font.clone()).color(self.name_color(e)))
                        .truncate()
                        .selectable(false);
                    let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(name_rect).layout(Layout::left_to_right(Align::Center)));
                    cell.add(name);
                    let size = match e.size {
                        Some(s) => format::size(s, self.size_iec, self.lang),
                        None => String::new(),
                    };
                    let p = ui.painter();
                    p.text(
                        rect.left_center() + vec2(name_w + size_w - 8.0, 0.0),
                        Align2::RIGHT_CENTER,
                        size,
                        font.clone(),
                        dim,
                    );
                    p.text(
                        rect.left_center() + vec2(name_w + size_w + 8.0, 0.0),
                        Align2::LEFT_CENTER,
                        format::date(e.mtime, self.dates, self.lang),
                        font,
                        dim,
                    );
                    let resp = resp.on_hover_text(e.path.to_string_lossy());
                    self.item_clicks(&resp, e, &mut activated, &mut trashed);
                }
            });
        self.shown = shown;
        self.after_clicks(&ctx, activated, trashed);
    }

    fn icon_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        const ICON: f32 = 64.0;
        // PAN-33: the cell is max(icon + 60, 128) wide and icon + text lines + 22 high.
        let cell = vec2((ICON + 60.0).max(128.0), ICON + 2.0 * 17.0 + 22.0);
        let per_row = ((ui.available_width() / cell.x).floor() as usize).max(1);
        let rows = self.shown.len().div_ceil(per_row);
        let left = ((ui.available_width() - per_row as f32 * cell.x) / 2.0).max(0.0);

        let mut activated = None;
        let mut trashed = None;
        let shown = std::mem::take(&mut self.shown);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, cell.y, rows, |ui, range| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                for row in range {
                    ui.horizontal(|ui| {
                        ui.add_space(left);
                        for e in shown.iter().skip(row * per_row).take(per_row) {
                            let (rect, resp) = ui.allocate_exact_size(cell, Sense::click());
                            let inner = rect.shrink(3.0);
                            let selected = self.selected.as_ref() == Some(&e.path);
                            let p = ui.painter();
                            if selected {
                                p.rect_filled(inner, look::RADIUS, alpha(self.theme.accent, 75));
                            } else if resp.hovered() {
                                p.rect_filled(inner, look::RADIUS, alpha(self.theme.accent, 28));
                            }
                            let icon = Rect::from_center_size(inner.center_top() + vec2(0.0, 8.0 + ICON / 2.0), vec2(ICON, ICON));
                            draw::icon(p, icon, e, &self.theme);
                            let text_rect = Rect::from_min_max(inner.left_top() + vec2(4.0, ICON + 12.0), inner.right_bottom() - vec2(4.0, 2.0));
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(text_rect).layout(Layout::top_down(Align::Center)));
                            let name = RichText::new(e.display_name()).font(FontId::proportional(12.5)).color(self.name_color(e));
                            child.add(egui::Label::new(name).wrap().selectable(false).halign(Align::Center));
                            let resp = resp.on_hover_text(e.path.to_string_lossy());
                            self.item_clicks(&resp, e, &mut activated, &mut trashed);
                        }
                    });
                }
            });
        self.shown = shown;
        self.after_clicks(&ctx, activated, trashed);
    }

    fn after_clicks(&mut self, ctx: &egui::Context, activated: Option<Entry>, trashed: Option<PathBuf>) {
        if let Some(e) = activated {
            self.activate(ctx, &e);
        }
        if let Some(p) = trashed {
            self.trash(ctx, p);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.take_listings();
        self.keys(&ctx);

        let t = self.theme.clone();
        let bar = egui::Frame::NONE.fill(c(t.bg_dark)).inner_margin(egui::Margin::symmetric(8, 6));
        egui::Panel::top("cabecera")
            .frame(bar)
            .show_separator_line(false)
            .show(ui, |ui| self.header(ui));
        egui::Panel::bottom("estado")
            .frame(bar.inner_margin(egui::Margin::symmetric(10, 4)))
            .show_separator_line(false)
            .show(ui, |ui| self.status(ui));
        let side = if self.sidebar_right {
            egui::Panel::right("lateral")
        } else {
            egui::Panel::left("lateral")
        };
        side.frame(egui::Frame::NONE.fill(c(t.bg_dark)).inner_margin(egui::Margin::symmetric(8, 2)))
            .default_size(190.0)
            .size_range(140.0..=360.0)
            .show_separator_line(false)
            .show(ui, |ui| self.sidebar(ui));
        // The view is a card on the window, as in Luna 1.5.
        let card = egui::Frame::NONE
            .fill(c(t.bg))
            .corner_radius(10)
            .inner_margin(egui::Margin::same(8))
            .outer_margin(egui::Margin::symmetric(4, 2));
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(c(t.bg_dark))).show(ui, |ui| {
            card.show(ui, |ui| self.view(ui));
        });
    }
}
