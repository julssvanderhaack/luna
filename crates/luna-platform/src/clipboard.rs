//! The system's clipboard, for files: what Luna copies can be pasted in
//! other programs and the other way round. Through the `arboard` crate:
//! `text/uri-list` on Linux (Wayland and X11), `CF_HDROP` on Windows, file
//! URLs on macOS.
//!
//! What goes out is the real path of each file, so a link is seen by other
//! programs as the file it points to, and a broken link is not seen at all.
//!
//! Whether the files were cut travels too (OPS-50, 51) where the session is
//! Wayland with the data-control protocol (wlroots compositors, niri,
//! Hyprland, KDE): `x-special/gnome-copied-files` for GNOME's file
//! managers and `application/x-kde-cutselection` for KDE's, written with
//! `wl-clipboard-rs`, which arboard itself uses there. Elsewhere (X11,
//! Windows, macOS) a cut goes out as a copy, the safe way to be wrong, and
//! only the reading of a cut from the text formats works.

use std::path::{Path, PathBuf};

pub const GNOME: &str = "x-special/gnome-copied-files";
pub const KDE_CUT: &str = "application/x-kde-cutselection";
pub const URI_LIST: &str = "text/uri-list";

/// OPS-50: `copy` or `cut`, then one URI a line, no line end at the end.
pub fn gnome_copied_files(paths: &[PathBuf], cut: bool) -> String {
    let mut out = String::from(if cut { "cut" } else { "copy" });
    for p in paths {
        out.push('\n');
        out.push_str(&luna_core::admin::url(p));
    }
    out
}

/// OPS-51: the GNOME format read back: cut or not, and its files. None if
/// the text is not that format.
pub fn read_gnome_copied_files(text: &str) -> Option<(bool, Vec<PathBuf>)> {
    let mut lines = text.lines();
    let cut = match lines.next()?.trim() {
        "cut" => true,
        "copy" => false,
        _ => return None,
    };
    Some((cut, uris_to_paths(lines)))
}

/// A `text/uri-list`: each line ended by `\r\n`.
pub fn uri_list(paths: &[PathBuf]) -> String {
    paths.iter().map(|p| luna_core::admin::url(p) + "\r\n").collect()
}

fn uris_to_paths<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for path in lines
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(luna_core::admin::from_url)
    {
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

/// OPS-51, the last way: plain text, each line a `file://` URI or a path
/// from the root that exists.
pub fn paths_in_text(text: &str, exists: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for line in text.lines().map(str::trim) {
        let path = if line.starts_with("file:") {
            luna_core::admin::from_url(line)
        } else if line.starts_with('/') {
            Some(PathBuf::from(line))
        } else {
            None
        };
        if let Some(path) = path.filter(|p| exists(p)) {
            if !out.contains(&path) {
                out.push(path);
            }
        }
    }
    out
}

/// OPS-50: the plain text: the paths, one a line.
pub fn plain_paths(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| luna_core::admin::local_part(p).to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(target_os = "linux")]
mod wayland {
    use super::*;
    use std::io::Read;
    use wl_clipboard_rs::{copy, paste};

    pub fn here() -> bool {
        std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
    }

    /// OPS-50 all at once. Served from a thread of wl-clipboard-rs until
    /// another program takes the clipboard.
    pub fn set_files(paths: &[PathBuf], cut: bool) -> bool {
        let bytes = |s: String| copy::Source::Bytes(s.into_bytes().into_boxed_slice());
        let mime = |m: &str| copy::MimeType::Specific(m.to_string());
        let mut sources = vec![
            copy::MimeSource {
                source: bytes(uri_list(paths)),
                mime_type: mime(URI_LIST),
            },
            copy::MimeSource {
                source: bytes(gnome_copied_files(paths, cut)),
                mime_type: mime(GNOME),
            },
            copy::MimeSource {
                source: bytes(plain_paths(paths)),
                mime_type: copy::MimeType::Text,
            },
        ];
        if cut {
            sources.push(copy::MimeSource {
                source: bytes("1".into()),
                mime_type: mime(KDE_CUT),
            });
        }
        let mut options = copy::Options::new();
        options.clipboard(copy::ClipboardType::Regular);
        options.copy_multi(sources).is_ok()
    }

    pub fn read(mime: &str) -> Option<String> {
        let (mut pipe, _) = paste::get_contents(paste::ClipboardType::Regular, paste::Seat::Unspecified, paste::MimeType::Specific(mime)).ok()?;
        let mut text = String::new();
        pipe.read_to_string(&mut text).ok()?;
        Some(text)
    }
}

pub struct Clipboard(arboard::Clipboard);

impl Clipboard {
    /// `None` where there is no clipboard to talk to (no desktop session).
    pub fn new() -> Option<Clipboard> {
        arboard::Clipboard::new().ok().map(Clipboard)
    }

    /// OPS-50: the files, and whether they were cut, for every program.
    pub fn set_files(&mut self, paths: &[PathBuf], cut: bool) -> bool {
        #[cfg(target_os = "linux")]
        if wayland::here() && wayland::set_files(paths, cut) {
            return true;
        }
        let _ = cut;
        self.0.set().file_list(paths).is_ok()
    }

    /// The files on the clipboard; none if it holds something else.
    pub fn files(&mut self) -> Vec<PathBuf> {
        self.files_cut().0
    }

    /// OPS-51: the files on the clipboard and whether they were cut: the
    /// GNOME format first, then the file list with KDE's mark, then plain
    /// text naming files that exist.
    pub fn files_cut(&mut self) -> (Vec<PathBuf>, bool) {
        #[cfg(target_os = "linux")]
        if wayland::here() {
            if let Some((cut, files)) = wayland::read(GNOME).as_deref().and_then(read_gnome_copied_files) {
                if !files.is_empty() {
                    return (files, cut);
                }
            }
            let files = self.0.get().file_list().unwrap_or_default();
            if !files.is_empty() {
                let cut = wayland::read(KDE_CUT).is_some_and(|t| t.trim() == "1");
                return (files, cut);
            }
        }
        let files = self.0.get().file_list().unwrap_or_default();
        if !files.is_empty() {
            return (files, false);
        }
        let text = self.0.get_text().unwrap_or_default();
        (paths_in_text(&text, &|p| p.exists()), false)
    }

    /// After a cut has been pasted (OPS-52), so it is not moved twice.
    pub fn clear(&mut self) -> bool {
        self.0.clear().is_ok()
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
    fn ops_50_51_the_gnome_format_both_ways() {
        let files = vec![PathBuf::from("/home/yo/un fichero ñ.txt"), PathBuf::from("/tmp/b")];
        let cut = gnome_copied_files(&files, true);
        assert_eq!(cut, "cut\nfile:///home/yo/un%20fichero%20%C3%B1.txt\nfile:///tmp/b");
        assert_eq!(read_gnome_copied_files(&cut), Some((true, files.clone())));
        let copy = gnome_copied_files(&files, false);
        assert!(copy.starts_with("copy\n"));
        assert_eq!(read_gnome_copied_files(&copy), Some((false, files.clone())));
        // What Nautilus writes may end with a line end; other programs' text
        // is not the format.
        assert_eq!(read_gnome_copied_files("cut\nfile:///tmp/b\n"), Some((true, vec![PathBuf::from("/tmp/b")])));
        assert_eq!(read_gnome_copied_files("file:///tmp/b"), None);
        assert_eq!(uri_list(&files), "file:///home/yo/un%20fichero%20%C3%B1.txt\r\nfile:///tmp/b\r\n");
        assert_eq!(plain_paths(&files), "/home/yo/un fichero ñ.txt\n/tmp/b");
    }

    #[test]
    fn ops_51_plain_text_names_files_that_exist() {
        let exists = |p: &Path| p != Path::new("/no/esta");
        let text = "  /tmp/a  \nfile:///tmp/b%20c\nhola\n/no/esta\n/tmp/a\nhttp://x/y";
        assert_eq!(paths_in_text(text, &exists), vec![PathBuf::from("/tmp/a"), PathBuf::from("/tmp/b c")]);
    }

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
        assert!(clip.set_files(&files, true));
        // Another connection, as another program would have.
        let mut other = Clipboard::new().unwrap();
        assert_eq!(other.files_cut(), (files.clone(), true));
        std::fs::remove_file(&files[0]).unwrap();
        std::fs::remove_dir(&files[1]).unwrap();
    }
}
