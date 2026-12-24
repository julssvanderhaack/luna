//! Copiar y mover entre el equipo y un servidor, o entre dos sitios de servidores, y borrar en
//! ellos. Cada archivo llega primero con `.luna-part` y solo toma su nombre cuando está entero;
//! al mover, el origen se borra después, y solo lo que se ha copiado.

use super::{RemoteEntry, RemoteFs};
use luna_core::bg::Task;
use luna_core::names::{self, unique_name_with};
use luna_core::ops::Answer;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

const PART: &str = ".luna-part";

/// Un lado de la copia: el equipo o un servidor. Las rutas van como texto.
pub enum Store<'a> {
    Local,
    Remote(&'a mut dyn RemoteFs),
}

fn local_entry(path: &Path) -> io::Result<Option<RemoteEntry>> {
    let own = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let is_link = own.file_type().is_symlink();
    let target = if is_link { fs::metadata(path).ok() } else { None };
    let m = target.as_ref().unwrap_or(&own);
    Ok(Some(RemoteEntry {
        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        is_dir: m.is_dir(),
        is_link,
        broken: is_link && target.is_none(),
        size: m.len(),
        mtime: m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64),
    }))
}

impl Store<'_> {
    fn is_local(&self) -> bool {
        matches!(self, Store::Local)
    }

    pub fn join(&self, dir: &str, name: &str) -> String {
        match self {
            Store::Local => Path::new(dir).join(name).to_string_lossy().into_owned(),
            Store::Remote(_) => format!("{}/{name}", dir.trim_end_matches('/')),
        }
    }

    /// Lo que hay en `path`, sin seguir el enlace para saber que lo es.
    pub fn info(&mut self, path: &str) -> io::Result<Option<RemoteEntry>> {
        match self {
            Store::Local => local_entry(Path::new(path)),
            Store::Remote(s) => match s.lstat(path)? {
                Some(e) if e.is_link => Ok(Some(match s.stat(path)? {
                    Some(to) => RemoteEntry { is_link: true, ..to },
                    None => RemoteEntry { broken: true, ..e },
                })),
                other => Ok(other),
            },
        }
    }

    fn list(&mut self, dir: &str) -> io::Result<Vec<RemoteEntry>> {
        match self {
            Store::Local => {
                let mut out = Vec::new();
                for item in fs::read_dir(dir)? {
                    out.extend(local_entry(&item?.path())?);
                }
                Ok(out)
            }
            Store::Remote(s) => s.list(dir),
        }
    }

    fn mkdir(&mut self, path: &str) -> io::Result<()> {
        match self {
            Store::Local => fs::create_dir(path),
            Store::Remote(s) => s.mkdir(path),
        }
    }

    fn remove_file(&mut self, path: &str) -> io::Result<()> {
        match self {
            Store::Local => fs::remove_file(path),
            Store::Remote(s) => s.remove_file(path),
        }
    }

    fn remove_dir(&mut self, path: &str) -> io::Result<()> {
        match self {
            Store::Local => fs::remove_dir(path),
            Store::Remote(s) => s.remove_dir(path),
        }
    }

    fn replace(&mut self, from: &str, to: &str) -> io::Result<()> {
        match self {
            Store::Local => fs::rename(from, to),
            Store::Remote(s) => s.replace(from, to),
        }
    }
}

/// El nombre con el que se puede guardar en Windows lo que en el servidor se llama `name`.
/// Las barras no pueden llevar a escribir fuera de la carpeta.
pub fn local_name(name: &str) -> String {
    let mut out: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    out.truncate(out.trim_end_matches(['.', ' ']).len());
    if out.is_empty() {
        return "_".into();
    }
    // Los nombres de aparato (`CON`, `NUL`…).
    if names::validate(&out).is_err() {
        out.insert(0, '_');
    }
    out
}

/// Qué no se ha podido hacer, y con qué.
#[derive(Debug)]
pub struct Problem {
    pub path: String,
    pub what: Why,
}

#[derive(Debug)]
pub enum Why {
    Io(io::Error),
    /// Un enlace a una carpeta: no se sigue, para no dar vueltas.
    FolderLink,
    /// Un archivo donde hay una carpeta, o al revés.
    Kind,
    /// Lo que ha llegado no mide lo mismo que el original.
    Size,
}

/// `Err`: se ha cancelado.
type Flow<T> = Result<T, ()>;

pub struct Transfer<'a> {
    pub from: Store<'a>,
    pub to: Store<'a>,
    /// Mover: el origen se borra después.
    pub cut: bool,
    pub task: &'a Task,
    /// Ya existe `name`: qué se hace. Con lo que llega y lo que había.
    pub ask: &'a mut dyn FnMut(&str, &RemoteEntry, &RemoteEntry) -> Answer,
    /// Donde dejar de paso lo que va de un servidor a otro.
    pub temp: PathBuf,
    pub problems: Vec<Problem>,
    /// Lo que ha quedado en la carpeta de destino.
    pub made: Vec<String>,
}

impl Transfer<'_> {
    /// Lleva cada ruta de `sources` a la carpeta `dest`.
    pub fn run(&mut self, sources: &[String], dest: &str) {
        self.run_with_paths(sources, dest, &mut |_, _| {});
    }

    /// Comunica el nombre definitivo, después de resolver los conflictos.
    pub fn run_with_paths(&mut self, sources: &[String], dest: &str, current: &mut dyn FnMut(&str, &str)) {
        let relay = !self.from.is_local() && !self.to.is_local();
        let total = sources.iter().map(|s| self.weigh(s)).sum::<u64>();
        let total = if relay { total.saturating_mul(2) } else { total };
        self.task.set_total(total);
        for source in sources {
            if self.task.is_cancelled() {
                return;
            }
            let name = source.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("").to_owned();
            match self.item(source, dest, &name, current) {
                Ok(Some(path)) => self.made.push(path),
                Ok(None) => {}
                Err(()) => return,
            }
        }
    }

    /// Lo que ocupa, para la barra de progreso. Lo que no se pueda leer no cuenta.
    fn weigh(&mut self, path: &str) -> u64 {
        if self.task.is_cancelled() {
            return 0;
        }
        match self.from.info(path) {
            Ok(Some(e)) if e.is_dir && !e.is_link => {
                let children = self.from.list(path).unwrap_or_default();
                children.iter().map(|c| if c.is_dir && !c.is_link { self.weigh(&self.from.join(path, &c.name)) } else { c.size }).sum()
            }
            Ok(Some(e)) if !e.is_dir => e.size,
            _ => 0,
        }
    }

    fn problem(&mut self, path: &str, what: Why) {
        self.problems.push(Problem { path: path.to_owned(), what });
    }

    /// Devuelve dónde ha quedado; `None` si no se ha copiado entero.
    fn item(&mut self, source: &str, dest: &str, name: &str, current: &mut dyn FnMut(&str, &str)) -> Flow<Option<String>> {
        if self.task.is_cancelled() {
            return Err(());
        }
        let info = match self.from.info(source) {
            Ok(Some(info)) => info,
            Ok(None) => {
                self.problem(source, Why::Io(io::ErrorKind::NotFound.into()));
                return Ok(None);
            }
            Err(e) => {
                self.problem(source, Why::Io(e));
                return Ok(None);
            }
        };
        if info.is_link && info.is_dir {
            self.problem(source, Why::FolderLink);
            return Ok(None);
        }
        let mut name = if self.to.is_local() { local_name(name) } else { name.to_owned() };
        let mut target = self.to.join(dest, &name);
        let mut there = match self.to.info(&target) {
            Ok(there) => there,
            Err(e) => {
                self.problem(&target, Why::Io(e));
                return Ok(None);
            }
        };
        if let Some(old) = &there {
            if !(info.is_dir && old.is_dir) {
                match (self.ask)(&name, &info, old) {
                    Answer::Skip => return Ok(None),
                    Answer::Cancel => return Err(()),
                    Answer::KeepBoth => {
                        let taken = match self.to.list(dest) {
                            Ok(all) => all,
                            Err(e) => {
                                self.problem(dest, Why::Io(e));
                                return Ok(None);
                            }
                        };
                        // En Windows no cuentan las mayúsculas; en el servidor, sí.
                        let fold = self.to.is_local();
                        name = unique_name_with(&name, |n| {
                            taken.iter().any(|e| if fold { e.name.to_lowercase() == n.to_lowercase() } else { e.name == n })
                        });
                        target = self.to.join(dest, &name);
                        there = None;
                    }
                    Answer::Replace if info.is_dir != old.is_dir => {
                        self.problem(&target, Why::Kind);
                        return Ok(None);
                    }
                    Answer::Replace => {}
                }
            }
        }
        if info.is_dir {
            self.folder(source, &target, there.is_some(), current)
        } else {
            current(source, &target);
            self.file(source, &target, &info)
        }
    }

    fn folder(&mut self, source: &str, target: &str, exists: bool, current: &mut dyn FnMut(&str, &str)) -> Flow<Option<String>> {
        if !exists {
            if let Err(e) = self.to.mkdir(target) {
                self.problem(target, Why::Io(e));
                return Ok(None);
            }
        }
        let children = match self.from.list(source) {
            Ok(children) => children,
            Err(e) => {
                self.problem(source, Why::Io(e));
                return Ok(None);
            }
        };
        let mut whole = true;
        for child in children {
            let path = self.from.join(source, &child.name);
            whole &= self.item(&path, target, &child.name, current)?.is_some();
        }
        // Lo que se ha saltado se queda donde estaba, y su carpeta con ello.
        if whole && self.cut {
            if let Err(e) = self.from.remove_dir(source) {
                self.problem(source, Why::Io(e));
            }
        }
        Ok(whole.then(|| target.to_owned()))
    }

    fn file(&mut self, source: &str, target: &str, info: &RemoteEntry) -> Flow<Option<String>> {
        let part = format!("{target}{PART}");
        let moved = self.send(source, &part, info).and_then(|()| {
            let got = self.to.info(&part).map_err(Why::Io)?.map(|e| e.size);
            if got != Some(info.size) {
                return Err(Why::Size);
            }
            self.to.replace(&part, target).map_err(Why::Io)
        });
        if let Err(why) = moved {
            let _ = self.to.remove_file(&part);
            if self.task.is_cancelled() {
                return Err(());
            }
            self.problem(source, why);
            return Ok(None);
        }
        if self.cut {
            if let Err(e) = self.from.remove_file(source) {
                self.problem(source, Why::Io(e));
            }
        }
        Ok(Some(target.to_owned()))
    }

    /// Pone en `part` el contenido de `source`.
    fn send(&mut self, source: &str, part: &str, info: &RemoteEntry) -> Result<(), Why> {
        let task = self.task;
        let mut step = |n: u64| {
            task.add(n);
            !task.is_cancelled()
        };
        match (&mut self.from, &mut self.to) {
            (Store::Local, Store::Remote(to)) => {
                let mut file = fs::File::open(source).map_err(Why::Io)?;
                to.upload(&mut file, part, &mut step).map_err(Why::Io)
            }
            (Store::Remote(from), Store::Local) => {
                fetch(&mut **from, source, Path::new(part), info.mtime, &mut step).map_err(Why::Io)?;
                if self.cut {
                    // Se va a borrar el del servidor: antes, que este no esté solo en memoria.
                    fs::File::options().write(true).open(part).and_then(|f| f.sync_all()).map_err(Why::Io)?;
                }
                Ok(())
            }
            (Store::Remote(from), Store::Remote(to)) => {
                // De servidor a servidor, pasando por el equipo.
                fs::create_dir_all(&self.temp).map_err(Why::Io)?;
                let stop = self.temp.join(format!("paso-{}", std::process::id()));
                let sent = fetch(&mut **from, source, &stop, 0, &mut step)
                    .and_then(|()| to.upload(&mut fs::File::open(&stop)?, part, &mut step));
                let _ = fs::remove_file(&stop);
                sent.map_err(Why::Io)
            }
            (Store::Local, Store::Local) => fs::copy(source, part).map(|_| ()).map_err(Why::Io),
        }
    }
}

/// Baja un archivo a `to`, con la fecha que tenía.
pub fn fetch(from: &mut dyn RemoteFs, path: &str, to: &Path, mtime: i64, step: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
    let mut file = fs::File::create(to)?;
    from.download(path, &mut file, step)?;
    if mtime > 0 {
        let _ = file.set_modified(UNIX_EPOCH + Duration::from_secs(mtime as u64));
    }
    luna_platform::close_file(file)
}

/// Borra del todo `path`. Los enlaces se quitan, no se siguen.
pub fn remove_tree(on: &mut dyn RemoteFs, path: &str, task: &Task) -> io::Result<()> {
    if task.is_cancelled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    // Nunca la raíz.
    if path.trim_matches('/').is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    match on.lstat(path)? {
        None => Err(io::ErrorKind::NotFound.into()),
        Some(e) if e.is_dir && !e.is_link => {
            for child in on.list(path)? {
                let inner = format!("{}/{}", path.trim_end_matches('/'), child.name);
                if child.is_dir && !child.is_link {
                    remove_tree(on, &inner, task)?;
                } else {
                    on.remove_file(&inner)?;
                }
            }
            on.remove_dir(path)
        }
        Some(_) => on.remove_file(path),
    }
}
