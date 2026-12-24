//! Los discos: cómo se llaman, montar los que no lo están (en Linux) y quitarlos.

use crate::app::{display_name, Action, LunaApp};
use crate::chores::Done;
use luna_core::format;
use luna_core::i18n::{tr, trf};
use luna_core::Location;
use luna_platform::{DiskError, Drive, DriveKind, Volume};
use std::path::{Path, PathBuf};

/// Adónde se va para ver todo lo del equipo: a la lista de sus discos o, en Linux, a la raíz.
pub fn computer() -> Location {
    luna_platform::computer_root().map_or(Location::Computer, Location::Dir)
}

/// ¿Es la raíz de Linux, de la que cuelga todo lo demás?
pub fn is_root(p: &Path) -> bool {
    luna_platform::computer_root().is_some_and(|r| r == p)
}

/// Qué es una unidad: «Disco local», «Unidad extraíble»…
pub fn drive_kind(k: DriveKind) -> String {
    match k {
        DriveKind::Removable => tr("Unidad extraíble"),
        DriveKind::Network => tr("Unidad de red"),
        DriveKind::CdRom => tr("Unidad de CD"),
        _ => tr("Disco local"),
    }
}

/// Una unidad como la nombra el Explorador: «Datos (D:)», o «Disco local (C:)» sin etiqueta. En
/// Linux, que no tiene letras, con su etiqueta o la carpeta en la que está montada.
pub fn drive_name(d: &Drive) -> String {
    if luna_platform::computer_root().is_none() {
        let letter = d.root.to_string_lossy().trim_end_matches('\\').to_string();
        let label = if d.label.is_empty() { drive_kind(d.kind) } else { d.label.clone() };
        return format!("{label} ({letter})");
    }
    // Las que monta el escritorio llevan por carpeta una ristra de cifras, si no tienen etiqueta.
    let own = !["/run/media", "/media"].iter().any(|auto| d.root.starts_with(auto));
    match d.root.file_name() {
        None => tr("Raíz"),
        Some(folder) if own && d.label.is_empty() => folder.to_string_lossy().into_owned(),
        _ => unnamed(&d.label, d.total),
    }
}

/// El nombre de un disco sin montar.
pub fn volume_name(v: &Volume) -> String {
    unnamed(&v.label, v.total)
}

/// Sin etiqueta, lo que se sabe de un disco es lo que cabe en él.
fn unnamed(label: &str, total: u64) -> String {
    if label.is_empty() { trf("Disco de %1", &[&format::size(total as i64, false)]) } else { label.to_string() }
}

/// Lo que se cuenta de algo que no ha salido bien. Cerrar la ventana del permiso no es un fallo.
fn failed(e: DiskError, status: String, name: &str) -> Done {
    match e {
        DiskError::Cancelled => Done::ok(tr("Cancelado.")),
        DiskError::Failed(why) => Done { notice: Some((format!("{status}: {name}"), vec![why])), status, ..Default::default() },
    }
}

impl LunaApp {
    /// Por dónde se entra en el equipo: «Este equipo» o, en Linux, la raíz y la carpeta personal.
    pub fn computer_places(&self) -> Vec<(String, Location)> {
        let all = computer();
        let mut v = vec![(display_name(&all, &self.kf), all)];
        if luna_platform::computer_root().is_some() {
            v.push((tr("Home"), Location::Dir(self.kf.home.clone())));
        }
        v
    }

    /// Los demás discos: en Linux, sin aquellos en los que ya se entra por la raíz y por «Home».
    pub fn other_drives(&self) -> impl Iterator<Item = &Drive> {
        self.drives.iter().filter(|d| luna_platform::computer_root().is_none() || !self.kf.home.starts_with(&d.root))
    }

    /// El disco en el que está algo: el montado más cerca.
    pub fn drive_holding(&self, path: &Path) -> Option<&Drive> {
        self.drives.iter().filter(|d| path.starts_with(&d.root)).max_by_key(|d| d.root.components().count())
    }

    /// Monta un disco y va a su carpeta. Si está cifrado, antes pide su contraseña.
    pub(crate) fn mount(&mut self, v: Volume, secret: Option<String>, new_tab: bool) {
        if v.locked && secret.is_none() {
            return self.ask_unlock(v, new_tab);
        }
        let name = volume_name(&v);
        let title = trf("Montando «%1»…", &[&name]);
        if self.busy_with(&title) {
            return;
        }
        self.chore(title, move |task| match luna_platform::mount_volume(&v.device, secret.as_deref()) {
            // Cancelado mientras tanto: queda montado, pero no se va a él.
            Ok(_) if task.is_cancelled() => Done::default(),
            Ok(path) => {
                let to = Location::Dir(path);
                Done { status: trf("Montado «%1»", &[&name]), after: Some(if new_tab { Action::GoNewTab(to) } else { Action::Go(to) }), ..Default::default() }
            }
            Err(e) => failed(e, tr("No se pudo montar"), &name),
        });
    }

    /// Quita un disco. Lo que falte por escribir puede tardar: se hace en otro hilo.
    pub(crate) fn eject(&mut self, root: PathBuf) {
        let name = self.drives.iter().find(|d| d.root == root).map_or_else(|| root.to_string_lossy().into_owned(), drive_name);
        let title = trf("Quitando «%1»…", &[&name]);
        if self.busy_with(&title) {
            return;
        }
        self.chore(title, move |_| match luna_platform::eject_drive(&root) {
            Ok(unplug) => {
                let status = if unplug { trf("Ya se puede quitar %1", &[&name]) } else { trf("Desmontado «%1»", &[&name]) };
                Done { status, after: Some(Action::Ejected(root)), ..Default::default() }
            }
            Err(e) => failed(e, tr("No se pudo expulsar"), &name),
        });
    }

    /// Los paneles que enseñaban algo del disco quitado se van de él.
    pub(crate) fn leave_drive(&mut self, root: &Path) {
        for t in 0..self.tabs.len() {
            for p in 0..self.tabs[t].panes.len() {
                if self.tabs[t].panes[p].loc.dir().is_some_and(|d| d.starts_with(root)) {
                    self.navigate(t, p, computer());
                }
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn nombres() {
        let name = |root: &str, label: &str| {
            drive_name(&Drive { root: root.into(), label: label.into(), kind: DriveKind::Fixed, total: 64_000_000_000, free: 0, filesystem: String::new() })
        };
        assert_eq!(name("/", "omarchy"), "Raíz");
        assert_eq!(name("/run/media/ana/FOTOS", "FOTOS"), "FOTOS");
        assert_eq!(name("/run/media/ana/83A9-3CDF", ""), "Disco de 64 GB");
        assert_eq!(name("/mnt/datos", ""), "datos");
    }
}
