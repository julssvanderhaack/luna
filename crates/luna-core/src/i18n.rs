//! Textos traducibles (I18N-01…05).
//!
//! El español es el idioma de origen y el propio texto es la clave. Las traducciones
//! salen del mismo `luna_en_US.ts` de Qt Linguist que usa la versión en C++,
//! incrustado en el ejecutable. Un texto sin traducción se muestra en español.

use std::collections::HashMap;
use std::sync::OnceLock;

const EN_US: &str = include_str!("../../../i18n/luna_en_US.ts");
/// Los textos que solo tiene esta versión.
const EN_US_WINDOWS: &str = include_str!("../../../i18n/luna_windows_en_US.ts");

struct Catalog {
    code: String,
    map: HashMap<String, String>,
}

static CATALOG: OnceLock<Catalog> = OnceLock::new();

/// Idiomas disponibles: (código, nombre propio).
pub fn available() -> Vec<(&'static str, &'static str)> {
    vec![("es", "Español"), ("en_US", "English (US)")]
}

/// Elige el idioma (I18N-03): el ajuste si existe; si no, los del sistema por preferencia.
pub fn choose(setting: &str, system: &[String]) -> String {
    let codes: Vec<&str> = available().iter().map(|(c, _)| *c).collect();
    if !setting.is_empty() && codes.contains(&setting) {
        return setting.to_string();
    }
    for want in system {
        if codes.contains(&want.as_str()) {
            return want.clone();
        }
        let lang = want.split('_').next().unwrap_or("");
        if let Some(c) = codes.iter().find(|c| **c == lang) {
            return c.to_string();
        }
        if let Some(c) = codes.iter().find(|c| c.split('_').next() == Some(lang)) {
            return c.to_string();
        }
    }
    "en_US".to_string()
}

/// Fija el idioma. Solo tiene efecto la primera vez (I18N-04: no cambia en vivo).
pub fn init(code: &str) {
    let _ = CATALOG.set(Catalog {
        code: code.to_string(),
        map: if code == "en_US" { english() } else { HashMap::new() },
    });
}

/// Código del idioma en uso.
pub fn current() -> &'static str {
    CATALOG.get().map(|c| c.code.as_str()).unwrap_or("es")
}

/// ¿El idioma en uso es el español? (orden con ñ, nombres de meses…)
pub fn is_spanish() -> bool {
    current().starts_with("es")
}

/// Traduce un texto.
pub fn tr(s: &str) -> String {
    CATALOG
        .get()
        .and_then(|c| c.map.get(s))
        .cloned()
        .unwrap_or_else(|| s.to_string())
}

/// Traduce y sustituye `%1`…`%9` (I18N-02: los huecos pueden cambiar de orden).
pub fn trf(s: &str, args: &[&str]) -> String {
    fill(&tr(s), args)
}

/// Sustituye `%1`…`%9` en un texto ya traducido.
pub fn fill(t: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(t.len() + 16);
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            if let Some(d) = chars.peek().and_then(|d| d.to_digit(10)) {
                if (1..=9).contains(&d) && (d as usize) <= args.len() {
                    chars.next();
                    out.push_str(args[d as usize - 1]);
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}

/// Las teclas de un atajo («Ctrl+Mayús+N», «Supr»), con su nombre en el idioma en uso.
pub fn keys(s: &str) -> String {
    if is_spanish() { s.to_string() } else { english_keys(s) }
}

fn english_keys(s: &str) -> String {
    let names = [("Mayús", "Shift"), ("Supr", "Del"), ("Intro", "Enter"), ("Inicio", "Home"), ("Retroceso", "Backspace"), ("Escribir", "Type"), ("rueda", "wheel"), ("Menú", "Menu")];
    names.iter().fold(s.to_string(), |s, (es, en)| s.replace(es, en))
}

/// Todo el catálogo en inglés.
pub fn english() -> HashMap<String, String> {
    let mut all = parse_ts(EN_US);
    all.extend(parse_ts(EN_US_WINDOWS));
    all
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Lee un `.ts` de Qt Linguist (I18N-02). Se ignoran las traducciones vacías y las marcadas
/// `unfinished`, `obsolete` o `vanished`.
fn parse_ts(xml: &str) -> HashMap<String, String> {
    // En un repositorio con los saltos de Windows, los textos del código siguen llevando `\n`.
    let xml = xml.replace("\r\n", "\n");
    let mut map = HashMap::new();
    let mut rest = xml.as_str();
    while let Some(start) = rest.find("<message") {
        let Some(end) = rest[start..].find("</message>") else { break };
        let block = &rest[start..start + end];
        rest = &rest[start + end + 10..];
        let Some(src) = between(block, "<source>", "</source>") else { continue };
        let Some(ti) = block.find("<translation") else { continue };
        let tag_end = match block[ti..].find('>') {
            Some(e) => ti + e,
            None => continue,
        };
        let tag = &block[ti..tag_end];
        if tag.contains("unfinished") || tag.contains("obsolete") || tag.contains("vanished") || tag.ends_with('/') {
            continue;
        }
        let Some(tr_end) = block[tag_end..].find("</translation>") else { continue };
        let tr = &block[tag_end + 1..tag_end + tr_end];
        if tr.is_empty() {
            continue;
        }
        map.insert(unescape(src), unescape(tr));
    }
    map
}

fn between<'a>(s: &'a str, a: &str, b: &str) -> Option<&'a str> {
    let i = s.find(a)? + a.len();
    let j = s[i..].find(b)? + i;
    Some(&s[i..j])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saltos_de_windows() {
        let ts = "<message>\r\n<source>a\r\n\r\nb</source>\r\n<translation>c\r\nd</translation>\r\n</message>";
        assert_eq!(parse_ts(ts).get("a\n\nb").map(|s| s.as_str()), Some("c\nd"));
    }

    #[test]
    fn i18n_08_catalogo() {
        let m = english();
        assert!(m.len() > 500, "solo {} mensajes", m.len());
        for (src, tr) in &m {
            for d in 1..=9 {
                let h = format!("%{d}");
                assert_eq!(src.contains(&h), tr.contains(&h), "huecos distintos en «{src}» → «{tr}»");
            }
        }
        assert_eq!(m.get("Carpeta personal").map(|s| s.as_str()), Some("Home"));
    }

    #[test]
    fn i18n_03_eleccion() {
        assert_eq!(choose("", &["es_MX".into()]), "es");
        assert_eq!(choose("", &["en_GB".into()]), "en_US");
        assert_eq!(choose("", &["fr_FR".into()]), "en_US");
        assert_eq!(choose("es", &["en_US".into()]), "es");
    }

    #[test]
    fn teclas() {
        assert_eq!(english_keys("Ctrl+Mayús+N"), "Ctrl+Shift+N");
        assert_eq!(english_keys("Alt+↑, Retroceso"), "Alt+↑, Backspace");
    }

    #[test]
    fn huecos() {
        assert_eq!(fill("%2 de %1", &["a", "b"]), "b de a");
        assert_eq!(fill("100 %", &[]), "100 %");
    }
}
