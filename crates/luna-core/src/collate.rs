//! Orden de nombres (MOD-40, MOD-41).
//!
//! Colación al estilo CLDR, numérica y de fuerza secundaria: ignora mayúsculas,
//! distingue tildes solo para desempatar y no ignora la puntuación. La clave se
//! calcula una vez por nombre y se compara como un vector de enteros.
//!
//! Orden comprobado en `es` (prueba `mod_40_orden_es`):
//! `_x | -x | .x | (1) | #a | ~a | 1 | 9 | 10 | a (1).txt | a b | a_b | a-b | a.txt |
//!  a1.txt | a2 = a02 = A2 | a10 | ab | arbol = Arbol | árbol | arce | b = B | nz | ñu | oa | z`

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Clave de orden de un nombre.
pub type SortKey = Box<[u32]>;

const SEP: u32 = 0;
const SPACE: u32 = 0x100;
const PUNCT: u32 = 0x200;
const SYMBOL_OTHER: u32 = 0x800;
const NUM: u32 = 0x1000;
const LETTER: u32 = 0x2000;
const OTHER_SCRIPT: u32 = 0x10_0000;

/// Puntuación y símbolos ASCII en el orden de la raíz de CLDR.
const PUNCT_ORDER: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

fn punct_weight(c: char) -> Option<u32> {
    PUNCT_ORDER.find(c).map(|i| PUNCT + i as u32 + 1)
}

/// Calcula la clave de `name`. `spanish` hace de la ñ una letra propia tras la n.
pub fn sort_key(name: &str, spanish: bool) -> SortKey {
    let mut primary: Vec<u32> = Vec::with_capacity(name.len() + 4);
    let mut secondary: Vec<u32> = Vec::with_capacity(name.len());

    // Agrupar en (carácter base, marcas) tras descomponer.
    let mut units: Vec<(char, u32)> = Vec::with_capacity(name.len());
    for c in name.nfd() {
        if is_combining_mark(c) {
            if let Some(last) = units.last_mut() {
                // Ñ: n + tilde (U+0303) es letra propia en español.
                if spanish && c == '\u{303}' && (last.0 == 'n' || last.0 == 'N') && last.1 == 0 {
                    last.0 = 'ñ';
                    continue;
                }
                last.1 = last.1.wrapping_mul(31).wrapping_add(c as u32);
            }
            continue;
        }
        units.push((c, 0));
    }

    let mut i = 0;
    while i < units.len() {
        let (c, marks) = units[i];
        if c.is_ascii_digit() {
            // Número: se compara por valor (sin ceros a la izquierda).
            let start = i;
            while i < units.len() && units[i].0.is_ascii_digit() {
                i += 1;
            }
            let digits: Vec<u32> = units[start..i]
                .iter()
                .map(|u| u.0 as u32 - '0' as u32)
                .skip_while(|&d| d == 0)
                .collect();
            primary.push(NUM);
            primary.push(digits.len() as u32 + 1);
            primary.extend(digits.iter().map(|d| d + 1));
            secondary.push(0);
            continue;
        }
        i += 1;
        let lower = c.to_lowercase().next().unwrap_or(c);
        let w = if lower.is_whitespace() {
            SPACE
        } else if let Some(w) = punct_weight(lower) {
            w
        } else if lower.is_ascii_lowercase() {
            let idx = lower as u32 - 'a' as u32;
            // Hueco tras cada letra para la ñ.
            LETTER + idx * 4 + 1
        } else if lower == 'ñ' {
            LETTER + ('n' as u32 - 'a' as u32) * 4 + 2
        } else if lower.is_alphabetic() {
            OTHER_SCRIPT + lower as u32
        } else if lower.is_numeric() {
            NUM + 0x100 + lower as u32 % 0x100
        } else {
            SYMBOL_OTHER + (lower as u32 % 0x7FF)
        };
        primary.push(w);
        secondary.push(marks);
    }

    primary.push(SEP);
    primary.extend(secondary);
    primary.into_boxed_slice()
}

/// Pliega para comparar sin mayúsculas ni tildes (SRCH-11, FALLO-40).
pub fn fold(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    s.nfd().filter(|c| !is_combining_mark(*c)).flat_map(|c| c.to_lowercase()).collect()
}

/// Sin tildes ni otras marcas, con las mayúsculas como estaban.
pub fn unaccent(s: &str) -> String {
    if s.is_ascii() {
        return s.to_string();
    }
    s.nfd().filter(|c| !is_combining_mark(*c)).collect()
}

/// Lo mismo y, de cada uno de sus bytes, dónde está en `s` la letra de la que sale; uno más, para
/// el final.
pub fn unaccent_from(s: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(s.len());
    let mut from = Vec::with_capacity(s.len() + 1);
    for (i, c) in s.char_indices() {
        out.extend(c.nfd().filter(|c| !is_combining_mark(*c)));
        from.resize(out.len(), i);
    }
    from.push(s.len());
    (out, from)
}

/// Orden natural independiente del idioma (THB-22), para páginas de cómics y similares.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let si = i;
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            let sj = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let na: String = a[si..i].iter().collect::<String>().trim_start_matches('0').to_string();
            let nb: String = b[sj..j].iter().collect::<String>().trim_start_matches('0').to_string();
            let o = na.len().cmp(&nb.len()).then(na.cmp(&nb));
            if o != Ordering::Equal {
                return o;
            }
        } else {
            let ca = a[i].to_lowercase().next().unwrap_or(a[i]);
            let cb = b[j].to_lowercase().next().unwrap_or(b[j]);
            if ca != cb {
                return ca.cmp(&cb);
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_40_orden_es() {
        let esperado = [
            "_x", "-x", ".x", "(1)", "#a", "~a", "1", "9", "10", "a (1).txt", "a b", "a_b", "a-b", "a.txt",
            "a1.txt", "a2", "a10", "ab", "arbol", "árbol", "arce", "b", "nz", "ñu", "oa", "z",
        ];
        let mut v: Vec<&str> = esperado.to_vec();
        v.reverse();
        v.sort_by(|a, b| sort_key(a, true).cmp(&sort_key(b, true)));
        assert_eq!(v, esperado);
    }

    #[test]
    fn mod_40_iguales() {
        assert_eq!(sort_key("a2", true), sort_key("a02", true));
        assert_eq!(sort_key("a2", true), sort_key("A2", true));
        assert_eq!(sort_key("arbol", true), sort_key("Arbol", true));
        assert_eq!(sort_key("b", true), sort_key("B", true));
        assert!(sort_key("arbol", true) < sort_key("árbol", true));
    }

    #[test]
    fn sin_tildes_y_de_donde_sale() {
        assert_eq!(unaccent_from("año"), ("ano".into(), vec![0, 1, 3, 4]));
        // La tilde, como letra aparte, no deja nada.
        assert_eq!(unaccent_from("n\u{303}a"), ("na".into(), vec![0, 3, 4]));
        for s in ["", "abc", "Ñandú ﬁn 각 🙂"] {
            let (bare, from) = unaccent_from(s);
            assert_eq!((bare.as_str(), from.len(), from[from.len() - 1]), (unaccent(s).as_str(), bare.len() + 1, s.len()));
        }
    }

    #[test]
    fn ingles_enye_es_n() {
        // En inglés la ñ es una n con tilde: «ñu» va antes que «nz».
        assert!(sort_key("ñu", false) < sort_key("nz", false));
    }

    #[test]
    fn srch_11_plegado() {
        assert_eq!(fold("Música"), "musica");
        assert_eq!(fold("NIÑO"), "nino");
        assert!(fold("Mi Música.mp3").contains(&fold("musica")));
    }

    #[test]
    fn thb_22_natural() {
        assert_eq!(natural_cmp("page2", "page10"), std::cmp::Ordering::Less);
        assert_eq!(natural_cmp("Page02", "page2"), std::cmp::Ordering::Equal);
    }
}
