# Luna

<p align="center">
  <img src="new_logo.png" alt="Logotipo de Luna" width="180">
</p>

Luna es un explorador de archivos de escritorio escrito en Rust para Linux y Windows. Reúne navegación por pestañas, varias vistas, operaciones con archivos y herramientas como la vista previa, Git y la terminal integrada.

![Luna en vista de iconos](docs/capturas/nuevas/iconos-retro.png)

## Características

- Vistas de iconos, lista detallada, árbol y columnas; panel dividido y pestañas.
- Copiar, mover, renombrar por lotes, enviar a la papelera y deshacer o rehacer operaciones.
- Búsqueda, marcadores, etiquetas y visualización de archivos ocultos.
- Vista previa de imágenes, PDF, texto, documentos y contenido multimedia.
- Terminal integrada, información de Git y conexiones a servicios remotos.
- Ajustes de apariencia, temas e idioma.

La disponibilidad de algunas integraciones depende del sistema operativo y de las herramientas instaladas. Consulta la [guía de Linux](docs/LINUX.md) y el [estado de Windows](docs/TODO.md) para conocer los detalles y las limitaciones.

## Instalación y ejecución desde el código fuente

Necesitas Git y una instalación reciente de Rust con Cargo. En Linux necesitas además una sesión gráfica Wayland o X11 y las bibliotecas de desarrollo que requiera la interfaz. En Windows utiliza la herramienta de Rust compatible con MSVC.

```sh
git clone https://github.com/julssvanderhaack/luna.git
cd luna
cargo build --release -p luna
```

Ejecuta `target/release/luna` en Linux o `target\release\luna.exe` en Windows. Durante el desarrollo también puedes iniciarlo directamente con:

```sh
cargo run -p luna
```

Puedes pasar rutas como argumentos: cada una se abre en una pestaña; si la ruta apunta a un archivo, Luna abre su carpeta y lo selecciona. También admite rutas `file://`, `--help` y `--version`.

```sh
cargo run -p luna -- /ruta/a/una/carpeta
```

En Linux, algunas vistas previas requieren programas externos: Poppler (`pdfinfo` y `pdftoppm`) para PDF, `ffprobe` y `ffmpeg` para contenido multimedia, LibreOffice para documentos de oficina y `mpv` para fragmentos de audio. Sin ellos, la función correspondiente no estará disponible. Encontrarás otras dependencias opcionales en la [guía de Linux](docs/LINUX.md).

## Guía de uso

### Navegar y organizar archivos

Abre una carpeta desde la vista principal o utiliza la barra lateral para acceder a ubicaciones y marcadores. Crea pestañas para mantener varias carpetas abiertas y usa el menú de vista para cambiar cómo se presentan los archivos. Con el panel dividido puedes trabajar con dos ubicaciones a la vez.

Selecciona archivos y utiliza el menú contextual o los atajos habituales para copiarlos, cortarlos, pegarlos o cambiarles el nombre. La búsqueda permite localizar archivos; desde el menú también puedes mostrar los archivos ocultos.

| Acción | Atajo |
| --- | --- |
| Nueva pestaña | `Ctrl+T` |
| Nueva ventana | `Ctrl+N` |
| Nueva carpeta | `Ctrl+Mayús+N` |
| Buscar | `Ctrl+F` |
| Ir a una carpeta | `Ctrl+P` |
| Mostrar archivos ocultos | `Ctrl+H` |
| Renombrar selección | `F2` |
| Cortar / copiar / pegar | `Ctrl+X` / `Ctrl+C` / `Ctrl+V` |
| Ajustes | `Ctrl+,` |

![Vista detallada de archivos](docs/capturas/nuevas/lista-retro.png)

### Panel dividido y columnas

Cambia la disposición desde los controles de la interfaz para explorar dos carpetas o recorrer una jerarquía en columnas.

![Panel dividido](docs/capturas/nuevas/pestañas-dividida.png)

![Vista en columnas](docs/capturas/nuevas/vista-columnas.png)

### Vista previa y terminal

La vista previa permite inspeccionar archivos sin abrir otra aplicación. La terminal integrada permite ejecutar comandos mientras trabajas con tus carpetas.

![Vista previa de un archivo](docs/capturas/nuevas/previa-retro-imagen.png)

![Terminal integrada](docs/capturas/terminal.png)

### Git, conexiones y ajustes

Luna muestra información de Git y ofrece una interfaz para conexiones remotas. En Ajustes puedes adaptar la apariencia y el comportamiento de la aplicación.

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
