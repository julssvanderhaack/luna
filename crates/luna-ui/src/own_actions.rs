//! Las acciones propias (ACT): los programas de la carpeta «acciones» de los ajustes, en el
//! submenú «Acciones».

use crate::app::{Action, LunaApp, Msg};
use crate::menus::Menu;
use luna_core::i18n::tr;
use luna_core::Entry;
use luna_tools::actions::{self, UserAction};
use std::path::Path;

/// Las que valen para lo seleccionado: se leen al abrir el submenú, no en cada fotograma.
#[derive(Default)]
pub struct OwnActions {
    list: Vec<UserAction>,
    pass: u64,
}

impl LunaApp {
    pub fn own_actions_menu(&self, m: &mut Menu, sel: &[&Entry], acts: &mut Vec<Action>) {
        m.sub(tr("Acciones"), |m| {
            let pass = m.ui.ctx().cumulative_pass_nr();
            let mut own = self.own_actions.borrow_mut();
            if own.pass + 1 < pass {
                own.list = actions::load(&self.cfg_dir);
                own.list.retain(|a| a.applies_entries(sel.iter().copied()));
            }
            own.pass = pass;
            if own.list.is_empty() {
                m.item_if(false, tr("Ninguna para esto"), "");
            }
            for a in &own.list {
                if m.item(&a.name, "") {
                    acts.push(Action::RunOwn(Box::new(a.clone())));
                }
            }
            m.sep();
            if m.item(tr("Abrir la carpeta de acciones"), "") {
                acts.push(Action::OwnFolder);
            }
        });
    }

    /// La lanza con lo seleccionado. Solo dice algo si falla (ACT-08).
    pub fn run_own(&mut self, a: &UserAction) {
        let p = self.pane();
        // En un lugar virtual, en la carpeta del primero: lo decide `run_reporting`.
        let here = p.loc.dir().unwrap_or(Path::new("")).to_path_buf();
        let (tx, waker) = (self.tx.clone(), self.waker.clone());
        let started = a.run_reporting(&p.selected_paths(), &here, move |said| {
            let _ = tx.send(Msg::Status(said));
            waker();
        });
        if let Err(why) = started {
            self.set_status(why);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::keys_tests::Win;

    /// Del menú a lo que hace el programa; y si falla, se dice.
    #[test]
    #[cfg(windows)]
    fn del_menu() {
        let mut w = Win::new(&["a.txt", "sub/"]);
        let dir = w.app.cfg_dir.join("acciones");
        w.menu("sub", &["Acciones"]);
        assert!(w.sees("Ninguna para esto"));
        // La primera vez se crea la carpeta, con su ejemplo, que no sale en el menú.
        assert!(dir.join(luna_tools::actions::EXAMPLE).exists());
        w.press(egui::Key::Escape, egui::Modifiers::NONE);
        std::fs::write(dir.join("marcar.cmd"), ":: Nombre: Dejar una marca\r\n@echo hecho> marca.txt\r\n").unwrap();
        std::fs::write(dir.join("falla.cmd"), ":: Nombre: La que falla\r\n:: Tipos: *\r\n@echo no quiero 1>&2\r\n@exit /b 3\r\n").unwrap();
        w.menu("a.txt", &["Acciones"]);
        assert!(w.sees("La que falla") && !w.sees("Ninguna para esto"));
        w.pick("Dejar una marca");
        let made = w.path("marca.txt");
        w.until("la marca", |_| made.exists());
        w.menu("sub", &["Acciones"]);
        assert!(!w.sees("Dejar una marca"), "es solo para archivos");
        w.pick("La que falla");
        w.until("el aviso", |a| a.status.as_ref().is_some_and(|s| s.0 == "«La que falla» falló: no quiero"));
        w.menu("a.txt", &["Acciones"]);
        w.pick("Abrir la carpeta de acciones");
        w.until("la carpeta", |a| a.pane().loc.dir().is_some_and(|d| d.ends_with("acciones")) && !a.pane().loading);
    }
}
