//! Watching a folder (MOD-22 to 24): inotify on Linux, ReadDirectoryChangesW
//! on Windows, FSEvents on macOS, all through the `notify` crate.

use notify::event::{EventKind, ModifyKind};
use notify::{RecursiveMode, Watcher as _};
use std::path::{Path, PathBuf};

/// Watches one folder at a time and calls back, from another thread, when
/// something in it is created, deleted, renamed or changes its permissions.
///
/// MOD-24: a file that only grows says nothing where the system tells the
/// two apart (Linux); F5 is for that. Where watching is not possible (some
/// network folders, or no watches left) it stays silent: nothing breaks,
/// the folder just has to be refreshed by hand.
pub struct Watcher {
    inner: Option<notify::RecommendedWatcher>,
    watched: Option<PathBuf>,
    /// The folders open inside it (the tree's, the columns'), each watched
    /// on its own (PAN-42).
    also: Vec<PathBuf>,
}

impl Watcher {
    pub fn new(changed: impl Fn() + Send + 'static) -> Watcher {
        Watcher::telling(changed, false)
    }

    /// One that also tells when a file of the folder is written in place
    /// (THM-12: `theme.name` is).
    pub fn of_contents(changed: impl Fn() + Send + 'static) -> Watcher {
        Watcher::telling(changed, true)
    }

    fn telling(changed: impl Fn() + Send + 'static, contents: bool) -> Watcher {
        let inner = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let tells = match &event {
                Ok(e) if contents => !matches!(e.kind, EventKind::Access(_)),
                Ok(e) => !matches!(e.kind, EventKind::Access(_) | EventKind::Modify(ModifyKind::Data(_))),
                Err(_) => true, // events were lost: better to look again
            };
            if tells {
                changed();
            }
        });
        Watcher {
            inner: inner.ok(),
            watched: None,
            also: Vec::new(),
        }
    }

    /// Watches `folder` (not what is inside its subfolders) and stops
    /// watching the one before. Says whether it is being watched.
    pub fn watch(&mut self, folder: &Path) -> bool {
        let Some(inner) = &mut self.inner else { return false };
        if let Some(old) = self.watched.take() {
            let _ = inner.unwatch(&old);
        }
        let ok = inner.watch(folder, RecursiveMode::NonRecursive).is_ok();
        if ok {
            self.watched = Some(folder.to_owned());
        }
        ok
    }

    /// PAN-42: watches these folders too (not what is inside theirs), and
    /// no longer those open before that are not among them. The folder of
    /// `watch` is left as it is.
    pub fn watch_also(&mut self, folders: &[PathBuf]) {
        let Some(inner) = &mut self.inner else { return };
        let main = self.watched.as_deref();
        for old in self.also.iter().filter(|o| !folders.contains(o)) {
            if Some(old.as_path()) != main {
                let _ = inner.unwatch(old);
            }
        }
        self.also.retain(|o| folders.contains(o));
        for folder in folders {
            if !self.also.contains(folder) && Some(folder.as_path()) != main && inner.watch(folder, RecursiveMode::NonRecursive).is_ok() {
                self.also.push(folder.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};
    use std::time::Duration;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-watch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // The real path: on macOS the temporary folder is behind a link.
        std::fs::canonicalize(&d).unwrap()
    }

    fn told(rx: &Receiver<()>, wait: Duration) -> bool {
        let got = rx.recv_timeout(wait).is_ok();
        while rx.try_recv().is_ok() {} // one change may tell several times
        got
    }

    #[test]
    fn thm_12_a_file_written_in_place_tells_the_one_that_asks_for_it() {
        let d = temp("contents");
        std::fs::write(d.join("theme.name"), "uno").unwrap();
        let (tx, rx) = channel();
        let mut w = Watcher::of_contents(move || {
            let _ = tx.send(());
        });
        assert!(w.watch(&d));
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(d.join("theme.name"), "dos").unwrap();
        assert!(told(&rx, Duration::from_secs(5)));
    }

    #[test]
    fn mod_22_changes_in_the_folder_tell() {
        let d = temp("tell");
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::write(d.join("a.txt"), b"a").unwrap();
        let (tx, rx) = channel();
        let mut w = Watcher::new(move || {
            let _ = tx.send(());
        });
        if !w.watch(&d) {
            return; // a system with no watches to give
        }
        std::thread::sleep(Duration::from_millis(200));
        while rx.try_recv().is_ok() {}
        let long = Duration::from_secs(5);

        std::fs::write(d.join("nuevo.txt"), b"x").unwrap();
        assert!(told(&rx, long), "creating a file");
        std::thread::sleep(Duration::from_millis(300));
        while rx.try_recv().is_ok() {}
        std::fs::rename(d.join("nuevo.txt"), d.join("otro.txt")).unwrap();
        assert!(told(&rx, long), "renaming it");
        std::thread::sleep(Duration::from_millis(300));
        while rx.try_recv().is_ok() {}
        std::fs::remove_file(d.join("otro.txt")).unwrap();
        assert!(told(&rx, long), "deleting it");
        std::thread::sleep(Duration::from_millis(300));
        while rx.try_recv().is_ok() {}

        // Listing the folder and its subfolders, as Luna does after each
        // change, must not count as one, or it would never stop.
        #[cfg(target_os = "linux")]
        {
            let _ = std::fs::read_dir(&d).unwrap().count();
            let _ = std::fs::read_dir(d.join("sub")).unwrap().count();
            let _ = std::fs::read(d.join("a.txt")).unwrap();
            assert!(!told(&rx, Duration::from_millis(500)), "reading is not a change");
        }

        // Another folder: the first one is no longer watched.
        let other = temp("tell-other");
        assert!(w.watch(&other));
        std::thread::sleep(Duration::from_millis(200));
        std::fs::write(d.join("tarde.txt"), b"x").unwrap();
        assert!(!told(&rx, Duration::from_millis(500)), "the old folder is silent");
        std::fs::write(other.join("b.txt"), b"x").unwrap();
        assert!(told(&rx, long), "the new one tells");
        drop(w);
        std::fs::remove_dir_all(&d).unwrap();
        std::fs::remove_dir_all(&other).unwrap();
    }

    #[test]
    fn pan_42_the_open_subfolders_tell_too() {
        let d = temp("also");
        for sub in ["uno", "dos"] {
            std::fs::create_dir(d.join(sub)).unwrap();
        }
        let (tx, rx) = channel();
        let mut w = Watcher::new(move || {
            let _ = tx.send(());
        });
        if !w.watch(&d) {
            return; // a system with no watches to give
        }
        let long = Duration::from_secs(5);
        let quiet = Duration::from_millis(500);
        // Not open: a change inside says nothing.
        std::thread::sleep(Duration::from_millis(200));
        while rx.try_recv().is_ok() {}
        std::fs::write(d.join("uno").join("a"), b"x").unwrap();
        assert!(!told(&rx, quiet), "a closed subfolder is silent");
        // Open: it tells.
        w.watch_also(&[d.join("uno"), d.join("dos")]);
        std::thread::sleep(Duration::from_millis(200));
        std::fs::write(d.join("uno").join("b"), b"x").unwrap();
        assert!(told(&rx, long), "an open one tells");
        std::fs::write(d.join("dos").join("c"), b"x").unwrap();
        assert!(told(&rx, long), "both do");
        // Closed again: silent; the folder itself still tells.
        w.watch_also(&[d.join("dos")]);
        std::thread::sleep(Duration::from_millis(200));
        while rx.try_recv().is_ok() {}
        std::fs::write(d.join("uno").join("d"), b"x").unwrap();
        assert!(!told(&rx, quiet), "closed again");
        std::fs::write(d.join("e"), b"x").unwrap();
        assert!(told(&rx, long), "the folder itself");
        drop(w);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
