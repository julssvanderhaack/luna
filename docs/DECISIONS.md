# luna-rs: decisions

What was decided, by whom, why, and how to undo it. Newest at the end.
Decisions Ditto (the assistant) took alone are marked **(Ditto)**, to be
looked over and corrected.

## 2026-12-18

- **Marshtomp only, no GitHub yet** (Jenny). The branch `luna-rs` is pushed to
  Marshtomp. `.github/workflows/rust.yml` stays out of the commits and nothing
  goes to GitHub, so Windows and macOS builds remain unverified.
- **Own settings file for now, same format as Luna** (Jenny). luna-rs reads and
  writes `luna-rs/luna.conf` in the config folder, never Luna 1.5.1's
  `luna/luna.conf`. The format (keys, Qt lists, tags/starred/recent) must stay
  exactly Luna's, because later the folder will be switched to Luna's own.
  Undo: `luna_platform::config_file()`.
- **flake.nix may grow** (Jenny) when a feature needs a system library or a
  test needs a tool; each addition is listed here.
  - `git` in `nativeCheckInputs` and in the dev shell: the tests of `git.rs`
    and `gitmenu.rs` make repositories of their own.
- **Commits made while Jenny sleeps are unsigned** (Jenny allowed it for the
  night of 2026-12-18). Each says `Unsigned: made overnight` in its message.
- **Helpers**: Opus 5.5, one at a time (first two, lowered the same night), each one's work reviewed before
  the next starts (Jenny). After a usage-limit stop, nothing restarts until
  the morning (Jenny).
- **Types: the system's database first, the built-in table elsewhere** (Ditto).
  Where `shared-mime-info` is installed, the Type column, icons, sorting and
  grouping use it; on Windows, macOS and in the tests the short table of
  `kind.rs` is used. A broken link stays «enlace simbólico» (`inode/symlink`),
  not the type its name suggests. Undo: `kind::use_database` in
  `luna-ui/src/lib.rs`.
- **`toolbar/layout` normalisation follows SET-06 step by step** (Ditto): a
  `|` left at the end of what the file had stays when missing items are added
  after it (`back | path menu | -forward -up -search`).
- **One zip library version** (Ditto): `luna-media` was moved from zip 2 to
  zip 9.10, the one `luna-core` uses.

## 2026-12-18, night (Ditto alone)

- **Bookmarks are GTK's own file** (`gtk-3.0/bookmarks` in the config folder),
  as in Luna 1.5.1, and luna-rs now writes it (add, rename, remove, reorder).
  It is written whole to a temporary file and renamed over the old one, and
  lines that are not local folders are kept. This is the one file luna-rs
  shares with other programs today. Undo: `ui_places_ready` in `ui_places.rs`.
- **No star drawn on starred items** (helper's choice, kept): Luna 1.5.1 draws
  none.
- **The tag dot sits on the icon's corner in every view** (helper's choice,
  kept for now); TAG-07 places it elsewhere in the lists.
- **Deleting inside the trash is always for good**, and «Vaciar papelera»
  always asks, whatever `behavior/confirmDelete` says.
- **The language changes at once** from Settings, with no restart (I18N-04
  says it is fixed at start; SET-13's «Reiniciar ahora» is therefore not
  there). «Del sistema» is not offered: the file always names a language.
- **A «Tema:» row in Settings → Apariencia and a «Tema» submenu in the Luna
  menu**: Luna 1.5.1 takes its colours from Omarchy; luna-rs lets one choose.
- **Characters the bundled font lacks** (arrows, box lines) are written out
  («Alt+Izquierda») where they would be drawn in a window of luna-rs's own;
  the toolkit refuses to draw a character it has no shape for.
- **Programs are started by luna-rs itself** from the application's `Exec`
  line (or through `uwsm-app` where there is one), not through `gtk-launch`
  as APP-11 says.
- **A type with no default of its own takes the default of the type it comes
  from** before the applications that merely list it (Markdown opens with the
  default for plain text).
- **Recientes is kept in one place** (`ui_places_opened`); programs that are
  run are not recorded, files that are opened are.
- **Going to another folder closes the filter bar** (helper's choice, kept;
  PAN-01, 68). Before, it only emptied it.
- **«Ir a una carpeta…» in the Luna menu is Ctrl+P** (the palette); Ctrl+L
  stays the path field.
- **Typing with `typeToSearch` off resets after 400 ms** (Qt's default, which
  Luna 1.5.1 inherits).
- **The preview is a window of its own** (a second viewport), as PRV says.
- **Sound in the preview** (done later the same night): the clip of a song
  is decoded by the `ffmpeg` program and played with the `cpal` crate on
  ALSA. **flake.nix**: `alsa-lib` added to the build inputs, to the
  binary's library path and to the dev shell (`soundLibs`). It is the cargo
  feature `sound`, on by default; without it there is no player and no
  setting. **It has never sounded**: nothing was played overnight. First
  thing to try with Jenny. The PipeWire node name (CLP-11) is not done:
  cpal's PipeWire side needs libpipewire and libclang at build time.
- **Thumbnails go to the system's shared cache** (`$XDG_CACHE_HOME/thumbnails`),
  as Luna 1.5.1 and other file managers do; failures that are not the file's
  fault (missing program, cancelled) leave no «failed» mark there.
- **Trusting a git repository**: the answer «yes» is kept in `git-confiados`
  beside the settings file; «no» is not kept, so it is asked again.
- **Copies from «Comparar» behave like any copy** (they ask on conflicts and
  can be undone), though CMP-07 says replace without asking and no undo.
- **Any change inside `.git` refreshes the git state** of the folder shown.
- **English comes from Luna's own file** (`i18n/luna_en_US.ts`), read at
  build time, and it wins over the tables written for luna-rs where both
  have a text (so «New Folder», «Not grouped», as Luna says them).
  flake.nix: that one file was added to the package's source.
- **Wheel and touchpad speed**: `behavior/wheelSpeed` scales the wheel from
  100 and `behavior/touchSpeed` scales the touchpad from 250 (its starting
  value in Luna), so with Luna's starting values scrolling is the toolkit's
  own. SCR-03's exact pixel formula is not copied.
- **Columns of the lists** (PAN-39): the edge at the left of a column resizes
  that column and the name gives or takes the room, so the edge follows the
  mouse; a title dragged past the middle of its neighbour changes places with
  it. «Nombre» always stays first (in Luna 1.5.1 it can be moved too).
- **The integrated terminal uses the crate `alacritty_terminal`** (pure Rust:
  the pty and the emulation). Giving the shell its own session needs `unsafe`,
  which stays inside that crate; ours still have none outside luna-dnd.
- **flake.nix: helper programs at the end of the package's PATH** (bsdtar,
  7z, pdftoppm, ffmpegthumbnailer, ffprobe, udisks, findmnt, gpg, git, zoxide,
  rg, ImageMagick, xdg-terminal-exec, xdg-utils), the same list the package of
  the C++ Luna has; `makeWrapper` added for it. LibreOffice is left out.
- **Test rig**: `raton` (luna-dnd's example) learnt the right button; keys
  are pressed with `wtype`, only inside the private headless sway.

## 2026-12-19

- **The desktop's font size is taken, for every text** (`look/uiFont`,
  THM-17, 21, 22; Jenny chose this on 2026-12-19). The first version took it
  only for the views and the sidebar, and the rest stayed at 12 px, so it
  was turned off overnight. Now each window has one size (12 px, or the
  desktop's rounded to whole pixels), and every text is a fixed share of it:
  the sidebar's, dialog titles, the toolkit's own texts, and the default
  widths of the list's columns (a width the user drags stays as it is). The
  size settings of the views and the sidebar still win.
- **`behavior/smoothScroll` off**: a wheel notch is passed to the toolkit as
  the start of a touch, which it applies at once. With it on, the toolkit's
  own smoothing is used (about 90 % in 100 ms, not Luna's 180 ms cubic).
- **Remote servers were not tried for real overnight**: no `gio mount`, no
  `avahi-browse`, no server. The pictures of the dialog were taken with the
  program's PATH empty, so nothing looked at the network. To be tried with
  Jenny there.
- **`gio mount` gets a limit of 120 s without a question on screen** (the
  requirement gives it none): then «El servidor no contestó a tiempo.».
- **flake.nix**: `glib` (gio), `gvfs` and `avahi` added to the helper
  programs at the end of the package's PATH, as the C++ Luna's package has.
- **Administrator folders use a helper of Luna's own**, not GVFS's
  `admin://`: `pkexec <luna-rs> --admin-helper`, started once, asked over
  its standard input for a fixed list of operations (list, stat, remove,
  rename, make folder/file, link, copy a regular file, set mode and date,
  give to the user). No password passes through Luna. **It was never run
  as root**: the tests use a stand-in, and overnight nobody may raise a
  polkit prompt. Jenny should read `luna-platform/src/admin.rs` and try it
  before it is relied on.
- **The file chooser portal uses zbus** (Jenny chose it on 2026-12-19):
  pure Rust, 26 crates more in Cargo.lock, none moved; tokio as its runtime
  (it was in the lock already; async-io would bring 32). Behind the feature
  `chooser`, Linux only. One process per dialog (`--chooser-dialog`, request
  on stdin, answer on stdout), because winit allows one event loop per
  process and a windowless service cannot host windows. The settings tick
  only edits the preferences file and is shown only when the portal and
  service files exist: it never installs them with pkexec nor restarts the
  user's portal, so its note says it counts from the next session.
- **The clipboard's cut mark through `wl-clipboard-rs`** (OPS-50, 51):
  arboard cannot offer formats of its own, so on Wayland Luna writes the
  clipboard with the crate arboard already uses there (same version, no
  new crate), served from its thread. Where the compositor has no
  data-control protocol (GNOME's Mutter) it falls back to arboard, and a
  cut goes out as a copy. Unlike Luna 1.5.1 (FALLO 14), the clipboard is
  emptied only once everything cut has moved.
- **The portal's name is `luna-rs` for now** (bus name
  `org.freedesktop.impl.portal.desktop.luna_rs`, file `luna-rs.portal`),
  not Luna 1.5.1's `luna`: with both packages in one system profile the
  same file names would clash, and the portal could not tell them apart.
  Like the settings file, it goes back to `luna` when luna-rs takes Luna's
  place. Turning ours on leaves a `luna` already in the line where it was.
  The Nix package installs both files; on NixOS it is listed in
  `xdg.portal.extraPortals` for D-Bus and the portal to see them.

- **The «no read» emblem is not dimmed** (ICO-09, ICO-10). Luna 1.5.1
  draws it at 110/255 only in Qt's disabled icon mode (`icons.cpp:195`).
  Its file items are always enabled (`fsmodel.cpp:1234`), so that only
  happens when a whole view is disabled, which Luna never does. Luna-rs
  never draws an item's icon disabled either, so there is nothing to dim.
  Disabled menu icons are dimmed. Who may read an item is decided as
  Luna's `FsModel::mayRead` does: the owner's bits, else the group's when
  the user is in that group, else the others'.
- **`--help` and `--version` stay; other options are ignored** (CLI-03):
  Luna has neither and ignores every argument starting with `-`. Luna-rs
  ignores the others too, but keeps these two: they answer and exit, and
  nothing in Luna's command line could mean something else by them.
- **A menu entry of its own, `luna-rs.desktop`** (CLI-04, flake change):
  the flake now installs `share/applications/luna-rs.desktop` and
  `share/icons/hicolor/scalable/apps/luna-rs.svg`, made from Luna's
  `data/luna.desktop` and `data/luna.svg`, with `Exec=luna-rs`,
  `Icon=luna-rs`, `StartupWMClass=luna-rs` (the window's app id) and the
  name «Luna (Rust)». Every name differs from Luna 1.5.1's, so both can be
  in one system profile without a clash, and both can be told apart in
  the menu.
- **Ctrl+N starts another process** (WIN-80, Jenny's choice): Luna opens
  the new window inside the same process; luna-rs starts `luna-rs <home>`.
  What differs: each window has its own list of jobs, and a cut goes from
  one to the other through the system clipboard (as between two Lunas).
  Several egui windows in one event loop would share Ids (scroll places,
  panel sizes) and need the drag and drop hooked to each; not worth the
  risk now. It can be looked at again.
- **The clip goes to PipeWire itself** (CLP-11, flake change): cpal's
  own PipeWire output names its node `cpal-playback-<pid>` and cannot be
  given properties, so on Linux luna-media has a small output of its own
  over the `pipewire` crate (0.10, the one cpal uses; its API is safe, the
  crate's `unsafe` stays inside it). It is tried first; cpal stays for
  systems with no PipeWire and for Windows and macOS. The flake adds
  `pipewire` to the libraries and `rustPlatform.bindgenHook` (clang, for
  the crate's bindings) to the build and the dev shell. As in Luna's test
  builds, a debug build sends the clip to `LUNA_AUDIO_TARGET` when set.
