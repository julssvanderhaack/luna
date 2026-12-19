//! `text/uri-list`: how files travel in a drag.

use std::path::{Path, PathBuf};

/// `file:///home/yo/un%20fichero.txt`, one per line → the paths. What is
/// not a local file is left out (DND-10).
pub fn parse_uri_list(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(rest) = line.strip_prefix("file://") else { continue };
        // The machine's name may come before the path.
        let Some(start) = rest.find('/') else { continue };
        let raw = &rest.as_bytes()[start..];
        let mut bytes = Vec::with_capacity(raw.len());
        let mut i = 0;
        while i < raw.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            match (raw[i], raw.get(i + 1).copied().and_then(hex), raw.get(i + 2).copied().and_then(hex)) {
                (b'%', Some(h), Some(l)) => {
                    bytes.push((h * 16 + l) as u8);
                    i += 3;
                }
                (b, ..) => {
                    bytes.push(b);
                    i += 1;
                }
            }
        }
        let path = from_bytes(bytes);
        if !out.contains(&path) {
            out.push(path); // DND-01: none twice
        }
    }
    out
}

/// The paths → the list, each line ended as the format asks (`\r\n`).
pub fn to_uri_list(paths: &[PathBuf]) -> String {
    let mut out = String::new();
    for path in paths {
        out.push_str("file://");
        for &b in to_bytes(path).iter() {
            if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out.push_str("\r\n");
    }
    out
}

#[cfg(unix)]
fn from_bytes(bytes: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(std::ffi::OsString::from_vec(bytes))
}

#[cfg(not(unix))]
fn from_bytes(bytes: Vec<u8>) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(unix)]
fn to_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
fn to_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().replace('\\', "/").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dnd_10_only_local_files_are_read() {
        let got = parse_uri_list("# comentario\r\nfile:///home/yo/un%20fichero.txt\r\nfile://equipo/tmp/a.rs\r\nhttps://ejemplo.org/x\r\nfile:///tmp/a.rs\r\n");
        assert_eq!(got, vec![PathBuf::from("/home/yo/un fichero.txt"), PathBuf::from("/tmp/a.rs")]);
        assert_eq!(parse_uri_list("file:///tmp/ca%C3%B1a.txt"), vec![PathBuf::from("/tmp/caña.txt")]);
    }

    #[test]
    fn dnd_01_the_list_comes_back_as_it_went() {
        let paths = vec![
            PathBuf::from("/tmp/caña y más (1).txt"),
            PathBuf::from("/home/yo/100%.md"),
            PathBuf::from("/a/b#c?d"),
        ];
        let text = to_uri_list(&paths);
        assert_eq!(text.lines().next(), Some("file:///tmp/ca%C3%B1a%20y%20m%C3%A1s%20%281%29.txt"));
        assert_eq!(parse_uri_list(&text), paths);
    }
}
