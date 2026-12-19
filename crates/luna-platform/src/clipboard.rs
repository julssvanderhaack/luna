//! The system's clipboard, for files: what Luna copies can be pasted in
//! other programs and the other way round. Through the `arboard` crate:
//! `text/uri-list` on Linux (Wayland and X11), `CF_HDROP` on Windows, file
//! URLs on macOS.
//!
//! What goes out is the real path of each file, so a link is seen by other
//! programs as the file it points to, and a broken link is not seen at all.
//!
//! Not carried yet: whether the files were cut. Other programs see a cut
//! made in Luna as a copy, which is the safe way to be wrong, and Luna
//! sees theirs the same (`x-special/gnome-copied-files` and
//! `application/x-kde-cutselection` are not written or read).

use std::path::{Path, PathBuf};

pub struct Clipboard(arboard::Clipboard);

impl Clipboard {
    /// `None` where there is no clipboard to talk to (no desktop session).
    pub fn new() -> Option<Clipboard> {
        arboard::Clipboard::new().ok().map(Clipboard)
    }

    pub fn set_files(&mut self, paths: &[PathBuf]) -> bool {
        self.0.set().file_list(paths).is_ok()
    }

    /// The files on the clipboard; none if it holds something else.
    pub fn files(&mut self) -> Vec<PathBuf> {
        self.0.get().file_list().unwrap_or_default()
    }

    pub fn text(&mut self) -> Option<String> {
        self.0.get_text().ok().filter(|t| !t.is_empty())
    }

    pub fn set_text(&mut self, text: &str) -> bool {
        self.0.set_text(text).is_ok()
    }

    /// TER-19: the primary selection (what is selected, pasted with the
    /// middle button). Only Linux has one.
    pub fn set_primary(&mut self, text: &str) -> bool {
        #[cfg(target_os = "linux")]
        {
            use arboard::{LinuxClipboardKind, SetExtLinux};
            self.0.set().clipboard(LinuxClipboardKind::Primary).text(text).is_ok()
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = text;
            false
        }
    }

    pub fn primary(&mut self) -> Option<String> {
        #[cfg(target_os = "linux")]
        {
            use arboard::{GetExtLinux, LinuxClipboardKind};
            self.0.get().clipboard(LinuxClipboardKind::Primary).text().ok().filter(|t| !t.is_empty())
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }
}

/// Are both lists the same files, in any order?
pub fn same_files(a: &[PathBuf], b: &[PathBuf]) -> bool {
    a.len() == b.len() && a.iter().all(|p| b.iter().any(|q| Path::new(q) == p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_compared_without_order() {
        let p = |s: &str| PathBuf::from(s);
        assert!(same_files(&[p("/a"), p("/b")], &[p("/b"), p("/a")]));
        assert!(!same_files(&[p("/a")], &[p("/a"), p("/b")]));
        assert!(!same_files(&[p("/a"), p("/b")], &[p("/a"), p("/c")]));
    }

    /// Uses the real clipboard of the session, so it only runs when asked
    /// for (`cargo test -- --ignored`); whoever runs it puts back what
    /// there was.
    #[test]
    #[ignore]
    fn files_go_to_the_clipboard_and_come_back() {
        let mut clip = Clipboard::new().expect("a desktop session");
        let dir = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let files = vec![
            dir.join(format!("luna rs ñ {}.txt", std::process::id())),
            dir.join(format!("luna-rs-{}", std::process::id())),
        ];
        std::fs::write(&files[0], b"x").unwrap();
        std::fs::create_dir_all(&files[1]).unwrap();
        assert!(clip.set_files(&files));
        // Another connection, as another program would have.
        let mut other = Clipboard::new().unwrap();
        assert_eq!(other.files(), files);
        std::fs::remove_file(&files[0]).unwrap();
        std::fs::remove_dir(&files[1]).unwrap();
    }
}
