//! Starting the programs Luna can use when they are installed (`rg`,
//! `zoxide`), and what each system wants around a search in the background.
//! What is done with them — arguments, reading what they write — is in
//! `luna-core` (`search`, `jump`); here is only what differs between systems.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where a program is, looking in `PATH` as the system would. On Windows
/// the endings of `PATHEXT` (`.exe`, `.cmd`…) are tried too.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let endings: Vec<String> = if cfg!(windows) {
        let known = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        std::iter::once(String::new()).chain(known.split(';').map(str::to_string)).collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&path)
        .flat_map(|dir| endings.iter().map(move |end| dir.join(format!("{name}{end}"))))
        .find(|candidate| is_program(candidate))
}

#[cfg(unix)]
fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_program(path: &Path) -> bool {
    path.is_file()
}

/// GEN-05: is the program installed? What needs it is not offered otherwise
/// (the «Contenido» switch without `rg`; the hint of Ctrl+P without `zoxide`).
pub fn have_program(name: &str) -> bool {
    find_program(name).is_some()
}

/// A program to run aside while the user does something else: on Windows
/// with no console window and at idle priority (SRCH-18, JMP-02); elsewhere
/// it takes the priority of the thread that starts it, see
/// [`lower_thread_priority`].
pub fn background_command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const IDLE_PRIORITY_CLASS: u32 = 0x0000_0040;
        command.creation_flags(CREATE_NO_WINDOW | IDLE_PRIORITY_CLASS);
    }
    command
}

/// SRCH-07: makes the thread that calls it the last in line for the
/// processor (nice 19 on Linux), and with it the programs it starts.
/// **It cannot be taken back** by an ordinary user: call it only from a
/// thread made for one search and thrown away after, never from one that is
/// used again. Elsewhere it does nothing yet.
pub fn lower_thread_priority() {
    #[cfg(target_os = "linux")]
    {
        // On Linux «the process» of setpriority is the thread whose number is given.
        let _ = rustix::process::setpriority_process(Some(rustix::thread::gettid()), 19);
    }
}

/// SRCH-09: the folders a search by name does not go into when it starts
/// above them: what is not files on a disk, or belongs to the system.
/// `root` is where the search starts (on Windows, it says which drive).
pub fn search_skips(root: &Path) -> Vec<PathBuf> {
    let _ = root;
    #[cfg(target_os = "linux")]
    {
        ["/proc", "/sys", "/dev", "/run/user", "/var/lib/docker", "/snap"]
            .iter()
            .map(PathBuf::from)
            .collect()
    }
    #[cfg(windows)]
    {
        use std::path::Component;
        // The two belong to each drive, at its root.
        let drive: PathBuf = root
            .components()
            .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
            .collect();
        ["$Recycle.Bin", "System Volume Information"].iter().map(|name| drive.join(name)).collect()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        // The devices, which are not files to be found.
        vec![PathBuf::from("/dev")]
    }
}

/// JMP-06, PAN-09: how zoxide is told that a folder was visited, at the
/// lowest priority: through `nice` on Unix, as an idle process on Windows.
pub fn zoxide_add_command(folder: &Path) -> Command {
    let mut command = if cfg!(unix) {
        let mut nice = Command::new("nice");
        nice.args(["-n", "19", "zoxide"]);
        nice
    } else {
        background_command("zoxide")
    };
    command.arg("add").arg("--").arg(folder);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

/// JMP-06: tells zoxide, without waiting for it. Whether the folder is
/// worth telling, and that zoxide is there, is for the caller to see
/// (`luna_core::jump::Visits`, [`have_program`]).
pub fn zoxide_add(folder: &Path) {
    if let Ok(mut child) = zoxide_add_command(folder).spawn() {
        // Someone has to collect it when it ends, or it stays as a dead
        // process until Luna closes.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gen_05_programs_are_looked_for_in_the_path() {
        assert!(!have_program("luna-rs-no-existe-este-programa"));
        // Every system the tests run on has one of these.
        let known = if cfg!(windows) { "cmd" } else { "sh" };
        let found = find_program(known).expect("the shell is in PATH");
        assert!(found.is_absolute() || found.is_file());
        assert!(have_program(known));
    }

    #[test]
    fn srch_18_a_background_command_is_the_program_asked_for() {
        let c = background_command("rg");
        assert_eq!(c.get_program(), "rg");
        assert_eq!(c.get_args().count(), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn srch_09_what_a_search_does_not_enter_on_linux() {
        let skips = search_skips(Path::new("/"));
        let want = ["/proc", "/sys", "/dev", "/run/user", "/var/lib/docker", "/snap"];
        assert_eq!(skips, want.map(PathBuf::from));
    }

    /// In a thread of its own, as it must be used: the test's thread is not touched.
    #[cfg(target_os = "linux")]
    #[test]
    fn srch_07_the_search_thread_goes_last() {
        let nice = std::thread::spawn(|| {
            lower_thread_priority();
            rustix::process::getpriority_process(Some(rustix::thread::gettid()))
        })
        .join()
        .unwrap();
        assert_eq!(nice.ok(), Some(19));
    }

    #[cfg(unix)]
    #[test]
    fn jmp_06_how_zoxide_is_told() {
        let c = zoxide_add_command(Path::new("/home/ana/con espacio"));
        let args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(c.get_program(), "nice");
        assert_eq!(args, ["-n", "19", "zoxide", "add", "--", "/home/ana/con espacio"]);
    }
}
