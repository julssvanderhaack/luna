//! Thumbnails, the preview of the space bar and the media facts of the status bar (THB, PRV, CLP, STA-04, 05).
//!
//! Part of `App` (see `app.rs`): what this file keeps is in [`State`], what
//! it does later in the frame is an [`Act`], and the window calls the
//! `ui_media_*` functions below at the places their names say.

use super::*;

/// What this part of the window remembers (`App::ui_media`).
#[derive(Default)]
pub(super) struct State {}

/// What was asked for while drawing, done at the end of the frame.
pub(super) enum Act {}

impl App {
    /// At the end of the frame, for each act asked for.
    pub(super) fn ui_media_act(&mut self, _ctx: &egui::Context, act: Act) {
        match act {}
    }

    /// At the start of each frame: what worker threads have sent.
    pub(super) fn ui_media_poll(&mut self, _ctx: &egui::Context) {}

    /// Before the keys of the window. `true` when a dialog of this file is
    /// open and the keys are its own.
    pub(super) fn ui_media_keys(&mut self, _ctx: &egui::Context) -> bool {
        false
    }

    /// Rows for the menu of the selection; `e` is the item under the pointer.
    pub(super) fn ui_media_item_menu(&mut self, _ui: &mut egui::Ui, _e: &Entry) {}

    /// Rows for the menu of the folder's empty space.
    pub(super) fn ui_media_folder_menu(&mut self, _ui: &mut egui::Ui) {}

    /// The dialogs and windows of this file, over the rest.
    pub(super) fn ui_media_windows(&mut self, _ctx: &egui::Context) {}
}
