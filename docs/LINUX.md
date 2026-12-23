# Luna en Linux

La misma rama conserva la implementación de Windows y selecciona las integraciones de Linux al compilar para ese sistema.

Para compilar:

```sh
cargo build -p luna
```

La ventana admite Wayland y X11. Para las vistas previas de PDF se necesitan `pdfinfo` y `pdftoppm` de Poppler; para información de audio y vídeo, `ffprobe`; para miniaturas y reproducción sin sonido de vídeo, `ffmpeg`; para abrir las páginas de Word y otros documentos de oficina, LibreOffice; y para escuchar fragmentos de audio, `mpv`. Si no están instalados, la función correspondiente no estará disponible.

## Lo que ya funciona

- **Aplicaciones** («Abrir con…» y «Cambiar la predeterminada…»): se leen los `.desktop`, `mimeapps.list`, `mimeinfo.cache` y `globs2` de freedesktop, y el tipo se pregunta a `xdg-mime` con una tabla de extensiones como respaldo. El selector usa `zenity` o `kdialog` si están instalados.
- **Programas y guiones**: al abrir un archivo con permiso de ejecución, Luna lo ejecuta si es un programa (ELF), un guion con `#!` o un `.sh`, `.bash`, `.zsh` o `.fish`. Los guiones van en un terminal (`xdg-terminal-exec` o el primero que haya), que espera a que pulses Intro al acabar. Para editarlos, clic derecho › «Abrir con». Lo demás se abre con su aplicación aunque tenga el permiso: en los discos FAT y NTFS lo tienen todos los archivos.
- **Operaciones con privilegios**: un auxiliar (`luna --admin-helper`) se habla por una tubería de Unix privada bajo `XDG_RUNTIME_DIR` y se lanza con `pkexec`. Quien pide y quien atiende comprueban el proceso del otro (`SO_PEERCRED`).
- **Unidades**: se enumeran con `lsblk` y se expulsan con `udisksctl`/`findmnt`.
- **Servidores de la red local** (Avahi/DNS-SD): `avahi-browse` para verlos y `avahi-publish-service` para anunciar el servicio SFTP de Luna.
- **Carpetas compartidas**: se montan con `gio mount` y se ven en `/run/user/<uid>/gvfs`; las rutas `\\servidor\recurso` se traducen a esa carpeta.
- **Caducidad de la papelera**: se lee la fecha de borrado de los `.trashinfo` (especificación freedesktop) y se vacía lo que cumple el plazo, también en los discos extraíbles.
- **Portapapeles de archivos**: en Wayland con `wl-clipboard-rs` y en X11 con propiedad de `CLIPBOARD` propia, para que cortar y copiar viajen en los formatos `x-special/gnome-copied-files`, `text/uri-list`, texto plano y `application/x-kde-cutselection`.
- **Explorador predeterminado**: en Ajustes › Comportamiento, cada usuario elige si Luna abre las carpetas. Se escribe `inode/directory` en su `mimeapps.list` y un servicio de D-Bus en `~/.local/share/dbus-1/services` para `org.freedesktop.FileManager1`, que usan los navegadores para «Mostrar en la carpeta». Si Luna no está instalada para todos, se añade también un `luna.desktop` del usuario. Al desmarcarlo se quita todo.
- **Una sola ventana**: lo que se abre desde fuera va a una pestaña de la última ventana usada, por un socket privado en `XDG_RUNTIME_DIR`. `luna` sin parámetros abre siempre una ventana nueva. En Wayland, Luna no puede ponerse delante por su cuenta: pide atención al compositor.
- **Avisos del sistema**: un hilo dormido espera a que el sistema avise, sin sondeos: las unidades, por `/proc/self/mounts`; los archivos del tema, con inotify; y los colores del escritorio, con `gsettings monitor`.

## Lo que queda

- **Arrastrar y soltar**: al soltar una carpeta en la sección Marcadores se añade un acceso. En Wayland, Luna intercambia archivos con otras aplicaciones mediante `text/uri-list`. Un explorador de destino puede mover o copiar los archivos y un editor puede abrirlos. En X11, Luna acepta archivos desde otras ventanas y permite arrastrarlos dentro de su propia ventana. El arrastre saliente mediante XDND está pendiente.

Las demás funciones que en Windows dependen del Shell (hoja de propiedades, menú contextual, iconos del sistema, ejecutar como administrador para un archivo concreto) no tienen equivalente en Linux y se ocultan.
