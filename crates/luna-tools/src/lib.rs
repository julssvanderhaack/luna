//! Las herramientas de Luna, sin nada de dibujo: renombrar en lote (REN), buscar duplicados
//! (DUP), comparar dos carpetas (CMP) y las acciones propias (ACT). Cada una guarda lo que
//! enseña su ventana, que pinta `luna-ui`; lo pesado va en hilos propios que la despiertan.

pub mod actions;
pub mod compare;
pub mod dupes;
pub mod rename;

mod common;

pub use common::{date_text, size_text};

/// Tamaños en KiB, MiB… (`view/sizeIEC`). La interfaz lo fija al arrancar y al cambiar el ajuste.
pub fn set_size_iec(iec: bool) {
    common::SIZE_IEC.store(iec, std::sync::atomic::Ordering::Relaxed);
}
