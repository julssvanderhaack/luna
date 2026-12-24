#!/usr/bin/env bash
# Instala Luna en Linux con todo lo que usa: pone los paquetes que falten, la compila y la deja en
# el menú de aplicaciones. Ejecútalo con tu usuario: él pide la contraseña cuando le hace falta.
#
#   ./instalar.sh                    instala Luna o, si ya está, la actualiza
#   ./instalar.sh --ver              solo dice qué falta y qué haría
#   ./instalar.sh --sin-opcionales   solo con lo imprescindible
#   ./instalar.sh --si               sin preguntar
#   ./instalar.sh --quitar           quita Luna; los paquetes se quedan
#
# La pone donde ya esté o, si no está, en /usr/local. Con PREFIX=~/.local, en tu carpeta personal.
# Los paquetes los pone el gestor del sistema: pacman, apt, dnf o zypper.
set -eu

cd -- "$(dirname -- "${BASH_SOURCE[0]}")"

# Lo piden las bibliotecas de la interfaz.
RUST=1.96

ver='' opcionales=1 si='' quitar=''
for opcion; do
    case $opcion in
        --ver) ver=1 ;;
        --sin-opcionales) opcionales='' ;;
        --si) si=1 ;;
        --quitar) quitar=1 ;;
        -h | --help | --ayuda) sed -n '2,/^set/{/^#/s/^# \{0,1\}//p}' "$0"; exit ;;
        *) echo "No conozco «$opcion». Con --ayuda se ven las opciones." >&2; exit 2 ;;
    esac
done

negrita() { printf '\n\033[1m%s\033[0m\n' "$*"; }
falla() { printf '\n%s\n' "$*" >&2; exit 1; }
root() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi; }

if [ "$(id -u)" = 0 ] && [ -n "${SUDO_USER-}" ]; then
    falla "Ejecútalo sin sudo: Luna se compila con tu usuario, y la contraseña ya la pide él."
fi

# Donde ya esté Luna.
if [ -z "${PREFIX-}" ]; then
    PREFIX=/usr/local
    [ ! -x "$HOME/.local/bin/luna" ] || PREFIX=$HOME/.local
fi
# Lo copia el de siempre. Sin permiso para escribir ahí, como administrador.
copia() {
    local orden=(env "PREFIX=$PREFIX" "CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}" packaging/linux/install.sh "$@") en=$PREFIX
    while [ ! -e "$en" ]; do en=$(dirname -- "$en"); done
    if [ -w "$en" ]; then "${orden[@]}"; else root "${orden[@]}"; fi
}

if [ -n "$quitar" ]; then
    if grep -qs luna "$HOME/.local/share/dbus-1/services/org.freedesktop.FileManager1.service"; then
        falla "Luna abre ahora tus carpetas. Antes de quitarla, desmárcalo en Ajustes › Comportamiento."
    fi
    [ -z "$ver" ] || falla "Quitaría Luna de $PREFIX."
    copia --uninstall
    exit
fi

# El gestor de esta distribución. Que esté la orden no basta: en Debian hay un juego que se llama
# pacman, y en Arch se puede tener apt.
case " $(. /etc/os-release 2>/dev/null && echo "${ID-} ${ID_LIKE-}") " in
    *' arch '*) gestores=pacman ;;
    *' debian '*) gestores=apt-get ;;
    *' fedora '*) gestores=dnf ;;
    *suse*) gestores=zypper ;;
    *) gestores='pacman apt-get dnf zypper' ;;
esac
for gestor in $gestores ''; do
    [ -z "$gestor" ] || ! command -v "$gestor" >/dev/null || break
done

# ---------------------------------------------------------------------------
# Qué falta

cargo=${CARGO_HOME:-$HOME/.cargo}/bin
export PATH=$PATH:$cargo:/usr/sbin:/sbin
bibliotecas=$(ldconfig -p 2>/dev/null || :)

# ¿Está todo? Órdenes y, con su prefijo, otras cosas. En «a/b» vale cualquiera de las dos.
esta() {
    local que nombre
    for que; do
        nombre=${que#*:}
        case $que in
            archivo:*) [ -e "$nombre" ] ;;
            */*) esta "${que%%/*}" || esta "${que#*/}" ;;
            lib:*) grep -qF "$nombre" <<<"$bibliotecas" ;;
            cabeceras:*) pkg-config --exists "$nombre" 2>/dev/null ;;
            servicio:*) [ -e "/usr/share/dbus-1/services/$nombre.service" ] || [ -e "/usr/share/dbus-1/system-services/$nombre.service" ] ;;
            letras:*) [ -n "$(fc-list ":lang=$nombre" family 2>/dev/null)" ] ;;
            *) command -v "$que" >/dev/null ;;
        esac || return 1
    done
}

falta=()
# pieza PARA_QUÉ CÓMO_SE_SABE_QUE_ESTÁ ARCH DEBIAN FEDORA OPENSUSE
pieza() {
    local paquetes=''
    # shellcheck disable=SC2086
    if esta $2; then
        printf '  ✓ %s\n' "$1"
        return
    fi
    case $gestor in pacman) paquetes=$3 ;; apt-get) paquetes=$4 ;; dnf) paquetes=$5 ;; zypper) paquetes=$6 ;; esac
    printf '  ✗ %s%s\n' "$1" "${paquetes:+ ($paquetes)}"
    # shellcheck disable=SC2206
    falta+=($paquetes)
}

repasa() {
    falta=()
    negrita 'Lo imprescindible'
    pieza 'Compilarla' 'cc make git pkg-config cabeceras:openssl' \
        'base-devel git openssl' \
        'build-essential git pkg-config libssl-dev curl ca-certificates' \
        'gcc make git pkgconf-pkg-config openssl-devel' \
        'gcc make git pkgconf-pkg-config libopenssl-devel'
    pieza 'La ventana' 'lib:libwayland-client.so.0 lib:libwayland-egl.so.1 lib:libxkbcommon.so.0 lib:libxkbcommon-x11.so.0 lib:libEGL.so.1 lib:libGL.so.1 lib:libX11-xcb.so.1 lib:libXcursor.so.1 lib:libXi.so.6 lib:libfontconfig.so.1' \
        'wayland libxkbcommon libxkbcommon-x11 mesa libx11 libxcursor libxi fontconfig' \
        'libwayland-client0 libwayland-egl1 libxkbcommon0 libxkbcommon-x11-0 libegl1 libgl1 libgl1-mesa-dri libx11-xcb1 libxcursor1 libxi6 fontconfig' \
        'libwayland-client libwayland-egl libxkbcommon libxkbcommon-x11 mesa-libEGL mesa-libGL mesa-dri-drivers libX11-xcb libXcursor libXi fontconfig' \
        'libwayland-client0 libwayland-egl1 libxkbcommon0 libxkbcommon-x11-0 Mesa-libEGL1 Mesa-libGL1 Mesa-dri libX11-xcb1 libXcursor1 libXi6 fontconfig'
    pieza 'Abrir cada archivo con su programa' 'xdg-open xdg-user-dir update-desktop-database gio gsettings archivo:/usr/share/mime/globs2' \
        'xdg-utils xdg-user-dirs desktop-file-utils shared-mime-info glib2' \
        'xdg-utils xdg-user-dirs desktop-file-utils shared-mime-info libglib2.0-bin' \
        'xdg-utils xdg-user-dirs desktop-file-utils shared-mime-info glib2' \
        'xdg-utils xdg-user-dirs desktop-file-utils shared-mime-info glib2-tools'
    pieza 'Montar y expulsar discos, y lo que pide permiso' 'lsblk findmnt pkexec servicio:org.freedesktop.UDisks2' \
        'util-linux polkit udisks2' 'util-linux pkexec udisks2' 'util-linux polkit udisks2' 'util-linux-systemd pkexec udisks2'
    [ -n "$opcionales" ] || return 0

    negrita 'Lo opcional'
    pieza 'Buscar con índice, como Nautilus' 'servicio:org.freedesktop.LocalSearch3/servicio:org.freedesktop.Tracker3.Miner.Files' \
        'localsearch' 'localsearch/tracker-miner-fs' 'localsearch' 'localsearch'
    pieza 'Vista previa de PDF' 'pdfinfo pdftoppm' 'poppler' 'poppler-utils' 'poppler-utils' 'poppler-tools'
    pieza 'Vista previa de Word, Excel, PowerPoint y LibreOffice' 'soffice' 'libreoffice-fresh' \
        'libreoffice-writer libreoffice-calc libreoffice-impress libreoffice-draw' \
        'libreoffice-writer libreoffice-calc libreoffice-impress libreoffice-draw' \
        'libreoffice-writer libreoffice-calc libreoffice-impress libreoffice-draw'
    pieza 'Vista previa de vídeo' 'ffmpeg ffprobe' 'ffmpeg' 'ffmpeg' 'ffmpeg-free' 'ffmpeg'
    pieza 'Escuchar un trozo de una canción' 'mpv' 'mpv' 'mpv' 'mpv' 'mpv'
    pieza 'Letras de todos los alfabetos y emojis' 'letras:ja letras:ar letras:hi letras:und-zsye' \
        'noto-fonts noto-fonts-cjk noto-fonts-emoji' \
        'fonts-noto-core fonts-noto-cjk fonts-noto-color-emoji' \
        'google-noto-sans-fonts google-noto-sans-arabic-fonts google-noto-sans-devanagari-fonts google-noto-sans-cjk-fonts google-noto-color-emoji-fonts' \
        'google-noto-sans-fonts google-noto-sans-arabic-fonts google-noto-sans-devanagari-fonts google-noto-sans-cjk-fonts google-noto-coloremoji-fonts'
    pieza 'Comprimidos 7z, rar, iso…' '7z' '7zip' '7zip/p7zip-full' '7zip' '7zip'
    pieza 'Cifrar y firmar' 'gpg' 'gnupg' 'gnupg' 'gnupg2' 'gpg2'
    pieza 'Carpetas compartidas y equipos de la red' 'avahi-browse avahi-publish-service archivo:/usr/share/gvfs/mounts/smb.mount' \
        'avahi nss-mdns gvfs gvfs-smb' \
        'avahi-daemon avahi-utils libnss-mdns gvfs-backends gvfs-fuse' \
        'avahi avahi-tools nss-mdns gvfs gvfs-smb gvfs-fuse' \
        'avahi avahi-utils nss-mdns gvfs gvfs-backends gvfs-fuse'
    pieza 'Elegir con qué se abre un archivo' 'zenity/kdialog' 'zenity' 'zenity' 'zenity' 'zenity'
    pieza 'Guiones en el terminal que uses' 'xdg-terminal-exec' 'xdg-terminal-exec' 'xdg-terminal-exec' 'xdg-terminal-exec' 'xdg-terminal-exec'
    pieza 'Ir a las carpetas de siempre y Git a toda ventana' 'zoxide lazygit' 'zoxide lazygit' 'zoxide lazygit' 'zoxide lazygit' 'zoxide lazygit'
}

hay_rust() {
    local tiene
    tiene=$(cargo --version 2>/dev/null | cut -d' ' -f2) || return 1
    [ -n "$tiene" ] && [ "$(printf '%s\n' "$RUST" "$tiene" | sort -V | head -n1)" = "$RUST" ]
}

# ¿Lo tiene la distribución?
existe() {
    case $gestor in
        pacman) pacman -Si "$1" >/dev/null 2>&1 ;;
        apt-get) [ -n "$(apt-cache show "$1" 2>/dev/null)" ] ;;
        *) : ;; # los otros se saltan solos lo que no tengan
    esac
}

pon() {
    local lista=() paquete nombre
    for paquete; do
        # De «a/b», el primero que haya.
        for nombre in ${paquete//\// }; do
            if existe "$nombre"; then lista+=("$nombre"); continue 2; fi
        done
        echo "Tu distribución no tiene ${paquete//\// ni }."
    done
    [ ${#lista[@]} -gt 0 ] || return 0
    case $gestor in
        pacman) root pacman -S --needed ${si:+--noconfirm} "${lista[@]}" ;;
        apt-get) root apt-get install ${si:+-y} "${lista[@]}" ;;
        dnf) root dnf install --skip-unavailable ${si:+-y} "${lista[@]}" ;;
        zypper) root zypper --ignore-unknown ${si:+--non-interactive} install "${lista[@]}" ;;
    esac
}

# ---------------------------------------------------------------------------

[ "$gestor" != apt-get ] || [ -n "$ver" ] || root apt-get update
repasa
if ! hay_rust; then
    printf '\n  ✗ Rust %s o posterior\n' "$RUST"
    # Los demás suelen tener uno viejo: se usa el instalador oficial, que lo pone en ~/.cargo.
    [ "$gestor" != pacman ] || command -v rustup >/dev/null || falta+=(rust)
fi
if [ -n "$ver" ]; then
    negrita "Pondría Luna en $PREFIX${falta[*]:+, después de instalar: ${falta[*]//\// o }}."
    exit
fi

if [ ${#falta[@]} -gt 0 ]; then
    [ -n "$gestor" ] || falla 'No conozco el gestor de paquetes de tu distribución: instala lo que falta y vuelve a ejecutarme.'
    negrita 'Paquetes'
    pon "${falta[@]}" || falla 'No se han podido instalar los paquetes. Si no los encuentra, actualiza antes el sistema.'
    bibliotecas=$(ldconfig -p 2>/dev/null || :)
fi
if ! hay_rust; then
    negrita "Rust $RUST"
    if command -v rustup >/dev/null; then
        rustup toolchain install stable --profile minimal
        export RUSTUP_TOOLCHAIN=stable
    else
        # Lo que importa lo dice por la salida de errores.
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --no-modify-path >/dev/null
    fi
    hash -r
    PATH=$cargo:$PATH
    hay_rust || falla "No se ha podido poner Rust $RUST. Instálalo desde https://rustup.rs y vuelve a ejecutarme."
fi

negrita 'Compilar Luna'
cargo build --release --locked -p luna

negrita 'Instalar Luna'
copia
if [ ${#falta[@]} -gt 0 ]; then
    repasa
fi

echo
if command -v systemctl >/dev/null && command -v avahi-browse >/dev/null && ! systemctl -q is-active avahi-daemon 2>/dev/null; then
    echo 'Para ver los equipos de la red: sudo systemctl enable --now avahi-daemon'
fi
case ":$PATH:" in
    *":$PREFIX/bin:"*) ;;
    *) echo "Añade $PREFIX/bin a tu PATH para ejecutarla con «luna»." ;;
esac
echo 'Luna está en el menú de aplicaciones. Para que abra tus carpetas: Ajustes › Comportamiento.'
