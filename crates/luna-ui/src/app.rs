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
use luna_core::settings::Ini;
use luna_core::sort::{self, Column, NameOrder, Order};
use luna_core::theme::{self, Family};
use luna_core::{kind, Entry, Lang, Theme};
use luna_platform::{Bookmark, Disk, Place, PlaceKind};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// The interface text: 9 pt, what Luna 1.5.1 shows where the desktop names
/// no font (THM-17). The sidebar's is one point less (SID-15).
const TEXT: f32 = 12.0;
const SIDE_TEXT: f32 = 10.67;
/// `view/iconZoom` and `view/listZoom` (PAN-31).
const ICON_SIZES: [f32; 6] = [32.0, 48.0, 64.0, 96.0, 128.0, 192.0];
const LIST_ICON_SIZES: [f32; 4] = [16.0, 22.0, 32.0, 48.0];

/// `view/mode` (PAN-30). Compact (1), tree (4) and columns (5) are not ported
/// yet and open as the plain list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Icons,
    List,
    Detailed,
}

impl View {
    fn from_setting(v: i64) -> View {
        match v {
            0 => View::Icons,
            3 => View::Detailed,
            _ => View::List,
        }
    }

    fn setting(self) -> i64 {
        match self {
            View::Icons => 0,
            View::List => 2,
            View::Detailed => 3,
        }
    }

    /// The name of its drawing.
    fn icon(self) -> &'static str {
        match self {
            View::Icons => "icons",
            View::List => "list",
            View::Detailed => "details",
        }
    }
}

/// The six views of Luna, in the order of the menu: drawing, name, and which
/// of them exists here.
const VIEWS: [(&str, &str, Option<View>); 6] = [
    ("icons", "Iconos", Some(View::Icons)),
    ("compact", "Compacta", None),
    ("list", "Lista", Some(View::List)),
    ("details", "Lista detallada", Some(View::Detailed)),
    ("tree", "Árbol", None),
    ("columns", "Columnas", None),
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

    /// What a click on its title sorts by; the others are not ported yet.
    fn sorts(self) -> Option<Column> {
        match self {
            Col::Name => Some(Column::Name),
            Col::Size => Some(Column::Size),
            Col::Modified => Some(Column::Modified),
            _ => None,
        }
    }
}

/// PAN-40: which columns fit in `full` pixels, with their left edge and width.
/// The name takes what is left and never gets under 200 px while another
/// column can go.
fn columns(detailed: bool, full: f32) -> Vec<(Col, f32, f32)> {
    let mut cols: Vec<Col> = if detailed {
        vec![Col::Size, Col::Type, Col::Modified, Col::Perms, Col::Owner]
    } else {
        vec![Col::Size, Col::Modified]
    };
    if !cfg!(unix) {
        cols.retain(|c| !matches!(c, Col::Perms | Col::Owner));
    }
    let hide: &[Col] = if detailed {
        &[Col::Owner, Col::Perms, Col::Type, Col::Modified, Col::Size]
    } else {
        &[Col::Modified, Col::Size]
    };
    for h in hide {
        if full - cols.iter().map(|c| c.width()).sum::<f32>() >= 200.0 {
            break;
        }
        cols.retain(|c| c != h);
    }
    let name_w = (full - cols.iter().map(|c| c.width()).sum::<f32>()).max(60.0);
    let mut out = vec![(Col::Name, 0.0, name_w)];
    let mut x = name_w;
    for col in cols {
        out.push((col, x, col.width()));
        x += col.width();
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
    },
    /// How many items each folder of the listing has (MOD-30); they come later.
    Counted { generation: u64, counts: Vec<(PathBuf, u64)> },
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
    disks: Vec<Disk>,
    trash: Option<PathBuf>,
    home: Option<PathBuf>,
    owners: RefCell<HashMap<u32, String>>,

    path: PathBuf,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,

    /// The folder as listed, and what is shown of it, in order.
    listed: Vec<Entry>,
    shown: Vec<Entry>,
    selected: Option<PathBuf>,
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
    order: Order,
    names: NameOrder,
    view: View,
    icon_zoom: usize,
    list_zoom: usize,
    size_iec: bool,
    dates: DateStyle,
    sidebar_right: bool,
    sidebar_visible: bool,
    /// The path bar shows a text field (PATH-02); `path_typing` is the field
    /// opened for a moment over the buttons (PATH-03).
    pathbar_text: bool,
    path_typing: bool,
    path_text: String,
    path_focus: bool,
    about_open: bool,
    /// A message for the status bar; it stays until the next change (STA-07).
    note: Option<String>,
}

impl App {
    pub fn new(ctx: &egui::Context, start: Option<PathBuf>) -> App {
        let settings_file = luna_platform::config_file();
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
            disks: luna_platform::disks(),
            trash: luna_platform::trash_folder(),
            home,
            owners: RefCell::new(HashMap::new()),
            path: PathBuf::new(),
            back: Vec::new(),
            forward: Vec::new(),
            listed: Vec::new(),
            shown: Vec::new(),
            selected: None,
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
            order: Order {
                column: Column::from_setting(settings.int("view/sortColumn", 0)),
                descending: settings.bool("view/sortDescending", false),
                folders_first: settings.bool("view/foldersFirst", true),
            },
            names: NameOrder::new(lang),
            view: View::from_setting(settings.int("view/mode", 0)),
            icon_zoom: zoom("view/iconZoom", 2, ICON_SIZES.len() - 1),
            list_zoom: zoom("view/listZoom", 1, LIST_ICON_SIZES.len() - 1),
            size_iec: settings.bool("view/sizeIEC", false),
            dates: DateStyle::from_setting(settings.int("view/dateFormat", 0)),
            sidebar_right: settings.bool("sidebar/right", true),
            sidebar_visible: settings.bool("sidebar/visible", true),
            pathbar_text: settings.bool("view/pathbarText", false),
            path_typing: false,
            path_text: String::new(),
            path_focus: false,
            about_open: false,
            note: None,
            settings,
            settings_file,
        };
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
        self.save_settings();
    }

    fn toggle_hidden(&mut self) {
        self.filter.show_hidden = !self.filter.show_hidden;
        self.arrange();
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
        self.generation += 1;
        self.loading = true;
        self.error = None;
        self.path = path.clone();
        self.free = luna_platform::free_space(&path);
        let (generation, tx, ctx) = (self.generation, self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = luna_core::list_dir(&path).map_err(|e| e.to_string());
            let folders: Vec<PathBuf> = result.iter().flatten().filter(|e| e.is_dir).map(|e| e.path.clone()).collect();
            if tx.send(Msg::Listed { generation, path, result }).is_err() {
                return;
            }
            ctx.request_repaint();
            let counts = folders.into_iter().filter_map(|f| luna_core::count_items(&f).map(|n| (f, n))).collect();
            if tx.send(Msg::Counted { generation, counts }).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn reload(&mut self, ctx: &egui::Context) {
        self.disks = luna_platform::disks();
        self.bookmarks = luna_platform::bookmarks();
        let here = self.path.clone();
        self.load(ctx, here);
    }

    fn take_listings(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Listed { generation, path, result } => {
                    if generation != self.generation || path != self.path {
                        continue; // the user is already somewhere else
                    }
                    self.loading = false;
                    match result {
                        Ok(v) => self.listed = v,
                        Err(e) => {
                            self.listed.clear();
                            self.error = Some(e);
                        }
                    }
                    self.arrange();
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

    /// Filters and sorts what was listed.
    fn arrange(&mut self) {
        self.shown = self.listed.iter().filter(|e| self.filter.accepts(e)).cloned().collect();
        sort::sort(&mut self.shown, self.order, &self.names);
        if let Some(sel) = &self.selected {
            if !self.shown.iter().any(|e| &e.path == sel) {
                self.selected = None;
            }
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
        self.selected = None;
        self.filter_text.clear();
        self.filter.set_text("");
        self.listed.clear();
        self.shown.clear();
        self.note = None;
        self.load(ctx, path);
    }

    fn go_back(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.back.pop() {
            self.forward.push(self.path.clone());
            self.enter(ctx, p);
        }
    }

    fn go_forward(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.forward.pop() {
            self.back.push(self.path.clone());
            self.enter(ctx, p);
        }
    }

    fn go_up(&mut self, ctx: &egui::Context) {
        if let Some(parent) = self.path.parent().map(Path::to_owned) {
            let from = self.path.clone();
            self.go(ctx, parent);
            self.selected = Some(from); // the folder we came from stays marked
        }
    }

    fn activate(&mut self, ctx: &egui::Context, e: &Entry) {
        if e.is_dir {
            self.go(ctx, e.path.clone());
        } else if let Err(err) = luna_platform::open(&e.path) {
            self.note = Some(format!("{} «{}»: {err}", self.t("No se pudo abrir"), e.display_name()));
        }
    }

    fn trash(&mut self, ctx: &egui::Context, path: PathBuf) {
        match luna_platform::trash(&[path]) {
            Ok(()) => {
                self.trash = luna_platform::trash_folder();
                self.reload(ctx);
            }
            Err(err) => self.note = Some(format!("{}: {err}", self.t("No se pudo mover a la papelera"))),
        }
    }

    fn selected_entry(&self) -> Option<Entry> {
        let sel = self.selected.as_ref()?;
        self.shown.iter().find(|e| &e.path == sel).cloned()
    }

    /// What was typed in the path bar (PATH-05, the local part of it).
    fn submit_path(&mut self, ctx: &egui::Context) {
        let typed = self.path_text.trim().to_string();
        self.path_typing = false;
        if typed.is_empty() {
            return;
        }
        if typed.contains("://") && !typed.starts_with("file://") {
            self.not_yet(); // servers and virtual places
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
                    self.selected = Some(p);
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

    fn new_window(&mut self) {
        let started = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg(&self.path).spawn());
        if let Err(e) = started {
            self.note = Some(format!("{}: {e}", self.t("Ventana nueva")));
        }
    }

    // ---- keyboard ----

    fn keys(&mut self, ctx: &egui::Context) {
        let pressed = |m: egui::Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let (none, alt, ctrl) = (egui::Modifiers::NONE, egui::Modifiers::ALT, egui::Modifiers::COMMAND);
        // These work from a text field too.
        if pressed(ctrl, Key::L) {
            self.open_path_field();
        } else if pressed(ctrl, Key::F) {
            self.filter_open = true;
            self.filter_focus = true;
        } else if pressed(none, Key::F9) {
            self.sidebar_visible = !self.sidebar_visible;
            self.save_settings();
        } else if pressed(none, Key::Escape) {
            if self.path_typing {
                self.path_typing = false;
            } else if self.filter_open {
                self.close_filter();
            }
        }
        // The rest go to a text field while one has the focus.
        if ctx.text_edit_focused() {
            return;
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
        } else if pressed(ctrl, Key::N) {
            self.new_window();
        } else if pressed(ctrl, Key::Plus) || pressed(ctrl, Key::Equals) {
            self.zoom(1);
        } else if pressed(ctrl, Key::Minus) {
            self.zoom(-1);
        } else if pressed(none, Key::Enter) {
            if let Some(e) = self.selected_entry() {
                self.activate(ctx, &e);
            }
        } else if pressed(none, Key::Delete) {
            if let Some(e) = self.selected_entry() {
                self.trash(ctx, e.path);
            }
        }
        for (k, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].into_iter().enumerate() {
            if pressed(ctrl, key) {
                match VIEWS[k].2 {
                    Some(v) => self.set_view(v),
                    None => self.not_yet(),
                }
            }
        }
        let step = ctx.input_mut(|i| {
            if i.consume_key(none, Key::ArrowDown) || i.consume_key(none, Key::ArrowRight) {
                1
            } else if i.consume_key(none, Key::ArrowUp) || i.consume_key(none, Key::ArrowLeft) {
                -1
            } else {
                0
            }
        });
        if step != 0 && !self.shown.is_empty() {
            let at = self.selected.as_ref().and_then(|s| self.shown.iter().position(|e| &e.path == s));
            let next = match at {
                Some(i) => (i as i64 + step).clamp(0, self.shown.len() as i64 - 1) as usize,
                None => 0,
            };
            self.selected = Some(self.shown[next].path.clone());
        }
    }

    fn close_filter(&mut self) {
        self.filter_open = false;
        self.filter_text.clear();
        self.filter.set_text("");
        self.arrange();
    }

    // ---- buttons and menus ----

    /// A button with one of Luna's drawings (THM-27, «botón de herramienta»):
    /// see-through, lighter under the pointer, marked when checked.
    #[allow(clippy::too_many_arguments)]
    fn tool(&self, ui: &mut egui::Ui, rect: Rect, icon: &str, icon_px: f32, enabled: bool, checked: bool, tip: &str) -> Response {
        let resp = ui.interact(
            rect,
            ui.scope_id().with(("boton", icon, rect.left() as i32)),
            if enabled { Sense::click() } else { Sense::hover() },
        );
        let p = ui.painter();
        if checked || (enabled && resp.is_pointer_button_down_on()) {
            p.rect_filled(rect, look::RADIUS_SMALL, look::selection(&self.theme));
        } else if enabled && resp.hovered() {
            p.rect_filled(rect, look::RADIUS_SMALL, look::hover(&self.theme));
        }
        // ICO-09: a disabled icon is the same one at 110/255.
        let color = if enabled { c(self.theme.fg) } else { alpha(self.theme.fg, 110) };
        lineicons::paint(p, Rect::from_center_size(rect.center(), vec2(icon_px, icon_px)), icon, color);
        resp.on_hover_text(tip)
    }

    /// An entry of a menu: drawing, text and, at the right, its shortcut.
    fn menu_row(&self, ui: &mut egui::Ui, icon: &str, text: &str, shortcut: &str, enabled: bool) -> bool {
        let (rect, resp) = ui.allocate_exact_size(
            vec2(ui.available_width().max(250.0), 28.0),
            if enabled { Sense::click() } else { Sense::hover() },
        );
        let t = &self.theme;
        let p = ui.painter();
        if enabled && resp.hovered() {
            p.rect_filled(rect, look::RADIUS_SMALL, look::selection(t));
        }
        let (fg, dim) = if enabled {
            (c(t.fg), c(t.fg_dim))
        } else {
            (alpha(t.fg, 110), alpha(t.fg_dim, 110))
        };
        if !icon.is_empty() {
            lineicons::paint(p, Rect::from_center_size(rect.left_center() + vec2(16.0, 0.0), vec2(16.0, 16.0)), icon, fg);
        }
        self.text(p, rect.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, text, TEXT, fg, PLAIN);
        if !shortcut.is_empty() {
            self.text(p, rect.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, shortcut, TEXT, dim, PLAIN);
        }
        let clicked = resp.clicked();
        if clicked {
            ui.close();
        }
        clicked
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
        self.menu_row(ui, "newtab", self.t("Pestaña nueva"), "Ctrl+T", false);
        self.menu_row(ui, "newfolder", self.t("Nueva carpeta"), "Ctrl+Shift+N", false);
        self.menu_line(ui);
        self.menu_row(ui, "restore", self.t("Deshacer"), "Ctrl+Z", false);
        self.menu_row(ui, "restore", self.t("Rehacer"), "Ctrl+Shift+Z", false);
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
        self.menu_row(ui, "refresh", self.t("Recientes"), "", false);
        self.menu_row(ui, "star", self.t("Destacados"), "", false);
        if self.menu_row(ui, "search", self.t("Ir a una carpeta…"), "Ctrl+L", true) {
            self.open_path_field();
        }
        self.menu_row(ui, "network", self.t("Conectar a un servidor…"), "", false);
        self.menu_line(ui);
        self.menu_row(ui, "icons", self.t("Barra superior…"), "", false);
        // Until the settings window exists, its most used choices hang from here.
        let (label, theme_label, lang_label, first_label) = (self.t("Ajustes"), self.t("Tema"), self.t("Idioma"), self.t("Carpetas primero"));
        ui.spacing_mut().button_padding = vec2(10.0, 6.0);
        ui.menu_button(format!("       {label}"), |ui| {
            ui.menu_button(theme_label, |ui| self.theme_menu(ui));
            ui.menu_button(lang_label, |ui| {
                for (lang, name) in [(Lang::Es, "Español"), (Lang::En, "English")] {
                    if ui.radio(self.lang == lang, name).clicked() {
                        self.lang = lang;
                        self.names = NameOrder::new(lang);
                        self.arrange();
                        self.save_settings();
                        ui.close();
                    }
                }
            });
            let mut first = self.order.folders_first;
            if ui.checkbox(&mut first, first_label).changed() {
                self.order.folders_first = first;
                self.arrange();
                self.save_settings();
            }
            let mut right = self.sidebar_right;
            if ui.checkbox(&mut right, self.t("Barra lateral a la derecha")).changed() {
                self.sidebar_right = right;
                self.save_settings();
            }
        });
        self.menu_row(ui, "info", self.t("Atajos de teclado"), "", false);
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
    }

    // ---- header ----

    /// WIN-20: menu | back forward up | path | search. Icons of 20 px in
    /// buttons of 38×36 (WIN-23), groups 8 px apart (WIN-22).
    fn header(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        let window_w = rect.width() + 12.0;
        let narrow = window_w < 560.0; // WIN-25, WIN-26
        let t = self.theme.clone();

        // The logo button: Luna's icon and «Luna ▾» in bold.
        let name = self.galley(ui.painter(), "Luna", TEXT, c(t.fg), BOLD);
        let logo_w = if narrow { 38.0 } else { 8.0 + 18.0 + 5.0 + name.size().x + 5.0 + 7.0 + 8.0 };
        let logo = Rect::from_min_size(rect.min, vec2(logo_w, rect.height()));
        let resp = ui
            .interact(logo, ui.scope_id().with("logo"), Sense::click())
            .on_hover_text(self.t("Menú de Luna"));
        let p = ui.painter().clone();
        if resp.hovered() || resp.is_pointer_button_down_on() {
            p.rect_filled(logo.shrink2(vec2(0.0, 2.0)), look::RADIUS_SMALL, look::hover(&t));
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

        // Back, forward, up. (Luna 1.5.1 leaves 18 px after the logo, not the 8 of WIN-22.)
        let mut x = logo.right() + if narrow { 8.0 } else { 18.0 };
        let button = |x: &mut f32| {
            let r = Rect::from_min_size(pos2(*x, rect.top()), vec2(38.0, 36.0));
            *x += 40.0;
            r
        };
        if self
            .tool(ui, button(&mut x), "back", 20.0, !self.back.is_empty(), false, self.t("Atrás (Alt+←)"))
            .clicked()
        {
            self.go_back(&ctx);
        }
        if !narrow
            && self
                .tool(ui, button(&mut x), "forward", 20.0, !self.forward.is_empty(), false, self.t("Adelante (Alt+→)"))
                .clicked()
        {
            self.go_forward(&ctx);
        }
        if self
            .tool(
                ui,
                button(&mut x),
                "up",
                20.0,
                self.path.parent().is_some(),
                false,
                self.t("Carpeta superior (Alt+↑)"),
            )
            .clicked()
        {
            self.go_up(&ctx);
        }

        // Search, at the right end; the path takes what is left.
        let search = Rect::from_min_size(pos2(rect.right() - 38.0, rect.top()), vec2(38.0, 36.0));
        if self
            .tool(ui, search, "search", 20.0, true, self.filter_open, self.t("Buscar (Ctrl+F)"))
            .clicked()
        {
            if self.filter_open {
                self.close_filter(); // WIN-29
            } else {
                self.filter_open = true;
                self.filter_focus = true;
            }
        }
        let bar = Rect::from_min_max(pos2(x + 5.0, rect.top()), pos2(search.left() - 8.0, rect.bottom()));
        if bar.width() > 60.0 {
            self.path_bar(ui, bar);
        }
    }

    /// PATH-08: «Carpeta personal» and what hangs from it, or the disk and
    /// every folder down to here.
    fn crumbs(&self) -> Vec<Crumb> {
        let mut out = Vec::new();
        let mut rest: Vec<PathBuf> = Vec::new();
        let mut at = Some(self.path.as_path());
        while let Some(p) = at {
            if Some(p) == self.home.as_deref() {
                out.push(Crumb {
                    label: self.t("Carpeta personal").to_string(),
                    path: p.to_owned(),
                    icon: None,
                });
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
        p.rect_filled(bar, look::RADIUS, c(t.bg));
        let border = if typing { t.accent } else { t.muted };
        p.rect_stroke(bar, look::RADIUS, Stroke::new(1.0, c(border)), egui::StrokeKind::Inside);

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
            self.not_yet();
        }
        let area = Rect::from_min_max(bar.left_top() + vec2(4.0, 0.0), pos2(right, bar.bottom()));

        if typing {
            if self.pathbar_text && !self.path_focus && !ctx.text_edit_focused() {
                self.path_text = self.path.to_string_lossy().into_owned(); // PATH-07: only while not writing
            }
            let hint = self.t("Ruta o dirección (sftp://usuario@servidor, smb://, ftp://)");
            let edit = egui::TextEdit::singleline(&mut self.path_text)
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(TEXT))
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
                self.galley(&p, &cr.label, TEXT, if last { c(t.accent) } else { fg }, if last { BOLD } else { PLAIN })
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
        let slash = self.galley(&p, "/", TEXT, c(t.fg_dim), PLAIN);
        let sep = slash.size().x + 2.0;
        let dots = self.galley(&p, "…", TEXT, fg, PLAIN);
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
                ui.painter().rect_filled(r, look::RADIUS_SMALL, look::hover(&t));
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
                lineicons::paint(&p, Rect::from_center_size(pos2(tx + 8.0, r.center().y), vec2(16.0, 16.0)), icon, fg);
                tx += 20.0;
            }
            if w < width(k) {
                let (color, face) = if last { (c(t.accent), BOLD) } else { (fg, PLAIN) };
                self.text_in(
                    &p,
                    Rect::from_min_max(pos2(tx, r.top()), pos2(r.right() - 11.0, r.bottom())),
                    false,
                    &crumbs[k].label,
                    TEXT,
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

    // ---- sidebar ----

    /// SID-01: a section title, in capitals, bold, 85 % of the size and dimmed.
    fn side_header(&self, ui: &mut egui::Ui, title: &'static str) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let text = self.t(title).to_uppercase();
        self.text(
            ui.painter(),
            rect.left_center() + vec2(14.0, 2.0),
            Align2::LEFT_CENTER,
            &text,
            SIDE_TEXT * 0.85,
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

    /// One entry: 26 px (16 of icon and 10 more, SID-14). `extra` makes room
    /// for a disk's bar.
    #[allow(clippy::too_many_arguments)]
    fn side_row(&self, ui: &mut egui::Ui, symbolic: &str, drawing: &str, label: &str, here: bool, dim: bool, usage: Option<f32>, tip: &str) -> Response {
        let height = if usage.is_some() { 32.0 } else { 26.0 };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let t = &self.theme;
        let p = ui.painter();
        let mark = Rect::from_min_max(rect.left_top() + vec2(5.0, 0.0), rect.right_bottom() - vec2(4.0, 0.0));
        if here {
            p.rect_filled(mark, look::RADIUS_SMALL, alpha(t.accent, 70));
        } else if resp.hovered() {
            p.rect_filled(mark, look::RADIUS_SMALL, alpha(t.fg, 18));
        }
        let middle = rect.top() + 13.0;
        let color = c(if dim { t.fg_dim } else { t.fg });
        self.side_icon(
            p,
            Rect::from_center_size(pos2(rect.left() + 17.0, middle), vec2(16.0, 16.0)),
            symbolic,
            drawing,
            color,
        );
        let text = Rect::from_min_max(pos2(rect.left() + 30.0, rect.top()), pos2(rect.right() - 8.0, rect.top() + 26.0));
        self.text_in(p, text, false, label, SIDE_TEXT, color, PLAIN);
        if let Some(used) = usage {
            // SID-10: 3 px, from under the text to 36 px before the edge; red when over 90 %.
            let track = Rect::from_min_max(
                pos2(rect.left() + 36.0, rect.top() + 23.0),
                pos2((rect.right() - 36.0).max(rect.left() + 46.0), rect.top() + 26.0),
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
        let mut soon = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            self.side_header(ui, "Lugares");
            for place in &self.places {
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
                if self
                    .side_row(ui, symbolic, drawing, tr(self.lang, place.name), self.path == place.path, false, None, "")
                    .clicked()
                {
                    target = Some(place.path.clone());
                }
            }
            // Virtual places: shown where Luna has them, not working yet.
            soon |= self
                .side_row(ui, "document-open-recent-symbolic", "recent", self.t("Recientes"), false, false, None, "")
                .clicked();
            soon |= self
                .side_row(ui, "starred-symbolic", "starred", self.t("Destacados"), false, false, None, "")
                .clicked();
            let here = self.trash.as_ref() == Some(&self.path);
            if self
                .side_row(ui, "user-trash-symbolic", "trash", self.t("Papelera"), here, false, None, "")
                .clicked()
            {
                match &self.trash {
                    Some(t) => target = Some(t.clone()),
                    None => soon = true,
                }
            }

            self.side_header(ui, "Marcadores");
            for b in &self.bookmarks {
                if self.places.iter().any(|p| p.path == b.path) {
                    continue; // SID-04: already under Lugares
                }
                let missing = !b.path.is_dir();
                let tip = b.path.to_string_lossy();
                if self
                    .side_row(ui, "folder-symbolic", "folder", &b.label, self.path == b.path, missing, None, &tip)
                    .clicked()
                    && !missing
                {
                    target = Some(b.path.clone());
                }
            }

            self.side_header(ui, "Dispositivos");
            for d in &self.disks {
                let system = d.mount.parent().is_none();
                let name = if d.name.is_empty() {
                    self.t("Sistema de archivos").to_string()
                } else {
                    d.name.clone()
                };
                // SID-08: decimal GB with one decimal.
                let gb = |b: u64| format!("{:.1} GB", b as f64 / 1e9);
                let tip = format!("{} {} {}\n{}", gb(d.available), self.t("libres de"), gb(d.total), d.mount.display());
                let (symbolic, drawing) = if system || !d.removable {
                    ("drive-harddisk-symbolic", "drive")
                } else {
                    ("drive-removable-media-symbolic", "usb")
                };
                if self
                    .side_row(ui, symbolic, drawing, &name, self.path == d.mount, false, Some(d.usage()), &tip)
                    .clicked()
                {
                    target = Some(d.mount.clone());
                }
            }

            self.side_header(ui, "Red");
            soon |= self
                .side_row(ui, "list-add-symbolic", "add", self.t("Conectar a un servidor"), false, false, None, "")
                .clicked();
        });
        if let Some(p) = target {
            self.go(&ctx, p);
        } else if soon {
            self.not_yet();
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
        let mut text = match self.selected_entry() {
            None => format::item_count(Some(self.shown.len() as u64), self.lang),
            Some(e) => {
                let mut s = format!("«{}» {}", e.display_name(), self.t("seleccionado"));
                if let Some(size) = e.size.filter(|s| *s > 0 && !e.is_dir) {
                    s.push_str(&format!(" ({})", format::size(size, self.size_iec, self.lang)));
                }
                let date = format::date(e.mtime, self.dates, self.lang);
                if !date.is_empty() {
                    s.push_str(&format!("  ·  {} {date}", self.t("modificado")));
                }
                s
            }
        };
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
            .tool(ui, button(0), "sidebar", 14.0, true, self.sidebar_visible, self.t("Barra lateral (F9)"))
            .clicked()
        {
            self.sidebar_visible = !self.sidebar_visible;
            self.save_settings();
        }
        if self.tool(ui, button(1), "split", 14.0, true, false, self.t("Vista dividida (F3)")).clicked() {
            self.not_yet();
        }
        let name = VIEWS.iter().find(|v| v.2 == Some(self.view)).map(|v| v.1).unwrap_or("Lista");
        let tip = format!("{}: {}", self.t("Modo de vista"), self.t(name));
        let resp = self.tool(ui, button(2), self.view.icon(), 14.0, true, false, &tip);
        egui::Popup::menu(&resp).show(|ui| self.view_menu(ui));
        if self.tool(ui, button(3), "terminal", 14.0, true, false, self.t("Terminal (F4)")).clicked() {
            self.not_yet();
        }
        let room = Rect::from_min_max(pos2(button(3).right() + 12.0, rect.top()), pos2(rect.right() - 6.0, rect.bottom()));
        let color = if self.note.is_some() { self.theme.fg } else { self.theme.fg_dim };
        self.text_in(ui.painter(), room, true, &self.status_text(), TEXT, c(color), PLAIN);
    }

    // ---- the view ----

    /// The bar that filters by name, over the view while it is open.
    fn filter_bar(&mut self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let field = rect.shrink2(vec2(6.0, 4.0));
        let p = ui.painter();
        p.rect_filled(field, look::RADIUS, c(self.theme.bg_dark));
        p.rect_stroke(field, look::RADIUS, Stroke::new(1.0, c(self.theme.accent)), egui::StrokeKind::Inside);
        lineicons::paint(
            p,
            Rect::from_center_size(field.left_center() + vec2(14.0, 0.0), vec2(16.0, 16.0)),
            "search",
            c(self.theme.fg_dim),
        );
        let (hint, fg) = (self.t("Filtrar por nombre"), c(self.theme.fg));
        let edit = egui::TextEdit::singleline(&mut self.filter_text)
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(TEXT))
            .text_color(fg)
            .hint_text(hint);
        let inner = Rect::from_min_max(field.left_top() + vec2(28.0, 0.0), field.right_bottom() - vec2(8.0, 0.0));
        let resp = ui.put(Rect::from_center_size(inner.center(), vec2(inner.width(), 22.0)), edit);
        if self.filter_focus {
            resp.request_focus();
            self.filter_focus = false;
        }
        if resp.changed() {
            self.filter.set_text(&self.filter_text);
            self.arrange();
        }
    }

    fn view(&mut self, ui: &mut egui::Ui) {
        if self.filter_open {
            self.filter_bar(ui);
        }
        if let Some(message) = self.central_message() {
            ui.centered_and_justified(|ui| ui.label(RichText::new(message).color(c(self.theme.fg_dim)).size(15.0)));
            return;
        }
        // A click on the empty part of the view drops the selection; the
        // items, added later, take theirs first.
        let empty = ui.interact(ui.available_rect_before_wrap(), ui.scope_id().with("vacio"), Sense::click());
        if empty.clicked() {
            self.selected = None;
        }
        match self.view {
            View::Icons => self.icon_view(ui),
            View::List | View::Detailed => self.list_view(ui),
        }
    }

    fn central_message(&self) -> Option<String> {
        if let Some(e) = &self.error {
            return Some(format!("{}\n{e}", self.t("No se pudo abrir la carpeta")));
        }
        if self.loading && self.shown.is_empty() {
            return Some(self.t("Cargando…").to_string());
        }
        if self.shown.is_empty() {
            let text = if self.filter.has_text() {
                "Nada coincide con el filtro."
            } else {
                "Esta carpeta está vacía."
            };
            return Some(self.t(text).to_string());
        }
        None
    }

    /// What a click on an item does; shared by the views.
    fn item_clicks(&mut self, resp: &Response, e: &Entry, activated: &mut Option<Entry>, trashed: &mut Option<PathBuf>) {
        if resp.clicked() || resp.secondary_clicked() {
            self.selected = Some(e.path.clone());
        }
        if resp.double_clicked() {
            *activated = Some(e.clone());
        }
        egui::Popup::context_menu(resp).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if self.menu_row(ui, "open", self.t("Abrir"), "", true) {
                *activated = Some(e.clone());
            }
            if self.menu_row(ui, "copy", self.t("Copiar la ruta"), "", true) {
                ui.ctx().copy_text(e.path.to_string_lossy().into_owned());
            }
            self.menu_line(ui);
            if self.menu_row(ui, "trash", self.t("Mover a la papelera"), "Supr", true) {
                *trashed = Some(e.path.clone());
            }
        });
    }

    fn name_color(&self, e: &Entry) -> Color32 {
        // PAN-45: red if the link is broken, dimmed if hidden.
        if e.broken {
            c(self.theme.red)
        } else if e.hidden {
            c(self.theme.fg_dim)
        } else {
            c(self.theme.fg)
        }
    }

    /// The item's icon from the theme, or Luna's own drawing without one.
    fn file_icon(&self, p: &Painter, rect: Rect, e: &Entry) {
        let names = if e.broken { vec!["text-x-generic".to_string()] } else { kind::icon_names(e) };
        if !self.icons.paint(p, rect, &names, None) {
            draw::icon(p, rect, e, &self.theme);
        }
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
            Col::Size if e.is_dir => format::item_count(e.items, self.lang),
            Col::Size => e.size.map(|s| format::size(s, self.size_iec, self.lang)).unwrap_or_default(),
            Col::Type => kind::description(e, self.lang).to_string(),
            Col::Modified => format::date(e.mtime, self.dates, self.lang),
            Col::Perms => format::permissions(e.mode, e.is_link, e.is_dir),
            Col::Owner => self.owner(e),
        }
    }

    /// PAN-39: the list (name, size, modified) and the detailed list (with
    /// type, permissions and owner too), with a title row that sorts.
    fn list_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let t = self.theme.clone();
        let icon = LIST_ICON_SIZES[self.list_zoom];
        let row_h = (icon + 4.0).max(26.0);
        let full = ui.available_width();
        let cols = columns(self.view == View::Detailed, full);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

        // The titles (THM-27): dimmed, a line under them.
        let (head, _) = ui.allocate_exact_size(vec2(full, 30.0), Sense::hover());
        let mut clicked_column = None;
        for &(col, x, w) in &cols {
            let cell = Rect::from_min_size(pos2(head.left() + x, head.top()), vec2(w, head.height()));
            let resp = ui.interact(cell, ui.scope_id().with(("columna", col.title())), Sense::click());
            let p = ui.painter();
            let color = c(if resp.hovered() { t.fg } else { t.fg_dim });
            self.text_in(p, cell.shrink2(vec2(6.0, 0.0)), false, self.t(col.title()), TEXT, color, PLAIN);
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
        if let Some(column) = clicked_column {
            if self.order.column == column {
                self.order.descending = !self.order.descending;
            } else {
                self.order.column = column;
                self.order.descending = false;
            }
            self.arrange();
            self.save_settings();
        }

        let mut activated = None;
        let mut trashed = None;
        let shown = std::mem::take(&mut self.shown);
        // Only the rows in sight are built (UI-02).
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_h, shown.len(), |ui, range| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                for i in range {
                    let e = &shown[i];
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    let p = ui.painter();
                    let mark = rect.shrink(1.0);
                    if self.selected.as_ref() == Some(&e.path) {
                        p.rect_filled(mark, look::RADIUS_SMALL, alpha(t.accent, 70));
                    } else if resp.hovered() {
                        p.rect_filled(mark, look::RADIUS_SMALL, alpha(t.fg, 18));
                    }
                    self.file_icon(
                        p,
                        Rect::from_center_size(pos2(rect.left() + 4.0 + icon / 2.0, rect.center().y), vec2(icon, icon)),
                        e,
                    );
                    for &(col, x, w) in &cols {
                        let cell = Rect::from_min_size(pos2(rect.left() + x, rect.top()), vec2(w, row_h));
                        let size = if col == Col::Perms { 11.5 } else { TEXT };
                        let face = Face {
                            italic: col == Col::Name && e.is_link,
                            mono: col == Col::Perms,
                            ..PLAIN
                        };
                        let room = if col == Col::Name { w - icon - 16.0 } else { w - 8.0 };
                        let text = self.elide_middle(p, &self.cell_text(col, e), room, size, face);
                        // PAN-45: the name in its colour, the rest dimmed; a broken link, all red.
                        let color = if col == Col::Name || e.broken { self.name_color(e) } else { c(t.fg_dim) };
                        match col {
                            Col::Name => {
                                let r = Rect::from_min_max(pos2(cell.left() + icon + 10.0, cell.top()), pos2(cell.right() - 6.0, cell.bottom()));
                                self.text_in(p, r, false, &text, size, color, face);
                            }
                            Col::Size => self.text_in(p, cell.shrink2(vec2(4.0, 0.0)), true, &text, size, color, face),
                            _ => self.text_in(p, cell.shrink2(vec2(4.0, 0.0)), false, &text, size, color, face),
                        }
                    }
                    let resp = resp.on_hover_text(self.tip(e));
                    self.item_clicks(&resp, e, &mut activated, &mut trashed);
                }
            });
        self.shown = shown;
        self.after_clicks(&ctx, activated, trashed);
    }

    /// PAN-45: the whole path, and where a link leads.
    fn tip(&self, e: &Entry) -> String {
        match &e.link_target {
            Some(target) => format!("{}\n→ {}", e.path.display(), target.display()),
            None => e.path.to_string_lossy().into_owned(),
        }
    }

    /// PAN-33: a grid of cells max(icon + 60, 128) wide and icon + 3 lines +
    /// 22 high; the name centred under the icon, on up to three lines.
    fn icon_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let t = self.theme.clone();
        let icon = ICON_SIZES[self.icon_zoom];
        let line_h = self.galley(ui.painter(), "Ág", TEXT, Color32::WHITE, PLAIN).size().y.max((TEXT * 1.42).round());
        let cell = vec2((icon + 60.0).max(128.0), (icon + 3.0 * line_h + 22.0).round());
        // Luna's grid keeps room for the scroll bar: 775 px hold five cells of 128, not six.
        let per_row = (((ui.available_width() - 12.0) / cell.x).floor() as usize).max(1);
        let rows = self.shown.len().div_ceil(per_row);

        let mut activated = None;
        let mut trashed = None;
        let shown = std::mem::take(&mut self.shown);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.add_space(2.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, cell.y, rows, |ui, range| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                for row in range {
                    let (band, _) = ui.allocate_exact_size(vec2(ui.available_width(), cell.y), Sense::hover());
                    for (k, e) in shown.iter().skip(row * per_row).take(per_row).enumerate() {
                        let space = Rect::from_min_size(pos2(band.left() + k as f32 * cell.x, band.top()), cell);
                        let selected = self.selected.as_ref() == Some(&e.path);
                        let mut job = self.job(&e.display_name(), TEXT, self.name_color(e), PLAIN);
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
                        let resp = ui.interact(item, ui.scope_id().with(("icono", row, k)), Sense::click());
                        let p = ui.painter();
                        // PAN-34: the accent at 75/255 when selected, 28/255 under the pointer.
                        if selected {
                            p.rect_filled(item, 3, alpha(t.accent, 75));
                        } else if resp.hovered() {
                            p.rect_filled(item, 3, alpha(t.accent, 28));
                        }
                        self.file_icon(
                            p,
                            Rect::from_min_size(pos2(space.center().x - icon / 2.0, space.top() + 6.0), vec2(icon, icon)),
                            e,
                        );
                        p.galley(pos2(space.center().x, space.top() + icon + 10.0), name, self.name_color(e));
                        let resp = resp.on_hover_text(self.tip(e));
                        self.item_clicks(&resp, e, &mut activated, &mut trashed);
                    }
                }
            });
        self.shown = shown;
        self.after_clicks(&ctx, activated, trashed);
    }

    fn after_clicks(&mut self, ctx: &egui::Context, activated: Option<Entry>, trashed: Option<PathBuf>) {
        if let Some(e) = activated {
            self.activate(ctx, &e);
        }
        if let Some(p) = trashed {
            self.trash(ctx, p);
        }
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
                    ui.label(RichText::new(format!("Luna {}", env!("CARGO_PKG_VERSION"))).size(18.0));
                    ui.label(RichText::new(self.t("Gestor de archivos. Reescritura en Rust, en desarrollo.")).color(c(self.theme.fg_dim)));
                    ui.add_space(6.0);
                });
            });
        self.about_open = open;
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.take_listings();
        self.keys(&ctx);

        // WIN-06: «<place> — Luna».
        let place = if Some(&self.path) == self.home.as_ref() {
            self.t("Carpeta personal").to_string()
        } else if Some(&self.path) == self.trash.as_ref() {
            self.t("Papelera").to_string()
        } else {
            self.path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| self.path.to_string_lossy().into_owned())
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{place} — Luna")));

        let t = self.theme.clone();
        let line = Stroke::new(1.0, c(t.muted));
        let dark = egui::Frame::NONE.fill(c(t.bg_dark));
        // WIN-22: 6 px at the sides, 4 above and below; a line under it (THM-27).
        let header = egui::Panel::top("cabecera")
            .frame(dark.inner_margin(egui::Margin {
                left: 6,
                right: 6,
                top: 4,
                bottom: 5,
            }))
            .show_separator_line(false)
            .resizable(false)
            .show(ui, |ui| self.header(ui));
        let r = header.response.rect;
        ui.painter().hline(r.x_range(), r.bottom() - 0.5, line);

        let status = egui::Panel::bottom("estado")
            .frame(dark.inner_margin(egui::Margin {
                left: 0,
                right: 0,
                top: 1,
                bottom: 0,
            }))
            .show_separator_line(false)
            .resizable(false)
            .show(ui, |ui| self.status(ui));
        let r = status.response.rect;
        ui.painter().hline(r.x_range(), r.top() + 0.5, line);

        if self.sidebar_visible {
            // SID-13, SID-16: 120 to 300 px, on the side `sidebar/right` says;
            // the line of the divider goes against the content (WIN-04).
            let side = if self.sidebar_right {
                egui::Panel::right("lateral")
            } else {
                egui::Panel::left("lateral")
            };
            let shown = side
                .frame(dark)
                .default_size(160.0)
                .size_range(120.0..=300.0)
                .show_separator_line(false)
                .show(ui, |ui| self.sidebar(ui));
            let r = shown.response.rect;
            let x = if self.sidebar_right { r.left() + 0.5 } else { r.right() - 0.5 };
            ui.painter().vline(x, r.y_range(), line);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(c(t.bg)))
            .show(ui, |ui| self.view(ui));
        if self.about_open {
            self.about(&ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_40_columns_go_as_the_view_narrows() {
        let kinds = |detailed: bool, w: f32| columns(detailed, w).into_iter().map(|c| c.0).collect::<Vec<_>>();
        if cfg!(unix) {
            assert_eq!(kinds(true, 940.0), [Col::Name, Col::Size, Col::Type, Col::Modified, Col::Perms, Col::Owner]);
            // 775 px, as in the screenshot of Luna 1.5.1: the owner goes, the name keeps 245.
            let c = columns(true, 775.0);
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
        assert!([1, 2, 4, 5, 9].into_iter().all(|v| View::from_setting(v) == View::List));
        assert_eq!(View::Detailed.setting(), 3);
    }
}
