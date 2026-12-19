//! git in the window (GIT-01 to 20, MOD-55 to 62, PAN-75 to 79): the
//! colour of each name and the summary in the status bar, the «Git»
//! submenu, and its windows (changes, blame, history, commit).
//!
//! **What looks at a folder runs nothing the folder says** (see
//! `luna_core::git`): every command is made by `Repo::cmd` and started by
//! the [`Runner`]. What the user asks git to *do* in a repository they did
//! not say is theirs first asks `Trust::question`; a yes is kept in a file
//! beside the settings.

use super::*;
use luna_core::git::{self, Repo};
use luna_core::gitmenu::{self, Entry as GitEntry};
use std::sync::atomic::{AtomicBool, Ordering};

/// What the git part of the window asks for at the end of the frame.
#[derive(Clone)]
pub(crate) enum GitAct {
    /// An entry of the submenu, for these paths (from the root) of the selection.
    Entry {
        entry: GitEntry,
        items: Vec<(String, bool)>,
        one_file: bool,
        added: bool,
    },
    Switch(String),
    NewBranch,
    /// GIT-20: outside any repository.
    Init,
    /// GIT-15, once its question was answered yes.
    Restore {
        row: gitmenu::LogRow,
        path: String,
    },
}

impl GitAct {
    /// Does git, for this, run what the repository says?
    fn needs_trust(&self) -> bool {
        match self {
            GitAct::Entry { entry, .. } => entry.needs_trust(),
            GitAct::Switch(_) | GitAct::NewBranch | GitAct::Restore { .. } => true,
            GitAct::Init => false,
        }
    }
}

/// What a git thread sends back.
pub(crate) enum GitDone {
    Status {
        folder: PathBuf,
        repo: Option<Repo>,
        status: Option<git::Status>,
    },
    Menu {
        key: (PathBuf, Vec<String>),
        flags: gitmenu::Flags,
        info: gitmenu::RepoInfo,
    },
    Ran {
        result: Result<String, (String, String)>,
        root: PathBuf,
    },
    Text {
        title: String,
        text: String,
    },
    Log(Vec<gitmenu::LogRow>),
    Show {
        hash: String,
        text: String,
    },
    Files {
        root: PathBuf,
        files: Vec<gitmenu::CommitFile>,
    },
    LastMessage(String),
}

/// One folder shown in a panel, and what git said of it.
pub(crate) struct Watched {
    pub(crate) folder: PathBuf,
    /// Its repository's root; `None`: not in one, git is not asked.
    pub(crate) root: Option<PathBuf>,
    pub(crate) repo: Option<Repo>,
    pub(crate) status: Option<git::Status>,
    pub(crate) scheduler: git::Scheduler,
    /// MOD-57: items came or went, or `.git` changed.
    pub(crate) changed: Arc<AtomicBool>,
    pub(crate) _watchers: Vec<Watcher>,
    pub(crate) running: Option<u64>,
}

/// A text window (GIT-19).
pub(crate) struct TextWin {
    pub(crate) id: u64,
    pub(crate) title: String,
    pub(crate) lines: Vec<String>,
}

/// GIT-14.
pub(crate) struct HistoryWin {
    pub(crate) repo: Repo,
    pub(crate) title: String,
    pub(crate) paths: Vec<String>,
    pub(crate) one_file: bool,
    pub(crate) rows: Option<Vec<gitmenu::LogRow>>,
    pub(crate) chosen: usize,
    pub(crate) shown: Option<(String, Vec<String>)>,
    /// GIT-15: the question of «Restaurar esta versión…».
    pub(crate) asking: Option<(String, gitmenu::LogRow)>,
}

/// GIT-16, GIT-17.
pub(crate) struct CommitWin {
    pub(crate) repo: Repo,
    pub(crate) files: Option<Vec<gitmenu::CommitFile>>,
    pub(crate) message: String,
    pub(crate) amend: bool,
    pub(crate) error: Option<String>,
    pub(crate) focus: bool,
}

/// For which folder and names the git menu was asked.
pub(crate) type MenuKey = (PathBuf, Vec<String>);
/// What the git menu shows, once git has answered.
pub(crate) type MenuInfo = (gitmenu::Flags, gitmenu::RepoInfo);

/// Every git thing of the window.
#[derive(Default)]
pub(crate) struct GitState {
    pub(crate) watched: Vec<Watched>,
    pub(crate) trust: Option<git::Trust>,
    /// What the open menu knows, for that root and selection; `None` while asked.
    pub(crate) menu: Option<(MenuKey, Option<MenuInfo>)>,
    pub(crate) texts: Vec<TextWin>,
    pub(crate) history: Option<HistoryWin>,
    pub(crate) commit: Option<CommitWin>,
    pub(crate) ask_trust: Option<(PathBuf, GitAct)>,
    pub(crate) discard: Option<GitAct>,
    pub(crate) new_branch: Option<(String, bool)>,
    pub(crate) next_text: u64,
}

impl App {
    /// The repository of the folder shown, as git last said it.
    fn git_here(&self) -> Option<&Watched> {
        self.ui_tools.git.watched.iter().find(|w| w.folder == self.path)
    }

    fn git_repo(&self) -> Option<Repo> {
        self.git_here().and_then(|w| w.repo.clone())
    }

    // ---- marks and the status bar (GIT-01 to 05) ----

    /// The folders the panels show that git may be asked about (GIT-01).
    fn git_folders(&self) -> Vec<PathBuf> {
        let mut v = vec![self.path.clone()];
        v.extend(self.other_path().map(Path::to_path_buf));
        let trash = self.trash.clone();
        v.retain(|p| git::eligible(p, false) && !trash.as_deref().is_some_and(|t| p.starts_with(t)));
        v.dedup();
        v
    }

    pub(crate) fn git_poll(&mut self, ctx: &egui::Context) {
        if !git::installed() {
            return;
        }
        let folders = self.git_folders();
        let now = Instant::now();
        // MOD-62: a folder no longer shown loses its marks, and its git is stopped.
        let gone: Vec<u64> = self
            .ui_tools
            .git
            .watched
            .iter()
            .filter(|w| !folders.contains(&w.folder))
            .filter_map(|w| w.running)
            .collect();
        for id in gone {
            if let Some(control) = self.tools_control(id) {
                control.cancel();
            }
        }
        self.ui_tools.git.watched.retain(|w| folders.contains(&w.folder));
        for folder in folders {
            if self.ui_tools.git.watched.iter().any(|w| w.folder == folder) {
                continue;
            }
            let root = git::find_root(&folder);
            let changed = Arc::new(AtomicBool::new(false));
            let mut watchers = Vec::new();
            if let Some(root) = &root {
                // MOD-57: items that come and go, and `.git` (FALLO-32).
                for dir in std::iter::once(folder.clone()).chain(git::watch_folder(root)) {
                    let (flag, ctx) = (changed.clone(), ctx.clone());
                    let mut w = Watcher::new(move || {
                        flag.store(true, Ordering::Relaxed);
                        ctx.request_repaint();
                    });
                    w.watch(&dir);
                    watchers.push(w);
                }
            }
            let mut scheduler = git::Scheduler::default();
            scheduler.enter(root.as_ref().map(|_| folder.clone()), now);
            self.ui_tools.git.watched.push(Watched {
                folder,
                root,
                repo: None,
                status: None,
                scheduler,
                changed,
                _watchers: watchers,
                running: None,
            });
        }
        let mut start = Vec::new();
        for w in &mut self.ui_tools.git.watched {
            if w.changed.swap(false, Ordering::Relaxed) {
                w.scheduler.changed(false, now);
            }
            if let (Some(folder), Some(root)) = (w.scheduler.poll(now), &w.root) {
                start.push((folder, root.clone()));
            }
            if let Some(at) = w.scheduler.wake_at() {
                ctx.request_repaint_after(at.saturating_duration_since(now));
            }
        }
        for (folder, root) in start {
            let trusted = self.trust().is_trusted(&root);
            let f = folder.clone();
            let id = self.tools_spawn(ctx, String::new(), false, move |runner, control| {
                Done::Git(App::git_status_work(runner, control, f, root, trusted))
            });
            if let Some(w) = self.ui_tools.git.watched.iter_mut().find(|w| w.folder == folder) {
                w.running = Some(id);
            }
        }
    }

    /// GIT-02: on a thread: what the repository's settings would run, then
    /// the state with that switched off.
    fn git_status_work(runner: &Runner, control: &Control, folder: PathBuf, root: PathBuf, trusted: bool) -> GitDone {
        let guard = match runner.run(&git::guard_cmd(&root), None, Some(git::QUERY_TIMEOUT), Some(control)) {
            Ok(out) if !out.timed_out && matches!(out.code, Some(0 | 1)) => git::parse_guard(&out.stdout),
            _ => {
                return GitDone::Status {
                    folder,
                    repo: None,
                    status: None,
                }
            }
        };
        let repo = Repo { root, guard, trusted };
        let status = runner
            .run(&repo.status_cmd(&folder), None, Some(Duration::from_secs(60)), Some(control))
            .ok()
            .filter(|out| out.ok())
            .map(|out| git::parse_status(&out.stdout, &git::prefix_of(&repo.root, &folder)));
        GitDone::Status {
            folder,
            repo: Some(repo),
            status,
        }
    }

    /// GIT-04, MOD-60: the colour of a name git has something to say about.
    pub(crate) fn ui_tools_name_color(&self, e: &Entry) -> Option<Color32> {
        let folder = e.path.parent()?;
        let w = self.ui_tools.git.watched.iter().find(|w| w.folder == folder)?;
        let mark = w.status.as_ref()?.marks.get(&e.name.to_string_lossy().into_owned())?;
        let t = &self.theme;
        Some(c(match mark.colour_role() {
            "green" => t.green,
            "yellow" => t.yellow,
            _ => t.red,
        }))
    }

    /// GIT-05: the branch and the changes, for the status bar.
    pub(crate) fn ui_tools_status(&self) -> Option<String> {
        Some(self.drawable(&self.git_here()?.status.as_ref()?.summary.text(self.lang)))
    }

    // ---- trust ----

    fn trust_file(&self) -> Option<PathBuf> {
        self.settings_file.as_ref().and_then(|f| f.parent()).map(|d| d.join("git-confiados"))
    }

    fn trust(&mut self) -> &mut git::Trust {
        if self.ui_tools.git.trust.is_none() {
            let text = self.trust_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
            self.ui_tools.git.trust = Some(git::Trust::parse(&text));
        }
        self.ui_tools.git.trust.get_or_insert_with(Default::default)
    }

    fn trust_root(&mut self, root: &Path) {
        self.trust().add(root);
        let text = self.trust().to_text();
        if let Some(file) = self.trust_file() {
            if let Err(e) = std::fs::write(&file, text + "\n") {
                self.note = Some(format!("{}: {e}", file.display()));
            }
        }
        for w in self.ui_tools.git.watched.iter_mut().filter(|w| w.root.as_deref() == Some(root)) {
            if let Some(repo) = &mut w.repo {
                repo.trusted = true;
            }
        }
    }

    // ---- the submenu (GIT-06 to 11, GIT-20) ----

    /// FALLO-37: what the menu needs is asked on a thread; until it comes
    /// the submenu says «Cargando…».
    fn git_menu_info(&mut self, ctx: &egui::Context, repo: &Repo, selection: Vec<String>) -> Option<(gitmenu::Flags, gitmenu::RepoInfo)> {
        let key = (repo.root.clone(), selection.clone());
        match &self.ui_tools.git.menu {
            Some((k, info)) if *k == key => return info.clone(),
            _ => {}
        }
        self.ui_tools.git.menu = Some((key.clone(), None));
        let repo = repo.clone();
        self.tools_spawn(ctx, String::new(), false, move |runner, _| {
            let query = |cmd: &Cmd| match runner.run(cmd, None, Some(git::QUERY_TIMEOUT), None) {
                Ok(out) if !out.timed_out => out,
                _ => Output::default(),
            };
            let flags = if selection.is_empty() {
                gitmenu::Flags::default()
            } else {
                let status = query(&gitmenu::selection_status_cmd(&repo, &selection));
                let ignored = query(&gitmenu::check_ignore_cmd(&repo, &selection)).code == Some(0);
                gitmenu::flags_of(&git::parse_lines(&status.stdout).1, ignored)
            };
            let [remotes, branch, branches, stash] = gitmenu::info_cmds(&repo).map(|c| query(&c).stdout_text());
            let lines = |t: &str| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect::<Vec<_>>();
            let info = gitmenu::RepoInfo {
                remotes: lines(&remotes),
                branch: branch.trim().to_string(),
                branches: lines(&branches),
                has_stash: !stash.trim().is_empty(),
                lazygit: runner.test.is_none() && run::find_program("lazygit").is_some(),
                merging: gitmenu::is_merging(&repo.root),
            };
            Done::Git(GitDone::Menu { key, flags, info })
        });
        None
    }

    pub(crate) fn git_item_menu(&mut self, ui: &mut egui::Ui, picked: &[Entry]) {
        let Some(repo) = self.git_repo() else { return };
        let paths: Vec<PathBuf> = picked.iter().map(|e| e.path.clone()).collect();
        let rel = gitmenu::relative_all(&repo.root, &paths);
        if rel.is_empty() {
            return;
        }
        self.menu_line(ui);
        let items: Vec<(String, bool)> = picked
            .iter()
            .filter_map(|e| Some((gitmenu::relative(&repo.root, &e.path)?, e.is_dir)))
            .collect();
        let one_file = matches!(picked, [e] if !e.is_dir);
        let ctx = ui.ctx().clone();
        let info = self.git_menu_info(&ctx, &repo, rel);
        self.tools_submenu(ui, "Git", |app, ui| match info {
            None => drop(app.menu_row(ui, "", app.t("Cargando…"), "", false)),
            Some((flags, info)) => {
                let mut entries = gitmenu::selection_entries(flags, one_file);
                entries.extend(gitmenu::repo_entries(&info));
                app.git_entries(ui, &entries, &info, &items, one_file, flags.added);
            }
        });
    }

    pub(crate) fn git_folder_menu(&mut self, ui: &mut egui::Ui) {
        if !git::installed() || !git::eligible(&self.path, false) {
            return;
        }
        match self.git_repo() {
            Some(repo) => {
                let ctx = ui.ctx().clone();
                let info = self.git_menu_info(&ctx, &repo, Vec::new());
                self.tools_submenu(ui, "Git", |app, ui| match info {
                    None => drop(app.menu_row(ui, "", app.t("Cargando…"), "", false)),
                    Some((_, info)) => app.git_entries(ui, &gitmenu::repo_entries(&info), &info, &[], false, false),
                });
            }
            None if self.git_here().is_some_and(|w| w.root.is_none()) && self.menu_row(ui, "add", self.t("Crear repositorio git aquí"), "", true) => {
                self.acts.push(super::super::Act::UiTools(Act::Git(GitAct::Init)));
            }
            _ => {}
        }
    }

    fn git_entries(&mut self, ui: &mut egui::Ui, entries: &[GitEntry], info: &gitmenu::RepoInfo, items: &[(String, bool)], one_file: bool, added: bool) {
        let push = |app: &mut App, act: GitAct| app.acts.push(super::super::Act::UiTools(Act::Git(act)));
        for &entry in entries {
            match entry {
                GitEntry::Separator => self.menu_line(ui),
                GitEntry::Branch => {
                    let label = entry.label(info, self.lang);
                    let (branches, current) = (info.branches.clone(), info.branch.clone());
                    self.tools_submenu(ui, &label, |app, ui| {
                        for b in &branches {
                            let icon = if *b == current { "check" } else { "" };
                            if app.menu_row(ui, icon, b, "", *b != current) {
                                push(app, GitAct::Switch(b.clone()));
                            }
                        }
                        app.menu_line(ui);
                        if app.menu_row(ui, "add", app.t("Nueva rama…"), "", true) {
                            push(app, GitAct::NewBranch);
                        }
                    });
                }
                _ => {
                    if self.menu_row(ui, "", &entry.label(info, self.lang), "", true) {
                        push(
                            self,
                            GitAct::Entry {
                                entry,
                                items: items.to_vec(),
                                one_file,
                                added,
                            },
                        );
                    }
                }
            }
        }
    }

    // ---- doing what the menu says ----

    pub(crate) fn git_act(&mut self, ctx: &egui::Context, act: GitAct) {
        if let GitAct::Init = act {
            let action = gitmenu::init(&self.path, self.lang);
            let path = self.path.clone();
            self.git_run(ctx, action, path);
            return;
        }
        let Some(repo) = self.git_repo() else { return };
        if act.needs_trust() && !repo.trusted && !self.trust().is_trusted(&repo.root) {
            self.ui_tools.git.ask_trust = Some((repo.root.clone(), act));
            return;
        }
        let trusted = repo.trusted || self.trust().is_trusted(&repo.root);
        self.git_do(ctx, Repo { trusted, ..repo }, act);
    }

    fn git_do(&mut self, ctx: &egui::Context, repo: Repo, act: GitAct) {
        let lang = self.lang;
        let info = self.ui_tools.git.menu.as_ref().and_then(|m| m.1.clone()).map(|m| m.1).unwrap_or_default();
        let root = repo.root.clone();
        match act {
            GitAct::Init => {}
            GitAct::Switch(branch) => self.git_run(ctx, gitmenu::switch(&repo, &branch, lang), root),
            GitAct::NewBranch => self.ui_tools.git.new_branch = Some((String::new(), true)),
            GitAct::Restore { row, path } => {
                if let Some((_, action)) = gitmenu::restore_version(&repo, &row, &path, lang) {
                    self.git_run(ctx, action, root);
                }
            }
            GitAct::Entry { entry, items, one_file, added } => {
                let paths: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
                match entry {
                    GitEntry::ViewChanges => self.git_text(ctx, gitmenu::diff_title(&paths, lang), gitmenu::diff_cmd(&repo, &paths)),
                    GitEntry::Blame => {
                        if let Some(p) = paths.first() {
                            self.git_text(ctx, gitmenu::blame_title(p, lang), gitmenu::blame_cmd(&repo, p));
                        }
                    }
                    GitEntry::History | GitEntry::RepoHistory => {
                        let paths = if entry == GitEntry::RepoHistory { Vec::new() } else { paths };
                        self.open_history(ctx, repo, paths, one_file && entry == GitEntry::History);
                    }
                    GitEntry::Add => self.git_run(ctx, gitmenu::add(&repo, &paths, lang), root),
                    GitEntry::Unstage => self.git_run(ctx, gitmenu::unstage(&repo, &paths, lang), root),
                    GitEntry::ResolveOurs => self.git_run(ctx, gitmenu::resolve(&repo, &paths, true, lang), root),
                    GitEntry::ResolveTheirs => self.git_run(ctx, gitmenu::resolve(&repo, &paths, false, lang), root),
                    GitEntry::Untrack => self.git_run(ctx, gitmenu::untrack(&repo, &paths, lang), root),
                    GitEntry::Pull => self.git_run(ctx, gitmenu::pull(&repo, lang), root),
                    GitEntry::Fetch => self.git_run(ctx, gitmenu::fetch(&repo, lang), root),
                    GitEntry::Stash => self.git_run(ctx, gitmenu::stash(&repo, lang), root),
                    GitEntry::StashPop => self.git_run(ctx, gitmenu::stash_pop(&repo, lang), root),
                    GitEntry::Push => {
                        // GIT-13: a branch with nowhere to go yet is sent with `-u`.
                        let action = gitmenu::push(&repo, lang);
                        self.note = action.steps.first().map(gitmenu::running_text);
                        self.tools_spawn(ctx, String::new(), false, move |runner, _| {
                            let result = match App::git_steps(runner, &action, lang) {
                                Err((_, Some(stderr))) => match gitmenu::push_upstream(&repo, &stderr, &info, lang) {
                                    Some(again) => App::git_steps(runner, &again, lang).map_err(|e| e.0),
                                    None => App::git_steps(runner, &action, lang).map_err(|e| e.0),
                                },
                                other => other.map_err(|e| e.0),
                            };
                            Done::Git(GitDone::Ran { result, root })
                        });
                    }
                    GitEntry::Discard => {
                        self.ui_tools.git.discard = Some(GitAct::Entry { entry, items, one_file, added });
                    }
                    GitEntry::Ignore => {
                        self.tools_spawn(ctx, String::new(), false, move |_, _| {
                            let result = gitmenu::ignore(&repo.root, &items, lang).ok_or_else(|| (String::new(), String::new()));
                            Done::Git(GitDone::Ran { result, root })
                        });
                    }
                    GitEntry::Commit => {
                        self.ui_tools.git.commit = Some(CommitWin {
                            repo: repo.clone(),
                            files: None,
                            message: String::new(),
                            amend: false,
                            error: None,
                            focus: true,
                        });
                        let cmd = gitmenu::commit_list_cmd(&repo);
                        self.tools_spawn(ctx, String::new(), false, move |runner, _| {
                            let out = runner.run(&cmd, None, Some(git::QUERY_TIMEOUT), None).unwrap_or_default();
                            let files = gitmenu::commit_files(&git::parse_lines(&out.stdout).1);
                            Done::Git(GitDone::Files { root, files })
                        });
                    }
                    GitEntry::Lazygit => {
                        if let Some(cmd) = gitmenu::lazygit_cmd(&self.settings.text("terminal/command"), &self.path) {
                            if let Err(e) = self.runner().start(&cmd) {
                                self.note = Some(fill(tr(lang, "Falta el programa «%1»."), &[&e]));
                            }
                        }
                    }
                    GitEntry::Branch | GitEntry::Separator => {}
                }
            }
        }
    }

    /// GIT-08: each step if the one before went well. The error carries,
    /// besides the two texts, what git wrote as errors (for GIT-13).
    fn git_steps(runner: &Runner, action: &gitmenu::Action, lang: Lang) -> Result<String, ((String, String), Option<String>)> {
        for (i, step) in action.steps.iter().enumerate() {
            let last = i + 1 == action.steps.len();
            match runner.run(step, None, None, None) {
                Ok(out) if out.ok() => {}
                Ok(out) => return Err((gitmenu::failed_text(step, &out, last, lang), Some(out.stderr_text()))),
                Err(e) => {
                    let why = match e {
                        RunError::Missing(p) => fill(tr(lang, "Falta el programa «%1»."), &[&p]),
                        RunError::Io(e) => e,
                    };
                    return Err(((fill(tr(lang, "git %1 falló"), &[&gitmenu::subcommand(step)]), why), None));
                }
            }
        }
        Ok(action.done.clone())
    }

    /// An action of the menu on a thread, «git X…» meanwhile (GIT-08).
    fn git_run(&mut self, ctx: &egui::Context, action: gitmenu::Action, root: PathBuf) {
        let lang = self.lang;
        self.note = action.steps.first().map(gitmenu::running_text);
        self.tools_spawn(ctx, String::new(), false, move |runner, _| {
            let result = App::git_steps(runner, &action, lang).map_err(|e| e.0);
            Done::Git(GitDone::Ran { result, root })
        });
    }

    /// GIT-19: a command whose answer goes to a text window.
    fn git_text(&mut self, ctx: &egui::Context, title: String, cmd: Cmd) {
        let lang = self.lang;
        self.tools_spawn(ctx, String::new(), false, move |runner, _| {
            let text = match runner.run(&cmd, None, None, None) {
                Ok(out) if out.ok() => out.stdout_text(),
                Ok(out) => gitmenu::failed_text(&cmd, &out, true, lang).1,
                Err(_) => String::new(),
            };
            Done::Git(GitDone::Text { title, text })
        });
    }

    fn open_history(&mut self, ctx: &egui::Context, repo: Repo, paths: Vec<String>, one_file: bool) {
        let cmd = gitmenu::log_cmd(&repo, &paths, one_file);
        self.ui_tools.git.history = Some(HistoryWin {
            title: gitmenu::history_title(&paths, self.lang),
            repo,
            paths,
            one_file,
            rows: None,
            chosen: 0,
            shown: None,
            asking: None,
        });
        self.tools_spawn(ctx, String::new(), false, move |runner, _| {
            let out = runner.run(&cmd, None, None, None).unwrap_or_default();
            Done::Git(GitDone::Log(gitmenu::parse_log(&out.stdout_text())))
        });
    }

    /// GIT-14: the lower half, for the version chosen.
    fn history_show(&mut self, ctx: &egui::Context) {
        let Some(h) = &self.ui_tools.git.history else { return };
        let Some(row) = h.rows.as_ref().and_then(|r| r.get(h.chosen)) else { return };
        let Some(cmd) = gitmenu::show_cmd(&h.repo, &row.hash, &h.paths) else { return };
        let hash = row.hash.clone();
        self.tools_spawn(ctx, String::new(), false, move |runner, _| {
            let text = runner.run(&cmd, None, None, None).map(|o| o.stdout_text()).unwrap_or_default();
            Done::Git(GitDone::Show { hash, text })
        });
    }

    /// The state of the repository is asked again, and the panels listed.
    fn git_refresh(&mut self, ctx: &egui::Context, root: &Path) {
        let now = Instant::now();
        for w in self.ui_tools.git.watched.iter_mut() {
            if w.root.as_deref() == Some(root) || w.root.is_none() {
                w.scheduler.changed(false, now);
            }
        }
        // GIT-20: a new repository is looked for again.
        self.ui_tools.git.watched.retain(|w| w.root.is_some());
        self.ui_tools.git.menu = None;
        self.reload(ctx);
        self.each_other(|app| app.refresh(ctx));
    }

    pub(crate) fn git_done(&mut self, ctx: &egui::Context, id: u64, done: GitDone) {
        match done {
            GitDone::Status { folder, repo, status } => {
                let now = Instant::now();
                if let Some(w) = self.ui_tools.git.watched.iter_mut().find(|w| w.running == Some(id)) {
                    w.running = None;
                    if w.scheduler.finished(now) && w.folder == folder {
                        // GIT-05: git failed, no marks and no summary.
                        w.repo = repo;
                        w.status = status;
                    }
                }
            }
            GitDone::Menu { key, flags, info } => {
                if self.ui_tools.git.menu.as_ref().is_some_and(|m| m.0 == key) {
                    self.ui_tools.git.menu = Some((key, Some((flags, info))));
                }
            }
            GitDone::Ran { result, root } => {
                match result {
                    Ok(said) => self.note = Some(said),
                    // GIT-12: a .gitignore that cannot be written says nothing.
                    Err((line, _)) if line.is_empty() => {}
                    Err((line, detail)) => {
                        self.note = Some(line);
                        self.git_window("Git".to_string(), &detail);
                    }
                }
                self.git_refresh(ctx, &root);
            }
            GitDone::Text { title, text } => self.git_window(title, &text),
            GitDone::Log(rows) => {
                if let Some(h) = &mut self.ui_tools.git.history {
                    h.rows = Some(rows);
                    h.chosen = 0;
                }
                self.history_show(ctx);
            }
            GitDone::Show { hash, text } => {
                if let Some(h) = &mut self.ui_tools.git.history {
                    h.shown = Some((hash, text.lines().map(String::from).collect()));
                }
            }
            GitDone::Files { root, files } => {
                if let Some(c) = self.ui_tools.git.commit.as_mut().filter(|c| c.repo.root == root) {
                    c.files = Some(files);
                }
            }
            GitDone::LastMessage(text) => {
                if let Some(c) = self.ui_tools.git.commit.as_mut().filter(|c| c.message.trim().is_empty()) {
                    c.message = text.trim_end().to_string();
                }
            }
        }
    }

    fn git_window(&mut self, title: String, text: &str) {
        let id = self.ui_tools.git.next_text;
        self.ui_tools.git.next_text += 1;
        let lines = if text.trim().is_empty() {
            vec![gitmenu::no_changes_text(self.lang).to_string()]
        } else {
            text.lines().map(String::from).collect()
        };
        self.ui_tools.git.texts.push(TextWin { id, title, lines });
    }

    pub(crate) fn git_keys(&self) -> bool {
        let g = &self.ui_tools.git;
        g.ask_trust.is_some() || g.discard.is_some() || g.new_branch.is_some() || g.commit.is_some() || g.history.as_ref().is_some_and(|h| h.asking.is_some())
    }

    // ---- the windows ----

    /// GIT-19: the colour of a line of a diff, from the theme's palette.
    fn line_color(&self, line: &str) -> (Color32, bool) {
        let kind = gitmenu::line_kind(line);
        let t = &self.theme;
        let color = match kind.colour().map(|c| c.0) {
            Some(1) => t.red,
            Some(2) => t.green,
            Some(3) => t.yellow,
            Some(6) => t.cyan,
            _ => t.fg,
        };
        (c(color), kind == gitmenu::LineKind::Header)
    }

    /// Lines in the monospaced face, each in its colour; only those in sight are laid out.
    fn coloured_lines(&self, ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, lines: &[String]) {
        let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
        egui::ScrollArea::both()
            .id_salt(salt)
            .auto_shrink([false, false])
            .show_rows(ui, row_h, lines.len(), |ui, range| {
                for line in &lines[range] {
                    let (color, bold) = self.line_color(line);
                    let mut text = RichText::new(line.replace('\t', "    ")).monospace().color(color);
                    if bold {
                        text = text.strong();
                    }
                    ui.add(egui::Label::new(text).wrap_mode(egui::TextWrapMode::Extend));
                }
            });
    }

    pub(crate) fn git_windows(&mut self, ctx: &egui::Context) {
        let texts = std::mem::take(&mut self.ui_tools.git.texts);
        for win in texts {
            let mut open = true;
            egui::Window::new(&win.title)
                .id(egui::Id::unique(("texto git", win.id)))
                .open(&mut open)
                .default_size([900.0, 640.0])
                .show(ctx, |ui| self.coloured_lines(ui, ("lineas", win.id), &win.lines));
            if open {
                self.ui_tools.git.texts.push(win);
            }
        }
        self.history_window(ctx);
        self.commit_dialog(ctx);
        self.trust_dialog(ctx);
        self.discard_dialog(ctx);
        self.branch_dialog(ctx);
    }

    /// A question with «Sí» and «No»; «No» is what Intro and Esc say.
    fn yes_no(&self, ctx: &egui::Context, id: &str, title: &str, question: &str) -> Option<bool> {
        let mut answer = App::dialog_keys(ctx, true).map(|_| false);
        egui::Modal::new(egui::Id::unique(id)).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(440.0);
            self.heading(ui, title);
            ui.label(question);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.t("Sí")).clicked() {
                    answer = Some(true);
                }
                if ui.button(self.t("No")).clicked() {
                    answer = Some(false);
                }
            });
        });
        answer
    }

    fn trust_dialog(&mut self, ctx: &egui::Context) {
        let Some((root, act)) = self.ui_tools.git.ask_trust.take() else { return };
        match self.yes_no(ctx, "confiar", "Git", &git::Trust::question(&root, self.lang)) {
            Some(true) => {
                self.trust_root(&root);
                if let Some(repo) = self.git_repo() {
                    self.git_do(ctx, Repo { trusted: true, ..repo }, act);
                }
            }
            Some(false) => {}
            None => self.ui_tools.git.ask_trust = Some((root, act)),
        }
    }

    /// GIT-18: the question, then the state of the selection, then the restore.
    fn discard_dialog(&mut self, ctx: &egui::Context) {
        let Some(act) = self.ui_tools.git.discard.take() else { return };
        let GitAct::Entry { items, added, .. } = &act else { return };
        let paths: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
        let (title, question) = gitmenu::discard_question(&paths, *added, self.lang);
        match self.yes_no(ctx, "descartar", &title, &question) {
            Some(true) => {
                let Some(repo) = self.git_repo() else { return };
                let trusted = repo.trusted || self.trust().is_trusted(&repo.root);
                let (repo, lang, root) = (Repo { trusted, ..repo }, self.lang, self.git_repo().map(|r| r.root).unwrap_or_default());
                self.note = Some("git restore…".to_string());
                self.tools_spawn(ctx, String::new(), false, move |runner, _| {
                    let out = runner
                        .run(&gitmenu::selection_status_cmd(&repo, &paths), None, Some(git::QUERY_TIMEOUT), None)
                        .unwrap_or_default();
                    let action = gitmenu::discard(&repo, &git::parse_lines(&out.stdout).1, lang);
                    let result = App::git_steps(runner, &action, lang).map_err(|e| e.0);
                    Done::Git(GitDone::Ran { result, root })
                });
            }
            Some(false) => {}
            None => self.ui_tools.git.discard = Some(act),
        }
    }

    /// GIT-11: «Nombre de la rama:».
    fn branch_dialog(&mut self, ctx: &egui::Context) {
        let Some((mut name, mut focus)) = self.ui_tools.git.new_branch.take() else {
            return;
        };
        let mut answer = App::dialog_keys(ctx, true);
        egui::Modal::new(egui::Id::unique("rama nueva")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(380.0);
            self.heading(ui, self.t("Nueva rama…"));
            ui.label(gitmenu::new_branch_question(self.lang));
            App::field(ui, &mut name, "rama", false, &mut focus);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.t("Crear")).clicked() {
                    answer = Some(true);
                }
                if ui.button(self.t("Cancelar")).clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                if let Some(repo) = self.git_repo() {
                    let trusted = Repo { trusted: true, ..repo };
                    if let Some(action) = gitmenu::new_branch(&trusted, &name, self.lang) {
                        self.git_run(ctx, action, trusted.root.clone());
                    }
                }
            }
            Some(false) => {}
            None => self.ui_tools.git.new_branch = Some((name, focus)),
        }
    }

    /// GIT-14, GIT-15.
    fn history_window(&mut self, ctx: &egui::Context) {
        let Some(mut h) = self.ui_tools.git.history.take() else { return };
        if let Some((question, row)) = h.asking.take() {
            match self.yes_no(ctx, "restaurar versión", self.t("Restaurar esta versión…"), &question) {
                Some(true) => {
                    let path = h.paths.first().cloned().unwrap_or_default();
                    self.acts.push(super::super::Act::UiTools(Act::Git(GitAct::Restore { row, path })));
                }
                Some(false) => {}
                None => h.asking = Some((question, row)),
            }
        }
        let mut open = true;
        let mut chose = None;
        let lang = self.lang;
        egui::Window::new(&h.title)
            .id(egui::Id::unique("historial git"))
            .open(&mut open)
            .default_size([980.0, 700.0])
            .show(ctx, |ui| {
                let top = (ui.available_height() * 250.0 / 700.0).max(120.0);
                egui::ScrollArea::vertical()
                    .id_salt("versiones")
                    .max_height(top)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("versiones tabla").striped(true).num_columns(4).show(ui, |ui| {
                            for title in ["Versión", "Fecha", "Autor", "Descripción"] {
                                ui.strong(self.t(title));
                            }
                            ui.end_row();
                            match &h.rows {
                                None => drop(ui.label(self.t("Cargando…"))),
                                Some(rows) => {
                                    for (i, row) in rows.iter().enumerate() {
                                        if ui.selectable_label(i == h.chosen, RichText::new(&row.hash).monospace()).clicked() {
                                            chose = Some(i);
                                        }
                                        ui.label(&row.date);
                                        ui.label(&row.author);
                                        ui.label(&row.subject);
                                        ui.end_row();
                                    }
                                }
                            }
                        });
                    });
                ui.separator();
                if h.one_file && h.paths.len() == 1 {
                    let row = h.rows.as_ref().and_then(|r| r.get(h.chosen)).cloned();
                    if ui.add_enabled(row.is_some(), egui::Button::new(self.t("Restaurar esta versión…"))).clicked() {
                        if let Some(row) = row {
                            if let Some((question, _)) = gitmenu::restore_version(&h.repo, &row, &h.paths[0], lang) {
                                h.asking = Some((question, row));
                            }
                        }
                    }
                }
                let lines = h.shown.as_ref().map(|s| s.1.clone()).unwrap_or_default();
                self.coloured_lines(ui, "versión", &lines);
            });
        if !open {
            return;
        }
        let again = chose.is_some_and(|i| i != h.chosen);
        if let Some(i) = chose {
            h.chosen = i;
        }
        self.ui_tools.git.history = Some(h);
        if again {
            self.history_show(ctx);
        }
    }

    /// GIT-16, GIT-17: «Confirmar cambios».
    fn commit_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut win) = self.ui_tools.git.commit.take() else { return };
        let lang = self.lang;
        let mut answer = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)).then_some(false);
        let mut ask_last = false;
        egui::Modal::new(egui::Id::unique("confirmar")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(688.0);
            self.heading(ui, self.t("Confirmar cambios"));
            match &mut win.files {
                None => drop(ui.label(self.t("Cargando…"))),
                Some(files) => {
                    ui.label(gitmenu::commit_heading(files, lang));
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for f in files.iter_mut() {
                            let label = f.label(lang);
                            ui.checkbox(&mut f.ticked, label);
                        }
                    });
                }
            }
            ui.add_space(6.0);
            let resp = ui.add(
                egui::TextEdit::multiline(&mut win.message)
                    .id(egui::Id::unique("mensaje de confirmación"))
                    .desired_rows(5)
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut win.focus) {
                resp.request_focus();
            }
            if ui.checkbox(&mut win.amend, self.t("Corregir la última confirmación (amend)")).changed() && win.amend && win.message.trim().is_empty() {
                ask_last = true;
            }
            if let Some(e) = &win.error {
                ui.label(RichText::new(e).color(c(self.theme.red)));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(win.files.is_some(), egui::Button::new(self.t("Confirmar"))).clicked() {
                    answer = Some(true);
                }
                if ui.button(self.t("Cancelar")).clicked() {
                    answer = Some(false);
                }
            });
        });
        if ask_last {
            let cmd = gitmenu::last_message_cmd(&win.repo);
            self.tools_spawn(ctx, String::new(), false, move |runner, _| {
                let text = runner
                    .run(&cmd, None, Some(git::QUERY_TIMEOUT), None)
                    .map(|o| o.stdout_text())
                    .unwrap_or_default();
                Done::Git(GitDone::LastMessage(text))
            });
        }
        match answer {
            Some(true) => {
                let ticked: Vec<gitmenu::CommitFile> = win.files.iter().flatten().filter(|f| f.ticked).cloned().collect();
                let merging = gitmenu::is_merging(&win.repo.root);
                match gitmenu::commit(&win.repo, &win.message, win.amend, &ticked, merging, lang) {
                    gitmenu::Commit::NoMessage(text) => {
                        win.error = Some(text);
                        self.ui_tools.git.commit = Some(win);
                    }
                    gitmenu::Commit::Nothing => {}
                    gitmenu::Commit::Run(action) => self.git_run(ctx, action, win.repo.root.clone()),
                }
            }
            Some(false) => {}
            None => self.ui_tools.git.commit = Some(win),
        }
    }
}
