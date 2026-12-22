//! Núcleo de Luna: todo lo que no es interfaz (REQUISITOS-RUST B.1).
//!
//! ARQ-03: la interfaz pide cosas y recibe datos; aquí no hay colores, widgets ni
//! textos con formato. ARQ-04: los errores son valores; la frase la compone la interfaz
//! (salvo los textos de error ya definidos por la especificación, que se traducen con `i18n`).

pub mod bg;
pub mod collate;
pub mod entry;
pub mod expiry;
pub mod format;
pub mod i18n;
pub mod ini;
pub mod inside;
pub mod mime;
pub mod names;
pub mod ops;
pub mod places;
pub mod remote;
pub mod search;
pub mod settings;
pub mod undo;
pub mod view;
pub mod watch;

pub use entry::{Entry, ListError};
pub use places::Location;
pub use settings::Settings;

/// La versión, como se enseña. Cargo solo admite tres números: el cuarto va detrás de un `+`.
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").replace('+', ".")
}
