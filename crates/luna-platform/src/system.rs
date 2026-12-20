//! Lo que Windows avisa que ha cambiado en el sistema, para no tener que preguntarlo cada poco
//! (L16).

/// Qué ha cambiado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemChange {
    /// El tema, el color de acento o el contraste.
    Look,
    /// Se ha puesto o quitado una unidad.
    Drives,
}

#[cfg(windows)]
mod imp {
    use super::SystemChange;
    use windows::core::w;
    use windows::Win32::Foundation::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;

    // Los de `dbt.h` y `dwmapi.h`.
    const DEVNODES_CHANGED: usize = 0x0007;
    const DEVICE_ARRIVAL: usize = 0x8000;
    const DEVICE_REMOVED: usize = 0x8004;
    const COLORIZATION_CHANGED: u32 = 0x0320;

    type Notify = Box<dyn Fn(SystemChange) + Send>;

    /// Una ventana que no se ve y solo escucha, con su hilo. Al soltarla se cierra.
    pub struct SystemWatcher {
        window: isize,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    unsafe extern "system" fn listen(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let change = match message {
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED | COLORIZATION_CHANGED => Some(SystemChange::Look),
            WM_DEVICECHANGE if matches!(wparam.0, DEVNODES_CHANGED | DEVICE_ARRIVAL | DEVICE_REMOVED) => Some(SystemChange::Drives),
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                return LRESULT(0);
            }
            _ => None,
        };
        if let Some(change) = change {
            let notify = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } as *const Notify;
            if let Some(notify) = unsafe { notify.as_ref() } {
                notify(change);
            }
        }
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    /// Llama a `notify`, desde otro hilo, cada vez que Windows avisa de un cambio.
    pub fn watch_system(notify: impl Fn(SystemChange) + Send + 'static) -> Option<SystemWatcher> {
        let (tx, rx) = std::sync::mpsc::channel();
        let notify: Notify = Box::new(notify);
        let thread = std::thread::Builder::new()
            .name("avisos-del-sistema".into())
            .spawn(move || unsafe {
                let class = w!("LunaSystemWatcher");
                let instance: HINSTANCE = GetModuleHandleW(None).map(Into::into).unwrap_or_default();
                let wc = WNDCLASSW { lpfnWndProc: Some(listen), hInstance: instance, lpszClassName: class, ..Default::default() };
                // Si ya está apuntada (por otra igual), vale la que hay.
                RegisterClassW(&wc);
                // De primer nivel y sin mostrar: las de solo mensajes no reciben los avisos.
                let made = CreateWindowExW(WINDOW_EX_STYLE::default(), class, w!(""), WS_OVERLAPPED, 0, 0, 0, 0, None, None, Some(instance), None);
                let Ok(window) = made else { return };
                SetWindowLongPtrW(window, GWLP_USERDATA, &notify as *const Notify as isize);
                let _ = tx.send(window.0 as isize);
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    DispatchMessageW(&message);
                }
            })
            .ok()?;
        let window = rx.recv().ok()?;
        Some(SystemWatcher { window, thread: Some(thread) })
    }

    impl Drop for SystemWatcher {
        fn drop(&mut self) {
            unsafe {
                let _ = PostMessageW(Some(HWND(self.window as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::time::Duration;

        /// Con mensajes mandados solo a su ventana, como los que reparte Windows.
        #[test]
        fn avisa_de_lo_que_manda_windows() {
            let (tx, rx) = std::sync::mpsc::channel();
            let watcher = watch_system(move |c| {
                let _ = tx.send(c);
            })
            .unwrap();
            // Los avisos de unidades llevan sus datos (un DEV_BROADCAST_VOLUME): sin ellos
            // Windows no los entrega.
            let volume = [20u32, 2, 0, 1 << 25, 0];
            let send = |message: u32, wparam: usize| unsafe {
                let data = if message == WM_DEVICECHANGE { volume.as_ptr() as isize } else { 0 };
                SendMessageW(HWND(watcher.window as *mut _), message, Some(WPARAM(wparam)), Some(LPARAM(data)));
            };
            let got = |want: SystemChange| std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(2)).ok()).any(|c| c == want);
            send(WM_SETTINGCHANGE, 0);
            assert!(got(SystemChange::Look), "el tema");
            send(WM_DEVICECHANGE, DEVICE_ARRIVAL);
            assert!(got(SystemChange::Drives), "una unidad puesta");
            send(WM_DEVICECHANGE, DEVICE_REMOVED);
            assert!(got(SystemChange::Drives), "una unidad quitada");
            // Y se cierra sin quedarse esperando.
            drop(watcher);
        }
    }
}

#[cfg(windows)]
pub use imp::{watch_system, SystemWatcher};

/// Las ubicaciones actual y anterior de la paleta activa de Omarchy.
#[cfg(target_os = "linux")]
pub fn desktop_theme_dirs(home: &std::path::Path) -> [std::path::PathBuf; 2] {
    [
        home.join(".local/state/omarchy/current/theme"),
        home.join(".config/omarchy/current/theme"),
    ]
}

#[cfg(target_os = "linux")]
mod linux {
    use super::SystemChange;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    pub struct SystemWatcher {
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    fn theme_stamp() -> Option<Vec<(std::path::PathBuf, std::time::SystemTime)>> {
        let home = std::env::var_os("HOME")?;
        Some(super::desktop_theme_dirs(std::path::Path::new(&home)).iter()
            .flat_map(|dir| ["colors.toml", "alacritty.toml", "light.mode"].map(|file| dir.join(file)))
            .filter_map(|file| {
                let modified = std::fs::metadata(&file).ok()?.modified().ok()?;
                Some((file, modified))
            })
            .collect())
    }

    /// Sin un bus de ventanas que avise, se pregunta de vez en cuando por lo que pudo cambiar.
    pub fn watch_system(notify: impl Fn(SystemChange) + Send + 'static) -> Option<SystemWatcher> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let thread = std::thread::Builder::new()
            .name("avisos-del-sistema".into())
            .spawn(move || {
                let mut last_mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
                let mut last_look = (crate::system_look(), theme_stamp());
                let mut tick = 0u64;
                while !stop2.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_secs(1));
                    if stop2.load(Ordering::Relaxed) {
                        break;
                    }
                    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
                    if mounts != last_mounts {
                        last_mounts = mounts;
                        notify(SystemChange::Drives);
                    }
                    tick += 1;
                    if tick % 5 == 0 {
                        let look = (crate::system_look(), theme_stamp());
                        if look != last_look {
                            last_look = look;
                            notify(SystemChange::Look);
                        }
                    }
                }
            })
            .ok()?;
        Some(SystemWatcher { stop, thread: Some(thread) })
    }

    impl Drop for SystemWatcher {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::{watch_system, SystemWatcher};

#[cfg(not(any(windows, target_os = "linux")))]
pub struct SystemWatcher;

#[cfg(not(any(windows, target_os = "linux")))]
pub fn watch_system(_notify: impl Fn(SystemChange) + Send + 'static) -> Option<SystemWatcher> {
    None
}
