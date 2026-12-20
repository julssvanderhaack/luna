//! El canal de SFTP: `ssh -s … sftp`, con el `ssh.exe` de Windows. Así valen las claves, el
//! agente, `known_hosts` y `~/.ssh/config` de siempre, y Luna no trae cifrado propio.

use super::askpass::{self, Askpass};
use super::sftp::Sftp;
use super::{ConnectError, Login, RemoteFs};
use luna_core::remote::Server;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// El `ssh` de Windows; si no está, el que haya en el `PATH`.
pub fn program() -> PathBuf {
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    let own = windows.join(r"System32\OpenSSH\ssh.exe");
    if own.is_file() {
        own
    } else {
        "ssh".into()
    }
}

/// Las opciones de conexión, comunes a SFTP y a la terminal. El usuario y el puerto solo van
/// si se han dicho: si no, manda `~/.ssh/config`.
pub fn options(server: &Server) -> Vec<String> {
    let mut args: Vec<String> = [
        "-oConnectTimeout=20",
        "-oServerAliveInterval=15",
        "-oServerAliveCountMax=3",
        "-oStrictHostKeyChecking=ask",
        "-oForwardX11=no",
        "-oForwardAgent=no",
        "-oPermitLocalCommand=no",
        "-oClearAllForwardings=yes",
    ]
    .map(String::from)
    .into();
    if !server.user.is_empty() {
        args.extend(["-l".into(), server.user.clone()]);
    }
    if server.port != server.protocol.default_port() {
        args.extend(["-p".into(), server.port.to_string()]);
    }
    args
}

/// El proceso de `ssh`: se acaba con la sesión.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `ssh` listo para que sus preguntas las conteste Luna, lo que las escucha (mientras viva) y
/// si se ha cerrado alguna sin contestar.
fn asking(login: Login) -> std::io::Result<(Command, Askpass, Arc<AtomicBool>)> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let (mut ask, refused) = (login.ask, cancelled.clone());
    let questions = Askpass::listen(move |prompt| {
        let answer = ask(prompt);
        refused.fetch_or(answer.is_none(), Ordering::SeqCst);
        answer
    })?;
    let mut command = luna_platform::hidden_command(program());
    command
        .args(&login.ssh_args)
        .env("SSH_ASKPASS", &login.askpass_program)
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env(askpass::ENV, questions.value());
    Ok((command, questions, cancelled))
}

fn not_started(e: std::io::Error) -> ConnectError {
    match e.kind() {
        std::io::ErrorKind::NotFound => ConnectError::NoSsh,
        _ => ConnectError::Other(luna_platform::io_error_text(&e)),
    }
}

/// Lo que `ssh` va escribiendo, leído aparte para que no se quede parado.
fn listen(mut from: impl Read + Send + 'static) -> (std::thread::JoinHandle<()>, Arc<Mutex<String>>) {
    let said = Arc::new(Mutex::new(String::new()));
    let heard = said.clone();
    let listener = std::thread::spawn(move || {
        let mut chunk = [0; 1024];
        while let Ok(n @ 1..) = from.read(&mut chunk) {
            let mut text = heard.lock().unwrap_or_else(|e| e.into_inner());
            if text.len() < 64 * 1024 {
                text.push_str(&String::from_utf8_lossy(&chunk[..n]));
            }
        }
    });
    (listener, said)
}

fn heard(said: &Arc<Mutex<String>>) -> String {
    said.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(super) fn connect(server: &Server, login: Login) -> Result<Box<dyn RemoteFs>, ConnectError> {
    let other = |e: std::io::Error| ConnectError::Other(luna_platform::io_error_text(&e));
    let (mut command, _questions, cancelled) = asking(login).map_err(other)?;
    command
        .args(options(server))
        .args(["-T", "-s", "--"])
        .arg(&server.host)
        .arg("sftp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(not_started)?;
    let (Some(input), Some(output), Some(errors)) = (child.stdout.take(), child.stdin.take(), child.stderr.take()) else {
        return Err(ConnectError::Other("ssh".into()));
    };
    let (listener, said) = listen(errors);
    match Sftp::new(Box::new(input), Box::new(output), Some(Box::new(Process(child)))) {
        Ok(session) => Ok(Box::new(session)),
        Err(e) => {
            let _ = listener.join();
            Err(match explain(&heard(&said)) {
                _ if cancelled.load(Ordering::SeqCst) => ConnectError::Cancelled,
                ConnectError::Other(line) if line.is_empty() => other(e),
                known => known,
            })
        }
    }
}

/// Por qué no se puede abrir un terminal en un servidor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NoShell {
    /// Solo deja llevar y traer archivos.
    SftpOnly,
    /// Lo que ha contestado (una cuenta sin intérprete, por ejemplo).
    Said(String),
    Connect(ConnectError),
}

const PROBE: &str = "luna-shell";

/// Antes de abrir un terminal se le pide al servidor que repita una palabra: el que solo da SFTP
/// no la repite, y el terminal se quedaría en blanco sin decir nada. `stop` corta la espera.
pub fn check_shell(server: &Server, login: Login, stop: &dyn Fn() -> bool) -> Result<(), NoShell> {
    let failed = |e: std::io::Error| NoShell::Connect(not_started(e));
    let (mut command, _questions, cancelled) = asking(login).map_err(failed)?;
    command
        .args(options(server))
        .args(["-T", "--"])
        .arg(&server.host)
        .arg(format!("echo {PROBE}"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(failed)?;
    let (Some(output), Some(errors)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(NoShell::Connect(ConnectError::Other("ssh".into())));
    };
    let ((out, printed), (err, said)) = (listen(output), listen(errors));
    let mut child = Process(child);
    let status = loop {
        match child.0.try_wait().map_err(failed)? {
            Some(status) => break status,
            None if stop() => return Err(NoShell::Connect(ConnectError::Cancelled)),
            None => std::thread::sleep(std::time::Duration::from_millis(30)),
        }
    };
    let _ = (out.join(), err.join());
    let (printed, said) = (heard(&printed), heard(&said));
    if printed.contains(PROBE) {
        return Ok(());
    }
    // 255 es de `ssh`: no se ha llegado a preguntar.
    Err(match status.code() {
        _ if cancelled.load(Ordering::SeqCst) => NoShell::Connect(ConnectError::Cancelled),
        Some(255) | None => NoShell::Connect(explain(&said)),
        Some(0) => NoShell::SftpOnly,
        _ => match printed.lines().chain(said.lines()).map(str::trim).find(|l| !l.is_empty()) {
            // Lo que contesta OpenSSH con `ForceCommand internal-sftp`.
            Some(line) if line.contains("sftp connections only") => NoShell::SftpOnly,
            Some(line) => NoShell::Said(line.to_owned()),
            None => NoShell::SftpOnly,
        },
    })
}

/// Qué ha pasado, según lo que `ssh` ha escrito.
fn explain(text: &str) -> ConnectError {
    let has = |part: &str| text.contains(part);
    if has("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        ConnectError::HostChanged
    } else if has("Host key verification failed") {
        ConnectError::HostRejected
    } else if has("Permission denied") || has("Too many authentication failures") {
        ConnectError::Auth
    } else if has("Could not resolve hostname") {
        ConnectError::UnknownHost
    } else if has("Connection refused") {
        ConnectError::Refused
    } else if has("timed out") {
        ConnectError::Timeout
    } else if has("subsystem request failed") {
        ConnectError::NoSftp
    } else {
        ConnectError::Other(text.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use luna_core::remote::Protocol;

    #[test]
    fn lo_que_no_se_dice_lo_decide_la_configuracion() {
        let plain = options(&Server::new(Protocol::Sftp, "", "nas", None).unwrap());
        assert!(!plain.iter().any(|a| a == "-l" || a == "-p"), "{plain:?}");
        let full = options(&Server::new(Protocol::Sftp, "ana", "nas", Some(2222)).unwrap());
        assert!(full.windows(2).any(|w| w == ["-l", "ana"]) && full.windows(2).any(|w| w == ["-p", "2222"]), "{full:?}");
    }

    #[test]
    fn explica_por_que_no_se_ha_podido_entrar() {
        assert_eq!(explain("ana@nas: Permission denied (publickey,password)."), ConnectError::Auth);
        assert_eq!(explain("ssh: Could not resolve hostname nas: No such host is known."), ConnectError::UnknownHost);
        assert_eq!(explain("@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed."), ConnectError::HostChanged);
        assert_eq!(explain("uno\nalgo raro\n\n"), ConnectError::Other("algo raro".into()));
    }
}
