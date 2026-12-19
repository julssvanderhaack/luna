//! Drag and drop on Wayland, with `wl_data_device`: over the window's own
//! connection but with an event queue of its own, and a thread. The thread
//! is needed because while something is dragged over the window, the window
//! gets nothing from the mouse and does not redraw, and the compositor wants
//! its answer at once to allow the drop.
//!
//! Taken from Cid's `filedrop.rs` (same author, same licence), which only
//! receives; dragging out is added here.

use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_data_source::{self, WlDataSource};
use wayland_client::protocol::wl_pointer::{self, WlPointer};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};

use crate::{Action, Event};

const URI_LIST: &str = "text/uri-list";
const PLAIN: &str = "text/plain;charset=utf-8";

/// What both the window's thread and this module's thread touch.
#[derive(Default)]
struct Shared {
    /// The serial of the last press of a mouse button on the window: the
    /// compositor asks for it to believe that a drag was really begun.
    press: Option<u32>,
    /// What this window is dragging out, while it does.
    dragging: Option<Vec<PathBuf>>,
    surface: Option<WlSurface>,
}

pub struct Wayland {
    conn: Connection,
    qh: QueueHandle<State>,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    events: Mutex<Receiver<Event>>,
    shared: Arc<Mutex<Shared>>,
}

struct State {
    conn: Connection,
    tx: Sender<Event>,
    wake: Box<dyn Fn() + Send>,
    shared: Arc<Mutex<Shared>>,
    pointer: Option<WlPointer>,
    /// The offers announced that are not yet a drag nor the clipboard, and
    /// whether they carry a list of files.
    pending: Vec<(WlDataOffer, bool)>,
    /// The one of the drag that is over the window.
    drag: Option<(WlDataOffer, bool)>,
    pos: (f64, f64),
    /// What the compositor settled on, of what both sides allow.
    action: Option<Action>,
}

impl State {
    fn tell(&self, event: Event) {
        let _ = self.tx.send(event);
        (self.wake)();
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlDataDeviceManager, ()> for State {
    fn event(_: &mut Self, _: &WlDataDeviceManager, _: <WlDataDeviceManager as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(state: &mut Self, seat: &wl_seat::WlSeat, event: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        // A pointer of our own, only to learn the serial of each press.
        // Asking for one on a seat without a mouse is an error that would
        // close the whole connection, so it waits for the seat to say.
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            let has = caps.contains(wl_seat::Capability::Pointer);
            if has && state.pointer.is_none() {
                state.pointer = Some(seat.get_pointer(qh, ()));
            } else if !has {
                if let Some(pointer) = state.pointer.take() {
                    if pointer.version() >= 3 {
                        pointer.release();
                    }
                }
            }
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(state: &mut Self, _: &WlPointer, event: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_pointer::Event::Button {
            serial,
            state: WEnum::Value(pressed),
            ..
        } = event
        {
            let mut shared = state.shared.lock().unwrap();
            shared.press = (pressed == wl_pointer::ButtonState::Pressed).then_some(serial);
        }
    }
}

impl Dispatch<WlDataOffer, ()> for State {
    fn event(state: &mut Self, offer: &WlDataOffer, event: wl_data_offer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_data_offer::Event::Offer { mime_type } => {
                if mime_type == URI_LIST {
                    if let Some(p) = state.pending.iter_mut().find(|(o, _)| o == offer) {
                        p.1 = true;
                    }
                }
            }
            wl_data_offer::Event::Action {
                dnd_action: WEnum::Value(action),
            } if state.drag.as_ref().is_some_and(|(o, _)| o == offer) => {
                state.action = if action.contains(DndAction::Move) {
                    Some(Action::Move)
                } else if action.contains(DndAction::Copy) {
                    Some(Action::Copy)
                } else {
                    None
                };
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(state: &mut Self, _: &WlDataDevice, event: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_data_device::Event::DataOffer { id } => state.pending.push((id, false)),
            // The clipboard is not this module's business.
            wl_data_device::Event::Selection { id: Some(id) } => {
                state.pending.retain(|(o, _)| *o != id);
                id.destroy();
            }
            wl_data_device::Event::Enter { serial, x, y, id, .. } => {
                if let Some((old, _)) = state.drag.take() {
                    old.destroy();
                }
                state.action = None;
                state.pos = (x, y);
                let Some(id) = id else { return };
                let files = state.pending.iter().find(|(o, _)| *o == id).is_some_and(|(_, f)| *f);
                state.pending.retain(|(o, _)| *o != id);
                if files {
                    id.accept(serial, Some(URI_LIST.to_string()));
                    if id.version() >= 3 {
                        // DND-05: moving is what Luna does unless told otherwise.
                        id.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move);
                    }
                    state.tell(Event::Over { x, y });
                } else {
                    id.accept(serial, None);
                }
                state.drag = Some((id, files));
                let _ = state.conn.flush();
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                state.pos = (x, y);
                if state.drag.as_ref().is_some_and(|d| d.1) {
                    state.tell(Event::Over { x, y });
                }
            }
            wl_data_device::Event::Leave => {
                if let Some((offer, files)) = state.drag.take() {
                    offer.destroy();
                    if files {
                        state.tell(Event::Left);
                    }
                }
            }
            wl_data_device::Event::Drop => {
                let Some((offer, files)) = state.drag.take() else { return };
                if files {
                    // What this very window drags is not read through the
                    // pipe: the one who would write it is this same thread.
                    let own = state.shared.lock().unwrap().dragging.clone();
                    let (paths, own) = match own {
                        Some(paths) => (paths, true),
                        None => (crate::parse_uri_list(&receive(&state.conn, &offer)), false),
                    };
                    if offer.version() >= 3 && state.action.is_some() {
                        offer.finish();
                    }
                    let (x, y) = state.pos;
                    let action = state.action.unwrap_or(Action::Copy);
                    if paths.is_empty() {
                        state.tell(Event::Left);
                    } else {
                        state.tell(Event::Dropped { paths, x, y, action, own });
                    }
                }
                offer.destroy();
                let _ = state.conn.flush();
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<WlDataSource, ()> for State {
    fn event(state: &mut Self, source: &WlDataSource, event: wl_data_source::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let paths = state.shared.lock().unwrap().dragging.clone().unwrap_or_default();
                let text = if mime_type == URI_LIST {
                    crate::to_uri_list(&paths)
                } else {
                    paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n")
                };
                // In a thread of its own: the one who reads may be slow, or
                // never read at all.
                std::thread::spawn(move || {
                    let _ = std::fs::File::from(fd).write_all(text.as_bytes());
                });
            }
            // Let go on nothing that takes it, or taken and finished.
            wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished => {
                source.destroy();
                state.shared.lock().unwrap().dragging = None;
                let _ = state.conn.flush();
                state.tell(Event::Ended);
            }
            _ => {}
        }
    }
}

/// Asks for the list of files of what was let go and reads it whole.
fn receive(conn: &Connection, offer: &WlDataOffer) -> String {
    let Ok((mut reader, writer)) = std::io::pipe() else { return String::new() };
    offer.receive(URI_LIST.to_string(), writer.as_fd());
    drop(writer); // the other end is now only the dragger's
    let _ = conn.flush();
    let mut bytes = Vec::new();
    let _ = reader.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

impl Wayland {
    pub fn listen(display: &impl raw_window_handle::HasDisplayHandle, wake: Box<dyn Fn() + Send>) -> Option<Wayland> {
        let RawDisplayHandle::Wayland(handle) = display.display_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the pointer is the `wl_display` of the window library's
        // live connection, which it hands out for this very use, and that
        // connection outlives this one: the thread below stops using it as
        // soon as it reports an error, and never closes it (`Backend` made
        // this way does not own the display).
        let backend = unsafe { Backend::from_foreign_display(handle.display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, mut queue) = registry_queue_init::<State>(&conn).ok()?;
        let qh = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=5, ()).ok()?;
        let manager: WlDataDeviceManager = globals.bind(&qh, 1..=3, ()).ok()?;
        let device = manager.get_data_device(&seat, &qh, ());
        let (tx, rx) = channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let mut state = State {
            conn: conn.clone(),
            tx,
            wake,
            shared: shared.clone(),
            pointer: None,
            pending: Vec::new(),
            drag: None,
            pos: (0.0, 0.0),
            action: None,
        };
        queue.roundtrip(&mut state).ok()?;
        std::thread::Builder::new()
            .name("luna-arrastre".into())
            .spawn(move || {
                let keep = seat;
                while queue.blocking_dispatch(&mut state).is_ok() {}
                // The connection is closed (the program is leaving): to drop
                // the objects now would be to use a connection that is gone.
                std::mem::forget((keep, queue, state));
                loop {
                    std::thread::park();
                }
            })
            .ok()?;
        Some(Wayland {
            conn,
            qh,
            manager,
            device,
            events: Mutex::new(rx),
            shared,
        })
    }

    pub fn set_window(&self, window: &impl raw_window_handle::HasWindowHandle) {
        let Ok(handle) = window.window_handle() else { return };
        let RawWindowHandle::Wayland(handle) = handle.as_raw() else { return };
        // SAFETY: the pointer is the live `wl_surface` of the window, of
        // this same connection, handed out by the window library. The proxy
        // made from it is only named in a request; it is never destroyed
        // here, and the window lives as long as the program.
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), handle.surface.as_ptr().cast()) };
        if let Some(surface) = id.ok().and_then(|id| WlSurface::from_id(&self.conn, id).ok()) {
            self.shared.lock().unwrap().surface = Some(surface);
        }
    }

    pub fn poll(&self) -> Vec<Event> {
        self.events.lock().unwrap().try_iter().collect()
    }

    pub fn start_drag(&self, paths: &[PathBuf]) -> bool {
        let mut shared = self.shared.lock().unwrap();
        let (Some(serial), Some(surface)) = (shared.press, shared.surface.clone()) else {
            return false;
        };
        if paths.is_empty() || shared.dragging.is_some() {
            return false;
        }
        let source = self.manager.create_data_source(&self.qh, ());
        source.offer(URI_LIST.to_string());
        source.offer(PLAIN.to_string());
        source.offer("text/plain".to_string());
        if source.version() >= 3 {
            source.set_actions(DndAction::Copy | DndAction::Move);
        }
        self.device.start_drag(Some(&source), &surface, None, serial);
        shared.dragging = Some(paths.to_vec());
        shared.press = None;
        self.conn.flush().is_ok()
    }
}
