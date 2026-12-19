//! Las sesiones de WSL (WIN32-28/29). Desde Windows no se ve qué hace un intérprete de Linux
//! (`wsl.exe` siempre tiene procesos hijos): por eso al arrancar dice quién es y, antes de
//! escribirle nada por su cuenta, Luna mira en `/proc` si espera órdenes.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use alacritty_terminal::grid::Scroll;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Term, TermMode};

use crate::pty::{Listener, Shared};

/// Lo que ejecuta `wsl.exe`: se presenta (una OSC que el emulador no pinta) y se convierte en
/// el intérprete del usuario, que conserva su número de proceso.
const HELLO: &str = r#"printf '\033]7733;%s;%s;%s\033\\' "$$" "$WSL_DISTRO_NAME" "$(wslpath -u 'C:\' 2>/dev/null)"; [ -x "$SHELL" ] || SHELL=/bin/sh; exec "$SHELL" -l"#;

/// Lo que se le añade a `wsl.exe` para que se presente.
pub fn hello_args() -> Vec<String> {
    ["--exec", "/bin/sh", "-c", HELLO].map(String::from).to_vec()
}

/// Con qué se presenta el intérprete de Linux.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linux {
    pub pid: u32,
    pub distro: String,
    /// Dónde están los discos de Windows: `/mnt/`, si no se ha cambiado en `wsl.conf`.
    pub drives: String,
}

/// `7733;333;Ubuntu;/mnt/c/`, ya sin su número.
pub fn parse_hello(s: &str) -> Option<Linux> {
    let mut f = s.splitn(3, ';');
    let pid = f.next()?.parse().ok()?;
    let distro = f.next().filter(|d| !d.is_empty())?.to_string();
    let drives = f.next().and_then(|d| d.strip_suffix("c/")).filter(|d| d.starts_with('/')).unwrap_or("/mnt/").to_string();
    Some(Linux { pid, distro, drives })
}

/// Lo que espera a que el intérprete atienda: la última carpeta a la que seguir y los nombres
/// que se han pulsado.
#[derive(Default)]
pub struct Waiting {
    pub dir: Option<PathBuf>,
    pub text: Vec<u8>,
    /// Dónde está, por lo último que se le pidió o ha dicho.
    pub at: Option<PathBuf>,
    asking: bool,
}

impl Shared {
    /// Escribe lo pendiente si el intérprete de Linux espera órdenes (TER-09, TER-11); si está
    /// ocupado, se olvida. Preguntarlo pasa por la red interna de WSL: va en un hilo.
    pub fn ask_linux(self: &Arc<Shared>, term: &Arc<FairMutex<Term<Listener>>>) {
        let (Some(linux), Some(since)) = (self.linux.get().cloned(), self.greeted.get().copied()) else { return };
        {
            let mut w = self.waiting.lock().unwrap();
            if w.asking || (w.dir.is_none() && w.text.is_empty()) {
                return;
            }
            w.asking = true;
        }
        let (me, term) = (self.clone(), term.clone());
        std::thread::spawn(move || {
            // Recién abierto, o con un `cd` a medias: un momento, a que pinte su indicador, que
            // se nota en que un editor de líneas pide el pegado entre corchetes. A los
            // intérpretes que no lo tienen solo se les espera al arrancar.
            const PATIENCE: Duration = Duration::from_secs(2);
            let start = Instant::now();
            while start.elapsed() < PATIENCE {
                let edits = term.lock().mode().contains(TermMode::BRACKETED_PASTE);
                if edits {
                    me.edits.store(true, Ordering::SeqCst);
                }
                if edits || (!me.edits.load(Ordering::SeqCst) && since.elapsed() > PATIENCE) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let free = luna_platform::wsl_waits(&linux.distro, linux.pid);
            let mut w = me.waiting.lock().unwrap();
            w.asking = false;
            let (dir, text) = (w.dir.take(), std::mem::take(&mut w.text));
            if !free {
                return;
            }
            let dir = dir.filter(|d| w.at.as_ref() != Some(d));
            if let Some((dir, path)) = dir.and_then(|d| luna_platform::wsl_path(&d, &linux.distro, &linux.drives).map(|p| (d, p))) {
                me.write(crate::shell::cd_posix(&path).into_bytes());
                *me.cwd.lock().unwrap() = Some(dir.clone());
                w.at = Some(dir);
            }
            drop(w);
            me.write(text);
            term.lock().scroll_display(Scroll::Bottom);
            me.repaint();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentaciones() {
        let l = parse_hello("333;Ubuntu;/mnt/c/").unwrap();
        assert_eq!((l.pid, l.distro.as_str(), l.drives.as_str()), (333, "Ubuntu", "/mnt/"));
        assert_eq!(parse_hello("7;Debian;/c/").unwrap().drives, "/");
        assert_eq!(parse_hello("7;Debian;/win dows/c/").unwrap().drives, "/win dows/");
        assert_eq!(parse_hello("7;Debian;").unwrap().drives, "/mnt/");
        assert_eq!(parse_hello("7;Debian").unwrap().drives, "/mnt/");
        for s in ["", "x;Ubuntu;/mnt/c/", "7;;/mnt/c/", "7"] {
            assert!(parse_hello(s).is_none(), "{s}");
        }
    }
}
