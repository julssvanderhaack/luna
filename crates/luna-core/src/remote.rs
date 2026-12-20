//! Direcciones SMB y servidores recientes. Las credenciales las gestiona Windows.

use crate::ini::Ini;
use crate::names::validate;
use crate::places::same_path;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

const RECENT: &str = "red/recientes";
const MAX_RECENT: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SmbAddress {
    share: PathBuf,
    path: PathBuf,
}

impl SmbAddress {
    /// Una dirección de red en la barra de ruta. Acepta nombres sin prefijo en el diálogo.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (body, uri) = match text.split_once("://") {
            Some((scheme, body)) if scheme.eq_ignore_ascii_case("smb") => (body, true),
            Some(_) => return None,
            None => (without_unc_prefix(text).unwrap_or(text), false),
        };
        let mut parts = body.split(['/', '\\']);
        // El servidor es el único componente que va directo a Windows como nombre de equipo.
        // Una URI con usuario, contraseña, puerto u otros delimitadores no es una ruta UNC.
        let host = parts.next().filter(|h| valid_host(h))?;
        let name = component(parts.next()?, uri)?;
        validate(&name).ok()?;
        let share = PathBuf::from(format!(r"\\{host}\{name}"));
        let mut path = share.clone();
        let mut depth = 0;
        for part in parts.filter(|p| !p.is_empty()) {
            let name = component(part, uri)?;
            match name.as_str() {
                "." => {}
                ".." if depth > 0 => {
                    path.pop();
                    depth -= 1;
                }
                _ => {
                    validate(&name).ok()?;
                    path.push(name);
                    depth += 1;
                }
            }
        }
        Some(Self { share, path })
    }

    /// Reconoce rutas UNC reales. WSL conserva su propia navegación.
    pub fn from_unc(path: &Path) -> Option<Self> {
        let text = path.to_str()?;
        without_unc_prefix(text)?;
        if luna_platform::wsl_split(path).is_some() {
            return None;
        }
        Self::parse(text)
    }

    pub fn share(&self) -> &Path {
        &self.share
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

pub fn is_server_uri(text: &str) -> bool {
    text.split_once("://").is_some_and(|(scheme, _)| {
        ["smb", "sftp", "ssh", "ftp", "ftps", "nfs"].iter().any(|kind| scheme.eq_ignore_ascii_case(kind))
    })
}

fn without_unc_prefix(text: &str) -> Option<&str> {
    if text.get(..8).is_some_and(|p| p.eq_ignore_ascii_case(r"\\?\UNC\")) {
        return text.get(8..);
    }
    text.strip_prefix(r"\\").or_else(|| text.strip_prefix("//"))
}

fn valid_host(host: &str) -> bool {
    host.chars().any(char::is_alphanumeric)
        && host.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn component(text: &str, uri: bool) -> Option<String> {
    if !uri {
        return Some(text.to_owned());
    }
    if text.contains(['?', '#']) {
        return None;
    }
    let mut bytes = text.bytes();
    let mut out = Vec::with_capacity(text.len());
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)? as u8;
            let low = char::from(bytes.next()?).to_digit(16)? as u8;
            out.push(high * 16 + low);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

pub fn recent(config: &Path) -> Vec<SmbAddress> {
    addresses(&Ini::load(&config.join("red.conf")))
}

fn addresses(ini: &Ini) -> Vec<SmbAddress> {
    ini.get_list(RECENT)
        .iter()
        .filter_map(|s| SmbAddress::from_unc(Path::new(s)))
        .take(MAX_RECENT)
        .collect()
}

/// Guarda solo la dirección. El candado cubre la lectura y escritura entre ventanas.
pub fn remember(config: &Path, address: &SmbAddress) -> io::Result<()> {
    update(config, |ini| {
        let paths = std::iter::once(address.path().to_string_lossy().into_owned())
            .chain(addresses(ini).into_iter().filter(|a| !same_path(a.path(), address.path()))
                .map(|a| a.path().to_string_lossy().into_owned()))
            .take(MAX_RECENT)
            .collect::<Vec<_>>();
        ini.set_list(RECENT, &paths);
    })
}

// ---------------------------------------------------------------------------
// Servidores SFTP, FTP y FTPS. Se navegan dentro de Luna y cada archivo tiene como «ruta»
// su dirección: `sftp://usuario@equipo:2222/home/usuario/notas.txt`.

const SERVERS: &str = "red/servidores";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Protocol {
    Sftp,
    Ftp,
    /// FTP con TLS explícito (`AUTH TLS`).
    Ftps,
}

impl Protocol {
    pub fn scheme(self) -> &'static str {
        match self {
            Protocol::Sftp => "sftp",
            Protocol::Ftp => "ftp",
            Protocol::Ftps => "ftps",
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            Protocol::Sftp => 22,
            Protocol::Ftp | Protocol::Ftps => 21,
        }
    }

    fn from_scheme(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "sftp" | "ssh" => Some(Protocol::Sftp),
            "ftp" => Some(Protocol::Ftp),
            "ftps" => Some(Protocol::Ftps),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Server {
    pub protocol: Protocol,
    /// Vacío: el que diga la configuración de SSH, o anónimo en FTP.
    pub user: String,
    /// Nombre o dirección, en minúsculas y sin corchetes.
    pub host: String,
    pub port: u16,
}

impl Server {
    /// `None` si el usuario o el equipo tienen caracteres que no deben llegar a la orden
    /// de conexión (un `-` delante sería una opción de `ssh`).
    pub fn new(protocol: Protocol, user: &str, host: &str, port: Option<u16>) -> Option<Self> {
        let host = host.trim_start_matches('[').trim_end_matches(']').to_lowercase();
        let port = port.unwrap_or(protocol.default_port());
        let fine_host = !host.starts_with('-')
            && host.chars().any(char::is_alphanumeric)
            && host.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '%'));
        let fine_user = !user.starts_with('-') && user.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '@' | '+' | '$' | '\\'));
        (fine_host && fine_user && port != 0).then(|| Server { protocol, user: user.to_owned(), host, port })
    }

    /// `usuario@equipo:puerto`, como se escribe en la dirección.
    pub fn authority(&self) -> String {
        let mut s = String::new();
        if !self.user.is_empty() {
            s.push_str(&self.user.replace('%', "%25").replace('@', "%40").replace('\\', "%5C"));
            s.push('@');
        }
        if self.host.contains(':') {
            s.push_str(&format!("[{}]", self.host));
        } else {
            s.push_str(&self.host);
        }
        if self.port != self.protocol.default_port() {
            s.push_str(&format!(":{}", self.port));
        }
        s
    }
}

/// Una carpeta o un archivo de un servidor.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct RemoteLocation {
    pub server: Server,
    /// Absoluta y con `/`. Vacía: la carpeta de entrada, que solo sabe el servidor.
    pub path: String,
}

impl RemoteLocation {
    pub fn new(server: Server, path: &str) -> Self {
        Self { server, path: clean(path) }
    }

    /// Una dirección `sftp://`, `ssh://`, `ftp://` o `ftps://`. Con contraseña dentro no vale:
    /// las contraseñas se piden y no se guardan.
    pub fn parse(text: &str) -> Option<Self> {
        let (scheme, rest) = text.trim().split_once("://")?;
        let protocol = Protocol::from_scheme(scheme)?;
        let (authority, path) = match rest.find('/') {
            Some(i) => rest.split_at(i),
            None => (rest, ""),
        };
        let (user, address) = match authority.rsplit_once('@') {
            Some((user, address)) if !user.contains(':') => (unescape(user)?, address),
            Some(_) => return None,
            None => (String::new(), authority),
        };
        let (host, port) = match address.strip_prefix('[') {
            Some(v6) => {
                let (host, after) = v6.split_once(']')?;
                match after.strip_prefix(':') {
                    Some(p) => (host, Some(p)),
                    None if after.is_empty() => (host, None),
                    None => return None,
                }
            }
            None => match address.split_once(':') {
                Some((host, p)) => (host, Some(p)),
                None => (address, None),
            },
        };
        let port = match port {
            Some(p) => Some(p.parse().ok()?),
            None => None,
        };
        let server = Server::new(protocol, &user, host, port)?;
        Some(Self::new(server, &unescape(path)?))
    }

    pub fn uri(&self) -> String {
        format!("{}://{}{}", self.server.protocol.scheme(), self.server.authority(), escape(&self.path))
    }

    pub fn to_path(&self) -> PathBuf {
        PathBuf::from(self.uri())
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        Self::parse(path.to_str()?)
    }

    /// El último tramo de la ruta, o nada en la raíz.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or("")
    }

    pub fn parent(&self) -> Option<Self> {
        let (up, _) = self.path.rsplit_once('/')?;
        (self.path != "/").then(|| Self { server: self.server.clone(), path: if up.is_empty() { "/".into() } else { up.into() } })
    }

    pub fn join(&self, name: &str) -> Self {
        Self::new(self.server.clone(), &format!("{}/{name}", self.path.trim_end_matches('/')))
    }
}

/// ¿Es la «ruta» de algo que está en un servidor, y no en un disco?
pub fn is_remote_path(path: &Path) -> bool {
    path.to_str().is_some_and(|s| ["sftp://", "ftp://", "ftps://"].iter().any(|p| s.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p))))
}

/// Sin `//`, `.` ni `..`, y sin `/` al final salvo la raíz.
fn clean(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    format!("/{}", parts.join("/"))
}

/// Solo se escapa lo que rompería la «ruta»: `%`, la barra invertida (separa en Windows) y
/// los caracteres de control. Lo demás queda legible.
fn escape(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        if c == '%' || c == '\\' || c.is_ascii_control() {
            out.push_str(&format!("%{:02X}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// Deshace [`escape`]. Un `%` que no va seguido de dos cifras se queda como está, para poder
/// escribir a mano una carpeta que lo lleve.
fn unescape(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: Option<&u8>| b.and_then(|b| char::from(*b).to_digit(16));
        match (bytes[i], hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok().filter(|s| !s.contains('\0'))
}

pub fn recent_servers(config: &Path) -> Vec<RemoteLocation> {
    servers(&Ini::load(&config.join("red.conf")))
}

fn servers(ini: &Ini) -> Vec<RemoteLocation> {
    ini.get_list(SERVERS).iter().filter_map(|s| RemoteLocation::parse(s)).take(MAX_RECENT).collect()
}

pub fn remember_server(config: &Path, address: &RemoteLocation) -> io::Result<()> {
    update(config, |ini| {
        let list = std::iter::once(address.uri())
            .chain(servers(ini).into_iter().filter(|a| a != address).map(|a| a.uri()))
            .take(MAX_RECENT)
            .collect::<Vec<_>>();
        ini.set_list(SERVERS, &list);
    })
}

/// Cambia `red.conf` con el candado cogido: varias ventanas lo comparten.
fn update(config: &Path, change: impl FnOnce(&mut Ini)) -> io::Result<()> {
    fs::create_dir_all(config)?;
    let lock = OpenOptions::new().create(true).truncate(false).write(true).open(config.join("red.lock"))?;
    lock.lock()?;
    let path = config.join("red.conf");
    let mut ini = Ini::load(&path);
    change(&mut ini);
    ini.save(&path)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn separa_el_recurso_de_la_carpeta() {
        let address = SmbAddress::parse("smb://nas.local/archivo/mi%20carpeta/%C3%B1").unwrap();
        assert_eq!(address.share(), Path::new(r"\\nas.local\archivo"));
        assert_eq!(address.path(), Path::new(r"\\nas.local\archivo\mi carpeta\ñ"));
        assert_eq!(SmbAddress::from_unc(Path::new(r"\\?\UNC\nas.local\archivo\mi carpeta\ñ")), Some(address));
    }

    #[test]
    fn no_acepta_credenciales_ni_rutas_fuera_del_recurso() {
        for invalid in [
            "smb://usuario:clave@nas/recurso",
            "smb://usuario%40nas/recurso",
            "smb://nas/recurso/%2e%2e/fuera",
            "smb://nas/recurso/a%2Fb",
            "smb://nas/recurso/a%00b",
            r"\\.\C:\carpeta",
        ] {
            assert!(SmbAddress::parse(invalid).is_none());
        }
        assert!(SmbAddress::from_unc(Path::new(r"\\wsl.localhost\Ubuntu\home")).is_none());
    }

    #[test]
    fn recientes_conserva_las_direcciones_guardadas_desde_otra_ventana() {
        let config = tempfile::tempdir().unwrap();
        let a = SmbAddress::parse(r"\\nas\documentos").unwrap();
        let b = SmbAddress::parse(r"\\nas\fotos").unwrap();
        remember(config.path(), &a).unwrap();
        remember(config.path(), &b).unwrap();
        remember(config.path(), &a).unwrap();
        assert_eq!(recent(config.path()), [a, b]);
    }

    #[test]
    fn direcciones_de_servidor_ida_y_vuelta() {
        let a = RemoteLocation::parse("SFTP://ana@NAS.local:2222/home/ana/mis%20cosas/../fotos/").unwrap();
        assert_eq!(a.server, Server::new(Protocol::Sftp, "ana", "nas.local", Some(2222)).unwrap());
        assert_eq!(a.path, "/home/ana/fotos");
        assert_eq!(a.uri(), "sftp://ana@nas.local:2222/home/ana/fotos");
        assert_eq!(a.name(), "fotos");
        assert_eq!(RemoteLocation::from_path(&a.to_path()), Some(a.clone()));
        // `ssh://` es lo mismo, y el puerto de siempre no se escribe.
        assert_eq!(RemoteLocation::parse("ssh://nas:22").unwrap().uri(), "sftp://nas");
        assert_eq!(RemoteLocation::parse("ftp://[::1]:2121/a").unwrap().uri(), "ftp://[::1]:2121/a");
        // Lo que rompería la ruta en Windows va escapado y vuelve igual.
        let raro = a.join(r"100% raro\de verdad");
        assert_eq!(raro.uri(), "sftp://ana@nas.local:2222/home/ana/fotos/100%25 raro%5Cde verdad");
        assert_eq!(RemoteLocation::parse(&raro.uri()), Some(raro.clone()));
        assert_eq!(raro.name(), r"100% raro\de verdad");
        let domain = RemoteLocation::parse(r"sftp://casa%5Cana@equipo/").unwrap();
        assert_eq!(domain.server.user, r"casa\ana");
        assert_eq!(RemoteLocation::parse(&domain.uri()), Some(domain));
    }

    #[test]
    fn subir_por_una_direccion() {
        let a = RemoteLocation::parse("sftp://nas/a/b").unwrap();
        let up = a.parent().unwrap();
        assert_eq!(up.uri(), "sftp://nas/a");
        assert_eq!(up.parent().unwrap().uri(), "sftp://nas/");
        assert_eq!(up.parent().unwrap().parent(), None);
        assert_eq!(RemoteLocation::parse("sftp://nas").unwrap().parent(), None);
    }

    #[test]
    fn una_direccion_no_puede_colar_opciones_ni_contrasenas() {
        for invalid in [
            "sftp://-oProxyCommand=calc@nas/",
            "sftp://-oProxyCommand=calc/",
            "sftp://ana:clave@nas/",
            "sftp://ana@-nas/",
            "sftp://a;calc@nas/",
            "sftp://`calc`@nas/",
            "sftp://nas na/",
            "sftp://nas:0/",
            "sftp://nas:99999/",
            "sftp://[::1]x/",
            "sftp://",
            "smb://nas/recurso",
            r"C:\carpeta",
        ] {
            assert_eq!(RemoteLocation::parse(invalid), None, "{invalid}");
        }
        assert!(is_remote_path(Path::new("ftps://nas/a")));
        assert!(!is_remote_path(Path::new(r"\\nas\recurso")));
        assert!(!is_remote_path(Path::new("ñandú")));
    }

    #[test]
    fn los_servidores_recientes_no_repiten() {
        let config = tempfile::tempdir().unwrap();
        let a = RemoteLocation::parse("sftp://ana@nas/home/ana").unwrap();
        let b = RemoteLocation::parse("ftp://viejo/pub").unwrap();
        for x in [&a, &b, &a] {
            remember_server(config.path(), x).unwrap();
        }
        remember(config.path(), &SmbAddress::parse(r"\\nas\documentos").unwrap()).unwrap();
        assert_eq!(recent_servers(config.path()), [a, b]);
        assert_eq!(recent(config.path()).len(), 1);
    }
}
