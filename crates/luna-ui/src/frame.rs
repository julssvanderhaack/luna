//! La ventana: dónde va cada parte (como en Cid: la cabecera, las pestañas, la columna de
//! iconos con su panel, los archivos, el terminal y la barra de estado) y las teclas.

use crate::app::{display_name, Action, LunaApp};
use crate::theme::mix;
use crate::widgets::{line, Look};
use crate::{sidebar, statusbar, topbar};
use egui::{pos2, CursorIcon, Id, Key, Popup, Rect, Sense, Stroke, Ui, UiBuilder};

/// Lo que mide el borde por el que se estira la ventana.
pub const RESIZE_EDGE: f32 = 4.0;

impl eframe::App for LunaApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.take_gestures(ctx, raw);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(test)]
        crate::spots::clear();
        self.pump(&ctx);
        let mut acts: Vec<Action> = std::mem::take(&mut self.gesture.acts);
        self.drop_zones.clear();
        self.window_frame(&ctx);
        if self.dialog.is_none() && self.conflicts.is_empty() {
            // Con una ventana de propiedades delante, las teclas son suyas.
            if self.props_front.is_none() {
                self.keys(&ctx, &mut acts);
            }
        } else {
            // Detrás de una subventana nada responde ni enseña su ayuda (tampoco la que ya
            // estaba abierta al abrirla con el teclado), y se ve igual: sin desvaír.
            ui.style_mut().visuals.disabled_alpha = 1.0;
            ui.disable();
        }
        self.draw(ui, &mut acts);
        self.props_windows(&ctx, &mut acts);
        self.dialogs(&ctx, &mut acts);
        self.handle_drop_files(&ctx, &mut acts);
        for a in acts {
            self.apply(&ctx, a);
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.on_close();
        }
        self.after_frame(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.on_close();
    }
}

impl LunaApp {
    fn keys(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        // Con un menú abierto las teclas son suyas: las flechas y la letra de una fila no
        // mueven también la lista de detrás.
        if Popup::is_any_open(ctx) {
            return;
        }
        // Con el foco en el terminal todas las teclas son suyas salvo F4, Mayús+F4 y Ctrl+`
        // (TER-14): ni atajos ni saltar al nombre.
        if self.terms.has_focus() {
            ctx.input_mut(|i| {
                use egui::Modifiers as M;
                if i.consume_key(M::SHIFT, Key::F4) {
                    acts.push(Action::ExternalTerminal(None));
                } else if i.consume_key(M::NONE, Key::F4) || i.consume_key(M::COMMAND, Key::Backtick) {
                    acts.push(Action::ToggleTerminal);
                }
            });
            return;
        }
        let typing = ctx.text_edit_focused();
        let renaming = self.pane().rename.is_some();
        ctx.input_mut(|i| {
            use egui::{KeyboardShortcut as KS, Modifiers as M};
            let mut sc = |m: M, k: Key| i.consume_shortcut(&KS::new(m, k));
            let alt = M::ALT;
            let ctrl = M::COMMAND;
            let cs = M::COMMAND | M::SHIFT;
            if sc(alt, Key::ArrowLeft) {
                acts.push(Action::Back);
            }
            if sc(alt, Key::ArrowRight) {
                acts.push(Action::Forward);
            }
            if sc(alt, Key::ArrowUp) {
                acts.push(Action::Up);
            }
            if sc(alt, Key::Home) {
                acts.push(Action::Home);
            }
            if sc(ctrl, Key::T) {
                acts.push(Action::NewTab);
            }
            if sc(ctrl, Key::W) {
                acts.push(Action::CloseTab(usize::MAX));
            }
            if sc(cs, Key::Tab) || sc(ctrl, Key::PageUp) {
                acts.push(Action::NextTab(-1));
            }
            if sc(ctrl, Key::Tab) || sc(ctrl, Key::PageDown) {
                acts.push(Action::NextTab(1));
            }
            if sc(cs, Key::N) {
                acts.push(Action::NewFolder);
            }
            if sc(ctrl, Key::N) {
                acts.push(Action::NewWindow);
            }
            if sc(M::NONE, Key::F5) || sc(ctrl, Key::R) {
                acts.push(Action::Refresh);
            }
            if sc(ctrl, Key::P) {
                acts.push(Action::Jump);
            }
            if sc(ctrl, Key::L) {
                acts.push(Action::EditPath);
            }
            // Buscar es solo el panel «Buscar» de la barra lateral (como en Cid). Vale también
            // con Mayús.
            if sc(ctrl, Key::F) {
                acts.push(Action::SidebarSearch);
            }
            if sc(ctrl, Key::H) {
                acts.push(Action::ToggleHidden);
            }
            for (k, m) in [(Key::Num1, 0), (Key::Num2, 1), (Key::Num3, 2), (Key::Num4, 3), (Key::Num5, 4), (Key::Num6, 5)] {
                if sc(ctrl, k) {
                    acts.push(Action::SetView(m));
                }
            }
            if sc(ctrl, Key::Plus) || sc(ctrl, Key::Equals) {
                acts.push(Action::Zoom(1));
            }
            if sc(ctrl, Key::Minus) {
                acts.push(Action::Zoom(-1));
            }
            if sc(cs, Key::C) {
                acts.push(Action::CopyPath);
            }
            if sc(cs, Key::Z) || sc(ctrl, Key::Y) {
                acts.push(Action::Redo);
            }
            if sc(M::NONE, Key::F3) {
                acts.push(Action::ToggleSplit);
            }
            if sc(M::NONE, Key::F6) {
                acts.push(Action::FocusOtherPane);
            }
            // F4 y Ctrl+`: terminal integrado; Mayús+F4: terminal aparte (TER-01, TER-24).
            if sc(M::SHIFT, Key::F4) {
                acts.push(Action::ExternalTerminal(None));
            }
            if sc(M::NONE, Key::F4) || sc(ctrl, Key::Backtick) {
                acts.push(Action::ToggleTerminal);
            }
            // Alt+D: barra de ruta, como en el Explorador.
            if sc(alt, Key::D) {
                acts.push(Action::EditPath);
            }
            if sc(M::NONE, Key::F9) {
                acts.push(Action::ToggleSidebar);
            }
            if sc(ctrl, Key::D) {
                if let Some(d) = self.pane().loc.dir() {
                    acts.push(Action::AddBookmark(d.to_path_buf()));
                }
            }
            if sc(ctrl, Key::Comma) {
                acts.push(Action::Settings);
            }
            if sc(ctrl, Key::Q) {
                acts.push(Action::Quit);
            }
            if sc(M::ALT, Key::Enter) {
                acts.push(Action::Properties);
            }
            if typing || renaming {
                return;
            }
            // Solo cuando no se está escribiendo en un campo.
            if sc(ctrl, Key::Z) {
                acts.push(Action::Undo);
            }
            if sc(cs, Key::I) {
                acts.push(Action::InvertSelection);
            }
            if sc(ctrl, Key::A) {
                acts.push(Action::SelectAll);
            }
            if sc(ctrl, Key::C) {
                acts.push(Action::Copy);
            }
            if sc(ctrl, Key::X) {
                acts.push(Action::Cut);
            }
            if sc(ctrl, Key::V) {
                acts.push(Action::Paste(None));
            }
            if sc(M::NONE, Key::F2) {
                acts.push(Action::StartRename);
            }
            if sc(M::SHIFT, Key::Delete) {
                acts.push(Action::Delete);
            }
            if sc(M::NONE, Key::Delete) {
                acts.push(Action::Trash);
            }
            if sc(M::NONE, Key::Backspace) {
                acts.push(Action::Up);
            }
            // El menú de lo elegido; con él abierto, la misma tecla da el de Windows.
            if sc(M::SHIFT, Key::F10) || sc(M::NONE, Key::Menu) {
                acts.push(Action::ContextMenu);
            }
            if sc(M::NONE, Key::Enter) || sc(ctrl, Key::Enter) {
                acts.push(Action::OpenSelected);
            }
        });
        if typing || renaming {
            return;
        }
        // Flechas y compañía (KEY-46).
        let nav = ctx.input(|i| {
            let m = i.modifiers;
            let mut out = Vec::new();
            for k in [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight, Key::Home, Key::End, Key::PageUp, Key::PageDown, Key::Space] {
                if i.key_pressed(k) && !m.alt {
                    out.push((k, m));
                }
            }
            out
        });
        for (k, m) in nav {
            // Espacio, salvo en mitad de un nombre que se está escribiendo; y dejarlo pulsado no la
            // vuelve a abrir.
            if k == Key::Space && m.is_none() {
                let now = ctx.input(|i| i.time);
                // Si un botón tiene el foco (con el tabulador), es para él.
                let free = ctx.memory(|m| m.focused().is_none());
                if free && pressed_once(ctx, k) && !self.pane().space_follows(now) {
                    acts.push(Action::Preview);
                }
                continue;
            }
            self.move_cursor(k, m);
        }
        // Escribir salta al nombre que empieza así (PAN-61), como en el Explorador: no esconde
        // nada.
        let (text, now) = ctx.input(|i| {
            let mut text = String::new();
            if !i.modifiers.ctrl && !i.modifiers.alt {
                for e in &i.events {
                    if let egui::Event::Text(t) = e {
                        text.push_str(t);
                    }
                }
            }
            (text, i.time)
        });
        if !text.is_empty() {
            self.pane_mut().jump_to_name(&text, now);
        }
    }

    fn move_cursor(&mut self, k: Key, m: egui::Modifiers) {
        // Árbol: ← pliega (o sube a la carpeta madre), → despliega (KEY-47).
        if self.pane().mode == 4 && matches!(k, Key::ArrowLeft | Key::ArrowRight) && !m.any() {
            let (t, a) = (self.cur_tab, self.tab().active);
            let p = self.pane();
            if let Some(pos) = p.current_pos() {
                let e = &p.entries[p.visible[pos].0];
                let (is_dir, path) = (e.is_dir, e.path.clone());
                let open = p.expanded.contains(&luna_core::places::path_key(&path));
                let depth = p.depth.get(pos).copied().unwrap_or(0);
                if k == Key::ArrowRight && is_dir {
                    self.toggle_expand(t, a, path, Some(true));
                } else if k == Key::ArrowLeft && is_dir && open {
                    self.toggle_expand(t, a, path, Some(false));
                } else if k == Key::ArrowLeft && depth > 0 {
                    if let Some(parent) = path.parent() {
                        let pk = luna_core::places::path_key(parent);
                        let p = self.pane_mut();
                        p.select_only(pk);
                        p.scroll_to_current = true;
                    }
                }
            }
            return;
        }
        let p = self.pane_mut();
        let n = p.visible.len();
        if n == 0 {
            return;
        }
        if k == Key::Space {
            if m.ctrl {
                if let Some(c) = p.current.clone() {
                    if !p.selected.remove(&c) {
                        p.selected.insert(c);
                    }
                }
            }
            return;
        }
        // Sin nada señalado, Fin va al último y las demás, al primero.
        let next = p.current_pos().map_or(if k == Key::End { n - 1 } else { 0 }, |pos| p.step(pos, k));
        let Some(key) = p.key_at(next) else { return };
        if m.shift {
            p.select_range(next, m.ctrl);
        } else if m.ctrl {
            p.current = Some(key);
        } else {
            p.select_only(key);
        }
        p.scroll_to_current = true;
    }

    fn draw(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        // Panel «Buscar»: recoger resultados; si cambia la carpeta activa, buscar ahí.
        {
            let cur = self.pane().loc.dir().map(|d| d.to_path_buf());
            let root = self.search.effective_root(cur);
            let ctx = ui.ctx().clone();
            self.search.poll(&ctx, root, self.s.show_hidden, self.waker.clone());
        }
        // Progreso de los trabajos en el icono de la barra de tareas (WIN32-30).
        {
            let jobs = self.job_progress();
            let frac = if jobs.is_empty() {
                None
            } else {
                let (done, total) = jobs.iter().fold((0u64, 0u64), |(d, t), (_, p, _)| {
                    if p.bytes_total > 0 {
                        (d + p.bytes_done, t + p.bytes_total)
                    } else {
                        (d + p.files_done, t + p.files_total)
                    }
                });
                Some(if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 })
            };
            luna_platform::set_taskbar_progress(frac);
        }

        // De arriba abajo: la cabecera, las pestañas (con más de una), el cuerpo y la barra de
        // estado; y en el cuerpo, la columna de iconos, su panel y los archivos, o al revés si
        // la barra lateral va a la derecha.
        let lk = self.look();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, lk.pal.bg_dark);
        let (top, rest) = full.split_top_bottom_at_y(full.top() + topbar::bar_height(&lk));
        let tabs_h = if self.tabs.len() > 1 { topbar::tabs_height(&lk) } else { 0.0 };
        let (tabs, rest) = rest.split_top_bottom_at_y(rest.top() + tabs_h);
        let (body, status) = rest.split_top_bottom_at_y(rest.bottom() - statusbar::height(&lk));
        let right = self.s.sidebar_right;
        let rail_w = sidebar::rail_width(&lk);
        // Los archivos se quedan siempre con algo de sitio.
        let side_w = if self.s.sidebar_visible { (self.side_w * lk.k()).min(body.width() - rail_w - 200.0).max(120.0).round() } else { 0.0 };
        let cut = |r: Rect, w: f32| {
            if right {
                let (a, b) = r.split_left_right_at_x(r.right() - w);
                (b, a)
            } else {
                r.split_left_right_at_x(r.left() + w)
            }
        };
        let (rail, rest) = cut(body, rail_w);
        let (side, main) = cut(rest, side_w);

        self.rail(ui, rail, acts);
        if self.s.sidebar_visible {
            self.side_panel(ui, side, acts);
        }
        let (files, term) = self.terminal_split(main);
        self.panes(ui, files, acts);
        self.terminal_panel(ui, term);
        self.status_bar(ui, status, acts);
        if tabs_h > 0.0 {
            self.tab_row(ui, tabs, acts);
        }
        self.top_bar(ui, top, acts);

        // Las rayas entre las partes; los bordes que se arrastran, encima de todo.
        let edge = Stroke::new(1.0, lk.border);
        ui.painter().hline(full.x_range(), top.bottom(), edge);
        if tabs_h > 0.0 {
            ui.painter().hline(full.x_range(), tabs.bottom(), edge);
        }
        ui.painter().vline(if right { rail.left() } else { rail.right() }, body.y_range(), edge);
        if self.s.sidebar_visible {
            self.side_grip(ui, side);
        }
        self.terminal_grip(ui, main, term);
        for (name, r) in [("cabecera", top), ("pestañas", tabs), ("raíl", rail), ("lateral", side), ("archivos", files), ("terminal", term), ("estado", status)] {
            crate::spots::mark(name, r);
        }
    }

    /// Los paneles de archivos, uno al lado del otro.
    fn panes(&mut self, ui: &mut Ui, area: Rect, acts: &mut Vec<Action>) {
        let lk = self.look();
        let n = self.tab().panes.len();
        // Con una raya entre los dos.
        let step = ((area.width() + 1.0) / n as f32).round();
        for i in 0..n {
            let left = area.left() + i as f32 * step;
            let right = if i + 1 == n { area.right() } else { left + step - 1.0 };
            let mut r = Rect::from_min_max(pos2(left, area.top()), pos2(right, area.bottom()));
            ui.painter().rect_filled(r, 0.0, lk.surface);
            if i > 0 {
                ui.painter().vline(left - 0.5, area.y_range(), Stroke::new(1.0, lk.border));
            }
            if n > 1 {
                let (head, rest) = r.split_top_bottom_at_y(r.top() + (lk.size * 2.0).round());
                self.pane_head(ui, &lk, head, i, acts);
                r = rest;
            }
            let mut child = ui.new_child(UiBuilder::new().max_rect(r).id_salt(("panel", i)));
            child.set_clip_rect(r.intersect(ui.clip_rect()));
            self.pane_ui(&mut child, i, acts);
        }
    }

    /// En la vista dividida, la tira de encima de cada panel dice qué carpeta es y, por su
    /// color, cuál es el activo (WIN-52, WIN-53).
    fn pane_head(&self, ui: &mut Ui, lk: &Look, r: Rect, i: usize, acts: &mut Vec<Action>) {
        let t = self.tab();
        let loc = &t.panes[i].loc;
        let active = t.active == i;
        if ui.interact(r, Id::unique(("tira", i)), Sense::click()).clicked() {
            acts.push(Action::FocusPane(i));
        }
        let p = ui.painter();
        p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, mix(lk.surface, lk.border, 0.5)));
        let (x, y, end) = (r.left() + 12.0, r.center().y, r.right() - 12.0);
        let (w, _) = line(p, pos2(x, y), end - x, &display_name(loc, &self.kf), lk.bold(1.0), if active { lk.accent } else { lk.muted });
        let x = x + w + 10.0;
        if let Some(d) = loc.dir().filter(|_| end - x > 40.0) {
            line(p, pos2(x, y), end - x, &d.to_string_lossy(), lk.font(0.92), lk.muted);
        }
    }

    /// Sin bordes del sistema: los de la ventana la estiran.
    fn window_frame(&mut self, ctx: &egui::Context) {
        let maxed = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if maxed {
            return;
        }
        let screen = ctx.content_rect();
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        const B: f32 = RESIZE_EDGE;
        let (l, r, t, b) = (pos.x - screen.min.x < B, screen.max.x - pos.x < B, pos.y - screen.min.y < B, screen.max.y - pos.y < B);
        use egui::viewport::ResizeDirection as D;
        let dir = match (l, r, t, b) {
            (true, _, true, _) => Some(D::NorthWest),
            (_, true, true, _) => Some(D::NorthEast),
            (true, _, _, true) => Some(D::SouthWest),
            (_, true, _, true) => Some(D::SouthEast),
            (true, ..) => Some(D::West),
            (_, true, ..) => Some(D::East),
            (_, _, true, _) => Some(D::North),
            (.., true) => Some(D::South),
            _ => None,
        };
        let Some(dir) = dir else { return };
        let icon = match dir {
            D::North | D::South => CursorIcon::ResizeVertical,
            D::East | D::West => CursorIcon::ResizeHorizontal,
            D::NorthWest | D::SouthEast => CursorIcon::ResizeNwSe,
            D::NorthEast | D::SouthWest => CursorIcon::ResizeNeSw,
        };
        ctx.set_cursor_icon(icon);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }
}

/// `%USERPROFILE%\x` → ruta real; `~` → carpeta personal.
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('%') {
            Some(j) => {
                let name = &after[..j];
                match std::env::var(name) {
                    Ok(v) if !name.is_empty() => out.push_str(&v),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[j + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    if out == "~" || out.starts_with("~\\") || out.starts_with("~/") {
        if let Ok(h) = std::env::var("USERPROFILE") {
            out = format!("{h}{}", &out[1..]);
        }
    }
    out
}

/// ¿Se acaba de pulsar esa tecla? Lo que se repite por tenerla pulsada no cuenta.
pub fn pressed_once(ctx: &egui::Context, key: Key) -> bool {
    ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: k, pressed: true, repeat: false, .. } if *k == key)))
}
