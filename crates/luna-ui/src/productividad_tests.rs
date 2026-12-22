//! La 0.9.3 con la ventana entera: la paleta de comandos, las pestañas fijas y recuperadas, los
//! espacios de trabajo, el terminal de cada pestaña y la sesión que vuelve al arrancar.

use crate::app::{Action, Dialog, LunaApp};
use crate::keys_tests::{Win, CTRL};
use crate::layout_tests::app_with;
use crate::pestanas_tests::{drag, order, release, with_tabs};
use crate::spots;
use egui::{pos2, Key, Modifiers, PointerButton, ViewportCommand};
use luna_core::Location;

const NONE: Modifiers = Modifiers::NONE;
const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..CTRL };

fn act(w: &mut Win, a: Action) {
    w.app.apply(&w.ctx.clone(), a);
    w.send(vec![]);
}

fn go(w: &mut Win, name: &str) {
    let to = Location::Dir(w.path(name));
    act(w, Action::Go(to));
}

fn in_palette(w: &Win) -> Option<Vec<String>> {
    match &w.app.dialog {
        Some(Dialog::Palette(p)) => Some(p.names().iter().map(|s| s.to_string()).collect()),
        _ => None,
    }
}

fn dirs(a: &LunaApp) -> Vec<Vec<String>> {
    a.tabs.iter().map(|t| t.panes.iter().map(|p| p.loc.dir().and_then(|d| d.file_name()).unwrap_or_default().to_string_lossy().into_owned()).collect()).collect()
}

/// Cierra Luna y la vuelve a abrir sin argumentos.
fn restart(w: &mut Win) -> LunaApp {
    w.app.on_close();
    app_with(w.tmp.path(), vec![]).0
}

#[test]
fn la_paleta_con_el_teclado_y_con_el_raton() {
    let mut w = Win::new(&["a.txt", ".oculto"]);
    w.press(Key::P, CTRL_SHIFT);
    let all = in_palette(&w).expect("no se abre");
    assert!(all.len() > 30 && !all.contains(&"Renombrar".into()), "sin nada elegido no se renombra: {all:?}");
    w.write("ocultos arch");
    assert_eq!(in_palette(&w).unwrap(), ["Mostrar archivos ocultos"]);
    w.press(Key::Enter, NONE);
    assert!(in_palette(&w).is_none() && w.app.s.show_hidden);

    // Esc la cierra sin hacer nada, y lo tecleado no ha movido la lista.
    w.pick("a.txt");
    w.press(Key::P, CTRL_SHIFT);
    w.write("renom");
    w.press(Key::Escape, NONE);
    assert!(in_palette(&w).is_none() && w.app.pane().rename.is_none());
    assert_eq!(w.chosen(), ["a.txt"]);

    // Con el ratón; y las flechas eligen otra fila.
    w.press(Key::P, CTRL_SHIFT);
    w.write("renom");
    w.pick("Renombrar");
    assert!(w.app.pane().rename.is_some());
    w.press(Key::Escape, NONE);
    w.press(Key::P, CTRL_SHIFT);
    w.write("vista:");
    let views = in_palette(&w).unwrap();
    w.press(Key::ArrowDown, NONE);
    w.press(Key::Enter, NONE);
    let name = &crate::topbar::view_names()[w.app.pane().mode as usize];
    assert_eq!(views[1], format!("Vista: {name}"));

    // Lo que no hay no hace nada, y Ctrl+P sigue siendo «Ir a una carpeta».
    w.press(Key::P, CTRL_SHIFT);
    w.write("zzz");
    w.press(Key::Enter, NONE);
    assert_eq!(in_palette(&w), Some(vec![]));
    w.press(Key::Escape, NONE);
    w.press(Key::P, CTRL);
    assert!(matches!(w.app.dialog, Some(Dialog::Jump(_))));
}

#[test]
fn las_pestanas_fijas() {
    let mut w = with_tabs(&["una/", "dos/", "tres/"], &["una", "dos", "tres"]);
    // Con el menú de la pestaña: pasa delante y sigue viéndose la de antes.
    let at = spots::all("pestaña")[2].center();
    w.click_with(at, PointerButton::Secondary);
    w.pick("Fijar la pestaña");
    assert_eq!((order(&w), w.app.cur_tab), (vec!["dos".into(), "carpeta".into(), "una".into(), "tres".to_string()], 1));
    act(&mut w, Action::PinTab(3));
    assert_eq!(order(&w), ["dos", "tres", "carpeta", "una"]);

    // No se cierran, ni con el teclado ni con el botón central.
    act(&mut w, Action::SelectTab(0));
    w.press(Key::W, CTRL);
    w.click_with(spots::all("pestaña")[1].center(), PointerButton::Middle);
    assert_eq!(order(&w).len(), 4);
    assert!(w.app.status.as_ref().unwrap().0.contains("fijada"));

    // Arrastrando no salen de las suyas, ni entran las otras.
    for (from, to, want) in [(0, 3, ["tres", "dos", "carpeta", "una"]), (3, 0, ["tres", "dos", "una", "carpeta"])] {
        let tabs = spots::all("pestaña");
        let (from, to) = (pos2(tabs[from].left() + 20.0, tabs[from].center().y), tabs[to].center());
        drag(&mut w, from, to);
        release(&mut w, to);
        assert_eq!(order(&w), want);
    }

    // «Cerrar las demás» las respeta.
    act(&mut w, Action::CloseOthers(2));
    assert_eq!(order(&w), ["tres", "dos", "una"]);
    // La chincheta las suelta.
    w.click(spots::all("desfijar-pestaña")[0].center());
    assert_eq!((order(&w), w.app.tabs.iter().filter(|t| t.pinned).count()), (vec!["dos".into(), "tres".into(), "una".to_string()], 1));

    // Si queda sola y fija, se sigue viendo, y Ctrl+W no cierra la ventana.
    act(&mut w, Action::SelectTab(0));
    act(&mut w, Action::CloseOthers(0));
    w.commands.clear();
    w.press(Key::W, CTRL);
    assert_eq!((order(&w), spots::all("pestaña").len()), (vec!["dos".to_string()], 1));
    assert!(!w.commands.contains(&ViewportCommand::Close));
    w.click(spots::one("desfijar-pestaña").center());
    w.send(vec![]);
    assert!(spots::all("pestaña").is_empty());
}

#[test]
fn recuperar_las_cerradas() {
    let mut w = with_tabs(&["una/", "una/dentro/", "dos/", "tres/"], &["una", "dos", "tres"]);
    w.press(Key::T, CTRL_SHIFT);
    assert_eq!(w.app.tabs.len(), 4, "no hay ninguna cerrada");
    // Con dos paneles, su reparto, su vista y por dónde se había pasado.
    act(&mut w, Action::SelectTab(1));
    go(&mut w, "una/dentro");
    act(&mut w, Action::SetView(3));
    act(&mut w, Action::ToggleSplit);
    go(&mut w, "tres");
    w.app.tabs[1].split = 0.3;
    w.press(Key::W, CTRL);
    act(&mut w, Action::SelectTab(1));
    w.press(Key::W, CTRL);
    assert_eq!(dirs(&w.app), [["carpeta"], ["tres"]]);

    // De la última a la primera, cada una en su sitio.
    w.press(Key::T, CTRL_SHIFT);
    assert_eq!((dirs(&w.app).concat(), w.app.cur_tab), (vec!["carpeta".into(), "dos".into(), "tres".to_string()], 1));
    w.press(Key::T, CTRL_SHIFT);
    let t = w.app.tab();
    assert_eq!((dirs(&w.app)[1].clone(), t.active, t.split, t.panes[0].mode), (vec!["dentro".into(), "tres".to_string()], 1, 0.3, 3));
    act(&mut w, Action::FocusPane(0));
    act(&mut w, Action::Back);
    assert_eq!(dirs(&w.app)[1][0], "una");

    // La que ya no tiene carpeta se salta.
    act(&mut w, Action::CloseTab(3));
    act(&mut w, Action::CloseTab(2));
    std::fs::remove_dir(w.path("dos")).unwrap();
    w.press(Key::T, CTRL_SHIFT);
    assert_eq!(dirs(&w.app).last().unwrap(), &["tres"]);
    w.press(Key::T, CTRL_SHIFT);
    assert!(w.app.status.as_ref().unwrap().0.starts_with("No hay pestañas cerradas"));
}

#[test]
fn los_espacios_de_trabajo() {
    let mut w = with_tabs(&["una/", "dos/", "tres/"], &["una"]);
    act(&mut w, Action::ToggleSplit);
    go(&mut w, "dos");
    act(&mut w, Action::PinTab(1));
    let saved = dirs(&w.app);
    // Se guarda con la paleta y escribiendo el nombre.
    w.press(Key::P, CTRL_SHIFT);
    w.write("guardar esp");
    w.press(Key::Enter, NONE);
    w.write("proyecto");
    w.press(Key::Enter, NONE);
    assert_eq!(w.app.workspaces.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["proyecto"]);

    // Con otras pestañas, abrirlo pone las suyas; las que había se recuperan.
    act(&mut w, Action::PinTab(0));
    act(&mut w, Action::CloseOthers(0));
    go(&mut w, "tres");
    if w.app.tab().panes.len() > 1 {
        act(&mut w, Action::ToggleSplit);
    }
    let before = dirs(&w.app);
    // Desde el menú de Luna.
    w.pick("Luna");
    let row = w.at("Pestañas y espacios de trabajo");
    w.click(row);
    w.send(vec![]);
    w.pick("proyecto");
    assert_eq!((dirs(&w.app), w.app.tabs[0].pinned), (saved.clone(), true));
    w.press(Key::T, CTRL_SHIFT);
    assert!(dirs(&w.app).contains(&before[0]), "{:?} no tiene {before:?}", dirs(&w.app));

    // El mismo nombre (aun con otras mayúsculas) pregunta antes de cambiarlo.
    act(&mut w, Action::WorkspaceName("Proyecto".into()));
    assert!(matches!(w.app.dialog, Some(Dialog::Confirm { .. })));
    w.press(Key::Escape, NONE);
    assert_eq!(w.app.workspaces[0].layout.tabs.len(), 2);
    act(&mut w, Action::WorkspaceName("Proyecto".into()));
    w.press(Key::Enter, NONE);
    assert_eq!((w.app.workspaces.len(), w.app.workspaces[0].layout.tabs.len()), (1, 3));

    // Sigue ahí al arrancar otra vez; lo que ya no existe se deja fuera y se dice.
    std::fs::remove_dir(w.path("dos")).unwrap();
    let mut again = restart(&mut w);
    assert_eq!(again.workspaces.len(), 1);
    again.apply(&w.ctx.clone(), Action::OpenWorkspace("Proyecto".into()));
    assert!(!dirs(&again).concat().contains(&"dos".to_string()) && again.status.as_ref().unwrap().0.contains("ya no están"), "{:?}", again.status);

    // Un fichero estropeado no se pisa.
    let file = w.tmp.path().join("cfg/workspaces.toml");
    std::fs::write(&file, "esto no = [es toml").unwrap();
    again.apply(&w.ctx.clone(), Action::KeepWorkspace("otro".into()));
    assert!(matches!(again.dialog, Some(Dialog::Errors { .. })));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "esto no = [es toml");
    std::fs::remove_file(&file).unwrap();
    again.dialog = None;
    again.apply(&w.ctx.clone(), Action::KeepWorkspace("otro".into()));
    again.apply(&w.ctx.clone(), Action::RemoveWorkspace("otro".into()));
    assert!(again.workspaces.is_empty() && again.dialog.is_none());
}

#[test]
fn la_sesion_vuelve_al_arrancar() {
    let mut w = with_tabs(&["una/", "dos/", "tres/"], &["una", "dos", "tres"]);
    act(&mut w, Action::PinTab(3));
    act(&mut w, Action::SelectTab(2));
    act(&mut w, Action::ToggleSplit);
    go(&mut w, "tres");
    act(&mut w, Action::SetView(2));
    w.app.tabs[2].split = 0.7;
    let mut want = w.app.layout();
    want.forget_history();
    let again = restart(&mut w);
    assert_eq!(again.layout(), want);
    assert!(again.tabs[0].pinned && again.cur_tab == 2);

    // Lo borrado entretanto no vuelve: de la vista dividida queda el otro panel.
    std::fs::remove_dir(w.path("una")).unwrap();
    std::fs::remove_dir(w.path("dos")).unwrap();
    let again = app_with(w.tmp.path(), vec![]).0;
    assert_eq!((dirs(&again).concat(), again.cur_tab), (vec!["tres".into(), "carpeta".into(), "tres".to_string()], 2));

    // De una versión que no la conoce: solo las carpetas de `luna.conf`, como siempre.
    std::fs::write(w.tmp.path().join("cfg/session.toml"), "tabs = 3").unwrap();
    let again = app_with(w.tmp.path(), vec![]).0;
    assert_eq!(dirs(&again).iter().map(|t| t[0].as_str()).collect::<Vec<_>>(), ["tres", "carpeta"]);
    // Con una carpeta en la línea de órdenes, solo esa.
    w.app.save_settings();
    w.app.s.session_split = false;
    w.app.save_settings();
    let again = app_with(w.tmp.path(), vec![(Location::Dir(w.path("tres")), vec![])]).0;
    assert_eq!(dirs(&again), [["tres"]]);
}

/// Los terminales de verdad, con el `sh` del sistema.
#[cfg(target_os = "linux")]
mod terminal {
    use super::*;
    use egui::Event;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    fn open(w: &mut Win) {
        w.app.s.terminal_shell = "/bin/sh".into();
        w.press(Key::F4, NONE);
        assert!(w.app.terms.has_focus());
        // Hasta que espera órdenes.
        let tab = w.app.tab().id();
        w.until("el intérprete", |a| !a.terms.is_busy(tab));
        settle(w);
    }

    fn settle(w: &mut Win) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(250) {
            w.send(vec![]);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn order_in(w: &mut Win, line: &str) {
        w.send(vec![Event::Text(line.into())]);
        w.press(Key::Enter, NONE);
    }

    fn cwd(w: &Win) -> PathBuf {
        w.app.pane().loc.dir().unwrap().to_path_buf()
    }

    fn canon(p: PathBuf) -> PathBuf {
        std::fs::canonicalize(p).unwrap()
    }

    fn arrives(w: &mut Win, dir: &Path) {
        let dir = dir.to_path_buf();
        w.until("el panel en la carpeta", |a| a.pane().loc.dir() == Some(&dir) && !a.pane().loading);
    }

    /// Con el foco en el terminal, los atajos nuevos son suyos; sin él, de Luna.
    #[test]
    fn los_atajos_respetan_el_foco() {
        let mut w = with_tabs(&["una/", "a.txt"], &["una"]);
        w.pick("a.txt");
        act(&mut w, Action::CloseTab(1));
        open(&mut w);
        for (key, m) in [(Key::P, CTRL_SHIFT), (Key::T, CTRL_SHIFT), (Key::Space, NONE), (Key::W, CTRL)] {
            w.press(key, m);
            assert!(w.app.dialog.is_none() && w.app.tabs.len() == 1, "{key:?} no llega al terminal");
        }
        assert_eq!(w.chosen(), ["a.txt"]);
        w.press(Key::F4, NONE);
        w.press(Key::T, CTRL_SHIFT);
        assert_eq!(w.app.tabs.len(), 2);
        w.press(Key::P, CTRL_SHIFT);
        assert!(in_palette(&w).is_some());
    }

    /// Cada pestaña tiene el suyo, a la vista o no, y se acaba con ella.
    #[test]
    fn cada_pestana_con_el_suyo() {
        let mut w = with_tabs(&["una/", "dos/"], &["una", "dos"]);
        open(&mut w);
        act(&mut w, Action::SelectTab(1));
        assert!(!w.app.terms.open && !w.app.terms.has_focus() && w.app.terms.all.len() == 1);
        open(&mut w);
        assert_eq!((w.app.terms.all.len(), spots::all("terminal-ficha").len()), (2, 1));
        // Al volver está como se dejó, y las teclas son de los archivos.
        act(&mut w, Action::SelectTab(0));
        assert!(w.app.terms.open && !w.app.terms.has_focus());
        assert_eq!((w.app.terms.at, spots::all("terminal-ficha").len()), (0, 1));
        w.press(Key::F4, NONE);
        act(&mut w, Action::SelectTab(1));
        assert!(w.app.terms.open && w.app.terms.at == 1);

        // Con algo en marcha se pregunta antes de cerrarla.
        let tab = w.app.tab().id();
        w.app.show_terminal(None);
        w.send(vec![]);
        w.send(vec![]);
        order_in(&mut w, "sleep 60");
        w.until("la orden en marcha", |a| a.terms.is_busy(tab));
        act(&mut w, Action::CloseTab(usize::MAX));
        assert!(matches!(w.app.dialog, Some(Dialog::Confirm { .. })) && w.app.tabs.len() == 3);
        w.press(Key::Escape, NONE);
        assert_eq!((w.app.tabs.len(), w.app.terms.all.len()), (3, 2));
        act(&mut w, Action::CloseTab(usize::MAX));
        w.press(Key::Enter, NONE);
        assert_eq!((w.app.tabs.len(), w.app.terms.all.len()), (2, 1));
        // Al recuperarla vuelve a tener uno, nuevo.
        w.press(Key::T, CTRL_SHIFT);
        assert!(w.app.terms.open && w.app.terms.all.len() == 2 && !w.app.terms.has_focus());
    }

    /// El panel va donde el terminal, y el terminal donde el panel, sin que se persigan.
    #[test]
    fn las_carpetas_van_a_la_par() {
        let mut w = Win::new(&["una/", "dos/"]);
        let (home, una, dos) = (canon(w.path("")), canon(w.path("una")), canon(w.path("dos")));
        open(&mut w);
        order_in(&mut w, "cd una");
        arrives(&mut w, &una);
        settle(&mut w);
        assert!(cwd(&w) == una && w.app.terms.has_focus(), "le quita las teclas al terminal");
        // Atrás en el panel lleva también al terminal, y nadie vuelve.
        act(&mut w, Action::Back);
        settle(&mut w);
        assert_eq!(canon(cwd(&w)), home);
        order_in(&mut w, "cd dos");
        arrives(&mut w, &dos);
        // Varias seguidas en el panel: se queda en la última.
        for to in [&una, &home, &una] {
            act(&mut w, Action::Go(Location::Dir(to.clone())));
        }
        settle(&mut w);
        assert_eq!(cwd(&w), una);

        // Se puede quitar.
        w.app.s.terminal_leads = false;
        order_in(&mut w, "cd ../dos");
        settle(&mut w);
        assert_eq!(cwd(&w), una);
    }

    /// Lo que se suelta encima se escribe, con sus comillas; no se mueve nada (TER-12).
    #[test]
    fn las_rutas_se_arrastran() {
        let mut w = Win::new(&["un archivo.txt", "b.txt"]);
        open(&mut w);
        let at = w.app.terms.rect.center();
        let (a, b) = (w.path("un archivo.txt"), w.path("b.txt"));
        w.send(vec![Event::Text("ls -d ".into())]);
        // Desde fuera…
        w.drop_files(at, std::slice::from_ref(&a));
        // … y desde la lista.
        let from = w.at("b.txt");
        drag(&mut w, from, at);
        // En las pruebas no se arrastra de verdad: lo que se llevaría, como lo lleva Linux.
        assert_eq!(w.app.dragged, std::slice::from_ref(&b));
        w.app.file_drag = Some(vec![b.clone()]);
        w.send(vec![]);
        release(&mut w, at);
        w.send(vec![Event::Text("> salida 2>&1".into())]);
        w.press(Key::Enter, NONE);
        let out = w.path("salida");
        let want = format!("{}\n{}\n", b.display(), a.display());
        w.until("la orden con las dos rutas", |_| std::fs::read_to_string(&out).is_ok_and(|s| s == want));
        assert!(a.exists() && b.exists());
    }

    /// Con el terminal a la vista al cerrar, al arrancar se abre en su carpeta al ver la pestaña.
    #[test]
    fn el_terminal_vuelve_al_arrancar() {
        let mut w = with_tabs(&["una/"], &["una"]);
        act(&mut w, Action::SelectTab(1));
        open(&mut w);
        act(&mut w, Action::SelectTab(0));
        w.app = restart(&mut w);
        w.app.s.terminal_shell = "/bin/sh".into();
        w.send(vec![]);
        assert!(!w.app.terms.open && w.app.terms.all.is_empty());
        act(&mut w, Action::SelectTab(1));
        w.send(vec![]);
        assert!(w.app.terms.open && w.app.terms.all.len() == 1 && !w.app.terms.has_focus());
        assert_eq!(w.app.terms.dir.as_deref(), Some(w.path("una").as_path()));
    }
}
