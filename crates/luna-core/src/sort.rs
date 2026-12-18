//! The order of a listing (MOD-40 to MOD-44).

use crate::{Entry, Lang};
use icu_collator::options::{CollatorOptions, Strength};
use icu_collator::preferences::CollationNumericOrdering;
use icu_collator::{Collator, CollatorBorrowed, CollatorPreferences};
use icu_locale_core::locale;
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Name,
    Size,
    Modified,
}

impl Column {
    /// `view/sortColumn`. Type (2), permissions (4) and owner (5) are not
    /// ported yet and sort by name.
    pub fn from_setting(v: i64) -> Column {
        match v {
            1 => Column::Size,
            3 => Column::Modified,
            _ => Column::Name,
        }
    }

    pub fn setting(self) -> i64 {
        match self {
            Column::Name => 0,
            Column::Size => 1,
            Column::Modified => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order {
    pub column: Column,
    pub descending: bool,
    pub folders_first: bool,
}

impl Default for Order {
    fn default() -> Self {
        Order {
            column: Column::Name,
            descending: false,
            folders_first: true,
        }
    }
}

/// Compares names as people read them (MOD-40): Unicode collation of the
/// application's language, numbers by value, capitals ignored, accents told
/// apart, punctuation not ignored.
pub struct NameOrder(CollatorBorrowed<'static>);

impl NameOrder {
    pub fn new(lang: Lang) -> NameOrder {
        let mut prefs = CollatorPreferences::from(match lang {
            Lang::Es => locale!("es"),
            Lang::En => locale!("en"),
        });
        prefs.numeric_ordering = Some(CollationNumericOrdering::True);
        let mut options = CollatorOptions::default();
        options.strength = Some(Strength::Secondary);
        let collator = Collator::try_new(prefs, options).expect("the collation data is compiled in");
        NameOrder(collator)
    }

    pub fn compare(&self, a: &str, b: &str) -> Ordering {
        self.0.compare(a, b)
    }
}

/// Sorts in place. The sort is stable: items that compare equal keep the
/// order of the listing (MOD-41).
pub fn sort(entries: &mut [Entry], order: Order, names: &NameOrder) {
    // The text of each name is made once, not once per comparison.
    let mut keyed: Vec<(String, Entry)> = entries.iter().map(|e| (e.display_name(), e.clone())).collect();
    keyed.sort_by(|(an, a), (bn, b)| {
        // Folders stay on top in both directions (MOD-42).
        if order.folders_first && a.is_dir != b.is_dir {
            return if a.is_dir { Ordering::Less } else { Ordering::Greater };
        }
        let by_column = match order.column {
            Column::Name => Ordering::Equal,
            Column::Size => a.sort_size().cmp(&b.sort_size()),
            Column::Modified => a.mtime.cmp(&b.mtime),
        };
        let o = by_column.then_with(|| names.compare(an, bn));
        if order.descending {
            o.reverse()
        } else {
            o
        }
    });
    for (slot, (_, e)) in entries.iter_mut().zip(keyed) {
        *slot = e;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn file(name: &str, size: u64, mtime: i64) -> Entry {
        let mut e = Entry::read(&Path::new("/no-existe").join(name));
        e.broken = false;
        e.size = Some(size);
        e.mtime = mtime;
        e
    }

    fn dir(name: &str) -> Entry {
        let mut e = file(name, 0, 0);
        e.is_dir = true;
        e.size = None;
        e
    }

    fn names(v: &[Entry]) -> Vec<String> {
        v.iter().map(Entry::display_name).collect()
    }

    /// The order REQUISITOS-RUST.md gives for MOD-40 in Spanish. Names joined
    /// by `=` there compare equal and are given here one per group.
    #[test]
    fn mod_40_order_in_spanish() {
        let expected = [
            "_x",
            "-x",
            ".x",
            "(1)",
            "#a",
            "~a",
            "1",
            "9",
            "10",
            "a (1).txt",
            "a b",
            "a_b",
            "a-b",
            "a.txt",
            "a1.txt",
            "a2",
            "a10",
            "ab",
            "arbol",
            "árbol",
            "arce",
            "b",
            "nz",
            "ñu",
            "oa",
            "z",
        ];
        let order = NameOrder::new(Lang::Es);
        let mut shuffled: Vec<&str> = expected.iter().rev().copied().collect();
        shuffled.sort_by(|a, b| order.compare(a, b));
        assert_eq!(shuffled, expected);
    }

    #[test]
    fn mod_40_case_and_leading_zeros_compare_equal() {
        let order = NameOrder::new(Lang::Es);
        assert_eq!(order.compare("a2", "A2"), Ordering::Equal);
        assert_eq!(order.compare("a2", "a02"), Ordering::Equal);
        assert_eq!(order.compare("arbol", "Arbol"), Ordering::Equal);
        assert_eq!(order.compare("arbol", "árbol"), Ordering::Less);
    }

    #[test]
    fn mod_42_folders_stay_first_when_descending() {
        let order = NameOrder::new(Lang::Es);
        let mut v = vec![file("b.txt", 1, 1), dir("z"), file("a.txt", 1, 1), dir("y")];
        sort(&mut v, Order::default(), &order);
        assert_eq!(names(&v), ["y", "z", "a.txt", "b.txt"]);
        sort(
            &mut v,
            Order {
                descending: true,
                ..Order::default()
            },
            &order,
        );
        assert_eq!(names(&v), ["z", "y", "b.txt", "a.txt"]);
        sort(
            &mut v,
            Order {
                folders_first: false,
                ..Order::default()
            },
            &order,
        );
        assert_eq!(names(&v), ["a.txt", "b.txt", "y", "z"]);
    }

    #[test]
    fn mod_43_size_and_date_then_name() {
        let order = NameOrder::new(Lang::Es);
        let mut v = vec![file("c", 30, 5), file("b", 10, 9), file("a", 10, 7)];
        sort(
            &mut v,
            Order {
                column: Column::Size,
                ..Order::default()
            },
            &order,
        );
        assert_eq!(names(&v), ["a", "b", "c"]);
        sort(
            &mut v,
            Order {
                column: Column::Modified,
                descending: true,
                ..Order::default()
            },
            &order,
        );
        assert_eq!(names(&v), ["b", "a", "c"]);
    }
}
