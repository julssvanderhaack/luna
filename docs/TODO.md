# luna-rs: the road to Luna 1.5.1

Everything Luna 1.5.1 does (README, «Qué hace») against what the Rust version
does, in the order it will be built. Each line names the part of
[REQUISITOS-RUST.md](REQUISITOS-RUST.md) it comes from. One item at a time:
it is ticked only when it works, has its tests where logic is involved, and
was tried in the window.

`[x]` done · `[~]` partly, what is missing is said · `[ ]` not started

**Rule for every item:** nothing that needs Linux only goes into `luna-core`
or `luna-ui`; what the system does differently goes behind `luna-platform`,
and where Windows or macOS cannot do it the entry is hidden there, not broken.


> **Logic that is written and tested but not in the window yet** (2026-12-18).
> An item below is ticked only once it works in the window; these modules are
> what the remaining items build on:
>
> - `luna-core`: `mime` (shared-mime-info), `search`, `dupes`, `batch`, `jump`,
>   `marks` (tags, starred), `virt`, `recent`, `group`, `archive`, `gpg`, `git`,
>   `gitmenu`, `images`, `compare`, `actions`, `proc`.
> - `luna-platform`: `apps` (desktop entries, «Abrir con», defaults), `run`,
>   `trashbin` (the trash as a place), `devices` (mount, eject), `private`.
> - `luna-media` (new crate): thumbnails and their cache, EXIF, audio and video
>   facts, the clip, PDF, office documents, fonts, the data of the preview.
>
> Known loose ends: `luna-media::archive`/`run` repeat part of
> `luna-core::archive`/`proc` and should become one; 7z, rar, unrar,
> ffmpegthumbnailer and soffice were never run for real; nothing of this was
> compiled for Windows or macOS.

## 0. Already there

- [x] Listing in another thread, stale answers dropped (MOD-01 to 04, GEN-02, GEN-03)
- [x] Order with ICU collation, folders first (MOD-40 to 43)
- [x] Sizes, dates, permissions and owner as text (MOD-30 to 34)
- [x] Settings file compatible with Qt's (SET-01, SET-03)
- [x] 56 themes and the system's (THM-01 to 16 in part: read at start only)
- [x] Window: header, path bar, sidebar, status bar (WIN-20 to 28, PATH-01 to 10, SID-01 to 20, STA-01 to 03)
- [x] Icons, list and detailed list views (PAN-33, 34, 39 to 41, 45)
- [x] Icons from the desktop's theme, Yaru as fallback (ICO-02 to 07)
- [x] Open with the default application, move to trash, copy the path

## 1. What a file manager cannot be without

- [x] Extended selection: click, Ctrl+click, Shift+click, Ctrl+A, Ctrl+Shift+I, arrows, Home, End and page keys, with Shift to stretch; the same in every view; the status bar counts it (PAN-15, 16, 95, KEY-46, STA-03)
- [x] Rubber band on the empty part of a view, with Ctrl or Shift adding to what was selected; the view scrolls under it near its edges (PAN-15, 16)
- [x] Watching the folder: changes show by themselves 180 ms later, keeping selection and scroll (MOD-22 to 27)
- [x] Ctrl+arrows move the current item without selecting, Ctrl+Space takes it (KEY-46)
- [x] New folder (Ctrl+Shift+N) and new empty file, selected and with the name being edited (OPS-33, PAN-81)
- [x] Rename in place with F2 or the menu (MOD-51, 52)
- [x] Copy, cut and paste inside Luna, from the keyboard and the menus; what was pasted ends up selected; a cut is forgotten only for what did move (OPS-10, OPS-84)
- [~] Copying and moving in another thread with progress, cancel, the list of jobs and the «Hubo problemas» notice (OPS-01 to 18). Linking is a job of its own («Enlazando…»; in root's folders it says ADM-23's text), and a restore («Restaurando…») or an emptying («Vaciando la papelera») has its row with progress and ✕; a restore stops between items, an emptying between files; cancelled, they say nothing (OPS-01, 04, 07, 08). Missing: renaming without replacing is one step only on Linux (elsewhere it looks first, then renames); deleting walks the tree by path, so a folder swapped for a link by another program while it is being deleted would be followed
- [~] Paste into a folder («Pegar dentro»). «Mover a ▸» and «Copiar a ▸» (OPS-60, 61)
- [x] Conflicts: replace, skip, keep both, cancel, «the same for the rest»; folders merge without asking (OPS-20 to 25). Replace builds the new one under a temporary name first, so a failed copy leaves the old one (flaws 1 to 3 of part D are tests)
- [x] Delete for good (Shift+Supr) with confirmation, «No» by default (OPS-30, 31)
- [x] Undo and redo of rename, move, copy, trash and new, from Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y and the menus (UND-01 to 10). Undoing never deletes for good: copies and new items go to the trash. What a move or a copy put into a folder that was already there is not undone (it would take what the folder had before). On macOS a trip to the trash cannot be undone: the system gives programs no way to restore
- [x] Undo follows tags and starred items (UND-08)
- [~] Clipboard shared with other programs: files copied in Luna can be pasted elsewhere and the other way round (`text/uri-list` through `arboard`; `CF_HDROP` on Windows and file URLs on macOS by the same crate, not tried). On Wayland with data-control (niri, Hyprland, wlroots, KDE) a cut crosses as a cut both ways (OPS-50, 51: GNOME's and KDE's formats, plain text), and a pasted cut empties the clipboard once all of it moved (OPS-52); seen in a sway window with wl-paste and wl-copy. Missing: on X11, Windows and macOS a cut still goes out as a copy; a link goes out as the file it points to; not tried by hand against Nautilus or Dolphin
- [x] Ctrl+Shift+C copies the path (OPS-84)
- [~] Drag and drop inside the window (DND-01 to 06, 09): the selection onto a folder of the view or of the sidebar moves it, copies it with Ctrl or to another disk, links it with Ctrl+Shift, and sends it to the trash on the trash; Esc leaves it. Missing: the sidebar's drop was not tried (the tests drag inside the view)
- [~] Drag and drop with other programs — **the open risk of egui, see RUST-PLAN.md**. Done: files another program lets go over the window are taken, where the toolkit tells of them (X11, Windows and macOS, by winit; a test feeds them in, no real drop was tried). On Wayland both directions are done by `crates/luna-dnd` (`wl_data_device`; the one crate with `unsafe`) and were tried between two luna-rs windows in a headless sway. Missing: dragging **out** on Windows and macOS; a picture under the pointer outside the window; trying against Nautilus, Dolphin and browsers on niri, Hyprland, GNOME and KDE
- [~] Menu of an item and menu of the folder (MNU-01 to 41): open with, terminal here, «Mover a ▸» and «Copiar a ▸» with recent places and a folder chooser, tags, starred, properties are there. Shift+F10 and the menu key open the selection's menu by its item, or the folder's with nothing selected; Esc closes any menu (it used to be taken by the shortcuts first), seen in a real window. The rows are in the order of MNU-01 to 29, with its lines (a test keeps it; a folder's menu seen in a real window)
- [~] All the shortcuts of the table (KEY-01 to 67), checked one by one against the code on 2026-12-19; the mouse's back and forward buttons and Ctrl+wheel added then. The two-finger swipe (KEY-65, SCR-10) is in, tested through the window's input hook, not with a real touchpad
- [~] Links: «Crear enlace» in the menu and Ctrl+Shift when dragging, with undo (OPS-32, UND). («Abrir la carpeta del destino» was on this list by mistake: Luna 1.5.1 has no such entry.) Missing: on Windows making links asks for a privilege or developer mode (not tried)

## 2. The rest of the window

- [x] Tabs: Ctrl+T, Ctrl+W, Ctrl+Tab and Ctrl+PageUp/Down, the row with two or more, the cross on the current one, the middle button on a tab or on a folder, «Abrir en pestaña nueva», Ctrl+Enter, several folders opened at once; tabs that are not showing keep following their folders (WIN-40 to 44, KEY-04 to 07, 41, 61)
- [x] Split view: F3 and its button, F6, a click makes a panel the active one, cards with a title, «Abrir en el otro panel», dragging from one panel to the other (WIN-50 to 56, KEY-28, 29). Missing: right click on a panel's title
- [x] Compact view (PAN-38)
- [~] Tree view: folders open in their place with the arrow, a double click or →, and close with ←; what is inside can be selected and worked with (PAN-18, 42, MOD-21, KEY-47). The folders open in the tree (and in the columns) are watched too: a change in one lists the panel again
- [~] Columns view: a column for each folder chosen, with the arrows going through them (PAN-18, 43). Each column is made wider or narrower by dragging its right edge (120 to 800 px; not kept from one run to the next, like the list's), seen with a real mouse. The rubber band stays in the column it began in (PAN-15); End with nothing chosen goes to the last row
- [x] Sorting by type, permissions and owner (PAN-41); columns made wider or narrower by their left edge and moved by dragging their title, not kept (PAN-39), tried with the mouse in a real window. The name stays first
- [~] Typing to jump to a name (or to filter, as `behavior/typeToSearch` says); scroll kept per folder when going back and forward (PAN-61, «Desplazamiento»). The compact view keeps its sideways scroll too, and in the columns view each folder's column has its own. The columns view puts its first column's scroll back too when going back in the history
- [x] MIME type from the system's database, not the extension (MOD-16 to 20): the Type column, the icons, sorting and grouping use it where the system has one. Files with no extension are told by their content in a second pass of the listing, 3 s at most (MOD-08, 09, 17); seen in a real window
- [~] Open with: files open with the default application of their type, those of one application together; the «Abrir con» submenu, «Otra aplicación…» with «usar siempre» (APP). Missing: never tried against the real applications of a desktop, only a made-up list in the tests; nothing on Windows and macOS beyond the system's own opening
- [~] Programs and scripts: the question (run, run in a terminal, open, cancel) and `behavior/executableText`; «Abrir terminal aquí», Shift+F4 (PAN-23, APP-12, 13). Missing: tried only in the tests
- [~] Properties (Alt+Intro): general with the size counted apart, permissions (bits, octal, group, «aplicar a todo lo que contiene»), metadata, open with (PRO). The header has the thumbnail at 96 px once it is made (PRO-05, seen in a real window), and items of the trash say where they came from (PRO-07). Missing: the permissions and open-with tabs tried only in the tests
- [x] Settings window (Ctrl+,) with its seven pages and every key of the table, applied at once and saved half a second later with all keys (SET-02 to 21, `setkeys.rs`). `look/iconStyle`, `look/uiFont` and `behavior/smoothScroll` (SCR-02) and `look/moduleGap` (cards, WIN-05, THM-29, 30) are obeyed now. «Tema de iconos GTK» lists the installed themes as Luna does («Seguir al sistema (%1)», «… (incluido en Luna)»). There is no «Reiniciar ahora»: the language changes at once, the applications' names included (DECISIONS)
- [x] Shortcuts window (WIN-95). The header follows `toolbar/layout`, with its three styles (WIN-24) and icon sizes (WIN-23), and its editor in Settings (SET-14, 15). The menu of the header (MNU-70, WIN-31): a right click on a button, a group or the logo, not the path, and «Barra superior…» of Luna's menu at the pointer, as Luna; seen in a real window. In the editor rows are dragged to their place too, with a line where they would go, and Luna's whole note (SET-14, 15; dragged in a real window)
- [~] The desktop's theme followed live (THM-12 to 15): Omarchy's folder is watched, 600 ms of quiet, only when the theme itself is another; seen in a real window with a scratch home. The desktop's font family and size (gsettings, Omarchy) are taken, see the «Files» look line. Missing: Windows' and macOS' own colours
- [~] Sidebar: add (Ctrl+D, the menu, dropping a folder), rename, remove and reorder bookmarks; the menu of each row (SID-21 to 33). Missing: reordering and dropping were tried only through the tests, not with a real mouse. Its width (WIN-60, 61): the one its widest line asks for, from 120 to 300 px, again when the text or the icons change, until the divider is dragged; not saved (as Luna)
- [~] Devices: partitions that are not mounted are listed, mounted with a click, unmounted and ejected (SID-08, 09, 22, 24), Linux only. Missing: never tried against a real disk (the tests only check the command asked for)
- [x] Session: the tabs and the split are saved on closing and come back when started with no folders; several folders on the command line open as tabs (WIN-81 to 83). The command line (CLI-01 to 04): a file opens its folder with it selected, in any tab; `file://` is a path; other `-` options are ignored; the flake installs a `luna-rs.desktop` with «Ventana nueva». Ctrl+N opens another process, not another window of the same one: a decision (WIN-80, DECISIONS)

## 3. Finding things

- [x] Recientes and Destacados (VIRT-01 to 16)
- [~] Trash as a place: origin and date, restore (with undo), delete for good, empty, expiry (VIRT-17 to 20, OPS-40 to 47). Missing: the real trash of the system was not tried, only one of the tests' own; on macOS it cannot be listed
- [~] Colour tags: the menu, the dot on the item, the sidebar section, `tag:///N`; they follow renames, moves and undo (TAG). In the compact, list, tree and columns views the dot goes 6 px after the name (TAG-07); on icons also over a thumbnail or a text tile, which had none; seen in a real window in three views
- [x] Grouping the icon view by type or date (GRP), with window tests for both (`grp_02_to_07_…`, `grp_10_…`)
- [~] Search by name below the folder, with date and size limits («Subcarpetas», «Filtros») (SRCH, PAN-60 to 70, MOD-47 to 49). Sorting by Type sorts results by their place, as the column shows it (MOD-43; so do virtual places and the trash), and by Owner by the user's name, Permissions by their number. Missing: searches in a split window were not tried
- [x] Search inside files with ripgrep («Contenido») (SRCH-18, 19); seen in a real window with the real `rg` (the window's test uses a stand-in)
- [~] Go to a folder, Ctrl+P, with zoxide and the bookmarks; visits told to zoxide (JMP). Missing: the real zoxide was never run
- [~] Find duplicates: the window with groups, ticks and «mover a la papelera», undoable (DUP). Missing: a double click on a row was not tested

## 4. Looking inside files

- [x] Thumbnails of images, in the shared freedesktop cache, and the first lines of a text on its icon (THB); seen in a real window
- [~] Thumbnails of video, PDF, EPUB, comics and fonts. PDF and video seen in a real window with the real pdftoppm and ffmpegthumbnailer, which the Nix package now has in its path. Missing: EPUB, comics and fonts were not looked at in a window
- [~] Preview with the space bar, in a window of its own: images, text, Markdown, fonts, folders (PRV). Opened in a real window with the space bar and walked with the arrows (PDF, Markdown, video, song). («Vista previa» is only in the menu of administrator folders, OPS-82, as in Luna 1.5.1.) Links of a Markdown can be clicked (PRV-39): the hand, the address as a tip, opened by the system (one with no scheme is a file next to it); clicking is tested, the real browser was not started
- [~] Preview of PDF and office documents, with page turning: a PDF seen with the real pdftoppm. Missing: never run with the real soffice (it is not in the package's path: too big)
- [~] Preview of audio and video: a frame and the facts (from the real ffprobe, seen in a window), and the 30 seconds from the middle of a song (CLP-01 to 10, PRV-42, 43): decoded by ffmpeg, played through cpal on ALSA, with the play/pause button, P, the bar, fades, and silence when `behavior/previewAudio` is off; an optional feature (`sound`, on by default). Missing: **no sound was ever played** (written overnight next to someone asleep: the tests use a recording stand-in for the device); if the output refuses the file's rate the clip is turned to the output's own on the way (straight-line resampling, tested in blocks of 7 to 4096 frames, never heard); not a PipeWire node named `luna-preview` (CLP-11, PRV-48): through ALSA, PipeWire names it after the program, and naming it needs a native PipeWire output or `PIPEWIRE_PROPS` (an `unsafe` change of our own environment, which programs launched from Luna would inherit)
- [~] Archives shown as a tree in the preview, with sorting and the facts; a double click opens one file of it (PRV-32 to 37). Missing: only zip and tar were tried; 7z and rar go through bsdtar, never run from the window
- [~] Media data in the status bar (STA-04, 05) and in Properties (PRO «Metadatos»). Missing: for film and song it needs ffprobe, never run from the window

## 5. Tools

- [~] Compress and extract: «Comprimir…», «Extraer aquí», «Extraer en…», with progress and cancel (ARC-20 to 23). A .zip made from the menu in a real window with the real bsdtar. Extracting is not undone, as ARC-23 says. «Extraer en…» (a typed folder) is an addition: Luna 1.5.1 has only «Extraer aquí»; for Jenny to keep or drop. Missing: 7z and rar (they need 7z or unrar, never run)
- [~] Batch rename, F2 with several items: four modes, live preview, one undo step (REN). Undoing and redoing a batch goes through REN-09's temporary names, so swapped names come back (FALLO 16 fixed; a window test fails without it). Missing: only the template mode has a window test of the dialog itself
- [~] Encrypt and decrypt with GnuPG: by password or for keys, signing, making and importing keys (GPG). Missing: **the real gpg was never run from the window** (only by an ignored test of the logic)
- [x] git: colours in the list, summary in the status bar, with nothing of the repository run before it is trusted (GIT-01 to 05, MOD-55 to 62); seen in a real window, and a test with a hostile repository proves nothing of it runs
- [~] git: the menu — add, unstage, discard, commit, branches, pull, push, fetch, stash, diff, blame, history, restore a version, .gitignore, init, lazygit (GIT-06 to 20). The actions that run what the repository says ask for trust once. Missing: pull, push and fetch were never run against a real remote
- [~] Images: shrink and convert, as copies (PAN-93, 94). Missing: ImageMagick was never run from the window; no window test
- [~] Compare the two panels: the window with states, ticks and the two copy buttons (CMP). Copies ask on conflicts and can be undone, which CMP-07 does not ask for
- [~] Own actions from scripts: the «Acciones» submenu by type, the actions folder with its example (ACT). Missing: a real script was only run by a test of the logic

## 6. The system around

- [~] Integrated terminal, F4 (TER-01 to 24): a real shell in a pty under the panels, colours, history of 5000 lines, selection and copy, it follows the folder while the shell waits, a click or a drop writes the quoted name; seen in a real window (colours, `ls`, following the folder). The 16 colours are Luna's (TER-22): an Omarchy theme's `bright_*` colours and its `ghostty.conf` palette, seen in a real terminal. Missing: Windows (no button there); the primary selection, the middle button and real drops were not tried
- [~] Connect to a server: SFTP, FTP, FTPS, SMB, NFS through GVFS (`gio mount`), Linux (REM-01 to 22, CLI-02, PATH-05, 08): the dialog (seen in a real window), an address typed in the path bar, gio's questions as dialogs with the password only ever on its standard input, errors told, the mounts in the sidebar's «Red» with eject, recent servers without passwords. Missing: **never run against a real gio or a real server** (I did not connect anywhere overnight); bookmarks of servers are rows under «Marcadores» after the folders (SID-03, 04: label, or server + path; a click connects; seen in a real window), with Luna's menu for them: «Renombrar marcador…» and «Quitar marcador» (SID-26). They come after the folders, where Luna keeps the file's order; of REM-19, thumbnails, types by content and folder counts are skipped on a server, but git marks, the media summary and duplicates are not; a server mounted by another program shows only after a refresh; nothing on Windows and macOS (hidden there)
- [~] Servers found on the network (DSC-01 to 08): one `avahi-browse` for the life of the program, its lines read on a thread, the servers not yet mounted in the sidebar's «Red». Missing: **never run with a real avahi-browse**; Linux only
- [~] Folders as administrator, Linux (ADM-01 to 31, PAN-51, OPS-70, 82, MNU-38): `admin:///path` from the path bar, the command line, «Abrir como administrador» and the button of a folder that cannot be read (seen in a real window); the restricted menus; delete, rename, new folder and file, copy and move in and out; files open as read-only copies. Luna has its own helper for it (`luna-rs --admin-helper`, started once by `pkexec`, a fixed list of operations). Missing: **the part that runs as root was never run** (tests use a stand-in; to be read and tried with Jenny before anyone relies on it); dragging root's files to other programs; there is no search below root's folders (PAN-65: no «Subcarpetas», «Contenido» nor Intro; Luna 1.5.1 still searched with Intro), nor in the virtual places; nothing on Windows and macOS
- [~] File chooser of the system, portal (CHO) — Linux only. `luna-rs --chooser` serves OpenFile, SaveFile, SaveFiles and Close with zbus (feature `chooser`); each dialog is its own `luna-rs --chooser-dialog` process with Luna's sidebar, views and path bar, the name field, filters, «Reemplazar» questions; the settings tick (SET-19) edits only the portals preferences file and is shown only when Luna's `.portal` and D-Bus service files are installed. Tested over a private socket; one save dialog seen in a real window. Missing: never run on the real session bus nor answered a real program; the tick does not install the files nor restart the portal (CHO-20 steps 1, 2, 4), so it counts from the next session; the Nix package installs `luna-rs.portal` and the `.service` file (named apart from Luna 1.5.1's, see DECISIONS.md), never tried in a real NixOS system
- [~] Omarchy: two-finger swipe back and forward (see the shortcuts); «Abrir en el escritorio» (APP-30, 31, MNU-33): the submenu with Hyprland's other workspaces and a new one, the file started there by `hyprctl dispatch` (the Lua form first, the old one if it does not answer `ok`). Missing: **never run on a real Hyprland** (this machine runs niri; the tests feed in hyprctl's answers)
- [~] Sonata and julss.disk entries, in the menu of folders and of the folder shown, only where they are installed (MNU-06, 07, 45, 46, APP-32). Missing: never started for real (neither is on this machine)
- [~] «Files» look (`look/iconStyle` = 2; ICO-01, 11, 14–20, TIL-01–04, 08–13, PAN-35): line drawings by kind in every view and tiles in the icon view (folder shape, extension badge, detail line), seen in a real window; the desktop's or Omarchy's font family (`look/uiFont`, THM-17–19, 21, 22), looked up on a thread. The grouped view lays out the same tiles; thumbnails on tiles are whole, rounded, with the play plate on videos (TIL-05, 06); the «no read permission» emblem (ICO-10, from the mode bits, nothing is opened); special folders have their own icon (ICO-23, 24); the modules as cards (`look/moduleGap` = 1) — cards, rounded thumbnails, the emblem and the terminal's card seen in a real window. The desktop's or Omarchy's text size is followed by every text, by row heights (lists, compact, columns, menus, the archive tree) and by column widths (THM-22; seen in a real window at 9, 11 and 14 pt through Omarchy's `base-size`). The emblem follows the owner, then the user's groups, then the others, as Luna's `mayRead` (items are never drawn disabled, so it is never dimmed: DECISIONS). Places in menus («Mover a», «Copiar a») and in «Ir a una carpeta» are drawn in the icon style, as in the sidebar (ICO-24; seen in a real window with the GTK theme and with lines). Missing: the play plate and special-folder icons were not looked at in a window; the font lookup was never seen with a real gsettings
- [~] Nerd Font glyph style (ICO-01 style 1, ICO-21, THM-24): written, uses a Nerd Font installed on the system and falls back to the lines where there is none or a glyph is missing; seen in a real window with this machine's Nerd Font. Missing: the fallback was only tried in tests

## 7. Before calling it Luna 2.0

- [ ] Builds and passes its tests on Linux, Windows and macOS in CI
- [~] Tests that drive the window with clicks and keys and no screen (egui_kittest, `crates/luna-ui/src/app_tests.rs`): there are for selection, rename, new folder, watching, Enter, copy and paste, conflicts, deleting, undo and redo, dragging. One more with each item
- [~] Every FALLO-xx of part H checked not to come back — gone through one by one on 2026-12-19:
  - With a test that names it or proves it: 01, 02, 03 (`jobs.rs`), 04 (`fallo_04_…` in the window: what merged into a folder is left out of undo, so undo takes nothing that was there; it is not undone either), 05 (`dup_02_what_cannot_be_read…`), 06 (`gpg_24_fallo_06…`), 07 (`git_18_fallo_07…`), 09 (`sid_05_bookmarks_are_written_back`), 10 (`tag_04_swapping_two_names…`), 11 (`batch.rs`), 12 (`ui_places`: emptying always asks), 23, 33 (`gitmenu.rs`), 32 (the `.git` folder is watched), 34 (`cache.rs`, `thumb.rs`), 35, 36, 39 (`theme.rs`: contrast of every theme), 40 (`mod_46…`, `srch_10_11…`), 41 (the key is removed on save, as Luna 1.5.1 does).
  - True by how it is built, no test: 21 (the toolkit shows every text literally, there is no HTML), 30 (each window is a program of its own), 31 (the folder is watched before it is listed, `App::load`), 20 (only `hotplug`/`rm` disks can be ejected, `devices.rs`; a click is the left button).
  - 08 and 38 have their tests now (`fallo_08_…` in `ui_open_tests.rs`, `fallo_38_…` in `ui_places_tests.rs`). Read in the code, **no test**: 37 (git, keys, devices and permissions run on threads).
  - 22 has its tests too (`fallo_22_…` in `ui_term_tests.rs` and `pty.rs`): control characters never reach the shell from a paste, a name or a `cd`.
- [ ] Reads the settings of an installed Luna 1.5.1 and takes its place (`luna.conf`, binary name)
- [x] English taken from Luna's own `i18n/luna_en_US.ts` (882 texts, built into the program); the tables of `luna-core` only add what that file does not have. Seen in a real window
