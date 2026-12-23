//! Los gestos de la lista de archivos en cada vista, sobre una carpeta temporal: elegir, abrir
//! carpetas, cambiar el nombre, ordenar, desplegar y el menú del clic derecho.

use crate::app::{Action, LunaApp};
use crate::keys_tests::{Win, CTRL};
use crate::spots;
use egui::{pos2, Event, Key, Modifiers, PointerButton, Pos2, Rect};
use luna_core::Location;

const VIEWS: [i64; 6] = [0, 1, 2, 3, 4, 5];

fn window(mode: i64) -> Win {
    let mut w = Win::new(&["fotos/", "fotos/playa.jpg", "viajes/", "informe.txt", "notas.md"]);
    w.app.s.sidebar_visible = false;
    w.app.apply(&w.ctx.clone(), Action::SetView(mode));
    w.send(vec![]);
    w
}

/// Lo que se lee en la zona de los archivos.
fn seen(w: &mut Win) -> Vec<(String, Rect)> {
    w.send(vec![]);
    let all = w.send(vec![]);
    let files = spots::one("archivos");
    all.into_iter().filter(|(_, r)| files.contains(r.center())).collect()
}

fn at(w: &mut Win, text: &str) -> Pos2 {
    let all = seen(w);
    all.iter().find(|(s, _)| s == text).unwrap_or_else(|| panic!("no se ve «{text}»: {all:?}")).1.center()
}

fn click_with(w: &mut Win, text: &str, m: Modifiers) {
    let pos = at(w, text);
    w.send(vec![Event::ModifiersChanged(m)]);
    w.click(pos);
    w.send(vec![Event::ModifiersChanged(Modifiers::NONE)]);
}

fn double_click(w: &mut Win, text: &str) {
    let pos = at(w, text);
    w.pause();
    let ev = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for events in [vec![Event::PointerMoved(pos)], vec![ev(true)], vec![ev(false)], vec![ev(true)], vec![ev(false)], vec![]] {
        w.send(events);
    }
}

fn opened(dir: &'static str) -> impl Fn(&LunaApp) -> bool {
    move |a| a.pane().loc.dir().is_some_and(|d| d.ends_with(dir)) && !a.pane().loading && !a.pane().dirty
}

fn chosen(w: &Win) -> Vec<String> {
    let mut v = w.chosen();
    v.sort();
    v
}

#[test]
fn elegir() {
    for mode in VIEWS {
        let mut w = window(mode);
        click_with(&mut w, "notas.md", Modifiers::NONE);
        assert_eq!(chosen(&w), ["notas.md"], "vista {mode}");
        click_with(&mut w, "fotos", CTRL);
        assert_eq!(chosen(&w), ["fotos", "notas.md"], "vista {mode}");
        click_with(&mut w, "fotos", CTRL);
        assert_eq!(chosen(&w), ["notas.md"], "vista {mode}");
        // Con Mayús, desde la última hasta ella.
        click_with(&mut w, "viajes", Modifiers::NONE);
        click_with(&mut w, "notas.md", Modifiers::SHIFT);
        assert_eq!(chosen(&w), ["informe.txt", "notas.md", "viajes"], "vista {mode}");
        // Y en el hueco, ninguna.
        let files = spots::one("archivos");
        w.click(pos2(files.right() - 30.0, files.bottom() - 30.0));
        assert!(chosen(&w).is_empty(), "vista {mode}: {:?}", chosen(&w));
    }
}

#[test]
fn abrir_carpetas() {
    for mode in VIEWS {
        let mut w = window(mode);
        double_click(&mut w, "fotos");
        w.until("la carpeta, con doble clic", opened("fotos"));
        assert_eq!(w.names(), ["playa.jpg"], "vista {mode}");
        w.press(Key::Backspace, Modifiers::NONE);
        w.until("la de antes", opened("carpeta"));
        click_with(&mut w, "viajes", Modifiers::NONE);
        w.press(Key::Enter, Modifiers::NONE);
        w.until("la carpeta, con Intro", opened("viajes"));
        w.press(Key::ArrowLeft, Modifiers::ALT);
        w.until("la de antes", opened("carpeta"));
        // Con el botón central, en otra pestaña y sin irse de esta.
        let pos = at(&mut w, "fotos");
        w.click_with(pos, PointerButton::Middle);
        assert_eq!((w.app.tabs.len(), w.app.cur_tab), (2, 0), "vista {mode}");
        assert!(matches!(&w.app.tabs[1].panes[0].loc, Location::Dir(d) if d.ends_with("fotos")), "vista {mode}");
    }
}

#[test]
fn cambiar_el_nombre() {
    for mode in VIEWS {
        let mut w = window(mode);
        let dir = w.tmp.path().join("carpeta");
        click_with(&mut w, "notas.md", Modifiers::NONE);
        // Esc lo deja como estaba.
        w.press(Key::F2, Modifiers::NONE);
        w.send(vec![Event::Text("otra".into())]);
        w.press(Key::Escape, Modifiers::NONE);
        assert!(w.app.pane().rename.is_none() && dir.join("notas.md").exists(), "vista {mode}");
        // Lo que se escribe cambia solo el nombre, sin la extensión.
        w.press(Key::F2, Modifiers::NONE);
        w.send(vec![Event::Text("apuntes".into())]);
        w.press(Key::Enter, Modifiers::NONE);
        w.until("el nombre nuevo", |a| a.pane().rename.is_none() && a.pane().entries.iter().any(|e| e.display == "apuntes.md"));
        assert!(dir.join("apuntes.md").exists() && !dir.join("notas.md").exists(), "vista {mode}");
        at(&mut w, "apuntes.md");
    }
}

/// En Linux, un guion con permiso de ejecución se ejecuta al abrirlo, y un editor se elige en
/// «Abrir con». Sin el permiso es un texto más.
#[cfg(target_os = "linux")]
#[test]
fn lo_ejecutable_se_ejecuta() {
    use std::os::unix::fs::PermissionsExt;
    let mut w = window(2);
    let file = w.path("informe.txt");
    std::fs::write(&file, "#!/bin/sh\n").unwrap();
    double_click(&mut w, "informe.txt");
    assert_eq!((w.app.launched.len(), w.app.ran.len()), (1, 0));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    double_click(&mut w, "informe.txt");
    assert_eq!((w.app.launched.len(), &w.app.ran[..]), (1, &[file.clone()][..]));
    let pos = at(&mut w, "informe.txt");
    w.click_with(pos, PointerButton::Secondary);
    at(&mut w, "Abrir con");
    assert!(!w.sees("Más opciones de Windows") && !w.sees("Ejecutar como administrador"));
    let run = at(&mut w, "Ejecutar");
    w.click(run);
    assert_eq!((w.app.launched.len(), w.app.ran.len()), (1, 2));
}

#[test]
fn el_menu_de_un_archivo() {
    for mode in VIEWS {
        let mut w = window(mode);
        click_with(&mut w, "fotos", Modifiers::NONE);
        let pos = at(&mut w, "notas.md");
        w.click_with(pos, PointerButton::Secondary);
        assert_eq!(chosen(&w), ["notas.md"], "vista {mode}");
        for t in ["Abrir con", "Copiar", "Copiar a", "Renombrar…", "Mover a la papelera", "Etiqueta"] {
            at(&mut w, t);
        }
        let rename = at(&mut w, "Renombrar…");
        w.click(rename);
        assert!(w.app.pane().rename.is_some(), "vista {mode}");
        w.press(Key::Escape, Modifiers::NONE);
        // El del hueco es el de la carpeta.
        let files = spots::one("archivos");
        w.click_with(pos2(files.right() - 300.0, files.bottom() - 20.0), PointerButton::Secondary);
        for t in ["Nueva carpeta", "Seleccionar todo", "Vista"] {
            at(&mut w, t);
        }
    }
}

#[test]
fn los_encabezados_ordenan() {
    let mut w = window(3);
    assert_eq!(w.names(), ["fotos", "viajes", "informe.txt", "notas.md"]);
    click_with(&mut w, "Nombre", Modifiers::NONE);
    w.until("el orden al revés", |a| !a.pane().dirty);
    assert_eq!(w.names(), ["viajes", "fotos", "notas.md", "informe.txt"]);
    std::fs::write(w.tmp.path().join("carpeta").join("notas.md"), "más largo que los demás").unwrap();
    w.app.apply(&w.ctx.clone(), Action::Refresh);
    w.until("el listado", |a| !a.pane().loading && !a.pane().dirty);
    click_with(&mut w, "Tamaño", Modifiers::NONE);
    w.until("el orden por tamaño", |a| !a.pane().dirty);
    let names = w.names();
    let pos = |n: &str| names.iter().position(|x| x == n).unwrap();
    let up = !w.app.s.sort_descending;
    assert_eq!(pos("informe.txt") < pos("notas.md"), up, "{names:?}");
}

#[test]
fn el_arbol_y_las_columnas_ensenan_lo_de_dentro() {
    let mut w = window(4);
    let folder = at(&mut w, "fotos");
    w.click(spots::all("desplegar")[0].center());
    w.until("lo de dentro", |a| a.pane().visible.len() == 5 && !a.pane().dirty);
    let inside = at(&mut w, "playa.jpg");
    assert!(inside.y > folder.y && inside.y < at(&mut w, "viajes").y);
    click_with(&mut w, "fotos", Modifiers::NONE);
    w.press(Key::ArrowLeft, Modifiers::NONE);
    w.until("plegada", |a| a.pane().visible.len() == 4 && !a.pane().dirty);

    let mut w = window(5);
    let folder = at(&mut w, "fotos");
    w.click(folder);
    w.until("la columna", |a| a.pane().columns.first().is_some_and(|c| !c.loading));
    let inside = at(&mut w, "playa.jpg");
    assert!(inside.x > folder.x + 150.0);
    // Un archivo cierra la de detrás.
    click_with(&mut w, "notas.md", Modifiers::NONE);
    assert!(w.app.pane().columns.is_empty());
}

#[test]
fn dos_paneles() {
    let mut w = window(2);
    w.press(Key::F3, Modifiers::NONE);
    w.until("el otro panel", |a| a.tab().panes.len() == 2 && a.tab().panes.iter().all(|p| !p.loading && !p.dirty));
    let names = seen(&mut w);
    let both: Vec<Pos2> = names.iter().filter(|(s, _)| s == "notas.md").map(|x| x.1.center()).collect();
    assert_eq!(both.len(), 2, "{names:?}");
    for (i, pos) in both.into_iter().enumerate() {
        w.click(pos);
        assert_eq!(w.app.tab().active, i);
        assert_eq!(chosen(&w), ["notas.md"]);
    }
    // F6 pasa al otro.
    w.press(Key::F6, Modifiers::NONE);
    assert_eq!(w.app.tab().active, 0);
}

/// Mide la interfaz sin incluir la lectura del disco. Ejecutar con --ignored --nocapture.
#[test]
#[ignore = "medición manual de rendimiento"]
fn rendimiento_vistas_grandes() {
    use std::time::Instant;
    for n in [10_000, 50_000, 100_000] {
        for mode in [0, 1] {
            let mut w = window(mode);
            let p = w.app.pane_mut();
            let dir = p.loc.dir().unwrap().to_path_buf();
            let group = p.visible[0].1.clone();
            p.entries = (0..n).map(|i| {
                let name = format!("archivo-{i:06}.txt");
                luna_core::Entry::broken(name.clone().into(), dir.join(name))
            }).collect();
            p.base_len = n;
            p.visible = (0..n).map(|i| (i, group.clone())).collect();
            let start = Instant::now();
            w.send(vec![]);
            let first = start.elapsed();
            let mut frames = Vec::new();
            for _ in 0..15 {
                let start = Instant::now();
                w.send(vec![]);
                frames.push(start.elapsed());
            }
            frames.sort();
            assert_eq!(w.app.pane().visible.len(), n);
            assert!((1..500).contains(&w.app.pane().drawn.len()));
            println!("vista={mode} elementos={n} primer fotograma={first:?} mediana={:?}", frames[7]);
        }
    }
}
