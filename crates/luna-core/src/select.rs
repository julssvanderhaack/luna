//! Which items are selected (PAN-15): one selection for every view, kept by
//! path so that it survives sorting, filtering and a folder that changes.

use crate::entry::Entry;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The selected items, the current one (where the keyboard is) and the
/// anchor a range is stretched from.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    set: HashSet<PathBuf>,
    current: Option<PathBuf>,
    anchor: Option<PathBuf>,
}

fn position(shown: &[Entry], path: &Path) -> Option<usize> {
    shown.iter().position(|e| e.path == path)
}

impl Selection {
    pub fn len(&self) -> usize {
        self.set.len()
    }

    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.set.contains(path)
    }

    /// Where the keyboard is; it may not be selected (Ctrl+click took it out).
    pub fn current(&self) -> Option<&Path> {
        self.current.as_deref()
    }

    pub fn clear(&mut self) {
        *self = Selection::default();
    }

    /// A plain click: that one and nothing else.
    pub fn only(&mut self, path: &Path) {
        self.set.clear();
        self.set.insert(path.to_owned());
        self.current = Some(path.to_owned());
        self.anchor = Some(path.to_owned());
    }

    /// Ctrl+click: in if it was out, out if it was in.
    pub fn toggle(&mut self, path: &Path) {
        if !self.set.remove(path) {
            self.set.insert(path.to_owned());
        }
        self.current = Some(path.to_owned());
        self.anchor = Some(path.to_owned());
    }

    /// Shift+click: from the anchor to `path`, both included, in the order
    /// shown; what was selected outside is dropped. The anchor stays.
    pub fn range_to(&mut self, shown: &[Entry], path: &Path) {
        let Some(to) = position(shown, path) else { return };
        let from = self.anchor.as_deref().and_then(|a| position(shown, a));
        let Some(from) = from else {
            self.only(path);
            return;
        };
        self.set = shown[from.min(to)..=from.max(to)].iter().map(|e| e.path.clone()).collect();
        self.current = Some(path.to_owned());
    }

    /// After pasting: those of `paths` that are in sight, and nothing else.
    /// Says whether any was.
    pub fn only_these(&mut self, shown: &[Entry], paths: &[PathBuf]) -> bool {
        let found: Vec<&Entry> = shown.iter().filter(|e| paths.contains(&e.path)).collect();
        let Some(first) = found.first() else { return false };
        self.current = Some(first.path.clone());
        self.anchor = self.current.clone();
        self.set = found.iter().map(|e| e.path.clone()).collect();
        true
    }

    /// PAN-95: everything in sight.
    pub fn all(&mut self, shown: &[Entry]) {
        self.set = shown.iter().map(|e| e.path.clone()).collect();
        if self.current.as_deref().and_then(|c| position(shown, c)).is_none() {
            self.current = shown.first().map(|e| e.path.clone());
            self.anchor = self.current.clone();
        }
    }

    /// PAN-95: what was in is out and the other way round, of what is in sight.
    pub fn invert(&mut self, shown: &[Entry]) {
        self.set = shown.iter().filter(|e| !self.set.contains(&e.path)).map(|e| e.path.clone()).collect();
    }

    /// KEY-46: moves the current item `by` places (clamped to the ends);
    /// with `extend` (Shift) it stretches the range from the anchor, else
    /// it selects only where it lands. With no current item it goes to the
    /// first, whatever the direction; only End (`i64::MAX`) goes to the last.
    pub fn step(&mut self, shown: &[Entry], by: i64, extend: bool) {
        if shown.is_empty() {
            return;
        }
        let last = shown.len() as i64 - 1;
        let to = match self.current.as_deref().and_then(|c| position(shown, c)) {
            Some(at) => (at as i64).saturating_add(by).clamp(0, last),
            None if by == i64::MAX => last,
            None => 0,
        } as usize;
        let path = shown[to].path.clone();
        if extend {
            self.range_to(shown, &path);
        } else {
            self.only(&path);
        }
    }

    /// KEY-46, with Ctrl: the current item moves and the selection stays.
    pub fn walk(&mut self, shown: &[Entry], by: i64) {
        if shown.is_empty() {
            return;
        }
        let last = shown.len() as i64 - 1;
        let to = match self.current.as_deref().and_then(|c| position(shown, c)) {
            Some(at) => (at as i64).saturating_add(by).clamp(0, last),
            None if by == i64::MAX => last,
            None => 0,
        } as usize;
        self.current = Some(shown[to].path.clone());
        self.anchor = self.current.clone();
    }

    /// Ctrl+Space: the current item in or out of the selection.
    pub fn toggle_current(&mut self) {
        if let Some(current) = self.current.clone() {
            self.toggle(&current);
        }
    }

    /// PAN-15, the rubber band: what it touches (`hits`, places in `shown`)
    /// and what was selected when it began with Ctrl or Shift (`kept`).
    pub fn band(&mut self, shown: &[Entry], kept: &[PathBuf], hits: impl Iterator<Item = usize>) {
        self.set = kept.iter().cloned().collect();
        let mut last = None;
        for e in hits.filter_map(|i| shown.get(i)) {
            self.set.insert(e.path.clone());
            last = Some(e.path.clone());
        }
        if last.is_some() {
            self.current = last;
            self.anchor = self.current.clone();
        }
    }

    /// Drops what is no longer in sight (deleted, or hidden by the filter).
    pub fn retain_shown(&mut self, shown: &[Entry]) {
        if self.set.is_empty() && self.current.is_none() {
            return;
        }
        let there: HashSet<&Path> = shown.iter().map(|e| e.path.as_path()).collect();
        self.set.retain(|p| there.contains(p.as_path()));
        for mark in [&mut self.current, &mut self.anchor] {
            if mark.as_deref().is_some_and(|p| !there.contains(p)) {
                *mark = None;
            }
        }
    }

    /// MOD-52: a renamed item stays selected under its new name.
    pub fn renamed(&mut self, old: &Path, new: &Path) {
        if self.set.remove(old) {
            self.set.insert(new.to_owned());
        }
        for mark in [&mut self.current, &mut self.anchor] {
            if mark.as_deref() == Some(old) {
                *mark = Some(new.to_owned());
            }
        }
    }

    /// The paths selected, in no order: for when what is shown is not at
    /// hand (a menu drawn while its view is being drawn).
    pub fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.set.iter()
    }

    /// The selected items, in the order shown.
    pub fn entries<'a>(&'a self, shown: &'a [Entry]) -> impl Iterator<Item = &'a Entry> {
        shown.iter().filter(|e| self.set.contains(&e.path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(names: &[&str]) -> Vec<Entry> {
        names.iter().map(|n| Entry::read(&Path::new("/no-existe").join(n))).collect()
    }

    fn names(s: &Selection, shown: &[Entry]) -> String {
        s.entries(shown).map(|e| e.display_name()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn key_46_ctrl_moves_without_selecting_and_the_band() {
        let v = shown(&["a", "b", "c", "d", "e"]);
        let mut s = Selection::default();
        s.only(&v[1].path);
        s.walk(&v, 2);
        assert_eq!((names(&s, &v).as_str(), s.current()), ("b", Some(v[3].path.as_path())));
        s.toggle_current();
        assert_eq!(names(&s, &v), "b d");
        // Shift from there stretches from where Ctrl left it.
        s.step(&v, 1, true);
        assert_eq!(names(&s, &v), "d e");
        s.walk(&v, i64::MIN);
        assert_eq!(s.current(), Some(v[0].path.as_path()));
        // The band: what it touches, with what was kept.
        s.band(&v, &[v[4].path.clone()], 1..3);
        assert_eq!((names(&s, &v).as_str(), s.current()), ("b c e", Some(v[2].path.as_path())));
        s.band(&v, &[], 0..0);
        assert_eq!((names(&s, &v).as_str(), s.current()), ("", Some(v[2].path.as_path())));
    }

    #[test]
    fn pan_15_click_ctrl_and_shift() {
        let v = shown(&["a", "b", "c", "d", "e"]);
        let p = |i: usize| v[i].path.as_path();
        let mut s = Selection::default();
        s.only(p(1));
        assert_eq!(names(&s, &v), "b");
        s.toggle(p(3));
        assert_eq!(names(&s, &v), "b d");
        s.toggle(p(1));
        assert_eq!(names(&s, &v), "d");
        // Shift: from the anchor (b, the last one clicked) to the item, replacing the rest.
        s.range_to(&v, p(3));
        assert_eq!(names(&s, &v), "b c d");
        // The anchor does not move: a second Shift+click turns the range round it.
        s.range_to(&v, p(0));
        assert_eq!(names(&s, &v), "a b");
        assert_eq!(s.current(), Some(p(0)));
        // Shift with no anchor is a plain click.
        let mut s = Selection::default();
        s.range_to(&v, p(2));
        assert_eq!(names(&s, &v), "c");
    }

    #[test]
    fn key_46_arrows() {
        let v = shown(&["a", "b", "c", "d", "e"]);
        let mut s = Selection::default();
        s.step(&v, 1, false);
        assert_eq!(names(&s, &v), "a"); // nothing current: the first
        s.step(&v, 2, false);
        assert_eq!(names(&s, &v), "c");
        s.step(&v, 1, true);
        s.step(&v, 1, true);
        assert_eq!(names(&s, &v), "c d e");
        s.step(&v, 9, true);
        assert_eq!(names(&s, &v), "c d e"); // stops at the end
        s.step(&v, -3, true);
        assert_eq!(names(&s, &v), "b c"); // back through the anchor
        s.step(&v, i64::MIN, false);
        assert_eq!(names(&s, &v), "a");
        // From nowhere every key starts at the first; End, at the last.
        for (by, lands) in [(-1, "a"), (i64::MIN, "a"), (5, "a"), (i64::MAX, "e")] {
            let mut s = Selection::default();
            s.step(&v, by, false);
            assert_eq!(names(&s, &v), lands, "{by}");
        }
        s.step(&[], 1, false); // an empty folder changes nothing
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn pan_95_all_and_invert() {
        let v = shown(&["a", "b", "c"]);
        let mut s = Selection::default();
        s.all(&v);
        assert_eq!((s.len(), s.current()), (3, Some(v[0].path.as_path())));
        s.toggle(&v[1].path);
        s.invert(&v);
        assert_eq!(names(&s, &v), "b");
    }

    #[test]
    fn selection_follows_the_folder() {
        let v = shown(&["a", "b", "c"]);
        let mut s = Selection::default();
        s.all(&v);
        // b is deleted from outside, c is renamed here.
        let new = Path::new("/no-existe/z");
        s.renamed(&v[2].path, new);
        let after = shown(&["a", "z"]);
        s.retain_shown(&after);
        assert_eq!(names(&s, &after), "a z");
        assert!(!s.contains(&v[1].path) && s.len() == 2);
        // The current item going away leaves none, and the arrows start again.
        s.only(new);
        s.retain_shown(&shown(&["a"]));
        assert!(s.is_empty() && s.current().is_none());
    }
}
