//! Colour tags (TAG-01 to 06) and starred items (VIRT-13 to 15): two lists
//! of paths kept in the settings file, in the format Luna 1.5.1 writes
//! (`[tags] paths`, `[starred] paths`), so that both versions share them
//! (GEN-12). Only the lists are here; the window draws the dots and menus.
//!
//! A path is kept as the text Qt would write. One that is not valid UTF-8
//! cannot be written faithfully (Luna 1.5.1 cannot either): its mark works
//! while Luna runs, and after a restart points at a name that is not there.

use crate::i18n::{tr, Lang};
use crate::settings::Ini;
use crate::theme::{Rgb, Theme};
use crate::undo::{Pair, Step};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const TAGS_KEY: &str = "tags/paths";
pub const STARRED_KEY: &str = "starred/paths";

/// TAG-01: the seven tags, by their number in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Colour {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Grey,
}

impl Colour {
    pub const ALL: [Colour; 7] = [
        Colour::Red,
        Colour::Orange,
        Colour::Yellow,
        Colour::Green,
        Colour::Blue,
        Colour::Purple,
        Colour::Grey,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    /// `None` for anything but 0 to 6.
    pub fn from_index(i: i64) -> Option<Colour> {
        usize::try_from(i).ok().and_then(|i| Colour::ALL.get(i).copied())
    }

    pub fn name(self, lang: Lang) -> &'static str {
        const NAMES: [&str; 7] = ["Rojo", "Naranja", "Amarillo", "Verde", "Azul", "Morado", "Gris"];
        tr(lang, NAMES[self.index()])
    }

    /// The theme's colour for the dot.
    pub fn rgb(self, theme: &Theme) -> Rgb {
        match self {
            Colour::Red => theme.red,
            Colour::Orange => theme.orange,
            Colour::Yellow => theme.yellow,
            Colour::Green => theme.green,
            Colour::Blue => theme.blue,
            Colour::Purple => theme.magenta,
            Colour::Grey => theme.fg_dim,
        }
    }
}

/// The text a path is kept as.
fn text(path: &Path) -> Cow<'_, str> {
    path.to_string_lossy()
}

/// What two paths are compared by: themselves, or without telling capitals
/// apart where the system does not (Windows).
fn key(path: &str, fold: bool) -> Cow<'_, str> {
    if fold {
        Cow::Owned(path.to_lowercase())
    } else {
        Cow::Borrowed(path)
    }
}

/// VIRT-15: where `path` is after `moves`: the new path if it is one of the
/// things moved, the new beginning if it is inside a folder that was.
fn moved(path: &str, moves: &[(String, String)], fold: bool) -> Option<String> {
    let path_key = key(path, fold);
    for (from, to) in moves {
        let from_key = key(from, fold);
        if from_key.is_empty() {
            continue;
        }
        if path_key == from_key {
            return Some(to.clone());
        }
        // Lower case may change how long a text is: the rest is cut from
        // the original only where both are the same length.
        if let Some(rest) = path_key.strip_prefix(from_key.as_ref()) {
            let inside = rest.starts_with('/') || (cfg!(windows) && rest.starts_with('\\'));
            if inside && path_key.len() == path.len() && from_key.len() == from.len() {
                return Some(format!("{to}{}", &path[from.len()..]));
            }
        }
    }
    None
}

/// A whole list after `moves`: each kept path with its place in the old
/// list, or `None` if nothing in it moved. Every path is looked up in the
/// list as it was, so swapping two names (a↔b) keeps both marks. Where two
/// end up at the same path, the one that moved there stays: it is the file
/// that is there now.
fn follow(order: &[String], moves: &[Pair], fold: bool) -> Option<Vec<(usize, String)>> {
    let moves: Vec<(String, String)> = moves.iter().map(|(a, b)| (text(a).into_owned(), text(b).into_owned())).collect();
    let after: Vec<Option<String>> = order.iter().map(|p| moved(p, &moves, fold)).collect();
    if after.iter().all(Option::is_none) {
        return None;
    }
    let mut winner: HashMap<String, usize> = HashMap::new();
    for moved_ones in [true, false] {
        for (i, new) in after.iter().enumerate() {
            if new.is_some() == moved_ones {
                let path = new.as_deref().unwrap_or(&order[i]);
                winner.entry(key(path, fold).into_owned()).or_insert(i);
            }
        }
    }
    let mut out = Vec::new();
    for (i, new) in after.into_iter().enumerate() {
        let path = new.unwrap_or_else(|| order[i].clone());
        if winner.get(key(&path, fold).as_ref()) == Some(&i) {
            out.push((i, path));
        }
    }
    Some(out)
}

/// UND-08: the moves a step made, for [`Tags::follow`] and
/// [`Starred::follow`]: those of a move or a rename, turned round when the
/// step is being undone. Copies, links and the trash move no mark.
pub fn moves_of(step: &Step, undoing: bool) -> Vec<Pair> {
    match step {
        Step::Move(pairs) | Step::Rename(pairs) => pairs
            .iter()
            .map(|(before, after)| {
                if undoing {
                    (after.clone(), before.clone())
                } else {
                    (before.clone(), after.clone())
                }
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The colour tags: one at most per path, the last tagged first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tags {
    order: Vec<String>,
    colours: HashMap<String, Colour>,
    fold: bool,
}

impl Default for Tags {
    fn default() -> Self {
        Tags::new(cfg!(windows))
    }
}

impl Tags {
    /// `fold`: capitals are not told apart (what `cfg!(windows)` says
    /// outside the tests).
    pub fn new(fold: bool) -> Tags {
        Tags {
            order: Vec::new(),
            colours: HashMap::new(),
            fold,
        }
    }

    pub fn load(ini: &Ini) -> Tags {
        let mut tags = Tags::default();
        tags.read(&ini.list(TAGS_KEY));
        tags
    }

    /// TAG-02: `index|path` each; a wrong index, an empty path and a path
    /// seen before are dropped.
    pub fn read(&mut self, items: &[String]) {
        self.order.clear();
        self.colours.clear();
        for item in items {
            let Some((index, path)) = item.split_once('|') else {
                continue;
            };
            let Some(colour) = index.trim().parse().ok().and_then(Colour::from_index) else {
                continue;
            };
            let k = key(path, self.fold).into_owned();
            if path.is_empty() || self.colours.contains_key(&k) {
                continue;
            }
            self.colours.insert(k, colour);
            self.order.push(path.to_string());
        }
    }

    pub fn to_list(&self) -> Vec<String> {
        self.order
            .iter()
            .map(|p| format!("{}|{p}", self.colour_of(p).map_or(0, Colour::index)))
            .collect()
    }

    pub fn save(&self, ini: &mut Ini) {
        ini.set_list(TAGS_KEY, &self.to_list());
    }

    fn colour_of(&self, path: &str) -> Option<Colour> {
        self.colours.get(key(path, self.fold).as_ref()).copied()
    }

    /// The tag of a path: one look in a table, for every item of a listing.
    pub fn of(&self, path: &Path) -> Option<Colour> {
        if self.colours.is_empty() {
            return None;
        }
        self.colour_of(&text(path))
    }

    /// TAG-03: gives `colour` to each path, which goes to the front; the
    /// same colour again changes nothing; `None` takes the tag away. Says
    /// whether anything changed (and so whether to save).
    pub fn set(&mut self, paths: &[PathBuf], colour: Option<Colour>) -> bool {
        let mut any = false;
        for path in paths {
            let path = text(path);
            if path.is_empty() {
                continue;
            }
            let k = key(&path, self.fold).into_owned();
            let had = self.colours.get(&k).copied();
            if had == colour {
                continue;
            }
            if had.is_some() {
                self.order.retain(|p| key(p, self.fold) != k);
            }
            match colour {
                Some(c) => {
                    self.order.insert(0, path.into_owned());
                    self.colours.insert(k, c);
                }
                None => {
                    self.colours.remove(&k);
                }
            }
            any = true;
        }
        any
    }

    /// What carries `colour`, the last tagged first: the place `tag:///N`.
    pub fn paths(&self, colour: Colour) -> Vec<PathBuf> {
        self.order.iter().filter(|p| self.colour_of(p) == Some(colour)).map(PathBuf::from).collect()
    }

    /// TAG-06: the colours in use, by index. As in Luna, a colour whose
    /// files are all gone is still in use (TAG-04: deleting does not forget).
    pub fn used(&self) -> Vec<Colour> {
        Colour::ALL.into_iter().filter(|c| self.colours.values().any(|v| v == c)).collect()
    }

    /// The same, counting only paths `there` says exist: what the sidebar
    /// can show so that no colour leads to an empty list.
    pub fn used_where(&self, there: impl Fn(&Path) -> bool) -> Vec<Colour> {
        let mut used = [false; 7];
        for path in &self.order {
            if let Some(c) = self.colour_of(path) {
                used[c.index()] = used[c.index()] || there(Path::new(path));
            }
        }
        Colour::ALL.into_iter().filter(|c| used[c.index()]).collect()
    }

    /// TAG-05: the colour every one of `paths` has, the one the menu ticks.
    pub fn common(&self, paths: &[PathBuf]) -> Option<Colour> {
        let first = self.of(paths.first()?)?;
        paths.iter().all(|p| self.of(p) == Some(first)).then_some(first)
    }

    /// TAG-05: does any of them have a tag? («Quitar etiqueta» is enabled.)
    pub fn any(&self, paths: &[PathBuf]) -> bool {
        paths.iter().any(|p| self.of(p).is_some())
    }

    /// TAG-04, UND-08: the tags go with what was moved or renamed, and with
    /// what is inside a folder that was. Says whether anything changed.
    pub fn follow(&mut self, moves: &[Pair]) -> bool {
        let Some(after) = follow(&self.order, moves, self.fold) else {
            return false;
        };
        let mut colours = HashMap::with_capacity(after.len());
        let mut order = Vec::with_capacity(after.len());
        for (was, path) in after {
            if let Some(c) = self.colour_of(&self.order[was]) {
                colours.insert(key(&path, self.fold).into_owned(), c);
                order.push(path);
            }
        }
        self.order = order;
        self.colours = colours;
        true
    }
}

/// The starred files and folders, the last starred first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Starred {
    order: Vec<String>,
    keys: HashSet<String>,
    fold: bool,
}

impl Default for Starred {
    fn default() -> Self {
        Starred::new(cfg!(windows))
    }
}

impl Starred {
    pub fn new(fold: bool) -> Starred {
        Starred {
            order: Vec::new(),
            keys: HashSet::new(),
            fold,
        }
    }

    pub fn load(ini: &Ini) -> Starred {
        let mut starred = Starred::default();
        starred.read(&ini.list(STARRED_KEY));
        starred
    }

    /// VIRT-13. Empty and repeated paths are dropped.
    pub fn read(&mut self, items: &[String]) {
        self.order.clear();
        self.keys.clear();
        for path in items {
            if !path.is_empty() && self.keys.insert(key(path, self.fold).into_owned()) {
                self.order.push(path.clone());
            }
        }
    }

    pub fn to_list(&self) -> Vec<String> {
        self.order.clone()
    }

    pub fn save(&self, ini: &mut Ini) {
        ini.set_list(STARRED_KEY, &self.order);
    }

    pub fn contains(&self, path: &Path) -> bool {
        !self.keys.is_empty() && self.keys.contains(key(&text(path), self.fold).as_ref())
    }

    /// VIRT-14: is the whole selection starred? Then the menu offers
    /// «Quitar de destacados», else «Destacar».
    pub fn all(&self, paths: &[PathBuf]) -> bool {
        !paths.is_empty() && paths.iter().all(|p| self.contains(p))
    }

    /// Stars those that are not yet; each goes to the front.
    pub fn add(&mut self, paths: &[PathBuf]) -> bool {
        let mut any = false;
        for path in paths {
            let path = text(path);
            if !path.is_empty() && self.keys.insert(key(&path, self.fold).into_owned()) {
                self.order.insert(0, path.into_owned());
                any = true;
            }
        }
        any
    }

    pub fn remove(&mut self, paths: &[PathBuf]) -> bool {
        let mut any = false;
        for path in paths {
            let k = key(&text(path), self.fold).into_owned();
            if self.keys.remove(&k) {
                self.order.retain(|p| key(p, self.fold) != k);
                any = true;
            }
        }
        any
    }

    /// The place `starred:///`.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.order.iter().map(PathBuf::from).collect()
    }

    /// VIRT-15, UND-08: as [`Tags::follow`].
    pub fn follow(&mut self, moves: &[Pair]) -> bool {
        let Some(after) = follow(&self.order, moves, self.fold) else {
            return false;
        };
        self.order = after.into_iter().map(|(_, path)| path).collect();
        self.keys = self.order.iter().map(|p| key(p, self.fold).into_owned()).collect();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<Pair> {
        list.iter().map(|(a, b)| (PathBuf::from(a), PathBuf::from(b))).collect()
    }

    fn texts(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn tag_01_seven_colours() {
        let es: Vec<&str> = Colour::ALL.iter().map(|c| c.name(Lang::Es)).collect();
        let en: Vec<&str> = Colour::ALL.iter().map(|c| c.name(Lang::En)).collect();
        assert_eq!(es, ["Rojo", "Naranja", "Amarillo", "Verde", "Azul", "Morado", "Gris"]);
        assert_eq!(en, ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Grey"]);
        assert_eq!(Colour::from_index(5), Some(Colour::Purple));
        assert_eq!((Colour::from_index(7), Colour::from_index(-1)), (None, None));
        let theme = crate::theme::builtin().remove(0);
        assert_eq!((Colour::Purple.rgb(&theme), Colour::Grey.rgb(&theme)), (theme.magenta, theme.fg_dim));
    }

    #[test]
    fn tag_02_the_list_in_the_settings_file() {
        // What Luna 1.5.1 wrote: bad indexes, empty and repeated paths go.
        let ini = Ini::parse("[tags]\npaths=4|/a b, \"0|/c,d\", 9|/no, x|/no, 2|, 1|/a b, 6|/raro|con barra\n");
        let mut tags = Tags::load(&ini);
        assert_eq!(tags.of(Path::new("/a b")), Some(Colour::Blue));
        assert_eq!(tags.of(Path::new("/c,d")), Some(Colour::Red));
        assert_eq!(tags.of(Path::new("/raro|con barra")), Some(Colour::Grey));
        assert_eq!(tags.of(Path::new("/no")), None);
        assert_eq!(tags.to_list(), texts(&["4|/a b", "0|/c,d", "6|/raro|con barra"]));
        // Written the way it was read.
        let mut out = Ini::default();
        tags.save(&mut out);
        assert_eq!(out.get(TAGS_KEY), Some("4|/a b, \"0|/c,d\", 6|/raro|con barra"));
        assert_eq!(Tags::load(&out), tags);
        // With none left, Qt's empty list.
        tags.set(&paths(&["/a b", "/c,d", "/raro|con barra"]), None);
        tags.save(&mut out);
        assert_eq!(out.get(TAGS_KEY), Some("@Invalid()"));
        assert_eq!(Tags::load(&Ini::default()).to_list(), texts(&[]));
    }

    #[test]
    fn tag_03_setting_and_removing() {
        let mut tags = Tags::new(false);
        assert!(tags.set(&paths(&["/a", "/b"]), Some(Colour::Red)));
        assert_eq!(tags.to_list(), texts(&["0|/b", "0|/a"])); // the last tagged first
                                                              // The same colour again: nothing, and no reason to save.
        assert!(!tags.set(&paths(&["/a"]), Some(Colour::Red)));
        assert_eq!(tags.to_list(), texts(&["0|/b", "0|/a"]));
        // Another colour takes the place of the old one and goes to the front.
        assert!(tags.set(&paths(&["/a"]), Some(Colour::Green)));
        assert_eq!(tags.to_list(), texts(&["3|/a", "0|/b"]));
        assert_eq!(tags.paths(Colour::Red), paths(&["/b"]));
        assert!(tags.set(&paths(&["/b", "/nunca"]), None));
        assert!(!tags.set(&paths(&["/b"]), None));
        assert_eq!(tags.to_list(), texts(&["3|/a"]));
    }

    #[test]
    fn tag_04_follows_moves_and_what_is_inside_a_moved_folder() {
        let mut tags = Tags::new(false);
        tags.set(&paths(&["/d/sub/x.txt"]), Some(Colour::Blue));
        tags.set(&paths(&["/d/a.txt"]), Some(Colour::Red));
        tags.set(&paths(&["/d2/b.txt"]), Some(Colour::Green));
        assert!(tags.follow(&pairs(&[("/d/a.txt", "/e/z.txt"), ("/d/sub", "/e/sub nuevo")])));
        assert_eq!(tags.to_list(), texts(&["3|/d2/b.txt", "0|/e/z.txt", "4|/e/sub nuevo/x.txt"]));
        // `/d2` only starts like `/d`: it is not inside it.
        assert!(!tags.follow(&pairs(&[("/d", "/otra")])));
        assert_eq!(tags.of(Path::new("/d2/b.txt")), Some(Colour::Green));
        // Deleting does not forget: the tag is there if the file comes back.
        assert_eq!(tags.used(), [Colour::Red, Colour::Green, Colour::Blue]);
        assert_eq!(tags.used_where(|p| p.starts_with("/e")), [Colour::Red, Colour::Blue]);
    }

    /// The flaw noted under the tags: a↔b in one batch lost a tag.
    #[test]
    fn tag_04_swapping_two_names_keeps_both_tags() {
        let mut tags = Tags::new(false);
        tags.set(&paths(&["/d/a"]), Some(Colour::Red));
        tags.set(&paths(&["/d/b"]), Some(Colour::Blue));
        assert!(tags.follow(&pairs(&[("/d/a", "/d/b"), ("/d/b", "/d/a")])));
        assert_eq!(
            (tags.of(Path::new("/d/a")), tags.of(Path::new("/d/b"))),
            (Some(Colour::Blue), Some(Colour::Red))
        );
        assert_eq!(tags.to_list(), texts(&["4|/d/a", "0|/d/b"]));
        // What is moved over a tagged path brings its own tag: one path, one tag.
        assert!(tags.follow(&pairs(&[("/d/b", "/d/a")])));
        assert_eq!(tags.to_list(), texts(&["0|/d/a"]));
    }

    #[test]
    fn tag_05_what_the_menu_ticks() {
        let mut tags = Tags::new(false);
        tags.set(&paths(&["/a", "/b"]), Some(Colour::Yellow));
        tags.set(&paths(&["/c"]), Some(Colour::Red));
        assert_eq!(tags.common(&paths(&["/a", "/b"])), Some(Colour::Yellow));
        assert_eq!(tags.common(&paths(&["/a", "/c"])), None);
        assert_eq!(tags.common(&paths(&["/a", "/sin"])), None);
        assert_eq!(tags.common(&[]), None);
        assert!(tags.any(&paths(&["/sin", "/c"])) && !tags.any(&paths(&["/sin"])));
    }

    #[test]
    fn tag_06_colours_in_use_by_index() {
        let mut tags = Tags::new(false);
        assert_eq!(tags.used(), []);
        tags.set(&paths(&["/a"]), Some(Colour::Grey));
        tags.set(&paths(&["/b"]), Some(Colour::Orange));
        assert_eq!(tags.used(), [Colour::Orange, Colour::Grey]);
        tags.set(&paths(&["/a"]), None);
        assert_eq!(tags.used(), [Colour::Orange]);
    }

    /// «Windows: comparar rutas sin distinguir mayúsculas».
    #[test]
    fn tag_windows_capitals_are_not_told_apart() {
        let mut tags = Tags::new(true);
        tags.set(&paths(&["C:/Fotos/Ana.JPG"]), Some(Colour::Red));
        assert_eq!(tags.of(Path::new("c:/fotos/ana.jpg")), Some(Colour::Red));
        assert!(!tags.set(&paths(&["c:/FOTOS/ana.jpg"]), Some(Colour::Red)));
        assert!(tags.follow(&pairs(&[("c:/fotos", "D:/Copia")])));
        assert_eq!(tags.to_list(), texts(&["0|D:/Copia/Ana.JPG"]));
        let mut starred = Starred::new(true);
        starred.add(&paths(&["C:/A", "c:/a"]));
        assert_eq!(starred.to_list(), texts(&["C:/A"]));
        assert!(starred.remove(&paths(&["c:/A"])) && starred.paths().is_empty());
    }

    #[test]
    fn virt_13_starred_in_the_settings_file() {
        let ini = Ini::parse("[starred]\npaths=/a b, \"/c,d\", /a b\n");
        let mut starred = Starred::load(&ini);
        assert_eq!(starred.paths(), paths(&["/a b", "/c,d"]));
        // The last starred first; a folder is as good as a file.
        assert!(starred.add(&paths(&["/carpeta", "/a b"])));
        assert_eq!(starred.to_list(), texts(&["/carpeta", "/a b", "/c,d"]));
        let mut out = Ini::default();
        starred.save(&mut out);
        assert_eq!(out.get(STARRED_KEY), Some("/carpeta, /a b, \"/c,d\""));
        assert_eq!(Starred::load(&out), starred);
        // One alone is plain text, none is Qt's empty list.
        starred.remove(&paths(&["/carpeta", "/c,d"]));
        starred.save(&mut out);
        assert_eq!(out.get(STARRED_KEY), Some("/a b"));
        starred.remove(&paths(&["/a b"]));
        starred.save(&mut out);
        assert_eq!(out.get(STARRED_KEY), Some("@Invalid()"));
    }

    #[test]
    fn virt_14_star_or_unstar() {
        let mut starred = Starred::new(false);
        starred.add(&paths(&["/a"]));
        // Not all of the selection is starred: «Destacar» adds the missing ones.
        assert!(!starred.all(&paths(&["/a", "/b"])) && !starred.all(&[]));
        assert!(starred.add(&paths(&["/a", "/b"])));
        assert_eq!(starred.to_list(), texts(&["/b", "/a"]));
        assert!(!starred.add(&paths(&["/a"])));
        // All of it is: «Quitar de destacados».
        assert!(starred.all(&paths(&["/a", "/b"])));
        assert!(starred.remove(&paths(&["/a", "/b"])) && !starred.remove(&paths(&["/a"])));
        assert!(!starred.contains(Path::new("/a")));
    }

    #[test]
    fn virt_15_starred_follow_moves() {
        let mut starred = Starred::new(false);
        starred.add(&paths(&["/d/sub/x", "/d/a", "/otra"]));
        assert!(starred.follow(&pairs(&[("/d/a", "/d/b"), ("/d/sub", "/e/sub")])));
        assert_eq!(starred.to_list(), texts(&["/otra", "/d/b", "/e/sub/x"]));
        assert!(starred.contains(Path::new("/e/sub/x")) && !starred.contains(Path::new("/d/a")));
        // A swap in one batch, and two that end up being the same: no repeats.
        assert!(starred.follow(&pairs(&[("/otra", "/d/b"), ("/d/b", "/otra")])));
        assert_eq!(starred.to_list(), texts(&["/d/b", "/otra", "/e/sub/x"]));
        assert!(starred.follow(&pairs(&[("/otra", "/d/b")])));
        assert_eq!(starred.to_list(), texts(&["/d/b", "/e/sub/x"]));
        // What was done outside Luna is not followed: nothing to do, nothing to save.
        assert!(!starred.follow(&pairs(&[("/no/esta", "/x")])));
    }

    #[test]
    fn und_08_undo_and_redo_carry_tags_and_stars() {
        let mut tags = Tags::new(false);
        let mut starred = Starred::new(false);
        tags.set(&paths(&["/d/viejo/dentro.txt"]), Some(Colour::Green));
        starred.add(&paths(&["/d/viejo"]));
        let step = Step::Move(pairs(&[("/d/viejo", "/e/nuevo")]));
        // Done.
        let moves = moves_of(&step, false);
        assert!(tags.follow(&moves) && starred.follow(&moves));
        assert_eq!(tags.of(Path::new("/e/nuevo/dentro.txt")), Some(Colour::Green));
        assert!(starred.contains(Path::new("/e/nuevo")));
        // Undone: the other way round.
        let back = moves_of(&step, true);
        assert!(tags.follow(&back) && starred.follow(&back));
        assert_eq!(tags.to_list(), texts(&["3|/d/viejo/dentro.txt"]));
        assert_eq!(starred.to_list(), texts(&["/d/viejo"]));
        // A rename does the same; a copy carries no mark (TAG-04, VIRT-15).
        assert_eq!(moves_of(&Step::Rename(pairs(&[("/a", "/b")])), false), pairs(&[("/a", "/b")]));
        assert!(moves_of(&Step::Copy(pairs(&[("/a", "/b")])), false).is_empty());
        assert!(moves_of(&Step::Trash(paths(&["/a"])), true).is_empty());
    }

    /// A listing asks for every item: it must not cost more than a look-up.
    #[test]
    fn tag_lookup_is_fast_enough_for_a_listing() {
        let mut tags = Tags::new(false);
        let many: Vec<PathBuf> = (0..20_000).map(|i| PathBuf::from(format!("/datos/carpeta/archivo-{i}.txt"))).collect();
        tags.read(&many.iter().map(|p| format!("{}|{}", 3, p.display())).collect::<Vec<_>>());
        let started = std::time::Instant::now();
        let mut found = 0;
        for _ in 0..10 {
            found += many.iter().filter(|p| tags.of(p).is_some()).count();
        }
        assert_eq!(found, 200_000);
        // 200 000 look-ups; a second is far more than a table needs, and far
        // less than looking through the list each time would take.
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "{:?}", started.elapsed());
    }
}
