//! Running another program with a time limit, without ever waiting for it
//! longer than asked (GEN-02). What to run is a [`Cmd`], a plain value that
//! the functions building command lines return and the tests compare.

use crate::Cancel;
use std::ffi::OsString;
use std::io::Read as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A program and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<OsString>,
}

impl Cmd {
    pub fn new(program: &str) -> Cmd {
        Cmd {
            program: program.to_string(),
            args: Vec::new(),
        }
    }

    pub fn arg(mut self, a: impl Into<OsString>) -> Cmd {
        self.args.push(a.into());
        self
    }

    pub fn path(self, p: &Path) -> Cmd {
        self.arg(p.as_os_str())
    }

    /// The arguments as text, for the tests.
    pub fn args_lossy(&self) -> Vec<String> {
        self.args.iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    /// The process, not started: no input, both outputs captured, and on
    /// Windows no console window flashing up.
    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.program);
        c.args(&self.args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        c
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    /// The program is not installed: not a failure of the file.
    Missing,
    /// It took longer than allowed and was killed.
    Timeout,
    Cancelled,
    /// It ended with an error; what it wrote to its error output.
    Failed {
        code: Option<i32>,
        stderr: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: String,
}

/// Is that program somewhere in PATH? (`soffice`, to tell «install it» from
/// «it failed».)
pub fn installed(program: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        let p = dir.join(program);
        p.is_file() || (cfg!(windows) && ["exe", "com", "bat"].iter().any(|e| p.with_extension(e).is_file()))
    })
}

/// Runs it to the end. It is killed when the time is up or `cancel` is set;
/// at most `max_stdout` bytes of its output are kept.
pub fn run(cmd: &Cmd, timeout: Duration, cancel: &Cancel, max_stdout: u64) -> Result<Output, RunError> {
    let mut child = match cmd.command().spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(RunError::Missing),
        Err(e) => {
            return Err(RunError::Failed {
                code: None,
                stderr: e.to_string(),
            })
        }
    };
    // Both pipes are emptied elsewhere: a program that fills one would
    // otherwise wait for us while we wait for it.
    let out = child.stdout.take().map(|mut s| {
        std::thread::spawn(move || {
            let mut v = Vec::new();
            let _ = s.by_ref().take(max_stdout).read_to_end(&mut v);
            // What is over the limit is thrown away, so the program can end.
            let _ = std::io::copy(&mut s, &mut std::io::sink());
            v
        })
    });
    let err = child.stderr.take().map(|mut s| {
        std::thread::spawn(move || {
            let mut v = Vec::new();
            let _ = s.by_ref().take(64 * 1024).read_to_end(&mut v);
            let _ = std::io::copy(&mut s, &mut std::io::sink());
            String::from_utf8_lossy(&v).trim().to_string()
        })
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {}
            Err(e) => {
                break Err(RunError::Failed {
                    code: None,
                    stderr: e.to_string(),
                })
            }
        }
        if cancel.cancelled() {
            break Err(RunError::Cancelled);
        }
        if start.elapsed() >= timeout {
            break Err(RunError::Timeout);
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    if status.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let stdout = out.and_then(|t| t.join().ok()).unwrap_or_default();
    let stderr = err.and_then(|t| t.join().ok()).unwrap_or_default();
    let status = status?;
    if status.success() {
        Ok(Output { stdout, stderr })
    } else {
        Err(RunError::Failed { code: status.code(), stderr })
    }
}

/// A name nobody else has, in `dir`, for a program to write its result to:
/// `<prefix>XXXXXX<suffix>`. The file is not created.
pub fn temp_name(dir: &Path, prefix: &str, suffix: &str) -> std::path::PathBuf {
    dir.join(format!("{prefix}{}{suffix}", random_tag()))
}

/// Six characters nobody can guess (PRV-38), from the system's random key
/// for hash tables: no crate needed for that.
pub fn random_tag() -> String {
    use std::hash::{BuildHasher as _, Hasher as _};
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut n = std::collections::hash_map::RandomState::new().build_hasher().finish();
    (0..6)
        .map(|_| {
            let c = CHARS[(n % CHARS.len() as u64) as usize];
            n /= CHARS.len() as u64;
            c as char
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gen_02_a_missing_program_is_told_apart() {
        let cmd = Cmd::new("luna-no-such-program-xyz").arg("-x");
        assert_eq!(run(&cmd, Duration::from_secs(5), &Cancel::new(), 1024), Err(RunError::Missing));
        assert!(!installed("luna-no-such-program-xyz"));
    }

    #[cfg(unix)]
    #[test]
    fn gen_02_a_slow_program_is_killed_when_time_is_up() {
        let start = Instant::now();
        let r = run(&Cmd::new("sleep").arg("20"), Duration::from_millis(60), &Cancel::new(), 1024);
        assert_eq!(r, Err(RunError::Timeout));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[cfg(unix)]
    #[test]
    fn gen_02_cancel_stops_a_program() {
        let cancel = Cancel::new();
        cancel.cancel();
        let r = run(&Cmd::new("sleep").arg("20"), Duration::from_secs(30), &cancel, 1024);
        assert_eq!(r, Err(RunError::Cancelled));
    }

    #[cfg(unix)]
    #[test]
    fn gen_02_output_and_exit_code_come_back() {
        let ok = run(&Cmd::new("sh").arg("-c").arg("printf hola"), Duration::from_secs(10), &Cancel::new(), 1024).unwrap();
        assert_eq!(ok.stdout, b"hola");
        let bad = run(
            &Cmd::new("sh").arg("-c").arg("echo mal >&2; exit 3"),
            Duration::from_secs(10),
            &Cancel::new(),
            1024,
        );
        assert_eq!(
            bad,
            Err(RunError::Failed {
                code: Some(3),
                stderr: "mal".into()
            })
        );
    }

    #[test]
    fn prv_38_random_tags_differ() {
        let a = random_tag();
        assert_eq!(a.len(), 6);
        assert_ne!(a, random_tag());
    }
}
