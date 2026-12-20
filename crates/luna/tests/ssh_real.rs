//! SFTP por `ssh` de verdad (L18): el `ssh.exe` de Windows contra un `sshd` en WSL, sin
//! privilegios, solo en 127.0.0.1 y con claves de usar y tirar. No toca `~/.ssh`: la
//! configuración, la clave y los equipos conocidos son archivos temporales. Las preguntas de
//! `ssh` las contesta `luna.exe`, como en la ventana.
//!
//! `cargo test -p luna --test ssh_real -- --ignored`

#![cfg(windows)]

use luna_core::remote::{Protocol, Server};
use luna_integrations::remote::ssh::{check_shell, NoShell};
use luna_integrations::remote::{connect, ConnectError, Login, RemoteFs};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PHRASE: &str = "frase de paso de prueba";

/// El `sshd` de WSL; `timeout` lo acaba aunque la prueba se caiga.
struct Sshd(Child, u16);

impl Drop for Sshd {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(public_key: &str, extra: &str) -> Sshd {
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
    let script = r#"d=$(mktemp -d) && ssh-keygen -q -t ed25519 -N '' -f "$d/host" && printf '%s\n' "$1" > "$d/keys" &&
printf '%s\n' "Port $2" 'ListenAddress 127.0.0.1' "HostKey $d/host" "AuthorizedKeysFile $d/keys" "PidFile $d/pid" 'StrictModes no' 'UsePAM no' 'PasswordAuthentication no' 'KbdInteractiveAuthentication no' 'Subsystem sftp /usr/lib/openssh/sftp-server' "$3" > "$d/config" &&
timeout 90 /usr/sbin/sshd -D -f "$d/config" -E "$d/log"; rm -rf "$d""#;
    let child = Command::new("wsl.exe")
        .args(["-d", "Ubuntu", "-e", "sh", "-c", script, "sshd", public_key, &port.to_string(), extra])
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let server = Sshd(child, port);
    let since = Instant::now();
    loop {
        // Que responda con su saludo: el reenvío de Windows acepta antes de que haya nadie.
        if let Ok(mut s) = TcpStream::connect((Ipv4Addr::LOCALHOST, port)) {
            s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut hello = [0; 3];
            if std::io::Read::read_exact(&mut s, &mut hello).is_ok() && &hello == b"SSH" {
                return server;
            }
        }
        assert!(since.elapsed() < Duration::from_secs(40), "sshd no arranca");
        std::thread::sleep(Duration::from_millis(300));
    }
}

#[test]
#[ignore = "necesita WSL con sshd"]
fn sftp_por_ssh_de_verdad() {
    let tmp = tempfile::tempdir().unwrap();
    let key = tmp.path().join("id");
    let keygen = Path::new(&std::env::var("SystemRoot").unwrap()).join(r"System32\OpenSSH\ssh-keygen.exe");
    assert!(Command::new(keygen).args(["-q", "-t", "ed25519", "-N", PHRASE, "-f"]).arg(&key).status().unwrap().success());
    let config = tmp.path().join("config");
    std::fs::write(&config, "").unwrap();
    let public = std::fs::read_to_string(key.with_extension("pub")).unwrap();
    let sshd = start(public.trim(), "");

    let server = Server::new(Protocol::Sftp, "nadie", "127.0.0.1", Some(sshd.1)).unwrap();
    let user = std::process::Command::new("wsl.exe").args(["-d", "Ubuntu", "-e", "id", "-un"]).output().unwrap();
    let server = Server { user: String::from_utf8_lossy(&user.stdout).trim().to_owned(), ..server };

    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let login = |known: &str, accept: bool, phrase: Option<&'static str>| {
        let log = asked.clone();
        let known: PathBuf = tmp.path().join(known);
        Login {
            ask: Box::new(move |prompt: &str| {
                log.lock().unwrap().push(prompt.to_owned());
                if prompt.contains("(yes/no") {
                    Some(if accept { "yes" } else { "no" }.to_owned())
                } else {
                    phrase.map(str::to_owned)
                }
            }),
            askpass_program: env!("CARGO_BIN_EXE_luna").into(),
            ssh_args: vec![
                "-F".into(),
                config.to_string_lossy().into_owned(),
                format!("-oUserKnownHostsFile={}", known.display()),
                "-oGlobalKnownHostsFile=NUL".into(),
                "-oIdentitiesOnly=yes".into(),
                "-i".into(),
                key.to_string_lossy().into_owned(),
            ],
        }
    };
    let fail = |r: Result<Box<dyn RemoteFs>, ConnectError>| r.err().expect("no debía entrar");

    // No fiarse de la clave del servidor corta la conexión.
    assert_eq!(fail(connect(&server, login("uno", false, Some(PHRASE)))), ConnectError::HostRejected);
    // Fiarse y dar la frase: se entra, y se puede trabajar.
    asked.lock().unwrap().clear();
    let mut session = connect(&server, login("dos", true, Some(PHRASE))).unwrap_or_else(|e| panic!("{e:?} {:?}", asked.lock().unwrap()));
    let prompts = asked.lock().unwrap().clone();
    assert!(prompts.iter().any(|p| p.contains("fingerprint")) && prompts.iter().any(|p| p.contains("passphrase")), "{prompts:?}");
    let home = session.home().unwrap();
    assert!(home.starts_with('/'), "{home}");
    let dir = format!("/tmp/luna-prueba-{}", sshd.1);
    session.mkdir(&dir).unwrap();
    let data: Vec<u8> = (0..2_000_003u32).map(|i| (i % 251) as u8).collect();
    session.upload(&mut &data[..], &format!("{dir}/con espacios ñ.bin"), &mut |_| true).unwrap();
    // Un enlace a una carpeta se ve como carpeta.
    Command::new("wsl.exe").args(["-d", "Ubuntu", "-e", "ln", "-s", "/usr", &format!("{dir}/enlace")]).status().unwrap();
    let listed = session.list(&dir).unwrap();
    assert!(listed.iter().any(|e| e.name == "enlace" && e.is_link && e.is_dir), "{listed:?}");
    assert!(listed.iter().any(|e| e.name == "con espacios ñ.bin" && e.size == data.len() as u64), "{listed:?}");
    let mut back = Vec::new();
    session.download(&format!("{dir}/con espacios ñ.bin"), &mut back, &mut |_| true).unwrap();
    assert!(back == data);
    session.remove_file(&format!("{dir}/con espacios ñ.bin")).unwrap();
    session.remove_file(&format!("{dir}/enlace")).unwrap();
    session.remove_dir(&dir).unwrap();
    assert_eq!(session.stat(&dir).unwrap(), None);
    drop(session);

    // La clave ya se conoce: no vuelve a preguntar por ella.
    asked.lock().unwrap().clear();
    assert!(connect(&server, login("dos", false, Some(PHRASE))).is_ok());
    assert!(!asked.lock().unwrap().iter().any(|p| p.contains("(yes/no")));
    // Cerrar la pregunta es cancelar; una frase mala, que no deja entrar.
    assert_eq!(fail(connect(&server, login("dos", true, None))), ConnectError::Cancelled);
    assert_eq!(fail(connect(&server, login("dos", true, Some("no es")))), ConnectError::Auth);
    // Y si el servidor cambia de clave, se dice.
    let known = std::fs::read_to_string(tmp.path().join("dos")).unwrap();
    let other = std::fs::read_to_string(key.with_extension("pub")).unwrap();
    let forged = format!("{} {}", known.split(' ').next().unwrap(), other.trim());
    std::fs::write(tmp.path().join("tres"), forged).unwrap();
    assert_eq!(fail(connect(&server, login("tres", true, Some(PHRASE)))), ConnectError::HostChanged);

    // Este da un intérprete; uno que solo deja SFTP, no, y se sabe antes de abrir el terminal.
    let server_at = |port: u16| Server { port, ..server.clone() };
    assert_eq!(check_shell(&server, login("dos", false, Some(PHRASE)), &|| false), Ok(()));
    let only = start(public.trim(), "ForceCommand internal-sftp");
    assert_eq!(check_shell(&server_at(only.1), login("cuatro", true, Some(PHRASE)), &|| false), Err(NoShell::SftpOnly));
}
