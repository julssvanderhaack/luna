//! Git (GIT): su submenú del clic derecho, la rama en la barra de estado y las órdenes, que van
//! en segundo plano. Las ventanas están en `git_dlg`.

use crate::app::{Action, LunaApp};
use crate::chores::{Done, Load};
use crate::git_dlg::GitWindow;
use crate::lineicons::{self, Icon};
use crate::menus::{self, Menu};
use crate::pane::Pane;
use crate::widgets::{line, text_w, Look};
use egui::{pos2, Id, Popup, Rect, RectAlign, Sense, Ui};
use luna_core::i18n::{tr, trf};
use luna_core::places::same_path;
use luna_core::Entry;
use luna_integrations::git::{self, GitRequest, MenuInfo};
use std::path::{Path, PathBuf};

/// Lo que se sabe del repositorio para su menú: se mira al abrirlo, no en cada fotograma.
#[derive(Default)]
pub struct GitMenu {
    /// De qué menú es, y cuándo se pintó por última vez.
    of: &'static str,
    pass: u64,
    root: Option<PathBuf>,
    info: Option<Load<(MenuInfo, Vec<String>)>>,
}

impl LunaApp {
    /// El repositorio de la carpeta que enseña `p`, si está en uno. En la red no se mira: si el
    /// equipo no contesta, Luna se pararía.
    fn repo_of(&self, ctx: &egui::Context, of: &'static str, p: &Pane) -> Option<PathBuf> {
        let dir = p.loc.dir().filter(|d| self.has_git && !self.is_network(d))?;
        let pass = ctx.cumulative_pass_nr();
        let mut g = self.git_menu.borrow_mut();
        if g.of != of || g.pass + 1 < pass {
            let root = p.git.as_ref().map(|s| s.root.clone()).or_else(|| git::find_root(dir));
            *g = GitMenu { of, pass, root, info: None };
        }
        g.pass = pass;
        g.root.clone()
    }

    pub fn browse_git(&mut self, ctx: &egui::Context) {
        if let Some(root) = self.repo_of(ctx, "explorar git", self.pane()) {
            self.open_git(GitWindow::Browse(root));
        } else {
            self.set_status(if self.has_git { tr("La carpeta activa no está en un repositorio Git.") } else { tr("Git no está instalado.") });
        }
    }

    /// El submenú «Git» de lo seleccionado.
    pub fn git_item_menu(&self, m: &mut Menu, p: &Pane, sel: &[&Entry], acts: &mut Vec<Action>) {
        let Some(root) = self.repo_of(m.ui.ctx(), "lo seleccionado", p) else { return };
        m.sep();
        m.sub("Git", |m| self.git_items(m, &root, p, sel, acts));
        m.sep();
    }

    /// Y el de la carpeta; si no está en ningún repositorio, se puede crear uno.
    pub fn git_folder_menu(&self, m: &mut Menu, p: &Pane, acts: &mut Vec<Action>) {
        let Some(dir) = p.loc.dir().filter(|d| self.has_git && !self.is_network(d)) else { return };
        if let Some(root) = self.repo_of(m.ui.ctx(), "la carpeta", p) {
            m.sub("Git", |m| self.git_items(m, &root, p, &[], acts));
        } else if m.item(tr("Crear repositorio git aquí"), "") {
            acts.push(Action::Git(GitRequest::new(dir, &["init"])));
        }
    }

    /// Lo que se puede hacer con `sel` (nada, en el de la carpeta) y con el repositorio
    /// (GIT-09…11).
    fn git_items(&self, m: &mut Menu, root: &Path, p: &Pane, sel: &[&Entry], acts: &mut Vec<Action>) {
        let mut g = self.git_menu.borrow_mut();
        let load = g.info.get_or_insert_with(|| {
            let (repo, rels) = (self.trust.repo(root), sel.iter().filter_map(|e| git::rel_path(root, &e.path)).collect::<Vec<_>>());
            Load::new(&self.waker, move |_| (git::menu_info(&repo, &rels), rels))
        });
        let Some((info, rels)) = load.get() else {
            m.item_if(false, tr("Cargando…"), "");
            return;
        };
        if !rels.is_empty() {
            git_selection(m, root, info, rels, sel, acts);
            m.sep();
        }
        let req = |args: &[&str]| Action::Git(GitRequest::new(root, args));
        if m.item(tr("Confirmar cambios (commit)…"), "") {
            acts.push(Action::GitWindow(GitWindow::commit(root)));
        }
        if info.remotes {
            if m.item(tr("Traer cambios (pull)"), "") {
                acts.push(req(&["pull", "--ff-only"]));
            }
            if m.item(tr("Enviar cambios (push)"), "") {
                acts.push(req(&["luna:push"]));
            }
            if m.item(tr("Actualizar remotos (fetch)"), "") {
                acts.push(req(&["fetch", "--all", "--prune"]));
            }
        }
        let branch = if info.current.is_empty() { tr("Rama") } else { trf("Rama: %1", &[&info.current]) };
        m.sub(branch, |m| {
            for b in &info.branches {
                let on = *b == info.current;
                if m.pick(on, b, "") && !on {
                    acts.push(req(&["switch", b]));
                }
            }
            m.sep();
            if m.item(tr("Nueva rama…"), "") {
                acts.push(Action::NewBranch(root.to_path_buf()));
            }
        });
        if m.item(tr("Guardar cambios aparte (stash)"), "") {
            acts.push(req(&["stash", "push", "--include-untracked", "-m", "Luna"]));
        }
        if info.stash && m.item(tr("Recuperar lo guardado (stash pop)"), "") {
            acts.push(req(&["stash", "pop"]));
        }
        m.sep();
        if m.item(tr("Historial del repositorio…"), "") {
            acts.push(Action::GitWindow(GitWindow::History { root: root.to_path_buf(), rels: Vec::new(), file: false }));
        }
        if let Some(dir) = p.loc.dir().filter(|_| git::has_lazygit()) {
            if m.item(tr("Abrir lazygit"), "") {
                acts.push(Action::LazyGit(dir.to_path_buf()));
            }
        }
    }

    // ---- De quién es uno de fiar ----

    /// Lo que hace git al confirmar, traer o enviar pasa por los programas que diga el propio
    /// repositorio: la primera vez se pregunta. Devuelve el repositorio que `a` toca, si el
    /// usuario aún no ha dicho que se fía de él.
    pub fn untrusted(&self, a: &Action) -> Option<PathBuf> {
        let root = match a {
            Action::Git(req) if req.needs_trust() => req.dir.clone(),
            Action::GitWindow(GitWindow::Commit { root, .. }) | Action::NewBranch(root) => root.clone(),
            Action::LazyGit(dir) => git::find_root(dir)?,
            // Antes de preguntar si se descartan los cambios, por ejemplo.
            Action::Ask { then, .. } => return self.untrusted(then),
            _ => return None,
        };
        (!self.trust.has(&root)).then_some(root)
    }

    pub fn ask_trust(&mut self, root: &Path, then: Action) {
        let name = root.file_name().unwrap_or(root.as_os_str()).to_string_lossy().into_owned();
        let text = trf(
            "Para esto, git ejecuta los programas que diga el repositorio «%1»: ganchos, filtros y órdenes de conexión.\n\nSi lo has creado o clonado tú, es lo normal. Si viene de un comprimido o de un disco de otra persona, mejor no.\n\nSolo se pregunta una vez por repositorio.",
            &[&name],
        );
        self.confirm(tr("¿Te fías de este repositorio?"), text, tr("Me fío"), Action::Trust(root.to_path_buf(), Some(Box::new(then))));
    }

    pub fn trust_repo(&mut self, ctx: &egui::Context, root: &Path, then: Option<Action>) {
        if let Err(e) = self.trust.add(root) {
            // Vale para esta vez, pero no se ha podido apuntar.
            self.set_status(trf("No se pudo guardar: %1", &[&luna_platform::io_error_text(&e)]));
        }
        // Con sus filtros, el estado puede ser otro.
        let now = std::time::Instant::now();
        for p in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
            if p.git.as_ref().is_some_and(|g| same_path(&g.root, root)) {
                p.git_at = Some(now);
            }
        }
        if let Some(a) = then {
            self.apply(ctx, a);
        }
    }

    /// Deja de fiarse de todos: se volverá a preguntar.
    pub fn forget_trust(&mut self) {
        if let Err(e) = self.trust.forget() {
            self.set_status(trf("No se pudo guardar: %1", &[&luna_platform::io_error_text(&e)]));
        }
        let now = std::time::Instant::now();
        self.tabs.iter_mut().flat_map(|t| &mut t.panes).filter(|p| p.git.is_some()).for_each(|p| p.git_at = Some(now));
    }

    /// Lanza una orden: se dice cuál es, y al acabar, qué ha hecho (GIT-08).
    pub fn run_git(&mut self, req: GitRequest) {
        let trust = self.trust.clone();
        self.chore(trf("git %1…", &[&req.sub]), move |t| match git::run(&req, &trust, &t.cancel) {
            // El que acaba de crear es suyo.
            Ok(said) => Done { after: (req.sub == "init").then(|| Action::Trust(req.dir.clone(), None)), ..Done::ok(said) },
            Err(why) => {
                let mut d = Done::failed(t, "Git".into(), trf("git %1 falló", &[&req.sub]), vec![why]);
                // Lo escrito para explicar los cambios no se pierde: vuelve su ventana.
                d.after = GitWindow::again(&req).map(Action::GitWindow).filter(|_| d.notice.is_some());
                d
            }
        });
    }

    /// Recoge el estado de cada panel y, si algo cambia en el repositorio, lo vuelve a pedir
    /// (GIT-03). `changed`: las carpetas vigiladas en las que ha cambiado algo.
    pub fn pump_git(&mut self, ctx: &egui::Context, changed: &[PathBuf]) {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        for p in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
            if let Some(status) = p.git_load.as_mut().and_then(|(_, l)| l.get()).map(std::mem::take) {
                p.git_load = None;
                p.git = status;
                // Se vigila `.git` (si es una carpeta): ahí están la rama y el índice.
                let want = p.git.as_ref().map(|g| g.root.join(".git")).filter(|d| d.is_dir());
                if p.git_watched != want {
                    if let Some(d) = p.git_watched.take() {
                        self.watcher.unwatch(&d);
                    }
                    if let Some(d) = &want {
                        self.watcher.watch(d);
                    }
                    p.git_watched = want;
                }
                if std::mem::take(&mut p.git_again) {
                    p.git_at = Some(now);
                }
            }
            if p.git_watched.as_ref().is_some_and(|d| changed.iter().any(|c| same_path(c, d))) {
                p.git_at = Some(now + Duration::from_millis(700));
            }
        }
        for t in 0..self.tabs.len() {
            for i in 0..self.tabs[t].panes.len() {
                let Some(at) = self.tabs[t].panes[i].git_at else { continue };
                if at > now {
                    ctx.request_repaint_after(at - now);
                    continue;
                }
                let mut p = std::mem::replace(&mut self.tabs[t].panes[i], Pane::new(0, luna_core::Location::Computer, 0));
                p.git_at = None;
                self.load_git(&mut p);
                self.tabs[t].panes[i] = p;
            }
        }
    }

    /// Pide el estado de git de la carpeta de `p` (PAN-75…79). Uno a la vez: si cambia algo
    /// mientras se lee, se pide otro al acabar.
    pub fn load_git(&mut self, p: &mut Pane) {
        let Some(dir) = p.loc.dir().filter(|_| self.has_git) else {
            p.git = None;
            p.git_load = None;
            return;
        };
        if p.git_load.as_ref().is_some_and(|(of, _)| of == dir) {
            p.git_again = true;
            return;
        }
        p.git_again = false;
        let (d, trust) = (dir.to_path_buf(), self.trust.clone());
        p.git_load = Some((d.clone(), Load::new(&self.waker, move |t| git::status(&d, &trust, &t.cancel))));
    }

    /// Lo que ocupa la ficha de la rama en la barra de estado, si se está en un repositorio.
    pub fn branch_w(&self, ui: &Ui, lk: &Look) -> Option<f32> {
        let g = self.pane().git.as_ref()?;
        Some((text_w(ui, &g.summary, lk.font(1.0)) + 34.0).min(340.0 * lk.k()))
    }

    /// La rama y los cambios, con el icono de Cid: al pulsarla sale el menú del repositorio.
    pub fn branch_chip(&self, ui: &mut Ui, lk: &Look, r: Rect, acts: &mut Vec<Action>) {
        let p = self.pane();
        let Some(g) = &p.git else { return };
        crate::spots::mark("rama", r);
        let resp = ui.interact(r, Id::unique("estado-rama"), Sense::click());
        let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&resp));
        if resp.hovered() || open {
            ui.painter().rect_filled(r, lk.rad(r.height()), lk.raised);
        }
        lineicons::draw(ui.painter(), pos2(r.left() + 13.0, r.center().y), (lk.size * 0.95).round(), Icon::Git, lk.muted);
        line(ui.painter(), pos2(r.left() + 25.0, r.center().y), r.width() - 32.0, &g.summary, lk.font(1.0), lk.fg);
        menus::show(lk, Popup::menu(&resp).align(RectAlign::TOP_END).gap(7.0), |m| {
            if let Some(root) = self.repo_of(m.ui.ctx(), "la barra de estado", p) {
                self.git_items(m, &root, p, &[], acts);
            }
        });
        resp.on_hover_text(format!("Git: {}", g.root.display()));
    }
}

/// Lo que se puede hacer con lo seleccionado, según cómo esté (GIT-09).
fn git_selection(m: &mut Menu, root: &Path, info: &MenuInfo, rels: &[String], sel: &[&Entry], acts: &mut Vec<Action>) {
    let s = info.sel;
    let req = |args: &[&str]| GitRequest::new(root, args).on(rels);
    let changed = s.tree || s.index;
    if changed && m.item(tr("Ver cambios"), "") {
        acts.push(Action::GitWindow(GitWindow::Changes { root: root.to_path_buf(), rels: rels.to_vec() }));
    }
    if (s.untracked || s.tree || s.conflict) && m.item(tr("Añadir al índice (git add)"), "") {
        acts.push(Action::Git(req(&["add", "-A"])));
    }
    if s.index && m.item(tr("Quitar del índice"), "") {
        acts.push(Action::Git(req(&["luna:unstage"])));
    }
    if changed && !s.conflict && m.item(tr("Descartar cambios (restaurar)…"), "") {
        let mut text = trf("¿Volver %1 a la última versión confirmada? Los cambios sin confirmar se pierden.", &[&git::describe(rels)]);
        if s.added {
            text = format!("{text}\n\n{}", tr("Lo que es nuevo y nunca se confirmó no se borra: solo sale del índice."));
        }
        acts.push(Action::Ask { title: tr("Descartar cambios"), text, ok: tr("Descartar"), then: Box::new(Action::Git(req(&["luna:discard"]))) });
    }
    if s.conflict {
        for (label, side) in [(tr("Resolver con mi versión"), "ours"), (tr("Resolver con la versión de ellos"), "theirs")] {
            if m.item(label, "") {
                acts.push(Action::Git(req(&["luna:resolve", side])));
            }
        }
    }
    let file = sel.len() == 1 && !sel[0].is_dir;
    if s.tracked() && m.item(tr("Historial…"), "") {
        acts.push(Action::GitWindow(GitWindow::History { root: root.to_path_buf(), rels: rels.to_vec(), file }));
    }
    if s.tracked() && file && m.item(tr("Quién cambió cada línea (blame)"), "") {
        acts.push(Action::GitWindow(GitWindow::Blame { root: root.to_path_buf(), rel: rels[0].clone() }));
    }
    if s.untracked && m.item(tr("Ignorar (añadir a .gitignore)"), "") {
        // Las carpetas llevan su barra al final.
        let with_slash: Vec<String> = sel.iter().filter_map(|e| git::rel_path(root, &e.path).map(|r| if e.is_dir { r + "/" } else { r })).collect();
        acts.push(Action::Git(GitRequest::new(root, &["luna:ignore"]).on(&with_slash)));
    }
    if s.tracked() && !changed && m.item(tr("Dejar de seguir (sin borrarlo)"), "") {
        acts.push(Action::Git(req(&["rm", "-r", "--cached", "--quiet"])));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::app::Dialog;
    use crate::keys_tests::{Win, CTRL};
    use egui::{Key, Modifiers};
    use luna_core::bg::Cancel;
    use luna_core::Location;
    use luna_integrations::git::Mark;

    /// Sin la configuración de git de quien pasa las pruebas.
    pub fn isolate() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let cfg = tempfile::NamedTempFile::new().unwrap().keep().unwrap().1;
            std::env::set_var("GIT_CONFIG_GLOBAL", cfg);
            std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
            for (k, v) in [("GIT_AUTHOR_NAME", "Prueba"), ("GIT_AUTHOR_EMAIL", "p@example.com"), ("GIT_COMMITTER_NAME", "Prueba"), ("GIT_COMMITTER_EMAIL", "p@example.com")] {
                std::env::set_var(k, v);
            }
        });
    }

    pub fn git(dir: &Path, args: &[&str]) {
        let mut trust = git::Trust::load(tempfile::tempdir().unwrap().path().join("git-confiados"));
        let _ = trust.add(dir);
        git::run(&GitRequest::new(dir, args), &trust, &Cancel::default()).unwrap();
    }

    /// Luna en una carpeta que es un repositorio, con todo confirmado una vez.
    fn repo(files: &[&str]) -> Win {
        isolate();
        let mut w = Win::new(files);
        let dir = w.path("");
        git(&dir, &["init", "-b", "main"]);
        w.app.trust.add(&dir).unwrap();
        git(&dir, &["add", "-A", "."]);
        git(&dir, &["commit", "-m", "primero"]);
        w.app.apply(&w.ctx.clone(), Action::Refresh);
        summary(&mut w, "main  ·  sin cambios");
        w
    }

    fn summary(w: &mut Win, want: &str) {
        let start = std::time::Instant::now();
        while w.app.pane().git.as_ref().map(|g| g.summary.as_str()) != Some(want) {
            assert!(start.elapsed().as_secs() < 20, "no llega «{want}»: {:?}", w.app.pane().git.as_ref().map(|g| &g.summary));
            w.send(vec![]);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn mark(w: &Win, name: &str) -> Option<Mark> {
        w.app.pane().git.as_ref()?.marks.get(&luna_core::places::path_key(&w.path(name))).copied()
    }

    #[test]
    fn explora_git_desde_el_rail() {
        if !git::available() {
            return;
        }
        let mut w = repo(&["a.txt"]);
        w.size = egui::vec2(1100.0, 900.0);
        let root = w.path("");
        git(&root, &["branch", "otra"]);
        std::fs::write(root.join("a.txt"), "otro cambio\n").unwrap();
        git(&root, &["commit", "-am", "segundo"]);
        w.send(vec![]);
        w.click(crate::spots::one("raíl-git").center());
        assert!(matches!(w.app.dialog, Some(Dialog::GitLog(_))));

        let scroll_diff = |w: &mut Win| {
            let header = "diff --git a/a.txt b/a.txt";
            w.wait_for(header);
            let at = w.at(header);
            w.send(vec![
                egui::Event::PointerMoved(at),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -180.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        };
        scroll_diff(&mut w);
        w.wait_for("+otro cambio");
        w.wait_for(&tr("Rama actual"));
        w.pick(&tr("Rama actual"));
        w.pick("otra");
        w.wait_for("    primero");
        scroll_diff(&mut w);
        w.wait_for("+prueba");
        assert!(!w.sees("segundo"));
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "otro cambio\n");
    }

    /// De crear el repositorio a confirmar lo primero, todo con los menús.
    #[test]
    fn desde_cero() {
        if !git::available() {
            return;
        }
        isolate();
        let mut w = Win::new(&["a.txt", "b.txt"]);
        w.menu("", &[]);
        assert!(!w.sees("Git"));
        w.pick("Crear repositorio git aquí");
        assert_eq!(w.finish(), "Repositorio git creado");
        w.until("el repositorio", |a| a.pane().git.as_ref().is_some_and(|g| g.marks.len() == 2));
        assert_eq!(mark(&w, "a.txt"), Some(Mark::Untracked));

        // Añadir una de las dos cosas.
        w.menu("a.txt", &["Git"]);
        w.wait_for("Añadir al índice (git add)");
        for other in ["Ver cambios", "Historial…", "Quitar del índice", "Traer cambios (pull)"] {
            assert!(!w.sees(other), "sobra «{other}»");
        }
        w.pick("Añadir al índice (git add)");
        assert_eq!(w.finish(), "Añadido al índice: «a.txt»");
        w.until("la marca", |a| a.pane().git.as_ref().is_some_and(|g| g.marks.values().any(|m| *m == Mark::Added)));

        // Confirmar, desde la ficha de la barra de estado: solo va marcado lo del índice.
        w.send(vec![]);
        let chip = crate::spots::one("rama").center();
        w.click(chip);
        w.wait_for("Confirmar cambios (commit)…");
        assert!(!w.sees("Añadir al índice (git add)"));
        w.pick("Confirmar cambios (commit)…");
        w.wait_for("Archivos que entran en la confirmación:  1/2");
        // Sin decir nada no se confirma.
        w.press(Key::Enter, CTRL);
        assert!(w.sees("Escribe un mensaje que explique los cambios."));
        w.write("el primero");
        w.press(Key::Enter, Modifiers::NONE);
        w.write("y su detalle");
        w.pick("Confirmar");
        assert!(w.app.dialog.is_none());
        assert_eq!(w.finish(), "Cambios confirmados");
        assert_eq!(git::last_message(&w.app.trust.repo(&w.path(""))), "el primero\ny su detalle");
        let branch = w.app.pane().git.as_ref().unwrap().branch.clone();
        summary(&mut w, &format!("{branch}  ·  1 cambio"));
        assert_eq!((mark(&w, "a.txt"), mark(&w, "b.txt")), (None, Some(Mark::Untracked)));
    }

    /// Los cambios, descartarlos, el historial y volver a una versión.
    #[test]
    #[cfg(windows)]
    fn cambios_e_historial() {
        if !git::available() {
            return;
        }
        let mut w = repo(&["a.txt", "b.txt"]);
        std::fs::write(w.path("a.txt"), "otra cosa\n").unwrap();
        summary(&mut w, "main  ·  1 cambio");
        w.menu("a.txt", &["Git"]);
        w.wait_for("Ver cambios");
        w.pick("Ver cambios");
        w.wait_for("+otra cosa");
        assert!(w.sees("-prueba") && w.sees("Cambios en «a.txt»"));
        w.press(Key::Escape, Modifiers::NONE);

        // Un cambio confirmado, y otro que no.
        git(&w.path(""), &["commit", "-a", "-m", "segundo"]);
        std::fs::write(w.path("a.txt"), "a medias\n").unwrap();
        summary(&mut w, "main  ·  1 cambio");
        w.menu("a.txt", &["Git"]);
        w.wait_for("Descartar cambios (restaurar)…");
        w.pick("Descartar cambios (restaurar)…");
        assert!(w.sees("¿Volver «a.txt» a la última versión confirmada? Los cambios sin confirmar se pierden."));
        w.pick("Descartar");
        assert_eq!(w.finish(), "Restaurado: «a.txt»");
        let text = |w: &Win| std::fs::read_to_string(w.path("a.txt")).unwrap().trim().to_string();
        assert_eq!(text(&w), "otra cosa");

        w.menu("a.txt", &["Git"]);
        w.wait_for("Historial…");
        w.pick("Historial…");
        w.wait_for("segundo");
        w.wait_for("+otra cosa");
        // Con las flechas se pasa a la de antes.
        w.press(Key::ArrowDown, Modifiers::NONE);
        w.wait_for("+prueba");
        w.pick("Restaurar esta versión…");
        w.pick("Restaurar");
        let said = w.finish();
        assert!(said.starts_with("«a.txt» restaurado a "), "{said}");
        assert_eq!(text(&w), "prueba");
        // El historial sigue abierto, y se puede dejar en la barra de estado.
        assert!(matches!(w.app.dialog, Some(Dialog::GitLog(_))));
        let park = crate::spots::one("guardar").center();
        w.click(park);
        assert!(w.app.dialog.is_none() && w.app.parked.len() == 1);
        assert!(w.sees("Historial de a.txt"));
    }

    /// Lo que pasa en el repositorio por fuera de Luna se ve solo (GIT-03); y las ramas.
    #[test]
    fn las_ramas() {
        if !git::available() {
            return;
        }
        let mut w = repo(&["a.txt", "sub/", "sub/b.txt"]);
        git(&w.path(""), &["switch", "-c", "por fuera".replace(' ', "-").as_str()]);
        summary(&mut w, "por-fuera  ·  sin cambios");
        w.menu("", &["Git"]);
        w.wait_for("Rama: por-fuera");
        let row = w.at("Rama: por-fuera");
        w.send(vec![egui::Event::PointerMoved(row)]);
        w.wait_for("Nueva rama…");
        w.pick("Nueva rama…");
        // Vacía no vale.
        w.press(Key::Enter, Modifiers::NONE);
        assert!(w.app.dialog.is_some());
        w.write("nueva");
        w.press(Key::Enter, Modifiers::NONE);
        assert_eq!(w.finish(), "Creada la rama «nueva»");
        summary(&mut w, "nueva  ·  sin cambios");
        // Dentro de una subcarpeta sigue siendo el mismo repositorio.
        let sub = w.path("sub");
        w.app.apply(&w.ctx.clone(), Action::Go(Location::Dir(sub)));
        summary(&mut w, "nueva  ·  sin cambios");
        w.app.apply(&w.ctx.clone(), Action::Git(GitRequest::new(&w.path(""), &["switch", "no-existe"])));
        assert_eq!(w.finish(), "git switch falló");
        assert!(matches!(&w.app.dialog, Some(Dialog::Errors { title, items }) if title == "Git" && items[0].contains("no-existe")), "no avisa");
        w.press(Key::Enter, Modifiers::NONE);
        // Fuera del repositorio no queda nada de él.
        let out = w.tmp.path().to_path_buf();
        w.app.apply(&w.ctx.clone(), Action::Go(Location::Dir(out)));
        w.until("la otra carpeta", |a| !a.pane().loading && a.pane().git_load.is_none());
        assert!(w.app.pane().git.is_none() && w.app.pane().git_watched.is_none());
        w.send(vec![]);
        assert!(crate::spots::all("rama").is_empty());
    }

    /// Si no se puede confirmar, lo escrito no se pierde: vuelve su ventana, debajo del aviso.
    #[test]
    #[cfg(windows)]
    fn confirmar_que_no_sale() {
        if !git::available() {
            return;
        }
        let mut w = repo(&["a.txt", "b.txt"]);
        std::fs::write(w.path(".git").join("hooks").join("pre-commit"), "#!/bin/sh\necho 'no me gusta' >&2\nexit 1\n").unwrap();
        for f in ["a.txt", "b.txt"] {
            std::fs::write(w.path(f), "cambiado\n").unwrap();
        }
        w.app.apply(&w.ctx.clone(), Action::GitWindow(GitWindow::commit(&w.path(""))));
        w.wait_for("Archivos que entran en la confirmación:  2/2");
        // Con el ratón se desmarca una; y otra vez al mensaje.
        let row = w.at("b.txt");
        w.click(pos2(row.x - 28.0, row.y));
        assert!(w.sees("Archivos que entran en la confirmación:  1/2"));
        w.pick("Mensaje");
        w.write("un mensaje largo");
        w.press(Key::Enter, CTRL);
        assert_eq!(w.finish(), "git commit falló");
        assert!(matches!(&w.app.dialog, Some(Dialog::Errors { items, .. }) if items[0].contains("no me gusta")));
        w.press(Key::Enter, Modifiers::NONE);
        assert!(matches!(w.app.dialog, Some(Dialog::GitCommit(_))));
        w.wait_for("un mensaje largo");
    }

    /// Antes de lo primero que se hace en un repositorio ajeno se pregunta, una sola vez; y mirarlo
    /// no necesita permiso.
    #[test]
    #[cfg(windows)]
    fn de_quien_es_uno_de_fiar() {
        if !git::available() {
            return;
        }
        let mut w = repo(&["a.txt", "b.txt"]);
        w.app.forget_trust();
        std::fs::write(w.path("a.txt"), "otra cosa\n").unwrap();
        summary(&mut w, "main  ·  1 cambio");
        w.menu("a.txt", &["Git"]);
        w.wait_for("Ver cambios");
        w.pick("Ver cambios");
        w.wait_for("+otra cosa");
        w.press(Key::Escape, Modifiers::NONE);

        let ask = |w: &mut Win| {
            w.menu("", &["Git"]);
            w.wait_for("Confirmar cambios (commit)…");
            w.pick("Confirmar cambios (commit)…");
            assert!(w.sees("¿Te fías de este repositorio?"));
        };
        ask(&mut w);
        w.pick("Cancelar");
        assert!(w.app.dialog.is_none() && w.app.trust.is_empty());
        ask(&mut w);
        w.pick("Me fío");
        assert!(matches!(w.app.dialog, Some(Dialog::GitCommit(_))));
        w.press(Key::Escape, Modifiers::NONE);
        // Queda apuntado, y ya no se pregunta más.
        assert!(git::Trust::load(w.app.cfg_dir.join("git-confiados")).has(&w.path("")));
        w.app.apply(&w.ctx.clone(), Action::Git(GitRequest::new(&w.path(""), &["add", "-A"]).on(&["a.txt".to_string()])));
        assert_eq!(w.finish(), "Añadido al índice: «a.txt»");

        // En Ajustes se puede volver atrás. Y antes de descartar, primero se pregunta esto.
        w.app.settings_tab = 3;
        w.app.apply(&w.ctx.clone(), Action::Settings);
        w.wait_for("Olvidarlos");
        w.pick("Olvidarlos");
        assert!(w.app.trust.is_empty() && w.sees("Ninguno"));
        w.press(Key::Escape, Modifiers::NONE);
        w.menu("a.txt", &["Git"]);
        w.wait_for("Descartar cambios (restaurar)…");
        w.pick("Descartar cambios (restaurar)…");
        assert!(w.sees("¿Te fías de este repositorio?"));
        w.pick("Me fío");
        assert!(w.sees("¿Volver «a.txt» a la última versión confirmada? Los cambios sin confirmar se pierden."));
        w.pick("Descartar");
        assert_eq!(w.finish(), "Restaurado: «a.txt»");
    }

    /// Lo añadido que nunca se confirmó se queda en el disco, y se dice (FALLO-07).
    #[test]
    #[cfg(windows)]
    fn descartar_lo_nuevo() {
        if !git::available() {
            return;
        }
        let mut w = repo(&["a.txt"]);
        std::fs::write(w.path("nuevo.txt"), "mío\n").unwrap();
        git(&w.path(""), &["add", "-A"]);
        w.app.apply(&w.ctx.clone(), Action::Refresh);
        w.until("la marca", |a| a.pane().git.as_ref().is_some_and(|g| g.marks.values().any(|m| *m == Mark::Added)) && !a.pane().loading);
        w.menu("nuevo.txt", &["Git"]);
        w.wait_for("Descartar cambios (restaurar)…");
        w.pick("Descartar cambios (restaurar)…");
        let said = w.send(vec![]);
        assert!(said.iter().any(|(t, _)| t.contains("Lo que es nuevo y nunca se confirmó no se borra")), "{said:?}");
        w.pick("Descartar");
        assert_eq!(w.finish(), "Quitado del índice: «nuevo.txt»");
        assert_eq!(std::fs::read_to_string(w.path("nuevo.txt")).unwrap(), "mío\n");
    }
}
