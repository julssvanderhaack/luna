//! El texto de un archivo, para mirarlo sin abrirlo (PRV-40, PRV-41).

use std::fs::File;
use std::io::Read;
use std::path::Path;

pub struct Text {
    pub text: String,
    /// Hay más de lo que se ha leído.
    pub cut: bool,
}

/// Lee como mucho `max` bytes; `None` si no es un texto. Vale en UTF-8, en UTF-16 (si lo dice al
/// principio) y en la página de códigos de Windows.
pub fn read(path: &Path, max: usize) -> Option<Text> {
    let mut bytes = Vec::new();
    File::open(luna_platform::long_path(path)).ok()?.take(max as u64 + 1).read_to_end(&mut bytes).ok()?;
    let cut = bytes.len() > max;
    bytes.truncate(max);
    Some(Text { text: decode(&bytes, cut)?, cut })
}

/// Las primeras líneas, para enseñarlas en su tarjeta (THB-31). Ninguna si no es un texto.
pub fn first_lines(path: &Path) -> Vec<String> {
    let clean = |l: &str| -> String {
        let l: String = l.replace('\t', "    ").chars().filter(|c| !c.is_control()).take(64).collect();
        l.trim_end().to_string()
    };
    let text = read(path, 2048).map(|t| t.text).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().map(clean).skip_while(String::is_empty).take(16).collect();
    lines.truncate(lines.iter().rposition(|l| !l.is_empty()).map_or(0, |i| i + 1));
    lines
}

fn decode(b: &[u8], cut: bool) -> Option<String> {
    let wide = |b: &[u8], unit: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| unit([c[0], c[1]])).collect::<Vec<_>>());
    match b {
        [0xFF, 0xFE, rest @ ..] => return Some(wide(rest, u16::from_le_bytes)),
        [0xFE, 0xFF, rest @ ..] => return Some(wide(rest, u16::from_be_bytes)),
        _ => {}
    }
    if b.contains(&0) {
        return None;
    }
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    match std::str::from_utf8(b) {
        Ok(s) => Some(s.into()),
        // El corte puede haber partido la última letra.
        Err(e) if cut && e.error_len().is_none() => Some(String::from_utf8_lossy(&b[..e.valid_up_to()]).into_owned()),
        Err(_) => {
            // Lo que lleva órdenes de control no es un texto antiguo: es otra cosa.
            let odd = b.iter().filter(|c| **c < 0x20 && !b"\t\n\r\x0c\x1b".contains(c)).count();
            (odd == 0).then(|| luna_platform::decode_ansi(b))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn de_cualquier_manera() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.txt");
        let get = |bytes: &[u8], max: usize| {
            std::fs::write(&p, bytes).unwrap();
            read(&p, max).map(|t| (t.text, t.cut))
        };
        let ok = |s: &str, cut: bool| Some((s.to_string(), cut));
        assert_eq!(get("año ñ".as_bytes(), 100), ok("año ñ", false));
        assert_eq!(get("\u{feff}año".as_bytes(), 100), ok("año", false));
        assert_eq!(get(b"", 100), ok("", false));
        // Cortado justo en mitad de la eñe.
        assert_eq!(get("año".as_bytes(), 2), ok("a", true));
        assert_eq!(get("año".as_bytes(), 4), ok("año", false));
        let wide = |le: bool| -> Vec<u8> { "\u{feff}año".encode_utf16().flat_map(|u| if le { u.to_le_bytes() } else { u.to_be_bytes() }).collect() };
        assert_eq!((get(&wide(true), 100), get(&wide(false), 100)), (ok("año", false), ok("año", false)));
        assert_eq!(get(b"a\0b", 100), None);
        assert_eq!(get(b"\x89PNG\r\n\x1a\n\xff\x01", 100), None);
        assert!(read(&d.path().join("no existe"), 100).is_none());
        // En la página de códigos de Windows, la que sea aquí: lo que no es ASCII cambia.
        let (t, _) = get(b"a\xf1o\r\n", 100).unwrap();
        assert!(t.starts_with('a') && t.ends_with("o\r\n") && t.chars().count() == 5, "{t:?}");
    }

    #[test]
    fn thb_31_las_primeras_lineas() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.txt");
        let get = |text: &str| {
            std::fs::write(&p, text).unwrap();
            first_lines(&p)
        };
        assert_eq!(get("\n\nuno\n\tdos  \n\n"), ["uno", "    dos"]);
        assert_eq!(get("uno\r\n\r\ndos\u{1b}[0m\r\n"), ["uno", "", "dos[0m"]);
        assert!(get("").is_empty() && get("  \n \t\n").is_empty() && get("a\0b").is_empty());
        assert_eq!(get(&"línea\n".repeat(400)).len(), 16);
        assert_eq!(get(&"ñ".repeat(3000)), ["ñ".repeat(64)]);
        assert!(first_lines(&d.path().join("no existe")).is_empty());
    }
}
