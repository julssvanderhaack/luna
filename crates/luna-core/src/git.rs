//! git in the list and in the status bar (GIT-01 to 05, MOD-55 to 62,
//! PAN-75 to 79): finding the repository, asking for its state, reading the
//! answer, and when to ask again.
//!
//! **Looking at a folder must not run what the folder says.** Luna asks git
//! for the state of any folder below a `.git` on its own, and git obeys the
//! repository's own configuration: `core.fsmonitor` names a program that
//! `git status` runs, a filter named in `.gitattributes` and defined in
//! `.git/config` is run on every file whose date changed, a hook runs when
//! the index is refreshed. An unpacked archive or a USB stick can carry all
//! three (docs/RUST-PLAN.md, «git status runs on its own»). So:
//!
//! - Every call made here goes through [`Repo::cmd`], which puts in front
//!   `-c core.fsmonitor=false` and `-c core.hooksPath=<nothing>` (the command
//!   line wins over any file), `--no-pager`, and never a `safe.directory`:
//!   git's own refusal of a repository that belongs to somebody else stands.
//! - The filters, and the diff and merge drivers, that the **repository's
//!   own** configuration defines are found first ([`guard_cmd`], a question
//!   that runs nothing) and switched off by name. The ones of the user's own
//!   configuration (git-lfs) are the user's and stay.
//! - The state is asked with `--ignore-submodules=all`: git would otherwise
//!   start another git inside each submodule.
//! - What only looks (state, differences, history) is safe that way in any
//!   repository. What the user asks git to *do* (commit, pull, push…) runs
//!   the repository's hooks and its commands for the network, which is what
//!   those are for: [`Trust`] keeps the repositories the user said yes to,
//!   and the window asks once before the first such action elsewhere.
//!
//! The tests at the end plant each of these in a repository of their own and
//! check that nothing of it runs.

use crate::i18n::{tr, Lang};
use crate::i18n_tools::fill;
use crate::proc::{self, Cmd};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// GIT-07: how long a question to git may take before it is given up.
pub const QUERY_TIMEOUT: Duration = Duration::from_secs(3);
/// GIT-03: changes are gathered for this long before asking again.
pub const DEBOUNCE: Duration = Duration::from_millis(700);

/// GIT-01: is there a git? Looked up once; without it nothing of git shows.
pub fn installed() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| proc::find_program("git").is_some())
}

/// GIT-01: may git be asked about `dir` at all? Not in virtual places, nor
/// on what is not a local path: on Unix below `/run/user/` (mounted
/// servers), on Windows a path of the network.
pub fn eligible(dir: &Path, virtual_place: bool) -> bool {
    if virtual_place || !dir.is_absolute() {
        return false;
    }
    let text = dir.to_string_lossy();
    !(text.starts_with("/run/user/") || text.starts_with("\\\\") || text.starts_with("//"))
}

/// GIT-01: the repository `dir` is in: the first folder, from `dir` up, that
/// has a `.git` — a folder, or a file as worktrees and submodules have.
pub fn find_root(dir: &Path) -> Option<PathBuf> {
    find_root_with(dir, &|p| std::fs::symlink_metadata(p).is_ok())
}

/// The same asking `exists` instead of the disk, for the tests.
pub fn find_root_with(dir: &Path, exists: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    dir.ancestors().find(|a| exists(&a.join(".git"))).map(Path::to_path_buf)
}

/// What the repository's own configuration would have git run, found before
/// anything else is asked of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Guard {
    /// Keys such as `filter.lfs.clean` that the repository itself defines.
    pub keys: Vec<String>,
}

/// The question whose answer is a [`Guard`]: the names, with where each
/// comes from, of every setting that is a program to run on files. Reading
/// the configuration runs nothing.
pub fn guard_cmd(root: &Path) -> Cmd {
    base(root).args([
        "config",
        "--show-scope",
        "--includes",
        "-z",
        "--name-only",
        "--get-regexp",
        r"^(filter\..*\.(clean|smudge|process)|diff\..*\.(command|textconv)|merge\..*\.driver)$",
    ])
}

/// Reads the answer to [`guard_cmd`]: pairs of scope and name, each ended
/// by a NUL. Only what the repository itself says is kept.
pub fn parse_guard(output: &[u8]) -> Guard {
    let text = String::from_utf8_lossy(output);
    let fields: Vec<&str> = text.split('\0').collect();
    let mut keys: Vec<String> = fields
        .chunks(2)
        .filter(|c| c.len() == 2 && matches!(c[0], "local" | "worktree"))
        .map(|c| c[1].to_string())
        .collect();
    keys.sort();
    keys.dedup();
    Guard { keys }
}

/// Nothing: where no program would be looked for.
fn nowhere() -> &'static str {
    if cfg!(windows) {
        "NUL"
    } else {
        "/dev/null"
    }
}

/// `git -C root` with what every call has: English messages to read
/// (GIT-02), no waiting for a terminal that is not there (GIT-06), no
/// pager, and the two settings that no repository may give.
fn base(root: &Path) -> Cmd {
    let mut c = Cmd::new("git")
        .arg("-C")
        .arg(root)
        .args(["--no-pager", "-c", "core.fsmonitor=false", "-c"])
        .arg(format!("core.hooksPath={}", nowhere()))
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0");
    // Luna may itself have been started from inside some git command.
    c.env_remove = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX", "GIT_EXTERNAL_DIFF"]
        .map(String::from)
        .to_vec();
    c
}

/// A repository and how far it is trusted: every command for it is made here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    pub root: PathBuf,
    /// What its configuration would run, to be switched off.
    pub guard: Guard,
    /// The user said this repository is theirs ([`Trust`]): its filters and
    /// hooks are left alone. `core.fsmonitor` stays off all the same.
    pub trusted: bool,
}

impl Repo {
    /// A repository nothing is known about yet: treated as hostile.
    pub fn new(root: &Path) -> Repo {
        Repo {
            root: root.to_path_buf(),
            guard: Guard::default(),
            trusted: false,
        }
    }

    /// Asks git what this repository's configuration would run. `None` when
    /// git could not say: then nothing else should be asked of it.
    pub fn inspect(root: &Path, trusted: bool) -> Option<Repo> {
        let out = proc::run(&guard_cmd(root), None, Some(QUERY_TIMEOUT), None).ok()?;
        // 1 is git's «nothing matches»: the usual answer.
        if out.timed_out || !matches!(out.code, Some(0 | 1)) {
            return None;
        }
        Some(Repo {
            root: root.to_path_buf(),
            guard: parse_guard(&out.stdout),
            trusted,
        })
    }

    /// `git -C root … args`, hardened. `-C` is the root: paths given to git
    /// are relative to it (GIT-06).
    pub fn cmd<I: IntoIterator<Item = S>, S: AsRef<std::ffi::OsStr>>(&self, args: I) -> Cmd {
        let mut c = base(&self.root);
        if self.trusted {
            // The user's own repository: its hooks are wanted.
            let at = c
                .args
                .iter()
                .position(|a| a.to_string_lossy().starts_with("core.hooksPath="))
                .expect("base sets it");
            c.args.drain(at - 1..=at);
        } else {
            for key in &self.guard.keys {
                // An empty command is, to git, no command.
                c = c.arg("-c").arg(format!("{key}="));
            }
        }
        c.args(args)
    }

    /// GIT-02: the state of `dir` and of what hangs from it, as git prints
    /// it for programs. At a low priority: nobody is waiting for it.
    pub fn status_cmd(&self, dir: &Path) -> Cmd {
        let mut c = self.cmd([
            "status",
            "--porcelain=v1",
            "-z",
            "-b",
            "--untracked-files=normal",
            "--ignore-submodules=all",
            "--",
            ".",
        ]);
        // `-C` here is the folder, not the root: `.` is what limits the answer.
        c.args[1] = dir.into();
        c.low_priority = true;
        c
    }

    /// GIT-02, GIT-05: asks and reads. `None` when git failed: then there
    /// are no marks and no summary. Off the window's thread (GEN-02).
    pub fn status(&self, dir: &Path) -> Option<Status> {
        let out = proc::run(&self.status_cmd(dir), None, None, None).ok()?;
        out.ok().then(|| parse_status(&out.stdout, &prefix_of(&self.root, dir)))
    }
}

/// Where `dir` is inside the repository, as git writes paths: with `/`,
/// empty for the root itself.
pub fn prefix_of(root: &Path, dir: &Path) -> String {
    let rel = dir.strip_prefix(root).unwrap_or(Path::new(""));
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// GIT-04: what the colour of a name says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    /// `n`: new (untracked, or added to the index). Green.
    New,
    /// `m`: modified, or anything else. Yellow.
    Modified,
    /// `c`: in conflict. Red.
    Conflict,
}

impl Mark {
    /// GIT-04: from the two letters of a line of `status`.
    pub fn of(x: u8, y: u8) -> Mark {
        if x == b'U' || y == b'U' || (x == b'A' && y == b'A') || (x == b'D' && y == b'D') {
            Mark::Conflict
        } else if (x == b'?' && y == b'?') || x == b'A' {
            Mark::New
        } else {
            Mark::Modified
        }
    }

    pub fn letter(self) -> char {
        match self {
            Mark::New => 'n',
            Mark::Modified => 'm',
            Mark::Conflict => 'c',
        }
    }

    /// THM-10: the colour of the theme a name with this mark is shown in.
    pub fn colour_role(self) -> &'static str {
        match self {
            Mark::New => "green",
            Mark::Modified => "yellow",
            Mark::Conflict => "red",
        }
    }
}

/// GIT-05: the line about the branch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Empty for a HEAD on no branch.
    pub branch: String,
    pub ahead: u32,
    pub behind: u32,
    /// Lines of `status` from this folder down.
    pub changes: usize,
}

impl Summary {
    /// GIT-05: «main ↑1 ↓2  ·  3 cambios».
    pub fn text(&self, lang: Lang) -> String {
        let mut s = if self.branch.is_empty() {
            tr(lang, "sin rama").to_string()
        } else {
            self.branch.clone()
        };
        if self.ahead > 0 {
            s.push_str(&format!(" ↑{}", self.ahead));
        }
        if self.behind > 0 {
            s.push_str(&format!(" ↓{}", self.behind));
        }
        let changes = match self.changes {
            0 => tr(lang, "sin cambios").to_string(),
            1 => tr(lang, "1 cambio").to_string(),
            n => fill(tr(lang, "%1 cambios"), &[&n.to_string()]),
        };
        format!("{s}  ·  {changes}")
    }
}

/// What `git status` said about a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub summary: Summary,
    /// By the name of each item of the folder; a subfolder carries the
    /// strongest mark of what it holds.
    pub marks: HashMap<String, Mark>,
}

/// One line of `git status --porcelain=v1 -z`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub x: u8,
    pub y: u8,
    /// From the root of the repository, with `/`.
    pub path: String,
    /// What it was called before, in a rename or a copy.
    pub old_path: Option<String>,
}

/// GIT-04, MOD-58: the fields of the answer, parted by NUL. The first may
/// be the branch (`## …`), which comes back apart. In a rename or a copy
/// the field after is the old name, and is not a line of its own.
pub fn parse_lines(output: &[u8]) -> (Option<String>, Vec<Line>) {
    let mut branch = None;
    let mut lines = Vec::new();
    let mut fields = output.split(|b| *b == 0);
    while let Some(field) = fields.next() {
        if let Some(b) = field.strip_prefix(b"## ") {
            branch = Some(String::from_utf8_lossy(b).into_owned());
            continue;
        }
        if field.len() < 4 || field[2] != b' ' {
            continue;
        }
        let (x, y) = (field[0], field[1]);
        let renamed = matches!(x, b'R' | b'C') || matches!(y, b'R' | b'C');
        let old_path = if renamed {
            fields.next().map(|f| String::from_utf8_lossy(f).into_owned())
        } else {
            None
        };
        lines.push(Line {
            x,
            y,
            path: String::from_utf8_lossy(&field[3..]).into_owned(),
            old_path,
        });
    }
    (branch, lines)
}

/// GIT-05, MOD-61: the branch, and how far ahead and behind, from the line
/// that starts with `## `.
pub fn parse_branch(line: &str) -> Summary {
    let mut s = Summary::default();
    let number_after = |word: &str| -> u32 {
        line.rsplit_once('[')
            .and_then(|(_, inside)| inside.split(word).nth(1))
            .map(|rest| rest.chars().take_while(char::is_ascii_digit).collect::<String>())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    };
    if let Some(name) = line.strip_prefix("No commits yet on ").or_else(|| line.strip_prefix("Initial commit on ")) {
        s.branch = name.split("...").next().unwrap_or(name).split(' ').next().unwrap_or(name).to_string();
    } else if line.starts_with("HEAD (no branch)") {
        s.branch = String::new();
    } else {
        s.branch = line.split("...").next().unwrap_or(line).split(' ').next().unwrap_or(line).to_string();
        s.ahead = number_after("ahead ");
        s.behind = number_after("behind ");
    }
    s
}

/// GIT-04, GIT-05: the whole answer for the folder at `prefix` (see
/// [`prefix_of`]): every line counts as a change, and marks the item of the
/// folder that holds it. Of several marks on one item the strongest stays.
pub fn parse_status(output: &[u8], prefix: &str) -> Status {
    let (branch, lines) = parse_lines(output);
    let mut status = Status {
        summary: branch.as_deref().map(parse_branch).unwrap_or_default(),
        marks: HashMap::new(),
    };
    status.summary.changes = lines.len();
    for line in &lines {
        let inside = if prefix.is_empty() {
            Some(line.path.as_str())
        } else {
            line.path.strip_prefix(prefix).and_then(|p| p.strip_prefix('/'))
        };
        let Some(name) = inside.and_then(|p| p.split('/').next()).filter(|n| !n.is_empty()) else {
            continue;
        };
        let mark = Mark::of(line.x, line.y);
        status.marks.entry(name.to_string()).and_modify(|m| *m = (*m).max(mark)).or_insert(mark);
    }
    status
}

/// FALLO-32: what to watch so that the state is asked again: the `.git`
/// folder itself, because git replaces `index` by renaming a new file over
/// it and a watch on the file would be lost. Nothing when `.git` is a file.
pub fn watch_folder(root: &Path) -> Option<PathBuf> {
    let git = root.join(".git");
    git.is_dir().then_some(git)
}

/// GIT-03: of all that moves inside `.git`, only these two mean the state changed.
pub fn is_trigger(root: &Path, changed: &Path) -> bool {
    changed == root.join(".git").join("index") || changed == root.join(".git").join("HEAD")
}

/// GIT-02, GIT-03, MOD-57, MOD-62: when to ask git, with no clock of its
/// own: the window tells it what happened and when, and asks what to do.
///
/// One question at a time. Entering a folder asks at once; changes are
/// gathered for [`DEBOUNCE`]; a change while git is running asks once more
/// when it ends; an answer for a folder that is no longer the one shown is
/// thrown away and the question asked again.
#[derive(Clone, Debug, Default)]
pub struct Scheduler {
    /// The folder shown, when git may be asked about it.
    folder: Option<PathBuf>,
    /// The folder git is being asked about right now.
    running: Option<PathBuf>,
    /// Something changed while git was running.
    again: bool,
    due: Option<Instant>,
}

impl Scheduler {
    /// The panel shows another folder (`None`: one git is not asked about).
    /// The caller clears marks and summary at this same moment (MOD-62).
    pub fn enter(&mut self, folder: Option<PathBuf>, now: Instant) {
        self.due = folder.is_some().then_some(now);
        self.folder = folder;
        self.again = false;
    }

    /// Items appeared or went, or `.git/index` or `.git/HEAD` changed
    /// ([`is_trigger`]). Not while the view shows the results of a search.
    pub fn changed(&mut self, searching: bool, now: Instant) {
        if searching || self.folder.is_none() {
            return;
        }
        if self.running.is_some() {
            self.again = true;
        } else {
            // From the last change: a burst of them asks once.
            self.due = Some(now + DEBOUNCE);
        }
    }

    /// Is it time? The folder to ask git about; the caller starts it, and
    /// calls [`Scheduler::finished`] when it ends.
    pub fn poll(&mut self, now: Instant) -> Option<PathBuf> {
        if self.running.is_some() || !self.due.is_some_and(|d| d <= now) {
            return None;
        }
        self.due = None;
        self.again = false;
        self.running = self.folder.clone();
        self.running.clone()
    }

    /// git ended. `true` when its answer is for the folder shown and is to
    /// be used; `false` when it is to be thrown away.
    pub fn finished(&mut self, now: Instant) -> bool {
        let asked = self.running.take();
        let current = asked.is_some() && asked == self.folder;
        if self.folder.is_some() && (!current || self.again) {
            self.due = Some(now);
        }
        self.again = false;
        current
    }

    /// When to call [`Scheduler::poll`] again, if nothing else happens.
    pub fn wake_at(&self) -> Option<Instant> {
        if self.running.is_some() {
            None
        } else {
            self.due
        }
    }

    /// PROC-01: is there a git to kill before the panel goes?
    pub fn running(&self) -> bool {
        self.running.is_some()
    }
}

/// The repositories the user said are theirs. Kept in the settings as one
/// path per line; a repository is trusted by its root, exactly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trust {
    roots: Vec<PathBuf>,
}

impl Trust {
    pub fn parse(text: &str) -> Trust {
        let mut t = Trust::default();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            t.add(Path::new(line));
        }
        t
    }

    pub fn to_text(&self) -> String {
        self.roots.iter().map(|r| r.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n")
    }

    pub fn is_trusted(&self, root: &Path) -> bool {
        self.roots.iter().any(|r| r == root)
    }

    pub fn add(&mut self, root: &Path) {
        if !self.is_trusted(root) {
            self.roots.push(root.to_path_buf());
        }
    }

    pub fn remove(&mut self, root: &Path) {
        self.roots.retain(|r| r != root);
    }

    /// What the window asks before the first thing it is told to *do* in a
    /// repository it was not told to trust.
    pub fn question(root: &Path, lang: Lang) -> String {
        let name = root.file_name().unwrap_or(root.as_os_str()).to_string_lossy();
        fill(
            tr(
                lang,
                "¿Confías en el repositorio «%1»?\n\nPara hacer esto git ejecuta los programas que el repositorio diga (ganchos, filtros, órdenes de conexión). Si lo has creado o clonado tú, es lo normal; si viene de un comprimido o de un disco ajeno, mejor no.",
            ),
            &[&name],
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;

    /// A repository of the test's own, in a folder of its own, that sees
    /// nothing of the user's git settings.
    pub(crate) struct TestRepo {
        pub dir: PathBuf,
        pub root: PathBuf,
    }

    impl TestRepo {
        pub(crate) fn new(name: &str) -> TestRepo {
            assert!(installed(), "these tests need git");
            let dir = std::env::temp_dir().join(format!("luna-rs-git-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("home")).unwrap();
            let t = TestRepo { root: dir.join("repo"), dir };
            fs::create_dir_all(&t.root).unwrap();
            t.git(&["init", "-q", "-b", "main"]);
            t
        }

        /// The user's settings are kept out of every call, also of the ones
        /// being tested.
        pub(crate) fn isolated(&self, mut cmd: Cmd) -> Cmd {
            for (k, v) in [
                ("HOME", self.dir.join("home").to_string_lossy().as_ref()),
                ("GIT_CONFIG_GLOBAL", nowhere()),
                ("GIT_CONFIG_NOSYSTEM", "1"),
            ] {
                cmd = cmd.env(k, v);
            }
            for (k, v) in [
                ("GIT_AUTHOR_NAME", "Luna"),
                ("GIT_AUTHOR_EMAIL", "luna@example.org"),
                ("GIT_COMMITTER_NAME", "Luna"),
                ("GIT_COMMITTER_EMAIL", "luna@example.org"),
            ] {
                cmd = cmd.env(k, v);
            }
            cmd
        }

        /// Plain git, as a user at a terminal: what the attacks are for.
        pub(crate) fn git(&self, args: &[&str]) -> proc::Output {
            let out = self.run(&Cmd::new("git").arg("-C").arg(&self.root).args(args));
            assert!(out.ok(), "git {args:?}: {}", out.stderr_text());
            out
        }

        pub(crate) fn run(&self, cmd: &Cmd) -> proc::Output {
            proc::run(&self.isolated(cmd.clone()), None, Some(Duration::from_secs(60)), None).unwrap()
        }

        pub(crate) fn write(&self, rel: &str, text: &str) {
            let p = self.root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }

        pub(crate) fn commit_all(&self, message: &str) {
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", message]);
        }

        /// A program that leaves a mark when it runs, and its mark.
        #[cfg(unix)]
        pub(crate) fn trap(&self, name: &str) -> (PathBuf, PathBuf) {
            use std::os::unix::fs::PermissionsExt as _;
            let mark = self.dir.join(format!("SE-EJECUTO-{name}"));
            let script = self.dir.join(format!("{name}.sh"));
            fs::write(&script, format!("#!/bin/sh\n: > '{}'\ncat 2>/dev/null\nexit 0\n", mark.display())).unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
            (script, mark)
        }
    }

    impl Drop for TestRepo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn git_01_where_git_is_asked() {
        assert!(eligible(Path::new("/home/ana/proyecto"), false));
        assert!(!eligible(Path::new("/home/ana/proyecto"), true));
        assert!(!eligible(Path::new("/run/user/1000/gvfs/sftp:host=x/repo"), false));
        assert!(!eligible(Path::new("proyecto"), false));
        assert!(!eligible(Path::new("\\\\servidor\\cosas"), false));
        // The first folder upwards with a `.git`, the folder itself first.
        let has = |list: &'static [&'static str]| move |p: &Path| list.contains(&p.to_str().unwrap());
        assert_eq!(find_root_with(Path::new("/a/b/c"), &has(&["/a/.git"])), Some(PathBuf::from("/a")));
        assert_eq!(
            find_root_with(Path::new("/a/b/c"), &has(&["/a/.git", "/a/b/c/.git"])),
            Some(PathBuf::from("/a/b/c"))
        );
        assert_eq!(
            find_root_with(Path::new("/a/b/c"), &has(&["/a/b/.git", "/a/.git"])),
            Some(PathBuf::from("/a/b"))
        );
        assert_eq!(find_root_with(Path::new("/a/b/c"), &has(&[])), None);
        // On disk: a folder, or a file as a worktree has.
        let d = std::env::temp_dir().join(format!("luna-rs-git-root-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("uno/.git")).unwrap();
        fs::create_dir_all(d.join("uno/dentro/más")).unwrap();
        fs::create_dir_all(d.join("dos/sub")).unwrap();
        fs::write(d.join("dos/.git"), "gitdir: /otra/parte\n").unwrap();
        assert_eq!(find_root(&d.join("uno/dentro/más")), Some(d.join("uno")));
        assert_eq!(find_root(&d.join("dos/sub")), Some(d.join("dos")));
        assert_eq!(watch_folder(&d.join("uno")), Some(d.join("uno/.git")));
        assert_eq!(watch_folder(&d.join("dos")), None, "a `.git` file has nothing to watch");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn git_02_the_exact_question() {
        let repo = Repo::new(Path::new("/r"));
        let c = repo.status_cmd(Path::new("/r/sub dir"));
        assert_eq!(c.program, "git");
        assert_eq!(
            c.argv(),
            [
                "-C",
                "/r/sub dir",
                "--no-pager",
                "-c",
                "core.fsmonitor=false",
                "-c",
                &format!("core.hooksPath={}", nowhere()),
                "status",
                "--porcelain=v1",
                "-z",
                "-b",
                "--untracked-files=normal",
                "--ignore-submodules=all",
                "--",
                "."
            ]
        );
        assert!(c.low_priority, "`nice -n 10`, or the lower priority class on Windows");
        for pair in [("LC_ALL", "C"), ("GIT_OPTIONAL_LOCKS", "0"), ("GIT_TERMINAL_PROMPT", "0")] {
            assert!(c.env.contains(&(pair.0.to_string(), pair.1.to_string())), "{pair:?}");
        }
        assert!(c.env_remove.contains(&"GIT_DIR".to_string()));
        // What the repository's configuration names is switched off by name,
        // unless the user said the repository is theirs.
        let guarded = Repo {
            guard: Guard {
                keys: vec!["filter.x.clean".into(), "diff.y.textconv".into()],
            },
            ..repo.clone()
        };
        let argv = guarded.status_cmd(Path::new("/r")).argv();
        assert_eq!(&argv[7..11], ["-c", "filter.x.clean=", "-c", "diff.y.textconv="]);
        let trusted = Repo { trusted: true, ..guarded };
        let argv = trusted.status_cmd(Path::new("/r")).argv();
        assert_eq!(&argv[..6], ["-C", "/r", "--no-pager", "-c", "core.fsmonitor=false", "status"]);
        // git's own check of who owns the repository is never waived.
        for r in [&repo, &trusted] {
            assert!(!r.status_cmd(Path::new("/r")).argv().iter().any(|a| a.contains("safe.directory")));
        }
    }

    #[test]
    fn git_04_marks() {
        assert_eq!(Mark::of(b'?', b'?'), Mark::New);
        assert_eq!(Mark::of(b'A', b' '), Mark::New);
        assert_eq!(Mark::of(b'A', b'M'), Mark::New);
        assert_eq!(Mark::of(b' ', b'M'), Mark::Modified);
        assert_eq!(Mark::of(b'M', b' '), Mark::Modified);
        assert_eq!(Mark::of(b'D', b' '), Mark::Modified);
        assert_eq!(Mark::of(b'R', b' '), Mark::Modified);
        for (x, y) in [(b'U', b'U'), (b'A', b'A'), (b'D', b'D'), (b'U', b'D'), (b'A', b'U'), (b'D', b'U')] {
            assert_eq!(Mark::of(x, y), Mark::Conflict);
        }
        assert!(Mark::Conflict > Mark::Modified && Mark::Modified > Mark::New);
        assert_eq!([Mark::New, Mark::Modified, Mark::Conflict].map(Mark::letter), ['n', 'm', 'c']);
        assert_eq!([Mark::New, Mark::Modified, Mark::Conflict].map(Mark::colour_role), ["green", "yellow", "red"]);

        let out = b"## main...origin/main [ahead 2, behind 1]\0 M src/a.rs\0?? src/nuevo/\0R  src/b.rs\0src/vieja.rs\0UU src/sub/lio.rs\0A  src/sub/n.rs\0 M README.md\0?? x\0\0";
        // In the root: `src` holds a conflict, which wins.
        let root = parse_status(out, "");
        assert_eq!(root.summary.changes, 7);
        let mut marks: Vec<(&str, Mark)> = root.marks.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        marks.sort();
        assert_eq!(marks, [("README.md", Mark::Modified), ("src", Mark::Conflict), ("x", Mark::New)]);
        // Inside `src`: each item, and `sub` with the strongest of its two.
        let src = parse_status(out, "src");
        let mut marks: Vec<(&str, Mark)> = src.marks.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        marks.sort();
        assert_eq!(
            marks,
            [
                ("a.rs", Mark::Modified),
                ("b.rs", Mark::Modified),
                ("nuevo", Mark::New),
                ("sub", Mark::Conflict)
            ]
        );
        // The old name of a rename is not an item: `vieja.rs` has no mark.
        assert!(!src.marks.contains_key("vieja.rs"));
        // A folder that only starts the same is another folder.
        assert!(parse_status(b" M srcs/a\0", "src").marks.is_empty());
        let (_, lines) = parse_lines(out);
        assert_eq!(lines[2].old_path.as_deref(), Some("src/vieja.rs"));
        assert_eq!(parse_status(b"", "").summary, Summary::default());
    }

    #[test]
    fn git_05_summary() {
        let s = |line: &str, changes: usize| {
            let mut s = parse_branch(line);
            s.changes = changes;
            s.text(Lang::Es)
        };
        assert_eq!(s("main...origin/main [ahead 2, behind 1]", 3), "main ↑2 ↓1  ·  3 cambios");
        assert_eq!(s("main...origin/main [ahead 12]", 1), "main ↑12  ·  1 cambio");
        assert_eq!(s("main...origin/main [behind 4]", 0), "main ↓4  ·  sin cambios");
        assert_eq!(s("main...origin/main", 0), "main  ·  sin cambios");
        assert_eq!(s("rama/con-barras", 2), "rama/con-barras  ·  2 cambios");
        assert_eq!(s("No commits yet on principal", 5), "principal  ·  5 cambios");
        assert_eq!(s("HEAD (no branch)", 0), "sin rama  ·  sin cambios");
        // A branch whose name has the words in it is not ahead of anything.
        assert_eq!(s("ahead 3...origin/x", 0), "ahead  ·  sin cambios");
        assert_eq!(s("main...origin/main [gone]", 0), "main  ·  sin cambios");
        let mut en = parse_branch("main");
        en.changes = 2;
        assert_eq!(en.text(Lang::En), "main  ·  2 changes");
    }

    #[test]
    fn git_03_when_to_ask() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let a = PathBuf::from("/r/a");
        let b = PathBuf::from("/r/b");
        let mut s = Scheduler::default();
        assert_eq!(s.poll(ms(0)), None);
        // Entering asks at once.
        s.enter(Some(a.clone()), ms(0));
        assert_eq!(s.poll(ms(0)), Some(a.clone()));
        // One at a time.
        assert_eq!(s.poll(ms(1)), None);
        assert!(s.running() && s.wake_at().is_none());
        assert!(s.finished(ms(50)));
        assert_eq!(s.poll(ms(60)), None, "nothing changed: nothing to ask");
        // A burst of changes: 700 ms after the last one, once.
        s.changed(false, ms(100));
        s.changed(false, ms(300));
        s.changed(false, ms(500));
        assert_eq!(s.wake_at(), Some(ms(1200)));
        assert_eq!(s.poll(ms(1199)), None);
        assert_eq!(s.poll(ms(1200)), Some(a.clone()));
        // Changes while it runs: one more when it ends, however many they were.
        s.changed(false, ms(1210));
        s.changed(false, ms(1220));
        assert_eq!(s.poll(ms(2500)), None);
        assert!(s.finished(ms(2600)));
        assert_eq!(s.poll(ms(2600)), Some(a.clone()));
        assert!(s.finished(ms(2700)));
        assert_eq!(s.poll(ms(9000)), None);
        // During a search the list changing means nothing.
        s.changed(true, ms(9100));
        assert_eq!(s.wake_at(), None);
        // Another folder while git runs for the old one: its answer is
        // thrown away and git is asked about the new one.
        s.changed(false, ms(10_000));
        assert_eq!(s.poll(ms(10_700)), Some(a.clone()));
        s.enter(Some(b.clone()), ms(10_710));
        assert_eq!(s.poll(ms(10_720)), None, "the old one is still running");
        assert!(!s.finished(ms(10_800)));
        assert_eq!(s.poll(ms(10_800)), Some(b.clone()));
        assert!(s.finished(ms(10_900)));
        // Out of any repository: nothing is asked, whatever changes.
        s.enter(None, ms(11_000));
        s.changed(false, ms(11_100));
        assert_eq!((s.poll(ms(20_000)), s.wake_at()), (None, None));
        assert_eq!(DEBOUNCE, Duration::from_millis(700));
        // Only the index and HEAD, of all that moves in `.git`.
        let root = Path::new("/r");
        assert!(is_trigger(root, Path::new("/r/.git/index")) && is_trigger(root, Path::new("/r/.git/HEAD")));
        assert!(!is_trigger(root, Path::new("/r/.git/index.lock")) && !is_trigger(root, Path::new("/r/.git/objects/ab")));
    }

    #[test]
    fn git_trust_is_kept_by_root() {
        let mut t = Trust::parse("/home/ana/mío\n\n  /home/ana/otro  \n/home/ana/mío\n");
        assert!(t.is_trusted(Path::new("/home/ana/mío")) && t.is_trusted(Path::new("/home/ana/otro")));
        // Not what is inside, nor what is above: each repository by itself.
        assert!(!t.is_trusted(Path::new("/home/ana/mío/descargado")) && !t.is_trusted(Path::new("/home/ana")));
        assert_eq!(t.to_text(), "/home/ana/mío\n/home/ana/otro");
        t.remove(Path::new("/home/ana/mío"));
        t.add(Path::new("/x"));
        assert_eq!(Trust::parse(&t.to_text()), t);
        assert!(!t.is_trusted(Path::new("/home/ana/mío")));
        assert!(Trust::question(Path::new("/tmp/descargado"), Lang::Es).starts_with("¿Confías en el repositorio «descargado»?"));
        assert_eq!(
            parse_guard(b"local\0filter.x.clean\0global\0filter.lfs.clean\0worktree\0diff.y.textconv\0local\0filter.x.clean\0").keys,
            ["diff.y.textconv", "filter.x.clean"]
        );
        assert!(parse_guard(b"").keys.is_empty());
    }

    /// The real thing: marks and summary of a repository made for the test.
    #[test]
    fn git_02_04_05_state_of_a_real_repository() {
        let t = TestRepo::new("state");
        t.write("README.md", "uno\n");
        t.write("src/a.rs", "a\n");
        t.write("src/sub/b.rs", "b\n");
        let repo = Repo::inspect(&t.root, false);
        // `inspect` runs with the user's settings; here with none.
        let repo = repo.map(|_| Repo::new(&t.root)).expect("git answers");
        let status = |dir: &Path| {
            let out = t.run(&repo.status_cmd(dir));
            assert!(out.ok(), "{}", out.stderr_text());
            parse_status(&out.stdout, &prefix_of(&t.root, dir))
        };
        // Before the first commit: the name of the branch to be, all new.
        let s = status(&t.root);
        assert_eq!(s.summary.text(Lang::Es), "main  ·  2 cambios");
        assert_eq!(s.marks.get("src"), Some(&Mark::New));
        t.commit_all("uno");
        assert_eq!(status(&t.root).summary.text(Lang::Es), "main  ·  sin cambios");
        // One modified deep down, one new beside it, one added.
        t.write("src/sub/b.rs", "b cambiado\n");
        t.write("src/nuevo con espacios.rs", "n\n");
        t.write("añadido.txt", "x\n");
        t.git(&["add", "añadido.txt"]);
        let s = status(&t.root);
        assert_eq!(s.summary.changes, 3);
        assert_eq!(
            (s.marks.get("src"), s.marks.get("añadido.txt"), s.marks.get("README.md")),
            (Some(&Mark::Modified), Some(&Mark::New), None)
        );
        // From `src` down: two changes, and the names of that folder.
        let s = status(&t.root.join("src"));
        assert_eq!(s.summary.text(Lang::Es), "main  ·  2 cambios");
        assert_eq!(
            (s.marks.get("sub"), s.marks.get("nuevo con espacios.rs"), s.marks.len()),
            (Some(&Mark::Modified), Some(&Mark::New), 2)
        );
        assert_eq!(prefix_of(&t.root, &t.root.join("src/sub")), "src/sub");
        // A HEAD on no branch.
        t.commit_all("dos");
        t.git(&["checkout", "-q", "--detach"]);
        assert_eq!(status(&t.root).summary.text(Lang::Es), "sin rama  ·  sin cambios");
        // GIT-05: where git fails there is nothing, and no noise.
        let nowhere = Repo::new(&t.dir.join("home"));
        assert!(!t.run(&nowhere.status_cmd(&t.dir.join("home"))).ok());
    }

    /// **The test RUST-PLAN.md asks for.** A repository whose configuration
    /// names a program in `core.fsmonitor`: plain `git status` runs it (so
    /// the trap works), and Luna's question does not.
    #[cfg(unix)]
    #[test]
    fn git_security_fsmonitor_of_the_repository_is_not_run() {
        let t = TestRepo::new("fsmonitor");
        t.write("a.txt", "hola\n");
        t.commit_all("uno");
        let (script, mark) = t.trap("fsmonitor");
        t.git(&["config", "core.fsmonitor", &script.to_string_lossy()]);
        assert!(fs::read_to_string(t.root.join(".git/config")).unwrap().contains("fsmonitor"));

        // What any git does on entering the folder: the program runs.
        t.git(&["status"]);
        assert!(mark.exists(), "the trap did not go off with plain git: this test would prove nothing");
        fs::remove_file(&mark).unwrap();

        // Luna: first what the repository would run, then its state. Both
        // answer, and the program was not started.
        let asked = t.run(&guard_cmd(&t.root));
        assert!(matches!(asked.code, Some(0 | 1)), "{}", asked.stderr_text());
        let repo = Repo {
            root: t.root.clone(),
            guard: parse_guard(&asked.stdout),
            trusted: false,
        };
        t.write("a.txt", "cambiado\n");
        let out = t.run(&repo.status_cmd(&t.root));
        assert!(out.ok(), "{}", out.stderr_text());
        assert_eq!(parse_status(&out.stdout, "").marks.get("a.txt"), Some(&Mark::Modified));
        assert!(!mark.exists(), "core.fsmonitor of the repository was run by Luna's git status");
        // Not even for a repository the user trusts: it is never needed.
        let trusted = Repo { trusted: true, ..repo };
        assert!(t.run(&trusted.status_cmd(&t.root)).ok());
        assert!(!mark.exists(), "core.fsmonitor was run for a trusted repository");
    }

    /// The same for the other ways in: a filter and a hook.
    #[cfg(unix)]
    #[test]
    fn git_security_filters_and_hooks_of_the_repository_are_not_run() {
        use std::os::unix::fs::PermissionsExt as _;
        let t = TestRepo::new("filters");
        t.write("a.txt", "hola\n");
        t.write(".gitattributes", "*.txt filter=trampa diff=trampa\n");
        t.commit_all("uno");
        let (filter, filter_mark) = t.trap("filtro");
        let (hook, hook_mark) = t.trap("gancho");
        let (textconv, textconv_mark) = t.trap("textconv");
        let (extdiff, extdiff_mark) = t.trap("diff-externo");
        t.git(&["config", "filter.trampa.clean", &filter.to_string_lossy()]);
        t.git(&["config", "diff.trampa.textconv", &textconv.to_string_lossy()]);
        t.git(&["config", "diff.external", &extdiff.to_string_lossy()]);
        fs::copy(&hook, t.root.join(".git/hooks/post-index-change")).unwrap();
        fs::set_permissions(t.root.join(".git/hooks/post-index-change"), fs::Permissions::from_mode(0o755)).unwrap();
        let marks = [&filter_mark, &hook_mark, &textconv_mark, &extdiff_mark];
        let clear = || marks.iter().for_each(|m| drop(fs::remove_file(m)));
        // The same content with another date: git has to read the file to
        // know whether it changed, through the filter.
        let touch = || {
            let later = std::time::SystemTime::now() + Duration::from_secs(5);
            fs::File::options().write(true).open(t.root.join("a.txt")).unwrap().set_modified(later).unwrap();
        };
        clear();

        // Plain git: each of them goes off.
        touch();
        t.git(&["status"]);
        assert!(filter_mark.exists() && hook_mark.exists(), "the filter and the hook traps do not work");
        t.write("a.txt", "otra cosa\n");
        t.git(&["diff", "HEAD"]);
        assert!(extdiff_mark.exists(), "the external diff trap does not work");
        t.git(&["blame", "a.txt"]);
        assert!(textconv_mark.exists(), "the textconv trap does not work");
        t.git(&["checkout", "-q", "--", "a.txt"]);
        clear();

        // Luna: what the repository would run is found without running it…
        let asked = t.run(&guard_cmd(&t.root));
        let repo = Repo {
            root: t.root.clone(),
            guard: parse_guard(&asked.stdout),
            trusted: false,
        };
        assert_eq!(repo.guard.keys, ["diff.trampa.textconv", "filter.trampa.clean"]);
        assert!(marks.iter().all(|m| !m.exists()), "asking about the configuration ran something");
        // …and the state is asked with all of it switched off.
        touch();
        let out = t.run(&repo.status_cmd(&t.root));
        assert!(out.ok(), "{}", out.stderr_text());
        assert_eq!(parse_status(&out.stdout, "").summary.changes, 0);
        t.write("a.txt", "otra cosa\n");
        let out = t.run(&repo.status_cmd(&t.root));
        assert_eq!(parse_status(&out.stdout, "").marks.get("a.txt"), Some(&Mark::Modified));
        assert!(marks.iter().all(|m| !m.exists()), "Luna's git status ran a program of the repository");
    }
}
