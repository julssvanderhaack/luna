//! «Abrir en el escritorio» (APP-30, APP-31): Hyprland's other workspaces,
//! read from what `hyprctl -j` answers, and the command that starts a
//! program on one of them without going there. Only texts are made here;
//! the window runs them.

use crate::apps::Launch;
use std::ffi::OsString;

/// APP-30: the workspaces one can send a file to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workspaces {
    /// Number and how many windows, by number; not the current one, nor
    /// the special ones (id ≤ 0).
    pub others: Vec<(i64, i64)>,
    /// The lowest number nothing is on.
    pub new: i64,
}

/// The whole number that follows `"key":` at the top of the object `json`
/// begins with (nested objects and lists are skipped).
fn number(json: &str, key: &str) -> Option<i64> {
    let (mut depth, mut in_text, mut escaped) = (0i32, false, false);
    let bytes = json.as_bytes();
    let wanted = format!("\"{key}\"");
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i];
        if in_text {
            match ch {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_text = false,
                _ => {}
            }
        } else {
            match ch {
                b'"' if depth == 1 && json[i..].starts_with(&wanted) => {
                    let rest = json[i + wanted.len()..].trim_start();
                    if let Some(value) = rest.strip_prefix(':') {
                        let value = value.trim_start();
                        let end = value.find(|c: char| !(c.is_ascii_digit() || c == '-')).unwrap_or(value.len());
                        return value[..end].parse().ok();
                    }
                    in_text = true;
                }
                b'"' => in_text = true,
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return None;
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// The objects of a JSON list, each as its own text.
fn objects(json: &str) -> Vec<&str> {
    let (mut depth, mut in_text, mut escaped, mut start) = (0i32, false, false, 0);
    let mut out = Vec::new();
    for (i, ch) in json.bytes().enumerate() {
        if in_text {
            match ch {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_text = false,
                _ => {}
            }
            continue;
        }
        match ch {
            b'"' => in_text = true,
            b'{' => {
                depth += 1;
                if depth == 1 {
                    start = i;
                }
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    out.push(&json[start..=i]);
                }
            }
            _ => {}
        }
    }
    out
}

/// APP-30: from `hyprctl -j activeworkspace` and `hyprctl -j workspaces`.
pub fn read(active: &str, all: &str) -> Workspaces {
    let active = objects(active).first().and_then(|o| number(o, "id")).unwrap_or(0);
    let mut others: Vec<(i64, i64)> = objects(all)
        .into_iter()
        .filter_map(|o| Some((number(o, "id")?, number(o, "windows").unwrap_or(0))))
        .filter(|(id, _)| *id > 0)
        .collect();
    others.sort();
    others.dedup_by_key(|w| w.0);
    let mut new = 1;
    while new == active || others.iter().any(|w| w.0 == new) {
        new += 1;
    }
    others.retain(|w| w.0 != active);
    Workspaces { others, new }
}

/// APP-31: the program and its arguments as one line: every argument in
/// single quotes (`'` → `'\''`), the program as it is.
pub fn line(launch: &Launch) -> String {
    let mut words = Vec::new();
    for (i, arg) in launch.argv.iter().enumerate() {
        let arg = arg.to_string_lossy();
        words.push(if i == 0 {
            arg.into_owned()
        } else {
            format!("'{}'", arg.replace('\'', "'\\''"))
        });
    }
    words.join(" ")
}

/// APP-31: `hyprctl`'s arguments to start `launch` on `workspace` and stay
/// here: first the one of Hyprland 0.56+ (Lua), which answers `ok`, then
/// the one of before for when it does not.
pub fn commands(launch: &Launch, workspace: i64) -> (Vec<OsString>, Vec<OsString>) {
    let line = line(launch);
    let lua = line.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n");
    let first = format!("hl.dsp.exec_cmd(\"{lua}\", {{ workspace = \"{workspace} silent\" }})");
    let second = format!("[workspace {workspace} silent] {line}");
    (
        vec!["hyprctl".into(), "dispatch".into(), first.into()],
        vec!["hyprctl".into(), "dispatch".into(), "exec".into(), second.into()],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const ACTIVE: &str = r#"{
    "id": 2,
    "name": "2",
    "monitor": "eDP-1",
    "windows": 3,
    "lastwindowtitle": "a \"quoted\" { title"
}"#;

    const ALL: &str = r#"[{
    "id": 3,
    "name": "3",
    "windows": 1,
    "lastwindowtitle": "id\": 99"
},{
    "id": -98,
    "name": "special:scratch",
    "windows": 1
},{
    "id": 1,
    "name": "1",
    "windows": 4,
    "extra": { "id": 77 }
},{
    "id": 2,
    "name": "2",
    "windows": 3
}]"#;

    #[test]
    fn app_30_the_other_workspaces_and_the_new_one() {
        let w = read(ACTIVE, ALL);
        assert_eq!(w.others, [(1, 4), (3, 1)]);
        assert_eq!(w.new, 4);
        // Nothing answered (no Hyprland): only a new one, the first.
        assert_eq!(read("", ""), Workspaces { others: vec![], new: 1 });
        // A gap is the new one; the current one is not.
        let w = read(r#"{"id": 1}"#, r#"[{"id": 1, "windows": 2}, {"id": 3, "windows": 0}]"#);
        assert_eq!((w.others, w.new), (vec![(3, 0)], 2));
    }

    #[test]
    fn app_31_the_commands() {
        let launch = Launch {
            argv: vec!["uwsm-app".into(), "--".into(), "editor.desktop".into(), "/tmp/it's \"%2\".txt".into()],
            dir: PathBuf::from("/"),
        };
        assert_eq!(line(&launch), r#"uwsm-app '--' 'editor.desktop' '/tmp/it'\''s "%2".txt'"#);
        let (first, second) = commands(&launch, 5);
        assert_eq!(first[..2], ["hyprctl", "dispatch"].map(OsString::from));
        assert_eq!(
            first[2].to_string_lossy(),
            r#"hl.dsp.exec_cmd("uwsm-app '--' 'editor.desktop' '/tmp/it'\\''s \"%2\".txt'", { workspace = "5 silent" })"#
        );
        assert_eq!(second[2], OsString::from("exec"));
        assert_eq!(
            second[3].to_string_lossy(),
            r#"[workspace 5 silent] uwsm-app '--' 'editor.desktop' '/tmp/it'\''s "%2".txt'"#
        );
    }
}
