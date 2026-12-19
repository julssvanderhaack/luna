//! The interface font: the system's, not one of the toolkit's (THM-17,
//! THM-22). Looked up by name with `fontdb`, which knows where each system
//! keeps its fonts.

use egui::{FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

/// The family for bold text. Always registered, so asking for it never fails.
pub const BOLD: &str = "luna-bold";

/// Interface fonts, best first: what GNOME, Omarchy, Windows and macOS use, then common ones.
const SANS: &[&str] = &[
    "Noto Sans",
    "Adwaita Sans",
    "Inter",
    "Cantarell",
    "Segoe UI Variable",
    "Segoe UI",
    "SF Pro Text",
    "Helvetica Neue",
    "Ubuntu",
    "DejaVu Sans",
    "Liberation Sans",
    "Arial",
];
const MONO: &[&str] = &[
    "JetBrainsMono Nerd Font",
    "JetBrains Mono",
    "CaskaydiaMono Nerd Font",
    "Hack",
    "Cascadia Mono",
    "Consolas",
    "SF Mono",
    "Menlo",
    "DejaVu Sans Mono",
    "Liberation Mono",
];

struct Face {
    data: Vec<u8>,
    index: u32,
    weight: u16,
}

fn find(db: &fontdb::Database, families: &[&str], weight: fontdb::Weight) -> Option<Face> {
    // One family at a time: a query with several would mix their weights.
    for name in families {
        let query = fontdb::Query {
            families: &[fontdb::Family::Name(name)],
            weight,
            stretch: fontdb::Stretch::Normal,
            style: fontdb::Style::Normal,
        };
        let Some(id) = db.query(&query) else { continue };
        let weight = db.face(id).map(|f| f.weight.0).unwrap_or(400);
        if let Some((data, index)) = db.with_face_data(id, |data, index| (data.to_vec(), index)) {
            return Some(Face { data, index, weight });
        }
    }
    None
}

/// Installs the system's fonts in front of egui's own, which stay as a
/// fallback for missing characters. Returns whether bold must be asked of a
/// variable font (weight axis) because there is no separate bold file.
pub fn install(ctx: &egui::Context) -> bool {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let (defs, bold_by_axis) = definitions(&db, None, None);
    ctx.set_fonts(defs);
    bold_by_axis
}

/// The family of the Nerd Font glyphs (ICO-21), when [`definitions`] was
/// given one.
pub const GLYPHS: &str = "luna-glyphs";

/// The fonts of [`install`], with `prefer` (THM-17, THM-21) tried before
/// the usual interface fonts, and `glyphs` registered as [`GLYPHS`].
pub fn definitions(db: &fontdb::Database, prefer: Option<&str>, glyphs: Option<&str>) -> (FontDefinitions, bool) {
    let mut defs = FontDefinitions::default();
    let add = |defs: &mut FontDefinitions, key: &str, face: Face| {
        let mut data = FontData::from_owned(face.data);
        data.index = face.index;
        defs.font_data.insert(key.to_string(), Arc::new(data));
    };
    let sans: Vec<&str> = prefer.into_iter().chain(SANS.iter().copied()).collect();
    let regular = find(db, &sans, fontdb::Weight::NORMAL);
    let bold = find(db, &sans, fontdb::Weight::BOLD).filter(|f| f.weight >= 600);
    let mono = find(db, MONO, fontdb::Weight::NORMAL);

    let mut proportional = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let has_regular = regular.is_some();
    if let Some(face) = regular {
        add(&mut defs, "luna-ui", face);
        proportional.insert(0, "luna-ui".to_string());
    }
    let mut bold_list = proportional.clone();
    let separate_bold = bold.is_some();
    if let Some(face) = bold {
        add(&mut defs, "luna-ui-bold", face);
        bold_list.insert(0, "luna-ui-bold".to_string());
    }
    defs.families.insert(FontFamily::Proportional, proportional);
    defs.families.insert(FontFamily::Name(BOLD.into()), bold_list);
    if let Some(face) = mono {
        add(&mut defs, "luna-mono", face);
        defs.families.entry(FontFamily::Monospace).or_default().insert(0, "luna-mono".to_string());
    }
    if let Some(face) = glyphs.and_then(|g| find(db, &[g], fontdb::Weight::NORMAL)) {
        add(&mut defs, GLYPHS, face);
        defs.families.insert(FontFamily::Name(GLYPHS.into()), vec![GLYPHS.to_string()]);
    }
    (defs, has_regular && !separate_bold)
}
