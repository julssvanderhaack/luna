//! The settings file: an INI as Qt's QSettings writes it (SET-01), so both
//! versions of Luna can read the same file. Keys Luna does not know are kept
//! as they are (SET-03).
//!
//! Only plain values are handled yet (text, numbers, `true`/`false`). Qt's
//! lists and escapes are kept untouched as text; see docs/RUST-PLAN.md.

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
