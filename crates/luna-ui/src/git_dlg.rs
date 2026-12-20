//! Las ventanas de git (GIT-14…19): los cambios, quién escribió cada línea, el historial y
//! confirmar cambios. Todo se lee en segundo plano.

use crate::app::{Action, Dialog, LunaApp};
use crate::chores::Load;
use crate::textview::{Keys, Text};
use crate::widgets::{self, line, Button, Look};
use egui::{pos2, vec2, Id, Key, Modifiers, Rect, Sense, Stroke, Ui};
use luna_core::bg::Waker;
use luna_core::i18n::{tr, trf};
use luna_integrations::git::{self, CommitItem, GitRequest, Repo, Version};
use std::path::{Path, PathBuf};

/// Qué ventana se abre, y de qué repositorio.
#[derive(Clone, Debug)]
pub enum GitWindow {
    Changes { root: PathBuf, rels: Vec<String> },
    Blame { root: PathBuf, rel: String },
    Browse(PathBuf),
    /// `file`: es un solo archivo, y entonces se puede volver a una versión.
    History { root: PathBuf, rels: Vec<String>, file: bool },
    /// Con lo que ya se había escrito y marcado, si vuelve porque no ha podido ser.
    Commit { root: PathBuf, message: String, amend: bool, files: Option<Vec<String>> },
}

impl GitWindow {
    pub fn commit(root: &Path) -> GitWindow {
        GitWindow::Commit { root: root.to_path_buf(), message: String::new(), amend: false, files: None }
    }

    /// La de confirmar cambios, como estaba cuando se pidió `req` (si era eso).
    pub fn again(req: &GitRequest) -> Option<GitWindow> {
        let [cmd, amend, message, rest @ ..] = req.args.as_slice() else { return None };
        let files = rest.iter().skip(1).cloned().collect();
        (cmd == "luna:commit").then(|| GitWindow::Commit { root: req.dir.clone(), message: message.clone(), amend: amend == "amend", files: Some(files) })
    }
}

type Reading<T> = Load<Result<T, String>>;

/// Lo leído; o, mientras no está o si no se puede, lo dice en `r`.
fn loaded<'a, T: Send + 'static>(ui: &mut Ui, lk: &Look, r: Rect, load: &'a mut Reading<T>) -> Option<&'a mut T> {
    match load.get() {
        None => {
            widgets::status_line(ui, lk, r.shrink(12.0), true, &tr("Cargando…"));
            None
        }
        Some(Err(e)) => {
            let g = ui.painter().layout(e.clone(), lk.font(1.0), lk.pal.red, r.width() - 24.0);
            ui.painter().with_clip_rect(r).galley(r.min + vec2(12.0, 12.0), g, lk.pal.red);
            None
        }
        Some(Ok(v)) => Some(v),
    }
}

/// «No hay…», en medio de lo que iría ahí.
fn nothing(ui: &Ui, lk: &Look, r: Rect, text: &str) {
    let g = ui.painter().layout(text.to_string(), lk.font(1.0), lk.muted, r.width() - 24.0);
    ui.painter().galley(r.center() - g.size() * 0.5, g, lk.muted);
}

// ---- Los cambios y la autoría ----

pub struct TextWin {
    pub title: String,
    load: Reading<Text>,
}

impl TextWin {
    pub fn busy(&mut self) -> bool {
        self.load.get().is_none()
    }
}

// ---- El historial ----

pub struct LogWin {
    pub title: String,
    repo: Repo,
    rels: Vec<String>,
    file: bool,
    list: Reading<Vec<Version>>,
    branches: Option<Reading<Vec<String>>>,
    branch: Option<String>,
    sel: Option<usize>,
    reveal: bool,
    /// Lo que cambió en la elegida (y cuál es).
    shown: Option<(usize, Reading<Text>)>,
    waker: Waker,
}

impl LogWin {
    pub fn busy(&mut self) -> bool {
        self.list.get().is_none()
    }

    /// La versión elegida; si aún no se había pedido, pide lo que cambió en ella.
    fn chosen(&mut self) -> Option<Version> {
        let Some(Ok(v)) = self.list.get() else { return None };
        let i = self.sel.filter(|i| *i < v.len()).unwrap_or(0);
        let chosen = v.get(i)?.clone();
        if self.shown.as_ref().map(|s| s.0) != Some(i) {
            let (repo, rels, hash) = (self.repo.clone(), self.rels.clone(), chosen.hash.clone());
            self.shown = Some((i, Load::new(&self.waker, move |t| git::show(&repo, &hash, &rels, &t.cancel).map(Text::diff))));
        }
        Some(chosen)
    }

    fn branch_picker(&mut self, ui: &mut Ui, lk: &Look, r: Rect) -> Rect {
        let Some(branches) = &mut self.branches else { return r };
        let (header, body) = r.split_top_bottom_at_y(r.top() + lk.bh() + 8.0);
        let Some(branches) = loaded(ui, lk, header, branches) else { return body };
        let label = |branch: &str| branch.strip_prefix("refs/heads/").or_else(|| branch.strip_prefix("refs/remotes/")).unwrap_or(branch).to_owned();
        let mut selected = self.branch.clone();
        let mut picker = ui.new_child(egui::UiBuilder::new().max_rect(header));
        egui::ComboBox::from_id_salt("git-ramas")
            .selected_text(selected.as_deref().map(label).unwrap_or_else(|| tr("Rama actual")))
            .width((230.0 * lk.k()).min(header.width()))
            .show_ui(&mut picker, |ui| {
                ui.selectable_value(&mut selected, None, tr("Rama actual"));
                for branch in branches {
                    ui.selectable_value(&mut selected, Some(branch.clone()), label(branch));
                }
            });
        if selected != self.branch {
            self.branch = selected;
            self.sel = None;
            self.reveal = true;
            self.shown = None;
            let (repo, branch) = (self.repo.clone(), self.branch.clone());
            self.list = Load::new(&self.waker, move |t| git::branch_log(&repo, branch.as_deref(), &t.cancel));
        }
        body
    }

    fn versions(&mut self, ui: &mut Ui, lk: &Look, r: Rect) {
        widgets::list_frame(ui, lk, r);
        let Some(list) = loaded(ui, lk, r, &mut self.list) else { return };
        if list.is_empty() {
            return nothing(ui, lk, r, &tr("No hay versiones."));
        }
        let h = widgets::row_h(lk);
        let (head, body) = r.split_top_bottom_at_y(r.top() + (lk.size * 1.9).round());
        // En una ventana estrecha, la fecha y el autor se quedan en la ayuda de cada fila.
        let wide = r.width() > 560.0 * lk.k();
        let hash_w = (widgets::text_w(ui, "0000000000", lk.mono(1.0)) + 24.0).round();
        let (date_w, who_w) = if wide { ((lk.size * 7.0).round(), (lk.size * 12.0).round()) } else { (0.0, 0.0) };
        let x = [r.left(), r.left() + hash_w, r.left() + hash_w + date_w, r.left() + hash_w + date_w + who_w, r.right()];
        for (k, name) in [tr("Versión"), tr("Fecha"), tr("Autor"), tr("Descripción")].iter().enumerate().filter(|(k, _)| x[k + 1] > x[*k]) {
            widgets::heading(ui.painter(), lk, Rect::from_min_max(pos2(x[k], head.top()), pos2(x[k + 1], head.bottom())), name);
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, lk.border));
        let mut sel = Some(self.sel.filter(|i| *i < list.len()).unwrap_or(0));
        self.reveal |= widgets::list_keys(ui, &mut sel, list.len(), (body.height() / h) as usize);
        let reveal = std::mem::take(&mut self.reveal).then_some(sel).flatten();
        let on = sel;
        widgets::rows(ui, body, Id::unique("git-versiones"), list.len(), h, reveal, |ui, i, r| {
            let v = &list[i];
            let resp = ui.interact(r, Id::unique(("git-version", i)), Sense::click());
            widgets::row_back(ui, lk, r, on == Some(i), resp.hovered());
            let (p, y) = (ui.painter(), r.center().y);
            line(p, pos2(x[0] + 12.0, y), hash_w - 16.0, &v.hash, lk.mono(0.95), lk.accent);
            if wide {
                line(p, pos2(x[1] + 12.0, y), date_w - 16.0, &v.date, lk.font(0.92), lk.muted);
                line(p, pos2(x[2] + 12.0, y), who_w - 18.0, &v.author, lk.font(1.0), lk.muted);
            }
            line(p, pos2(x[3] + 12.0, y), r.right() - x[3] - 20.0, &v.subject, lk.font(1.0), lk.fg);
            if resp.clicked() {
                sel = Some(i);
            }
            resp.on_hover_text(format!("{}\n{} · {} · {}", v.subject, v.hash, v.date, v.author));
        });
        self.sel = sel;
    }
}

// ---- Confirmar cambios ----

pub struct CommitWin {
    root: PathBuf,
    /// Lo que puede entrar, y el mensaje de la última confirmación.
    load: Reading<(Vec<CommitItem>, String)>,
    message: String,
    amend: bool,
    focus: bool,
    /// Se ha querido confirmar sin explicar nada.
    warn: bool,
    sel: Option<usize>,
    reveal: bool,
}

impl CommitWin {
    /// Los archivos que entran, en una lista con casillas.
    fn files(&mut self, ui: &mut Ui, lk: &Look, r: Rect, acts: &mut Vec<Action>) {
        let h = widgets::row_h(lk);
        let (head, body) = r.split_top_bottom_at_y(r.top() + (lk.size * 2.1).round());
        widgets::list_frame(ui, lk, body);
        let Some((items, _)) = loaded(ui, lk, body, &mut self.load) else { return };
        let n = items.len();
        let marked = items.iter().filter(|i| i.checked).count();
        if n == 0 {
            line(ui.painter(), head.left_center(), head.width(), &tr("No hay nada que confirmar."), lk.font(1.0), lk.fg);
            return;
        }
        let mut all = marked == n;
        let label = format!("{}  {marked}/{n}", tr("Archivos que entran en la confirmación:"));
        let at = head.with_min_x(head.left() + 12.0).with_max_x((head.left() + 14.0 + widgets::checkbox_w(ui, lk, &label)).min(head.right()));
        if widgets::checkbox_at(ui, lk, at, Id::unique("git-todos"), &mut all, &label, false).changed() {
            items.iter_mut().for_each(|i| i.checked = all);
        }
        self.reveal |= widgets::list_keys(ui, &mut self.sel, n, (body.height() / h) as usize);
        self.sel = self.sel.filter(|i| *i < n);
        if !ui.ctx().text_edit_focused() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
            if let Some(i) = self.sel {
                items[i].checked = !items[i].checked;
            }
        }
        let what_w = [tr("nuevo"), tr("borrado"), tr("renombrado"), tr("modificado")].iter().map(|w| widgets::text_w(ui, w, lk.font(0.92))).fold(0.0, f32::max) + 24.0;
        let reveal = std::mem::take(&mut self.reveal).then_some(self.sel).flatten();
        let (mut flip, mut picked) = (None, None);
        widgets::rows(ui, body, Id::unique("git-confirmar"), n, h, reveal, |ui, i, r| {
            let it = &items[i];
            let resp = ui.interact(r, Id::unique(("git-archivo", i)), Sense::click());
            widgets::row_back(ui, lk, r, self.sel == Some(i), resp.hovered());
            if widgets::check_at(ui, lk, pos2(r.left() + 20.0, r.center().y), Id::unique(("git-marca", i)), it.checked) {
                flip = Some(i);
            }
            if resp.clicked() {
                picked = Some(i);
            }
            if resp.double_clicked() {
                let rels = std::iter::once(&it.path).chain(&it.old).cloned().collect();
                acts.push(Action::GitWindow(GitWindow::Changes { root: self.root.clone(), rels }));
            }
            let ink = if it.what == tr("nuevo") { lk.pal.green } else if it.what == tr("borrado") { lk.pal.red } else { lk.pal.yellow };
            let x = r.right() - what_w;
            line(ui.painter(), pos2(r.left() + 38.0, r.center().y), x - r.left() - 46.0, &it.path, lk.font(1.0), if it.checked { lk.fg } else { lk.muted });
            line(ui.painter(), pos2(x + 8.0, r.center().y), what_w - 12.0, &it.what, lk.font(0.92), ink);
            let from = it.old.as_ref().map(|o| format!("{o} → ")).unwrap_or_default();
            resp.on_hover_text(format!("{from}{}\n{}", it.path, tr("Doble clic: ver los cambios")));
        });
        if let Some(i) = flip {
            items[i].checked = !items[i].checked;
        }
        if picked.is_some() {
            self.sel = picked;
        }
    }

    /// Lo que hay que confirmar; o nada, si no se puede aún (GIT-17).
    fn request(&mut self) -> Option<Option<GitRequest>> {
        if self.message.trim().is_empty() {
            (self.warn, self.focus) = (true, true);
            return None;
        }
        let Some(Ok((items, _))) = self.load.get() else { return None };
        let files: Vec<String> = items.iter().filter(|i| i.checked).flat_map(|i| std::iter::once(&i.path).chain(&i.old)).cloned().collect();
        let any = !files.is_empty() || self.amend;
        Some(any.then(|| git::commit_request(&self.root, self.message.trim_end(), self.amend, &files)))
    }
}

impl LunaApp {
    pub fn open_git(&mut self, what: GitWindow) {
        let waker = self.waker.clone();
        let d = match what {
            GitWindow::Changes { root, rels } => {
                let title = trf("Cambios en %1", &[&git::describe(&rels)]);
                let repo = self.trust.repo(&root);
                Dialog::GitText(Box::new(TextWin { title, load: Load::new(&waker, move |t| git::diff(&repo, &rels, &t.cancel).map(Text::diff)) }))
            }
            GitWindow::Blame { root, rel } => {
                let title = trf("Autoría de «%1»", &[&rel]);
                let repo = self.trust.repo(&root);
                Dialog::GitText(Box::new(TextWin { title, load: Load::new(&waker, move |t| git::blame(&repo, &rel, &t.cancel).map(Text::diff)) }))
            }
            GitWindow::Browse(root) => {
                let repo = self.trust.repo(&root);
                let r = repo.clone();
                let branches = Some(Load::new(&waker, move |t| git::branches(&r, &t.cancel)));
                let r = repo.clone();
                let list = Load::new(&waker, move |t| git::branch_log(&r, None, &t.cancel));
                let title = format!("Git · {}", root.file_name().unwrap_or(root.as_os_str()).to_string_lossy());
                Dialog::GitLog(Box::new(LogWin { title, repo, rels: Vec::new(), file: false, list, branches, branch: None, sel: None, reveal: false, shown: None, waker }))
            }
            GitWindow::History { root, rels, file } => {
                let title = if rels.is_empty() { tr("Historial del repositorio") } else { trf("Historial de %1", &[&rels.join(", ")]) };
                let (repo, of) = (self.trust.repo(&root), rels.clone());
                let r = repo.clone();
                let list = Load::new(&waker, move |t| git::log(&r, &of, file, &t.cancel));
                Dialog::GitLog(Box::new(LogWin { title, repo, rels, file, list, branches: None, branch: None, sel: None, reveal: false, shown: None, waker }))
            }
            GitWindow::Commit { root, message, amend, files } => {
                let repo = self.trust.repo(&root);
                let load = Load::new(&waker, move |t| {
                    let mut items = git::commit_items(&repo, &t.cancel)?;
                    if let Some(files) = files {
                        items.iter_mut().for_each(|i| i.checked = files.contains(&i.path));
                    }
                    Ok((items, git::last_message(&repo)))
                });
                Dialog::GitCommit(Box::new(CommitWin { root, load, message, amend, focus: true, warn: false, sel: None, reveal: false }))
            }
        };
        self.open_dialog(d);
    }

    /// Los cambios o la autoría; devuelve si sigue abierta.
    pub fn git_text_dialog(&mut self, ctx: &egui::Context, w: &mut TextWin) -> bool {
        let lk = self.look();
        let (mut close, mut park) = (false, false);
        let shown = widgets::modal_fixed(ctx, "git-texto", &lk, vec2(900.0, 640.0) * lk.k(), &w.title, |ui, r| {
            park = widgets::park_button(ui, &lk, r);
            let any = matches!(w.load.get(), Some(Ok(t)) if !t.lines().is_empty());
            let (copy, shut) = (tr("Copiar todo"), tr("Cerrar"));
            let foot = widgets::foot_buttons(ui, &lk, r, &[Button { label: &copy, left: true, off: !any, ..Default::default() }, Button { label: &shut, primary: true, ..Default::default() }]);
            close = foot.hit == Some(1);
            widgets::list_frame(ui, &lk, foot.above);
            let Some(text) = loaded(ui, &lk, foot.above, &mut w.load) else { return };
            if foot.hit == Some(0) {
                ui.ctx().copy_text(text.lines().join("\r\n"));
            }
            if text.lines().is_empty() {
                nothing(ui, &lk, foot.above, &tr("No hay cambios."));
            } else {
                text.show(ui, &lk, foot.above, Id::unique("git-lineas"), Keys::All);
            }
        });
        self.park = park;
        !park && !close && !shown.esc
    }

    /// Las versiones y, debajo, lo que cambió en la elegida; devuelve si sigue abierta.
    pub fn git_log_dialog(&mut self, ctx: &egui::Context, w: &mut LogWin, acts: &mut Vec<Action>) -> bool {
        let lk = self.look();
        let (mut close, mut park) = (false, false);
        let (chosen, title) = (if w.file { w.chosen() } else { None }, w.title.clone());
        let shown = widgets::modal_fixed(ctx, "git-historial", &lk, vec2(980.0, 700.0) * lk.k(), &title, |ui, r| {
            park = widgets::park_button(ui, &lk, r);
            let (back, shut) = (tr("Restaurar esta versión…"), tr("Cerrar"));
            let shut = Button { label: &shut, primary: true, ..Default::default() };
            let restore = Button { label: &back, left: true, off: chosen.is_none(), ..Default::default() };
            let list: &[Button] = if w.file { &[shut, restore] } else { &[shut] };
            let foot = widgets::foot_buttons(ui, &lk, r, list);
            close = foot.hit == Some(0);
            if let (Some(1), Some(v)) = (foot.hit, &chosen) {
                let rel = &w.rels[0];
                let req = GitRequest::new(&w.repo.root, &["restore", &format!("--source={}", v.hash), "--worktree"]).on(std::slice::from_ref(rel));
                acts.push(Action::Ask {
                    title: tr("Restaurar esta versión"),
                    text: trf("¿Volver «%1» a como estaba en %2 («%3»)? Los cambios sin confirmar del archivo se pierden.", &[rel, &v.hash, &v.subject]),
                    ok: tr("Restaurar"),
                    then: Box::new(Action::Git(req)),
                });
            }
            widgets::at_least(ui, foot.above, Id::unique("git-historial-cuerpo"), 260.0 * lk.k(), |ui, r| {
                let r = w.branch_picker(ui, &lk, r);
                let (top, rest) = r.split_top_bottom_at_y(r.top() + (r.height() * 0.36).round());
                w.versions(ui, &lk, top);
                w.chosen();
                let rest = rest.with_min_y(rest.top() + 12.0);
                widgets::list_frame(ui, &lk, rest);
                if let Some((i, load)) = &mut w.shown {
                    if let Some(text) = loaded(ui, &lk, rest, load) {
                        if text.lines().is_empty() {
                            nothing(ui, &lk, rest, &tr("No hay cambios."));
                        } else {
                            text.show(ui, &lk, rest, Id::unique(("git-cambio", &w.branch, *i)), Keys::None);
                        }
                    }
                }
            });
        });
        self.park = park;
        !park && !close && !shown.esc
    }

    /// Confirmar cambios (GIT-16); devuelve si sigue abierta.
    pub fn git_commit_dialog(&mut self, ctx: &egui::Context, w: &mut CommitWin, acts: &mut Vec<Action>) -> bool {
        let lk = self.look();
        let mut hit = None;
        let shown = widgets::modal_fixed(ctx, "git-confirmar", &lk, vec2(720.0, 600.0) * lk.k(), &tr("Confirmar cambios"), |ui, r| {
            let ready = matches!(w.load.get(), Some(Ok(_)));
            let (ok, cancel) = (tr("Confirmar"), tr("Cancelar"));
            let list = [Button { label: &ok, primary: true, off: !ready, tip: &luna_core::i18n::keys("Ctrl+Intro"), ..Default::default() }, Button { label: &cancel, ..Default::default() }];
            // Antes que el campo, que si no pondría otra línea.
            let enter = ready && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
            let foot = widgets::foot_buttons(ui, &lk, r, &list);
            hit = foot.hit.or(enter.then_some(0));
            w.warn &= w.message.trim().is_empty();
            if w.warn {
                line(ui.painter(), foot.free.left_center(), foot.free.width() - 12.0, &tr("Escribe un mensaje que explique los cambios."), lk.font(1.0), lk.pal.red);
            }
            widgets::at_least(ui, foot.above, Id::unique("git-confirmar-cuerpo"), 330.0 * lk.k(), |ui, r| {
                let (rest, amend) = r.split_top_bottom_at_y(r.bottom() - lk.bh());
                let (files, text) = rest.split_top_bottom_at_y(rest.bottom() - 120.0 * lk.k() - 4.0);
                w.files(ui, &lk, files.with_max_y(files.bottom() - 12.0), acts);
                let resp = widgets::text_area(ui, &lk, text.with_max_y(text.bottom() - 4.0), Id::unique("git-mensaje"), &mut w.message, &tr("Mensaje"));
                if std::mem::take(&mut w.focus) {
                    resp.request_focus();
                }
                if widgets::checkbox_at(ui, &lk, amend, Id::unique("git-corregir"), &mut w.amend, &tr("Corregir la última confirmación (amend)"), false).changed() && w.amend && w.message.trim().is_empty() {
                    if let Some(Ok((_, last))) = w.load.get() {
                        w.message = last.clone();
                    }
                }
            });
        });
        match hit {
            Some(0) => match w.request() {
                Some(req) => {
                    acts.extend(req.map(Action::Git));
                    false
                }
                None => true,
            },
            Some(_) => false,
            None => !shown.esc,
        }
    }
}
