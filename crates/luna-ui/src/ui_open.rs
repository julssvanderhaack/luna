//! «Abrir con…», programs and scripts, Properties, and the rest of the item and folder menus (APP, PAN-23, PRO, MNU).
//!
//! Part of `App` (see `app.rs`): what this file keeps is in [`State`], what
//! it does later in the frame is an [`Act`], and the window calls the
//! `ui_open_*` functions below at the places their names say.

use super::*;

/// What this part of the window remembers (`App::ui_open`).
#[derive(Default)]
pub(super) struct State {}

/// What was asked for while drawing, done at the end of the frame.
pub(super) enum Act {}

impl App {
    /// At the end of the frame, for each act asked for.
    pub(super) fn ui_open_act(&mut self, _ctx: &egui::Context, act: Act) {
        match act {}
    }

    /// At the start of each frame: what worker threads have sent.
    pub(super) fn ui_open_poll(&mut self, _ctx: &egui::Context) {}

    /// Before the keys of the window. `true` when a dialog of this file is
    /// open and the keys are its own.
    pub(super) fn ui_open_keys(&mut self, _ctx: &egui::Context) -> bool {
        false
    }

    /// Rows for the menu of the selection; `e` is the item under the pointer.
    pub(super) fn ui_open_item_menu(&mut self, _ui: &mut egui::Ui, _e: &Entry) {}

    /// Rows for the menu of the folder's empty space.
    pub(super) fn ui_open_folder_menu(&mut self, _ui: &mut egui::Ui) {}

    /// The dialogs and windows of this file, over the rest.
    pub(super) fn ui_open_windows(&mut self, _ctx: &egui::Context) {}
}
