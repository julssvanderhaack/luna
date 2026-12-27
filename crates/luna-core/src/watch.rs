//! Vigilancia de carpetas (MOD-22…24) con `ReadDirectoryChangesW` (vía `notify`).
//!
//! Solo avisa de qué carpeta cambió; la espera de 180 ms (MOD-23) la hace la interfaz
//! con un temporizador único. FALLO-31: la interfaz empieza a vigilar **antes** de listar.

use crate::bg::Waker;
use crate::places::same_path;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

pub struct DirWatcher {
    watcher: Option<RecommendedWatcher>,
    /// Las carpetas que han cambiado y aún no se han recogido, sin repetir.
    changed: Arc<Mutex<Vec<PathBuf>>>,
    watched: HashMap<String, (PathBuf, usize)>,
}

impl DirWatcher {
    pub fn new(waker: Waker) -> DirWatcher {
        let changed: Arc<Mutex<Vec<PathBuf>>> = Default::default();
        let news = changed.clone();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(ev) = res else { return };
            if matches!(ev.kind, EventKind::Access(_)) {
                return;
            }
            let mut fresh = false;
            // Un cambio en X avisa a la carpeta que contiene X. Al extraer o copiar en ella llegan
            // miles seguidos: hasta que se recoja, con el primero basta.
            for dir in ev.paths.iter().filter_map(|p| p.parent()) {
                let mut news = news.lock().unwrap_or_else(PoisonError::into_inner);
                if !news.iter().any(|d| d == dir || same_path(d, dir)) {
                    news.push(dir.to_path_buf());
                    fresh = true;
                }
            }
            if fresh {
                waker();
            }
        })
        .ok();
        DirWatcher { watcher, changed, watched: HashMap::new() }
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
        std::mem::take(&mut *self.changed.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    /// Al extraer o copiar se escribe miles de veces en la misma carpeta: basta con saberlo una.
    #[test]
    fn una_rafaga_en_una_carpeta_avisa_una_vez() {
        let tmp = tempfile::tempdir().unwrap();
        let (busy, other) = (tmp.path().join("una"), tmp.path().join("otra"));
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let mut w = DirWatcher::new(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));
        for d in [&busy, &other] {
            std::fs::create_dir(d).unwrap();
            w.watch(d);
        }
        let told = || calls.load(Ordering::SeqCst);
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(20);
            while !done() {
                assert!(Instant::now() < end, "{what}: {} avisos", told());
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let burst = || (0..300).for_each(|i| std::fs::write(busy.join(format!("{i}.txt")), "x").unwrap());
        burst();
        wait("no avisa", &|| told() >= 1);
        // Lo que cambia después en otra, que llega detrás, también se sabe.
        std::fs::write(other.join("a.txt"), "x").unwrap();
        wait("no avisa de la otra", &|| told() >= 2);
        assert_eq!(told(), 2);
        let mut changed = w.drain();
        changed.sort();
        assert_eq!(changed, [other, busy.clone()]);
        // Recogido el aviso, un cambio nuevo vuelve a avisar. Escribir un archivo son varios
        // sucesos y puede llegar ahora alguno de los de antes: solo se mira que esté la carpeta.
        burst();
        wait("no vuelve a avisar", &|| told() >= 3 && w.drain().contains(&busy));
    }
}
