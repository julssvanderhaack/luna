# Luna en Linux

La misma rama conserva la implementación de Windows y selecciona las integraciones de Linux al compilar para ese sistema.

## Instalar

`./instalar.sh` pone los paquetes que falten con el gestor de la distribución (`pacman`, `apt`, `dnf` o `zypper`), compila Luna y la copia donde ya esté o, si no está, a `/usr/local`. Con `PREFIX=~/.local` la pone en tu carpeta personal. Si la distribución trae un Rust anterior al 1.96, usa el instalador oficial, que lo deja en `~/.cargo`. `./instalar.sh --ver` dice qué falta sin tocar nada.

La ventana admite Wayland y X11. Todo esto es opcional: si falta, no está la función correspondiente.

| Programa | Para qué |
| --- | --- |
| LocalSearch (antes, Tracker) | Buscar con índice |
| Poppler (`pdfinfo`, `pdftoppm`) | Vista previa y miniaturas de PDF |
| LibreOffice | Páginas de documentos, hojas de cálculo y presentaciones |
| `ffmpeg` y `ffprobe` | Miniaturas, datos y vista previa de vídeo |
| `mpv` | Escuchar un trozo de una canción |
| Letras Noto | Nombres en cualquier alfabeto y emojis |
| 7-Zip | Comprimidos 7z, rar, iso y otros |
| GnuPG | Cifrar y firmar |
| Avahi y GVFS | Equipos de la red y carpetas compartidas |
| `zenity` o `kdialog` | Elegir con qué programa se abre un archivo |
| `xdg-terminal-exec` | Ejecutar guiones en el terminal que uses |
| `zoxide` y `lazygit` | Ir a las carpetas de siempre y Git a toda ventana |

Solo para compilar: `cargo build -p luna`. Si ya está compilada, `packaging/linux/install.sh` es lo que la copia; con `--uninstall` la quita.

## Lo que ya funciona

- **Aplicaciones** («Abrir con…» y «Cambiar la predeterminada…»): se leen los `.desktop`, `mimeapps.list`, `mimeinfo.cache` y `globs2` de freedesktop, y el tipo se pregunta a `xdg-mime` con una tabla de extensiones como respaldo. El selector usa `zenity` o `kdialog` si están instalados.
- **Programas y guiones**: al abrir un archivo con permiso de ejecución, Luna lo ejecuta si es un programa (ELF), un guion con `#!` o un `.sh`, `.bash`, `.zsh` o `.fish`. Los guiones van en un terminal (`xdg-terminal-exec` o el primero que haya), que espera a que pulses Intro al acabar. Para editarlos, clic derecho › «Abrir con». Lo demás se abre con su aplicación aunque tenga el permiso: en los discos FAT y NTFS lo tienen todos los archivos.
- **Operaciones con privilegios**: un auxiliar (`luna --admin-helper`) se habla por una tubería de Unix privada bajo `XDG_RUNTIME_DIR` y se lanza con `pkexec`. Quien pide y quien atiende comprueban el proceso del otro (`SO_PEERCRED`).
- **Unidades**: la barra lateral muestra «Raíz», «Home» y los demás discos, también los que están sin montar; al pulsar uno, se monta y se abre. Los cifrados piden su contraseña. Se enumeran con `lsblk`, y montarlos, desbloquearlos y expulsarlos se le pide a UDisks2 por D-Bus, que decide si hace falta permiso.
- **Copiar y mover**: en Btrfs, XFS y otros discos que lo permiten, copiar dentro del mismo disco es instantáneo y no ocupa más. Se conservan los permisos, la fecha, los atributos extendidos, los huecos y los enlaces. Al mover a otro disco, el original se borra cuando la copia está entera y guardada.
- **Presentaciones y documentos**: se ven las páginas de `pptx`, `ppsx`, `potx` y sus variantes con macros, `ppt`, `pps` y `pot`, `odp`, `otp` y `fodp`, y `sxi` y `sti`, además de los de texto y las hojas de cálculo. LibreOffice los convierte a PDF la primera vez y Luna guarda el resultado, hasta 300 MB, en `~/.cache/luna-rs/office`.
- **Servidores de la red local** (Avahi/DNS-SD): `avahi-browse` para verlos y `avahi-publish-service` para anunciar el servicio SFTP de Luna.
- **Carpetas compartidas**: se montan con `gio mount` y se ven en `/run/user/<uid>/gvfs`; las rutas `\\servidor\recurso` se traducen a esa carpeta.
- **Caducidad de la papelera**: se lee la fecha de borrado de los `.trashinfo` (especificación freedesktop) y se vacía lo que cumple el plazo, también en los discos extraíbles.
- **Portapapeles de archivos**: en Wayland con `wl-clipboard-rs` y en X11 con propiedad de `CLIPBOARD` propia, para que cortar y copiar viajen en los formatos `x-special/gnome-copied-files`, `text/uri-list`, texto plano y `application/x-kde-cutselection`.
- **Explorador predeterminado**: en Ajustes › Comportamiento, cada usuario elige si Luna abre las carpetas. Se escribe `inode/directory` en su `mimeapps.list` y un servicio de D-Bus en `~/.local/share/dbus-1/services` para `org.freedesktop.FileManager1`, que usan los navegadores para «Mostrar en la carpeta». Si Luna no está instalada para todos, se añade también un `luna.desktop` del usuario. Al desmarcarlo se quita todo.
- **Una sola ventana**: lo que se abre desde fuera va a una pestaña de la última ventana usada, por un socket privado en `XDG_RUNTIME_DIR`. `luna` sin parámetros abre siempre una ventana nueva. En Wayland, Luna no puede ponerse delante por su cuenta: pide atención al compositor.
- **Avisos del sistema**: un hilo dormido espera a que el sistema avise, sin sondeos: las unidades, por `/proc/self/mounts` y lo que apunta udev al conectarlas; los archivos del tema, con inotify; y los colores del escritorio, con `gsettings monitor`.

## Búsqueda con índice

Al buscar, Luna le pregunta a LocalSearch, el índice que usa Nautilus, y a la vez recorre la carpeta. Lo que el índice ya sabe sale primero; el recorrido añade lo que él no tiene, así que los resultados son los mismos con índice o sin él. No hay que activar nada: el sistema lo arranca con la primera búsqueda.

- El índice cubre tu carpeta personal entera, menos las carpetas ocultas y los repositorios de Git. Para añadir otra, por ejemplo la de otro disco:

  ```sh
  localsearch index --add --recursive /mnt/datos
  ```

- La primera vez tarda un rato en leerlo todo. `localsearch status` dice cómo va.
- Las expresiones regulares y lo que no lleva palabras, como «2026», van siempre por el recorrido.

## Lo que queda

- **Arrastrar y soltar**: al soltar una carpeta en la sección Marcadores se añade un acceso. En Wayland, Luna intercambia archivos con otras aplicaciones mediante `text/uri-list`. Un explorador de destino puede mover o copiar los archivos y un editor puede abrirlos. En X11, Luna acepta archivos desde otras ventanas y permite arrastrarlos dentro de su propia ventana. El arrastre saliente mediante XDND está pendiente.

Las demás funciones que en Windows dependen del Shell (hoja de propiedades, menú contextual, iconos del sistema, ejecutar como administrador para un archivo concreto) no tienen equivalente en Linux y se ocultan.
