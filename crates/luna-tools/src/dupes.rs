//! Buscar duplicados (DUP-01…08).
//!
//! Búsqueda en segundo plano: tamaño → hash de los primeros 64 KiB → hash completo de los
//! que sigan coincidiendo (DUP-02). Nunca se lee un archivo que está solo en la nube
//! (WIN32-11) ni se siguen enlaces simbólicos o uniones. Un archivo que no se lee entero no
//! es duplicado de nada (FALLO-05), y los enlaces duros a un mismo archivo cuentan una vez.

use crate::common;
use crossbeam_channel::Receiver;
use luna_core::bg::{Cancel, Waker};
use luna_core::i18n::{tr, trf};
use luna_core::places::{is_inside, path_key};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Lo que se lee de cada archivo de una vez (DUP-02).
const HEAD: u64 = 64 * 1024;

/// Un archivo candidato.
#[derive(Debug, Clone)]
pub struct DupFile {
    pub path: PathBuf,
    pub mtime: i64,
}

/// Archivos iguales: más antiguo primero (DUP-03).
#[derive(Debug, Clone)]
pub struct Group {
    pub size: u64,
    pub files: Vec<DupFile>,
}

impl Group {
    /// Lo que se liberaría quitando las copias.
    pub fn waste(&self) -> u64 {
        self.size * (self.files.len().saturating_sub(1)) as u64
    }
}

/// Opciones de búsqueda (DUP-04).
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub hidden: bool,
    /// Tamaño mínimo en bytes (nunca menos de 1).
    pub min_size: u64,
}

/// Avance de la búsqueda.
#[derive(Debug, Clone)]
pub enum Progress {
    /// Archivos vistos al recorrer.
    Seen(usize),
    /// Comparando contenido: hechos de un total.
    Reading(usize, usize),
}

/// Quita las raíces que cuelgan de otra (no se recorre nada dos veces).
fn distinct_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for r in roots {
        if roots.iter().any(|o| !luna_core::places::same_path(o, r) && is_inside(r, o)) {
            continue;
        }
        if !out.iter().any(|o| luna_core::places::same_path(o, r)) {
            out.push(r.clone());
        }
    }
    out
}

/// Recorre las carpetas (DUP-01): archivos normales, sin enlaces, sin los ocultos ni lo que
/// cuelga de carpetas ocultas (salvo con `hidden`), sin los que están solo en la nube.
fn walk(roots: &[PathBuf], opts: &Options, cancel: &Cancel, progress: &mut dyn FnMut(Progress)) -> Vec<(u64, DupFile)> {
    let min = opts.min_size.max(1);
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = distinct_roots(roots).into_iter().rev().collect();
    let mut seen = 0usize;
    while let Some(dir) = stack.pop() {
        if cancel.is_cancelled() {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut subdirs = Vec::new();
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            // Enlaces simbólicos y uniones: nunca.
            if ft.is_symlink() {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            let a = common::attrs(&meta);
            if a.hidden && !opts.hidden {
                continue;
            }
            if ft.is_dir() {
                subdirs.push(e.path());
                continue;
            }
            if !ft.is_file() || a.online_only {
                continue;
            }
            let len = meta.len();
            if len < min {
                continue;
            }
            out.push((len, DupFile { path: e.path(), mtime: common::mtime_secs(&meta) }));
            seen += 1;
            if seen.is_multiple_of(500) {
                progress(Progress::Seen(seen));
            }
        }
        // Orden estable de recorrido: subcarpetas por nombre.
        subdirs.sort();
        stack.extend(subdirs.into_iter().rev());
    }
    progress(Progress::Seen(seen));
    out
}

/// Busca los archivos repetidos. `None` si se canceló (DUP-08: sus resultados no valen).
pub fn find(roots: &[PathBuf], opts: &Options, cancel: &Cancel, progress: &mut dyn FnMut(Progress)) -> Option<Vec<Group>> {
    let files = walk(roots, opts, cancel, progress);
    if cancel.is_cancelled() {
        return None;
    }
    let mut by_size: HashMap<u64, Vec<DupFile>> = HashMap::new();
    for (size, f) in files {
        by_size.entry(size).or_default().push(f);
    }
    let mut sizes: Vec<(u64, Vec<DupFile>)> = by_size.into_iter().filter(|(_, v)| v.len() > 1).collect();
    sizes.sort_by_key(|(s, _)| *s);
    let total: usize = sizes.iter().map(|(_, v)| v.len()).sum();
    let mut done = 0usize;
    let mut last_report = std::time::Instant::now();
    let mut out = Vec::new();
    for (size, list) in sizes {
        // Enlaces duros: son un solo archivo; quitar uno no libera nada.
        let mut ids = HashSet::new();
        let mut by_head: HashMap<u128, Vec<DupFile>> = HashMap::new();
        for f in list {
            done += 1;
            if last_report.elapsed().as_millis() > 100 {
                progress(Progress::Reading(done, total));
                last_report = std::time::Instant::now();
            }
            if let Some(id) = luna_platform::file_id(&f.path, false) {
                if !ids.insert(id) {
                    continue;
                }
            }
            if let Some(h) = common::hash_file(&f.path, Some(HEAD), cancel) {
                by_head.entry(h).or_default().push(f);
            }
            if cancel.is_cancelled() {
                return None;
            }
        }
        for same in by_head.into_values().filter(|v| v.len() > 1) {
            let groups: Vec<Vec<DupFile>> = if size <= HEAD {
                vec![same] // la cabeza ya era el archivo entero
            } else {
                let mut by_all: HashMap<u128, Vec<DupFile>> = HashMap::new();
                for f in same {
                    if let Some(h) = common::hash_file(&f.path, None, cancel) {
                        by_all.entry(h).or_default().push(f);
                    }
                    if cancel.is_cancelled() {
                        return None;
                    }
                }
                by_all.into_values().collect()
            };
            for mut files in groups.into_iter().filter(|v| v.len() > 1) {
                files.sort_by(|a, b| a.mtime.cmp(&b.mtime).then_with(|| a.path.cmp(&b.path)));
                out.push(Group { size, files });
            }
        }
    }
    if cancel.is_cancelled() {
        return None;
    }
    // Lo que más espacio libera primero; a igualdad, por la ruta del más antiguo.
    out.sort_by(|a, b| b.waste().cmp(&a.waste()).then_with(|| a.files[0].path.cmp(&b.files[0].path)));
    Some(out)
}

// ------------------------------------------------------------------ estado de la ventana

enum Msg {
    Progress(Progress),
    Done(Vec<Group>),
}

pub struct FileRow {
    pub path: PathBuf,
    /// La ruta desde la carpeta en la que se busca.
    pub rel: String,
    pub mtime: i64,
    pub checked: bool,
}

pub struct GroupRow {
    pub size: u64,
    pub files: Vec<FileRow>,
}

/// Lo marcado (DUP-06).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Marked {
    pub files: usize,
    pub bytes: u64,
    /// Hay un grupo con todas sus copias marcadas: se perdería el archivo.
    pub whole_group: bool,
}

pub struct Search {
    pub roots: Vec<PathBuf>,
    pub hidden: bool,
    pub min_kb: u32,
    cancel: Option<Cancel>,
    rx: Option<Receiver<Msg>>,
    pub status: String,
    pub groups: Vec<GroupRow>,
    /// Las filas: (grupo, archivo, o `None` en la cabecera).
    pub rows: Vec<(usize, Option<usize>)>,
    waker: Waker,
}

impl Search {
    pub fn new(roots: Vec<PathBuf>, hidden: bool, waker: Waker) -> Search {
        let mut s = Search { roots, hidden, min_kb: 1, cancel: None, rx: None, status: String::new(), groups: Vec::new(), rows: Vec::new(), waker };
        s.start();
        s
    }

    pub fn searching(&self) -> bool {
        self.rx.is_some()
    }

    /// «Duplicados en «X»».
    pub fn title(&self) -> String {
        let names: Vec<String> = self.roots.iter().map(|r| common::folder_name(r)).collect();
        trf("Duplicados en «%1»", &[&names.join("», «")])
    }

    /// Empieza (o vuelve a empezar) la búsqueda; la anterior se cancela (DUP-08).
    pub fn start(&mut self) {
        self.stop();
        self.groups.clear();
        self.rows.clear();
        self.status = tr("Buscando…");
        let cancel = Cancel::default();
        let (tx, rx) = crossbeam_channel::unbounded();
        let opts = Options { hidden: self.hidden, min_size: self.min_kb as u64 * 1024 };
        let (roots, c, waker) = (self.roots.clone(), cancel.clone(), self.waker.clone());
        std::thread::spawn(move || {
            luna_platform::lower_thread_priority();
            let mut progress = |p: Progress| {
                let _ = tx.send(Msg::Progress(p));
                waker();
            };
            if let Some(groups) = find(&roots, &opts, &c, &mut progress) {
                let _ = tx.send(Msg::Done(groups));
                waker();
            }
        });
        self.cancel = Some(cancel);
        self.rx = Some(rx);
    }

    pub fn stop(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.cancel();
        }
        self.rx = None;
    }

    /// Recoge lo encontrado.
    pub fn receive(&mut self) {
        let Some(rx) = &self.rx else { return };
        let mut done = None;
        while let Ok(m) = rx.try_recv() {
            match m {
                Msg::Progress(Progress::Seen(n)) => self.status = trf("Buscando… %1 archivos vistos", &[&n.to_string()]),
                Msg::Progress(Progress::Reading(d, t)) => self.status = trf("Comparando el contenido… %1 de %2", &[&d.to_string(), &t.to_string()]),
                Msg::Done(groups) => done = Some(groups),
            }
        }
        if let Some(groups) = done {
            self.rx = None;
            self.cancel = None;
            self.fill(groups);
        }
    }

    fn fill(&mut self, groups: Vec<Group>) {
        let waste: u64 = groups.iter().map(Group::waste).sum();
        self.status = if groups.is_empty() {
            tr("No hay archivos repetidos.")
        } else {
            trf("%1 grupos de archivos iguales; quitando las copias se liberarían %2.", &[&groups.len().to_string(), &common::size_text(waste)])
        };
        let roots = distinct_roots(&self.roots);
        let multi = roots.len() > 1;
        self.groups = groups
            .into_iter()
            .map(|g| GroupRow {
                size: g.size,
                files: g.files.into_iter().map(|f| FileRow { rel: relative(&f.path, &roots, multi), mtime: f.mtime, path: f.path, checked: false }).collect(),
            })
            .collect();
        self.mark_all_but_oldest();
        self.rebuild_rows();
    }

    fn rebuild_rows(&mut self) {
        self.rows.clear();
        for (gi, g) in self.groups.iter().enumerate() {
            self.rows.push((gi, None));
            self.rows.extend((0..g.files.len()).map(|fi| (gi, Some(fi))));
        }
    }

    /// Quita de la lista lo que ya no está (lo movido a la papelera, o borrado por otro lado).
    pub fn removed(&mut self, paths: &[PathBuf]) {
        let gone: HashSet<String> = paths.iter().map(|p| path_key(p)).collect();
        let mut n = 0;
        for g in &mut self.groups {
            let before = g.files.len();
            g.files.retain(|f| !gone.contains(&path_key(&f.path)));
            n += before - g.files.len();
        }
        if n == 0 {
            return;
        }
        self.groups.retain(|g| g.files.len() > 1);
        self.rebuild_rows();
        self.status = trf("%1 archivo(s) movidos a la papelera", &[&n.to_string()]);
    }

    /// Todas las copias menos la más antigua de cada grupo (DUP-05).
    pub fn mark_all_but_oldest(&mut self) {
        for g in &mut self.groups {
            for (i, f) in g.files.iter_mut().enumerate() {
                f.checked = i > 0;
            }
        }
    }

    pub fn mark_none(&mut self) {
        self.groups.iter_mut().flat_map(|g| &mut g.files).for_each(|f| f.checked = false);
    }

    pub fn marked(&self) -> Vec<PathBuf> {
        self.groups.iter().flat_map(|g| &g.files).filter(|f| f.checked).map(|f| f.path.clone()).collect()
    }

    pub fn totals(&self) -> Marked {
        let mut m = Marked::default();
        for g in &self.groups {
            let k = g.files.iter().filter(|f| f.checked).count();
            m.files += k;
            m.bytes += k as u64 * g.size;
            m.whole_group |= k > 0 && k == g.files.len();
        }
        m
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.stop();
    }
}

/// «3 copias · 2 MB cada una».
pub fn group_title(g: &GroupRow) -> String {
    trf("%1 copias · %2 cada una", &[&g.files.len().to_string(), &common::size_text(g.size)])
}

/// Ruta relativa a su raíz; con varias raíces, empieza por el nombre de la raíz.
fn relative(p: &Path, roots: &[PathBuf], multi: bool) -> String {
    for r in roots {
        if let Ok(rel) = p.strip_prefix(r) {
            return if multi { Path::new(&common::folder_name(r)).join(rel).display().to_string() } else { rel.display().to_string() };
        }
    }
    p.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(p: &Path, data: &[u8]) {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(p, data).unwrap();
    }

    fn set_mtime(p: &Path, secs: u64) {
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)).unwrap();
    }

    fn run(root: &Path, opts: Options) -> Vec<Group> {
        find(&[root.to_path_buf()], &opts, &Cancel::default(), &mut |_| {}).unwrap()
    }

    #[test]
    fn dup_02_03_agrupar() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        // Grupo pequeño: tres copias de 5 bytes.
        for (n, t) in [("a.txt", 300), ("sub/b.txt", 100), ("sub/deep/c.txt", 200)] {
            w(&r.join(n), b"hola!");
            set_mtime(&r.join(n), t);
        }
        // Mismo tamaño, distinto contenido.
        w(&r.join("x.txt"), b"adios");
        // Grandes: misma cabeza (64 KiB) y distinto final → no son iguales.
        let mut big = vec![7u8; 200 * 1024];
        w(&r.join("big1.bin"), &big);
        w(&r.join("big2.bin"), &big);
        big[150 * 1024] = 8;
        w(&r.join("big3.bin"), &big);
        // Vacíos: nunca.
        w(&r.join("e1"), b"");
        w(&r.join("e2"), b"");
        let groups = run(r, Options { hidden: false, min_size: 0 });
        assert_eq!(groups.len(), 2, "{groups:?}");
        // Primero el que más libera: 200 KiB.
        assert_eq!(groups[0].size, 200 * 1024);
        let names: Vec<_> = groups[0].files.iter().map(|f| f.path.file_name().unwrap().to_owned()).collect();
        assert_eq!(names, vec!["big1.bin", "big2.bin"]);
        // Dentro del grupo, el más antiguo primero.
        let names: Vec<_> = groups[1].files.iter().map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec!["b.txt", "c.txt", "a.txt"]);
        assert_eq!(groups[1].waste(), 10);
        // Mínimo: con 1 KiB solo quedan los grandes.
        let groups = run(r, Options { hidden: false, min_size: 1024 });
        assert_eq!(groups.len(), 1);
    }

    #[test]
    #[cfg(windows)]
    fn dup_01_ocultos_y_enlaces_duros() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        w(&r.join("a.txt"), b"dato");
        w(&r.join("oculta/b.txt"), b"dato");
        luna_platform::set_attrs(&r.join("oculta"), false, true).unwrap();
        assert!(run(r, Options { hidden: false, min_size: 1 }).is_empty());
        assert_eq!(run(r, Options { hidden: true, min_size: 1 }).len(), 1);
        // Un enlace duro es el mismo archivo: no es un duplicado.
        let d2 = tempfile::tempdir().unwrap();
        w(&d2.path().join("x.txt"), b"igual");
        std::fs::hard_link(d2.path().join("x.txt"), d2.path().join("y.txt")).unwrap();
        assert!(run(d2.path(), Options { hidden: false, min_size: 1 }).is_empty());
    }

    #[test]
    fn dup_08_cancelar() {
        let d = tempfile::tempdir().unwrap();
        w(&d.path().join("a"), b"1");
        w(&d.path().join("b"), b"1");
        let c = Cancel::default();
        c.cancel();
        assert!(find(&[d.path().to_path_buf()], &Options { hidden: false, min_size: 1 }, &c, &mut |_| {}).is_none());
    }

    #[test]
    fn dup_05_07_ventana() {
        luna_core::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        for n in ["a", "b", "c"] {
            w(&d.path().join(n), b"xyz");
        }
        let mut win = Search::new(vec![d.path().to_path_buf(), d.path().join("a")], false, std::sync::Arc::new(|| {}));
        let groups = run(d.path(), Options { hidden: false, min_size: 1 });
        win.fill(groups);
        assert_eq!(win.rows.len(), 4);
        // Todas marcadas menos la más antigua.
        assert_eq!(win.marked().len(), 2);
        let first = win.groups[0].files[0].path.clone();
        assert!(!win.marked().contains(&first));
        let gone = win.marked();
        win.removed(&gone[..1]);
        assert_eq!(win.rows.len(), 3);
        win.removed(&gone[1..]);
        // Grupo con una sola copia: fuera.
        assert!(win.groups.is_empty() && win.rows.is_empty());
        assert_eq!(relative(&d.path().join("a"), &[d.path().to_path_buf()], false), "a");
    }
}
