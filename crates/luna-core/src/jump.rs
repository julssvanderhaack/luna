//! «Ir a una carpeta», Ctrl+P (JMP-02 to 06): the folders offered, how what
//! is typed picks among them, and when a visit is worth telling zoxide.
//!
//! Luna 1.5.1 asks zoxide and reads the folders from the interface's thread
//! when the window opens (up to 1.5 s stopped, more with a bookmark on a
//! network that is down). Here [`zoxide_list`] and [`gather`] are the two
//! slow parts, to be called from another thread; [`rank`] is instant and
//! touches nothing.

use crate::filter::fold;
use std::collections::HashSet;
use std::ffi::OsString;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// JMP-04: no more than this many are shown.
pub const SHOWN: usize = 60;
/// JMP-02: how long zoxide is waited for.
pub const ZOXIDE_WAIT: Duration = Duration::from_millis(1500);
/// JMP-06: how long the user has to stay in a folder for it to count.
pub const VISIT_WAIT: Duration = Duration::from_millis(1500);
/// JMP-02: what a bookmark is worth, and a folder right inside one.
const BOOKMARK: f64 = 1.0;
const INSIDE: f64 = 0.5;

/// A folder that can be gone to, and how much it is used.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub path: PathBuf,
    pub score: f64,
}

/// JMP-02: what `zoxide` is asked.
pub fn zoxide_query_args() -> [&'static str; 3] {
    ["query", "--list", "--score"]
}

/// JMP-06: what `zoxide` is told of a visit.
pub fn zoxide_add_args(folder: &Path) -> Vec<OsString> {
    vec!["add".into(), "--".into(), folder.into()]
}

/// JMP-02: the answer of `zoxide query --list --score`, one `score path`
/// per line with the score to the right of its column. A path may hold
/// spaces, also at its end.
pub fn parse_zoxide(output: &str) -> Vec<Place> {
    let mut out = Vec::new();
    for line in output.lines() {
        let line = line.trim_start().trim_end_matches('\r');
        let Some((score, path)) = line.split_once(' ') else {
            continue;
        };
        let path = path.trim_start();
        if !path.is_empty() {
            out.push(Place {
                path: PathBuf::from(path),
                // What is not a number counts as nothing, and still is a folder.
                score: score.parse().unwrap_or(0.0),
            });
        }
    }
    out
}

/// JMP-02: runs `zoxide query --list --score` and gives what it wrote.
/// `program` is `zoxide` as this system wants it started
/// (`luna_platform::run::background_command("zoxide")`); the arguments are
/// added here. `None` if it is not installed, fails, or has not finished
/// after `wait`: then it is killed. It blocks for that long at most: not
/// for the interface's thread.
pub fn zoxide_list(mut program: Command, wait: Duration) -> Option<String> {
    program
        .args(zoxide_query_args())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = program.spawn().ok()?;
    let mut pipe = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let read = pipe.read_to_end(&mut all);
        let _ = tx.send(read.map(|_| all));
    });
    match rx.recv_timeout(wait) {
        Ok(read) => {
            let status = child.wait().ok()?;
            let all = read.ok()?;
            status.success().then(|| String::from_utf8_lossy(&all).into_owned())
        }
        Err(_) => {
            // Killing it closes the pipe, and the reading thread ends.
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

/// JMP-02: the folders offered, in this order and none twice: those of
/// zoxide with their score, the bookmarks (1.0), and the folders that are
/// not hidden right inside `home` and inside each bookmark (0.5), so that a
/// folder is found before zoxide has seen it. Only folders that exist. The
/// result is sorted by score, the highest first, keeping this order among
/// equals. It reads the disk: not for the interface's thread.
pub fn gather(zoxide: Option<&str>, home: &Path, bookmarks: &[PathBuf]) -> Vec<Place> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut out: Vec<Place> = Vec::new();
    let mut add = |path: PathBuf, score: f64| {
        if seen.insert(path.clone()) {
            out.push(Place { path, score });
        }
    };
    for place in zoxide.map(parse_zoxide).unwrap_or_default() {
        if place.path.is_dir() {
            add(place.path, place.score);
        }
    }
    let mut bases = vec![home.to_owned()];
    for bookmark in bookmarks {
        if bookmark.is_dir() {
            bases.push(bookmark.clone());
            add(bookmark.clone(), BOOKMARK);
        }
    }
    for base in bases {
        let Ok(items) = std::fs::read_dir(&base) else {
            continue;
        };
        let mut inside: Vec<PathBuf> = items
            .flatten()
            .filter(|item| !crate::search::is_hidden(item))
            .map(|item| item.path())
            // A link to a folder is a folder to go to.
            .filter(|path| path.is_dir())
            .collect();
        // The system lists in no order: by name, so the list does not jump about.
        inside.sort();
        for path in inside {
            add(path, INSIDE);
        }
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out
}

/// JMP-03, JMP-04: the places that go with what was typed, the best first,
/// [`SHOWN`] at most. The text is split at spaces, and **every** word must
/// be somewhere in the path, in any order, capitals and accents ignored
/// (SRCH-11). First the folders called exactly like one of the words, then
/// those whose name holds one, then the rest; in each lot, by score. With
/// nothing typed, all of them. An empty answer is «Sin coincidencias».
pub fn rank<'a>(places: &'a [Place], query: &str) -> Vec<&'a Place> {
    let folded = fold(query);
    let words: Vec<&str> = folded.split_whitespace().collect();
    let mut hits: Vec<(u8, &Place)> = Vec::new();
    for place in places {
        let hay = fold(&place.path.to_string_lossy());
        if !words.iter().all(|w| hay.contains(w)) {
            continue;
        }
        let name = fold(&place.path.file_name().unwrap_or_default().to_string_lossy());
        let rank = if words.is_empty() || words.iter().any(|w| name == *w) {
            0
        } else if words.iter().any(|w| name.contains(w)) {
            1
        } else {
            2
        };
        hits.push((rank, place));
    }
    // Stable: equal ones stay as they came.
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.score.total_cmp(&a.1.score)));
    hits.into_iter().take(SHOWN).map(|(_, place)| place).collect()
}

/// JMP-04: a path as the list shows it, with `~` for the user's folder.
pub fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) if !home.as_os_str().is_empty() => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.to_string_lossy()),
        _ => path.to_string_lossy().into_owned(),
    }
}

/// JMP-05: where the selection goes with ↑/↓ (`by` ∓1) and RePág/AvPág
/// (∓10): it stops at the ends, it does not go round.
pub fn step(current: usize, by: isize, count: usize) -> usize {
    current.saturating_add_signed(by).min(count.saturating_sub(1))
}

/// JMP-06, PAN-09: is this a folder worth telling zoxide about? A local
/// folder by its full path; not what the session mounts under `/run/user`
/// (remote places), nor a network share of Windows.
pub fn worth_recording(folder: &Path) -> bool {
    let text = folder.to_string_lossy();
    folder.is_absolute() && !folder.starts_with("/run/user") && !text.starts_with(r"\\") && !text.starts_with("//")
}

/// JMP-06: remembers the last folder told, so that it is not told twice in
/// a row. The window calls [`Visits::should_record`] once the user has
/// stayed [`VISIT_WAIT`] in a folder, and starts `zoxide add` if it says so.
#[derive(Clone, Debug, Default)]
pub struct Visits {
    last: Option<PathBuf>,
    /// Folders that are never told: the trash (Luna 1.5.1 told it too).
    pub never: Vec<PathBuf>,
}

impl Visits {
    pub fn should_record(&mut self, folder: &Path) -> bool {
        if !worth_recording(folder) || self.last.as_deref() == Some(folder) || self.never.iter().any(|n| folder.starts_with(n)) {
            return false;
        }
        self.last = Some(folder.to_owned());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-jump-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn places(list: &[(&str, f64)]) -> Vec<Place> {
        list.iter()
            .map(|(path, score)| Place {
                path: PathBuf::from(path),
                score: *score,
            })
            .collect()
    }

    fn paths(found: Vec<&Place>) -> Vec<String> {
        found.iter().map(|p| p.path.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn jmp_02_what_zoxide_answers() {
        let text = "  44.0 /home/ana/src/luna\n 120.5 /home/ana/Mis documentos\n   2.0 /tmp/con espacio final \n\nsin-espacio\n   x.y /raro\r\n";
        assert_eq!(
            parse_zoxide(text),
            places(&[
                ("/home/ana/src/luna", 44.0),
                ("/home/ana/Mis documentos", 120.5),
                ("/tmp/con espacio final ", 2.0),
                ("/raro", 0.0)
            ])
        );
        assert!(parse_zoxide("").is_empty());
        assert_eq!(zoxide_query_args(), ["query", "--list", "--score"]);
        assert_eq!(zoxide_add_args(Path::new("/a b")), ["add", "--", "/a b"]);
    }

    #[test]
    fn jmp_02_sources_in_order_none_twice_only_folders_that_exist() {
        let d = temp("gather");
        let home = d.join("home");
        for folder in [
            "home/src/luna",
            "home/Documentos",
            "home/.config",
            "home/Música",
            "marcado/dentro",
            "marcado/.oculta",
            "otro",
        ] {
            std::fs::create_dir_all(d.join(folder)).unwrap();
        }
        std::fs::write(home.join("archivo.txt"), b"").unwrap();
        let zoxide = format!(
            "  10.0 {0}/home/src/luna\n   3.0 {0}/ya-no-existe\n   0.2 {0}/home/Documentos\n  10.0 {0}/home/src/luna\n   7.0 {0}/home/archivo.txt\n",
            d.display()
        );
        // A bookmark that is there, one that is not, and one zoxide already gave.
        let bookmarks = [d.join("marcado"), d.join("borrado"), home.join("src/luna")];
        let got = gather(Some(&zoxide), &home, &bookmarks);
        let got: Vec<(String, f64)> = got
            .iter()
            .map(|p| (p.path.strip_prefix(&d).unwrap().to_string_lossy().replace('\\', "/"), p.score))
            .collect();
        let want = [
            ("home/src/luna", 10.0),
            ("marcado", 1.0),
            // Right inside home and inside each bookmark; no hidden ones, no files.
            ("home/Música", 0.5),
            ("home/src", 0.5),
            ("marcado/dentro", 0.5),
            // What zoxide knows keeps zoxide's score, however low.
            ("home/Documentos", 0.2),
        ];
        assert_eq!(got, want.map(|(p, s)| (p.to_string(), s)));
        // Without zoxide: the bookmarks and what is inside.
        let got = gather(None, &home, &bookmarks);
        let got: Vec<String> = got
            .iter()
            .map(|p| p.path.strip_prefix(&d).unwrap().to_string_lossy().replace('\\', "/"))
            .collect();
        assert_eq!(
            got,
            ["marcado", "home/src/luna", "home/Documentos", "home/Música", "home/src", "marcado/dentro"]
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn jmp_03_every_word_in_any_order_without_case_or_accents() {
        let all = places(&[
            ("/home/ana/src/luna", 9.0),
            ("/home/ana/Música/Luna Nueva", 8.0),
            ("/home/ana/src/cid", 7.0),
            ("/srv/datos", 1.0),
        ]);
        // The example of the requirement: «luna src» finds ~/src/luna.
        assert_eq!(paths(rank(&all, "luna src")), ["/home/ana/src/luna"]);
        assert_eq!(paths(rank(&all, "src luna")), ["/home/ana/src/luna"]);
        assert_eq!(paths(rank(&all, "  MUSICA   nueva ")), ["/home/ana/Música/Luna Nueva"]);
        assert_eq!(paths(rank(&all, "ana")).len(), 3);
        // Nothing fits: the window says «Sin coincidencias».
        assert!(rank(&all, "luna datos").is_empty());
        // Nothing typed: all, as they came.
        assert_eq!(rank(&all, "").len(), 4);
        assert_eq!(paths(rank(&all, "   ")), paths(all.iter().collect()));
    }

    #[test]
    fn jmp_03_exact_name_first_then_part_of_the_name_then_the_rest() {
        let all = places(&[
            ("/home/ana/luna/docs", 90.0),
            ("/home/ana/lunatico", 50.0),
            ("/home/ana/src/luna", 5.0),
            ("/home/ana/src/Luna", 7.0),
            ("/home/ana/mi-luna", 60.0),
        ]);
        assert_eq!(
            paths(rank(&all, "luna")),
            [
                // Called exactly that, by score; capitals do not matter.
                "/home/ana/src/Luna",
                "/home/ana/src/luna",
                // The name holds it, by score.
                "/home/ana/mi-luna",
                "/home/ana/lunatico",
                // Only the path does, however high the score.
                "/home/ana/luna/docs",
            ]
        );
        // With several words, one that is the name is enough.
        assert_eq!(paths(rank(&all, "ana docs"))[0], "/home/ana/luna/docs");
    }

    #[test]
    fn jmp_04_sixty_at_most_and_the_home_as_a_tilde() {
        let many: Vec<Place> = (0..200)
            .map(|i| Place {
                path: PathBuf::from(format!("/datos/carpeta{i}")),
                score: i as f64,
            })
            .collect();
        let shown = rank(&many, "carpeta");
        assert_eq!(shown.len(), SHOWN);
        // The sixty best, not the first sixty.
        assert_eq!(shown[0].path, Path::new("/datos/carpeta199"));
        assert_eq!(rank(&many, "").len(), SHOWN);

        let sep = std::path::MAIN_SEPARATOR;
        let home = Path::new("/home/ana");
        assert_eq!(tilde(home, home), "~");
        assert_eq!(tilde(&home.join("src").join("luna"), home), format!("~{sep}src{sep}luna"));
        assert_eq!(tilde(Path::new("/home/anabel/x"), home), "/home/anabel/x");
        assert_eq!(tilde(Path::new("/srv"), home), "/srv");
    }

    #[test]
    fn jmp_05_the_selection_stops_at_the_ends() {
        assert_eq!(step(0, 1, 5), 1);
        assert_eq!(step(4, 1, 5), 4);
        assert_eq!(step(0, -1, 5), 0);
        assert_eq!(step(2, 10, 60), 12);
        assert_eq!(step(55, 10, 60), 59);
        assert_eq!(step(3, -10, 60), 0);
        assert_eq!(step(0, 1, 0), 0);
    }

    #[cfg(unix)]
    #[test]
    fn jmp_06_which_visits_are_told() {
        assert!(worth_recording(Path::new("/home/ana/src")));
        assert!(!worth_recording(Path::new("relativa/carpeta")));
        assert!(!worth_recording(Path::new("/run/user/1000/gvfs/sftp:host=x/datos")));
        assert!(worth_recording(Path::new("/run/usera")));
        assert!(!worth_recording(Path::new("//servidor/recurso")));
        let mut visits = Visits {
            never: vec![PathBuf::from("/home/ana/.local/share/Trash")],
            ..Visits::default()
        };
        assert!(visits.should_record(Path::new("/home/ana")));
        // Not twice in a row…
        assert!(!visits.should_record(Path::new("/home/ana")));
        assert!(visits.should_record(Path::new("/home/ana/src")));
        // …but again after another one.
        assert!(visits.should_record(Path::new("/home/ana")));
        // What is not told does not count as the last one.
        assert!(!visits.should_record(Path::new("/run/user/1000/x")));
        assert!(!visits.should_record(Path::new("/home/ana/.local/share/Trash/files")));
        assert!(!visits.should_record(Path::new("/home/ana")));
        assert_eq!(VISIT_WAIT, Duration::from_millis(1500));
    }

    #[test]
    fn jmp_02_without_zoxide_there_is_no_list() {
        assert_eq!(zoxide_list(Command::new("luna-rs-no-existe-este-programa"), ZOXIDE_WAIT), None);
    }

    /// Stand-ins for zoxide: one that answers, one that fails, one that hangs.
    #[cfg(unix)]
    #[test]
    fn jmp_02_zoxide_is_waited_for_only_so_long() {
        let sh = |script: &str| {
            let mut c = Command::new("sh");
            c.args(["-c", script, "sh"]);
            c
        };
        // It is called with the three words, and what it writes is the answer.
        let out = zoxide_list(sh(r#"printf '  1.0 /a %s\n' "$*""#), ZOXIDE_WAIT).unwrap();
        assert_eq!(parse_zoxide(&out), places(&[("/a query --list --score", 1.0)]));
        assert_eq!(zoxide_list(sh("echo ' 1.0 /a'; exit 1"), ZOXIDE_WAIT), None);
        let started = std::time::Instant::now();
        assert_eq!(zoxide_list(sh("echo ' 1.0 /a'; exec sleep 30"), Duration::from_millis(200)), None);
        assert!(started.elapsed() < Duration::from_secs(10), "it waited for the program");
    }
}
