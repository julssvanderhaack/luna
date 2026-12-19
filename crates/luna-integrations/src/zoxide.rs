//! zoxide, que recuerda las carpetas más visitadas (JMP-02, JMP-06). Si no está instalado,
//! Luna se queda con los marcadores.

use crate::exec;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

fn exe() -> Option<&'static Path> {
    static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
    EXE.get_or_init(|| exec::find_program("zoxide", &[], |_| false)).as_deref()
}

pub fn available() -> bool {
    exe().is_some()
}

/// Una línea de `zoxide query --list --score`: «  44.0 C:\ruta».
fn parse(line: &str) -> Option<(PathBuf, f64)> {
    let (score, path) = line.trim().split_once(' ')?;
    let path = path.trim();
    (!path.is_empty()).then_some((PathBuf::from(path), score.parse().ok()?))
}

/// Las carpetas que conoce, con su puntuación; solo las que existen. Como mucho tarda 1,5 s.
pub fn query() -> Vec<(PathBuf, f64)> {
    let Some(exe) = exe() else { return Vec::new() };
    let mut cmd = exec::command(exe, false);
    cmd.args(["query", "--list", "--score"]);
    let Ok(out) = exec::capture(cmd, None, Some(Duration::from_millis(1500)), None) else { return Vec::new() };
    out.stdout_text().lines().filter_map(parse).filter(|(p, _)| p.is_dir()).collect()
}

/// Apunta una visita, sin esperar a que acabe.
pub fn add(dir: &Path) {
    let Some(exe) = exe() else { return };
    let mut cmd = exec::command(exe, true);
    cmd.args(["add", "--"]).arg(dir);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let _ = cmd.spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jmp_02_lineas() {
        assert_eq!(parse(r"  44.0 C:\Users\ana\mis cosas"), Some((PathBuf::from(r"C:\Users\ana\mis cosas"), 44.0)));
        assert_eq!(parse("0.5 /home/ana"), Some((PathBuf::from("/home/ana"), 0.5)));
        for bad in ["", "   ", "44.0", "44.0  ", r"mucho C:\x"] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }
}
