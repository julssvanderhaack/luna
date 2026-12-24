# Luna

<p align="center">
  <img src="betterlogo.png" alt="Logotipo de Luna" width="180">
</p>

Luna es un explorador de archivos de escritorio escrito en Rust para Linux y Windows. Reúne navegación por pestañas, varias vistas, operaciones con archivos y herramientas como la vista previa, Git y la terminal integrada.

![Luna en vista de iconos](docs/capturas/nuevas/iconos-retro.png)

## Características

- Vistas de iconos, lista detallada, árbol y columnas; panel dividido y pestañas.
- Copiar, mover, renombrar por lotes, enviar a la papelera y deshacer o rehacer operaciones.
- Búsqueda, marcadores, etiquetas y visualización de archivos ocultos.
- Vista previa de imágenes, PDF, texto, documentos, presentaciones y contenido multimedia.
- Terminal integrada, información de Git y conexiones a servicios remotos.
- Ajustes de apariencia, temas e idioma.

La disponibilidad de algunas integraciones depende del sistema operativo y de las herramientas instaladas. Consulta la [guía de Linux](docs/LINUX.md) y el [estado de Windows](docs/TODO.md) para conocer los detalles y las limitaciones.

## Instalación

En la [última versión](https://github.com/julssvanderhaack/luna/releases/latest) están los programas para Linux y Windows, los dos de 64 bits.

**Windows.** Ejecuta el instalador, `luna-<versión>-windows-x86_64-setup.exe`. Luna queda en *Archivos de programa* para todos los usuarios, con su acceso en el menú Inicio, y se quita desde **Configuración › Aplicaciones**. No está firmado, así que Windows puede pedir confirmación. Si no quieres instalarla, descomprime el zip y ejecuta `luna.exe`.

**Linux.** El instalador pone los paquetes que falten, compila Luna y la deja en el menú de aplicaciones. Sirve para Arch, Debian, Ubuntu, Fedora y openSUSE, y también para actualizarla:

```sh
git clone https://github.com/julssvanderhaack/luna.git
cd luna
./instalar.sh
```

Ejecútalo con tu usuario, sin `sudo`: pide la contraseña cuando le hace falta. Con `--ver` solo dice qué falta, con `--sin-opcionales` pone lo imprescindible y con `--quitar` quita Luna.

Si prefieres no compilarla, descomprime el zip y ejecuta `luna`. Necesita una distribución con glibc 2.35 o posterior (Ubuntu 22.04, Debian 12, Fedora 36…).

## Luna como explorador predeterminado

Instalar Luna no cambia con qué se abren las carpetas. Cada usuario lo elige en **Ajustes › Comportamiento**, con **Abrir las carpetas y las unidades con Luna**. Al desmarcarlo vuelve lo que había.

- Las carpetas y los archivos que se abren desde otros programas van a una pestaña de la última ventana de Luna usada. Se puede cambiar en la misma página. `luna` sin parámetros (también desde su icono o con `Win+E`) y `Ctrl+N` abren siempre otra ventana.
- **Windows**: `Win+E` se elige aparte. En las versiones recientes de Windows 11, Luna se ejecuta un momento y sin ventana al iniciar sesión para que el Explorador no se lo quede. El Panel de control y las demás carpetas especiales los sigue abriendo el Explorador, igual que el escritorio y los diálogos de abrir y guardar. Windows no tiene una opción oficial para cambiar de explorador, así que algunos programas pueden seguir abriendo el suyo con «Mostrar en la carpeta».
- **Linux**: Luna atiende también a «Mostrar en la carpeta» de los navegadores (`org.freedesktop.FileManager1`), salvo mientras otro explorador en marcha tenga ocupado ese servicio.

## Compilación y ejecución desde el código fuente

Necesitas Git y Rust 1.96 o posterior con Cargo. En Linux necesitas además una sesión gráfica Wayland o X11, un compilador de C y las cabeceras de OpenSSL; `./instalar.sh --ver` dice lo que te falta. En Windows utiliza la herramienta de Rust compatible con MSVC.

```sh
git clone https://github.com/julssvanderhaack/luna.git
cd luna
cargo build --release -p luna
```

Ejecuta `target/release/luna` en Linux o `target\release\luna.exe` en Windows. Durante el desarrollo también puedes iniciarlo directamente con:

```sh
cargo run -p luna
```

Puedes pasar rutas como argumentos: cada una se abre en una pestaña; si la ruta apunta a un archivo, Luna abre su carpeta y lo selecciona. También admite rutas `file://`, `--new-window` (en una ventana aparte), `--select` (enseña cada elemento seleccionado en su carpeta), `--help` y `--version`.

```sh
cargo run -p luna -- /ruta/a/una/carpeta
```

Para crear el instalador de Windows necesitas además [Inno Setup](https://jrsoftware.org/isinfo.php) 6 o posterior; lo deja en `target\installer`:

```powershell
powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1
```

En Linux, algunas vistas previas requieren programas externos: Poppler (`pdfinfo` y `pdftoppm`) para PDF, `ffprobe` y `ffmpeg` para contenido multimedia, LibreOffice para documentos y presentaciones y `mpv` para fragmentos de audio. Sin ellos, la función correspondiente no estará disponible. `instalar.sh` los pone todos; en la [guía de Linux](docs/LINUX.md) se explica para qué sirve cada uno.

## Guía de uso

### Navegar y organizar archivos

Abre una carpeta desde la vista principal o utiliza la barra lateral para acceder a ubicaciones y marcadores. Crea pestañas para mantener varias carpetas abiertas y usa el menú de vista para cambiar cómo se presentan los archivos. Con el panel dividido puedes trabajar con dos ubicaciones a la vez.

Selecciona archivos y utiliza el menú contextual o los atajos habituales para copiarlos, cortarlos, pegarlos o cambiarles el nombre. La búsqueda permite localizar archivos; desde el menú también puedes mostrar los archivos ocultos.

Para ir a un archivo de la carpeta en la que estás, escribe su nombre. Luna lo selecciona y te lleva hasta él, sin esconder los demás. Sirve también una parte del nombre, y da igual que escribas las tildes y las mayúsculas o no. Lo que vas escribiendo se ve unos segundos en una esquina de la lista: `Retroceso` borra la última letra y `Esc` lo cancela.

| Acción | Atajo |
| --- | --- |
| Paleta de comandos | `Ctrl+Mayús+P` |
| Nueva pestaña | `Ctrl+T` |
| Recuperar la última pestaña cerrada | `Ctrl+Mayús+T` |
| Nueva ventana | `Ctrl+N` |
| Nueva carpeta | `Ctrl+Mayús+N` |
| Buscar | `Ctrl+F` |
| Ir a un archivo de la carpeta | Escribir su nombre |
| Ir a una carpeta | `Ctrl+P` |
| Mostrar archivos ocultos | `Ctrl+H` |
| Renombrar selección | `F2` |
| Cortar / copiar / pegar | `Ctrl+X` / `Ctrl+C` / `Ctrl+V` |
| Ajustes | `Ctrl+,` |

![Vista detallada de archivos](docs/capturas/nuevas/lista-retro.png)

### Espacio que ocupan las carpetas

Activa **Vista › Espacio que ocupan las carpetas** en el menú de Luna para ver en la columna «Tamaño» lo que ocupa cada carpeta con todo lo que contiene, con una barra para compararlas. Funciona en Lista, Lista detallada y Árbol, y ordenar por tamaño usa ese dato. Viene desactivado: medir carpetas grandes lee mucho disco. No mide carpetas de red ni entra en otros discos montados dentro. `F5` vuelve a medir.

![Espacio que ocupan las carpetas](docs/capturas/nuevas/espacio-carpetas.png)

### Paleta de comandos

Pulsa `Ctrl+Mayús+P` y escribe parte de lo que quieres hacer. Las flechas eligen, `Intro` lo hace y `Esc` cierra la paleta. Solo aparecen los comandos disponibles en ese momento, con su atajo al lado.

![Paleta de comandos](docs/capturas/nuevas/paleta.png)

### Pestañas fijas y espacios de trabajo

Haz clic derecho en una pestaña para fijarla. Las pestañas fijas van delante y no se cierran hasta que las sueltas, desde el mismo menú o con la chincheta. `Ctrl+Mayús+T` recupera las pestañas cerradas en esta ventana, de la última a la primera.

Para retomar un trabajo, elige **Guardar espacio de trabajo…** en el menú de Luna, dentro de **Pestañas y espacios de trabajo**. Se guardan las carpetas, las pestañas fijas, los paneles y su vista, y si la terminal estaba abierta. Al abrir un espacio, sus pestañas sustituyen a las de ese momento, que se pueden recuperar con `Ctrl+Mayús+T`.

### Panel dividido y columnas

Cambia la disposición desde los controles de la interfaz para explorar dos carpetas o recorrer una jerarquía en columnas.

![Panel dividido](docs/capturas/nuevas/pestañas-dividida.png)

![Vista en columnas](docs/capturas/nuevas/vista-columnas.png)

### Seguir una transferencia

Cuando una copia, movimiento, descarga o subida lleva medio segundo en marcha, pulsa el icono de descarga o el aviso inferior para ver los detalles. En los ajustes de **Transferencias**, elige **Icono arriba y resumen abajo** para ver el recuento de archivos, la velocidad y el tiempo restante en la barra inferior.

El desplegable muestra el archivo actual, las rutas de origen y destino, el porcentaje, los bytes transferidos y la gráfica de velocidad de los últimos 30 segundos. Luna estima el tiempo restante con la velocidad media de los últimos cuatro segundos. Si hay varias transferencias en paralelo, el resumen indica cuánto falta para que termine la última.

Pulsa `Esc` o haz clic fuera del desplegable para cerrarlo sin interrumpir las transferencias. La **×** de cada operación la cancela.

![Panel de transferencias de Luna con datos de ejemplo](docs/capturas/nuevas/transferencias.png)

### Vista previa de archivos

1. Abre la carpeta que contiene el archivo y selecciónalo.
2. Pulsa `Espacio` para abrir la vista previa sin salir de Luna.
3. Inspecciona el contenido y pulsa `Espacio` o `Esc` para cerrar la vista previa y volver a la carpeta. Con varios archivos seleccionados, las flechas pasan de uno a otro y la selección se conserva.

Puedes previsualizar código y texto, imágenes, PDF y otros formatos compatibles. De los documentos de Word y Excel y de las presentaciones se ven las páginas, tanto en los formatos de Office como en los libres; `RePág` y `AvPág` pasan de una a otra. Algunas vistas necesitan herramientas externas, como se explica en la sección de instalación.

![Vista previa de un archivo de código](docs/capturas/nuevas/previa-retro-texto.png)

![Vista previa de Markdown](docs/capturas/nuevas/previa-retro-markdown.png)

![Vista previa de un archivo](docs/capturas/nuevas/previa-retro-imagen.png)

### Terminal integrada

Abre la terminal desde el botón de terminal de la interfaz para ejecutar comandos mientras trabajas con tus carpetas.

Cada pestaña tiene su propia terminal. Al cambiar de carpeta en Luna la terminal va detrás si está esperando órdenes, y al usar `cd` en la terminal cambia también el panel; esto último se desactiva en **Ajustes › Terminal**. Arrastra archivos sobre la terminal para escribir sus rutas. Mientras la terminal tiene el foco, los atajos son suyos, salvo `F4`, `Mayús+F4` y `` Ctrl+` ``.

![Terminal integrada](docs/capturas/terminal.png)

### Conectarse por SFTP

Necesitas un servidor SSH con SFTP habilitado, acceso de red y el programa `ssh` disponible en el equipo. Ten a mano el nombre o la dirección del servidor y, si corresponde, el usuario y el puerto.

1. En la sección **Red** de la barra lateral, selecciona **Conectar a un servidor…**.
2. Elige **SFTP (SSH)** e introduce el nombre o la dirección en **Servidor**, por ejemplo `servidor.local`.
3. Indica el **Usuario** si es necesario. Puedes dejarlo vacío para usar tu configuración de SSH. Introduce el **Puerto** si es distinto del predeterminado y, opcionalmente, una **Carpeta** inicial.
4. Pulsa **Conectar**. Si SSH solicita confirmar la identidad del servidor, comprueba su huella antes de aceptarla. Introduce la contraseña si se solicita; Luna indica que no la guarda.
5. Una vez conectado, navega por las carpetas remotas desde Luna. También puedes volver a un servidor desde **Servidores recientes** en el diálogo de conexión.

![Diálogo de conexión SFTP](docs/capturas/nuevas/L18-conectar-sftp.png)

### Buscar archivos

Pulsa `Ctrl+F` para abrir la búsqueda. Puedes buscar por nombre o por contenido, también dentro de PDF, documentos y presentaciones, y utilizar los filtros disponibles para acotar los resultados. Da igual que escribas las tildes y las mayúsculas o no. Selecciona un resultado para trabajar con él.

En Linux, Luna le pregunta además al índice del escritorio, el mismo que usa Nautilus, y lo que él ya sabe sale al momento. El resto lo encuentra recorriendo la carpeta. Está explicado en la [guía de Linux](docs/LINUX.md#búsqueda-con-índice).

### Git y ajustes

Luna muestra información de Git en los repositorios y ofrece acciones relacionadas con sus archivos. En **Ajustes** puedes adaptar la apariencia y el comportamiento de la aplicación.

![Integración con Git](docs/capturas/git.png)

![Ajustes de Luna](docs/capturas/nuevas/ajustes-ventana.png)

Hay más imágenes en [docs/capturas](docs/capturas).

## Desarrollo y pruebas

El repositorio es un espacio de trabajo Cargo: `luna` contiene el ejecutable y los demás crates separan la interfaz, el núcleo, la plataforma, las integraciones, las herramientas y la terminal.

```sh
cargo test --workspace
```

Las pruebas de interfaz en Linux necesitan una sesión gráfica; las pruebas interactivas pueden ignorarse fuera de un escritorio.

## Licencia

GPL-3.0 o posterior. Consulta [LICENSE](LICENSE).
