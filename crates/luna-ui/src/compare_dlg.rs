//! Comparar las carpetas de los dos paneles (CMP): qué falta en cada lado y qué es más nuevo, y
//! copiarlo de uno a otro.

use crate::app::{Action, Dialog, LunaApp};
use crate::widgets::{self, line, Button, Flow, Look};
use egui::{pos2, vec2, Color32, Id, Key, Modifiers, Rect, Sense, Stroke, Ui};
use luna_core::i18n::{tr, trf};
use luna_core::ops::{JobKind, JobResult, JobSpec};
use luna_core::places::{path_key, same_path};
use luna_tools::compare::{Compare, Item, Side, State};
use std::collections::HashSet;
use std::path::PathBuf;

pub struct CompareWin {
    pub cmp: Compare,
    /// La fila elegida, para moverse con las flechas.
    sel: Option<usize>,
    reveal: bool,
    /// La copia en marcha, y lo que crea sin reemplazar nada.
    job: Option<(u64, HashSet<String>)>,
}

impl CompareWin {
    /// Ha acabado un trabajo: si era la copia de esta ventana, se vuelve a comparar. Solo se
    /// puede deshacer lo que no reemplazó nada: lo demás dejaría el archivo sin ninguna versión.
    pub fn finished(&mut self, r: &mut JobResult) {
        if self.job.as_ref().is_some_and(|(id, _)| *id == r.id) {
            let (_, new) = self.job.take().unwrap();
            r.pairs.retain(|(_, d)| new.contains(&path_key(d)));
            self.cmp.start();
            self.sel = None;
        }
    }
}

/// Un nombre que cabe en un botón.
fn short(name: &str) -> String {
    if name.chars().count() <= 26 {
        return name.to_string();
    }
    let end: String = name.chars().take(25).collect();
    format!("{}…", end.trim_end())
}

impl LunaApp {
    /// Las carpetas de los dos paneles, si se pueden comparar: `p`, la del menú, primero.
    pub fn comparable(&self, p: &crate::pane::Pane) -> Option<(PathBuf, PathBuf)> {
        let a = p.loc.dir()?;
        // Mientras se pinta un panel, en su sitio hay uno vacío: el otro es el que no es este.
        let b = self.tab().panes.iter().filter(|x| x.id != p.id && x.id != 0).find_map(|x| x.loc.dir())?;
        (!same_path(a, b)).then(|| (a.to_path_buf(), b.to_path_buf()))
    }

    pub fn open_compare(&mut self, a: PathBuf, b: PathBuf) {
        let cmp = Compare::new(a, b, self.s.show_hidden, self.waker.clone());
        self.open_dialog(Dialog::Compare(Box::new(CompareWin { cmp, sel: None, reveal: false, job: None })));
    }

    /// Pinta la ventana; devuelve si sigue abierta.
    pub fn compare_dialog(&mut self, ctx: &egui::Context, w: &mut CompareWin, acts: &mut Vec<Action>) -> bool {
        w.cmp.receive();
        let lk = self.look();
        let (to_b, to_a) = (w.cmp.copies(true), w.cmp.copies(false));
        let idle = w.job.is_none() && !w.cmp.busy();
        let (mut hit, mut show, mut park) = (None, None, false);
        let shown = widgets::modal_fixed(ctx, "comparar", &lk, vec2(960.0, 660.0) * lk.k(), &w.cmp.title(), |ui, r| {
            park = widgets::park_button(ui, &lk, r);
            let (left, right) = (trf("← Copiar a «%1»", &[&short(&w.cmp.name_a)]), trf("Copiar a «%1» →", &[&short(&w.cmp.name_b)]));
            let (both, close) = (tr("Sincronizar los dos"), tr("Cerrar"));
            let list = [
                Button { label: &left, left: true, off: !idle || to_a.is_empty(), ..Default::default() },
                Button { label: &right, left: true, off: !idle || to_b.is_empty(), ..Default::default() },
                Button { label: &both, primary: true, off: !idle || (to_a.is_empty() && to_b.is_empty()), ..Default::default() },
                Button { label: &close, ..Default::default() },
            ];
            let foot = widgets::foot_buttons(ui, &lk, r, &list);
            hit = foot.hit;
            let note = tr("Se copia lo marcado que falta en un lado o es más nuevo en el otro; lo más viejo se reemplaza. Nada se borra.");
            let g = ui.painter().layout(note, lk.font(0.92), lk.muted, r.width());
            let body = foot.above.with_max_y(foot.above.bottom() - g.size().y);
            ui.painter().galley(pos2(r.left(), body.bottom() + 4.0), g, lk.muted);
            widgets::at_least(ui, body.with_max_y(body.bottom() - 8.0), Id::unique("comparar-cuerpo"), if r.width() < 560.0 * lk.k() { 460.0 } else { 260.0 } * lk.k(), |ui, r| {
                let y = w.options(ui, &lk, r);
                show = w.list(ui, &lk, r.with_min_y(y));
            });
        });
        let copies = match hit {
            Some(0) => to_a,
            Some(1) => to_b,
            Some(2) => to_b.into_iter().chain(to_a).collect(),
            Some(_) => return false,
            None => Vec::new(),
        };
        if !copies.is_empty() {
            let new = copies.iter().filter(|(_, d)| std::fs::symlink_metadata(d).is_err()).map(|(_, d)| path_key(d)).collect();
            let (from, to): (Vec<PathBuf>, Vec<PathBuf>) = copies.into_iter().unzip();
            let mut spec = JobSpec::new(JobKind::CopyExact(to), from);
            spec.replace_all = true;
            w.job = Some((self.run_job(spec), new));
        }
        if let Some(path) = show {
            acts.push(Action::ShowInFolder(path));
            park = true;
        }
        self.park = park;
        !park && !shown.esc
    }
}

impl CompareWin {
    /// Qué se compara, y cómo va. Devuelve dónde acaba.
    fn options(&mut self, ui: &mut Ui, lk: &Look, r: Rect) -> f32 {
        let c = &mut self.cmp;
        let off = self.job.is_some();
        let mut flow = Flow::new(lk, r);
        let labels = [tr("Incluir archivos ocultos"), tr("Mostrar también los iguales"), tr("Comparar también el contenido")];
        let mut check = |ui: &mut Ui, id: &'static str, value: &mut bool, label: &str| {
            let at = flow.next(widgets::checkbox_w(ui, lk, label) + 2.0);
            widgets::checkbox_at(ui, lk, at, Id::unique(id), value, label, off)
        };
        let mut again = check(ui, "comparar-ocultos", &mut c.hidden, &labels[0]).changed();
        if check(ui, "comparar-iguales", &mut c.show_same, &labels[1]).changed() {
            c.filter();
            self.sel = None;
        }
        let deep = check(ui, "comparar-contenido", &mut c.content, &labels[2]);
        again |= deep.changed();
        deep.on_hover_text(tr("Lee los archivos del mismo tamaño para ver si de verdad son iguales. Los que están solo en la nube no se descargan."));
        let label = tr("Comparar de nuevo");
        let at = flow.last(widgets::text_w(ui, &label, lk.bold(1.0)) + 30.0);
        again |= widgets::fill_button_at(ui, lk, at, Id::unique("comparar-otra-vez"), &label, false).clicked() && !off;
        if again {
            c.start();
            self.sel = None;
        }
        let text = if off { tr("Copiando…") } else { c.status.clone() };
        widgets::status_line(ui, lk, r.with_min_y(flow.bottom()), off || c.busy(), &text)
    }

    /// Lo que cambia de una carpeta a otra. Devuelve lo que hay que enseñar en su carpeta.
    fn list(&mut self, ui: &mut Ui, lk: &Look, r: Rect) -> Option<PathBuf> {
        widgets::list_frame(ui, lk, r);
        let h = widgets::row_h(lk);
        let (head, body) = r.split_top_bottom_at_y(r.top() + (lk.size * 1.9).round());
        // En una ventana estrecha, las fechas y los tamaños se quedan en la ayuda de cada fila.
        let wide = r.width() > 640.0 * lk.k();
        let side_w = if wide { (lk.size * 13.5).round() } else { 0.0 };
        // La diferencia lleva dentro el nombre de una de las dos: lo que pida, sin pasarse.
        let longest = [&self.cmp.name_a, &self.cmp.name_b].iter().map(|n| widgets::text_w(ui, &trf("Más nuevo en «%1»", &[n]), lk.font(1.0))).fold(0.0, f32::max);
        let diff_w = (longest + 32.0).clamp(lk.size * 12.0, r.width() * if wide { 0.3 } else { 0.5 }).round();
        let x = [r.left(), r.right() - diff_w - 2.0 * side_w, r.right() - diff_w - side_w, r.right() - diff_w, r.right()];
        let names = [tr("Archivo"), self.cmp.name_a.clone(), self.cmp.name_b.clone(), tr("Diferencia")];
        for (k, name) in names.iter().enumerate().filter(|(k, _)| x[k + 1] > x[*k]) {
            widgets::heading(ui.painter(), lk, Rect::from_min_max(pos2(x[k], head.top()), pos2(x[k + 1], head.bottom())), name);
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, lk.border));
        let n = self.cmp.rows();
        self.reveal |= widgets::list_keys(ui, &mut self.sel, n, (body.height() / h) as usize);
        self.sel = self.sel.filter(|i| *i < n);
        let (mut flip, mut show, mut picked) = (None, None, None);
        if let Some(i) = self.sel {
            if ui.input_mut(|k| k.consume_key(Modifiers::NONE, Key::Space)) {
                flip = Some(i);
            }
            if ui.input(|k| k.key_pressed(Key::Enter)) {
                show = Some(i);
            }
        }
        let reveal = std::mem::take(&mut self.reveal).then_some(self.sel).flatten();
        widgets::rows(ui, body, Id::unique("comparar-lista"), n, h, reveal, |ui, i, r| {
            let (it, on) = self.cmp.row(i);
            let resp = ui.interact(r, Id::unique(("comparar-fila", i)), Sense::click());
            widgets::row_back(ui, lk, r, self.sel == Some(i), resp.hovered());
            let y = r.center().y;
            if resp.clicked() {
                picked = Some(i);
            }
            if resp.double_clicked() {
                show = Some(i);
            }
            let can = it.state.copyable();
            if can && widgets::check_at(ui, lk, pos2(r.left() + 20.0, y), Id::unique(("comparar-marca", i)), on) {
                flip = Some(i);
            }
            let ink = if can { lk.fg } else { lk.muted };
            let mut rel = it.rel.to_string_lossy().into_owned();
            if it.is_dir() {
                rel.push('\\');
            }
            let left = r.left() + 38.0;
            line(ui.painter(), pos2(left, y), x[1] - left - 10.0, &rel, lk.font(1.0), ink);
            if wide {
                for (k, side) in [(1, &it.a), (2, &it.b)] {
                    line(ui.painter(), pos2(x[k] + 12.0, y), side_w - 16.0, &side_text(side), lk.font(0.92), lk.muted);
                }
            }
            let (text, color, why) = self.difference(lk, it);
            line(ui.painter(), pos2(x[3] + 12.0, y), diff_w - 18.0, &text, lk.font(1.0), color);
            let mut tip = rel;
            if !wide {
                tip += &format!("\n{}: {}\n{}: {}", self.cmp.name_a, side_text(&it.a), self.cmp.name_b, side_text(&it.b));
            }
            if !why.is_empty() {
                tip += &format!("\n{why}");
            }
            resp.on_hover_text(tip);
        });
        if picked.is_some() {
            self.sel = picked;
        }
        if let Some(i) = flip.filter(|_| self.job.is_none()) {
            self.cmp.toggle(i);
        }
        show.map(|i| self.cmp.path(i))
    }

    /// En qué se diferencia, de qué color y, si hace falta, por qué no se copia.
    fn difference(&self, lk: &Look, it: &Item) -> (String, Color32, String) {
        let (a, b) = (&self.cmp.name_a, &self.cmp.name_b);
        let (green, yellow, red) = (lk.pal.green, lk.pal.yellow, lk.pal.red);
        match it.state {
            State::OnlyA => (trf("Solo en «%1»", &[a]), green, String::new()),
            State::OnlyB => (trf("Solo en «%1»", &[b]), green, String::new()),
            State::NewerA => (trf("Más nuevo en «%1»", &[a]), yellow, String::new()),
            State::NewerB => (trf("Más nuevo en «%1»", &[b]), yellow, String::new()),
            State::Differs if it.content_differs => (tr("Distinto contenido"), red, tr("Tienen la misma fecha y el mismo tamaño, pero no el mismo contenido: decide tú cuál vale.")),
            State::Differs => (tr("Distintos, misma fecha"), red, tr("Tienen la misma fecha y distinto tamaño: decide tú cuál vale.")),
            State::Kinds => (tr("Carpeta y archivo"), red, tr("En un lado es una carpeta y en el otro un archivo: decide tú cuál vale.")),
            State::Same => (tr("Iguales"), lk.muted, String::new()),
        }
    }
}

/// «fecha · tamaño», o una raya si falta.
fn side_text(s: &Option<Side>) -> String {
    match s {
        None => "—".to_string(),
        Some(s) if s.dir => luna_tools::date_text(s.mtime),
        Some(s) => format!("{} · {}", luna_tools::date_text(s.mtime), luna_tools::size_text(s.size.max(0) as u64)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys_tests::{Win, CTRL};
    use egui::PointerButton;
    use luna_core::Location;

    fn win(a: &LunaApp) -> &CompareWin {
        match &a.dialog {
            Some(Dialog::Compare(w)) => w,
            _ => panic!("no está la ventana"),
        }
    }

    fn ready(w: &mut Win) {
        w.until("la comparación", |a| a.jobs.is_empty() && matches!(&a.dialog, Some(Dialog::Compare(w)) if !w.cmp.busy() && w.job.is_none()));
        w.send(vec![]);
    }

    fn at(w: &mut Win, text: &str) -> egui::Pos2 {
        let seen = w.send(vec![]);
        seen.iter().rev().find(|(s, _)| s == text).unwrap_or_else(|| panic!("no se ve «{text}»: {seen:?}")).1.center()
    }

    fn rows(w: &Win) -> Vec<(String, State, bool)> {
        let c = &win(&w.app).cmp;
        (0..c.rows()).map(|i| (c.row(i).0.rel.to_string_lossy().into_owned(), c.row(i).0.state, c.row(i).1)).collect()
    }

    /// Los dos paneles con carpetas distintas y la ventana abierta desde el menú de la carpeta.
    fn opened() -> (Win, PathBuf, PathBuf) {
        let mut w = Win::new(&["uno/", "uno/solo.txt", "uno/sub/", "uno/sub/hondo.txt", "dos/", "dos/otro.txt"]);
        w.size = vec2(1100.0, 900.0);
        let dir = w.tmp.path().join("carpeta");
        let (a, b) = (dir.join("uno"), dir.join("dos"));
        for (p, text, age) in [(a.join("igual.txt"), "x", 900), (b.join("igual.txt"), "x", 900), (a.join("viejo.txt"), "nuevo", 100), (b.join("viejo.txt"), "el de antes", 900)] {
            std::fs::write(&p, text).unwrap();
            let t = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
        }
        let ctx = w.ctx.clone();
        w.app.apply(&ctx, Action::ToggleSplit);
        w.app.apply(&ctx, Action::Go(Location::Dir(b.clone())));
        w.app.apply(&ctx, Action::FocusPane(0));
        w.app.apply(&ctx, Action::Go(Location::Dir(a.clone())));
        w.until("los dos paneles", |x| x.tab().panes.iter().all(|p| !p.loading && !p.dirty));
        w.click_with(pos2(500.0, 700.0), PointerButton::Secondary);
        let row = at(&mut w, "Comparar con el otro panel…");
        w.click(row);
        ready(&mut w);
        (w, a, b)
    }

    /// Lo que falta y lo más nuevo sale marcado; «Sincronizar los dos» lo copia, compara otra
    /// vez y deshacer quita solo lo que se creó.
    #[test]
    #[cfg(windows)]
    fn sincroniza_los_dos() {
        let (mut w, a, b) = opened();
        use State::*;
        assert_eq!(rows(&w), [("otro.txt".to_string(), OnlyB, true), ("solo.txt".into(), OnlyA, true), ("sub".into(), OnlyA, true), ("viejo.txt".into(), NewerA, true)]);
        let same = at(&mut w, "Mostrar también los iguales");
        w.click(same);
        assert_eq!(rows(&w)[0], ("igual.txt".to_string(), Same, false));
        let both = at(&mut w, "Sincronizar los dos");
        w.click(both);
        ready(&mut w);
        assert!(rows(&w).iter().all(|r| r.1 == Same), "{:?}", rows(&w));
        assert!(a.join("otro.txt").exists() && b.join("solo.txt").exists() && b.join(r"sub\hondo.txt").exists());
        assert_eq!(std::fs::read_to_string(b.join("viejo.txt")).unwrap(), "nuevo");
        // Lo reemplazado no entra en lo que se puede deshacer.
        w.press(Key::Escape, Modifiers::NONE);
        assert!(w.app.dialog.is_none());
        let label = w.app.undo.label(luna_core::undo::Direction::Undo);
        assert!(label.contains("3 elementos"), "{label}");
    }

    /// Solo hacia un lado, y sin lo desmarcado con el teclado.
    #[test]
    #[cfg(windows)]
    fn hacia_un_lado() {
        let (mut w, a, b) = opened();
        for _ in 0..2 {
            w.press(Key::ArrowDown, Modifiers::NONE);
        }
        w.press(Key::Space, Modifiers::NONE);
        assert_eq!(rows(&w)[1], ("solo.txt".to_string(), State::OnlyA, false));
        let to_b = at(&mut w, "Copiar a «dos» →");
        w.click(to_b);
        ready(&mut w);
        assert!(!a.join("otro.txt").exists() && !b.join("solo.txt").exists() && b.join(r"sub\hondo.txt").exists());
        // Intro lo enseña en su carpeta; la ventana queda en la barra de estado.
        w.press(Key::ArrowDown, Modifiers::NONE);
        w.press(Key::Enter, Modifiers::NONE);
        w.until("la carpeta", |x| x.pane().loc.dir().is_some_and(|d| same_path(d, &b)) && !x.pane().loading && !x.pane().dirty);
        assert_eq!((w.chosen(), w.app.parked.len()), (vec!["otro.txt".to_string()], 1));
    }

    /// Sin otro panel con otra carpeta no se puede comparar nada.
    #[test]
    #[cfg(windows)]
    fn solo_con_dos_carpetas() {
        let mut w = Win::new(&["a.txt", "sub/"]);
        assert!(w.app.comparable(w.app.pane()).is_none());
        w.app.apply(&w.ctx.clone(), Action::ToggleSplit);
        assert!(w.app.comparable(w.app.pane()).is_none(), "los dos en la misma");
        w.app.apply(&w.ctx.clone(), Action::Go(Location::Computer));
        assert!(w.app.comparable(w.app.pane()).is_none(), "«Este equipo» no es una carpeta");
        w.press(Key::A, CTRL);
    }
}
