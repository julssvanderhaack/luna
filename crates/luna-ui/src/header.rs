//! La cabecera a gusto de cada cual: el menú del clic derecho sobre sus botones (WIN-31, MNU-70)
//! y, en Ajustes → Apariencia → Barra superior, el estilo, el tamaño y el orden (SET-14, SET-15).
//! Pintarla es cosa de `topbar`.

use crate::app::{Action, LunaApp};
use crate::lineicons::{self, Icon};
use crate::menus;
use crate::settings_dlg::Rows;
use crate::theme::{alpha, mix};
use crate::widgets::{self, line, Look};
use egui::{pos2, vec2, Align2, Context, CursorIcon, Id, Key, PointerButton, Rect, Sense, Stroke, Ui};
use luna_core::i18n::tr;
use luna_core::settings::{normalize_layout, DEFAULT_LAYOUT};

/// Los botones que se pueden esconder; la ruta y el menú están siempre (WIN-21).
pub const BUTTONS: [&str; 4] = ["back", "forward", "up", "search"];

/// Cómo se llama cada cosa de la cabecera.
fn name(item: &str) -> String {
    match bare(item) {
        "back" => tr("Atrás"),
        "forward" => tr("Adelante"),
        "up" => tr("Carpeta superior"),
        "search" => tr("Buscar"),
        "path" => tr("Barra de ruta"),
        "menu" => tr("Luna (menú)"),
        _ => tr("────  nuevo grupo  ────"),
    }
}

/// Sin el guion de las escondidas.
fn bare(item: &str) -> &str {
    item.strip_prefix('-').unwrap_or(item)
}

fn styles() -> [(i64, String); 3] {
    [(0, tr("Solo iconos")), (1, tr("Iconos y texto")), (2, tr("Iconos juntos"))]
}

fn sizes() -> [(i64, String); 3] {
    [(0, tr("Pequeños")), (1, tr("Medianos")), (2, tr("Grandes"))]
}

/// Esconde un botón, que conserva su sitio, o lo vuelve a enseñar.
fn toggle(layout: &[String], item: &str) -> Vec<String> {
    layout
        .iter()
        .map(|i| match i.strip_prefix('-') {
            _ if bare(i) != item => i.clone(),
            Some(shown) => shown.to_string(),
            None => format!("-{item}"),
        })
        .collect()
}

/// Lleva lo que hay en `from` al hueco `gap` (el 0 es el de antes de la primera fila). Dice también
/// en qué fila queda.
fn moved(layout: &[String], from: usize, gap: usize) -> (Vec<String>, usize) {
    let mut out = layout.to_vec();
    let item = out.remove(from);
    let to = if gap > from { gap - 1 } else { gap }.min(out.len());
    out.insert(to, item);
    (out, to)
}

/// Deja la lista como tiene que ser (SET-06) y dice dónde ha quedado lo que iba en `row`.
fn settled(layout: Vec<String>, row: usize) -> (Vec<String>, usize) {
    let out = normalize_layout(&layout);
    let item = layout.get(row).map_or("|", |i| bare(i));
    let at = out.iter().position(|i| item != "|" && bare(i) == item).unwrap_or(row);
    let last = out.len() - 1;
    (out, at.min(last))
}

/// Lo que se está haciendo en el editor del orden.
#[derive(Default)]
pub struct Editor {
    /// La fila elegida.
    row: usize,
    /// La que se arrastra, y el hueco al que iría.
    drag: Option<(usize, usize)>,
}

impl Editor {
    /// Mientras se arrastra, Esc lo deja como estaba y no cierra Ajustes.
    pub fn busy(&self) -> bool {
        self.drag.is_some()
    }
}

impl LunaApp {
    /// El menú de la cabecera, si está abierto (MNU-70).
    pub fn header_menu(&mut self, ctx: &Context, acts: &mut Vec<Action>) {
        let Some((at, shown)) = self.header_menu else { return };
        let (lk, before) = (self.look(), self.s.clone());
        let s = &mut self.s;
        let open = menus::at(&lk, ctx, Id::unique("menú de la cabecera"), at, !shown, |m| {
            m.title(tr("Estilo de la barra"));
            for (i, label) in styles() {
                if m.pick(s.toolbar_style == i, label, "") {
                    s.toolbar_style = i;
                }
            }
            m.title(tr("Tamaño de los iconos"));
            for (i, label) in sizes() {
                if m.pick(s.toolbar_icon_size == i, label, "") {
                    s.toolbar_icon_size = i;
                }
            }
            m.title(tr("Botones"));
            for item in BUTTONS {
                if m.check(s.toolbar_layout.iter().any(|i| i == item), name(item), "") {
                    s.toolbar_layout = toggle(&s.toolbar_layout, item);
                }
            }
            m.sep();
            if m.item(tr("Ordenar y agrupar botones…"), "") {
                acts.push(Action::HeaderSettings);
            }
        });
        self.header_menu = open.then_some((at, true));
        if self.s != before {
            self.touch_settings();
        }
    }

    /// Ajustes → Apariencia → Barra superior (SET-14).
    pub(crate) fn header_page(&mut self, ui: &mut Ui, rows: &mut Rows) {
        rows.row(ui, "Estilo de la barra", |ui, lk| widgets::choice(ui, lk, &mut self.s.toolbar_style, &styles()));
        rows.row(ui, "Tamaño de los iconos", |ui, lk| widgets::choice(ui, lk, &mut self.s.toolbar_icon_size, &sizes()));
        rows.row(ui, "Botón de Luna", |ui, lk| {
            use luna_core::settings::LunaLabel::{Automatic, Both, Icon, Text};
            let options = [
                (Automatic, tr("Automático")),
                (Icon, tr("Solo icono")),
                (Text, tr("Solo texto")),
                (Both, tr("Icono y texto")),
            ];
            ui.horizontal_wrapped(|ui| widgets::choice(ui, lk, &mut self.s.toolbar_luna_label, &options));
        });
        rows.row(ui, "Orden de los botones", |ui, lk| {
            ui.vertical(|ui| self.header_editor(ui, lk));
        });
        rows.note(ui, "De arriba abajo = de izquierda a derecha. Arrastra para mover, marca para mostrar y usa las separaciones para formar grupos (con el estilo «Iconos juntos» cada grupo va unido). Clic derecho sobre la barra para cambios rápidos.");
    }

    /// La lista de lo que hay en la cabecera, que se ordena arrastrando (SET-15).
    fn header_editor(&mut self, ui: &mut Ui, lk: &Look) {
        let list = self.s.toolbar_layout.clone();
        let n = list.len();
        let edit = &mut self.header_edit;
        edit.row = edit.row.min(n - 1);
        // Lo nuevo, y la fila que hay que seguir.
        let mut next: Option<(Vec<String>, usize)> = None;

        let (w, h) = ((330.0 * lk.k()).min(ui.available_width()), widgets::row_h(lk) + 2.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, n as f32 * h), Sense::hover());
        crate::spots::mark("orden", r);
        let scope = Id::unique("orden de la cabecera");
        for (i, item) in list.iter().enumerate() {
            let row = Rect::from_min_size(pos2(r.left(), r.top() + i as f32 * h), vec2(w, h));
            let (split, fixed) = (item == "|", matches!(item.as_str(), "path" | "menu"));
            let mut resp = ui.interact(row, scope.with(("fila", i)), Sense::click_and_drag()).on_hover_and_drag_cursor(CursorIcon::Grab);
            if resp.clicked() || resp.drag_started_by(PointerButton::Primary) {
                edit.row = i;
            }
            if resp.drag_started_by(PointerButton::Primary) {
                edit.drag = Some((i, i));
            }
            let held = edit.drag.is_some_and(|d| d.0 == i);
            widgets::row_back(ui, lk, row, edit.row == i, resp.hovered() && edit.drag.is_none());
            let y = row.center().y;
            let ink = |on: bool| if held { mix(lk.surface, lk.fg, 0.35) } else if on { lk.fg } else { lk.muted };
            let x = row.left() + 12.0 + lk.size * 1.15;
            if split {
                ui.painter().text(row.center(), Align2::CENTER_CENTER, name(item), lk.font(0.92), ink(false));
                resp = resp.on_hover_text(tr("Lo que hay debajo va en otro grupo"));
            } else {
                let at = pos2(row.left() + 12.0 + lk.size * 0.6, y);
                let on = !item.starts_with('-');
                if fixed {
                    lineicons::draw(ui.painter(), at, lk.size * 0.8, Icon::Check, lk.muted);
                    resp = resp.on_hover_text(tr("Siempre visible; se puede mover"));
                } else if widgets::check_at(ui, lk, at, scope.with(("casilla", i)), on) {
                    next = Some((toggle(&list, bare(item)), i));
                }
                line(ui.painter(), pos2(x + 10.0, y), row.right() - x - 18.0, &name(item), lk.font(1.0), ink(on));
            }
            drop(resp);
        }
        widgets::list_frame(ui, lk, r);

        // Arrastrando: una raya enseña dónde caería, y al soltar se queda ahí.
        if let Some((from, gap)) = &mut edit.drag {
            let (at, down, esc) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down(), i.key_pressed(Key::Escape)));
            if let Some(at) = at {
                *gap = ((at.y - r.top()) / h).round().clamp(0.0, n as f32) as usize;
            }
            let (from, gap) = (*from, *gap);
            if esc || !down {
                edit.drag = None;
                if !esc && from < n && gap != from && gap != from + 1 {
                    next = Some(moved(&list, from, gap));
                }
            } else {
                let y = r.top() + gap as f32 * h;
                ui.painter().hline(r.x_range(), y, Stroke::new(2.0, lk.accent));
                ui.painter().rect_filled(r, lk.radius, alpha(lk.accent, 10));
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
        }

        ui.add_space(8.0);
        let row = edit.row;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let button = |ui: &mut Ui, label: String, on: bool| widgets::outline_button_if(ui, lk, &label, false, on).clicked();
            if button(ui, tr("Subir"), row > 0) {
                next = Some(moved(&list, row, row.saturating_sub(1)));
            }
            if button(ui, tr("Bajar"), row + 1 < n) {
                next = Some(moved(&list, row, row + 2));
            }
            if button(ui, tr("Separar grupo"), true) {
                let mut l = list.clone();
                l.insert(row + 1, "|".into());
                next = Some((l, row + 1));
            }
            if button(ui, tr("Quitar separación"), list[row] == "|") {
                let mut l = list.clone();
                l.remove(row);
                next = Some((l, row));
            }
            if button(ui, tr("Restablecer"), list != DEFAULT_LAYOUT) {
                next = Some((DEFAULT_LAYOUT.map(String::from).to_vec(), 0));
            }
        });
        if let Some((layout, row)) = next {
            (self.s.toolbar_layout, self.header_edit.row) = settled(layout, row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Dialog;
    use crate::keys_tests::Win;
    use crate::spots;
    use egui::{Event, Modifiers, Pos2};

    const NO: Modifiers = Modifiers::NONE;

    fn list(text: &str) -> Vec<String> {
        text.split(' ').map(String::from).collect()
    }

    #[test]
    fn mover_y_esconder() {
        let l = list("menu | back -up path");
        assert_eq!(toggle(&l, "back"), list("menu | -back -up path"));
        assert_eq!(toggle(&l, "up"), list("menu | back up path"));
        assert_eq!(toggle(&toggle(&l, "up"), "up"), l);
        // El hueco de antes y el de después de una fila la dejan donde está.
        assert_eq!(moved(&l, 2, 2), (l.clone(), 2));
        assert_eq!(moved(&l, 2, 3), (l.clone(), 2));
        assert_eq!(moved(&l, 2, 0), (list("back menu | -up path"), 0));
        assert_eq!(moved(&l, 0, 5), (list("| back -up path menu"), 4));
        // Al quedar como tiene que ser, se sigue a lo que se movía.
        assert_eq!(settled(list("| back forward -up path search menu"), 1), (list("back forward -up path search menu"), 0));
        assert_eq!(settled(list("menu back forward up path search |"), 6), (list("menu back forward up path search"), 5));
    }

    /// Abre el menú con el clic derecho en esa pieza.
    fn ask(w: &mut Win, on: &str) {
        w.send(vec![]);
        w.click_with(spots::one(on).center(), PointerButton::Secondary);
        w.send(vec![]);
    }

    fn layout(w: &Win) -> String {
        w.app.s.toolbar_layout.join(" ")
    }

    /// MNU-70, WIN-31: qué tiene, qué hace cada fila y sobre qué se abre.
    #[test]
    fn el_menu_de_la_cabecera() {
        let mut w = Win::new(&["a.txt"]);
        w.size = vec2(1100.0, 900.0);
        ask(&mut w, "botón-buscar");
        for text in ["Estilo de la barra", "Solo iconos", "Tamaño de los iconos", "Medianos", "Botones", "Carpeta superior", "Ordenar y agrupar botones…"] {
            assert!(w.sees(text), "falta «{text}»");
        }
        w.pick("Iconos juntos");
        assert_eq!(w.app.s.toolbar_style, 2);
        assert!(!w.sees("Estilo de la barra") && w.app.header_menu.is_none(), "elegir lo cierra");
        // También en el logo y en lo que queda libre de la barra.
        ask(&mut w, "logo");
        w.pick("Grandes");
        assert_eq!(w.app.s.toolbar_icon_size, 2);
        let bar = spots::one("cabecera");
        w.click_with(pos2(bar.center().x, bar.top() + 2.0), PointerButton::Secondary);
        assert!(w.sees("Botones"));
        w.press(Key::Escape, NO);
        assert!(!w.sees("Botones"));
        // Un botón escondido conserva su sitio, y vuelve a él.
        ask(&mut w, "botón-subir");
        w.pick("Adelante");
        assert_eq!(layout(&w), "menu | back -forward up | path | search");
        w.send(vec![]);
        assert!(spots::all("botón-adelante").is_empty());
        ask(&mut w, "botón-subir");
        w.pick("Adelante");
        assert_eq!(layout(&w), "menu | back forward up | path | search");
        // En la ruta, el suyo.
        ask(&mut w, "ruta");
        assert!(!w.sees("Estilo de la barra"));
        w.press(Key::Escape, NO);
        // Y desde el menú de Luna, donde está el ratón.
        w.click(spots::one("logo").center());
        w.pick("Barra superior…");
        w.send(vec![]);
        assert!(w.sees("Estilo de la barra"));
        w.pick("Ordenar y agrupar botones…");
        w.send(vec![]);
        assert!(matches!(w.app.dialog, Some(Dialog::Settings)) && w.sees("Orden de los botones"));
        // Queda guardado.
        let ini = w.tmp.path().join("cfg").join("luna.conf");
        w.until("los ajustes guardados", |_| std::fs::read_to_string(&ini).is_ok_and(|s| s.contains("iconSize=2") && s.contains("style=2")));
    }

    /// WIN-24: los tres estilos, y lo que pasa cuando no hay sitio.
    #[test]
    fn los_estilos() {
        let mut w = Win::new(&["a.txt"]);
        let place = |w: &mut Win, style: i64, size: i64| {
            (w.app.s.toolbar_style, w.app.s.toolbar_icon_size) = (style, size);
            w.send(vec![]);
            w.send(vec![]);
            ["botón-atrás", "botón-adelante", "botón-subir"].map(spots::one)
        };
        let plain = place(&mut w, 0, 1);
        assert!(plain[1].left() - plain[0].right() > 1.0 && !w.sees("Subir"));
        let texts = place(&mut w, 1, 1);
        assert!(texts[0].width() > plain[0].width() + 20.0 && ["Atrás", "Adelante", "Subir", "Buscar"].iter().all(|t| w.sees(t)));
        // Juntos, pegados unos a otros.
        let joined = place(&mut w, 2, 1);
        assert!((joined[1].left() - joined[0].right()).abs() < 0.01 && (joined[2].left() - joined[1].right()).abs() < 0.01);
        // Cada tamaño, mayor que el anterior; y la barra crece con los grandes.
        let [small, large] = [0, 2].map(|size| place(&mut w, 0, size)[0]);
        assert!(small.width() < plain[0].width() && plain[0].width() < large.width() && large.height() > plain[0].height());
        // Sin sitio, se van los textos antes que ningún botón.
        w.size = vec2(700.0, 500.0);
        place(&mut w, 1, 1);
        assert!(!w.sees("Adelante") && !spots::all("botón-buscar").is_empty());
        for (style, size, width) in [(0, 2, 480.0), (1, 2, 480.0), (2, 2, 480.0), (1, 0, 900.0), (2, 0, 560.0)] {
            w.size = vec2(width, 400.0);
            (w.app.s.toolbar_style, w.app.s.toolbar_icon_size) = (style, size);
            w.send(vec![]);
            w.send(vec![]);
            let (bar, path) = (spots::one("cabecera"), spots::one("ruta"));
            let at = format!("estilo {style}, tamaño {size}, {width}");
            assert!(path.width() >= 60.0 && bar.contains_rect(path), "{at}: {path:?}");
            let mut all = vec![path, spots::one("logo"), spots::one("ventana-minimizar")];
            all.extend(["botón-atrás", "botón-adelante", "botón-subir", "botón-buscar"].iter().flat_map(|b| spots::all(b)));
            for (i, a) in all.iter().enumerate() {
                assert!(all[i + 1..].iter().all(|b| a.intersect(*b).width() <= 0.5), "{at}: {all:?}");
            }
        }
    }

    /// Ajustes abiertos por el editor.
    fn editor() -> Win {
        let mut w = Win::new(&["a.txt"]);
        w.size = vec2(1100.0, 900.0);
        w.app.apply(&w.ctx.clone(), Action::HeaderSettings);
        w.send(vec![]);
        w.send(vec![]);
        w
    }

    /// El centro de la fila `i`, por donde está el nombre.
    fn row(w: &Win, i: usize) -> Pos2 {
        let (r, n) = (spots::one("orden"), w.app.s.toolbar_layout.len() as f32);
        pos2(r.left() + r.width() * 0.6, r.top() + (i as f32 + 0.5) * r.height() / n)
    }

    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NO }
    }

    /// SET-15: una fila se lleva a su sitio con el ratón.
    #[test]
    fn se_ordena_arrastrando() {
        let mut w = editor();
        assert_eq!(layout(&w), "menu | back forward up | path | search");
        // «Buscar», la última, delante de «Atrás».
        let (from, to) = (row(&w, 8), row(&w, 2) - vec2(0.0, 8.0));
        for events in [vec![Event::PointerMoved(from)], vec![press(from, true)], vec![Event::PointerMoved(from - vec2(0.0, 12.0))], vec![Event::PointerMoved(to)], vec![]] {
            w.send(events);
        }
        assert!(w.app.header_edit.busy());
        // Soltar vale aunque el ratón ya no se sepa dónde está.
        w.send(vec![press(to, false)]);
        w.send(vec![]);
        assert_eq!(layout(&w), "menu | search back forward up | path");
        assert_eq!(w.app.header_edit.row, 2);
        // Esc lo deja como estaba, y Ajustes sigue abierto.
        let (from, to) = (row(&w, 2), row(&w, 5));
        for events in [vec![Event::PointerMoved(from)], vec![press(from, true)], vec![Event::PointerMoved(to)], vec![]] {
            w.send(events);
        }
        w.press(Key::Escape, NO);
        w.send(vec![press(to, false)]);
        assert_eq!(layout(&w), "menu | search back forward up | path");
        assert!(w.app.dialog.is_some() && !w.app.header_edit.busy());
        w.press(Key::Escape, NO);
        assert!(w.app.dialog.is_none());
    }

    /// Y con los botones de debajo.
    #[test]
    fn se_ordena_con_los_botones() {
        let mut w = editor();
        let at = row(&w, 4);
        w.click(at);
        assert_eq!(w.app.header_edit.row, 4);
        w.pick("Subir");
        assert_eq!((layout(&w).as_str(), w.app.header_edit.row), ("menu | back up forward | path | search", 3));
        w.pick("Separar grupo");
        assert_eq!((layout(&w).as_str(), w.app.header_edit.row), ("menu | back up | forward | path | search", 4));
        w.pick("Quitar separación");
        assert_eq!(layout(&w), "menu | back up forward | path | search");
        w.pick("Bajar");
        w.pick("Bajar");
        // Lo que sobra se va solo: dos separaciones seguidas son una.
        assert_eq!(layout(&w), "menu | back up | path forward | search");
        // La casilla lo esconde sin moverlo.
        let r = spots::one("orden");
        let up = row(&w, 3);
        w.click(pos2(r.left() + 20.0, up.y));
        assert_eq!(layout(&w), "menu | back -up | path forward | search");
        w.pick("Restablecer");
        assert_eq!(layout(&w), DEFAULT_LAYOUT.join(" "));
    }
}
