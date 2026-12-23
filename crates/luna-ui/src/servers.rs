//! Servidores SFTP y FTP dentro de Luna (L18): las conexiones abiertas, lo que preguntan y lo
//! que se hace con sus archivos. La «ruta» de lo que hay en ellos es su dirección
//! (`sftp://usuario@equipo/carpeta/archivo`); nunca se abre con el disco.

use crate::app::{Action, Dialog, LunaApp, Msg, Tone};
use crate::chores::Done;
use crate::widgets::{self, Part};
use crossbeam_channel::{RecvTimeoutError, Sender};
use egui::{Context, Id, Key, Rect, RichText};
use luna_core::bg::{Task, TransferFile, Waker};
use luna_core::i18n::{tr, trf};
use luna_core::names::unique_name_with;
use luna_core::ops::{Answer, ConflictQuestion, JobEvent, JobKind, JobSpec};
use luna_core::places::{is_inside, same_path};
use luna_core::remote::{self, Protocol, RemoteLocation, Server};
use luna_core::{mime, Entry, Location};
use luna_integrations::remote::transfer::{self, local_name, Problem, Store, Transfer, Why};
use luna_integrations::remote::ssh::NoShell;
use luna_integrations::remote::{Ask, ConnectError, Login, RemoteEntry, RemoteFs};
use luna_platform::discover::Announce;
#[cfg(not(test))]
use luna_platform::discover::Found;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Cómo se entra en un servidor. En las pruebas, otro.
pub type Connector = Arc<dyn Fn(&Server, Ask) -> Result<Box<dyn RemoteFs>, ConnectError> + Send + Sync>;
/// Se le pregunta al servidor si da un intérprete (lo segundo corta la espera).
pub type Checker = Arc<dyn Fn(&Server, Ask, &dyn Fn() -> bool) -> Result<(), NoShell> + Send + Sync>;

/// Tras este rato parada se comprueba que la conexión sigue antes de usarla.
const STALE: Duration = Duration::from_secs(30);
/// Cuántas paradas se guardan de cada servidor.
const SPARE: usize = 2;
/// Lo más que se baja solo para verlo.
const PREVIEW_MAX: u64 = 100 << 20;

fn real_checker() -> Checker {
    Arc::new(|server, ask, stop| {
        let askpass_program = std::env::current_exe().unwrap_or_default();
        luna_integrations::remote::ssh::check_shell(server, Login { ask, askpass_program, ssh_args: Vec::new() }, stop)
    })
}

fn real_connector() -> Connector {
    Arc::new(|server, ask| {
        let askpass_program = std::env::current_exe().unwrap_or_default();
        luna_integrations::remote::connect(server, Login { ask, askpass_program, ssh_args: Vec::new() })
    })
}

/// Algo que pregunta un servidor mientras se entra, y por dónde contestarle.
pub struct Question {
    pub server: Server,
    pub prompt: String,
    reply: Sender<Option<String>>,
}

#[derive(Default)]
struct State {
    idle: HashMap<Server, Vec<(Box<dyn RemoteFs>, Instant)>>,
    /// En los que se ha entrado y no se ha desconectado: salen en la barra lateral.
    open: Vec<Server>,
    /// Las contraseñas dadas, solo en memoria.
    secrets: HashMap<(Server, String), String>,
    /// Sube al desconectar: lo que vuelve de antes se suelta.
    generation: HashMap<Server, u64>,
    /// Una sola entrada a la vez por servidor, para preguntar una sola vez.
    gates: HashMap<Server, Arc<Mutex<()>>>,
    /// Los que ya han dicho que dan un intérprete, y por los que se está preguntando.
    shells: HashSet<Server>,
    checking: HashSet<Server>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Las conexiones, compartidas con los hilos que las usan.
#[derive(Clone)]
pub struct Sessions {
    state: Arc<Mutex<State>>,
    tx: Sender<Msg>,
    waker: Waker,
    pub connector: Connector,
    pub checker: Checker,
}

/// Una conexión cogida: al soltarla, si sigue en pie, queda para la siguiente.
pub struct Session {
    fs: Option<Box<dyn RemoteFs>>,
    server: Server,
    generation: u64,
    fresh: bool,
    state: Arc<Mutex<State>>,
}

impl Session {
    pub fn fs(&mut self) -> &mut (dyn RemoteFs + 'static) {
        &mut **self.fs.as_mut().expect("la conexión está hasta que se suelta")
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let Some(fs) = self.fs.take().filter(|fs| fs.alive()) else { return };
        let mut state = lock(&self.state);
        if state.generation.get(&self.server).copied().unwrap_or(0) == self.generation {
            let spare = state.idle.entry(self.server.clone()).or_default();
            if spare.len() < SPARE {
                spare.push((fs, Instant::now()));
            }
        }
    }
}

impl Sessions {
    pub fn new(tx: Sender<Msg>, waker: Waker) -> Sessions {
        Sessions { state: Default::default(), tx, waker, connector: real_connector(), checker: real_checker() }
    }

    fn send(&self, message: ServerMsg) {
        let _ = self.tx.send(Msg::Server(message));
        (self.waker)();
    }

    /// Contesta con lo que ya se sabe o preguntando en la ventana.
    fn asker(&self, server: &Server) -> Ask {
        let (me, server) = (self.clone(), server.clone());
        // Si vuelve a preguntar lo mismo, lo guardado no valía. Un «sí» a una huella también se
        // recuerda: la huella va en la pregunta.
        let mut used = HashSet::new();
        Box::new(move |prompt| {
            let key = (server.clone(), prompt.to_owned());
            if used.insert(prompt.to_owned()) {
                if let Some(known) = lock(&me.state).secrets.get(&key) {
                    return Some(known.clone());
                }
            }
            let (reply, answer) = crossbeam_channel::bounded(1);
            me.send(ServerMsg::Ask(Question { server: server.clone(), prompt: prompt.to_owned(), reply }));
            let answer: Option<String> = answer.recv().ok().flatten();
            if let Some(a) = &answer {
                lock(&me.state).secrets.insert(key, a.clone());
            }
            answer
        })
    }

    fn session(&self, fs: Box<dyn RemoteFs>, server: &Server, generation: u64, fresh: bool) -> Session {
        Session { fs: Some(fs), server: server.clone(), generation, fresh, state: self.state.clone() }
    }

    /// Una conexión parada o, si no hay, una nueva (que puede preguntar).
    pub fn get(&self, server: &Server) -> Result<Session, ConnectError> {
        loop {
            let (idle, generation) = {
                let mut state = lock(&self.state);
                let generation = state.generation.get(server).copied().unwrap_or(0);
                (state.idle.get_mut(server).and_then(Vec::pop), generation)
            };
            let Some((mut fs, since)) = idle else { break };
            // Puede haberse cortado sin avisar.
            if since.elapsed() > STALE {
                let _ = fs.stat(".");
            }
            if fs.alive() {
                return Ok(self.session(fs, server, generation, false));
            }
        }
        let gate = lock(&self.state).gates.entry(server.clone()).or_default().clone();
        let _one = lock(&gate);
        let generation = lock(&self.state).generation.get(server).copied().unwrap_or(0);
        match (self.connector)(server, self.asker(server)) {
            Ok(fs) => {
                let mut state = lock(&self.state);
                if !state.open.contains(server) {
                    state.open.push(server.clone());
                }
                drop(state);
                (self.waker)();
                Ok(self.session(fs, server, generation, true))
            }
            Err(e) => {
                if e == ConnectError::Auth {
                    lock(&self.state).secrets.retain(|(s, _), _| s != server);
                }
                Err(e)
            }
        }
    }

    /// Hace algo con una conexión; si una parada resulta estar cortada, con otra.
    pub fn run<T>(&self, server: &Server, work: impl Fn(&mut dyn RemoteFs) -> io::Result<T>) -> Result<T, String> {
        loop {
            let mut session = self.get(server).map_err(|e| phrase(server, &e))?;
            match work(session.fs()) {
                Ok(v) => return Ok(v),
                // Lo dejado a medias a propósito no se repite.
                Err(e) if e.kind() != io::ErrorKind::Interrupted && !session.fresh && !session.fs().alive() => {}
                Err(e) => return Err(io_phrase(&e)),
            }
        }
    }

    /// Lo que hay en una carpeta; sin ruta, la de entrada. Devuelve también cuál ha sido.
    pub fn list(&self, at: &RemoteLocation) -> Result<(RemoteLocation, Vec<Entry>), String> {
        let (at, found) = self.run(&at.server, |fs| {
            let path = if at.path.is_empty() { fs.home()? } else { at.path.clone() };
            let at = RemoteLocation::new(at.server.clone(), &path);
            let found = fs.list(&at.path)?;
            Ok((at, found))
        })?;
        let entries = found.into_iter().map(|e| entry(&at, e)).collect();
        Ok((at, entries))
    }

    /// ¿Ya se sabe que ese servidor da un intérprete?
    pub fn has_shell(&self, server: &Server) -> bool {
        lock(&self.state).shells.contains(server)
    }

    /// Los servidores en los que se ha entrado.
    pub fn open(&self) -> Vec<Server> {
        lock(&self.state).open.clone()
    }

    /// Cierra lo parado, olvida la contraseña y lo quita de la barra.
    pub fn disconnect(&self, server: &Server) {
        let idle = {
            let mut state = lock(&self.state);
            *state.generation.entry(server.clone()).or_default() += 1;
            state.open.retain(|x| x != server);
            state.secrets.retain(|(x, _), _| x != server);
            state.shells.remove(server);
            state.idle.remove(server)
        };
        // Cerrar `ssh`, ya sin el candado.
        drop(idle);
    }
}

/// Un servidor SFTP que se anuncia en la red local (L19).
pub struct Neighbour {
    pub name: String,
    pub server: Server,
    /// El equipo que dice ser: con él se sabe si es este.
    host: String,
}

/// Los que se ven ahora.
#[derive(Default)]
pub struct Nearby {
    pub list: Vec<Neighbour>,
}

impl Nearby {
    /// Apunta lo que ha cambiado en la red. `own` es el nombre de este equipo, que no es un
    /// sitio al que ir.
    pub fn news(&mut self, news: Announce, own: &str) {
        match news {
            Announce::Down(name) => self.list.retain(|n| n.name != name),
            Announce::Up(found) => {
                let host = found.host.trim_end_matches('.').to_lowercase();
                if found.port == 0 || host.eq_ignore_ascii_case(&format!("{own}.local")) {
                    return;
                }
                let user = found.txt.iter().find(|(k, _)| k == "user").map_or("", |(_, v)| v.as_str());
                let at = found.address.as_deref().unwrap_or(&host);
                // El usuario y el equipo vienen de la red: si no son válidos, fuera.
                let server = Server::new(Protocol::Sftp, user, at, Some(found.port)).or_else(|| Server::new(Protocol::Sftp, "", at, Some(found.port)));
                let Some(server) = server else { return };
                let new = Neighbour { name: found.name, server, host };
                match self.list.iter_mut().find(|n| n.name == new.name) {
                    // Con varias redes llega una dirección por cada una: vale la primera.
                    Some(old) if old.host == new.host && old.server.user == new.server.user && old.server.port == new.server.port => {}
                    Some(old) => *old = new,
                    None => {
                        self.list.push(new);
                        self.list.sort_by_key(|n| n.name.to_lowercase());
                    }
                }
            }
        }
    }
}

/// Escucha los SFTP que se anuncian y avisa de lo que cambia.
#[cfg(not(test))]
pub fn listen(tx: Sender<Msg>, waker: Waker) -> Option<luna_platform::discover::Browser> {
    // Los anuncios se repiten: solo se despierta a la ventana si hay algo nuevo.
    let seen: Mutex<HashMap<String, Found>> = Default::default();
    luna_platform::discover::browse("_sftp-ssh._tcp", move |news| {
        let fresh = match &news {
            Announce::Up(found) => lock(&seen).insert(found.name.clone(), found.clone()).as_ref() != Some(found),
            Announce::Down(name) => lock(&seen).remove(name).is_some(),
        };
        if fresh {
            let _ = tx.send(Msg::Nearby(news));
            waker();
        }
    })
}

/// Lo que se ve de algo de un servidor.
pub fn entry(dir: &RemoteLocation, found: RemoteEntry) -> Entry {
    let at = dir.join(&found.name);
    let mut e = Entry::broken(OsString::from(&found.name), at.to_path());
    e.broken = found.broken;
    e.is_dir = found.is_dir;
    e.is_link = found.is_link;
    e.hidden = found.name.starts_with('.');
    e.mtime = found.mtime;
    e.size = if found.is_dir { -1 } else { found.size as i64 };
    e.mime = if found.is_dir {
        mime::DIRECTORY
    } else if found.broken {
        mime::SYMLINK
    } else {
        mime::by_size(mime::from_name(&e.display), found.size)
    };
    e
}

/// Por qué no se ha podido entrar.
pub fn phrase(server: &Server, e: &ConnectError) -> String {
    let host = server.host.as_str();
    match e {
        ConnectError::Auth => tr("El servidor no ha aceptado la clave ni la contraseña."),
        ConnectError::UnknownHost => trf("No se encuentra el equipo «%1».", &[host]),
        ConnectError::Refused => trf("«%1» no acepta conexiones en el puerto %2.", &[host, &server.port.to_string()]),
        ConnectError::Timeout => trf("«%1» no responde.", &[host]),
        ConnectError::HostChanged => tr("La clave del servidor no es la que había. Puede que se haya reinstalado, o que alguien se esté haciendo pasar por él. Si sabes que ha cambiado, borra su línea de known_hosts."),
        ConnectError::HostRejected => tr("No se ha aceptado la clave del servidor."),
        ConnectError::NoSftp => tr("El servidor no tiene SFTP activado."),
        ConnectError::NoTls => tr("El servidor no admite FTPS: no quiere cifrar la conexión."),
        ConnectError::NoSsh => tr(if cfg!(windows) { "No se encuentra ssh.exe. Actívalo en Windows, en «Características opcionales» > «Cliente OpenSSH»." } else { "No se encuentra el programa ssh. Instala el cliente de OpenSSH." }),
        ConnectError::Cancelled => tr("Cancelado."),
        ConnectError::Other(m) => m.clone(),
    }
}

fn io_phrase(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::PermissionDenied => tr("El servidor no lo permite."),
        io::ErrorKind::NotFound => tr("Ya no existe."),
        io::ErrorKind::Interrupted => tr("Cancelado."),
        io::ErrorKind::AlreadyExists => tr("Ya existe algo con ese nombre."),
        io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe => tr("Se ha perdido la conexión con el servidor."),
        _ => e.to_string(),
    }
}

fn problem_phrase(p: &Problem) -> String {
    let why = match &p.what {
        Why::Io(e) => io_phrase(e),
        Why::FolderLink => tr("Es un enlace a una carpeta: no se copia."),
        Why::Kind => tr("No se puede sustituir una carpeta por un archivo, ni al revés."),
        Why::Size => tr("No ha llegado entero."),
    };
    format!("{}: {why}", p.path)
}

/// Una carpeta de un servidor pedida como carpeta corriente (por un menú o una miga).
pub fn located(loc: Location) -> Location {
    match loc {
        Location::Dir(p) => RemoteLocation::from_path(&p).map_or(Location::Dir(p), Location::Remote),
        l => l,
    }
}

/// ¿Alguno de los lados del trabajo está en un servidor?
pub fn touches_server(spec: &JobSpec) -> bool {
    let to = matches!(&spec.kind, JobKind::Copy(d) | JobKind::Move(d) | JobKind::Link(d) if remote::is_remote_path(d));
    to || spec.sources.iter().any(|s| remote::is_remote_path(s))
}


/// La carpeta en la que está algo, sea del disco o de un servidor.
fn parent_of(path: &Path) -> Option<PathBuf> {
    match RemoteLocation::from_path(path) {
        Some(at) => at.parent().map(|p| p.to_path()),
        None => path.parent().map(Path::to_path_buf),
    }
}

/// El último nombre, como está en el servidor o en el disco.
pub fn name_of(path: &Path) -> String {
    match RemoteLocation::from_path(path) {
        Some(at) => at.name().to_owned(),
        None => path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

#[derive(Clone, Debug, Default)]
pub struct Changes {
    /// Carpetas en las que ha cambiado algo.
    pub dirs: Vec<PathBuf>,
    /// Lo que ya no está: quien estuviera dentro, sube.
    pub gone: Vec<PathBuf>,
    pub select: Vec<PathBuf>,
    /// Recién creado: se le pone nombre.
    pub rename: Option<PathBuf>,
    /// El aviso de la barra va en verde.
    pub good: bool,
}

#[derive(Clone, Debug)]
pub enum ServerCommand {
    Connect { at: RemoteLocation, new_tab: bool },
    Disconnect(Server),
    /// Borrar del todo, ya preguntado.
    Delete(Vec<PathBuf>),
    Changed(Changes),
    /// Ya está bajada una copia: abrirla o verla.
    Fetched { files: Vec<PathBuf>, preview: bool },
    /// El servidor da un intérprete: abrir ahí el terminal, el de Luna o uno aparte.
    Terminal { at: RemoteLocation, outside: bool },
}

/// Lo que llega de los hilos de los servidores.
pub enum ServerMsg {
    Ask(Question),
    /// La carpeta de entrada ya tiene ruta.
    Resolved { pane: u64, gen: u64, at: RemoteLocation },
    /// Se ha entrado (o no) tras pedirlo: adónde ir y qué seleccionar.
    Open { origin: (u64, Location), new_tab: bool, result: Result<(RemoteLocation, Option<PathBuf>), String> },
}

/// Pregunta por lo que ya está, por la misma ventana que los trabajos del disco.
struct Conflicts {
    job: u64,
    asks: Sender<JobEvent>,
    waker: Waker,
    task: Task,
    all: Option<Answer>,
}

impl Conflicts {
    fn ask(&mut self, name: &str, new: &RemoteEntry, old: &RemoteEntry) -> Answer {
        if let Some(a) = self.all {
            return a;
        }
        let (reply, answer) = crossbeam_channel::unbounded();
        let size = |e: &RemoteEntry| if e.is_dir { -1 } else { e.size as i64 };
        let question = ConflictQuestion {
            job: self.job,
            name: name.to_owned(),
            new_size: size(new),
            new_mtime: new.mtime,
            new_is_dir: new.is_dir,
            old_size: size(old),
            old_mtime: old.mtime,
            old_is_dir: old.is_dir,
            reply,
        };
        if self.asks.send(JobEvent::Conflict(question)).is_err() {
            return Answer::Cancel;
        }
        (self.waker)();
        let a = loop {
            match answer.recv_timeout(Duration::from_millis(200)) {
                Ok((a, all)) => {
                    if all {
                        self.all = Some(a);
                    }
                    break a;
                }
                Err(RecvTimeoutError::Timeout) if !self.task.is_cancelled() => {}
                Err(_) => break Answer::Cancel,
            }
        };
        if a == Answer::Cancel {
            self.task.cancel.cancel();
        }
        a
    }
}

struct Copied {
    made: Vec<PathBuf>,
    problems: Vec<String>,
}

/// Lleva `sources` (del disco o de un servidor) a `dest`.
fn copy(sessions: &Sessions, task: &Task, asks: &mut Conflicts, sources: &[PathBuf], dest: &Path, cut: bool) -> Result<Copied, String> {
    let mut out = Copied { made: Vec::new(), problems: Vec::new() };
    let target = RemoteLocation::from_path(dest);
    let dest_path = target.as_ref().map_or_else(|| dest.to_string_lossy().into_owned(), |t| t.path.clone());
    let place = |path: &str| target.as_ref().map_or_else(|| PathBuf::from(path), |t| RemoteLocation::new(t.server.clone(), path).to_path());
    // Por lado de salida, y aparte lo que ya está en el destino (una copia al lado).
    let mut groups: Vec<((Option<Server>, bool), Vec<String>)> = Vec::new();
    for source in sources {
        let same = parent_of(source).is_some_and(|p| same_path(&p, dest));
        if same && cut {
            continue;
        }
        let (server, path) = match RemoteLocation::from_path(source) {
            Some(at) => (Some(at.server), at.path),
            None => (None, source.to_string_lossy().into_owned()),
        };
        match groups.iter_mut().find(|(k, _)| *k == (server.clone(), same)) {
            Some((_, paths)) => paths.push(path),
            None => groups.push(((server, same), vec![path])),
        }
    }
    for ((server, beside), mut paths) in groups {
        let open = |s: &Server| sessions.get(s).map_err(|e| phrase(s, &e));
        let mut from = server.as_ref().map(open).transpose()?;
        // Mover dentro del mismo servidor es cambiar de sitio, si no hay nada en medio.
        if cut && server.is_some() && server == target.as_ref().map(|t| t.server.clone()) {
            if let Some(session) = &mut from {
                paths.retain(|path| {
                    let name = path.rsplit('/').next().unwrap_or("");
                    let to = format!("{}/{name}", dest_path.trim_end_matches('/'));
                    let moved = matches!(session.fs().lstat(&to), Ok(None)) && session.fs().rename(path, &to).is_ok();
                    if moved {
                        out.made.push(place(&to));
                    }
                    !moved
                });
            }
        }
        if paths.is_empty() {
            continue;
        }
        let mut to = target.as_ref().map(|t| open(&t.server)).transpose()?;
        let mut ask = |name: &str, new: &RemoteEntry, old: &RemoteEntry| if beside { Answer::KeepBoth } else { asks.ask(name, new, old) };
        let mut work = Transfer {
            from: from.as_mut().map_or(Store::Local, |s| Store::Remote(s.fs())),
            to: to.as_mut().map_or(Store::Local, |s| Store::Remote(s.fs())),
            cut,
            task,
            ask: &mut ask,
            temp: std::env::temp_dir().join("luna-remoto"),
            problems: Vec::new(),
            made: Vec::new(),
        };
        work.run_with_paths(&paths, &dest_path, &mut |source, destination| {
            let source = server.as_ref().map_or_else(|| PathBuf::from(source), |s| RemoteLocation::new(s.clone(), source).to_path());
            task.set_transfer(TransferFile { source, destination: place(destination), moving: cut });
        });
        out.made.extend(work.made.iter().map(|p| place(p)));
        out.problems.extend(work.problems.iter().map(problem_phrase));
    }
    Ok(out)
}

impl LunaApp {
    pub fn server_command(&mut self, ctx: &Context, command: ServerCommand) {
        match command {
            ServerCommand::Connect { at, new_tab } => self.connect_server(at, new_tab),
            ServerCommand::Disconnect(server) => self.disconnect_server(&server),
            ServerCommand::Delete(paths) => self.delete_remote(paths),
            ServerCommand::Changed(changes) => self.remote_changed(changes),
            ServerCommand::Terminal { at, outside } => self.ssh_checked(at, outside),
            ServerCommand::Fetched { files, preview } => {
                if preview {
                    if let Some(path) = files.into_iter().next() {
                        self.preview_found(ctx, path);
                    }
                    return;
                }
                let mut errors = Vec::new();
                for path in &files {
                    if let Err(e) = self.launch(path) {
                        errors.push(format!("{}: {e}", name_of(path)));
                    }
                }
                if !errors.is_empty() {
                    self.errors(tr("No se pudo abrir"), errors);
                }
            }
        }
    }

    pub fn server_msg(&mut self, message: ServerMsg) {
        match message {
            ServerMsg::Ask(question) => self.open_dialog(Dialog::Secret(Box::new(SecretWin { question: Some(question), text: String::new(), focus: true }))),
            ServerMsg::Resolved { pane, gen, at } => {
                if let Some(p) = self.find_pane(pane).filter(|p| p.gen == gen) {
                    p.loc = Location::Remote(at);
                }
            }
            ServerMsg::Open { origin, new_tab, result } => match result {
                Ok((at, file)) => {
                    let before = self.cur_tab;
                    let current = self.pane().id == origin.0 && self.pane().loc == origin.1;
                    let here = Location::Remote(at);
                    // Como con SMB: si mientras conectaba se ha ido a otro sitio, se abre detrás.
                    let (tab, pane) = if new_tab || !current {
                        self.add_tab(here);
                        let added = self.cur_tab;
                        self.cur_tab = before;
                        (added, 0)
                    } else {
                        let pane = self.tab().active;
                        self.navigate(before, pane, here);
                        (before, pane)
                    };
                    if let Some(file) = file {
                        let p = &mut self.tabs[tab].panes[pane];
                        p.pending_select = vec![file];
                        p.dirty = true;
                    }
                    self.touch_settings();
                    self.set_status(tr("Conectado."));
                }
                Err(why) if why == tr("Cancelado.") => self.set_status(why),
                Err(why) => {
                    self.set_status(String::new());
                    self.errors(tr("No se pudo conectar al servidor"), vec![why]);
                }
            },
        }
    }

    /// Un trabajo de archivos con un servidor de por medio: lo que allí se pueda hacer.
    pub fn server_job(&mut self, spec: JobSpec) {
        match spec.kind {
            JobKind::Copy(dest) => self.transfer_remote(spec.sources, dest, false),
            JobKind::Move(dest) => self.transfer_remote(spec.sources, dest, true),
            // Nada se borra de un servidor sin preguntar, venga de donde venga.
            JobKind::Trash | JobKind::Delete => self.ask_delete_remote(spec.sources),
            JobKind::Link(_) => self.set_status(tr("En un servidor no se pueden crear enlaces.")),
            _ => self.set_status(tr("Eso no se puede hacer con lo de un servidor.")),
        }
    }

    pub fn connect_server(&mut self, at: RemoteLocation, new_tab: bool) {
        self.set_status(trf("Conectando con %1…", &[&at.server.authority()]));
        let origin = (self.pane().id, self.pane().loc.clone());
        let (sessions, config) = (self.servers.clone(), self.cfg_dir.clone());
        std::thread::spawn(move || {
            let result = sessions
                .run(&at.server, |fs| {
                    let path = if at.path.is_empty() { fs.home()? } else { at.path.clone() };
                    let here = RemoteLocation::new(at.server.clone(), &path);
                    let found = fs.stat(&here.path)?.ok_or(io::ErrorKind::NotFound)?;
                    Ok(match here.parent() {
                        Some(dir) if !found.is_dir => (dir, Some(here.to_path())),
                        _ => (here, None),
                    })
                })
                .inspect(|_| {
                    let _ = remote::remember_server(&config, &at);
                });
            sessions.send(ServerMsg::Open { origin, new_tab, result });
        });
    }

    /// Pregunta primero si el servidor da un intérprete (solo la primera vez).
    pub(crate) fn check_shell(&mut self, at: RemoteLocation, outside: bool) {
        let sessions = self.servers.clone();
        if !lock(&sessions.state).checking.insert(at.server.clone()) {
            return;
        }
        self.chore(tr("Abriendo el terminal…"), move |task| {
            let server = &at.server;
            let result = (sessions.checker)(server, sessions.asker(server), &|| task.is_cancelled());
            let mut state = lock(&sessions.state);
            state.checking.remove(server);
            match result {
                Ok(()) => {
                    state.shells.insert(server.clone());
                    Done { after: Some(Action::Server(ServerCommand::Terminal { at, outside })), ..Default::default() }
                }
                Err(NoShell::Connect(ConnectError::Cancelled)) => Done { status: tr("Cancelado."), ..Default::default() },
                Err(why) => {
                    let why = match why {
                        NoShell::SftpOnly => trf("«%1» solo permite transferir archivos (SFTP): no hay terminal.", &[&server.host]),
                        NoShell::Said(line) => trf("«%1» no da un terminal: %2", &[&server.host, &line]),
                        NoShell::Connect(e) => phrase(server, &e),
                    };
                    Done { notice: Some((tr("No se pudo abrir el terminal"), vec![why])), ..Default::default() }
                }
            }
        });
    }

    fn disconnect_server(&mut self, server: &Server) {
        let there: Vec<(usize, usize)> = self
            .tabs
            .iter()
            .enumerate()
            .flat_map(|(t, tab)| tab.panes.iter().enumerate().filter(|(_, p)| matches!(&p.loc, Location::Remote(r) if r.server == *server)).map(move |(i, _)| (t, i)))
            .collect();
        for (t, i) in there {
            self.navigate(t, i, Location::Dir(self.kf.home.clone()));
        }
        self.servers.disconnect(server);
        self.set_status(tr("Desconectado."));
    }

    /// Copiar o mover cuando algún lado es un servidor.
    pub fn transfer_remote(&mut self, sources: Vec<PathBuf>, dest: PathBuf, cut: bool) {
        if let Some(inside) = sources.iter().find(|s| is_inside(&dest, s)) {
            let name = name_of(inside);
            return self.errors(tr("No se pudo copiar"), vec![trf("«%1» no puede ir dentro de sí misma.", &[&name])]);
        }
        // Mover algo adonde ya está no es nada.
        let sources: Vec<PathBuf> = sources.into_iter().filter(|s| !cut || !parent_of(s).is_some_and(|p| same_path(&p, &dest))).collect();
        let Some(first) = sources.first() else { return };
        let count = sources.len();
        let one = name_of(first);
        let up = remote::is_remote_path(&dest);
        let down = !up && sources.iter().any(|s| remote::is_remote_path(s));
        let title = match (up, down, cut) {
            (_, _, true) => tr("Moviendo…"),
            (true, _, _) if !remote::is_remote_path(first) => tr("Subiendo…"),
            (_, true, _) => tr("Bajando…"),
            _ => tr("Copiando…"),
        };
        let to = crate::app::display_name(&Location::parse(&dest.to_string_lossy()).unwrap_or(Location::Computer), &self.kf);
        static JOB: AtomicU64 = AtomicU64::new(1 << 40);
        let mut conflicts = Conflicts {
            job: JOB.fetch_add(1, Ordering::SeqCst),
            asks: self.job_tx.clone(),
            waker: self.waker.clone(),
            task: Task::default(),
            all: None,
        };
        let sessions = self.servers.clone();
        self.chore(title, move |task| {
            task.set_transfer(TransferFile { source: sources[0].clone(), destination: dest.clone(), moving: cut });
            conflicts.task = task.child();
            let result = copy(&sessions, task, &mut conflicts, &sources, &dest, cut);
            let mut dirs = vec![dest.clone()];
            if cut {
                dirs.extend(sources.iter().filter_map(|s| parent_of(s)));
            }
            let (made, problems, failed) = match result {
                Ok(c) => (c.made, c.problems, None),
                Err(why) => (Vec::new(), Vec::new(), Some(why)),
            };
            let good = cut && !made.is_empty() && problems.is_empty() && failed.is_none() && !task.is_cancelled();
            let status = if task.is_cancelled() {
                tr("Cancelado.")
            } else if failed.is_some() || made.is_empty() {
                String::new()
            } else if count > 1 {
                if cut { trf("%1 elementos movidos a «%2»", &[&made.len().to_string(), &to]) } else { trf("%1 elementos copiados a «%2»", &[&made.len().to_string(), &to]) }
            } else if cut {
                trf("«%1» movido a «%2»", &[&one, &to])
            } else {
                trf("«%1» copiado a «%2»", &[&one, &to])
            };
            let gone = if cut { sources.clone() } else { Vec::new() };
            let gone = gone.into_iter().filter(|_| problems.is_empty() && !task.is_cancelled()).collect();
            let notice = match failed {
                Some(why) => Some((tr("No se pudo copiar"), vec![why])),
                None => (!problems.is_empty()).then(|| (tr("No se pudo copiar"), problems)),
            };
            let created = if up { Vec::new() } else { made.clone() };
            let changes = Changes { dirs, gone, select: made, rename: None, good };
            Done { status, created, notice, after: Some(Action::Server(ServerCommand::Changed(changes))) }
        });
    }

    /// Siempre pregunta: en un servidor no hay papelera.
    pub fn ask_delete_remote(&mut self, paths: Vec<PathBuf>) {
        let Some(first) = paths.first() else { return };
        let what = if paths.len() == 1 { format!("«{}»", name_of(first)) } else { trf("%1 elementos", &[&paths.len().to_string()]) };
        let text = trf("¿Eliminar %1 del servidor? Allí no hay papelera: no se puede deshacer.", &[&what]);
        self.confirm(tr("Eliminar definitivamente"), text, tr("Eliminar"), Action::Server(ServerCommand::Delete(paths)));
    }

    fn delete_remote(&mut self, paths: Vec<PathBuf>) {
        let sessions = self.servers.clone();
        self.chore(tr("Eliminando…"), move |task| {
            let (mut gone, mut dirs, mut problems) = (Vec::new(), Vec::new(), Vec::new());
            task.set_total(paths.len() as u64);
            for path in paths {
                if task.is_cancelled() {
                    break;
                }
                let Some(at) = RemoteLocation::from_path(&path) else { continue };
                let inner = task.child();
                dirs.extend(at.parent().map(|p| p.to_path()));
                match sessions.run(&at.server, |fs| transfer::remove_tree(fs, &at.path, &inner)) {
                    Ok(()) => gone.push(path),
                    Err(why) => problems.push(format!("{}: {why}", at.path)),
                }
                task.add(1);
            }
            let status = match gone.len() {
                _ if task.is_cancelled() => tr("Cancelado."),
                0 => String::new(),
                1 => trf("«%1» eliminado", &[&name_of(&gone[0])]),
                n => trf("%1 elementos eliminados", &[&n.to_string()]),
            };
            let notice = (!problems.is_empty()).then(|| (tr("No se pudo eliminar"), problems));
            let changes = Changes { dirs, gone, ..Default::default() };
            Done { status, notice, after: Some(Action::Server(ServerCommand::Changed(changes))), ..Default::default() }
        });
    }

    pub fn rename_remote(&mut self, path: PathBuf, name: &str) {
        let Some(at) = RemoteLocation::from_path(&path) else { return };
        let name = name.to_owned();
        if name.is_empty() || name == at.name() {
            return;
        }
        if name.contains(['/', '\0', '\n', '\r']) || name == "." || name == ".." {
            return self.errors(tr("No se pudo renombrar"), vec![tr("Ese nombre no vale en el servidor.")]);
        }
        let Some(dir) = at.parent() else { return };
        let new = dir.join(&name);
        let sessions = self.servers.clone();
        self.chore(tr("Renombrando…"), move |_| {
            let result = sessions.run(&at.server, |fs| {
                if fs.lstat(&new.path)?.is_some() {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                fs.rename(&at.path, &new.path)
            });
            match result {
                Ok(()) => {
                    let changes = Changes { dirs: vec![dir.to_path()], select: vec![new.to_path()], ..Default::default() };
                    Done { after: Some(Action::Server(ServerCommand::Changed(changes))), ..Default::default() }
                }
                Err(why) => Done { notice: Some((tr("No se pudo renombrar"), vec![why])), ..Default::default() },
            }
        });
    }

    pub fn create_remote(&mut self, dir: RemoteLocation, folder: bool) {
        let base = if folder { tr("Nueva carpeta") } else { tr("Archivo nuevo.txt") };
        let sessions = self.servers.clone();
        self.chore(tr("Creando…"), move |_| {
            let result = sessions.run(&dir.server, |fs| {
                let taken = fs.list(&dir.path)?;
                let new = dir.join(&unique_name_with(&base, |n| taken.iter().any(|e| e.name == n)));
                if folder {
                    fs.mkdir(&new.path)?;
                } else {
                    fs.create(&new.path)?;
                }
                Ok(new)
            });
            match result {
                Ok(new) => {
                    let changes = Changes { dirs: vec![dir.to_path()], rename: Some(new.to_path()), ..Default::default() };
                    Done { after: Some(Action::Server(ServerCommand::Changed(changes))), ..Default::default() }
                }
                Err(why) => Done { notice: Some((tr("No se pudo crear"), vec![why])), ..Default::default() },
            }
        });
    }

    /// Baja una copia a una carpeta temporal para abrirla o verla. Los cambios no vuelven solos.
    pub fn open_remote(&mut self, files: Vec<PathBuf>, preview: bool) {
        let Some(first) = files.first() else { return };
        static COPY: AtomicU64 = AtomicU64::new(0);
        let title = trf("Bajando «%1»…", &[&name_of(first)]);
        let sessions = self.servers.clone();
        self.chore(title, move |task| {
            let (mut got, mut problems) = (Vec::new(), Vec::new());
            for path in files {
                if task.is_cancelled() {
                    break;
                }
                let Some(at) = RemoteLocation::from_path(&path) else { continue };
                // Cada copia en su carpeta: no se pisa la que se esté editando.
                let folder = std::env::temp_dir().join("luna-remoto").join(format!("{}-{}", std::process::id(), COPY.fetch_add(1, Ordering::SeqCst)));
                let to = folder.join(local_name(at.name()));
                let result = sessions.run(&at.server, |fs| {
                    let info = fs.stat(&at.path)?.ok_or(io::ErrorKind::NotFound)?;
                    if preview && info.size > PREVIEW_MAX {
                        return Ok(false);
                    }
                    std::fs::create_dir_all(&folder)?;
                    task.set_transfer(TransferFile { source: path.clone(), destination: to.clone(), moving: false });
                    task.set_total(info.size);
                    transfer::fetch(fs, &at.path, &to, info.mtime, &mut |n| {
                        task.add(n);
                        !task.is_cancelled()
                    })?;
                    Ok(true)
                });
                match result {
                    Ok(true) => got.push(to),
                    Ok(false) => problems.push(trf("«%1» es demasiado grande para la vista previa.", &[at.name()])),
                    Err(why) => problems.push(format!("{}: {why}", at.name())),
                }
            }
            let notice = (!problems.is_empty() && !task.is_cancelled()).then(|| (tr("No se pudo abrir"), problems));
            let status = if task.is_cancelled() {
                tr("Cancelado.")
            } else if got.is_empty() || preview {
                String::new()
            } else {
                tr("Abierta una copia: los cambios no se suben solos.")
            };
            let after = (!got.is_empty()).then(|| Action::Server(ServerCommand::Fetched { files: got, preview }));
            Done { status, notice, after, ..Default::default() }
        });
    }

    /// Lo que ha cambiado en un servidor: se releen los paneles que lo enseñan.
    fn remote_changed(&mut self, changes: Changes) {
        for t in 0..self.tabs.len() {
            for i in 0..self.tabs[t].panes.len() {
                let Location::Remote(at) = &self.tabs[t].panes[i].loc else { continue };
                let here = at.to_path();
                if let Some(gone) = changes.gone.iter().find(|g| is_inside(&here, g)) {
                    if let Some(up) = parent_of(gone).and_then(|p| RemoteLocation::from_path(&p)) {
                        self.navigate(t, i, Location::Remote(up));
                    }
                } else if changes.dirs.iter().any(|d| is_inside(d, &here)) {
                    self.refresh_pane(t, i);
                }
            }
        }
        let p = self.pane_mut();
        let here = match &p.loc {
            Location::Remote(at) => Some(at.to_path()),
            Location::Dir(d) => Some(d.clone()),
            _ => None,
        };
        let inside = |x: &Path| here.as_ref().is_some_and(|h| parent_of(x).is_some_and(|pp| same_path(&pp, h)));
        if !changes.select.is_empty() && changes.select.iter().all(|x| inside(x)) {
            p.pending_select = changes.select;
            p.dirty = true;
        }
        if let Some(new) = changes.rename.filter(|x| inside(x)) {
            p.pending_rename = Some(new);
        }
        if changes.good {
            self.status_tone = Tone::Good;
        }
    }

    /// Dentro de la ventana seguimos el cursor y usamos nuestras zonas de destino.
    pub fn file_dragging(&mut self, ctx: &Context, acts: &mut Vec<Action>) {
        let Some(paths) = &self.file_drag else { return };
        let (at, down, esc) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_down(), i.key_pressed(Key::Escape)));
        if esc {
            self.file_drag = None;
            return;
        }
        if !down {
            if let (Some(paths), Some(at)) = (self.file_drag.take(), at) {
                self.drop_at(ctx, acts, paths, at, false);
            }
            return;
        }
        let folder = self.dragged_folder(&paths[0]);
        let folder_color = crate::theme::mix(self.pal.folder, self.pal.fg, 0.42);
        #[cfg(all(target_os = "linux", not(test)))]
        if at.is_some_and(|at| !ctx.viewport_rect().contains(at)) && paths.iter().all(|p| !luna_core::remote::is_remote_path(p)) {
            let ink = if folder { folder_color } else { self.pal.fg };
            if self.wayland_drag.as_mut().is_some_and(|drag| drag.start(paths, folder, [ink.r(), ink.g(), ink.b()])) {
                self.file_drag = None;
                self.wayland_release = true;
                ctx.request_repaint();
                return;
            }
        }
        let Some(at) = at else { return };
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        let lk = self.look();
        let icon = Rect::from_min_size(at + egui::vec2(12.0, 9.0), egui::Vec2::splat(38.0 * lk.k()));
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("arrastre-archivo")));
        let bookmark = folder && (self.bookmark_section.is_some_and(|r| r.contains(at)) || self.bookmark_zones.iter().any(|r| r.contains(at)));
        if bookmark {
            let zone = self.bookmark_section.filter(|r| r.contains(at))
                .or_else(|| self.bookmark_zones.iter().copied().find(|r| r.contains(at)));
            if let Some(zone) = zone {
                painter.rect_stroke(zone.shrink(1.0), lk.radius, egui::Stroke::new(1.0, lk.accent), egui::StrokeKind::Inside);
            }
        }
        if folder {
            crate::fileicons::folder(&painter, icon, folder_color, lk.surface);
        } else {
            crate::lineicons::draw(&painter, icon.center(), icon.width() * 0.8, crate::lineicons::Icon::File, lk.fg);
        }
        if paths.len() > 1 {
            painter.circle_filled(icon.right_bottom(), 9.0 * lk.k(), lk.accent);
            painter.text(icon.right_bottom(), egui::Align2::CENTER_CENTER, paths.len(), lk.bold(0.8), lk.pal.accent_text);
        }
    }

    /// La pregunta de un servidor: la contraseña, la frase de la clave o si fiarse de él.
    pub fn secret_dialog(&mut self, ctx: &Context, w: &mut SecretWin) -> bool {
        let Some(question) = &w.question else { return false };
        let lk = self.look();
        let ask = Prompt::of(&question.server, &question.prompt);
        let (mut go, mut cancel) = (ctx.input(|i| i.key_pressed(Key::Enter)) && ask.secret, false);
        let shown = widgets::modal(ctx, "secreto", &lk, 520.0, &ask.title, |ui, part| match part {
            Part::Body => {
                ui.add(egui::Label::new(RichText::new(&ask.text).font(lk.font(1.0)).color(lk.fg)).wrap());
                if ask.secret {
                    let field = widgets::secret_field(ui, &lk, Id::unique("contraseña"), &mut w.text);
                    if std::mem::take(&mut w.focus) {
                        field.request_focus();
                    }
                    ui.label(RichText::new(tr("Solo se guarda en memoria, mientras Luna esté abierta.")).font(lk.font(0.9)).color(lk.muted));
                }
            }
            Part::Foot => widgets::buttons_right(ui, |ui| {
                cancel = widgets::outline_button(ui, &lk, &tr("Cancelar"), false).clicked();
                go |= widgets::outline_button(ui, &lk, &ask.ok, true).clicked();
            }),
            Part::Head => {}
        });
        if go || cancel || shown.esc {
            let answer = (go && !cancel).then(|| if ask.secret { std::mem::take(&mut w.text) } else { "yes".to_owned() });
            if let Some(q) = w.question.take() {
                let _ = q.reply.send(answer);
            }
            return false;
        }
        true
    }
}

pub struct SecretWin {
    question: Option<Question>,
    text: String,
    focus: bool,
}

/// Cómo se enseña lo que pregunta `ssh` (en inglés) o el propio Luna.
struct Prompt {
    title: String,
    text: String,
    ok: String,
    /// Se contesta escribiendo; si no, con sí o no.
    secret: bool,
}

impl Prompt {
    fn of(server: &Server, prompt: &str) -> Prompt {
        if prompt.contains("(yes/no") {
            // La línea dice «ED25519 key fingerprint is SHA256:…».
            let fingerprint = prompt.lines().find(|l| l.contains("fingerprint is")).unwrap_or(prompt).trim().trim_end_matches('.');
            let text = if prompt.starts_with("certificate") {
                let unknown = if cfg!(windows) {
                    "Windows no puede comprobar el certificado de «%1» (quizá lo ha firmado el propio servidor). Sigue solo si su huella es la que esperas:"
                } else {
                    "No se puede comprobar el certificado de «%1» (quizá lo ha firmado el propio servidor). Sigue solo si su huella es la que esperas:"
                };
                trf(unknown, &[&server.host])
            } else {
                trf("Es la primera vez que te conectas a «%1». Antes de seguir, comprueba que la huella de su clave es la que esperas:", &[&server.host])
            };
            return Prompt { title: tr("¿Confiar en este servidor?"), text: format!("{text}\n\n{fingerprint}"), ok: tr("Confiar"), secret: false };
        }
        let lower = prompt.to_lowercase();
        let ask = |title: String, text: String| Prompt { title, text, ok: tr("Aceptar"), secret: true };
        if lower.contains("passphrase") {
            let file = prompt.split('\'').nth(1).unwrap_or("");
            ask(tr("Frase de paso"), trf("Frase de paso de la clave «%1»", &[file]))
        } else if lower.trim_end().ends_with("password:") {
            ask(tr("Contraseña"), trf("Contraseña de «%1»", &[&server.authority()]))
        } else {
            // Lo que pida el servidor (un código, por ejemplo), tal cual.
            ask(server.authority(), prompt.trim().to_owned())
        }
    }
}
