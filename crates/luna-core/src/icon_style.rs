//! The icon styles (ICO-01) without a window: which drawing and colour each
//! kind of file gets (ICO-19, ICO-20), the Nerd Font glyphs of style 1
//! (ICO-21), and the measures of the tiles of the icon view in the style
//! «como Files» (TIL-01 to TIL-03, TIL-12, PAN-35). Painting them is the
//! window's (`luna-ui/src/ui_look.rs`).

use crate::group::Class;
use crate::theme::{Rgb, Theme};
use crate::Entry;
use chrono::{Local, TimeZone};
use std::path::Path;

/// ICO-01: `look/iconStyle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// The system's icon theme.
    Theme,
    /// Nerd Font glyphs, coloured with the palette.
    Glyphs,
    /// Line drawings, as Files (Folio) has them.
    Lines,
}

impl Style {
    pub const KEY: &'static str = "look/iconStyle";

    pub fn from_setting(v: i64) -> Style {
        match v {
            1 => Style::Glyphs,
            2 => Style::Lines,
            _ => Style::Theme,
        }
    }
}

/// ICO-20: the name of the drawing of a class of file (the «kind» of
/// `src/lineicons.cpp`). The classes are those of GRP-02, which follow the
/// same table.
pub fn kind_name(class: Class) -> &'static str {
    match class {
        Class::Folders => "folder",
        Class::Pictures => "pictures",
        Class::Videos => "videos",
        Class::Music => "music",
        Class::Documents => "documents",
        Class::Spreadsheets => "spreadsheet",
        Class::Presentations => "presentation",
        Class::Code => "code",
        Class::Archives => "archive",
        Class::DiskImages => "disc",
        Class::Packages => "package",
        Class::Programs => "executable",
        Class::Fonts => "font",
        Class::Databases => "database",
        Class::Other => "file",
    }
}

/// ICO-11: in styles 1 and 2 a `text/*` file its owner may run is drawn as
/// a program. The MIME type the icon is chosen by.
pub fn icon_mime(e: &Entry, mime: &str) -> String {
    if !e.is_dir && e.executable() && mime.starts_with("text/") {
        "application/x-shellscript".to_string()
    } else {
        mime.to_string()
    }
}

/// ICO-19, TIL-10: the colour of a class on a tile.
pub fn kind_color(class: Class, t: &Theme) -> Rgb {
    match class {
        Class::Packages | Class::DiskImages => t.yellow,
        Class::Archives | Class::Presentations | Class::Databases => t.orange,
        Class::Spreadsheets => t.green,
        Class::Documents => t.blue,
        Class::Code => t.cyan,
        Class::Pictures | Class::Music => t.magenta,
        Class::Videos | Class::Programs => t.red,
        _ => t.fg_dim,
    }
}

/// ICO-19: outside the tiles, folders in the accent and files in the dimmer
/// text colour.
pub fn line_color(class: Class, t: &Theme) -> Rgb {
    if class == Class::Folders {
        t.accent
    } else {
        t.fg_dim
    }
}

/// A colour of the palette, by its role (ICO-21).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Accent,
    Fg,
    FgDim,
    Red,
    Yellow,
    Green,
    Cyan,
    Blue,
    Magenta,
    Orange,
}

impl Role {
    pub fn rgb(self, t: &Theme) -> Rgb {
        match self {
            Role::Accent => t.accent,
            Role::Fg => t.fg,
            Role::FgDim => t.fg_dim,
            Role::Red => t.red,
            Role::Yellow => t.yellow,
            Role::Green => t.green,
            Role::Cyan => t.cyan,
            Role::Blue => t.blue,
            Role::Magenta => t.magenta,
            Role::Orange => t.orange,
        }
    }
}

/// ICO-21: the exact matches. `a/` stands for `application/`, `t/` for `text/`.
const GLYPHS: &[(&str, u32, Role)] = &[
    ("inode/directory", 0xF07B, Role::Accent),
    ("a/pdf", 0xF1C1, Role::Red),
    ("a/zip", 0xF1C6, Role::Yellow),
    ("a/x-tar", 0xF1C6, Role::Yellow),
    ("a/x-7z-compressed", 0xF1C6, Role::Yellow),
    ("a/x-rar", 0xF1C6, Role::Yellow),
    ("a/vnd.rar", 0xF1C6, Role::Yellow),
    ("a/gzip", 0xF1C6, Role::Yellow),
    ("a/x-compressed-tar", 0xF1C6, Role::Yellow),
    ("a/x-xz-compressed-tar", 0xF1C6, Role::Yellow),
    ("a/x-zstd-compressed-tar", 0xF1C6, Role::Yellow),
    ("a/x-bzip2", 0xF1C6, Role::Yellow),
    ("a/x-shellscript", 0xF120, Role::Green),
    ("a/x-executable", 0xF013, Role::Green),
    ("a/vnd.appimage", 0xF013, Role::Green),
    ("a/x-sharedlib", 0xF013, Role::FgDim),
    ("a/x-iso9660-image", 0xF0A0, Role::Yellow),
    ("a/x-cd-image", 0xF0A0, Role::Yellow),
    ("a/json", 0xE60B, Role::Yellow),
    ("a/javascript", 0xE74E, Role::Yellow),
    ("t/javascript", 0xE74E, Role::Yellow),
    ("t/x-python", 0xE606, Role::Blue),
    ("t/x-python3", 0xE606, Role::Blue),
    ("t/x-csrc", 0xE61E, Role::Blue),
    ("t/x-chdr", 0xE61E, Role::Magenta),
    ("t/x-c++src", 0xE61D, Role::Blue),
    ("t/x-c++hdr", 0xE61D, Role::Magenta),
    ("t/rust", 0xE7A8, Role::Orange),
    ("t/x-rust", 0xE7A8, Role::Orange),
    ("t/html", 0xE736, Role::Orange),
    ("t/css", 0xE749, Role::Blue),
    ("t/markdown", 0xE73E, Role::Fg),
    ("t/x-lua", 0xE620, Role::Blue),
    ("t/x-go", 0xE626, Role::Cyan),
    ("t/x-java", 0xE738, Role::Red),
    ("a/x-desktop", 0xF135, Role::Accent),
    ("t/x-makefile", 0xF085, Role::FgDim),
    ("a/vnd.oasis.opendocument.text", 0xF1C2, Role::Blue),
    ("a/vnd.openxmlformats-officedocument.wordprocessingml.document", 0xF1C2, Role::Blue),
    ("a/msword", 0xF1C2, Role::Blue),
    ("a/vnd.oasis.opendocument.spreadsheet", 0xF1C3, Role::Green),
    ("a/vnd.openxmlformats-officedocument.spreadsheetml.sheet", 0xF1C3, Role::Green),
    ("a/vnd.ms-excel", 0xF1C3, Role::Green),
    ("t/csv", 0xF1C3, Role::Green),
    ("a/vnd.oasis.opendocument.presentation", 0xF1C4, Role::Orange),
    ("a/vnd.openxmlformats-officedocument.presentationml.presentation", 0xF1C4, Role::Orange),
    ("a/vnd.ms-powerpoint", 0xF1C4, Role::Orange),
    ("inode/symlink", 0xF0C1, Role::Red),
    ("a/x-bittorrent", 0xF019, Role::Cyan),
    ("a/vnd.flatpak.ref", 0xF187, Role::Accent),
];

/// ICO-21: the Nerd Font glyph of a MIME type and its colour.
pub fn glyph(mime: &str) -> (char, Role) {
    let short = if let Some(rest) = mime.strip_prefix("application/") {
        format!("a/{rest}")
    } else if let Some(rest) = mime.strip_prefix("text/") {
        format!("t/{rest}")
    } else {
        mime.to_string()
    };
    let (code, role) = if let Some(&(_, code, role)) = GLYPHS.iter().find(|g| g.0 == short) {
        (code, role)
    } else if mime.starts_with("image/") {
        (0xF1C5, Role::Magenta)
    } else if mime.starts_with("video/") {
        (0xF1C8, Role::Orange)
    } else if mime.starts_with("audio/") {
        (0xF1C7, Role::Cyan)
    } else if mime.starts_with("font/") || mime.contains("font") {
        (0xF031, Role::Fg)
    } else if mime.starts_with("text/") || mime.contains("xml") || mime.contains("yaml") || mime.contains("toml") {
        (0xF0F6, Role::Fg)
    } else {
        (0xF016, Role::FgDim)
    };
    (char::from_u32(code).unwrap_or('?'), role)
}

/// ICO-21: the glyph fills 82 % of the icon's height, at least 6 px.
pub fn glyph_px(icon: f32) -> f32 {
    (icon * 0.82).max(6.0)
}

/// THM-24: the family of the glyphs among those installed: of the names
/// with «Nerd Font» and without «Propo», in alphabetical order, the first
/// with «Mono»; if none has it, the last one found.
pub fn nerd_family<'a>(families: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut names: Vec<&str> = families.into_iter().filter(|f| f.contains("Nerd Font") && !f.contains("Propo")).collect();
    names.sort_unstable();
    names.dedup();
    names.iter().find(|f| f.contains("Mono")).or(names.last()).map(|f| f.to_string())
}

// ---- tiles (style 2 in the icon view)

/// What is laid out above and between the parts of a tile, in px (the
/// `kArtTop`, `kArtGap` and `kDetailGap` of Luna 1.5.1).
pub const ART_TOP: f32 = 10.0;
pub const ART_GAP: f32 = 9.0;
pub const DETAIL_GAP: f32 = 2.0;

/// TIL-01: the box of the drawing for an icon of side `s`: round(4s/3) × s.
pub fn art_size(s: f32) -> (f32, f32) {
    ((s * 4.0 / 3.0).round(), s)
}

/// TIL-02, PAN-35: the cell of a tile, with `line` the height of a line of
/// name and `detail` that of the detail line.
pub fn cell_size(s: f32, line: f32, detail: f32) -> (f32, f32) {
    let (w, h) = art_size(s);
    (
        ((w * 1.4).round() + 8.0).max(152.0),
        ART_TOP + h + ART_GAP + 2.0 * line + DETAIL_GAP + detail + 26.0,
    )
}

/// TIL-13: the item inside its cell: as wide as the drawing, the name or a
/// short detail (19 average characters), whatever arrives later; as high as
/// all of it. Never more than the cell.
pub fn item_size(s: f32, cell: (f32, f32), name_w: f32, lines: usize, line: f32, char_w: f32, detail: f32) -> (f32, f32) {
    let (w, h) = art_size(s);
    let wide = w.max(name_w).max((char_w * 19.0).min(cell.0 - 14.0));
    let high = 2.0 + ART_TOP + h + ART_GAP + lines as f32 * line + DETAIL_GAP + detail + 4.0;
    ((wide + 14.0).min(cell.0 - 6.0), high.min(cell.1))
}

/// TIL-03: the detail size is 88 % of the name's, never under 6 pt (8 px).
pub fn detail_px(text_px: f32) -> f32 {
    (text_px * 0.88).max(8.0)
}

/// TIL-12: the extension on the badge of a tile: after the last dot, in
/// capitals, up to 4 characters. None for a dot file, a trailing dot, an
/// extension longer than 10 or one with something not a letter, a digit,
/// `+`, `-` or `_`.
pub fn badge(name: &str) -> Option<String> {
    let dot = name.rfind('.')?;
    let ext = &name[dot + 1..];
    if dot == 0 || ext.is_empty() || ext.chars().count() > 10 {
        return None;
    }
    if !ext.chars().all(|c| c.is_alphanumeric() || matches!(c, '+' | '-' | '_')) {
        return None;
    }
    Some(ext.chars().take(4).collect::<String>().to_uppercase())
}

/// TIL-03: the date under a file's tile, dd/MM/yy (always eight
/// characters). Empty for a time before 1970 or unknown.
pub fn short_date(mtime: i64) -> String {
    if mtime <= 0 {
        return String::new();
    }
    Local
        .timestamp_opt(mtime, 0)
        .single()
        .map(|d| d.format("%d/%m/%y").to_string())
        .unwrap_or_default()
}

/// TIL-04: the outline of a folder in the box `(x, y, w, h)` of the
/// drawing (already the folder's proportions), as SVG path data in pixels,
/// and the y where its body starts under the tab.
pub fn folder_outline(x: f32, y: f32, w: f32, h: f32, radius: f32) -> (String, f32) {
    let tab_h = h * 0.075;
    let tab_w = w * 0.34;
    let slope = tab_h * 1.1;
    let rad = radius.min(tab_h).min(w / 6.0);
    let (x1, x2, y1, y2, yb) = (x, x + w, y, y + h, y + tab_h);
    if rad <= 0.0 {
        let d = format!("M{x1} {y1}L{} {y1}L{} {yb}L{x2} {yb}L{x2} {y2}L{x1} {y2}Z", x1 + tab_w, x1 + tab_w + slope);
        return (d, yb);
    }
    let d = format!(
        "M{x1} {}Q{x1} {y1} {} {y1}L{} {y1}Q{} {y1} {} {}Q{} {yb} {} {yb}L{} {yb}Q{x2} {yb} {x2} {}L{x2} {}Q{x2} {y2} {} {y2}L{} {y2}Q{x1} {y2} {x1} {}Z",
        y1 + rad,
        x1 + rad,
        x1 + tab_w - rad,
        x1 + tab_w,
        x1 + tab_w + slope * 0.5,
        y1 + tab_h * 0.5,
        x1 + tab_w + slope,
        x1 + tab_w + slope + rad,
        x2 - rad,
        yb + rad,
        y2 - rad,
        x2 - rad,
        x1 + rad,
        y2 - rad,
    );
    (d, yb)
}

/// TIL-04: the folder's box inside the box of the drawing: as wide as it
/// can be in a folder's proportions (high = 0.74 wide), centred, 1 px in.
/// `(x, y, w, h)`.
pub fn folder_box(art: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    let (ax, ay, aw, ah) = art;
    let w = aw.min(ah / 0.74);
    let h = w * 0.74;
    (ax + (aw - w) / 2.0 + 1.0, ay + (ah - h) / 2.0 + 1.0, w - 2.0, h - 2.0)
}

/// TIL-04: the roundness of the folder: 0 with no roundness, else
/// min(R + 2, 6 % of the width) (the outline limits it further).
pub fn folder_radius(r: u8, w: f32) -> f32 {
    if r == 0 {
        0.0
    } else {
        (r as f32 + 2.0).min(w * 0.06)
    }
}

/// TIL-05, TIL-08: the corners of a tile or a picture: 0 with no
/// roundness, else min(R + 2, 12 % of its shorter side).
pub fn tile_radius(r: u8, side: f32) -> f32 {
    if r == 0 {
        0.0
    } else {
        (r as f32 + 2.0).min(side * 0.12)
    }
}

// ---- places and special folders (ICO-23, ICO-24)

/// ICO-23: the kind of a special folder, only by its exact path: one of
/// the user's folders (`xdg`, kind and path, as the sidebar has them; the
/// ones that are the home itself are not special), `~/Projects`,
/// `~/Dropbox` and the trash's files (`trash-full` when it has `items`).
pub fn special_kind(path: &Path, home: Option<&Path>, xdg: &[(&'static str, &Path)], trash: Option<&Path>, items: Option<u64>) -> Option<&'static str> {
    if trash == Some(path) {
        return Some(if items.unwrap_or(0) > 0 { "trash-full" } else { "trash" });
    }
    if let Some(home) = home {
        if path == home {
            return Some("home");
        }
        if path == home.join("Projects") {
            return Some("projects");
        }
        if path == home.join("Dropbox") {
            return Some("dropbox");
        }
    }
    xdg.iter().find(|(_, p)| *p == path && Some(*p) != home).map(|(kind, _)| *kind)
}

/// ICO-24: the names of the icon theme for a place, in the order they are
/// tried (style 0); `folder` for what the table does not name.
pub fn place_theme_names(kind: &str) -> &'static [&'static str] {
    match kind {
        "home" => &["user-home", "folder-home", "go-home"],
        "desktop" => &["user-desktop", "folder-desktop"],
        "documents" => &["folder-documents"],
        "downloads" => &["folder-download", "folder-downloads"],
        "music" => &["folder-music"],
        "pictures" => &["folder-pictures", "folder-images"],
        "videos" => &["folder-videos", "folder-video"],
        "trash" => &["user-trash", "trash-empty"],
        "trash-full" => &["user-trash-full", "user-trash"],
        "drive" => &["drive-harddisk", "drive-harddisk-system"],
        "root" => &["drive-harddisk-system", "drive-harddisk"],
        "usb" => &["drive-removable-media-usb", "drive-removable-media", "media-removable"],
        "projects" => &["folder-development", "folder-code", "folder-projects", "folder"],
        "dropbox" => &["folder-dropbox", "dropbox", "folder"],
        "network" => &["network-workgroup", "folder-remote"],
        "recent" => &["document-open-recent", "folder-recent"],
        "starred" => &["starred", "emblem-favorite", "folder"],
        _ => &["folder"],
    }
}

/// ICO-24: the Nerd Font glyph of a place (style 1, in the accent);
/// a folder's for what the table does not name.
pub fn place_glyph(kind: &str) -> char {
    let code = match kind {
        "home" => 0xF015,
        "desktop" => 0xF108,
        "documents" => 0xF15C,
        "downloads" => 0xF019,
        "music" => 0xF001,
        "pictures" => 0xF03E,
        "videos" => 0xF03D,
        "trash" | "trash-full" => 0xF1F8,
        "drive" | "root" => 0xF0A0,
        "usb" => 0xF287,
        "projects" => 0xF121,
        "dropbox" => 0xF16B,
        "network" => 0xF0E8,
        "recent" => 0xF017,
        "starred" => 0xF005,
        _ => 0xF07B,
    };
    char::from_u32(code).unwrap_or('?')
}

/// ICO-10, TIL-11: the red disc of «no read permission» over the icon
/// whose box is `(x, y, w, h)`: its left, top and diameter. On an icon,
/// max(7, 42 % of the height) in the lower right corner; on a tile, 30 %
/// of the height from 10 to 30 px, sticking out by a fifth.
pub fn unreadable_disc(icon: (f32, f32, f32, f32), tile: bool) -> (f32, f32, f32) {
    let (x, y, w, h) = icon;
    if tile {
        let d = (h * 0.3).clamp(10.0, 30.0);
        (x + w - d * 0.8, y + h - d * 0.8, d)
    } else {
        let d = (h * 0.42).max(7.0);
        (x + w - d, y + h - d, d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// ICO-23: only exact paths, the home's own folders not twice.
    #[test]
    fn ico_23_special_folders_by_exact_path() {
        let home = Path::new("/home/ana");
        let docs = Path::new("/home/ana/Documentos");
        let xdg = [("documents", docs), ("desktop", home)];
        let trash = Path::new("/home/ana/.local/share/Trash/files");
        let kind = |p: &str, items| special_kind(Path::new(p), Some(home), &xdg, Some(trash), items);
        assert_eq!(kind("/home/ana", None), Some("home"), "the desktop that is the home is the home");
        assert_eq!(kind("/home/ana/Documentos", None), Some("documents"));
        assert_eq!(kind("/home/ana/Documentos/sub", None), None);
        assert_eq!(kind("/home/ana/Projects", None), Some("projects"));
        assert_eq!(kind("/home/ana/Dropbox", None), Some("dropbox"));
        assert_eq!(kind("/home/ana/.local/share/Trash/files", Some(0)), Some("trash"));
        assert_eq!(kind("/home/ana/.local/share/Trash/files", Some(3)), Some("trash-full"));
        assert_eq!(kind("/home/otra/Projects", None), None);
        assert_eq!(special_kind(Path::new("/x"), None, &[], None, None), None);
    }

    /// ICO-24: the table of names and glyphs, with the folder for the rest.
    #[test]
    fn ico_24_place_names_and_glyphs() {
        assert_eq!(place_theme_names("home")[0], "user-home");
        assert_eq!(place_theme_names("trash-full"), ["user-trash-full", "user-trash"]);
        assert_eq!(place_theme_names("root")[0], "drive-harddisk-system");
        assert_eq!(*place_theme_names("projects").last().unwrap(), "folder");
        assert_eq!(place_theme_names("lo-que-sea"), ["folder"]);
        assert_eq!(place_glyph("home"), '\u{F015}');
        assert_eq!(place_glyph("trash-full"), place_glyph("trash"));
        assert_eq!(place_glyph("lo-que-sea"), '\u{F07B}');
    }

    /// ICO-10, TIL-11: where the disc goes and how big it is.
    #[test]
    fn ico_10_til_11_the_disc() {
        // A 48 px icon: 20.16 px in its corner.
        let (x, y, d) = unreadable_disc((0.0, 0.0, 48.0, 48.0), false);
        assert!((d - 20.16).abs() < 0.01 && (x + d - 48.0).abs() < 0.01 && (y + d - 48.0).abs() < 0.01);
        assert_eq!(unreadable_disc((0.0, 0.0, 12.0, 12.0), false).2, 7.0);
        // A tile 96 high: 28.8, a fifth of it outside.
        let (x, y, d) = unreadable_disc((0.0, 0.0, 128.0, 96.0), true);
        assert!((d - 28.8).abs() < 0.01 && (x + d - 128.0 - d * 0.2).abs() < 0.01 && (y + d - 96.0 - d * 0.2).abs() < 0.01);
        assert_eq!(unreadable_disc((0.0, 0.0, 10.0, 10.0), true).2, 10.0);
        assert_eq!(unreadable_disc((0.0, 0.0, 300.0, 300.0), true).2, 30.0);
    }

    fn kind_of(mime: &str) -> &'static str {
        kind_name(Class::of_mime(mime))
    }

    /// ICO-20, in its order, with one example of each rule and list.
    #[test]
    fn ico_20_the_kind_of_each_mime() {
        let cases = [
            ("inode/directory", "folder"),
            ("image/png", "pictures"),
            ("image/svg+xml", "pictures"),
            ("video/mp4", "videos"),
            ("audio/flac", "music"),
            ("font/ttf", "font"),
            ("application/x-font-ttf", "font"),
            ("application/pdf", "documents"),
            ("text/rtf", "documents"),
            ("text/markdown", "documents"),
            ("text/x-log", "documents"),
            ("text/csv", "spreadsheet"),
            ("application/vnd.oasis.opendocument.spreadsheet", "spreadsheet"),
            ("application/vnd.ms-powerpoint", "presentation"),
            ("application/vnd.sqlite3", "database"),
            ("application/x-rpm", "package"),
            ("application/vnd.appimage", "package"),
            ("application/x-iso9660-image", "disc"),
            ("application/x-cue", "disc"),
            ("application/zip", "archive"),
            ("application/java-archive", "archive"),
            ("application/x-executable", "executable"),
            ("application/x-shellscript", "executable"),
            ("application/x-desktop", "executable"),
            ("application/json", "code"),
            ("text/html", "code"),
            ("application/sql", "code"),
            ("text/x-csrc", "code"),
            ("text/rust", "code"),
            ("application/x-perl-script", "code"),
            ("application/x-source", "code"),
            ("text/plain", "documents"),
            ("application/octet-stream", "file"),
            ("inode/symlink", "file"),
        ];
        for (mime, kind) in cases {
            assert_eq!(kind_of(mime), kind, "{mime}");
        }
    }

    /// ICO-19, TIL-10: the colours of the tiles, by kind, and those outside them.
    #[test]
    fn ico_19_colours_by_kind() {
        let t = crate::theme::find(&crate::theme::builtin(), "Indra");
        let of = |mime: &str| kind_color(Class::of_mime(mime), &t);
        assert_eq!(of("application/x-rpm"), t.yellow);
        assert_eq!(of("application/x-cd-image"), t.yellow);
        assert_eq!(of("application/zip"), t.orange);
        assert_eq!(of("application/vnd.ms-powerpoint"), t.orange);
        assert_eq!(of("application/x-sqlite3"), t.orange);
        assert_eq!(of("text/csv"), t.green);
        assert_eq!(of("application/pdf"), t.blue);
        assert_eq!(of("text/x-python"), t.cyan);
        assert_eq!(of("image/jpeg"), t.magenta);
        assert_eq!(of("audio/ogg"), t.magenta);
        assert_eq!(of("video/webm"), t.red);
        assert_eq!(of("application/x-executable"), t.red);
        assert_eq!(of("font/otf"), t.fg_dim);
        assert_eq!(of("application/octet-stream"), t.fg_dim);
        assert_eq!(line_color(Class::Folders, &t), t.accent);
        assert_eq!(line_color(Class::Pictures, &t), t.fg_dim);
    }

    /// ICO-11: a text its owner may run is a program in styles 1 and 2.
    #[test]
    fn ico_11_scripts_by_their_permission() {
        let mut e = Entry::read(Path::new("/no-existe/hola.txt"));
        e.broken = false;
        e.mode = 0o100644;
        assert_eq!(icon_mime(&e, "text/plain"), "text/plain");
        e.mode = 0o100755;
        assert_eq!(icon_mime(&e, "text/plain"), "application/x-shellscript");
        assert_eq!(icon_mime(&e, "image/png"), "image/png");
        assert_eq!(kind_of(&icon_mime(&e, "text/plain")), "executable");
        e.is_dir = true;
        assert_eq!(icon_mime(&e, "text/plain"), "text/plain");
    }

    /// ICO-21: exact matches first, then the families, then the plain page.
    #[test]
    fn ico_21_glyphs() {
        let g = |m: &str| {
            let (ch, role) = glyph(m);
            (ch as u32, role)
        };
        assert_eq!(g("inode/directory"), (0xF07B, Role::Accent));
        assert_eq!(g("application/pdf"), (0xF1C1, Role::Red));
        assert_eq!(g("application/x-xz-compressed-tar"), (0xF1C6, Role::Yellow));
        assert_eq!(g("text/x-chdr"), (0xE61E, Role::Magenta));
        assert_eq!(g("text/x-c++src"), (0xE61D, Role::Blue));
        assert_eq!(g("text/rust"), (0xE7A8, Role::Orange));
        assert_eq!(g("text/csv"), (0xF1C3, Role::Green));
        assert_eq!(g("application/vnd.flatpak.ref"), (0xF187, Role::Accent));
        assert_eq!(g("image/png"), (0xF1C5, Role::Magenta));
        assert_eq!(g("video/mp4"), (0xF1C8, Role::Orange));
        assert_eq!(g("audio/mpeg"), (0xF1C7, Role::Cyan));
        assert_eq!(g("font/woff2"), (0xF031, Role::Fg));
        assert_eq!(g("text/plain"), (0xF0F6, Role::Fg));
        assert_eq!(g("application/x-yaml"), (0xF0F6, Role::Fg));
        assert_eq!(g("application/octet-stream"), (0xF016, Role::FgDim));
        assert_eq!((glyph_px(64.0), glyph_px(4.0)), (64.0 * 0.82, 6.0));
    }

    /// THM-24: the glyph font among the installed families.
    #[test]
    fn thm_24_the_nerd_font() {
        let some = [
            "Noto Sans",
            "JetBrainsMono Nerd Font Propo",
            "Hack Nerd Font",
            "JetBrainsMono Nerd Font Mono",
            "CaskaydiaMono Nerd Font",
        ];
        assert_eq!(nerd_family(some).as_deref(), Some("CaskaydiaMono Nerd Font"));
        assert_eq!(nerd_family(["Symbols Nerd Font", "Hack Nerd Font"]).as_deref(), Some("Symbols Nerd Font"));
        assert_eq!(nerd_family(["Noto Sans", "Inter"]), None);
        assert_eq!(nerd_family(["X Nerd Font Propo"]), None);
    }

    /// TIL-01, TIL-02, PAN-35: the box and the cell for each icon size.
    #[test]
    fn til_01_02_tile_sizes() {
        let boxes: Vec<(f32, f32)> = [32.0, 48.0, 64.0, 96.0, 128.0, 192.0].map(art_size).to_vec();
        assert_eq!(boxes, [(43.0, 32.0), (64.0, 48.0), (85.0, 64.0), (128.0, 96.0), (171.0, 128.0), (256.0, 192.0)]);
        // With lines of 17 px and a detail line of 15: 10 + h + 9 + 34 + 2 + 15 + 26.
        let cells: Vec<(f32, f32)> = [32.0, 48.0, 64.0, 96.0, 128.0, 192.0].map(|s| cell_size(s, 17.0, 15.0)).to_vec();
        assert_eq!(
            cells,
            [(152.0, 128.0), (152.0, 144.0), (152.0, 160.0), (187.0, 192.0), (247.0, 224.0), (366.0, 288.0)]
        );
        // TIL-13: the item never passes its cell, and keeps room for the detail.
        let cell = cell_size(64.0, 17.0, 15.0);
        assert_eq!(
            item_size(64.0, cell, 30.0, 1, 17.0, 3.0, 15.0),
            (99.0, 2.0 + 10.0 + 64.0 + 9.0 + 17.0 + 2.0 + 15.0 + 4.0)
        );
        assert_eq!(item_size(64.0, cell, 900.0, 2, 17.0, 3.0, 15.0).0, cell.0 - 6.0);
        // Room for «3,9 MB · 12/12/26» even before it is known.
        assert_eq!(item_size(64.0, cell, 10.0, 1, 17.0, 6.0, 15.0).0, 6.0 * 19.0 + 14.0);
        assert_eq!((detail_px(12.0), detail_px(6.0)), (12.0 * 0.88, 8.0));
    }

    /// TIL-12, with the examples of the requirement.
    #[test]
    fn til_12_the_badge() {
        assert_eq!(badge("copia.tar.gz").as_deref(), Some("GZ"));
        assert_eq!(badge("x.AppImage").as_deref(), Some("APPI"));
        assert_eq!(badge("foto.jpeg").as_deref(), Some("JPEG"));
        assert_eq!(badge("a.c++").as_deref(), Some("C++"));
        for none in [".bashrc", "Makefile", "raro.", "1. Introducción al tema", "a.muylargaextension"] {
            assert_eq!(badge(none), None, "{none}");
        }
    }

    #[test]
    fn til_03_short_date() {
        assert_eq!(short_date(0), "");
        let d = short_date(1_700_000_000);
        assert_eq!(d.len(), 8);
        assert!(d.ends_with("/23"), "{d}");
    }

    /// TIL-04: the folder in its box, and its outline.
    #[test]
    fn til_04_the_folder() {
        // 128 × 96: as wide as the box, 0.74 of it high, 1 px in.
        let (x, y, w, h) = folder_box((0.0, 0.0, 128.0, 96.0));
        assert!((w - 126.0).abs() < 0.01 && (h - (128.0 * 0.74 - 2.0)).abs() < 0.01);
        assert!((x - 1.0).abs() < 0.01 && (y - (96.0 - 128.0 * 0.74) / 2.0 - 1.0).abs() < 0.01);
        // A box too narrow: the height decides.
        let (_, _, w, h) = folder_box((0.0, 0.0, 40.0, 96.0));
        assert!((w - 38.0).abs() < 0.01 && (h - (40.0 * 0.74 - 2.0)).abs() < 0.01);
        assert_eq!(folder_radius(0, 100.0), 0.0);
        assert_eq!(folder_radius(6, 100.0), 6.0);
        assert_eq!(folder_radius(16, 100.0), 6.0);
        let (square, yb) = folder_outline(0.0, 0.0, 100.0, 74.0, 0.0);
        assert!(square.starts_with("M0 0L34 0") && square.ends_with('Z'), "{square}");
        assert!((yb - 74.0 * 0.075).abs() < 0.001);
        let (round, _) = folder_outline(0.0, 0.0, 100.0, 74.0, 6.0);
        assert_eq!(round.matches('Q').count(), 6);
        assert_eq!((tile_radius(0, 64.0), tile_radius(6, 100.0)), (0.0, 8.0));
        assert!((tile_radius(6, 40.0) - 4.8).abs() < 0.001);
    }
}
