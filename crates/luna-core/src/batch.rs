//! Renaming several items at once (REN-02 to 10): the new names a rule
//! gives, the preview with what is wrong with each, and the renaming itself.
//! No window here: the window shows [`Preview`], and when the user accepts
//! it hands [`Preview::pairs`] to [`rename_all`] and records what comes back
//! as one [`crate::undo::Step::Rename`].
//!
//! [`rename_all`] is also what undoing and redoing such a step needs (flaw
//! 16 of part D: undoing a swap of names failed with «Ya existe»): give it
//! the pairs the other way round.
//!
//! Differences from Luna 1.5.1, on purpose:
//! - two items collide only if they would get the same name **in the same
//!   folder** (the selection of a search has items of several folders;
//!   Luna compared the bare names);
//! - an item goes through a temporary name only when it has to (a swap, a
//!   ring of names), not always: nothing is left hidden under a strange
//!   name if Luna dies halfway through a plain batch;
//! - regular expressions are those of the `regex` crate, not PCRE: no
//!   look-around and no back-references inside the pattern.

use crate::i18n::{tr, Lang};
use crate::ops::{check_name, NameError};
use crate::sort::NameOrder;
use crate::undo::Pair;
use chrono::{DateTime, Local};
use regex::{NoExpand, Regex, RegexBuilder};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// REN-06.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseMode {
    /// «todo en minúsculas»
    Lower,
    /// «TODO EN MAYÚSCULAS»
    Upper,
    /// «Cada Palabra Con Mayúscula»
    Title,
    /// «Como una frase»
    Sentence,
}

/// REN-01: the four ways of changing the names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// REN-03: every occurrence of `find` becomes `replace`. With `regex`,
    /// `find` is an expression and `\1`… in `replace` are its groups.
    Replace {
        find: String,
        replace: String,
        regex: bool,
        case_sensitive: bool,
    },
    /// REN-04: `{nombre}`, `{n}` and `{fecha}` in `pattern`. `digits` 0 is
    /// «los necesarios»: as many as the last number has.
    Template { pattern: String, start: u32, digits: u8 },
    /// REN-05.
    Add { prefix: String, suffix: String },
    /// REN-06.
    Case(CaseMode),
}

impl Rule {
    /// REN-04: what the template page starts with, «Foto {n}» from 1.
    pub fn default_template(lang: Lang) -> Rule {
        Rule::Template {
            pattern: tr(lang, "Foto {n}").to_string(),
            start: 1,
            digits: 0,
        }
    }
}

/// REN-04, «Numerar por»: the order of the numbers, and of the preview in
/// every mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NumberBy {
    /// As people read names: numbers by their value, capitals ignored.
    #[default]
    Name,
    /// The oldest first.
    Modified,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub rule: Rule,
    /// REN-02, «No tocar la extensión»: ticked unless the user says otherwise.
    pub keep_extension: bool,
    pub number_by: NumberBy,
}

/// One of the items to rename.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    /// When it was last changed, for `{fecha}` and for numbering by date.
    pub modified: Option<SystemTime>,
}

impl Item {
    /// Reads the date from the disk (of the item itself, not of what a
    /// link points to).
    pub fn read(path: &Path) -> Item {
        Item {
            path: path.to_owned(),
            modified: std::fs::symlink_metadata(path).and_then(|m| m.modified()).ok(),
        }
    }
}

/// REN-02: the name and its extension, dot included. The double endings of
/// compressed archives are one extension; a name with no dot, or with only
/// the one it starts with, has none.
pub fn split_extension(name: &str) -> (&str, &str) {
    const DOUBLE: [&str; 5] = [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tar.lz4"];
    for end in DOUBLE {
        // (`get` because the cut may fall inside a character: then it is not that ending.)
        let cut = name.len().saturating_sub(end.len());
        if cut > 0 && name.get(cut..).is_some_and(|tail| tail.eq_ignore_ascii_case(end)) {
            return name.split_at(cut);
        }
    }
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

/// REN-06.
fn change_case(text: &str, mode: CaseMode) -> String {
    match mode {
        CaseMode::Lower => text.to_lowercase(),
        CaseMode::Upper => text.to_uppercase(),
        CaseMode::Title => {
            // A capital on the first letter after anything that is not a
            // letter, a number or an apostrophe («l'Hospitalet» stays one word).
            let mut out = String::with_capacity(text.len());
            let mut start = true;
            for c in text.to_lowercase().chars() {
                if start && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                } else {
                    out.push(c);
                }
                start = !c.is_alphanumeric() && c != '\'';
            }
            out
        }
        CaseMode::Sentence => {
            let lower = text.to_lowercase();
            match lower.char_indices().find(|(_, c)| c.is_alphabetic()) {
                Some((at, c)) => format!("{}{}{}", &lower[..at], c.to_uppercase(), &lower[at + c.len_utf8()..]),
                None => lower,
            }
        }
    }
}

/// REN-03: the replacement as the user writes it (`\1` is the first group,
/// `\0` the whole match) in the words of the `regex` crate (`${1}`). A
/// number with no group to it stays as written, and so does any other `\`.
fn replacement(text: &str, groups: usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '$' => out.push_str("$$"),
            '\\' => {
                // Two figures if there is such a group, else one.
                let mut digits = String::new();
                while digits.len() < 2 {
                    match chars.peek() {
                        Some(d) if d.is_ascii_digit() => digits.push(*d),
                        _ => break,
                    }
                    let both = digits.parse::<usize>().is_ok_and(|n| n < groups);
                    if digits.len() == 2 && !both {
                        digits.pop();
                        break;
                    }
                    chars.next();
                }
                if !digits.is_empty() && digits.parse::<usize>().is_ok_and(|n| n < groups) {
                    out.push_str(&format!("${{{digits}}}"));
                } else {
                    out.push('\\');
                    out.push_str(&digits);
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// The expression of a «Buscar y reemplazar» rule, built once for all the
/// names: `Ok(None)` when the rule changes nothing (nothing to look for),
/// `Err` with the reason when the expression is not valid.
fn finder(find: &str, regex: bool, case_sensitive: bool) -> Result<Option<Regex>, String> {
    if find.is_empty() {
        return Ok(None);
    }
    // Plain text is looked for with the same machine, as itself.
    let pattern = if regex { find.to_string() } else { regex::escape(find) };
    RegexBuilder::new(&pattern)
        .case_insensitive(!case_sensitive)
        .build()
        .map(Some)
        .map_err(|e| e.to_string())
}

/// `AAAA-MM-DD` in local time; nothing when the date is not known.
fn date_text(modified: Option<SystemTime>) -> String {
    modified.map(|t| DateTime::<Local>::from(t).format("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// REN-02 to REN-06: the new name of each of `names`, which come in the
/// order they are numbered in; `dates` go with them (missing ones are
/// unknown). The second value is why the expression of REN-03 is not valid,
/// when it is not: then nothing changes.
pub fn new_names(options: &Options, names: &[String], dates: &[Option<SystemTime>]) -> (Vec<String>, Option<String>) {
    let mut bad_pattern = None;
    let mut find_with = None;
    if let Rule::Replace {
        find, regex, case_sensitive, ..
    } = &options.rule
    {
        match finder(find, *regex, *case_sensitive) {
            Ok(found) => find_with = found,
            Err(why) => bad_pattern = Some(why),
        }
    }
    // «Los necesarios»: the figures of the last number.
    let width = match &options.rule {
        Rule::Template { start, digits: 0, .. } => (*start as u64 + names.len().saturating_sub(1) as u64).to_string().len(),
        Rule::Template { digits, .. } => *digits as usize,
        _ => 0,
    };
    let out = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let (base, ext) = if options.keep_extension { split_extension(name) } else { (name.as_str(), "") };
            let new_base = match &options.rule {
                Rule::Replace { replace, regex, .. } => match &find_with {
                    None => base.to_string(),
                    Some(re) if *regex => re.replace_all(base, replacement(replace, re.captures_len()).as_str()).into_owned(),
                    Some(re) => re.replace_all(base, NoExpand(replace)).into_owned(),
                },
                Rule::Template { pattern, start, .. } => {
                    let number = format!("{:0width$}", *start as u64 + i as u64);
                    // One after the other, as REN-04 says.
                    pattern
                        .replace("{nombre}", base)
                        .replace("{n}", &number)
                        .replace("{fecha}", &date_text(dates.get(i).copied().flatten()))
                }
                Rule::Add { prefix, suffix } => format!("{prefix}{base}{suffix}"),
                Rule::Case(mode) => change_case(base, *mode),
            };
            new_base + ext
        })
        .collect();
    (out, bad_pattern)
}

/// REN-07: why a new name cannot be given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// «El nombre queda vacío.»
    Empty,
    /// «El nombre no puede contener «/».»
    Slash,
    /// `.` and `..`: «Ese nombre no se puede usar.»
    Unusable,
    /// What Windows adds: characters and names it does not take.
    Name(NameError),
    /// «Dos elementos acabarían con el mismo nombre.»
    Twice,
    /// «Ya existe «X».»: taken by something that is not being renamed.
    Exists(String),
}

impl Problem {
    pub fn text(&self, lang: Lang) -> String {
        match self {
            Problem::Empty => tr(lang, "El nombre queda vacío.").to_string(),
            Problem::Slash => NameError::Forbidden('/').text(lang),
            Problem::Unusable => tr(lang, "Ese nombre no se puede usar.").to_string(),
            Problem::Name(e) => e.text(lang),
            Problem::Twice => tr(lang, "Dos elementos acabarían con el mismo nombre.").to_string(),
            Problem::Exists(name) => format!("{} «{name}».", tr(lang, "Ya existe")),
        }
    }
}

/// REN-08: how a line of the preview is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The name stays: dimmed.
    Same,
    /// It changes and nothing is wrong: accent colour, bold.
    Changed,
    /// It would change, but cannot: red, with the reason.
    Problem(Problem),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub path: PathBuf,
    pub old: String,
    pub new: String,
    pub state: State,
}

/// REN-08: the list «Nombre actual / Nombre nuevo», in the order of
/// «Numerar por».
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preview {
    pub lines: Vec<Line>,
    /// REN-03: the expression is not valid, and why: the field gets a red
    /// border and this in its tooltip.
    pub bad_pattern: Option<String>,
}

impl Preview {
    pub fn changes(&self) -> usize {
        self.lines.iter().filter(|l| l.state == State::Changed).count()
    }

    pub fn problems(&self) -> usize {
        self.lines.iter().filter(|l| matches!(l.state, State::Problem(_))).count()
    }

    /// REN-08: «Renombrar» is only there to press with something to change
    /// and nothing wrong.
    pub fn ready(&self) -> bool {
        self.changes() > 0 && self.problems() == 0
    }

    /// REN-08: the button's tooltip when something is wrong.
    pub fn hint(&self, lang: Lang) -> Option<&'static str> {
        (self.problems() > 0).then(|| tr(lang, "Hay nombres que no se pueden usar (en rojo)"))
    }

    /// What [`rename_all`] is to do: `before → after` of every item that
    /// changes. Empty unless the preview is [`ready`](Preview::ready).
    pub fn pairs(&self) -> Vec<Pair> {
        if !self.ready() {
            return Vec::new();
        }
        let changed = self.lines.iter().filter(|l| l.state == State::Changed);
        changed.map(|l| (l.path.clone(), l.path.with_file_name(&l.new))).collect()
    }
}

/// What depends on the system when names are checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checks {
    /// Windows' own rules on top of REN-07: `: * ? " < > |`, `CON`, `NUL`…,
    /// and no dot or space at the end.
    pub windows_names: bool,
    /// Names that differ only in capitals are the same name (Windows, and
    /// macOS as it comes). Changing only the capitals of a name is allowed.
    pub fold_case: bool,
}

impl Checks {
    /// Those of the system Luna runs on.
    pub fn system() -> Checks {
        Checks {
            windows_names: cfg!(windows),
            fold_case: cfg!(any(windows, target_os = "macos")),
        }
    }
}

/// REN-07, REN-08: the preview of renaming `items` by `options`, looking at
/// the disk for names that are taken. Cheap enough to run at every key.
pub fn preview(items: &[Item], options: &Options, order: &NameOrder, checks: Checks) -> Preview {
    preview_where(items, options, order, checks, &|path| std::fs::symlink_metadata(path).is_ok())
}

/// The same, asking `taken` instead of the disk: what the tests use.
pub fn preview_where(items: &[Item], options: &Options, order: &NameOrder, checks: Checks, taken: &dyn Fn(&Path) -> bool) -> Preview {
    // A name that is not text (GEN-08) cannot be worked on as text without
    // spoiling it: such an item is shown, keeps its number, and is left alone.
    struct Named<'a> {
        item: &'a Item,
        shown: String,
        is_text: bool,
    }
    let mut named: Vec<Named> = items
        .iter()
        .map(|item| {
            let name = item.path.file_name().unwrap_or(item.path.as_os_str());
            Named {
                item,
                shown: name.to_string_lossy().into_owned(),
                is_text: name.to_str().is_some(),
            }
        })
        .collect();
    // REN-04: stable, so equal items keep the order they were selected in.
    match options.number_by {
        NumberBy::Name => named.sort_by(|a, b| order.compare(&a.shown, &b.shown)),
        NumberBy::Modified => named.sort_by_key(|n| n.item.modified),
    }
    let names: Vec<String> = named.iter().map(|n| n.shown.clone()).collect();
    let dates: Vec<Option<SystemTime>> = named.iter().map(|n| n.item.modified).collect();
    let (mut fresh, bad_pattern) = new_names(options, &names, &dates);
    for (new, n) in fresh.iter_mut().zip(&named) {
        if !n.is_text {
            new.clone_from(&n.shown);
        }
    }

    // Where each one is and where it would end up, as the file system tells
    // names apart.
    let key = |path: &Path, name: &str| -> (PathBuf, String) {
        let folder = path.parent().unwrap_or(Path::new("")).to_owned();
        (folder, if checks.fold_case { name.to_lowercase() } else { name.to_string() })
    };
    let before: HashSet<(PathBuf, String)> = named.iter().map(|n| key(&n.item.path, &n.shown)).collect();
    let mut after: HashMap<(PathBuf, String), usize> = HashMap::new();
    for (n, new) in named.iter().zip(&fresh) {
        *after.entry(key(&n.item.path, new)).or_default() += 1;
    }

    let lines = named
        .iter()
        .zip(fresh)
        .map(|(n, new)| {
            let state = if new == n.shown {
                State::Same
            } else {
                let target = key(&n.item.path, &new);
                // REN-07, in this order.
                let problem = if new.trim().is_empty() {
                    Some(Problem::Empty)
                } else if new.contains('/') {
                    Some(Problem::Slash)
                } else if new == "." || new == ".." {
                    Some(Problem::Unusable)
                } else if let Some(e) = checks.windows_names.then(|| windows_problem(&new)).flatten() {
                    Some(Problem::Name(e))
                } else if after.get(&target).is_some_and(|count| *count > 1) {
                    Some(Problem::Twice)
                } else if !before.contains(&target) && taken(&n.item.path.with_file_name(&new)) {
                    // (A name one of the batch leaves free is not taken; one
                    // of the batch that keeps it shows above, as twice.)
                    Some(Problem::Exists(new.clone()))
                } else {
                    None
                };
                problem.map_or(State::Changed, State::Problem)
            };
            Line {
                path: n.item.path.clone(),
                old: n.shown.clone(),
                new,
                state,
            }
        })
        .collect();
    Preview { lines, bad_pattern }
}

/// What Windows refuses besides REN-07. A batch does not trim names, so a
/// space at the end has to be looked for here.
fn windows_problem(name: &str) -> Option<NameError> {
    if name.ends_with(' ') {
        return Some(NameError::BadEnd);
    }
    check_name(name, true).err()
}

// ------------------------------------------------------------------ renaming

/// An item that could not be renamed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    /// The item, by the name it had.
    pub from: PathBuf,
    /// The system's words.
    pub error: String,
    /// Normally it is still where it was. If it had to step aside under a
    /// temporary name and could not come back either, this is where it is
    /// now: the user must be told, the name is a hidden one.
    pub left_at: Option<PathBuf>,
}

/// REN-10: what [`rename_all`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// `before → after` of what was renamed: one undo step, and what is
    /// left selected.
    pub renamed: Vec<Pair>,
    pub failed: Vec<Failed>,
}

impl Applied {
    /// REN-10: «No se pudieron renombrar:» and the names, one per line;
    /// `None` when all went well.
    pub fn failures_text(&self, lang: Lang) -> Option<String> {
        if self.failed.is_empty() {
            return None;
        }
        let mut text = tr(lang, "No se pudieron renombrar:").to_string();
        for f in &self.failed {
            text.push('\n');
            text.push_str(&name_of(&f.from));
            if let Some(at) = &f.left_at {
                text.push_str(&format!(" ({} «{}»)", tr(lang, "ahora se llama"), name_of(at)));
            }
        }
        Some(text)
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// A hidden name beside `path` that nothing has (REN-09).
fn temporary(path: &Path, index: usize) -> PathBuf {
    let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let mut salt = stamp ^ std::process::id().rotate_left(16);
    loop {
        let at = path.with_file_name(format!(".luna-renombrando-{salt:x}-{index}"));
        if std::fs::symlink_metadata(&at).is_err() {
            return at;
        }
        salt = salt.wrapping_add(1);
    }
}

/// Do both names differ only in their capitals, in one folder?
fn only_case_differs(a: &Path, b: &Path) -> bool {
    a.parent() == b.parent() && a != b && name_of(a).to_lowercase() == name_of(b).to_lowercase()
}

/// REN-09: renames every `before → after`, never onto something that is
/// there. A name another item of the list is about to leave counts as free:
/// that one goes first; and when names go round in a ring (a→b, b→a) one of
/// them steps aside under a temporary name `.luna-renombrando-HEX-i` while
/// the others move. An item that cannot be renamed stays as it was, and
/// those that wanted its name fail too. Pairs that change nothing are passed by.
pub fn rename_all(pairs: &[Pair]) -> Applied {
    #[derive(Clone, Copy, PartialEq)]
    enum Is {
        Waiting,
        Done,
        Failed,
    }
    let mut applied = Applied::default();
    let mut state = vec![Is::Waiting; pairs.len()];
    // Where each item is right now: its own name, or a temporary one.
    let mut place: Vec<PathBuf> = pairs.iter().map(|p| p.0.clone()).collect();
    // Who still sits on each name, of those that are to move.
    let mut sitting: HashMap<&Path, usize> = HashMap::new();
    let mut queue = VecDeque::new();
    for (i, (from, to)) in pairs.iter().enumerate() {
        if from == to {
            state[i] = Is::Done;
        } else {
            sitting.insert(from, i);
            queue.push_back(i);
        }
    }
    // Who waits for item `j` to leave its name.
    let mut waiting_for: HashMap<usize, Vec<usize>> = HashMap::new();
    loop {
        while let Some(i) = queue.pop_front() {
            let (from, to) = &pairs[i];
            if let Some(&j) = sitting.get(to.as_path()).filter(|j| **j != i) {
                waiting_for.entry(j).or_default().push(i);
                continue;
            }
            let aside = place[i] != *from;
            let mut result = crate::jobs::rename_to_free(&place[i], to);
            // Only the capitals change, where that is no other name (a
            // system that ignores them): the item is its own obstacle, and
            // goes by way of a temporary name.
            if !aside && only_case_differs(from, to) && result.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists) {
                let tmp = temporary(from, i);
                result = crate::jobs::rename_to_free(from, &tmp).and_then(|()| {
                    place[i] = tmp;
                    crate::jobs::rename_to_free(&place[i], to)
                });
            }
            match result {
                Ok(()) => {
                    state[i] = Is::Done;
                    applied.renamed.push((from.clone(), to.clone()));
                }
                Err(e) => {
                    state[i] = Is::Failed;
                    // Back to its own name if it had left it.
                    let stuck = place[i] != *from && crate::jobs::rename_to_free(&place[i], from).is_err();
                    applied.failed.push(Failed {
                        from: from.clone(),
                        error: e.to_string(),
                        left_at: stuck.then(|| place[i].clone()),
                    });
                }
            }
            // Its old name is free now — or will never be: either way,
            // those who waited for it get their turn.
            if sitting.get(from.as_path()) == Some(&i) {
                sitting.remove(from.as_path());
            }
            for waiter in waiting_for.remove(&i).unwrap_or_default().into_iter().rev() {
                queue.push_front(waiter);
            }
        }
        // What is left waits in a ring. One steps aside and frees its name.
        let Some(i) = (0..pairs.len()).find(|&i| state[i] == Is::Waiting && place[i] == pairs[i].0) else {
            break;
        };
        let from = &pairs[i].0;
        let tmp = temporary(from, i);
        match crate::jobs::rename_to_free(from, &tmp) {
            Ok(()) => place[i] = tmp,
            Err(e) => {
                state[i] = Is::Failed;
                applied.failed.push(Failed {
                    from: from.clone(),
                    error: e.to_string(),
                    left_at: None,
                });
                // It no longer waits for anybody.
                for waiters in waiting_for.values_mut() {
                    waiters.retain(|w| *w != i);
                }
            }
        }
        sitting.remove(from.as_path());
        queue.extend(waiting_for.remove(&i).unwrap_or_default());
    }
    applied
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-rs-batch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn options(rule: Rule) -> Options {
        Options {
            rule,
            keep_extension: true,
            number_by: NumberBy::Name,
        }
    }

    /// The new names of `names`, with no dates.
    fn renamed(options: &Options, names: &[&str]) -> Vec<String> {
        let names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        new_names(options, &names, &[]).0
    }

    fn replace(find: &str, with: &str, regex: bool, case_sensitive: bool) -> Options {
        options(Rule::Replace {
            find: find.into(),
            replace: with.into(),
            regex,
            case_sensitive,
        })
    }

    const UNIX: Checks = Checks {
        windows_names: false,
        fold_case: false,
    };
    const WINDOWS: Checks = Checks {
        windows_names: true,
        fold_case: true,
    };

    /// A preview of items in `/c` that are not on any disk; `taken` are the
    /// other names of that folder.
    fn preview_of(names: &[&str], options: &Options, checks: Checks, taken: &[&str]) -> Preview {
        let items: Vec<Item> = names
            .iter()
            .map(|n| Item {
                path: Path::new("/c").join(n),
                modified: None,
            })
            .collect();
        let there: Vec<PathBuf> = names.iter().chain(taken).map(|n| Path::new("/c").join(n)).collect();
        preview_where(&items, options, &NameOrder::new(Lang::Es), checks, &|p| there.iter().any(|t| t == p))
    }

    fn states(p: &Preview) -> Vec<(&str, &str, &State)> {
        p.lines.iter().map(|l| (l.old.as_str(), l.new.as_str(), &l.state)).collect()
    }

    #[test]
    fn ren_02_the_extension() {
        assert_eq!(split_extension("foto.jpg"), ("foto", ".jpg"));
        assert_eq!(split_extension("copia.tar.gz"), ("copia", ".tar.gz"));
        assert_eq!(split_extension("COPIA.TAR.XZ"), ("COPIA", ".TAR.XZ"));
        assert_eq!(split_extension("a.tar.bz2"), ("a", ".tar.bz2"));
        assert_eq!(split_extension("a.tar.zst"), ("a", ".tar.zst"));
        assert_eq!(split_extension("a.tar.lz4"), ("a", ".tar.lz4"));
        // Other double endings are one dot only.
        assert_eq!(split_extension("a.b.c"), ("a.b", ".c"));
        // Nothing before it: that is the whole name, and then «.gz» is the extension.
        assert_eq!(split_extension(".tar.gz"), (".tar", ".gz"));
        assert_eq!(split_extension("sin punto"), ("sin punto", ""));
        assert_eq!(split_extension(".oculto"), (".oculto", ""));
        assert_eq!(split_extension(".config.bak"), (".config", ".bak"));
        assert_eq!(split_extension("año.tar.gz"), ("año", ".tar.gz"));
        assert_eq!(split_extension("ñ.gz"), ("ñ", ".gz"));
        // The rule works on the base and the extension comes back untouched…
        let upper = options(Rule::Case(CaseMode::Upper));
        assert_eq!(
            renamed(&upper, &["foto.jpg", "copia.tar.gz", ".oculto"]),
            ["FOTO.jpg", "COPIA.tar.gz", ".OCULTO"]
        );
        // …unless the box is not ticked: then on the whole name.
        let whole = Options {
            keep_extension: false,
            ..upper
        };
        assert_eq!(renamed(&whole, &["foto.jpg"]), ["FOTO.JPG"]);
    }

    #[test]
    fn ren_03_find_and_replace() {
        // Every occurrence, capitals ignored unless asked.
        assert_eq!(renamed(&replace("a", "o", false, false), &["Banana.txt"]), ["Bonono.txt"]);
        assert_eq!(renamed(&replace("A", "o", false, true), &["BAnana.txt"]), ["Bonana.txt"]);
        // Not in the extension.
        assert_eq!(renamed(&replace("t", "T", false, false), &["test.txt"]), ["TesT.txt"]);
        // Plain text is plain: neither the search nor the replacement is an expression.
        assert_eq!(renamed(&replace(".", "_", false, false), &["a.b.c"]), ["a_b.c"]);
        assert_eq!(renamed(&replace("(1)", "$1 \\1", false, false), &["foto (1).jpg"]), ["foto $1 \\1.jpg"]);
        // Accents and ñ.
        assert_eq!(renamed(&replace("Ñ", "ny", false, false), &["año.txt"]), ["anyo.txt"]);
        // Nothing to look for: nothing changes.
        assert_eq!(renamed(&replace("", "x", false, false), &["a.txt"]), ["a.txt"]);
        assert_eq!(renamed(&replace("", "x", true, false), &["a.txt"]), ["a.txt"]);
    }

    #[test]
    fn ren_03_regular_expressions() {
        // Groups go into the replacement as \1…
        let swap = replace(r"(\d+)-(\w+)", r"\2_\1", true, false);
        assert_eq!(renamed(&swap, &["2024-viaje.jpg"]), ["viaje_2024.jpg"]);
        assert_eq!(
            renamed(&replace("^img", "Foto", true, false), &["IMG_1.png", "simg.png"]),
            ["Foto_1.png", "simg.png"]
        );
        assert_eq!(renamed(&replace("^img", "Foto", true, true), &["IMG_1.png"]), ["IMG_1.png"]);
        // \0 is all that matched; a dollar is a dollar; a group that does
        // not exist stays as written.
        assert_eq!(renamed(&replace("b+", r"[\0]", true, false), &["abba"]), ["a[bb]a"]);
        assert_eq!(renamed(&replace("a", "$1", true, false), &["a"]), ["$1"]);
        assert_eq!(renamed(&replace("(a)", r"\1\2\\", true, false), &["a"]), [r"a\2\\"]);
        // \10 is the tenth group only if there are ten.
        assert_eq!(replacement(r"\10", 2), "${1}0");
        assert_eq!(replacement(r"\10", 11), "${10}");
        assert_eq!(replacement(r"\x\", 2), r"\x\");
        // Not valid: nothing changes, and the reason is told.
        let names = vec!["a(b.txt".to_string()];
        let (out, why) = new_names(&replace("a(", "x", true, false), &names, &[]);
        assert_eq!(out, names);
        assert!(why.is_some_and(|w| !w.is_empty()));
        // The same text without the box is fine.
        let (out, why) = new_names(&replace("a(", "x", false, false), &names, &[]);
        assert_eq!((out[0].as_str(), why), ("xb.txt", None));
    }

    #[test]
    fn ren_04_template_and_numbers() {
        let template = |pattern: &str, start, digits| {
            options(Rule::Template {
                pattern: pattern.into(),
                start,
                digits,
            })
        };
        // The example of the requirement.
        assert_eq!(renamed(&template("Viaje {n}", 9, 3), &["x.tar.gz"]), ["Viaje 009.tar.gz"]);
        // «Los necesarios»: the figures of the last number.
        assert_eq!(renamed(&template("Foto {n}", 1, 0), &["a.jpg", "b.jpg"]), ["Foto 1.jpg", "Foto 2.jpg"]);
        let twelve: Vec<String> = (0..12).map(|i| format!("{i}.jpg")).collect();
        let out = new_names(&template("{n}", 1, 0), &twelve, &[]).0;
        assert_eq!((out[0].as_str(), out[8].as_str(), out[11].as_str()), ("01.jpg", "09.jpg", "12.jpg"));
        assert_eq!(renamed(&template("{n}", 99, 0), &["a", "b"]), ["099", "100"]);
        assert_eq!(renamed(&template("{n}", 0, 0), &["a"]), ["0"]);
        // More figures than asked for are not cut.
        assert_eq!(renamed(&template("{n}", 999_999, 2), &["a", "b"]), ["999999", "1000000"]);
        // The current name, and every placeholder as often as it is written.
        assert_eq!(renamed(&template("{n} - {nombre} ({n})", 1, 2), &["Playa.png"]), ["01 - Playa (01).png"]);
        // No date known: nothing in its place.
        assert_eq!(renamed(&template("{nombre}_{fecha}", 1, 0), &["a.txt"]), ["a_.txt"]);
        assert_eq!(Rule::default_template(Lang::Es), template("Foto {n}", 1, 0).rule);
        assert_eq!(Rule::default_template(Lang::En), template("Photo {n}", 1, 0).rule);
    }

    #[test]
    fn ren_04_the_date_is_the_local_day_of_the_last_change() {
        let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let day = DateTime::<Local>::from(when).format("%Y-%m-%d").to_string();
        assert_eq!(day.len(), 10);
        let o = options(Rule::Template {
            pattern: "{fecha} {nombre}".into(),
            start: 1,
            digits: 0,
        });
        let out = new_names(&o, &["a.txt".to_string()], &[Some(when)]).0;
        assert_eq!(out, [format!("{day} a.txt")]);
        // 14 November 2023 everywhere but at the very edges of the day.
        assert!(day.starts_with("2023-11-1"));
    }

    #[test]
    fn ren_04_the_order_of_the_numbers() {
        let at = |secs| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs));
        let items = vec![
            Item {
                path: "/c/foto10.jpg".into(),
                modified: at(100),
            },
            Item {
                path: "/c/Foto2.jpg".into(),
                modified: at(300),
            },
            Item {
                path: "/c/foto1.jpg".into(),
                modified: at(200),
            },
        ];
        let mut o = options(Rule::Template {
            pattern: "n{n}".into(),
            start: 1,
            digits: 0,
        });
        let order = NameOrder::new(Lang::Es);
        let lines = |o: &Options| {
            let p = preview_where(&items, o, &order, UNIX, &|_| false);
            p.lines.iter().map(|l| format!("{} > {}", l.old, l.new)).collect::<Vec<_>>()
        };
        // By name: numbers by their value, capitals ignored.
        assert_eq!(lines(&o), ["foto1.jpg > n1.jpg", "Foto2.jpg > n2.jpg", "foto10.jpg > n3.jpg"]);
        // By date: the oldest first.
        o.number_by = NumberBy::Modified;
        assert_eq!(lines(&o), ["foto10.jpg > n1.jpg", "foto1.jpg > n2.jpg", "Foto2.jpg > n3.jpg"]);
        // The order holds for the preview in the other modes too.
        o.rule = Rule::Add {
            prefix: "x-".into(),
            suffix: String::new(),
        };
        assert_eq!(lines(&o)[0], "foto10.jpg > x-foto10.jpg");
    }

    #[test]
    fn ren_05_add_text() {
        let add = options(Rule::Add {
            prefix: "2024 ".into(),
            suffix: " (final)".into(),
        });
        assert_eq!(
            renamed(&add, &["informe.pdf", "notas", ".oculto"]),
            ["2024 informe (final).pdf", "2024 notas (final)", "2024 .oculto (final)"]
        );
    }

    #[test]
    fn ren_06_capitals() {
        let case = |mode, name: &str| renamed(&options(Rule::Case(mode)), &[name]).remove(0);
        assert_eq!(case(CaseMode::Lower, "MI Árbol.TXT"), "mi árbol.TXT");
        assert_eq!(case(CaseMode::Upper, "mi árbol ñu.txt"), "MI ÁRBOL ÑU.txt");
        assert_eq!(case(CaseMode::Title, "el señor DE los anillos.epub"), "El Señor De Los Anillos.epub");
        // After anything that is no letter, number or apostrophe.
        assert_eq!(case(CaseMode::Title, "mi-archivo_final(v2)"), "Mi-Archivo_Final(V2)");
        assert_eq!(case(CaseMode::Title, "l'hospitalet 3d 2x"), "L'hospitalet 3d 2x");
        assert_eq!(case(CaseMode::Title, "élite ñandú"), "Élite Ñandú");
        // Only the first letter, wherever it is.
        assert_eq!(case(CaseMode::Sentence, "HOLA MUNDO.txt"), "Hola mundo.txt");
        assert_eq!(case(CaseMode::Sentence, "01 - ÁRBOL GRANDE"), "01 - Árbol grande");
        assert_eq!(case(CaseMode::Sentence, "123"), "123");
    }

    #[test]
    fn ren_07_problems_in_their_order() {
        let add = |prefix: &str| {
            options(Rule::Add {
                prefix: prefix.into(),
                suffix: String::new(),
            })
        };
        // Empty: the rule leaves nothing (or only spaces).
        let p = preview_of(&["aaa"], &replace("a", " ", false, false), UNIX, &[]);
        assert_eq!(states(&p), [("aaa", "   ", &State::Problem(Problem::Empty))]);
        // A slash.
        let p = preview_of(&["a"], &add("x/"), UNIX, &[]);
        assert_eq!(p.lines[0].state, State::Problem(Problem::Slash));
        // «.» and «..».
        let whole = Options {
            keep_extension: false,
            ..replace("a", ".", false, false)
        };
        assert_eq!(preview_of(&["aa"], &whole, UNIX, &[]).lines[0].state, State::Problem(Problem::Unusable));
        // Two that would end up the same: both are marked.
        let p = preview_of(&["a1", "a2", "b"], &replace(r"\d", "", true, false), UNIX, &[]);
        assert_eq!(
            states(&p),
            [
                ("a1", "a", &State::Problem(Problem::Twice)),
                ("a2", "a", &State::Problem(Problem::Twice)),
                ("b", "b", &State::Same)
            ]
        );
        // One that would take the name another of the batch keeps.
        let p = preview_of(&["a1", "a"], &replace("1", "", false, false), UNIX, &[]);
        assert_eq!(states(&p), [("a", "a", &State::Same), ("a1", "a", &State::Problem(Problem::Twice))]);
        // Taken by something that is not being renamed.
        let p = preview_of(&["a"], &add("x"), UNIX, &["xa"]);
        assert_eq!(p.lines[0].state, State::Problem(Problem::Exists("xa".into())));
        // Twice comes before taken; a slash before both.
        let p = preview_of(&["a1", "a2"], &replace(r"\d", "", true, false), UNIX, &["a"]);
        assert_eq!(p.lines[0].state, State::Problem(Problem::Twice));

        assert_eq!(Problem::Empty.text(Lang::Es), "El nombre queda vacío.");
        assert_eq!(Problem::Slash.text(Lang::Es), "El nombre no puede contener «/».");
        assert_eq!(Problem::Unusable.text(Lang::Es), "Ese nombre no se puede usar.");
        assert_eq!(Problem::Twice.text(Lang::Es), "Dos elementos acabarían con el mismo nombre.");
        assert_eq!(Problem::Exists("xa".into()).text(Lang::Es), "Ya existe «xa».");
        assert_eq!(Problem::Twice.text(Lang::En), "Two items would end up with the same name.");
    }

    #[test]
    fn ren_07_a_name_the_batch_leaves_free_is_not_taken() {
        // a→b and b→c: «b» is there now, and will not be.
        let p = preview_of(&["foto1", "foto2"], &replace(r"1$", "2", true, false), UNIX, &[]);
        assert_eq!(p.lines[0].state, State::Problem(Problem::Twice));
        let ring = options(Rule::Template {
            pattern: "foto{n}".into(),
            start: 2,
            digits: 0,
        });
        let p = preview_of(&["foto1", "foto2"], &ring, UNIX, &[]);
        assert_eq!(states(&p), [("foto1", "foto2", &State::Changed), ("foto2", "foto3", &State::Changed)]);
        assert!(p.ready());
    }

    /// Luna compared bare names; items of several folders (a search) only
    /// collide within their own.
    #[test]
    fn ren_07_names_collide_only_inside_one_folder() {
        let items = vec![
            Item {
                path: "/a/uno.txt".into(),
                modified: None,
            },
            Item {
                path: "/b/dos.txt".into(),
                modified: None,
            },
        ];
        let same = options(Rule::Template {
            pattern: "igual".into(),
            start: 1,
            digits: 0,
        });
        let order = NameOrder::new(Lang::Es);
        let p = preview_where(&items, &same, &order, UNIX, &|_| false);
        assert!(p.ready());
        // («dos» comes before «uno».)
        assert_eq!(
            p.pairs(),
            [
                (PathBuf::from("/b/dos.txt"), PathBuf::from("/b/igual.txt")),
                (PathBuf::from("/a/uno.txt"), PathBuf::from("/a/igual.txt"))
            ]
        );
        // And a name taken in the other folder does not matter in this one.
        let p = preview_where(&items, &same, &order, UNIX, &|p| p == Path::new("/a/igual.txt"));
        assert_eq!(p.lines[0].state, State::Changed);
        assert_eq!(p.lines[1].state, State::Problem(Problem::Exists("igual.txt".into())));
    }

    #[test]
    fn ren_07_what_windows_adds() {
        let add = |prefix: &str, suffix: &str| Options {
            keep_extension: false,
            ..options(Rule::Add {
                prefix: prefix.into(),
                suffix: suffix.into(),
            })
        };
        let state = |name: &str, o: &Options, checks| preview_of(&[name], o, checks, &[]).lines.remove(0).state;
        // Fine elsewhere, not there.
        assert_eq!(state("a", &add("b:", ""), UNIX), State::Changed);
        assert_eq!(state("a", &add("b:", ""), WINDOWS), State::Problem(Problem::Name(NameError::Forbidden(':'))));
        assert_eq!(state("ul", &add("n", ""), WINDOWS), State::Problem(Problem::Name(NameError::Reserved)));
        assert_eq!(state("a", &add("", "."), WINDOWS), State::Problem(Problem::Name(NameError::BadEnd)));
        assert_eq!(state("a", &add("", " "), WINDOWS), State::Problem(Problem::Name(NameError::BadEnd)));
        assert_eq!(state("a", &add("", " "), UNIX), State::Changed);
        // Names that differ only in capitals are one name there…
        let lower = options(Rule::Case(CaseMode::Lower));
        let p = preview_of(&["FOTO", "foto"], &lower, UNIX, &[]);
        assert_eq!(p.lines.iter().filter(|l| l.state == State::Problem(Problem::Twice)).count(), 1);
        let p = preview_of(&["Foto", "x"], &replace("x", "FOTO", false, true), WINDOWS, &[]);
        assert_eq!(p.lines[1].state, State::Problem(Problem::Twice));
        // …but changing only the capitals of a name is allowed: the file
        // that «is already there» is itself.
        let there = |p: &Path| p.to_string_lossy().to_lowercase() == "/c/foto.jpg";
        let item = [Item {
            path: "/c/Foto.jpg".into(),
            modified: None,
        }];
        let p = preview_where(&item, &lower, &NameOrder::new(Lang::Es), WINDOWS, &there);
        assert_eq!(states(&p), [("Foto.jpg", "foto.jpg", &State::Changed)]);
        assert_eq!(Checks::system().windows_names, cfg!(windows));
    }

    #[test]
    fn ren_08_when_the_button_can_be_pressed() {
        // Nothing changes.
        let p = preview_of(&["a", "b"], &replace("x", "y", false, false), UNIX, &[]);
        assert!(!p.ready() && p.pairs().is_empty() && p.hint(Lang::Es).is_none());
        assert_eq!((p.changes(), p.problems()), (0, 0));
        // Something changes.
        let p = preview_of(&["a", "b"], &replace("a", "c", false, false), UNIX, &[]);
        assert!(p.ready());
        assert_eq!((p.changes(), p.problems()), (1, 0));
        assert_eq!(p.pairs(), [(PathBuf::from("/c/a"), PathBuf::from("/c/c"))]);
        // One problem stops everything, and nothing is handed to rename.
        let p = preview_of(&["a", "b", "z"], &replace("[ab]", "c", true, false), UNIX, &[]);
        assert_eq!((p.changes(), p.problems()), (0, 2));
        let p = preview_of(&["a", "b"], &replace("a", "c", false, false), UNIX, &["c"]);
        assert!(!p.ready() && p.pairs().is_empty());
        assert_eq!(p.hint(Lang::Es), Some("Hay nombres que no se pueden usar (en rojo)"));
        // An expression that is not valid: nothing changes, and it is told.
        let p = preview_of(&["a"], &replace("(", "c", true, false), UNIX, &[]);
        assert!(p.bad_pattern.is_some() && !p.ready());
        assert_eq!(p.lines[0].state, State::Same);
    }

    #[cfg(unix)]
    #[test]
    fn gen_08_a_name_that_is_not_text_is_left_alone() {
        use std::os::unix::ffi::OsStrExt;
        let odd = Path::new("/c").join(std::ffi::OsStr::from_bytes(b"caf\xe9.txt"));
        let items = vec![
            Item {
                path: odd.clone(),
                modified: None,
            },
            Item {
                path: "/c/té.txt".into(),
                modified: None,
            },
        ];
        let upper = options(Rule::Case(CaseMode::Upper));
        let p = preview_where(&items, &upper, &NameOrder::new(Lang::Es), UNIX, &|_| false);
        assert_eq!(p.lines[0].state, State::Same);
        assert_eq!(p.pairs(), [(PathBuf::from("/c/té.txt"), PathBuf::from("/c/TÉ.txt"))]);
    }

    /// What is in a folder: `name=content`, sorted.
    fn contents(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| format!("{}={}", e.file_name().to_string_lossy(), std::fs::read_to_string(e.path()).unwrap_or_default()))
            .collect();
        v.sort();
        v
    }

    fn pairs(dir: &Path, names: &[(&str, &str)]) -> Vec<Pair> {
        names.iter().map(|(a, b)| (dir.join(a), dir.join(b))).collect()
    }

    #[test]
    fn ren_09_a_swap_and_a_ring_go_through_a_temporary_name() {
        let d = temp("swap");
        for name in ["a", "b", "x", "y", "z", "quieto"] {
            std::fs::write(d.join(name), name).unwrap();
        }
        // a↔b, and x→y→z→x.
        let todo = pairs(&d, &[("a", "b"), ("b", "a"), ("x", "y"), ("y", "z"), ("z", "x"), ("quieto", "quieto")]);
        let applied = rename_all(&todo);
        assert!(applied.failed.is_empty(), "{:?}", applied.failed);
        assert_eq!(contents(&d), ["a=b", "b=a", "quieto=quieto", "x=z", "y=x", "z=y"]);
        // All that changed, and only that, for the undo step.
        let mut renamed = applied.renamed.clone();
        renamed.sort();
        assert_eq!(renamed, pairs(&d, &[("a", "b"), ("b", "a"), ("x", "y"), ("y", "z"), ("z", "x")]));
        assert!(applied.failures_text(Lang::Es).is_none());
        // REN-10, flaw 16: undoing is the same the other way round.
        let back: Vec<Pair> = applied.renamed.iter().map(|(a, b)| (b.clone(), a.clone())).collect();
        let undone = rename_all(&back);
        assert_eq!((undone.renamed.len(), undone.failed.len()), (5, 0));
        assert_eq!(contents(&d), ["a=a", "b=b", "quieto=quieto", "x=x", "y=y", "z=z"]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ren_09_a_chain_in_any_order_needs_no_temporary_name() {
        let d = temp("chain");
        for name in ["f1", "f2", "f3", "f4"] {
            std::fs::write(d.join(name), name).unwrap();
        }
        // Each one wants the name of the next: the last has to go first.
        let applied = rename_all(&pairs(&d, &[("f1", "f2"), ("f2", "f3"), ("f3", "f4"), ("f4", "f5")]));
        assert!(applied.failed.is_empty(), "{:?}", applied.failed);
        assert_eq!(applied.renamed, pairs(&d, &[("f4", "f5"), ("f3", "f4"), ("f2", "f3"), ("f1", "f2")]));
        assert_eq!(contents(&d), ["f2=f1", "f3=f2", "f4=f3", "f5=f4"]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ren_09_never_onto_what_is_there_and_failures_stay_as_they_were() {
        let d = temp("taken");
        for name in ["a", "b", "ocupado", "c"] {
            std::fs::write(d.join(name), name).unwrap();
        }
        // «b» cannot move (its new name is taken by a file outside the
        // batch), so «a», which wanted «b», cannot either; «c» can.
        let applied = rename_all(&pairs(&d, &[("a", "b"), ("b", "ocupado"), ("c", "d"), ("no-existe", "e")]));
        assert_eq!(applied.renamed, pairs(&d, &[("c", "d")]));
        let mut failed: Vec<String> = applied.failed.iter().map(|f| name_of(&f.from)).collect();
        failed.sort();
        assert_eq!(failed, ["a", "b", "no-existe"]);
        assert!(applied.failed.iter().all(|f| f.left_at.is_none() && !f.error.is_empty()));
        assert_eq!(contents(&d), ["a=a", "b=b", "d=c", "ocupado=ocupado"]);
        // REN-10: the names, one per line.
        let text = applied.failures_text(Lang::Es).unwrap();
        let mut lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.remove(0), "No se pudieron renombrar:");
        lines.sort();
        assert_eq!(lines, ["a", "b", "no-existe"]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// One of a ring cannot be renamed: the one that stepped aside comes
    /// back to its name, and no temporary name is left behind.
    #[cfg(unix)]
    #[test]
    fn ren_09_a_ring_that_breaks_leaves_no_temporary_names() {
        let d = temp("broken-ring");
        std::fs::write(d.join("a"), "a").unwrap();
        // «b» is not there: a→b works, b→a cannot.
        let applied = rename_all(&pairs(&d, &[("a", "b"), ("b", "a")]));
        assert_eq!(applied.renamed, pairs(&d, &[("a", "b")]));
        assert_eq!(applied.failed.len(), 1);
        assert_eq!(contents(&d), ["b=a"]);

        // A ring where the second step is refused: to a folder that is not there.
        let d2 = temp("broken-ring-2");
        for name in ["a", "b"] {
            std::fs::write(d2.join(name), name).unwrap();
        }
        let todo = vec![(d2.join("a"), d2.join("b")), (d2.join("b"), d2.join("no-hay/a"))];
        let applied = rename_all(&todo);
        // «b» fails and stays; «a» wanted its name and fails too.
        assert!(applied.renamed.is_empty());
        assert_eq!(applied.failed.len(), 2);
        assert!(applied.failed.iter().all(|f| f.left_at.is_none()));
        assert_eq!(contents(&d2), ["a=a", "b=b"]);
        for dir in [d, d2] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn ren_08_09_10_from_the_preview_to_the_disk() {
        let d = temp("whole");
        for name in ["IMG_10.jpg", "IMG_9.jpg", "IMG_11.jpg", "otro.txt"] {
            std::fs::write(d.join(name), name).unwrap();
        }
        let items: Vec<Item> = ["IMG_10.jpg", "IMG_9.jpg", "IMG_11.jpg"].iter().map(|n| Item::read(&d.join(n))).collect();
        assert!(items.iter().all(|i| i.modified.is_some()));
        let order = NameOrder::new(Lang::Es);
        // Shift the numbers by one: IMG_9 → IMG_10 → IMG_11 → IMG_12.
        let o = options(Rule::Template {
            pattern: "IMG_{n}".into(),
            start: 10,
            digits: 0,
        });
        let p = preview(&items, &o, &order, Checks::system());
        assert!(p.ready(), "{p:?}");
        let applied = rename_all(&p.pairs());
        assert_eq!((applied.renamed.len(), applied.failed.len()), (3, 0));
        assert_eq!(
            contents(&d),
            ["IMG_10.jpg=IMG_9.jpg", "IMG_11.jpg=IMG_10.jpg", "IMG_12.jpg=IMG_11.jpg", "otro.txt=otro.txt"]
        );
        // One undo step holds it all.
        let step = crate::undo::Step::Rename(applied.renamed);
        assert_eq!(step.describe(Lang::Es), "renombrar 3 elementos");
        // A name taken on the disk shows in the preview, and nothing is done.
        let items = [Item::read(&d.join("IMG_10.jpg"))];
        let p = preview(&items, &replace("IMG_10", "otro", false, false), &order, Checks::system());
        assert_eq!(p.lines[0].new, "otro.jpg");
        assert!(p.ready());
        let o = Options {
            keep_extension: false,
            ..replace("IMG_10.jpg", "otro.txt", false, false)
        };
        let p = preview(&items, &o, &order, Checks::system());
        assert_eq!(p.lines[0].state, State::Problem(Problem::Exists("otro.txt".into())));
        assert!(p.pairs().is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// FALLO-11: renaming onto the name of a broken link does not crush the link.
    #[cfg(unix)]
    #[test]
    fn ren_07_09_a_broken_link_is_something_too() {
        let d = temp("broken-link");
        std::fs::write(d.join("a"), "a").unwrap();
        std::os::unix::fs::symlink("no-existe", d.join("roto")).unwrap();
        let o = Options {
            keep_extension: false,
            ..replace("a", "roto", false, false)
        };
        let p = preview(&[Item::read(&d.join("a"))], &o, &NameOrder::new(Lang::Es), UNIX);
        assert_eq!(p.lines[0].state, State::Problem(Problem::Exists("roto".into())));
        // And if it is tried all the same, it is refused.
        let applied = rename_all(&pairs(&d, &[("a", "roto")]));
        assert_eq!((applied.renamed.len(), applied.failed.len()), (0, 1));
        assert!(std::fs::symlink_metadata(d.join("roto")).unwrap().file_type().is_symlink());
        assert!(d.join("a").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
