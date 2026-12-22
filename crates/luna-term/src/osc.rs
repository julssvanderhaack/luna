//! Detector de secuencias OSC de integración con el shell en la salida del pty: OSC 7 y
//! OSC 9;9 (carpeta actual), OSC 133 (indicador / orden en marcha) y la presentación de las
//! sesiones de WSL. El emulador las ignora; aquí se leen a la vez sin modificar los bytes.

use std::path::PathBuf;

use crate::wsl::{Linux, parse_hello};

/// Lo que se detecta.
#[derive(Debug, PartialEq, Eq)]
pub enum OscEvent {
    /// Carpeta actual del shell.
    Cwd(PathBuf),
    /// Se pintó el indicador: el shell espera órdenes (OSC 133;A).
    Prompt,
    /// El intérprete de una sesión de WSL se presenta.
    Linux(Linux),
    /// Empieza a ejecutarse una orden (OSC 133;C).
    CommandStart,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Ground,
    Esc,
    Osc,
    OscEsc,
}

/// Máquina de estados que sobrevive a los cortes entre lecturas.
pub struct OscScanner {
    state: State,
    buf: Vec<u8>,
}

const MAX_OSC: usize = 8192;

impl Default for OscScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl OscScanner {
    pub fn new() -> Self {
        OscScanner { state: State::Ground, buf: Vec::new() }
    }

    /// Procesa un trozo de salida y llama a `out` con cada evento reconocido.
    pub fn feed(&mut self, data: &[u8], mut out: impl FnMut(OscEvent)) {
        for &b in data {
            match self.state {
                State::Ground => {
                    if b == 0x1b {
                        self.state = State::Esc;
                    }
                }
                State::Esc => {
                    if b == b']' {
                        self.state = State::Osc;
                        self.buf.clear();
                    } else if b != 0x1b {
                        self.state = State::Ground;
                    }
                }
                State::Osc => match b {
                    0x07 => {
                        self.finish(&mut out);
                        self.state = State::Ground;
                    }
                    0x1b => self.state = State::OscEsc,
                    // Otros controles C0 abortan la secuencia (como xterm).
                    0x18 | 0x1a => self.state = State::Ground,
                    _ => {
                        if self.buf.len() < MAX_OSC {
                            self.buf.push(b);
                        } else {
                            self.state = State::Ground;
                        }
                    }
                },
                State::OscEsc => {
                    if b == b'\\' {
                        self.finish(&mut out);
                        self.state = State::Ground;
                    } else if b == b']' {
                        // ESC ] dentro: empieza otra.
                        self.state = State::Osc;
                        self.buf.clear();
                    } else {
                        self.state = State::Ground;
                    }
                }
            }
        }
    }

    fn finish(&mut self, out: &mut impl FnMut(OscEvent)) {
        let s = String::from_utf8_lossy(&self.buf).into_owned();
        if let Some(ev) = parse_osc(&s) {
            out(ev);
        }
    }
}

/// Interpreta el contenido de una OSC (sin `ESC ]` ni terminador).
pub fn parse_osc(s: &str) -> Option<OscEvent> {
    if let Some(rest) = s.strip_prefix("133;") {
        return match rest.chars().next() {
            Some('A') => Some(OscEvent::Prompt),
            Some('C') => Some(OscEvent::CommandStart),
            _ => None,
        };
    }
    if let Some(rest) = s.strip_prefix("7733;") {
        return parse_hello(rest).map(OscEvent::Linux);
    }
    if let Some(rest) = s.strip_prefix("9;9;") {
        let p = rest.trim();
        let p = p.strip_prefix('"').and_then(|p| p.strip_suffix('"')).unwrap_or(p);
        if p.is_empty() {
            return None;
        }
        return Some(OscEvent::Cwd(PathBuf::from(p)));
    }
    if let Some(rest) = s.strip_prefix("7;") {
        // file://host/ruta, con %XX.
        let rest = rest.strip_prefix("file://")?;
        let (host, path) = rest.split_at(rest.find('/')?);
        // Dentro de un `ssh`, el intérprete de allí también lo dice: esa carpeta no es de aquí.
        if !is_here(host) {
            return None;
        }
        let path = percent_decode(path);
        // /C:/x → C:/x en Windows.
        let b = path.as_bytes();
        let path = if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':'
        {
            path[1..].replace('/', "\\")
        } else {
            path
        };
        return Some(OscEvent::Cwd(PathBuf::from(path)));
    }
    None
}

/// ¿Es este equipo? En Windows no se sabe cómo se llama a sí mismo cada intérprete: vale todo.
fn is_here(host: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        let name = NAME.get_or_init(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok().map(|n| n.trim().to_string()));
        host.is_empty() || host.eq_ignore_ascii_case("localhost") || name.as_ref().is_none_or(|n| n.eq_ignore_ascii_case(host))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = host;
        true
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(chunks: &[&[u8]]) -> Vec<OscEvent> {
        let mut s = OscScanner::new();
        let mut v = Vec::new();
        for c in chunks {
            s.feed(c, |e| v.push(e));
        }
        v
    }

    #[test]
    fn carpeta_9_9() {
        let v = scan(&[b"hola\x1b]9;9;\"C:\\Users\\x y\"\x1b\\PS C:\\> "]);
        assert_eq!(v, vec![OscEvent::Cwd(PathBuf::from(r"C:\Users\x y"))]);
        let v = scan(&[b"\x1b]9;9;C:\\a\x07"]);
        assert_eq!(v, vec![OscEvent::Cwd(PathBuf::from(r"C:\a"))]);
    }

    #[test]
    fn cortes_entre_lecturas() {
        let v = scan(&[b"\x1b", b"]13", b"3;A\x1b", b"\\\x1b]9;9;C:\\b", b"\x07"]);
        assert_eq!(v, vec![OscEvent::Prompt, OscEvent::Cwd(PathBuf::from(r"C:\b"))]);
    }

    #[test]
    fn osc7() {
        // Lo que dice el intérprete de otro equipo, al que se ha entrado con `ssh`, no cuenta.
        #[cfg(target_os = "linux")]
        assert!(scan(&[b"\x1b]7;file://otro-equipo.invalid/home/u\x07"]).is_empty());
        let v = scan(&[b"\x1b]7;file:///home/u/a%20b\x07"]);
        assert_eq!(v, vec![OscEvent::Cwd(PathBuf::from("/home/u/a b"))]);
        let v = scan(&[b"\x1b]7;file://localhost/C:/Users/x\x1b\\"]);
        assert_eq!(v, vec![OscEvent::Cwd(PathBuf::from(r"C:\Users\x"))]);
    }

    #[test]
    fn ignorados() {
        assert!(scan(&[b"\x1b]0;titulo\x07\x1b[31mrojo\x1b]133;D;0\x07"]).is_empty());
        assert_eq!(scan(&[b"\x1b]133;C\x07"]), vec![OscEvent::CommandStart]);
    }

    #[test]
    fn se_presenta() {
        let v = scan(&[b"\x1b]7733;333;Ubu", b"ntu;/mnt/c/\x1b\\$ "]);
        assert_eq!(v, vec![OscEvent::Linux(parse_hello("333;Ubuntu;/mnt/c/").unwrap())]);
    }
}
