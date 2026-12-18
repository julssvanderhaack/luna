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
}
