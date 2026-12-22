#!/bin/sh
# Instala Luna para todos los usuarios (o en PREFIX) y la quita con --uninstall.
#   sudo packaging/linux/install.sh
#   PREFIX=~/.local packaging/linux/install.sh
#
# No cambia con qué se abren las carpetas: lo elige cada usuario en Luna, en Ajustes › Comportamiento.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
prefix=${PREFIX:-/usr/local}
program=${CARGO_TARGET_DIR:-$root/target}/release/luna
bin=$prefix/bin/luna
launcher=$prefix/share/applications/luna.desktop
icon=$prefix/share/icons/hicolor/256x256/apps/luna.png

refresh() {
    command -v update-desktop-database >/dev/null && update-desktop-database -q "$prefix/share/applications" || :
    command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -qtf "$prefix/share/icons/hicolor" || :
}

case ${1-} in
    --uninstall)
        rm -f "$bin" "$launcher" "$icon"
        refresh
        echo "Luna ya no está en $prefix."
        exit ;;
    '') ;;
    *) echo "uso: $0 [--uninstall]" >&2; exit 2 ;;
esac

[ -x "$program" ] || { echo "Falta $program: compila antes con «cargo build --release -p luna»." >&2; exit 1; }
install -Dm755 "$program" "$bin"
install -Dm644 "$root/packaging/linux/luna.desktop" "$launcher"
install -Dm644 "$root/crates/luna-ui/assets/luna-256.png" "$icon"
refresh
echo "Luna está en $bin."
