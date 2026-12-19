# Luna

Explorador de archivos para Linux escrito en C++ con Qt 6: una alternativa ligera a
Nautilus, pensada para el escritorio [Omarchy](https://omarchy.org) (usa los colores
de su tema y lanza las aplicaciones como él), pero que funciona en cualquier
escritorio. Lleva el nombre de Luna, en honor a mi gata siamesa, que es también su icono.

<img src="data/luna.svg" alt="Icono de Luna" width="96">

> **Rama `luna-rs`:** aquí está además el comienzo de la reescritura en Rust, pensada
> para Linux, Windows y macOS. Todavía hace mucho menos que el Luna de siempre, que
> sigue siendo el de `src/` y el que describe este documento. Ver
> [La reescritura en Rust](#la-reescritura-en-rust-rama-luna-rs).

![Luna mostrando fotos en la vista de iconos](docs/capturas/iconos.png)

| Lista detallada | Vista dividida |
|---|---|
| ![Lista detallada con tamaño, tipo, fecha, permisos y propietario](docs/capturas/detallada.png) | ![Dos paneles en la misma ventana](docs/capturas/dividida.png) |
| **Vista previa: la portada de un Word** | **Un comprimido como árbol, sin extraerlo** |
| ![Vista previa con la primera página de un documento de Word](docs/capturas/vista-previa.png) | ![Vista previa de un zip con sus carpetas en árbol](docs/capturas/comprimido.png) |
| **Menú Git en un repositorio** | **Comprimir y cifrar, como Kleopatra** |
| ![Botón derecho sobre un archivo modificado con el submenú Git](docs/capturas/git.png) | ![Diálogo de cifrar con contraseña o para claves públicas](docs/capturas/cifrar.png) |
| **Terminal integrado (F4)** | **Columnas** |
| ![Terminal abajo que sigue la carpeta, con git log](docs/capturas/terminal.png) | ![Vista de columnas](docs/capturas/columnas.png) |
| **Metadatos de una foto (EXIF y GPS)** | **Permisos** |
| ![Pestaña de metadatos en Propiedades](docs/capturas/metadatos.png) | ![Pestaña de permisos con casillas y valor octal](docs/capturas/permisos.png) |
| **Conectar a un servidor** | **Ajustes** |
| ![Diálogo de conexión SSH/SFTP, FTP, SMB y NFS](docs/capturas/conectar.png) | ![Ajustes](docs/capturas/ajustes.png) |

*Las capturas usan una carpeta personal de ejemplo (archivos, claves y repositorio
inventados) y el tema Cobalt2 de Omarchy.*

## Qué hace

- **Vistas:** iconos, compacta, lista, lista detallada, árbol y columnas; pestañas y
  vista dividida en la misma ventana.
- **Barra de ruta** al estilo de Nautilus, como botones o como texto editable.
- **Barra lateral** con lugares, marcadores (los mismos que GTK y Nautilus),
  dispositivos extraíbles (montar y expulsar) y red.
- **Archivos:** abrir con (respeta `mimeapps.list`), mover a / copiar a, copiar y
  mover con progreso y gestión de conflictos, papelera estándar, comprimir y
  extraer, enlaces, deshacer y rehacer.
- **Renombrar en lote** (F2 con varios): buscar y reemplazar (también con
  expresiones regulares), plantilla con numeración y fecha (`Viaje {n}`,
  `{fecha} {nombre}`), añadir texto o cambiar mayúsculas, con vista previa y
  los conflictos en rojo antes de tocar nada. Se puede deshacer.
- **Etiquetas de color** (clic derecho → *Etiqueta*): siete colores del tema;
  cada uno usado aparece en la barra lateral (*Etiquetas*) y lista lo que lo lleva.
- **Agrupar la vista de iconos** por tipo o por fecha (*Hoy*, *Ayer*, *Esta
  semana*, *Este mes*, *Este año*, y por años), desde el clic derecho o *Ajustes*.
- **Buscar duplicados** en una carpeta (por tamaño y contenido, BLAKE2b): marca
  todas las copias menos la más antigua y las manda a la papelera.
- **Comparar los dos paneles** de la vista dividida, con subcarpetas: lo que
  falta en cada lado, lo más nuevo y lo distinto, y copiar o sincronizar los
  dos (nunca borra).
- **Acciones propias** en el menú contextual: los scripts ejecutables de
  `~/.config/luna/acciones`, filtrados por tipo (`# Tipos: audio/*`).
- **Selector de archivos del sistema:** con *Ajustes → Comportamiento*, los
  diálogos «Abrir» y «Guardar» de las demás apps (portal del escritorio) son
  Luna, como hace Files con folio-chooser.
- **Papelera con caducidad:** vaciar sola lo que lleve más de 7, 30, 60 o 90 días.
- **Cifrar** como Kleopatra (GnuPG): «Comprimir y cifrar…» con una contraseña
  (AES-256) o para las claves públicas de otras personas, firmando con la tuya;
  `archivo.gpg`, `carpeta.tar.gpg`. Doble clic o «Descifrar aquí» lo abre.
- **Vista previa** con la barra espaciadora: fotos, páginas de PDF, texto,
  Markdown con formato, documentos de Word/Excel/PowerPoint/LibreOffice desde
  la portada (LibreOffice, guardado en caché), un fotograma o la carátula de
  vídeos y canciones con sus datos (de las canciones suenan 30 segundos de la
  mitad, con P para pausar); ← / → recorren la carpeta. Los comprimidos
  se ven como árbol con todas sus carpetas, y un doble clic abre un archivo de
  dentro sin extraer el resto.
- **Ir a una carpeta** (Ctrl + P) escribiendo trozos de su ruta, con las carpetas
  frecuentes de zoxide y tus marcadores; Luna le cuenta a zoxide dónde vas.
- **Buscar** por nombre o dentro de los archivos (ripgrep, a prioridad mínima),
  y filtrar por fecha de modificación y tamaño.
- **git:** en un repositorio, los nombres se colorean (modificado, nuevo,
  conflicto) y la barra de abajo muestra la rama y los cambios. El botón derecho
  tiene un menú «Git» según el estado: ver cambios, añadir o quitar del índice,
  restaurar, historial (y volver a una versión), blame, ignorar, confirmar,
  pull/push, ramas y stash.
- **Imágenes:** girar, reducir tamaño y convertir a JPG/PNG/WebP (ImageMagick).
- **Terminal integrado** abajo (F4) que sigue la carpeta; un clic en un archivo
  escribe su nombre y arrastrar archivos escribe sus rutas.
- **Omarchy:** sigue el tema en vivo, abre archivos en otro escritorio (clic
  derecho → *Abrir en el escritorio*) y navega atrás/adelante deslizando dos
  dedos en horizontal, como el navegador.
- **Barra de abajo:** resolución y duración de vídeos, tasa de bits y duración de
  canciones, y entre qué fechas se hicieron las fotos seleccionadas (EXIF).
- **Miniaturas** de fotos, vídeos, PDF, libros EPUB, cómics (CBZ, CBR) y tipos
  de letra.
- **Propiedades:** permisos (casillas, octal, bits especiales, recursivo) y
  metadatos de audio y vídeo (FFmpeg) y de fotos, con EXIF y GPS (exiv2).
- **Conectar a un servidor:** SFTP/SSH, FTP, FTPS, SMB y NFS a través de GVFS. Los
  servidores SFTP de la red aparecen solos en *Red*, también el móvil con
  [Luna Android](https://github.com/julssvanderhaack/luna-android) (avahi).
- **Carpetas de root:** en una carpeta que no puedes leer, *Abrir como
  administrador* pide la contraseña (polkit) y la abre como Nautilus, por
  `admin://` de GVFS. Dentro se puede copiar hacia fuera y hacia dentro,
  renombrar, crear y eliminar; los archivos se abren como copia de solo lectura.
  También `luna admin:///etc` o escribirlo en la barra de ruta.
- **Tus apps:** reproducir carpetas en Sonata y ver qué ocupa espacio con
  julss.disk, cuando están instalados.
- **Rápido y ligero:** listado en hilos aparte, búsqueda recursiva a prioridad
  mínima con `getdents64`, miniaturas en la caché compartida de freedesktop (las
  mismas que usa Nautilus) con vista previa EXIF al instante. No consume CPU en
  reposo.
- **Muy configurable:** barra superior (solo iconos, iconos y texto, o agrupados),
  tamaños, columnas, comportamiento al abrir… en *Ajustes*.
- **Iconos Yaru incluidos:** Luna trae los iconos Yaru de Ubuntu con todas sus
  variantes de color, claras y oscuras (Yaru, Yaru-blue, Yaru-purple-dark…).
  Se eligen en *Ajustes → Apariencia → Tema de iconos GTK* aunque el sistema no
  los tenga, y solo cambian los iconos de Luna, no los del escritorio.
- **Aspecto como Files de Omarchy (opcional):** iconos de líneas, tarjetas con
  miniatura o las primeras líneas de cada archivo, y la tipografía de Omarchy,
  en *Ajustes → Apariencia* (estilo de iconos, tipografía, separación entre
  módulos).
- **Idiomas:** español e inglés (EE. UU.). Sigue el idioma del sistema y se puede
  cambiar en *Ajustes → Apariencia → Idioma*. Ver [Traducir Luna](#traducir-luna).

## Instalar desde el zip

El zip de cada [versión](https://github.com/julssvanderhaack/luna/releases) trae el
ejecutable ya compilado para x86-64. Está enlazado con las bibliotecas del sistema,
así que necesitas versiones al menos tan recientes como aquellas con las que se
compiló (**Qt 6.12**, exiv2 0.28, poppler 26): en la práctica, Omarchy o cualquier
distribución basada en Arch al día.

```sh
sudo pacman -S --needed qt6-base qt6-svg exiv2 poppler-qt6 libarchive libvterm ffmpeg libpipewire
# opcionales: miniaturas de vídeo, servidores remotos, comprimir/extraer,
# buscar dentro de archivos, imágenes, servidores de la red, Ctrl + P,
# portadas de documentos de Office, cifrar y git
sudo pacman -S --needed ffmpegthumbnailer gvfs gvfs-smb 7zip ripgrep imagemagick avahi zoxide libreoffice-fresh gnupg git
unzip luna-1.5.1-linux-x86_64.zip
cd luna-1.5.1-linux-x86_64
./install.sh            # en ~/.local (sin sudo)
# sudo ./install.sh --system   # para todos los usuarios, en /usr/local
```

`./install.sh --uninstall` (o `sudo ./install.sh --system --uninstall`) lo quita.

Luna no se pone como explorador predeterminado al instalarlo. Para hacerlo:

```sh
xdg-mime default luna.desktop inode/directory
```

En otras distribuciones, o si el ejecutable se queja de alguna biblioteca, compílalo.

## Compilar

Necesitas un compilador con C++17, CMake ≥ 3.20, Qt 6 (Widgets, Svg),
FFmpeg, exiv2, poppler-qt6 y libarchive.

```sh
# Arch: sudo pacman -S --needed base-devel cmake qt6-base qt6-svg exiv2 poppler-qt6 libarchive libvterm ffmpeg libpipewire
# opcionales: libvterm (terminal integrado), libpipewire (escuchar canciones en la vista previa)
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build -j"$(nproc)"
cmake --install build --prefix ~/.local
```

Por defecto se optimiza para el procesador de la máquina que compila
(`-march=native`); `-DLUNA_NATIVE=OFF` genera un ejecutable para cualquier x86-64.

## Pruebas

```sh
cmake -S . -B build-test -DLUNA_TESTS=ON
cmake --build build-test -j"$(nproc)"
ctest --test-dir build-test --output-on-failure
```

Las pruebas (`tests/`, con QtTest) cubren copiar, mover, borrar y la papelera
(enlaces que no se siguen, permisos setuid/setgid que no se copian), leer
comprimidos, la carpeta privada de los archivos abiertos desde ellos, que las
contraseñas no queden en las direcciones recientes, el listado de carpetas,
cifrar y descifrar con gpg, el entrecomillado del terminal y que la traducción
esté completa. Cada una corre con su propio `HOME` vacío dentro de la carpeta de
compilación: no tocan tu configuración, tu papelera ni tus claves.

`-DLUNA_SANITIZE=ON` compila con AddressSanitizer y UBSan. El
[CI](.github/workflows/ci.yml) pasa las pruebas en Arch de las dos formas en
cada `push`.

`-DLUNA_TEST_HOOKS=ON` mete en el ejecutable los ganchos `LUNA_*` (capturas,
recorrido de la interfaz, pruebas de arrastrar, git y gpg) que se usan para
desarrollar; el ejecutable normal no los lleva.

## Traducir Luna

Los textos se escriben en español en el código, marcados con `i18n("…")` (o
`I18N_NOOP("…")` en listas de `const char *`). Cada idioma es un fichero de
Qt Linguist en `i18n/luna_<código>.ts` que va dentro del ejecutable; no hace
falta `qt6-tools` para compilar.

```sh
i18n/update.py        # recoge los textos nuevos en todos los .ts
i18n/update.py fr     # empieza i18n/luna_fr.ts
```

Traduce el `.ts` (con Qt Linguist o un editor de texto), añádelo a
`data/luna.qrc` y recompila. Con el idioma del sistema en uno que Luna no tiene,
se usa el inglés. Los diálogos propios de Qt (botones estándar, menú de los
campos de texto) salen de `qt6-translations`.

## Atajos de teclado

| Tecla | Acción |
|---|---|
| Alt + ← / → / ↑, Retroceso | Atrás / adelante / carpeta superior |
| Ctrl + L | Escribir una ruta |
| Ctrl + P | Ir a una carpeta (zoxide y marcadores) |
| Ctrl + F o empezar a escribir | Filtrar (Intro busca en subcarpetas) |
| Ctrl + T / Ctrl + W, Ctrl + Tab | Pestañas |
| F3 / F6 | Vista dividida / cambiar de panel |
| F9 | Barra lateral |
| Ctrl + 1 … 6 | Iconos, compacta, lista, detallada, árbol, columnas |
| Ctrl + rueda, Ctrl + / − | Tamaño de los iconos |
| Ctrl + H | Mostrar archivos ocultos |
| F2 | Renombrar (en lote si hay varios) |
| Supr / Mayús + Supr | Papelera / eliminar definitivamente |
| Ctrl + C / X / V | Copiar / cortar / pegar |
| Ctrl + Z / Ctrl + Mayús + Z | Deshacer / rehacer |
| Ctrl + Mayús + N | Nueva carpeta |
| Alt + Intro | Propiedades |
| Espacio | Vista previa (← / → anterior y siguiente, Intro abrir) |
| F4 / Mayús + F4 | Terminal integrado / terminal aparte |
| Dos dedos a los lados | Atrás / adelante |
| Ctrl + D | Añadir a marcadores |
| Ctrl + , | Ajustes |

Los ajustes se guardan en `~/.config/luna/luna.conf`.

## La reescritura en Rust (rama `luna-rs`)

Un Luna nuevo, escrito en Rust y sin código inseguro propio (`unsafe_code = "forbid"`),
que parte de [docs/REQUISITOS-RUST.md](docs/REQUISITOS-RUST.md). El programa se llama
`luna-rs` y guarda sus ajustes aparte (`~/.config/luna-rs/luna.conf`), así que convive
con el Luna instalado. Está en desarrollo: **no lo uses todavía para trabajar.**

```sh
cargo run                 # abre luna-rs en la carpeta personal
cargo run -- ~/Descargas  # o en la que le digas
cargo test                # 727 pruebas
```

En Linux hacen falta las bibliotecas habituales de una ventana winit/glow (Wayland o
X11, libxkbcommon y OpenGL).

**Qué hay:** la ventana de Luna 1.5.1 (cabecera con el menú, barra de ruta, barra
lateral con lugares, marcadores y dispositivos, barra de estado), las vistas de iconos,
lista y lista detallada, ordenar, filtrar por nombre, archivos ocultos, seleccionar
varios (Ctrl, Mayús, teclado), abrir, renombrar (F2), carpeta nueva, copiar, cortar y
pegar con progreso y preguntando en los conflictos, mover a la papelera, eliminar
definitivamente, deshacer y rehacer, la carpeta se actualiza sola cuando cambia, español e inglés, y 56 temas: los de Julio (Indra claro y oscuro, CWP), los
libres de siempre (Catppuccin, Nord, Tokyo Night, Gruvbox, Dracula, Solarized…) y las
paletas de Omarchy, además de seguir el tema del sistema. Los iconos salen del tema de
iconos del escritorio y, si falta alguno, de los Yaru incluidos.

**Qué falta:** casi todo lo demás de «Qué hace». Arrastrar hacia otros programas en Windows y macOS
(en Wayland ya se puede en los dos sentidos), pestañas,
vista dividida, terminal, vista previa, servidores, buscar, Recientes y Destacados, las
vistas compacta, de árbol y de columnas, y la ventana de ajustes.
Lo que ya se ve en la ventana pero aún no funciona aparece atenuado o avisa de ello.

**Dónde se ha probado:** solo en Linux (NixOS, Wayland). En Windows y macOS no se ha
compilado ni ejecutado todavía. Las pruebas cubren la lógica (listar, ordenar, formatos,
ajustes, temas, iconos, nombres) y, sin pantalla, la ventana manejada con clics y teclas
(seleccionar, renombrar, carpeta nueva, vigilar la carpeta, copiar y pegar, conflictos).

| Carpeta | Qué contiene |
|---|---|
| `crates/luna-core` | Listar, ordenar, filtrar, formatos, ajustes y temas. No sabe nada de ventanas ni del sistema. |
| `crates/luna-platform` | Lo que se pide al sistema: carpetas del usuario, volúmenes, papelera, abrir archivos. |
| `crates/luna-dnd` | Arrastrar archivos desde y hacia otros programas (Wayland). El único con `unsafe`. |
| `crates/luna-media` | Miniaturas, metadatos de imagen, audio y vídeo, y los datos de la vista previa. Sin ventana. |
| `crates/luna-ui` | La ventana (egui). |
| `crates/luna` | El ejecutable `luna-rs`. |

Lo que falta para igualar a Luna 1.5.1, punto por punto y en el orden en que se hará,
está en [docs/TODO.md](docs/TODO.md). El estado al detalle, las decisiones tomadas y en qué no coinciden los requisitos con
Luna 1.5.1 están en [docs/RUST-PLAN.md](docs/RUST-PLAN.md) (en inglés).

## Especificación

[docs/ESPECIFICACION.md](docs/ESPECIFICACION.md) recoge los requisitos y el comportamiento de
esta versión, como plantilla para una futura reescritura.

## Licencia

[GPL-3.0](LICENSE).

Los iconos Yaru de `data/icons` son del proyecto [Yaru](https://github.com/ubuntu/yaru)
(equipo de Yaru y comunidad de Ubuntu), con licencia
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/); ver
[data/icons/README.md](data/icons/README.md).

Muchos de los dibujos del estilo de iconos «Líneas, como Files de Omarchy» son de
[Folio](https://github.com/omacom/folio), © 2026 David Heinemeier Hansson, con
licencia MIT (aviso completo en `src/lineicons.cpp` y, en la versión en Rust, en
`crates/luna-ui/src/lineicons.rs`).

Parte de los temas de la versión en Rust se generan a partir de los esquemas base16 de
[tinted-theming](https://github.com/tinted-theming/schemes), con licencia MIT.
