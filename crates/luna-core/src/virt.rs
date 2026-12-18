//! The virtual places (VIRT-01 to 05): `recent:///`, `starred:///` and
//! `tag:///N`. They are no folders: each is a flat list of paths from
//! anywhere, which [`present`] turns into items to show.

use crate::i18n::{tr, Lang};
use crate::marks::Colour;
use crate::Entry;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Virtual {
    Recent,
    Starred,
    Tag(Colour),
}

impl Virtual {
    /// VIRT-01: what the path bar and the session take for a place. A tag
    /// that is not 0 to 6 is no place.
    pub fn parse(place: &str) -> Option<Virtual> {
        match place {
            "recent:///" => Some(Virtual::Recent),
            "starred:///" => Some(Virtual::Starred),
            _ => {
                let n = place.strip_prefix("tag:///")?;
                // Digits only: `+1` and ` 1` are not what Luna writes.
                if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                n.parse().ok().and_then(Colour::from_index).map(Virtual::Tag)
            }
        }
    }

    pub fn uri(self) -> String {
        match self {
            Virtual::Recent => "recent:///".to_string(),
            Virtual::Starred => "starred:///".to_string(),
            Virtual::Tag(c) => format!("tag:///{}", c.index()),
        }
    }

    /// VIRT-02: the name in tabs, the window's title and the path bar.
    pub fn name(self, lang: Lang) -> &'static str {
        match self {
            Virtual::Recent => tr(lang, "Recientes"),
            Virtual::Starred => tr(lang, "Destacados"),
            Virtual::Tag(c) => c.name(lang),
        }
    }

    /// VIRT-05: what the view says when the place has nothing.
    pub fn empty_text(self, lang: Lang) -> &'static str {
        tr(
            lang,
            match self {
                Virtual::Recent => "No has abierto archivos últimamente",
                Virtual::Starred => "Nada destacado todavía: clic derecho → Destacar",
                Virtual::Tag(_) => "Nada lleva esta etiqueta: clic derecho → Etiqueta",
            },
        )
    }
}

/// VIRT-03: the items of a place. A path that is not there is left out
/// (and not forgotten: it is the list that remembers); a broken link is
/// shown. It reads the disk once per path, so it is for another thread:
/// a path on a server that is down must not stop the window.
pub fn present(paths: &[PathBuf]) -> Vec<Entry> {
    paths.iter().filter(|p| std::fs::symlink_metadata(p).is_ok()).map(|p| Entry::read(p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virt_01_the_three_kinds_of_place() {
        assert_eq!(Virtual::parse("recent:///"), Some(Virtual::Recent));
        assert_eq!(Virtual::parse("starred:///"), Some(Virtual::Starred));
        assert_eq!(Virtual::parse("tag:///0"), Some(Virtual::Tag(Colour::Red)));
        assert_eq!(Virtual::parse("tag:///6"), Some(Virtual::Tag(Colour::Grey)));
        for no in ["tag:///7", "tag:///", "tag:///-1", "tag:///+1", "tag:///1/x", "recent://", "/home", ""] {
            assert_eq!(Virtual::parse(no), None, "{no}");
        }
        for place in [Virtual::Recent, Virtual::Starred, Virtual::Tag(Colour::Blue)] {
            assert_eq!(Virtual::parse(&place.uri()), Some(place));
        }
    }

    #[test]
    fn virt_02_05_names_and_empty_texts() {
        assert_eq!(Virtual::Recent.name(Lang::Es), "Recientes");
        assert_eq!(Virtual::Starred.name(Lang::En), "Starred");
        assert_eq!(Virtual::Tag(Colour::Purple).name(Lang::Es), "Morado");
        assert_eq!(Virtual::Recent.empty_text(Lang::Es), "No has abierto archivos últimamente");
        assert_eq!(Virtual::Starred.empty_text(Lang::En), "Nothing starred yet: right click → Star");
        assert_eq!(
            Virtual::Tag(Colour::Red).empty_text(Lang::Es),
            "Nada lleva esta etiqueta: clic derecho → Etiqueta"
        );
    }

    #[test]
    fn virt_03_what_is_not_there_is_left_out() {
        let d = std::env::temp_dir().join(format!("luna-rs-virt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("carpeta")).unwrap();
        std::fs::write(d.join("a.txt"), b"a").unwrap();
        let mut listed = vec![d.join("a.txt"), d.join("se fue.txt"), d.join("carpeta")];
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("a ninguna parte", d.join("roto")).unwrap();
            listed.push(d.join("roto"));
        }
        let shown = present(&listed);
        let names: Vec<String> = shown.iter().map(Entry::display_name).collect();
        assert_eq!(&names[..2], ["a.txt", "carpeta"]);
        // The whole path is kept: the Type column shows where each one is.
        assert_eq!(shown[0].path, d.join("a.txt"));
        #[cfg(unix)]
        assert!(names.len() == 3 && shown[2].broken);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
