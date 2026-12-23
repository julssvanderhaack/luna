//! Los gestos en cada vista, con Luna entera y sin ventana de verdad: el recuadro de elegir, los
//! botones de atrás y adelante, la rueda, los dos dedos, el menú pedido con el teclado y por
//! dónde se queda cada carpeta.

use crate::app::{Action, LunaApp};
use crate::keys_tests::{Win, CTRL};
use crate::spots;
use egui::{pos2, vec2, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Vec2};

const VIEWS: [i64; 6] = [0, 1, 2, 3, 4, 5];

pub fn window(mode: i64, files: &[&str]) -> Win {
    let mut w = Win::new(files);
    w.app.s.sidebar_visible = false;
    w.app.apply(&w.ctx.clone(), Action::SetView(mode));
    w.send(vec![]);
    w.send(vec![]);
    w
}

pub fn few(mode: i64) -> Win {
    window(mode, &["fotos/", "fotos/playa.jpg", "viajes/", "informe.txt", "notas.md"])
}

fn many(mode: i64) -> Win {
    let names: Vec<String> = (0..300).map(|i| format!("b{i:03}.txt")).collect();
    window(mode, &names.iter().map(|s| s.as_str()).collect::<Vec<_>>())
}

/// Dónde se lee ese nombre en la zona de los archivos.
pub fn at(w: &mut Win, text: &str) -> Pos2 {
    w.send(vec![]);
    let files = spots::one("archivos");
    let all = w.send(vec![]);
    all.iter().find(|(s, r)| s == text && files.contains(r.center())).unwrap_or_else(|| panic!("no se ve «{text}»: {all:?}")).1.center()
}

fn button(pos: Pos2, button: PointerButton, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton { pos, button, pressed, modifiers }
}

/// Pulsa en `from` y arrastra hasta `to`, sin soltar.
pub fn drag(w: &mut Win, from: Pos2, to: Pos2, m: Modifiers) {
    w.pause();
    w.send(vec![Event::ModifiersChanged(m), Event::PointerMoved(from)]);
    w.send(vec![button(from, PointerButton::Primary, true, m)]);
    for t in [0.2, 0.6, 1.0] {
        w.send(vec![Event::PointerMoved(from + (to - from) * t)]);
    }
    w.send(vec![]);
}

pub fn drop_at(w: &mut Win, at: Pos2, m: Modifiers) {
    w.send(vec![button(at, PointerButton::Primary, false, m)]);
    w.send(vec![Event::ModifiersChanged(Modifiers::NONE)]);
}

fn wheel(w: &mut Win, unit: MouseWheelUnit, delta: Vec2, modifiers: Modifiers) {
    w.send(vec![Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers }]);
}

/// Deja que la lista se pare (egui suaviza la rueda).
fn settle(w: &mut Win) {
    let mut still = 0;
    for _ in 0..300 {
        let before = w.app.pane().offset;
        w.send(vec![]);
        still = if w.app.pane().offset == before { still + 1 } else { 0 };
        if still == 4 {
            return;
        }
    }
    panic!("no para");
}

/// Desplaza la lista tantos puntos.
fn scroll(w: &mut Win, by: f32) {
    let files = spots::one("archivos");
    // Sobre la primera columna, en la vista Columnas.
    w.send(vec![Event::PointerMoved(pos2(files.left() + 120.0, files.center().y))]);
    wheel(w, MouseWheelUnit::Point, vec2(0.0, -by), Modifiers::NONE);
    settle(w);
}

fn chosen(w: &Win) -> Vec<String> {
    let mut v = w.chosen();
    v.sort();
    v
}

fn inside(dir: &str) -> impl Fn(&LunaApp) -> bool + '_ {
    move |a| a.pane().loc.dir().is_some_and(|d| d.ends_with(dir)) && !a.pane().loading && !a.pane().dirty
}

/// Un hueco al final de los archivos.
fn corner() -> Pos2 {
    let files = spots::one("archivos");
    pos2(files.right() - 30.0, files.bottom() - 30.0)
}

// ---------------------------------------------------------------------------
// El recuadro

#[test]
fn el_recuadro_elige_lo_que_toca() {
    for mode in VIEWS {
        let mut w = few(mode);
        let to = at(&mut w, "informe.txt");
        let from = corner();
        drag(&mut w, from, to, Modifiers::NONE);
        assert_eq!(chosen(&w), ["informe.txt", "notas.md"], "vista {mode}");
        assert_eq!(spots::all("recuadro"), [Rect::from_two_pos(from, to)], "vista {mode}");
        // Al encogerlo, lo que ya no toca deja de estar elegido.
        w.send(vec![Event::PointerMoved(from - vec2(2.0, 2.0))]);
        assert!(chosen(&w).is_empty(), "vista {mode}");
        w.send(vec![Event::PointerMoved(to)]);
        drop_at(&mut w, to, Modifiers::NONE);
        assert_eq!(chosen(&w), ["informe.txt", "notas.md"], "vista {mode}");
        assert!(w.app.pane().band.is_none() && spots::all("recuadro").is_empty(), "vista {mode}");
        // Nada se ha movido ni abierto.
        assert!(w.app.dragged.is_empty() && w.app.launched.is_empty());
        assert_eq!(w.app.pane().loc.dir(), Some(w.tmp.path().join("carpeta").as_path()));
    }
}

#[test]
fn con_ctrl_cambia_con_mayus_suma_y_esc_lo_deja() {
    let shift = Modifiers::SHIFT;
    for mode in VIEWS {
        let mut w = few(mode);
        let before = |w: &mut Win| {
            w.pause();
            w.pick("fotos");
            let notes = at(w, "notas.md");
            w.pause();
            w.send(vec![Event::ModifiersChanged(CTRL)]);
            w.click(notes);
            w.send(vec![Event::ModifiersChanged(Modifiers::NONE)]);
            assert_eq!(chosen(w), ["fotos", "notas.md"], "vista {mode}");
        };
        for (m, want) in [(CTRL, vec!["fotos", "informe.txt"]), (shift, vec!["fotos", "informe.txt", "notas.md"])] {
            before(&mut w);
            let to = at(&mut w, "informe.txt");
            drag(&mut w, corner(), to, m);
            drop_at(&mut w, to, m);
            assert_eq!(chosen(&w), want, "vista {mode}, {m:?}");
        }
        before(&mut w);
        let to = at(&mut w, "informe.txt");
        drag(&mut w, corner(), to, Modifiers::NONE);
        assert_eq!(chosen(&w), ["informe.txt", "notas.md"], "vista {mode}");
        w.press(Key::Escape, Modifiers::NONE);
        drop_at(&mut w, to, Modifiers::NONE);
        assert_eq!(chosen(&w), ["fotos", "notas.md"], "vista {mode}");
    }
}

/// En las listas llenas no queda hueco debajo: vale el de cada fila. Por el nombre se coge el
/// archivo.
#[test]
fn en_el_hueco_de_una_fila() {
    for mode in [1, 2, 3, 4, 5] {
        let mut w = few(mode);
        let (from, to) = (at(&mut w, "viajes"), at(&mut w, "informe.txt"));
        let gap = vec2(90.0, 0.0);
        drag(&mut w, from + gap, to + gap, Modifiers::NONE);
        drop_at(&mut w, to + gap, Modifiers::NONE);
        assert_eq!(chosen(&w), ["informe.txt", "viajes"], "vista {mode}");
        assert!(w.app.dragged.is_empty(), "vista {mode}");
        // De una fila ya elegida se tira de todo lo elegido; del nombre de otra, solo de ella.
        drag(&mut w, from + gap, to + vec2(150.0, 200.0), Modifiers::NONE);
        drop_at(&mut w, to, Modifiers::NONE);
        assert_eq!(std::mem::take(&mut w.app.dragged), [w.path("viajes"), w.path("informe.txt")], "vista {mode}");
        let notes = at(&mut w, "notas.md");
        drag(&mut w, notes, notes + vec2(80.0, 120.0), Modifiers::NONE);
        drop_at(&mut w, notes, Modifiers::NONE);
        assert_eq!(std::mem::take(&mut w.app.dragged), [w.path("notas.md")], "vista {mode}");
        assert_eq!(chosen(&w), ["notas.md"], "vista {mode}");
    }
}

/// En la vista de iconos, cada elemento es solo su icono y su nombre (PAN-16).
#[test]
fn entre_dos_iconos_es_hueco() {
    let mut w = few(0);
    let (a, b) = (at(&mut w, "fotos"), at(&mut w, "viajes"));
    let gap = pos2((a.x + b.x) * 0.5, a.y - 40.0);
    w.click(gap);
    assert!(chosen(&w).is_empty());
    // Empieza en el hueco y solo toca el icono de la derecha, no su nombre.
    drag(&mut w, gap, pos2(b.x - 20.0, gap.y + 10.0), Modifiers::NONE);
    drop_at(&mut w, b, Modifiers::NONE);
    assert_eq!(chosen(&w), ["viajes"]);
    assert!(w.app.dragged.is_empty());
    w.click_with(gap, PointerButton::Secondary);
    assert!(w.sees("Nueva carpeta") && !w.sees("Cortar"));
}

/// Por debajo del borde la lista va pasando, y sigue elegido todo desde donde se empezó.
#[test]
fn mas_alla_del_borde_la_lista_pasa() {
    for mode in [0, 2, 4, 5] {
        let mut w = many(mode);
        let files = spots::one("archivos");
        let from = if mode == 0 { w.app.pane().drawn[0].1.left_top() + vec2(1.0, 1.0) } else { at(&mut w, "b002.txt") + vec2(110.0, 0.0) };
        let first = if mode == 0 { 0 } else { 2 };
        // En columnas la lista no llega tan a la derecha.
        let right = if mode == 0 { files.right() - 40.0 } else { from.x + 20.0 };
        drag(&mut w, from, pos2(right, files.bottom() + 40.0), Modifiers::NONE);
        for _ in 0..150 {
            w.send(vec![]);
        }
        let (moved, n) = (w.app.pane().offset, w.chosen().len());
        assert!(moved > 500.0, "vista {mode}: {moved}");
        let names = w.names();
        assert_eq!(w.chosen(), names[first..first + n], "vista {mode}");
        let seen = w.app.pane().drawn.last().unwrap().0;
        assert!(first + n + 12 >= seen && n > 40, "vista {mode}: {n} elegidos y se ve hasta el {seen}");
        // Y al volver arriba, también hacia el otro lado.
        w.send(vec![Event::PointerMoved(pos2(right, files.top() - 60.0))]);
        for _ in 0..400 {
            w.send(vec![]);
        }
        assert_eq!(w.app.pane().offset, 0.0, "vista {mode}");
        drop_at(&mut w, from, Modifiers::NONE);
        assert!(w.chosen().len() <= first + 1, "vista {mode}: {:?}", w.chosen());
    }
}

/// Las flechas siguen por donde acabó, y Mayús cuenta desde donde empezó.
#[test]
fn las_flechas_siguen_al_recuadro() {
    let mut w = few(2);
    let (from, to) = (at(&mut w, "viajes") + vec2(90.0, 0.0), at(&mut w, "informe.txt") + vec2(90.0, 0.0));
    drag(&mut w, from, to, Modifiers::NONE);
    drop_at(&mut w, to, Modifiers::NONE);
    w.press(Key::ArrowDown, Modifiers::SHIFT);
    assert_eq!(chosen(&w), ["informe.txt", "notas.md", "viajes"]);
    // Estirado hacia arriba, al revés.
    w.pause();
    w.click(corner());
    drag(&mut w, to, from, Modifiers::NONE);
    drop_at(&mut w, from, Modifiers::NONE);
    w.press(Key::ArrowUp, Modifiers::NONE);
    assert_eq!(chosen(&w), ["fotos"]);
}

// ---------------------------------------------------------------------------
// Los botones de los lados, la rueda y los dos dedos

#[test]
fn los_botones_de_atras_y_adelante() {
    let mut w = few(2);
    let side = |w: &mut Win, pos: Pos2, b: PointerButton| {
        w.send(vec![Event::PointerMoved(pos), button(pos, b, true, Modifiers::NONE)]);
        w.send(vec![button(pos, b, false, Modifiers::NONE)]);
    };
    w.app.apply(&w.ctx.clone(), Action::Go(luna_core::Location::Dir(w.path("fotos"))));
    w.until("la carpeta", inside("fotos"));
    let name = at(&mut w, "playa.jpg");
    side(&mut w, name, PointerButton::Extra1);
    w.until("la de antes", inside("carpeta"));
    side(&mut w, name, PointerButton::Extra2);
    w.until("otra vez dentro", inside("fotos"));
    assert!(w.app.dragged.is_empty());
    // Con dos paneles, en el que está el ratón.
    w.press(Key::F3, Modifiers::NONE);
    w.until("los dos", |a| a.tab().panes.len() == 2 && a.tab().panes.iter().all(|p| !p.loading && !p.dirty));
    assert_eq!(w.app.tab().active, 1);
    let left = w.app.tab().panes[0].area.center();
    side(&mut w, left, PointerButton::Extra1);
    w.until("la del otro panel", |a| a.tab().active == 0 && inside("carpeta")(a));
    assert!(w.app.tab().panes[1].loc.dir().unwrap().ends_with("fotos"));
    // Con una subventana delante, nada.
    w.app.apply(&w.ctx.clone(), Action::Forward);
    w.until("dentro", inside("fotos"));
    w.app.apply(&w.ctx.clone(), Action::About);
    w.send(vec![]);
    side(&mut w, left, PointerButton::Extra1);
    w.send(vec![]);
    assert!(inside("fotos")(&w.app));
}

#[test]
fn ctrl_y_la_rueda_cambian_el_tamano() {
    for mode in [0, 2, 1] {
        let mut w = many(mode);
        scroll(&mut w, 1500.0);
        let before = w.app.pane().offset;
        assert!(before > 1000.0, "vista {mode}: {before}");
        let size = |w: &Win| if mode == 0 { w.app.s.icon_zoom } else { w.app.s.list_zoom };
        let under = |w: &Win, pos: Pos2| w.app.pane().drawn.iter().find(|(_, r)| r.contains(pos)).map(|x| x.0);
        let start = size(&w);
        let area = w.app.pane().area;
        let pos = w.app.pane().drawn.iter().map(|x| x.1.center()).min_by(|a, b| a.distance(area.center()).total_cmp(&b.distance(area.center()))).unwrap();
        w.send(vec![Event::PointerMoved(pos)]);
        let item = under(&w, pos).unwrap();
        // Una muesca, un tamaño; y lo que hay bajo el ratón sigue a la vista, a su altura.
        wheel(&mut w, MouseWheelUnit::Line, vec2(0.0, 1.0), CTRL);
        w.send(vec![]);
        assert_eq!(size(&w), start + 1, "vista {mode}");
        let r = w.app.pane().drawn.iter().find(|x| x.0 == item).unwrap_or_else(|| panic!("vista {mode}: ya no se ve")).1;
        let (r, pos) = (r.expand(1.0), if mode == 1 { pos2(pos.x, r.center().y) } else { pos2(r.center().x, pos.y) });
        assert!(r.contains(pos), "vista {mode}: {r:?} y el ratón en {pos:?}");
        // Los trozos de un panel táctil se suman.
        for (want, n) in [(start + 1, 2), (start, 1)] {
            for _ in 0..n {
                wheel(&mut w, MouseWheelUnit::Line, vec2(0.0, -0.4), CTRL);
            }
            w.send(vec![]);
            assert_eq!(size(&w), want, "vista {mode}");
        }
        // Ni se pasa de los tamaños que hay, ni desplaza.
        for _ in 0..9 {
            wheel(&mut w, MouseWheelUnit::Line, vec2(0.0, -1.0), CTRL);
        }
        w.send(vec![]);
        assert_eq!(size(&w), 0, "vista {mode}");
        assert!(w.app.pane().offset > 0.0);
    }
}

#[test]
fn la_barra_inferior_ajusta_el_zoom_de_iconos() {
    let mut w = few(0);
    assert!(w.sees("100%"));
    assert!(crate::spots::one("estado-zoom-mas").right() > w.size.x - 40.0);
    w.click(crate::spots::one("estado-zoom-mas").center());
    assert_eq!(w.app.s.icon_zoom, 3);
    assert!(w.sees("150%"));
    w.click(crate::spots::one("estado-zoom-menos").center());
    assert_eq!(w.app.s.icon_zoom, 2);

    // La cifra, pulsada, vuelve al 100 %.
    w.click(crate::spots::one("estado-zoom-mas").center());
    w.click(crate::spots::one("estado-zoom-mas").center());
    assert_eq!(w.app.s.icon_zoom, 4);
    assert!(w.sees("200%"));
    w.click(crate::spots::one("estado-zoom-cien").center());
    assert_eq!(w.app.s.icon_zoom, 2);
    assert!(w.sees("100%"));

    w.app.apply(&w.ctx.clone(), Action::SetView(2));
    w.send(vec![]);
    assert!(crate::spots::all("estado-zoom-menos").is_empty());
    assert!(crate::spots::all("estado-zoom-mas").is_empty());
    assert!(crate::spots::all("estado-zoom-cien").is_empty());
}

/// Con las teclas, lo señalado (o lo primero que se ve) no se va de donde está.
#[test]
fn al_cambiar_de_vista_se_sigue_viendo_lo_mismo() {
    let mut w = many(2);
    scroll(&mut w, 2000.0);
    let first = |w: &Win| {
        let a = w.app.pane().area;
        w.app.pane().drawn.iter().find(|(_, r)| r.top() >= a.top() - 1.0 && r.left() >= a.left() - 1.0).unwrap().0
    };
    let top = first(&w);
    assert!(top > 40);
    w.press(Key::Plus, CTRL);
    assert_eq!(first(&w), top);
    for mode in [3, 4, 5, 2] {
        w.app.apply(&w.ctx.clone(), Action::SetView(mode));
        w.send(vec![]);
        w.send(vec![]);
        assert_eq!(first(&w), top, "vista {mode}");
    }
    // Con algo elegido fuera de la vista, va hasta ello.
    w.press(Key::End, Modifiers::NONE);
    scroll(&mut w, -5000.0);
    for mode in VIEWS {
        w.app.apply(&w.ctx.clone(), Action::SetView(mode));
        w.send(vec![]);
        w.send(vec![]);
        let a = w.app.pane().area;
        assert!(w.app.pane().drawn.iter().any(|(pos, r)| *pos == 299 && a.contains(r.center())), "vista {mode}: {:?}", w.app.pane().drawn.last());
    }
}

#[test]
fn dos_dedos_a_los_lados() {
    let finger = |w: &mut Win, x: f32, y: f32| {
        // En Windows llega lo de cada lado por su cuenta, en trozos de muesca.
        if x != 0.0 {
            wheel(w, MouseWheelUnit::Line, vec2(x, 0.0), Modifiers::NONE);
        }
        if y != 0.0 {
            wheel(w, MouseWheelUnit::Line, vec2(0.0, y), Modifiers::NONE);
        }
    };
    let mut w = few(2);
    w.app.apply(&w.ctx.clone(), Action::Go(luna_core::Location::Dir(w.path("fotos"))));
    w.until("la carpeta", inside("fotos"));
    let center = w.app.pane().area.center();
    w.send(vec![Event::PointerMoved(center)]);
    // Corto, o más bien hacia abajo, no es nada.
    for _ in 0..6 {
        finger(&mut w, 0.35, 0.0);
    }
    w.pause();
    for _ in 0..12 {
        finger(&mut w, 0.35, 0.3);
    }
    w.pause();
    assert!(inside("fotos")(&w.app));
    // Hacia la derecha, atrás; una sola vez, aunque siga.
    for _ in 0..40 {
        finger(&mut w, 0.35, 0.0);
    }
    w.until("la de antes", inside("carpeta"));
    assert_eq!((w.app.pane().back.len(), w.app.pane().fwd.len()), (0, 1));
    // Y otro hacia la izquierda, adelante.
    w.pause();
    for _ in 0..40 {
        finger(&mut w, -0.35, 0.0);
    }
    w.until("otra vez dentro", inside("fotos"));
    // Las muescas enteras son de un ratón con rueda a los lados.
    w.pause();
    for _ in 0..10 {
        finger(&mut w, 1.0, 0.0);
    }
    w.send(vec![]);
    assert!(inside("fotos")(&w.app));
    // Donde hay algo a los lados, se desplaza.
    let mut w = many(1);
    w.app.pane_mut().back.push(luna_core::Location::Computer);
    scroll(&mut w, 900.0);
    let before = w.app.pane().offset;
    for _ in 0..40 {
        finger(&mut w, 0.35, 0.0);
    }
    for _ in 0..10 {
        w.send(vec![]);
    }
    assert!(inside("carpeta")(&w.app) && w.app.pane().offset < before - 300.0, "{} y {before}", w.app.pane().offset);
}

// ---------------------------------------------------------------------------
// El menú, con el teclado

#[test]
fn mayus_f10_abre_el_menu_de_lo_elegido() {
    for mode in VIEWS {
        let mut w = few(mode);
        let name = at(&mut w, "informe.txt");
        w.click(name);
        for (key, m) in [(Key::F10, Modifiers::SHIFT), (Key::Menu, Modifiers::NONE)] {
            w.press(key, m);
            let row = w.at("Cortar");
            assert!(w.sees("Renombrar…"), "vista {mode}");
            // Sale de él, no de donde esté el ratón.
            assert!(row.x > name.x - 80.0 && row.x < name.x + 320.0, "vista {mode}: {row:?} y {name:?}");
            w.press(Key::Escape, Modifiers::NONE);
            assert!(!w.sees("Cortar") && w.app.key_menu.is_none(), "vista {mode}");
        }
        assert_eq!(chosen(&w), ["informe.txt"]);
    }
}

#[test]
fn el_menu_se_maneja_entero_con_el_teclado() {
    let mut w = few(2);
    w.pick("informe.txt");
    // La primera fila ya está señalada: Intro lo abre.
    w.press(Key::F10, Modifiers::SHIFT);
    w.press(Key::Enter, Modifiers::NONE);
    assert_eq!(w.app.launched, [w.path("informe.txt")]);
    assert!(!w.sees("Cortar") && w.app.key_menu.is_none());
    // La misma tecla, con él abierto, es «Más opciones de Windows», que solo está en Windows.
    w.press(Key::F10, Modifiers::SHIFT);
    let row = w.at("Cortar");
    assert!(w.app.shell_menu.is_none());
    assert_eq!(w.sees("Más opciones de Windows"), cfg!(windows));
    if cfg!(windows) {
        w.press(Key::F10, Modifiers::SHIFT);
        let (paths, pos) = w.app.shell_menu.take().expect("el menú de Windows");
        assert_eq!(paths, [w.path("informe.txt")]);
        assert!((pos.x - row.x).abs() < 200.0, "{pos:?} y {row:?}");
    } else {
        w.press(Key::Escape, Modifiers::NONE);
    }
    assert!(!w.sees("Cortar"));
    // Sin nada elegido, el de la carpeta.
    w.pause();
    w.click(corner());
    w.press(Key::F10, Modifiers::SHIFT);
    assert!(w.sees("Nueva carpeta") && !w.sees("Cortar"));
    w.press(Key::Escape, Modifiers::NONE);
    // Y escribiendo un nombre, nada.
    w.pick("informe.txt");
    w.press(Key::F2, Modifiers::NONE);
    w.press(Key::F10, Modifiers::SHIFT);
    assert!(w.app.pane().rename.is_some() && !w.sees("Cortar"));
}

/// Con el ratón quieto justo donde sale el menú, manda el teclado; en cuanto se mueve, él.
#[test]
fn el_raton_quieto_no_senala_nada() {
    let mut w = few(2);
    w.pick("informe.txt");
    w.press(Key::F10, Modifiers::SHIFT);
    let acts = w.at("Acciones");
    w.press(Key::Escape, Modifiers::NONE);
    w.send(vec![Event::PointerMoved(acts)]);
    w.press(Key::F10, Modifiers::SHIFT);
    w.pause();
    assert!(w.sees("Cortar") && !w.sees("Abrir la carpeta de acciones"));
    w.send(vec![Event::PointerMoved(acts + vec2(3.0, 0.0))]);
    w.pause();
    assert!(w.sees("Abrir la carpeta de acciones"));
    // Volver justo adonde estaba también es moverse.
    w.send(vec![Event::PointerMoved(acts)]);
    w.pause();
    assert!(w.sees("Abrir la carpeta de acciones"));
}

/// Si lo elegido no está a la vista, va hasta ello.
#[test]
fn el_menu_de_lo_que_no_se_ve() {
    let mut w = many(2);
    w.press(Key::Home, Modifiers::NONE);
    let files = spots::one("archivos");
    w.send(vec![Event::PointerMoved(files.center())]);
    wheel(&mut w, MouseWheelUnit::Point, vec2(0.0, -3000.0), Modifiers::NONE);
    w.send(vec![]);
    assert!(!w.sees("b000.txt"));
    w.press(Key::F10, Modifiers::SHIFT);
    for _ in 0..40 {
        w.send(vec![]);
    }
    assert!(w.sees("b000.txt") && w.sees("Cortar"));
    // El ratón manda: su menú sale donde él.
    w.press(Key::Escape, Modifiers::NONE);
    let pos = at(&mut w, "b003.txt") + vec2(300.0, 0.0);
    w.click_with(pos, PointerButton::Secondary);
    assert!((w.at("Cortar").x - pos.x).abs() < 120.0 && w.app.key_menu.is_none());
}

// ---------------------------------------------------------------------------
// Por dónde se queda cada carpeta

#[test]
fn cada_carpeta_recuerda_por_donde_iba() {
    let names: Vec<String> = (0..200).map(|i| format!("c{i:03}/")).collect();
    for mode in VIEWS {
        let mut w = window(mode, &names.iter().map(|s| s.as_str()).collect::<Vec<_>>());
        scroll(&mut w, 900.0);
        let offset = w.app.pane().offset;
        assert!(offset > 500.0, "vista {mode}: {offset}");
        let area = w.app.pane().area;
        let (pos, r) = *w.app.pane().drawn.iter().find(|(_, r)| area.shrink(60.0).contains(r.center())).unwrap();
        let name = w.names()[pos].clone();
        for i in 0..200 {
            std::fs::write(w.path(&name).join(format!("d{i:03}.txt")), "").unwrap();
        }
        w.pause();
        let on = vec![Event::PointerMoved(r.center())];
        let click = |p| vec![button(r.center(), PointerButton::Primary, p, Modifiers::NONE)];
        for events in [on, click(true), click(false), click(true), click(false), vec![]] {
            w.send(events);
        }
        w.until("la carpeta", inside(&name));
        w.send(vec![]);
        // La nueva, desde el principio.
        assert_eq!((w.app.pane().offset, w.app.pane().drawn[0].0), (0.0, 0), "vista {mode}");
        scroll(&mut w, 700.0);
        let deep = w.app.pane().offset;
        assert!(deep > 300.0, "vista {mode}: {deep}");
        // Atrás y adelante, por donde se iba; subir, igual.
        w.press(Key::ArrowLeft, Modifiers::ALT);
        w.until("la de antes", inside("carpeta"));
        w.send(vec![]);
        assert_eq!(w.app.pane().offset, offset, "vista {mode}");
        assert_eq!(chosen(&w), [name.clone()], "vista {mode}");
        w.press(Key::ArrowRight, Modifiers::ALT);
        w.until("otra vez dentro", inside(&name));
        w.send(vec![]);
        assert_eq!(w.app.pane().offset, deep, "vista {mode}");
        w.press(Key::Backspace, Modifiers::NONE);
        w.until("la de arriba", inside("carpeta"));
        w.send(vec![]);
        assert_eq!(w.app.pane().offset, offset, "vista {mode}");
        // Entrar de nuevo es empezar de nuevo.
        w.app.apply(&w.ctx.clone(), Action::Go(luna_core::Location::Dir(w.path(&name))));
        w.until("dentro", inside(&name));
        w.send(vec![]);
        assert_eq!(w.app.pane().offset, 0.0, "vista {mode}");
    }
}

/// Subir a una carpeta por la que no se ha pasado enseña de cuál se viene.
#[test]
fn al_subir_se_ve_de_donde_se_viene() {
    let names: Vec<String> = (0..200).map(|i| format!("c{i:03}/")).collect();
    for mode in VIEWS {
        let mut w = window(mode, &names.iter().map(|s| s.as_str()).collect::<Vec<_>>());
        let deep = w.path("c120");
        let p = w.app.pane_mut();
        p.loc = luna_core::Location::Dir(deep);
        w.app.apply(&w.ctx.clone(), Action::Refresh);
        w.until("dentro", inside("c120"));
        w.press(Key::Backspace, Modifiers::NONE);
        w.until("la de arriba", inside("carpeta"));
        w.send(vec![]);
        let a = w.app.pane().area;
        assert_eq!(chosen(&w), ["c120"]);
        assert!(w.app.pane().drawn.iter().any(|(pos, r)| *pos == 120 && a.contains(r.center())), "vista {mode}: {:?}", w.app.pane().drawn);
    }
}

/// En Columnas, cada columna nueva empieza por arriba aunque la de antes estuviera más abajo.
#[test]
fn las_columnas_empiezan_por_arriba() {
    let mut w = few(5);
    for i in 0..200 {
        for d in ["fotos", "viajes"] {
            std::fs::write(w.path(d).join(format!("{d}{i:03}.txt")), "").unwrap();
        }
    }
    let loaded = |a: &LunaApp| a.pane().columns.first().is_some_and(|c| !c.loading) && !a.pane().dirty;
    w.pick("fotos");
    w.until("la columna", loaded);
    let first = at(&mut w, "fotos002.txt");
    w.send(vec![Event::PointerMoved(first)]);
    wheel(&mut w, MouseWheelUnit::Point, vec2(0.0, -1200.0), Modifiers::NONE);
    w.send(vec![]);
    assert!(!w.sees("fotos002.txt"));
    w.pause();
    w.pick("viajes");
    w.until("la otra", loaded);
    assert!(w.sees("viajes000.txt"));
}

/// Las flechas cruzan los encabezados por la misma columna (PAN-37).
#[test]
fn las_flechas_entre_grupos() {
    let mut files: Vec<String> = (0..7).map(|i| format!("carpeta{i}/")).collect();
    files.extend((0..8).map(|i| format!("nota{i}.txt")));
    files.extend((0..9).map(|i| format!("foto{i}.png")));
    let mut w = window(0, &files.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    w.app.s.group_by = 1;
    w.app.pane_mut().dirty = true;
    w.size = vec2(700.0, 900.0);
    w.send(vec![]);
    w.send(vec![]);
    let rows = w.app.pane().rows.clone();
    assert!(rows.len() >= 5 && rows.iter().any(|(a, b)| b - a < rows[0].1), "{rows:?}");
    // En qué fila está lo señalado, y en qué columna.
    let spot = |w: &Win| {
        let p = w.app.pane();
        let pos = p.current_pos().unwrap();
        let row = p.rows.iter().position(|(a, b)| (*a..*b).contains(&pos)).unwrap();
        (row, pos - p.rows[row].0)
    };
    w.press(Key::Home, Modifiers::NONE);
    w.press(Key::ArrowRight, Modifiers::NONE);
    for row in 1..rows.len() {
        w.press(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(spot(&w), (row, 1), "{:?}", w.chosen());
    }
    // En la última no hay más; y hacia arriba, por el mismo camino.
    w.press(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(spot(&w), (rows.len() - 1, 1));
    for row in (0..rows.len() - 1).rev() {
        w.press(Key::ArrowUp, Modifiers::NONE);
        assert_eq!(spot(&w), (row, 1));
    }
    // Y con la primera fila se ve también el título de su grupo.
    for _ in 0..40 {
        w.send(vec![]);
    }
    assert!(w.app.pane().offset <= 6.0, "{}", w.app.pane().offset);
}

/// En Compacta no hay nada hacia abajo: la rueda va hacia los lados.
#[test]
fn la_rueda_en_compacta() {
    let mut w = many(1);
    assert_eq!(w.app.pane().offset, 0.0);
    scroll(&mut w, 600.0);
    assert!((w.app.pane().offset - 600.0).abs() < 2.0, "{}", w.app.pane().offset);
    assert!(w.app.pane().sideways);
}
