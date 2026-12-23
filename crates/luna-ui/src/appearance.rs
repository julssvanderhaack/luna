//! Ajustes → Apariencia, como la de Cid: en «Tema y colores» el tema (cada uno con sus
//! colores en el desplegable), el modo claro u oscuro del de Windows, el acento y la carpeta
//! de temas propios; en «Texto e idioma» las tipografías de la interfaz y la monoespaciada,
//! sus tamaños, la letra de las vistas y el idioma; en «Ventana» la redondez de las esquinas,
//! los botones de minimizar, maximizar y cerrar y los iconos de los archivos; y «Barra superior»
//! está en `header`. Todo se aplica en caliente.

use crate::app::{Action, LunaApp};
use crate::fonts::{OWN_MONO, OWN_UI};
use crate::settings_dlg::Rows;
use crate::lineicons::{self, Icon};
use crate::theme::{alpha, mix, Palette};
use crate::themes::SYSTEM;
use crate::widgets::{self, closes, combo_button, drop_down, drop_frame, drop_place, line, Look};
use crate::winbtn;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use luna_core::i18n::{tr, trf};
use luna_core::settings::{FileIcons, DEFAULT_MONO_FONT, DEFAULT_UI_FONT};
use luna_core::Location;

const DEFAULT_RADIUS: i64 = 6;

/// Las seis muestras de color, de derecha a izquierda desde `right`.
fn swatches(p: &egui::Painter, right: f32, cy: f32, sw: &[Color32; 6]) {
    for (k, c) in sw.iter().enumerate() {
        let sx = right - (sw.len() - k) as f32 * 11.0;
        p.rect_filled(Rect::from_min_size(pos2(sx, cy - 4.0), vec2(8.0, 8.0)), 2.0, *c);
    }
}

/// Un estilo de los botones de la ventana: su nombre y los tres botones al final de `r`, sobre
/// una franja del color de la barra.
fn button_row(p: &egui::Painter, lk: &Look, style: winbtn::Style, r: Rect, left: f32, strong: bool) {
    let strip = Rect::from_min_max(pos2(r.right() - style.width() - 8.0, r.top() + 2.0), pos2(r.right() - 4.0, r.bottom() - 2.0));
    let x = r.left() + left;
    line(p, pos2(x, r.center().y), strip.left() - x - 8.0, &tr(style.name()), if strong { lk.bold(1.0) } else { lk.font(1.0) }, lk.fg);
    let p = p.with_clip_rect(strip.intersect(p.clip_rect()));
    p.rect_filled(strip, 3.0, lk.pal.bg_dark);
    winbtn::preview(&p, strip.shrink2(vec2(2.0, 0.0)), style, lk);
}

/// Una fila del desplegable de temas, pintada con sus colores.
struct Sample {
    /// Lo que se guarda en `look/theme`.
    key: String,
    label: String,
    surface: Color32,
    fg: Color32,
    border: Color32,
    accent: Color32,
    swatches: [Color32; 6],
}

impl LunaApp {
    /// El nombre que se enseña de una tipografía guardada.
    fn font_label(&self, value: &str, is_ui: bool) -> String {
        match value {
            "" if is_ui && self.desktop_appearance() => format!("{OWN_MONO} ({})", tr("Sistema")),
            "" if !cfg!(windows) => tr("Sistema"),
            "" if is_ui => format!("Segoe UI ({})", tr("la de Windows")),
            "" => format!("{} ({})", crate::fonts::windows_mono_name(), tr("la de Windows")),
            v if v.eq_ignore_ascii_case(OWN_UI) => format!("{OWN_UI} ({})", tr("la de Cid")),
            v if v.eq_ignore_ascii_case(OWN_MONO) => format!("{OWN_MONO} ({})", tr("la de Cid")),
            v => v.to_string(),
        }
    }

    /// Las filas del desplegable: primero la del sistema y luego todos los temas.
    fn theme_samples(&self) -> Vec<Sample> {
        let sys = Palette::new(self.look, &self.s, self.desktop_theme.as_ref());
        let native = Palette::system(self.look, &self.s);
        let mut v = vec![Sample {
            key: SYSTEM.into(),
            label: tr("Sistema"),
            surface: sys.bg,
            fg: sys.fg,
            border: sys.muted,
            accent: sys.accent,
            swatches: [sys.accent, sys.red, sys.green, sys.yellow, sys.blue, sys.cyan],
        }, Sample {
            key: String::new(),
            label: if cfg!(windows) { tr("Windows") } else { tr("Claro u oscuro") },
            surface: native.bg,
            fg: native.fg,
            border: native.muted,
            accent: native.accent,
            swatches: [native.accent, native.red, native.green, native.yellow, native.blue, native.cyan],
        }];
        v.extend(self.themes.iter().map(|t| Sample {
            key: t.name.clone(),
            label: t.name.clone(),
            surface: t.surface,
            fg: t.fg,
            border: t.border,
            accent: t.accent,
            swatches: t.swatches(),
        }));
        v
    }

    /// Cierra los desplegables de esta página.
    pub(crate) fn close_drops(&mut self) {
        self.theme_drop = false;
        self.winbtn_drop = false;
        self.font_pick = None;
    }

    fn theme_combo(&mut self, ui: &mut Ui, lk: &Look) {
        let samples = self.theme_samples();
        let cur_key = if self.s.theme == SYSTEM {
            SYSTEM
        } else {
            crate::themes::find(&self.themes, &self.s.theme).map_or("", |t| t.name.as_str())
        };
        let cur = samples.iter().find(|s| s.key == cur_key).unwrap_or(&samples[0]);
        let (combo, resp) = combo_button(ui, lk, (300.0 * lk.k()).min(ui.available_width()).max(160.0), |p, r| {
            line(p, pos2(r.left() + 14.0, r.center().y), r.width() - 136.0, &cur.label, lk.bold(1.0), lk.fg);
            swatches(p, r.right() - 34.0, r.center().y, &cur.swatches);
        });
        if resp.clicked() {
            let open = !self.theme_drop;
            self.close_drops();
            self.theme_drop = open;
        }
        ui.add_space(14.0);
        ui.add(egui::Label::new(RichText::new(trf("%1 temas", &[&samples.len().to_string()])).font(lk.font(0.9)).color(lk.muted)).extend());
        if !self.theme_drop {
            return;
        }
        // El desplegable: cada tema con sus colores (fondo, texto, borde y acento).
        let rh = widgets::drop_row_h(lk);
        let height = widgets::drop_list_h(lk, samples.len());
        let (chosen, close) = drop_down(&ui.ctx().clone(), lk, Id::unique("luna-theme-drop"), combo, combo.width(), height, |ui| {
            let mut chosen = None;
            for s in &samples {
                let (r, rr) = ui.allocate_exact_size(vec2(ui.available_width(), rh), Sense::click());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let hot = rr.hovered();
                let on = s.key == cur.key;
                let p = ui.painter();
                let bx = r.shrink2(vec2(1.0, 1.5));
                p.rect_filled(bx, 4.0, s.surface);
                p.rect_stroke(bx, 4.0, Stroke::new(if hot { 2.0 } else { 1.0 }, if hot { s.accent } else { s.border }), StrokeKind::Inside);
                let cy = r.center().y;
                if on {
                    lineicons::draw(p, pos2(r.left() + 13.5, cy), 10.0, Icon::Check, s.accent);
                }
                line(p, pos2(r.left() + 26.0, cy), r.width() - 112.0, &s.label, if on { lk.bold(1.0) } else { lk.font(1.0) }, s.fg);
                swatches(p, r.right() - 12.0, cy, &s.swatches);
                if rr.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    chosen = Some(s.key.clone());
                }
            }
            chosen
        });
        if close || chosen.is_some() {
            self.theme_drop = false;
        }
        if let Some(k) = chosen {
            self.s.theme = k;
        }
    }

    /// Los botones de la ventana: un desplegable como el de los temas, cada estilo con su
    /// muestra.
    fn winbtn_combo(&mut self, ui: &mut Ui, lk: &Look) {
        let cur = winbtn::Style::from_key(&self.s.window_buttons);
        let width = (340.0 * lk.k()).min(ui.available_width()).max(200.0);
        let (combo, resp) = ui.allocate_exact_size(vec2(width, lk.bh() + 6.0), Sense::click());
        crate::spots::mark("botones-ventana", combo);
        let p = ui.painter();
        p.rect_filled(combo, lk.rad(lk.bh()), if resp.hovered() { mix(lk.raised, lk.border, 0.6) } else { lk.raised });
        button_row(p, lk, cur, combo.with_max_x(combo.right() - 26.0), 14.0, true);
        lineicons::draw(p, pos2(combo.right() - 14.0, combo.center().y + 1.0), 9.0, Icon::ChevronDown, lk.muted);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            let open = !self.winbtn_drop;
            self.close_drops();
            self.winbtn_drop = open;
        }
        if !self.winbtn_drop {
            return;
        }
        let rh = (lk.size * 2.5).round();
        let height = winbtn::STYLES.len() as f32 * (rh + 2.0);
        let (chosen, close) = drop_down(&ui.ctx().clone(), lk, Id::unique("luna-winbtn-drop"), combo, combo.width(), height, |ui| {
            let mut chosen = None;
            for (style, key, _) in winbtn::STYLES {
                let (r, rr) = ui.allocate_exact_size(vec2(ui.available_width(), rh), Sense::click());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let on = style == cur;
                if rr.hovered() {
                    ui.painter().rect_filled(r, 4.0, lk.raised);
                } else if on {
                    ui.painter().rect_filled(r, 4.0, alpha(lk.accent, 31));
                }
                button_row(ui.painter(), lk, style, r, 10.0, on);
                if rr.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    chosen = Some(key);
                }
            }
            chosen
        });
        if close || chosen.is_some() {
            self.winbtn_drop = false;
        }
        if let Some(k) = chosen {
            self.s.window_buttons = k.to_string();
        }
    }

    /// El botón de una tipografía y, si está abierto, su selector con buscador.
    fn font_button(&mut self, ui: &mut Ui, lk: &Look, is_ui: bool) {
        let cur = if is_ui { self.s.ui_font.clone() } else { self.s.mono_font.clone() };
        let label = self.font_label(&cur, is_ui);
        let text_w = widgets::text_w(ui, &label, lk.font(1.0));
        let (button, resp) = combo_button(ui, lk, (text_w + 48.0).max(200.0 * lk.k()).min(ui.available_width()).max(140.0), |p, r| {
            p.text(pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, &label, lk.font(1.0), lk.fg);
        });
        if resp.clicked() {
            let open = self.font_pick != Some(is_ui);
            self.close_drops();
            self.font_pick = open.then_some(is_ui);
            self.font_filter.clear();
        }
        if self.font_pick != Some(is_ui) {
            return;
        }
        let ctx = ui.ctx().clone();
        let fams = self.font_families(&ctx);
        // Las de serie primero; luego las instaladas (para la monoespaciada, solo las que lo son).
        let mut entries: Vec<(String, String)> = if is_ui {
            vec![(String::new(), self.font_label("", true)), (OWN_UI.to_string(), self.font_label(OWN_UI, true))]
        } else {
            vec![(String::new(), self.font_label("", false)), (OWN_MONO.to_string(), self.font_label(OWN_MONO, false))]
        };
        if let Some(f) = &fams {
            entries.extend(
                f.iter()
                    .filter(|f| is_ui || f.mono)
                    .filter(|f| !f.name.eq_ignore_ascii_case(OWN_UI) && !f.name.eq_ignore_ascii_case(OWN_MONO))
                    .map(|f| (f.name.clone(), f.name.clone())),
            );
        }
        let width = button.width().max(340.0 * lk.k()).min(ctx.content_rect().width() - 40.0);
        let mut chosen: Option<String> = None;
        let filter_id = egui::Id::unique(("luna-font-filter", is_ui));
        // El alto justo para las que casan con el filtro (o el que quepa en la ventana).
        let rh = widgets::drop_row_h(lk);
        let typed = self.font_filter.trim().to_lowercase();
        let rows = entries.iter().filter(|(_, l)| typed.is_empty() || l.to_lowercase().contains(&typed)).count() + usize::from(fams.is_none());
        let list_h = rows.max(1) as f32 * (rh + 2.0);
        let (pos, pivot, room) = drop_place(&ctx, button, lk.bh() + 12.0 + list_h + 16.0);
        let vis = list_h.min(room - lk.bh() - 30.0).max(60.0);
        let area = egui::Area::new(egui::Id::unique(("luna-font-drop", is_ui)))
            .order(egui::Order::Tooltip)
            .pivot(pivot)
            .fixed_pos(pos)
            .show(&ctx, |ui| {
                drop_frame(lk).show(ui, |ui| {
                    ui.set_width(width);
                    let te = widgets::field(ui, lk, filter_id, &mut self.font_filter, &tr("Buscar tipografía…"), width);
                    if !te.has_focus() && ui.memory(|m| m.focused().is_none()) {
                        te.request_focus();
                    }
                    let want = self.font_filter.trim().to_lowercase();
                    let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.add_space(4.0);
                    let shown: Vec<&(String, String)> = entries.iter().filter(|(_, l)| want.is_empty() || l.to_lowercase().contains(&want)).collect();
                    if enter {
                        if let Some((v, _)) = shown.first() {
                            chosen = Some(v.clone());
                        }
                    }
                    egui::ScrollArea::vertical().max_height(vis).min_scrolled_height(vis).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (value, label) in &shown {
                            let (r, rr) = ui.allocate_exact_size(vec2(ui.available_width(), rh), Sense::click());
                            if !ui.is_rect_visible(r) {
                                continue;
                            }
                            let on = *value == cur;
                            let p = ui.painter();
                            if on {
                                p.rect_filled(r, 4.0, crate::theme::alpha(lk.accent, 51));
                            } else if rr.hovered() {
                                p.rect_filled(r, 4.0, lk.raised);
                            }
                            p.text(pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, label, if on { lk.bold(1.0) } else { lk.font(1.0) }, lk.fg);
                            if rr.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                chosen = Some(value.clone());
                            }
                        }
                        if fams.is_none() {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(RichText::new(tr("Buscando las tipografías instaladas…")).color(lk.muted));
                            });
                        } else if shown.is_empty() {
                            ui.label(RichText::new(tr("Ninguna tipografía se llama así")).color(lk.muted));
                        }
                    });
                });
            });
        if chosen.is_some() || closes(&ctx, area.response.rect, button) {
            self.font_pick = None;
        }
        if let Some(v) = chosen {
            if is_ui {
                self.s.ui_font = v;
            } else {
                self.s.mono_font = v;
            }
        }
    }

    /// La página entera, por secciones (la columna de la izquierda las elige).
    pub(crate) fn appearance_page(&mut self, ui: &mut Ui, rows: &mut Rows, acts: &mut Vec<Action>) {
        let themed = crate::themes::find(&self.themes, &self.s.theme).is_some();
        match self.settings_sub {
            0 => {
                rows.row(ui, "Tema", |ui, lk| self.theme_combo(ui, lk));
                if !themed && !self.desktop_appearance() {
                    rows.row(ui, "Claro u oscuro", |ui, lk| {
                        widgets::choice(ui, lk, &mut self.s.theme_mode, &[(0, tr("Como el sistema")), (1, tr("Oscuro")), (2, tr("Claro"))]);
                    });
                }
                rows.row(ui, "Color de acento", |ui, lk| {
                    let hint = if themed { tr("#rrggbb o vacío = el del tema") } else { tr("#rrggbb o vacío = el del sistema") };
                    let r = widgets::field(ui, lk, egui::Id::unique("luna-acento"), &mut self.accent_edit, &hint, 260.0);
                    if r.changed() {
                        let t = self.accent_edit.trim();
                        if t.is_empty() || (t.len() == 7 && t.starts_with('#') && u32::from_str_radix(&t[1..], 16).is_ok()) {
                            self.s.accent = t.to_string();
                        }
                    }
                    let (sw, _) = ui.allocate_exact_size(vec2(lk.bh(), lk.bh()), Sense::hover());
                    ui.painter().rect_filled(sw.shrink(6.0), 4.0, lk.accent);
                });
                rows.row(ui, "Temas propios", |ui, lk| {
                    if widgets::link(ui, lk, &tr("Abrir la carpeta de temas"))
                        .on_hover_text(tr("Una carpeta por tema, con su colors.toml (el formato de Omarchy) o su alacritty.toml. También se leen los de ~\\.config\\omarchy\\themes."))
                        .clicked()
                    {
                        let dir = self.cfg_dir.join("themes");
                        let _ = std::fs::create_dir_all(&dir);
                        acts.push(Action::GoNewTab(Location::Dir(dir)));
                    }
                });
            }
            1 => {
                rows.row(ui, "Tipografía de la interfaz", |ui, lk| self.font_button(ui, lk, true));
                rows.row(ui, "Tipografía monoespaciada", |ui, lk| self.font_button(ui, lk, false));
                rows.row(ui, "Tamaño de letra de la interfaz", |ui, lk| {
                    let v = format!("{} pt", self.s.ui_font_size);
                    if let Some(d) = widgets::stepper(ui, lk, &v, self.s.ui_font_size == DEFAULT_UI_FONT) {
                        self.s.ui_font_size = if d == 0 { DEFAULT_UI_FONT } else { (self.s.ui_font_size + d as f64).clamp(10.0, 24.0) };
                    }
                });
                rows.row(ui, "Tamaño de letra monoespaciada", |ui, lk| {
                    let v = format!("{} pt", self.s.mono_font_size);
                    if let Some(d) = widgets::stepper(ui, lk, &v, self.s.mono_font_size == DEFAULT_MONO_FONT) {
                        self.s.mono_font_size = if d == 0 { DEFAULT_MONO_FONT } else { (self.s.mono_font_size + d as f64).clamp(8.0, 40.0) };
                    }
                });
                rows.row(ui, "Letra de las vistas", |ui, lk| {
                    let mut same = self.s.view_font_pt == 0.0;
                    if widgets::checkbox(ui, lk, &mut same, &tr("Como la de la interfaz")).changed() {
                        // Al soltarla, empieza en el tamaño de la interfaz (en puntos tipográficos).
                        self.s.view_font_pt = if same { 0.0 } else { ((self.s.ui_font_size * 0.75) * 2.0).round() / 2.0 };
                    }
                    if !same {
                        ui.add_space(16.0);
                        let v = format!("{} pt", self.s.view_font_pt);
                        if let Some(d) = widgets::stepper(ui, lk, &v, false) {
                            self.s.view_font_pt = if d == 0 { 0.0 } else { (self.s.view_font_pt + 0.5 * d as f64).clamp(6.0, 24.0) };
                        }
                    }
                });
                rows.row(ui, "Idioma", |ui, lk| {
                    let mut opts = vec![(String::new(), tr("Como el sistema"))];
                    opts.extend(luna_core::i18n::available().into_iter().map(|(code, name)| (code.to_string(), name.to_string())));
                    widgets::choice(ui, lk, &mut self.s.language, &opts);
                });
                rows.note(ui, "El idioma se aplica al volver a abrir Luna.");
            }
            3 => self.header_page(ui, rows),
            _ => {
                rows.row(ui, "Redondez de las esquinas", |ui, lk| {
                    let v = format!("{} px", self.s.corner_radius);
                    if let Some(d) = widgets::stepper(ui, lk, &v, self.s.corner_radius == DEFAULT_RADIUS) {
                        self.s.corner_radius = if d == 0 { DEFAULT_RADIUS } else { (self.s.corner_radius + d as i64).clamp(0, 16) };
                    }
                });
                rows.row(ui, "Posición de los botones", |ui, lk| {
                    use luna_core::settings::WindowButtonPosition::{Hidden, Left, Right, Theme};
                    let options = [(Theme, tr("Como el tema")), (Left, tr("Izquierda")), (Right, tr("Derecha")), (Hidden, tr("Ocultos"))];
                    ui.horizontal_wrapped(|ui| widgets::choice(ui, lk, &mut self.s.window_button_position, &options));
                });
                rows.row(ui, "Botones de la ventana", |ui, lk| self.winbtn_combo(ui, lk));
                rows.row(ui, "Iconos de los archivos", |ui, lk| {
                    let mut icons = self.s.icons();
                    let mut all = vec![(FileIcons::Cid, tr("Los de Cid")), (FileIcons::Windows, tr("Los de Windows")), (FileIcons::Lines, tr("Tarjetas"))];
                    if !cfg!(windows) {
                        // Sin los de Windows, los que se ven son los de Cid.
                        all.remove(1);
                        icons = if icons == FileIcons::Windows { FileIcons::Cid } else { icons };
                    }
                    if widgets::choice(ui, lk, &mut icons, &all) {
                        self.s.set_icons(icons);
                    }
                });
                rows.note(ui, "Los programas y los accesos directos llevan siempre el suyo. Las tarjetas son para la vista de iconos: enseñan las primeras líneas de los textos, el tamaño y la fecha.");
            }
        }
    }
}
