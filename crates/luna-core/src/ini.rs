//! Lector y escritor del INI de QSettings (SET-01, VIRT-21).
//!
//! `[grupo]` y `clave=valor` en UTF-8. Listas: elementos separados por `, `, entre
//! comillas dobles si contienen `,`, `;`, `=` o comillas; lista vacía = `@Invalid()`;
//! `\` y `"` se escapan con `\`. Se conservan grupos y claves desconocidas (SET-03).

use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct Ini {
    /// (grupo, [(clave, valor crudo)]) en el orden del fichero.
    groups: Vec<(String, Vec<(String, String)>)>,
}

impl Ini {
    pub fn load(path: &Path) -> Ini {
        std::fs::read_to_string(path).map(|s| Ini::parse(&s)).unwrap_or_default()
    }

    /// Como `load`, pero si el fichero existe y no se puede leer, da error: así no se escribe
    /// por encima lo que no se ha visto (L01).
    pub fn read(path: &Path) -> std::io::Result<Ini> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(Ini::parse(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Ini::default()),
            Err(e) => Err(e),
        }
    }

    pub fn parse(text: &str) -> Ini {
        let mut ini = Ini::default();
        let mut cur = "General".to_string();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                cur = line[1..line.len() - 1].to_string();
                continue;
            }
            if let Some(eq) = line.find('=') {
                let k = line[..eq].trim().to_string();
                let v = line[eq + 1..].trim().to_string();
                ini.set_raw(&cur, &k, v);
            }
        }
        ini
    }

    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for (g, kv) in &self.groups {
            if kv.is_empty() {
                continue;
            }
            if !s.is_empty() {
                s.push('\n');
            }
            s.push_str(&format!("[{g}]\n"));
            for (k, v) in kv {
                s.push_str(&format!("{k}={v}\n"));
            }
        }
        s
    }

    /// Escribe aparte y renombra: un corte a mitad no deja el fichero vacío (como FALLO-09).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = path.with_extension("conf.luna-tmp");
        std::fs::write(&tmp, self.to_text())?;
        luna_platform::rename_replace(&tmp, path)
    }

    fn split(key: &str) -> (&str, &str) {
        match key.find('/') {
            Some(i) => (&key[..i], &key[i + 1..]),
            None => ("General", key),
        }
    }

    pub fn raw(&self, key: &str) -> Option<&str> {
        let (g, k) = Self::split(key);
        self.groups
            .iter()
            .find(|(n, _)| n == g)
            .and_then(|(_, kv)| kv.iter().find(|(kk, _)| kk == k))
            .map(|(_, v)| v.as_str())
    }

    fn set_raw(&mut self, group: &str, key: &str, value: String) {
        let gi = match self.groups.iter().position(|(n, _)| n == group) {
            Some(i) => i,
            None => {
                self.groups.push((group.to_string(), Vec::new()));
                self.groups.len() - 1
            }
        };
        let kv = &mut self.groups[gi].1;
        match kv.iter_mut().find(|(k, _)| k == key) {
            Some(e) => e.1 = value,
            None => kv.push((key.to_string(), value)),
        }
    }

    pub fn remove(&mut self, key: &str) {
        let (g, k) = Self::split(key);
        if let Some((_, kv)) = self.groups.iter_mut().find(|(n, _)| n == g) {
            kv.retain(|(kk, _)| kk != k);
        }
    }

    pub fn get_str(&self, key: &str) -> Option<String> {
        self.raw(key).map(|r| parse_list(r).into_iter().next().unwrap_or_default())
    }

    pub fn get_bool(&self, key: &str, def: bool) -> bool {
        match self.raw(key) {
            Some("true") => true,
            Some("false") => false,
            _ => def,
        }
    }

    pub fn get_int(&self, key: &str, def: i64, min: i64, max: i64) -> i64 {
        self.get_str(key).and_then(|s| s.trim().parse::<i64>().ok()).unwrap_or(def).clamp(min, max)
    }

    pub fn get_f64(&self, key: &str, def: f64) -> f64 {
        self.get_str(key).and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(def)
    }

    pub fn get_list(&self, key: &str) -> Vec<String> {
        self.raw(key).map(parse_list).unwrap_or_default()
    }

    pub fn set_str(&mut self, key: &str, v: &str) {
        let (g, k) = Self::split(key);
        self.set_raw(g, k, escape_item(v, false));
    }

    pub fn set_bool(&mut self, key: &str, v: bool) {
        let (g, k) = Self::split(key);
        self.set_raw(g, k, if v { "true" } else { "false" }.into());
    }

    pub fn set_int(&mut self, key: &str, v: i64) {
        let (g, k) = Self::split(key);
        self.set_raw(g, k, v.to_string());
    }

    pub fn set_f64(&mut self, key: &str, v: f64) {
        let (g, k) = Self::split(key);
        self.set_raw(g, k, format!("{v}"));
    }

    pub fn set_list(&mut self, key: &str, items: &[String]) {
        let (g, k) = Self::split(key);
        let raw = match items.len() {
            0 => "@Invalid()".to_string(),
            1 => escape_item(&items[0], false),
            _ => items.iter().map(|i| escape_item(i, true)).collect::<Vec<_>>().join(", "),
        };
        self.set_raw(g, k, raw);
    }
}

fn escape_item(s: &str, in_list: bool) -> String {
    let needs_quotes = s.contains(',') || s.contains(';') || s.contains('=') || s.contains('"')
        || s.starts_with(' ') || s.ends_with(' ') || (in_list && s.is_empty());
    let mut body = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '\\' => body.push_str("\\\\"),
            '"' => body.push_str("\\\""),
            '\n' => body.push_str("\\n"),
            '\t' => body.push_str("\\t"),
            _ => body.push(c),
        }
    }
    if body.starts_with('@') {
        body.insert(0, '@');
    }
    if needs_quotes {
        format!("\"{body}\"")
    } else {
        body
    }
}

/// Lee un valor como lista (un valor simple es una lista de uno).
pub fn parse_list(raw: &str) -> Vec<String> {
    let raw = raw.trim();
    if raw == "@Invalid()" || raw.is_empty() {
        return if raw.is_empty() { vec![String::new()] } else { Vec::new() };
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_q = false;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => cur.push('\n'),
                Some('t') => cur.push('\t'),
                Some('r') => cur.push('\r'),
                Some(x) => cur.push(x),
                None => {}
            },
            '"' => in_q = !in_q,
            ',' if !in_q => {
                out.push(std::mem::take(&mut cur));
                while chars.peek() == Some(&' ') {
                    chars.next();
                }
            }
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter()
        .map(|s| if let Some(r) = s.strip_prefix("@@") { format!("@{r}") } else { s })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virt_21_listas() {
        let v = parse_list(r#"/a b, "/c,d", "/ñ;x", /q\"w"#);
        assert_eq!(v, ["/a b", "/c,d", "/ñ;x", "/q\"w"]);
        assert!(parse_list("@Invalid()").is_empty());
        assert_eq!(parse_list("solo"), ["solo"]);
    }

    #[test]
    fn ida_y_vuelta() {
        let mut ini = Ini::default();
        let items: Vec<String> = ["/a b", "/c,d", "C:\\Users\\x", "q\"w", "@raro"].iter().map(|s| s.to_string()).collect();
        ini.set_list("starred/paths", &items);
        ini.set_bool("view/showHidden", true);
        ini.set_int("view/mode", 3);
        let back = Ini::parse(&ini.to_text());
        assert_eq!(back.get_list("starred/paths"), items);
        assert!(back.get_bool("view/showHidden", false));
        assert_eq!(back.get_int("view/mode", 0, 0, 5), 3);
    }

    #[test]
    fn conserva_lo_desconocido() {
        let ini = Ini::parse("[raro]\nalgo=1\n[view]\nmode=2\n");
        let t = ini.to_text();
        assert!(t.contains("[raro]\nalgo=1"));
    }
}
