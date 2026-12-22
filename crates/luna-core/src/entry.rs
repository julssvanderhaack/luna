//! Entrada de archivo y listado de una carpeta (MOD-01…15).

use crate::collate::{sort_key, SortKey};
use crate::mime;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// Un elemento de una carpeta, de una búsqueda o de un lugar virtual.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Nombre tal cual (GEN-08: no es texto).
    pub name: OsString,
    /// Nombre para mostrar.
    pub display: String,
    pub path: PathBuf,
    /// Bytes; en carpetas, número de elementos; −1 = desconocido.
    pub size: i64,
    /// En carpetas, los bytes de todo lo que contienen, si se han medido.
    pub occupied: Option<u64>,
    /// Fecha de modificación en segundos Unix.
    pub mtime: i64,
    pub is_dir: bool,
    pub is_link: bool,
    pub broken: bool,
    pub hidden: bool,
    pub system: bool,
    pub readonly: bool,
    /// Solo en la nube (WIN32-11).
    pub online_only: bool,
    /// Sin permiso de lectura (se marca al fallar, no por adelantado).
    pub unreadable: bool,
    pub mime: &'static str,
    pub link_target: Option<PathBuf>,
    /// Carpeta que lo contiene, en búsquedas y lugares virtuales (columna «Ubicación»).
    pub location: Option<PathBuf>,
    /// En la papelera: la ruta original.
    pub original: Option<PathBuf>,
    /// Clave de orden del nombre (MOD-41).
    pub key: SortKey,
}

/// Adónde lleva un enlace, como se escribe: Windows lo da con un `\\?\` delante.
fn plain(p: PathBuf) -> PathBuf {
    let text = p.to_string_lossy().into_owned();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.get(1..2) == Some(":") => rest.into(),
        Some(rest) => rest.strip_prefix(r"UNC\").map_or(p, |rest| format!(r"\\{rest}").into()),
        None => p,
    }
}

impl Entry {
    /// Lee los datos de `path` sin seguir enlaces; si es enlace, los del destino (MOD-02).
    pub fn from_path(path: &Path) -> Entry {
        let name = path.file_name().map(|n| n.to_os_string()).unwrap_or_else(|| path.as_os_str().to_os_string());
        match std::fs::symlink_metadata(path) {
            Ok(meta) => Entry::from_meta(name, path.to_path_buf(), &meta),
            Err(_) => Entry::broken(name, path.to_path_buf()),
        }
    }

    /// MOD-03: si el `stat` falla del todo, se lista igualmente como roto.
    pub fn broken(name: OsString, path: PathBuf) -> Entry {
        let display = name.to_string_lossy().into_owned();
        let hidden = cfg!(unix) && display.starts_with('.');
        Entry {
            key: sort_key(&display, crate::i18n::is_spanish()),
            display,
            name,
            path,
            size: 0,
            occupied: None,
            mtime: 0,
            is_dir: false,
            is_link: false,
            broken: true,
            hidden,
            system: false,
            readonly: false,
            online_only: false,
            unreadable: false,
            mime: mime::UNKNOWN,
            link_target: None,
            location: None,
            original: None,
        }
    }

    pub fn from_meta(name: OsString, path: PathBuf, meta: &std::fs::Metadata) -> Entry {
        let display = name.to_string_lossy().into_owned();
        let attrs = luna_platform::attrs(meta);
        let is_link = meta.file_type().is_symlink();
        let mut e = Entry::broken(name, path);
        e.display = display;
        e.broken = false;
        e.is_link = is_link;
        // Windows marca como ocultas y de sistema las raíces de los discos.
        let root = e.path.parent().is_none();
        e.hidden = (attrs.hidden || (cfg!(unix) && e.name.to_string_lossy().starts_with('.'))) && !root;
        e.system = attrs.system && !root;
        e.readonly = attrs.readonly;
        e.online_only = attrs.online_only;
        let mut m = meta.clone();
        if is_link {
            e.link_target = std::fs::read_link(&e.path).ok().map(plain);
            match std::fs::metadata(&e.path) {
                Ok(target) => m = target,
                Err(_) => {
                    e.broken = true;
                    e.mime = mime::SYMLINK;
                }
            }
        }
        e.is_dir = m.is_dir();
        e.mtime = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        if e.is_dir {
            e.size = -1;
            e.mime = mime::DIRECTORY;
        } else {
            e.size = m.len() as i64;
            if !e.broken {
                e.mime = mime::by_size(mime::from_name(&e.display), m.len());
            }
        }
        e
    }

    /// Nombre sin las comillas de la ruta, para comparar sin mayúsculas (WIN32-05).
    pub fn name_lower(&self) -> String {
        self.display.to_lowercase()
    }

    /// Recalcula la clave tras renombrar (MOD-41).
    pub fn rekey(&mut self) {
        self.key = sort_key(&self.display, crate::i18n::is_spanish());
    }

    /// ¿Necesita mirar el contenido para saber su tipo? (MOD-16: sin punto y desconocido).
    pub fn needs_sniff(&self) -> bool {
        !self.is_dir && !self.broken && !self.online_only && self.mime == mime::UNKNOWN && !self.display.trim_start_matches('.').contains('.')
    }
}

/// Error al abrir una carpeta (MOD-12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListError {
    PermissionDenied,
    NotFound,
    Other(String),
}

/// Lista una carpeta (paso 1 de MOD-08). `.` y `..` nunca salen (MOD-04).
pub fn list_dir(dir: &Path) -> Result<Vec<Entry>, ListError> {
    let rd = std::fs::read_dir(dir).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => ListError::PermissionDenied,
        std::io::ErrorKind::NotFound => ListError::NotFound,
        _ => ListError::Other(luna_platform::io_error_text(&e)),
    })?;
    let mut out = Vec::new();
    for de in rd {
        let Ok(de) = de else { continue };
        let name = de.file_name();
        let path = de.path();
        // En Windows `DirEntry::metadata` sale de los datos de FindNextFile: no cuesta otra llamada.
        let e = match de.metadata() {
            Ok(m) => Entry::from_meta(name, path, &m),
            Err(_) => Entry::broken(name, path),
        };
        out.push(e);
    }
    Ok(out)
}

/// Mira el contenido de los archivos sin extensión (paso 2 de MOD-08), con un presupuesto
/// de 3000 ms (MOD-09). Devuelve (índice, tipo) de los que cambian.
pub fn sniff_types(entries: &[Entry], budget: Duration) -> Vec<(usize, &'static str)> {
    let start = Instant::now();
    let mut out = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if start.elapsed() > budget {
            break;
        }
        if !e.needs_sniff() {
            continue;
        }
        let mut head = [0u8; 512];
        let n = std::fs::File::open(&e.path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
        let t = mime::from_content(&head[..n], e.size.max(0) as u64);
        if t != mime::UNKNOWN {
            out.push((i, t));
        }
    }
    out
}

/// Cuenta los elementos de cada subcarpeta (paso 3 de MOD-08; MOD-10).
pub fn count_children(entries: &[Entry], show_hidden: bool, budget: Duration) -> Vec<(usize, i64)> {
    let start = Instant::now();
    let mut out = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if start.elapsed() > budget {
            break;
        }
        if !e.is_dir || e.online_only {
            continue;
        }
        out.push((i, count_items(&e.path, show_hidden)));
    }
    out
}

/// Lo que da `count_items` de una carpeta que no se puede ver por falta de permiso.
pub const DENIED: i64 = -2;

/// Número de entradas directas; −1 si no se puede abrir (o `DENIED`).
pub fn count_items(dir: &Path, show_hidden: bool) -> i64 {
    match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .flatten()
            .filter(|d| {
                show_hidden
                    || (!(cfg!(unix) && d.file_name().to_string_lossy().starts_with('.'))
                        && d.metadata().map(|m| !luna_platform::attrs(&m).hidden).unwrap_or(true))
            })
            .count() as i64,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => DENIED,
        Err(_) => -1,
    }
}

/// Normaliza una ruta sin tocar el disco (MOD-15, PAN-01): quita `.`, resuelve `..`
/// y barras repetidas; acepta `/` como separador.
pub fn normalize(path: &Path) -> PathBuf {
    use std::path::Component;
    #[cfg(windows)]
    let p = PathBuf::from(path.to_string_lossy().replace('/', "\\"));
    #[cfg(not(windows))]
    let p = path.to_path_buf();
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if out.parent().is_some() && out.file_name().is_some() {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        return p;
    }
    // «C:» → «C:\»
    #[cfg(windows)]
    {
        let t = out.to_string_lossy();
        if t.len() == 2 && t.ends_with(':') {
            return PathBuf::from(format!("{t}\\"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn rutas_y_ocultos_unix() {
        assert_eq!(normalize(Path::new("/tmp/a/../b")), PathBuf::from("/tmp/b"));
        let d = tempfile::tempdir().unwrap();
        let visible = d.path().join("visible");
        let hidden = d.path().join(".oculto");
        std::fs::write(&visible, b"").unwrap();
        std::fs::write(&hidden, b"").unwrap();
        assert!(!Entry::from_path(&visible).hidden);
        assert!(Entry::from_path(&hidden).hidden);
        assert_eq!(count_items(d.path(), false), 1);
        assert_eq!(count_items(d.path(), true), 2);
    }

    #[test]
    #[cfg(windows)]
    fn adonde_lleva_un_enlace() {
        let to = |p: &str| plain(p.into()).to_string_lossy().into_owned();
        assert_eq!([r"\\?\C:\a b\ñ.txt", r"\\?\UNC\equipo\fotos", r"..\otro.txt", r"\\?\Volume{1234}\x"].map(to), [r"C:\a b\ñ.txt", r"\\equipo\fotos", r"..\otro.txt", r"\\?\Volume{1234}\x"]);
        // Una junta, que no pide permisos especiales, se enseña igual.
        let d = tempfile::tempdir().unwrap();
        let (real, link) = (d.path().join("de verdad"), d.path().join("enlace"));
        std::fs::create_dir(&real).unwrap();
        let made = luna_platform::hidden_command("cmd").args(["/c", "mklink", "/J"]).args([&link, &real]).output().unwrap();
        assert!(made.status.success(), "{made:?}");
        let e = Entry::from_path(&link);
        assert_eq!((e.is_link, e.is_dir, e.link_target), (true, true, Some(real)));
    }

    /// Una carpeta que no se deja ver se distingue de una vacía y de una que no está.
    #[test]
    #[cfg(windows)]
    fn mod_10_contar_sin_permiso() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("cerrada");
        std::fs::create_dir(&dir).unwrap();
        assert_eq!((count_items(&dir, true), count_items(&d.path().join("no está"), true)), (0, -1));
        let acl = |args: &[&str]| luna_platform::hidden_command("icacls").arg(&dir).args(args).output().unwrap().status.success();
        assert!(acl(&["/deny", "*S-1-1-0:(RD)"]));
        let seen = count_items(&dir, true);
        assert!(acl(&["/remove:d", "*S-1-1-0"]));
        assert_eq!((seen, count_items(&dir, true)), (DENIED, 0));
    }

    #[test]
    fn mod_04_lista_todo_tal_cual() {
        let d = tempfile::tempdir().unwrap();
        for n in ["a b.txt", "ñu", "x'y\"z", "Música"] {
            let n = n.replace('"', "_");
            std::fs::write(d.path().join(n), b"1").unwrap();
        }
        std::fs::create_dir(d.path().join("sub")).unwrap();
        let v = list_dir(d.path()).unwrap();
        assert_eq!(v.len(), 5);
        let sub = v.iter().find(|e| e.display == "sub").unwrap();
        assert!(sub.is_dir);
        assert_eq!(sub.mime, mime::DIRECTORY);
    }

    /// Windows marca como ocultas las raíces de los discos: aquí no lo están.
    #[cfg(windows)]
    #[test]
    fn las_raices_no_se_esconden() {
        let root = Path::new(&std::env::var("SystemDrive").unwrap_or("C:".into())).join("\\");
        let e = Entry::from_path(&root);
        assert!(e.is_dir && !e.hidden && !e.system, "{}: {e:?}", root.display());
    }

    #[test]
    fn mod_12_no_existe() {
        assert_eq!(list_dir(Path::new(r"C:\no\existe\nunca")).unwrap_err(), ListError::NotFound);
    }

    #[test]
    fn mod_15_normaliza() {
        #[cfg(windows)]
        {
            assert_eq!(normalize(Path::new(r"C:\a\.\b\..\c\\")), PathBuf::from(r"C:\a\c"));
            assert_eq!(normalize(Path::new("C:/a/b")), PathBuf::from(r"C:\a\b"));
            assert_eq!(normalize(Path::new(r"C:\..")), PathBuf::from(r"C:\"));
        }
    }

    #[test]
    fn mod_08_paso_2_y_3() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("LEEME"), b"hola, mundo").unwrap();
        std::fs::write(d.path().join("vacio"), b"").unwrap();
        std::fs::create_dir(d.path().join("c")).unwrap();
        std::fs::write(d.path().join("c").join("1"), b"").unwrap();
        std::fs::write(d.path().join("c").join("2"), b"").unwrap();
        let v = list_dir(d.path()).unwrap();
        let t = sniff_types(&v, Duration::from_secs(3));
        assert_eq!(t.len(), 2);
        let c = count_children(&v, false, Duration::from_secs(3));
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].1, 2);
    }
}
