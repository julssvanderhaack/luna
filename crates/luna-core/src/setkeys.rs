//! The table of settings (SET-03, SET-04): every key Luna manages, with its
//! default and its limits, and the layout of the header (SET-06 to SET-09).
//!
//! `settings.rs` is the file; this is what the keys mean.

use crate::settings::Ini;

/// What a key holds and what it is when the file does not say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Bool(bool),
    /// Default, lowest and highest.
    Int(i64, i64, i64),
    /// Points; 0 is «as the system».
    Decimal(f64),
    Text(&'static str),
}

/// The terminal started apart (Shift+F4) when the file names none.
pub const TERMINAL: &str = if cfg!(windows) { "wt.exe -d ." } else { "xdg-terminal-exec" };

const BIG: i64 = i64::MAX;

/// The whole table of SET, in its order. The lists (`toolbar/layout`,
/// `session/tabs`) and the keys other parts write on their own (SET-05) are
/// not here.
pub const KEYS: &[(&str, Kind)] = &[
    ("view/mode", Kind::Int(0, 0, 5)),
    ("view/iconZoom", Kind::Int(2, 0, 5)),
    ("view/listZoom", Kind::Int(1, 0, 3)),
    ("view/showHidden", Kind::Bool(false)),
    ("view/foldersFirst", Kind::Bool(true)),
    ("view/sortColumn", Kind::Int(0, 0, 5)),
    ("view/sortDescending", Kind::Bool(false)),
    ("view/dateFormat", Kind::Int(0, 0, 2)),
    ("view/sizeIEC", Kind::Bool(false)),
    ("view/showItemCounts", Kind::Bool(true)),
    ("view/groupBy", Kind::Int(0, 0, 2)),
    ("view/pathbarText", Kind::Bool(false)),
    ("look/iconStyle", Kind::Int(0, 0, 2)),
    ("look/iconTheme", Kind::Text("")),
    ("look/uiFont", Kind::Int(0, 0, 1)),
    ("look/accent", Kind::Text("")),
    ("look/cornerRadius", Kind::Int(6, 0, 16)),
    ("look/moduleGap", Kind::Int(0, 0, 1)),
    ("look/viewFontPt", Kind::Decimal(0.0)),
    ("look/language", Kind::Text("")),
    ("sidebar/right", Kind::Bool(true)),
    ("sidebar/visible", Kind::Bool(true)),
    ("sidebar/autoHide", Kind::Bool(false)),
    ("sidebar/places", Kind::Bool(true)),
    ("sidebar/bookmarks", Kind::Bool(true)),
    ("sidebar/devices", Kind::Bool(true)),
    ("sidebar/iconSize", Kind::Int(16, 8, 64)),
    ("sidebar/fontPt", Kind::Decimal(0.0)),
    ("sidebar/spacing", Kind::Int(1, 0, 2)),
    ("behavior/singleClick", Kind::Bool(false)),
    ("behavior/confirmTrash", Kind::Bool(false)),
    ("behavior/confirmDelete", Kind::Bool(true)),
    ("behavior/middleClickNewTab", Kind::Bool(true)),
    ("behavior/smoothScroll", Kind::Bool(true)),
    ("behavior/wheelSpeed", Kind::Int(100, 25, 500)),
    ("behavior/touchSpeed", Kind::Int(250, 25, 500)),
    ("behavior/restoreSession", Kind::Bool(true)),
    ("behavior/typeToSearch", Kind::Bool(true)),
    ("behavior/searchRecursive", Kind::Bool(false)),
    ("behavior/executableText", Kind::Int(0, 0, 2)),
    ("behavior/trashDays", Kind::Int(0, 0, 3650)),
    ("behavior/previewAudio", Kind::Bool(true)),
    ("thumbs/enabled", Kind::Bool(true)),
    ("thumbs/maxMB", Kind::Int(50, 1, 2000)),
    ("thumbs/videos", Kind::Bool(true)),
    ("thumbs/pdf", Kind::Bool(true)),
    ("thumbs/books", Kind::Bool(true)),
    ("toolbar/style", Kind::Int(0, 0, 2)),
    ("toolbar/iconSize", Kind::Int(1, 0, 2)),
    ("toolbar/forward", Kind::Bool(true)),
    ("toolbar/up", Kind::Bool(true)),
    ("toolbar/search", Kind::Bool(true)),
    ("terminal/command", Kind::Text(TERMINAL)),
    ("terminal/height", Kind::Int(200, 0, BIG)),
    ("terminal/clickInserts", Kind::Bool(true)),
    ("session/split", Kind::Bool(false)),
];

/// SET-07: what older versions left behind.
// (`look/omarchyColors` never did anything: Luna 1.5.1 removes it too, FALLO-41.)
const LEFTOVERS: &[&str] = &["behavior/scrollSpeed", "toolbar/view", "toolbar/split", "toolbar/sidebar", "look/omarchyColors"];

fn kind(key: &str) -> Kind {
    KEYS.iter().find(|(k, _)| *k == key).map(|(_, kind)| *kind).unwrap_or(Kind::Text(""))
}

/// SET-04: the value of a yes-or-no key, or its default.
pub fn flag(ini: &Ini, key: &str) -> bool {
    match kind(key) {
        Kind::Bool(default) => ini.bool(key, default),
        _ => ini.bool(key, false),
    }
}

/// SET-04: the value of a whole number, inside its limits.
pub fn int(ini: &Ini, key: &str) -> i64 {
    match kind(key) {
        Kind::Int(default, low, high) => ini.int(key, default).clamp(low, high),
        _ => ini.int(key, 0),
    }
}

/// Points: 0 where the file says nothing, a negative number or no number.
pub fn decimal(ini: &Ini, key: &str) -> f64 {
    let default = match kind(key) {
        Kind::Decimal(d) => d,
        _ => 0.0,
    };
    ini.get(key)
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(default)
}

/// A text, or its default where the key is missing.
pub fn text(ini: &Ini, key: &str) -> String {
    match (ini.get(key), kind(key)) {
        (Some(v), _) => v.to_string(),
        (None, Kind::Text(default)) => default.to_string(),
        (None, _) => String::new(),
    }
}

/// `look/viewFontPt` and `sidebar/fontPt` (SET-13, SET-16): from 1 to 5
/// points nothing could be read, so it is kept as 0, «as the system».
pub fn readable_points(points: f64) -> f64 {
    if points < 6.0 {
        0.0
    } else {
        points.min(24.0)
    }
}

/// `look/accent`: `#rrggbb`, or nothing where it is empty or not a colour.
pub fn accent(ini: &Ini) -> Option<(u8, u8, u8)> {
    let v = ini.text("look/accent");
    let hex = v.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some((byte(0)?, byte(2)?, byte(4)?))
}

/// SET-03, SET-07: before saving, every managed key is written (the default
/// where there was nothing, the limit where it was beyond it), the layout of
/// the header normalised, and the leftovers of older versions removed. Keys
/// that are not Luna's stay as they were.
pub fn complete(ini: &mut Ini) {
    for (key, kind) in KEYS {
        match kind {
            Kind::Bool(_) => ini.set(key, flag(ini, key)),
            Kind::Int(..) => ini.set(key, int(ini, key)),
            Kind::Decimal(_) => ini.set(key, decimal(ini, key)),
            Kind::Text(_) => ini.set(key, text(ini, key)),
        }
    }
    let layout = toolbar::read(ini);
    ini.set_list("toolbar/layout", &layout);
    ini.set("toolbar/logoFirst", true);
    for key in LEFTOVERS {
        ini.remove(key);
    }
}

/// The order of the header: `toolbar/layout`.
pub mod toolbar {
    use super::Ini;

    /// What the header can hold. `path` and `menu` are always shown.
    pub const ITEMS: [&str; 6] = ["back", "forward", "up", "path", "search", "menu"];
    pub const DEFAULT: [&str; 9] = ["menu", "|", "back", "forward", "up", "|", "path", "|", "search"];
    /// The default of the versions before the logo went first (SET-09).
    const OLD_DEFAULT: [&str; 8] = ["back", "forward", "up", "|", "path", "|", "search", "menu"];

    fn fixed(name: &str) -> bool {
        name == "path" || name == "menu"
    }

    /// The name of an element without the `-` that hides it.
    pub fn name(item: &str) -> &str {
        item.strip_prefix('-').unwrap_or(item)
    }

    pub fn hidden(item: &str) -> bool {
        item.starts_with('-')
    }

    pub fn default() -> Vec<String> {
        DEFAULT.iter().map(|s| s.to_string()).collect()
    }

    /// SET-06: unknown and repeated names go (the first one wins), and so do
    /// a `|` at the start, one after another and those at the end; `path`
    /// and `menu` cannot be hidden; what is missing is added at the end,
    /// hidden unless it is `path` or `menu`.
    pub fn normalize(layout: &[String]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for raw in layout {
            let item = raw.trim();
            if item == "|" {
                if out.last().is_some_and(|last| last != "|") {
                    out.push("|".to_string());
                }
                continue;
            }
            let n = name(item);
            if !ITEMS.contains(&n) || out.iter().any(|o| name(o) == n) {
                continue;
            }
            out.push(if fixed(n) { n.to_string() } else { item.to_string() });
        }
        for n in ITEMS {
            if !out.iter().any(|o| name(o) == n) {
                out.push(if fixed(n) { n.to_string() } else { format!("-{n}") });
            }
        }
        while out.last().is_some_and(|last| last == "|") {
            out.pop();
        }
        out
    }

    /// The layout the file asks for, with the two migrations: from the three
    /// yes-or-no keys of the first versions (SET-08) and, once, from the old
    /// default to the one with the logo first (SET-09).
    pub fn read(ini: &Ini) -> Vec<String> {
        let saved = ini.list("toolbar/layout");
        let layout = if saved.is_empty() && ini.get("toolbar/forward").is_some() {
            let shown = |key: &str, n: &str| if ini.bool(key, true) { n.to_string() } else { format!("-{n}") };
            let own = [
                "menu".to_string(),
                "|".to_string(),
                "back".to_string(),
                shown("toolbar/forward", "forward"),
                shown("toolbar/up", "up"),
                "|".to_string(),
                "path".to_string(),
                "|".to_string(),
                shown("toolbar/search", "search"),
            ];
            normalize(&own)
        } else if saved.is_empty() {
            default()
        } else {
            normalize(&saved)
        };
        if !ini.bool("toolbar/logoFirst", false) && layout.iter().map(String::as_str).eq(OLD_DEFAULT) {
            return default();
        }
        layout
    }

    /// The groups of what is shown, for drawing: `|` separates them.
    pub fn groups(layout: &[String]) -> Vec<Vec<&str>> {
        let mut groups: Vec<Vec<&str>> = vec![Vec::new()];
        for item in layout {
            if item == "|" {
                groups.push(Vec::new());
            } else if !hidden(item) {
                groups.last_mut().expect("there is always one").push(item.as_str());
            }
        }
        groups.retain(|g| !g.is_empty());
        groups
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn set_04_missing_keys_take_the_default_and_limits_apply() {
        let ini = Ini::parse("[view]\niconZoom=9\nlistZoom=-3\n[behavior]\nwheelSpeed=5\ntrashDays=99999\n[look]\nviewFontPt=abc\n");
        assert_eq!(int(&ini, "view/iconZoom"), 5);
        assert_eq!(int(&ini, "view/listZoom"), 0);
        assert_eq!(int(&ini, "behavior/wheelSpeed"), 25);
        assert_eq!(int(&ini, "behavior/trashDays"), 3650);
        assert_eq!(int(&ini, "behavior/touchSpeed"), 250);
        assert!(flag(&ini, "view/foldersFirst"));
        assert!(!flag(&ini, "view/showHidden"));
        assert_eq!(decimal(&ini, "look/viewFontPt"), 0.0);
        assert_eq!(text(&ini, "terminal/command"), TERMINAL);
    }

    #[test]
    fn set_03_07_saving_writes_every_key_and_drops_the_leftovers() {
        let mut ini = Ini::parse("[behavior]\nscrollSpeed=3\n[toolbar]\nview=true\n[otra]\ncosa=1\n[view]\nmode=4\n");
        complete(&mut ini);
        for (key, _) in KEYS {
            assert!(ini.get(key).is_some(), "{key}");
        }
        assert_eq!(ini.get("view/mode"), Some("4"));
        assert_eq!(ini.get("otra/cosa"), Some("1"));
        assert_eq!(ini.get("behavior/scrollSpeed"), None);
        assert_eq!(ini.get("toolbar/view"), None);
        assert_eq!(ini.get("toolbar/logoFirst"), Some("true"));
        assert_eq!(ini.list("toolbar/layout"), toolbar::default());
        // And it reads back the same.
        let again = Ini::parse(&ini.to_text());
        assert_eq!(again.to_text(), ini.to_text());
    }

    #[test]
    fn set_06_the_layout_is_normalised() {
        let n = |items: &[&str]| toolbar::normalize(&list(items)).join(" ");
        assert_eq!(
            n(&["|", "back", "back", "cosa", "|", "|", "-path", "-menu", "|"]),
            "back | path menu | -forward -up -search"
        );
        assert_eq!(n(&[]), "-back -forward -up path -search menu");
        assert_eq!(n(&toolbar::DEFAULT), toolbar::DEFAULT.join(" "));
        assert_eq!(
            n(&["-forward", "forward", "path", "menu", "back", "up", "search"]),
            "-forward path menu back up search"
        );
    }

    #[test]
    fn set_08_09_the_two_migrations() {
        // SET-08: the three keys of the first versions.
        let ini = Ini::parse("[toolbar]\nforward=false\nup=true\nsearch=false\nlogoFirst=true\n");
        assert_eq!(toolbar::read(&ini).join(" "), "menu | back -forward up | path | -search");
        // SET-09: the old default becomes the new one, once.
        let ini = Ini::parse("[toolbar]\nlayout=back, forward, up, |, path, |, search, menu\n");
        assert_eq!(toolbar::read(&ini), toolbar::default());
        let ini = Ini::parse("[toolbar]\nlayout=back, forward, up, |, path, |, search, menu\nlogoFirst=true\n");
        assert_eq!(toolbar::read(&ini).join(" "), "back forward up | path | search menu");
        // A layout of one's own is left alone.
        let ini = Ini::parse("[toolbar]\nlayout=path, menu\n");
        assert_eq!(toolbar::read(&ini).join(" "), "path menu -back -forward -up -search");
    }

    #[test]
    fn set_06_groups_of_what_is_shown() {
        let layout = list(&["menu", "|", "back", "-forward", "up", "|", "-search", "|", "path"]);
        assert_eq!(toolbar::groups(&layout), vec![vec!["menu"], vec!["back", "up"], vec!["path"]]);
    }

    #[test]
    fn set_13_accent_and_points() {
        assert_eq!(accent(&Ini::parse("[look]\naccent=#ff8000\n")), Some((255, 128, 0)));
        assert_eq!(accent(&Ini::parse("[look]\naccent=rojo\n")), None);
        assert_eq!(accent(&Ini::default()), None);
        assert_eq!(readable_points(3.0), 0.0);
        assert_eq!(readable_points(11.0), 11.0);
        assert_eq!(readable_points(40.0), 24.0);
    }
}
