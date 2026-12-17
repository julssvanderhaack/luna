# Luna 1.4 — Requisitos y especificación

Este documento describe **qué hace Luna 1.4 y con qué reglas**, para usarlo como
plantilla al reescribir Luna desde cero. Describe el comportamiento, no la
implementación: una versión nueva puede cambiar de lenguaje, de toolkit o de
arquitectura y seguir cumpliendo todo lo de aquí.

Cómo leerlo:

- Cada requisito tiene un identificador (`NAV-03`, `OPS-07`…) para poder decir
  en la versión nueva «se mantiene», «cambia» o «se quita».
- **Debe** = imprescindible; **Debería** = muy deseable; **Puede** = opcional.
- Las §17 (lecciones aprendidas) y §18 (propuestas para la versión nueva) no
  describen Luna 1.4: son el material para decidir la siguiente.

Estado de referencia: Luna 1.4.0 + commits posteriores en `main` (desplegables
con scroll, líneas entre bandas). Unas 14 300 líneas de C++ en `src/`,
15 pruebas automáticas.

---

## 1. Visión

Luna es un explorador de archivos para Linux, alternativa ligera a Nautilus,
pensado para el escritorio **Omarchy** (Hyprland) pero usable en cualquier
escritorio. Lleva el nombre y la cara de la gata siamesa de su autor.

Principios que deben conservarse:

| ID | Principio |
|---|---|
| VIS-01 | **Rápido y ligero.** 0 % de CPU y ningún despertar en reposo. Nada de sondeos periódicos: todo va por eventos (inotify, señales). |
| VIS-02 | **La interfaz nunca se bloquea.** Listar, buscar, copiar, miniaturas, git, montar y metadatos van fuera del hilo de la interfaz. |
| VIS-03 | **Compatible con el ecosistema freedesktop/GNOME:** misma papelera, mismos marcadores, misma caché de miniaturas, mismas asociaciones (`mimeapps.list`) y mismo portapapeles que Nautilus. |
| VIS-04 | **Parte de la familia de aplicaciones del autor** (Cid, SkyTermX, Sonata…): mismo aire visual (§14) y mismo idioma de base. |
| VIS-05 | **En español primero, traducible.** Los textos se escriben en español en el código; el inglés (EE. UU.) es la primera traducción. |
| VIS-06 | **Degradación elegante:** las dependencias opcionales que falten esconden su función, nunca rompen el arranque. |
| VIS-07 | **Seguro por defecto:** contraseñas nunca en la línea de órdenes ni en el historial; root solo a través de polkit; copias que no heredan permisos peligrosos. |
| VIS-08 | **Muy configurable, con buenos valores por defecto.** Cada ajuste se aplica al momento, sin botón «Aceptar». |

## 2. Plataforma y dependencias

| ID | Requisito |
|---|---|
| PLA-01 | Linux x86-64. Objetivo principal: Arch/Omarchy al día, sesión Wayland con Hyprland. Debe funcionar en X11 y en otros escritorios. |
| PLA-02 | Ventanas en mosaico: debe funcionar bien a media pantalla (636 px de ancho en 1280) y a un cuarto. El tamaño mínimo de la ventana nunca debe depender del contenido (§15, PER-07). |
| PLA-03 | Pantalla del portátil del autor: 1280×800 a escala 1. Debe verse bien sin escalado fraccionario. |

Implementación de la 1.4 (orientativa): C++17, Qt 6.12 Widgets + Svg, CMake ≥ 3.20.

**Dependencias obligatorias:** Qt6 Widgets/Svg, FFmpeg (libavformat, libavcodec, libavutil),
exiv2, poppler-qt6, libarchive, GIO (gio-2.0).

**Opcionales al compilar:** libvterm (terminal integrado), libswresample + libpipewire
(escuchar canciones en la vista previa).

**Opcionales al ejecutar** (se detectan; sin ellas la función no aparece):

| Programa | Para |
|---|---|
| gvfs, gvfs-smb (`gio`, gvfsd-fuse) | Servidores remotos, `admin://` |
| ffmpegthumbnailer | Miniaturas de vídeo y carátulas |
| 7zip | Comprimir/extraer .7z y .rar |
| ripgrep (`rg`) | Buscar dentro de los archivos |
| imagemagick (`magick`) | Girar, reducir, convertir imágenes |
| avahi (`avahi-browse`) | Servidores SFTP de la red |
| zoxide | Carpetas frecuentes en «Ir a una carpeta» |
| libreoffice (`soffice`) | Portada de documentos de Office |
| gnupg (`gpg`) | Cifrar y descifrar |
| git | Estado y menú Git |
| uwsm-app / gtk-launch | Lanzar aplicaciones como Omarchy |
| xdg-terminal-exec | Terminal aparte |
| hyprctl | «Abrir en el escritorio…» |
| Sonata, julss.disk | Integraciones con las apps del autor |

---

## 3. Ventana principal

Estructura de arriba abajo, de borde a borde, con una línea de 1 px entre bandas (§14):

1. **Cabecera:** botón del logo «Luna ▾», navegación, barra de ruta y búsqueda, en orden configurable.
2. **Fila de pestañas:** solo si hay dos o más.
3. **Zona central:** barra lateral y contenido (uno o dos paneles); debajo, opcionalmente, el terminal.
4. **Lista de trabajos en curso:** copias y operaciones largas con barra de progreso y botón cancelar.
5. **Barra de estado:**
   - a la izquierda, siempre los botones de barra lateral, vista dividida, modo de vista y terminal;
   - a la derecha, el mensaje de estado: elementos, espacio libre, rama git, fecha de la selección…

| ID | Requisito |
|---|---|
| WIN-01 | **Cabecera configurable** (Ajustes → Barra superior). Elementos: `menu` (logo), `back`, `forward`, `up`, `path`, `search`. `"|"` separa grupos; `-x` oculta un elemento sin perder su sitio; `path` y `menu` siempre visibles. Orden por defecto: `menu | back forward up | path | search`. Clic derecho en la cabecera abre su menú de personalización. |
| WIN-02 | Estilo de la cabecera: solo iconos / iconos y texto / iconos agrupados en una pastilla. Tamaño de iconos: pequeño, mediano, grande. |
| WIN-03 | Los botones de barra lateral, vista dividida, modo de vista y terminal viven **siempre** abajo a la izquierda, nunca en la cabecera (decisión del autor). |
| WIN-04 | **Pestañas** en forma de chip; la actual en color de acento, con la × solo en ella. Se pueden mover. Ctrl+T/Ctrl+W, Ctrl+Tab y Ctrl+Mayús+Tab, Ctrl+RePág/AvPág. Clic central en carpeta → pestaña nueva (configurable). |
| WIN-05 | **Vista dividida** (F3): dos paneles como tarjetas con borde; el activo con borde de acento. F6 cambia de panel. Cada panel tiene su título fino (nombre y ruta). Arrastrar entre paneles copia o mueve (OPS-10). |
| WIN-06 | **Ventanas estrechas:** por debajo de 560 px se esconden Adelante y Dividir y el logo queda solo como icono. Por debajo de 720 px la barra lateral se esconde solo si el ajuste «Ocultarla cuando la ventana es estrecha» está activo (por defecto, **no**); F9 la muestra igualmente mientras siga estrecha. |
| WIN-07 | **Varias ventanas** (Ctrl+N; acción «Ventana nueva» del .desktop). Ctrl+Q cierra todas. |
| WIN-08 | **Sesión:** al cerrar se recuerdan las pestañas abiertas («Recordar las pestañas al cerrar», por defecto sí); `startSplit` abre en vista dividida. |
| WIN-09 | Cerrar una ventana nunca debe fallar aunque haya procesos hijos en marcha (git, lsblk, montajes): se cortan antes de destruir nada. |

## 4. Navegación

| ID | Requisito |
|---|---|
| NAV-01 | Atrás, adelante y subir (Alt+←/→/↑, Retroceso); Alt+Inicio lleva a la carpeta personal; F5 o Ctrl+R actualizan. Historial por panel. |
| NAV-02 | **Gestos:** deslizar dos dedos en horizontal = atrás/adelante, como el navegador. Botones laterales del ratón (Back/Forward) también. |
| NAV-03 | **Barra de ruta** en la cabecera; sigue al panel activo. Dos modos: migas (botones) o texto editable (ajuste). Ctrl+L pasa a texto. El texto completa rutas y acepta `sftp://`, `smb://`, `ftp://`, `admin:///…`. |
| NAV-04 | Si la ruta no cabe, **se oculta el principio**: «… / b / c»; la carpeta actual siempre se ve. Último recurso: elidir el nombre por la izquierda. Las migas nunca deciden el ancho de la barra. |
| NAV-05 | Clic derecho en una miga → menú de esa carpeta. Botón de conectar con un servidor en la barra de ruta. |
| NAV-06 | **Ir a una carpeta** (Ctrl+P): trozos de ruta en cualquier orden; fuentes: zoxide (`query --list --score`), marcadores GTK, subcarpetas de la carpeta personal y de los marcadores. El nombre exacto de carpeta gana. Cada visita se cuenta a zoxide (`zoxide add`, en segundo plano y a baja prioridad). |
| NAV-07 | **Línea de órdenes:** `luna [ruta|uri]…`. Cada ruta abre una pestaña; `sftp://…`, `smb://…` se conectan al abrir la ventana; `admin:///etc` abre como administrador. El .desktop usa `Exec=luna %U` y `MimeType=inode/directory`. |

## 5. Vistas

| ID | Requisito |
|---|---|
| VIE-01 | Seis modos (Ctrl+1…6): **iconos, compacta, lista, lista detallada, árbol, columnas**. Comparten selección al cambiar de modo. |
| VIE-02 | Zoom con Ctrl+rueda y Ctrl+/−: 6 tamaños de icono y 4 de lista, por separado. |
| VIE-03 | **Lista detallada:** nombre, tamaño, tipo, fecha de modificación, permisos y propietario. Si el nombre baja de 200 px, se esconden en orden propietario, permisos, tipo, fecha y tamaño. |
| VIE-04 | Orden por cualquier columna, ascendente o descendente; carpetas primero (ajuste). Orden natural de los números (`archivo2` antes que `archivo10`) según el idioma. |
| VIE-05 | Tamaño de carpeta = número de elementos (ajuste). Unidades decimales (kB) o binarias (KiB). Fechas relativas («hoy, ayer»), locales o ISO. |
| VIE-06 | Archivos ocultos con Ctrl+H (ajuste global). |
| VIE-07 | **Árbol:** doble clic en una carpeta la despliega (Intro entra). Flechas finas propias, sin líneas guía, como Nautilus. |
| VIE-08 | **Emblemas:** enlace simbólico; carpeta sin permiso de lectura con una X roja (como Nautilus). |
| VIE-09 | **Colores git** en los nombres: modificado, nuevo, en conflicto, ignorado (§11). |
| VIE-10 | Desplazamiento suave: animación de 180 ms por paso de rueda; touchpad 1:1 con el dedo multiplicado por la velocidad. Velocidades de rueda y touchpad del 25 % al 500 % (por defecto 100 % y 250 %). |
| VIE-11 | Seleccionar todo (Ctrl+A), invertir selección (Ctrl+Mayús+I), copiar ruta (Ctrl+Mayús+C). |
| VIE-12 | Un clic o doble clic para abrir (ajuste). |

## 6. Barra lateral

| ID | Requisito |
|---|---|
| SID-01 | Secciones (cada una se puede ocultar): **Lugares** (carpeta personal, Documentos, Descargas, Música, Imágenes, Vídeos, Recientes, Destacados, Papelera), **Marcadores** (`~/.config/gtk-3.0/bookmarks`, compartidos con Nautilus), **Dispositivos** (sistema de archivos con barra de uso, discos extraíbles: montar y expulsar) y **Red** (servidores conectados, descubiertos y «Conectar a un servidor…»). |
| SID-02 | A la derecha por defecto (preferencia del autor); también a la izquierda. F9 la muestra u oculta. |
| SID-03 | Iconos simbólicos del tema teñidos con el color del texto, con glifos de respaldo. Tamaño de icono y de texto y espaciado (compacto/normal/amplio) configurables. |
| SID-04 | Los dispositivos se leen con `lsblk` en segundo plano. Montar con `udisksctl mount`; el botón de expulsar desmonta y apaga el disco (`udisksctl power-off`); los servidores remotos se desconectan con GVFS. |
| SID-05 | Arrastrar archivos a un lugar los copia o mueve allí; arrastrar una carpeta a Marcadores la añade; los marcadores se reordenan arrastrándolos. Ctrl+D añade la carpeta actual. |

## 7. Operaciones con archivos

| ID | Requisito |
|---|---|
| OPS-01 | **Copiar/mover** en un hilo, con progreso (archivos y bytes), cancelable, en la lista de trabajos. El total se cuenta antes de empezar. |
| OPS-02 | **Conflictos:** Reemplazar / Omitir / Mantener ambos, con «aplicar a todos». |
| OPS-03 | La copia **no sigue enlaces simbólicos** (los copia como enlaces), quita setuid/setgid y abre el destino con `O_EXCL|O_NOFOLLOW`. Conserva fechas. |
| OPS-04 | **Papelera** según la especificación freedesktop (`~/.local/share/Trash` y `.Trash-UID` de cada disco): mover, restaurar, vaciar, eliminar definitivamente. Supr = papelera; Mayús+Supr = eliminar, siempre con confirmación (configurable). |
| OPS-05 | **Deshacer/rehacer** (Ctrl+Z, Ctrl+Mayús+Z, Ctrl+Y): copiar, mover, renombrar, papelera, crear. |
| OPS-06 | **Renombrar** con F2; varios seleccionados → **renombrar en lote** con un patrón donde `#` es el número («Archivo #»); se conserva la extensión y se informa de los que fallen. |
| OPS-07 | Nueva carpeta (Ctrl+Mayús+N), nuevo archivo vacío, crear enlace. |
| OPS-08 | **Portapapeles** compatible con Nautilus: `x-special/gnome-copied-files` + `text/uri-list`; cortar/copiar/pegar entre aplicaciones. |
| OPS-09 | Mover a… / Copiar a… (selector de carpeta). |
| OPS-10 | **Arrastrar y soltar:** en el mismo disco se mueve y entre discos se copia; Mayús obliga a mover, Ctrl a copiar y Ctrl+Mayús crea un enlace. Funciona en las seis vistas y entre paneles. En la vista de iconos, soltar sobre sí mismo no recoloca nada. |
| OPS-11 | **Destacar** (favoritos) y la sección «Destacados». |
| OPS-12 | Propiedades (Alt+Intro), ver §10. |

## 8. Abrir y lanzar

| ID | Requisito |
|---|---|
| OPN-01 | Abrir con la aplicación por defecto según `mimeapps.list`. Lanzar como Omarchy: `uwsm-app -- id.desktop archivos`, o `gtk-launch` si no hay uwsm. |
| OPN-02 | «Abrir con…»: lista de aplicaciones del tipo y elegir otra. |
| OPN-03 | **Ejecutables y scripts:** preguntar / abrir como texto / ejecutar (ajuste). |
| OPN-04 | **«Abrir en el escritorio…»** (Hyprland): submenú con los escritorios existentes y uno nuevo; lanza la aplicación allí sin cambiar de escritorio. |
| OPN-05 | Abrir en pestaña nueva, en el otro panel, abrir la carpeta que lo contiene, abrir terminal aquí (Mayús+F4, `xdg-terminal-exec` por defecto, configurable). |
| OPN-06 | Integraciones: «Reproducir en Sonata» (`--play`) en carpetas y audio; «Ver qué ocupa espacio» abre julss.disk. Solo si están instalados. |

## 9. Buscar, filtrar y vista previa

| ID | Requisito |
|---|---|
| SRC-01 | **Escribir filtra** la carpeta (o salta al nombre, según el ajuste). Ctrl+F abre la barra de filtro; Intro busca en subcarpetas. |
| SRC-02 | **Búsqueda recursiva** propia (recorrido en anchura con `getdents64`), en un hilo a prioridad mínima (nice 19, E/S idle), comparando bytes y sin distinguir tildes. Es unas 6 veces más ligera que `find`. |
| SRC-03 | **Buscar dentro de los archivos** con ripgrep, en el mismo hilo. |
| SRC-04 | Filtros por fecha de modificación y por tamaño. |
| PRV-01 | **Vista previa con Espacio:** ventana flotante; ←/→ recorren la carpeta; Intro abre; Esc cierra. Carga en un grupo de hilos con identificador de petición (las respuestas viejas se descartan). |
| PRV-02 | Tipos: imágenes; PDF (página); texto; Markdown con formato; Office/LibreOffice (miniatura incrustada y, si no, portada convertida con `soffice --headless` con su propio perfil, en serie, cacheada en `~/.cache/luna/office`, 300 MB); vídeo (fotograma y datos); audio (carátula y datos). |
| PRV-03 | **Canciones:** suenan 30 s de la mitad con entrada y salida suaves; P pausa. Decodificador FFmpeg → búfer circular → PipeWire. Debe gastar alrededor del 1 % de CPU y nunca bloquear al cerrar (archivos lentos por SFTP). |
| PRV-04 | **Comprimidos** como árbol completo sin extraer (libarchive; 7z como respaldo). Doble clic en un archivo de dentro lo extrae **solo a él** a una carpeta privada (`~/.cache/luna/members/XXXXXX`, 0700, se limpia pasado un día) y lo abre. |
| THU-01 | **Miniaturas** en la caché freedesktop compartida (`~/.cache/thumbnails`, las mismas que Nautilus), validadas por `Thumb::MTime` (leyendo el PNG directamente). Primero la miniatura EXIF incrustada, al instante. |
| THU-02 | Generadores: Qt para imágenes, poppler para PDF, ffmpegthumbnailer para vídeo y carátulas. Las de Office solo desde la miniatura incrustada o el PDF ya cacheado (nunca lanzan soffice). |
| THU-03 | Tres hilos a nice 10. Se saltan las que llevan más de 2,5 s sin pintarse. Se entregan antes de escribirse a disco. Caché en memoria de 96 MB. Tamaño máximo de imagen configurable (50 MB). Tras una tanda se devuelve la memoria al sistema. |
| THU-04 | Segunda visita a una carpeta con miniaturas: no se vuelve a decodificar nada (prueba automática). |

## 10. Propiedades

| ID | Requisito |
|---|---|
| PRO-01 | **General:** nombre, tipo, tamaño, ubicación, destino del enlace, ubicación original (si está en la papelera), fechas de creación y modificación. |
| PRO-02 | **Permisos:** casillas lectura/escritura/ejecución, valor octal editable, bits especiales (setuid, setgid, sticky), propietario y grupo, aplicar recursivamente. |
| PRO-03 | **Metadatos** de audio y vídeo leídos con FFmpeg: etiquetas (título, artista, álbum, pista «3 de 12», año, género, compositor); vídeo (códec y perfil, resolución, aspecto, fps, profundidad, HDR10/HLG/Dolby Vision); audio por pista (canales, frecuencia, tasa, profundidad, idioma); subtítulos. Las carátulas no cuentan como vídeo. |
| PRO-04 | **Fotos:** formato, dimensiones, fotogramas si es animada; EXIF (cámara, objetivo, fecha, exposición, apertura, focal y su equivalente en 35 mm, flash, balance, orientación) y GPS (exiv2). |

## 11. Funciones avanzadas

### Comprimir y cifrar

| ID | Requisito |
|---|---|
| ARC-01 | **Comprimir…** a `.zip`, `.tar.gz`, `.tar.xz`, `.tar.zst` o `.7z`. **Extraer aquí** reconoce `.tar.*`, `.tgz`, `.zip`, `.7z`, `.rar` y `.tar`. |
| GPG-01 | **Comprimir y cifrar…** como Kleopatra: con contraseña (AES-256) o para las claves públicas de otras personas, firmando con la tuya. Salida `archivo.gpg`, `carpeta.tar.gpg`. |
| GPG-02 | La contraseña viaja por un descriptor (`--passphrase-fd`), **nunca** por argumentos. Las claves privadas piden la contraseña con el pinentry gráfico. |
| GPG-03 | **Descifrar aquí** o doble clic en un `.gpg`. Si dentro hay una carpeta con el mismo nombre, se desanida. Mensajes claros: contraseña incorrecta, no tienes la clave, firmado con una clave desconocida. |
| GPG-04 | Crear tu par de claves e importar claves públicas desde el diálogo. |

### Git

| ID | Requisito |
|---|---|
| GIT-01 | En un repositorio: `git status --porcelain=v1 -z -b` (con `LC_ALL=C` y `GIT_OPTIONAL_LOCKS=0`), refrescado al cambiar `.git/index` o `HEAD`. Colores en los nombres y rama + resumen en la barra de estado. |
| GIT-02 | Submenú **Git** según el estado de la selección: ver cambios, añadir o quitar del índice, restaurar, historial (y volver a una versión), blame, ignorar, confirmar, pull/push/fetch (solo con remotos), ramas y stash. Fuera de un repositorio: «Crear repositorio git aquí». |

### Imágenes

| ID | Requisito |
|---|---|
| IMG-01 | Girar (en el sitio), reducir tamaño y convertir a JPG/PNG/WebP (en copias), con ImageMagick, en una cola secuencial. |

### Servidores remotos

| ID | Requisito |
|---|---|
| REM-01 | **Conectar a un servidor:** SFTP/SSH, FTP, FTPS, SMB y NFS a través de GVFS (`gio mount`); se navega por la ruta FUSE (`/run/user/UID/gvfs`). Diálogo con protocolo, servidor, usuario y contraseña. Lista de servidores recientes. |
| REM-02 | Las respuestas a las preguntas de `gio` se leen en inglés (`LC_ALL=C`); los mensajes del demonio pueden llegar en español. |
| REM-03 | La contraseña escrita en `sftp://u:p@h` responde a la pregunta una vez y **nunca** se guarda en los recientes ni en argumentos. Las entradas viejas con contraseña se limpian. |
| REM-04 | Si `gvfsd-fuse` no está en marcha (muere sin avisar), Luna lo arranca como unidad de usuario. |
| REM-05 | **Descubrimiento:** servidores SFTP de la red local por mDNS (`avahi-browse` persistente) en «Red». El móvil con Luna Android sale con su icono (TXT `luna=1`). |

### Carpetas de root

| ID | Requisito |
|---|---|
| ADM-01 | En una carpeta sin permiso: **«Abrir como administrador»**. Usa `admin://` de GVFS **solo desde el propio proceso** (GIO), porque polkit autoriza al PID que llama. No se usa FUSE: abriría root a todos los procesos del usuario. |
| ADM-02 | Dentro se puede copiar hacia dentro y hacia fuera, renombrar, crear y eliminar (siempre con confirmación, sin papelera ni deshacer). Los archivos se abren como copia de solo lectura (0400). Terminal, git, comprimir, cifrar, enlaces, propiedades y marcadores no están disponibles. |
| ADM-03 | `luna admin:///etc` y la barra de ruta lo aceptan. «Salir del modo administrador». |

### Terminal integrado

| ID | Requisito |
|---|---|
| TER-01 | Abajo, con F4. Widget propio sobre libvterm + forkpty. Se crea la primera vez que se pide y no usa temporizadores. Altura recordada. |
| TER-02 | **Sigue a la carpeta** activa (`cd`), pero solo si el shell está esperando órdenes (`tcgetpgrp`). |
| TER-03 | Un clic en un archivo escribe su nombre (ajuste); arrastrar archivos escribe sus rutas entrecomilladas. |
| TER-04 | Captura todas las teclas salvo F4. Paleta ANSI del tema de Omarchy. `exit` cierra el panel. |

### Añadido después de la 1.4

| ID | Requisito |
|---|---|
| REN-01 | **Renombrar en lote** (F2 con varios elementos): buscar y reemplazar (texto o expresión regular, con `\1`), plantilla (`{nombre}`, `{n}`, `{fecha}`; inicio y cifras; numerar por nombre o por fecha), añadir texto delante o detrás, o cambiar mayúsculas. «No tocar la extensión» respeta las dobles (`.tar.gz`). |
| REN-02 | Vista previa de todos los nombres; los que no valen (vacíos, con `/`, repetidos en el lote u ocupados por un archivo de fuera) salen en rojo y bloquean el botón. Se renombra por nombres temporales, así que los intercambios (a↔b) funcionan; se puede deshacer. |
| TAG-01 | **Etiquetas de color:** rojo, naranja, amarillo, verde, azul, morado y gris (colores del tema), guardadas por ruta en los ajustes de Luna. Un punto en mosaicos, iconos y listas. Mover o renombrar dentro de Luna conserva la etiqueta. |
| TAG-02 | Sección **Etiquetas** en la barra lateral con los colores en uso; cada uno es un lugar virtual (`tag:///n`). Soltar archivos sobre una etiqueta la pone. |
| GRP-01 | **Agrupar la vista de iconos** por tipo (carpetas, imágenes, vídeos, música, documentos…) o por fecha (Hoy, Ayer, Esta semana, Este mes, Este año, y un grupo por año). Encabezado con el número de elementos; los grupos mantienen su orden en cualquier sentido de orden. |
| DUP-01 | **Buscar duplicados** en una carpeta, en segundo plano: por tamaño, luego BLAKE2b de los primeros 64 KB y luego del archivo entero. Tamaño mínimo y ocultos opcionales. Grupos ordenados por espacio desperdiciado. |
| DUP-02 | Marca todas las copias menos la más antigua; nunca deja mandar a la papelera todas las copias de un grupo. Va a la papelera, con deshacer. |
| CMP-01 | **Comparar con el otro panel** (vista dividida): recorrido recursivo; solo en un lado, más nuevo en uno (2 s de tolerancia), distinto (misma fecha y otro tamaño) o igual. Una carpeta que solo existe en un lado cuenta como un elemento. |
| CMP-02 | Copiar lo marcado a un lado, al otro o sincronizar los dos: se reemplaza lo más viejo y nunca se borra nada. Al terminar se compara de nuevo. |
| ACT-01 | **Acciones propias:** programas ejecutables de `~/.config/luna/acciones` en el submenú «Acciones». Cabecera opcional: `# Nombre:`, `# Tipos:` (globs MIME o `carpeta`) y `# Terminal: sí`. Reciben las rutas seleccionadas y se ejecutan en su carpeta; si fallan, su error sale en la barra de estado. |
| CHO-01 | **Selector de archivos del sistema:** `luna --chooser` implementa `org.freedesktop.impl.portal.FileChooser` (OpenFile, SaveFile, SaveFiles; filtros, carpeta y nombre actuales, varios, carpetas) y `Request.Close`. Se activa por D-Bus y sale a los 2 minutos sin diálogos abiertos. |
| CHO-02 | Ajustes → Comportamiento lo activa: instala `luna.portal` en `/usr/share/xdg-desktop-portal/portals` con pkexec si falta, escribe el servicio D-Bus del usuario, pone `luna` primero en la línea `FileChooser` de `~/.config/xdg-desktop-portal/<escritorio>-portals.conf` (sin tocar las demás) y reinicia el portal. Al quitarlo, se quita `luna` de esa línea. |
| TRS-01 | **Papelera con caducidad:** «Vaciar la papelera sola» (nunca, 7, 30, 60 o 90 días) borra lo que lleva más tiempo según `DeletionDate`, a los 20 s de arrancar y cada 6 horas. |
| STA-01 | **Barra de abajo:** resolución y duración de vídeos, tasa de bits y duración de canciones; con varias fotos seleccionadas, «todas del X» o «del X al Y» (EXIF, si no la fecha del archivo). |
| THU-01 | **Miniaturas** de EPUB (portada que nombra el OPF), cómics CBZ/CBR/CB7 (primera página en orden natural) y tipos de letra (muestra «Aa»), con su propia casilla en Ajustes → Miniaturas. |

## 12. Integración con el escritorio

| ID | Requisito |
|---|---|
| OMA-01 | **Tema de Omarchy en vivo:** colores de `colors.toml` del tema actual. Cambia al vuelo al cambiar de tema, pero no cuando solo rota el fondo. |
| OMA-02 | Fuera de Omarchy: colores de la paleta del sistema. Color de acento propio opcional. |
| OMA-03 | **No carga el tema GTK de Qt** (ahorra ~20 MB y 5 hilos): la fuente, el parpadeo del cursor y el tema de iconos se leen una vez de `gsettings`. Los procesos hijos reciben el entorno original. |
| OMA-04 | **Iconos:** tema GTK del sistema, o glifos Nerd Font teñidos con los colores del tema. Incluye **Yaru** con sus 20 variantes de color (CC BY-SA 4.0), elegibles aunque el sistema no los tenga y solo para Luna. |
| OMA-05 | Atajos del escritorio del autor: Super+Mayús+E y la tecla F4 del Mac abren Luna (configuración de Hyprland, fuera del repositorio). |

## 13. Ajustes

Ventana con pestañas arriba y un pie «Se guarda al momento · Esc: cerrar». Todo
se aplica al instante y se escribe en disco un momento después, en
`~/.config/luna/luna.conf` (INI de QSettings).

| Página | Ajuste | Por defecto |
|---|---|---|
| Vista | Vista predeterminada | Iconos |
| | Tamaño de iconos / en listas | 2 de 0–5 / 1 de 0–3 |
| | Ordenar por, descendente, carpetas primero | Nombre, no, sí |
| | Mostrar ocultos | no |
| | Fechas (relativas / fecha y hora / ISO) | relativas |
| | Unidades (kB / KiB) | kB |
| | Mostrar cuántos elementos tiene cada carpeta | sí |
| Apariencia | Idioma (sistema / es / en_US; se aplica al reiniciar, botón «Reiniciar ahora») | sistema |
| | Estilo de iconos (tema GTK / glifos de Omarchy) | tema GTK |
| | Tema de iconos (sistema o uno instalado o incluido) | seguir al sistema |
| | Colores de Omarchy y color de acento | sí, el del tema |
| | Redondez de las esquinas (0–16 px) | 6 |
| | Separación entre módulos: juntos con una línea fina, o separados en tarjetas como en Sonata | Juntos |
| | Tamaño del texto de las vistas | el del sistema |
| Barra superior | Estilo, tamaño de iconos, orden y grupos (editor con Subir, Bajar, Separar, Restablecer) | solo iconos, mediano |
| Barra lateral | Posición, mostrar (F9), ocultar si estrecha | derecha, sí, no |
| | Tamaño de texto e iconos, espaciado | automático, 16 px, normal |
| | Secciones visibles: Lugares, Marcadores, Dispositivos | todas |
| Comportamiento | Un solo clic | no |
| | Clic central abre en pestaña nueva | sí |
| | Desplazamiento suave, velocidad de rueda y de touchpad | sí, 100 %, 250 % |
| | Escribir filtra (o salta al nombre) | filtra |
| | Buscar en subcarpetas por defecto | no |
| | Confirmar papelera / eliminar | no / sí |
| | Recordar las pestañas | sí |
| | Escuchar 30 s de las canciones | sí |
| | Programas y scripts (preguntar / texto / ejecutar) | preguntar |
| Miniaturas | Mostrar; de vídeos; de PDF; tamaño máximo | sí, sí, sí, 50 MB |
| Terminal | Orden del terminal aparte | `xdg-terminal-exec` |
| | Clic escribe el nombre en el terminal integrado | sí |

Requisito: **SET-01** cada ajuste nuevo debe tener un valor por defecto sensato y
aplicarse sin reiniciar (salvo el idioma). **SET-02** las migraciones de ajustes
viejos se hacen una sola vez, con una marca.

## 14. Apariencia (familia Cid / SkyTermX)

| ID | Requisito |
|---|---|
| LOOK-01 | Bandas de borde a borde separadas por **líneas de 1 px** del color de borde del tema (`muted`): debajo de la cabecera y de las pestañas, entre la barra lateral y el contenido, entre contenido y terminal y encima de la barra de estado. Los separadores de la barra lateral y del terminal se pueden arrastrar (5 px de agarre). |
| LOOK-02 | Zonas de controles (cabecera, barra lateral, barra de estado) en el fondo oscuro del tema (`bgDark`); contenido en el fondo normal (`bg`). |
| LOOK-03 | Pestañas como chips rellenos; vista dividida en tarjetas con borde de 2 px (de acento la activa); botón del logo «Luna ▾». |
| LOOK-04 | Radio de esquinas global (`%R%`) y uno pequeño para elementos de lista (`min(R,4)`). |
| LOOK-05 | Barras de desplazamiento finas (6 px), sin flechas. Menús y desplegables con borde `muted`. Los desplegables largos usan lista con scroll (10 filas), nunca la lista superpuesta de Fusion. |
| LOOK-06 | Diálogos con los botones en el orden de GNOME (Cancelar a la izquierda, Aceptar a la derecha) y sin iconos en ellos. |

Paleta (tokens): `bg`, `bgDark`, `bgLight`, `fg`, `fgDim`, `accent`, `accentText`, `selection`, `muted`, `hover`, `alt`, `ansi[16]`.

## 15. Requisitos no funcionales

| ID | Requisito | Medido en la 1.4 |
|---|---|---|
| PER-01 | En reposo, 0 % de CPU y 0 despertares | Sí: todos los temporizadores son de un solo disparo |
| PER-02 | Listado en hilos aparte (readdir + fstatat, 2 hilos); los hijos del árbol y de las columnas se cargan al desplegar; inotify mezcla los cambios | — |
| PER-03 | Visita «caliente» a una carpeta de fotos | 0,33 s de CPU (antes 1,7 s) |
| PER-04 | Arranque sin el plugin gtk3 de Qt | −20 MB, −5 hilos |
| PER-05 | El completador de la barra de ruta solo existe mientras tiene el foco | — |
| PER-06 | Fragmento de canción | ~1 % de CPU, 0 % al parar |
| PER-07 | El tamaño mínimo de la ventana no crece con el contenido (textos largos ignoran su tamaño y se eliden a mano) | — |
| SEC-01 | Contraseñas nunca en argv, en los recientes ni en los registros | Prueba automática |
| SEC-02 | Carpetas privadas 0700 para extracciones y copias de solo lectura | — |
| SEC-03 | Root solo por polkit desde el propio proceso | — |
| ROB-01 | Ningún proceso hijo (`QProcess`) puede avisar a un objeto a medio destruir | Prueba con ASan/UBSan |
| ROB-02 | Los grupos de hilos se vacían y esperan antes de salir | — |
| ROB-03 | Ningún widget queda suelto: todo pertenece a su ventana | Prueba automática |
| A11Y | *(No cubierto en la 1.4: ver §18)* | — |

## 16. Calidad, empaquetado y publicación

| ID | Requisito |
|---|---|
| QA-01 | Pruebas automáticas con un `HOME`/XDG/`GNUPGHOME` vacío propio para cada una; sin pantalla (`offscreen`) y sin tema del escritorio. Nunca tocan la configuración, la papelera ni las claves reales. |
| QA-02 | Cobertura de la 1.4 (15 pruebas): `fileops`, `archives`, `remote`, `admin`, `pane`, `fsmodel`, `thumbs`, `crypto`, `media`, `icons`, `combo`, `sidebar`, `pathbar`, `i18n` (traducción completa y marcadores `%1` coherentes) y `terminal`. |
| QA-03 | CI en Arch (contenedor `archlinux:latest`) en cada push: compilación Release y compilación con ASan+UBSan y detección de fugas. |
| QA-04 | **Ganchos de desarrollo** (`LUNA_SHOTS`, `LUNA_TOUR`, `LUNA_DNDTEST`, `LUNA_GITTEST`, `LUNA_GPGTEST`, `LUNA_SEARCHTEST`, `LUNA_SCROLLTEST`…) solo en compilaciones con `-DLUNA_TEST_HOOKS=ON`. El ejecutable normal no los lleva y el CI lo comprueba. |
| QA-05 | Capturas del README generadas con una carpeta personal de ejemplo dentro de un espacio de nombres de usuario (nunca con datos ni claves reales). |
| I18N-01 | Textos en español marcados `i18n("…")`. Ficheros Qt Linguist `i18n/luna_<código>.ts` incrustados y leídos por un traductor propio (no hace falta qt6-tools). `i18n/update.py` sincroniza. Si el idioma del sistema no está disponible, se usa el inglés. **No se traducen** las preguntas de gio, la salida de git ni las claves de los .desktop. |
| PKG-01 | Versión en `CMakeLists.txt`. Publicación: etiqueta `vX.Y.Z` + release en GitHub con notas en español que cuentan todo lo nuevo, y `luna-X.Y.Z-linux-x86_64.zip` + `.sha256`. |
| PKG-02 | El zip contiene el ejecutable compilado con `-DLUNA_NATIVE=OFF` en Release y sin símbolos (`strip`), `luna.desktop`, `luna.svg`, `LICENSE`, `README.md`, `install.sh` e `icons/` (Yaru con su licencia, con los enlaces simbólicos conservados). |
| PKG-03 | `install.sh` instala en `~/.local` (o `--system` en `/usr/local`), avisa de bibliotecas que falten antes de copiar y tiene `--uninstall`. No se pone como explorador predeterminado por sí solo. |
| PKG-04 | Licencia GPL-3.0; Yaru CC BY-SA 4.0 acreditado. |

---

## 17. Lecciones aprendidas (que la versión nueva no repita)

- **Procesos hijos:** destruir un `QProcess` en marcha espera al hijo y emite
  `finished()` hacia un objeto a medio destruir. Hay que desconectar y matar
  los hijos en el destructor del dueño.
- **Widgets sin padre:** si una parte de la interfaz solo se mete en la ventana
  al «reconstruir» algo, en una instalación limpia se queda suelta (fuga, y no
  se ve). Todo se crea con padre desde el principio.
- **Selección en las vistas de iconos:** se selecciona una celda, no una fila.
  Hay que deduplicar a la columna 0; `selectedRows()` falla.
- **Reconstruir la barra de ruta dentro de `resizeEvent`** borraba una miga
  mientras se pintaba y fallaba en Wayland real (no en `offscreen`). Las
  reconstrucciones se aplazan.
- **Tamaños mínimos:** un `QLabel` de texto enriquecido pide su texto entero
  como ancho mínimo y saca la ventana de su mosaico en Hyprland.
- **Hojas de estilo de Qt:** dar estilo a `QTreeView::branch` hace desaparecer
  las flechas; la lista superpuesta de Fusion en los desplegables no hace
  scroll en Wayland; `QListView` en modo estático desactiva el soltar.
- **Qt 6.12:** `QImageReader::text()` parte las claves por `:`, así que
  `Thumb::MTime` no se leía y la caché de miniaturas nunca acertaba.
  `nativeLanguageName` devuelve «American English».
- **Dependencias que desaparecen:** una actualización de Omarchy quitó
  libmediainfo (huérfana) y Luna no arrancaba. Cuantas menos bibliotecas
  obligatorias, mejor; las que haya, de las que el sistema ya usa (FFmpeg).
- **GVFS:** `gvfsd-fuse` puede morir sin avisar; `admin://` solo funciona
  desde el proceso que lo monta; los mensajes salen medio en inglés y medio en
  español.
- **Pruebas:** los manejadores de eventos se ejecutan durante la construcción
  (punteros a `nullptr` y comprobados); los grupos de hilos se vacían antes de
  salir; las pruebas con un `HOME` real son peligrosas.
- **Ratón real:** `offscreen` no reproduce muchos fallos de Wayland. Las
  capturas sitúan el cursor en (0,0) y muestran hover en el primer botón.

## 18. Propuestas para la versión nueva

Ideas para decidir, no requisitos (márcalas al empezar la v2):

1. **Toolkit:** Qt Quick/QML (como las apps oficiales de Omarchy) en lugar de
   Widgets + hojas de estilo. Las animaciones, el tema y los mosaicos son más
   fáciles. Hay que medir que el listado de 10 000 archivos y el reposo sigan a 0 %.
2. **Núcleo separado de la interfaz:** una biblioteca sin interfaz (modelo de
   archivos, operaciones, búsqueda, miniaturas, remotos) con su API y sus
   pruebas, y la interfaz encima. Permitiría compartir lógica con Luna Android.
3. **Un único motor de trabajos:** copiar, comprimir, cifrar, git, ImageMagick
   y montar comparten cola, progreso, cancelación, deshacer y registro.
   Hoy cada función lanza sus procesos a su manera.
4. **Gestor de procesos hijos** común (dueño, tiempo máximo, cancelación al
   cerrar) en lugar de `QProcess` sueltos.
5. **Atajos configurables** y una **paleta de órdenes** (Ctrl+Mayús+P), como
   en Cid.
6. **Accesibilidad:** nombres accesibles, navegación completa con teclado,
   contraste comprobado y tamaño de texto global.
7. **Ajustes versionados** con esquema y migraciones declaradas, en vez de
   marcas sueltas.
8. **Extensiones:** acciones del menú contextual definidas en ficheros (como
   los scripts de Nautilus) para no tocar el código por cada integración.
   *Hecho en parte:* ACT-01.
9. **Empaquetado:** PKGBUILD (u omarchy-pkgs) además del zip; un AppImage o
   Flatpak para otras distribuciones.
10. **Pruebas de interfaz** en una sesión Wayland real (Hyprland sin cabeza)
    para cazar lo que `offscreen` no ve.
11. **Paridad con Luna Android** documentada función a función.
12. Pendiente del rediseño de la 1.4: temas propios (CWP/Roadster), fuentes
    incluidas (Ubuntu/JetBrains Mono) y barra de iconos lateral como la de Cid.

---

*Plantilla para la siguiente versión: copia este fichero como
`ESPECIFICACION-v2.md` y, en cada tabla, añade una columna «v2» con
**mantener / cambiar / quitar / nuevo**.*
