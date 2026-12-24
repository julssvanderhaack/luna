//! Las teclas, con Luna entera y sin ventana de verdad (en carpetas temporales): cada atajo
//! hace lo suyo, y escribir en la lista salta al nombre sin esconder nada.

use crate::app::{Action, LunaApp, Tone};
use crate::layout_tests::{app, cut_texts, drop_textures, paint, texts};
use egui::{vec2, Event, Key, Modifiers, Pos2, Rect};
use luna_core::ops::{JobKind, JobResult, JobSpec};
use std::time::{Duration, Instant};

pub const CTRL: Modifiers = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };

/// Un archivo soltado, como lo entrega la ventana.
#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Luna con unos archivos y un reloj que se adelanta a mano.
pub struct Win {
    pub app: LunaApp,
    pub ctx: egui::Context,
    pub size: egui::Vec2,
    /// Para guardar lo que se ve (`shots`).
    pub canvas: Option<crate::shots::Canvas>,
    /// Lo que se le ha pedido a la ventana (cerrarla, maximizarla…).
    pub commands: Vec<egui::ViewportCommand>,
    /// Dentro de cuánto ha pedido pintarse otra vez (en reposo, nunca).
    pub repaint_in: Duration,
    /// Los textos del último fotograma que no caben enteros.
    pub cut: Vec<String>,
    time: f64,
    /// Al final: se borra cuando ya no queda nada vigilándola.
    pub tmp: tempfile::TempDir,
}

impl Win {
    /// `files`: lo que hay en la carpeta; con `/` al final, una carpeta.
    pub fn new(files: &[&str]) -> Win {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("carpeta");
        std::fs::create_dir_all(&dir).unwrap();
        for f in files {
            match f.strip_suffix('/') {
                Some(d) => std::fs::create_dir_all(dir.join(d)).unwrap(),
                None => std::fs::write(dir.join(f), "prueba").unwrap(),
            }
        }
        let (mut app, ctx) = app(tmp.path());
        app.s.preview_audio = false;
        let mut w = Win { app, ctx, size: vec2(1100.0, 700.0), canvas: None, commands: vec![], cut: vec![], time: 10.0, tmp, repaint_in: Duration::ZERO };
        // Y los discos de la barra lateral, que llegan cuando quieren: que no cambien nada a medias.
        w.until("el listado y los discos", |a| !a.pane().loading && !a.pane().dirty && !a.drives.is_empty());
        w
    }

    /// Un fotograma con esos sucesos.
    pub fn send(&mut self, events: Vec<Event>) -> Vec<(String, Rect)> {
        self.frame(egui::RawInput { events, ..Default::default() })
    }

    /// Suelta esos archivos en `at`, como llega un arrastre (de Luna o del Explorador).
    pub fn drop_files(&mut self, at: Pos2, paths: &[std::path::PathBuf]) {
        let dropped_files = paths.iter().map(|p| std::sync::Arc::new(Dropped(p.clone())) as egui::DroppedFileHandle).collect();
        self.frame(egui::RawInput { events: vec![Event::PointerMoved(at)], dropped_files, ..Default::default() });
        self.send(vec![]);
    }

    fn frame(&mut self, input: egui::RawInput) -> Vec<(String, Rect)> {
        self.time += 0.02;
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, self.size));
        let mut out = paint(&mut self.app, &self.ctx, egui::RawInput { screen_rect, time: Some(self.time), ..input });
        let seen = texts(&out.shapes);
        self.cut = cut_texts(&out.shapes);
        self.repaint_in = out.viewport_output.get(&egui::ViewportId::ROOT).map_or(Duration::MAX, |v| v.repaint_delay);
        self.commands.extend(out.viewport_output.remove(&egui::ViewportId::ROOT).map(|v| v.commands).unwrap_or_default());
        let delta = std::mem::take(&mut out.textures_delta);
        match &mut self.canvas {
            Some(c) => c.take(out.shapes, delta),
            None => drop_textures(delta),
        }
        seen
    }

    /// Fotogramas hasta que se cumpla (lo que se lee va en segundo plano).
    pub fn until(&mut self, what: &str, done: impl Fn(&LunaApp) -> bool) {
        let start = Instant::now();
        while !done(&self.app) {
            assert!(start.elapsed() < Duration::from_secs(20), "no llega: {what}");
            self.send(vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn press(&mut self, key: Key, modifiers: Modifiers) -> Vec<(String, Rect)> {
        let ev = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.send(vec![Event::ModifiersChanged(modifiers), ev(true)]);
        self.send(vec![ev(false), Event::ModifiersChanged(Modifiers::NONE)]);
        self.send(vec![])
    }

    /// Teclea letra a letra, como llega de Windows: la tecla y, detrás, su texto.
    pub fn write(&mut self, text: &str) {
        for c in text.chars() {
            let key = if c == ' ' { Some(Key::Space) } else { Key::from_name(&c.to_uppercase().to_string()) };
            let ev = |pressed| key.map(|key| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
            let events = [ev(true), Some(Event::Text(c.to_string())), ev(false)];
            self.send(events.into_iter().flatten().collect());
        }
        self.send(vec![]);
    }

    /// Deja pasar un rato sin teclear: lo siguiente es ya otro nombre.
    pub fn pause(&mut self) {
        self.wait(4.0);
    }

    pub fn wait(&mut self, seconds: f64) {
        self.time += seconds;
        self.send(vec![]);
    }

    pub fn click(&mut self, pos: Pos2) -> Vec<(String, Rect)> {
        self.click_with(pos, egui::PointerButton::Primary)
    }

    pub fn click_with(&mut self, pos: Pos2, button: egui::PointerButton) -> Vec<(String, Rect)> {
        let ev = |pressed| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
        self.send(vec![Event::PointerMoved(pos)]);
        self.send(vec![ev(true)]);
        self.send(vec![ev(false)]);
        self.send(vec![])
    }

    /// Dónde está ese texto; si sale varias veces, el que se pinta el último (los menús y las
    /// subventanas van encima de lo demás).
    pub fn at(&mut self, text: &str) -> Pos2 {
        let seen = self.send(vec![]);
        seen.iter().rev().find(|(s, _)| s == text).unwrap_or_else(|| panic!("no se ve «{text}»: {seen:?}")).1.center()
    }

    pub fn sees(&mut self, text: &str) -> bool {
        self.send(vec![]).iter().any(|(s, _)| s == text)
    }

    /// Pulsa ese texto.
    pub fn pick(&mut self, text: &str) {
        let at = self.at(text);
        self.click(at);
    }

    /// Abre el menú del clic derecho de `name` (o, sin nombre, el de la carpeta) y los submenús
    /// `subs`, uno dentro de otro.
    pub fn menu(&mut self, name: &str, subs: &[&str]) {
        self.size = vec2(1100.0, 1150.0);
        self.send(vec![]);
        let at = if name.is_empty() { egui::pos2(1000.0, 1050.0) } else { self.at(name) };
        self.click_with(at, egui::PointerButton::Secondary);
        for sub in subs {
            let row = self.at(sub);
            self.send(vec![Event::PointerMoved(row)]);
            for _ in 0..4 {
                self.send(vec![]);
            }
        }
    }

    /// Espera a que se vea ese texto.
    pub fn wait_for(&mut self, text: &str) {
        let start = Instant::now();
        while !self.sees(text) {
            assert!(start.elapsed() < Duration::from_secs(20), "no llega «{text}»: {:?}", self.send(vec![]));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Espera a que acabe lo que hay en segundo plano; devuelve lo que dice la barra de estado.
    pub fn finish(&mut self) -> String {
        self.until("que acabe", |a| a.chores.is_empty() && a.jobs.is_empty());
        self.until("el listado", |a| !a.pane().loading && !a.pane().dirty && a.pane().reload_at.is_none());
        self.app.status.as_ref().map(|s| s.0.clone()).unwrap_or_default()
    }

    pub fn path(&self, name: &str) -> std::path::PathBuf {
        self.tmp.path().join("carpeta").join(name)
    }

    /// Los nombres que se ven en la lista.
    pub fn names(&self) -> Vec<String> {
        let p = self.app.pane();
        p.visible.iter().map(|(i, _)| p.entries[*i].display.clone()).collect()
    }

    /// Los seleccionados.
    pub fn chosen(&self) -> Vec<String> {
        self.app.pane().selection().iter().map(|e| e.display.clone()).collect()
    }
}

#[test]
fn escribir_salta_al_nombre() {
    let mut w = Win::new(&["mis fotos/", "abeja.txt", "Árbol.md", "informe.txt", "indice.txt", "notas.md"]);
    let all = w.names();
    assert_eq!(all, ["mis fotos", "abeja.txt", "Árbol.md", "indice.txt", "informe.txt", "notas.md"]);
    // Lo tecleado seguido se suma: «inf» pasa de índice a informe.
    w.write("in");
    assert_eq!(w.chosen(), ["indice.txt"]);
    w.write("f");
    assert_eq!(w.chosen(), ["informe.txt"]);
    // Tras una pausa empieza otro nombre, sin mirar tildes; repetir la letra va pasando.
    w.pause();
    w.write("a");
    assert_eq!(w.chosen(), ["abeja.txt"]);
    w.write("a");
    assert_eq!(w.chosen(), ["Árbol.md"]);
    w.write("a");
    assert_eq!(w.chosen(), ["abeja.txt"]);
    // Con espacios dentro del nombre.
    w.pause();
    w.write("MIS F");
    assert_eq!(w.chosen(), ["mis fotos"]);
    // Lo que no está no mueve nada.
    w.pause();
    w.write("zz");
    assert_eq!(w.chosen(), ["mis fotos"]);
    // Nunca esconde nada ni abre ningún campo.
    assert_eq!(w.names(), all);
    assert!(!w.ctx.text_edit_focused());
}

#[test]
fn al_entrar_en_otra_carpeta_empieza_otro_nombre() {
    let mut w = Win::new(&["mis fotos/", "mis fotos/Playa.jpg", "otra.txt"]);
    w.write("mis");
    w.press(Key::Enter, Modifiers::NONE);
    w.until("la carpeta abierta", |a| a.pane().loc.dir().is_some_and(|d| d.ends_with("mis fotos")) && !a.pane().loading && !a.pane().dirty);
    w.write("p");
    assert_eq!(w.chosen(), ["Playa.jpg"]);
}

#[test]
fn buscar_es_solo_el_panel_lateral() {
    let mut w = Win::new(&["informe.txt", "notas.md"]);
    w.app.s.sidebar_visible = false;
    w.press(Key::F, CTRL);
    assert!(w.app.s.sidebar_visible && w.app.side_tab == 1);
    // El campo queda listo para escribir, y lo escrito no toca la lista.
    w.write("inf");
    assert_eq!(w.app.search.query, "inf");
    assert_eq!(w.names(), ["informe.txt", "notas.md"]);
    assert!(w.chosen().is_empty());
    w.until("lo encontrado", |a| !a.search.running && !a.search.results.is_empty());
    assert_eq!(w.app.search.results.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["informe.txt"]);
}

#[test]
fn buscar_permite_incluir_subcarpetas_en_ambos_modos() {
    let mut w = Win::new(&["prueba.txt", "sub/", "sub/prueba interior.txt"]);
    let resultados = |w: &Win| w.app.search.results.iter().map(|r| r.name.clone()).collect::<Vec<_>>();
    w.press(Key::F, CTRL);
    w.write("prueba");
    w.until("la búsqueda por nombre", |a| !a.search.running && !a.search.results.is_empty());
    assert_eq!(resultados(&w), ["prueba.txt", "prueba interior.txt"]);

    w.pick("Incluir subcarpetas");
    w.until("solo los nombres de la carpeta", |a| !a.search.running);
    assert_eq!(resultados(&w), ["prueba.txt"]);

    w.pick("Contenido");
    w.until("solo el contenido de la carpeta", |a| !a.search.running);
    assert_eq!(resultados(&w), ["prueba.txt"]);
    assert_eq!(w.app.search.results[0].lines[0].text, "prueba");

    w.pick("Incluir subcarpetas");
    w.until("también el contenido de las subcarpetas", |a| !a.search.running);
    assert_eq!(resultados(&w), ["prueba.txt", "prueba interior.txt"]);
}

#[test]
fn al_mover_lo_dice_en_verde() {
    let largo = "un nombre de archivo que no acaba nunca de escribirse.txt";
    let mut w = Win::new(&["destino/", "fotos/", "a.txt", "b.txt", "c.txt", largo]);
    let dest = w.path("destino");
    let mover = |w: &mut Win, names: &[&str], moving: bool| {
        let paths = names.iter().map(|n| w.path(n)).collect();
        w.app.apply(&w.ctx.clone(), Action::TransferPaths { moving, paths, dest: dest.clone() });
        w.finish()
    };
    assert_eq!(mover(&mut w, &["a.txt"], true), "Archivo «a.txt» movido a «destino»");
    assert_eq!(w.app.status_tone, Tone::Good);
    assert!(w.sees("Archivo «a.txt» movido a «destino»"), "no está en la barra");
    assert_eq!(mover(&mut w, &["fotos"], true), "Carpeta «fotos» movida a «destino»");
    assert_eq!(mover(&mut w, &["b.txt", "c.txt"], true), "2 elementos movidos a «destino»");
    // Un nombre largo pierde el centro, para que se lea adónde ha ido.
    assert_eq!(mover(&mut w, &[largo], true), "Archivo «un nombre de archivo q… escribirse.txt» movido a «destino»");
    // Deshacer lo dice a su manera, sin verde; y copiar no es mover.
    w.press(Key::Z, CTRL);
    assert!(w.finish().starts_with("Deshecho"), "{:?}", w.app.status);
    assert_eq!(w.app.status_tone, Tone::Plain);
    w.app.status = None;
    assert!(!mover(&mut w, &["destino/a.txt"], false).contains("movido"));
}

#[test]
fn a_la_papelera_lo_dice_en_naranja() {
    let mut w = Win::new(&["fotos/", "a.txt", "b.txt", "c.txt"]);
    // La papelera de verdad no se toca: se borran aquí y se le da a Luna el resultado que
    // daría el trabajo.
    let mut tirar = |names: &[&str]| {
        let paths: Vec<_> = names.iter().map(|n| w.path(n)).collect();
        let spec = JobSpec::new(JobKind::Trash, paths.clone());
        w.app.note_folders(&spec);
        for p in &paths {
            if p.is_dir() { std::fs::remove_dir(p) } else { std::fs::remove_file(p) }.unwrap();
        }
        let pairs = paths.into_iter().map(|p| (p.clone(), p)).collect();
        w.app.job_finished(JobResult { id: 0, spec, errors: Vec::new(), pairs, cancelled: false, denied: Vec::new(), denied_errors: 0 });
        assert_eq!(w.app.status_tone, Tone::Warn);
        let text = w.app.status.clone().unwrap().0;
        assert!(w.sees(&text), "no está en la barra: {text}");
        text
    };
    assert_eq!(tirar(&["a.txt"]), "Archivo «a.txt» movido a la papelera");
    assert_eq!(tirar(&["fotos"]), "Carpeta «fotos» movida a la papelera");
    assert_eq!(tirar(&["b.txt", "c.txt"]), "2 elementos movidos a la papelera");
}

#[test]
fn f3_divide_la_vista() {
    let mut w = Win::new(&["informe.txt"]);
    w.press(Key::F3, Modifiers::NONE);
    assert_eq!((w.app.tab().panes.len(), w.app.side_tab), (2, 0));
    w.press(Key::F3, Modifiers::NONE);
    assert_eq!((w.app.tab().panes.len(), w.app.side_tab), (1, 0));
}

#[test]
fn esc_cierra_los_menus() {
    let mut w = Win::new(&["informe.txt"]);
    let seen = w.send(vec![]);
    let logo = seen.iter().find(|(s, _)| s == "Luna").expect("el botón del menú").1;
    let open = w.click(logo.center());
    assert!(open.iter().any(|(s, _)| s == "Acerca de Luna"), "el menú no se abre: {open:?}");
    let after = w.press(Key::Escape, Modifiers::NONE);
    assert!(!after.iter().any(|(s, _)| s == "Acerca de Luna"), "el menú sigue abierto");
}

/// Ninguna tecla la pide antes otra acción: los atajos se miran en orden y el primero que
/// casa se la queda.
#[test]
fn ningun_atajo_tapa_a_otro() {
    let src = include_str!("frame.rs");
    let re = regex::Regex::new(r"\bsc\((\w+(?:::\w+)?), Key::(\w+)\)").unwrap();
    let mods = |m: &str| match m {
        "M::NONE" => Modifiers::NONE,
        "M::ALT" | "alt" => Modifiers::ALT,
        "M::SHIFT" => Modifiers::SHIFT,
        "ctrl" => CTRL,
        "cs" => CTRL | Modifiers::SHIFT,
        m => panic!("modificador sin apuntar aquí: {m}"),
    };
    let all: Vec<(Modifiers, &str, &str)> = re.captures_iter(src).map(|c| (mods(&c[1]), c.get(2).unwrap().as_str(), c.get(0).unwrap().as_str())).collect();
    assert!(all.len() >= 40, "solo {} atajos", all.len());
    for (i, (first, key, what)) in all.iter().enumerate() {
        for (later, other, hidden) in &all[i + 1..] {
            assert!(key != other || !later.matches_logically(*first), "{what} tapa a {hidden}, que va después");
        }
    }
}

/// La tabla de atajos no da dos acciones a la misma tecla.
#[test]
fn la_tabla_no_repite_teclas() {
    let mut seen = std::collections::HashMap::new();
    for (keys, what) in crate::dialogs::SHORTCUTS {
        for k in keys.split(" / ").flat_map(|k| k.split(", ")) {
            if let Some(old) = seen.insert(k, what) {
                panic!("{k}: «{old}» y «{what}»");
            }
        }
    }
}
