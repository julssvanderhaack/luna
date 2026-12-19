//! Renombrar en lote (REN): arriba la regla y, debajo, cómo queda cada nombre a la vez que se
//! escribe.

use crate::app::{Dialog, LunaApp};
use crate::widgets::{self, line, Button, Flow, Look};
use egui::{pos2, vec2, Id, Key, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use luna_core::i18n::{tr, trf};
use luna_core::ops::{JobKind, JobSpec};
use luna_tools::rename::{Batch, CaseMode, Mode, Order};
use std::path::PathBuf;

pub struct BatchWin {
    pub batch: Batch,
    /// El foco va al primer campo: recién abierta, o al cambiar de modo.
    focus: bool,
}

/// Las filas «etiqueta: campo», con las etiquetas en su columna.
struct Form<'a> {
    lk: &'a Look,
    r: Rect,
    label_w: f32,
    y: f32,
}

impl Form<'_> {
    /// Una fila: pinta su etiqueta y da el sitio del campo.
    fn row(&mut self, ui: &Ui, label: &str) -> Rect {
        let h = self.lk.bh();
        line(ui.painter(), pos2(self.r.left(), self.y + h * 0.5), self.label_w - 8.0, label, self.lk.font(1.0), self.lk.fg);
        let out = Rect::from_min_max(pos2(self.r.left() + self.label_w, self.y), pos2(self.r.right(), self.y + h));
        self.y += h + 8.0;
        out
    }
}

impl LunaApp {
    /// F2 con varias cosas seleccionadas.
    pub fn open_batch(&mut self, paths: Vec<PathBuf>) {
        let batch = Batch::new(paths, self.waker.clone());
        self.open_dialog(Dialog::Batch(Box::new(BatchWin { batch, focus: true })));
    }

    /// Pinta la ventana; devuelve si sigue abierta.
    pub fn batch_dialog(&mut self, ctx: &egui::Context, w: &mut BatchWin) -> bool {
        w.batch.update();
        let lk = self.look();
        let title = trf("Renombrar %1 elementos", &[&w.batch.len().to_string()]);
        let mut hit = None;
        let shown = widgets::modal_fixed(ctx, "renombrar-lote", &lk, vec2(780.0, 640.0) * lk.k(), &title, |ui, r| {
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let can = w.batch.can();
            let bad = w.batch.bad > 0;
            let (ok, cancel) = (tr("Renombrar"), tr("Cancelar"));
            let why = tr("Hay nombres que no se pueden usar (en rojo)");
            let list = [Button { label: &ok, primary: true, off: !can, tip: if bad { &why } else { "" }, ..Default::default() }, Button { label: &cancel, ..Default::default() }];
            let foot = widgets::foot_buttons(ui, &lk, r, &list);
            hit = foot.hit.or((enter && can).then_some(0));
            if bad {
                line(ui.painter(), foot.free.left_center(), foot.free.width() - 12.0, &why, lk.font(1.0), lk.pal.red);
            }
            widgets::at_least(ui, foot.above, Id::unique("lote-cuerpo"), if r.width() < 560.0 * lk.k() { 470.0 } else { 380.0 } * lk.k(), |ui, r| {
                let y = w.form(ui, &lk, r);
                w.preview(ui, &lk, r.with_min_y(y + 4.0));
            });
        });
        // Lo que se acaba de escribir se ve ya en el fotograma siguiente.
        if w.batch.stale() {
            ctx.request_repaint();
        }
        match hit {
            Some(0) => {
                let (from, to): (Vec<PathBuf>, Vec<PathBuf>) = w.batch.pairs().into_iter().unzip();
                self.run_job(JobSpec::new(JobKind::Rename(to), from));
                false
            }
            Some(_) => false,
            None => !shown.esc,
        }
    }
}

impl BatchWin {
    /// La regla. Devuelve dónde acaba.
    fn form(&mut self, ui: &mut Ui, lk: &Look, r: Rect) -> f32 {
        let rule = &mut self.batch.rule;
        let labels = match rule.mode {
            Mode::Replace => vec![tr("Buscar:"), tr("Reemplazar por:")],
            Mode::Template => vec![tr("Plantilla:"), tr("Empezar en:"), tr("Numerar por:")],
            Mode::Add => vec![tr("Al principio:"), tr("Al final:")],
            Mode::Case => vec![tr("Poner:")],
        };
        let change = tr("Cambiar:");
        let label_w = labels.iter().chain([&change]).map(|l| widgets::text_w(ui, l, lk.font(1.0))).fold(0.0, f32::max) + 16.0;
        let mut form = Form { lk, r, label_w: label_w.min(r.width() * 0.4), y: r.top() };
        let combo_w = |r: Rect| r.with_max_x((r.left() + 270.0 * lk.k()).min(r.right()));

        let at = combo_w(form.row(ui, &change));
        let modes = [tr("Buscar y reemplazar"), tr("Plantilla y numeración"), tr("Añadir texto"), tr("Mayúsculas y minúsculas")];
        if let Some(i) = widgets::combo(ui, lk, at, Id::unique("lote-modo"), &modes, rule.mode as usize) {
            rule.mode = [Mode::Replace, Mode::Template, Mode::Add, Mode::Case][i];
            self.focus = true;
            return form.y;
        }
        let focus = std::mem::take(&mut self.focus);
        let field = |ui: &mut Ui, at: Rect, id: &'static str, text: &mut String, first: bool| {
            let resp = widgets::field_at(ui, lk, at, Id::unique(id), text, "");
            // Intro no se lleva el foco cuando aún no hay nada que aceptar.
            if (first && focus) || (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                resp.request_focus();
            }
            resp
        };
        match rule.mode {
            Mode::Replace => {
                let at = form.row(ui, &labels[0]);
                let resp = field(ui, at, "lote-buscar", &mut rule.find, true);
                if let Some(e) = &self.batch.regex_error {
                    ui.painter().rect_stroke(at, lk.rad(at.height()), Stroke::new(1.5, lk.pal.red), StrokeKind::Inside);
                    resp.on_hover_text(e);
                }
                let at = form.row(ui, &labels[1]);
                field(ui, at, "lote-reemplazo", &mut rule.replace, false);
                let mut flow = Flow::new(lk, form.r.with_min_x(form.r.left() + form.label_w).with_min_y(form.y));
                for (id, value, label) in [("lote-regex", &mut rule.regex, tr("Expresión regular (\\1… en el reemplazo)")), ("lote-mayúsculas", &mut rule.case_sensitive, tr("Distinguir mayúsculas"))] {
                    let at = flow.next(widgets::checkbox_w(ui, lk, &label) + 2.0);
                    widgets::checkbox_at(ui, lk, at, Id::unique(id), value, &label, false);
                }
                form.y = flow.bottom();
            }
            Mode::Template => {
                let at = form.row(ui, &labels[0]);
                field(ui, at, "lote-plantilla", &mut rule.pattern, true);
                let help = tr("{nombre}: el nombre actual · {n}: el número · {fecha}: la fecha de modificación (AAAA-MM-DD)");
                let g = ui.painter().layout(help, lk.font(0.92), lk.muted, at.width());
                let h = g.size().y;
                ui.painter().galley(pos2(at.left(), form.y - 3.0), g, lk.muted);
                form.y += h + 5.0;
                // Empezar y cifras, en la misma fila si caben.
                let at = form.row(ui, &labels[1]);
                let mut flow = Flow::new(lk, at);
                let auto = tr("Los necesarios");
                let start = flow.next(widgets::number_w(ui, lk, "999999"));
                widgets::number(ui, lk, start, Id::unique("lote-inicio"), &mut rule.start, 999_999, "");
                let digits = tr("Cifras:");
                let name_w = widgets::text_w(ui, &digits, lk.font(1.0)) + 12.0;
                let cell = flow.next(name_w + widgets::number_w(ui, lk, &auto));
                line(ui.painter(), cell.left_center(), name_w, &digits, lk.font(1.0), lk.fg);
                widgets::number(ui, lk, cell.with_min_x(cell.left() + name_w), Id::unique("lote-cifras"), &mut rule.digits, 9, &auto);
                form.y = flow.bottom();
                let at = combo_w(form.row(ui, &labels[2]));
                let orders = [tr("Nombre"), tr("Fecha de modificación")];
                if let Some(i) = widgets::combo(ui, lk, at, Id::unique("lote-orden"), &orders, rule.order as usize) {
                    rule.order = [Order::Name, Order::Date][i];
                }
            }
            Mode::Add => {
                let at = form.row(ui, &labels[0]);
                field(ui, at, "lote-delante", &mut rule.prefix, true);
                let at = form.row(ui, &labels[1]);
                field(ui, at, "lote-detrás", &mut rule.suffix, false);
            }
            Mode::Case => {
                let at = combo_w(form.row(ui, &labels[0]));
                let cases = [tr("todo en minúsculas"), tr("TODO EN MAYÚSCULAS"), tr("Cada Palabra Con Mayúscula"), tr("Como una frase")];
                if let Some(i) = widgets::combo(ui, lk, at, Id::unique("lote-caso"), &cases, rule.case_mode as usize) {
                    rule.case_mode = [CaseMode::Lower, CaseMode::Upper, CaseMode::Title, CaseMode::Sentence][i];
                }
            }
        }
        let at = form.row(ui, "");
        widgets::checkbox_at(ui, lk, at, Id::unique("lote-extensión"), &mut rule.keep_ext, &tr("No tocar la extensión"), false);
        form.y
    }

    /// Los nombres que hay y cómo quedan.
    fn preview(&self, ui: &mut Ui, lk: &Look, r: Rect) {
        widgets::list_frame(ui, lk, r);
        let (head, body) = r.split_top_bottom_at_y(r.top() + (lk.size * 1.9).round());
        let mid = r.center().x;
        let p = ui.painter();
        widgets::heading(p, lk, head.with_max_x(mid), &tr("Nombre actual"));
        widgets::heading(p, lk, head.with_min_x(mid), &tr("Nombre nuevo"));
        p.hline(head.x_range(), head.bottom(), Stroke::new(1.0, lk.border));
        if !self.batch.ready() {
            line(p, pos2(r.left() + 12.0, body.top() + widgets::row_h(lk) * 0.5), r.width(), &tr("Leyendo…"), lk.font(1.0), lk.muted);
        }
        widgets::rows(ui, body, Id::unique("lote-lista"), self.batch.rows(), widgets::row_h(lk), None, |ui, i, r| {
            let row = self.batch.row(i);
            let resp = ui.interact(r, Id::unique(("lote-fila", i)), Sense::hover());
            widgets::row_back(ui, lk, r, false, resp.hovered());
            let y = r.center().y;
            let (font, ink) = if row.problem.is_some() {
                (lk.font(1.0), lk.pal.red)
            } else if row.new != row.old {
                (lk.bold(1.0), lk.accent)
            } else {
                (lk.font(1.0), lk.muted)
            };
            let (_, cut) = line(ui.painter(), pos2(r.left() + 12.0, y), mid - r.left() - 24.0, row.old, lk.font(1.0), lk.fg);
            let (_, cut_new) = line(ui.painter(), pos2(mid + 12.0, y), r.right() - mid - 24.0, row.new, font, ink);
            if let Some(why) = row.problem {
                resp.on_hover_text(RichText::new(why));
            } else if cut || cut_new {
                resp.on_hover_text(format!("{}\n{}", row.old, row.new));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Action;
    use crate::keys_tests::{Win, CTRL};
    use egui::{Modifiers, PointerButton};

    fn batch(a: &LunaApp) -> &Batch {
        match &a.dialog {
            Some(Dialog::Batch(w)) => &w.batch,
            _ => panic!("no está la ventana"),
        }
    }

    fn opened(files: &[&str]) -> Win {
        let mut w = Win::new(files);
        w.press(Key::A, CTRL);
        w.press(Key::F2, Modifiers::NONE);
        w.until("los nombres", |a| batch(a).ready());
        w.send(vec![]);
        w
    }

    fn at(w: &mut Win, text: &str) -> egui::Pos2 {
        let seen = w.send(vec![]);
        seen.iter().rev().find(|(s, _)| s == text).unwrap_or_else(|| panic!("no se ve «{text}»: {seen:?}")).1.center()
    }

    fn fresh(w: &Win) -> Vec<String> {
        let b = batch(&w.app);
        (0..b.rows()).map(|i| b.row(i).new.to_string()).collect()
    }

    /// Con varias cosas, F2 abre la ventana con el foco en «Buscar»; lo escrito se ve al momento
    /// e Intro renombra, en un solo paso que se puede deshacer.
    #[test]
    fn f2_con_varias() {
        let mut w = opened(&["IMG 1.jpg", "IMG 2.jpg", "notas.txt"]);
        let dir = w.tmp.path().join("carpeta");
        // Sin nada que cambiar, Intro no hace nada.
        w.press(Key::Enter, Modifiers::NONE);
        assert!(w.app.jobs.is_empty() && w.app.dialog.is_some());
        w.write("img");
        w.press(Key::Tab, Modifiers::NONE);
        w.write("Playa");
        assert_eq!(fresh(&w), ["Playa 1.jpg", "Playa 2.jpg", "notas.txt"]);
        w.press(Key::Enter, Modifiers::NONE);
        assert!(w.app.dialog.is_none());
        w.until("los nombres nuevos", |a| a.jobs.is_empty() && !a.pane().loading && !a.pane().dirty && a.pane().selection().len() == 2);
        assert_eq!(w.names(), ["notas.txt", "Playa 1.jpg", "Playa 2.jpg"]);
        assert_eq!(w.chosen(), ["Playa 1.jpg", "Playa 2.jpg"]);
        w.press(Key::Z, CTRL);
        w.until("deshacer", |a| a.jobs.is_empty());
        assert!(dir.join("IMG 1.jpg").exists() && dir.join("IMG 2.jpg").exists() && !dir.join("Playa 1.jpg").exists());
    }

    /// Cada modo, con el ratón; un nombre que no vale apaga el botón y lo dice.
    #[test]
    fn los_modos_y_los_problemas() {
        let mut w = opened(&["a.txt", "b.txt"]);
        let mode = |w: &mut Win, from: &str, to: &str| {
            let p = at(w, from);
            w.click(p);
            let p = at(w, to);
            w.click(p);
        };
        mode(&mut w, "Buscar y reemplazar", "Plantilla y numeración");
        assert_eq!(fresh(&w), ["Foto 1.txt", "Foto 2.txt"]);
        let plus = at(&mut w, "Los necesarios");
        let plus = egui::pos2(plus.x + 95.0, plus.y);
        w.click(plus);
        w.click(plus);
        assert_eq!((batch(&w.app).rule.digits, fresh(&w)[0].as_str()), (2, "Foto 01.txt"));
        mode(&mut w, "Plantilla y numeración", "Mayúsculas y minúsculas");
        mode(&mut w, "todo en minúsculas", "TODO EN MAYÚSCULAS");
        assert_eq!(fresh(&w), ["A.txt", "B.txt"]);
        mode(&mut w, "Mayúsculas y minúsculas", "Añadir texto");
        // Con el foco ya en el primer campo.
        w.write("x");
        assert_eq!(fresh(&w), ["xa.txt", "xb.txt"]);
        assert!(batch(&w.app).can());
        // Una barra no vale en un nombre: ni el botón ni Intro hacen nada.
        match &mut w.app.dialog {
            Some(Dialog::Batch(b)) => b.batch.rule.prefix = "a/".into(),
            _ => unreachable!(),
        }
        let why = at(&mut w, "Hay nombres que no se pueden usar (en rojo)");
        assert!(why.x > 0.0);
        let ok = at(&mut w, "Renombrar");
        w.click(ok);
        w.press(Key::Enter, Modifiers::NONE);
        assert!(w.app.dialog.is_some() && w.app.jobs.is_empty());
        // Esc cierra antes el desplegable que la ventana.
        let p = at(&mut w, "Añadir texto");
        w.click(p);
        w.press(Key::Escape, Modifiers::NONE);
        assert!(w.app.dialog.is_some());
        w.press(Key::Escape, Modifiers::NONE);
        assert!(w.app.dialog.is_none());
    }

    /// Desde el menú, y en la ventana más pequeña se llega a todo.
    #[test]
    fn desde_el_menu_y_en_pequeño() {
        let mut w = Win::new(&["a.txt", "b.txt"]);
        w.size = egui::vec2(1100.0, 900.0);
        w.press(Key::A, CTRL);
        let a = at(&mut w, "a.txt");
        w.click_with(a, PointerButton::Secondary);
        let row = at(&mut w, "Renombrar en lote…");
        w.click(row);
        w.until("los nombres", |a| batch(a).ready());
        for (width, height) in [(480.0, 320.0), (700.0, 420.0)] {
            w.size = egui::vec2(width, height);
            w.send(vec![]);
            let seen = w.send(vec![]);
            for text in ["Renombrar", "Cancelar", "Cambiar:"] {
                let r = seen.iter().rev().find(|(s, _)| s == text).unwrap_or_else(|| panic!("{width}×{height}: no se ve «{text}»")).1;
                assert!(Rect::from_min_size(egui::Pos2::ZERO, w.size).contains_rect(r), "{width}×{height}: «{text}» se sale: {r:?}");
            }
        }
        w.app.apply(&w.ctx.clone(), Action::Refresh);
    }
}
