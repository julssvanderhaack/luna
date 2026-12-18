//! Pages of a PDF as pictures (THB-19, PRV-19, PRV-20). Luna 1.5.1 drew
//! them with the poppler library; here poppler's own programs do it:
//! `pdfinfo` says how many pages there are and how large, `pdftoppm` draws
//! one. Without them a PDF has no thumbnail and no preview, and nothing is
//! recorded as failed.

use crate::decode;
use crate::i18n::tr;
use crate::run::{run, Cmd, RunError};
use crate::{Cancel, Image};
use luna_core::i18n::Lang;
use std::path::Path;
use std::time::Duration;

const TIME: Duration = Duration::from_secs(30);

/// What `pdfinfo` says of a document and of one of its pages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PdfInfo {
    pub pages: u32,
    /// The page as it is seen, in points (1/72 of an inch): turned when
    /// the page says so.
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdfError {
    /// `pdfinfo` or `pdftoppm` is not installed.
    Missing(&'static str),
    /// PRV-20: it cannot be read, asks for a password or has no pages.
    Unreadable,
    Cancelled,
}

/// The command that tells about page `page` (from 1).
pub fn info_command(path: &Path, page: u32) -> Cmd {
    Cmd::new("pdfinfo").arg("-f").arg(page.to_string()).arg("-l").arg(page.to_string()).path(path)
}

/// What [`info_command`] printed. `None` with no pages or no page size.
pub fn parse_info(text: &str) -> Option<PdfInfo> {
    let (mut pages, mut size, mut turned) = (0u32, None, false);
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if key == "Pages" {
            pages = value.parse().unwrap_or(0);
        } else if key.starts_with("Page") && key.ends_with("size") {
            // «595.276 x 841.89 pts (A4)»
            let mut parts = value.split_whitespace();
            let w = parts.next().and_then(|p| p.parse::<f64>().ok());
            let h = parts.nth(1).and_then(|p| p.parse::<f64>().ok());
            size = w.zip(h);
        } else if key.starts_with("Page") && key.ends_with("rot") {
            turned = matches!(value, "90" | "270");
        }
    }
    let (w, h) = size.filter(|(w, h)| *w > 0.0 && *h > 0.0)?;
    (pages > 0).then_some(PdfInfo {
        pages,
        width: if turned { h } else { w },
        height: if turned { w } else { h },
    })
}

/// THB-19: the resolution at which the longer side of the page is 256
/// pixels.
pub fn thumb_dpi(info: &PdfInfo) -> f64 {
    72.0 * f64::from(crate::cache::SIZE) / info.width.max(info.height)
}

/// PRV-19: the resolution at which the page fills the box. A small page
/// is enlarged: it is a drawing, not a photo.
pub fn preview_dpi(info: &PdfInfo, box_w: u32, box_h: u32) -> f64 {
    72.0 * (f64::from(box_w) / info.width).min(f64::from(box_h) / info.height)
}

/// The command that draws one page (from 1) as a PNG on its output, with
/// smoothing of text and lines, which is how `pdftoppm` draws unless told
/// otherwise.
pub fn render_command(path: &Path, page: u32, dpi: f64) -> Cmd {
    Cmd::new("pdftoppm")
        .arg("-f")
        .arg(page.to_string())
        .arg("-l")
        .arg(page.to_string())
        .arg("-r")
        .arg(format!("{dpi:.2}"))
        .arg("-png")
        .arg("-singlefile")
        .path(path)
}

fn failed(e: RunError, program: &'static str) -> PdfError {
    match e {
        RunError::Missing => PdfError::Missing(program),
        RunError::Cancelled => PdfError::Cancelled,
        RunError::Timeout | RunError::Failed { .. } => PdfError::Unreadable,
    }
}

/// What the document says of itself and of page `page` (from 1).
pub fn info(path: &Path, page: u32, cancel: &Cancel) -> Result<PdfInfo, PdfError> {
    let out = run(&info_command(path, page), TIME, cancel, 1024 * 1024).map_err(|e| failed(e, "pdfinfo"))?;
    parse_info(&String::from_utf8_lossy(&out.stdout)).ok_or(PdfError::Unreadable)
}

/// Page `page` (from 1) drawn at the resolution `dpi` gives for it.
pub fn render(path: &Path, page: u32, dpi: impl Fn(&PdfInfo) -> f64, cancel: &Cancel) -> Result<(Image, PdfInfo), PdfError> {
    let info = info(path, page, cancel)?;
    if page == 0 || page > info.pages {
        return Err(PdfError::Unreadable);
    }
    // Between a postage stamp and a wall: a page of a few points would
    // otherwise ask for a resolution no machine has memory for.
    let dpi = dpi(&info).clamp(2.0, 1200.0);
    let out = run(&render_command(path, page, dpi), TIME, cancel, 512 * 1024 * 1024).map_err(|e| failed(e, "pdftoppm"))?;
    let image = decode::load_bytes(&out.stdout, u32::MAX, u32::MAX).map_err(|_| PdfError::Unreadable)?.image;
    Ok((image, info))
}

/// THB-19: the first page, 256 pixels on its longer side.
pub fn thumbnail(path: &Path, cancel: &Cancel) -> Result<Image, PdfError> {
    render(path, 1, thumb_dpi, cancel).map(|(image, _)| image)
}

/// PRV-19: what is said under a document of several pages; nothing for
/// one page. `page` counts from 1.
pub fn page_text(page: u32, pages: u32, lang: Lang) -> String {
    if pages > 1 {
        tr(lang, "Página %1 de %2  ·  RePág/AvPág para pasar")
            .replace("%1", &page.to_string())
            .replace("%2", &pages.to_string())
    } else {
        String::new()
    }
}

/// PRV-20: what is said, under the icon, of a PDF that cannot be shown.
pub fn unreadable_text(lang: Lang) -> &'static str {
    tr(lang, "No se puede mostrar (¿protegido?)")
}

/// PRV-08: the page RePág and AvPág lead to, without passing the ends.
pub fn turn_page(page: u32, pages: u32, forward: bool) -> u32 {
    if forward {
        (page + 1).min(pages.max(1))
    } else {
        page.saturating_sub(1).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    const INFO: &str = "Title:           Informe
Producer:        LibreOffice 24.2
Pages:           12
Encrypted:       no
Page    3 size:  595.276 x 841.89 pts (A4)
Page    3 rot:   0
File size:       30512 bytes
PDF version:     1.6
";

    #[test]
    fn thb_19_resolution_of_the_thumbnail() {
        let info = parse_info(INFO).unwrap();
        assert_eq!(
            info,
            PdfInfo {
                pages: 12,
                width: 595.276,
                height: 841.89
            }
        );
        // 72 × 256 / the longer side: the page comes out 256 pixels tall.
        let dpi = thumb_dpi(&info);
        assert!((dpi - 21.893).abs() < 0.001, "{dpi}");
        assert!((info.height / 72.0 * dpi - 256.0).abs() < 1e-9);
        // A page lying on its side is as wide as it was tall.
        let turned = parse_info(&INFO.replace("rot:   0", "rot:   90")).unwrap();
        assert_eq!((turned.width, turned.height), (841.89, 595.276));
        // The form without a page number, as older versions print it.
        let old = parse_info("Pages: 1\nPage size:      612 x 792 pts (letter)\nPage rot:       0\n").unwrap();
        assert_eq!(
            old,
            PdfInfo {
                pages: 1,
                width: 612.0,
                height: 792.0
            }
        );
    }

    #[test]
    fn thb_19_no_pages_or_locked_is_a_failure() {
        assert_eq!(parse_info("Pages: 0\n"), None);
        assert_eq!(parse_info("Command Line Error: Incorrect password\n"), None);
        assert_eq!(parse_info(""), None);
        // Something that is no PDF: unreadable, or the program is missing;
        // never a picture.
        let dir = TempDir::new("pdf");
        let file = dir.join("falso.pdf");
        std::fs::write(&file, b"not a pdf").unwrap();
        let r = thumbnail(&file, &Cancel::new());
        assert!(matches!(r, Err(PdfError::Unreadable | PdfError::Missing(_))), "{r:?}");
    }

    #[test]
    fn thb_19_commands() {
        let c = info_command(Path::new("/d/a b.pdf"), 3);
        assert_eq!(
            (c.program.as_str(), c.args_lossy()),
            ("pdfinfo", ["-f", "3", "-l", "3", "/d/a b.pdf"].map(String::from).to_vec())
        );
        let c = render_command(Path::new("/d/a b.pdf"), 1, 21.8934);
        assert_eq!(c.program, "pdftoppm");
        assert_eq!(c.args_lossy(), ["-f", "1", "-l", "1", "-r", "21.89", "-png", "-singlefile", "/d/a b.pdf"]);
    }

    #[test]
    fn prv_19_resolution_and_text_of_the_preview() {
        let info = PdfInfo {
            pages: 12,
            width: 595.0,
            height: 842.0,
        };
        // The height is what limits in a wide box…
        let dpi = preview_dpi(&info, 2000, 842);
        assert!((dpi - 72.0).abs() < 1e-9);
        // …and the width in a tall one. A small page is enlarged.
        let small = PdfInfo {
            pages: 1,
            width: 100.0,
            height: 100.0,
        };
        assert!((preview_dpi(&small, 400, 900) - 288.0).abs() < 1e-9);
        assert_eq!(page_text(3, 12, Lang::Es), "Página 3 de 12  ·  RePág/AvPág para pasar");
        assert_eq!(page_text(1, 1, Lang::Es), "");
        assert_eq!(unreadable_text(Lang::Es), "No se puede mostrar (¿protegido?)");
    }

    #[test]
    fn prv_08_pages_stop_at_the_ends() {
        assert_eq!(turn_page(1, 12, true), 2);
        assert_eq!(turn_page(12, 12, true), 12);
        assert_eq!(turn_page(1, 12, false), 1);
        assert_eq!(turn_page(5, 12, false), 4);
    }
}
