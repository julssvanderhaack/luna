//! Panel «Buscar» de la barra lateral, como la búsqueda «En el proyecto» de cid: busca
//! archivos por nombre o texto dentro de los archivos (como grep), en la carpeta del panel
//! activo y, si se elige, en sus subcarpetas. En el contenido dice la línea y resalta lo encontrado.
//! Lo encontrado se elige como en la lista de archivos y se opera sin abrir su carpeta (L12).

use crate::gestures::by_touch;
use crate::lineicons::{self, Icon};
use crate::menus::{self, Menu};
use crate::theme::{alpha, mix, mono_font};
use crate::widgets::{self, text_w, Look};
use crate::fileicons;
use crossbeam_channel::{Receiver, Sender};
use egui::style::ScrollAnimation;
use egui::text::{LayoutJob, TextWrapping};
use egui::{pos2, vec2, Align2, Id, Key, PointerButton, Popup, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextFormat, Ui, UiBuilder, Vec2};
use luna_core::bg::Cancel;
use luna_core::collate::{unaccent, unaccent_from};
use luna_core::i18n::{tr, trf};
use luna_core::places::{is_inside, path_key, same_path};
use luna_core::view;
use luna_integrations::doctext::{self, Piece, Place};
use luna_platform::{IndexQuery, Indexed};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::Metadata;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Máximo de coincidencias (como cid).
const MAX_HITS: usize = 5000;
/// Archivos más grandes no se leen.
const MAX_FILE: u64 = 4 * 1024 * 1024;
/// Las líneas largas se recortan a esto.
const MAX_LINE: usize = 240;

#[derive(Clone, Debug)]
pub struct LineHit {
    /// Dentro de un documento, dónde está: la página, la fila…
    pub place: Option<Place>,
    pub line: u32,
    pub text: String,
    /// Rangos (bytes en `text`) de lo encontrado.
    pub ranges: Vec<(usize, usize)>,
}

#[derive(Clone, Debug)]
pub struct FileHit {
    pub path: PathBuf,
    pub name: String,
    /// Carpeta relativa a la raíz de la búsqueda (`.` o `sub\otra`).
    pub folder: String,
    pub is_dir: bool,
    /// Para los filtros de fecha y tamaño (MOD-47/48): segundos desde 1970 y bytes.
    pub mtime: i64,
    pub size: i64,
    pub lines: Vec<LineHit>,
    pub collapsed: bool,
}

enum Batch {
    Files(Vec<FileHit>),
    Done { truncated: bool },
    Error(String),
}

/// Lo que el panel pide a la ventana: casi todo, para todo lo elegido a la vez.
#[derive(Clone, Debug)]
pub enum SearchRequest {
    Open(Vec<PathBuf>),
    Reveal(PathBuf),
    OpenWith(PathBuf),
    Preview(PathBuf),
    Properties(Vec<PathBuf>),
    CopyPath(Vec<PathBuf>),
    Copy(Vec<PathBuf>),
    Cut(Vec<PathBuf>),
    Rename(Vec<PathBuf>),
    /// A la papelera.
    Trash(Vec<PathBuf>),
    /// Para siempre.
    Delete(Vec<PathBuf>),
    /// Llevárselo con el ratón.
    Drag(Vec<PathBuf>),
}

pub struct SearchPanel {
    pub query: String,
    /// `false`: nombres de archivo; `true`: contenido.
    pub content: bool,
    include_subfolders: bool,
    pub ignore_case: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// Filtros de fecha (0 cualquiera, 1 hoy, 2 7 días, 3 30 días, 4 este año) y de tamaño
    /// (0 cualquiera, 1 < 1 MB, 2 > 1 MB, 3 > 100 MB, 4 > 1 GB), como `view::Filter`.
    pub date_kind: u8,
    pub size_kind: u8,
    pub root: Option<PathBuf>,
    pub results: Vec<FileHit>,
    pub hits: usize,
    pub truncated: bool,
    pub error: Option<String>,
    pub running: bool,
    pub focus: bool,
    due: Option<Instant>,
    cancel: Option<Cancel>,
    rx: Option<Receiver<Batch>>,
    last_root: Option<PathBuf>,
    /// Los elegidos, desde dónde cuenta Mayús y por dónde van las flechas.
    selected: HashSet<PathBuf>,
    anchor: Option<PathBuf>,
    current: Option<PathBuf>,
    /// ¿Las teclas de archivos son de los resultados? Desde que se toca uno hasta que se pulsa
    /// en otro sitio.
    pub focused: bool,
    /// Dónde se pintó la lista.
    pub area: Rect,
    /// Las flechas han movido el actual: hay que enseñarlo.
    scroll: bool,
}

impl Default for SearchPanel {
    fn default() -> Self {
        SearchPanel {
            query: String::new(),
            content: false,
            include_subfolders: true,
            ignore_case: true,
            whole_word: false,
            regex: false,
            date_kind: 0,
            size_kind: 0,
            root: None,
            results: Vec::new(),
            hits: 0,
            truncated: false,
            error: None,
            running: false,
            focus: false,
            due: None,
            cancel: None,
            rx: None,
            last_root: None,
            selected: HashSet::new(),
            anchor: None,
            current: None,
            focused: false,
            area: Rect::NOTHING,
            scroll: false,
        }
    }
}

/// Construye la expresión según las opciones (sin expresión regular, el texto es literal).
pub fn build_regex(query: &str, regex: bool, whole_word: bool, ignore_case: bool) -> Result<regex::Regex, String> {
    let mut pat = if regex { query.to_string() } else { regex::escape(query) };
    if whole_word {
        pat = format!(r"\b(?:{pat})\b");
    }
    regex::RegexBuilder::new(&pat)
        .case_insensitive(ignore_case)
        .size_limit(1 << 22)
        .build()
        .map_err(|e| trf("Expresión regular no válida: %1", &[&e.to_string()]))
}

/// Cómo se compara un nombre, o una línea, con lo escrito.
enum Matcher {
    /// Con `*`, `?` o `[`: el nombre entero. Aquí las tildes cuentan, como en la versión en C++.
    Glob { pattern: Vec<char>, ignore_case: bool },
    /// `plain`: a lo que se mira se le quitan antes las tildes.
    Regex { re: regex::Regex, plain: bool },
}

impl Matcher {
    /// Una expresión regular es la que es. Lo demás se busca sin mirar las tildes, menos los
    /// nombres con comodines, que son un patrón sobre el nombre entero (`*.pdf`; L02, L03).
    fn new(query: &str, content: bool, regex: bool, whole_word: bool, ignore_case: bool) -> Result<Matcher, String> {
        if regex {
            return Ok(Matcher::Regex { re: build_regex(query, true, whole_word, ignore_case)?, plain: false });
        }
        if !content && query.contains(['*', '?', '[']) {
            let pattern = if ignore_case { query.to_lowercase() } else { query.to_string() };
            return Ok(Matcher::Glob { pattern: pattern.chars().collect(), ignore_case });
        }
        Ok(Matcher::Regex { re: build_regex(&unaccent(query), false, whole_word, ignore_case)?, plain: true })
    }

    fn matches(&self, name: &str) -> bool {
        match self {
            Matcher::Glob { pattern, ignore_case } => {
                let name: Vec<char> = if *ignore_case { name.to_lowercase().chars().collect() } else { name.chars().collect() };
                luna_core::search::glob_match(pattern, &name)
            }
            Matcher::Regex { re, plain: true } => re.is_match(&unaccent(name)),
            Matcher::Regex { re, plain: false } => re.is_match(name),
        }
    }

    /// Dónde está lo buscado en una línea (rangos en bytes).
    fn find(&self, line: &str) -> Vec<(usize, usize)> {
        let Matcher::Regex { re, plain } = self else { return Vec::new() };
        let find = |line: &str| re.find_iter(line).filter(|m| !m.is_empty()).map(|m| (m.start(), m.end())).collect::<Vec<_>>();
        if !plain || line.is_ascii() {
            return find(line);
        }
        let (bare, from) = unaccent_from(line);
        // Acaba donde empieza la letra siguiente.
        let end = |b: usize| from[b..].iter().copied().find(|i| *i > from[b - 1]).unwrap_or(line.len());
        find(&bare).into_iter().map(|(a, b)| (from[a], end(b))).collect()
    }
}

/// Solo lo de fuera: lo que va dentro de una carpeta que también está elegida se va con ella.
pub fn outermost(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let inside = |p: &PathBuf| paths.iter().any(|d| !same_path(d, p) && is_inside(p, d));
    paths.iter().filter(|p| !inside(p)).cloned().collect()
}

/// Carpetas en las que no se entra.
fn skip_dir(path: &Path, name: &str) -> bool {
    name.eq_ignore_ascii_case("$Recycle.Bin")
        || name.eq_ignore_ascii_case("System Volume Information")
        || name == ".git"
        || name == "node_modules"
        // En Linux, lo que parece archivos y son el sistema o conexiones.
        || ["/proc", "/sys", "/dev", "/run/user"].iter().any(|d| path == Path::new(d))
}

/// Lo que se le pregunta al índice del escritorio para buscar esto; nada, si no sabe contestar.
fn index_query(query: &str, content: bool, regex: bool) -> Option<IndexQuery> {
    // De un nombre con comodines, el trozo más largo que no los tiene; dentro de los corchetes nada
    // es seguro.
    let outside = query.split('[').enumerate().filter_map(|(i, part)| if i == 0 { Some(part) } else { part.split_once(']').map(|(_, rest)| rest) });
    let text = if content { query } else { outside.flat_map(|part| part.split(['*', '?'])).max_by_key(|part| part.len())? };
    // No guarda los números sueltos ni los signos.
    let word = text.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(char::is_alphabetic));
    let kind = if content { IndexQuery::Text } else { IndexQuery::Name };
    (word && !regex).then(|| kind(text.to_string()))
}

/// Lee un archivo de texto; `None` si es binario o no se puede leer.
fn read_text(path: &Path) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    // UTF-16 con BOM (habitual en Windows).
    if buf.len() >= 2 && (buf[0] == 0xFF && buf[1] == 0xFE || buf[0] == 0xFE && buf[1] == 0xFF) {
        let le = buf[0] == 0xFF;
        let units: Vec<u16> = buf[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        return Some(String::from_utf16_lossy(&units));
    }
    let head = &buf[..buf.len().min(8192)];
    if head.contains(&0) {
        return None;
    }
    let bytes = buf.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&buf);
    Some(match String::from_utf8(bytes.to_vec()) {
        Ok(s) => s,
        // Windows-1252 aproximado: cada byte como carácter latino.
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    })
}

/// Recorta una línea alrededor de la primera coincidencia y ajusta los rangos.
fn clip_line(line: &str, ranges: &[(usize, usize)]) -> (String, Vec<(usize, usize)>) {
    let line = line.trim_end_matches(['\r', '\n']);
    if line.chars().count() <= MAX_LINE {
        let lead = line.len() - line.trim_start().len();
        let text = line[lead..].to_string();
        let r = ranges.iter().filter(|(a, _)| *a >= lead).map(|(a, b)| (a - lead, b - lead)).collect();
        return (text, r);
    }
    let first = ranges.first().map(|r| r.0).unwrap_or(0);
    let mut start = first.saturating_sub(60);
    while !line.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (start + MAX_LINE * 2).min(line.len());
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    let mut text = String::new();
    let mut shift = 0isize;
    if start > 0 {
        text.push('…');
        shift = '…'.len_utf8() as isize;
    }
    text.push_str(&line[start..end]);
    let r = ranges
        .iter()
        .filter(|(a, b)| *a >= start && *b <= end)
        .map(|(a, b)| ((*a as isize - start as isize + shift) as usize, (*b as isize - start as isize + shift) as usize))
        .collect();
    if end < line.len() {
        text.push('…');
    }
    (text, r)
}

/// Busca en un texto: líneas con coincidencias (número desde 1).
fn grep_text(text: &str, matcher: &Matcher, budget: usize) -> Vec<LineHit> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if out.len() >= budget {
            break;
        }
        let ranges = matcher.find(line);
        if ranges.is_empty() {
            continue;
        }
        let (t, r) = clip_line(line, &ranges);
        out.push(LineHit { place: None, line: n as u32 + 1, text: t, ranges: r });
    }
    out
}

/// Lo mismo en un documento. En los PDF el texto viene por renglones y una frase puede seguir
/// en el de abajo, así que también se mira a caballo entre dos de la misma página.
fn grep_pieces(pieces: &[Piece], matcher: &Matcher, budget: usize) -> Vec<LineHit> {
    let mut out = Vec::new();
    for (i, piece) in pieces.iter().enumerate() {
        if out.len() >= budget {
            break;
        }
        let mut text = std::borrow::Cow::Borrowed(piece.text.as_str());
        let mut ranges = matcher.find(&text);
        if ranges.is_empty() {
            let Some(next) = pieces.get(i + 1).filter(|n| matches!(piece.place, Place::Page(_)) && n.place == piece.place) else { continue };
            let both = format!("{} {}", piece.text, next.text);
            // Solo lo que cruza: lo demás sale en su renglón.
            ranges = matcher.find(&both);
            ranges.retain(|&(a, b)| a < piece.text.len() && b > piece.text.len() + 1);
            if ranges.is_empty() {
                continue;
            }
            text = both.into();
        }
        let line = match &piece.place {
            Place::Page(n) | Place::Paragraph(n) | Place::Slide(n) => *n,
            Place::Row { sheet, row } => {
                // Con varias hojas, la fila dice de cuál es.
                if !sheet.is_empty() {
                    let lead = sheet.len() + 2;
                    text = format!("{sheet}: {text}").into();
                    ranges.iter_mut().for_each(|r| *r = (r.0 + lead, r.1 + lead));
                }
                *row
            }
        };
        let (t, r) = clip_line(&text, &ranges);
        out.push(LineHit { place: Some(piece.place.clone()), line, text: t, ranges: r });
    }
    out
}

fn rel_folder(root: &Path, dir: &Path) -> String {
    match dir.strip_prefix(root) {
        Ok(r) if r.as_os_str().is_empty() => ".".into(),
        Ok(r) => r.to_string_lossy().into_owned(),
        Err(_) => dir.to_string_lossy().into_owned(),
    }
}

fn mtime(meta: &Metadata) -> i64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Dónde se busca.
#[derive(Clone)]
struct Scope {
    root: PathBuf,
    include_subfolders: bool,
    show_hidden: bool,
}

impl Scope {
    fn hides(&self, name: &str) -> bool {
        cfg!(unix) && !self.show_hidden && name.starts_with('.')
    }

    /// ¿Se llega a `inside` (relativo a la raíz) al recorrer la carpeta?
    fn reaches(&self, inside: &Path) -> bool {
        let mut names = inside.iter().map(|n| n.to_string_lossy());
        let Some(name) = names.next_back() else { return false };
        let folders: Vec<_> = names.collect();
        !self.hides(&name) && (self.include_subfolders || folders.is_empty()) && !folders.iter().any(|n| self.hides(n) || skip_dir(Path::new(""), n))
    }
}

/// A quién se le pregunta por lo que hay en una carpeta sin recorrerla: `luna_platform::ask_index`.
type AskIndex = dyn Fn(&Path, &IndexQuery, &dyn Fn() -> bool) -> Vec<Indexed> + Send;

/// Pregunta al índice del escritorio en otro hilo. Contesta por separado con lo que puede ser lo
/// buscado y, si es texto, con los documentos que ha leído y la fecha que tenían.
struct Index {
    found: Receiver<Vec<Indexed>>,
    read: Receiver<HashMap<PathBuf, i64>>,
    /// Que no siga: ya no hace falta.
    ended: Cancel,
}

impl Index {
    fn ask(scope: Scope, query: IndexQuery, ask: Box<AskIndex>, cancel: Cancel) -> Index {
        let ((send_found, found), (send_read, read)) = (crossbeam_channel::bounded(1), crossbeam_channel::bounded(1));
        let ended = Cancel::default();
        let stop = ended.clone();
        let _ = std::thread::Builder::new().name("buscar-indice".into()).spawn(move || {
            // Solo conoce las rutas de verdad, sin enlaces.
            let Ok(real) = std::fs::canonicalize(&scope.root) else { return };
            let ask = |query: &IndexQuery| {
                let mut all = ask(&real, query, &|| cancel.is_cancelled() || stop.is_cancelled());
                all.retain_mut(|i| {
                    let Ok(inside) = i.path.strip_prefix(&real).map(Path::to_path_buf) else { return false };
                    i.path = scope.root.join(&inside);
                    scope.reaches(&inside)
                });
                all
            };
            let mut all = ask(&query);
            all.sort_by(|a, b| walk_order(&a.path, &b.path));
            let _ = send_found.send(all);
            drop(send_found);
            if matches!(query, IndexQuery::Text(_)) {
                let _ = send_read.send(ask(&IndexQuery::Documents).into_iter().map(|i| (i.path, i.mtime)).collect());
            }
        });
        Index { found, read, ended }
    }
}

/// La búsqueda en sí (hilo de fondo): recorre la carpeta en anchura. Lo que el índice del
/// escritorio sepa se mira antes, y así sale en seguida.
struct Search {
    scope: Scope,
    matcher: Matcher,
    content: bool,
    index: Option<Index>,
    cancel: Cancel,
    tx: Sender<Batch>,
    waker: luna_core::bg::Waker,
    /// Lo encontrado que falta por mandar, y cuándo se mandó lo anterior.
    batch: Vec<FileHit>,
    last: Instant,
    hits: usize,
    /// Lo que no hay que volver a mirar.
    seen: HashSet<PathBuf>,
}

impl Search {
    fn run(mut self) {
        luna_platform::lower_thread_priority();
        // Lo normal es que el índice conteste al momento; si no, no se le espera.
        self.look_in_index(Duration::from_millis(300));
        self.walk();
        if self.content {
            // Lo que dicen los documentos que Luna no sabe leer solo lo sabe él.
            self.look_in_index(Duration::from_secs(3));
        }
        if let Some(index) = &self.index {
            index.ended.cancel();
        }
        if self.cancel.is_cancelled() {
            return;
        }
        self.send();
        let _ = self.tx.send(Batch::Done { truncated: self.hits >= MAX_HITS });
        (self.waker)();
    }

    /// ¿Se ha cancelado, o ya no cabe más?
    fn over(&self) -> bool {
        self.cancel.is_cancelled() || self.hits >= MAX_HITS
    }

    fn send(&mut self) {
        if !self.batch.is_empty() {
            let _ = self.tx.send(Batch::Files(std::mem::take(&mut self.batch)));
            (self.waker)();
            self.last = Instant::now();
        }
    }

    /// Mira lo que haya contestado el índice; si aún no lo ha hecho, espera como mucho `wait`.
    fn look_in_index(&mut self, wait: Duration) {
        let Some(index) = self.index.as_ref().filter(|_| !self.over()) else { return };
        let answer = index.found.try_recv().ok();
        let Some(all) = answer.or_else(|| if wait.is_zero() { None } else { index.found.recv_timeout(wait).ok() }) else { return };
        for i in all {
            if self.over() {
                break;
            }
            // Puede que ya no esté.
            let Ok(meta) = std::fs::symlink_metadata(&i.path) else { continue };
            if self.seen.insert(i.path.clone()) {
                self.look(&i.path, &meta, Some(&i));
            }
        }
        self.send();
    }

    /// Recorre la carpeta en anchura.
    fn walk(&mut self) {
        // Un documento que el índice ha leído y no ha dicho solo puede tenerlo en medio de una
        // palabra o en un número: se abre al final.
        let mut read = HashMap::new();
        let mut later = Vec::new();
        let mut queue = VecDeque::from([self.scope.root.clone()]);
        while let Some(dir) = queue.pop_front() {
            if self.over() {
                return;
            }
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            let mut items: Vec<_> = rd.flatten().collect();
            items.sort_by(|a, b| luna_core::collate::natural_cmp(&a.file_name().to_string_lossy(), &b.file_name().to_string_lossy()));
            for de in items {
                self.look_in_index(Duration::ZERO);
                if let Some(Ok(all)) = self.index.as_ref().map(|i| i.read.try_recv()) {
                    read = all;
                }
                if self.over() {
                    return;
                }
                let Ok(meta) = de.metadata() else { continue };
                let attrs = luna_platform::attrs(&meta);
                let name = de.file_name().to_string_lossy().into_owned();
                if attrs.hidden && !self.scope.show_hidden || self.scope.hides(&name) {
                    continue;
                }
                let path = de.path();
                if self.scope.include_subfolders && meta.is_dir() && !attrs.reparse && !meta.file_type().is_symlink() && !skip_dir(&path, &name) {
                    queue.push_back(path.clone());
                }
                if self.seen.contains(&path) {
                    continue;
                }
                if read.get(&path) == Some(&mtime(&meta)) {
                    later.push((path, meta));
                } else {
                    self.look(&path, &meta, None);
                }
            }
        }
        for (path, meta) in later {
            if self.over() {
                return;
            }
            self.look(&path, &meta, None);
        }
    }

    /// Si es de lo buscado, lo apunta. `known`: lo que ha dicho de él el índice.
    fn look(&mut self, path: &Path, meta: &Metadata, known: Option<&Indexed>) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let is_dir = meta.is_dir();
        let mut lines = Vec::new();
        if self.content {
            if doctext::is_document(path) {
                // Abrir un documento puede tardar: que lo ya encontrado no espere por él.
                self.send();
            }
            let budget = MAX_HITS - self.hits;
            lines = lines_in(path, meta, &self.matcher, budget, &self.cancel);
            if let Some(i) = known.filter(|i| lines.is_empty() && i.mtime == mtime(meta)) {
                // De lo que Luna no sabe leer, lo que leyó él. No dice en qué sitio está.
                lines = grep_text(&i.text, &self.matcher, budget);
                lines.iter_mut().for_each(|l| l.place = Some(Place::Paragraph(0)));
            }
        }
        let found = if self.content { !lines.is_empty() } else { self.matcher.matches(&name) };
        if found {
            self.hits += lines.len().max(1);
            self.seen.insert(path.to_path_buf());
            let folder = rel_folder(&self.scope.root, path.parent().unwrap_or(path));
            self.batch.push(FileHit { path: path.to_path_buf(), name, folder, is_dir, mtime: mtime(meta), size: meta.len() as i64, lines, collapsed: false });
        }
        if self.last.elapsed() > Duration::from_millis(150) {
            self.send();
        }
    }
}

/// El orden en que salen las cosas al recorrer una carpeta: lo de arriba, antes que lo de dentro.
fn walk_order(a: &Path, b: &Path) -> std::cmp::Ordering {
    let differ = a.iter().zip(b).filter(|(a, b)| a != b).map(|(a, b)| luna_core::collate::natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
    let names = differ.into_iter().find(|o| o.is_ne());
    a.iter().count().cmp(&b.iter().count()).then(names.unwrap_or(std::cmp::Ordering::Equal)).then_with(|| a.cmp(b))
}

/// Las líneas de un archivo en las que está lo buscado.
fn lines_in(path: &Path, meta: &Metadata, matcher: &Matcher, budget: usize, cancel: &Cancel) -> Vec<LineHit> {
    // De un enlace, lo que hay al otro lado.
    let target = if meta.file_type().is_symlink() { std::fs::metadata(path).ok() } else { None };
    let meta = target.as_ref().unwrap_or(meta);
    // WIN32-11: lo que solo está en la nube no se lee nunca. Y leer algo que no es un archivo puede
    // no acabar.
    if !meta.is_file() || luna_platform::attrs(meta).online_only {
        return Vec::new();
    }
    let document = doctext::is_document(path);
    // Un `.doc` o un `.xls` que por dentro no lo es (RTF, HTML…) se lee como texto.
    let old = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("doc") || e.eq_ignore_ascii_case("xls"));
    match document.then(|| doctext::read(path, cancel)).flatten() {
        Some(pieces) => grep_pieces(&pieces, matcher, budget),
        None if (!document || old) && meta.len() <= MAX_FILE => read_text(path).map_or_else(Vec::new, |text| grep_text(&text, matcher, budget)),
        None => Vec::new(),
    }
}

impl SearchPanel {
    pub fn cancel(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.cancel();
        }
        self.rx = None;
        self.running = false;
    }

    /// Empieza ya (Intro o al cumplirse el retraso).
    pub fn start(&mut self, root: Option<PathBuf>, show_hidden: bool, waker: luna_core::bg::Waker) {
        self.cancel();
        self.due = None;
        self.clear_results();
        self.truncated = false;
        self.error = None;
        let q = self.query.trim().to_string();
        if q.is_empty() {
            return;
        }
        let Some(root) = root else {
            self.error = Some(tr("Abre una carpeta para buscar en ella."));
            return;
        };
        let matcher = match Matcher::new(&q, self.content, self.regex, self.whole_word, self.ignore_case) {
            Ok(m) => m,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        self.root = Some(root.clone());
        self.last_root = Some(root.clone());
        let (tx, rx) = crossbeam_channel::unbounded();
        let cancel = Cancel::default();
        let scope = Scope { root, include_subfolders: self.include_subfolders, show_hidden };
        // Las pruebas no preguntan al índice de quien las pasa.
        let query = if cfg!(test) { None } else { index_query(&q, self.content, self.regex) };
        let index = query.map(|query| Index::ask(scope.clone(), query, Box::new(luna_platform::ask_index), cancel.clone()));
        let tx2 = tx.clone();
        let search = Search {
            scope,
            matcher,
            content: self.content,
            index,
            cancel: cancel.clone(),
            tx,
            waker,
            batch: Vec::new(),
            last: Instant::now(),
            hits: 0,
            seen: HashSet::new(),
        };
        let _ = std::thread::Builder::new().name("buscar".into()).spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| search.run()));
            if r.is_err() {
                let _ = tx2.send(Batch::Error(tr("La búsqueda falló.")));
            }
        });
        self.cancel = Some(cancel);
        self.rx = Some(rx);
        self.running = true;
    }

    /// Cada fotograma: recoge resultados y lanza la búsqueda pendiente.
    pub fn poll(&mut self, ctx: &egui::Context, root: Option<PathBuf>, show_hidden: bool, waker: luna_core::bg::Waker) {
        if let Some(rx) = &self.rx {
            let mut done = false;
            while let Ok(b) = rx.try_recv() {
                match b {
                    Batch::Files(v) => {
                        self.hits += v.iter().map(|f| f.lines.len().max(1)).sum::<usize>();
                        self.results.extend(v);
                    }
                    Batch::Done { truncated } => {
                        self.truncated = truncated;
                        done = true;
                    }
                    Batch::Error(e) => {
                        self.error = Some(e);
                        done = true;
                    }
                }
            }
            if done {
                self.rx = None;
                self.cancel = None;
                self.running = false;
            }
        }
        if let Some(d) = self.due {
            let now = Instant::now();
            if now >= d {
                self.start(root, show_hidden, waker);
            } else {
                ctx.request_repaint_after(d - now);
            }
        }
    }

    /// 350 ms después de la última tecla, con al menos 2 caracteres (como cid).
    fn schedule(&mut self) {
        let n = self.query.trim().chars().count();
        if n >= 2 {
            self.due = Some(Instant::now() + Duration::from_millis(350));
        } else {
            self.due = None;
            self.cancel();
            self.clear_results();
            self.error = None;
        }
    }

    fn clear_results(&mut self) {
        self.results.clear();
        self.hits = 0;
        self.clear_selection();
    }

    // -----------------------------------------------------------------------
    // La selección (L12). Solo cuenta lo que los filtros dejan ver.

    fn shown(&self) -> Vec<&FileHit> {
        let date_min = view::date_limit(self.date_kind, chrono::Local::now().timestamp());
        self.results.iter().filter(|f| self.accepts(f, date_min)).collect()
    }

    /// Los elegidos, en el orden de la lista.
    pub fn chosen(&self) -> Vec<PathBuf> {
        self.shown().into_iter().filter(|f| self.selected.contains(&f.path)).map(|f| f.path.clone()).collect()
    }

    /// El de las flechas, si está elegido; si no, el primero que lo esté.
    pub fn current(&self) -> Option<PathBuf> {
        let chosen = self.chosen();
        self.current.clone().filter(|c| chosen.contains(c)).or_else(|| chosen.first().cloned())
    }

    /// ¿Van a los resultados las teclas de archivos?
    pub fn has_keys(&self) -> bool {
        self.focused && !self.selected.is_empty() && !self.chosen().is_empty()
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.current = None;
    }

    fn select_only(&mut self, path: &Path) {
        self.selected = HashSet::from([path.to_path_buf()]);
        self.anchor = Some(path.to_path_buf());
        self.current = Some(path.to_path_buf());
    }

    /// Ctrl+clic.
    fn toggle(&mut self, path: &Path) {
        if !self.selected.remove(path) {
            self.selected.insert(path.to_path_buf());
        }
        self.anchor = Some(path.to_path_buf());
        self.current = Some(path.to_path_buf());
    }

    /// Mayús: desde donde se empezó hasta aquí; con `keep`, sin soltar lo de antes.
    fn select_to(&mut self, path: &Path, keep: bool) {
        let order: Vec<PathBuf> = self.shown().into_iter().map(|f| f.path.clone()).collect();
        let at = |p: &Path| order.iter().position(|x| x == p);
        let Some(to) = at(path) else { return };
        let from = self.anchor.as_deref().and_then(at).unwrap_or(to);
        if !keep {
            self.selected.clear();
        }
        self.selected.extend(order[from.min(to)..=from.max(to)].iter().cloned());
        self.anchor = Some(order[from].clone());
        self.current = Some(path.to_path_buf());
    }

    pub fn select_all(&mut self) {
        let all: HashSet<PathBuf> = self.shown().into_iter().map(|f| f.path.clone()).collect();
        self.selected = all;
    }

    /// Las flechas: `by` archivos más allá (de más, al extremo); con Mayús, elige el tramo.
    pub fn step(&mut self, by: isize, extend: bool) {
        let order: Vec<PathBuf> = self.shown().into_iter().map(|f| f.path.clone()).collect();
        if order.is_empty() {
            return;
        }
        let at = self.current.as_deref().and_then(|c| order.iter().position(|p| p == c));
        let next = match at {
            Some(i) => i.saturating_add_signed(by).min(order.len() - 1),
            None => 0,
        };
        let path = order[next].clone();
        if extend {
            self.select_to(&path, false);
        } else {
            self.select_only(&path);
        }
        self.scroll = true;
    }

    /// En el contenido, ← pliega las líneas del archivo actual y → las despliega.
    pub fn fold_current(&mut self, fold: bool) {
        if let Some(f) = self.results.iter_mut().find(|f| Some(&f.path) == self.current.as_ref()) {
            f.collapsed = fold;
            self.scroll = true;
        }
    }

    /// El que va antes o después de ese, que pasa a ser el elegido (la vista previa).
    pub fn neighbour(&mut self, path: &Path, by: isize) -> Option<PathBuf> {
        let order: Vec<PathBuf> = self.shown().into_iter().map(|f| f.path.clone()).collect();
        let at = order.iter().position(|p| p == path)?;
        let next = order.get(at.checked_add_signed(by)?)?.clone();
        self.select_only(&next);
        self.scroll = true;
        Some(next)
    }

    // -----------------------------------------------------------------------
    // Lo que Luna cambia en el disco.

    /// Pone al día lo encontrado: cada par es de dónde a dónde ha ido algo; sin destino, ya no
    /// está. Lo que sale de donde se buscó deja la lista.
    pub fn follow(&mut self, moves: &[(PathBuf, PathBuf)]) {
        let Some(root) = self.last_root.clone() else { return };
        let subfolders = self.include_subfolders;
        let mut renamed: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
        self.results.retain_mut(|f| {
            // Unas cuantas operaciones no dan origen (crear, quitar enlaces).
            let Some((from, to)) = moves.iter().find(|(from, _)| !from.as_os_str().is_empty() && is_inside(&f.path, from)) else { return true };
            let rest: PathBuf = f.path.components().skip(from.components().count()).collect();
            let new = if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) };
            let parent = new.parent().unwrap_or(Path::new("")).to_path_buf();
            let still = !to.as_os_str().is_empty() && (same_path(&parent, &root) || (subfolders && is_inside(&parent, &root)));
            renamed.push((f.path.clone(), still.then(|| new.clone())));
            if still {
                f.name = new.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                f.folder = rel_folder(&root, &parent);
                f.path = new;
            }
            still
        });
        if renamed.is_empty() {
            return;
        }
        for (old, new) in renamed {
            if self.selected.remove(&old) {
                self.selected.extend(new.clone());
            }
            for mark in [&mut self.anchor, &mut self.current] {
                if mark.as_ref() == Some(&old) {
                    mark.clone_from(&new);
                }
            }
        }
        self.hits = self.results.iter().map(|f| f.lines.len().max(1)).sum();
    }

    /// Algo de lo que se buscó ha vuelto (se ha deshecho o restaurado): si no está en la lista,
    /// se busca otra vez.
    pub fn came_back(&mut self, paths: &[PathBuf]) {
        let Some(root) = &self.last_root else { return };
        let missing = |p: &PathBuf| is_inside(p, root) && !self.results.iter().any(|f| same_path(&f.path, p));
        if !self.query.trim().is_empty() && paths.iter().any(missing) {
            self.due = Some(Instant::now());
        }
    }

    /// Pinta el panel, como la búsqueda de Cid. `root`: la carpeta del panel activo, donde se
    /// buscará. Devuelve si hay que buscar ya.
    /// `cut`: lo cortado, que se ve en gris como en la lista.
    pub fn ui(&mut self, ui: &mut Ui, lk: &Look, root: Option<&Path>, cut: &HashSet<String>, out: &mut Vec<SearchRequest>) -> bool {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let now = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(14, 0)).show(ui, |ui| self.controls(ui, lk, root)).inner;
        self.found(ui, lk, cut, out);
        now
    }

    /// Lo que se busca, cómo y cuánto se ha encontrado.
    fn controls(&mut self, ui: &mut Ui, lk: &Look, root: Option<&Path>) -> bool {
        let s = lk.size;
        let mut now = false;
        // Dos botones, como «En el fichero / En el proyecto» de Cid.
        let (both, _) = ui.allocate_exact_size(vec2(ui.available_width(), (s * 2.1).round()), Sense::hover());
        let w = ((both.width() - 4.0) * 0.5).floor();
        for (content, label) in [(false, tr("Archivos")), (true, tr("Contenido"))] {
            let r = Rect::from_min_size(pos2(both.left() + if content { w + 4.0 } else { 0.0 }, both.top()), vec2(w, both.height()));
            let on = self.content == content;
            if widgets::fill_button_at(ui, lk, r, Id::unique(("buscar-en", content)), &label, on).clicked() && !on {
                self.content = content;
                self.clear_results();
                now = true;
            }
        }
        ui.add_space(10.0);

        let hint = if self.content { tr("Texto dentro de los archivos") } else { tr("Nombre de archivo") };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), (s * 2.6).round()), Sense::hover());
        let field = widgets::field_at(ui, lk, r, Id::unique("buscar-campo"), &mut self.query, &hint);
        if std::mem::take(&mut self.focus) {
            field.request_focus();
        }
        if field.changed() {
            self.schedule();
        }
        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            // Se queda en el campo, para seguir afinando.
            field.request_focus();
            now = true;
        }
        ui.add_space(8.0);

        let mut changed = widgets::checkbox(ui, lk, &mut self.include_subfolders, &tr("Incluir subcarpetas")).changed();
        changed |= widgets::checkbox(ui, lk, &mut self.ignore_case, &tr("Ignorar mayúsculas")).changed();
        // Las otras dos, en la misma fila si caben.
        let (word, regex) = (tr("Palabra completa"), tr("Expresión regular"));
        let one_row = widgets::checkbox_w(ui, lk, &word) + 14.0 + widgets::checkbox_w(ui, lk, &regex) <= ui.available_width();
        let mut rest = |ui: &mut Ui| {
            changed |= widgets::checkbox(ui, lk, &mut self.whole_word, &word).changed();
            if one_row {
                ui.add_space(14.0);
            }
            changed |= widgets::checkbox(ui, lk, &mut self.regex, &regex).changed();
        };
        if one_row {
            ui.horizontal(rest);
        } else {
            rest(ui);
        }
        ui.add_space(6.0);
        now |= changed && !self.query.trim().is_empty();

        // «Filtros» (MOD-47/48): fecha y tamaño sobre lo ya encontrado, sin rebuscar.
        {
            let label = self.filters_label();
            let on = self.date_kind != 0 || self.size_kind != 0;
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), (s * 2.2).round()), Sense::hover());
            let resp = widgets::fill_button_at(ui, lk, r, Id::unique("buscar-filtros"), &label, on);
            let (date_kind, size_kind) = (&mut self.date_kind, &mut self.size_kind);
            menus::show(lk, Popup::menu(&resp), |m| {
                m.sub(tr("Modificado"), |m| {
                    for (k, t) in [(0, "En cualquier fecha"), (1, "Hoy"), (2, "Últimos 7 días"), (3, "Últimos 30 días"), (4, "Este año")] {
                        if m.pick(*date_kind == k, tr(t), "") {
                            *date_kind = k;
                        }
                    }
                });
                m.sub(tr("Tamaño"), |m| {
                    for (k, t) in [(0, "Cualquier tamaño"), (1, "Menos de 1 MB"), (2, "Más de 1 MB"), (3, "Más de 100 MB"), (4, "Más de 1 GB")] {
                        if m.pick(*size_kind == k, tr(t), "") {
                            *size_kind = k;
                        }
                    }
                });
            });
        }
        ui.add_space(6.0);

        // La carpeta se queda fija (sale en la cabecera); se puede cambiar a la actual. Su sitio
        // está siempre: si apareciera al pinchar un resultado, la lista se movería bajo el ratón
        // y un doble clic caería en otra fila.
        if let Some(fixed) = &self.last_root {
            let elsewhere = root.filter(|cur| !same_path(fixed, cur));
            let space = if elsewhere.is_some() { UiBuilder::new() } else { UiBuilder::new().invisible() };
            let clicked = ui.scope_builder(space, |ui| {
                let link = widgets::link(ui, lk, &tr("Buscar en la carpeta actual"));
                elsewhere.is_some_and(|cur| link.on_hover_text(cur.to_string_lossy()).clicked())
            });
            if let (true, Some(cur)) = (clicked.inner, elsewhere) {
                self.last_root = Some(cur.to_path_buf());
                now = !self.query.trim().is_empty();
            }
            ui.add_space(4.0);
        }
        self.summary(ui, lk);
        now
    }

    /// Cuánto se ha encontrado o qué falla y, al buscar en el contenido, el botón que pliega o
    /// despliega todos los archivos.
    fn summary(&mut self, ui: &mut Ui, lk: &Look) {
        let s = lk.size;
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (s * 1.9).round()), Sense::hover());
        let y = r.top() + s * 0.8;
        let mut right = r.right();
        if self.content && !self.results.is_empty() {
            let all = self.results.iter().all(|f| f.collapsed);
            let (icon, tip) = if all { (Icon::ChevronRight, tr("Desplegar todo")) } else { (Icon::ChevronDown, tr("Plegar todo")) };
            let b = Rect::from_center_size(pos2(right - 11.0, y), Vec2::splat(22.0));
            crate::spots::mark("plegar-todo", b);
            if widgets::flat_button(ui, lk, b, Id::unique("plegar-todo"), icon, false).on_hover_text(tip).clicked() {
                for f in &mut self.results {
                    f.collapsed = !all;
                }
            }
            right -= 28.0;
        }
        if self.running {
            let side = s * 1.1;
            egui::Spinner::new().size(side).color(lk.muted).paint_at(ui, Rect::from_center_size(pos2(right - side * 0.5, y), Vec2::splat(side)));
            right -= side + 8.0;
        }
        let (text, color) = match &self.error {
            Some(e) => (e.clone(), lk.pal.red),
            None => (self.count_text(), lk.muted),
        };
        let x = r.left() + 2.0;
        if widgets::line(ui.painter(), pos2(x, y), right - x, &text, lk.font(1.0), color).1 {
            resp.on_hover_text(text);
        }
    }

    /// ¿Pasa este resultado los filtros de fecha y tamaño? Se mira al enseñarlo, no al
    /// buscar (SRCH-17): cambiarlos no vuelve a buscar.
    fn accepts(&self, f: &FileHit, date_min: Option<i64>) -> bool {
        if date_min.is_some_and(|min| f.mtime < min) {
            return false;
        }
        view::size_accepts(self.size_kind, f.is_dir, f.size)
    }

    /// PAN-67: lo que dice el botón, «Filtros» o «Filtros: 7 días · > 1 MB».
    fn filters_label(&self) -> String {
        let date = match self.date_kind {
            1 => tr("hoy"),
            2 => tr("7 días"),
            3 => tr("30 días"),
            4 => tr("este año"),
            _ => String::new(),
        };
        let size = match self.size_kind {
            1 => "< 1 MB",
            2 => "> 1 MB",
            3 => "> 100 MB",
            4 => "> 1 GB",
            _ => "",
        };
        let on: Vec<&str> = [date.as_str(), size].into_iter().filter(|s| !s.is_empty()).collect();
        if on.is_empty() {
            tr("Filtros")
        } else {
            format!("{}: {}", tr("Filtros"), on.join(" · "))
        }
    }

    fn count_text(&self) -> String {
        if self.query.trim().is_empty() || (self.hits == 0 && self.due.is_some()) {
            return String::new();
        }
        if self.hits == 0 {
            return if self.running { tr("Buscando…") } else { tr("Sin resultados") };
        }
        let mut t = if self.hits == 1 { tr("1 resultado") } else { trf("%1 resultados", &[&self.hits.to_string()]) };
        if self.content {
            let n = self.results.len();
            t = trf("%1 en %2", &[&t, &if n == 1 { tr("1 fichero") } else { trf("%1 ficheros", &[&n.to_string()]) }]);
        }
        if self.truncated {
            t.push_str(&tr(" (límite alcanzado)"));
        }
        t
    }

    /// La lista: cada archivo y, debajo, las líneas en las que está lo buscado.
    fn found(&mut self, ui: &mut Ui, lk: &Look, cut: &HashSet<String>, out: &mut Vec<SearchRequest>) {
        let s = lk.size;
        let row_h = (s * 1.95).round().max((s * crate::theme::mono_scale() / crate::theme::ui_scale() * 1.5).round());
        let date_min = view::date_limit(self.date_kind, chrono::Local::now().timestamp());
        let rows: Vec<(usize, Option<usize>)> = self
            .results
            .iter()
            .enumerate()
            .filter(|(_, f)| self.accepts(f, date_min))
            .flat_map(|(i, f)| {
                let lines = if f.collapsed { 0 } else { f.lines.len() };
                std::iter::once((i, None)).chain((0..lines).map(move |j| (i, Some(j))))
            })
            .collect();
        self.area = ui.available_rect_before_wrap();
        // La fila del archivo actual, para que las flechas no se lo dejen fuera de la vista.
        let show = std::mem::take(&mut self.scroll)
            .then(|| rows.iter().position(|&(i, line)| line.is_none() && Some(&self.results[i].path) == self.current.as_ref()))
            .flatten();
        let mut fold = None;
        ScrollArea::vertical().id_salt("buscar-resultados").auto_shrink([false, false]).show_rows(ui, row_h, rows.len(), |ui, range| {
            if let Some(at) = show {
                let top = ui.max_rect().top() + (at as f32 - range.start as f32) * row_h;
                let row = Rect::from_min_size(pos2(ui.max_rect().left(), top), vec2(ui.available_width(), row_h));
                ui.scroll_to_rect_animation(row, None, ScrollAnimation::none());
            }
            for &(i, line) in &rows[range] {
                let (full, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click_and_drag());
                let r = full.shrink2(vec2(8.0, 0.0));
                if line.is_none() {
                    crate::spots::mark("resultado", r);
                }
                self.row_input(ui, &resp, i, line, &mut fold, out);
                let f = &self.results[i];
                let selected = self.selected.contains(&f.path);
                let menu_open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&resp));
                let p = ui.painter();
                let rad = lk.radius.min(6.0);
                if selected || menu_open {
                    p.rect_filled(r, rad, lk.raised);
                } else if resp.hovered() {
                    p.rect_filled(r, rad, mix(lk.pal.bg_dark, lk.raised, 0.7));
                }
                // Con varios elegidos, un borde en el de las flechas.
                if line.is_none() && self.focused && self.selected.len() > 1 && self.current.as_ref() == Some(&f.path) {
                    p.rect_stroke(r, rad, Stroke::new(1.0, alpha(lk.accent, 150)), StrokeKind::Inside);
                }
                menus::context(lk, &resp, |m| {
                    let targets = self.chosen();
                    let single = (targets.len() == 1).then(|| self.results.iter().find(|f| f.path == targets[0]).is_some_and(|f| f.is_dir));
                    file_menu(m, &targets, single, out)
                });
                let tip = match line.map(|j| &f.lines[j]) {
                    None => {
                        let color = if cut.contains(&path_key(&f.path)) {
                            lk.muted
                        } else if selected && self.focused {
                            lk.accent
                        } else if self.content {
                            lk.pal.blue
                        } else {
                            lk.fg
                        };
                        self.file_row(ui, lk, r, f, color);
                        f.path.to_string_lossy().into_owned()
                    }
                    Some(h) => {
                        line_row(ui, lk, r, h);
                        format!("{}\n{}", where_is(&f.name, h), h.text)
                    }
                };
                resp.on_hover_text(tip);
            }
        });
        if let Some(f) = fold.and_then(|i| self.results.get_mut(i)) {
            f.collapsed = !f.collapsed;
        }
    }

    /// El ratón en la fila `line` del resultado `i`: elegir, abrir o llevárselo.
    fn row_input(&mut self, ui: &Ui, resp: &egui::Response, i: usize, line: Option<usize>, fold: &mut Option<usize>, out: &mut Vec<SearchRequest>) {
        let path = self.results[i].path.clone();
        let m = ui.input(|i| i.modifiers);
        if resp.clicked() || resp.secondary_clicked() || resp.drag_started() {
            self.focused = true;
        }
        if resp.double_clicked() {
            out.push(SearchRequest::Open(vec![path]));
        } else if resp.clicked() {
            if m.shift {
                self.select_to(&path, m.command);
            } else if m.command {
                self.toggle(&path);
            } else {
                self.select_only(&path);
                // Un archivo con sus líneas debajo se pliega; lo demás lleva a su carpeta.
                if self.content && line.is_none() {
                    *fold = Some(i);
                } else {
                    out.push(SearchRequest::Reveal(path));
                }
            }
        } else if resp.secondary_clicked() {
            // El menú es para todo lo elegido; sobre otro, pasa a ser lo elegido.
            if !self.selected.contains(&path) {
                self.select_only(&path);
            }
        } else if by_touch(ui) {
            if resp.dragged() {
                ui.scroll_with_delta_animation(resp.drag_delta(), ScrollAnimation::none());
            }
        } else if resp.drag_started_by(PointerButton::Primary) {
            if !self.selected.contains(&path) {
                self.select_only(&path);
            }
            out.push(SearchRequest::Drag(self.chosen()));
        }
    }

    /// Un archivo: su nombre y su carpeta, con cuántas veces está lo buscado a la derecha.
    fn file_row(&self, ui: &Ui, lk: &Look, r: Rect, f: &FileHit, color: egui::Color32) {
        let (p, y) = (ui.painter(), r.center().y);
        let mut right = r.right() - 6.0;
        let x = if self.content {
            lineicons::draw(p, pos2(r.left() + 8.0, y), 8.0, if f.collapsed { Icon::ChevronRight } else { Icon::ChevronDown }, lk.muted);
            let count = f.lines.len().to_string();
            p.text(pos2(right, y), Align2::RIGHT_CENTER, &count, lk.font(0.9), lk.muted);
            right -= text_w(ui, &count, lk.font(0.9)) + 12.0;
            r.left() + 18.0
        } else {
            let side = (lk.size * 1.1).round();
            let icon = Rect::from_center_size(pos2(r.left() + 6.0 + side * 0.5, y), Vec2::splat(side));
            fileicons::draw_named(p, icon, &f.name, f.is_dir, &lk.pal);
            icon.right() + 8.0
        };
        let (w, _) = widgets::line(p, pos2(x, y), right - x, &f.name, lk.bold(1.0), color);
        let x = x + w + 8.0;
        if f.folder != "." && right - x > 30.0 {
            widgets::line(p, pos2(x, y), right - x, &f.folder, lk.font(0.92), lk.muted);
        }
    }

    /// Dónde se busca: la carpeta fijada en la última búsqueda o, si no hay, la actual.
    /// Fija como un proyecto en cid: abrir un resultado no la cambia.
    pub fn effective_root(&self, current: Option<PathBuf>) -> Option<PathBuf> {
        self.last_root.clone().or(current)
    }
}

/// Lo que va delante de una línea: su número; en un documento, la página, la fila…
fn gutter(h: &LineHit) -> String {
    let n = h.line.to_string();
    match h.place {
        Some(Place::Page(_)) => trf("p. %1", &[&n]),
        Some(Place::Slide(_)) => trf("d. %1", &[&n]),
        // Word no enseña cuál es cada párrafo: el número no diría nada.
        Some(Place::Paragraph(_)) => "¶".into(),
        Some(Place::Row { .. }) | None => n,
    }
}

/// Dónde está esa línea, para el globo de ayuda.
fn where_is(name: &str, h: &LineHit) -> String {
    let n = h.line.to_string();
    match &h.place {
        None => trf("%1, línea %2", &[name, &n]),
        Some(Place::Page(_)) => trf("%1, página %2", &[name, &n]),
        Some(Place::Slide(_)) => trf("%1, diapositiva %2", &[name, &n]),
        Some(Place::Paragraph(0)) => name.to_string(),
        Some(Place::Paragraph(_)) => trf("%1, párrafo %2", &[name, &n]),
        Some(Place::Row { sheet, .. }) if sheet.is_empty() => trf("%1, fila %2", &[name, &n]),
        Some(Place::Row { sheet, .. }) => trf("%1, hoja %2, fila %3", &[name, sheet, &n]),
    }
}

/// Una línea: su número y el texto, con lo encontrado resaltado.
fn line_row(ui: &Ui, lk: &Look, r: Rect, h: &LineHit) {
    let font = mono_font(13.0);
    let (p, y) = (ui.painter(), r.center().y);
    let digit = ui.fonts_mut(|f| f.glyph_width(&font, '0')).max(1.0);
    let x = r.left() + (lk.size * 3.0).max(digit * 5.0 + 4.0) + 8.0;
    p.text(pos2(x - 8.0, y), Align2::RIGHT_CENTER, gutter(h), font.clone(), lk.muted);
    let h = fit_match(h, ((r.right() - x) / digit) as usize);
    let plain = TextFormat::simple(font.clone(), lk.fg);
    let mut marked = plain.clone();
    marked.background = alpha(lk.pal.yellow, 89);
    let mut job = LayoutJob::default();
    let mut at = 0;
    for &(a, b) in &h.ranges {
        if let (true, Some(before), Some(hit)) = (a >= at, h.text.get(at..a), h.text.get(a..b)) {
            job.append(before, 0.0, plain.clone());
            job.append(hit, 0.0, marked.clone());
            at = b;
        }
    }
    job.append(&h.text[at..], 0.0, plain);
    job.wrap = TextWrapping::truncate_at_width((r.right() - x).max(20.0));
    let g = p.layout_job(job);
    p.galley(pos2(x, y - g.size().y * 0.5), g, lk.fg);
}

/// Si lo encontrado no cabe en `room` caracteres, recorta el principio con «…» para que se vea
/// (como cid: `…t Articulo *lista`).
fn fit_match(h: &LineHit, room: usize) -> LineHit {
    let Some(&(a, _)) = h.ranges.first() else { return h.clone() };
    let before = h.text[..a].chars().count();
    if room == 0 || before <= room * 2 / 3 {
        return h.clone();
    }
    // Deja ~6 caracteres delante de lo encontrado.
    let skip = before.saturating_sub(6);
    let cut = h.text.char_indices().nth(skip).map(|(i, _)| i).unwrap_or(0);
    if cut == 0 {
        return h.clone();
    }
    let text = format!("…{}", &h.text[cut..]);
    let shift = '…'.len_utf8();
    let ranges = h.ranges.iter().filter(|(s, _)| *s >= cut).map(|(s, e)| (s - cut + shift, e - cut + shift)).collect();
    LineHit { place: h.place.clone(), line: h.line, text, ranges }
}

/// El menú de lo elegido. `single`: si es uno solo, si es una carpeta.
fn file_menu(m: &mut Menu, targets: &[PathBuf], single: Option<bool>, out: &mut Vec<SearchRequest>) {
    let Some(first) = targets.first() else { return };
    let all = || targets.to_vec();
    if m.item(tr("Abrir"), "Intro") {
        out.push(SearchRequest::Open(all()));
    }
    if let Some(is_dir) = single {
        if m.item(tr("Mostrar en la carpeta"), "") {
            out.push(SearchRequest::Reveal(first.clone()));
        }
        if !is_dir && m.item(tr("Abrir con…"), "") {
            out.push(SearchRequest::OpenWith(first.clone()));
        }
        if m.item(tr("Vista previa"), "Espacio") {
            out.push(SearchRequest::Preview(first.clone()));
        }
    }
    m.sep();
    if m.item(tr("Cortar"), "Ctrl+X") {
        out.push(SearchRequest::Cut(all()));
    }
    if m.item(tr("Copiar"), "Ctrl+C") {
        out.push(SearchRequest::Copy(all()));
    }
    if m.item(tr("Copiar ruta"), "Ctrl+Mayús+C") {
        out.push(SearchRequest::CopyPath(all()));
    }
    m.sep();
    if m.item(if single.is_some() { tr("Renombrar…") } else { tr("Renombrar en lote…") }, "F2") {
        out.push(SearchRequest::Rename(all()));
    }
    if m.item(tr("Mover a la papelera"), "Supr") {
        out.push(SearchRequest::Trash(all()));
    }
    if m.item(tr("Eliminar definitivamente"), "Mayús+Supr") {
        out.push(SearchRequest::Delete(all()));
    }
    m.sep();
    if m.item(tr("Propiedades"), "Alt+Intro") {
        out.push(SearchRequest::Properties(all()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grep_lineas_y_rangos() {
        let puerto = Matcher::new("puerto", true, false, false, true).unwrap();
        let hits = grep_text("uno\nEl Puerto 80\nnada\npuerto y PUERTO\n", &puerto, 100);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].line, 2);
        assert_eq!(&hits[0].text[hits[0].ranges[0].0..hits[0].ranges[0].1], "Puerto");
        assert_eq!(hits[1].ranges.len(), 2);
    }

    #[test]
    fn palabra_completa_y_literal() {
        let re = build_regex("a.b", false, true, false).unwrap();
        assert!(re.is_match("x a.b y"));
        assert!(!re.is_match("axb"));
        assert!(!re.is_match("xa.by"));
        assert!(build_regex("(", true, false, false).is_err());
    }

    /// Busca en `dir` y da lo que sale, en orden.
    fn search(dir: &Path, query: &str, content: bool, index: Option<Index>) -> Vec<FileHit> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let search = Search {
            scope: Scope { root: dir.to_path_buf(), include_subfolders: true, show_hidden: false },
            matcher: Matcher::new(query, content, false, false, true).unwrap(),
            content,
            index,
            cancel: Cancel::default(),
            tx,
            waker: std::sync::Arc::new(|| {}),
            batch: Vec::new(),
            last: Instant::now(),
            hits: 0,
            seen: HashSet::new(),
        };
        search.run();
        rx.try_iter().filter_map(|b| if let Batch::Files(v) = b { Some(v) } else { None }).flatten().collect()
    }

    /// Una carpeta con esos archivos, que dicen eso.
    fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for (name, text) in files {
            std::fs::create_dir_all(d.path().join(name).parent().unwrap()).unwrap();
            std::fs::write(d.path().join(name), text).unwrap();
        }
        d
    }

    fn names(hits: &[FileHit]) -> Vec<&str> {
        hits.iter().map(|h| h.name.as_str()).collect()
    }

    /// Un índice que ya ha contestado.
    fn answered(found: Vec<Indexed>, documents: Vec<Indexed>) -> Option<Index> {
        let ((send_found, found_rx), (send_read, read)) = (crossbeam_channel::bounded(1), crossbeam_channel::bounded(1));
        send_found.send(found).unwrap();
        send_read.send(documents.into_iter().map(|i| (i.path, i.mtime)).collect()).unwrap();
        Some(Index { found: found_rx, read, ended: Cancel::default() })
    }

    /// Lo que el índice sabe de ese archivo, tal como está ahora.
    fn indexed(path: PathBuf, text: &str) -> Indexed {
        let mtime = std::fs::metadata(&path).map(|m| mtime(&m)).unwrap_or(0);
        Indexed { path, mtime, text: text.into() }
    }

    #[test]
    fn busca_en_carpeta_temporal() {
        let d = folder(&[("sub/notas.txt", "hola\nfin de LUNA\n"), ("bin.dat", "\0\u{1}luna")]);
        let files = search(d.path(), "luna", true, None);
        assert_eq!(files.len(), 1, "el binario no cuenta");
        assert_eq!(files[0].lines[0].line, 2);
        assert_eq!(files[0].folder, "sub");
    }

    #[test]
    #[cfg(unix)]
    fn ni_lo_oculto_ni_lo_que_no_es_un_archivo() {
        let d = folder(&[(".cosas/luna.txt", "luna"), (".luna", "luna"), ("luna.txt", "luna")]);
        // Leer una tubería no acabaría nunca.
        assert!(std::process::Command::new("mkfifo").arg(d.path().join("luna")).status().unwrap().success());
        std::os::unix::fs::symlink(d.path().join("luna"), d.path().join("enlace a luna")).unwrap();
        assert_eq!(names(&search(d.path(), "luna", true, None)), ["luna.txt"]);
        assert_eq!(names(&search(d.path(), "luna", false, None)), ["enlace a luna", "luna", "luna.txt"]);
    }

    #[test]
    fn que_se_le_pregunta_al_indice() {
        let name = |text: &str| Some(IndexQuery::Name(text.into()));
        assert_eq!(index_query("Mi Música", false, false), name("Mi Música"));
        assert_eq!(index_query("*.pdf", false, false), name(".pdf"));
        assert_eq!(index_query("fa*[a-z0-9]ctura?", false, false), name("ctura"));
        assert_eq!(index_query("*", false, false), None);
        assert_eq!(index_query("a.*b", false, true), None, "una expresión regular");
        assert_eq!(index_query("de la Casa", true, false), Some(IndexQuery::Text("de la Casa".into())));
        // Los números sueltos y los signos no los guarda.
        assert_eq!(index_query("2026", true, false), None);
        assert_eq!(index_query("--", true, false), None);
    }

    #[test]
    fn el_indice_solo_da_lo_que_esta_al_alcance() {
        let d = folder(&[]);
        let mut root = std::fs::canonicalize(d.path()).unwrap();
        // En Linux, además, se busca a través de un enlace.
        if cfg!(unix) {
            let link = root.join("enlace");
            luna_platform::symlink(&root, &link, true).unwrap();
            root = link;
        }
        let all = ["b/dos.txt", "tres.txt", "a/b/hondo.txt", "a/uno.txt", "node_modules/x.txt", "a10.txt", "a9.txt"];
        let fake = move |root: &Path, query: &IndexQuery, _: &dyn Fn() -> bool| {
            let at = |p: &str| Indexed { path: root.join(p), mtime: 7, ..Default::default() };
            match query {
                IndexQuery::Documents => vec![at("a/uno.txt")],
                _ => all.iter().map(|p| at(p)).chain([Indexed { path: "/otro/sitio.txt".into(), ..Default::default() }]).collect(),
            }
        };
        let ask = |include_subfolders: bool| {
            let scope = Scope { root: root.clone(), include_subfolders, show_hidden: false };
            Index::ask(scope, IndexQuery::Text("x".into()), Box::new(fake), Cancel::default())
        };
        let index = ask(true);
        let found: Vec<PathBuf> = index.found.recv().unwrap().into_iter().map(|i| i.path).collect();
        // Como al recorrer la carpeta: por niveles, y cada uno por orden.
        assert_eq!(found, ["a9.txt", "a10.txt", "tres.txt", "a/uno.txt", "b/dos.txt", "a/b/hondo.txt"].map(|p| root.join(p)));
        assert_eq!(index.read.recv().unwrap(), HashMap::from([(root.join("a/uno.txt"), 7)]));
        assert_eq!(ask(false).found.recv().unwrap().len(), 3, "sin las subcarpetas");
    }

    #[test]
    fn lo_del_indice_sale_antes_y_una_sola_vez() {
        let d = folder(&[("a.txt", ""), ("b/c.txt", ""), ("z.txt", ""), ("otro.pdf", "")]);
        let known = |name: &str| indexed(d.path().join(name), "");
        // Con uno que ya no está y otro que no es de lo buscado.
        let index = answered(vec![known("z.txt"), known("borrado.txt"), known("otro.pdf"), known("b/c.txt")], Vec::new());
        assert_eq!(names(&search(d.path(), "*.txt", false, index)), ["z.txt", "c.txt", "a.txt"]);
    }

    #[test]
    fn lo_que_dicen_los_documentos_segun_el_indice() {
        let d = folder(&[("a.txt", "nada\nel paraguas"), ("b.txt", "nada"), ("c.epub", "\0"), ("d.epub", "\0")]);
        let known = |name: &str, text: &str| indexed(d.path().join(name), text);
        let mut old = known("d.epub", "un paraguas");
        old.mtime -= 1;
        let index = answered(vec![known("a.txt", ""), known("b.txt", ""), known("c.epub", "uno\nun paraguas azul"), old], Vec::new());
        let hits = search(d.path(), "paraguas", true, index);
        // En `b.txt` ya no está, y `d.epub` ha cambiado desde que lo leyó.
        assert_eq!(names(&hits), ["a.txt", "c.epub"]);
        assert_eq!((hits[0].lines[0].place.clone(), hits[0].lines[0].line), (None, 2));
        let line = &hits[1].lines[0];
        assert_eq!((line.place.clone(), line.text.as_str()), (Some(Place::Paragraph(0)), "un paraguas azul"));
    }

    #[test]
    fn lo_que_el_indice_descarta_se_mira_al_final() {
        let d = folder(&[("a.txt", "paraguas"), ("b.txt", "paraguas"), ("c.txt", "paraguas")]);
        let mut old = indexed(d.path().join("b.txt"), "");
        old.mtime -= 1;
        let index = answered(Vec::new(), vec![indexed(d.path().join("a.txt"), ""), old]);
        assert_eq!(names(&search(d.path(), "aguas", true, index)), ["b.txt", "c.txt", "a.txt"]);
    }

    #[test]
    fn el_texto_sin_tildes() {
        let found = |query: &str, line: &str| {
            let hits = Matcher::new(query, true, false, false, true).unwrap().find(line);
            hits.into_iter().map(|(a, b)| line[a..b].to_string()).collect::<Vec<_>>()
        };
        assert_eq!(found("avion", "El avión y el AVIÓN"), ["avión", "AVIÓN"]);
        assert_eq!(found("avión", "¿Un avion?"), ["avion"]);
        // Con la tilde como letra aparte, y un alfabeto que se descompone.
        assert_eq!(found("cancion", "la cancio\u{301}n, sí"), ["cancio\u{301}n"]);
        assert_eq!(found("camio", "camio\u{301}n"), ["camio\u{301}"]);
        assert_eq!(found("가", "새 각"), ["각"]);
        // Una expresión regular mira lo que hay.
        assert!(Matcher::new("avion", true, true, false, true).unwrap().find("avión").is_empty());
    }

    #[test]
    fn nombres_sin_tildes() {
        let finds = |q: &str, case: bool, word: bool, name: &str| Matcher::new(q, false, false, word, case).unwrap().matches(name);
        assert!(finds("musica", true, false, "Música.mp3"));
        assert!(finds("MÚSICA", true, false, "musica.mp3"));
        assert!(finds("nino", true, false, "Niño.txt"));
        assert!(finds("música", true, false, "Mi Música"));
        // Con las mayúsculas puestas, siguen sin contar las tildes.
        assert!(finds("musica", false, false, "mi música"));
        assert!(!finds("musica", false, false, "Música"));
        // Palabra completa, también sin tildes.
        assert!(finds("cancion", true, true, "la canción.txt"));
        assert!(!finds("cancion", true, true, "canciones.txt"));
        // Con expresión regular el texto es el que es.
        assert!(!Matcher::new("musica", false, true, false, true).unwrap().matches("Música"));
    }

    #[test]
    fn comodines_en_los_nombres() {
        let finds = |q: &str, name: &str| Matcher::new(q, false, false, false, true).unwrap().matches(name);
        assert!(finds("*.pdf", "Informe.PDF"));
        assert!(!finds("*.pdf", "informe.pdf.txt"));
        assert!(finds("foto?.jpg", "foto1.jpg"));
        assert!(!finds("foto?.jpg", "foto.jpg"));
        assert!(finds("informe[12].txt", "informe1.txt"));
        assert!(finds("informe[12].txt", "informe2.txt"));
        assert!(!finds("informe[12].txt", "informe3.txt"));
        // El patrón es sobre el nombre entero, y en él las tildes cuentan.
        assert!(finds("*canción*", "Mi Canción.mp3"));
        assert!(!finds("*cancion*", "Mi Canción.mp3"));
        // Sin «ignorar mayúsculas», cuentan.
        assert!(!Matcher::new("*.pdf", false, false, false, false).unwrap().matches("Informe.PDF"));
        // Con expresión regular `*` no es un comodín, y en el contenido tampoco.
        assert!(Matcher::new("*.pdf", false, true, false, true).is_err());
        assert!(!Matcher::new("*.pdf", true, false, false, true).unwrap().matches("informe.pdf"));
    }

    #[test]
    #[cfg(windows)]
    fn lo_de_dentro_va_con_su_carpeta() {
        let paths = |v: &[&str]| v.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(outermost(paths(&[r"C:\a\sub", r"C:\a\Sub\x.txt", r"C:\a\subido.txt"])), paths(&[r"C:\a\sub", r"C:\a\subido.txt"]));
    }

    #[test]
    fn los_filtros_dejan_fuera_por_fecha_y_tamano() {
        let mut panel = SearchPanel::default();
        let hit = |mtime: i64, size: i64, is_dir: bool| FileHit {
            path: PathBuf::from("x"),
            name: "x".into(),
            folder: ".".into(),
            is_dir,
            mtime,
            size,
            lines: Vec::new(),
            collapsed: false,
        };
        // Sin filtros, todo pasa.
        assert!(panel.accepts(&hit(0, 0, true), None));
        // Por fecha: antes del corte, fuera; las carpetas también se miran por su fecha.
        assert!(!panel.accepts(&hit(99, 0, false), Some(100)));
        assert!(panel.accepts(&hit(100, 0, true), Some(100)));
        // Por tamaño: con un límite, ninguna carpeta se enseña (MOD-48).
        panel.size_kind = 2; // más de 1 MB
        assert!(panel.accepts(&hit(0, 2 * 1024 * 1024, false), None));
        assert!(!panel.accepts(&hit(0, 1024 * 1024, false), None));
        assert!(!panel.accepts(&hit(0, 2 * 1024 * 1024, true), None));
        panel.date_kind = 2;
        assert_eq!(panel.filters_label(), "Filtros: 7 días · > 1 MB");
    }
}
