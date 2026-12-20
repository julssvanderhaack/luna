//! Comparar dos carpetas (CMP-01…07).
//!
//! Se recorren las dos a la vez en segundo plano y se clasifica cada elemento por tamaño y
//! fecha, con 2 s de tolerancia (CMP-03). Opcionalmente se compara también el contenido de
//! los archivos del mismo tamaño (nunca de los que están solo en la nube, WIN32-11).
//! Los nombres se emparejan sin distinguir mayúsculas, como el sistema de archivos de Windows.

use crate::common;
use crossbeam_channel::Receiver;
use luna_core::bg::{Cancel, Waker};
use luna_core::i18n::{tr, trf};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Tolerancia de fechas: FAT y algunas copias las redondean (CMP-03).
pub const SLACK: i64 = 2;

/// Estado de un elemento (CMP-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    OnlyA,
    OnlyB,
    NewerA,
    NewerB,
    /// Misma fecha y distinto tamaño (o distinto contenido, si se compara).
    Differs,
    /// Carpeta en un lado y archivo en el otro.
    Kinds,
    Same,
}

impl State {
    /// ¿Se puede copiar (y por tanto marcar)?
    pub fn copyable(self) -> bool {
        matches!(self, State::OnlyA | State::OnlyB | State::NewerA | State::NewerB)
    }
}

/// Un lado de un elemento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Side {
    /// Bytes; −1 en carpetas.
    pub size: i64,
    pub mtime: i64,
    pub dir: bool,
    pub online_only: bool,
}

#[derive(Debug, Clone)]
pub struct Item {
    /// Ruta relativa (con `\`).
    pub rel: PathBuf,
    /// Datos de cada lado (`None` si falta en él).
    pub a: Option<Side>,
    pub b: Option<Side>,
    pub state: State,
    /// Se comparó el contenido y es distinto aunque coinciden tamaño y fecha.
    pub content_differs: bool,
}

impl Item {
    pub fn is_dir(&self) -> bool {
        self.a.or(self.b).is_some_and(|s| s.dir)
    }
}

/// Clasifica por tamaño y fecha (CMP-03).
pub fn classify(a: Option<&Side>, b: Option<&Side>) -> State {
    match (a, b) {
        (Some(_), None) => State::OnlyA,
        (None, Some(_)) => State::OnlyB,
        (None, None) => State::Same,
        (Some(a), Some(b)) => {
            if a.dir != b.dir {
                State::Kinds
            } else if a.size == b.size && (a.mtime - b.mtime).abs() <= SLACK {
                State::Same
            } else if a.mtime > b.mtime + SLACK {
                State::NewerA
            } else if b.mtime > a.mtime + SLACK {
                State::NewerB
            } else {
                State::Differs
            }
        }
    }
}

struct Listed {
    name: String,
    side: Side,
    link: bool,
}

/// Lista una carpeta por clave sin mayúsculas.
fn list(dir: &Path, hidden: bool) -> HashMap<String, Listed> {
    let mut out = HashMap::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let Ok(meta) = e.metadata() else { continue };
        let a = common::attrs(&meta);
        if a.hidden && !hidden {
            continue;
        }
        let link = meta.file_type().is_symlink();
        // Un enlace a carpeta cuenta como carpeta, pero no se entra en él.
        let dir = if link { std::fs::metadata(e.path()).map(|m| m.is_dir()).unwrap_or(false) } else { meta.is_dir() };
        let name = e.file_name().to_string_lossy().into_owned();
        let side = Side { size: if dir { -1 } else { meta.len() as i64 }, mtime: common::mtime_secs(&meta), dir, online_only: a.online_only };
        out.insert(name.to_lowercase(), Listed { name, side, link });
    }
    out
}

fn walk(a: &Path, b: &Path, rel: &Path, hidden: bool, cancel: &Cancel, out: &mut Vec<Item>, progress: &mut dyn FnMut(usize)) {
    if cancel.is_cancelled() {
        return;
    }
    let la = list(&a.join(rel), hidden);
    let lb = list(&b.join(rel), hidden);
    let spanish = luna_core::i18n::is_spanish();
    let mut names: Vec<(luna_core::collate::SortKey, &String, &str)> = Vec::with_capacity(la.len() + lb.len());
    for (k, l) in &la {
        names.push((luna_core::collate::sort_key(&l.name, spanish), k, &l.name));
    }
    for (k, l) in &lb {
        if !la.contains_key(k) {
            names.push((luna_core::collate::sort_key(&l.name, spanish), k, &l.name));
        }
    }
    names.sort_by(|x, y| x.0.cmp(&y.0).then_with(|| x.2.cmp(y.2)));
    for (_, key, name) in names {
        let (ea, eb) = (la.get(key), lb.get(key));
        let r = rel.join(name);
        // Carpeta en los dos lados (ninguna enlace): se entra y no genera elemento (CMP-02).
        if let (Some(x), Some(y)) = (ea, eb) {
            if x.side.dir && y.side.dir && !x.link && !y.link {
                walk(a, b, &r, hidden, cancel, out, progress);
                continue;
            }
        }
        let (sa, sb) = (ea.map(|l| l.side), eb.map(|l| l.side));
        out.push(Item { rel: r, a: sa, b: sb, state: classify(sa.as_ref(), sb.as_ref()), content_differs: false });
        if out.len().is_multiple_of(1000) {
            progress(out.len());
        }
    }
}

/// ¿Tienen el mismo contenido? `None` si no se pudo leer o se canceló.
fn same_content(x: &Path, y: &Path, cancel: &Cancel) -> Option<bool> {
    let mut fx = std::fs::File::open(x).ok()?;
    let mut fy = std::fs::File::open(y).ok()?;
    if fx.metadata().ok()?.len() != fy.metadata().ok()?.len() {
        return Some(false);
    }
    let mut bx = vec![0u8; 1 << 20];
    let mut by = vec![0u8; 1 << 20];
    loop {
        if cancel.is_cancelled() {
            return None;
        }
        let n = read_full(&mut fx, &mut bx)?;
        let m = read_full(&mut fy, &mut by)?;
        if n != m || bx[..n] != by[..m] {
            return Some(false);
        }
        if n == 0 {
            return Some(true);
        }
    }
}

fn read_full(f: &mut std::fs::File, buf: &mut [u8]) -> Option<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    Some(n)
}

/// Compara `a` con `b`. Con `content`, los archivos del mismo tamaño se comparan también por
/// contenido: si es igual quedan «Iguales» aunque cambie la fecha; si no lo es y la fecha
/// coincide, «Distintos». `None` si se canceló.
pub fn compare(a: &Path, b: &Path, hidden: bool, content: bool, cancel: &Cancel, progress: &mut dyn FnMut(usize)) -> Option<Vec<Item>> {
    let mut out = Vec::new();
    walk(a, b, Path::new(""), hidden, cancel, &mut out, progress);
    if content {
        for it in &mut out {
            if cancel.is_cancelled() {
                break;
            }
            let (Some(x), Some(y)) = (it.a, it.b) else { continue };
            if x.dir || y.dir || x.size != y.size || x.online_only || y.online_only {
                continue;
            }
            match same_content(&a.join(&it.rel), &b.join(&it.rel), cancel) {
                Some(true) => it.state = State::Same,
                Some(false) if it.state == State::Same => {
                    it.state = State::Differs;
                    it.content_differs = true;
                }
                _ => {}
            }
        }
    }
    if cancel.is_cancelled() {
        None
    } else {
        Some(out)
    }
}

/// Cuántos hay de cada estado.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub only_a: usize,
    pub only_b: usize,
    pub newer_a: usize,
    pub newer_b: usize,
    pub differ: usize,
    pub same: usize,
}

pub fn counts(items: &[Item]) -> Counts {
    let mut c = Counts::default();
    for it in items {
        match it.state {
            State::OnlyA => c.only_a += 1,
            State::OnlyB => c.only_b += 1,
            State::NewerA => c.newer_a += 1,
            State::NewerB => c.newer_b += 1,
            State::Differs | State::Kinds => c.differ += 1,
            State::Same => c.same += 1,
        }
    }
    c
}

/// Las copias que hay que hacer (CMP-07), cada una con su destino completo: de A a B (`to_b`),
/// lo marcado que solo está en A o es más nuevo en A; si no, al revés.
pub fn copies(a: &Path, b: &Path, items: &[Item], checked: &[bool], to_b: bool) -> Vec<(PathBuf, PathBuf)> {
    let (src, dst) = if to_b { (a, b) } else { (b, a) };
    let wanted = |s: State| if to_b { matches!(s, State::OnlyA | State::NewerA) } else { matches!(s, State::OnlyB | State::NewerB) };
    items.iter().zip(checked).filter(|(it, on)| **on && wanted(it.state)).map(|(it, _)| (src.join(&it.rel), dst.join(&it.rel))).collect()
}

// ------------------------------------------------------------------ estado de la ventana

enum Msg {
    Progress(usize),
    Done(Vec<Item>),
}

pub struct Compare {
    pub a: PathBuf,
    pub b: PathBuf,
    pub name_a: String,
    pub name_b: String,
    pub hidden: bool,
    pub show_same: bool,
    pub content: bool,
    cancel: Option<Cancel>,
    rx: Option<Receiver<Msg>>,
    pub status: String,
    items: Vec<Item>,
    checked: Vec<bool>,
    /// Los de `items` que se ven.
    visible: Vec<usize>,
    waker: Waker,
}

impl Compare {
    pub fn new(a: PathBuf, b: PathBuf, hidden: bool, waker: Waker) -> Compare {
        let name_a = common::folder_name(&a);
        let mut name_b = common::folder_name(&b);
        // CMP-01: si se llaman igual, B con su ruta completa.
        if name_b.to_lowercase() == name_a.to_lowercase() {
            name_b = b.display().to_string();
        }
        let mut c = Compare { a, b, name_a, name_b, hidden, show_same: false, content: false, cancel: None, rx: None, status: String::new(), items: Vec::new(), checked: Vec::new(), visible: Vec::new(), waker };
        c.start();
        c
    }

    pub fn title(&self) -> String {
        trf("Comparar «%1» con «%2»", &[&self.name_a, &self.name_b])
    }

    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }

    /// Compara (o vuelve a comparar) en segundo plano; lo anterior se cancela.
    pub fn start(&mut self) {
        self.stop();
        self.items.clear();
        self.checked.clear();
        self.visible.clear();
        self.status = tr("Comparando…");
        let cancel = Cancel::default();
        let (tx, rx) = crossbeam_channel::unbounded();
        let (a, b, hidden, content) = (self.a.clone(), self.b.clone(), self.hidden, self.content);
        let (c, waker) = (cancel.clone(), self.waker.clone());
        std::thread::spawn(move || {
            luna_platform::lower_thread_priority();
            let mut progress = |n: usize| {
                let _ = tx.send(Msg::Progress(n));
                waker();
            };
            if let Some(items) = compare(&a, &b, hidden, content, &c, &mut progress) {
                let _ = tx.send(Msg::Done(items));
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

    /// Recoge lo comparado.
    pub fn receive(&mut self) {
        let Some(rx) = &self.rx else { return };
        let mut done = None;
        while let Ok(m) = rx.try_recv() {
            match m {
                Msg::Progress(n) => self.status = trf("Comparando… %1 elementos", &[&n.to_string()]),
                Msg::Done(items) => done = Some(items),
            }
        }
        if let Some(items) = done {
            self.rx = None;
            self.cancel = None;
            self.checked = items.iter().map(|it| it.state.copyable()).collect();
            self.items = items;
            self.status = self.summary();
            self.filter();
        }
    }

    /// Elige lo que se ve, según `show_same`.
    pub fn filter(&mut self) {
        self.visible = (0..self.items.len()).filter(|&i| self.show_same || self.items[i].state != State::Same).collect();
    }

    /// Texto de estado (CMP-05).
    fn summary(&self) -> String {
        let c = counts(&self.items);
        if c.only_a + c.only_b + c.newer_a + c.newer_b + c.differ == 0 {
            return if self.items.is_empty() {
                tr("Las dos carpetas están vacías.")
            } else {
                trf("Las dos carpetas tienen lo mismo (%1 archivos).", &[&c.same.to_string()])
            };
        }
        let (a, b) = (&self.name_a, &self.name_b);
        trf(
            "Faltan en «%1»: %2 · faltan en «%3»: %4 · más nuevos en «%5»: %6 · en «%7»: %8 · distintos: %9",
            &[b, &c.only_a.to_string(), a, &c.only_b.to_string(), a, &c.newer_a.to_string(), b, &c.newer_b.to_string(), &c.differ.to_string()],
        )
    }

    /// Las filas que se ven.
    pub fn rows(&self) -> usize {
        self.visible.len()
    }

    /// Lo que hay en una fila y si está marcado.
    pub fn row(&self, i: usize) -> (&Item, bool) {
        let at = self.visible[i];
        (&self.items[at], self.checked[at])
    }

    pub fn toggle(&mut self, i: usize) {
        let at = self.visible[i];
        self.checked[at] = !self.checked[at] && self.items[at].state.copyable();
    }

    /// Dónde está lo de una fila: en A, o en B si solo está ahí.
    pub fn path(&self, i: usize) -> PathBuf {
        let it = &self.items[self.visible[i]];
        if it.a.is_some() { self.a.join(&it.rel) } else { self.b.join(&it.rel) }
    }

    /// Las copias de lo marcado hacia B (`to_b`) o hacia A.
    pub fn copies(&self, to_b: bool) -> Vec<(PathBuf, PathBuf)> {
        copies(&self.a, &self.b, &self.items, &self.checked, to_b)
    }
}

impl Drop for Compare {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(p: &Path, data: &str, secs: u64) {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(p, data).unwrap();
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)).unwrap();
    }

    fn side(size: i64, mtime: i64) -> Side {
        Side { size, mtime, dir: false, online_only: false }
    }

    #[test]
    fn cmp_03_clasificar() {
        assert_eq!(classify(Some(&side(1, 100)), None), State::OnlyA);
        assert_eq!(classify(None, Some(&side(1, 100))), State::OnlyB);
        assert_eq!(classify(Some(&side(5, 100)), Some(&side(5, 102))), State::Same);
        assert_eq!(classify(Some(&side(5, 103)), Some(&side(5, 100))), State::NewerA);
        assert_eq!(classify(Some(&side(5, 100)), Some(&side(9, 103))), State::NewerB);
        assert_eq!(classify(Some(&side(5, 100)), Some(&side(9, 101))), State::Differs);
        let dir = Side { size: -1, mtime: 100, dir: true, online_only: false };
        assert_eq!(classify(Some(&dir), Some(&side(5, 100))), State::Kinds);
    }

    #[test]
    #[cfg(windows)]
    fn cmp_02_recorrido_y_copias() {
        luna_core::i18n::init("es");
        let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (a, b) = (da.path(), db.path());
        w(&a.join("igual.txt"), "x", 1000);
        w(&b.join("igual.txt"), "x", 1001);
        w(&a.join("sub/nuevo_a.txt"), "aa", 2000);
        w(&b.join("sub/nuevo_a.txt"), "a", 1000);
        w(&b.join("Mayus.txt"), "m", 1000);
        w(&a.join("mayus.txt"), "m", 1000);
        w(&a.join("solo_a/dentro/x.txt"), "1", 1000);
        w(&b.join("solo_b.txt"), "1", 1000);
        w(&a.join("misma_fecha.txt"), "1", 1000);
        w(&b.join("misma_fecha.txt"), "22", 1000);
        std::fs::create_dir(a.join("tipo")).unwrap();
        w(&b.join("tipo"), "1", 1000);
        let items = compare(a, b, false, false, &Cancel::default(), &mut |_| {}).unwrap();
        let get = |r: &str| items.iter().find(|i| i.rel == Path::new(r)).unwrap_or_else(|| panic!("{r}: {items:?}"));
        assert_eq!(get("igual.txt").state, State::Same);
        assert_eq!(get("mayus.txt").state, State::Same);
        assert_eq!(get("misma_fecha.txt").state, State::Differs);
        assert_eq!(get("solo_a").state, State::OnlyA);
        assert_eq!(get("solo_b.txt").state, State::OnlyB);
        assert_eq!(get("tipo").state, State::Kinds);
        assert_eq!(get(r"sub\nuevo_a.txt").state, State::NewerA);
        // La carpeta que está en un solo lado es un único elemento, sin su contenido.
        assert!(!items.iter().any(|i| i.rel.starts_with("solo_a") && i.rel != Path::new("solo_a")));
        // Y las comunes no generan elemento.
        assert!(!items.iter().any(|i| i.rel == Path::new("sub")));
        let c = counts(&items);
        assert_eq!((c.only_a, c.only_b, c.newer_a, c.newer_b, c.differ, c.same), (1, 1, 1, 0, 2, 2));

        // Las copias a B y a A, cada una a su sitio.
        let checked: Vec<bool> = items.iter().map(|i| i.state.copyable()).collect();
        let go = |rel: &str, from: &Path, to: &Path| (from.join(rel), to.join(rel));
        assert_eq!(copies(a, b, &items, &checked, true), [go("solo_a", a, b), go(r"sub\nuevo_a.txt", a, b)]);
        assert_eq!(copies(a, b, &items, &checked, false), [go("solo_b.txt", b, a)]);
        // Sin marcar no se copia.
        assert!(copies(a, b, &items, &vec![false; items.len()], true).is_empty());
    }

    #[test]
    fn cmp_contenido() {
        let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (a, b) = (da.path(), db.path());
        // Misma fecha y tamaño, distinto contenido.
        w(&a.join("x.txt"), "abc", 1000);
        w(&b.join("x.txt"), "abd", 1000);
        // Distinta fecha y mismo contenido.
        w(&a.join("y.txt"), "abc", 1000);
        w(&b.join("y.txt"), "abc", 5000);
        let items = compare(a, b, false, false, &Cancel::default(), &mut |_| {}).unwrap();
        assert_eq!(items.iter().map(|i| i.state).collect::<Vec<_>>(), vec![State::Same, State::NewerB]);
        let items = compare(a, b, false, true, &Cancel::default(), &mut |_| {}).unwrap();
        assert_eq!(items.iter().map(|i| i.state).collect::<Vec<_>>(), vec![State::Differs, State::Same]);
        assert!(items[0].content_differs);
    }

    #[test]
    #[cfg(windows)]
    fn cmp_08_lo_que_se_ve_y_se_copia() {
        luna_core::i18n::init("es");
        let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        w(&da.path().join("p/q/r.txt"), "1", 1000);
        std::fs::create_dir(db.path().join("p")).unwrap();
        for d in [&da, &db] {
            w(&d.path().join("igual.txt"), "1", 1000);
        }
        let mut c = Compare::new(da.path().into(), db.path().into(), false, std::sync::Arc::new(|| {}));
        let wait = |c: &mut Compare| {
            for _ in 0..2000 {
                c.receive();
                if !c.busy() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("no termina");
        };
        wait(&mut c);
        assert_eq!((c.rows(), c.row(0).0.rel.as_path(), c.row(0).1), (1, Path::new(r"p\q"), true));
        assert_eq!(c.path(0), da.path().join(r"p\q"));
        assert_eq!(c.copies(true), [(da.path().join(r"p\q"), db.path().join(r"p\q"))]);
        c.toggle(0);
        assert!(c.copies(true).is_empty() && c.copies(false).is_empty());
        // Los iguales se ven si se pide, y no se marcan.
        c.show_same = true;
        c.filter();
        assert_eq!(c.rows(), 2);
        let same = (0..2).find(|i| c.row(*i).0.state == State::Same).unwrap();
        c.toggle(same);
        assert!(!c.row(same).1);
        // Copiado, ya tienen lo mismo.
        c.toggle(1 - same);
        let (src, dst): (Vec<PathBuf>, Vec<PathBuf>) = c.copies(true).into_iter().unzip();
        let res = luna_core::ops::run_blocking(luna_core::ops::JobSpec::new(luna_core::ops::JobKind::CopyExact(dst), src), luna_core::ops::Answer::Cancel);
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        c.start();
        wait(&mut c);
        assert!(c.status.starts_with("Las dos carpetas tienen lo mismo"), "{}", c.status);
    }
}
