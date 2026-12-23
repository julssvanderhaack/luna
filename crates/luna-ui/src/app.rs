//! La ventana de Luna: estado, mensajes de los hilos, acciones y trabajos.

use crate::icons::IconCache;
use crate::pane::{Pane, Rename, Start};
use crate::search_panel::SearchRequest;
use crate::sidebar::Section;
use crate::theme::Palette;
use crossbeam_channel::{Receiver, Sender};
use egui::{Pos2, Rect};
use luna_core::bg::{Cancel, Pool, Waker};
use luna_core::expiry::Expiry;
use luna_core::i18n::{tr, trf};
use luna_core::ini::Ini;
use luna_core::ops::{self, ConflictQuestion, JobEvent, JobHandle, JobKind, JobSpec};
use luna_core::places::{self, path_key, same_path, Bookmarks};
use luna_core::remote::{is_remote_path, RemoteLocation};
use luna_core::settings::ConfigLock;
use luna_core::undo::{Direction, UndoKind, UndoStack, UndoStep};
use luna_core::view::{self, Filter, GroupBy, SortColumn, SortSpec};
use luna_core::watch::DirWatcher;
use luna_core::{format, Entry, Location, Settings};
use luna_platform::{Drive, KnownFolders, SystemChange, SystemLook};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Mensajes de los hilos de fondo.
pub enum Msg {
    Listed { pane: u64, gen: u64, result: Result<Vec<Entry>, String>, free: Option<(u64, u64)> },
    Details { pane: u64, gen: u64, types: Vec<(usize, &'static str)>, counts: Vec<(usize, i64)> },
    Drives(Vec<Drive>),
    Network(crate::network::Reply),
    /// Lo de los servidores SFTP y FTP (L18).
    Server(crate::servers::ServerMsg),
    /// Un SFTP que aparece o se va de la red local (L19).
    // En las pruebas no se escucha la red.
    #[cfg_attr(test, allow(dead_code))]
    Nearby(luna_platform::discover::Announce),
    /// Contenido de una carpeta desplegada en el Árbol.
    Children { pane: u64, key: String, entries: Vec<Entry> },
    /// Contenido de una columna (vista Columnas).
    Column { pane: u64, path: PathBuf, entries: Vec<Entry> },
    /// Las carpetas de `of`, para la flecha de su miga (barra de ruta).
    Below { of: PathBuf, dirs: Result<Vec<(String, Location)>, String> },
    /// Ha acabado algo de `chores`.
    Chore { id: u64, done: crate::chores::Done },
    /// Puede haber cambiado con qué se abren los archivos de esa extensión.
    Apps(String),
    /// Algo que decir en la barra de estado.
    Status(String),
    /// Windows avisa de que ha cambiado algo del sistema (L16).
    System(SystemChange),
    /// La caducidad ha eliminado algo de la papelera (L14).
    Expired,
    /// Alguien ha abierto Luna otra vez: lo que quería ver, en pestañas de esta ventana.
    // En las pruebas no se escucha a otras.
    #[cfg_attr(test, allow(dead_code))]
    Arrived(Vec<crate::Start>),
}

/// Cuánto se espera tras un aviso de Windows antes de mirar: llegan varios seguidos, y una
/// unidad recién puesta tarda un momento en dejarse leer.
const SETTLE_LOOK: Duration = Duration::from_millis(300);
const SETTLE_DRIVES: Duration = Duration::from_millis(1000);

/// Lo que piden los menús, botones y teclas. Se aplica al terminar de pintar.
#[derive(Clone, Debug)]
pub enum Action {
    Go(Location),
    GoNewTab(Location),
    /// Abre el lugar en el otro panel (divide la vista si hace falta).
    GoOther(Location),
    /// «Ir a una carpeta» (Ctrl+P).
    Jump,
    Network(crate::network::Command),
    Server(crate::servers::ServerCommand),
    Open(Vec<PathBuf>),
    /// Abre lo seleccionado.
    OpenSelected,
    /// La vista previa de lo elegido.
    Preview,
    Back,
    Forward,
    Up,
    Home,
    Refresh,
    NewTab,
    NewWindow,
    /// `usize::MAX`, la de ahora.
    CloseTab(usize),
    CloseOthers(usize),
    /// Cierra esas (por su primer panel), ya preguntado.
    CloseTabs(Vec<u64>),
    /// Fija la pestaña, o la suelta.
    PinTab(usize),
    /// Recupera la última cerrada (Ctrl+Mayús+T).
    ReopenTab,
    /// La paleta de comandos (Ctrl+Mayús+P).
    Palette,
    /// Los espacios de trabajo: preguntar el nombre, guardarlo (`Keep`, aunque ya haya otro que se
    /// llame así), abrirlo (`Load`, aunque haya algo en marcha en un terminal) y quitarlo.
    SaveWorkspace,
    WorkspaceName(String),
    KeepWorkspace(String),
    OpenWorkspace(String),
    LoadWorkspace(String),
    RemoveWorkspace(String),
    SelectTab(usize),
    NextTab(i32),
    Copy,
    Cut,
    Paste(Option<PathBuf>),
    CopyPath,
    /// La ruta de la carpeta, aunque haya algo seleccionado.
    CopyFolderPath,
    Trash,
    Delete,
    StartRename,
    CommitRename,
    CancelRename,
    NewFolder,
    NewFile,
    Undo,
    Redo,
    OperationHistory,
    BrowseGit,
    SetView(i64),
    Zoom(i32),
    /// Con la rueda: en ese panel, y lo que hay en ese punto sigue ahí.
    ZoomAt(usize, i32, Pos2),
    ToggleHidden,
    ToggleSpaces,
    ToggleSidebar,
    ToggleSplit,
    FocusOtherPane,
    FocusPane(usize),
    Sort(SortColumn),
    /// Ordena por esa columna sin cambiar el sentido (los menús).
    SortBy(SortColumn),
    SortDescending(bool),
    FoldersFirst(bool),
    SetGroup(i64),
    Properties,
    PropertiesOf(Vec<PathBuf>),
    WindowsProperties(Vec<PathBuf>),
    /// Las mismas, por la hoja «Seguridad».
    WindowsSecurity(PathBuf),
    /// Que Luna abra las carpetas del sistema, o que deje de hacerlo.
    DefaultManager(bool),
    /// Que Luna se abra con `Win+E`, o que deje de hacerlo.
    #[cfg_attr(not(windows), allow(dead_code))]
    WinE(bool),
    OpenWith(PathBuf),
    RunAsAdmin(PathBuf),
    /// Terminal aparte (Windows Terminal u otra orden), Mayús+F4.
    ExternalTerminal(Option<PathBuf>),
    /// Mostrar u ocultar el terminal integrado (F4, Ctrl+`).
    ToggleTerminal,
    /// Mostrar el terminal integrado en esa carpeta («Abrir terminal aquí»).
    TerminalHere(PathBuf),
    /// Clic simple en un elemento con el terminal visible: escribir su nombre (TER-11).
    TermClick(PathBuf),
    Star(bool),
    Tag(Option<u8>),
    AddBookmark(PathBuf),
    RemoveBookmark(PathBuf),
    /// «Renombrar marcador…»: pregunta el nombre; y lo guarda (vacío = el de la carpeta).
    RenameBookmark(PathBuf),
    BookmarkName(PathBuf, String),
    /// Un marcador arrastrado a otro sitio de la lista: antes de `before`, o al final (L05).
    MoveBookmark { path: PathBuf, before: Option<PathBuf> },
    /// Muestra u oculta una sección de la barra lateral (su menú).
    Section(crate::sidebar::Section),
    Restore,
    EmptyTrash,
    DeleteFromTrash,
    Settings,
    /// El menú de la cabecera, en ese punto; y sus ajustes.
    HeaderMenu(Pos2),
    HeaderSettings,
    About,
    Shortcuts,
    Quit,
    SelectAll,
    InvertSelection,
    /// Lo soltado en una carpeta, o en la Papelera, Destacados o una etiqueta (L07).
    Drop { paths: Vec<PathBuf>, to: Location },
    DropCopy { paths: Vec<PathBuf>, to: Location },
    /// Lo soltado en el título o el hueco de Marcadores: sus carpetas se marcan (L06).
    DropOnBookmarks(Vec<PathBuf>),
    /// «Mover a» y «Copiar a»: lleva lo seleccionado a esa carpeta.
    Transfer { moving: bool, dest: PathBuf },
    /// Lo mismo con lo que se eligió al abrir la ventana de las carpetas.
    TransferPaths { moving: bool, paths: Vec<PathBuf>, dest: PathBuf },
    /// Abre la ventana para elegir a qué carpeta mover (o copiar) lo seleccionado.
    PickDest(bool),
    /// Un acceso a cada cosa seleccionada, en su misma carpeta.
    MakeLink,
    DragOut,
    /// Abre el panel «Buscar» de la barra lateral (Ctrl+F), la única búsqueda (como en Cid).
    SidebarSearch,
    /// Algo sobre lo encontrado en ese panel (L12).
    Found(crate::search_panel::SearchRequest),
    /// El nombre nuevo de algo que no está en la lista.
    RenameTo(PathBuf, String),
    /// Menú clásico de Windows en la posición dada (puntos de la ventana).
    ShellMenu(Vec<PathBuf>, egui::Pos2),
    /// El menú de lo elegido (o el de la carpeta), pedido con el teclado.
    ContextMenu,
    /// Abrir con la aplicación `id` (de `open_with_apps`).
    OpenWithApp(Vec<PathBuf>, String),
    /// Elegir en Windows con qué se abren siempre los archivos como ese.
    DefaultApp(PathBuf),
    /// Buscar los archivos repetidos de esas carpetas.
    Dupes(Vec<PathBuf>),
    /// Comparar dos carpetas (las de los dos paneles).
    Compare(PathBuf, PathBuf),
    /// Pide permiso y, si se da, hace `then`.
    Ask { title: String, text: String, ok: String, then: Box<Action> },
    /// Una orden de git, en segundo plano.
    Git(luna_integrations::git::GitRequest),
    GitWindow(crate::git_dlg::GitWindow),
    NewBranch(PathBuf),
    LazyGit(PathBuf),
    /// El usuario se fía de ese repositorio; y sigue con lo que iba a hacer.
    Trust(PathBuf, Option<Box<Action>>),
    /// «Comprimir…» lo seleccionado, y «Extraer aquí».
    Pack,
    Extract(Vec<PathBuf>),
    /// «Extraer en…»: la ventana para elegir la carpeta, y extraer en la elegida.
    PickExtract(Vec<PathBuf>),
    ExtractInto(Vec<PathBuf>, PathBuf),
    Images(luna_integrations::images::Edit, Vec<PathBuf>),
    /// Una acción propia, y la carpeta en la que están.
    RunOwn(Box<luna_tools::actions::UserAction>),
    OwnFolder,
    /// «Comprimir y cifrar…» lo seleccionado, «Descifrar aquí» y las claves de GnuPG.
    Encrypt,
    Decrypt(Vec<PathBuf>),
    PickKey,
    ImportKey(PathBuf),
    NewKey,
    KeyManager,
    /// Vuelve a abrir la subventana guardada en la barra de estado, o la cierra del todo.
    Unpark(usize),
    DropParked(usize),
    /// Expulsar una unidad.
    Eject(PathBuf),
    EditPath,
    ShowInFolder(PathBuf),
    Confirmed(Box<Action>),
    RunJob(JobSpecBox),
    /// Hacer como administrador lo que Windows no ha dejado (L20): el trabajo, lo que contesta el
    /// auxiliar, y leer una carpeta.
    Elevate(JobSpecBox),
    AdminDone(JobSpecBox, Box<crate::admin::Report>),
    ListAsAdmin(PathBuf),
    AdminListed(Box<crate::admin::Report>),
    /// Árbol: desplegar (Some(true)), plegar (Some(false)) o alternar (None) en el panel dado.
    ToggleExpand(usize, PathBuf, Option<bool>),
    /// Columnas: en el panel dado, elegir la carpeta de la columna `nivel` (None cierra las siguientes).
    OpenColumn(usize, usize, Option<PathBuf>),
}

/// `JobSpec` no es `Debug + Clone` de forma que encaje aquí; lo envolvemos.
#[derive(Clone)]
pub struct JobSpecBox(pub JobSpec);

impl std::fmt::Debug for JobSpecBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "JobSpec({})", ops::title(&self.0))
    }
}

pub enum Dialog {
    Confirm { title: String, text: String, ok: String, action: Action },
    Errors { title: String, items: Vec<String> },
    Settings,
    About,
    Shortcuts,
    /// «Ir a una carpeta».
    Jump(Box<crate::jump::Jump>),
    Palette(Box<crate::palette::CommandPalette>),
    Connect(crate::network::ConnectDialog),
    /// Lo que pregunta un servidor: la contraseña o su clave.
    Secret(Box<crate::servers::SecretWin>),
    /// Renombrar varias cosas a la vez.
    Batch(Box<crate::batch_dlg::BatchWin>),
    Dupes(Box<crate::dupes_dlg::DupesWin>),
    Compare(Box<crate::compare_dlg::CompareWin>),
    /// Una pregunta que se contesta escribiendo.
    Input(Box<crate::dialogs::Input>),
    Pack(Box<crate::pack::PackWin>),
    /// Los cambios o la autoría de git, el historial y confirmar cambios.
    GitText(Box<crate::git_dlg::TextWin>),
    GitLog(Box<crate::git_dlg::LogWin>),
    GitCommit(Box<crate::git_dlg::CommitWin>),
    /// Cifrar con GnuPG, y crear unas claves.
    Crypt(Box<crate::crypt_dlg::CryptWin>),
    NewKey(Box<crate::crypt_dlg::NewKeyWin>),
    /// La vista previa.
    Preview(Box<crate::preview::Preview>),
    /// Elegir una carpeta o un archivo.
    Pick(Box<crate::picker::Picker>),
}

pub struct Tab {
    pub panes: Vec<Pane>,
    pub active: usize,
    /// En la vista dividida, la parte del ancho que se queda el primer panel (L11).
    pub split: f32,
    /// Fija: va delante y no se cierra sin soltarla antes.
    pub pinned: bool,
}

impl Tab {
    /// La identifica su primer panel.
    pub fn id(&self) -> u64 {
        self.panes[0].id
    }
}

/// Dónde se puede soltar, y en qué: una carpeta, la Papelera, Destacados o una etiqueta.
pub struct DropZone {
    pub rect: Rect,
    pub to: Location,
}

/// El menú pedido con el teclado: en qué panel y de qué elemento (su clave; sin ella, el de la
/// carpeta), y si ya se ha abierto.
pub struct KeyMenu {
    pub pane: u64,
    pub of: Option<String>,
    pub shown: bool,
    /// Cuándo se pidió: si no llega a verse, se olvida.
    pub since: Instant,
}

/// El color del aviso de la barra de estado.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Plain,
    /// Algo ha salido bien: verde.
    Good,
    /// Algo se ha tirado: naranja, de advertencia.
    Warn,
}

pub struct LunaApp {
    pub s: Settings,
    pub ini: Ini,
    pub cfg_dir: PathBuf,
    pub settings_changed: Option<Instant>,
    pub saved: Settings,
    pub kf: KnownFolders,
    /// Las carpetas con icono propio, por su clave.
    pub known: std::collections::HashMap<String, crate::lineicons::Icon>,
    pub tabs: Vec<Tab>,
    pub cur_tab: usize,
    /// Las cerradas, la última al final.
    pub closed: Vec<crate::sessions::Closed>,
    pub workspaces: Vec<crate::sessions::Workspace>,
    /// El último espacio de trabajo abierto o guardado.
    pub workspace: Option<String>,
    next_pane: u64,
    pub pal: Palette,
    pub look: SystemLook,
    /// Cuándo mirar el aspecto del sistema o las unidades, si algo lo pide (L16).
    look_due: Option<Instant>,
    drives_due: Option<Instant>,
    /// Si la ventana tenía el foco en el fotograma anterior.
    focused: bool,
    #[cfg(not(test))]
    _system: Option<luna_platform::SystemWatcher>,
    /// La caducidad de la papelera (L14), y el plazo que se le ha dado.
    expiry: Expiry,
    expiry_days: i64,
    /// En las pruebas, los plazos con los que se habría limpiado: la papelera no se toca.
    #[cfg(test)]
    pub expired: Arc<std::sync::Mutex<Vec<i64>>>,
    pub icons: IconCache,
    pool: Pool,
    pub tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    pub(crate) job_tx: Sender<JobEvent>,
    job_rx: Receiver<JobEvent>,
    pub jobs: Vec<JobHandle>,
    pub(crate) transfers: crate::transfers::Transfers,
    /// Lo que se hace en segundo plano y no es mover archivos (`chores`).
    pub chores: Vec<crate::chores::Chore>,
    pub last_chore: u64,
    pub conflicts: VecDeque<ConflictQuestion>,
    pub conflict_all: bool,
    pub undo: UndoStack,
    pub(crate) operation_history: VecDeque<crate::operation_history::Operation>,
    pub watcher: DirWatcher,
    pub bookmarks: Bookmarks,
    pub network: crate::network::Network,
    pub servers: crate::servers::Sessions,
    /// Los que se anuncian en la red local.
    pub nearby: crate::servers::Nearby,
    #[cfg(not(test))]
    _browser: Option<luna_platform::discover::Browser>,
    pub drives: Vec<Drive>,
    pub status: Option<(String, Instant)>,
    pub status_tone: Tone,
    /// Las carpetas que van camino de la papelera: al llegar ya no se puede mirar qué eran.
    going_folders: HashSet<PathBuf>,
    /// El trabajo que está vaciando la papelera, si lo hay.
    emptying: Option<u64>,
    /// Quién lleva las peticiones al auxiliar de administrador.
    pub(crate) elevator: crate::admin::Launcher,
    pub dialog: Option<Dialog>,
    /// Las que esperan detrás de `dialog`: vuelven al cerrarla.
    waiting: Vec<Dialog>,
    /// Las que se han dejado en la barra de estado (pueden seguir trabajando), y si la de
    /// ahora acaba de pedirlo.
    pub parked: Vec<Dialog>,
    #[cfg(test)]
    pub launched: Vec<PathBuf>,
    /// Lo que se habría ejecutado.
    #[cfg(test)]
    pub ran: Vec<PathBuf>,
    /// Lo que se llevaría el ratón y lo que enseñaría el menú de Windows.
    #[cfg(test)]
    pub dragged: Vec<PathBuf>,
    /// En las pruebas, lo copiado o cortado: el portapapeles de verdad no se toca.
    #[cfg(test)]
    pub copied: Option<(Vec<PathBuf>, bool)>,
    /// Lo que se habría pedido a `ssh` para cada terminal de un servidor.
    #[cfg(test)]
    pub ssh_commands: Vec<Vec<String>>,
    #[cfg(test)]
    pub shell_menu: Option<(Vec<PathBuf>, Pos2)>,
    /// Lo que se le habría pedido a Windows: sus diálogos y con qué abrir.
    #[cfg(test)]
    pub asked: Vec<Action>,
    pub park: bool,
    /// Las ventanas de propiedades, la que tiene el teclado y cuántas se han abierto.
    pub props: Vec<crate::props::Props>,
    pub props_front: Option<u64>,
    pub last_props: u64,
    /// Lo que la barra de estado lee de lo elegido.
    pub facts: crate::statusbar::Facts,
    type_cache: RefCell<HashMap<String, String>>,
    /// «Abrir con»: aplicaciones por extensión (WIN32-23).
    #[cfg(target_os = "linux")]
    ow_cache: RefCell<HashMap<(String, bool), crate::chores::Load<Vec<luna_platform::OpenWithApp>>>>,
    #[cfg(not(target_os = "linux"))]
    ow_cache: RefCell<HashMap<(String, bool), Vec<luna_platform::OpenWithApp>>>,
    /// Distribuciones de WSL (WIN32-29).
    pub wsl: Vec<PathBuf>,
    pub waker: Waker,
    win_id: u64,
    /// Con qué se abren las carpetas del sistema, mientras se ve en Ajustes.
    pub default_manager: Option<luna_platform::default_manager::DefaultManager>,
    /// Si la ventana estaba delante en el último fotograma.
    pub(crate) in_front: bool,
    pub drop_zones: Vec<DropZone>,
    /// Lo de un servidor que se está arrastrando: Windows no sabe llevarlo (no está en el disco).
    pub file_drag: Option<Vec<PathBuf>>,
    #[cfg(all(target_os = "linux", not(test)))]
    pub(crate) wayland_drag: Option<luna_platform::wayland_drag::DragWindow>,
    #[cfg(all(target_os = "linux", not(test)))]
    pub(crate) wayland_drag_checked: bool,
    #[cfg(all(target_os = "linux", not(test)))]
    pub(crate) wayland_release: bool,
    /// Lo de un servidor copiado, si se cortó y en qué momento del portapapeles.
    remote_clip: Option<(Vec<PathBuf>, bool, u32)>,
    /// Dónde soltar carpetas las añade a marcadores (L06).
    pub bookmark_zones: Vec<Rect>,
    pub bookmark_section: Option<Rect>,
    /// El marcador que se está arrastrando en la barra lateral para cambiarlo de sitio.
    pub bookmark_drag: Option<PathBuf>,
    /// Los gestos del ratón que están a medias, y el menú pedido con el teclado.
    pub gesture: crate::gestures::Gestures,
    /// Las columnas de las listas, como las ha puesto quien las usa.
    pub cols: crate::columns::Columns,
    pub key_menu: Option<KeyMenu>,
    /// El menú de la cabecera: dónde, y si ya se ha abierto.
    pub header_menu: Option<(Pos2, bool)>,
    pub header_edit: crate::header::Editor,
    pub title: String,
    /// Los programas que hacen falta para algunos menús.
    pub has_git: bool,
    pub has_gpg: bool,
    pub git_menu: RefCell<crate::git_ui::GitMenu>,
    /// Los repositorios de los que se fía el usuario.
    pub trust: luna_integrations::git::Trust,
    pub own_actions: RefCell<crate::own_actions::OwnActions>,
    pub settings_tab: usize,
    pub accent_edit: String,
    /// El ancho del panel lateral con la letra de serie (crece con ella).
    pub side_w: f32,
    pub tab_scroll: crate::topbar::TabScroll,
    /// Barra lateral: 0 = Lugares, 1 = Buscar, 2 = Historial de operaciones, 3 = Transferencias.
    pub side_tab: u8,
    pub search: crate::search_panel::SearchPanel,
    /// Terminales integrados (TER, WIN-70…74).
    pub terms: crate::term::Terminals,
    /// Lo que ocupan las carpetas.
    pub spaces: crate::spaces::Spaces,
    /// Texturas del logo por tamaño en píxeles.
    pub logo_tex: HashMap<u32, egui::TextureHandle>,
    /// Los temas (de serie y de las carpetas de temas) y el elegido.
    pub themes: Vec<crate::themes::Theme>,
    pub(crate) desktop_theme: Option<crate::themes::Theme>,
    /// Las tipografías instaladas ahora en egui (interfaz, monoespaciada).
    pub fonts_for: (String, String),
    /// Ajustes → Apariencia: desplegable de temas abierto y selector de tipografía abierto
    /// (`Some(true)` = la de la interfaz), con su filtro.
    pub theme_drop: bool,
    /// Ajustes → Apariencia → Ventana y barras: el desplegable de los botones de la ventana.
    pub winbtn_drop: bool,
    pub font_pick: Option<bool>,
    pub font_filter: String,
    /// Las familias instaladas, cuando ya se han buscado (en segundo plano).
    pub font_list: Option<Arc<Vec<crate::fonts::Family>>>,
    pub font_list_rx: Option<Receiver<Arc<Vec<crate::fonts::Family>>>>,
    /// Ajustes: la sección de Apariencia elegida, lo buscado en los ajustes y la opción
    /// que se ilumina al ir a ella desde la búsqueda (texto, desde cuándo, si ya se mostró).
    pub settings_sub: u8,
    pub settings_query: String,
    pub settings_flash: Option<(String, std::time::Instant, bool)>,
    /// Atajos de teclado: lo buscado.
    pub shortcut_filter: String,
    /// Barra de ruta: lo que hay dentro de la miga cuya flecha está abierta.
    pub below: Option<crate::pathbar::Below>,
    /// «Mover a» y «Copiar a»: los destinos del submenú abierto.
    pub dests: RefCell<crate::transfer::Dests>,
    /// Las carpetas visitadas se apuntan en zoxide, si está (JMP-06).
    zoxide: bool,
    /// La carpeta en la que se está, desde cuándo y si ya se apuntó.
    visit: (Option<PathBuf>, Instant, bool),
}

pub fn display_name(loc: &Location, kf: &KnownFolders) -> String {
    match loc {
        Location::Dir(p) => {
            if same_path(p, &kf.home) {
                return tr("Carpeta personal");
            }
            match p.file_name() {
                Some(n) => n.to_string_lossy().into_owned(),
                None => {
                    let s = p.to_string_lossy().trim_end_matches('\\').to_string();
                    // `\\servidor\recurso` no es un disco.
                    if s.starts_with(r"\\") { s } else { trf("Disco local (%1)", &[&s]) }
                }
            }
        }
        Location::Computer => tr("Este equipo"),
        Location::Recent => tr("Recientes"),
        Location::Starred => tr("Destacados"),
        Location::Tag(n) => tr(places::TAG_NAMES[*n as usize % 7]),
        Location::Trash => tr("Papelera"),
        // La raíz y la carpeta de entrada llevan el nombre del servidor.
        Location::Remote(r) if r.name().is_empty() => r.server.authority(),
        Location::Remote(r) => r.name().to_string(),
    }
}

/// Un nombre largo, sin su centro: que detrás siga cabiendo lo que se dice de él.
fn shorten(name: &str) -> String {
    let n = name.chars().count();
    if n <= 40 {
        return name.to_string();
    }
    let start: String = name.chars().take(22).collect();
    let end: String = name.chars().skip(n - 15).collect();
    format!("{start}…{end}")
}

/// La extensión de un archivo, en minúsculas y sin el punto.
fn extension(path: &Path) -> String {
    path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Qué es una unidad: «Disco local», «Unidad extraíble»…
pub fn drive_kind(k: luna_platform::DriveKind) -> String {
    match k {
        luna_platform::DriveKind::Removable => tr("Unidad extraíble"),
        luna_platform::DriveKind::Network => tr("Unidad de red"),
        luna_platform::DriveKind::CdRom => tr("Unidad de CD"),
        _ => tr("Disco local"),
    }
}

/// Una unidad como la nombra el Explorador: «Datos (D:)», o «Disco local (C:)» sin etiqueta.
pub fn drive_name(d: &Drive) -> String {
    let letter = d.root.to_string_lossy().trim_end_matches('\\').to_string();
    let label = if d.label.is_empty() { drive_kind(d.kind) } else { d.label.clone() };
    format!("{label} ({letter})")
}

/// Un disco en «Este equipo»; como en el Explorador, en el orden de las letras.
fn drive_entry(d: &Drive) -> Entry {
    let mut e = Entry::from_path(&d.root);
    e.is_dir = true;
    e.broken = false;
    e.mime = luna_core::mime::DIRECTORY;
    e.size = -1;
    e.rekey();
    e.display = drive_name(d);
    e
}

/// Lista un lugar (en un hilo de fondo).
fn list_location(loc: &Location, s: &Settings, servers: &crate::servers::Sessions) -> Result<Vec<Entry>, String> {
    let with_location = |paths: Vec<PathBuf>| -> Vec<Entry> {
        paths
            .into_iter()
            .filter(|p| p.exists())
            .map(|p| {
                let mut e = Entry::from_path(&p);
                e.location = p.parent().map(|x| x.to_path_buf());
                e
            })
            .collect()
    };
    match loc {
        Location::Dir(p) if is_remote_path(p) => servers.list(&RemoteLocation::from_path(p).ok_or_else(|| tr("Esta carpeta ya no existe."))?).map(|(_, v)| v),
        Location::Dir(p) => luna_core::entry::list_dir(p).map_err(|e| match e {
            luna_core::ListError::PermissionDenied => tr("No tienes permiso para ver esta carpeta."),
            luna_core::ListError::NotFound => tr("Esta carpeta ya no existe."),
            luna_core::ListError::Other(m) => m,
        }),
        Location::Remote(r) => servers.list(r).map(|(_, v)| v),
        Location::Computer => Ok(luna_platform::drives().iter().map(drive_entry).collect()),
        Location::Recent => {
            let mut seen = std::collections::HashSet::new();
            let paths: Vec<PathBuf> = places::recent_paths(s).into_iter().filter(|p| seen.insert(path_key(p))).collect();
            Ok(with_location(paths))
        }
        Location::Starred => Ok(with_location(s.starred.iter().map(PathBuf::from).collect())),
        Location::Tag(n) => Ok(with_location(places::tag_entries(s).into_iter().filter(|(t, _)| t == n).map(|(_, p)| p).collect())),
        Location::Trash => {
            // VIRT-20: la papelera con caducidad vacía sola lo viejo, en este hilo de fondo.
            #[cfg(not(test))]
            if s.trash_days > 0 {
                luna_platform::expire_recycled(s.trash_days);
            }
            Ok(luna_platform::recycle_bin_items()
            .into_iter()
            .map(|it| {
                let mut e = Entry::from_path(&it.real_path);
                e.name = it.name.clone();
                e.display = it.name.to_string_lossy().into_owned();
                if !e.is_dir {
                    e.mime = luna_core::mime::from_name(&e.display);
                }
                e.original = Some(it.original.clone());
                e.location = it.original.parent().map(|p| p.to_path_buf());
                if it.deleted > 0 {
                    e.mtime = it.deleted;
                }
                e.rekey();
                e
            })
            .collect())
        }
    }
}

/// Lo que hay en una carpeta del disco o de un servidor; si no se puede leer, nada.
fn list_folder(servers: &crate::servers::Sessions, path: &Path) -> Vec<Entry> {
    match RemoteLocation::from_path(path) {
        Some(at) => servers.list(&at).map(|(_, v)| v).unwrap_or_default(),
        None => luna_core::entry::list_dir(path).unwrap_or_default(),
    }
}

/// PAN-42: las carpetas que un panel muestra además de la suya — las desplegadas en el
/// Árbol y las de las columnas —, sin repetir la del panel.
fn extra_dirs(p: &Pane) -> Vec<PathBuf> {
    let main = p.loc.dir().map(path_key);
    let mut out: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |path: &Path| {
        let k = path_key(path);
        // Lo de un servidor no se vigila.
        if main.as_deref() != Some(k.as_str()) && seen.insert(k) && !is_remote_path(path) && path.is_dir() {
            out.push(path.to_path_buf());
        }
    };
    if !p.expanded.is_empty() {
        for e in p.entries.iter().chain(p.tree_children.values().flat_map(|v| v.iter())) {
            if e.is_dir {
                if p.expanded.contains(&path_key(&e.path)) {
                    push(&e.path);
                }
            } else if let Some(parent) = e.path.parent() {
                let parent = parent.to_path_buf();
                if p.expanded.contains(&path_key(&parent)) {
                    push(&parent);
                }
            }
        }
    }
    for c in &p.columns {
        push(&c.path);
    }
    out
}

/// Deja vigiladas exactamente las carpetas de más del panel: vigila las nuevas, deja de
/// vigilar las que ya no están (`DirWatcher` cuenta referencias entre paneles).
fn sync_extra_watches(watcher: &mut DirWatcher, p: &mut Pane) {
    let want = extra_dirs(p);
    let old = std::mem::replace(&mut p.watched_extra, want.clone());
    for path in &old {
        if !want.iter().any(|w| same_path(w, path)) {
            watcher.unwatch(path);
        }
    }
    for path in &want {
        if !old.iter().any(|o| same_path(o, path)) {
            watcher.watch(path);
        }
    }
}

fn selected_theme<'a>(
    settings: &Settings,
    themes: &'a [crate::themes::Theme],
    desktop: Option<&'a crate::themes::Theme>,
) -> Option<&'a crate::themes::Theme> {
    if settings.theme == crate::themes::SYSTEM {
        desktop
    } else {
        crate::themes::find(themes, &settings.theme)
    }
}

fn appearance_fonts(settings: &Settings, desktop: bool) -> (String, String) {
    let ui = if desktop && settings.ui_font.trim().is_empty() {
        crate::fonts::OWN_MONO.to_owned()
    } else {
        settings.ui_font.clone()
    };
    (ui, settings.mono_font.clone())
}

impl LunaApp {
    pub fn new(cc: &eframe::CreationContext<'_>, start: Vec<crate::Start>) -> LunaApp {
        let ctx = cc.egui_ctx.clone();
        let kf = luna_platform::known_folders();
        let cfg_dir = kf.config.clone();
        let _ = std::fs::create_dir_all(&cfg_dir);
        let (s, ini) = Settings::load(&cfg_dir);
        #[cfg(not(test))]
        luna_core::i18n::init(&luna_core::i18n::choose(&s.language, &luna_platform::ui_languages()));
        // Las pruebas buscan los textos en español, sea cual sea el idioma del sistema.
        #[cfg(test)]
        luna_core::i18n::init("es");
        let look = luna_platform::system_look();
        // Tema (THM-16: después del idioma) y tipografías, como en Cid.
        let themes = crate::themes::all(&cfg_dir);
        let desktop_theme = crate::themes::desktop_theme();
        let pal = Palette::new(look, &s, selected_theme(&s, &themes, desktop_theme.as_ref()));
        let fonts_for = appearance_fonts(&s, s.theme == crate::themes::SYSTEM && desktop_theme.is_some());
        crate::fonts::install(&ctx, &fonts_for.0, &fonts_for.1);
        pal.apply(&ctx, &s);
        let c2 = ctx.clone();
        let waker: Waker = Arc::new(move || c2.request_repaint());
        // Lo que llega a ráfagas (miniaturas, avisos de una carpeta en la que se está escribiendo)
        // no pide un fotograma por cada cosa.
        let gathered = |wait: Duration| -> Waker {
            let ctx = ctx.clone();
            Arc::new(move || ctx.request_repaint_after(wait))
        };
        let (tx, rx) = crossbeam_channel::unbounded();
        let (job_tx, job_rx) = crossbeam_channel::unbounded();
        #[cfg(not(test))]
        let system = {
            let (tx, waker) = (tx.clone(), waker.clone());
            luna_platform::watch_system(move |change| {
                let _ = tx.send(Msg::System(change));
                waker();
            })
        };
        #[cfg(test)]
        let expired: Arc<std::sync::Mutex<Vec<i64>>> = Default::default();
        #[cfg(not(test))]
        let expire = {
            let (tx, waker) = (tx.clone(), waker.clone());
            move |days| {
                if luna_platform::expire_recycled(days) > 0 {
                    let _ = tx.send(Msg::Expired);
                    waker();
                }
            }
        };
        #[cfg(test)]
        let expire = {
            let (expired, tx, waker) = (expired.clone(), tx.clone(), waker.clone());
            move |days| {
                expired.lock().unwrap().push(days);
                let _ = tx.send(Msg::Expired);
                waker();
            }
        };
        let expiry_days = s.trash_days;
        let settings_file = Settings::path(&cfg_dir);
        // El plazo que haya guardado, por si lo ha cambiado otra ventana; si no se lee, nunca.
        let saved_days = move || Ini::read(&settings_file).map_or(0, |ini| Settings::from_ini(&ini).trash_days);
        let mut app = LunaApp {
            saved: s.clone(),
            s,
            ini,
            cfg_dir: cfg_dir.clone(),
            settings_changed: None,
            known: crate::sidebar::known_places(&kf),
            kf,
            tabs: Vec::new(),
            cur_tab: 0,
            closed: Vec::new(),
            workspaces: crate::sessions::read_workspaces(&cfg_dir).unwrap_or_default(),
            workspace: None,
            next_pane: 1,
            pal,
            look,
            look_due: None,
            drives_due: None,
            focused: true,
            #[cfg(not(test))]
            _system: system,
            expiry: Expiry::start(expiry_days, luna_core::expiry::EVERY, saved_days, expire),
            expiry_days,
            #[cfg(test)]
            expired,
            icons: IconCache::new(gathered(crate::icons::GATHER)),
            servers: crate::servers::Sessions::new(tx.clone(), waker.clone()),
            nearby: Default::default(),
            #[cfg(not(test))]
            _browser: crate::servers::listen(tx.clone(), waker.clone()),
            pool: Pool::new("listados", 3, false, true),
            tx,
            rx,
            job_tx,
            job_rx,
            jobs: Vec::new(),
            transfers: Default::default(),
            chores: Vec::new(),
            last_chore: 0,
            conflicts: VecDeque::new(),
            conflict_all: false,
            undo: UndoStack::default(),
            operation_history: VecDeque::new(),
            watcher: DirWatcher::new(gathered(Duration::from_millis(60))),
            bookmarks: Bookmarks::load(&cfg_dir),
            network: crate::network::Network::default(),
            drives: Vec::new(),
            status: None,
            status_tone: Tone::Plain,
            going_folders: HashSet::new(),
            emptying: None,
            elevator: crate::admin::launcher(),
            dialog: None,
            waiting: Vec::new(),
            parked: Vec::new(),
            #[cfg(test)]
            launched: Vec::new(),
            #[cfg(test)]
            ran: Vec::new(),
            #[cfg(test)]
            dragged: Vec::new(),
            #[cfg(test)]
            copied: None,
            #[cfg(test)]
            ssh_commands: Vec::new(),
            #[cfg(test)]
            shell_menu: None,
            #[cfg(test)]
            asked: Vec::new(),
            park: false,
            props: Vec::new(),
            props_front: None,
            last_props: 0,
            facts: Default::default(),
            type_cache: RefCell::new(HashMap::new()),
            ow_cache: RefCell::new(HashMap::new()),
            wsl: luna_platform::wsl_distros(),
            waker,
            win_id: std::process::id() as u64,
            default_manager: None,
            in_front: false,
            drop_zones: Vec::new(),
            file_drag: None,
            #[cfg(all(target_os = "linux", not(test)))]
            wayland_drag: None,
            #[cfg(all(target_os = "linux", not(test)))]
            wayland_drag_checked: false,
            #[cfg(all(target_os = "linux", not(test)))]
            wayland_release: false,
            remote_clip: None,
            bookmark_zones: Vec::new(),
            bookmark_section: None,
            bookmark_drag: None,
            gesture: Default::default(),
            cols: Default::default(),
            key_menu: None,
            header_menu: None,
            header_edit: Default::default(),
            title: String::new(),
            has_git: luna_integrations::git::available(),
            has_gpg: luna_integrations::gpg::available(),
            git_menu: Default::default(),
            trust: luna_integrations::git::Trust::load(cfg_dir.join("git-confiados")),
            own_actions: Default::default(),
            settings_tab: 0,
            accent_edit: String::new(),
            side_w: crate::sidebar::PANEL_W,
            tab_scroll: Default::default(),
            side_tab: 0,
            search: Default::default(),
            terms: crate::term::Terminals::default(),
            spaces: Default::default(),
            logo_tex: HashMap::new(),
            themes,
            desktop_theme,
            fonts_for,
            theme_drop: false,
            winbtn_drop: false,
            font_pick: None,
            font_filter: String::new(),
            font_list: None,
            font_list_rx: None,
            settings_sub: 0,
            settings_query: String::new(),
            settings_flash: None,
            shortcut_filter: String::new(),
            below: None,
            dests: Default::default(),
            zoxide: std::env::var_os("LUNA_CONFIG_DIR").is_none() && luna_integrations::zoxide::available(),
            visit: (None, Instant::now(), true),
        };
        app.accent_edit = app.s.accent.clone();
        let mut start = start;
        let session = if start.is_empty() && app.s.restore_session { app.saved_session() } else { None };
        let restored = session.is_some();
        if let Some(layout) = session {
            app.add_layout(layout);
        } else if start.is_empty() && app.s.restore_session {
            start = app.s.session_tabs.iter().filter_map(|u| Location::parse(u)).filter(|l| !matches!(l, Location::Remote(_))).filter(|l| l.dir().map(|d| d.is_dir()).unwrap_or(true)).map(|l| (l, Vec::new())).collect();
        }
        if start.is_empty() && !restored {
            start.push((Location::Dir(app.kf.home.clone()), Vec::new()));
        }
        app.open_tabs(start);
        if !restored {
            app.cur_tab = 0;
            if app.s.session_split {
                app.toggle_split();
            }
        }
        app.refresh_drives();
        #[cfg(not(test))]
        app.refresh_network();
        // Lo último: quien llame ya encuentra la ventana entera.
        #[cfg(not(test))]
        {
            let (tx, waker) = (app.tx.clone(), app.waker.clone());
            luna_platform::instance::listen(move |words| {
                let _ = tx.send(Msg::Arrived(crate::from_words(words)));
                luna_platform::instance::bring_to_front();
                waker();
            });
            luna_platform::instance::window_active();
        }
        app
    }

    /// CLI-01: una pestaña para cada lugar; un archivo dado abre su carpeta con él seleccionado.
    fn open_tabs(&mut self, start: Vec<crate::Start>) {
        for (loc, select) in start {
            self.add_tab(loc);
            self.pane_mut().pending_select = select;
        }
    }

    /// Lo que se ha abierto desde fuera con esta ventana ya abierta. Si nada de lo pedido
    /// existe, la carpeta personal.
    pub(crate) fn arrived(&mut self, ctx: &egui::Context, mut start: Vec<crate::Start>) {
        if start.is_empty() {
            start.push((Location::Dir(self.kf.home.clone()), Vec::new()));
        }
        self.open_tabs(start);
        // En Windows ya se ha puesto delante sola.
        if !cfg!(windows) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
    }

    /// Cambia algo de con qué se abren las carpetas y lo vuelve a mirar.
    fn change_default(&mut self, change: impl FnOnce() -> Result<(), String>) {
        let r = change();
        self.default_manager = None;
        if let Err(m) = r {
            self.errors(tr("No se pudo cambiar el explorador predeterminado"), vec![m]);
        }
    }

    // -----------------------------------------------------------------------
    // Paneles y pestañas

    fn new_pane(&mut self, loc: Location) -> Pane {
        self.new_pane_as(loc, self.s.view_mode)
    }

    pub(crate) fn new_pane_as(&mut self, loc: Location, mode: i64) -> Pane {
        let id = self.next_pane;
        self.next_pane += 1;
        let mut p = Pane::new(id, loc, mode);
        self.load(&mut p, false);
        p
    }

    pub fn add_tab(&mut self, loc: Location) {
        let loc = crate::servers::located(loc);
        let p = self.new_pane(loc);
        self.tabs.push(Tab { panes: vec![p], active: 0, split: 0.5, pinned: false });
        self.cur_tab = self.tabs.len() - 1;
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.cur_tab]
    }

    pub fn pane(&self) -> &Pane {
        let t = self.tab();
        &t.panes[t.active]
    }

    pub fn pane_mut(&mut self) -> &mut Pane {
        let t = &mut self.tabs[self.cur_tab];
        &mut t.panes[t.active]
    }

    pub(crate) fn find_pane(&mut self, id: u64) -> Option<&mut Pane> {
        self.tabs.iter_mut().flat_map(|t| t.panes.iter_mut()).find(|p| p.id == id)
    }

    fn toggle_split(&mut self) {
        let t = self.cur_tab;
        if self.tabs[t].panes.len() > 1 {
            let p = self.tabs[t].panes.remove(1);
            self.release(&p);
            self.tabs[t].active = 0;
            self.tabs[t].split = 0.5;
            self.s.session_split = false;
        } else {
            let loc = self.tabs[t].panes[0].loc.clone();
            let p = self.new_pane(loc);
            self.tabs[t].panes.push(p);
            self.tabs[t].active = 1;
            self.s.session_split = true;
        }
        self.touch_settings();
    }

    pub(crate) fn release(&mut self, p: &Pane) {
        for w in p.watched.iter().chain(&p.git_watched).chain(p.watched_extra.iter()) {
            self.watcher.unwatch(w);
        }
    }

    // -----------------------------------------------------------------------
    // Carga de carpetas

    /// Pide el listado de `p.loc`. `keep`: conserva selección y desplazamiento (actualizar).
    fn load(&mut self, p: &mut Pane, keep: bool) {
        p.gen += 1;
        p.loading = true;
        p.error = None;
        p.reload_at = None;
        if !keep {
            p.as_admin = None;
            p.typed.clear();
            p.selected.clear();
            p.current = None;
            p.anchor = None;
            p.rename = None;
            p.entries.clear();
            p.visible.clear();
            p.depth.clear();
            p.base_len = 0;
            p.expanded.clear();
            p.tree_children.clear();
            p.columns.clear();
            p.git = None;
            p.band = None;
            p.drawn.clear();
            p.rows.clear();
            p.icon_layout = None;
            p.start = Some(Start::At(0.0));
        } else {
            // Actualizar también lo desplegado y las columnas.
            let keys: Vec<(String, PathBuf)> = p
                .entries
                .iter()
                .filter(|e| e.is_dir)
                .map(|e| (path_key(&e.path), e.path.clone()))
                .filter(|(k, _)| p.expanded.contains(k))
                .collect();
            for (k, path) in keys {
                self.load_children(p.id, k, path);
            }
            let cols: Vec<PathBuf> = p.columns.iter().map(|c| c.path.clone()).collect();
            for c in cols {
                self.load_column(p.id, c);
            }
        }
        self.load_git(p);
        // FALLO-31: vigilar antes de listar.
        let want = p.loc.dir().map(|d| d.to_path_buf());
        if p.watched.as_ref().map(|w| Some(w) != want.as_ref()).unwrap_or(want.is_some()) {
            if let Some(w) = p.watched.take() {
                self.watcher.unwatch(&w);
            }
            if let Some(d) = &want {
                self.watcher.watch(d);
                p.watched = Some(d.clone());
            }
        }
        // PAN-42: las carpetas desplegadas y de las columnas también se vigilan.
        sync_extra_watches(&mut self.watcher, p);
        let (pane, gen, loc, tx, waker) = (p.id, p.gen, p.loc.clone(), self.tx.clone(), self.waker.clone());
        let servers = self.servers.clone();
        // Un servidor puede tardar o preguntar: en su hilo, para no parar los listados.
        if let Location::Remote(at) = loc {
            std::thread::spawn(move || {
                let result = servers.list(&at).map(|(here, entries)| {
                    if here != at {
                        let _ = tx.send(Msg::Server(crate::servers::ServerMsg::Resolved { pane, gen, at: here }));
                    }
                    entries
                });
                let _ = tx.send(Msg::Listed { pane, gen, result, free: None });
                waker();
            });
            return;
        }
        let mut s = self.s.clone();
        // La papelera caduca con el plazo aplicado, no con uno a medio elegir en Ajustes.
        s.trash_days = self.expiry_days;
        self.pool.spawn(move || {
            let result = list_location(&loc, &s, &servers);
            let free = loc.dir().and_then(luna_platform::disk_space);
            let copy = match (&result, &loc) {
                (Ok(v), Location::Dir(_)) => Some(v.clone()),
                _ => None,
            };
            let _ = tx.send(Msg::Listed { pane, gen, result, free });
            waker();
            if let Some(v) = copy {
                let types = luna_core::entry::sniff_types(&v, Duration::from_millis(3000));
                let counts = if s.show_item_counts {
                    luna_core::entry::count_children(&v, s.show_hidden, Duration::from_millis(3000))
                } else {
                    Vec::new()
                };
                if !types.is_empty() || !counts.is_empty() {
                    let _ = tx.send(Msg::Details { pane, gen, types, counts });
                    waker();
                }
            }
        });
    }

    /// Lee una carpeta desplegada del Árbol en segundo plano.
    pub fn load_children(&mut self, pane: u64, key: String, path: PathBuf) {
        let (tx, waker, servers) = (self.tx.clone(), self.waker.clone(), self.servers.clone());
        self.read_folder(path, move |path| {
            let entries = list_folder(&servers, &path);
            let _ = tx.send(Msg::Children { pane, key, entries });
            waker();
        });
    }

    /// Lee el contenido de una columna en segundo plano.
    pub fn load_column(&mut self, pane: u64, path: PathBuf) {
        let (tx, waker, servers) = (self.tx.clone(), self.waker.clone(), self.servers.clone());
        self.read_folder(path, move |path| {
            let entries = list_folder(&servers, &path);
            let _ = tx.send(Msg::Column { pane, path, entries });
            waker();
        });
    }

    /// Un servidor puede tardar: en su hilo, para no parar los listados del disco.
    fn read_folder(&mut self, path: PathBuf, work: impl FnOnce(PathBuf) + Send + 'static) {
        if is_remote_path(&path) {
            std::thread::spawn(move || work(path));
        } else {
            self.pool.spawn(move || work(path));
        }
    }

    /// Lee en segundo plano las carpetas de `dir`, por orden de nombre, para la flecha de su
    /// miga en la barra de ruta.
    pub fn load_below(&mut self, dir: PathBuf) {
        self.below = Some(crate::pathbar::Below::new(dir.clone()));
        let (tx, waker, s) = (self.tx.clone(), self.waker.clone(), self.s.clone());
        let servers = self.servers.clone();
        self.read_folder(dir, move |dir| {
            let shown = Filter { show_hidden: s.show_hidden, show_system: s.show_system, ..Default::default() };
            let dirs = list_location(&Location::Dir(dir.clone()), &s, &servers).map(|mut v| {
                v.retain(|e| e.is_dir && shown.accepts(e, None));
                v.sort_by(|a, b| a.key.cmp(&b.key));
                v.into_iter().map(|e| (e.display, Location::Dir(e.path))).collect()
            });
            let _ = tx.send(Msg::Below { of: dir, dirs });
            waker();
        });
    }

    /// Despliega o pliega una carpeta del Árbol (PAN-42, KEY-47).
    pub fn toggle_expand(&mut self, tab: usize, pane: usize, path: PathBuf, open: Option<bool>) {
        let key = path_key(&path);
        let p = &mut self.tabs[tab].panes[pane];
        let is_open = p.expanded.contains(&key);
        let want = open.unwrap_or(!is_open);
        if want == is_open {
            return;
        }
        if want {
            p.expanded.insert(key.clone());
            let id = p.id;
            if !p.tree_children.contains_key(&key) {
                self.load_children(id, key, path);
            } else {
                p.dirty = true;
            }
        } else {
            p.expanded.remove(&key);
            // Lo de dentro sale de la selección.
            let prefix = format!("{key}\\");
            p.selected.retain(|k| !k.starts_with(&prefix));
            if p.current.as_ref().map(|c| c.starts_with(&prefix)).unwrap_or(false) {
                p.current = Some(key);
            }
            p.dirty = true;
        }
        // PAN-42: la vigilancia sigue a lo desplegado.
        {
            let watcher = &mut self.watcher;
            let p = &mut self.tabs[tab].panes[pane];
            sync_extra_watches(watcher, p);
        }
    }

    /// Vista Columnas: elegir una carpeta en la columna `level` (0 = la del panel) abre la siguiente.
    pub fn open_column(&mut self, tab: usize, pane: usize, level: usize, path: Option<PathBuf>) {
        let p = &mut self.tabs[tab].panes[pane];
        p.columns.truncate(level);
        if let Some(path) = path {
            p.columns.push(crate::pane::Column { path: path.clone(), entries: Vec::new(), visible: Vec::new(), loading: true });
            let id = p.id;
            self.load_column(id, path);
        }
        // PAN-42: la vigilancia sigue a las columnas abiertas.
        {
            let watcher = &mut self.watcher;
            let p = &mut self.tabs[tab].panes[pane];
            sync_extra_watches(watcher, p);
        }
    }

    pub fn navigate(&mut self, tab: usize, pane: usize, loc: Location) {
        let loc = crate::servers::located(loc);
        let loc = match loc {
            // En Linux «Este equipo» es la raíz del disco, no una lista de unidades.
            Location::Computer => luna_platform::computer_root().map_or(Location::Computer, Location::Dir),
            Location::Dir(p) => Location::Dir(luna_core::entry::normalize(&p)),
            l => l,
        };
        let mut p = std::mem::replace(&mut self.tabs[tab].panes[pane], Pane::new(0, Location::Computer, 0));
        if p.loc != loc {
            p.leave();
            let old = std::mem::replace(&mut p.loc, loc);
            p.back.push(old);
            p.fwd.clear();
            p.path_edit = None;
            self.load(&mut p, false);
            self.icons.clear_queue();
        }
        self.tabs[tab].panes[pane] = p;
    }

    fn go(&mut self, loc: Location) {
        let (t, a) = (self.cur_tab, self.tabs[self.cur_tab].active);
        self.navigate(t, a, loc);
    }

    fn history(&mut self, back: bool) {
        let mut p = std::mem::replace(self.pane_mut(), Pane::new(0, Location::Computer, 0));
        let target = if back { p.back.pop() } else { p.fwd.pop() };
        if let Some(t) = target {
            p.leave();
            let child = p.loc.dir().map(|d| d.to_path_buf());
            let old = std::mem::replace(&mut p.loc, t);
            if back {
                p.fwd.push(old);
            } else {
                p.back.push(old);
            }
            self.load(&mut p, false);
            p.come_back();
            // Al volver a la carpeta superior, se marca de dónde venimos (PAN-05).
            if let Some(c) = child {
                p.pending_select = vec![c];
            }
        }
        *self.pane_mut() = p;
    }

    /// Cambia el tamaño de los iconos (en la vista de ese panel, para todos; PAN-31). Lo que se
    /// está viendo sigue a la vista: lo que hay en `at` o, sin él, lo señalado.
    fn zoom(&mut self, pane: usize, by: i32, at: Option<Pos2>) {
        let Some(icons) = self.tab().panes.get(pane).map(|p| p.mode == 0) else { return };
        let (size, top) = if icons { (&mut self.s.icon_zoom, 5) } else { (&mut self.s.list_zoom, 3) };
        let want = (*size + by as i64).clamp(0, top);
        if want == *size {
            return;
        }
        *size = want;
        let shown = self.cur_tab;
        for (t, tab) in self.tabs.iter_mut().enumerate() {
            for (i, p) in tab.panes.iter_mut().enumerate().filter(|(_, p)| (p.mode == 0) == icons) {
                p.hold(at.filter(|_| t == shown && i == pane));
            }
        }
        self.touch_settings();
    }

    pub fn refresh_pane(&mut self, tab: usize, pane: usize) {
        let mut p = std::mem::replace(&mut self.tabs[tab].panes[pane], Pane::new(0, Location::Computer, 0));
        self.load(&mut p, true);
        self.tabs[tab].panes[pane] = p;
    }

    #[cfg_attr(test, allow(dead_code))]
    pub(crate) fn refresh_all(&mut self) {
        for t in 0..self.tabs.len() {
            for i in 0..self.tabs[t].panes.len() {
                self.refresh_pane(t, i);
            }
        }
    }

    fn refresh_drives(&mut self) {
        self.drives_due = None;
        let (tx, waker) = (self.tx.clone(), self.waker.clone());
        self.pool.spawn(move || {
            let _ = tx.send(Msg::Drives(luna_platform::drives()));
            waker();
        });
    }

    // -----------------------------------------------------------------------
    // Cada fotograma

    /// Recoge los mensajes de los hilos.
    pub fn pump(&mut self, ctx: &egui::Context) {
        luna_tools::set_size_iec(self.s.size_iec);
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Listed { pane, gen, result, free } => {
                    let Some(p) = self.find_pane(pane) else { continue };
                    if p.gen != gen {
                        continue;
                    }
                    p.loading = false;
                    p.free = free;
                    match result {
                        Ok(v) => {
                            p.entries = v;
                            p.base_len = p.entries.len();
                            p.error = None;
                        }
                        // Lo leído como administrador no se puede volver a leer sin él: se deja.
                        Err(_) if p.as_admin.is_some() && p.as_admin.as_deref() == p.loc.dir() => {}
                        Err(e) => {
                            p.entries.clear();
                            p.error = Some(e);
                        }
                    }
                    p.dirty = true;
                }
                Msg::Details { pane, gen, types, counts } => {
                    let Some(p) = self.find_pane(pane) else { continue };
                    if p.gen != gen {
                        continue;
                    }
                    for (i, t) in types {
                        if let Some(e) = p.entries.get_mut(i) {
                            e.mime = t;
                        }
                    }
                    for (i, n) in counts {
                        if let Some(e) = p.entries.get_mut(i) {
                            e.size = n.max(-1);
                            e.unreadable = n == luna_core::entry::DENIED;
                        }
                    }
                    p.dirty = true;
                }
                Msg::Drives(d) => self.drives = d,
                Msg::Network(reply) => self.network_reply(reply),
                Msg::Server(m) => self.server_msg(m),
                Msg::Nearby(news) => self.nearby.news(news, &luna_platform::host_name()),
                Msg::Children { pane, key, entries } => {
                    let Some(p) = self.find_pane(pane) else { continue };
                    if p.expanded.contains(&key) || p.tree_children.contains_key(&key) {
                        p.tree_children.insert(key, entries);
                        p.dirty = true;
                    }
                }
                Msg::Column { pane, path, entries } => {
                    let Some(p) = self.find_pane(pane) else { continue };
                    if let Some(c) = p.columns.iter_mut().find(|c| c.path == path) {
                        c.entries = entries;
                        c.loading = false;
                        p.dirty = true;
                    }
                }
                Msg::Below { of, dirs } => {
                    if let Some(b) = self.below.as_mut().filter(|b| b.of == of) {
                        b.dirs = Some(dirs);
                    }
                }
                Msg::Chore { id, done } => self.chore_finished(ctx, id, done),
                Msg::Apps(ext) => self.ow_cache.borrow_mut().retain(|(kind, _), _| *kind != ext),
                Msg::Status(s) => self.set_status(s),
                Msg::System(change) => self.system_changed(change, true),
                Msg::Arrived(start) => self.arrived(ctx, start),
                Msg::Expired => {
                    self.system_changed(SystemChange::Drives, false);
                    self.reload_soon();
                }
            }
        }
        // Trabajos.
        while let Ok(ev) = self.job_rx.try_recv() {
            match ev {
                JobEvent::Conflict(q) => {
                    if self.conflicts.is_empty() {
                        self.conflict_all = false;
                    }
                    self.conflicts.push_back(q);
                }
                JobEvent::Finished(r) => self.job_finished(r),
            }
        }
        // Vigilancia (WATCH): recargar con 180 ms de calma.
        let changed = self.watcher.drain();
        self.pump_git(ctx, &changed);
        if !changed.is_empty() {
            let due = Instant::now() + Duration::from_millis(180);
            for t in &mut self.tabs {
                for p in &mut t.panes {
                    if let Some(d) = p.loc.dir() {
                        if changed.iter().any(|c| same_path(c, d)) {
                            p.reload_at = Some(due);
                        }
                    }
                }
            }
        }
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        for t in 0..self.tabs.len() {
            for i in 0..self.tabs[t].panes.len() {
                if let Some(at) = self.tabs[t].panes[i].reload_at {
                    if at <= now {
                        self.refresh_pane(t, i);
                    } else {
                        next = Some(next.map(|n: Instant| n.min(at)).unwrap_or(at));
                    }
                }
            }
        }
        if let Some(n) = next {
            ctx.request_repaint_after(n - now);
        }
        // Ordenar lo que haya cambiado.
        for t in 0..self.tabs.len() {
            for i in 0..self.tabs[t].panes.len() {
                if self.tabs[t].panes[i].dirty {
                    self.arrange(t, i);
                }
            }
        }
        self.icons.poll(ctx);
        // Aspecto del sistema (WIN32-40) y unidades: se miran cuando Windows avisa, no cada
        // poco (L16); y al volver a la ventana, por si algo ha cambiado sin aviso.
        let focused = ctx.input(|i| i.focused);
        if focused && !std::mem::replace(&mut self.focused, focused) {
            self.reload_workspaces();
            self.system_changed(SystemChange::Look, false);
            self.system_changed(SystemChange::Drives, false);
        }
        self.focused = focused;
        if let Some(at) = self.look_due {
            if at <= now {
                self.look_due = None;
                let look = luna_platform::system_look();
                let desktop_theme = crate::themes::desktop_theme();
                if look != self.look || desktop_theme != self.desktop_theme {
                    self.look = look;
                    self.desktop_theme = desktop_theme;
                    self.restyle(ctx);
                }
            } else {
                ctx.request_repaint_after(at - now);
            }
        }
        if let Some(at) = self.drives_due {
            if at <= now {
                self.refresh_drives();
            } else {
                ctx.request_repaint_after(at - now);
            }
        }
        // El plazo elegido en Ajustes vale al cerrar la ventana, por si se ha pinchado uno sin
        // querer (lo borrado no vuelve); quitarlo, en el acto (L14).
        let days = self.s.trash_days;
        if days != self.expiry_days && (days == 0 || !self.windows().any(|d| matches!(d, Dialog::Settings))) {
            self.expiry.set(days);
            self.expiry_days = days;
        }
        if !self.jobs.is_empty() || !self.chores.is_empty() {
            // Con otra ventana delante, el progreso se cuenta más despacio.
            ctx.request_repaint_after(Duration::from_millis(if focused { 100 } else { 500 }));
        }
        if let Some((_, t)) = &self.status {
            let left = Duration::from_secs(5).saturating_sub(t.elapsed());
            if left.is_zero() {
                self.status = None;
            } else {
                ctx.request_repaint_after(left);
            }
        }
    }

    /// Algo del sistema ha cambiado: se mira dentro de un momento (`settle`) o ya.
    pub(crate) fn system_changed(&mut self, change: SystemChange, settle: bool) {
        let (due, wait) = match change {
            SystemChange::Look => (&mut self.look_due, SETTLE_LOOK),
            SystemChange::Drives => (&mut self.drives_due, SETTLE_DRIVES),
        };
        *due = Some(Instant::now() + if settle { wait } else { Duration::ZERO });
    }

    pub(crate) fn desktop_appearance(&self) -> bool {
        self.s.theme == crate::themes::SYSTEM && self.desktop_theme.is_some()
    }

    pub fn restyle(&mut self, ctx: &egui::Context) {
        self.pal = Palette::new(self.look, &self.s, selected_theme(&self.s, &self.themes, self.desktop_theme.as_ref()));
        self.pal.apply(ctx, &self.s);
        let want = appearance_fonts(&self.s, self.desktop_appearance());
        if want != self.fonts_for {
            crate::fonts::install(ctx, &want.0, &want.1);
            self.fonts_for = want;
        }
    }

    /// Vuelve a leer las carpetas de temas (al abrir los ajustes, por si se añadió alguno).
    pub fn reload_themes(&mut self) {
        self.themes = crate::themes::all(&self.cfg_dir);
    }

    /// Las familias instaladas: si aún no se han buscado, se buscan en segundo plano
    /// y, mientras, devuelve `None`.
    pub fn font_families(&mut self, ctx: &egui::Context) -> Option<Arc<Vec<crate::fonts::Family>>> {
        if self.font_list.is_none() {
            if let Some(l) = crate::fonts::listed() {
                self.font_list = Some(l);
            } else if let Some(rx) = &self.font_list_rx {
                if let Ok(l) = rx.try_recv() {
                    // Otro fotograma: las listas se miden con lo del anterior.
                    ctx.request_repaint();
                    self.font_list = Some(l);
                    self.font_list_rx = None;
                }
            } else {
                let (tx, rx) = crossbeam_channel::bounded(1);
                let c = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(crate::fonts::list());
                    c.request_repaint();
                });
                self.font_list_rx = Some(rx);
            }
        }
        self.font_list.clone()
    }

    pub fn type_desc(&self, e: &Entry) -> String {
        if e.is_dir {
            return tr("Carpeta");
        }
        let ext = e.display.rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default();
        if let Some(d) = self.type_cache.borrow().get(&ext) {
            return d.clone();
        }
        let d = luna_platform::type_description(&e.display, false).unwrap_or_else(|| {
            if ext.is_empty() {
                tr("Archivo")
            } else {
                trf("Archivo %1", &[&ext.to_uppercase()])
            }
        });
        self.type_cache.borrow_mut().insert(ext, d.clone());
        d
    }

    fn arrange(&mut self, t: usize, i: usize) {
        // Sacar el panel para poder usar `self.type_desc` mientras se cambia.
        let mut p = std::mem::replace(&mut self.tabs[t].panes[i], Pane::new(0, Location::Computer, 0));
        let s = &self.s;
        // Solo lo oculto y lo de sistema: lo demás se busca en el panel «Buscar».
        let f = Filter { show_hidden: s.show_hidden, show_system: s.show_system, ..Default::default() };
        let spec = SortSpec { column: SortColumn::from_index(s.sort_column), descending: s.sort_descending, folders_first: s.folders_first };
        let group = if p.mode == 0 { GroupBy::from_index(s.group_by) } else { GroupBy::None };
        let td = |e: &Entry| self.type_desc(e);
        p.icon_layout = None;
        p.entries.truncate(p.base_len.min(p.entries.len()));
        p.measure = true;
        let spaces = self.spaces_in(&p);
        self.fill_spaces(spaces, &mut p.entries);
        for children in p.tree_children.values_mut() {
            self.fill_spaces(spaces, children);
        }
        let top = view::arrange(&p.entries, &f, &spec, group, &td);
        if p.mode == 4 && !p.expanded.is_empty() {
            // Árbol: los hijos de lo desplegado van detrás de su carpeta (PAN-39).
            let mut visible = Vec::new();
            let mut depth = Vec::new();
            #[allow(clippy::too_many_arguments)]
            fn walk(
                p: &mut Pane,
                rows: Vec<(usize, view::GroupKey)>,
                d: u8,
                visible: &mut Vec<(usize, view::GroupKey)>,
                depth: &mut Vec<u8>,
                f: &Filter,
                spec: &SortSpec,
                td: &dyn Fn(&Entry) -> String,
            ) {
                for (idx, g) in rows {
                    visible.push((idx, g));
                    depth.push(d);
                    let e = &p.entries[idx];
                    if !e.is_dir || d >= 30 {
                        continue;
                    }
                    let key = path_key(&e.path);
                    if !p.expanded.contains(&key) {
                        continue;
                    }
                    let Some(children) = p.tree_children.get(&key).cloned() else { continue };
                    let sub = view::arrange(&children, f, spec, GroupBy::None, td);
                    let offset = p.entries.len();
                    p.entries.extend(children);
                    let sub: Vec<(usize, view::GroupKey)> = sub.into_iter().map(|(j, g)| (j + offset, g)).collect();
                    walk(p, sub, d + 1, visible, depth, f, spec, td);
                }
            }
            walk(&mut p, top, 0, &mut visible, &mut depth, &f, &spec, &td);
            p.visible = visible;
            p.depth = depth;
        } else {
            p.depth = vec![0; top.len()];
            p.visible = top;
        }
        // Columnas.
        for c in &mut p.columns {
            c.visible = view::arrange(&c.entries, &f, &spec, GroupBy::None, &td).into_iter().map(|(j, _)| j).collect();
        }
        self.tabs[t].panes[i] = p;
        let p = &mut self.tabs[t].panes[i];
        p.dirty = false;
        if !p.loading {
            p.prune_selection();
        }
        // Seleccionar lo pendiente (lo recién creado, pegado, la carpeta de la que venimos…).
        if !p.pending_select.is_empty() && !p.loading {
            let want: Vec<String> = p.pending_select.iter().map(|x| path_key(x)).collect();
            let found: Vec<String> = p.visible.iter().map(|(i, _)| path_key(&p.entries[*i].path)).filter(|k| want.contains(k)).collect();
            if !found.is_empty() {
                p.selected = found.iter().cloned().collect();
                p.current = found.first().cloned();
                p.anchor = p.current.clone();
                p.scroll_to_current = true;
                p.pending_select.clear();
            }
        }
        if let Some(r) = p.pending_rename.clone() {
            if !p.loading {
                let k = path_key(&r);
                if let Some(e) = p.visible.iter().map(|(i, _)| &p.entries[*i]).find(|e| path_key(&e.path) == k) {
                    p.rename = Some(Rename { key: k.clone(), path: e.path.clone(), text: e.display.clone(), first: true });
                    p.select_only(k);
                    p.scroll_to_current = true;
                    p.pending_rename = None;
                }
            }
        }
    }

    pub fn touch_settings(&mut self) {
        self.settings_changed = Some(Instant::now());
    }

    /// Guarda los ajustes 500 ms después del último cambio (SET-02).
    pub fn after_frame(&mut self, ctx: &egui::Context) {
        if let Some(t) = self.settings_changed {
            let left = Duration::from_millis(500).saturating_sub(t.elapsed());
            if left.is_zero() {
                self.save_settings();
            } else {
                ctx.request_repaint_after(left);
            }
        }
        self.note_visit(ctx);
        self.spaces.tidy();
        let title = format!("{} — Luna", display_name(&self.pane().loc, &self.kf));
        if title != self.title {
            self.title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    /// Tras segundo y medio en una carpeta, se apunta en zoxide (JMP-06). No las de la red:
    /// mirar si siguen ahí podría tardar.
    fn note_visit(&mut self, ctx: &egui::Context) {
        if !self.zoxide {
            return;
        }
        let here = self.pane().loc.dir().filter(|d| !self.is_network(d)).map(|d| d.to_path_buf());
        if self.visit.0 != here {
            self.visit = (here, Instant::now(), false);
        }
        let (Some(dir), false) = (&self.visit.0, self.visit.2) else { return };
        let wait = Duration::from_millis(1500).saturating_sub(self.visit.1.elapsed());
        if wait.is_zero() {
            luna_integrations::zoxide::add(dir);
            self.visit.2 = true;
        } else {
            ctx.request_repaint_after(wait);
        }
    }

    /// ¿Está en la red? (Una ruta `\\equipo\…` o una unidad de red).
    pub fn is_network(&self, p: &std::path::Path) -> bool {
        is_remote_path(p) || p.to_string_lossy().starts_with(r"\\") || self.drives.iter().any(|d| d.kind == luna_platform::DriveKind::Network && p.starts_with(&d.root))
    }

    pub fn save_settings(&mut self) {
        self.settings_changed = None;
        self.s.session_tabs = self.tabs.iter().map(|t| t.panes[0].loc.uri()).collect();
        // Cada ventana es un proceso. Las listas compartidas no se escriben desde su copia: se
        // toman del fichero, donde las deja cada cambio (`change_shared_lists`), para no pisar lo
        // que hayan hecho otras ventanas (L01). Todo se hace bajo el candado.
        let _lock = ConfigLock::take(&self.cfg_dir).ok();
        let path = Settings::path(&self.cfg_dir);
        // Si no se puede leer, no se escribe por encima.
        let Ok(mut ini) = Ini::read(&path) else { return };
        self.save_session();
        self.s.take_shared_from(&Settings::from_ini(&ini));
        self.s.write_to(&mut ini);
        if ini.save(&path).is_ok() {
            self.ini = ini;
            self.saved = self.s.clone();
        }
    }

    /// Cambia las listas compartidas (destacados, etiquetas, recientes, destinos de «Mover a») sobre
    /// lo que hay en el fichero en este momento, que otra ventana pudo cambiar, y toma el resultado
    /// (L01). Si no se puede escribir, el cambio queda solo en esta ventana.
    pub fn change_shared_lists(&mut self, change: impl Fn(&mut Settings)) {
        match Settings::change_on_disk(&self.cfg_dir, &change) {
            Ok(fresh) => self.s.take_shared_from(&fresh),
            Err(_) => change(&mut self.s),
        }
    }

    /// Lo mismo con los marcadores (SID-03, L01).
    pub fn change_bookmarks<R>(&mut self, change: impl Fn(&mut Bookmarks) -> R) -> R {
        match Bookmarks::change_on_disk(&self.cfg_dir, &change) {
            Ok((fresh, r)) => {
                self.bookmarks = fresh;
                r
            }
            Err(_) => change(&mut self.bookmarks),
        }
    }

    pub(crate) fn dragged_folder(&self, path: &Path) -> bool {
        if is_remote_path(path) { self.listed_dir(path) == Some(true) } else { path.is_dir() }
    }

    /// Cada carpeta soltada en Marcadores pasa a ser un marcador, sin moverse de su sitio; los
    /// archivos se ignoran y lo que ya estaba no se repite (L06).
    fn bookmark_dropped(&mut self, paths: Vec<PathBuf>) {
        // Las de un servidor no se pueden preguntar al disco: se mira lo listado.
        let dirs: Vec<PathBuf> = paths.into_iter().filter(|p| self.dragged_folder(p)).collect();
        if dirs.is_empty() {
            self.set_status(tr("Solo se pueden marcar carpetas"));
            return;
        }
        // Que se vea: si la sección estaba oculta, vuelve.
        if !self.s.sidebar_bookmarks {
            self.s.sidebar_bookmarks = true;
            self.touch_settings();
        }
        let added = self.change_bookmarks(|b| dirs.iter().filter(|p| b.add(p)).cloned().collect::<Vec<_>>());
        if added.is_empty() {
            self.set_status(tr("Ya está en marcadores"));
            return;
        }
        let names = self.names_of(&added);
        self.set_status(trf("Añadido a marcadores: %1", &[&names]));
    }

    /// Abre una subventana; la que hubiera espera detrás y vuelve al cerrarla.
    pub fn open_dialog(&mut self, d: Dialog) {
        self.waiting.extend(self.dialog.replace(d));
    }

    /// Al cerrar una subventana, vuelve la que esperaba detrás.
    pub fn next_dialog(&mut self) {
        self.dialog = self.waiting.pop();
    }

    pub fn errors(&mut self, title: String, mut items: Vec<String>) {
        // Con miles, la ventana no podría; y los primeros ya dicen qué pasa.
        const MOST: usize = 200;
        if items.len() > MOST {
            let more = items.len() - MOST;
            items.truncate(MOST);
            items.push(trf("Y %1 más.", &[&more.to_string()]));
        }
        self.open_dialog(Dialog::Errors { title, items });
    }

    pub fn confirm(&mut self, title: String, text: String, ok: String, action: Action) {
        self.open_dialog(Dialog::Confirm { title, text, ok, action });
    }

    pub fn set_status(&mut self, s: impl Into<String>) {
        self.status = Some((s.into(), Instant::now()));
        self.status_tone = Tone::Plain;
    }

    /// Dice en verde qué se ha movido y adónde. Solo cuenta lo que ya no está donde estaba.
    fn tell_moved(&mut self, r: &ops::JobResult, dest: &Path) {
        let gone: Vec<&PathBuf> = r.spec.sources.iter().filter(|s| s.symlink_metadata().is_err()).collect();
        let to = display_name(&Location::Dir(dest.to_path_buf()), &self.kf);
        let text = match gone.as_slice() {
            // Al juntar dos carpetas puede quedar la de origen, con algo que se ha saltado.
            [] if r.pairs.is_empty() => return,
            [] => trf("%1 elementos movidos a «%2»", &[&r.pairs.len().to_string(), &to]),
            [one] => {
                // Con su nombre nuevo, si se han quedado los dos.
                let now = r.pairs.iter().find(|(a, _)| a == *one).map_or_else(|| dest.join(one.file_name().unwrap_or_default()), |(_, b)| b.clone());
                let name = shorten(&now.file_name().unwrap_or_default().to_string_lossy());
                if now.is_dir() {
                    trf("Carpeta «%1» movida a «%2»", &[&name, &to])
                } else {
                    trf("Archivo «%1» movido a «%2»", &[&name, &to])
                }
            }
            many => trf("%1 elementos movidos a «%2»", &[&many.len().to_string(), &to]),
        };
        self.set_status(text);
        self.status_tone = Tone::Good;
    }

    /// Dice en naranja qué se ha ido a la papelera.
    fn tell_trashed(&mut self, r: &ops::JobResult) {
        let text = match r.pairs.as_slice() {
            [] => return,
            [(one, _)] => {
                let name = shorten(&one.file_name().unwrap_or_default().to_string_lossy());
                if self.going_folders.contains(one) {
                    trf("Carpeta «%1» movida a la papelera", &[&name])
                } else {
                    trf("Archivo «%1» movido a la papelera", &[&name])
                }
            }
            many => trf("%1 elementos movidos a la papelera", &[&many.len().to_string()]),
        };
        self.set_status(text);
        self.status_tone = Tone::Warn;
    }

    /// Se llama antes de que el trabajo se lleve nada.
    pub(crate) fn note_folders(&mut self, spec: &JobSpec) {
        if matches!(spec.kind, JobKind::Trash) {
            self.going_folders.extend(spec.sources.iter().filter(|s| s.is_dir()).cloned());
        }
    }

    // -----------------------------------------------------------------------
    // Trabajos

    /// Lanza un trabajo; devuelve su número.
    pub fn run_job(&mut self, spec: JobSpec) -> u64 {
        if crate::servers::touches_server(&spec) {
            self.server_job(spec);
            return 0;
        }
        self.note_folders(&spec);
        let empties = matches!(spec.kind, JobKind::EmptyTrash);
        #[cfg(not(test))]
        let h = ops::start(spec, self.win_id, self.job_tx.clone(), self.waker.clone());
        // En las pruebas la papelera de verdad no se toca: vaciarla se queda «en marcha», sin
        // hilo que borre nada.
        #[cfg(test)]
        let h = if empties {
            ops::JobHandle { id: u64::MAX, cancel: Default::default(), progress: Default::default(), started: Instant::now(), owner: self.win_id }
        } else {
            ops::start(spec, self.win_id, self.job_tx.clone(), self.waker.clone())
        };
        let id = h.id;
        self.jobs.push(h);
        if empties {
            self.emptying = Some(id);
        }
        id
    }

    /// Si ya se está vaciando la papelera.
    pub(crate) fn emptying_trash(&self) -> bool {
        self.emptying.is_some_and(|id| self.jobs.iter().any(|j| j.id == id))
    }

    /// Todas las subventanas: la de ahora, las que esperan detrás y las de la barra de estado.
    pub fn windows(&mut self) -> impl Iterator<Item = &mut Dialog> {
        self.dialog.iter_mut().chain(&mut self.waiting).chain(&mut self.parked)
    }

    pub(crate) fn job_finished(&mut self, r: ops::JobResult) {
        self.finish_job(r, false);
    }

    /// Lo de después de un trabajo. `admin`: lo ha hecho el auxiliar, y eso no se apunta para
    /// deshacer.
    pub(crate) fn finish_job(&mut self, mut r: ops::JobResult, admin: bool) {
        let gone: Vec<PathBuf> = match r.spec.kind {
            JobKind::Trash | JobKind::Delete => r.pairs.iter().map(|(a, _)| a.clone()).collect(),
            _ => Vec::new(),
        };
        for d in self.windows() {
            match d {
                Dialog::Compare(w) => w.finished(&mut r),
                Dialog::Dupes(w) if !gone.is_empty() => w.search.removed(&gone),
                // Renombrado como administrador mientras se elegía carpeta.
                Dialog::Pick(p) if admin && matches!(r.spec.kind, JobKind::Rename(_)) => p.follow(&r.pairs),
                _ => {}
            }
        }
        self.record_job(&r);
        self.jobs.retain(|j| j.id != r.id);
        // Puede haber cambiado el sitio que queda en algún disco.
        self.system_changed(SystemChange::Drives, false);
        self.follow_found(&r);
        if r.spec.from_undo && !admin {
            if let Some(msg) = self.undo.finish(&r) {
                self.set_status(msg);
            }
        } else {
            if !admin {
                self.undo.push_job(&r);
            }
            match &r.spec.kind {
                JobKind::Move(dest) => self.tell_moved(&r, dest),
                JobKind::Trash => self.tell_trashed(&r),
                _ => {}
            }
        }
        for s in &r.spec.sources {
            self.going_folders.remove(s);
        }
        // Destacados y etiquetas siguen a lo movido (VIRT-15).
        let moved = matches!(r.spec.kind, JobKind::Move(_) | JobKind::MoveExact(_) | JobKind::Rename(_));
        if moved && !r.pairs.is_empty() {
            self.change_shared_lists(|s| places::follow_moves(s, &r.pairs));
            self.follow_props(&r.pairs);
        }
        self.reread_props();
        let errors: Vec<String> = r.errors.iter().filter(|e| **e != tr("Cancelado.")).cloned().collect();
        // Lo que no se ha podido por falta de permisos se puede repetir como administrador. Si no
        // ha fallado otra cosa, con la pregunta basta.
        let offer = !admin && !r.cancelled && !r.denied.is_empty() && crate::admin::handles(&r.spec.kind);
        let retry = offer.then(|| (crate::admin::only(&r.spec, &r.denied), errors.first().cloned().unwrap_or_default()));
        if !errors.is_empty() && !(offer && errors.len() <= r.denied_errors) {
            self.errors(tr("Hubo problemas"), errors);
        }
        if let Some((spec, why)) = retry {
            self.ask_admin(spec, why);
        }
        if matches!(r.spec.kind, JobKind::Copy(_) | JobKind::Move(_) | JobKind::Link(_) | JobKind::Rename(_)) || admin && matches!(r.spec.kind, JobKind::Create(_)) {
            self.select_new(r.pairs.into_iter().map(|(_, b)| b).collect());
        }
        self.reload_soon();
    }

    /// Lo encontrado en el panel «Buscar» sigue a lo que hace un trabajo (L12).
    fn follow_found(&mut self, r: &ops::JobResult) {
        let moves: Vec<(PathBuf, PathBuf)> = match r.spec.kind {
            // Lo que va a la papelera trae como destino su propio sitio.
            JobKind::Trash => r.pairs.iter().map(|(a, _)| (a.clone(), PathBuf::new())).collect(),
            JobKind::Delete | JobKind::Move(_) | JobKind::MoveExact(_) | JobKind::Rename(_) => r.pairs.clone(),
            _ => Vec::new(),
        };
        self.search.follow(&moves);
        if r.spec.from_undo || matches!(r.spec.kind, JobKind::RestoreRecycled | JobKind::RestoreOriginal) {
            let back: Vec<PathBuf> = r.pairs.iter().map(|(_, b)| b.clone()).collect();
            self.search.came_back(&back);
        }
    }

    /// Selecciona lo recién hecho en el panel activo, si está en la carpeta que enseña.
    pub fn select_new(&mut self, paths: Vec<PathBuf>) {
        let p = self.pane_mut();
        if let Some(d) = p.loc.dir().filter(|_| !paths.is_empty()) {
            if paths.iter().all(|x| x.parent().is_some_and(|pp| same_path(pp, d))) {
                p.pending_select = paths;
            }
        }
    }

    /// Vuelve a leer todos los paneles: lo virtual y la papelera no se vigilan, y en git cuenta
    /// también lo de las subcarpetas.
    pub fn reload_soon(&mut self) {
        for t in 0..self.tabs.len() {
            for i in 0..self.tabs[t].panes.len() {
                let p = &self.tabs[t].panes[i];
                // Un servidor no se relee por lo que pase aquí: solo por lo que se le hace.
                if matches!(p.loc, Location::Remote(_)) {
                    continue;
                }
                if p.loc.is_virtual() {
                    self.refresh_pane(t, i);
                } else {
                    self.tabs[t].panes[i].reload_at = Some(Instant::now() + Duration::from_millis(60));
                }
            }
        }
    }

    pub fn answer_conflict(&mut self, a: ops::Answer) {
        if let Some(q) = self.conflicts.pop_front() {
            let all = self.conflict_all;
            let _ = q.reply.send((a, all));
            if all {
                // Las demás preguntas del mismo trabajo se responden igual.
                let job = q.job;
                let rest: Vec<ConflictQuestion> = self.conflicts.drain(..).collect();
                for x in rest {
                    if x.job == job {
                        let _ = x.reply.send((a, true));
                    } else {
                        self.conflicts.push_back(x);
                    }
                }
            }
        }
        self.conflict_all = false;
    }

    // -----------------------------------------------------------------------
    // Acciones

    fn paste_dir(&self) -> Option<PathBuf> {
        match &self.pane().loc {
            // Antes de saber cuál es la carpeta de entrada no se puede pegar en ella.
            Location::Remote(r) => (!r.path.is_empty()).then(|| r.to_path()),
            loc => loc.dir().map(|d| d.to_path_buf()),
        }
    }

    /// El logo de Luna para pintarlo a `points` de lado, dibujado a los píxeles justos.
    pub fn logo_texture(&mut self, ctx: &egui::Context, points: f32) -> egui::TextureId {
        let px = (points * ctx.pixels_per_point()).round().clamp(8.0, 512.0) as u32;
        self.logo_tex
            .entry(px)
            .or_insert_with(|| ctx.load_texture(format!("luna-logo-{px}"), crate::logo::image(px), egui::TextureOptions::LINEAR))
            .id()
    }

    fn trash_selection(&mut self, permanent: bool) {
        let p = self.pane();
        let paths = p.selected_paths();
        // Nunca un disco entero.
        if paths.is_empty() || p.loc == Location::Computer {
            return;
        }
        if paths.iter().any(|p| is_remote_path(p)) {
            return self.ask_delete_remote(paths);
        }
        let in_trash = p.loc == Location::Trash;
        let name = p.selection()[0].display.clone();
        self.remove_paths(paths, &name, in_trash, permanent);
    }

    /// Lo soltado en la Papelera (L07): como «Mover a la papelera», con su pregunta y su
    /// deshacer. Nunca un disco entero.
    fn trash_dropped(&mut self, mut paths: Vec<PathBuf>) {
        paths.retain(|p| p.parent().is_some());
        if paths.iter().any(|p| is_remote_path(p)) {
            return self.ask_delete_remote(paths);
        }
        let Some(first) = paths.first() else { return };
        let name = display_name(&Location::Dir(first.clone()), &self.kf);
        self.remove_paths(paths, &name, false, false);
    }

    /// A la papelera o para siempre, preguntando antes si así está puesto. `name`: el del primero.
    fn remove_paths(&mut self, paths: Vec<PathBuf>, name: &str, in_trash: bool, permanent: bool) {
        let what = if paths.len() == 1 { format!("«{name}»") } else { trf("%1 elementos", &[&paths.len().to_string()]) };
        let forever = in_trash || permanent;
        let kind = if in_trash { JobKind::DeleteRecycled } else if permanent { JobKind::Delete } else { JobKind::Trash };
        let spec = JobSpec::new(kind, paths);
        let ask = in_trash || if permanent { self.s.confirm_delete } else { self.s.confirm_trash };
        if !ask {
            self.run_job(spec);
        } else if forever {
            let text = trf("¿Eliminar definitivamente %1? No se puede deshacer.", &[&what]);
            self.confirm(tr("Eliminar definitivamente"), text, tr("Eliminar"), Action::RunJob(JobSpecBox(spec)));
        } else {
            let text = trf("¿Mover %1 a la papelera?", &[&what]);
            self.confirm(tr("Mover a la papelera"), text, tr("Mover a la papelera"), Action::RunJob(JobSpecBox(spec)));
        }
    }

    /// ¿Es algo cifrado que no abre ninguna aplicación? Entonces abrirlo es descifrarlo (GPG-26).
    fn opens_by_decrypting(&self, e: &Entry) -> bool {
        if !self.has_gpg || !luna_integrations::gpg::is_encrypted(&e.path) {
            return false;
        }
        #[cfg(target_os = "linux")]
        let apps = self.ow_cache.borrow_mut().get_mut(&(extension(&e.path), false))
            .and_then(|load| load.get().cloned())
            .unwrap_or_else(|| luna_platform::open_with_choices(&e.path));
        #[cfg(not(target_os = "linux"))]
        let apps = self.apps_for(e, false).unwrap_or_default();
        !apps.iter().any(|a| a.default)
    }

    /// Una consulta por extensión. En Linux puede ejecutar xdg-mime y recorrer los iconos;
    /// el menú se dibuja mientras se hace la consulta.
    pub fn apps_for(&self, e: &Entry, icons: bool) -> Option<Vec<luna_platform::OpenWithApp>> {
        let read = if icons { luna_platform::open_with_apps } else { luna_platform::open_with_choices };
        let mut cache = self.ow_cache.borrow_mut();
        let entry = cache.entry((extension(&e.path), icons));
        #[cfg(target_os = "linux")]
        {
            entry.or_insert_with(|| {
                let path = e.path.clone();
                crate::chores::Load::new(&self.waker, move |_| read(&path))
            }).get().cloned()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Some(entry.or_insert_with(|| read(&e.path)).clone())
        }
    }

    /// El diálogo de Windows para elegir con qué se abre (con `change`, siempre). Al cerrarlo se
    /// vuelve a preguntar qué aplicaciones hay.
    fn pick_app(&self, path: &Path, change: bool) {
        let (tx, waker, ext) = (self.tx.clone(), self.waker.clone(), extension(path));
        luna_platform::open_with_dialog(path, change, move || {
            let _ = tx.send(Msg::Apps(ext));
            waker();
        });
    }

    /// Abre un archivo con su programa. En las pruebas solo se apunta.
    pub fn launch(&mut self, path: &Path) -> Result<(), String> {
        #[cfg(test)]
        {
            self.launched.push(path.to_path_buf());
            Ok(())
        }
        #[cfg(not(test))]
        luna_platform::open_path(path)
    }

    /// Ejecuta un programa o un guion. En las pruebas solo se apunta.
    fn run_program(&mut self, path: &Path) -> Result<(), String> {
        #[cfg(test)]
        {
            self.ran.push(path.to_path_buf());
            Ok(())
        }
        #[cfg(not(test))]
        luna_platform::run_program(path, &tr("Ha terminado. Pulsa Intro para cerrar."))
    }

    /// ¿Es carpeta? Según lo ya listado en algún panel; `None` si no está.
    fn listed_dir(&self, path: &Path) -> Option<bool> {
        let shown = self.tabs.iter().flat_map(|t| &t.panes).flat_map(|p| {
            p.entries.iter().chain(p.tree_children.values().flatten()).chain(p.columns.iter().flat_map(|c| c.entries.iter()))
        });
        shown.into_iter().find(|e| same_path(&e.path, path)).map(|e| e.is_dir)
    }

    /// Los archivos al portapapeles. Los de un servidor no los entiende Windows: va su
    /// dirección como texto, y Luna recuerda cuáles eran.
    #[cfg(not(test))]
    fn put_on_clipboard(&mut self, paths: &[PathBuf], cut: bool) -> Result<(), String> {
        self.remote_clip = None;
        if !paths.iter().any(|p| is_remote_path(p)) {
            return luna_platform::clipboard_set_files(paths, cut);
        }
        let text = paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\r\n");
        luna_platform::clipboard_set_text(&text)?;
        self.remote_clip = Some((paths.to_vec(), cut, luna_platform::clipboard_sequence()));
        Ok(())
    }

    /// ¿Hay algo que pegar?
    pub fn can_paste(&self) -> bool {
        #[cfg(test)]
        if self.copied.is_some() {
            return true;
        }
        let server = self.remote_clip.as_ref().is_some_and(|(_, _, seen)| *seen == luna_platform::clipboard_sequence());
        server || luna_platform::clipboard_has_files()
    }

    /// Con varias cosas, cada carpeta va en su pestaña.
    fn open_paths(&mut self, paths: Vec<PathBuf>, new_tab: bool) {
        let mut errors = Vec::new();
        let mut locked = Vec::new();
        let new_tab = new_tab || paths.len() > 1;
        let mut fetch = Vec::new();
        for path in paths {
            if let Some(at) = RemoteLocation::from_path(&path) {
                match self.listed_dir(&path) {
                    Some(true) if new_tab => {
                        let cur = self.cur_tab;
                        self.add_tab(Location::Remote(at));
                        self.cur_tab = cur;
                    }
                    Some(true) => return self.go(Location::Remote(at)),
                    Some(false) => fetch.push(path),
                    // Llega de fuera de lo que se ve: el servidor dirá qué es.
                    None => self.connect_server(at, new_tab),
                }
                continue;
            }
            let e = Entry::from_path(&path);
            if e.is_dir {
                if new_tab {
                    let cur = self.cur_tab;
                    self.add_tab(Location::Dir(path));
                    self.cur_tab = cur;
                } else {
                    self.go(Location::Dir(path));
                    return;
                }
            } else if self.opens_by_decrypting(&e) {
                locked.push(path);
            } else {
                // En Windows ejecutar un programa ya es abrirlo.
                let opened = if !cfg!(windows) && luna_platform::runs_on_open(&path) { self.run_program(&path) } else { self.launch(&path) };
                match opened {
                    Ok(()) => self.change_shared_lists(|s| places::add_recent(s, &path)),
                    Err(m) => errors.push(format!("{}: {m}", e.display)),
                }
            }
        }
        if !errors.is_empty() {
            self.errors(tr("No se pudo abrir"), errors);
        }
        self.open_remote(fetch, false);
        self.decrypt(locked);
    }

    fn commit_rename(&mut self) {
        let p = self.pane_mut();
        let Some(r) = p.rename.take() else { return };
        if let Some(new) = self.rename_path(r.path, &r.text) {
            self.pane_mut().pending_select = vec![new];
            let (t, a) = (self.cur_tab, self.tab().active);
            self.refresh_pane(t, a);
        }
    }

    /// Cambia el nombre, o dice por qué no; devuelve la ruta nueva si ha cambiado.
    pub(crate) fn rename_path(&mut self, path: PathBuf, name: &str) -> Option<PathBuf> {
        let old_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if is_remote_path(&path) {
            self.rename_remote(path, name);
            return None;
        }
        let new_name = name.trim().to_string();
        if new_name == old_name || new_name.is_empty() {
            return None;
        }
        if let Err(b) = luna_core::names::validate(&new_name) {
            self.errors(tr("No se pudo renombrar"), vec![b.message()]);
            return None;
        }
        match ops::rename_one(&path, &new_name) {
            Ok(Some(new)) => {
                self.renamed(path, new.clone());
                Some(new)
            }
            Ok(None) => None,
            Err(m) => {
                if !self.ask_admin_rename(&path, &new_name, &m) {
                    self.errors(tr("No se pudo renombrar"), vec![m]);
                }
                None
            }
        }
    }

    /// Algo ha cambiado de nombre: se puede deshacer, y lo que lo recuerda lo sigue.
    pub fn renamed(&mut self, old: PathBuf, new: PathBuf) {
        let (dirs, pairs) = (vec![new.is_dir()], vec![(old, new)]);
        self.change_shared_lists(|s| places::follow_moves(s, &pairs));
        self.follow_props(&pairs);
        self.search.follow(&pairs);
        let step = UndoStep { kind: UndoKind::Rename, pairs, dirs };
        self.record_operation(step.describe(), tr("Terminado"), step.pairs.clone(), Vec::new());
        self.undo.push(step);
    }

    fn create(&mut self, folder: bool) {
        if let Location::Remote(at) = &self.pane().loc {
            if !at.path.is_empty() {
                let at = at.clone();
                self.create_remote(at, folder);
            }
            return;
        }
        let Some(dir) = self.paste_dir() else { return };
        match ops::create_new(&dir, folder) {
            Ok(path) => {
                let step = UndoStep { kind: UndoKind::Create, pairs: vec![(path.clone(), path.clone())], dirs: vec![folder] };
                self.record_operation(step.describe(), tr("Terminado"), step.pairs.clone(), Vec::new());
                self.undo.push(step);
                self.pane_mut().pending_rename = Some(path);
                let (t, a) = (self.cur_tab, self.tab().active);
                self.refresh_pane(t, a);
            }
            // Si es porque no dejan, se puede hacer como administrador.
            Err(m) if luna_platform::create_denied(&dir, folder) => {
                let base = if folder { tr("Nueva carpeta") } else { tr("Archivo nuevo.txt") };
                self.ask_admin(JobSpec::new(JobKind::Create(vec![folder]), vec![dir.join(base)]), m);
            }
            Err(m) => self.errors(tr("No se pudo crear"), vec![m]),
        }
    }

    /// Lo soltado en un lugar (L07): en una carpeta se mueve o se copia; en la Papelera va a la
    /// papelera; en Destacados se destaca y en una etiqueta toma su color.
    fn drop_on(&mut self, paths: Vec<PathBuf>, to: Location, copy: bool) {
        match to {
            Location::Dir(dest) => self.drop_into(paths, dest, copy),
            Location::Remote(to) => self.drop_into(paths, to.to_path(), copy),
            Location::Trash => self.trash_dropped(paths),
            Location::Starred | Location::Tag(_) if paths.iter().any(|p| is_remote_path(p)) => {
                self.set_status(tr("Lo de un servidor no se puede destacar ni etiquetar."));
            }
            Location::Starred => {
                self.star_paths(&paths, true);
                let names = self.names_of(&paths);
                self.set_status(trf("Añadido a destacados: %1", &[&names]));
            }
            Location::Tag(n) => {
                self.tag_paths(&paths, Some(n));
                let names = self.names_of(&paths);
                self.set_status(trf("Etiqueta «%1» puesta a %2", &[&tr(places::TAG_NAMES[n as usize % 7]), &names]));
            }
            Location::Recent | Location::Computer => {}
        }
    }

    /// Cómo nombrar unas rutas en un aviso: sus nombres, o cuántas son si son muchas.
    fn names_of(&self, paths: &[PathBuf]) -> String {
        if paths.len() > 3 {
            return trf("%1 elementos", &[&paths.len().to_string()]);
        }
        paths.iter().map(|p| display_name(&crate::servers::located(Location::Dir(p.clone())), &self.kf)).collect::<Vec<_>>().join(", ")
    }

    /// Destaca o deja de destacar, y vuelve a listar Destacados si es lo que se ve.
    fn star_paths(&mut self, paths: &[PathBuf], on: bool) {
        self.change_shared_lists(|s| if on { places::star(s, paths) } else { places::unstar(s, paths) });
        if self.pane().loc == Location::Starred {
            let (t, i) = (self.cur_tab, self.tab().active);
            self.refresh_pane(t, i);
        }
    }

    /// Pone o quita una etiqueta, y vuelve a listar la etiqueta que se esté viendo.
    fn tag_paths(&mut self, paths: &[PathBuf], n: Option<u8>) {
        self.change_shared_lists(|s| places::set_tag(s, paths, n));
        if matches!(self.pane().loc, Location::Tag(_)) {
            let (t, i) = (self.cur_tab, self.tab().active);
            self.refresh_pane(t, i);
        }
    }

    /// Mover o copiar lo soltado según las teclas y la unidad (como el Explorador).
    fn drop_into(&mut self, paths: Vec<PathBuf>, dest: PathBuf, copy: bool) {
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .filter(|p| !same_path(p, &dest) && !p.parent().map(|pp| same_path(pp, &dest)).unwrap_or(false))
            .collect();
        if paths.is_empty() {
            return;
        }
        let m = luna_platform::key_mods();
        // Con un servidor de por medio: se copia, salvo con Mayús o dentro del mismo.
        if is_remote_path(&dest) || paths.iter().any(|p| is_remote_path(p)) {
            let server = |p: &Path| RemoteLocation::from_path(p).map(|r| r.server);
            let inside = server(&dest).is_some() && server(&dest) == server(&paths[0]);
            return self.transfer_remote(paths, dest, !copy && (m.shift || (inside && !m.ctrl)));
        }
        let kind = if copy {
            JobKind::Copy(dest)
        } else if m.alt || (m.ctrl && m.shift) {
            JobKind::Link(dest)
        } else if m.ctrl {
            JobKind::Copy(dest)
        } else if m.shift || luna_platform::same_volume(&paths[0], &dest) {
            JobKind::Move(dest)
        } else {
            JobKind::Copy(dest)
        };
        self.run_job(JobSpec::new(kind, paths));
    }

    /// Lo elegido va al portapapeles, para copiarlo o para moverlo.
    fn clip_files(&mut self, paths: Vec<PathBuf>, cut: bool) {
        if paths.is_empty() {
            return;
        }
        #[cfg(not(test))]
        let done = self.put_on_clipboard(&paths, cut);
        #[cfg(test)]
        let done: Result<(), String> = {
            self.copied = Some((paths.clone(), cut));
            Ok(())
        };
        match done {
            Ok(()) => {
                let keys: HashSet<String> = paths.iter().map(|p| path_key(p)).collect();
                for t in &mut self.tabs {
                    for p in &mut t.panes {
                        p.cut = if cut { keys.clone() } else { Default::default() };
                    }
                }
                self.set_status(if cut {
                    trf("%1 para mover", &[&format::item_count(paths.len() as i64)])
                } else {
                    trf("%1 copiados", &[&format::item_count(paths.len() as i64)])
                });
            }
            Err(m) => self.set_status(m),
        }
    }

    /// Los archivos del portapapeles y si se cortaron.
    fn clipboard_files(&self) -> Option<(Vec<PathBuf>, bool)> {
        #[cfg(not(test))]
        return match &self.remote_clip {
            // Lo de un servidor vale mientras nadie haya copiado otra cosa.
            Some((paths, cut, seen)) if *seen == luna_platform::clipboard_sequence() => Some((paths.clone(), *cut)),
            _ => luna_platform::clipboard_get_files(),
        };
        #[cfg(test)]
        return self.copied.clone();
    }

    /// Una operación pedida sobre lo encontrado en el panel «Buscar» (L12).
    fn on_found(&mut self, ctx: &egui::Context, request: SearchRequest) {
        use crate::search_panel::outermost;
        use SearchRequest as R;
        match request {
            R::Open(paths) => self.apply(ctx, Action::Open(paths)),
            R::Reveal(path) => self.apply(ctx, Action::ShowInFolder(path)),
            R::OpenWith(path) => self.apply(ctx, Action::OpenWith(path)),
            R::Preview(path) => self.preview_found(ctx, path),
            R::Properties(paths) => self.apply(ctx, Action::PropertiesOf(paths)),
            R::CopyPath(paths) => {
                ctx.copy_text(paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\r\n"));
                self.set_status(tr("Ruta copiada"));
            }
            R::Copy(paths) => self.clip_files(outermost(paths), false),
            R::Cut(paths) => self.clip_files(outermost(paths), true),
            R::Rename(paths) => self.ask_new_name(outermost(paths)),
            R::Trash(paths) | R::Delete(paths) if paths.is_empty() => {}
            R::Trash(paths) => {
                let paths = outermost(paths);
                let name = display_name(&Location::Dir(paths[0].clone()), &self.kf);
                self.remove_paths(paths, &name, false, false);
            }
            R::Delete(paths) => {
                let paths = outermost(paths);
                let name = display_name(&Location::Dir(paths[0].clone()), &self.kf);
                self.remove_paths(paths, &name, false, true);
            }
            R::Drag(paths) => self.drag_out(outermost(paths)),
        }
    }

    /// Se lleva esos archivos con el ratón, también fuera de Luna, hasta que se sueltan.
    #[cfg(all(windows, not(test)))]
    fn drag_out(&mut self, paths: Vec<PathBuf>) {
        if luna_platform::start_drag(&paths) == luna_platform::DragResult::Move {
            self.refresh_all();
            // Lo que otro programa se ha llevado ya no está entre lo encontrado.
            let gone: Vec<(PathBuf, PathBuf)> = paths.into_iter().filter(|p| !p.exists()).map(|p| (p, PathBuf::new())).collect();
            self.search.follow(&gone);
        }
    }

    #[cfg(all(not(windows), not(test)))]
    fn drag_out(&mut self, paths: Vec<PathBuf>) {
        self.file_drag = Some(paths);
    }

    /// En las pruebas, nada sale de la ventana: soltaría donde estuviera el ratón de verdad.
    #[cfg(test)]
    fn drag_out(&mut self, paths: Vec<PathBuf>) {
        self.dragged = paths;
    }

    /// El menú clásico de Windows de esos archivos. `pos`: en puntos de la ventana.
    #[cfg(not(test))]
    fn open_shell_menu(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, pos: Pos2) {
        let (origin, ppp) = ctx.input(|i| (i.viewport().inner_rect.map(|r| r.min).unwrap_or_default(), i.pixels_per_point));
        let at = ((origin.x + pos.x) * ppp, (origin.y + pos.y) * ppp);
        if luna_platform::show_shell_menu(&paths, (at.0 as i32, at.1 as i32)) {
            self.refresh_all();
        }
    }

    #[cfg(test)]
    fn open_shell_menu(&mut self, _ctx: &egui::Context, paths: Vec<PathBuf>, pos: Pos2) {
        self.shell_menu = Some((paths, pos));
    }

    pub fn apply(&mut self, ctx: &egui::Context, a: Action) {
        if let Some(root) = self.untrusted(&a) {
            return self.ask_trust(&root, a);
        }
        // En las pruebas no se abre ningún diálogo ni programa de Windows: solo se apunta.
        #[cfg(test)]
        if matches!(a, Action::WindowsProperties(_) | Action::WindowsSecurity(_) | Action::OpenWith(_) | Action::DefaultApp(_) | Action::OpenWithApp(..) | Action::DefaultManager(_) | Action::WinE(_)) {
            return self.asked.push(a);
        }
        // Una acción anterior ha podido cambiar de pestaña.
        self.terms.enter(self.tab().id());
        match a {
            Action::Go(loc) => self.go(loc),
            Action::GoNewTab(loc) => {
                let cur = self.cur_tab;
                self.add_tab(loc);
                self.cur_tab = cur;
            }
            Action::GoOther(loc) => {
                if self.tab().panes.len() < 2 {
                    self.toggle_split();
                } else {
                    let t = &mut self.tabs[self.cur_tab];
                    t.active = 1 - t.active;
                }
                self.go(loc);
            }
            Action::Jump => self.open_jump(),
            Action::Network(command) => self.network_command(command),
            Action::Server(command) => self.server_command(ctx, command),
            Action::Open(paths) => {
                self.terms.click = None;
                self.open_paths(paths, false)
            }
            Action::Preview => self.preview(ctx),
            Action::OpenSelected => {
                // Un doble clic no escribe el nombre en el terminal (TER-11).
                self.terms.click = None;
                let paths = self.pane().selected_paths();
                let ctrl = ctx.input(|i| i.modifiers.ctrl);
                self.open_paths(paths, ctrl);
            }
            Action::Back => self.history(true),
            Action::Forward => self.history(false),
            Action::Up => {
                let cur = self.pane().loc.clone();
                match &cur {
                    Location::Dir(p) => match p.parent() {
                        Some(parent) => {
                            let child = p.clone();
                            self.go(Location::Dir(parent.to_path_buf()));
                            let p = self.pane_mut();
                            p.come_back();
                            p.pending_select = vec![child];
                        }
                        None => self.go(Location::Computer),
                    },
                    Location::Remote(r) => match r.parent() {
                        Some(parent) => {
                            let child = r.to_path();
                            self.go(Location::Remote(parent));
                            let p = self.pane_mut();
                            p.come_back();
                            p.pending_select = vec![child];
                        }
                        None => self.go(Location::Computer),
                    },
                    Location::Computer => {}
                    _ => self.go(Location::Computer),
                }
            }
            Action::Home => {
                let h = self.kf.home.clone();
                self.go(Location::Dir(h));
            }
            Action::Refresh => {
                self.remeasure_spaces();
                self.refresh_network();
                let (t, i) = (self.cur_tab, self.tab().active);
                self.refresh_pane(t, i);
                self.refresh_drives();
            }
            Action::NewTab => {
                let loc = self.pane().loc.clone();
                self.add_tab(loc);
            }
            Action::NewWindow => {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg("--new-window").arg(&self.kf.home).spawn();
                }
            }
            Action::CloseTab(i) => {
                let i = if i == usize::MAX { self.cur_tab } else { i };
                self.close_tab(i, ctx)
            }
            Action::CloseOthers(i) => self.close_others(i),
            Action::CloseTabs(ids) => self.close_tabs(&ids),
            Action::PinTab(i) => self.pin_tab(i),
            Action::ReopenTab => self.reopen_tab(),
            Action::Palette => self.open_palette(),
            Action::SaveWorkspace => self.ask_workspace_name(),
            Action::WorkspaceName(name) => self.name_workspace(name),
            Action::KeepWorkspace(name) => self.keep_workspace(name),
            Action::OpenWorkspace(name) => self.open_workspace(name, false),
            Action::LoadWorkspace(name) => self.open_workspace(name, true),
            Action::RemoveWorkspace(name) => self.remove_workspace(&name),
            Action::SelectTab(i) => self.cur_tab = i.min(self.tabs.len() - 1),
            Action::NextTab(d) => {
                let n = self.tabs.len() as i32;
                self.cur_tab = ((self.cur_tab as i32 + d).rem_euclid(n)) as usize;
            }
            Action::Copy | Action::Cut => {
                let paths = self.pane().selected_paths();
                // Los discos de «Este equipo» no se llevan enteros a ningún sitio.
                if !matches!(self.pane().loc, Location::Trash | Location::Computer) {
                    self.clip_files(paths, matches!(a, Action::Cut));
                }
            }
            Action::Paste(dest) => {
                let Some(dest) = dest.or_else(|| self.paste_dir()) else { return };
                if let Some((paths, cut)) = self.clipboard_files() {
                    if paths.is_empty() {
                        return;
                    }
                    let kind = if cut { JobKind::Move(dest) } else { JobKind::Copy(dest) };
                    self.run_job(JobSpec::new(kind, paths));
                    if cut {
                        #[cfg(not(test))]
                        luna_platform::clipboard_clear();
                        #[cfg(test)]
                        {
                            self.copied = None;
                        }
                        for t in &mut self.tabs {
                            for p in &mut t.panes {
                                p.cut.clear();
                            }
                        }
                    }
                } else {
                    self.set_status(tr("No hay archivos para pegar."));
                }
            }
            Action::CopyPath => {
                let p = self.pane();
                let mut paths: Vec<String> = p.selected_paths().iter().map(|x| x.to_string_lossy().into_owned()).collect();
                if paths.is_empty() {
                    if let Some(d) = p.loc.dir() {
                        paths.push(d.to_string_lossy().into_owned());
                    }
                }
                if !paths.is_empty() {
                    ctx.copy_text(paths.join("\r\n"));
                    self.set_status(tr("Ruta copiada"));
                }
            }
            Action::CopyFolderPath => {
                if let Some(d) = self.paste_dir() {
                    ctx.copy_text(d.to_string_lossy().into_owned());
                    self.set_status(tr("Ruta copiada"));
                }
            }
            Action::Trash => self.trash_selection(false),
            Action::Delete => self.trash_selection(true),
            Action::StartRename => {
                if matches!(self.pane().loc, Location::Trash | Location::Computer) {
                    return;
                }
                if matches!(self.pane().loc, Location::Remote(_)) && self.pane().selected_paths().len() > 1 {
                    return self.set_status(tr("En un servidor se renombra de uno en uno."));
                }
                // Con varias cosas, en lote (REN-01).
                let paths = self.pane().selected_paths();
                if paths.len() > 1 {
                    return self.open_batch(paths);
                }
                let p = self.pane_mut();
                let sel = p.selection();
                if let Some(e) = sel.first() {
                    let (k, path, text) = (path_key(&e.path), e.path.clone(), e.display.clone());
                    p.rename = Some(Rename { key: k.clone(), path, text, first: true });
                    p.current = Some(k);
                    p.scroll_to_current = true;
                }
            }
            Action::CommitRename => self.commit_rename(),
            Action::CancelRename => self.pane_mut().rename = None,
            Action::NewFolder => self.create(true),
            Action::NewFile => self.create(false),
            Action::Undo | Action::Redo => {
                let dir = if matches!(a, Action::Undo) { Direction::Undo } else { Direction::Redo };
                match self.undo.begin(dir) {
                    Some(mut spec) => {
                        spec.from_undo = true;
                        self.run_job(spec);
                    }
                    None => self.set_status(if dir == Direction::Undo { tr("Nada que deshacer") } else { tr("Nada que rehacer") }),
                }
            }
            Action::SetView(m) => {
                let p = self.pane_mut();
                p.hold(None);
                // Lo elegido, a la vista también en la nueva (PAN-15).
                p.scroll_to_current = !p.selected.is_empty();
                p.mode = m;
                p.dirty = true;
                self.s.view_mode = m;
                self.touch_settings();
            }
            Action::Zoom(d) => self.zoom(self.tab().active, d, None),
            Action::ZoomAt(i, d, at) => self.zoom(i, d, Some(at)),
            Action::ContextMenu => {
                let p = self.pane_mut();
                // El de las flechas, si está elegido; si no, el primero que lo esté.
                let of = p.current.clone().filter(|k| p.selected.contains(k)).or_else(|| p.selection().first().map(|e| path_key(&e.path)));
                if of.is_some() {
                    p.current = of.clone();
                    p.scroll_to_current = true;
                }
                self.key_menu = Some(KeyMenu { pane: p.id, of, shown: false, since: Instant::now() });
            }
            Action::ToggleHidden => {
                self.s.show_hidden = !self.s.show_hidden;
                self.mark_all_dirty();
                self.touch_settings();
                self.set_status(if self.s.show_hidden { tr("Se muestran los archivos ocultos") } else { tr("Archivos ocultos escondidos") });
            }
            Action::ToggleSpaces => {
                self.toggle_spaces();
                self.mark_all_dirty();
            }
            Action::ToggleSidebar => {
                self.s.sidebar_visible = !self.s.sidebar_visible;
                self.touch_settings();
            }
            Action::ToggleSplit => self.toggle_split(),
            Action::FocusOtherPane => {
                self.search.focused = false;
                let t = &mut self.tabs[self.cur_tab];
                if t.panes.len() > 1 {
                    t.active = 1 - t.active;
                }
            }
            Action::FocusPane(i) => {
                self.search.focused = false;
                let t = &mut self.tabs[self.cur_tab];
                t.active = i.min(t.panes.len() - 1);
            }
            Action::Sort(c) => {
                if self.s.sort_column == c as i64 {
                    self.s.sort_descending = !self.s.sort_descending;
                } else {
                    self.s.sort_column = c as i64;
                    self.s.sort_descending = matches!(c, SortColumn::Size | SortColumn::Modified);
                }
                self.mark_all_dirty();
                self.touch_settings();
            }
            Action::SortBy(c) => {
                self.s.sort_column = c as i64;
                self.mark_all_dirty();
                self.touch_settings();
            }
            Action::SortDescending(on) => {
                self.s.sort_descending = on;
                self.mark_all_dirty();
                self.touch_settings();
            }
            Action::FoldersFirst(on) => {
                self.s.folders_first = on;
                self.mark_all_dirty();
                self.touch_settings();
            }
            Action::SetGroup(g) => {
                self.s.group_by = g;
                self.mark_all_dirty();
                self.touch_settings();
            }
            Action::Properties => {
                let p = self.pane();
                let mut paths = p.selected_paths();
                if paths.is_empty() {
                    if let Some(d) = p.loc.dir() {
                        paths.push(d.to_path_buf());
                    }
                }
                if paths.iter().any(|p| is_remote_path(p)) {
                    return self.set_status(tr("Las propiedades de lo que está en un servidor aún no se ven."));
                }
                self.open_props(ctx, paths);
            }
            Action::PropertiesOf(paths) => self.open_props(ctx, paths),
            Action::WindowsProperties(paths) => {
                if let Some(p) = paths.first() {
                    luna_platform::show_properties(p);
                }
            }
            Action::WindowsSecurity(p) => luna_platform::show_security(&p),
            Action::DefaultManager(on) => self.change_default(|| luna_platform::default_manager::set_default_manager(on, &tr("Abrir en Luna"))),
            Action::WinE(on) => self.change_default(|| luna_platform::default_manager::set_win_e(on)),
            Action::OpenWith(p) => self.pick_app(&p, false),
            Action::DefaultApp(p) => self.pick_app(&p, true),
            Action::RunAsAdmin(p) => {
                if let Err(m) = luna_platform::run_as_admin(&p) {
                    self.set_status(m);
                }
            }
            Action::ExternalTerminal(dir) => {
                let Some(dir) = dir.or_else(|| self.paste_dir()) else { return };
                // El de un servidor es un `ssh` en la consola de Windows.
                let opened = match RemoteLocation::from_path(&dir) {
                    Some(at) if self.has_ssh_terminal(&dir) => return self.external_ssh(at),
                    Some(_) => Err(tr("Por FTP no hay terminal: solo por SSH.")),
                    None => luna_platform::open_terminal(&dir, &self.s.terminal_command),
                };
                if let Err(m) = opened {
                    self.errors(tr("No se pudo abrir el terminal"), vec![m]);
                }
            }
            Action::ToggleTerminal => {
                if self.terms.open {
                    self.terms.hide();
                } else {
                    self.show_terminal(None);
                }
            }
            Action::TerminalHere(dir) => self.show_terminal(Some(dir)),
            Action::TermClick(path) => {
                if self.terms.shown().is_some() {
                    self.terms.click = Some((path, Instant::now()));
                }
            }
            Action::Star(on) => {
                let paths = self.pane().selected_paths();
                if paths.iter().any(|p| is_remote_path(p)) {
                    return self.set_status(tr("Lo de un servidor no se puede destacar ni etiquetar."));
                }
                self.star_paths(&paths, on);
            }
            Action::Tag(n) => {
                let paths = self.pane().selected_paths();
                if paths.iter().any(|p| is_remote_path(p)) {
                    return self.set_status(tr("Lo de un servidor no se puede destacar ni etiquetar."));
                }
                self.tag_paths(&paths, n);
            }
            Action::AddBookmark(p) => {
                if self.change_bookmarks(|b| b.add(&p)) {
                    let name = display_name(&crate::servers::located(Location::Dir(p.clone())), &self.kf);
                    self.set_status(trf("Añadido a marcadores: %1", &[&name]));
                }
            }
            Action::RemoveBookmark(p) => self.change_bookmarks(|b| b.remove(&p)),
            Action::RenameBookmark(p) => self.ask_bookmark_name(p),
            Action::BookmarkName(p, name) => self.change_bookmarks(|b| b.rename(&p, &name)),
            Action::MoveBookmark { path, before } => self.change_bookmarks(|b| b.reorder(&path, before.as_deref())),
            Action::Section(sec) => {
                let shown = match sec {
                    Section::Places => &mut self.s.sidebar_places,
                    Section::Bookmarks => &mut self.s.sidebar_bookmarks,
                    Section::Devices => &mut self.s.sidebar_devices,
                };
                *shown = !*shown;
                self.touch_settings();
            }
            Action::Restore => {
                let paths = self.pane().selected_paths();
                if !paths.is_empty() {
                    self.run_job(JobSpec::new(JobKind::RestoreRecycled, paths));
                }
            }
            Action::EmptyTrash => {
                let text = tr("¿Eliminar definitivamente todo lo que hay en la papelera? No se puede deshacer.");
                self.confirm(tr("Vaciar la papelera"), text, tr("Vaciar"), Action::RunJob(JobSpecBox(JobSpec::new(JobKind::EmptyTrash, Vec::new()))));
            }
            Action::DeleteFromTrash => self.trash_selection(true),
            Action::Settings => {
                self.accent_edit = self.s.accent.clone();
                self.reload_themes();
                self.theme_drop = false;
                self.font_pick = None;
                self.open_dialog(Dialog::Settings);
            }
            Action::HeaderMenu(at) => self.header_menu = Some((at, false)),
            Action::HeaderSettings => {
                (self.settings_tab, self.settings_sub) = (1, 3);
                self.settings_query.clear();
                self.apply(ctx, Action::Settings);
            }
            Action::About => self.open_dialog(Dialog::About),
            Action::Shortcuts => self.open_dialog(Dialog::Shortcuts),
            Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Action::SelectAll => self.pane_mut().select_all(),
            Action::InvertSelection => self.pane_mut().invert_selection(),
            Action::Drop { paths, to } => self.drop_on(paths, to, false),
            Action::DropCopy { paths, to } => self.drop_on(paths, to, true),
            Action::DropOnBookmarks(paths) => self.bookmark_dropped(paths),
            Action::Transfer { moving, dest } => self.transfer(moving, dest),
            Action::TransferPaths { moving, paths, dest } => self.transfer_paths(moving, paths, dest),
            Action::PickDest(moving) => self.pick_dest(moving),
            Action::MakeLink => {
                let paths = self.pane().selected_paths();
                if let (Some(dir), false) = (self.paste_dir(), paths.is_empty()) {
                    self.run_job(JobSpec::new(JobKind::Link(dir), paths));
                }
            }
            Action::DragOut => {
                let paths = self.pane().selected_paths();
                if !paths.is_empty() && self.pane().loc != Location::Trash {
                    // Lo de un servidor no está en el disco: se arrastra solo dentro de Luna.
                    if paths.iter().any(|p| is_remote_path(p)) {
                        self.file_drag = Some(paths);
                        return;
                    }
                    self.drag_out(paths);
                }
            }
            Action::OperationHistory => {
                self.s.sidebar_visible = true;
                self.side_tab = 2;
                self.touch_settings();
            }
            Action::BrowseGit => self.browse_git(ctx),
            Action::SidebarSearch => {
                self.s.sidebar_visible = true;
                self.side_tab = 1;
                self.search.focus = true;
            }
            Action::Found(request) => self.on_found(ctx, request),
            Action::RenameTo(path, name) => {
                if self.rename_path(path, &name).is_some() {
                    self.reload_soon();
                }
            }
            Action::ShellMenu(paths, pos) => self.open_shell_menu(ctx, paths, pos),
            Action::OpenWithApp(paths, id) => {
                if let Err(m) = luna_platform::open_with_app(&paths, &id) {
                    self.errors(tr("No se pudo abrir"), vec![m]);
                }
            }
            Action::Ask { title, text, ok, then } => self.confirm(title, text, ok, *then),
            Action::Git(req) => self.run_git(req),
            Action::GitWindow(w) => self.open_git(w),
            Action::NewBranch(root) => self.ask_branch(root),
            Action::LazyGit(dir) => luna_integrations::git::launch_lazygit(&dir),
            Action::Trust(root, then) => self.trust_repo(ctx, &root, then.map(|a| *a)),
            Action::Pack => self.open_pack(),
            Action::Elevate(JobSpecBox(spec)) => self.run_admin(spec),
            Action::AdminDone(JobSpecBox(spec), report) => self.admin_done(spec, *report),
            Action::ListAsAdmin(dir) => self.list_as_admin(dir),
            Action::AdminListed(report) => self.admin_listed(*report),
            Action::Extract(paths) => self.extract(paths, None),
            Action::PickExtract(paths) => self.pick_extract(paths),
            Action::ExtractInto(paths, dir) => self.extract(paths, Some(dir)),
            Action::Images(what, paths) => self.edit_images(what, paths),
            Action::RunOwn(a) => self.run_own(&a),
            Action::OwnFolder => {
                let dir = luna_tools::actions::ensure_dir(&self.cfg_dir);
                self.go(Location::Dir(dir));
            }
            Action::Encrypt => self.open_crypt(),
            Action::Decrypt(paths) => self.decrypt(paths),
            Action::PickKey => self.pick_key(),
            Action::ImportKey(file) => self.import_key(file),
            Action::NewKey => self.open_new_key(),
            Action::KeyManager => {
                if let Some(Err(why)) = luna_integrations::gpg::key_manager().map(luna_platform::open_path) {
                    self.set_status(why);
                }
            }
            Action::Dupes(roots) => self.open_dupes(roots),
            Action::Compare(a, b) => self.open_compare(a, b),
            Action::Unpark(i) => {
                if i < self.parked.len() {
                    let d = self.parked.remove(i);
                    self.open_dialog(d);
                }
            }
            Action::DropParked(i) => {
                if i < self.parked.len() {
                    self.parked.remove(i);
                }
            }
            Action::Eject(root) => match luna_platform::eject_drive(&root) {
                Ok(()) => {
                    self.set_status(trf("Ya se puede quitar %1", &[&root.to_string_lossy()]));
                    if self.pane().loc.dir().map(|d| d.starts_with(&root)).unwrap_or(false) {
                        self.apply(ctx, Action::Go(Location::Computer));
                    }
                }
                Err(m) => self.errors(tr("No se pudo expulsar"), vec![m]),
            },
            Action::EditPath => {
                let p = self.pane_mut();
                p.path_edit = Some(p.loc.dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_else(|| p.loc.uri()));
                p.path_focus = true;
            }
            Action::ShowInFolder(path) => {
                if let Some(parent) = path.parent() {
                    self.go(Location::Dir(parent.to_path_buf()));
                    let p = self.pane_mut();
                    p.pending_select = vec![path];
                    // Si ya se veía esa carpeta, no se recarga: reordena para elegir el fichero.
                    p.dirty = true;
                }
            }
            Action::Confirmed(inner) => self.apply(ctx, *inner),
            Action::RunJob(JobSpecBox(spec)) => {
                self.run_job(spec);
            }
            Action::ToggleExpand(i, path, open) => {
                let t = self.cur_tab;
                if i < self.tabs[t].panes.len() {
                    self.toggle_expand(t, i, path, open);
                }
            }
            Action::OpenColumn(i, level, path) => {
                let t = self.cur_tab;
                if i < self.tabs[t].panes.len() {
                    self.open_column(t, i, level, path);
                }
            }
        }
    }

    fn mark_all_dirty(&mut self) {
        for t in &mut self.tabs {
            for p in &mut t.panes {
                p.dirty = true;
            }
        }
    }

    pub fn handle_drop_files(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if files.is_empty() {
            return;
        }
        // Mientras se arrastra no llegan los movimientos del ratón: se le pregunta a Windows.
        #[cfg(not(test))]
        let cursor = {
            let ppp = ctx.pixels_per_point();
            luna_platform::cursor_client_pos().map(|(x, y)| Pos2::new(x / ppp, y / ppp))
        };
        // En las pruebas no hay ventana (y el ratón de verdad no pinta nada).
        #[cfg(test)]
        let cursor: Option<Pos2> = None;
        let pos = cursor.or_else(|| ctx.input(|i| i.pointer.latest_pos()));
        if let Some(pos) = pos {
            self.drop_at(ctx, acts, files, pos, false);
        }
    }

    pub(crate) fn drop_at(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>, files: Vec<PathBuf>, pos: Pos2, copy: bool) {
        if files.is_empty() || crate::widgets::covered(ctx, pos) || self.dialog.is_some() || !self.conflicts.is_empty() {
            return;
        }
        // Sobre el terminal: escribe las rutas completas entrecomilladas (TER-12); nunca mueve.
        if self.terms.open && self.terms.rect.contains(pos) {
            self.terms.drop_files(&files);
            return;
        }
        let bookmark_folder = self.bookmark_section.is_some_and(|r| r.contains(pos))
            && files.iter().any(|p| self.dragged_folder(p));
        if bookmark_folder || self.bookmark_zones.iter().any(|r| r.contains(pos)) {
            acts.push(Action::DropOnBookmarks(files));
            return;
        }
        // La zona más pequeña que contiene el punto (un elemento gana a su panel).
        let zone = self
            .drop_zones
            .iter()
            .filter(|z| z.rect.contains(pos))
            .min_by(|a, b| a.rect.area().partial_cmp(&b.rect.area()).unwrap_or(std::cmp::Ordering::Equal));
        if let Some(z) = zone {
            let to = z.to.clone();
            acts.push(if copy { Action::DropCopy { paths: files, to } } else { Action::Drop { paths: files, to } });
        }
    }

    pub fn on_close(&mut self) {
        self.save_settings();
        // Lista de accesos directos del icono (WIN32-30); no en pruebas con ajustes aparte.
        if std::env::var_os("LUNA_CONFIG_DIR").is_none() {
            let folders: Vec<PathBuf> = places::recent_paths(&self.s).into_iter().filter(|p| p.is_dir()).take(10).collect();
            luna_platform::update_jump_list(&folders);
        }
        for q in self.conflicts.drain(..) {
            let _ = q.reply.send((ops::Answer::Cancel, true));
        }
        self.stop_work();
    }

    /// Cancela lo que está en marcha y le da un momento para quitar lo que tenga a medias.
    pub fn stop_work(&mut self) {
        for j in &self.jobs {
            j.cancel.cancel();
        }
        self.chores.iter().for_each(|c| c.cancel());
        let end = Instant::now() + Duration::from_secs(3);
        while !self.jobs.is_empty() {
            match self.job_rx.recv_deadline(end) {
                Ok(JobEvent::Finished(r)) => self.jobs.retain(|j| j.id != r.id),
                Ok(JobEvent::Conflict(q)) => drop(q.reply.send((ops::Answer::Cancel, true))),
                Err(_) => break,
            }
        }
        while !self.chores.is_empty() {
            match self.rx.recv_deadline(end) {
                Ok(Msg::Chore { id, .. }) => self.chores.retain(|c| c.id != id),
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }

    /// Lo que está en marcha, para la barra de estado.
    pub fn job_progress(&self) -> Vec<(u64, ops::Progress, Cancel)> {
        let jobs = self.jobs.iter().filter_map(|j| {
            let p = j.progress.lock().ok()?;
            crate::transfers::visible(&p, j.started.elapsed()).then(|| (j.id, p.clone(), j.cancel.clone()))
        });
        jobs.chain(self.chores.iter().filter_map(|c| c.progress())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::Column;

    /// PAN-42: lo desplegado (también anidado) y las columnas se vigilan; lo que se pliega, se deja.
    #[test]
    fn pan_42_lo_desplegado_y_las_columnas_se_vigilan() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("raiz");
        let sub = root.join("sub");
        let deep = sub.join("deep");
        let col = root.join("col");
        let stale = tmp.path().join("vieja");
        for d in [&deep, &col, &stale] {
            std::fs::create_dir_all(d).unwrap();
        }
        let mut p = Pane::new(1, Location::Dir(root.clone()), 0);
        p.entries = vec![Entry::from_path(&sub)];
        p.tree_children.insert(path_key(&sub), vec![Entry::from_path(&deep)]);
        p.expanded = [path_key(&sub), path_key(&deep)].into_iter().collect();
        p.columns = vec![Column { path: col.clone(), entries: Vec::new(), visible: Vec::new(), loading: false }];
        p.watched_extra = vec![stale.clone()];

        let mut watcher = DirWatcher::new(Arc::new(|| {}));
        sync_extra_watches(&mut watcher, &mut p);
        let got: HashSet<String> = p.watched_extra.iter().map(|x| path_key(x)).collect();
        assert_eq!(got, [path_key(&sub), path_key(&deep), path_key(&col)].into_iter().collect::<HashSet<_>>());

        // Al plegar `deep`, deja de vigilarse; la carpeta del panel nunca está de más.
        p.expanded.remove(&path_key(&deep));
        sync_extra_watches(&mut watcher, &mut p);
        assert!(!p.watched_extra.iter().any(|x| same_path(x, &deep)));
        assert!(!p.watched_extra.iter().any(|x| same_path(x, &root)));
    }
}
