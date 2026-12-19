//! The integrated terminal (TER, WIN-70 to 74, KEY-30): a panel under the
//! files with a shell in it, shown and hidden with F4.
//!
//! Part of `App` (see `app.rs`): what this file keeps is in [`State`], what
//! it does later in the frame is an [`Act`], and the window calls the
//! `ui_term_*` functions below at the places their names say.
//!
//! The shell and its pty are `luna_platform::pty`; the emulation (xterm,
//! scrollback, selection) is `alacritty_terminal`'s `Term`; the drawing,
//! the keys and the mouse are here. The pty's thread sends what the shell
//! writes through a channel and wakes the window, which reads it in
//! [`App::ui_term_poll`]: no timer runs while nothing happens (TER-04).
//! In the tests (`fake_bin`) the shell is `/bin/sh` with a home folder of
//! the test's and nothing of the user's read at start.

use super::*;
use alacritty_terminal::event::{Event as TermEvent, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{self as at, Line, Point, Side};
use alacritty_terminal::selection::{Selection as TermSelection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor, Processor, Rgb as AnsiRgb};
use egui::Vec2;
use luna_platform::pty::{self, Pty, Spec};
use std::sync::Mutex;

#[cfg(test)]
#[path = "ui_term_tests.rs"]
mod tests;

/// TER-20: lines kept above the screen.
const HISTORY: usize = 5000;
/// TER-21: the margin around the cells.
const PAD_X: f32 = 6.0;
const PAD_Y: f32 = 4.0;
/// TER-21: the terminal itself is never lower than this.
const MIN_HEIGHT: f32 = 48.0;
/// THM-29: the divider between the files and the terminal.
const DIVIDER: f32 = 5.0;
/// TER-02: the stored height is kept between these.
const LOWEST: f32 = 80.0;
const ROOM_ABOVE: f32 = 120.0;
/// What one frame reads of the shell at most; the rest, in the next ones.
const PER_FRAME: usize = 1 << 20;

/// The focus of the window's keys while it is in the terminal.
fn term_id() -> egui::Id {
    egui::Id::unique("luna-terminal")
}

/// The grid's size, as the emulation asks for it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Size {
    rows: usize,
    cols: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// What the emulation asks of the window: answers to write back to the
/// shell, mostly. Kept until the poll that fed it looks.
#[derive(Clone, Default)]
struct Events(Arc<Mutex<Vec<TermEvent>>>);

impl EventListener for Events {
    fn send_event(&self, event: TermEvent) {
        if let Ok(mut events) = self.0.lock() {
            events.push(event);
        }
    }
}

/// A running shell and its screen.
struct Session {
    pty: Pty,
    output: Receiver<Vec<u8>>,
    term: Term<Events>,
    events: Events,
    parser: Processor,
    size: Size,
    /// The folder the shell was last sent to (or started in): TER-09.
    followed: PathBuf,
}

pub(super) struct State {
    session: Option<Session>,
    /// The panel is showing (TER-01).
    pub(super) visible: bool,
    /// Its height, from `terminal/height` each time it is shown (TER-02).
    height: f32,
    /// The divider is being dragged.
    resizing: bool,
    /// Take the focus when next drawn.
    want_focus: bool,
    /// TER-11: an item clicked once, and when; written once no second click came.
    clicked: Option<(PathBuf, Instant)>,
    /// What a touchpad has scrolled and is not a line yet.
    wheel: f32,
    /// Where the cells were last drawn, and their size.
    area: Rect,
    cell: Vec2,
    /// Which characters the monospaced font has (the toolkit panics on one it lacks).
    glyphs: HashMap<char, bool>,
    /// What Ctrl+Shift+C and the selection copied last.
    pub(super) copied: Option<String>,
    /// In the tests, the clipboard and the primary selection.
    pub(super) test_clip: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        State {
            session: None,
            visible: false,
            height: 200.0,
            resizing: false,
            want_focus: false,
            clicked: None,
            wheel: 0.0,
            area: Rect::NOTHING,
            cell: vec2(7.0, 14.0),
            glyphs: HashMap::new(),
            copied: None,
            test_clip: None,
        }
    }
}

pub(super) enum Act {
    /// F4 and the button «Terminal (F4)».
    Toggle,
}

impl App {
    pub(super) fn ui_term_act(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Toggle if self.ui_term.visible => self.term_hide(ctx),
            Act::Toggle => self.term_show(ctx),
        }
    }

    /// TER-01, TER-02: shows the panel, starting a shell the first time
    /// (or after the last one ended), in the active panel's folder.
    fn term_show(&mut self, ctx: &egui::Context) {
        if !pty::AVAILABLE {
            return;
        }
        if self.ui_term.session.is_none() {
            let dir = if self.path.is_absolute() && self.path.is_dir() {
                self.path.clone()
            } else {
                self.home.clone().unwrap_or_else(|| PathBuf::from("/"))
            };
            let spec = match &self.fake_bin {
                Some(bin) => {
                    let home = bin.dir.with_file_name("casa-terminal");
                    let _ = std::fs::create_dir_all(&home);
                    Spec::plain_sh(&dir, &home)
                }
                None => Spec::user(&dir),
            };
            let wake = ctx.clone();
            match Pty::start(&spec, move || wake.request_repaint()) {
                Ok((pty, output)) => {
                    let events = Events::default();
                    let size = Size {
                        rows: spec.rows as usize,
                        cols: spec.cols as usize,
                    };
                    let config = Config {
                        scrolling_history: HISTORY,
                        osc52: Osc52::Disabled,
                        ..Config::default()
                    };
                    self.ui_term.session = Some(Session {
                        pty,
                        output,
                        term: Term::new(config, &size, events.clone()),
                        events,
                        parser: Processor::new(),
                        size,
                        followed: spec.dir.clone(),
                    });
                }
                Err(e) => {
                    // TER-06: as if the shell had ended at once.
                    self.note = Some(tools_fill(self.t("No se pudo abrir el terminal: %1"), &e.to_string()));
                    return;
                }
            }
        }
        self.ui_term.visible = true;
        self.ui_term.want_focus = true;
        self.ui_term.height = luna_core::setkeys::int(&self.settings, "terminal/height") as f32;
    }

    /// TER-02: hiding keeps the shell; the keys go back to the files.
    fn term_hide(&mut self, ctx: &egui::Context) {
        self.ui_term.visible = false;
        self.ui_term.resizing = false;
        ctx.memory_mut(|m| m.surrender_focus(term_id()));
    }

    /// Start of each frame: what the shell wrote, whether it ended, the
    /// folder to follow and a click waiting to be written.
    pub(super) fn ui_term_poll(&mut self, ctx: &egui::Context) {
        let Some(s) = self.ui_term.session.as_mut() else { return };
        let mut read = 0;
        let mut ended = false;
        while read < PER_FRAME {
            match s.output.try_recv() {
                Ok(bytes) => {
                    read += bytes.len();
                    s.parser.advance(&mut s.term, &bytes);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    ended = true;
                    break;
                }
            }
        }
        if read >= PER_FRAME {
            ctx.request_repaint();
        }
        // A synchronized update (DEC 2026) left open ends at its time.
        if let Some(at) = s.parser.sync_timeout().sync_timeout() {
            let now = std::time::Instant::now();
            if now >= at {
                s.parser.stop_sync(&mut s.term);
            } else {
                ctx.request_repaint_after(at - now);
            }
        }
        let events: Vec<TermEvent> = s.events.0.lock().map(|mut e| std::mem::take(&mut *e)).unwrap_or_default();
        let palette = palette(&self.theme);
        for event in events {
            match event {
                TermEvent::PtyWrite(text) => s.pty.write(text.into_bytes()),
                TermEvent::ColorRequest(index, answer) => {
                    let color = match index {
                        256 => c(self.theme.fg),
                        257 => c(self.theme.bg),
                        i => indexed(i.min(255) as u8, &palette, s.term.colors()),
                    };
                    s.pty.write(
                        answer(AnsiRgb {
                            r: color.r(),
                            g: color.g(),
                            b: color.b(),
                        })
                        .into_bytes(),
                    );
                }
                TermEvent::TextAreaSizeRequest(answer) => {
                    let size = WindowSize {
                        num_lines: s.size.rows as u16,
                        num_cols: s.size.cols as u16,
                        cell_width: self.ui_term.cell.x as u16,
                        cell_height: self.ui_term.cell.y as u16,
                    };
                    s.pty.write(answer(size).into_bytes());
                }
                _ => {}
            }
        }
        if ended {
            // TER-03: the panel goes, the button is unchecked and the next
            // F4 starts a new shell.
            self.ui_term.session = None;
            self.ui_term.clicked = None;
            self.term_hide(ctx);
            return;
        }
        // TER-09: the shell follows the active panel, only while it waits
        // for orders; a folder it could not be sent to is tried again later.
        if self.ui_term.visible && s.followed != self.path {
            match pty::cd_command(&self.path) {
                Some(cd) if s.pty.at_prompt() => {
                    s.pty.write(cd);
                    s.followed = self.path.clone();
                }
                Some(_) => {}
                None => s.followed = self.path.clone(),
            }
        }
        // TER-11: a single click is written once no second one can come.
        if let Some((path, when)) = self.ui_term.clicked.clone() {
            let wait = Duration::from_secs_f64(ctx.options(|o| o.input_options.max_double_click_delay));
            let gone = when.elapsed();
            if gone >= wait {
                self.ui_term.clicked = None;
                let here = s.pty.cwd().unwrap_or_else(|| s.followed.clone());
                let word = if path.parent() == Some(here.as_path()) {
                    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
                } else {
                    path.to_string_lossy().into_owned()
                };
                self.term_insert(&format!("{} ", pty::quote(&word)), true);
            } else {
                ctx.request_repaint_after(wait - gone);
            }
        }
    }

    /// KEY-30: F4 anywhere. TER-14: with the focus in the terminal every
    /// other key is the shell's, but Shift+F4, which is left for the window.
    pub(super) fn ui_term_keys(&mut self, ctx: &egui::Context) -> bool {
        if !pty::AVAILABLE {
            return false;
        }
        // F4 alone: Shift+F4 is the terminal apart (ui_open.rs).
        let f4 = |e: &egui::Event| matches!(e, egui::Event::Key { key: Key::F4, pressed: true, modifiers, .. } if modifiers.is_none());
        let pressed = ctx.input_mut(|i| {
            let found = i.events.iter().any(f4);
            i.events.retain(|e| !f4(e));
            found
        });
        if pressed {
            self.acts.push(super::Act::UiTerm(Act::Toggle));
            return true;
        }
        if !self.ui_term.visible || self.ui_term.session.is_none() || !ctx.memory(|m| m.has_focus(term_id())) {
            return false;
        }
        let (events, modifiers) = ctx.input_mut(|i| {
            let all = std::mem::take(&mut i.events);
            let (mine, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|e| match e {
                egui::Event::Key { key: Key::F4, .. } => false,
                egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Copy | egui::Event::Cut => true,
                egui::Event::Ime(egui::ImeEvent::Commit(_)) => true,
                _ => false,
            });
            i.events = rest;
            (mine, i.modifiers)
        });
        for event in events {
            match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers: m,
                    ..
                } => self.term_key(key, m),
                egui::Event::Text(text) | egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                    let mut bytes = Vec::new();
                    if modifiers.alt {
                        bytes.push(0x1b); // TER-16: Alt stays as a prefix
                    }
                    bytes.extend_from_slice(text.as_bytes());
                    self.term_send(bytes);
                }
                egui::Event::Paste(text) => self.term_paste(&text),
                egui::Event::Copy => self.term_copy(),
                _ => {}
            }
        }
        false
    }

    /// One key that went down in the terminal (TER-15, TER-16).
    fn term_key(&mut self, key: Key, m: egui::Modifiers) {
        let ctrl_shift = m.ctrl && m.shift && !m.alt;
        if ctrl_shift && key == Key::C {
            self.term_copy();
            return;
        }
        if ctrl_shift && key == Key::V {
            let text = match self.system_clip.as_mut() {
                Some(clip) => clip.text(),
                None => self.ui_term.test_clip.clone(),
            };
            if let Some(text) = text {
                self.term_paste(&text);
            }
            return;
        }
        if m.shift && !m.ctrl && !m.alt && matches!(key, Key::PageUp | Key::PageDown) {
            if let Some(s) = self.ui_term.session.as_mut() {
                let page = s.size.rows.saturating_sub(1).max(1) as i32;
                s.term.scroll_display(Scroll::Delta(if key == Key::PageUp { page } else { -page }));
            }
            return;
        }
        let app_cursor = self.ui_term.session.as_ref().is_some_and(|s| s.term.mode().contains(TermMode::APP_CURSOR));
        if let Some(bytes) = key_bytes(key, m, app_cursor) {
            self.term_send(bytes);
        }
    }

    /// What the keyboard types: the view goes back to the bottom first (TER-15).
    fn term_send(&mut self, bytes: Vec<u8>) {
        if let Some(s) = self.ui_term.session.as_mut() {
            s.term.scroll_display(Scroll::Bottom);
            s.pty.write(bytes);
        }
    }

    /// TER-15: Ctrl+Shift+C copies the selection; with none, nothing.
    fn term_copy(&mut self) {
        let Some(text) = self
            .ui_term
            .session
            .as_ref()
            .and_then(|s| s.term.selection_to_string())
            .filter(|t| !t.is_empty())
        else {
            return;
        };
        if let Some(clip) = self.system_clip.as_mut() {
            clip.set_text(&text);
        }
        self.ui_term.copied = Some(text);
    }

    /// TER-15, FALLO-22: a paste, as a bracketed paste when the program
    /// asked for it, with line ends as `\r` and no other control character.
    fn term_paste(&mut self, text: &str) {
        let Some(s) = self.ui_term.session.as_mut() else { return };
        let clean = clean_paste(text);
        if clean.is_empty() {
            return;
        }
        s.term.scroll_display(Scroll::Bottom);
        let bracketed = s.term.mode().contains(TermMode::BRACKETED_PASTE);
        s.pty.write(bracket(&clean, bracketed));
    }

    /// TER-13, FALLO-22: text Luna writes for the user (a clicked name,
    /// dropped paths), typed as keys. Nothing that drives the terminal gets
    /// through; a line end or a tab goes inside a bracketed paste so it can
    /// never run on its own, and is left out when the program asked for none.
    fn term_insert(&mut self, text: &str, only_at_prompt: bool) {
        let Some(s) = self.ui_term.session.as_mut() else { return };
        if only_at_prompt && !s.pty.at_prompt() {
            return;
        }
        let bracketed = s.term.mode().contains(TermMode::BRACKETED_PASTE);
        let clean: String = text
            .chars()
            .filter(|&ch| !pty::is_control(ch) || (bracketed && (ch == '\n' || ch == '\t')))
            .collect();
        if clean.is_empty() {
            return;
        }
        s.term.scroll_display(Scroll::Bottom);
        let control = clean.chars().any(|ch| (ch as u32) < 0x20);
        s.pty.write(bracket(&clean, control));
    }

    /// The hook of the views (TER-11): a plain click on an item is written
    /// once the double-click time is over; a double click writes nothing.
    pub(super) fn ui_term_item_click(&mut self, resp: &Response, e: &Entry) {
        if !self.ui_term.visible || self.ui_term.session.is_none() {
            return;
        }
        if resp.double_clicked() {
            self.ui_term.clicked = None;
            return;
        }
        let mods = resp.ctx.input(|i| i.modifiers);
        let set = |key: &str| luna_core::setkeys::flag(&self.settings, key);
        if resp.clicked()
            && !mods.command
            && !mods.ctrl
            && !mods.shift
            && !mods.alt
            && set("terminal/clickInserts")
            && !set("behavior/singleClick")
            && !self.ui_places_virtual_here()
        {
            self.ui_term.clicked = Some((e.path.clone(), Instant::now()));
            let wait = resp.ctx.options(|o| o.input_options.max_double_click_delay);
            resp.ctx.request_repaint_after(Duration::from_secs_f64(wait));
        }
    }

    /// TER-01, STA-01: the button of the status bar, marked while it shows.
    pub(super) fn ui_term_button(&mut self, ui: &mut egui::Ui, rect: Rect) {
        if !pty::AVAILABLE {
            return; // WIN-74
        }
        let tip = self.t("Terminal (F4)");
        let visible = self.ui_term.visible;
        let resp = self.tool(ui, rect, "terminal", 14.0, true, visible, tip);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, visible, tip));
        if resp.clicked() {
            self.acts.push(super::Act::UiTerm(Act::Toggle));
        }
    }

    /// The middle of the window: the terminal at the bottom (WIN-03), the
    /// files in the rest.
    pub(super) fn ui_term_and_panels(&mut self, ui: &mut egui::Ui) {
        self.ui_term_panel(ui);
        self.panels(ui);
    }

    /// WIN-03, WIN-70: the panel under the files, with its divider.
    fn ui_term_panel(&mut self, ui: &mut egui::Ui) {
        if !self.ui_term.visible || self.ui_term.session.is_none() {
            return;
        }
        let room = ui.available_rect_before_wrap().height();
        let highest = (room - ROOM_ABOVE).max(LOWEST);
        let height = self.ui_term.height.clamp(LOWEST, highest).max(MIN_HEIGHT);
        let t = self.theme.clone();
        // THM-30: as cards, the gap of 6 px is the divider, with no line.
        let cards = self.ui_look_cards();
        let strip = if cards { super::ui_look::GAP } else { DIVIDER };
        egui::Panel::bottom("terminal")
            .exact_size(height + strip)
            .resizable(false)
            .show_separator_line(false)
            .frame(if cards { egui::Frame::NONE } else { egui::Frame::NONE.fill(c(t.bg)) })
            .show(ui, |ui| {
                let whole = ui.max_rect();
                let divider = Rect::from_min_size(whole.min, vec2(whole.width(), strip));
                let area = Rect::from_min_max(pos2(whole.left(), divider.bottom()), whole.max);
                // THM-29: a line against the files, over a strip to drag.
                if !cards {
                    ui.painter().hline(divider.x_range(), divider.top() + 0.5, Stroke::new(1.0, c(t.muted)));
                }
                let area = self.ui_look_card(ui.painter(), area, 3.0); // WIN-05: 3 px inside the card
                let drag = ui.interact(divider, term_id().with("divisor"), Sense::drag());
                if drag.hovered() || drag.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                }
                if drag.dragged() {
                    self.ui_term.resizing = true;
                    self.ui_term.height = (height - drag.drag_delta().y).clamp(LOWEST, highest);
                }
                if drag.drag_stopped() && self.ui_term.resizing {
                    // TER-02: the height is kept when the divider is let go.
                    self.ui_term.resizing = false;
                    self.settings.set("terminal/height", self.ui_term.height.round() as i64);
                    self.save_settings();
                }
                self.term_area(ui, area);
            });
    }

    /// The cells, and what the mouse and drops do on them.
    fn term_area(&mut self, ui: &mut egui::Ui, area: Rect) {
        let ctx = ui.ctx().clone();
        let font = FontId::monospace(self.ui_text());
        let cell = ctx.fonts_mut(|f| vec2(f.glyph_width(&font, 'M').max(1.0).round(), f.row_height(&font).max(1.0).ceil()));
        self.ui_term.cell = cell;
        self.ui_term.area = area;
        // TER-20: the grid fills the panel, at least 2 columns × 1 row.
        let size = Size {
            cols: (((area.width() - 2.0 * PAD_X) / cell.x).floor() as usize).max(2),
            rows: (((area.height() - 2.0 * PAD_Y) / cell.y).floor() as usize).max(1),
        };
        if let Some(s) = self.ui_term.session.as_mut() {
            if s.size != size {
                s.size = size;
                s.term.resize(size);
                s.pty.resize(size.rows as u16, size.cols as u16);
            }
        }

        let resp = ui.interact(area, term_id(), Sense::click_and_drag());
        if std::mem::take(&mut self.ui_term.want_focus) || resp.clicked() || resp.drag_started() || resp.middle_clicked() {
            resp.request_focus();
        } else if resp.clicked_elsewhere() && resp.has_focus() {
            resp.surrender_focus();
        }
        ctx.memory_mut(|m| {
            m.set_focus_lock_filter(
                term_id(),
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
        let focused = resp.has_focus();
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::Text);
        }
        self.term_mouse(&ctx, &resp, area, cell);
        self.term_drops(&ctx, area);
        self.term_paint(ui, area, cell, focused);
    }

    /// Which cell is under `pos`, and which half of it.
    fn term_point(&self, pos: Pos2, area: Rect, cell: Vec2) -> Option<(Point, Side)> {
        let s = self.ui_term.session.as_ref()?;
        let x = (pos.x - area.left() - PAD_X) / cell.x;
        let y = (pos.y - area.top() - PAD_Y) / cell.y;
        let col = (x.max(0.0) as usize).min(s.size.cols - 1);
        let row = (y.max(0.0) as usize).min(s.size.rows - 1);
        let side = if x - x.floor() < 0.5 { Side::Left } else { Side::Right };
        let offset = s.term.grid().display_offset() as i32;
        Some((Point::new(Line(row as i32 - offset), at::Column(col)), side))
    }

    /// TER-17 to TER-19: the wheel, selecting by dragging, the middle button.
    fn term_mouse(&mut self, ctx: &egui::Context, resp: &Response, area: Rect, cell: Vec2) {
        // TER-18: by rows of text, not a rectangle.
        if resp.drag_started_by(egui::PointerButton::Primary) {
            let from = ctx.input(|i| i.pointer.press_origin()).unwrap_or(area.min);
            if let Some((point, side)) = self.term_point(from, area, cell) {
                if let Some(s) = self.ui_term.session.as_mut() {
                    s.term.selection = Some(TermSelection::new(SelectionType::Simple, point, side));
                }
            }
        }
        if resp.dragged_by(egui::PointerButton::Primary) {
            if let Some(pos) = resp.interact_pointer_pos() {
                if let Some((point, side)) = self.term_point(pos, area, cell) {
                    if let Some(sel) = self.ui_term.session.as_mut().and_then(|s| s.term.selection.as_mut()) {
                        sel.update(point, side);
                    }
                }
            }
        }
        if resp.drag_stopped_by(egui::PointerButton::Primary) {
            // TER-19: what is selected goes to the primary selection, not the clipboard.
            let text = self
                .ui_term
                .session
                .as_ref()
                .and_then(|s| s.term.selection_to_string())
                .filter(|t| !t.is_empty());
            if let Some(text) = text {
                if let Some(clip) = self.system_clip.as_mut() {
                    clip.set_primary(&text);
                }
            }
        }
        if resp.clicked() {
            if let Some(s) = self.ui_term.session.as_mut() {
                s.term.selection = None;
            }
        }
        if resp.middle_clicked() {
            let text = match self.system_clip.as_mut() {
                Some(clip) => clip.primary(),
                None => self.ui_term.test_clip.clone(),
            };
            if let Some(text) = text {
                self.term_paste(&text);
            }
        }
        // TER-17: 3 lines a notch; what a touchpad scrolls adds up.
        if !resp.hovered() {
            return;
        }
        let mut lines = 0i32;
        ctx.input(|i| {
            for e in &i.events {
                if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = e {
                    if modifiers.ctrl || modifiers.command {
                        continue;
                    }
                    match unit {
                        egui::MouseWheelUnit::Line => lines += (delta.y * 3.0).round() as i32,
                        egui::MouseWheelUnit::Page => lines += (delta.y * self.ui_term.session.as_ref().map_or(1, |s| s.size.rows) as f32) as i32,
                        egui::MouseWheelUnit::Point => {
                            self.ui_term.wheel += delta.y;
                            let whole = (self.ui_term.wheel / cell.y).trunc();
                            self.ui_term.wheel -= whole * cell.y;
                            lines += whole as i32;
                        }
                    }
                }
            }
        });
        if lines == 0 {
            return;
        }
        let Some(s) = self.ui_term.session.as_mut() else { return };
        if s.term.mode().contains(TermMode::ALT_SCREEN) {
            // less, man, vim: they scroll with the arrows.
            let app = s.term.mode().contains(TermMode::APP_CURSOR);
            let key = if lines > 0 { Key::ArrowUp } else { Key::ArrowDown };
            let one = key_bytes(key, egui::Modifiers::NONE, app).unwrap_or_default();
            s.pty.write(one.repeat(lines.unsigned_abs() as usize));
        } else {
            s.term.scroll_display(Scroll::Delta(lines));
        }
    }

    /// TER-12: files let go on the terminal are written as full, quoted
    /// paths, even while a program runs; they are never copied or moved.
    fn term_drops(&mut self, ctx: &egui::Context, area: Rect) {
        let over = ctx.pointer_latest_pos().is_some_and(|p| area.contains(p));
        if !over {
            return;
        }
        let mut paths: Vec<PathBuf> = Vec::new();
        // Dragged from Luna's own views, without the system's drag.
        let released = ctx.input(|i| i.pointer.any_released());
        if released && !self.system_drag && self.dragging.is_some() {
            paths = self.dragging.take().unwrap_or_default();
        }
        // By the system's drag (luna-dnd), Luna's own files or another program's.
        if let Some((landed, _, _)) = self.landed.take() {
            self.dnd_over = false;
            self.dragging = None;
            paths = landed;
        }
        // By the toolkit's.
        let dropped: Vec<PathBuf> = ctx.input_mut(|i| {
            std::mem::take(&mut i.raw.dropped_files)
                .into_iter()
                .map(|f| f.path().to_owned())
                .filter(|p| p.is_absolute())
                .collect()
        });
        if !dropped.is_empty() {
            paths = dropped;
        }
        if self.dragging.is_some() || self.dnd_over || ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, term_id().with("soltar")));
            p.rect_stroke(
                area.shrink(1.0),
                look::radius_small(),
                Stroke::new(1.5, c(self.theme.accent)),
                egui::StrokeKind::Inside,
            );
        }
        if paths.is_empty() {
            return;
        }
        let words: Vec<String> = paths.iter().map(|p| pty::quote(&p.to_string_lossy())).collect();
        self.term_insert(&format!("{} ", words.join(" ")), false);
        self.ui_term.want_focus = true;
        ctx.request_repaint();
    }

    /// TER-21 to TER-23: every cell one glyph, in the theme's colours.
    fn term_paint(&mut self, ui: &mut egui::Ui, area: Rect, cell: Vec2, focused: bool) {
        let t = self.theme.clone();
        let palette = palette(&t);
        let painter = ui.painter_at(area);
        painter.rect_filled(area, 0.0, c(t.bg));
        let Some(s) = self.ui_term.session.as_ref() else { return };
        let content = s.term.renderable_content();
        let offset = content.display_offset as i32;
        let selection = content.selection;
        let cursor = content.cursor;
        // TER-23: hidden if the program asks, or while scrolled back.
        let cursor_shown = cursor.shape != alacritty_terminal::vte::ansi::CursorShape::Hidden && offset == 0;
        let colors = content.colors;
        let origin = area.min + vec2(PAD_X, PAD_Y);
        let font = FontId::monospace(self.ui_text());

        struct Glyph {
            pos: Pos2,
            text: String,
            color: Color32,
            bold: bool,
            italic: bool,
        }
        let mut glyphs: Vec<Glyph> = Vec::new();
        let mut lines: Vec<(Rect, Color32, Flags)> = Vec::new();
        for indexed in content.display_iter {
            let cellv = indexed.cell;
            if cellv.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let row = indexed.point.line.0 + offset;
            let col = indexed.point.column.0;
            let wide = if cellv.flags.contains(Flags::WIDE_CHAR) { 2.0 } else { 1.0 };
            let rect = Rect::from_min_size(origin + vec2(col as f32 * cell.x, row as f32 * cell.y), vec2(cell.x * wide, cell.y));
            let mut fg = resolve(cellv.fg, &t, &palette, colors, true);
            let mut bg = resolve(cellv.bg, &t, &palette, colors, false);
            if cellv.flags.contains(Flags::DIM) {
                fg = fg.lerp_to_gamma(c(t.bg), 0.4);
            }
            if cellv.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
                if bg == Color32::TRANSPARENT {
                    bg = c(t.fg);
                }
                if fg == Color32::TRANSPARENT {
                    fg = c(t.bg);
                }
            }
            if cellv.flags.contains(Flags::HIDDEN) {
                fg = Color32::TRANSPARENT;
            }
            if selection.is_some_and(|r| r.contains(indexed.point)) {
                bg = look::selection(&t);
                fg = c(t.fg);
            }
            if cursor_shown && focused && cursor.point == indexed.point {
                bg = c(t.fg);
                fg = c(t.bg);
            }
            if bg != Color32::TRANSPARENT {
                painter.rect_filled(rect, 0.0, bg);
            }
            if fg == Color32::TRANSPARENT {
                continue;
            }
            let ch = cellv.c;
            if ch != ' ' && ch != '\0' && ch != '\t' {
                if let Some(blocks) = block(ch) {
                    for b in blocks {
                        let r = Rect::from_min_max(rect.lerp_inside(vec2(b.0, b.1)), rect.lerp_inside(vec2(b.2, b.3)));
                        painter.rect_filled(r, 0.0, fg.gamma_multiply(b.4));
                    }
                } else {
                    let mut text = ch.to_string();
                    if let Some(extra) = cellv.zerowidth() {
                        text.extend(extra.iter());
                    }
                    glyphs.push(Glyph {
                        pos: rect.min,
                        text,
                        color: fg,
                        bold: cellv.flags.contains(Flags::BOLD),
                        italic: cellv.flags.contains(Flags::ITALIC),
                    });
                }
            }
            if cellv.flags.intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT) {
                lines.push((rect, fg, cellv.flags));
            }
        }
        // Only characters the font has: the toolkit panics on the others.
        let mut known = std::mem::take(&mut self.ui_term.glyphs);
        let unknown: Vec<char> = glyphs.iter().flat_map(|g| g.text.chars()).filter(|ch| !known.contains_key(ch)).collect();
        if !unknown.is_empty() {
            ctx_fonts_check(ui.ctx(), &font, unknown, &mut known);
        }
        for g in glyphs {
            if !g.text.chars().all(|ch| known.get(&ch).copied().unwrap_or(false)) {
                continue;
            }
            let face = Face {
                bold: false,
                italic: g.italic,
                mono: true,
            };
            let galley = self.galley(&painter, &g.text, self.ui_text(), g.color, face);
            painter.galley(g.pos, galley.clone(), g.color);
            if g.bold {
                painter.galley(g.pos + vec2(0.6, 0.0), galley, g.color);
            }
        }
        self.ui_term.glyphs = known;
        for (rect, color, flags) in lines {
            let stroke = Stroke::new(1.0, color);
            if flags.intersects(Flags::ALL_UNDERLINES) {
                painter.hline(rect.x_range(), rect.bottom() - 1.5, stroke);
            }
            if flags.contains(Flags::STRIKEOUT) {
                painter.hline(rect.x_range(), rect.center().y, stroke);
            }
        }
        // TER-23: a dim outline when the focus is elsewhere.
        if cursor_shown && !focused {
            let row = cursor.point.line.0 + offset;
            let rect = Rect::from_min_size(origin + vec2(cursor.point.column.0 as f32 * cell.x, row as f32 * cell.y), cell);
            painter.rect_stroke(rect.shrink(0.5), 0.0, Stroke::new(1.0, c(t.fg_dim)), egui::StrokeKind::Inside);
        }
    }
}

fn ctx_fonts_check(ctx: &egui::Context, font: &FontId, chars: Vec<char>, known: &mut HashMap<char, bool>) {
    ctx.fonts_mut(|f| {
        for ch in chars {
            let has = f.has_glyph(font, ch);
            known.insert(ch, has);
        }
    });
}

/// `%1` of a text (the same as the tools' `fill`).
fn tools_fill(text: &str, value: &str) -> String {
    text.replace("%1", value)
}

/// THM-08: the 16 colours of the terminal from the theme. 0–7 `bgDark`,
/// red, green, yellow, blue, magenta, cyan, `fg`; 8 `muted`; 9–14 the
/// same as 1–6 and 15 `fg` (the theme keeps no `bright_*` of its own).
fn palette(t: &Theme) -> [Color32; 16] {
    let base = [t.bg_dark, t.red, t.green, t.yellow, t.blue, t.magenta, t.cyan, t.fg];
    let mut out = [Color32::BLACK; 16];
    for (i, rgb) in base.iter().enumerate() {
        out[i] = c(*rgb);
        out[i + 8] = c(*rgb);
    }
    out[8] = c(t.muted);
    out
}

/// Colour `i` of the 256: the theme's 16, a program's own (OSC 4), the 6×6×6
/// cube and the greys.
fn indexed(i: u8, palette: &[Color32; 16], colors: &alacritty_terminal::term::color::Colors) -> Color32 {
    if let Some(rgb) = colors[i as usize] {
        return Color32::from_rgb(rgb.r, rgb.g, rgb.b);
    }
    match i {
        0..=15 => palette[i as usize],
        16..=231 => {
            let n = i - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Color32::from_rgb(level(n / 36), level((n / 6) % 6), level(n % 6))
        }
        _ => {
            let v = 8 + (i - 232) * 10;
            Color32::from_rgb(v, v, v)
        }
    }
}

/// A cell's colour; the default background is see-through (the panel's own).
fn resolve(color: AnsiColor, t: &Theme, palette: &[Color32; 16], colors: &alacritty_terminal::term::color::Colors, fg: bool) -> Color32 {
    match color {
        AnsiColor::Spec(rgb) => Color32::from_rgb(rgb.r, rgb.g, rgb.b),
        AnsiColor::Indexed(i) => indexed(i, palette, colors),
        AnsiColor::Named(named) => {
            let own = colors[named as usize].map(|rgb| Color32::from_rgb(rgb.r, rgb.g, rgb.b));
            match named {
                NamedColor::Foreground | NamedColor::Cursor => own.unwrap_or(c(t.fg)),
                NamedColor::Background => own.unwrap_or(Color32::TRANSPARENT),
                NamedColor::BrightForeground => palette[15],
                NamedColor::DimForeground => c(t.fg_dim),
                n if (n as usize) < 16 => indexed(n as u8, palette, colors),
                n => {
                    // DimBlack… DimWhite: the normal colour, dimmed.
                    let base = (n as usize).saturating_sub(NamedColor::DimBlack as usize).min(7);
                    let _ = fg;
                    indexed(base as u8, palette, colors).lerp_to_gamma(c(t.bg), 0.4)
                }
            }
        }
    }
}

/// Left, top, right, bottom (fractions of the cell) and opacity.
type Part = (f32, f32, f32, f32, f32);

/// Block elements, painted as rectangles (fractions of the cell: left,
/// top, right, bottom, opacity), for the fonts that lack them.
fn block(ch: char) -> Option<Vec<Part>> {
    Some(match ch {
        '█' => vec![(0.0, 0.0, 1.0, 1.0, 1.0)],
        '▀' => vec![(0.0, 0.0, 1.0, 0.5, 1.0)],
        '▄' => vec![(0.0, 0.5, 1.0, 1.0, 1.0)],
        '▌' => vec![(0.0, 0.0, 0.5, 1.0, 1.0)],
        '▐' => vec![(0.5, 0.0, 1.0, 1.0, 1.0)],
        '░' => vec![(0.0, 0.0, 1.0, 1.0, 0.25)],
        '▒' => vec![(0.0, 0.0, 1.0, 1.0, 0.5)],
        '▓' => vec![(0.0, 0.0, 1.0, 1.0, 0.75)],
        _ => return None,
    })
}

/// TER-15, FALLO-22: what a paste may carry: text, tabs and line ends (as
/// `\r`). Nothing that drives the terminal, above all no ESC that could end
/// the bracketed paste.
pub(super) fn clean_paste(text: &str) -> String {
    text.replace("\r\n", "\r")
        .replace('\n', "\r")
        .chars()
        .filter(|&ch| !pty::is_control(ch) || ch == '\t' || ch == '\r')
        .collect()
}

/// The text, inside a bracketed paste when asked.
fn bracket(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.as_bytes().to_vec()
    }
}

/// TER-16: what a key sends, xterm's way, with its modifiers. Printable
/// characters come as text instead, and give `None` here unless Ctrl makes
/// them a control character.
pub(super) fn key_bytes(key: Key, m: egui::Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    let esc = |rest: &[u8], alt: bool| -> Vec<u8> {
        let mut out = Vec::new();
        if alt {
            out.push(0x1b);
        }
        out.extend_from_slice(rest);
        out
    };
    // Function keys beyond F12 are xterm's: F13–F24 as Shift+F1–F12,
    // F25–F35 as Ctrl+F1–F11.
    const F: [Key; 35] = [
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
        Key::F13,
        Key::F14,
        Key::F15,
        Key::F16,
        Key::F17,
        Key::F18,
        Key::F19,
        Key::F20,
        Key::F21,
        Key::F22,
        Key::F23,
        Key::F24,
        Key::F25,
        Key::F26,
        Key::F27,
        Key::F28,
        Key::F29,
        Key::F30,
        Key::F31,
        Key::F32,
        Key::F33,
        Key::F34,
        Key::F35,
    ];
    let mut m = m;
    let fkey = F.iter().position(|k| *k == key).map(|n| {
        if n >= 24 {
            m.ctrl = true;
        } else if n >= 12 {
            m.shift = true;
        }
        n % 12
    });
    let code = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.ctrl);
    let letter = |l: char, ss3: bool| -> Vec<u8> {
        if code == 1 {
            format!("\x1b{}{l}", if ss3 { 'O' } else { '[' }).into_bytes()
        } else {
            format!("\x1b[1;{code}{l}").into_bytes()
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if code == 1 {
            format!("\x1b[{n}~").into_bytes()
        } else {
            format!("\x1b[{n};{code}~").into_bytes()
        }
    };
    if let Some(n) = fkey {
        return Some(match n {
            0..=3 => letter(['P', 'Q', 'R', 'S'][n], true),
            _ => tilde([15, 17, 18, 19, 20, 21, 23, 24][n - 4]),
        });
    }
    Some(match key {
        Key::ArrowUp => letter('A', app_cursor),
        Key::ArrowDown => letter('B', app_cursor),
        Key::ArrowRight => letter('C', app_cursor),
        Key::ArrowLeft => letter('D', app_cursor),
        Key::Home => letter('H', app_cursor),
        Key::End => letter('F', app_cursor),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::Enter => esc(b"\r", m.alt),
        Key::Tab if m.shift => b"\x1b[Z".to_vec(),
        Key::Tab => esc(b"\t", m.alt),
        Key::Backspace => esc(if m.ctrl { b"\x08" } else { b"\x7f" }, m.alt),
        Key::Escape => esc(b"\x1b", m.alt),
        _ if m.ctrl || m.command => esc(&[ctrl_byte(key)?], m.alt),
        _ => return None,
    })
}

/// Ctrl+A…Z, Ctrl+Space and the other control characters a keyboard makes.
fn ctrl_byte(key: Key) -> Option<u8> {
    let name = key.name();
    if name.len() == 1 && name.as_bytes()[0].is_ascii_uppercase() {
        return Some(name.as_bytes()[0] - b'A' + 1);
    }
    Some(match key {
        Key::Space | Key::Num2 => 0,
        Key::OpenBracket | Key::Num3 => 0x1b,
        Key::Backslash | Key::Num4 => 0x1c,
        Key::CloseBracket | Key::Num5 => 0x1d,
        Key::Num6 => 0x1e,
        Key::Slash | Key::Minus | Key::Num7 => 0x1f,
        Key::Num8 => 0x7f,
        _ => return None,
    })
}
