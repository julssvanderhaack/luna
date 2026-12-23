//! Los menús del clic derecho, en el orden de la versión en C++ (MNU-30…50): el de lo
//! seleccionado y el de la carpeta; y los submenús de orden y de grupos, que también están en
//! el menú de Luna.

use crate::app::{Action, LunaApp};
use crate::menus::Menu;
use crate::pane::Pane;
use crate::topbar::view_modes;
use luna_core::i18n::{tr, trf};
use luna_core::places;
use crate::servers::ServerCommand;
use luna_core::remote::RemoteLocation;
use luna_core::undo::Direction;
use luna_core::view::SortColumn;
use luna_core::{Entry, Location};
use luna_integrations::gpg;
use std::path::PathBuf;

impl LunaApp {
    /// El menú de lo seleccionado en `p`.
    pub fn item_menu(&self, m: &mut Menu, p: &Pane, acts: &mut Vec<Action>) {
        let sel = p.selection();
        let Some(first) = sel.first() else { return };
        let paths: Vec<PathBuf> = sel.iter().map(|e| e.path.clone()).collect();
        let one = sel.len() == 1;
        let dirs = sel.iter().filter(|e| e.is_dir).count();
        match p.loc {
            Location::Remote(_) => return self.remote_menu(m, p, &sel, &paths, acts),
            Location::Trash => return trash_items(m, acts),
            Location::Computer => return self.drive_menu(m, first, &paths, acts),
            _ => {}
        }
        if dirs == sel.len() {
            self.open_folders(m, &paths, acts);
        } else if dirs == 0 {
            self.open_files(m, &sel, &paths, acts);
        } else if m.item(tr("Abrir"), "Intro") {
            acts.push(Action::Open(paths.clone()));
        }
        if !p.loc.is_virtual() {
            crate::pictures::menu(m, &sel, acts);
        }
        self.own_actions_menu(m, &sel, acts);
        m.sep();
        if m.item(tr("Cortar"), "Ctrl+X") {
            acts.push(Action::Cut);
        }
        if m.item(tr("Copiar"), "Ctrl+C") {
            acts.push(Action::Copy);
        }
        if one && first.is_dir && m.item_if(self.can_paste(), tr("Pegar dentro"), "") {
            acts.push(Action::Paste(Some(first.path.clone())));
        }
        if m.item(tr("Copiar ruta"), "Ctrl+Mayús+C") {
            acts.push(Action::CopyPath);
        }
        if one && p.loc.is_virtual() && m.item(tr("Abrir la carpeta que lo contiene"), "") {
            acts.push(Action::ShowInFolder(first.path.clone()));
        }
        let starred = sel.iter().all(|e| places::is_starred(&self.s, &e.path));
        if m.item(if starred { tr("Quitar de destacados") } else { tr("Destacar") }, "") {
            acts.push(Action::Star(!starred));
        }
        self.tag_menu(m, &paths, acts);
        m.sep();
        m.sub(tr("Mover a"), |m| self.transfer_menu(m, p, true, acts));
        m.sub(tr("Copiar a"), |m| self.transfer_menu(m, p, false, acts));
        m.sep();
        if m.item(if one { tr("Renombrar…") } else { tr("Renombrar en lote…") }, "F2") {
            acts.push(Action::StartRename);
        }
        if m.item(tr("Mover a la papelera"), "Supr") {
            acts.push(Action::Trash);
        }
        if m.item(tr("Eliminar definitivamente"), "Mayús+Supr") {
            acts.push(Action::Delete);
        }
        m.sep();
        // Lo que crea algo en la carpeta en la que se está.
        if !p.loc.is_virtual() {
            crate::pack::items(m, &sel, acts);
            self.crypt_items(m, &sel, acts);
            if m.item(tr("Crear enlace"), "") {
                acts.push(Action::MakeLink);
            }
        }
        if one && first.is_dir && !self.bookmarks.contains(&first.path) && m.item(tr("Añadir a marcadores"), "") {
            acts.push(Action::AddBookmark(first.path.clone()));
        }
        self.git_item_menu(m, p, &sel, acts);
        m.sep();
        if cfg!(windows) && m.item_f10(tr("Más opciones de Windows")) {
            acts.push(Action::ShellMenu(paths, m.at()));
        }
        if m.item(tr("Propiedades"), "Alt+Intro") {
            acts.push(Action::Properties);
        }
    }

    /// El menú de lo seleccionado en un servidor: no hay papelera, etiquetas ni lo de Windows.
    fn remote_menu(&self, m: &mut Menu, p: &Pane, sel: &[&Entry], paths: &[PathBuf], acts: &mut Vec<Action>) {
        let Some(first) = sel.first() else { return };
        let one = sel.len() == 1;
        let dirs = sel.iter().filter(|e| e.is_dir).count();
        if m.item(tr("Abrir"), "Intro") {
            acts.push(Action::Open(paths.to_vec()));
        }
        if dirs == sel.len() {
            if m.item(tr("Abrir en pestaña nueva"), "Ctrl+Intro") {
                acts.extend(paths.iter().map(|d| Action::GoNewTab(Location::Dir(d.clone()))));
            }
            if one && m.item(tr("Abrir en el otro panel"), "") {
                acts.push(Action::GoOther(Location::Dir(first.path.clone())));
            }
            if one && self.has_ssh_terminal(&first.path) {
                self.terminal_items(m, &first.path, "", acts);
            }
        } else if one && m.item(tr("Vista previa"), "Espacio") {
            acts.push(Action::Preview);
        }
        m.sep();
        if m.item(tr("Cortar"), "Ctrl+X") {
            acts.push(Action::Cut);
        }
        if m.item(tr("Copiar"), "Ctrl+C") {
            acts.push(Action::Copy);
        }
        if one && first.is_dir && m.item_if(self.can_paste(), tr("Pegar dentro"), "") {
            acts.push(Action::Paste(Some(first.path.clone())));
        }
        if m.item(tr("Copiar ruta"), "Ctrl+Mayús+C") {
            acts.push(Action::CopyPath);
        }
        m.sep();
        m.sub(tr("Mover a"), |m| self.transfer_menu(m, p, true, acts));
        m.sub(tr("Copiar a"), |m| self.transfer_menu(m, p, false, acts));
        m.sep();
        if m.item_if(one, tr("Renombrar…"), "F2") {
            acts.push(Action::StartRename);
        }
        if m.item(tr("Eliminar definitivamente"), "Supr") {
            acts.push(Action::Delete);
        }
        if one && first.is_dir && !self.bookmarks.contains(&first.path) {
            m.sep();
            if m.item(tr("Añadir a marcadores"), "") {
                acts.push(Action::AddBookmark(first.path.clone()));
            }
        }
    }

    /// El de la carpeta de un servidor.
    fn remote_background(&self, m: &mut Menu, p: &Pane, at: &RemoteLocation, acts: &mut Vec<Action>) {
        if !at.path.is_empty() {
            if m.item(tr("Nueva carpeta"), "Ctrl+Mayús+N") {
                acts.push(Action::NewFolder);
            }
            if m.item(tr("Nuevo archivo vacío"), "") {
                acts.push(Action::NewFile);
            }
            if m.item_if(self.can_paste(), tr("Pegar"), "Ctrl+V") {
                acts.push(Action::Paste(None));
            }
            m.sep();
            let here = at.to_path();
            if self.has_ssh_terminal(&here) {
                self.terminal_items(m, &here, "F4", acts);
            }
            if m.item(tr("Copiar ruta de la carpeta"), "") {
                acts.push(Action::CopyFolderPath);
            }
        }
        if m.item(tr("Seleccionar todo"), "Ctrl+A") {
            acts.push(Action::SelectAll);
        }
        if m.item(tr("Actualizar"), "F5") {
            acts.push(Action::Refresh);
        }
        m.sep();
        m.sub(tr("Vista"), |m| view_modes(m, p.mode, acts));
        self.order_menus(m, p.mode, acts);
        if m.check(self.s.show_hidden, tr("Mostrar archivos ocultos"), "Ctrl+H") {
            acts.push(Action::ToggleHidden);
        }
        m.sep();
        if !at.path.is_empty() && !self.bookmarks.contains(&at.to_path()) && m.item(tr("Añadir carpeta a marcadores"), "Ctrl+D") {
            acts.push(Action::AddBookmark(at.to_path()));
        }
        if m.item(tr("Desconectar"), "") {
            acts.push(Action::Server(ServerCommand::Disconnect(at.server.clone())));
        }
    }

    /// Descifrar lo que esté cifrado, y cifrar; solo con GnuPG instalado (GPG-01).
    fn crypt_items(&self, m: &mut Menu, sel: &[&Entry], acts: &mut Vec<Action>) {
        if !self.has_gpg {
            return;
        }
        let locked: Vec<PathBuf> = sel.iter().filter(|e| !e.is_dir && gpg::is_encrypted(&e.path)).map(|e| e.path.clone()).collect();
        if !locked.is_empty() && m.item(tr("Descifrar aquí"), "") {
            acts.push(Action::Decrypt(locked));
        }
        if m.item(tr("Comprimir y cifrar…"), "") {
            acts.push(Action::Encrypt);
        }
    }

    /// Lo que se puede hacer con unas carpetas.
    fn open_folders(&self, m: &mut Menu, paths: &[PathBuf], acts: &mut Vec<Action>) {
        if m.item(tr("Abrir"), "Intro") {
            acts.push(Action::Open(paths.to_vec()));
        }
        if m.item(tr("Abrir en pestaña nueva"), "Ctrl+Intro") {
            acts.extend(paths.iter().map(|d| Action::GoNewTab(Location::Dir(d.clone()))));
        }
        let [dir] = paths else { return };
        if m.item(tr("Abrir en el otro panel"), "") {
            acts.push(Action::GoOther(Location::Dir(dir.clone())));
        }
        self.terminal_items(m, dir, "", acts);
        if !self.is_network(dir) && m.item(tr("Buscar duplicados…"), "") {
            acts.push(Action::Dupes(vec![dir.clone()]));
        }
    }

    /// El terminal en `dir`: el de la ventana, con su atajo.
    fn terminal_items(&self, m: &mut Menu, dir: &std::path::Path, hint: &str, acts: &mut Vec<Action>) {
        if m.item(tr("Abrir terminal aquí"), hint) {
            acts.push(Action::TerminalHere(dir.to_path_buf()));
        }
    }

    /// Lo que se puede hacer con unos archivos: abrirlos con su aplicación o con otra.
    fn open_files(&self, m: &mut Menu, sel: &[&Entry], paths: &[PathBuf], acts: &mut Vec<Action>) {
        let first = sel[0];
        let ext = |e: &Entry| e.path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        let kind = ext(first);
        let same = sel.iter().all(|e| ext(e) == kind);
        // En Linux hay que mirar cada archivo: con muchos, bastan los primeros.
        let program = sel.iter().take(if cfg!(windows) { 1 } else { 50 }).any(|e| luna_platform::runs_on_open(&e.path));
        let apps = same.then(|| self.apps_for(first, false)).flatten();
        let choices = apps.as_deref().unwrap_or_default();
        // Un programa no se abre con nada.
        let usual = choices.iter().find(|a| a.default).filter(|_| !program);
        let open = if program && !cfg!(windows) && sel.len() == 1 { tr("Ejecutar") } else { tr("Abrir") };
        if m.item(usual.map_or(open, |a| trf("Abrir con %1", &[&a.name])), "Intro") {
            acts.push(Action::Open(paths.to_vec()));
        }
        if same {
            m.sub(tr("Abrir con"), |m| {
                if apps.is_none() {
                    m.item_if(false, tr("Cargando…"), "");
                }
                for a in choices {
                    let label = if a.default { trf("%1 (predeterminada)", &[&a.name]) } else { a.name.clone() };
                    if m.item(label, "") {
                        acts.push(Action::OpenWithApp(paths.to_vec(), a.id.clone()));
                    }
                }
                m.sep();
                if m.item_if(sel.len() == 1, tr("Otra aplicación…"), "") {
                    acts.push(Action::OpenWith(first.path.clone()));
                }
            });
        }
        if cfg!(windows) && sel.len() == 1 && program && m.item(tr("Ejecutar como administrador"), "") {
            acts.push(Action::RunAsAdmin(first.path.clone()));
        }
    }

    /// Las etiquetas de colores, marcada la que tiene todo lo seleccionado.
    fn tag_menu(&self, m: &mut Menu, paths: &[PathBuf], acts: &mut Vec<Action>) {
        let tags: Vec<Option<u8>> = paths.iter().map(|p| places::tag_of(&self.s, p)).collect();
        m.sub(tr("Etiqueta"), |m| {
            for (n, name) in places::TAG_NAMES.iter().enumerate() {
                let n = n as u8;
                if m.dot(self.pal.tag(n), tags.iter().all(|t| *t == Some(n)), tr(name)) {
                    acts.push(Action::Tag(Some(n)));
                }
            }
            m.sep();
            if m.item_if(tags.iter().any(|t| t.is_some()), tr("Quitar etiqueta"), "") {
                acts.push(Action::Tag(None));
            }
        });
    }

    /// Un disco de «Este equipo»: ni se mueve, ni se borra, ni cambia de nombre desde aquí.
    fn drive_menu(&self, m: &mut Menu, first: &Entry, paths: &[PathBuf], acts: &mut Vec<Action>) {
        self.open_folders(m, paths, acts);
        m.sep();
        if m.item(tr("Copiar ruta"), "Ctrl+Mayús+C") {
            acts.push(Action::CopyPath);
        }
        if paths.len() == 1 {
            if !self.bookmarks.contains(&first.path) && m.item(tr("Añadir a marcadores"), "") {
                acts.push(Action::AddBookmark(first.path.clone()));
            }
            if self.drives.iter().any(|d| d.root == first.path && crate::sidebar::ejectable(d.kind)) && m.item(tr("Expulsar"), "") {
                acts.push(Action::Eject(first.path.clone()));
            }
        }
        m.sep();
        if cfg!(windows) && m.item_f10(tr("Más opciones de Windows")) {
            acts.push(Action::ShellMenu(paths.to_vec(), m.at()));
        }
        if m.item(tr("Propiedades"), "Alt+Intro") {
            acts.push(Action::Properties);
        }
    }

    /// El menú de la carpeta: en el hueco de la lista y en la barra de ruta.
    pub fn background_menu(&self, m: &mut Menu, p: &Pane, acts: &mut Vec<Action>) {
        if p.loc == Location::Trash {
            if m.item(tr("Vaciar papelera"), "") {
                acts.push(Action::EmptyTrash);
            }
            if m.item(tr("Actualizar"), "F5") {
                acts.push(Action::Refresh);
            }
            return;
        }
        if let Location::Remote(at) = &p.loc {
            return self.remote_background(m, p, at, acts);
        }
        self.undo_items(m, acts);
        m.sep();
        let dir = p.loc.dir();
        if let Some(d) = dir {
            if m.item(tr("Nueva carpeta"), "Ctrl+Mayús+N") {
                acts.push(Action::NewFolder);
            }
            if m.item(tr("Nuevo archivo vacío"), "") {
                acts.push(Action::NewFile);
            }
            if m.item_if(self.can_paste(), tr("Pegar"), "Ctrl+V") {
                acts.push(Action::Paste(None));
            }
            m.sep();
            self.terminal_items(m, d, "F4", acts);
            if m.item(tr("Copiar ruta de la carpeta"), "") {
                acts.push(Action::CopyFolderPath);
            }
            if !self.is_network(d) && m.item(tr("Buscar duplicados…"), "") {
                acts.push(Action::Dupes(vec![d.to_path_buf()]));
            }
            if let Some((a, b)) = self.comparable(p) {
                if m.item(tr("Comparar con el otro panel…"), "") {
                    acts.push(Action::Compare(a, b));
                }
            }
            self.git_folder_menu(m, p, acts);
        }
        if m.item(tr("Seleccionar todo"), "Ctrl+A") {
            acts.push(Action::SelectAll);
        }
        if m.item(tr("Actualizar"), "F5") {
            acts.push(Action::Refresh);
        }
        m.sep();
        m.sub(tr("Vista"), |m| view_modes(m, p.mode, acts));
        self.order_menus(m, p.mode, acts);
        if m.check(self.s.show_hidden, tr("Mostrar archivos ocultos"), "Ctrl+H") {
            acts.push(Action::ToggleHidden);
        }
        let Some(d) = dir else { return };
        m.sep();
        if !self.bookmarks.contains(d) && m.item(tr("Añadir carpeta a marcadores"), "Ctrl+D") {
            acts.push(Action::AddBookmark(d.to_path_buf()));
        }
        if cfg!(windows) && m.item_f10(tr("Más opciones de Windows")) {
            acts.push(Action::ShellMenu(vec![d.to_path_buf()], m.at()));
        }
        if m.item(tr("Propiedades de la carpeta"), "") {
            acts.push(Action::PropertiesOf(vec![d.to_path_buf()]));
        }
    }

    /// Deshacer y rehacer, con lo que harían.
    pub fn undo_items(&self, m: &mut Menu, acts: &mut Vec<Action>) {
        if m.item_if(self.undo.can_undo(), self.undo.label(Direction::Undo), "Ctrl+Z") {
            acts.push(Action::Undo);
        }
        if m.item_if(self.undo.can_redo(), self.undo.label(Direction::Redo), "Ctrl+Y") {
            acts.push(Action::Redo);
        }
    }

    /// «Ordenar por» y, en la vista de iconos, «Agrupar por».
    pub fn order_menus(&self, m: &mut Menu, mode: i64, acts: &mut Vec<Action>) {
        use SortColumn as C;
        let s = &self.s;
        m.sub(tr("Ordenar por"), |m| {
            for (c, name) in [(C::Name, tr("Nombre")), (C::Size, tr("Tamaño")), (C::Type, tr("Tipo")), (C::Modified, tr("Fecha de modificación")), (C::Attributes, tr("Atributos"))] {
                if m.pick(s.sort_column == c as i64, name, "") {
                    acts.push(Action::SortBy(c));
                }
            }
            m.sep();
            if m.check(s.sort_descending, tr("Descendente"), "") {
                acts.push(Action::SortDescending(!s.sort_descending));
            }
            if m.check(s.folders_first, tr("Carpetas primero"), "") {
                acts.push(Action::FoldersFirst(!s.folders_first));
            }
        });
        if mode == 0 {
            m.sub(tr("Agrupar por"), |m| {
                for (g, name) in [(0, tr("Sin agrupar")), (1, tr("Tipo")), (2, tr("Fecha de modificación"))] {
                    if m.pick(s.group_by == g, name, "") {
                        acts.push(Action::SetGroup(g));
                    }
                }
            });
        }
    }
}

/// Lo que hay en la papelera.
fn trash_items(m: &mut Menu, acts: &mut Vec<Action>) {
    if m.item(tr("Restaurar"), "") {
        acts.push(Action::Restore);
    }
    if m.item(tr("Eliminar definitivamente"), "") {
        acts.push(Action::DeleteFromTrash);
    }
    m.sep();
    if m.item(tr("Propiedades"), "Alt+Intro") {
        acts.push(Action::Properties);
    }
}
