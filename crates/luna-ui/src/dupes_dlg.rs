//! Buscar duplicados (DUP): los archivos iguales de una carpeta, por grupos, con las copias
//! que sobran ya marcadas. Puede tardar: se deja en la barra de estado y se sigue con otra cosa.

use crate::app::{Action, Dialog, LunaApp};
use crate::widgets::{self, line, Button, Flow, Look};
use egui::{pos2, vec2, Id, Key, Modifiers, Rect, Sense, Stroke, Ui};
use luna_core::i18n::{tr, trf};
use luna_core::ops::{JobKind, JobSpec};
use luna_tools::dupes::{group_title, Search};
use std::path::PathBuf;

pub struct DupesWin {
    pub search: Search,
    /// La fila elegida, para moverse con las flechas.
    sel: Option<usize>,
    reveal: bool,
}

impl LunaApp {
    pub fn open_dupes(&mut self, roots: Vec<PathBuf>) {
        let search = Search::new(roots, self.s.show_hidden, self.waker.clone());
        self.open_dialog(Dialog::Dupes(Box::new(DupesWin { search, sel: None, reveal: false })));
    }

    /// Pinta la ventana; devuelve si sigue abierta.
    pub fn dupes_dialog(&mut self, ctx: &egui::Context, w: &mut DupesWin, acts: &mut Vec<Action>) -> bool {
        w.search.receive();
        let lk = self.look();
        let (mut hit, mut show, mut park) = (None, None, false);
        let shown = widgets::modal_fixed(ctx, "duplicados", &lk, vec2(960.0, 640.0) * lk.k(), &w.search.title(), |ui, r| {
            park = widgets::park_button(ui, &lk, r);
            let m = w.search.totals();
            let trash = if m.files > 0 { trf("Mover %1 a la papelera (%2)", &[&m.files.to_string(), &luna_tools::size_text(m.bytes)]) } else { tr("Mover a la papelera") };
            let (most, none, close) = (tr("Marcar todos menos el más antiguo"), tr("No marcar ninguno"), tr("Cerrar"));
            let why = tr("Deja al menos una copia de cada grupo sin marcar");
            let empty = w.search.groups.is_empty();
            let list = [
                Button { label: &most, left: true, off: empty, ..Default::default() },
                Button { label: &none, left: true, off: m.files == 0, ..Default::default() },
                Button { label: &trash, primary: true, off: m.files == 0 || m.whole_group, tip: if m.whole_group { &why } else { "" }, ..Default::default() },
                Button { label: &close, ..Default::default() },
            ];
            let foot = widgets::foot_buttons(ui, &lk, r, &list);
            hit = foot.hit;
            widgets::at_least(ui, foot.above, Id::unique("duplicados-cuerpo"), if r.width() < 560.0 * lk.k() { 400.0 } else { 260.0 } * lk.k(), |ui, r| {
                let y = w.options(ui, &lk, r);
                show = w.list(ui, &lk, r.with_min_y(y));
            });
        });
        match hit {
            Some(0) => w.search.mark_all_but_oldest(),
            Some(1) => w.search.mark_none(),
            Some(2) => {
                self.run_job(JobSpec::new(JobKind::Trash, w.search.marked()));
            }
            Some(_) => return false,
            None => {}
        }
        if let Some(path) = show {
            acts.push(Action::ShowInFolder(path));
            park = true;
        }
        self.park = park;
        !park && !shown.esc
    }
}

impl DupesWin {
    /// Qué se busca, y cómo va. Devuelve dónde acaba.
    fn options(&mut self, ui: &mut Ui, lk: &Look, r: Rect) -> f32 {
        let s = &mut self.search;
        let mut flow = Flow::new(lk, r);
        let label = tr("Incluir archivos ocultos");
        let at = flow.next(widgets::checkbox_w(ui, lk, &label) + 2.0);
        widgets::checkbox_at(ui, lk, at, Id::unique("duplicados-ocultos"), &mut s.hidden, &label, false);
        // «a partir de [− 1 +] KB».
        let (from, unit) = (tr("a partir de "), "KB");
        let (from_w, num_w, unit_w) = (widgets::text_w(ui, &from, lk.font(1.0)) + 8.0, widgets::number_w(ui, lk, "1048576"), widgets::text_w(ui, unit, lk.font(1.0)));
        let cell = flow.next(from_w + num_w + 8.0 + unit_w);
        line(ui.painter(), cell.left_center(), from_w, from.trim_end(), lk.font(1.0), lk.fg);
        widgets::number(ui, lk, Rect::from_min_size(pos2(cell.left() + from_w, cell.top()), vec2(num_w, cell.height())), Id::unique("duplicados-kb"), &mut s.min_kb, 1_048_576, "");
        line(ui.painter(), pos2(cell.left() + from_w + num_w + 8.0, cell.center().y), unit_w + 1.0, unit, lk.font(1.0), lk.fg);
        // Mientras busca, el mismo botón para.
        let label = if s.searching() { tr("Parar") } else { tr("Buscar de nuevo") };
        let at = flow.last(widgets::text_w(ui, &label, lk.bold(1.0)) + 30.0);
        if widgets::fill_button_at(ui, lk, at, Id::unique("duplicados-otra-vez"), &label, false).clicked() {
            if s.searching() {
                s.stop();
                s.status = tr("Búsqueda parada.");
            } else {
                s.start();
                self.sel = None;
            }
        }
        widgets::status_line(ui, lk, r.with_min_y(flow.bottom()), s.searching(), &s.status)
    }

    /// Los grupos, desplegados. Devuelve el archivo que hay que enseñar en su carpeta.
    fn list(&mut self, ui: &mut Ui, lk: &Look, r: Rect) -> Option<PathBuf> {
        widgets::list_frame(ui, lk, r);
        let h = widgets::row_h(lk);
        let (head, body) = r.split_top_bottom_at_y(r.top() + (lk.size * 1.9).round());
        let date_w = if r.width() > 430.0 * lk.k() { (lk.size * 10.5).round() } else { 0.0 };
        let x_date = r.right() - date_w;
        widgets::heading(ui.painter(), lk, head.with_max_x(x_date), &tr("Archivo"));
        if date_w > 0.0 {
            widgets::heading(ui.painter(), lk, head.with_min_x(x_date), &tr("Modificado"));
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, lk.border));
        let n = self.search.rows.len();
        self.reveal |= widgets::list_keys(ui, &mut self.sel, n, (body.height() / h) as usize);
        self.sel = self.sel.filter(|i| *i < n);
        let file = |s: &Search, i: usize| s.rows.get(i).and_then(|(g, f)| f.map(|f| (*g, f)));
        let (mut flip, mut show) = (None, None);
        if let Some(i) = self.sel.filter(|_| !ui.ctx().text_edit_focused()) {
            if ui.input_mut(|k| k.consume_key(Modifiers::NONE, Key::Space)) {
                flip = file(&self.search, i);
            }
            if ui.input(|k| k.key_pressed(Key::Enter)) {
                show = file(&self.search, i);
            }
        }
        let reveal = std::mem::take(&mut self.reveal).then_some(self.sel).flatten();
        let mut picked = None;
        widgets::rows(ui, body, Id::unique("duplicados-lista"), n, h, reveal, |ui, i, r| {
            let resp = ui.interact(r, Id::unique(("duplicados-fila", i)), Sense::click());
            widgets::row_back(ui, lk, r, self.sel == Some(i), resp.hovered());
            let y = r.center().y;
            if resp.clicked() {
                picked = Some(i);
            }
            let Some((g, f)) = file(&self.search, i) else {
                line(ui.painter(), pos2(r.left() + 12.0, y), r.width() - 24.0, &group_title(&self.search.groups[self.search.rows[i].0]), lk.bold(1.0), lk.fg);
                return;
            };
            let row = &self.search.groups[g].files[f];
            if widgets::check_at(ui, lk, pos2(r.left() + 36.0, y), Id::unique(("duplicados-marca", i)), row.checked) {
                flip = Some((g, f));
            }
            let x = r.left() + 54.0;
            line(ui.painter(), pos2(x, y), x_date - x - 10.0, &row.rel, lk.font(1.0), lk.fg);
            if date_w > 0.0 {
                line(ui.painter(), pos2(x_date + 12.0, y), date_w - 16.0, &luna_tools::date_text(row.mtime), lk.font(0.92), lk.muted);
            }
            if resp.double_clicked() {
                show = Some((g, f));
            }
            resp.on_hover_text(row.path.to_string_lossy());
        });
        if picked.is_some() {
            self.sel = picked;
        }
        if let Some((g, f)) = flip {
            let row = &mut self.search.groups[g].files[f];
            row.checked = !row.checked;
        }
        show.map(|(g, f)| self.search.groups[g].files[f].path.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys_tests::Win;

    fn win(a: &LunaApp) -> &DupesWin {
        match &a.dialog {
            Some(Dialog::Dupes(w)) => w,
            _ => panic!("no está la ventana"),
        }
    }

    fn at(w: &mut Win, text: &str) -> egui::Pos2 {
        let seen = w.send(vec![]);
        seen.iter().rev().find(|(s, _)| s == text).unwrap_or_else(|| panic!("no se ve «{text}»: {seen:?}")).1.center()
    }

    /// Luna con unos repetidos: el más antiguo, `viejo.bin`.
    fn opened() -> Win {
        let mut w = Win::new(&["sub/", "otro.txt"]);
        let dir = w.tmp.path().join("carpeta");
        for (name, age) in [("viejo.bin", 3000), ("sub/copia.bin", 2000), ("nuevo.bin", 1000)] {
            let p = dir.join(name);
            std::fs::write(&p, vec![7u8; 5000]).unwrap();
            let t = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
        }
        w.app.apply(&w.ctx.clone(), Action::Dupes(vec![dir]));
        w.until("los repetidos", |a| !win(a).search.searching());
        w.send(vec![]);
        w
    }

    fn marks(w: &Win) -> Vec<(String, bool)> {
        win(&w.app).search.groups[0].files.iter().map(|f| (f.rel.clone(), f.checked)).collect()
    }

    #[test]
    #[cfg(windows)]
    fn marca_y_desmarca() {
        let mut w = opened();
        let all = |m: [bool; 3]| vec![("viejo.bin".to_string(), m[0]), (r"sub\copia.bin".to_string(), m[1]), ("nuevo.bin".to_string(), m[2])];
        assert_eq!(marks(&w), all([false, true, true]));
        let none = at(&mut w, "No marcar ninguno");
        w.click(none);
        assert_eq!(marks(&w), all([false; 3]));
        // Con el teclado: la primera fila es la del grupo, que no se marca.
        for _ in 0..2 {
            w.press(Key::ArrowDown, Modifiers::NONE);
        }
        w.press(Key::Space, Modifiers::NONE);
        assert_eq!(marks(&w), all([true, false, false]));
        // Con todas marcadas se perdería el archivo: el botón no hace nada.
        for _ in 0..2 {
            w.press(Key::ArrowDown, Modifiers::NONE);
            w.press(Key::Space, Modifiers::NONE);
        }
        assert!(win(&w.app).search.totals().whole_group);
        let trash = at(&mut w, &trf("Mover %1 a la papelera (%2)", &["3", &luna_tools::size_text(15000)]));
        w.click(trash);
        assert!(w.app.jobs.is_empty() && w.app.dialog.is_some());
    }

    /// Doble clic lo enseña en su carpeta, con la ventana guardada en la barra de estado.
    #[test]
    #[cfg(windows)]
    fn en_su_carpeta_y_volver() {
        let mut w = opened();
        let row = at(&mut w, r"sub\copia.bin");
        w.click(row);
        w.click(row);
        w.until("la carpeta", |a| a.pane().loc.dir().is_some_and(|d| d.ends_with("sub")) && !a.pane().loading && !a.pane().dirty);
        assert_eq!(w.chosen(), ["copia.bin"]);
        assert!(w.app.dialog.is_none() && w.app.parked.len() == 1);
        w.send(vec![]);
        let chip = crate::spots::one("guardada").center();
        w.click(chip);
        assert!(w.app.parked.is_empty() && win(&w.app).search.groups.len() == 1);
        // Guardada otra vez, la × la cierra del todo.
        w.send(vec![]);
        let park = crate::spots::one("guardar").center();
        w.click(park);
        assert!(w.app.dialog.is_none() && w.app.parked.len() == 1);
        w.send(vec![]);
        let close = crate::spots::one("guardada-cerrar").center();
        w.click(close);
        assert!(w.app.dialog.is_none() && w.app.parked.is_empty());
    }

    /// Lo que ya no está sale de la lista, también con la ventana guardada.
    #[test]
    #[cfg(windows)]
    fn lo_borrado_sale_de_la_lista() {
        let mut w = opened();
        let dir = w.tmp.path().join("carpeta");
        let park = crate::spots::one("guardar").center();
        w.click(park);
        w.app.run_job(JobSpec::new(JobKind::Delete, vec![dir.join("nuevo.bin")]));
        w.until("borrarlo", |a| a.jobs.is_empty());
        w.app.apply(&w.ctx.clone(), Action::Unpark(0));
        let left: Vec<String> = win(&w.app).search.groups[0].files.iter().map(|f| f.rel.clone()).collect();
        assert_eq!(left, ["viejo.bin", r"sub\copia.bin"]);
    }
}
