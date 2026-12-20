//! Git (GIT-*, MOD-55…62, PAN-75…79), si está `git` (Git para Windows).
//!
//! - `status`: estado de la carpeta con marcas de sus hijos directos y resumen para la barra.
//! - `menu_info`: lo que hace falta para llenar el submenú «Git».
//! - `diff`, `blame`, `log`, `show`, `commit_items`: lo que enseñan las ventanas.
//! - `run`: ejecuta una orden. Algunas son compuestas y empiezan por `luna:`.
//!
//! Todo se llama desde hilos de fondo: la interfaz nunca espera (GEN-02). Y mirar un repositorio no
//! ejecuta nada de lo que él diga: véase [`Repo`].

use crate::exec;
use luna_core::bg::Cancel;
use luna_core::i18n::{tr, trf};
use luna_core::places::same_path;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

/// Marca de un elemento en el listado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Ignored,
    Conflict,
    /// Carpeta con cambios dentro.
    Dirty,
}

impl Mark {
    /// Prioridad al juntar varias rutas en un mismo elemento (GIT-04: c > m > n).
    fn rank(self) -> u8 {
        match self {
            Mark::Conflict => 6,
            Mark::Modified | Mark::Deleted | Mark::Renamed => 5,
            Mark::Dirty => 4,
            Mark::Added | Mark::Untracked => 3,
            Mark::Ignored => 1,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RepoStatus {
    pub root: PathBuf,
    pub branch: String,
    pub ahead: u32,
    pub behind: u32,
    /// Clave: `luna_core::places::path_key` de la ruta absoluta del hijo directo de la carpeta pedida.
    pub marks: HashMap<String, Mark>,
    /// Resumen para la barra de estado («main · 3 cambios · ↑1»).
    pub summary: String,
}

// ---------------------------------------------------------------------------------------------
// Programa
// ---------------------------------------------------------------------------------------------

fn git_exe() -> Option<&'static Path> {
    static GIT: OnceLock<Option<PathBuf>> = OnceLock::new();
    GIT.get_or_init(|| {
        exec::find_program("git", &[], |_| false).or_else(|| {
            let dirs: Vec<PathBuf> = [("ProgramFiles", r"Git\cmd"), ("ProgramW6432", r"Git\cmd"), ("LOCALAPPDATA", r"Programs\Git\cmd")]
                .iter()
                .filter_map(|(v, s)| exec::env_dir(v, s))
                .collect();
            dirs.into_iter().map(|d| d.join("git.exe")).find(|p| p.is_file())
        })
    })
    .as_deref()
}

pub fn available() -> bool {
    git_exe().is_some()
}

/// `git -C dir` sin ventana, con el entorno de GIT-06. Lo que el repositorio mande ejecutar al
/// mirarlo (`core.fsmonitor`, o el programa que comprueba las firmas en el historial) va apagado
/// siempre: la línea de órdenes manda más que su configuración.
fn git(dir: &Path, low_priority: bool) -> Command {
    let mut c = exec::command(git_exe().unwrap_or(Path::new("git")), low_priority);
    c.arg("-C").arg(dir).arg("--no-pager");
    for set in ["core.fsmonitor=false", "log.showSignature=false", "core.quotepath=off", "color.ui=never"] {
        c.args(["-c", set]);
    }
    c.env("LC_ALL", "C").env("LANGUAGE", "C").env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", "true");
    // Luna puede haberse abierto desde dentro de una orden de git.
    for v in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX", "GIT_EXTERNAL_DIFF"] {
        c.env_remove(v);
    }
    c
}

/// Le añade a una consulta las rutas, que son nombres y no patrones: «a[1].txt» no es «a1.txt».
/// Solo aquí, no en cualquier orden: por dentro, `git stash` necesita los patrones, y los ganchos
/// del repositorio lo heredarían.
fn add_paths(c: &mut Command, paths: &[String]) {
    if !paths.is_empty() {
        c.env("GIT_LITERAL_PATHSPECS", "1").arg("--").args(paths);
    }
}

// ---------------------------------------------------------------------------------------------
// De quién es uno de fiar
// ---------------------------------------------------------------------------------------------

/// Los repositorios de los que el usuario ha dicho que se fía: uno por línea, en un archivo junto
/// a los ajustes.
#[derive(Debug, Clone, Default)]
pub struct Trust {
    file: PathBuf,
    roots: Vec<PathBuf>,
}

impl Trust {
    pub fn load(file: PathBuf) -> Trust {
        let mut t = Trust { file, roots: Vec::new() };
        t.read();
        t
    }

    fn read(&mut self) {
        let text = std::fs::read_to_string(&self.file).unwrap_or_default();
        for l in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            self.put(Path::new(l));
        }
    }

    fn put(&mut self, root: &Path) {
        if !self.has(root) {
            self.roots.push(root.to_path_buf());
        }
    }

    pub fn has(&self, root: &Path) -> bool {
        self.roots.iter().any(|r| same_path(r, root))
    }

    pub fn len(&self) -> usize {
        self.roots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }

    /// Se fía de `root`, y lo apunta. Antes se relee la lista: puede haber otra Luna abierta.
    pub fn add(&mut self, root: &Path) -> std::io::Result<()> {
        self.read();
        self.put(root);
        let text: String = self.roots.iter().map(|r| format!("{}\n", r.to_string_lossy())).collect();
        std::fs::write(&self.file, text)
    }

    /// Deja de fiarse de todos.
    pub fn forget(&mut self) -> std::io::Result<()> {
        self.roots.clear();
        match std::fs::remove_file(&self.file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn repo(&self, root: &Path) -> Repo {
        Repo { root: root.to_path_buf(), trusted: self.has(root) }
    }
}

/// Un repositorio, y si el usuario se fía de él.
///
/// Mirar una carpeta no puede ejecutar lo que la carpeta diga, y git obedece a la configuración
/// del repositorio: un comprimido puede traer un `.git` con filtros (que `git status` ejecuta con
/// cada archivo cambiado), ganchos o programas para comparar. Por eso, mientras no sea de fiar,
/// todo lo que solo mira pasa por [`Look`], que los apaga; y lo que hace algo (confirmar, traer,
/// enviar…), que los necesita, no se lanza.
#[derive(Debug, Clone, PartialEq)]
pub struct Repo {
    pub root: PathBuf,
    pub trusted: bool,
}

/// Los filtros: los programas por los que git pasa el contenido de los archivos.
const FILTERS: &str = r"^filter\..*\.(clean|smudge|process)$";
const ASK: Duration = Duration::from_secs(3);

impl Repo {
    /// Prepara las órdenes que solo miran. `None` si git no dice qué filtros trae el repositorio:
    /// entonces no se le pregunta nada más.
    fn look(&self, limit: Duration) -> Option<Look<'_>> {
        if self.trusted {
            return Some(Look { root: &self.root, off: None });
        }
        let mut c = git(&self.root, true);
        c.args(["config", "--show-scope", "--includes", "-z", "--name-only", "--get-regexp", FILTERS]);
        let out = exec::capture(c, None, Some(limit), None).ok()?;
        // Un 1 es que no hay ninguno: lo normal.
        if !matches!(out.status.and_then(|s| s.code()), Some(0 | 1)) {
            return None;
        }
        Some(Look { root: &self.root, off: Some(switched_off(&out.stdout)?) })
    }
}

/// Lo que hay que decirle a git para que no use los filtros que define el propio repositorio (los
/// de la configuración del usuario, como git-lfs, son suyos y se quedan). Llegan por parejas, de
/// dónde sale y cómo se llama. `None` si alguno tiene un nombre que no se puede apagar.
fn switched_off(out: &[u8]) -> Option<Vec<String>> {
    let text = String::from_utf8_lossy(out);
    let fields: Vec<&str> = text.split('\0').collect();
    let mut off = Vec::new();
    for pair in fields.chunks_exact(2).filter(|p| matches!(p[0], "local" | "worktree")) {
        // En la línea de órdenes, el nombre acaba en el primer «=».
        let name = pair[1].rsplit_once('.').map(|(n, _)| n).filter(|n| !n.contains('='))?;
        off.push(format!("{}=", pair[1]));
        // Sin él, uno que sea obligatorio sería un error.
        off.push(format!("{name}.required=false"));
    }
    Some(off)
}

/// Órdenes que solo miran. `off`: lo que se apaga, si el repositorio no es de fiar.
struct Look<'a> {
    root: &'a Path,
    off: Option<Vec<String>>,
}

impl Look<'_> {
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = git(self.root, true);
        c.env("GIT_OPTIONAL_LOCKS", "0");
        if let Some(off) = &self.off {
            // Sin ganchos, sin repositorios escondidos en una subcarpeta y sin ir a buscar a
            // ningún sitio lo que falte.
            c.args(["-c", if cfg!(windows) { "core.hooksPath=NUL" } else { "core.hooksPath=/dev/null" }, "-c", "safe.bareRepository=explicit"]);
            c.env("GIT_NO_LAZY_FETCH", "1");
            for o in off {
                c.args(["-c", o]);
            }
        }
        c.args(args);
        c
    }

    /// `status` sin entrar en los submódulos, que traen su propia configuración.
    fn status(&self, more: &[&str]) -> Command {
        let mut c = self.cmd(&["status", "--porcelain=v1", "-z"]);
        if self.off.is_some() {
            c.arg("--ignore-submodules=dirty");
        }
        c.args(more);
        c
    }

    /// Una orden que enseña cambios: sin los programas del repositorio para comparar.
    fn changes(&self, cmd: &str, more: &[&str]) -> Command {
        let mut c = self.cmd(&[cmd, "--no-ext-diff"]);
        if self.off.is_some() {
            c.args(["--no-textconv", "--submodule=short", "--ignore-submodules=dirty"]);
        }
        c.args(more);
        c
    }

    /// Consulta para el menú: tope 3 s (GIT-07).
    fn ask(&self, args: &[&str]) -> Option<exec::Captured> {
        exec::capture(self.cmd(args), None, Some(ASK), None).ok()
    }

    fn text(&self, args: &[&str]) -> String {
        self.ask(args).filter(|o| o.ok()).map(|o| o.stdout_text()).unwrap_or_default()
    }

    /// ¿Se ha confirmado algo ya?
    fn has_head(&self) -> bool {
        !self.text(&["rev-parse", "--verify", "-q", "HEAD"]).trim().is_empty()
    }
}

/// Ejecuta sin tope de tiempo lo que prepare `cmd`; con varias tandas de rutas, una tras otra.
fn read(cmd: impl Fn() -> Command, rels: &[String], cancel: &Cancel) -> Result<String, String> {
    let mut text = String::new();
    let none: [String; 0] = [];
    let parts = if rels.is_empty() { vec![&none[..]] } else { batches(rels) };
    for part in parts {
        let mut c = cmd();
        add_paths(&mut c, part);
        let out = exec::capture(c, None, None, Some(cancel)).map_err(|e| e.to_string())?;
        if !out.ok() {
            return Err(failure_text(&out, 12));
        }
        text.push_str(&out.stdout_text());
    }
    Ok(text)
}

/// Lo que se dice si git no contesta a lo primero que se le pregunta.
fn no_answer() -> String {
    tr("Git no contesta en este repositorio.")
}

/// Primera carpeta ascendente con `.git` (carpeta o archivo, por los *worktrees*). GIT-01.
pub fn find_root(dir: &Path) -> Option<PathBuf> {
    // Rutas de red (UNC): no se busca (en Linux era `/run/user/`).
    let s = dir.as_os_str().to_string_lossy();
    if s.starts_with(r"\\") && !s.starts_with(r"\\?\") || s.starts_with(r"\\?\UNC\") {
        return None;
    }
    if !dir.is_absolute() {
        return None;
    }
    dir.ancestors().find(|a| a.join(".git").exists()).map(Path::to_path_buf)
}

/// Ruta de `p` relativa a `root`, con `/` (sin distinguir mayúsculas). `None` si está fuera.
pub fn rel_path(root: &Path, p: &Path) -> Option<String> {
    let mut rc = root.components();
    let mut pc = p.components();
    loop {
        match (rc.next(), pc.clone().next()) {
            (None, _) => break,
            (Some(a), Some(b)) if a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase() => {
                pc.next();
            }
            _ => return None,
        }
    }
    let parts: Vec<String> = pc.map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    Some(if parts.is_empty() { ".".to_string() } else { parts.join("/") })
}

// ---------------------------------------------------------------------------------------------
// Estado de la carpeta
// ---------------------------------------------------------------------------------------------

/// Una línea de `status --porcelain=v1 -z`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StatusEntry {
    pub x: char,
    pub y: char,
    pub path: String,
    /// Nombre anterior en renombrados y copias.
    pub old: Option<String>,
}

impl StatusEntry {
    pub fn untracked(&self) -> bool {
        self.x == '?' && self.y == '?'
    }
    pub fn ignored(&self) -> bool {
        self.x == '!' && self.y == '!'
    }
    pub fn conflict(&self) -> bool {
        self.x == 'U' || self.y == 'U' || (self.x == 'A' && self.y == 'A') || (self.x == 'D' && self.y == 'D')
    }
    pub fn in_index(&self) -> bool {
        !matches!(self.x, ' ' | '?' | '!')
    }
    pub fn in_tree(&self) -> bool {
        !matches!(self.y, ' ' | '?' | '!')
    }
    /// Solo añadido al índice: en la última confirmación no está.
    pub fn added(&self) -> bool {
        !self.conflict() && (matches!(self.x, 'A' | 'C') || self.y == 'A')
    }
    fn mark(&self) -> Mark {
        if self.conflict() {
            Mark::Conflict
        } else if self.ignored() {
            Mark::Ignored
        } else if self.untracked() {
            Mark::Untracked
        } else if self.x == 'A' {
            Mark::Added
        } else if self.x == 'R' || self.x == 'C' {
            Mark::Renamed
        } else if self.x == 'D' || self.y == 'D' {
            Mark::Deleted
        } else {
            Mark::Modified
        }
    }
}

/// Analiza la salida de `status --porcelain=v1 -z [-b]` (MOD-58). Devuelve la línea de rama
/// (sin `## `) y las entradas.
pub(crate) fn parse_porcelain(out: &[u8]) -> (Option<String>, Vec<StatusEntry>) {
    let mut branch = None;
    let mut entries = Vec::new();
    let mut fields = out.split(|b| *b == 0);
    while let Some(f) = fields.next() {
        let s = String::from_utf8_lossy(f);
        if let Some(b) = s.strip_prefix("## ") {
            branch = Some(b.to_string());
            continue;
        }
        if s.len() < 4 {
            continue;
        }
        let mut ch = s.chars();
        let x = ch.next().unwrap_or(' ');
        let y = ch.next().unwrap_or(' ');
        let path = s.get(3..).unwrap_or("").to_string();
        let old = if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') { fields.next().map(|o| String::from_utf8_lossy(o).into_owned()) } else { None };
        entries.push(StatusEntry { x, y, path, old });
    }
    (branch, entries)
}

/// Rama, adelanto y retraso de la línea `## …` (MOD-61).
pub(crate) fn parse_branch(line: &str) -> (String, u32, u32) {
    let mut ahead = 0;
    let mut behind = 0;
    if let (Some(a), Some(b)) = (line.find('['), line.rfind(']')) {
        if a < b {
            for part in line[a + 1..b].split(',') {
                let part = part.trim();
                if let Some(n) = part.strip_prefix("ahead ") {
                    ahead = n.trim().parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix("behind ") {
                    behind = n.trim().parse().unwrap_or(0);
                }
            }
        }
    }
    let name = if let Some(n) = line.strip_prefix("No commits yet on ").or_else(|| line.strip_prefix("Initial commit on ")) {
        n.split_whitespace().next().unwrap_or("").to_string()
    } else if line.starts_with("HEAD (no branch)") {
        tr("sin rama")
    } else {
        let upto = line.split("...").next().unwrap_or(line);
        upto.split(' ').next().unwrap_or(upto).to_string()
    };
    (name, ahead, behind)
}

/// Resumen para la barra (GIT-05): «rama ↑A ↓B  ·  N cambios».
pub(crate) fn summary(branch: &str, ahead: u32, behind: u32, changes: usize) -> String {
    let mut s = branch.to_string();
    if ahead > 0 {
        s.push_str(&format!(" ↑{ahead}"));
    }
    if behind > 0 {
        s.push_str(&format!(" ↓{behind}"));
    }
    let n = match changes {
        0 => tr("sin cambios"),
        1 => tr("1 cambio"),
        n => trf("%1 cambios", &[&n.to_string()]),
    };
    format!("{s}  ·  {n}")
}

/// Marcas de los hijos directos de la carpeta `prefix` (relativa a la raíz, `.` = la raíz).
pub(crate) fn child_marks(dir: &Path, prefix: &str, entries: &[StatusEntry]) -> HashMap<String, Mark> {
    let mut marks: HashMap<String, Mark> = HashMap::new();
    let pre = if prefix == "." || prefix.is_empty() { String::new() } else { format!("{}/", prefix.trim_end_matches('/')) };
    let pre_low = pre.to_lowercase();
    for e in entries {
        // Git en Windows no distingue mayúsculas en las rutas: se compara en minúsculas.
        let low = e.path.to_lowercase();
        if !low.starts_with(&pre_low) {
            continue;
        }
        let rest = &e.path[pre.len().min(e.path.len())..];
        if rest.is_empty() {
            continue;
        }
        let (child, inside) = match rest.split_once('/') {
            Some((c, r)) => (c, !r.is_empty()),
            None => (rest, false),
        };
        let own = e.mark();
        let m = if inside {
            if own == Mark::Conflict {
                Mark::Conflict
            } else if own == Mark::Ignored {
                continue;
            } else {
                Mark::Dirty
            }
        } else {
            own
        };
        let key = luna_core::places::path_key(&dir.join(child));
        match marks.get(&key) {
            Some(old) if old.rank() >= m.rank() => {}
            _ => {
                marks.insert(key, m);
            }
        }
    }
    marks
}

/// Estado del repositorio que contiene `dir`, con las marcas de sus hijos directos.
/// `None` si no es un repositorio. Puede tardar: se llama en un hilo de fondo.
pub fn status(dir: &Path, trust: &Trust, cancel: &Cancel) -> Option<RepoStatus> {
    git_exe()?;
    let root = find_root(dir)?;
    let prefix = rel_path(&root, dir)?;
    let limit = Duration::from_secs(60);
    let repo = trust.repo(&root);
    // GIT-02. Los ignorados no se piden (MOD-59): en carpetas grandes cuesta y no se colorean. Se
    // pregunta desde la raíz: en una subcarpeta puede haber otro repositorio escondido.
    let mut c = repo.look(limit)?.status(&["-b", "--untracked-files=normal", "--"]);
    c.arg(if prefix == "." { prefix.clone() } else { format!(":(literal,icase){prefix}") });
    let out = exec::capture(c, None, Some(limit), Some(cancel)).ok()?;
    if !out.ok() {
        return None;
    }
    let (branch_line, entries) = parse_porcelain(&out.stdout);
    let (branch, ahead, behind) = parse_branch(branch_line.as_deref().unwrap_or(""));
    let marks = child_marks(dir, &prefix, &entries);
    let summary = summary(&branch, ahead, behind, entries.len());
    Some(RepoStatus { root, branch, ahead, behind, marks, summary })
}

// ---------------------------------------------------------------------------------------------
// Menú
// ---------------------------------------------------------------------------------------------

/// Orden pedida desde el submenú «Git».
#[derive(Debug, Clone, PartialEq)]
pub struct GitRequest {
    pub dir: PathBuf,
    pub args: Vec<String>,
    /// Qué orden es, para decirlo (`git add`…).
    pub sub: String,
}

impl GitRequest {
    /// `args`: la orden de git, o una de las propias, que empiezan por `luna:`.
    pub fn new(dir: &Path, args: &[&str]) -> GitRequest {
        let sub = match args.first().copied() {
            Some("luna:resolve") => "checkout",
            Some("luna:unstage" | "luna:discard") => "restore",
            Some(s) => s.strip_prefix("luna:").unwrap_or(s),
            None => "",
        };
        GitRequest { dir: dir.to_path_buf(), sub: sub.to_string(), args: strs(args) }
    }

    /// La misma, sobre esas rutas (relativas a la raíz), que siempre van tras `--`.
    pub fn on(mut self, rels: &[String]) -> GitRequest {
        self.args = with_paths(self.args, rels);
        self
    }

    /// ¿Hace que git ejecute lo que diga el repositorio (ganchos, filtros, órdenes de conexión)?
    /// Crear uno y apuntar algo en `.gitignore`, no; lo demás, sí.
    pub fn needs_trust(&self) -> bool {
        !matches!(self.args.first().map(String::as_str), None | Some("init" | "luna:ignore"))
    }
}

/// Cómo está lo seleccionado.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SelFlags {
    pub untracked: bool,
    pub conflict: bool,
    /// Con algo en el índice.
    pub index: bool,
    /// Con cambios en el disco.
    pub tree: bool,
    pub ignored: bool,
    /// Con algo que solo se ha añadido: nunca se ha confirmado.
    pub added: bool,
}

impl SelFlags {
    pub fn tracked(&self) -> bool {
        !self.untracked && !self.ignored
    }
}

/// Lo que hace falta saber para llenar el submenú «Git».
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MenuInfo {
    pub sel: SelFlags,
    pub remotes: bool,
    pub stash: bool,
    pub branches: Vec<String>,
    pub current: String,
}

/// Parte las rutas en tandas que caben en una orden (Windows no admite más de 32 767 letras).
fn batches(rels: &[String]) -> Vec<&[String]> {
    let (mut out, mut start, mut len) = (Vec::new(), 0, 0);
    for (i, r) in rels.iter().enumerate() {
        let n = r.len() + 3;
        if i > start && len + n > 24_000 {
            out.push(&rels[start..i]);
            (start, len) = (i, 0);
        }
        len += n;
    }
    if start < rels.len() {
        out.push(&rels[start..]);
    }
    out
}

/// Consulta lo del submenú, en un hilo de fondo. `rels`: lo seleccionado (nada, en el menú de la
/// carpeta).
pub fn menu_info(repo: &Repo, rels: &[String]) -> MenuInfo {
    let mut info = MenuInfo::default();
    let Some(look) = repo.look(ASK) else { return info };
    for part in batches(rels) {
        let mut c = look.status(&["--untracked-files=all"]);
        add_paths(&mut c, part);
        if let Ok(o) = exec::capture(c, None, Some(ASK), None) {
            let (_, entries) = parse_porcelain(&o.stdout);
            for e in &entries {
                info.sel.untracked |= e.untracked();
                info.sel.conflict |= e.conflict();
                info.sel.index |= e.in_index() && !e.untracked();
                info.sel.tree |= e.in_tree() && !e.untracked();
                info.sel.added |= e.added();
            }
        }
        // Esta ya toma las rutas como nombres, y no admite que se lo digan.
        let mut c = look.cmd(&["check-ignore", "-q", "--"]);
        c.args(part);
        info.sel.ignored |= exec::capture(c, None, Some(ASK), None).is_ok_and(|o| o.ok());
    }
    // Lo que ha cambiado de nombre también parece nuevo, si solo se mira su nombre de ahora.
    if info.sel.added {
        info.sel.added = pending(&look, rels, &Cancel::default()).is_ok_and(|p| !p.new.is_empty());
    }
    info.remotes = !look.text(&["remote"]).trim().is_empty();
    info.stash = !look.text(&["stash", "list", "-n", "1"]).trim().is_empty();
    info.branches = look.text(&["branch", "--format=%(refname:short)"]).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    info.current = look.text(&["branch", "--show-current"]).trim().to_string();
    info
}

/// Lo que hay sin confirmar en lo elegido, de lo que git ya conoce.
#[derive(Default)]
struct Pending {
    /// Lo que está en la última confirmación: puede volver a ella.
    back: Vec<String>,
    /// Lo que solo se ha añadido al índice: en la última confirmación no está.
    new: Vec<String>,
}

/// Se mira el repositorio entero, porque un cambio de nombre es cosa de dos rutas.
fn pending(look: &Look, rels: &[String], cancel: &Cancel) -> Result<Pending, String> {
    let text = read(|| look.status(&["--untracked-files=no"]), &[], cancel)?;
    let chosen: Vec<String> = rels.iter().map(|r| r.trim_end_matches('/').to_lowercase()).collect();
    let has = |path: &str| {
        let path = path.to_lowercase();
        chosen.iter().any(|r| r == "." || path.strip_prefix(r.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
    };
    let mut p = Pending::default();
    for e in parse_porcelain(text.as_bytes()).1 {
        let here = has(&e.path);
        if e.added() {
            p.new.extend(here.then_some(e.path));
        } else {
            let before = e.old.filter(|o| here || has(o));
            p.back.extend(here.then_some(e.path).into_iter().chain(before));
        }
    }
    Ok(p)
}

/// «nombre» con una ruta (relativa, de las que van tras `--`) o «N elementos».
pub fn describe(rels: &[String]) -> String {
    match rels {
        [one] => format!("«{}»", one.trim_end_matches('/').rsplit('/').next().unwrap_or("")),
        _ => trf("%1 elementos", &[&rels.len().to_string()]),
    }
}

fn with_paths(mut args: Vec<String>, rels: &[String]) -> Vec<String> {
    args.push("--".into());
    args.extend(rels.iter().cloned());
    args
}

fn strs(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn lazygit_exe() -> Option<&'static Path> {
    static LG: OnceLock<Option<PathBuf>> = OnceLock::new();
    LG.get_or_init(|| exec::find_program("lazygit", &[], |_| false)).as_deref()
}

/// ¿Está lazygit?
pub fn has_lazygit() -> bool {
    lazygit_exe().is_some()
}

/// Abre lazygit en Windows Terminal (o en una consola nueva) en la carpeta actual.
pub fn launch_lazygit(dir: &Path) {
    let Some(lg) = lazygit_exe() else { return };
    if let Some(wt) = exec::find_program("wt", &[], |_| false) {
        let _ = Command::new(wt).arg("-d").arg(dir).arg(lg).current_dir(dir).spawn();
    } else {
        let mut c = Command::new(lg);
        c.current_dir(dir);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
            c.creation_flags(CREATE_NEW_CONSOLE);
        }
        let _ = c.spawn();
    }
}

// ---------------------------------------------------------------------------------------------
// Lo que se enseña en las ventanas (GIT-14…19)
// ---------------------------------------------------------------------------------------------

/// Tope de líneas que se muestran en una ventana de texto.
const MAX_LINES: usize = 200_000;
/// Lo que se espera a saber con qué se puede mirar un repositorio, cuando ya se está esperando.
const PATIENT: Duration = Duration::from_secs(20);

/// Las líneas de un texto, con los tabuladores en espacios.
fn lines(text: &str) -> Vec<String> {
    text.lines().take(MAX_LINES).map(|l| l.replace('\t', "    ")).collect()
}

/// Los cambios sin confirmar de esas rutas.
pub fn diff(repo: &Repo, rels: &[String], cancel: &Cancel) -> Result<Vec<String>, String> {
    let look = repo.look(PATIENT).ok_or_else(no_answer)?;
    // Sin ninguna confirmación todavía, contra lo vacío.
    let head = if look.has_head() { "HEAD" } else { EMPTY_TREE };
    read(|| look.changes("diff", &[head]), rels, cancel).map(|t| lines(&t))
}

/// El árbol vacío de git, con el que se compara si aún no se ha confirmado nada.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// Quién cambió cada línea de un archivo.
pub fn blame(repo: &Repo, rel: &str, cancel: &Cancel) -> Result<Vec<String>, String> {
    let look = repo.look(PATIENT).ok_or_else(no_answer)?;
    let args: &[&str] = if repo.trusted { &["blame", "--date=short"] } else { &["blame", "--date=short", "--no-textconv"] };
    read(|| look.cmd(args), &[rel.to_string()], cancel).map(|t| lines(&t))
}

/// Una versión del historial.
#[derive(Debug, Clone, PartialEq)]
pub struct Version {
    pub hash: String,
    pub date: String,
    pub author: String,
    pub subject: String,
}

/// Ramas locales y de seguimiento remoto, con su referencia completa.
pub fn branches(repo: &Repo, cancel: &Cancel) -> Result<Vec<String>, String> {
    let look = repo.look(PATIENT).ok_or_else(no_answer)?;
    let args = ["for-each-ref", "--sort=refname", "--format=%(symref)%09%(refname)", "refs/heads", "refs/remotes"];
    let text = read(|| look.cmd(&args), &[], cancel)?;
    Ok(text.lines().filter_map(|line| line.strip_prefix('\t').map(str::to_owned)).collect())
}

/// Las últimas 500 versiones del repositorio o de esas rutas. `file`: es un solo archivo, y se le
/// sigue aunque haya cambiado de nombre.
pub fn log(repo: &Repo, rels: &[String], file: bool, cancel: &Cancel) -> Result<Vec<Version>, String> {
    log_at(repo, rels, file, None, cancel)
}

/// El historial de una rama sin cambiar el árbol de trabajo.
pub fn branch_log(repo: &Repo, branch: Option<&str>, cancel: &Cancel) -> Result<Vec<Version>, String> {
    log_at(repo, &[], false, branch, cancel)
}

fn log_at(repo: &Repo, rels: &[String], file: bool, branch: Option<&str>, cancel: &Cancel) -> Result<Vec<Version>, String> {
    let look = repo.look(PATIENT).ok_or_else(no_answer)?;
    let mut args = vec!["log", "--date=short", "--format=%h%x09%ad%x09%an%x09%s", "-n", "500"];
    if file {
        args.push("--follow");
    }
    if let Some(branch) = branch {
        args.extend(["--end-of-options", branch, "--"]);
    } else if !look.has_head() {
        return Ok(Vec::new());
    }
    let text = read(|| look.cmd(&args), rels, cancel)?;
    let version = |l: &str| {
        let mut p = l.splitn(4, '\t').map(str::to_string);
        Some(Version { hash: p.next()?, date: p.next()?, author: p.next()?, subject: p.next().unwrap_or_default() })
    };
    Ok(text.lines().filter_map(version).collect())
}

/// Lo que cambió en una versión (solo en esas rutas, si se dan).
pub fn show(repo: &Repo, hash: &str, rels: &[String], cancel: &Cancel) -> Result<Vec<String>, String> {
    let look = repo.look(PATIENT).ok_or_else(no_answer)?;
    let format = "--format=commit %H%nAuthor: %an <%ae>%nDate:   %ad%n%n    %s%n";
    read(|| look.changes("show", &["--stat", "--patch", "--diff-merges=first-parent", format, hash]), rels, cancel).map(|t| lines(&t))
}

/// Algo que puede entrar en la confirmación.
#[derive(Debug, Clone, PartialEq)]
pub struct CommitItem {
    pub path: String,
    /// Su nombre anterior, si se ha renombrado: también entra.
    pub old: Option<String>,
    /// nuevo, borrado, renombrado o modificado.
    pub what: String,
    pub checked: bool,
}

/// Todo lo que ha cambiado en el repositorio. Marcado, lo del índice; y si no hay nada en él, todo.
pub fn commit_items(repo: &Repo, cancel: &Cancel) -> Result<Vec<CommitItem>, String> {
    let look = repo.look(PATIENT).ok_or_else(no_answer)?;
    let text = read(|| look.status(&["--untracked-files=all"]), &[], cancel)?;
    let (_, entries) = parse_porcelain(text.as_bytes());
    let staged = |e: &StatusEntry| e.in_index() && !e.untracked();
    let any = entries.iter().any(staged);
    let item = |e: StatusEntry| {
        let what = if e.untracked() {
            tr("nuevo")
        } else if e.x == 'D' || e.y == 'D' {
            tr("borrado")
        } else if e.x == 'R' || e.y == 'R' {
            tr("renombrado")
        } else {
            tr("modificado")
        };
        CommitItem { checked: !any || staged(&e), what, path: e.path, old: e.old }
    };
    Ok(entries.into_iter().filter(|e| !e.ignored()).map(item).collect())
}

/// El mensaje de la última confirmación.
pub fn last_message(repo: &Repo) -> String {
    repo.look(ASK).map(|l| l.text(&["log", "-1", "--format=%B"]).trim_end().to_string()).unwrap_or_default()
}

/// Confirmar `files` (rutas relativas) con ese mensaje; `amend`: corrige la última confirmación.
pub fn commit_request(root: &Path, message: &str, amend: bool, files: &[String]) -> GitRequest {
    GitRequest::new(root, &["luna:commit", if amend { "amend" } else { "" }, message]).on(files)
}

// ---------------------------------------------------------------------------------------------
// Ejecución
// ---------------------------------------------------------------------------------------------

/// Una orden git de acción (prioridad normal, sin tope). `Err` con las últimas 12 líneas.
fn act(dir: &Path, args: &[String], cancel: &Cancel) -> Result<exec::Captured, String> {
    act_with(dir, args, None, cancel)
}

/// La misma sobre esas rutas, que son nombres y no patrones. Van por la entrada: pueden ser miles.
fn act_on(dir: &Path, args: &[&str], rels: &[String], cancel: &Cancel) -> Result<exec::Captured, String> {
    let mut args = strs(args);
    args.extend(strs(&["--pathspec-from-file=-", "--pathspec-file-nul"]));
    let list: Vec<String> = rels.iter().map(|r| format!(":(literal){r}")).collect();
    act_with(dir, &args, Some(list.join("\0").into_bytes()), cancel)
}

fn act_with(dir: &Path, args: &[String], input: Option<Vec<u8>>, cancel: &Cancel) -> Result<exec::Captured, String> {
    let mut c = git(dir, false);
    c.args(args);
    let out = exec::capture(c, input, None, Some(cancel)).map_err(|e| e.to_string())?;
    if out.ok() {
        Ok(out)
    } else if cancel.is_cancelled() {
        Err(tr("Cancelado."))
    } else {
        Err(failure_text(&out, 12))
    }
}

fn failure_text(out: &exec::Captured, n: usize) -> String {
    let e = exec::last_lines(&out.stderr_text(), n);
    if e.is_empty() {
        exec::last_lines(&out.stdout_text(), n)
    } else {
        e
    }
}

/// La orden sin las rutas, y las rutas, que van tras `--`.
fn split_paths(args: &[String]) -> (&[String], &[String]) {
    match args.iter().position(|a| a == "--") {
        Some(i) => (&args[..i], &args[i + 1..]),
        None => (args, &[]),
    }
}

/// Texto de éxito de cada acción (GIT-09, GIT-10, GIT-11, GIT-20).
fn success_text(args: &[String]) -> String {
    let (cmd, rels) = split_paths(args);
    let x = describe(rels);
    let has = |s: &str| cmd.iter().any(|a| a == s);
    let last = cmd.last().map(String::as_str).unwrap_or("");
    match cmd.first().map(String::as_str).unwrap_or("") {
        "add" => trf("Añadido al índice: %1", &[&x]),
        "restore" if has("--worktree") => {
            let hash = cmd.iter().find_map(|a| a.strip_prefix("--source=")).unwrap_or("");
            trf("«%1» restaurado a %2", &[rels.first().map(String::as_str).unwrap_or(""), hash])
        }
        "rm" => trf("Ya no se sigue: %1", &[&x]),
        "pull" => tr("Traídos los cambios"),
        "fetch" => tr("Remotos actualizados"),
        "switch" if has("-c") => trf("Creada la rama «%1»", &[last]),
        "switch" => trf("Ahora en la rama «%1»", &[last]),
        "stash" if has("pop") => tr("Cambios recuperados"),
        "stash" => tr("Cambios guardados aparte"),
        "init" => tr("Repositorio git creado"),
        _ => String::new(),
    }
}

/// Añade las entradas al `.gitignore` de la raíz (GIT-12).
fn add_to_gitignore(root: &Path, rels: &[String]) -> Result<(), String> {
    use std::io::Write;
    let path = root.join(".gitignore");
    let old = std::fs::read(&path).unwrap_or_default();
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| luna_platform::io_error_text(&e))?;
    let mut text = String::new();
    if !old.is_empty() && !old.ends_with(b"\n") {
        text.push('\n');
    }
    for r in rels {
        text.push('/');
        // Los corchetes, aquí, son un patrón; y el espacio del final no cuenta.
        for c in r.chars() {
            if matches!(c, '[' | ']') {
                text.push('\\');
            }
            text.push(c);
        }
        text.push('\n');
    }
    f.write_all(text.as_bytes()).map_err(|e| luna_platform::io_error_text(&e))
}

/// Saca esas rutas del índice. (`restore --staged` no sabe si aún no se ha confirmado nada.)
fn unstage(dir: &Path, rels: &[String], cancel: &Cancel) -> Result<exec::Captured, String> {
    act_on(dir, &["reset", "-q"], rels, cancel)
}

/// Ejecuta la orden (en un hilo de fondo). `Ok`: lo que se dice al acabar (GIT-08) o, en órdenes
/// sin texto propio, la salida de git. `Err`: las últimas 12 líneas de stderr (o de stdout si
/// stderr está vacío). Lo que necesita un repositorio de fiar no se lanza en otro.
pub fn run(req: &GitRequest, trust: &Trust, cancel: &Cancel) -> Result<String, String> {
    if !available() {
        return Err(tr("No se encuentra git."));
    }
    let dir = req.dir.as_path();
    if req.needs_trust() && !trust.has(dir) {
        return Err(tr("Antes tienes que decir que te fías de este repositorio."));
    }
    let look = Look { root: dir, off: None };
    let (cmd, rels) = split_paths(&req.args);
    let arg = |i: usize| cmd.get(i).map(String::as_str).unwrap_or("");
    match arg(0) {
        "" => Err(tr("Orden vacía.")),
        "luna:unstage" => {
            unstage(dir, rels, cancel)?;
            Ok(trf("Quitado del índice: %1", &[&describe(rels)]))
        }
        "luna:discard" => {
            // Lo confirmado vuelve a como estaba. Lo que es nuevo solo sale del índice: no hay
            // versión a la que volver, y git lo borraría del disco (FALLO-07).
            let p = pending(&look, rels, cancel)?;
            if !p.back.is_empty() {
                act_on(dir, &["restore", "--source=HEAD", "--staged", "--worktree"], &p.back, cancel)?;
            }
            if !p.new.is_empty() {
                unstage(dir, &p.new, cancel)?;
            }
            let x = describe(rels);
            Ok(if p.back.is_empty() && !p.new.is_empty() { trf("Quitado del índice: %1", &[&x]) } else { trf("Restaurado: %1", &[&x]) })
        }
        "luna:resolve" => {
            let mine = arg(1) != "theirs";
            act_on(dir, &["checkout", if mine { "--ours" } else { "--theirs" }], rels, cancel)?;
            act_on(dir, &["add"], rels, cancel)?;
            Ok(if mine { tr("Conflicto resuelto con tu versión") } else { tr("Conflicto resuelto con su versión") })
        }
        "luna:push" => {
            // GIT-13.
            match act(dir, &strs(&["push"]), cancel) {
                Ok(_) => Ok(tr("Cambios enviados")),
                Err(e) if e.contains("has no upstream branch") => {
                    let branch = look.text(&["branch", "--show-current"]).trim().to_string();
                    if branch.is_empty() {
                        return Err(e);
                    }
                    // Al remoto «origin» o, si se llama de otra forma, al que haya.
                    let remotes = look.text(&["remote"]);
                    let to = remotes.lines().find(|r| *r == "origin").or_else(|| remotes.lines().next()).unwrap_or("origin").to_string();
                    act(dir, &strs(&["push", "-u", &to, &branch]), cancel)?;
                    Ok(trf("Rama «%1» enviada", &[&branch]))
                }
                Err(e) => Err(e),
            }
        }
        "luna:ignore" => {
            add_to_gitignore(dir, rels)?;
            Ok(trf("Añadido a .gitignore: %1", &[&describe(rels)]))
        }
        "luna:commit" => {
            // GIT-17: [luna:commit, amend|"", mensaje, --, ficheros…]
            let mut args = vec!["commit", "-m", arg(2)];
            if arg(1) == "amend" {
                args.push("--amend");
            }
            if rels.is_empty() {
                act(dir, &strs(&args), cancel)?;
            } else {
                act_on(dir, &["add", "-A"], rels, cancel)?;
                // A mitad de una fusión git no deja confirmar solo una parte: va lo que hay en
                // el índice, con lo marcado.
                let joining = ["MERGE_HEAD", "CHERRY_PICK_HEAD"].iter().any(|h| !look.text(&["rev-parse", "-q", "--verify", h]).trim().is_empty());
                if joining {
                    act(dir, &strs(&args), cancel)?;
                } else {
                    act_on(dir, &args, rels, cancel)?;
                }
            }
            Ok(tr("Cambios confirmados"))
        }
        s if s.starts_with("luna:") => Err(tr("Orden desconocida.")),
        _ => {
            let args: Vec<&str> = cmd.iter().map(String::as_str).collect();
            let out = if rels.is_empty() { act(dir, cmd, cancel)? } else { act_on(dir, &args, rels, cancel)? };
            let t = success_text(&req.args);
            Ok(if t.is_empty() { exec::last_lines(&out.stdout_text(), 12) } else { t })
        }
    }
}

#[cfg(test)]
#[path = "git_tests.rs"]
mod traps;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lineas_de_rama() {
        assert_eq!(parse_branch("main...origin/main [ahead 1, behind 2]"), ("main".into(), 1, 2));
        assert_eq!(parse_branch("main"), ("main".into(), 0, 0));
        assert_eq!(parse_branch("No commits yet on trunk"), ("trunk".into(), 0, 0));
        assert_eq!(parse_branch("HEAD (no branch)").0, "sin rama");
        assert_eq!(parse_branch("dev...origin/dev [behind 3]"), ("dev".into(), 0, 3));
    }

    #[test]
    fn resumenes() {
        assert_eq!(summary("main", 1, 0, 3), "main ↑1  ·  3 cambios");
        assert_eq!(summary("main", 0, 0, 0), "main  ·  sin cambios");
        assert_eq!(summary("x", 0, 2, 1), "x ↓2  ·  1 cambio");
    }

    #[test]
    fn estado_y_marcas() {
        let out = b"## main\0 M a.txt\0R  sub/new.txt\0sub/old.txt\0?? nuevo/\0UU c.txt\0A  sub2/b.txt\0 D gone.txt\0?? otra/x/UU.txt\0";
        let (b, e) = parse_porcelain(out);
        assert_eq!(b.as_deref(), Some("main"));
        assert_eq!(e.len(), 7);
        assert_eq!(e[1].old.as_deref(), Some("sub/old.txt"));
        let dir = Path::new(r"C:\repo");
        let m = child_marks(dir, ".", &e);
        let k = |n: &str| luna_core::places::path_key(&dir.join(n));
        assert_eq!(m[&k("a.txt")], Mark::Modified);
        assert_eq!(m[&k("sub")], Mark::Dirty);
        assert_eq!(m[&k("nuevo")], Mark::Untracked);
        assert_eq!(m[&k("c.txt")], Mark::Conflict);
        assert_eq!(m[&k("sub2")], Mark::Dirty);
        assert_eq!(m[&k("gone.txt")], Mark::Deleted);
        assert_eq!(m[&k("otra")], Mark::Dirty);
        // Desde una subcarpeta.
        let m = child_marks(&dir.join("sub"), "sub", &e);
        assert_eq!(m.len(), 1);
        assert_eq!(m[&luna_core::places::path_key(&dir.join("sub").join("new.txt"))], Mark::Renamed);
    }

    #[test]
    #[cfg(windows)]
    fn rutas_relativas() {
        assert_eq!(rel_path(Path::new(r"C:\Repo"), Path::new(r"c:\repo\Sub\a.txt")).as_deref(), Some("Sub/a.txt"));
        assert_eq!(rel_path(Path::new(r"C:\Repo"), Path::new(r"C:\Repo")).as_deref(), Some("."));
        assert_eq!(rel_path(Path::new(r"C:\Repo"), Path::new(r"C:\Otro\a")), None);
        assert_eq!(find_root(Path::new(r"\\server\share\x")), None);
        let many: Vec<String> = (0..5000).map(|i| format!("carpeta/archivo {i}.txt")).collect();
        let parts = batches(&many);
        assert!(parts.len() > 3 && parts.iter().map(|p| p.len()).sum::<usize>() == 5000);
        assert!(batches(&[]).is_empty());
    }

    #[test]
    fn lo_que_se_dice() {
        let t = |a: &[&str], rels: &[&str]| success_text(&GitRequest::new(Path::new("C:/"), a).on(&strs(rels)).args);
        assert_eq!(t(&["add", "-A"], &["x/a.txt"]), "Añadido al índice: «a.txt»");
        assert_eq!(t(&["rm", "--cached"], &["a", "b"]), "Ya no se sigue: 2 elementos");
        assert_eq!(t(&["restore", "--source=abc", "--worktree"], &["x/a.txt"]), "«x/a.txt» restaurado a abc");
        assert_eq!(success_text(&strs(&["switch", "-c", "nueva"])), "Creada la rama «nueva»");
        assert_eq!(GitRequest::new(Path::new("C:/"), &["luna:push"]).sub, "push");
    }

    /// Entorno aislado: sin configuración global ni del sistema, con identidad de prueba.
    pub fn isolate() {
        static ONCE: OnceLock<()> = OnceLock::new();
        ONCE.get_or_init(|| {
            // Se queda para todo el proceso de pruebas (la carpeta temporal no se borra).
            let cfg = tempfile::tempdir().unwrap().keep().join("gitconfig-vacio");
            std::fs::write(&cfg, "").unwrap();
            std::env::set_var("GIT_CONFIG_GLOBAL", &cfg);
            std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
            for (k, v) in [("GIT_AUTHOR_NAME", "Prueba"), ("GIT_AUTHOR_EMAIL", "p@example.com"), ("GIT_COMMITTER_NAME", "Prueba"), ("GIT_COMMITTER_EMAIL", "p@example.com")] {
                std::env::set_var(k, v);
            }
        });
    }

    #[test]
    #[cfg(windows)]
    fn un_repositorio_de_verdad() {
        if !available() {
            eprintln!("git no está: se salta");
            return;
        }
        isolate();
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let no = Cancel::default();
        let repo = Repo { root: r.to_path_buf(), trusted: true };
        let trust = Trust { roots: vec![r.to_path_buf()], ..Default::default() };
        let run = |req: GitRequest| run(&req, &trust, &Cancel::default());
        let sh = |args: &[&str], rels: &[&str]| {
            let req = GitRequest::new(r, args);
            run(if rels.is_empty() { req } else { req.on(&strs(rels)) })
        };
        let write = |n: &str, s: &str| {
            std::fs::create_dir_all(r.join(n).parent().unwrap()).unwrap();
            std::fs::write(r.join(n), s).unwrap();
        };
        assert_eq!(sh(&["init", "-b", "main"], &[]).as_deref(), Ok("Repositorio git creado"));
        write("a.txt", "uno\n");
        write("sub2/y.txt", "y\n");
        // Aún sin confirmar nada: no hay historial, y los cambios son todo.
        assert_eq!(log(&repo, &[], false, &no), Ok(Vec::new()));
        let items = commit_items(&repo, &no).unwrap();
        assert!(items.len() == 2 && items.iter().all(|i| i.checked && i.what == "nuevo"), "{items:?}");
        assert_eq!(run(commit_request(r, "primero\n\n# con detalle", false, &strs(&["a.txt", "sub2/y.txt"]))).as_deref(), Ok("Cambios confirmados"));
        assert_eq!(last_message(&repo), "primero\n\n# con detalle");

        write("a.txt", "dos\n");
        write("sub2/y.txt", "z\n");
        write("sub/x.txt", "x\n");
        write("-raro.txt", "r\n");
        let st = status(r, &trust, &no).expect("es repositorio");
        assert_eq!(st.branch, "main");
        let k = |n: &str| luna_core::places::path_key(&r.join(n));
        assert_eq!(st.marks.get(&k("a.txt")), Some(&Mark::Modified));
        assert_eq!(st.marks.get(&k("sub")), Some(&Mark::Untracked));
        assert_eq!(st.marks.get(&k("sub2")), Some(&Mark::Dirty));
        assert_eq!(st.marks.get(&k("-raro.txt")), Some(&Mark::Untracked));
        assert_eq!(st.summary, "main  ·  4 cambios");
        // Desde la subcarpeta: solo lo de dentro.
        let st2 = status(&r.join("sub2"), &trust, &no).unwrap();
        assert_eq!(st2.summary, "main  ·  1 cambio");
        assert_eq!(st2.marks.get(&luna_core::places::path_key(&r.join("sub2").join("y.txt"))), Some(&Mark::Modified));
        assert!(diff(&repo, &strs(&["a.txt"]), &no).unwrap().iter().any(|l| l == "+dos"));

        // Un nombre que empieza por «-» va tras «--».
        assert_eq!(sh(&["add", "-A"], &["-raro.txt"]).as_deref(), Ok("Añadido al índice: «-raro.txt»"));
        assert_eq!(status(r, &trust, &no).unwrap().marks.get(&k("-raro.txt")), Some(&Mark::Added));
        // Con algo en el índice, solo eso va marcado.
        let marked: Vec<String> = commit_items(&repo, &no).unwrap().into_iter().filter(|i| i.checked).map(|i| i.path).collect();
        assert_eq!(marked, ["-raro.txt"]);

        assert!(sh(&["luna:ignore"], &["sub/"]).is_ok());
        assert_eq!(std::fs::read_to_string(r.join(".gitignore")).unwrap(), "/sub/\n");
        assert!(!status(r, &trust, &no).unwrap().marks.contains_key(&k("sub")));

        // Descartar los cambios de «a[1].txt» no toca a «a1.txt»: los corchetes son letras.
        write("a1.txt", "1\n");
        write("a[1].txt", "1\n");
        run(commit_request(r, "corchetes", false, &strs(&["a1.txt", "a[1].txt"]))).unwrap();
        write("a1.txt", "cambiado\n");
        write("a[1].txt", "cambiado\n");
        assert_eq!(sh(&["luna:discard"], &["a[1].txt"]).as_deref(), Ok("Restaurado: «a[1].txt»"));
        let read = |n: &str| std::fs::read_to_string(r.join(n)).unwrap().trim().to_string();
        assert_eq!((read("a1.txt").as_str(), read("a[1].txt").as_str()), ("cambiado", "1"));

        let info = menu_info(&repo, &strs(&["sub2/y.txt"]));
        assert!(info.sel.tree && !info.sel.untracked && info.sel.tracked());
        assert!(info.current == "main" && info.branches == ["main"] && !info.remotes && !info.stash);
        assert!(menu_info(&repo, &strs(&["sub/x.txt"])).sel.ignored);

        // El historial de un archivo, lo que cambió y volver a una versión.
        run(commit_request(r, "segundo", false, &strs(&["a.txt"]))).unwrap();
        let versions = log(&repo, &strs(&["a.txt"]), true, &no).unwrap();
        let subjects: Vec<&str> = versions.iter().map(|v| v.subject.as_str()).collect();
        assert_eq!(subjects, ["segundo", "primero"]);
        assert_eq!(versions[0].author, "Prueba");
        let text = show(&repo, &versions[0].hash, &strs(&["a.txt"]), &no).unwrap();
        assert!(text[0].starts_with("commit ") && text.iter().any(|l| l == "-uno"), "{text:?}");
        assert!(sh(&["restore", &format!("--source={}", versions[1].hash), "--worktree"], &["a.txt"]).unwrap().starts_with("«a.txt» restaurado a "));
        assert_eq!(read("a.txt"), "uno");
        assert!(blame(&repo, "sub2/y.txt", &no).unwrap().len() == 1);

        // Los ganchos del repositorio siguen pudiendo usar patrones.
        write(".git/hooks/pre-commit", "#!/bin/sh\ngit diff --cached --name-only -- '*.txt' > .git/vistos\n");
        write("gancho.txt", "g\n");
        run(commit_request(r, "con gancho", false, &strs(&["gancho.txt"]))).unwrap();
        assert_eq!(read(".git/vistos"), "gancho.txt");

        // Corregir la última, ramas, guardar aparte y recuperarlo.
        run(commit_request(r, "corregido", true, &[])).unwrap();
        assert_eq!(last_message(&repo), "corregido");
        assert_eq!(sh(&["switch", "-c", "nueva"], &[]).as_deref(), Ok("Creada la rama «nueva»"));
        assert_eq!(sh(&["stash", "push", "--include-untracked", "-m", "Luna"], &[]).as_deref(), Ok("Cambios guardados aparte"));
        assert_eq!(read("sub2/y.txt"), "y");
        assert!(menu_info(&repo, &[]).stash);
        assert_eq!(sh(&["stash", "pop"], &[]).as_deref(), Ok("Cambios recuperados"));
        assert_eq!(read("sub2/y.txt"), "z");

        // Enviar a otro repositorio: la rama aún no tiene con quién seguirse.
        let other = tempfile::tempdir().unwrap();
        run(GitRequest::new(other.path(), &["init", "--bare"])).unwrap();
        sh(&["remote", "add", "copia", &other.path().to_string_lossy()], &[]).unwrap();
        assert_eq!(sh(&["luna:push"], &[]).as_deref(), Ok("Rama «nueva» enviada"));
        assert!(menu_info(&repo, &[]).remotes);

        // Un conflicto, resuelto con cada versión.
        for (side, says, want) in [("ours", "Conflicto resuelto con tu versión", "mío"), ("theirs", "Conflicto resuelto con su versión", "suyo")] {
            write("choque.txt", "base\n");
            run(commit_request(r, "base", false, &strs(&["choque.txt"]))).unwrap();
            sh(&["switch", "-c", &format!("otra-{side}")], &[]).unwrap();
            write("choque.txt", "suyo\n");
            run(commit_request(r, "suyo", false, &strs(&["choque.txt"]))).unwrap();
            sh(&["switch", "nueva"], &[]).unwrap();
            write("choque.txt", "mío\n");
            run(commit_request(r, "mío", false, &strs(&["choque.txt"]))).unwrap();
            assert!(sh(&["merge", &format!("otra-{side}")], &[]).is_err());
            assert_eq!(status(r, &trust, &no).unwrap().marks.get(&k("choque.txt")), Some(&Mark::Conflict));
            assert!(menu_info(&repo, &strs(&["choque.txt"])).sel.conflict);
            assert_eq!(sh(&["luna:resolve", side], &["choque.txt"]).as_deref(), Ok(says));
            assert_eq!(read("choque.txt"), want);
            // Con la fusión a medias se confirma igual, desde su ventana.
            let files: Vec<String> = commit_items(&repo, &no).unwrap().into_iter().filter(|i| i.checked).map(|i| i.path).collect();
            let files = if files.is_empty() { strs(&["choque.txt"]) } else { files };
            assert_eq!(run(commit_request(r, "unido", false, &files)).as_deref(), Ok("Cambios confirmados"));
            assert_eq!(repo.look(ASK).unwrap().text(&["log", "-1", "--format=%P"]).split_whitespace().count(), 2);
            std::fs::remove_file(r.join("choque.txt")).unwrap();
            run(commit_request(r, "fuera", false, &strs(&["choque.txt"]))).unwrap();
        }

        // Error: últimas líneas de stderr.
        assert!(sh(&["switch", "no-existe"], &[]).is_err());
        assert!(status(&std::env::temp_dir().join("luna-no-existe-xyz"), &trust, &no).is_none());
    }
}
