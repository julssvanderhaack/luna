//! Destacados, etiquetas, recientes y marcadores (VIRT-08…16, TAG-01…04, SID-03…06).
//!
//! En Windows las rutas se comparan sin distinguir mayúsculas (TAG, «Windows»).

use crate::remote::{is_remote_path, RemoteLocation};
use crate::settings::{ConfigLock, Settings};
use std::path::{Path, PathBuf};

pub const RECENT_URI: &str = "recent:///";
pub const STARRED_URI: &str = "starred:///";
pub const TRASH_URI: &str = "trash:///";
pub const COMPUTER_URI: &str = "computer:///";

/// Nombres de las etiquetas (TAG-01), en español.
pub const TAG_NAMES: [&str; 7] = ["Rojo", "Naranja", "Amarillo", "Verde", "Azul", "Morado", "Gris"];

/// Lugar al que puede ir un panel.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Location {
    Dir(PathBuf),
    /// «Este equipo» (WIN32-02).
    Computer,
    Recent,
    Starred,
    Tag(u8),
    Trash,
    /// Una carpeta de un servidor SFTP o FTP.
    Remote(RemoteLocation),
}

impl Location {
    pub fn parse(s: &str) -> Option<Location> {
        let t = s.trim();
        match t {
            RECENT_URI | "recent:" | "recent://" => return Some(Location::Recent),
            STARRED_URI | "starred:" | "starred://" => return Some(Location::Starred),
            TRASH_URI | "trash:" | "trash://" | "shell:RecycleBinFolder" => return Some(Location::Trash),
            COMPUTER_URI | "computer:" | "shell:MyComputerFolder" => return Some(Location::Computer),
            _ => {}
        }
        if let Some(n) = t.strip_prefix("tag:///") {
            return n.parse::<u8>().ok().filter(|n| *n < 7).map(Location::Tag);
        }
        if t.is_empty() {
            return None;
        }
        if let Some(r) = RemoteLocation::parse(t) {
            return Some(Location::Remote(r));
        }
        Some(Location::Dir(PathBuf::from(t)))
    }

    pub fn uri(&self) -> String {
        match self {
            Location::Dir(p) => p.to_string_lossy().into_owned(),
            Location::Computer => COMPUTER_URI.into(),
            Location::Recent => RECENT_URI.into(),
            Location::Starred => STARRED_URI.into(),
            Location::Tag(n) => format!("tag:///{n}"),
            Location::Trash => TRASH_URI.into(),
            Location::Remote(r) => r.uri(),
        }
    }

    pub fn is_virtual(&self) -> bool {
        !matches!(self, Location::Dir(_))
    }

    pub fn dir(&self) -> Option<&Path> {
        match self {
            Location::Dir(p) => Some(p),
            _ => None,
        }
    }
}

/// Con qué se comparan dos rutas: en un disco sin distinguir mayúsculas; en un servidor,
/// distinguiéndolas.
pub fn path_key(p: &Path) -> String {
    if is_remote_path(p) {
        return p.to_string_lossy().trim_end_matches('/').to_string();
    }
    #[cfg(windows)]
    { p.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string() }
    #[cfg(not(windows))]
    { p.to_string_lossy().into_owned() }
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

/// ¿`p` está dentro de `dir` (o es `dir`)?
pub fn is_inside(p: &Path, dir: &Path) -> bool {
    #[cfg(not(windows))]
    if !is_remote_path(dir) { return p.starts_with(dir); }
    let (pk, dk) = (path_key(p), path_key(dir));
    let sep = if is_remote_path(dir) { '/' } else { '\\' };
    pk == dk || pk.starts_with(&format!("{dk}{sep}"))
}

/// Si `p` es `old` o está dentro, la ruta equivalente bajo `new` (VIRT-15).
pub fn rebase(p: &str, old: &Path, new: &Path) -> Option<String> {
    let remote = is_remote_path(old);
    #[cfg(not(windows))]
    if !remote { return Path::new(p).strip_prefix(old).ok().map(|rest| new.join(rest).to_string_lossy().into_owned()); }
    let pk = if remote { p.to_string() } else { p.to_lowercase() };
    let sep = if remote { '/' } else { '\\' };
    let ok = path_key(old);
    if pk == ok {
        return Some(new.to_string_lossy().into_owned());
    }
    if pk.starts_with(&format!("{ok}{sep}")) {
        let rest = &p[ok.len()..];
        return Some(format!("{}{}", new.to_string_lossy().trim_end_matches(sep), rest));
    }
    None
}

#[cfg(all(test, unix))]
mod unix_path_tests {
    use super::*;

    #[test]
    fn case_sensitive_paths_and_root() {
        assert!(!same_path(Path::new("/tmp/Archivo"), Path::new("/tmp/archivo")));
        assert!(is_inside(Path::new("/tmp/Archivo"), Path::new("/")));
        assert!(!is_inside(Path::new("/tmp/Archivo"), Path::new("/tmp/archivo")));
        assert_eq!(rebase("/tmp/a/b", Path::new("/tmp/a"), Path::new("/tmp/c")).as_deref(), Some("/tmp/c/b"));
        let path = Path::new("/tmp/una carpeta/ñ");
        assert_eq!(file_uri_to_path(&path_to_file_uri(path)).as_deref(), Some(path));
    }
}

// ---------------------------------------------------------------------------
// Destacados (VIRT-13…16)

pub fn is_starred(s: &Settings, p: &Path) -> bool {
    let k = path_key(p);
    s.starred.iter().any(|x| path_key(Path::new(x)) == k)
}

pub fn star(s: &mut Settings, paths: &[PathBuf]) {
    for p in paths.iter().rev() {
        if !is_starred(s, p) {
            s.starred.insert(0, p.to_string_lossy().into_owned());
        }
    }
}

pub fn unstar(s: &mut Settings, paths: &[PathBuf]) {
    let keys: Vec<String> = paths.iter().map(|p| path_key(p)).collect();
    s.starred.retain(|x| !keys.contains(&path_key(Path::new(x))));
}

// ---------------------------------------------------------------------------
// Etiquetas (TAG-01…04)

fn parse_tag(item: &str) -> Option<(u8, &str)> {
    let (n, p) = item.split_once('|')?;
    let n: u8 = n.parse().ok()?;
    (n < 7 && !p.is_empty()).then_some((n, p))
}

/// Etiquetas válidas sin repetir (gana la primera, TAG-02).
pub fn tag_entries(s: &Settings) -> Vec<(u8, PathBuf)> {
    let mut seen = std::collections::HashSet::new();
    s.tags
        .iter()
        .filter_map(|t| parse_tag(t))
        .filter(|(_, p)| seen.insert(if cfg!(windows) { p.to_lowercase() } else { path_key(Path::new(p)) }))
        .map(|(n, p)| (n, PathBuf::from(p)))
        .collect()
}

pub fn tag_of(s: &Settings, p: &Path) -> Option<u8> {
    let k = path_key(p);
    s.tags.iter().filter_map(|t| parse_tag(t)).find(|(_, x)| path_key(Path::new(x)) == k).map(|(n, _)| n)
}

/// Pone (`Some`) o quita (`None`) la etiqueta (TAG-03).
pub fn set_tag(s: &mut Settings, paths: &[PathBuf], tag: Option<u8>) {
    for p in paths {
        let k = path_key(p);
        if tag.is_some() && tag_of(s, p) == tag {
            continue;
        }
        s.tags.retain(|t| parse_tag(t).map(|(_, x)| path_key(Path::new(x)) != k).unwrap_or(false));
        if let Some(n) = tag {
            s.tags.insert(0, format!("{n}|{}", p.to_string_lossy()));
        }
    }
}

/// Colores en uso, en orden de índice (SID-07).
pub fn tags_in_use(s: &Settings) -> Vec<u8> {
    let mut v: Vec<u8> = tag_entries(s).into_iter().map(|(n, _)| n).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Mover o renombrar dentro de Luna: destacados y etiquetas siguen al archivo (VIRT-15, TAG-04).
/// Se calculan todos los destinos y se aplican de una vez (FALLO-10: intercambios a↔b).
pub fn follow_moves(s: &mut Settings, moves: &[(PathBuf, PathBuf)]) {
    if moves.is_empty() {
        return;
    }
    let map = |item: &str| -> String {
        for (old, new) in moves {
            if let Some(r) = rebase(item, old, new) {
                return r;
            }
        }
        item.to_string()
    };
    let starred: Vec<String> = s.starred.iter().map(|x| map(x)).collect();
    let mut seen = std::collections::HashSet::new();
    s.starred = starred.into_iter().filter(|x| seen.insert(if cfg!(windows) { x.to_lowercase() } else { path_key(Path::new(x)) })).collect();
    s.tags = s
        .tags
        .iter()
        .map(|t| match parse_tag(t) {
            Some((n, p)) => format!("{n}|{}", map(p)),
            None => t.clone(),
        })
        .collect();
}

// ---------------------------------------------------------------------------
// Recientes (VIRT-08…11)

pub fn add_recent(s: &mut Settings, p: &Path) {
    let k = path_key(p);
    s.recent.retain(|x| x.split_once('|').map(|(_, q)| path_key(Path::new(q)) != k).unwrap_or(false));
    let ms = chrono::Utc::now().timestamp_millis();
    s.recent.insert(0, format!("{ms}|{}", p.to_string_lossy()));
    s.recent.truncate(200);
}

/// Rutas recientes, la última primero.
pub fn recent_paths(s: &Settings) -> Vec<PathBuf> {
    s.recent.iter().filter_map(|x| x.split_once('|')).map(|(_, p)| PathBuf::from(p)).collect()
}

/// Destinos recientes de «Mover a / Copiar a» (OPS-61).
pub fn add_transfer_recent(s: &mut Settings, p: &Path) {
    let k = path_key(p);
    s.transfer_recent.retain(|x| path_key(Path::new(x)) != k);
    s.transfer_recent.insert(0, p.to_string_lossy().into_owned());
    s.transfer_recent.truncate(8);
}

// ---------------------------------------------------------------------------
// Marcadores (SID-03…06). En Windows, `%APPDATA%\Luna\bookmarks` con el mismo formato que GTK.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub path: PathBuf,
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum BookmarkLine {
    Local(Bookmark),
    /// Línea que Luna no entiende: se conserva (FALLO-09).
    Other(String),
}

#[derive(Debug, Clone, Default)]
pub struct Bookmarks {
    lines: Vec<BookmarkLine>,
}

/// `file:///C:/a%20b` → `C:\a b`
pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    #[cfg(windows)]
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    #[cfg(unix)]
    let rest = if rest.starts_with('/') { rest } else { rest.strip_prefix("localhost")? };
    #[cfg(unix)]
    if !rest.starts_with('/') { return None; }
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    #[cfg(windows)]
    {
        let s = String::from_utf8(out).ok()?;
        let s = if s.len() >= 2 && s.as_bytes()[1] == b':' { s } else { format!("\\\\{s}") };
        Some(PathBuf::from(s.replace('/', "\\")))
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        if out.contains(&0) { return None; }
        Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
    }
}

/// `C:\a b` → `file:///C:/a%20b` (codificación de THB-10).
pub fn path_to_file_uri(p: &Path) -> String {
    // Lo de un servidor ya es una dirección: solo los espacios, que separan el nombre.
    if is_remote_path(p) {
        return p.to_string_lossy().replace(' ', "%20");
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let mut out = String::from("file://");
        for &b in p.as_os_str().as_bytes() {
            let c = char::from(b);
            if c.is_ascii_alphanumeric() || "!$&'()*+,-./:=@_~".contains(c) { out.push(c); }
            else { out.push_str(&format!("%{b:02X}")); }
        }
        return out;
    }
    #[cfg(windows)]
    {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !s.starts_with("//") {
        out.push('/');
    } else {
        out.truncate(5);
    }
    for b in s.as_bytes() {
        let c = *b as char;
        if c.is_ascii_alphanumeric() || "!$&'()*+,-./:=@_~".contains(c) {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
    }
}

impl Bookmarks {
    pub fn file(config_dir: &Path) -> PathBuf {
        config_dir.join("bookmarks")
    }

    pub fn load(config_dir: &Path) -> Bookmarks {
        let text = std::fs::read_to_string(Self::file(config_dir)).unwrap_or_default();
        Bookmarks::parse(&text)
    }

    pub fn parse(text: &str) -> Bookmarks {
        let lines = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                let (uri, label) = match l.split_once(' ') {
                    Some((u, lab)) => (u, Some(lab.to_string())),
                    None => (l, None),
                };
                match RemoteLocation::parse(uri).map(|r| r.to_path()).or_else(|| file_uri_to_path(uri)) {
                    Some(path) => BookmarkLine::Local(Bookmark { path, label }),
                    None => BookmarkLine::Other(l.to_string()),
                }
            })
            .collect();
        Bookmarks { lines }
    }

    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for l in &self.lines {
            match l {
                BookmarkLine::Local(b) => {
                    s.push_str(&path_to_file_uri(&b.path));
                    if let Some(lab) = &b.label {
                        s.push(' ');
                        s.push_str(lab);
                    }
                }
                BookmarkLine::Other(o) => s.push_str(o),
            }
            s.push('\n');
        }
        s
    }

    /// Escribe aparte y renombra (FALLO-09).
    pub fn save(&self, config_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(config_dir)?;
        let f = Self::file(config_dir);
        let tmp = f.with_extension("luna-tmp");
        std::fs::write(&tmp, self.to_text())?;
        luna_platform::rename_replace(&tmp, &f)
    }

    /// Cambia los marcadores sobre el fichero tal como está en este momento, que otra ventana
    /// pudo cambiar, y lo escribe bajo el candado (L01). Devuelve los marcadores tal como quedan
    /// y lo que devolvió `change`.
    pub fn change_on_disk<R>(config_dir: &Path, change: impl FnOnce(&mut Bookmarks) -> R) -> std::io::Result<(Bookmarks, R)> {
        let _lock = ConfigLock::take(config_dir).ok();
        let text = match std::fs::read_to_string(Self::file(config_dir)) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let mut b = Bookmarks::parse(&text);
        let r = change(&mut b);
        b.save(config_dir)?;
        Ok((b, r))
    }

    pub fn items(&self) -> Vec<Bookmark> {
        self.lines
            .iter()
            .filter_map(|l| match l {
                BookmarkLine::Local(b) => Some(b.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn contains(&self, p: &Path) -> bool {
        self.items().iter().any(|b| same_path(&b.path, p))
    }

    /// SID-06: al final; si ya está, nada.
    pub fn add(&mut self, p: &Path) -> bool {
        if self.contains(p) {
            return false;
        }
        self.lines.push(BookmarkLine::Local(Bookmark { path: p.to_path_buf(), label: None }));
        true
    }

    pub fn remove(&mut self, p: &Path) {
        self.lines.retain(|l| !matches!(l, BookmarkLine::Local(b) if same_path(&b.path, p)));
    }

    /// SID-26: vacío o igual al nombre de la carpeta quita la etiqueta.
    pub fn rename(&mut self, p: &Path, label: &str) {
        for l in &mut self.lines {
            if let BookmarkLine::Local(b) = l {
                if same_path(&b.path, p) {
                    let t = label.trim();
                    let folder = b.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    b.label = if t.is_empty() || t == folder { None } else { Some(t.to_string()) };
                }
            }
        }
    }

    /// SID-31: el movido queda justo antes de `before`; sin `before`, al final.
    pub fn reorder(&mut self, p: &Path, before: Option<&Path>) {
        let Some(i) = self.lines.iter().position(|l| matches!(l, BookmarkLine::Local(b) if same_path(&b.path, p))) else { return };
        let item = self.lines.remove(i);
        let at = before
            .and_then(|q| self.lines.iter().position(|l| matches!(l, BookmarkLine::Local(b) if same_path(&b.path, q))))
            .unwrap_or(self.lines.len());
        self.lines.insert(at, item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn fallo_10_intercambio_conserva_etiquetas() {
        let mut s = Settings::default();
        set_tag(&mut s, &[PathBuf::from(r"C:\d\a")], Some(0));
        set_tag(&mut s, &[PathBuf::from(r"C:\d\b")], Some(4));
        follow_moves(&mut s, &[(PathBuf::from(r"C:\d\a"), PathBuf::from(r"C:\d\b")), (PathBuf::from(r"C:\d\b"), PathBuf::from(r"C:\d\a"))]);
        assert_eq!(tag_of(&s, Path::new(r"C:\d\b")), Some(0));
        assert_eq!(tag_of(&s, Path::new(r"C:\d\a")), Some(4));
    }

    #[test]
    #[cfg(windows)]
    fn virt_15_prefijo_y_mayusculas() {
        let mut s = Settings::default();
        star(&mut s, &[PathBuf::from(r"C:\Fotos\2024\x.jpg")]);
        follow_moves(&mut s, &[(PathBuf::from(r"c:\fotos"), PathBuf::from(r"D:\Archivo\Fotos"))]);
        assert!(is_starred(&s, Path::new(r"D:\Archivo\Fotos\2024\x.jpg")));
    }

    #[test]
    fn tag_03_mismo_color_no_cambia() {
        let mut s = Settings::default();
        set_tag(&mut s, &[PathBuf::from(r"C:\a")], Some(2));
        set_tag(&mut s, &[PathBuf::from(r"C:\b")], Some(3));
        set_tag(&mut s, &[PathBuf::from(r"C:\a")], Some(2));
        assert_eq!(s.tags[0], r"3|C:\b");
        set_tag(&mut s, &[PathBuf::from(r"C:\a")], None);
        assert_eq!(tag_of(&s, Path::new(r"C:\a")), None);
        assert_eq!(tags_in_use(&s), [3]);
    }

    #[test]
    #[cfg(windows)]
    fn fallo_09_marcadores_conservan_lineas() {
        let mut b = Bookmarks::parse("file:///C:/Users/x%20y Mi%20carpeta\nsmb://servidor/raro\nfile:///D:/z\n");
        assert_eq!(b.items()[0].path, PathBuf::from(r"C:\Users\x y"));
        b.add(Path::new(r"E:\nuevo"));
        b.reorder(Path::new(r"E:\nuevo"), Some(Path::new(r"d:\z")));
        let t = b.to_text();
        assert!(t.contains("smb://servidor/raro"));
        assert_eq!(Bookmarks::parse(&t).items().iter().map(|x| x.path.clone()).collect::<Vec<_>>(), [PathBuf::from(r"C:\Users\x y"), PathBuf::from(r"E:\nuevo"), PathBuf::from(r"D:\z")]);
    }

    /// L01: los marcadores se cambian sobre lo que hay en el fichero: lo que hace una ventana se
    /// suma a lo de las demás.
    #[test]
    fn marcadores_de_varias_ventanas() {
        let dir = tempfile::tempdir().unwrap();
        let uno = if cfg!(windows) { Path::new(r"C:\uno") } else { Path::new("/tmp/uno") };
        let dos = if cfg!(windows) { Path::new(r"C:\dos") } else { Path::new("/tmp/dos") };
        let (_, nuevo) = Bookmarks::change_on_disk(dir.path(), |b| b.add(uno)).unwrap();
        assert!(nuevo);
        Bookmarks::change_on_disk(dir.path(), |b| b.add(dos)).unwrap();
        Bookmarks::change_on_disk(dir.path(), |b| b.rename(uno, "Primera")).unwrap();
        let disco = Bookmarks::load(dir.path());
        assert_eq!(disco.items().len(), 2);
        assert_eq!(disco.items()[0].label.as_deref(), Some("Primera"));
        assert_eq!(disco.items()[1].path, dos);
    }

    #[test]
    fn location_parse() {
        assert_eq!(Location::parse("tag:///3"), Some(Location::Tag(3)));
        assert_eq!(Location::parse("tag:///9"), None);
        assert_eq!(Location::parse("recent:///"), Some(Location::Recent));
    }
}

#[cfg(test)]
mod remote_tests {
    use super::*;

    #[test]
    fn en_un_servidor_las_mayusculas_cuentan() {
        let a = Path::new("sftp://nas/home/Ana");
        assert!(!same_path(a, Path::new("sftp://nas/home/ana")));
        assert!(same_path(a, Path::new("sftp://nas/home/Ana/")));
        assert!(is_inside(Path::new("sftp://nas/home/Ana/x"), a));
        assert!(!is_inside(Path::new("sftp://nas/home/Anabel"), a));
        assert!(is_inside(Path::new("sftp://nas/home"), Path::new("sftp://nas/")));
        assert_eq!(rebase("sftp://nas/home/Ana/x", a, Path::new("sftp://nas/home/eva")).as_deref(), Some("sftp://nas/home/eva/x"));
        assert_eq!(rebase("sftp://nas/home/ana/x", a, Path::new("sftp://nas/home/eva")), None);
        assert_eq!(Location::parse("sftp://nas/home").map(|l| l.uri()).as_deref(), Some("sftp://nas/home"));
    }
}

#[cfg(test)]
mod remote_bookmark_tests {
    use super::*;

    #[test]
    fn un_marcador_de_un_servidor_se_guarda_como_su_direccion() {
        let path = RemoteLocation::parse("sftp://ana@nas/home/ana/mis cosas/100%25").unwrap().to_path();
        let mut b = Bookmarks::parse("");
        assert!(b.add(&path));
        b.rename(&path, "Mis cosas");
        assert_eq!(b.to_text(), "sftp://ana@nas/home/ana/mis%20cosas/100%25 Mis cosas\n");
        let back = Bookmarks::parse(&b.to_text()).items();
        assert_eq!((back[0].path.as_path(), back[0].label.as_deref()), (path.as_path(), Some("Mis cosas")));
    }
}
