//! Lo que se recuerda de las pestañas: las fijas, las que se han cerrado (Ctrl+Mayús+T), la
//! sesión que vuelve al arrancar (`session.toml`) y los espacios de trabajo, que son unas
//! pestañas con su nombre (`workspaces.toml`). De cada una se guardan sus carpetas, su vista,
//! el reparto de los paneles y si tenía el terminal a la vista; no lo que hubiera en él.

use crate::app::{Action, LunaApp, Tab};
use crate::pane::Pane;
use luna_core::collate::fold;
use luna_core::i18n::{tr, trf};
use luna_core::settings::ConfigLock;
use luna_core::Location;
use std::io;
use std::path::Path;
use toml::{Table, Value};

/// Las cerradas que se recuerdan como mucho.
const MAX_CLOSED: usize = 20;
const SESSION: &str = "session.toml";
const WORKSPACES: &str = "workspaces.toml";

#[derive(Clone, Debug, PartialEq)]
pub struct PaneState {
    pub loc: Location,
    pub mode: i64,
    /// Por dónde se ha pasado: solo para las cerradas; no se escribe.
    back: Vec<Location>,
    fwd: Vec<Location>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TabState {
    pub panes: Vec<PaneState>,
    pub active: usize,
    pub split: f32,
    pub pinned: bool,
    /// Con el terminal a la vista.
    pub terminal: bool,
}

/// Unas pestañas y cuál se ve.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub tabs: Vec<TabState>,
    pub current: usize,
}

pub struct Workspace {
    pub name: String,
    pub layout: Layout,
}

/// Una pestaña cerrada y dónde estaba.
pub struct Closed {
    state: TabState,
    at: usize,
}

impl Layout {
    fn to_table(&self) -> Table {
        let tabs = self.tabs.iter().map(|t| {
            let panes = t.panes.iter().map(|p| {
                Value::Table(Table::from_iter([("uri".to_string(), Value::String(p.loc.uri())), ("view".to_string(), Value::Integer(p.mode))]))
            });
            Value::Table(Table::from_iter([
                ("active".to_string(), Value::Integer(t.active as i64)),
                ("split".to_string(), Value::Float(((t.split as f64) * 1000.0).round() / 1000.0)),
                ("pinned".to_string(), Value::Boolean(t.pinned)),
                ("terminal".to_string(), Value::Boolean(t.terminal)),
                ("panes".to_string(), Value::Array(panes.collect())),
            ]))
        });
        Table::from_iter([("current".to_string(), Value::Integer(self.current as i64)), ("tabs".to_string(), Value::Array(tabs.collect()))])
    }

    /// Lo que no se entiende se deja fuera; sin ninguna pestaña no hay nada.
    fn from_table(t: &Table) -> Option<Layout> {
        let index = |v: Option<&Value>, n: usize| v.and_then(Value::as_integer).map_or(0, |i| i.clamp(0, n as i64 - 1) as usize);
        let flag = |t: &Table, key: &str| t.get(key).and_then(Value::as_bool).unwrap_or(false);
        let tabs: Vec<TabState> = t
            .get("tabs")?
            .as_array()?
            .iter()
            .filter_map(|t| {
                let t = t.as_table()?;
                let panes: Vec<PaneState> = t
                    .get("panes")?
                    .as_array()?
                    .iter()
                    .filter_map(|p| {
                        let loc = Location::parse(p.get("uri")?.as_str()?)?;
                        let mode = p.get("view").and_then(Value::as_integer).unwrap_or(0).clamp(0, 5);
                        Some(PaneState { loc, mode, back: Vec::new(), fwd: Vec::new() })
                    })
                    .take(2)
                    .collect();
                if panes.is_empty() {
                    return None;
                }
                let split = t.get("split").and_then(Value::as_float).filter(|s| s.is_finite()).unwrap_or(0.5).clamp(0.0, 1.0) as f32;
                Some(TabState { active: index(t.get("active"), panes.len()), split, pinned: flag(t, "pinned"), terminal: flag(t, "terminal"), panes })
            })
            .collect();
        (!tabs.is_empty()).then(|| Layout { current: index(t.get("current"), tabs.len()), tabs })
    }

    /// Solo con los paneles que valen; y cuántos se han quitado.
    fn keep(self, valid: impl Fn(&Location) -> bool) -> (Layout, usize) {
        let (mut lost, mut current) = (0, 0);
        let mut tabs = Vec::new();
        for (i, mut t) in self.tabs.into_iter().enumerate() {
            let on: Vec<bool> = t.panes.iter().map(|p| valid(&p.loc)).collect();
            lost += on.iter().filter(|ok| !**ok).count();
            t.active = on[..t.active].iter().filter(|ok| **ok).count();
            let mut on = on.into_iter();
            t.panes.retain(|_| on.next().unwrap_or(false));
            t.active = t.active.min(t.panes.len().saturating_sub(1));
            if !t.panes.is_empty() {
                // La que se veía o, si ya no está, la de antes.
                if i <= self.current {
                    current = tabs.len();
                }
                tabs.push(t);
            }
        }
        (Layout { tabs, current }, lost)
    }
}

#[cfg(test)]
impl Layout {
    /// Por dónde se había pasado no se guarda.
    pub fn forget_history(&mut self) {
        for p in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
            (p.back, p.fwd) = (Vec::new(), Vec::new());
        }
    }
}

/// Escribe aparte y renombra: un corte a mitad no deja el fichero a medias.
fn write(path: &Path, text: &str) -> io::Result<()> {
    let tmp = path.with_extension("toml.luna-tmp");
    std::fs::write(&tmp, text)?;
    luna_platform::rename_replace(&tmp, path)
}

/// Los espacios guardados. Un fichero que no se entiende es un fallo: no se escribe encima.
pub fn read_workspaces(dir: &Path) -> io::Result<Vec<Workspace>> {
    let text = match std::fs::read_to_string(dir.join(WORKSPACES)) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let table: Table = text.parse().map_err(|e: toml::de::Error| io::Error::new(io::ErrorKind::InvalidData, format!("{WORKSPACES}: {}", e.message())))?;
    let all = table.get("workspaces").and_then(Value::as_array).into_iter().flatten().filter_map(|w| {
        let w = w.as_table()?;
        Some(Workspace { name: w.get("name")?.as_str()?.to_string(), layout: Layout::from_table(w)? })
    });
    Ok(all.collect())
}

fn write_workspaces(dir: &Path, all: &[Workspace]) -> io::Result<()> {
    let all = all.iter().map(|w| {
        let mut t = w.layout.to_table();
        t.insert("name".into(), Value::String(w.name.clone()));
        Value::Table(t)
    });
    write(&dir.join(WORKSPACES), &Table::from_iter([("workspaces".to_string(), Value::Array(all.collect()))]).to_string())
}

impl LunaApp {
    fn tab_state(&self, t: &Tab) -> TabState {
        TabState {
            panes: t.panes.iter().map(|p| PaneState { loc: p.loc.clone(), mode: p.mode, back: p.back.clone(), fwd: p.fwd.clone() }).collect(),
            active: t.active,
            split: t.split,
            pinned: t.pinned,
            terminal: self.terms.is_open(t.id()),
        }
    }

    pub fn layout(&self) -> Layout {
        Layout { tabs: self.tabs.iter().map(|t| self.tab_state(t)).collect(), current: self.cur_tab }
    }

    /// Una pestaña como estaba. Su terminal se abre al verla.
    fn build_tab(&mut self, state: TabState) -> Tab {
        let panes: Vec<Pane> = state
            .panes
            .into_iter()
            .map(|p| {
                let mut pane = self.new_pane_as(crate::servers::located(p.loc), p.mode);
                (pane.back, pane.fwd) = (p.back, p.fwd);
                pane
            })
            .collect();
        let tab = Tab { panes, active: state.active, split: state.split, pinned: state.pinned };
        if state.terminal {
            self.terms.want(tab.id());
        }
        tab
    }

    /// Las pone detrás de las que haya y enseña la suya.
    pub fn add_layout(&mut self, layout: Layout) {
        let first = self.tabs.len();
        for t in layout.tabs {
            let tab = self.build_tab(t);
            self.tabs.push(tab);
        }
        let shown = self.tabs[(first + layout.current).min(self.tabs.len() - 1)].id();
        self.pinned_first();
        self.show_tab(shown);
    }

    fn show_tab(&mut self, id: u64) {
        self.cur_tab = self.tabs.iter().position(|t| t.id() == id).unwrap_or(0);
    }

    /// Las fijas van siempre delante, en su orden.
    fn pinned_first(&mut self) {
        self.tabs.sort_by_key(|t| !t.pinned);
    }

    /// ¿Sigue ahí? A la red no se le pregunta, que podría tardar.
    fn still_there(&self, loc: &Location) -> bool {
        loc.dir().is_none_or(|d| self.is_network(d) || d.is_dir())
    }

    // Fijar, cerrar y recuperar

    pub fn pin_tab(&mut self, i: usize) {
        let Some(t) = self.tabs.get_mut(i) else { return };
        t.pinned = !t.pinned;
        let shown = self.tab().id();
        // Al soltarla queda la primera de las otras.
        self.pinned_first();
        self.show_tab(shown);
        self.touch_settings();
    }

    /// Cierra una. Las fijas no; y con algo en marcha en su terminal, antes se pregunta.
    pub fn close_tab(&mut self, i: usize, ctx: &egui::Context) {
        let Some(t) = self.tabs.get(i) else { return };
        if t.pinned {
            return self.set_status(tr("La pestaña está fijada: desfíjala para cerrarla."));
        }
        if self.tabs.len() == 1 {
            return ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.close_asking(vec![t.id()]);
    }

    /// Cierra todas menos esa y las fijas.
    pub fn close_others(&mut self, i: usize) {
        let ids = self.tabs.iter().enumerate().filter(|(j, t)| *j != i && !t.pinned).map(|(_, t)| t.id()).collect();
        self.close_asking(ids);
    }

    fn close_asking(&mut self, ids: Vec<u64>) {
        if ids.iter().any(|id| self.terms.is_busy(*id)) {
            let text = tr("Hay un programa en marcha en el terminal. ¿Cerrarlo?");
            return self.confirm(tr("Cerrar la pestaña"), text, tr("Cerrar"), Action::CloseTabs(ids));
        }
        self.close_tabs(&ids);
    }

    /// Las cierra sin más; siempre queda una.
    pub fn close_tabs(&mut self, ids: &[u64]) {
        for id in ids {
            if self.tabs.len() > 1 {
                if let Some(i) = self.tabs.iter().position(|t| t.id() == *id) {
                    self.drop_tab(i);
                }
            }
        }
        self.touch_settings();
    }

    /// La quita, con sus terminales, y la apunta para recuperarla.
    fn drop_tab(&mut self, i: usize) {
        let t = self.tabs.remove(i);
        self.closed.push(Closed { state: self.tab_state(&t), at: i });
        if self.closed.len() > MAX_CLOSED {
            self.closed.remove(0);
        }
        for p in &t.panes {
            self.release(p);
        }
        self.terms.forget(t.id());
        if self.cur_tab >= self.tabs.len() || self.cur_tab > i {
            self.cur_tab = self.cur_tab.saturating_sub(1);
        }
    }

    /// La última cerrada vuelve a su sitio (Ctrl+Mayús+T). Lo que ya no existe se salta.
    pub fn reopen_tab(&mut self) {
        while let Some(Closed { state, at }) = self.closed.pop() {
            let (mut found, _) = Layout { tabs: vec![state], current: 0 }.keep(|l| self.still_there(l));
            let Some(state) = found.tabs.pop() else { continue };
            let tab = self.build_tab(state);
            let id = tab.id();
            self.tabs.insert(at.min(self.tabs.len()), tab);
            self.pinned_first();
            self.show_tab(id);
            return self.touch_settings();
        }
        self.set_status(tr("No hay pestañas cerradas que recuperar."));
    }

    // La sesión

    /// Se escribe con los ajustes, bajo su candado.
    pub fn save_session(&self) {
        // Si no se puede, quedan las carpetas de `luna.conf`.
        let _ = write(&self.cfg_dir.join(SESSION), &self.layout().to_table().to_string());
    }

    /// La sesión guardada, si es la misma de `luna.conf`: otra versión de Luna no la conoce y
    /// habría dejado aquí una vieja. Las carpetas que ya no están y las de servidores no vuelven.
    pub fn saved_session(&self) -> Option<Layout> {
        let text = std::fs::read_to_string(self.cfg_dir.join(SESSION)).ok()?;
        let layout = Layout::from_table(&text.parse().ok()?)?;
        let known = self.s.session_tabs.iter().filter_map(|u| Location::parse(u));
        if !layout.tabs.iter().map(|t| t.panes[0].loc.clone()).eq(known) {
            return None;
        }
        let (layout, _) = layout.keep(|l| !matches!(l, Location::Remote(_)) && l.dir().is_none_or(|d| d.is_dir()));
        (!layout.tabs.is_empty()).then_some(layout)
    }

    // Los espacios de trabajo

    /// Los vuelve a leer: otra ventana ha podido cambiarlos.
    pub fn reload_workspaces(&mut self) {
        if let Ok(all) = read_workspaces(&self.cfg_dir) {
            self.workspaces = all;
        }
    }

    /// Los cambia sobre lo que hay en el fichero en este momento (L01). Dice si se ha podido.
    fn change_workspaces(&mut self, change: impl FnOnce(&mut Vec<Workspace>)) -> bool {
        let done = (|| {
            let _lock = ConfigLock::take(&self.cfg_dir)?;
            let mut all = read_workspaces(&self.cfg_dir)?;
            change(&mut all);
            all.sort_by_key(|w| fold(&w.name));
            write_workspaces(&self.cfg_dir, &all)?;
            Ok::<_, io::Error>(all)
        })();
        match done {
            Ok(all) => self.workspaces = all,
            Err(e) => {
                self.errors(tr("No se pudieron guardar los espacios de trabajo"), vec![e.to_string()]);
                return false;
            }
        }
        true
    }

    pub fn find_workspace(&self, name: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| fold(&w.name) == fold(name))
    }

    /// Guarda las pestañas de ahora con ese nombre. Si ya hay uno que se llama así, pregunta.
    pub fn name_workspace(&mut self, name: String) {
        self.reload_workspaces();
        if let Some(old) = self.find_workspace(&name).map(|w| w.name.clone()) {
            let text = trf("Ya hay un espacio de trabajo «%1». ¿Cambiarlo por las pestañas de ahora?", &[&old]);
            return self.confirm(tr("Guardar espacio de trabajo"), text, tr("Reemplazar"), Action::KeepWorkspace(name));
        }
        self.keep_workspace(name);
    }

    pub fn keep_workspace(&mut self, name: String) {
        let layout = self.layout();
        let saved = Workspace { name: name.clone(), layout };
        if self.change_workspaces(|all| {
            all.retain(|w| fold(&w.name) != fold(&name));
            all.push(saved);
        }) {
            self.set_status(trf("Espacio de trabajo guardado: %1", &[&name]));
            self.workspace = Some(name);
        }
    }

    pub fn remove_workspace(&mut self, name: &str) {
        if self.change_workspaces(|all| all.retain(|w| w.name != name)) {
            self.set_status(trf("Espacio de trabajo eliminado: %1", &[name]));
            self.workspace.take_if(|w| w == name);
        }
    }

    /// Cambia las pestañas de ahora por las de un espacio; con algo en marcha en un terminal,
    /// antes se pregunta (`sure`: ya se ha hecho).
    pub fn open_workspace(&mut self, name: String, sure: bool) {
        let Some(layout) = self.find_workspace(&name).map(|w| w.layout.clone()) else { return };
        let (layout, lost) = layout.keep(|l| self.still_there(l));
        if layout.tabs.is_empty() {
            return self.set_status(tr("Ninguna de las carpetas de ese espacio de trabajo está ya."));
        }
        if !sure && self.tabs.iter().any(|t| self.terms.is_busy(t.id())) {
            let text = tr("Hay un programa en marcha en el terminal. ¿Cerrarlo?");
            return self.confirm(trf("Abrir «%1»", &[&name]), text, tr("Cerrar y abrir"), Action::LoadWorkspace(name));
        }
        let old: Vec<u64> = self.tabs.iter().map(|t| t.id()).collect();
        self.add_layout(layout);
        let shown = self.tab().id();
        // Las de antes, entre las cerradas: Ctrl+Mayús+T las devuelve empezando por la primera.
        while let Some(i) = self.tabs.iter().rposition(|t| old.contains(&t.id())) {
            self.drop_tab(i);
        }
        self.show_tab(shown);
        self.touch_settings();
        self.set_status(if lost > 0 { trf("Espacio de trabajo «%1»: hay %2 carpetas que ya no están.", &[&name, &lost.to_string()]) } else { trf("Espacio de trabajo «%1»", &[&name]) });
        self.workspace = Some(name);
    }
}
