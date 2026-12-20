//! Elección del shell, línea de órdenes e integración, y órdenes `cd` con las comillas de
//! cada shell (WIN32-28, TER-09, TER-10). Funciones puras, probadas aparte.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::wsl::hello_args;

/// Familia del shell, para saber cómo escribir `cd` y comillas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellKind {
    /// PowerShell 7 (`pwsh`) o Windows PowerShell (`powershell`).
    PowerShell,
    /// `cmd.exe`.
    Cmd,
    /// La sesión de una distribución de WSL: rutas de Linux.
    Wsl,
    /// Otro shell POSIX de Windows (el bash de Git…): rutas `C:/…`.
    Posix,
    /// Desconocido: no se le escribe `cd`.
    Other,
}

/// Busca `exe` en las carpetas de `path_var` (la variable PATH).
pub fn find_in_path(exe: &str, path_var: Option<&OsStr>) -> Option<PathBuf> {
    let path_var = path_var?;
    std::env::split_paths(path_var)
        .map(|dir| dir.join(exe))
        .find(|p| p.is_file())
}

/// Shell por defecto: `pwsh.exe` si está en el PATH (ruta completa entre comillas), si no
/// `powershell.exe`.
#[cfg(windows)]
pub fn default_shell(path_var: Option<&OsStr>) -> String {
    match find_in_path("pwsh.exe", path_var) {
        Some(p) => format!("\"{}\"", p.display()),
        None => "powershell.exe".to_string(),
    }
}

#[cfg(not(windows))]
pub fn default_shell(_path_var: Option<&OsStr>) -> String {
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".to_string());
    if shell.contains(char::is_whitespace) { format!("\"{shell}\"") } else { shell }
}

/// Separa el programa (primer elemento, con o sin comillas) del resto de la línea.
pub fn split_program(cmdline: &str) -> (String, String) {
    let s = cmdline.trim();
    if let Some(rest) = s.strip_prefix('"') {
        match rest.find('"') {
            Some(end) => (rest[..end].to_string(), rest[end + 1..].trim().to_string()),
            None => (rest.to_string(), String::new()),
        }
    } else {
        match s.find(char::is_whitespace) {
            Some(i) => (s[..i].to_string(), s[i..].trim().to_string()),
            None => (s.to_string(), String::new()),
        }
    }
}

/// El nombre del programa, sin carpeta, extensión ni mayúsculas.
pub fn stem(program: &str) -> String {
    Path::new(program).file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// Familia del shell según el nombre del programa.
pub fn shell_kind(cmdline: &str) -> ShellKind {
    let (program, _) = split_program(cmdline);
    match stem(&program).as_str() {
        "pwsh" | "powershell" | "pwsh-preview" => ShellKind::PowerShell,
        "cmd" => ShellKind::Cmd,
        "wsl" | "debian" => ShellKind::Wsl,
        s if s.starts_with("ubuntu") => ShellKind::Wsl,
        "bash" if opens_wsl(&program) => ShellKind::Wsl,
        "bash" | "sh" | "zsh" | "fish" | "dash" | "ksh" => ShellKind::Posix,
        _ => ShellKind::Other,
    }
}

/// El `bash.exe` de la carpeta de Windows abre WSL; los demás (el de Git…), no. Sin ruta,
/// Windows encuentra antes el suyo, si está.
fn opens_wsl(bash: &str) -> bool {
    let p = bash.replace('/', "\\").to_ascii_lowercase();
    p.ends_with(r"\system32\bash.exe") || (!p.contains('\\') && Path::new(&luna_platform::wsl_exe()).with_file_name("bash.exe").is_file())
}

/// Guion que se añade a PowerShell: envuelve `prompt` para emitir OSC 133;A (indicador
/// a la espera) y OSC 9;9 (carpeta actual), como la integración de Windows Terminal.
const PS_INTEGRATION: &str = r#"$global:__LunaPrompt = $function:prompt
function global:prompt {
  $e = [char]27
  $l = $executionContext.SessionState.Path.CurrentLocation
  $s = "$e]133;A$e\"
  if ($l.Provider.Name -eq 'FileSystem') { $s += "$e]9;9;`"$($l.ProviderPath)`"$e\" }
  $s + (& $global:__LunaPrompt)
}"#;

/// `PROMPT` de cmd con la misma integración (`$E` = ESC, `$P` = carpeta, `$G` = `>`).
pub const CMD_PROMPT: &str = "$E]133;A$E\\$E]9;9;$P$E\\$P$G";

/// Línea de órdenes final. A PowerShell sin argumentos se le añade la integración
/// (`-NoExit -EncodedCommand`); el resto se ejecuta tal cual.
pub fn build_cmdline(shell: &str) -> String {
    let shell = shell.trim();
    let (_, args) = split_program(shell);
    if shell_kind(shell) == ShellKind::PowerShell && args.is_empty() {
        let utf16: Vec<u8> = PS_INTEGRATION
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        format!("{shell} -NoLogo -NoExit -EncodedCommand {}", base64(&utf16))
    } else {
        shell.to_string()
    }
}

/// Base64 estándar (con relleno).
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Entrecomillado POSIX (TER-10): tal cual si cumple `^[A-Za-z0-9_./+,:=@%-]+$`; si no,
/// `'…'` con `'` → `'\''`. Con caracteres de control (en Linux caben en un nombre), `$'…'`
/// con su código: tecleados, un Ctrl+C o un Intro se saldrían de las comillas.
pub fn quote_posix(s: &str) -> String {
    let plain = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_./+,:=@%-".contains(c));
    if plain {
        s.to_string()
    } else if s.contains(|c: char| c.is_ascii_control()) {
        let code = |c: char| match c {
            '\\' | '\'' => format!("\\{c}"),
            c if c.is_ascii_control() => format!("\\{:03o}", c as u32),
            c => c.to_string(),
        };
        format!("$'{}'", s.chars().map(code).collect::<String>())
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// Entrecomillado de PowerShell: `'…'`, doblando las comillas simples (también las
/// tipográficas, que PowerShell trata igual).
pub fn quote_powershell(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// Entrecomillado para escribir un nombre en el shell (TER «Escribir nombres»). Los nombres
/// sencillos van tal cual.
pub fn quote_for(kind: ShellKind, s: &str) -> String {
    let plain = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_./\\:-".contains(c));
    match kind {
        ShellKind::Wsl | ShellKind::Posix => quote_posix(s),
        _ if plain => s.to_string(),
        ShellKind::PowerShell => quote_powershell(s),
        ShellKind::Cmd => format!("\"{s}\""),
        ShellKind::Other => quote_posix(s),
    }
}

/// El `cd` de los shells POSIX: Ctrl+E y Ctrl+U borran la línea a medias y el espacio lo deja
/// fuera del historial.
pub fn cd_posix(path: &str) -> String {
    format!("\x05\x15 cd -- {}\r", quote_posix(path))
}

/// Lo que se teclea para cambiar de carpeta (TER-09): borra la línea a medias, escribe el
/// `cd` propio del shell y pulsa Intro. `None` si el shell no se conoce o la ruta no vale.
/// Las sesiones de WSL van aparte: hay que preguntarles antes (`wsl.rs`).
///
/// PowerShell y cmd: Ctrl+Fin y Ctrl+Inicio borran hasta el final y hasta el principio tanto
/// en PSReadLine como en la edición de cmd. En cmd no se puede escapar `%` en una línea
/// interactiva: las rutas con `%` no se siguen.
pub fn follow_input(kind: ShellKind, dir: &Path) -> Option<String> {
    let path = dir.to_string_lossy();
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    match kind {
        ShellKind::PowerShell => Some(format!("\x1b[1;5F\x1b[1;5H Set-Location -LiteralPath {}\r", quote_powershell(path))),
        ShellKind::Cmd => (!path.contains(['%', '"'])).then(|| format!("\x1b[1;5F\x1b[1;5Hcd /d \"{path}\"\r")),
        ShellKind::Posix => {
            #[cfg(windows)]
            let path = path.replace('\\', "/");
            Some(cd_posix(&path))
        },
        ShellKind::Wsl | ShellKind::Other => None,
    }
}

/// Lo que hay que arrancar para tener un terminal en una carpeta.
#[derive(Debug, PartialEq, Eq)]
pub struct Launch {
    pub cmdline: String,
    pub kind: ShellKind,
    /// La distribución de WSL, si se sabe.
    pub distro: Option<String>,
    /// Es el intérprete de Ajustes: vale para todas las carpetas de Windows.
    pub general: bool,
    /// El intérprete de Linux se presentará al arrancar.
    pub hello: bool,
}

/// En una carpeta de Linux, la sesión de su distribución (WIN32-29), sea cual sea el
/// intérprete elegido; en las demás, `shell` (vacío: el de serie).
pub fn launch(dir: &Path, shell: &str) -> Launch {
    let (program, options) = split_program(shell);
    let wsl = wsl_options(&options).filter(|_| stem(&program) == "wsl");
    if let Some(args) = luna_platform::wsl_args(dir) {
        let distro = args[1].clone();
        // Si el intérprete elegido es esta misma distribución, la sesión vale para todo.
        let general = wsl.is_some_and(|(d, more)| !more && d.or_else(main_distro).is_some_and(|d| d.eq_ignore_ascii_case(&distro)));
        let cmdline = luna_platform::command_line(&luna_platform::wsl_exe(), &[args, hello_args()].concat());
        return Launch { cmdline, kind: ShellKind::Wsl, distro: Some(distro), general, hello: true };
    }
    if let Some((distro, _)) = wsl {
        let cmdline = format!("{} {}", shell.trim(), hello_args().iter().map(|a| luna_platform::quote_arg(a)).collect::<Vec<_>>().join(" "));
        return Launch { cmdline, kind: ShellKind::Wsl, distro: distro.or_else(main_distro), general: true, hello: true };
    }
    let shell = match shell.trim() {
        "" => default_shell(std::env::var_os("PATH").as_deref()),
        s => s.to_string(),
    };
    Launch { cmdline: build_cmdline(&shell), kind: shell_kind(&shell), distro: None, general: true, hello: false }
}

/// La distribución con la que se abre `wsl.exe` si no se le dice cuál.
fn main_distro() -> Option<String> {
    luna_platform::wsl_distros().first().and_then(|d| luna_platform::wsl_split(d)).map(|(d, _)| d)
}

/// Los argumentos de `wsl.exe`, si son solo opciones (sin una orden detrás): la distribución
/// que piden y si piden algo más.
fn wsl_options(args: &str) -> Option<(Option<String>, bool)> {
    let mut words = args.split_whitespace();
    let (mut distro, mut more) = (None, false);
    while let Some(w) = words.next() {
        match w {
            "-d" | "--distribution" => distro = Some(words.next()?.trim_matches('"').to_string()),
            "~" | "--system" => more = true,
            "-u" | "--user" | "--cd" => more = words.next().is_some(),
            _ => return None,
        }
    }
    Some((distro, more))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn eleccion_de_shell() {
        let dir = tempfile::tempdir().unwrap();
        let path = std::env::join_paths([dir.path()]).unwrap();
        assert_eq!(default_shell(Some(&path)), "powershell.exe");
        assert_eq!(default_shell(None), "powershell.exe");
        std::fs::write(dir.path().join("pwsh.exe"), b"").unwrap();
        assert_eq!(
            default_shell(Some(&path)),
            format!("\"{}\"", dir.path().join("pwsh.exe").display())
        );
    }

    #[test]
    fn familias() {
        assert_eq!(shell_kind("pwsh.exe"), ShellKind::PowerShell);
        #[cfg(windows)]
        assert_eq!(shell_kind(r#""C:\Program Files\PowerShell\7\pwsh.exe""#), ShellKind::PowerShell);
        assert_eq!(shell_kind("powershell"), ShellKind::PowerShell);
        assert_eq!(shell_kind("cmd.exe /k echo"), ShellKind::Cmd);
        assert_eq!(shell_kind("wsl.exe -d Ubuntu"), ShellKind::Wsl);
        assert_eq!(shell_kind("ubuntu2404.exe"), ShellKind::Wsl);
        #[cfg(windows)]
        assert_eq!(shell_kind(r"C:\Windows\System32\bash.exe"), ShellKind::Wsl);
        #[cfg(windows)]
        assert_eq!(shell_kind(r#""C:\Program Files\Git\bin\bash.exe" -l"#), ShellKind::Posix);
        #[cfg(unix)]
        assert_eq!(shell_kind("/bin/bash"), ShellKind::Posix);
        assert_eq!(shell_kind("nu.exe"), ShellKind::Other);
        assert_eq!(
            split_program(r#""C:\a b\x.exe" -c 1"#),
            (r"C:\a b\x.exe".to_string(), "-c 1".to_string())
        );
    }

    #[test]
    fn linea_de_ordenes() {
        assert_eq!(build_cmdline("cmd.exe"), "cmd.exe");
        assert_eq!(build_cmdline("pwsh.exe -NoProfile"), "pwsh.exe -NoProfile");
        let c = build_cmdline("pwsh.exe");
        assert!(c.starts_with("pwsh.exe -NoLogo -NoExit -EncodedCommand "));
    }

    #[test]
    fn base64_estandar() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn comillas() {
        assert_eq!(quote_posix("abc/d.txt"), "abc/d.txt");
        assert_eq!(quote_posix("it's"), r"'it'\''s'");
        assert_eq!(quote_posix("a b"), "'a b'");
        assert_eq!(quote_posix("$(rm -rf)"), "'$(rm -rf)'");
        assert_eq!(quote_posix(""), "''");
        assert_eq!(quote_posix("a\n\u{3}b'c\\"), r"$'a\012\003b\'c\\'");
        assert_eq!(quote_for(ShellKind::Wsl, r"a\b"), r"'a\b'");
        assert_eq!(quote_powershell("C:\\it's"), "'C:\\it''s'");
        assert_eq!(quote_powershell("a\u{2019}b"), "'a\u{2019}\u{2019}b'");
        assert_eq!(quote_for(ShellKind::PowerShell, "a.txt"), "a.txt");
        assert_eq!(quote_for(ShellKind::PowerShell, "a b.txt"), "'a b.txt'");
        assert_eq!(quote_for(ShellKind::Cmd, "a b.txt"), "\"a b.txt\"");
        assert_eq!(quote_for(ShellKind::Posix, "a b"), "'a b'");
    }

    #[test]
    fn que_se_arranca() {
        let exe = luna_platform::wsl_exe();
        let hello = luna_platform::command_line("", &hello_args());
        let hello = hello.trim_start_matches("\"\" ");
        // Una carpeta de Linux: su distribución, sea cual sea el intérprete de Ajustes.
        for shell in ["", "cmd.exe", "wsl.exe -d Debian"] {
            let l = launch(Path::new(r"\\wsl$\Ubuntu\home\a b"), shell);
            assert_eq!(l.cmdline, format!(r#"{exe} -d Ubuntu --cd "\\wsl.localhost\Ubuntu\home\a b" {hello}"#));
            assert_eq!((l.kind, l.distro.as_deref(), l.general, l.hello), (ShellKind::Wsl, Some("Ubuntu"), false, true));
        }
        let dir = Path::new(r"C:\Users");
        let l = launch(dir, "cmd.exe");
        assert_eq!((l.cmdline.as_str(), l.kind, l.distro, l.general, l.hello), ("cmd.exe", ShellKind::Cmd, None, true, false));
        // WSL como intérprete: también se presenta, salvo si lleva una orden detrás.
        let l = launch(dir, "wsl.exe -d Debian -u root");
        assert_eq!((l.cmdline, l.distro.as_deref(), l.general, l.hello), (format!("wsl.exe -d Debian -u root {hello}"), Some("Debian"), true, true));
        let l = launch(dir, "wsl.exe -d Debian htop");
        assert_eq!((l.cmdline.as_str(), l.kind, l.distro, l.hello), ("wsl.exe -d Debian htop", ShellKind::Wsl, None, false));
        assert!(launch(dir, "wsl.exe").hello);
        // Si es la misma distribución, la sesión de Linux vale también para Windows.
        let general = |shell| launch(Path::new(r"\\wsl$\Ubuntu\srv"), shell).general;
        assert!(general("wsl.exe -d ubuntu"));
        assert!(!general("wsl.exe -d ubuntu -u root") && !general("wsl.exe -d Debian") && !general("pwsh.exe"));
    }

    #[test]
    fn ordenes_cd() {
        assert_eq!(
            follow_input(ShellKind::PowerShell, Path::new(r"C:\it's")).unwrap(),
            "\x1b[1;5F\x1b[1;5H Set-Location -LiteralPath 'C:\\it''s'\r"
        );
        assert_eq!(
            follow_input(ShellKind::Cmd, Path::new(r"C:\a b")).unwrap(),
            "\x1b[1;5F\x1b[1;5Hcd /d \"C:\\a b\"\r"
        );
        assert!(follow_input(ShellKind::Cmd, Path::new(r"C:\100%")).is_none());
        #[cfg(windows)]
        assert_eq!(
            follow_input(ShellKind::Posix, Path::new(r"C:\a'b")).unwrap(),
            "\x05\x15 cd -- 'C:/a'\\''b'\r"
        );
        assert!(follow_input(ShellKind::Other, Path::new(r"C:\")).is_none());
    }
}
