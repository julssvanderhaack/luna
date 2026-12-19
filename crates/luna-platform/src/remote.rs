//! Remote servers through GVFS (REM) and the SFTP servers of the local
//! network through Avahi (DSC): the programs `gio`, `gvfsd-fuse`,
//! `systemd-run` and `avahi-browse`, started here and nowhere else. What
//! their output means is `luna_core::remote` and `luna_core::discovery`.
//!
//! Only on Linux. Elsewhere [`SUPPORTED`] is false and the window offers
//! none of it (REM, «Windows»: a client of its own would be needed).
//!
//! Every function here waits: call them from a thread of their own.

use luna_core::discovery::Services;
use luna_core::proc::{self, Cmd};
use luna_core::remote::{self, Mount, Prompt, Step, Talk};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Can servers be mounted, and the network looked at, on this system?
pub const SUPPORTED: bool = cfg!(target_os = "linux");

/// REM-11: how long `gio info` may take.
const INFO_LIMIT: Duration = Duration::from_secs(8);
/// REM-16: how long unmounting may take.
const UNMOUNT_LIMIT: Duration = Duration::from_secs(30);
/// How long `gio mount` may go on with no question on screen. REM-12 sets
/// none; this one only keeps a server that never answers from holding the
/// connection for ever.
pub const MOUNT_LIMIT: Duration = Duration::from_secs(120);

/// REM-01: where GVFS shows what it mounted, `/run/user/<uid>/gvfs`.
pub fn gvfs_root() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        Some(PathBuf::from(format!("/run/user/{}/gvfs", uzers::get_current_uid())))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// What the commands are, for the tests to look at.
pub fn info_command(uri: &str) -> Cmd {
    Cmd::new("gio").args(["info", uri]).env("LC_ALL", "C")
}

/// REM-12: the password is never here, only on its standard input.
pub fn mount_command(uri: &str) -> Cmd {
    Cmd::new("gio").args(["mount", uri]).env("LC_ALL", "C")
}

pub fn unmount_command(uri: &str) -> Cmd {
    Cmd::new("gio").args(["mount", "-u", uri])
}

/// DSC-01: parsable, resolved, no database; without `-t` it goes on.
pub fn browse_command() -> Cmd {
    Cmd::new("avahi-browse").args(["-p", "-r", "-k", "_sftp-ssh._tcp"])
}

/// REM-02.
pub fn fuse_running(root: &Path) -> bool {
    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    remote::fuse_running(&mounts, root)
}

/// REM-03: starts `gvfsd-fuse` when it is not serving `root`; `true` when
/// it is. As a user unit of its own so that it outlives Luna.
pub fn ensure_fuse(root: &Path) -> bool {
    if !SUPPORTED {
        return false;
    }
    if fuse_running(root) {
        return true;
    }
    let candidates = [
        "/usr/lib/gvfsd-fuse",
        "/usr/libexec/gvfsd-fuse",
        "/usr/lib/gvfs/gvfsd-fuse",
        "/usr/libexec/gvfs/gvfsd-fuse",
    ];
    let Some(bin) = candidates.iter().map(Path::new).find(|p| proc::runnable(p)) else {
        return false;
    };
    let _ = std::fs::create_dir_all(root);
    let unit = Cmd::new("systemd-run")
        .args(["--user", "--collect", "--quiet", "--unit=luna-gvfsd-fuse"])
        .arg(bin)
        .arg("-f")
        .arg(root);
    let started = proc::run(&unit, None, Some(Duration::from_secs(10)), None).is_ok_and(|o| o.ok());
    if !started {
        // On its own; someone has to collect it when it ends.
        if let Ok(mut child) = Cmd::new(bin).arg(root).spawn(Stdio::null(), Stdio::null(), Stdio::null()) {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
    let begun = Instant::now();
    while !fuse_running(root) && begun.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(50));
    }
    // Its root lists nothing until it has asked gvfsd for the mounts.
    std::thread::sleep(Duration::from_millis(600));
    fuse_running(root)
}

/// REM-04: the servers mounted, also by other programs. The bridge is
/// started the first time in the life of the program (REM-03).
pub fn mounts(root: &Path) -> Vec<Mount> {
    static TRIED: std::sync::Once = std::sync::Once::new();
    TRIED.call_once(|| {
        ensure_fuse(root);
    });
    mounts_in(root)
}

/// The same for a folder given, with no bridge to start (the tests).
pub fn mounts_in(root: &Path) -> Vec<Mount> {
    let names = std::fs::read_dir(root)
        .map(|dir| {
            dir.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    remote::mounts(root, names)
}

/// REM-11: where GVFS shows `uri`, when it is mounted.
pub fn local_path(uri: &str) -> Option<PathBuf> {
    let out = proc::run(&info_command(uri), None, Some(INFO_LIMIT), None).ok()?;
    remote::local_path(&out.stdout_text()).filter(|p| p.exists())
}

/// How connecting ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connected {
    /// Mounted (or it already was), and its folder.
    Opened(PathBuf),
    /// REM-14: mounted, but its folder is not under the root.
    NoFolder,
    /// REM-14: the reason, empty when there is none to tell.
    Failed(String),
    /// REM-10.
    NoBridge,
    /// The user cancelled a question.
    Cancelled,
    /// More than [`MOUNT_LIMIT`] with no answer.
    TooLong,
}

/// REM-10 to 14: mounts `uri` (with no password in it) and says where it
/// is. `password`, the one that was in the address, answers the first
/// question for one. `ask` puts a question to the user and waits: `None`
/// cancels, and `gio` is stopped.
pub fn connect(uri: &str, password: Option<String>, root: &Path, mut ask: impl FnMut(Prompt) -> Option<String>) -> Connected {
    if !ensure_fuse(root) {
        return Connected::NoBridge;
    }
    if let Some(path) = local_path(uri) {
        return Connected::Opened(path);
    }
    let mut child = match mount_command(uri).spawn(Stdio::piped(), Stdio::piped(), Stdio::piped()) {
        Ok(child) => child,
        Err(proc::RunError::Missing(_)) => return Connected::Failed(String::new()),
        Err(proc::RunError::Io(e)) => return Connected::Failed(e),
    };
    // Both streams to one channel, as they come: the questions are on
    // standard output, the complaints on the other.
    let (tx, rx) = channel::<Vec<u8>>();
    let pipes: Vec<Box<dyn std::io::Read + Send>> = [
        child.stdout.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
        child.stderr.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
    ]
    .into_iter()
    .flatten()
    .collect();
    for mut pipe in pipes {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);
    let mut stdin = child.stdin.take();
    let mut talk = Talk::new(password);
    let mut quiet_since = Instant::now();
    let stop = |child: &mut std::process::Child| {
        let _ = child.kill();
        let _ = child.wait();
    };
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(bytes) => {
                let step = talk.feed(&String::from_utf8_lossy(&bytes));
                let answer = match step {
                    None => continue,
                    Some(Step::Reply(line)) => Some(line),
                    Some(Step::Ask(prompt)) => {
                        let answer = ask(prompt);
                        quiet_since = Instant::now();
                        answer
                    }
                };
                let Some(mut line) = answer else {
                    stop(&mut child);
                    return Connected::Cancelled;
                };
                line.push('\n');
                if let Some(pipe) = stdin.as_mut() {
                    let _ = pipe.write_all(line.as_bytes());
                    let _ = pipe.flush();
                }
                talk.answered();
            }
            Err(RecvTimeoutError::Timeout) => {
                if quiet_since.elapsed() > MOUNT_LIMIT {
                    stop(&mut child);
                    return Connected::TooLong;
                }
            }
            // Both streams closed: it is over.
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(stdin);
    let (code, _, _) = proc::wait(&mut child, Some(Duration::from_secs(5)), None);
    match talk.outcome(code == Some(0)) {
        Err(reason) => Connected::Failed(reason),
        Ok(()) => match local_path(uri) {
            Some(path) => Connected::Opened(path),
            None => Connected::NoFolder,
        },
    }
}

/// REM-16: `Err` with what `gio` said.
pub fn unmount(uri: &str) -> Result<(), String> {
    match proc::run(&unmount_command(uri), None, Some(UNMOUNT_LIMIT), None) {
        Ok(out) if out.ok() => Ok(()),
        Ok(out) => Err(out.stderr_text().trim().to_string()),
        Err(proc::RunError::Missing(name)) => Err(name),
        Err(proc::RunError::Io(e)) => Err(e),
    }
}

/// REM-06, SID-28: «Añadir a marcadores» of a server keeps its address in
/// the bookmarks file, at the end, once. The lines of local folders are
/// left as they are.
/// SID-26 for a server's bookmark: `Some(label)` gives it that label (an
/// empty one takes it away), `None` takes the bookmark out. The other
/// lines stay as they are.
pub fn edit_bookmark(file: &Path, uri: &str, label: Option<&str>) -> std::io::Result<()> {
    let old = std::fs::read_to_string(file)?;
    let mut text = String::new();
    for line in old.lines() {
        if line.trim().split(' ').next() != Some(uri) {
            text.push_str(line);
            text.push('\n');
            continue;
        }
        match label.map(str::trim) {
            None => {}
            Some("") => {
                text.push_str(uri);
                text.push('\n');
            }
            Some(label) => {
                text.push_str(uri);
                text.push(' ');
                text.push_str(label);
                text.push('\n');
            }
        }
    }
    write_whole(file, &text)
}

/// Whole or not at all, where a link points, as `save_bookmarks` does.
fn write_whole(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let target = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let mut temp = target.clone().into_os_string();
    temp.push(format!(".luna-{}", std::process::id()));
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, &target).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

pub fn add_bookmark(file: &Path, uri: &str) -> std::io::Result<()> {
    let old = std::fs::read_to_string(file).unwrap_or_default();
    if old.lines().any(|l| l.split(' ').next() == Some(uri)) {
        return Ok(());
    }
    let mut text = old;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(uri);
    text.push('\n');
    write_whole(file, &text)
}

/// This machine's name (DSC-04).
pub fn host_name() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// The one `avahi-browse` of the program, to stop it when the window closes.
static BROWSER: Mutex<Option<std::process::Child>> = Mutex::new(None);

/// DSC-01: one `avahi-browse` for the whole life of the program; `changed`
/// gets the list each time it changes. It returns when the program ends,
/// at once when there is none (no message, DSC-01) or when one is already
/// running. Call it from a thread of its own.
pub fn discover(mut changed: impl FnMut(&Services)) {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !SUPPORTED || STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let Ok(mut child) = browse_command().spawn(Stdio::null(), Stdio::piped(), Stdio::null()) else {
        return;
    };
    let Some(out) = child.stdout.take() else { return };
    if let Ok(mut slot) = BROWSER.lock() {
        *slot = Some(child);
    }
    let own = host_name();
    let mut services = Services::default();
    let mut lines = std::io::BufReader::new(out);
    let mut line = Vec::new();
    while std::io::BufRead::read_until(&mut lines, b'\n', &mut line).is_ok_and(|n| n > 0) {
        if services.feed(&line, &own) {
            changed(&services);
        }
        line.clear();
    }
    stop_discovery();
}

/// DSC-01, SID-33: the `avahi-browse` goes with the window.
pub fn stop_discovery() {
    let child = BROWSER.lock().ok().and_then(|mut slot| slot.take());
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sid_26_a_servers_bookmark_renamed_and_taken_out() {
        let dir = std::env::temp_dir().join(format!("luna-rs-marcadores-{}", std::process::id()));
        let file = dir.join("bookmarks");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, "file:///home/ana/Fotos\nsftp://nas/x/\nsmb://caja/c Caja\n").unwrap();
        edit_bookmark(&file, "sftp://nas/x/", Some("  El NAS ")).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "file:///home/ana/Fotos\nsftp://nas/x/ El NAS\nsmb://caja/c Caja\n"
        );
        edit_bookmark(&file, "smb://caja/c", Some("")).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "file:///home/ana/Fotos\nsftp://nas/x/ El NAS\nsmb://caja/c\n"
        );
        edit_bookmark(&file, "sftp://nas/x/", None).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "file:///home/ana/Fotos\nsmb://caja/c\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rem_11_12_16_dsc_01_the_commands() {
        let info = info_command("sftp://h/");
        assert_eq!(info.argv(), ["info", "sftp://h/"]);
        assert_eq!(info.env, [("LC_ALL".to_string(), "C".to_string())]);
        assert_eq!(mount_command("sftp://ana@h/").argv(), ["mount", "sftp://ana@h/"]);
        assert_eq!(unmount_command("sftp://h/").argv(), ["mount", "-u", "sftp://h/"]);
        assert_eq!(browse_command().argv(), ["-p", "-r", "-k", "_sftp-ssh._tcp"]);
    }

    #[test]
    fn rem_04_the_mounts_of_a_folder() {
        let dir = std::env::temp_dir().join(format!("luna-rs-remote-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sftp:host=b,user=u")).unwrap();
        std::fs::create_dir_all(dir.join("ftp:host=a")).unwrap();
        std::fs::write(dir.join("not-a-mount"), b"").unwrap();
        let labels: Vec<String> = mounts_in(&dir).into_iter().map(|m| m.label).collect();
        assert_eq!(labels, ["a (FTP)", "u@b (SSH)"]);
        assert!(mounts_in(&dir.join("missing")).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rem_06_a_server_as_a_bookmark() {
        let dir = std::env::temp_dir().join(format!("luna-rs-remote-bm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("gtk-3.0").join("bookmarks");
        add_bookmark(&file, "sftp://ana@casa/").unwrap();
        std::fs::write(&file, "file:///srv/datos Datos\nsftp://ana@casa/").unwrap();
        add_bookmark(&file, "smb://nas/fotos/").unwrap();
        add_bookmark(&file, "sftp://ana@casa/").unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, "file:///srv/datos Datos\nsftp://ana@casa/\nsmb://nas/fotos/\n");
        // The local ones are still read as they were.
        assert_eq!(crate::bookmarks_in(&file).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rem_01_the_root() {
        if SUPPORTED {
            let root = gvfs_root().unwrap();
            assert!(root.starts_with("/run/user"));
            assert!(root.ends_with("gvfs"));
        } else {
            assert_eq!(gvfs_root(), None);
        }
    }
}
