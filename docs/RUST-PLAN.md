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
is the one place where `unsafe` or a C-facing crate may be needed. **Phase 0
of the original plan still applies: prove the drag in both directions before
building more interface on top.** `luna-core` does not depend on the toolkit,
so changing it later costs the interface crate only.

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

- `luna-core`: listing (MOD-01 to 04, names kept as bytes: GEN-08), the order
  of MOD-40 to 43 with ICU collation (the order given in MOD-40 is a test),
  the quick filter, sizes and dates (MOD-30 to 32), the settings file
  (SET-01, SET-03, written atomically) and the themes.
- `luna-platform`: the user's folders, opening a file with its application and
  the system's trash, on the three systems through the `dirs`, `open` and
  `trash` crates.
- `luna-ui`: a window with back/forward/up/reload, the path as buttons, the
  quick filter, the list view and the icon view (only the rows in sight are
  built), the sidebar with places, the status bar, the menu with themes,
  hidden files, folders first and language (Spanish and English), and a
  context menu with open, copy path and move to trash. Listing runs in another
  thread and stale answers are dropped (GEN-02, GEN-03).

Tests are named after the requirement they check (`mod_40_order_in_spanish`).

```sh
cargo test          # 25 tests
cargo run           # opens luna-rs in your home folder
```

On Linux the build needs the usual libraries for a winit/glow window
(Wayland or X11, libxkbcommon, OpenGL).

**Only checked so far on Linux (NixOS, Wayland).** Nothing has been compiled
or run on Windows or macOS yet; ARQ-01 asks for that in CI from phase 1.

## Next

1. **Phase 0, the gate:** drag files out of and into the window on Wayland,
   Windows and macOS. Decide after it whether egui stays.
2. CI on Linux, Windows and macOS (build and `luna-core` tests).
3. Finish phase 1: watching for changes (inotify / ReadDirectoryChangesW /
   FSEvents), counting a folder's items, MIME types, the remaining columns,
   Qt's list and escape syntax in the settings file.
4. Phase 2: copy, move, conflicts and undo, written from the 1.5.1 code with
   the corrections above, with tests for cancelling halfway and a full disk.
5. Decide what is left out (decision 4 of part K) before porting the long
   list of exact pixel sizes and Omarchy-only features.
