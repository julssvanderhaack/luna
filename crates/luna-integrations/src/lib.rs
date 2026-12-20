//! Integraciones: comprimidos (ARC), cifrado con GnuPG (GPG), git (GIT) e imágenes (PAN-93).
//!
//! Nada de aquí dibuja. Las funciones que tardan se llaman desde hilos de fondo, y se pueden
//! parar. Las herramientas externas se buscan una vez; si faltan, `available()` da `false` y la
//! interfaz no muestra la función (WIN32-52). Los procesos se lanzan sin ventana de consola
//! (`luna_platform::hidden_command`).

pub mod archive;
pub mod doctext;
pub mod git;
pub mod gpg;
pub mod images;
pub mod media;
pub mod video;
pub mod office;
pub mod remote;
pub mod text;
pub mod thumbs;
pub mod tree;
pub mod zoxide;

mod exec;
mod links;
mod tarball;
