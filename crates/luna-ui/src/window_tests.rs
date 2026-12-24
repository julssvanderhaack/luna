//! La ventana entera, sin ventana de verdad y en carpetas temporales: cada parte en su sitio
//! a varios tamaños y con varias letras, y que la columna de iconos, las pestañas y los
//! botones de la ventana hagan lo suyo.

use crate::app::{Action, Dialog};
use crate::keys_tests::{Win, CTRL};
use crate::spots;
use crate::winbtn::STYLES;
use egui::{pos2, vec2, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, ViewportCommand};
use luna_core::Location;

const ZONES: [&str; 7] = ["cabecera", "pestañas", "raíl", "lateral", "archivos", "terminal", "estado"];
const BUTTONS: [&str; 3] = ["ventana-minimizar", "ventana-maximizar", "ventana-cerrar"];

/// Abre en otra pestaña una carpeta de la de prueba.
fn open(w: &mut Win, name: &str) {
    let dir = w.tmp.path().join("carpeta").join(name);
    let ctx = w.ctx.clone();
    w.app.apply(&ctx, Action::GoNewTab(Location::Dir(dir)));
    w.app.apply(&ctx, Action::SelectTab(w.app.tabs.len() - 1));
    w.until("la pestaña", |a| !a.pane().loading && !a.pane().dirty);
    w.send(vec![]);
}

/// Ninguno pisa a otro (los bordes pueden tocarse).
fn apart(at: &str, rects: &[(&str, Rect)]) {
    for (i, (a, ra)) in rects.iter().enumerate() {
        for (b, rb) in &rects[i + 1..] {
            let both = ra.intersect(*rb);
            assert!(both.width() <= 0.5 || both.height() <= 0.5, "{at}: «{a}» {ra:?} pisa «{b}» {rb:?}");
        }
    }
}

#[test]
fn cada_parte_en_su_sitio() {
    let mut w = Win::new(&["una/", "informe.txt"]);
    for tabs in [1, 2] {
        if tabs == 2 {
            open(&mut w, "una");
        }
        for font in [10.0, 14.0, 24.0] {
            w.app.s.ui_font_size = font;
            w.app.restyle(&w.ctx.clone());
            for size in [vec2(1100.0, 700.0), vec2(480.0, 320.0)] {
                for (right, shown) in [(false, true), (true, true), (false, false), (true, false)] {
                    w.size = size;
                    w.app.s.sidebar_right = right;
                    w.app.s.sidebar_visible = shown;
                    w.send(vec![]);
                    w.send(vec![]);
                    let at = format!("{}×{}, letra {font}, {tabs} pestañas, a la derecha: {right}, panel: {shown}", size.x, size.y);
                    let screen = Rect::from_min_size(Pos2::ZERO, size);
                    let zones = ZONES.map(|z| (z, spots::one(z)));
                    apart(&at, &zones);
                    for (z, r) in &zones {
                        assert!(screen.expand(0.1).contains_rect(*r) && !r.is_negative(), "{at}: «{z}» {r:?} se sale");
                    }
                    // Entre todas llenan la ventana.
                    let area: f32 = zones.iter().map(|z| z.1.area()).sum();
                    assert!((area - screen.area()).abs() < 1.0, "{at}: quedan huecos: {zones:?}");
                    assert_eq!(spots::one("pestañas").height() > 0.0, tabs > 1, "{at}");
                    let [top, row, rail, side, files] = ["cabecera", "pestañas", "raíl", "lateral", "archivos"].map(spots::one);
                    assert_eq!((row.left(), row.right()), (files.left(), files.right()), "{at}: las pestañas, solo sobre los archivos");
                    assert_eq!((rail.top(), side.top()), (top.bottom(), top.bottom()), "{at}: la lateral, desde la cabecera");
                    assert_eq!(spots::one("lateral").width() > 0.0, shown, "{at}");
                    assert!(spots::one("archivos").width() >= 180.0, "{at}: los archivos se quedan sin sitio");
                    // En la cabecera, el logo, la ruta y los botones de la ventana, en su fila.
                    let mut head = vec![("logo", spots::one("logo")), ("ruta", spots::one("ruta"))];
                    head.extend(BUTTONS.map(|b| (b, spots::one(b))));
                    apart(&at, &head);
                    for (b, r) in &head {
                        assert!(spots::one("cabecera").expand(0.1).contains_rect(*r), "{at}: «{b}» {r:?} se sale de la cabecera");
                    }
                }
            }
        }
    }
}

#[test]
fn aspecto_del_escritorio() {
    let mut w = Win::new(&["carpeta/"]);
    let dir = w.tmp.path().join("retro-82");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(
        dir.join("colors.toml"),
        "background = \"#05182e\"\nforeground = \"#f6dcac\"\nmuted = \"#2a6b78\"\n",
    ).unwrap();
    w.app.desktop_theme = crate::themes::folder_theme(&dir);
    w.app.s.theme = crate::themes::SYSTEM.into();
    w.app.restyle(&w.ctx.clone());
    w.send(vec![]);
    assert_eq!(w.app.pal.bg, crate::themes::rgb(0x05182e));
    assert_eq!(w.app.pal.muted, crate::themes::rgb(0x2a6b78));
    assert_eq!(w.app.fonts_for.0, crate::fonts::OWN_MONO);
    assert_eq!(spots::one("raíl").width(), 0.0);
    assert!(spots::all("ventana-cerrar").is_empty());

    w.app.s.theme = "Retro 82".into();
    w.app.restyle(&w.ctx.clone());
    w.send(vec![]);
    assert_eq!(w.app.fonts_for.0, w.app.s.ui_font);
    assert!(spots::one("raíl").width() > 0.0);
    assert!(!spots::all("ventana-cerrar").is_empty());
}

#[test]
fn historial_de_operaciones_desde_el_rail() {
    let mut w = Win::new(&["a.txt"]);
    let old = w.path("a.txt");
    let new = w.path("b.txt");
    std::fs::rename(&old, &new).unwrap();
    w.app.renamed(old, new);
    w.send(vec![]);
    w.click(spots::one("raíl-historial").center());
    assert_eq!(w.app.side_tab, 2);
    assert!(w.sees("renombrar «a.txt»"));
}

/// Con la ventana y la letra de serie, los rótulos de Luna se leen enteros.
#[test]
fn nada_recortado() {
    let mut w = Win::new(&["fotos/", "informe.txt", "notas.md"]);
    for mode in 0..6 {
        w.app.apply(&w.ctx.clone(), Action::SetView(mode));
        for tab in [0, 1] {
            w.app.side_tab = tab;
            w.send(vec![]);
            w.send(vec![]);
            assert!(w.cut.is_empty(), "vista {mode}, panel {tab}: {:?}", w.cut);
        }
    }
    w.click(spots::one("logo").center());
    assert!(w.cut.is_empty(), "el menú: {:?}", w.cut);
    w.press(Key::Escape, Modifiers::NONE);
    for (tab, sub) in [(0, 0), (1, 0), (1, 1), (1, 2), (1, 3), (2, 0), (3, 0), (4, 0), (5, 0)] {
        w.app.dialog = Some(Dialog::Settings);
        w.app.settings_tab = tab;
        w.app.settings_sub = sub;
        w.send(vec![]);
        w.send(vec![]);
        assert!(w.cut.is_empty(), "ajustes {tab}.{sub}: {:?}", w.cut);
    }
}

#[test]
fn la_columna_de_iconos() {
    let mut w = Win::new(&["informe.txt"]);
    let (places, search) = (spots::one("raíl-lugares").center(), spots::one("raíl-buscar").center());
    // El del panel que se ve lo esconde, y la columna se queda.
    w.click(places);
    assert!(!w.app.s.sidebar_visible);
    assert_eq!(spots::one("lateral").width(), 0.0);
    assert_eq!(spots::one("raíl-lugares").center(), places);
    // El otro lo enseña con lo suyo, listo para escribir.
    w.click(search);
    assert!(w.app.s.sidebar_visible && w.app.side_tab == 1);
    w.write("inf");
    assert_eq!(w.app.search.query, "inf");
    // Y con uno a la vista, pinchar en el otro cambia de panel.
    w.click(places);
    assert!(w.app.s.sidebar_visible && w.app.side_tab == 0);
    w.click(spots::one("raíl-ajustes").center());
    assert!(matches!(w.app.dialog, Some(Dialog::Settings)));
}

#[test]
fn el_borde_estira_el_panel() {
    let mut w = Win::new(&["informe.txt"]);
    for right in [false, true] {
        w.app.s.sidebar_right = right;
        w.send(vec![]);
        let (from, grip) = (spots::one("lateral").width(), spots::one("borde-lateral").center());
        let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let to = grip + vec2(if right { -60.0 } else { 60.0 }, 0.0);
        for events in [vec![Event::PointerMoved(grip)], vec![press(grip, true)], vec![Event::PointerMoved(to)], vec![press(to, false)], vec![]] {
            w.send(events);
        }
        let side = spots::one("lateral").width();
        assert!((side - from - 60.0).abs() < 4.0, "a la derecha: {right}; de {from} a {side}");
    }
}

#[test]
fn las_pestanas() {
    let mut w = Win::new(&["una/", "dos/", "tres/"]);
    open(&mut w, "una");
    open(&mut w, "dos");
    assert_eq!((w.app.tabs.len(), w.app.cur_tab), (3, 2));
    let tabs = spots::all("pestaña");
    assert_eq!(tabs.len(), 3);
    apart("pestañas", &tabs.iter().map(|r| ("pestaña", *r)).collect::<Vec<_>>());
    // Solo la de ahora lleva su × (las demás, al pasar por encima).
    assert!(tabs[2].contains_rect(spots::one("cerrar-pestaña")));
    w.click(tabs[0].center());
    assert_eq!(w.app.cur_tab, 0);
    w.send(vec![Event::PointerMoved(tabs[1].center())]);
    w.send(vec![]);
    let closes = spots::all("cerrar-pestaña");
    assert_eq!(closes.len(), 2, "{closes:?}");
    // La × de otra la cierra sin elegirla, y el botón central también.
    w.click(closes[1].center());
    assert_eq!((w.app.tabs.len(), w.app.cur_tab), (2, 0));
    w.click_with(spots::all("pestaña")[1].center(), PointerButton::Middle);
    assert_eq!(w.app.tabs.len(), 1);
    // Con una sola no hay fila.
    w.send(vec![]);
    assert_eq!(spots::one("pestañas").height(), 0.0);
}

#[test]
fn muchas_pestanas_se_desplazan() {
    let mut w = Win::new(&["una/", "dos/", "tres/"]);
    for i in 0..14 {
        open(&mut w, ["una", "dos", "tres"][i % 3]);
    }
    let seen = |w: &Win| {
        // La pestaña de ahora es la única con ×.
        let (before, after) = (spots::one("pestañas-antes"), spots::one("pestañas-después"));
        let close = spots::all("cerrar-pestaña");
        close.len() == 1 && close[0].left() >= before.right() && close[0].right() <= after.left() && w.size.x >= after.right()
    };
    assert!(seen(&w), "la recién abierta no se ve");
    w.press(Key::Tab, CTRL);
    assert_eq!(w.app.cur_tab, 0);
    assert!(seen(&w), "la primera no se ve al volver a ella");
    // La rueda y la flecha las mueven sin cambiar de pestaña.
    let row = spots::one("pestañas");
    let first = || spots::all("pestaña")[0].left();
    let start = first();
    w.send(vec![Event::PointerMoved(row.center())]);
    let wheel = Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, -200.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE };
    w.send(vec![wheel]);
    for _ in 0..30 {
        w.send(vec![]);
    }
    assert!(!spots::all("cerrar-pestaña").iter().any(|r| r.left() < start + 10.0), "la rueda no las mueve");
    for _ in 0..14 {
        w.click(spots::one("pestañas-antes").center());
    }
    assert_eq!(first(), start);
    assert_eq!(w.app.cur_tab, 0);
}

#[test]
fn los_botones_de_la_ventana() {
    let mut w = Win::new(&["una/"]);
    for (style, key, _) in STYLES {
        w.app.s.window_buttons = key.to_string();
        w.send(vec![]);
        let (bar, path) = (spots::one("cabecera"), spots::one("ruta"));
        for (b, want) in BUTTONS.into_iter().zip([ViewportCommand::Minimized(true), ViewportCommand::Maximized(true), ViewportCommand::Close]) {
            let r = spots::one(b);
            assert!(bar.contains_rect(r) && r.left() >= path.right(), "{key}: «{b}» en {r:?}");
            assert!(r.right() >= bar.right() - style.width() - 0.5);
            w.commands.clear();
            w.click(r.center());
            let got: Vec<_> = w.commands.iter().filter(|c| matches!(c, ViewportCommand::Minimized(_) | ViewportCommand::Maximized(_) | ViewportCommand::Close)).collect();
            assert_eq!(got, [&want], "{key}: «{b}»");
        }
    }
    // El hueco de la fila de las pestañas mueve la ventana; con doble clic, la maximiza.
    open(&mut w, "una");
    let row = spots::one("pestañas");
    let at = pos2(row.right() - 40.0, row.center().y);
    w.pause();
    let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    w.commands.clear();
    for events in [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![press(true)], vec![press(false)], vec![]] {
        w.send(events);
    }
    assert!(w.commands.contains(&ViewportCommand::Maximized(true)), "{:?}", w.commands);
    w.commands.clear();
    for events in [vec![press(true)], vec![Event::PointerMoved(at + vec2(-30.0, 0.0))], vec![]] {
        w.send(events);
    }
    assert!(w.commands.contains(&ViewportCommand::StartDrag), "{:?}", w.commands);
}

#[test]
fn elegir_los_botones_en_ajustes() {
    let mut w = Win::new(&["informe.txt"]);
    w.app.dialog = Some(Dialog::Settings);
    (w.app.settings_tab, w.app.settings_sub) = (1, 2);
    w.send(vec![]);
    let seen = w.send(vec![]);
    let y = |t: &str| seen.iter().find(|(s, _)| s == t).unwrap_or_else(|| panic!("no se ve «{t}»")).1.center().y;
    // Cada etiqueta, a la altura de su control.
    for (label, control) in [("Redondez de las esquinas", "6 px"), ("Botones de la ventana", "Windows"), ("Iconos de los archivos", "Los de Cid")] {
        assert!((y(label) - y(control)).abs() < 2.0, "«{label}» a {} y «{control}» a {}", y(label), y(control));
    }
    let combo = spots::one("botones-ventana").center();
    w.click(combo);
    let open = w.send(vec![]);
    let screen = Rect::from_min_size(Pos2::ZERO, w.size);
    let row = |name: &str| open.iter().rev().find(|(s, r)| s == name && screen.contains_rect(*r)).unwrap_or_else(|| panic!("no está «{name}»: {open:?}")).1;
    for (_, _, name) in STYLES {
        row(name);
    }
    w.click(row("macOS").center());
    assert_eq!(w.app.s.window_buttons, "macos");
    // Se ve al momento en la cabecera (cerrar, el primero) y queda guardado.
    assert!(spots::one("ventana-cerrar").left() < spots::one("ventana-minimizar").left());
    let ini = w.tmp.path().join("cfg").join("luna.conf");
    w.until("los ajustes guardados", |_| std::fs::read_to_string(&ini).is_ok_and(|s| s.contains("windowButtons=macos")));
    // Esc cierra antes la lista que la ventana.
    w.click(combo);
    assert!(w.app.winbtn_drop);
    w.press(Key::Escape, Modifiers::NONE);
    assert!(!w.app.winbtn_drop && w.app.dialog.is_some());
    w.press(Key::Escape, Modifiers::NONE);
    assert!(w.app.dialog.is_none());
}

#[test]
fn colocar_y_ocultar_los_botones_desde_ajustes() {
    use luna_core::settings::WindowButtonPosition::{Hidden, Left, Right};
    let mut w = Win::new(&["informe.txt"]);
    w.app.dialog = Some(Dialog::Settings);
    (w.app.settings_tab, w.app.settings_sub) = (1, 2);
    w.send(vec![]);
    w.pick("Izquierda");
    assert_eq!(w.app.s.window_button_position, Left);
    assert!(BUTTONS.into_iter().all(|button| spots::one(button).right() <= spots::one("logo").left()));

    w.pick("Ocultos");
    assert_eq!(w.app.s.window_button_position, Hidden);
    assert!(BUTTONS.into_iter().all(|button| spots::all(button).is_empty()));

    w.pick("Derecha");
    assert_eq!(w.app.s.window_button_position, Right);
    assert!(BUTTONS.into_iter().all(|button| spots::one(button).left() >= spots::one("ruta").right()));
    let cfg = w.tmp.path().join("cfg");
    w.until("la posición guardada", |_| luna_core::Settings::load(&cfg).0.window_button_position == Right);
}

#[test]
fn elegir_como_se_muestra_el_boton_de_luna() {
    use luna_core::settings::LunaLabel::{Both, Icon, Text};
    let mut w = Win::new(&["informe.txt"]);
    w.app.dialog = Some(Dialog::Settings);
    (w.app.settings_tab, w.app.settings_sub) = (1, 3);
    w.send(vec![]);
    for (option, mode, icon, text) in [
        ("Solo icono", Icon, true, false),
        ("Solo texto", Text, false, true),
        ("Icono y texto", Both, true, true),
    ] {
        w.pick(option);
        assert_eq!(w.app.s.toolbar_luna_label, mode);
        let seen = w.send(vec![]);
        let logo = spots::one("logo");
        assert_eq!(!spots::all("logo-icono").is_empty(), icon);
        assert_eq!(seen.iter().any(|(label, rect)| label == "Luna" && logo.contains_rect(*rect)), text);
        assert!(logo.right() <= spots::one("ruta").left());
    }
    let cfg = w.tmp.path().join("cfg");
    w.until("el aspecto del botón guardado", |_| luna_core::Settings::load(&cfg).0.toolbar_luna_label == Both);
    w.press(Key::Escape, Modifiers::NONE);
    w.click(spots::one("logo").center());
    assert!(w.sees("Pestaña nueva"));
}

/// Windows marca como ocultas las raíces de los discos; aquí se ven todas.
#[test]
#[cfg(windows)]
fn este_equipo_ensena_los_discos() {
    let mut w = Win::new(&[]);
    w.app.apply(&w.ctx.clone(), Action::Go(Location::Computer));
    w.until("los discos", |a| a.pane().loc == Location::Computer && !a.pane().loading && !a.pane().dirty);
    // En el orden de sus letras, se llamen como se llamen.
    assert_eq!(w.names(), luna_platform::drives().iter().map(crate::disks::drive_name).collect::<Vec<_>>());
    assert!(!w.names().is_empty());
}

/// En el pie de los atajos, el aviso queda a la altura de su botón.
#[test]
fn el_pie_de_los_atajos() {
    let mut w = Win::new(&[]);
    w.app.dialog = Some(Dialog::Shortcuts);
    w.send(vec![]);
    let seen = w.send(vec![]);
    let y = |t: &str| seen.iter().find(|(s, _)| s == t).unwrap_or_else(|| panic!("no se ve «{t}»")).1.center().y;
    assert!((y("Esc: cerrar") - y("Cerrar")).abs() < 2.0, "{} y {}", y("Esc: cerrar"), y("Cerrar"));
}

/// Luna como explorador predeterminado, en Ajustes: se marca y se desmarca, y se dice lo que pasa.
#[test]
fn explorador_predeterminado() {
    use luna_platform::default_manager::DefaultManager;
    let folders = "Abrir las carpetas y las unidades con Luna";
    let mut w = Win::new(&["a.txt"]);
    w.app.dialog = Some(Dialog::Settings);
    w.app.settings_tab = 3;
    w.send(vec![]);
    assert!(w.sees("Solo cambia para tu usuario. Al desmarcarlo vuelve el que había."));
    w.pick(folders);
    assert!(matches!(w.app.asked[..], [Action::DefaultManager(true)]), "{:?}", w.app.asked);
    // Puesto con una copia suelta, avisa de que no se mueva; instalada, no hace falta.
    w.app.default_manager = Some(DefaultManager { folders: true, ..Default::default() });
    assert!(w.sees("Esta copia de Luna no está instalada: si la mueves o la borras, tendrás que volver a marcarlo."));
    w.app.default_manager = Some(DefaultManager { folders: true, installed: true, ..Default::default() });
    assert!(w.sees("Solo cambia para tu usuario. Al desmarcarlo vuelve el que había."));
    w.pick(folders);
    assert!(matches!(w.app.asked[..], [_, Action::DefaultManager(false)]), "{:?}", w.app.asked);
    w.app.default_manager = Some(DefaultManager { other: Some("/otra/luna".into()), ..Default::default() });
    assert!(w.sees("Ahora las abre otra copia de Luna: /otra/luna"));
    assert_eq!(w.sees("Abrir Luna con Win+E"), cfg!(windows));
    // Al cerrar Ajustes se olvida: la próxima vez se vuelve a mirar.
    w.press(Key::Escape, Modifiers::NONE);
    assert!(w.app.dialog.is_none() && w.app.default_manager.is_none());
}
