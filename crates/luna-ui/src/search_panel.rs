//! Panel «Buscar» de la barra lateral, como la búsqueda «En el proyecto» de cid: busca
//! archivos por nombre o texto dentro de los archivos (como grep), en la carpeta del panel
//! activo y sus subcarpetas. En el contenido dice la línea y resalta lo encontrado.

use crate::lineicons::{self, Icon};
use crate::menus::{self, Menu};
use crate::theme::{alpha, mix, mono_font};
use crate::widgets::{self, text_w, Look};
use crate::fileicons;
use crossbeam_channel::{Receiver, Sender};
use egui::text::{LayoutJob, TextWrapping};
use egui::{pos2, vec2, Align2, Id, Key, Popup, Rect, ScrollArea, Sense, TextFormat, Ui, Vec2};
use luna_core::bg::Cancel;
use luna_core::i18n::{tr, trf};
use std::collections::VecDeque;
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
    pub lines: Vec<LineHit>,
    pub collapsed: bool,
}

enum Batch {
    Files(Vec<FileHit>),
    Done { truncated: bool },
    Error(String),
}

/// Lo que el panel pide a la ventana.
pub enum SearchRequest {
    Open(PathBuf),
    Reveal(PathBuf),
    OpenWith(PathBuf),
    Properties(PathBuf),
    CopyPath(PathBuf),
}

pub struct SearchPanel {
    pub query: String,
    /// `false`: nombres de archivo; `true`: contenido.
    pub content: bool,
    pub ignore_case: bool,
    pub whole_word: bool,
    pub regex: bool,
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
}

impl Default for SearchPanel {
    fn default() -> Self {
        SearchPanel {
            query: String::new(),
            content: false,
            ignore_case: true,
            whole_word: false,
            regex: false,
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

fn skip_dir(name: &str) -> bool {
    name.eq_ignore_ascii_case("$Recycle.Bin")
        || name.eq_ignore_ascii_case("System Volume Information")
        || name == ".git"
        || name == "node_modules"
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
pub fn grep_text(text: &str, re: &regex::Regex, budget: usize) -> Vec<LineHit> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if out.len() >= budget {
            break;
        }
        let ranges: Vec<(usize, usize)> = re.find_iter(line).filter(|m| m.end() > m.start()).map(|m| (m.start(), m.end())).collect();
        if ranges.is_empty() {
            continue;
        }
        let (t, r) = clip_line(line, &ranges);
        out.push(LineHit { line: n as u32 + 1, text: t, ranges: r });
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

/// La búsqueda en sí (hilo de fondo). En anchura, con lotes cada 150 ms.
fn run_search(root: PathBuf, re: regex::Regex, content: bool, show_hidden: bool, cancel: Cancel, tx: Sender<Batch>, waker: luna_core::bg::Waker) {
    luna_platform::lower_thread_priority();
    let mut queue = VecDeque::from([root.clone()]);
    let mut batch = Vec::new();
    let mut last = Instant::now();
    let mut hits = 0usize;
    let mut truncated = false;
    'outer: while let Some(dir) = queue.pop_front() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut items: Vec<_> = rd.flatten().collect();
        items.sort_by(|a, b| luna_core::collate::natural_cmp(&a.file_name().to_string_lossy(), &b.file_name().to_string_lossy()));
        for de in items {
            if cancel.is_cancelled() {
                return;
            }
            let Ok(meta) = de.metadata() else { continue };
            let attrs = luna_platform::attrs(&meta);
            if attrs.hidden && !show_hidden {
                continue;
            }
            let name = de.file_name().to_string_lossy().into_owned();
            let is_dir = meta.is_dir();
            if is_dir && !attrs.reparse && !meta.file_type().is_symlink() && !skip_dir(&name) {
                queue.push_back(de.path());
            }
            let folder = rel_folder(&root, &dir);
            if !content {
                if re.is_match(&name) {
                    batch.push(FileHit { path: de.path(), name, folder, is_dir, lines: Vec::new(), collapsed: false });
                    hits += 1;
                }
            } else if !is_dir && !attrs.online_only && meta.len() <= MAX_FILE {
                // WIN32-11: lo que solo está en la nube no se lee nunca.
                if let Some(text) = read_text(&de.path()) {
                    let lines = grep_text(&text, &re, MAX_HITS - hits);
                    if !lines.is_empty() {
                        hits += lines.len();
                        batch.push(FileHit { path: de.path(), name, folder, is_dir: false, lines, collapsed: false });
                    }
                }
            }
            if hits >= MAX_HITS {
                truncated = true;
                break 'outer;
            }
            if !batch.is_empty() && last.elapsed() > Duration::from_millis(150) {
                let _ = tx.send(Batch::Files(std::mem::take(&mut batch)));
                waker();
                last = Instant::now();
            }
        }
    }
    if !batch.is_empty() {
        let _ = tx.send(Batch::Files(batch));
    }
    let _ = tx.send(Batch::Done { truncated });
    waker();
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
        self.results.clear();
        self.hits = 0;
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
        let re = match build_regex(&q, self.regex, self.whole_word, self.ignore_case) {
            Ok(r) => r,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        self.root = Some(root.clone());
        self.last_root = Some(root.clone());
        let (tx, rx) = crossbeam_channel::unbounded();
        let cancel = Cancel::default();
        let c2 = cancel.clone();
        let content = self.content;
        let _ = std::thread::Builder::new().name("buscar".into()).spawn(move || {
            let tx2 = tx.clone();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_search(root, re, content, show_hidden, c2, tx, waker)));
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
            self.results.clear();
            self.hits = 0;
            self.error = None;
        }
    }

    /// Pinta el panel, como la búsqueda de Cid. `root`: la carpeta del panel activo, donde se
    /// buscará. Devuelve si hay que buscar ya.
    pub fn ui(&mut self, ui: &mut Ui, lk: &Look, root: Option<&Path>, out: &mut Vec<SearchRequest>) -> bool {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let now = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(14, 0)).show(ui, |ui| self.controls(ui, lk, root)).inner;
        self.found(ui, lk, out);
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
                self.results.clear();
                self.hits = 0;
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

        let mut changed = widgets::checkbox(ui, lk, &mut self.ignore_case, &tr("Ignorar mayúsculas")).changed();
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

        // La carpeta se queda fija (sale en la cabecera); se puede cambiar a la actual.
        if let (Some(fixed), Some(cur)) = (&self.last_root, root) {
            if !luna_core::places::same_path(fixed, cur) {
                if widgets::link(ui, lk, &tr("Buscar en la carpeta actual")).on_hover_text(cur.to_string_lossy()).clicked() {
                    self.last_root = Some(cur.to_path_buf());
                    now = !self.query.trim().is_empty();
                }
                ui.add_space(4.0);
            }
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
    fn found(&mut self, ui: &mut Ui, lk: &Look, out: &mut Vec<SearchRequest>) {
        let s = lk.size;
        let row_h = (s * 1.95).round().max((s * crate::theme::mono_scale() / crate::theme::ui_scale() * 1.5).round());
        let rows: Vec<(usize, Option<usize>)> = self
            .results
            .iter()
            .enumerate()
            .flat_map(|(i, f)| {
                let lines = if f.collapsed { 0 } else { f.lines.len() };
                std::iter::once((i, None)).chain((0..lines).map(move |j| (i, Some(j))))
            })
            .collect();
        let mut fold = None;
        ScrollArea::vertical().id_salt("buscar-resultados").auto_shrink([false, false]).show_rows(ui, row_h, rows.len(), |ui, range| {
            for &(i, line) in &rows[range] {
                let f = &self.results[i];
                let (full, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                let r = full.shrink2(vec2(8.0, 0.0));
                let menu_open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&resp));
                let p = ui.painter();
                if menu_open {
                    p.rect_filled(r, lk.radius.min(6.0), lk.raised);
                } else if resp.hovered() {
                    p.rect_filled(r, lk.radius.min(6.0), mix(lk.pal.bg_dark, lk.raised, 0.7));
                }
                menus::context(lk, &resp, |m| file_menu(m, &f.path, out));
                if resp.double_clicked() {
                    out.push(SearchRequest::Open(f.path.clone()));
                } else if resp.clicked() {
                    // Un archivo con sus líneas debajo se pliega; lo demás lleva a su carpeta.
                    if self.content && line.is_none() {
                        fold = Some(i);
                    } else {
                        out.push(SearchRequest::Reveal(f.path.clone()));
                    }
                }
                let tip = match line.map(|j| &f.lines[j]) {
                    None => {
                        self.file_row(ui, lk, r, f);
                        f.path.to_string_lossy().into_owned()
                    }
                    Some(h) => {
                        line_row(ui, lk, r, h);
                        format!("{}\n{}", trf("%1, línea %2", &[&f.name, &h.line.to_string()]), h.text)
                    }
                };
                resp.on_hover_text(tip);
            }
        });
        if let Some(f) = fold.and_then(|i| self.results.get_mut(i)) {
            f.collapsed = !f.collapsed;
        }
    }

    /// Un archivo: su nombre y su carpeta, con cuántas veces está lo buscado a la derecha.
    fn file_row(&self, ui: &Ui, lk: &Look, r: Rect, f: &FileHit) {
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
        let (w, _) = widgets::line(p, pos2(x, y), right - x, &f.name, lk.bold(1.0), if self.content { lk.pal.blue } else { lk.fg });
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

/// Una línea: su número y el texto, con lo encontrado resaltado.
fn line_row(ui: &Ui, lk: &Look, r: Rect, h: &LineHit) {
    let font = mono_font(13.0);
    let (p, y) = (ui.painter(), r.center().y);
    let digit = ui.fonts_mut(|f| f.glyph_width(&font, '0')).max(1.0);
    let x = r.left() + (lk.size * 3.0).max(digit * 5.0 + 4.0) + 8.0;
    p.text(pos2(x - 8.0, y), Align2::RIGHT_CENTER, h.line.to_string(), font.clone(), lk.muted);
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
    LineHit { line: h.line, text, ranges }
}

/// El menú de un archivo encontrado.
fn file_menu(m: &mut Menu, path: &Path, out: &mut Vec<SearchRequest>) {
    let path = || path.to_path_buf();
    if m.item(tr("Abrir"), "") {
        out.push(SearchRequest::Open(path()));
    }
    if m.item(tr("Mostrar en la carpeta"), "") {
        out.push(SearchRequest::Reveal(path()));
    }
    if m.item(tr("Abrir con…"), "") {
        out.push(SearchRequest::OpenWith(path()));
    }
    if m.item(tr("Copiar ruta"), "") {
        out.push(SearchRequest::CopyPath(path()));
    }
    m.sep();
    if m.item(tr("Propiedades"), "") {
        out.push(SearchRequest::Properties(path()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grep_lineas_y_rangos() {
        let re = build_regex("puerto", false, false, true).unwrap();
        let hits = grep_text("uno\nEl Puerto 80\nnada\npuerto y PUERTO\n", &re, 100);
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

    #[test]
    fn busca_en_carpeta_temporal() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("sub")).unwrap();
        std::fs::write(d.path().join("sub").join("notas.txt"), "hola\nfin de LUNA\n").unwrap();
        std::fs::write(d.path().join("bin.dat"), [0u8, 1, 2, b'l', b'u', b'n', b'a']).unwrap();
        let (tx, rx) = crossbeam_channel::unbounded();
        let re = build_regex("luna", false, false, true).unwrap();
        run_search(d.path().to_path_buf(), re, true, true, Cancel::default(), tx, std::sync::Arc::new(|| {}));
        let mut files = Vec::new();
        while let Ok(b) = rx.try_recv() {
            if let Batch::Files(v) = b {
                files.extend(v);
            }
        }
        assert_eq!(files.len(), 1, "el binario no cuenta");
        assert_eq!(files[0].lines[0].line, 2);
        assert_eq!(files[0].folder, "sub");
    }
}
