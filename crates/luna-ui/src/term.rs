//! El terminal integrado (TER, WIN-70…74, WIN32-28/29), como el de Cid: una cabecera con una
//! ficha por sesión y el terminal de borde a borde. Las carpetas de Windows tienen una, con el
//! intérprete de Ajustes, y cada distribución de WSL la suya: la carpeta decide cuál se ve.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{pos2, vec2, Align2, CursorIcon, Id, Rect, Sense, Stroke, Ui, UiBuilder, Vec2};
use luna_core::i18n::tr;
use luna_core::places::same_path;
use luna_core::remote::{Protocol, RemoteLocation};
use luna_core::Location;
use luna_platform::wsl_split;
use luna_term::{ShellKind, TermEvent, Terminal};

use crate::app::LunaApp;
use crate::lineicons::Icon;
use crate::theme::mix;
use crate::widgets::{flat_button, text_w};

/// Los terminales abiertos. Se crean la primera vez que se ven; ocultarlos no los cierra.
pub struct Terminals {
    pub all: Vec<Terminal>,
    /// Cuál se ve, si el panel está a la vista.
    pub at: usize,
    pub open: bool,
    /// La carpeta del panel activo, la última vez que se miró: se le sigue cuando cambia
    /// (WIN-72).
    active: Option<PathBuf>,
    /// Adónde se ha mandado el que se ve.
    pub dir: Option<PathBuf>,
    /// Clic simple pendiente de escribirse (TER-11).
    pub click: Option<(PathBuf, Instant)>,
    /// Dónde se pintó (para soltar archivos encima, TER-12).
    pub rect: Rect,
}

impl Default for Terminals {
    fn default() -> Self {
        Terminals { all: Vec::new(), at: 0, open: false, active: None, dir: None, click: None, rect: Rect::NOTHING }
    }
}

impl Terminals {
    /// El que está a la vista.
    pub fn shown(&mut self) -> Option<&mut Terminal> {
        self.all.get_mut(self.at).filter(|_| self.open)
    }

    /// Las teclas son suyas.
    pub fn has_focus(&self) -> bool {
        self.open && self.all.get(self.at).is_some_and(|t| t.has_focus())
    }

    /// Lo oculta: los intérpretes siguen vivos y el foco vuelve a los archivos (WIN-71).
    pub fn hide(&mut self) {
        self.open = false;
        self.click = None;
    }

    /// Cierra uno. Si era el que se veía, queda el de al lado; sin ninguno, se quita el panel.
    fn close(&mut self, i: usize) {
        self.all.remove(i);
        if self.at > i || self.at == self.all.len() {
            self.at = self.at.saturating_sub(1);
        }
        self.click = None;
        if self.all.is_empty() {
            self.hide();
            self.dir = None;
        }
    }

    /// Escribe las rutas enteras, con sus comillas (TER-12), y toma el foco.
    pub fn drop_files(&mut self, files: &[PathBuf]) {
        if let Some(t) = self.shown() {
            let text: Vec<String> = files.iter().map(|p| t.quote(p, false)).collect();
            t.insert(&format!("{} ", text.join(" ")));
            t.focus();
        }
    }

    /// Escribe el nombre del elemento pulsado, pasado el intervalo de doble clic y solo si el
    /// intérprete espera órdenes (TER-11, WIN-73).
    fn flush_click(&mut self, ctx: &egui::Context) {
        let Some((path, at)) = &self.click else { return };
        let wait = Duration::from_secs_f64(ctx.options(|o| o.input_options.max_double_click_delay));
        if at.elapsed() < wait {
            ctx.request_repaint_after(wait - at.elapsed());
            return;
        }
        let path = path.clone();
        let dir = self.dir.take();
        self.click = None;
        if let Some(t) = self.shown() {
            // El nombre a secas, si la sesión es la de esa carpeta y está en ella.
            let here = path.parent().zip(dir.as_deref()).is_some_and(|(a, b)| same_dir(a, b) && t.serves(a));
            t.offer(&format!("{} ", t.quote(&path, here)));
        }
        self.dir = dir;
    }
}

/// Lo que se le dice a `ssh` para abrir una sesión en esa carpeta. La orden la lee el
/// intérprete del servidor: la carpeta va entre comillas simples, que allí no interpretan nada.
pub fn ssh_arguments(at: &RemoteLocation) -> Vec<String> {
    let mut args = luna_integrations::remote::ssh::options(&at.server);
    args.extend(["-t".into(), "--".into(), at.server.host.clone()]);
    if !at.path.is_empty() {
        let folder = at.path.replace('\'', r"'\''");
        args.push(format!("cd -- '{folder}'; exec \"${{SHELL:-/bin/sh}}\" -l"));
    }
    args
}

/// La misma carpeta. En Linux, las mayúsculas cuentan.
fn same_dir(a: &Path, b: &Path) -> bool {
    match (wsl_split(a), wsl_split(b)) {
        (Some((d, p)), Some((e, q))) => d.eq_ignore_ascii_case(&e) && p == q,
        _ => same_path(a, b),
    }
}

/// El nombre de una ficha: el servidor, la distribución o el intérprete.
fn name(t: &Terminal) -> String {
    if let Some(title) = t.title() {
        return title.to_string();
    }
    match (t.distro(), t.shell_kind()) {
        (Some(d), _) => d.to_string(),
        (None, ShellKind::PowerShell) => "PowerShell".into(),
        (None, ShellKind::Cmd) => tr("Símbolo del sistema"),
        (None, ShellKind::Wsl) => "Linux".into(),
        (None, _) => t.program().to_string(),
    }
}

impl LunaApp {
    /// Carpeta que sigue el terminal: la del panel activo si es una carpeta de verdad.
    pub fn terminal_target(&self) -> Option<PathBuf> {
        self.pane().loc.dir().map(|d| d.to_path_buf())
    }

    /// Muestra el terminal que toca a `dir` (o a la carpeta activa, o a la personal) y le da el
    /// foco (WIN-70/71).
    pub fn show_terminal(&mut self, dir: Option<PathBuf>) {
        self.terms.active = self.terminal_target();
        // En una carpeta de un servidor SFTP, el que se pide es el suyo.
        let server = match &self.pane().loc {
            Location::Remote(r) if !r.path.is_empty() => Some(r.to_path()).filter(|p| self.has_ssh_terminal(p)),
            _ => None,
        };
        let dir = dir.or(server).or_else(|| self.terms.active.clone()).unwrap_or_else(|| self.kf.home.clone());
        self.terms.open = self.send_terminal(&dir) || self.terms.open;
        if let Some(t) = self.terms.shown() {
            t.focus();
        }
    }

    /// Deja a mano el terminal que toca a `dir` y lo lleva allí; si no está abierto, lo abre.
    pub(crate) fn send_terminal(&mut self, dir: &Path) -> bool {
        self.terms.dir = Some(dir.to_path_buf());
        if let Some(i) = self.terms.all.iter().position(|t| t.serves(dir)) {
            self.terms.at = i;
            self.terms.all[i].follow(dir);
            return true;
        }
        if let Some(at) = RemoteLocation::from_path(dir) {
            return self.open_ssh_terminal(at);
        }
        // Las pruebas no encienden ninguna distribución.
        #[cfg(test)]
        let opened = Terminal::stand_in(dir, &self.s.terminal_shell);
        #[cfg(not(test))]
        let opened = Terminal::new(dir, &self.s.terminal_shell);
        match opened {
            Ok(t) => {
                self.terms.all.push(t);
                self.terms.at = self.terms.all.len() - 1;
                true
            }
            Err(why) => {
                self.errors(tr("No se pudo abrir el terminal"), vec![why]);
                false
            }
        }
    }

    /// ¿Se puede abrir un terminal en esa carpeta de un servidor? Solo por SSH.
    pub fn has_ssh_terminal(&self, dir: &Path) -> bool {
        RemoteLocation::from_path(dir).is_some_and(|at| at.server.protocol == Protocol::Sftp)
    }

    fn open_ssh_terminal(&mut self, at: RemoteLocation) -> bool {
        if at.server.protocol != Protocol::Sftp {
            self.set_status(tr("Por FTP no hay terminal: solo por SSH."));
            return false;
        }
        // Antes de saber si hay intérprete no se abre nada: se pregunta y se vuelve aquí.
        if !self.servers.has_shell(&at.server) {
            self.check_shell(at, false);
            return false;
        }
        let title = at.server.host.clone();
        #[cfg(test)]
        let opened = {
            self.ssh_commands.push(ssh_arguments(&at));
            Terminal::ssh_stand_in(&at.to_path(), title, &self.s.terminal_shell)
        };
        #[cfg(not(test))]
        let opened = Terminal::ssh(&at.to_path(), title, &luna_integrations::remote::ssh::program(), &ssh_arguments(&at));
        match opened {
            Ok(t) => {
                self.terms.all.push(t);
                self.terms.at = self.terms.all.len() - 1;
                true
            }
            Err(why) => {
                self.errors(tr("No se pudo abrir el terminal"), vec![why]);
                false
            }
        }
    }

    /// El `ssh` de una carpeta de un servidor en la consola de Windows.
    pub(crate) fn external_ssh(&mut self, at: RemoteLocation) {
        if !self.servers.has_shell(&at.server) {
            return self.check_shell(at, true);
        }
        let args = ssh_arguments(&at);
        #[cfg(test)]
        self.ssh_commands.push(args);
        #[cfg(not(test))]
        if let Err(why) = luna_platform::open_console(&luna_integrations::remote::ssh::program(), &args) {
            self.errors(tr("No se pudo abrir el terminal"), vec![why]);
        }
    }

    /// El servidor ha dicho que sí da un intérprete.
    pub(crate) fn ssh_checked(&mut self, at: RemoteLocation, outside: bool) {
        if outside {
            return self.external_ssh(at);
        }
        self.terms.active = self.terminal_target();
        self.terms.open = self.send_terminal(&at.to_path()) || self.terms.open;
        if let Some(t) = self.terms.shown() {
            t.focus();
        }
    }

    /// Los archivos y, debajo, el terminal si está a la vista (TER-01/02, WIN-70).
    pub(crate) fn terminal_split(&mut self, main: Rect) -> (Rect, Rect) {
        if self.terms.shown().is_none() {
            return (main, Rect::from_min_max(main.left_bottom(), main.max));
        }
        let (min, max) = self.terminal_range(main);
        main.split_top_bottom_at_y(main.bottom() - (self.s.terminal_height as f32).clamp(min, max).round())
    }

    /// Entre qué altos se estira el terminal, con su cabecera.
    fn terminal_range(&self, main: Rect) -> (f32, f32) {
        let min = (self.look().size * 2.1).round() + 60.0;
        (min, (main.height() - 120.0).max(min))
    }

    /// El terminal, bajo los paneles de archivos. Sigue a la carpeta activa, y cada sesión se
    /// cierra sola cuando su intérprete termina (WIN-70…73).
    pub(crate) fn terminal_panel(&mut self, ui: &mut Ui, area: Rect) {
        self.terms.rect = Rect::NOTHING;
        if self.terms.shown().is_none() {
            return;
        }
        // Seguir a la carpeta del panel activo al navegar o cambiar de panel o pestaña (WIN-72).
        let target = self.terminal_target();
        if let Some(d) = target.filter(|d| self.terms.active.as_deref().is_none_or(|a| !same_dir(a, d))) {
            self.send_terminal(&d);
            self.terms.active = Some(d);
        }
        self.terms.flush_click(ui.ctx());
        let lk = self.look();
        let pal = self.pal;
        let (head, body) = area.split_top_bottom_at_y(area.top() + (lk.size * 2.1).round());
        let y = head.center().y;

        let hide = Rect::from_center_size(pos2(head.right() - 16.0, y), Vec2::splat(22.0));
        crate::spots::mark("terminal-esconder", hide);
        let hidden = flat_button(ui, &lk, hide, Id::unique("terminal-esconder"), Icon::ChevronDown, false).on_hover_text(tr("Esconder el terminal (F4)")).clicked();

        // Las fichas: en marcha, cuál es y la × que la cierra.
        let (mut pick, mut close) = (None, None);
        let font = lk.font(0.95);
        let mut x = head.left() + 8.0;
        for (i, t) in self.terms.all.iter().enumerate() {
            let on = i == self.terms.at;
            if !on && t.has_exited() {
                close = Some(i);
                continue;
            }
            let name = name(t);
            let r = Rect::from_min_size(pos2(x, head.top() + 3.0), vec2(text_w(ui, &name, font.clone()) + 46.0, head.height() - 6.0));
            if r.right() > hide.left() {
                break;
            }
            crate::spots::mark("terminal-ficha", r);
            let resp = ui.interact(r, Id::unique(("terminal-ficha", i)), Sense::click());
            let over = resp.contains_pointer();
            let p = ui.painter();
            if on || over {
                p.rect_filled(r, 5.0, if on { lk.raised } else { mix(lk.surface, lk.raised, 0.5) });
            }
            p.circle_filled(pos2(r.left() + 11.0, y), 3.5, pal.green);
            p.text(pos2(r.left() + 21.0, y), Align2::LEFT_CENTER, &name, font.clone(), if on { lk.fg } else { lk.muted });
            if resp.clicked() {
                pick = Some(i);
            }
            if on || over {
                let r = Rect::from_center_size(pos2(r.right() - 12.0, y), Vec2::splat(16.0));
                crate::spots::mark("terminal-cerrar", r);
                if flat_button(ui, &lk, r, Id::unique(("terminal-cerrar", i)), Icon::Close, false).on_hover_text(tr("Cerrar el terminal")).clicked() {
                    (pick, close) = (None, Some(i));
                }
            }
            x = r.right() + 4.0;
        }
        if let Some(i) = pick {
            self.terms.at = i;
            self.terms.all[i].focus();
        }

        let mut child = ui.new_child(UiBuilder::new().max_rect(body).id_salt("terminal"));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        let at = self.terms.at;
        if let Some(t) = self.terms.shown() {
            // Los colores ANSI del tema (como el terminal de Cid).
            t.set_theme_colors(pal.ansi, pal.ansi.map(|_| pal.accent));
            for e in t.show(&mut child) {
                match e {
                    // Al salir el intérprete (`exit`) se cierra; la próxima vez habrá otro (TER-03).
                    TermEvent::Exited => close = Some(at),
                    TermEvent::Failed(why) => {
                        close = Some(at);
                        self.errors(tr("No se pudo abrir el terminal"), vec![why]);
                    }
                    TermEvent::Cwd(_) => {}
                }
            }
        }
        self.terms.rect = body;
        if let Some(i) = close {
            self.terms.close(i);
        } else if hidden {
            self.terms.hide();
        }
    }

    /// El borde de arriba del terminal: se arrastra para darle más o menos alto, que se guarda
    /// al soltarlo (TER-02).
    pub(crate) fn terminal_grip(&mut self, ui: &mut Ui, main: Rect, term: Rect) {
        if self.terms.shown().is_none() || term.height() <= 0.0 {
            return;
        }
        let lk = self.look();
        let resp = ui.interact(Rect::from_min_max(pos2(term.left(), term.top() - 3.0), pos2(term.right(), term.top() + 3.0)), Id::unique("borde-terminal"), Sense::drag());
        crate::spots::mark("borde-terminal", resp.rect);
        let hot = resp.hovered() || resp.dragged();
        if hot {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if let Some(at) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
            let (min, max) = self.terminal_range(main);
            self.s.terminal_height = (main.bottom() - at.y).clamp(min, max).round() as i64;
        }
        if resp.drag_stopped() {
            self.touch_settings();
        }
        let focused = self.terms.has_focus();
        let (w, color) = if focused { (2.0, lk.accent) } else if hot { (1.0, lk.accent) } else { (1.0, lk.border) };
        ui.painter().hline(term.x_range(), term.top(), Stroke::new(w, color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys_tests::Win;
    use crate::spots;
    use egui::{Key, Modifiers};
    use luna_core::Location;

    /// Cuántas sesiones hay y la distribución de la que se ve.
    fn now(w: &Win) -> (usize, &str) {
        let t = &w.app.terms;
        (t.all.len(), t.all.get(t.at).and_then(|t| t.distro()).unwrap_or(""))
    }

    /// Cambia de carpeta sin leerla: las de Linux de aquí no existen.
    fn go(w: &mut Win, dir: &Path) {
        w.app.pane_mut().loc = Location::Dir(dir.to_path_buf());
        w.send(vec![]);
        w.send(vec![]);
    }

    /// Cada carpeta tiene su sesión (WIN32-29), y las fichas llevan de una a otra.
    #[test]
    #[cfg(windows)]
    fn cada_carpeta_con_su_sesion() {
        let mut w = Win::new(&["a.txt", "dir/"]);
        w.app.s.terminal_shell = "cmd.exe".into();
        let here = w.tmp.path().to_path_buf();
        let linux = Path::new(r"\\wsl.localhost\Prueba\home\u");
        w.press(Key::F4, Modifiers::NONE);
        assert_eq!(now(&w), (1, ""));
        // Con el panel a la vista, entrar en una carpeta de Linux abre la sesión de su distribución.
        go(&mut w, linux);
        assert_eq!(now(&w), (2, "Prueba"));
        assert!(w.sees("Prueba") && w.sees(&tr("Símbolo del sistema")));
        go(&mut w, Path::new(r"\\wsl$\prueba\srv"));
        assert_eq!(now(&w), (2, "Prueba"));
        go(&mut w, Path::new(r"\\wsl.localhost\Otra"));
        assert_eq!(now(&w), (3, "Otra"));
        // Al volver está la de antes.
        go(&mut w, &here);
        assert_eq!((now(&w), w.app.terms.at), ((3, ""), 0));

        // Una ficha enseña la suya, hasta que se cambia de carpeta.
        let chip = |i: usize| spots::all("terminal-ficha")[i].center();
        w.click(chip(1));
        w.send(vec![]);
        assert_eq!(now(&w), (3, "Prueba"));
        go(&mut w, &here.join("dir"));
        assert_eq!(now(&w), (3, ""));

        // La × cierra la suya y queda otra; sin ninguna, se va el panel.
        let cross = |i: usize| {
            let chip = spots::all("terminal-ficha")[i];
            spots::all("terminal-cerrar").into_iter().find(|r| chip.contains_rect(*r)).unwrap().center()
        };
        for (i, left) in [(0, (2, "Prueba")), (0, (1, "Otra")), (0, (0, ""))] {
            w.pause();
            w.click(cross(i));
            assert_eq!((now(&w), w.app.terms.open), (left, left.0 > 0));
            w.send(vec![]);
        }
        assert!(spots::all("terminal-ficha").is_empty());

        // Esconder no cierra: al enseñarlo en una carpeta de Linux, es el de Linux.
        go(&mut w, linux);
        w.press(Key::F4, Modifiers::NONE);
        assert_eq!((now(&w), w.app.terms.open), ((1, "Prueba"), true));
        w.press(Key::F4, Modifiers::NONE);
        assert_eq!((now(&w), w.app.terms.open), ((1, "Prueba"), false));
    }

    /// Un clic en un archivo escribe su nombre (TER-11); si el intérprete no está en esa
    /// carpeta, la ruta entera.
    #[test]
    #[cfg(windows)]
    fn el_clic_escribe_el_nombre() {
        let mut w = Win::new(&["a.txt", "dir/"]);
        w.app.s.terminal_shell = "cmd.exe".into();
        w.press(Key::F4, Modifiers::NONE);
        // Lo que hay escrito en el terminal (una línea larga va en dos renglones).
        let typed = |w: &mut Win, end: &str| {
            let start = Instant::now();
            loop {
                let seen = w.send(vec![]);
                let text: String = seen.iter().filter(|(_, r)| w.app.terms.rect.contains(r.center())).map(|(t, _)| t.as_str()).collect();
                if text.trim_end().ends_with(end) {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(10), "no escribe «{end}»: {text}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        typed(&mut w, ">");
        let file = w.path("a.txt");
        w.app.terms.click = Some((file.clone(), Instant::now()));
        typed(&mut w, ">a.txt");
        w.app.terms.all[0].insert("\x1b");
        typed(&mut w, ">");
        w.app.terms.dir = Some(w.path("dir"));
        w.app.terms.click = Some((file.clone(), Instant::now() - Duration::from_secs(1)));
        w.app.terms.flush_click(&w.ctx.clone());
        typed(&mut w, &format!(">{}", file.display()));
    }

    /// «Abrir terminal aquí» en una subcarpeta se queda en ella hasta que se navega.
    #[test]
    #[cfg(windows)]
    fn abrir_en_una_subcarpeta() {
        let mut w = Win::new(&["dir/", "otra/"]);
        w.app.s.terminal_shell = "cmd.exe".into();
        let (dir, other) = (w.path("dir"), w.path("otra"));
        w.app.show_terminal(Some(dir.clone()));
        w.send(vec![]);
        w.send(vec![]);
        assert_eq!(w.app.terms.dir.as_deref(), Some(dir.as_path()));
        go(&mut w, &other);
        assert_eq!(w.app.terms.dir.as_deref(), Some(other.as_path()));
        assert!(same_dir(Path::new(r"\\wsl$\a\X"), Path::new(r"\\wsl.localhost\A\X")) && !same_dir(Path::new(r"\\wsl$\a\X"), Path::new(r"\\wsl$\a\x")));
        assert!(same_dir(Path::new(r"C:\X"), Path::new(r"c:\x")));
    }
}
