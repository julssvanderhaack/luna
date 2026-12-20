//! Vigilancia de carpetas (MOD-22…24) con `ReadDirectoryChangesW` (vía `notify`).
//!
//! Solo avisa de qué carpeta cambió; la espera de 180 ms (MOD-23) la hace la interfaz
//! con un temporizador único. FALLO-31: la interfaz empieza a vigilar **antes** de listar.

use crate::bg::Waker;
use crossbeam_channel::{unbounded, Receiver, Sender};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct DirWatcher {
    watcher: Option<RecommendedWatcher>,
    rx: Receiver<PathBuf>,
    watched: HashMap<String, (PathBuf, usize)>,
}

impl DirWatcher {
    pub fn new(waker: Waker) -> DirWatcher {
        let (tx, rx): (Sender<PathBuf>, Receiver<PathBuf>) = unbounded();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(ev) = res else { return };
            if matches!(ev.kind, EventKind::Access(_)) {
                return;
            }
            for p in ev.paths {
                // Un cambio en X avisa a la carpeta que contiene X.
                if let Some(parent) = p.parent() {
                    let _ = tx.send(parent.to_path_buf());
                }
            }
            waker();
        })
        .ok();
        DirWatcher { watcher, rx, watched: HashMap::new() }
    }

    /// Empieza a vigilar `dir` (con recuento: varios paneles pueden mirar la misma).
    pub fn watch(&mut self, dir: &Path) {
        let k = crate::places::path_key(dir);
        if let Some(e) = self.watched.get_mut(&k) {
            e.1 += 1;
            return;
        }
        if let Some(w) = &mut self.watcher {
            if w.watch(dir, RecursiveMode::NonRecursive).is_ok() {
                self.watched.insert(k, (dir.to_path_buf(), 1));
            }
        }
    }

    pub fn unwatch(&mut self, dir: &Path) {
        let k = crate::places::path_key(dir);
        let remove = match self.watched.get_mut(&k) {
            Some(e) => {
                e.1 -= 1;
                e.1 == 0
            }
            None => false,
        };
        if remove {
            if let Some((p, _)) = self.watched.remove(&k) {
                if let Some(w) = &mut self.watcher {
                    let _ = w.unwatch(&p);
                }
            }
        }
    }

    /// Carpetas que han cambiado desde la última llamada (sin repetir).
    pub fn drain(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        while let Ok(p) = self.rx.try_recv() {
            if !out.iter().any(|q| crate::places::same_path(q, &p)) {
                out.push(p);
            }
        }
        out
    }
}
