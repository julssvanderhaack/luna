# Luna in Rust — the plan as checked, and where the branch stands

Branch `luna-rs`. The C++/Qt version in `src/` stays the released one until
this reaches parity (PLAN-01). The full requirements are in
[`REQUISITOS-RUST.md`](REQUISITOS-RUST.md); this file records what was
checked against the code before starting, the decisions that differ from that
document, and what exists so far.

Checked on 18 December 2026 against Luna 1.5.1 (`d22489b`).

## Decisions

| Topic | REQUISITOS-RUST.md | This branch | Why |
|---|---|---|---|
| Interface | Qt Quick through CXX-Qt | **egui/eframe 0.38**, the toolkit Cid uses | The aim is to leave C++ behind. Qt keeps a C++ toolchain and a C++ runtime in every build. Cid already ships on Linux and Windows with egui. |
| Systems | Linux, then Windows | Linux, Windows **and macOS** | Asked for. Everything used so far builds on the three. |
| `unsafe` | not mentioned | `unsafe_code = "forbid"` for the whole workspace | Any exception has to be made in one crate, on purpose, where it can be reviewed. |
| Themes | Omarchy's, live | Omarchy's live theme **plus 56 built in** | Outside Omarchy there is no desktop theme to follow. See *Themes*. |
| Settings file | reuse `~/.config/luna/luna.conf` | same format, in `luna-rs/luna.conf` for now | Decision 3 of part K is still open; a development build must not be able to damage the real settings. |
| Executable | `luna` | `luna-rs` | So both versions can be installed side by side. |

The crate layout is the one proposed in B.1: `luna-core` (no interface),
`luna-platform` (what changes between systems), `luna-ui` (the only crate that
knows the toolkit) and `luna` (the executable). `luna-media` comes with phase 4.

### The risk of the interface decision

REQUISITOS-RUST.md rules out toolkits that cannot drag files to and from other
applications (UI-01). As of today:

- eframe 0.38 sits on winit 0.30, which receives dropped files on Windows,
  macOS and X11, **not on Wayland**, and cannot start a drag on any system.
- winit 0.31 has a drag-and-drop API for Windows, Wayland and macOS, but it
  has been in beta for over a year and egui has not moved to it.
- Cid already receives drops on Wayland with its own `wl_data_device` code
  (`cid/src/filedrop.rs`). The same approach gives Luna a drag source on
  Wayland; Windows (`DoDragDrop`) and macOS (`NSDraggingSource`) are covered
  by the `drag` crate or by hand.

So UI-01 is reachable, but it is code Luna has to own on each system, and it
is the one place where `unsafe` or a C-facing crate may be needed.

**Proved on Wayland (2026-12-18).** `crates/luna-dnd` does both directions
with `wl_data_device` over the window's own connection: it is the one crate
where `unsafe` is allowed (two calls, to wrap the display and the surface
the window library hands out), and it links the system's libwayland. Files
were dragged between two luna-rs windows, onto a folder of the other window,
onto a folder of the same one, and let go on the empty part of the same view
(nothing happens, DND-03). Still to do there: a picture that follows the
pointer outside the window (the drag has no icon surface), and trying it
against Nautilus, Dolphin and a browser, on niri, Hyprland, GNOME and KDE.
Windows and macOS can receive (winit) but not yet drag out.

#### Trying drag and drop

In a compositor made for the test, never in the session one works in:

```sh
export XDG_RUNTIME_DIR=$HOME/.cache/luna-rig; mkdir -p -m 700 $XDG_RUNTIME_DIR
unset WAYLAND_DISPLAY DISPLAY
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 sway -c sway.conf &
export WAYLAND_DISPLAY=wayland-1 LIBGL_ALWAYS_SOFTWARE=1
luna-rs /tmp/A & luna-rs /tmp/B &          # sway puts them side by side
cargo run -p luna-dnd --example raton -- 1280 720 \
    mover 192 90 pulsar esperar 200 mover 230 140 mover 850 400 esperar 300 soltar
grim foto.png                               # what it looks like
```

`sway.conf` needs only `output HEADLESS-1 resolution 1280x720`. `raton` is a
mouse that is not there (`zwlr_virtual_pointer`); the runtime folder must
have a short path or sway cannot make its socket.

## Where REQUISITOS-RUST.md does not match Luna 1.5.1

The document describes 1.5.0 plus unpublished work; 1.5.1 then fixed several
things without the text being updated. Follow the code in these:

**File model**
- MOD-46: the quick filter **ignores accents** (`foldName`, NFD without marks).
- MOD-22/23: watching starts **before** listing, and a change during loading
  triggers another pass.
- MOD-34: only `l`, `d` and `-` are shown as the type letter.
- MOD-47, option 2: seven calendar days at the same time, not 7 × 24 h.
- MOD-31: whether English prints a thousands separator at 1000+ was not checked.

**File operations**
- OPS-21: Replace builds the new item under a hidden temporary name
  (`.luna-copia-<hex>`) and swaps it in; the old one is removed last.
- OPS-10/11: "same folder" and "inside itself" compare device and inode.
- OPS-10: a direct rename is tried only when the destination is free, with
  `RENAME_NOREPLACE`; only `EXDEV` falls back to copying.
- OPS-03/13: what undo records is per item created, also in merges and in
  half-done moves.
- OPS-44: emptying the trash always asks.
- UND-04/05: a rename that fails goes back on its stack; batches go through
  temporary names.
- OPS-70: the `admin://` path was **not** updated: it still deletes before
  writing and compares paths as text. FALLO-01 and FALLO-02 are therefore only
  partly fixed. FALLO-22 too: text dropped on the terminal is not filtered.

**Theme and settings**
- THM-06: the text on the accent is chosen by WCAG contrast, not by lightness.
- `look/omarchyColors` is never read and is deleted on save.
- Only the state folder is watched for theme changes; with the
  `~/.config/omarchy/current` fallback there is no live reload.

**Missing from the document: `git status` runs on its own**

Entering any folder below a `.git` runs `git status` (GIT-02, MOD-56,
PAN-76), with the repository's own configuration in force. A repository can
name a program in `core.fsmonitor` and git will run it, so browsing into an
unpacked archive or a USB stick executes code. Git's ownership check does not
help when the files belong to the same user. 1.5.1 has no protection, and the
requirement would carry the problem into the rewrite. **The Rust version must
pass `-c core.fsmonitor=false` (and `-c core.hooksPath=/dev/null` for menu
actions that run hooks is worth considering) and should ask before running git
in a folder it has not been told to trust**, as Cid does since 0.6.

## Themes

`luna-core::theme` holds the colour roles of `src/theme.h` and builds a theme
from four sources:

- **Sistema**: Omarchy's live theme (`colors.toml`), read as `theme.cpp` reads
  it. It is the default where it exists.
- **Temas libres** (32): Tokyo Night (Night, Storm, Moon, Light), Catppuccin
  (Mocha, Macchiato, Frappé, Latte), Nord (dark and light), Gruvbox (dark and
  light), Dracula, Solarized (dark and light), Rosé Pine (main, Moon, Dawn),
  One Dark, One Light, Monokai, Ayu (dark, Mirage, light), Everforest,
  Kanagawa (Wave and Dragon), Flexoki Light, Cobalt2, Osaka Jade, Ristretto,
  Matte Black.
- **Temas de Julio** (3): Indra Claro, Indra Oscuro and CWP.
- **Temas de Omarchy** (21 built in): the Omarchy palettes Cid ships (Amber
  Console, Hackerman, Lumon, Vantablack…), plus any theme folder installed in
  `~/.config/omarchy/themes` or `/usr/share/omarchy/themes`.

Where the colours come from: the palettes shared with Cid are copied from
`cid/src/theme.rs`; 19 others are generated from the base16 schemes of
tinted-theming (MIT) by `tools/gen_base16_themes.py`, so they can be
regenerated and extended without typing colours by hand.

A test checks every built-in theme for readable text (WCAG contrast). Two
derived colours are adjusted when a palette leaves them too faint: the dim
text, and the text on the accent.

## What exists

- `luna-core`: listing (MOD-01 to 04, names kept as bytes: GEN-08) with
  permissions and owner, counting a folder's items, the order of MOD-40 to 43
  with ICU collation (the order given in MOD-40 is a test), the quick filter,
  sizes, dates and permissions as text (MOD-30 to 34), the kind of a file
  **by its extension only** (`kind.rs`, a stand-in for the MIME database of
  MOD-17), the settings file (SET-01, SET-03, written atomically) and the
  themes.
- `luna-platform`: the user's folders, bookmarks (`gtk-3.0/bookmarks`, read
  only), mounted volumes with their use and label, free space, the trash
  folder, the desktop's icon theme (ICO-02), user names, opening a file with
  its application and the system's trash.
- `luna-ui`: the window of Luna 1.5.1, rebuilt by putting screenshots of both
  side by side:
  - header (WIN-20 to 28): the logo button with the window menu, back,
    forward, up, the path bar and search;
  - path bar (PATH-01 to 10): the path as buttons that hide from the start
    with «…», or a text field (Ctrl+L, the pencil button, a click on the gap);
  - sidebar on the right (SID-01 to 20): Lugares, Marcadores, Dispositivos
    with their bar of use, Red;
  - icon view (PAN-33, 34), list and detailed list (PAN-39 to 41, 45) with
    columns that go as the view narrows (PAN-40) and the middle of a long
    text cut out;
  - status bar (STA-01 to 03): sidebar, split view, view mode and terminal
    buttons, and the message at the right;
  - icons from the desktop's icon theme (PNG and SVG, decoded in Rust with
    `image` and `resvg`), with the Yaru set of `data/icons` as the last
    resort; buttons and menus use the line drawings of `src/lineicons.cpp`,
    ported to `lineicons.rs` (ICO-14, with Folio's licence);
  - the system's interface font, bold and monospace, found with `fontdb`
    (THM-17 in part: gsettings' `font-name` is not read yet).
  Listing runs in another thread and stale answers are dropped (GEN-02,
  GEN-03).
  - selection of several items with the mouse and the keyboard (PAN-15,
    KEY-46), kept by path so that it survives sorting and a folder that
    changes; renaming in place (MOD-51), new folder and new empty file
    (OPS-33); the menu of an item and of the folder, the part there is;
  - the folder is watched and listed again 180 ms after a change (MOD-22 to
    27), through the `notify` crate. A write to an existing file is not
    taken for a change, as in Luna (MOD-24), and a folder slow to list
    waits four times what its last listing took.
- `luna-core::jobs`: copying, moving and deleting for good (OPS-01 to 30),
  with the corrections listed above already in: Replace through a temporary
  name, «the same folder» and «inside itself» decided by device and inode,
  no replacing a folder that holds the source, a direct rename only onto a
  free name (`renameat2` on Linux). Each of the three ways Luna 1.5.1 could
  lose data is a test. The window gives each job a thread, shows a row with
  its bar and a button to stop it, asks about conflicts and tells what went
  wrong (OPS-07, 08, 23); Ctrl+C, Ctrl+X, Ctrl+V and Shift+Supr use it.
- `luna-core::undo` and the window: undo and redo (UND-01 to 10) of rename,
  move, copy, trash and create, as exact pairs. A merge is not recorded
  (flaw 4 of part D). In the tests a folder stands in for the trash.
- `luna-platform::clipboard`: files on the system's clipboard, through
  `arboard`. eframe is told not to turn Ctrl+C, X and V into its own text
  events (`clipboard_shortcuts: false`): with them, Ctrl+V was lost whenever
  the clipboard held no text, and on Windows Shift+Supr came as «cut».
  `App::keys` hands them to a text field when one has the focus.
- Tests of the window itself (`crates/luna-ui/src/app_tests.rs`), with
  `egui_kittest`: each makes a folder, draws the window in memory and uses it
  with clicks and keys. Items and menu entries carry accessible names for
  that, which is also what a screen reader reads.

**In the window but not working yet** (greyed, or they answer «Esto todavía
no está en la versión en Rust»): tabs, renaming several at once, Recientes,
Destacados, connecting to a server, the split view, the terminal, the
compact, tree and columns views, «Barra superior…», the shortcuts window and
the settings window (theme, language, folders first and the sidebar's side
hang from «Ajustes» in the menu meanwhile).

**Known differences from Luna 1.5.1 in what is drawn:**

- The buttons of the header and the status bar show the line drawings, not
  the Nerd Font glyphs of `look/iconStyle` = 0: Luna needs that font
  installed, and the Rust version must not (Windows, macOS).
- Long names in the icon view are cut at the end of the third line, not in
  its middle (PAN-33).
- The sidebar is 160 px wide until dragged, not as wide as its longest line
  (SID-16).
- Columns cannot be moved or resized, and only name, size and date sort.
- The Type column comes from the extension, so a file with no extension is
  «desconocido» whatever it holds.

Tests are named after the requirement they check (`mod_40_order_in_spanish`).

```sh
cargo test          # 678 tests (two more, which use the real trash and clipboard, only with `-- --ignored`)
cargo run           # opens luna-rs in your home folder
```

With Nix (Linux), from the flake at the root of this branch:

```sh
nix run 'git+ssh://git@marshtomp.panda-arctic.ts.net:2222/jenny/luna.git?ref=luna-rs'
nix run github:OWNER/luna/luna-rs      # once the branch is on GitHub
nix develop                            # cargo, rustfmt, clippy and the window libraries
```

Keep `target/` out of a folder that a `path:` flake copies (set
`CARGO_TARGET_DIR`): every `nix build path:…` copies the whole folder, build
products included, into the store.

On Linux the build needs the usual libraries for a winit/glow window
(Wayland or X11, libxkbcommon, OpenGL).

**Only checked so far on Linux (NixOS, Wayland, niri), in Spanish, with the
Tokyo Night fallback palette and the Breeze icon theme.** Nothing has been
compiled or run on Windows or macOS yet; ARQ-01 asks for that in CI from
phase 1. The window menu, the text field of the path bar and the filter bar
were not tried by hand after this rewrite of the window.

In development builds only (HOOK-14), `LUNA_SHOT_SELECT=<n>` starts with the
first n items selected, `LUNA_SHOT_RENAME` with a name being edited and
`LUNA_SHOT_PASTE=<file>` pasting that file, for the pictures.

## Next

[TODO.md](TODO.md) lists everything Luna 1.5.1 does and the Rust version does
not yet, in the order it is being built, one item at a time. The gate of
phase 0 — dragging files out of and into the window on Wayland, Windows and
macOS, to decide whether egui stays — is the item marked there as the open
risk; and decision 4 of part K (what is left out) is still to be taken with
Julio before the long list of Omarchy-only features.
