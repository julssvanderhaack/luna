//! Proceso en ConPTY (WIN32-28) con el bucle de E/S de `alacritty_terminal`, más un
//! envoltorio del pty que lee a la vez las OSC de integración con el shell.

use std::borrow::Cow;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoopSender, Msg};
use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite};
use alacritty_terminal::vte::ansi::Rgb;

use crate::osc::{OscEvent, OscScanner};
use crate::wsl::{Linux, Waiting};

/// Estado compartido entre la interfaz y el hilo del pty.
pub(crate) struct Shared {
    /// Contexto de egui para pedir repintado cuando llega salida.
    pub ctx: Mutex<Option<egui::Context>>,
    /// Canal hacia el bucle de E/S (escribir, redimensionar, parar).
    pub sender: OnceLock<EventLoopSender>,
    /// El hijo terminó, y con qué código.
    pub status: Mutex<Option<i32>>,
    pub exited: AtomicBool,
    /// Indicadores vistos (OSC 133;A).
    pub prompts: AtomicU64,
    /// Último aviso del shell: indicador (OSC 133;A) y no orden empezada (OSC 133;C).
    pub at_prompt: AtomicBool,
    /// Última carpeta comunicada por el shell, pendiente de entregar.
    pub cwd: Mutex<Option<PathBuf>>,
    /// Tamaño actual (para responder a las consultas de tamaño).
    pub size: Mutex<WindowSize>,
    /// Paleta actual: 0‥15 ANSI, 16 texto, 17 fondo, 18 cursor (consultas OSC 4/10/11).
    pub palette: Mutex<[Rgb; 19]>,
    /// El intérprete de WSL se presenta al arrancar, y con qué lo ha hecho.
    pub hello: bool,
    pub linux: OnceLock<Linux>,
    pub greeted: OnceLock<Instant>,
    /// Lo que espera a que el intérprete de Linux atienda.
    pub waiting: Mutex<Waiting>,
    /// Se ha visto a un editor leer una línea (pegado entre corchetes): su indicador avisa.
    pub edits: AtomicBool,
    /// Texto que el programa pide copiar (OSC 52), para la interfaz.
    pub clipboard: Mutex<Option<String>>,
}

impl Shared {
    pub fn new(size: WindowSize, hello: bool) -> Self {
        Shared {
            ctx: Mutex::new(None),
            sender: OnceLock::new(),
            exited: AtomicBool::new(false),
            status: Mutex::new(None),
            prompts: AtomicU64::new(0),
            at_prompt: AtomicBool::new(false),
            cwd: Mutex::new(None),
            size: Mutex::new(size),
            palette: Mutex::new([Rgb { r: 0, g: 0, b: 0 }; 19]),
            hello,
            linux: OnceLock::new(),
            greeted: OnceLock::new(),
            waiting: Mutex::default(),
            edits: AtomicBool::new(false),
            clipboard: Mutex::new(None),
        }
    }

    pub fn repaint(&self) {
        if let Some(ctx) = self.ctx.lock().unwrap().as_ref() {
            ctx.request_repaint();
        }
    }

    pub fn write(&self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if let Some(s) = self.sender.get() {
            let _ = s.send(Msg::Input(Cow::Owned(bytes)));
        }
    }
}

/// Receptor de eventos del emulador.
#[derive(Clone)]
pub(crate) struct Listener(pub Arc<Shared>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let sh = &self.0;
        match event {
            Event::Wakeup | Event::MouseCursorDirty | Event::CursorBlinkingChange => sh.repaint(),
            Event::ChildExit(status) => {
                *sh.status.lock().unwrap() = status.code();
                sh.exited.store(true, Ordering::SeqCst);
                sh.repaint();
            }
            Event::Exit => {
                sh.exited.store(true, Ordering::SeqCst);
                sh.repaint();
            }
            Event::PtyWrite(text) => sh.write(text.into_bytes()),
            Event::TextAreaSizeRequest(f) => {
                let size = *sh.size.lock().unwrap();
                sh.write(f(size).into_bytes());
            }
            Event::ColorRequest(index, f) => {
                let pal = *sh.palette.lock().unwrap();
                let i = match index {
                    0..=15 => Some(index),
                    256 => Some(16),
                    257 => Some(17),
                    258 => Some(18),
                    _ => None,
                };
                if let Some(i) = i {
                    sh.write(f(pal[i]).into_bytes());
                }
            }
            Event::ClipboardStore(_, text) => {
                *sh.clipboard.lock().unwrap() = Some(text);
                sh.repaint();
            }
            // Leer el portapapeles desde el programa (OSC 52) no se permite.
            Event::ClipboardLoad(..) | Event::Title(_) | Event::ResetTitle | Event::Bell => {}
        }
    }
}

/// Pty de ConPTY que, al leer, pasa la salida por el detector de OSC.
pub(crate) struct LunaPty {
    inner: tty::Pty,
    scanner: OscScanner,
    shared: Arc<Shared>,
}

impl LunaPty {
    pub fn new(inner: tty::Pty, shared: Arc<Shared>) -> Self {
        LunaPty { inner, scanner: OscScanner::new(), shared }
    }
}

impl io::Read for LunaPty {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.reader().read(buf)?;
        let shared = &self.shared;
        self.scanner.feed(&buf[..n], |ev| match ev {
            OscEvent::Cwd(p) => *shared.cwd.lock().unwrap() = Some(p),
            OscEvent::Prompt => {
                shared.prompts.fetch_add(1, Ordering::SeqCst);
                shared.at_prompt.store(true, Ordering::SeqCst);
            }
            OscEvent::Linux(l) => {
                if shared.hello {
                    let _ = shared.linux.set(l);
                    let _ = shared.greeted.set(Instant::now());
                }
            }
            OscEvent::CommandStart => {
                shared.at_prompt.store(false, Ordering::SeqCst);
            }
        });
        Ok(n)
    }
}

impl EventedReadWrite for LunaPty {
    type Reader = LunaPty;
    type Writer = <tty::Pty as EventedReadWrite>::Writer;

    unsafe fn register(
        &mut self,
        poll: &Arc<polling::Poller>,
        interest: polling::Event,
        mode: polling::PollMode,
    ) -> io::Result<()> {
        // SAFETY: el pty interior vive tanto como este envoltorio.
        unsafe { self.inner.register(poll, interest, mode) }
    }

    fn reregister(
        &mut self,
        poll: &Arc<polling::Poller>,
        interest: polling::Event,
        mode: polling::PollMode,
    ) -> io::Result<()> {
        self.inner.reregister(poll, interest, mode)
    }

    fn deregister(&mut self, poll: &Arc<polling::Poller>) -> io::Result<()> {
        self.inner.deregister(poll)
    }

    fn reader(&mut self) -> &mut Self::Reader {
        self
    }

    fn writer(&mut self) -> &mut Self::Writer {
        self.inner.writer()
    }
}

impl EventedPty for LunaPty {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        self.inner.next_child_event()
    }
}

impl OnResize for LunaPty {
    fn on_resize(&mut self, size: WindowSize) {
        self.inner.on_resize(size)
    }
}

/// ¿Tiene el proceso `pid` procesos hijos? (para saber si el shell está ocupado cuando no
/// hay integración con el indicador).
#[cfg(windows)]
pub(crate) fn has_children(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    // SAFETY: llamadas Win32 con estructuras inicializadas y el asa cerrada al final.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        let mut ok = Process32FirstW(snap, &mut entry) != 0;
        while ok {
            if entry.th32ParentProcessID == pid && entry.th32ProcessID != pid {
                found = true;
                break;
            }
            ok = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
        found
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn has_children(pid: u32) -> bool {
    // El grupo de un proceso y el que tiene el terminal en primer plano (proc(5)).
    let groups = |pid: &str| -> Option<(i32, i32)> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let mut fields = stat[stat.rfind(')')? + 1..].split_whitespace();
        Some((fields.nth(2)?.parse().ok()?, fields.nth(2)?.parse().ok()?))
    };
    let children = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap_or_default();
    let Some((shell, front)) = groups(&pid.to_string()) else { return !children.trim().is_empty() };
    // Lo que se ha dejado con `&` va en su propio grupo: no impide dar órdenes.
    front != shell || children.split_whitespace().any(|c| groups(c).is_some_and(|(g, _)| g == shell))
}

#[cfg(all(unix, not(target_os = "linux")))]
pub(crate) fn has_children(_pid: u32) -> bool { false }

/// Mata el proceso `pid` (el shell) sin esperar.
#[cfg(windows)]
pub(crate) fn kill(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    // SAFETY: asa abierta y cerrada aquí.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !h.is_null() {
            TerminateProcess(h, 1);
            CloseHandle(h);
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn close_shell(fd: std::os::fd::OwnedFd) {
    use rustix::event::{poll, PollFd, PollFlags};
    use rustix::process::{pidfd_send_signal, Signal};
    // El descriptor identifica al hijo original aunque se reutilice su PID.
    if pidfd_send_signal(&fd, Signal::HUP).is_err() {
        return;
    }
    let mut child = [PollFd::new(&fd, PollFlags::IN)];
    let start = std::time::Instant::now();
    loop {
        let left = std::time::Duration::from_secs(1).saturating_sub(start.elapsed());
        match poll(&mut child, Some(&left.try_into().unwrap())) {
            Err(rustix::io::Errno::INTR) if !left.is_zero() => continue,
            Ok(0) => { let _ = pidfd_send_signal(&fd, Signal::KILL); }
            _ => {}
        }
        break;
    }
}
