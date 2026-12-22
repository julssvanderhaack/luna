//! El panel «Buscar»: nombres sin tildes y con comodines (L02, L03), y elegir y operar lo
//! encontrado sin abrir su carpeta (L12). Y que copiar, cortar y pegar llegan adonde deben.

use crate::app::{Action, Dialog};
use crate::gestures_tests::{drag, drop_at};
use crate::keys_tests::{Win, CTRL};
use egui::{pos2, Event, Key, Modifiers, PointerButton, Pos2, ViewportCommand};
use luna_core::ops::JobKind;
use luna_core::Location;
use std::path::PathBuf;

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::NONE };

/// Abre el panel (o vuelve a su campo), escribe eso en lugar de lo que haya y espera.
fn search(w: &mut Win, text: &str) {
    w.press(Key::F, CTRL);
    w.press(Key::A, CTRL);
    w.write(text);
    w.press(Key::Enter, NONE);
    w.until("la búsqueda", |a| !a.search.running);
}

fn found(w: &Win) -> Vec<String> {
    w.app.search.results.iter().map(|r| r.name.clone()).collect()
}

fn chosen(w: &Win) -> Vec<String> {
    w.app.search.chosen().iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
}

/// El centro de la fila del resultado `i` de los que se ven.
fn row(w: &mut Win, i: usize) -> Pos2 {
    w.send(vec![]);
    crate::spots::all("resultado")[i].center()
}

/// Un clic con esas teclas pulsadas, sin que haga doble con el anterior.
fn click(w: &mut Win, at: Pos2, m: Modifiers) {
    w.pause();
    let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: m };
    w.send(vec![Event::ModifiersChanged(m), Event::PointerMoved(at)]);
    w.send(vec![button(true)]);
    w.send(vec![button(false)]);
    w.send(vec![Event::ModifiersChanged(NONE)]);
    w.send(vec![]);
}

/// Tres `.txt` repartidos en tres carpetas, y una vacía.
fn three() -> Win {
    let mut w = Win::new(&["a/", "a/uno.txt", "b/", "b/dos.txt", "destino/", "tres.txt"]);
    search(&mut w, "*.txt");
    assert_eq!(found(&w), ["tres.txt", "uno.txt", "dos.txt"]);
    w
}

#[test]
fn tildes_y_comodines_desde_la_ventana() {
    let mut w = Win::new(&["Música/", "foto.jpg", "foto1.jpg", "informe1.txt", "informe2.txt", "informe3.txt", "apuntes.pdf"]);
    for (text, want) in [
        ("musica", vec!["Música"]),
        ("*.pdf", vec!["apuntes.pdf"]),
        ("foto?.jpg", vec!["foto1.jpg"]),
        ("informe[12].txt", vec!["informe1.txt", "informe2.txt"]),
    ] {
        search(&mut w, text);
        assert_eq!(found(&w), want, "{text}");
    }
}

#[test]
fn elegir_copiar_cortar_y_pegar() {
    let mut w = three();
    let at = row(&mut w, 1);
    click(&mut w, at, NONE);
    assert_eq!(chosen(&w), ["uno.txt"]);
    // El clic sigue llevando a su carpeta, sin cambiar lo encontrado.
    assert!(w.app.pane().loc.dir().unwrap().ends_with("a"), "{:?}", w.app.pane().loc);
    let at = row(&mut w, 2);
    click(&mut w, at, CTRL);
    assert_eq!(chosen(&w), ["uno.txt", "dos.txt"]);
    assert!(w.app.pane().loc.dir().unwrap().ends_with("a"), "Ctrl+clic no lleva a ningún sitio");

    let both = vec![w.path("a").join("uno.txt"), w.path("b").join("dos.txt")];
    w.press(Key::C, CTRL);
    assert_eq!(w.app.copied, Some((both.clone(), false)));
    w.press(Key::X, CTRL);
    assert_eq!(w.app.copied, Some((both, true)));
    assert_eq!(w.app.pane().cut.len(), 2);

    // Pegar, en la carpeta del panel: lo encontrado sigue a los archivos.
    let dest = w.path("destino");
    w.app.apply(&w.ctx.clone(), Action::Go(Location::Dir(dest.clone())));
    w.finish();
    w.press(Key::V, CTRL);
    w.finish();
    assert!(dest.join("uno.txt").exists() && dest.join("dos.txt").exists() && !w.path("a").join("uno.txt").exists());
    let now: Vec<PathBuf> = w.app.search.results.iter().map(|r| r.path.clone()).collect();
    assert_eq!(now, [w.path("tres.txt"), dest.join("uno.txt"), dest.join("dos.txt")]);
    assert_eq!(w.app.search.results[1].folder, "destino");
    assert_eq!(chosen(&w), ["uno.txt", "dos.txt"]);
}

#[test]
fn borrar_lo_elegido_de_varias_carpetas() {
    let mut w = three();
    let at = row(&mut w, 0);
    click(&mut w, at, NONE);
    // Mayús: desde ahí hasta aquí.
    let at = row(&mut w, 2);
    click(&mut w, at, SHIFT);
    assert_eq!(chosen(&w), ["tres.txt", "uno.txt", "dos.txt"]);
    let at = row(&mut w, 0);
    click(&mut w, at, CTRL);
    assert_eq!(chosen(&w), ["uno.txt", "dos.txt"]);

    // Supr es la papelera: solo se mira lo que pregunta, sin mandar nada de verdad.
    w.app.s.confirm_trash = true;
    w.press(Key::Delete, NONE);
    match &w.app.dialog {
        Some(Dialog::Confirm { action: Action::RunJob(job), .. }) => {
            assert!(matches!(job.0.kind, JobKind::Trash));
            assert_eq!(job.0.sources.len(), 2);
        }
        _ => panic!("no pregunta"),
    }
    w.press(Key::Escape, NONE);
    assert!(w.app.dialog.is_none() && w.path("a").join("uno.txt").exists());

    // Mayús+Supr, para siempre (son archivos de prueba).
    w.app.s.confirm_delete = true;
    w.press(Key::Delete, SHIFT);
    assert!(matches!(w.app.dialog, Some(Dialog::Confirm { .. })), "no pregunta");
    w.press(Key::Enter, NONE);
    w.finish();
    assert!(!w.path("a").join("uno.txt").exists() && !w.path("b").join("dos.txt").exists());
    assert_eq!(found(&w), ["tres.txt"]);
    assert_eq!(w.app.search.hits, 1);
}

#[test]
fn las_flechas_eligen_y_renombrar_actualiza_la_lista() {
    let mut w = three();
    let at = row(&mut w, 0);
    click(&mut w, at, NONE);
    w.press(Key::ArrowDown, NONE);
    assert_eq!(chosen(&w), ["uno.txt"]);
    w.press(Key::ArrowDown, SHIFT);
    assert_eq!(chosen(&w), ["uno.txt", "dos.txt"]);
    w.press(Key::A, CTRL);
    assert_eq!(chosen(&w), ["tres.txt", "uno.txt", "dos.txt"]);
    w.press(Key::Home, NONE);
    assert_eq!(chosen(&w), ["tres.txt"]);

    // F2: el nombre, elegido sin la extensión.
    w.press(Key::F2, NONE);
    assert!(matches!(w.app.dialog, Some(Dialog::Input(_))));
    w.send(vec![]);
    w.write("cuatro");
    w.press(Key::Enter, NONE);
    assert!(w.path("cuatro.txt").exists() && !w.path("tres.txt").exists());
    assert_eq!(found(&w), ["cuatro.txt", "uno.txt", "dos.txt"]);
    assert_eq!(chosen(&w), ["cuatro.txt"]);

    // Espacio: la vista previa, y sus flechas pasan por los resultados.
    w.press(Key::Space, NONE);
    assert!(matches!(w.app.dialog, Some(Dialog::Preview(_))));
    w.press(Key::ArrowDown, NONE);
    assert_eq!(chosen(&w), ["uno.txt"]);
    w.press(Key::Space, NONE);
    assert!(w.app.dialog.is_none());

    // Renombrar su carpeta también se sigue.
    let a = w.path("a");
    w.app.apply(&w.ctx.clone(), Action::RenameTo(a, "z".into()));
    w.finish();
    assert_eq!(w.app.search.results[1].path, w.path("z").join("uno.txt"));
    assert_eq!(w.app.search.results[1].folder, "z");

    // Fuera de la lista, las teclas vuelven a ser de los archivos.
    w.click(pos2(900.0, 500.0));
    assert!(!w.app.search.focused);
}

#[test]
fn arrastrar_y_el_menu_de_lo_encontrado() {
    let mut w = three();
    let at = row(&mut w, 1);
    click(&mut w, at, NONE);
    let at = row(&mut w, 2);
    click(&mut w, at, CTRL);
    w.pause();
    let from = row(&mut w, 2);
    drag(&mut w, from, pos2(800.0, 400.0), NONE);
    assert_eq!(w.app.dragged, [w.path("a").join("uno.txt"), w.path("b").join("dos.txt")]);
    drop_at(&mut w, pos2(800.0, 400.0), NONE);

    // El menú, sobre uno de los elegidos, vale para todos.
    w.pause();
    let at = row(&mut w, 1);
    w.click_with(at, PointerButton::Secondary);
    w.pick("Copiar");
    assert_eq!(w.app.copied.as_ref().map(|c| c.0.len()), Some(2));
    // Sobre otro, pasa a ser lo elegido.
    w.pause();
    let at = row(&mut w, 0);
    w.click_with(at, PointerButton::Secondary);
    assert_eq!(chosen(&w), ["tres.txt"]);
    assert!(w.sees("Mostrar en la carpeta"));
}

#[test]
fn el_doble_clic_abre_lo_que_se_pulsa() {
    // El primer clic lleva a la carpeta del resultado: la lista no puede moverse por ello.
    let mut w = Win::new(&["sub/", "sub/zeta a/", "sub/zeta b/"]);
    search(&mut w, "zeta");
    let at = row(&mut w, 1);
    w.pause();
    w.click(at);
    w.click(at);
    w.finish();
    assert!(w.app.pane().loc.dir().unwrap().ends_with("zeta b"), "{:?}", w.app.pane().loc);
}

#[test]
fn copiar_cortar_y_pegar_llegan_adonde_deben() {
    // En la lista de archivos, como teclas.
    let mut w = Win::new(&["abeja.txt"]);
    w.write("abe");
    w.press(Key::C, CTRL);
    assert_eq!(w.app.copied, Some((vec![w.path("abeja.txt")], false)));
    w.app.s.confirm_delete = true;
    w.press(Key::Delete, SHIFT);
    assert!(matches!(w.app.dialog, Some(Dialog::Confirm { .. })), "Mayús+Supr no llega");
    w.press(Key::Escape, NONE);

    // En un campo, como texto: cortar lo vacía, y pegar se lo pide a la ventana.
    w.app.copied = None;
    w.press(Key::F, CTRL);
    w.write("hola");
    w.press(Key::A, CTRL);
    w.press(Key::X, CTRL);
    assert_eq!(w.app.search.query, "");
    w.commands.clear();
    w.press(Key::V, CTRL);
    assert!(w.commands.contains(&ViewportCommand::RequestPaste), "{:?}", w.commands);
    assert_eq!(w.app.copied, None);
}

/// Un PDF de una hoja por texto, en Helvetica.
fn pdf(pages: &[&str]) -> String {
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    ];
    for (i, content) in pages.iter().enumerate() {
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>", 5 + 2 * i));
        objects.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));
    }
    let mut out = String::from("%PDF-1.4\n");
    for (i, o) in objects.iter().enumerate() {
        out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    out + "trailer\n<< /Root 1 0 R >>\n%%EOF\n"
}

#[test]
fn en_el_contenido_tambien_dentro_de_los_documentos() {
    let mut w = Win::new(&["apunte.txt"]);
    let invoice = pdf(&["BT /F1 12 Tf 72 770 Td (Portada) Tj ET", "BT /F1 12 Tf 72 770 Td (Factura de la) Tj 0 -20 Td (electricidad) Tj ET"]);
    std::fs::write(w.path("recibo.pdf"), invoice).unwrap();
    // Un `.doc` que por dentro es una página web, y un `.docx` estropeado.
    std::fs::write(w.path("web.doc"), "<p>la electricidad sube</p>").unwrap();
    std::fs::write(w.path("roto.docx"), "electricidad").unwrap();

    w.press(Key::F, CTRL);
    w.pick("Contenido");
    search(&mut w, "electricidad");
    assert_eq!(found(&w), ["recibo.pdf", "web.doc"]);
    assert_eq!(w.app.search.results[0].lines[0].text, "electricidad");
    assert!(w.sees("p. 2"), "no dice la página");

    // Una frase partida en dos renglones.
    search(&mut w, "de la electricidad");
    assert_eq!(found(&w), ["recibo.pdf"]);
    assert_eq!(w.app.search.results[0].lines[0].text, "Factura de la electricidad");
}

#[test]
fn mostrar_en_carpeta_selecciona_el_fichero() {
    // Un archivo al fondo de una carpeta grande: al mostrarlo, tiene que verse.
    let names: Vec<String> = (0..200).map(|i| format!("f{i:03}.txt")).collect();
    let mut files: Vec<String> = vec!["sub/".to_string()];
    files.extend(names.iter().map(|n| format!("sub/{n}")));
    let files: Vec<&str> = files.iter().map(|s| s.as_str()).collect();
    let mut w = Win::new(&files);
    search(&mut w, "f199.txt");
    assert_eq!(found(&w), ["f199.txt"]);
    let at = row(&mut w, 0);
    click(&mut w, at, NONE);
    assert!(w.app.pane().loc.dir().unwrap().ends_with("sub"), "{:?}", w.app.pane().loc);
    w.finish();
    assert_eq!(w.chosen(), ["f199.txt"], "no selecciona el fichero");
    // Y se ve en la zona de archivos (la vista se ha desplazado hasta él).
    let seen = w.send(vec![]);
    let files_zone = crate::spots::one("archivos");
    assert!(seen.iter().any(|(t, r)| t == "f199.txt" && files_zone.contains(r.center())), "no se ve el fichero: {seen:?}");
}

#[test]
fn mostrar_en_carpeta_en_la_carpeta_actual() {
    // El fichero está en la carpeta que ya se ve: mostrarlo no navega, pero sí lo elige.
    let mut w = three();
    let at = row(&mut w, 0); // tres.txt, en la raíz (la carpeta que se ve).
    click(&mut w, at, NONE);
    w.finish();
    assert_eq!(w.chosen(), ["tres.txt"], "no selecciona el fichero de la carpeta actual");
}

#[test]
fn mostrar_en_carpeta_desde_el_menu() {
    // «Mostrar en la carpeta» del menú lleva a la subcarpeta y elige el fichero.
    let mut w = three();
    let at = row(&mut w, 1); // uno.txt, en "a".
    w.click_with(at, PointerButton::Secondary);
    w.pick("Mostrar en la carpeta");
    w.finish();
    assert!(w.app.pane().loc.dir().unwrap().ends_with("a"), "{:?}", w.app.pane().loc);
    assert_eq!(w.chosen(), ["uno.txt"], "no selecciona el fichero");
}
