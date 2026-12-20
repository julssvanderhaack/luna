//! Servidores SFTP, FTP y FTPS: una sola forma de pedirles cosas. Las rutas son las del
//! servidor, absolutas y con `/`.

pub mod askpass;
mod ftp;
pub mod sftp;
pub mod ssh;
pub mod transfer;

use luna_core::remote::{Protocol, Server};
use std::io::{self, Read, Write};
use std::path::PathBuf;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemoteEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_link: bool,
    /// Un enlace que no lleva a ningún sitio.
    pub broken: bool,
    pub size: u64,
    /// Segundos Unix; 0 si el servidor no lo dice.
    pub mtime: i64,
}

pub trait RemoteFs: Send {
    /// ¿Sigue en pie la conexión?
    fn alive(&self) -> bool;
    /// La carpeta de entrada.
    fn home(&mut self) -> io::Result<String>;
    /// Sin `.` ni `..`. Los enlaces dicen lo que hay al otro lado.
    fn list(&mut self, dir: &str) -> io::Result<Vec<RemoteEntry>>;
    /// Siguiendo enlaces; `None` si no existe.
    fn stat(&mut self, path: &str) -> io::Result<Option<RemoteEntry>>;
    /// El propio enlace, sin seguirlo.
    fn lstat(&mut self, path: &str) -> io::Result<Option<RemoteEntry>>;
    fn mkdir(&mut self, path: &str) -> io::Result<()>;
    /// Un archivo vacío; falla si ya hay algo.
    fn create(&mut self, path: &str) -> io::Result<()>;
    fn remove_file(&mut self, path: &str) -> io::Result<()>;
    /// Solo si está vacía.
    fn remove_dir(&mut self, path: &str) -> io::Result<()>;
    /// No pisa: falla si `to` existe.
    fn rename(&mut self, from: &str, to: &str) -> io::Result<()>;
    /// Pone el archivo `from` en el lugar de `to`.
    fn replace(&mut self, from: &str, to: &str) -> io::Result<()>;
    /// `step` recibe los bytes de cada trozo; si devuelve `false` se deja a medias y el error
    /// es `Interrupted`.
    fn download(&mut self, path: &str, to: &mut dyn Write, step: &mut dyn FnMut(u64) -> bool) -> io::Result<()>;
    /// Crea o vacía `path` y escribe en él.
    fn upload(&mut self, from: &mut dyn Read, path: &str, step: &mut dyn FnMut(u64) -> bool) -> io::Result<()>;
}

/// Por qué no se ha podido entrar. La frase la pone la interfaz.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConnectError {
    Auth,
    UnknownHost,
    Refused,
    Timeout,
    /// La clave del servidor no es la que había.
    HostChanged,
    HostRejected,
    NoSftp,
    /// Pide FTPS y el servidor no cifra.
    NoTls,
    NoSsh,
    Cancelled,
    Other(String),
}

/// Contesta a lo que pregunte el servidor (contraseña, clave); `None`: se cancela.
pub type Ask = Box<dyn FnMut(&str) -> Option<String> + Send>;

pub struct Login {
    pub ask: Ask,
    /// El programa que `ssh` ejecuta para preguntar: Luna.
    pub askpass_program: PathBuf,
    /// Opciones de `ssh` de más (en las pruebas).
    pub ssh_args: Vec<String>,
}

pub fn connect(server: &Server, login: Login) -> Result<Box<dyn RemoteFs>, ConnectError> {
    match server.protocol {
        Protocol::Sftp => ssh::connect(server, login),
        Protocol::Ftp | Protocol::Ftps => ftp::connect(server, login.ask),
    }
}

#[cfg(test)]
mod ftp_tests;
#[cfg(test)]
mod tests;
