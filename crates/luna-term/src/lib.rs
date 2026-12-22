//! Terminal integrado (TER-*, WIN32-28) con ConPTY, para la ventana de `luna-ui`.
//!
//! - Proceso y emulación: `alacritty_terminal` (ConPTY de Windows, emulador xterm con
//!   pantalla alternativa, 256 colores y color real, historial de 5000 líneas). Su bucle de
//!   E/S corre en un hilo propio; la interfaz nunca se bloquea esperando al shell.
//! - Qué se arranca (`shell.rs`): en una carpeta de una distribución de WSL, su sesión; en
//!   las demás, el intérprete elegido en Ajustes.
//! - Integración con el shell: a PowerShell sin argumentos se le envuelve `prompt` y a cmd
//!   se le da un `PROMPT` para que emitan OSC 133;A (indicador) y OSC 9;9 (carpeta), que
//!   se leen al vuelo (`osc.rs`). Las sesiones de WSL se presentan al arrancar (`wsl.rs`).
//! - «Espera órdenes» (TER-09/11): en [`Terminal::is_idle`] y, en WSL, en `wsl.rs`.

mod keys;
mod osc;
mod pty;
mod render;
mod shell;
mod wsl;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::event_loop::{EventLoop, Msg, State};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::tty;
use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Sense, TextStyle, vec2};
use luna_core::i18n::{tr, trf};

pub use keys::{key_to_bytes, paste_bytes};
pub use shell::ShellKind;

use pty::{Listener, LunaPty, Shared};
use render::{Geometry, Palette};
use shell::Launch;

pub enum TermEvent {
    /// No llegó a arrancar: lo que dejó dicho (una distribución que no está…).
    Failed(String),
    /// El proceso terminó: la interfaz cierra el panel.
    Exited,
    /// Pidió cambiar de carpeta (OSC 7 o similar): la interfaz puede seguirle.
    Cwd(PathBuf),
    /// Clic derecho en el terminal: la interfaz abre el menú de copiar y pegar (TER-22).
    ContextMenu(Pos2),
}

/// Margen alrededor de la rejilla (TER-21).
const MARGIN: egui::Vec2 = vec2(6.0, 4.0);
/// Alto mínimo del widget (TER-21).
const MIN_HEIGHT: f32 = 48.0;
/// Líneas del historial (TER-20).
const HISTORY: usize = 5000;

type IoThread = JoinHandle<(EventLoop<LunaPty, Listener>, State)>;

pub struct Terminal {
    term: Arc<FairMutex<Term<Listener>>>,
    shared: Arc<Shared>,
    thread: Option<IoThread>,
    /// PID del shell.
    pid: Option<u32>,
    #[cfg(target_os = "linux")]
    shell_fd: Option<std::os::fd::OwnedFd>,
    kind: ShellKind,
    program: String,
    /// La distribución de WSL que se ha pedido (la que es, en `shared.linux`).
    distro: Option<String>,
    /// Es el intérprete de Ajustes: el de las carpetas de Windows.
    general: bool,
    /// Última carpeta conocida (la seguida o la que comunicó el shell).
    cwd: PathBuf,
    /// Adónde se le ha mandado, mientras no llega: por dónde pase entretanto no es cosa de quien
    /// lo usa.
    aim: Option<PathBuf>,
    /// La última carpeta en la que se le ha visto, tal como la da.
    real: Option<PathBuf>,
    /// Dice él mismo en qué carpeta está (OSC 7 o 9;9): no hace falta mirarlo.
    tells: bool,
    /// Una carpeta recién vista, a la espera de que se quede en ella.
    #[cfg(target_os = "linux")]
    passing: Option<(PathBuf, Instant)>,
    cols: usize,
    rows: usize,
    id: egui::Id,
    /// Tenía el foco en el último fotograma.
    focused: bool,
    want_focus: bool,
    exited_reported: bool,
    /// Indicadores vistos cuando el usuario pulsó Intro por última vez.
    enter_mark: Option<u64>,
    wheel_acc: f32,
    selecting: bool,
    /// Tras Alt+letra enviado como tecla, se ignora el texto que la acompaña.
    suppress_text: bool,
    /// Colores ANSI y cursor del tema de la aplicación (sin ellos, los de serie).
    theme_ansi: Option<[egui::Color32; 16]>,
    theme_cursor: Option<egui::Color32>,
    /// Una sesión de `ssh`: la carpeta del servidor en la que empezó, y cómo llamarla.
    remote: Option<Remote>,
}

/// Carpeta inicial (TER-05): la pedida si existe; si no, la personal; si no, `C:\`.
fn start_dir(cwd: &Path) -> PathBuf {
    if cwd.is_dir() { cwd.to_path_buf() } else { home() }
}

fn home() -> PathBuf {
    #[cfg(windows)]
    { std::env::var_os("USERPROFILE").map(PathBuf::from).filter(|h| h.is_dir()).unwrap_or_else(|| PathBuf::from("C:\\")) }
    #[cfg(not(windows))]
    { std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_dir()).unwrap_or_else(|| PathBuf::from("/")) }
}

/// El entorno de más. A Linux solo pasan las variables que nombra `WSLENV`.
fn environment(kind: ShellKind) -> HashMap<String, String> {
    let mut env = HashMap::from([("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), ("TERM_PROGRAM", "luna")].map(|(k, v)| (k.to_string(), v.to_string())));
    if kind == ShellKind::Cmd {
        env.insert("PROMPT".into(), shell::CMD_PROMPT.into());
    }
    if kind == ShellKind::Wsl {
        let before = std::env::var("WSLENV").ok().filter(|v| !v.is_empty());
        env.insert("WSLENV".into(), before.into_iter().chain(["COLORTERM:TERM_PROGRAM".to_string()]).collect::<Vec<_>>().join(":"));
    }
    env
}

struct Remote {
    at: PathBuf,
    title: String,
    since: Instant,
}

/// Una sesión que se cierra antes de este rato y con error no ha llegado a servir.
const BRIEF: Duration = Duration::from_secs(10);

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

impl Terminal {
    /// Arranca el terminal que toca a `cwd`: en una carpeta de una distribución de WSL, su
    /// sesión; en las demás, `shell` (vacío = PowerShell 7 si está, si no Windows PowerShell).
    pub fn new(cwd: &Path, shell: &str) -> Result<Terminal, String> {
        Terminal::start(cwd, shell::launch(cwd, shell))
    }

    /// Una sesión de `ssh` en `at`, una carpeta de un servidor: `args` ya lleva el equipo y la
    /// orden. La contraseña, si hace falta, la pide `ssh` en el propio terminal.
    pub fn ssh(at: &Path, title: String, program: &Path, args: &[String]) -> Result<Terminal, String> {
        let cmdline = luna_platform::command_line(&program.to_string_lossy(), args);
        let launch = Launch { cmdline, kind: ShellKind::Posix, distro: None, general: false, hello: false };
        let mut t = Terminal::start(&home(), launch)?;
        t.remote = Some(Remote { at: at.to_path_buf(), title, since: Instant::now() });
        Ok(t)
    }

    /// Como [`Terminal::ssh`] pero con un intérprete de Windows, para las pruebas.
    #[doc(hidden)]
    pub fn ssh_stand_in(at: &Path, title: String, shell: &str) -> Result<Terminal, String> {
        let mut t = Terminal::start(&home(), Launch { general: false, ..shell::launch(Path::new("C:\\"), shell) })?;
        t.remote = Some(Remote { at: at.to_path_buf(), title, since: Instant::now() });
        Ok(t)
    }

    /// El nombre de una sesión de un servidor.
    pub fn title(&self) -> Option<&str> {
        self.remote.as_ref().map(|r| r.title.as_str())
    }

    /// La sesión de una carpeta de Linux con un intérprete de Windows, para las pruebas.
    #[doc(hidden)]
    pub fn stand_in(cwd: &Path, shell: &str) -> Result<Terminal, String> {
        let distro = luna_platform::wsl_split(cwd).map(|(d, _)| d);
        Terminal::start(cwd, Launch { general: distro.is_none(), distro, ..shell::launch(Path::new("C:\\"), shell) })
    }

    fn start(cwd: &Path, launch: Launch) -> Result<Terminal, String> {
        let Launch { cmdline, kind, distro, general, hello } = launch;
        let (program, _) = shell::split_program(&cmdline);
        // A una carpeta de Linux se va con la orden: mirar aquí si existe podría tener que
        // encender la distribución.
        let linux = luna_platform::wsl_split(cwd).is_some();
        let cwd = if linux { cwd.to_path_buf() } else { start_dir(cwd) };

        let size = WindowSize { num_lines: 24, num_cols: 80, cell_width: 8, cell_height: 16 };
        #[cfg(windows)]
        let terminal_shell = tty::Shell::new(cmdline, Vec::new());
        #[cfg(unix)]
        let terminal_shell = {
            let mut words = shlex::split(&cmdline).ok_or_else(|| format!("Orden de intérprete inválida: {cmdline}"))?.into_iter();
            let executable = words.next().ok_or_else(|| "Falta el intérprete de comandos".to_string())?;
            tty::Shell::new(executable, words.collect())
        };
        let options = tty::Options {
            shell: Some(terminal_shell),
            working_directory: Some(if linux { home() } else { cwd.clone() }),
            drain_on_exit: true,
            env: environment(kind),
            #[cfg(windows)]
            escape_args: false,
        };
        let err = |e: std::io::Error| format!("{} «{program}»: {e}", tr("No se pudo iniciar el terminal"));
        let raw = tty::new(&options, size, 0).map_err(err)?;
        #[cfg(windows)]
        let pid = raw.child_watcher().pid().map(|p| p.get());
        #[cfg(unix)]
        let pid = Some(raw.child().id());

        // Obtener el descriptor antes de que el hilo pueda recoger al hijo.
        #[cfg(target_os = "linux")]
        let shell_fd = {
            use rustix::process::{pidfd_open, Pid, PidfdFlags};
            Pid::from_raw(raw.child().id() as i32).and_then(|id| pidfd_open(id, PidfdFlags::empty()).ok())
        };
        let shared = Arc::new(Shared::new(size, hello));
        shared.waiting.lock().unwrap().at = Some(cwd.clone());
        let listener = Listener(shared.clone());
        let config = Config { scrolling_history: HISTORY, ..Config::default() };
        let term = Term::new(config, &TermSize::new(80, 24), listener.clone());
        let term = Arc::new(FairMutex::new(term));
        let pty = LunaPty::new(raw, shared.clone());
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false).map_err(err)?;
        let _ = shared.sender.set(event_loop.channel());
        let thread = event_loop.spawn();

        Ok(Terminal {
            term,
            shared,
            thread: Some(thread),
            #[cfg(target_os = "linux")]
            shell_fd,
            pid,
            kind,
            program: shell::stem(&program),
            distro,
            general,
            cwd,
            aim: None,
            real: None,
            tells: false,
            #[cfg(target_os = "linux")]
            passing: None,
            cols: 80,
            rows: 24,
            id: egui::Id::unique(("luna-term", NEXT_ID.fetch_add(1, Ordering::Relaxed))),
            focused: false,
            want_focus: false,
            exited_reported: false,
            enter_mark: None,
            wheel_acc: 0.0,
            selecting: false,
            suppress_text: false,
            theme_ansi: None,
            theme_cursor: None,
            remote: None,
        })
    }

    /// ¿Es el terminal que toca a `dir`? La sesión de una distribución, a sus carpetas; el
    /// intérprete de Ajustes, a las de Windows.
    pub fn serves(&self, dir: &Path) -> bool {
        // Una de `ssh`, solo a la carpeta en la que se abrió: no se sabe mandarla a otra.
        if let Some(remote) = &self.remote {
            return dir == remote.at;
        }
        if luna_core::remote::is_remote_path(dir) {
            return false;
        }
        match luna_platform::wsl_split(dir) {
            Some((d, _)) => self.distro().is_some_and(|mine| mine.eq_ignore_ascii_case(&d)),
            None => self.general,
        }
    }

    /// La distribución de WSL de la sesión.
    pub fn distro(&self) -> Option<&str> {
        self.shared.linux.get().map(|l| l.distro.as_str()).or(self.distro.as_deref())
    }

    /// El nombre del programa, sin carpeta ni extensión.
    pub fn program(&self) -> &str {
        &self.program
    }

    /// Pinta el terminal en todo el espacio de `ui` y procesa teclado y ratón si tiene el foco.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Vec<TermEvent> {
        {
            let mut ctx = self.shared.ctx.lock().unwrap();
            if ctx.is_none() {
                *ctx = Some(ui.ctx().clone());
            }
        }
        let mut pal = Palette::from_visuals(ui.visuals());
        if let Some(a) = self.theme_ansi {
            pal.ansi = a;
        }
        if let Some(c) = self.theme_cursor {
            pal.cursor = c;
        }
        *self.shared.palette.lock().unwrap() = pal.to_rgb_table();

        // Geometría: celda = ancho de «M» × alto de línea (TER-21).
        let font = TextStyle::Monospace.resolve(ui.style());
        let (cw, ch) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
        let avail = ui.available_size();
        let size = vec2(avail.x.max(MARGIN.x * 2.0 + cw * 2.0), avail.y.max(MIN_HEIGHT));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let response = ui.interact(rect, self.id, Sense::click_and_drag());
        let inner = rect.shrink2(MARGIN);
        let cols = ((inner.width() / cw).floor() as usize).max(2);
        let rows = ((inner.height() / ch).floor() as usize).max(1);
        if (cols, rows) != (self.cols, self.rows) {
            self.resize(cols, rows, cw, ch);
        }
        let geo = Geometry { origin: inner.min, cell: vec2(cw, ch) };

        // Foco.
        if response.clicked() || response.drag_started() || response.secondary_clicked() {
            response.request_focus();
        }
        if self.want_focus {
            response.request_focus();
            self.want_focus = false;
        }
        let has_focus = response.has_focus();
        self.focused = has_focus;
        if has_focus {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    self.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
        }

        // Teclado.
        if has_focus {
            self.handle_keyboard(ui);
        }

        // Ratón: botón derecho abre el menú de copiar y pegar (TER-22).
        let context_menu = if response.secondary_clicked() { response.interact_pointer_pos() } else { None };
        if response.hovered() {
            self.handle_wheel(ui, ch);
        }
        self.handle_selection(ui, &response, geo);

        // Programa que pide copiar (OSC 52).
        if let Some(text) = self.shared.clipboard.lock().unwrap().take() {
            ui.ctx().copy_text(text);
        }

        // Dibujo.
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, pal.bg);
        {
            let term = self.term.lock();
            render::paint(&painter, geo, &font, &term, &pal, has_focus);
        }
        if self.starting() && self.term.lock().grid().cursor.point == Point::new(Line(0), Column(0)) {
            // Una distribución apagada tarda unos segundos en encenderse.
            let name = self.distro().unwrap_or("Linux");
            painter.text(inner.min + vec2(cw * 2.0, 0.0), egui::Align2::LEFT_TOP, trf("Abriendo %1…", &[name]), font, ui.visuals().weak_text_color());
        }
        self.ask();

        // Eventos para la interfaz.
        let mut events = Vec::new();
        let told = self.shared.cwd.lock().unwrap().take();
        if let Some(mut dir) = told {
            // Un intérprete de Linux dice la carpeta a su manera.
            if let Some(p) = dir.to_str().filter(|p| self.kind == ShellKind::Wsl && p.starts_with('/')) {
                dir = luna_platform::wsl_unpath(p, self.distro().unwrap_or_default(), self.drives());
                self.shared.waiting.lock().unwrap().at = Some(dir.clone());
            }
            self.tells = true;
            events.extend(self.moved(dir).map(TermEvent::Cwd));
        }
        #[cfg(target_os = "linux")]
        if let Some(dir) = self.look(ui.ctx()) {
            events.extend(self.moved(dir).map(TermEvent::Cwd));
        }
        if !self.exited_reported && self.has_exited() {
            self.exited_reported = true;
            // De `ssh`, 255 es un fallo suyo; y lo que se cierra enseguida con error tampoco ha servido.
            let status = self.shared.status.lock().unwrap().unwrap_or(0);
            let broken = self.remote.as_ref().is_some_and(|r| status == 255 || (status != 0 && r.since.elapsed() < BRIEF));
            events.push(if self.starting() || broken { TermEvent::Failed(self.text()) } else { TermEvent::Exited });
        }
        if let Some(pos) = context_menu {
            events.push(TermEvent::ContextMenu(pos));
        }
        events
    }

    /// Se le ha visto en `dir`. Devuelve la carpeta si ha ido por su cuenta (una orden de quien lo
    /// usa) y no porque se le haya mandado.
    fn moved(&mut self, dir: PathBuf) -> Option<PathBuf> {
        if self.real.as_ref() == Some(&dir) {
            return None;
        }
        self.real = Some(dir.clone());
        // El sistema da la carpeta de verdad, sin los enlaces por los que se ha llegado.
        let same = |to: &Path| to == dir || (cfg!(target_os = "linux") && std::fs::canonicalize(to).is_ok_and(|to| to == dir));
        if let Some(aim) = &self.aim {
            if same(aim) {
                self.cwd = self.aim.take()?;
            }
            return None;
        }
        if same(&self.cwd) {
            return None;
        }
        self.cwd = dir.clone();
        // Lo que haga al arrancar, antes de recibir ninguna orden, es cosa de su configuración.
        self.enter_mark.map(|_| dir)
    }

    /// Dónde está el shell, si no lo dice él: bash y zsh solo lo cuentan si se les configura.
    /// Se espera un momento a que se quede, por si es un bucle que entra y sale de carpetas.
    #[cfg(target_os = "linux")]
    fn look(&mut self, ctx: &egui::Context) -> Option<PathBuf> {
        const STAY: Duration = Duration::from_millis(80);
        if self.tells || self.remote.is_some() || self.shared.hello || self.kind != ShellKind::Posix {
            return None;
        }
        let dir = std::fs::read_link(format!("/proc/{}/cwd", self.pid?)).ok()?;
        if self.real.as_ref() == Some(&dir) {
            self.passing = None;
            return None;
        }
        let since = match &self.passing {
            Some((seen, since)) if *seen == dir => *since,
            _ => {
                self.passing = Some((dir.clone(), Instant::now()));
                Instant::now()
            }
        };
        let left = STAY.saturating_sub(since.elapsed());
        if !left.is_zero() {
            ctx.request_repaint_after(left);
            return None;
        }
        self.passing = None;
        Some(dir)
    }

    /// Hay un programa en marcha, o una sesión en otro equipo: cerrarlo lo cortaría. En WSL no se
    /// puede saber sin preguntar a Linux.
    pub fn is_busy(&self) -> bool {
        !self.has_exited() && !self.shared.hello && (self.remote.is_some() || !self.is_idle())
    }

    /// Deja de verse: las teclas ya no son suyas.
    pub fn leave(&mut self) {
        self.focused = false;
        self.want_focus = false;
    }

    /// El proceso ha terminado.
    pub fn has_exited(&self) -> bool {
        self.shared.exited.load(Ordering::SeqCst) || self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// Una sesión de WSL que aún no se ha presentado.
    fn starting(&self) -> bool {
        self.shared.hello && self.shared.linux.get().is_none()
    }

    /// Dónde tiene Linux los discos de Windows.
    fn drives(&self) -> &str {
        self.shared.linux.get().map_or("/mnt/", |l| l.drives.as_str())
    }

    /// Lo que hay en la pantalla, sin las líneas vacías.
    fn text(&self) -> String {
        let term = self.term.lock();
        let line = |l: i32| (0..term.columns()).map(|c| term.grid()[Line(l)][Column(c)].c).collect::<String>().trim_end().to_string();
        (0..term.screen_lines() as i32).map(line).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
    }

    /// Seguir a la carpeta del panel (TER-09): escribe un `cd` si no es aquella en la que ya
    /// está, el shell es conocido y espera órdenes.
    pub fn follow(&mut self, dir: &Path) {
        if self.exited_reported || self.remote.is_some() {
            return;
        }
        if self.shared.hello {
            self.aim = Some(dir.to_path_buf());
            self.shared.waiting.lock().unwrap().dir = Some(dir.to_path_buf());
            self.ask();
            return;
        }
        if dir == self.cwd || !self.is_idle() {
            return;
        }
        if let Some(input) = shell::follow_input(self.kind, dir) {
            self.cwd = dir.to_path_buf();
            self.aim = Some(dir.to_path_buf());
            self.scroll_to_bottom();
            // El propio `cd` no cuenta como orden en marcha: no se marca el Intro.
            self.shared.write(input.into_bytes());
        }
    }

    /// Escribe `text` si el shell espera órdenes (TER-11).
    pub fn offer(&mut self, text: &str) {
        if self.shared.hello {
            let bytes = self.typed(text);
            self.shared.waiting.lock().unwrap().text.extend(bytes);
            self.ask();
        } else if self.is_idle() {
            self.insert(text);
        }
    }

    /// Escribe texto como si se tecleara, haya o no un programa en marcha (TER-12).
    pub fn insert(&mut self, text: &str) {
        let bytes = self.typed(text);
        self.scroll_to_bottom();
        self.shared.write(bytes);
    }

    fn typed(&self, text: &str) -> Vec<u8> {
        keys::typed_bytes(text, self.term.lock().mode().contains(TermMode::BRACKETED_PASTE))
    }

    /// Escribe lo pendiente de una sesión de WSL, si es que espera órdenes.
    fn ask(&self) {
        if self.shared.hello {
            self.shared.ask_linux(&self.term);
        }
    }

    /// Pide el foco del teclado.
    pub fn focus(&mut self) {
        self.want_focus = true;
        if let Some(ctx) = self.shared.ctx.lock().unwrap().as_ref() {
            ctx.memory_mut(|m| m.request_focus(self.id));
            ctx.request_repaint();
        }
    }

    /// Los 16 colores ANSI y el del cursor del tema (`None`: los de serie, claros u oscuros
    /// según el fondo). El fondo, el texto y la selección salen siempre del estilo de egui.
    pub fn set_theme_colors(&mut self, ansi: Option<[egui::Color32; 16]>, cursor: Option<egui::Color32>) {
        self.theme_ansi = ansi;
        self.theme_cursor = cursor;
    }

    /// ¿Tenía el foco del teclado en el último fotograma? Mientras lo tiene, todas las
    /// teclas salvo F4 y Mayús+F4 son suyas (TER-14): la interfaz no debe usarlas como atajos.
    pub fn has_focus(&self) -> bool {
        self.focused
    }

    /// Familia del shell en marcha.
    pub fn shell_kind(&self) -> ShellKind {
        self.kind
    }

    /// `path` como la conoce este shell y con sus comillas (TER-10): en WSL, la ruta de Linux.
    /// `name`: solo el nombre.
    pub fn quote(&self, path: &Path, name: bool) -> String {
        let whole = path.to_string_lossy();
        let text = match (path.file_name().filter(|_| name).map(|n| n.to_string_lossy()), self.kind) {
            (Some(n), ShellKind::Wsl) => luna_platform::wsl_name(&n),
            (Some(n), _) => n.into_owned(),
            (None, ShellKind::Wsl) => luna_platform::wsl_path(path, self.distro().unwrap_or_default(), self.drives()).unwrap_or(whole.into_owned()),
            (None, ShellKind::Posix) => whole.replace('\\', "/"),
            (None, _) => whole.into_owned(),
        };
        shell::quote_for(self.kind, &text)
    }

    /// ¿Espera órdenes el shell? (TER-09/11). No hay `tcgetpgrp` en Windows:
    ///
    /// - Con integración (se ha visto algún OSC 133;A: PowerShell sin argumentos y cmd,
    ///   que Luna configura, o un perfil que la emita): espera órdenes si desde el último
    ///   Intro del usuario ha vuelto a pintarse el indicador. Un `Start-Sleep` o un bucle en
    ///   el propio shell cuentan como ocupado hasta que vuelve el indicador.
    /// - Sin integración: si el proceso del shell no tiene procesos hijos (en Linux, en primer
    ///   plano: los que se dejan con `&` no cuentan). En WSL los tiene
    ///   siempre: las sesiones de `wsl.rs` se lo preguntan a Linux y las demás (`wsl.exe` con
    ///   una orden) no reciben nada.
    fn is_idle(&self) -> bool {
        if self.shared.exited.load(Ordering::SeqCst) {
            return false;
        }
        let prompts = self.shared.prompts.load(Ordering::SeqCst);
        if prompts > 0 {
            return self.shared.at_prompt.load(Ordering::SeqCst)
                && self.enter_mark.is_none_or(|mark| prompts > mark);
        }
        match self.pid {
            Some(pid) => !pty::has_children(pid),
            None => true,
        }
    }

    // ---- internos ----

    fn resize(&mut self, cols: usize, rows: usize, cw: f32, ch: f32) {
        self.cols = cols;
        self.rows = rows;
        let ws = WindowSize {
            num_lines: rows as u16,
            num_cols: cols as u16,
            cell_width: cw.round() as u16,
            cell_height: ch.round() as u16,
        };
        *self.shared.size.lock().unwrap() = ws;
        self.term.lock().resize(TermSize::new(cols, rows));
        if let Some(s) = self.shared.sender.get() {
            let _ = s.send(Msg::Resize(ws));
        }
    }

    fn scroll_to_bottom(&self) {
        let mut term = self.term.lock();
        if term.grid().display_offset() != 0 {
            term.scroll_display(Scroll::Bottom);
        }
    }

    fn send_input(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if bytes.contains(&b'\r') {
            self.enter_mark = Some(self.shared.prompts.load(Ordering::SeqCst));
            // Desde ahora, adonde vaya es cosa de quien lo usa; y si no pudo llegar adonde se le
            // mandó, está donde se le vio.
            if self.aim.take().is_some() {
                if let Some(real) = &self.real {
                    self.cwd = real.clone();
                }
            }
        }
        self.scroll_to_bottom();
        self.shared.write(bytes);
    }

    /// ¿Hay texto seleccionado? Para encender «Copiar» en el menú (TER-22).
    pub fn has_selection(&self) -> bool {
        self.term.lock().selection.is_some()
    }

    /// Copia la selección, si la hay, y dice si se ha copiado algo (TER-15).
    pub fn copy_selection(&self, ctx: &egui::Context) -> bool {
        let text = self.term.lock().selection_to_string();
        match text {
            Some(t) if !t.is_empty() => {
                ctx.copy_text(t);
                true
            }
            _ => false,
        }
    }

    fn handle_keyboard(&mut self, ui: &mut egui::Ui) {
        // Se sacan de la cola los eventos que son del terminal (todas las teclas menos F4),
        // sin bloquear aquí el emulador (el hilo del pty pide repintado con él bloqueado).
        let (events, mods) = ui.input_mut(|i| {
            let all = std::mem::take(&mut i.events);
            let mut mine = Vec::new();
            let mut keep = Vec::new();
            for ev in all {
                let is_mine = match &ev {
                    Event::Text(_) | Event::Paste(_) | Event::Copy | Event::Cut => true,
                    Event::Key { key, pressed, .. } => *pressed && *key != Key::F4,
                    _ => false,
                };
                if is_mine { mine.push(ev) } else { keep.push(ev) }
            }
            i.events = keep;
            (mine, i.modifiers)
        });
        if events.is_empty() {
            self.suppress_text = false;
            return;
        }
        let mode = *self.term.lock().mode();
        let app_cursor = mode.contains(TermMode::APP_CURSOR);
        let bracketed = mode.contains(TermMode::BRACKETED_PASTE);
        let ctx = ui.ctx().clone();

        for ev in events {
            match ev {
                Event::Text(t) => {
                    if self.suppress_text {
                        self.suppress_text = false;
                        continue;
                    }
                    let mut bytes = Vec::new();
                    if mods.alt && !mods.ctrl {
                        bytes.push(0x1b);
                    }
                    bytes.extend_from_slice(t.as_bytes());
                    self.send_input(bytes);
                }
                Event::Paste(t) => self.send_input(keys::paste_bytes(&t, bracketed)),
                Event::Copy => {
                    // Ctrl+C: copia si hay selección (como Windows Terminal); si no, ^C.
                    if self.copy_selection(&ctx) {
                        self.term.lock().selection = None;
                    } else {
                        self.send_input(vec![0x03]);
                    }
                }
                Event::Cut => {
                    // Ctrl+X → ^X; Mayús+Supr llega también como «cortar».
                    if mods.shift {
                        self.send_input(b"\x1b[3;2~".to_vec());
                    } else {
                        self.send_input(vec![0x18]);
                    }
                }
                Event::Key { key, modifiers, .. } => self.handle_key(key, modifiers, app_cursor, &ctx),
                _ => {}
            }
        }
        self.suppress_text = false;
    }

    fn handle_key(&mut self, key: Key, m: Modifiers, app_cursor: bool, ctx: &egui::Context) {
        // Ctrl+Mayús+C copia; Ctrl+Mayús+V pega (TER-15).
        if m.ctrl && m.shift && !m.alt {
            match key {
                Key::C => {
                    self.copy_selection(ctx);
                    return;
                }
                Key::V => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                    return;
                }
                _ => {}
            }
        }
        // Mayús+RePág/AvPág desplaza filas − 1 (TER-15).
        if m.shift && !m.ctrl && !m.alt && matches!(key, Key::PageUp | Key::PageDown) {
            let n = self.rows.saturating_sub(1).max(1) as i32;
            let delta = if key == Key::PageUp { n } else { -n };
            self.term.lock().scroll_display(Scroll::Delta(delta));
            ctx.request_repaint();
            return;
        }
        if let Some(bytes) = keys::key_to_bytes(key, m, app_cursor) {
            if m.alt && !m.ctrl && keys::key_letter(key).is_some() {
                self.suppress_text = true;
            }
            self.send_input(bytes);
        }
    }

    fn handle_wheel(&mut self, ui: &mut egui::Ui, ch: f32) {
        let rows = self.rows as f32;
        let delta: f32 = ui.input_mut(|i| {
            let mut total = 0.0;
            i.events.retain(|ev| match ev {
                Event::MouseWheel { unit, delta, .. } => {
                    total += match unit {
                        MouseWheelUnit::Line => delta.y * 3.0,
                        MouseWheelUnit::Point => delta.y / ch,
                        MouseWheelUnit::Page => delta.y * rows,
                    };
                    false
                }
                _ => true,
            });
            total
        });
        if delta == 0.0 {
            return;
        }
        self.wheel_acc += delta;
        let lines = self.wheel_acc.trunc() as i32;
        if lines == 0 {
            return;
        }
        self.wheel_acc -= lines as f32;
        let mode = *self.term.lock().mode();
        if mode.contains(TermMode::ALT_SCREEN) && mode.contains(TermMode::ALTERNATE_SCROLL) {
            // Pantalla alternativa (less, vim): flechas (TER-17).
            let app = mode.contains(TermMode::APP_CURSOR);
            let seq: &[u8] = match (lines > 0, app) {
                (true, false) => b"\x1b[A",
                (true, true) => b"\x1bOA",
                (false, false) => b"\x1b[B",
                (false, true) => b"\x1bOB",
            };
            self.shared.write(seq.repeat(lines.unsigned_abs() as usize));
        } else {
            self.term.lock().scroll_display(Scroll::Delta(lines));
        }
        ui.ctx().request_repaint();
    }

    /// Punto de la rejilla bajo `pos` y lado de la celda.
    fn point_at(&self, pos: egui::Pos2, geo: Geometry, offset: usize) -> (Point, Side) {
        let x = (pos.x - geo.origin.x) / geo.cell.x;
        let y = ((pos.y - geo.origin.y) / geo.cell.y).floor();
        let col = (x.floor().max(0.0) as usize).min(self.cols - 1);
        let side = if x - x.floor() < 0.5 || x < 0.0 { Side::Left } else { Side::Right };
        let side = if x >= self.cols as f32 { Side::Right } else { side };
        let row = (y.max(0.0) as usize).min(self.rows - 1);
        (Point::new(Line(row as i32 - offset as i32), Column(col)), side)
    }

    /// Selección por filas con el botón izquierdo (TER-18); doble clic, palabra; triple, línea.
    fn handle_selection(&mut self, ui: &egui::Ui, response: &egui::Response, geo: Geometry) {
        let pointer = ui.input(|i| (i.pointer.press_origin(), i.pointer.interact_pos()));
        if response.drag_started_by(PointerButton::Primary) {
            if let Some(origin) = pointer.0 {
                let mut term = self.term.lock();
                let offset = term.grid().display_offset();
                let (p, side) = self.point_at(origin, geo, offset);
                term.selection = Some(Selection::new(SelectionType::Simple, p, side));
                self.selecting = true;
            }
        }
        if self.selecting && response.dragged_by(PointerButton::Primary) {
            if let Some(pos) = pointer.1 {
                let mut term = self.term.lock();
                // Arrastrar fuera desplaza el historial.
                let top = geo.origin.y;
                let bottom = geo.origin.y + self.rows as f32 * geo.cell.y;
                if pos.y < top {
                    term.scroll_display(Scroll::Delta(1));
                    ui.ctx().request_repaint();
                } else if pos.y > bottom {
                    term.scroll_display(Scroll::Delta(-1));
                    ui.ctx().request_repaint();
                }
                let offset = term.grid().display_offset();
                let (p, side) = self.point_at(pos, geo, offset);
                if let Some(sel) = term.selection.as_mut() {
                    sel.update(p, side);
                }
            }
        }
        if response.drag_stopped() {
            self.selecting = false;
        }
        let click = |ty: SelectionType, this: &Self| {
            if let Some(pos) = pointer.1 {
                let mut term = this.term.lock();
                let offset = term.grid().display_offset();
                let (p, side) = this.point_at(pos, geo, offset);
                let mut sel = Selection::new(ty, p, side);
                sel.update(p, side);
                term.selection = Some(sel);
            }
        };
        if response.triple_clicked() {
            click(SelectionType::Lines, self);
        } else if response.double_clicked() {
            click(SelectionType::Semantic, self);
        } else if response.clicked_by(PointerButton::Primary) {
            self.term.lock().selection = None;
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        #[cfg(windows)]
        if !self.shared.exited.load(Ordering::SeqCst) {
            if let Some(pid) = self.pid {
                pty::kill(pid);
            }
        }
        if let Some(s) = self.shared.sender.get() {
            let _ = s.send(Msg::Shutdown);
        }
        if let Some(t) = self.thread.take() {
            #[cfg(windows)]
            let _ = t.join();
            // El resultado de join contiene la PTY. Su destructor espera al shell,
            // incluso si este ignora SIGHUP. Nunca esperar en el hilo de la ventana.
            #[cfg(unix)]
            {
                #[cfg(target_os = "linux")]
                let shell = self.shell_fd.take();
                std::thread::spawn(move || {
                    #[cfg(target_os = "linux")]
                    if let Some(fd) = shell {
                        pty::close_shell(fd);
                    }
                    let _ = t.join();
                });
            }
        }
        *self.shared.ctx.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carpeta_inicial() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(start_dir(d.path()), d.path());
        let missing = d.path().join("no-existe");
        assert_ne!(start_dir(&missing), missing);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn cerrar_shell_que_ignora_hup() {
        use rustix::event::{poll, PollFd, PollFlags, Timespec};
        let dir = tempfile::tempdir().unwrap();
        let mut term = Terminal::new(dir.path(), "/bin/sh").unwrap();
        let Some(fd) = term.shell_fd.as_ref().map(|fd| fd.try_clone().unwrap()) else { return };
        term.send_input(b"trap '' HUP; echo listo\r".to_vec());
        let start = Instant::now();
        while term.text().matches("listo").count() < 2 && start.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(term.text().matches("listo").count() >= 2);
        let start = Instant::now();
        drop(term);
        assert!(start.elapsed() < Duration::from_secs(1));
        let mut child = [PollFd::new(&fd, PollFlags::IN)];
        assert_eq!(poll(&mut child, Some(&Timespec { tv_sec: 5, tv_nsec: 0 })).unwrap(), 1);
    }

    /// Un fotograma con el terminal; las carpetas a las que dice que ha ido por su cuenta.
    #[cfg(target_os = "linux")]
    fn frame(ctx: &egui::Context, term: &mut Terminal) -> Vec<PathBuf> {
        let mut went = Vec::new();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            went.extend(term.show(ui).into_iter().filter_map(|e| match e {
                TermEvent::Cwd(d) => Some(d),
                _ => None,
            }));
        });
        out.textures_delta.clear();
        went
    }

    #[cfg(target_os = "linux")]
    fn frames(ctx: &egui::Context, term: &mut Terminal, done: impl Fn(&Terminal, &[PathBuf]) -> bool) -> Vec<PathBuf> {
        let (start, mut went) = (Instant::now(), Vec::new());
        while !done(term, &went) {
            assert!(start.elapsed() < Duration::from_secs(10), "{went:?} {}", term.text());
            went.extend(frame(ctx, term));
            std::thread::sleep(Duration::from_millis(10));
        }
        went
    }

    /// Un `cd` escrito a mano se cuenta; los que manda Luna, no, ni aunque se manden seguidos.
    #[test]
    #[cfg(target_os = "linux")]
    fn dice_adonde_se_va_a_mano() {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap();
        for d in ["uno", "dos", "con espacio"] {
            std::fs::create_dir(root.join(d)).unwrap();
        }
        std::os::unix::fs::symlink(root.join("dos"), root.join("enlace")).unwrap();
        let ctx = egui::Context::default();
        let mut term = Terminal::new(&root, "/bin/sh").unwrap();
        frames(&ctx, &mut term, |t, _| t.real.as_ref() == Some(&root) && !t.text().is_empty());

        term.follow(&root.join("uno"));
        term.follow(&root.join("enlace"));
        // El enlace es la misma carpeta: ni al pasar por «uno» ni al llegar dice nada.
        let went = frames(&ctx, &mut term, |t, _| t.real.as_ref() == Some(&root.join("dos")));
        assert!(went.is_empty() && term.aim.is_none() && term.cwd == root.join("enlace"), "{went:?} {:?}", term.aim);

        term.send_input(b"cd ../'con espacio'\r".to_vec());
        assert_eq!(frames(&ctx, &mut term, |_, went| !went.is_empty()), [root.join("con espacio")]);
        // Y se le puede volver a mandar.
        term.follow(&root.join("uno"));
        let went = frames(&ctx, &mut term, |t, _| t.real.as_ref() == Some(&root.join("uno")));
        assert!(went.is_empty(), "{went:?}");
    }

    /// Con algo en primer plano está ocupado; con algo en segundo plano, no.
    #[test]
    #[cfg(target_os = "linux")]
    fn ocupado_solo_con_algo_en_primer_plano() {
        let dir = tempfile::tempdir().unwrap();
        let mut term = Terminal::new(dir.path(), "/bin/sh").unwrap();
        let until = |t: &Terminal, what: &str, done: &dyn Fn(&Terminal) -> bool| {
            let start = Instant::now();
            while !done(t) {
                assert!(start.elapsed() < Duration::from_secs(10), "no llega: {what}\n{}", t.text());
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        until(&term, "el indicador", &|t| !t.text().is_empty() && !t.is_busy());
        term.send_input(b"sleep 30 & echo de\"\"tras\r".to_vec());
        until(&term, "la orden", &|t| t.text().contains("detras"));
        until(&term, "que vuelva a esperar", &|t| !t.is_busy());
        term.send_input(b"sleep 30\r".to_vec());
        until(&term, "que esté ocupado", &|t| t.is_busy());
        term.send_input(vec![0x03]);
        until(&term, "que quede libre", &|t| !t.is_busy());
        term.send_input(b"kill %1\r".to_vec());
    }

    #[test]
    #[cfg(unix)]
    fn terminal_posix_ejecuta_ordenes() {
        let dir = tempfile::tempdir().unwrap();
        let mut term = Terminal::new(dir.path(), "/bin/sh").unwrap();
        term.send_input(b"printf 'luna-posix-ok\\n'\r".to_vec());
        let start = std::time::Instant::now();
        while term.text().matches("luna-posix-ok").count() < 2 && start.elapsed() < std::time::Duration::from_secs(8) {
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(term.text().matches("luna-posix-ok").count() >= 2);
        term.send_input(b"exit\r".to_vec());
    }
}

#[cfg(all(test, windows))]
mod pty_tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait(t: &Terminal, what: impl Fn(&Terminal) -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            if what(t) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    /// cmd real en ConPTY: salida, integración del indicador, `cd` y cierre limpio.
    #[test]
    fn cmd_en_conpty() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub dir");
        std::fs::create_dir(&sub).unwrap();
        let mut t = Terminal::new(dir.path(), "cmd.exe").unwrap();
        assert!(wait(&t, |t| t.shared.prompts.load(Ordering::SeqCst) > 0), "{}", t.text());
        assert!(t.is_idle());
        t.insert("echo hola-luna\r");
        assert!(wait(&t, |t| t.text().matches("hola-luna").count() >= 2));
        t.follow(&sub);
        assert!(wait(&t, |t| t.shared.cwd.lock().unwrap().as_deref() == Some(sub.as_path())), "{}", t.text());
        let start = Instant::now();
        drop(t);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    /// El shell sale con `exit`: se marca como terminado.
    #[test]
    fn salida_del_shell() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = Terminal::new(dir.path(), "cmd.exe").unwrap();
        assert!(wait(&t, |t| t.shared.prompts.load(Ordering::SeqCst) > 0));
        t.send_input(b"exit\r".to_vec());
        assert!(wait(&t, |t| t.shared.exited.load(Ordering::SeqCst)));
        assert!(!t.is_idle());
    }

    /// PowerShell por defecto: el `prompt` envuelto emite indicador y carpeta; `follow`
    /// con comillas simples en el nombre.
    #[test]
    fn powershell_integracion() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("it's a dir");
        std::fs::create_dir(&sub).unwrap();
        // La carpeta temporal puede venir con nombre corto (`RUNNER~1`) y el shell da el largo.
        let sub_real = sub.canonicalize().unwrap();
        let mut t = Terminal::new(dir.path(), "").unwrap();
        assert!(wait(&t, |t| t.shared.prompts.load(Ordering::SeqCst) > 0), "{}", t.text());
        assert!(t.is_idle());
        t.follow(&sub);
        assert!(
            wait(&t, |t| t.shared.cwd.lock().unwrap().as_ref().and_then(|c| c.canonicalize().ok()).as_ref() == Some(&sub_real)),
            "{}",
            t.text()
        );
        // Una orden larga: ocupado hasta que vuelve el indicador.
        t.send_input(b"Start-Sleep 2\r".to_vec());
        assert!(!t.is_idle());
        assert!(wait(&t, |t| t.is_idle()));
    }

    #[test]
    fn shell_inexistente() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Terminal::new(dir.path(), "no-existe-luna.exe").is_err());
    }

    /// Las rutas, como las conoce cada sesión.
    #[test]
    fn nombres_para_cada_sesion() {
        let linux = Path::new("\\\\wsl.localhost\\Prueba\\home\\u\\a b\u{F03A}c.txt");
        let mut t = Terminal::stand_in(Path::new(r"\\wsl$\Prueba\home"), "cmd.exe").unwrap();
        t.kind = ShellKind::Wsl;
        assert_eq!((t.quote(linux, true), t.quote(linux, false)), ("'a b:c.txt'".into(), "'/home/u/a b:c.txt'".into()));
        assert_eq!(t.quote(Path::new(r"C:\a\b c"), false), "'/mnt/c/a/b c'");
        assert_eq!(t.quote(Path::new(r"\\servidor\x"), false), r"'\\servidor\x'");
        assert!(t.serves(Path::new(r"\\wsl.localhost\prueba\x")) && !t.serves(Path::new(r"\\wsl$\Otra")) && !t.serves(Path::new(r"C:\")));
    }

    /// Una sesión de verdad en la distribución predeterminada: a mano, que enciende WSL.
    #[test]
    #[ignore = "enciende WSL"]
    fn una_sesion_de_wsl() {
        // Lo que se teclea aquí no va al historial de quien la usa.
        unsafe {
            std::env::set_var("HISTFILE", "/dev/null");
            std::env::set_var("WSLENV", "HISTFILE");
        }
        let root = luna_platform::wsl_distros().into_iter().next().expect("una distribución");
        let start = Instant::now();
        let mut t = Terminal::new(&root.join(r"usr\share"), "cmd.exe").unwrap();
        assert!(t.starting() && t.serves(&root) && !t.serves(Path::new(r"C:\")));
        // Se pide otra carpeta antes de que arranque: va cuando espere órdenes, y una vez.
        t.follow(&root.join(r"usr\bin"));
        t.follow(&root.join(r"usr\lib"));
        let at = |t: &Terminal, dir: &str| {
            t.ask();
            t.text().lines().last().is_some_and(|l| l.ends_with(&format!("{dir}$")) || l.ends_with(&format!("{dir}#")))
        };
        assert!(wait(&t, |t| at(t, "/usr/lib")), "{}", t.text());
        println!("en {:?}, {:?}\n{}", start.elapsed(), t.shared.linux.get(), t.text());
        assert!(!t.text().contains("/usr/bin") && t.text().matches("cd -- /usr/lib").count() == 1, "{}", t.text());
        assert_eq!(t.distro(), root.file_name().and_then(|n| n.to_str()).or(t.distro()));

        t.send_input(b"echo $TERM_PROGRAM-$COLORTERM-$TERM\r".to_vec());
        assert!(wait(&t, |t| t.text().contains("luna-truecolor-xterm-256color")), "{}", t.text());
        t.follow(Path::new(r"C:\Windows"));
        assert!(wait(&t, |t| at(t, "Windows")), "{}", t.text());

        // Con un programa en marcha no se le escribe nada, ni entonces ni después.
        t.send_input(b"sleep 4\r".to_vec());
        assert!(wait(&t, |t| !luna_platform::wsl_waits(t.distro().unwrap(), t.shared.linux.get().unwrap().pid)));
        t.follow(&root);
        t.offer("nombre ");
        assert!(wait(&t, |t| at(t, "Windows") && t.text().matches("Windows$").count() == 2), "{}", t.text());
        assert!(!t.text().contains("nombre") && !t.text().contains("cd -- /\n"), "{}", t.text());
        // En espera, sí.
        t.offer(&format!("{} ", t.quote(Path::new(r"C:\a b"), false)));
        assert!(wait(&t, |t| t.text().ends_with("'/mnt/c/a b'")), "{}", t.text());

        // Al cerrarla no queda nada en Linux.
        let proc = root.join(format!(r"proc\{}", t.shared.linux.get().unwrap().pid));
        assert!(proc.exists());
        let start = Instant::now();
        drop(t);
        println!("cerrada en {:?}", start.elapsed());
        assert!(start.elapsed() < Duration::from_secs(3));
        let start = Instant::now();
        while proc.exists() && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        println!("y en Linux a los {:?}", start.elapsed());
        assert!(!proc.exists());

        // `exit` la termina; una distribución que no está lo dice.
        let mut t = Terminal::new(&root, "").unwrap();
        assert!(wait(&t, |t| at(t, "/")), "{}", t.text());
        t.send_input(b"exit\r".to_vec());
        assert!(wait(&t, |t| t.has_exited()) && !t.starting());
        let t = Terminal::new(Path::new(r"\\wsl.localhost\NoHayTal\x"), "").unwrap();
        assert!(wait(&t, |t| t.has_exited()) && t.starting());
        println!("{}", t.text());
        assert!(t.text().contains("WSL_E_DISTRO_NOT_FOUND"));
    }
}
