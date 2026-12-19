//! The settings window (SET-10 to SET-21) and the table of shortcuts
//! (WIN-95).
//!
//! Every control reads and writes its key of `App::settings` (the table is
//! `luna_core::setkeys`). A change is applied at once (`apply_settings`) and
//! saved half a second after the first one waiting (SET-02).

use super::*;
use luna_core::setkeys::{self, toolbar};

/// SET-11, in their order.
const PAGES: [&str; 7] = [
    "Vista",
    "Apariencia",
    "Barra superior",
    "Barra lateral",
    "Comportamiento",
    "Miniaturas",
    "Terminal",
];
pub(super) const PAGE_TOOLBAR: usize = 2;

/// WIN-95.
const SHORTCUTS: [(&str, &str); 23] = [
    ("Alt+← / Alt+→ / Alt+↑", "Atrás / adelante / carpeta superior"),
    ("Retroceso", "Carpeta superior"),
    ("Ctrl+L", "Escribir una ruta"),
    ("Ctrl+P", "Ir a una carpeta (zoxide y marcadores)"),
    ("Ctrl+F o escribir", "Filtrar; Intro busca en subcarpetas"),
    ("Ctrl+T / Ctrl+W", "Abrir / cerrar pestaña"),
    ("Ctrl+Tab", "Siguiente pestaña"),
    ("F3 / F6", "Vista dividida / cambiar de panel"),
    ("F9", "Barra lateral"),
    ("Ctrl+1 … Ctrl+6", "Iconos, compacta, lista, detallada, árbol, columnas"),
    ("Ctrl + rueda, Ctrl+/−", "Tamaño de los iconos"),
    ("Ctrl+H", "Mostrar ocultos"),
    ("F2", "Renombrar (en lote si hay varios)"),
    ("Supr / Mayús+Supr", "Papelera / eliminar definitivamente"),
    ("Ctrl+C / X / V", "Copiar / cortar / pegar"),
    ("Ctrl+Mayús+N", "Nueva carpeta"),
    ("Alt+Intro", "Propiedades"),
    ("F4", "Terminal integrado"),
    ("Mayús+F4", "Terminal aparte"),
    ("Ctrl+Z / Ctrl+Mayús+Z", "Deshacer / rehacer"),
    ("Ctrl+D", "Añadir a marcadores"),
    ("Ctrl+,", "Ajustes"),
    ("Arrastrar + Ctrl / Mayús / ambos", "Copiar / mover / enlazar"),
];

/// What this part of the window remembers (`App::ui_settings`).
#[derive(Default)]
pub(super) struct State {
    open: bool,
    page: usize,
    /// SET-02: when the first change not yet saved was made.
    pending: Option<Instant>,
    shortcuts: bool,
    /// The row of the header's editor that is chosen (SET-15).
    row: usize,
    /// SET-15: the row being dragged to another place, and where it would go.
    dragging_row: Option<usize>,
    drop_row: Option<usize>,
    /// The text of «Orden:» while it is being written (SET-21).
    terminal: Option<String>,
    /// The icon theme in use, to load another only when it changes.
    icon_theme: Option<String>,
    /// SET-13: what «Seguir al sistema» follows and the themes installed,
    /// looked for once each time the window opens.
    icon_themes: Option<(String, Vec<(String, bool)>)>,
    /// THM-12: the watch on the desktop's theme and what it last said.
    theme_watch: Option<luna_platform::watch::Watcher>,
    theme_touched: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// THM-13: when the folder of the theme last changed.
    theme_changed: Option<Instant>,
    /// THM-14: the state of the theme that is applied.
    theme_print: String,
}

impl App {
    /// SET-10, SET-11: the window, on the page asked for.
    pub(super) fn open_settings(&mut self, page: usize) {
        self.ui_settings.open = true;
        self.ui_settings.icon_themes = None;
        self.ui_settings.page = page.min(PAGES.len() - 1);
        self.ui_settings.terminal = None;
    }

    pub(super) fn open_shortcuts(&mut self) {
        self.ui_settings.shortcuts = true;
    }

    /// KEY-34. `true` while one of the two windows is open: the keys are
    /// theirs (Esc closes).
    pub(super) fn ui_settings_keys(&mut self, ctx: &egui::Context) -> bool {
        let pressed = |m: egui::Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(egui::Modifiers::COMMAND, Key::Comma) {
            if self.ui_settings.open {
                self.close_settings();
            } else {
                self.open_settings(0);
            }
            return true;
        }
        if !self.ui_settings.open && !self.ui_settings.shortcuts {
            return false;
        }
        if pressed(egui::Modifiers::NONE, Key::Escape) {
            if self.ui_settings.shortcuts {
                self.ui_settings.shortcuts = false;
            } else {
                self.close_settings();
            }
        }
        true
    }

    /// SET-02: what was changed is written 500 ms after the first change.
    /// THM-12: starts watching the desktop's theme. Not in the tests.
    pub(super) fn watch_theme(&mut self, ctx: &egui::Context) {
        let Some(home) = luna_platform::home() else { return };
        self.ui_settings.theme_print = theme::system_fingerprint(&home);
        let Some(folder) = theme::system_watch_folder(&home) else { return };
        let (touched, ctx) = (self.ui_settings.theme_touched.clone(), ctx.clone());
        let mut watcher = luna_platform::watch::Watcher::of_contents(move || {
            touched.store(true, std::sync::atomic::Ordering::Relaxed);
            ctx.request_repaint();
        });
        if watcher.watch(&folder) {
            self.ui_settings.theme_watch = Some(watcher);
        }
    }

    /// THM-13, THM-14: 600 ms after the last change in the theme's folder,
    /// and only if the theme itself is another, it is read and applied again.
    fn poll_theme(&mut self, ctx: &egui::Context) {
        let wait = Duration::from_millis(600);
        if self.ui_settings.theme_touched.swap(false, std::sync::atomic::Ordering::Relaxed) {
            self.ui_settings.theme_changed = Some(Instant::now());
        }
        let Some(since) = self.ui_settings.theme_changed else { return };
        if since.elapsed() < wait {
            ctx.request_repaint_after(wait - since.elapsed());
            return;
        }
        self.ui_settings.theme_changed = None;
        let Some(home) = luna_platform::home() else { return };
        // The folder may have been replaced: it is watched again.
        if let (Some(watcher), Some(folder)) = (self.ui_settings.theme_watch.as_mut(), theme::system_watch_folder(&home)) {
            watcher.watch(&folder);
        }
        self.reload_theme(ctx, &home);
    }

    /// Reads the themes again if the desktop's is another; says whether it did.
    pub(super) fn reload_theme(&mut self, ctx: &egui::Context, home: &Path) -> bool {
        let print = theme::system_fingerprint(home);
        if print == self.ui_settings.theme_print {
            return false;
        }
        self.ui_settings.theme_print = print;
        self.themes = theme::all(Some(home));
        self.apply_settings(ctx); // THM-15
        true
    }

    pub(super) fn ui_settings_poll(&mut self, ctx: &egui::Context) {
        self.poll_theme(ctx);
        let Some(since) = self.ui_settings.pending else { return };
        let wait = Duration::from_millis(500);
        if since.elapsed() >= wait {
            self.ui_settings.pending = None;
            self.save_settings();
        } else {
            ctx.request_repaint_after(wait - since.elapsed());
        }
    }

    fn close_settings(&mut self) {
        self.commit_terminal();
        self.ui_settings.open = false;
        if self.ui_settings.pending.take().is_some() {
            self.save_settings();
        }
    }

    /// A key was changed: the window follows now, the file in a moment.
    pub(super) fn settings_changed(&mut self, ctx: &egui::Context) {
        self.apply_settings(ctx);
        self.ui_settings.pending.get_or_insert_with(Instant::now);
        ctx.request_repaint();
    }

    /// What the window keeps of the settings, read again from them (SET-02,
    /// SET-04). The other way round is `save_settings`.
    pub(super) fn apply_settings(&mut self, ctx: &egui::Context) {
        let mut relabel = false;
        let s = &self.settings;
        self.filter.show_hidden = setkeys::flag(s, "view/showHidden");
        self.order = Order {
            column: Column::from_setting(setkeys::int(s, "view/sortColumn")),
            descending: setkeys::flag(s, "view/sortDescending"),
            folders_first: setkeys::flag(s, "view/foldersFirst"),
        };
        let view = View::from_setting(setkeys::int(s, "view/mode"));
        self.icon_zoom = setkeys::int(s, "view/iconZoom") as usize;
        self.list_zoom = setkeys::int(s, "view/listZoom") as usize;
        self.size_iec = setkeys::flag(s, "view/sizeIEC");
        self.dates = DateStyle::from_setting(setkeys::int(s, "view/dateFormat"));
        self.sidebar_right = setkeys::flag(s, "sidebar/right");
        self.sidebar_visible = setkeys::flag(s, "sidebar/visible");
        self.pathbar_text = setkeys::flag(s, "view/pathbarText");
        self.confirm_delete_setting = setkeys::flag(s, "behavior/confirmDelete");
        let lang = Lang::from_setting(&s.text("look/language"));
        let theme_name = s.text("look/theme");
        let accent = setkeys::accent(s);
        let icon_theme = s.text("look/iconTheme");
        if view != self.view {
            self.view = view;
            self.across = 1;
        }
        if lang != self.lang {
            self.lang = lang;
            self.names = NameOrder::new(lang);
            relabel = true;
        }
        // SET-13: the theme's own accent, unless the file names a colour.
        self.theme = theme::find(&self.themes, &theme_name);
        if let Some((r, g, b)) = accent {
            self.theme.accent = luna_core::Rgb(r, g, b);
        }
        look::set_radius(setkeys::int(s, "look/cornerRadius")); // THM-26
        look::apply(ctx, &self.theme);
        self.ui_look_apply(ctx); // THM-17, THM-19
        if self.ui_settings.icon_theme.as_deref() != Some(icon_theme.as_str()) {
            if self.ui_settings.icon_theme.is_some() {
                self.icons = Icons::new(&icon_theme);
            }
            self.ui_settings.icon_theme = Some(icon_theme);
        }
        if relabel {
            self.ui_open_language_changed();
        }
        self.arrange_all();
    }

    /// A text with the characters the interface font lacks written another
    /// way: the bundled font has no arrows nor box lines, and the toolkit
    /// refuses to draw a character it has no shape for.
    fn spelled_out(&self, ctx: &egui::Context, text: &str) -> String {
        let font = FontId::proportional(self.ui_text());
        let mut out = String::with_capacity(text.len());
        for ch in text.chars() {
            if !matches!(ch, '←' | '→' | '↑' | '─' | '−') || ctx.fonts_mut(|f| f.has_glyph(&font, ch)) {
                out.push(ch);
                continue;
            }
            match (ch, self.lang) {
                ('←', Lang::Es) => out.push_str("Izquierda"),
                ('→', Lang::Es) => out.push_str("Derecha"),
                ('↑', Lang::Es) => out.push_str("Arriba"),
                ('←', _) => out.push_str("Left"),
                ('→', _) => out.push_str("Right"),
                ('↑', _) => out.push_str("Up"),
                ('─' | '−', _) => out.push('-'),
                _ => out.push(ch),
            }
        }
        out
    }

    // ── controls: each is one row of the form ───────────────────────────

    fn form_label(&self, ui: &mut egui::Ui, label: &'static str) {
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.label(self.t(label));
        });
    }

    /// A yes-or-no key.
    fn check(&mut self, ui: &mut egui::Ui, key: &str, label: &'static str) {
        let mut on = setkeys::flag(&self.settings, key);
        ui.label("");
        if ui.checkbox(&mut on, self.t(label)).changed() {
            self.settings.set(key, on);
            self.settings_changed(&ui.ctx().clone());
        }
        ui.end_row();
    }

    /// A key that is one of a few, by its number.
    fn choice(&mut self, ui: &mut egui::Ui, key: &str, label: &'static str, options: &[&'static str]) {
        let texts: Vec<&str> = options.iter().map(|o| self.t(o)).collect();
        let mut at = (setkeys::int(&self.settings, key).max(0) as usize).min(texts.len() - 1);
        self.form_label(ui, label);
        let changed = egui::ComboBox::from_id_salt(key)
            .width(260.0)
            .selected_text(texts[at])
            .show_index(ui, &mut at, texts.len(), |i| texts[i].to_string())
            .changed();
        if changed {
            self.settings.set(key, at as i64);
            self.settings_changed(&ui.ctx().clone());
        }
        ui.end_row();
    }

    /// A key that is one of some values, each with its text.
    fn pick<T: PartialEq + Clone + ToString>(&mut self, ui: &mut egui::Ui, key: &str, label: &'static str, current: T, options: &[(T, String)]) {
        self.form_label(ui, label);
        let shown = options
            .iter()
            .find(|(v, _)| *v == current)
            .map(|(_, t)| t.clone())
            .unwrap_or_else(|| current.to_string());
        let mut chosen: Option<T> = None;
        egui::ComboBox::from_id_salt(key)
            .width(260.0)
            .selected_text(shown)
            // WIN-99: a long list scrolls, it never shows everything at once.
            .height(240.0)
            .show_ui(ui, |ui| {
                for (value, text) in options {
                    if ui.selectable_label(*value == current, text).clicked() {
                        chosen = Some(value.clone());
                    }
                }
            });
        if let Some(value) = chosen {
            self.settings.set(key, value);
            self.settings_changed(&ui.ctx().clone());
        }
        ui.end_row();
    }

    /// A number between two, with what it says beside it.
    fn slider(&mut self, ui: &mut egui::Ui, key: &str, label: &'static str, (low, high, step): (i64, i64, f64), text: impl Fn(i64) -> String) {
        let mut v = setkeys::int(&self.settings, key).clamp(low, high);
        self.form_label(ui, label);
        let changed = ui
            .horizontal(|ui| {
                let changed = ui.add(egui::Slider::new(&mut v, low..=high).step_by(step).show_value(false)).changed();
                ui.label(text(v));
                changed
            })
            .inner;
        if changed {
            self.settings.set(key, v);
            self.settings_changed(&ui.ctx().clone());
        }
        ui.end_row();
    }

    /// SET-13, SET-16: points from 0 to 24; from 1 to 5 it is kept as 0.
    fn points(&mut self, ui: &mut egui::Ui, key: &str, label: &'static str, zero: &'static str) {
        let mut v = setkeys::decimal(&self.settings, key).round().clamp(0.0, 24.0);
        let zero = self.t(zero);
        self.form_label(ui, label);
        let field = egui::DragValue::new(&mut v)
            .range(0.0..=24.0)
            .speed(0.1)
            .custom_formatter(|n, _| if n < 0.5 { zero.to_string() } else { format!("{n:.0} pt") });
        if ui.add(field).changed() {
            self.settings.set(key, setkeys::readable_points(v));
            self.settings_changed(&ui.ctx().clone());
        }
        ui.end_row();
    }

    fn note_text(&self, ui: &mut egui::Ui, text: &'static str) {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(self.t(text)).color(c(self.theme.fg_dim))).wrap());
    }

    fn form(&mut self, ui: &mut egui::Ui, id: &str, rows: impl FnOnce(&mut App, &mut egui::Ui)) {
        egui::Grid::new(id)
            .num_columns(2)
            .spacing(vec2(12.0, 10.0))
            .min_col_width(220.0)
            .show(ui, |ui| rows(self, ui));
    }

    // ── the pages ───────────────────────────────────────────────────────

    /// SET-12.
    fn page_view(&mut self, ui: &mut egui::Ui) {
        self.form(ui, "ajustes-vista", |app, ui| {
            app.choice(
                ui,
                "view/mode",
                "Vista predeterminada:",
                &["Iconos", "Compacta", "Lista", "Lista detallada", "Árbol", "Columnas"],
            );
            app.choice(
                ui,
                "view/iconZoom",
                "Tamaño de los iconos:",
                &["32 px", "48 px", "64 px", "96 px", "128 px", "192 px"],
            );
            app.choice(ui, "view/listZoom", "Tamaño en listas:", &["Muy pequeño", "Pequeño", "Mediano", "Grande"]);
            let columns = ["Nombre", "Tamaño", "Tipo", "Fecha de modificación", "Permisos", "Propietario"];
            app.choice(ui, "view/sortColumn", "Ordenar por:", &columns);
            app.check(ui, "view/sortDescending", "Orden descendente");
            app.check(ui, "view/foldersFirst", "Carpetas antes que archivos");
            app.check(ui, "view/showHidden", "Mostrar archivos ocultos");
            app.choice(
                ui,
                "view/dateFormat",
                "Fechas:",
                &["Relativas (hoy, ayer…)", "Fecha y hora", "ISO (2026-10-19 15:30)"],
            );
            let mut iec = setkeys::flag(&app.settings, "view/sizeIEC") as usize;
            app.form_label(ui, "Unidades de tamaño:");
            let units = [app.t("Decimales (kB, MB, GB)"), app.t("Binarias (KiB, MiB, GiB)")];
            if egui::ComboBox::from_id_salt("view/sizeIEC")
                .width(260.0)
                .selected_text(units[iec])
                .show_index(ui, &mut iec, 2, |i| units[i].to_string())
                .changed()
            {
                app.settings.set("view/sizeIEC", iec == 1);
                app.settings_changed(&ui.ctx().clone());
            }
            ui.end_row();
            app.check(ui, "view/showItemCounts", "Mostrar cuántos elementos tiene cada carpeta");
            app.choice(
                ui,
                "view/groupBy",
                "Agrupar la vista de iconos:",
                &["Sin agrupar", "Por tipo", "Por fecha de modificación"],
            );
        });
    }

    /// SET-13, and the theme, which Luna takes from Omarchy and luna-rs lets
    /// one choose.
    fn page_look(&mut self, ui: &mut egui::Ui) {
        self.form(ui, "ajustes-apariencia", |app, ui| {
            let languages = [("es".to_string(), "Español".to_string()), ("en_US".to_string(), "English (US)".to_string())];
            app.pick(ui, "look/language", "Idioma:", app.lang.code().to_string(), &languages);
            let themes: Vec<(String, String)> = app.themes.iter().map(|t| (t.name.clone(), t.name.clone())).collect();
            app.pick(ui, "look/theme", "Tema:", app.theme.name.clone(), &themes);
            let styles = [
                "Iconos del tema GTK",
                "Glifos de Omarchy (Nerd Font, colores del tema)",
                "Líneas, como Files de Omarchy",
            ];
            app.choice(ui, "look/iconStyle", "Estilo de iconos:", &styles);
            app.choice(ui, "look/uiFont", "Tipografía:", &["Del sistema", "La de Omarchy, como Files"]);
            // SET-13: «Tema de iconos GTK:», the system's and those installed.
            let (system, installed) = app
                .ui_settings
                .icon_themes
                .get_or_insert_with(|| {
                    if app.fake_bin.is_some() {
                        ("Adwaita".to_string(), Vec::new()) // the tests hand theirs over
                    } else {
                        (crate::icons::system_theme(), crate::icons::installed_themes())
                    }
                })
                .clone();
            let mut themes = vec![(String::new(), app.t("Seguir al sistema (%1)").replace("%1", &system))];
            themes.extend(installed.into_iter().map(|(name, ours)| {
                let shown = if ours {
                    app.t("%1 (incluido en Luna)").replace("%1", &name)
                } else {
                    name.clone()
                };
                (name, shown)
            }));
            let now = app.settings.text("look/iconTheme");
            app.pick(ui, "look/iconTheme", "Tema de iconos GTK:", now, &themes);

            // The accent: a colour of one's own, or the theme's.
            app.form_label(ui, "Color de acento:");
            let own = setkeys::accent(&app.settings);
            let now = app.theme.accent;
            let mut rgb = [now.0, now.1, now.2];
            ui.horizontal(|ui| {
                let picked = ui.color_edit_button_srgb(&mut rgb).changed();
                let hex = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
                ui.label(if own.is_some() {
                    hex.clone()
                } else {
                    app.t("Del tema (%1)").replace("%1", &hex)
                });
                if picked {
                    app.settings.set("look/accent", hex);
                    app.settings_changed(&ui.ctx().clone());
                }
                if ui.add_enabled(own.is_some(), egui::Button::new(app.t("Usar el del tema"))).clicked() {
                    app.settings.set("look/accent", "");
                    app.settings_changed(&ui.ctx().clone());
                }
            });
            ui.end_row();

            app.points(ui, "look/viewFontPt", "Texto de las vistas:", "Como el sistema");
            let (px, square) = (app.t("%1 px"), app.t("cuadradas"));
            app.slider(ui, "look/cornerRadius", "Redondez de las esquinas:", (0, 16, 1.0), |v| {
                if v == 0 {
                    square.to_string()
                } else {
                    px.replace("%1", &v.to_string())
                }
            });
            app.choice(
                ui,
                "look/moduleGap",
                "Separación entre módulos:",
                &["Juntos, con una línea fina", "Separados, como en Sonata"],
            );
        });
    }

    fn toolbar_name(&self, item: &str) -> String {
        match toolbar::name(item) {
            "back" => self.t("Atrás").to_string(),
            "forward" => self.t("Adelante").to_string(),
            "up" => self.t("Carpeta superior").to_string(),
            "path" => self.t("Barra de ruta").to_string(),
            "search" => self.t("Buscar").to_string(),
            "menu" => self.t("Luna (menú)").to_string(),
            _ => format!("────  {}  ────", self.t("nuevo grupo")),
        }
    }

    /// SET-06: the layout is kept normalised; the chosen row follows its item.
    fn set_layout(&mut self, ctx: &egui::Context, layout: Vec<String>, follow: Option<String>) {
        let layout = toolbar::normalize(&layout);
        if let Some(at) = follow.and_then(|item| layout.iter().position(|i| *i == item)) {
            self.ui_settings.row = at;
        }
        self.ui_settings.row = self.ui_settings.row.min(layout.len().saturating_sub(1));
        self.settings.set_list("toolbar/layout", &layout);
        self.settings_changed(ctx);
    }

    /// SET-14, SET-15.
    fn page_toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.form(ui, "ajustes-barra", |app, ui| {
            app.choice(ui, "toolbar/style", "Estilo:", &["Solo iconos", "Iconos y texto", "Iconos juntos (agrupados)"]);
            app.choice(ui, "toolbar/iconSize", "Tamaño de los iconos:", &["Pequeños", "Medianos", "Grandes"]);
        });
        ui.add_space(8.0);
        let layout = toolbar::read(&self.settings);
        let row = self.ui_settings.row.min(layout.len().saturating_sub(1));
        let mut next: Option<(Vec<String>, Option<String>)> = None;
        ui.horizontal_top(|ui| {
            egui::Frame::NONE
                .fill(c(self.theme.bg))
                .stroke(Stroke::new(1.0, c(self.theme.muted)))
                .corner_radius(look::radius_small())
                .inner_margin(6)
                .show(ui, |ui| {
                    ui.set_min_size(vec2(360.0, 300.0));
                    ui.set_max_width(360.0);
                    // One row under another (the frame would take the
                    // left-to-right of the line it is in).
                    ui.with_layout(egui::Layout::top_down(Align::Min), |ui| {
                        let mut rows: Vec<Rect> = Vec::new();
                        for (i, item) in layout.iter().enumerate() {
                            let name = toolbar::name(item);
                            let shown = ui.horizontal(|ui| {
                                if item == "|" {
                                    ui.add_space(22.0);
                                } else if name == "path" || name == "menu" {
                                    let mut on = true;
                                    ui.add_enabled(false, egui::Checkbox::without_text(&mut on))
                                        .on_disabled_hover_text(self.t("Siempre visible; se puede mover"));
                                } else {
                                    let mut on = !toolbar::hidden(item);
                                    if ui.add(egui::Checkbox::without_text(&mut on)).changed() {
                                        let mut l = layout.clone();
                                        l[i] = if on { name.to_string() } else { format!("-{name}") };
                                        next = Some((l.clone(), Some(l[i].clone())));
                                    }
                                }
                                let mut label = ui.selectable_label(i == row, self.spelled_out(&ctx, &self.toolbar_name(item)));
                                if item == "|" {
                                    label = label.on_hover_text(self.t("Lo que hay debajo va en otro grupo"));
                                }
                                let label = label.interact(Sense::drag());
                                if label.clicked() {
                                    self.ui_settings.row = i;
                                }
                                if label.drag_started() {
                                    self.ui_settings.dragging_row = Some(i);
                                    self.ui_settings.row = i;
                                }
                            });
                            rows.push(shown.response.rect);
                        }
                        // SET-15: a row is dragged to its new place; a line shows
                        // where it would go.
                        if let Some(from) = self.ui_settings.dragging_row {
                            // Where it would go is kept while the pointer is known:
                            // when the button goes up, it may be gone.
                            if let Some(pointer) = ui.ctx().pointer_latest_pos() {
                                let to = rows.iter().position(|r| pointer.y < r.center().y).unwrap_or(rows.len());
                                let y = rows.get(to).map_or_else(|| rows.last().map_or(0.0, |r| r.bottom()), |r| r.top());
                                ui.painter().hline(ui.min_rect().x_range(), y, Stroke::new(2.0, c(self.theme.accent)));
                                self.ui_settings.drop_row = Some(to);
                            }
                            if !ui.input(|i| i.pointer.primary_down()) {
                                self.ui_settings.dragging_row = None;
                                let to = self.ui_settings.drop_row.take().unwrap_or(from);
                                let to = if to > from { to - 1 } else { to };
                                if to != from && from < layout.len() {
                                    let mut l = layout.clone();
                                    let item = l.remove(from);
                                    l.insert(to.min(l.len()), item.clone());
                                    self.ui_settings.row = to;
                                    next = Some((l, Some(item)));
                                }
                            }
                        }
                    });
                });
            ui.vertical(|ui| {
                let moved = |to: usize| {
                    let mut l = layout.clone();
                    let item = l.remove(row);
                    l.insert(to, item.clone());
                    (l, Some(item))
                };
                if ui.add_enabled(row > 0, egui::Button::new(self.t("Subir"))).clicked() {
                    next = Some(moved(row - 1));
                }
                if ui.add_enabled(row + 1 < layout.len(), egui::Button::new(self.t("Bajar"))).clicked() {
                    next = Some(moved(row + 1));
                }
                if ui.button(self.t("Separar grupo")).clicked() {
                    let mut l = layout.clone();
                    l.insert((row + 1).min(l.len()), "|".to_string());
                    next = Some((l, None));
                }
                let separator = layout.get(row).is_some_and(|i| i == "|");
                if ui.add_enabled(separator, egui::Button::new(self.t("Quitar separación"))).clicked() {
                    let mut l = layout.clone();
                    l.remove(row);
                    next = Some((l, None));
                }
                if ui.button(self.t("Restablecer")).clicked() {
                    next = Some((toolbar::default(), None));
                }
            });
        });
        if let Some((layout, follow)) = next {
            // A moved separator has no name to follow: it stays where it went.
            let follow = follow.filter(|item| item != "|");
            self.set_layout(&ctx, layout, follow);
        }
        self.note_text(
            ui,
            "De arriba abajo = de izquierda a derecha. Arrastra para mover, marca para mostrar y usa las separaciones para formar grupos (con el estilo «Iconos juntos» cada grupo va unido). Clic derecho sobre la barra para cambios rápidos.",
        );
    }

    /// SET-16.
    fn page_sidebar(&mut self, ui: &mut egui::Ui) {
        self.form(ui, "ajustes-lateral", |app, ui| {
            let mut right = setkeys::flag(&app.settings, "sidebar/right") as usize;
            app.form_label(ui, "Posición:");
            let sides = [app.t("Izquierda"), app.t("Derecha")];
            if egui::ComboBox::from_id_salt("sidebar/right")
                .width(260.0)
                .selected_text(sides[right])
                .show_index(ui, &mut right, 2, |i| sides[i].to_string())
                .changed()
            {
                app.settings.set("sidebar/right", right == 1);
                app.settings_changed(&ui.ctx().clone());
            }
            ui.end_row();
            app.check(ui, "sidebar/visible", "Mostrar la barra lateral (F9)");
            app.check(
                ui,
                "sidebar/autoHide",
                "Ocultarla cuando la ventana es estrecha (menos de 720 px, como media pantalla)",
            );
            app.points(ui, "sidebar/fontPt", "Tamaño del texto:", "Automático (algo menor)");
            let sizes: Vec<(i64, String)> = [12, 14, 16, 18, 20, 24, 32].iter().map(|n| (*n, format!("{n} px"))).collect();
            app.pick(
                ui,
                "sidebar/iconSize",
                "Tamaño de los iconos:",
                setkeys::int(&app.settings, "sidebar/iconSize"),
                &sizes,
            );
            app.choice(ui, "sidebar/spacing", "Espaciado:", &["Compacto", "Normal", "Amplio"]);
            app.check(ui, "sidebar/places", "Lugares");
            app.check(ui, "sidebar/bookmarks", "Marcadores");
            app.check(ui, "sidebar/devices", "Dispositivos");
        });
        self.note_text(
            ui,
            "Aunque se oculte, F9 o el botón de abajo a la izquierda la muestran mientras la ventana siga estrecha.",
        );
    }

    /// SET-17, SET-18.
    fn page_behaviour(&mut self, ui: &mut egui::Ui) {
        self.form(ui, "ajustes-comportamiento", |app, ui| {
            app.check(ui, "behavior/singleClick", "Abrir con un solo clic");
            app.check(ui, "behavior/middleClickNewTab", "Clic central abre carpetas en pestaña nueva");
            app.check(ui, "behavior/smoothScroll", "Desplazamiento suave con la rueda del ratón");
            app.slider(ui, "behavior/wheelSpeed", "Velocidad de la rueda:", (25, 500, 25.0), |v| format!("{v} %"));
            app.slider(ui, "behavior/touchSpeed", "Velocidad del touchpad:", (25, 500, 25.0), |v| format!("{v} %"));
            app.check(ui, "behavior/typeToSearch", "Escribir filtra la carpeta (si no, salta al nombre)");
            app.check(ui, "behavior/searchRecursive", "Al buscar, incluir subcarpetas por defecto");
            app.check(ui, "behavior/confirmTrash", "Preguntar antes de mover a la papelera");
            app.check(ui, "behavior/confirmDelete", "Preguntar antes de eliminar definitivamente");
            let days = setkeys::int(&app.settings, "behavior/trashDays");
            let mut choices = vec![0, 7, 30, 60, 90];
            if !choices.contains(&days) {
                choices.push(days);
            }
            let older = app.t("Lo que lleve más de %1 días");
            let texts: Vec<(i64, String)> = choices
                .iter()
                .map(|d| {
                    (
                        *d,
                        if *d == 0 {
                            app.t("Nunca").to_string()
                        } else {
                            older.replace("%1", &d.to_string())
                        },
                    )
                })
                .collect();
            app.pick(ui, "behavior/trashDays", "Vaciar la papelera sola:", days, &texts);
            app.check(ui, "behavior/restoreSession", "Recordar las pestañas al cerrar");
            if cfg!(feature = "sound") {
                // CLP-01: only where there is sound.
                app.check(
                    ui,
                    "behavior/previewAudio",
                    "En la vista previa de una canción, escuchar 30 segundos de la mitad",
                );
            }
            app.choice(
                ui,
                "behavior/executableText",
                "Programas y scripts:",
                &["Preguntar qué hacer", "Abrirlos como texto", "Ejecutarlos"],
            );
        });
        self.note_text(
            ui,
            "Acciones propias: los programas ejecutables de la carpeta de acciones salen en el menú contextual (Acciones) y reciben los archivos seleccionados. El ejemplo de esa carpeta explica cómo limitarlas a ciertos tipos.",
        );
        self.ui_chooser_setting(ui); // SET-19
    }

    /// SET-20.
    fn page_thumbs(&mut self, ui: &mut egui::Ui) {
        self.form(ui, "ajustes-miniaturas", |app, ui| {
            app.check(ui, "thumbs/enabled", "Mostrar miniaturas");
            app.check(ui, "thumbs/videos", "De vídeos y carátulas de música (ffmpegthumbnailer)");
            app.check(ui, "thumbs/pdf", "De documentos PDF");
            app.check(ui, "thumbs/books", "De libros (EPUB), cómics (CBZ, CBR) y tipos de letra");
            let mut mb = setkeys::int(&app.settings, "thumbs/maxMB");
            app.form_label(ui, "Tamaño máximo de imagen:");
            if ui.add(egui::DragValue::new(&mut mb).range(1..=2000).suffix(" MB")).changed() {
                app.settings.set("thumbs/maxMB", mb);
                app.settings_changed(&ui.ctx().clone());
            }
            ui.end_row();
        });
        self.note_text(ui, "Las miniaturas se guardan en la caché de miniaturas del sistema (compartida con otros gestores de archivos) y se generan con pocos hilos para no cargar la CPU.");
    }

    /// SET-21: the order is kept on Intro or on leaving the field.
    fn commit_terminal(&mut self) {
        if let Some(text) = self.ui_settings.terminal.take() {
            let text = text.trim().to_string();
            if text != setkeys::text(&self.settings, "terminal/command") {
                self.settings.set("terminal/command", text);
                self.ui_settings.pending.get_or_insert_with(Instant::now);
            }
        }
    }

    fn page_terminal(&mut self, ui: &mut egui::Ui) {
        self.form(ui, "ajustes-terminal", |app, ui| {
            app.form_label(ui, "Orden:");
            let mut text = app
                .ui_settings
                .terminal
                .clone()
                .unwrap_or_else(|| setkeys::text(&app.settings, "terminal/command"));
            let field = ui.add(egui::TextEdit::singleline(&mut text).desired_width(320.0));
            if field.changed() {
                app.ui_settings.terminal = Some(text);
            }
            if field.lost_focus() {
                app.commit_terminal();
            }
            ui.end_row();
            app.check(
                ui,
                "terminal/clickInserts",
                "Con el terminal integrado abierto (F4), un clic en un archivo escribe su nombre",
            );
        });
        self.note_text(ui, "Terminal aparte, en la carpeta actual (Mayús+F4).");
    }

    // ── the windows ─────────────────────────────────────────────────────

    pub(super) fn ui_settings_windows(&mut self, ctx: &egui::Context) {
        if self.ui_settings.open {
            self.settings_window(ctx);
        }
        if self.ui_settings.shortcuts {
            self.shortcuts_window(ctx);
        }
    }

    /// SET-10: 900×640 where it fits, the title, the pages, a rule, the page
    /// and the foot. There is no Accept nor Cancel: it is saved at once.
    fn settings_window(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect().size();
        let size = vec2(900.0_f32.min(screen.x - 24.0), 640.0_f32.min(screen.y - 24.0));
        let frame = self.dialog_frame().inner_margin(egui::Margin {
            left: 22,
            right: 22,
            top: 18,
            bottom: 16,
        });
        let mut close = false;
        egui::Window::new(self.t("Ajustes de Luna"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_size(size - vec2(44.0, 34.0))
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(frame)
            .show(ctx, |ui| {
                self.dialog_style(ui);
                ui.set_min_size(size - vec2(44.0, 34.0));
                ui.spacing_mut().item_spacing.y = 12.0;
                ui.label(RichText::new(self.t("Ajustes")).size(self.scaled(17.3)).strong());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (i, page) in PAGES.iter().enumerate() {
                        let on = self.ui_settings.page == i;
                        let text = RichText::new(self.t(page));
                        if ui.selectable_label(on, if on { text.strong() } else { text }).clicked() {
                            self.commit_terminal();
                            self.ui_settings.page = i;
                        }
                    }
                });
                let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(rule, 0, c(self.theme.muted));
                let foot = 44.0;
                egui::ScrollArea::vertical()
                    .max_height(ui.available_height() - foot)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        match self.ui_settings.page {
                            0 => self.page_view(ui),
                            1 => self.page_look(ui),
                            2 => self.page_toolbar(ui),
                            3 => self.page_sidebar(ui),
                            4 => self.page_behaviour(ui),
                            5 => self.page_thumbs(ui),
                            _ => self.page_terminal(ui),
                        }
                    });
                ui.horizontal(|ui| {
                    ui.label(RichText::new(self.t("Se guarda al momento · Esc: cerrar")).color(c(self.theme.fg_dim)));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(self.t("Cerrar")).clicked() {
                            close = true;
                        }
                    });
                });
            });
        if close {
            self.close_settings();
        }
    }

    /// WIN-95: two columns, the keys in bold.
    fn shortcuts_window(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut close = false;
        egui::Window::new(self.t("Atajos de teclado"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(self.dialog_frame())
            .show(ctx, |ui| {
                self.dialog_style(ui);
                egui::ScrollArea::vertical().max_height(ctx.content_rect().height() - 160.0).show(ui, |ui| {
                    egui::Grid::new("atajos").num_columns(2).spacing(vec2(18.0, 6.0)).show(ui, |ui| {
                        for (keys, what) in SHORTCUTS {
                            ui.label(RichText::new(self.spelled_out(ctx, self.t(keys))).strong());
                            ui.label(self.t(what));
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(self.t("Cerrar")).clicked() {
                        close = true;
                    }
                });
            });
        if !open || close {
            self.ui_settings.shortcuts = false;
        }
    }
}

#[cfg(test)]
#[path = "ui_settings_tests.rs"]
mod tests;
