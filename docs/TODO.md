# Luna para Windows (Rust): paridad con `luna-rust`

Qué hace la versión Rust de Linux (rama `luna-rust`, `docs/TODO.md` allí)
frente a esta, y qué queda por traer. Cada línea cita sus ID de requisitos
(`REQUISITOS-RUST.md` en la rama `luna-rust`).

**Regla para cada mejora:** nada que necesite Linux va en `luna-core` ni en
`luna-ui`; lo propio de Windows va tras `luna-platform` o `luna-integrations`
y, donde no aplica, la entrada se oculta en vez de romperse.

## Ya está (traído o propio de Windows)

- [x] Trabajos con progreso, conflictos y deshacer/rehacer como trabajos
  (`luna-core::ops`); el arreglo FALLO 16 (renombrado por lotes que
  intercambia nombres, vía nombres temporales REN-09) ya sale de
  `JobKind::Rename`, también al deshacer.
- [x] Portapapeles del sistema con corte de verdad (`CF_HDROP` +
  «Preferred DropEffect», `luna-platform::win`).
- [x] Menú de la cabecera con clic derecho (MNU-70/WIN-31) y editor del
  orden de botones en Ajustes, con arrastre (SET-14/15) — `luna-ui::header`.
- [x] Vista previa de documentos Office convertidos a PDF por LibreOffice;
  miniaturas del shell de Windows y, para fuentes, portadas de EPUB/cómics
  y primera página PDF, las de Luna (`luna-integrations::thumbs`).
- [x] Enlaces clicables en Markdown (PRV-39); punto de etiqueta junto al
  nombre (TAG-07); banda de selección en columnas (`gestures::Band` con
  nivel por columna); búsqueda por nombre y con ripgrep; `Ctrl+N` abre
  otro proceso.
- [x] Terminal integrada con shell de Windows y de WSL (`luna-term`).
- [x] **CLI (CLI-01…04)**: cada argumento abre una pestaña; un archivo abre
  su carpeta con él seleccionado; `file://` es una ruta; `--help`,
  `--version`; las demás opciones se ignoran (`crates/luna/src/main.rs`,
  `luna-ui::run`).
- [x] **PAN-42**: las carpetas desplegadas del Árbol y las de las columnas
  se vigilan además de la del panel (`sync_extra_watches` en `app.rs`,
  apoyándose en el `DirWatcher` con recuento de `luna-core::watch`).
- [x] **CLP**: el clip de 30 s suena ya en la vista previa, con el trozo del
  medio, fundidos de entrada/salida y apagado con rampa, vía
  `luna_platform::AudioClip` (MediaPlayer; el remuestreo lo hace el grafo
  de audio de Windows). `behavior/previewAudio` lo gobierna. Equivale al
  `luna-media::{clip,sound,player}` de `luna-rust` sin cpal ni PipeWire.
- [x] **Filtros de fecha y tamaño en el panel Buscar** (MOD-47/48, PAN-67):
  botón «Filtros» con los mismos tipos que `view::Filter`, aplicados a lo
  mostrado sin volver a buscar (SRCH-17). De paso, `date_limit` pasó a
  días de calendario (como `luna-rust`), no de 7×24 h.
- [x] **ICO-24**: «Mover a ▸» y «Copiar a ▸» dibujan el icono del sitio,
  como la barra lateral (`Mark::Paint` en `menus.rs`).
- [x] **Caché en disco de las miniaturas propias** en
  `%LOCALAPPDATA%\Luna\thumbnails` (clave: ruta + modificación + lado),
  para fuentes, portadas y PDF/oficina que genera Luna; las del shell
  siguen siendo del shell. Modelo: `luna-media::cache`.

- [x] **Explorador predeterminado**, a elección de cada usuario en Ajustes ›
  Comportamiento: carpetas y unidades por un lado y `Win+E` por otro
  (`luna-platform::default_manager`). Solo escribe en el registro del usuario
  y al quitarlo deja lo que había.
  Windows 11 (visto en la 26200.10253) ya no mira esa acción al pulsar
  `Win+E`: avisa a una ventana que el Explorador apunta en
  `Explorer\SessionInfo\<sesión>\DirectLaunchHandlers` unos segundos después
  de iniciar sesión. Si se quita ese dato vuelve a mirarla, así que Luna lo
  quita al abrirse y, sin ventana, al iniciar sesión (`--free-win-e`).
- [x] **Una sola ventana**: lo que se abre desde fuera va a una pestaña de la
  última ventana usada (`luna-platform::instance`); `Ctrl+N` y
  `--new-window` abren otra, y también `luna` sin parámetros.
- [x] **Instalador** en Archivos de programa (`packaging/windows`).
- [x] Las rutas de la línea de órdenes llegan como las entiende el Shell: sin
  `\\?\`, con el que fallaban la papelera, las miniaturas y el arrastre.

## Por hacer en Windows

- [ ] Pegar y soltar archivos virtuales (adjuntos de Outlook, por ejemplo).
- [ ] Móviles y cámaras por USB (MTP).
- [ ] Vídeo en la vista previa sin instalar `ffmpeg`.
- [ ] Diseños de ajuste de Windows 11 en el botón de maximizar.
- [ ] Menú «Nuevo» con las plantillas de cada programa.

## Por traer de `luna-rust`

- [ ] **Tests de ventana estilo `egui_kittest` por flujo**: ya hay de
  selección/renombrado/undo/conflictos y el del CLI; faltan los del panel
  Buscar (filtros) y de la preferencia de vigilar árbol/columnas en la
  ventana (PAN-42 tiene test de la lógica, no de la ventana).
- [ ] **Selección como lógica pura en `luna-core`** (modelo:
  `luna-core::select` de `luna-rust`): hoy vive en `pane.rs`/`gestures.rs`
  con la UI. Refactor con riesgo; hacerlo cuando se toque esa zona.
- [ ] **i18n partido por módulo** (modelo: `i18n_ui_*` en `luna-rust`):
  hoy un solo `luna-core::i18n`. Cosmético hasta que crezca.

## Red en Windows

- [x] Diálogo SMB desde el menú de Luna y la sección Red. La barra de ruta
  acepta direcciones UNC y `smb://servidor/recurso`. Windows se encarga de
  pedir las credenciales. Luna guarda las direcciones recientes.
- [x] La barra lateral muestra los recursos de red conectados y permite
  abrirlos, añadirlos a marcadores y desconectarlos.
- [x] Navegación SFTP con el cliente SSH de Windows y terminal SSH en la carpeta
  remota. También se pueden abrir servidores FTP y FTPS.
- [x] Descubrimiento de servidores SFTP en la red local mediante DNS-SD.
- [ ] Probar las conexiones con un NAS y el descubrimiento con Luna Android.

## Funciones propias de Linux

Selector portal (`--chooser`), carpetas `admin:///` con pkexec, GVFS,
Avahi, espacios de Hyprland, nodo PipeWire `luna-preview` y arrastre
Wayland (`luna-dnd`).

## Antes de llamarlo 1.0

- [~] CI en `windows-latest` (workflow añadido; verde en cuanto corra en GitHub).
- [ ] Que `cargo test` siga sin pantalla: nada de tests que necesiten el
  escritorio interactivo salvo los marcados `#[ignore]`.
