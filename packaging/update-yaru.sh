#!/bin/sh
# Refresh the Yaru icon themes that ship inside Luna (data/icons/).
#
#   packaging/update-yaru.sh /var/cache/pacman/pkg/yaru-icon-theme-X-any.pkg.tar.zst
#   packaging/update-yaru.sh /usr/share/icons          (a folder holding Yaru, Yaru-blue…)
#   packaging/update-yaru.sh … 27.04.0                  (optional: version to record)
#
# Kept: every colour variant (Yaru, Yaru-dark, Yaru-blue, Yaru-blue-dark…).
# Dropped, to keep the repository small: the cursors (Luna has no use for
# them) and the 256x256@2x folders (512 px pictures; Luna draws at most
# 192 px and scales down from 256x256).
set -eu
src=${1:?"uso: $0 <paquete yaru-icon-theme | carpeta con Yaru*> [versión]"}
version=${2:-}
root=$(cd "$(dirname "$0")/.." && pwd)
dest="$root/data/icons"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

if [ -f "$src" ]; then
  tar -C "$tmp" -xf "$src" usr/share/icons
  from="$tmp/usr/share/icons"
  [ -n "$version" ] || version=$(basename "$src" | sed -nE 's/^yaru-icon-theme-([0-9][^-]*)-.*/\1/p')
else
  from=$src
fi
[ -f "$from/Yaru/index.theme" ] || { echo "No hay un tema Yaru en $from" >&2; exit 1; }

mkdir -p "$dest"
rm -rf "$dest"/Yaru*
for t in "$from"/Yaru*; do
  [ -f "$t/index.theme" ] || continue
  name=$(basename "$t")
  cp -a "$t" "$dest/$name"
  rm -rf "$dest/$name/cursors" "$dest/$name/cursor.theme" "$dest/$name"/256x256@2x
  # forget the dropped folders in the theme's directory lists
  sed -i -E '/^(Scaled)?Directories=/ { s#256x256@2x/[^,]*(,|$)##g; s#,$## }' "$dest/$name/index.theme"
done
# links into what was dropped
find "$dest" -xtype l -delete
find "$dest" -type d -empty -delete
echo "${version:-desconocida}" > "$dest/YARU_VERSION"

printf 'Yaru %s en %s: %s temas, %s\n' "$(cat "$dest/YARU_VERSION")" "$dest" \
  "$(find "$dest" -mindepth 1 -maxdepth 1 -name 'Yaru*' | wc -l)" "$(du -sh --apparent-size "$dest" | cut -f1)"
