//! Las pestañas y la vista dividida, con la ventana entera: abrir detrás (L10), cambiarlas de
//! sitio arrastrando (L09) y repartir el ancho entre los dos paneles (L11).

use crate::app::Action;
use crate::keys_tests::{Win, CTRL};
use crate::spots;
use egui::{pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2, ViewportCommand};
use luna_core::Location;

fn name(loc: &Location) -> String {
    loc.dir().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Las carpetas de las pestañas, en su orden.
pub fn order(w: &Win) -> Vec<String> {
    w.app.tabs.iter().map(|t| name(&t.panes[0].loc)).collect()
}

/// Con una pestaña detrás por cada carpeta.
pub fn with_tabs(files: &[&str], tabs: &[&str]) -> Win {
    let mut w = Win::new(files);
    for t in tabs {
        let to = Location::Dir(w.path(t));
        w.app.apply(&w.ctx.clone(), Action::GoNewTab(to));
    }
    w.until("las pestañas", |a| a.tabs.iter().all(|t| !t.panes[0].loading));
    w.send(vec![]);
    w
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

/// Coge lo que hay en `from` y lo lleva hasta `to`, sin soltar.
pub fn drag(w: &mut Win, from: Pos2, to: Pos2) {
    w.send(vec![Event::PointerMoved(from)]);
    w.send(vec![button(from, true)]);
    w.send(vec![Event::PointerMoved(from + (to - from) * 0.5)]);
    w.send(vec![Event::PointerMoved(to)]);
    w.send(vec![]);
    w.send(vec![]);
}

pub fn release(w: &mut Win, at: Pos2) {
    w.send(vec![button(at, false)]);
    w.send(vec![]);
    w.send(vec![]);
}

/// L10: las tres maneras de abrir en otra pestaña dejan donde se estaba.
#[test]
fn abrir_en_otra_pestana_no_mueve_de_la_carpeta() {
    let mut w = Win::new(&["una/", "dos/", "tres/", "una/a.txt", "dos/b.txt", "tres/c.txt"]);
    let home = w.app.pane().loc.clone();

    // Botón central.
    let at = w.at("una");
    w.click_with(at, PointerButton::Middle);
    assert_eq!((order(&w), w.app.cur_tab), (vec!["carpeta".into(), "una".to_string()], 0));

    // Ctrl+Intro.
    let at = w.at("dos");
    w.click(at);
    w.press(Key::Enter, CTRL);
    assert_eq!((w.app.tabs.len(), w.app.cur_tab), (3, 0), "{:?}", order(&w));

    // El menú.
    let at = w.at("tres");
    w.click_with(at, PointerButton::Secondary);
    let item = w.at("Abrir en pestaña nueva");
    w.click(item);
    assert_eq!((order(&w), w.app.cur_tab), (vec!["carpeta".into(), "una".into(), "dos".into(), "tres".to_string()], 0));
    assert_eq!(w.app.pane().loc, home);

    // Al elegirlas ya están listas.
    for (i, file) in [(1, "a.txt"), (2, "b.txt"), (3, "c.txt")] {
        w.app.apply(&w.ctx.clone(), Action::SelectTab(i));
        w.until("la pestaña", |a| !a.pane().loading && !a.pane().dirty);
        assert!(w.sees(file), "la pestaña {i} no enseña {file}");
    }
}

/// L09: cada pestaña se lleva arrastrando, con sus paneles, y así se recuerda.
#[test]
fn las_pestanas_se_cambian_de_sitio() {
    let mut w = with_tabs(&["una/", "dos/", "tres/"], &["una", "dos", "tres"]);
    w.app.apply(&w.ctx.clone(), Action::ToggleSplit);
    w.send(vec![]);
    let tabs = spots::all("pestaña");
    w.commands.clear();

    // La primera, hasta el sitio de la tercera: las otras le van haciendo hueco.
    let (from, to) = (tabs[0].center(), tabs[2].center());
    drag(&mut w, from, to);
    assert_eq!(order(&w), ["una", "dos", "carpeta", "tres"]);
    release(&mut w, to);
    assert_eq!(order(&w), ["una", "dos", "carpeta", "tres"]);
    assert_eq!((w.app.cur_tab, w.app.tab().panes.len()), (2, 2), "se lleva sus dos paneles y sigue siendo la de ahora");
    assert!(!w.commands.contains(&ViewportCommand::StartDrag), "arrastra la ventana");
    w.app.save_settings();
    let saved: Vec<_> = w.app.s.session_tabs.iter().map(|u| name(&Location::parse(u).unwrap())).collect();
    assert_eq!(saved, ["una", "dos", "carpeta", "tres"]);

    // Y de vuelta, pasándose del principio.
    let tabs = spots::all("pestaña");
    let (from, to) = (tabs[2].center(), pos2(2.0, tabs[2].center().y));
    drag(&mut w, from, to);
    release(&mut w, to);
    assert_eq!((order(&w), w.app.cur_tab), (vec!["carpeta".into(), "una".into(), "dos".into(), "tres".to_string()], 0));

    // Suelta, ya no se mueve sola; y un clic sigue eligiendo.
    let tabs = spots::all("pestaña");
    w.send(vec![Event::PointerMoved(tabs[3].center())]);
    w.send(vec![]);
    assert_eq!(order(&w), ["carpeta", "una", "dos", "tres"]);
    w.click(tabs[1].center());
    assert_eq!((order(&w), w.app.cur_tab), (vec!["carpeta".into(), "una".into(), "dos".into(), "tres".to_string()], 1));
}

/// Con más de las que caben, al llevar una al borde la fila corre.
#[test]
fn arrastrando_al_borde_la_fila_corre() {
    let many: Vec<&str> = (0..14).map(|i| ["una", "dos", "tres"][i % 3]).collect();
    let mut w = with_tabs(&["una/", "dos/", "tres/"], &many);
    let first = spots::all("pestaña")[0];
    let edge = pos2(spots::one("pestañas-después").left() - 2.0, first.center().y);
    drag(&mut w, first.center(), edge);
    for _ in 0..300 {
        w.send(vec![]);
    }
    release(&mut w, edge);
    assert_eq!((order(&w).last().map(String::as_str), w.app.cur_tab), (Some("carpeta"), 14), "{:?}", order(&w));
}

/// L11: la raya entre los paneles se arrastra, aguanta los cambios de tamaño y tiene tope.
#[test]
fn el_ancho_de_los_paneles() {
    let mut w = Win::new(&["informe.txt", "notas.md"]);
    w.press(Key::F3, Modifiers::NONE);
    w.until("los dos paneles", |a| a.tab().panes.iter().all(|p| !p.loading && !p.dirty));
    w.send(vec![]);
    let widths = |w: &Win| (w.app.tab().panes[0].area.width(), w.app.tab().panes[1].area.width());
    let (a, b) = widths(&w);
    assert!((a - b).abs() <= 2.0, "de serie, iguales: {a} y {b}");

    let grip = spots::one("borde-paneles").center();
    let to = grip + vec2(120.0, 0.0);
    drag(&mut w, grip, to);
    release(&mut w, to);
    let (wide, narrow) = widths(&w);
    assert!((wide - a - 120.0).abs() <= 3.0 && (b - narrow - 120.0).abs() <= 3.0, "de {a}+{b} a {wide}+{narrow}");

    // La ventana cambia de tamaño y la proporción se mantiene.
    let part = wide / (wide + narrow);
    w.size = vec2(1400.0, 700.0);
    w.send(vec![]);
    w.send(vec![]);
    let (x, y) = widths(&w);
    assert!((x / (x + y) - part).abs() < 0.01, "{x} y {y}");

    // En una ventana estrecha ninguno desaparece.
    w.size = vec2(640.0, 420.0);
    w.send(vec![]);
    w.send(vec![]);
    let (x, y) = widths(&w);
    assert!(x > 80.0 && y > 80.0, "{x} y {y}");
    w.size = vec2(1100.0, 700.0);
    w.send(vec![]);

    // Por mucho que se tire, al otro le queda sitio.
    for end in [2.0, 1098.0] {
        let grip = spots::one("borde-paneles").center();
        let to = pos2(end, grip.y);
        drag(&mut w, grip, to);
        release(&mut w, to);
        let (x, y) = widths(&w);
        assert!(x >= 219.0 && y >= 219.0, "{x} y {y}");
    }

    // Se sigue trabajando en los dos.
    for pane in [0, 1] {
        let area = w.app.tab().panes[pane].area;
        w.click(pos2(area.center().x, area.bottom() - 20.0));
        assert_eq!(w.app.tab().active, pane);
    }

    // Doble clic: iguales otra vez (tras una pausa, para que no cuenten los clics de antes).
    w.pause();
    let grip = spots::one("borde-paneles").center();
    w.click(grip);
    w.click(grip);
    w.send(vec![]);
    let (x, y) = widths(&w);
    assert!((x - y).abs() <= 2.0, "{x} y {y}");
}

/// Lo que se abre desde fuera llega a esta ventana: una pestaña más, delante y con lo suyo elegido.
#[test]
fn lo_de_fuera_va_a_una_pestana() {
    let mut w = Win::new(&["una/", "una/a.txt", "una/b.txt", "una/c.txt"]);
    let (una, ctx) = (w.path("una"), w.ctx.clone());
    w.app.arrived(&ctx, vec![(Location::Dir(una.clone()), vec![una.join("a.txt"), una.join("c.txt")])]);
    w.until("lo elegido", |a| a.pane().selection().len() == 2);
    assert_eq!((order(&w), w.app.cur_tab), (vec!["carpeta".into(), "una".to_string()], 1));
    assert_eq!(w.chosen(), ["a.txt", "c.txt"]);
    // Sin nada concreto, la carpeta personal.
    w.app.arrived(&ctx, vec![]);
    assert_eq!((w.app.tabs.len(), w.app.cur_tab), (3, 2));
    assert_eq!(w.app.pane().loc, Location::Dir(w.app.kf.home.clone()));
}
