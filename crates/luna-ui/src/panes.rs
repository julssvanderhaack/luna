//! Tabs and the split view (WIN-40 to 56).
//!
//! The panel that takes the keys lives in `App` itself, as when there was
//! only one. Every other panel — the second one of a split tab, and those
//! of the tabs that are not showing — waits in a `Pane`, and is swapped
//! into `App` for as long as something has to be done with it: draw it,
//! take the listing it was waiting for. So the code of a panel is written
//! once, for `self`, and never asks which panel it is.

use super::*;

/// What belongs to one panel: its folder, history, filter and selection.
pub(super) struct Pane {
    path: PathBuf,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    listed: Vec<Entry>,
    shown: Vec<Entry>,
    levels: Vec<u16>,
    subs: HashMap<PathBuf, Vec<Entry>>,
    expanded: std::collections::HashSet<PathBuf>,
    chain: Vec<PathBuf>,
    across: usize,
    selection: Selection,
    renaming: Option<Renaming>,
    renaming_drawn: bool,
    band: Option<Band>,
    select_after: Vec<PathBuf>,
    per_row: usize,
    page_rows: usize,
    scroll_to_current: bool,
    watcher: Watcher,
    refresh_at: Option<Instant>,
    refreshing: bool,
    listing_took: Duration,
    loading: bool,
    error: Option<String>,
    generation: u64,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    free: Option<u64>,
    filter: Filter,
    filter_text: String,
    filter_open: bool,
    filter_focus: bool,
    search: ui_search::Search,
    view: View,
}

/// A tab that is not showing: its active panel and, if split, the other.
pub(super) struct Tab {
    pane: Pane,
    other: Option<Pane>,
    right_active: bool,
}

impl Tab {
    /// WIN-81: the folder of its first panel, the left one.
    fn first(&self) -> &Path {
        match (&self.other, self.right_active) {
            (Some(other), true) => &other.path,
            _ => &self.pane.path,
        }
    }
}

macro_rules! swap_fields {
    ($a:expr, $b:expr, $($field:ident),* $(,)?) => {
        $( std::mem::swap(&mut $a.$field, &mut $b.$field); )*
    };
}

impl App {
    /// The panel in `App` and `pane` change places.
    fn swap_pane(&mut self, pane: &mut Pane) {
        swap_fields!(
            self,
            pane,
            path,
            back,
            forward,
            listed,
            shown,
            levels,
            subs,
            expanded,
            chain,
            across,
            selection,
            renaming,
            renaming_drawn,
            band,
            select_after,
            per_row,
            page_rows,
            scroll_to_current,
            watcher,
            refresh_at,
            refreshing,
            listing_took,
            loading,
            error,
            generation,
            tx,
            rx,
            free,
            filter,
            filter_text,
            filter_open,
            filter_focus,
            search,
            view,
        );
    }

    /// An empty panel, with the view and the filter of the active one.
    fn fresh_pane(&self, ctx: &egui::Context) -> Pane {
        let (tx, rx) = channel();
        let watcher = {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            Watcher::new(move || {
                if tx.send(Msg::Changed).is_ok() {
                    ctx.request_repaint();
                }
            })
        };
        Pane {
            path: PathBuf::new(),
            back: Vec::new(),
            forward: Vec::new(),
            listed: Vec::new(),
            shown: Vec::new(),
            levels: Vec::new(),
            subs: HashMap::new(),
            expanded: Default::default(),
            chain: Vec::new(),
            across: 1,
            selection: Selection::default(),
            renaming: None,
            renaming_drawn: false,
            band: None,
            select_after: Vec::new(),
            per_row: 1,
            page_rows: 10,
            scroll_to_current: false,
            watcher,
            refresh_at: None,
            refreshing: false,
            listing_took: Duration::ZERO,
            loading: false,
            error: None,
            generation: 0,
            tx,
            rx,
            free: None,
            filter: Filter::new(self.filter.show_hidden),
            filter_text: String::new(),
            filter_open: false,
            filter_focus: false,
            search: Default::default(),
            view: self.view,
        }
    }

    /// A new panel on `path`, being listed.
    fn open_pane(&mut self, ctx: &egui::Context, path: PathBuf) -> Pane {
        let mut pane = self.fresh_pane(ctx);
        self.swap_pane(&mut pane);
        self.load(ctx, path);
        self.swap_pane(&mut pane);
        pane
    }

    /// Does `f` with each panel that is not the active one in `App`'s place.
    pub(super) fn each_other(&mut self, mut f: impl FnMut(&mut App)) {
        if let Some(mut other) = self.other.take() {
            self.swap_pane(&mut other);
            f(self);
            self.swap_pane(&mut other);
            self.other = Some(other);
        }
        let mut tabs = std::mem::take(&mut self.tabs);
        for tab in tabs.iter_mut().flatten() {
            for pane in std::iter::once(&mut tab.pane).chain(tab.other.as_mut()) {
                self.swap_pane(pane);
                f(self);
                self.swap_pane(pane);
            }
        }
        self.tabs = tabs;
    }

    /// After a setting that changes what the views show.
    pub(super) fn arrange_all(&mut self) {
        let hidden = self.filter.show_hidden;
        self.arrange();
        self.each_other(|app| {
            app.filter.show_hidden = hidden;
            app.arrange();
        });
    }

    /// WIN-06: the name of a place, for the window's title and the tabs.
    pub(super) fn place_name(&self, path: &Path) -> String {
        if let Some(name) = self.ui_places_name(path).or_else(|| self.ui_admin_name(path)) {
            name // VIRT-02
        } else if Some(path) == self.home.as_deref() {
            self.t("Carpeta personal").to_string()
        } else if Some(path) == self.trash.as_deref() {
            self.t("Papelera").to_string()
        } else {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned())
        }
    }

    // ---- tabs ----

    pub(super) fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// The folder the active panel of tab `i` shows.
    fn tab_path(&self, i: usize) -> &Path {
        match self.tabs.get(i) {
            Some(Some(tab)) => &tab.pane.path,
            _ => &self.path,
        }
    }

    /// WIN-42: a new tab, always at the end; in the background unless told.
    pub(super) fn new_tab(&mut self, ctx: &egui::Context, path: PathBuf, activate: bool) {
        if self.ui_chooser_go(ctx, &path) {
            return; // CHO-09
        }
        let pane = self.open_pane(ctx, path);
        self.tabs.push(Some(Tab {
            pane,
            other: None,
            right_active: false,
        }));
        if activate {
            self.switch_tab(ctx, self.tabs.len() - 1);
        }
    }

    /// CLI-01: what the last tab selects once it is listed.
    pub(super) fn select_in_last_tab(&mut self, file: PathBuf) {
        if let Some(Some(tab)) = self.tabs.last_mut() {
            tab.pane.select_after = vec![file];
        }
    }

    /// WIN-44: the tab `to` comes to `App`, the one that was there waits.
    pub(super) fn switch_tab(&mut self, ctx: &egui::Context, to: usize) {
        if to == self.tab || to >= self.tabs.len() {
            return;
        }
        self.renaming = None;
        self.path_typing = false;
        let mut blank = self.fresh_pane(ctx);
        self.swap_pane(&mut blank);
        self.tabs[self.tab] = Some(Tab {
            pane: blank,
            other: self.other.take(),
            right_active: std::mem::take(&mut self.right_active),
        });
        if let Some(mut tab) = self.tabs[to].take() {
            self.swap_pane(&mut tab.pane);
            self.other = tab.other;
            self.right_active = tab.right_active;
        }
        self.tab = to;
    }

    /// WIN-43: closing the only tab closes the window.
    pub(super) fn close_tab(&mut self, ctx: &egui::Context, i: usize) {
        if self.tabs.len() <= 1 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if i >= self.tabs.len() {
            return;
        }
        if i == self.tab {
            let to = if i + 1 < self.tabs.len() { i + 1 } else { i - 1 };
            self.switch_tab(ctx, to);
        }
        self.tabs.remove(i);
        if self.tab > i {
            self.tab -= 1;
        }
    }

    /// KEY-06, KEY-07: the next tab or the one before, going round.
    pub(super) fn step_tab(&mut self, ctx: &egui::Context, by: isize) {
        let n = self.tabs.len() as isize;
        self.switch_tab(ctx, (self.tab as isize + by).rem_euclid(n) as usize);
    }

    /// WIN-40 (in part): moves a tab to another place of the row.
    fn move_tab(&mut self, from: usize, to: usize) {
        if from == to || from >= self.tabs.len() || to >= self.tabs.len() {
            return;
        }
        let current = self.tab;
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        // The slot of the tab that is showing is the empty one.
        self.tab = self.tabs.iter().position(Option::is_none).unwrap_or(current);
    }

    /// WIN-40, 41: the row of tabs, seen only with two or more.
    pub(super) fn tab_row(&mut self, ui: &mut egui::Ui) {
        let t = self.theme.clone();
        let height = 28.0;
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let (mut switch, mut close, mut moved) = (None, None, None);
        let mut x = row.left() + 4.0;
        let count = self.tabs.len();
        let widest = ((row.width() - 8.0) / count as f32 - 2.0).clamp(60.0, 220.0);
        for i in 0..count {
            let current = i == self.tab;
            let path = self.tab_path(i).to_owned();
            let name = self.place_name(&path);
            let cross = if current { 22.0 } else { 0.0 };
            let p = ui.painter().clone();
            let text = self.elide_middle(&p, &name, widest - 20.0 - cross, self.ui_text(), PLAIN);
            let width = (self.galley(&p, &text, self.ui_text(), Color32::WHITE, PLAIN).size().x + 20.0 + cross).min(widest);
            let rect = Rect::from_min_size(pos2(x, row.top() + 3.0), vec2(width, height - 3.0));
            let resp = ui.interact(rect, ui.scope_id().with(("pestaña", i)), Sense::click_and_drag());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, current, &name));
            let fill = if current {
                c(t.bg)
            } else if resp.hovered() {
                alpha(t.fg, 18)
            } else {
                Color32::TRANSPARENT
            };
            p.rect_filled(rect, egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, fill);
            let room = Rect::from_min_max(rect.left_top() + vec2(10.0, 0.0), rect.right_bottom() - vec2(6.0 + cross, 0.0));
            self.text_in(&p, room, false, &text, self.ui_text(), c(if current { t.fg } else { t.fg_dim }), PLAIN);
            if current {
                // WIN-41: the cross, 18×18, only on the tab that is showing.
                let button = Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), vec2(18.0, 18.0));
                if self.tool(ui, button, "close", 10.0, true, false, self.t("Cerrar pestaña (Ctrl+W)")).clicked() {
                    close = Some(i);
                }
            }
            if resp.clicked() {
                switch = Some(i);
            }
            if resp.middle_clicked() {
                close = Some(i); // WIN-43
            }
            // Dragged past the middle of a neighbour, it takes its place.
            if resp.dragged() {
                if let Some(pointer) = resp.interact_pointer_pos() {
                    if pointer.x < rect.left() - 20.0 && i > 0 {
                        moved = Some((i, i - 1));
                    } else if pointer.x > rect.right() + 20.0 && i + 1 < count {
                        moved = Some((i, i + 1));
                    }
                }
            }
            resp.on_hover_text(path.to_string_lossy());
            x += width + 2.0;
        }
        let ctx = ui.ctx().clone();
        if let Some((from, to)) = moved {
            self.move_tab(from, to);
        } else if let Some(i) = close {
            self.close_tab(&ctx, i);
        } else if let Some(i) = switch {
            self.switch_tab(&ctx, i);
        }
    }

    // ---- the split view ----

    pub(super) fn is_split(&self) -> bool {
        self.other.is_some()
    }

    /// WIN-50, 51: a second panel on the right with the same folder and
    /// view, which becomes the active one; or away with the one that is
    /// not active.
    pub(super) fn toggle_split(&mut self, ctx: &egui::Context) {
        if self.other.take().is_some() {
            self.right_active = false;
            return;
        }
        self.renaming = None;
        let mut pane = self.open_pane(ctx, self.path.clone());
        self.swap_pane(&mut pane);
        self.other = Some(pane);
        self.right_active = true;
    }

    /// KEY-29: the other panel becomes the active one.
    pub(super) fn switch_pane(&mut self) {
        if let Some(mut other) = self.other.take() {
            self.renaming = None;
            self.path_typing = false;
            self.swap_pane(&mut other);
            self.other = Some(other);
            self.right_active = !self.right_active;
        }
    }

    /// WIN-56: `path` opens in the panel that is not the active one. With
    /// no split yet, it opens in the one there was, and the new one, on the
    /// folder it started from, is left active.
    pub(super) fn open_in_other(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.ui_chooser_go(ctx, &path) {
            return; // CHO-09
        }
        if self.other.is_none() {
            self.toggle_split(ctx);
        }
        if let Some(mut other) = self.other.take() {
            self.swap_pane(&mut other);
            self.go(ctx, path);
            self.swap_pane(&mut other);
            self.other = Some(other);
        }
    }

    /// The folder the other panel shows, when there is one («Comparar»,
    /// «Copiar al otro panel»).
    #[allow(dead_code)] // until those menus are there; the tests use it
    pub(super) fn other_path(&self) -> Option<&Path> {
        self.other.as_ref().map(|pane| pane.path.as_path())
    }

    /// The middle of the window: one panel, or two side by side.
    pub(super) fn panels(&mut self, ui: &mut egui::Ui) {
        if self.other.is_none() {
            if !self.ui_look_lone_pane(ui) {
                self.view(ui);
            }
            return;
        }
        // WIN-54: 6 px around and 8 between them (as cards, 0 and 6).
        let (around, between) = self.ui_look_split();
        let full = ui.available_rect_before_wrap().shrink(around);
        let half = (full.width() - between) / 2.0;
        let sides = [
            Rect::from_min_size(full.min, vec2(half, full.height())),
            Rect::from_min_size(pos2(full.left() + half + between, full.top()), vec2(half, full.height())),
        ];
        // WIN-55: any button of the mouse pressed on a panel makes it the
        // active one, before the panel itself hears of the press.
        let waiting = sides[usize::from(!self.right_active)];
        let pressed = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        if pressed.is_some_and(|p| waiting.contains(p)) {
            self.switch_pane();
        }
        for (side, rect) in sides.into_iter().enumerate() {
            if (side == 1) == self.right_active {
                self.panel(ui, rect, side, true);
            } else if let Some(mut other) = self.other.take() {
                self.swap_pane(&mut other);
                self.panel(ui, rect, side, false);
                self.swap_pane(&mut other);
                self.other = Some(other);
            }
        }
    }

    /// WIN-52, 53: a panel of a split tab, a card with a thin title.
    fn panel(&mut self, ui: &mut egui::Ui, rect: Rect, side: usize, active: bool) {
        let t = self.theme.clone();
        let edge = c(if active { t.accent } else { t.muted });
        self.ui_look_pane_back(ui.painter(), rect);
        ui.painter().rect_stroke(rect, look::radius(), Stroke::new(2.0, edge), egui::StrokeKind::Inside);
        let inner = rect.shrink(4.0);
        let title = Rect::from_min_size(inner.min, vec2(inner.width(), 20.0)).shrink2(vec2(8.0, 0.0));
        let p = ui.painter().with_clip_rect(title);
        let name = self.place_name(&self.path.clone());
        let name_color = c(if active { t.accent } else { t.fg });
        let name_w = self.galley(&p, &name, self.ui_text(), name_color, BOLD).size().x;
        if name_w > title.width() {
            let cut = self.elide_middle(&p, &name, title.width(), self.ui_text(), BOLD);
            self.text_in(&p, title, false, &cut, self.ui_text(), name_color, BOLD);
        } else {
            self.text_in(&p, title, false, &name, self.ui_text(), name_color, BOLD);
            // The path, cut in the middle; gone when only «/…/» would fit.
            let room = Rect::from_min_max(pos2(title.left() + name_w + 10.0, title.top()), title.max);
            let whole = self.path.to_string_lossy().into_owned();
            let cut = self.elide_middle(&p, &whole, room.width(), self.ui_text(), PLAIN);
            if room.width() > 40.0 && cut.chars().count() > 5 {
                self.text_in(&p, room, false, &cut, self.ui_text(), c(t.fg_dim), PLAIN);
            }
        }
        ui.interact(title, ui.scope_id().with(("título", side)), Sense::hover())
            .on_hover_text(self.path.to_string_lossy());
        let body = Rect::from_min_max(pos2(inner.left(), inner.top() + 22.0), inner.max);
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("panel", side)).max_rect(body));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        self.view(&mut child);
    }

    // ---- the session ----

    /// WIN-81: the folder of the first panel of each tab, in order, and
    /// whether the tab that is showing is split.
    pub(super) fn save_session(&mut self) {
        let first = match (&self.other, self.right_active) {
            (Some(other), true) => other.path.clone(),
            _ => self.path.clone(),
        };
        let tabs: Vec<String> = self
            .tabs
            .iter()
            .map(|slot| match slot {
                Some(tab) => luna_core::admin::for_session(tab.first()).to_string_lossy().into_owned(),
                None => luna_core::admin::for_session(&first).to_string_lossy().into_owned(),
            })
            .collect();
        self.settings.set_list("session/tabs", &tabs);
        self.settings.set("session/split", self.other.is_some());
        self.save_settings();
    }

    /// WIN-82: the tabs of the last session, the first one showing and,
    /// if it was so, split.
    pub(super) fn restore_session(&mut self, ctx: &egui::Context) {
        if !self.settings.bool("behavior/restoreSession", true) {
            return;
        }
        let folders: Vec<PathBuf> = self
            .settings
            .list("session/tabs")
            .into_iter()
            .map(PathBuf::from)
            .filter(|p| p.is_dir() || luna_core::virt::Virtual::parse(&p.to_string_lossy()).is_some())
            .collect();
        let Some((first, rest)) = folders.split_first() else { return };
        if *first != self.path {
            self.load(ctx, first.clone());
        }
        for folder in rest {
            self.new_tab(ctx, folder.clone(), false);
        }
        if self.settings.bool("session/split", false) {
            self.toggle_split(ctx);
            self.switch_pane(); // the first panel stays the active one
        }
    }
}
