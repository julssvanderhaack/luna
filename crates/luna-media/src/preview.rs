//! What the preview window needs before it draws anything (PRV-12 to 41):
//! which kind of preview a file gets, its picture within limits, the frame
//! of a film, and the texts under them. Text, Markdown, archives, PDF,
//! office documents and the clip of a song have modules of their own.

use crate::decode::{self, DecodeError};
use crate::i18n::tr;
use crate::run::{run, temp_name, Cmd};
use crate::{markdown, office, text, Cancel, Image};
use luna_core::i18n::Lang;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// PRV-15: what the preview shows of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// PRV-17: the icon and how many items it holds.
    Folder,
    Image,
    Pdf,
    /// Video or audio: a frame or the cover, and the data (PRV-21).
    Media,
    Office,
    /// PRV-32: its contents as a tree.
    Archive,
    Markdown,
    Text,
    /// Nothing to show but the icon of its kind, at 160 × 160.
    Icon,
}

/// PRV-31: the kinds shown as a tree of what they hold, and those that
/// are one of them inside (an EPUB, a CBZ and a JAR are zips: PRV-16).
pub fn is_archive(mime: &str) -> bool {
    const KINDS: [&str; 14] = [
        "zip",
        "x-tar",
        "x-compressed-tar",
        "x-xz-compressed-tar",
        "x-zstd-compressed-tar",
        "x-bzip2-compressed-tar",
        "x-bzip-compressed-tar",
        "x-7z-compressed",
        "vnd.rar",
        "x-rar",
        "x-cd-image",
        "java-archive",
        "vnd.debian.binary-package",
        "x-rpm",
    ];
    // What the MIME database gives as built on zip, tar or rar.
    const DERIVED: [&str; 12] = [
        "epub+zip",
        "vnd.comicbook+zip",
        "vnd.comicbook-rar",
        "x-cbz",
        "x-cbr",
        "x-cb7",
        "x-cbt",
        "vnd.android.package-archive",
        "x-xpinstall",
        "x-zip-compressed",
        "x-lzma-compressed-tar",
        "x-lzip-compressed-tar",
    ];
    mime.strip_prefix("application/")
        .is_some_and(|m| KINDS.contains(&m) || DERIVED.contains(&m) || m.ends_with("+zip"))
}

/// PRV-15, step 7.
pub fn is_markdown(mime: &str) -> bool {
    matches!(mime, "text/markdown" | "text/x-markdown")
}

/// PRV-40: plain text and what is built on it.
pub fn is_text(mime: &str) -> bool {
    // Without the MIME database to say which kinds are «text/plain
    // underneath», every `text/` kind is taken for one, and so are those
    // the cards read as text and the XML and JSON families.
    mime.starts_with("text/") || text::reads_as_text(mime) || mime.ends_with("+xml") || mime.ends_with("+json")
}

/// PRV-15: the first that applies wins. `picture` says whether the file
/// can be read as one ([`decode::can_read`]); `size` is that of the file.
pub fn kind(mime: &str, is_dir: bool, size: u64, picture: bool) -> Kind {
    if is_dir {
        Kind::Folder
    } else if mime.starts_with("image/") && picture {
        Kind::Image
    } else if mime == "application/pdf" {
        Kind::Pdf
    } else if mime.starts_with("video/") || mime.starts_with("audio/") {
        Kind::Media
    } else if office::is_office(mime) {
        // Before archives: a docx and an odt are zips.
        Kind::Office
    } else if is_archive(mime) {
        Kind::Archive
    } else if is_markdown(mime) && size <= text::TEXT_MAX {
        Kind::Markdown
    } else if is_text(mime) {
        // PRV-41: a Markdown over 512 KiB ends here too.
        Kind::Text
    } else {
        Kind::Icon
    }
}

/// The same, looking at the file itself.
pub fn kind_of(path: &Path, mime: &str) -> Kind {
    let meta = std::fs::metadata(path).ok();
    let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
    let picture = !is_dir && mime.starts_with("image/") && decode::can_read(path);
    kind(mime, is_dir, meta.map_or(0, |m| m.len()), picture)
}

/// PRV-03: the size the window opens with: 70 % of the width and 80 % of
/// the height of the window it belongs to, at least 520 × 400; with none,
/// from 1000 × 700.
pub fn window_size(owner: Option<(u32, u32)>) -> (u32, u32) {
    let (w, h) = owner.unwrap_or((1000, 700));
    ((w * 7 / 10).max(520), (h * 8 / 10).max(400))
}

/// PRV-14: the box a picture is decoded for, in pixels of the screen.
pub fn decode_box(window_w: u32, window_h: u32, scale: f32) -> (u32, u32) {
    let side = |v: u32, margin: u32| (v.saturating_sub(margin).max(64) as f32 * scale).round() as u32;
    (side(window_w, 28), side(window_h, 120))
}

/// PRV-10: the size a decoded picture is drawn at in a box: reduced to
/// fit, never enlarged.
pub fn drawn_size(image: (u32, u32), area: (u32, u32)) -> (u32, u32) {
    decode::fit(image.0, image.1, area.0, area.1)
}

/// PRV-18: the picture, turned as its EXIF data says and reduced to the
/// box if larger, and what is said under it: «W × H» of the file itself,
/// before turning.
pub fn image(path: &Path, area: (u32, u32)) -> Result<(Image, String), DecodeError> {
    let l = decode::load(path, area.0, area.1)?;
    Ok((l.image, format!("{} × {}", l.width, l.height)))
}

/// PRV-17: «1 elemento», «N elementos»: what a folder holds, hidden items
/// included.
pub fn folder_text(path: &Path, lang: Lang) -> String {
    match std::fs::read_dir(path) {
        Ok(dir) => luna_core::format::item_count(Some(dir.count() as u64), lang),
        Err(_) => String::new(),
    }
}

/// PRV-22: the command that takes a frame of a film (or the cover of a
/// song): 15 % in, no larger than the longer side of the box or 1600.
pub fn frame_command(path: &Path, out: &Path, area: (u32, u32)) -> Cmd {
    Cmd::new("ffmpegthumbnailer")
        .arg("-i")
        .path(path)
        .arg("-o")
        .path(out)
        .arg("-s")
        .arg(area.0.max(area.1).min(1600).to_string())
        .arg("-c")
        .arg("png")
        .arg("-t")
        .arg("15%")
}

/// PRV-22: how long taking the frame may last.
pub const FRAME_TIME: Duration = Duration::from_secs(15);

/// PRV-21, PRV-22: the frame, or nothing: not installed, too slow, or no
/// picture in the file; the icon then stays. The temporary file is always
/// removed.
pub fn frame(path: &Path, area: (u32, u32), cancel: &Cancel) -> Option<Image> {
    let out = temp_name(&std::env::temp_dir(), "luna-preview-", ".png");
    let ran = run(&frame_command(path, &out, area), FRAME_TIME, cancel, 1024);
    let image = ran.ok().and_then(|_| decode::load(&out, u32::MAX, u32::MAX).ok()).map(|l| l.image);
    let _ = std::fs::remove_file(&out);
    image
}

/// PRV-39: the blocks of a Markdown file; `None` when it cannot be read
/// or is not text.
pub fn markdown_blocks(path: &Path) -> Option<Vec<markdown::Block>> {
    let data = std::fs::read(path).ok()?;
    text::decode(&data, false).map(|t| markdown::parse(&t))
}

/// PRV-32: what is said while an archive is being listed.
pub fn reading_text(lang: Lang) -> &'static str {
    tr(lang, "Leyendo el contenido…")
}

/// PRV-12: the number of the request in force. Every load takes a new
/// one, and an answer is used only if its number still is the latest.
#[derive(Debug, Default)]
pub struct Requests(AtomicU64);

impl Requests {
    /// A new request: every earlier one is now stale.
    pub fn next(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn is_current(&self, request: u64) -> bool {
        self.0.load(Ordering::SeqCst) == request
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{exif_bytes, jpeg_with_exif, png_bytes, TempDir};

    const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

    #[test]
    fn prv_15_order_of_decision() {
        // 1. A folder, whatever its kind says.
        assert_eq!(kind("image/png", true, 0, true), Kind::Folder);
        // 2. A picture that can be read; one that cannot falls through.
        assert_eq!(kind("image/png", false, 10, true), Kind::Image);
        assert_eq!(kind("image/x-xcf", false, 10, false), Kind::Icon);
        // An SVG that cannot be drawn is still text.
        assert_eq!(kind("image/svg+xml", false, 10, false), Kind::Text);
        assert_eq!(kind("application/pdf", false, 10, false), Kind::Pdf);
        assert_eq!(kind("video/mp4", false, 10, false), Kind::Media);
        assert_eq!(kind("audio/flac", false, 10, false), Kind::Media);
        // 5 before 6: a docx is a zip, and is shown as a document.
        assert_eq!(kind(DOCX, false, 10, false), Kind::Office);
        assert_eq!(kind("text/rtf", false, 10, false), Kind::Office);
        assert_eq!(kind("application/zip", false, 10, false), Kind::Archive);
        // 7. Markdown up to 512 KiB; over that, plain text (PRV-41).
        assert_eq!(kind("text/markdown", false, 524_288, false), Kind::Markdown);
        assert_eq!(kind("text/markdown", false, 524_289, false), Kind::Text);
        assert_eq!(kind("text/x-python", false, 10, false), Kind::Text);
        assert_eq!(kind("application/json", false, 10, false), Kind::Text);
        assert_eq!(kind("application/octet-stream", false, 10, false), Kind::Icon);
    }

    #[test]
    fn prv_16_kinds_built_on_another() {
        for m in [
            "application/epub+zip",
            "application/vnd.comicbook+zip",
            "application/java-archive",
            "application/x-cbz",
        ] {
            assert_eq!(kind(m, false, 10, false), Kind::Archive, "{m}");
        }
    }

    #[test]
    fn prv_31_archive_kinds() {
        for m in [
            "application/zip",
            "application/x-tar",
            "application/x-compressed-tar",
            "application/x-xz-compressed-tar",
            "application/x-zstd-compressed-tar",
            "application/x-bzip2-compressed-tar",
            "application/x-bzip-compressed-tar",
            "application/x-7z-compressed",
            "application/vnd.rar",
            "application/x-rar",
            "application/x-cd-image",
            "application/java-archive",
            "application/vnd.debian.binary-package",
            "application/x-rpm",
        ] {
            assert!(is_archive(m), "{m}");
        }
        assert!(!is_archive("application/pdf") && !is_archive("text/plain") && !is_archive("application/gzip"));
    }

    #[test]
    fn prv_40_text_kinds() {
        for m in [
            "text/plain",
            "text/x-csrc",
            "application/json",
            "application/xml",
            "application/javascript",
            "application/x-shellscript",
            "application/toml",
            "application/x-yaml",
            "application/x-desktop",
            "application/sql",
        ] {
            assert!(is_text(m), "{m}");
        }
        assert!(!is_text("application/octet-stream") && !is_text("application/pdf"));
    }

    #[test]
    fn prv_15_looking_at_the_file() {
        let dir = TempDir::new("prv-kind");
        assert_eq!(kind_of(dir.path(), "inode/directory"), Kind::Folder);
        let pic = dir.join("a.png");
        std::fs::write(&pic, png_bytes(8, 8)).unwrap();
        assert_eq!(kind_of(&pic, "image/png"), Kind::Image);
        // Called a picture and not one.
        let fake = dir.join("b.png");
        std::fs::write(&fake, b"hola").unwrap();
        assert_eq!(kind_of(&fake, "image/png"), Kind::Icon);
        let md = dir.join("LEEME.md");
        std::fs::write(&md, "# Hola\n\ntexto\n").unwrap();
        assert_eq!(kind_of(&md, "text/markdown"), Kind::Markdown);
        let blocks = markdown_blocks(&md).unwrap();
        assert_eq!(blocks.len(), 2);
        assert!(matches!(&blocks[0], markdown::Block::Heading { level: 1, .. }));
    }

    #[test]
    fn prv_03_size_of_the_window() {
        assert_eq!(window_size(Some((1600, 1000))), (1120, 800));
        assert_eq!(window_size(Some((600, 400))), (520, 400));
        assert_eq!(window_size(None), (700, 560));
    }

    #[test]
    fn prv_14_box_to_decode_for() {
        assert_eq!(decode_box(1000, 700, 1.0), (972, 580));
        assert_eq!(decode_box(1000, 700, 2.0), (1944, 1160));
        // Never under 64 a side, however small the window.
        assert_eq!(decode_box(50, 100, 1.0), (64, 64));
        assert_eq!(decode_box(50, 100, 1.5), (96, 96));
    }

    #[test]
    fn prv_10_never_drawn_larger_than_decoded() {
        assert_eq!(drawn_size((400, 300), (1000, 1000)), (400, 300));
        assert_eq!(drawn_size((400, 300), (200, 200)), (200, 150));
    }

    #[test]
    fn prv_18_picture_and_its_size() {
        let dir = TempDir::new("prv-image");
        let file = dir.join("vertical.jpg");
        let o = ::exif::Field {
            tag: ::exif::Tag::Orientation,
            ifd_num: ::exif::In::PRIMARY,
            value: ::exif::Value::Short(vec![6]),
        };
        std::fs::write(&file, jpeg_with_exif(800, 400, exif_bytes(&[o]))).unwrap();
        let (img, fact) = image(&file, (300, 300)).unwrap();
        // Turned and reduced to the box…
        assert_eq!((img.width, img.height), (150, 300));
        // …and the size said is that of the file, before turning.
        assert_eq!(fact, "800 × 400");
        // A small one is not enlarged.
        let small = dir.join("chica.png");
        std::fs::write(&small, png_bytes(20, 10)).unwrap();
        assert_eq!(image(&small, (300, 300)).unwrap().0.width, 20);
    }

    #[test]
    fn prv_17_what_a_folder_holds() {
        let dir = TempDir::new("prv-folder");
        assert_eq!(folder_text(dir.path(), Lang::Es), "0 elementos");
        std::fs::write(dir.join(".oculto"), b"").unwrap();
        assert_eq!(folder_text(dir.path(), Lang::Es), "1 elemento");
        std::fs::create_dir(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("dentro"), b"").unwrap();
        // Hidden ones count; what is inside a folder does not.
        assert_eq!(folder_text(dir.path(), Lang::Es), "2 elementos");
        assert_eq!(folder_text(dir.path(), Lang::En), "2 items");
    }

    #[test]
    fn prv_22_frame_of_a_film() {
        let c = frame_command(Path::new("/v/mi vídeo.mkv"), Path::new("/tmp/luna-preview-abc123.png"), (1944, 1160));
        assert_eq!(c.program, "ffmpegthumbnailer");
        assert_eq!(
            c.args_lossy(),
            [
                "-i",
                "/v/mi vídeo.mkv",
                "-o",
                "/tmp/luna-preview-abc123.png",
                "-s",
                "1600",
                "-c",
                "png",
                "-t",
                "15%"
            ]
        );
        assert_eq!(frame_command(Path::new("a"), Path::new("b"), (300, 900)).args_lossy()[5], "900");
        assert_eq!(FRAME_TIME, Duration::from_secs(15));
        // What is no film gives no frame (and neither does a missing
        // program), and nothing is left in the temporary folder.
        let dir = TempDir::new("prv-frame");
        let file = dir.join("falso.mp4");
        std::fs::write(&file, b"no").unwrap();
        assert!(frame(&file, (300, 300), &Cancel::new()).is_none());
    }

    #[test]
    fn prv_12_only_the_latest_request_counts() {
        let r = Requests::default();
        let first = r.next();
        assert!(r.is_current(first));
        let second = r.next();
        assert!(!r.is_current(first));
        assert!(r.is_current(second));
        assert_eq!(reading_text(Lang::Es), "Leyendo el contenido…");
    }
}
