//! Luna's core: everything that does not draw and does not depend on one
//! operating system. Requirement ids (MOD-40, SET-01…) refer to
//! docs/REQUISITOS-RUST.md; docs/RUST-PLAN.md lists where the code follows
//! Luna 1.5.1 instead of that document.

pub mod actions;
pub mod admin;
pub mod archive;
pub mod batch;
pub mod chooser;
pub mod compare;
pub mod discovery;
pub mod dupes;
pub mod entry;
pub mod filter;
pub mod format;
pub mod git;
pub mod gitmenu;
pub mod gpg;
pub mod group;
pub mod i18n;
pub mod i18n_errors;
mod i18n_tools;
mod i18n_ui_admin;
mod i18n_ui_chooser;
mod i18n_ui_media;
mod i18n_ui_open;
mod i18n_ui_places;
mod i18n_ui_remote;
mod i18n_ui_search;
mod i18n_ui_term;
mod i18n_ui_tools;
pub mod icon_style;
pub mod images;
pub mod jobs;
pub mod jump;
pub mod kind;
pub mod marks;
pub mod mime;
pub mod ops;
pub mod proc;
pub mod recent;
pub mod remote;
pub mod search;
pub mod select;
pub mod setkeys;
pub mod settings;
pub mod sort;
pub mod theme;
mod themes_base16;
pub mod ui_font;
pub mod undo;
pub mod virt;

pub use entry::{count_items, list_dir, Entry};
pub use i18n::Lang;
pub use theme::{Rgb, Theme};
