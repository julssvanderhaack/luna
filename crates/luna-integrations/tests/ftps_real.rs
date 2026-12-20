//! FTPS de verdad (L18): el TLS de Windows contra un servidor FTP de usar y tirar en WSL, con
//! un certificado firmado por él mismo, solo en 127.0.0.1.
//!
//! `cargo test -p luna-integrations --test ftps_real -- --ignored`

#![cfg(windows)]

use luna_core::remote::{Protocol, Server};
use luna_integrations::remote::{connect, ConnectError, Login, RemoteFs};
use std::io::Write;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SERVE: &str = r#"
import os, socket, ssl, sys, threading
root, port, pport = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
ctx.load_cert_chain(sys.argv[4], sys.argv[5])
passive = socket.create_server(('127.0.0.1', pport))

def disk(p):
    return os.path.join(root, p.strip('/'))

def facts(p):
    return 'type=%s;size=%d;modify=20261219101112;' % ('dir' if os.path.isdir(p) else 'file', os.path.getsize(p))

def session(c):
    f = c.makefile('rb')
    protected = False

    def say(t):
        c.sendall((t + '\r\n').encode())

    def data():
        s, _ = passive.accept()
        return ctx.wrap_socket(s, server_side=True) if protected else s

    def close(s):
        try:
            if protected:
                s = s.unwrap()
        except OSError:
            pass
        s.close()

    say('220 prueba')
    while True:
        line = f.readline()
        if not line:
            return
        cmd, _, arg = line.decode().rstrip('\r\n').partition(' ')
        if cmd == 'AUTH':
            say('234 va')
            c = ctx.wrap_socket(c, server_side=True)
            f = c.makefile('rb')
        elif cmd == 'PROT':
            protected = arg == 'P'
            say('200 vale')
        elif cmd in ('PBSZ', 'OPTS', 'TYPE', 'NOOP'):
            say('200 vale')
        elif cmd == 'USER':
            say('331 la clave')
        elif cmd == 'PASS':
            # Sin cifrar no se entra.
            say('230 dentro' if isinstance(c, ssl.SSLSocket) else '530 cifra')
        elif cmd == 'FEAT':
            say('211-Features:\r\n MLST type*;size*;modify*;\r\n211 End')
        elif cmd == 'PWD':
            say('257 "/"')
        elif cmd == 'PASV':
            say('227 Entering Passive Mode (127,0,0,1,%d,%d)' % (pport // 256, pport % 256))
        elif cmd == 'MLSD':
            say('150 va')
            s = data()
            for name in os.listdir(disk(arg)):
                s.sendall((facts(os.path.join(disk(arg), name)) + ' ' + name + '\r\n').encode())
            close(s)
            say('226 listo')
        elif cmd == 'MLST':
            if os.path.exists(disk(arg)):
                say('250-Inicio\r\n ' + facts(disk(arg)) + ' ' + arg + '\r\n250 Fin')
            else:
                say('550 no')
        elif cmd == 'RETR':
            say('150 va')
            s = data()
            with open(disk(arg), 'rb') as h:
                s.sendall(h.read())
            close(s)
            say('226 listo')
        elif cmd == 'STOR':
            say('150 venga')
            s = data()
            with open(disk(arg), 'wb') as h:
                while True:
                    block = s.recv(65536)
                    if not block:
                        break
                    h.write(block)
            close(s)
            say('226 listo')
        elif cmd == 'DELE':
            os.remove(disk(arg))
            say('250 hecho')
        else:
            say('502 no')

listener = socket.create_server(('127.0.0.1', port))
while True:
    conn, _ = listener.accept()
    threading.Thread(target=lambda c: session(c), args=(conn,), daemon=True).start()
"#;

/// El servidor de WSL; `timeout` lo acaba aunque la prueba se caiga.
struct Wsl(Child);

impl Drop for Wsl {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wsl(script: &str, args: &[&str]) -> Command {
    let mut command = Command::new("wsl.exe");
    command.args(["-d", "Ubuntu", "-e", "sh", "-c", script, "sh"]).args(args);
    command
}

fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port()
}

#[test]
#[ignore = "necesita WSL con python3 y openssl"]
fn ftps_de_verdad() {
    let dir = wsl("mktemp -d", &[]).output().unwrap();
    let dir = String::from_utf8_lossy(&dir.stdout).trim().to_owned();
    assert!(dir.starts_with("/tmp/"), "{dir}");
    let mut write = wsl(r#"cat > "$1/ftps.py" && mkdir "$1/raiz" && openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=prueba -keyout "$1/key.pem" -out "$1/cert.pem" 2>/dev/null"#, &[&dir]).stdin(Stdio::piped()).spawn().unwrap();
    write.stdin.take().unwrap().write_all(SERVE.as_bytes()).unwrap();
    assert!(write.wait().unwrap().success());
    let printed = wsl(r#"openssl x509 -in "$1/cert.pem" -noout -fingerprint -sha256"#, &[&dir]).output().unwrap();
    let fingerprint = String::from_utf8_lossy(&printed.stdout).trim().rsplit('=').next().unwrap().replace(':', " ");

    let (port, passive) = (free_port(), free_port());
    let run = r#"timeout 60 python3 "$1/ftps.py" "$1/raiz" "$2" "$3" "$1/cert.pem" "$1/key.pem"; rm -rf "$1""#;
    let _server = Wsl(wsl(run, &[&dir, &port.to_string(), &passive.to_string()]).stdin(Stdio::null()).spawn().unwrap());
    let since = Instant::now();
    loop {
        if let Ok(mut s) = TcpStream::connect((Ipv4Addr::LOCALHOST, port)) {
            s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut hello = [0; 3];
            if std::io::Read::read_exact(&mut s, &mut hello).is_ok() && &hello == b"220" {
                break;
            }
        }
        assert!(since.elapsed() < Duration::from_secs(30), "el servidor no arranca");
        std::thread::sleep(Duration::from_millis(300));
    }

    let server = Server::new(Protocol::Ftps, "", "127.0.0.1", Some(port)).unwrap();
    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let login = |accept: bool| {
        let log = asked.clone();
        Login {
            ask: Box::new(move |prompt: &str| {
                log.lock().unwrap().push(prompt.to_owned());
                accept.then(|| "yes".to_owned())
            }),
            askpass_program: PathBuf::new(),
            ssh_args: Vec::new(),
        }
    };
    // Windows no conoce el certificado: se enseña su huella, y sin un «sí» no se entra.
    assert_eq!(connect(&server, login(false)).err(), Some(ConnectError::HostRejected));
    assert!(asked.lock().unwrap()[0].contains(&fingerprint), "{:?} {fingerprint}", asked.lock().unwrap());
    let mut session: Box<dyn RemoteFs> = connect(&server, login(true)).unwrap_or_else(|e| panic!("{e:?}"));
    let data: Vec<u8> = (0..700_001u32).map(|i| (i % 251) as u8).collect();
    session.upload(&mut &data[..], "/cifrado.bin", &mut |_| true).unwrap();
    let listed = session.list("/").unwrap();
    assert!(listed.iter().any(|e| e.name == "cifrado.bin" && e.size == data.len() as u64), "{listed:?}");
    let mut back = Vec::new();
    session.download("/cifrado.bin", &mut back, &mut |_| true).unwrap();
    assert!(back == data, "{} bytes", back.len());
    session.remove_file("/cifrado.bin").unwrap();
}
