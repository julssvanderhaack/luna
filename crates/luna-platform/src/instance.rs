//! Una sola ventana: lo que se abre desde fuera (el escritorio, otro programa) va a una
//! pestaña de la ventana de Luna que ya hay. Sin nada que abrir (`luna`, su icono, `Win+E`), siempre una ventana nueva.
//!
//! Cada ventana es un proceso y tiene su puerta: una tubería en Windows y un socket en Linux. Quien
//! se abre llama a la de la última ventana usada, le da lo que tenía que abrir y se va. Solo se habla
//! con las ventanas del mismo usuario, con los mismos permisos y el mismo perfil (`LUNA_CONFIG_DIR`).

use std::ffi::OsString;
use std::io::{self, Read, Write};

/// Lo más que se lee de una vez: de sobra para miles de rutas.
const LIMIT: usize = 4 << 20;
/// La respuesta de la ventana: se ha recibido.
const RECEIVED: u8 = 1;

/// Se coge al ir a abrir Luna y se suelta con la ventana ya lista: si se abren varias carpetas a la
/// vez, la primera hace la ventana y las demás la encuentran.
pub struct Opening(#[allow(dead_code)] Option<imp::Lock>);

/// Espera su turno, diez segundos como mucho.
pub fn opening() -> Opening {
    Opening(imp::lock())
}

/// Le da `words` a la última ventana de Luna que se ha usado. `false` si no hay ninguna.
pub fn hand_over(words: &[OsString]) -> bool {
    imp::hand_over(&encode(words))
}

/// Abre la puerta de esta ventana. `on` recibe, en otro hilo, lo que le den. Al volver, las demás ya
/// la encuentran.
pub fn listen(on: impl Fn(Vec<OsString>) + Send + Sync + 'static) -> bool {
    imp::listen(std::sync::Arc::new(on))
}

/// Pone esta ventana delante de las demás. `false` si aquí no se puede desde fuera de la ventana.
pub fn bring_to_front() -> bool {
    imp::bring_to_front()
}

/// Esta ventana pasa a ser la última usada (en Windows ya se sabe por el orden de las ventanas).
pub fn window_active() {
    imp::window_active();
}

/// Mientras Luna está abierta, su instalador lo sabe y pide cerrarla antes de cambiarla.
pub fn mark_running() {
    #[cfg(windows)]
    imp::mark_running();
}

/// Lo que distingue a un perfil aparte del de siempre.
#[cfg(any(windows, target_os = "linux"))]
fn profile() -> String {
    use std::hash::{Hash, Hasher};
    std::env::var_os("LUNA_CONFIG_DIR").map_or_else(String::new, |dir| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        dir.hash(&mut h);
        format!("-{:x}", h.finish())
    })
}

// -------------------------------------------------------------------------------------------------
// El mensaje: cuántas palabras y, de cada una, cuánto ocupa y sus bytes. En Windows van en UTF-16,
// como las rutas, para no perder nada.

fn bytes_of(word: &OsString) -> Vec<u8> {
    #[cfg(windows)]
    {
        std::os::windows::ffi::OsStrExt::encode_wide(word.as_os_str()).flat_map(u16::to_le_bytes).collect()
    }
    #[cfg(unix)]
    {
        std::os::unix::ffi::OsStrExt::as_bytes(word.as_os_str()).to_vec()
    }
}

fn word_of(bytes: &[u8]) -> OsString {
    #[cfg(windows)]
    {
        let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        std::os::windows::ffi::OsStringExt::from_wide(&units)
    }
    #[cfg(unix)]
    {
        std::os::unix::ffi::OsStringExt::from_vec(bytes.to_vec())
    }
}

fn encode(words: &[OsString]) -> Vec<u8> {
    let mut out = (words.len() as u32).to_le_bytes().to_vec();
    for w in words {
        let b = bytes_of(w);
        out.extend((b.len() as u32).to_le_bytes());
        out.extend(b);
    }
    out
}

fn decode(mut data: &[u8]) -> Option<Vec<OsString>> {
    fn number(data: &mut &[u8]) -> Option<usize> {
        let (n, rest) = data.split_first_chunk::<4>()?;
        *data = rest;
        Some(u32::from_le_bytes(*n) as usize)
    }
    let count = number(&mut data)?;
    let mut words = Vec::new();
    for _ in 0..count {
        let len = number(&mut data)?;
        words.push(word_of(data.get(..len)?));
        data = &data[len..];
    }
    data.is_empty().then_some(words)
}

/// Quien llama: da el mensaje y espera a que le digan que ha llegado.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn say(door: &mut (impl Read + Write), message: &[u8]) -> io::Result<()> {
    door.write_all(&(message.len() as u32).to_le_bytes())?;
    door.write_all(message)?;
    door.flush()?;
    let mut answer = [0u8];
    door.read_exact(&mut answer)?;
    if answer[0] == RECEIVED { Ok(()) } else { Err(io::ErrorKind::InvalidData.into()) }
}

/// La ventana: lee un mensaje entero y contesta.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn hear(door: &mut (impl Read + Write)) -> io::Result<Vec<OsString>> {
    let mut len = [0u8; 4];
    door.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0u8; len];
    door.read_exact(&mut data)?;
    let words = decode(&data).ok_or(io::ErrorKind::InvalidData)?;
    door.write_all(&[RECEIVED])?;
    door.flush()?;
    Ok(words)
}

type Heard = std::sync::Arc<dyn Fn(Vec<OsString>) + Send + Sync>;

#[cfg(windows)]
mod imp {
    use super::{hear, profile, say, Heard};
    use crate::win::{pcw, wide};
    use std::ffi::c_void;
    use std::fs::{File, OpenOptions};
    use std::io::{self, Read};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::time::{Duration, Instant};
    use windows::core::BOOL;
    use windows::Win32::Foundation::*;
    use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows::Win32::Storage::FileSystem::*;
    use windows::Win32::System::Pipes::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    /// Lo que se espera a que conteste una ventana antes de abrir otra.
    const PATIENCE: Duration = Duration::from_secs(3);

    pub struct Lock(HANDLE);

    impl Drop for Lock {
        fn drop(&mut self) {
            unsafe {
                let _ = ReleaseMutex(self.0);
                let _ = CloseHandle(self.0);
            }
        }
    }

    pub fn lock() -> Option<Lock> {
        let name = wide(format!(r"Local\luna-abriendo{}", profile()));
        unsafe {
            let h = CreateMutexW(None, false, pcw(&name)).ok()?;
            match WaitForSingleObject(h, 10_000) {
                // Abandonado: quien lo tenía se ha cerrado sin soltarlo, y ya es nuestro.
                WAIT_OBJECT_0 | WAIT_ABANDONED => Some(Lock(h)),
                _ => {
                    let _ = CloseHandle(h);
                    None
                }
            }
        }
    }

    fn door(pid: u32) -> String {
        format!(r"\\.\pipe\luna-ventana-{pid}{}", profile())
    }

    /// Los procesos con ventanas, el de la última usada primero.
    fn by_use() -> Vec<u32> {
        unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
            let all = unsafe { &mut *(l.0 as *mut Vec<u32>) };
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            if pid != 0 && !all.contains(&pid) {
                all.push(pid);
            }
            BOOL(1)
        }
        let mut all: Vec<u32> = Vec::new();
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut Vec<u32> as isize)) };
        all
    }

    /// ¿Va ese proceso con permiso de administrador?
    fn elevated(pid: u32) -> Option<bool> {
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut token = HANDLE::default();
            let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
            let _ = CloseHandle(process);
            opened.ok()?;
            let mut e = TOKEN_ELEVATION::default();
            let mut n = 0u32;
            let read = GetTokenInformation(token, TokenElevation, Some(&mut e as *mut _ as *mut c_void), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut n);
            let _ = CloseHandle(token);
            read.ok()?;
            Some(e.TokenIsElevated != 0)
        }
    }

    fn open(name: &str) -> io::Result<File> {
        let start = Instant::now();
        loop {
            // Quien está al otro lado no puede hacerse pasar por quien llama.
            match OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(name) {
                // Ha entrado otro antes. Con muchos a la vez puede pasar muchas veces seguidas en un
                // momento: el límite es de tiempo, no de intentos.
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) && start.elapsed() < PATIENCE => {
                    let _ = unsafe { WaitNamedPipeW(pcw(&wide(name)), 500) };
                }
                r => return r,
            }
        }
    }

    pub fn hand_over(message: &[u8]) -> bool {
        let me = std::process::id();
        by_use().into_iter().filter(|pid| *pid != me).any(|pid| tell(pid, &door(pid), message))
    }

    pub(super) fn tell(pid: u32, name: &str, message: &[u8]) -> bool {
        let Ok(mut pipe) = open(name) else { return false };
        let mut server = 0u32;
        if unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut server) }.is_err() || server != pid {
            return false;
        }
        // Lo que se abre como administrador no va a una ventana que no lo es, ni al revés.
        if elevated(pid).is_none() || elevated(pid) != elevated(std::process::id()) {
            return false;
        }
        // Windows solo deja ponerse delante a quien se lo cede el que acaba de abrir el usuario.
        let _ = unsafe { AllowSetForegroundWindow(pid) };
        let message = message.to_vec();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(say(&mut pipe, &message).is_ok());
        });
        rx.recv_timeout(PATIENCE).unwrap_or(false)
    }

    fn pipe(name: &str, first: bool) -> io::Result<File> {
        let mode = if first { PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE } else { PIPE_ACCESS_DUPLEX };
        // Sin permisos propios, los de serie: escribir, solo el usuario (y los administradores).
        let h = unsafe { CreateNamedPipeW(pcw(&wide(name)), mode, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 64 * 1024, 64 * 1024, 0, None) };
        if h.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        // La cierra al soltarse.
        Ok(unsafe { File::from_raw_handle(h.0) })
    }

    pub fn listen(on: Heard) -> bool {
        listen_at(door(std::process::id()), on)
    }

    pub(super) fn listen_at(name: String, on: Heard) -> bool {
        let Ok(mut waiting) = pipe(&name, true) else { return false };
        std::thread::spawn(move || loop {
            if let Err(e) = unsafe { ConnectNamedPipe(HANDLE(waiting.as_raw_handle()), None) } {
                if e.code() != ERROR_PIPE_CONNECTED.to_hresult() {
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
            // Siempre hay una puerta más antes de atender: nadie la encuentra cerrada.
            let Ok(next) = pipe(&name, false) else { return };
            let mut client = std::mem::replace(&mut waiting, next);
            let on = on.clone();
            // Cada uno en su hilo: el que se quede a medias no hace esperar a los demás.
            std::thread::spawn(move || {
                if let Ok(words) = hear(&mut client) {
                    // Hasta que cierre él: antes, podría perderse la respuesta.
                    let _ = client.read(&mut [0u8]);
                    on(words);
                }
            });
        });
        true
    }

    pub fn bring_to_front() -> bool {
        let Some(h) = crate::extra::app_window() else { return false };
        unsafe {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h).as_bool()
        }
    }

    pub fn window_active() {}

    /// Los nombres que mira `packaging/windows/luna.iss`: en esta sesión y en las de otros usuarios.
    /// No se cierran: duran lo que el proceso.
    pub fn mark_running() {
        for name in ["LunaAbierta", r"Global\LunaAbierta"] {
            let _ = unsafe { CreateMutexW(None, false, pcw(&wide(name))) };
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{hear, profile, say, Heard};
    use std::fs::{DirBuilder, File};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// Suelta el turno al cerrarse.
    pub struct Lock(#[allow(dead_code)] File);

    /// La carpeta de las puertas: solo del usuario, y una por pantalla.
    fn doors() -> Option<PathBuf> {
        let screen = ["WAYLAND_DISPLAY", "DISPLAY"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty())).unwrap_or_default();
        let screen: String = screen.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let me = rustix::process::geteuid().as_raw();
        let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute() && p.is_dir());
        let dir = base.unwrap_or_else(std::env::temp_dir).join(format!("luna-{me}-{screen}{}", profile()));
        private(&dir, me).then_some(dir)
    }

    pub(super) fn private(dir: &Path, me: u32) -> bool {
        let _ = DirBuilder::new().mode(0o700).create(dir);
        std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && m.uid() == me && m.mode() & 0o077 == 0)
    }

    pub fn lock() -> Option<Lock> {
        let file = File::create(doors()?.join("turno")).ok()?;
        let start = Instant::now();
        while file.try_lock().is_err() {
            if start.elapsed() > Duration::from_secs(10) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Some(Lock(file))
    }

    pub fn hand_over(message: &[u8]) -> bool {
        doors().is_some_and(|dir| tell(&dir, message))
    }

    pub(super) fn tell(dir: &Path, message: &[u8]) -> bool {
        let last = std::fs::read_to_string(dir.join("ultima")).unwrap_or_default();
        let mut all: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "sock")).collect();
        all.sort_by_key(|p| p.file_stem().is_none_or(|s| s.to_string_lossy() != last.trim()));
        for door in all {
            match UnixStream::connect(&door) {
                Ok(mut s) => {
                    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
                    let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
                    if say(&mut s, message).is_ok() {
                        return true;
                    }
                }
                // De una ventana que se cerró de golpe.
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                    let _ = std::fs::remove_file(&door);
                }
                Err(_) => {}
            }
        }
        false
    }

    pub fn listen(on: Heard) -> bool {
        doors().is_some_and(|dir| listen_at(&dir, std::process::id(), on))
    }

    pub(super) fn listen_at(dir: &Path, pid: u32, on: Heard) -> bool {
        let door = dir.join(format!("{pid}.sock"));
        // Si está, es de un proceso anterior con el mismo número.
        let _ = std::fs::remove_file(&door);
        let Ok(listener) = UnixListener::bind(&door) else { return false };
        std::thread::spawn(move || {
            for client in listener.incoming() {
                let Ok(mut client) = client else {
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                };
                let on = on.clone();
                std::thread::spawn(move || {
                    let _ = client.set_read_timeout(Some(Duration::from_secs(3)));
                    if let Ok(words) = hear(&mut client) {
                        on(words);
                    }
                });
            }
        });
        true
    }

    /// En Wayland no se puede desde fuera: se le pide a la ventana.
    pub fn bring_to_front() -> bool {
        false
    }

    pub fn window_active() {
        if let Some(dir) = doors() {
            let _ = std::fs::write(dir.join("ultima"), std::process::id().to_string());
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub struct Lock;

    pub fn lock() -> Option<Lock> {
        None
    }

    pub fn hand_over(_message: &[u8]) -> bool {
        false
    }

    pub fn listen(_on: super::Heard) -> bool {
        false
    }

    pub fn bring_to_front() -> bool {
        false
    }

    pub fn window_active() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_mensaje_va_y_vuelve() {
        let words: Vec<OsString> = ["dir", "/con espacios/ñ 日", "", "a\nb"].map(OsString::from).to_vec();
        assert_eq!(decode(&encode(&words)), Some(words));
        assert_eq!(decode(&encode(&[])), Some(vec![]));
        for bad in [&b""[..], b"\x01\0\0\0", b"\x01\0\0\0\xff\0\0\0x", b"\0\0\0\0sobra", b"\xff\xff\xff\xff"] {
            assert_eq!(decode(bad), None, "{bad:?}");
        }
    }

    /// Una ventana que escucha y muchas carpetas abiertas a la vez: llegan todas.
    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn varias_a_la_vez() {
        const MANY: usize = 40;
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let on: Heard = std::sync::Arc::new(move |w| tx.lock().unwrap().send(w).unwrap());
        #[cfg(windows)]
        let tell = {
            let name = format!(r"\\.\pipe\luna-prueba-{}", std::process::id());
            assert!(!imp::tell(std::process::id(), &name, &encode(&[])), "aún no hay nadie");
            assert!(imp::listen_at(name.clone(), on));
            move |m: &[u8]| imp::tell(std::process::id(), &name, m)
        };
        #[cfg(target_os = "linux")]
        let tell = {
            let dir = std::env::temp_dir().join(format!("luna-puertas-{}", std::process::id()));
            assert!(imp::private(&dir, rustix::process::geteuid().as_raw()));
            // La puerta de una ventana que ya no está se quita.
            drop(std::os::unix::net::UnixListener::bind(dir.join("1.sock")).unwrap());
            assert!(!imp::tell(&dir, &encode(&[])), "aún no hay nadie");
            assert!(!dir.join("1.sock").exists());
            assert!(imp::listen_at(&dir, 2, on));
            move |m: &[u8]| imp::tell(&dir, m)
        };
        std::thread::scope(|s| {
            for i in 0..MANY {
                let tell = &tell;
                s.spawn(move || assert!(tell(&encode(&[OsString::from(format!("carpeta {i}"))])), "{i}"));
            }
        });
        let mut got: Vec<OsString> = (0..MANY).flat_map(|_| rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap()).collect();
        got.sort();
        let mut want: Vec<OsString> = (0..MANY).map(|i| format!("carpeta {i}").into()).collect();
        want.sort();
        assert_eq!(got, want);
        // La de Linux; en Windows no hay ninguna.
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("luna-puertas-{}", std::process::id())));
    }
}
