//! Las ventanas de propiedades, con Luna entera y archivos hechos aquí, en carpetas temporales:
//! se abren varias, la lista sigue respondiendo y lo que se cambia en ellas se cambia de verdad.

use crate::app::Action;
use crate::keys_tests::{Win, CTRL};
use crate::preview_tests::wav;
use crate::spots;
use egui::{vec2, Event, Key, Modifiers, PointerButton, Pos2, Rect};

const NONE: Modifiers = Modifiers::NONE;

/// Elige `name` en la lista y pide sus propiedades con el teclado.
fn open(w: &mut Win, name: &str) {
    w.pause();
    choose(w, name);
    w.press(Key::Enter, Modifiers::ALT);
    ready(w);
}

/// Pulsa `name` en la lista, que se pinta antes que las ventanas.
fn choose(w: &mut Win, name: &str) {
    let seen = w.send(vec![]);
    let at = seen.iter().find(|(s, _)| s == name).unwrap_or_else(|| panic!("no está «{name}»: {seen:?}")).1.center();
    assert!(!crate::widgets::covered(&w.ctx, at), "«{name}» está tapado");
    w.click(at);
}

/// Hasta que todas han leído lo suyo.
fn ready(w: &mut Win) {
    w.until("las propiedades", |a| a.props.iter().all(|p| p.at_rest()));
    w.send(vec![]);
}

/// Los textos de las ventanas sueltas, en el orden en que se pintan.
fn texts(w: &mut Win) -> Vec<String> {
    let seen = w.send(vec![]);
    let inside = spots::all("suelta");
    seen.into_iter().filter(|(_, r)| inside.iter().any(|s| s.contains_rect(*r))).map(|(s, _)| s).collect()
}

fn says(w: &mut Win, text: &str) -> bool {
    texts(w).iter().any(|t| t == text)
}

/// Lo que pone a la derecha de esa etiqueta.
fn value(w: &mut Win, label: &str) -> String {
    let all = texts(w);
    let at = all.iter().position(|t| t == label).unwrap_or_else(|| panic!("no está «{label}»: {all:?}"));
    all[at + 1].clone()
}

/// Arrastra de un punto a otro.
fn drag(w: &mut Win, from: Pos2, to: Pos2) {
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE };
    w.send(vec![Event::PointerMoved(from)]);
    w.send(vec![button(from, true)]);
    w.send(vec![Event::PointerMoved(from + (to - from) * 0.5)]);
    w.send(vec![Event::PointerMoved(to)]);
    w.send(vec![button(to, false)]);
    w.send(vec![]);
}

#[test]
fn varias_a_la_vez_y_la_lista_sigue() {
    let mut w = Win::new(&["abeja.txt", "barco.txt", "casa.txt"]);
    w.size = vec2(1500.0, 900.0);
    open(&mut w, "abeja.txt");
    assert!(says(&mut w, "Propiedades de «abeja.txt»"));
    // Mientras tiene el teclado, escribir no mueve la lista.
    w.write("c");
    assert_eq!(w.chosen(), ["abeja.txt"]);
    // Se puede elegir otra cosa sin cerrarla, y entonces las teclas vuelven a la lista.
    open(&mut w, "barco.txt");
    assert_eq!((w.app.props.len(), w.chosen()), (2, vec!["barco.txt".to_string()]));
    // La segunda no cae justo encima de la primera.
    let r = spots::all("suelta");
    assert!(r[0].min != r[1].min && r[0].size() == r[1].size(), "{r:?}");
    let first = w.app.props_front;
    open(&mut w, "abeja.txt");
    assert_eq!(w.app.props.len(), 2, "la que ya estaba se pone delante");
    assert_ne!(w.app.props_front, first);
    // Esc cierra la de delante; la otra se queda con las teclas. Intro también cierra.
    w.press(Key::Escape, NONE);
    assert!(!says(&mut w, "Propiedades de «abeja.txt»") && says(&mut w, "Propiedades de «barco.txt»"));
    w.press(Key::Enter, NONE);
    assert!(w.app.props.is_empty() && w.app.props_front.is_none());
    w.pause();
    w.write("c");
    assert_eq!(w.chosen(), ["casa.txt"]);
    // Pulsar fuera las deja abiertas, y las letras son de la lista.
    open(&mut w, "casa.txt");
    choose(&mut w, "abeja.txt");
    w.pause();
    w.write("b");
    assert_eq!((w.app.props.len(), w.chosen()), (1, vec!["barco.txt".to_string()]));
    // La equis.
    let at = spots::one("suelta-cerrar").center();
    w.click(at);
    assert!(w.app.props.is_empty());
}

#[test]
fn se_mueve_y_se_estira() {
    let mut w = Win::new(&["abeja.txt"]);
    w.size = vec2(1500.0, 1000.0);
    open(&mut w, "abeja.txt");
    let was = spots::one("suelta");
    assert_eq!(was.size(), vec2(500.0, 600.0));
    // Por el título.
    drag(&mut w, was.left_top() + vec2(200.0, 20.0), was.left_top() + vec2(100.0, 80.0));
    let moved = spots::one("suelta");
    assert!(moved.min.x < was.min.x - 80.0 && moved.min.y > was.min.y + 40.0 && moved.size() == was.size(), "{was:?} {moved:?}");
    // Por la esquina; por el lado solo cambia el ancho; y nunca se sale de la ventana.
    drag(&mut w, moved.max - vec2(3.0, 3.0), moved.max + vec2(97.0, 37.0));
    let grown = spots::one("suelta");
    assert!(grown.min == moved.min && (grown.size() - moved.size() - vec2(100.0, 40.0)).length() < 4.0, "{moved:?} {grown:?}");
    drag(&mut w, pos(grown.right() - 3.0, grown.center().y), pos(grown.right() - 63.0, grown.center().y + 90.0));
    let thin = spots::one("suelta");
    assert!(thin.height() == grown.height() && (grown.width() - thin.width() - 60.0).abs() < 4.0, "{grown:?} {thin:?}");
    drag(&mut w, thin.max - vec2(3.0, 3.0), pos(4000.0, 4000.0));
    let big = spots::one("suelta");
    assert!(Rect::from_min_size(Pos2::ZERO, w.size).contains_rect(big) && big.min == thin.min, "{big:?}");
    // Lo que hay detrás no se entera de nada de esto.
    assert_eq!(w.chosen(), ["abeja.txt"]);
}

fn pos(x: f32, y: f32) -> Pos2 {
    Pos2::new(x, y)
}

/// Escribe `name` en el campo del nombre, en lugar del que hay.
fn retype(w: &mut Win, name: &str) {
    let at = spots::one("propiedades-nombre").center();
    w.pause();
    w.click(at);
    w.press(Key::A, CTRL);
    w.send(vec![Event::Text(name.into())]);
}

#[test]
#[cfg(windows)]
fn renombrar_desde_la_ventana() {
    let mut w = Win::new(&["abeja.txt", "barco.txt"]);
    w.size = vec2(1500.0, 900.0);
    open(&mut w, "abeja.txt");
    retype(&mut w, "abejorro.txt");
    w.press(Key::Enter, NONE);
    w.finish();
    ready(&mut w);
    // Intro cambia el nombre y no cierra; la lista y el título lo siguen.
    assert!(w.path("abejorro.txt").is_file() && !w.path("abeja.txt").exists());
    assert!(says(&mut w, "Propiedades de «abejorro.txt»"));
    assert_eq!((w.names(), w.chosen()), (vec!["abejorro.txt".to_string(), "barco.txt".to_string()], vec!["abejorro.txt".to_string()]));
    // Uno que ya está: vuelve el que tenía y dice por qué.
    retype(&mut w, "barco.txt");
    w.press(Key::Enter, NONE);
    w.finish();
    let all = texts(&mut w);
    assert!(w.path("abejorro.txt").is_file() && all.contains(&"Ya existe «barco.txt».".to_string()) && all.contains(&"abejorro.txt".to_string()), "{all:?}");
    // Esc, mientras se escribe, lo deja como estaba, y la ventana sigue.
    retype(&mut w, "otra cosa");
    w.press(Key::Escape, NONE);
    w.finish();
    assert!(w.path("abejorro.txt").is_file() && w.app.props.len() == 1 && !says(&mut w, "otra cosa"));
    // Escribir y pulsar «Cerrar» también lo cambia.
    retype(&mut w, "cigarra.txt");
    w.pick("Cerrar");
    w.finish();
    assert!(w.path("cigarra.txt").is_file() && w.app.props.is_empty());
    // Y se deshace, con las ventanas detrás.
    open(&mut w, "cigarra.txt");
    w.pause();
    choose(&mut w, "barco.txt");
    w.press(Key::Z, CTRL);
    w.finish();
    ready(&mut w);
    assert!(w.path("abejorro.txt").is_file() && says(&mut w, "Propiedades de «abejorro.txt»"));
}

#[test]
#[cfg(windows)]
fn lo_que_ocupa_una_carpeta() {
    let mut w = Win::new(&["cosas/", "cosas/uno.txt", "cosas/dentro/", "cosas/dentro/dos.txt", "suelto.txt"]);
    std::fs::write(w.path("cosas/dentro/dos.txt"), vec![b'x'; 12_340]).unwrap();
    open(&mut w, "cosas");
    assert_eq!(value(&mut w, "Tamaño:"), "12 kB  (12.346 bytes)\n2 archivos, 1 carpeta");
    assert_eq!(value(&mut w, "Ubicación:"), w.path("").to_string_lossy().trim_end_matches('\\'));
    assert!(value(&mut w, "Creado:").contains(" de ") && value(&mut w, "Espacio libre:").contains(" de "));
    assert!(says(&mut w, "Carpeta  ·  inode/directory"));
    w.press(Key::Escape, NONE);
    // Varias cosas: se suman, y no hay nombre que cambiar ni nada de una sola.
    w.press(Key::A, CTRL);
    w.press(Key::Enter, Modifiers::ALT);
    ready(&mut w);
    assert!(says(&mut w, "Propiedades de 2 elementos") && says(&mut w, "2 elementos"));
    assert_eq!(value(&mut w, "Tamaño:"), "12 kB  (12.352 bytes)\n3 archivos, 2 carpetas");
    assert!(spots::all("propiedades-nombre").is_empty());
    for no in ["Ubicación:", "Creado:", "Metadatos", "Abrir con"] {
        assert!(!says(&mut w, no), "{no}");
    }
    // La ubicación lleva a la carpeta que la contiene.
    w.press(Key::Escape, NONE);
    w.pause();
    choose(&mut w, "cosas");
    w.press(Key::Enter, NONE);
    w.finish();
    open(&mut w, "uno.txt");
    w.app.apply(&w.ctx.clone(), Action::Up);
    w.finish();
    w.send(vec![]);
    let place = value(&mut w, "Ubicación:");
    w.pick(&place);
    w.finish();
    assert!(w.app.pane().loc.dir().unwrap().ends_with("cosas"));
    assert_eq!(w.chosen(), ["uno.txt"]);
}

#[test]
#[cfg(windows)]
fn atributos_y_lo_que_viene_de_internet() {
    let mut w = Win::new(&["cosas/", "cosas/uno.txt", "cosas/dos.txt", "baja.txt"]);
    let readonly = |w: &Win, n: &str| std::fs::metadata(w.path(n)).unwrap().permissions().readonly();
    let hidden = |w: &Win, n: &str| luna_platform::attrs(&std::fs::metadata(w.path(n)).unwrap()).hidden;
    let mark = format!("{}:Zone.Identifier", w.path("baja.txt").to_string_lossy());
    std::fs::write(&mark, "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://ejemplo.org/baja.txt\r\n").unwrap();

    open(&mut w, "baja.txt");
    w.pick("Permisos");
    assert!(says(&mut w, "Viene de Internet: Windows puede avisar o negarse a abrirlo.") && says(&mut w, "https://ejemplo.org/baja.txt"));
    w.pick("Desbloquear");
    w.finish();
    ready(&mut w);
    assert!(std::fs::metadata(&mark).is_err() && !says(&mut w, "Desbloquear"));
    w.wait_for("Propietario:");
    assert_eq!(value(&mut w, "Tú puedes:"), "leer, escribir, ejecutar");
    assert!(says(&mut w, "Lectura") && says(&mut w, "Ejecución"));
    for on in [true, false] {
        w.pause();
        w.pick("Solo lectura");
        w.finish();
        ready(&mut w);
        assert_eq!(readonly(&w, "baja.txt"), on);
    }
    w.press(Key::Escape, NONE);

    // En una carpeta, el de solo lectura es de sus archivos; el de oculto, suyo, y con la casilla
    // también de lo de dentro.
    open(&mut w, "cosas");
    w.pick("Permisos");
    w.pick("Solo lectura (solo para los archivos que contiene)");
    w.finish();
    ready(&mut w);
    assert!(readonly(&w, "cosas/uno.txt") && readonly(&w, "cosas/dos.txt") && !readonly(&w, "cosas"));
    w.pick("Oculto");
    w.finish();
    ready(&mut w);
    assert!(hidden(&w, "cosas") && !hidden(&w, "cosas/uno.txt"));
    // Oculta ya no está en la lista, pero su ventana sigue.
    assert_eq!(w.names(), ["baja.txt"]);
    w.pick("Ocultar o mostrar también todo lo que contiene");
    for on in [false, true] {
        w.pause();
        w.pick("Oculto");
        w.finish();
        ready(&mut w);
        assert!(hidden(&w, "cosas") == on && hidden(&w, "cosas/uno.txt") == on, "{on}");
    }
    // Se deja como estaba, para poder borrarlo.
    w.pause();
    w.pick("Solo lectura (solo para los archivos que contiene)");
    w.finish();
    assert!(!readonly(&w, "cosas/uno.txt"));
    w.pick("Cambiar los permisos en Windows…");
    assert!(matches!(&w.app.asked[..], [Action::WindowsSecurity(p)] if p.ends_with("cosas")), "{:?}", w.app.asked);
}

#[test]
#[cfg(windows)]
fn metadatos_y_con_que_se_abre() {
    let mut w = Win::new(&["canción.wav", "nota.txt"]);
    wav(&w.path("canción.wav"), 3);
    w.app.apply(&w.ctx.clone(), Action::Refresh);
    w.finish();
    open(&mut w, "canción.wav");
    // Con Ctrl+Tab se pasa de una hoja a otra, y con Mayús al revés.
    w.press(Key::Tab, CTRL | Modifiers::SHIFT);
    assert!(says(&mut w, "Cambiar la predeterminada…") || says(&mut w, "Elegir una aplicación…"));
    w.press(Key::Tab, CTRL | Modifiers::SHIFT);
    w.wait_for("Duración:");
    assert_eq!([value(&mut w, "Contenedor:"), value(&mut w, "Duración:"), value(&mut w, "Códec:")], ["WAV", "0:03", "PCM"]);
    w.press(Key::Tab, CTRL);
    w.press(Key::Tab, CTRL);
    assert_eq!(value(&mut w, "Tamaño:"), "529 kB  (529.244 bytes)");
    w.press(Key::Escape, NONE);

    // El Bloc de notas, o lo que haya, abre los textos; elegir otra cosa es cosa de Windows.
    open(&mut w, "nota.txt");
    assert!(!says(&mut w, "Metadatos"));
    w.pick("Abrir con");
    assert!(texts(&mut w).iter().any(|t| t.starts_with("Aplicaciones que abren «")), "{:?}", texts(&mut w));
    w.pick("Abrir");
    w.pick("Cambiar la predeterminada…");
    w.pick("Propiedades de Windows…");
    let file = w.path("nota.txt");
    match &w.app.asked[..] {
        [Action::OpenWithApp(a, id), Action::DefaultApp(b), Action::WindowsProperties(c)] => assert!(a[..] == [file.clone()] && !id.is_empty() && *b == file && c[..] == [file.clone()]),
        other => panic!("{other:?}"),
    }
}

/// Las de un disco no cuentan lo que tiene dentro: ya se sabe lo ocupado.
#[test]
#[cfg(windows)]
fn un_disco_entero() {
    let mut w = Win::new(&["a.txt"]);
    let d = w.app.drives.iter().find(|d| d.total > 0).expect("algún disco").clone();
    w.app.apply(&w.ctx.clone(), Action::PropertiesOf(vec![d.root.clone()]));
    w.until("lo leído", |a| !a.props.is_empty());
    for _ in 0..3 {
        w.send(vec![]);
    }
    assert_eq!(value(&mut w, "Sistema de archivos:"), d.filesystem);
    assert!(value(&mut w, "Capacidad:").ends_with(" bytes)") && says(&mut w, "Ocupado:") && says(&mut w, "Libre:"));
    assert!(says(&mut w, &format!("Propiedades de «{}»", crate::disks::drive_name(&d))) && spots::all("propiedades-nombre").is_empty());
    assert!(!says(&mut w, "Tamaño:"));
    // Varios se suman.
    let all: Vec<_> = w.app.drives.iter().filter(|d| d.total > 0).cloned().collect();
    w.app.apply(&w.ctx.clone(), Action::PropertiesOf(all.iter().map(|d| d.root.clone()).collect()));
    w.send(vec![]);
    w.send(vec![]);
    let total = luna_core::format::thousands(all.iter().map(|d| d.total).sum());
    assert!(texts(&mut w).iter().any(|t| t.ends_with(&format!("({total} bytes)"))), "{total}: {:?}", texts(&mut w));
}

/// En una ventana pequeña y con la letra grande, cabe entera y no se pierde ningún botón.
#[test]
fn caben_en_cualquier_ventana() {
    let mut w = Win::new(&["un informe con un nombre bastante largo para que no quepa.txt"]);
    for (size, font) in [(vec2(480.0, 320.0), 14), (vec2(760.0, 560.0), 20), (vec2(1100.0, 700.0), 9)] {
        w.size = size;
        w.app.s.ui_font_size = font as f64;
        w.app.restyle(&w.ctx.clone());
        let file = w.path("un informe con un nombre bastante largo para que no quepa.txt");
        w.app.apply(&w.ctx.clone(), Action::PropertiesOf(vec![file]));
        ready(&mut w);
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        assert!(screen.contains_rect(spots::one("suelta")), "{size}: {:?}", spots::one("suelta"));
        for page in ["General", "Permisos", "Abrir con"] {
            w.pick(page);
            let seen = w.send(vec![]);
            assert_eq!(seen.iter().any(|(s, _)| s.contains("Windows")), cfg!(windows), "{seen:?}");
            for t in ["General", "Permisos", "Abrir con", "Cerrar"].into_iter().chain(cfg!(windows).then_some("Propiedades de Windows…")) {
                assert!(seen.iter().any(|(s, r)| s == t && screen.contains_rect(*r)), "{size}, {font}: no se ve «{t}»");
            }
        }
        w.press(Key::Escape, NONE);
        assert!(w.app.props.is_empty());
    }
}

/// Lo que se suelta encima de una ventana suelta no va a la carpeta de detrás, ni la rueda.
#[test]
fn lo_de_detras_no_se_toca() {
    let mut w = Win::new(&["abeja.txt", "carpeta nueva/"]);
    open(&mut w, "abeja.txt");
    let over = spots::one("suelta").center();
    assert!(crate::widgets::covered(&w.ctx, over));
    assert!(!crate::widgets::covered(&w.ctx, pos(w.size.x - 20.0, w.size.y - 60.0)));
    let size = w.app.s.icon_zoom;
    let wheel = |at| vec![Event::PointerMoved(at), Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, 1.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: CTRL }];
    w.send(wheel(over));
    w.send(vec![]);
    assert_eq!(w.app.s.icon_zoom, size);
}

/// Lo que dice la barra de estado de lo elegido (STA-03…06).
#[test]
fn la_barra_dice_lo_que_mide_y_lo_que_dura() {
    let mut w = Win::new(&["canción.wav", "foto 1.png", "foto 2.png", "nota.txt", "vacía/"]);
    wav(&w.path("canción.wav"), 3);
    for (n, side) in [("foto 1.png", 40), ("foto 2.png", 25)] {
        // Windows no deja escribir mientras Luna lo lee para su miniatura: se espera a que acabe.
        let start = std::time::Instant::now();
        while let Err(e) = image::RgbImage::from_pixel(side, 30, image::Rgb([1, 2, 3])).save(w.path(n)) {
            assert!(start.elapsed().as_secs() < 10, "{n}: {e}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    w.app.apply(&w.ctx.clone(), Action::Refresh);
    w.finish();
    w.app.status = None;
    let bar = |w: &mut Win, has: &str| {
        let start = std::time::Instant::now();
        loop {
            let seen = w.send(vec![]);
            let y = w.size.y - 30.0;
            // El tanto por ciento del zoom (a la derecha) no cuenta para lo que dice la barra.
            let all: Vec<&str> = seen.iter().filter(|(s, r)| r.min.y > y && !s.contains(" libres de ") && !s.ends_with('%')).map(|(s, _)| s.as_str()).collect();
            if all.iter().any(|t| t.contains(has)) {
                return all.join(" | ");
            }
            assert!(start.elapsed().as_secs() < 20, "no llega «{has}»: {all:?}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    assert!(bar(&mut w, "elementos").starts_with("5 elementos"));
    w.pick("nota.txt");
    assert!(bar(&mut w, "modificado").starts_with("«nota.txt» | 6 B  ·  modificado hoy, "));
    w.pick("canción.wav");
    assert!(bar(&mut w, "0:03").starts_with("«canción.wav» | 529 kB  ·  1.4 Mb/s · 0:03"));
    w.pick("foto 1.png");
    assert!(bar(&mut w, "40 × 30").contains("«foto 1.png»"));
    w.pick("vacía");
    assert!(bar(&mut w, "modificado").starts_with("«vacía» | modificado hoy, "));
    // De varias fotos, de cuándo son; si hay algo más entre ellas, no.
    w.pick("foto 1.png");
    let at = w.at("foto 2.png");
    let ctrl = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: CTRL };
    w.send(vec![Event::ModifiersChanged(CTRL), Event::PointerMoved(at)]);
    w.send(vec![ctrl(true)]);
    w.send(vec![ctrl(false)]);
    w.send(vec![Event::ModifiersChanged(NONE)]);
    assert!(bar(&mut w, "fotos todas del ").starts_with("2 de 5 seleccionados | "));
    w.press(Key::A, CTRL);
    assert!(!bar(&mut w, "5 de 5 seleccionados").contains("fotos"));
}
