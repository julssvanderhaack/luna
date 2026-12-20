//! Búsqueda recursiva por nombre (SRCH-06…17) y en el contenido con ripgrep (SRCH-18, 19).

use crate::bg::Cancel;
use crate::collate::fold;
use crate::entry::Entry;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const MAX_RESULTS: usize = 20_000;

/// Patrón de búsqueda por nombre.
pub enum Pattern {
    /// Subcadena sin mayúsculas ni tildes.
    Sub(String),
    /// Glob sobre el nombre completo, sin mayúsculas (sí tildes).
    Glob(Vec<char>),
}

impl Pattern {
    pub fn new(text: &str) -> Pattern {
        if text.contains(['*', '?', '[']) {
            Pattern::Glob(text.to_lowercase().chars().collect())
        } else {
            Pattern::Sub(fold(text))
        }
    }

    pub fn matches(&self, name: &str) -> bool {
        match self {
            Pattern::Sub(p) => fold(name).contains(p.as_str()),
            Pattern::Glob(g) => glob_match(g, &name.to_lowercase().chars().collect::<Vec<_>>()),
        }
    }
}

/// Glob con `*`, `?` y `[abc]`/`[a-z]`/`[!x]`.
pub fn glob_match(p: &[char], s: &[char]) -> bool {
    let (mut pi, mut si) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while si < s.len() {
        if pi < p.len() {
            match p[pi] {
                '*' => {
                    star = Some(pi);
                    mark = si;
                    pi += 1;
                    continue;
                }
                '?' => {
                    pi += 1;
                    si += 1;
                    continue;
                }
                '[' => {
                    if let Some((ok, next)) = class_match(p, pi, s[si]) {
                        if ok {
                            pi = next;
                            si += 1;
                            continue;
                        }
                    } else if s[si] == '[' {
                        pi += 1;
                        si += 1;
                        continue;
                    }
                }
                c if c == s[si] => {
                    pi += 1;
                    si += 1;
                    continue;
                }
                _ => {}
            }
        }
        match star {
            Some(st) => {
                pi = st + 1;
                mark += 1;
                si = mark;
            }
            None => return false,
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn class_match(p: &[char], start: usize, c: char) -> Option<(bool, usize)> {
    let mut i = start + 1;
    let neg = i < p.len() && (p[i] == '!' || p[i] == '^');
    if neg {
        i += 1;
    }
    let mut ok = false;
    let mut first = true;
    while i < p.len() && (p[i] != ']' || first) {
        first = false;
        if i + 2 < p.len() && p[i + 1] == '-' && p[i + 2] != ']' {
            if p[i] <= c && c <= p[i + 2] {
                ok = true;
            }
            i += 3;
        } else {
            if p[i] == c {
                ok = true;
            }
            i += 1;
        }
    }
    if i >= p.len() {
        return None;
    }
    Some((ok != neg, i + 1))
}

/// Carpetas en las que no se entra (SRCH-09 en Windows).
fn skip_dir(name: &str) -> bool {
    name.eq_ignore_ascii_case("$Recycle.Bin") || name.eq_ignore_ascii_case("System Volume Information")
}

/// Busca por nombre en anchura. `deliver` recibe lotes; devuelve `false` si se canceló.
pub fn search_names(
    root: &Path,
    text: &str,
    show_hidden: bool,
    cancel: &Cancel,
    deliver: &mut dyn FnMut(Vec<Entry>),
) -> bool {
    luna_platform::lower_thread_priority();
    let pat = Pattern::new(text);
    let mut queue: VecDeque<PathBuf> = VecDeque::new();
    queue.push_back(root.to_path_buf());
    let mut batch: Vec<Entry> = Vec::new();
    let mut last = Instant::now();
    let mut total = 0usize;
    while let Some(dir) = queue.pop_front() {
        if cancel.is_cancelled() {
            return false;
        }
        if total >= MAX_RESULTS {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for de in rd.flatten() {
            let Ok(meta) = de.metadata() else { continue };
            let attrs = luna_platform::attrs(&meta);
            if (attrs.hidden || (cfg!(unix) && de.file_name().to_string_lossy().starts_with('.'))) && !show_hidden {
                continue;
            }
            let name = de.file_name();
            let ns = name.to_string_lossy();
            let is_link = meta.file_type().is_symlink();
            if meta.is_dir() && !is_link && !attrs.reparse && !skip_dir(&ns) {
                queue.push_back(de.path());
            }
            if pat.matches(&ns) {
                let mut e = Entry::from_meta(name.clone(), de.path(), &meta);
                if e.needs_sniff() {
                    let mut head = [0u8; 512];
                    use std::io::Read;
                    let n = std::fs::File::open(&e.path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
                    let t = crate::mime::from_content(&head[..n], e.size.max(0) as u64);
                    if t != crate::mime::UNKNOWN {
                        e.mime = t;
                    }
                }
                e.location = Some(dir.clone());
                batch.push(e);
                total += 1;
            }
            // SRCH-13 (con vaciado por tiempo, ver «Dudas»).
            if !batch.is_empty() && (batch.len() >= 300 || last.elapsed() > Duration::from_millis(150)) {
                deliver(std::mem::take(&mut batch));
                last = Instant::now();
            }
        }
    }
    if !batch.is_empty() {
        deliver(batch);
    }
    true
}

/// ¿Está ripgrep? (para mostrar «Contenido» solo si lo hay).
pub fn has_ripgrep() -> bool {
    luna_platform::hidden_command("rg").arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}

/// Busca dentro de los archivos con `rg` (SRCH-18, SRCH-19).
pub fn search_content(
    root: &Path,
    text: &str,
    show_hidden: bool,
    cancel: &Cancel,
    deliver: &mut dyn FnMut(Vec<Entry>),
) -> Result<bool, String> {
    use std::io::Read;
    let mut cmd = luna_platform::hidden_command("rg");
    cmd.args(["--files-with-matches", "--null", "--ignore-case", "--fixed-strings", "--no-messages", "--max-filesize", "50M"]);
    if show_hidden {
        cmd.arg("--hidden");
    }
    cmd.arg("--").arg(text).arg(root);
    cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut child = cmd.spawn().map_err(|_| crate::i18n::tr("Falta ripgrep (rg) para buscar dentro de los archivos."))?;
    let mut out = child.stdout.take().unwrap();
    let (tx, rx) = crossbeam_channel::unbounded::<Vec<u8>>();
    let reader = std::thread::spawn(move || {
        let mut buf = [0u8; 65536];
        while let Ok(n) = out.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut pending: Vec<u8> = Vec::new();
    let mut batch = Vec::new();
    let mut total = 0;
    let mut last = Instant::now();
    let mut finished = false;
    loop {
        if cancel.is_cancelled() || total >= MAX_RESULTS {
            let _ = child.kill();
            break;
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(chunk) => {
                pending.extend_from_slice(&chunk);
                while let Some(i) = pending.iter().position(|&b| b == 0) {
                    let p: Vec<u8> = pending.drain(..=i).collect();
                    let s = String::from_utf8_lossy(&p[..p.len() - 1]).into_owned();
                    let path = PathBuf::from(s);
                    let mut e = Entry::from_path(&path);
                    e.location = path.parent().map(|p| p.to_path_buf());
                    batch.push(e);
                    total += 1;
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(_) => {
                finished = true;
            }
        }
        if !batch.is_empty() && (batch.len() >= 300 || last.elapsed() > Duration::from_millis(150) || finished) {
            deliver(std::mem::take(&mut batch));
            last = Instant::now();
        }
        if finished {
            break;
        }
    }
    let _ = child.wait();
    let _ = reader.join();
    Ok(!cancel.is_cancelled())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srch_10_glob_y_subcadena() {
        assert!(Pattern::new("*.PNG").matches("foto.png"));
        assert!(!Pattern::new("*.png").matches("nota.txt"));
        assert!(Pattern::new("f?to.[jp]*").matches("Foto.jpg"));
        assert!(Pattern::new("musica").matches("Mi Música"));
        // El glob distingue tildes.
        assert!(!Pattern::new("mus*").matches("Mús"));
    }

    #[test]
    fn srch_08_anchura_y_ocultos() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("a").join("b")).unwrap();
        std::fs::write(d.path().join("a").join("b").join("niño.txt"), b"").unwrap();
        std::fs::write(d.path().join("nino-cerca.txt"), b"").unwrap();
        let mut got = Vec::new();
        assert!(search_names(d.path(), "nino", false, &Cancel::default(), &mut |b| got.extend(b)));
        let names: Vec<_> = got.iter().map(|e| e.display.clone()).collect();
        assert_eq!(names, ["nino-cerca.txt", "niño.txt"]);
    }
}
