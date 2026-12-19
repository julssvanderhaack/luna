//! The settings file: an INI as Qt's QSettings writes it (SET-01), so both
//! versions of Luna can read the same file. Keys Luna does not know are kept
//! as they are (SET-03).
//!
//! Plain values (text, numbers, `true`/`false`) and Qt's lists of text
//! (`list`, `set_list`). Other values are kept untouched as text.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ini {
    /// group → key → value, as written in the file.
    groups: BTreeMap<String, BTreeMap<String, String>>,
}

impl Ini {
    pub fn parse(text: &str) -> Ini {
        let mut ini = Ini::default();
        let mut group = String::from("General");
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                group = name.to_string();
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                ini.groups.entry(group.clone()).or_default().insert(k.trim().to_string(), v.trim().to_string());
            }
        }
        ini
    }

    /// A missing file is an empty one.
    pub fn load(path: &Path) -> Ini {
        std::fs::read_to_string(path).map(|t| Ini::parse(&t)).unwrap_or_default()
    }

    /// `key` is «group/name», as in the table of settings.
    fn split(key: &str) -> (&str, &str) {
        key.split_once('/').unwrap_or(("General", key))
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        let (g, k) = Ini::split(key);
        self.groups.get(g)?.get(k).map(String::as_str)
    }

    pub fn bool(&self, key: &str, default: bool) -> bool {
        match self.get(key) {
            Some("true") => true,
            Some("false") => false,
            _ => default,
        }
    }

    pub fn int(&self, key: &str, default: i64) -> i64 {
        self.get(key).and_then(|v| v.parse().ok()).unwrap_or(default)
    }

    pub fn text(&self, key: &str) -> String {
        self.get(key).unwrap_or_default().to_string()
    }

    /// VIRT-21: a list as Qt writes it. A key that is not there, an empty
    /// value and `@Invalid()` are all the empty list.
    pub fn list(&self, key: &str) -> Vec<String> {
        qt_list_decode(self.get(key).unwrap_or_default())
    }

    pub fn set_list(&mut self, key: &str, items: &[String]) {
        self.set(key, qt_list_encode(items));
    }

    /// Takes a key out of the file.
    pub fn remove(&mut self, key: &str) {
        let (g, k) = Ini::split(key);
        if let Some(group) = self.groups.get_mut(g) {
            group.remove(k);
        }
    }

    pub fn set(&mut self, key: &str, value: impl ToString) {
        let (g, k) = Ini::split(key);
        self.groups.entry(g.to_string()).or_default().insert(k.to_string(), value.to_string());
    }

    /// Groups and keys in alphabetical order with a blank line between
    /// groups, as Qt leaves the file.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (g, keys) in &self.groups {
            if keys.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&format!("[{g}]\n"));
            for (k, v) in keys {
                out.push_str(&format!("{k}={v}\n"));
            }
        }
        out
    }

    /// Writes beside the file and renames over it: a cut halfway never leaves
    /// half a file.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(format!(".{}.tmp", std::process::id()));
        let tmp = PathBuf::from(tmp);
        let result = (|| {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(self.to_text().as_bytes())?;
            f.sync_all()?;
            std::fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    }
}

/// Reads the file again, changes it and writes it back at once: for what
/// is saved the moment it changes (TAG-02) in a file another Luna may have
/// written to since it was last read. `change` says whether anything did.
pub fn update(path: &Path, change: impl FnOnce(&mut Ini) -> bool) -> std::io::Result<()> {
    let mut ini = Ini::load(path);
    if change(&mut ini) {
        ini.save(path)?;
    }
    Ok(())
}

/// VIRT-21: a list of texts as Qt's QSettings writes one in an INI file:
/// `, ` between them; double quotes round one that has `,`, `;` or `=` or
/// that starts or ends with a space; `\\` and `\"` escaped; an empty list is
/// `@Invalid()`, and a list of one is that text alone.
pub fn qt_list_encode(items: &[String]) -> String {
    if items.is_empty() {
        return "@Invalid()".to_string();
    }
    let mut out = String::new();
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        // Qt keeps a leading `@` for its own types: a text that has one gets another.
        let doubled;
        let item = if item.starts_with('@') {
            doubled = format!("@{item}");
            &doubled
        } else {
            item
        };
        let start = out.len();
        let mut quotes = item.is_empty() || item.starts_with(' ') || item.ends_with(' ');
        // After `\x1f` a digit would be read as part of the number: it is escaped too.
        let mut after_hex = false;
        for c in item.chars() {
            quotes |= matches!(c, ';' | ',' | '=');
            if after_hex && c.is_ascii_hexdigit() {
                out.push_str(&format!("\\x{:x}", c as u32));
                continue;
            }
            after_hex = false;
            match c {
                '\0' => {
                    out.push_str("\\0");
                    after_hex = true;
                }
                '\x07' => out.push_str("\\a"),
                '\x08' => out.push_str("\\b"),
                '\x0c' => out.push_str("\\f"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\x0b' => out.push_str("\\v"),
                '"' | '\\' => {
                    out.push('\\');
                    out.push(c);
                }
                c if (c as u32) < 0x20 => {
                    out.push_str(&format!("\\x{:x}", c as u32));
                    after_hex = true;
                }
                c => out.push(c),
            }
        }
        if quotes {
            out.insert(start, '"');
            out.push('"');
        }
    }
    out
}

/// The other way round. It takes what Qt 5 wrote too (`\xf1` for «ñ»).
pub fn qt_list_decode(raw: &str) -> Vec<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw == "@Invalid()" {
        return Vec::new();
    }
    let chars: Vec<char> = raw.chars().collect();
    let mut out = Vec::new();
    let mut item = String::new();
    let mut in_quotes = false;
    // How much of `item` came quoted or escaped: spaces before there are
    // part of the text, spaces after it are only the file's.
    let mut kept = 0;
    let mut finish = |item: &mut String, kept: &mut usize| {
        while item.len() > *kept && item.ends_with([' ', '\t']) {
            item.pop();
        }
        let text = std::mem::take(item);
        out.push(text.strip_prefix("@@").map(|rest| format!("@{rest}")).unwrap_or(text));
        *kept = 0;
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        match c {
            '"' => {
                in_quotes = !in_quotes;
                kept = item.len();
            }
            '\\' => {
                let Some(&e) = chars.get(i) else { break };
                i += 1;
                let plain = match e {
                    'a' => Some('\x07'),
                    'b' => Some('\x08'),
                    'f' => Some('\x0c'),
                    'n' => Some('\n'),
                    'r' => Some('\r'),
                    't' => Some('\t'),
                    'v' => Some('\x0b'),
                    '"' | '?' | '\'' | '\\' => Some(e),
                    _ => None,
                };
                if let Some(p) = plain {
                    item.push(p);
                } else if e == 'x' || e.is_digit(8) {
                    // A number: every digit that follows belongs to it.
                    let radix = if e == 'x' { 16 } else { 8 };
                    let mut value = if e == 'x' { 0 } else { e.to_digit(8).unwrap_or(0) };
                    while let Some(d) = chars.get(i).and_then(|d| d.to_digit(radix)) {
                        value = value.saturating_mul(radix).saturating_add(d);
                        i += 1;
                    }
                    item.push(char::from_u32(value).unwrap_or('\u{fffd}'));
                }
                // Any other escape is nothing, as in Qt.
                kept = item.len();
            }
            ',' if !in_quotes => {
                finish(&mut item, &mut kept);
                while chars.get(i).is_some_and(|c| matches!(c, ' ' | '\t')) {
                    i += 1;
                }
            }
            c => item.push(c),
        }
    }
    finish(&mut item, &mut kept);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &str = "[look]\naccent=\nomarchyColors=true\nviewFontPt=0\n\n[toolbar]\nlayout=back, forward, up, |, path, |, search, menu\n\n[view]\nmode=2\nshowHidden=true\n";

    #[test]
    fn set_01_reads_what_qt_wrote() {
        let ini = Ini::parse(REAL);
        assert!(ini.bool("view/showHidden", false));
        assert_eq!(ini.int("view/mode", 0), 2);
        assert_eq!(ini.get("look/accent"), Some(""));
        assert_eq!(ini.int("view/sortColumn", 7), 7); // absent: the default
        assert!(ini.bool("look/accent", true)); // not a boolean: the default
    }

    #[test]
    fn set_01_lists_as_qt_writes_them() {
        let ini = Ini::parse(REAL);
        assert_eq!(ini.list("toolbar/layout"), ["back", "forward", "up", "|", "path", "|", "search", "menu"]);
        assert!(ini.list("session/tabs").is_empty());
        let mut ini = Ini::parse("[session]\ntabs=/home/yo, \"/tmp/con, coma\", \"/tmp/caf\\xe9 \\\"x\\\"\"\nnone=@Invalid()\n");
        assert_eq!(ini.list("session/tabs"), ["/home/yo", "/tmp/con, coma", "/tmp/café \"x\""]);
        assert!(ini.list("session/none").is_empty());
        let paths = vec![
            "/home/yo".to_string(),
            "/tmp/con, coma".to_string(),
            " espacio".to_string(),
            "a\\b=\"c\"".to_string(),
        ];
        ini.set_list("session/tabs", &paths);
        assert_eq!(
            ini.get("session/tabs"),
            Some("/home/yo, \"/tmp/con, coma\", \" espacio\", \"a\\\\b=\\\"c\\\"\"")
        );
        assert_eq!(Ini::parse(&ini.to_text()).list("session/tabs"), paths);
        ini.set_list("session/tabs", &[]);
        assert_eq!(ini.get("session/tabs"), Some("@Invalid()"));
    }

    #[test]
    fn set_03_unknown_keys_survive_a_save() {
        let mut ini = Ini::parse(REAL);
        ini.set("view/showHidden", false);
        ini.set("look/theme", "Nord");
        let text = ini.to_text();
        assert!(text.contains("layout=back, forward, up, |, path, |, search, menu\n"));
        assert!(text.contains("omarchyColors=true\n"));
        assert!(text.contains("showHidden=false\n"));
        assert_eq!(Ini::parse(&text), ini);
        // Same layout as Qt's: nothing but the changed lines differs.
        let untouched = Ini::parse(REAL).to_text();
        assert_eq!(untouched, REAL);
    }

    /// The example of VIRT-21, and what else Qt does.
    #[test]
    fn virt_21_lists_as_qt_writes_them() {
        let list = |items: &[&str]| -> Vec<String> { items.iter().map(|s| s.to_string()).collect() };
        let example = list(&["/a b", "/c,d", "/ñ;x", "/q\"w"]);
        let text = r#"/a b, "/c,d", "/ñ;x", /q\"w"#;
        assert_eq!(qt_list_encode(&example), text);
        assert_eq!(qt_list_decode(text), example);
        // Empty, and one alone.
        assert_eq!(qt_list_encode(&[]), "@Invalid()");
        assert_eq!(qt_list_decode("@Invalid()"), list(&[]));
        assert_eq!(qt_list_decode(""), list(&[]));
        assert_eq!(qt_list_encode(&list(&["/home/ana/Manual nuevo.pdf"])), "/home/ana/Manual nuevo.pdf");
        assert_eq!(
            qt_list_decode("1792854137265|/home/ana/Manual nuevo.pdf"),
            list(&["1792854137265|/home/ana/Manual nuevo.pdf"])
        );
        // Everything awkward survives the round trip.
        let awkward = list(&[
            "/con\\barra",
            " /espacio delante",
            "/detrás ",
            "/a=b",
            "@raro",
            "/salto\nde línea",
            "/\u{1}1",
            "",
            "/日本",
        ]);
        let written = qt_list_encode(&awkward);
        assert_eq!(qt_list_decode(&written), awkward);
        assert!(written.contains(r#"" /espacio delante""#) && written.contains("@@raro") && written.contains(r"\x1\x31"));
        // What Qt 5 wrote, and spaces that are only the file's.
        assert_eq!(qt_list_decode(r"/a\xf1o ,  /b  "), list(&["/año", "/b"]));
        // In the file, through `Ini`.
        let mut ini = Ini::parse("[starred]\npaths=/a b, \"/c,d\"\n");
        assert_eq!(ini.list("starred/paths"), list(&["/a b", "/c,d"]));
        assert_eq!(ini.list("tags/paths"), list(&[]));
        ini.set_list("tags/paths", &list(&["0|/x=y"]));
        assert_eq!(Ini::parse(&ini.to_text()).list("tags/paths"), list(&["0|/x=y"]));
    }

    #[test]
    fn tag_02_update_reads_the_file_again() {
        let dir = std::env::temp_dir().join(format!("luna-core-ini-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("luna.conf");
        let mut stale = Ini::default();
        stale.set("view/mode", 1);
        stale.save(&file).unwrap();
        // Another program changes the file after it was read…
        let mut other = Ini::load(&file);
        other.set("view/mode", 2);
        other.save(&file).unwrap();
        // …and its change is still there after ours.
        update(&file, |ini| {
            ini.set("tags/paths", "0|/a");
            true
        })
        .unwrap();
        let now = Ini::load(&file);
        assert_eq!((now.int("view/mode", 0), now.get("tags/paths")), (2, Some("0|/a")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn save_is_atomic_and_creates_the_folder() {
        let dir = std::env::temp_dir().join(format!("luna-core-ini-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("sub").join("luna.conf");
        let mut ini = Ini::default();
        ini.set("view/mode", 3);
        ini.save(&file).unwrap();
        assert_eq!(Ini::load(&file), ini);
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1); // no temp file left
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
