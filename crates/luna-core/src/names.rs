//! Nombres de archivo: nombre único (OPS-25), validación (WIN32-06), extensiones (TIL-12).

use crate::i18n::tr;
use std::path::Path;

/// ¿Está ocupado el nombre? Un enlace roto también ocupa (OPS-25).
pub fn occupied(dir: &Path, name: &str) -> bool {
    std::fs::symlink_metadata(dir.join(name)).is_ok()
}

/// Extensión para el nombre único: desde el **primer** punto, o la última si pasa de 10
/// caracteres; los nombres que empiezan por punto no tienen (OPS-25, PAN-82).
pub fn split_for_copy(name: &str) -> (&str, &str) {
    if name.starts_with('.') {
        return (name, "");
    }
    let Some(first) = name.find('.') else { return (name, "") };
    if first + 1 >= name.len() {
        return (name, "");
    }
    let mut ext_start = first;
    if name.len() - first > 10 {
        ext_start = name.rfind('.').unwrap_or(first);
        if ext_start + 1 >= name.len() {
            return (name, "");
        }
    }
    (&name[..ext_start], &name[ext_start..])
}

/// Quita un « (copia)» o « (copia N)» final.
fn strip_copy_suffix<'a>(base: &'a str, word: &str) -> &'a str {
    let Some(rest) = base.strip_suffix(')') else { return base };
    let marker = format!(" ({word}");
    let Some(i) = rest.rfind(&marker) else { return base };
    let tail = &rest[i + marker.len()..];
    if tail.is_empty() || (tail.starts_with(' ') && tail[1..].chars().all(|c| c.is_ascii_digit()) && tail.len() > 1) {
        &base[..i]
    } else {
        base
    }
}

/// Primer nombre libre en `dir` (OPS-25): `a.txt` → `a (copia).txt` → `a (copia 2).txt`.
pub fn unique_name(dir: &Path, name: &str) -> String {
    unique_name_with(name, |n| occupied(dir, n))
}

/// Igual, con una función que dice si un nombre está ocupado (para probar sin disco y
/// para el renombrado en lote).
pub fn unique_name_with(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    let word = tr("copia");
    let (base, ext) = split_for_copy(name);
    let base = strip_copy_suffix(base, &word);
    for i in 1.. {
        let cand = if i == 1 { format!("{base} ({word}){ext}") } else { format!("{base} ({word} {i}){ext}") };
        if !taken(&cand) {
            return cand;
        }
    }
    unreachable!()
}

/// Por qué un nombre no vale en Windows (WIN32-06). El texto está en español.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BadName {
    Empty,
    BadChar(char),
    Control,
    TrailingDotOrSpace,
    Reserved(String),
    TooLong,
}

impl BadName {
    pub fn message(&self) -> String {
        match self {
            BadName::Empty => tr("El nombre no puede estar vacío."),
            BadName::BadChar('/') => tr("El nombre no puede contener «/»."),
            BadName::BadChar(c) => crate::i18n::trf("El nombre no puede contener «%1».", &[&c.to_string()]),
            BadName::Control => tr("El nombre no puede contener caracteres de control."),
            BadName::TrailingDotOrSpace => tr("El nombre no puede acabar en punto ni en espacio."),
            BadName::Reserved(n) => crate::i18n::trf("«%1» es un nombre reservado de Windows.", &[n]),
            BadName::TooLong => tr("El nombre es demasiado largo."),
        }
    }
}

#[cfg(windows)]
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "COM¹", "COM²",
    "COM³", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "LPT¹", "LPT²", "LPT³",
];

/// Valida un nombre nuevo (ya recortado) para Windows (WIN32-06).
#[cfg(windows)]
pub fn validate(name: &str) -> Result<(), BadName> {
    if name.is_empty() {
        return Err(BadName::Empty);
    }
    for c in name.chars() {
        if (c as u32) < 32 {
            return Err(BadName::Control);
        }
        if "<>:\"/\\|?*".contains(c) {
            return Err(BadName::BadChar(c));
        }
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err(BadName::TrailingDotOrSpace);
    }
    let stem = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        return Err(BadName::Reserved(stem));
    }
    if name.encode_utf16().count() > 255 {
        return Err(BadName::TooLong);
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn validate(name: &str) -> Result<(), BadName> {
    if name.is_empty() || name == "." || name == ".." { return Err(BadName::Empty); }
    if name.contains('/') { return Err(BadName::BadChar('/')); }
    if name.contains('\0') { return Err(BadName::Control); }
    if name.len() > 255 { return Err(BadName::TooLong); }
    Ok(())
}

/// Texto de la etiqueta de extensión de las tarjetas (TIL-12).
pub fn ext_label(name: &str) -> Option<String> {
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 == name.len() {
        return None;
    }
    let ext = &name[dot + 1..];
    if ext.chars().count() > 10 || !ext.chars().all(|c| c.is_alphanumeric() || "+-_".contains(c)) {
        return None;
    }
    Some(ext.to_uppercase().chars().take(4).collect())
}

/// Nombre sin extensión (para «No tocar la extensión», respetando las dobles: `.tar.gz`).
pub fn stem_and_ext(name: &str) -> (&str, &str) {
    let lower = name.to_ascii_lowercase();
    for d in [".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tar.lz4"] {
        if lower.ends_with(d) && lower.len() > d.len() {
            let i = name.len() - d.len();
            return (&name[..i], &name[i..]);
        }
    }
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ops_25_nombre_unico() {
        crate::i18n::init("es");
        let taken = |set: &'static [&'static str]| move |n: &str| set.contains(&n);
        assert_eq!(unique_name_with("a.txt", taken(&["a.txt"])), "a (copia).txt");
        assert_eq!(unique_name_with("a.txt", taken(&["a.txt", "a (copia).txt"])), "a (copia 2).txt");
        assert_eq!(unique_name_with("a (copia).txt", taken(&["a (copia).txt"])), "a (copia 2).txt");
        assert_eq!(unique_name_with("foto.tar.gz", taken(&["foto.tar.gz"])), "foto (copia).tar.gz");
        assert_eq!(unique_name_with(".bashrc", taken(&[".bashrc"])), ".bashrc (copia)");
        assert_eq!(unique_name_with("libre", taken(&[])), "libre");
        // Extensión de más de 10 caracteres: solo la última.
        assert_eq!(unique_name_with("informe.final.version.pdf", taken(&["informe.final.version.pdf"])), "informe.final.version (copia).pdf");
    }

    #[test]
    #[cfg(windows)]
    fn win32_06_validacion() {
        assert!(validate("hola.txt").is_ok());
        assert_eq!(validate("a/b"), Err(BadName::BadChar('/')));
        assert_eq!(validate("a:b"), Err(BadName::BadChar(':')));
        assert_eq!(validate("nombre."), Err(BadName::TrailingDotOrSpace));
        assert_eq!(validate("con"), Err(BadName::Reserved("CON".into())));
        assert_eq!(validate("NUL.txt"), Err(BadName::Reserved("NUL".into())));
        assert!(validate("console").is_ok());
        assert_eq!(validate(""), Err(BadName::Empty));
    }

    #[test]
    #[cfg(unix)]
    fn nombres_unix() {
        assert!(validate("a:b").is_ok());
        assert!(validate("con").is_ok());
        assert!(validate("nombre.").is_ok());
        assert_eq!(validate("a/b"), Err(BadName::BadChar('/')));
        assert_eq!(validate(".."), Err(BadName::Empty));
        assert_eq!(validate("x\0y"), Err(BadName::Control));
    }

    #[test]
    fn til_12_extension() {
        assert_eq!(ext_label("copia.tar.gz").as_deref(), Some("GZ"));
        assert_eq!(ext_label("x.AppImage").as_deref(), Some("APPI"));
        assert_eq!(ext_label(".bashrc"), None);
        assert_eq!(ext_label("Makefile"), None);
        assert_eq!(ext_label("raro."), None);
        assert_eq!(ext_label("1. Introducción al tema"), None);
    }
}
