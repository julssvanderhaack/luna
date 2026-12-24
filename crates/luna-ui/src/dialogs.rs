//! Las subventanas, pintadas como las de Cid (`widgets`): conflictos (OPS-23),
//! confirmaciones, errores, propiedades, atajos, «Acerca de» y los ajustes (`settings_dlg`).
//! Todas se ajustan a la ventana: no pasan de su ancho y, si no caben a lo alto, su cuerpo
//! se desplaza con los botones siempre a la vista.

use crate::app::{display_name, Action, Dialog, LunaApp};
use crate::widgets::{self, Look, Part};
use egui::text::{CCursor, CCursorRange};
use egui::{pos2, vec2, Align2, RichText, Sense, Ui};
use luna_core::format::{self, DateStyle};
use luna_core::i18n::{keys, tr, trf};
use luna_core::ops::Answer;
use luna_core::places::same_path;
use luna_core::Location;
use luna_integrations::git::GitRequest;
use luna_platform::Volume;
use std::path::PathBuf;

/// El aviso de la licencia (el de Cid).
pub const WARRANTY: &str = "Este programa es software libre: puede redistribuirlo y/o modificarlo bajo los términos de la Licencia Pública General de GNU publicada por la Free Software Foundation, versión 3 o (a su elección) cualquier versión posterior.\n\nEste programa no tiene ningún tipo de garantía de uso: se distribuye tal cual, con la esperanza de que sea útil, pero SIN NINGUNA GARANTÍA, ni siquiera la garantía implícita de COMERCIABILIDAD o de IDONEIDAD PARA UN PROPÓSITO PARTICULAR. El autor no se hace responsable de los daños que pueda causar su uso. Consulte la Licencia Pública General de GNU para más detalles.";

const SOURCE_URL: &str = "https://github.com/julssvanderhaack/luna";
const LICENSE_URL: &str = "https://www.gnu.org/licenses/gpl-3.0.html";

/// Una fila «etiqueta: valor», con la etiqueta en gris en su columna y el valor partido en
/// líneas si no cabe.
fn info_row(ui: &mut Ui, lk: &Look, label_w: f32, label: &str, value: &str) {
    let w = label_w.min(ui.available_width() * 0.4);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(w, lk.size * 1.6), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, lk.font(1.0), lk.muted);
        ui.add(egui::Label::new(RichText::new(value).font(lk.font(1.0)).color(lk.fg)).wrap());
    });
}

/// Un texto centrado que se parte en líneas a lo ancho que haya.
fn centered(ui: &mut Ui, text: &str, font: egui::FontId, color: egui::Color32) {
    let mut job = egui::text::LayoutJob::simple(text.to_string(), font, color, ui.available_width());
    job.halign = egui::Align::Center;
    ui.label(job);
}

/// Una fila de la lista de atajos: las teclas, cada una en su pastilla (pasan a otra línea si
/// no caben en su columna), y lo que hacen.
fn shortcut_row(ui: &mut Ui, lk: &Look, keys: &str, what: &str) {
    let avail = ui.available_width();
    let key_w = (250.0 * lk.k()).min(avail * 0.45);
    let chip_h = (lk.size * 1.75).round();
    let font = lk.mono(0.9);
    let mut placed = Vec::new();
    let (mut x, mut line) = (0.0f32, 0usize);
    for part in keys.split(", ") {
        let w = widgets::text_w(ui, part, font.clone()) + 16.0;
        if x > 0.0 && x + w > key_w {
            x = 0.0;
            line += 1;
        }
        placed.push((x, line, w, part));
        x += w + 6.0;
    }
    let chips_h = (line + 1) as f32 * (chip_h + 4.0) - 4.0;
    let g = ui.painter().layout(what.to_string(), lk.font(1.0), lk.fg, (avail - key_w - 12.0).max(80.0));
    let h = chips_h.max(g.size().y).max(lk.bh() - 6.0) + 6.0;
    let (r, _) = ui.allocate_exact_size(vec2(avail, h), Sense::hover());
    let top = r.center().y - chips_h * 0.5;
    for (x, line, w, part) in placed {
        let chip = egui::Rect::from_min_size(pos2(r.left() + x, top + line as f32 * (chip_h + 4.0)), vec2(w, chip_h));
        ui.painter().rect_filled(chip, lk.radius.min(6.0), lk.raised);
        ui.painter().text(chip.center(), Align2::CENTER_CENTER, part, font.clone(), lk.fg);
    }
    ui.painter().galley(pos2(r.left() + key_w + 12.0, r.center().y - g.size().y * 0.5), g, lk.fg);
}

/// Una pregunta que se contesta escribiendo.
pub struct Input {
    title: String,
    label: String,
    ok: String,
    text: String,
    focus: bool,
    what: Asked,
}

/// Para qué es lo que se escribe.
enum Asked {
    /// Una rama nueva de ese repositorio de git.
    Branch(PathBuf),
    /// El nombre de ese marcador: vacío vuelve a ser el de la carpeta (L04).
    Bookmark(PathBuf),
    /// Las pestañas de ahora, como espacio de trabajo.
    Workspace,
    /// El nombre nuevo de algo encontrado con el buscador (L12).
    Rename(PathBuf),
    /// La contraseña de un disco cifrado, y si después se abre en otra pestaña.
    Unlock(Volume, bool),
}

impl LunaApp {
    /// «Nueva rama…» (GIT-11).
    pub fn ask_branch(&mut self, root: PathBuf) {
        let w = Input { title: tr("Nueva rama"), label: tr("Nombre de la rama:"), ok: tr("Crear"), text: String::new(), focus: true, what: Asked::Branch(root) };
        self.open_dialog(Dialog::Input(Box::new(w)));
    }

    /// «Renombrar marcador…» (L04): con el nombre que ya tiene en la barra lateral.
    pub fn ask_bookmark_name(&mut self, path: PathBuf) {
        let text = match self.bookmarks.items().into_iter().find(|b| same_path(&b.path, &path)) {
            Some(b) => crate::sidebar::bookmark_name(&self.kf, &b),
            None => display_name(&Location::Dir(path.clone()), &self.kf),
        };
        let w = Input { title: tr("Renombrar marcador"), label: tr("Nombre:"), ok: tr("Aceptar"), text, focus: true, what: Asked::Bookmark(path) };
        self.open_dialog(Dialog::Input(Box::new(w)));
    }

    /// «Guardar espacio de trabajo…»: con el nombre del que se abrió, para ponerlo al día.
    pub fn ask_workspace_name(&mut self) {
        let text = self.workspace.clone().unwrap_or_default();
        let w = Input { title: tr("Guardar espacio de trabajo"), label: tr("Nombre:"), ok: tr("Guardar"), text, focus: true, what: Asked::Workspace };
        self.open_dialog(Dialog::Input(Box::new(w)));
    }

    /// Renombrar lo encontrado: uno, con esta pregunta; varios, en lote.
    pub fn ask_new_name(&mut self, paths: Vec<PathBuf>) {
        if paths.len() > 1 {
            return self.open_batch(paths);
        }
        let Some(path) = paths.into_iter().next() else { return };
        let text = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let w = Input { title: tr("Renombrar"), label: tr("Nombre:"), ok: tr("Aceptar"), text, focus: true, what: Asked::Rename(path) };
        self.open_dialog(Dialog::Input(Box::new(w)));
    }

    /// Montar un disco cifrado: lo que se escribe no se guarda en ningún sitio.
    pub fn ask_unlock(&mut self, v: Volume, new_tab: bool) {
        let title = trf("Abrir «%1»", &[&crate::disks::volume_name(&v)]);
        let w = Input { title, label: tr("Este disco está cifrado. Contraseña:"), ok: tr("Abrir"), text: String::new(), focus: true, what: Asked::Unlock(v, new_tab) };
        self.open_dialog(Dialog::Input(Box::new(w)));
    }

    /// Pinta la pregunta; devuelve si sigue abierta.
    fn input_dialog(&mut self, ctx: &egui::Context, w: &mut Input, acts: &mut Vec<Action>) -> bool {
        let lk = self.look();
        let ready = matches!(w.what, Asked::Bookmark(_)) || !w.text.trim().is_empty();
        let (mut go, mut cancel) = (ctx.input(|i| i.key_pressed(egui::Key::Enter)), false);
        let shown = widgets::modal(ctx, "escribir", &lk, 480.0, &w.title, |ui, part| match part {
            Part::Body => {
                ui.label(RichText::new(&w.label).font(lk.font(1.0)).color(lk.fg));
                let id = egui::Id::unique("escribir-campo");
                let resp = match w.what {
                    Asked::Unlock(..) => widgets::secret_field(ui, &lk, id, &mut w.text),
                    _ => widgets::field(ui, &lk, id, &mut w.text, "", 2000.0),
                };
                if std::mem::take(&mut w.focus) || (go && !ready) {
                    resp.request_focus();
                    // Al renombrar, elegido sin la extensión (salvo en las carpetas).
                    if let Asked::Rename(path) = &w.what {
                        let n = if path.is_dir() { w.text.chars().count() } else { luna_core::names::stem_and_ext(&w.text).0.chars().count() };
                        let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                        st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(n))));
                        st.store(ui.ctx(), id);
                    }
                }
            }
            Part::Foot => {
                widgets::buttons_right(ui, |ui| {
                    cancel = widgets::outline_button(ui, &lk, &tr("Cancelar"), false).clicked();
                    go |= widgets::outline_button_if(ui, &lk, &w.ok, true, ready).clicked();
                });
            }
            Part::Head => {}
        });
        if go && ready {
            if let Asked::Unlock(v, new_tab) = &w.what {
                self.mount(v.clone(), Some(std::mem::take(&mut w.text)), *new_tab);
                return false;
            }
            let text = w.text.trim();
            acts.push(match &w.what {
                Asked::Branch(root) => Action::Git(GitRequest::new(root, &["switch", "-c", text])),
                Asked::Bookmark(path) => Action::BookmarkName(path.clone(), text.to_string()),
                Asked::Workspace => Action::WorkspaceName(text.to_string()),
                Asked::Rename(path) => Action::RenameTo(path.clone(), text.to_string()),
                Asked::Unlock(..) => return false,
            });
            return false;
        }
        !cancel && !shown.esc
    }
}

impl LunaApp {
    pub fn dialogs(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        let lk = self.look();
        let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
        // Conflictos primero: el trabajo está esperando.
        if let Some(q) = self.conflicts.front() {
            let style = DateStyle::from_index(self.s.date_format);
            let iec = self.s.size_iec;
            let desc = |size: i64, mtime: i64, dir: bool| {
                let what = if dir { tr("Carpeta") } else { format::size(size, iec) };
                format!("{what}{}{}", format::SEP, format::date(mtime, style))
            };
            let (name, newd, oldd, both_dirs) = (
                q.name.clone(),
                desc(q.new_size, q.new_mtime, q.new_is_dir),
                desc(q.old_size, q.old_mtime, q.old_is_dir),
                q.new_is_dir && q.old_is_dir,
            );
            let mut answer = None;
            let mut all = self.conflict_all;
            let more = self.conflicts.len() > 1;
            let title = trf("Ya existe «%1»", &[&name]);
            let lw = 110.0 * lk.k();
            let shown = widgets::modal(ctx, "conflicto", &lk, 600.0, &title, |ui, part| match part {
                Part::Body => {
                    info_row(ui, &lk, lw, &tr("Nuevo:"), &newd);
                    info_row(ui, &lk, lw, &tr("Existente:"), &oldd);
                    ui.add_space(4.0);
                    let text = if more { tr("Hacer lo mismo con los demás conflictos") } else { tr("Hacer lo mismo con los demás") };
                    widgets::checkbox(ui, &lk, &mut all, &text);
                }
                Part::Foot => {
                    widgets::buttons_right(ui, |ui| {
                        if widgets::outline_button(ui, &lk, &tr("Cancelar"), false).clicked() {
                            answer = Some(Answer::Cancel);
                        }
                        if widgets::outline_button(ui, &lk, &tr("Omitir"), false).clicked() {
                            answer = Some(Answer::Skip);
                        }
                        if widgets::outline_button(ui, &lk, &tr("Conservar ambos"), false).clicked() {
                            answer = Some(Answer::KeepBoth);
                        }
                        let replace = if both_dirs { tr("Combinar") } else { tr("Reemplazar") };
                        if widgets::outline_button(ui, &lk, &replace, true).clicked() {
                            answer = Some(Answer::Replace);
                        }
                    });
                }
                Part::Head => {}
            });
            self.conflict_all = all;
            if shown.esc && answer.is_none() {
                answer = Some(Answer::Cancel);
            }
            if let Some(a) = answer {
                self.answer_conflict(a);
            }
            return;
        }
        let Some(mut d) = self.dialog.take() else { return };
        let mut keep = true;
        match &mut d {
            Dialog::Confirm { title, text, ok, action } => {
                let mut go = false;
                let mut cancel = false;
                let shown = widgets::modal(ctx, "confirmar", &lk, 520.0, title, |ui, part| match part {
                    Part::Body => {
                        ui.add(egui::Label::new(RichText::new(&*text).font(lk.font(1.05)).color(lk.fg)).wrap());
                    }
                    Part::Foot => {
                        widgets::buttons_right(ui, |ui| {
                            if widgets::outline_button(ui, &lk, &tr("Cancelar"), false).clicked() {
                                cancel = true;
                            }
                            if widgets::outline_button(ui, &lk, ok, true).clicked() {
                                go = true;
                            }
                        });
                    }
                    Part::Head => {}
                });
                if go || enter {
                    acts.push(Action::Confirmed(Box::new(action.clone())));
                    keep = false;
                } else if cancel || shown.esc {
                    keep = false;
                }
            }
            Dialog::Errors { title, items } => {
                let mut ok = false;
                let shown = widgets::modal(ctx, "errores", &lk, 600.0, title, |ui, part| match part {
                    Part::Body => {
                        for it in items.iter() {
                            ui.add(egui::Label::new(RichText::new(it).font(lk.font(1.0)).color(lk.fg)).wrap());
                        }
                    }
                    Part::Foot => {
                        widgets::buttons_right(ui, |ui| {
                            if widgets::outline_button(ui, &lk, &tr("Aceptar"), true).clicked() {
                                ok = true;
                            }
                        });
                    }
                    Part::Head => {}
                });
                if ok || enter || shown.esc {
                    keep = false;
                }
            }
            Dialog::About => {
                let mut ok = false;
                let logo = self.logo_texture(ctx, 110.0);
                let shown = widgets::modal(ctx, "acerca", &lk, 560.0, "", |ui, part| match part {
                    Part::Body => {
                        ui.vertical_centered(|ui| {
                            ui.add_space(4.0);
                            ui.add(egui::Image::new(egui::load::SizedTexture::new(logo, egui::Vec2::splat(110.0))));
                            ui.add_space(10.0);
                            centered(ui, "Luna.", lk.bold(1.5), lk.fg);
                            centered(ui, &trf("Versión %1", &[&luna_core::version()]), lk.font(1.0), lk.muted);
                            ui.add_space(4.0);
                            centered(ui, &tr("Explorador de archivos ligero hecho en Rust."), lk.font(1.0), lk.fg);
                            centered(ui, &trf("Autores: %1", &["Julio Albisua, Jennifer Albisua"]), lk.font(1.0), lk.fg);
                            centered(ui, &tr("En honor a mi gata siamesa Luna."), lk.font(1.0), lk.fg);
                            centered(ui, &tr("Rust y egui · terminal con alacritty_terminal y ConPTY"), lk.font(1.0), lk.muted);
                            centered(ui, &tr("Licencia Pública General de GNU, versión 3 (GPL v3)"), lk.bold(1.0), lk.fg);
                            ui.add_space(6.0);
                            centered(ui, &tr(WARRANTY), lk.font(0.85), lk.muted);
                            ui.add_space(8.0);
                            // El código y la licencia, en el navegador.
                            ui.horizontal_wrapped(|ui| {
                                let links = [(tr("Código fuente"), SOURCE_URL), (tr("Texto de la licencia"), LICENSE_URL)];
                                let total: f32 = links.iter().map(|(l, _)| widgets::text_w(ui, l, lk.font(1.0))).sum::<f32>() + 30.0;
                                ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
                                ui.spacing_mut().item_spacing.x = 30.0;
                                for (label, url) in &links {
                                    if widgets::link(ui, &lk, label).on_hover_text(*url).clicked() {
                                        ui.ctx().open_url(egui::OpenUrl::new_tab(*url));
                                    }
                                }
                            });
                        });
                    }
                    Part::Foot => {
                        ui.add_space(10.0);
                        ui.vertical_centered(|ui| {
                            if widgets::outline_button(ui, &lk, &tr("Cerrar"), true).clicked() {
                                ok = true;
                            }
                        });
                    }
                    Part::Head => {}
                });
                if ok || enter || shown.esc {
                    keep = false;
                }
            }
            Dialog::Shortcuts => {
                let mut ok = false;
                let filter = &mut self.shortcut_filter;
                let shown = widgets::modal(ctx, "atajos", &lk, 720.0, &tr("Atajos de teclado"), |ui, part| match part {
                    Part::Head => {
                        let r = widgets::field(ui, &lk, egui::Id::unique("luna-atajos-buscar"), filter, &tr("Buscar un atajo"), 300.0);
                        if !r.has_focus() && ui.memory(|m| m.focused().is_none()) {
                            r.request_focus();
                        }
                        widgets::separator(ui, &lk);
                    }
                    Part::Body => {
                        let want = crate::settings_dlg::fold(filter.trim());
                        let mut n = 0;
                        for (k, what) in SHORTCUTS {
                            let (k, what) = (keys(k), tr(what));
                            if !want.is_empty() && !crate::settings_dlg::fold(&format!("{k} {what}")).contains(&want) {
                                continue;
                            }
                            n += 1;
                            shortcut_row(ui, &lk, &k, &what);
                        }
                        if n == 0 {
                            ui.label(RichText::new(tr("Ningún atajo casa con eso")).font(lk.font(1.0)).color(lk.muted));
                        }
                    }
                    Part::Foot => {
                        ui.add_space(4.0);
                        // El texto, a la altura del botón.
                        ui.spacing_mut().interact_size.y = lk.bh();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr("Esc: cerrar")).font(lk.font(1.0)).color(lk.muted));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if widgets::outline_button(ui, &lk, &tr("Cerrar"), true).clicked() {
                                    ok = true;
                                }
                            });
                        });
                    }
                });
                if ok || shown.esc {
                    self.shortcut_filter.clear();
                    keep = false;
                }
            }
            Dialog::Jump(j) => keep = self.jump_dialog(ctx, j, acts),
            Dialog::Palette(w) => keep = self.palette_dialog(ctx, w, acts),
            Dialog::Preview(w) => keep = self.preview_dialog(ctx, w, acts),
            Dialog::Pick(p) => keep = self.picker_dialog(ctx, p, acts),
            Dialog::Batch(w) => keep = self.batch_dialog(ctx, w),
            Dialog::Dupes(w) => keep = self.dupes_dialog(ctx, w, acts),
            Dialog::Compare(w) => keep = self.compare_dialog(ctx, w, acts),
            Dialog::Input(w) => keep = self.input_dialog(ctx, w, acts),
            Dialog::Connect(w) => keep = self.connect_dialog(ctx, w, acts),
            Dialog::Secret(w) => keep = self.secret_dialog(ctx, w),
            Dialog::Pack(w) => keep = self.pack_dialog(ctx, w),
            Dialog::GitText(w) => keep = self.git_text_dialog(ctx, w),
            Dialog::GitLog(w) => keep = self.git_log_dialog(ctx, w, acts),
            Dialog::GitCommit(w) => keep = self.git_commit_dialog(ctx, w, acts),
            Dialog::Crypt(w) => keep = self.crypt_dialog(ctx, w, acts),
            Dialog::NewKey(w) => keep = self.new_key_dialog(ctx, w),
            Dialog::Settings => {
                keep = self.settings_dialog(ctx, acts);
            }
        }
        if !keep {
            if std::mem::take(&mut self.park) {
                self.parked.push(d);
            }
            // Vuelve la que esperaba detrás, salvo que se haya abierto otra.
            if self.dialog.is_none() {
                self.next_dialog();
            }
        } else if let Some(over) = self.dialog.replace(d) {
            self.open_dialog(over);
        }
    }
}

pub const SHORTCUTS: &[(&str, &str)] = &[
    ("Alt+← / Alt+→", "Atrás / adelante"),
    ("Alt+↑, Retroceso", "Carpeta superior"),
    ("Alt+Inicio", "Carpeta personal"),
    ("Ctrl+P", "Ir a una carpeta"),
    ("Ctrl+Mayús+P", "Paleta de comandos"),
    ("Ctrl+T / Ctrl+W", "Pestaña nueva / cerrar pestaña"),
    ("Ctrl+Mayús+T", "Recuperar la última pestaña cerrada"),
    ("Ctrl+Tab", "Pestaña siguiente"),
    ("Ctrl+N", "Ventana nueva"),
    ("F5, Ctrl+R", "Actualizar"),
    ("Ctrl+L, Alt+D", "Escribir la ruta"),
    ("Ctrl+F", "Buscar archivos o texto (barra lateral)"),
    ("Espacio", "Vista previa"),
    ("Escribir", "Saltar al archivo que empieza así"),
    ("Ctrl+H", "Mostrar u ocultar archivos ocultos"),
    ("Ctrl+1 … Ctrl+4", "Iconos, Compacta, Lista, Lista detallada"),
    ("Ctrl++ / Ctrl+−, Ctrl+rueda", "Iconos más grandes / más pequeños"),
    ("Mayús+F10, Menú", "Menú de lo seleccionado"),
    ("F2", "Renombrar (en lote, con varios)"),
    ("Supr", "Mover a la papelera"),
    ("Mayús+Supr", "Eliminar definitivamente"),
    ("Ctrl+C / Ctrl+X / Ctrl+V", "Copiar / cortar / pegar"),
    ("Ctrl+A", "Seleccionar todo"),
    ("Ctrl+Mayús+I", "Invertir selección"),
    ("Ctrl+Z / Ctrl+Y", "Deshacer / rehacer"),
    ("Ctrl+Mayús+N", "Nueva carpeta"),
    ("Ctrl+Mayús+C", "Copiar ruta"),
    ("Alt+Intro", "Propiedades"),
    ("F3", "Vista dividida"),
    ("F6", "Pasar al otro panel"),
    ("F4, Ctrl+`", "Mostrar u ocultar el terminal"),
    ("Mayús+F4", if cfg!(windows) { "Abrir en Windows Terminal" } else { "Abrir un terminal externo" }),
    ("F9", "Barra lateral"),
    ("Ctrl+D", "Añadir a marcadores"),
    ("Ctrl+,", "Ajustes"),
    ("Ctrl+Q", "Salir"),
];
