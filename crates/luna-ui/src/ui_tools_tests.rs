//! Window tests of the tools (ui_tools.rs and ui_tools_git.rs): each on a
//! folder of its own. git is run for real, on repositories the tests make,
//! with none of the user's git settings; nothing else is ever started (the
//! [`Runner`] writes it down instead).

use super::super::window_tests::{window, Window};
use super::git_part::GitAct;
use super::*;
use egui::accesskit::Role;
use egui::Modifiers;
use egui_kittest::kittest::Queryable as _;
use luna_core::gitmenu::Entry as GitEntry;

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;

/// Plain git, as a user at a terminal, with no settings of the user's.
fn git(dir: &Path, args: &[&str]) -> String {
    let home = dir.parent().unwrap().join("casa-git");
    std::fs::create_dir_all(&home).unwrap();
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &home)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Ana")
        .env("GIT_AUTHOR_EMAIL", "ana@example.org")
        .env("GIT_COMMITTER_NAME", "Ana")
        .env("GIT_COMMITTER_EMAIL", "ana@example.org")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A repository in `repo/` of the window's folder, with `a.txt` and
/// `b.txt` committed, entered by the window.
fn window_in_repo(test: &str) -> (Window, PathBuf) {
    let w = window(test, 2, &["repo/a.txt", "repo/b.txt"]);
    let repo = w.dir.join("repo");
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "primero"]);
    (w.enter(&repo), repo)
}

impl Window {
    fn enter(mut self, folder: &Path) -> Window {
        let ctx = self.h.ctx.clone();
        let folder = folder.to_path_buf();
        self.app_mut().go(&ctx, folder);
        self.settle();
        self
    }

    fn act(&mut self, act: Act) {
        self.app_mut().acts.push(super::super::Act::UiTools(act));
        self.h.step();
        self.h.step();
        self.h.step();
    }

    fn press(&mut self, role: Role, label: &str) {
        self.h.get_by_role_and_label(role, label).click();
        self.h.step();
        self.h.step();
        self.h.step();
    }

    fn menu(&mut self, item: &str, entry: &str) {
        self.h.get_by_label(item).click_secondary();
        self.h.step();
        self.h.step();
        self.press(Role::MenuItem, entry);
    }

    /// Until the threads of the tools and the jobs are over and the folder is listed.
    fn until_tools_end(&mut self) {
        self.until("the tools", |a| {
            a.ui_tools.busy.is_empty() && a.jobs.is_empty() && !a.loading && a.acts.is_empty()
        });
    }

    fn until_git(&mut self) {
        self.until("git's answer", |a| a.ui_tools_status().is_some());
    }

    fn log(&self) -> Vec<String> {
        self.app().ui_tools.log.lock().unwrap().clone()
    }

    fn name_color(&self, name: &str) -> Color32 {
        let e = self.app().shown.iter().find(|e| e.display_name() == name).unwrap().clone();
        self.app().name_color(&e)
    }
}

#[test]
fn arc_20_compress_two_files_from_the_menu_and_extract_them() {
    let mut w = window("comprimir", 2, &["a.txt", "b.txt"]);
    w.click("a.txt", NONE);
    w.click("b.txt", CTRL);
    w.menu("b.txt", "Comprimir…");
    // ARC-20: the question names the folder, and .zip is the first choice.
    assert!(w.h.query_by_label("Formato de «carpeta»:").is_some());
    w.press(Role::Button, "Comprimir");
    w.until_tools_end();
    assert_eq!(w.on_disk(), "a.txt b.txt carpeta.zip");
    assert_eq!(w.app().note.as_deref(), Some("Creado «carpeta.zip»"));
    assert_eq!(w.selected(), "carpeta.zip"); // ARC-21: what was made is selected
                                             // ARC-22: «Extraer aquí» puts it in a folder of its own.
    std::fs::remove_file(w.dir.join("a.txt")).unwrap();
    std::fs::remove_file(w.dir.join("b.txt")).unwrap();
    w.settle();
    w.menu("carpeta.zip", "Extraer aquí");
    w.until_tools_end();
    assert_eq!(w.on_disk(), "carpeta carpeta.zip");
    assert_eq!(std::fs::read(w.dir.join("carpeta/a.txt")).unwrap(), b"hola");
    assert!(w.dir.join("carpeta/b.txt").is_file());
    assert_eq!(w.app().note.as_deref(), Some("Extraído en «carpeta»"));
    assert_eq!(w.selected(), "carpeta");
    // Nothing but Rust did it.
    assert!(w.log().is_empty(), "{:?}", w.log());
}

#[test]
fn gpg_nothing_of_gpg_runs_in_the_tests() {
    let mut w = window("cifrar", 2, &["a.txt"]);
    w.click("a.txt", NONE);
    w.menu("a.txt", "Comprimir y cifrar…");
    assert!(w.h.query_by_label("Cifrar «a.txt»").is_some());
    // GPG-14: two passwords that differ do not go on.
    if let Some(ask) = &mut w.app_mut().ui_tools.encrypt {
        ask.password.0 = "secreto".into();
    }
    w.press(Role::Button, "Cifrar");
    assert!(w.app().ui_tools.encrypt.is_some());
    assert!(w.h.query_by_label("Las contraseñas no coinciden o están vacías.").is_some());
    if let Some(ask) = &mut w.app_mut().ui_tools.encrypt {
        ask.repeat.0 = "secreto".into();
    }
    w.press(Role::Button, "Cifrar");
    w.until_tools_end();
    assert!(w.app().ui_tools.encrypt.is_none(), "the dialog and its passwords are gone");
    // GPG-03: the password is in no command; and gpg was only written down.
    let log = w.log();
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(log[0].starts_with("gpg --encrypt") && log[0].ends_with("a.txt.gpg"), "{log:?}");
    assert!(!log.iter().any(|l| l.contains("secreto")));
    assert_eq!(w.on_disk(), "a.txt");
}

#[test]
fn git_04_marks_and_the_branch_in_the_status_bar() {
    let (mut w, repo) = window_in_repo("git-marcas");
    w.until_git();
    assert!(w.app().status_text().contains("main  ·  sin cambios"), "{}", w.app().status_text());
    std::fs::write(repo.join("b.txt"), "otra cosa").unwrap();
    std::fs::write(repo.join("c.txt"), "nuevo").unwrap();
    // MOD-57: the watcher asks again, 700 ms after the change.
    w.until("the marks", |a| a.ui_tools_status().is_some_and(|s| s.ends_with("2 cambios")));
    w.settle();
    let t = w.app().theme.clone();
    assert_eq!(w.name_color("b.txt"), c(t.yellow));
    assert_eq!(w.name_color("c.txt"), c(t.green));
    assert_eq!(w.name_color("a.txt"), c(t.fg));
    assert!(w.app().status_text().contains("main  ·  2 cambios"), "{}", w.app().status_text());
    // MOD-62: out of the repository, no marks and no summary.
    let parent = w.dir.clone();
    let w = w.enter(&parent);
    assert!(w.app().ui_tools_status().is_none());
    // The git status of the window, hardened (GIT-02).
    let log = w.log();
    assert!(
        log.iter()
            .any(|l| l.contains("-c core.fsmonitor=false") && l.contains("status --porcelain=v1 -z -b")),
        "{log:?}"
    );
}

#[cfg(unix)]
#[test]
fn git_a_hostile_repository_runs_nothing_when_shown() {
    use std::os::unix::fs::PermissionsExt as _;
    let w = window("git-hostil", 2, &["repo/a.txt"]);
    let repo = w.dir.join("repo");
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "primero"]);
    // What an unpacked archive could bring: a fsmonitor, a filter, a hook.
    let base = w.dir.parent().unwrap().to_path_buf();
    let mut marks = Vec::new();
    for name in ["fsmonitor", "filtro", "gancho"] {
        let mark = base.join(format!("SE-EJECUTO-{name}"));
        let script = base.join(format!("{name}.sh"));
        std::fs::write(&script, format!("#!/bin/sh\n: > '{}'\ncat 2>/dev/null\nexit 0\n", mark.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        marks.push(mark);
    }
    git(&repo, &["config", "core.fsmonitor", &base.join("fsmonitor.sh").to_string_lossy()]);
    git(&repo, &["config", "filter.malo.clean", &base.join("filtro.sh").to_string_lossy()]);
    std::fs::write(repo.join(".gitattributes"), "* filter=malo\n").unwrap();
    let hook = repo.join(".git/hooks/post-index-change");
    std::fs::copy(base.join("gancho.sh"), &hook).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(repo.join("a.txt"), "cambiado").unwrap();
    let mut w = w.enter(&repo);
    w.until_git();
    assert!(w.app().status_text().contains("main  ·  2 cambios"), "{}", w.app().status_text());
    for m in &marks {
        assert!(!m.exists(), "{} ran", m.display());
    }
    // Nor does what the menu asks.
    w.click("a.txt", NONE);
    w.h.get_by_label("a.txt").click_secondary();
    w.h.step();
    w.until("the menu of git", |a| a.ui_tools.git.menu.as_ref().is_some_and(|m| m.1.is_some()));
    for m in &marks {
        assert!(!m.exists(), "{} ran", m.display());
    }
}

#[test]
fn git_an_action_that_needs_trust_asks_first() {
    let (mut w, repo) = window_in_repo("git-confianza");
    std::fs::write(repo.join("b.txt"), "otra cosa").unwrap();
    w.until_git();
    let entry = |entry| GitAct::Entry {
        entry,
        items: vec![("b.txt".into(), false)],
        one_file: true,
        added: false,
    };
    w.act(Act::Git(entry(GitEntry::Add)));
    // Asked, and nothing done.
    assert!(w.app().ui_tools.git.ask_trust.is_some());
    assert!(!w.log().iter().any(|l| l.contains(" add ")));
    w.press(Role::Button, "No");
    assert!(w.app().ui_tools.git.ask_trust.is_none());
    assert_eq!(git(&repo, &["status", "--porcelain"]), " M b.txt\n");
    // Yes: done, and remembered in a file beside the settings.
    w.act(Act::Git(entry(GitEntry::Add)));
    w.press(Role::Button, "Sí");
    w.until_tools_end();
    assert_eq!(w.app().note.as_deref(), Some("Añadido al índice: «b.txt»"));
    assert_eq!(git(&repo, &["status", "--porcelain"]), "M  b.txt\n");
    let kept = std::fs::read_to_string(w.dir.parent().unwrap().join("git-confiados")).unwrap();
    assert_eq!(kept.trim(), repo.to_string_lossy());
    // Not asked again.
    w.act(Act::Git(entry(GitEntry::Unstage)));
    assert!(w.app().ui_tools.git.ask_trust.is_none());
    w.until_tools_end();
    assert_eq!(git(&repo, &["status", "--porcelain"]), " M b.txt\n");
    // What only shows asks nothing, even in a repository not trusted.
    w.app_mut().ui_tools.git.trust = Some(Default::default());
    if let Some(v) = w.app_mut().ui_tools.git.watched.iter_mut().find(|v| v.repo.is_some()) {
        v.repo.as_mut().unwrap().trusted = false;
    }
    w.act(Act::Git(entry(GitEntry::ViewChanges)));
    assert!(w.app().ui_tools.git.ask_trust.is_none());
    w.until_tools_end();
    assert!(w.h.query_by_label("+otra cosa").is_some());
}

#[test]
fn git_16_the_commit_dialog_commits_what_is_ticked() {
    let (mut w, repo) = window_in_repo("git-commit");
    std::fs::write(w.dir.parent().unwrap().join("git-confiados"), format!("{}\n", repo.display())).unwrap();
    w.app_mut().ui_tools.git.trust = None; // read again from the file
    std::fs::write(repo.join("a.txt"), "uno").unwrap();
    std::fs::write(repo.join("b.txt"), "dos").unwrap();
    w.until_git();
    w.act(Act::Git(GitAct::Entry {
        entry: GitEntry::Commit,
        items: Vec::new(),
        one_file: false,
        added: false,
    }));
    assert!(w.app().ui_tools.git.ask_trust.is_none(), "trusted by the file");
    w.until("the files to commit", |a| a.ui_tools.git.commit.as_ref().is_some_and(|c| c.files.is_some()));
    // Nothing in the index: everything starts ticked (GIT-16).
    w.h.step();
    w.type_text("Solo b"); // the message has the focus when it opens
    w.h.get_by_label("a.txt   (modificado)").click();
    w.h.step();
    w.press(Role::Button, "Confirmar");
    w.until_tools_end();
    assert_eq!(w.app().note.as_deref(), Some("Cambios confirmados"));
    let last = git(&repo, &["log", "-1", "--format=%s", "--name-only"]);
    assert_eq!(last.split_whitespace().collect::<Vec<_>>(), ["Solo", "b", "b.txt"]);
    assert_eq!(git(&repo, &["status", "--porcelain"]), " M a.txt\n");
}

#[test]
fn cmp_the_two_panels_compared_and_one_row_copied() {
    let mut w = window(
        "comparar",
        2,
        &["A/solo.txt", "A/viejo.txt", "A/igual.txt", "B/viejo.txt", "B/igual.txt", "B/de-b.txt"],
    );
    let (a, b) = (w.dir.join("A"), w.dir.join("B"));
    let at = |p: PathBuf, secs: u64| {
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
    };
    for (side, name, secs) in [
        (&a, "igual.txt", 1_000_000),
        (&b, "igual.txt", 1_000_000),
        (&a, "viejo.txt", 2_000_000),
        (&b, "viejo.txt", 1_000_000),
    ] {
        at(side.join(name), secs);
    }
    let ctx = w.h.ctx.clone();
    w.app_mut().go(&ctx, a.clone());
    w.settle();
    w.key(NONE, Key::F3);
    w.settle();
    w.app_mut().go(&ctx, b.clone());
    w.settle();
    w.key(NONE, Key::F6);
    w.settle();
    assert_eq!(
        (w.app().path.clone(), w.app().other_path().map(Path::to_path_buf)),
        (a.clone(), Some(b.clone()))
    );
    w.act(Act::Compare);
    w.until("the comparison", |a| a.ui_tools.compare.as_ref().is_some_and(|c| c.rows.is_some()));
    let states = |w: &Window| {
        let rows = w.app().ui_tools.compare.as_ref().unwrap().rows.clone().unwrap();
        rows.iter().map(|r| (r.path.clone(), r.state)).collect::<Vec<_>>()
    };
    use compare::State::*;
    assert_eq!(
        states(&w),
        [
            ("de-b.txt".into(), OnlyB),
            ("igual.txt".into(), Same),
            ("solo.txt".into(), OnlyA),
            ("viejo.txt".into(), NewerA)
        ]
    );
    // CMP-05: the same ones only when asked.
    assert_eq!(w.h.query_all_by_label("igual.txt").count(), 2, "only the two panels show it");
    assert!(w.h.query_by_label("Solo en «A»").is_some() && w.h.query_by_label("Más nuevo en «A»").is_some());
    // Only «solo.txt» ticked, copied to B.
    if let Some(win) = &mut w.app_mut().ui_tools.compare {
        win.unticked.extend(["viejo.txt".to_string(), "de-b.txt".to_string()]);
    }
    w.h.step();
    let label = w.app().drawable("Copiar a «B» →");
    w.press(Role::Button, &label);
    w.until_tools_end();
    w.until("the comparison again", |a| {
        a.ui_tools.compare.as_ref().is_some_and(|c| c.rows.is_some() && c.copying.is_empty())
    });
    assert_eq!(std::fs::read(b.join("solo.txt")).unwrap(), b"hola");
    assert!(states(&w).contains(&("solo.txt".into(), Same)));
    assert!(states(&w).contains(&("viejo.txt".into(), NewerA)), "what was unticked is not copied");
    assert!(!a.join("de-b.txt").exists());
}

#[cfg(unix)]
#[test]
fn act_05_an_action_for_the_selection() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut w = window("acciones", 2, &["a.txt", "foto.png"]);
    let dir = w.dir.parent().unwrap().join("acciones");
    std::fs::create_dir_all(&dir).unwrap();
    for (file, header) in [
        ("contar.sh", "# Nombre: Contar palabras\n# Tipos: text/*\n"),
        ("girar.sh", "# Nombre: Girar fotos\n# Tipos: image/*\n"),
    ] {
        std::fs::write(dir.join(file), format!("#!/bin/sh\n{header}wc -w \"$@\"\n")).unwrap();
        std::fs::set_permissions(dir.join(file), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    w.click("a.txt", NONE);
    w.h.get_by_label("a.txt").click_secondary();
    w.h.step();
    w.h.step();
    w.h.get_by_label("       Acciones").click();
    w.h.step();
    w.h.step();
    assert!(w.h.query_by_label("Contar palabras").is_some());
    assert!(w.h.query_by_label("Girar fotos").is_none(), "it is for images");
    assert!(w.h.query_by_label("Abrir la carpeta de acciones").is_some());
    w.press(Role::MenuItem, "Contar palabras");
    w.until_tools_end();
    // ACT-06: the script with the selection, in the folder; written down, not run.
    let log = w.log();
    assert_eq!(log, [format!("{} {}", dir.join("contar.sh").display(), w.dir.join("a.txt").display())]);
    assert_eq!(w.app().note, None);
}
