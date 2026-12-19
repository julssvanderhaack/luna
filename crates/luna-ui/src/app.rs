//! The window, laid out as Luna's (WIN-02): header, the folder beside the
//! sidebar, and the status bar.

use crate::icons::Icons;
use crate::look::{self, alpha, c};
use crate::{draw, fonts, lineicons};
use egui::epaint::text::VariationCoords;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{pos2, vec2, Align, Align2, Color32, FontFamily, FontId, Galley, Key, Painter, Pos2, Rect, Response, RichText, Sense, Stroke};
use luna_core::filter::Filter;
use luna_core::format::{self, DateStyle};
use luna_core::i18n::tr;
use luna_core::jobs::{self, Answer, Choice, Conflict, Control, Kind, Outcome, Request};
use luna_core::ops::{self, OpError};
use luna_core::select::Selection;
use luna_core::settings::Ini;
use luna_core::sort::{self, Column, NameOrder, Order};
use luna_core::theme::{self, Family};
use luna_core::undo::{History, Step};
use luna_core::{kind, Entry, Lang, Theme};
use luna_platform::watch::Watcher;
use luna_platform::{Bookmark, Disk, Place, PlaceKind};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use ui_search::Restored as _;

/// The interface text: 9 pt, what Luna 1.5.1 shows where the desktop names
/// no font (THM-17). The sidebar's is one point less (SID-15).
/// The usual size of the interface's text, in px, and of the sidebar's;
/// the desktop's font can make them bigger or smaller (THM-17, THM-21).
const TEXT: f32 = 12.0;
const SIDE_TEXT: f32 = 10.67;
/// `view/iconZoom` and `view/listZoom` (PAN-31).
const ICON_SIZES: [f32; 6] = [32.0, 48.0, 64.0, 96.0, 128.0, 192.0];
const LIST_ICON_SIZES: [f32; 4] = [16.0, 22.0, 32.0, 48.0];

/// `view/mode` (PAN-30).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum View {
    Icons,
    Compact,
    List,
    Detailed,
    Tree,
    Columns,
}

impl View {
    fn from_setting(v: i64) -> View {
        match v {
            0 => View::Icons,
            1 => View::Compact,
            3 => View::Detailed,
            4 => View::Tree,
            5 => View::Columns,
            _ => View::List,
        }
    }

    fn setting(self) -> i64 {
        match self {
            View::Icons => 0,
            View::Compact => 1,
            View::List => 2,
            View::Detailed => 3,
            View::Tree => 4,
            View::Columns => 5,
        }
    }

    /// The name of its drawing.
    fn icon(self) -> &'static str {
        match self {
            View::Icons => "icons",
            View::Compact => "compact",
            View::List => "list",
            View::Detailed => "details",
            View::Tree => "tree",
            View::Columns => "columns",
        }
    }
}

/// The six views of Luna, in the order of the menu: drawing, name, and which
/// of them exists here.
const VIEWS: [(&str, &str, Option<View>); 6] = [
    ("icons", "Iconos", Some(View::Icons)),
    ("compact", "Compacta", Some(View::Compact)),
    ("list", "Lista", Some(View::List)),
    ("details", "Lista detallada", Some(View::Detailed)),
    ("tree", "Árbol", Some(View::Tree)),
    ("columns", "Columnas", Some(View::Columns)),
];

/// The columns of the list views (PAN-39).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Col {
    Name,
    Size,
    Type,
    Modified,
    Perms,
    Owner,
}

impl Col {
    fn title(self) -> &'static str {
        match self {
            Col::Name => "Nombre",
            Col::Size => "Tamaño",
            Col::Type => "Tipo",
            Col::Modified => "Modificado",
            Col::Perms => "Permisos",
            Col::Owner => "Propietario",
        }
    }

    fn width(self) -> f32 {
        match self {
            Col::Name => 0.0,
            Col::Size => 130.0,
            Col::Type => 150.0,
            Col::Modified => 140.0,
            Col::Perms => 110.0,
            Col::Owner => 100.0,
        }
    }

    /// What a click on its title sorts by (PAN-41).
    fn sorts(self) -> Option<Column> {
        Some(match self {
            Col::Name => Column::Name,
            Col::Size => Column::Size,
            Col::Type => Column::Type,
            Col::Modified => Column::Modified,
            Col::Perms => Column::Permissions,
            Col::Owner => Column::Owner,
        })
    }
}

/// PAN-39: the widths and the order the user gave the columns by hand. Not
/// kept from one run to the next.
#[derive(Clone, Debug, Default)]
struct ColLayout {
    widths: Vec<(Col, f32)>,
    /// The columns after the name, in the order asked for; empty = as they come.
    order: Vec<Col>,
    /// The size of the views' text against the usual one: the widths a
    /// column has before the user gives it one grow with the letters
    /// (THM-22). 0 counts as 1.
    scale: f32,
}

impl ColLayout {
    const ALL: [Col; 5] = [Col::Size, Col::Type, Col::Modified, Col::Perms, Col::Owner];

    fn width(&self, col: Col) -> f32 {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        self.widths.iter().find(|(c, _)| *c == col).map_or(col.width() * scale, |(_, w)| *w)
    }

    /// The separator at the left of `col` dragged `by` pixels to the left:
    /// the column grows and the name gives the room (`name_w` is what it has).
    fn resize(&mut self, col: Col, by: f32, name_w: f32) {
        let now = self.width(col);
        let width = (now + by).clamp(40.0, (now + (name_w - 60.0).max(0.0)).max(40.0));
        self.widths.retain(|(c, _)| *c != col);
        self.widths.push((col, width));
    }

    /// `col` changes places with the column shown before it (−1) or after it (1).
    fn shift(&mut self, shown: &[Col], col: Col, by: i32) {
        let Some(at) = shown.iter().position(|c| *c == col) else { return };
        let Some(other) = at.checked_add_signed(by as isize).and_then(|k| shown.get(k)) else {
            return;
        };
        if self.order.is_empty() {
            self.order = Self::ALL.to_vec();
        }
        let place = |order: &[Col], c: Col| order.iter().position(|o| *o == c);
        if let (Some(a), Some(b)) = (place(&self.order, col), place(&self.order, *other)) {
            self.order.swap(a, b);
        }
    }
}

/// PAN-40: which columns fit in `full` pixels, with their left edge and width.
/// The name takes what is left and never gets under 200 px while another
/// column can go.
fn columns(detailed: bool, full: f32, layout: &ColLayout) -> Vec<(Col, f32, f32)> {
    let mut cols: Vec<Col> = if detailed {
        vec![Col::Size, Col::Type, Col::Modified, Col::Perms, Col::Owner]
    } else {
        vec![Col::Size, Col::Modified]
    };
    if !cfg!(unix) {
        cols.retain(|c| !matches!(c, Col::Perms | Col::Owner));
    }
    if !layout.order.is_empty() {
        cols.sort_by_key(|c| layout.order.iter().position(|o| o == c).unwrap_or(usize::MAX));
    }
    let hide: &[Col] = if detailed {
        &[Col::Owner, Col::Perms, Col::Type, Col::Modified, Col::Size]
    } else {
        &[Col::Modified, Col::Size]
    };
    for h in hide {
        if full - cols.iter().map(|c| layout.width(*c)).sum::<f32>() >= 200.0 {
            break;
        }
        cols.retain(|c| c != h);
    }
    let name_w = (full - cols.iter().map(|c| layout.width(*c)).sum::<f32>()).max(60.0);
    let mut out = vec![(Col::Name, 0.0, name_w)];
    let mut x = name_w;
    for col in cols {
        out.push((col, x, layout.width(col)));
        x += layout.width(col);
    }
    out
}

/// How a text is written.
#[derive(Clone, Copy, Default)]
struct Face {
    bold: bool,
    italic: bool,
    mono: bool,
}

const PLAIN: Face = Face {
    bold: false,
    italic: false,
    mono: false,
};
const BOLD: Face = Face {
    bold: true,
    italic: false,
    mono: false,
};

/// What the listing thread sends back, with the number of the request it answers.
enum Msg {
    Listed {
        generation: u64,
        path: PathBuf,
        result: Result<Vec<Entry>, String>,
        took: Duration,
    },
    /// How many items each folder of the listing has (MOD-30); they come later.
    Counted { generation: u64, counts: Vec<(PathBuf, u64)> },
    /// MOD-08, step 2: the content of the files with no extension told their type.
    Typed { generation: u64 },
    /// The watcher saw something change in the folder (MOD-22).
    Changed,
    /// MOD-21: what a folder under the panel's holds, for the tree and the
    /// columns.
    Sub {
        generation: u64,
        path: PathBuf,
        result: Result<Vec<Entry>, String>,
    },
}

/// What a click, a menu or a key asks for. They are done together once the
/// frame is drawn, when the list of items is back in its place.
enum Act {
    /// A double click on this item.
    Open(Entry),
    OpenSelected,
    TrashSelected,
    CopyPaths,
    Rename,
    RenameTo {
        path: PathBuf,
        name: String,
    },
    NewFolder,
    NewFile,
    SelectAll,
    Invert,
    Reload,
    Copy,
    Cut,
    Paste,
    DeleteForGood,
    Undo,
    Redo,
    Link,
    /// Into the one folder that is selected.
    PasteInto,
    /// KEY-41: the selection opens, its folders in tabs of their own.
    OpenInTabs,
    /// KEY-61: a folder in a tab in the background.
    NewTab(PathBuf),
    /// WIN-56.
    OpenInOther(PathBuf),
    /// PAN-43: the item of a column that was clicked.
    Choose(PathBuf),
    /// PAN-18, PAN-42: a folder of the tree opens or closes in its place.
    Unfold(PathBuf),
    UiOpen(ui_open::Act),
    UiPlaces(ui_places::Act),
    UiSearch(ui_search::Act),
    UiMedia(ui_media::Act),
    UiTools(ui_tools::Act),
    UiTerm(ui_term::Act),
    UiRemote(ui_remote::Act),
    UiAdmin(ui_admin::Act),
}

/// What a job is for, which decides where its result is recorded.
enum Purpose {
    /// Something the user did: it can be undone.
    Plain,
    /// Taking a step back, or doing it again; `what` describes the step.
    Undo {
        what: String,
    },
    Redo {
        what: String,
    },
    /// OPS-71: it touched an administrator's folder, and is not undone.
    Admin,
}

/// Stands in for the system's trash in the tests, which must not fill the
/// real one: a trash folder of their own (`dir/files`, `dir/info`), which
/// the trash place lists as it would the real one.
struct FakeBin {
    dir: PathBuf,
    held: Vec<(PathBuf, PathBuf)>,
}

impl FakeBin {
    fn throw(&mut self, path: &Path) -> Result<(), String> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let kept = luna_platform::trashbin::put(&luna_platform::trashbin::TrashDir::home(&self.dir), path, now).map_err(|e| e.to_string())?;
        self.held.push((path.to_owned(), kept.path));
        Ok(())
    }

    fn restore(&mut self, originals: &[PathBuf]) -> Vec<PathBuf> {
        let mut back = Vec::new();
        for original in originals {
            if let Some(at) = self.held.iter().rposition(|held| &held.0 == original) {
                if std::fs::symlink_metadata(original).is_err() && std::fs::rename(&self.held[at].1, original).is_ok() {
                    let (_, kept) = self.held.remove(at);
                    let bin = luna_platform::trashbin::TrashDir::home(&self.dir);
                    let _ = std::fs::remove_file(bin.info_file(kept.file_name().unwrap_or_default()));
                    back.push(original.clone());
                }
            }
        }
        back
    }
}

/// A job on its own thread (OPS-02).
struct Running {
    request: Request,
    purpose: Purpose,
    control: Arc<Control>,
    started: Instant,
    /// Its conflicts, each with where the answer goes; the job waits for it.
    asks: Receiver<(Conflict, Sender<Answer>)>,
    over: Receiver<Outcome>,
}

/// The conflict on screen (OPS-23).
struct Asking {
    conflict: Conflict,
    reply: Sender<Answer>,
    for_all: bool,
}

/// What Ctrl+C or Ctrl+X took, for Ctrl+V.
struct Clip {
    paths: Vec<PathBuf>,
    cut: bool,
    /// What the system's clipboard held right after: while it still does,
    /// this is what Ctrl+V pastes.
    published: Vec<PathBuf>,
}

/// PAN-15: the rubber band. Where it began is kept in the view's own
/// coordinates (from the top of everything it holds), so that it stays put
/// while the view scrolls under it.
struct Band {
    /// Where the button went down, on the screen; `None` once `from` is set.
    pressed: Option<Pos2>,
    from: egui::Vec2,
    /// What was selected when it began with Ctrl or Shift.
    kept: Vec<PathBuf>,
    /// In the columns view, the column it began in: it stays in it.
    column: Option<usize>,
}

/// A name being edited in its place (MOD-51).
struct Renaming {
    path: PathBuf,
    /// The name as it was shown, to tell whether it was changed at all.
    original: String,
    text: String,
    /// The field has just appeared: it takes the focus and selects its text.
    fresh: bool,
}

/// One step of the path bar (PATH-08).
struct Crumb {
    label: String,
    path: PathBuf,
    icon: Option<&'static str>,
}

pub struct App {
    lang: Lang,
    themes: Vec<Theme>,
    theme: Theme,
    settings: Ini,
    settings_file: Option<PathBuf>,
    icons: Icons,
    /// Bold comes from the weight axis of a variable font, not from a file of its own.
    bold_by_axis: bool,

    places: Vec<Place>,
    bookmarks: Vec<Bookmark>,
    /// SID-03: the bookmarks of servers, after the folders.
    server_bookmarks: Vec<luna_platform::ServerBookmark>,
    disks: Vec<Disk>,
    trash: Option<PathBuf>,
    home: Option<PathBuf>,
    owners: RefCell<HashMap<u32, String>>,

    /// The active panel is these fields themselves; the rest wait in
    /// `other` and `tabs` (see panes.rs).
    path: PathBuf,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    /// The panel of this tab that is not the active one, when split.
    other: Option<panes::Pane>,
    /// The active panel is the one on the right.
    right_active: bool,
    /// Every tab in its order; the slot of the one showing is empty.
    tabs: Vec<Option<panes::Tab>>,
    tab: usize,

    /// The folder as listed, and what is shown of it, in order.
    listed: Vec<Entry>,
    shown: Vec<Entry>,
    /// Of each item shown, its depth in the tree or its column (views.rs).
    levels: Vec<u16>,
    /// MOD-21: the folders under this one that were listed, the ones the
    /// tree has open, and the ones the columns go through.
    subs: HashMap<PathBuf, Vec<Entry>>,
    expanded: std::collections::HashSet<PathBuf>,
    chain: Vec<PathBuf>,
    selection: Selection,
    renaming: Option<Renaming>,
    /// The field of `renaming` was drawn in this frame; if its row scrolls
    /// out of sight the edit is dropped.
    renaming_drawn: bool,
    shot_hook: bool,
    shot_hook_done: bool,
    /// PAN-15: the rubber band, from when it begins on the empty part of
    /// the view until the button goes up.
    band: Option<Band>,
    /// DND-01: what is being dragged, and the folder under the pointer that
    /// would take it (found again in each frame) with where it is drawn.
    dragging: Option<Vec<PathBuf>>,
    drop_target: Option<(PathBuf, Rect)>,
    /// Files of another program are over the window (DND-04).
    foreign_drag: bool,
    /// The system's drag and drop, where luna-dnd knows it (Wayland).
    pub(crate) dnd: Option<luna_dnd::Dnd>,
    /// What is dragged went out to the system: it ends when the system says.
    system_drag: bool,
    /// The button that began it will never be seen going up: tell the toolkit.
    let_go: bool,
    dnd_over: bool,
    /// Let go on the window, by the system's drag: the files, whether to
    /// copy, and whether they are this window's own.
    landed: Option<(Vec<PathBuf>, bool, bool)>,
    clip: Option<Clip>,
    /// The system's clipboard, which other programs share.
    system_clip: Option<luna_platform::clipboard::Clipboard>,
    history: History,
    /// UND-07: a step is being undone or redone; no other until it ends.
    undo_busy: bool,
    fake_bin: Option<FakeBin>,
    /// What the tests «opened», instead of starting a program for each.
    opened: Vec<PathBuf>,
    jobs: Vec<Running>,
    asking: Option<Asking>,
    /// OPS-31: what is waiting for «Sí» to be deleted for good.
    confirm_delete: Option<Vec<PathBuf>>,
    /// What is waiting for «¿Mover … a la papelera?» (PAN-85).
    confirm_trash: Option<Vec<PathBuf>>,
    confirm_delete_setting: bool,
    /// OPS-08: what went wrong in the last job that had problems.
    problems: Vec<String>,
    /// What a job left in this folder, to be selected once it is listed.
    select_after: Vec<PathBuf>,
    acts: Vec<Act>,
    /// How many items a row of the view holds and how many rows fit, for
    /// the arrows and the page keys.
    per_row: usize,
    /// How many places ← and → move: one, or a column of the compact view.
    across: usize,
    page_rows: usize,
    /// The keyboard moved the current item: the view scrolls to it.
    scroll_to_current: bool,
    /// KEY: the menu asked for with Shift+F10 or the menu key: of this
    /// item (None: of the folder), and whether it has been opened.
    key_menu: Option<(Option<PathBuf>, bool)>,
    /// MNU-70: the header's menu, where it opens and whether it has.
    header_menu: Option<(Pos2, bool)>,
    watcher: Watcher,
    /// When the folder is listed again after a change (MOD-23).
    refresh_at: Option<Instant>,
    refreshing: bool,
    listing_took: Duration,
    loading: bool,
    error: Option<String>,
    /// Each request has a number; an answer with an old one is dropped (GEN-03).
    generation: u64,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    free: Option<u64>,

    filter: Filter,
    filter_text: String,
    filter_open: bool,
    filter_focus: bool,
    /// The search of the active panel (ui_search.rs).
    search: ui_search::Search,
    order: Order,
    names: NameOrder,
    view: View,
    icon_zoom: usize,
    /// KEY-63: what a touchpad has scrolled with Ctrl and is not a level yet.
    wheel_zoom: f32,
    col_layout: ColLayout,
    /// PAN-43: the widths the user gave the columns view's columns by
    /// dragging their edge, by place; the others have the usual one. Not
    /// kept from one run to the next.
    column_ws: Vec<Option<f32>>,
    list_zoom: usize,
    size_iec: bool,
    dates: DateStyle,
    sidebar_right: bool,
    sidebar_visible: bool,
    /// WIN-62: the width of the window, and what F9 last asked for while it
    /// is narrow and the sidebar hides by itself.
    window_w: f32,
    narrow_sidebar: Option<bool>,
    /// WIN-60: the width the sidebar's widest line asks for (measured while
    /// it is drawn), and the one the user gave it by moving the divider.
    /// SCR-10: the two-finger gesture going on: what it adds up to, when
    /// its last event came, and whether it already went back or forward.
    swipe: (egui::Vec2, f64, bool),
    side_need: std::cell::Cell<f32>,
    side_fit: f32,
    side_w: Option<f32>,
    /// The path bar shows a text field (PATH-02); `path_typing` is the field
    /// opened for a moment over the buttons (PATH-03).
    pathbar_text: bool,
    path_typing: bool,
    path_text: String,
    path_focus: bool,
    about_open: bool,
    /// A message for the status bar; it stays until the next change (STA-07).
    note: Option<String>,
    ui_settings: ui_settings::State,
    ui_open: ui_open::State,
    ui_places: ui_places::State,
    ui_search: ui_search::State,
    ui_media: ui_media::State,
    ui_tools: ui_tools::State,
    ui_term: ui_term::State,
    ui_look: ui_look::State,
    ui_remote: ui_remote::State,
    ui_admin: ui_admin::State,
    ui_chooser: ui_chooser::State,
}

/// CLI-01: what an argument opens: its folder, and the file to select
/// there when it is one. `file://` is a path; a relative one is from the
/// current folder; what is not there is left out.
pub(super) fn start_place(arg: &Path) -> Option<(PathBuf, Option<PathBuf>)> {
    let text = arg.to_string_lossy();
    let path = if text.starts_with("file://") {
        luna_dnd::parse_uri_list(&text).into_iter().next()?
    } else {
        arg.to_owned()
    };
    if std::fs::metadata(&path).ok()?.is_dir() {
        return std::fs::canonicalize(&path).ok().map(|dir| (dir, None));
    }
    // The file itself is not resolved: a link is selected as the link.
    let name = path.file_name()?;
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let dir = std::fs::canonicalize(parent).ok()?;
    let file = dir.join(name);
    Some((dir, Some(file)))
}

impl App {
    /// WIN-82, CLI: each folder given opens in a tab; with none, the tabs
    /// of the last session.
    pub fn new(ctx: &egui::Context, folders: Vec<PathBuf>) -> App {
        // CLI-02: the addresses are connected to once the window is up.
        let (addresses, folders): (Vec<PathBuf>, Vec<PathBuf>) = folders.into_iter().partition(|f| ui_remote::is_address(f));
        let (admins, folders): (Vec<PathBuf>, Vec<PathBuf>) = folders.into_iter().partition(|f| ui_admin::is_admin_arg(f));
        let restore = folders.is_empty();
        // CLI-01: each a tab; a file opens its folder, selected there.
        let mut places = folders.iter().filter_map(|f| start_place(f));
        let first = places.next();
        let mut app = App::with_settings(ctx, first.as_ref().map(|f| f.0.clone()), luna_platform::config_file());
        if let Some((_, Some(file))) = first {
            app.select_after = vec![file];
        }
        for (folder, file) in places {
            app.new_tab(ctx, folder, false);
            if let Some(file) = file {
                app.select_in_last_tab(file);
            }
        }
        if restore && luna_core::setkeys::flag(&app.settings, "behavior/restoreSession") {
            app.restore_session(ctx);
        }
        // Only the real window: the tests must not touch the user's clipboard.
        app.system_clip = luna_platform::clipboard::Clipboard::new();
        app.watch_theme(ctx); // THM-12
        app.ui_remote_later(addresses);
        app.ui_admin_later(admins); // ADM-20
        app
    }

    /// The window with its settings in `settings_file`: the user's, or the
    /// one a test gives so as not to touch them.
    pub fn with_settings(ctx: &egui::Context, start: Option<PathBuf>, settings_file: Option<PathBuf>) -> App {
        let settings = settings_file.as_deref().map(Ini::load).unwrap_or_default();
        let lang = Lang::from_setting(&settings.text("look/language"));
        let home = luna_platform::home();
        let themes = theme::all(home.as_deref());
        let theme = theme::find(&themes, &settings.text("look/theme"));
        let bold_by_axis = fonts::install(ctx);
        look::apply(ctx, &theme);

        let (tx, rx) = channel();
        let start = start
            .and_then(|p| std::fs::canonicalize(&p).ok())
            .filter(|p| p.is_dir())
            .or_else(|| home.clone())
            .unwrap_or_else(luna_platform::root);
        let zoom = |key: &str, default: i64, max: usize| (settings.int(key, default).max(0) as usize).min(max);
        let mut app = App {
            lang,
            themes,
            theme,
            icons: Icons::new(&settings.text("look/iconTheme")),
            bold_by_axis,
            places: luna_platform::places(),
            bookmarks: luna_platform::bookmarks(),
            server_bookmarks: luna_platform::server_bookmarks(),
            disks: luna_platform::disks(),
            trash: luna_platform::trash_folder(),
            home,
            owners: RefCell::new(HashMap::new()),
            path: PathBuf::new(),
            back: Vec::new(),
            forward: Vec::new(),
            other: None,
            right_active: false,
            tabs: vec![None],
            tab: 0,
            listed: Vec::new(),
            shown: Vec::new(),
            levels: Vec::new(),
            subs: HashMap::new(),
            expanded: Default::default(),
            chain: Vec::new(),
            selection: Selection::default(),
            renaming: None,
            renaming_drawn: false,
            shot_hook: false,
            shot_hook_done: false,
            band: None,
            dragging: None,
            drop_target: None,
            foreign_drag: false,
            dnd: None,
            system_drag: false,
            let_go: false,
            dnd_over: false,
            landed: None,
            clip: None,
            system_clip: None,
            history: History::default(),
            undo_busy: false,
            fake_bin: None,
            opened: Vec::new(),
            jobs: Vec::new(),
            asking: None,
            confirm_delete: None,
            confirm_trash: None,
            confirm_delete_setting: settings.bool("behavior/confirmDelete", true),
            problems: Vec::new(),
            select_after: Vec::new(),
            acts: Vec::new(),
            per_row: 1,
            across: 1,
            page_rows: 10,
            scroll_to_current: false,
            key_menu: None,
            header_menu: None,
            watcher: {
                let (tx, ctx) = (tx.clone(), ctx.clone());
                Watcher::new(move || {
                    if tx.send(Msg::Changed).is_ok() {
                        ctx.request_repaint();
                    }
                })
            },
            refresh_at: None,
            refreshing: false,
            listing_took: Duration::ZERO,
            loading: false,
            error: None,
            generation: 0,
            tx,
            rx,
            free: None,
            filter: Filter::new(settings.bool("view/showHidden", false)),
            filter_text: String::new(),
            filter_open: false,
            filter_focus: false,
            search: Default::default(),
            order: Order {
                column: Column::from_setting(settings.int("view/sortColumn", 0)),
                descending: settings.bool("view/sortDescending", false),
                folders_first: settings.bool("view/foldersFirst", true),
            },
            names: NameOrder::new(lang),
            view: View::from_setting(settings.int("view/mode", 0)),
            icon_zoom: zoom("view/iconZoom", 2, ICON_SIZES.len() - 1),
            wheel_zoom: 0.0,
            col_layout: ColLayout::default(),
            column_ws: Vec::new(),
            list_zoom: zoom("view/listZoom", 1, LIST_ICON_SIZES.len() - 1),
            size_iec: settings.bool("view/sizeIEC", false),
            dates: DateStyle::from_setting(settings.int("view/dateFormat", 0)),
            sidebar_right: settings.bool("sidebar/right", true),
            sidebar_visible: settings.bool("sidebar/visible", true),
            window_w: 1280.0,
            narrow_sidebar: None,
            swipe: (egui::Vec2::ZERO, f64::NEG_INFINITY, false),
            side_need: std::cell::Cell::new(0.0),
            side_fit: 160.0,
            side_w: None,
            pathbar_text: settings.bool("view/pathbarText", false),
            path_typing: false,
            path_text: String::new(),
            path_focus: false,
            about_open: false,
            note: None,
            ui_settings: Default::default(),
            ui_open: Default::default(),
            ui_places: Default::default(),
            ui_search: Default::default(),
            ui_media: Default::default(),
            ui_tools: Default::default(),
            ui_term: Default::default(),
            ui_look: Default::default(),
            ui_remote: Default::default(),
            ui_admin: Default::default(),
            ui_chooser: Default::default(),
            settings,
            settings_file,
        };
        app.apply_settings(ctx); // the accent, and the limits of SET-04
        app.load(ctx, start);
        app
    }

    fn t(&self, es: &'static str) -> &'static str {
        tr(self.lang, es)
    }

    // ---- text ----

    fn job(&self, text: &str, size: f32, color: Color32, face: Face) -> LayoutJob {
        let family = if face.mono {
            FontFamily::Monospace
        } else if face.bold {
            FontFamily::Name(fonts::BOLD.into())
        } else {
            FontFamily::Proportional
        };
        let mut format = TextFormat {
            font_id: FontId::new(size, family),
            color,
            italics: face.italic,
            ..Default::default()
        };
        if face.bold && self.bold_by_axis {
            format.coords = VariationCoords::new([(*b"wght", 700.0)]);
        }
        LayoutJob::single_section(text.to_owned(), format)
    }

    fn galley(&self, p: &Painter, text: &str, size: f32, color: Color32, face: Face) -> Arc<Galley> {
        p.layout_job(self.job(text, size, color, face))
    }

    /// Writes one line anchored at `pos`; returns where it landed.
    #[allow(clippy::too_many_arguments)]
    fn text(&self, p: &Painter, pos: Pos2, anchor: Align2, text: &str, size: f32, color: Color32, face: Face) -> Rect {
        let g = self.galley(p, text, size, color, face);
        let rect = anchor.anchor_size(pos, g.size());
        p.galley(rect.min, g, color);
        rect
    }

    /// The text with its middle taken out until it fits in `width`, as Luna's
    /// lists cut it («documento …in formato»).
    fn elide_middle(&self, p: &Painter, text: &str, width: f32, size: f32, face: Face) -> String {
        let fits = |s: &str| self.galley(p, s, size, Color32::WHITE, face).size().x <= width;
        if fits(text) {
            return text.to_owned();
        }
        let chars: Vec<char> = text.chars().collect();
        let cut = |keep: usize| -> String {
            let (head, tail) = (keep.div_ceil(2), keep / 2);
            chars[..head].iter().chain(['…'].iter()).chain(chars[chars.len() - tail..].iter()).collect()
        };
        let (mut low, mut high) = (0, chars.len().saturating_sub(1));
        while low < high {
            let mid = (low + high).div_ceil(2);
            if fits(&cut(mid)) {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        cut(low)
    }

    /// Writes one line inside `rect`, cut with «…» if it does not fit.
    #[allow(clippy::too_many_arguments)]
    fn text_in(&self, p: &Painter, rect: Rect, right: bool, text: &str, size: f32, color: Color32, face: Face) {
        let mut job = self.job(text, size, color, face);
        job.wrap = TextWrapping {
            max_width: rect.width().max(1.0),
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let g = p.layout_job(job);
        let x = if right { rect.right() - g.size().x } else { rect.left() };
        p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, color);
    }

    // ---- settings ----

    fn save_settings(&mut self) {
        let s = &mut self.settings;
        s.set("look/theme", &self.theme.name);
        s.set("look/language", self.lang.code());
        s.set("view/showHidden", self.filter.show_hidden);
        s.set("view/foldersFirst", self.order.folders_first);
        s.set("view/sortColumn", self.order.column.setting());
        s.set("view/sortDescending", self.order.descending);
        s.set("view/mode", self.view.setting());
        s.set("view/iconZoom", self.icon_zoom);
        s.set("view/listZoom", self.list_zoom);
        s.set("view/pathbarText", self.pathbar_text);
        s.set("sidebar/right", self.sidebar_right);
        s.set("sidebar/visible", self.sidebar_visible);
        // SET-03, SET-07: every key Luna manages is written.
        luna_core::setkeys::complete(&mut self.settings);
        if let Some(file) = &self.settings_file {
            if let Err(e) = self.settings.save(file) {
                self.note = Some(format!("{}: {e}", file.display()));
            }
        }
    }

    fn set_theme(&mut self, ctx: &egui::Context, name: &str) {
        self.theme = theme::find(&self.themes, name);
        look::apply(ctx, &self.theme);
        self.save_settings();
    }

    fn set_view(&mut self, view: View) {
        self.view = view;
        self.across = 1;
        self.arrange(); // the tree and the columns show more than the list
        self.save_settings();
    }

    fn toggle_hidden(&mut self) {
        self.filter.show_hidden = !self.filter.show_hidden;
        self.arrange_all();
        self.save_settings();
    }

    /// Bigger or smaller icons in the view that is showing (PAN-31).
    fn zoom(&mut self, step: i64) {
        let (value, max) = if self.view == View::Icons {
            (&mut self.icon_zoom, ICON_SIZES.len() - 1)
        } else {
            (&mut self.list_zoom, LIST_ICON_SIZES.len() - 1)
        };
        *value = (*value as i64 + step).clamp(0, max as i64) as usize;
        self.save_settings();
    }

    fn not_yet(&mut self) {
        self.note = Some(self.t("Esto todavía no está en la versión en Rust.").to_string());
    }

    // ---- the folder ----

    /// Asks for a folder's items in another thread (GEN-02): the window never waits.
    fn load(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.loading = true;
        self.error = None;
        // MOD-22: watched from now on; again on F5, in case the folder was
        // deleted and made anew.
        self.watcher.watch(&path);
        self.refresh_at = None;
        self.path = path;
        self.request(ctx);
    }

    /// MOD-23: lists the folder again without saying «Cargando…»; what is
    /// on screen stays until the answer comes.
    fn refresh(&mut self, ctx: &egui::Context) {
        self.refreshing = true;
        self.request(ctx);
    }

    fn request(&mut self, ctx: &egui::Context) {
        self.generation += 1;
        let path = self.path.clone();
        if self.ui_places_request(ctx, &path) || self.ui_admin_request(ctx, &path) {
            return; // a virtual place, the trash, or root's folder
        }
        self.free = luna_platform::free_space(&path);
        let (generation, tx, ctx) = (self.generation, self.tx.clone(), ctx.clone());
        // REM-19: on a server nothing is opened to tell its type and the
        // folders are not counted.
        let remote = self.ui_remote_is_remote(&path);
        let lang = self.lang;
        std::thread::spawn(move || {
            let started = Instant::now();
            let result = luna_core::list_dir(&path).map_err(|e| luna_core::i18n_errors::reason(lang, &e));
            let took = started.elapsed();
            let folders: Vec<PathBuf> = result.iter().flatten().filter(|e| e.is_dir).map(|e| e.path.clone()).collect();
            let files: Vec<Entry> = result
                .iter()
                .flatten()
                .filter(|e| !e.is_dir && !e.name.to_string_lossy().contains('.'))
                .cloned()
                .collect();
            if tx
                .send(Msg::Listed {
                    generation,
                    path,
                    result,
                    took,
                })
                .is_err()
            {
                return;
            }
            ctx.request_repaint();
            if remote {
                return;
            }
            // MOD-08, MOD-09: the types by content, then the counts, with
            // the folder already on screen and 3 s for each at most.
            if kind::look_inside(&files, Duration::from_millis(3000)) && tx.send(Msg::Typed { generation }).is_ok() {
                ctx.request_repaint();
            }
            let counts = folders.into_iter().filter_map(|f| luna_core::count_items(&f).map(|n| (f, n))).collect();
            if tx.send(Msg::Counted { generation, counts }).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn reload(&mut self, ctx: &egui::Context) {
        self.disks = luna_platform::disks();
        self.bookmarks = self.ui_places_bookmarks();
        self.server_bookmarks = self.ui_places_server_bookmarks();
        let here = self.path.clone();
        self.load(ctx, here);
    }

    fn take_listings(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Changed => {
                    // MOD-23: one timer of 180 ms that more changes do not
                    // start again. A folder slow to list waits longer, so
                    // that one that never stops changing does not keep the
                    // disk busy.
                    if self.refresh_at.is_none() {
                        let wait = Duration::from_millis(180).max(self.listing_took * 4);
                        self.refresh_at = Some(Instant::now() + wait);
                        ctx.request_repaint_after(wait);
                    }
                }
                Msg::Listed {
                    generation,
                    path,
                    result,
                    took,
                } => {
                    if generation != self.generation || path != self.path {
                        continue; // the user is already somewhere else
                    }
                    self.loading = false;
                    self.refreshing = false;
                    self.listing_took = took;
                    match result {
                        Ok(mut v) => {
                            // MOD-27: a folder keeps the number of items it
                            // was known to have until the new count comes.
                            let known: HashMap<&Path, u64> = self.listed.iter().filter_map(|e| Some((e.path.as_path(), e.items?))).collect();
                            for e in v.iter_mut().filter(|e| e.is_dir && e.items.is_none()) {
                                e.items = known.get(e.path.as_path()).copied();
                            }
                            self.listed = v;
                            self.refresh_subs(ctx);
                            self.shot_hook = cfg!(debug_assertions) && !self.shot_hook_done;
                        }
                        Err(e) => {
                            self.listed.clear();
                            self.error = Some(e);
                        }
                    }
                    self.arrange();
                    if !self.select_after.is_empty() {
                        let pasted = std::mem::take(&mut self.select_after);
                        if self.selection.only_these(&self.shown, &pasted) {
                            self.scroll_to_current = true;
                        }
                    }
                    if std::mem::take(&mut self.shot_hook) {
                        self.shot_hook_done = true;
                        self.for_the_picture();
                    }
                }
                Msg::Sub { generation, path, result } => {
                    if generation != self.generation {
                        continue;
                    }
                    self.subs.insert(path, result.unwrap_or_default());
                    self.arrange();
                }
                Msg::Typed { generation } => {
                    if generation == self.generation {
                        self.arrange(); // the order and the groups may depend on the type
                    }
                }
                Msg::Counted { generation, counts } => {
                    if generation != self.generation {
                        continue;
                    }
                    let counts: HashMap<PathBuf, u64> = counts.into_iter().collect();
                    for e in &mut self.listed {
                        if let Some(n) = counts.get(&e.path) {
                            e.items = Some(*n);
                        }
                    }
                    self.arrange();
                }
            }
        }
    }

    /// HOOK-14, in development builds only: `LUNA_SHOT_SELECT=<n>` starts
    /// with the first n items selected and `LUNA_SHOT_RENAME`, with the name
    /// of the first being edited, for the pictures of the window.
    fn for_the_picture(&mut self) {
        let n = std::env::var("LUNA_SHOT_SELECT").ok().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
        for e in self.shown.iter().take(n) {
            self.selection.toggle(&e.path);
        }
        // `LUNA_SHOT_PASTE=<file>` pastes that file here: with one of its
        // name already in the folder, the picture is of the question.
        if let Some(file) = std::env::var_os("LUNA_SHOT_PASTE") {
            self.clip = Some(Clip {
                paths: vec![PathBuf::from(file)],
                cut: false,
                published: Vec::new(),
            });
            self.acts.push(Act::Paste);
        }
        if std::env::var_os("LUNA_SHOT_RENAME").is_some() {
            if let Some(first) = self.shown.first().map(|e| e.path.clone()) {
                self.selection.only(&first);
                self.start_rename();
            }
        }
    }

    /// Filters and sorts what was listed.
    fn arrange(&mut self) {
        let cut = self.ui_search_cut();
        let mut top: Vec<Entry> = self
            .ui_search_source()
            .iter()
            .filter(|e| self.filter.accepts(e) && cut.is_none_or(|cut| cut.accepts(e)) && self.ui_chooser_shows(e))
            .cloned()
            .collect();
        // MOD-43: Type and Owner sort by what their columns say.
        let kind = |e: &Entry| self.cell_text(Col::Type, e);
        let owner = |e: &Entry| self.owner(e);
        sort::sort_with(&mut top, self.order, &self.names, &kind, &owner);
        self.lay_out(top);
        self.selection.retain_shown(&self.shown);
    }

    /// MOD-23: lists the folder again once the time after a change is up.
    fn refresh_when_due(&mut self, ctx: &egui::Context) {
        let Some(at) = self.refresh_at else { return };
        let now = Instant::now();
        if self.loading {
            self.refresh_at = None; // the listing on its way brings it all
        } else if now < at {
            ctx.request_repaint_after(at - now);
        } else if self.refreshing {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else {
            self.refresh_at = None;
            self.refresh(ctx);
        }
    }

    fn go(&mut self, ctx: &egui::Context, path: PathBuf) {
        if path == self.path {
            self.reload(ctx); // PATH-09: the current one reloads
            return;
        }
        self.back.push(self.path.clone());
        self.forward.clear();
        self.enter(ctx, path);
    }

    fn enter(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.selection.clear();
        self.renaming = None;
        self.filter_text.clear();
        self.filter.set_text("");
        self.ui_search_left(&path);
        self.listed.clear();
        self.shown.clear();
        self.levels.clear();
        self.subs.clear();
        self.expanded.clear();
        self.chain.clear();
        self.watch_subs();
        self.note = None;
        self.load(ctx, path);
    }

    fn go_back(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.back.pop() {
            self.ui_search_returning();
            self.forward.push(self.path.clone());
            self.enter(ctx, p);
        }
    }

    fn go_forward(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.forward.pop() {
            self.ui_search_returning();
            self.back.push(self.path.clone());
            self.enter(ctx, p);
        }
    }

    fn go_up(&mut self, ctx: &egui::Context) {
        let up = if let Some(up) = self.ui_admin_up() {
            up // PAN-04: in root's folders
        } else if self.ui_places_up_home() {
            self.home.clone()
        } else {
            self.path.parent().map(Path::to_owned)
        };
        if let Some(parent) = up {
            let from = self.path.clone();
            self.go(ctx, parent);
            self.selection.only(&from); // the folder we came from stays marked
            self.scroll_to_current = true;
        }
    }

    fn activate(&mut self, ctx: &egui::Context, e: &Entry) {
        if e.is_dir {
            self.go(ctx, e.path.clone());
        } else if !self.ui_chooser_files(ctx, std::slice::from_ref(&e.path)) {
            self.ui_open_files(ctx, vec![e.path.clone()]); // PAN-23, APP-10
        }
    }

    fn trash(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let (gone, error) = self.send_to_trash(&paths);
        if let Some(err) = error {
            self.note = Some(format!("{}: {err}", self.t("No se pudo mover a la papelera")));
        }
        self.history.record(Step::Trash(gone));
        self.ui_places_trash_changed();
        self.reload(ctx);
    }

    /// Sends each to the trash; says which went and the first thing that
    /// went wrong.
    fn send_to_trash(&mut self, paths: &[PathBuf]) -> (Vec<PathBuf>, Option<String>) {
        let (mut gone, mut error) = (Vec::new(), None);
        for path in paths {
            let sent = match &mut self.fake_bin {
                Some(bin) => bin.throw(path),
                None => luna_platform::trash(std::slice::from_ref(path)),
            };
            match sent {
                Ok(()) => gone.push(path.clone()),
                Err(e) => drop(error.get_or_insert(e)),
            }
        }
        (gone, error)
    }

    fn take_from_trash(&mut self, originals: &[PathBuf]) -> (Vec<PathBuf>, Option<String>) {
        let back = match &mut self.fake_bin {
            Some(bin) => Ok(bin.restore(originals)),
            None => luna_platform::restore(originals),
        };
        match back {
            Ok(back) if back.len() == originals.len() => (back, None),
            Ok(back) => {
                let missing = originals
                    .iter()
                    .find(|o| !back.contains(o))
                    .map(|o| o.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let error = format!("{} «{missing}»", self.t("No se pudo restaurar"));
                (back, Some(error))
            }
            Err(e) => (Vec::new(), Some(e)),
        }
    }

    // ---- undo and redo (UND) ----

    /// UND-10: what the status bar says when a step is over.
    fn said(&mut self, redo: bool, what: &str, error: Option<String>) {
        let mut text = format!("{} {what}", self.t(if redo { "Rehecho:" } else { "Deshecho:" }));
        if let Some(error) = error {
            text.push_str(&format!(" ({} {error})", self.t("con errores:")));
        }
        self.note = Some(text);
    }

    fn op_error(&self, e: OpError) -> String {
        match e {
            OpError::Name(e) => e.text(self.lang),
            OpError::Exists(name) => format!("{} «{name}».", self.t("Ya existe")),
            OpError::System(why) => format!("{}: {why}", self.t("No se pudo renombrar")),
        }
    }

    /// A job to exact paths, for a move or a copy taken back or done again.
    fn exact_job(&mut self, ctx: &egui::Context, kind: Kind, pairs: Vec<(PathBuf, PathBuf)>, purpose: Purpose) {
        let (sources, exact) = pairs.into_iter().unzip();
        let request = Request {
            kind,
            sources,
            dest: PathBuf::new(),
            lang: self.lang,
            exact,
        };
        self.undo_busy = true;
        self.start_job(ctx, request, purpose);
    }

    /// UND-04: undoing never deletes for good; what was made goes to the trash.
    fn undo(&mut self, ctx: &egui::Context) {
        if self.undo_busy {
            return;
        }
        let Some(step) = self.history.take_undo() else { return };
        let what = step.describe(self.lang);
        let renamed = luna_core::marks::moves_of(&step, true);
        let error = match step {
            Step::Move(pairs) => {
                let back = pairs.into_iter().map(|(from, to)| (to, from)).collect();
                self.exact_job(ctx, Kind::Move, back, Purpose::Undo { what });
                return;
            }
            Step::Copy(pairs) => {
                let copies: Vec<PathBuf> = pairs.iter().map(|p| p.1.clone()).collect();
                let (gone, error) = self.send_to_trash(&copies);
                self.history.undone(Step::Copy(pairs.into_iter().filter(|p| gone.contains(&p.1)).collect()));
                error
            }
            Step::Create(items) => {
                let made: Vec<PathBuf> = items.iter().map(|i| i.0.clone()).collect();
                let (gone, error) = self.send_to_trash(&made);
                self.history.undone(Step::Create(items.into_iter().filter(|i| gone.contains(&i.0)).collect()));
                error
            }
            Step::Trash(paths) => {
                let (back, error) = self.take_from_trash(&paths);
                self.history.undone(Step::Trash(back));
                error
            }
            Step::Link(pairs) => {
                let (mut done, mut error) = (Vec::new(), None);
                for (source, at) in pairs {
                    match ops::unlink(&at) {
                        Ok(()) => done.push((source, at)),
                        Err(e) => {
                            let name = at.file_name().unwrap_or_default().to_string_lossy();
                            error.get_or_insert(format!("{} «{name}»: {e}", self.t("No se pudo quitar el enlace")));
                        }
                    }
                }
                self.history.undone(Step::Link(done));
                error
            }
            // FALLO 16: a batch goes back as it was made (REN-09), so names
            // that were swapped come back without «Ya existe».
            Step::Rename(pairs) if pairs.len() > 1 => {
                let back: Vec<(PathBuf, PathBuf)> = pairs.iter().map(|(from, to)| (to.clone(), from.clone())).collect();
                let applied = luna_core::batch::rename_all(&back);
                for (to, from) in &applied.renamed {
                    self.selection.renamed(to, from);
                }
                let done = applied.renamed.iter().map(|(to, from)| (from.clone(), to.clone())).collect();
                self.history.undone(Step::Rename(done));
                applied.failures_text(self.lang)
            }
            Step::Rename(pairs) => {
                let (mut done, mut error) = (Vec::new(), None);
                for (from, to) in pairs {
                    match ops::rename_exact(&to, &from) {
                        Ok(()) => {
                            self.selection.renamed(&to, &from);
                            done.push((from, to));
                        }
                        Err(e) => drop(error.get_or_insert(self.op_error(e))),
                    }
                }
                self.history.undone(Step::Rename(done));
                error
            }
            Step::Restore(paths) => {
                let (gone, error) = self.send_to_trash(&paths);
                self.history.undone(Step::Restore(gone));
                error
            }
        };
        self.ui_places_moved(renamed);
        self.said(false, &what, error);
        self.reload(ctx);
    }

    fn redo(&mut self, ctx: &egui::Context) {
        if self.undo_busy {
            return;
        }
        let Some(step) = self.history.take_redo() else { return };
        let what = step.describe(self.lang);
        let renamed = luna_core::marks::moves_of(&step, false);
        let error = match step {
            Step::Move(pairs) => {
                self.exact_job(ctx, Kind::Move, pairs, Purpose::Redo { what });
                return;
            }
            Step::Copy(pairs) => {
                self.exact_job(ctx, Kind::Copy, pairs, Purpose::Redo { what });
                return;
            }
            Step::Create(items) => {
                let (mut done, mut error) = (Vec::new(), None);
                for (path, folder) in items {
                    // `create_new` and `create_dir` both refuse what is already there.
                    let made = if folder {
                        std::fs::create_dir(&path)
                    } else {
                        std::fs::File::options().write(true).create_new(true).open(&path).map(drop)
                    };
                    match made {
                        Ok(()) => done.push((path, folder)),
                        Err(_) => {
                            let name = path.file_name().unwrap_or_default().to_string_lossy();
                            error.get_or_insert(format!("{} «{name}».", self.t("No se pudo crear")));
                        }
                    }
                }
                self.history.redone(Step::Create(done));
                error
            }
            Step::Trash(paths) => {
                let (gone, error) = self.send_to_trash(&paths);
                self.history.redone(Step::Trash(gone));
                error
            }
            Step::Link(pairs) => {
                let (mut done, mut error) = (Vec::new(), None);
                for (source, at) in pairs {
                    match ops::link_at(&source, &at) {
                        Ok(()) => done.push((source, at)),
                        Err(e) => {
                            let name = source.file_name().unwrap_or_default().to_string_lossy();
                            error.get_or_insert(format!("{} «{name}»: {e}", self.t("No se pudo crear el enlace a")));
                        }
                    }
                }
                self.history.redone(Step::Link(done));
                error
            }
            Step::Rename(pairs) if pairs.len() > 1 => {
                let applied = luna_core::batch::rename_all(&pairs);
                for (from, to) in &applied.renamed {
                    self.selection.renamed(from, to);
                }
                self.history.redone(Step::Rename(applied.renamed.clone()));
                applied.failures_text(self.lang)
            }
            Step::Rename(pairs) => {
                let (mut done, mut error) = (Vec::new(), None);
                for (from, to) in pairs {
                    match ops::rename_exact(&from, &to) {
                        Ok(()) => {
                            self.selection.renamed(&from, &to);
                            done.push((from, to));
                        }
                        Err(e) => drop(error.get_or_insert(self.op_error(e))),
                    }
                }
                self.history.redone(Step::Rename(done));
                error
            }
            Step::Restore(paths) => {
                let (back, error) = self.take_from_trash(&paths);
                self.history.redone(Step::Restore(back));
                error
            }
        };
        self.ui_places_moved(renamed);
        self.said(true, &what, error);
        self.reload(ctx);
    }

    fn selected(&self) -> Vec<Entry> {
        self.selection.entries(&self.shown).cloned().collect()
    }

    fn in_trash(&self) -> bool {
        self.trash.as_deref().is_some_and(|t| self.path.starts_with(t))
    }

    // ---- what clicks, menus and keys ask for ----

    fn run_acts(&mut self, ctx: &egui::Context) {
        for act in std::mem::take(&mut self.acts) {
            let Some(act) = self.ui_admin_take(ctx, act) else { continue }; // ADM-21 to 31
            match act {
                Act::Open(e) => {
                    // PAN-19: opening a file of the selection opens every
                    // selected file; a folder is entered.
                    if e.is_dir && self.view == View::Tree {
                        self.toggle_expanded(ctx, &e.path); // PAN-18
                    } else if e.is_dir && self.view == View::Columns {
                        // PAN-18: the columns already show it.
                    } else if e.is_dir || !self.selection.contains(&e.path) {
                        self.activate(ctx, &e);
                    } else {
                        let files = self.selected().into_iter().filter(|e| !e.is_dir).collect();
                        self.open_all(ctx, files);
                    }
                }
                Act::OpenSelected => {
                    let picked = self.selected();
                    self.open_all(ctx, picked);
                }
                Act::TrashSelected if self.in_trash() => self.delete_for_good(ctx), // OPS-42
                Act::TrashSelected => {
                    let paths: Vec<PathBuf> = self.selected().into_iter().map(|e| e.path).collect();
                    // PAN-85: it only asks with `behavior/confirmTrash`.
                    if luna_core::setkeys::flag(&self.settings, "behavior/confirmTrash") && !paths.is_empty() {
                        self.confirm_trash = Some(paths);
                    } else {
                        self.trash(ctx, paths);
                    }
                }
                Act::CopyPaths => {
                    let paths: Vec<String> = self.selected().iter().map(|e| e.path.to_string_lossy().into_owned()).collect();
                    ctx.copy_text(paths.join("\n"));
                }
                Act::Rename => self.start_rename(),
                Act::RenameTo { path, name } => self.rename(&path, &name),
                Act::NewFolder => self.create(true),
                Act::NewFile => self.create(false),
                Act::SelectAll => self.selection.all(&self.shown),
                Act::Invert => self.selection.invert(&self.shown),
                Act::Reload => self.reload(ctx),
                Act::Copy => self.take_to_clip(false),
                Act::Cut => self.take_to_clip(true),
                Act::Paste => self.paste(ctx),
                Act::DeleteForGood => self.delete_for_good(ctx),
                Act::Undo => self.undo(ctx),
                Act::OpenInTabs => {
                    for e in self.selected() {
                        if e.is_dir {
                            self.new_tab(ctx, e.path, false);
                        } else {
                            self.activate(ctx, &e);
                        }
                    }
                }
                Act::Choose(path) => self.choose(ctx, &path),
                Act::Unfold(path) => self.toggle_expanded(ctx, &path),
                Act::NewTab(path) => self.new_tab(ctx, path, false),
                Act::OpenInOther(path) => self.open_in_other(ctx, path),
                Act::Link => {
                    let (sources, folder) = (self.selected().into_iter().map(|e| e.path).collect(), self.path.clone());
                    self.link(ctx, sources, &folder);
                }
                Act::PasteInto => {
                    if let [folder] = self.selected().as_slice() {
                        self.paste_into(ctx, folder.path.clone());
                    }
                }
                Act::Redo => self.redo(ctx),
                Act::UiOpen(act) => self.ui_open_act(ctx, act),
                Act::UiPlaces(act) => self.ui_places_act(ctx, act),
                Act::UiSearch(act) => self.ui_search_act(ctx, act),
                Act::UiMedia(act) => self.ui_media_act(ctx, act),
                Act::UiTools(act) => self.ui_tools_act(ctx, act),
                Act::UiTerm(act) => self.ui_term_act(ctx, act),
                Act::UiRemote(act) => self.ui_remote_act(ctx, act),
                Act::UiAdmin(act) => self.ui_admin_act(ctx, act),
            }
        }
    }

    // ---- copying, moving and deleting (OPS) ----

    fn take_to_clip(&mut self, cut: bool) {
        let paths: Vec<PathBuf> = self.selected().into_iter().map(|e| e.path).collect();
        if !paths.is_empty() && !(cut && self.in_trash()) {
            let mut published = Vec::new();
            if let Some(system) = &mut self.system_clip {
                system.set_files(&paths, cut);
                published = system.files();
            }
            self.clip = Some(Clip { paths, cut, published });
        }
    }

    /// What Ctrl+V would paste. What Luna itself took, if the system's
    /// clipboard still holds it; files copied or cut in another program
    /// (OPS-51); nothing if the clipboard has moved on to something else.
    fn pasting(&mut self) -> Option<(Vec<PathBuf>, bool)> {
        let own = self.clip.as_ref().map(|clip| (clip.paths.clone(), clip.cut));
        let Some(system) = &mut self.system_clip else { return own };
        let (files, cut) = system.files_cut();
        match &self.clip {
            Some(clip) if luna_platform::clipboard::same_files(&clip.published, &files) => own,
            _ if files.is_empty() => {
                self.clip = None;
                None
            }
            _ => Some((files, cut)),
        }
    }

    fn paste(&mut self, ctx: &egui::Context) {
        if !self.error.is_some() && !self.ui_places_no_new() {
            self.paste_into(ctx, self.path.clone());
        }
    }

    /// OPS-32: links to `sources` in `folder`. One step to undo.
    fn link(&mut self, ctx: &egui::Context, sources: Vec<PathBuf>, folder: &Path) {
        if self.ui_places_no_new() {
            return;
        }
        // OPS-01, OPS-04: a job of its own, «Enlazando …», in the list.
        let request = Request {
            kind: Kind::Link,
            sources,
            dest: folder.to_owned(),
            lang: self.lang,
            exact: Vec::new(),
        };
        self.start_job(ctx, request, Purpose::Plain);
    }

    fn paste_into(&mut self, ctx: &egui::Context, dest: PathBuf) {
        if self.in_trash() {
            return;
        }
        let Some((sources, cut)) = self.pasting() else { return };
        let request = Request {
            kind: if cut { Kind::Move } else { Kind::Copy },
            sources,
            dest,
            lang: self.lang,
            exact: Vec::new(),
        };
        self.start_job(ctx, request, Purpose::Plain);
    }

    /// OPS-30, OPS-31.
    fn delete_for_good(&mut self, ctx: &egui::Context) {
        let paths: Vec<PathBuf> = self.selected().into_iter().map(|e| e.path).collect();
        if paths.is_empty() {
            return;
        }
        if self.confirm_delete_setting {
            self.confirm_delete = Some(paths);
        } else {
            self.start_delete(ctx, paths);
        }
    }

    fn start_delete(&mut self, ctx: &egui::Context, sources: Vec<PathBuf>) {
        let request = Request {
            kind: Kind::Delete,
            sources,
            dest: PathBuf::new(),
            lang: self.lang,
            exact: Vec::new(),
        };
        self.start_job(ctx, request, Purpose::Plain);
    }

    /// OPS-02: each job on a thread of its own; the window never waits.
    fn start_job(&mut self, ctx: &egui::Context, request: Request, purpose: Purpose) {
        if self.ui_admin_job(ctx, &request) {
            return; // OPS-70: root's folders, through the helper
        }
        let control = Arc::new(Control::default());
        let (ask_tx, asks) = channel::<(Conflict, Sender<Answer>)>();
        let (over_tx, over) = channel();
        let (job, shared, ctx) = (request.clone(), control.clone(), ctx.clone());
        std::thread::spawn(move || {
            let stop = Answer {
                choice: Choice::Cancel,
                for_all: false,
            };
            let out = jobs::run(&job, &shared, &mut |conflict| {
                let (reply, answer) = channel();
                if ask_tx.send((conflict.clone(), reply)).is_err() {
                    return stop; // the window is gone
                }
                ctx.request_repaint();
                answer.recv().unwrap_or(stop)
            });
            let _ = over_tx.send(out);
            ctx.request_repaint();
        });
        self.jobs.push(Running {
            request,
            purpose,
            control,
            started: Instant::now(),
            asks,
            over,
        });
    }

    /// Takes what the jobs have to say: a conflict to ask about, or the end.
    fn poll_jobs(&mut self, ctx: &egui::Context) {
        let mut ended = Vec::new();
        let mut i = 0;
        while i < self.jobs.len() {
            if self.asking.is_none() {
                if let Ok((conflict, reply)) = self.jobs[i].asks.try_recv() {
                    self.asking = Some(Asking {
                        conflict,
                        reply,
                        for_all: false,
                    });
                }
            }
            match self.jobs[i].over.try_recv() {
                Ok(out) => ended.push((self.jobs.remove(i), out)),
                Err(TryRecvError::Disconnected) => drop(self.jobs.remove(i)),
                Err(TryRecvError::Empty) => i += 1,
            }
        }
        for (job, out) in ended {
            self.job_over(ctx, &job.request, job.purpose, out);
        }
        if !self.jobs.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100)); // the bars move
        }
    }

    fn job_over(&mut self, ctx: &egui::Context, request: &Request, purpose: Purpose, out: Outcome) {
        // UND-03: exact pairs of what was done in full. What went into a
        // folder that was already there is left out: taking the folder back
        // would take what it had before too.
        let pairs = |back: bool| -> Vec<(PathBuf, PathBuf)> {
            let whole = out.done.iter().filter(|d| !d.merged);
            whole
                .map(|d| {
                    if back {
                        (d.to.clone(), d.from.clone())
                    } else {
                        (d.from.clone(), d.to.clone())
                    }
                })
                .collect()
        };
        let step = |pairs| match request.kind {
            Kind::Copy => Step::Copy(pairs),
            Kind::Link => Step::Link(pairs),
            _ => Step::Move(pairs),
        };
        let mut told = false;
        match purpose {
            Purpose::Plain if request.kind == Kind::Delete => {}
            Purpose::Admin => {}
            Purpose::Plain => self.history.record(step(pairs(false))),
            Purpose::Undo { what } => {
                self.history.undone(step(pairs(true)));
                self.undo_busy = false;
                self.said(false, &what, out.errors.first().cloned());
                told = true;
            }
            Purpose::Redo { what } => {
                self.history.redone(step(pairs(false)));
                self.undo_busy = false;
                self.said(true, &what, out.errors.first().cloned());
                told = true;
            }
        }
        self.ui_places_job_over(request, &out);
        // A cut is forgotten only for what did move; when all of it did, a
        // system clipboard still holding it is emptied, so another paste
        // here or elsewhere does not try to move it again (OPS-52).
        if request.kind == Kind::Move && !out.done.is_empty() {
            if let Some(system) = &mut self.system_clip {
                let (files, cut) = system.files_cut();
                if cut && !files.is_empty() && files.iter().all(|f| out.done.iter().any(|d| &d.from == f)) {
                    system.clear();
                }
            }
        }
        if request.kind == Kind::Move {
            if let Some(clip) = self.clip.as_mut().filter(|clip| clip.cut) {
                clip.paths.retain(|p| !out.done.iter().any(|d| &d.from == p));
                if clip.paths.is_empty() {
                    self.clip = None;
                }
            }
        }
        if request.kind != Kind::Delete {
            self.select_after = out
                .done
                .iter()
                .map(|d| d.to.clone())
                .filter(|to| to.parent() == Some(self.path.as_path()))
                .collect();
        }
        // OPS-08: a job that was only cancelled says nothing.
        if !told && !out.errors.is_empty() && !(out.cancelled && out.errors.len() == 1) {
            self.problems = out.errors;
        }
        // WIN-92: every panel is listed again.
        self.reload(ctx);
        self.each_other(|app| app.refresh(ctx));
    }

    /// Could what is in the air be let go on this folder? Not on itself.
    fn takes_drop(&self, folder: &Path) -> bool {
        match &self.dragging {
            Some(dragged) => !dragged.iter().any(|d| d == folder),
            None => self.foreign_drag,
        }
    }

    /// What the system's drag and drop has to say goes in as if the mouse
    /// had done it: while something is dragged over the window, the window
    /// hears nothing from the mouse itself.
    fn take_dnd(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some(dnd) = &self.dnd else { return };
        let zoom = ctx.zoom_factor().max(0.1);
        let at = |x: f64, y: f64| egui::pos2(x as f32 / zoom, y as f32 / zoom);
        if std::mem::take(&mut self.let_go) {
            if let Some(pos) = ctx.pointer_latest_pos() {
                raw.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: ctx.input(|i| i.modifiers),
                });
            }
        }
        for event in dnd.poll() {
            match event {
                luna_dnd::Event::Over { x, y } => {
                    raw.events.push(egui::Event::PointerMoved(at(x, y)));
                    self.dnd_over = true;
                }
                luna_dnd::Event::Left => {
                    raw.events.push(egui::Event::PointerGone);
                    self.dnd_over = false;
                }
                luna_dnd::Event::Dropped { paths, x, y, action, own } => {
                    raw.events.push(egui::Event::PointerMoved(at(x, y)));
                    self.landed = Some((paths, action == luna_dnd::Action::Copy, own));
                }
                luna_dnd::Event::Ended => {
                    self.system_drag = false;
                    self.dragging = None;
                }
            }
        }
    }

    /// What is being dragged follows the pointer, and goes where it is let go.
    fn drag_and_drop(&mut self, ctx: &egui::Context) {
        let target = self.drop_target.take();
        // DND-04, DND-10: files let go over the window by another program.
        // They go into the folder under the pointer or, with none there,
        // into the one the view shows (DND-02). What is not a local file
        // has no path and is left out.
        let (hovering, dropped, modifiers) = ctx.input(|i| {
            let dropped: Vec<PathBuf> = i.raw.dropped_files.iter().map(|f| f.path().to_owned()).filter(|p| p.is_absolute()).collect();
            (!i.raw.hovered_files.is_empty(), dropped, i.modifiers)
        });
        self.foreign_drag = hovering || self.dnd_over;
        // The same by the system's drag (luna-dnd), which also says whether
        // a copy was asked for and whether the files are this window's own.
        let (dropped, modifiers, own) = match self.landed.take() {
            Some((paths, copy, own)) => {
                self.dnd_over = false;
                let mut modifiers = modifiers;
                modifiers.command |= copy;
                modifiers.ctrl |= copy;
                (paths, modifiers, own)
            }
            None => (dropped, modifiers, false),
        };
        if own {
            // DND-03: in its own window, only onto a folder.
            self.dragging = None;
            if let Some((folder, _)) = &target {
                self.dropped(ctx, dropped, folder.clone(), modifiers);
            }
        } else if !dropped.is_empty() && !self.ui_places_no_new() && self.error.is_none() {
            let folder = target.as_ref().map_or_else(|| self.path.clone(), |t| t.0.clone());
            // What is already in that folder stays as it is, as in DND-03.
            let new: Vec<PathBuf> = dropped.into_iter().filter(|p| p.parent() != Some(folder.as_path()) && *p != folder).collect();
            self.dropped(ctx, new, folder, modifiers);
        }
        let t = self.theme.clone();
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("arrastre")));
        if let Some((_, rect)) = &target {
            painter.rect_stroke(rect.shrink(1.0), look::radius_small(), Stroke::new(1.5, c(t.accent)), egui::StrokeKind::Inside);
        }
        let Some(count) = self.dragging.as_ref().map(Vec::len) else { return };
        if let Some(pos) = ctx.pointer_latest_pos() {
            let text = match self.dragging.as_deref() {
                Some([one]) => one.file_name().unwrap_or(one.as_os_str()).to_string_lossy().into_owned(),
                _ => format!("{count} {}", self.t("elementos")),
            };
            let galley = self.galley(&painter, &text, self.ui_text(), c(t.fg), PLAIN);
            let label = Rect::from_min_size(pos + vec2(14.0, 10.0), galley.size() + vec2(12.0, 6.0));
            painter.rect_filled(label, look::radius_small(), c(t.bg_light));
            painter.rect_stroke(label, look::radius_small(), Stroke::new(1.0, c(t.muted)), egui::StrokeKind::Inside);
            painter.galley(label.min + vec2(6.0, 3.0), galley, c(t.fg));
            ctx.set_cursor_icon(if target.is_some() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::NoDrop
            });
        }
        let (released, modifiers) = ctx.input(|i| (i.pointer.any_released() || !i.pointer.any_down(), i.modifiers));
        if released && !self.system_drag {
            let paths = self.dragging.take().unwrap_or_default();
            if let Some((folder, _)) = target {
                self.dropped(ctx, paths, folder, modifiers);
            }
        }
    }

    /// DND-05, DND-06, DND-09: the keys held when letting go decide.
    fn dropped(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, folder: PathBuf, modifiers: egui::Modifiers) {
        let Some(first) = paths.first() else { return };
        if self.ui_admin_dropped(ctx, &paths, &folder, modifiers) {
            return; // OPS-54: root's files are copied, or moved with Shift
        }
        if self.ui_places_dropped(&paths, &folder) {
            return; // on Destacados, a tag, Recientes or the bookmarks
        }
        if self.trash.as_deref().is_some_and(|t| folder.starts_with(t)) {
            self.trash(ctx, paths);
            return;
        }
        let kind = if modifiers.command && modifiers.shift {
            self.link(ctx, paths, &folder);
            return;
        } else if modifiers.command {
            Kind::Copy
        } else if modifiers.shift || luna_platform::same_disk(first, &folder) {
            Kind::Move
        } else {
            Kind::Copy
        };
        let request = Request {
            kind,
            sources: paths,
            dest: folder,
            lang: self.lang,
            exact: Vec::new(),
        };
        self.start_job(ctx, request, Purpose::Plain);
    }

    /// OPS-07: a row for each job: what it does, how far it is, and a
    /// button to stop it.
    fn jobs_list(&mut self, ui: &mut egui::Ui) {
        let mut cancel = None;
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for (i, job) in self.jobs.iter().enumerate() {
            if self.job_row(ui, &job.request.title(), &job.control.progress(), job.started) {
                cancel = Some(i);
            }
        }
        if let Some(i) = cancel {
            self.jobs[i].control.cancel();
        }
        self.ui_tools_job_rows(ui);
        self.ui_places_job_rows(ui);
    }

    /// One row of `jobs_list`; `true` when its button to stop was clicked.
    fn job_row(&self, ui: &mut egui::Ui, title_text: &str, p: &jobs::Progress, started: Instant) -> bool {
        let t = self.theme.clone();
        {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
            let title = Rect::from_min_size(rect.min, vec2((rect.width() * 0.3).max(220.0), rect.height()));
            let stop = Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(22.0, 20.0));
            let detail = Rect::from_min_max(pos2(stop.left() - 190.0, rect.top()), pos2(stop.left() - 6.0, rect.bottom()));
            let bar = Rect::from_min_max(
                pos2(title.right() + 8.0, rect.center().y - 3.0),
                pos2(detail.left() - 8.0, rect.center().y + 3.0),
            );
            let painter = ui.painter();
            let text = self.elide_middle(painter, title_text, title.width(), self.ui_text(), PLAIN);
            self.text_in(painter, title, false, &text, self.ui_text(), c(t.fg), PLAIN);
            // Bytes if there are any; if not, files.
            let part = match (p.bytes_total, p.files_total) {
                (0, 0) => 0.0,
                (0, files) => p.files_done as f32 / files as f32,
                (bytes, _) => p.bytes_done as f32 / bytes as f32,
            };
            painter.rect_filled(bar, 3, c(t.muted));
            let mut filled = bar;
            filled.set_width(bar.width() * part.clamp(0.0, 1.0));
            painter.rect_filled(filled, 3, c(t.accent));
            let mut text = format!("{} {} {}", p.files_done, self.t("de"), p.files_total);
            let seconds = started.elapsed().as_secs_f64();
            if p.bytes_total > 0 && seconds > 0.5 {
                let speed = format::size((p.bytes_done as f64 / seconds) as u64, self.size_iec, self.lang);
                text.push_str(&format!("  ·  {speed}/s"));
            }
            self.text_in(painter, detail, true, &text, self.ui_text(), c(t.fg_dim), PLAIN);
            self.tool(ui, stop, "close", 12.0, true, false, self.t("Cancelar")).clicked()
        }
    }

    fn dialog_frame(&self) -> egui::Frame {
        let t = &self.theme;
        egui::Frame::NONE
            .fill(c(t.bg_dark))
            .stroke(Stroke::new(1.0, c(t.muted)))
            .corner_radius(look::radius())
            .inner_margin(16)
    }

    /// Buttons that look like buttons: the rest of the window has none framed.
    fn dialog_style(&self, ui: &mut egui::Ui) {
        let t = &self.theme;
        ui.spacing_mut().button_padding = vec2(12.0, 6.0);
        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
        let widgets = &mut ui.visuals_mut().widgets;
        for (state, fill) in [
            (&mut widgets.inactive, t.bg_light),
            (&mut widgets.hovered, t.muted),
            (&mut widgets.active, t.muted),
        ] {
            state.weak_bg_fill = c(fill);
            state.bg_fill = c(fill);
            state.bg_stroke = Stroke::new(1.0, c(t.muted));
        }
    }

    /// OPS-23: the job waits while this is on screen.
    fn conflict_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut asking) = self.asking.take() else { return };
        let (lang, iec, dim) = (self.lang, self.size_iec, c(self.theme.fg_dim));
        let side = |stat: jobs::Stat| {
            let date = format::date_full(stat.mtime, lang);
            match stat.size {
                Some(size) => format!("{}, {date}", format::size(size, iec, lang)),
                None => date,
            }
        };
        let name = &asking.conflict.name;
        // Intro is the default button; Esc cancels the job.
        let mut choice = ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, Key::Enter) {
                Some(Choice::KeepBoth)
            } else if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                Some(Choice::Cancel)
            } else {
                None
            }
        });
        egui::Modal::new(egui::Id::unique("conflicto")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(440.0);
            ui.label(RichText::new(format!("{} «{name}»", self.t("Ya existe"))).size(self.scaled(15.0)).strong());
            ui.add_space(4.0);
            ui.label(format!("{} «{name}».", self.t("En el destino ya hay un elemento llamado")));
            ui.add_space(4.0);
            let detail = format!(
                "{}: {}\n{}: {}",
                self.t("Nuevo"),
                side(asking.conflict.new),
                self.t("Existente"),
                side(asking.conflict.old)
            );
            ui.label(RichText::new(detail).color(dim));
            ui.add_space(8.0);
            ui.checkbox(&mut asking.for_all, self.t("Hacer lo mismo con los demás conflictos"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let buttons = [
                    ("Reemplazar", Choice::Replace),
                    ("Omitir", Choice::Skip),
                    ("Mantener ambos", Choice::KeepBoth),
                    ("Cancelar", Choice::Cancel),
                ];
                for (label, what) in buttons {
                    if ui.button(self.t(label)).clicked() {
                        choice = Some(what);
                    }
                }
            });
        });
        match choice {
            Some(choice) => {
                let _ = asking.reply.send(Answer {
                    choice,
                    for_all: asking.for_all,
                });
            }
            None => self.asking = Some(asking),
        }
    }

    /// OPS-31: «No» is the default.
    fn confirm_delete_dialog(&mut self, ctx: &egui::Context) {
        let (paths, to_trash) = match (self.confirm_delete.take(), self.confirm_trash.take()) {
            (Some(paths), _) => (paths, false),
            (None, Some(paths)) => (paths, true),
            (None, None) => return,
        };
        let title = if to_trash {
            self.t("Mover a la papelera")
        } else {
            self.t("Eliminar definitivamente")
        };
        let question = match paths.as_slice() {
            many if to_trash => self.t("¿Mover %1 elemento(s) a la papelera?").replace("%1", &many.len().to_string()),
            [one] => {
                let name = one.file_name().unwrap_or(one.as_os_str()).to_string_lossy();
                format!("{} «{name}»? {}", self.t("¿Eliminar definitivamente"), self.t("No se puede deshacer."))
            }
            many => format!(
                "{} {} {}",
                self.t("¿Eliminar definitivamente"),
                many.len(),
                self.t("elementos? No se puede deshacer.")
            ),
        };
        let mut answer =
            ctx.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, Key::Enter) || i.consume_key(egui::Modifiers::NONE, Key::Escape)).then_some(false));
        egui::Modal::new(egui::Id::unique("eliminar")).frame(self.dialog_frame()).show(ctx, |ui| {
            self.dialog_style(ui);
            ui.set_width(400.0);
            ui.label(RichText::new(title).size(self.scaled(15.0)).strong());
            ui.add_space(4.0);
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
        match answer {
            Some(true) if to_trash => self.trash(ctx, paths),
            Some(true) => self.start_delete(ctx, paths),
            Some(false) => {}
            None if to_trash => self.confirm_trash = Some(paths),
            None => self.confirm_delete = Some(paths),
        }
    }

    /// OPS-08: the first twelve lines of what went wrong, and how many more.
    fn problems_window(&mut self, ctx: &egui::Context) {
        let mut open = true;
        egui::Window::new(self.t("Hubo problemas"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_max_width(560.0);
                for line in self.problems.iter().take(12) {
                    ui.label(line);
                }
                if self.problems.len() > 12 {
                    ui.label(format!("{} {} {}", self.t("… y"), self.problems.len() - 12, self.t("más")));
                }
            });
        if !open {
            self.problems.clear();
        }
    }

    /// PAN-20: one item is opened or entered. Of several, the files are
    /// opened; the folders will go to tabs when there are tabs.
    fn open_all(&mut self, ctx: &egui::Context, picked: Vec<Entry>) {
        if let [one] = picked.as_slice() {
            self.activate(ctx, one);
            return;
        }
        // Several at once: each folder in a tab of its own; the files
        // together, by application (APP-10).
        let mut files = Vec::new();
        for e in &picked {
            if e.is_dir {
                self.new_tab(ctx, e.path.clone(), false);
            } else {
                files.push(e.path.clone());
            }
        }
        if !self.ui_chooser_files(ctx, &files) {
            self.ui_open_files(ctx, files);
        }
    }

    /// KEY-17: the name of the selected item becomes a text field.
    fn start_rename(&mut self) {
        if self.in_trash() {
            return;
        }
        match self.selected().as_slice() {
            [] => {}
            [e] => {
                let name = e.display_name();
                self.renaming = Some(Renaming {
                    path: e.path.clone(),
                    original: name.clone(),
                    text: name,
                    fresh: true,
                });
                self.scroll_to_current = true;
            }
            _ => self.ui_search_batch_rename(), // REN-01
        }
    }

    /// MOD-51, MOD-52.
    fn rename(&mut self, path: &Path, name: &str) {
        match ops::rename(path, name) {
            Ok(None) => {}
            Ok(Some(new)) => {
                self.note = None;
                self.history.record(Step::Rename(vec![(path.to_owned(), new.clone())]));
                self.ui_places_moved(vec![(path.to_owned(), new.clone())]);
                self.selection.renamed(path, &new);
                if let Some(e) = self.listed.iter_mut().find(|e| e.path == path) {
                    let items = e.items;
                    *e = Entry::read(&new);
                    e.items = items;
                }
                self.arrange();
                self.scroll_to_current = true;
            }
            Err(OpError::Name(e)) => self.note = Some(e.text(self.lang)),
            Err(OpError::Exists(name)) => self.note = Some(format!("{} «{name}».", self.t("Ya existe"))),
            Err(OpError::System(why)) => self.note = Some(format!("{}: {why}", self.t("No se pudo renombrar"))),
        }
    }

    /// OPS-33: a new folder or empty file, selected and with its name ready
    /// to be typed over.
    fn create(&mut self, folder: bool) {
        // PAN-70: not among the results of a search either.
        if self.ui_places_no_new() || self.error.is_some() || self.search.results.is_some() {
            return;
        }
        let made = if folder {
            ops::new_folder(&self.path, self.lang)
        } else {
            ops::new_file(&self.path, self.lang)
        };
        let Ok(path) = made else {
            let text = if folder {
                "No se pudo crear la carpeta (¿sin permisos?)."
            } else {
                "No se pudo crear el archivo (¿sin permisos?)."
            };
            self.note = Some(self.t(text).to_string());
            return;
        };
        self.note = None;
        self.history.record(Step::Create(vec![(path.clone(), folder)]));
        let mut e = Entry::read(&path);
        if folder {
            e.items = Some(0);
        }
        self.listed.retain(|old| old.path != path);
        self.listed.push(e);
        self.arrange();
        // If the filter hides it there is no name to edit.
        if self.shown.iter().any(|e| e.path == path) {
            self.selection.only(&path);
            self.start_rename();
        }
    }

    /// What was typed in the path bar (PATH-05, the local part of it).
    fn submit_path(&mut self, ctx: &egui::Context) {
        let typed = self.path_text.trim().to_string();
        self.path_typing = false;
        if typed.is_empty() {
            return;
        }
        if self.ui_places_typed(ctx, &typed) || self.ui_admin_typed(ctx, &typed) {
            return; // VIRT-01: a virtual place; ADM-20: root's folder
        }
        if typed.contains("://") && !typed.starts_with("file://") {
            self.ui_remote_connect(ctx, &typed); // servers (REM-07)
            return;
        }
        let typed = typed.strip_prefix("file://").unwrap_or(&typed);
        let path = match (typed.strip_prefix('~'), &self.home) {
            (Some(rest), Some(home)) => home.join(rest.trim_start_matches(['/', '\\'])),
            _ => PathBuf::from(typed),
        };
        match std::fs::canonicalize(&path) {
            Ok(p) if p.is_dir() => self.go(ctx, p),
            Ok(p) => {
                // A file: its folder, with it selected.
                if let Some(parent) = p.parent() {
                    self.go(ctx, parent.to_owned());
                    self.selection.only(&p);
                    self.scroll_to_current = true;
                }
            }
            Err(e) => self.note = Some(format!("{}: {e}", path.display())),
        }
    }

    fn open_path_field(&mut self) {
        self.path_typing = true;
        self.path_focus = true;
        self.path_text = self.path.to_string_lossy().into_owned();
    }

    /// KEY-08: another window, of its own, in the personal folder. Each
    /// window being a program of its own, none answers for another's jobs
    /// (FALLO-30).
    fn new_window(&mut self) {
        let folder = self.home.clone().unwrap_or_else(|| self.path.clone());
        if self.fake_bin.is_some() {
            self.opened.push(folder); // a test starts nothing
            return;
        }
        let started = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg(&folder).spawn());
        if let Err(e) = started {
            self.note = Some(format!("{}: {e}", self.t("Ventana nueva")));
        }
    }

    // ---- keyboard ----

    fn keys(&mut self, ctx: &egui::Context) {
        // A question on screen takes the keys; so does an open menu, which
        // closes with Esc (it was taken here before the menu saw it).
        if self.asking.is_some() || self.confirm_delete.is_some() || self.confirm_trash.is_some() {
            return;
        }
        if egui::Popup::is_any_open(ctx) {
            return;
        }
        if self.ui_admin_keys(ctx)
            || self.ui_term_keys(ctx)
            || self.ui_settings_keys(ctx)
            || self.ui_open_keys(ctx)
            || self.ui_places_keys(ctx)
            || self.ui_search_keys(ctx)
            || self.ui_media_keys(ctx)
            || self.ui_tools_keys(ctx)
            || self.ui_remote_keys(ctx)
        {
            return;
        }
        let pressed = |m: egui::Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let (none, alt, ctrl, shift) = (egui::Modifiers::NONE, egui::Modifiers::ALT, egui::Modifiers::COMMAND, egui::Modifiers::SHIFT);
        // These work from a text field too.
        if pressed(ctrl, Key::L) {
            self.open_path_field();
        } else if pressed(ctrl, Key::F) {
            self.filter_open = true;
            self.filter_focus = true;
        } else if pressed(none, Key::F9) {
            self.toggle_sidebar();
        } else if pressed(none, Key::Escape) {
            if self.dragging.is_some() {
                self.dragging = None; // what was being dragged stays where it was
            } else if self.renaming.is_some() {
                self.renaming = None; // MOD-51: Esc leaves the name as it was
            } else if self.path_typing {
                self.path_typing = false;
            } else if self.filter_open {
                self.close_filter();
            }
        }
        // The rest go to a text field while one has the focus. Ctrl+C, X
        // and V reach it as the «copy», «cut» and «paste» it listens for.
        if ctx.text_edit_focused() {
            let event = if pressed(ctrl, Key::C) {
                Some(egui::Event::Copy)
            } else if pressed(ctrl, Key::X) {
                Some(egui::Event::Cut)
            } else if pressed(ctrl, Key::V) {
                self.system_clip.as_mut().and_then(|clip| clip.text()).map(egui::Event::Paste)
            } else {
                None
            };
            if let Some(event) = event {
                ctx.input_mut(|i| i.events.push(event));
            }
            return;
        }
        // OPS-84: the toolkit is told to leave these keys alone (`run`).
        // UND; with Shift first, or Ctrl+Z would take it.
        if pressed(ctrl | shift, Key::Z) || pressed(ctrl, Key::Y) {
            self.acts.push(Act::Redo);
        } else if pressed(ctrl, Key::Z) {
            self.acts.push(Act::Undo);
        }
        if pressed(shift, Key::F10) || pressed(none, Key::Menu) {
            // KEY: the menu of the item being worked on, by it; with
            // nothing selected, the folder's.
            let item = self.selection.current().filter(|p| self.selection.contains(p)).map(Path::to_path_buf);
            self.scroll_to_current = item.is_some();
            self.key_menu = Some((item, false));
        }
        if pressed(ctrl | shift, Key::C) {
            self.acts.push(Act::CopyPaths); // OPS-84; before Ctrl+C, which it would also be
        } else if pressed(ctrl, Key::C) {
            self.acts.push(Act::Copy);
        } else if pressed(ctrl, Key::X) {
            self.acts.push(Act::Cut);
        } else if pressed(ctrl, Key::V) {
            self.acts.push(Act::Paste);
        }
        // KEY-04 to 07; with Shift first, or Ctrl+Tab would take it.
        if pressed(ctrl | shift, Key::Tab) || pressed(ctrl, Key::PageUp) {
            self.step_tab(ctx, -1);
        } else if pressed(ctrl, Key::Tab) || pressed(ctrl, Key::PageDown) {
            self.step_tab(ctx, 1);
        } else if pressed(ctrl, Key::T) {
            self.new_tab(ctx, self.path.clone(), true);
        } else if pressed(ctrl, Key::W) {
            self.close_tab(ctx, self.tab);
        } else if pressed(none, Key::F3) {
            self.toggle_split(ctx);
        } else if pressed(none, Key::F6) {
            self.switch_pane();
        } else if pressed(ctrl, Key::Q) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if pressed(alt, Key::Home) {
            if let Some(home) = self.home.clone() {
                self.go(ctx, home); // KEY-03
            }
        } else if pressed(ctrl, Key::Enter) {
            self.acts.push(Act::OpenInTabs); // KEY-41; before Intro alone
        } else if pressed(ctrl, Key::R) {
            self.reload(ctx); // KEY-09
        }
        if pressed(alt, Key::ArrowLeft) {
            self.go_back(ctx);
        } else if pressed(alt, Key::ArrowRight) {
            self.go_forward(ctx);
        } else if pressed(alt, Key::ArrowUp) || pressed(none, Key::Backspace) {
            self.go_up(ctx);
        } else if pressed(none, Key::F5) {
            self.reload(ctx);
        } else if pressed(ctrl, Key::H) {
            self.toggle_hidden();
        } else if pressed(ctrl | shift, Key::N) {
            // Before Ctrl+N: a shortcut without Shift also matches with it.
            self.acts.push(Act::NewFolder);
        } else if pressed(ctrl, Key::N) {
            self.new_window();
        } else if pressed(ctrl | shift, Key::I) {
            self.acts.push(Act::Invert);
        } else if pressed(ctrl, Key::A) {
            self.acts.push(Act::SelectAll);
        } else if pressed(none, Key::F2) {
            self.acts.push(Act::Rename);
        } else if pressed(ctrl, Key::Plus) || pressed(ctrl, Key::Equals) {
            self.zoom(1);
        } else if pressed(ctrl, Key::Minus) {
            self.zoom(-1);
        } else if pressed(none, Key::Enter) {
            self.acts.push(Act::OpenSelected);
        } else if pressed(shift, Key::Delete) {
            // Before Supr alone, which would also match and send it to the trash.
            self.acts.push(Act::DeleteForGood);
        } else if pressed(none, Key::Delete) {
            self.acts.push(Act::TrashSelected);
        }
        for (k, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].into_iter().enumerate() {
            if pressed(ctrl, key) {
                if let Some(v) = VIEWS[k].2 {
                    self.set_view(v);
                }
            }
        }
        // KEY-46: the arrows move the current item, a row at a time up and
        // down; with Shift they stretch the selection.
        // The tree and the columns have keys of their own (KEY-47).
        for key in [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End] {
            let theirs = matches!((self.view, key), (View::Tree, Key::ArrowLeft | Key::ArrowRight) | (View::Columns, _));
            if theirs && pressed(none, key) {
                self.step_in_levels(ctx, key);
                self.scroll_to_current = true;
                return;
            }
        }
        if self.ui_places_group_keys(ctx) {
            self.scroll_to_current = true; // GRP-07: up and down across the groups
            return;
        }
        let (row, page, across) = (self.per_row as i64, (self.per_row * self.page_rows.max(1)) as i64, self.across.max(1) as i64);
        let moves = [
            (Key::ArrowRight, across),
            (Key::ArrowLeft, -across),
            (Key::ArrowDown, row),
            (Key::ArrowUp, -row),
            (Key::PageDown, page),
            (Key::PageUp, -page),
            (Key::End, i64::MAX),
            (Key::Home, i64::MIN),
        ];
        let step = ctx.input_mut(|i| {
            let extend = i.modifiers.shift;
            moves.into_iter().find_map(|(key, by)| {
                if i.consume_key(none, key) {
                    Some((by, extend, false))
                } else {
                    i.consume_key(ctrl, key).then_some((by, false, true))
                }
            })
        });
        match step {
            // With Ctrl the current item moves and the selection stays.
            Some((by, _, true)) => self.selection.walk(&self.shown, by),
            Some((by, extend, false)) => self.selection.step(&self.shown, by, extend),
            None => {}
        }
        self.scroll_to_current |= step.is_some();
        if pressed(ctrl, Key::Space) {
            self.selection.toggle_current();
        }
    }

    fn close_filter(&mut self) {
        self.filter_open = false;
        self.filter_text.clear();
        self.filter.set_text("");
        self.ui_search_closed();
        self.arrange();
    }

    // ---- buttons and menus ----

    /// A button with one of Luna's drawings (THM-27, «botón de herramienta»):
    /// see-through, lighter under the pointer, marked when checked.
    #[allow(clippy::too_many_arguments)]
    fn tool(&self, ui: &mut egui::Ui, rect: Rect, icon: &str, icon_px: f32, enabled: bool, checked: bool, tip: &str) -> Response {
        self.tool_text(ui, rect, icon, icon_px, enabled, checked, tip, None)
    }

    /// The same with its name after the icon (WIN-24).
    #[allow(clippy::too_many_arguments)]
    fn tool_text(&self, ui: &mut egui::Ui, rect: Rect, icon: &str, icon_px: f32, enabled: bool, checked: bool, tip: &str, label: Option<&str>) -> Response {
        let resp = ui.interact(
            rect,
            ui.scope_id().with(("boton", icon, rect.left() as i32)),
            if enabled { Sense::click() } else { Sense::hover() },
        );
        let p = ui.painter();
        if checked || (enabled && resp.is_pointer_button_down_on()) {
            p.rect_filled(rect, look::radius_small(), look::selection(&self.theme));
        } else if enabled && resp.hovered() {
            p.rect_filled(rect, look::radius_small(), look::hover(&self.theme));
        }
        // ICO-09: a disabled icon is the same one at 110/255.
        let color = if enabled { c(self.theme.fg) } else { alpha(self.theme.fg, 110) };
        let Some(label) = label else {
            lineicons::paint(p, Rect::from_center_size(rect.center(), vec2(icon_px, icon_px)), icon, color);
            return resp.on_hover_text(tip);
        };
        let square = rect.height() + 2.0;
        lineicons::paint(
            p,
            Rect::from_center_size(pos2(rect.left() + square / 2.0, rect.center().y), vec2(icon_px, icon_px)),
            icon,
            color,
        );
        let text = self.galley(p, label, self.ui_text(), color, PLAIN);
        p.galley(pos2(rect.left() + square - 2.0, rect.center().y - text.size().y / 2.0), text, color);
        resp.on_hover_text(tip)
    }

    /// A shortcut as the language names its keys: «Ctrl+Mayús+N» is
    /// written in the code, «Ctrl+Shift+N» is shown in English.
    fn keys_text<'a>(&self, keys: &'a str) -> std::borrow::Cow<'a, str> {
        if self.lang == Lang::Es || !["Mayús", "Intro", "Supr", "Retroceso", "Espacio"].iter().any(|k| keys.contains(k)) {
            return keys.into();
        }
        keys.replace("Mayús", "Shift")
            .replace("Intro", "Enter")
            .replace("Supr", "Del")
            .replace("Retroceso", "Backspace")
            .replace("Espacio", "Space")
            .into()
    }

    /// An entry of a menu: drawing, text and, at the right, its shortcut.
    /// A menu row's height: 28 px, more when the text is big (THM-22).
    pub(super) fn menu_row_h(&self) -> f32 {
        28f32.max((self.ui_text() * 1.7).round())
    }

    fn menu_row(&self, ui: &mut egui::Ui, icon: &str, text: &str, shortcut: &str, enabled: bool) -> bool {
        let paint = |p: &Painter, rect: Rect, fg: Color32| {
            if !icon.is_empty() {
                lineicons::paint(p, rect, icon, fg);
            }
        };
        self.menu_row_painted(ui, &paint, text, shortcut, enabled)
    }

    /// A menu row for a folder: its icon as the sidebar would draw it, in
    /// the icon style (as Luna's `Icons::forFolder` and `place`).
    pub(super) fn menu_folder_row(&self, ui: &mut egui::Ui, folder: &Path, text: &str) -> bool {
        let paint = |p: &Painter, rect: Rect, _fg: Color32| self.ui_look_folder_icon(p, rect, folder);
        self.menu_row_painted(ui, &paint, text, "", true)
    }

    fn menu_row_painted(&self, ui: &mut egui::Ui, icon: &dyn Fn(&Painter, Rect, Color32), text: &str, shortcut: &str, enabled: bool) -> bool {
        let (rect, resp) = ui.allocate_exact_size(
            vec2(ui.available_width().max(250.0), self.menu_row_h()),
            if enabled { Sense::click() } else { Sense::hover() },
        );
        let t = &self.theme;
        let p = ui.painter();
        if enabled && resp.hovered() {
            p.rect_filled(rect, look::radius_small(), look::selection(t));
        }
        let (fg, dim) = if enabled {
            (c(t.fg), c(t.fg_dim))
        } else {
            (alpha(t.fg, 110), alpha(t.fg_dim, 110))
        };
        icon(p, Rect::from_center_size(rect.left_center() + vec2(16.0, 0.0), vec2(16.0, 16.0)), fg);
        self.text(p, rect.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, text, self.ui_text(), fg, PLAIN);
        if !shortcut.is_empty() {
            let shortcut = self.keys_text(shortcut);
            self.text(
                p,
                rect.right_center() - vec2(10.0, 0.0),
                Align2::RIGHT_CENTER,
                &shortcut,
                self.ui_text(),
                dim,
                PLAIN,
            );
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, enabled, text));
        let clicked = resp.clicked();
        if clicked {
            ui.close();
        }
        clicked
    }

    /// UND-09: «Deshacer mover «a.txt»» and «Rehacer …», always there,
    /// greyed when there is nothing to undo or a step is under way (UND-07).
    fn undo_rows(&mut self, ui: &mut egui::Ui) {
        let (undo, redo) = (self.history.undo_label(self.lang), self.history.redo_label(self.lang));
        let free = !self.undo_busy;
        if self.menu_row(ui, "restore", undo.as_deref().unwrap_or(self.t("Deshacer")), "Ctrl+Z", free && undo.is_some()) {
            self.acts.push(Act::Undo);
        }
        if self.menu_row(
            ui,
            "history",
            redo.as_deref().unwrap_or(self.t("Rehacer")),
            "Ctrl+Mayús+Z",
            free && redo.is_some(),
        ) {
            self.acts.push(Act::Redo);
        }
    }

    fn menu_line(&self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
        ui.painter()
            .hline(rect.shrink2(vec2(6.0, 0.0)).x_range(), rect.center().y, Stroke::new(1.0, c(self.theme.muted)));
    }

    /// The window menu (MNU-60), in Luna's order. What the Rust version cannot
    /// do yet is there, greyed.
    fn window_menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.set_min_width(270.0);
        if self.menu_row(ui, "newtab", self.t("Ventana nueva"), "Ctrl+N", true) {
            self.new_window();
        }
        if self.menu_row(ui, "newtab", self.t("Pestaña nueva"), "Ctrl+T", true) {
            self.new_tab(&ctx, self.path.clone(), true);
        }
        if self.menu_row(ui, "newfolder", self.t("Nueva carpeta"), "Ctrl+Mayús+N", !self.ui_places_no_new()) {
            self.acts.push(Act::NewFolder);
        }
        self.menu_line(ui);
        self.undo_rows(ui);
        self.menu_line(ui);
        let hidden_icon = if self.filter.show_hidden { "check" } else { "hidden" };
        if self.menu_row(ui, hidden_icon, self.t("Mostrar archivos ocultos"), "Ctrl+H", true) {
            self.toggle_hidden();
        }
        if self.menu_row(ui, "trash", self.t("Ir a la papelera"), "", self.trash.is_some()) {
            if let Some(t) = self.trash.clone() {
                self.go(&ctx, t);
            }
        }
        if self.menu_row(ui, "recent", self.t("Recientes"), "", true) {
            self.go(&ctx, PathBuf::from("recent:///"));
        }
        if self.menu_row(ui, "star", self.t("Destacados"), "", true) {
            self.go(&ctx, PathBuf::from("starred:///"));
        }
        if self.menu_row(ui, "search", self.t("Ir a una carpeta…"), "Ctrl+P", true) {
            self.acts.push(Act::UiSearch(ui_search::Act::Jump)); // MNU-60, JMP-01
        }
        if self.menu_row(ui, "network", self.t("Conectar a un servidor…"), "", luna_platform::remote::SUPPORTED) {
            self.acts.push(Act::UiRemote(ui_remote::Act::Dialog)); // REM-07
        }
        self.menu_line(ui);
        if self.menu_row(ui, "icons", self.t("Barra superior…"), "", true) {
            // MNU-60: the header's menu, where the pointer is.
            let at = ui.ctx().pointer_latest_pos().unwrap_or_default();
            self.header_menu = Some((at, false));
        }
        if self.menu_row(ui, "settings", self.t("Ajustes…"), "Ctrl+,", true) {
            self.open_settings(0);
        }
        // The themes hang from here too: luna-rs has many to try.
        let theme_label = self.t("Tema");
        ui.spacing_mut().button_padding = vec2(10.0, 6.0);
        ui.menu_button(self.menu_text(theme_label), |ui| self.theme_menu(ui));
        if self.menu_row(ui, "info", self.t("Atajos de teclado"), "", true) {
            self.open_shortcuts();
        }
        if self.menu_row(ui, "star", self.t("Acerca de Luna"), "", true) {
            self.about_open = true;
        }
    }

    /// The themes, by where they come from; inside each group, dark and light apart.
    fn theme_menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut chosen: Option<String> = None;
        let current = self.theme.name.clone();
        let swatch = |ui: &mut egui::Ui, t: &Theme, label: &str, chosen: &mut Option<String>| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(34.0, 14.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, 3, c(t.bg));
                p.rect_stroke(rect, 3, Stroke::new(1.0, c(t.muted)), egui::StrokeKind::Inside);
                for (k, col) in [t.accent, t.red, t.green, t.blue].into_iter().enumerate() {
                    p.circle_filled(rect.left_center() + vec2(6.0 + k as f32 * 7.5, 0.0), 2.6, c(col));
                }
                if ui.selectable_label(t.name == current, label).clicked() {
                    *chosen = Some(t.name.clone());
                }
            });
        };
        if let Some(sys) = self.themes.iter().find(|t| t.family == Family::System).cloned() {
            swatch(ui, &sys, self.t("Sistema (Omarchy)"), &mut chosen);
            ui.separator();
        }
        let groups = [
            (Family::Open, "Temas libres"),
            (Family::Julio, "Temas de Julio"),
            (Family::Omarchy, "Temas de Omarchy"),
        ];
        for (family, title) in groups {
            let of: Vec<Theme> = self.themes.iter().filter(|t| t.family == family).cloned().collect();
            if of.is_empty() {
                continue;
            }
            ui.menu_button(self.t(title), |ui| {
                egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
                    for (light, sub) in [(false, "Oscuros"), (true, "Claros")] {
                        if !of.iter().any(|t| t.light == light) {
                            continue;
                        }
                        ui.label(RichText::new(self.t(sub)).small().color(c(self.theme.fg_dim)));
                        for t in of.iter().filter(|t| t.light == light) {
                            swatch(ui, t, &t.name, &mut chosen);
                        }
                        ui.add_space(4.0);
                    }
                });
            });
        }
        if let Some(name) = chosen {
            self.set_theme(&ctx, &name);
        }
    }

    /// The menu of the view button of the status bar (MNU-71).
    fn view_menu(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.set_min_width(250.0);
        for (k, (icon, name, view)) in VIEWS.into_iter().enumerate() {
            let current = view == Some(self.view);
            let shortcut = format!("Ctrl+{}", k + 1);
            if self.menu_row(ui, if current { "check" } else { icon }, self.t(name), &shortcut, view.is_some()) {
                if let Some(v) = view {
                    self.set_view(v);
                }
            }
        }
        self.menu_line(ui);
        if self.menu_row(ui, "zoomin", self.t("Iconos más grandes"), "Ctrl++", true) {
            self.zoom(1);
        }
        if self.menu_row(ui, "zoomout", self.t("Iconos más pequeños"), "Ctrl+-", true) {
            self.zoom(-1);
        }
        let hidden_icon = if self.filter.show_hidden { "check" } else { "hidden" };
        if self.menu_row(ui, hidden_icon, self.t("Mostrar archivos ocultos"), "Ctrl+H", true) {
            self.toggle_hidden();
        }
        self.ui_places_group_menu(ui);
    }

    // ---- header ----

    /// WIN-20: menu | back forward up | path | search, or the order
    /// `toolbar/layout` gives (SET-06). Icons of 20 px in buttons of 38×36
    /// (WIN-23), groups 8 px apart (WIN-22). What comes after the path goes
    /// against the right edge; the path takes what is left.
    fn header(&mut self, ui: &mut egui::Ui) {
        let h = self.toolbar_icon() + 16.0; // WIN-23
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let window_w = self.window_w; // (as cards the header is narrower than the window)
        let narrow = window_w < 560.0; // WIN-25, WIN-26
        let name = self.galley(ui.painter(), "Luna", self.ui_text(), c(self.theme.fg), BOLD);
        let logo_w = if narrow { 38.0 } else { 8.0 + 18.0 + 5.0 + name.size().x + 5.0 + 7.0 + 8.0 };
        // WIN-24: 0 only icons; 1 icon and text, while the window has 720 px;
        // 2 together, each group in a pill with a border and nothing between.
        let style = luna_core::setkeys::int(&self.settings, "toolbar/style");
        let (with_text, joined) = (style == 1 && window_w >= 720.0, style == 2);

        let layout = luna_core::setkeys::toolbar::read(&self.settings);
        let shown: Vec<&str> = layout
            .iter()
            .map(String::as_str)
            .filter(|item| !item.starts_with('-') && !(narrow && *item == "forward"))
            .collect();
        let at_path = shown.iter().position(|item| *item == "path").unwrap_or(shown.len());
        let (before, after) = shown.split_at(at_path);
        let after = after.get(1..).unwrap_or_default();
        let text_w = |item: &str| match Self::header_label(item) {
            Some(label) if with_text => self.galley(ui.painter(), self.t(label), self.ui_text(), c(self.theme.fg), PLAIN).size().x + 6.0,
            _ => 0.0,
        };
        // (Luna 1.5.1 leaves 18 px after the logo, not the 8 of WIN-22.)
        let width = |item: &str, next_to_logo: bool| match item {
            "menu" => logo_w,
            "|" if next_to_logo && !narrow => 18.0,
            "|" => 8.0,
            _ if joined => h,
            _ => h + 4.0 + text_w(item),
        };
        let place = |items: &[&'static str], mut x: f32| -> Vec<(&'static str, Rect)> {
            let mut placed = Vec::new();
            for (k, item) in items.iter().enumerate() {
                let w = width(item, k > 0 && items[k - 1] == "menu");
                placed.push((*item, Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()))));
                x += w;
            }
            placed
        };
        // The names of the layout live as long as the table they come from.
        let known = |items: &[&str]| -> Vec<&'static str> {
            items
                .iter()
                .filter_map(|item| ["menu", "|", "back", "forward", "up", "search"].into_iter().find(|k| k == item))
                .collect()
        };
        let (before, after) = (known(before), known(after));
        let left = place(&before, rect.left());
        let x = left.last().map_or(rect.left(), |(_, r)| r.right());
        let tail: f32 = place(&after, 0.0).iter().map(|(_, r)| r.width()).sum();
        // The last button ends at the edge: its 2 px of air are not needed there.
        let ends_in_button = !joined && after.last().is_some_and(|item| !matches!(*item, "menu" | "|"));
        let right = place(&after, rect.right() - tail + if ends_in_button { 2.0 } else { 0.0 });
        let bar_end = right.first().map_or(rect.right(), |(_, r)| r.left());
        let bar = Rect::from_min_max(pos2(x + 5.0, rect.top()), pos2(bar_end - if joined { 6.0 } else { 0.0 }, rect.bottom()));
        if bar.width() > 60.0 {
            self.path_bar(ui, bar);
        }
        // WIN-31: a right click on a button or a group (not the path).
        let right_click = ui.input(|i| i.pointer.secondary_clicked().then(|| i.pointer.interact_pos()).flatten());
        if let Some(at) = right_click.filter(|at| rect.contains(*at) && !(bar.width() > 60.0 && bar.contains(*at))) {
            self.header_menu = Some((at, false));
        }
        for side in [left, right] {
            if joined {
                // One pill around each run of buttons.
                let mut run: Option<Rect> = None;
                let border = Stroke::new(1.0, c(self.theme.muted));
                let close = |run: &mut Option<Rect>| {
                    if let Some(r) = run.take() {
                        ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), look::radius_small(), self.ui_look_field());
                        ui.painter()
                            .rect_stroke(r.shrink2(vec2(0.0, 1.0)), look::radius_small(), border, egui::StrokeKind::Inside);
                    }
                };
                for (item, r) in &side {
                    if matches!(*item, "menu" | "|") {
                        close(&mut run);
                    } else {
                        run = Some(run.map_or(*r, |all| all.union(*r)));
                    }
                }
                close(&mut run);
            }
            for (item, r) in side {
                self.header_item(ui, item, r, narrow, with_text, joined);
            }
        }
    }

    /// MNU-70: the header's menu, as Luna 1.5.1's `headerMenu`.
    fn header_menu_show(&mut self, ctx: &egui::Context) {
        let Some((at, opened)) = self.header_menu else { return };
        let id = egui::Id::unique("menu-cabecera");
        let popup = egui::Popup::new(id, ctx.clone(), at, egui::LayerId::new(egui::Order::Foreground, id))
            .kind(egui::PopupKind::Menu)
            .layout(egui::Layout::top_down_justified(egui::Align::Min))
            .style(egui::containers::menu::menu_style)
            .width(250.0)
            .open_memory((!opened).then_some(egui::SetOpenCommand::Bool(true)));
        self.header_menu = Some((at, true));
        let shown = popup.show(|ui| self.header_menu_rows(ui));
        if shown.is_none() {
            self.header_menu = None;
        }
    }

    fn header_menu_rows(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.set_min_width(250.0);
        let ctx = ui.ctx().clone();
        let check = |on: bool| if on { "check" } else { "" };
        for (title, key, options) in [
            ("Estilo de la barra", "toolbar/style", ["Solo iconos", "Iconos y texto", "Iconos juntos"]),
            ("Tamaño de los iconos", "toolbar/iconSize", ["Pequeños", "Medianos", "Grandes"]),
        ] {
            self.menu_section(ui, title);
            let now = luna_core::setkeys::int(&self.settings, key);
            for (k, option) in options.into_iter().enumerate() {
                if self.menu_row(ui, check(now == k as i64), self.t(option), "", true) {
                    self.settings.set(key, k as i64);
                    self.settings_changed(&ctx);
                    ui.close();
                }
            }
        }
        self.menu_section(ui, "Botones");
        let layout = luna_core::setkeys::toolbar::read(&self.settings);
        for (item, name) in [("back", "Atrás"), ("forward", "Adelante"), ("up", "Carpeta superior"), ("search", "Buscar")] {
            let shown = layout.iter().any(|i| i == item);
            if self.menu_row(ui, check(shown), self.t(name), "", true) {
                // Hidden, it keeps its place.
                let mut layout = layout.clone();
                if let Some(i) = layout.iter_mut().find(|i| luna_core::setkeys::toolbar::name(i) == item) {
                    *i = if shown { format!("-{item}") } else { item.to_string() };
                }
                self.settings.set_list("toolbar/layout", &luna_core::setkeys::toolbar::normalize(&layout));
                self.settings_changed(&ctx);
                ui.close();
            }
        }
        self.menu_line(ui);
        if self.menu_row(ui, "settings", self.t("Ordenar y agrupar botones…"), "", true) {
            self.open_settings(ui_settings::PAGE_TOOLBAR);
            ui.close();
        }
    }

    /// A section's title in a menu: dimmed, small, in bold, with a line
    /// before it unless it is the first.
    fn menu_section(&self, ui: &mut egui::Ui, title: &'static str) {
        if ui.min_rect().height() > 1.0 {
            self.menu_line(ui);
        }
        let size = self.ui_text() * 0.85;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (size * 2.0).round()), Sense::hover());
        let text = self.t(title);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
        let g = self.galley(ui.painter(), text, size, c(self.theme.fg_dim), BOLD);
        ui.painter()
            .galley(pos2(rect.left() + 10.0, rect.center().y - g.size().y / 2.0), g, c(self.theme.fg_dim));
    }

    /// WIN-62: is the window narrow and the sidebar set to hide then?
    fn sidebar_hides(&self) -> bool {
        self.window_w < 720.0 && luna_core::setkeys::flag(&self.settings, "sidebar/autoHide")
    }

    /// Whether the sidebar is drawn: `sidebar/visible`, or what F9 last said
    /// while the window is narrow and it hides by itself (WIN-62).
    pub(super) fn sidebar_shown(&self) -> bool {
        if self.sidebar_hides() {
            self.narrow_sidebar.unwrap_or(false)
        } else {
            self.sidebar_visible
        }
    }

    /// F9 and its button: in a narrow window that hides it, only for now;
    /// otherwise it is the setting that changes.
    fn toggle_sidebar(&mut self) {
        if self.sidebar_hides() {
            self.narrow_sidebar = Some(!self.sidebar_shown());
        } else {
            self.sidebar_visible = !self.sidebar_visible;
            self.save_settings();
        }
    }

    /// `look/viewFontPt` (SET-13): the size of the names in the views, in
    /// pixels; 0 is the usual one.
    pub(super) fn view_text(&self) -> f32 {
        let points = luna_core::setkeys::readable_points(luna_core::setkeys::decimal(&self.settings, "look/viewFontPt"));
        if points > 0.0 {
            (points * 4.0 / 3.0) as f32
        } else {
            self.ui_text()
        }
    }

    /// `sidebar/fontPt` (SET-16): the same for the sidebar, «a little smaller» with 0.
    pub(super) fn side_text(&self) -> f32 {
        let points = luna_core::setkeys::readable_points(luna_core::setkeys::decimal(&self.settings, "sidebar/fontPt"));
        if points > 0.0 {
            (points * 4.0 / 3.0) as f32
        } else {
            self.scaled(SIDE_TEXT)
        }
    }

    /// WIN-23: `toolbar/iconSize` 0, 1, 2 = icons of 16, 20, 24 px.
    fn toolbar_icon(&self) -> f32 {
        [16.0, 20.0, 24.0][luna_core::setkeys::int(&self.settings, "toolbar/iconSize").clamp(0, 2) as usize]
    }

    /// WIN-24: what a button of the header says with the style «icon and text».
    fn header_label(item: &str) -> Option<&'static str> {
        match item {
            "back" => Some("Atrás"),
            "forward" => Some("Adelante"),
            "up" => Some("Subir"),
            "search" => Some("Buscar"),
            _ => None,
        }
    }

    /// One thing of the header in its place: the logo with the menu, or a button.
    fn header_item(&mut self, ui: &mut egui::Ui, item: &str, place: Rect, narrow: bool, with_text: bool, joined: bool) {
        if item == "menu" {
            return self.header_logo(ui, place, narrow);
        }
        let ctx = ui.ctx().clone();
        let icon = self.toolbar_icon();
        // WIN-23: h+2 wide with 2 px of air; together, h wide and h−2 high.
        let button = if joined {
            place.shrink2(vec2(0.0, 1.0))
        } else {
            Rect::from_min_size(place.min, vec2(place.width() - 2.0, place.height()))
        };
        let (enabled, checked, tip) = match item {
            "back" => (!self.back.is_empty(), false, "Atrás (Alt+←)"),
            "forward" => (!self.forward.is_empty(), false, "Adelante (Alt+→)"),
            "up" => (
                self.path.parent().is_some() && self.ui_admin_up() != Some(None),
                false,
                "Carpeta superior (Alt+↑)",
            ),
            "search" => (true, self.filter_open, "Buscar (Ctrl+F)"),
            _ => return, // a separator: only air
        };
        let label = Self::header_label(item).filter(|_| with_text).map(|l| self.t(l));
        if !self.tool_text(ui, button, item, icon, enabled, checked, self.t(tip), label).clicked() {
            return;
        }
        match item {
            "back" => self.go_back(&ctx),
            "forward" => self.go_forward(&ctx),
            "up" => self.go_up(&ctx),
            _ if self.filter_open => self.close_filter(), // WIN-29
            _ => {
                self.filter_open = true;
                self.filter_focus = true;
            }
        }
    }

    /// The logo button: Luna's icon and «Luna ▾» in bold; it opens the menu.
    fn header_logo(&mut self, ui: &mut egui::Ui, logo: Rect, narrow: bool) {
        let t = self.theme.clone();
        let name = self.galley(ui.painter(), "Luna", self.ui_text(), c(t.fg), BOLD);
        let resp = ui
            .interact(logo, ui.scope_id().with("logo"), Sense::click())
            .on_hover_text(self.t("Menú de Luna"));
        let p = ui.painter().clone();
        if resp.hovered() || resp.is_pointer_button_down_on() {
            p.rect_filled(logo.shrink2(vec2(0.0, 2.0)), look::radius_small(), look::hover(&t));
        }
        self.icons
            .paint_logo(&p, Rect::from_center_size(logo.left_center() + vec2(17.0, 0.0), vec2(18.0, 18.0)));
        if !narrow {
            let at = pos2(logo.left() + 31.0, logo.center().y - name.size().y / 2.0);
            let end = at.x + name.size().x;
            p.galley(at, name, c(t.fg));
            let tip = pos2(end + 8.5, logo.center().y + 3.0);
            p.add(egui::Shape::convex_polygon(
                vec![tip + vec2(-3.5, -4.5), tip + vec2(3.5, -4.5), tip],
                c(t.fg),
                Stroke::NONE,
            ));
        }
        egui::Popup::menu(&resp).show(|ui| self.window_menu(ui));
    }

    /// PATH-08: «Carpeta personal» and what hangs from it, or the disk and
    /// every folder down to here.
    fn crumbs(&self) -> Vec<Crumb> {
        if let Some(crumbs) = self.ui_admin_crumbs() {
            return crumbs; // PATH-08: «Administrador» and root's folders
        }
        if let Some(place) = self.ui_places_crumb() {
            return vec![place]; // VIRT-02: a virtual place or the trash, by its name
        }
        let mut out = Vec::new();
        let mut rest: Vec<PathBuf> = Vec::new();
        let mut at = Some(self.path.as_path());
        while let Some(p) = at {
            if Some(p) == self.home.as_deref() {
                out.push(Crumb {
                    label: self.t("Carpeta personal").to_string(),
                    path: p.to_owned(),
                    icon: Some("home"), // ICO-24
                });
                break;
            }
            if let Some(label) = self.ui_remote_crumb(p) {
                out.push(Crumb {
                    label,
                    path: p.to_owned(),
                    icon: Some("network"),
                }); // PATH-08: a server
                break;
            }
            if p.parent().is_none() {
                // The root: only the disk's drawing, or the drive's letter on Windows.
                let label = if cfg!(windows) {
                    p.to_string_lossy().trim_end_matches('\\').to_string()
                } else {
                    String::new()
                };
                out.push(Crumb {
                    label,
                    path: p.to_owned(),
                    icon: Some("drive"),
                });
                break;
            }
            rest.push(p.to_owned());
            at = p.parent();
        }
        for p in rest.into_iter().rev() {
            let label = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            out.push(Crumb { label, path: p, icon: None });
        }
        out
    }

    /// PATH-01: 36 px high, with a border and the global radius; the path as
    /// buttons or as a text field, and two buttons at its right.
    fn path_bar(&mut self, ui: &mut egui::Ui, bar: Rect) {
        let ctx = ui.ctx().clone();
        let t = self.theme.clone();
        let typing = self.pathbar_text || self.path_typing;
        let p = ui.painter().clone();
        p.rect_filled(bar, look::radius(), self.ui_look_field()); // THM-30
        let border = if typing { t.accent } else { t.muted };
        p.rect_stroke(bar, look::radius(), Stroke::new(1.0, c(border)), egui::StrokeKind::Inside);

        // The buttons, from the right: text or buttons, and connect (hidden under 300 px).
        let mut right = bar.right() - 4.0;
        let button = |right: &mut f32| {
            let r = Rect::from_min_size(pos2(*right - 36.0, bar.top() + 4.0), vec2(36.0, 28.0));
            *right -= 40.0;
            r
        };
        let (icon, tip) = if self.pathbar_text {
            ("crumbs", "Mostrar la ruta como botones")
        } else {
            ("edit", "Escribir la ruta (Ctrl+L)")
        };
        if self.tool(ui, button(&mut right), icon, 18.0, true, false, self.t(tip)).clicked() {
            self.pathbar_text = !self.pathbar_text;
            self.path_typing = false;
            if self.pathbar_text {
                self.open_path_field();
                self.path_typing = false;
            }
            self.save_settings();
        }
        if bar.width() >= 300.0
            && luna_platform::remote::SUPPORTED
            && self
                .tool(
                    ui,
                    button(&mut right),
                    "network",
                    18.0,
                    true,
                    false,
                    self.t("Conectar a un servidor (SSH, FTP, SMB…)"),
                )
                .clicked()
        {
            self.acts.push(Act::UiRemote(ui_remote::Act::Dialog)); // REM-07
        }
        let area = Rect::from_min_max(bar.left_top() + vec2(4.0, 0.0), pos2(right, bar.bottom()));

        if typing {
            if self.pathbar_text && !self.path_focus && !ctx.text_edit_focused() {
                self.path_text = self.path.to_string_lossy().into_owned(); // PATH-07: only while not writing
            }
            let hint = self.t("Ruta o dirección (sftp://usuario@servidor, smb://, ftp://)");
            let size = self.ui_text();
            let edit = egui::TextEdit::singleline(&mut self.path_text)
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(size))
                .text_color(c(t.fg))
                .hint_text(hint)
                .desired_width(area.width());
            let resp = ui.put(Rect::from_center_size(area.center(), vec2(area.width(), 22.0)), edit);
            if self.path_focus {
                resp.request_focus();
                self.path_focus = false;
            }
            if resp.lost_focus() {
                if ctx.input(|i| i.key_pressed(Key::Enter)) {
                    self.submit_path(&ctx);
                } else {
                    self.path_typing = false; // PATH-03: back to the buttons
                }
            }
            return;
        }

        // A click on the gap opens the field (PATH-03); the buttons go on top.
        let gap = ui.interact(area, ui.scope_id().with("ruta"), Sense::click());
        if gap.clicked() {
            self.open_path_field();
        }
        let crumbs = self.crumbs();
        let n = crumbs.len();
        let fg = c(t.fg);
        let galleys: Vec<Arc<Galley>> = crumbs
            .iter()
            .enumerate()
            .map(|(k, cr)| {
                let last = k + 1 == n;
                self.galley(
                    &p,
                    &cr.label,
                    self.ui_text(),
                    if last { c(t.accent) } else { fg },
                    if last { BOLD } else { PLAIN },
                )
            })
            .collect();
        // A step is as wide as Luna's button: its text and 11 px at each side.
        let width = |k: usize| {
            galleys[k].size().x
                + 22.0
                + if crumbs[k].icon.is_some() {
                    if crumbs[k].label.is_empty() {
                        16.0
                    } else {
                        20.0
                    }
                } else {
                    0.0
                }
        };
        let slash = self.galley(&p, "/", self.ui_text(), c(t.fg_dim), PLAIN);
        let sep = slash.size().x + 2.0;
        let dots = self.galley(&p, "…", self.ui_text(), fg, PLAIN);
        let dots_w = dots.size().x + 22.0;
        // PATH-10: hide from the start, never the current one.
        let available = (bar.width() - (bar.right() - right) - 14.0).max(60.0);
        let total =
            |first: usize, with_dots: bool| (first..n).map(&width).sum::<f32>() + sep * (n - first - 1) as f32 + if with_dots { dots_w + sep } else { 0.0 };
        let mut first = 0;
        while total(first, first > 0) > available && first + 1 < n {
            first += 1;
        }
        let mut with_dots = first > 0;
        if total(first, with_dots) > available {
            with_dots = false;
        }

        let mut target: Option<PathBuf> = None;
        let mut x = area.left();
        let crumb = |ui: &mut egui::Ui, x: &mut f32, w: f32, salt: usize, tip: String| -> (Rect, bool) {
            let r = Rect::from_min_size(pos2(*x, bar.center().y - 13.0), vec2(w, 26.0));
            let resp = ui.interact(r, ui.scope_id().with(("miga", salt)), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, look::radius_small(), look::hover(&t));
            }
            *x += w;
            (r, resp.on_hover_text(tip).clicked())
        };
        let slash_at = |x: &mut f32| {
            p.galley(pos2(*x + 1.0, bar.center().y - slash.size().y / 2.0), slash.clone(), c(t.fg_dim));
            *x += sep;
        };
        if with_dots {
            // «…» leads to the deepest hidden folder: the parent of the first one in sight.
            let hidden = crumbs[first - 1].path.clone();
            let (r, clicked) = crumb(ui, &mut x, dots_w, usize::MAX, hidden.to_string_lossy().into_owned());
            p.galley(pos2(r.left() + 11.0, r.center().y - dots.size().y / 2.0), dots.clone(), fg);
            if clicked {
                target = Some(hidden);
            }
            slash_at(&mut x);
        }
        for k in first..n {
            let last = k + 1 == n;
            let w = width(k).min(area.right() - x).max(40.0);
            let (r, clicked) = crumb(ui, &mut x, w, k, crumbs[k].path.to_string_lossy().into_owned());
            let mut tx = r.left() + 11.0;
            if let Some(icon) = crumbs[k].icon {
                self.ui_look_crumb_icon(&p, Rect::from_center_size(pos2(tx + 8.0, r.center().y), vec2(16.0, 16.0)), icon, fg);
                tx += 20.0;
            }
            if w < width(k) {
                let (color, face) = if last { (c(t.accent), BOLD) } else { (fg, PLAIN) };
                self.text_in(
                    &p,
                    Rect::from_min_max(pos2(tx, r.top()), pos2(r.right() - 11.0, r.bottom())),
                    false,
                    &crumbs[k].label,
                    self.ui_text(),
                    color,
                    face,
                );
            } else {
                p.galley(pos2(tx, r.center().y - galleys[k].size().y / 2.0), galleys[k].clone(), fg);
            }
            if clicked {
                target = Some(crumbs[k].path.clone());
            }
            if !last {
                slash_at(&mut x);
            }
        }
        if let Some(path) = target {
            self.go(&ctx, path);
        }
    }

    /// The text of a submenu row of the toolkit (`menu_button`), where the
    /// rows drawn by Luna have their icon: 22 px in, after the button's
    /// 10, so it starts at 32 px like theirs. Spaces would not do: with a
    /// fixed-width font (Omarchy's) they are wider.
    pub(super) fn menu_text(&self, text: &str) -> egui::WidgetText {
        let mut job = egui::text::LayoutJob::default();
        let format = egui::TextFormat {
            font_id: FontId::proportional(self.ui_text()),
            color: Color32::PLACEHOLDER,
            ..Default::default()
        };
        job.append(text, 22.0, format);
        job.into()
    }

    // ---- sidebar ----

    /// WIN-60: notes how wide a line of the sidebar would like to be: what is
    /// before its text, the text and what comes after it.
    pub(super) fn side_wants(&self, ui: &egui::Ui, before: f32, label: &str, size: f32, after: f32) {
        let text = ui.painter().layout_job(self.job(label, size, Color32::WHITE, PLAIN)).size().x;
        self.side_need.set(self.side_need.get().max(before + text + after));
    }

    /// WIN-60, WIN-61: the sidebar's width: the one the user gave it, or the
    /// one its widest line asks for (never more than half a narrow window);
    /// always from 120 to 300 px.
    pub(super) fn side_width(&self) -> f32 {
        match self.side_w {
            Some(w) => w.clamp(120.0, 300.0),
            None => {
                let fit = self.side_fit.clamp(120.0, 300.0);
                if self.window_w < 720.0 {
                    fit.min((self.window_w / 2.0).max(120.0))
                } else {
                    fit
                }
            }
        }
    }

    /// SID-01: a section title, in capitals, bold, 85 % of the size and dimmed.
    fn side_header(&self, ui: &mut egui::Ui, title: &'static str) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let text = self.t(title).to_uppercase();
        self.side_wants(ui, 14.0, &text, self.side_text() * 0.85, 8.0);
        self.text(
            ui.painter(),
            rect.left_center() + vec2(14.0, 2.0),
            Align2::LEFT_CENTER,
            &text,
            self.side_text() * 0.85,
            c(self.theme.fg_dim),
            BOLD,
        );
    }

    /// The icon of a sidebar entry: the theme's symbolic one in the text
    /// colour, or Luna's own drawing if the theme has none.
    fn side_icon(&self, p: &Painter, rect: Rect, symbolic: &str, drawing: &str, color: Color32) {
        if !self.icons.paint(p, rect, &[symbolic], Some(color)) {
            lineicons::paint(p, rect, drawing, color);
        }
    }

    /// DND-09: a row of the sidebar that is a folder takes what is dragged
    /// over it.
    fn dropping_on(&self, row: Response, folder: Option<&PathBuf>, dropping: &mut Option<(PathBuf, Rect)>) -> Response {
        if let Some(folder) = folder {
            if row.contains_pointer() && self.takes_drop(folder) {
                *dropping = Some((folder.clone(), row.rect));
            }
        }
        row
    }

    /// One entry: 26 px (16 of icon and 10 more, SID-14). `extra` makes room
    /// for a disk's bar.
    #[allow(clippy::too_many_arguments)]
    fn side_row(&self, ui: &mut egui::Ui, symbolic: &str, drawing: &str, label: &str, here: bool, dim: bool, usage: Option<f32>, tip: &str) -> Response {
        // SID-14: icon + {4, 10, 16} by `sidebar/spacing`, never less than the text.
        let icon_px = luna_core::setkeys::int(&self.settings, "sidebar/iconSize") as f32;
        let row = (icon_px + [4.0, 10.0, 16.0][luna_core::setkeys::int(&self.settings, "sidebar/spacing").clamp(0, 2) as usize])
            .max((self.side_text() * 1.5).round());
        let height = if usage.is_some() { row + 6.0 } else { row };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let t = &self.theme;
        let p = ui.painter();
        let mark = Rect::from_min_max(rect.left_top() + vec2(5.0, 0.0), rect.right_bottom() - vec2(4.0, 0.0));
        if here {
            p.rect_filled(mark, look::radius_small(), alpha(t.accent, 70));
        } else if resp.hovered() {
            p.rect_filled(mark, look::radius_small(), alpha(t.fg, 18));
        }
        let middle = rect.top() + row / 2.0;
        let color = c(if dim { t.fg_dim } else { t.fg });
        self.side_icon(
            p,
            Rect::from_center_size(pos2(rect.left() + 9.0 + icon_px / 2.0, middle), vec2(icon_px, icon_px)),
            symbolic,
            drawing,
            color,
        );
        let text = Rect::from_min_max(pos2(rect.left() + 14.0 + icon_px, rect.top()), pos2(rect.right() - 8.0, rect.top() + row));
        self.side_wants(ui, 14.0 + icon_px, label, self.side_text(), 8.0);
        self.text_in(p, text, false, label, self.side_text(), color, PLAIN);
        if let Some(used) = usage {
            // SID-10: 3 px, from under the text to 36 px before the edge; red when over 90 %.
            let track = Rect::from_min_max(
                pos2(rect.left() + 20.0 + icon_px, rect.top() + row - 3.0),
                pos2((rect.right() - 36.0).max(rect.left() + 30.0 + icon_px), rect.top() + row),
            );
            p.rect_filled(track, 1.5, c(t.muted));
            let mut fill = track;
            fill.set_width(track.width() * used.clamp(0.0, 1.0));
            p.rect_filled(fill, 1.5, c(if used > 0.9 { t.red } else { t.accent }));
        }
        if tip.is_empty() {
            resp
        } else {
            resp.on_hover_text(tip)
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut target: Option<PathBuf> = None;
        let mut dropping = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let places = self.ui_places_section("sidebar/places"); // SID-25
            if places {
                self.side_header(ui, "Lugares");
            }
            for place in self.places.clone().into_iter().filter(|_| places) {
                let (symbolic, drawing) = match place.kind {
                    PlaceKind::Home => ("user-home-symbolic", "home"),
                    PlaceKind::Desktop => ("user-desktop-symbolic", "desktop"),
                    PlaceKind::Documents => ("folder-documents-symbolic", "documents"),
                    PlaceKind::Downloads => ("folder-download-symbolic", "downloads"),
                    PlaceKind::Music => ("folder-music-symbolic", "music"),
                    PlaceKind::Pictures => ("folder-pictures-symbolic", "pictures"),
                    PlaceKind::Videos => ("folder-videos-symbolic", "videos"),
                    PlaceKind::Computer => continue, // «Sistema de archivos», under Dispositivos
                };
                let row = self.dropping_on(
                    self.side_row(ui, symbolic, drawing, tr(self.lang, place.name), self.path == place.path, false, None, ""),
                    Some(&place.path),
                    &mut dropping,
                );
                self.ui_places_side_menu(&row, Some(&place.path));
                if row.clicked() {
                    target = Some(place.path.clone());
                }
            }
            // Recientes, Destacados and Papelera; the bookmarks, the tags
            // and the devices (ui_places.rs).
            self.ui_places_sidebar(ui, &mut target, &mut dropping);

            self.ui_remote_sidebar(ui, &mut target); // «Red» (ui_remote.rs)
            self.ui_places_side_rest(ui, &mut dropping);
        });
        if dropping.is_some() {
            self.drop_target = dropping;
        }
        if let Some(p) = target {
            self.go(&ctx, p);
        }
    }

    // ---- status bar ----

    /// STA-03: what the right end of the status bar says.
    fn status_text(&self) -> String {
        if let Some(note) = &self.note {
            return note.clone();
        }
        if self.loading {
            return self.t("Cargando…").to_string();
        }
        if let Some(text) = self.ui_search_status() {
            return text; // SRCH-13
        }
        // STA-03.
        let picked = self.selected();
        let mut text = match picked.as_slice() {
            [] => format::item_count(Some(self.shown.len() as u64), self.lang),
            [_, _, ..] => {
                let mut s = format!("{} {} {} {}", picked.len(), self.t("de"), self.shown.len(), self.t("seleccionados"));
                let bytes: u64 = picked.iter().filter(|e| !e.is_dir).filter_map(|e| e.size).sum();
                if bytes > 0 {
                    s.push_str(&format!(" ({})", format::size(bytes, self.size_iec, self.lang)));
                }
                s.push_str(&self.ui_media_photos_text(&picked)); // STA-05
                s
            }
            [e] => {
                let mut s = format!("«{}» {}", e.display_name(), self.t("seleccionado"));
                if let Some(size) = e.size.filter(|s| *s > 0 && !e.is_dir) {
                    s.push_str(&format!(" ({})", format::size(size, self.size_iec, self.lang)));
                }
                let date = format::date(e.mtime, self.dates, self.lang);
                if let Some(media) = self.ui_media_brief_text(e) {
                    s.push_str(&media); // STA-04, instead of the date
                } else if !date.is_empty() {
                    s.push_str(&format!("  ·  {} {date}", self.t("modificado")));
                }
                s
            }
        };
        if let Some(git) = self.ui_tools_status() {
            text.push_str(&format!("  ·  {git}")); // STA-03, PAN-79
        }
        if let Some(free) = self.free {
            text.push_str(&format!("  ·  {} {}", format::size(free, self.size_iec, self.lang), self.t("libres")));
        }
        text
    }

    /// STA-01: sidebar, split view, view mode and terminal at the left, in
    /// buttons of 24×22; the message at the right.
    fn status(&mut self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let button = |k: usize| Rect::from_min_size(pos2(rect.left() + 2.0 + 30.0 * k as f32, rect.center().y - 11.0), vec2(24.0, 22.0));
        if self
            .tool(ui, button(0), "sidebar", 14.0, true, self.sidebar_shown(), self.t("Barra lateral (F9)"))
            .clicked()
        {
            self.toggle_sidebar();
        }
        if self
            .tool(ui, button(1), "split", 14.0, true, self.is_split(), self.t("Vista dividida (F3)"))
            .clicked()
        {
            let ctx = ui.ctx().clone();
            self.toggle_split(&ctx);
        }
        let name = VIEWS.iter().find(|v| v.2 == Some(self.view)).map(|v| v.1).unwrap_or("Lista");
        let tip = format!("{}: {}", self.t("Modo de vista"), self.t(name));
        let resp = self.tool(ui, button(2), self.view.icon(), 14.0, true, false, &tip);
        egui::Popup::menu(&resp).show(|ui| self.view_menu(ui));
        self.ui_term_button(ui, button(3));
        let room = Rect::from_min_max(pos2(button(3).right() + 12.0, rect.top()), pos2(rect.right() - 6.0, rect.bottom()));
        let color = if self.note.is_some() { self.theme.fg } else { self.theme.fg_dim };
        self.text_in(ui.painter(), room, true, &self.status_text(), self.ui_text(), c(color), PLAIN);
    }

    // ---- the view ----

    fn view(&mut self, ui: &mut egui::Ui) {
        if self.filter_open {
            self.ui_search_bar(ui); // PAN-60
        }
        self.ui_places_bar(ui); // VIRT-18
        if let Some(message) = self.central_message() {
            let area = ui.available_rect_before_wrap();
            ui.centered_and_justified(|ui| ui.label(RichText::new(message).color(c(self.theme.fg_dim)).size(self.scaled(15.0))));
            self.ui_admin_button(ui, area); // PAN-51
            return;
        }
        // A click on the empty part of the view drops the selection; the
        // items, added later, take theirs first.
        let empty = ui.interact(ui.available_rect_before_wrap(), ui.scope_id().with("vacio"), Sense::click_and_drag());
        if empty.clicked() || empty.secondary_clicked() {
            self.selection.clear();
        }
        if empty.drag_started_by(egui::PointerButton::Primary) {
            let (pressed, mods) = ui.input(|i| (i.pointer.press_origin(), i.modifiers));
            let kept = if mods.command || mods.shift {
                self.selection.entries(&self.shown).map(|e| e.path.clone()).collect()
            } else {
                Vec::new()
            };
            self.band = pressed.map(|p| Band {
                pressed: Some(p),
                from: egui::Vec2::ZERO,
                kept,
                column: None,
            });
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.band = None;
        }
        // DND-02, DND-04: what comes from another folder (the other panel,
        // another window) can be let go on the view itself; a folder under
        // the pointer, drawn later, takes it instead.
        let from_elsewhere = self
            .dragging
            .as_ref()
            .is_some_and(|d| d.iter().any(|p| p.parent() != Some(self.path.as_path())));
        if from_elsewhere && empty.contains_pointer() && !self.ui_places_no_new() {
            self.drop_target = Some((self.path.clone(), empty.rect));
        }
        // MNU-41, the part of it there is.
        let popup = self.key_menu_popup(egui::Popup::context_menu(&empty), None, empty.rect);
        let shown = popup.show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if self.ui_places_trash_folder_menu(ui) || self.ui_admin_folder_menu(ui) {
                return; // OPS-80: in the trash, only «Vaciar papelera»; ADM-22
            }
            self.undo_rows(ui);
            self.menu_line(ui);
            let here = !self.ui_places_no_new();
            if self.menu_row(ui, "newfolder", self.t("Nueva carpeta"), "Ctrl+Mayús+N", here) {
                self.acts.push(Act::NewFolder);
            }
            if self.menu_row(ui, "file", self.t("Nuevo archivo vacío"), "", here) {
                self.acts.push(Act::NewFile);
            }
            let files = self.clip.is_some() || self.system_clip.as_mut().is_some_and(|clip| !clip.files().is_empty());
            if self.menu_row(ui, "paste", self.t("Pegar"), "Ctrl+V", here && files) {
                self.acts.push(Act::Paste);
            }
            self.menu_line(ui);
            self.ui_open_terminal_row(ui);
            if self.menu_row(ui, "copy", self.t("Copiar la ruta de la carpeta"), "", true) {
                ui.ctx().copy_text(self.path.to_string_lossy().into_owned());
            }
            self.ui_open_folder_omarchy_rows(ui);
            if self.menu_row(ui, "refresh", self.t("Actualizar"), "F5", true) {
                self.acts.push(Act::Reload);
            }
            if self.menu_row(ui, "check", self.t("Seleccionar todo"), "Ctrl+A", true) {
                self.acts.push(Act::SelectAll);
            }
            self.ui_open_folder_menu(ui);
            self.ui_places_folder_menu(ui);
            self.ui_admin_folder_rows(ui);
            self.ui_search_folder_menu(ui);
            self.ui_media_folder_menu(ui);
            self.ui_tools_folder_menu(ui);
        });
        self.key_menu_shown(None, shown.is_some());
        match self.view {
            View::Icons => self.icon_view(ui),
            View::Compact => self.compact_view(ui),
            View::List | View::Detailed | View::Tree => self.list_view(ui),
            View::Columns => self.columns_view(ui),
        }
    }

    fn central_message(&self) -> Option<String> {
        if let Some(e) = &self.error {
            return Some(format!("{}\n{e}", self.t("No se pudo abrir la carpeta")));
        }
        if let Some(message) = self.ui_search_message() {
            return message; // PAN-50
        }
        if self.loading && self.shown.is_empty() {
            return Some(self.t("Cargando…").to_string());
        }
        if self.shown.is_empty() {
            if let Some(text) = self.ui_places_empty_text().filter(|_| !self.filter.has_text()) {
                return Some(text); // VIRT-05, VIRT-18
            }
            let text = if self.filter.has_text() {
                "Nada coincide con el filtro."
            } else {
                "Esta carpeta está vacía."
            };
            return Some(self.t(text).to_string());
        }
        None
    }

    /// What a click on an item does; shared by the views (PAN-15).
    fn item_clicks(&mut self, resp: &Response, e: &Entry, shown: &[Entry]) {
        // What a screen reader says of the item, and how the tests find it.
        let selected = self.selection.contains(&e.path);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, selected, e.display_name()));
        let mods = resp.ctx.input(|i| i.modifiers);
        let set = |key: &str| luna_core::setkeys::flag(&self.settings, key);
        if resp.middle_clicked() && e.is_dir && set("behavior/middleClickNewTab") {
            self.acts.push(Act::NewTab(e.path.clone())); // KEY-61
        }
        // KEY-60: a double click, or a plain one with `behavior/singleClick`.
        let single = set("behavior/singleClick") && resp.clicked() && !mods.command && !mods.shift;
        if resp.double_clicked() || single {
            self.acts.push(Act::Open(e.clone()));
        } else if resp.clicked() {
            if mods.command {
                self.selection.toggle(&e.path);
            } else if mods.shift {
                self.selection.range_to(shown, &e.path);
            } else {
                self.selection.only(&e.path);
            }
        }
        self.ui_term_item_click(resp, e);
        // DND-01: dragging an item takes the selection with it; one outside
        // the selection goes alone.
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if !self.selection.contains(&e.path) {
                self.selection.only(&e.path);
            }
            let paths: Vec<PathBuf> = self.selection.entries(shown).map(|e| e.path.clone()).collect();
            // DND-01: out to the system where it can be, so that it can be
            // let go on other programs too.
            self.system_drag = self.dnd.as_ref().is_some_and(|dnd| dnd.start_drag(&paths));
            self.let_go = self.system_drag;
            self.dragging = Some(paths);
        }
        // DND-02, DND-03: in its own view only a folder that is not being
        // dragged takes it.
        if e.is_dir && resp.contains_pointer() && self.takes_drop(&e.path) {
            self.drop_target = Some((e.path.clone(), resp.rect));
        }
        // The menu is for the selection; on an item outside it, for that one.
        if resp.secondary_clicked() && !self.selection.contains(&e.path) {
            self.selection.only(&e.path);
        }
        let popup = self.key_menu_popup(egui::Popup::context_menu(resp), Some(&e.path), resp.rect);
        let shown = popup.show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if self.ui_places_trash_item_menu(ui) || self.ui_admin_item_menu(ui, e) {
                return; // OPS-80: what the trash's items offer; OPS-82
            }
            let one = self.selection.len() == 1;
            if !self.ui_open_open_row(ui) && self.menu_row(ui, "open", self.t("Abrir"), "Intro", true) {
                self.acts.push(Act::OpenSelected);
            }
            if one && e.is_dir {
                if self.menu_row(ui, "newtab", self.t("Abrir en pestaña nueva"), "Ctrl+Intro", true) {
                    self.acts.push(Act::NewTab(e.path.clone()));
                }
                if self.menu_row(ui, "split", self.t("Abrir en el otro panel"), "", true) {
                    self.acts.push(Act::OpenInOther(e.path.clone()));
                }
            }
            // MNU-05 to 09, 13, 14: the rest of what opens.
            self.ui_open_after_open(ui);
            self.ui_search_item_dupes(ui, e);
            self.ui_admin_item_rows(ui, e);
            self.ui_tools_item_open_rows(ui, e);
            self.menu_line(ui);
            if self.menu_row(ui, "cut", self.t("Cortar"), "Ctrl+X", !self.in_trash()) {
                self.acts.push(Act::Cut);
            }
            if self.menu_row(ui, "copy", self.t("Copiar"), "Ctrl+C", true) {
                self.acts.push(Act::Copy);
            }
            let folder = one && e.is_dir && !self.in_trash();
            let files = self.clip.is_some() || self.system_clip.as_mut().is_some_and(|clip| !clip.files().is_empty());
            if folder && self.menu_row(ui, "paste", self.t("Pegar dentro"), "", files) {
                self.acts.push(Act::PasteInto);
            }
            if self.menu_row(ui, "crumbs", self.t("Copiar la ruta"), "Ctrl+Mayús+C", true) {
                self.acts.push(Act::CopyPaths);
            }
            self.ui_search_item_reveal(ui, e);
            self.ui_places_item_marks(ui, e);
            // MNU-21: «Mover a ▸» and «Copiar a ▸», after a line.
            self.ui_open_item_menu(ui, e);
            self.menu_line(ui);
            // MNU-22: several at once, in batch (REN-01).
            let rename = if one { "Renombrar…" } else { "Renombrar en lote…" };
            if self.menu_row(ui, "edit", self.t(rename), "F2", !self.in_trash()) {
                self.acts.push(Act::Rename);
            }
            if self.menu_row(ui, "trash", self.t("Mover a la papelera"), "Supr", true) {
                self.acts.push(Act::TrashSelected);
            }
            if self.menu_row(ui, "cancel", self.t("Eliminar definitivamente"), "Mayús+Supr", true) {
                self.acts.push(Act::DeleteForGood);
            }
            // MNU-23 to 28.
            self.menu_line(ui);
            self.ui_tools_item_file_rows(ui, e);
            if self.menu_row(ui, "open", self.t("Crear enlace"), "", !self.ui_places_no_new()) {
                self.acts.push(Act::Link);
            }
            self.ui_places_item_bookmark(ui, e);
            self.ui_media_item_menu(ui, e);
            self.ui_tools_item_git(ui, e); // MNU-36
            self.ui_open_item_menu_end(ui);
        });
        self.key_menu_shown(Some(&e.path), shown.is_some());
    }

    /// KEY: a menu asked for from the keyboard opens by its item (or at the
    /// top of the view for the folder's), not at the pointer.
    fn key_menu_popup<'a>(&mut self, popup: egui::Popup<'a>, of: Option<&Path>, rect: Rect) -> egui::Popup<'a> {
        match &mut self.key_menu {
            Some((item, opened)) if item.as_deref() == of => {
                let at = if of.is_some() {
                    rect.left_bottom() + vec2(16.0, 0.0)
                } else {
                    rect.left_top() + vec2(16.0, 8.0)
                };
                let popup = popup.at_position(at);
                if *opened {
                    popup
                } else {
                    *opened = true;
                    popup.open_memory(Some(egui::SetOpenCommand::Bool(true)))
                }
            }
            _ => popup,
        }
    }

    /// Once the menu asked for from the keyboard is closed, it is forgotten.
    fn key_menu_shown(&mut self, of: Option<&Path>, open: bool) {
        if !open && matches!(&self.key_menu, Some((item, true)) if item.as_deref() == of) {
            self.key_menu = None;
        }
    }

    /// MOD-51: the text field over the name being edited. Intro, or a click
    /// somewhere else, gives the name; Esc (see `keys`) leaves it.
    fn rename_field(&mut self, ui: &mut egui::Ui, rect: Rect, centered: bool) {
        let Some(mut r) = self.renaming.take() else { return };
        self.renaming_drawn = true;
        let t = &self.theme;
        ui.painter().rect_filled(rect, look::radius_small(), c(t.bg_dark));
        ui.painter()
            .rect_stroke(rect, look::radius_small(), Stroke::new(1.0, c(t.accent)), egui::StrokeKind::Inside);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(4.0, 0.0)))
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        let out = egui::TextEdit::singleline(&mut r.text)
            .id(egui::Id::unique("renombrar"))
            .font(FontId::proportional(self.ui_text()))
            .text_color(c(t.fg))
            .frame(egui::Frame::NONE)
            .align(if centered { Align2::CENTER_CENTER } else { Align2::LEFT_CENTER })
            .desired_width(rect.width() - 8.0)
            .show(&mut child);
        if r.fresh {
            r.fresh = false;
            out.response.request_focus();
            // The whole name selected, as Luna's field starts.
            let mut state = out.state;
            let end = egui::text::CCursor::new(r.text.chars().count());
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
            state.store(ui.ctx(), out.response.id);
        } else if out.response.lost_focus() {
            // The name as it was shown may not be the real one (bytes that
            // are not UTF-8): untouched, nothing is renamed.
            if r.text.trim() != r.original {
                self.acts.push(Act::RenameTo { path: r.path, name: r.text });
            }
            return;
        }
        self.renaming = Some(r);
    }

    /// PAN-15: the rubber band on the screen, if there is one. `top` is
    /// where the first row of the view would be. Near the upper and lower
    /// edges the view scrolls under it.
    fn band_rect(&mut self, ui: &egui::Ui, top: f32) -> Option<Rect> {
        let band = self.band.as_mut()?;
        let origin = pos2(ui.max_rect().left(), top);
        if let Some(pressed) = band.pressed.take() {
            band.from = pressed - origin;
        }
        let pointer = ui.input(|i| i.pointer.latest_pos())?;
        let clip = ui.clip_rect();
        let over = (clip.top() + 24.0 - pointer.y).max(0.0) - (pointer.y - clip.bottom() + 24.0).max(0.0);
        if over != 0.0 {
            ui.scroll_with_delta(vec2(0.0, over.clamp(-24.0, 24.0)));
            ui.ctx().request_repaint();
        }
        let rect = Rect::from_two_pos(origin + band.from, pointer);
        let t = &self.theme;
        let p = ui.painter().with_clip_rect(clip);
        p.rect_filled(rect, 0, alpha(t.accent, 40));
        p.rect_stroke(rect, 0, Stroke::new(1.0, c(t.accent)), egui::StrokeKind::Inside);
        Some(rect)
    }

    /// The current item, when the keyboard left it outside the selection
    /// (KEY-46 with Ctrl), is told by a thin frame.
    fn current_mark(&self, p: &Painter, rect: Rect, e: &Entry) {
        if self.selection.current() == Some(e.path.as_path()) && !self.selection.contains(&e.path) {
            p.rect_stroke(rect, look::radius_small(), Stroke::new(1.0, c(self.theme.fg_dim)), egui::StrokeKind::Inside);
        }
    }

    /// The view scrolls until the current item is in sight (PAN-15). `top`
    /// is where the first row of the view would be; `row`, the item's.
    fn scroll_to(&mut self, ui: &egui::Ui, top: f32, row: usize, row_h: f32) {
        let rect = Rect::from_min_size(pos2(ui.max_rect().left(), top + row as f32 * row_h), vec2(1.0, row_h));
        ui.scroll_to_rect(rect, None);
        self.scroll_to_current = false;
    }

    fn name_color(&self, e: &Entry) -> Color32 {
        // PAN-45: red if the link is broken, dimmed if hidden.
        if let Some(git) = self.ui_tools_name_color(e) {
            git // MOD-60: git's colour goes before the rest
        } else if e.broken {
            c(self.theme.red)
        } else if e.hidden {
            c(self.theme.fg_dim)
        } else {
            c(self.theme.fg)
        }
    }

    /// The item's icon from the theme, or Luna's own drawing without one.
    fn file_icon(&self, p: &Painter, rect: Rect, e: &Entry) {
        if self.ui_media_icon(p, rect, e) {
            self.ui_look_unreadable(p, rect, e); // ICO-10
            if !self.rows_view() {
                self.ui_places_dot(p, rect, e); // TAG-07: on a thumbnail too
            }
            return; // its thumbnail or first lines (MOD-39, THB-30)
        }
        if self.ui_look_place_icon(p, rect, e) || self.ui_look_icon(p, rect, e) {
            self.ui_look_unreadable(p, rect, e); // ICO-10
            if !self.rows_view() {
                self.ui_places_dot(p, rect, e);
            }
            return; // ICO-23: a special folder; ICO-01: lines or glyphs
        }
        let names = if e.broken { vec!["text-x-generic".to_string()] } else { kind::icon_names(e) };
        if !self.icons.paint(p, rect, &names, None) {
            draw::icon(p, rect, e, &self.theme);
        }
        self.ui_look_unreadable(p, rect, e); // ICO-10
        if !self.rows_view() {
            self.ui_places_dot(p, rect, e); // TAG-07; in rows, after the name
        }
    }

    /// The views drawn as rows of names (TAG-07 puts the dot after them).
    fn rows_view(&self) -> bool {
        !matches!(self.view, View::Icons)
    }

    fn owner(&self, e: &Entry) -> String {
        let Some(uid) = e.uid else {
            return String::new();
        };
        self.owners
            .borrow_mut()
            .entry(uid)
            .or_insert_with(|| luna_platform::user_name(uid).unwrap_or_else(|| uid.to_string()))
            .clone()
    }

    fn cell_text(&self, col: Col, e: &Entry) -> String {
        match col {
            Col::Name => e.display_name(),
            Col::Size if e.is_dir && !luna_core::setkeys::flag(&self.settings, "view/showItemCounts") => String::new(),
            Col::Size if e.is_dir => format::item_count(e.items, self.lang),
            Col::Size => e.size.map(|s| format::size(s, self.size_iec, self.lang)).unwrap_or_default(),
            // PAN-70, VIRT-03: the place of a result or of an item of a virtual place.
            Col::Type => self
                .ui_search_location(e)
                .or_else(|| self.ui_places_type(e))
                .unwrap_or_else(|| kind::description(e, self.lang)),
            Col::Modified => format::date(e.mtime, self.dates, self.lang),
            Col::Perms => format::permissions(e.mode, e.is_link, e.is_dir),
            Col::Owner => self.owner(e),
        }
    }

    /// PAN-39: the list (name, size, modified) and the detailed list (with
    /// type, permissions and owner too), with a title row that sorts.
    fn list_view(&mut self, ui: &mut egui::Ui) {
        let t = self.theme.clone();
        let icon = LIST_ICON_SIZES[self.list_zoom];
        let row_h = (icon + 4.0).max(26.0).max((self.view_text() * 1.7).round());
        let full = ui.available_width();
        self.col_layout.scale = self.view_text() / TEXT;
        let cols = columns(self.view == View::Detailed, full, &self.col_layout);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

        // The titles (THM-27): dimmed, a line under them.
        let (head, _) = ui.allocate_exact_size(vec2(full, 30.0), Sense::hover());
        let mut clicked_column = None;
        let after_name: Vec<Col> = cols.iter().skip(1).map(|c| c.0).collect();
        let middle_of = |col: Col| cols.iter().find(|c| c.0 == col).map(|&(_, x, w)| head.left() + x + w / 2.0);
        let mut moved = None;
        for &(col, x, w) in &cols {
            let cell = Rect::from_min_size(pos2(head.left() + x, head.top()), vec2(w, head.height()));
            let sense = if col == Col::Name { Sense::click() } else { Sense::click_and_drag() };
            let resp = ui.interact(cell, ui.scope_id().with(("columna", col.title())), sense);
            // PAN-39: a title dragged past the middle of the one beside it
            // changes places with it.
            if let (true, Some(at), Some(k)) = (resp.dragged(), resp.interact_pointer_pos(), after_name.iter().position(|c| *c == col)) {
                let beside = |by: isize| k.checked_add_signed(by).and_then(|n| after_name.get(n)).and_then(|c| middle_of(*c));
                if beside(-1).is_some_and(|m| at.x < m) {
                    moved = Some((col, -1));
                } else if beside(1).is_some_and(|m| at.x > m) {
                    moved = Some((col, 1));
                }
            }
            // PAN-70, VIRT-03: «Ubicación» among results and in virtual places.
            let title = if self.search.results.is_some() {
                self.ui_search_column(col)
            } else {
                self.ui_places_col_title(col)
            };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColumnHeader, true, title));
            let p = ui.painter();
            let color = c(if resp.hovered() { t.fg } else { t.fg_dim });
            self.text_in(p, cell.shrink2(vec2(6.0, 0.0)), false, title, self.ui_text(), color, PLAIN);
            if col.sorts() == Some(self.order.column) {
                // The arrow at the right end of the title: down while ascending, as Qt draws it.
                let m = pos2(cell.right() - 10.0, cell.center().y);
                let d = if self.order.descending { -1.0 } else { 1.0 };
                p.add(egui::Shape::convex_polygon(
                    vec![m + vec2(-4.0, -2.5 * d), m + vec2(4.0, -2.5 * d), m + vec2(0.0, 2.5 * d)],
                    color,
                    Stroke::NONE,
                ));
            }
            if resp.clicked() {
                clicked_column = col.sorts();
            }
        }
        ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, c(t.muted)));
        // PAN-39: the edge at the left of a column makes it wider or narrower.
        for &(col, x, _) in cols.iter().skip(1) {
            let grip = Rect::from_center_size(pos2(head.left() + x, head.center().y), vec2(8.0, head.height()));
            let resp = ui
                .interact(grip, ui.scope_id().with(("ancho", col.title())), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                self.col_layout.resize(col, -resp.drag_delta().x, cols[0].2);
            }
        }
        if let Some((col, by)) = moved {
            self.col_layout.shift(&after_name, col, by);
        }
        if let Some(column) = clicked_column {
            if self.order.column == column {
                self.order.descending = !self.order.descending;
            } else {
                self.order.column = column;
                self.order.descending = false;
            }
            self.arrange_all();
            self.save_settings();
        }

        let shown = std::mem::take(&mut self.shown);
        let levels = std::mem::take(&mut self.levels);
        let tree = self.view == View::Tree;
        self.per_row = 1;
        self.across = 1;
        self.page_rows = ((ui.available_height() / row_h) as usize).max(1);
        let current = self.selection.current().and_then(|c| shown.iter().position(|e| e.path == c));
        let back = self.ui_search_scroll_back();
        // Only the rows in sight are built (UI-02).
        let scrolled = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .restored(back)
            .show_rows(ui, row_h, shown.len(), |ui, range| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let top = ui.max_rect().top() - range.start as f32 * row_h;
                if let (true, Some(row)) = (self.scroll_to_current, current) {
                    self.scroll_to(ui, top, row, row_h);
                }
                if let Some(band) = self.band_rect(ui, top) {
                    // Every row the band reaches, in sight or not.
                    let row = |y: f32| ((y - top) / row_h).floor().max(0.0) as usize;
                    let hits = if band.bottom() < top {
                        0..0
                    } else {
                        row(band.top())..(row(band.bottom()) + 1).min(shown.len())
                    };
                    let kept = self.band.as_ref().map(|b| b.kept.clone()).unwrap_or_default();
                    self.selection.band(&shown, &kept, hits);
                }
                for i in range {
                    let e = &shown[i];
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click_and_drag());
                    let p = ui.painter();
                    let mark = rect.shrink(1.0);
                    let editing = self.renaming.as_ref().is_some_and(|r| r.path == e.path);
                    let mut field = None;
                    if self.selection.contains(&e.path) {
                        p.rect_filled(mark, look::radius_small(), alpha(t.accent, 70));
                    } else if resp.hovered() {
                        p.rect_filled(mark, look::radius_small(), alpha(t.fg, 18));
                    }
                    self.current_mark(p, mark, e);
                    // PAN-42: each level of the tree 16 px further in, after
                    // the arrow of a folder.
                    let indent = if tree {
                        16.0 * (levels.get(i).copied().unwrap_or(0) as f32 + 1.0)
                    } else {
                        0.0
                    };
                    if tree && e.is_dir {
                        let arrow = Rect::from_center_size(pos2(rect.left() + indent - 6.0, rect.center().y), vec2(16.0, row_h.min(20.0)));
                        let hit = ui.interact(arrow, ui.scope_id().with(("flecha", i)), Sense::click());
                        self.tree_arrow(ui, arrow, self.expanded.contains(&e.path), hit.hovered());
                        if hit.clicked() {
                            self.acts.push(Act::Unfold(e.path.clone()));
                        }
                    }
                    self.file_icon(
                        p,
                        Rect::from_center_size(pos2(rect.left() + indent + 4.0 + icon / 2.0, rect.center().y), vec2(icon, icon)),
                        e,
                    );
                    for &(col, x, w) in &cols {
                        let cell = Rect::from_min_size(pos2(rect.left() + x, rect.top()), vec2(w, row_h));
                        let size = if col == Col::Perms { self.view_text() - 0.5 } else { self.view_text() };
                        let face = Face {
                            italic: col == Col::Name && e.is_link,
                            mono: col == Col::Perms,
                            ..PLAIN
                        };
                        let room = if col == Col::Name { w - icon - 16.0 - indent } else { w - 8.0 };
                        let text = self.elide_middle(p, &self.cell_text(col, e), room, size, face);
                        // PAN-45: the name in its colour, the rest dimmed; a broken link, all red.
                        let color = if col == Col::Name || e.broken { self.name_color(e) } else { c(t.fg_dim) };
                        match col {
                            Col::Name => {
                                let r = Rect::from_min_max(pos2(cell.left() + indent + icon + 10.0, cell.top()), pos2(cell.right() - 6.0, cell.bottom()));
                                if editing {
                                    field = Some(r.expand2(vec2(4.0, -2.0)));
                                } else {
                                    self.text_in(p, r, false, &text, size, color, face);
                                    self.ui_places_dot_after_name(p, r, &text, size, face, e);
                                }
                            }
                            Col::Size => self.text_in(p, cell.shrink2(vec2(4.0, 0.0)), true, &text, size, color, face),
                            _ => self.text_in(p, cell.shrink2(vec2(4.0, 0.0)), false, &text, size, color, face),
                        }
                    }
                    match field {
                        Some(rect) => self.rename_field(ui, rect, false),
                        None => {
                            let resp = resp.on_hover_text(self.tip(e));
                            self.item_clicks(&resp, e, &shown);
                        }
                    }
                }
            });
        self.ui_search_scrolled(scrolled.state.clamped_offset().y);
        self.shown = shown;
        self.levels = levels;
    }

    /// PAN-45: the whole path, and where a link leads.
    fn tip(&self, e: &Entry) -> String {
        if let Some(tip) = self.ui_places_tip(e) {
            return tip; // VIRT-20: where it came from, and when
        }
        match &e.link_target {
            Some(target) => format!("{}\n→ {}", e.path.display(), target.display()),
            None => e.path.to_string_lossy().into_owned(),
        }
    }

    /// PAN-33: a grid of cells max(icon + 60, 128) wide and icon + 3 lines +
    /// 22 high; the name centred under the icon, on up to three lines.
    fn icon_view(&mut self, ui: &mut egui::Ui) {
        if self.ui_places_grouping() {
            self.ui_places_icon_groups(ui); // GRP-05 on
            return;
        }
        if self.ui_look_tiles(ui) {
            return; // PAN-35: the tiles of «como Files»
        }
        let t = self.theme.clone();
        let icon = ICON_SIZES[self.icon_zoom];
        let text_px = self.view_text();
        let line_h = self
            .galley(ui.painter(), "Ág", text_px, Color32::WHITE, PLAIN)
            .size()
            .y
            .max((text_px * 1.42).round());
        let cell = vec2((icon + 60.0).max(128.0), (icon + 3.0 * line_h + 22.0).round());
        // Luna's grid keeps room for the scroll bar: 775 px hold five cells of 128, not six.
        let per_row = (((ui.available_width() - 12.0) / cell.x).floor() as usize).max(1);
        let rows = self.shown.len().div_ceil(per_row);

        let shown = std::mem::take(&mut self.shown);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.add_space(2.0);
        self.per_row = per_row;
        self.across = 1;
        self.page_rows = ((ui.available_height() / cell.y) as usize).max(1);
        let current = self.selection.current().and_then(|c| shown.iter().position(|e| e.path == c));
        let back = self.ui_search_scroll_back();
        let scrolled = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .restored(back)
            .show_rows(ui, cell.y, rows, |ui, range| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let top = ui.max_rect().top() - range.start as f32 * cell.y;
                if let (true, Some(at)) = (self.scroll_to_current, current) {
                    self.scroll_to(ui, top, at / per_row, cell.y);
                }
                if let Some(band) = self.band_rect(ui, top) {
                    // PAN-16: an item is its icon and its name, not its
                    // whole cell; the name is taken as one line here.
                    let left = ui.max_rect().left();
                    let hits = (0..shown.len()).filter(|i| {
                        let middle = pos2(left + (i % per_row) as f32 * cell.x + cell.x / 2.0, top + (i / per_row) as f32 * cell.y);
                        let item = Rect::from_min_size(pos2(middle.x - icon / 2.0 - 7.0, middle.y), vec2(icon + 14.0, icon + 14.0 + line_h));
                        band.intersects(item)
                    });
                    let kept = self.band.as_ref().map(|b| b.kept.clone()).unwrap_or_default();
                    self.selection.band(&shown, &kept, hits);
                }
                for row in range {
                    let (band, _) = ui.allocate_exact_size(vec2(ui.available_width(), cell.y), Sense::hover());
                    for (k, e) in shown.iter().skip(row * per_row).take(per_row).enumerate() {
                        let space = Rect::from_min_size(pos2(band.left() + k as f32 * cell.x, band.top()), cell);
                        let selected = self.selection.contains(&e.path);
                        let editing = self.renaming.as_ref().is_some_and(|r| r.path == e.path);
                        let mut job = self.job(&e.display_name(), text_px, self.name_color(e), PLAIN);
                        job.halign = Align::Center;
                        job.wrap = TextWrapping {
                            max_width: cell.x - 14.0,
                            max_rows: 3,
                            break_anywhere: false,
                            overflow_character: Some('…'),
                        };
                        let name = ui.painter().layout_job(job);
                        // The item: as wide as its icon or its name, and as high as both.
                        let w = (icon.max(name.size().x) + 14.0).min(cell.x - 6.0);
                        let item = Rect::from_min_size(pos2(space.center().x - w / 2.0, space.top()), vec2(w, icon + 14.0 + name.size().y));
                        let resp = ui.interact(item, ui.scope_id().with(("icono", row, k)), Sense::click_and_drag());
                        let p = ui.painter();
                        // PAN-34: the accent at 75/255 when selected, 28/255 under the pointer.
                        if selected {
                            p.rect_filled(item, 3, alpha(t.accent, 75));
                        } else if resp.hovered() {
                            p.rect_filled(item, 3, alpha(t.accent, 28));
                        }
                        self.current_mark(p, item, e);
                        self.file_icon(
                            p,
                            Rect::from_min_size(pos2(space.center().x - icon / 2.0, space.top() + 6.0), vec2(icon, icon)),
                            e,
                        );
                        if editing {
                            let field = Rect::from_min_size(pos2(space.left() + 3.0, space.top() + icon + 8.0), vec2(cell.x - 6.0, line_h + 6.0));
                            self.rename_field(ui, field, true);
                        } else {
                            p.galley(pos2(space.center().x, space.top() + icon + 10.0), name, self.name_color(e));
                            let resp = resp.on_hover_text(self.tip(e));
                            self.item_clicks(&resp, e, &shown);
                        }
                    }
                }
            });
        self.ui_search_scrolled(scrolled.state.clamped_offset().y);
        self.shown = shown;
    }

    fn about(&mut self, ctx: &egui::Context) {
        let mut open = self.about_open;
        egui::Window::new(self.t("Acerca de Luna"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
                    self.icons.paint_logo(ui.painter(), rect);
                    ui.label(RichText::new(format!("Luna {}", env!("CARGO_PKG_VERSION"))).size(self.scaled(18.0)));
                    ui.label(RichText::new(self.t("Gestor de archivos. Reescritura en Rust, en desarrollo.")).color(c(self.theme.fg_dim)));
                    ui.add_space(6.0);
                });
            });
        self.about_open = open;
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.take_dnd(ctx, raw);
        self.take_mouse(ctx, raw);
        // SCR-03: the wheel by `behavior/wheelSpeed`, the touchpad by
        // `touchSpeed`; with the values Luna starts with, as the toolkit has them.
        let wheel = luna_core::setkeys::int(&self.settings, "behavior/wheelSpeed") as f32 / 100.0;
        let touch = luna_core::setkeys::int(&self.settings, "behavior/touchSpeed") as f32 / 250.0;
        // SCR-02: without `behavior/smoothScroll` a notch of the wheel moves
        // at once: the toolkit spreads a notch over some frames unless it
        // comes as part of a touch, so it is told one has begun.
        let smooth = luna_core::setkeys::flag(&self.settings, "behavior/smoothScroll");
        let mut at_once = Vec::new();
        for (i, event) in raw.events.iter_mut().enumerate() {
            if let egui::Event::MouseWheel { unit, delta, phase, .. } = event {
                let touchpad = *unit == egui::MouseWheelUnit::Point;
                *delta *= if touchpad { touch } else { wheel };
                if !smooth && !touchpad && *phase == egui::TouchPhase::Move {
                    at_once.push(i);
                }
            }
        }
        for i in at_once.into_iter().rev() {
            if let egui::Event::MouseWheel { unit, source, modifiers, .. } = raw.events[i] {
                let begin = egui::Event::MouseWheel {
                    unit,
                    delta: egui::Vec2::ZERO,
                    phase: egui::TouchPhase::Start,
                    source,
                    modifiers,
                };
                raw.events.insert(i, begin);
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_session(); // WIN-81
        self.ui_remote_exit();
    }
}

impl App {
    /// KEY-62: the mouse's back and forward buttons walk the history.
    /// KEY-63: Ctrl+wheel is the zoom of the view, a level for each notch
    /// (or each 40 px of a touchpad); those events go no further, so the
    /// toolkit neither scrolls nor makes the whole window bigger.
    fn take_mouse(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let mut levels = 0;
        let pending = &mut self.wheel_zoom;
        raw.events.retain(|event| match event {
            egui::Event::MouseWheel { unit, delta, modifiers, .. } if modifiers.command && delta.y != 0.0 => {
                if *unit == egui::MouseWheelUnit::Point {
                    *pending += delta.y;
                    while pending.abs() >= 40.0 {
                        levels += pending.signum() as i64;
                        *pending -= 40.0 * pending.signum();
                    }
                } else {
                    levels += delta.y.signum() as i64;
                }
                false
            }
            _ => true,
        });
        if levels != 0 {
            self.zoom(levels);
        }
        self.take_swipe(ctx, raw);
        for event in &raw.events {
            match event {
                egui::Event::PointerButton {
                    button: egui::PointerButton::Extra1,
                    pressed: true,
                    ..
                } => self.go_back(ctx),
                egui::Event::PointerButton {
                    button: egui::PointerButton::Extra2,
                    pressed: true,
                    ..
                } => self.go_forward(ctx),
                _ => {}
            }
        }
    }

    /// KEY-65, SCR-10: two fingers to a side go back (to the right) or
    /// forward, once for each gesture, when it adds up to 100 px sideways
    /// and at least twice as much as up or down; what is left of the
    /// gesture, its inertia too, is dropped. A gesture is new when it says
    /// so or 300 ms after the last event. Not in the views that scroll
    /// sideways themselves.
    fn take_swipe(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if matches!(self.view, View::Compact | View::Columns) {
            return;
        }
        let now = raw.time.unwrap_or_else(|| ctx.input(|i| i.time));
        let (mut sum, mut last, mut fired) = self.swipe;
        let mut go = 0.0;
        raw.events.retain(|event| {
            let egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta,
                phase,
                ..
            } = event
            else {
                return true;
            };
            if *phase == egui::TouchPhase::Start || now - last > 0.3 {
                (sum, fired) = (egui::Vec2::ZERO, false);
            }
            last = now;
            if fired {
                return false;
            }
            sum += *delta;
            if sum.x.abs() >= 100.0 && sum.x.abs() >= 2.0 * sum.y.abs() {
                fired = true;
                go = sum.x;
                return false;
            }
            true
        });
        self.swipe = (sum, last, fired);
        if go > 0.0 {
            self.go_back(ctx);
        } else if go < 0.0 {
            self.go_forward(ctx);
        }
    }

    /// One frame of the window. Apart from `eframe`, so that the tests can
    /// draw it with no screen.
    fn frame(&mut self, ui: &mut egui::Ui) {
        if self.ui_chooser.dialog.is_some() {
            return self.ui_chooser_frame(ui); // CHO-07: the dialog's own
        }
        let ctx = ui.ctx().clone();
        self.window_w = ui.max_rect().width();
        if self.window_w >= 720.0 {
            self.narrow_sidebar = None; // WIN-62: wide again, that is forgotten
        }
        self.take_listings(&ctx);
        self.each_other(|app| {
            app.take_listings(&ctx);
            app.refresh_when_due(&ctx);
        });
        self.poll_jobs(&ctx);
        self.ui_settings_poll(&ctx);
        self.ui_open_poll(&ctx);
        self.ui_places_poll(&ctx);
        self.ui_search_poll(&ctx);
        self.ui_media_poll(&ctx);
        self.ui_tools_poll(&ctx);
        self.ui_term_poll(&ctx);
        self.ui_look_poll(&ctx);
        self.ui_remote_poll(&ctx);
        self.ui_admin_poll(&ctx);
        self.refresh_when_due(&ctx);
        self.keys(&ctx);
        self.renaming_drawn = false;

        // WIN-06: «<place> — Luna».
        let place = self.place_name(&self.path.clone());
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{place} — Luna")));

        let t = self.theme.clone();
        let line = Stroke::new(1.0, c(t.muted));
        let dark = egui::Frame::NONE.fill(c(t.bg_dark));
        // WIN-05, THM-29, THM-30: together, lines between the bands; apart, cards.
        let cards = self.ui_look_cards();
        self.ui_look_window_back(ui);
        // WIN-22: 6 px at the sides, 4 above and below; a line under it (THM-27).
        let header = egui::Panel::top("cabecera")
            .frame(self.ui_look_band(
                ui_look::Band::Header,
                dark.inner_margin(egui::Margin {
                    left: 6,
                    right: 6,
                    top: 4,
                    bottom: 5,
                }),
            ))
            .show_separator_line(false)
            .resizable(false)
            .show(ui, |ui| self.header(ui));
        self.header_menu_show(ui.ctx());
        let r = header.response.rect;
        if !cards {
            ui.painter().hline(r.x_range(), r.bottom() - 0.5, line);
        }

        // WIN-02, WIN-41: the row of tabs, only with two or more.
        if self.tab_count() >= 2 {
            let tabs = egui::Panel::top("pestañas")
                .frame(self.ui_look_band(ui_look::Band::Tabs, dark))
                .show_separator_line(false)
                .resizable(false)
                .show(ui, |ui| self.tab_row(ui));
            let r = tabs.response.rect;
            if !cards {
                ui.painter().hline(r.x_range(), r.bottom() - 0.5, line);
            }
        }

        let status = egui::Panel::bottom("estado")
            .frame(self.ui_look_band(
                ui_look::Band::Status,
                dark.inner_margin(egui::Margin {
                    left: 0,
                    right: 0,
                    top: 1,
                    bottom: 0,
                }),
            ))
            .show_separator_line(false)
            .resizable(false)
            .show(ui, |ui| self.status(ui));
        let r = status.response.rect;
        if !cards {
            ui.painter().hline(r.x_range(), r.top() + 0.5, line);
        }

        if !self.jobs.is_empty() || self.ui_tools_has_jobs() || self.ui_places_has_job() {
            let jobs = egui::Panel::bottom("trabajos")
                .frame(self.ui_look_band(ui_look::Band::Jobs, dark.inner_margin(egui::Margin::symmetric(8, 3))))
                .show_separator_line(false)
                .resizable(false)
                .show(ui, |ui| self.jobs_list(ui));
            let r = jobs.response.rect;
            if !cards {
                ui.painter().hline(r.x_range(), r.top() + 0.5, line);
            }
        }

        let mut side_edge = None;
        if self.sidebar_shown() {
            // SID-13, SID-16: 120 to 300 px, on the side `sidebar/right` says;
            // the line of the divider goes against the content (WIN-04).
            let side = if self.sidebar_right {
                egui::Panel::right("lateral")
            } else {
                egui::Panel::left("lateral")
            };
            // WIN-60: as wide as its widest line until the divider is moved.
            let width = self.side_width();
            self.side_need.set(0.0);
            let shown = side
                .frame(self.ui_look_band(ui_look::Band::Side, dark))
                .resizable(false)
                .exact_size(width + self.ui_look_side_extra())
                .show_separator_line(false)
                .show(ui, |ui| self.sidebar(ui));
            let fit = self.side_need.get().ceil();
            if fit > 0.0 && fit != self.side_fit {
                self.side_fit = fit;
                ui.ctx().request_repaint();
            }
            let r = shown.response.rect;
            let x = self.ui_look_side_edge(r);
            if !cards {
                ui.painter().vline(x, r.y_range(), line);
            }
            side_edge = Some((x, r));
        }
        egui::CentralPanel::default()
            .frame(self.ui_look_band(ui_look::Band::Center, egui::Frame::NONE.fill(c(t.bg))))
            .show(ui, |ui| self.ui_term_and_panels(ui));
        // The divider of the sidebar, after the panels so that it is on top
        // of what they draw at their edge.
        if let Some((x, r)) = side_edge {
            let grip = Rect::from_min_max(pos2(x - 3.0, r.top()), pos2(x + 3.0, r.bottom()));
            let divider = ui
                .interact(grip, egui::Id::unique("lateral-divisor"), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if divider.dragged() {
                if let Some(at) = divider.interact_pointer_pos() {
                    let asked = if self.sidebar_right { r.right() - at.x } else { at.x - r.left() };
                    self.side_w = Some(self.ui_look_side_asked(asked).clamp(120.0, 300.0));
                }
            }
        }
        if self.about_open {
            self.about(&ctx);
        }
        self.drag_and_drop(&ctx);
        self.conflict_dialog(&ctx);
        self.confirm_delete_dialog(&ctx);
        if !self.problems.is_empty() {
            self.problems_window(&ctx);
        }
        self.ui_settings_windows(&ctx);
        self.ui_open_windows(&ctx);
        self.ui_places_windows(&ctx);
        self.ui_search_windows(&ctx);
        self.ui_media_windows(&ctx);
        self.ui_tools_windows(&ctx);
        self.ui_remote_windows(&ctx);
        self.ui_admin_windows(&ctx);

        // An edit whose row is no longer drawn has no field to end it.
        if !self.renaming_drawn {
            self.renaming = None;
        }
        self.run_acts(&ctx);
    }
}

#[path = "panes.rs"]
mod panes;
#[path = "ui_admin.rs"]
mod ui_admin;
#[path = "ui_chooser.rs"]
mod ui_chooser;
#[path = "ui_look.rs"]
mod ui_look;
#[path = "ui_media.rs"]
mod ui_media;
#[path = "ui_open.rs"]
mod ui_open;
#[path = "ui_places.rs"]
mod ui_places;
#[path = "ui_remote.rs"]
mod ui_remote;
#[path = "ui_search.rs"]
mod ui_search;
#[path = "ui_settings.rs"]
mod ui_settings;
#[path = "ui_term.rs"]
mod ui_term;
#[path = "ui_tools.rs"]
mod ui_tools;
#[path = "views.rs"]
mod views;

#[cfg(test)]
#[path = "app_tests.rs"]
mod window_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_39_columns_made_wider_and_moved() {
        let mut layout = ColLayout::default();
        let of = |layout: &ColLayout| columns(false, 900.0, layout);
        assert_eq!(of(&layout), [(Col::Name, 0.0, 630.0), (Col::Size, 630.0, 130.0), (Col::Modified, 760.0, 140.0)]);
        // The edge at the left of «Tamaño», 50 px to the left: it grows, the name gives.
        layout.resize(Col::Size, 50.0, 630.0);
        assert_eq!(of(&layout), [(Col::Name, 0.0, 580.0), (Col::Size, 580.0, 180.0), (Col::Modified, 760.0, 140.0)]);
        // Never under 40 px, nor more than the name can give (it keeps 60).
        layout.resize(Col::Size, -500.0, 580.0);
        assert_eq!(layout.width(Col::Size), 40.0);
        layout.resize(Col::Size, 5000.0, 720.0);
        assert_eq!(layout.width(Col::Size), 700.0);
        // «Modificado» before «Tamaño», and back; the ends go no further.
        let mut layout = ColLayout::default();
        let shown = [Col::Size, Col::Modified];
        layout.shift(&shown, Col::Modified, -1);
        assert_eq!(of(&layout).iter().map(|c| c.0).collect::<Vec<_>>(), [Col::Name, Col::Modified, Col::Size]);
        layout.shift(&[Col::Modified, Col::Size], Col::Modified, -1);
        layout.shift(&[Col::Modified, Col::Size], Col::Modified, 1);
        assert_eq!(of(&layout).iter().map(|c| c.0).collect::<Vec<_>>(), [Col::Name, Col::Size, Col::Modified]);
    }

    #[test]
    fn pan_40_columns_go_as_the_view_narrows() {
        let plain = ColLayout::default();
        let kinds = |detailed: bool, w: f32| columns(detailed, w, &plain).into_iter().map(|c| c.0).collect::<Vec<_>>();
        if cfg!(unix) {
            assert_eq!(kinds(true, 940.0), [Col::Name, Col::Size, Col::Type, Col::Modified, Col::Perms, Col::Owner]);
            // 775 px, as in the screenshot of Luna 1.5.1: the owner goes, the name keeps 245.
            let c = columns(true, 775.0, &plain);
            assert_eq!(
                c.iter().map(|c| c.0).collect::<Vec<_>>(),
                [Col::Name, Col::Size, Col::Type, Col::Modified, Col::Perms]
            );
            assert_eq!((c[0].2, c[1].1, c[4].1), (245.0, 245.0, 665.0));
            assert_eq!(kinds(true, 400.0), [Col::Name, Col::Size]);
        }
        assert_eq!(kinds(false, 940.0), [Col::Name, Col::Size, Col::Modified]);
        assert_eq!(kinds(false, 300.0), [Col::Name]);
        assert_eq!(kinds(true, 150.0), [Col::Name]);
    }

    #[test]
    fn view_mode_setting() {
        assert!(View::from_setting(0) == View::Icons && View::from_setting(3) == View::Detailed);
        // Views that are not ported yet open as the list.
        assert!([2, 9, -1].into_iter().all(|v| View::from_setting(v) == View::List));
        assert!((0..6).all(|v| View::from_setting(v).setting() == v));
        assert_eq!(View::Detailed.setting(), 3);
    }
}
