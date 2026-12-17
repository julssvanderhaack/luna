# Luna — Requisitos para la reescritura en Rust

Este documento describe todo lo que hace Luna, sacado de su código, para que un agente o una
persona pueda programarla de nuevo **en Rust sin leer el C++**, y después llevarla a **Windows**.

- **Versión descrita:** Luna 1.5.0 más el trabajo posterior que aún no está publicado (renombrado
  en lote con vista previa, etiquetas, agrupar, duplicados, comparar paneles, acciones propias,
  selector de archivos del sistema, papelera con caducidad). Leído el 17 de diciembre de 2026.
- **Relación con `ESPECIFICACION.md`:** aquel es el resumen; este es el detalle. Si se
  contradicen, vale este. Los identificadores no coinciden entre los dos.

## Cómo usar este documento

**Para quien programa:**

1. Lee primero las partes A (reglas generales), B (arquitectura), H (fallos que no hay que
   copiar) e I (plan por fases).
2. Trabaja fase a fase. Cada fase dice qué requisitos cubre y cómo se da por terminada.
3. Cada requisito tiene un identificador (`OPS-07`). Úsalo en los commits y en el nombre de las
   pruebas, para poder saber qué falta.
4. Las secciones «Dudas y posibles fallos» **no son requisitos**: son cosas del código actual que
   parecen errores. No las copies; aplica la corrección propuesta o pregunta al autor.
5. Si algo no está aquí, no lo inventes: pregunta o déjalo anotado.

**Portabilidad**, marcada en cada requisito:

| Marca | Significado |
|---|---|
| `[C]` | Común: igual en todos los sistemas |
| `[L]` | Propio de Linux o freedesktop; en Windows se sustituye |
| `[O]` | Propio de Omarchy/Hyprland o de las aplicaciones del autor; en Windows no existe |

**Qué es decisión y qué es propuesta.** Las partes C a G describen Luna tal como es. Las partes B,
I y J son una **propuesta** de arquitectura, de orden de trabajo y de versión para Windows: el
autor puede cambiarlas sin que Luna deje de ser Luna.

## Índice

- [A. Reglas que cumple todo lo demás](#a-reglas-que-cumple-todo-lo-demás)
- [B. Arquitectura propuesta](#b-arquitectura-propuesta)
- [C. Modelo de archivos, búsqueda y miniaturas](#c-modelo-de-archivos-búsqueda-y-miniaturas)
  - [Modelo, búsqueda, miniaturas, lugares virtuales y etiquetas](#modelo-búsqueda-miniaturas-lugares-virtuales-y-etiquetas)
  - [Búsqueda](#búsqueda)
  - [Miniaturas](#miniaturas)
  - [Lugares virtuales](#lugares-virtuales)
  - [Etiquetas de color](#etiquetas-de-color)
  - [Agrupar la vista de iconos](#agrupar-la-vista-de-iconos)
  - [Tarjetas (estilo de iconos «Files»)](#tarjetas-estilo-de-iconos-files)
  - [Ir a una carpeta (Ctrl+P)](#ir-a-una-carpeta-ctrlp)
- [D. Operaciones](#d-operaciones)
  - [Operaciones con archivos](#operaciones-con-archivos)
- [E. Ventana, vistas, menús y atajos](#e-ventana-vistas-menús-y-atajos)
  - [Ventana principal, panel y vistas](#ventana-principal-panel-y-vistas)
  - [Panel y vistas](#panel-y-vistas)
  - [Atajos](#atajos)
  - [Menús](#menús)
  - [Arrastrar y soltar](#arrastrar-y-soltar)
  - [Barra de ruta](#barra-de-ruta)
  - [Desplazamiento](#desplazamiento)
  - [Barra de estado](#barra-de-estado)
  - [Línea de órdenes y arranque](#línea-de-órdenes-y-arranque)
- [F. Vista previa, propiedades e integraciones](#f-vista-previa-propiedades-e-integraciones)
  - [Vista previa (PRV)](#vista-previa-prv)
  - [Propiedades (PRO)](#propiedades-pro)
  - [Git (GIT)](#git-git)
  - [Servidores remotos (REM)](#servidores-remotos-rem)
  - [Descubrimiento en la red (DSC)](#descubrimiento-en-la-red-dsc)
  - [Carpetas de administrador (ADM)](#carpetas-de-administrador-adm)
  - [Terminal integrado (TER)](#terminal-integrado-ter)
  - [Selector de archivos del sistema (CHO)](#selector-de-archivos-del-sistema-cho)
  - [Ganchos de desarrollo (HOOK)](#ganchos-de-desarrollo-hook)
- [G. Aspecto, barra lateral, ajustes e idiomas](#g-aspecto-barra-lateral-ajustes-e-idiomas)
  - [Aspecto, iconos, barra lateral, ajustes e idiomas](#aspecto-iconos-barra-lateral-ajustes-e-idiomas)
- [H. Fallos de la versión actual que no hay que copiar](#h-fallos-de-la-versión-actual-que-no-hay-que-copiar)
  - [Pérdida de datos](#pérdida-de-datos)
  - [Seguridad](#seguridad)
  - [Funcionamiento](#funcionamiento)
- [I. Plan por fases](#i-plan-por-fases)
- [J. Luna para Windows](#j-luna-para-windows)
- [K. Decisiones que debe tomar el autor](#k-decisiones-que-debe-tomar-el-autor)

# A. Reglas que cumple todo lo demás

| ID | Regla |
|---|---|
| GEN-01 | **0 % de CPU en reposo.** Nada de sondeos: todo va por eventos. Los temporizadores son de un solo disparo. La única excepción es la revisión de la papelera con caducidad (cada 6 horas). |
| GEN-02 | **La interfaz nunca espera.** Listar, buscar, copiar, leer metadatos, hacer miniaturas, montar, git y cualquier programa externo van fuera del hilo de la interfaz. |
| GEN-03 | **Las respuestas viejas se descartan.** Cada petición en segundo plano lleva un número de generación; si el usuario ya está en otra carpeta u otro archivo, el resultado se tira. |
| GEN-04 | **Nada falla al cerrar.** Antes de destruir una ventana se cancelan sus trabajos, se matan sus procesos hijos (espera máxima de 1 s) y se vacían los grupos de hilos. |
| GEN-05 | **Las dependencias opcionales no rompen nada.** Si falta un programa, su función no aparece. Luna arranca siempre. |
| GEN-06 | **Contraseñas** nunca en argumentos, registros, historial ni ajustes: van por descriptor, por tubería o por el almacén de credenciales del sistema. |
| GEN-07 | **Privilegios** solo a través del sistema (polkit en Linux, UAC en Windows). Luna nunca se ejecuta entera como administrador. |
| GEN-08 | **Los nombres de archivo no son texto.** En Linux son bytes y pueden no ser UTF-8; en Windows, UTF-16 que puede estar mal formado. Se guardan como `OsString`/`PathBuf` y se convierten a texto solo para mostrarlos. El C++ actual usa cadenas UTF-16 de Qt y puede perder nombres que no sean UTF-8; la versión en Rust no debe heredarlo. |
| GEN-09 | **Nunca se borra ni se reemplaza sin que el usuario lo haya pedido.** Las operaciones destructivas sin papelera piden confirmación. |
| GEN-10 | **Los ajustes se aplican al momento**, sin botón «Aceptar» (solo el idioma pide reiniciar). |
| GEN-11 | **Español primero.** Los textos de origen están en español; el inglés de EE. UU. es la primera traducción. |
| GEN-12 | **Compatibilidad de datos en Linux.** La versión en Rust lee los mismos ajustes, marcadores, miniaturas, papelera, recientes y etiquetas que la actual, para poder cambiar de una a otra sin perder nada. |

# B. Arquitectura propuesta

### B.1 Estructura

Un espacio de trabajo de Cargo con la lógica separada de la interfaz. Es la condición para que el
port a Windows no sea otra reescritura.

| Paquete | Contiene | Depende de |
|---|---|---|
| `luna-core` | Listado, orden, filtro, búsqueda, operaciones, deshacer, trabajos, renombrado, duplicados, comparación, comprimidos, etiquetas, ajustes, textos | Solo Rust y `luna-platform`. **Nada de interfaz.** |
| `luna-platform` | Los *traits* de B.2 y una implementación por sistema (`linux/`, `windows/`) | `rustix`/`zbus`/`gio` o `windows` |
| `luna-media` | Miniaturas, metadatos, vista previa, fragmento de audio | `luna-platform` |
| `luna-ui` | Ventana, vistas y diálogos | `luna-core`, `luna-media` |
| `luna` | El ejecutable: argumentos, arranque y selector de archivos | Todos |

Reglas:

- **ARQ-01** `luna-core` compila y pasa sus pruebas en Linux **y en Windows desde la primera fase**,
  comprobado en la integración continua, aunque la interfaz de Windows no exista todavía.
- **ARQ-02** `#[cfg(target_os)]` solo se usa dentro de `luna-platform` y en el arranque de `luna`.
- **ARQ-03** La interfaz habla con el núcleo con mensajes: órdenes hacia dentro, eventos hacia fuera.
  El núcleo no conoce colores, widgets ni textos con formato.
- **ARQ-04** Un error del núcleo es un valor con datos (operación, ruta, causa). La frase que ve el
  usuario se compone en la interfaz y se traduce allí.

### B.2 Lo que cambia entre sistemas

Cada fila es un *trait* de `luna-platform`.

| Trait | Linux | Windows |
|---|---|---|
| `Lister` | `getdents64` + `fstatat` | `FindFirstFileExW` con `FIND_FIRST_EX_LARGE_FETCH` |
| `Watcher` | inotify | `ReadDirectoryChangesW` |
| `Trash` | Especificación de papelera de freedesktop | Papelera de reciclaje con `IFileOperation` |
| `FileOps` | `copy_file_range`, `renameat2`, xattr | `CopyFile2`, `MoveFileExW`, flujos alternativos |
| `Opener` | `mimeapps.list`, `.desktop`, `uwsm-app`/`gtk-launch` | `ShellExecuteExW`, `IAssocHandler` |
| `FileTypes` | MIME por extensión y contenido (shared-mime-info) | Extensión y `AssocQueryStringW` |
| `Volumes` | `lsblk`, `udisksctl` | `GetLogicalDrives`, `WM_DEVICECHANGE`, expulsión con `CM_Request_Device_Eject` |
| `Remote` | GVFS (`gio mount`) | Rutas UNC y unidades de red; SFTP con biblioteca propia |
| `Elevation` | `admin://` de GVFS (polkit) | Proceso auxiliar con UAC |
| `Clipboard` | `text/uri-list` + `x-special/gnome-copied-files` | `CF_HDROP` + `Preferred DropEffect` |
| `ThumbnailCache` | `~/.cache/thumbnails` | `IShellItemImageFactory` (la caché del sistema) |
| `SystemLook` | Tema de Omarchy, `gsettings` | Claro/oscuro, color de acento y contraste alto del sistema |
| `Pty` | `forkpty` | ConPTY |
| `SystemPicker` | Portal `FileChooser` | No aplica |

### B.3 Interfaz: qué toolkit usar

Luna necesita cosas que muchos toolkits de Rust aún no tienen. Estos son los **criterios que
eliminan** a un candidato:

| ID | Debe poder |
|---|---|
| UI-01 | **Arrastrar archivos hacia otras aplicaciones y desde ellas**, en Wayland y en Windows, eligiendo copiar, mover o enlazar. |
| UI-02 | Mostrar 10 000 elementos en lista, cuadrícula y árbol sin tirones, creando solo lo visible. |
| UI-03 | Poner en el portapapeles varios formatos a la vez (B.2, `Clipboard`). |
| UI-04 | Cambiar colores, radios y fuente en vivo, sin reiniciar. |
| UI-05 | Escribir con acentos y métodos de entrada (IME). |
| UI-06 | Funcionar con lectores de pantalla. |
| UI-07 | Quedarse a 0 % de CPU sin actividad: no redibujar sin motivo. |
| UI-08 | Tener licencia compatible con la GPL-3.0. |

Situación comprobada en diciembre de 2026:

| Candidato | A favor | En contra |
|---|---|---|
| **Qt Quick con CXX-Qt** (KDAB) | Qt ya resuelve UI-01 a UI-08. Probado en CI en Linux y Windows. Permite heredar de `QAbstractListModel`. Las aplicaciones de Omarchy también son Qt Quick. | Sigue haciendo falta Qt y un compilador de C++. Su API cambia a menudo. |
| **Qt Bridge for Rust** (Qt Group) | Pensado para programas con toda la lógica en Rust. Modelos con el trait `QListModel`. | Versión preliminar (0.4): la API puede cambiar. |
| **Slint 1.17** | Rust puro, tiene opción GPLv3. | **No cumple UI-01**: solo arrastra dentro de la aplicación; hacia fuera y desde fuera está «en desarrollo». |
| **iced / libcosmic** | Rust puro. COSMIC Files demuestra que sirve para un explorador en Linux. | Sin confirmar que COSMIC Files funcione en Windows. |
| **GPUI** (Zed) | Muy rápido, en Windows y Linux, licencia Apache-2.0. | Sin confirmar el arrastre hacia otras aplicaciones; pocos componentes hechos. |

Fuentes: [Slint 1.17](https://slint.dev/blog/slint-1.17-released),
[licencias de Slint](https://github.com/slint-ui/slint/blob/master/LICENSE.md),
[CXX-Qt frente a Qt Bridge](https://www.qt.io/blog/rust-bindings-cxx-qt-vs-qt-bridge),
[CXX-Qt](https://github.com/KDAB/cxx-qt), [GPUI](https://docs.rs/gpui/),
[COSMIC Files](https://github.com/pop-os/cosmic-files).

**Recomendación:** todo el núcleo en Rust y la interfaz en Qt Quick, con CXX-Qt. Es la única opción
que cumple hoy los criterios en los dos sistemas. Si el autor quiere Rust puro, hay que probar
antes el arrastre con un prototipo (fase 0). En ningún caso debe entrar Qt en `luna-core`: así la
interfaz se puede cambiar más adelante.

### B.4 Bibliotecas

Equivalencias propuestas. **Comprueba la versión y el mantenimiento de cada una antes de añadirla.**

| Hoy (C++) | En Rust | Notas |
|---|---|---|
| Qt Core (hilos, procesos) | `std::thread` y canales; `std::process` | No hace falta un motor asíncrono en el núcleo: son tareas de disco. |
| libarchive | `libarchive` por FFI, o `zip` + `tar` + `flate2`/`xz2`/`zstd` | `.rar` y `.7z` siguen pasando por el programa `7z`. |
| FFmpeg | `ffmpeg-next`, o FFI propia mínima | Solo metadatos y el fragmento de audio. |
| exiv2 | `kamadak-exif` | Comprueba la cobertura de la parte de fotos. |
| poppler-qt6 | `pdfium-render` | PDFium también está en Windows; poppler es incómodo allí. |
| libvterm | `alacritty_terminal` + `portable-pty` | Funciona en los dos sistemas. |
| GIO/GVFS | `gio` (gtk-rs), solo en Linux | `admin://` tiene que montarse desde el propio proceso. |
| Orden de nombres (`QCollator`, ICU) | `icu_collator` | Tiene que dar el orden de MOD-40. |
| Base de tipos MIME (`QMimeDatabase`) | `xdg-mime` en Linux y tabla propia en Windows | Colores, grupos y miniaturas dependen de estos tipos. |
| D-Bus (Qt DBus) | `zbus` | Solo en Linux. |
| inotify | `inotify`/`rustix`, o `notify` para los dos sistemas | |
| BLAKE2b (duplicados) | `blake2` o `blake3` | El algoritmo no se guarda en disco: se puede cambiar. |
| PipeWire | `cpal` | Funciona en los dos sistemas. |
| QSettings (INI) | Lector propio compatible con su formato | Ver parte G: las claves y el formato deben leerse igual. |
| `.ts` de Qt Linguist | `fluent` o `gettext` | Hay que convertir el catálogo actual. |
| API de Windows | `windows` (Microsoft) | |

### B.5 Hilos

| ID | Requisito |
|---|---|
| HIL-01 | El hilo de la interfaz no hace E/S de disco ni lanza y espera procesos. |
| HIL-02 | Cada grupo de hilos tiene un tamaño fijo y una prioridad (los números exactos están en las partes C y F). Las tareas de fondo bajan su prioridad de CPU y de disco. |
| HIL-03 | Todo trabajo largo recibe una señal de cancelación y la mira al menos una vez por archivo, y en las copias, una vez por bloque. |
| HIL-04 | Los programas externos se lanzan desde un único gestor: dueño, tiempo máximo, captura de errores y muerte al cerrar. Hoy cada función lo hace por su cuenta. |

# C. Modelo de archivos, búsqueda y miniaturas

## Modelo, búsqueda, miniaturas, lugares virtuales y etiquetas

Convenciones: los textos entre «» son la clave en español (se traducen con el catálogo; el inglés usado al programar el original se da cuando cambia el formato). `home` = carpeta personal; `cache` = `$XDG_CACHE_HOME` o `~/.cache`; `data` = `$XDG_DATA_HOME` o `~/.local/share`. Los ajustes viven en `~/.config/luna/luna.conf` (INI).

### Entrada de archivo

- **MOD-01** [C] Cada elemento guarda: nombre; tamaño (bytes; en carpetas, número de elementos, `-1` = desconocido); fecha de modificación en segundos enteros; modo, uid y gid; y las marcas es carpeta, es enlace, roto, oculto, ilegible; tipo MIME; destino del enlace.
- **MOD-02** [L] Datos con `fstatat(AT_SYMLINK_NOFOLLOW)`. Si es enlace: se lee su destino (máx. 4095 bytes) y se repite el `stat` siguiéndolo; tamaño, fecha, modo, uid, gid y «es carpeta» son los **del destino**. Si el destino no existe: `roto`, se quedan los datos del propio enlace y el tipo es `inode/symlink`. Un enlace a carpeta se comporta como carpeta.
- **MOD-03** [C] Si el `stat` falla del todo, la entrada se lista igualmente con `roto` y el resto a cero.
- **MOD-04** [C] Oculto = el nombre empieza por `.`. `.` y `..` nunca se listan. Nombres con saltos de línea, comillas, espacios o Unicode se listan tal cual.
- **MOD-05** [L] `ilegible` se decide por los bits de permiso, sin probar a abrir (las ACL no cuentan): root lee todo; si `uid == euid` cuentan **solo** los bits del dueño; si no, si el gid es el efectivo o uno de los grupos suplementarios, solo los de grupo; si no, los de otros. Archivos necesitan `r`; carpetas `r` **y** `x`. Un enlace roto nunca es ilegible.
- **MOD-06** [C] Pruebas de MOD-05: 0644 mío → sí; 0244 mío → no (aunque otros puedan); 0604 ajeno → sí; 0640 ajeno de otro grupo → no; carpeta 0750 de mi grupo → sí; 0740 de mi grupo → no; 0700 ajena → no.

**Windows:** oculto = atributo HIDDEN (decidir si además el punto inicial); `lstat` → `FindFirstFileEx`/`GetFileInformationByHandle`; enlaces = reparse points (symlink y junction); ilegible = `AccessCheck` o no marcarlo hasta que falle; modo/uid/gid no existen (ver columnas).

### Listado en segundo plano

- **MOD-07** [C] Todo listado va fuera del hilo de la interfaz, en un grupo propio de **2 hilos**. Cada cambio de carpeta raíz, búsqueda o lista virtual incrementa un número de generación; toda respuesta de una generación anterior se descarta.
- **MOD-08** [C] Un listado entrega en tres pasos, en este orden: (1) todas las entradas de golpe; (2) tipos MIME de los archivos sin extensión, mirando el contenido; (3) número de elementos de cada subcarpeta. El (2) y el (3) llegan con la carpeta ya en pantalla.
- **MOD-09** [C] Los pasos (2) y (3) tienen **3000 ms** de presupuesto cada uno, comprobado tras cada elemento; lo que no dé tiempo se queda sin dato (red o árboles enormes). Se entrega lo conseguido.
- **MOD-10** [C] El paso (3) se salta si «Mostrar cuántos elementos tiene cada carpeta» está desactivado (`view/showItemCounts`, por defecto sí), si no hay subcarpetas, si la ruta es remota o si es de administrador. Cuenta las entradas directas, excluyendo las que empiezan por `.` si no se muestran los ocultos. Si no se puede abrir: `-1`.
- **MOD-11** [C] Los cambios del paso (2) y del (3) se notifican con **una sola señal** por carpeta, del primer al último elemento cambiado: con una por elemento, una vista ordenada por tamaño se reordenaba y recolocaba entera cada vez.
- **MOD-12** [C] Errores al abrir: sin permiso → «No tienes permiso para ver esta carpeta.»; otro → «No se puede abrir la carpeta: %1» (texto del sistema). El mensaje va a la barra de estado y al centro del panel; la carpeta queda como cargada y vacía. Solo se informa del error de la carpeta raíz, no de las subcarpetas desplegadas.
- **MOD-13** [L] Las rutas `admin://…` se listan con GIO (mismos campos y `stat` del destino en enlaces), sin mirar contenidos (MIME solo por nombre), sin conteos y sin marcar `ilegible`.
- **MOD-14** [C] Al salir del programa se vacía la cola de listados y se espera a los que están en marcha.
- **MOD-15** [C] La raíz se normaliza (`//`, `.`, `..`, barra final) conservando el prefijo `admin://`.

**Windows:** prefijo de ruta remota (aquí `/run/user/<uid>/gvfs/`) → rutas UNC y unidades `DRIVE_REMOTE`; `admin://` no aplica (elevación UAC en un proceso aparte).

### Tipo MIME

- **MOD-16** [L] Carpeta → `inode/directory`. Archivo: por nombre, con la base shared-mime-info (globs de `mime/globs2` de todos los directorios de datos, sin distinguir mayúsculas salvo los marcados `cs`). Solo si el nombre **no contiene ningún punto** y los globs no lo reconocen (tipo `application/octet-stream`) se mira el contenido (paso 2 de MOD-08). Un archivo con extensión desconocida se queda en `application/octet-stream`: nunca se abre.
- **MOD-17** [C] El contenido solo se mira en archivos normales en segundo plano; el resultado solo se aplica si no es `application/octet-stream`. FIFO, sockets y dispositivos sin punto reciben `inode/fifo`, etc. El tipo de un enlace se decide por el nombre **del enlace**.
- **MOD-18** [C] Ejemplos: `README` → `text/x-readme`; `Makefile` → `text/x-makefile`; `X.JPG` → `image/jpeg`; `a.tar.gz` → `application/x-compressed-tar`; `x.old` y `x~` → `application/x-trash`; `.old` y `.bashrc` → `application/octet-stream`; archivo vacío sin extensión → `application/x-zerosize`.
- **MOD-19** [C] Rendimiento: la búsqueda de tipo por nombre se guarda en una caché por hilo (se vacía al pasar de 4096 entradas) cuya clave es el nombre desde su primer punto, salvo que se aplique un glob que mira el nombre entero (literales y globs que no son `*.ext`). Los nombres que empiezan por `.` solo comparten caché consigo mismos. Por qué: preguntar a la base costaba ~12 µs por nombre, la mayor parte del listado.
- **MOD-20** [C] Descripción del tipo: «Carpeta» para carpetas; si no, el comentario traducido de la base MIME; si está vacío, el propio MIME. Cacheada.

**Windows:** no hay shared-mime-info: incluir una tabla extensión→MIME propia (los grupos, miniaturas y colores dependen de estos MIME) y detección por firma para archivos sin extensión; descripción con `SHGetFileInfo(SHGFI_TYPENAME)`.

### Carga perezosa, vigilancia y fusión

- **MOD-21** [C] El modelo es un árbol; las subcarpetas se cargan al desplegarlas (vistas de árbol y columnas). Una carpeta sin cargar se considera «con hijos» hasta que se carga y resulta vacía. En búsquedas y lugares virtuales la lista es plana: nada se despliega.
- **MOD-22** [C] Cada carpeta cargada (raíz y desplegadas) se vigila tras su primer listado; al descargarla o cambiar de raíz se deja de vigilar. Búsquedas y lugares virtuales no vigilan nada.
- **MOD-23** [C] Un aviso de cambio marca la carpeta y arranca un temporizador único de **180 ms** que **no** se reinicia con más avisos; al vencer se vuelven a listar enteras las carpetas marcadas que estén cargadas y no cargándose.
- **MOD-24** [L] Se vigila el directorio, no los archivos: se notan crear, borrar, mover y cambiar permisos, pero no que un archivo existente crezca (comprobado: escribir en un archivo no genera aviso). F5 lo actualiza.
- **MOD-25** [C] Actualizar (F5) vuelve a listar todas las carpetas cargadas a la vez, sin perder selección, despliegue ni desplazamiento. En modo búsqueda no hace nada.
- **MOD-26** [C] Fusión del listado nuevo con lo que hay, por nombre: (1) quitar los que faltan, desde el final y por tramos contiguos; (2) en los que siguen, si cambia fecha, tamaño, modo, «es carpeta» o «ilegible», sustituir los datos y avisar de todas las columnas; (3) añadir los nuevos al final en un solo tramo. Renombrar desde fuera = quitar + añadir.
- **MOD-27** [C] En la fusión: una carpeta conserva el número de elementos ya conocido (la columna no parpadea); un archivo sin extensión conserva su tipo ya averiguado; una carpeta que pasa a ser archivo pierde sus hijos y deja de vigilarse.
- **MOD-28** [C] Las rutas del modelo se buscan por índice ruta→nodo (selección tras pegar, miniatura lista, etc.), no recorriendo.

**Windows:** `ReadDirectoryChangesW` por carpeta cargada (con `FILE_NOTIFY_CHANGE_SIZE|LAST_WRITE` se mejora MOD-24); en unidades de red puede no avisar: ofrecer F5.

### Columnas, textos y formatos

- **MOD-29** [C] Seis columnas, índice = valor guardado en `view/sortColumn`: 0 «Nombre», 1 «Tamaño», 2 «Tipo» («Ubicación» en búsquedas y lugares virtuales), 3 «Modificado», 4 «Permisos», 5 «Propietario».
- **MOD-30** [C] Tamaño de carpeta: vacío si se desconoce, «1 elemento» o «%1 elementos» (incluido «0 elementos»). Columna alineada a la derecha.
- **MOD-31** [C] Tamaño de archivo: negativo → vacío; divide entre 1000 (o 1024 con `view/sizeIEC`, por defecto no) mientras el valor ≥ base, como mucho hasta PB/PiB. Unidades `B kB MB GB TB PB` / `B KiB MiB GiB TiB PiB`. Bytes: entero sin separadores. Resto: 1 decimal si el valor sin redondear es < 10, si no 0 decimales, con la coma del idioma y sin separador de miles en 4 cifras: 9,96 → «10,0»; 999,6 → «1000». Formato `número espacio unidad`.
- **MOD-32** [C] Fecha según `view/dateFormat`: **0 relativa** (defecto), **1** `d MMM yyyy, HH:mm`, **2** `yyyy-MM-dd HH:mm`. ≤ 0 → vacío. Relativa: hoy «hoy, HH:mm»; ayer «ayer, HH:mm»; hace 2–6 días `dddd, HH:mm` («viernes, 09:05»); mismo año `d MMM` («4 sept»); si no `d MMM yyyy`. Una fecha futura cae en las dos últimas. Nombres de mes y día en el idioma de la aplicación. En inglés: `h:mm AP`, `MMM d`, `MMM d, yyyy`.
- **MOD-33** [C] Los textos de fecha se cachean por fila y se invalidan al cambiar cualquier ajuste y a las 00:00:01 de cada día (temporizador único rearmado, máx. 24 h); se regeneran al repintar.
- **MOD-34** [L] Permisos como `ls`: `l`/`d`/`-` + `rwxrwxrwx`, con `s`/`S` (setuid, setgid) y `t`/`T` (sticky; minúscula si además hay `x`). `0100644` → `-rw-r--r--`; `040755` carpeta → `drwxr-xr-x`. Letra monoespaciada del tema.
- **MOD-35** [L] Propietario = nombre del usuario (o el número si no existe), cacheado.
- **MOD-36** [C] Columna Tipo en búsquedas y lugares virtuales: carpeta que contiene el elemento; si la ruta empieza por la raíz de la búsqueda, ese tramo se sustituye por `.` («./sub/carpeta», «.» para la propia raíz); en lugares virtuales, ruta absoluta.
- **MOD-37** [C] Información emergente: ruta completa; si es enlace, línea «→ destino»; si es ilegible, línea «No tienes permiso para ver esta carpeta.» o «No tienes permiso para leer este archivo.».
- **MOD-38** [C] Color del texto: rojo del tema si está roto; gris (`fgDim`) si está oculto o si la columna no es Nombre; si no, normal. Nombre de enlace en cursiva. Git puede cambiar el color del nombre (MOD-60).
- **MOD-39** [C] Icono de la columna Nombre, en todas las vistas: la miniatura si ya existe (THB-03); si no, el icono del tipo o carpeta, con emblema de X roja si es ilegible.

**Windows:** Permisos y Propietario → atributos (`RHSA`) y dueño del descriptor de seguridad, u ocultarlas.

### Orden

- **MOD-40** [C] Comparación de nombres: colación Unicode (ICU/CLDR) del **idioma de la aplicación** (no el del sistema), numérica, fuerza secundaria (ignora mayúsculas, distingue tildes), puntuación no ignorada. Resultado comprobado en `es`: `_x | -x | .x | (1) | #a | ~a | 1 | 9 | 10 | a (1).txt | a b | a_b | a-b | a.txt | a1.txt | a2 = a02 = A2 | a10 | ab | arbol = Arbol | árbol | arce | b = B | nz | ñu | oa | z`.
- **MOD-41** [C] La clave de orden de cada nombre se calcula una vez y se reutiliza (comparar claves es comparar bytes); se recalcula al renombrar. El orden es estable: con claves iguales queda el orden del listado.
- **MOD-42** [C] Prioridad de comparación: (1) grupo, si la vista agrupa; (2) carpetas antes que archivos si `view/foldersFirst` (defecto sí); (3) la columna; (4) el nombre, si la columna empata. En descendente, (1) y (2) **no** se invierten: los grupos conservan su orden y las carpetas siguen arriba; (3) y (4) sí.
- **MOD-43** [C] Columna: Tamaño numérico (en carpetas, número de elementos; desconocido = −1); Modificado numérico; Permisos por `modo & 07777`; Tipo por la colación de la **descripción** (en búsquedas, de la ubicación); Propietario por la colación del nombre de usuario.
- **MOD-44** [C] El orden es global para todos los paneles y vistas (`view/sortColumn`, `view/sortDescending`; defecto nombre ascendente), incluidos búsquedas y lugares virtuales. Solo se reordena al cambiar columna, sentido, carpetas primero u ocultos (el zoom no lo provoca). Los elementos nuevos o cambiados se recolocan solos.

**Windows:** `icu.dll` del sistema o `icu_collator`; no usar `StrCmpLogicalW` (orden distinto al de MOD-40).

### Filtros del listado

- **MOD-45** [C] Ocultos: si `view/showHidden` es falso (defecto) no se muestran, a ningún nivel ni en ninguna vista, incluidas las virtuales.
- **MOD-46** [C] Filtro rápido: subcadena del nombre sin distinguir mayúsculas (**sí** distingue tildes), texto sin recortar. Solo filtra el primer nivel, no el contenido de carpetas desplegadas.
- **MOD-47** [C] Límite de fecha: 0 cualquiera; 1 desde las 00:00 de hoy; 2 desde hace 7 × 24 h; 3 desde hace 30 días a esta hora; 4 desde el 1 de enero. Se aplica también a carpetas (por su propia fecha).
- **MOD-48** [C] Límite de tamaño (1 MB = 1 048 576 bytes siempre): 1 `< 1 MB`; 2 `> 1 MB`; 3 `> 100 MB`; 4 `> 1 GB` (comparaciones estrictas). Con cualquiera activo se ocultan **todas las carpetas**.
- **MOD-49** [C] Los límites se suman al filtro rápido y a la búsqueda, y solo afectan al primer nivel.
- **MOD-50** [C] Filtro del selector de archivos: un archivo pasa si cumple algún glob de nombre (sin distinguir mayúsculas, sobre el nombre entero) o algún patrón MIME (`image/*`); las carpetas siempre pasan; opción «solo carpetas» oculta todos los archivos; listas vacías = todo pasa. Se aplica a todos los niveles. Prueba: `*.png` acepta `foto.png` y `FOTO2.PNG`, y deja fuera `nota.txt`.

### Renombrar en el sitio y arrastrar

- **MOD-51** [C] Solo se edita el nombre. Se recortan espacios de los extremos; vacío o igual → no hace nada. Con `/` → «El nombre no puede contener «/».». Si el destino existe → «Ya existe «%1».». Fallo del sistema → «No se pudo renombrar: %1». Los mensajes salen en la barra de estado.
- **MOD-52** [C] Si va bien se registra en deshacer (y las etiquetas y destacados siguen al archivo), se actualizan nombre, oculto, clave de orden, ruta y MIME por extensión, y la fila sigue seleccionada.
- **MOD-53** [L] En rutas `admin://` se renombra en segundo plano con GIO (nunca pisa) y luego se actualiza; no va a deshacer.
- **MOD-54** [C] Al arrastrar se ofrecen las rutas sin repetir como `text/uri-list`. Soltar sobre una carpeta apunta a ella; sobre un archivo, a la carpeta que lo contiene; en el vacío, a la raíz. En lugares virtuales no se puede soltar en el vacío. El modelo solo emite la petición: copiar o mover es asíncrono y nunca quita filas por su cuenta.

**Windows:** además de `/`, rechazar `\ : * ? " < > |`, nombres reservados (`CON`, `NUL`…) y punto o espacio final; permitir cambiar solo mayúsculas (mismo archivo); arrastre con `CF_HDROP`/`IDataObject`.

### Git en el listado

- **MOD-55** [C] Se activa si hay `git` en el PATH (comprobado una vez), la ruta es local (empieza por `/`, no por `/run/user/`), y no es lugar virtual. Raíz = primer antecesor, empezando por la propia carpeta, que contenga `.git` (carpeta o archivo, por los *worktrees*).
- **MOD-56** [C] Orden exacta: `nice -n 10 git -C <carpeta> status --porcelain=v1 -z -b --untracked-files=normal -- .` con `LC_ALL=C` (se analiza la línea de rama) y `GIT_OPTIONAL_LOCKS=0` (no estorba al git del usuario). Código de salida ≠ 0: se ignora en silencio, sin marcas.
- **MOD-57** [C] Se lanza al entrar en la carpeta y 700 ms después del último cambio: filas añadidas o quitadas (no durante una búsqueda) o cambio de `.git/index` o `.git/HEAD` (solo si `.git` es carpeta). Uno a la vez: un cambio durante la ejecución pide solo una más. Un resultado de una carpeta que ya no es la actual se descarta y se relanza.
- **MOD-58** [C] Análisis: campos separados por NUL; `## ` = rama; los de menos de 4 caracteres se saltan; `XY ruta`; si X es `R` o `C`, el campo siguiente es el nombre viejo y se salta. Rutas relativas a la raíz del repositorio; cuenta en el total todo, pero solo marca el elemento de esta carpeta que contiene la ruta (una carpeta muestra el estado de lo que tiene dentro).
- **MOD-59** [C] Estado: `c` conflicto si XY contiene `U` o es `AA`/`DD`; `n` nuevo si es `??` o X es `A`; si no `m` modificado. Si un elemento reúne varios gana c > m > n. Los ignorados por git no se piden ni se colorean.
- **MOD-60** [C] Color del nombre en el primer nivel: `n` verde, `m` amarillo, `c` rojo del tema; tiene prioridad sobre oculto y roto.
- **MOD-61** [C] Resumen para la barra de estado: `rama ↑N ↓M  ·  cambios`; ↑ de `ahead N`, ↓ de `behind M`, solo si aparecen. Rama = hasta `...` y hasta el primer espacio; `No commits yet on X` → `X`; `HEAD (no branch)` → «sin rama». Cambios: «sin cambios», «1 cambio», «%1 cambios» (los de esta carpeta hacia abajo).
- **MOD-62** [C] Al cambiar de carpeta las marcas y el resumen se borran al momento. Al cerrar el panel se corta el git en marcha antes de destruir nada.

**Windows:** `git.exe` con `CREATE_NO_WINDOW|BELOW_NORMAL_PRIORITY_CLASS` en lugar de `nice`; las rutas de git llevan `/`.

### Dudas y posibles fallos

- Cambio perdido: si un aviso vence mientras la carpeta aún se lista, se borra la marca sin volver a listar (`fsmodel.cpp:467-471`); y la vigilancia empieza después del primer listado (`fsmodel.cpp:623`), así que lo creado entre medias no se ve. En Rust: vigilar antes de listar y volver a listar si hubo aviso.
- El error no se borra al actualizar con éxito (`m_error` solo se limpia al cambiar de raíz, `fsmodel.cpp:602-605`): tras arreglar permisos, F5 muestra los archivos con el mensaje de error encima.
- Empezar una búsqueda con la carpeta aún cargándose deja «Cargando…» para siempre: se descarta la entrega y nadie baja la marca (`fsmodel.cpp:990-1015`).
- La fusión no compara uid, gid ni destino del enlace (`fsmodel.cpp:700`): un `chown` o un enlace redirigido con igual fecha no se refleja.
- Desactivar el conteo de elementos no quita los números ya mostrados (los conserva la fusión, `fsmodel.cpp:699`) hasta salir de la carpeta; cambiar «mostrar ocultos» tampoco vuelve a contar.
- Vigilancia de `.git/index`: git lo sustituye con un *rename* y el vigilante lo pierde tras el primer cambio (comprobado con Qt 6.12: 3 sustituciones, 1 aviso); no se vuelve a poner mientras no se salga del repositorio (`pane.cpp:942-951`). En Rust: vigilar la carpeta `.git`.
- Las marcas de git se buscan por nombre también en los resultados de una búsqueda (`fsmodel.cpp:1355`): colorea archivos homónimos de otras carpetas.
- Renombrar una carpeta desplegada en el árbol deja a sus hijos sin índice ni vigilancia (`fsmodel.cpp:1200-1210`).
- Renombrar sobre el nombre de un enlace roto lo machaca (`exists` sigue enlaces, `fsmodel.cpp:1191`). En Rust: `renameat2(RENAME_NOREPLACE)`.
- Nombres que no son UTF-8 válido se decodifican con pérdida: se ven, pero luego no se pueden abrir ni renombrar. En Rust conviene conservar `OsString`.
- El filtro rápido distingue tildes («musica» no encuentra «Música»), la búsqueda no (`fsmodel.cpp:1318`). Parece un olvido.
- Con «carpetas primero» desactivado, ordenar por tamaño mezcla número de elementos con bytes.
- `docs/ESPECIFICACION.md` VIE-09 dice que los ignorados por git tienen color: el código no lo hace.

## Búsqueda

### Cuándo se busca

- **SRCH-01** [C] Barra de filtro: campo, conmutadores «Subcarpetas» y «Contenido», menú «Filtros» y cerrar. Texto de ayuda del campo: «Filtrar por nombre (Intro busca en subcarpetas)»; con Contenido: «Texto que contienen los archivos (aquí y en subcarpetas)». «Subcarpetas» empieza según `searchRecursiveDefault` (no) y se oculta en lugares virtuales y de administrador.
- **SRCH-02** [C] Sin «Subcarpetas», escribir aplica el filtro rápido (MOD-46) a cada tecla. Con «Subcarpetas», busca 350 ms después de la última tecla, si el texto recortado tiene ≥ 2 caracteres (≥ 3 con «Contenido»).
- **SRCH-03** [C] Intro activa «Subcarpetas» y busca al momento con cualquier longitud > 0. Activar «Subcarpetas» con texto escrito busca al momento. Activar «Contenido» activa «Subcarpetas»; desactivar «Subcarpetas» desactiva «Contenido» y vuelve al listado con el texto como filtro rápido. En lugares virtuales Intro no hace nada: solo se filtra.
- **SRCH-04** [C] Cerrar la barra: borra texto y límites, quita «Contenido», deja «Subcarpetas» en su valor por defecto y, si se estaba buscando, vuelve a listar la carpeta.
- **SRCH-05** [C] Menú «Filtros», secciones y entradas de elección única: «Modificado»: En cualquier fecha, Hoy, Últimos 7 días, Últimos 30 días, Este año; «Tamaño»: Cualquier tamaño, Menos de 1 MB, Más de 1 MB, Más de 100 MB, Más de 1 GB. El botón muestra lo activo: «Filtros: hoy · > 1 MB».

### Búsqueda por nombre

- **SRCH-06** [C] Empezar una búsqueda cancela la anterior, vacía la lista y sustituye el modelo por una lista plana bajo la misma raíz. Los resultados van llegando; su ruta completa se guarda con cada uno.
- **SRCH-07** [C] Corre en un hilo propio desechable, nunca de un grupo reutilizable (bajar la prioridad es irreversible para un usuario normal). [L] nice 19 y clase de E/S *idle* (`ioprio_set`, clase 3), solo para ese hilo.
- **SRCH-08** [C] Recorrido **en anchura** (lo cercano sale antes). No entra en enlaces a carpetas (evita bucles), pero el propio enlace puede ser resultado. Carpetas que no se pueden abrir: se saltan sin decir nada. Ocultos (archivos y carpetas enteras) solo si se muestran los ocultos en ese momento.
- **SRCH-09** [L] No entra en `/proc`, `/sys`, `/dev`, `/run/user`, `/var/lib/docker` ni `/snap` (ni debajo), salvo que la búsqueda empiece dentro de una de ellas.
- **SRCH-10** [C] Si el patrón contiene `*`, `?` o `[`: glob sobre el **nombre completo**, sin distinguir mayúsculas pero sí tildes. Si no: subcadena sin distinguir mayúsculas **ni tildes**.
- **SRCH-11** [C] Plegado para comparar: descomponer en NFD, quitar marcas no espaciadoras (categoría Mn), pasar a minúsculas. «musica» encuentra «Música»; «nino», «niño». Se pliegan patrón y nombre. Si ambos son ASCII se compara directamente sobre bytes; el nombre solo se decodifica cuando hace falta.
- **SRCH-12** [C] Los datos del elemento (`stat`, MIME) solo se leen para los que coinciden. A diferencia del listado, un resultado sin extensión sí se abre en ese mismo hilo para averiguar su tipo.
- **SRCH-13** [C] Entrega por lotes: al coincidir un elemento, si el lote tiene ≥ 300 o han pasado > 150 ms desde la última entrega. Estado: «Buscando… %1 resultados» y al final «%1 resultados»; sin ninguno, «Sin resultados» en el centro.
- **SRCH-14** [C] Límite de **20 000** resultados. Por nombre se comprueba entre carpeta y carpeta (puede pasarse un poco); se para y se da por terminada.
- **SRCH-15** [C] Cancelar (otra búsqueda, cerrar el filtro, cambiar de carpeta, cerrar el panel) es una marca atómica que se mira en cada carpeta y en cada bloque leído; una búsqueda cancelada no emite «terminado».
- **SRCH-16** [L] Leer directorios con `getdents64` y búfer de 64 KiB, usando el tipo de la entrada y `stat` solo si el sistema de archivos no lo da. Unas 6 veces más ligero que `find`.
- **SRCH-17** [C] Los resultados no se vigilan ni cambian con F5. Se ordenan, filtran por límites y seleccionan como una carpeta; la columna Tipo pasa a «Ubicación».

### Búsqueda en el contenido

- **SRCH-18** [C] `rg --files-with-matches --null --ignore-case --fixed-strings --no-messages --max-filesize 50M [--hidden] -- <texto> <carpeta>`; `--hidden` solo si se muestran los ocultos. Lanzado desde el hilo de prioridad mínima, que hereda. Salta binarios y lo que oculte `.gitignore`.
- **SRCH-19** [C] Salida: rutas separadas por NUL; mismos lotes que SRCH-13; se espera la salida en tramos de 200 ms mirando la cancelación. Al cancelar o llegar a 20 000: se mata y se espera como mucho 1 s. El texto es literal, no una expresión, y distingue tildes.

**Windows:** `THREAD_MODE_BACKGROUND_BEGIN` baja CPU y E/S del hilo; recorrer con `FindFirstFileExW(FindExInfoBasic, LARGE_FETCH)`, sin entrar en reparse points; excluir `$Recycle.Bin` y `System Volume Information`; `rg.exe` sin ventana y con prioridad IDLE; rutas con `\`.

### Dudas y posibles fallos

- Un lote pequeño solo se entrega al encontrar otro resultado o al terminar (`fsmodel.cpp:862, 913`): un único resultado temprano no aparece hasta acabar el recorrido. Conviene un vaciado por tiempo.
- Sin `rg` instalado, «Contenido» dice «0 resultados» sin explicar nada (`fsmodel.cpp:839-877`); tampoco se oculta el botón.
- Al llegar a 20 000 no se avisa de que hay más.
- Buscando desde `/`, la ubicación sale «.etc» en vez de «./etc» (`fsmodel.cpp:1093`).
- Los archivos borrados o mandados a la papelera desde los resultados siguen en la lista (actualizar no hace nada en modo búsqueda, `fsmodel.cpp:564`).

## Miniaturas

### Qué tiene miniatura

- **THB-01** [C] Según tipo y ajustes (todas activas por defecto):

| Tipo | Ajuste | Límite de tamaño |
|---|---|---|
| `image/*` salvo `image/x-xcf` | `thumbs/enabled` | `thumbs/maxMB` × 1 048 576 bytes (defecto 50) |
| `application/pdf` | `thumbs/pdf` | el mismo |
| Office (THB-25) | `thumbs/pdf` | el mismo |
| EPUB, cómics y tipos de letra | `thumbs/books` | ninguno (tipos de letra: 64 MiB al generarla) |
| `video/*` | `thumbs/videos` | ninguno |
| Audio: `audio/mpeg`, `audio/flac`, `audio/mp4`, `audio/x-m4a` | `thumbs/videos` | ninguno |

- **THB-02** [C] Cómics: `application/vnd.comicbook+zip`, `application/vnd.comicbook-rar`, `application/x-cbz`, `-cbr`, `-cb7`, `-cbt`. Tipos de letra: `font/ttf`, `font/otf`, `font/collection`, `font/woff`, `font/woff2`, `application/x-font-ttf`, `application/x-font-otf`. EPUB: `application/epub+zip`.
- **THB-03** [C] En el listado nunca se piden para carpetas, rutas remotas o de administrador, ni archivos ilegibles (una miniatura vieja taparía la X roja).

### Petición y prioridad

- **THB-04** [C] Se pide al pintar: devuelve la imagen si está en memoria o, si no, nada (o la vista previa EXIF) y encola el trabajo; al estar lista avisa con la ruta y se repinta solo ese elemento. Clave: `ruta|fecha de modificación en segundos`.
- **THB-05** [C] Hilos: máx(2, núcleos lógicos − 1), a nice 10. La última petición se atiende primero (prioridad creciente), para que lo que está a la vista salga antes.
- **THB-06** [C] Al empezar un trabajo, si hace ≥ 2500 ms que nadie pinta ese elemento, se abandona sin marcarlo como fallido; el siguiente pintado lo vuelve a pedir.
- **THB-07** [C] Memoria: caché LRU de 96 MB de imágenes (coste = ancho × alto × 4, en KB, mínimo 1). 2 s después de vaciarse la cola se devuelve al sistema la memoria liberada (`malloc_trim` en glibc).
- **THB-08** [C] Al salir se vacía la cola y se espera como mucho 5 s.

### Caché en disco

- **THB-09** [L] Caché freedesktop, compartida con Nautilus: `cache/thumbnails/<tamaño>/<md5>.png`, con md5 en hexadecimal minúsculo del URI `file://` del archivo.
- **THB-10** [L] Codificación del URI (debe coincidir byte a byte): UTF-8 con `%XX` en mayúsculas para espacio, `" # % ; < > ? [ \ ] ^ { | }`, acento grave, controles y no ASCII; sin escapar `! $ & ' ( ) * + , - . / : = @ _ ~`, letras y cifras. La ruta es la del elemento, sin resolver enlaces.
- **THB-11** [L] Se busca en `large`, `x-large` y `normal`, en ese orden; vale la primera cuyo `Thumb::MTime` sea **igual** a la fecha en segundos. Da igual qué programa la hizo. No se reescala.
- **THB-12** [L] Lectura de `Thumb::MTime`: primeros 64 KiB del PNG; comprobar firma; recorrer bloques desde el byte 8 hasta `IDAT`/`IEND` o uno que no quepa; aceptar `tEXt` (`clave\0valor`) e `iTXt` sin comprimir (`clave\0` indicador=0, método, `idioma\0`, `clave traducida\0`, valor); valor entero. Se lee a mano porque el lector de Qt parte el texto en el primer `:` y la clave no coincidía nunca: se rehacían todas las miniaturas en cada visita.
- **THB-13** [L] Se guarda en `large` (256 px): PNG con compresión ligera, textos `Thumb::URI`, `Thumb::MTime`, `Software=Luna`; se escribe en `<destino>.luna-tmp`, permisos 0600 y se renombra encima. La imagen se entrega a la interfaz **antes** de escribirla.
- **THB-14** [L] Si no se pudo generar: PNG de 1×1 con los mismos textos en `cache/thumbnails/fail/luna-1.0/<md5>.png`; si existe, no se vuelve a intentar. En memoria también se recuerda el fallo por clave.
- **THB-15** [C] Orden de un trabajo: ¿sigue haciendo falta? → caché en disco → marca de fallo → vista previa EXIF → generar → entregar → escribir.
- **THB-16** [C] Pruebas: imagen 800×600 → miniatura de 256 px de ancho en `large`; segunda visita con la memoria vacía reutiliza el mismo archivo (mismo inodo); cambiar la fecha del original la rehace.

### Generadores (máximo 256×256, proporción conservada, nunca se amplía)

- **THB-17** [C] Vista previa EXIF: solo `image/jpeg`, `image/tiff` e `image/x-*`; miniatura incrustada si su lado mayor ≥ 96 px; se gira según la orientación 3 → 180°, 6 → 90°, 8 → 270° (las demás, sin girar). Se muestra mientras llega la real y no se guarda.
- **THB-18** [C] Imagen: se decodifica ya reducida a 256 si es mayor, aplicando la orientación EXIF. Vale cualquier formato que sepa leer la biblioteca de imágenes (incluido SVG; AVIF, JXL o HEIF si hay complemento).
- **THB-19** [C] PDF: página 1, con suavizado, a `72 × 256 / lado mayor en puntos` ppp. Bloqueado con contraseña o sin páginas: fallo.
- **THB-20** [C] Vídeo y audio (carátula): `ffmpegthumbnailer -i <archivo> -o <tmp>/luna-thumb-XXXXXX.png -s 256 -c png -t 15%`; 15 s de plazo; salida ≠ 0: fallo.
- **THB-21** [C] Cómic: lista el comprimido (máx. 5000 entradas); páginas = entradas no cifradas con extensión `.jpg .jpeg .png .webp .gif .bmp .avif .jxl` (sin distinguir mayúsculas) cuya ruta no contiene `__MACOSX`; la primera en orden natural; lee hasta 40 MiB.
- **THB-22** [C] Ese orden natural no depende del idioma: recorrer las dos cadenas; si en ambas hay una cifra, comparar los números enteros sin ceros a la izquierda (primero por longitud, luego por texto); si no, carácter a carácter sin mayúsculas; si una acaba, gana la de menos resto. `page2` antes que `page10`.
- **THB-23** [C] EPUB: `META-INF/container.xml` (máx. 1 MiB) → primer `rootfile/@full-path`; en ese OPF (máx. 4 MiB), el `item` con `cover-image` entre sus `properties`; si no, `<meta name="cover" content="id">` y el `item` con ese id. El `href` se decodifica (`%XX`) y se resuelve respecto a la carpeta del OPF. Si falta o no es imagen por extensión: la primera imagen del archivo cuyo nombre contenga «cover»; si no, la primera imagen. Lee hasta 40 MiB.
- **THB-24** [C] Tipo de letra: tarjeta de 256×256, fondo `#f6f5f1`; «Aa» en esa letra a 117 px, color `#222222`, centrado en los 184 px de arriba; debajo, nombre de la familia a 23 px, `#555555`, centrado en 224×51 desde (16, 184), hasta dos líneas y elidido a 448 px.
- **THB-25** [C] Office = `application/vnd.openxmlformats-officedocument.*`, `application/vnd.oasis.opendocument.*`, `application/msword`, `application/vnd.ms-word*`, `application/vnd.ms-excel*`, `application/vnd.ms-powerpoint*`, `application/rtf`, `text/rtf`. La miniatura es la imagen incrustada: primera válida de `docProps/thumbnail.jpeg`, `docProps/thumbnail.jpg`, `docProps/thumbnail.png`, `Thumbnails/thumbnail.png` (máx. 8 MiB); si no, la página 1 del PDF que ya hubiera hecho la vista previa. **Nunca** se lanza LibreOffice para una miniatura: una carpeta de documentos tardaría minutos.

### PDF de documentos de Office (para la vista previa)

- **THB-26** [C] Caché `cache/luna/office/<sha1>.pdf`, sha1 hexadecimal de `ruta absoluta|tamaño|fecha en milisegundos`. Si existe, vale.
- **THB-27** [C] Conversión: `soffice -env:UserInstallation=file://<cache>/luna/office/profile --headless --norestore --nolockcheck --convert-to pdf --outdir <cache>/luna/office/convert-XXXXXX <archivo>`. Perfil propio para no chocar con un LibreOffice abierto; **una a la vez** en todo el programa (bloquea su perfil).
- **THB-28** [C] Tras esperar turno se vuelve a mirar la caché y se pregunta si la vista previa sigue en ese archivo; si no, se abandona. Plazo 120 s; luego se mata y da «LibreOffice tardó demasiado.». Si no aparece `<nombre sin la última extensión>.pdf`, el error es la salida de error de soffice.
- **THB-29** [C] Tras cada conversión, si los PDF suman más de 300 MiB se borran los más antiguos por fecha hasta bajar. La carpeta temporal se borra siempre.

### Primeras líneas de texto

- **THB-30** [C] Tienen «asomo» (primeras líneas en la tarjeta): `text/*` y `application/` + `json`, `xml`, `x-yaml`, `yaml`, `toml`, `javascript`, `x-shellscript`, `x-desktop`, `sql`, `x-php`, `x-perl`, `x-ruby`, `x-mswinurl`, `x-zerosize`, `x-subrip`, `x-pem-key`, `pgp-keys`. Exige `thumbs/enabled`, tamaño > 0, legible, no remoto ni de administrador.
- **THB-31** [C] Se leen 2048 bytes en segundo plano (mismo grupo de hilos que las miniaturas). Si hay un byte 0: no es texto. UTF-8; tabulador → 4 espacios; quitar espacios finales; saltar líneas vacías iniciales y quitar las finales; cortar a 64 caracteres; máx. 16 líneas. `"\n\nuno\n\tdos  \n\n"` → `["uno", "    dos"]`.
- **THB-32** [C] Caché de 4000 archivos en memoria con la clave de THB-04, incluidas las respuestas vacías; solo se avisa si hay líneas.

**Windows:** no hay caché freedesktop: o bien `IShellItemImageFactory`/`IThumbnailCache` (reutiliza la del Explorador y sus códecs) o caché propia en `%LOCALAPPDATA%\luna\thumbnails` con el mismo formato; `THREAD_MODE_BACKGROUND_BEGIN` en vez de nice; `soffice.com`/`.exe` buscado también en el registro; textos en UTF-16 con BOM son comunes: no tratarlos como binarios.

### Dudas y posibles fallos

- La marca de fallo no compara la fecha (`thumbs.cpp:458`): una imagen a medio descargar que falla una vez se queda sin miniatura para siempre aunque luego esté completa; igual si faltaba `ffmpegthumbnailer`. En Rust: validar también su `Thumb::MTime` y no marcar fallo si falta el programa.
- Por lo mismo, un documento de Office sin imagen incrustada queda marcado como fallido antes de que la vista previa haga su PDF, y la segunda vía de THB-25 no llega a usarse nunca si el documento ya se listó.
- Las carpetas de la caché se crean con permisos normales; la norma freedesktop pide 0700.
- `docs/ESPECIFICACION.md` THU-03 dice «tres hilos»: son núcleos − 1 (mínimo 2).
- El corte a 2048 bytes puede partir un carácter UTF-8 y dejar `�` en la última línea.

## Lugares virtuales

### Comunes

- **VIRT-01** [C] Son `recent:///`, `starred:///` y `tag:///N` (N de 0 a 6; otra cosa no es un lugar). Se navega a ellos como a carpetas (historial, pestañas, sesión) y se pueden escribir en la barra de ruta.
- **VIRT-02** [C] Nombres: «Recientes», «Destacados», el del color, «Papelera» (`data/Trash/files`), «Carpeta personal» (`home`), «/ (administrador)» para `admin:///`, `/` para la raíz; si no, el último tramo de la ruta. Se usan en pestañas, título de ventana y migas.
- **VIRT-03** [C] Se muestran como una lista plana: en segundo plano se comprueba cada ruta; las que no existen se **omiten de la lista pero no se olvidan** (reaparecen si vuelven); un enlace roto sí se muestra. La columna Tipo es «Ubicación» con la ruta absoluta.
- **VIRT-04** [C] El orden mostrado es el del panel (por nombre por defecto), no el de antigüedad. Los ocultos siguen la regla general.
- **VIRT-05** [C] Vacíos: «No has abierto archivos últimamente»; «Nada destacado todavía: clic derecho → Destacar»; «Nada lleva esta etiqueta: clic derecho → Etiqueta».
- **VIRT-06** [C] Subir desde un lugar virtual o la papelera lleva a la carpeta personal. F5 y el fin de cualquier trabajo (copiar, mover, eliminar…) rehacen la lista conservando la selección.
- **VIRT-07** [C] No disponible para el propio lugar: búsqueda en subcarpetas y contenido, git, espacio libre, pegar, nueva carpeta o archivo, terminal, duplicados, comparar, extraer, comprimir, cifrar, crear enlace, marcador y propiedades de la carpeta. Con **un** elemento seleccionado el menú añade, tras «Copiar ruta», «Abrir la carpeta que lo contiene» (entra y lo deja seleccionado). Las órdenes sobre los elementos (abrir, terminal en una carpeta seleccionada, cortar, copiar, papelera…) siguen disponibles salvo las citadas.

### Recientes

- **VIRT-08** [C] Se apunta un archivo al abrirlo desde Luna: con la aplicación por defecto, «Abrir con» o «Otra aplicación…». No se apuntan carpetas, programas ejecutados, copias de administrador ni lo elegido en el selector de archivos.
- **VIRT-09** [C] Guardado en `[recent] files`, lista de `milisegundos|ruta`, lo último primero, sin repetir ruta, máx. 200.
- **VIRT-10** [L] Se mezcla con `data/recently-used.xbel` de GTK, **solo lectura**: cada `bookmark` con `href` local, con la fecha mayor de `added`, `modified` y `visited` (primeros 19 caracteres, en UTC; ausente = 0).
- **VIRT-11** [C] Resultado: todo ordenado por fecha descendente (estable, lo de Luna antes en empate), sin repetir, solo archivos que existen y no son carpetas, hasta 200.
- **VIRT-12** [C] No se puede soltar nada sobre Recientes. No hay orden para vaciar la lista.

**Windows:** carpeta conocida `FOLDERID_Recent` (accesos `.lnk`) como fuente de solo lectura en lugar del xbel; opcional `SHAddToRecentDocs`.

### Destacados

- **VIRT-13** [C] `[starred] paths`, lista de rutas, lo último destacado primero. Archivos y carpetas.
- **VIRT-14** [C] Menú: «Quitar de destacados» si **toda** la selección lo está; si no, «Destacar» (añade los que falten). Soltar archivos sobre Destacados en la barra lateral los destaca, no los mueve; los de administrador se rechazan.
- **VIRT-15** [C] Mover o renombrar dentro de Luna (también en lote, deshacer y rehacer) actualiza la ruta: la propia o el prefijo si está dentro de una carpeta movida; se quitan repetidos. Copiar no copia la marca. Los cambios hechos fuera no se siguen.
- **VIRT-16** [C] Un cambio refresca los paneles que muestran Destacados.

### Papelera

- **VIRT-17** [L] Es la carpeta real `data/Trash/files`, listada y vigilada como cualquier otra, con los nombres que tienen dentro (`foto.2.jpg`). Solo la papelera personal: no muestra las `.Trash-UID` de otros discos.
- **VIRT-18** [C] Encima de la lista: «Papelera: los elementos se pueden restaurar a su ubicación original.» y el botón «Vaciar papelera», que pregunta «¿Eliminar definitivamente todo lo que hay en la papelera?» (Sí/No). Vacía: «La papelera está vacía».
- **VIRT-19** [C] Menú sobre elementos, en orden: «Restaurar», «Eliminar definitivamente», separador, «Propiedades» (Alt+Intro). En el vacío, solo «Vaciar papelera». Abrir un archivo muestra sus propiedades; abrir una carpeta entra.
- **VIRT-20** [L] Ubicación original: línea `Path=` (decodificada `%XX`) de `data/Trash/info/<nombre>.trashinfo`.

**Windows:** Papelera de reciclaje mediante el Shell (`FOLDERID_RecycleBinFolder`, `IShellItem`, `System.Recycle.DeletedFrom`); restaurar con el verbo `undelete`, vaciar con `SHEmptyRecycleBin`; abarca todos los discos.

### Formato de las listas en `luna.conf`

- **VIRT-21** [C] Para conservar los datos actuales hay que leer el INI de Qt: valores separados por `, `; entre comillas dobles si contienen `,`, `;` o `=`; `\\` y `\"` escapados; UTF-8; lista vacía = `@Invalid()`; un solo elemento va como texto suelto. Ej.: `paths=/a b, "/c,d", "/ñ;x", /q\"w`.

### Dudas y posibles fallos

- Los recientes se comprueban uno a uno en el hilo de la interfaz (`places.cpp:121-154`): con rutas en un servidor caído, Luna se queda parada.
- Recientes se ve ordenado por nombre, no por fecha de apertura; cuesta creer que sea lo querido.
- Mandar a la papelera desde un lugar virtual no quita el elemento de la lista hasta pulsar F5: la papelera no es un trabajo y el modelo ignora la actualización en listas planas (`pane.cpp:1641`, `fsmodel.cpp:564`).
- «Vaciar papelera» del menú contextual **no pide confirmación** (`pane.cpp:2243`); el botón sí.

## Etiquetas de color

- **TAG-01** [C] Siete, por índice: 0 «Rojo», 1 «Naranja», 2 «Amarillo», 3 «Verde», 4 «Azul», 5 «Morado», 6 «Gris» (inglés: Red, Orange, Yellow, Green, Blue, Purple, Grey). Colores del tema: red, orange, yellow, green, blue, magenta, fgDim. Como mucho una por ruta, en archivos y carpetas.
- **TAG-02** [C] `[tags] paths`, lista de `índice|ruta`, lo último etiquetado primero. Al leer se descartan índices no válidos, rutas vacías y repetidas (gana la primera). Se guarda al momento.
- **TAG-03** [C] Poner otro color sustituye al anterior y pasa la ruta al principio; poner el mismo no cambia nada. Quitar = índice negativo.
- **TAG-04** [C] Sigue a movimientos y renombrados igual que VIRT-15. Copiar no copia la etiqueta. Borrar no la olvida.
- **TAG-05** [C] Submenú «Etiqueta» (después de «Destacar», para cualquier selección; no en la papelera ni como administrador): los 7 colores con su punto, marcado el que tenga **toda** la selección; separador; «Quitar etiqueta», activo si algún elemento tiene una. Icono del submenú: el color común o, si no hay, azul.
- **TAG-06** [C] Barra lateral: sección «Etiquetas», solo con colores en uso y solo si se muestra «Lugares», en orden de índice; se rehace al aparecer o desaparecer un color. Clic → lista lo que lo lleva. Soltar archivos encima pone la etiqueta (no mueve); los de administrador se rechazan.
- **TAG-07** [C] Punto: círculo del color con borde del color de fondo del tema de grosor máx(1,5; 16 % del diámetro), siempre opaco aunque el elemento esté atenuado. En iconos normales, en la esquina superior derecha de la imagen (2 px hacia dentro), diámetro 18 % del icono entre 8 y 16 px. En las tarjetas, TIL-11. En compacta, listas, árbol y columnas, 6 px detrás del nombre, 42 % del alto del texto entre 6 y 10 px, sin salirse de la celda.
- **TAG-08** [C] Icono del menú y la barra lateral: círculo de 60 % del lado, centrado.
- **TAG-09** [C] Al cambiar: los paneles en un lugar `tag:///` se rehacen; los demás solo repintan.

**Windows:** igual; comparar rutas sin distinguir mayúsculas.

### Dudas y posibles fallos

- Intercambiar dos nombres en lote (a↔b) con ambos etiquetados pierde una etiqueta: al procesar el primero pisa al segundo en el mapa (`tags.cpp:123-142`), y en disco queda como «Rojo». En Rust: calcular todos los destinos y aplicar de golpe.
- Tras borrar definitivamente lo último de un color, la sección lateral sigue mostrando ese color con la lista vacía.

## Agrupar la vista de iconos

- **GRP-01** [C] `view/groupBy`: 0 sin agrupar (defecto), 1 por tipo, 2 por fecha de modificación. Solo en la vista de iconos; las demás lo ignoran. Se cambia en Ajustes y en el submenú del fondo «Agrupar por» (Sin agrupar, Tipo, Fecha de modificación), que solo sale en iconos.
- **GRP-02** [C] Por tipo, en este orden: Carpetas, Imágenes, Vídeos, Música, Documentos, Hojas de cálculo, Presentaciones, Código, Comprimidos, Imágenes de disco, Paquetes, Programas, Tipos de letra, Bases de datos, Otros. La clase sale del MIME:
  - `inode/directory` carpeta; `image/` imágenes; `video/` vídeos; `audio/` música; `font/` o que contenga `font`, tipos de letra.
  - **Documentos:** `application/pdf`, `msword`, `vnd.ms-word`, `rtf`, `epub+zip`, `vnd.apple.pages`, `x-abiword`, `x-fictionbook+xml`, `vnd.oasis.opendocument.text`, `vnd.openxmlformats-officedocument.wordprocessingml.document`; `text/rtf`, `markdown`, `x-log`, `x-readme`, `x-rst`, `x-authors`, `x-changelog`, `x-copying`.
  - **Hojas:** `text/csv`, `text/tab-separated-values`, `application/vnd.ms-excel`, `vnd.apple.numbers`, `x-gnumeric`, `vnd.oasis.opendocument.spreadsheet`, `vnd.openxmlformats-officedocument.spreadsheetml.sheet`.
  - **Presentaciones:** `application/vnd.ms-powerpoint`, `vnd.apple.keynote`, `vnd.oasis.opendocument.presentation`, `vnd.openxmlformats-officedocument.presentationml.presentation`.
  - **Bases de datos:** `application/vnd.sqlite3`, `x-sqlite3`, `x-sqlite2`, `vnd.ms-access`, `x-msaccess`, `x-dbf`, `x-lmdb`.
  - **Paquetes:** `application/x-rpm`, `vnd.debian.binary-package`, `x-alpm-package`, `vnd.appimage`, `vnd.flatpak`, `vnd.flatpak.ref`, `vnd.flatpak.repo`, `x-msi`, `vnd.snap`.
  - **Discos:** `application/x-iso9660-image`, `x-cd-image`, `vnd.efi.img`, `vnd.efi.iso`, `x-apple-diskimage`, `x-qemu-disk`, `x-vmdk-disk`, `x-vhdx-disk`, `x-vhd-disk`, `x-nrg`, `x-cue`, `x-raw-disk-image`.
  - **Comprimidos:** `application/zip`, `x-tar`, `gzip`, `x-xz`, `x-bzip2`, `zstd`, `x-lz4`, `x-lzip`, `x-lzma`, `x-7z-compressed`, `vnd.rar`, `x-rar`, `x-cpio`, `x-compressed-tar`, `x-xz-compressed-tar`, `x-zstd-compressed-tar`, `x-bzip2-compressed-tar`, `x-bzip-compressed-tar`, `java-archive`.
  - **Programas:** `application/x-executable`, `x-pie-executable`, `x-sharedlib`, `x-msdownload`, `x-dosexec`, `x-mach-binary`, `x-object`, `x-shellscript`, `x-desktop`.
  - **Código:** `application/json`, `javascript`, `xml`, `x-yaml`, `toml`, `x-php`, `sql`; `text/html`, `css`, `javascript`.
  - Si no está en las listas: empieza por `text/x-` o `text/rust`, o contiene `script` o `source` → código; otro `text/` → documentos; lo demás → otros.
- **GRP-03** [C] Por fecha, con medianoche local: «Hoy» (y fechas futuras); «Ayer»; «Esta semana» (desde hace 6 días a las 00:00); «Este mes» (desde el día 1); «Este año»; luego un grupo por año, con su número, hasta 1970; «Sin fecha» lo anterior. Las carpetas también se agrupan por su fecha. Solo aparecen grupos con elementos.
- **GRP-04** [C] El orden de los grupos es fijo aunque se ordene en descendente; dentro de cada uno rige MOD-42.
- **GRP-05** [C] Colocación: misma celda que sin agrupar; columnas = máx(1, (ancho − 2·margen) / ancho de celda), margen 4 px, rejilla centrada. Cada grupo empieza con un encabezado de alto 2 × alto de línea + 8 y en fila nueva. Los elementos van centrados en horizontal y pegados arriba en su celda.
- **GRP-06** [C] Encabezado: nombre en negrita, a 10 px el número de elementos en gris, y debajo una línea de 1 px (`muted`); 6 px de margen a los lados.
- **GRP-07** [C] Teclado: ←/→ anterior y siguiente; ↑/↓ a la fila contigua (salta encabezados), al elemento de columna más cercana; Inicio y Fin; RePág/AvPág una altura de ventana. Sin elemento actual, al primero.
- **GRP-08** [C] Al desplazar hasta un elemento de la primera fila de un grupo se ve también su encabezado. Paso de la barra: 1/4 de celda. Nunca hay desplazamiento horizontal.
- **GRP-09** [C] Arrastrar desde el vacío dibuja el rectángulo de selección (borde de acento, relleno acento con alfa 40/255) y selecciona lo que toca, también a través de encabezados. Pulsar un encabezado cuenta como vacío.
- **GRP-10** [C] Prueba: carpeta, PNG y `.txt` de hoy y `.txt` de 2001 → por tipo, 3 grupos; por fecha, 2: «Hoy» y «2001».

### Dudas y posibles fallos

- Los límites de los días se recalculan al aplicar ajustes o cambiar de modo, no a medianoche: una ventana abierta sigue llamando «Hoy» a lo de ayer.
- «Ayer» y «Esta semana» restan 86 400 s por día: con cambio de hora se desvían 1 h (`fsmodel.cpp:1423-1424`).

## Tarjetas (estilo de iconos «Files»)

- **TIL-01** [C] Se usan en la vista de iconos con `iconStyle` = 2. Caja del dibujo para un icono de lado `s` (32, 48, 64, 96, 128, 192): ancho redondeo(4s/3), alto `s`. 96 → 128×96.
- **TIL-02** [C] Celda: ancho máx(redondeo(1,4 × ancho de caja) + 8, 152); alto 10 + caja + 9 + 2 líneas de nombre + 2 + línea de detalle + 26. (Sin tarjetas: máx(s + 60, 128) × (s + 3 líneas + 22)).
- **TIL-03** [C] Debajo, el nombre en un máximo de 2 líneas centradas, elidido por la derecha (en los iconos normales, 3 líneas y elidido por el medio); color de acento si está seleccionado. Después, en gris y al 88 % del tamaño de letra (mín. 6 pt): carpeta «Vacía» o «N elementos» (nada hasta contarla); archivo `tamaño · dd/MM/yy`.
- **TIL-04** [C] Carpeta: ancho `w` = mín(ancho de caja, alto / 0,74), alto 0,74 w, 1 px hacia dentro. Pestaña arriba a la izquierda: alto 7,5 %, ancho 34 %, caída en diagonal de 1,1 × su alto; el cuerpo ocupa todo el ancho. Radio: 0 si «Redondez» es 0; si no mín(redondez + 2; 6 % de w), limitado al alto de la pestaña y a 1/6 del ancho. Relleno `folderFill`; con el ratón encima, mezclado con un 6 % del color del texto; seleccionada, con un 30 % de acento y borde de acento de 1,5 px.
- **TIL-05** [C] Archivo con miniatura: entera y centrada, escalada a la caja; un **vídeo** llena la caja (3 % menos arriba y abajo) recortando lo que sobre. Esquinas redondeadas mín(redondez + 2; 12 % del lado menor), 0 si la redondez es 0. Borde: 1 px del texto al 35 % con el ratón encima; 2,5 px de acento si está seleccionado.
- **TIL-06** [C] Vídeo: en el centro, placa cuadrada del color de fondo al 72 %, lado máx(14; 33 % del alto), con un triángulo de reproducción al 56 % (mín. 8 px).
- **TIL-07** [C] Archivo de texto con asomo (THB-30): cuadro de lado mín(94 % del alto, ancho) centrado con las líneas en monoespaciada de máx(4; ancho / 13,5) px, texto al 82 %, margen 8 % (4,8 % a la derecha), recortadas; solo líneas que caben enteras.
- **TIL-08** [C] Resto: el mismo cuadro con el dibujo de líneas de su clase (GRP-02) al 40 % del ancho (mín. 10 px), teñido; si el cuadro mide ≥ 44 px, subido un 3 % y con la extensión en una etiqueta abajo a la izquierda: negrita de máx(7; 10,5 % del ancho) px, fondo del color de la clase, texto del color de fondo, radio 2 (0 si no hay redondez). Un `text/*` con bit de ejecución del dueño se dibuja como programa.
- **TIL-09** [C] Cuadro: relleno del texto al 6 % y borde al 9 %; con el ratón 11 % y 16 %; seleccionado, acento al 30 % con borde de 2 px.
- **TIL-10** [C] Colores de clase: amarillo paquetes y discos; naranja comprimidos, presentaciones y bases de datos; verde hojas; azul documentos; cian código; magenta imágenes y música; rojo vídeos y programas; gris el resto.
- **TIL-11** [C] Encima: si es ilegible, disco rojo con X del color de fondo abajo a la derecha, diámetro 30 % del alto entre 10 y 30 px, sobresaliendo un 20 %; si tiene etiqueta, punto arriba a la derecha, 16 % del alto entre 9 y 16 px. Los ocultos se dibujan al 55 % de opacidad.
- **TIL-12** [C] Extensión de la etiqueta: lo que sigue al último punto, en mayúsculas y hasta 4 caracteres. Nada si el punto es el primero o el último carácter, si la extensión pasa de 10 caracteres o si tiene algo que no sea letra, cifra, `+`, `-` o `_`. `copia.tar.gz` → `GZ`; `x.AppImage` → `APPI`; `.bashrc`, `Makefile`, `raro.` y `1. Introducción al tema` → nada.
- **TIL-13** [C] El tamaño del elemento reserva sitio para el detalle aunque aún no se sepa, y nunca supera la celda; los huecos entre elementos cuentan como fondo (menú y selección por rectángulo).
- **TIL-14** [C] Los dibujos de línea ya teñidos se cachean por nombre, color, tamaño, escala de pantalla y redondez.

## Ir a una carpeta (Ctrl+P)

- **JMP-01** [C] Diálogo modal «Ir a una carpeta», ancho máx(560, mitad de la ventana), alto 420. Campo con ayuda «Escribe partes de la ruta, p. ej. «luna src»», lista y pie: «Carpetas frecuentes de zoxide y tus marcadores  ·  Intro abre  ·  Esc cierra», o sin zoxide «Tus marcadores (instala zoxide para recordar las carpetas que visitas)».
- **JMP-02** [C] Fuentes, en este orden y sin repetir ruta: (1) `zoxide query --list --score` (espera máx. 1500 ms), líneas `puntuación ruta`; (2) marcadores locales de `home/.config/gtk-3.0/bookmarks`, puntuación 1,0; (3) subcarpetas directas no ocultas de `home` y de cada marcador, 0,5. Solo carpetas que existen. Orden estable por puntuación descendente.
- **JMP-03** [C] Búsqueda: texto y rutas plegados como SRCH-11 y separado por espacios; **todas** las palabras deben aparecer en la ruta, en cualquier orden. Rango 0: la carpeta se llama exactamente como alguna palabra; 1: su nombre contiene alguna; 2: el resto. Dentro de cada rango, por puntuación. Sin texto salen todas.
- **JMP-04** [C] Se muestran 60 como máximo, con icono de carpeta y `~` en lugar de `home`; la primera seleccionada. Nada: «Sin coincidencias», no seleccionable.
- **JMP-05** [C] El foco no sale del campo: ↑/↓ mueven 1, RePág/AvPág 10 (sin dar la vuelta), Intro abre la actual, Esc cierra; también doble clic. Abre en el panel activo y le da el foco.
- **JMP-06** [C] Visitas: 1500 ms después de parar en una carpeta (reinicia con cada cambio) y si no es la misma que la última apuntada: `nice -n 19 zoxide add -- <ruta>` sin esperar. Solo rutas que empiezan por `/`, no bajo `/run/user/`, y si hay zoxide. Así recorrer diez carpetas no lanza diez procesos, y el `z` del shell aprende de Luna.

**Windows:** zoxide existe y usa la misma orden (sin ventana, prioridad IDLE); en lugar de los marcadores GTK, el archivo de marcadores de Luna y el Acceso rápido.

### Dudas y posibles fallos

- zoxide y las lecturas de carpetas van en el hilo de la interfaz al abrir el diálogo: hasta 1,5 s parada, o más con un marcador en red caída.
- También se apunta a zoxide la carpeta de la papelera.

# D. Operaciones

## Operaciones con archivos

Convenciones: «ruta» es absoluta. `N MiB` = N·1048576. Los textos entre «» se dan en español (idioma base, traducibles). «Trabajo» = operación en un hilo propio con progreso.

### Copiar, mover, enlazar y eliminar (OPS)

#### Modelo de trabajo

- **OPS-01** [C] Tipos: copiar a carpeta, mover a carpeta, enlazar en carpeta, eliminar definitivamente, vaciar papelera, restaurar, **copiar a ruta exacta** y **mover a ruta exacta** (un destino completo por cada origen; los usan deshacer/rehacer y comparar carpetas).
- **OPS-02** [C] Cada trabajo corre en su propio hilo, sin cola ni límite: dos trabajos lanzados seguidos avanzan a la vez. La interfaz no se bloquea.
- **OPS-03** [C] Cada trabajo acumula: lista de errores (textos), lista de pares `origen → destino real` solo de los elementos **de primer nivel** terminados con éxito completo, bytes y archivos totales y hechos. Los pares alimentan deshacer y la selección posterior a pegar.
- **OPS-04** [C] Título en la lista de trabajos: «Copiando %1», «Moviendo %1», «Enlazando %1», «Eliminando %1», «Vaciando la papelera», «Restaurando %1». `%1` = «nombre» entre comillas angulares si hay un elemento, o «N elementos».
- **OPS-05** [C] Recuento previo (copiar, mover, eliminar, vaciar): recorre cada origen sin seguir enlaces. Suma 1 por cada archivo, enlace o archivo especial (las carpetas no cuentan) y los bytes de los archivos normales (un enlace suma 0). Incluye ocultos. Enlazar y restaurar: total = número de elementos, bytes 0. Cada elemento `admin://` cuenta 1 archivo y 0 bytes, sin recorrerlo.
- **OPS-06** [C] Progreso: aviso inicial `0/total`; al copiar, uno cada vez que se acumulan más de 4 MiB y otro al acabar cada archivo; al eliminar, uno cada 50 archivos; en un cambio de nombre directo, uno por elemento.
- **OPS-07** [C] Fila de cada trabajo (en orden): título (ancho mínimo 220 px), barra de 6 px sin texto (0–1000), detalle atenuado, botón ✕ con globo «Cancelar». Barra = bytes hechos/total si hay bytes; si no, archivos hechos/total. Detalle: «%1 de %2» (archivos) y, si hay bytes y han pasado más de 0,5 s, `  ·  VELOCIDAD/s` (media desde el inicio). La fila desaparece al terminar y la zona entera cuando no queda ninguna.
- **OPS-08** [C] Al terminar con errores, aviso no modal «Hubo problemas» con las 12 primeras líneas y, si hay más, «… y %1 más». Si el único error es «Cancelado.» no se muestra nada. Después se recargan la barra lateral y todos los paneles.
- **OPS-09** [C] Un error en un elemento no detiene los demás. Solo lo detiene cancelar (botón o respuesta «Cancelar» a un conflicto), que añade «Cancelado.» a los errores.

#### Reglas por elemento (copiar y mover)

- **OPS-10** [C] Algoritmo de copiar/mover a carpeta, por cada origen:
  1. `destino = carpeta/nombre`.
  2. Si la carpeta del origen es la de destino: mover → no hace nada; copiar → `destino = carpeta/nombre_único(nombre)` (duplicado sin preguntar).
  3. Si `carpeta + "/"` empieza por `origen + "/"` → error «No se puede copiar «%1» dentro de sí misma.» (mismo texto al mover) y sigue con el siguiente.
  4. Resolver conflicto (OPS-20).
  5. Mover: intentar renombrado directo del sistema. Si sale bien, terminado. Si falla por otra causa que «otro dispositivo», «carpeta no vacía» o «ya existe» → error «No se pudo mover «%1»: %2» (`%2` = error del sistema).
  6. En los demás casos, copia recursiva (al mover, borrando cada origen tras copiarlo).
- **OPS-11** [C] Variante a ruta exacta: si el destino está vacío o es igual al origen, se salta; se comprueba «dentro de sí misma»; se crean las carpetas superiores que falten; después, igual desde el paso 4.
- **OPS-12** [C] Carpeta: se crea (si ya existe, se fusiona); se recorren sus hijos, ocultos incluidos, resolviendo el conflicto de cada uno; al final se fijan permisos y **luego** fechas de acceso y modificación. Si no se puede crear: «No se pudo crear «%1»: %2» y no se entra.
- **OPS-13** [C] Al mover copiando, un origen solo se borra si su copia fue completa; una carpeta con algún hijo omitido o fallido **se queda en el origen** con lo que no se movió, y no entra en los pares (no se puede deshacer).
- **OPS-14** [C] Los enlaces simbólicos se copian como enlaces, con el texto de destino literal (relativo o roto inclusive), y nunca se siguen al copiar ni al borrar. Error: «No se pudo copiar el enlace «%1»: %2». Origen desaparecido: ««%1» ya no existe.» (ruta completa).
- **OPS-15** [C] El archivo de destino se crea en modo «debe no existir y no seguir enlaces» (`O_EXCL|O_NOFOLLOW|O_CLOEXEC`). Por qué: no escribir nunca a través de un enlace que aparezca entre la comprobación y la copia.
- **OPS-16** [L] Permisos de la copia: archivo `modo & 0777` (además la umask); carpeta `modo & 01777` fijado explícitamente (sin umask). Se pierden setuid y setgid; la carpeta conserva el bit sticky. Ej.: archivo 06755 → 0755, carpeta 03775 → 01775. Durante la copia la carpeta tiene `rwx` para el dueño aunque el original no. Conserva fecha de modificación y acceso (ns) de archivos y carpetas; no la de enlaces. No copia propietario, ACL, atributos extendidos ni enlaces duros.
- **OPS-17** [L] Copia de datos: `copy_file_range` en bloques de 8 MiB (instantánea con reflink donde se pueda); si da `EXDEV`, `ENOSYS`, `EINVAL` o `EOPNOTSUPP` pasa a leer/escribir con búfer de 1 MiB. La cancelación se mira en cada bloque.
- **OPS-18** [C] Si un archivo falla o se cancela a medias, se borra el destino parcial. Los archivos ya copiados quedan (cancelar no deshace). Errores: «No se pudo leer «%1»: %2», «No se pudo escribir «%1»: %2» (rutas), «Error copiando «%1»: %2» (nombre).
- **Windows:** OPS-16 → `CopyFileEx`/`CopyFile2` conserva fechas, atributos y flujos alternativos; los permisos se heredan de la carpeta de destino, como en el Explorador. OPS-17 → `CopyFile2` con rutina de progreso (cancelación y bloques clonados en ReFS); mover = `MoveFileEx` y copia si es otro volumen. Crear enlaces simbólicos exige privilegio o modo de desarrollador. Comparar rutas sin distinguir mayúsculas; usar rutas largas.

#### Conflictos de nombre

- **OPS-20** [C] Hay conflicto si en el destino existe algo (se mira sin seguir enlaces: un enlace roto también ocupa el nombre). **Carpeta sobre carpeta real: se fusiona sin preguntar**, a cualquier profundidad; se pregunta solo por los elementos de dentro que choquen.
- **OPS-21** [C] Respuestas: *Reemplazar* (elimina definitivamente lo que había, árbol entero si es carpeta, y escribe), *Omitir*, *Mantener ambos* (nombre único, OPS-25), *Cancelar* (detiene todo el trabajo). «Hacer lo mismo con los demás conflictos» fija la respuesta para el resto de ese trabajo.
- **OPS-22** [C] Reemplazar sobre un enlace sustituye el enlace; el archivo al que apuntaba queda intacto.
- **OPS-23** [C] Diálogo modal (el trabajo espera): título «Ya existe «%1»»; texto «En el destino ya hay un elemento llamado «%1».»; detalle «Nuevo: TAMAÑO, FECHA⏎Existente: TAMAÑO, FECHA» con fecha `d MMM yyyy HH:mm` en el idioma de Luna. Botones, en orden de creación: «Reemplazar» (destructivo), «Omitir», «Mantener ambos» (predeterminado), «Cancelar». Casilla «Hacer lo mismo con los demás conflictos».
- **OPS-24** [C] El trabajo puede arrancar en modo «reemplazar siempre», sin preguntar (lo usa comparar carpetas).
- **OPS-25** [C] **Nombre único** (`nombre_único(carpeta, nombre)`), usado en todo el programa:
  ```
  ocupado(n) = existe carpeta/n, o es un enlace (aunque esté roto)
  si no ocupado(nombre): devolver nombre
  ext = ""
  si nombre no empieza por "." y tiene algo tras el último punto:
      ext = "." + todo lo que sigue al PRIMER punto
      si longitud(ext) > 10: ext = "." + lo que sigue al ÚLTIMO punto
  base = nombre sin ext
  quitar de base un final que cumpla  / \(copia(?: \d+)?\)$/   (con el espacio de delante)
  i = 1,2,3…:  base + (i==1 ? " (copia)" : " (copia i)") + ext   → primero libre
  ```
  Ej.: `a.txt`→`a (copia).txt`→`a (copia 2).txt`; `foto.tar.gz`→`foto (copia).tar.gz`; `.bashrc`→`.bashrc (copia)`. Con carpetas se aplica igual. En inglés el sufijo es ` (copy)`/` (copy N)`.

#### Eliminar, enlazar, crear

- **OPS-30** [C] Eliminar definitivamente: recursivo sin seguir enlaces; lo que ya no existe no es error. Error por elemento: «No se pudo eliminar «%1»: %2» (ruta), y sigue. No se puede deshacer.
- **OPS-31** [C] Confirmación si el ajuste «Preguntar antes de eliminar definitivamente» (`behavior/confirmDelete`, por defecto sí) está activo, y **siempre** en carpetas de administrador. Título «Eliminar definitivamente»; texto «¿Eliminar definitivamente «%1»? No se puede deshacer.» o «¿Eliminar definitivamente %1 elementos? No se puede deshacer.»; Sí/No, predeterminado No.
- **OPS-32** [L] «Crear enlace»: enlace simbólico con la ruta **absoluta** del origen, en la carpeta actual, con nombre único (junto al original da `nombre (copia).ext`). Error «No se pudo crear el enlace a «%1»: %2». No disponible en lugares virtuales ni como administrador.
- **OPS-33** [C] «Nueva carpeta» (Ctrl+Mayús+N) crea nombre único de «Nueva carpeta»; «Nuevo archivo vacío», de «Archivo nuevo.txt». Se seleccionan y entran en edición del nombre. No actúan en la papelera ni durante una búsqueda. Errores en la barra de estado: «No se pudo crear la carpeta (¿sin permisos?).», «No se pudo crear el archivo (¿sin permisos?).»
- **OPS-34** [C] Renombrar uno (F2, en el sitio): recorta espacios; vacío o igual → nada; con «/» → «El nombre no puede contener «/».»; existente → «Ya existe «%1».»; otro fallo → «No se pudo renombrar: %1». Con varios seleccionados abre REN. No funciona en la papelera.
- **Windows:** OPS-32 → acceso directo `.lnk` (`IShellLink`), o enlace simbólico si hay privilegio. OPS-33/34 → validar además `\ : * ? " < > |`, nombres reservados (`CON`, `NUL`…) y punto o espacio finales; permitir cambiar solo mayúsculas.

#### Papelera

- **OPS-40** [L] Carpetas: `$XDG_DATA_HOME/Trash/files` y `…/Trash/info` (por defecto `~/.local/share`). Cada elemento `files/X` tiene `info/X.trashinfo`:
  ```
  [Trash Info]
  Path=<ruta original con %XX>
  DeletionDate=AAAA-MM-DDTHH:MM:SS   (hora local)
  ```
- **OPS-41** [L] Mover a la papelera: uno a uno, siguiendo la especificación freedesktop (el C++ lo delega en la biblioteca; en otros discos usa la papelera del propio disco, `.Trash/UID` o `.Trash-UID`). Antes se crea `$XDG_DATA_HOME` si falta: en una cuenta recién creada fallaba. Devuelve el par `original → ruta en la papelera` (se necesita para deshacer). Error: «No se pudo mover a la papelera «%1»: %2».
- **OPS-42** [C] Supr: si «Preguntar antes de mover a la papelera» (`behavior/confirmTrash`, por defecto no) está activo pregunta «¿Mover %1 elemento(s) a la papelera?». Éxito: estado «%1 elemento(s) movidos a la papelera». Con errores pregunta errores + «¿Eliminarlos definitivamente?» y, si sí, sigue por OPS-31. Dentro de la papelera o como administrador, Supr elimina definitivamente.
- **OPS-43** [L] Restaurar: lee `Path=` (decodificando %XX); crea las carpetas superiores que falten; si el sitio está ocupado usa nombre único; renombra o, entre discos, copia y borra; después borra el `.trashinfo`. Errores: «No se sabe de dónde vino «%1».», «No se pudo restaurar «%1»: %2».
- **OPS-44** [L] Vaciar: elimina todo `Trash/files` (ocultos incluidos) y el `.trashinfo` de cada uno. Desde la barra de la papelera pregunta «¿Eliminar definitivamente todo lo que hay en la papelera?» (Sí/No); desde el menú contextual de la papelera y el de la barra lateral **no pregunta**.
- **OPS-45** [L] Eliminar definitivamente elementos de la papelera borra también su `.trashinfo`.
- **OPS-46** [C] Caducidad «Vaciar la papelera sola:» (`behavior/trashDays`, 0–3650, por defecto 0): opciones «Nunca», «Lo que lleve más de %1 días» con 7, 30, 60, 90 (y el valor escrito a mano en la configuración, si es otro). Se ejecuta en segundo plano a los 20 s de arrancar, cada 6 h y al cambiar el ajuste; una vez por aplicación, no por ventana.
- **OPS-47** [L] Algoritmo de caducidad: por cada `info/*.trashinfo` (ocultos incluidos), `límite = ahora − días`; si `DeletionDate` falta, no es válida o es posterior al límite, se deja; si no, se elimina `files/<nombre sin .trashinfo>` (árbol, o el enlace sin seguirlo) y, solo si salió bien o ya no existía, el `.trashinfo`. Lo que no tiene `.trashinfo` nunca caduca. No pregunta ni avisa.
- **Windows:** Papelera de reciclaje: `IFileOperation` con `FOFX_RECYCLEONDELETE` (un *progress sink* da el elemento creado, para deshacer); listar y restaurar con `FOLDERID_RecycleBinFolder`; vaciar con `SHEmptyRecycleBin`. Caducidad con `PKEY_Recycle_DateDeleted`.

#### Portapapeles y arrastrar

- **OPS-50** [L] Copiar/cortar publica a la vez: `text/uri-list`; `x-special/gnome-copied-files` = `copy` o `cut` y, en líneas siguientes, las URI codificadas (sin salto final); `application/x-kde-cutselection` = `1` **solo al cortar**; y texto plano con las rutas, una por línea. Las rutas `admin://` van como URI `admin:///…`.
- **OPS-51** [L] Leer: «cortar» si la primera línea del formato GNOME es `cut`; si ese formato no está, si el de KDE vale `1`. Rutas = las URI locales o `admin://` de la lista. Si no hay ninguna, se usa el texto plano: cada línea recortada que sea `file://…` o empiece por `/`, **y que exista**.
- **OPS-52** [C] Pegar: cortar → mover, si no → copiar; a la carpeta actual. Al acabar selecciona lo creado. Si era cortar, vacía el portapapeles al lanzar el trabajo. No actúa en la papelera ni en lugares virtuales. «Pegar dentro» (una sola carpeta seleccionada) hace lo mismo dentro de ella, pero no vacía el portapapeles.
- **OPS-53** [C] Mensajes de estado: «%1 elemento(s) copiados al portapapeles», «%1 elemento(s) cortados». Cortar no actúa en la papelera. «Copiar ruta» (Ctrl+Mayús+C) pone las rutas, una por línea, o la de la carpeta si no hay selección; estado «Ruta copiada».
- **OPS-54** [C] Soltar en un panel: Ctrl+Mayús = enlace; Ctrl = copiar; Mayús = mover; sin teclas = mover si el **primer** origen está en el mismo dispositivo que el destino (`st_dev`), si no copiar. Soltar sobre un archivo equivale a su carpeta. En la papelera: a la papelera. En lugares virtuales: nada. Si interviene `admin://`: copiar, o mover con Mayús; nunca enlace ni papelera.
- **OPS-55** [C] Soltar en la barra lateral: Recientes → nada; Destacados → destacar; un color → etiquetar; Papelera → papelera; otro lugar → copiar con Ctrl o si es otro dispositivo, si no mover. Con elementos `admin://` no se admiten Destacados, colores ni Papelera.
- **Windows:** `CF_HDROP` + «Preferred DropEffect» (copiar=5, mover=2) y texto; interoperable con el Explorador. Mismo dispositivo = mismo volumen. Teclas equivalentes (Ctrl+Mayús = enlace).

#### Mover a / Copiar a

- **OPS-60** [C] Submenús «Mover a» y «Copiar a», en orden: «Otro panel: %1» (si hay otro panel en otra carpeta) y separador; hasta 5 destinos recientes y separador; «Carpeta personal», «Documentos», «Descargas», «Música», «Imágenes», «Vídeos», «Escritorio» (carpetas XDG distintas de la personal); separador y marcadores locales de `~/.config/gtk-3.0/bookmarks`; separador; «Elegir carpeta…». No salen repetidos, la carpeta actual, carpetas que no existen ni las seleccionadas o lo que hay dentro de ellas.
- **OPS-61** [C] «Elegir carpeta…»: selector solo de carpetas, título «Mover %1 elemento(s) a…»/«Copiar %1 elemento(s) a…», botón «Mover aquí»/«Copiar aquí». Meter una carpeta en sí misma avisa «No se puede meter «%1» dentro de sí misma.». Se guardan los 8 últimos destinos, el más reciente primero, en la clave `transfer/recent`. Estado: «Moviendo/Copiando %1 elemento(s) a CARPETA».

#### Carpetas de administrador

- **OPS-70** [L] Rutas `admin:///ruta`: copiar, mover y eliminar usan el motor de GIO/GVFS con **las mismas reglas** (conflictos, fusión sin preguntar, «mantener ambos», no dentro de sí misma, permisos y fechas, enlaces como enlaces). Otros trabajos dan ««%1»: eso no se puede hacer en una carpeta de administrador.». Si *Reemplazar* no puede borrar lo anterior, anota el error y omite.
- **OPS-71** [L] Ningún trabajo que toque `admin://` se puede deshacer. Al acabar cualquier trabajo, los paneles que muestren una carpeta de administrador se recargan (no hay avisos de cambios por GVFS).
- **Windows:** proceso auxiliar elevado (UAC, `runas`) o `IFileOperation` con elevación por operación.

#### Menú contextual sobre elementos

Orden completo del menú; «—» es separador. Solo se detalla aquí lo de este área.

- **OPS-80** [C] En la papelera: «Restaurar», «Eliminar definitivamente», —, «Propiedades» (Alt+Intro). Fondo de la papelera: solo «Vaciar papelera».
- **OPS-81** [C] Fuera de la papelera:

| # | Entrada | Condición |
|---|---|---|
| 1 | Abrir · Abrir en pestaña nueva | todo son carpetas |
| 2 | Abrir en el otro panel | una sola carpeta |
| 3 | Abrir en el escritorio ▸ | carpetas, con Hyprland (`HYPRLAND_INSTANCE_SIGNATURE`) |
| 4 | Abrir terminal aquí | carpetas |
| 5 | Reproducir en Sonata | carpetas, con `sonata` instalado |
| 6 | Ver qué ocupa espacio | una carpeta, julss.disk instalado, lugar no virtual |
| 7 | Buscar duplicados… | una carpeta no remota |
| 8 | Abrir como administrador | una carpeta no remota |
| 1′ | Abrir con APP (icono de la app; «Abrir» si no hay predeterminada) | ninguna carpeta |
| 2′ | Abrir con ▸ | ninguna carpeta |
| 3′ | Abrir en el escritorio ▸ | ninguna carpeta, Hyprland |
| 4′ | submenú de imagen | todo imágenes (no SVG), con `magick`, no virtual |
| 9 | Acciones ▸ | siempre (también con mezcla de carpetas y archivos) |
| — | | |
| 10 | Cortar · Copiar | siempre |
| 11 | Pegar dentro | una sola carpeta; desactivado sin archivos en el portapapeles |
| 12 | Copiar ruta | siempre |
| 13 | Abrir la carpeta que lo contiene | un elemento en lugar virtual |
| 14 | Destacar / Quitar de destacados | según si **todos** lo están |
| 15 | Etiqueta ▸ | siempre |
| — | | |
| 16 | Mover a ▸ · Copiar a ▸ | siempre |
| — | | |
| 17 | Renombrar… / Renombrar en lote… (F2) | uno / varios |
| 18 | Mover a la papelera (Supr) · Eliminar definitivamente (Mayús+Supr) | siempre |
| — | | |
| 19 | Extraer aquí | no virtual, algún comprimido (ARC-22) |
| 20 | Comprimir… | no virtual |
| 21 | Descifrar aquí | no virtual, hay `gpg`, alguno cifrado (GPG-02) |
| 22 | Comprimir y cifrar… | no virtual, hay `gpg` |
| 23 | Crear enlace | no virtual |
| 24 | Añadir a marcadores | una sola carpeta |
| — | Git ▸ | no virtual, dentro de un repositorio |
| — | Propiedades (Alt+Intro) | siempre |

- **OPS-82** [L] En carpeta de administrador: carpetas → «Abrir», «Abrir en pestaña nueva», «Abrir en el otro panel» (una); archivos → «Abrir una copia de solo lectura», «Vista previa» (uno, Espacio); —; «Cortar», «Copiar», «Pegar dentro» (una carpeta), «Copiar ruta»; —; «Copiar a ▸»; —; «Renombrar…» (uno), «Eliminar definitivamente».
- **OPS-83** [C] Fondo de carpeta, de este área: «Deshacer …» y «Rehacer …» (siempre, desactivados si no procede), —, «Nueva carpeta», «Nuevo archivo vacío», «Pegar» (desactivado sin archivos), —, «Abrir terminal aquí» (Mayús+F4), «Copiar ruta de la carpeta», «Reproducir la carpeta en Sonata», «Ver qué ocupa espacio», «Buscar duplicados…» (no remota), «Comparar con el otro panel…» (CMP-01), «Abrir como administrador», Git, «Seleccionar todo»…
- **OPS-84** [C] Atajos: Ctrl+C/X/V, Supr, Mayús+Supr, F2, Ctrl+Z, Ctrl+Mayús+Z y Ctrl+Y, Ctrl+Mayús+N, Ctrl+Mayús+C.
- **Windows:** menú propio equivalente; las entradas de Hyprland, Sonata, julss.disk y `admin://` no aplican (o se sustituyen por abrir elevado).

### Deshacer y rehacer (UND)

- **UND-01** [C] Dos pilas por proceso, comunes a todas las ventanas, en memoria (no sobreviven al cierre). Máximo 100 pasos; se descarta el más antiguo.
- **UND-02** [C] Se registran: copiar, mover, enlazar, papelera, restaurar, renombrar (uno o un lote entero como un solo paso) y crear (carpeta o archivo). Un registro sin elementos no cuenta. Registrar vacía la pila de rehacer. **No** se registran: eliminar, vaciar papelera, comparar/sincronizar, comprimir, extraer, cifrar ni `admin://`.
- **UND-03** [C] Cada paso guarda pares exactos `antes → después` (crear: `"" → ruta`, y si es carpeta). Lo que hace el propio deshacer no se registra.
- **UND-04** [C] **Deshacer nunca elimina datos definitivamente**: copias y elementos creados van a la papelera.

| Operación | Deshacer | Rehacer |
|---|---|---|
| Copiar | copias → papelera | copiar a las rutas exactas |
| Mover | mover a las rutas exactas de antes | mover a las de después |
| Enlazar | quitar cada enlace, solo si sigue siendo un enlace | volver a crearlo |
| Papelera | restaurar | a la papelera otra vez |
| Restaurar | a la papelera | restaurar |
| Renombrar | uno a uno, al nombre anterior; si está ocupado, error y sigue | uno a uno, al nuevo |
| Crear | a la papelera | crear vacío (si ya existe, error) |

- **UND-05** [C] Rehacer usa las rutas que resultaron de verdad al deshacer (en la papelera el nombre puede cambiar). Si solo una parte salió bien en un trabajo, el paso contrario contiene solo esa parte; si no salió nada, el paso se pierde.
- **UND-06** [C] Un conflicto al deshacer/rehacer un movimiento o copia pregunta igual que OPS-23. Se crean las carpetas que falten.
- **UND-07** [C] Mientras uno está en marcha, deshacer y rehacer quedan desactivados.
- **UND-08** [C] Mover y renombrar actualizan destacados y etiquetas, también los de lo que hay **dentro** de una carpeta movida (cambio de prefijo `viejo/` → `nuevo/`); al deshacer, al revés.
- **UND-09** [C] Textos del menú: «Deshacer »/«Rehacer » + «copiar X», «mover X», «crear enlace a X», «mover a la papelera X», «restaurar X», «renombrar X», «crear X»; X = ««nombre»» o «N elementos». Nombre: el de antes (copiar, mover, papelera, renombrar) o el de después (enlace, restaurar, crear). Sin pasos: «Deshacer»/«Rehacer».
- **UND-10** [C] Al acabar, en la barra de estado: «Deshecho: »/«Rehecho: » + descripción y, con errores, « (con errores: PRIMER_ERROR)». Errores propios: «Ya existe «%1».», «No se pudo renombrar «%1»: %2», «No se pudo quitar el enlace «%1»: %2», «No se pudo crear el enlace «%1»: %2», «No se pudo crear «%1».».

### Fragmento de canción en la vista previa (CLP)

No es el portapapeles (ese es OPS-50…55): es el reproductor de un trozo de audio de la ventana de Espacio.

- **CLP-01** [C] Función opcional al compilar; sin ella no hay reproductor ni su ajuste. Solo para tipos `audio/*` y con el ajuste «En la vista previa de una canción, escuchar 30 segundos de la mitad» (`behavior/previewAudio`, por defecto sí). Arranca sola al abrir la vista previa.
- **CLP-02** [C] Fragmento de `S = 30` s: si la duración `D > S + 2`, `inicio = D/2 − S/2`; si no, 0. `longitud = min(S, D − inicio)`, o S si no se conoce D.
- **CLP-03** [C] Se usa la mejor pista de audio; las demás pistas y la carátula se descartan sin leerlas. El salto es exacto: se va al paquete anterior y se tiran las muestras sobrantes. Salida en estéreo, coma flotante de 32 bits, a la frecuencia del archivo.
- **CLP-04** [C] Entrada gradual lineal de 0,25 s y salida de `min(2 s, longitud/4)`.
- **CLP-05** [C] Un hilo decodifica hacia un búfer circular sin bloqueos de 2¹⁸ muestras (~2,7 s a 48 kHz estéreo). Con menos de 1/4 libre duerme `clamp(500·capacidad/(2·frecuencia), 20, 1500)` ms (≈1,4 s): se despierta en torno a una vez por segundo para casi no gastar CPU. Al terminar no quedan hilo ni conexión de audio.
- **CLP-06** [C] La interfaz consulta el estado cada 100 ms hasta que se abre y cada 250 ms después; nada más. Se da por terminado cuando se ha decodificado todo y el búfer está vacío.
- **CLP-07** [C] Cerrar o pasar a otro archivo **nunca espera**: baja el volumen a 0 en el último bloque (~20 ms, sin chasquido) y cierra en un hilo aparte (hasta 12 esperas de 8 ms). Por qué: en un recurso de red lento la canción puede estar aún abriéndose.
- **CLP-08** [C] Pausa detiene el flujo de salida sin cerrarlo; no hace nada antes de abrirse ni tras acabar. Posición = muestras entregadas/frecuencia, con tope en la longitud.
- **CLP-09** [C] Interfaz, oculta hasta que empieza a sonar: botón 32×32 (icono de 26, sin foco), barra de 4 px (0–1000) y texto «%1 · fragmento %2–%3» (posición en la canción, inicio y fin, `m:ss`). Globo del botón: «Pausa (P)», «Seguir (P)», «Escuchar otra vez (P)»; del reproductor: «Fragmento de %1 a %2». Pista inferior: «P pausa  ·  ←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar». P tras acabar empieza de nuevo. Intro corta el sonido y abre la aplicación.
- **CLP-10** [C] Si falla (errores «No tiene audio», «Formato de audio desconocido» o el de FFmpeg), el reproductor se esconde sin mensaje.
- **CLP-11** [L] Salida por PipeWire: nodo `luna-preview`, descripción y aplicación `Luna`, id e icono `luna`, categoría Playback, rol Music, latencia `1024/frecuencia`, conexión automática.
- **Windows:** WASAPI en modo compartido (remuestreo automático); decodificar con FFmpeg o Media Foundation.

### Comprimidos (ARC)

#### Leer sin extraer

- **ARC-01** [C] Biblioteca libarchive con todos los formatos y filtros (zip, tar.*, 7z, rar, iso, cab, deb…), bloques de 64 KiB. Todo se llama fuera del hilo de la interfaz.
- **ARC-02** [C] Listar devuelve por entrada: ruta, tamaño (−1 si no consta), fecha (0 si no consta), si es carpeta, si está cifrada; y en total: entradas, truncado, cifrado, error. Ruta normalizada: UTF-8; quitar `./` y `/` iniciales y `/` finales, repetidamente; ignorar vacías y `.`. Las `..` **no** se quitan: nunca usar la ruta interna para escribir en disco.
- **ARC-03** [C] Tope de entradas: 100 000 por defecto, 50 000 en la vista previa, 5 000 para miniaturas; al llegar se marca truncado.
- **ARC-04** [C] Un error a mitad conserva lo leído sin mensaje; solo hay error si no se leyó ninguna entrada. Si hay entradas cifradas se marca cifrado.
- **ARC-05** [C] Extraer un miembro: busca la **primera** entrada cuya ruta normalizada coincide y la escribe en la ruta dada. Errores: «Está cifrado: hace falta la contraseña.», «No está en el comprimido.», o el de la biblioteca; si falla la lectura borra el archivo parcial.
- **ARC-06** [C] Leer un miembro en memoria hasta un máximo (8 MiB por defecto; puede pasarse en un bloque de 64 KiB). Vacío si falla o no está. Lo usan miniaturas y documentos.
- **ARC-07** [L] Carpeta privada: `~/.cache/luna/members/XXXXXX` (aleatoria, 0700). Se fuerzan a 0700 también `~/.cache/luna` y `members`, porque la caché puede ser común con otras herramientas. Al crearla se eliminan las hermanas (no enlaces) con más de 1 día. No se borra al terminar: la está leyendo la aplicación abierta.
- **ARC-08** [C] Nombre del archivo extraído = última parte de la ruta interna; si es vacía, `.` o `..`, «archivo».
- **Windows:** ARC-07 → `%LOCALAPPDATA%\luna\members\…` con ACL solo del usuario. En ARC-08 sanear también `\`, `:` y nombres reservados.

#### Árbol en la vista previa

- **ARC-10** [C] Árbol nombre/tamaño/fecha; las carpetas que el comprimido no lista se crean a partir de las rutas. Tamaño de carpeta = suma de lo que contiene. Cifrados con `  🔒` tras el nombre. Ordenado por nombre ascendente; si hay un solo elemento raíz se despliega.
- **ARC-11** [C] Pie: «1 archivo»/«%1 archivos», «1 carpeta»/«%1 carpetas», «%1 sin comprimir», «solo los primeros %1» (truncado), «🔒 con contraseña», unidos con `  ·  `; debajo «Doble clic abre un archivo sin extraer el resto». Sin entradas: «Comprimido cifrado: hace falta la contraseña para ver su contenido» o «No se puede leer el contenido.» más el error.
- **ARC-12** [C] Doble clic en un archivo: «Extrayendo «%1»…» → lo extrae a una carpeta privada y lo abre con su aplicación: «Abierto «%1» (copia temporal)». Errores: «No se pudo extraer: %1» (sin carpeta: «no hay sitio para la copia temporal»).

#### Comprimir y extraer

- **ARC-20** [C] «Comprimir…»: pide «Formato de «%1»:» entre `.zip` (predeterminado), `.tar.gz`, `.tar.xz`, `.tar.zst`, `.7z`. Nombre base: con un elemento, su nombre sin la última extensión; con varios, el de la carpeta actual; si queda vacío, «archivo». Salida con nombre único en la carpeta actual.
- **ARC-21** [C] Órdenes, con la carpeta actual como directorio de trabajo y solo nombres (no rutas): `.7z` → `7z a SALIDA -- nombres…`; el resto → `bsdtar -a -cf SALIDA -- nombres…`. Estado «Comprimiendo…» → «Creado «%1»» (y se selecciona) o «Error al comprimir».
- **ARC-22** [C] «Extraer aquí» aparece si el tipo por extensión de algún seleccionado contiene `zip`, `tar`, `compressed`, `7z` o `rar`. Cada uno va a su **propia carpeta** con nombre único: el del archivo sin la primera coincidencia de `.tar.gz .tar.xz .tar.zst .tar.bz2 .tgz .zip .7z .rar .tar` (sin distinguir mayúsculas); nunca se esparce en la carpeta actual.
- **ARC-23** [C] Órdenes: `.7z` y `.rar` → `7z x -oCARPETA ARCHIVO`; resto → `bsdtar -xf ARCHIVO -C CARPETA`. Estado «Extrayendo…» → «Extraído en «%1»» o «Error al extraer»; la carpeta queda seleccionada en ambos casos. No pide contraseñas, no muestra progreso, no se puede cancelar y no se deshace. Cerrar el panel corta el proceso (PROC-01).
- **Windows:** usar libarchive enlazada en vez de programas externos (o `tar.exe` del sistema, que es bsdtar) y 7-Zip si está. Bloquear rutas internas absolutas, con `..` o con unidad.

### Cifrado con GnuPG (GPG)

- **GPG-01** [C] Requiere el programa `gpg`; sin él no hay entradas en el menú. Todas las llamadas llevan `LC_ALL=C` (se interpretan sus mensajes) y heredan el resto del entorno (`GNUPGHOME`).
- **GPG-02** [C] «Cifrado» = archivo normal con extensión `.gpg`, `.pgp` o `.asc` (sin distinguir mayúsculas).
- **GPG-03** [C] **La contraseña nunca va en argumentos, archivos ni registros**: tubería anónima que el hijo recibe como descriptor 3 (`--passphrase-fd 3`), escrita en UTF-8 con un salto de línea final nada más arrancar. La prueba comprueba que no aparece en `/proc/*/cmdline`.

#### Cifrar

- **GPG-10** [C] Un solo archivo → `nombre.ext.gpg`. Una carpeta o varios elementos → `.tar.gpg`: `tar` por tubería directa a `gpg`, **sin escribir nada en claro en el disco**.
  - Base: `gpg --batch --yes --output SALIDA`
  - Contraseña: `--pinentry-mode loopback --passphrase-fd 3 --symmetric --cipher-algo AES256`
  - Claves: `--trust-model always --encrypt --recipient HUELLA…` y, si firma, `--sign --local-user HUELLA`. Confía siempre porque el diálogo ya señala las claves sin verificar.
  - Un archivo: `-- RUTA`. Varios: en la carpeta del primero, `tar -cf - -- nombres…` → entrada de `gpg`.
- **GPG-11** [C] Éxito = `gpg` con código 0 y, si hay, `tar` también (se le esperan 5 s). Si falla se borra la salida. Mensajes: «Cifrado en «%1»», «No se pudo cifrar: %1».
- **GPG-12** [C] Diálogo «Comprimir y cifrar» (560×520): «Cifrar «%1»» o «Cifrar %1 elementos»; «Guardar como:» con el nombre propuesto (varios elementos: `archivo.tar.gpg`); opción «Con una contraseña» (predeterminada): «Contraseña:», «Repítela:», «Mostrar», nota «Cifrado AES-256. Quien tenga la contraseña podrá abrirlo (también con Kleopatra o gpg).»; opción «Para estas personas (con sus claves públicas)»: lista con casillas, «Firmar con mi clave:» + desplegable, «Importar clave…», «Crear mi par de claves…». Botón «Cifrar». La parte de la opción no elegida se desactiva.
- **GPG-13** [C] Lista de claves: `UID  (8 últimos del ID)` + «  · tú» (propia) o «  · sin verificar». Las propias válidas aparecen marcadas. Las no válidas, desactivadas. Al recargar se conservan las marcadas. Vacía: «Aún no hay claves: crea la tuya o importa la de quien vaya a abrirlo.». Se cargan al elegir esa opción por primera vez. Sin claves privadas, firmar queda desactivado.
- **GPG-14** [C] Validación: nombre vacío o con «/» → no avanza; contraseñas vacías o distintas → «Las contraseñas no coinciden o están vacías.»; ninguna persona → «Marca al menos una persona.». La salida usa nombre único: nunca sobrescribe.

#### Descifrar

- **GPG-20** [C] ¿Necesita contraseña? `gpg --batch --pinentry-mode cancel --list-packets -- ARCHIVO` (máx. 10 s): sí, si la salida contiene `symkey enc packet` y no `pubkey enc packet`. Entonces se pide «Contraseña de «%1»:»; cancelar o vacía → nada. Con clave, la pide el pinentry del agente.
- **GPG-21** [C] `gpg --batch --yes [--pinentry-mode loopback --passphrase-fd 3]` +
  - nombre sin extensión de cifrado que acaba en `.tar .tar.gz .tgz .tar.xz .txz .tar.zst .tar.bz2 .tbz2`: carpeta nueva de nombre único (sin esa extensión) y `--decrypt -- ARCHIVO` → tubería → `bsdtar -xf - -C CARPETA`;
  - resto: `--output SALIDA --decrypt -- ARCHIVO`, SALIDA = nombre único del nombre sin extensión.
- **GPG-22** [C] **Desanidar**: si la carpeta creada contiene solo una carpeta real con su mismo nombre, se sube un nivel (no `fotos/fotos`), como Kleopatra, pasando por `NOMBRE.luna-PID`.
- **GPG-23** [C] Si falla, se borra lo creado (archivo o carpeta) y «No se pudo descifrar: %1». Se esperan hasta 30 s a `bsdtar`. Si `gpg` fue bien y falló `bsdtar`, se muestran sus últimas líneas.
- **GPG-24** [C] Éxito: «Descifrado en «%1»» más, si hay firma, `  ·  ` y «Firma válida de %1», «⚠ ¡La firma NO es válida: el archivo se ha modificado!» o «Firmado con una clave que no tienes» (ver dudas: las dos últimas hoy no llegan a verse).
- **GPG-25** [C] Traducción de errores de `gpg`, en este orden: `Bad session key`, `Bad passphrase` o `bad passphrase` → «La contraseña no es correcta.»; `No secret key` → «No tienes la clave privada con la que se cifró.»; `Operation cancelled` o `cancelled by user` → «Cancelado.»; `no valid OpenPGP data` → «No es un archivo cifrado con GPG.»; si no, las 3 últimas líneas no vacías sin `gpg: `.
- **GPG-26** [C] Se llega por «Descifrar aquí» (cada seleccionado cifrado, uno tras otro) o abriendo un archivo cifrado **que no tenga aplicación predeterminada**. El resultado va a la misma carpeta y queda seleccionado; fallo en aviso «Descifrar» y en la barra de estado.

#### Claves

- **GPG-30** [C] Listar: `gpg --batch --with-colons --list-secret-keys` y `--list-keys` (10 s máx. cada una). Propias = primer `fpr` (campo 10) tras cada `sec`. De cada `pub`: validez campo 2, ID campo 5, capacidades campo 12; primer `fpr` y primer `uid` (campo 10, `\x3a` → `:`). Válida = la validez no empieza por `r i d e o` y las capacidades tienen `E` mayúscula. Verificada = validez `f` o `u`.
- **GPG-31** [C] Crear: `gpg --batch --pinentry-mode loopback --passphrase-fd 3 --quick-generate-key "Nombre <correo>" default default 3y` (sin correo, solo el nombre). Diálogo «Crear mi par de claves»: Nombre (por defecto `$USER`), Correo, Contraseña, Repítela; botón «Crear»; nombre obligatorio, contraseñas iguales y no vacías. Mensajes «Creado el par de claves de %1», «No se pudo crear la clave: %1».
- **GPG-32** [C] Importar: selector «Importar clave pública», filtro `*.asc *.gpg *.pgp *.key` o todo; `gpg --batch --import -- ARCHIVO`; «Claves importadas: %1» (número tras `imported: `), «No se pudo importar: %1».
- **Windows:** Gpg4win trae `gpg.exe` y Kleopatra. No hay descriptor 3: pasar la contraseña por la entrada estándar (`--passphrase-fd 0`) y los datos como archivo, o usar una tubería heredada con `--passphrase-fd HANDLE`; con `.tar.gpg` la entrada está ocupada, así que hace falta lo segundo. `tar.exe` del sistema para (des)empaquetar.

### Renombrar en lote (REN)

- **REN-01** [C] F2 con varios seleccionados. Diálogo 720×560, título «Renombrar %1 elementos». Arriba «Cambiar:» con cuatro modos: «Buscar y reemplazar», «Plantilla y numeración», «Añadir texto», «Mayúsculas y minúsculas». Casilla «No tocar la extensión» (marcada). Vista previa «Nombre actual» / «Nombre nuevo». Botones «Renombrar» (predeterminado) y Cancelar. Foco inicial en «Buscar:».
- **REN-02** [C] Separar extensión (si la casilla está marcada): finales dobles `.tar.gz .tar.xz .tar.bz2 .tar.zst .tar.lz4` (sin distinguir mayúsculas) enteros; si no, desde el último punto; sin punto, o solo con punto inicial → sin extensión. La regla se aplica a la base y se vuelve a pegar la extensión intacta. Sin la casilla se aplica a todo el nombre.
- **REN-03** [C] *Buscar y reemplazar*: campos «Buscar:» y «Reemplazar por:», casillas «Expresión regular (\1… en el reemplazo)» y «Distinguir mayúsculas» (desmarcadas). Reemplaza todas las apariciones. Buscar vacío o expresión no válida → sin cambios; la no válida pone el borde del campo en rojo, con el error en el globo.
- **REN-04** [C] *Plantilla*: por defecto «Foto {n}». Se sustituyen en orden `{nombre}` (base actual), `{n}` (número con ceros) y `{fecha}` (modificación, `AAAA-MM-DD`). «Empezar en:» 0–999999 (1); «Cifras:» 0–9, 0 = «Los necesarios» = cifras del último número. «Numerar por:» «Nombre» (orden natural: números por su valor, sin distinguir mayúsculas, según el idioma) o «Fecha de modificación» (antiguo primero); este orden rige también la lista de la vista previa en todos los modos. El número sigue ese orden. Ej.: `x.tar.gz`, inicio 9, 3 cifras, «Viaje {n}» → `Viaje 009.tar.gz`.
- **REN-05** [C] *Añadir texto*: «Al principio:» + base + «Al final:».
- **REN-06** [C] *Mayúsculas*: «todo en minúsculas», «TODO EN MAYÚSCULAS», «Cada Palabra Con Mayúscula» (minúsculas y mayúscula en la primera letra tras algo que no sea letra, número ni `'`), «Como una frase» (solo la primera letra).
- **REN-07** [C] Problemas, en este orden: «El nombre queda vacío.», «El nombre no puede contener «/».», «Ese nombre no se puede usar.» (`.` y `..`), «Dos elementos acabarían con el mismo nombre.», «Ya existe «%1».» (ocupado por algo que no está en el lote).
- **REN-08** [C] Vista previa en vivo: cambia sin problema → color de acento y negrita; con problema → rojo con el motivo en el globo; igual → atenuado. «Renombrar» solo se activa con algún cambio y ningún problema; si hay problemas, globo «Hay nombres que no se pueden usar (en rojo)».
- **REN-09** [C] Ejecución en dos fases, para que los intercambios (a→b, b→a) funcionen: 1) cada elemento que cambia → `.luna-renombrando-HEX-i` en su carpeta; 2) cada temporal → nombre final; si está ocupado o falla, vuelve al original. Los iguales se saltan.
- **REN-10** [C] Al acabar: un solo paso de deshacer con lo renombrado; quedan seleccionados; fallos en «No se pudieron renombrar:» + nombres, uno por línea.
- **Windows:** además de REN-07, caracteres y nombres no permitidos; comparar nombres sin distinguir mayúsculas pero permitir que solo cambien ellas (la fase temporal lo resuelve).

### Buscar duplicados (DUP)

- **DUP-01** [C] Recorre la carpeta y subcarpetas: archivos normales legibles, sin enlaces simbólicos. Sin «incluir ocultos» se saltan los ocultos y todo lo que cuelgue de una carpeta oculta. Nunca archivos de 0 bytes: mínimo `max(1, mínimo)`.
- **DUP-02** [C] Algoritmo: agrupar por tamaño → en cada grupo de 2 o más, hash de los primeros 64 KiB → si el archivo es mayor de 64 KiB, hash completo de los que sigan coincidiendo. BLAKE2b-256, lecturas de 1 MiB. Solo así se leen enteros los candidatos de verdad.
- **DUP-03** [C] Dentro del grupo: más antiguo primero (fecha de modificación, luego ruta). Grupos: primero el que más espacio libera, `tamaño·(copias−1)`.
- **DUP-04** [C] Diálogo no modal 820×600, título «Duplicados en «%1»»; empieza solo. Opciones: «Incluir archivos ocultos» (no), «a partir de N KB» (0–1048576, por defecto 1, ×1024 bytes), «Buscar de nuevo» (cambiar opciones no relanza). Estado: «Buscando…», «Buscando… %1 archivos vistos» (cada 500 candidatos), «No hay archivos repetidos.» o «%1 grupos de archivos iguales; quitando las copias se liberarían %2.».
- **DUP-05** [C] Árbol desplegado con columnas «Archivo» (ruta relativa; completa en el globo) y «Modificado»; cabecera de grupo en negrita «%1 copias · %2 cada una», sin casilla. Al terminar quedan marcadas todas **menos la más antigua**. Doble clic: ir a su carpeta con él seleccionado.
- **DUP-06** [C] Botones: «Marcar todos menos el más antiguo», «No marcar ninguno», «Mover %1 a la papelera (%2)» (sin marcas: «Mover a la papelera», desactivado), «Cerrar». **Se desactiva si algún grupo tiene todas sus copias marcadas**, con globo «Deja al menos una copia de cada grupo sin marcar».
- **DUP-07** [C] Va a la papelera en un solo paso que se puede deshacer, sin confirmación. Después se quitan de la lista los que se fueron y los grupos con menos de 2; estado «%1 archivo(s) movidos a la papelera» o los errores.
- **DUP-08** [C] Cerrar o relanzar cancela la búsqueda anterior y descarta sus resultados.

### Comparar dos carpetas (CMP)

- **CMP-01** [C] «Comparar con el otro panel…»: en vista dividida, carpetas distintas, ninguna virtual, de administrador ni papelera. A = panel actual, B = el otro. Diálogo no modal 900×620, «Comparar «%1» con «%2»»; si se llaman igual, B se muestra con su ruta completa.
- **CMP-02** [C] Recorre ambas a la vez, por orden natural de nombre (los nombres deben coincidir exactamente). Carpeta en los dos lados (ninguna enlace) → se entra y no genera elemento; carpeta en un solo lado → **un único elemento**, sin su contenido.
- **CMP-03** [C] Estado de cada elemento, con **tolerancia de 2 s** porque FAT y algunas copias redondean la fecha:
  1. solo en uno → *solo en A/B*; 2. carpeta frente a archivo → *distintos*; 3. igual tamaño y |Δ| ≤ 2 s → *iguales*; 4. `fechaA > fechaB + 2` → *más nuevo en A*; 5. al revés → *más nuevo en B*; 6. resto (misma fecha, distinto tamaño) → *distintos*. No se compara el contenido.
- **CMP-04** [C] Tabla «Archivo» (carpetas con `/` final), A, B (`FECHA · TAMAÑO`, o «—»), «Diferencia»: «Solo en «%1»» (verde), «Más nuevo en «%1»» (amarillo), «Distintos, misma fecha» (rojo, sin casilla, globo «Tienen la misma fecha y distinto tamaño: decide tú cuál vale.»), «Iguales» (atenuado, sin casilla). Lo copiable aparece marcado.
- **CMP-05** [C] Opciones: «Incluir archivos ocultos» (no; relanza), «Mostrar también los iguales» (no; solo repinta), «Comparar de nuevo». Estado: «Comparando…», «Las dos carpetas están vacías.», «Las dos carpetas tienen lo mismo (%1 archivos).» o «Faltan en «B»: n · faltan en «A»: n · más nuevos en «A»: n · en «B»: n · distintos: n».
- **CMP-06** [C] Botones: «← Copiar a «A»», «Copiar a «B» →», «Sincronizar los dos» (principal), «Cerrar»; activos solo si hay algo marcado en esa dirección y nada copiándose. Nota: «Se copia lo marcado que falta en un lado o es más nuevo en el otro; lo más viejo se reemplaza. Nada se borra.»
- **CMP-07** [C] Copia a rutas exactas, reemplazando sin preguntar, creando las carpetas que falten; un trabajo por dirección. Nunca copia *distintos* ni *iguales*. No se puede deshacer. Al acabar todos vuelve a comparar. Al cerrar el diálogo se refrescan los dos paneles.

### Acciones propias (ACT)

- **ACT-01** [C] Programas **ejecutables** de `$XDG_CONFIG_HOME/luna/acciones` (no subcarpetas), ordenados por nombre visible según el idioma; se releen cada vez que se abre el menú. No hay caché.
- **ACT-02** [C] Si la carpeta no existe se crea con `ejemplo.sh`, **no ejecutable** (no sale en el menú):
  ```
  #!/bin/sh
  # Nombre: Convertir a MP3
  # Tipos: audio/*; video/*
  # Terminal: sí
  #
  # Las acciones de Luna son programas de esta carpeta. Reciben los archivos
  # seleccionados como argumentos y se ejecutan en la carpeta que los contiene.
  # Haz este archivo ejecutable (chmod +x) para que salga en el menú.
  for f in "$@"; do
    ffmpeg -n -i "$f" -q:a 2 "${f%.*}.mp3"
  done
  ```
- **ACT-03** [C] Cabecera: primeras 30 líneas de los primeros 4096 bytes que cumplan `^#\s*(\w+)\s*:\s*(.*?)\s*$`; claves sin distinguir mayúsculas: `Nombre`/`Name`; `Tipos`/`Types` (separados por `;`, `,` o espacios); `Terminal` (`sí si yes true 1` = sí). Sin nombre: el del archivo sin su última extensión.
- **ACT-04** [C] Se muestra si **todos** los seleccionados encajan con algún tipo. Sin tipos: cualquier archivo, pero no carpetas. `carpeta`, `carpetas`, `folder` o `inode/directory` = carpetas; `*` = todo, carpetas incluidas; el resto, comodines sobre el tipo MIME completo (`*` no cruza `/`), solo archivos.
- **ACT-05** [C] Submenú «Acciones»: las que encajan (o «Ninguna para esto», desactivada), separador, «Abrir la carpeta de acciones».
- **ACT-06** [C] Ejecución: el programa directamente, con las rutas como argumentos y la carpeta actual como directorio de trabajo (en lugares virtuales, la del primer seleccionado). Sigue aunque se cierre el panel.
- **ACT-07** [C] Con terminal: `ORDEN_DE_TERMINAL SCRIPT rutas…` (ajuste `terminal/command`, por defecto `xdg-terminal-exec`, troceado con comillas como un shell). Error: «No se pudo abrir el terminal para «%1»».
- **ACT-08** [C] Solo informa si falla, en la barra de estado: ««%1» falló: %2» con la última línea de la salida de error o «código N»; si no arranca, «No se pudo ejecutar «%1»».
- **Windows:** `%APPDATA%\luna\acciones` con `.ps1 .bat .cmd .exe .py`; no hay bit de ejecución: usar la extensión y descartar el ejemplo por su nombre (p. ej. `.ejemplo`). Comentarios `REM`/`::` además de `#`. Terminal: `wt.exe`.

### Aplicaciones: abrir con y lanzar (APP)

#### Entradas .desktop y asociaciones

- **APP-01** [L] Carpetas, por prioridad: `$XDG_DATA_HOME`, cada una de `$XDG_DATA_DIRS` (sin definir: `/usr/local/share:/usr/share`), `~/.local/share/flatpak/exports/share`, `/var/lib/flatpak/exports/share`; sin repetir. Se leen `applications/**/*.desktop`; id = ruta relativa con `/` → `-`. Gana el primer id válido. Se carga una vez por proceso.
- **APP-02** [L] Del grupo `[Desktop Entry]`: `Name`, `Comment` (con `[idioma_PAÍS]` > `[idioma]` > sin idioma, según el idioma de Luna), `Exec`, `Icon`, `Type`, `Terminal`, `NoDisplay`, `Hidden`, `MimeType`. Se descarta si `Type` no es `Application` o falta `Exec`. Oculta = `Hidden=true`, o `NoDisplay=true` sin tipos MIME: no sale en las listas, pero puede usarse por id.
- **APP-03** [L] `mimeapps.list`, por prioridad: `$XDG_CONFIG_HOME`, cada `$XDG_CONFIG_DIRS` (`/etc/xdg`), y `applications/mimeapps.list` de las carpetas de APP-01. Secciones `Default Applications`, `Added Associations`, `Removed Associations`; las listas se acumulan sin repetir, en ese orden.
- **APP-04** [L] Cadena de un tipo: él mismo, sus alias y todos sus antecesores (p. ej. `text/x-python` → `text/plain` → `application/octet-stream`).
- **APP-05** [L] Recomendadas para un tipo: predeterminadas de toda la cadena, luego añadidas, luego las que declaran el tipo; sin repetir, sin las quitadas y solo si existen. Predeterminada = primera de la cadena con `Default Applications` instalada; si no hay, la primera recomendada.
- **APP-06** [L] Cambiar la predeterminada: `xdg-mime default ID.desktop TIPO` y releer los `mimeapps.list`.

#### Abrir

- **APP-10** [C] Abrir varios: se averigua el tipo de cada uno (contenido y extensión), se agrupan por aplicación predeterminada y se lanza cada grupo. Los que no tienen se ofrecen juntos en «Abrir con…» (tras intentar descifrarlos, GPG-26). Se anotan en Recientes.
- **APP-11** [L] Lanzar: `uwsm-app -- ID.desktop archivos…`; si no está, `gtk-launch ID.desktop archivos…`. Desligado, con la carpeta personal como directorio. Si `Exec` no contiene `%F` ni `%U`, una ejecución **por archivo**.
- **APP-12** [C] Ejecutables: si el archivo tiene permiso de ejecución y es `application/x-executable`, `x-pie-executable`, `x-sharedlib`, `x-shellscript` o `text/x-python(3)`, según el ajuste «Programas y scripts:» («Preguntar qué hacer», predeterminado / «Abrirlos como texto» / «Ejecutarlos»). Pregunta «Archivo ejecutable»: ««%1» es un programa. ¿Qué quieres hacer?» con «Ejecutar», «Ejecutar en terminal», «Abrir», «Cancelar». Se ejecuta en su carpeta, sin argumentos.
- **APP-13** [C] Terminal aparte (Mayús+F4, «Abrir terminal aquí»): la orden configurada (vacía: `xdg-terminal-exec`), en la carpeta seleccionada si hay una sola, o en la actual (en lugares virtuales, la del primer seleccionado o la personal); con `uwsm-app -- …` delante si existe.
- **APP-14** [L] Archivos de administrador: se copian a una carpeta privada (ARC-07) con permisos 0400 y se abre la copia; estado «Abierto como copia de solo lectura: lo que cambies no llega a la carpeta de administrador.».

#### Diálogo y menú «Abrir con»

- **APP-20** [C] Diálogo «Abrir con…» (440×520): «Elige la aplicación para abrir «%1»» o «…%1 archivos»; búsqueda «Buscar aplicación…» (nombre o id, sin distinguir mayúsculas); lista con iconos de 28 px: «Recomendadas» (si hay) y «Todas las aplicaciones» (el resto, alfabético), encabezados en negrita no seleccionables; la predeterminada con «  (predeterminada)»; comentario en el globo; primera aplicación ya seleccionada. Casilla «Usar siempre para «DESCRIPCIÓN DEL TIPO»» (no). «Abrir» / «Cancelar»; doble clic abre.
- **APP-21** [C] El tipo es el del **primer** archivo; la elegida abre todos y, con la casilla, pasa a predeterminada de ese tipo.
- **APP-22** [C] Submenú «Abrir con»: recomendadas (icono, nombre, «  (predeterminada)»), separador, «Otra aplicación…».
- **APP-23** [C] Propiedades → pestaña de aplicaciones: «Aplicación predeterminada para «%1» (%2):», recomendadas con «  ✓ predeterminada», botones «Otra aplicación…» (la elegida pasa a predeterminada siempre) y «Establecer como predeterminada».

#### Escritorio y apps del autor

- **APP-30** [O] «Abrir en el escritorio»: al desplegar lee `hyprctl -j activeworkspace` y `hyprctl -j workspaces` (1 s máx.). Lista los de id > 0 salvo el actual, por número: «Escritorio %1  ·  1 ventana»/«%2 ventanas»; separador; «Escritorio nuevo (N)», N = menor número libre. Abre allí sin cambiar de escritorio.
- **APP-31** [O] Orden: cada argumento entre comillas simples (`'` → `'\''`). Primero `hyprctl dispatch 'hl.dsp.exec_cmd("ORDEN", { workspace = "N silent" })'` (Hyprland 0.56+ con Lua; escapar `\`, `"` y salto de línea; 2 s máx.); si la respuesta no es `ok`, `hyprctl dispatch exec "[workspace N silent] ORDEN"`. Sustituir orden y número de una sola vez: un archivo llamado `%2` debe quedar intacto.
- **APP-32** [O] Sonata: `[uwsm-app --] sonata --play rutas…`. julss.disk (si existe `~/.config/omarchy/plugins/julss.disk` y `omarchy-shell`): `omarchy-shell shell summon julss.disk '{"path":"RUTA","view":"treemap"}'`.
- **Windows:** APP-01…06 → `SHAssocEnumHandlers` (recomendadas), `AssocQueryString` (predeterminada); no se puede cambiar la predeterminada por programa: abrir `ms-settings:defaultapps` o `SHOpenWithDialog`. APP-11 → `ShellExecuteEx`/`IAssocHandler::Invoke`. APP-12 → `.exe .bat .cmd .ps1`. APP-13 → `wt.exe -d CARPETA`. APP-30…32 no aplican.

### Procesos hijos (PROC)

- **PROC-01** [C] Al cerrar una ventana, un panel o la barra lateral, sus procesos hijos directos se desconectan **antes** de destruir nada, se matan y se les espera 1 s como máximo a cada uno. Por qué: el aviso de fin de un `git status` o `lsblk` llegaba a una ventana a medio destruir y Luna se cerraba con fallo.
- **PROC-02** [C] Comprimir, extraer y cifrar/descifrar dependen del panel: cerrarlo los corta (puede quedar una salida parcial). Las acciones propias sin terminal dependen de la aplicación. Aplicaciones, terminales y programas lanzados van desligados y sobreviven a Luna. Las copias no dependen del panel ni de la ventana.

### Dudas y posibles fallos

**Pueden perder datos (no reproducir):**

1. **Reemplazar borra lo anterior antes de copiar** (`src/fileops.cpp:205`): si la copia falla o se cancela, se pierden los dos. Mejor: escribir en un temporal y cambiarlo al final, o mandar lo viejo a la papelera.
2. **Mismo archivo por otra ruta** (`fileops.cpp:130,133`): «misma carpeta» y «dentro de sí misma» comparan texto, sin resolver enlaces. Copiar o mover a la misma carpeta a través de un enlace lo ve como conflicto consigo mismo, y Reemplazar borra el único original. Copiar una carpeta dentro de sí misma por un enlace entra en recursión. Comparar dispositivo+inodo.
3. **Reemplazar una carpeta que contiene el origen** (`fileops.cpp:205`): mover el archivo `/x/d/d` a `/x` ofrece reemplazar la carpeta `/x/d`, que se borra con el origen dentro.
4. **Deshacer una copia o un movimiento fusionado** (`undo.cpp:125-135`, `fileops.cpp:202`): el par es la carpeta de destino entera, así que deshacer manda a la papelera (o se lleva al origen) también lo que ya estaba. Registrar solo lo creado.
5. **Duplicados con errores de lectura** (`dupes.cpp:31`): los archivos sin permiso se descartan al recorrer, pero uno que falle al abrirse da un hash vacío, y dos del mismo tamaño salen como iguales. Tampoco se detectan errores de lectura a medias ni enlaces duros (borrarlos no libera nada).

**Cifrado:**

6. **Firmado por una clave que no tienes → el descifrado se tira** (`crypto.cpp:260`): comprobado con gpg, descifra bien pero sale con código 2; Luna lo da por fallo y borra el resultado. «Firmado con una clave que no tienes» y, por la misma vía, «La firma NO es válida» nunca se muestran como nota. Usar `--status-fd` (`DECRYPTION_OKAY`, `ERRSIG`, `BADSIG`).
7. `pane.cpp:1799`: «Cifrando…» se escribe tras cerrar el diálogo aunque se haya cancelado, y se queda.
8. Una validez vacía en `gpg --with-colons` se toma por no válida (`crypto.cpp:161`). `needsPassphrase` y el listado de claves bloquean la interfaz (hasta 10 s por llamada).

**Papelera:**

9. **Otros discos**: la ruta original se busca solo en la papelera personal (`fileops.cpp:533`). Deshacer un borrado en un USB da «No se sabe de dónde vino», o lee el `.trashinfo` de otro elemento con el mismo nombre. Esa papelera tampoco se ve, vacía ni caduca (la ESPECIFICACION dice que sí se contempla).
10. El `.trashinfo` se borra aunque el elemento no se pudiera eliminar o se cancele (`fileops.cpp:164`, `pane.cpp:1656`, este antes de que acabe el trabajo): el elemento queda sin origen ni caducidad.
11. «Vaciar papelera» no pregunta en el menú contextual ni en la barra lateral (`pane.cpp:2243`, `sidebar.cpp:487`), y sí en su barra. Mover a la papelera corre en el hilo de la interfaz. Dentro de una subcarpeta de la papelera el menú es el normal.

**Trabajos e interfaz:**

12. **Varias ventanas** (`mainwindow.cpp:413`): cada ventana sigue todos los trabajos, así que el conflicto y el aviso de errores salen una vez por ventana, y manda la última respuesta.
13. Copiar una tubería con nombre (FIFO) se queda bloqueado al abrirla, sin poder cancelar (`fileops.cpp:223`). Los errores al cerrar el destino se ignoran.
14. Cortar y pegar vacía el portapapeles antes de saber si el movimiento salió bien (`pane.cpp:1620`); «Pegar dentro» no lo vacía nunca.
15. En inglés no se reconoce « (copy)» como sufijo previo (`fileops.cpp:573`): sale `a (copy) (copy).txt`.
16. Deshacer o rehacer un lote con intercambio de nombres falla con «Ya existe» (`undo.cpp:160-168`): no usa los temporales de REN-09.
17. Comprimir y cifrar resultados de búsqueda de varias subcarpetas usa solo los nombres con un único directorio (`pane.cpp:1743`, `crypto.cpp:198`): no los encuentra. Si falta `7z`/`bsdtar` no hay error y queda «Comprimiendo…»; si falla, queda la salida parcial.
18. Comparar: los errores de copia se pisan al volver a comparar (`compare.cpp:258-259`); carpeta frente a archivo muestra «Distintos, misma fecha», que no es cierto.

**Aplicaciones y otros:**

19. El orden de las recomendadas que no son predeterminadas es aleatorio (tabla hash, `apps.cpp:124-126`): puede cambiar la aplicación usada si no hay predeterminada. Fijar un orden. Una app instalada con Luna abierta no aparece hasta reiniciar; no se leen los `ESCRITORIO-mimeapps.list`; una entrada `Hidden=true` sin `Exec` no tapa a la del sistema; lanzar nunca informa de fallos.
20. Sin PipeWire en marcha el fragmento queda «sonando» en 0:00 (`clip.cpp:314`).
21. La ESPECIFICACION está desfasada: describe renombrar en lote con `#` (OPS-06) y «7z como respaldo» al listar comprimidos (PRV-04); el código no hace ninguna de las dos.

# E. Ventana, vistas, menús y atajos

## Ventana principal, panel y vistas

Convenciones: «panel» = un navegador de carpeta con su historial, filtro y selección; «panel activo» = el que recibe atajos y cabecera. Claves entre comillas invertidas = claves de `~/.config/luna/luna.conf`. «Lugar virtual» = `recent:///`, `starred:///` y `tag:///n`. «Carpeta admin» = ruta interna `admin:///…`. Todos los textos se dan en español (idioma del código; se traducen). El separador de datos es siempre `  ·  ` (dos espacios, punto medio, dos espacios).

### Estructura y geometría de la ventana

- **WIN-01** [C] Tamaño inicial de cada ventana: 1100×700. No se recuerda tamaño ni posición.
- **WIN-02** [C] De arriba abajo, sin márgenes: cabecera; fila de pestañas (solo con 2 o más); zona central; lista de trabajos (solo si hay alguno); barra de estado.
- **WIN-03** [C] Zona central: divisor horizontal entre contenido y barra lateral. Dentro del contenido, divisor vertical: páginas arriba y terminal integrado abajo. Ninguna parte se puede plegar a 0 arrastrando.
- **WIN-04** [C] Ambos divisores miden 5 px de agarre sobre el fondo oscuro, con una línea de 1 px del color `muted`. La línea va centrada, salvo junto a la barra lateral, donde se pinta pegada al contenido (así el agarre parece parte de la barra lateral).
- **WIN-05** [C] `look/moduleGap` = 1 («separados», tarjetas): márgenes de la ventana 6 px a izquierda, arriba y derecha y 2 px abajo; 6 px entre bandas; divisores de 6 px sin línea; margen interno de la barra lateral 4/4/4/4; terminal con margen interno de 3. Con 0 («juntos», por defecto): todo 0, divisores de 5 px, margen interno de la barra lateral 6 izq., 2 arriba, 4 der., 0 abajo.
- **WIN-06** [C] Título de la ventana: `<nombre del lugar> — Luna`. Nombre del lugar: «Recientes», «Destacados», nombre de la etiqueta, «Papelera», «Carpeta personal», «/ (administrador)» para la raíz admin, `/` para la raíz, o el nombre de la carpeta.
- **WIN-07** [C] El ancho mínimo de la ventana no puede depender de textos: título del panel, mensaje de estado y migas se encogen y se eliden. *Por qué:* un título con ruta larga pedía ~500 px por panel, ensanchaba la ventana más que su mosaico y cortaba el botón de menú.
- **WIN-08** [C] Al cambiar la anchura se recalcula la disposición solo al cruzar de clase: 0 = menos de 560 px, 1 = de 560 a 719, 2 = 720 o más. La clase es **por ventana** (*por qué:* una variable global confundía a la segunda ventana).
- **WIN-09** [C] Cambiar cualquier ajuste se aplica al momento a todas las ventanas; se guarda en disco 500 ms después (una sola escritura por ráfaga) y, si queda pendiente, al salir.
- **WIN-10** [C] Al aplicar ajustes solo se rehace lo necesario: los paneles se recargan si cambian iconos, tema o «mostrar cuántos elementos»; la barra lateral se reconstruye si cambian iconos, tema, letra o secciones visibles. *Por qué:* reconstruirla consulta todos los montajes.
- **WIN-11** [C] Al cerrar una ventana o panel con procesos hijos en marcha (git, compresión, montajes) primero se desconectan sus avisos, se matan y se espera hasta 1000 ms por cada uno. *Por qué:* cerrar durante `git status` provocaba un fallo.

### Cabecera

- **WIN-20** [C] Elementos posibles: `back`, `forward`, `up`, `path`, `search`, `menu`. Se disponen según la lista `toolbar/layout`: `|` abre grupo nuevo, `-x` oculta `x` conservando su sitio. Por defecto: `menu | back forward up | path | search`.
- **WIN-21** [C] Normalización de la lista: se descartan nombres desconocidos, repetidos y `|` iniciales, finales o seguidos; `path` y `menu` nunca se ocultan; lo que falte se añade al final, oculto (`path` y `menu`, visibles).
- **WIN-22** [C] La barra de ruta ocupa todo el ancho sobrante esté donde esté, y corta el grupo en curso. Separaciones: 8 px entre grupos, 4 px antes de la ruta, 6 px después. Márgenes de la cabecera: 6 px a los lados, 4 arriba y abajo.
- **WIN-23** [C] Iconos según `toolbar/iconSize` 0/1/2 = 16/20/24 px. Alto de botón h = icono + 16. Ancho: h+2; estilo agrupado: ancho h, alto h−2.
- **WIN-24** [C] `toolbar/style`: 0 solo iconos; 1 icono y texto («Atrás», «Adelante», «Subir», «Buscar»), que pasa a solo iconos si la ventana mide menos de 720 px; 2 iconos juntos, cada grupo en una pastilla con borde y separación 0 (en los demás, 2 px entre botones).
- **WIN-25** [C] Botón del logo: icono de Luna (icono + 2 px) y texto «Luna ▾» en negrita. Por debajo de 560 px, solo el icono (ancho h+2). Un clic abre el menú de la ventana (MNU-60).
- **WIN-26** [C] «Adelante» se oculta por debajo de 560 px aunque esté en la lista.
- **WIN-27** [C] Estado: Atrás y Adelante habilitados si hay historial; Subir, si la ruta (sin el prefijo admin) no es `/`.
- **WIN-28** [C] Textos de ayuda: «Atrás (Alt+←)», «Adelante (Alt+→)», «Carpeta superior (Alt+↑)», «Buscar (Ctrl+F)», «Menú de Luna».
- **WIN-29** [C] El botón Buscar alterna: si la barra de filtro está visible la cierra, si no la abre.
- **WIN-30** [C] Los botones de la cabecera y de la barra de estado nunca toman el foco del teclado.
- **WIN-31** [C] Clic derecho en un botón o grupo de la cabecera (no en la ruta): menú MNU-70.

### Pestañas

- **WIN-40** [C] Cada pestaña contiene uno o dos paneles. Texto = nombre del lugar; texto de ayuda = ruta completa. Se reordenan arrastrando; el texto largo se elide por el centro; no se estiran para llenar la fila.
- **WIN-41** [C] La fila de pestañas solo se ve con 2 o más. La «×» (18×18) solo aparece en la pestaña actual; ayuda «Cerrar pestaña (Ctrl+W)».
- **WIN-42** [C] Pestaña nueva siempre al final. Con Ctrl+T o el menú: abre la carpeta del panel activo y se activa. Desde clic central, «Abrir en pestaña nueva» o Ctrl+Intro en un panel: se abre **en segundo plano**. Desde la barra lateral: se activa.
- **WIN-43** [C] Clic central sobre una pestaña la cierra. Cerrar la única pestaña cierra la ventana.
- **WIN-44** [C] Al cambiar de pestaña se actualizan cabecera, ruta, título, modo de vista, botón de vista dividida y lugar marcado en la barra lateral.

### Vista dividida

- **WIN-50** [C] Activar (F3 o botón): se crea un segundo panel a la derecha con la misma carpeta y el mismo modo de vista, reparto a partes iguales, historial vacío, y pasa a ser el activo con el foco.
- **WIN-51** [C] Desactivar: se conserva el panel **activo** (sea cual sea) y se elimina el otro. Ocupa toda la pestaña.
- **WIN-52** [C] Cada panel muestra entonces un título fino: `<b>Nombre</b>  ruta` (ruta en color atenuado; vacía en lugares virtuales). Márgenes 8/3/8/3. Elisión: primero la ruta por el centro; si no queda sitio para más que «/…/» la ruta desaparece; después el nombre por la derecha. Texto de ayuda = ruta.
- **WIN-53** [C] Cada panel es una tarjeta con borde de 2 px `muted` y radio global; el activo, borde de acento y título en acento. Margen interno de 4 px. Con un solo panel: margen 0, o 3 si `look/moduleGap` = 1.
- **WIN-54** [C] Separación entre paneles 8 px y 6 px alrededor; con tarjetas, 6 px entre ellos y 0 alrededor.
- **WIN-55** [C] Un panel pasa a activo al recibir el foco, al pulsar cualquier botón del ratón en su vista, o al pulsar su título (que además le da el foco). Clic derecho en el título: lo activa y abre su menú de carpeta (MNU-40).
- **WIN-56** [C] «Abrir en el otro panel» (panel o barra lateral): si no había división, se crea y la carpeta se abre en el panel original (izquierda); el nuevo, con la carpeta de partida, queda activo. Si ya la había, se abre en el panel no activo.

### Barra lateral dentro de la ventana

- **WIN-60** [C] Posición: derecha por defecto (`sidebar/right`). Ancho entre 120 y 300 px: el justo para su línea más ancha, recalculado al cambiar letra o iconos **hasta que el usuario mueve el divisor**; desde entonces se respeta. El ancho no se guarda.
- **WIN-61** [C] Si la ventana mide menos de 720 px, su ancho inicial no pasa de la mitad de la ventana.
- **WIN-62** [C] Con `sidebar/autoHide` activo (por defecto no) y ventana de menos de 720 px, se esconde; F9 o su botón la muestran u ocultan solo para esa situación, sin cambiar el ajuste. Al volver a 720 px o más se olvida esa decisión. En los demás casos F9 y el botón cambian `sidebar/visible`.
- **WIN-63** [C] Abrir un lugar navega el panel activo y le devuelve el foco.

### Terminal integrado dentro de la ventana

- **WIN-70** [C] Se crea la primera vez que se muestra (F4), en la carpeta del panel activo. Alto = `terminal/height` (200 por defecto) acotado a [80, max(80, alto_central − 120)]. Arrastrar el divisor guarda el alto.
- **WIN-71** [C] Al mostrarlo toma el foco y se sitúa en la carpeta activa; al ocultarlo el foco vuelve al panel y el intérprete sigue vivo. Si el intérprete termina (`exit`), se cierra el panel y la próxima vez se abre uno nuevo.
- **WIN-72** [C] Mientras está visible sigue a la carpeta del panel activo al navegar o cambiar de panel o pestaña.
- **WIN-73** [C] Con él visible y `terminal/clickInserts` (por defecto sí), un clic simple en un elemento escribe su nombre entrecomillado para el intérprete más un espacio: solo el nombre si el intérprete está en esa carpeta, si no la ruta completa. Solo si está esperando órdenes. El clic se comunica al pasar el intervalo de doble clic del sistema (para distinguirlo); no con Ctrl o Mayús, ni en modo «un solo clic», ni en lugares virtuales.
- **WIN-74** [C] Compilación sin terminal: el botón y F4 no existen.

### Ventanas y sesión

- **WIN-80** [C] Ctrl+N abre otra ventana del mismo proceso en la carpeta personal. Cada ejecución de `luna` es un proceso independiente (no hay instancia única).
- **WIN-81** [C] Al cerrar una ventana se guardan `session/tabs` (ruta del **primer** panel de cada pestaña, en orden) y `session/split` (si la pestaña actual estaba dividida). Las rutas admin se guardan como la carpeta normal, para no pedir la contraseña al arrancar.
- **WIN-82** [C] Al arrancar sin rutas y con `behavior/restoreSession` (por defecto sí) se abren esas pestañas; si no hay, la carpeta personal. Se activa la primera pestaña y, si `session/split`, se divide solo esa, con ambos paneles en la misma carpeta. No se recuerdan la pestaña activa, la carpeta del segundo panel ni el historial.
- **WIN-83** [C] Con rutas en la línea de órdenes no se restaura nada, pero al cerrar esas pestañas pasan a ser la sesión guardada. Con varias ventanas manda la última en cerrarse.
- **WIN-84** [C] Cerrar no pregunta nada, tampoco con copias en curso.
- **WIN-85** [C] Caducidad de la papelera (`behavior/trashDays` > 0): una vez por proceso a los 20 s de abrir la primera ventana, después cada 6 h, y al momento si cambia el número de días; en segundo plano.

### Lista de trabajos y conflictos

- **WIN-90** [C] Cada trabajo (copiar, mover, eliminar, restaurar, vaciar) añade una fila: título (mínimo 220 px), barra de 6 px sin texto, detalle `D de T` archivos y, pasados 0,5 s y si hay bytes, `  ·  V/s` (media desde el principio), y botón «×» («Cancelar»). El avance va por bytes si se conocen y si no por archivos.
- **WIN-91** [C] Conflicto: diálogo modal que detiene el trabajo. Título «Ya existe «X»»; texto «En el destino ya hay un elemento llamado «X».»; debajo «Nuevo: tamaño, fecha» y «Existente: tamaño, fecha» (`d MMM yyyy HH:mm`). Botones: Reemplazar, Omitir, **Mantener ambos** (predeterminado), Cancelar. Casilla «Hacer lo mismo con los demás conflictos».
- **WIN-92** [C] Al terminar: se quita la fila (y la banda si era la última), se recargan la barra lateral y todos los paneles. Si hubo errores, aviso «Hubo problemas» no modal con los 12 primeros y «… y N más». Si el único error es «Cancelado.», no se avisa.

### Ventanas auxiliares

- **WIN-95** [C] «Atajos de teclado»: cuadro con tabla de dos columnas. Filas en orden: Alt+←/→/↑; Retroceso; Ctrl+L; Ctrl+P; Ctrl+F o escribir; Ctrl+T/Ctrl+W; Ctrl+Tab; F3/F6; F9; Ctrl+1…6; Ctrl+rueda, Ctrl+/−; Ctrl+H; F2; Supr/Mayús+Supr; Ctrl+C/X/V; Ctrl+Mayús+N; Alt+Intro; F4; Mayús+F4; Ctrl+Z/Ctrl+Mayús+Z; Ctrl+D; Ctrl+,; arrastrar con Ctrl/Mayús/ambos.
- **WIN-96** [C] «Acerca de Luna»: icono a 96 px, «Luna», «Explorador de archivos para Omarchy. Llamado así por Luna, la gata siamesa. 🐾» y una línea con las tecnologías usadas.
- **WIN-97** [C] Conectar a un servidor: sin dirección abre el diálogo; con ella muestra en el estado «Conectando con <servidor>…», monta y navega el panel activo. Si falla o se cancela, borra el estado. `admin:…` no monta: navega directamente.
- **WIN-98** [C] Los diálogos ponen Cancelar a la izquierda y Aceptar a la derecha, sin iconos en los botones. **Windows:** orden nativo (Aceptar, Cancelar).
- **WIN-99** [C] Los desplegables largos muestran una lista corta con barra de desplazamiento, nunca todos los elementos a la vez (prueba: 25 elementos no caben y la barra es visible). *Por qué:* en Wayland la lista superpuesta era más alta que la pantalla y no se podía desplazar.

## Panel y vistas

### Navegación

- **PAN-01** [C] Ir a una ruta: se normaliza (`.`/`..`/barras repetidas). Si es un archivo existente, se abre su carpeta y se selecciona. Se cierra el filtro y se vacía la selección. Una ruta inexistente se abre igual y muestra el error en el centro.
- **PAN-02** [C] Historial por panel, en memoria y sin límite. Ir a otra ruta apila la actual en «atrás» y vacía «adelante»; ir a la misma ruta solo recarga.
- **PAN-03** [C] Atrás selecciona la carpeta de la que se viene, si está en la lista. Adelante no selecciona nada.
- **PAN-04** [C] Subir selecciona la carpeta que se deja. En `/` (o `admin:///`) no hace nada. Desde la Papelera o un lugar virtual va a la carpeta personal. Cuenta como navegación nueva (se puede volver atrás).
- **PAN-05** [C] Elementos pedidos que aún no están en la lista (recién creados, copiados, renombrados) se seleccionan al aparecer; se desplaza la vista hasta el primero y, si es «nuevo», empieza su edición de nombre.
- **PAN-06** [C] El espacio libre se consulta en otro hilo en cada navegación (*por qué:* un montaje de red caído bloquea la consulta) y se descarta si ya se está en otra carpeta. No se consulta en lugares virtuales ni admin.
- **PAN-07** [C] Actualizar recarga conservando selección y desplazamiento. En un lugar virtual vuelve a leer la lista. Durante una búsqueda no hace nada.
- **PAN-08** [C] Destacados y Etiquetas abiertos se actualizan solos cuando cambian.
- **PAN-09** [L] Cada carpeta local visitada (ruta que empieza por `/` y no por `/run/user/`) en la que el usuario se queda 1500 ms se apunta en zoxide si está instalado: `nice -n 19 zoxide add -- <ruta>`; no se repite la última apuntada.

**Windows:** PAN-09: `zoxide add -- <ruta>` con prioridad de proceso IDLE; excluir rutas UNC.

### Selección, abrir y ratón

- **PAN-15** [C] Selección extendida: clic, Ctrl+clic (alternar), Mayús+clic (rango) y rectángulo en el vacío. La selección es **la misma para los seis modos** y se conserva al cambiar; se desplaza hasta el elemento actual.
- **PAN-16** [C] En iconos, el área de un elemento es solo lo dibujado (icono y texto): los huecos son fondo, tanto para el menú como para el rectángulo.
- **PAN-17** [C] Abrir con doble clic o, con `behavior/singleClick`, con un clic sin Ctrl ni Mayús.
- **PAN-18** [C] Abrir una carpeta la navega en el mismo panel. Excepciones: en **árbol** se despliega o pliega en el sitio (Intro sí entra); en **columnas** no navega, se recorre en las columnas (Intro sí entra).
- **PAN-19** [C] Abrir con el ratón un archivo que forma parte de la selección abre todos los archivos seleccionados (no las carpetas).
- **PAN-20** [C] Intro o «Abrir»: una sola carpeta → entra; varias cosas → cada carpeta en pestaña nueva en segundo plano y los archivos se abren. Ctrl+Intro: las carpetas siempre en pestaña nueva.
- **PAN-21** [C] En la Papelera, abrir un archivo con el ratón muestra sus Propiedades.
- **PAN-22** [C] Clic central en una carpeta (con `behavior/middleClickNewTab`, por defecto sí) la abre en pestaña nueva. Botones laterales del ratón: atrás y adelante.
- **PAN-23** [C] Programas y scripts: archivo con permiso de ejecución y tipo `application/x-executable`, `x-pie-executable`, `x-shellscript`, `x-sharedlib`, `text/x-python` o `text/x-python3`. Según `behavior/executableText`: 1 abrir, 2 ejecutar, 0 preguntar: «Archivo ejecutable», ««X» es un programa. ¿Qué quieres hacer?», botones Ejecutar, Ejecutar en terminal, Abrir, Cancelar (salta ese archivo). Se ejecuta en la carpeta del archivo; en terminal: `<terminal/command> <archivo>` (por defecto `xdg-terminal-exec`).
- **PAN-24** [C] El resto se apunta en Recientes y se abre con la aplicación predeterminada, agrupando los archivos de la misma aplicación. Los que no tienen: si son `.gpg/.pgp/.asc` (hay gpg y no es un lugar virtual) se ofrece descifrarlos; si no, diálogo «Abrir con…» con opción de hacerla predeterminada.
- **PAN-25** [C] Carpeta admin: abrir hace una copia de solo lectura (0400) en una carpeta privada y abre la copia. Estado: «Copiando «X» para abrirlo…» / «Copiando N archivos para abrirlos…» y luego «Abierto como copia de solo lectura: lo que cambies no llega a la carpeta de administrador.» Sin carpeta privada: «No hay sitio para la copia temporal.»
- **PAN-26** [C] En modo selector de archivos (`--chooser`), abrir archivos los devuelve a quien llama en vez de abrirlos.
- **PAN-27** [C] Espacio abre la vista previa del elemento actual si está seleccionado; si no, del primero seleccionado; sin selección, nada. No abre otra si ya hay una. Las flechas de la vista previa mueven la selección del panel al elemento anterior o siguiente en el orden visible (en árbol, la fila visible). En admin: solo archivos, una copia, sin recorrer.

**Windows:** PAN-23: extensiones de `PATHEXT` y `.ps1`/`.py` en lugar del permiso de ejecución; ejecutar con `ShellExecuteEx` y terminal `wt.exe`. PAN-25: sustituir por abrir con elevación (UAC); no hay carpetas admin separadas.

### Las seis vistas

- **PAN-30** [C] Orden y valor de `view/mode`: 0 Iconos, 1 Compacta, 2 Lista, 3 Lista detallada, 4 Árbol, 5 Columnas. El modo es de cada panel; elegirlo lo guarda además como predeterminado de los paneles nuevos, sin cambiar los demás abiertos.
- **PAN-31** [C] Zoom **global** para todos los paneles: iconos 0–5 = 32, 48, 64, 96, 128, 192 px (por defecto 2); las otras cinco vistas 0–3 = 16, 22, 32, 48 px (por defecto 1).
- **PAN-32** [C] El tamaño de letra de las vistas es `look/viewFontPt`; 0 = el del sistema.
- **PAN-33** [C] **Iconos**: rejilla centrada, reajustada al ancho. Celda: ancho max(icono+60, 128), alto icono + 3 líneas + 22. Icono apoyado abajo en su caja; nombre centrado hasta 3 líneas, cortado por palabra o por cualquier carácter, y la última elidida por el **centro**. Ancho del elemento: min(max(icono, texto)+14, celda−6); alto icono+14+líneas.
- **PAN-34** [C] Fondo redondeado (3 px) de acento: opacidad 75/255 seleccionado, 28/255 al pasar el ratón. Etiqueta de color: punto en la esquina superior derecha del icono, de diámetro icono×0,18 acotado a [8, 16].
- **PAN-35** [C] **Iconos con estilo «como Files»** (`look/iconStyle` = 2): mosaicos. Caja del dibujo: icono×4/3 de ancho por icono de alto. Celda: ancho max(redondeo(caja×1,4)+8, 152); alto 10 + caja + 9 + 2 líneas + 2 + línea de detalle + 26. Nombre hasta 2 líneas, elidido al final; en acento si está seleccionado. Debajo, detalle atenuado a 0,88 del tamaño (mínimo 6 pt): carpeta «N elementos» o «Vacía» (nada hasta contarlos); archivo `tamaño · dd/MM/yy`. El hueco del detalle se reserva desde el principio porque el recuento llega después.
- **PAN-36** [C] El corte del nombre en líneas se guarda en memoria por nombre (se vacía al cambiar ancho, letra o estilo, o con más de 50 000). *Por qué:* medir texto es lo caro al recolocar carpetas grandes.
- **PAN-37** [C] **Agrupar** (`view/groupBy` 0/1/2, solo en Iconos): encabezado con nombre en negrita, número de elementos atenuado y línea de 1 px; debajo, la misma rejilla. Las flechas ↑↓ cruzan encabezados buscando la columna más cercana; al desplazarse a la primera fila de un grupo se ve también su encabezado.
- **PAN-38** [C] **Compacta**: columnas de arriba abajo con desplazamiento horizontal; celda de 260 px por icono+8; icono a la izquierda y nombre elidido por el centro.
- **PAN-39** [C] **Lista**: Nombre, Tamaño, Modificado. **Lista detallada**: Nombre, Tamaño, Tipo, Modificado, Permisos, Propietario. **Árbol**: como Lista, con despliegue de carpetas. Nombre ocupa lo que sobra; anchos iniciales: Tamaño 130, Tipo 150, Modificado 140, Permisos 110, Propietario 100. Columnas movibles y redimensionables; no se guarda. Tamaño alineado a la derecha; permisos en letra monoespaciada; enlaces en cursiva.
- **PAN-40** [C] Panel estrecho: al cambiar de ancho se muestran todas las columnas y se esconden, en este orden, hasta que al nombre le queden ≥ 200 px: detallada → Propietario, Permisos, Tipo, Modificado, Tamaño; lista y árbol → Modificado, Tamaño.
- **PAN-41** [C] Pulsar un encabezado ordena por esa columna; otra vez, invierte. El orden (`view/sortColumn` 0–5 en el orden de la detallada, `view/sortDescending`, `view/foldersFirst`) es global. Con «carpetas primero», van arriba en ambos sentidos. Empates: por nombre.
- **PAN-42** [C] **Árbol**: flecha fina (trazo de 1,5 px, extremos redondos, 60 % de opacidad y 100 % al pasar el ratón); sin líneas guía.
- **PAN-43** [C] **Columnas**: cada carpeta elegida abre su contenido a la derecha; columnas con tirador. La carpeta del panel (ruta, pegar, nueva carpeta) sigue siendo la de la primera columna.
- **PAN-44** [C] En las cinco vistas de lista, la etiqueta es un punto 6 px tras el nombre, de diámetro 0,42 × alto acotado a [6, 10], sin salirse de la celda.
- **PAN-45** [C] Color del nombre: rojo si es enlace roto; atenuado si es oculto; git: nuevo verde, modificado amarillo, conflicto rojo. Las demás columnas, atenuadas. Texto de ayuda: ruta completa; «→ destino» si es enlace; «No tienes permiso para ver esta carpeta.» / «…para leer este archivo.».
- **PAN-46** [C] Solo se reordena cuando cambia columna, sentido, carpetas primero u ocultos (*por qué:* el zoom también aplica ajustes y reordenar una carpeta grande es caro).

### Mensajes centrales

- **PAN-50** [C] Texto centrado atenuado (15 px), sin interceptar el ratón, por esta prioridad: error de la carpeta; y si ya terminó de cargar y no hay nada visible: «Sin resultados» (búsqueda) → «Nada coincide con «X»» (filtro) → «Nada coincide con los filtros» (fecha/tamaño) → «No has abierto archivos últimamente» → «Nada destacado todavía: clic derecho → Destacar» → «Nada lleva esta etiqueta: clic derecho → Etiqueta» → «La papelera está vacía» → «Carpeta vacía».
- **PAN-51** [L] Carpeta local que falla por falta de permiso (lectura y entrada denegadas, no remota ni papelera): botón «Abrir como administrador» centrado, 24 px bajo el medio. Si falla una carpeta admin (p. ej. contraseña cancelada): «Volver a intentarlo», que vuelve a pedirla. Una carpeta legible no tiene botón.
- **PAN-52** [C] En la Papelera, barra superior: «Papelera: los elementos se pueden restaurar a su ubicación original.» y botón «Vaciar papelera», que pregunta «¿Eliminar definitivamente todo lo que hay en la papelera?» (Sí/No).

**Windows:** PAN-51: «Continuar como administrador» con relanzamiento elevado (UAC).

### Filtro y búsqueda

- **PAN-60** [C] Barra bajo la lista, de izquierda a derecha: lupa; campo; «Subcarpetas» (alternable); «Contenido» (alternable); «Filtros» (menú); cerrar. Texto de fondo: «Filtrar por nombre (Intro busca en subcarpetas)», o con Contenido «Texto que contienen los archivos (aquí y en subcarpetas)».
- **PAN-61** [C] Escribir en la vista un carácter imprimible que no sea espacio (sin modificadores o con Mayús) abre la barra y lo añade, si `behavior/typeToSearch` (por defecto sí). Si no, se salta al elemento cuyo nombre empieza así.
- **PAN-62** [C] Sin Subcarpetas: filtra al instante la carpeta abierta; el nombre contiene el texto, sin distinguir mayúsculas (sí tildes). No filtra dentro de carpetas desplegadas.
- **PAN-63** [C] Con Subcarpetas: busca 350 ms después de la última tecla, con al menos 2 caracteres (3 si Contenido), recortando espacios.
- **PAN-64** [C] Intro: activa Subcarpetas y busca ya, sin mínimo. Activar Contenido activa Subcarpetas; quitar Subcarpetas quita Contenido, vuelve a la carpeta y deja el texto como filtro.
- **PAN-65** [C] En lugares virtuales no hay búsqueda: Subcarpetas se oculta (también en admin) e Intro no hace nada.
- **PAN-66** [C] Al abrir, Subcarpetas parte de `behavior/searchRecursive` (por defecto no).
- **PAN-67** [C] Menú Filtros, sección «Modificado»: En cualquier fecha, Hoy (desde medianoche), Últimos 7 días, Últimos 30 días (desde ahora menos esos días), Este año. Sección «Tamaño»: Cualquier tamaño, Menos de 1 MB, Más de 1 MB, Más de 100 MB, Más de 1 GB (1 MB = 1 048 576 bytes; con límite de tamaño no se muestran carpetas). Una opción marcada por sección. Se suman al filtro o la búsqueda. El botón dice «Filtros: 7 días · > 1 MB» y nunca se corta.
- **PAN-68** [C] Esc (en el campo o en la vista) o «×» cierra: borra texto, Contenido y límites, vuelve a la carpeta si había búsqueda y devuelve el foco a la vista. Navegar también la cierra.
- **PAN-69** [C] ↓ en el campo pasa a la vista y, si no hay selección, selecciona el primero.
- **PAN-70** [C] En resultados, la columna Tipo se llama «Ubicación» y muestra la carpeta relativa (`./sub`). Nueva carpeta y nuevo archivo no hacen nada.

### Estado git del panel

- **PAN-75** [C] Se busca `.git` (carpeta o archivo) subiendo desde la carpeta abierta. No en lugares virtuales, admin ni bajo `/run/user/`, ni si `git` no está instalado.
- **PAN-76** [C] Orden: `nice -n 10 git -C <carpeta> status --porcelain=v1 -z -b --untracked-files=normal -- .` con `LC_ALL=C` y `GIT_OPTIONAL_LOCKS=0` (para no competir con un git del usuario). Nunca dos a la vez: un cambio durante su ejecución pide otra al acabar. Código distinto de 0: se ignora.
- **PAN-77** [C] Se repite al navegar y 700 ms después de que cambien `.git/index`, `.git/HEAD` o la lista de elementos (no en búsqueda).
- **PAN-78** [C] Lectura: entradas separadas por NUL; `## ` es la rama; si X es `R` o `C`, la entrada siguiente es el nombre viejo y se salta. Estado: conflicto si contiene `U` o es `AA`/`DD`; nuevo si `??` o X=`A`; si no, modificado. Cada ruta marca el elemento de esta carpeta que la contiene; prioridad conflicto > modificado > nuevo.
- **PAN-79** [C] Resumen: `rama ↑a ↓b  ·  cambios`, con «sin cambios», «1 cambio» o «N cambios»; ↑ y ↓ solo si hay. Sin confirmaciones, el nombre tras «No commits yet on »; HEAD suelto: «sin rama».

**Windows:** `git.exe` con prioridad BELOW_NORMAL en lugar de `nice`.

### Acciones del panel

- **PAN-80** [C] **Renombrar**: uno → edición en la propia vista con el nombre entero seleccionado (extensión incluida). Intro o perder el foco acepta, Esc cancela. Se recortan espacios; vacío o igual no hace nada; con `/`: «El nombre no puede contener «/».»; ocupado: «Ya existe «X».»; otro fallo: «No se pudo renombrar: …». Varios → diálogo de renombrar en lote (no en admin); quedan seleccionados con sus nombres nuevos. En la Papelera no hace nada.
- **PAN-81** [C] **Nueva carpeta** «Nueva carpeta» y **archivo vacío** «Archivo nuevo.txt»: nombre libre, se selecciona y se edita. No en Papelera ni búsqueda. Fallo: «No se pudo crear la carpeta (¿sin permisos?).» / «…el archivo (¿sin permisos?).».
- **PAN-82** [C] **Nombre libre**: si está ocupado (o es un enlace roto), quitar del nombre base « (copia)» o « (copia N)» y probar « (copia)», « (copia 2)», « (copia 3)»… antes de la extensión. Extensión = la completa (`.tar.gz`) salvo que mida más de 10 caracteres con el punto; entonces la última. Los que empiezan por punto no tienen extensión.
- **PAN-83** [C] **Copiar / Cortar**: estado «N elemento(s) copiados al portapapeles» / «N elemento(s) cortados». Cortar no actúa en la Papelera.
- **PAN-84** [C] **Pegar** en la carpeta del panel (no en Papelera ni virtual): copia, o mueve si se cortó, y entonces vacía el portapapeles al empezar. Al terminar selecciona lo pegado.
- **PAN-85** [C] **Papelera** (Supr): pregunta solo con `behavior/confirmTrash` (por defecto no): «¿Mover N elemento(s) a la papelera?». Si algo falla, muestra los errores y «¿Eliminarlos definitivamente?». En la Papelera y en admin equivale a eliminar.
- **PAN-86** [C] **Eliminar definitivamente**: con `behavior/confirmDelete` (por defecto sí), y siempre en admin: «¿Eliminar definitivamente «X»? No se puede deshacer.» o «…N elementos?…», con «No» predeterminado. En la Papelera borra también su `.trashinfo`.
- **PAN-87** [C] **Copiar ruta**: rutas seleccionadas, o la del panel, una por línea, sin prefijo admin. Estado «Ruta copiada».
- **PAN-88** [C] **Comprimir…**: pregunta «Formato de «X»:» entre `.zip` (inicial), `.tar.gz`, `.tar.xz`, `.tar.zst`, `.7z`. X = nombre sin última extensión si es uno; si son varios, el de la carpeta («archivo» si vacío). Con nombre libre, en la carpeta del panel: `bsdtar -a -cf <salida> -- <nombres>` o `7z a <salida> -- <nombres>`, ejecutados en esa carpeta. Estado: «Comprimiendo…», «Creado «X»» o «Error al comprimir».
- **PAN-89** [C] **Extraer aquí**: por cada seleccionado, carpeta nueva con nombre libre sin la extensión (`.tar.gz`, `.tar.xz`, `.tar.zst`, `.tar.bz2`, `.tgz`, `.zip`, `.7z`, `.rar`, `.tar`): `bsdtar -xf <archivo> -C <carpeta>`, o para 7z y rar `7z x -o<carpeta> <archivo>`. Estado: «Extrayendo…», «Extraído en «X»» o «Error al extraer».
- **PAN-90** [C] **Mover a / Copiar a** (menú MNU-31): destino elegido o diálogo de carpetas «Mover N elemento(s) a…» con botones «Mover aquí»/«Copiar aquí» y Cancelar. Si el destino es el propio elemento o está dentro: «No se puede meter «X» dentro de sí misma.» El destino pasa al principio de `transfer/recent` (máximo 8, sin repetir). Estado: «Moviendo N elemento(s) a X» / «Copiando…».
- **PAN-91** [C] **Crear enlace**: enlace simbólico a cada seleccionado en la carpeta del panel, con nombre libre.
- **PAN-92** [C] **Abrir terminal** (aparte): en la carpeta seleccionada si hay exactamente una; si no, en la del panel; en lugares virtuales, en la carpeta del primer seleccionado o la personal. Orden `uwsm-app -- <terminal>` si existe, o `<terminal>`, con esa carpeta de trabajo.
- **PAN-93** [C] **Imágenes** (ImageMagick): una orden cada vez, `nice -n 10 magick …`. Girar, en el propio archivo: `mogrify -auto-orient -rotate 90|-90 <archivo>`. Reducir, en copia: `<archivo> -auto-orient -resize <geom> <base><sufijo>.<ext>`, con geom/sufijo `3840x3840>`/« (3840 px)», `1920x1920>`/« (1920 px)», `1280x1280>`/« (1280 px)», `50%`/« (50 %)». Convertir, en copia: `<archivo> -auto-orient [-quality 92 si JPG] <base>.<ext>`, saltando las que ya son de ese formato. Nombre ocupado: añade « (2)», « (3)»…; nunca sobrescribe.
- **PAN-94** [C] Estado al acabar: «Imagen girada» / «N imágenes giradas», «Copia reducida creada» / «N copias reducidas creadas», «Imagen convertida a JPG» / «N imágenes convertidas a JPG»; con fallos añade « (N con errores)».
- **PAN-95** [C] **Invertir selección** y **Seleccionar todo** actúan sobre lo visible (filtrado) del nivel superior.
- **PAN-96** [L] En carpetas admin, terminal, comprimir, extraer, cifrar, enlaces, abrir con y renombrar en lote responden «Eso no está disponible en una carpeta de administrador.» Se vuelve a leer al acabar cualquier trabajo porque no se puede vigilar.
- **PAN-97** [C] **Comparar con el otro panel** y **Buscar duplicados** abren ventanas no modales; al cerrarse se recargan los paneles implicados.

**Windows:** `tar.exe` (bsdtar incluido en Windows 10+) y `7z.exe`; enlaces: simbólico si hay modo desarrollador, si no acceso directo `.lnk`; terminal `wt.exe -d <carpeta>`; papelera con `IFileOperation`; caracteres prohibidos en nombres: `\ / : * ? " < > |`, nombres reservados y punto o espacio final.

## Atajos

Los atajos valen en toda la ventana y actúan sobre el panel activo. Un campo de texto con el foco se queda con los suyos (Ctrl+C/X/V/Z/A, Supr, cursores). Con el foco en el terminal integrado todas las teclas son suyas salvo F4 y Mayús+F4. Los atajos dibujados en los menús son solo rótulos (*por qué:* dos asignaciones vivas de la misma tecla se anulaban entre sí).

| ID | Teclas | Acción | Port. |
|---|---|---|---|
| KEY-01 | Alt+← / Alt+→ | Atrás / adelante | [C] |
| KEY-02 | Alt+↑ | Carpeta superior | [C] |
| KEY-03 | Alt+Inicio | Carpeta personal | [C] |
| KEY-04 | Ctrl+T | Pestaña nueva en la misma carpeta | [C] |
| KEY-05 | Ctrl+W | Cerrar pestaña (la última cierra la ventana) | [C] |
| KEY-06 | Ctrl+Tab, Ctrl+AvPág | Pestaña siguiente, circular | [C] |
| KEY-07 | Ctrl+Mayús+Tab, Ctrl+RePág | Pestaña anterior, circular | [C] |
| KEY-08 | Ctrl+N | Ventana nueva en la carpeta personal | [C] |
| KEY-09 | F5, Ctrl+R | Actualizar | [C] |
| KEY-10 | Ctrl+L | Escribir la ruta | [C] |
| KEY-11 | Ctrl+P | Ir a una carpeta | [C] |
| KEY-12 | Ctrl+F | Abrir el filtro y darle el foco (no lo cierra) | [C] |
| KEY-13 | Ctrl+H | Mostrar u ocultar archivos ocultos | [C] |
| KEY-14 | Ctrl+1 … Ctrl+6 | Iconos, Compacta, Lista, Lista detallada, Árbol, Columnas | [C] |
| KEY-15 | Ctrl++ , Ctrl+= | Iconos más grandes | [C] |
| KEY-16 | Ctrl+− | Iconos más pequeños | [C] |
| KEY-17 | F2 | Renombrar (en lote si hay varios) | [C] |
| KEY-18 | Supr | Mover a la papelera | [C] |
| KEY-19 | Mayús+Supr | Eliminar definitivamente | [C] |
| KEY-20 | Ctrl+C / Ctrl+X / Ctrl+V | Copiar / cortar / pegar | [C] |
| KEY-21 | Ctrl+A | Seleccionar todo | [C] |
| KEY-22 | Ctrl+Mayús+I | Invertir selección | [C] |
| KEY-23 | Ctrl+Z | Deshacer | [C] |
| KEY-24 | Ctrl+Mayús+Z, Ctrl+Y | Rehacer | [C] |
| KEY-25 | Ctrl+Mayús+N | Nueva carpeta | [C] |
| KEY-26 | Ctrl+Mayús+C | Copiar ruta | [C] |
| KEY-27 | Alt+Intro | Propiedades de la selección o, sin ella, de la carpeta (no en admin) | [C] |
| KEY-28 | F3 | Vista dividida sí/no | [C] |
| KEY-29 | F6 | Pasar al otro panel | [C] |
| KEY-30 | F4 | Terminal integrado sí/no | [C] |
| KEY-31 | Mayús+F4 | Terminal aparte | [C] |
| KEY-32 | F9 | Barra lateral sí/no (WIN-62) | [C] |
| KEY-33 | Ctrl+D | Añadir la carpeta a marcadores (no en virtuales ni admin) | [C] |
| KEY-34 | Ctrl+, | Ajustes | [C] |
| KEY-35 | Ctrl+Q | Cerrar todas las ventanas | [C] |

Con el foco en una vista:

| ID | Teclas | Acción | Port. |
|---|---|---|---|
| KEY-40 | Intro (principal o numérico) | Abrir la selección | [C] |
| KEY-41 | Ctrl+Intro | Abrir; las carpetas en pestaña nueva | [C] |
| KEY-42 | Retroceso, sin modificadores | Carpeta superior | [C] |
| KEY-43 | Espacio, sin modificadores ni repetición | Vista previa | [C] |
| KEY-44 | Esc | Cerrar el filtro si está abierto | [C] |
| KEY-45 | Carácter imprimible | Filtrar (PAN-61) | [C] |
| KEY-46 | Flechas, Inicio, Fin, RePág, AvPág; con Mayús amplían, con Ctrl mueven sin seleccionar | Mover el elemento actual | [C] |
| KEY-47 | ← / → en Árbol | Plegar / desplegar | [C] |

En campos:

| ID | Dónde y tecla | Acción | Port. |
|---|---|---|---|
| KEY-50 | Filtro: Esc / Intro / ↓ | Cerrar / buscar en subcarpetas / pasar a la vista | [C] |
| KEY-51 | Ruta: Intro / Esc | Ir / descartar lo escrito y volver a las migas | [C] |
| KEY-52 | Renombrar: Intro / Esc | Aceptar / cancelar | [C] |

Ratón y panel táctil:

| ID | Gesto | Acción | Port. |
|---|---|---|---|
| KEY-60 | Doble clic (o clic, según ajuste) | Abrir (PAN-17…19) | [C] |
| KEY-61 | Clic central en carpeta / en pestaña | Pestaña nueva / cerrar pestaña | [C] |
| KEY-62 | Botones Atrás / Adelante en una vista | Historial | [C] |
| KEY-63 | Ctrl+rueda en una vista | Zoom, un nivel por evento | [C] |
| KEY-64 | Mayús+rueda | Desplazamiento horizontal | [C] |
| KEY-65 | Deslizar dos dedos a los lados | Atrás / adelante (SCR-10) | [C] |
| KEY-66 | Clic izquierdo en el hueco de la barra de ruta | Escribir la ruta | [C] |
| KEY-67 | Clic derecho: elemento; fondo, ruta o título de panel; cabecera | MNU-01; MNU-40; MNU-70 | [C] |

## Menús

Cada tabla está en orden; «—» es un separador. Los separadores iniciales, finales o seguidos no se ven.

### Reglas

- **MNU-00** [C] Clic derecho sobre un elemento no seleccionado lo deja como única selección; sobre uno seleccionado conserva toda la selección; en el vacío la borra.

### Menú de elementos (carpeta normal o lugar virtual)

T = todos carpetas; F = todos archivos; si hay mezcla no aparece ninguna entrada de abrir. 1 = exactamente uno. V = lugar virtual.

| ID | Entrada | Condición | Port. |
|---|---|---|---|
| MNU-01 | Abrir | T | [C] |
| MNU-02 | Abrir en pestaña nueva | T | [C] |
| MNU-03 | Abrir en el otro panel | T, 1 | [C] |
| MNU-04 | Abrir en el escritorio ▸ (MNU-33) | T, y existe `HYPRLAND_INSTANCE_SIGNATURE` | [O] |
| MNU-05 | Abrir terminal aquí | T | [C] |
| MNU-06 | Reproducir en Sonata | T, `sonata` instalado. `uwsm-app -- sonata --play <rutas>` o sin uwsm | [O] |
| MNU-07 | Ver qué ocupa espacio | T, 1, no V, existen `~/.config/omarchy/plugins/julss.disk` y `omarchy-shell`. `omarchy-shell shell summon julss.disk {"path":…,"view":"treemap"}` | [O] |
| MNU-08 | Buscar duplicados… | T, 1, no remota | [C] |
| MNU-09 | Abrir como administrador | T, 1, no remota | [L] |
| MNU-10 | Abrir con <aplicación>, o Abrir si no hay predeterminada | F; según el tipo del primero, con el icono de la aplicación | [C] |
| MNU-11 | Abrir con ▸ (MNU-30) | F | [C] |
| MNU-12 | Abrir en el escritorio ▸ | F, Hyprland | [O] |
| MNU-13 | Imagen ▸ (MNU-32) | F, todas `image/*` salvo SVG, no V, `magick` instalado | [C] |
| MNU-14 | Acciones ▸ (MNU-34) | siempre | [C] |
| | — | | |
| MNU-15 | Cortar (Ctrl+X) · Copiar (Ctrl+C) | siempre | [C] |
| MNU-16 | Pegar dentro | T, 1; deshabilitada sin archivos en el portapapeles | [C] |
| MNU-17 | Copiar ruta | siempre | [C] |
| MNU-18 | Abrir la carpeta que lo contiene (y lo selecciona) | V, 1 | [C] |
| MNU-19 | Quitar de destacados si todos lo están; si no, Destacar | siempre | [C] |
| MNU-20 | Etiqueta ▸ (MNU-35) | siempre | [C] |
| | — | | |
| MNU-21 | Mover a ▸ · Copiar a ▸ (MNU-31) | siempre | [C] |
| | — | | |
| MNU-22 | Renombrar… (1) / Renombrar en lote… (F2) · Mover a la papelera (Supr) · Eliminar definitivamente (Mayús+Supr) | siempre | [C] |
| | — | | |
| MNU-23 | Extraer aquí | no V; el tipo por extensión de alguno contiene `zip`, `tar`, `compressed`, `7z` o `rar` | [C] |
| MNU-24 | Comprimir… | no V | [C] |
| MNU-25 | Descifrar aquí | no V, gpg instalado, algún archivo `.gpg/.pgp/.asc` | [C] |
| MNU-26 | Comprimir y cifrar… | no V, gpg instalado | [C] |
| MNU-27 | Crear enlace | no V | [C] |
| MNU-28 | Añadir a marcadores | T, 1 | [C] |
| | — y Git ▸ (MNU-36) | no V y dentro de un repositorio | [C] |
| | — | | |
| MNU-29 | Propiedades (Alt+Intro) | siempre | [C] |

**Windows:** MNU-04, 06, 07 y 12: no aplican (escritorios virtuales: `IVirtualDesktopManager` no permite lanzar en otro). MNU-09: «Ejecutar como administrador» en programas, con el verbo `runas`.

### Submenús

- **MNU-30** [C] **Abrir con**: aplicaciones del tipo del primer archivo, con icono; la predeterminada lleva «  (predeterminada)»; — ; «Otra aplicación…». Elegir una apunta en Recientes.
- **MNU-31** [C] **Mover a / Copiar a**: «Otro panel: <carpeta>» si hay otro panel con ruta distinta, — ; hasta 5 de los destinos recientes, — ; Carpeta personal, Documentos, Descargas, Música, Imágenes, Vídeos, Escritorio; — y marcadores locales con su etiqueta; — ; «Elegir carpeta…». Se omiten: carpetas que no existen, la del panel, repetidas y las que son un elemento seleccionado o están dentro de él. Texto de ayuda = ruta.
- **MNU-32** [C] **Imagen**: Girar a la derecha, Girar a la izquierda (con « (N)» si son varias); — ; Reducir tamaño (copia) ▸ Máximo 3840 px (4K), Máximo 1920 px, Máximo 1280 px, La mitad (50 %); Convertir a (copia) ▸ JPG, PNG, WEBP.
- **MNU-33** [O] **Abrir en el escritorio**: se llena al abrirse con `hyprctl -j activeworkspace` y `hyprctl -j workspaces` (1000 ms de espera máxima cada una). Por cada escritorio de id > 0 distinto del actual, en orden: «Escritorio N  ·  1 ventana» / «K ventanas»; — ; «Escritorio nuevo (N)» con el menor número libre. Abre allí con la aplicación predeterminada sin cambiar de escritorio. **Windows:** no aplica.
- **MNU-34** [C] **Acciones**: programas de la carpeta de acciones válidos para todos los seleccionados, por nombre; si ninguno, «Ninguna para esto» deshabilitada; — ; «Abrir la carpeta de acciones». Se ejecutan en la carpeta del panel (en V, la del primer seleccionado).
- **MNU-35** [C] **Etiqueta**: los 7 colores, marcado el que tengan **todos**; — ; «Quitar etiqueta», habilitada si alguno tiene.
- **MNU-36** [C] **Git** (solo con git), primero según la selección y después — y el repositorio:

| Entrada | Condición |
|---|---|
| Ver cambios | cambios en disco o en el índice |
| Añadir al índice (git add) | sin seguimiento, cambios en disco o conflicto |
| Quitar del índice | algo en el índice |
| Descartar cambios (restaurar)… | cambios y sin conflicto |
| Resolver con mi versión · Resolver con la versión de ellos | conflicto |
| Historial… | con seguimiento y no ignorado |
| Quién cambió cada línea (blame) | lo mismo, y un solo archivo |
| Ignorar (añadir a .gitignore) | sin seguimiento |
| Dejar de seguir (sin borrarlo) | con seguimiento y sin cambios |
| — | |
| Confirmar cambios (commit)… | siempre |
| Traer cambios (pull) · Enviar cambios (push) · Actualizar remotos (fetch) | hay algún remoto |
| Rama: <actual> ▸ ramas locales (actual marcada), —, Nueva rama… | siempre |
| Guardar cambios aparte (stash) | siempre |
| Recuperar lo guardado (stash pop) | hay algo guardado |
| — · Historial del repositorio… | siempre |
| Abrir lazygit | instalado |

### Papelera y carpetas admin, con elementos

- **MNU-37** [C] Papelera: Restaurar; Eliminar definitivamente; — ; Propiedades.
- **MNU-38** [L] Admin: si T: Abrir, Abrir en pestaña nueva, Abrir en el otro panel (1). Si F: Abrir una copia de solo lectura, Vista previa (1). — ; Cortar; Copiar; Pegar dentro (T, 1); Copiar ruta; — ; Copiar a ▸; — ; Renombrar… (1); Eliminar definitivamente. **Windows:** no aplica.

### Menú de la carpeta (fondo de la vista, barra de ruta o título del panel)

En la Papelera solo tiene «Vaciar papelera» (sin confirmación). En los demás sitios:

| ID | Entrada | Condición | Port. |
|---|---|---|---|
| MNU-40 | Deshacer <operación> (Ctrl+Z) · Rehacer <operación> (Ctrl+Mayús+Z) | deshabilitadas si no hay nada. Ej.: «Deshacer mover «foto.jpg»», «Deshacer copiar 3 elementos» | [C] |
| | — | | |
| MNU-41 | Nueva carpeta (Ctrl+Mayús+N) · Nuevo archivo vacío · Pegar (Ctrl+V; deshabilitada sin archivos) | no V | [C] |
| | — | no V | |
| MNU-42 | Abrir terminal aquí (Mayús+F4) | no V, no admin | [C] |
| MNU-43 | Copiar ruta de la carpeta | no V | [C] |
| MNU-44 | Actualizar (F5) · Salir del modo administrador | solo admin | [L] |
| MNU-45 | Reproducir la carpeta en Sonata | no V, no admin, instalado | [O] |
| MNU-46 | Ver qué ocupa espacio | no V, no admin, julss.disk | [O] |
| MNU-47 | Buscar duplicados… | no V, no admin, no remota | [C] |
| MNU-48 | Comparar con el otro panel… | hay otro panel con otra ruta, y ninguno es V, admin ni Papelera | [C] |
| MNU-49 | Abrir como administrador | no V, no admin, no remota | [L] |
| MNU-50 | Git ▸ (parte de repositorio); fuera de uno, «Crear repositorio git aquí» (`git init`) | no V, no admin, git instalado | [C] |
| MNU-51 | Seleccionar todo (Ctrl+A) | siempre | [C] |
| | — | | |
| MNU-52 | Vista ▸ los seis modos, marcado el actual | siempre | [C] |
| MNU-53 | Ordenar por ▸ Nombre, Tamaño, Tipo, Fecha de modificación, Permisos, Propietario; — ; Descendente; Carpetas primero | siempre | [C] |
| MNU-54 | Agrupar por ▸ Sin agrupar, Tipo, Fecha de modificación | vista de iconos | [C] |
| MNU-55 | Mostrar archivos ocultos (Ctrl+H), con marca | siempre | [C] |
| | — | no V, no admin | |
| MNU-56 | Añadir carpeta a marcadores (Ctrl+D) · Propiedades de la carpeta | no V, no admin | [C] |

**Windows:** MNU-44, 45, 46 y 49: no aplican. Permisos y Propietario se sustituyen por Atributos y Propietario (`GetNamedSecurityInfo`).

### Menú de la ventana (botón Luna ▾)

- **MNU-60** [C] En orden: Ventana nueva (Ctrl+N); Pestaña nueva (Ctrl+T); Nueva carpeta (Ctrl+Mayús+N); — ; Deshacer … (Ctrl+Z); Rehacer … (Ctrl+Mayús+Z), con texto y estado recalculados al abrir; — ; Mostrar archivos ocultos (Ctrl+H, con marca); Ir a la papelera; Recientes; Destacados; Ir a una carpeta… (Ctrl+P); Conectar a un servidor…; — ; Barra superior… (abre MNU-70 en el cursor); Ajustes (Ctrl+,); Atajos de teclado; Acerca de Luna.

### Otros menús

- **MNU-70** [C] **Cabecera**: sección «Estilo de la barra»: Solo iconos, Iconos y texto, Iconos juntos; sección «Tamaño de los iconos»: Pequeños, Medianos, Grandes; sección «Botones» (marcados los visibles): Atrás, Adelante, Carpeta superior, Buscar; — ; «Ordenar y agrupar botones…» (Ajustes en la página «Barra superior»). Ocultar un botón conserva su sitio.
- **MNU-71** [C] **Modo de vista** (barra de estado): los seis modos con Ctrl+1…6, exclusivos; — ; Iconos más grandes (Ctrl++); Iconos más pequeños (Ctrl+−); Mostrar archivos ocultos (Ctrl+H, con marca).

## Arrastrar y soltar

- **DND-01** [C] Se arrastra la selección desde cualquiera de las seis vistas; se ofrece como lista de URI sin repetidos (`file://`; `admin://` en carpetas admin) con copiar, mover y enlazar, mover por defecto. La vista nunca quita filas por su cuenta: lo hace el cambio real en disco.
- **DND-02** [C] Destino: carpeta bajo el cursor → dentro; archivo → su carpeta; vacío → la carpeta del panel.
- **DND-03** [C] Dentro de la **misma vista** solo es destino una carpeta no seleccionada; lo demás se rechaza. *Por qué:* los archivos ya están ahí y la vista de iconos los recolocaba.
- **DND-04** [C] Entre paneles, entre ventanas y desde otras aplicaciones se acepta en las seis vistas. *Por qué:* la de iconos rechazaba lo que venía del otro panel.
- **DND-05** [C] Modificadores leídos **al soltar**: Ctrl+Mayús → enlace; Ctrl → copiar; Mayús → mover; ninguno → mover si el primer elemento y el destino están en el mismo disco, si no copiar.
- **DND-06** [C] Soltar en la Papelera (o dentro) manda a la papelera sin preguntar, con cualquier modificador.
- **DND-07** [L] Si origen o destino es admin: copiar, o mover con Mayús; a la Papelera, nada.
- **DND-08** [C] En un lugar virtual abierto en el panel no se puede soltar nada.
- **DND-09** [C] Soltar en la barra lateral: Recientes → nada; Destacados → destacar; una etiqueta → ponerla; Papelera → a la papelera; otra carpeta → copiar con Ctrl o si es otro disco, si no mover. Mayús no influye. Elementos admin: solo a carpetas.
- **DND-10** [C] Solo cuentan los URI locales y `admin:`; el resto se ignora.
- **DND-11** [C] Las pestañas y la barra de ruta no son destino. Pasar por encima de una carpeta no la abre.

**Windows:** `CF_HDROP` con `IDropSource`/`IDropTarget`; la misma regla (mismo volumen mueve, otro copia); Ctrl+Mayús crea acceso directo. DND-07 no aplica.

## Barra de ruta

- **PATH-01** [C] Alto 36 px, con borde y radio global. Contenido: migas o campo de texto; botón «Conectar a un servidor (SSH, FTP, SMB…)», oculto si la barra mide menos de 300 px; botón que alterna migas y texto («Escribir la ruta (Ctrl+L)» / «Mostrar la ruta como botones»). Iconos de 18 px.
- **PATH-02** [C] El modo se recuerda en `view/pathbarText` (por defecto migas). Al pasar a texto, el campo toma el foco.
- **PATH-03** [C] Ctrl+L o clic izquierdo en el hueco: campo con la ruta completa seleccionada; vacío en Papelera y lugares virtuales. En modo migas, vuelve a ellas al perder el foco o con Esc.
- **PATH-04** [C] Texto de fondo: «Ruta o dirección (sftp://usuario@servidor, smb://, ftp://)».
- **PATH-05** [C] Al aceptar, tras recortar espacios y en este orden: vacío → nada; `file://` → ruta local; `admin:` → carpeta admin; `recent:///`, `starred:///`, `tag:///n` → lugar virtual; cualquier otro con `://` → conectar; `~` inicial → carpeta personal; resto → ruta normalizada. Un archivo abre su carpeta y lo selecciona. El foco pasa al panel.
- **PATH-06** [C] Completado de carpetas (ocultas incluidas, sin distinguir mayúsculas). Solo existe mientras el campo tiene el foco (*por qué:* mantiene un hilo y vigilancia de carpetas). El campo no se cierra mientras su lista está desplegada.
- **PATH-07** [C] Si el campo tiene el foco, navegar no borra lo escrito.
- **PATH-08** [C] Primera miga e icono: lugar virtual → solo su nombre; admin → «Administrador» con candado (lleva a `admin:///`); Papelera → «Papelera»; servidor → su descripción (`usuario@host (SSH)`), que lleva a la raíz del montaje; carpeta personal → «Carpeta personal»; resto → solo el icono de disco (lleva a `/`). Después, una miga por carpeta, separadas por «/» atenuada.
- **PATH-09** [C] La miga actual va en negrita y acento. Pulsar una navega a ella (la actual, recarga).
- **PATH-10** [C] Si no cabe (disponible = max(60, ancho − botones − 14)):

```
ocultas = ninguna
mientras total > disponible y quede alguna antes de la última:
    ocultar la primera visible; mostrar «…» al principio
si total > disponible: quitar «…»
si total > disponible: elidir la última por la izquierda,
    texto >= 40 px, y poner su nombre completo como ayuda
«…» navega a la carpeta oculta más profunda (la madre de la primera visible); ayuda = su ruta
```

  Se ocultan siempre por el principio, nunca la actual. Se mide con el estilo aplicado (la última en negrita es más ancha). *Prueba:* a 1600 px se ven todas; a 420 px, «…» seguida de las más profundas en orden.
- **PATH-11** [C] Las migas no imponen ancho y se reconstruyen en el siguiente ciclo, una vez por ráfaga y solo si cambia el ancho o la ruta. *Por qué:* reconstruir dentro del cambio de tamaño borraba una miga mientras se pintaba y fallaba.
- **PATH-12** [C] Clic derecho en cualquier parte de la barra, también en una miga, abre el menú de la **carpeta actual** (MNU-40); con el campo en edición, el menú de texto normal.

**Windows:** raíz = «Este equipo» y primera miga la unidad (`C:`) o `\\servidor\recurso`; admitir `\` y `/`, `%VAR%` y `shell:`.

## Desplazamiento

- **SCR-01** [C] Vale para toda zona desplazable de la aplicación. Con modificadores distintos de Mayús no interviene. Todo se mueve por píxeles, no por filas.
- **SCR-02** [C] Rueda con `behavior/smoothScroll` (por defecto sí): animación de 180 ms con salida cúbica hasta el objetivo. Si está apagado, salto normal del sistema.
- **SCR-03** [C] Píxeles = delta/120 × líneas por paso del sistema (3 normalmente) × línea × `behavior/wheelSpeed`/100. `línea` = paso de la barra acotado a [1, 2] alturas de texto. *Por qué:* en iconos y compacta el paso es una fila o columna entera y saltaba 400 px.
- **SCR-04** [C] Otro paso durante la animación suma al **objetivo** anterior y la reinicia desde la posición actual. El objetivo se acota a la barra; si el cambio es menor de 0,5 px, nada.
- **SCR-05** [C] Al arrancar no puede emitirse un instante el valor final (*por qué:* la barra parpadeaba en el destino).
- **SCR-06** [C] Panel táctil (evento con píxeles): sigue al dedo × `behavior/touchSpeed`/100 (por defecto 250), sin animación, y corta la que hubiera. El resto fraccionario se acumula por barra para que los gestos lentos no se pierdan.
- **SCR-07** [C] Velocidades acotadas de 25 a 500.
- **SCR-08** [C] Elección de barra: movimiento vertical → la vertical si hay recorrido, si no la horizontal (vista compacta); movimiento horizontal → la horizontal. Mayús intercambia los ejes.
- **SCR-09** [C] Las animaciones se crean al primer uso de cada barra y solo gastan mientras corren.
- **SCR-10** [C] **Deslizar para atrás/adelante**: en una vista del panel que no tenga nada que desplazar en horizontal. Se acumula X e Y del gesto; se dispara una vez cuando |X| ≥ 100 px y |X| ≥ 2·|Y|: X positivo → atrás, negativo → adelante. El resto del gesto, inercia incluida, se descarta. Gesto nuevo: fase de inicio, o más de 300 ms desde el último evento.

**Windows:** rueda con `WM_MOUSEWHEEL` y `SPI_GETWHEELSCROLLLINES`; panel táctil de precisión con `WM_POINTER`/DirectManipulation, que da píxeles e inercia.

## Barra de estado

- **STA-01** [C] A la izquierda, siempre y en este orden: barra lateral, vista dividida, modo de vista, terminal. Botones de 24×22 con iconos de 16 px; los alternables se ven marcados. Ayudas: «Barra lateral (F9)», «Vista dividida (F3)», «Modo de vista: <nombre>», «Terminal (F4)». El del modo muestra el icono del actual y abre MNU-71.
- **STA-02** [C] A la derecha, alineado a la derecha y sin tirador de tamaño, el mensaje del panel activo. Los de otros paneles no se muestran.
- **STA-03** [C] Composición: base + [git] + [espacio]:
  - cargando: «Cargando…»
  - sin selección: «1 elemento» / «N elementos» (visibles)
  - uno: ««X» seleccionado»; varios: «N de M seleccionados»
  - con selección, « (tamaño)» sumando solo archivos, si es mayor que 0
  - un elemento: datos de medios (STA-04) o «  ·  modificado » + fecha
  - varias fotos: STA-05
  - repositorio: «  ·  » + resumen (PAN-79)
  - «  ·  X libres», en cuanto se conoce
- **STA-04** [C] Un archivo local de imagen: «4000 × 3000» (solo leyendo la cabecera y con la orientación aplicada); vídeo: resolución · duración; audio: tasa de bits · duración. Se lee en otro hilo; mientras, no se muestra ni eso ni la fecha; si no se puede leer, la fecha. Se vuelve a leer si cambia la fecha del archivo. No en remotos, admin ni ilegibles.
- **STA-05** [C] De 2 a 2000 seleccionados, todos imágenes y en carpeta local: «  ·  fotos todas del D» o «fotos del D1 al D2» (`d MMM yyyy`). Fecha: EXIF `DateTimeOriginal`, si no `DateTime`, si no la del archivo. En segundo plano, descartando respuestas de otra selección.
- **STA-06** [C] Fecha, siempre con hora: «hoy, HH:mm», «ayer, HH:mm» o `d MMM yyyy, HH:mm` en el idioma de Luna.
- **STA-07** [C] Los mensajes de acciones sustituyen al texto hasta el siguiente cambio de selección o contenido; no caducan por tiempo. Búsqueda: «Buscando… N resultados» y «N resultados».
- **STA-08** [C] Deshacer y rehacer: «Deshecho: mover «X»» / «Rehecho: …», con « (con errores: <primero>)». Marcadores: «Añadido a marcadores: X».

## Línea de órdenes y arranque

- **CLI-01** [C] `luna [ruta|uri]…`. Cada ruta es una pestaña, en orden; las relativas, respecto a la carpeta actual. Un archivo abre su carpeta y lo selecciona. `file://` se convierte en ruta.
- **CLI-02** [C] Lo demás con `://` (`sftp://`, `smb://`, `admin:///etc`…) se abre al mostrarse la ventana, navegando el panel activo. Si solo hay direcciones de este tipo, antes se restaura la sesión.
- **CLI-03** [C] Los argumentos que empiezan por `-` se ignoran, salvo `--chooser`: servicio selector de archivos del escritorio, sin ventana propia. No hay `--help` ni `--version`.
- **CLI-04** [L] Fichero `.desktop`: `Exec=luna %U`, `Icon=luna`, `StartupWMClass=luna`, `StartupNotify=true`, `MimeType=inode/directory;`, categorías `System;Utility;Core;FileManager;FileTools;`, acción «Ventana nueva» (`Exec=luna`). Identificador de aplicación en Wayland: `luna`.
- **CLI-05** [C] Orden de arranque: ajustes → idioma → tema → iconos → ventana. El idioma debe estar antes de construir ningún texto.
- **CLI-06** [L] El entorno con que se lanzan otras aplicaciones es el original, sin variables que Luna cambie para sí (`QT_QPA_PLATFORMTHEME`). `LUNA_GTK3` no vacía conserva el tema GTK de Qt (propio de la versión Qt). `LUNA_DEBUG` escribe en el error estándar los datos de cada menú contextual.
- **CLI-07** [O] Tema en vivo: se vigilan `~/.local/state/omarchy/current`, su `theme.name`, `~/.config/fontconfig/fonts.conf` y `~/.config/omarchy/shell.toml`; 600 ms tras el último cambio se compara el contenido de `theme.name` y las fechas de `theme/colors.toml`, `fonts.conf` y `shell.toml`; solo si difieren se recarga todo. *Por qué:* esa carpeta también cambia al rotar el fondo, y el tema se copia archivo a archivo.
- **CLI-08** [C] Al salir se detienen listados y miniaturas, se vacía la cola de tareas y se espera hasta 3000 ms.
- **CLI-09** [C] Caché en memoria de imágenes escaladas: 64 MB (*por qué:* con 10 MB, desplazarse por fotos las reescalaba).

**Windows:** CLI-04: registro `HKCU\Software\Classes\Directory\shell` y `AppUserModelID`, con Ventana nueva en la Jump List. CLI-06: no aplica. CLI-07: `WM_SETTINGCHANGE` (`ImmersiveColorSet`) y color de acento de `UISettings`. `--chooser` no aplica (no hay portal).

### Dudas y posibles fallos

Ventanas y sesión:
- **Conflictos repetidos con varias ventanas**: cada ventana escucha todos los trabajos, así que muestra su fila, su diálogo de conflicto (uno tras otro; vale la última respuesta) y su aviso de errores. `src/mainwindow.cpp:413`, `927-946`. En la versión nueva: solo la ventana que inició el trabajo.
- Las ventanas de Ctrl+N no se destruyen al cerrarse (solo la primera lo hace): siguen en memoria y respondiendo a trabajos. `mainwindow.cpp:255`, `978`; `main.cpp:187`.
- En el diálogo de conflicto hay dos botones de rechazo, así que Esc probablemente no hace nada. `mainwindow.cpp:936-939`.
- F6, cambiar de pestaña o cerrar la división no actualizan el mensaje de estado, ni el texto de la pestaña cuando cambia el panel activo: queda el anterior hasta la siguiente navegación o selección. `mainwindow.cpp:74`, `517-522`, `539`.
- Varias URI remotas en la línea de órdenes navegan todas el mismo panel: queda la última en conectar. `main.cpp:189`.
- `luna recent:///` o `starred:///` se tratan como servidor, aunque la barra de ruta sí los admite. `main.cpp:175`.

Panel:
- «Vaciar papelera» del menú contextual no pide confirmación; el botón de la barra sí. `pane.cpp:2243` frente a `317`.
- Comprimir usa solo los nombres y la carpeta del panel: falla con elementos de subcarpetas (árbol, columnas, resultados de búsqueda). `pane.cpp:1743-1756`.
- Si el programa externo no arranca (`7z`, `bsdtar` sin instalar) no llega aviso: se queda «Comprimiendo…». Ocurre igual con la cola de imágenes. `pane.cpp:1755`, `1781`, `1309`.
- Comprimir una carpeta con punto («v1.2») propone «v1». `pane.cpp:1735`.
- Eliminar dentro de la Papelera borra el `.trashinfo` sin esperar a que el borrado termine bien. `pane.cpp:1656`.
- «Papelera» es solo la raíz de la papelera personal: en sus subcarpetas salen los menús normales. `pane.cpp:659`.
- En admin se oculta «Subcarpetas», pero Intro y «Contenido» lanzan igualmente una búsqueda local que no puede encontrar nada. `pane.cpp:487-501`.
- Con «Subcarpetas» activo, borrar el texto deja los resultados anteriores. `pane.cpp:472-480`.
- En Lista y Árbol los resultados de búsqueda no muestran su ubicación (la columna Tipo está oculta). `pane.cpp:391-392`.
- Ctrl+rueda horizontal (sin componente vertical) reduce el zoom, y con panel táctil cambia un nivel por evento. `pane.cpp:2427`.
- Soltar en la barra lateral ignora Mayús y Ctrl+Mayús, al contrario que el panel. `mainwindow.cpp:410`.
- Los tipos comprimidos se detectan buscando trozos de texto: un `.epub`, o una carpeta llamada «x.zip», ofrecen «Extraer aquí». `pane.cpp:2159`.
- Alt+Intro sin selección en un lugar virtual abre Propiedades de una ruta que no existe. `mainwindow.cpp:1011-1015`.
- El submenú Git ejecuta varias órdenes git de forma síncrona (hasta 3 s cada una) antes de abrirse: contradice «la interfaz nunca se bloquea». `gitmenu.cpp:42-54`.

Barra de ruta:
- `~usuario` se interpreta como carpeta personal + «usuario». `pathbar.cpp:135`.
- Una ruta relativa escrita queda relativa a la carpeta de trabajo del proceso, no a la carpeta abierta. `pathbar.cpp:137`.

Diferencias con `docs/ESPECIFICACION.md` (aquí manda el código): por debajo de 560 px solo se oculta Adelante, no Dividir (WIN-06 de allí); el clic derecho en una miga abre el menú de la carpeta actual, no el de la miga (NAV-05); renombrar en lote ya no usa solo el patrón `#` (OPS-06); «Reproducir en Sonata» solo sale en carpetas, no en audio (OPN-06).

# F. Vista previa, propiedades e integraciones

## Vista previa (PRV)

### Ventana y teclado

- **PRV-01 [C]** Se abre con Espacio sobre la vista y con la entrada «Vista previa» (tecla mostrada: Space) del menú de administrador. Solo puede haber **una** abierta en todo el proceso: si ya hay una, la orden no hace nada. No es modal.
- **PRV-02 [C]** Elemento inicial: el actual si está seleccionado; si no, el primero de la selección; sin selección no se abre nada.
- **PRV-03 [C]** Título de la ventana: «Vista previa». Tamaño inicial: 70 % del ancho y 80 % del alto de la ventana dueña, con mínimo 520 × 400 (sin dueña se parte de 1000 × 700). Márgenes 14/12/14/10, separación 4.
- **PRV-04 [C]** De arriba abajo: nombre (negrita, 15 px, seleccionable con el ratón, ruta completa en el tooltip), línea atenuada, contenido (ocupa todo lo que sobra), reproductor (oculto salvo audio), datos (centrados, atenuados, con salto de línea), ayuda (11 px, atenuada, centrada).
- **PRV-05 [C]** El nombre y la línea atenuada no imponen ancho mínimo. *Por qué:* los nombres largos ensanchaban la ventana.
- **PRV-06 [C]** Línea atenuada, unida con «  ·  » (dos espacios a cada lado): descripción del tipo MIME; tamaño (solo ficheros); «modificado » + fecha en el formato de la aplicación (si hay fecha válida). Si el nombre está vacío (raíz) el título es la ruta.
- **PRV-07 [C]** Ayuda normal: «←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar». Con fragmento sonando se antepone «P pausa  ·  ».
- **PRV-08 [C]** Teclas:
  - Espacio, Esc: cerrar.
  - ← o ↑: anterior; → o ↓: siguiente. La selección de la vista de debajo **se mueve con ellas** (queda solo el nuevo elemento, y la vista se desplaza hasta él). En vistas de árbol/lista se sigue el orden visible (incluidos los hijos expandidos); en las demás, la fila ±1. En los extremos no pasa nada y se queda el elemento actual. No hay vuelta al principio.
  - RePág/AvPág: con documento de más de 1 página, página ±1 sin pasar de los extremos; si no, desplaza una página el texto plano o el árbol de un comprimido.
  - P: reproducir/pausar, solo si el reproductor está visible.
  - Intro (los dos): detiene el sonido, abre el fichero mostrado con su aplicación predeterminada y cierra.
- **PRV-09 [C]** Texto, Markdown, árbol y botón de reproducir **no toman el foco**: las teclas siempre recorren la carpeta; la rueda y el ratón actúan sobre el contenido.
- **PRV-10 [C]** Al redimensionar se reajusta la imagen ya decodificada (no se vuelve a leer ni a dibujar el PDF). Nunca se amplía por encima de su tamaño decodificado.
- **PRV-11 [C]** En carpetas de administrador la vista previa es de una copia de solo lectura, solo de ficheros y sin ←/→ (ver ADM-30).

### Carga

- **PRV-12 [C]** Todo lo que decodifica corre fuera del hilo de la interfaz. Cada carga incrementa un número de petición; un resultado solo se aplica si la ventana sigue viva y su número es el vigente. Pasar de página y cargar otro fichero también lo incrementan.
- **PRV-13 [C]** Al cambiar de fichero se limpia al momento: imagen, datos, texto, página = 0, páginas = 0; se corta el sonido y se oculta el reproductor; se vuelve a la ayuda normal.
- **PRV-14 [C]** Caja objetivo para decodificar: (máx(64, ancho−28), máx(64, alto−120)) × escala de pantalla.
- **PRV-15 [C]** Orden de decisión (el primero que cumple gana):
  1. Carpeta.
  2. `image/*` que el lector de imágenes pueda leer.
  3. `application/pdf`.
  4. `video/*` o `audio/*`.
  5. Documento de oficina (PRV-24). Va antes que los comprimidos porque docx/odt son zip.
  6. Comprimido (PRV-31).
  7. Markdown (`text/markdown` o derivado) de ≤ 512 KiB.
  8. Texto (PRV-40).
  9. Icono del tipo a 160 × 160.
- **PRV-16 [C]** El tipo se obtiene por nombre y contenido, y «derivado» significa herencia en la base MIME (p. ej. EPUB, CBZ, JAR heredan de zip y salen como comprimidos).

### Por tipo

- **PRV-17 [C]** **Carpeta:** icono 160 × 160 y, en segundo plano, recuento directo incluidos ocultos: «1 elemento» / «N elementos».
- **PRV-18 [C]** **Imagen:** aplica la orientación EXIF; si excede la caja se decodifica ya reducida conservando proporción. Dato: «ANCHO × ALTO» del fichero original (antes de rotar).
- **PRV-19 [C]** **PDF:** se dibuja la página actual con suavizado de gráficos y texto, a ppp = 72 × mín(anchoCaja/anchoPágina, altoCaja/altoPágina) (sí amplía páginas pequeñas). Dato, solo si hay más de una: «Página N de M  ·  RePág/AvPág para pasar».
- **PRV-20 [C]** PDF ilegible, bloqueado con contraseña, sin páginas o sin imagen: icono del tipo y «No se puede mostrar (¿protegido?)».
- **PRV-21 [C]** **Vídeo/audio:** icono al instante; después fotograma o carátula y, por separado, los datos. Si no hay imagen se queda el icono.
- **PRV-22 [L]** Fotograma: `ffmpegthumbnailer -i <ruta> -o <tmp>/luna-preview-XXXXXX.png -s <mín(lado mayor de la caja, 1600)> -c png -t 15%`, tope 15 s; si expira o sale con código ≠ 0 se mata y no hay imagen. El temporal se borra siempre.
- **PRV-23 [C]** Datos en una línea «etiqueta: **valor**» unidos con «  ·  » y escapados. Solo estas etiquetas, en el orden en que salen de PRO-30 y la primera aparición de cada una: Título, Artista, Álbum, Duración, Resolución, Códec, Fotogramas por segundo, Canales, Frecuencia de muestreo, Tasa de bits (en un vídeo, el códec es el del vídeo).

### Documentos de oficina

- **PRV-24 [C]** Son: MIME que empieza por `application/vnd.openxmlformats-officedocument.`, `application/vnd.oasis.opendocument.`, `application/vnd.ms-word`, `application/vnd.ms-excel` o `application/vnd.ms-powerpoint`; y exactos `application/msword`, `application/rtf`, `text/rtf`.
- **PRV-25 [C]** Pasos: icono → si hay PDF en caché se usa y listo → si no, se enseña la miniatura incrustada (primera que exista y se decodifique de `docProps/thumbnail.jpeg`, `docProps/thumbnail.jpg`, `docProps/thumbnail.png`, `Thumbnails/thumbnail.png`; tope de lectura 8 MiB) → se convierte a PDF y pasa a comportarse como PDF con páginas. La miniatura no sustituye a un PDF que haya llegado antes.
- **PRV-26 [C]** Textos: «Preparando las páginas con LibreOffice…»; sin `soffice`: «Instala LibreOffice para ver las páginas»; fallo: los primeros 200 caracteres de su stderr, o «LibreOffice no pudo abrirlo»; más de 120 s: se mata, «LibreOffice tardó demasiado.».
- **PRV-27 [C]** Orden: `soffice -env:UserInstallation=file://<caché>/luna/office/profile --headless --norestore --nolockcheck --convert-to pdf --outdir <caché>/luna/office/convert-XXXXXX <ruta absoluta>`. *Por qué* perfil propio: no chocar con un LibreOffice abierto.
- **PRV-28 [C]** Conversiones **de una en una** (LibreOffice bloquea su perfil). Al llegar el turno, si el usuario ya está en otro fichero, se omite; una conversión ya empezada termina y queda en caché.
- **PRV-29 [C]** Caché: `<caché de usuario>/luna/office/<sha1 hex de "rutaAbsoluta|tamaño|mtime en ms">.pdf`. El PDF se renombra desde el temporal. Tras guardar, si el total supera 300 MiB se borran los más antiguos por mtime.
- **PRV-30 [C]** Las miniaturas de la vista nunca lanzan LibreOffice: usan la imagen incrustada o un PDF ya en caché.

### Comprimidos

- **PRV-31 [C]** Tipos (o derivados): `application/zip`, `x-tar`, `x-compressed-tar`, `x-xz-compressed-tar`, `x-zstd-compressed-tar`, `x-bzip2-compressed-tar`, `x-bzip-compressed-tar`, `x-7z-compressed`, `vnd.rar`, `x-rar`, `x-cd-image`, `java-archive`, `vnd.debian.binary-package`, `x-rpm`.
- **PRV-32 [C]** «Leyendo el contenido…» con el icono; se lista sin extraer hasta **50 000** entradas. Rutas normalizadas: sin `./` ni `/` iniciales repetidos, sin `/` final; se omiten «» y «.».
- **PRV-33 [C]** Árbol con columnas Nombre (elástica), Tamaño (a la derecha), Modificado; ordenable pulsando la cabecera; inicial por Nombre ascendente. Orden: carpetas antes que ficheros; por nombre sin distinguir mayúsculas; por tamaño en bytes (empate: nombre); por fecha numérica. (Al ordenar en descendente se invierte también «carpetas primero».)
- **PRV-34 [C]** Se crean las carpetas intermedias aunque el comprimido no las liste. El tamaño de una carpeta es la suma recursiva de sus ficheros. Icono de cada fichero según su extensión. Entrada cifrada: nombre + «  🔒». Si solo hay un elemento raíz, se muestra expandido.
- **PRV-35 [C]** Datos: «1 archivo»/«N archivos»  ·  «1 carpeta»/«N carpetas»  ·  «X sin comprimir»  [·  «solo los primeros N» si se truncó]  [·  «🔒 con contraseña»], y en otra línea «Doble clic abre un archivo sin extraer el resto».
- **PRV-36 [C]** Sin entradas: si está cifrado, «Comprimido cifrado: hace falta la contraseña para ver su contenido»; si no, «No se puede leer el contenido.» + salto + mensaje de la biblioteca. Un comprimido vacío da este mismo mensaje.
- **PRV-37 [C]** Doble clic en un fichero: «Extrayendo «X»…», se extrae solo ese a una carpeta privada (ver PRV-38) y se abre con su aplicación predeterminada; queda «Abierto «X» (copia temporal)». La vista previa no se cierra. Fallo: «No se pudo extraer: <motivo>» (motivos propios: «no hay sitio para la copia temporal», «Está cifrado: hace falta la contraseña.», «No está en el comprimido.»); la copia a medias se borra. Si el usuario ha cambiado de fichero entretanto, la copia se hace pero no se abre. Doble clic en carpeta: solo expande.
- **PRV-38 [C]** Carpeta privada: `<caché>/luna/members/XXXXXX` (6 caracteres aleatorios, 0700); `<caché>/luna` y `members` se ponen también a 0700. Antes de crear, se borran las de más de 1 día (sin seguir enlaces). Nombre del fichero: último tramo de la ruta interna; si es «», «.» o «..», «archivo». *Por qué:* impedir escapar de la carpeta.

### Texto

- **PRV-39 [C]** **Markdown** formateado; los enlaces se abren en el navegador.
- **PRV-40 [C]** **Texto:** derivados de `text/plain`, `application/json`, `xml`, `javascript`, `x-shellscript`, `toml`, `x-yaml`, `x-desktop`, `sql` (todos `application/`). Fuente monoespaciada del tema, sin ajuste de línea, solo lectura, UTF-8.
- **PRV-41 [C]** Se leen como mucho 524 288 bytes; si el fichero es mayor se añade «\n\n… (solo los primeros 512 KB)». Si lo leído contiene un byte 0 no es texto y sale el icono. Markdown de más de 512 KiB se muestra como texto plano.

### Fragmento de canciones

- **PRV-42 [C]** Con el ajuste `behavior/previewAudio` (por defecto sí) y `audio/*`, suena solo al abrir y al pasar de canción. Con el ajuste apagado no hay reproductor ni P.
- **PRV-43 [C]** Fragmento de 30 s: si la duración > 32 s, inicio = duración/2 − 15; si no, inicio = 0. Longitud = mín(30, duración − inicio); si no se conoce la duración, 30.
- **PRV-44 [C]** Entrada lineal de 0,25 s y salida lineal de mín(2 s, longitud/4).
- **PRV-45 [C]** Decodificación a estéreo float 32 a la frecuencia del fichero. Se decodifica solo el mejor flujo de audio; tras buscar se descartan muestras hasta el instante exacto.
- **PRV-46 [C]** Hilo decodificador → cola circular sin bloqueos de 262 144 muestras (~2,7 s a 48 kHz estéreo) → retrollamada de audio en tiempo real. El hilo duerme entre rellenos (siesta = 500 ms × capacidad/(2 × frecuencia), entre 20 y 1500 ms): despierta alrededor de una vez por segundo. Al acabar no queda hilo ni flujo.
- **PRV-47 [C]** Cerrar o cambiar de fichero **nunca espera**: se atenúa el último bloque (~20 ms, espera máxima 12 × 8 ms) y se desmonta en otro hilo. *Por qué:* una canción en SFTP lento puede seguir abriéndose, y cortar en seco hace un chasquido.
- **PRV-48 [L]** Salida PipeWire: nodo `luna-preview`, aplicación «Luna», id e icono `luna`, rol Music, categoría Playback, latencia `1024/<frecuencia>`, conexión automática.
- **PRV-49 [C]** Reproductor: botón 32 × 32 (icono 26), barra de 4 px (0–1000, sin texto) y tiempo «pos · fragmento ini–fin» con `m:ss` respecto a la canción («1:47 · fragmento 1:32–2:02»). Se refresca cada 250 ms solo mientras suena. Aparece al empezar a sonar, no antes.
- **PRV-50 [C]** Tooltips: del botón «Pausa (P)», «Seguir (P)», «Escuchar otra vez (P)» (al terminar; repite el fragmento desde el principio); de la barra «Fragmento de m:ss a m:ss». Si falla, el reproductor se oculta sin mensaje.
- **PRV-51 [C]** El audio es opcional en compilación: sin él, la vista previa funciona igual sin reproductor y el ajuste no aparece.

**Windows:** WASAPI compartido en lugar de PipeWire; FFmpeg también para el fotograma (en vez de `ffmpegthumbnailer`); `soffice.exe` localizado por el registro o «Archivos de programa»; caché en `%LOCALAPPDATA%\luna`; las carpetas privadas con ACL solo para el usuario. Tipos por extensión y firma (tabla MIME propia: no hay shared-mime-info).

## Propiedades (PRO)

### Ventana

- **PRO-01 [C]** Alt+Intro (selección, o la carpeta actual si no hay) y «Propiedades» en los menús. No se abre si hay rutas de administrador (Alt+Intro no hace nada en esa carpeta). No modal; puede haber varias. 500 × 600.
- **PRO-02 [C]** Título: «Propiedades de «X»» o «Propiedades de N elementos». Botón «Cerrar» abajo a la derecha. Los cambios se aplican al momento: no hay Aceptar/Cancelar ni deshacer.
- **PRO-03 [C]** Pestañas en orden: General; Permisos; Metadatos (solo un fichero `image/*`, `video/*` o `audio/*`); Abrir con (solo un fichero que no sea carpeta).
- **PRO-04 [C]** Todos los valores se pueden seleccionar con el ratón y ajustan línea.

### General

- **PRO-05 [C]** Cabecera: miniatura hasta 96 × 96 (si el tipo la admite y ya está disponible) o icono de 64 × 64. Con un elemento, campo con el nombre (letra ×1,15) y debajo «descripción  ·  mime». Con varios, «**N elementos**».
- **PRO-06 [C]** Renombrar desde el campo al pulsar Intro o perder el foco: se recortan espacios; si queda vacío, igual o contiene `/`, no se hace nada; si el destino existe o falla el renombrado, vuelve el nombre anterior sin mensaje; si va bien, cambia el título. Nunca sobrescribe.
- **PRO-07 [C]** Filas, en orden (etiquetas alineadas a la derecha):
  1. «Tamaño:» siempre. «calculando…» y luego PRO-08.
  2. Solo con un elemento: «Ubicación:» (enlace que abre la carpeta contenedora); «Enlace a:» si es enlace simbólico; «Ubicación original:» si está en la papelera; «Creado:»; «Modificado:»; «Último acceso:»; «Dimensiones:» «W × H píxeles» si es imagen legible.
  3. «Espacio libre:» «X de Y en <volumen>», del volumen que contiene al primer elemento.
- **PRO-08 [C]** Tamaño recursivo en segundo plano, se abandona al cerrar: «3,4 MB  (3.412.345 bytes)» (agrupación de miles del idioma). Si hay carpetas, segunda línea «F archivos, D carpetas»; con un solo elemento D no cuenta la propia carpeta. Incluye ocultos. Los enlaces simbólicos cuentan como fichero de 0 bytes y no se siguen.
- **PRO-09 [C]** Fechas: `dddd, d 'de' MMMM 'de' yyyy, HH:mm:ss` en el idioma de la interfaz; si no se sabe, «desconocida».

### Permisos

- **PRO-10 [L]** «Propietario:» texto; «Grupo:» desplegable con los grupos del usuario (máx. 128) más el actual del fichero al principio si no está. Cambiarlo hace `chown(-1, grupo)` de inmediato en todos los seleccionados (no recursivo).
- **PRO-11 [L]** Rejilla Propietario/Grupo/Otros × Lectura/Escritura/Ejecución (la última columna se llama «Acceso» para **una** carpeta). Bit de la fila r, columna c: `0400 >> (3r + c)`. Cada casilla aplica solo su bit.
- **PRO-12 [L]** Salvo con una única carpeta: casilla «Permitir ejecutar el archivo como un programa», marcada si está 0100. Al marcar: x donde el **primer** elemento tiene r, más siempre 0100 (`((modo & 0444) >> 2) | 0100`). Al desmarcar: quita 0111.
- **PRO-13 [L]** Sección «Especiales»: «Establecer UID (setuid)», «Establecer GID (setgid)», «Bit pegajoso (sticky): solo el dueño puede borrar».
- **PRO-14 [L]** «Valor octal:» 3 o 4 cifras `[0-7]`, monoespaciado, 80 px; siempre muestra 4 cifras. Se aplica al pulsar Intro o perder el foco: pone esos bits y quita el resto de 07777.
- **PRO-15 [L]** Una sola carpeta: casilla «Aplicar también a todo lo que contiene / (a los archivos no se les añade ejecución)». Afecta a los cambios que se hagan **después** de marcarla, no al marcarla.
- **PRO-16 [L]** Aplicar: `nuevo = ((actual & 07777) | poner) & ~quitar`. En la recursión, para lo que no es carpeta `poner &= ~0111` (no se añade x, pero el x que tuvieran se conserva salvo que se quite). Los enlaces simbólicos se saltan siempre. Incluye ocultos.
- **PRO-17 [L]** Tras aplicar se releen los permisos del primer elemento y se refresca todo: si falló, las casillas vuelven solas; no hay mensaje.
- **PRO-18 [L]** Con varios elementos se muestran los del primero. Si el usuario no es su dueño ni root, todo desactivado y «Solo el propietario puede cambiar los permisos.».

**Windows:** Lectura/escritura/ejecución, octal, setuid y sticky no aplican. Equivalente: atributos Solo lectura, Oculto, Sistema y propietario/ACL (con botón a la hoja de seguridad del sistema, `SHObjectProperties`). «Espacio libre» con `GetDiskFreeSpaceEx`.

### Metadatos

- **PRO-19 [C]** «Leyendo metadatos…» y lectura en segundo plano; si no hay nada, «Este archivo no tiene metadatos legibles.». Se muestran secciones con título y filas «etiqueta: valor». **Nunca se muestra una fila con valor vacío ni una sección sin filas.**
- **PRO-20 [C]** Imagen → sección «Imagen» (Formato en mayúsculas; Dimensiones «W × H píxeles»; Fotogramas si es animada y tiene más de 1) y luego las EXIF. Audio/vídeo → PRO-30.
- **PRO-21 [C]** EXIF «Cámara»: Cámara (marca + modelo; si el modelo ya empieza por la marca, sin distinguir mayúsculas, solo el modelo; sin modelo, la marca), Objetivo (`Photo.LensModel`), Software (`Image.Software`).
- **PRO-22 [C]** EXIF «Toma»: Fecha de la foto (`DateTimeOriginal`, formato `yyyy:MM:dd HH:mm:ss` → `d 'de' MMMM 'de' yyyy, HH:mm:ss`; si no se entiende, tal cual), Exposición (`ExposureTime`), Apertura (`FNumber`), ISO (`ISOSpeedRatings`), Distancia focal (`FocalLength`), Focal equivalente 35 mm (`FocalLengthIn35mmFilm`), Flash, Balance de blancos, Orientación. Los valores son los «impresos» de exiv2; se omiten «» y «(0)».
- **PRO-23 [C]** Orientación (EXIF 1–8): normal; volteada en horizontal; girada 180°; volteada en vertical; traspuesta; girada 90° (vertical); transversa; girada 270° (vertical).
- **PRO-24 [C]** EXIF «Ubicación», si hay latitud y longitud: Coordenadas «lat, lon» con 6 decimales, enlace a `https://www.openstreetmap.org/?mlat=LAT&mlon=LON#map=16/LAT/LON`; Altitud. Grados = g + m/60 + s/3600, negativo con referencia S u W.
- **PRO-25 [C]** Un fallo de la biblioteca EXIF se ignora (no hay sección).

### Audio y vídeo

- **PRO-30 [C]** Lectura acotada: sondeo máx. 2 MiB y análisis máx. 2 s. *Por qué:* ficheros en SFTP lento. Si no se puede abrir o analizar: ninguna sección (un texto llamado `.mp4` no da nada).
- **PRO-31 [C]** Las carátulas incrustadas (flujo marcado como imagen adjunta) **no son vídeo**.
- **PRO-32 [C]** Etiquetas sin distinguir mayúsculas, del contenedor y, si falta, del primer flujo de audio. *Por qué:* Ogg (Vorbis, Opus, FLAC) las guarda en el flujo.
- **PRO-33 [C]** Sección «General», en orden: Título, Artista, Álbum, Artista del álbum (`album_artist`), Pista, Género, Año (`date`, si no `year`; **solo sin vídeo**), Compositor, Contenedor, Duración, Tasa de bits total, Fecha de codificación (solo con vídeo, `creation_time`, hora local, si el año > 1970), Aplicación (`encoder`, si no `encoded_by`), Comentario.
- **PRO-34 [C]** Pista: `3/12` → «3 de 12»; si no lleva barra, total de `tracktotal` o `totaltracks`; total vacío o «0» → solo el número.
- **PRO-35 [C]** Contenedor: familia mov → «QuickTime» si la extensión es `mov`, «3GP» si `3gp`, si no «MPEG-4»; matroska → «WebM» si `webm`, si no «Matroska»; mp3 MP3, flac FLAC, ogg Ogg, wav WAV, asf «ASF (Windows Media)», avi AVI, mpegts MPEG-TS, mpeg MPEG-PS, aac «ADTS (AAC)», flv «Flash Video», aiff AIFF, ape «Monkey's Audio», wv WavPack, amr AMR, dsf «DSD (DSF)»; otro: nombre largo de FFmpeg.
- **PRO-36 [C]** Duración: redondeada al segundo, `m:ss` o `h:mm:ss`. Tasa: ≥ 1e6 bit/s → «N.N Mb/s»; menos → «N kb/s» (entero).
- **PRO-37 [C]** Sección «Vídeo» (o «Vídeo 1», «Vídeo 2»… si hay varios): Códec; Resolución «W × H»; Relación de aspecto; Fotogramas por segundo (5 cifras significativas: «25», «23.976»); Tasa de bits (del flujo o etiqueta `BPS` de Matroska); Profundidad de color «N bits»; HDR; Duración.
- **PRO-38 [C]** Aspecto: ancho × alto corregido por la proporción de píxel y simplificado; «16:9» si el denominador ≤ 16, si no «2.39:1» (2 decimales). *Por qué:* 1920 × 804 daba «160:67».
- **PRO-39 [C]** HDR: PQ → «HDR10 (PQ)»; HLG → «HLG»; con Dolby Vision → «Dolby Vision» o «Dolby Vision, <lo anterior>».
- **PRO-40 [C]** Sección «Audio» (numerada si hay varios): Códec; Canales («1 (mono)», «2 (estéreo)», número); Frecuencia de muestreo en kHz con 4 cifras significativas («44.1 kHz», «96 kHz»); Tasa de bits (si el flujo no la da y es el único audio sin vídeo, la del fichero); Profundidad «N bits» (solo si se conoce o el códec es sin pérdida); Idioma.
- **PRO-41 [C]** Sección «Subtítulos», fila «Pistas»: idiomas separados por «, »; sin idioma, el nombre del códec.
- **PRO-42 [C]** Nombre de códec: H.264 (AVC), H.265 (HEVC), H.266 (VVC), AV1, VP8, VP9, MPEG-4 Visual, MPEG-2, MPEG-1, ProRes, Theora, Motion JPEG, AAC, MP3, MP2, FLAC, Opus, Vorbis, ALAC, AC-3, E-AC-3, Dolby TrueHD, DTS, WMA (v1 y v2), WMA Pro, WMA Lossless, WavPack, Monkey's Audio, AMR, SubRip, ASS, PGS, MP4 Timed Text, VobSub, WebVTT; `pcm_*` → PCM; otro → nombre corto en mayúsculas. Se añade « · <perfil>» si se conoce (no en PCM).
- **PRO-43 [C]** Idioma: código ISO → nombre en su propio idioma («français», «English»); español siempre «español»; vacío o `und` → nada; desconocido → el código. *Por qué:* la biblioteca daba «American English» y «español de España».

### Resumen en la barra de estado

- **PRO-44 [C]** Un fichero local seleccionado de > 0 bytes: imagen «W × H» (intercambiados si el EXIF la gira 90°), vídeo «W × H · duración», audio «tasa · duración»; si falta un dato, solo el otro. Sustituye a la fecha de modificación. Mientras se lee no se muestra ni uno ni otra (evita un parpadeo); si no se puede leer, sale la fecha. Clave de caché: ruta + mtime. No en remotos ni administrador.
- **PRO-45 [C]** Entre 2 y 2000 elementos, todos imágenes: «fotos » + «todas del 3 mar 2024» o «del 3 mar 2024 al 9 ene 2025» (`d MMM yyyy`). Fecha de cada una: EXIF `Photo.DateTimeOriginal`, si no `Image.DateTime`, si no mtime. No en remotos ni administrador.

### Abrir con

- **PRO-46 [C]** «Aplicación predeterminada para «<descripción>» (<mime>):», lista de aplicaciones del tipo con icono de 26 px; la predeterminada lleva «  ✓ predeterminada» y sale seleccionada.
- **PRO-47 [C]** «Establecer como predeterminada» (botón principal) actúa sobre la seleccionada y actualiza las marcas; sin selección no hace nada. «Otra aplicación…» abre el selector de aplicaciones; la elegida **pasa directamente a predeterminada** y se añade a la lista si no estaba.

**Windows:** la predeterminada no la puede fijar un programa (UserChoice protegido): listar con `SHAssocEnumHandlers` y, para cambiarla, abrir el diálogo «Abrir con» (`SHOpenWithDialog`) o `ms-settings:defaultapps`.

## Git (GIT)

### Detección, marcas y resumen

- **GIT-01 [C]** Repositorio = primera carpeta ascendente que contenga `.git` (carpeta o fichero). No se busca en vistas virtuales, rutas que no sean `/…` ni bajo `/run/user/` (remotos). Sin `git` en el PATH (comprobado una vez) no hay nada de git en la interfaz.
- **GIT-02 [C]** Estado: `nice -n 10 git -C <carpeta> status --porcelain=v1 -z -b --untracked-files=normal -- .`, con `LC_ALL=C` y `GIT_OPTIONAL_LOCKS=0`. Uno a la vez; un cambio durante su ejecución pide otro al acabar; si se ha cambiado de carpeta se descarta y se repite.
- **GIT-03 [C]** Se relanza al entrar en la carpeta y, agrupado 700 ms, al cambiar `.git/index` o `.git/HEAD` (solo si `.git` es carpeta) o al aparecer/desaparecer elementos (no durante una búsqueda).
- **GIT-04 [C]** Marca por elemento de la carpeta (los cambios de dentro de una subcarpeta marcan la subcarpeta): `c` conflicto (contiene `U`, o `AA`, `DD`), `n` nuevo (`??` o índice `A`), `m` modificado (resto). Prioridad c > m > n. En `R`/`C` el campo siguiente de `-z` es el nombre viejo y se salta.
- **GIT-05 [C]** Resumen en la barra de estado: «rama ↑A ↓B  ·  sin cambios | 1 cambio | N cambios». `No commits yet on X` → X; `HEAD (no branch)` → «sin rama». ↑/↓ solo si hay adelanto/retraso. N cuenta las líneas de `status` de la carpeta actual hacia abajo, no de todo el repositorio. Si git falla: sin marcas ni resumen.

### Ejecución de órdenes

- **GIT-06 [C]** Todas las órdenes del menú: `git -C <raíz> …`, con `LC_ALL=C`, `GIT_TERMINAL_PROMPT=0` (fallar en vez de esperar a un terminal que no existe) y `GIT_EDITOR=true`. Rutas relativas a la raíz y siempre tras `--`.
- **GIT-07 [C]** Consultas para construir el menú: síncronas, tope 3 s; al expirar se mata y la salida se toma como vacía. Acciones: en segundo plano, sin tope.
- **GIT-08 [C]** Al lanzar: estado «git <subcomando>…». Éxito: el texto de cada acción en la barra de estado. Fallo: «git <subcomando> falló» y aviso «Git» con las **últimas** 12 líneas de stderr (o de stdout si stderr está vacío); 6 en los pasos previos de commit y conflictos.

### Submenú «Git» (menú de elementos y de carpeta)

Aparece dentro de un repositorio, no en vistas virtuales, papelera ni administrador. «X» es «nombre» entre comillas angulares con un elemento, o «N elementos». Estado de la selección con `status --porcelain=v1 -z --untracked-files=all -- <rutas>`; ignorado = `check-ignore -q -- <rutas>` sale con 0. Banderas: sinSeguir (`??`), conflicto, índice (X ≠ espacio), árbol (Y ≠ espacio); seguido = ni sinSeguir ni ignorado.

- **GIT-09 [C]** Bloque de la selección, en este orden (no sale en el menú de la carpeta):

| # | Entrada | Condición | Acción | Texto de éxito |
|---|---|---|---|---|
| 1 | Ver cambios | árbol o índice | ventana «Cambios en X» con `diff HEAD -- rutas` | – |
| 2 | Añadir al índice (git add) | sinSeguir, árbol o conflicto | `add -A -- rutas` | Añadido al índice: X |
| 3 | Quitar del índice | índice | `restore --staged -- rutas` | Quitado del índice: X |
| 4 | Descartar cambios (restaurar)… | (árbol o índice) y sin conflicto | confirmar y `restore --source=HEAD --staged --worktree -- rutas` | Restaurado: X |
| 5 | Resolver con mi versión | conflicto | `checkout --ours -- rutas`, luego `add -- rutas` | Conflicto resuelto con tu versión |
| 6 | Resolver con la versión de ellos | conflicto | `checkout --theirs -- rutas`, luego `add -- rutas` | Conflicto resuelto con su versión |
| 7 | Historial… | seguido | GIT-14 | – |
| 8 | Quién cambió cada línea (blame) | seguido y un solo fichero | ventana «Autoría de «ruta»» con `blame --date=short -- ruta` | – |
| 9 | Ignorar (añadir a .gitignore) | sinSeguir | GIT-12 | Añadido a .gitignore: X |
| 10 | Dejar de seguir (sin borrarlo) | seguido, sin cambios en árbol ni índice | `rm -r --cached --quiet -- rutas` | Ya no se sigue: X |
| – | separador | siempre tras el bloque | | |

- **GIT-10 [C]** Bloque del repositorio, en este orden:

| # | Entrada | Condición | Acción | Texto de éxito |
|---|---|---|---|---|
| 1 | Confirmar cambios (commit)… | siempre | GIT-16 | Cambios confirmados |
| 2 | Traer cambios (pull) | hay remotos (`git remote` no vacío) | `pull --ff-only` | Traídos los cambios |
| 3 | Enviar cambios (push) | hay remotos | GIT-13 | Cambios enviados |
| 4 | Actualizar remotos (fetch) | hay remotos | `fetch --all --prune` | Remotos actualizados |
| 5 | Rama: <actual> ▸ («Rama» si no hay) | siempre | GIT-11 | |
| 6 | Guardar cambios aparte (stash) | siempre | `stash push --include-untracked -m Luna` | Cambios guardados aparte |
| 7 | Recuperar lo guardado (stash pop) | `stash list -n 1` no vacío | `stash pop` | Cambios recuperados |
| – | separador | | | |
| 8 | Historial del repositorio… | siempre | GIT-14 sin ruta | – |
| 9 | Abrir lazygit | `lazygit` en el PATH | `<orden de terminal de Ajustes, o xdg-terminal-exec> lazygit` en la carpeta actual | – |

- **GIT-11 [C]** Ramas: las locales (`branch --format=%(refname:short)`), la actual marcada (`branch --show-current`); elegir una: `switch <rama>` → «Ahora en la rama «X»». Separador y «Nueva rama…»: pide «Nombre de la rama:», recorta, y `switch -c <nombre>` → «Creada la rama «X»»; vacío o cancelar no hace nada.
- **GIT-12 [C]** `.gitignore` de la **raíz**, al final: una línea `/ruta/relativa` por elemento, con `/` final en carpetas; si el fichero no acababa en salto se añade antes. Se crea si no existe; si no se puede abrir, no pasa nada.
- **GIT-13 [C]** Push: `push`. Si falla, stderr contiene «has no upstream branch» y hay rama actual: `push -u origin <rama>` → «Rama «X» enviada».
- **GIT-14 [C]** Historial: ventana 980 × 700 «Historial del repositorio» / «Historial de <rutas, separadas por coma>». Lista con Versión, Fecha, Autor, Descripción de `log --date=short --format=%h%x09%ad%x09%an%x09%s -n 500 [--follow si es un fichero] [-- rutas]`; debajo, `show --stat --patch "--format=commit %H%nAuthor: %an <%ae>%nDate:   %ad%n%n    %s%n" <versión> [-- rutas]`. Proporción 250/450. Se selecciona la primera.
- **GIT-15 [C]** Con un solo fichero, botón «Restaurar esta versión…»: pregunta «¿Volver «ruta» a como estaba en <hash> («<descripción>»)? Los cambios sin confirmar del archivo se pierden.» y hace `restore --source=<hash> --worktree -- ruta` → «ruta» restaurado a <hash>. El índice no se toca.
- **GIT-16 [C]** Commit: diálogo modal 720 × 600 «Confirmar cambios». Lista con casillas de `status --porcelain=v1 -z --untracked-files=all` de **todo** el repositorio: «ruta   (nuevo|borrado|renombrado|modificado)», en ese orden de decisión (`??`, contiene `D`, contiene `R`, resto). Marcadas: si hay algo en el índice, solo eso; si no, todo. Rótulo «Archivos que entran en la confirmación:» o «No hay nada que confirmar.». Mensaje multilínea (120 px, con el foco). Casilla «Corregir la última confirmación (amend)»: al marcarla con el mensaje vacío, lo rellena con `log -1 --format=%B`. Botón «Confirmar».
- **GIT-17 [C]** Mensaje vacío: aviso «Escribe un mensaje que explique los cambios.» y el diálogo sigue abierto. Sin ficheros marcados y sin amend: se cierra sin hacer nada. Si no: `add -A -- ficheros` y, si va bien, `commit -m <mensaje> [--amend] [-- ficheros]` (solo lo marcado, estuviera o no en el índice). Amend sin ficheros marcados: no hace `add` y confirma el índice tal cual.
- **GIT-18 [C]** Confirmación de descartar: título «Descartar cambios», «¿Volver X a la última versión confirmada? Los cambios sin confirmar se pierden.».
- **GIT-19 [C]** Ventana de texto (cambios, blame): 900 × 640, monoespaciada, no modal, «No hay cambios.» si está vacía. Colores con la paleta ANSI del tema: líneas `+++`, `---`, `diff `, `commit ` en negrita color 3 (#fbc02d); `+` color 2 (#4caf50); `-` color 1 (#e53935); `@@` color 6 (#26a69a). Entre paréntesis, el de reserva. El texto se escapa.
- **GIT-20 [C]** Fuera de un repositorio, en el menú de la carpeta: «Crear repositorio git aquí» → `init` → «Repositorio git creado» y se vuelve a detectar.

**Windows:** igual con Git para Windows; sin `nice`, crear el proceso con prioridad baja (`BELOW_NORMAL_PRIORITY_CLASS`) y sin ventana (`CREATE_NO_WINDOW`); convertir `\` a `/` en las rutas relativas; vigilar con `ReadDirectoryChangesW`; excluir rutas UNC en vez de `/run/user/`; lazygit en Windows Terminal (`wt -d <carpeta> lazygit`).

## Servidores remotos (REM)

### Modelo

- **REM-01 [L]** Los remotos se montan con GVFS y se navegan como carpetas locales bajo `/run/user/<UID>/gvfs/`. Ruta remota = la que empieza por ese prefijo con `/` final.
- **REM-02 [L]** Puente activo si `/proc/self/mounts` contiene ` <raíz gvfs> fuse.gvfsd-fuse `. *Por qué:* gvfsd solo arranca `gvfsd-fuse` al iniciar sesión; si muere, `gio mount` funciona pero la carpeta queda vacía.
- **REM-03 [L]** Si no está: primer ejecutable de `/usr/lib/gvfsd-fuse`, `/usr/libexec/gvfsd-fuse`, `/usr/lib/gvfs/gvfsd-fuse`, `/usr/libexec/gvfs/gvfsd-fuse`; se crea la carpeta y se lanza `systemd-run --user --collect --quiet --unit=luna-gvfsd-fuse <bin> -f <raíz>` (unidad propia para que sobreviva a Luna); si falla, `<bin> <raíz>` suelto. Se espera hasta 3 s comprobando cada 50 ms, y a los 600 ms se vuelve a leer la lista de montajes (al principio la raíz sale vacía). Se intenta una vez por proceso al listar montajes y siempre al conectar.
- **REM-04 [L]** Montajes = subcarpetas de la raíz gvfs, también los hechos por otras aplicaciones. Nombre `tipo:clave=valor,clave=valor` con valores porcentuales. Etiqueta: `[usuario@]host[/recurso] (PROTOCOLO)`; host = `host` o, si falta, `server`; `/recurso` (`share`) solo en `smb-share`. Protocolo: sftp → SSH, ftp → FTP, ftps y ftpis → FTPS, smb y smb-share → SMB, nfs → NFS, otro → tipo en mayúsculas. Ej.: `sftp:host=example.org,user=julio,port=2222` → «julio@example.org (SSH)».
- **REM-05 [L]** URI del montaje: `esquema://[usuario@]host[:puerto][/recurso]/` (`smb-share` → `smb`).
- **REM-06 [C]** Barra lateral, sección «Red»: montajes (tooltip = URI, botón de expulsar), luego los descubiertos (DSC) y siempre al final «Conectar a un servidor». Menú de un montaje: «Desconectar» y «Añadir a marcadores» (guarda la URI). Pulsar expulsar desconecta y lleva a la carpeta personal.

### Conectar

- **REM-07 [C]** Entradas: menú principal «Conectar a un servidor…», barra lateral, barra de ruta o argumento de línea de órdenes con `://`, marcadores con URI.
- **REM-08 [C]** Se recortan espacios; sin `://` se antepone `sftp://`. No válida o sin host: aviso «La dirección «X» no es válida.» (sin contraseña). Estado: «Conectando con <host>…».
- **REM-09 [C]** La contraseña escrita en la dirección se separa antes de nada: se guarda solo en memoria, responde a la **primera** pregunta de contraseña y se olvida (si era mala se pregunta). Nunca va en la línea de órdenes (`ps` la enseña) ni en los recientes ni en mensajes.
- **REM-10 [L]** Sin puente FUSE: «No se pudo poner en marcha gvfsd-fuse, el puente de GVFS que Luna usa para abrir carpetas remotas en <raíz>.».
- **REM-11 [L]** Ruta local de una URI: `gio info <uri>` con `LC_ALL=C`, línea `local path:`, tope 8 s. Si ya existe: se añade a recientes y se abre sin montar.
- **REM-12 [L]** Si no: `gio mount <uri>` con `LC_ALL=C`, stdout y stderr juntos, sin tope de tiempo. Se acumula la salida y, si (recortada) acaba en:
  - `User:` → «Usuario para <host>:», propuesto `$USER`.
  - `Domain:` → «Dominio (grupo de trabajo):», propuesto `WORKGROUP`.
  - `Password:` → contraseña en memoria o «Contraseña de [usuario@]host:» oculta.
  - `Choice:` → pregunta con botones: líneas `[n] texto` son respuestas; el resto, el enunciado (o «El servidor hace una pregunta:»). «Log In Anyway» → «Conectar de todos modos», «Cancel Login»/«Cancel» → «Cancelar». Se responde el número; cerrar sin pulsar responde el **último** (cancelar). Es el caso de la clave SSH de un host nuevo.
  Tras cada respuesta se vacía lo acumulado. Cancelar cualquier pregunta mata el proceso.
- **REM-13 [L]** Código ≠ 0 se acepta como éxito si la salida contiene `already mounted` o `ya está montad` (sin distinguir mayúsculas). *Por qué:* el demonio contesta en el idioma del usuario aunque se pida `LC_ALL=C`.
- **REM-14 [C]** Fallo: «No se pudo conectar con <host>:\n<motivo>», motivo = última línea, lo que sigue al último `": "`; vacío → «No se pudo conectar.». Conectado pero sin carpeta: «Se ha conectado con <host>, pero su carpeta no aparece en <raíz>.».
- **REM-15 [C]** Éxito: se añade a recientes, se actualiza la barra lateral, el panel activo entra en la carpeta y toma el foco.
- **REM-16 [L]** Desconectar: `gio mount -u <uri>`; fallo: «No se pudo desconectar:\n<stderr>». Se actualiza la barra en ambos casos.
- **REM-17 [C]** Recientes: lista en `~/.config/luna/luna.conf`, clave `remote/recent`; el más nuevo primero, sin repetidos, máx. **12**, sin contraseña. Al leer se limpian entradas viejas con contraseña, se quitan los duplicados resultantes y se reescribe el fichero.
- **REM-18 [C]** Quitar la contraseña: `sftp://ana:secreto@host/x` → `sftp://ana@host/x`; `ftp://ana:s3cr%40to@host:2121/` → `ftp://ana@host:2121/`; sin contraseña, idéntica byte a byte.
- **REM-19 [C]** En remotos no hay: miniaturas, recuento de elementos, marcas git, resumen de medios, duplicados ni «Abrir como administrador».

### Diálogo

- **REM-20 [C]** «Conectar con un servidor», 480 × 480. Campos en orden: Tipo («SSH / SFTP», «FTP», «FTPS (FTP con TLS)», «Carpeta compartida de Windows (SMB)», «NFS»); Servidor (ejemplo «servidor.ejemplo.com o 192.168.1.10»); Puerto 0–65535, 0 = «predeterminado»; Recurso («nombre del recurso compartido», solo SMB/NFS); Usuario (ejemplo `$USER`, no en NFS); «Acceso anónimo» (FTP, FTPS, SMB); Carpeta («/ (opcional)»). Nota: «La contraseña se pide al conectar. También puedes escribir la dirección directamente en la barra de ruta: sftp://usuario@servidor/carpeta». Lista «Recientes». Botones «Conectar» y «Cancelar».
- **REM-21 [C]** «Conectar» sin servidor no hace nada. Un clic en un reciente rellena los campos; doble clic conecta.
- **REM-22 [C]** URI resultante: puerto solo si > 0; usuario solo si no es anónimo, no está vacío y no es NFS; anónimo en FTP/FTPS → usuario `anonymous`; en SMB/NFS la ruta es `/recurso[/carpeta]`; siempre empieza por `/`. Al rellenar desde un reciente SMB/NFS, el primer tramo va a Recurso y el resto a Carpeta.

**Windows:** SMB nativo por UNC (`\\servidor\recurso`) con `WNetAddConnection2`/`WNetCancelConnection2`. SFTP, FTP, FTPS y NFS no tienen montaje del sistema: cliente propio (p. ej. SSH en Rust) detrás de una abstracción de sistema de ficheros, con `known_hosts` propio o el de `%USERPROFILE%\.ssh`; contraseñas opcionalmente en el Administrador de credenciales. Conviene que el diseño común ya no dependa de que un remoto sea una ruta local.

## Descubrimiento en la red (DSC)

- **DSC-01 [L]** Un solo proceso para toda la vida de Luna: `avahi-browse -p -r -k _sftp-ssh._tcp` (sin `-t`: sigue avisando; sin sondeo). Sin el programa, no hay descubrimiento ni mensaje.
- **DSC-02 [L]** Líneas separadas por `;`, mínimo 6 campos; solo `IPv4`. `=` resuelto (mínimo 9): 3 nombre, 6 host, 7 dirección, 8 puerto, 9… TXT (se vuelve a unir con `;`). `-` desaparece (por nombre). `+` y demás se ignoran.
- **DSC-03 [L]** Nombre: `\DDD` decimal → byte, `\x` → x, y el resultado es UTF-8 (`Luna\032en\032Pixel` → «Luna en Pixel»).
- **DSC-04 [C]** Se omite el propio equipo (host igual a `<nombre de máquina>.local`, sin distinguir mayúsculas).
- **DSC-05 [C]** TXT: `"user=…"` da el usuario; `"luna=1"` indica Luna Android.
- **DSC-06 [C]** Identidad = nombre. Solo se avisa si cambian dirección, puerto o usuario.
- **DSC-07 [C]** URI: `sftp://[usuario@]dirección[:puerto si ≠ 22]/`.
- **DSC-08 [C]** En «Red», antes de «Conectar a un servidor»: icono de teléfono y tooltip «Luna Android en <uri> (SFTP)» si es Luna; icono de red y la URI si no. No sale si ya hay un montaje cuya URI contiene su dirección. Un clic conecta como cualquier URI.

**Windows:** `DnsServiceBrowse`/`DnsServiceResolve` de dnsapi, o una biblioteca mDNS en Rust válida para ambos sistemas (evita depender de `avahi-browse`).

## Carpetas de administrador (ADM)

### Rutas

- **ADM-01 [L]** Dentro de Luna: `admin://` + ruta local sin escapar (`admin:///etc`). `admin://` sola equivale a `/`.
- **ADM-02 [L]** Conversiones: `/etc/ssl/` → `admin:///etc/ssl`; `admin:///etc//ssl/../x/` → `admin:///etc/x`; padre de `admin:///etc` → `admin:///`; una ruta local pasa igual por las mismas funciones.
- **ADM-03 [L]** URL (portapapeles, arrastrar): esquema `admin` con escapado porcentual (`admin:///root/mis%20cosas/`). De URL a ruta: `file://` → ruta local; `admin:` **sin host** → ruta admin; cualquier otra → nada.

### Acceso

- **ADM-04 [L]** Se usa el backend `admin` de GVFS mediante GIO **desde el propio proceso**. *Por qué:* gvfsd-admin solo atiende al proceso que lo montó, y exponerlo por FUSE daría acceso de root a todos los programas del usuario.
- **ADM-05 [L]** Cada operación se intenta; si falla con «no montado», se monta `admin:///` (polkit pide la contraseña) y se reintenta **una** vez. Cubre el primer uso y la caducidad. Los montajes van en exclusión mutua: un solo diálogo de contraseña. «Ya montado» cuenta como éxito.
- **ADM-06 [L]** Todo es bloqueante y va fuera del hilo de la interfaz (la primera llamada espera a que se escriba la contraseña).
- **ADM-07 [L]** Errores: permiso denegado → «Sin la contraseña de administrador no se puede entrar.»; cancelado o ya gestionado → «Cancelado.»; otro → mensaje de GIO.

### Operaciones

- **ADM-08 [L]** Listar: los mismos datos que el listado normal (nombre, tipo, tamaño, mtime, modo, uid, gid, enlace y destino); oculto = empieza por punto; enlaces con los datos del destino y marcados rotos si no existe; tipo MIME **solo por extensión** (no se lee el contenido).
- **ADM-09 [L]** Existe: un enlace roto existe. Cualquier error cuenta como que no existe.
- **ADM-10 [L]** Borrar: árboles enteros; los enlaces se borran, nunca se siguen; se detiene en el primer error.
- **ADM-11 [L]** Renombrar: «», `.`, `..` o con `/` → «Ese nombre no vale.» sin tocar nada.
- **ADM-12 [L]** Crear carpeta o fichero vacío: falla si ya existe, nunca sobrescribe.
- **ADM-13 [L]** Copiar: enlaces como enlaces; permisos del origen & 0777 (carpetas & 01777): se pierden setuid/setgid y en ficheros el sticky; se conserva mtime; el dueño es quien crea (root dentro). El fichero se crea con permisos por defecto y luego se ajusta. *Por qué:* que no exista ni un instante con setuid.
- **ADM-14 [L]** Mover: primero renombrado sin alternativa de copia; si GIO dice «no admitido», «habría que recorrer», «habría que fusionar» o «existe», se copia y se borra el origen. Una carpeta de origen solo se borra si se movió todo lo de dentro.
- **ADM-15 [L]** Carpeta sobre carpeta: se fusionan y se pregunta por cada elemento en conflicto. Saltar uno hace que el resultado global sea «no completo», pero el resto se copia.
- **ADM-16 [L]** Los errores se acumulan como «nombre»: mensaje; un fallo en un elemento no detiene a sus hermanos. Cancelar detiene en el punto actual, sin añadir error.
- **ADM-17 [L]** Progreso en bytes, agrupado cada 4 MiB.
- **ADM-18 [L]** Enlaces simbólicos, papelera y demás: ««X»: eso no se puede hacer en una carpeta de administrador.». Copiar dentro de sí misma: «No se puede copiar «X» dentro de sí misma.».

### Interfaz

- **ADM-19 [L]** Botón centrado «Abrir como administrador» cuando una carpeta local da error y `access(R|X)` falla con EACCES; dentro de administrador con error, «Volver a intentarlo». También en el menú de una carpeta y del fondo (no en papelera ni remotos).
- **ADM-20 [L]** Se entra también escribiendo `admin:///ruta` en la barra de ruta o como argumento de `luna`. La barra de ruta muestra «Administrador» con candado como raíz.
- **ADM-21 [L]** Menú sobre elementos, en orden. Todo carpetas: «Abrir», «Abrir en pestaña nueva», «Abrir en el otro panel» (una). Todo ficheros: «Abrir una copia de solo lectura», «Vista previa» (uno). Mezcla: ninguna de esas. Separador; «Cortar»; «Copiar»; «Pegar dentro» (una carpeta; desactivada sin nada que pegar); «Copiar ruta» (sin `admin://`); separador; «Copiar a» ▸; separador; «Renombrar…» (uno, F2); «Eliminar definitivamente» (Mayús+Supr).
- **ADM-22 [L]** Menú del fondo: deshacer, rehacer; separador; «Nueva carpeta», «Nuevo archivo vacío», «Pegar»; separador; «Copiar ruta de la carpeta», «Actualizar», «Salir del modo administrador», «Seleccionar todo»… (y las de vista comunes).
- **ADM-23 [L]** Lo que necesita una ruta local (terminal, git, comprimir, cifrar, enlaces, papelera, editar imágenes) por atajo: estado «Eso no está disponible en una carpeta de administrador.». Propiedades no se abre.
- **ADM-24 [L]** Borrar siempre pregunta, aunque el ajuste esté apagado; botón por defecto No. No hay papelera.
- **ADM-30 [L]** Abrir: copia a una carpeta privada (PRV-38) con permisos **0400** y se abre la copia. Estados: «Copiando «X» para abrirlo…»/«Copiando N archivos para abrirlos…» → «Abierto como copia de solo lectura: lo que cambies no llega a la carpeta de administrador.». Sin sitio: «No hay sitio para la copia temporal.».
- **ADM-31 [L]** Crear: en segundo plano; al acabar se selecciona y entra en edición del nombre. Fallo en la barra de estado: «No se pudo crear la carpeta: %1» / «No se pudo crear el archivo: %1».

**Windows:** proceso auxiliar elevado (UAC, verbo `runas`) que ejecute listar/copiar/mover/borrar/crear a través de una tubería con nombre accesible solo al usuario y al PID que lo lanzó, o `IFileOperation` con moniker de elevación (`Elevation:Administrator!new:`) para las operaciones sueltas. Nunca elevar Luna entera. Mantener copia de solo lectura, sin papelera y confirmación siempre.

## Terminal integrado (TER)

### Panel

- **TER-01 [C]** F4 o el botón de la cabecera «Terminal (F4)» (marcado mientras se ve) muestran/ocultan el panel bajo los paneles de ficheros. Opcional en compilación: sin él, ni botón ni F4. Se crea la primera vez; ocultarlo **no** mata el shell.
- **TER-02 [C]** Al mostrarlo: alto guardado (`terminal/height`, 200 px por defecto) limitado a [80, alto disponible − 120], sigue a la carpeta y toma el foco. Al ocultarlo el foco vuelve a los ficheros. El alto se guarda al arrastrar el divisor.
- **TER-03 [C]** Si el shell termina (`exit`): el panel se destruye, el botón se desmarca y el foco vuelve a los ficheros; la próxima vez hay un shell nuevo.
- **TER-04 [C]** Sin temporizadores ni cursor parpadeante: en reposo no gasta; solo se repintan las celdas cambiadas.

### Proceso

- **TER-05 [L]** Shell: `$SHELL` si es ejecutable; si no, `/bin/bash`; sin argumentos (no es shell de inicio de sesión). Carpeta inicial: la del panel si existe; si no, la personal; si no se puede entrar, `/`. Entorno heredado con `TERM=xterm-256color`, `COLORTERM=truecolor`, `TERM_PROGRAM=luna`. Pseudoterminal de 24 × 80 hasta el primer ajuste. Máscara de señales vacía en el hijo.
- **TER-06 [L]** Todo lo que necesita el hijo se prepara antes de `fork` (proceso con hilos: solo llamadas seguras). Si no se puede crear, se comporta como si el shell hubiera terminado.
- **TER-07 [L]** Al cerrar Luna o el panel: SIGHUP, se cierra el pty y se recoge el hijo sin bloquear (hasta 20 intentos cada 250 ms).
- **TER-08 [L]** Escritura completa aunque el búfer del pty se llene (espera de 100 ms por intento).

### Seguir a la carpeta

- **TER-09 [C]** Al cambiar de carpeta o de panel con el terminal visible, solo para rutas `/…` distintas de la última, y **solo si el shell está esperando órdenes** (grupo en primer plano del terminal = PID del shell): se envía `Ctrl+U`, espacio, `cd -- '<ruta>'`, retorno. `'` se escribe `'\''`. Ctrl+U borra lo que hubiera a medias; el espacio inicial lo deja fuera del historial (HISTCONTROL=ignorespace).

### Escribir nombres

- **TER-10 [C]** Entrecomillado: tal cual si cumple `^[A-Za-z0-9_./+,:=@%-]+$`; si no, `'…'` con `'` → `'\''`. Debe sobrevivir a `sh` byte a byte: espacios, `it's`, `$(…)`, acentos graves, saltos de línea, comodines, `-rf`, unicode.
- **TER-11 [C]** Con el ajuste `terminal/clickInserts` (sí por defecto) y el panel visible, un clic simple sin modificadores en un elemento escribe su nombre entrecomillado + espacio: solo el nombre si su carpeta es la que el terminal sigue, si no la ruta completa. Solo si el shell espera órdenes. Se emite pasado el intervalo de doble clic (un doble clic no escribe). No en vistas virtuales ni con «abrir con un clic».
- **TER-12 [C]** Soltar ficheros escribe las rutas completas entrecomilladas separadas por espacios + espacio final, aunque haya un programa en marcha; URL no locales, tal cual; texto, tal cual + espacio. Siempre es copia (nunca mueve) y da el foco al terminal.
- **TER-13 [C]** El texto se envía como pulsaciones; si contiene caracteres de control (< 0x20) va como pegado entre corchetes. *Por qué:* un nombre con salto de línea no debe ejecutarse solo, y como pegado normal readline lo pintaría resaltado.

### Teclado y ratón

- **TER-14 [C]** Con el foco en el terminal todas las teclas son suyas, incluidos Tab, Supr, Retroceso y Ctrl+H; **excepto F4 y Mayús+F4**, que llegan a la ventana.
- **TER-15 [C]** Ctrl+Mayús+C copia la selección (sin selección, nada). Ctrl+Mayús+V pega como pegado entre corchetes con `\r\n` y `\n` → `\r`, y baja al final. Mayús+RePág/AvPág desplaza (filas − 1). Cualquier otra tecla baja al final antes de enviarse.
- **TER-16 [C]** Teclas especiales con modificadores xterm: Intro, Tab, Mayús+Tab, Retroceso, Esc, flechas, Insert, Supr, Inicio, Fin, RePág, AvPág, F1–F35. Texto: el que produce el teclado; Alt se conserva como prefijo; Ctrl+A…Z y Ctrl+Espacio también cuando el sistema no da texto.
- **TER-17 [C]** Rueda: 3 líneas por muesca; en pantalla alternativa (less, vim) envía flechas arriba/abajo.
- **TER-18 [C]** Arrastrar con el botón izquierdo selecciona por filas de texto (no rectangular); se copia sin espacios finales por línea y con `\n` entre filas. Cambiar la selección no toca el portapapeles normal.
- **TER-19 [L]** Al soltar, la selección pasa a la selección primaria; el botón central pega la primaria.

### Emulación y dibujo

- **TER-20 [C]** Emulación xterm en UTF-8 con pantalla alternativa, 256 colores y color real. Historial de **5000** líneas. Si se ha subido en el historial, la vista no se mueve al llegar texto nuevo; la selección acompaña a su texto. Al redimensionar se avisa al programa (mínimo 2 columnas × 1 fila).
- **TER-21 [C]** Celda = ancho de «M» × alto de línea de la fuente monoespaciada del tema, al tamaño de la interfaz, sin ligaduras ni kerning (cada celda, un glifo). Margen 6 px horizontal, 4 px vertical. Alto mínimo 48 px.
- **TER-22 [C]** Colores: fondo, texto y 16 ANSI del tema, actualizados en caliente al cambiar de tema. Atributos: negrita, cursiva, subrayado, tachado, inverso, caracteres de doble ancho.
- **TER-23 [C]** Cursor: bloque relleno con foco; contorno atenuado sin foco; oculto si el programa lo pide o si se ha subido en el historial.

### Terminal aparte

- **TER-24 [L]** Mayús+F4 y «Abrir terminal aquí»: orden `terminal/command` (por defecto `xdg-terminal-exec`, también si está vacía) en la carpeta seleccionada (si es una sola), o la actual; en vistas virtuales, la del primer seleccionado o la personal. Si existe `uwsm-app`: `uwsm-app -- <orden>` **[O]**.

**Windows:** ConPTY (`CreatePseudoConsole`) con `pwsh`/`powershell`/`cmd` configurable y un emulador en Rust (p. ej. `alacritty_terminal` o `vt100`), válido también en Linux. No existe `tcgetpgrp`: detectar el indicador con integración de shell (OSC 133/OSC 9;9) o viendo si el shell tiene procesos hijos. `cd` y comillas propios de cada shell (`Set-Location -LiteralPath '…'` con `''`; `cd /d "…"`). Sin selección primaria: el botón derecho pega. Terminal aparte: `wt -d <carpeta>`.

## Selector de archivos del sistema (CHO)

### Servicio

- **CHO-01 [L]** `luna --chooser`: sin ventana principal. Bus de sesión, nombre `org.freedesktop.impl.portal.desktop.luna`, objeto `/org/freedesktop/portal/desktop`, interfaz `org.freedesktop.impl.portal.FileChooser`. Si no puede registrar objeto o nombre: aviso por stderr y código 1.
- **CHO-02 [L]** Sale solo a los **2 minutos** sin diálogos abiertos (también si nadie pregunta tras arrancar). Admite varios diálogos a la vez.
- **CHO-03 [L]** Métodos `OpenFile`, `SaveFile`, `SaveFiles` (`o` asa, `s` app_id, `s` ventana dueña, `s` título, `a{sv}` opciones) → `(u respuesta, a{sv} resultados)`, contestados al cerrarse el diálogo. Respuesta 0 aceptado, 1 cancelado. app_id y ventana dueña se ignoran.
- **CHO-04 [L]** Resultados al aceptar: `uris` (`as`, `file://` totalmente escapadas) y, si hay filtros, `current_filter` (`(sa(us))`).
- **CHO-05 [L]** En la ruta del asa se publica `org.freedesktop.impl.portal.Request` con `Close()`: cierra el diálogo y responde 1.
- **CHO-06 [L]** Opciones leídas: `multiple` (b), `directory` (b) (las dos solo en OpenFile), `filters` (`a(sa(us))`; tipo 0 = comodín, 1 = MIME; no en SaveFiles), `current_filter`, `current_name` (s, solo SaveFile), `current_folder` y `current_file` (`ay` terminadas en 0, que se quita), `accept_label` (s; se le quitan los `_`), `files` (`aay`, SaveFiles; solo se usa el nombre de cada una).

### Diálogo

- **CHO-07 [L]** 980 × 640, título el pedido o «Abrir»/«Guardar». Arriba: atrás, adelante, subir (tooltips «Atrás (Alt+←)», «Adelante (Alt+→)», «Carpeta superior (Alt+↑)») y barra de ruta. Centro: la misma barra lateral y panel de ficheros que la ventana principal. Abajo: «Nombre:» (solo SaveFile), desplegable de filtros (si hay), botón de aceptar (`accept_label`, o «Elegir» para carpetas, «Abrir», «Guardar») y Cancelar. Aceptar es el botón por defecto.
- **CHO-08 [L]** Carpeta inicial: la de `current_file` (que se deja seleccionado y da el nombre si `current_name` está vacío), si no `current_folder`, si no existe la personal. SaveFile: foco en el nombre con la parte anterior al último punto seleccionada (todo si no hay punto o es el primero). Si no, foco en los ficheros.
- **CHO-09 [L]** «Abrir en pestaña nueva» u «otro panel» navegan dentro del mismo diálogo.
- **CHO-10 [L]** Filtro: pasa un fichero si cumple **cualquiera** de sus comodines (contra el nombre completo, sin distinguir mayúsculas: `*.png` acepta `FOTO2.PNG`) o MIME (`text/*`). Las carpetas pasan siempre. Con `directory`, no se muestran ficheros. Filtro inicial: el de igual nombre que `current_filter`, o el primero.
- **CHO-11 [L]** Aceptar activo si: SaveFile, la carpeta es real y hay nombre; carpetas y SaveFiles, la carpeta es real o hay selección; OpenFile, hay selección.
- **CHO-12 [L]** Abrir un fichero en el panel (doble clic, Intro) equivale a elegirlo y aceptar; no lanza ninguna aplicación. En SaveFile, seleccionar un fichero pone su nombre en el campo.
- **CHO-13 [L]** Aceptar en OpenFile: si se buscan ficheros y lo único seleccionado es una carpeta, se entra en ella. Si no, se devuelven los seleccionados de la clase pedida (carpetas o ficheros); pidiendo carpetas sin ninguna seleccionada, la actual. Vacío → no pasa nada. Sin `multiple`, solo el primero.
- **CHO-14 [L]** Aceptar en SaveFile: si el nombre es una carpeta existente, se entra y se vacía el campo; si el fichero existe, «Reemplazar»: «Ya existe «X». ¿Reemplazarlo?»; con No se sigue en el diálogo. Admite una ruta absoluta escrita en el nombre. No se crea ni se borra nada: escribe la aplicación.
- **CHO-15 [L]** SaveFiles: carpeta = la única seleccionada o la actual; si hay nombres ocupados, una sola pregunta «Ya existen en esa carpeta: a, b. ¿Reemplazarlos?»; devuelve una URI por nombre, en orden.

### Activación (Ajustes → Comportamiento)

- **CHO-16 [L]** Casilla «Usar Luna para abrir y guardar archivos en las demás apps». Error: aviso «Selector de archivos» y la casilla vuelve al estado real.
- **CHO-17 [L]** Fichero de preferencias: escritorio = primer tramo (por `:`) de `$XDG_CURRENT_DESKTOP` en minúsculas, o `hyprland` si está vacío. Se usa `~/.config/xdg-desktop-portal/<escritorio>-portals.conf`, salvo que no exista y sí exista `portals.conf` al lado.
- **CHO-18 [L]** Activado = en `[preferred]`, la clave `org.freedesktop.impl.portal.FileChooser` tiene `luna` en primer lugar (lista separada por `;`).
- **CHO-19 [L]** Instalado = existe `luna.portal` en `$XDG_DESKTOP_PORTAL_DIR` o `/usr/share/xdg-desktop-portal/portals`. Contenido exacto:
  ```
  [portal]
  DBusName=org.freedesktop.impl.portal.desktop.luna
  Interfaces=org.freedesktop.impl.portal.FileChooser;
  ```
- **CHO-20 [L]** Activar, en orden:
  1. Si no está instalado: `pkexec install -Dm644 <temporal> /usr/share/xdg-desktop-portal/portals/luna.portal` (tope 5 min). *Por qué:* el portal solo lee ese sitio. Fallo: «No se instaló el archivo del portal (hace falta la contraseña de administrador).».
  2. Escribir (atómico) `~/.local/share/dbus-1/services/org.freedesktop.impl.portal.desktop.luna.service` con `[D-BUS Service]`, `Name=…`, `Exec=<ejecutable actual> --chooser`.
  3. Poner `luna` primero en la línea, conservando las demás alternativas y **todas las otras líneas**. Si el fichero de usuario no existe, se parte de `/usr/share/xdg-desktop-portal/<mismo nombre>`, al que sustituye. Sin la clave, se añade al final de `[preferred]` (antes de sus líneas en blanco); sin la sección, se crea al final. Escritura atómica.
  4. `systemctl --user restart xdg-desktop-portal.service`, sin esperar.
  Fallo al escribir: «No se pudo escribir <ruta>.».
- **CHO-21 [L]** Desactivar: quita `luna` de la lista (si queda vacía, quita la línea) y reinicia el portal; no borra el `.portal` ni el servicio. Ejemplo verificado: `FileChooser=folio;gtk` ↔ `FileChooser=luna;folio;gtk`.

**Windows:** no aplica. No hay mecanismo admitido para sustituir el diálogo común de otras aplicaciones.

## Ganchos de desarrollo (HOOK)

- **HOOK-01 [C]** Se activan con variables `LUNA_*` y solo existen en compilaciones de desarrollo (`-DLUNA_TEST_HOOKS=ON`); nunca en la versión publicada, porque algunos actúan sobre ficheros o claves reales. Todos, salvo los que se indican, cierran la aplicación al acabar.

| ID | Variable | Propósito |
|---|---|---|
| HOOK-02 | `LUNA_DEBUG_META` | Registra en stderr los eventos de llamada diferida (no cierra) |
| HOOK-03 | `LUNA_THUMBTEST` | Mide cuándo llegan las miniaturas 1, 10 y 30; total a los 15 s |
| HOOK-04 | `LUNA_SEARCHTEST=<patrón>` | Tiempo y CPU de una búsqueda |
| HOOK-05 | `LUNA_LISTTEST` | Tiempos de arranque, listado, pintado, ordenar, filtrar, seleccionar y cambiar de vista |
| HOOK-06 | `LUNA_MOVETEST` | Mueve `a.txt` y `b.txt` a `destino/` |
| HOOK-07 | `LUNA_MENUTEST=<dir>` | Capturas de los menús contextuales |
| HOOK-08 | `LUNA_DNDTEST=<dirB>` | Arrastrar y soltar entre paneles en cada vista |
| HOOK-09 | `LUNA_SCROLLTEST` | Curva de la rueda animada y del panel táctil |
| HOOK-10 | `LUNA_GPGTEST=<dir>` | Crear clave, cifrar y descifrar de las dos formas |
| HOOK-11 | `LUNA_GITTEST=<repo>` + `LUNA_GITFILES`, `LUNA_GITDO=<fichero>\|<texto>`, `LUNA_GITSHOT` | Vuelca el submenú Git de cada fichero, ejecuta una acción y captura los diálogos |
| HOOK-12 | `LUNA_PREVIEWTEST=<dir>` + `LUNA_PREVIEWWAIT` (4000 ms) | Captura la vista previa de cada fichero |
| HOOK-13 | `LUNA_DIALOGSHOTS=<dir>` | Capturas de renombrar, duplicados, comparar y selector |
| HOOK-14 | `LUNA_SHOTS=<dir>` + `LUNA_SHOT_SIZE=WxH`, `LUNA_SHOT_SELECT` | Capturas de las vistas, propiedades (segundo argumento: una foto), ajustes y conectar |
| HOOK-15 | `LUNA_TOUR=<dir>` + `LUNA_TOUR_DOC`, `_ZIP`, `_GIT`, `_CRYPT`, `_TERM` | Capturas del README con `geom.txt` (nombre x y ancho alto) |
| HOOK-16 | `LUNA_AUDIO_TARGET` | Envía el fragmento de audio a un destino concreto (no cierra) |

- **HOOK-17 [C]** Disponibles también en la compilación normal: `LUNA_DEBUG` (mensajes del menú contextual en stderr) y `LUNA_GTK3` (conserva el complemento GTK3 de la plataforma; no aplica en Rust).

**Windows:** igual, salvo HOOK-16 (PipeWire).

### Dudas y posibles fallos

Deducidas leyendo el código, sin ejecutarlo. Las primeras de cada bloque son las que conviene no copiar.

**Git**
- `gitmenu.cpp:252` Confirmar siempre pasa `-- ficheros`: durante una fusión git lo rechaza («cannot do a partial commit during a merge»), así que tras resolver conflictos no se puede confirmar desde Luna.
- `pane.cpp:949` git sustituye `.git/index` por renombrado, y el vigilante de ficheros de Qt deja de seguir un fichero sustituido; nadie lo vuelve a añadir. Las marcas podrían refrescarse solo la primera vez. En worktrees y submódulos (`.git` fichero) no se vigila nada.
- `gitmenu.cpp:325` «Descartar cambios» sobre un fichero nuevo ya añadido al índice lo **borra** del disco (no está en HEAD), aunque la pregunta habla de «volver a la última versión confirmada».
- `gitmenu.cpp:199` En un renombrado se descarta el nombre viejo: el commit incluye el fichero nuevo pero no el borrado del viejo.
- `gitmenu.cpp:286` Las rutas se pasan como *pathspec*: un nombre con `*`, `?`, `[` o que empiece por `:` puede afectar a otros. Usar `GIT_LITERAL_PATHSPECS=1`. Igual en `.gitignore` (`:355`), donde no se escapan.
- `gitmenu.cpp:47` Hasta unas 7 consultas síncronas de 3 s en el hilo de la interfaz al abrir el menú; si expiran, historial y blame salen vacíos («No hay cambios.») sin avisar del error.
- `gitmenu.cpp:131,169` Con `--follow`, las versiones anteriores a un renombrado se piden con el nombre actual: ni cambios ni restauración.
- `gitmenu.cpp:379` `origin` fijo aunque el remoto se llame de otra forma. `gitmenu.cpp:267` lazygit va sin `-e`: falla con terminales que lo exigen.

**Propiedades**
- `properties.cpp:666` El octal se aplica al perder el foco aunque no se haya cambiado: con varios ficheros, pasar por el campo iguala todos a los permisos del primero.
- `properties.cpp:45` y `preview.cpp:276` Los valores de metadatos y el nombre del fichero se muestran en etiquetas que interpretan HTML: un título o un nombre con etiquetas se renderiza, con enlaces activos. Deben mostrarse como texto literal (salvo las coordenadas).
- `properties.cpp:607,712` Errores de `chown`/`chmod` ignorados; el grupo no vuelve a su valor si falla. `chown` sigue enlaces simbólicos, `chmod` no.
- `properties.cpp:717` La recursión va en el hilo de la interfaz, y cambia la carpeta antes que su contenido: al quitar r/x ya no puede entrar.
- `properties.cpp:507` El renombrado desde Propiedades no se registra en Deshacer.

**Remotos y descubrimiento**
- `remote.cpp:218,235,268` Cancelar usuario o contraseña mata `gio` y luego sale «No se pudo conectar con X: Password:». Cancelar debería ser silencioso.
- `remote.cpp:162` y `:74` Esperas de hasta 8 s y 3 s en el hilo de la interfaz. `remote.cpp:286` Sin `gio` instalado nunca se llama de vuelta y queda «Conectando con…».
- `remote.cpp:394` «Acceso anónimo» en SMB solo quita el usuario: `gio` lo volverá a preguntar (falta `gio mount -a`).
- `remote.cpp:103` La URI de un montaje NFS no incluye el recurso exportado; desconectar podría fallar.
- `sidebar.cpp:325` Compara direcciones por subcadena: con 192.168.1.50 montado no se muestra 192.168.1.5.
- `discovery.cpp:69` Un servicio visto por dos interfaces desaparece al perderse una. Si `avahi-browse` muere no se reinicia.

**Terminal**
- `terminal.cpp:162` Si la carpeta cambia con un programa en marcha se da por seguida: al terminar el programa el shell no cambia de carpeta, y volver a ella tampoco envía `cd`. Además `mainwindow.cpp:534` compara con la carpeta seguida, no con la real del shell: tras un `cd` manual, un clic escribe solo el nombre y la ruta es incorrecta.
- `terminal.cpp:165,499` Ni el `cd` ni lo pegado filtran caracteres de control: una ruta con Ctrl+C, o un texto con `ESC[201~`, se sale de las comillas o del pegado entre corchetes. Filtrarlos.
- `terminal.cpp:550` Desplazamientos de panel táctil menores de 40 unidades se pierden (no se acumulan). `terminal.cpp:446` No combina negrita y cursiva. No hay informes de ratón a los programas ni entrada por método de escritura (IME).

**Selector**
- `chooser.cpp:226` Si no hay configuración ni de usuario ni del sistema, se crea una sin `default=`, que podría dejar sin implementación a los demás portales; comprobar.
- `chooser.cpp:357` En guardar, abrir un fichero desde una vista virtual (Recientes, Destacados) acepta aunque el botón esté desactivado, y compone la ruta con una carpeta que no existe.
- No se admiten `choices` ni se enlaza el diálogo con la ventana que lo pide (puede quedar detrás).

**Vista previa**
- `preview.cpp:585` RePág/AvPág no desplazan el Markdown. `preview.cpp:558` Al agrandar la ventana, PDF e imágenes se quedan a la resolución inicial.

**Especificación existente:** ADM-02 y PRV-04 coinciden con el código; REM-01 dice que el diálogo pide contraseña, pero se pide al conectar; PRO-01 omite «Último acceso», «Dimensiones» y «Espacio libre»; PRV-04 habla de 7z como respaldo, que en este camino de vista previa no se usa.

# G. Aspecto, barra lateral, ajustes e idiomas

## Aspecto, iconos, barra lateral, ajustes e idiomas

Portabilidad: `[C]` común · `[L]` Linux/freedesktop · `[O]` Omarchy/Hyprland o apps del autor.
`~` = carpeta personal; `$CFG` = `$XDG_CONFIG_HOME` o `~/.config`; `$DATA` = carpetas de datos XDG.

### Tema: origen de los colores

- **THM-01** `[O]` Los colores se leen de `~/.local/state/omarchy/current/theme/colors.toml`; si no se puede abrir, de `~/.config/omarchy/current/theme/colors.toml`. Se usa **solo el primero que se abra** (aunque esté vacío o incompleto; no se mezclan).
- **THM-02** `[O]` Lectura línea a línea con la expresión `^\s*([A-Za-z_]+)\s*=\s*"([^"]*)"`: solo claves de letras y `_` con valor entre comillas dobles. Se ignoran secciones, comentarios y valores sin comillas. Si una clave se repite, gana la última.
- **THM-03** `[C]` Un valor que no sea un color válido cuenta como ausente y se usa el de reserva. La falta de tema nunca es un error: se pinta con la reserva.
- **THM-04** `[C]` Tokens, clave de origen y reserva. «aclarar/oscurecer» se define en THM-05; los hexadecimales entre paréntesis son el resultado cuando no hay tema (±1 por redondeo).

| Token | Clave en colors.toml | Reserva si falta |
|---|---|---|
| `bg` | `background` | `#1a1b26` |
| `bgDark` | `dark_background` | `bg` oscurecido 125 (≈ `#15161e`) |
| `bgLight` | `lighter_background` | `bg` aclarado 140 (≈ `#242635`) |
| `fg` | `foreground` | `#c0caf5` |
| `fgDim` | `dark_foreground` | `#7a7f9a` |
| `accent` | `accent` | `#7aa2f7` (el ajuste `look/accent`, si es un color válido, gana siempre) |
| `selection` | `selection` | `bgLight` |
| `muted` (bordes y líneas) | `muted` | `bgLight` aclarado 130 (≈ `#2f3145`) |
| `red` | `red` | `#f7768e` |
| `yellow` | `yellow` | `#e0af68` |
| `green` | `green` | `#9ece6a` |
| `cyan` | `cyan` | `#7dcfff` |
| `blue` | `blue` | `#7aa2f7` |
| `magenta` | `magenta` | `#bb9af7` |
| `orange` | `orange` | `#ff9e64` |
| `folderFill` | calculado, THM-07 | ≈ `#333542` |
| `dark` | calculado: luminosidad HSL de `bg` (= (máx+mín)/2, 0–255) < 128 | verdadero |

- **THM-05** `[C]` *Aclarar F* (F>100): pasar a HSV, V ← V·F/100; si V pasa de 1, restar el exceso a S (mínimo 0) y dejar V = 1. *Oscurecer F*: V ← V·100/F. Aclarar con F<100 equivale a oscurecer con 10000/F.
- **THM-06** `[C]` Colores derivados para la hoja de estilo:

| Token | Cálculo |
|---|---|
| `hover` | `bgLight` aclarado 125 si el tema es oscuro; «aclarado 95» (un poco más oscuro) si es claro |
| `accentText` (texto sobre acento) | `bg` si la luminosidad HSL de `accent` > 140; si no, `fg` |
| `selA` (fila seleccionada) | `accent` con alfa 70/255 |
| `selI` (seleccionada en ventana o vista sin foco) | `accent` con alfa 40/255 |
| `hovA` (fila bajo el ratón) | `fg` con alfa 18/255 |
| `alt` (filas alternas) | `bgLight` con alfa 60/255 |

- **THM-07** `[C]` `folderFill` (relleno de las carpetas del estilo de líneas). Luminancia y contraste WCAG: componente lineal = v/12,92 si v ≤ 0,04045, si no ((v+0,055)/1,055)^2,4; L = 0,2126R+0,7152G+0,0722B; contraste = (Lmáx+0,05)/(Lmín+0,05). Pasos:
  1. base = `lighter_background` **si el tema la trae** y |L(base) − L(bg)| > 0,004; si no, mezcla lineal (en sRGB) de `bg` con un 8 % de `fg`.
  2. Si contraste(base, bg) ≥ 1,4, se usa tal cual.
  3. Si no, hacia negro si L(bg) > 0,179, o hacia blanco en otro caso: búsqueda binaria de 18 pasos de la **mínima** mezcla que llegue a 1,4.
  4. Redondear a 8 bits y, si se quedó corto, avanzar de 1/255 en 1/255 (máx. 255 pasos).
- **THM-08** `[C]` Paleta del terminal, 16 colores. 0–7: `bgDark`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `fg`. 8: `muted`; 9–14: claves `bright_red`, `bright_green`, `bright_yellow`, `bright_blue`, `bright_magenta`, `bright_cyan` (reserva: su color normal); 15: `bright_foreground` (reserva `fg`).
- **THM-09** `[O]` Después, si se abre `ghostty.conf` (mismas dos carpetas y mismo orden que THM-01), sus líneas `^\s*palette\s*=\s*(\d+)\s*=\s*(#[0-9A-Fa-f]{6})` con índice < 16 sustituyen esos colores. Por qué: los temas traen allí la paleta completa; `colors.toml` no tiene blanco ni negro.
- **THM-10** `[C]` Colores por función fuera de la hoja de estilo: nombres git nuevo = `green`, modificado = `yellow`, conflicto = `red`; enlace roto = `red`; archivo oculto y columnas que no son el nombre = `fgDim`; barra de uso del disco = `accent`, o `red` por encima del 90 %.
- **THM-11** `[C]` Cada carga aumenta un contador de generación. Los iconos ya creados y las ventanas lo comparan para volver a pintarse con los colores nuevos sin reconstruirse.

**Windows:** colores del sistema (acento y modo claro/oscuro de Personalización, `UISettings`) sobre la misma tabla de tokens y reservas; no existe `colors.toml`. El cambio en vivo llega con `WM_SETTINGCHANGE` / `ColorValuesChanged`.

### Tema: cambio en vivo

- **THM-12** `[O]` Se vigilan (por eventos, sin sondeo) la carpeta `~/.local/state/omarchy/current`, su fichero `theme.name`, `$CFG/fontconfig/fonts.conf` y `$CFG/omarchy/shell.toml`, los que existan.
- **THM-13** `[O]` Tras el último aviso se esperan **600 ms** (cada aviso nuevo reinicia la espera), porque el tema se copia fichero a fichero. Luego se vuelven a añadir a la vigilancia los que se hayan reemplazado.
- **THM-14** `[O]` Solo se recarga si cambió la huella: contenido de `theme.name` + fecha de modificación en ms de `theme/colors.toml`, `fonts.conf` y `shell.toml`. Por qué: Omarchy toca la misma carpeta al rotar el fondo de pantalla, y eso no debe recargar nada.
- **THM-15** `[O]` Al recargar: colores → fuente, paleta y hoja de estilo → iconos → aviso de ajustes a todas las ventanas (barra lateral, paneles y terminal se repintan).
- **THM-16** `[C]` Orden de arranque: ajustes → idioma → tema → iconos → estilo. El tema necesita `look/accent` y ningún texto puede crearse antes del idioma.

**Windows:** THM-12 a THM-14 no aplican; basta reaccionar al aviso del sistema y recargar.

### Tipografía

- **THM-17** `[L]` `look/uiFont` = 0 (sistema): se usa `font-name` de `gsettings` (formato «Familia Tamaño»: se corta por el **último** espacio, tamaño en puntos con decimales). Si falta o el tamaño no es un número > 0, la fuente por defecto del toolkit.
- **THM-18** `[L]` Ajustes del escritorio: **una sola** llamada `gsettings list-recursively org.gnome.desktop.interface` por carga de tema, con espera máxima de 1500 ms. Cada línea es `esquema clave valor…`; se quitan las comillas simples exteriores. Sin `gsettings`, valores vacíos. La caché se borra al cambiar de tema.
- **THM-19** `[L]` Parpadeo del cursor de texto: `cursor-blink` = `false` → no parpadea; si no, `cursor-blink-time` en ms si es > 0.
- **THM-20** `[L]` THM-17 (fuente de gsettings) y THM-19 se aplican solo cuando Luna ha prescindido de la integración GTK del toolkit, que es lo normal: variable `QT_QPA_PLATFORMTHEME` vacía o `gtk3` y `LUNA_GTK3` sin definir. Por qué: cargar GTK costaba ~20 MB y 5 hilos para averiguar una fuente. Los procesos hijos reciben el valor original de la variable.
- **THM-21** `[O]` `look/uiFont` = 1 (la de Omarchy, como Files). Familia: en `$CFG/fontconfig/fonts.conf`, el primer `<string>monospace</string>` seguido (en cualquier línea posterior) de `<edit … name="family" …><string>FAMILIA</string>`; si no aparece, la familia que resuelve «monospace». Tamaño: `base-size` **dentro de la sección `[font]`** de `$CFG/omarchy/shell.toml`, en puntos; si falta, se mantiene el del sistema. Un `base-size` de otra sección se ignora (prueba).
- **THM-22** `[C]` La fuente elegida llega a **todos** los controles (vistas, menús, etiquetas, botones, cabeceras, avisos…) y, al volver a 0, cada uno recupera la suya. Por qué: las vistas se quedaban en Adwaita Sans mientras lo demás cambiaba, y el portal del escritorio volvía a imponer su fuente tras arrancar.
- **THM-23** `[C]` Fuente monoespaciada (octal de permisos, vista previa de texto, terminal): la fija del sistema.
- **THM-24** `[O]` Fuente de glifos: entre las familias instaladas en orden alfabético cuyo nombre contiene «Nerd Font» y no «Propo», la primera que además contiene «Mono»; si ninguna lo contiene, la última encontrada.

**Windows:** fuente del sistema (Segoe UI Variable, `SystemParametersInfo`), parpadeo con `GetCaretBlinkTime`, monoespaciada Cascadia Mono o Consolas. THM-21 no aplica. Si se conservan los glifos, incluir la fuente en el programa en vez de buscarla.

### Paleta base

- **THM-25** `[C]` Ventana `bgDark`/texto `fg`; campos y listas `bg`/`fg`; filas alternas, botones y avisos emergentes `bgLight`/`fg`; selección `accent` con texto `bg`; texto de ayuda de los campos `fgDim`; enlaces `accent`; textos desactivados `fgDim`.

### Medidas y estilo de los controles

- **THM-26** `[C]` **R** = `look/cornerRadius` limitado a 0–16 (por defecto 6). **RS** = min(R, 4) para cosas pequeñas (botones, filas, opciones de menú), para que no acaben como píldoras.
- **THM-27** `[C]` Tabla de estilo (borde «1 X» = 1 px sólido de color X; relleno = vertical horizontal en px):

| Elemento | Fondo / texto | Borde | Radio | Relleno y medidas |
|---|---|---|---|---|
| Cualquier control | `bgDark` / `fg` | — | — | — |
| Aviso emergente | `bgLight` / `fg` | 1 `muted` | 0 | 4 |
| Campo de texto, editor, número, desplegable | `bg` / `fg`; selección `selection`/`fg` | 1 `muted`; con foco `accent` (no el editor multilínea) | R | 4 7 |
| Flecha del desplegable | — | sin borde | — | 18 de ancho |
| Lista del desplegable | `bgLight`, selección `selection` | 1 `muted` | 0 | — |
| Botón | `bgLight`; encima `hover`; pulsado `selection` | 1 transparente | RS | 4 8 |
| Botón de herramienta | transparente; encima `hover`; pulsado o marcado `selection` | 1 transparente | RS | 4 8; sin indicador de menú |
| Botón principal o por defecto | `accent` / `accentText`, negrita | 1 transparente | RS | 4 8 |
| Botón del logo | transparente, negrita; encima o pulsado `hover` | 1 transparente | RS | 2 8 2 4 (arriba, dcha., abajo, izda.) |
| Miga de ruta | la actual: transparente / `accent`, negrita | 1 transparente | RS | 3 5 |
| Vista de archivos | `bg`; alternas `alt` | ninguno, sin marco de foco | — | — |
| Fila o elemento | encima `hovA`; seleccionado `selA`/`fg`; ventana inactiva `selI` | — | RS | 1 |
| Cabecera de columnas | `bg` / `fgDim` | 1 `muted` solo abajo | 0 | 4 6 |
| Pestaña | `bgLight` / `fgDim`; encima (no actual) `hover`/`fg`; actual `accent`/`accentText` en negrita | — | R | 5 12; margen 4 2 (la primera 6 a la izquierda); ancho mínimo 70 |
| × de la pestaña | transparente / `accentText` negrita; encima color `bgDark` | — | — | 0 |
| Barra de desplazamiento | transparente; tirador `muted` | — | 1 | 6 de grosor, margen 1, tirador mín. 28, sin flechas |
| Menú | `bgLight` | 1 `muted` | 0 | 4 |
| Opción de menú | seleccionada `selection` | — | RS | 5 22 5 10; icono con 6 a la izquierda |
| Separador de menú | `muted` | — | — | 1 de alto, margen 4 6 |
| Texto secundario / título de sección | `fgDim` / `fgDim` negrita | — | — | — |
| Panel en vista dividida | `bg` | 2 `muted`; activo 2 `accent` | R | — |
| Título del panel | `bg`; en el activo, texto `accent` | — | — | — |
| Barra de ruta | `bg` | 1 `muted` | R | campo interior sin borde, 2 4 |
| Grupo de botones («Iconos juntos») | `bg`; botones sin borde ni radio | 1 `muted` | R | — |
| Cabecera y fila de pestañas | `bgDark` | 1 `muted` solo abajo | — | — |
| Trabajos en curso y barra de estado | `bgDark`; estado con texto `fgDim` | 1 `muted` solo arriba | — | — |
| Casilla | `bg`; marcada `accent` con borde `accent` | 1 `muted` | 2 | 14×14 |
| Barra de progreso | `bg`; avance `accent` | — | 1 | 6 de alto |
| Pestaña de página (Ajustes) | `bgLight`; encima `hover`; abierta `accent`/`accentText` negrita | 1 transparente | R | 7 14 |
| Botón «Cerrar» (contorno) | transparente / `accent` negrita; encima `selA` | 1 `accent` | R | 7 28 |
| Regla horizontal | `muted` | — | — | 1 de alto |

- **THM-28** `[C]` Los desplegables con muchas opciones se abren como lista de pocas filas (10) con barra de desplazamiento, nunca como una superficie más alta que la pantalla (los 20+ temas de iconos no se podían recorrer en Wayland; hay prueba con 25 filas).
- **THM-29** `[C]` `look/moduleGap` = 0 (juntos): bandas de borde a borde sin separación; línea de 1 px `muted` entre ellas; separador arrastrable de 5 px entre barra lateral/contenido y contenido/terminal, con la línea pintada pegada al contenido. Vista dividida: 6 px alrededor de los dos paneles y 8 entre ellos.
- **THM-30** `[C]` `look/moduleGap` = 1 (tarjetas): cabecera, fila de pestañas, trabajos, terminal, barra lateral y panel pasan a fondo `bg`, borde 1 `muted`, radio R; barra de ruta y grupos de botones a fondo `bgDark`; barra de estado sin línea superior. Márgenes de la ventana 6, 6, 6 y 2 abajo; separación 6; separadores de 6 px sin línea; los paneles divididos conservan sus 2 px. Márgenes interiores: barra lateral 4 por lado (con «juntos»: 6, 2, 4, 0 en izquierda, arriba, derecha, abajo), terminal 3 (juntos: 0).
- **THM-31** `[C]` Los cambios de acento, redondez, separación, fuente e iconos se ven al momento en todas las ventanas, también mientras se arrastra el deslizador. Solo se reaplica el estilo si el texto resultante cambió.
- **THM-32** `[C]` Los botones de los diálogos no llevan iconos y siguen el orden de GNOME: Cancelar a la izquierda, acción a la derecha.
- **THM-33** `[C]` Flechas del árbol: un ángulo de trazo 1,5 px, puntas redondas, 3,5 px de semilado, color de texto al 60 % (100 % con el ratón encima); apunta a la derecha si está cerrado y abajo si está abierto. Sin líneas guía; nada en elementos sin hijos.

**Windows:** todo aplica, salvo THM-32: allí la acción va primero y Cancelar a la derecha.

### Iconos: estilos y búsqueda

- **ICO-01** `[C]` `look/iconStyle`: 0 tema de iconos del sistema; 1 glifos de Nerd Font coloreados con la paleta; 2 líneas, como Files (Folio). Con 2, la vista de iconos se dibuja en mosaicos.
- **ICO-02** `[L]` Tema activo: `look/iconTheme`; si está vacío, `icon-theme` de gsettings; si no, `Settings/gtk-icon-theme-name` de `~/.config/gtk-3.0/settings.ini`; si no, `Adwaita`. Tema de respaldo: `hicolor`. Si no hay otra ruta de respaldo, también `/usr/share/pixmaps`.
- **ICO-03** `[L]` Carpetas de temas, en este orden: `~/.icons` (si existe), las `icons` de `$DATA`, las incluidas con Luna (ICO-05) y los recursos internos. Un tema instalado en el sistema gana al incluido del mismo nombre.
- **ICO-04** `[L]` Temas elegibles: subcarpetas con `index.theme` que tenga una línea que empiece por `Directories=` (así se descartan los temas solo de cursor; Yaru trae cursores y antes se tomaba por uno). Se excluyen `default` y `hicolor`; sin repetidos; orden alfabético sin distinguir mayúsculas.
- **ICO-05** `[L]` Carpetas propias: `<carpeta del ejecutable>/../share/luna/icons` y `luna/icons` de cada `$DATA`; en compilaciones de desarrollo, si no hay ninguna, `data/icons` del código.
- **ICO-06** `[C]` Iconos incluidos: Yaru 27.04.0, 20 temas (`Yaru`, `-dark` y las variantes `blue`, `magenta`, `olive`, `prussiangreen`, `purple`, `red`, `sage`, `wartybrown`, `yellow`, cada una clara y `-dark`), ~26 MB, CC BY-SA 4.0. Un tema se marca «%1 (incluido en Luna)» solo si no está también en el sistema. Solo los usa Luna, no cambian el tema del escritorio.
- **ICO-07** `[L]` Se respeta la herencia (`Inherits=`): lo que una variante no dibuja lo pone el tema base.
- **ICO-08** `[C]` Los iconos dibujados se guardan por (tamaño, escala de pantalla, estado); se borran al cambiar color, redondez 0↔>0 o estilo. Los botones ya creados cambian de estilo sin reconstruirse (prueba).
- **ICO-09** `[C]` Icono desactivado: el mismo con alfa 110/255.
- **ICO-10** `[C]` Emblema «sin permiso de lectura» sobre cualquier icono: disco `red` de diámetro max(7, 42 % del alto), en la esquina inferior derecha, borde `bg` de max(1, 9 %) del diámetro y una X `bg` de trazo max(1,2, 14 %), a 31 % del borde, puntas redondas. Se aplica a carpetas y archivos que no se pueden leer.
- **ICO-11** `[C]` En los estilos 1 y 2, un archivo `text/*` con permiso de ejecución del dueño usa el icono de `application/x-shellscript`. En el estilo 0, no.
- **ICO-12** `[L]` Icono de una aplicación: ruta absoluta → ese fichero; nombre → el del tema; vacío o no encontrado → `application-x-executable`.
- **ICO-13** `[C]` El icono de Luna (ventana, botón del logo y «Acerca de») es `luna` del tema y, si falta, el `luna.svg` interno.

**Windows:** estilo 0 → iconos del Explorador (`SHGetFileInfo`/`IShellItemImageFactory`) o, por defecto, los Yaru incluidos. Los temas se buscan solo en la carpeta de Luna; gsettings y GTK no aplican. ICO-11 se decide por extensión (`.exe`, `.bat`, `.cmd`, `.ps1`).

### Iconos de línea (estilo 2)

- **ICO-14** `[C]` Los trazos **se reutilizan de `src/lineicons.cpp`** (datos de trazo SVG en una caja 24×24, sin relleno). Muchos son de Folio (MIT, © 2026 David Heinemeier Hansson): hay que conservar el aviso completo de la licencia.
- **ICO-15** `[C]` Nombres con trazo, con sus alias: `documents`, `downloads`, `pictures`=`image`, `music`, `videos`, `archive`, `disc`, `code`=`projects`, `spreadsheet`, `presentation`, `font`, `database`, `package`, `executable`, `recent`, `trash`, `drive`=`disk`=`root`, `eject`, `mount`, `desktop`=`peer`, `network`, `folder`=`bookmark-folder`, `back`, `forward`, `filter`, `icons`=`grid`, `list`=`menu`, `columns`, `sort`, `play`, `pause`, `open`, `audio`, `check`, `close`, `up`, `chevron`, `search`, `zoomin`, `zoomout`, `compact`, `details`, `tree`, `split`, `sidebar`, `refresh`, `newfolder`, `plus`=`newtab`=`add`=`bookmark-add`, `terminal`, `settings`, `edit`, `copy`, `cut`, `paste`, `info`, `lock`, `unlock`, `star`=`starred`, `restore`, `history`, `crumbs`, `hidden`, `cancel`, `phone`, `git`=`branch`, `home`, `trash-full`, `usb`, `bookmark`, `cloud`, `dropbox`, `games`, `books`, `work`, `templates`, `public`, `file`.
- **ICO-16** `[C]` Nombre desconocido: no tiene trazo (cadena vacía) y al dibujarlo sale la página en blanco (`file`). Ningún icono que pida la interfaz puede caer ahí (prueba).
- **ICO-17** `[C]` Grosor a `px` píxeles: limitar(px·0,068; 1,4; 3,2) px, es decir ·24/px en unidades de la caja.
- **ICO-18** `[C]` Si R > 0, las cajas llevan esquinas de 2 unidades (1 las pequeñas), extremos y uniones redondos; si R = 0, esquinas rectas, extremo cuadrado y unión en inglete.
- **ICO-19** `[C]` Colores: carpetas y lugares en `accent`; archivos en `fgDim`; barra lateral, barra superior y menús en `fg`; `bookmark-add` en `fgDim`. En los mosaicos, color por tipo: paquete y disco `yellow`; comprimido, presentación y base de datos `orange`; hoja de cálculo `green`; documento `blue`; código `cyan`; imagen y música `magenta`; vídeo y ejecutable `red`; resto `fgDim`.

### Iconos: tipo MIME → dibujo

- **ICO-20** `[C]` **Tipo («kind») de cada MIME** (estilo 2, mosaicos y agrupación por tipo). Se evalúa en este orden:

| Orden | Regla | Tipo |
|---|---|---|
| 1 | `inode/directory` | `folder` |
| 2 | empieza por `image/` | `pictures` |
| 3 | empieza por `video/` | `videos` |
| 4 | empieza por `audio/` | `music` |
| 5 | empieza por `font/` o contiene `font` | `font` |
| 6 | lista exacta (abajo) | el suyo |
| 7 | empieza por `text/x-` o `text/rust`, o contiene `script` o `source` | `code` |
| 8 | empieza por `text/` | `documents` |
| 9 | lo demás | `file` |

  Listas exactas (sin prefijo = `application/`):
  - `documents`: `pdf`, `msword`, `vnd.ms-word`, `rtf`, `text/rtf`, `epub+zip`, `vnd.apple.pages`, `x-abiword`, `x-fictionbook+xml`, `vnd.oasis.opendocument.text`, `vnd.openxmlformats-officedocument.wordprocessingml.document`, `text/markdown`, `text/x-log`, `text/x-readme`, `text/x-rst`, `text/x-authors`, `text/x-changelog`, `text/x-copying`.
  - `spreadsheet`: `text/csv`, `text/tab-separated-values`, `vnd.ms-excel`, `vnd.apple.numbers`, `x-gnumeric`, `vnd.oasis.opendocument.spreadsheet`, `vnd.openxmlformats-officedocument.spreadsheetml.sheet`.
  - `presentation`: `vnd.ms-powerpoint`, `vnd.apple.keynote`, `vnd.oasis.opendocument.presentation`, `vnd.openxmlformats-officedocument.presentationml.presentation`.
  - `database`: `vnd.sqlite3`, `x-sqlite3`, `x-sqlite2`, `vnd.ms-access`, `x-msaccess`, `x-dbf`, `x-lmdb`.
  - `package`: `x-rpm`, `vnd.debian.binary-package`, `x-alpm-package`, `vnd.appimage`, `vnd.flatpak`, `vnd.flatpak.ref`, `vnd.flatpak.repo`, `x-msi`, `vnd.snap`.
  - `disc`: `x-iso9660-image`, `x-cd-image`, `vnd.efi.img`, `vnd.efi.iso`, `x-apple-diskimage`, `x-qemu-disk`, `x-vmdk-disk`, `x-vhdx-disk`, `x-vhd-disk`, `x-nrg`, `x-cue`, `x-raw-disk-image`.
  - `archive`: `zip`, `x-tar`, `gzip`, `x-xz`, `x-bzip2`, `zstd`, `x-lz4`, `x-lzip`, `x-lzma`, `x-7z-compressed`, `vnd.rar`, `x-rar`, `x-cpio`, `x-compressed-tar`, `x-xz-compressed-tar`, `x-zstd-compressed-tar`, `x-bzip2-compressed-tar`, `x-bzip-compressed-tar`, `java-archive`.
  - `executable`: `x-executable`, `x-pie-executable`, `x-sharedlib`, `x-msdownload`, `x-dosexec`, `x-mach-binary`, `x-object`, `x-shellscript`, `x-desktop`.
  - `code`: `json`, `javascript`, `xml`, `x-yaml`, `toml`, `text/html`, `text/css`, `text/javascript`, `x-php`, `sql`.

- **ICO-21** `[O]` **Estilo 1**, glifo (código Unicode) y color de la paleta. Primero coincidencia exacta:

| MIME | Glifo | Color |
|---|---|---|
| `inode/directory` | F07B | accent |
| `application/pdf` | F1C1 | red |
| `zip`, `x-tar`, `x-7z-compressed`, `x-rar`, `vnd.rar`, `gzip`, `x-compressed-tar`, `x-xz-compressed-tar`, `x-zstd-compressed-tar`, `x-bzip2` | F1C6 | yellow |
| `x-shellscript` | F120 | green |
| `x-executable`, `vnd.appimage` | F013 | green |
| `x-sharedlib` | F013 | fgDim |
| `x-iso9660-image`, `x-cd-image` | F0A0 | yellow |
| `json` | E60B | yellow |
| `application/javascript`, `text/javascript` | E74E | yellow |
| `text/x-python`, `text/x-python3` | E606 | blue |
| `text/x-csrc` / `text/x-chdr` | E61E | blue / magenta |
| `text/x-c++src` / `text/x-c++hdr` | E61D | blue / magenta |
| `text/rust`, `text/x-rust` | E7A8 | orange |
| `text/html` | E736 | orange |
| `text/css` | E749 | blue |
| `text/markdown` | E73E | fg |
| `text/x-lua` | E620 | blue |
| `text/x-go` | E626 | cyan |
| `text/x-java` | E738 | red |
| `x-desktop` | F135 | accent |
| `text/x-makefile` | F085 | fgDim |
| ODT, DOCX, `msword` | F1C2 | blue |
| ODS, XLSX, `vnd.ms-excel`, `text/csv` | F1C3 | green |
| ODP, PPTX, `vnd.ms-powerpoint` | F1C4 | orange |
| `inode/symlink` | F0C1 | red |
| `x-bittorrent` | F019 | cyan |
| `vnd.flatpak.ref` | F187 | accent |

  Si no, en este orden: `image/*` F1C5 magenta; `video/*` F1C8 orange; `audio/*` F1C7 cyan; `font/*` o contiene `font` F031 fg; `text/*` o contiene `xml`, `yaml` o `toml` F0F6 fg; resto F016 fgDim. El glifo ocupa el 82 % del alto (mín. 6 px), centrado.
- **ICO-22** `[L]` **Estilo 0**: primer icono que exista de: el MIME con `/` cambiada por `-`; icono y después icono genérico que da la base shared-mime-info; `text-x-generic`; `unknown`. Carpetas: `folder`.

**Windows:** deducir el MIME de la extensión con una tabla propia (shared-mime-info no existe) para que ICO-20 siga igual; conviene añadir `x-ms-dos-executable`/`.exe`/`.msi` a sus tipos.

### Iconos de lugares, barra lateral y botones

- **ICO-23** `[C]` Las carpetas especiales llevan icono propio en las vistas, solo por **ruta exacta**: personal, Escritorio, Documentos, Descargas, Música, Imágenes y Vídeos (según XDG; se ignoran las que apunten a la carpeta personal), `~/Projects`, `~/Dropbox` y `~/.local/share/Trash/files`. Las demás, el icono de carpeta normal.
- **ICO-24** `[L]` Iconos de lugar (vistas, barra de ruta y menús). Estilo 0: primer nombre que exista, o el último de la lista. Estilo 1: glifo en `accent`. Estilo 2: trazo del mismo nombre o `folder`.

| Clase | Nombres del tema (estilo 0) | Glifo (estilo 1) |
|---|---|---|
| home | user-home, folder-home, go-home | F015 |
| desktop | user-desktop, folder-desktop | F108 |
| documents | folder-documents | F15C |
| downloads | folder-download, folder-downloads | F019 |
| music | folder-music | F001 |
| pictures | folder-pictures, folder-images | F03E |
| videos | folder-videos, folder-video | F03D |
| trash / trash-full | user-trash, trash-empty / user-trash-full, user-trash | F1F8 |
| drive / root | drive-harddisk, drive-harddisk-system / al revés | F0A0 |
| usb | drive-removable-media-usb, drive-removable-media, media-removable | F287 |
| bookmark | folder | F07B |
| projects | folder-development, folder-code, folder-projects, folder | F121 |
| dropbox | folder-dropbox, dropbox, folder | F16B |
| network | network-workgroup, folder-remote | F0E8 |
| recent | document-open-recent, folder-recent | F017 |
| starred | starred, emblem-favorite, folder | F005 (amarillo) |
| bookmark-add | siempre glifo, también en el estilo 0 | F067 (fgDim) |
| otra | folder | F07B |

- **ICO-25** `[L]` Iconos de la barra lateral (estilos 0 y 1): el primer icono `-symbolic` que exista, **teñido entero con `fg`**; si ninguno existe, el glifo Material en `fg`. Con el estilo 2, el trazo en `fg`.

| Clase | Nombres `-symbolic` | Glifo |
|---|---|---|
| home | user-home | F02DC |
| downloads | folder-download | F01DA |
| documents | folder-documents | F0219 |
| music | folder-music | F075A |
| pictures | folder-pictures | F02E9 |
| videos | folder-videos | F0567 |
| desktop | user-desktop | F01C4 |
| templates | folder-templates | F0224 |
| public | folder-publicshare | F0496 |
| dropbox | folder-dropbox, dropbox | F01E3 |
| cloud | folder-cloud, folder-remote | F015F |
| code | folder-code, applications-development | F0169 |
| games | folder-games, applications-games | F02B4 |
| books | folder-books, accessories-dictionary | F00BA |
| work | folder-work | F00D6 |
| folder y desconocidas | folder | F024B |
| trash | user-trash | F0A7A |
| trash-full | user-trash-full, user-trash | F0A7A |
| drive | drive-harddisk | F02CA |
| usb | drive-removable-media, media-removable | F0553 |
| phone | phone, phone-apple-iphone | F011C |
| network | network-server, folder-remote | F048D |
| add | list-add | F0415 |
| recent | document-open-recent, history | F02DA |
| starred | starred, non-starred | F04CE |

- **ICO-26** `[C]` Clase de un marcador: carpeta personal → `home`; `/` → `drive`; carpetas XDG por ruta exacta; si no, por el **nombre de la carpeta en minúsculas**: `dropbox`→dropbox; `nextcloud`, `onedrive`, `google drive`, `mega`, `drive`→cloud; `proyectos`, `projects`, `code`, `src`, `dev`, `git`, `repos`→code; `juegos`, `games`, `roms`→games; `libros`, `books`→books; `trabajo`, `work`→work; `descargas`, `downloads`→downloads; `documentos`, `documents`→documents; `música`, `musica`, `music`→music; `imágenes`, `imagenes`, `pictures`, `fotos`, `photos`→pictures; `vídeos`, `videos`→videos; `escritorio`, `desktop`→desktop; `plantillas`, `templates`→templates; `público`, `publico`, `public`→public; resto `folder`.
- **ICO-27** `[C]` Botones y menús: con los estilos 0 y 1, glifo Nerd Font en `fg`; con el 2, el trazo del mismo nombre. Glifos: back F053, forward F054, up F077, search F002, menu F0C9, icons F00A, compact F0CA, list F03A, details F0CE, tree F1BB, columns F0DB, split F2D2, sidebar F2D0, sort F0DC, refresh F021, close F00D, eject F052, newfolder F07B, newtab F067, terminal F120, settings F013, edit F040, copy F0C5, cut F0C4, paste F0EA, trash F1F8, info F05A, open F07C, lock F023, star F005, restore F0E2, network F0E8, crumbs F0C1, chevron F078, hidden F070, zoomin F00E, zoomout F010, cancel F05E, play F04B, disk F0A0, image F03E, phone F10B, git F1D3, archive F187, history F1DA, plus F067, check F00C, unlock F09C, branch F126, pause F04C; desconocido F128.

**Windows:** para ICO-25 e ICO-27 usar siempre los trazos de ICO-15 (no dependen de temas ni fuentes). Carpetas especiales con `SHGetKnownFolderPath`.

### Barra lateral: contenido

- **SID-01** `[C]` Secciones en este orden: **Lugares**, **Marcadores**, **Etiquetas**, **Dispositivos**, **Red**. Las cabeceras se pintan en mayúsculas, negrita, 85 % del tamaño y `fgDim`; no se pliegan ni se seleccionan.
- **SID-02** `[C]` Lugares (si `sidebar/places`): Carpeta personal; Escritorio, Documentos, Descargas, Música, Imágenes, Vídeos (solo si la carpeta XDG existe y no es la personal); Recientes (`recent:///`); Destacados (`starred:///`); Papelera (`~/.local/share/Trash/files`), con icono de llena si tiene cualquier elemento, ocultos incluidos. El estado de la papelera se lee al reconstruir la barra.
- **SID-03** `[L]` Marcadores (si `sidebar/bookmarks`): fichero `~/.config/gtk-3.0/bookmarks`, compartido con Nautilus. Una línea por marcador: `URI[ etiqueta]` (el primer espacio separa). Se ignoran las líneas sin `://`. `file://` se decodifica a ruta; los demás esquemas se guardan como URI.
- **SID-04** `[C]` Nombre mostrado: la etiqueta o, si no hay, el nombre de la carpeta; en los remotos, servidor + ruta. Se omiten los marcadores cuya ruta ya esté en Lugares (siguen en el fichero). Si la carpeta no existe, el nombre va en `fgDim`.
- **SID-05** `[L]` Al escribir se regenera el fichero entero: URI codificada y, si hay etiqueta, espacio + etiqueta. Se crea la carpeta si falta. Si no se puede abrir, no pasa nada ni se avisa.
- **SID-06** `[C]` Añadir (Ctrl+D, menú o soltar): al final; si la ruta ya está, nada. Ctrl+D no hace nada en lugares virtuales ni como administrador.
- **SID-07** `[C]` Etiquetas: solo si Lugares está activo y hay algo etiquetado. Un elemento por color **en uso**, en orden Rojo, Naranja, Amarillo, Verde, Azul, Morado, Gris; ruta `tag:///0`…`tag:///6`; icono: punto de su color al 60 % del tamaño. La barra se rehace solo cuando aparece o desaparece un color.
- **SID-08** `[L]` Dispositivos (si `sidebar/devices`). Primero «Sistema de archivos» (`/`), con barra de uso y sin expulsar. Después los volúmenes montados bajo `/run/media/`, `/media/` o `/mnt/` que estén listos: etiqueta del volumen o nombre de la carpeta, barra de uso y botón de expulsar. Aviso: «%1 libres de %2» y, en la segunda línea, el dispositivo; tamaños en GB decimales (÷10⁹) con un decimal y punto.
- **SID-09** `[L]` Particiones conectadas sin montar: `lsblk -J -b -o PATH,LABEL,SIZE,MOUNTPOINT,FSTYPE,HOTPLUG,RM,TYPE` **en segundo plano** (para no frenar el arranque), cortado a los 3 s. Se recorren los hijos antes que el padre y se muestra lo que tenga `hotplug` o `rm`, `fstype` no vacío, `mountpoint` nulo, `type` `part` o `disk` y no figure ya montado. Nombre: etiqueta o «Volumen de %1 GB»; aviso «%1 · sin montar (clic para montar)». Si la barra se rehízo mientras tanto, el resultado se tira.
- **SID-10** `[C]` Uso = 1 − disponible para el usuario / total. Barra de 3 px de alto y radio 1,5, fondo `muted`, relleno `accent` (`red` si > 0,9), alineada con el texto (icono + 16 px) y hasta 36 px del borde derecho; la fila crece 6 px.
- **SID-11** `[C]` Red (**siempre visible**, sin casilla): servidores conectados (con expulsar; aviso = URI), servidores descubiertos que no estén ya conectados y, siempre al final, «Conectar a un servidor».
- **SID-12** `[L]` Descubiertos: icono de teléfono y aviso «Luna Android en %1 (SFTP)» si se anuncian con `luna=1`; si no, icono de red y la URI. Se comparan con los conectados buscando su dirección dentro de la URI montada. Al cambiar la lista solo se rehace ese tramo.

**Windows:** marcadores en un fichero propio de Luna (o «Acceso rápido» mediante el Shell); dispositivos con `GetLogicalDrives`, `GetVolumeInformation` y `GetDiskFreeSpaceEx`, avisos de conexión con `WM_DEVICECHANGE`; los volúmenes se montan solos, así que SID-09 no aplica. Papelera: carpeta virtual del Shell (`SHQueryRecycleBin`).

### Barra lateral: aspecto y tamaño

- **SID-13** `[C]` Fondo `bgDark`, sin marco, sin sangría, sin foco de teclado. Ancho mínimo 120 px, máximo 300.
- **SID-14** `[C]` Alto de fila = max(alto del texto, icono + {4 compacto, 10 normal, 16 amplio}); cabecera = su alto + 4 + 3 × espaciado (0, 1, 2).
- **SID-15** `[C]` Texto: `sidebar/fontPt` si > 0; si no, el del sistema menos 1 pt, mínimo 7.
- **SID-16** `[C]` Ancho automático = línea más ancha (cabeceras: texto + 10; con expulsar: + min(18, icono+2) + 14) + 8, entre 120 y 300; en ventanas de menos de 720 px, como mucho la mitad de la ventana. Se recalcula al cambiar fuente o iconos **hasta que el usuario arrastre el separador**. El ancho no se guarda entre sesiones.
- **SID-17** `[C]` Posición según `sidebar/right`; cambia en vivo.
- **SID-18** `[C]` Ventana estrecha = ancho < 720 px. Por defecto la barra se ve igual. Con `sidebar/autoHide` se oculta, y F9 o el botón de abajo la muestran **solo de momento**, sin tocar `sidebar/visible`; al volver a ≥ 720 se olvida. Desactivar la opción estando estrecha la devuelve al instante (prueba). El contenido completo debe caber en 636 px de ancho.
- **SID-19** `[C]` Fuera de ese caso, F9 y el botón cambian `sidebar/visible`.
- **SID-20** `[C]` Se marca el primer elemento cuya ruta coincide exactamente con la carpeta del panel activo; si ninguno, no hay marca.

### Barra lateral: acciones

- **SID-21** `[C]` Clic: abre en el panel activo y le da el foco. En un elemento remoto sin ruta local, conecta con su URI; en «Conectar a un servidor», abre el diálogo.
- **SID-22** `[L]` Clic en un volumen sin montar: `udisksctl mount -b DISP --no-user-interaction`; al terminar, `findmnt -n -o TARGET --source DISP` (máx. 2 s, primera línea), se rehace la barra y se abre el punto de montaje. Si falla, no se abre nada ni se avisa.
- **SID-23** `[C]` Clic central: abre en pestaña nueva cualquier elemento con ruta (no depende de `behavior/middleClickNewTab`).
- **SID-24** `[L]` Botón de expulsar (últimos 34 px de la fila): `udisksctl unmount -b DISP --no-user-interaction`; si sale con 0, `udisksctl power-off -b DISP --no-user-interaction` desatendido y el panel va a la carpeta personal. Se rehace la barra siempre. En un servidor: se desconecta y se va a la carpeta personal.
- **SID-25** `[C]` Menú contextual. Sobre un elemento (no cabecera), en orden:

| Entrada | Condición |
|---|---|
| Abrir · Abrir en pestaña nueva · Abrir en el otro panel | tiene ruta local o virtual |
| — separador — Renombrar marcador… · Quitar marcador | es un marcador |
| — separador — Desconectar · Añadir a marcadores | servidor conectado |
| — separador — Expulsar | volumen extraíble montado |
| — separador — Vaciar papelera | es la Papelera |
| — separador — Mostrar lugares ☑ · Mostrar marcadores ☑ · Mostrar dispositivos ☑ | **siempre**, también sobre cabeceras y en el vacío |

- **SID-26** `[C]` «Renombrar marcador»: pide «Nombre:» con el actual. Se recortan espacios; si queda vacío o igual al nombre de la carpeta, se quita la etiqueta. Cancelar no cambia nada. «Quitar marcador» no pide confirmación ni se puede deshacer.
- **SID-27** `[C]` «Abrir en el otro panel» activa la vista dividida si no lo estaba.
- **SID-28** `[C]` «Expulsar» del menú hace lo mismo que el botón, pero no cambia de carpeta. «Añadir a marcadores» guarda la URI.
- **SID-29** `[C]` **Soltar archivos:** en la cabecera Marcadores, la cabecera Red o el vacío → añade como marcador cada **carpeta** local (los archivos se ignoran). En un elemento con ruta → SID-30. En las otras cabeceras, volúmenes sin montar o marcadores remotos → nada.
- **SID-30** `[C]` Según el destino: Recientes → nada; Destacados → los destaca; etiqueta → pone ese color; Papelera → a la papelera; carpeta → **copia** si se pulsa Ctrl o si el primer archivo está en otro disco, si no **mueve**. Archivos abiertos como administrador: solo a carpetas; nunca a Destacados, etiquetas ni Papelera.
- **SID-31** `[C]` **Reordenar marcadores** arrastrándolos: el movido queda justo **antes** del marcador sobre el que se suelta; en cualquier otro sitio, el último. Solo los marcadores locales se pueden arrastrar con efecto.
- **SID-32** `[L]` Se rehace la barra 400 ms después del último cambio en `/run/media/$USER`, `/media`, `/dev/disk/by-uuid` (los que existan al arrancar) o el fichero de marcadores (se vuelve a vigilar cuando otro programa lo reemplaza). También tras cada operación de archivos, al montar o desconectar servidores, al cambiar el tema, la fuente o los iconos y al cambiar las casillas de secciones; no con otros ajustes, porque mira todos los montajes y lanza lsblk.
- **SID-33** `[C]` Al cerrar la ventana se desconectan y matan los procesos hijos de la barra antes de destruirla (espera máx. 1 s cada uno). Por qué: cerrar durante un lsblk hacía fallar el programa.

**Windows:** SID-22 no aplica. SID-24 → expulsión segura con `CM_Request_Device_Eject` (o `IOCTL_STORAGE_EJECT_MEDIA`); mostrar el motivo si está en uso. SID-32 → `WM_DEVICECHANGE` y vigilancia del fichero propio.

### Ajustes: fichero y reglas

- **SET-01** `[L]` Fichero `$CFG/luna/luna.conf`, INI en UTF-8: `[grupo]` y `clave=valor`. Lógicos `true`/`false`; lista = elementos separados por `, `, entre comillas dobles si contienen `;`, `,`, `=` o comillas; lista de un elemento = texto simple; lista vacía = `@Invalid()`; `\` y `"` se escapan con `\`. La versión nueva debe leer el fichero existente.
- **SET-02** `[C]` Todo cambio se aplica al momento en todas las ventanas. Se escribe **500 ms** después del primer cambio pendiente (no se reinicia la espera), y también al salir si quedaba algo. Por qué: el zoom con la rueda cambia ajustes muchas veces por segundo.
- **SET-03** `[C]` Al guardar se escriben **todas** las claves gestionadas, también las que están por defecto, sin tocar las desconocidas. Cerrar una ventana guarda siempre, con las pestañas y la división de esa ventana.
- **SET-04** `[C]` Clave ausente → valor por defecto. Los límites de la tabla se aplican al leer.

### Ajustes: tabla completa de claves

| Grupo/clave | Tipo | Defecto | Valores | Efecto |
|---|---|---|---|---|
| `view/mode` | entero | 0 | 0 iconos, 1 compacta, 2 lista, 3 detallada, 4 árbol, 5 columnas | Vista de los paneles nuevos; cambia con Ctrl+1…6 |
| `view/iconZoom` | entero | 2 | 0–5 → 32, 48, 64, 96, 128, 192 px (limitado al usarlo) | Tamaño en la vista de iconos |
| `view/listZoom` | entero | 1 | 0–3 → 16, 22, 32, 48 px (limitado al usarlo) | Tamaño en las demás vistas |
| `view/showHidden` | lógico | false | | Mostrar ocultos (Ctrl+H) |
| `view/foldersFirst` | lógico | true | | Carpetas antes que archivos |
| `view/sortColumn` | entero | 0 | 0 nombre, 1 tamaño, 2 tipo, 3 modificación, 4 permisos, 5 propietario | Orden |
| `view/sortDescending` | lógico | false | | Orden inverso |
| `view/dateFormat` | entero | 0 | 0 relativas, 1 fecha y hora local, 2 ISO | Formato de fechas |
| `view/sizeIEC` | lógico | false | | true = KiB/MiB (1024), false = kB/MB (1000) |
| `view/showItemCounts` | lógico | true | | Nº de elementos en la columna de tamaño de las carpetas |
| `view/groupBy` | entero | 0 | 0–2, limitado: sin agrupar, tipo, fecha | Solo en la vista de iconos |
| `view/pathbarText` | lógico | false | | false migas, true texto editable |
| `look/iconStyle` | entero | 0 | 0 tema, 1 glifos, 2 líneas | ICO-01 |
| `look/iconTheme` | texto | vacío | nombre de tema; vacío = sistema | ICO-02 |
| `look/uiFont` | entero | 0 | 0 sistema, 1 Omarchy | THM-17, THM-21 |
| `look/omarchyColors` | lógico | true | | **Sin efecto** (se lee y se escribe, nada lo usa) |
| `look/accent` | texto | vacío | `#rrggbb`; vacío o inválido = el del tema | Color de acento |
| `look/cornerRadius` | entero | 6 | 0–16, limitado | R de THM-26 |
| `look/moduleGap` | entero | 0 | 0–1, limitado | THM-29, THM-30 |
| `look/viewFontPt` | decimal | 0 | 0 = sistema; puntos | Texto de las vistas |
| `look/language` | texto | vacío | código disponible (`es`, `en_US`); vacío o desconocido = sistema | Se aplica al reiniciar |
| `sidebar/right` | lógico | true | | Lado de la barra |
| `sidebar/visible` | lógico | true | | Mostrarla (F9) |
| `sidebar/autoHide` | lógico | false | | SID-18 |
| `sidebar/places` | lógico | true | | Sección Lugares (y Etiquetas) |
| `sidebar/bookmarks` | lógico | true | | Sección Marcadores |
| `sidebar/devices` | lógico | true | | Sección Dispositivos |
| `sidebar/iconSize` | entero | 16 | px; la interfaz ofrece 12, 14, 16, 18, 20, 24, 32 | SID-14 |
| `sidebar/fontPt` | decimal | 0 | 0 = automático | SID-15 |
| `sidebar/spacing` | entero | 1 | 0 compacto, 1 normal, 2 amplio | SID-14 |
| `behavior/singleClick` | lógico | false | | Abrir con un clic |
| `behavior/confirmTrash` | lógico | false | | Preguntar antes de la papelera |
| `behavior/confirmDelete` | lógico | true | | Preguntar antes de eliminar (como administrador se pregunta siempre) |
| `behavior/middleClickNewTab` | lógico | true | | Clic central en carpetas de las vistas |
| `behavior/smoothScroll` | lógico | true | | Animar la rueda del ratón |
| `behavior/wheelSpeed` | entero | 100 | 25–500 %, limitado | Velocidad de la rueda |
| `behavior/touchSpeed` | entero | 250 | 25–500 %, limitado | Velocidad del touchpad |
| `behavior/restoreSession` | lógico | true | | Reabrir `session/*` si se arranca sin rutas |
| `behavior/typeToSearch` | lógico | true | | true filtra, false salta al nombre |
| `behavior/searchRecursive` | lógico | false | | «Subcarpetas» marcado al buscar |
| `behavior/executableText` | entero | 0 | 0 preguntar, 1 abrir como texto, 2 ejecutar | Programas y scripts |
| `behavior/trashDays` | entero | 0 | 0–3650, limitado; 0 = nunca | Elimina de la papelera lo más viejo: a los 20 s de arrancar, cada 6 h y al cambiar el valor |
| `behavior/previewAudio` | lógico | true | | Sonar 30 s en la vista previa |
| `thumbs/enabled` | lógico | true | | Miniaturas |
| `thumbs/maxMB` | entero | 50 | la interfaz, 1–2000 (MiB) | Tope para imágenes, PDF y Office |
| `thumbs/videos` | lógico | true | | Vídeos y carátulas de música |
| `thumbs/pdf` | lógico | true | | PDF **y documentos de Office** |
| `thumbs/books` | lógico | true | | EPUB, cómics y tipos de letra |
| `toolbar/style` | entero | 0 | 0 solo iconos, 1 iconos y texto, 2 juntos | Cabecera; el texto se oculta con < 720 px |
| `toolbar/iconSize` | entero | 1 | 0–2 → 16, 20, 24 px | Botones de alto icono + 16 |
| `toolbar/layout` | lista | `menu, \|, back, forward, up, \|, path, \|, search` | SET-06 | Orden de la cabecera |
| `toolbar/logoFirst` | lógico | — | se escribe siempre `true` | Marca de migración, SET-09 |
| `toolbar/forward`, `toolbar/up`, `toolbar/search` | lógico | true | | Solo para migrar, SET-08; se siguen escribiendo |
| `terminal/command` | texto | `xdg-terminal-exec` | orden | Terminal aparte (Mayús+F4) |
| `terminal/height` | entero | 200 | px; al usarla ≥ 80 y ≤ alto − 120 | Terminal integrado |
| `terminal/clickInserts` | lógico | true | | Un clic en un archivo escribe su nombre |
| `session/tabs` | lista | vacía | rutas | Carpeta del primer panel de cada pestaña; las de administrador se guardan como ruta normal, para no pedir contraseña al arrancar |
| `session/split` | lógico | false | | Vista dividida al restaurar |

- **SET-05** `[C]` Claves que escriben otras partes **directamente**, al instante:

| Clave | Formato | Límite |
|---|---|---|
| `starred/paths` | lista de rutas, la última destacada primero | — |
| `tags/paths` | lista `color\|ruta` (color 0–6), la más reciente primero; se ignoran las entradas no válidas o repetidas | — |
| `recent/files` | lista `ms_desde_1970\|ruta`, la más reciente primero | 200 |
| `remote/recent` | lista de URI **sin contraseña**; al leer se limpian las antiguas que la tuvieran | 12 |
| `transfer/recent` | últimos destinos de Mover a/Copiar a (el menú enseña 5) | 8 |

- **SET-06** `[C]` Normalización de `toolbar/layout`. Elementos válidos: `back`, `forward`, `up`, `path`, `search`, `menu`; `|` separa grupos; `-x` oculta conservando el sitio. Pasos: descartar nombres desconocidos y repetidos (gana el primero); descartar `|` al principio y los seguidos; quitar el `-` a `path` y `menu`; añadir al final los que falten, ocultos salvo `path` y `menu`; quitar `|` finales.
- **SET-07** `[C]` Al guardar se borran restos: `behavior/scrollSpeed`, `toolbar/view`, `toolbar/split`, `toolbar/sidebar`.
- **SET-08** `[C]` Migración 1: si `toolbar/layout` está vacío y existe `toolbar/forward`, la disposición es `menu | back [-]forward [-]up | path | [-]search`, ocultando los que estuvieran en `false`.
- **SET-09** `[C]` Migración 2, una vez (si `toolbar/logoFirst` no es `true`): si la disposición normalizada es la antigua por defecto (`back forward up | path | search menu`), pasa a la nueva. Una disposición propia no se toca.

**Windows:** `%APPDATA%\Luna\luna.conf` con las mismas claves. `terminal/command` por defecto `wt.exe -d .`; `look/iconTheme` y `look/uiFont=1` no aplican. En los recientes, `|` no puede aparecer en rutas de Windows, así que el formato sirve.

### Ventana de Ajustes

- **SET-10** `[C]` Título «Ajustes de Luna», 900×640 px, modal. Se abre con Ctrl+, o desde el menú. Márgenes 22, 18, 22, 16 (izda., arriba, dcha., abajo), separación 12. De arriba abajo: «Ajustes» (13 pt, negrita), botones de página (separación 8, ancho reservado para la negrita), regla de 1 px, página y pie con «Se guarda al momento · Esc: cerrar» y el botón «Cerrar». No hay Aceptar ni Cancelar.
- **SET-11** `[C]` Páginas en orden: **Vista, Apariencia, Barra superior, Barra lateral, Comportamiento, Miniaturas, Terminal**. Se abre en Vista, salvo que se pida otra («Ordenar y agrupar botones…» abre Barra superior). Formularios con etiquetas a la derecha y 10 px entre filas.
- **SET-12** `[C]` **Vista:** «Vista predeterminada:» (Iconos, Compacta, Lista, Lista detallada, Árbol, Columnas) · «Tamaño de los iconos:» (32 px, 48 px, 64 px, 96 px, 128 px, 192 px) · «Tamaño en listas:» (Muy pequeño, Pequeño, Mediano, Grande) · «Ordenar por:» (Nombre, Tamaño, Tipo, Fecha de modificación, Permisos, Propietario) · ☐ «Orden descendente» · ☐ «Carpetas antes que archivos» · ☐ «Mostrar archivos ocultos» · «Fechas:» (Relativas (hoy, ayer…), Fecha y hora, ISO (2026-10-19 15:30)) · «Unidades de tamaño:» (Decimales (kB, MB, GB), Binarias (KiB, MiB, GiB)) · ☐ «Mostrar cuántos elementos tiene cada carpeta» · «Agrupar la vista de iconos:» (Sin agrupar, Por tipo, Por fecha de modificación).
- **SET-13** `[C]` **Apariencia**, en orden:
  1. «Idioma:» — «Del sistema (%1)» y cada idioma con su nombre propio. Si el idioma elegido no es el que está en uso aparece debajo «El idioma cambia al reiniciar Luna.» con el botón «Reiniciar ahora»; si coincide, la fila se oculta.
  2. «Estilo de iconos:» — Iconos del tema GTK · Glifos de Omarchy (Nerd Font, colores del tema) · Líneas, como Files de Omarchy.
  3. «Tipografía:» — Del sistema (*fuente* o «la de Qt») · La de Omarchy, como Files (*familia tamaño*).
  4. «Tema de iconos GTK:» — «Seguir al sistema (%1)» y los instalados («%1 (incluido en Luna)»).
  5. «Color de acento:» — botón con muestra de 16×16 y texto «Del tema (#rrggbb)» o «#rrggbb», que abre el selector «Color de acento»; a su lado «Usar el del tema», activo solo si hay color propio. Cancelar el selector no cambia nada.
  6. «Texto de las vistas:» — 0–24 pt; 0 = «Como el sistema»; de 1 a 5 se guarda 0 (sería ilegible).
  7. «Redondez de las esquinas:» — deslizador 0–16 con «%1 px» o «cuadradas» en 0.
  8. «Separación entre módulos:» — Juntos, con una línea fina · Separados, como en Sonata.
  9. Nota: `«Seguir al sistema» usa el tema que pone Omarchy al cambiar de tema (gsettings). Los demás colores de la ventana salen del tema activo de Omarchy.`
- **SET-14** `[C]` **Barra superior:** «Estilo:» (Solo iconos, Iconos y texto, Iconos juntos (agrupados)) · «Tamaño de los iconos:» (Pequeños, Medianos, Grandes) · editor (SET-15) · nota: «De arriba abajo = de izquierda a derecha. Arrastra para mover, marca para mostrar y usa las separaciones para formar grupos (con el estilo «Iconos juntos» cada grupo va unido). Clic derecho sobre la barra para cambios rápidos.»
- **SET-15** `[C]` Editor: lista (alto mín. 300) con Atrás, Adelante, Carpeta superior, Barra de ruta, Buscar y Luna (menú), y separadores «────  nuevo grupo  ────» (aviso «Lo que hay debajo va en otro grupo»). Casilla = visible, salvo Barra de ruta y Luna (menú) (aviso «Siempre visible; se puede mover»). Se reordena arrastrando. Botones: Subir, Bajar, Separar grupo (inserta tras la fila actual o al final), Quitar separación (solo si la fila es un separador), Restablecer. Cada cambio se normaliza (SET-06); si la normalización lo altera, la lista se rehace conservando la fila. Mover una fila se guarda una sola vez, al acabar: los estados intermedios no son válidos.
- **SET-16** `[C]` **Barra lateral:** «Posición:» (Izquierda, Derecha) · ☐ «Mostrar la barra lateral (F9)» · ☐ «Ocultarla cuando la ventana es estrecha (menos de 720 px, como media pantalla)» · nota «Aunque se oculte, F9 o el botón de abajo a la izquierda la muestran mientras la ventana siga estrecha.» · «Tamaño del texto:» (0–24 pt; 0 = «Automático (algo menor)»; 1–5 → 0) · «Tamaño de los iconos:» (12, 14, 16, 18, 20, 24, 32 px) · «Espaciado:» (Compacto, Normal, Amplio) · ☐ «Lugares» · ☐ «Marcadores» · ☐ «Dispositivos» · nota «Los marcadores son los de GTK (~/.config/gtk-3.0/bookmarks): los mismos que ve Nautilus y la barra. Arrastra carpetas a la barra para añadirlas y arrástralos para reordenarlos.»
- **SET-17** `[C]` **Comportamiento**, en orden: ☐ «Abrir con un solo clic» · ☐ «Clic central abre carpetas en pestaña nueva» · ☐ «Desplazamiento suave con la rueda del ratón» · «Velocidad de la rueda:» y «Velocidad del touchpad:» (deslizadores de 25 % a 500 % en pasos de 25, salto de página 50, con «%1 %») · ☐ «Escribir filtra la carpeta (si no, salta al nombre)» · ☐ «Al buscar, incluir subcarpetas por defecto» · ☐ «Preguntar antes de mover a la papelera» · ☐ «Preguntar antes de eliminar definitivamente» · «Vaciar la papelera sola:» (Nunca; «Lo que lleve más de %1 días» con 7, 30, 60, 90 y, si en el fichero hay otro número, ese al final) · ☐ «Recordar las pestañas al cerrar» · ☐ «En la vista previa de una canción, escuchar 30 segundos de la mitad» (solo si hay audio disponible) · «Programas y scripts:» (Preguntar qué hacer, Abrirlos como texto, Ejecutarlos) · nota de Acciones propias · ☐ selector de archivos · su nota.
- **SET-18** `[C]` Nota de acciones: «Acciones propias: los programas ejecutables de ~/.config/luna/acciones salen en el menú contextual (Acciones) y reciben los archivos seleccionados. El ejemplo de esa carpeta explica cómo limitarlas a ciertos tipos.»
- **SET-19** `[L]` ☐ «Usar Luna para abrir y guardar archivos en las demás apps»: refleja el estado real del sistema, no una clave. Al cambiarla, cursor de espera; si falla, aviso «Selector de archivos» con el error y la casilla vuelve al estado real. Nota: «Los diálogos «Abrir» y «Guardar» de las apps que usan el portal del escritorio (Firefox, Chromium, las de GTK y Qt…) pasan a ser Luna. La primera vez pide la contraseña para copiar un archivo en /usr/share/xdg-desktop-portal; cambia la línea del selector en %1 y reinicia el portal. Al quitarlo vuelve el selector de antes.»
- **SET-20** `[C]` **Miniaturas:** ☐ «Mostrar miniaturas» · ☐ «De vídeos y carátulas de música (ffmpegthumbnailer)» · ☐ «De documentos PDF» · ☐ «De libros (EPUB), cómics (CBZ, CBR) y tipos de letra» · «Tamaño máximo de imagen:» (1–2000 MB) · nota «Las miniaturas se guardan en ~/.cache/thumbnails (compartidas con Nautilus) y se generan con dos hilos como máximo para no cargar la CPU.»
- **SET-21** `[C]` **Terminal:** «Orden:» (texto; se guarda sin espacios exteriores al pulsar Intro o salir del campo) · nota «Terminal aparte, en la carpeta actual (Mayús+F4). Por defecto xdg-terminal-exec, la terminal de Omarchy.» · ☐ «Con el terminal integrado abierto (F4), un clic en un archivo escribe su nombre» · nota «Solo mientras el terminal espera órdenes. Arrastrar archivos al terminal escribe sus rutas completas.»
- **SET-22** `[C]` «Reiniciar ahora»: cierra el diálogo, cierra todas las ventanas (cada una guarda su sesión), guarda los ajustes, arranca un Luna nuevo y sale solo si este arrancó. Si «Recordar las pestañas» está desactivado, le pasa como argumentos las rutas de las pestañas de la ventana actual.

**Windows:** quitar o renombrar los textos de Omarchy, GTK, Nautilus y `xdg-terminal-exec`. SET-19 no aplica: Windows no permite sustituir su diálogo de abrir y guardar.

### Idiomas

- **I18N-01** `[C]` El español es el idioma de origen: los textos del código son los españoles y el propio texto es la clave. Idiomas disponibles: `es` (interno) y uno por cada fichero `luna_<código>.ts` **incrustado en el ejecutable**; hoy solo `en_US` (863 mensajes activos). La versión nueva debe reutilizar `i18n/luna_en_US.ts` tal cual.
- **I18N-02** `[C]` Formato: XML de Qt Linguist, un contexto «Luna», sin plurales: `<message><source>…</source><translation>…</translation></message>`. Se ignoran las traducciones con `type` `unfinished`, `obsolete` o `vanished` y las vacías. Texto sin traducción → se muestra en español. Huecos `%1`…`%9`, que pueden cambiar de orden.
- **I18N-03** `[C]` Elección: el ajuste si está disponible; si no, la lista de idiomas del sistema por preferencia (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`), y para cada uno: código exacto → solo el idioma (`es_MX` → `es`) → cualquier variante del mismo idioma (`en_GB` → `en_US`). Si nada coincide, `en_US`.
- **I18N-04** `[C]` El idioma se fija antes de crear ninguna ventana y no cambia en vivo. También fija el formato de fechas y números y el orden alfabético.
- **I18N-05** `[C]` Nombres en el desplegable: `es` → «Español», `en_US` → «English (US)»; los demás, su nombre propio con mayúscula inicial y el país entre paréntesis si el código lo lleva y el nombre no lo distingue.
- **I18N-06** `[L]` Los textos de los diálogos estándar del toolkit salen de su propia traducción para el mismo idioma.
- **I18N-07** `[C]` `i18n/update.py [idioma…]`: recoge los textos marcados de `src/`, escribe todos los `.ts`, conserva lo traducido, marca lo nuevo como `unfinished` y lo que desapareció como `vanished` (solo si tenía traducción; si el texto vuelve, se recupera). Con un código, empieza ese idioma. Muestra «N textos en el código» y «luna_X.ts: N traducidas, N pendientes». Hace falta un equivalente que reconozca la marca de Rust.
- **I18N-08** `[C]` Prueba obligatoria: más de 500 mensajes, ninguno sin traducir y con los mismos huecos `%n` que el original. Ejemplo: «Elige la aplicación para abrir «%1»» → «Choose the application to open “%1”».

**Windows:** idiomas con `GetUserPreferredUILanguages` (códigos `es-ES` → `es_ES`) y la misma regla I18N-03.

### Empaquetado, instalación y CI

- **PKG-01** `[L]` `luna.desktop`: nombre `Luna`; `GenericName` «File Manager»/«Explorador de archivos»; `Comment` «Browse and manage your files»/«Explora y gestiona tus archivos»; `Exec=luna %U`; `Icon=luna`; `StartupNotify=true`; `StartupWMClass=luna`; `Categories=System;Utility;Core;FileManager;FileTools;`; `MimeType=inode/directory;`; palabras clave en inglés y español; acción `new-window` («New Window»/«Ventana nueva») con `Exec=luna`. Identificador de aplicación de las ventanas: `luna`.
- **PKG-02** `[L]` Ficheros instalados bajo el prefijo: `bin/luna`, `share/applications/luna.desktop`, `share/icons/hicolor/scalable/apps/luna.svg`, `share/luna/icons/` (opcional), `share/xdg-desktop-portal/portals/luna.portal` y `share/dbus-1/services/org.freedesktop.impl.portal.desktop.luna.service` (con `Exec=<prefijo>/bin/luna --chooser`, escrito al instalar).
- **PKG-03** `[L]` `luna.portal`: `[portal]`, `DBusName=org.freedesktop.impl.portal.desktop.luna`, `Interfaces=org.freedesktop.impl.portal.FileChooser;`.
- **PKG-04** `[L]` `install.sh` (dentro del zip): prefijo `~/.local`, o `/usr/local` con `--system`; `--uninstall` quita; otra opción → «Opción desconocida: X» y código 2.
- **PKG-05** `[L]` Antes de copiar nada comprueba con `ldd` las bibliotecas; si falta alguna, las lista, sugiere `sudo pacman -S --needed qt6-base qt6-svg exiv2 poppler-qt6 libarchive libvterm ffmpeg libpipewire` y sale con 1.
- **PKG-06** `[L]` Instala ejecutable (755), icono (644), iconos Yaru (sustituyendo la carpeta y **conservando los enlaces simbólicos**) y el `.desktop` con la **ruta completa** del ejecutable en las líneas `Exec=luna` (funciona aunque `~/.local/bin` no esté en el PATH). Luego actualiza las cachés con `update-desktop-database` y `gtk-update-icon-cache`, si existen.
- **PKG-07** `[L]` Desinstalar borra esos ficheros y nunca `~/.config/luna`. Instalar **no** pone Luna como explorador predeterminado; se hace con `xdg-mime default luna.desktop inode/directory`.
- **PKG-08** `[C]` Versión actual 1.5.0, definida en un solo sitio (`CMakeLists.txt`). Publicación: `luna-X.Y.Z-linux-x86_64.zip`.
- **PKG-09** `[C]` Compilación local optimizada para la máquina; la publicada, para cualquier x86-64-v2 (SSE4.2, POPCNT). Opciones: terminal integrado y audio de la vista previa (se desactivan solos con un aviso si faltan libvterm o libswresample/libpipewire), incluir iconos (sí), pruebas, ganchos de desarrollo y sanitizadores (no).
- **PKG-10** `[C]` Los ganchos de desarrollo `LUNA_*` nunca van en el ejecutable normal, porque algunos actúan sobre archivos o claves reales. El CI busca en el binario `LUNA_(SHOTS|TOUR|DNDTEST|GITTEST|GPGTEST)` y falla si aparecen.
- **PKG-11** `[C]` CI en cada push y pull request, o a mano, en `archlinux:latest`: una compilación Release y otra Debug con AddressSanitizer + UBSan que falla ante cualquier error, fuga o comportamiento indefinido. Las dos pasan las pruebas, y el fallo de una no corta la otra. No hay publicación automática.
- **PKG-12** `[C]` Cada prueba corre con `HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_HOME` y `GNUPGHOME` propios y vaciados antes, sin pantalla ni tema, `LANG=LC_ALL=C.UTF-8` y 120 s de máximo. La de la barra lateral, además, sin bus de sesión.
- **PKG-13** `[L]` `packaging/update-yaru.sh <paquete o carpeta> [versión]`: renueva los Yaru incluidos quitando cursores y carpetas `256x256@2x` (también de las listas de `index.theme`), enlaces rotos y carpetas vacías, y anota la versión en `YARU_VERSION`.
- **PKG-14** `[C]` Licencias: Luna GPL-3.0; Yaru CC BY-SA 4.0; dibujos de Folio MIT. Los tres avisos deben acompañar al programa.

**Windows:** instalador MSI/MSIX o zip portátil con las bibliotecas incluidas; acceso en el menú Inicio con `AppUserModelID`; los enlaces simbólicos de Yaru deben convertirse en copias o en una tabla de alias. `.desktop`, portal y D-Bus no aplican. CI con un trabajo `windows-latest`.

### Dudas y posibles fallos

1. **Expulsar sin mirar el botón del ratón** (`src/sidebar.cpp:411`): cualquier botón soltado en los últimos 34 px expulsa, también el central; el derecho podría hacerlo según cómo reparta el sistema los eventos del menú. Debería exigir el izquierdo.
2. **Discos internos en `/mnt` como extraíbles** (`src/sidebar.cpp:360`): se les pone icono USB y expulsar, que ejecuta `udisksctl power-off` sobre un disco interno. Debería mirar `hotplug`/`rm`.
3. **Fallos silenciosos al montar o expulsar** (`src/sidebar.cpp`): no se muestra ningún error (disco en uso, cifrado LUKS, hace falta contraseña). Las particiones `crypto_LUKS` se ofrecen para montar y siempre fallan.
4. **«Expulsar» del menú bloquea la interfaz** (`src/sidebar.cpp:480`) hasta que termina de desmontar, y `findmnt` hasta 2 s.
5. **Texto sobre acento en temas claros** (`src/theme.cpp:266`): la regla elige `bg` o `fg` suponiendo tema oscuro; en un tema claro sale oscuro sobre acento oscuro o claro sobre claro. Mejor elegir el de más contraste WCAG.
6. **`look/omarchyColors` no hace nada** (`src/settings.h:33`). Además, la especificación (OMA-02) dice que fuera de Omarchy se usa la paleta del sistema; el código usa siempre las reservas fijas de THM-04.
7. **«Seguir al sistema (%1)» enseña el tema elegido**, no el del sistema, cuando hay uno propio (`src/settingsdialog.cpp:328`, `src/icons.cpp:311`).
8. **La nota de Miniaturas dice «dos hilos como máximo»** (`src/settingsdialog.cpp:502`), pero son max(2, núcleos − 1) (`src/thumbs.cpp:38`). La especificación (THU-03) dice tres.
9. **Servidores descubiertos ocultados por error** (`src/sidebar.cpp:325`): compara por subcadena, así que `192.168.1.5` se oculta si está montado `192.168.1.50`.
10. **Vigilancia incompleta** (`src/sidebar.cpp`, constructor): si al arrancar no existen `/run/media/$USER` o el fichero de marcadores, no se vigilan después.
11. **Marcadores remotos**: se pueden arrastrar, pero no se reordenan (se comparan por ruta local, vacía en ellos). Y soltar carpetas en la cabecera «Red» crea marcadores.
12. **El fichero de marcadores se trunca y reescribe** (`src/sidebar.cpp:182`) sin paso atómico: un corte a mitad lo pierde; conviene escribir aparte y renombrar. Las líneas que Luna no entiende desaparecen.
13. **Valores sin limitar al leer**: `look/iconStyle`, `view/mode`, `view/dateFormat`, `toolbar/style`, `behavior/executableText`, `sidebar/spacing` (este se limita solo en el alto de fila). Conviene limitarlos todos.
14. `sidebar/iconSize` con un valor fuera de la lista se respeta, pero Ajustes enseña «12 px».
15. **Con tarjetas, la barra lateral**: la hoja general pide fondo `bg`, pero la propia barra fija `bgDark`; por prioridad debería verse `bgDark`. Confirmar con una captura.
16. Trazos sin uso en la interfaz: `mount`, `peer`, `filter`, `audio`, `grid`, `bookmark-folder`.
17. `install.sh` no instala `luna.portal` ni el servicio D-Bus (sí lo hace la instalación desde CMake); se crean al activar el selector en Ajustes.

# H. Fallos de la versión actual que no hay que copiar

Los que más importan, con lo que debe hacer la versión en Rust. **Cada uno necesita una prueba.**

> **Estado en la versión C++:** la 1.5.1 corrige todos salvo tres, que solo están a medias:
> FALLO-21 (quedan cuadros de diálogo con nombres que aún admiten HTML), FALLO-34 (falta
> distinguir que lo que no está es el programa) y FALLO-37 (el menú de git y otras consultas
> siguen bloqueando). La columna «Hoy» describe la 1.5.0. La versión en Rust debe cumplir la
> columna «Debe» igualmente.
El resto está en «Dudas y posibles fallos», al final de cada área. Salvo que se diga otra cosa, se
han encontrado leyendo el código, sin reproducirlos.

## Pérdida de datos

| ID | Hoy | Debe |
|---|---|---|
| FALLO-01 | «Reemplazar» borra el archivo de destino **antes** de copiar. Si la copia falla, se llena el disco o se cancela, el antiguo se ha perdido. | Copiar a un nombre temporal en la carpeta de destino y sustituir al final con un renombrado atómico. Si algo falla, el antiguo sigue intacto. |
| FALLO-02 | «Misma carpeta» y «dentro de sí misma» comparan texto. Si se llega a la misma carpeta por un enlace simbólico, «Reemplazar» borra el único original. | Comparar la identidad real: dispositivo e inodo en Linux; volumen e identificador de archivo en Windows. |
| FALLO-03 | Mover `/x/d/d` a `/x` ofrece reemplazar la carpeta `/x/d`, que contiene el propio origen. | Rechazar el reemplazo si el destino contiene el origen. |
| FALLO-04 | Deshacer una copia o un movimiento que se fusionó con una carpeta existente se lleva también lo que ya había en ella. | Registrar cada elemento creado, no la carpeta entera, y deshacer solo esos. |
| FALLO-05 | En «Duplicados», los errores de lectura no se detectan: si dos archivos del mismo tamaño fallan al abrirse o leerse (servidor caído, disco dañado), pueden salir como iguales. Los que no tienen permiso de lectura sí se descartan antes. | Un archivo que no se lee entero nunca es duplicado de otro. Los enlaces duros al mismo archivo se indican: borrarlos no libera espacio. |
| FALLO-06 | Descifrar un `.gpg` firmado con una clave que no tienes funciona, pero gpg sale con código 2 y Luna borra el resultado (código de salida comprobado con gpg). | Leer `--status-fd` y distinguir «no se pudo descifrar» de «no se pudo comprobar la firma». |
| FALLO-07 | «Descartar cambios» de git borra del disco un archivo nuevo ya añadido al índice, aunque la pregunta habla de volver a la última versión. | Avisar de que el archivo se borrará, o solo quitarlo del índice. |
| FALLO-08 | En Propiedades, el valor octal se aplica al perder el foco: con varios archivos seleccionados, pasar por el campo les pone a todos los permisos del primero. | Aplicarlo solo si el usuario lo ha cambiado. |
| FALLO-09 | Los marcadores, que se comparten con Nautilus, se truncan y se reescriben. Un corte a mitad los pierde, y desaparecen las líneas que Luna no entiende. | Escribir aparte y renombrar. Conservar las líneas desconocidas. |
| FALLO-10 | Intercambiar los nombres de dos archivos etiquetados en el renombrado en lote pierde una etiqueta. | Calcular todos los destinos y aplicar los cambios de una vez. |
| FALLO-11 | Renombrar al nombre de un enlace roto machaca el enlace. | Usar un renombrado que falle si el destino existe (`renameat2` con `RENAME_NOREPLACE`). |
| FALLO-12 | «Vaciar papelera» pregunta en la barra de la papelera, pero no en los menús contextuales. | Preguntar siempre. |

## Seguridad

| ID | Hoy | Debe |
|---|---|---|
| FALLO-20 | Lo montado en `/mnt` se trata como extraíble: «Expulsar» puede apagar un disco interno con `udisksctl power-off`. Además, sirve cualquier botón del ratón. | Mirar si el disco es extraíble (`hotplug`, `rm`). Solo el botón izquierdo. |
| FALLO-21 | Los nombres de archivo y los metadatos se muestran en etiquetas que interpretan HTML. | Mostrarlos siempre como texto literal. |
| FALLO-22 | Lo que se pega o se escribe en el terminal integrado no filtra caracteres de control: una ruta o un texto preparado puede salirse de las comillas y ejecutarse. | Filtrar los caracteres de control y `ESC[201~`. |
| FALLO-23 | Las rutas se pasan a git como patrones: un nombre con `*` o `[` puede afectar a otros archivos. | `GIT_LITERAL_PATHSPECS=1`. |

## Funcionamiento

| ID | Hoy | Debe |
|---|---|---|
| FALLO-30 | Con varias ventanas, cada una muestra el diálogo de conflicto y los errores de todos los trabajos, y vale la última respuesta. | Solo pregunta la ventana que lanzó el trabajo. |
| FALLO-31 | Se puede perder un cambio que ocurra mientras se lista la carpeta. | Empezar a vigilar antes de listar, y volver a listar si hubo avisos. |
| FALLO-32 | La vigilancia de `.git/index` se pierde tras el primer cambio (comprobado con Qt). | Vigilar la carpeta `.git`. |
| FALLO-33 | Durante una fusión de git no se puede confirmar desde Luna, porque siempre se pasan los archivos. | En una fusión, confirmar el índice completo. |
| FALLO-34 | Una miniatura que falla una vez no se vuelve a intentar aunque el archivo cambie. | Guardar la fecha del archivo en la marca de fallo. No marcar fallo si lo que falta es el programa. |
| FALLO-35 | Lo enviado a la papelera de otro disco no se puede restaurar ni deshacer. | Tratar todas las papeleras, cada una con su `info`. |
| FALLO-36 | Si falta `7z` o `bsdtar`, «Comprimiendo…» se queda para siempre. Comprimir elementos de varias subcarpetas falla. | Avisar del programa que falta. Pasar rutas relativas a la carpeta común. |
| FALLO-37 | Varias esperas bloquean la interfaz: menú de git (hasta 3 s por consulta), listas de claves, `findmnt`, recientes en un servidor caído, permisos recursivos. | Cumplir GEN-02 sin excepciones. |
| FALLO-38 | Montar o expulsar un disco que falla no dice nada. | Mostrar el motivo. |
| FALLO-39 | El color del texto sobre el acento supone un tema oscuro y puede no leerse en uno claro. | Elegir el color con más contraste WCAG. |
| FALLO-40 | El filtro rápido distingue tildes («musica» no encuentra «Música») y la búsqueda en subcarpetas no. | Que ninguno de los dos las distinga. |
| FALLO-41 | `look/omarchyColors` se lee y se guarda, pero no hace nada. | Quitarlo, o hacer que funcione. |

# I. Plan por fases

Propuesta de orden. Cada fase deja algo que se puede usar y probar.

| Fase | Qué se hace | Se da por terminada cuando |
|---|---|---|
| **0. Prototipo de interfaz** | Una ventana con una cuadrícula de 10 000 elementos que arrastra archivos hacia otras aplicaciones y los recibe, en Wayland y en Windows. | Cumple UI-01 a UI-07 medido, y el autor ha elegido el toolkit. **No se empieza la interfaz sin esto.** |
| **1. Núcleo** | Listado, orden, filtro, vigilancia de cambios, ajustes, textos. Sin interfaz; con un ejecutable de pruebas por consola. | Pruebas en verde en Linux y Windows. Listar 10 000 archivos no es más lento que la versión en C++. |
| **2. Operaciones** | Copiar, mover, papelera, conflictos, deshacer, renombrar en lote, trabajos con progreso y cancelación. | Las pruebas de la parte D pasan, incluidas cancelar a mitad y disco lleno. |
| **3. Ventana básica** | Las seis vistas, ruta, pestañas, vista dividida, barra lateral, portapapeles, arrastrar, menús, atajos, ajustes y tema. | El autor la puede usar a diario en Omarchy con su `luna.conf` de siempre. |
| **4. Contenido** | Miniaturas, vista previa, propiedades, búsqueda, comprimidos, tarjetas. | La segunda visita a una carpeta con miniaturas no vuelve a decodificar nada. |
| **5. Integraciones de Linux** | Git, servidores, administrador, terminal, cifrado, etiquetas, duplicados, comparar, acciones, selector del sistema. | Paridad con la versión en C++: la lista de requisitos `[C]`, `[L]` y `[O]` está completa. |
| **6. Windows** | `luna-platform/windows` y la parte J. | Cumple la parte J en un Windows 11 limpio, sin instalar nada más. |

Reglas del plan:

- **PLAN-01** La versión en C++ sigue siendo la oficial hasta terminar la fase 5.
- **PLAN-02** Un requisito está hecho cuando tiene una prueba con su identificador, o una nota que
  diga cómo se comprobó a mano.
- **PLAN-03** Las pruebas usan siempre una carpeta personal temporal. Nunca tocan los ajustes, la
  papelera ni las claves reales.
- **PLAN-04** Antes de dar por terminada cada fase se miden CPU en reposo, memoria y tiempo de
  arranque, y se comparan con la versión en C++ en el mismo equipo.

# J. Luna para Windows

Esta parte es **diseño nuevo**: no sale del código actual. La idea es que Luna en Windows parezca
una aplicación de Windows con la personalidad de Luna, y no una aplicación de Linux trasladada.

### J.1 Sistema de archivos

| ID | Requisito |
|---|---|
| WIN32-01 | Windows 11 x64 como objetivo; ARM64 después. Windows 10 no es un objetivo. |
| WIN32-02 | La raíz es **«Este equipo»**: unidades con su etiqueta, letra, espacio usado y tipo (disco, USB, red, DVD). Subir desde `C:\` lleva allí. |
| WIN32-03 | Se aceptan `C:\ruta`, `C:/ruta`, `\\servidor\recurso`, `%USERPROFILE%`, `~` y los nombres `shell:` (`shell:startup`). |
| WIN32-04 | **Rutas largas** (más de 260 caracteres) en todas las operaciones: manifiesto `longPathAware` y prefijo `\\?\` donde haga falta. |
| WIN32-05 | Los nombres no distinguen mayúsculas, pero las conservan. Renombrar `foto` a `Foto` debe funcionar. |
| WIN32-06 | Al crear o renombrar se rechazan, explicando por qué: `< > : " / \ \| ? *`, los caracteres de control, el punto o espacio final y los nombres reservados (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, también con extensión). |
| WIN32-07 | «Oculto» es el atributo del archivo, no el punto inicial. Los que además son de sistema se muestran solo con un ajuste aparte. |
| WIN32-08 | Al copiar se conservan fechas, atributos, flujos alternativos y la **marca de descargado de Internet** (`Zone.Identifier`). No se quita nunca en silencio. |
| WIN32-09 | **Archivo en uso:** el error dice qué programa lo tiene abierto (Restart Manager) y ofrece Reintentar, Omitir y Cancelar. |
| WIN32-10 | Los enlaces simbólicos y las uniones (*junctions*) se tratan como enlaces: al borrar o copiar no se entra en ellos. Crear un enlace simbólico puede pedir permisos; como alternativa se ofrece un acceso directo `.lnk`. |
| WIN32-11 | **OneDrive y otras nubes:** se muestra el estado (solo en línea, disponible, siempre disponible). Hacer miniaturas, buscar dentro, comparar o leer metadatos **nunca descarga** un archivo que está solo en línea. |

### J.2 Integración

| ID | Requisito |
|---|---|
| WIN32-20 | **Papelera de reciclaje** con `IFileOperation`: enviar, ver, restaurar y vaciar. Se avisa si la unidad no tiene papelera o el archivo no cabe. Los archivos aparecen también en la papelera del Explorador. |
| WIN32-21 | **Portapapeles y arrastre** con el Explorador en los dos sentidos: `CF_HDROP`, `Preferred DropEffect` y archivos virtuales (`CFSTR_FILEDESCRIPTOR`, por ejemplo los adjuntos de Outlook). Arrastrar con el botón derecho pregunta qué hacer. |
| WIN32-22 | **Menú contextual propio** como en Linux, más una entrada **«Más opciones de Windows»** con el menú clásico del sistema, para no perder 7-Zip, antivirus o TortoiseGit. Esas extensiones se cargan en un proceso aparte: si fallan, Luna sigue. |
| WIN32-23 | **Abrir con** usa las aplicaciones registradas y el diálogo del sistema. «Ejecutar como administrador» aparece en los programas. |
| WIN32-24 | **Miniaturas e iconos** del sistema (`IShellItemImageFactory`), que cubren lo que haya instalado. En el estilo de líneas, los dibujos de Luna. |
| WIN32-25 | **Carpetas protegidas:** si una operación necesita permisos, se pide UAC para **esa operación**, con un proceso auxiliar pequeño y firmado. El botón lleva el escudo del sistema. |
| WIN32-26 | **Unidades:** aparecen y desaparecen en vivo. Expulsar con seguridad, y decir qué lo impide si falla. |
| WIN32-27 | **Red:** rutas UNC, unidades conectadas y credenciales en el Administrador de credenciales. SFTP propio, porque Windows no lo trae en el Explorador. |
| WIN32-28 | **Terminal integrado** con ConPTY: PowerShell 7, Windows PowerShell, `cmd` o WSL, a elegir. «Abrir terminal aquí» usa Windows Terminal. |
| WIN32-29 | **WSL:** las distribuciones salen en la barra lateral (`\\wsl.localhost\…`). |
| WIN32-30 | **Barra de tareas:** progreso de las copias en el icono, y lista de accesos con carpetas frecuentes y «Ventana nueva». |
| WIN32-31 | Opción, apagada por defecto, para que Luna abra las carpetas en lugar del Explorador; se tiene que poder deshacer desde Ajustes y al desinstalar. `Win+E` no se toca. |
| WIN32-32 | Propiedades: además de las de Luna, un botón que abre las de Windows (seguridad, versiones anteriores). Los permisos octales no aparecen. |

### J.3 Aspecto

| ID | Requisito |
|---|---|
| WIN32-40 | Sigue en vivo el modo claro u oscuro, el color de acento y el contraste alto del sistema. |
| WIN32-41 | Las pestañas van en la barra de título. Los botones de la ventana son los del sistema y muestran los diseños de acople al pasar por Maximizar. |
| WIN32-42 | Fondo Mica en la cabecera y la barra lateral, con color liso si el sistema tiene apagada la transparencia. |
| WIN32-43 | Fuente Segoe UI Variable. Esquinas, espaciados y menús con las medidas de Windows 11. |
| WIN32-44 | Nítido a 100, 125, 150 y 200 %, también al pasar la ventana entre pantallas con escalas distintas. |
| WIN32-45 | Barra lateral a la **izquierda** por defecto: Acceso rápido, Este equipo, Nube, Red y WSL. |
| WIN32-46 | Diálogos con Aceptar a la izquierda y Cancelar a la derecha. |
| WIN32-47 | Los temas de Omarchy, los glifos Nerd Font y los iconos Yaru no se incluyen. El logo, los iconos de líneas, las tarjetas y la vista dividida sí: son la personalidad de Luna. |

### J.4 Atajos que cambian

Los demás son iguales que en Linux.

| Atajo | En Windows |
|---|---|
| `Alt+D`, `F4` | Ir a la barra de ruta (en Linux, `F4` abre el terminal) |
| `` Ctrl+` `` | Abrir o cerrar el terminal integrado |
| `Mayús+F10`, tecla Menú | Menú contextual |
| `Ctrl+Mayús+1…6` | Cambiar de vista (además de `Ctrl+1…6`) |

### J.5 Distribución

| ID | Requisito |
|---|---|
| WIN32-50 | Instalador por usuario, sin permisos de administrador, y versión portátil en zip. Publicación en `winget`. |
| WIN32-51 | Ejecutable e instalador **firmados**: sin firma, SmartScreen avisa al usuario. |
| WIN32-52 | Todo lo obligatorio va dentro. Git, 7-Zip, FFmpeg, ImageMagick, ripgrep y GnuPG se detectan si están y, si no, su función no aparece. |
| WIN32-53 | Ajustes en `%APPDATA%\Luna`; cachés en `%LOCALAPPDATA%\Luna`. Desinstalar pregunta si se borran. |
| WIN32-54 | Integración continua en `windows-latest`: compilación, pruebas del núcleo y prueba del instalador. |

### J.6 Qué pasa con cada función de Linux

| Función | En Windows |
|---|---|
| Tema de Omarchy en vivo, fuente de Omarchy, glifos | No aplica; sustituido por J.3 |
| Abrir en otro escritorio (Hyprland) | No aplica |
| Sonata, julss.disk | No aplica |
| Papelera, marcadores, miniaturas de freedesktop | Equivalentes del sistema (J.2) |
| `admin://` | UAC por operación (WIN32-25) |
| GVFS | WIN32-27 |
| Selector de archivos del sistema (portal) | No aplica |
| Destacados, etiquetas, agrupar, duplicados, comparar, renombrar en lote, vista dividida, vista previa | Igual que en Linux |
| Acciones propias | Igual, con `.ps1`, `.cmd`, `.exe` y `.py` de `%APPDATA%\Luna\acciones` |
| Cifrar | Igual, si está Gpg4win |
| Permisos POSIX, setuid y similares | Atributos de Windows y WIN32-32 |

# K. Decisiones que debe tomar el autor

Antes de empezar, porque cambian el trabajo:

1. **Interfaz:** Qt Quick con CXX-Qt (recomendado), o Rust puro sabiendo que el arrastre puede no
   estar resuelto.
2. **Interfaz en Windows:** la misma que en Linux con otro tema (recomendado: un solo código) o
   una nativa aparte (más integrada, pero el doble de trabajo en cada función).
3. **Nombre y ajustes:** si la versión en Rust es Luna 2.0 y reutiliza `~/.config/luna`, o convive
   con la actual usando otra carpeta mientras se desarrolla.
4. **Qué se queda fuera:** revisar los requisitos `[O]` y las funciones poco usadas antes de
   portarlas.
5. **Servidores en Linux:** seguir con GVFS (recomendado) o un cliente propio de SFTP y SMB que
   sirva para los dos sistemas.
