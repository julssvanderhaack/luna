//! Las subventanas se ajustan a la ventana: Luna entera, sin ventana de verdad y con los
//! ajustes en una carpeta temporal, dibujada a varios tamaños y con varias letras. Se mira
//! lo que se pinta: que lo de cada página se vea dentro de la ventana y que nada se pise.

use crate::app::{Dialog, LunaApp};
use egui::{vec2, Pos2, Rect, Shape};
use luna_core::Location;

/// Los textos que se ven en lo pintado: (texto, la parte visible).
pub fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
    fn walk(shape: &Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            Shape::Text(t) => {
                // Solo las letras: en una fila que se parte, el texto empieza donde va el
                // cursor y el hueco de antes no es suyo.
                let r = t.galley.rows.iter().filter(|row| !row.row.glyphs.is_empty()).fold(Rect::NOTHING, |acc, row| acc.union(row.rect_without_leading_space()));
                let r = r.translate(t.pos.to_vec2()).intersect(clip);
                if r.is_positive() && !t.galley.text().trim().is_empty() {
                    out.push((t.galley.text().replace('\u{a0}', " "), r));
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in shapes {
        walk(&cs.shape, cs.clip_rect, &mut out);
    }
    out
}

/// Los textos recortados (los que acaban en «…»), salvo los que no se ven.
pub fn cut_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    fn walk(shape: &Shape, clip: Rect, out: &mut Vec<String>) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            Shape::Text(t) if t.galley.elided && clip.intersects(t.visual_bounding_rect()) => out.push(t.galley.text().to_string()),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in shapes {
        walk(&cs.shape, cs.clip_rect, &mut out);
    }
    out
}

/// Un fotograma con esa entrada (teclas, ratón, hora).
pub fn paint(app: &mut LunaApp, ctx: &egui::Context, mut input: egui::RawInput) -> egui::FullOutput {
    let mut frame = eframe::Frame::_new_kittest();
    eframe::App::raw_input_hook(app, ctx, &mut input);
    ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame))
}

/// Las texturas que no se van a usar (egui se queja si se pierden sin más).
pub fn drop_textures(mut delta: egui::TexturesDelta) {
    delta.clear();
}

/// Dibuja unos cuantos pasos (lo que se mide se coloca en el segundo) y devuelve los textos.
pub fn draw(app: &mut LunaApp, ctx: &egui::Context, size: egui::Vec2) -> Vec<(String, Rect)> {
    let mut seen = Vec::new();
    for _ in 0..4 {
        let mut out = paint(app, ctx, egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() });
        drop_textures(std::mem::take(&mut out.textures_delta));
        seen = texts(&out.shapes);
    }
    seen
}

/// Lo que pinta una subventana o una lista: lo pintado con ella menos lo pintado sin ella.
pub fn added(with: Vec<(String, Rect)>, without: &[(String, Rect)]) -> Vec<(String, Rect)> {
    let mut rest: Vec<&(String, Rect)> = without.iter().collect();
    with.into_iter()
        .filter(|t| match rest.iter().position(|b| b.0 == t.0 && b.1 == t.1) {
            Some(i) => {
                rest.swap_remove(i);
                false
            }
            None => true,
        })
        .collect()
}

/// Luna abierta en `tmp\carpeta`, con los ajustes por defecto guardados en `tmp`.
pub fn app(tmp: &std::path::Path) -> (LunaApp, egui::Context) {
    app_with(tmp, vec![(Location::Dir(tmp.join("carpeta")), None)])
}

/// Luna arrancada con `start` (lugares y, en su caso, archivo a seleccionar: CLI-01).
pub fn app_with(tmp: &std::path::Path, start: Vec<(Location, Option<std::path::PathBuf>)>) -> (LunaApp, egui::Context) {
    // Las variables son de todo el proceso: de una en una, que las pruebas van a la vez.
    static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    // Nunca los ajustes de verdad.
    std::env::set_var("LUNA_CONFIG_DIR", tmp.join("cfg"));
    std::env::set_var("LUNA_CACHE_DIR", tmp.join("cache"));
    std::fs::create_dir_all(tmp.join("carpeta")).unwrap();
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    (LunaApp::new(&cc, start), ctx)
}

/// Nada se pisa (salvo un poco en los bordes).
pub fn apart(at: &str, seen: &[(String, Rect)]) {
    for (i, (a, ra)) in seen.iter().enumerate() {
        for (b, rb) in &seen[i + 1..] {
            let both = ra.intersect(*rb);
            let small = ra.area().min(rb.area());
            assert!(!both.is_positive() || both.area() < 0.15 * small, "{at}: «{a}» {ra:?} pisa «{b}» {rb:?}");
        }
    }
}

#[test]
fn ajustes_a_escala() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut app, ctx) = app(tmp.path());
    // Los discos de la barra lateral se leen en segundo plano: que estén ya en lo de detrás.
    while app.drives.is_empty() {
        draw(&mut app, &ctx, vec2(600.0, 420.0));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // La primera opción de cada página y sección (ninguna es también el nombre de un botón).
    let pages: [(usize, u8, &str); 9] = [
        (0, 0, "Mostrar archivos ocultos"),
        (1, 0, "Tema"),
        (1, 1, "Tipografía de la interfaz"),
        (1, 2, "Redondez de las esquinas"),
        (1, 3, "Estilo de la barra"),
        (2, 0, "Mostrar la barra lateral"),
        (3, 0, "Abrir con un solo clic"),
        (4, 0, "Mostrar miniaturas"),
        (5, 0, "Intérprete"),
    ];
    for font in [14.0, 20.0] {
        app.s.ui_font_size = font;
        app.restyle(&ctx);
        for (w, h) in [(1100.0, 700.0), (2060.0, 1120.0), (720.0, 560.0), (600.0, 420.0), (480.0, 320.0)] {
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
            app.dialog = None;
            let behind = draw(&mut app, &ctx, screen.size());
            for (tab, sub, want) in pages {
                app.dialog = Some(Dialog::Settings);
                app.settings_tab = tab;
                app.settings_sub = sub;
                let seen = added(draw(&mut app, &ctx, screen.size()), &behind);
                let at = format!("{w}×{h}, letra {font}, página {tab}.{sub}");
                // La página (en su botón o en el desplegable), su primera opción y el marco.
                let page = crate::settings_dlg::PAGES[tab];
                let is = |s: &str, t: &str| s == t || (t == page && s.starts_with(&format!("{page} ›")));
                for t in [want, "Ajustes", "Cerrar", "Buscar en Ajustes", page] {
                    assert!(seen.iter().any(|(s, r)| is(s, t) && screen.contains_rect(*r)), "{at}: no se ve «{t}»; se ve {:?}", seen.iter().map(|s| &s.0).collect::<Vec<_>>());
                }
                // Sin botones para todas las páginas, el desplegable las tiene.
                if !seen.iter().any(|(s, _)| s == "Terminal") {
                    let id = egui::Id::unique("luna-ajustes-paginas");
                    ctx.data_mut(|d| d.insert_temp(id, true));
                    let open = added(draw(&mut app, &ctx, screen.size()), &behind);
                    // Todas si hay sitio; si no, la lista se desplaza y enseña las que caben.
                    let entries = crate::settings_dlg::compact_entries();
                    let shown = entries.iter().filter(|e| open.iter().any(|(s, r)| *s == e.2 && screen.contains_rect(*r))).count();
                    let need = if h >= 560.0 { entries.len() } else { 3 };
                    assert!(shown >= need, "{at}: el desplegable enseña {shown} páginas; se ve {:?}", open.iter().map(|s| (&s.0, s.1)).collect::<Vec<_>>());
                    ctx.data_mut(|d| d.insert_temp(id, false));
                }
                apart(&at, &seen);
            }
        }
    }
    app.dialog = None;
}

/// CLI-01 en la ventana: un archivo dado abre su carpeta con él seleccionado.
#[test]
fn cli_un_archivo_abre_su_carpeta_seleccionado() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("carpeta");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("elegido.txt");
    std::fs::write(&file, b"x").unwrap();
    let (mut app, ctx) = app_with(tmp.path(), vec![(Location::Dir(dir), Some(file.clone()))]);
    let key = luna_core::places::path_key(&file);
    for _ in 0..200 {
        draw(&mut app, &ctx, vec2(900.0, 600.0));
        if app.pane().selected.contains(&key) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.pane().selected.contains(&key), "el archivo dado queda seleccionado: {:?}", app.pane().selected);
}

#[test]
fn las_demas_a_escala() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut app, ctx) = app(tmp.path());
    let long = "Se va a mover a la papelera un elemento con un nombre bastante largo para ver que el texto se parte en líneas. ".repeat(4);
    for (w, h) in [(1100.0, 700.0), (480.0, 320.0)] {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
        let dialogs = [
            (Dialog::About, "Luna.", "Cerrar"),
            (Dialog::Shortcuts, "Atajos de teclado", "Cerrar"),
            (Dialog::Confirm { title: "¿Mover a la papelera?".into(), text: long.clone(), ok: "Mover".into(), action: crate::app::Action::Refresh }, "¿Mover a la papelera?", "Cancelar"),
        ];
        for (d, title, button) in dialogs {
            app.dialog = Some(d);
            let seen = draw(&mut app, &ctx, screen.size());
            // El título y los botones siempre a la vista (el cuerpo se desplaza si no cabe).
            for t in [title, button] {
                assert!(seen.iter().any(|(s, r)| s == t && screen.contains_rect(*r)), "{w}×{h}: no se ve «{t}»");
            }
        }
    }
    app.dialog = None;
}
