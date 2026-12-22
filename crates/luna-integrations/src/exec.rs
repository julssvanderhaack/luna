//! Búsqueda de programas externos y ejecución con tope de tiempo y cancelación (PROC-*).

use luna_core::bg::Cancel;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// Busca `name` (sin `.exe`) en las carpetas dadas y luego en el PATH.
/// `skip` descarta candidatos (p. ej. el gpg de MSYS que trae Git para Windows).
pub(crate) fn find_program(name: &str, first: &[PathBuf], skip: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let file = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    let mut dirs: Vec<PathBuf> = first.to_vec();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.into_iter()
        .filter(|d| d.is_absolute())
        .map(|d| d.join(&file))
        .find(|p| p.is_file() && !skip(p))
}

/// Carpeta de una variable de entorno (`%ProgramFiles%`…) más una subcarpeta.
pub(crate) fn env_dir(var: &str, sub: &str) -> Option<PathBuf> {
    std::env::var_os(var).filter(|v| !v.is_empty()).map(|v| PathBuf::from(v).join(sub))
}

/// Orden sin ventana de consola y, si se pide, con prioridad baja (en vez de `nice`).
pub(crate) fn command(program: &Path, low_priority: bool) -> Command {
    #[allow(unused_mut)]
    let mut c = luna_platform::hidden_command(program);
    #[cfg(windows)]
    if low_priority {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        c.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    #[cfg(not(windows))]
    let _ = low_priority;
    c
}

/// Resultado de un proceso terminado.
pub(crate) struct Captured {
    /// `None` si se mató (tope de tiempo o cancelación).
    pub status: Option<ExitStatus>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Captured {
    pub fn ok(&self) -> bool {
        self.status.map(|s| s.success()).unwrap_or(false)
    }
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

/// Lee en un hilo aparte. Si un nieto (p. ej. `gpg-agent`) hereda la tubería, el fin de archivo
/// no llega nunca: por eso se espera con tope tras salir el proceso.
fn reader(mut r: impl Read + Send + 'static) -> crossbeam_channel::Receiver<Vec<u8>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = r.read_to_end(&mut v);
        let _ = tx.send(v);
    });
    rx
}

/// Espera a un proceso; lo mata si vence `timeout` o se cancela. `None` = matado.
pub(crate) fn wait_or_kill(child: &mut Child, timeout: Option<Duration>, cancel: Option<&Cancel>) -> std::io::Result<Option<ExitStatus>> {
    let start = Instant::now();
    // Lo corto se recoge enseguida; a lo largo se le pregunta cada vez menos.
    let mut pause = Duration::from_millis(2);
    loop {
        if let Some(st) = child.try_wait()? {
            return Ok(Some(st));
        }
        let expired = timeout.map(|t| start.elapsed() >= t).unwrap_or(false);
        let cancelled = cancel.map(|c| c.is_cancelled()).unwrap_or(false);
        if expired || cancelled {
            let _ = child.kill();
            // PROC-01: se le espera como mucho 1 s.
            let until = Instant::now() + Duration::from_secs(1);
            while Instant::now() < until {
                if child.try_wait()?.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            return Ok(None);
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(40));
    }
}

/// Ejecuta y recoge la salida. Al acabar, por las buenas o por tardar más de `timeout`, no queda
/// en marcha nada de lo que haya lanzado.
pub(crate) fn capture_whole(cmd: Command, timeout: Duration) -> std::io::Result<Captured> {
    capture_in(cmd, None, Some(timeout), None, true)
}

/// Ejecuta y recoge la salida. `input` se escribe en la entrada estándar y se cierra.
pub(crate) fn capture(cmd: Command, input: Option<Vec<u8>>, timeout: Option<Duration>, cancel: Option<&Cancel>) -> std::io::Result<Captured> {
    capture_in(cmd, input, timeout, cancel, false)
}

fn capture_in(mut cmd: Command, input: Option<Vec<u8>>, timeout: Option<Duration>, cancel: Option<&Cancel>, whole: bool) -> std::io::Result<Captured> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn()?;
    let group = whole.then(|| luna_platform::ProcessGroup::of(&child)).flatten();
    if let (Some(data), Some(mut stdin)) = (input, child.stdin.take()) {
        std::thread::spawn(move || {
            let _ = stdin.write_all(&data);
        });
    }
    let out = reader(child.stdout.take().expect("stdout"));
    let err = reader(child.stderr.take().expect("stderr"));
    let status = wait_or_kill(&mut child, timeout, cancel)?;
    drop(group);
    let stdout = out.recv_timeout(Duration::from_secs(3)).unwrap_or_default();
    let stderr = err.recv_timeout(Duration::from_secs(3)).unwrap_or_default();
    Ok(Captured { status, stdout, stderr })
}

/// Las últimas `n` líneas no vacías de un texto.
pub(crate) fn last_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// Ejecuta hasta el final o hasta que se cancele; `live` recibe la salida según llega.
pub(crate) fn capture_live(mut cmd: Command, cancel: &Cancel, mut live: impl FnMut(&[u8]) + Send + 'static) -> std::io::Result<Captured> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let mut stdout = child.stdout.take().expect("stdout");
    let (tx, out) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        let (mut all, mut buf) = (Vec::new(), [0u8; 4096]);
        while let Ok(n @ 1..) = stdout.read(&mut buf) {
            live(&buf[..n]);
            all.extend_from_slice(&buf[..n]);
        }
        let _ = tx.send(all);
    });
    let err = reader(child.stderr.take().expect("stderr"));
    let status = wait_or_kill(&mut child, None, Some(cancel))?;
    let last = Duration::from_secs(3);
    Ok(Captured { status, stdout: out.recv_timeout(last).unwrap_or_default(), stderr: err.recv_timeout(last).unwrap_or_default() })
}

/// Ejecuta el programa y `f` va leyendo lo que escribe. Si se cancela, se mata al programa y `f`
/// ve el final de la salida.
pub(crate) fn stream<T>(mut cmd: Command, cancel: &Cancel, f: impl FnOnce(&mut dyn Read) -> T) -> std::io::Result<(T, Captured)> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let mut out = child.stdout.take().expect("stdout");
    let err = reader(child.stderr.take().expect("stderr"));
    let (got, status) = std::thread::scope(|s| {
        let end = s.spawn(|| wait_or_kill(&mut child, None, Some(cancel)));
        let got = f(&mut out);
        // Si ya no se lee más, que el programa no se quede esperando.
        drop(out);
        (got, end.join().unwrap_or(Ok(None)))
    });
    Ok((got, Captured { status: status?, stdout: Vec::new(), stderr: err.recv_timeout(Duration::from_secs(3)).unwrap_or_default() }))
}

/// Ejecuta el programa y `f` le va escribiendo en la entrada, que se cierra al acabar.
pub(crate) fn feed<T>(mut cmd: Command, cancel: &Cancel, f: impl FnOnce(&mut dyn Write) -> T) -> std::io::Result<(T, Captured)> {
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let mut input = child.stdin.take().expect("stdin");
    let out = reader(child.stdout.take().expect("stdout"));
    let err = reader(child.stderr.take().expect("stderr"));
    let (got, status) = std::thread::scope(|s| {
        let end = s.spawn(|| wait_or_kill(&mut child, None, Some(cancel)));
        let got = f(&mut input);
        drop(input);
        (got, end.join().unwrap_or(Ok(None)))
    });
    let last = Duration::from_secs(3);
    Ok((got, Captured { status: status?, stdout: out.recv_timeout(last).unwrap_or_default(), stderr: err.recv_timeout(last).unwrap_or_default() }))
}
