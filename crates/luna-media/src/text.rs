//! Reading a file as text: the first lines shown on a card (THB-30 to 32)
//! and the text of the preview (PRV-40, PRV-41).

use crate::i18n::tr;
use luna_core::i18n::Lang;
use std::io::Read as _;
use std::path::Path;

/// THB-31: how much of a file is read for its first lines.
pub const PEEK_BYTES: u64 = 2048;
/// THB-32: how many files' first lines are kept in memory.
pub const PEEK_CACHE_FILES: u64 = 4000;
/// PRV-41: how much text the preview reads.
pub const TEXT_MAX: u64 = 524_288;

/// THB-30: the kinds of file whose first lines are shown on their card.
pub fn reads_as_text(mime: &str) -> bool {
    const ALSO: [&str; 17] = [
        "json",
        "xml",
        "x-yaml",
        "yaml",
        "toml",
        "javascript",
        "x-shellscript",
        "x-desktop",
        "sql",
        "x-php",
        "x-perl",
        "x-ruby",
        "x-mswinurl",
        "x-zerosize",
        "x-subrip",
        "x-pem-key",
        "pgp-keys",
    ];
    mime.starts_with("text/") || mime.strip_prefix("application/").is_some_and(|m| ALSO.contains(&m))
}

/// THB-30: whether the first lines of this file are to be asked for.
pub fn may_peek(mime: &str, size: u64, thumbs_enabled: bool, readable: bool, remote_or_admin: bool) -> bool {
    thumbs_enabled && size > 0 && readable && !remote_or_admin && reads_as_text(mime)
}

/// Bytes read from the start of a file as text, or `None` when they are
/// not text. UTF-8, and UTF-16 when it starts with its mark (common on
/// Windows, and full of zero bytes without being binary). `cut` says the
/// file went on: a character split by the cut is dropped instead of being
/// shown as «�».
pub fn decode(bytes: &[u8], cut: bool) -> Option<String> {
    let utf16 = |le: bool| -> String {
        let pairs = bytes[2..].as_chunks::<2>().0.iter();
        let units: Vec<u16> = pairs.map(|c| if le { u16::from_le_bytes(*c) } else { u16::from_be_bytes(*c) }).collect();
        String::from_utf16_lossy(&units)
    };
    if bytes.starts_with(&[0xff, 0xfe]) {
        return Some(utf16(true));
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        return Some(utf16(false));
    }
    // PRV-41, THB-31: a zero byte means it is not text.
    if bytes.contains(&0) {
        return None;
    }
    let mut bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    if cut {
        if let Err(e) = std::str::from_utf8(bytes) {
            // `error_len` is none only for a sequence the end cut short.
            if e.error_len().is_none() {
                bytes = &bytes[..e.valid_up_to()];
            }
        }
    }
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// THB-31: the first lines of a text, as the card shows them: tabs as four
/// spaces, nothing at the end of a line, no empty lines before or after,
/// 64 characters a line and 16 lines at most.
pub fn peek_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let l = raw.replace('\t', "    ");
        let l = l.trim_end();
        if lines.is_empty() && l.is_empty() {
            continue; // a page starts at its first line
        }
        lines.push(l.chars().take(64).collect());
        if lines.len() == 16 {
            break;
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// THB-31: the first lines of a file; none when it is not text or cannot
/// be read.
pub fn peek(path: &Path) -> Vec<String> {
    let Some((head, cut)) = read_start(path, PEEK_BYTES) else {
        return Vec::new();
    };
    decode(&head, cut).map(|t| peek_lines(&t)).unwrap_or_default()
}

/// The first `max` bytes of a file, and whether there are more.
fn read_start(path: &Path, max: u64) -> Option<(Vec<u8>, bool)> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut data = Vec::new();
    f.by_ref().take(max).read_to_end(&mut data).ok()?;
    let mut one = [0u8; 1];
    let cut = data.len() as u64 == max && f.read(&mut one).is_ok_and(|n| n > 0);
    Some((data, cut))
}

/// PRV-41: the text the preview shows: the first 512 KiB, with a note
/// under them when the file is longer. `None` when it cannot be read or is
/// not text (the preview then shows the icon).
pub fn load(path: &Path, lang: Lang) -> Option<String> {
    let (data, cut) = read_start(path, TEXT_MAX)?;
    let mut text = decode(&data, cut)?;
    if cut {
        text.push_str(tr(lang, "\n\n… (solo los primeros 512 KB)"));
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn thb_30_which_kinds_have_first_lines() {
        for m in [
            "text/plain",
            "text/x-python",
            "application/json",
            "application/x-yaml",
            "application/x-desktop",
            "application/pgp-keys",
        ] {
            assert!(reads_as_text(m), "{m}");
        }
        for m in ["application/pdf", "image/png", "application/octet-stream", "application/zip"] {
            assert!(!reads_as_text(m), "{m}");
        }
        assert!(may_peek("text/plain", 10, true, true, false));
        assert!(!may_peek("text/plain", 0, true, true, false)); // empty
        assert!(!may_peek("text/plain", 10, false, true, false)); // thumbs/enabled off
        assert!(!may_peek("text/plain", 10, true, false, false)); // unreadable
        assert!(!may_peek("text/plain", 10, true, true, true)); // remote or admin
        assert!(!may_peek("image/png", 10, true, true, false));
    }

    #[test]
    fn thb_31_first_lines() {
        // The example of the requirement.
        assert_eq!(peek_lines("\n\nuno\n\tdos  \n\n"), ["uno", "    dos"]);
        // An empty line in the middle stays.
        assert_eq!(peek_lines("a\r\n\r\nb\r\n"), ["a", "", "b"]);
        // 64 characters, counted as characters.
        let long = "ñ".repeat(100);
        assert_eq!(peek_lines(&long)[0].chars().count(), 64);
        // 16 lines.
        let many: String = (0..40).map(|n| format!("{n}\n")).collect();
        let lines = peek_lines(&many);
        assert_eq!(lines.len(), 16);
        assert_eq!(lines[15], "15");
        assert!(peek_lines("  \n\t\n").is_empty());
    }

    #[test]
    fn thb_31_a_zero_byte_is_not_text() {
        let dir = TempDir::new("peek");
        let bin = dir.join("datos.txt");
        std::fs::write(&bin, b"uno\0dos\n").unwrap();
        assert!(peek(&bin).is_empty());
        let txt = dir.join("notas.txt");
        std::fs::write(&txt, "\n\nuno\n\tdos  \n\n").unwrap();
        assert_eq!(peek(&txt), ["uno", "    dos"]);
        assert!(peek(&dir.join("no-existe")).is_empty());
    }

    #[test]
    fn thb_31_only_the_start_is_read_and_no_character_is_split() {
        let dir = TempDir::new("peek-cut");
        // 2047 bytes of `a` and then `ñ` (two bytes): the cut at 2048
        // falls in the middle of it.
        let mut data = vec![b'a'; 2047];
        data.extend_from_slice("ñññ\nsegunda línea".as_bytes());
        let file = dir.join("largo.txt");
        std::fs::write(&file, &data).unwrap();
        let lines = peek(&file);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0], "a".repeat(64));
        let (head, cut) = read_start(&file, PEEK_BYTES).unwrap();
        assert_eq!((head.len(), cut), (2048, true));
        let text = decode(&head, cut).unwrap();
        assert!(!text.contains('\u{fffd}'));
        assert_eq!(text.len(), 2047);
    }

    #[test]
    fn prv_41_text_of_the_preview() {
        let dir = TempDir::new("text");
        let small = dir.join("a.txt");
        std::fs::write(&small, "línea uno\nlínea dos\n").unwrap();
        assert_eq!(load(&small, Lang::Es).as_deref(), Some("línea uno\nlínea dos\n"));
        // Exactly 512 KiB: all of it, and no note.
        let exact = dir.join("justo.txt");
        std::fs::write(&exact, vec![b'x'; 524_288]).unwrap();
        assert_eq!(load(&exact, Lang::Es).unwrap().len(), 524_288);
        // One byte more: the first 512 KiB and the note.
        let big = dir.join("grande.txt");
        std::fs::write(&big, vec![b'x'; 524_289]).unwrap();
        let text = load(&big, Lang::Es).unwrap();
        assert!(text.ends_with("x\n\n… (solo los primeros 512 KB)"));
        assert_eq!(text.len(), 524_288 + "\n\n… (solo los primeros 512 KB)".len());
        assert!(load(&big, Lang::En).unwrap().ends_with("\n\n… (first 512 KB only)"));
        // A zero byte in what was read: not text.
        let bin = dir.join("b.txt");
        std::fs::write(&bin, b"MZ\0\0binary").unwrap();
        assert_eq!(load(&bin, Lang::Es), None);
        assert_eq!(load(&dir.join("no-existe"), Lang::Es), None);
    }

    #[test]
    fn prv_41_encodings() {
        // Bytes that are not UTF-8 do not stop it being shown.
        assert_eq!(decode(b"caf\xe9", false).as_deref(), Some("caf\u{fffd}"));
        // The UTF-8 mark is not part of the text.
        assert_eq!(decode(b"\xef\xbb\xbfhola", false).as_deref(), Some("hola"));
        // UTF-16 with its mark is text, zeros and all.
        let le: Vec<u8> = [0xff, 0xfe].into_iter().chain("año".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(decode(&le, false).as_deref(), Some("año"));
        let be: Vec<u8> = [0xfe, 0xff].into_iter().chain("año".encode_utf16().flat_map(u16::to_be_bytes)).collect();
        assert_eq!(decode(&be, false).as_deref(), Some("año"));
        assert_eq!(decode(b"a\0b", false), None);
    }
}
