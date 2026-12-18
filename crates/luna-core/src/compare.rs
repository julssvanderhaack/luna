//! Comparing the folders of the two panels (CMP-01 to 07): what is only in
//! one, what is newer where, and what to copy to make them the same.
//! Nothing is ever deleted, and the content of the files is not read: size
//! and date decide.

use crate::format;
use crate::i18n::{tr, Lang};
use crate::i18n_tools::fill;
use crate::jobs::{self, Answer, Choice, Control, Kind, Request};
use crate::sort::NameOrder;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// CMP-03: dates this close count as the same: FAT keeps even seconds only,
/// and some copies round the date.
pub const TOLERANCE: i64 = 2;

/// CMP-01: may the two panels be compared? In split view, two different
/// folders, neither a virtual place, an administrator's folder or the trash
/// (`special` says so for each).
pub fn can_compare(split: bool, a: &Path, b: &Path, a_special: bool, b_special: bool) -> bool {
    split && a != b && !a_special && !b_special
}

/// CMP-01: the names the dialog calls the two folders by: their own, and
/// for B its whole path when both are called the same.
pub fn names(a: &Path, b: &Path) -> (String, String) {
    let name = |p: &Path| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned();
    let (na, nb) = (name(a), name(b));
    if na == nb {
        (na, b.to_string_lossy().into_owned())
    } else {
        (na, nb)
    }
}

/// CMP-01: «Comparar «A» con «B»».
pub fn title(a: &Path, b: &Path, lang: Lang) -> String {
    let (na, nb) = names(a, b);
    fill(tr(lang, "Comparar «%1» con «%2»"), &[&na, &nb])
}

/// One side of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    pub size: u64,
    /// Seconds since 1970.
    pub mtime: i64,
    /// A real folder: a link to one is not.
    pub is_dir: bool,
}

/// CMP-03: how the two sides of a row stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    OnlyA,
    OnlyB,
    /// A folder against a file, or the same date with another size: the
    /// user has to decide, and nothing is copied.
    Different,
    Same,
    NewerA,
    NewerB,
}

/// CMP-03, in its order.
pub fn state_of(a: Option<&Side>, b: Option<&Side>) -> State {
    match (a, b) {
        (Some(_), None) => State::OnlyA,
        (None, Some(_)) => State::OnlyB,
        (None, None) => State::Same,
        (Some(a), Some(b)) => {
            if a.is_dir != b.is_dir {
                State::Different
            } else if a.size == b.size && (a.mtime - b.mtime).abs() <= TOLERANCE {
                State::Same
            } else if a.mtime > b.mtime + TOLERANCE {
                State::NewerA
            } else if b.mtime > a.mtime + TOLERANCE {
                State::NewerB
            } else {
                State::Different
            }
        }
    }
}

/// Where a row would be copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    ToA,
    ToB,
}

impl State {
    /// CMP-07: which way this row is copied; `None` for what is the same
    /// and for what only the user can decide.
    pub fn direction(self) -> Option<Direction> {
        match self {
            State::OnlyA | State::NewerA => Some(Direction::ToB),
            State::OnlyB | State::NewerB => Some(Direction::ToA),
            State::Different | State::Same => None,
        }
    }

    /// CMP-04: the «Diferencia» column; `a` and `b` are the names of the folders.
    pub fn text(self, a: &str, b: &str, lang: Lang) -> String {
        match self {
            State::OnlyA => fill(tr(lang, "Solo en «%1»"), &[a]),
            State::OnlyB => fill(tr(lang, "Solo en «%1»"), &[b]),
            State::NewerA => fill(tr(lang, "Más nuevo en «%1»"), &[a]),
            State::NewerB => fill(tr(lang, "Más nuevo en «%1»"), &[b]),
            State::Different => tr(lang, "Distintos, misma fecha").to_string(),
            State::Same => tr(lang, "Iguales").to_string(),
        }
    }

    /// CMP-04: green for what is missing, yellow for what is newer, red for
    /// what must be decided; `None` is dimmed.
    pub fn colour_role(self) -> Option<&'static str> {
        match self {
            State::OnlyA | State::OnlyB => Some("green"),
            State::NewerA | State::NewerB => Some("yellow"),
            State::Different => Some("red"),
            State::Same => None,
        }
    }

    /// CMP-04: the tooltip of the one that has no box to tick.
    pub fn hint(self, lang: Lang) -> Option<&'static str> {
        (self == State::Different).then(|| tr(lang, "Tienen la misma fecha y distinto tamaño: decide tú cuál vale."))
    }
}

/// A row of the table (CMP-04).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// From the two folders down, with `/`.
    pub path: String,
    pub a: Option<Side>,
    pub b: Option<Side>,
    pub state: State,
}

impl Row {
    /// CMP-04: the «Archivo» column: folders end in `/`.
    pub fn label(&self) -> String {
        if self.a.or(self.b).is_some_and(|s| s.is_dir) {
            format!("{}/", self.path)
        } else {
            self.path.clone()
        }
    }

    /// CMP-04: it has a box, ticked from the start.
    pub fn copyable(&self) -> bool {
        self.state.direction().is_some()
    }
}

/// CMP-04: a cell of the A and B columns: `DATE · SIZE`, or «—».
pub fn side_text(side: Option<&Side>, lang: Lang, iec: bool) -> String {
    match side {
        None => "—".to_string(),
        Some(s) if s.is_dir => format::date(s.mtime, format::DateStyle::from_setting(0), lang),
        Some(s) => format!(
            "{} · {}",
            format::date(s.mtime, format::DateStyle::from_setting(0), lang),
            format::size(s.size, iec, lang)
        ),
    }
}

fn listing(dir: &Path, hidden: bool) -> BTreeMap<String, Side> {
    let mut found = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return found };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !hidden && name.starts_with('.') {
            continue;
        }
        // The link itself tells whether it is a real folder; what it leads
        // to gives the size and the date, as a copy would see them.
        let Ok(own) = e.path().symlink_metadata() else { continue };
        let meta = std::fs::metadata(e.path()).unwrap_or_else(|_| own.clone());
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        found.insert(
            name,
            Side {
                size: if own.is_dir() { 0 } else { meta.len() },
                mtime,
                is_dir: own.is_dir(),
            },
        );
    }
    found
}

/// CMP-02: goes down both folders at once, by name as people read it. A
/// folder that is on both sides is entered and makes no row; one that is on
/// one side only is **one** row, without what it holds. `control` stops it
/// (the rows found so far come back) and counts the items seen.
pub fn compare(a: &Path, b: &Path, hidden: bool, lang: Lang, control: &Control) -> Vec<Row> {
    let order = NameOrder::new(lang);
    let mut rows = Vec::new();
    walk(a, b, "", hidden, &order, control, &mut rows);
    rows
}

fn walk(a: &Path, b: &Path, prefix: &str, hidden: bool, order: &NameOrder, control: &Control, rows: &mut Vec<Row>) {
    if control.cancelled() {
        return;
    }
    let (in_a, in_b) = (listing(a, hidden), listing(b, hidden));
    // Names must be exactly the same to be the same item.
    let mut names: Vec<&String> = in_a.keys().chain(in_b.keys().filter(|k| !in_a.contains_key(*k))).collect();
    names.sort_by(|x, y| order.compare(x, y).then_with(|| x.cmp(y)));
    for name in names {
        let (sa, sb) = (in_a.get(name), in_b.get(name));
        let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        control.update(|p| p.files_done += 1);
        if sa.is_some_and(|s| s.is_dir) && sb.is_some_and(|s| s.is_dir) {
            walk(&a.join(name), &b.join(name), &path, hidden, order, control, rows);
            continue;
        }
        rows.push(Row {
            path,
            a: sa.copied(),
            b: sb.copied(),
            state: state_of(sa, sb),
        });
    }
}

/// CMP-05: what the dialog says under the table. `None` while comparing.
pub fn summary(rows: Option<&[Row]>, a: &str, b: &str, lang: Lang) -> String {
    let Some(rows) = rows else { return tr(lang, "Comparando…").to_string() };
    if rows.is_empty() {
        return tr(lang, "Las dos carpetas están vacías.").to_string();
    }
    let count = |s: State| rows.iter().filter(|r| r.state == s).count();
    if rows.iter().all(|r| r.state == State::Same) {
        return fill(tr(lang, "Las dos carpetas tienen lo mismo (%1 archivos)."), &[&rows.len().to_string()]);
    }
    fill(
        tr(
            lang,
            "Faltan en «%2»: %3 · faltan en «%1»: %4 · más nuevos en «%1»: %5 · en «%2»: %6 · distintos: %7",
        ),
        &[
            a,
            b,
            &count(State::OnlyA).to_string(),
            &count(State::OnlyB).to_string(),
            &count(State::NewerA).to_string(),
            &count(State::NewerB).to_string(),
            &count(State::Different).to_string(),
        ],
    )
}

/// CMP-05: the rows the table shows: the equal ones only when asked.
pub fn visible(rows: &[Row], show_same: bool) -> Vec<&Row> {
    rows.iter().filter(|r| show_same || r.state != State::Same).collect()
}

/// CMP-06: the texts of the buttons and of the note.
pub fn button_text(direction: Option<Direction>, a: &str, b: &str, lang: Lang) -> String {
    match direction {
        Some(Direction::ToA) => fill(tr(lang, "← Copiar a «%1»"), &[a]),
        Some(Direction::ToB) => fill(tr(lang, "Copiar a «%1» →"), &[b]),
        None => tr(lang, "Sincronizar los dos").to_string(),
    }
}

pub fn note(lang: Lang) -> &'static str {
    tr(
        lang,
        "Se copia lo marcado que falta en un lado o es más nuevo en el otro; lo más viejo se reemplaza. Nada se borra.",
    )
}

/// CMP-06, CMP-07: what ticked rows are copied in one direction: pairs of
/// «from → to», exact paths. Rows that are the same or that only the user
/// can decide are never in it, ticked or not. A button is active when its
/// plan is not empty.
pub fn plan(a: &Path, b: &Path, rows: &[Row], ticked: &dyn Fn(&Row) -> bool, direction: Direction) -> Vec<(PathBuf, PathBuf)> {
    rows.iter()
        .filter(|r| r.state.direction() == Some(direction) && ticked(r))
        .map(|r| {
            let rel: PathBuf = r.path.split('/').collect();
            match direction {
                Direction::ToB => (a.join(&rel), b.join(&rel)),
                Direction::ToA => (b.join(&rel), a.join(&rel)),
            }
        })
        .collect()
}

/// CMP-07: the job of one direction: a copy to exact paths, for
/// [`jobs::run`]. It cannot be undone: it is not recorded.
pub fn request(pairs: &[(PathBuf, PathBuf)], lang: Lang) -> Request {
    Request {
        kind: Kind::Copy,
        sources: pairs.iter().map(|p| p.0.clone()).collect(),
        dest: PathBuf::new(),
        lang,
        exact: pairs.iter().map(|p| p.1.clone()).collect(),
    }
}

/// CMP-07: copies them, replacing without asking and making the folders
/// that are missing. Meant for a thread of its own.
pub fn copy(pairs: &[(PathBuf, PathBuf)], lang: Lang, control: &Control) -> jobs::Outcome {
    jobs::run(&request(pairs, lang), control, &mut |_| Answer {
        choice: Choice::Replace,
        for_all: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, UNIX_EPOCH};

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-cmp-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("A")).unwrap();
        fs::create_dir_all(d.join("B")).unwrap();
        d
    }

    fn put(path: &Path, text: &str, mtime: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(mtime))
            .unwrap();
    }

    #[test]
    fn cmp_01_when_and_what_it_is_called() {
        let (a, b) = (Path::new("/x/Fotos"), Path::new("/y/Copia"));
        assert!(can_compare(true, a, b, false, false));
        assert!(!can_compare(false, a, b, false, false), "only in split view");
        assert!(!can_compare(true, a, a, false, false), "the same folder");
        assert!(!can_compare(true, a, b, true, false) && !can_compare(true, a, b, false, true));
        assert_eq!(title(a, b, Lang::Es), "Comparar «Fotos» con «Copia»");
        // Called the same: B by its whole path.
        assert_eq!(title(a, Path::new("/y/Fotos"), Lang::Es), "Comparar «Fotos» con «/y/Fotos»");
    }

    #[test]
    fn cmp_03_state_of_each_item() {
        let f = |size, mtime| Side { size, mtime, is_dir: false };
        let d = Side {
            size: 0,
            mtime: 100,
            is_dir: true,
        };
        assert_eq!(state_of(Some(&f(1, 100)), None), State::OnlyA);
        assert_eq!(state_of(None, Some(&f(1, 100))), State::OnlyB);
        assert_eq!(state_of(Some(&d), Some(&f(0, 100))), State::Different);
        // The same size and at most two seconds apart: the same.
        assert_eq!(state_of(Some(&f(5, 100)), Some(&f(5, 100))), State::Same);
        assert_eq!(state_of(Some(&f(5, 102)), Some(&f(5, 100))), State::Same);
        assert_eq!(state_of(Some(&f(5, 100)), Some(&f(5, 102))), State::Same);
        // More than two seconds: the newer one, whatever the sizes.
        assert_eq!(state_of(Some(&f(5, 103)), Some(&f(5, 100))), State::NewerA);
        assert_eq!(state_of(Some(&f(5, 100)), Some(&f(9, 103))), State::NewerB);
        // The same date and another size: nobody knows which is right.
        assert_eq!(state_of(Some(&f(5, 100)), Some(&f(6, 101))), State::Different);
        assert_eq!(TOLERANCE, 2);
    }

    #[test]
    fn cmp_02_04_05_walking_both_at_once() {
        let d = temp("walk");
        let (a, b) = (d.join("A"), d.join("B"));
        put(&a.join("igual.txt"), "x", 1000);
        put(&b.join("igual.txt"), "x", 1001);
        put(&a.join("solo-a.txt"), "x", 1000);
        put(&b.join("solo-b.txt"), "x", 1000);
        put(&a.join("nuevo-en-a.txt"), "más", 2000);
        put(&b.join("nuevo-en-a.txt"), "x", 1000);
        put(&a.join("nuevo-en-b.txt"), "x", 1000);
        put(&b.join("nuevo-en-b.txt"), "x", 5000);
        put(&a.join("distinto.txt"), "xx", 1000);
        put(&b.join("distinto.txt"), "x", 1000);
        // A folder on both sides is entered; on one side only it is one row.
        put(&a.join("ambos/dentro/hondo.txt"), "x", 1000);
        put(&b.join("ambos/otro.txt"), "x", 1000);
        put(&a.join("carpeta-solo-a/uno.txt"), "x", 1000);
        put(&a.join("carpeta-solo-a/dos.txt"), "x", 1000);
        // A folder against a file.
        put(&a.join("mezcla/x.txt"), "x", 1000);
        put(&b.join("mezcla"), "x", 1000);
        // Hidden ones, and numbers by their value.
        put(&a.join(".oculto"), "x", 1000);
        put(&a.join("f10.txt"), "x", 1000);
        put(&a.join("f2.txt"), "x", 1000);
        put(&b.join("f10.txt"), "x", 1000);
        put(&b.join("f2.txt"), "x", 1000);

        let control = Control::default();
        let rows = compare(&a, &b, false, Lang::Es, &control);
        let brief: Vec<(String, State)> = rows.iter().map(|r| (r.label(), r.state)).collect();
        let s = |t: &str, st| (t.to_string(), st);
        assert_eq!(
            brief,
            [
                s("ambos/dentro/", State::OnlyA),
                s("ambos/otro.txt", State::OnlyB),
                s("carpeta-solo-a/", State::OnlyA),
                s("distinto.txt", State::Different),
                s("f2.txt", State::Same),
                s("f10.txt", State::Same),
                s("igual.txt", State::Same),
                s("mezcla/", State::Different),
                s("nuevo-en-a.txt", State::NewerA),
                s("nuevo-en-b.txt", State::NewerB),
                s("solo-a.txt", State::OnlyA),
                s("solo-b.txt", State::OnlyB),
            ]
        );
        assert!(control.progress().files_done >= 12);
        // With the hidden ones.
        let with_hidden = compare(&a, &b, true, Lang::Es, &control);
        assert_eq!(with_hidden[0].path, ".oculto");
        assert_eq!(with_hidden.len(), rows.len() + 1);

        // CMP-04.
        assert_eq!(rows[0].state.text("A", "B", Lang::Es), "Solo en «A»");
        assert_eq!(State::OnlyB.text("A", "B", Lang::Es), "Solo en «B»");
        assert_eq!(State::NewerA.text("A", "B", Lang::Es), "Más nuevo en «A»");
        assert_eq!(State::NewerB.text("A", "B", Lang::Es), "Más nuevo en «B»");
        assert_eq!(State::Different.text("A", "B", Lang::Es), "Distintos, misma fecha");
        assert_eq!(State::Same.text("A", "B", Lang::Es), "Iguales");
        assert_eq!(
            State::Different.hint(Lang::Es),
            Some("Tienen la misma fecha y distinto tamaño: decide tú cuál vale.")
        );
        assert_eq!(State::NewerA.hint(Lang::Es), None);
        assert_eq!(
            [State::OnlyA, State::NewerB, State::Different, State::Same].map(State::colour_role),
            [Some("green"), Some("yellow"), Some("red"), None]
        );
        let copyable: Vec<&str> = rows.iter().filter(|r| r.copyable()).map(|r| r.path.as_str()).collect();
        assert_eq!(
            copyable,
            [
                "ambos/dentro",
                "ambos/otro.txt",
                "carpeta-solo-a",
                "nuevo-en-a.txt",
                "nuevo-en-b.txt",
                "solo-a.txt",
                "solo-b.txt"
            ]
        );
        assert_eq!(side_text(None, Lang::Es, false), "—");
        assert!(side_text(rows[3].a.as_ref(), Lang::Es, false).ends_with(" · 2 B"));

        // CMP-05.
        assert_eq!(summary(None, "A", "B", Lang::Es), "Comparando…");
        assert_eq!(summary(Some(&[]), "A", "B", Lang::Es), "Las dos carpetas están vacías.");
        assert_eq!(
            summary(Some(&rows), "A", "B", Lang::Es),
            "Faltan en «B»: 3 · faltan en «A»: 2 · más nuevos en «A»: 1 · en «B»: 1 · distintos: 2"
        );
        let same: Vec<Row> = rows.iter().filter(|r| r.state == State::Same).cloned().collect();
        assert_eq!(summary(Some(&same), "A", "B", Lang::Es), "Las dos carpetas tienen lo mismo (3 archivos).");
        assert_eq!(visible(&rows, false).len(), 9);
        assert_eq!(visible(&rows, true).len(), 12);
        // Stopped: it ends at once.
        let stopped = Control::default();
        stopped.cancel();
        assert!(compare(&a, &b, false, Lang::Es, &stopped).is_empty());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn cmp_06_07_copying_what_is_ticked() {
        let d = temp("sync");
        let (a, b) = (d.join("A"), d.join("B"));
        put(&a.join("solo-a.txt"), "de a", 1000);
        put(&a.join("carpeta/dentro/hondo.txt"), "hondo", 1000);
        put(&b.join("solo-b.txt"), "de b", 1000);
        put(&a.join("nuevo-en-a.txt"), "nuevo", 9000);
        put(&b.join("nuevo-en-a.txt"), "viejo", 1000);
        put(&a.join("distinto.txt"), "aa", 1000);
        put(&b.join("distinto.txt"), "b", 1000);
        put(&a.join("sin-marcar.txt"), "x", 1000);
        put(&a.join("sub/falta-carpeta.txt"), "x", 1000);
        put(&b.join("sub/otro.txt"), "x", 1000);
        let control = Control::default();
        let rows = compare(&a, &b, false, Lang::Es, &control);
        let ticked = |r: &Row| r.path != "sin-marcar.txt";
        let to_b = plan(&a, &b, &rows, &ticked, Direction::ToB);
        let to_a = plan(&a, &b, &rows, &ticked, Direction::ToA);
        let froms = |v: &[(PathBuf, PathBuf)]| {
            v.iter()
                .map(|p| p.0.strip_prefix(&d).unwrap().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(froms(&to_b), ["A/carpeta", "A/nuevo-en-a.txt", "A/solo-a.txt", "A/sub/falta-carpeta.txt"]);
        assert_eq!(froms(&to_a), ["B/solo-b.txt", "B/sub/otro.txt"]);
        assert_eq!(to_b[3].1, b.join("sub/falta-carpeta.txt"));
        // Ticking what cannot be copied changes nothing: it is never copied.
        assert_eq!(plan(&a, &b, &rows, &|_| true, Direction::ToA).len(), 2);
        assert!(plan(&a, &b, &rows, &|_| false, Direction::ToB).is_empty(), "nothing ticked: the button is off");
        assert_eq!(button_text(Some(Direction::ToA), "A", "B", Lang::Es), "← Copiar a «A»");
        assert_eq!(button_text(Some(Direction::ToB), "A", "B", Lang::Es), "Copiar a «B» →");
        assert_eq!(button_text(None, "A", "B", Lang::Es), "Sincronizar los dos");
        assert!(note(Lang::Es).ends_with("Nada se borra."));
        let req = request(&to_b, Lang::Es);
        assert_eq!((req.kind, req.sources.len(), req.exact.len()), (Kind::Copy, 4, 4));

        // «Sincronizar los dos»: one job each way.
        for pairs in [&to_b, &to_a] {
            let out = copy(pairs, Lang::Es, &control);
            assert_eq!((out.errors.clone(), out.cancelled), (vec![], false));
        }
        // What was older was replaced without asking; folders were made.
        assert_eq!(fs::read_to_string(b.join("nuevo-en-a.txt")).unwrap(), "nuevo");
        assert_eq!(fs::read_to_string(b.join("carpeta/dentro/hondo.txt")).unwrap(), "hondo");
        assert_eq!(fs::read_to_string(a.join("solo-b.txt")).unwrap(), "de b");
        assert!(b.join("sub/falta-carpeta.txt").is_file() && a.join("sub/otro.txt").is_file());
        // What only the user can decide, and what was not ticked, stay.
        assert_eq!(
            (
                fs::read_to_string(a.join("distinto.txt")).unwrap(),
                fs::read_to_string(b.join("distinto.txt")).unwrap()
            ),
            ("aa".into(), "b".into())
        );
        assert!(!b.join("sin-marcar.txt").exists());
        // Nothing was deleted, and comparing again finds only those two.
        let again = compare(&a, &b, false, Lang::Es, &control);
        let left: Vec<(&str, State)> = again.iter().filter(|r| r.state != State::Same).map(|r| (r.path.as_str(), r.state)).collect();
        assert_eq!(left, [("distinto.txt", State::Different), ("sin-marcar.txt", State::OnlyA)]);
        fs::remove_dir_all(&d).unwrap();
    }
}
