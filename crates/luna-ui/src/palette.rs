//! La paleta de comandos (Ctrl+Mayús+P): se escribe parte de lo que se quiere hacer y se elige.
//! Solo enseña lo que se puede hacer en ese momento, con su atajo al lado para aprenderlo.

use crate::app::{display_name, Action, Dialog, LunaApp};
use crate::jump::name_job;
use crate::lineicons::{self, Icon};
use crate::sidebar::place_icon;
use crate::theme::mix;
use crate::widgets::{self, line, text_w, Look};
use egui::{pos2, vec2, Id, Key, Modifiers, Rect, Sense, Ui};
use luna_core::collate::fold;
use luna_core::i18n::{keys, tr, trf};
use luna_core::Location;
use std::path::PathBuf;

pub struct Command {
    pub name: String,
    keys: String,
    icon: Icon,
    action: Action,
    hay: String,
}

pub struct CommandPalette {
    query: String,
    all: Vec<Command>,
    shown: Vec<usize>,
    /// Lo buscado en `shown`.
    searched: Option<String>,
    current: usize,
    reveal: bool,
}

/// Todas las palabras tienen que estar en el nombre o en el atajo, en cualquier orden; primero
/// los que empiezan así, luego los que tienen una palabra que empieza así y luego los demás.
fn search(all: &[Command], query: &str) -> Vec<usize> {
    let query = fold(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut hits: Vec<(u8, usize)> = all
        .iter()
        .enumerate()
        .filter(|(_, c)| words.iter().all(|w| c.hay.contains(w)))
        .map(|(i, c)| {
            let starts = |w: &&str| c.hay.split_whitespace().any(|x| x.starts_with(*w));
            (if c.hay.starts_with(query.trim()) { 0 } else if words.iter().all(starts) { 1 } else { 2 }, i)
        })
        .collect();
    hits.sort();
    hits.into_iter().map(|(_, i)| i).collect()
}

impl CommandPalette {
    fn new(all: Vec<Command>) -> CommandPalette {
        CommandPalette { query: String::new(), shown: (0..all.len()).collect(), all, searched: None, current: 0, reveal: true }
    }

    fn find(&mut self) {
        self.shown = search(&self.all, &self.query);
        self.searched = Some(self.query.clone());
        (self.current, self.reveal) = (0, true);
    }

    #[cfg(test)]
    pub fn names(&self) -> Vec<&str> {
        self.shown.iter().map(|i| self.all[*i].name.as_str()).collect()
    }
}

impl LunaApp {
    /// Lo que se puede hacer ahora.
    fn commands(&self) -> Vec<Command> {
        let mut all: Vec<Command> = Vec::new();
        let mut add = |name: String, hint: &str, icon: Icon, action: Action| {
            let hint = keys(hint);
            all.push(Command { hay: fold(&format!("{name} {hint}")), name, keys: hint, icon, action });
        };
        let p = self.pane();
        let chosen = p.selected.len();
        let trash = p.loc == Location::Trash;
        // Donde hay archivos de verdad que cambiar.
        let files = !matches!(p.loc, Location::Trash | Location::Computer);
        let folder = p.loc.dir().is_some();

        if chosen > 0 && files {
            add(tr("Vista previa"), "Espacio", Icon::Eye, Action::Preview);
            add(tr("Abrir lo seleccionado"), "Intro", Icon::Play, Action::OpenSelected);
            add(tr("Renombrar"), "F2", Icon::Edit, Action::StartRename);
            add(tr("Copiar"), "Ctrl+C", Icon::Documents, Action::Copy);
            add(tr("Cortar"), "Ctrl+X", Icon::Documents, Action::Cut);
            add(tr("Mover a la papelera"), "Supr", Icon::Trash, Action::Trash);
            add(tr("Comprimir…"), "", Icon::Archive, Action::Pack);
        }
        if folder && self.can_paste() {
            add(tr("Pegar"), "Ctrl+V", Icon::Documents, Action::Paste(None));
        }
        if chosen > 0 || folder {
            add(tr("Copiar ruta"), "Ctrl+Mayús+C", Icon::Documents, Action::CopyPath);
            add(tr("Propiedades"), "Alt+Intro", Icon::File, Action::Properties);
        }
        if trash && !p.entries.is_empty() {
            add(tr("Vaciar papelera"), "", Icon::Trash, Action::EmptyTrash);
        }
        if files {
            add(tr("Nueva carpeta"), "Ctrl+Mayús+N", Icon::Folder, Action::NewFolder);
            add(tr("Nuevo archivo"), "", Icon::File, Action::NewFile);
        }
        add(tr("Seleccionar todo"), "Ctrl+A", Icon::Check, Action::SelectAll);
        add(tr("Invertir selección"), "Ctrl+Mayús+I", Icon::Check, Action::InvertSelection);
        add(tr("Deshacer"), "Ctrl+Z", Icon::Again, Action::Undo);
        add(tr("Rehacer"), "Ctrl+Y", Icon::Again, Action::Redo);

        add(tr("Ir a una carpeta…"), "Ctrl+P", Icon::Folder, Action::Jump);
        add(tr("Escribir la ruta"), "Ctrl+L", Icon::Edit, Action::EditPath);
        add(tr("Buscar archivos o texto"), "Ctrl+F", Icon::Search, Action::SidebarSearch);
        if !p.back.is_empty() {
            add(tr("Atrás"), "Alt+←", Icon::Left, Action::Back);
        }
        if !p.fwd.is_empty() {
            add(tr("Adelante"), "Alt+→", Icon::Right, Action::Forward);
        }
        let computer = crate::disks::computer();
        if p.loc != computer {
            add(tr("Carpeta superior"), "Alt+↑", Icon::Up, Action::Up);
        }
        add(tr("Carpeta personal"), "Alt+Inicio", Icon::Home, Action::Home);
        for (name, icon, loc) in [
            (display_name(&computer, &self.kf), place_icon(&computer, &self.kf), computer.clone()),
            (tr("Recientes"), Icon::Recent, Location::Recent),
            (tr("Destacados"), Icon::Star, Location::Starred),
            (tr("Papelera"), Icon::Trash, Location::Trash),
        ] {
            if p.loc != loc {
                add(trf("Ir a «%1»", &[&name]), "", icon, Action::Go(loc));
            }
        }
        add(tr("Conectar a un servidor…"), "", Icon::Network, Action::Network(crate::network::Command::Dialog));
        if let Some(d) = p.loc.dir() {
            add(tr("Añadir a marcadores"), "Ctrl+D", Icon::Bookmark, Action::AddBookmark(d.to_path_buf()));
        }
        add(tr("Actualizar"), "F5", Icon::Again, Action::Refresh);

        let (i, tab) = (self.cur_tab, self.tab());
        add(tr("Pestaña nueva"), "Ctrl+T", Icon::Plus, Action::NewTab);
        if tab.pinned {
            add(tr("Desfijar la pestaña"), "", Icon::Pin, Action::PinTab(i));
        } else {
            add(tr("Fijar la pestaña"), "", Icon::Pin, Action::PinTab(i));
            add(tr("Cerrar la pestaña"), "Ctrl+W", Icon::Close, Action::CloseTab(usize::MAX));
        }
        if !self.closed.is_empty() {
            add(tr("Recuperar la última pestaña cerrada"), "Ctrl+Mayús+T", Icon::Again, Action::ReopenTab);
        }
        if self.tabs.iter().enumerate().any(|(j, t)| j != i && !t.pinned) {
            add(tr("Cerrar las demás pestañas"), "", Icon::Close, Action::CloseOthers(i));
        }
        add(tr("Ventana nueva"), "Ctrl+N", Icon::Desktop, Action::NewWindow);

        add(tr("Guardar espacio de trabajo…"), "", Icon::Bookmark, Action::SaveWorkspace);
        for w in &self.workspaces {
            add(trf("Abrir el espacio de trabajo «%1»", &[&w.name]), "", Icon::Split, Action::OpenWorkspace(w.name.clone()));
        }
        for w in &self.workspaces {
            add(trf("Eliminar el espacio de trabajo «%1»", &[&w.name]), "", Icon::Trash, remove_action(&w.name));
        }

        for (m, name) in crate::topbar::view_names().iter().enumerate().filter(|(m, _)| *m as i64 != p.mode) {
            add(trf("Vista: %1", &[name]), &format!("Ctrl+{}", m + 1), lineicons::VIEWS[m], Action::SetView(m as i64));
        }
        add(if tab.panes.len() > 1 { tr("Dejar un solo panel") } else { tr("Dividir la vista") }, "F3", Icon::Split, Action::ToggleSplit);
        if let [a, b] = &tab.panes[..] {
            add(tr("Pasar al otro panel"), "F6", Icon::Split, Action::FocusOtherPane);
            if let (Some(a), Some(b)) = (local(&a.loc), local(&b.loc)) {
                add(tr("Comparar las dos carpetas"), "", Icon::Split, Action::Compare(a, b));
            }
        }
        add(if self.s.sidebar_visible { tr("Esconder la barra lateral") } else { tr("Mostrar la barra lateral") }, "F9", Icon::Sidebar, Action::ToggleSidebar);
        add(if self.s.show_hidden { tr("Esconder los archivos ocultos") } else { tr("Mostrar archivos ocultos") }, "Ctrl+H", Icon::Eye, Action::ToggleHidden);
        add(if self.s.folder_space { tr("Dejar de medir lo que ocupan las carpetas") } else { tr("Ver lo que ocupan las carpetas") }, "", Icon::Folder, Action::ToggleSpaces);
        add(tr("Iconos más grandes"), "Ctrl++", Icon::Plus, Action::Zoom(1));
        add(tr("Iconos más pequeños"), "Ctrl+−", Icon::Minus, Action::Zoom(-1));

        add(if self.terms.open { tr("Esconder el terminal") } else { tr("Mostrar el terminal") }, "F4", Icon::Terminal, Action::ToggleTerminal);
        if folder {
            add(tr("Abrir un terminal externo"), "Mayús+F4", Icon::Terminal, Action::ExternalTerminal(None));
        }
        if let Some(d) = local(&p.loc) {
            add(tr("Buscar archivos repetidos…"), "", Icon::Search, Action::Dupes(vec![d]));
        }
        add(tr("Historial de operaciones"), "", Icon::Recent, Action::OperationHistory);
        add(tr("Ramas y commits de Git"), "", Icon::Git, Action::BrowseGit);
        add(tr("Ajustes"), "Ctrl+,", Icon::Gear, Action::Settings);
        add(tr("Atajos de teclado"), "", Icon::Gear, Action::Shortcuts);
        add(tr("Acerca de Luna"), "", Icon::File, Action::About);
        add(tr("Salir"), "Ctrl+Q", Icon::Close, Action::Quit);
        all
    }

    pub fn open_palette(&mut self) {
        self.reload_workspaces();
        let all = self.commands();
        self.open_dialog(Dialog::Palette(Box::new(CommandPalette::new(all))));
    }

    /// Pinta la ventana; devuelve si sigue abierta.
    pub fn palette_dialog(&mut self, ctx: &egui::Context, w: &mut CommandPalette, acts: &mut Vec<Action>) -> bool {
        let lk = self.look();
        let size = vec2((560.0 * lk.k()).max(ctx.content_rect().width() * 0.45), 440.0 * lk.k());
        let mut go = false;
        let shown = widgets::modal_fixed(ctx, "paleta", &lk, size, &tr("Paleta de comandos"), |ui, r| {
            // Las flechas mueven la lista sin salir del campo, como en «Ir a una carpeta».
            let (step, enter) = ui.input_mut(|i| {
                let mut step = 0i64;
                for (k, n) in [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::PageDown, 10), (Key::PageUp, -10)] {
                    step += n * i.count_and_consume_key(Modifiers::NONE, k) as i64;
                }
                (step, i.consume_key(Modifiers::NONE, Key::Enter))
            });
            let (field, rest) = r.split_top_bottom_at_y(r.top() + lk.bh());
            let resp = widgets::field_at(ui, &lk, field, Id::unique("paleta-campo"), &mut w.query, &tr("Escribe lo que quieres hacer"));
            if !resp.has_focus() {
                resp.request_focus();
            }
            if w.searched.as_ref() != Some(&w.query) {
                w.find();
            }
            if step != 0 && !w.shown.is_empty() {
                w.current = (w.current as i64 + step).clamp(0, w.shown.len() as i64 - 1) as usize;
                w.reveal = true;
            }
            go = command_list(ui, &lk, rest.with_min_y(rest.top() + 10.0), w) || (enter && !w.shown.is_empty());
        });
        if go {
            if let Some(i) = w.shown.get(w.current) {
                acts.push(w.all[*i].action.clone());
            }
        }
        !go && !shown.esc
    }
}

/// Quitar un espacio de trabajo, preguntando antes.
pub fn remove_action(name: &str) -> Action {
    Action::Ask {
        title: tr("Eliminar espacio de trabajo"),
        text: trf("¿Eliminar el espacio de trabajo «%1»? Sus carpetas no se tocan.", &[name]),
        ok: tr("Eliminar"),
        then: Box::new(Action::RemoveWorkspace(name.to_string())),
    }
}

/// Una carpeta del disco, no de un servidor.
fn local(loc: &Location) -> Option<PathBuf> {
    match loc {
        Location::Dir(d) => Some(d.clone()),
        _ => None,
    }
}

/// La lista; devuelve si se ha pulsado una fila.
fn command_list(ui: &mut Ui, lk: &Look, r: Rect, w: &mut CommandPalette) -> bool {
    if w.shown.is_empty() {
        line(ui.painter(), pos2(r.left() + 12.0, r.top() + widgets::row_h(lk) * 0.5), r.width() - 24.0, &tr("Sin coincidencias"), lk.font(1.0), lk.muted);
        return false;
    }
    let reveal = std::mem::take(&mut w.reveal).then_some(w.current);
    let mut picked = None;
    widgets::rows(ui, r, Id::unique("paleta-lista"), w.shown.len(), widgets::row_h(lk), reveal, |ui, i, r| {
        let c = &w.all[w.shown[i]];
        let resp = ui.interact(r, Id::unique(("paleta", w.shown[i])), Sense::click());
        let on = i == w.current;
        let p = ui.painter();
        let rad = lk.radius.min(6.0);
        if on {
            p.rect_filled(r, rad, lk.accent);
        } else if resp.hovered() {
            p.rect_filled(r, rad, lk.raised);
        }
        let soft = if on { mix(lk.on_accent, lk.accent, 0.2) } else { lk.muted };
        let side = (lk.size * 1.1).round();
        lineicons::draw(p, pos2(r.left() + 12.0 + side * 0.5, r.center().y), side, c.icon, soft);
        let x = r.left() + 21.0 + side;
        let small = lk.font(0.92);
        let keys_w = if c.keys.is_empty() { 0.0 } else { text_w(ui, &c.keys, small.clone()) + 16.0 };
        let g = p.layout_job(name_job(lk, &c.name, &w.query, on, r.right() - 12.0 - keys_w - x));
        p.galley(pos2(x, r.center().y - g.size().y * 0.5), g, lk.fg);
        if keys_w > 0.0 {
            line(p, pos2(r.right() + 4.0 - keys_w, r.center().y), keys_w, &c.keys, small, soft);
        }
        if resp.clicked() {
            picked = Some(i);
        }
    });
    if let Some(i) = picked {
        w.current = i;
    }
    picked.is_some()
}
