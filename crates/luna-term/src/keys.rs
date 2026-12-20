//! Teclas → secuencias de escape xterm (TER-16). Funciones puras, probadas aparte.

use egui::{Key, Modifiers};

/// Parámetro de modificadores de xterm: 1 + Mayús(1) + Alt(2) + Ctrl(4).
fn xterm_mods(m: Modifiers) -> u8 {
    1 + (m.shift as u8) + 2 * (m.alt as u8) + 4 * (m.ctrl as u8)
}

/// Secuencia de una tecla de cursor (`A`…`D`, `H`, `F`): `ESC [ X` o `ESC O X` en modo
/// de cursor de aplicación; con modificadores, `ESC [ 1 ; m X`.
fn cursor_seq(letter: char, m: Modifiers, app_cursor: bool) -> Vec<u8> {
    let mods = xterm_mods(m);
    if mods > 1 {
        format!("\x1b[1;{mods}{letter}").into_bytes()
    } else if app_cursor {
        format!("\x1bO{letter}").into_bytes()
    } else {
        format!("\x1b[{letter}").into_bytes()
    }
}

/// Secuencia de tilde: `ESC [ n ~` o `ESC [ n ; m ~`.
fn tilde_seq(n: u8, m: Modifiers) -> Vec<u8> {
    let mods = xterm_mods(m);
    if mods > 1 {
        format!("\x1b[{n};{mods}~").into_bytes()
    } else {
        format!("\x1b[{n}~").into_bytes()
    }
}

/// F1–F4 usan SS3 (`ESC O P`…); con modificadores, `ESC [ 1 ; m P`.
fn ss3_fkey(letter: char, m: Modifiers) -> Vec<u8> {
    let mods = xterm_mods(m);
    if mods > 1 {
        format!("\x1b[1;{mods}{letter}").into_bytes()
    } else {
        format!("\x1bO{letter}").into_bytes()
    }
}

/// Letra A…Z de una tecla, si lo es.
pub(crate) fn key_letter(key: Key) -> Option<char> {
    let name = key.name();
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_uppercase() => Some(c),
        _ => None,
    }
}

/// Bytes que se envían al pulsar `key` con `m`, o `None` si la tecla no genera nada por sí
/// misma (el texto normal llega aparte, como `Event::Text`).
///
/// `app_cursor`: el programa activó el modo de cursor de aplicación (DECCKM).
pub fn key_to_bytes(key: Key, m: Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    // Ctrl+Alt es AltGr en Windows: el carácter llega como texto.
    let altgr = m.ctrl && m.alt;
    let esc_prefix = |mut v: Vec<u8>| {
        if m.alt && !m.ctrl {
            v.insert(0, 0x1b);
        }
        v
    };
    let bytes = match key {
        Key::Enter => esc_prefix(b"\r".to_vec()),
        Key::Tab if m.shift => b"\x1b[Z".to_vec(),
        Key::Tab => esc_prefix(b"\t".to_vec()),
        Key::Backspace if m.ctrl && !m.alt => vec![0x08],
        Key::Backspace => esc_prefix(vec![0x7f]),
        Key::Escape => vec![0x1b],
        Key::ArrowUp => cursor_seq('A', m, app_cursor),
        Key::ArrowDown => cursor_seq('B', m, app_cursor),
        Key::ArrowRight => cursor_seq('C', m, app_cursor),
        Key::ArrowLeft => cursor_seq('D', m, app_cursor),
        Key::Home => cursor_seq('H', m, app_cursor),
        Key::End => cursor_seq('F', m, app_cursor),
        Key::Insert => tilde_seq(2, m),
        Key::Delete => tilde_seq(3, m),
        Key::PageUp => tilde_seq(5, m),
        Key::PageDown => tilde_seq(6, m),
        Key::F1 => ss3_fkey('P', m),
        Key::F2 => ss3_fkey('Q', m),
        Key::F3 => ss3_fkey('R', m),
        Key::F4 => ss3_fkey('S', m),
        Key::F5 => tilde_seq(15, m),
        Key::F6 => tilde_seq(17, m),
        Key::F7 => tilde_seq(18, m),
        Key::F8 => tilde_seq(19, m),
        Key::F9 => tilde_seq(20, m),
        Key::F10 => tilde_seq(21, m),
        Key::F11 => tilde_seq(23, m),
        Key::F12 => tilde_seq(24, m),
        Key::F13 => tilde_seq(25, m),
        Key::F14 => tilde_seq(26, m),
        Key::F15 => tilde_seq(28, m),
        Key::F16 => tilde_seq(29, m),
        Key::F17 => tilde_seq(31, m),
        Key::F18 => tilde_seq(32, m),
        Key::F19 => tilde_seq(33, m),
        Key::F20 => tilde_seq(34, m),
        // Ctrl+Espacio → NUL.
        Key::Space if m.ctrl && !altgr => vec![0x00],
        Key::OpenBracket if m.ctrl && !altgr => vec![0x1b],
        Key::Backslash if m.ctrl && !altgr => vec![0x1c],
        Key::CloseBracket if m.ctrl && !altgr => vec![0x1d],
        Key::Slash if m.ctrl && !altgr => vec![0x1f],
        _ => {
            let letter = key_letter(key)?;
            if m.ctrl && !m.alt {
                // Ctrl+A…Z → 0x01…0x1A (aunque el sistema no dé texto).
                vec![letter as u8 - b'A' + 1]
            } else if m.alt && !m.ctrl {
                // Alt se conserva como prefijo ESC.
                let c = if m.shift { letter } else { letter.to_ascii_lowercase() };
                vec![0x1b, c as u8]
            } else {
                return None;
            }
        }
    };
    Some(bytes)
}

/// Sin caracteres de control que no sean saltos ni tabuladores: un Ctrl+C escondido en lo
/// pegado cortaría la línea y lo siguiente se ejecutaría.
fn harmless(text: &str) -> String {
    text.chars().filter(|c| !c.is_ascii_control() || matches!(c, '\r' | '\n' | '\t')).collect()
}

/// Prepara texto pegado (TER-15): `\r\n` y `\n` → `\r`; entre corchetes si el programa
/// activó el pegado entre corchetes (sin ESC no puede cerrarlo).
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let text = harmless(text).replace("\r\n", "\r").replace('\n', "\r");
    if bracketed { format!("\x1b[200~{text}\x1b[201~").into_bytes() } else { text.into_bytes() }
}

/// Texto «tecleado» (TER-13): tal cual; si lleva caracteres de control y el programa
/// admite pegado entre corchetes, va como pegado.
pub fn typed_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed && text.contains(|c: char| c.is_ascii_control()) {
        format!("\x1b[200~{}\x1b[201~", harmless(text)).into_bytes()
    } else {
        text.as_bytes().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers::NONE;

    fn m(shift: bool, alt: bool, ctrl: bool) -> Modifiers {
        Modifiers { alt, ctrl, shift, mac_cmd: false, command: ctrl }
    }

    fn k(key: Key, mods: Modifiers) -> Vec<u8> {
        key_to_bytes(key, mods, false).unwrap()
    }

    #[test]
    fn basicas() {
        assert_eq!(k(Key::Enter, NONE), b"\r");
        assert_eq!(k(Key::Tab, NONE), b"\t");
        assert_eq!(k(Key::Tab, m(true, false, false)), b"\x1b[Z");
        assert_eq!(k(Key::Backspace, NONE), b"\x7f");
        assert_eq!(k(Key::Backspace, m(false, false, true)), b"\x08");
        assert_eq!(k(Key::Backspace, m(false, true, false)), b"\x1b\x7f");
        assert_eq!(k(Key::Escape, NONE), b"\x1b");
        assert_eq!(k(Key::Enter, m(false, true, false)), b"\x1b\r");
    }

    #[test]
    fn flechas_y_modificadores() {
        assert_eq!(k(Key::ArrowUp, NONE), b"\x1b[A");
        assert_eq!(key_to_bytes(Key::ArrowUp, NONE, true).unwrap(), b"\x1bOA");
        assert_eq!(k(Key::ArrowLeft, m(false, false, true)), b"\x1b[1;5D");
        assert_eq!(k(Key::ArrowRight, m(true, false, false)), b"\x1b[1;2C");
        assert_eq!(k(Key::Home, NONE), b"\x1b[H");
        assert_eq!(k(Key::End, m(false, false, true)), b"\x1b[1;5F");
        assert_eq!(k(Key::Delete, NONE), b"\x1b[3~");
        assert_eq!(k(Key::Delete, m(true, false, false)), b"\x1b[3;2~");
        assert_eq!(k(Key::PageUp, NONE), b"\x1b[5~");
        assert_eq!(k(Key::PageDown, m(false, true, true)), b"\x1b[6;7~");
        assert_eq!(k(Key::Insert, NONE), b"\x1b[2~");
    }

    #[test]
    fn teclas_de_funcion() {
        assert_eq!(k(Key::F1, NONE), b"\x1bOP");
        assert_eq!(k(Key::F4, m(true, false, false)), b"\x1b[1;2S");
        assert_eq!(k(Key::F5, NONE), b"\x1b[15~");
        assert_eq!(k(Key::F12, m(false, false, true)), b"\x1b[24;5~");
        assert_eq!(k(Key::F20, NONE), b"\x1b[34~");
        assert!(key_to_bytes(Key::F30, NONE, false).is_none());
    }

    #[test]
    fn control_y_alt() {
        assert_eq!(k(Key::A, m(false, false, true)), [0x01]);
        assert_eq!(k(Key::C, m(false, false, true)), [0x03]);
        assert_eq!(k(Key::Z, m(false, false, true)), [0x1a]);
        assert_eq!(k(Key::Space, m(false, false, true)), [0x00]);
        assert_eq!(k(Key::X, m(false, true, false)), b"\x1bx");
        assert_eq!(k(Key::X, m(true, true, false)), b"\x1bX");
        // Letras sin modificadores y AltGr: llegan como texto.
        assert!(key_to_bytes(Key::A, NONE, false).is_none());
        assert!(key_to_bytes(Key::Q, m(false, true, true), false).is_none());
        assert!(key_to_bytes(Key::Space, NONE, false).is_none());
    }

    #[test]
    fn pegado() {
        assert_eq!(paste_bytes("a\r\nb\nc", false), b"a\rb\rc");
        assert_eq!(paste_bytes("x\n", true), b"\x1b[200~x\r\x1b[201~");
        assert_eq!(paste_bytes("a\x1b[201~b", true), b"\x1b[200~a[201~b\x1b[201~");
        assert_eq!(typed_bytes("'a b' ", true), b"'a b' ");
        assert_eq!(typed_bytes("a\nb", true), b"\x1b[200~a\nb\x1b[201~");
        assert_eq!(paste_bytes("ls\x03rm\tx\n", false), b"lsrm\tx\r");
        assert_eq!(typed_bytes("a\x03b", true), b"\x1b[200~ab\x1b[201~");
        assert_eq!(typed_bytes("a\nb", false), b"a\nb");
    }
}
