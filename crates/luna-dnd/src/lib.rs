//! Dragging files between Luna and other programs (DND-01, DND-04).
//!
//! The toolkit tells of files let go over the window on X11, Windows and
//! macOS, but not on Wayland, and cannot start a drag anywhere. This crate
//! fills that in for Wayland, by speaking to the compositor over the
//! window's own connection. On the other systems `listen` gives nothing and
//! the window carries on with what the toolkit gives.
//!
//! It is the only crate of Luna with `unsafe`: two calls, both in
//! `wayland.rs`, that wrap pointers the window library hands out.

use std::path::PathBuf;

mod uri;
#[cfg(target_os = "linux")]
mod wayland;

pub use uri::{parse_uri_list, to_uri_list};

/// What the one who lets go asked for (DND-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Copy,
    Move,
}

/// What happened, in the order it did. Positions are in the window's own
/// units before the zoom of the interface.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Something that can be let go is over the window, here.
    Over { x: f64, y: f64 },
    /// It left without being let go.
    Left,
    /// It was let go. `own` says it is what this window was dragging.
    Dropped {
        paths: Vec<PathBuf>,
        x: f64,
        y: f64,
        action: Action,
        own: bool,
    },
    /// The drag this window started is over, wherever it ended.
    Ended,
}

/// The link to the system's drag and drop.
pub struct Dnd {
    #[cfg(target_os = "linux")]
    inner: wayland::Wayland,
}

impl Dnd {
    /// Hooks up to the display of the window, if it is one this crate knows.
    /// To be called **before the window exists**: Hyprland tells of drags
    /// only to the first data device of a program, and the toolkit's
    /// clipboard makes one. `wake` is called, from another thread, each time
    /// there is something to `poll`.
    pub fn listen(display: &impl raw_window_handle::HasDisplayHandle, wake: impl Fn() + Send + 'static) -> Option<Dnd> {
        #[cfg(target_os = "linux")]
        {
            wayland::Wayland::listen(display, Box::new(wake)).map(|inner| Dnd { inner })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (display, wake);
            None
        }
    }

    /// The window drags start from and are let go on.
    pub fn set_window(&self, window: &impl raw_window_handle::HasWindowHandle) {
        #[cfg(target_os = "linux")]
        self.inner.set_window(window);
        #[cfg(not(target_os = "linux"))]
        let _ = window;
    }

    /// What happened since the last call.
    pub fn poll(&self) -> Vec<Event> {
        #[cfg(target_os = "linux")]
        {
            self.inner.poll()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Vec::new()
        }
    }

    /// Starts dragging these files out, while the button that began it is
    /// still down. `false` when it could not: the window then drags inside
    /// itself as before.
    pub fn start_drag(&self, paths: &[PathBuf]) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.inner.start_drag(paths)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = paths;
            false
        }
    }
}
