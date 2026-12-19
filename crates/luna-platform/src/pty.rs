//! The shell of the integrated terminal (TER-05 to TER-09): a pseudoterminal
//! with the shell on the other side, read by a thread of its own.
//!
//! The pty and the child are made by `alacritty_terminal::tty`, which does
//! what needs `unsafe` (a new session, the controlling terminal) in its own
//! crate; on Windows it would be ConPTY, which is not hooked up yet: there
//! [`AVAILABLE`] is false and the window offers no terminal (WIN-74).
//!
//! What the shell writes comes out of a channel, a piece at a time; the
//! channel closes when the shell is gone (EOF or EIO on the pty). What is
//! written to it goes through another thread, so the window never waits on
//! a full pty buffer (TER-08) and every byte gets there.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};

/// Can this system give the window a terminal?
pub const AVAILABLE: bool = cfg!(unix);

/// What to start, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    pub shell: PathBuf,
    pub dir: PathBuf,
    /// Added to (or replacing) what the shell inherits.
    pub env: Vec<(String, String)>,
    pub rows: u16,
    pub cols: u16,
}

/// What every shell of the terminal is told (TER-05). The two variables
/// `alacritty_terminal` always sets are left empty: Luna is not Alacritty.
const ENV: &[(&str, &str)] = &[
    ("TERM", "xterm-256color"),
    ("COLORTERM", "truecolor"),
    ("TERM_PROGRAM", "luna"),
    ("ALACRITTY_WINDOW_ID", ""),
    ("WINDOWID", ""),
];

impl Spec {
    /// TER-05: `$SHELL` if it can be run, if not `/bin/bash`; with no
    /// arguments (not a login shell); in `dir` if it can be entered, if not
    /// the home folder, if not `/`. 24 rows × 80 columns until the first fit.
    pub fn user(dir: &Path) -> Spec {
        let shell = std::env::var_os("SHELL")
            .map(PathBuf::from)
            .filter(|s| s.is_absolute() && can_run(s))
            .unwrap_or_else(|| PathBuf::from("/bin/bash"));
        let dir = [Some(dir.to_path_buf()), crate::home()]
            .into_iter()
            .flatten()
            .find(|d| can_enter(d))
            .unwrap_or_else(|| PathBuf::from("/"));
        Spec {
            shell,
            dir,
            env: ENV.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            rows: 24,
            cols: 80,
        }
    }

    /// For the tests: `/bin/sh` in `dir`, with `home` as its home and
    /// nothing of the user's read at start (no `ENV`, no history file).
    pub fn plain_sh(dir: &Path, home: &Path) -> Spec {
        let mut spec = Spec::user(dir);
        spec.shell = PathBuf::from("/bin/sh");
        let home = home.to_string_lossy().into_owned();
        for (k, v) in [
            ("HOME", home.as_str()),
            ("ENV", "/dev/null"),
            ("BASH_ENV", "/dev/null"),
            ("HISTFILE", "/dev/null"),
            ("PS1", "$ "),
            ("PS2", "> "),
            ("PROMPT_COMMAND", ""),
            ("LC_ALL", "C.UTF-8"),
        ] {
            spec.env.push((k.into(), v.into()));
        }
        spec
    }
}

fn can_run(path: &Path) -> bool {
    #[cfg(unix)]
    {
        path.is_file() && rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn can_enter(path: &Path) -> bool {
    #[cfg(unix)]
    {
        path.is_dir() && rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
    }
    #[cfg(not(unix))]
    {
        path.is_dir()
    }
}

/// TER-10: a word for the shell. As it is if it is made only of
/// `A-Za-z0-9_./+,:=@%-`; if not, in single quotes, with `'` as `'\''`.
pub fn quote(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_./+,:=@%-".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        return word.to_string();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// Is `c` a control character: C0, DEL or C1?
pub fn is_control(c: char) -> bool {
    (c as u32) < 0x20 || (0x7f..0xa0).contains(&(c as u32))
}

/// TER-09: what makes the shell go to `dir`: Ctrl+U (whatever was half
/// typed goes), a space (out of the history), `cd -- '<dir>'` and Intro.
/// None for a folder that is not `/…`, or whose name holds a control
/// character (FALLO-22): it could only be typed by breaking out of the
/// quotes, so the shell is not taken there.
pub fn cd_command(dir: &Path) -> Option<Vec<u8>> {
    let text = dir.to_str()?;
    if !text.starts_with('/') || text.chars().any(is_control) {
        return None;
    }
    Some(format!("\x15 cd -- '{}'\r", text.replace('\'', r"'\''")).into_bytes())
}

/// The shell on the other side of a pseudoterminal. Dropping it hangs up:
/// SIGHUP, the pty closed, and the child reaped in the background (TER-07).
pub struct Pty {
    #[cfg(unix)]
    inner: unix::Inner,
    writer: Sender<Vec<u8>>,
}

impl Pty {
    /// Starts the shell. What it writes comes out of the receiver; `wake`
    /// is called each time there is some (for the window to look). The
    /// receiver closes when the shell is gone.
    pub fn start(spec: &Spec, wake: impl Fn() + Send + 'static) -> io::Result<(Pty, Receiver<Vec<u8>>)> {
        #[cfg(unix)]
        {
            let (inner, writer, output) = unix::start(spec, wake)?;
            Ok((Pty { inner, writer }, output))
        }
        #[cfg(not(unix))]
        {
            let _ = (spec, wake);
            Err(io::Error::new(io::ErrorKind::Unsupported, "no integrated terminal on this system"))
        }
    }

    /// Writes all of `bytes`, in order, without waiting (TER-08).
    pub fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.writer.send(bytes);
        }
    }

    /// Tells the shell its new size (TER-20).
    pub fn resize(&self, rows: u16, cols: u16) {
        #[cfg(unix)]
        self.inner.resize(rows, cols);
        #[cfg(not(unix))]
        let _ = (rows, cols);
    }

    /// TER-09: is the shell waiting for orders, that is, is it the
    /// foreground process group of its terminal?
    pub fn at_prompt(&self) -> bool {
        #[cfg(unix)]
        {
            self.inner.at_prompt()
        }
        #[cfg(not(unix))]
        {
            false
        }
    }

    /// The folder the shell is in now, where the system tells.
    pub fn cwd(&self) -> Option<PathBuf> {
        #[cfg(unix)]
        {
            self.inner.cwd()
        }
        #[cfg(not(unix))]
        {
            None
        }
    }
}

#[cfg(unix)]
mod unix {
    use super::Spec;
    use alacritty_terminal::event::WindowSize;
    use alacritty_terminal::tty::{self, Options, Shell};
    use rustix::process::{Pid, Signal, WaitOptions};
    use std::fs::File;
    use std::io::{self, Read, Write};
    use std::path::PathBuf;
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::time::Duration;

    pub(super) struct Inner {
        pty: Option<tty::Pty>,
        /// The master, for the size and the foreground group.
        file: File,
        pid: Pid,
    }

    /// The pty, where to write to it, and what it says.
    type Started = (Inner, Sender<Vec<u8>>, Receiver<Vec<u8>>);

    pub(super) fn start(spec: &Spec, wake: impl Fn() + Send + 'static) -> io::Result<Started> {
        let options = Options {
            shell: Some(Shell::new(spec.shell.to_string_lossy().into_owned(), Vec::new())),
            working_directory: Some(spec.dir.clone()),
            drain_on_exit: false,
            env: spec.env.iter().cloned().collect(),
        };
        let size = WindowSize {
            num_lines: spec.rows.max(1),
            num_cols: spec.cols.max(2),
            cell_width: 1,
            cell_height: 1,
        };
        let pty = tty::new(&options, size, 0)?;
        let pid = Pid::from_child(pty.child());
        let file = pty.file().try_clone()?;
        // alacritty leaves the master non-blocking, for its own event loop;
        // the threads here wait on it instead.
        let flags = rustix::fs::fcntl_getfl(&file)?;
        rustix::fs::fcntl_setfl(&file, flags - rustix::fs::OFlags::NONBLOCK)?;

        let (out_tx, out_rx) = channel();
        let mut reader = file.try_clone()?;
        std::thread::Builder::new().name("luna-pty-read".into()).spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if out_tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                        wake();
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break, // EIO: the shell is gone
                }
            }
            drop(out_tx);
            wake();
        })?;

        let (in_tx, in_rx) = channel::<Vec<u8>>();
        let mut writer = file.try_clone()?;
        std::thread::Builder::new().name("luna-pty-write".into()).spawn(move || {
            // A blocking write: it waits while the pty's buffer is full and
            // writes everything (TER-08).
            for bytes in in_rx {
                if writer.write_all(&bytes).is_err() {
                    break;
                }
            }
        })?;
        Ok((Inner { pty: Some(pty), file, pid }, in_tx, out_rx))
    }

    impl Inner {
        pub(super) fn resize(&self, rows: u16, cols: u16) {
            let size = rustix::termios::Winsize {
                ws_row: rows.max(1),
                ws_col: cols.max(2),
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            let _ = rustix::termios::tcsetwinsize(&self.file, size);
        }

        pub(super) fn at_prompt(&self) -> bool {
            rustix::termios::tcgetpgrp(&self.file).is_ok_and(|group| group == self.pid)
        }

        pub(super) fn cwd(&self) -> Option<PathBuf> {
            if cfg!(target_os = "linux") {
                std::fs::read_link(format!("/proc/{}/cwd", self.pid.as_raw_nonzero())).ok()
            } else {
                None
            }
        }
    }

    impl Drop for Inner {
        /// TER-07: SIGHUP, and the child reaped without making the window
        /// wait: up to 20 tries, 250 ms apart. A shell that is still there
        /// after that is killed, so that the pty's own clean-up (which
        /// waits for it) never hangs.
        fn drop(&mut self) {
            let pid = self.pid;
            let _ = rustix::process::kill_process(pid, Signal::HUP);
            let pty = self.pty.take();
            let _ = std::thread::Builder::new().name("luna-pty-reap".into()).spawn(move || {
                let mut gone = false;
                for _ in 0..20 {
                    match rustix::process::waitpid(Some(pid), WaitOptions::NOHANG) {
                        Ok(Some(_)) | Err(_) => {
                            gone = true;
                            break;
                        }
                        Ok(None) => std::thread::sleep(Duration::from_millis(250)),
                    }
                }
                if !gone {
                    let _ = rustix::process::kill_process(pid, Signal::KILL);
                }
                drop(pty); // hangs up again and waits; the child is gone by now
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ter_10_quote() {
        assert_eq!(quote("a-b_c.txt"), "a-b_c.txt");
        assert_eq!(quote("/x/y+z,1:2=3@4%5"), "/x/y+z,1:2=3@4%5");
        assert_eq!(quote("with space"), "'with space'");
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(quote(""), "''");
        assert_eq!(quote("ñ"), "'ñ'");
    }

    #[test]
    fn ter_09_cd() {
        assert_eq!(cd_command(Path::new("/tmp/it's")).unwrap(), b"\x15 cd -- '/tmp/it'\\''s'\r");
        assert!(cd_command(Path::new("relative")).is_none());
    }

    #[test]
    fn fallo_22_cd_never_carries_control_characters() {
        for bad in ["/tmp/a\x1b[201~b", "/tmp/a\rb", "/tmp/a\x03b", "/tmp/a\nb", "/tmp/a\u{9b}b"] {
            assert!(cd_command(Path::new(bad)).is_none(), "{bad:?}");
        }
    }

    /// TER-10: every quoted word survives `sh` byte for byte.
    #[cfg(unix)]
    #[test]
    fn ter_10_quoted_words_survive_sh() {
        let words = ["with space", "it's", "$(echo no)", "`echo no`", "a\nb", "*", "-rf", "ñandú 🌙", "a\"b", "\\x"];
        for word in words {
            let out = std::process::Command::new("/bin/sh")
                .arg("-c")
                .arg(format!("printf %s {}", quote(word)))
                .env_clear()
                .output()
                .unwrap();
            assert_eq!(String::from_utf8(out.stdout).unwrap(), word);
        }
    }

    /// A shell in a pty: it runs what it is sent, says it is at the prompt
    /// while idle and not while a program runs, and closes the channel on `exit`.
    #[cfg(unix)]
    #[test]
    fn ter_05_to_09_a_shell_in_a_pty() {
        use std::time::{Duration, Instant};
        let base = std::env::temp_dir().join(format!("luna-rs-pty-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let (pty, out) = Pty::start(&Spec::plain_sh(&base, &base), || {}).unwrap();
        let mut seen = String::new();
        let wait_for = |what: &str, seen: &mut String| {
            let end = Instant::now() + Duration::from_secs(10);
            while !seen.contains(what) {
                let left = end.saturating_duration_since(Instant::now());
                assert!(!left.is_zero(), "waiting for {what:?}, got {seen:?}");
                if let Ok(bytes) = out.recv_timeout(left) {
                    seen.push_str(&String::from_utf8_lossy(&bytes));
                }
            }
        };
        pty.write(b"echo $((6*7))x; echo $TERM_PROGRAM-$TERM; pwd\r".to_vec());
        wait_for("42x", &mut seen);
        wait_for("luna-xterm-256color", &mut seen);
        wait_for(&base.to_string_lossy(), &mut seen);
        assert_eq!(
            pty.cwd().as_deref().filter(|_| cfg!(target_os = "linux")),
            cfg!(target_os = "linux").then_some(base.as_path())
        );
        let end = Instant::now() + Duration::from_secs(10);
        while !pty.at_prompt() {
            assert!(Instant::now() < end, "the shell never waited for orders");
            std::thread::sleep(Duration::from_millis(10));
        }
        pty.write(b"sleep 2\r".to_vec());
        let end = Instant::now() + Duration::from_secs(5);
        while pty.at_prompt() {
            assert!(Instant::now() < end, "sleep never took the terminal");
            std::thread::sleep(Duration::from_millis(10));
        }
        pty.write(b"\x03".to_vec()); // Ctrl+C stops it
        let end = Instant::now() + Duration::from_secs(5);
        while !pty.at_prompt() {
            assert!(Instant::now() < end, "Ctrl+C did not stop sleep");
            std::thread::sleep(Duration::from_millis(10));
        }
        pty.write(b"exit\r".to_vec());
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            match out.recv_timeout(Duration::from_millis(100)) {
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                _ => assert!(Instant::now() < end, "the channel never closed"),
            }
        }
        drop(pty);
        let _ = std::fs::remove_dir_all(&base);
    }
}
