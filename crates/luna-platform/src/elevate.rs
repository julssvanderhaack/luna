//! Hacer algo como administrador (L20): un auxiliar que se lanza para una sola cosa y con el que
//! se habla por una tubería privada. Aquí están la tubería, el permiso (UAC) y cómo saber que hace
//! falta; lo que hace el auxiliar es cosa de quien llama.
//!
//! - La tubería la crea quien pide, antes de lanzar nada, y nadie puede haberla creado antes. Cada
//!   extremo comprueba qué proceso hay en el otro.
//! - No hay archivos temporales que otro programa pueda cambiar mientras se pide el permiso, ni
//!   queda nada con permisos en marcha.

/// Por qué no se ha podido hablar con el auxiliar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElevateError {
    /// El usuario ha dicho que no en la ventana de Windows.
    Refused,
    Other(String),
}

#[cfg(windows)]
pub use imp::*;

#[cfg(windows)]
mod imp {
    use super::ElevateError;
    use crate::win::{pcw, werr, wide};
    use std::ffi::c_void;
    use std::fs::{File, OpenOptions};
    use std::io::{self, BufRead, BufReader, Write};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use windows::Win32::Foundation::*;
    use windows::Win32::Storage::FileSystem::*;
    use windows::Win32::System::Pipes::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    const PIPE_PREFIX: &str = r"\\.\pipe\luna-admin-";

    struct Owned(HANDLE);

    impl Drop for Owned {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// Algo que no se repite entre dos peticiones.
    fn stamp() -> String {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        format!("{}-{:x}-{}", std::process::id(), now, N.fetch_add(1, Ordering::Relaxed))
    }

    /// Lanza `exe` con `args` seguidos de la tubería, el número de este proceso y el aviso de
    /// parar; le manda `request` y va dando cada línea que contesta, hasta que se va. `verb`:
    /// «runas» para pedir permiso de administrador; en las pruebas, «open».
    pub fn talk_helper(exe: &Path, args: &[String], verb: &str, request: &str, cancelled: &(dyn Fn() -> bool + Sync), on_line: &mut dyn FnMut(&str)) -> Result<(), ElevateError> {
        let other = |e: io::Error| ElevateError::Other(crate::io_error_text(&e));
        let name = format!("{PIPE_PREFIX}{}", stamp());
        let stop_name = format!(r"Local\luna-admin-stop-{}", stamp());

        let w = wide(&name);
        let pipe = unsafe { CreateNamedPipeW(pcw(&w), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 64 * 1024, 64 * 1024, 0, None) };
        if pipe.is_invalid() {
            return Err(other(io::Error::last_os_error()));
        }
        // La cierra al soltarse.
        let pipe = unsafe { File::from_raw_handle(pipe.0) };
        let w = wide(&stop_name);
        let stop = Owned(unsafe { CreateEventW(None, true, false, pcw(&w)) }.map_err(|e| other(werr(e)))?);

        let mut all = args.to_vec();
        all.extend([name.clone(), std::process::id().to_string(), stop_name]);
        let process = launch(exe, &all, verb)?;

        let (process_at, stop_at, over) = (process.0 .0 as usize, stop.0 .0 as usize, AtomicBool::new(false));
        std::thread::scope(|scope| {
            // Si el auxiliar se va sin llegar a conectar, alguien tiene que soltar la espera.
            scope.spawn(|| {
                unsafe { WaitForSingleObject(HANDLE(process_at as *mut c_void), INFINITE) };
                let _ = OpenOptions::new().read(true).write(true).open(&name);
            });
            scope.spawn(|| {
                while !over.load(Ordering::Relaxed) {
                    if cancelled() {
                        let _ = unsafe { SetEvent(HANDLE(stop_at as *mut c_void)) };
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
            let result = converse(pipe, process.0, request, on_line);
            over.store(true, Ordering::Relaxed);
            result
        })
    }

    fn converse(mut pipe: File, process: HANDLE, request: &str, on_line: &mut dyn FnMut(&str)) -> Result<(), ElevateError> {
        let gone = || ElevateError::Other("el auxiliar se ha cerrado sin contestar".into());
        let handle = HANDLE(pipe.as_raw_handle());
        if let Err(e) = unsafe { ConnectNamedPipe(handle, None) } {
            if e.code() != ERROR_PIPE_CONNECTED.to_hresult() {
                return Err(ElevateError::Other(e.message()));
            }
        }
        let mut client = 0u32;
        unsafe { GetNamedPipeClientProcessId(handle, &mut client) }.map_err(|e| ElevateError::Other(e.message()))?;
        // Solo se habla con el proceso que se acaba de lanzar.
        if client != unsafe { GetProcessId(process) } {
            return Err(gone());
        }
        pipe.write_all(request.as_bytes()).map_err(|_| gone())?;
        // Acaba cuando el auxiliar cierra su extremo.
        for line in BufReader::new(&pipe).lines() {
            match line {
                Ok(l) => on_line(&l),
                Err(_) => break,
            }
        }
        unsafe { WaitForSingleObject(process, INFINITE) };
        Ok(())
    }

    fn launch(exe: &Path, args: &[String], verb: &str) -> Result<Owned, ElevateError> {
        let _com = crate::ComGuard::new();
        let file = wide(exe);
        let params = wide(args.iter().map(|a| crate::quote_arg(a)).collect::<Vec<_>>().join(" "));
        let verb = wide(verb);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            hwnd: crate::extra::app_window().unwrap_or_default(),
            lpVerb: pcw(&verb),
            lpFile: pcw(&file),
            lpParameters: pcw(&params),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
            return Err(if e.code() == ERROR_CANCELLED.to_hresult() { ElevateError::Refused } else { ElevateError::Other(e.message()) });
        }
        if info.hProcess.is_invalid() {
            return Err(ElevateError::Other("no se puede esperar al auxiliar".into()));
        }
        Ok(Owned(info.hProcess))
    }

    /// El auxiliar: abre la tubería de quien lo ha lanzado y comprueba que es suya.
    pub fn open_parent_pipe(name: &str, parent: u32) -> io::Result<File> {
        if !name.starts_with(PIPE_PREFIX) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // Quien está al otro lado no puede hacerse pasar por el auxiliar.
        let pipe = OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(name)?;
        let mut server = 0u32;
        unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut server) }.map_err(werr)?;
        if server != parent {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(pipe)
    }

    /// El auxiliar: ¿han avisado de que hay que parar? Con el nombre del aviso.
    pub fn stop_signal(name: &str) -> impl Fn() -> bool {
        let w = wide(name);
        let event = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, pcw(&w)) }.ok().map(Owned);
        move || event.as_ref().is_some_and(|e| unsafe { WaitForSingleObject(e.0, 0) } == WAIT_OBJECT_0)
    }

    /// ¿Impide Windows quitar o cambiar de nombre `path` por falta de permisos? No toca nada.
    pub fn delete_denied(path: &Path) -> bool {
        let w = wide(crate::long_path(path));
        let opened = unsafe {
            CreateFileW(pcw(&w), DELETE.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, None)
        };
        match opened {
            Ok(h) => {
                let _ = unsafe { CloseHandle(h) };
                false
            }
            Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod other {
    use super::ElevateError;
    use std::path::Path;

    pub fn talk_helper(_: &Path, _: &[String], _: &str, _: &str, _: &(dyn Fn() -> bool + Sync), _: &mut dyn FnMut(&str)) -> Result<(), ElevateError> {
        Err(ElevateError::Other("no disponible en este sistema".into()))
    }

    pub fn open_parent_pipe(_: &str, _: u32) -> std::io::Result<std::fs::File> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub fn stop_signal(_: &str) -> impl Fn() -> bool {
        || false
    }

    pub fn delete_denied(_: &Path) -> bool {
        false
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub use other::*;

#[cfg(target_os = "linux")]
mod linux {
    use super::ElevateError;
    use std::fs::{File, DirBuilder};
    use std::io::{self, BufRead, BufReader, Write};
    use std::os::fd::{AsFd, OwnedFd};
    use std::os::unix::fs::DirBuilderExt;
    use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct PrivateDir(PathBuf);

    impl Drop for PrivateDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn private_dir() -> io::Result<PrivateDir> {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()))
            .unwrap_or_else(std::env::temp_dir);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        for _ in 0..32 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("luna-admin-{}-{now:x}-{n}", std::process::id()));
            match DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(PrivateDir(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(io::ErrorKind::AlreadyExists, "no se pudo crear un directorio privado"))
    }

    fn peer(stream: &UnixStream) -> io::Result<(i32, u32)> {
        let cred = rustix::net::sockopt::socket_peercred(stream.as_fd()).map_err(io::Error::from)?;
        Ok((cred.pid.as_raw_pid(), cred.uid.as_raw()))
    }

    /// Lanza `exe` con `args` seguidos de la tubería, el número de este proceso y el aviso de
    /// parar; le manda `request` y va dando cada línea que contesta, hasta que se va. `verb`:
    /// «runas» para pedir permiso de administrador; en las pruebas, «open».
    pub fn talk_helper(exe: &Path, args: &[String], verb: &str, request: &str, cancelled: &(dyn Fn() -> bool + Sync), on_line: &mut dyn FnMut(&str)) -> Result<(), ElevateError> {
        let dir = private_dir().map_err(|e| ElevateError::Other(format!("No se pudo preparar el canal del auxiliar: {e}")))?;
        let pipe_path = dir.0.join("pipe");
        let stop_path = dir.0.join("stop");
        let listener = UnixListener::bind(&pipe_path).map_err(|e| ElevateError::Other(format!("No se pudo abrir la tubería del auxiliar: {e}")))?;
        listener.set_nonblocking(true).map_err(|e| ElevateError::Other(e.to_string()))?;

        let mut all = args.to_vec();
        all.extend([
            pipe_path.to_string_lossy().into_owned(),
            std::process::id().to_string(),
            stop_path.to_string_lossy().into_owned(),
        ]);
        let mut process = launch(exe, &all, verb)?;

        let started = Instant::now();
        let mut cancel_since: Option<Instant> = None;
        let mut stop_sent = false;
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(ElevateError::Other(format!("No se pudo aceptar la conexión del auxiliar: {e}"))),
            }
            if cancelled() {
                if cancel_since.is_none() { cancel_since = Some(Instant::now()); }
                if !stop_sent {
                    stop_sent = true;
                    let _ = UnixDatagram::unbound().and_then(|s| s.send_to(&[1], &stop_path));
                }
                if cancel_since.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) {
                    let _ = process.kill();
                    let _ = process.wait();
                    return Err(ElevateError::Other("Cancelado.".into()));
                }
            }
            if let Ok(Some(status)) = process.try_wait() {
                let code = status.code();
                return Err(match code {
                    Some(126 | 127) if verb == "runas" => ElevateError::Refused,
                    _ => ElevateError::Other("el auxiliar se ha cerrado sin contestar".into()),
                });
            }
            if started.elapsed() > Duration::from_secs(300) {
                let _ = process.kill();
                let _ = process.wait();
                return Err(ElevateError::Other("El auxiliar de administrador no contesta.".into()));
            }
            std::thread::sleep(Duration::from_millis(15));
        };

        let (pid, uid) = peer(&stream).map_err(|e| ElevateError::Other(format!("No se pudo comprobar el auxiliar: {e}")))?;
        let ok = pid == process.id() as i32 || (verb == "runas" && uid == 0);
        if !ok {
            let _ = process.kill();
            let _ = process.wait();
            return Err(ElevateError::Other("el auxiliar no es el proceso lanzado".into()));
        }

        let result = std::thread::scope(|scope| {
            let over = Arc::new(AtomicBool::new(false));
            {
                let over = over.clone();
                let stop_path = stop_path.clone();
                scope.spawn(move || {
                    let socket = UnixDatagram::unbound().ok();
                    while !over.load(Ordering::Relaxed) {
                        if cancelled() {
                            if let Some(s) = &socket {
                                let _ = s.send_to(&[1], &stop_path);
                            }
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                });
            }
            let mut stream = stream;
            let result = converse(&mut stream, request, on_line);
            over.store(true, Ordering::Relaxed);
            result
        });
        let status = process.wait().map_err(|e| ElevateError::Other(e.to_string()))?;
        if let Err(why) = result {
            return Err(why);
        }
        if !status.success() && status.code().is_some_and(|c| matches!(c, 126 | 127)) && verb == "runas" {
            return Err(ElevateError::Refused);
        }
        Ok(())
    }

    /// El bucle de aviso para si se cancela; se para al cerrar el socket de la petición.
    /// Se implementa con un hilo que escucha `cancelled` mientras la conversación sigue.
    fn converse(stream: &mut UnixStream, request: &str, on_line: &mut dyn FnMut(&str)) -> Result<(), ElevateError> {
        let gone = || ElevateError::Other("el auxiliar se ha cerrado sin contestar".into());
        stream.write_all(request.as_bytes()).map_err(|_| gone())?;
        stream.flush().ok();
        let reader = BufReader::new(&*stream);
        for line in reader.lines() {
            match line {
                Ok(l) => on_line(&l),
                Err(_) => break,
            }
        }
        Ok(())
    }

    fn launch(exe: &Path, args: &[String], verb: &str) -> Result<Child, ElevateError> {
        let mut cmd = if verb == "runas" {
            let mut c = Command::new("pkexec");
            c.arg(exe);
            c
        } else {
            Command::new(exe)
        };
        cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd.spawn().map_err(|e| ElevateError::Other(if verb == "runas" { format!("No se pudo iniciar pkexec: {e}") } else { e.to_string() }))
    }

    /// El auxiliar: abre la tubería de quien lo ha lanzado y comprueba que es suya.
    pub fn open_parent_pipe(name: &str, parent: u32) -> io::Result<File> {
        let stream = UnixStream::connect(name)?;
        let (pid, _uid) = peer(&stream)?;
        if pid != parent as i32 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let fd: OwnedFd = stream.into();
        Ok(File::from(fd))
    }

    /// El auxiliar: ¿han avisado de que hay que parar? Con el nombre del aviso.
    pub fn stop_signal(name: &str) -> impl Fn() -> bool {
        let socket = UnixDatagram::bind(name).ok();
        if let Some(s) = &socket { let _ = s.set_nonblocking(true); }
        let stopped = AtomicBool::new(false);
        move || {
            if stopped.load(Ordering::Relaxed) { return true; }
            let Some(s) = &socket else { return false; };
            let mut buf = [0u8; 16];
            match s.recv(&mut buf) {
                Ok(_) => {
                    stopped.store(true, Ordering::Relaxed);
                    true
                }
                Err(_) => false,
            }
        }
    }

    /// ¿Impide el sistema quitar o cambiar de nombre `path` por falta de permisos? No toca nada.
    pub fn delete_denied(path: &Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        let Some(parent) = path.parent() else { return false };
        let parent = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
        if rustix::fs::access(parent, rustix::fs::Access::WRITE_OK | rustix::fs::Access::EXEC_OK).is_err() {
            return true;
        }
        // Un directorio con sticky bit (como /tmp) solo deja quitar lo propio.
        let Ok(meta) = std::fs::metadata(parent) else { return false };
        if meta.mode() & 0o1000 != 0 {
            let uid = rustix::process::geteuid().as_raw();
            if let Ok(target) = std::fs::symlink_metadata(path) {
                if target.uid() != uid && uid != 0 && meta.uid() != uid {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(target_os = "linux")]
pub use linux::*;

/// ¿Impide Windows crear en `dir` una carpeta (o un archivo) por falta de permisos? Lo prueba con
/// uno que quita enseguida.
pub fn create_denied(dir: &std::path::Path, folder: bool) -> bool {
    let probe = dir.join(format!(".luna-permiso-{}", std::process::id()));
    let made = if folder { std::fs::create_dir(&probe) } else { std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).map(|_| ()) };
    match made {
        Ok(()) => {
            let _ = if folder { std::fs::remove_dir(&probe) } else { std::fs::remove_file(&probe) };
            false
        }
        Err(e) => e.kind() == std::io::ErrorKind::PermissionDenied,
    }
}
