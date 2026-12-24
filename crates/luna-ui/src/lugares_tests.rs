//! Los lugares de la barra lateral: lo que se guarda entre ventanas (marcadores, destacados y
//! etiquetas; L01), renombrar un marcador (L04), crearlos arrastrando (L06), reordenarlos (L05),
//! soltar en Papelera, Destacados y etiquetas (L07) y los menús de cada lugar (L08).

use crate::app::{Action, Dialog, LunaApp};
use crate::gestures_tests::{drag, drop_at};
use crate::keys_tests::{Win, CTRL};
use crate::layout_tests::{app, draw};
use egui::{pos2, vec2, Key, Modifiers, PointerButton, Pos2};
use luna_core::ops::JobKind;
use luna_core::places::{self, path_key, Bookmarks};
use luna_core::settings::Settings;
use luna_core::Location;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Dónde se ve ese texto dentro de la barra lateral (no en la lista de archivos), si se ve.
fn in_bar(w: &mut Win, text: &str) -> Option<Pos2> {
    let seen = w.send(vec![]);
    let bar = crate::spots::one("barra-lugares");
    seen.iter().rev().find(|(s, r)| s == text && bar.contains(r.center())).map(|(_, r)| r.center())
}

/// El punto donde se ve ese texto en la barra lateral.
fn at_bar(w: &mut Win, text: &str) -> Pos2 {
    in_bar(w, text).unwrap_or_else(|| panic!("no se ve «{text}» en la barra lateral"))
}

/// Pulsa `item` en el menú del clic derecho de `at`.
fn menu_at(w: &mut Win, at: Pos2, item: &str) {
    w.click_with(at, PointerButton::Secondary);
    w.pick(item);
}

/// Deja que la carpeta de esa ventana se liste (sin Win, que pinta sola).
fn listed(app: &mut LunaApp, ctx: &egui::Context) {
    let start = Instant::now();
    while app.pane().loading || app.pane().dirty || app.pane().reload_at.is_some() {
        assert!(start.elapsed() < Duration::from_secs(20), "no llega el listado");
        draw(app, ctx, vec2(1100.0, 700.0));
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn marcadores(cfg: &std::path::Path) -> Vec<PathBuf> {
    Bookmarks::load(cfg).items().into_iter().map(|b| b.path).collect()
}

/// L04: «Renombrar marcador…» pide el nombre, lo guarda y la carpeta sigue con el suyo.
#[test]
fn renombrar_marcador_se_guarda() {
    let mut w = Win::new(&["uno/", "dos/"]);
    let (ctx, uno) = (w.ctx.clone(), w.path("uno"));
    let cfg = w.tmp.path().join("cfg");
    w.app.apply(&ctx, Action::AddBookmark(uno.clone()));
    let at = at_bar(&mut w, "uno");
    menu_at(&mut w, at, "Renombrar marcador…");
    w.until("el diálogo de renombrar", |a| matches!(&a.dialog, Some(Dialog::Input(_))));
    w.press(Key::A, CTRL);
    w.write("Principal");
    w.press(Key::Enter, Modifiers::NONE);
    w.until("que se cierre el diálogo", |a| a.dialog.is_none());
    let disco = Bookmarks::load(&cfg);
    assert_eq!(disco.items()[0].label.as_deref(), Some("Principal"));
    assert_eq!(disco.items()[0].path, uno);
    assert!(uno.is_dir(), "la carpeta no cambia de nombre");
    assert!(in_bar(&mut w, "Principal").is_some(), "la barra muestra el nombre nuevo");
    // Vacío: vuelve a ser el nombre de la carpeta, sin etiqueta.
    let at = at_bar(&mut w, "Principal");
    menu_at(&mut w, at, "Renombrar marcador…");
    w.until("el diálogo otra vez", |a| matches!(&a.dialog, Some(Dialog::Input(_))));
    w.press(Key::A, CTRL);
    w.press(Key::Backspace, Modifiers::NONE);
    w.press(Key::Enter, Modifiers::NONE);
    w.until("que se cierre otra vez", |a| a.dialog.is_none());
    assert_eq!(Bookmarks::load(&cfg).items()[0].label, None);
    assert!(in_bar(&mut w, "uno").is_some());
}

/// L01: dos ventanas, cada una con su copia de antes, añaden, quitan, destacan y etiquetan, y
/// cierran en cualquier orden: no se pierde nada.
#[test]
fn dos_ventanas_no_pierden_cambios() {
    for primero_a in [true, false] {
        let mut a = Win::new(&["uno/", "dos/", "tres/"]);
        let tmp = a.tmp.path().to_path_buf();
        let (cfg, ctx_a) = (tmp.join("cfg"), a.ctx.clone());
        let (uno, dos, tres) = (a.path("uno"), a.path("dos"), a.path("tres"));
        // La segunda ventana: la misma carpeta de ajustes, cargada antes de los cambios de la primera.
        let (mut b, ctx_b) = app(&tmp);
        listed(&mut b, &ctx_b);

        a.app.apply(&ctx_a, Action::AddBookmark(uno.clone()));
        b.apply(&ctx_b, Action::AddBookmark(dos.clone()));
        // A quita lo que ha añadido B, que A no conocía.
        a.app.apply(&ctx_a, Action::RemoveBookmark(dos.clone()));
        // Destacar «uno» en A y etiquetar «tres» en B, cada una con su selección.
        a.app.pane_mut().select_only(path_key(&uno));
        a.app.apply(&ctx_a, Action::Star(true));
        b.pane_mut().select_only(path_key(&tres));
        b.apply(&ctx_b, Action::Tag(Some(2)));

        if primero_a {
            a.app.on_close();
            b.on_close();
        } else {
            b.on_close();
            a.app.on_close();
        }
        assert_eq!(marcadores(&cfg), [uno.clone()], "primero_a={primero_a}");
        let (ajustes, _) = Settings::load(&cfg);
        assert!(places::is_starred(&ajustes, &uno), "primero_a={primero_a}");
        assert_eq!(places::tag_of(&ajustes, &tres), Some(2), "primero_a={primero_a}");
    }
}

/// L06: soltar una carpeta en el título o el hueco de Marcadores la marca sin moverla. No se
/// repite, los archivos no cuentan y los archivos sobre una fila se siguen moviendo dentro.
#[test]
fn soltar_carpetas_crea_marcadores() {
    let mut w = Win::new(&["uno/", "dos/", "tres/", "cuatro/", "suelto.txt"]);
    let cfg = w.tmp.path().join("cfg");
    let [uno, dos, tres, cuatro, suelto] = ["uno", "dos", "tres", "cuatro", "suelto.txt"].map(|n| w.path(n));

    // Sin marcadores, la sección está y dice dónde soltar, con el texto entero.
    let hint = at_bar(&mut w, "Arrastra carpetas aquí");
    assert!(!w.cut.iter().any(|t| t.starts_with("Arrastra")), "{:?}", w.cut);
    w.drop_files(hint, std::slice::from_ref(&uno));
    assert_eq!(marcadores(&cfg), [uno.clone()]);
    assert!(uno.is_dir(), "la carpeta no se mueve");
    assert!(in_bar(&mut w, "uno").is_some());
    assert!(in_bar(&mut w, "Arrastra carpetas aquí").is_none());

    // En el título, varias a la vez: lo que ya está no se repite y el archivo se ignora.
    let title = at_bar(&mut w, "Marcadores");
    w.drop_files(title, &[uno.clone(), dos.clone(), suelto.clone()]);
    assert_eq!(marcadores(&cfg), [uno.clone(), dos.clone()]);

    // En el hueco que queda bajo la última fila.
    w.send(vec![]);
    let gap = crate::spots::one("hueco-marcadores").center();
    w.drop_files(gap, std::slice::from_ref(&tres));
    assert_eq!(marcadores(&cfg), [uno.clone(), dos.clone(), tres.clone()]);
    assert!(dos.is_dir() && tres.is_dir() && suelto.is_file(), "nada se ha movido");

    // Sobre una fila, como siempre: se mueve dentro de esa carpeta.
    let row = at_bar(&mut w, "uno");
    w.drop_files(row, std::slice::from_ref(&suelto));
    w.until("que se mueva", |_| uno.join("suelto.txt").is_file());
    assert_eq!(marcadores(&cfg).len(), 3);

    // Con la sección oculta, el hueco de abajo de la barra también marca, y la vuelve a enseñar.
    (w.app.s.sidebar_places, w.app.s.sidebar_bookmarks) = (false, false);
    w.size = vec2(1100.0, 1400.0);
    assert!(in_bar(&mut w, "Marcadores").is_none());
    let bar = crate::spots::one("barra-lugares");
    w.drop_files(pos2(bar.center().x, bar.bottom() - 10.0), std::slice::from_ref(&cuatro));
    assert!(w.app.s.sidebar_bookmarks);
    assert_eq!(marcadores(&cfg), [uno, dos, tres, cuatro]);
}

#[test]
fn arrastrar_una_carpeta_sobre_un_marcador_la_anade() {
    let mut w = Win::new(&["existente/", "nueva/"]);
    let existente = w.path("existente");
    let nueva = w.path("nueva");
    let cfg = w.tmp.path().join("cfg");
    let hint = at_bar(&mut w, "Arrastra carpetas aquí");
    w.drop_files(hint, std::slice::from_ref(&existente));

    let row = at_bar(&mut w, "existente");
    let source = w.at("nueva");
    drag(&mut w, source, row, Modifiers::NONE);
    w.app.file_drag = Some(vec![nueva.clone()]);
    drop_at(&mut w, row, Modifiers::NONE);
    assert_eq!(marcadores(&cfg), [existente, nueva.clone()]);
    assert!(nueva.is_dir());
}

/// El otro camino: clic derecho en la carpeta, «Añadir a marcadores».
#[test]
fn anadir_a_marcadores_desde_la_carpeta() {
    let mut w = Win::new(&["uno/", "dos/"]);
    let cfg = w.tmp.path().join("cfg");
    let uno = w.path("uno");
    // `menu` agranda la ventana: al tamaño de arranque el menú se desplaza para llegar a él.
    w.menu("uno", &[]);
    w.pick("Añadir a marcadores");
    w.until("el marcador", |_| marcadores(&cfg) == [uno.clone()]);
    assert!(in_bar(&mut w, "uno").is_some(), "la barra lo muestra");
}

/// Arrastra el marcador `name` y lo suelta `dy` puntos por debajo (o encima) del de `over`.
fn move_mark(w: &mut Win, name: &str, over: &str, dy: f32) {
    let from = at_bar(w, name);
    let to = at_bar(w, over) + vec2(0.0, dy);
    drag(w, from, to, Modifiers::NONE);
    drop_at(w, to, Modifiers::NONE);
}

/// L05: arrastrar un marcador lo pone al principio, entre dos o al final, y así se guarda.
#[test]
fn arrastrar_marcadores_los_reordena() {
    let mut w = Win::new(&["uno/", "dos/", "tres/"]);
    let (ctx, root) = (w.ctx.clone(), w.path(""));
    let cfg = w.tmp.path().join("cfg");
    let [uno, dos, tres] = ["uno", "dos", "tres"].map(|n| w.path(n));
    for p in [&uno, &dos, &tres] {
        w.app.apply(&ctx, Action::AddBookmark(p.clone()));
    }
    // Al principio: en la mitad de arriba de la primera fila.
    move_mark(&mut w, "tres", "uno", -6.0);
    assert_eq!(marcadores(&cfg), [tres.clone(), uno.clone(), dos.clone()]);
    // Al final: en la mitad de abajo de la última.
    move_mark(&mut w, "tres", "dos", 6.0);
    assert_eq!(marcadores(&cfg), [uno.clone(), dos.clone(), tres.clone()]);
    // Entre dos.
    move_mark(&mut w, "tres", "dos", -6.0);
    let orden = [uno.clone(), tres.clone(), dos.clone()];
    assert_eq!(marcadores(&cfg), orden);

    // Soltado fuera de la barra, o con Esc: no se toca.
    let from = at_bar(&mut w, "dos");
    let out = pos2(700.0, from.y - 100.0);
    drag(&mut w, from, out, Modifiers::NONE);
    drop_at(&mut w, out, Modifiers::NONE);
    assert_eq!(marcadores(&cfg), orden);
    let from = at_bar(&mut w, "dos");
    let to = at_bar(&mut w, "uno") - vec2(0.0, 6.0);
    drag(&mut w, from, to, Modifiers::NONE);
    w.press(Key::Escape, Modifiers::NONE);
    drop_at(&mut w, to, Modifiers::NONE);
    assert_eq!(marcadores(&cfg), orden);
    assert!(w.app.bookmark_drag.is_none());

    // Arrastrar no abre nada; un clic sigue abriendo.
    assert_eq!(w.app.pane().loc, Location::Dir(root));
    let at = at_bar(&mut w, "dos");
    w.pause();
    w.click(at);
    w.until("la carpeta del marcador", |a| a.pane().loc == Location::Dir(dos.clone()));
}

/// L07: soltar en Destacados destaca, en una etiqueta pone su color y en la Papelera pregunta
/// como siempre; nada de esto mueve a otra carpeta.
#[test]
#[cfg(windows)]
fn soltar_en_destacados_etiquetas_y_papelera() {
    let mut w = Win::new(&["uno.txt", "dos.txt", "tres.txt"]);
    let cfg = w.tmp.path().join("cfg");
    let [uno, dos, tres] = ["uno.txt", "dos.txt", "tres.txt"].map(|n| w.path(n));
    let saved = || Settings::load(&cfg).0;
    // La fila de una etiqueta sale cuando algo la lleva.
    w.app.change_shared_lists(|s| places::set_tag(s, std::slice::from_ref(&tres), Some(3)));

    let at = at_bar(&mut w, "Destacados");
    w.drop_files(at, &[uno.clone(), dos.clone()]);
    assert!(places::is_starred(&saved(), &uno) && places::is_starred(&saved(), &dos));
    let at = at_bar(&mut w, "Verde");
    w.drop_files(at, std::slice::from_ref(&uno));
    assert_eq!(places::tag_of(&saved(), &uno), Some(3));
    let at = at_bar(&mut w, "Recientes");
    w.drop_files(at, std::slice::from_ref(&dos));
    assert_eq!(places::tag_of(&saved(), &dos), None);
    assert!(uno.is_file() && dos.is_file(), "nada se ha movido");

    // La Papelera: solo hasta la pregunta, y con un archivo que no existe: la prueba no debe
    // mandar nada a la papelera de verdad.
    w.app.s.confirm_trash = true;
    let ghost = w.path("fantasma.txt");
    let trash = at_bar(&mut w, "Papelera");
    w.drop_files(trash, std::slice::from_ref(&ghost));
    match &w.app.dialog {
        Some(Dialog::Confirm { text, action: Action::RunJob(job), .. }) => {
            assert!(text.contains("«fantasma.txt»"), "{text}");
            assert!(matches!(job.0.kind, JobKind::Trash));
            assert_eq!(job.0.sources, [ghost]);
        }
        _ => panic!("no pregunta"),
    }
    w.press(Key::Escape, Modifiers::NONE);
    w.until("que se cierre la pregunta", |a| a.dialog.is_none());
    // Un disco entero, nunca.
    w.drop_files(trash, &[PathBuf::from(r"C:\")]);
    assert!(w.app.dialog.is_none() && w.app.job_progress().is_empty());
}

/// L08: el menú de un marcador abre en pestaña nueva o en el otro panel, y el de cualquier
/// lugar muestra u oculta las secciones de la barra.
#[test]
fn menus_de_la_barra_lateral() {
    let mut w = Win::new(&["uno/", "dos/"]);
    let (ctx, uno) = (w.ctx.clone(), w.path("uno"));
    w.app.apply(&ctx, Action::AddBookmark(uno.clone()));

    let at = at_bar(&mut w, "uno");
    menu_at(&mut w, at, "Abrir en pestaña nueva");
    w.until("la pestaña nueva", |a| a.tabs.len() == 2);
    assert_eq!(w.app.tabs[1].panes[0].loc, Location::Dir(uno.clone()));

    let at = at_bar(&mut w, "uno");
    menu_at(&mut w, at, "Abrir en el otro panel");
    w.until("el otro panel", |a| a.tab().panes.len() == 2);
    assert!(w.app.tab().panes.iter().any(|p| p.loc == Location::Dir(uno.clone())));

    // Ocultar los lugares desde el menú de un marcador: queda sitio vacío debajo de las filas.
    let at = at_bar(&mut w, "uno");
    menu_at(&mut w, at, "Mostrar lugares");
    w.until("sin lugares", |a| !a.s.sidebar_places);
    // Y desde ese espacio vacío se vuelven a mostrar.
    let bar = crate::spots::one("barra-lugares");
    menu_at(&mut w, pos2(bar.center().x, bar.bottom() - 4.0), "Mostrar lugares");
    w.until("con lugares", |a| a.s.sidebar_places);
    // Ocultar los dispositivos desde su primera fila: dejan de verse.
    let first = w.app.computer_places()[0].0.clone();
    let at = at_bar(&mut w, &first);
    menu_at(&mut w, at, "Mostrar dispositivos");
    w.until("sin dispositivos", |a| !a.s.sidebar_devices);
    assert!(in_bar(&mut w, &first).is_none(), "los dispositivos ya no se ven");
}

/// En Linux «Este equipo» es una sección: con la raíz, la carpeta personal y los demás discos.
#[test]
#[cfg(target_os = "linux")]
fn la_raiz_home_y_los_demas_discos() {
    use luna_platform::{Drive, DriveKind};
    let mut w = Win::new(&["uno/"]);
    w.size.y = 1400.0;
    w.until("los discos", |a| !a.drives.is_empty());
    let drive = |root: &str, label: &str, kind| Drive { root: root.into(), label: label.into(), kind, total: 100, free: 40, filesystem: String::new() };
    w.app.drives = vec![drive("/", "sistema", DriveKind::Fixed), drive("/mnt/datos", "", DriveKind::Fixed), drive("/run/media/ana/FOTOS", "FOTOS", DriveKind::Removable)];
    let title = at_bar(&mut w, "Este equipo");
    let rows = ["Raíz", "Home", "datos", "FOTOS"].map(|name| at_bar(&mut w, name));
    assert!(title.y < rows[0].y && rows.windows(2).all(|r| r[0].y < r[1].y), "{rows:?}");
    assert!(in_bar(&mut w, "sistema").is_none(), "el de la raíz no sale dos veces");

    w.click(rows[0]);
    assert_eq!(w.app.pane().loc, Location::Dir("/".into()));
    let home = w.app.kf.home.clone();
    w.click(rows[1]);
    assert_eq!(w.app.pane().loc, Location::Dir(home));

    // Lo que se desenchufa se expulsa; lo demás, se desmonta.
    for (at, text, not) in [(rows[2], "Desmontar", "Expulsar"), (rows[3], "Expulsar", "Desmontar")] {
        let menu = w.click_with(at, PointerButton::Secondary);
        assert!(menu.iter().any(|(s, _)| s == text) && !menu.iter().any(|(s, _)| s == not), "{menu:?}");
        w.press(Key::Escape, Modifiers::NONE);
    }
}

/// Un disco sin montar: con un clic se monta y, si está cifrado, primero pide la contraseña.
#[test]
#[cfg(target_os = "linux")]
fn montar_un_disco() {
    use luna_platform::{DriveKind, Volume};
    let mut w = Win::new(&["uno/"]);
    w.size.y = 1400.0;
    w.until("los discos", |a| !a.drives.is_empty());
    // No existen: UDisks2, si está, dirá que no los encuentra.
    let volume = |name: &str, locked| Volume { device: format!("/dev/luna-prueba-{name}").into(), label: String::new(), kind: DriveKind::Removable, total: 64_000_000_000, locked };
    w.app.volumes = vec![Volume { label: "Fotos".into(), ..volume("a", false) }, volume("b", true)];
    let locked = at_bar(&mut w, "Disco de 64 GB");
    w.click(locked);
    assert!(matches!(&w.app.dialog, Some(Dialog::Input(_))), "pide la contraseña");
    w.write("sésamo");
    assert!(!w.sees("sésamo"), "que no se lee");
    w.press(Key::Escape, Modifiers::NONE);
    assert!(w.app.dialog.is_none());

    let here = w.app.pane().loc.clone();
    let at = at_bar(&mut w, "Fotos");
    w.click(at);
    w.until("que lo cuente", |a| matches!(&a.dialog, Some(Dialog::Errors { .. })));
    assert_eq!(w.app.pane().loc, here, "y se queda donde estaba");
}

/// Quitado un disco, ningún panel sigue en él.
#[test]
#[cfg(target_os = "linux")]
fn los_paneles_dejan_el_disco_quitado() {
    let mut w = Win::new(&["disco/dentro/", "fuera/"]);
    let (ctx, inside, out) = (w.ctx.clone(), w.path("disco/dentro"), Location::Dir(w.path("fuera")));
    w.app.apply(&ctx, Action::GoNewTab(Location::Dir(inside)));
    w.app.apply(&ctx, Action::GoNewTab(out.clone()));
    w.app.apply(&ctx, Action::Ejected(w.path("disco")));
    let at: Vec<_> = w.app.tabs.iter().map(|t| t.panes[0].loc.clone()).collect();
    assert_eq!(at[1..], [Location::Dir("/".into()), out]);
}

/// El panel enseña la papelera, pero con los archivos de prueba: la de verdad no se lista ni
/// se toca.
fn as_trash(w: &mut Win, pane: usize) {
    let t = w.app.cur_tab;
    w.app.tabs[t].panes[pane].loc = Location::Trash;
    w.send(vec![]);
}

/// El botón «Vaciar papelera»: en una barra sobre la lista, a la derecha, sin pisar la lateral.
#[test]
fn boton_de_vaciar_en_la_papelera() {
    let mut w = Win::new(&["informe.txt"]);
    w.app.apply(&w.ctx.clone(), Action::NewTab);
    w.until("la segunda pestaña", |a| !a.pane().loading && !a.pane().dirty);
    assert!(crate::spots::all("vaciar-papelera").is_empty(), "fuera de la papelera no está");
    as_trash(&mut w, 0);
    let [files, tabs, bar, button] = ["archivos", "pestañas", "barra-papelera", "vaciar-papelera"].map(crate::spots::one);
    assert_eq!((bar.left(), bar.right(), bar.top()), (files.left(), files.right(), tabs.bottom()), "debajo de las pestañas y solo sobre los archivos");
    assert!(bar.contains_rect(button) && bar.right() - button.right() <= 10.0, "a la derecha: {button:?} en {bar:?}");

    // Pregunta antes; con Esc no pasa nada.
    w.click(button.center());
    match &w.app.dialog {
        Some(Dialog::Confirm { action: Action::RunJob(job), .. }) => assert!(matches!(job.0.kind, JobKind::EmptyTrash)),
        _ => panic!("no pregunta"),
    }
    w.press(Key::Escape, Modifiers::NONE);
    assert!(w.app.dialog.is_none() && w.app.jobs.is_empty());

    // Aceptado (en las pruebas no borra), mientras se vacía no se vuelve a pedir.
    w.click(button.center());
    w.pick("Vaciar");
    assert_eq!(w.app.jobs.len(), 1);
    w.pause();
    w.click(button.center());
    assert!(w.app.dialog.is_none(), "ya se está vaciando");
    w.app.jobs.clear();

    // Y con la papelera vacía tampoco.
    w.app.pane_mut().visible.clear();
    w.app.pane_mut().entries.clear();
    w.pause();
    w.click(button.center());
    assert!(w.app.dialog.is_none(), "no hay nada que vaciar");
}

/// Con dos paneles, la barra es solo del que está en la papelera.
#[test]
fn la_barra_es_del_panel_en_la_papelera() {
    let mut w = Win::new(&["informe.txt"]);
    w.app.apply(&w.ctx.clone(), Action::ToggleSplit);
    w.until("los dos paneles", |a| a.tab().panes.iter().all(|p| !p.loading && !p.dirty));
    as_trash(&mut w, 1);
    let [files, bar] = ["archivos", "barra-papelera"].map(crate::spots::one);
    assert!(bar.left() > files.center().x - 1.0 && bar.right() == files.right(), "{bar:?} en {files:?}");
}
