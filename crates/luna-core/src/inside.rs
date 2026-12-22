//! Lo que hay dentro de unas cosas, hasta el fondo (Propiedades): cuánto ocupan (PRO-08) y
//! cambiarles los atributos (PRO-15, PRO-16). Los enlaces no se siguen nunca.

use crate::bg::Task;
use luna_platform::{attrs, set_attr, Attr};
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Lo que suman unas cosas con todo lo que contienen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Weight {
    pub bytes: u64,
    pub files: u64,
    /// Las carpetas de dentro, y las elegidas si son varias cosas.
    pub dirs: u64,
    /// Las que no se han dejado ver.
    pub closed: u64,
    /// Los archivos de solo lectura.
    pub readonly: u64,
}

/// Cada cuánto se dice por dónde se va.
const TELL: Duration = Duration::from_millis(200);

/// Pasa por `paths` y por todo lo que contienen. `each` recibe cada cosa, o su error si no se puede
/// mirar, y si es de las elegidas; una carpeta va antes que lo de dentro.
fn walk(paths: &[PathBuf], task: &Task, mut each: impl FnMut(&Path, std::io::Result<&Metadata>, bool)) {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for p in paths {
        match std::fs::symlink_metadata(p) {
            Ok(m) => {
                each(p, Ok(&m), true);
                if m.is_dir() {
                    dirs.push(p.clone());
                }
            }
            Err(e) => each(p, Err(e), true),
        }
    }
    while let Some(dir) = dirs.pop() {
        let items = match std::fs::read_dir(&dir) {
            Ok(items) => items,
            Err(e) => {
                each(&dir, Err(e), false);
                continue;
            }
        };
        for item in items.flatten() {
            if task.is_cancelled() {
                return;
            }
            let path = item.path();
            match item.metadata() {
                Ok(m) => {
                    each(&path, Ok(&m), false);
                    if m.is_dir() {
                        dirs.push(path);
                    }
                }
                Err(e) => each(&path, Err(e), false),
            }
        }
    }
}

/// Suma lo que ocupan, y va diciendo lo que lleva.
pub fn weigh(paths: &[PathBuf], task: &Task, mut say: impl FnMut(Weight)) -> Weight {
    let (mut w, mut told) = (Weight::default(), Instant::now());
    walk(paths, task, |_, meta, chosen| {
        match meta {
            // La única elegida no se cuenta a sí misma.
            Ok(m) if m.is_dir() => w.dirs += u64::from(!chosen || paths.len() > 1),
            Ok(m) => {
                w.files += 1;
                w.bytes += if m.is_file() { m.len() } else { 0 };
                w.readonly += u64::from(attrs(m).readonly);
            }
            Err(_) => w.closed += 1,
        }
        if told.elapsed() >= TELL {
            told = Instant::now();
            say(w);
        }
    });
    w
}

/// Los bytes de todo lo que contiene una carpeta; nada, si no se deja leer o se ha cancelado. No
/// entra en otros discos montados dentro ni en lo que inventa el sistema (`/proc`).
pub fn occupied(dir: &Path, task: &Task) -> Option<u64> {
    #[cfg(unix)]
    let disk = {
        use std::os::unix::fs::MetadataExt;
        // En `/run/media` están las memorias USB.
        if ["/proc", "/sys", "/dev", "/run"].iter().any(|p| dir.starts_with(p)) && !dir.starts_with("/run/media") {
            return None;
        }
        std::fs::symlink_metadata(dir).ok()?.dev()
    };
    #[cfg(unix)]
    let same = |m: &Metadata| std::os::unix::fs::MetadataExt::dev(m) == disk;
    #[cfg(not(unix))]
    let same = |_: &Metadata| true;
    let mut bytes = 0u64;
    let mut items = std::fs::read_dir(dir).ok()?;
    let mut dirs: Vec<PathBuf> = Vec::new();
    loop {
        for item in items.by_ref().flatten() {
            if task.is_cancelled() {
                return None;
            }
            // No sigue los enlaces.
            let Ok(m) = item.metadata() else { continue };
            if m.is_file() {
                bytes = bytes.saturating_add(m.len());
            } else if m.is_dir() && same(&m) {
                dirs.push(item.path());
            }
        }
        items = loop {
            match dirs.pop().map(std::fs::read_dir) {
                None => return Some(bytes),
                Some(Ok(next)) => break next,
                Some(Err(_)) => {}
            }
        };
    }
}

/// Pone o quita un atributo a `paths`, y con `deep` a todo lo que contienen. El de solo lectura es
/// cosa de los archivos: en una carpeta no protege nada, así que se pone a los de dentro. Devuelve
/// lo que no se ha podido cambiar.
pub fn change_attr(paths: &[PathBuf], what: Attr, on: bool, deep: bool, task: &Task) -> Vec<String> {
    let mut errors = Vec::new();
    let inside = deep || what == Attr::ReadOnly;
    let mut each = |path: &Path, meta: std::io::Result<&Metadata>, chosen: bool| {
        let done = match meta {
            Ok(m) if m.is_dir() && what == Attr::ReadOnly => Ok(()),
            Ok(_) if chosen || inside => set_attr(path, what, on),
            Ok(_) => Ok(()),
            Err(e) => Err(e),
        };
        if let Err(e) = done {
            errors.push(format!("{}: {}", path.to_string_lossy(), luna_platform::io_error_text(&e)));
        }
    };
    if inside {
        walk(paths, task, each);
    } else {
        paths.iter().for_each(|p| each(p, std::fs::symlink_metadata(p).as_ref().map_err(|e| std::io::Error::from(e.kind())), true));
    }
    errors
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn lo_que_ocupa_y_sus_atributos() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("cosas");
        std::fs::create_dir_all(d.join("dentro/más")).unwrap();
        for (name, n) in [("a.txt", 10), ("dentro/b.bin", 2000), ("dentro/más/c.txt", 5)] {
            std::fs::write(d.join(name), vec![0u8; n]).unwrap();
        }
        // Un acceso a otra carpeta cuenta como un archivo vacío: no se entra en ella.
        let other = t.path().join("otra");
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join("grande"), vec![0u8; 100_000]).unwrap();
        let link = luna_platform::hidden_command("cmd").args(["/c", "mklink", "/J"]).arg(d.join("acceso")).arg(&other).output().unwrap();
        assert!(link.status.success());
        let task = Task::default();
        let w = |paths: &[PathBuf]| weigh(paths, &task, |_| {});
        let all = Weight { bytes: 2015, files: 4, dirs: 2, ..Default::default() };
        assert_eq!(w(&[d.clone()]), all);
        // Varias cosas: las carpetas elegidas también cuentan.
        let file = other.join("grande");
        assert_eq!(w(&[d.clone(), file.clone()]), Weight { bytes: 102_015, files: 5, dirs: 3, ..all });
        assert_eq!(w(&[t.path().join("no está")]).closed, 1);

        // Solo lectura: los archivos de dentro, y no las carpetas ni lo que hay tras el acceso.
        let hidden = |p: &Path| attrs(&std::fs::symlink_metadata(p).unwrap()).hidden;
        let fixed = |p: &Path| attrs(&std::fs::symlink_metadata(p).unwrap()).readonly;
        assert!(change_attr(&[d.clone()], Attr::ReadOnly, true, false, &task).is_empty());
        assert!(fixed(&d.join("dentro/más/c.txt")) && !fixed(&d) && !fixed(&d.join("dentro")) && !fixed(&file));
        assert_eq!(w(&[d.clone()]), Weight { readonly: 4, ..all });
        assert!(change_attr(&[d.clone()], Attr::ReadOnly, false, false, &task).is_empty());
        assert_eq!(w(&[d.clone()]), all);
        // Oculto: solo lo elegido o, si se pide, también lo de dentro.
        assert!(change_attr(&[d.clone()], Attr::Hidden, true, false, &task).is_empty());
        assert!(hidden(&d) && !hidden(&d.join("a.txt")));
        assert!(change_attr(&[d.clone()], Attr::Hidden, true, true, &task).is_empty());
        assert!(hidden(&d.join("a.txt")) && hidden(&d.join("dentro/más")) && !hidden(&other) && !hidden(&file));
        assert!(change_attr(&[d.clone()], Attr::Hidden, false, true, &task).is_empty());
        assert!(!hidden(&d) && !hidden(&d.join("dentro/más/c.txt")));
        let gone = change_attr(&[t.path().join("no está")], Attr::Hidden, true, false, &task);
        assert!(gone.len() == 1 && gone[0].contains("no está: "), "{gone:?}");

        // Si se cancela, se deja a medias.
        task.cancel.cancel();
        assert!(w(&[d]).files == 0);
    }
}

#[cfg(test)]
mod space_tests {
    use super::*;

    #[test]
    fn lo_que_ocupa_una_carpeta() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("a");
        std::fs::create_dir_all(dir.join("b/c")).unwrap();
        std::fs::write(dir.join("uno"), vec![0; 10]).unwrap();
        std::fs::write(dir.join("b/c/dos"), vec![0; 300]).unwrap();
        // Un enlace a la carpeta de arriba no se sigue.
        #[cfg(unix)]
        std::os::unix::fs::symlink(tmp.path(), dir.join("b/vuelta")).unwrap();
        let task = Task::default();
        assert_eq!(occupied(&dir, &task), Some(310));
        assert_eq!(occupied(&dir.join("no está"), &task), None);
        #[cfg(target_os = "linux")]
        assert_eq!(occupied(Path::new("/proc"), &task), None);
        task.cancel.cancel();
        assert_eq!(occupied(&dir, &task), None);
    }
}
