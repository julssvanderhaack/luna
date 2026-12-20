# Luna

Explorador de archivos ligero escrito en Rust para Windows y Linux.

<p align="center">
  <img src="new_logo.png" alt="Luna sobre la luna" width="256">
</p>

## Capturas

Las capturas de la interfaz se encuentran en [`docs/capturas`](docs/capturas).
La guía de Linux de la implementación actual está en [`docs/LINUX.md`](docs/LINUX.md);
el estado y las funcionalidades pendientes de Windows están en [`docs/TODO.md`](docs/TODO.md).

## Funciones principales

- Vistas de iconos, compacta, lista detallada, árbol y columnas.
- Pestañas, panel dividido, barra lateral y marcadores.
- Copiar, mover, renombrar por lotes, deshacer y rehacer.
- Papelera, enlaces, etiquetas, búsqueda y terminal integrada.
- Vista previa de imágenes, PDF, texto, documentos y multimedia.
- Integración con Git y servicios remotos.
- Temas e interfaz traducida.

## Compilar

Requisitos generales:

- Rust actual con Cargo.
- Linux: una sesión Wayland o X11 y las bibliotecas necesarias para la interfaz.
- Windows: toolchain Rust compatible con MSVC.

```sh
cargo build --release -p luna
```

El ejecutable se genera en `target/release/luna` en Linux y
`target\release\luna.exe` en Windows.

## Pruebas

```sh
cargo test --workspace
```

Linux necesita una sesión gráfica para las pruebas de interfaz; las pruebas
marcadas como interactivas pueden ignorarse fuera de escritorios.
