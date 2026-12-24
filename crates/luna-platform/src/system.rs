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
    use rustix::event::{poll, PollFd, PollFlags};
    use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
    use std::io::Read;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};

    pub struct SystemWatcher {
        /// Al cerrarla, el hilo despierta y termina.
        stop: Option<UnixStream>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    const THEME_FILES: [&str; 3] = ["colors.toml", "alacritty.toml", "light.mode"];

    fn theme_stamp(dirs: &[PathBuf]) -> Vec<(PathBuf, std::time::SystemTime)> {
        dirs.iter()
            .flat_map(|dir| THEME_FILES.map(|file| dir.join(file)))
            .filter_map(|file| {
                let modified = std::fs::metadata(&file).ok()?.modified().ok()?;
                Some((file, modified))
            })
            .collect()
    }

    /// Vigila las carpetas de la paleta y la que las contiene: al cambiar de tema se sustituye el
    /// enlace. Repetirlo sobre las ya vigiladas no añade nada.
    fn watch_theme(watch: &OwnedFd, dirs: &[PathBuf]) {
        let flags = WatchFlags::CREATE | WatchFlags::MOVED_TO | WatchFlags::CLOSE_WRITE | WatchFlags::DELETE | WatchFlags::ONLYDIR;
        for dir in dirs.iter().flat_map(|d| [d.parent(), Some(d.as_path())]).flatten() {
            let _ = inotify::add_watch(watch, dir, flags);
        }
    }

    /// Donde udev apunta los discos y las particiones que hay. Los montajes no dicen nada de los que
    /// están sin montar.
    const DEVICES: [&str; 2] = ["/dev/block", "/dev/disk/by-uuid"];

    fn watch_devices(dirs: &[PathBuf]) -> Option<OwnedFd> {
        let watch = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).ok()?;
        for dir in dirs {
            let _ = inotify::add_watch(&watch, dir, WatchFlags::CREATE | WatchFlags::MOVED_TO | WatchFlags::DELETE | WatchFlags::ONLYDIR);
        }
        Some(watch)
    }

    /// `gsettings monitor` escribe una línea por cambio y, mientras, no gasta nada.
    fn monitor() -> Option<Child> {
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS")?;
        Command::new("gsettings")
            .args(["monitor", "org.gnome.desktop.interface"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    }

    /// Avisa de los cambios del aspecto y de las unidades. El hilo duerme hasta que el núcleo o
    /// `gsettings` dicen algo: con Luna en reposo no se despierta.
    pub fn watch_system(notify: impl Fn(SystemChange) + Send + 'static) -> Option<SystemWatcher> {
        let dirs = std::env::var_os("HOME").map(|home| super::desktop_theme_dirs(Path::new(&home)).to_vec()).unwrap_or_default();
        start(dirs, &DEVICES.map(PathBuf::from), true, notify)
    }

    fn start(dirs: Vec<PathBuf>, devices: &[PathBuf], desktop: bool, notify: impl Fn(SystemChange) + Send + 'static) -> Option<SystemWatcher> {
        let (stop, stopped) = UnixStream::pair().ok()?;
        let mounts = std::fs::File::open("/proc/self/mounts").ok();
        let devices = watch_devices(devices);
        let theme = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).ok();
        if let Some(watch) = &theme {
            watch_theme(watch, &dirs);
        }
        let mut stamp = theme_stamp(&dirs);
        let thread = std::thread::Builder::new()
            .name("avisos-del-sistema".into())
            .spawn(move || {
                let mut child = if desktop { monitor() } else { None };
                let mut looks = child.as_mut().and_then(|c| c.stdout.take());
                let mut buffer = [0u8; 4096];
                loop {
                    let ready = {
                        let mut fds = vec![PollFd::new(&stopped, PollFlags::IN)];
                        // Un cambio en los montajes llega como PRI y ERR.
                        let mounts_at = mounts.as_ref().map(|f| { fds.push(PollFd::new(f, PollFlags::PRI)); fds.len() - 1 });
                        let devices_at = devices.as_ref().map(|f| { fds.push(PollFd::new(f, PollFlags::IN)); fds.len() - 1 });
                        let theme_at = theme.as_ref().map(|f| { fds.push(PollFd::new(f, PollFlags::IN)); fds.len() - 1 });
                        let looks_at = looks.as_ref().map(|f| { fds.push(PollFd::new(f, PollFlags::IN)); fds.len() - 1 });
                        match poll(&mut fds, None) {
                            Ok(_) => {}
                            Err(rustix::io::Errno::INTR) => continue,
                            Err(_) => break,
                        }
                        let on = |at: Option<usize>| at.is_some_and(|i| !fds[i].revents().is_empty());
                        (on(Some(0)), on(mounts_at), on(devices_at), on(theme_at), on(looks_at))
                    };
                    let (stopping, mounted, plugged, themed, looked) = ready;
                    if stopping {
                        break;
                    }
                    let mut drain = |watch: &OwnedFd| while rustix::io::read(watch, &mut buffer).is_ok_and(|n| n > 0) {};
                    if let Some(watch) = devices.as_ref().filter(|_| plugged) {
                        drain(watch);
                    }
                    if mounted || plugged {
                        notify(SystemChange::Drives);
                    }
                    if themed {
                        if let Some(watch) = &theme {
                            drain(watch);
                            watch_theme(watch, &dirs);
                        }
                        let now = theme_stamp(&dirs);
                        if now != stamp {
                            stamp = now;
                            notify(SystemChange::Look);
                        }
                    }
                    if looked {
                        // Si `gsettings` ha terminado, se deja de escuchar.
                        match looks.as_mut().map(|out| out.read(&mut buffer)) {
                            Some(Ok(n)) if n > 0 => {
                                let text = String::from_utf8_lossy(&buffer[..n]);
                                if ["color-scheme", "accent-color"].iter().any(|key| text.contains(key)) {
                                    notify(SystemChange::Look);
                                }
                            }
                            _ => looks = None,
                        }
                    }
                }
                if let Some(mut child) = child {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            })
            .ok()?;
        Some(SystemWatcher { stop: Some(stop), thread: Some(thread) })
    }

    impl Drop for SystemWatcher {
        fn drop(&mut self) {
            self.stop = None;
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::time::{Duration, Instant};

        /// Cambiar el enlace del tema o su paleta avisa; sin cambios, silencio; y cerrar es inmediato.
        #[test]
        fn el_tema_avisa_sin_sondeos() {
            let tmp = std::env::temp_dir().join(format!("luna-tema-{}", std::process::id()));
            let current = tmp.join("current");
            for (name, color) in [("uno", "a"), ("dos", "b")] {
                std::fs::create_dir_all(tmp.join(name)).unwrap();
                std::fs::write(tmp.join(name).join("colors.toml"), color).unwrap();
                std::thread::sleep(Duration::from_millis(20));
            }
            std::fs::create_dir_all(&current).unwrap();
            let link = |to: &str| {
                let _ = std::fs::remove_file(current.join("nuevo"));
                std::os::unix::fs::symlink(tmp.join(to), current.join("nuevo")).unwrap();
                std::fs::rename(current.join("nuevo"), current.join("theme")).unwrap();
            };
            link("uno");
            let (tx, rx) = std::sync::mpsc::channel();
            let watcher = start(vec![current.join("theme")], &[], false, move |c| {
                let _ = tx.send(c);
            })
            .unwrap();
            let looked = || std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(5)).ok()).any(|c| c == SystemChange::Look);
            link("dos");
            assert!(looked(), "el enlace nuevo");
            // La carpeta a la que lleva ahora también se vigila.
            std::fs::write(tmp.join("dos/colors.toml"), "c").unwrap();
            assert!(looked(), "la paleta cambiada");
            std::thread::sleep(Duration::from_millis(50));
            while rx.try_recv().is_ok() {}
            std::fs::write(current.join("otra-cosa"), "x").unwrap();
            assert!(!std::iter::from_fn(|| rx.recv_timeout(Duration::from_millis(200)).ok()).any(|c| c == SystemChange::Look));
            let start = Instant::now();
            drop(watcher);
            assert!(start.elapsed() < Duration::from_millis(500));
            std::fs::remove_dir_all(tmp).unwrap();
        }

        /// Enchufar un disco, o quitarlo, avisa aunque no se monte. En `/dev` son enlaces.
        #[test]
        fn un_disco_nuevo_avisa() {
            let tmp = std::env::temp_dir().join(format!("luna-discos-{}", std::process::id()));
            std::fs::create_dir_all(&tmp).unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            let watcher = start(Vec::new(), &[tmp.clone(), tmp.join("no-está")], false, move |c| {
                let _ = tx.send(c);
            });
            let told = |wait: u64| std::iter::from_fn(|| rx.recv_timeout(Duration::from_millis(wait)).ok()).any(|c| c == SystemChange::Drives);
            // Los montajes de otras pruebas también avisan: primero, silencio.
            while told(200) {}
            std::os::unix::fs::symlink("../sdz1", tmp.join("8:200")).unwrap();
            assert!(told(5000), "puesto");
            while told(200) {}
            std::fs::remove_file(tmp.join("8:200")).unwrap();
            assert!(told(5000), "quitado");
            drop(watcher);
            std::fs::remove_dir_all(tmp).unwrap();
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
