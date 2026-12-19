//! Running other programs (git, gpg, 7z, ImageMagick, the user's scripts).
//!
//! A command is first a plain value, [`Cmd`], that the tests can look at:
//! the program and each argument apart, never a line for a shell to read, so
//! a file called `; rm -rf ~` is only ever a file name. Starting it is the
//! one function [`run`], which never waits on the caller's behalf for longer
//! than it is told, can be stopped through a job's [`Control`], and says
//! apart that the program is not installed (FALLO-36: Luna 1.5.1 waited for
//! ever when `7z` was missing).

use crate::jobs::Control;
use std::ffi::{OsStr, OsString};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A program and how to start it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cmd {
    pub program: OsString,
    pub args: Vec<OsString>,
    /// The working folder; the caller's when `None`.
    pub dir: Option<PathBuf>,
    /// Variables set on top of the ones Luna has.
    pub env: Vec<(String, String)>,
    /// Variables of Luna's that the program must not see.
    pub env_remove: Vec<String>,
    /// `nice -n 10` on Unix, a lower priority class on Windows: what runs on
    /// its own while the user browses must not get in the way.
    pub low_priority: bool,
}

impl Cmd {
    pub fn new(program: impl AsRef<OsStr>) -> Cmd {
        Cmd {
            program: program.as_ref().to_os_string(),
            ..Cmd::default()
        }
    }

    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Cmd {
        self.args.push(arg.as_ref().to_os_string());
        self
    }

    pub fn args<I: IntoIterator<Item = S>, S: AsRef<OsStr>>(mut self, args: I) -> Cmd {
        self.args.extend(args.into_iter().map(|a| a.as_ref().to_os_string()));
        self
    }

    pub fn dir(mut self, dir: impl AsRef<Path>) -> Cmd {
        self.dir = Some(dir.as_ref().to_path_buf());
        self
    }

    pub fn env(mut self, key: &str, value: &str) -> Cmd {
        self.env.push((key.to_string(), value.to_string()));
        self
    }

    /// The arguments as text, for the tests and for messages.
    pub fn argv(&self) -> Vec<String> {
        self.args.iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    /// The program's name, without its folder: what a message calls it.
    pub fn name(&self) -> String {
        Path::new(&self.program).file_name().unwrap_or(&self.program).to_string_lossy().into_owned()
    }

    /// What the system is asked to start. With `nice` when there is one.
    pub fn command(&self) -> Command {
        self.build(cfg!(unix) && self.low_priority)
    }

    fn build(&self, nice: bool) -> Command {
        let mut c = if nice {
            let mut c = Command::new("nice");
            c.args(["-n", "10"]).arg(&self.program);
            c
        } else {
            Command::new(&self.program)
        };
        c.args(&self.args);
        if let Some(dir) = &self.dir {
            c.current_dir(dir);
        }
        for key in &self.env_remove {
            c.env_remove(key);
        }
        for (key, value) in &self.env {
            c.env(key, value);
        }
        #[cfg(windows)]
        {
            // No console window flashing up for a program with no window, and
            // below the normal priority instead of `nice`.
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
            c.creation_flags(CREATE_NO_WINDOW | if self.low_priority { BELOW_NORMAL_PRIORITY_CLASS } else { 0 });
        }
        c
    }

    /// Starts it with the three streams as given. `Err(Missing)` when the
    /// program is not installed.
    pub fn spawn(&self, stdin: Stdio, stdout: Stdio, stderr: Stdio) -> Result<std::process::Child, RunError> {
        // Asked first: through `nice` a missing program would only be an
        // exit code of nice's, not an error we can tell apart.
        let bare = Path::new(&self.program).components().count() == 1;
        if bare && find_program(&self.program.to_string_lossy()).is_none() {
            return Err(RunError::Missing(self.name()));
        }
        let start = |mut c: Command, stdin: Stdio, stdout: Stdio, stderr: Stdio| c.stdin(stdin).stdout(stdout).stderr(stderr).spawn();
        let result = if cfg!(unix) && self.low_priority && find_program("nice").is_some() {
            start(self.build(true), stdin, stdout, stderr)
        } else {
            start(self.build(false), stdin, stdout, stderr)
        };
        result.map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => RunError::Missing(self.name()),
            _ => RunError::Io(e.to_string()),
        })
    }
}

/// Why a program did not even start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    /// It is not installed: the name to tell the user.
    Missing(String),
    Io(String),
}

/// What a program left behind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    /// `None` when it was killed.
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// It took longer than allowed and was killed.
    pub timed_out: bool,
    /// The job it belongs to was stopped, and so was it.
    pub cancelled: bool,
}

impl Output {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }

    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

/// Runs `cmd` to its end. `stdin` is written to it and closed; `timeout`
/// kills it when it takes longer; so does `control` when its job is stopped.
/// Call it from a thread that may wait (GEN-02), never from the window's.
pub fn run(cmd: &Cmd, stdin: Option<Vec<u8>>, timeout: Option<Duration>, control: Option<&Control>) -> Result<Output, RunError> {
    let input = if stdin.is_some() { Stdio::piped() } else { Stdio::null() };
    let mut child = cmd.spawn(input, Stdio::piped(), Stdio::piped())?;
    // Each stream has its thread: a program that fills one pipe while we
    // read the other would wait for ever.
    let writer = child.stdin.take().zip(stdin).map(|(mut pipe, bytes)| {
        std::thread::spawn(move || {
            let _ = pipe.write_all(&bytes);
        })
    });
    let reader = |stream: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut s) = stream {
                let _ = s.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let out = reader(child.stdout.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>));
    let err = reader(child.stderr.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>));
    let (code, timed_out, cancelled) = wait(&mut child, timeout, control);
    if let Some(w) = writer {
        let _ = w.join();
    }
    Ok(Output {
        code,
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
        timed_out,
        cancelled,
    })
}

/// Waits for a child, killing it when its time is up or its job is stopped.
/// Returns its exit code, and which of the two it was killed for.
pub fn wait(child: &mut std::process::Child, timeout: Option<Duration>, control: Option<&Control>) -> (Option<i32>, bool, bool) {
    let started = Instant::now();
    let mut nap = Duration::from_millis(1);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return (status.code(), false, false),
            Ok(None) => {}
            Err(_) => return (None, false, false),
        }
        let late = timeout.is_some_and(|t| started.elapsed() >= t);
        let stopped = control.is_some_and(Control::cancelled);
        if late || stopped {
            let _ = child.kill();
            let _ = child.wait();
            return (None, late, stopped);
        }
        std::thread::sleep(nap);
        // Short programs answer at once; long ones are not polled in a hurry.
        nap = (nap * 2).min(Duration::from_millis(40));
    }
}

/// Where `name` is, looking in the folders of `PATH`.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: &[&str] = if cfg!(windows) { &["", ".exe", ".cmd", ".bat", ".com"] } else { &[""] };
    find_program_in(name, &path, exts, &runnable)
}

/// The same with everything given, for the tests.
pub fn find_program_in(name: &str, path: &OsStr, exts: &[&str], runnable: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .flat_map(|dir| exts.iter().map(move |ext| dir.join(format!("{name}{ext}"))))
        .find(|p| runnable(p))
}

/// A file its owner, group or anybody may run. Elsewhere than on Unix there
/// is no such mark: any file will do.
pub fn runnable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// The last `n` lines with something in them: what a notice shows of a
/// program's complaints.
pub fn last_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// Splits a line as a shell would, for the settings that hold a command
/// (`terminal/command`, ACT-07): spaces part the words, single and double
/// quotes keep them together, a backslash takes the next character as it is.
/// No variables, no globs, nothing is run.
pub fn split_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut open = false; // a word has begun, even if it is empty (`""`)
    let mut quote: Option<char> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => match chars.next() {
                Some(n @ ('"' | '\\' | '$' | '`')) => word.push(n),
                Some(n) => {
                    word.push('\\');
                    word.push(n);
                }
                None => word.push('\\'),
            },
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                open = true;
            }
            (None, '\\') => {
                if let Some(n) = chars.next() {
                    word.push(n);
                    open = true;
                }
            }
            (None, c) if c.is_whitespace() => {
                if open || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                open = false;
            }
            (None, c) => word.push(c),
        }
    }
    if open || !word.is_empty() {
        words.push(word);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_a_command_is_never_a_shell_line() {
        let c = Cmd::new("git").arg("-C").arg("/tmp/a b; rm -rf x").args(["status", "--", "$(id)"]);
        assert_eq!(c.argv(), ["-C", "/tmp/a b; rm -rf x", "status", "--", "$(id)"]);
        let built = c.command();
        assert_eq!(built.get_program(), "git");
        assert_eq!(built.get_args().count(), 5);
    }

    #[cfg(unix)]
    #[test]
    fn mod_56_low_priority_goes_through_nice() {
        let mut c = Cmd::new("git").arg("status");
        c.low_priority = true;
        let built = c.command();
        assert_eq!(built.get_program(), "nice");
        let args: Vec<_> = built.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["-n", "10", "git", "status"]);
    }

    /// FALLO-36: a program that is not there is said, not waited for.
    #[test]
    fn fallo_36_missing_program_is_told_apart() {
        let c = Cmd::new("luna-rs-no-such-program-anywhere");
        assert_eq!(run(&c, None, None, None), Err(RunError::Missing("luna-rs-no-such-program-anywhere".into())));
        let mut low = c.clone();
        low.low_priority = true;
        assert_eq!(run(&low, None, None, None), Err(RunError::Missing("luna-rs-no-such-program-anywhere".into())));
    }

    #[cfg(unix)]
    #[test]
    fn proc_run_feeds_reads_times_out_and_stops() {
        // What goes in comes out, and the exit code with it.
        let out = run(&Cmd::new("sh").args(["-c", "cat; echo fin >&2; exit 3"]), Some(b"hola".to_vec()), None, None).unwrap();
        assert_eq!((out.code, out.stdout_text().as_str(), out.stderr_text().as_str()), (Some(3), "hola", "fin\n"));
        assert!(!out.ok());
        // GIT-07: past its time it is killed, and what it said is still there.
        let started = Instant::now();
        let out = run(
            &Cmd::new("sh").args(["-c", "echo antes; exec sleep 30"]),
            None,
            Some(Duration::from_millis(150)),
            None,
        )
        .unwrap();
        assert!(out.timed_out && out.code.is_none() && started.elapsed() < Duration::from_secs(10));
        assert_eq!(out.stdout_text(), "antes\n");
        // A job that is stopped takes its program with it.
        let control = Control::default();
        control.cancel();
        let out = run(&Cmd::new("sleep").arg("30"), None, None, Some(&control)).unwrap();
        assert!(out.cancelled && started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn proc_finding_a_program() {
        let path = std::env::join_paths(["/a", "/b"]).unwrap();
        let there = |p: &Path| p == Path::new("/b/git") || p == Path::new("/b/gpg.exe");
        assert_eq!(find_program_in("git", &path, &[""], &there), Some(PathBuf::from("/b/git")));
        assert_eq!(find_program_in("gpg", &path, &[""], &there), None);
        assert_eq!(find_program_in("gpg", &path, &["", ".exe"], &there), Some(PathBuf::from("/b/gpg.exe")));
        assert_eq!(find_program_in("git", OsStr::new(""), &[""], &there), None);
    }

    #[test]
    fn act_07_words_of_a_command() {
        assert_eq!(split_words("xdg-terminal-exec"), ["xdg-terminal-exec"]);
        assert_eq!(split_words("  kitty   --title 'Mi terminal'  -e "), ["kitty", "--title", "Mi terminal", "-e"]);
        assert_eq!(split_words(r#"foot -T "a \"b\" c" x\ y ''"#), ["foot", "-T", "a \"b\" c", "x y", ""]);
        assert_eq!(split_words("a'b c'd"), ["ab cd"]);
        // Nothing is expanded: it is not a shell.
        assert_eq!(split_words("echo $HOME `id` *"), ["echo", "$HOME", "`id`", "*"]);
        assert!(split_words("   ").is_empty());
    }

    #[test]
    fn git_08_last_lines() {
        assert_eq!(last_lines("a\n\nb\n  \nc\n", 2), "b\nc");
        assert_eq!(last_lines("a\n", 12), "a");
        assert_eq!(last_lines("", 3), "");
    }
}
