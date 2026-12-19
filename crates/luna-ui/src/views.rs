//! The views that show more than one folder — the tree and the columns
//! (PAN-42, PAN-43, MOD-21) — and the compact one (PAN-38).
//!
//! `shown` stays one flat list, the order the keyboard walks, and `levels`
//! says of each item how deep it is: its depth in the tree, or its column.
//! The folders under the panel's own are listed when they are opened and
//! kept in `subs`.

use super::*;
use std::collections::HashSet;

/// PAN-38: how wide a cell of the compact view is.
const COMPACT_W: f32 = 260.0;
/// PAN-43: how wide a column is.
const COLUMN_W: f32 = 230.0;
const COLUMN_MIN: f32 = 120.0;
const COLUMN_MAX: f32 = 800.0;

/// The tree, flat: each folder that is open is followed by what it holds.
fn flatten(out: &mut Vec<Entry>, levels: &mut Vec<u16>, list: Vec<Entry>, depth: u16, app: &App) {
    for e in list {
        let open = e.is_dir && app.expanded.contains(&e.path);
        let path = e.path.clone();
        out.push(e);
        levels.push(depth);
        if open && depth < 64 {
            if let Some(children) = app.children(&path) {
                flatten(out, levels, children, depth + 1, app);
            }
        }
    }
}

impl App {
    /// What a folder under the panel's holds, sorted; hidden files as the
    /// setting says. The text of the filter does not reach in here (PAN-62).
    fn children(&self, folder: &Path) -> Option<Vec<Entry>> {
        let mut list: Vec<Entry> = self
            .subs
            .get(folder)?
            .iter()
            .filter(|e| self.filter.show_hidden || !e.hidden)
            .cloned()
            .collect();
        sort::sort(&mut list, self.order, &self.names);
        Some(list)
    }

    /// Makes `shown` and `levels` from the top of the listing, already
    /// filtered and sorted, as the view asks.
    pub(super) fn lay_out(&mut self, top: Vec<Entry>) {
        let (mut shown, mut levels) = (Vec::new(), Vec::new());
        match self.view {
            View::Tree => flatten(&mut shown, &mut levels, top, 0, self),
            View::Columns => {
                levels = vec![0; top.len()];
                shown = top;
                for (k, folder) in self.chain.iter().enumerate() {
                    let children = self.children(folder).unwrap_or_default();
                    levels.extend(std::iter::repeat_n(k as u16 + 1, children.len()));
                    shown.extend(children);
                }
            }
            // GRP-02 to 04: the groups of the icon view one after another,
            // each item's group in `levels`.
            View::Icons if self.ui_places_grouping() => (shown, levels) = self.ui_places_lay_out(top),
            _ => {
                levels = vec![0; top.len()];
                shown = top;
            }
        }
        self.shown = shown;
        self.levels = levels;
    }

    /// MOD-21: lists a folder under the panel's, in another thread.
    fn request_sub(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.ui_admin_sub(ctx, &path) {
            return; // root's folders
        }
        let (generation, tx, ctx) = (self.generation, self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = luna_core::list_dir(&path).map_err(|e| e.to_string());
            if tx.send(Msg::Sub { generation, path, result }).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    /// The folders that are open are listed again with the panel's.
    pub(super) fn refresh_subs(&mut self, ctx: &egui::Context) {
        let open: HashSet<PathBuf> = self.expanded.iter().chain(&self.chain).cloned().collect();
        self.subs.retain(|path, _| open.contains(path));
        for path in open {
            self.request_sub(ctx, path);
        }
        self.watch_subs();
    }

    /// PAN-42: a change in a folder open in the tree or the columns lists
    /// the panel again like one in its own folder.
    pub(super) fn watch_subs(&mut self) {
        let mut open: Vec<PathBuf> = self.expanded.iter().chain(&self.chain).cloned().collect();
        open.sort();
        open.dedup();
        self.watcher.watch_also(&open);
    }

    /// PAN-18: in the tree a folder opens and closes where it is.
    pub(super) fn toggle_expanded(&mut self, ctx: &egui::Context, path: &Path) {
        if !self.expanded.remove(path) {
            self.expanded.insert(path.to_owned());
            if !self.subs.contains_key(path) {
                self.request_sub(ctx, path.to_owned());
            }
        }
        self.watch_subs();
        self.arrange();
    }

    /// PAN-43: the item chosen in a column; a folder shows what it holds in
    /// the next one, and the columns after that go.
    pub(super) fn choose(&mut self, ctx: &egui::Context, path: &Path) {
        let Some(at) = self.shown.iter().position(|e| e.path == path) else { return };
        let level = self.levels.get(at).copied().unwrap_or(0) as usize;
        let folder = self.shown[at].is_dir;
        if folder && self.chain.get(level).map(PathBuf::as_path) == Some(path) && self.chain.len() == level + 1 {
            return; // already the last one open
        }
        self.chain.truncate(level);
        if folder {
            self.chain.push(path.to_owned());
            if !self.subs.contains_key(path) {
                self.request_sub(ctx, path.to_owned());
            }
        }
        self.watch_subs();
        self.arrange();
    }

    /// KEY-46, KEY-47 where the views differ. Says whether the key was its.
    pub(super) fn step_in_levels(&mut self, ctx: &egui::Context, key: Key) -> bool {
        let at = self.selection.current().and_then(|c| self.shown.iter().position(|e| e.path == c));
        let level = |i: usize| self.levels.get(i).copied().unwrap_or(0);
        match (self.view, key, at) {
            // The tree: ← closes or goes to the folder it is in; → opens
            // or goes in.
            (View::Tree, Key::ArrowLeft, Some(i)) => {
                let e = self.shown[i].clone();
                if e.is_dir && self.expanded.contains(&e.path) {
                    self.toggle_expanded(ctx, &e.path);
                } else if let Some(parent) = (0..i).rev().find(|&k| level(k) < level(i)) {
                    let path = self.shown[parent].path.clone();
                    self.selection.only(&path);
                }
                true
            }
            (View::Tree, Key::ArrowRight, Some(i)) => {
                let e = self.shown[i].clone();
                if e.is_dir && !self.expanded.contains(&e.path) {
                    self.toggle_expanded(ctx, &e.path);
                } else if e.is_dir && self.levels.get(i + 1).is_some_and(|l| *l > level(i)) {
                    let path = self.shown[i + 1].path.clone();
                    self.selection.only(&path);
                }
                true
            }
            // The columns: ↑ and ↓ stay in theirs; → goes into the folder,
            // ← back to it.
            (View::Columns, Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End, _) => {
                let column = at.map(level).unwrap_or(0);
                let rows: Vec<usize> = (0..self.shown.len()).filter(|&k| level(k) == column).collect();
                let here = at.and_then(|i| rows.iter().position(|&k| k == i));
                let to = match (key, here) {
                    (Key::End, _) => rows.last(),
                    (Key::Home, _) | (_, None) => rows.first(),
                    (Key::ArrowUp, Some(h)) => rows.get(h.saturating_sub(1)),
                    (_, Some(h)) => rows.get((h + 1).min(rows.len().saturating_sub(1))),
                };
                if let Some(path) = to.map(|&k| self.shown[k].path.clone()) {
                    self.selection.only(&path);
                    self.choose(ctx, &path);
                }
                true
            }
            (View::Columns, Key::ArrowRight, Some(i)) => {
                if self.shown[i].is_dir {
                    let path = self.shown[i].path.clone();
                    let next = level(i) + 1;
                    self.choose(ctx, &path);
                    if let Some(first) = self.levels.iter().position(|&l| l == next) {
                        let path = self.shown[first].path.clone();
                        self.selection.only(&path);
                        self.choose(ctx, &path);
                    }
                }
                true
            }
            (View::Columns, Key::ArrowLeft, Some(i)) => {
                if let Some(parent) = (level(i) as usize).checked_sub(1).and_then(|k| self.chain.get(k)).cloned() {
                    self.selection.only(&parent);
                    self.choose(ctx, &parent);
                }
                true
            }
            _ => false,
        }
    }

    /// PAN-42: the thin arrow of a folder in the tree.
    pub(super) fn tree_arrow(&self, ui: &egui::Ui, rect: Rect, open: bool, hovered: bool) {
        let m = rect.center();
        let color = alpha(self.theme.fg, if hovered { 255 } else { 153 });
        let points = if open {
            vec![m + vec2(-3.5, -1.75), m + vec2(0.0, 1.75), m + vec2(3.5, -1.75)]
        } else {
            vec![m + vec2(-1.75, -3.5), m + vec2(1.75, 0.0), m + vec2(-1.75, 3.5)]
        };
        ui.painter().add(egui::Shape::line(points, Stroke::new(1.5, color)));
    }

    /// PAN-38: columns from top to bottom that scroll sideways; cells of
    /// 260 px by the icon and 8 more, the name cut in the middle.
    pub(super) fn compact_view(&mut self, ui: &mut egui::Ui) {
        let t = self.theme.clone();
        let icon = LIST_ICON_SIZES[self.list_zoom];
        // THM-22: wider and taller with bigger letters.
        let cell = vec2(
            (COMPACT_W * self.view_text() / TEXT).round(),
            (icon + 8.0).max((self.view_text() * 1.7).round()),
        );
        let shown = std::mem::take(&mut self.shown);
        let rows = (((ui.available_height() - 14.0) / cell.y).floor() as usize).max(1);
        let count = shown.len().div_ceil(rows);
        self.per_row = 1;
        self.across = rows;
        self.page_rows = rows;
        let current = self.selection.current().and_then(|c| shown.iter().position(|e| e.path == c));
        // «Desplazamiento»: this view scrolls sideways, and it is that offset
        // the folder keeps for when one comes back to it.
        let mut area = egui::ScrollArea::horizontal().auto_shrink([false, false]);
        if let Some(x) = self.ui_search_scroll_back() {
            area = area.horizontal_scroll_offset(x);
        }
        let scrolled = area.show_viewport(ui, |ui, viewport| {
            ui.set_min_size(vec2(count as f32 * cell.x, rows as f32 * cell.y));
            let origin = ui.min_rect().min;
            let place = |i: usize| Rect::from_min_size(origin + vec2((i / rows) as f32 * cell.x, (i % rows) as f32 * cell.y), cell);
            if let (true, Some(at)) = (self.scroll_to_current, current) {
                ui.scroll_to_rect(place(at), None);
                self.scroll_to_current = false;
            }
            if let Some(band) = self.band_rect(ui, origin.y) {
                let hits = (0..shown.len()).filter(|&i| band.intersects(place(i).shrink(2.0)));
                let kept = self.band.as_ref().map(|b| b.kept.clone()).unwrap_or_default();
                self.selection.band(&shown, &kept, hits);
            }
            // Only the columns in sight are built (UI-02).
            let first = ((viewport.left() / cell.x).floor().max(0.0) as usize) * rows;
            let last = (((viewport.right() / cell.x).ceil() as usize) * rows).min(shown.len());
            for (i, e) in shown.iter().enumerate().take(last).skip(first) {
                let rect = place(i).shrink2(vec2(2.0, 1.0));
                let resp = ui.interact(rect, ui.scope_id().with(("compacta", i)), Sense::click_and_drag());
                let p = ui.painter();
                if self.selection.contains(&e.path) {
                    p.rect_filled(rect, look::radius_small(), alpha(t.accent, 70));
                } else if resp.hovered() {
                    p.rect_filled(rect, look::radius_small(), alpha(t.fg, 18));
                }
                self.current_mark(p, rect, e);
                self.file_icon(
                    p,
                    Rect::from_center_size(pos2(rect.left() + 4.0 + icon / 2.0, rect.center().y), vec2(icon, icon)),
                    e,
                );
                let name = Rect::from_min_max(pos2(rect.left() + icon + 10.0, rect.top()), pos2(rect.right() - 6.0, rect.bottom()));
                if self.renaming.as_ref().is_some_and(|r| r.path == e.path) {
                    self.rename_field(ui, name.expand2(vec2(4.0, -1.0)), false);
                } else {
                    let face = Face { italic: e.is_link, ..PLAIN };
                    let text = self.elide_middle(p, &e.display_name(), name.width(), self.view_text(), face);
                    self.text_in(p, name, false, &text, self.view_text(), self.name_color(e), face);
                    self.ui_places_dot_after_name(p, name, &text, self.view_text(), face, e);
                    let resp = resp.on_hover_text(self.tip(e));
                    self.item_clicks(&resp, e, &shown);
                }
            }
        });
        self.ui_search_scrolled(scrolled.state.clamped_offset().x);
        self.shown = shown;
    }

    /// PAN-43: how wide the column at `column` is: what the user gave it,
    /// or the usual width grown with the text (THM-22).
    pub(super) fn column_w(&self, column: usize) -> f32 {
        self.column_ws.get(column).copied().flatten().unwrap_or(COLUMN_W * self.view_text() / TEXT)
    }

    /// PAN-43: a column for the panel's folder and one more for each folder
    /// chosen, to the right of the one it is in.
    pub(super) fn columns_view(&mut self, ui: &mut egui::Ui) {
        let t = self.theme.clone();
        let icon = LIST_ICON_SIZES[self.list_zoom];
        let row_h = (icon + 4.0).max(26.0).max((self.view_text() * 1.7).round());
        let shown = std::mem::take(&mut self.shown);
        let levels = std::mem::take(&mut self.levels);
        self.per_row = 1;
        self.across = 1;
        self.page_rows = ((ui.available_height() / row_h) as usize).max(1);
        let count = self.chain.len() + 1;
        let current = self.selection.current().and_then(|c| shown.iter().position(|e| e.path == c));
        let height = ui.available_height();
        let mut chosen = None;
        let back = self.ui_search_scroll_back();
        let mut first_y = None;
        egui::ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.horizontal_top(|ui| {
                for column in 0..count {
                    let rows: Vec<usize> = (0..shown.len()).filter(|&i| levels[i] as usize == column).collect();
                    let width = self.column_w(column);
                    let (rect, _) = ui.allocate_exact_size(vec2(width, height - 14.0), Sense::hover());
                    ui.painter().vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, c(t.muted)));
                    // PAN-43: its right edge is a handle that makes it wider
                    // or narrower.
                    let edge = Rect::from_x_y_ranges(rect.right() - 4.0..=rect.right() + 2.0, rect.y_range());
                    let handle = ui
                        .interact(edge, egui::Id::unique(("columna-borde", column)), Sense::drag())
                        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                    if handle.dragged() {
                        let to = (width + handle.drag_delta().x).clamp(COLUMN_MIN, COLUMN_MAX);
                        if self.column_ws.len() <= column {
                            self.column_ws.resize(column + 1, None);
                        }
                        self.column_ws[column] = Some(to);
                    }
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt(("columna", column))
                            .max_rect(rect.shrink2(vec2(2.0, 0.0)))
                            .layout(egui::Layout::top_down(Align::Min)),
                    );
                    // Each folder keeps its own place: a column that shows
                    // another folder starts at its top, not where the one
                    // before it was left.
                    let folder = if column == 0 { Some(&self.path) } else { self.chain.get(column - 1) };
                    // PAN-15: a rubber band stays in the column it began in.
                    let band_here = match self.band.as_mut() {
                        Some(b) => {
                            if b.column.is_none() && b.pressed.is_some_and(|p| rect.x_range().contains(p.x)) {
                                b.column = Some(column);
                            }
                            b.column == Some(column)
                        }
                        None => false,
                    };
                    // KEY: the first column is scrolled back to where it was
                    // when the history goes back to its folder.
                    let scrolled = egui::ScrollArea::vertical()
                        .id_salt(("columna", folder))
                        .auto_shrink([false, false])
                        .restored(if column == 0 { back } else { None })
                        .show_rows(&mut child, row_h, rows.len(), |ui, range| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                            let top = ui.max_rect().top() - range.start as f32 * row_h;
                            if let (true, Some(at)) = (self.scroll_to_current, current.and_then(|c| rows.iter().position(|&i| i == c))) {
                                self.scroll_to(ui, top, at, row_h);
                            }
                            if band_here {
                                if let Some(band) = self.band_rect(ui, top) {
                                    let left = ui.max_rect().left();
                                    let hits: Vec<usize> = rows
                                        .iter()
                                        .enumerate()
                                        .filter(|(k, _)| {
                                            let row = Rect::from_min_size(pos2(left, top + *k as f32 * row_h), vec2(width, row_h));
                                            band.intersects(row)
                                        })
                                        .map(|(_, &i)| i)
                                        .collect();
                                    let kept = self.band.as_ref().map(|b| b.kept.clone()).unwrap_or_default();
                                    self.selection.band(&shown, &kept, hits.into_iter());
                                }
                            }
                            for &i in &rows[range] {
                                let e = &shown[i];
                                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click_and_drag());
                                let p = ui.painter();
                                let mark = rect.shrink(1.0);
                                // The folder whose column is open stays marked, fainter.
                                let open = self.chain.get(column) == Some(&e.path);
                                if self.selection.contains(&e.path) {
                                    p.rect_filled(mark, look::radius_small(), alpha(t.accent, 70));
                                } else if open {
                                    p.rect_filled(mark, look::radius_small(), alpha(t.accent, 30));
                                } else if resp.hovered() {
                                    p.rect_filled(mark, look::radius_small(), alpha(t.fg, 18));
                                }
                                self.current_mark(p, mark, e);
                                self.file_icon(
                                    p,
                                    Rect::from_center_size(pos2(rect.left() + 4.0 + icon / 2.0, rect.center().y), vec2(icon, icon)),
                                    e,
                                );
                                let name = Rect::from_min_max(pos2(rect.left() + icon + 10.0, rect.top()), pos2(rect.right() - 16.0, rect.bottom()));
                                if e.is_dir {
                                    let arrow = Rect::from_center_size(pos2(rect.right() - 9.0, rect.center().y), vec2(10.0, 10.0));
                                    self.tree_arrow(ui, arrow, false, open);
                                }
                                if self.renaming.as_ref().is_some_and(|r| r.path == e.path) {
                                    self.rename_field(ui, name.expand2(vec2(4.0, -2.0)), false);
                                } else {
                                    let face = Face { italic: e.is_link, ..PLAIN };
                                    let text = self.elide_middle(p, &e.display_name(), name.width(), self.view_text(), face);
                                    self.text_in(p, name, false, &text, self.view_text(), self.name_color(e), face);
                                    self.ui_places_dot_after_name(p, name, &text, self.view_text(), face, e);
                                    if resp.clicked() && !ui.input(|i| i.modifiers.command || i.modifiers.shift) {
                                        chosen = Some(e.path.clone());
                                    }
                                    let resp = resp.on_hover_text(self.tip(e));
                                    self.item_clicks(&resp, e, &shown);
                                }
                            }
                        });
                    if column == 0 {
                        first_y = Some(scrolled.state.clamped_offset().y);
                    }
                }
            });
        });
        if let Some(y) = first_y {
            self.ui_search_scrolled(y);
        }
        self.scroll_to_current = false;
        self.shown = shown;
        self.levels = levels;
        if let Some(path) = chosen {
            self.acts.push(Act::Choose(path));
        }
    }
}
