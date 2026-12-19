//! The dialogs of `ui_open.rs`: «Abrir con…» (APP-20, APP-21), the
//! question about a program (PAN-23, APP-12) and the folder chooser of
//! «Mover a» and «Copiar a» (OPS-61).

use super::*;

/// «Abrir con…» on screen.
pub(super) struct OpenWith {
    pub(super) files: Vec<PathBuf>,
    /// APP-21: the type of the first file decides.
    mime: String,
    chain: Vec<String>,
    desc: String,
    pub(super) query: String,
    /// The id of the application chosen in the list.
    pub(super) chosen: Option<String>,
    /// «Usar siempre para …».
    pub(super) always: bool,
    /// APP-23: from Properties, the choice always becomes the default.
    force_default: bool,
    focus: bool,
}

/// One application of the list: id, name, icon, comment.
pub(super) type Listed = (String, String, String, String);

/// OPS-61: the folder chooser of «Mover a» and «Copiar a».
pub(super) struct Picker {
    pub(super) copy: bool,
    pub(super) sources: Vec<PathBuf>,
    /// The folder, as typed.
    pub(super) text: String,
    error: Option<String>,
    focus: bool,
    /// The folders inside the one being typed, and which one that is.
    listed: Option<(PathBuf, Vec<String>)>,
}

/// `~` is the home.
fn expand(text: &str, home: Option<&Path>) -> PathBuf {
    match (text.trim().strip_prefix('~'), home) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches(['/', '\\'])),
        _ => PathBuf::from(text.trim()),
    }
}

impl App {
    /// APP-20: the dialog, on `files`. Where there is no list of
    /// applications, the system opens them instead.
    pub(super) fn ui_open_other_app(&mut self, files: Vec<PathBuf>, always: bool) {
        let Some(first) = files.first().cloned() else { return };
        if self.ui_open_apps().is_none() {
            for file in &files {
                self.ui_open_by_system(file);
            }
            return;
        }
        let mime = type_of(&first);
        let chain = chain_of(&mime);
        let desc = describe(&first, &mime, self.lang);
        let chosen = self.ui_open.apps.as_ref().and_then(|apps| {
            let rec = apps.recommended(&chain);
            rec.first().or(apps.all().first()).map(|a| a.id.clone())
        });
        self.ui_open.open_with = Some(OpenWith {
            files,
            mime,
            chain,
            desc,
            query: String::new(),
            chosen,
            always: false,
            force_default: always,
            focus: true,
        });
    }

    /// One row of the list: a 28 px icon and the name.
    pub(super) fn ui_open_list_row(&self, ui: &mut egui::Ui, app: &Listed, label: &str, chosen: bool) -> Response {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
        let t = &self.theme;
        let p = ui.painter();
        if chosen {
            p.rect_filled(rect, look::radius_small(), look::selection(t));
        } else if resp.hovered() {
            p.rect_filled(rect, look::radius_small(), look::hover(t));
        }
        let icon = Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), vec2(28.0, 28.0));
        if app.2.is_empty() || !self.icons.paint(p, icon, &[&app.2], None) {
            lineicons::paint(p, icon.shrink(4.0), "executable", c(t.fg));
        }
        let text = Rect::from_min_max(rect.min + vec2(42.0, 0.0), rect.max - vec2(4.0, 0.0));
        self.text_in(p, text, false, label, self.ui_text(), c(t.fg), PLAIN);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, chosen, label));
        if app.3.is_empty() {
            resp
        } else {
            resp.on_hover_text(&app.3)
        }
    }

    /// APP-20 to APP-22, while it is open. Intro opens, Esc cancels.
    pub(super) fn ui_open_with_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.ui_open.open_with.take() else { return };
        let Some(apps) = self.ui_open.apps.as_ref() else { return };
        let (mut go, mut cancel) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
            )
        });
        let listed = |a: &luna_platform::apps::App| (a.id.clone(), a.name.clone(), a.icon.clone(), a.comment.clone());
        let default = apps.default_for(&d.chain).map(|a| a.id.clone());
        let recommended: Vec<Listed> = apps.recommended(&d.chain).into_iter().map(listed).collect();
        let rest: Vec<Listed> = apps
            .all()
            .into_iter()
            .filter(|a| !recommended.iter().any(|r| r.0 == a.id))
            .map(listed)
            .collect();
        let found = |list: &[Listed]| -> Vec<Listed> {
            list.iter()
                .filter(|a| apps.by_id(&a.0).is_some_and(|app| app.matches(&d.query)))
                .cloned()
                .collect()
        };
        let (recommended, rest) = (found(&recommended), found(&rest));
        // The first one shown is chosen when the choice is no longer there.
        if !recommended.iter().chain(&rest).any(|a| Some(&a.0) == d.chosen.as_ref()) {
            d.chosen = recommended.iter().chain(&rest).next().map(|a| a.0.clone());
        }
        let title = match d.files.as_slice() {
            [one] => fill(self.t("Elige la aplicación para abrir «%1»"), &[&file_name(one)]),
            many => fill(self.t("Elige la aplicación para abrir %1 archivos"), &[&many.len().to_string()]),
        };
        egui::Modal::new(egui::Id::unique("abrir-con")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(408.0);
            ui.set_max_height(488.0);
            ui.label(RichText::new(title).size(self.scaled(15.0)).strong());
            ui.add_space(6.0);
            let search = ui.add(
                egui::TextEdit::singleline(&mut d.query)
                    .id(egui::Id::unique("abrir-con-buscar"))
                    .hint_text(self.t("Buscar aplicación…"))
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut d.focus) {
                search.request_focus();
            }
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(340.0).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (header, list) in [("Recomendadas", &recommended), ("Todas las aplicaciones", &rest)] {
                    if list.is_empty() {
                        continue;
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new(self.t(header)).strong());
                    ui.add_space(2.0);
                    for app in list {
                        let mut label = app.1.clone();
                        if default.as_deref() == Some(app.0.as_str()) {
                            label.push_str(self.t("  (predeterminada)"));
                        }
                        let resp = self.ui_open_list_row(ui, app, &label, d.chosen.as_deref() == Some(app.0.as_str()));
                        if resp.clicked() || resp.double_clicked() {
                            d.chosen = Some(app.0.clone());
                        }
                        if resp.double_clicked() {
                            go = true;
                        }
                    }
                }
            });
            ui.add_space(6.0);
            if !d.force_default {
                ui.checkbox(&mut d.always, fill(self.t("Usar siempre para «%1»"), &[&d.desc]));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(d.chosen.is_some(), egui::Button::new(self.t("Abrir"))).clicked() {
                    go = true;
                }
                if ui.button(self.t("Cancelar")).clicked() {
                    cancel = true;
                }
            });
        });
        match (go, d.chosen.clone()) {
            (true, Some(id)) => {
                if d.always || d.force_default {
                    self.ui_open_set_default(&d.mime, &id);
                }
                self.ui_open_with_app(&id, &d.files);
            }
            _ if cancel => {}
            _ => self.ui_open.open_with = Some(d),
        }
    }

    /// PAN-23: «Archivo ejecutable», for the first program waiting. Esc
    /// is «Cancelar», which skips only that file.
    pub(super) fn ui_open_program_dialog(&mut self, ctx: &egui::Context) {
        let Some(file) = self.ui_open.programs.first().cloned() else { return };
        if self.ui_open.open_with.is_some() {
            return; // one question at a time
        }
        let mut answer = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)).then_some(3);
        egui::Modal::new(egui::Id::unique("programa")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(420.0);
            ui.label(RichText::new(self.t("Archivo ejecutable")).size(self.scaled(15.0)).strong());
            ui.add_space(4.0);
            ui.label(fill(self.t("«%1» es un programa. ¿Qué quieres hacer?"), &[&file_name(&file)]));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let buttons = ["Ejecutar", "Ejecutar en terminal", "Abrir", "Cancelar"];
                for (n, label) in buttons.into_iter().enumerate() {
                    if ui.button(self.t(label)).clicked() {
                        answer = Some(n);
                    }
                }
            });
        });
        let Some(answer) = answer else { return };
        self.ui_open.programs.remove(0);
        match answer {
            0 => self.ui_open_run(&file),
            1 => {
                let launch = self.ui_open_launcher().run_in_terminal(&file);
                self.ui_open_start(launch);
            }
            2 => self.ui_open_plain(vec![file]),
            _ => {}
        }
    }

    /// OPS-61: the chooser opens on the folder of the panel.
    pub(super) fn ui_open_picker(&mut self, copy: bool, sources: Vec<PathBuf>) {
        if sources.is_empty() {
            return;
        }
        let mut text = self.path.to_string_lossy().into_owned();
        if !text.ends_with(std::path::MAIN_SEPARATOR) {
            text.push(std::path::MAIN_SEPARATOR);
        }
        self.ui_open.picker = Some(Picker {
            copy,
            sources,
            text,
            error: None,
            focus: true,
            listed: None,
        });
    }

    /// The folder the field names and the start of a name typed after it.
    fn ui_open_picker_parts(&self, text: &str) -> (PathBuf, String) {
        let path = expand(text, self.home.as_deref());
        let ends = text.ends_with(['/', std::path::MAIN_SEPARATOR]);
        if ends || text.is_empty() {
            return (path, String::new());
        }
        match (path.parent(), path.file_name()) {
            (Some(parent), Some(name)) => (parent.to_owned(), name.to_string_lossy().into_owned()),
            _ => (path, String::new()),
        }
    }

    /// OPS-61, while it is open: a field with the path and, under it, the
    /// folders that complete what is typed. Intro takes the folder, Esc
    /// cancels.
    pub(super) fn ui_open_picker_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.ui_open.picker.take() else { return };
        let (mut go, mut cancel) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
            )
        });
        let (dir, start) = self.ui_open_picker_parts(&d.text);
        if d.listed.as_ref().is_none_or(|l| l.0 != dir) {
            let mut names: Vec<String> = std::fs::read_dir(&dir)
                .map(|items| {
                    items
                        .flatten()
                        .filter(|i| i.path().is_dir())
                        .map(|i| i.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            names.sort_by_key(|n| n.to_lowercase());
            d.listed = Some((dir.clone(), names));
        }
        let lower = start.to_lowercase();
        let shown: Vec<String> = d
            .listed
            .as_ref()
            .map(|l| {
                l.1.iter()
                    .filter(|n| n.to_lowercase().starts_with(&lower) && (lower.starts_with('.') || !n.starts_with('.')))
                    .take(300)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let count = d.sources.len().to_string();
        let (title, button) = if d.copy {
            (fill(self.t("Copiar %1 elemento(s) a…"), &[&count]), self.t("Copiar aquí"))
        } else {
            (fill(self.t("Mover %1 elemento(s) a…"), &[&count]), self.t("Mover aquí"))
        };
        let mut into: Option<String> = None;
        egui::Modal::new(egui::Id::unique("elegir-carpeta")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(460.0);
            ui.label(RichText::new(&title).size(self.scaled(15.0)).strong());
            ui.add_space(6.0);
            let field = ui.add(
                egui::TextEdit::singleline(&mut d.text)
                    .id(egui::Id::unique("elegir-carpeta-ruta"))
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut d.focus) {
                field.request_focus();
            }
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for name in &shown {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                    let p = ui.painter();
                    if resp.hovered() {
                        p.rect_filled(rect, look::radius_small(), look::hover(&self.theme));
                    }
                    let icon = Rect::from_center_size(rect.left_center() + vec2(12.0, 0.0), vec2(16.0, 16.0));
                    if !self.icons.paint(p, icon, &["folder"], None) {
                        lineicons::paint(p, icon, "newfolder", c(self.theme.fg));
                    }
                    let text = Rect::from_min_max(rect.min + vec2(26.0, 0.0), rect.max);
                    self.text_in(p, text, false, name, self.ui_text(), c(self.theme.fg), PLAIN);
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListBoxOption, true, name));
                    if resp.clicked() {
                        into = Some(name.clone());
                    }
                }
            });
            if let Some(error) = &d.error {
                ui.add_space(4.0);
                ui.label(RichText::new(error).color(c(self.theme.red)));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(button).clicked() {
                    go = true;
                }
                if ui.button(self.t("Cancelar")).clicked() {
                    cancel = true;
                }
            });
        });
        if let Some(name) = into {
            let mut text = dir.join(name).to_string_lossy().into_owned();
            text.push(std::path::MAIN_SEPARATOR);
            d.text = text;
            d.error = None;
            d.focus = true;
        }
        if cancel {
            return;
        }
        if go {
            let dest = std::fs::canonicalize(expand(&d.text, self.home.as_deref())).ok().filter(|p| p.is_dir());
            match dest {
                None => d.error = Some(format!("{}: {}", self.t("No se pudo abrir la carpeta"), d.text.trim())),
                Some(dest) => match d.sources.iter().find(|s| dest.starts_with(s)) {
                    Some(inside) => {
                        d.error = Some(fill(self.t("No se puede meter «%1» dentro de sí misma."), &[&file_name(inside)]));
                    }
                    None => {
                        self.acts.push(super::super::Act::UiOpen(Act::Transfer {
                            copy: d.copy,
                            dest,
                            sources: d.sources,
                        }));
                        return;
                    }
                },
            }
        }
        self.ui_open.picker = Some(d);
    }
}
