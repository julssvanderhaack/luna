//! Acciones propias (ACT-01…08): scripts de `%APPDATA%\Luna\acciones` (.ps1, .cmd, .bat, .exe, .py).
//!
//! En Windows no hay bit de ejecución: cuenta la extensión. El ejemplo se llama
//! `ejemplo.ps1.ejemplo` y por eso no sale en el menú. La cabecera admite comentarios `#`,
//! `::` y `REM` (ACT-03).

use luna_core::i18n::{tr, trf};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Extensiones que se ejecutan.
pub const EXTENSIONS: &[&str] = &["ps1", "cmd", "bat", "exe", "py"];

/// Nombre del ejemplo que se crea con la carpeta (ACT-02).
pub const EXAMPLE: &str = "ejemplo.ps1.ejemplo";

/// Cómo se lanza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    PowerShell,
    Batch,
    Exe,
    Python,
}

impl Kind {
    pub fn of(path: &Path) -> Option<Kind> {
        let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
        Some(match ext.as_str() {
            "ps1" => Kind::PowerShell,
            "cmd" | "bat" => Kind::Batch,
            "exe" => Kind::Exe,
            "py" => Kind::Python,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone)]
pub struct UserAction {
    /// Nombre para el menú.
    pub name: String,
    pub path: PathBuf,
    /// Tipos de la cabecera, en minúsculas (vacío = cualquier archivo, sin carpetas).
    pub types: Vec<String>,
    /// Abrir en una ventana de consola visible (ACT-07).
    pub terminal: bool,
}

impl UserAction {
    /// ¿Sale en el menú para esta selección? `background`: menú del fondo de la carpeta.
    ///
    /// En el fondo, la selección puede venir vacía (o con la carpeta del panel): la acción
    /// sale si admite carpetas.
    pub fn applies(&self, selection: &[PathBuf], background: bool) -> bool {
        if background && selection.is_empty() {
            return matches(&self.types, [(luna_core::mime::DIRECTORY, true)]);
        }
        let kinds: Vec<(&str, bool)> = selection
            .iter()
            .map(|p| {
                if std::fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false) {
                    (luna_core::mime::DIRECTORY, true)
                } else {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    (luna_core::mime::from_name(&name), false)
                }
            })
            .collect();
        matches(&self.types, kinds)
    }

    /// Igual que `applies`, con las entradas ya leídas (sin tocar el disco).
    pub fn applies_entries<'a>(&self, entries: impl IntoIterator<Item = &'a luna_core::Entry>) -> bool {
        matches(&self.types, entries.into_iter().map(|e| (e.mime, e.is_dir)))
    }

    /// Lanza la acción sin esperar (con la selección y la carpeta actual).
    pub fn run(&self, selection: &[PathBuf], cwd: &Path) -> Result<(), String> {
        self.run_reporting(selection, cwd, |_| {})
    }

    /// Como `run`, y si el programa acaba mal llama a `report` con el mensaje (ACT-08):
    /// ««%1» falló: %2» con la última línea de la salida de error o «código N».
    /// `report` se llama desde otro hilo. Las acciones con terminal no se vigilan.
    pub fn run_reporting(&self, selection: &[PathBuf], cwd: &Path, report: impl FnOnce(String) + Send + 'static) -> Result<(), String> {
        let cwd = working_dir(selection, cwd);
        let fail = || trf("No se pudo ejecutar «%1»", &[&self.name]);
        let mut child = None;
        for mut cmd in self.commands(selection) {
            cmd.current_dir(&cwd).stdin(Stdio::null());
            if !self.terminal {
                cmd.stdout(Stdio::null()).stderr(Stdio::piped());
            }
            match cmd.spawn() {
                Ok(c) => {
                    child = Some(c);
                    break;
                }
                // `py` puede no estar: se prueba `python`.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => return Err(fail()),
            }
        }
        let mut child = child.ok_or_else(fail)?;
        if self.terminal {
            return Ok(());
        }
        let name = self.name.clone();
        std::thread::Builder::new()
            .name("accion".into())
            .spawn(move || {
                let mut err = Vec::new();
                if let Some(mut s) = child.stderr.take() {
                    let _ = std::io::Read::read_to_end(&mut s, &mut err);
                }
                let Ok(status) = child.wait() else { return };
                if status.success() {
                    return;
                }
                let text = String::from_utf8_lossy(&err);
                let last = text.lines().map(str::trim).rfind(|l| !l.is_empty()).map(str::to_string);
                let why = last.unwrap_or_else(|| trf("código %1", &[&status.code().unwrap_or(-1).to_string()]));
                report(trf("«%1» falló: %2", &[&name, &why]));
            })
            .map_err(|_| fail())?;
        Ok(())
    }

    /// Órdenes posibles, en orden de preferencia.
    fn commands(&self, selection: &[PathBuf]) -> Vec<Command> {
        let new = |program: &str| -> Command {
            if self.terminal {
                // Un programa de consola lanzado desde Luna abre su propia ventana (el
                // terminal predeterminado de Windows).
                Command::new(program)
            } else {
                luna_platform::hidden_command(program)
            }
        };
        let script = self.path.as_os_str();
        match Kind::of(&self.path) {
            Some(Kind::PowerShell) => {
                let mut c = new("powershell.exe");
                c.args(["-NoProfile", "-ExecutionPolicy", "Bypass"]);
                if self.terminal {
                    c.arg("-NoExit");
                }
                c.arg("-File").arg(script).args(selection);
                vec![c]
            }
            Some(Kind::Python) => ["py", "python"]
                .iter()
                .map(|p| {
                    let mut c = new(p);
                    c.arg(script).args(selection);
                    c
                })
                .collect(),
            // .cmd/.bat: la biblioteca estándar los lanza con `cmd.exe /c` y escapa los
            // argumentos para cmd (nombres con `&`, `%`…).
            _ => {
                let mut c = new(&self.path.to_string_lossy());
                c.args(selection);
                vec![c]
            }
        }
    }
}

/// Carpeta de trabajo: la actual o, si no vale (lugares virtuales), la del primer seleccionado (ACT-06).
fn working_dir(selection: &[PathBuf], cwd: &Path) -> PathBuf {
    if !cwd.as_os_str().is_empty() && cwd.is_dir() {
        return cwd.to_path_buf();
    }
    selection.first().and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_else(|| cwd.to_path_buf())
}

/// ¿Encaja `mime` con el comodín `pat`? `*` no cruza `/`; `?` es un carácter.
fn wildcard(pat: &str, mime: &str) -> bool {
    fn go(p: &[char], s: &[char]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some('*') => (0..=s.len()).take_while(|&i| i == 0 || s[i - 1] != '/').any(|i| go(&p[1..], &s[i..])),
            Some('?') => !s.is_empty() && s[0] != '/' && go(&p[1..], &s[1..]),
            Some(c) => s.first() == Some(c) && go(&p[1..], &s[1..]),
        }
    }
    let p: Vec<char> = pat.to_lowercase().chars().collect();
    let s: Vec<char> = mime.to_lowercase().chars().collect();
    go(&p, &s)
}

/// ACT-04: todos los elementos tienen que encajar con algún tipo. Sin tipos: archivos.
/// `carpeta`, `carpetas`, `folder`, `inode/directory` = carpetas; `*` = todo.
pub fn matches<'a>(types: &[String], kinds: impl IntoIterator<Item = (&'a str, bool)>) -> bool {
    let mut any = false;
    for (mime, dir) in kinds {
        any = true;
        let ok = if types.is_empty() {
            !dir
        } else {
            types.iter().any(|t| match t.as_str() {
                "carpeta" | "carpetas" | "folder" | "inode/directory" => dir,
                "*" => true,
                t => !dir && wildcard(t, mime),
            })
        };
        if !ok {
            return false;
        }
    }
    any
}

fn header_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"^\s*(?:#|::|@?(?i:rem)\s)\s*(\w+)\s*:\s*(.*?)\s*$").expect("expresión válida"))
}

/// Texto de los primeros bytes: UTF-8 (con o sin BOM) o UTF-16 con BOM (PowerShell antiguo).
fn decode(head: &[u8]) -> String {
    if let Some(rest) = head.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = head.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(head.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(head)).into_owned()
}

/// Lee la cabecera (ACT-03): primeras 30 líneas de los primeros 4096 bytes.
pub fn parse(path: &Path, head: &[u8]) -> UserAction {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut a = UserAction { name: stem, path: path.to_path_buf(), types: Vec::new(), terminal: false };
    let head = &head[..head.len().min(4096)];
    for line in decode(head).lines().take(30) {
        let Some(m) = header_re().captures(line) else { continue };
        let (key, value) = (m[1].to_lowercase(), m[2].to_string());
        match key.as_str() {
            "nombre" | "name" if !value.is_empty() => a.name = value,
            "tipos" | "types" => {
                a.types.extend(value.split(|c: char| c == ';' || c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()).map(str::to_lowercase))
            }
            "terminal" => a.terminal = ["sí", "si", "yes", "true", "1"].contains(&value.to_lowercase().as_str()),
            _ => {}
        }
    }
    a
}

/// Carpeta de las acciones (`<config>\acciones`).
pub fn dir(config_dir: &Path) -> PathBuf {
    config_dir.join("acciones")
}

/// Crea la carpeta con el ejemplo si no existe (ACT-02) y la devuelve
/// (para «Abrir la carpeta de acciones»).
pub fn ensure_dir(config_dir: &Path) -> PathBuf {
    let d = dir(config_dir);
    if !d.exists() && std::fs::create_dir_all(&d).is_ok() {
        let _ = std::fs::write(d.join(EXAMPLE), example_text());
    }
    d
}

fn example_text() -> String {
    // Con BOM para que PowerShell 5 lea bien las tildes.
    let body = tr("# Nombre: Convertir a MP3\r\n\
         # Tipos: audio/*; video/*\r\n\
         # Terminal: sí\r\n\
         #\r\n\
         # Las acciones de Luna son programas de esta carpeta (.ps1, .cmd, .bat, .exe o .py).\r\n\
         # Reciben los archivos seleccionados como argumentos y se ejecutan en la carpeta actual.\r\n\
         # En los .cmd y .bat la cabecera va con «::» o «REM» en lugar de «#».\r\n\
         # Quita «.ejemplo» del nombre de este archivo para que salga en el menú.\r\n\
         foreach ($f in $args) {\r\n\
         \x20 ffmpeg -n -i \"$f\" -q:a 2 ([IO.Path]::ChangeExtension($f, '.mp3'))\r\n\
         }\r\n");
    format!("\u{feff}{body}")
}

/// Lee las acciones disponibles, ordenadas por nombre (ACT-01). Sin caché: se llama cada
/// vez que se abre el menú.
pub fn load(config_dir: &Path) -> Vec<UserAction> {
    let d = ensure_dir(config_dir);
    let Ok(rd) = std::fs::read_dir(&d) else { return Vec::new() };
    let mut out: Vec<UserAction> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| !t.is_dir()).unwrap_or(false))
        .map(|e| e.path())
        .filter(|p| Kind::of(p).is_some())
        .map(|p| {
            if Kind::of(&p) == Some(Kind::Exe) {
                return parse(&p, b"");
            }
            let mut head = Vec::with_capacity(4096);
            if let Ok(f) = std::fs::File::open(&p) {
                let _ = std::io::Read::read_to_end(&mut std::io::Read::take(f, 4096), &mut head);
            }
            parse(&p, &head)
        })
        .collect();
    let spanish = luna_core::i18n::is_spanish();
    out.sort_by_cached_key(|a| luna_core::collate::sort_key(&a.name, spanish));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn act_03_cabecera() {
        let a = parse(Path::new(r"c:\x\conv.mp3.ps1"), "#Nombre:  Convertir a MP3 \n# Tipos: audio/*; video/*, Carpeta\n# Terminal: Sí\n".as_bytes());
        assert_eq!(a.name, "Convertir a MP3");
        assert_eq!(a.types, vec!["audio/*", "video/*", "carpeta"]);
        assert!(a.terminal);
        // Sin nombre: el del archivo sin su última extensión.
        let a = parse(Path::new(r"c:\x\limpiar.cmd"), b"@echo off\r\nREM Types: text/plain\r\n:: Terminal: no\r\n");
        assert_eq!(a.name, "limpiar");
        assert_eq!(a.types, vec!["text/plain"]);
        assert!(!a.terminal);
        let a = parse(Path::new(r"c:\x\b.bat"), b"@rem name: Hola\r\n");
        assert_eq!(a.name, "Hola");
        // Más allá de la línea 30 no se mira.
        let mut s = "x\n".repeat(30);
        s.push_str("# Nombre: Tarde\n");
        assert_eq!(parse(Path::new("t.py"), s.as_bytes()).name, "t");
        // UTF-16 con BOM.
        let mut b = vec![0xFF, 0xFE];
        for u in "# Nombre: Año\n".encode_utf16() {
            b.extend(u.to_le_bytes());
        }
        assert_eq!(parse(Path::new("u.ps1"), &b).name, "Año");
    }

    #[test]
    fn act_04_tipos() {
        let t = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let file = |m: &'static str| (m, false);
        let dir = ("inode/directory", true);
        // Sin tipos: archivos, no carpetas.
        assert!(matches(&[], [file("text/plain")]));
        assert!(!matches(&[], [file("text/plain"), dir]));
        assert!(!matches(&[], []));
        assert!(matches(&t(&["audio/*"]), [file("audio/mpeg"), file("audio/flac")]));
        assert!(!matches(&t(&["audio/*"]), [file("audio/mpeg"), file("video/mp4")]));
        assert!(matches(&t(&["audio/*", "video/*"]), [file("audio/mpeg"), file("video/mp4")]));
        // `*` no cruza `/`.
        assert!(!matches(&t(&["*mpeg"]), [file("audio/mpeg")]));
        assert!(matches(&t(&["*/*"]), [file("audio/mpeg")]));
        assert!(!matches(&t(&["*/*"]), [dir]));
        assert!(matches(&t(&["*"]), [dir, file("x/y")]));
        assert!(matches(&t(&["folder"]), [dir]));
        assert!(!matches(&t(&["folder"]), [file("text/plain")]));
        assert!(matches(&t(&["image/jp?g"]), [file("image/jpeg")]));
    }

    #[test]
    fn act_01_02_cargar() {
        luna_core::i18n::init("es");
        let cfg = tempfile::tempdir().unwrap();
        // La primera vez crea la carpeta con el ejemplo, que no sale.
        assert!(load(cfg.path()).is_empty());
        let d = dir(cfg.path());
        assert!(d.join(EXAMPLE).is_file());
        std::fs::write(d.join("zeta.ps1"), "# Nombre: Bravo\n").unwrap();
        std::fs::write(d.join("alfa.cmd"), ":: Nombre: Alfa\r\n").unwrap();
        std::fs::write(d.join("nota.txt"), "# Nombre: No\n").unwrap();
        std::fs::write(d.join("prog.exe"), b"MZ").unwrap();
        std::fs::create_dir(d.join("sub.ps1")).unwrap();
        let names: Vec<String> = load(cfg.path()).into_iter().map(|a| a.name).collect();
        assert_eq!(names, vec!["Alfa", "Bravo", "prog"]);
    }

    #[test]
    fn act_04_applies_en_disco() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("canción.mp3");
        std::fs::write(&f, "x").unwrap();
        let a = UserAction { name: "a".into(), path: "a.ps1".into(), types: vec!["audio/*".into()], terminal: false };
        assert!(a.applies(std::slice::from_ref(&f), false));
        assert!(!a.applies(&[d.path().to_path_buf()], false));
        assert!(!a.applies(&[], true));
        let b = UserAction { types: vec!["carpeta".into()], ..a.clone() };
        assert!(b.applies(&[], true));
        assert!(b.applies(&[d.path().to_path_buf()], true));
    }

    #[test]
    #[cfg(windows)]
    fn act_06_08_ejecutar_y_fallo() {
        luna_core::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let script = d.path().join("prueba.cmd");
        // Escribe sus argumentos en un archivo de la carpeta de trabajo y falla con un mensaje.
        std::fs::write(&script, "@echo off\r\necho %1> salida.txt\r\necho algo fue mal 1>&2\r\nexit /b 3\r\n").unwrap();
        let arg = d.path().join("a & b.txt");
        std::fs::write(&arg, "").unwrap();
        let a = parse(&script, b"");
        let (tx, rx) = crossbeam_channel::bounded(1);
        a.run_reporting(std::slice::from_ref(&arg), d.path(), move |m| {
            let _ = tx.send(m);
        })
        .unwrap();
        let msg = rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
        assert_eq!(msg, "«prueba» falló: algo fue mal");
        assert!(std::fs::read_to_string(d.path().join("salida.txt")).unwrap().trim().ends_with("a & b.txt\""));
        // No arranca.
        let bad = UserAction { name: "nada".into(), path: d.path().join("no-existe.exe"), types: vec![], terminal: false };
        assert_eq!(bad.run(&[], d.path()).unwrap_err(), "No se pudo ejecutar «nada»");
    }
}
