//! Lo que ocupan las carpetas con todo lo que contienen, en la columna «Tamaño» de las vistas de
//! lista, con una barra para compararlas. Se mide en un hilo de baja prioridad y solo lo que se
//! está viendo; lo medido se recuerda mientras la carpeta no cambie.

use crate::app::{Action, LunaApp};
use crate::chores::Feed;
use crate::pane::Pane;
use crossbeam_channel::TryRecvError;
use egui::{pos2, Rect, Ui};
use luna_core::bg::Waker;
use luna_core::i18n::{tr, trf};
use luna_core::view::SortColumn;
use luna_core::{format, inside, Entry, Location};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Al volver a una carpeta, lo medido hace más se mide otra vez: lo que cambia muy adentro no se
/// nota desde fuera.
const FRESH: Duration = Duration::from_secs(60);
/// Lo que llega se enseña a ratos, no con un fotograma por carpeta.
const GATHER: Duration = Duration::from_millis(150);
/// Una carpeta en la que se escribe sin parar se mide, como mucho, una décima parte del tiempo.
const REST: u32 = 10;

struct Known {
    /// Nada, si no se deja leer.
    bytes: Option<u64>,
    /// La fecha que tenía la carpeta, y lo que se tardó.
    mtime: i64,
    at: Instant,
    took: Duration,
}

struct Measured {
    path: PathBuf,
    mtime: i64,
    bytes: Option<u64>,
    took: Duration,
}

struct Job {
    dir: PathBuf,
    todo: HashSet<PathBuf>,
    feed: Option<Feed<Measured>>,
    /// Si se ha visto en este fotograma.
    seen: bool,
}

#[derive(Default)]
pub struct Spaces {
    known: HashMap<PathBuf, Known>,
    /// Por panel.
    jobs: HashMap<u64, Job>,
}

impl Spaces {
    pub fn get(&self, path: &Path) -> Option<u64> {
        self.known.get(path)?.bytes
    }

    fn pending(&self, path: &Path) -> bool {
        self.jobs.values().any(|j| j.todo.contains(path))
    }

    /// Que se vuelvan a medir; mientras, se sigue viendo lo que había.
    pub fn stale<'a>(&mut self, paths: impl Iterator<Item = &'a Path>) {
        for p in paths {
            if let Some(k) = self.known.get_mut(p) {
                (k.mtime, k.took) = (i64::MIN, Duration::ZERO);
            }
        }
    }

    /// Deja de medir lo que ya no se ve.
    pub fn tidy(&mut self) {
        self.jobs.retain(|_, j| std::mem::take(&mut j.seen));
    }

    #[cfg(test)]
    pub fn at_rest(&self) -> bool {
        !self.jobs.is_empty() && self.jobs.values().all(|j| j.feed.is_none())
    }

    #[cfg(test)]
    pub fn measuring(&self) -> usize {
        self.jobs.len()
    }
}

/// Las vistas con la columna «Tamaño» en filas.
fn in_rows(p: &Pane) -> bool {
    (2..=4).contains(&p.mode)
}

impl LunaApp {
    /// Si en ese panel se mide lo que ocupan las carpetas.
    pub fn spaces_in(&self, p: &Pane) -> bool {
        self.s.folder_space && in_rows(p) && p.as_admin.is_none() && matches!(&p.loc, Location::Dir(d) if !self.is_network(d))
    }

    /// Lo que se sabe de esas carpetas, para enseñarlo y ordenarlas.
    pub fn fill_spaces(&self, on: bool, entries: &mut [Entry]) {
        for e in entries.iter_mut().filter(|e| e.is_dir) {
            e.occupied = if on && !e.is_link { self.spaces.get(&e.path) } else { None };
        }
    }

    /// Recoge lo medido en ese panel y pide lo que falta. Se llama al pintar sus filas.
    pub fn measure_spaces(&mut self, ui: &Ui, p: &mut Pane) {
        let Some(dir) = p.loc.dir().filter(|_| self.spaces_in(p)).map(Path::to_path_buf) else { return };
        let mut news = false;
        if let Some(job) = self.spaces.jobs.get_mut(&p.id) {
            job.seen = true;
            while let Some(feed) = &job.feed {
                match feed.next() {
                    Ok(m) => {
                        news = true;
                        job.todo.remove(&m.path);
                        self.spaces.known.insert(m.path, Known { bytes: m.bytes, mtime: m.mtime, at: Instant::now(), took: m.took });
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        news = true;
                        job.feed = None;
                        job.todo.clear();
                        // Las filas no se mueven a cada dato que llega: se ordenan al tenerlos todos.
                        if self.s.sort_column == SortColumn::Size as i64 {
                            p.dirty = true;
                            ui.ctx().request_repaint();
                        }
                    }
                }
            }
        }
        if news {
            self.fill_spaces(true, &mut p.entries);
        }
        let job = self.spaces.jobs.get(&p.id);
        let arriving = job.is_none_or(|j| j.dir != dir);
        if !p.measure && !arriving {
            return;
        }
        p.measure = false;
        let mut wait: Option<Duration> = None;
        let mut need: Vec<(PathBuf, i64)> = Vec::new();
        for (i, _) in &p.visible {
            let e = &p.entries[*i];
            if !e.is_dir || e.is_link || e.online_only || self.is_network(&e.path) {
                continue;
            }
            if let Some(k) = self.spaces.known.get(&e.path) {
                if k.mtime == e.mtime && !(arriving && k.at.elapsed() > FRESH) {
                    continue;
                }
                let rest = (k.took * REST).saturating_sub(k.at.elapsed());
                if !rest.is_zero() {
                    wait = Some(wait.map_or(rest, |w| w.min(rest)));
                    continue;
                }
            }
            need.push((e.path.clone(), e.mtime));
        }
        if let Some(rest) = wait {
            p.measure = true;
            ui.ctx().request_repaint_after(rest);
        }
        // Lo que ya se está midiendo sigue.
        if !arriving && job.is_some_and(|j| need.iter().all(|(n, _)| j.todo.contains(n))) {
            return;
        }
        let todo = need.iter().map(|n| n.0.clone()).collect();
        let feed = (!need.is_empty()).then(|| {
            let ctx = ui.ctx().clone();
            let waker: Waker = Arc::new(move || ctx.request_repaint_after(GATHER));
            Feed::new(&waker, move |task, say| {
                luna_platform::lower_thread_priority();
                for (path, mtime) in need {
                    let start = Instant::now();
                    let bytes = inside::occupied(&path, task);
                    if task.is_cancelled() {
                        return;
                    }
                    say(Measured { path, mtime, bytes, took: start.elapsed() });
                }
            })
        });
        self.spaces.jobs.insert(p.id, Job { dir, todo, feed, seen: true });
    }

    /// Lo que pone en «Tamaño» mientras se mide una carpeta.
    pub fn measuring_text(&self, e: &Entry) -> Option<String> {
        (self.s.folder_space && e.is_dir && e.occupied.is_none() && self.spaces.pending(&e.path)).then(|| "…".into())
    }

    /// El tamaño del elemento más grande de los que se ven y lo que suman los de la carpeta.
    pub fn space_scale(&self, p: &Pane) -> Option<(u64, u64)> {
        if !self.spaces_in(p) {
            return None;
        }
        let (mut most, mut sum) = (0, 0u64);
        for (pos, (i, _)) in p.visible.iter().enumerate() {
            if p.depth.get(pos).is_none_or(|d| *d == 0) {
                let bytes = space_of(&p.entries[*i]).unwrap_or(0);
                most = most.max(bytes);
                sum = sum.saturating_add(bytes);
            }
        }
        Some((most, sum))
    }

    /// La barra de lo que ocupa, al pie de su «Tamaño».
    pub fn draw_space(&self, ui: &Ui, e: &Entry, cell: Rect, most: u64) {
        let Some(bytes) = space_of(e).filter(|_| most > 0) else { return };
        let (left, right) = (cell.left() + 6.0, cell.right() - 14.0);
        if right - left < 12.0 {
            return;
        }
        let bar = Rect::from_min_max(pos2(left, cell.bottom() - 4.0), pos2(right, cell.bottom() - 1.0));
        let part = (bytes as f64 / most as f64).clamp(0.0, 1.0) as f32;
        ui.painter().rect_filled(bar, 1.5, crate::theme::alpha(self.pal.fg_dim, 40));
        if bytes > 0 {
            let full = bar.with_max_x(left + (bar.width() * part).max(2.0));
            crate::spots::mark("espacio", full);
            ui.painter().rect_filled(full, 1.5, self.pal.accent);
        }
    }

    /// Lo que se lee al pararse en una carpeta medida.
    pub fn space_tip(&self, e: &Entry, sum: u64) -> Option<String> {
        let bytes = e.occupied?;
        let size = format::size(bytes as i64, self.s.size_iec);
        let part = (bytes as f64 * 100.0 / sum.max(1) as f64).round() as u64;
        Some(trf("Ocupa %1, el %2 % de lo que se ve aquí", &[&size, &part.to_string()]))
    }

    pub fn toggle_spaces(&mut self) {
        self.s.folder_space = !self.s.folder_space;
        self.touch_settings();
        self.set_status(match (self.s.folder_space, in_rows(self.pane())) {
            (true, true) => tr("Se mide lo que ocupan las carpetas"),
            (true, false) => tr("Lo que ocupan las carpetas se ve en Lista, Lista detallada y Árbol"),
            _ => tr("Ya no se mide lo que ocupan las carpetas"),
        });
    }

    /// Lo del panel activo se mide de nuevo (F5).
    pub fn remeasure_spaces(&mut self) {
        let t = &self.tabs[self.cur_tab];
        self.spaces.stale(t.panes[t.active].entries.iter().filter(|e| e.is_dir).map(|e| e.path.as_path()));
    }

    pub fn space_items(&self, m: &mut crate::menus::Menu, acts: &mut Vec<Action>) {
        if m.check(self.s.folder_space, tr("Espacio que ocupan las carpetas"), "") {
            acts.push(Action::ToggleSpaces);
        }
    }
}

fn space_of(e: &Entry) -> Option<u64> {
    if e.is_dir { e.occupied } else { u64::try_from(e.size).ok() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys_tests::Win;
    use crate::spots;
    use egui::{Key, Modifiers};

    fn window(mode: i64) -> Win {
        let mut w = Win::new(&["grande/", "grande/dentro/", "pequeña/", "vacía/", "suelto.txt"]);
        std::fs::write(w.path("grande/dentro/datos"), vec![0; 4_000_000]).unwrap();
        std::fs::write(w.path("pequeña/datos"), vec![0; 1_000_000]).unwrap();
        w.app.apply(&w.ctx.clone(), Action::SetView(mode));
        w
    }

    fn on(w: &mut Win) {
        w.app.apply(&w.ctx.clone(), Action::ToggleSpaces);
        w.until("lo que ocupan", |a| a.spaces.at_rest());
        w.send(vec![]);
    }

    fn of(w: &Win, name: &str) -> Option<u64> {
        w.app.pane().entries.iter().find(|e| e.display == name).unwrap().occupied
    }

    /// En las tres vistas de filas: el tamaño, y las barras a escala de lo más grande.
    #[test]
    fn se_ve_lo_que_ocupan() {
        for mode in [2, 3, 4] {
            let mut w = window(mode);
            w.send(vec![]);
            assert_eq!(w.app.spaces.measuring(), 0, "apagado, no se mide nada");
            on(&mut w);
            assert_eq!((of(&w, "grande"), of(&w, "pequeña"), of(&w, "vacía")), (Some(4_000_000), Some(1_000_000), Some(0)));
            let mut bars: Vec<f32> = spots::all("espacio").iter().map(|r| r.width()).collect();
            bars.sort_by(f32::total_cmp);
            // El archivo suelto, la pequeña y la grande; la vacía no tiene.
            assert_eq!(bars.len(), 3, "vista {mode}");
            assert!((bars[2] / bars[1] - 4.0).abs() < 0.1, "vista {mode}: {bars:?}");
            let want = format::size(4_000_000, w.app.s.size_iec);
            assert!(w.sees(&want), "vista {mode}: no se ve {want}");
            // Ya medido, se queda en reposo (cuando acabe de guardar los ajustes y de leer iconos).
            let start = Instant::now();
            loop {
                w.pause();
                if w.repaint_in > Duration::from_secs(1) {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(10), "vista {mode}: sigue pidiendo fotogramas, {:?}", w.repaint_in);
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    /// Ordenar por tamaño va por lo que ocupan, no por cuántas cosas tienen.
    #[test]
    fn se_ordenan_por_lo_que_ocupan() {
        let mut w = window(3);
        for i in 0..5 {
            std::fs::write(w.path(&format!("pequeña/{i}")), "").unwrap();
        }
        w.app.s.sort_column = SortColumn::Size as i64;
        w.app.s.sort_descending = true;
        on(&mut w);
        w.send(vec![]);
        let p = w.app.pane();
        let names: Vec<&str> = p.visible.iter().map(|(i, _)| p.entries[*i].display.as_str()).collect();
        assert_eq!(names, ["grande", "pequeña", "vacía", "suelto.txt"]);
    }

    /// Al apagarlo o irse a otra vista se deja de medir, y F5 mide lo que cambió muy adentro.
    #[test]
    fn se_apaga_y_se_actualiza() {
        let mut w = window(3);
        on(&mut w);
        std::fs::write(w.path("grande/dentro/más"), vec![0; 500_000]).unwrap();
        w.press(Key::F5, Modifiers::NONE);
        let big = w.path("grande");
        w.until("lo nuevo", |a| a.spaces.get(&big) == Some(4_500_000));
        w.app.apply(&w.ctx.clone(), Action::SetView(0));
        w.send(vec![]);
        assert_eq!((w.app.spaces.measuring(), of(&w, "grande")), (0, None));
        w.app.apply(&w.ctx.clone(), Action::SetView(3));
        w.send(vec![]);
        assert_eq!(of(&w, "grande"), Some(4_500_000), "se recuerda");
        w.app.apply(&w.ctx.clone(), Action::ToggleSpaces);
        w.send(vec![]);
        w.send(vec![]);
        assert_eq!((w.app.spaces.measuring(), of(&w, "grande")), (0, None));
        assert!(spots::all("espacio").is_empty());
    }
}
