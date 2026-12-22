//! «Ir a una carpeta» (Ctrl+P, JMP): se escriben trozos de la ruta y se elige entre las
//! carpetas más visitadas (las recuerda zoxide, si está instalado), los marcadores y las que
//! hay justo dentro de la carpeta personal y de cada marcador. Se pinta como «Abrir rápido»
//! de Cid.

use crate::app::{Action, LunaApp};
use crate::fileicons;
use crate::theme::mix;
use crate::widgets::{self, line, text_w, Look};
use crossbeam_channel::{Receiver, TryRecvError};
use egui::text::{LayoutJob, TextWrapping};
use egui::{pos2, vec2, Id, Key, Modifiers, Rect, Sense, TextFormat, Ui, Vec2};
use luna_core::bg::Waker;
use luna_core::collate::fold;
use luna_core::i18n::tr;
use luna_core::places::path_key;
use luna_core::Location;
use luna_integrations::zoxide;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Las que se enseñan como mucho (JMP-04).
const MAX: usize = 60;

/// Una carpeta a la que se puede ir.
struct Place {
    path: PathBuf,
    name: String,
    /// Dónde está, con `~` por la carpeta personal.
    parent: String,
    /// Para buscar, sin mayúsculas ni tildes: la ruta entera y el nombre.
    hay: String,
    key: String,
    score: f64,
}

impl Place {
    fn new(path: PathBuf, score: f64, home: &Path) -> Place {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string_lossy().into_owned());
        let parent = path.parent().map(|p| tilde(p, home)).unwrap_or_default();
        Place { hay: fold(&path.to_string_lossy()), key: fold(&name), path, name, parent, score }
    }
}

/// La ruta, con `~` por la carpeta personal.
pub fn tilde(p: &Path, home: &Path) -> String {
    match p.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~\\{}", rest.to_string_lossy()),
        Err(_) => p.to_string_lossy().into_owned(),
    }
}

/// Todas las palabras tienen que estar en la ruta, en cualquier orden; primero las carpetas que
/// se llaman justo así, luego las que llevan alguna en el nombre y luego las demás (JMP-03).
/// `places` ya va de más a menos visitada.
fn search(places: &[Place], query: &str) -> Vec<usize> {
    let query = fold(&query.replace('/', "\\"));
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut hits: Vec<(u8, usize)> = places
        .iter()
        .enumerate()
        .filter(|(_, p)| words.iter().all(|w| p.hay.contains(w)))
        .map(|(i, p)| {
            let rank = if words.is_empty() || words.iter().any(|w| p.key == *w) {
                0
            } else if words.iter().any(|w| p.key.contains(w)) {
                1
            } else {
                2
            };
            (rank, i)
        })
        .collect();
    hits.sort();
    hits.truncate(MAX);
    hits.into_iter().map(|(_, i)| i).collect()
}

/// Lo que hay que resaltar de un nombre: los trozos (en bytes) que son alguna de las palabras.
fn marked(name: &str, query: &str) -> Vec<(usize, usize)> {
    // Letra a letra, que al plegar cambian los bytes.
    let chars: Vec<(usize, char)> = name.char_indices().collect();
    let folded: Vec<String> = chars.iter().map(|(_, c)| fold(&c.to_string())).collect();
    let mut on = vec![false; chars.len()];
    for w in fold(query).split_whitespace() {
        for i in 0..chars.len() {
            let (mut j, mut rest) = (i, w);
            while !rest.is_empty() && j < chars.len() {
                match rest.strip_prefix(folded[j].as_str()) {
                    Some(r) => rest = r,
                    None => break,
                }
                j += 1;
            }
            if rest.is_empty() {
                on[i..j].fill(true);
            }
        }
    }
    let end = |i: usize| chars.get(i).map_or(name.len(), |c| c.0);
    let mut out: Vec<(usize, usize)> = Vec::new();
    for i in (0..chars.len()).filter(|i| on[*i]) {
        match out.last_mut() {
            Some(l) if l.1 == chars[i].0 => l.1 = end(i + 1),
            _ => out.push((chars[i].0, end(i + 1))),
        }
    }
    out
}

pub struct Jump {
    pub query: String,
    places: Vec<Place>,
    seen: HashSet<String>,
    home: PathBuf,
    /// Las que casan, en el orden en que se enseñan.
    shown: Vec<usize>,
    /// Lo buscado en `shown`.
    searched: Option<String>,
    current: usize,
    reveal: bool,
    pub loading: bool,
    rx: Receiver<Vec<(PathBuf, f64)>>,
}

impl Jump {
    /// Empieza a reunir las carpetas, en segundo plano: los marcadores de una red que no
    /// contesta no paran nada.
    pub fn new(home: PathBuf, bookmarks: Vec<PathBuf>, waker: Waker) -> Jump {
        let (tx, rx) = crossbeam_channel::unbounded();
        let base = home.clone();
        std::thread::spawn(move || {
            let send = |v: Vec<(PathBuf, f64)>| {
                let _ = tx.send(v);
                waker();
            };
            send(zoxide::query());
            let marks: Vec<PathBuf> = bookmarks.into_iter().filter(|p| p.is_dir()).collect();
            send(marks.iter().map(|p| (p.clone(), 1.0)).collect());
            // Las de dentro, para dar con una carpeta antes de haberla visitado (JMP-02).
            for dir in std::iter::once(base).chain(marks) {
                let inside = luna_core::entry::list_dir(&dir).unwrap_or_default();
                send(inside.into_iter().filter(|e| e.is_dir && !e.hidden && !e.system).map(|e| (e.path, 0.5)).collect());
            }
            drop(tx);
            waker();
        });
        Jump { query: String::new(), places: Vec::new(), seen: HashSet::new(), home, shown: Vec::new(), searched: None, current: 0, reveal: false, loading: true, rx }
    }

    fn receive(&mut self) {
        loop {
            match self.rx.try_recv() {
                Ok(found) => {
                    let (seen, home) = (&mut self.seen, &self.home);
                    self.places.extend(found.into_iter().filter(|(p, _)| seen.insert(path_key(p))).map(|(p, score)| Place::new(p, score, home)));
                    // Lo elegido sigue siendo lo mismo aunque lleguen otras por delante.
                    let chosen = self.chosen().map(|p| p.to_path_buf()).filter(|_| self.current > 0);
                    self.places.sort_by(|a, b| b.score.total_cmp(&a.score));
                    self.find();
                    if let Some(at) = chosen.and_then(|c| self.shown.iter().position(|i| self.places[*i].path == c)) {
                        self.current = at;
                        self.reveal = true;
                    }
                }
                Err(e) => {
                    self.loading = e != TryRecvError::Disconnected;
                    return;
                }
            }
        }
    }

    fn find(&mut self) {
        self.shown = search(&self.places, &self.query);
        self.searched = Some(self.query.clone());
        self.current = 0;
        self.reveal = true;
    }

    /// La carpeta elegida.
    pub fn chosen(&self) -> Option<&Path> {
        self.shown.get(self.current).map(|i| self.places[*i].path.as_path())
    }

    /// Los nombres de las que se enseñan.
    #[cfg(test)]
    pub fn names(&self) -> Vec<&str> {
        self.shown.iter().map(|i| self.places[*i].name.as_str()).collect()
    }
}

impl LunaApp {
    pub fn open_jump(&mut self) {
        let marks = self.bookmarks.items().into_iter().map(|b| b.path).collect();
        self.open_dialog(crate::app::Dialog::Jump(Box::new(Jump::new(self.kf.home.clone(), marks, self.waker.clone()))));
    }

    /// Pinta la ventana; devuelve si sigue abierta.
    pub fn jump_dialog(&mut self, ctx: &egui::Context, j: &mut Jump, acts: &mut Vec<Action>) -> bool {
        j.receive();
        let lk = self.look();
        let size = vec2((560.0 * lk.k()).max(ctx.content_rect().width() * 0.5), 440.0 * lk.k());
        let mut go = false;
        let shown = widgets::modal_fixed(ctx, "ir-a", &lk, size, &tr("Ir a una carpeta"), |ui, r| {
            // Las flechas mueven la lista sin salir del campo (JMP-05).
            let (step, enter) = ui.input_mut(|i| {
                let mut step = 0i64;
                for (k, n) in [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::PageDown, 10), (Key::PageUp, -10)] {
                    step += n * i.count_and_consume_key(Modifiers::NONE, k) as i64;
                }
                (step, i.consume_key(Modifiers::NONE, Key::Enter))
            });
            let (field, rest) = r.split_top_bottom_at_y(r.top() + lk.bh());
            let hint = tr("Escribe partes de la ruta, p. ej. «luna src»");
            let resp = widgets::field_at(ui, &lk, field, Id::unique("ir-a-campo"), &mut j.query, &hint);
            if !resp.has_focus() {
                resp.request_focus();
            }
            if j.searched.as_ref() != Some(&j.query) {
                j.find();
            }
            if step != 0 && !j.shown.is_empty() {
                j.current = (j.current as i64 + step).clamp(0, j.shown.len() as i64 - 1) as usize;
                j.reveal = true;
            }
            let (list, foot) = rest.split_top_bottom_at_y(rest.bottom() - (lk.size * 1.7).round());
            let picked = self.jump_list(ui, &lk, list.with_min_y(list.top() + 10.0), j);
            go = picked || (enter && j.chosen().is_some());
            let note = if zoxide::available() {
                tr("Carpetas frecuentes de zoxide y tus marcadores  ·  Intro abre  ·  Esc cierra")
            } else {
                tr("Tus marcadores (instala zoxide para recordar las carpetas que visitas)")
            };
            line(ui.painter(), pos2(foot.left() + 2.0, foot.bottom() - lk.size * 0.6), foot.width(), &note, lk.font(0.9), lk.muted);
        });
        if go {
            if let Some(p) = j.chosen() {
                acts.push(Action::Go(Location::Dir(p.to_path_buf())));
            }
        }
        !go && !shown.esc
    }

    /// La lista; devuelve si se ha hecho doble clic en una.
    fn jump_list(&self, ui: &mut Ui, lk: &Look, r: Rect, j: &mut Jump) -> bool {
        if j.shown.is_empty() {
            let text = if j.loading { tr("Leyendo…") } else { tr("Sin coincidencias") };
            line(ui.painter(), pos2(r.left() + 12.0, r.top() + widgets::row_h(lk) * 0.5), r.width() - 24.0, &text, lk.font(1.0), lk.muted);
            return false;
        }
        let reveal = std::mem::take(&mut j.reveal).then_some(j.current);
        let (mut picked, mut go) = (None, false);
        widgets::rows(ui, r, Id::unique("ir-a-lista"), j.shown.len(), widgets::row_h(lk), reveal, |ui, i, r| {
            let place = &j.places[j.shown[i]];
            let resp = ui.interact(r, Id::unique(("ir-a", &place.path)), Sense::click());
            let on = i == j.current;
            let p = ui.painter();
            let rad = lk.radius.min(6.0);
            if on {
                p.rect_filled(r, rad, lk.accent);
            } else if resp.hovered() {
                p.rect_filled(r, rad, lk.raised);
            }
            let side = (lk.size * 1.1).round();
            let icon = Rect::from_center_size(pos2(r.left() + 12.0 + side * 0.5, r.center().y), Vec2::splat(side));
            if on {
                fileicons::folder(p, icon, lk.on_accent, lk.accent);
            } else {
                fileicons::draw_named(p, icon, &place.name, true, &lk.pal);
            }
            let x = icon.right() + 9.0;
            // El nombre, con lo buscado resaltado; y a la derecha, dónde está.
            let small = lk.font(0.92);
            let parent_w = text_w(ui, &place.parent, small.clone()).min(r.width() * 0.55);
            let room = r.right() - 12.0 - parent_w - 16.0 - x;
            let name = name_job(lk, &place.name, &j.query, on, room);
            let g = p.layout_job(name);
            p.galley(pos2(x, r.center().y - g.size().y * 0.5), g, lk.fg);
            let color = if on { mix(lk.on_accent, lk.accent, 0.2) } else { lk.muted };
            let (_, cut) = line(p, pos2(r.right() - 12.0 - parent_w, r.center().y), parent_w + 0.5, &place.parent, small, color);
            if resp.double_clicked() {
                go = true;
            }
            if resp.clicked() {
                picked = Some(i);
            }
            if cut {
                resp.on_hover_text(place.path.to_string_lossy());
            }
        });
        if let Some(i) = picked {
            j.current = i;
        }
        go
    }
}

/// El nombre de una carpeta en una línea, con lo que casa en el acento y en negrita.
pub fn name_job(lk: &Look, name: &str, query: &str, on: bool, room: f32) -> LayoutJob {
    let plain = TextFormat::simple(if on { lk.bold(1.0) } else { lk.font(1.0) }, if on { lk.on_accent } else { lk.fg });
    let hit = TextFormat::simple(lk.bold(1.0), if on { lk.on_accent } else { lk.accent });
    let mut job = LayoutJob::default();
    let mut at = 0;
    for (a, b) in marked(name, query) {
        job.append(&name[at..a], 0.0, plain.clone());
        job.append(&name[a..b], 0.0, hit.clone());
        at = b;
    }
    job.append(&name[at..], 0.0, plain);
    job.wrap = TextWrapping::truncate_at_width(room.max(40.0));
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Dialog;
    use crate::keys_tests::{Win, CTRL};

    fn places(list: &[(&str, f64)]) -> Vec<Place> {
        list.iter().map(|(p, s)| Place::new(PathBuf::from(p), *s, Path::new(r"C:\Users\ana"))).collect()
    }

    /// JMP-03: todas las palabras, en cualquier orden y sin tildes; delante, la que se llama así.
    #[test]
    #[cfg(windows)]
    fn busca_por_trozos() {
        let p = places(&[(r"C:\Users\ana\src\luna-web", 40.0), (r"C:\Users\ana\src\luna", 10.0), (r"D:\copias\src\Lúnula\viejo", 5.0), (r"C:\Users\ana\Música", 1.0)]);
        let found = |q: &str| search(&p, q).iter().map(|i| p[*i].name.clone()).collect::<Vec<_>>();
        assert_eq!(found(""), ["luna-web", "luna", "viejo", "Música"]);
        assert_eq!(found("luna src"), ["luna", "luna-web"]);
        assert_eq!(found("SRC lun"), ["luna-web", "luna", "viejo"]);
        assert_eq!(found("musica"), ["Música"]);
        // También con las barras de Linux.
        assert_eq!(found("src/luna"), ["luna-web", "luna"]);
        assert!(found("luna nada").is_empty());
    }

    #[test]
    #[cfg(windows)]
    fn rutas_con_la_personal() {
        let p = places(&[(r"C:\Users\ana", 1.0), (r"C:\Users\ana\src\luna", 1.0), (r"C:\Users\anabel\x", 1.0), (r"D:\", 1.0)]);
        assert_eq!(p.iter().map(|x| (x.name.as_str(), x.parent.as_str())).collect::<Vec<_>>(), [("ana", r"C:\Users"), ("luna", r"~\src"), ("x", r"C:\Users\anabel"), (r"D:\", "")]);
    }

    #[test]
    fn resalta_lo_buscado() {
        assert_eq!(marked("luna-web", "web lu"), [(0, 2), (5, 8)]);
        assert_eq!(marked("Música", "usi"), [(1, 5)]);
        assert_eq!(marked("luna", "src"), []);
        // Dos palabras seguidas o montadas, en un solo trozo.
        assert_eq!(marked("luna", "lu na"), [(0, 4)]);
        assert_eq!(marked("luna", "lun una"), [(0, 4)]);
    }

    fn jump(w: &Win) -> &Jump {
        match &w.app.dialog {
            Some(Dialog::Jump(j)) => j,
            _ => panic!("no está la ventana"),
        }
    }

    /// Ctrl+P, escribir y con las flechas e Intro: la ventana se cierra y el panel va allí.
    #[test]
    #[cfg(windows)]
    fn con_el_teclado() {
        let mut w = Win::new(&["uno/", "uno/zorros/", "dos/", "dos/zorros viejos/", "informe.txt"]);
        let dir = w.tmp.path().join("carpeta");
        w.app.kf.home = dir.clone();
        for d in ["uno", "dos"] {
            w.app.bookmarks.add(&dir.join(d));
        }
        w.press(Key::P, CTRL);
        w.until("las carpetas", |a| matches!(&a.dialog, Some(Dialog::Jump(j)) if !j.loading));
        // Los marcadores y, detrás, lo que hay dentro de la personal y de ellos.
        assert_eq!(jump(&w).names(), ["uno", "dos", "zorros", "zorros viejos"]);
        w.write("zorr");
        assert_eq!((jump(&w).query.as_str(), jump(&w).names()), ("zorr", vec!["zorros", "zorros viejos"]));
        w.press(Key::ArrowUp, Modifiers::NONE);
        w.press(Key::ArrowDown, Modifiers::NONE);
        w.press(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(jump(&w).chosen(), Some(dir.join(r"dos\zorros viejos").as_path()));
        // Escribir vuelve a la primera.
        w.write("o");
        assert_eq!(jump(&w).chosen(), Some(dir.join(r"uno\zorros").as_path()));
        w.press(Key::Enter, Modifiers::NONE);
        assert!(w.app.dialog.is_none());
        assert_eq!(w.app.pane().loc, Location::Dir(dir.join(r"uno\zorros")));
        // Sin nada que case, Intro no hace nada y Esc cierra.
        w.press(Key::P, CTRL);
        w.until("las carpetas", |a| matches!(&a.dialog, Some(Dialog::Jump(j)) if !j.loading));
        w.write("zorros zzzzzz");
        let seen = w.press(Key::Enter, Modifiers::NONE);
        assert!(seen.iter().any(|(s, _)| s == "Sin coincidencias"), "{seen:?}");
        w.press(Key::Escape, Modifiers::NONE);
        assert!(w.app.dialog.is_none());
        assert_eq!(w.app.pane().loc, Location::Dir(dir.join(r"uno\zorros")));
    }

    /// Con el ratón: un clic la marca y el doble clic va.
    #[test]
    #[cfg(windows)]
    fn con_el_raton() {
        let mut w = Win::new(&["uno/", "dos/"]);
        w.app.kf.home = w.tmp.path().join("carpeta");
        w.press(Key::P, CTRL);
        w.until("las carpetas", |a| matches!(&a.dialog, Some(Dialog::Jump(j)) if !j.loading));
        let seen = w.send(vec![]);
        // La de la ventana es la última que se pinta.
        let at = seen.iter().rev().find(|(s, _)| s == "uno").expect("la fila").1.center();
        w.click(at);
        assert!(jump(&w).chosen().is_some_and(|p| p.ends_with("uno")));
        w.click(at);
        assert!(w.app.dialog.is_none());
        assert!(w.app.pane().loc.dir().is_some_and(|d| d.ends_with("uno")));
    }
}
