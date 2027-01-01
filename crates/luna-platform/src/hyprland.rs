//! Minimizar y maximizar en Hyprland. Recibe la petición de minimizar de una ventana y la descarta,
//! y la de maximizar se suele desactivar en su configuración (Omarchy lo hace): hay que pedírselo
//! por sus órdenes, que actúan sobre la ventana con el foco, la que se acaba de pulsar.

use std::process::{Command, Stdio};

/// Con la configuración en Lua y, si no, con la de antes.
const MAXIMIZE: &str = r#"[ "$(hyprctl dispatch 'hl.dsp.window.fullscreen({ mode = "maximized", action = "toggle" })')" = ok ] || hyprctl dispatch fullscreen 1"#;

/// Lleva la ventana al dock de Omarchy. `false` si aquí no se puede y hay que pedirlo como siempre.
pub fn minimize() -> bool {
    run("omarchy-hyprland-window-minimize", &[])
}

/// Maximiza la ventana o la devuelve a su tamaño. `false` si esto no es Hyprland.
pub fn toggle_maximized() -> bool {
    run("sh", &["-c", MAXIMIZE])
}

fn run(program: &str, args: &[&str]) -> bool {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return false;
    }
    let child = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    child.map(|mut c| std::thread::spawn(move || c.wait())).is_ok()
}

// Hyprland puede anunciar «maximizada» por Wayland incluso en flotante.
// Una ventana principal por proceso. Consultamos su estado interno al abrir
// y cuando cambia, fuera del hilo de dibujo.
pub fn hypr_maximized(native: bool, repaint: impl Fn() + Send + 'static) -> bool {
    #[cfg(target_os = "linux")]
    if !cfg!(test) {
        use std::io::{BufRead, BufReader};
        use std::os::unix::net::UnixStream;
        use std::sync::{Once, RwLock};
        static START: Once = Once::new();
        static MAX: RwLock<Option<bool>> = RwLock::new(None);
        START.call_once(|| {
            let Some(sig) = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE") else { return };
            let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") else { return };
            let dir = std::path::PathBuf::from(runtime).join("hypr").join(sig);
            std::thread::spawn(move || {
                let Ok(events) = UnixStream::connect(dir.join(".socket2.sock")) else { return };
                let update = |value| {
                    let mut state = MAX.write().unwrap();
                    if *state != value {
                        *state = value;
                        drop(state);
                        repaint();
                    }
                };
                let refresh = || {
                    if let Ok(out) = Command::new("hyprctl").args(["-j", "clients"]).output() {
                        update(hypr_client_maximized(&out.stdout, std::process::id()));
                    }
                };
                refresh();
                for line in BufReader::new(events).lines().map_while(Result::ok) {
                    if line.starts_with("fullscreen>>") || line.starts_with("openwindow>>") || line.starts_with("changefloatingmode>>") {
                        refresh();
                    }
                }
                update(None);
            });
        });
        return MAX.read().unwrap().unwrap_or(native);
    }
    let _ = repaint;
    native
}

#[cfg(target_os = "linux")]
fn hypr_client_maximized(json: &[u8], pid: u32) -> Option<bool> {
    let clients: serde_json::Value = serde_json::from_slice(json).ok()?;
    let window = clients.as_array()?.iter().find(|c| c["pid"] == pid && c["mapped"] != false)?;
    Some(window["fullscreen"].as_u64()? & 1 != 0)
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn hyprland_maximized() {
    let windows = br#"[{"pid":1,"fullscreen":1},{"pid":2,"floating":true,"fullscreen":0,"fullscreenClient":1}]"#;
    assert_eq!(hypr_client_maximized(windows, 2), Some(false));
    assert_eq!(hypr_client_maximized(windows, 1), Some(true));
    assert_eq!(hypr_client_maximized(windows, 3), None);
}
