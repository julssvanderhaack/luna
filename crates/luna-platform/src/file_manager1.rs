//! `org.freedesktop.FileManager1`: por aquí piden los navegadores y otros programas «Mostrar en la
//! carpeta». El bus lanza `luna --file-manager-service` cuando hace falta; cada petición abre Luna,
//! que la pasa a la ventana que ya haya, y el servicio se va solo cuando nadie le pide nada. Si no
//! había ninguna, la ventana es suya y se queda mientras siga abierta: donde systemd lleva los
//! servicios del bus, al irse él la cerraría.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const NAME: &str = "org.freedesktop.FileManager1";
const IDLE: Duration = Duration::from_secs(30);

struct Service {
    exe: PathBuf,
    last: Arc<Mutex<Instant>>,
    /// Las Luna que ha abierto y siguen en marcha.
    open: Arc<AtomicUsize>,
}

impl Service {
    fn open(&self, select: bool, uris: Vec<String>) {
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        // Solo direcciones: nada que Luna pudiera tomar por una opción.
        let uris: Vec<String> = uris.into_iter().filter(|u| u.contains("://")).collect();
        if uris.is_empty() {
            return;
        }
        let mut c = Command::new(&self.exe);
        if select {
            c.arg("--select");
        }
        if let Ok(mut child) = c.args(uris).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            let open = self.open.clone();
            open.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || {
                let _ = child.wait();
                open.fetch_sub(1, Ordering::SeqCst);
            });
        }
    }
}

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl Service {
    fn show_folders(&self, uris: Vec<String>, _startup_id: String) {
        self.open(false, uris);
    }

    fn show_items(&self, uris: Vec<String>, _startup_id: String) {
        self.open(true, uris);
    }

    /// Luna las enseña seleccionadas; sus propiedades quedan a un atajo.
    fn show_item_properties(&self, uris: Vec<String>, _startup_id: String) {
        self.open(true, uris);
    }
}

/// Atiende hasta que pasa un rato sin peticiones.
pub fn serve() -> Result<(), String> {
    let run = || -> zbus::Result<()> {
        let last = Arc::new(Mutex::new(Instant::now()));
        let open = Arc::new(AtomicUsize::new(0));
        let service = Service { exe: std::env::current_exe()?, last: last.clone(), open: open.clone() };
        let _bus = zbus::blocking::connection::Builder::session()?.serve_at("/org/freedesktop/FileManager1", service)?.name(NAME)?.build()?;
        loop {
            let quiet = last.lock().unwrap_or_else(|e| e.into_inner()).elapsed();
            match IDLE.checked_sub(quiet) {
                Some(left) => std::thread::sleep(left.max(Duration::from_millis(50))),
                None if open.load(Ordering::SeqCst) > 0 => std::thread::sleep(IDLE),
                None => return Ok(()),
            }
        }
    };
    run().map_err(|e| e.to_string())
}

/// Que el bus vea el servicio recién puesto o quitado.
pub(crate) fn reload() {
    if let Ok(bus) = zbus::blocking::Connection::session() {
        let _ = bus.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "ReloadConfig", &());
    }
}
