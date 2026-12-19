//! Window tests of the integrated terminal (ui_term.rs). The shell is
//! `/bin/sh` with a home folder of the test's and nothing of the user's
//! read at start (see `term_show`); what is drawn is read back from the
//! emulation's grid.

use super::super::window_tests::{window, Window};
use super::*;
use egui::accesskit::Toggled;
use egui::Modifiers;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::CTRL;

fn ctrl_shift() -> Modifiers {
    Modifiers {
        ctrl: true,
        shift: true,
        ..Modifiers::NONE
    }
}

/// The rows of the screen as text, trailing spaces gone.
fn screen(app: &App) -> Vec<String> {
    let Some(s) = app.ui_term.session.as_ref() else { return Vec::new() };
    let grid = s.term.grid();
    (0..s.size.rows)
        .map(|row| {
            let line = &grid[Line(row as i32)];
            let text: String = (0..s.size.cols).map(|col| line[at::Column(col)].c).collect();
            text.replace('\0', " ").trim_end().to_string()
        })
        .collect()
}

impl Window {
    /// Until a row of the screen satisfies `test`.
    fn until_screen(&mut self, what: &str, test: impl Fn(&str) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            self.h.step();
            if screen(self.app()).iter().any(|row| test(row)) {
                break;
            }
            assert!(Instant::now() < end, "waiting for {what:?} on the screen: {:#?}", screen(self.app()));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn until_prompt(&mut self) {
        self.until("the shell waits for orders", |a| a.ui_term.session.as_ref().is_some_and(|s| s.pty.at_prompt()));
    }

    fn until_busy(&mut self) {
        self.until("a program takes the terminal", |a| {
            a.ui_term.session.as_ref().is_some_and(|s| !s.pty.at_prompt())
        });
    }

    /// F4 and a shell at its prompt.
    fn open_terminal(&mut self) {
        self.key(NONE, Key::F4);
        assert!(self.app().ui_term.visible);
        self.until_prompt();
        self.until_screen("the prompt", |row| row.starts_with('$'));
    }

    /// Types a line and presses Intro.
    fn run(&mut self, line: &str) {
        self.type_text(line);
        self.key(NONE, Key::Enter);
    }

    fn term_button(&self) -> Option<Toggled> {
        self.h.get_by_label("Terminal (F4)").accesskit_node().toggled()
    }

    /// A point inside a cell of the terminal.
    fn cell_pos(&self, row: usize, col: usize) -> Pos2 {
        let s = &self.app().ui_term;
        s.area.min + vec2(PAD_X + (col as f32 + 0.25) * s.cell.x, PAD_Y + (row as f32 + 0.5) * s.cell.y)
    }

    /// Feeds bytes to the emulation as if the shell had written them.
    fn feed(&mut self, bytes: &[u8]) {
        let s = self.app_mut().ui_term.session.as_mut().unwrap();
        s.parser.advance(&mut s.term, bytes);
        self.h.step();
    }
}

#[test]
fn ter_01_f4_shows_and_hides_and_the_button_is_checked() {
    let mut w = window("term-f4", 2, &["a.txt"]);
    assert!(!w.app().ui_term.visible);
    assert_eq!(w.term_button(), Some(Toggled::False));
    w.open_terminal();
    assert_eq!(w.term_button(), Some(Toggled::True));
    assert!(w.h.ctx.memory(|m| m.has_focus(term_id())), "TER-02: it takes the focus");
    w.run("x=17");
    w.until_prompt();
    // Hidden, the shell lives on; the focus goes back to the files.
    w.key(NONE, Key::F4);
    assert!(!w.app().ui_term.visible);
    assert!(w.app().ui_term.session.is_some());
    assert!(!w.h.ctx.memory(|m| m.has_focus(term_id())));
    assert_eq!(w.term_button(), Some(Toggled::False));
    // The button shows it again, with the same shell.
    w.button("Terminal (F4)");
    assert!(w.app().ui_term.visible);
    assert_eq!(w.term_button(), Some(Toggled::True));
    w.run("echo x$x");
    w.until_screen("the same shell", |row| row == "x17");
    // TER-14: F4 reaches the window from the terminal too.
    assert!(w.h.ctx.memory(|m| m.has_focus(term_id())));
    w.key(NONE, Key::F4);
    assert!(!w.app().ui_term.visible);
}

#[test]
fn ter_02_height_is_kept_and_limited() {
    let mut w = window("term-height", 2, &["a.txt"]);
    w.app_mut().settings.set("terminal/height", 10);
    w.open_terminal();
    assert_eq!(w.app().ui_term.area.height(), LOWEST);
    w.key(NONE, Key::F4);
    w.app_mut().settings.set("terminal/height", 5000);
    w.key(NONE, Key::F4);
    let tall = w.app().ui_term.area.height();
    assert!((LOWEST..600.0 - ROOM_ABOVE).contains(&tall), "{tall}");
    w.key(NONE, Key::F4);
    w.app_mut().settings.set("terminal/height", 200);
    w.key(NONE, Key::F4);
    assert_eq!(w.app().ui_term.area.height(), 200.0);
    // Dragging the divider 50 px up makes it 250 high, and keeps that.
    let area = w.app().ui_term.area;
    let from = pos2(area.center().x, area.top() - DIVIDER / 2.0);
    w.h.hover_at(from);
    w.h.step();
    w.h.drag_at(from);
    w.h.step();
    for y in [10.0, 30.0, 50.0] {
        w.h.hover_at(from - vec2(0.0, y));
        w.h.step();
    }
    w.h.drop_at(from - vec2(0.0, 50.0));
    w.h.step();
    w.h.step();
    assert_eq!(w.app().ui_term.area.height(), 250.0);
    assert_eq!(luna_core::setkeys::int(&w.app().settings, "terminal/height"), 250);
    let file = std::fs::read_to_string(w.dir.parent().unwrap().join("luna.conf")).unwrap();
    assert!(file.contains("height=250"), "{file}");
}

#[test]
fn ter_20_to_22_colours_and_cursor_movement_land_in_their_cells() {
    let mut w = window("term-cells", 2, &["a.txt"]);
    w.open_terminal();
    // Through the shell: the cursor moved to row 3, column 5.
    // (the screen is cleared by the same printf: `clear` is not everywhere.)
    w.run("printf '\\033[2J\\033[3;5Hhola\\033[31mR\\033[0m\\033[38;2;1;2;3mT\\033[0m\\n'; sleep 1");
    w.until_screen("hola at row 3, column 5", |row| row == "    holaRT");
    let app = w.app();
    let s = app.ui_term.session.as_ref().unwrap();
    let row = screen(app).iter().position(|r| r == "    holaRT").unwrap();
    assert_eq!(row, 2);
    let line = &s.term.grid()[Line(2)];
    let palette = palette(&app.theme);
    let colors = s.term.colors();
    assert_eq!(resolve(line[at::Column(8)].fg, &app.theme, &palette, colors, true), c(app.theme.red));
    assert_eq!(resolve(line[at::Column(9)].fg, &app.theme, &palette, colors, true), Color32::from_rgb(1, 2, 3));
    assert_eq!(resolve(line[at::Column(4)].fg, &app.theme, &palette, colors, true), c(app.theme.fg));
    // Wide characters, attributes and characters the font may lack are
    // drawn without the toolkit panicking.
    w.feed("\x1b[1;3;4;9;7m漢字 → ─│█▒\x1b[0m\r\n".as_bytes());
    w.until_screen("the wide characters", |row| row.contains('漢'));
}

#[test]
fn ter_14_16_typed_keys_reach_the_shell() {
    let mut w = window("term-keys", 2, &["a.txt"]);
    w.open_terminal();
    w.run("echo $((6*7))");
    w.until_screen("42", |row| row == "42");
    // A program reads the keys: arrows and Supr go as xterm sends them.
    w.run("cat -v");
    w.until_busy();
    w.key(NONE, Key::ArrowUp);
    w.key(Modifiers::SHIFT, Key::ArrowLeft);
    w.key(NONE, Key::Delete);
    w.key(NONE, Key::Enter);
    w.until_screen("the arrows", |row| row == "^[[A^[[1;2D^[[3~");
    // Keys the window has for itself are the shell's here: Ctrl+A…
    w.key(CTRL, Key::A);
    w.key(NONE, Key::Enter);
    w.until_screen("Ctrl+A", |row| row == "^A");
    // … and Ctrl+C stops the program.
    w.key(CTRL, Key::C);
    w.until_prompt();
    assert!(w.app().ui_term.visible);
    assert!(w.app().selection.is_empty(), "Ctrl+A went to the shell, not the files");
}

#[test]
fn ter_03_the_shell_ending_closes_the_panel() {
    let mut w = window("term-exit", 2, &["a.txt"]);
    w.open_terminal();
    w.run("x=17");
    w.run("exit");
    w.until("the panel closes", |a| a.ui_term.session.is_none() && !a.ui_term.visible);
    assert_eq!(w.term_button(), Some(Toggled::False));
    assert!(!w.h.ctx.memory(|m| m.has_focus(term_id())));
    // The next F4 starts a new shell.
    w.open_terminal();
    w.run("echo x$x");
    w.until_screen("a new shell", |row| row == "x");
}

#[cfg(target_os = "linux")]
#[test]
fn ter_09_the_shell_follows_the_folder_only_while_idle() {
    let mut w = window("term-follow", 2, &["a.txt", "uno/", "dos/", "it's $x/"]);
    w.open_terminal();
    let cwd = |a: &App| a.ui_term.session.as_ref().and_then(|s| s.pty.cwd());
    assert_eq!(cwd(w.app()).as_deref(), Some(w.dir.as_path()));
    let ctx = w.h.ctx.clone();
    let uno = w.dir.join("uno");
    w.app_mut().go(&ctx, uno.clone());
    w.settle();
    w.until("the shell in uno", |a| cwd(a).as_deref() == Some(uno.as_path()));
    // A name the shell would take apart, quoted.
    let odd = w.dir.join("it's $x");
    w.app_mut().go(&ctx, odd.clone());
    w.settle();
    w.until("the shell in «it's $x»", |a| cwd(a).as_deref() == Some(odd.as_path()));
    // While a program runs it is left alone; once it ends, the shell goes.
    w.until_prompt();
    w.run("sleep 1");
    w.until_busy();
    let dos = w.dir.join("dos");
    w.app_mut().go(&ctx, dos.clone());
    w.settle();
    assert_eq!(cwd(w.app()).as_deref(), Some(odd.as_path()));
    w.until("the shell in dos after sleep", |a| cwd(a).as_deref() == Some(dos.as_path()));
}

#[test]
fn ter_20_resizing_tells_the_shell() {
    let mut w = window("term-resize", 2, &["a.txt"]);
    w.open_terminal();
    let before = w.app().ui_term.session.as_ref().unwrap().size;
    w.run("stty size");
    w.until_screen("the first size", |row| row == format!("{} {}", before.rows, before.cols));
    w.h.set_size(vec2(1200.0, 800.0));
    w.h.step();
    w.h.step();
    let after = w.app().ui_term.session.as_ref().unwrap().size;
    assert!(after.cols > before.cols, "{before:?} → {after:?}");
    w.run("stty size");
    w.until_screen("the new size", |row| row == format!("{} {}", after.rows, after.cols));
}

#[test]
fn ter_11_a_click_on_an_item_writes_its_name() {
    let mut w = window("term-click", 2, &["con espacio.txt", "b.txt"]);
    w.open_terminal();
    w.click("con espacio.txt", NONE);
    w.until_screen("the quoted name", |row| row == "$ 'con espacio.txt'");
    assert_eq!(w.selected(), "con espacio.txt");
    // Not with `terminal/clickInserts` off.
    w.app_mut().settings.set("terminal/clickInserts", false);
    w.click("b.txt", NONE);
    std::thread::sleep(Duration::from_millis(400));
    w.h.step();
    w.h.step();
    assert!(!screen(w.app()).iter().any(|r| r.contains("b.txt")));
}

#[test]
fn ter_12_dropped_files_are_written_as_quoted_paths() {
    let mut w = window("term-drop", 2, &["a.txt", "con espacio.txt"]);
    w.open_terminal();
    let area = w.app().ui_term.area;
    w.h.hover_at(area.center());
    w.h.step();
    let paths = vec![w.dir.join("a.txt"), w.dir.join("con espacio.txt")];
    w.app_mut().landed = Some((paths, false, true));
    w.h.step();
    let expect = format!("$ {}/a.txt '{}/con espacio.txt'", w.dir.display(), w.dir.display());
    w.until("the dropped paths", |a| screen(a).concat().contains(&expect));
    assert!(w.app().jobs.is_empty(), "nothing is copied or moved");
}

#[test]
fn fallo_22_control_characters_never_reach_the_pty() {
    // What a paste may carry.
    assert_eq!(clean_paste("a\x1b[201~b\x03c\r\nd\ne\u{9b}f\tg"), "a[201~bc\rd\ref\tg");
    let mut w = window("term-fallo22", 2, &["a.txt"]);
    w.open_terminal();
    w.run("cat -v");
    w.until_busy();
    // A paste with ESC[201~, Ctrl+C and line ends: the line ends stay.
    w.app_mut().ui_term.test_clip = Some("uno\x1b[201~dos\x03tres\rcuatro\n".into());
    w.key(ctrl_shift(), Key::V);
    w.until_screen("the first pasted line", |row| row == "uno[201~dostres");
    w.until_screen("the second pasted line", |row| row == "cuatro");
    // A dropped file whose name holds them, while a program runs.
    let area = w.app().ui_term.area;
    w.h.hover_at(area.center());
    w.h.step();
    w.app_mut().landed = Some((vec![PathBuf::from("/x\x1b[201~y\x03z\rw")], false, false));
    w.h.step();
    w.key(NONE, Key::Enter);
    w.until_screen("the dropped name", |row| row == "'/x[201~yzw'");
    assert!(w.app().ui_term.session.as_ref().is_some_and(|s| !s.pty.at_prompt()), "Ctrl+C never got to cat");
    assert!(!screen(w.app()).iter().any(|r| r.contains("^[") || r.contains("^C")));
    w.key(CTRL, Key::C);
    w.until_prompt();
}

#[test]
fn ter_15_18_selecting_copying_and_scrolling_back() {
    let mut w = window("term-select", 2, &["a.txt"]);
    w.open_terminal();
    w.feed(b"\x1b[2J\x1b[Hhola mundo   \r\nadios");
    // Dragging selects by rows of text; Ctrl+Shift+C copies it with no
    // trailing spaces.
    let (from, to) = (w.cell_pos(0, 5), w.cell_pos(1, 3));
    w.h.hover_at(from);
    w.h.step();
    w.h.drag_at(from);
    w.h.step();
    for part in [0.3, 0.7, 1.0] {
        w.h.hover_at(from + (to - from) * part);
        w.h.step();
    }
    w.h.drop_at(to);
    w.h.step();
    w.key(ctrl_shift(), Key::C);
    assert_eq!(w.app().ui_term.copied.as_deref(), Some("mundo\nadi"));
    // Shift+RePág goes back a page; any key comes back to the bottom.
    w.feed("x\r\n".repeat(100).as_bytes());
    let offset = |w: &Window| w.app().ui_term.session.as_ref().unwrap().term.grid().display_offset();
    w.key(Modifiers::SHIFT, Key::PageUp);
    let rows = w.app().ui_term.session.as_ref().unwrap().size.rows;
    assert_eq!(offset(&w), rows - 1);
    // New text does not move the view while scrolled back (TER-20).
    w.feed(b"y\r\n");
    assert_eq!(offset(&w), rows);
    w.type_text("z");
    assert_eq!(offset(&w), 0);
}

#[test]
fn ter_16_what_keys_send() {
    let k = |key, m| key_bytes(key, m, false).map(|b| String::from_utf8(b).unwrap());
    let shift = Modifiers::SHIFT;
    let alt = Modifiers::ALT;
    assert_eq!(k(Key::ArrowUp, NONE).as_deref(), Some("\x1b[A"));
    assert_eq!(key_bytes(Key::ArrowUp, NONE, true).unwrap(), b"\x1bOA");
    assert_eq!(k(Key::ArrowLeft, CTRL).as_deref(), Some("\x1b[1;5D"));
    assert_eq!(k(Key::Home, shift).as_deref(), Some("\x1b[1;2H"));
    assert_eq!(k(Key::Delete, NONE).as_deref(), Some("\x1b[3~"));
    assert_eq!(k(Key::PageDown, alt).as_deref(), Some("\x1b[6;3~"));
    assert_eq!(k(Key::F1, NONE).as_deref(), Some("\x1bOP"));
    assert_eq!(k(Key::F5, NONE).as_deref(), Some("\x1b[15~"));
    assert_eq!(k(Key::F12, CTRL).as_deref(), Some("\x1b[24;5~"));
    assert_eq!(k(Key::F13, NONE).as_deref(), Some("\x1b[1;2P"));
    assert_eq!(k(Key::F35, NONE).as_deref(), Some("\x1b[23;5~"));
    assert_eq!(k(Key::Enter, NONE).as_deref(), Some("\r"));
    assert_eq!(k(Key::Enter, alt).as_deref(), Some("\x1b\r"));
    assert_eq!(k(Key::Tab, NONE).as_deref(), Some("\t"));
    assert_eq!(k(Key::Tab, shift).as_deref(), Some("\x1b[Z"));
    assert_eq!(k(Key::Backspace, NONE).as_deref(), Some("\x7f"));
    assert_eq!(k(Key::Backspace, CTRL).as_deref(), Some("\x08"));
    assert_eq!(k(Key::Escape, NONE).as_deref(), Some("\x1b"));
    assert_eq!(k(Key::C, CTRL).as_deref(), Some("\x03"));
    assert_eq!(k(Key::H, CTRL).as_deref(), Some("\x08"));
    assert_eq!(k(Key::X, CTRL | alt).as_deref(), Some("\x1b\x18"));
    assert_eq!(k(Key::Space, CTRL).as_deref(), Some("\0"));
    assert_eq!(k(Key::A, NONE), None, "letters come as text");
}
