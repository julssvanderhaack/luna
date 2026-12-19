//! Folders only root can read (ADM-04 to 07): the helper that runs as
//! root and the way Luna talks to it. What the requests are, and the copy
//! engine, are `luna_core::admin`.
//!
//! - [`Local`] does each operation on the files themselves. It is what the
//!   helper runs, and what the tests run as the plain user.
//! - [`serve`] is the helper: `luna-rs --admin-helper`, started by `pkexec`
//!   (polkit asks for the password; it never passes through Luna). It
//!   reads requests on its standard input, answers on its standard output,
//!   and ends when Luna closes the pipe or after [`IDLE`] with nothing to
//!   do, so a password is not good for ever (ADM-05: «caducidad»).
//! - [`Helper`] is Luna's side: one helper for the whole program, started
//!   the first time it is needed, one request at a time (one password
//!   dialog, not one per thread), started again once if it went away.
//!
//! Only on Linux. Elsewhere [`SUPPORTED`] is false and the window offers
//! none of it (ADM, «Windows»: an elevated helper of its own, with UAC).
//!
//! Every function of the helper waits: call them from a thread of their own.

use luna_core::admin::{self as adm, ByWire, Failure, Item, Op, Ops, Reply, Type, Why, Wire};
use luna_core::proc::Cmd;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// Can administrator's folders be opened on this system?
pub const SUPPORTED: bool = cfg!(target_os = "linux");

/// The argument that makes `luna-rs` the helper.
pub const HELPER_ARG: &str = "--admin-helper";

/// The helper ends after this long with no request (polkit, too, keeps a
/// password only for a few minutes).
pub const IDLE: Duration = Duration::from_secs(5 * 60);
/// How long the password may take to be typed (the limit CHO-20 gives pkexec).
pub const START_LIMIT: Duration = Duration::from_secs(5 * 60);
/// How long the helper may be silent in the middle of a request. A copy
/// says how far it is every 4 MiB, so only a helper that hangs gets here.
pub const REPLY_LIMIT: Duration = Duration::from_secs(120);

/// ADM-17: progress is told every this many bytes.
const PROGRESS_STEP: u64 = 4 << 20;

// ---- the files themselves ----

/// The operations done on the files with the rights of whoever runs them.
#[derive(Default)]
pub struct Local {
    /// Who is given what is made outside root's folders (ADM-13): the user
    /// who started the helper. `None` gives nothing away.
    pub give_to: Option<(u32, u32)>,
}

fn fail(e: io::Error) -> Failure {
    Failure::of(&e)
}

fn mtime_of(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

fn time_of(secs: i64) -> std::time::SystemTime {
    if secs >= 0 {
        std::time::UNIX_EPOCH + Duration::from_secs(secs as u64)
    } else {
        std::time::UNIX_EPOCH - Duration::from_secs(secs.unsigned_abs())
    }
}

#[cfg(unix)]
fn mode_uid(meta: &std::fs::Metadata) -> (u32, u32) {
    use std::os::unix::fs::MetadataExt as _;
    (meta.mode(), meta.uid())
}

#[cfg(not(unix))]
fn mode_uid(_meta: &std::fs::Metadata) -> (u32, u32) {
    (0, 0)
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

/// ADM-08: one item, not following it if it is a link; then a link takes
/// its target's data, and is broken if there is none.
fn item_of(path: &Path) -> io::Result<Item> {
    let own = std::fs::symlink_metadata(path)?;
    let t = own.file_type();
    let kind = if t.is_symlink() {
        Type::Link
    } else if t.is_dir() {
        Type::Dir
    } else if t.is_file() {
        Type::File
    } else {
        Type::Other
    };
    let mut meta = own;
    let (mut broken, mut link_target) = (false, None);
    if kind == Type::Link {
        link_target = std::fs::read_link(path).ok();
        match std::fs::metadata(path) {
            Ok(target) => meta = target,
            Err(_) => broken = true,
        }
    }
    let (mode, uid) = mode_uid(&meta);
    Ok(Item {
        name: path.file_name().map(|n| n.to_owned()).unwrap_or_default(),
        kind,
        is_dir: meta.is_dir(),
        broken,
        size: if meta.is_dir() { 0 } else { meta.len() },
        mode,
        uid,
        mtime: mtime_of(&meta),
        link_target,
    })
}

/// A rename that never replaces: at once where the system can (Linux),
/// looking first elsewhere.
fn rename_to_free(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{renameat_with, RenameFlags, CWD};
        match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
            Ok(()) => return Ok(()),
            Err(e) if e == rustix::io::Errno::INVAL || e == rustix::io::Errno::NOSYS => {}
            Err(e) => return Err(e.into()),
        }
    }
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(from, to)
}

impl Ops for Local {
    fn list(&self, dir: &Path) -> Result<Vec<Item>, Failure> {
        let mut out = Vec::new();
        // One item that fails does not hide the rest.
        for e in std::fs::read_dir(dir).map_err(fail)?.flatten() {
            if let Ok(item) = item_of(&e.path()) {
                out.push(item);
            }
        }
        Ok(out)
    }

    fn stat(&self, path: &Path) -> Result<Option<Item>, Failure> {
        match item_of(path) {
            Ok(item) => Ok(Some(item)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(fail(e)),
        }
    }

    /// ADM-10: `remove_dir_all` never follows a link and stops at the
    /// first error.
    fn remove(&self, path: &Path) -> Result<(), Failure> {
        let meta = std::fs::symlink_metadata(path).map_err(fail)?;
        if meta.is_dir() {
            std::fs::remove_dir_all(path).map_err(fail)
        } else {
            std::fs::remove_file(path).map_err(fail)
        }
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        rename_to_free(from, to).map_err(fail)
    }

    fn make_dir(&self, path: &Path) -> Result<(), Failure> {
        std::fs::create_dir(path).map_err(fail)
    }

    fn make_file(&self, path: &Path) -> Result<(), Failure> {
        std::fs::OpenOptions::new().write(true).create_new(true).open(path).map(drop).map_err(fail)
    }

    fn symlink(&self, target: &Path, at: &Path) -> Result<(), Failure> {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, at).map_err(fail)
        }
        #[cfg(not(unix))]
        {
            let _ = (target, at);
            Err(Failure::of(&io::ErrorKind::Unsupported.into()))
        }
    }

    /// ADM-13: made new with the default permissions, filled, and only then
    /// given the source's (`& 0777`, no setuid even for an instant) and its
    /// modification time. A copy that fails is not left half done.
    fn copy_file(&self, from: &Path, to: &Path, progress: &mut dyn FnMut(u64)) -> Result<(), Failure> {
        let meta = std::fs::symlink_metadata(from).map_err(fail)?;
        if !meta.is_file() {
            // A pipe would wait for ever, a device would read for ever.
            return Err(Failure::new(Why::NotSupported, format!("{}: no es un archivo normal", from.display())));
        }
        let mut src = std::fs::File::open(from).map_err(fail)?;
        let mut dst = std::fs::OpenOptions::new().write(true).create_new(true).open(to).map_err(fail)?;
        let copied = (|| -> io::Result<()> {
            let mut buf = vec![0u8; 1 << 20];
            let mut pending = 0u64;
            loop {
                let n = src.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                dst.write_all(&buf[..n])?;
                pending += n as u64;
                if pending >= PROGRESS_STEP {
                    progress(pending);
                    pending = 0;
                }
            }
            if pending > 0 {
                progress(pending);
            }
            let (mode, _) = mode_uid(&meta);
            if cfg!(unix) {
                set_mode(to, mode & 0o777)?;
            }
            dst.set_modified(meta.modified()?)?;
            Ok(())
        })();
        if let Err(e) = copied {
            drop(dst);
            let _ = std::fs::remove_file(to);
            return Err(fail(e));
        }
        Ok(())
    }

    /// ADM-13: a folder once its contents are in. A link is left alone.
    fn finish(&self, path: &Path, mode: u32, mtime: i64) -> Result<(), Failure> {
        let meta = std::fs::symlink_metadata(path).map_err(fail)?;
        if meta.file_type().is_symlink() {
            return Ok(());
        }
        let keep = if meta.is_dir() { 0o1777 } else { 0o777 };
        set_mode(path, mode & keep).map_err(fail)?;
        let file = std::fs::File::open(path).map_err(fail)?;
        file.set_modified(time_of(mtime)).map_err(fail)
    }

    fn give(&self, path: &Path) -> Result<(), Failure> {
        let Some((_uid, _gid)) = self.give_to else { return Ok(()) };
        #[cfg(unix)]
        {
            std::os::unix::fs::lchown(path, Some(_uid), Some(_gid)).map_err(fail)
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            Ok(())
        }
    }
}

// ---- the helper ----

/// The helper: `ready`, then each request answered, until the pipe closes,
/// a request is not one it knows, or [`IDLE`] passes. The exit code.
pub fn serve(input: Box<dyn Read + Send>, output: &mut dyn Write, ops: &dyn Ops, idle: Duration) -> i32 {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut input = input;
        loop {
            let frame = adm::read_frame(&mut input);
            let end = !matches!(frame, Ok(Some(_)));
            if tx.send(frame).is_err() || end {
                return;
            }
        }
    });
    let send = |out: &mut dyn Write, r: &Reply| -> bool {
        let fields = r.fields();
        let refs: Vec<&[u8]> = fields.iter().map(Vec::as_slice).collect();
        adm::write_frame(out, &refs).is_ok()
    };
    if !send(output, &Reply::Ready) {
        return 1;
    }
    loop {
        let fields = match rx.recv_timeout(idle) {
            Ok(Ok(Some(fields))) => fields,
            Ok(Ok(None)) => return 0, // Luna closed the pipe
            Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => return 2,
            Err(RecvTimeoutError::Timeout) => return 0,
        };
        // Only exactly what Luna writes: anything else ends it.
        let Some(op) = Op::parse(&fields) else { return 2 };
        let mut ok = true;
        adm::perform(ops, &op, &mut |r| ok &= send(output, &r));
        if !ok {
            return 1;
        }
    }
}

/// `luna-rs --admin-helper`: the helper on its own standard streams. What
/// it makes outside root's folders goes to the user pkexec names
/// (`PKEXEC_UID`); run any other way, it gives nothing away.
pub fn serve_stdio() -> i32 {
    let give_to = std::env::var("PKEXEC_UID")
        .ok()
        .and_then(|u| u.parse::<u32>().ok())
        .map(|uid| (uid, group_of(uid)));
    let ops = Local { give_to };
    serve(Box::new(io::stdin()), &mut io::stdout().lock(), &ops, IDLE)
}

#[cfg(unix)]
fn group_of(uid: u32) -> u32 {
    uzers::get_user_by_uid(uid).map_or(uid, |u| u.primary_group_id())
}

#[cfg(not(unix))]
fn group_of(uid: u32) -> u32 {
    uid
}

// ---- Luna's side ----

/// ADM-05: `pkexec <this program> --admin-helper`, each a separate argument.
pub fn helper_command(exe: &Path) -> Cmd {
    Cmd::new("pkexec").arg(exe).arg(HELPER_ARG)
}

/// A helper that is running.
struct Conn {
    child: Child,
    input: ChildStdin,
    replies: Receiver<io::Result<Option<adm::Fields>>>,
}

impl Drop for Conn {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Luna's side of the helper (see the top of this file).
pub struct Helper {
    conn: Mutex<Option<Conn>>,
}

/// ADM-07: what pkexec's exit says, when the helper never said `ready`.
fn refused(code: Option<i32>) -> Failure {
    match code {
        // The dialog was dismissed.
        Some(126) => Failure::new(Why::Cancelled, "pkexec 126"),
        // Not authorised, or no agent to ask with.
        Some(127) => Failure::new(Why::Denied, "pkexec 127"),
        other => Failure::new(Why::Helper, format!("pkexec: {}", other.map_or("?".to_string(), |c| c.to_string()))),
    }
}

impl Helper {
    fn start() -> Result<Conn, Failure> {
        let exe = std::env::current_exe().map_err(fail)?;
        let mut child = helper_command(&exe)
            .spawn(Stdio::piped(), Stdio::piped(), Stdio::null())
            .map_err(|_| Failure::new(Why::Helper, adm::HELPER_MISSING))?;
        let (Some(input), Some(mut output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err(Failure::new(Why::Helper, adm::HELPER_MISSING));
        };
        let (tx, replies) = channel();
        std::thread::spawn(move || loop {
            let frame = adm::read_frame(&mut output);
            let end = !matches!(frame, Ok(Some(_)));
            if tx.send(frame).is_err() || end {
                return;
            }
        });
        let mut conn = Conn { child, input, replies };
        // The password is typed now: the first word waits for it.
        match conn.replies.recv_timeout(START_LIMIT) {
            Ok(Ok(Some(f))) if Reply::parse(&f) == Some(Reply::Ready) => Ok(conn),
            Err(RecvTimeoutError::Timeout) => Err(Failure::new(Why::Cancelled, "pkexec")),
            _ => {
                let code = conn.child.wait().ok().and_then(|s| s.code());
                Err(refused(code))
            }
        }
    }

    /// One request on a running helper. `Err(None)` when it was not
    /// there to take it (to be started again).
    fn exchange(conn: &mut Conn, op: &Op, each: &mut dyn FnMut(&Reply)) -> Result<(), Option<Failure>> {
        let fields = op.fields();
        let refs: Vec<&[u8]> = fields.iter().map(Vec::as_slice).collect();
        if adm::write_frame(&mut conn.input, &refs).is_err() {
            return Err(None);
        }
        let mut first = true;
        loop {
            match conn.replies.recv_timeout(REPLY_LIMIT) {
                Ok(Ok(Some(f))) => match Reply::parse(&f) {
                    Some(Reply::Done) => return Ok(()),
                    Some(Reply::Failed(f)) => return Err(Some(f)),
                    Some(r) => each(&r),
                    None => return Err(Some(Failure::new(Why::Helper, "?"))),
                },
                Ok(_) | Err(RecvTimeoutError::Disconnected) if first => return Err(None),
                Ok(_) | Err(RecvTimeoutError::Disconnected) => return Err(Some(Failure::new(Why::Helper, adm::HELPER_CLOSED))),
                Err(RecvTimeoutError::Timeout) => return Err(Some(Failure::new(Why::Helper, adm::HELPER_SILENT))),
            }
            first = false;
        }
    }
}

impl Wire for Helper {
    /// ADM-05: tried; if the helper is not there (first use, or it ended),
    /// it is started — polkit asks — and tried once more.
    fn ask(&self, op: &Op, each: &mut dyn FnMut(&Reply)) -> Result<(), Failure> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        for _ in 0..2 {
            if conn.is_none() {
                *conn = Some(Helper::start()?);
            }
            let Some(running) = conn.as_mut() else { continue };
            match Helper::exchange(running, op, each) {
                Ok(()) => return Ok(()),
                Err(Some(f)) => {
                    if f.why == Why::Helper {
                        *conn = None; // a helper that hangs is not asked again
                    }
                    return Err(f);
                }
                Err(None) => *conn = None,
            }
        }
        Err(Failure::new(Why::Helper, adm::HELPER_CLOSED))
    }
}

/// The operations done as root, through the one helper of the program.
pub fn elevated() -> Arc<dyn Ops> {
    static ONE: OnceLock<Arc<ByWire<Helper>>> = OnceLock::new();
    ONE.get_or_init(|| Arc::new(ByWire(Helper { conn: Mutex::new(None) }))).clone()
}

/// PAN-51: a local folder that cannot be read or entered for lack of
/// permission (`access(R|X)` says EACCES).
pub fn locked(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use rustix::fs::{access, Access};
        matches!(access(path, Access::READ_OK | Access::EXEC_OK), Err(e) if e == rustix::io::Errno::ACCESS)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

/// ADM-30: a read-only copy of root's file `from` (local path) in the
/// private folder `dir`: copied by `ops`, given to the user, then 0400.
pub fn read_only_copy(ops: &dyn Ops, from: &Path, dir: &Path) -> Result<PathBuf, Failure> {
    let name = from.file_name().unwrap_or_default();
    let to = dir.join(name);
    ops.copy_file(from, &to, &mut |_| {})?;
    ops.give(&to)?;
    set_mode(&to, 0o400).map_err(fail)?;
    Ok(to)
}

#[cfg(test)]
#[path = "admin_tests.rs"]
mod tests;
