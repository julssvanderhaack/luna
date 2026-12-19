//! The user's own actions (ACT-01 to 08): programs in a folder of the
//! settings that show up in the menu «Acciones» for the files they say they
//! are for, and are run with the selection as their arguments.
//!
//! The folder is read each time the menu opens; nothing is remembered.

use crate::i18n::{tr, Lang};
use crate::i18n_tools::fill;
use crate::proc::{self, Cmd};
use crate::sort::NameOrder;
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// ACT-02: what `ejemplo.sh` holds: the explanation, and something to copy.
pub const EXAMPLE: &str = "#!/bin/sh
# Nombre: Convertir a MP3
# Tipos: audio/*; video/*
# Terminal: sí
#
# Las acciones de Luna son programas de esta carpeta. Reciben los archivos
# seleccionados como argumentos y se ejecutan en la carpeta que los contiene.
# Haz este archivo ejecutable (chmod +x) para que salga en el menú.
for f in \"$@\"; do
  ffmpeg -n -i \"$f\" -q:a 2 \"${f%.*}.mp3\"
done
";

/// ACT-01: the folder, below the folder of the user's settings
/// (`$XDG_CONFIG_HOME`, `%APPDATA%`): `luna/acciones`.
pub fn folder(config_home: &Path) -> PathBuf {
    config_home.join("luna").join("acciones")
}

/// ACT-02: makes the folder if it is not there, with the example in it —
/// **not** executable, so that it is not in the menu. `true` when it made it.
pub fn ensure_folder(dir: &Path) -> std::io::Result<bool> {
    if dir.is_dir() {
        return Ok(false);
    }
    std::fs::create_dir_all(dir)?;
    // `.sh` is not among what Windows runs, so the example is out there too.
    std::fs::write(dir.join("ejemplo.sh"), EXAMPLE)?;
    Ok(true)
}

/// One action, as its file describes it (ACT-03).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub path: PathBuf,
    /// What the menu shows.
    pub name: String,
    /// What it is for; empty means any file.
    pub types: Vec<String>,
    /// It wants a terminal to run in.
    pub terminal: bool,
}

/// ACT-03: reads the header: among the first 30 lines of the first 4096
/// bytes, the ones like `# Key: value`. Keys in any case: `Nombre`/`Name`,
/// `Tipos`/`Types` (parted by `;`, `,` or spaces), `Terminal`. On Windows
/// `REM` and `::` start a comment too. With no name, the file's own without
/// its last extension.
pub fn parse_header(head: &[u8], file_name: &str) -> (String, Vec<String>, bool) {
    let head = &head[..head.len().min(4096)];
    let text = String::from_utf8_lossy(head);
    let (mut name, mut types, mut terminal) = (String::new(), Vec::new(), false);
    for line in text.lines().take(30) {
        let line = line.trim_end();
        let lower = line.to_lowercase();
        let rest = if let Some(r) = line.strip_prefix('#') {
            r
        } else if let Some(r) = line.strip_prefix("::") {
            r
        } else if lower.starts_with("rem ") {
            &line[4..]
        } else {
            continue;
        };
        let Some((key, value)) = rest.split_once(':') else { continue };
        let key = key.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let value = value.trim();
        match key.to_lowercase().as_str() {
            "nombre" | "name" => name = value.to_string(),
            "tipos" | "types" => types = value.split([';', ',', ' ', '\t']).filter(|t| !t.is_empty()).map(String::from).collect(),
            "terminal" => terminal = matches!(value.to_lowercase().as_str(), "sí" | "si" | "yes" | "true" | "1"),
            _ => {}
        }
    }
    if name.is_empty() {
        name = Path::new(file_name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| file_name.to_string());
    }
    (name, types, terminal)
}

/// ACT-01: is this file a program the menu may offer? On Unix, a file that
/// may be run; on Windows there is no such mark, and the extension says.
pub fn is_program(path: &Path, windows: bool) -> bool {
    if windows {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        return path.is_file() && ["ps1", "bat", "cmd", "exe", "py"].contains(&ext.as_str()) && !path.to_string_lossy().to_lowercase().contains(".ejemplo");
    }
    proc::runnable(path)
}

/// ACT-01: the programs of the folder itself (not of folders inside it),
/// by the name the menu shows, as the language orders names.
pub fn discover(dir: &Path, lang: Lang) -> Vec<Action> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut actions: Vec<Action> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_program(p, cfg!(windows)))
        .map(|path| {
            let mut head = Vec::new();
            if let Ok(f) = std::fs::File::open(&path) {
                let _ = f.take(4096).read_to_end(&mut head);
            }
            let (name, types, terminal) = parse_header(&head, &path.file_name().unwrap_or_default().to_string_lossy());
            Action { path, name, types, terminal }
        })
        .collect();
    let order = NameOrder::new(lang);
    actions.sort_by(|a, b| order.compare(&a.name, &b.name).then_with(|| a.path.cmp(&b.path)));
    actions
}

/// ACT-04: a pattern over a whole MIME type: `*` is any run of characters
/// that does not cross a `/`, `?` is one of them.
pub fn mime_matches(pattern: &str, mime: &str) -> bool {
    fn go(p: &[char], m: &[char]) -> bool {
        match p.split_first() {
            None => m.is_empty(),
            Some(('*', rest)) => (0..=m.len()).take_while(|i| *i == 0 || m[i - 1] != '/').any(|i| go(rest, &m[i..])),
            Some(('?', rest)) => m.split_first().is_some_and(|(c, tail)| *c != '/' && go(rest, tail)),
            Some((c, rest)) => m.split_first().is_some_and(|(d, tail)| c.eq_ignore_ascii_case(d) && go(rest, tail)),
        }
    }
    go(&pattern.chars().collect::<Vec<_>>(), &mime.chars().collect::<Vec<_>>())
}

/// ACT-04: is the action for this selection? Each item is its MIME type
/// and whether it is a folder; **all** of them must fit some type.
pub fn fits(action: &Action, selection: &[(&str, bool)]) -> bool {
    !selection.is_empty()
        && selection.iter().all(|(mime, is_dir)| {
            if action.types.is_empty() {
                // For any file, but not for folders.
                return !is_dir;
            }
            action.types.iter().any(|t| match t.to_lowercase().as_str() {
                "*" => true,
                "carpeta" | "carpetas" | "folder" | "inode/directory" => *is_dir,
                pattern => !is_dir && mime_matches(pattern, mime),
            })
        })
}

/// ACT-05: the ones the submenu shows for a selection.
pub fn for_selection<'a>(actions: &'a [Action], selection: &[(&str, bool)]) -> Vec<&'a Action> {
    actions.iter().filter(|a| fits(a, selection)).collect()
}

/// ACT-05: the fixed texts of the submenu: its name, the entry (disabled)
/// when none fits, and the one after the separator.
pub fn menu_texts(lang: Lang) -> [&'static str; 3] {
    [tr(lang, "Acciones"), tr(lang, "Ninguna para esto"), tr(lang, "Abrir la carpeta de acciones")]
}

/// ACT-06, ACT-07: how the action is started: the program itself with the
/// paths as its arguments, in `folder` (the one shown; in a virtual place,
/// the one of the first item). One that wants a terminal goes after the
/// words of `terminal` (the setting `terminal/command`; empty means
/// `xdg-terminal-exec`, or `wt.exe` on Windows). On Windows a script goes
/// through what runs it. `None` when the setting has no program in it.
pub fn command(action: &Action, paths: &[PathBuf], folder: &Path, terminal: &str, windows: bool) -> Option<Cmd> {
    let mut words: Vec<std::ffi::OsString> = Vec::new();
    if action.terminal {
        let default = if windows { "wt.exe" } else { "xdg-terminal-exec" };
        let typed = proc::split_words(if terminal.trim().is_empty() { default } else { terminal });
        if typed.first().is_none_or(|w| w.is_empty()) {
            return None;
        }
        words.extend(typed.into_iter().map(Into::into));
    }
    if windows {
        match action.path.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
            Some("ps1") => words.extend(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File"].map(Into::into)),
            Some("py") => words.push("py.exe".into()),
            Some("bat" | "cmd") => words.extend(["cmd.exe", "/c"].map(Into::into)),
            _ => {}
        }
    }
    words.push(action.path.clone().into());
    words.extend(paths.iter().map(|p| p.clone().into_os_string()));
    let program = words.remove(0);
    Some(Cmd::new(program).args(words).dir(folder))
}

/// ACT-08: nothing is said unless it fails. What the status bar says then:
/// the last line of what it wrote as errors, or its exit code.
pub fn failure_text(action: &Action, result: &Result<proc::Output, proc::RunError>, lang: Lang) -> Option<String> {
    match result {
        Ok(out) if out.ok() => None,
        Ok(out) => {
            let last = proc::last_lines(&out.stderr_text(), 1);
            let why = if last.is_empty() {
                fill(tr(lang, "código %1"), &[&out.code.map_or("?".to_string(), |c| c.to_string())])
            } else {
                last
            };
            Some(fill(tr(lang, "«%1» falló: %2"), &[&action.name, &why]))
        }
        // ACT-07: with a terminal, what did not start is the terminal.
        Err(_) if action.terminal => Some(fill(tr(lang, "No se pudo abrir el terminal para «%1»"), &[&action.name])),
        Err(_) => Some(fill(tr(lang, "No se pudo ejecutar «%1»"), &[&action.name])),
    }
}

/// ACT-06, ACT-08: runs it to its end and gives what to say, if anything.
/// Meant for a thread of its own; it goes on though the panel is closed.
pub fn run(action: &Action, paths: &[PathBuf], folder: &Path, terminal: &str, lang: Lang) -> Option<String> {
    let Some(cmd) = command(action, paths, folder, terminal, cfg!(windows)) else {
        return Some(fill(tr(lang, "No se pudo abrir el terminal para «%1»"), &[&action.name]));
    };
    failure_text(action, &proc::run(&cmd, None, None, None), lang)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-act-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[cfg(unix)]
    fn script(dir: &Path, name: &str, text: &str, executable: bool) -> PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        let p = dir.join(name);
        fs::write(&p, text).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(if executable { 0o755 } else { 0o644 })).unwrap();
        p
    }

    fn action(types: &[&str], terminal: bool) -> Action {
        Action {
            path: PathBuf::from("/c/luna/acciones/hacer.sh"),
            name: "Hacer".into(),
            types: types.iter().map(|t| t.to_string()).collect(),
            terminal,
        }
    }

    #[cfg(unix)]
    #[test]
    fn act_01_02_the_folder_and_its_example() {
        let d = temp("folder");
        let dir = folder(&d);
        assert_eq!(dir, d.join("luna/acciones"));
        // It is made with the example, which is not a program yet.
        assert!(ensure_folder(&dir).unwrap());
        assert_eq!(fs::read_to_string(dir.join("ejemplo.sh")).unwrap(), EXAMPLE);
        assert!(EXAMPLE.starts_with("#!/bin/sh\n# Nombre: Convertir a MP3\n# Tipos: audio/*; video/*\n# Terminal: sí\n#\n"));
        assert!(EXAMPLE.ends_with("for f in \"$@\"; do\n  ffmpeg -n -i \"$f\" -q:a 2 \"${f%.*}.mp3\"\ndone\n"));
        assert!(discover(&dir, Lang::Es).is_empty(), "the example is not in the menu");
        // A second time nothing is touched.
        fs::remove_file(dir.join("ejemplo.sh")).unwrap();
        assert!(!ensure_folder(&dir).unwrap());
        assert!(!dir.join("ejemplo.sh").exists());

        // Programs only, of the folder itself, by the name shown.
        script(&dir, "z-primero.sh", "#!/bin/sh\n# Nombre: árbol de carpetas\n", true);
        script(&dir, "a-ultimo.sh", "#!/bin/sh\n# Name: Zip rápido\n# Types: carpeta\n", true);
        script(&dir, "sin-cabecera.tar.sh", "#!/bin/sh\n", true);
        script(&dir, "no-ejecutable.sh", "#!/bin/sh\n# Nombre: Aaa\n", false);
        fs::create_dir_all(dir.join("sub")).unwrap();
        script(&dir.join("sub"), "dentro.sh", "#!/bin/sh\n", true);
        let found = discover(&dir, Lang::Es);
        assert_eq!(
            found.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            ["árbol de carpetas", "sin-cabecera.tar", "Zip rápido"]
        );
        assert_eq!(found[2].types, ["carpeta"]);
        // Read again each time: no cache.
        fs::remove_file(dir.join("z-primero.sh")).unwrap();
        assert_eq!(discover(&dir, Lang::Es).len(), 2);
        assert!(discover(&d.join("no-existe"), Lang::Es).is_empty());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn act_03_header() {
        let (name, types, terminal) = parse_header(EXAMPLE.as_bytes(), "ejemplo.sh");
        assert_eq!(
            (name.as_str(), types, terminal),
            ("Convertir a MP3", vec!["audio/*".to_string(), "video/*".to_string()], true)
        );
        // Any case, any spacing, the three separators.
        let (name, types, terminal) = parse_header(
            b"#!/usr/bin/env python3\n#   NAME :  Subir a la nube  \n#tipos:image/png,image/jpeg text/*;;carpeta\n# terminal: No\n",
            "x.py",
        );
        assert_eq!(name, "Subir a la nube");
        assert_eq!(types, ["image/png", "image/jpeg", "text/*", "carpeta"]);
        assert!(!terminal);
        for yes in ["sí", "si", "yes", "true", "1", "SÍ", "Yes"] {
            assert!(parse_header(format!("# Terminal: {yes}\n").as_bytes(), "x").2, "{yes}");
        }
        assert!(!parse_header(b"# Terminal: quiz\xc3\xa1s\n", "x").2);
        // With no name: the file's, without its last extension.
        assert_eq!(parse_header(b"#!/bin/sh\necho hola\n", "copia.de.seguridad.sh").0, "copia.de.seguridad");
        assert_eq!(parse_header(b"", "sin-extension").0, "sin-extension");
        // What is not a comment, or has no key, is not the header.
        assert_eq!(parse_header(b"Nombre: no\n# una frase: con dos puntos\n# Nombre: s\xc3\xad\n", "x").0, "sí");
        // Only the first 30 lines, of the first 4096 bytes.
        let late = format!("{}# Nombre: tarde\n", "#\n".repeat(30));
        assert_eq!(parse_header(late.as_bytes(), "x.sh").0, "x");
        let just = format!("{}# Nombre: a tiempo\n", "#\n".repeat(29));
        assert_eq!(parse_header(just.as_bytes(), "x.sh").0, "a tiempo");
        let far = format!("# {}\n# Nombre: lejos\n", "x".repeat(5000));
        assert_eq!(parse_header(far.as_bytes(), "x.sh").0, "x");
        // Windows: `REM` and `::` are comments too.
        assert_eq!(
            parse_header(b"@echo off\r\nREM Nombre: Por lotes\r\n:: Tipos: text/*\r\n", "x.bat"),
            ("Por lotes".into(), vec!["text/*".into()], false)
        );
    }

    #[test]
    fn act_04_05_what_an_action_is_for() {
        assert!(mime_matches("audio/*", "audio/mpeg") && mime_matches("*/*", "text/plain") && mime_matches("image/jp?g", "image/jpeg"));
        assert!(mime_matches("text/plain", "text/plain") && mime_matches("application/*zip*", "application/x-7z-compressed-zip"));
        // `*` does not cross the `/`.
        assert!(!mime_matches("*", "audio/mpeg") && !mime_matches("audio*", "audio/mpeg") && !mime_matches("audio/*", "video/mp4"));
        assert!(!mime_matches("text/plain", "text/plain2") && !mime_matches("a?b", "a/b"));

        let file = |m: &'static str| (m, false);
        let dir = ("inode/directory", true);
        // No types: any file, no folders.
        assert!(fits(&action(&[], false), &[file("text/plain"), file("image/png")]));
        assert!(!fits(&action(&[], false), &[file("text/plain"), dir]));
        // All of the selection must fit some type.
        let media = action(&["audio/*", "video/*"], false);
        assert!(fits(&media, &[file("audio/mpeg"), file("video/mp4")]));
        assert!(!fits(&media, &[file("audio/mpeg"), file("text/plain")]));
        assert!(!fits(&media, &[dir]));
        // Folders, by any of their four names; and only folders.
        for word in ["carpeta", "carpetas", "folder", "inode/directory", "Carpeta"] {
            assert!(fits(&action(&[word], false), &[dir]), "{word}");
            assert!(!fits(&action(&[word], false), &[file("text/plain")]), "{word}");
        }
        // `*`: everything, folders too; a mix needs both kinds named.
        assert!(fits(&action(&["*"], false), &[dir, file("text/plain")]));
        assert!(fits(&action(&["carpeta", "text/*"], false), &[dir, file("text/plain")]));
        assert!(!fits(&action(&["*/*"], false), &[dir]), "a pattern is for files");
        assert!(!fits(&action(&["*"], false), &[]));

        let all = [media.clone(), action(&[], false), action(&["carpeta"], false)];
        assert_eq!(for_selection(&all, &[file("audio/mpeg")]).len(), 2);
        assert_eq!(for_selection(&all, &[dir]).len(), 1);
        assert!(for_selection(&all[..1], &[file("text/plain")]).is_empty(), "then «Ninguna para esto»");
        assert_eq!(menu_texts(Lang::Es), ["Acciones", "Ninguna para esto", "Abrir la carpeta de acciones"]);
    }

    #[test]
    fn act_06_07_how_it_is_started() {
        let paths = [PathBuf::from("/m/a b.mp3"), PathBuf::from("/m/-raro.mp3")];
        // The program itself, the paths as arguments, in the folder shown.
        let c = command(&action(&[], false), &paths, Path::new("/m"), "", false).unwrap();
        assert_eq!(
            (c.program.to_str(), c.argv(), c.dir.as_deref()),
            (
                Some("/c/luna/acciones/hacer.sh"),
                vec!["/m/a b.mp3".to_string(), "/m/-raro.mp3".to_string()],
                Some(Path::new("/m"))
            )
        );
        // In a terminal: the words of the setting, then the program and the paths.
        let c = command(&action(&[], true), &paths, Path::new("/m"), "", false).unwrap();
        assert_eq!(
            (c.program.to_str(), c.argv()),
            (
                Some("xdg-terminal-exec"),
                vec!["/c/luna/acciones/hacer.sh".to_string(), "/m/a b.mp3".to_string(), "/m/-raro.mp3".to_string()]
            )
        );
        let c = command(&action(&[], true), &paths[..1], Path::new("/m"), "kitty --title 'Una acción' -e", false).unwrap();
        assert_eq!(
            (c.program.to_str(), c.argv()),
            (
                Some("kitty"),
                vec![
                    "--title".to_string(),
                    "Una acción".to_string(),
                    "-e".to_string(),
                    "/c/luna/acciones/hacer.sh".to_string(),
                    "/m/a b.mp3".to_string()
                ]
            )
        );
        assert_eq!(command(&action(&[], true), &paths, Path::new("/m"), "''", false), None);
        // Windows: a script goes through what runs it; the terminal is `wt.exe`.
        let ps = Action {
            path: PathBuf::from("C:\\a\\hacer.PS1"),
            ..action(&[], true)
        };
        let c = command(&ps, &paths[..1], Path::new("/m"), "", true).unwrap();
        assert_eq!(
            (c.program.to_str(), c.argv()),
            (
                Some("wt.exe"),
                vec![
                    "powershell.exe".to_string(),
                    "-NoProfile".into(),
                    "-ExecutionPolicy".into(),
                    "Bypass".into(),
                    "-File".into(),
                    "C:\\a\\hacer.PS1".into(),
                    "/m/a b.mp3".into()
                ]
            )
        );
        assert!(!is_program(Path::new("/no/existe.exe"), true));
    }

    #[test]
    fn act_08_only_failures_are_told() {
        let a = action(&[], false);
        let out = |code, stderr: &str| {
            Ok(proc::Output {
                code,
                stderr: stderr.as_bytes().to_vec(),
                ..proc::Output::default()
            })
        };
        assert_eq!(failure_text(&a, &out(Some(0), "avisos que no importan\n"), Lang::Es), None);
        assert_eq!(
            failure_text(&a, &out(Some(2), "uno\nno encuentro ffmpeg\n\n"), Lang::Es).as_deref(),
            Some("«Hacer» falló: no encuentro ffmpeg")
        );
        assert_eq!(failure_text(&a, &out(Some(3), ""), Lang::Es).as_deref(), Some("«Hacer» falló: código 3"));
        let missing = Err(proc::RunError::Missing("hacer.sh".into()));
        assert_eq!(failure_text(&a, &missing, Lang::Es).as_deref(), Some("No se pudo ejecutar «Hacer»"));
        assert_eq!(
            failure_text(&action(&[], true), &missing, Lang::Es).as_deref(),
            Some("No se pudo abrir el terminal para «Hacer»")
        );
    }

    /// ACT-06 for real: the script gets the paths as they are, one argument
    /// each, and runs in the folder given.
    #[cfg(unix)]
    #[test]
    fn act_06_08_a_real_script() {
        let d = temp("run");
        let work = d.join("trabajo con espacios");
        fs::create_dir_all(&work).unwrap();
        script(
            &d,
            "apunta.sh",
            "#!/bin/sh\n# Nombre: Apuntar\npwd > salida.txt\nfor f in \"$@\"; do echo \"[$f]\" >> salida.txt; done\n",
            true,
        );
        script(&d, "falla.sh", "#!/bin/sh\necho 'antes' >&2\necho 'no pude' >&2\nexit 4\n", true);
        let found = discover(&d, Lang::Es);
        assert_eq!(found.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Apuntar", "falla"]);
        let paths = [work.join("a b.txt"), work.join("$(id); rm -rf x.txt"), work.join("-n")];
        assert_eq!(run(&found[0], &paths, &work, "", Lang::Es), None);
        let written = fs::read_to_string(work.join("salida.txt")).unwrap();
        let lines: Vec<&str> = written.lines().collect();
        assert_eq!(fs::canonicalize(lines[0]).unwrap(), fs::canonicalize(&work).unwrap());
        assert_eq!(
            lines[1..],
            [
                format!("[{}]", paths[0].display()),
                format!("[{}]", paths[1].display()),
                format!("[{}]", paths[2].display())
            ]
        );
        assert_eq!(run(&found[1], &[], &work, "", Lang::Es).as_deref(), Some("«falla» falló: no pude"));
        // A program that is gone by the time it is chosen.
        fs::remove_file(d.join("apunta.sh")).unwrap();
        assert_eq!(run(&found[0], &[], &work, "", Lang::Es).as_deref(), Some("No se pudo ejecutar «Apuntar»"));
        fs::remove_dir_all(&d).unwrap();
    }
}
