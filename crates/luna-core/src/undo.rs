//! Undo and redo (UND-01 to 10): what was done, kept as exact pairs of
//! «before → after», so that it can be taken back and done again. Only the
//! record is here; the window does the steps, with the jobs and the trash.

use crate::i18n::{tr, Lang};
use std::path::{Path, PathBuf};

/// `before → after`.
pub type Pair = (PathBuf, PathBuf);

/// UND-02: one thing the user did, with every item it touched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Copy(Vec<Pair>),
    Move(Vec<Pair>),
    /// Where each item was before going to the trash.
    Trash(Vec<PathBuf>),
    Rename(Vec<Pair>),
    /// `what it points to → the link`.
    Link(Vec<Pair>),
    /// What was created, and whether it is a folder.
    Create(Vec<(PathBuf, bool)>),
    /// Where each item taken out of the trash came back (UND-02, UND-04:
    /// undoing sends it there again).
    Restore(Vec<PathBuf>),
}

impl Step {
    pub fn is_empty(&self) -> bool {
        match self {
            Step::Copy(v) | Step::Move(v) | Step::Rename(v) | Step::Link(v) => v.is_empty(),
            Step::Trash(v) | Step::Restore(v) => v.is_empty(),
            Step::Create(v) => v.is_empty(),
        }
    }

    /// UND-09: «mover «a.txt»», «copiar 3 elementos»… The name is the one
    /// from before, or the one from after for what was created.
    pub fn describe(&self, lang: Lang) -> String {
        let (verb, names): (&str, Vec<&Path>) = match self {
            Step::Copy(v) => ("copiar", v.iter().map(|p| p.0.as_path()).collect()),
            Step::Move(v) => ("mover", v.iter().map(|p| p.0.as_path()).collect()),
            Step::Rename(v) => ("renombrar", v.iter().map(|p| p.0.as_path()).collect()),
            Step::Link(v) => ("crear enlace a", v.iter().map(|p| p.1.as_path()).collect()),
            Step::Trash(v) => ("mover a la papelera", v.iter().map(PathBuf::as_path).collect()),
            Step::Create(v) => ("crear", v.iter().map(|p| p.0.as_path()).collect()),
            Step::Restore(v) => ("restaurar", v.iter().map(PathBuf::as_path).collect()),
        };
        let what = match names.as_slice() {
            [one] => format!("«{}»", one.file_name().unwrap_or(one.as_os_str()).to_string_lossy()),
            many => format!("{} {}", many.len(), tr(lang, "elementos")),
        };
        format!("{} {what}", tr(lang, verb))
    }
}

/// UND-01: two piles, in memory, of a hundred steps at most.
#[derive(Clone, Debug, Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
}

const MOST: usize = 100;

fn push(pile: &mut Vec<Step>, step: Step) {
    // UND-02, UND-05: a step with nothing in it does not count.
    if step.is_empty() {
        return;
    }
    pile.push(step);
    if pile.len() > MOST {
        pile.remove(0);
    }
}

impl History {
    /// Something new was done: there is nothing to redo any more.
    pub fn record(&mut self, step: Step) {
        if !step.is_empty() {
            self.redo.clear();
            push(&mut self.undo, step);
        }
    }

    pub fn take_undo(&mut self) -> Option<Step> {
        self.undo.pop()
    }

    pub fn take_redo(&mut self) -> Option<Step> {
        self.redo.pop()
    }

    /// A step was undone; `step` holds the part of it that really was
    /// (UND-05), which is what can be redone.
    pub fn undone(&mut self, step: Step) {
        push(&mut self.redo, step);
    }

    /// A step was redone: it can be undone again, and the rest of what
    /// there was to redo stays.
    pub fn redone(&mut self, step: Step) {
        push(&mut self.undo, step);
    }

    /// «Deshacer mover «a.txt»», or just «Deshacer» with nothing to undo.
    pub fn undo_label(&self, lang: Lang) -> Option<String> {
        self.undo.last().map(|s| format!("{} {}", tr(lang, "Deshacer"), s.describe(lang)))
    }

    pub fn redo_label(&self, lang: Lang) -> Option<String> {
        self.redo.last().map(|s| format!("{} {}", tr(lang, "Rehacer"), s.describe(lang)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(a: &str, b: &str) -> Pair {
        (PathBuf::from(a), PathBuf::from(b))
    }

    #[test]
    fn und_09_what_the_menu_says() {
        let mut h = History::default();
        assert_eq!((h.undo_label(Lang::Es), h.redo_label(Lang::Es)), (None, None));
        h.record(Step::Move(vec![pair("/a/viejo.txt", "/b/nuevo.txt")]));
        assert_eq!(h.undo_label(Lang::Es).as_deref(), Some("Deshacer mover «viejo.txt»"));
        h.record(Step::Copy(vec![pair("/a/x", "/b/x"), pair("/a/y", "/b/y")]));
        assert_eq!(h.undo_label(Lang::Es).as_deref(), Some("Deshacer copiar 2 elementos"));
        h.record(Step::Create(vec![(PathBuf::from("/a/Nueva carpeta"), true)]));
        assert_eq!(h.undo_label(Lang::En).as_deref(), Some("Undo create «Nueva carpeta»"));
        assert_eq!(Step::Trash(vec![PathBuf::from("/a/b.txt")]).describe(Lang::Es), "mover a la papelera «b.txt»");
        assert_eq!(Step::Rename(vec![pair("/a/b", "/a/c")]).describe(Lang::Es), "renombrar «b»");
        assert_eq!(Step::Restore(vec![PathBuf::from("/a/b.txt")]).describe(Lang::Es), "restaurar «b.txt»");
    }

    #[test]
    fn und_01_02_the_two_piles() {
        let mut h = History::default();
        let step = |n: usize| Step::Rename(vec![pair(&format!("/a/{n}"), "/a/x")]);
        h.record(step(1));
        h.record(step(2));
        // Undoing moves the step to the other pile, and back.
        let undone = h.take_undo().unwrap();
        assert_eq!(undone, step(2));
        h.undone(undone);
        assert_eq!(h.redo_label(Lang::Es).as_deref(), Some("Rehacer renombrar «2»"));
        let redone = h.take_redo().unwrap();
        h.redone(redone);
        assert_eq!((h.undo.len(), h.redo.len()), (2, 0));
        // Doing something new empties what there was to redo.
        let undone = h.take_undo().unwrap();
        h.undone(undone);
        h.record(step(3));
        assert!(h.take_redo().is_none());
        // An empty step is not one (UND-05: nothing of it went well).
        h.record(Step::Move(vec![]));
        h.undone(Step::Trash(vec![]));
        assert_eq!((h.undo.len(), h.redo.len()), (2, 0));
        // A hundred at most: the oldest goes.
        for n in 0..150 {
            h.record(step(n));
        }
        assert_eq!(h.undo.len(), 100);
        assert_eq!(h.undo[0], step(50));
    }
}
