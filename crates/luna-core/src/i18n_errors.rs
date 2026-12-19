//! What the system says went wrong, in the window's language: Rust gives
//! these reasons in English only («Permission denied (os error 13)»).

use crate::i18n::{tr, Lang};
use std::io::{Error, ErrorKind};

/// The reason of `e`: ours for the usual kinds, the system's own otherwise.
pub fn reason(lang: Lang, e: &Error) -> String {
    let es = match e.kind() {
        ErrorKind::NotFound => "No existe.",
        ErrorKind::PermissionDenied => "No tienes permiso para abrirla.",
        ErrorKind::NotADirectory => "No es una carpeta.",
        ErrorKind::TimedOut => "No contestó a tiempo.",
        ErrorKind::Interrupted => "Se interrumpió.",
        _ => return e.to_string(),
    };
    tr(lang, es).to_string()
}

pub(crate) const EN: &[(&str, &str)] = &[
    ("No existe.", "It does not exist."),
    ("No tienes permiso para abrirla.", "You do not have permission to open it."),
    ("No es una carpeta.", "It is not a folder."),
    ("No contestó a tiempo.", "It did not answer in time."),
    ("Se interrumpió.", "It was interrupted."),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_reasons_are_in_the_language() {
        let denied = Error::from(ErrorKind::PermissionDenied);
        assert_eq!(reason(Lang::Es, &denied), "No tienes permiso para abrirla.");
        assert_eq!(reason(Lang::En, &denied), "You do not have permission to open it.");
        assert_eq!(reason(Lang::Es, &Error::from(ErrorKind::NotFound)), "No existe.");
        // Any other keeps what the system says.
        let other = Error::other("algo raro");
        assert_eq!(reason(Lang::Es, &other), "algo raro");
    }
}
