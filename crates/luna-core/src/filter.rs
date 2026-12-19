//! What is shown of a listing: hidden items and the quick filter (MOD-45, MOD-46).

use crate::Entry;
use unicode_normalization::UnicodeNormalization;

/// A name ready to be searched: no accents and no capitals, so «musica» finds
/// «Música». This is what Luna 1.5.1 does (and FALLO-40 asks for).
pub fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub show_hidden: bool,
    needle: String,
}

impl Filter {
    pub fn new(show_hidden: bool) -> Filter {
        Filter {
            show_hidden,
            needle: String::new(),
        }
    }

    /// The quick filter's text, exactly as typed (it is not trimmed).
    pub fn set_text(&mut self, text: &str) {
        self.needle = fold(text);
    }

    pub fn has_text(&self) -> bool {
        !self.needle.is_empty()
    }

    pub fn accepts(&self, e: &Entry) -> bool {
        if e.hidden && !self.show_hidden {
            return false;
        }
        self.needle.is_empty() || fold(&e.display_name()).contains(&self.needle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn named(name: &str) -> Entry {
        let mut e = Entry::read(Path::new("/no-existe").join(name).as_path());
        e.broken = false;
        e
    }

    #[test]
    fn mod_46_ignores_case_and_accents() {
        let mut f = Filter::default();
        f.set_text("musica");
        assert!(f.accepts(&named("Música 2024")));
        assert!(f.accepts(&named("MUSICA.txt")));
        assert!(!f.accepts(&named("Museo")));
        f.set_text("ÁRBOL");
        assert!(f.accepts(&named("arbol.png")));
    }

    #[test]
    fn mod_46_the_text_is_not_trimmed() {
        let mut f = Filter::default();
        f.set_text("a b");
        assert!(f.accepts(&named("a b.txt")));
        assert!(!f.accepts(&named("ab.txt")));
    }

    #[test]
    fn mod_45_hidden_only_when_asked() {
        let mut f = Filter::default();
        assert!(!f.accepts(&named(".config")));
        f.show_hidden = true;
        assert!(f.accepts(&named(".config")));
    }
}
