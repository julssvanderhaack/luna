# Luna · Plan de mejoras de 0.9.0 a 1.0

Propuesta del 21 de diciembre de 2026 basada en la revisión de Luna 0.9.0 en Linux. La 0.9.3 pasa las pruebas automáticas en Linux y Windows; queda pendiente probarla a mano en Windows.

| Versión propuesta | Objetivo | Resultado esperado |
| --- | --- | --- |
| 0.9.1 | Estabilidad | Proteger los archivos y recuperar operaciones parciales |
| 0.9.2 | Rendimiento | Agilizar movimientos y navegación por carpetas grandes |
| 0.9.3 | Productividad | Reducir los pasos para consultar archivos y retomar el trabajo |
| 1.0 | Pulido y distribución | Validar la experiencia en Linux y Windows |

## Punto de partida

El proyecto tiene 63.584 líneas de Rust distribuidas en siete crates. Conviene mantener la separación entre núcleo, interfaz, plataforma, herramientas, integraciones, terminal y ejecutable.

En la ejecución de `cargo test --workspace --locked` se registraron 376 pruebas superadas, 2 fallidas y 5 ignoradas. Una prueba de terminal requirió intervención para terminar. Clippy finalizó con advertencias.

## Verificación de los cambios en Linux

- La suite completa terminó sin intervención con 384 pruebas superadas, 0 fallidas y 7 ignoradas. Tres de las ignoradas se ejecutaron aparte con éxito, las dos de rendimiento y la de papelera con un perfil temporal.
- Se comprobó el ciclo de deshacer y rehacer una copia parcial con un socket Unix y un archivo normal. Un archivo ajeno añadido al destino después de copiar se conservó durante todo el ciclo.
- Clippy terminó con advertencias. Los flujos de Linux y Windows pasan en GitHub Actions con la 0.9.3.

## 0.9.1 · Estabilidad

| Prioridad | Tarea | Esfuerzo estimado | Evidencia |
| --- | --- | --- | --- |
| Crítica | Evitar que una copia incompleta permita borrar el origen | Medio | Prueba de regresión con un directorio sin permiso de acceso a sus hijos |
| Alta | Conservar permisos al fusionar carpetas | Bajo | Reproducido en Linux |
| Alta | Registrar operaciones parciales para deshacerlas | Medio | Reproducido en Linux |
| Alta | Evitar bloqueos al cerrar la terminal | Medio | Bloqueo intermitente durante las pruebas |
| Baja | Completar traducciones y revisar la prueba del icono | Bajo | Dos pruebas fallidas |

### Copia, movimiento y deshacer

Revisar [ops.rs](../crates/luna-core/src/ops.rs), [undo.rs](../crates/luna-core/src/undo.rs) y [other.rs](../crates/luna-platform/src/other.rs).

- [x] Propagar los errores al enumerar directorios y consultar metadatos. Marcar la copia como incompleta e informar de la ruta afectada.
- [x] Simular un error de lectura durante un movimiento con reemplazo. Comprobar que se conservan el origen y el destino anterior si falla la copia temporal.
- [x] Aplicar los permisos del origen solo a las carpetas nuevas. En la prueba de fusión, el destino pasó de `0700` a `0755`. Debe conservar `0700`.
- [x] Registrar los elementos creados correctamente aunque falle otro elemento. En la prueba con un archivo normal y un socket Unix, el archivo quedó copiado y el historial quedó vacío.
- [x] Verificar que deshacer una operación parcial conserva los archivos preexistentes y que rehacer solo repite las acciones completadas.

### Terminal y pruebas

- [x] Revisar el cierre de la pseudoterminal y la espera del proceso hijo en [lib.rs](../crates/luna-term/src/lib.rs) y [pty.rs](../crates/luna-term/src/pty.rs). La espera se hace en segundo plano en Unix. En Linux, si hay un descriptor de proceso disponible, se envía SIGHUP y se termina el intérprete si sigue activo al cabo de un segundo.
- [x] Añadir una prueba de cierre con tiempo límite y repetirla junto al resto de la suite.
- [x] Completar las traducciones inglesas de «En honor a mi gata siamesa Luna.», «Explorador de archivos ligero hecho en Rust.», «Pausar» y «Versión %1».
- [x] Revisar [la prueba del icono](../crates/luna-ui/src/logo.rs). El canal alfa del píxel central tras redimensionar mide 253 y la prueba exige 255. La prueba admite valores entre 250 y 255. Se conserva el recurso original.
- [x] Incorporar pruebas automáticas en Linux junto al [flujo de Windows](../.github/workflows/rust-windows.yml).

**Criterio de cierre.** Todas las pruebas activas terminan sin intervención. Las pruebas de regresión cubren errores de lectura, permisos, cancelación y deshacer parcial.

## 0.9.2 · Rendimiento

### Movimiento dentro del mismo sistema de archivos

Medición de referencia en Linux con una compilación de desarrollo, una carpeta de 20.000 archivos vacíos y cuatro repeticiones.

| Operación | Tiempo observado |
| --- | ---: |
| Movimiento mediante Luna | 125–392 ms |
| Renombrado directo del sistema | 0,019–0,024 ms |

El renombrado directo sirve de referencia para el coste mínimo de la operación. Antes del cambio, Luna recorría el árbol antes y después del movimiento. Ahora cuenta una unidad por origen y calcula el tamaño del árbol solo si tiene que copiarlo.

Con el mismo programa de medición en desarrollo, las cuatro repeticiones tras el cambio tardaron entre 0,115 y 0,347 ms. Los resultados dependen del equipo, del sistema de archivos y de la carga. También se probaron movimientos entre el disco local y /dev/shm con destino nuevo, reemplazo, deshacer y fallo durante la copia.

- [x] Evitar ambos recorridos cuando se pueda mover la carpeta directamente sin conflictos.
- [x] Mantener la gestión de conflictos, la cancelación, el progreso y el historial al mover entre dispositivos.
- [x] Repetir las mediciones en compilación de producción y registrar tiempos antes y después.

En la comparación final con el perfil `release`, la misma prueba del núcleo tardó entre 55,67 y 73,04 ms con el código de `cc9978b` y entre 0,065 y 0,234 ms tras la optimización. Se midió el trabajo completo de Luna sobre 20.000 archivos vacíos, sin incluir la creación de los archivos ni el repintado de la ventana. Este resultado corresponde al movimiento directo en un mismo sistema de archivos.

### Navegación y miniaturas

Revisar [views.rs](../crates/luna-ui/src/views.rs) y [thumbs.rs](../crates/luna-integrations/src/thumbs.rs).

- [x] Limitar el recorrido de la vista compacta a las columnas visibles.
- [x] Reutilizar la distribución de los iconos mientras se mantengan el contenido, la agrupación y el tamaño disponible.
- [x] Reducir las copias de estructuras durante el dibujado y priorizar las miniaturas visibles.
- [ ] Medir la apertura de carpetas reales de 10.000, 50.000 y 100.000 elementos, incluyendo lectura del disco, clasificación y carga de miniaturas.

**Criterio de cierre.** Documentar la mejora con mediciones comparables. Verificar que selección, desplazamiento, navegación por teclado y deshacer siguen funcionando.

### Resultados de la interfaz

Mediana por fotograma en milisegundos, en desarrollo y con ambos ejecutables en el mismo disco.

| Entradas | Iconos antes | Iconos después | Compacta antes | Compacta después |
| ---: | ---: | ---: | ---: | ---: |
| 10.000 | 1,63 | 1,24 | 2,61 | 2,11 |
| 50.000 | 4,23 | 2,47 | 6,07 | 3,35 |
| 100.000 | 7,41 | 3,98 | 10,21 | 4,80 |

Con 100.000 entradas, el primer fotograma pasó de 10,02 a 7,15 ms en iconos y de 14,63 a 10,55 ms en compacta. El pico de memoria residente de todo el proceso de prueba fue similar en ambas ejecuciones (93.740 y 93.724 KiB).

### Consumo en reposo y carga de miniaturas

Consumo de la ventana abierta y sin tocar durante 20 segundos, con el perfil `release`, en un `sway` sin pantalla. Se cuenta el procesador del proceso y de los programas que lanza.

| | Antes | Después |
| --- | ---: | ---: |
| Procesador | 110 ms | 0 ms |
| Veces que se despierta | 892 | 40 |

- [x] El hilo del arrastre de Wayland se despertaba 40 veces por segundo. Ahora duerme hasta que el compositor dice algo.
- [x] El tema y las unidades se miraban cada segundo y se lanzaba `gsettings` cada cinco. Ahora avisa el sistema.
- [x] Las miniaturas que llegan seguidas se pintan juntas. En una carpeta de 120 fotos de 3000 × 2000, en desarrollo y sin caché, los fotogramas bajaron de 220–227 a 81–98 y el procesador de 8,35–8,43 a 7,73–8,06 s. El tiempo total no se compara: el equipo estaba compilando otras cosas.
- [x] Al desplazarse se cancela también la miniatura empezada que ya no se ve. Si hay guardada una mayor, se reduce en vez de volver a leer el original.
- [x] En Linux, las miniaturas, las búsquedas y las comparaciones van con prioridad baja, salvo LibreOffice, que podría hacer esperar a la vista previa.
- [x] El vídeo de la vista previa se detiene si la ventana deja de verse.

### Repetir las mediciones

Las pruebas de rendimiento son manuales para que la velocidad del equipo no condicione el resultado de la integración continua.

```sh
cargo test --locked --release -p luna-core --lib rendimiento_mover_carpeta -- --ignored --nocapture
cargo test --locked -p luna-ui --lib rendimiento_vistas_grandes -- --ignored --nocapture
cargo test --locked -p luna-ui --lib rendimiento_carpeta_de_fotos -- --ignored --nocapture
```

La medición de interfaz usa entradas sintéticas en memoria. Registra el primer fotograma y la mediana de los 15 siguientes. La lectura del disco y la generación de las entradas quedan fuera del intervalo medido.

## 0.9.3 · Productividad

Revisar primero las funciones y atajos existentes para aprovechar lo que Luna ya ofrece.

- [x] Abrir una vista rápida con Espacio y cerrarla sin perder la selección. Con varios elegidos, las flechas pasan de uno a otro.
- [x] Incorporar una paleta de comandos con `Ctrl+Mayús+P`.
- [x] Permitir fijar pestañas y recuperar la última cerrada con `Ctrl+Mayús+T`.
- [x] Guardar espacios de trabajo con sus carpetas, pestañas y paneles, en `workspaces.toml`.
- [x] Mejorar la integración de la terminal con arrastre de rutas, sesiones por pestaña y sincronización de directorios.

**Criterio de cierre.** Comprobar los flujos con ratón y teclado, comprobar que los atajos respetan el foco de la terminal y verificar la restauración de sesiones tras reiniciar.

Los flujos están en [productividad_tests.rs](../crates/luna-ui/src/productividad_tests.rs), con la ventana entera, ratón y teclado simulados y un intérprete de verdad en Linux. La sesión completa (paneles, vistas, pestañas fijas y terminal a la vista) se guarda en `session.toml`. Los programas que hubiera en la terminal no se recuperan. En Windows pasan las pruebas automáticas; queda pendiente probarlo a mano.

### Funciones pendientes de priorizar

- [x] Búsqueda indexada en Linux con el índice del escritorio, en [linux_index.rs](../crates/luna-platform/src/linux_index.rs). Si no está instalado, se recorre la carpeta como antes. En Windows falta preguntar al suyo.
- [ ] Historial persistente de operaciones.
- [x] Indicador visual del espacio ocupado por carpetas, en [spaces.rs](../crates/luna-ui/src/spaces.rs). Viene desactivado. Mide en un hilo de prioridad baja solo lo que se ve y recuerda lo medido.
- [ ] Ampliación de la comparación y sincronización entre paneles.

## 1.0 · Pulido y distribución

- [ ] Unificar la apariencia de vistas, menús y diálogos.
- [ ] Revisar contraste, foco visible, accesibilidad y navegación por teclado.
- [ ] Comprobar la paridad entre Linux y Windows y documentar las diferencias en las [guías de Linux](LINUX.md) y [Windows](TODO.md).
- [x] Simplificar la instalación y explicar qué funciones dependen de herramientas externas: en Linux, [instalar.sh](../instalar.sh) y la [guía](LINUX.md#instalar).
- [ ] Probar la instalación desde cero y la actualización conservando los ajustes.

**Criterio de cierre.** Validar en ambos sistemas la instalación, navegación, copia, movimiento, papelera, deshacer, vista previa y terminal.

## Mantenimiento continuo

- [ ] Separar progresivamente navegación, pestañas, sesiones y gestión de operaciones en [app.rs](../crates/luna-ui/src/app.rs), que tiene 3.063 líneas.
- [ ] Revisar por responsabilidades los módulos de plataforma Windows, operaciones, archivos comprimidos y Git al trabajar en cada área.
- [ ] Corregir las advertencias de Clippy por módulo y añadir pruebas de regresión con cada corrección.

Ejecutar desde la raíz del repositorio para comprobar cada entrega.

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked
cargo build --release -p luna --locked
```
