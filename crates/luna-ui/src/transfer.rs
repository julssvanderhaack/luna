//! «Mover a» y «Copiar a» (MNU-31, PAN-90): el otro panel, los últimos destinos, los lugares
//! de siempre, los marcadores y «Elegir carpeta…».

use crate::app::{display_name, Action, LunaApp};
use crate::menus::Menu;
use crate::pane::Pane;
use luna_core::i18n::{tr, trf};
use luna_core::ops::{JobKind, JobSpec};
use luna_core::places::{self, is_inside, same_path};
use luna_core::Location;
use std::path::{Path, PathBuf};

/// Un destino; los de cada grupo van entre rayas.
#[derive(Debug, Clone, PartialEq)]
struct Dest {
    group: u8,
    label: String,
    path: PathBuf,
}

/// Los destinos que se enseñan: se miran al abrir el submenú, no en cada fotograma.
#[derive(Default)]
pub struct Dests {
    list: Vec<Dest>,
    /// Cuándo se pintaron por última vez.
    pass: u64,
}

impl LunaApp {
    /// El submenú, con lo elegido en `p`.
    pub fn transfer_menu(&self, m: &mut Menu, p: &Pane, moving: bool, acts: &mut Vec<Action>) {
        let pass = m.ui.ctx().cumulative_pass_nr();
        let mut dests = self.dests.borrow_mut();
        if dests.pass + 1 < pass {
            dests.list = self.destinations(p, &p.selected_paths());
        }
        dests.pass = pass;
        let mut group = 0;
        for d in &dests.list {
            if d.group != group {
                m.sep();
                group = d.group;
            }
            // ICO-24: el icono del sitio, como en la barra lateral, no una carpeta genérica.
            let dest = d.path.clone();
            let kf = &self.kf;
            if m.item_tip_painted(&d.label, &d.path.to_string_lossy(), &move |painter, rect, _fg| {
                let icon = crate::sidebar::place_icon(&Location::Dir(dest.clone()), kf);
                crate::lineicons::draw(painter, rect.center(), rect.width(), icon, _fg);
            }) {
                acts.push(Action::Transfer { moving, dest: d.path.clone() });
            }
        }
        m.sep();
        if m.item(tr("Elegir carpeta…"), "") {
            acts.push(Action::PickDest(moving));
        }
    }

    /// A dónde se puede llevar `sel` desde `p`: nada que no exista, ni la carpeta en la que ya
    /// está, ni lo elegido o algo de dentro, ni dos veces la misma.
    fn destinations(&self, p: &Pane, sel: &[PathBuf]) -> Vec<Dest> {
        let mut out: Vec<Dest> = Vec::new();
        let mut add = |group: u8, label: String, path: &Path| {
            let here = p.loc.dir().is_some_and(|d| same_path(d, path));
            let used = out.iter().any(|d| same_path(&d.path, path));
            if !here && !used && !sel.iter().any(|s| is_inside(path, s)) && self.reachable(path) {
                out.push(Dest { group, label, path: path.to_path_buf() });
            }
        };
        let name = |d: &Path| display_name(&Location::Dir(d.to_path_buf()), &self.kf);
        // Mientras se pinta un panel, en su sitio hay uno vacío: el otro es el que no es este.
        if let Some(d) = self.tab().panes.iter().filter(|x| x.id != p.id && x.id != 0).find_map(|x| x.loc.dir()) {
            add(1, trf("Otro panel: %1", &[&name(d)]), d);
        }
        for r in self.s.transfer_recent.iter().take(5) {
            add(2, name(Path::new(r)), Path::new(r));
        }
        let kf = &self.kf;
        add(3, tr("Carpeta personal"), &kf.home);
        let known = [
            (tr("Documentos"), &kf.documents),
            (tr("Descargas"), &kf.downloads),
            (tr("Música"), &kf.music),
            (tr("Imágenes"), &kf.pictures),
            (tr("Vídeos"), &kf.videos),
            (tr("Escritorio"), &kf.desktop),
        ];
        for (label, d) in known {
            if let Some(d) = d {
                add(3, label, d);
            }
        }
        for b in self.bookmarks.items() {
            add(4, b.label.clone().unwrap_or_else(|| name(&b.path)), &b.path);
        }
        out
    }

    /// ¿Existe? Lo de la red se da por bueno: si el equipo no contesta, mirarlo pararía Luna.
    fn reachable(&self, p: &Path) -> bool {
        self.is_network(p) || p.is_dir()
    }

    /// Lleva lo seleccionado a `dest`, y lo apunta entre los últimos destinos.
    pub fn transfer(&mut self, moving: bool, dest: PathBuf) {
        if matches!(self.pane().loc, Location::Trash | Location::Computer) {
            return;
        }
        let paths = self.pane().selected_paths();
        self.transfer_paths(moving, paths, dest);
    }

    pub fn transfer_paths(&mut self, moving: bool, paths: Vec<PathBuf>, dest: PathBuf) {
        if paths.is_empty() {
            return;
        }
        if let Some(p) = paths.iter().find(|p| is_inside(&dest, p)) {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let title = if moving { tr("Mover") } else { tr("Copiar") };
            self.errors(title, vec![trf("No se puede meter «%1» dentro de sí misma.", &[&name])]);
            return;
        }
        self.change_shared_lists(|s| places::add_transfer_recent(s, &dest));
        let what = if moving { tr("Moviendo") } else { tr("Copiando") };
        self.set_status(trf("%1 %2 elemento(s) a %3", &[&what, &paths.len().to_string(), &display_name(&Location::Dir(dest.clone()), &self.kf)]));
        self.run_job(JobSpec::new(if moving { JobKind::Move(dest) } else { JobKind::Copy(dest) }, paths));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Dialog;
    use crate::keys_tests::Win;
    use egui::{Event, Modifiers, PointerButton, Rect};

    fn labels(v: &[Dest]) -> Vec<(u8, &str)> {
        v.iter().map(|d| (d.group, d.label.as_str())).collect()
    }

    /// Luna con los lugares de siempre en la carpeta temporal.
    fn win() -> Win {
        let mut w = Win::new(&["a.txt", "sub/", "sub/dentro/", "otra/"]);
        let t = w.tmp.path().to_path_buf();
        for d in ["casa", "casa/docs", "casa/fotos", "lejos", "marcada"] {
            std::fs::create_dir_all(t.join(d)).unwrap();
        }
        let kf = &mut w.app.kf;
        *kf = luna_platform::KnownFolders { home: t.join("casa"), documents: Some(t.join(r"casa\docs")), pictures: Some(t.join(r"casa\fotos")), desktop: None, downloads: None, music: Some(t.join("no existe")), videos: None, ..kf.clone() };
        w
    }

    /// El orden y lo que se salta (MNU-31).
    #[test]
    #[cfg(windows)]
    fn los_destinos() {
        let mut w = win();
        let t = w.tmp.path().to_path_buf();
        let dir = t.join("carpeta");
        w.app.bookmarks.add(&t.join("marcada"));
        w.app.bookmarks.add(&t.join("lejos"));
        w.app.s.transfer_recent = [t.join("lejos"), t.join("ya no está"), dir.clone(), dir.join("sub"), dir.join(r"sub\dentro")].iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let p = w.app.pane();
        // Lo de siempre, y «lejos» una sola vez aunque también sea un marcador.
        let all = w.app.destinations(p, &[dir.join("a.txt")]);
        assert_eq!(labels(&all), [(2, "lejos"), (2, "sub"), (2, "dentro"), (3, "Carpeta personal"), (3, "Documentos"), (3, "Imágenes"), (4, "marcada")]);
        // Una carpeta no va dentro de sí misma.
        let sub = w.app.destinations(p, &[dir.join("sub")]);
        assert!(!labels(&sub).iter().any(|(_, l)| *l == "sub" || *l == "dentro"), "{sub:?}");
        // El otro panel, si enseña otra carpeta.
        w.app.apply(&w.ctx.clone(), Action::ToggleSplit);
        w.until("el otro panel", |a| !a.pane().loading);
        assert_eq!(w.app.destinations(w.app.pane(), &[dir.join("a.txt")]).first().map(|d| d.group), Some(2));
        w.app.apply(&w.ctx.clone(), Action::Go(Location::Dir(dir.join("otra"))));
        let other = w.app.destinations(&w.app.tab().panes[0], &[dir.join("a.txt")]);
        assert_eq!(labels(&other)[0], (1, "Otro panel: otra"));
        // Lo de la red no se mira: no hace esperar.
        assert!(w.app.reachable(Path::new(r"\\no-existe\nada")));
        assert!(!w.app.reachable(&t.join("no existe")));
    }

    fn find(seen: &[(String, Rect)], text: &str) -> Rect {
        // Los menús se pintan los últimos: «Documentos» también está en la barra lateral.
        seen.iter().rev().find(|(s, _)| s == text).unwrap_or_else(|| panic!("no está «{text}»: {seen:?}")).1
    }

    /// Abre el menú de `name` y pasa por la fila `sub`, que abre un submenú.
    fn open(w: &mut Win, name: &str, sub: &str) -> Vec<(String, Rect)> {
        w.size = egui::vec2(1100.0, 1000.0);
        w.send(vec![]);
        let at = find(&w.send(vec![]), name).center();
        w.click_with(at, PointerButton::Secondary);
        let row = find(&w.send(vec![]), sub).center();
        w.send(vec![Event::PointerMoved(row)]);
        for _ in 0..4 {
            w.send(vec![]);
        }
        w.send(vec![])
    }

    /// Desde el menú: se copia y se mueve de verdad, queda entre los últimos destinos y se
    /// puede deshacer.
    #[test]
    #[cfg(windows)]
    fn mueve_y_copia() {
        let mut w = win();
        let t = w.tmp.path().to_path_buf();
        let dir = t.join("carpeta");
        let seen = open(&mut w, "a.txt", "Copiar a");
        w.click(find(&seen, "Documentos").center());
        w.until("la copia", |a| a.jobs.is_empty());
        assert!(dir.join("a.txt").exists() && t.join(r"casa\docs\a.txt").exists());
        assert_eq!(w.app.s.transfer_recent, [t.join(r"casa\docs").to_string_lossy()]);
        let seen = open(&mut w, "a.txt", "Mover a");
        // El último destino va el primero y ya no se repite entre los lugares.
        assert!(seen.iter().filter(|(s, _)| s == "Documentos").count() == 1, "{seen:?}");
        assert!(find(&seen, "docs").top() < find(&seen, "Carpeta personal").top());
        w.click(find(&seen, "Imágenes").center());
        w.until("el traslado", |a| a.jobs.is_empty() && !a.pane().loading && a.pane().visible.len() == 2);
        assert!(!dir.join("a.txt").exists() && t.join(r"casa\fotos\a.txt").exists());
        w.press(egui::Key::Z, crate::keys_tests::CTRL);
        w.until("deshacer", |a| a.jobs.is_empty());
        assert!(dir.join("a.txt").exists());
        assert_eq!(w.app.s.transfer_recent.len(), 2);
    }

    #[test]
    #[cfg(windows)]
    fn no_se_mete_en_si_misma() {
        let mut w = win();
        let dir = w.tmp.path().join("carpeta");
        w.app.pane_mut().select_only(places::path_key(&dir.join("sub")));
        w.app.transfer(true, dir.join(r"sub\dentro"));
        assert!(matches!(&w.app.dialog, Some(Dialog::Errors { items, .. }) if items[0].contains("dentro de sí misma")));
        assert!(w.app.jobs.is_empty() && w.app.s.transfer_recent.is_empty());
        w.send(vec![]);
        w.press(egui::Key::Escape, Modifiers::NONE);
        assert!(w.app.dialog.is_none());
    }
}
