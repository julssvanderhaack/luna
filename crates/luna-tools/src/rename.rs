//! Renombrar en lote (REN-01…10): las reglas, los problemas de cada nombre nuevo y lo que
//! enseña la ventana, que se calcula a la vez que se escribe.

use crate::common;
use crossbeam_channel::Receiver;
use luna_core::bg::Waker;
use luna_core::i18n::{tr, trf};
use luna_core::places::path_key;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

// ------------------------------------------------------------------ reglas

/// Qué se cambia (REN-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Replace,
    Template,
    Add,
    Case,
}

/// Mayúsculas y minúsculas (REN-06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaseMode {
    #[default]
    Lower,
    Upper,
    Title,
    Sentence,
}

/// Orden de numeración y de la vista previa (REN-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    #[default]
    Name,
    Date,
}

/// Regla completa del diálogo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub mode: Mode,
    pub find: String,
    pub replace: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub pattern: String,
    pub start: u32,
    /// 0 = «Los necesarios».
    pub digits: u32,
    pub order: Order,
    pub prefix: String,
    pub suffix: String,
    pub case_mode: CaseMode,
    pub keep_ext: bool,
}

impl Default for Rule {
    fn default() -> Rule {
        Rule {
            mode: Mode::Replace,
            find: String::new(),
            replace: String::new(),
            regex: false,
            case_sensitive: false,
            pattern: tr("Foto {n}"),
            start: 1,
            digits: 0,
            order: Order::Name,
            prefix: String::new(),
            suffix: String::new(),
            case_mode: CaseMode::Lower,
            keep_ext: true,
        }
    }
}

/// Separa la extensión (REN-02): dobles `.tar.gz`… enteras, si no desde el último punto;
/// sin punto o solo con punto inicial, sin extensión.
pub fn split_ext(name: &str) -> (&str, &str) {
    luna_core::names::stem_and_ext(name)
}

/// Cambia mayúsculas y minúsculas (REN-06).
pub fn change_case(s: &str, mode: CaseMode) -> String {
    match mode {
        CaseMode::Lower => s.to_lowercase(),
        CaseMode::Upper => s.to_uppercase(),
        CaseMode::Title => {
            let mut out = String::with_capacity(s.len());
            let mut start = true;
            for c in s.chars() {
                if start && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                } else {
                    out.extend(c.to_lowercase());
                }
                start = !c.is_alphanumeric() && c != '\'';
            }
            out
        }
        CaseMode::Sentence => {
            let mut out = String::with_capacity(s.len());
            let mut done = false;
            for c in s.chars() {
                if !done && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                    done = true;
                } else {
                    out.extend(c.to_lowercase());
                }
            }
            out
        }
    }
}

/// Pasa el reemplazo al estilo de Qt (`\1`, `\0`) al de `regex` (`${1}`); `$` es literal.
fn regex_replacement(rep: &str) -> String {
    let mut out = String::with_capacity(rep.len() + 8);
    let mut chars = rep.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.peek() {
                Some(d) if d.is_ascii_digit() => {
                    out.push_str(&format!("${{{d}}}"));
                    chars.next();
                }
                Some('\\') => {
                    out.push('\\');
                    chars.next();
                }
                _ => out.push('\\'),
            },
            '$' => out.push_str("$$"),
            c => out.push(c),
        }
    }
    out
}

/// Búsqueda ya preparada.
enum Finder {
    None,
    Plain(String),
    Re(regex::Regex, String),
}

fn finder(rule: &Rule) -> Result<Finder, String> {
    if rule.mode != Mode::Replace || rule.find.is_empty() {
        return Ok(Finder::None);
    }
    if rule.regex {
        let re = regex::RegexBuilder::new(&rule.find)
            .case_insensitive(!rule.case_sensitive)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Finder::Re(re, regex_replacement(&rule.replace)))
    } else if rule.case_sensitive {
        Ok(Finder::Plain(rule.find.clone()))
    } else {
        let re = regex::RegexBuilder::new(&regex::escape(&rule.find))
            .case_insensitive(true)
            .build()
            .map_err(|e| e.to_string())?;
        // Literal: sin `$` que expandir.
        Ok(Finder::Re(re, rule.replace.replace('$', "$$")))
    }
}

/// Fecha `AAAA-MM-DD` local.
fn ymd(secs: i64) -> String {
    use chrono::TimeZone;
    if secs <= 0 {
        return String::new();
    }
    chrono::Local
        .timestamp_opt(secs, 0)
        .earliest()
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// Sustituye `{nombre}`, `{n}` y `{fecha}` en una sola pasada (lo sustituido no se vuelve a mirar).
fn fill_template(t: &str, name: &str, n: &str, date: &str) -> String {
    let mut out = String::with_capacity(t.len() + name.len());
    let mut rest = t;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let (rep, len) = if tail.starts_with("{nombre}") {
            (name, 8)
        } else if tail.starts_with("{n}") {
            (n, 3)
        } else if tail.starts_with("{fecha}") {
            (date, 7)
        } else {
            ("{", 1)
        };
        out.push_str(rep);
        rest = &tail[len..];
    }
    out.push_str(rest);
    out
}

/// Aplica la regla a los nombres (ya en el orden de numeración). `dates`: fechas de
/// modificación en segundos. Devuelve los nombres nuevos y, si la expresión regular no
/// vale, su error (y entonces los nombres quedan sin cambios, REN-03).
pub fn apply(rule: &Rule, names: &[String], dates: &[i64]) -> (Vec<String>, Option<String>) {
    let find = match finder(rule) {
        Ok(f) => f,
        Err(e) => return (names.to_vec(), Some(e)),
    };
    let start = rule.start as u64;
    let last = start + names.len().saturating_sub(1) as u64;
    let digits = if rule.digits > 0 { rule.digits as usize } else { last.max(start).to_string().len() };
    let out = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let (base, ext) = if rule.keep_ext { split_ext(name) } else { (name.as_str(), "") };
            let base = match rule.mode {
                Mode::Replace => match &find {
                    Finder::None => base.to_string(),
                    Finder::Plain(f) => base.replace(f.as_str(), &rule.replace),
                    Finder::Re(re, rep) => re.replace_all(base, rep.as_str()).into_owned(),
                },
                Mode::Template => {
                    let n = format!("{:0width$}", start + i as u64, width = digits);
                    fill_template(&rule.pattern, base, &n, &ymd(dates.get(i).copied().unwrap_or(0)))
                }
                Mode::Add => format!("{}{}{}", rule.prefix, base, rule.suffix),
                Mode::Case => change_case(base, rule.case_mode),
            };
            base + ext
        })
        .collect();
    (out, None)
}

/// Clave para comparar nombres en Windows (sin distinguir mayúsculas).
fn name_key(s: &str) -> String {
    s.to_lowercase()
}

/// Problemas de cada nombre nuevo (REN-07 y WIN32-06), en el orden de la especificación.
///
/// * `parents`: clave de la carpeta de cada elemento (`path_key`).
/// * `old`, `new`: nombres actuales y nuevos.
/// * `existing`: por carpeta, lo que ya hay en ella (claves de `name_key`).
///
/// Solo tienen problema los que cambian; un cambio solo de mayúsculas vale.
pub fn problems(parents: &[String], old: &[String], new: &[String], existing: &HashMap<String, HashSet<String>>) -> Vec<Option<String>> {
    // Nombres del lote por carpeta: si se ocupan, se liberan en la fase temporal.
    let mut batch: HashMap<&str, HashSet<String>> = HashMap::new();
    let mut count: HashMap<(&str, String), usize> = HashMap::new();
    for i in 0..old.len() {
        batch.entry(parents[i].as_str()).or_default().insert(name_key(&old[i]));
        *count.entry((parents[i].as_str(), name_key(&new[i]))).or_default() += 1;
    }
    (0..old.len())
        .map(|i| {
            let n = &new[i];
            if *n == old[i] {
                return None;
            }
            if n.trim().is_empty() {
                return Some(tr("El nombre queda vacío."));
            }
            if n.contains('/') {
                return Some(tr("El nombre no puede contener «/»."));
            }
            if n == "." || n == ".." {
                return Some(tr("Ese nombre no se puede usar."));
            }
            if let Err(e) = luna_core::names::validate(n) {
                return Some(e.message());
            }
            let key = name_key(n);
            let p = parents[i].as_str();
            if count.get(&(p, key.clone())).copied().unwrap_or(0) > 1 {
                return Some(tr("Dos elementos acabarían con el mismo nombre."));
            }
            let in_batch = batch.get(p).is_some_and(|s| s.contains(&key));
            if !in_batch && existing.get(p).is_some_and(|s| s.contains(&key)) {
                return Some(trf("Ya existe «%1».", &[n]));
            }
            None
        })
        .collect()
}

/// Lo que se lee del disco en segundo plano al abrir.
struct Info {
    /// Fecha de modificación de cada elemento (en el orden de `paths`).
    mtimes: Vec<i64>,
    /// Clave de orden natural de cada nombre.
    keys: Vec<luna_core::collate::SortKey>,
    /// Por carpeta: los nombres que ya hay.
    existing: HashMap<String, HashSet<String>>,
}

fn load_info(paths: &[PathBuf], names: &[String], parents: &[String]) -> Info {
    let spanish = luna_core::i18n::is_spanish();
    let keys = names.iter().map(|n| luna_core::collate::sort_key(n, spanish)).collect();
    // Una lectura por carpeta: nombres que hay y fechas de los del lote.
    let mut dirs: HashMap<&str, &Path> = HashMap::new();
    for (i, p) in paths.iter().enumerate() {
        if let Some(parent) = p.parent() {
            dirs.entry(parents[i].as_str()).or_insert(parent);
        }
    }
    let mut existing: HashMap<String, HashSet<String>> = HashMap::new();
    let mut dates: HashMap<(String, String), i64> = HashMap::new();
    let wanted: HashSet<(&str, String)> = (0..paths.len()).map(|i| (parents[i].as_str(), name_key(&names[i]))).collect();
    for (key, dir) in dirs {
        let mut set = HashSet::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let n = name_key(&e.file_name().to_string_lossy());
                if wanted.contains(&(key, n.clone())) {
                    if let Ok(m) = e.metadata() {
                        dates.insert((key.to_string(), n.clone()), common::mtime_secs(&m));
                    }
                }
                set.insert(n);
            }
        }
        existing.insert(key.to_string(), set);
    }
    let mtimes = (0..paths.len())
        .map(|i| dates.get(&(parents[i].clone(), name_key(&names[i]))).copied().unwrap_or(0))
        .collect();
    Info { mtimes, keys, existing }
}

/// Orden de la vista previa y de la numeración (REN-04): natural por nombre, o más antiguo primero.
fn display_order(order: Order, info: &Info, n: usize) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..n).collect();
    match order {
        Order::Name => idx.sort_by(|&a, &b| info.keys[a].cmp(&info.keys[b])),
        Order::Date => idx.sort_by_key(|&i| info.mtimes[i]),
    }
    idx
}

// ------------------------------------------------------------------ estado de la ventana

/// Lo que enseña la ventana: los nombres que hay, la regla y cómo quedan.
pub struct Batch {
    paths: Vec<PathBuf>,
    names: Vec<String>,
    parents: Vec<String>,
    rx: Option<Receiver<Info>>,
    info: Option<Info>,
    pub rule: Rule,
    /// Regla con la que se calculó la vista previa.
    computed: Option<Rule>,
    order: Vec<usize>,
    /// En el orden de `order`.
    fresh: Vec<String>,
    problems: Vec<Option<String>>,
    /// Cuántos cambian sin problemas y cuántos no pueden quedar así.
    pub changes: usize,
    pub bad: usize,
    /// Lo que le pasa a la expresión regular.
    pub regex_error: Option<String>,
}

/// Una fila de la vista previa.
pub struct Row<'a> {
    pub old: &'a str,
    pub new: &'a str,
    pub problem: Option<&'a str>,
}

impl Batch {
    /// Empieza a leer en segundo plano las fechas y lo que ya hay en las carpetas.
    pub fn new(paths: Vec<PathBuf>, waker: Waker) -> Batch {
        let names: Vec<String> = paths.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
        let parents: Vec<String> = paths.iter().map(|p| path_key(p.parent().unwrap_or(Path::new("")))).collect();
        let (tx, rx) = crossbeam_channel::bounded(1);
        {
            let (paths, names, parents) = (paths.clone(), names.clone(), parents.clone());
            std::thread::spawn(move || {
                let _ = tx.send(load_info(&paths, &names, &parents));
                waker();
            });
        }
        Batch {
            paths,
            names,
            parents,
            rx: Some(rx),
            info: None,
            rule: Rule::default(),
            computed: None,
            order: Vec::new(),
            fresh: Vec::new(),
            problems: Vec::new(),
            changes: 0,
            bad: 0,
            regex_error: None,
        }
    }

    pub fn len(&self) -> usize {
        self.paths.len()
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// ¿Ya se ve cómo quedan?
    pub fn ready(&self) -> bool {
        self.computed.is_some()
    }

    /// ¿La regla ha cambiado y aún no se ha vuelto a calcular?
    pub fn stale(&self) -> bool {
        self.ready() && self.computed.as_ref() != Some(&self.rule)
    }

    /// ¿Se puede aceptar? Algo cambia y nada queda mal.
    pub fn can(&self) -> bool {
        self.ready() && self.changes > 0 && self.bad == 0
    }

    /// Las filas de la vista previa.
    pub fn rows(&self) -> usize {
        if self.ready() { self.order.len() } else { 0 }
    }

    pub fn row(&self, i: usize) -> Row<'_> {
        Row { old: &self.names[self.order[i]], new: &self.fresh[i], problem: self.problems[i].as_deref() }
    }

    /// Recoge lo leído y, si cambió la regla, vuelve a calcular los nombres.
    pub fn update(&mut self) {
        if let Some(info) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.info = Some(info);
            self.rx = None;
        }
        let Some(info) = &self.info else { return };
        if self.computed.as_ref() == Some(&self.rule) {
            return;
        }
        if self.computed.as_ref().map(|r| r.order) != Some(self.rule.order) {
            self.order = display_order(self.rule.order, info, self.paths.len());
        }
        let names: Vec<String> = self.order.iter().map(|&i| self.names[i].clone()).collect();
        let dates: Vec<i64> = self.order.iter().map(|&i| info.mtimes[i]).collect();
        let parents: Vec<String> = self.order.iter().map(|&i| self.parents[i].clone()).collect();
        let (fresh, err) = apply(&self.rule, &names, &dates);
        self.problems = problems(&parents, &names, &fresh, &info.existing);
        self.changes = (0..names.len()).filter(|&i| fresh[i] != names[i] && self.problems[i].is_none()).count();
        self.bad = self.problems.iter().filter(|p| p.is_some()).count();
        self.fresh = fresh;
        self.regex_error = err;
        self.computed = Some(self.rule.clone());
    }

    /// Pares (ruta actual, ruta nueva) de lo que cambia, en el orden de la vista previa. Se
    /// renombran con `JobKind::Rename`, que pasa por nombres temporales (REN-09): valen los
    /// intercambios (a→b, b→a) y los cambios solo de mayúsculas.
    pub fn pairs(&self) -> Vec<(PathBuf, PathBuf)> {
        self.order
            .iter()
            .enumerate()
            .filter(|(row, &i)| self.fresh[*row] != self.names[i])
            .map(|(row, &i)| {
                let p = &self.paths[i];
                (p.clone(), p.with_file_name(&self.fresh[row]))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn batch(paths: Vec<PathBuf>) -> Batch {
        Batch::new(paths, std::sync::Arc::new(|| {}))
    }

    fn rule(mode: Mode) -> Rule {
        Rule { mode, ..Rule::default() }
    }

    #[test]
    fn ren_02_extension() {
        assert_eq!(split_ext("foto.tar.gz"), ("foto", ".tar.gz"));
        assert_eq!(split_ext("FOTO.TAR.XZ"), ("FOTO", ".TAR.XZ"));
        assert_eq!(split_ext("a.b.txt"), ("a.b", ".txt"));
        assert_eq!(split_ext(".bashrc"), (".bashrc", ""));
        assert_eq!(split_ext("Makefile"), ("Makefile", ""));
    }

    #[test]
    fn ren_03_buscar_y_reemplazar() {
        luna_core::i18n::init("es");
        let mut r = rule(Mode::Replace);
        r.find = "a".into();
        r.replace = "o".into();
        let (out, err) = apply(&r, &s(&["Casa.txt", "ABBA.a"]), &[]);
        assert!(err.is_none());
        // Sin distinguir mayúsculas; la extensión no se toca.
        assert_eq!(out, s(&["Coso.txt", "oBBo.a"]));
        r.case_sensitive = true;
        assert_eq!(apply(&r, &s(&["Casa.txt", "ABBA.a"]), &[]).0, s(&["Coso.txt", "ABBA.a"]));
        // Expresión regular con \1.
        r.regex = true;
        r.find = r"(\d+)-(\w+)".into();
        r.replace = r"\2_\1 $x".into();
        assert_eq!(apply(&r, &s(&["12-abc.jpg"]), &[]).0, s(&["abc_12 $x.jpg"]));
        // Expresión no válida: sin cambios y con error.
        r.find = "(".into();
        let (out, err) = apply(&r, &s(&["x(1).txt"]), &[]);
        assert_eq!(out, s(&["x(1).txt"]));
        assert!(err.is_some());
        // Buscar vacío: sin cambios.
        r.find.clear();
        assert_eq!(apply(&r, &s(&["x.txt"]), &[]).0, s(&["x.txt"]));
        // Literal con caracteres especiales y $ en el reemplazo.
        let mut r = rule(Mode::Replace);
        r.find = "(1)".into();
        r.replace = "$1".into();
        assert_eq!(apply(&r, &s(&["x(1).txt"]), &[]).0, s(&["x$1.txt"]));
    }

    #[test]
    fn ren_04_plantilla() {
        luna_core::i18n::init("es");
        let mut r = rule(Mode::Template);
        r.pattern = "Viaje {n}".into();
        r.start = 9;
        r.digits = 3;
        assert_eq!(apply(&r, &s(&["x.tar.gz"]), &[0]).0, s(&["Viaje 009.tar.gz"]));
        // «Los necesarios»: cifras del último número.
        r.digits = 0;
        let names: Vec<String> = (0..3).map(|i| format!("f{i}.jpg")).collect();
        r.start = 8;
        assert_eq!(apply(&r, &names, &[0, 0, 0]).0, s(&["Viaje 08.jpg", "Viaje 09.jpg", "Viaje 10.jpg"]));
        // {nombre} y una sola pasada: el nombre con «{n}» no se vuelve a sustituir.
        r.pattern = "{nombre}-{n}".into();
        r.start = 1;
        assert_eq!(apply(&r, &s(&["a{n}.txt"]), &[0]).0, s(&["a{n}-1.txt"]));
        // {fecha}.
        r.pattern = "{fecha}".into();
        let d = chrono::NaiveDate::from_ymd_opt(2024, 3, 5).unwrap().and_hms_opt(12, 0, 0).unwrap();
        let secs = d.and_local_timezone(chrono::Local).unwrap().timestamp();
        assert_eq!(apply(&r, &s(&["a.txt"]), &[secs]).0, s(&["2024-03-05.txt"]));
        // Sin «No tocar la extensión».
        r.pattern = "Foto {n}".into();
        r.keep_ext = false;
        assert_eq!(apply(&r, &s(&["a.txt"]), &[0]).0, s(&["Foto 1"]));
    }

    #[test]
    fn ren_05_06_anadir_y_mayusculas() {
        luna_core::i18n::init("es");
        let mut r = rule(Mode::Add);
        r.prefix = "pre_".into();
        r.suffix = "_fin".into();
        assert_eq!(apply(&r, &s(&["a.txt"]), &[]).0, s(&["pre_a_fin.txt"]));
        assert_eq!(change_case("hOLA mundo.ÁRBOL", CaseMode::Lower), "hola mundo.árbol");
        assert_eq!(change_case("hola", CaseMode::Upper), "HOLA");
        assert_eq!(change_case("l'été DE 2x-mi año", CaseMode::Title), "L'été De 2x-Mi Año");
        assert_eq!(change_case("  hOLA Mundo", CaseMode::Sentence), "  Hola mundo");
        let mut r = rule(Mode::Case);
        r.case_mode = CaseMode::Upper;
        assert_eq!(apply(&r, &s(&["foto.jpg"]), &[]).0, s(&["FOTO.jpg"]));
    }

    #[test]
    #[cfg(windows)]
    fn ren_07_problemas() {
        luna_core::i18n::init("es");
        let p = |n: usize| vec!["c:\\d".to_string(); n];
        let mut existing = HashMap::new();
        existing.insert("c:\\d".to_string(), ["a", "b", "otro.txt"].iter().map(|x| x.to_string()).collect::<HashSet<_>>());
        // Intercambio: sin problemas.
        let pr = problems(&p(2), &s(&["a", "b"]), &s(&["b", "a"]), &existing);
        assert_eq!(pr, vec![None, None]);
        // Solo mayúsculas: vale.
        assert_eq!(problems(&p(1), &s(&["a"]), &s(&["A"]), &existing), vec![None]);
        // Ocupado por algo de fuera del lote (sin distinguir mayúsculas).
        assert_eq!(problems(&p(1), &s(&["a"]), &s(&["OTRO.txt"]), &existing), vec![Some("Ya existe «OTRO.txt».".to_string())]);
        // Dos iguales (también contra uno que no cambia).
        let pr = problems(&p(2), &s(&["a", "b"]), &s(&["x", "X"]), &existing);
        assert!(pr.iter().all(|x| x.as_deref() == Some("Dos elementos acabarían con el mismo nombre.")));
        let pr = problems(&p(2), &s(&["a", "b"]), &s(&["b", "b"]), &existing);
        assert_eq!(pr[0].as_deref(), Some("Dos elementos acabarían con el mismo nombre."));
        assert_eq!(pr[1], None);
        // En carpetas distintas no chocan.
        let parents = vec!["c:\\d".to_string(), "c:\\e".to_string()];
        assert_eq!(problems(&parents, &s(&["a", "b"]), &s(&["x", "x"]), &existing), vec![None, None]);
        // Vacío, «/», «..», Windows.
        let pr = problems(&p(5), &s(&["a", "b", "c", "e", "f"]), &s(&[" ", "x/y", "..", "x:y", "CON.txt"]), &existing);
        assert_eq!(pr[0].as_deref(), Some("El nombre queda vacío."));
        assert_eq!(pr[1].as_deref(), Some("El nombre no puede contener «/»."));
        assert_eq!(pr[2].as_deref(), Some("Ese nombre no se puede usar."));
        assert!(pr[3].is_some() && pr[4].is_some());
    }

    #[test]
    fn ren_09_intercambio_y_mayusculas_en_disco() {
        luna_core::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let (a, b, c) = (d.path().join("a.txt"), d.path().join("b.txt"), d.path().join("c.txt"));
        std::fs::write(&a, "A").unwrap();
        std::fs::write(&b, "B").unwrap();
        std::fs::write(&c, "C").unwrap();
        let run = |pairs: Vec<(PathBuf, PathBuf)>| {
            let (src, dst): (Vec<PathBuf>, Vec<PathBuf>) = pairs.into_iter().unzip();
            let spec = luna_core::ops::JobSpec::new(luna_core::ops::JobKind::Rename(dst), src);
            luna_core::ops::run_blocking(spec, luna_core::ops::Answer::Cancel)
        };

        // Solo mayúsculas: c.txt → C.TXT (con la extensión también, sin «No tocar la extensión»).
        let mut w = batch(vec![c.clone()]);
        w.info = Some(w.rx.take().unwrap().recv().unwrap());
        w.rule.mode = Mode::Case;
        w.rule.case_mode = CaseMode::Upper;
        w.rule.keep_ext = false;
        w.update();
        assert_eq!((w.changes, w.bad), (1, 0));
        let res = run(w.pairs());
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        let listed: Vec<String> = std::fs::read_dir(d.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(listed.contains(&"C.TXT".to_string()), "{listed:?}");

        // Intercambio a↔b.
        let mut w = batch(vec![a.clone(), b.clone()]);
        w.info = Some(w.rx.take().unwrap().recv().unwrap());
        w.rule.mode = Mode::Template;
        w.rule.pattern = "{n}".into();
        w.update();
        // Plantilla «{n}»: a→1, b→2, sin problemas; ahora el intercambio de verdad.
        assert_eq!(w.bad, 0);
        let pr = problems(&w.parents, &s(&["a.txt", "b.txt"]), &s(&["b.txt", "a.txt"]), &w.info.as_ref().unwrap().existing);
        assert_eq!(pr, vec![None, None]);
        let res = run(vec![(a.clone(), b.clone()), (b.clone(), a.clone())]);
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "B");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "A");

        // Ya existe: C.TXT queda fuera del lote.
        let pr = problems(&w.parents[..1], &s(&["a.txt"]), &s(&["c.txt"]), &w.info.as_ref().unwrap().existing);
        assert!(pr[0].is_some());
    }

    #[test]
    fn ren_04_orden_por_fecha_y_nombre() {
        luna_core::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let names = ["b10.txt", "b2.txt", "B1.txt"];
        let paths: Vec<PathBuf> = names.iter().map(|n| d.path().join(n)).collect();
        for p in &paths {
            std::fs::write(p, "x").unwrap();
        }
        let mut w = batch(paths.clone());
        w.info = Some(w.rx.take().unwrap().recv().unwrap());
        w.rule.mode = Mode::Template;
        w.rule.pattern = "{n}".into();
        w.update();
        let shown: Vec<&str> = w.order.iter().map(|&i| w.names[i].as_str()).collect();
        assert_eq!(shown, vec!["B1.txt", "b2.txt", "b10.txt"]);
        assert_eq!(w.fresh, s(&["1.txt", "2.txt", "3.txt"]));
        // Por fecha: el más antiguo primero.
        let info = w.info.as_mut().unwrap();
        info.mtimes = vec![10, 30, 20];
        w.rule.order = Order::Date;
        w.update();
        let shown: Vec<&str> = w.order.iter().map(|&i| w.names[i].as_str()).collect();
        assert_eq!(shown, vec!["b10.txt", "B1.txt", "b2.txt"]);
    }
}
