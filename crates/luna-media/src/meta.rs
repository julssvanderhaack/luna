//! The two questions the window asks about any media file, whatever its
//! kind: the summary for the status bar (STA-04) and the sections of
//! Properties → Metadatos (PRO-19, PRO-20). Both read the file and are
//! meant for a worker.

use crate::i18n::tr;
use crate::{av, exif, Cancel, Section};
use luna_core::i18n::Lang;
use std::path::Path;

/// PRO-03: the kinds of file whose Properties have a «Metadatos» tab.
pub fn has_metadata(mime: &str) -> bool {
    ["image/", "video/", "audio/"].iter().any(|p| mime.starts_with(p))
}

/// STA-04, PRO-44: what the status bar says of the one selected file:
/// a picture «4000 × 3000», a film «1920 × 1080 · 1:32:05», a song
/// «320 kb/s · 3:20». `None` when there is nothing to say: the date of the
/// file is shown then. The caller leaves out empty, remote, administrator
/// and unreadable files, and asks again when the date of the file changes.
pub fn brief(path: &Path, mime: &str, cancel: &Cancel) -> Option<String> {
    if mime.starts_with("image/") {
        return exif::brief(path);
    }
    let video = mime.starts_with("video/");
    if !video && !mime.starts_with("audio/") {
        return None;
    }
    let text = av::brief(&av::probe(path, cancel)?, video);
    (!text.is_empty()).then_some(text)
}

/// PRO-19, PRO-20: the sections of Metadatos. Empty when nothing can be
/// read: [`nothing_text`] is shown then.
pub fn sections(path: &Path, mime: &str, lang: Lang, cancel: &Cancel) -> Vec<Section> {
    if mime.starts_with("image/") {
        return exif::image_sections(path, lang);
    }
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    av::probe(path, cancel).map(|p| av::sections(&p, &ext, lang)).unwrap_or_default()
}

/// PRO-19: what the tab says while the file is read.
pub fn reading_text(lang: Lang) -> &'static str {
    tr(lang, "Leyendo metadatos…")
}

/// PRO-19: what the tab says when there is nothing.
pub fn nothing_text(lang: Lang) -> &'static str {
    tr(lang, "Este archivo no tiene metadatos legibles.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{png_bytes, TempDir};

    #[test]
    fn pro_03_which_files_have_the_tab() {
        assert!(has_metadata("image/png") && has_metadata("video/mp4") && has_metadata("audio/flac"));
        assert!(!has_metadata("application/pdf") && !has_metadata("text/plain") && !has_metadata("inode/directory"));
    }

    #[test]
    fn sta_04_summary_by_kind() {
        let dir = TempDir::new("meta-brief");
        let cancel = Cancel::new();
        let pic = dir.join("a.png");
        std::fs::write(&pic, png_bytes(40, 30)).unwrap();
        assert_eq!(brief(&pic, "image/png", &cancel).as_deref(), Some("40 × 30"));
        // What cannot be read gives nothing: the date is shown instead.
        let bad = dir.join("b.png");
        std::fs::write(&bad, b"no").unwrap();
        assert_eq!(brief(&bad, "image/png", &cancel), None);
        let fake = dir.join("c.mp4");
        std::fs::write(&fake, b"un texto").unwrap();
        assert_eq!(brief(&fake, "video/mp4", &cancel), None);
        assert_eq!(brief(&fake, "audio/mpeg", &cancel), None);
        // Other kinds have no summary.
        assert_eq!(brief(&pic, "application/pdf", &cancel), None);
    }

    #[test]
    fn pro_19_sections_or_nothing() {
        let dir = TempDir::new("meta-sections");
        let cancel = Cancel::new();
        let pic = dir.join("a.png");
        std::fs::write(&pic, png_bytes(40, 30)).unwrap();
        let s = sections(&pic, "image/png", Lang::Es, &cancel);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].get("Dimensiones"), Some("40 × 30 píxeles"));
        let fake = dir.join("c.mp4");
        std::fs::write(&fake, b"un texto").unwrap();
        assert!(sections(&fake, "video/mp4", Lang::Es, &cancel).is_empty());
        assert_eq!(reading_text(Lang::Es), "Leyendo metadatos…");
        assert_eq!(nothing_text(Lang::Es), "Este archivo no tiene metadatos legibles.");
        assert_eq!(nothing_text(Lang::En), "This file has no readable metadata.");
    }
}
