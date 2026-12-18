//! Recientes (VIRT-08 to 11): the files opened from Luna, kept in the
//! settings file as Luna 1.5.1 does (`[recent] files`), together with what
//! other programs opened, read from GTK's `recently-used.xbel` and never
//! written.

use crate::settings::Ini;
use chrono::NaiveDateTime;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const KEY: &str = "recent/files";

/// VIRT-09, VIRT-11: how many are kept, and how many are shown.
pub const MOST: usize = 200;

/// One opening of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    /// Milliseconds since 1970; 0 when unknown.
    pub when: i64,
    pub path: PathBuf,
}

/// VIRT-09: Luna's own list, `milliseconds|path` each, the last first.
pub fn own(ini: &Ini) -> Vec<Opened> {
    ini.list(KEY)
        .iter()
        .filter_map(|item| {
            let (when, path) = item.split_once('|')?;
            (!path.is_empty()).then(|| Opened {
                when: when.trim().parse().unwrap_or(0),
                path: PathBuf::from(path),
            })
        })
        .collect()
}

/// VIRT-08, VIRT-09: notes files just opened: each goes to the front, once,
/// and the list keeps 200. Folders are never noted; the rest of VIRT-08
/// (programs that were run, the file chooser) is for whoever calls not to
/// call. Says whether the list changed.
pub fn add(ini: &mut Ini, files: &[PathBuf], now_ms: i64) -> bool {
    let mut list = ini.list(KEY);
    let mut any = false;
    for file in files {
        if file.is_dir() {
            continue;
        }
        let path = file.to_string_lossy();
        list.retain(|item| item.split_once('|').map(|(_, p)| p) != Some(path.as_ref()));
        list.insert(0, format!("{now_ms}|{path}"));
        any = true;
    }
    if any {
        list.truncate(MOST);
        ini.set_list(KEY, &list);
    }
    any
}

/// VIRT-10: the local files of a `recently-used.xbel`, each with the
/// latest of its `added`, `modified` and `visited`.
///
/// It reads the `<bookmark …>` tags by hand rather than as a whole XML
/// document: a file cut short or damaged further down still gives what
/// comes before, as Luna 1.5.1 does.
pub fn parse_xbel(text: &str) -> Vec<Opened> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let Some(tag) = rest.strip_prefix("bookmark") else {
            continue;
        };
        // `<bookmark:applications>` and the like are other tags.
        if !tag.starts_with(|c: char| c.is_whitespace()) {
            continue;
        }
        let (mut href, mut when) = (None, 0);
        let end = attributes(tag, |name, value| match name {
            "href" => href = Some(value),
            "added" | "modified" | "visited" => when = when.max(stamp(&value)),
            _ => {}
        });
        // A tag that never closes is where the file was cut: nothing more.
        let Some(end) = end else {
            break;
        };
        rest = &tag[end..];
        if let Some(path) = href.as_deref().and_then(local_file) {
            out.push(Opened { when, path });
        }
    }
    out
}

/// Reads `name="value"` pairs up to the `>` of the tag and says where that
/// is; `None` if the tag does not get to close.
fn attributes(tag: &str, mut each: impl FnMut(&str, String)) -> Option<usize> {
    let bytes = tag.as_bytes();
    let mut i = 0;
    loop {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        match bytes.get(i) {
            Some(b'>') => return Some(i),
            Some(b'<') | None => return None,
            Some(_) => {}
        }
        let start = i;
        while i < bytes.len() && !matches!(bytes[i], b'=' | b'>' | b'<') && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name = &tag[start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) != Some(&b'=') {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let quote = *bytes.get(i).filter(|q| matches!(q, b'"' | b'\''))?;
        let len = tag[i + 1..].find(quote as char)?;
        each(name, unescape_xml(&tag[i + 1..i + 1 + len]));
        i += len + 2;
    }
}

/// `&amp;` and the other four, and `&#241;`, `&#xF1;`.
fn unescape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let known = rest.find(';').and_then(|end| {
            let c = match &rest[1..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                number => {
                    let number = number.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end))
        });
        match known {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `2026-10-21T10:00:00.123456Z` → milliseconds: the first 19 characters,
/// as UTC. 0 for anything else.
fn stamp(s: &str) -> i64 {
    s.get(..19)
        .and_then(|s| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").ok())
        .map_or(0, |t| t.and_utc().timestamp_millis())
}

/// The path of a `file://` address on this machine; `None` for any other.
fn local_file(href: &str) -> Option<PathBuf> {
    let rest = href.strip_prefix("file://")?;
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
        if let (b'%', Some(h), Some(l)) = (bytes[i], hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(String::from_utf8_lossy(&out).into_owned()))
}

/// VIRT-11: both lists as one: the latest first (Luna's own before the
/// others' when the date is the same), no path twice, only what `is_file`
/// says is there and is no folder, 200 at most.
pub fn merge(own: Vec<Opened>, others: Vec<Opened>, is_file: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut all = own;
    all.extend(others);
    // Stable: what was first stays first among equals.
    all.sort_by_key(|o| std::cmp::Reverse(o.when));
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for opened in all {
        if out.len() >= MOST {
            break;
        }
        if seen.insert(opened.path.clone()) && is_file(&opened.path) {
            out.push(opened.path);
        }
    }
    out
}

/// The place `recent:///`: Luna's list in `ini` and the text of the
/// system's `recently-used.xbel` (empty where there is none). It looks at
/// the disk once per file, so it is for another thread (the first doubt
/// under «Lugares virtuales»: Luna 1.5.1 did it in the window's).
pub fn files(ini: &Ini, xbel: &str) -> Vec<PathBuf> {
    merge(own(ini), parse_xbel(xbel), |p| std::fs::metadata(p).is_ok_and(|m| !m.is_dir()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-recent-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn opened(when: i64, path: &str) -> Opened {
        Opened {
            when,
            path: PathBuf::from(path),
        }
    }

    #[test]
    fn virt_08_09_noting_what_was_opened() {
        let d = temp("add");
        let file = |n: &str| {
            std::fs::write(d.join(n), b"x").unwrap();
            d.join(n)
        };
        let (a, b) = (file("a, con coma.txt"), file("b.txt"));
        let mut ini = Ini::default();
        assert!(add(&mut ini, std::slice::from_ref(&a), 1000));
        assert!(add(&mut ini, std::slice::from_ref(&b), 2000));
        // Opened again: to the front, and only once in the list.
        assert!(add(&mut ini, std::slice::from_ref(&a), 3000));
        assert_eq!(own(&ini), [opened(3000, &a.to_string_lossy()), opened(2000, &b.to_string_lossy())]);
        // A folder is not noted, and then there is nothing to save.
        assert!(!add(&mut ini, std::slice::from_ref(&d), 4000));
        assert_eq!(own(&ini).len(), 2);
        // What Luna 1.5.1 reads back: `ms|path`, quoted because of the comma.
        assert_eq!(ini.get(KEY).unwrap(), format!("\"3000|{}\", 2000|{}", a.display(), b.display()));
        // 200 at most: the oldest go.
        let many: Vec<PathBuf> = (0..250).map(|i| d.join(format!("no-hace-falta-que-exista-{i}"))).collect();
        add(&mut ini, &many, 5000);
        let kept = own(&ini);
        assert_eq!(kept.len(), MOST);
        assert_eq!(kept[0].path, many[249]);
        assert!(kept.iter().all(|o| o.when == 5000));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn virt_09_what_luna_1_5_1_wrote() {
        let ini = Ini::parse("[recent]\nfiles=1792854137265|/home/ana/Manual CLI nuevo.pdf\n");
        assert_eq!(own(&ini), [opened(1792854137265, "/home/ana/Manual CLI nuevo.pdf")]);
        let ini = Ini::parse("[recent]\nfiles=20|/b, \"10|/a,b\", sin-barra, x|/sin fecha, 5|\n");
        assert_eq!(own(&ini), [opened(20, "/b"), opened(10, "/a,b"), opened(0, "/sin fecha")]);
        assert_eq!(own(&Ini::parse("[recent]\nfiles=@Invalid()\n")), []);
    }

    const XBEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0"
      xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks"
      xmlns:mime="http://www.freedesktop.org/standards/shared-mime-info">
  <!-- <bookmark href="file:///en/un/comentario" added="2030-01-01T00:00:00Z"> -->
  <bookmark href="file:///home/ana/Mis%20cosas/a%C3%B1o%20&amp;%20medio.pdf" added="2026-10-20T08:00:00.111111Z" modified="2026-10-21T10:00:00.123456Z" visited="2026-10-20T09:00:00Z">
    <info>
      <metadata owner="http://freedesktop.org">
        <mime:mime-type type="application/pdf"/>
        <bookmark:applications>
          <bookmark:application name="Evince" exec="&apos;evince %u&apos;" modified="2031-01-01T00:00:00Z" count="1"/>
        </bookmark:applications>
      </metadata>
    </info>
  </bookmark>
  <bookmark href="sftp://ana@casa/remoto.txt" added="2026-10-22T00:00:00Z"/>
  <bookmark href='file:///sin/fechas.txt'/>
  <bookmark href="file://localhost/con/anfitrion.txt" visited="1970-01-01T00:00:01Z" added="no es una fecha"/>
  <bookmark href="file:///cortado.txt" added="2026-01-01T00:00:00Z
"#;

    #[test]
    fn virt_10_gtk_recent_files() {
        let read = parse_xbel(XBEL);
        // 21 October 2026, 10:00:00 UTC: the latest of the three, to the second.
        assert_eq!(read[0], opened(1_792_576_800_000, "/home/ana/Mis cosas/año & medio.pdf"));
        assert_eq!(read[1], opened(0, "/sin/fechas.txt"));
        assert_eq!(read[2], opened(1000, "/con/anfitrion.txt"));
        // Not a local file, inside a comment, cut short: none of them.
        assert_eq!(read.len(), 3);
        assert_eq!(parse_xbel(""), []);
        assert_eq!(parse_xbel("esto no es XML < ni > nada <bookmark"), []);
    }

    #[test]
    fn virt_11_one_list_from_both() {
        let own = vec![opened(300, "/c"), opened(200, "/b"), opened(100, "/carpeta")];
        let others = vec![opened(200, "/de-gtk"), opened(400, "/b"), opened(250, "/no-existe"), opened(0, "/sin-fecha")];
        let there = |p: &Path| p != Path::new("/no-existe") && p != Path::new("/carpeta");
        // By date, the latest first; `/b` once, with its latest date; Luna's
        // before GTK's when the date is the same would be `/b` before `/de-gtk`.
        assert_eq!(
            merge(own, others, there),
            [PathBuf::from("/b"), "/c".into(), "/de-gtk".into(), "/sin-fecha".into()]
        );
        let tie = merge(vec![opened(5, "/de-luna")], vec![opened(5, "/de-gtk")], |_| true);
        assert_eq!(tie, [PathBuf::from("/de-luna"), "/de-gtk".into()]);
        // 200 at most.
        let many: Vec<Opened> = (0..300).map(|i| opened(i, &format!("/f{i}"))).collect();
        let most = merge(many, Vec::new(), |_| true);
        assert_eq!((most.len(), most[0].clone()), (MOST, PathBuf::from("/f299")));
    }

    #[test]
    fn virt_11_only_files_that_are_there() {
        let d = temp("files");
        std::fs::write(d.join("está.txt"), b"x").unwrap();
        std::fs::create_dir(d.join("carpeta")).unwrap();
        let mut ini = Ini::default();
        let item = |ms: i64, name: &str| format!("{ms}|{}", d.join(name).display());
        ini.set_list(KEY, &[item(3, "se fue.txt"), item(2, "carpeta"), item(1, "está.txt")]);
        let xbel = format!(
            "<xbel><bookmark href=\"file://{}/est%C3%A1.txt\" visited=\"2026-01-01T00:00:00Z\"/></xbel>",
            d.display()
        );
        assert_eq!(files(&ini, &xbel), [d.join("está.txt")]);
        assert_eq!(files(&Ini::default(), ""), Vec::<PathBuf>::new());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
