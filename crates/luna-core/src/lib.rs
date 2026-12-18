//! Luna's core: everything that does not draw and does not depend on one
//! operating system. Requirement ids (MOD-40, SET-01…) refer to
//! docs/REQUISITOS-RUST.md; docs/RUST-PLAN.md lists where the code follows
//! Luna 1.5.1 instead of that document.

pub mod entry;
pub mod filter;
pub mod format;
pub mod i18n;
pub mod jobs;
pub mod kind;
pub mod ops;
pub mod select;
pub mod settings;
pub mod sort;
pub mod theme;
mod themes_base16;
pub mod undo;

pub use entry::{count_items, list_dir, Entry};
pub use i18n::Lang;
pub use theme::{Rgb, Theme};
