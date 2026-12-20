//! FTP y FTPS (TLS explícito) sobre `suppaftp`, en modo pasivo y binario. Se lista con `MLSD`
//! y, en los servidores que no lo tienen, con `LIST`.

use super::{Ask, ConnectError, RemoteEntry, RemoteFs};
use luna_core::remote::{Protocol, Server};
use sha2::{Digest, Sha256};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};
use suppaftp::list::ListParser;
use suppaftp::types::FileType;
use suppaftp::{FtpError, Mode, NativeTlsConnector, NativeTlsFtpStream, TlsConnector};

const CONNECT: Duration = Duration::from_secs(15);
const WAIT: Duration = Duration::from_secs(60);
const CHUNK: usize = 64 * 1024;

type Tls = <NativeTlsConnector as TlsConnector>::Stream;

/// El certificado que se ha dado por bueno a mano: solo vale ese, también para los datos.
type Pin = Arc<Mutex<Option<Vec<u8>>>>;

/// Comprueba el certificado con Windows o, si se ha aceptado uno que Windows no conoce, que sea
/// exactamente ese.
#[derive(Debug)]
struct Secure {
    connector: native_tls::TlsConnector,
    pin: Option<Pin>,
}

impl Secure {
    fn new(pin: Option<Pin>) -> Result<Secure, ConnectError> {
        let mut builder = native_tls::TlsConnector::builder();
        if pin.is_some() {
            builder.danger_accept_invalid_certs(true).danger_accept_invalid_hostnames(true);
        }
        let connector = builder.build().map_err(|e| ConnectError::Other(e.to_string()))?;
        Ok(Secure { connector, pin })
    }
}

impl TlsConnector for Secure {
    type Stream = Tls;

    fn connect(&self, domain: &str, stream: TcpStream) -> suppaftp::FtpResult<Tls> {
        let secure = |e: String| FtpError::SecureError(e);
        let tls = self.connector.connect(domain, stream).map_err(|e| secure(e.to_string()))?;
        if let Some(pin) = &self.pin {
            let got = tls.peer_certificate().ok().flatten().and_then(|c| c.to_der().ok()).ok_or_else(|| secure("sin certificado".into()))?;
            let mut pin = pin.lock().unwrap_or_else(|e| e.into_inner());
            if pin.get_or_insert_with(|| got.clone()) != &got {
                return Err(secure("el certificado ha cambiado".into()));
            }
        }
        Ok(Tls::from(tls))
    }
}

fn open_socket(address: SocketAddr) -> io::Result<TcpStream> {
    let stream = TcpStream::connect_timeout(&address, CONNECT)?;
    stream.set_read_timeout(Some(WAIT))?;
    stream.set_write_timeout(Some(WAIT))?;
    Ok(stream)
}

fn network(e: &io::Error) -> ConnectError {
    match e.kind() {
        ErrorKind::ConnectionRefused => ConnectError::Refused,
        ErrorKind::TimedOut | ErrorKind::WouldBlock => ConnectError::Timeout,
        _ => ConnectError::Other(e.to_string()),
    }
}

fn greet(e: FtpError) -> ConnectError {
    match e {
        FtpError::ConnectionError(e) => network(&e),
        other => ConnectError::Other(other.to_string()),
    }
}

/// Conecta y saluda, sin cifrar todavía.
fn dial(server: &Server) -> Result<NativeTlsFtpStream, ConnectError> {
    let addresses: Vec<SocketAddr> = (server.host.as_str(), server.port).to_socket_addrs().map_err(|_| ConnectError::UnknownHost)?.collect();
    let mut failed = ConnectError::UnknownHost;
    for address in addresses {
        match open_socket(address) {
            Ok(socket) => {
                let mut stream = NativeTlsFtpStream::connect_with_stream(socket).map_err(greet)?.passive_stream_builder(|a| open_socket(a).map_err(FtpError::ConnectionError));
                if address.is_ipv6() {
                    stream.set_mode(Mode::ExtendedPassive);
                }
                // Si el servidor da una dirección de su red interna (o la de otro), se usa la suya.
                stream.set_passive_nat_workaround(true);
                return Ok(stream);
            }
            Err(e) => failed = network(&e),
        }
    }
    Err(failed)
}

fn secure(server: &Server, ask: &mut Ask) -> Result<NativeTlsFtpStream, ConnectError> {
    let refused = |e: FtpError| match e {
        FtpError::UnexpectedResponse(_) => ConnectError::NoTls,
        other => greet(other),
    };
    match dial(server)?.into_secure(Secure::new(None)?, &server.host) {
        Ok(stream) => return Ok(stream),
        Err(FtpError::SecureError(_)) => {}
        Err(e) => return Err(refused(e)),
    }
    // Windows no lo da por bueno (lo habrá firmado el propio servidor): se enseña su huella
    // antes de mandar el usuario y la contraseña.
    let pin: Pin = Arc::default();
    let stream = dial(server)?.into_secure(Secure::new(Some(pin.clone()))?, &server.host).map_err(refused)?;
    let certificate = pin.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
    let fingerprint: Vec<String> = Sha256::digest(&certificate).iter().map(|b| format!("{b:02X}")).collect();
    match ask(&format!("certificate fingerprint is SHA256: {}\n(yes/no)?", fingerprint.join(" "))) {
        Some(answer) if answer == "yes" => Ok(stream),
        _ => Err(ConnectError::HostRejected),
    }
}

pub fn connect(server: &Server, mut ask: Ask) -> Result<Box<dyn RemoteFs>, ConnectError> {
    let mut stream = if server.protocol == Protocol::Ftps { secure(server, &mut ask)? } else { dial(server)? };
    let (user, password) = if server.user.is_empty() {
        ("anonymous".to_owned(), "anonymous@".to_owned())
    } else {
        let password = ask(&format!("{}'s password:", server.authority())).ok_or(ConnectError::Cancelled)?;
        (server.user.clone(), password)
    };
    if password.contains(['\r', '\n']) {
        return Err(ConnectError::Auth);
    }
    stream.login(&user, &password).map_err(|e| match e {
        FtpError::UnexpectedResponse(_) => ConnectError::Auth,
        other => greet(other),
    })?;
    let features = stream.feat().unwrap_or_default();
    let has = |name: &str| features.keys().any(|k| k.eq_ignore_ascii_case(name));
    if has("UTF8") {
        let _ = stream.opts("UTF8", Some("ON"));
    }
    stream.transfer_type(FileType::Binary).map_err(greet)?;
    Ok(Box::new(Ftp { stream, alive: true, mlsd: has("MLST") || has("MLSD") }))
}

struct Ftp {
    stream: NativeTlsFtpStream,
    alive: bool,
    mlsd: bool,
}

/// Las rutas van tal cual en la orden: un salto de línea colaría otra.
fn clean(path: &str) -> io::Result<&str> {
    if path.contains(['\r', '\n', '\0']) {
        return Err(io::Error::new(ErrorKind::InvalidInput, "nombre no válido"));
    }
    Ok(path)
}

fn parent(path: &str) -> (&str, &str) {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some(("", name)) => ("/", name),
        Some((dir, name)) => (dir, name),
        None => (".", path),
    }
}

fn join(dir: &str, name: &str) -> String {
    format!("{}/{name}", dir.trim_end_matches('/'))
}

/// `clave=valor;…; nombre` (RFC 3659). `None` para `.`, `..` y lo que no se entienda.
fn mlsx(line: &str) -> Option<RemoteEntry> {
    let (facts, name) = match line.strip_prefix(' ') {
        Some(name) => ("", name),
        None => line.split_once("; ")?,
    };
    let mut entry = RemoteEntry { name: name.to_owned(), is_dir: false, is_link: false, broken: false, size: 0, mtime: 0 };
    for fact in facts.split(';') {
        let Some((key, value)) = fact.split_once('=') else { continue };
        match key.to_ascii_lowercase().as_str() {
            "type" => {
                let kind = value.to_ascii_lowercase();
                match kind.as_str() {
                    "cdir" | "pdir" => return None,
                    "dir" => entry.is_dir = true,
                    k if k == "link" || k.starts_with("os.unix=slink") || k.starts_with("os.unix=symlink") => entry.is_link = true,
                    _ => {}
                }
            }
            "size" | "sizd" => entry.size = value.parse().unwrap_or(0),
            "modify" => {
                entry.mtime = value.get(..14).and_then(|t| chrono::NaiveDateTime::parse_from_str(t, "%Y%m%d%H%M%S").ok()).map_or(0, |t| t.and_utc().timestamp());
            }
            _ => {}
        }
    }
    Some(entry)
}

fn unix_line(line: &str) -> Option<RemoteEntry> {
    let file = ListParser::parse_posix(line).or_else(|_| ListParser::parse_dos(line)).ok()?;
    Some(RemoteEntry {
        name: file.name().to_owned(),
        is_dir: file.is_directory(),
        is_link: file.is_symlink(),
        broken: false,
        size: file.size() as u64,
        mtime: file.modified().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64),
    })
}

/// El nombre tiene que ser de una sola pieza.
fn plain(name: &str) -> bool {
    !(name.is_empty() || name == "." || name == ".." || name.contains('/'))
}

impl Ftp {
    /// Pasa el error a los de siempre; si la conexión ya no vale, lo anota.
    fn failed(&mut self, e: FtpError) -> io::Error {
        match e {
            FtpError::ConnectionError(e) => {
                self.alive = false;
                e
            }
            FtpError::UnexpectedResponse(r) => {
                let text = String::from_utf8_lossy(&r.body).trim().to_owned();
                match r.status.code() {
                    421 => {
                        self.alive = false;
                        io::Error::new(ErrorKind::UnexpectedEof, text)
                    }
                    530 | 532 => io::Error::new(ErrorKind::PermissionDenied, text),
                    _ => io::Error::other(text),
                }
            }
            other => {
                self.alive = false;
                io::Error::other(other.to_string())
            }
        }
    }

    fn lines(&mut self, result: Result<Vec<String>, FtpError>) -> io::Result<Vec<String>> {
        result.map_err(|e| self.failed(e))
    }

    /// Lo que hay en una carpeta, con los enlaces sin seguir.
    fn entries(&mut self, dir: &str) -> io::Result<Vec<RemoteEntry>> {
        let dir = clean(dir)?;
        let found: Vec<RemoteEntry> = if self.mlsd {
            let result = self.stream.mlsd(Some(dir));
            self.lines(result)?.iter().filter_map(|l| mlsx(l)).collect()
        } else {
            self.stream.cwd(dir).map_err(|e| self.failed(e))?;
            // Con `-a` salen también los ocultos; no todos lo admiten.
            let result = self.stream.list(Some("-a")).or_else(|_| self.stream.list(None));
            self.lines(result)?.iter().filter_map(|l| unix_line(l)).collect()
        };
        Ok(found.into_iter().filter(|e| plain(&e.name)).collect())
    }

    /// Un enlace es una carpeta si se puede entrar en él.
    fn follow(&mut self, path: &str, mut e: RemoteEntry) -> RemoteEntry {
        if e.is_link {
            e.is_dir = self.stream.cwd(path).is_ok();
        }
        e
    }

    fn find(&mut self, path: &str) -> io::Result<Option<RemoteEntry>> {
        let path = clean(path)?;
        if path.trim_matches('/').is_empty() {
            return Ok(Some(RemoteEntry { name: String::new(), is_dir: true, is_link: false, broken: false, size: 0, mtime: 0 }));
        }
        let (dir, name) = parent(path);
        if self.mlsd {
            match self.stream.mlst(Some(path)) {
                Ok(line) => return Ok(mlsx(&line).map(|e| RemoteEntry { name: name.to_owned(), ..e })),
                Err(FtpError::UnexpectedResponse(r)) if r.status.code() == 550 => return Ok(None),
                Err(e) => return Err(self.failed(e)),
            }
        }
        match self.entries(dir) {
            Ok(all) => Ok(all.into_iter().find(|e| e.name == name)),
            // Ni la carpeta está.
            Err(_) if self.alive => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn rename_over(&mut self, from: &str, to: &str) -> io::Result<()> {
        self.stream.rename(clean(from)?, clean(to)?).map_err(|e| self.failed(e))
    }
}

impl RemoteFs for Ftp {
    fn alive(&self) -> bool {
        self.alive
    }

    fn home(&mut self) -> io::Result<String> {
        self.stream.pwd().map_err(|e| self.failed(e))
    }

    fn list(&mut self, dir: &str) -> io::Result<Vec<RemoteEntry>> {
        let found = self.entries(dir)?;
        Ok(found.into_iter().map(|e| self.follow(&join(dir, &e.name), e)).collect())
    }

    fn stat(&mut self, path: &str) -> io::Result<Option<RemoteEntry>> {
        // Solo para saber si sigue en pie.
        if path == "." {
            self.stream.noop().map_err(|e| self.failed(e))?;
            return Ok(None);
        }
        Ok(self.find(path)?.map(|e| self.follow(path, e)))
    }

    fn lstat(&mut self, path: &str) -> io::Result<Option<RemoteEntry>> {
        self.find(path)
    }

    fn mkdir(&mut self, path: &str) -> io::Result<()> {
        self.stream.mkdir(clean(path)?).map_err(|e| self.failed(e))
    }

    fn create(&mut self, path: &str) -> io::Result<()> {
        if self.find(path)?.is_some() {
            return Err(ErrorKind::AlreadyExists.into());
        }
        self.upload(&mut io::empty(), path, &mut |_| true)
    }

    fn remove_file(&mut self, path: &str) -> io::Result<()> {
        self.stream.rm(clean(path)?).map_err(|e| self.failed(e))
    }

    fn remove_dir(&mut self, path: &str) -> io::Result<()> {
        self.stream.rmdir(clean(path)?).map_err(|e| self.failed(e))
    }

    fn rename(&mut self, from: &str, to: &str) -> io::Result<()> {
        // Muchos servidores pisan lo que haya.
        if self.find(to)?.is_some() {
            return Err(ErrorKind::AlreadyExists.into());
        }
        self.rename_over(from, to)
    }

    fn replace(&mut self, from: &str, to: &str) -> io::Result<()> {
        let Err(e) = self.rename_over(from, to) else { return Ok(()) };
        if !self.alive || self.find(to)?.is_none() {
            return Err(e);
        }
        // Hay servidores que no dejan renombrar encima: se aparta lo que había y solo se borra
        // cuando lo nuevo ya está en su sitio.
        let aside = format!("{to}.luna-old");
        self.rename_over(to, &aside)?;
        match self.rename_over(from, to) {
            Ok(()) => {
                let _ = self.remove_file(&aside);
                Ok(())
            }
            Err(e) => {
                let _ = self.rename_over(&aside, to);
                Err(e)
            }
        }
    }

    fn download(&mut self, path: &str, to: &mut dyn Write, step: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
        let path = clean(path)?;
        let mut data = self.stream.retr_as_stream(path).map_err(|e| self.failed(e))?;
        let mut buf = vec![0; CHUNK];
        let failed = loop {
            match data.read(&mut buf) {
                Ok(0) => break None,
                Ok(n) => {
                    if let Err(e) = to.write_all(&buf[..n]) {
                        break Some(e);
                    }
                    if !step(n as u64) {
                        break Some(ErrorKind::Interrupted.into());
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => {
                    self.alive = false;
                    break Some(e);
                }
            }
        };
        match failed {
            None => data.finish().map_err(|e| self.failed(e)),
            // Cortar una bajada deja la conversación a medias de maneras que cada servidor
            // cuenta a su modo: se deja esta conexión y para lo siguiente se entra otra vez.
            Some(e) => {
                self.alive = false;
                Err(e)
            }
        }
    }

    fn upload(&mut self, from: &mut dyn Read, path: &str, step: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
        let path = clean(path)?;
        let mut data = self.stream.put_with_stream(path).map_err(|e| self.failed(e))?;
        let mut buf = vec![0; CHUNK];
        let failed = loop {
            match from.read(&mut buf) {
                Ok(0) => break None,
                Ok(n) => {
                    if let Err(e) = data.write_all(&buf[..n]) {
                        break Some(e);
                    }
                    if !step(n as u64) {
                        break Some(ErrorKind::Interrupted.into());
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => break Some(e),
            }
        };
        // Cerrar los datos es lo que le dice al servidor que no hay más; su respuesta se lee
        // siempre, o la siguiente orden recibiría la de esta.
        let finished = data.finish().map_err(|e| self.failed(e));
        match failed {
            Some(e) if e.kind() == ErrorKind::Interrupted => Err(e),
            // Si el servidor dice por qué (disco lleno…), mejor lo suyo.
            Some(e) => Err(finished.err().unwrap_or(e)),
            None => finished,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lineas_de_mlsd() {
        let e = mlsx("type=file;size=12;modify=20261219101112.500;UNIX.mode=0644; nombre; con punto y coma.txt").unwrap();
        assert_eq!((e.name.as_str(), e.size, e.is_dir), ("nombre; con punto y coma.txt", 12, false));
        assert_eq!(e.mtime, 1_797_675_072);
        assert!(mlsx("Type=dir;Modify=20261219101112; carpeta").unwrap().is_dir);
        assert!(mlsx("type=OS.unix=slink:/otro;size=3; enlace").unwrap().is_link);
        assert!(mlsx("type=cdir; /").is_none() && mlsx("type=pdir; ..").is_none());
        assert!(!plain("a/b") && !plain("..") && plain("a b"));
        assert_eq!(parent("/uno/dos"), ("/uno", "dos"));
        assert_eq!(parent("/uno"), ("/", "uno"));
        assert!(clean("a\r\nDELE b").is_err());
    }

    #[test]
    fn lineas_de_list() {
        let e = unix_line("drwxr-xr-x    2 1000     1000         4096 Jan 05  2024 con espacios").unwrap();
        assert_eq!((e.name.as_str(), e.is_dir), ("con espacios", true));
        let e = unix_line("lrwxrwxrwx    1 1000     1000            4 Jan 05  2024 atajo -> destino").unwrap();
        assert_eq!((e.name.as_str(), e.is_link), ("atajo", true));
        let e = unix_line("10-19-20  03:19PM                 403 leeme.txt").unwrap();
        assert_eq!((e.name.as_str(), e.size), ("leeme.txt", 403));
        assert!(unix_line("total 12").is_none());
    }
}
