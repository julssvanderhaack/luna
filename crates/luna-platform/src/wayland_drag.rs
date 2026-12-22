//! Arrastre de rutas a través de wl_data_device, en la conexión de la ventana.

use crate::linux_clipboard::{parse_uris, uri_list_payload, uris, URI_LIST};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{
    mpsc::{self, Receiver, TryRecvError},
    Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use wayland_client::backend::{Backend, ObjectId, ReadEventsGuard, WaylandError};
use wayland_client::protocol::{
    wl_buffer::WlBuffer,
    wl_compositor::WlCompositor,
    wl_data_device::{self, WlDataDevice},
    wl_data_device_manager::{DndAction, WlDataDeviceManager},
    wl_data_offer::{self, WlDataOffer},
    wl_data_source::{self, WlDataSource},
    wl_pointer::{self, WlPointer},
    wl_registry::{self, WlRegistry},
    wl_seat::{self, Capability, WlSeat},
    wl_shm::{self, WlShm},
    wl_shm_pool::WlShmPool,
    wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};

const LUNA_DRAG: &str = "application/x-luna-file-drag";
const PAYLOAD_LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Default)]
struct Seat {
    name: u32,
    seat: Option<WlSeat>,
    pointer: Option<WlPointer>,
    device: Option<WlDataDevice>,
    over_window: bool,
    pressed: Option<u32>,
}

impl Seat {
    fn release(&mut self) {
        if let Some(pointer) = self.pointer.take() {
            pointer.release();
        }
        if let Some(device) = self.device.take() {
            device.release();
        }
        if let Some(seat) = self.seat.take() {
            seat.release();
        }
    }
}

struct Offer {
    proxy: WlDataOffer,
    uri_list: bool,
    luna: bool,
    action: DndAction,
}

struct Hover {
    offer: Offer,
    position: (f32, f32),
    internal: bool,
}

struct Transfer {
    hover: Hover,
    data: Receiver<Option<Vec<PathBuf>>>,
}

pub struct DroppedPaths {
    pub paths: Vec<PathBuf>,
    pub position: (f32, f32),
    pub internal: bool,
}

struct DragIcon {
    surface: WlSurface,
    buffer: WlBuffer,
}

impl DragIcon {
    fn new(state: &State, qh: &QueueHandle<State>, folder: bool, color: [u8; 3]) -> Option<Self> {
        let shm = state.shm.as_ref()?;
        let compositor = state.compositor.as_ref()?;
        const SIZE: i32 = 48;
        let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let body = if folder {
                    (8..43).contains(&x) && (15..39).contains(&y)
                } else {
                    (12..39).contains(&x) && (8..43).contains(&y) && (x < 30 || y >= x - 22)
                };
                let tab = folder && (8..26).contains(&x) && (10..15).contains(&y);
                let pixel = if body || tab {
                    let [r, g, b] = color.map(|c| if tab { c.saturating_sub(24) } else { c });
                    u32::from_be_bytes([255, r, g, b])
                } else {
                    0
                };
                pixels.extend(pixel.to_ne_bytes());
            }
        }
        let fd =
            rustix::fs::memfd_create("luna-drag-icon", rustix::fs::MemfdFlags::CLOEXEC).ok()?;
        let mut file = File::from(fd);
        file.write_all(&pixels).ok()?;
        let pool = shm.create_pool(file.as_fd(), pixels.len() as i32, qh, ());
        let buffer = pool.create_buffer(0, SIZE, SIZE, SIZE * 4, wl_shm::Format::Argb8888, qh, ());
        pool.destroy();
        let surface = compositor.create_surface(qh, ());
        Some(Self { surface, buffer })
    }

    fn show(&self) {
        self.surface.attach(Some(&self.buffer), 0, 0);
        self.surface.damage(0, 0, 48, 48);
        self.surface.commit();
    }
}

impl Drop for DragIcon {
    fn drop(&mut self) {
        self.surface.destroy();
        self.buffer.destroy();
    }
}

struct State {
    surface: WlSurface,
    manager: Option<WlDataDeviceManager>,
    compositor: Option<WlCompositor>,
    shm: Option<WlShm>,
    icon: Option<DragIcon>,
    seats: Vec<Seat>,
    source: Option<(WlDataSource, Vec<u8>)>,
    offers: Vec<Offer>,
    hover: Option<Hover>,
    transfers: Vec<Transfer>,
    source_finished: bool,
    bell: Arc<UnixStream>,
}

pub struct DragWindow {
    driver: Arc<Mutex<Driver>>,
    events: Receiver<(Vec<DroppedPaths>, bool)>,
    stop: Arc<AtomicBool>,
    bell: Arc<UnixStream>,
    worker: Option<JoinHandle<()>>,
}

/// Despierta al hilo del arrastre. Si ya hay avisos sin recoger, no hace falta otro.
fn ring(bell: &UnixStream) {
    let _ = (&*bell).write(&[1]);
}

/// Duerme hasta que llegue algo del compositor o se le avise. La conexión es de la ventana y
/// winit lee también de ella: libwayland reparte lo leído entre las colas de cada uno, siempre
/// que quien haya anunciado que va a leer lo haga o se retire. `false`: se ha cortado.
fn wait(guard: ReadEventsGuard, woken: &UnixStream) -> bool {
    use rustix::event::{poll, PollFd, PollFlags};
    use rustix::io::Errno;
    let got = {
        let socket = guard.connection_fd();
        let mut fds = [PollFd::new(&socket, PollFlags::IN), PollFd::new(woken, PollFlags::IN)];
        match poll(&mut fds, None) {
            Ok(_) => fds.map(|fd| fd.revents()),
            Err(Errno::INTR) => return true,
            Err(_) => return false,
        }
    };
    if !got[1].is_empty() {
        while (&*woken).read(&mut [0; 64]).is_ok_and(|n| n > 0) {}
    }
    if got[0].is_empty() {
        return true;
    }
    match guard.read() {
        Ok(_) => true,
        // Lo ha leído otro.
        Err(WaylandError::Io(e)) => e.kind() == std::io::ErrorKind::WouldBlock,
        Err(_) => false,
    }
}

impl DragWindow {
    pub fn new(
        window: Arc<winit::window::Window>,
        wake: impl Fn() + Send + 'static,
    ) -> Option<Self> {
        let (bell, woken) = UnixStream::pair().ok()?;
        bell.set_nonblocking(true).ok()?;
        woken.set_nonblocking(true).ok()?;
        let bell = Arc::new(bell);
        let driver = Arc::new(Mutex::new(Driver::new(window, bell.clone())?));
        let stop = Arc::new(AtomicBool::new(false));
        let (driver_ref, stop_ref) = (driver.clone(), stop.clone());
        let (tx, events) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("luna-arrastre".into())
            .spawn(move || {
                while !stop_ref.load(Ordering::Relaxed) {
                    let Ok(mut driver) = driver_ref.lock() else {
                        break;
                    };
                    let (drops, finished) = driver.poll();
                    // Desde aquí nadie lee del socket sin que este hilo lo sepa; si no se puede,
                    // ya hay sucesos esperando.
                    let guard = driver.connection.prepare_read();
                    drop(driver);
                    if finished || !drops.is_empty() {
                        if tx.send((drops, finished)).is_err() {
                            break;
                        }
                        wake();
                    }
                    if guard.is_some_and(|guard| !wait(guard, &woken)) {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            driver,
            events,
            stop,
            bell,
            worker: Some(worker),
        })
    }

    pub fn start(&mut self, paths: &[PathBuf], folder: bool, color: [u8; 3]) -> bool {
        let started = self
            .driver
            .lock()
            .is_ok_and(|mut driver| driver.start(paths, folder, color));
        // Lo que se haya despachado al empezar lo cuenta el hilo.
        ring(&self.bell);
        started
    }

    pub fn events(&self) -> impl Iterator<Item = (Vec<DroppedPaths>, bool)> + '_ {
        self.events.try_iter()
    }
}

impl Drop for DragWindow {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            ring(&self.bell);
            let _ = worker.join();
        }
    }
}

struct Driver {
    connection: Connection,
    queue: EventQueue<State>,
    state: State,
    _window: Arc<winit::window::Window>,
}

impl Driver {
    /// Se conecta a la ventana existente para que el arrastre use el serial del botón pulsado.
    pub fn new(window: Arc<winit::window::Window>, bell: Arc<UnixStream>) -> Option<Self> {
        let RawDisplayHandle::Wayland(display) = window.display_handle().ok()?.as_raw() else {
            return None;
        };
        let RawWindowHandle::Wayland(surface) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // La ventana de winit conserva el display y la superficie. El Arc se suelta después
        // que la conexión huésped, que no es dueña del display.
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let id =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.surface.as_ptr().cast()) }
                .ok()?;
        let surface = WlSurface::from_id(&connection, id).ok()?;
        let queue = connection.new_event_queue();
        let qh = queue.handle();
        connection.display().get_registry(&qh, ());
        let state = State {
            surface,
            manager: None,
            compositor: None,
            shm: None,
            icon: None,
            seats: Vec::new(),
            source: None,
            offers: Vec::new(),
            hover: None,
            transfers: Vec::new(),
            source_finished: false,
            bell,
        };
        let mut drag = Self {
            connection,
            queue,
            state,
            _window: window,
        };
        drag.queue.roundtrip(&mut drag.state).ok()?;
        drag.queue.roundtrip(&mut drag.state).ok()?;
        drag.state.manager.as_ref()?;
        Some(drag)
    }

    fn start(&mut self, paths: &[PathBuf], folder: bool, color: [u8; 3]) -> bool {
        let _ = self.queue.dispatch_pending(&mut self.state);
        if paths.is_empty() || self.state.source.is_some() {
            return false;
        }
        let Some(manager) = &self.state.manager else {
            return false;
        };
        let Some((device, serial)) = self.state.seats.iter_mut().find_map(|seat| {
            let device = seat.device.as_ref()?;
            Some((device.clone(), seat.pressed.take()?))
        }) else {
            return false;
        };
        let Ok(uris) = uris(paths) else { return false };
        let payload = uri_list_payload(&uris).into_bytes();
        let source = manager.create_data_source(&self.queue.handle(), ());
        source.offer(URI_LIST.into());
        source.offer(LUNA_DRAG.into());
        source.set_actions(DndAction::Copy | DndAction::Move);
        let icon = DragIcon::new(&self.state, &self.queue.handle(), folder, color);
        device.start_drag(
            Some(&source),
            &self.state.surface,
            icon.as_ref().map(|icon| &icon.surface),
            serial,
        );
        if let Some(icon) = &icon {
            icon.show();
        }
        self.state.icon = icon;
        self.state.source = Some((source, payload));
        let _ = self.connection.flush();
        true
    }

    fn poll(&mut self) -> (Vec<DroppedPaths>, bool) {
        let _ = self.queue.dispatch_pending(&mut self.state);
        let mut drops = Vec::new();
        self.state.transfers.retain_mut(|transfer| {
            let paths = match transfer.data.try_recv() {
                Ok(paths) => paths,
                Err(TryRecvError::Disconnected) => None,
                Err(TryRecvError::Empty) => return true,
            };
            let hover = &transfer.hover;
            if let Some(paths) = paths.filter(|paths| !paths.is_empty()) {
                hover.offer.proxy.finish();
                drops.push(DroppedPaths {
                    paths,
                    position: hover.position,
                    internal: hover.internal,
                });
            }
            hover.offer.proxy.destroy();
            false
        });
        let _ = self.connection.flush();
        (drops, std::mem::take(&mut self.state.source_finished))
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        let state = &mut self.state;
        if let Some((source, _)) = state.source.take() {
            source.destroy();
        }
        if let Some(hover) = state.hover.take() {
            hover.offer.proxy.destroy();
        }
        for transfer in state.transfers.drain(..) {
            transfer.hover.offer.proxy.destroy();
        }
        for offer in state.offers.drain(..) {
            offer.proxy.destroy();
        }
        state.icon = None;
        for seat in &mut state.seats {
            seat.release();
        }
        let _ = self.connection.flush();
    }
}

impl State {
    fn bind_devices(&mut self, qh: &QueueHandle<Self>) {
        if let Some(manager) = &self.manager {
            for seat in &mut self.seats {
                if seat.device.is_none() {
                    if let Some(proxy) = &seat.seat {
                        seat.device = Some(manager.get_data_device(proxy, qh, ()));
                    }
                }
            }
        }
    }

    fn remove_offer(&mut self, proxy: &WlDataOffer) -> Option<Offer> {
        let i = self.offers.iter().position(|offer| offer.proxy == *proxy)?;
        Some(self.offers.swap_remove(i))
    }
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                ..
            } if interface == "wl_compositor" => {
                state.compositor = Some(registry.bind(name, 1, qh, ()));
            }
            wl_registry::Event::Global {
                name, interface, ..
            } if interface == "wl_shm" => {
                state.shm = Some(registry.bind(name, 1, qh, ()));
            }
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_data_device_manager" && version >= 3 => {
                state.manager = Some(registry.bind(name, 3, qh, ()));
            }
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_seat" && version >= 5 => {
                state.seats.push(Seat {
                    name,
                    seat: Some(registry.bind(name, 5, qh, name)),
                    ..Default::default()
                });
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(i) = state.seats.iter().position(|seat| seat.name == name) {
                    state.seats.swap_remove(i).release();
                }
            }
            _ => {}
        }
        state.bind_devices(qh);
    }
}

impl Dispatch<WlSeat, u32> for State {
    fn event(
        state: &mut Self,
        proxy: &WlSeat,
        event: wl_seat::Event,
        name: &u32,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let Some(seat) = state.seats.iter_mut().find(|seat| seat.name == *name) else {
            return;
        };
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        {
            if capabilities.contains(Capability::Pointer) {
                if seat.pointer.is_none() {
                    seat.pointer = Some(proxy.get_pointer(qh, *name));
                }
            } else if let Some(pointer) = seat.pointer.take() {
                pointer.release();
                seat.over_window = false;
                seat.pressed = None;
            }
        }
    }
}

impl Dispatch<WlPointer, u32> for State {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        name: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(seat) = state.seats.iter_mut().find(|seat| seat.name == *name) else {
            return;
        };
        match event {
            wl_pointer::Event::Enter { surface, .. } => seat.over_window = surface == state.surface,
            wl_pointer::Event::Leave { .. } => {
                seat.over_window = false;
                seat.pressed = None;
            }
            wl_pointer::Event::Button {
                serial,
                button: 0x110 | 0x111,
                state: WEnum::Value(button),
                ..
            } => {
                seat.pressed = (seat.over_window && button == wl_pointer::ButtonState::Pressed)
                    .then_some(serial);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::DataOffer { id } => state.offers.push(Offer {
                proxy: id,
                uri_list: false,
                luna: false,
                action: DndAction::empty(),
            }),
            wl_data_device::Event::Selection { id: Some(id) } => {
                if let Some(offer) = state.remove_offer(&id) {
                    offer.proxy.destroy();
                }
            }
            wl_data_device::Event::Enter {
                serial,
                surface,
                x,
                y,
                id: Some(id),
            } => {
                let Some(offer) = state.remove_offer(&id) else {
                    return;
                };
                if surface == state.surface && offer.uri_list {
                    offer.proxy.accept(serial, Some(URI_LIST.into()));
                    // La confirmación del protocolo nunca pide a otra aplicación borrar su origen.
                    offer.proxy.set_actions(DndAction::Copy, DndAction::Copy);
                    let internal = offer.luna;
                    state.hover = Some(Hover {
                        offer,
                        position: (x as f32, y as f32),
                        internal,
                    });
                } else {
                    offer.proxy.accept(serial, None);
                    offer.proxy.destroy();
                }
            }
            wl_data_device::Event::Leave => {
                if let Some(hover) = state.hover.take() {
                    hover.offer.proxy.destroy();
                }
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                if let Some(hover) = &mut state.hover {
                    hover.position = (x as f32, y as f32);
                }
            }
            wl_data_device::Event::Drop => {
                let Some(hover) = state.hover.take() else {
                    return;
                };
                if hover.offer.action != DndAction::Copy {
                    hover.offer.proxy.destroy();
                    return;
                }
                let Ok((read, write)) = UnixStream::pair() else {
                    hover.offer.proxy.destroy();
                    return;
                };
                hover.offer.proxy.receive(URI_LIST.into(), write.as_fd());
                drop(write);
                let (tx, data) = mpsc::channel();
                let bell = state.bell.clone();
                std::thread::spawn(move || {
                    let _ = read.set_read_timeout(Some(Duration::from_secs(3)));
                    let mut text = String::new();
                    let paths = read
                        .take(PAYLOAD_LIMIT + 1)
                        .read_to_string(&mut text)
                        .ok()
                        .filter(|&n| n as u64 <= PAYLOAD_LIMIT)
                        .map(|_| parse_uris(&text));
                    let _ = tx.send(paths);
                    ring(&bell);
                });
                state.transfers.push(Transfer { hover, data });
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ())
    ]);
}

impl Dispatch<WlDataOffer, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &WlDataOffer,
        event: wl_data_offer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let offer = state
            .offers
            .iter_mut()
            .find(|offer| offer.proxy == *proxy)
            .or_else(|| {
                state
                    .hover
                    .as_mut()
                    .map(|hover| &mut hover.offer)
                    .filter(|offer| offer.proxy == *proxy)
            });
        let Some(offer) = offer else { return };
        match event {
            wl_data_offer::Event::Offer { mime_type } if mime_type == URI_LIST => {
                offer.uri_list = true
            }
            wl_data_offer::Event::Offer { mime_type } if mime_type == LUNA_DRAG => {
                offer.luna = true
            }
            wl_data_offer::Event::Action {
                dnd_action: WEnum::Value(action),
            } => offer.action = action,
            _ => {}
        }
    }
}

impl Dispatch<WlDataSource, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some((source, contents)) = &state.source else {
            return;
        };
        if source != proxy {
            return;
        }
        match event {
            wl_data_source::Event::Send { mime_type, fd }
                if mime_type == URI_LIST || mime_type == LUNA_DRAG =>
            {
                let contents = contents.clone();
                std::thread::spawn(move || {
                    let _ = File::from(fd).write_all(&contents);
                });
            }
            wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished => {
                state.source_finished = true;
                proxy.destroy();
                state.source = None;
                state.icon = None;
            }
            _ => {}
        }
    }
}

wayland_client::delegate_noop!(State: ignore WlDataDeviceManager);
wayland_client::delegate_noop!(State: ignore WlCompositor);
wayland_client::delegate_noop!(State: ignore WlShm);
wayland_client::delegate_noop!(State: ignore WlShmPool);
wayland_client::delegate_noop!(State: ignore WlSurface);
wayland_client::delegate_noop!(State: ignore WlBuffer);
