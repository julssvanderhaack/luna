//! The system's file chooser (CHO), the parts that touch the disk and
//! programs: whether the desktop can send its «Abrir» and «Guardar» to
//! Luna and the line that does it (CHO-16 to 21), and the window of each
//! request, a `luna-rs --chooser-dialog` of its own (CHO-03). The service
//! on the bus is `chooser_bus.rs`. What is decided is in
//! `luna_core::chooser`.

use luna_core::chooser::{self, Answer, Request};
use luna_core::i18n::{tr, Lang};
use std::path::{Path, PathBuf};

/// Where the pieces of the portal's setup are, for this user. The tests
/// make one on a folder of theirs.
#[derive(Clone, Debug)]
pub struct Setup {
    /// `~/.config/xdg-desktop-portal` (CHO-17).
    pub config_dir: PathBuf,
    /// `/usr/share/xdg-desktop-portal`: the system's preferences, where a
    /// user without a file of their own starts from (CHO-20).
    pub system_dir: PathBuf,
    /// Where `luna-rs.portal` may be (CHO-19).
    pub portal_dirs: Vec<PathBuf>,
    /// Where D-Bus looks for the `.service` that starts `luna-rs --chooser`.
    pub service_dirs: Vec<PathBuf>,
    /// The first part of `XDG_CURRENT_DESKTOP`, in small letters (CHO-17).
    pub desktop: String,
}

impl Setup {
    /// This user's. None where there is no such thing (Windows, macOS).
    pub fn user() -> Option<Setup> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let env = crate::apps::XdgEnv::from_process()?;
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        // CHO-19; NixOS's portal reads its own variable instead.
        let mut portal_dirs: Vec<PathBuf> = ["XDG_DESKTOP_PORTAL_DIR", "NIX_XDG_DESKTOP_PORTAL_DIR"].iter().filter_map(|v| var(v)).collect();
        if portal_dirs.is_empty() {
            portal_dirs.push(PathBuf::from(chooser::SYSTEM_PORTALS));
        }
        let mut service_dirs: Vec<PathBuf> = env.data_dirs().into_iter().map(|d| d.join("dbus-1").join("services")).collect();
        let usual = PathBuf::from("/usr/share/dbus-1/services");
        if !service_dirs.contains(&usual) {
            service_dirs.push(usual);
        }
        Some(Setup {
            config_dir: env.config_home().join("xdg-desktop-portal"),
            system_dir: PathBuf::from(chooser::SYSTEM_PREFERENCES),
            portal_dirs,
            service_dirs,
            desktop: chooser::desktop(env.current_desktop.as_deref()),
        })
    }

    /// CHO-17: the file whose line is changed.
    pub fn preferences(&self) -> PathBuf {
        chooser::preferences(&self.config_dir, &self.desktop, &|p| p.exists())
    }

    /// CHO-19: the portal knows Luna (`luna-rs.portal` is installed).
    pub fn installed(&self) -> bool {
        self.portal_dirs.iter().any(|d| d.join(chooser::portal_name()).is_file())
    }

    /// D-Bus can start the service: a `.service` file for it whose program
    /// exists.
    pub fn startable(&self) -> bool {
        let name = chooser::service_name();
        self.service_dirs.iter().map(|d| d.join(&name)).any(|f| {
            let Ok(text) = std::fs::read_to_string(&f) else { return false };
            text.lines()
                .filter_map(|l| l.trim().strip_prefix("Exec="))
                .filter_map(|exec| exec.split_whitespace().next())
                .any(|program| Path::new(program).is_file())
        })
    }

    /// Whether the setting is offered: turning it on can only work when
    /// the portal knows Luna and D-Bus can start it. Nothing is installed
    /// from the window.
    pub fn works(&self) -> bool {
        self.installed() && self.startable()
    }

    /// CHO-18.
    pub fn enabled(&self) -> bool {
        std::fs::read_to_string(self.preferences()).is_ok_and(|text| chooser::enabled(&text))
    }

    /// CHO-20 (3), CHO-21: `luna` first in the chooser's line, or out of
    /// it; every other line as it was. A user without a file of their own
    /// starts from the system's of the same name. Only this file is
    /// written, and atomically.
    pub fn set_enabled(&self, on: bool, lang: Lang) -> Result<(), String> {
        let file = self.preferences();
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(_) => file
                .file_name()
                .and_then(|n| std::fs::read_to_string(self.system_dir.join(n)).ok())
                .unwrap_or_default(),
        };
        let failed = || tr(lang, "No se pudo escribir %1.").replace("%1", &file.display().to_string());
        write_atomic(&file, chooser::set_enabled(&text, on).as_bytes()).map_err(|_| failed())
    }
}

/// Into a file of its own next to it, then renamed over it.
fn write_atomic(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = file.parent().ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(dir)?;
    let name = file.file_name().ok_or(std::io::ErrorKind::NotFound)?.to_string_lossy();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

// ---- the window of each request ----

/// Closes a dialog that is open: the portal gave up on it (CHO-05).
pub type Closer = Box<dyn Fn() + Send + Sync>;

/// What is told when the dialog ends: its answer, or None if cancelled.
pub type Done = Box<dyn FnOnce(Option<Answer>) + Send>;

/// Who shows the dialogs. The service only knows this; the tests give a
/// fake one that answers what they say.
pub trait Dialogs: Send + Sync + 'static {
    /// Shows `request` and returns at once; `done` is called once, from
    /// any thread, when it ends.
    fn show(&self, request: &Request, done: Done) -> Result<Closer, String>;
}

/// The real ones: `<exe> --chooser-dialog` for each request, which reads
/// it on its standard input and writes its answer on its output.
pub struct Children {
    pub exe: PathBuf,
}

impl Dialogs for Children {
    fn show(&self, request: &Request, done: Done) -> Result<Closer, String> {
        use std::io::{Read as _, Write as _};
        use std::process::{Command, Stdio};
        let mut child = Command::new(&self.exe)
            .arg("--chooser-dialog")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{}: {e}", self.exe.display()))?;
        let mut input = child.stdin.take();
        let mut output = child.stdout.take();
        let child = std::sync::Arc::new(std::sync::Mutex::new(child));
        let text = request.encode();
        let waited = child.clone();
        std::thread::spawn(move || {
            if let Some(mut input) = input.take() {
                let _ = input.write_all(text.as_bytes()); // closed after: the end of the request
            }
            let mut said = String::new();
            if let Some(out) = output.as_mut() {
                let _ = out.read_to_string(&mut said);
            }
            // Its output ended: it is ending. Not waited on with the lock
            // held, so that closing it never has to wait.
            loop {
                let over = waited.lock().map_or(true, |mut child| !matches!(child.try_wait(), Ok(None)));
                if over {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            done(Answer::decode(&said));
        });
        Ok(Box::new(move || {
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
            }
        }))
    }
}

#[cfg(test)]
#[path = "chooser_tests.rs"]
mod tests;
