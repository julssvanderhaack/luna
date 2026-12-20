//! WSL (WIN32-28/29): las carpetas de Linux, que Windows enseña en
//! `\\wsl.localhost\<distribución>`, y lo que hace falta para abrir un terminal en ellas.

use std::path::{Path, PathBuf};

use crate::quote_arg;

/// La distribución y la ruta de dentro de una carpeta de Linux:
/// `\\wsl.localhost\Ubuntu\home\u` (o `\\wsl$\…`) → `Ubuntu` y `/home/u`.
pub fn wsl_split(path: &Path) -> Option<(String, String)> {
    let s = path.to_string_lossy().replace('/', "\\");
    let s = s.strip_prefix(r"\\?\UNC").or(s.strip_prefix('\\'))?;
    let rest = [r"\wsl.localhost\", r"\wsl$\"].iter().find_map(|p| s.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| &s[p.len()..]))?;
    let (distro, inside) = rest.split_once('\\').unwrap_or((rest, ""));
    (!distro.is_empty()).then(|| (distro.to_string(), format!("/{}", wsl_name(&inside.trim_end_matches('\\').replace('\\', "/")))))
}

/// Un nombre tal como es en Linux. Lo que Windows no admite en un nombre (`:`, `?`, `"`…) lo
/// enseña WSL con un carácter de la zona privada: U+F000 más el suyo.
pub fn wsl_name(name: &str) -> String {
    name.chars().map(|c| if ('\u{F001}'..='\u{F07F}').contains(&c) { (c as u32 - 0xF000) as u8 as char } else { c }).collect()
}

/// Cómo se llama `path` desde dentro de `distro`: sus carpetas y los discos de Windows, que
/// están en `drives` (`/mnt/`): `C:\a` → `/mnt/c/a`. `None` si desde allí no se llega.
pub fn wsl_path(path: &Path, distro: &str, drives: &str) -> Option<String> {
    if let Some((d, inside)) = wsl_split(path) {
        return d.eq_ignore_ascii_case(distro).then_some(inside);
    }
    let s = path.to_string_lossy().replace('/', "\\");
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let (letter, rest) = s.split_once(':').filter(|(l, r)| l.len() == 1 && l.as_bytes()[0].is_ascii_alphabetic() && (r.is_empty() || r.starts_with('\\')))?;
    Some(format!("{drives}{}{}", letter.to_ascii_lowercase(), wsl_name(&rest.trim_end_matches('\\').replace('\\', "/"))))
}

/// Al revés: una ruta de `distro` como la ve Windows.
pub fn wsl_unpath(path: &str, distro: &str, drives: &str) -> PathBuf {
    let windows = |s: &str| -> String {
        s.chars().map(|c| if c == '/' { '\\' } else if c < ' ' || r#"<>:"|?*\"#.contains(c) { char::from_u32(c as u32 + 0xF000).unwrap_or(c) } else { c }).collect()
    };
    if let Some(rest) = path.strip_prefix(drives) {
        let (letter, rest) = rest.split_once('/').unwrap_or((rest, ""));
        if letter.len() == 1 && letter.as_bytes()[0].is_ascii_alphabetic() {
            return PathBuf::from(format!(r"{}:\{}", letter.to_ascii_uppercase(), windows(rest)));
        }
    }
    PathBuf::from(format!(r"\\wsl.localhost\{distro}{}", windows(path)))
}

/// `wsl.exe`, el de Windows: por su ruta, para no coger otro que esté en la carpeta actual.
pub fn wsl_exe() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{root}\System32\wsl.exe")
}

/// Los argumentos de `wsl.exe` que abren la sesión de la distribución de `dir` en esa carpeta.
/// Se le da como la ve Windows: él la traduce, y así el nombre nunca lleva comillas que se
/// salgan de la orden.
pub fn wsl_args(dir: &Path) -> Option<Vec<String>> {
    let (distro, inside) = wsl_split(dir)?;
    let dir = wsl_unpath(&inside, &distro, "\0");
    let dir = dir.to_string_lossy().trim_end_matches('\\').to_string();
    Some(vec!["-d".into(), distro, "--cd".into(), dir])
}

/// Una línea de órdenes de Windows con cada argumento entre comillas si le hacen falta.
pub fn command_line(exe: &str, args: &[String]) -> String {
    std::iter::once(exe).chain(args.iter().map(|a| a.as_str())).map(quote_arg).collect::<Vec<_>>().join(" ")
}

/// ¿Espera órdenes el intérprete `pid` de `distro`? (TER-09): el grupo de procesos en primer
/// plano de su terminal es el suyo. Se lee en `/proc` por la red interna de WSL: desde un hilo.
pub fn wsl_waits(distro: &str, pid: u32) -> bool {
    std::fs::read(format!(r"\\wsl.localhost\{distro}\proc\{pid}\stat")).is_ok_and(|b| in_front(&String::from_utf8_lossy(&b)))
}

/// De `333 (bash) S 332 333 333 34816 333 …`: estado, padre, grupo, sesión, terminal y grupo
/// en primer plano. El nombre puede llevar espacios y paréntesis.
fn in_front(stat: &str) -> bool {
    let f: Vec<&str> = stat.rsplit_once(')').map(|(_, r)| r.split_whitespace().take(6).collect()).unwrap_or_default();
    matches!(f[..], [_, _, group, _, _, front] if group == front)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(s: &str) -> Option<(String, String)> {
        wsl_split(Path::new(s))
    }

    #[test]
    fn carpetas_de_linux() {
        let is = |s, d: &str, p: &str| assert_eq!(split(s), Some((d.to_string(), p.to_string())), "{s}");
        is(r"\\wsl.localhost\Ubuntu\home\u", "Ubuntu", "/home/u");
        is(r"\\wsl$\Ubuntu-24.04\home\u\a b\", "Ubuntu-24.04", "/home/u/a b");
        is(r"\\WSL.LOCALHOST\Debian", "Debian", "/");
        is(r"\\wsl.localhost\Debian\", "Debian", "/");
        is(r"\\?\UNC\wsl.localhost\Ubuntu\srv", "Ubuntu", "/srv");
        is(r"//wsl.localhost/Ubuntu/srv", "Ubuntu", "/srv");
        // «a:b» y «¿"?» no valen en Windows.
        is("\\\\wsl.localhost\\Ubuntu\\x\\a\u{F03A}b\\\u{F022}\u{F03F}", "Ubuntu", "/x/a:b/\"?");
        for s in [r"C:\Users", r"\\servidor\recurso", r"\\wsl.localhost", r"\\wsl.localhost\", r"\\wsl.local\Ubuntu", r"\wsl$\Ubuntu", "", r"\\?\C:\x"] {
            assert_eq!(split(s), None, "{s}");
        }
    }

    #[test]
    fn de_ida_y_de_vuelta() {
        let p = |s: &str| wsl_path(Path::new(s), "Ubuntu", "/mnt/");
        assert_eq!(p(r"C:\Users\x y").unwrap(), "/mnt/c/Users/x y");
        assert_eq!(p(r"D:\").unwrap(), "/mnt/d");
        assert_eq!(p(r"\\?\D:\a").unwrap(), "/mnt/d/a");
        assert_eq!(p(r"\\wsl$\ubuntu\home\u").unwrap(), "/home/u");
        assert_eq!(p(r"\\wsl.localhost\Debian\home\u"), None, "otra distribución");
        assert_eq!(p(r"\\servidor\recurso"), None);
        assert_eq!(wsl_path(Path::new(r"C:\a"), "Ubuntu", "/").unwrap(), "/c/a");

        let w = |s: &str| wsl_unpath(s, "Ubuntu", "/mnt/").to_string_lossy().into_owned();
        assert_eq!(w("/home/u/a b"), r"\\wsl.localhost\Ubuntu\home\u\a b");
        assert_eq!(w("/mnt/c/Users"), r"C:\Users");
        assert_eq!(w("/mnt/c"), r"C:\");
        assert_eq!(w("/mnt/datos/x"), r"\\wsl.localhost\Ubuntu\mnt\datos\x");
        for s in ["/", "/x/a:b/\"?", "/con\\barra"] {
            assert_eq!(p(&w(s)).unwrap(), s);
        }
    }

    #[test]
    fn argumentos() {
        let args = |s: &str| wsl_args(Path::new(s)).unwrap();
        assert_eq!(args(r"\\wsl$\Ubuntu\home\a b\"), ["-d", "Ubuntu", "--cd", r"\\wsl.localhost\Ubuntu\home\a b"]);
        assert_eq!(args(r"\\wsl.localhost\Ubuntu\"), ["-d", "Ubuntu", "--cd", r"\\wsl.localhost\Ubuntu"]);
        assert_eq!(args("\\\\wsl.localhost\\Ubuntu\\x\u{F022}y"), ["-d", "Ubuntu", "--cd", "\\\\wsl.localhost\\Ubuntu\\x\u{F022}y"]);
        assert!(wsl_args(Path::new(r"C:\x")).is_none());
        assert_eq!(command_line("wsl.exe", &args(r"\\wsl$\Ubuntu\home\a b")), r#"wsl.exe -d Ubuntu --cd "\\wsl.localhost\Ubuntu\home\a b""#);
    }

    #[test]
    fn en_primer_plano() {
        assert!(in_front("333 (bash) S 332 333 333 34816 333 4194560 212 0"));
        assert!(in_front("7 (un (raro) nombre) S 1 7 7 34816 7 0"));
        assert!(!in_front("333 (bash) S 332 333 333 34816 401 4194560 212 0"), "hay otro programa en marcha");
        assert!(!in_front("") && !in_front("333 (bash") && !in_front("333 (bash) S 1 333"));
    }
}
