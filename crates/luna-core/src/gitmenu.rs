//! The «Git» submenu (GIT-06 to 20): which entries there are for a
//! selection and for the repository, what git is asked for each, and how its
//! answers are read. No window: the texts and the commands.
//!
//! Every command is made by [`Repo::cmd`], so all of them carry what
//! `git.rs` explains. On top of that, as part H of REQUISITOS-RUST.md asks:
//! - paths are names, not patterns (`GIT_LITERAL_PATHSPECS=1`, FALLO-23),
//!   and always after `--`;
//! - «Descartar cambios» never deletes a file that was only added
//!   (FALLO-07): that one is taken out of the index and stays on disk;
//! - while a merge is being finished the whole index is committed
//!   (FALLO-33), and a rename commits the old name with the new;
//! - what opens the menu is asked with a limit of three seconds, from a
//!   thread that is not the window's (FALLO-37): [`inspect`] is one call.

use crate::git::{parse_lines, Line, Repo, QUERY_TIMEOUT};
use crate::i18n::{tr, Lang};
use crate::i18n_tools::fill;
use crate::proc::{self, Cmd};
use std::path::{Path, PathBuf};

/// GIT-06: a command of the menu: nobody is there to type in an editor, and
/// a path is a path.
fn menu_cmd<I: IntoIterator<Item = S>, S: AsRef<std::ffi::OsStr>>(repo: &Repo, args: I) -> Cmd {
    plain_cmd(repo, args).env("GIT_LITERAL_PATHSPECS", "1")
}

/// The same for the two commands that cannot be told that paths are names.
/// Tried with git 2.56: `check-ignore` refuses to run («pathspec magic not
/// supported»; it never reads its paths as patterns anyway), and `stash
/// push --include-untracked` saves the new files but leaves them in the
/// folder, so that `stash pop` then fails. Neither is given a pattern here.
fn plain_cmd<I: IntoIterator<Item = S>, S: AsRef<std::ffi::OsStr>>(repo: &Repo, args: I) -> Cmd {
    repo.cmd(args).env("GIT_EDITOR", "true")
}

fn with_paths(mut cmd: Cmd, paths: &[String]) -> Cmd {
    if !paths.is_empty() {
        cmd = cmd.arg("--").args(paths);
    }
    cmd
}

/// GIT-06: `path` as git wants it: from the root, with `/`. `None` for what
/// is not inside the repository.
pub fn relative(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    Some(if parts.is_empty() { ".".to_string() } else { parts.join("/") })
}

/// «X» in the texts: the name in angle quotes for one, «N elementos» for more.
pub fn what(paths: &[String], lang: Lang) -> String {
    match paths {
        [one] => format!("«{}»", one.rsplit('/').next().unwrap_or(one)),
        many => format!("{} {}", many.len(), tr(lang, "elementos")),
    }
}

/// What git knows about the selection (GIT-09).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// Something of it is not followed (`??`).
    pub untracked: bool,
    pub conflict: bool,
    /// Something of it is in the index (X is not a space).
    pub index: bool,
    /// Something of it changed on disk (Y is not a space).
    pub tree: bool,
    pub ignored: bool,
    /// Something of it is new in the index and was never committed: what
    /// «Descartar» must not delete (FALLO-07).
    pub added: bool,
}

impl Flags {
    pub fn tracked(&self) -> bool {
        !self.untracked && !self.ignored
    }
}

/// The state of the selection: `status --porcelain=v1 -z --untracked-files=all -- paths`.
pub fn selection_status_cmd(repo: &Repo, paths: &[String]) -> Cmd {
    with_paths(
        menu_cmd(repo, ["status", "--porcelain=v1", "-z", "--untracked-files=all", "--ignore-submodules=all"]),
        paths,
    )
}

/// Ignored when this ends with 0: `check-ignore -q -- paths`.
pub fn check_ignore_cmd(repo: &Repo, paths: &[String]) -> Cmd {
    with_paths(plain_cmd(repo, ["check-ignore", "-q"]), paths)
}

/// Reads the answer to [`selection_status_cmd`].
pub fn flags_of(lines: &[Line], ignored: bool) -> Flags {
    let mut f = Flags { ignored, ..Flags::default() };
    for l in lines {
        if (l.x, l.y) == (b'?', b'?') {
            f.untracked = true;
            continue;
        }
        if crate::git::Mark::of(l.x, l.y) == crate::git::Mark::Conflict {
            f.conflict = true;
        }
        f.index |= l.x != b' ';
        f.tree |= l.y != b' ';
        f.added |= l.x == b'A' && l.y != b'A';
    }
    f
}

/// What is known about the repository when the menu opens (GIT-10).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoInfo {
    pub remotes: Vec<String>,
    /// Empty on no branch.
    pub branch: String,
    pub branches: Vec<String>,
    pub has_stash: bool,
    pub lazygit: bool,
    /// A merge is waiting to be committed (FALLO-33).
    pub merging: bool,
}

/// The questions that fill a [`RepoInfo`], in the order of its fields.
pub fn info_cmds(repo: &Repo) -> [Cmd; 4] {
    [
        menu_cmd(repo, ["remote"]),
        menu_cmd(repo, ["branch", "--show-current"]),
        menu_cmd(repo, ["branch", "--format=%(refname:short)"]),
        menu_cmd(repo, ["stash", "list", "-n", "1"]),
    ]
}

fn lines_of(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
}

/// GIT-07: a question for the menu: three seconds at most; one that takes
/// longer is killed and counts as having said nothing.
pub fn query(cmd: &Cmd) -> proc::Output {
    match proc::run(cmd, None, Some(QUERY_TIMEOUT), None) {
        Ok(out) if !out.timed_out => out,
        _ => proc::Output::default(),
    }
}

/// Everything the menu needs, asked at once. **Never from the window's
/// thread** (FALLO-37): it is up to six questions of three seconds each.
pub fn inspect(repo: &Repo, selection: &[String]) -> (Flags, RepoInfo) {
    let flags = if selection.is_empty() {
        Flags::default()
    } else {
        let status = query(&selection_status_cmd(repo, selection));
        let ignored = query(&check_ignore_cmd(repo, selection)).code == Some(0);
        flags_of(&parse_lines(&status.stdout).1, ignored)
    };
    let [remotes, branch, branches, stash] = info_cmds(repo).map(|c| query(&c).stdout_text());
    let info = RepoInfo {
        remotes: lines_of(&remotes),
        branch: branch.trim().to_string(),
        branches: lines_of(&branches),
        has_stash: !stash.trim().is_empty(),
        lazygit: proc::find_program("lazygit").is_some(),
        merging: is_merging(&repo.root),
    };
    (flags, info)
}

/// FALLO-33: git leaves `MERGE_HEAD` in its folder while a merge waits.
pub fn is_merging(root: &Path) -> bool {
    root.join(".git").join("MERGE_HEAD").exists()
}

/// An entry of the submenu (GIT-09, GIT-10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    ViewChanges,
    Add,
    Unstage,
    Discard,
    ResolveOurs,
    ResolveTheirs,
    History,
    Blame,
    Ignore,
    Untrack,
    Separator,
    Commit,
    Pull,
    Push,
    Fetch,
    /// A submenu: the local branches and «Nueva rama…» (GIT-11).
    Branch,
    Stash,
    StashPop,
    RepoHistory,
    Lazygit,
}

/// GIT-09: the entries for the selection, in order, with the separator that
/// always closes them. `one_file`: exactly one item and it is not a folder.
pub fn selection_entries(f: Flags, one_file: bool) -> Vec<Entry> {
    let mut v = Vec::new();
    let mut add = |on: bool, e: Entry| {
        if on {
            v.push(e);
        }
    };
    add(f.tree || f.index, Entry::ViewChanges);
    add(f.untracked || f.tree || f.conflict, Entry::Add);
    add(f.index, Entry::Unstage);
    add((f.tree || f.index) && !f.conflict, Entry::Discard);
    add(f.conflict, Entry::ResolveOurs);
    add(f.conflict, Entry::ResolveTheirs);
    add(f.tracked(), Entry::History);
    add(f.tracked() && one_file, Entry::Blame);
    add(f.untracked, Entry::Ignore);
    add(f.tracked() && !f.tree && !f.index, Entry::Untrack);
    v.push(Entry::Separator);
    v
}

/// GIT-10: the entries for the repository, in order.
pub fn repo_entries(info: &RepoInfo) -> Vec<Entry> {
    let mut v = vec![Entry::Commit];
    if !info.remotes.is_empty() {
        v.extend([Entry::Pull, Entry::Push, Entry::Fetch]);
    }
    v.extend([Entry::Branch, Entry::Stash]);
    if info.has_stash {
        v.push(Entry::StashPop);
    }
    v.extend([Entry::Separator, Entry::RepoHistory]);
    if info.lazygit {
        v.push(Entry::Lazygit);
    }
    v
}

impl Entry {
    /// The text of the entry.
    pub fn label(self, info: &RepoInfo, lang: Lang) -> String {
        let es = match self {
            Entry::ViewChanges => "Ver cambios",
            Entry::Add => "Añadir al índice (git add)",
            Entry::Unstage => "Quitar del índice",
            Entry::Discard => "Descartar cambios (restaurar)…",
            Entry::ResolveOurs => "Resolver con mi versión",
            Entry::ResolveTheirs => "Resolver con la versión de ellos",
            Entry::History => "Historial…",
            Entry::Blame => "Quién cambió cada línea (blame)",
            Entry::Ignore => "Ignorar (añadir a .gitignore)",
            Entry::Untrack => "Dejar de seguir (sin borrarlo)",
            Entry::Separator => return String::new(),
            Entry::Commit => "Confirmar cambios (commit)…",
            Entry::Pull => "Traer cambios (pull)",
            Entry::Push => "Enviar cambios (push)",
            Entry::Fetch => "Actualizar remotos (fetch)",
            Entry::Branch if info.branch.is_empty() => "Rama",
            Entry::Branch => return fill(tr(lang, "Rama: %1"), &[&info.branch]),
            Entry::Stash => "Guardar cambios aparte (stash)",
            Entry::StashPop => "Recuperar lo guardado (stash pop)",
            Entry::RepoHistory => "Historial del repositorio…",
            Entry::Lazygit => "Abrir lazygit",
        };
        tr(lang, es).to_string()
    }

    /// Does git, to do this, run what the repository says (hooks, filters,
    /// the commands of its remotes)? Then the window asks first, once, in a
    /// repository it was not told to trust (see `git::Trust`). What only
    /// shows is safe anywhere. For `Branch` the question comes on choosing
    /// a branch, not on opening the list.
    pub fn needs_trust(self) -> bool {
        !matches!(
            self,
            Entry::ViewChanges | Entry::History | Entry::Blame | Entry::RepoHistory | Entry::Ignore | Entry::Separator
        )
    }
}

/// One thing the menu has git do: the steps, each run if the one before
/// went well, and what the status bar says at the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub steps: Vec<Cmd>,
    pub done: String,
}

fn action(steps: Vec<Cmd>, done: String) -> Action {
    Action { steps, done }
}

/// GIT-09.1: «Cambios en X» shows `diff HEAD -- paths`. The repository's
/// own programs for comparing are not used.
pub fn diff_cmd(repo: &Repo, paths: &[String]) -> Cmd {
    with_paths(menu_cmd(repo, ["diff", "--no-ext-diff", "--no-textconv", "HEAD"]), paths)
}

/// GIT-09.8: «Autoría de «ruta»» shows `blame --date=short -- path`.
pub fn blame_cmd(repo: &Repo, path: &str) -> Cmd {
    with_paths(menu_cmd(repo, ["blame", "--no-textconv", "--date=short"]), &[path.to_string()])
}

/// The titles of the two text windows (GIT-09) and what an empty one says (GIT-19).
pub fn diff_title(paths: &[String], lang: Lang) -> String {
    fill(tr(lang, "Cambios en %1"), &[&what(paths, lang)])
}

pub fn blame_title(path: &str, lang: Lang) -> String {
    fill(tr(lang, "Autoría de «%1»"), &[path])
}

pub fn no_changes_text(lang: Lang) -> &'static str {
    tr(lang, "No hay cambios.")
}

/// GIT-09.2: `add -A -- paths`.
pub fn add(repo: &Repo, paths: &[String], lang: Lang) -> Action {
    action(
        vec![with_paths(menu_cmd(repo, ["add", "-A"]), paths)],
        fill(tr(lang, "Añadido al índice: %1"), &[&what(paths, lang)]),
    )
}

/// GIT-09.3: `restore --staged -- paths`.
pub fn unstage(repo: &Repo, paths: &[String], lang: Lang) -> Action {
    action(
        vec![with_paths(menu_cmd(repo, ["restore", "--staged"]), paths)],
        fill(tr(lang, "Quitado del índice: %1"), &[&what(paths, lang)]),
    )
}

/// GIT-18: what «Descartar cambios» asks first. When something of the
/// selection was only added, that it stays on disk is said too (FALLO-07).
pub fn discard_question(paths: &[String], added: bool, lang: Lang) -> (String, String) {
    let mut q = fill(
        tr(lang, "¿Volver %1 a la última versión confirmada? Los cambios sin confirmar se pierden."),
        &[&what(paths, lang)],
    );
    if added {
        q.push_str("\n\n");
        q.push_str(tr(lang, "Lo que es nuevo y nunca se confirmó no se borra: solo sale del índice."));
    }
    (tr(lang, "Descartar cambios").to_string(), q)
}

/// GIT-09.4, FALLO-07: `lines` is the state of the selection. What is in
/// HEAD goes back to it (`restore --source=HEAD --staged --worktree`); what
/// was only added is not in HEAD, and restoring it would delete the file:
/// it is only taken out of the index.
pub fn discard(repo: &Repo, lines: &[Line], lang: Lang) -> Action {
    let is_added = |l: &&Line| l.x == b'A' && l.y != b'A';
    let new: Vec<String> = lines.iter().filter(is_added).map(|l| l.path.clone()).collect();
    let mut old: Vec<String> = Vec::new();
    for l in lines.iter().filter(|l| !is_added(l) && (l.x, l.y) != (b'?', b'?')) {
        // A rename goes back whole: the new name away and the old one back.
        old.push(l.path.clone());
        old.extend(l.old_path.clone());
    }
    let mut steps = Vec::new();
    if !old.is_empty() {
        steps.push(with_paths(menu_cmd(repo, ["restore", "--source=HEAD", "--staged", "--worktree"]), &old));
    }
    if !new.is_empty() {
        steps.push(with_paths(menu_cmd(repo, ["restore", "--staged"]), &new));
    }
    let all: Vec<String> = lines.iter().filter(|l| (l.x, l.y) != (b'?', b'?')).map(|l| l.path.clone()).collect();
    action(steps, fill(tr(lang, "Restaurado: %1"), &[&what(&all, lang)]))
}

/// GIT-09.5 and 6: `checkout --ours|--theirs -- paths`, then `add -- paths`.
pub fn resolve(repo: &Repo, paths: &[String], ours: bool, lang: Lang) -> Action {
    let side = if ours { "--ours" } else { "--theirs" };
    let done = if ours {
        "Conflicto resuelto con tu versión"
    } else {
        "Conflicto resuelto con su versión"
    };
    action(
        vec![
            with_paths(menu_cmd(repo, ["checkout", side]), paths),
            with_paths(menu_cmd(repo, ["add"]), paths),
        ],
        tr(lang, done).to_string(),
    )
}

/// GIT-09.10: `rm -r --cached --quiet -- paths`.
pub fn untrack(repo: &Repo, paths: &[String], lang: Lang) -> Action {
    action(
        vec![with_paths(menu_cmd(repo, ["rm", "-r", "--cached", "--quiet"]), paths)],
        fill(tr(lang, "Ya no se sigue: %1"), &[&what(paths, lang)]),
    )
}

/// GIT-12: `.gitignore` with a line per item added at its end: `/path`
/// from the root, with a `/` after a folder. A file that did not end in a
/// new line gets one first. What a pattern would take for a wildcard is
/// escaped, so that the line names that item and no other.
pub fn gitignore_with(existing: &str, items: &[(String, bool)]) -> String {
    let mut text = existing.to_string();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    for (path, is_dir) in items {
        text.push('/');
        let trimmed = path.trim_end_matches(' ');
        for c in trimmed.chars() {
            if matches!(c, '\\' | '*' | '?' | '[') {
                text.push('\\');
            }
            text.push(c);
        }
        // Spaces at the end of a line are dropped by git unless escaped.
        for _ in trimmed.len()..path.len() {
            text.push_str("\\ ");
        }
        if *is_dir {
            text.push('/');
        }
        text.push('\n');
    }
    text
}

/// GIT-09.9, GIT-12: writes it. `None` when the file could not be written:
/// then nothing happens and nothing is said.
pub fn ignore(root: &Path, items: &[(String, bool)], lang: Lang) -> Option<String> {
    let file = root.join(".gitignore");
    let existing = match std::fs::read(&file) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return None,
    };
    std::fs::write(&file, gitignore_with(&existing, items)).ok()?;
    let paths: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
    Some(fill(tr(lang, "Añadido a .gitignore: %1"), &[&what(&paths, lang)]))
}

/// GIT-10.2: `pull --ff-only`.
pub fn pull(repo: &Repo, lang: Lang) -> Action {
    action(vec![menu_cmd(repo, ["pull", "--ff-only"])], tr(lang, "Traídos los cambios").to_string())
}

/// GIT-10.3, GIT-13: `push`.
pub fn push(repo: &Repo, lang: Lang) -> Action {
    action(vec![menu_cmd(repo, ["push"])], tr(lang, "Cambios enviados").to_string())
}

/// GIT-13: when `push` failed because the branch has nowhere to go yet,
/// the second try: `push -u <remote> <branch>`. `None` when it failed for
/// another reason, or on no branch. The remote is `origin` when there is
/// one of that name, else the first there is (Luna 1.5.1 said `origin`
/// whatever the remote was called).
pub fn push_upstream(repo: &Repo, stderr: &str, info: &RepoInfo, lang: Lang) -> Option<Action> {
    if !stderr.contains("has no upstream branch") || info.branch.is_empty() {
        return None;
    }
    let remote = info.remotes.iter().find(|r| *r == "origin").or(info.remotes.first())?;
    Some(action(
        vec![menu_cmd(repo, ["push", "-u", remote, &info.branch])],
        fill(tr(lang, "Rama «%1» enviada"), &[&info.branch]),
    ))
}

/// GIT-10.4: `fetch --all --prune`.
pub fn fetch(repo: &Repo, lang: Lang) -> Action {
    action(
        vec![menu_cmd(repo, ["fetch", "--all", "--prune"])],
        tr(lang, "Remotos actualizados").to_string(),
    )
}

/// GIT-10.6: `stash push --include-untracked -m Luna`.
pub fn stash(repo: &Repo, lang: Lang) -> Action {
    action(
        vec![plain_cmd(repo, ["stash", "push", "--include-untracked", "-m", "Luna"])],
        tr(lang, "Cambios guardados aparte").to_string(),
    )
}

/// GIT-10.7: `stash pop`.
pub fn stash_pop(repo: &Repo, lang: Lang) -> Action {
    action(vec![plain_cmd(repo, ["stash", "pop"])], tr(lang, "Cambios recuperados").to_string())
}

/// GIT-11: `switch <branch>`, for a branch of the list git gave.
pub fn switch(repo: &Repo, branch: &str, lang: Lang) -> Action {
    action(vec![menu_cmd(repo, ["switch", branch])], fill(tr(lang, "Ahora en la rama «%1»"), &[branch]))
}

/// GIT-11: «Nueva rama…» asks «Nombre de la rama:»; the name is trimmed and
/// an empty one does nothing (`None`). `switch -c <name>`.
pub fn new_branch(repo: &Repo, typed: &str, lang: Lang) -> Option<Action> {
    let name = typed.trim();
    // A branch cannot start with a dash, and git would read it as an option.
    if name.is_empty() || name.starts_with('-') {
        return None;
    }
    Some(action(
        vec![menu_cmd(repo, ["switch", "-c", name])],
        fill(tr(lang, "Creada la rama «%1»"), &[name]),
    ))
}

pub fn new_branch_question(lang: Lang) -> &'static str {
    tr(lang, "Nombre de la rama:")
}

/// GIT-20: outside any repository, «Crear repositorio git aquí».
pub fn init(dir: &Path, lang: Lang) -> Action {
    action(vec![Repo::new(dir).cmd(["init"])], tr(lang, "Repositorio git creado").to_string())
}

/// GIT-10.9: lazygit in a terminal, in the folder shown. `terminal` is the
/// setting `terminal/command`; empty means `xdg-terminal-exec`.
pub fn lazygit_cmd(terminal: &str, dir: &Path) -> Option<Cmd> {
    let mut words = proc::split_words(if terminal.trim().is_empty() { "xdg-terminal-exec" } else { terminal });
    if words.is_empty() {
        return None;
    }
    let program = words.remove(0);
    Some(Cmd::new(program).args(words).arg("lazygit").dir(dir))
}

/// A row of the history (GIT-14).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogRow {
    pub hash: String,
    pub date: String,
    pub author: String,
    pub subject: String,
}

/// GIT-14: the last 500 versions, of the repository or of `paths`;
/// `--follow` when it is one file, to go on past its renames.
pub fn log_cmd(repo: &Repo, paths: &[String], one_file: bool) -> Cmd {
    let mut c = menu_cmd(repo, ["log", "--date=short", "--format=%h%x09%ad%x09%an%x09%s", "-n", "500"]);
    if one_file && paths.len() == 1 {
        c = c.arg("--follow");
    }
    with_paths(c, paths)
}

/// Reads the answer to [`log_cmd`]: four columns parted by tabs.
pub fn parse_log(output: &str) -> Vec<LogRow> {
    output
        .lines()
        .filter_map(|line| {
            let mut cols = line.splitn(4, '\t');
            Some(LogRow {
                hash: cols.next().filter(|h| !h.is_empty())?.to_string(),
                date: cols.next()?.to_string(),
                author: cols.next()?.to_string(),
                subject: cols.next().unwrap_or_default().to_string(),
            })
        })
        .collect()
}

/// A version as git abbreviates it: letters of a hash and nothing else, so
/// that it can never be read as an option.
fn is_hash(text: &str) -> bool {
    (4..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// GIT-14: what the lower half shows of the version chosen.
pub fn show_cmd(repo: &Repo, hash: &str, paths: &[String]) -> Option<Cmd> {
    if !is_hash(hash) {
        return None;
    }
    let c = menu_cmd(
        repo,
        [
            "show",
            "--no-ext-diff",
            "--no-textconv",
            "--stat",
            "--patch",
            "--format=commit %H%nAuthor: %an <%ae>%nDate:   %ad%n%n    %s%n",
            hash,
        ],
    );
    Some(with_paths(c, paths))
}

/// GIT-14: the title of the window.
pub fn history_title(paths: &[String], lang: Lang) -> String {
    if paths.is_empty() {
        tr(lang, "Historial del repositorio").to_string()
    } else {
        fill(tr(lang, "Historial de %1"), &[&paths.join(", ")])
    }
}

/// GIT-15: «Restaurar esta versión…»: the question, and
/// `restore --source=<hash> --worktree -- path`. The index is not touched.
pub fn restore_version(repo: &Repo, row: &LogRow, path: &str, lang: Lang) -> Option<(String, Action)> {
    if !is_hash(&row.hash) {
        return None;
    }
    let question = fill(
        tr(
            lang,
            "¿Volver «%1» a como estaba en %2 («%3»)? Los cambios sin confirmar del archivo se pierden.",
        ),
        &[path, &row.hash, &row.subject],
    );
    let source = format!("--source={}", row.hash);
    let step = with_paths(menu_cmd(repo, ["restore", source.as_str(), "--worktree"]), &[path.to_string()]);
    Some((question, action(vec![step], fill(tr(lang, "«%1» restaurado a %2"), &[path, &row.hash]))))
}

/// What a file is in the list of «Confirmar cambios» (GIT-16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    New,
    Deleted,
    Renamed,
    Modified,
}

/// A row of that list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitFile {
    pub path: String,
    /// In a rename, the name it had: committed with the new one.
    pub old_path: Option<String>,
    pub change: Change,
    /// It is already in the index.
    pub staged: bool,
    /// Ticked when the dialog opens.
    pub ticked: bool,
}

impl CommitFile {
    /// «ruta   (nuevo)».
    pub fn label(&self, lang: Lang) -> String {
        let word = match self.change {
            Change::New => "nuevo",
            Change::Deleted => "borrado",
            Change::Renamed => "renombrado",
            Change::Modified => "modificado",
        };
        format!("{}   ({})", self.path, tr(lang, word))
    }
}

/// GIT-16: everything that changed in the whole repository.
pub fn commit_list_cmd(repo: &Repo) -> Cmd {
    menu_cmd(repo, ["status", "--porcelain=v1", "-z", "--untracked-files=all", "--ignore-submodules=all"])
}

/// GIT-16: the rows. If something is in the index, only that starts
/// ticked; if nothing is, everything does.
pub fn commit_files(lines: &[Line]) -> Vec<CommitFile> {
    let mut files: Vec<CommitFile> = lines
        .iter()
        .map(|l| {
            let pair = [l.x, l.y];
            let change = if pair == *b"??" {
                Change::New
            } else if pair.contains(&b'D') {
                Change::Deleted
            } else if pair.contains(&b'R') {
                Change::Renamed
            } else {
                Change::Modified
            };
            CommitFile {
                path: l.path.clone(),
                old_path: l.old_path.clone(),
                change,
                staged: l.x != b' ' && l.x != b'?',
                ticked: false,
            }
        })
        .collect();
    let any_staged = files.iter().any(|f| f.staged);
    for f in &mut files {
        f.ticked = f.staged || !any_staged;
    }
    files
}

/// GIT-16: what is over the list.
pub fn commit_heading(files: &[CommitFile], lang: Lang) -> &'static str {
    if files.is_empty() {
        tr(lang, "No hay nada que confirmar.")
    } else {
        tr(lang, "Archivos que entran en la confirmación:")
    }
}

/// GIT-16: the message of the last commit, to start «amend» from.
pub fn last_message_cmd(repo: &Repo) -> Cmd {
    menu_cmd(repo, ["log", "-1", "--format=%B"])
}

/// What pressing «Confirmar» comes to (GIT-17).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Commit {
    /// A notice, and the dialog stays open.
    NoMessage(String),
    /// Nothing ticked and no amend: the dialog closes and nothing is done.
    Nothing,
    Run(Action),
}

/// GIT-17: `add -A -- files`, then `commit -m message [--amend] [-- files]`:
/// only what is ticked, whether it was in the index or not. An amend with
/// nothing ticked commits the index as it is. While a merge waits git takes
/// no list of files, and the whole index is committed (FALLO-33).
pub fn commit(repo: &Repo, message: &str, amend: bool, ticked: &[CommitFile], merging: bool, lang: Lang) -> Commit {
    if message.trim().is_empty() {
        return Commit::NoMessage(tr(lang, "Escribe un mensaje que explique los cambios.").to_string());
    }
    if ticked.is_empty() && !amend && !merging {
        return Commit::Nothing;
    }
    // The old name of a rename goes with the new, or the commit would have
    // the file twice.
    let paths: Vec<String> = ticked.iter().flat_map(|f| std::iter::once(f.path.clone()).chain(f.old_path.clone())).collect();
    let mut steps = Vec::new();
    if !paths.is_empty() {
        steps.push(with_paths(menu_cmd(repo, ["add", "-A"]), &paths));
    }
    let mut c = menu_cmd(repo, ["commit", "-m", message]);
    if amend {
        c = c.arg("--amend");
    }
    steps.push(if merging { c } else { with_paths(c, &paths) });
    Commit::Run(action(steps, tr(lang, "Cambios confirmados").to_string()))
}

/// The word after `git` in a command: what the status bar names (GIT-08).
pub fn subcommand(cmd: &Cmd) -> String {
    let argv = cmd.argv();
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "-C" | "-c" => i += 2,
            a if a.starts_with('-') => i += 1,
            a => return a.to_string(),
        }
    }
    String::new()
}

/// GIT-08: «git commit…» while it runs.
pub fn running_text(cmd: &Cmd) -> String {
    format!("git {}…", subcommand(cmd))
}

/// GIT-08: «git commit falló», and for the notice called «Git» the last
/// lines of what it wrote as errors (or of its output, when it wrote none):
/// 12, or 6 for a step before the last (`add` before `commit`, `checkout`
/// before `add`).
pub fn failed_text(cmd: &Cmd, out: &proc::Output, last_step: bool, lang: Lang) -> (String, String) {
    let said = if out.stderr_text().trim().is_empty() {
        out.stdout_text()
    } else {
        out.stderr_text()
    };
    (
        fill(tr(lang, "git %1 falló"), &[&subcommand(cmd)]),
        proc::last_lines(&said, if last_step { 12 } else { 6 }),
    )
}

/// Runs an [`Action`] to its end: each step if the one before went well.
/// The line for the status bar, or the two texts of [`failed_text`]. Meant
/// for a thread of its own: an action has no time limit (GIT-07).
pub fn run(action: &Action, lang: Lang) -> Result<String, (String, String)> {
    for (i, step) in action.steps.iter().enumerate() {
        let last = i + 1 == action.steps.len();
        match proc::run(step, None, None, None) {
            Ok(out) if out.ok() => {}
            Ok(out) => return Err(failed_text(step, &out, last, lang)),
            Err(proc::RunError::Missing(p)) => {
                return Err((
                    fill(tr(lang, "git %1 falló"), &[&subcommand(step)]),
                    fill(tr(lang, "Falta el programa «%1»."), &[&p]),
                ))
            }
            Err(proc::RunError::Io(e)) => return Err((fill(tr(lang, "git %1 falló"), &[&subcommand(step)]), e)),
        }
    }
    Ok(action.done.clone())
}

/// How a line of a diff is painted (GIT-19).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// `+++`, `---`, `diff `, `commit `: bold, colour 3 of the terminal's palette.
    Header,
    /// `+`: colour 2.
    Added,
    /// `-`: colour 1.
    Removed,
    /// `@@`: colour 6.
    Hunk,
    Plain,
}

impl LineKind {
    /// GIT-19: of what colour: the number in the theme's ANSI palette, and
    /// the colour used when the theme has none.
    pub fn colour(self) -> Option<(usize, &'static str)> {
        match self {
            LineKind::Header => Some((3, "#fbc02d")),
            LineKind::Added => Some((2, "#4caf50")),
            LineKind::Removed => Some((1, "#e53935")),
            LineKind::Hunk => Some((6, "#26a69a")),
            LineKind::Plain => None,
        }
    }
}

/// GIT-19: the headers first: `+++` is not an added line.
pub fn line_kind(line: &str) -> LineKind {
    if line.starts_with("+++") || line.starts_with("---") || line.starts_with("diff ") || line.starts_with("commit ") {
        LineKind::Header
    } else if line.starts_with('+') {
        LineKind::Added
    } else if line.starts_with('-') {
        LineKind::Removed
    } else if line.starts_with("@@") {
        LineKind::Hunk
    } else {
        LineKind::Plain
    }
}

/// The paths of a selection as git wants them; what is outside the
/// repository is left out.
pub fn relative_all(root: &Path, paths: &[PathBuf]) -> Vec<String> {
    paths.iter().filter_map(|p| relative(root, p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::TestRepo;
    use std::fs;

    fn repo() -> Repo {
        Repo::new(Path::new("/r"))
    }

    /// The arguments after what every command starts with.
    fn tail(c: &Cmd) -> Vec<String> {
        let argv = c.argv();
        let at = argv.iter().position(|a| a.starts_with("core.hooksPath=")).expect("hardened") + 1;
        argv[at..].to_vec()
    }

    fn v(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn line(xy: &str, path: &str) -> Line {
        Line {
            x: xy.as_bytes()[0],
            y: xy.as_bytes()[1],
            path: path.to_string(),
            old_path: None,
        }
    }

    #[test]
    fn git_06_every_command_of_the_menu() {
        let r = repo();
        let all = [
            selection_status_cmd(&r, &v(&["a"])),
            check_ignore_cmd(&r, &v(&["a"])),
            diff_cmd(&r, &v(&["a"])),
            blame_cmd(&r, "a"),
            log_cmd(&r, &[], false),
            commit_list_cmd(&r),
            last_message_cmd(&r),
        ];
        let actions = [
            add(&r, &v(&["a"]), Lang::Es),
            pull(&r, Lang::Es),
            push(&r, Lang::Es),
            fetch(&r, Lang::Es),
            stash(&r, Lang::Es),
            switch(&r, "x", Lang::Es),
        ];
        for c in all.iter().chain(info_cmds(&r).iter()).chain(actions.iter().flat_map(|a| a.steps.iter())) {
            assert_eq!(c.program, "git");
            assert_eq!(
                &c.argv()[..5],
                ["-C", "/r", "--no-pager", "-c", "core.fsmonitor=false"],
                "from the root, and hardened"
            );
            for (k, val) in [("LC_ALL", "C"), ("GIT_TERMINAL_PROMPT", "0"), ("GIT_EDITOR", "true")] {
                assert!(c.env.contains(&(k.to_string(), val.to_string())), "{k} in {:?}", c.argv());
            }
            // FALLO-23: a path is a name, not a pattern — but for the two
            // commands that break when told so (see `plain_cmd`).
            let literal = c.env.contains(&("GIT_LITERAL_PATHSPECS".to_string(), "1".to_string()));
            let has = |word: &str| c.argv().iter().any(|a| a == word);
            let plain = has("check-ignore") || (has("stash") && (has("push") || has("pop")));
            assert_eq!(literal, !plain, "{:?}", c.argv());
            assert!(!c.low_priority);
        }
        // Paths from the root, with `/`, and after `--`.
        assert_eq!(relative(Path::new("/r"), Path::new("/r/src/a b.rs")).as_deref(), Some("src/a b.rs"));
        assert_eq!(relative(Path::new("/r"), Path::new("/r")).as_deref(), Some("."));
        assert_eq!(relative(Path::new("/r"), Path::new("/otra/x")), None);
        assert_eq!(
            relative_all(Path::new("/r"), &[PathBuf::from("/r/a"), PathBuf::from("/x"), PathBuf::from("/r/b/c")]),
            ["a", "b/c"]
        );
        assert_eq!(tail(&add(&r, &v(&["-rf", "*.txt"]), Lang::Es).steps[0]), ["add", "-A", "--", "-rf", "*.txt"]);
        assert_eq!(what(&v(&["src/a.rs"]), Lang::Es), "«a.rs»");
        assert_eq!(what(&v(&["a", "b"]), Lang::Es), "2 elementos");
        assert_eq!(QUERY_TIMEOUT, std::time::Duration::from_secs(3));
    }

    #[test]
    fn git_09_entries_for_the_selection() {
        use Entry::*;
        let f = |lines: &[Line], ignored| flags_of(lines, ignored);
        // Followed and untouched.
        assert_eq!(selection_entries(f(&[], false), true), [History, Blame, Untrack, Separator]);
        assert_eq!(selection_entries(f(&[], false), false), [History, Untrack, Separator]);
        // Changed on disk.
        assert_eq!(
            selection_entries(f(&[line(" M", "a")], false), true),
            [ViewChanges, Add, Discard, History, Blame, Separator]
        );
        // In the index.
        assert_eq!(
            selection_entries(f(&[line("M ", "a")], false), true),
            [ViewChanges, Unstage, Discard, History, Blame, Separator]
        );
        // Both.
        assert_eq!(
            selection_entries(f(&[line("MM", "a")], false), true),
            [ViewChanges, Add, Unstage, Discard, History, Blame, Separator]
        );
        // Not followed.
        assert_eq!(selection_entries(f(&[line("??", "a")], false), true), [Add, Ignore, Separator]);
        // Ignored: nothing but the separator that always closes the block.
        assert_eq!(selection_entries(f(&[], true), true), [Separator]);
        // In conflict: no discarding.
        assert_eq!(
            selection_entries(f(&[line("UU", "a")], false), true),
            [ViewChanges, Add, Unstage, ResolveOurs, ResolveTheirs, History, Blame, Separator]
        );
        let flags = f(&[line("A ", "nuevo"), line(" M", "viejo")], false);
        assert!(flags.added && flags.index && flags.tree && flags.tracked() && !flags.conflict);
        assert!(!f(&[line("AA", "x")], false).added, "both added is a conflict, not a new file");

        let r = repo();
        assert_eq!(
            tail(&selection_status_cmd(&r, &v(&["a", "b"]))),
            [
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
                "--ignore-submodules=all",
                "--",
                "a",
                "b"
            ]
        );
        assert_eq!(tail(&check_ignore_cmd(&r, &v(&["a"]))), ["check-ignore", "-q", "--", "a"]);
        assert_eq!(tail(&diff_cmd(&r, &v(&["a"]))), ["diff", "--no-ext-diff", "--no-textconv", "HEAD", "--", "a"]);
        assert_eq!(tail(&blame_cmd(&r, "a")), ["blame", "--no-textconv", "--date=short", "--", "a"]);
        assert_eq!(diff_title(&v(&["src/a.rs"]), Lang::Es), "Cambios en «a.rs»");
        assert_eq!(blame_title("src/a.rs", Lang::Es), "Autoría de «src/a.rs»");
        let done = |a: Action| (a.steps.iter().map(tail).collect::<Vec<_>>(), a.done);
        assert_eq!(
            done(add(&r, &v(&["a"]), Lang::Es)),
            (vec![v(&["add", "-A", "--", "a"])], "Añadido al índice: «a»".into())
        );
        assert_eq!(
            done(unstage(&r, &v(&["a", "b"]), Lang::Es)),
            (vec![v(&["restore", "--staged", "--", "a", "b"])], "Quitado del índice: 2 elementos".into())
        );
        assert_eq!(
            done(resolve(&r, &v(&["a"]), true, Lang::Es)),
            (
                vec![v(&["checkout", "--ours", "--", "a"]), v(&["add", "--", "a"])],
                "Conflicto resuelto con tu versión".into()
            )
        );
        assert_eq!(
            done(resolve(&r, &v(&["a"]), false, Lang::Es)),
            (
                vec![v(&["checkout", "--theirs", "--", "a"]), v(&["add", "--", "a"])],
                "Conflicto resuelto con su versión".into()
            )
        );
        assert_eq!(
            done(untrack(&r, &v(&["a"]), Lang::Es)),
            (vec![v(&["rm", "-r", "--cached", "--quiet", "--", "a"])], "Ya no se sigue: «a»".into())
        );
        assert_eq!(Entry::Add.label(&RepoInfo::default(), Lang::Es), "Añadir al índice (git add)");
        assert_eq!(Entry::Discard.label(&RepoInfo::default(), Lang::En), "Discard changes (restore)…");
    }

    /// GIT-09.4, GIT-18 and FALLO-07.
    #[test]
    fn git_18_fallo_07_discard_never_deletes_a_new_file() {
        let r = repo();
        let a = discard(&r, &[line(" M", "viejo.txt"), line("A ", "nuevo.txt"), line("??", "suelto.txt")], Lang::Es);
        assert_eq!(
            a.steps.iter().map(tail).collect::<Vec<_>>(),
            [
                v(&["restore", "--source=HEAD", "--staged", "--worktree", "--", "viejo.txt"]),
                v(&["restore", "--staged", "--", "nuevo.txt"])
            ]
        );
        assert_eq!(a.done, "Restaurado: 2 elementos");
        let (title, question) = discard_question(&v(&["viejo.txt"]), false, Lang::Es);
        assert_eq!(
            (title.as_str(), question.as_str()),
            (
                "Descartar cambios",
                "¿Volver «viejo.txt» a la última versión confirmada? Los cambios sin confirmar se pierden."
            )
        );
        assert!(discard_question(&v(&["a", "b"]), true, Lang::Es)
            .1
            .ends_with("Lo que es nuevo y nunca se confirmó no se borra: solo sale del índice."));

        // And with a real git: the file that was only added is still there.
        let t = TestRepo::new("discard");
        t.write("viejo.txt", "uno\n");
        t.commit_all("uno");
        t.write("viejo.txt", "cambiado\n");
        t.write("nuevo.txt", "no me borres\n");
        t.git(&["add", "nuevo.txt"]);
        let real = Repo::new(&t.root);
        let paths = v(&["viejo.txt", "nuevo.txt"]);
        let lines = parse_lines(&t.run(&selection_status_cmd(&real, &paths)).stdout).1;
        assert_eq!(lines.len(), 2);
        for step in &discard(&real, &lines, Lang::Es).steps {
            let out = t.run(step);
            assert!(out.ok(), "{}", out.stderr_text());
        }
        assert_eq!(fs::read_to_string(t.root.join("viejo.txt")).unwrap(), "uno\n");
        assert_eq!(fs::read_to_string(t.root.join("nuevo.txt")).unwrap(), "no me borres\n");
        let after = parse_lines(&t.run(&selection_status_cmd(&real, &paths)).stdout).1;
        assert_eq!(
            after.iter().map(|l| (l.x, l.y, l.path.as_str())).collect::<Vec<_>>(),
            [(b'?', b'?', "nuevo.txt")]
        );
    }

    #[test]
    fn git_10_entries_for_the_repository() {
        use Entry::*;
        let bare = RepoInfo::default();
        assert_eq!(repo_entries(&bare), [Commit, Branch, Stash, Separator, RepoHistory]);
        let full = RepoInfo {
            remotes: v(&["origin"]),
            branch: "main".into(),
            branches: v(&["main", "otra"]),
            has_stash: true,
            lazygit: true,
            merging: false,
        };
        assert_eq!(
            repo_entries(&full),
            [Commit, Pull, Push, Fetch, Branch, Stash, StashPop, Separator, RepoHistory, Lazygit]
        );
        assert_eq!(Branch.label(&full, Lang::Es), "Rama: main");
        assert_eq!(Branch.label(&bare, Lang::Es), "Rama");
        assert_eq!(Commit.label(&full, Lang::Es), "Confirmar cambios (commit)…");
        let r = repo();
        let done = |a: Action| (tail(&a.steps[0]), a.done);
        assert_eq!(done(pull(&r, Lang::Es)), (v(&["pull", "--ff-only"]), "Traídos los cambios".into()));
        assert_eq!(done(push(&r, Lang::Es)), (v(&["push"]), "Cambios enviados".into()));
        assert_eq!(done(fetch(&r, Lang::Es)), (v(&["fetch", "--all", "--prune"]), "Remotos actualizados".into()));
        assert_eq!(
            done(stash(&r, Lang::Es)),
            (v(&["stash", "push", "--include-untracked", "-m", "Luna"]), "Cambios guardados aparte".into())
        );
        assert_eq!(done(stash_pop(&r, Lang::Es)), (v(&["stash", "pop"]), "Cambios recuperados".into()));
        let [remotes, current, branches, stashes] = info_cmds(&r);
        assert_eq!(tail(&remotes), ["remote"]);
        assert_eq!(tail(&current), ["branch", "--show-current"]);
        assert_eq!(tail(&branches), ["branch", "--format=%(refname:short)"]);
        assert_eq!(tail(&stashes), ["stash", "list", "-n", "1"]);
        // Lazygit in the terminal of the settings, in the folder shown.
        let c = lazygit_cmd("", Path::new("/r/sub")).unwrap();
        assert_eq!(
            (c.program.to_str(), c.argv(), c.dir.as_deref()),
            (Some("xdg-terminal-exec"), v(&["lazygit"]), Some(Path::new("/r/sub")))
        );
        let c = lazygit_cmd("kitty --title 'Mi git' -e", Path::new("/r")).unwrap();
        assert_eq!((c.program.to_str(), c.argv()), (Some("kitty"), v(&["--title", "Mi git", "-e", "lazygit"])));
        // What does things asks for trust first; what only shows does not.
        for e in [
            Add,
            Unstage,
            Discard,
            ResolveOurs,
            ResolveTheirs,
            Untrack,
            Commit,
            Pull,
            Push,
            Fetch,
            Branch,
            Stash,
            StashPop,
            Lazygit,
        ] {
            assert!(e.needs_trust(), "{e:?}");
        }
        for e in [ViewChanges, History, Blame, RepoHistory, Ignore] {
            assert!(!e.needs_trust(), "{e:?}");
        }
    }

    #[test]
    fn git_11_13_branches_and_push() {
        let r = repo();
        let a = switch(&r, "otra", Lang::Es);
        assert_eq!((tail(&a.steps[0]), a.done.as_str()), (v(&["switch", "otra"]), "Ahora en la rama «otra»"));
        let a = new_branch(&r, "  arreglo/123  ", Lang::Es).unwrap();
        assert_eq!(
            (tail(&a.steps[0]), a.done.as_str()),
            (v(&["switch", "-c", "arreglo/123"]), "Creada la rama «arreglo/123»")
        );
        assert_eq!(new_branch(&r, "   ", Lang::Es), None);
        assert_eq!(new_branch(&r, "--orphan", Lang::Es), None);
        assert_eq!(new_branch_question(Lang::Es), "Nombre de la rama:");
        // GIT-13: only for that failure, and only on a branch.
        let info = |remotes: &[&str], branch: &str| RepoInfo {
            remotes: v(remotes),
            branch: branch.into(),
            ..RepoInfo::default()
        };
        let said = "fatal: The current branch nueva has no upstream branch.\nTo push the current branch and set the remote as upstream, use\n";
        let a = push_upstream(&r, said, &info(&["origin"], "nueva"), Lang::Es).unwrap();
        assert_eq!(
            (tail(&a.steps[0]), a.done.as_str()),
            (v(&["push", "-u", "origin", "nueva"]), "Rama «nueva» enviada")
        );
        assert_eq!(push_upstream(&r, "fatal: unable to access", &info(&["origin"], "nueva"), Lang::Es), None);
        assert_eq!(push_upstream(&r, said, &info(&["origin"], ""), Lang::Es), None);
        // A remote that is not called `origin`.
        let a = push_upstream(&r, said, &info(&["forja", "copia"], "nueva"), Lang::Es).unwrap();
        assert_eq!(tail(&a.steps[0]), ["push", "-u", "forja", "nueva"]);
        let a = push_upstream(&r, said, &info(&["forja", "origin"], "nueva"), Lang::Es).unwrap();
        assert_eq!(tail(&a.steps[0]), ["push", "-u", "origin", "nueva"]);
    }

    #[test]
    fn git_12_gitignore() {
        let items = [("build".to_string(), true), ("notas/borrador.txt".to_string(), false)];
        assert_eq!(gitignore_with("", &items), "/build/\n/notas/borrador.txt\n");
        assert_eq!(gitignore_with("*.o\n", &items), "*.o\n/build/\n/notas/borrador.txt\n");
        // A file that did not end in a new line gets one first.
        assert_eq!(gitignore_with("*.o", &items[..1]), "*.o\n/build/\n");
        // FALLO-23: a name is a name, not a pattern.
        assert_eq!(
            gitignore_with("", &[("a*b[1]?.txt".to_string(), false), ("fin ".to_string(), false)]),
            "/a\\*b\\[1]\\?.txt\n/fin\\ \n"
        );

        let t = TestRepo::new("ignore");
        t.write("a.txt", "x\n");
        t.commit_all("uno");
        t.write("basura*.log", "x\n");
        t.write("basura1.log", "y\n");
        t.write("salida/x.o", "z\n");
        assert_eq!(
            ignore(&t.root, &[("basura*.log".into(), false), ("salida".into(), true)], Lang::Es).as_deref(),
            Some("Añadido a .gitignore: 2 elementos")
        );
        assert_eq!(fs::read_to_string(t.root.join(".gitignore")).unwrap(), "/basura\\*.log\n/salida/\n");
        // The one with the star is ignored; the one it would match as a pattern is not.
        let r = Repo::new(&t.root);
        assert_eq!(t.run(&check_ignore_cmd(&r, &v(&["basura*.log"]))).code, Some(0));
        assert_eq!(t.run(&check_ignore_cmd(&r, &v(&["salida/x.o"]))).code, Some(0));
        assert_eq!(t.run(&check_ignore_cmd(&r, &v(&["basura1.log"]))).code, Some(1));
        // Where it cannot be written, nothing happens.
        assert_eq!(ignore(&t.dir.join("no-existe"), &[("a".into(), false)], Lang::Es), None);
    }

    #[test]
    fn git_14_15_history() {
        let r = repo();
        assert_eq!(
            tail(&log_cmd(&r, &[], false)),
            ["log", "--date=short", "--format=%h%x09%ad%x09%an%x09%s", "-n", "500"]
        );
        assert_eq!(
            tail(&log_cmd(&r, &v(&["a.rs"]), true)),
            ["log", "--date=short", "--format=%h%x09%ad%x09%an%x09%s", "-n", "500", "--follow", "--", "a.rs"]
        );
        // A folder, or several: no `--follow`.
        assert!(!tail(&log_cmd(&r, &v(&["src"]), false)).contains(&"--follow".to_string()));
        assert!(!tail(&log_cmd(&r, &v(&["a", "b"]), true)).contains(&"--follow".to_string()));
        let rows = parse_log("1a2b3c4\t2026-01-02\tAna López\tArregla\tcon tabulador\nfe12ab0\t2025-12-31\tLuis\t\n\nroto\n");
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (rows[0].hash.as_str(), rows[0].date.as_str(), rows[0].author.as_str(), rows[0].subject.as_str()),
            ("1a2b3c4", "2026-01-02", "Ana López", "Arregla\tcon tabulador")
        );
        assert_eq!(rows[1].subject, "");
        assert_eq!(
            tail(&show_cmd(&r, "1a2b3c4", &v(&["a.rs"])).unwrap()),
            [
                "show",
                "--no-ext-diff",
                "--no-textconv",
                "--stat",
                "--patch",
                "--format=commit %H%nAuthor: %an <%ae>%nDate:   %ad%n%n    %s%n",
                "1a2b3c4",
                "--",
                "a.rs"
            ]
        );
        // What is not a hash is never handed to git as one.
        assert_eq!(show_cmd(&r, "--output=/tmp/x", &[]), None);
        assert_eq!(show_cmd(&r, "HEAD", &[]), None);
        assert_eq!(history_title(&[], Lang::Es), "Historial del repositorio");
        assert_eq!(history_title(&v(&["a.rs", "src/b.rs"]), Lang::Es), "Historial de a.rs, src/b.rs");
        // GIT-15.
        let (question, a) = restore_version(&r, &rows[0], "src/a.rs", Lang::Es).unwrap();
        assert_eq!(
            question,
            "¿Volver «src/a.rs» a como estaba en 1a2b3c4 («Arregla\tcon tabulador»)? Los cambios sin confirmar del archivo se pierden."
        );
        assert_eq!(
            (tail(&a.steps[0]), a.done.as_str()),
            (
                v(&["restore", "--source=1a2b3c4", "--worktree", "--", "src/a.rs"]),
                "«src/a.rs» restaurado a 1a2b3c4"
            )
        );
    }

    #[test]
    fn git_16_17_commit() {
        let lines = [
            line("??", "nuevo.txt"),
            line(" D", "borrado.txt"),
            Line {
                old_path: Some("antes.txt".into()),
                ..line("R ", "despues.txt")
            },
            line(" M", "cambiado.txt"),
            line("A ", "añadido.txt"),
        ];
        let files = commit_files(&lines);
        assert_eq!(
            files.iter().map(|f| f.label(Lang::Es)).collect::<Vec<_>>(),
            [
                "nuevo.txt   (nuevo)",
                "borrado.txt   (borrado)",
                "despues.txt   (renombrado)",
                "cambiado.txt   (modificado)",
                "añadido.txt   (modificado)"
            ]
        );
        // Something is in the index: only that is ticked.
        assert_eq!(files.iter().map(|f| f.ticked).collect::<Vec<_>>(), [false, false, true, false, true]);
        // Nothing is: everything.
        assert!(commit_files(&lines[..2]).iter().all(|f| f.ticked));
        assert_eq!(commit_heading(&files, Lang::Es), "Archivos que entran en la confirmación:");
        assert_eq!(commit_heading(&[], Lang::Es), "No hay nada que confirmar.");
        let r = repo();
        assert_eq!(
            tail(&commit_list_cmd(&r)),
            ["status", "--porcelain=v1", "-z", "--untracked-files=all", "--ignore-submodules=all"]
        );
        assert_eq!(tail(&last_message_cmd(&r)), ["log", "-1", "--format=%B"]);

        // GIT-17.
        assert_eq!(
            commit(&r, "  \n", false, &files, false, Lang::Es),
            Commit::NoMessage("Escribe un mensaje que explique los cambios.".into())
        );
        assert_eq!(commit(&r, "algo", false, &[], false, Lang::Es), Commit::Nothing);
        let steps = |c: Commit| match c {
            Commit::Run(a) => (a.steps.iter().map(tail).collect::<Vec<_>>(), a.done),
            other => panic!("{other:?}"),
        };
        let ticked: Vec<CommitFile> = files.iter().filter(|f| f.ticked).cloned().collect();
        // The old name of the rename goes too, or the commit would keep both.
        assert_eq!(
            steps(commit(&r, "Mensaje\n\ncon cuerpo", false, &ticked, false, Lang::Es)),
            (
                vec![
                    v(&["add", "-A", "--", "despues.txt", "antes.txt", "añadido.txt"]),
                    v(&["commit", "-m", "Mensaje\n\ncon cuerpo", "--", "despues.txt", "antes.txt", "añadido.txt"])
                ],
                "Cambios confirmados".into()
            )
        );
        // Amend with nothing ticked: no `add`, the index as it is.
        assert_eq!(steps(commit(&r, "m", true, &[], false, Lang::Es)).0, [v(&["commit", "-m", "m", "--amend"])]);
        assert_eq!(
            steps(commit(&r, "m", true, &ticked[1..], false, Lang::Es)).0[1],
            v(&["commit", "-m", "m", "--amend", "--", "añadido.txt"])
        );
        // FALLO-33: in a merge, no list of files.
        assert_eq!(
            steps(commit(&r, "fusión", false, &ticked[1..], true, Lang::Es)).0,
            [v(&["add", "-A", "--", "añadido.txt"]), v(&["commit", "-m", "fusión"])]
        );
        assert_eq!(steps(commit(&r, "fusión", false, &[], true, Lang::Es)).0, [v(&["commit", "-m", "fusión"])]);
    }

    #[test]
    fn git_08_19_what_is_said_and_shown() {
        let r = repo();
        let c = &commit_list_cmd(&r);
        assert_eq!(subcommand(c), "status");
        assert_eq!(running_text(&pull(&r, Lang::Es).steps[0]), "git pull…");
        let many: String = (1..=20).map(|i| format!("línea {i}\n")).collect();
        let out = proc::Output {
            code: Some(1),
            stderr: many.clone().into_bytes(),
            ..proc::Output::default()
        };
        let (status, notice) = failed_text(&pull(&r, Lang::Es).steps[0], &out, true, Lang::Es);
        assert_eq!(status, "git pull falló");
        assert_eq!(
            (notice.lines().count(), notice.lines().next(), notice.lines().last()),
            (12, Some("línea 9"), Some("línea 20"))
        );
        // A step before the last: six. And the output when there are no errors written.
        let out = proc::Output {
            code: Some(1),
            stdout: many.into_bytes(),
            ..proc::Output::default()
        };
        let (_, notice) = failed_text(c, &out, false, Lang::Es);
        assert_eq!((notice.lines().count(), notice.lines().next()), (6, Some("línea 15")));

        use LineKind::*;
        let kinds: Vec<LineKind> = [
            "diff --git a/x b/x",
            "--- a/x",
            "+++ b/x",
            "@@ -1 +1,2 @@",
            " igual",
            "+nueva",
            "-vieja",
            "commit 1a2b3c",
            "",
            "Author: Ana",
        ]
        .iter()
        .map(|l| line_kind(l))
        .collect();
        assert_eq!(kinds, [Header, Header, Header, Hunk, Plain, Added, Removed, Header, Plain, Plain]);
        assert_eq!(
            [Header, Added, Removed, Hunk].map(|k| k.colour().unwrap()),
            [(3, "#fbc02d"), (2, "#4caf50"), (1, "#e53935"), (6, "#26a69a")]
        );
        assert_eq!(Plain.colour(), None);
        assert_eq!(no_changes_text(Lang::Es), "No hay cambios.");
    }

    /// The menu against a real repository: what it finds, a commit of what
    /// is ticked only, a branch, the history, and a merge.
    #[test]
    fn git_menu_with_a_real_repository() {
        let t = TestRepo::new("menu");
        let r = Repo::new(&t.root);
        let ok = |cmd: &Cmd| {
            let out = t.run(cmd);
            assert!(out.ok(), "{:?}: {}", cmd.argv(), out.stderr_text());
            out
        };
        let run = |a: &Action| a.steps.iter().for_each(|s| drop(ok(s)));
        t.write("a.txt", "uno\n");
        t.write("b.txt", "uno\n");
        t.write("con*estrella.txt", "uno\n");
        t.commit_all("primero");

        // GIT-09: the flags of each kind of file.
        t.write("a.txt", "dos\n");
        t.write("suelto.txt", "x\n");
        t.write("otro.txt", "x\n");
        let flags = |path: &str| {
            let p = v(&[path]);
            let lines = parse_lines(&t.run(&selection_status_cmd(&r, &p)).stdout).1;
            flags_of(&lines, t.run(&check_ignore_cmd(&r, &p)).code == Some(0))
        };
        assert!(flags("a.txt").tree && !flags("a.txt").index && flags("a.txt").tracked());
        assert!(flags("suelto.txt").untracked);
        assert_eq!(flags("b.txt"), Flags::default());
        // FALLO-23: a name with a star is that file and no other.
        run(&add(&r, &v(&["con*estrella.txt"]), Lang::Es));
        assert!(!flags("suelto.txt").index);
        t.write("con*estrella.txt", "dos\n");
        t.write("conXestrella.txt", "x\n");
        run(&add(&r, &v(&["con*estrella.txt"]), Lang::Es));
        assert!(flags("con*estrella.txt").index && flags("conXestrella.txt").untracked);

        // GIT-16, GIT-17: only what is ticked is committed.
        let files = commit_files(&parse_lines(&ok(&commit_list_cmd(&r)).stdout).1);
        assert_eq!(
            files.iter().filter(|f| f.ticked).map(|f| f.path.as_str()).collect::<Vec<_>>(),
            ["con*estrella.txt"]
        );
        let pick: Vec<CommitFile> = files.iter().filter(|f| f.path == "a.txt").cloned().collect();
        let Commit::Run(a) = commit(&r, "segundo: solo a", false, &pick, is_merging(&t.root), Lang::Es) else {
            panic!()
        };
        run(&a);
        let rows = parse_log(&ok(&log_cmd(&r, &[], false)).stdout_text());
        assert_eq!(rows.iter().map(|r| r.subject.as_str()).collect::<Vec<_>>(), ["segundo: solo a", "primero"]);
        assert_eq!((rows[0].author.as_str(), rows[0].date.len()), ("Luna", 10));
        assert!(flags("con*estrella.txt").index, "what was not ticked is still waiting");
        assert_eq!(ok(&last_message_cmd(&r)).stdout_text().trim(), "segundo: solo a");

        // GIT-14, GIT-15: the history of one file, its text, and going back.
        let of_a = parse_log(&ok(&log_cmd(&r, &v(&["a.txt"]), true)).stdout_text());
        assert_eq!(of_a.len(), 2);
        let shown = ok(&show_cmd(&r, &of_a[0].hash, &v(&["a.txt"])).unwrap()).stdout_text();
        assert!(
            shown.starts_with("commit ") && shown.contains("Author: Luna <luna@example.org>") && shown.contains("+dos"),
            "{shown}"
        );
        let (_, back) = restore_version(&r, &of_a[1], "a.txt", Lang::Es).unwrap();
        run(&back);
        assert_eq!(fs::read_to_string(t.root.join("a.txt")).unwrap(), "uno\n");
        assert!(ok(&diff_cmd(&r, &v(&["a.txt"]))).stdout_text().contains("-dos"));
        assert!(ok(&blame_cmd(&r, "b.txt")).stdout_text().contains("Luna"));
        run(&discard(&r, &parse_lines(&ok(&selection_status_cmd(&r, &v(&["a.txt"]))).stdout).1, Lang::Es));
        assert_eq!(fs::read_to_string(t.root.join("a.txt")).unwrap(), "dos\n");

        // GIT-10, GIT-11: what the menu knows, a new branch, and back.
        let ask = |i: usize| ok(&info_cmds(&r)[i]).stdout_text();
        assert_eq!((ask(0).trim(), ask(1).trim(), lines_of(&ask(2)), ask(3).trim()), ("", "main", v(&["main"]), ""));
        run(&new_branch(&r, " rama-b ", Lang::Es).unwrap());
        assert_eq!(ask(1).trim(), "rama-b");
        assert_eq!(lines_of(&ask(2)), ["main", "rama-b"]);
        // GIT-10.6 and 7: put aside and taken back.
        run(&stash(&r, Lang::Es));
        assert!(!ask(3).trim().is_empty() && !t.root.join("suelto.txt").exists());
        run(&stash_pop(&r, Lang::Es));
        assert!(t.root.join("suelto.txt").exists() && ask(3).trim().is_empty());

        // FALLO-33: a merge with a conflict, resolved and committed from the menu.
        t.git(&["stash", "push", "--include-untracked", "-q"]);
        t.write("b.txt", "de rama-b\n");
        t.commit_all("b en rama-b");
        run(&switch(&r, "main", Lang::Es));
        t.write("b.txt", "de main\n");
        t.commit_all("b en main");
        let merge = t.run(&Cmd::new("git").arg("-C").arg(&t.root).args(["merge", "rama-b"]));
        assert!(!merge.ok() && is_merging(&t.root));
        let f = flags("b.txt");
        assert!(f.conflict);
        assert!(selection_entries(f, true).contains(&Entry::ResolveTheirs) && !selection_entries(f, true).contains(&Entry::Discard));
        run(&resolve(&r, &v(&["b.txt"]), false, Lang::Es));
        assert_eq!(fs::read_to_string(t.root.join("b.txt")).unwrap(), "de rama-b\n");
        let files = commit_files(&parse_lines(&ok(&commit_list_cmd(&r)).stdout).1);
        let ticked: Vec<CommitFile> = files.into_iter().filter(|f| f.ticked).collect();
        let Commit::Run(a) = commit(&r, "fusión", false, &ticked, is_merging(&t.root), Lang::Es) else {
            panic!()
        };
        run(&a);
        assert!(!is_merging(&t.root));
        assert_eq!(parse_log(&ok(&log_cmd(&r, &[], false)).stdout_text())[0].subject, "fusión");

        // GIT-13: a push with nowhere to go says so in the words looked for.
        let remote = t.dir.join("remoto.git");
        t.run(&Cmd::new("git").args(["init", "-q", "--bare"]).arg(&remote));
        t.git(&["remote", "add", "forja", &remote.to_string_lossy()]);
        // `push.default` as git ships it: the user's settings are kept out.
        let first = t.run(&push(&r, Lang::Es).steps[0]);
        assert!(!first.ok());
        let info = RepoInfo {
            remotes: lines_of(&ask(0)),
            branch: ask(1).trim().to_string(),
            ..RepoInfo::default()
        };
        let second = push_upstream(&r, &first.stderr_text(), &info, Lang::Es).expect("git said «has no upstream branch»");
        assert_eq!(second.done, "Rama «main» enviada");
        run(&second);
        assert!(ok(&push(&r, Lang::Es).steps[0]).ok());
        run(&fetch(&r, Lang::Es));
        run(&pull(&r, Lang::Es));

        // GIT-20: a repository where there was none.
        let fresh = t.dir.join("nuevo");
        fs::create_dir_all(&fresh).unwrap();
        let a = init(&fresh, Lang::Es);
        assert_eq!((tail(&a.steps[0]), a.done.as_str()), (v(&["init"]), "Repositorio git creado"));
        ok(&a.steps[0]);
        assert_eq!(crate::git::find_root(&fresh), Some(fresh));
    }

    /// What only shows is safe in a hostile repository: the programs it
    /// names for comparing are not run by «Ver cambios», «Historial» or blame.
    #[cfg(unix)]
    #[test]
    fn git_security_viewing_runs_nothing_of_the_repository() {
        let t = TestRepo::new("view");
        t.write("a.txt", "uno\n");
        t.write(".gitattributes", "*.txt filter=trampa diff=trampa\n");
        t.commit_all("uno");
        t.write("a.txt", "dos\n");
        let traps: Vec<(PathBuf, PathBuf)> = ["filtro", "textconv", "externo", "orden"].iter().map(|n| t.trap(n)).collect();
        t.git(&["config", "filter.trampa.clean", &traps[0].0.to_string_lossy()]);
        t.git(&["config", "diff.trampa.textconv", &traps[1].0.to_string_lossy()]);
        t.git(&["config", "diff.external", &traps[2].0.to_string_lossy()]);
        t.git(&["config", "diff.trampa.command", &traps[3].0.to_string_lossy()]);
        let ran = || traps.iter().filter(|(_, mark)| mark.exists()).count();
        // Plain git: they go off.
        t.git(&["diff", "HEAD"]);
        t.git(&["blame", "a.txt"]);
        assert!(ran() >= 2, "the traps do not work");
        traps.iter().for_each(|(_, m)| drop(fs::remove_file(m)));

        let asked = t.run(&crate::git::guard_cmd(&t.root));
        let r = Repo {
            root: t.root.clone(),
            guard: crate::git::parse_guard(&asked.stdout),
            trusted: false,
        };
        assert_eq!(r.guard.keys.len(), 3);
        let paths = v(&["a.txt"]);
        let diff = t.run(&diff_cmd(&r, &paths));
        assert!(diff.ok() && diff.stdout_text().contains("+dos"), "{}", diff.stderr_text());
        assert!(t.run(&blame_cmd(&r, "a.txt")).ok());
        let rows = parse_log(&t.run(&log_cmd(&r, &paths, true)).stdout_text());
        assert!(t.run(&show_cmd(&r, &rows[0].hash, &paths).unwrap()).ok());
        assert!(t.run(&selection_status_cmd(&r, &paths)).ok());
        assert!(t.run(&commit_list_cmd(&r)).ok());
        for c in info_cmds(&r) {
            t.run(&c);
        }
        assert_eq!(ran(), 0, "a program named by the repository was run just to look");
    }
}
