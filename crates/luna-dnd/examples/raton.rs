//! A mouse that is not there, to try drag and drop by hand or from a script
//! in a compositor that allows it (sway, Hyprland; `zwlr_virtual_pointer`).
//! **Run it only inside a compositor made for the test**, never in the
//! session one is working in: see docs/RUST-PLAN.md, «Trying drag and drop».
//!
//!     raton ANCHO ALTO  mover X Y  pulsar  esperar MS  soltar  …

#[cfg(target_os = "linux")]
mod raton {
    use std::time::Duration;
    use wayland_client::globals::{registry_queue_init, GlobalListContents};
    use wayland_client::protocol::{wl_pointer, wl_registry};
    use wayland_client::{Connection, Dispatch, QueueHandle};
    use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
    use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

    struct State;

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
        fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
    }
    impl Dispatch<ZwlrVirtualPointerManagerV1, ()> for State {
        fn event(
            _: &mut Self,
            _: &ZwlrVirtualPointerManagerV1,
            _: <ZwlrVirtualPointerManagerV1 as wayland_client::Proxy>::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
    impl Dispatch<ZwlrVirtualPointerV1, ()> for State {
        fn event(
            _: &mut Self,
            _: &ZwlrVirtualPointerV1,
            _: <ZwlrVirtualPointerV1 as wayland_client::Proxy>::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let number = |i: usize| -> u32 { args.get(i).and_then(|a| a.parse().ok()).expect("falta un número") };
        let (width, height) = (number(0), number(1));
        let conn = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
        let qh = queue.handle();
        let manager: ZwlrVirtualPointerManagerV1 = globals.bind(&qh, 1..=2, ())?;
        let pointer = manager.create_virtual_pointer(None, &qh, ());
        let start = std::time::Instant::now();
        let now = || start.elapsed().as_millis() as u32;
        let (mut x, mut y) = (0u32, 0u32);
        let mut i = 2;
        while i < args.len() {
            match args[i].as_str() {
                // In steps, as a hand would: a drag begins only after some way.
                "mover" => {
                    let (to_x, to_y) = (number(i + 1), number(i + 2));
                    for step in 1..=12 {
                        let at = |a: u32, b: u32| (a as i64 + (b as i64 - a as i64) * step / 12) as u32;
                        pointer.motion_absolute(now(), at(x, to_x), at(y, to_y), width, height);
                        pointer.frame();
                        queue.roundtrip(&mut State)?;
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    (x, y) = (to_x, to_y);
                    i += 2;
                }
                "pulsar" | "soltar" => {
                    let state = if args[i] == "pulsar" {
                        wl_pointer::ButtonState::Pressed
                    } else {
                        wl_pointer::ButtonState::Released
                    };
                    pointer.button(now(), 0x110, state); // BTN_LEFT
                    pointer.frame();
                }
                // The right button, pressed and let go: the menu of what is under it.
                "derecho" => {
                    for state in [wl_pointer::ButtonState::Pressed, wl_pointer::ButtonState::Released] {
                        pointer.button(now(), 0x111, state); // BTN_RIGHT
                        pointer.frame();
                        queue.roundtrip(&mut State)?;
                        std::thread::sleep(Duration::from_millis(40));
                    }
                }
                "esperar" => {
                    queue.roundtrip(&mut State)?;
                    std::thread::sleep(Duration::from_millis(number(i + 1) as u64));
                    i += 1;
                }
                other => return Err(format!("no sé qué es «{other}»").into()),
            }
            queue.roundtrip(&mut State)?;
            i += 1;
        }
        pointer.destroy();
        queue.roundtrip(&mut State)?;
        Ok(())
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    if let Err(e) = raton::run() {
        eprintln!("raton: {e}");
        std::process::exit(1);
    }
}
