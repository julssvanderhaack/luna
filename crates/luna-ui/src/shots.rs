//! Luna dibujada en archivos PNG, sin abrir ninguna ventana, para ver cómo queda con otros
//! temas, letras y tamaños:
//!
//! `LUNA_SHOTS=<carpeta> cargo test -p luna-ui capturas -- --ignored`

use crate::app::{Action, Dialog};
use crate::keys_tests::Win;
use egui::epaint::{ClippedShape, ImageData, Primitive, Vertex};
use egui::{pos2, vec2, Color32, ColorImage, Event, Key, Modifiers, PointerButton, Pos2, Rect, TextureId, TexturesDelta};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Los píxeles por punto de las capturas (una pantalla al 125 %).
const SCALE: f32 = 1.25;

/// Lo último pintado, con sus texturas.
#[derive(Default)]
pub struct Canvas {
    textures: HashMap<TextureId, ColorImage>,
    shapes: Vec<ClippedShape>,
}

impl Canvas {
    pub fn take(&mut self, shapes: Vec<ClippedShape>, mut delta: TexturesDelta) {
        for (id, changes) in std::mem::take(&mut delta.set) {
            for d in changes {
                let ImageData::Color(img) = d.image;
                let Some([x, y]) = d.pos else {
                    self.textures.insert(id, (*img).clone());
                    continue;
                };
                let tex = self.textures.get_mut(&id).expect("la textura que se cambia");
                let (w, tw) = (img.width(), tex.width());
                for (row, line) in img.pixels().chunks_exact(w).enumerate() {
                    let at = (y + row) * tw + x;
                    tex.pixels_mut()[at..at + w].copy_from_slice(line);
                }
            }
        }
        for id in std::mem::take(&mut delta.free) {
            self.textures.remove(&id);
        }
        self.shapes = shapes;
    }

    fn save(&self, ctx: &egui::Context, size: egui::Vec2, path: &Path) {
        let ppp = ctx.pixels_per_point();
        let (w, h) = ((size.x * ppp).round() as usize, (size.y * ppp).round() as usize);
        let mut px = vec![Color32::BLACK; w * h];
        for part in ctx.tessellate(self.shapes.clone(), ppp) {
            let Primitive::Mesh(mesh) = part.primitive else { continue };
            let Some(tex) = self.textures.get(&mesh.texture_id) else { continue };
            let at = |v: f32, max: usize| (v * ppp).round().clamp(0.0, max as f32) as usize;
            let (c, v) = (part.clip_rect, &mesh.vertices);
            let clip = [at(c.min.x, w), at(c.min.y, h), at(c.max.x, w), at(c.max.y, h)];
            for t in mesh.indices.chunks_exact(3) {
                triangle(&mut px, w, clip, tex, [0, 1, 2].map(|k| &v[t[k] as usize]), ppp);
            }
        }
        let bytes: Vec<u8> = px.iter().flat_map(|c| [c.r(), c.g(), c.b(), 255]).collect();
        image::save_buffer(path, &bytes, w as u32, h as u32, image::ExtendedColorType::Rgba8).expect("guardar la captura");
    }
}

/// Un triángulo, mezclado como lo hace egui: en el espacio de los bytes y con el alfa ya
/// multiplicado.
fn triangle(px: &mut [Color32], w: usize, clip: [usize; 4], tex: &ColorImage, mut v: [&Vertex; 3], ppp: f32) {
    let cross = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let at = |v: &Vertex| pos2(v.pos.x * ppp, v.pos.y * ppp);
    if cross(at(v[0]), at(v[1]), at(v[2])) < 0.0 {
        v.swap(1, 2);
    }
    let p = v.map(at);
    let area = cross(p[0], p[1], p[2]);
    if area <= 0.0 {
        return;
    }
    // Un lado compartido por dos triángulos se pinta una sola vez.
    let owns = |a: Pos2, b: Pos2| (a.y == b.y && b.x > a.x) || b.y < a.y;
    let edges = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])];
    let low = |f: fn(Pos2) -> f32| p.iter().copied().map(f).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
    let high = |f: fn(Pos2) -> f32| p.iter().copied().map(f).fold(f32::MIN, f32::max).ceil().max(0.0) as usize;
    let flat = (v[0].uv == v[1].uv && v[1].uv == v[2].uv).then(|| sample(tex, v[0].uv));
    for y in low(|p| p.y).max(clip[1])..high(|p| p.y).min(clip[3]) {
        for x in low(|p| p.x).max(clip[0])..high(|p| p.x).min(clip[2]) {
            let c = pos2(x as f32 + 0.5, y as f32 + 0.5);
            let k = edges.map(|(a, b)| cross(a, b, c));
            if (0..3).any(|i| k[i] < 0.0 || (k[i] == 0.0 && !owns(edges[i].0, edges[i].1))) {
                continue;
            }
            let k = k.map(|x| x / area);
            let t = flat.unwrap_or_else(|| {
                let uv = (0..3).fold(vec2(0.0, 0.0), |s, i| s + v[i].uv.to_vec2() * k[i]);
                sample(tex, uv.to_pos2())
            });
            let col: [f32; 4] = std::array::from_fn(|ch| (0..3).map(|i| v[i].color.to_array()[ch] as f32 * k[i]).sum::<f32>() * t[ch] / 255.0);
            let old = px[y * w + x].to_array();
            let new: [u8; 4] = std::array::from_fn(|ch| (col[ch] + old[ch] as f32 * (1.0 - col[3] / 255.0)).round().clamp(0.0, 255.0) as u8);
            px[y * w + x] = Color32::from_rgba_premultiplied(new[0], new[1], new[2], 255);
        }
    }
}

fn sample(tex: &ColorImage, uv: Pos2) -> [f32; 4] {
    let [w, h] = tex.resolution();
    let (x, y) = ((uv.x * w as f32 - 0.5).clamp(0.0, w as f32 - 1.0), (uv.y * h as f32 - 0.5).clamp(0.0, h as f32 - 1.0));
    let (x0, y0) = (x as usize, y as usize);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let get = |x: usize, y: usize| tex.pixels()[y.min(h - 1) * w + x.min(w - 1)].to_array();
    let (a, b, c, d) = (get(x0, y0), get(x0 + 1, y0), get(x0, y0 + 1), get(x0 + 1, y0 + 1));
    std::array::from_fn(|i| (a[i] as f32 * (1.0 - fx) + b[i] as f32 * fx) * (1.0 - fy) + (c[i] as f32 * (1.0 - fx) + d[i] as f32 * fx) * fy)
}

/// Una ventana que se puede guardar.
struct Shot {
    w: Win,
    dir: PathBuf,
}

impl Shot {
    fn new(dir: &Path, theme: &str, size: (f32, f32)) -> Shot {
        let files = [
            "fotos/", "fotos/playa.jpg", "proyecto/", "proyecto/src/", "proyecto/src/main.rs", "proyecto/Cargo.toml", ".oculta/", "informe.pdf", "notas.md", "main.rs", "app.py", "índice.html",
            "datos.json", "copia.zip", "canción.mp3", "foto.png", "hoja.xlsx", "carta.docx", "instalar.ps1", "Makefile", ".gitignore", "lista de la compra de la semana que viene.txt",
        ];
        let w = Win::new(&files);
        for (name, text) in [("notas.md", "# Notas\n\nEl puerto es el 8080\nCambiar el puerto mañana\n"), ("main.rs", "fn main() {\n    let puerto = 8080;\n}\n"), ("app.py", "puerto = 8080\nprint(puerto)\n")] {
            std::fs::write(w.tmp.path().join("carpeta").join(name), text).unwrap();
        }
        Shot::of(dir, w, theme, size)
    }

    fn of(dir: &Path, mut w: Win, theme: &str, size: (f32, f32)) -> Shot {
        w.ctx.set_pixels_per_point(SCALE);
        w.canvas = Some(Canvas::default());
        w.size = vec2(size.0, size.1);
        w.app.s.theme = theme.to_string();
        w.app.restyle(&w.ctx.clone());
        w.app.apply(&w.ctx.clone(), Action::Refresh);
        w.until("el listado", |a| !a.pane().loading && !a.pane().dirty);
        Shot { w, dir: dir.to_path_buf() }
    }

    /// Deja pasar unos fotogramas (los iconos de Windows llegan en segundo plano).
    fn rest(&mut self) -> Vec<(String, Rect)> {
        for _ in 0..12 {
            self.w.send(vec![]);
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        self.w.send(vec![])
    }

    fn save(&mut self, name: &str) {
        self.rest();
        self.w.canvas.as_ref().unwrap().save(&self.w.ctx, self.w.size, &self.dir.join(format!("{name}.png")));
    }

    fn find(&mut self, text: &str) -> Pos2 {
        let seen = self.rest();
        seen.iter().find(|(s, _)| s == text).unwrap_or_else(|| panic!("no está «{text}»: {seen:?}")).1.center()
    }

    fn click(&mut self, text: &str) {
        let at = self.find(text);
        self.w.click(at);
    }

    fn hover(&mut self, at: Pos2) {
        self.w.send(vec![Event::PointerMoved(at)]);
    }
}

/// Un paisaje sencillo, para que se vea una foto.
fn photo(w: u32, h: u32, warm: bool) -> image::RgbImage {
    image::RgbImage::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        let hill = v > 0.62 + 0.12 * (u * 7.0).sin();
        let sun = ((u - 0.7) * w as f32 / h as f32).hypot(v - 0.3) < 0.09;
        match (hill, sun) {
            (_, true) => image::Rgb([255, 244, 200]),
            (true, _) => image::Rgb([(40.0 + 60.0 * v) as u8, (70.0 + 50.0 * u) as u8, 60]),
            _ if warm => image::Rgb([(250.0 - 60.0 * v) as u8, (120.0 + 90.0 * v) as u8, 90]),
            _ => image::Rgb([(90.0 + 90.0 * v) as u8, (150.0 + 60.0 * v) as u8, 230]),
        }
    })
}

#[test]
#[ignore = "dibuja capturas en la carpeta LUNA_SHOTS"]
fn capturas() {
    let Some(dir) = std::env::var_os("LUNA_SHOTS").map(PathBuf::from) else { panic!("falta LUNA_SHOTS") };
    std::fs::create_dir_all(&dir).unwrap();
    let only = std::env::var("LUNA_SHOT").unwrap_or_default();
    let want = |name: &str| only.is_empty() || name.contains(&only);
    let wide = (1100.0, 700.0);

    if want("transferencias") {
        let mut s = Shot::new(&dir, "Retro 82", wide);
        s.w.app.s.sidebar_visible = true;
        s.w.app.s.transfer_indicator = luna_core::settings::TransferIndicator::Both;
        // Esperar las miniaturas antes de iniciar la muestra de velocidad.
        s.rest();
        s.w.ctx.global_style_mut(|style| style.animation_time = 0.001);
        crate::transfers::example(&mut s.w.app);
        s.w.app.transfers.open = true;
        for _ in 0..3 {
            s.w.send(vec![]);
        }
        s.w.canvas.as_ref().unwrap().save(&s.w.ctx, s.w.size, &dir.join("transferencias.png"));
        s.w.app.jobs.clear();
    }

    for (name, theme) in [("windows", ""), ("retro", "Retro 82"), ("claro", "Catppuccin Latte")] {
        if want(&format!("lista-{name}")) {
            let mut s = Shot::new(&dir, theme, wide);
            s.w.app.pane_mut().mode = 3;
            let at = s.find("notas.md");
            s.w.click(at);
            let at = s.find("app.py");
            s.hover(at);
            s.save(&format!("lista-{name}"));
        }
        if want(&format!("menu-{name}")) {
            let mut s = Shot::new(&dir, theme, wide);
            let logo = crate::spots::one("logo");
            s.w.click(logo.center());
            let at = s.find("Vista");
            s.hover(at);
            s.save(&format!("menu-{name}"));
        }
        if want(&format!("iconos-{name}")) {
            let mut s = Shot::new(&dir, theme, wide);
            s.w.app.pane_mut().mode = 0;
            let at = s.find("fotos");
            s.w.click(at);
            s.save(&format!("iconos-{name}"));
        }
    }
    if want("contextual") {
        let mut s = Shot::new(&dir, "Retro 82", wide);
        let at = s.find("foto.png");
        s.w.click_with(at, PointerButton::Secondary);
        let at = s.find("Etiqueta");
        s.hover(at);
        s.save("contextual");
    }
    for (name, theme) in [("windows", ""), ("retro", "Retro 82")] {
        if want(&format!("ir-a-{name}")) {
            let mut s = Shot::new(&dir, theme, wide);
            s.w.app.kf.home = s.w.tmp.path().join("carpeta");
            let inside = s.w.app.kf.home.join("proyecto");
            s.w.app.change_bookmarks(|b| b.add(&inside));
            s.w.app.apply(&s.w.ctx.clone(), Action::Jump);
            s.rest();
            s.w.write("r");
            s.save(&format!("ir-a-{name}"));
        }
        if want(&format!("elegir-{name}")) {
            let mut s = Shot::new(&dir, theme, wide);
            s.click("notas.md");
            s.w.app.apply(&s.w.ctx.clone(), Action::PickDest(true));
            s.rest();
            s.w.press(Key::ArrowDown, Modifiers::NONE);
            s.save(&format!("elegir-{name}"));
        }
    }
    if want("lote") {
        for (name, theme, size, font) in [("lote-retro", "Retro 82", (1100.0, 760.0), 14.0), ("lote-windows", "", (1100.0, 760.0), 14.0), ("lote-estrecha", "Retro 82", (480.0, 420.0), 14.0)] {
            let mut s = Shot::new(&dir, theme, size);
            s.w.app.s.ui_font_size = font;
            s.w.app.restyle(&s.w.ctx.clone());
            s.w.press(Key::A, Modifiers { ctrl: true, command: true, ..Modifiers::NONE });
            s.w.press(Key::F2, Modifiers::NONE);
            s.w.until("los nombres", |a| matches!(&a.dialog, Some(Dialog::Batch(w)) if w.batch.ready()));
            if let Some(Dialog::Batch(w)) = &mut s.w.app.dialog {
                w.batch.rule.find = "a".into();
                w.batch.rule.replace = if name == "lote-windows" { "a/".into() } else { "4".into() };
            }
            s.save(name);
            if name == "lote-retro" {
                s.click("Buscar y reemplazar");
                s.save("lote-modos");
                s.click("Plantilla y numeración");
                s.save("lote-plantilla");
            }
        }
    }
    for (name, theme, size, font) in [("retro", "Retro 82", wide, 14.0), ("windows", "", wide, 14.0), ("claro", "Catppuccin Latte", wide, 20.0), ("estrecha", "Retro 82", (480.0, 420.0), 14.0), ("mínima", "Retro 82", (480.0, 320.0), 18.0)] {
        if want(&format!("previa-{name}")) {
            let mut s = Shot::new(&dir, theme, size);
            s.w.app.s.ui_font_size = font;
            s.w.app.restyle(&s.w.ctx.clone());
            let root = s.w.tmp.path().join("carpeta");
            image::RgbImage::from_fn(1800, 1100, |x, y| {
                let sky = y < 700 + ((x as f32 / 140.0).sin() * 90.0) as u32;
                image::Rgb(if sky { [(y / 4) as u8, 90 + (y / 9) as u8, 200] } else { [40, (60 + y / 12) as u8, 70] })
            })
            .save(root.join("paisaje.png"))
            .unwrap();
            crate::preview_tests::pdf(&root.join("libro.pdf"), 12);
            crate::preview_tests::wav(&root.join("tema.wav"), 214);
            std::fs::write(root.join("guía.md"), include_str!("../tests/guia.md")).unwrap();
            let long: String = (1..200).map(|i| format!("    let paso_{i} = calcular({i}, \"una línea del programa\"); // {}\n", "comentario ".repeat(i % 14))).collect();
            std::fs::write(root.join("main.rs"), format!("fn main() {{\n{long}}}\n")).unwrap();
            let inside = [root.join("proyecto"), root.join("notas.md"), root.join("main.rs"), root.join("índice.html")];
            luna_integrations::archive::compress(&inside, &root.join("todo.zip"), luna_integrations::archive::Format::Zip, &Default::default()).unwrap();
            s.w.app.s.preview_audio = true;
            s.w.app.apply(&s.w.ctx.clone(), Action::Refresh);
            s.w.finish();
            for (what, file) in [("imagen", "paisaje.png"), ("texto", "main.rs"), ("markdown", "guía.md"), ("comprimido", "todo.zip"), ("pdf", "libro.pdf"), ("cancion", "tema.wav"), ("carpeta", "fotos"), ("office", "carta.docx")] {
                s.w.app.pane_mut().select_only(luna_core::places::path_key(&root.join(file)));
                s.w.press(Key::Space, Modifiers::NONE);
                crate::preview_tests::shows(&mut s.w);
                if what == "cancion" {
                    s.w.until("el sonido", |a| matches!(&a.dialog, Some(Dialog::Preview(p)) if p.sound().is_some_and(|n| n.at > 1.0 || n.state == luna_platform::ClipState::Failed)));
                }
                if what == "comprimido" {
                    let at = s.w.at("proyecto");
                    s.w.click(at);
                    s.w.click(at);
                }
                s.save(&format!("previa-{name}-{what}"));
                s.w.press(Key::Escape, Modifiers::NONE);
            }
        }
    }
    if want("duplicados") {
        for (name, theme, size) in [("duplicados-retro", "Retro 82", (1100.0, 760.0)), ("duplicados-windows", "", (1100.0, 760.0)), ("duplicados-estrecha", "Retro 82", (480.0, 420.0))] {
            let mut s = Shot::new(&dir, theme, size);
            let root = s.w.tmp.path().join("carpeta");
            for (i, names) in [["fotos/playa (1).jpg", "fotos/playa (2).jpg", "playa.jpg"], ["copia de informe.pdf", "proyecto/informe.pdf", "informe.pdf"]].iter().enumerate() {
                for (k, n) in names.iter().enumerate() {
                    let p = root.join(n);
                    std::fs::write(&p, vec![i as u8; 2_400_000 - 900_000 * i]).unwrap();
                    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000 - 86_400 * k as u64);
                    std::fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
                }
            }
            s.w.app.apply(&s.w.ctx.clone(), Action::Dupes(vec![root]));
            s.w.until("los repetidos", |a| matches!(&a.dialog, Some(Dialog::Dupes(w)) if !w.search.searching()));
            s.save(name);
            if name == "duplicados-retro" {
                let at = crate::spots::one("guardar").center();
                s.w.click(at);
                s.save("duplicados-guardada");
            }
        }
    }
    if want("comparar") {
        for (name, theme, size) in [("comparar-retro", "Retro 82", (1100.0, 760.0)), ("comparar-windows", "", (1100.0, 760.0)), ("comparar-estrecha", "Retro 82", (480.0, 420.0))] {
            let mut s = Shot::new(&dir, theme, size);
            let root = s.w.tmp.path().join("carpeta");
            let (a, b) = (root.join("Documentos"), root.join("Copia de seguridad"));
            for (p, text, age) in [
                (a.join("informe.docx"), "una versión nueva", 1), (b.join("informe.docx"), "la de antes", 9), (a.join("notas.txt"), "igual", 5), (b.join("notas.txt"), "igual", 5), (a.join("fotos/playa.jpg"), "x", 4),
                (b.join("facturas/enero.pdf"), "y", 4), (a.join("cuentas.xlsx"), "12345", 7), (b.join("cuentas.xlsx"), "123", 7), (b.join("presupuesto.ods"), "z", 2), (a.join("presupuesto.ods"), "z1", 3),
            ] {
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(&p, text).unwrap();
                let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000 - 86_400 * age);
                std::fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
            }
            s.w.app.apply(&s.w.ctx.clone(), Action::Compare(a, b));
            s.w.until("la comparación", |a| matches!(&a.dialog, Some(Dialog::Compare(w)) if !w.cmp.busy()));
            s.click("Mostrar también los iguales");
            s.save(name);
        }
    }
    if want("git") {
        use crate::git_dlg::GitWindow;
        use crate::git_ui::tests as repo;
        repo::isolate();
        let some = |theme: &str, size: (f32, f32)| {
            let mut s = Shot::new(&dir, theme, size);
            let root = s.w.tmp.path().join("carpeta");
            repo::git(&root, &["init", "-b", "main"]);
            repo::git(&root, &["add", "-A", "."]);
            repo::git(&root, &["commit", "-m", "La primera versión"]);
            let steps = [("app.py", "import sys\n\npuerto = 8080\nprint(puerto)\n", "Importar lo que hace falta"), ("app.py", "import sys\n\npuerto = int(sys.argv[1]) if len(sys.argv) > 1 else 8080\nprint(puerto)\n", "El puerto se puede elegir al arrancar"), ("notas.md", "# Notas\n\nEl puerto se elige al arrancar\n", "Poner al día las notas")];
            for (file, text, why) in steps {
                std::fs::write(root.join(file), text).unwrap();
                repo::git(&root, &["commit", "-a", "-m", why]);
            }
            repo::git(&root, &["branch", "otra-cosa"]);
            std::fs::write(root.join("app.py"), "import sys\n\npuerto = int(sys.argv[1]) if len(sys.argv) > 1 else 9090\nprint('puerto', puerto)\n").unwrap();
            std::fs::write(root.join("notas.md"), "# Notas\n\nEl puerto se elige al arrancar\nFalta probarlo\n").unwrap();
            std::fs::write(root.join("pendiente.txt"), "x").unwrap();
            repo::git(&root, &["add", "notas.md"]);
            s.w.app.apply(&s.w.ctx.clone(), Action::Refresh);
            s.w.until("las marcas", |a| !a.pane().loading && a.pane().git.as_ref().is_some_and(|g| g.summary == "main  ·  3 cambios"));
            (s, root)
        };
        let (mut s, _) = some("Retro 82", (1100.0, 860.0));
        let at = s.find("app.py");
        s.w.click_with(at, PointerButton::Secondary);
        let at = s.find("Git");
        s.hover(at);
        s.w.wait_for("Ver cambios");
        let at = s.find("Rama: main");
        s.hover(at);
        s.save("git-menu");
        s.w.press(Key::Escape, Modifiers::NONE);
        s.rest();
        let at = crate::spots::one("rama").center();
        s.w.click(at);
        s.w.wait_for("Confirmar cambios (commit)…");
        s.save("git-ficha");
        for (name, theme, size) in [("retro", "Retro 82", (1100.0, 760.0)), ("windows", "", (1100.0, 760.0)), ("estrecha", "Retro 82", (480.0, 420.0))] {
            let (mut s, root) = some(theme, size);
            let windows = [
                ("cambios", GitWindow::Changes { root: root.clone(), rels: vec!["app.py".into()] }, "+print('puerto', puerto)"),
                ("autoria", GitWindow::Blame { root: root.clone(), rel: "app.py".into() }, ""),
                ("historial", GitWindow::History { root: root.clone(), rels: vec!["app.py".into()], file: true }, "El puerto se puede elegir al arrancar"),
                ("confirmar", GitWindow::commit(&root), "Archivos que entran en la confirmación:  1/3"),
            ];
            for (what, win, sign) in windows {
                s.w.app.apply(&s.w.ctx.clone(), Action::GitWindow(win));
                if !sign.is_empty() {
                    s.w.wait_for(sign);
                }
                s.rest();
                s.save(&format!("git-{what}-{name}"));
                s.w.app.dialog = None;
                s.w.send(vec![]);
            }
        }
    }
    if want("comprimir") {
        for (name, theme, size) in [("retro", "Retro 82", (1100.0, 700.0)), ("windows", "", (1100.0, 700.0)), ("estrecha", "Retro 82", (480.0, 320.0))] {
            let mut s = Shot::new(&dir, theme, size);
            s.click("fotos");
            s.w.app.apply(&s.w.ctx.clone(), Action::Pack);
            s.save(&format!("comprimir-{name}"));
        }
    }
    if want("cifrar") {
        for (name, theme, size) in [("retro", "Retro 82", (1100.0, 760.0)), ("windows", "", (1100.0, 760.0)), ("estrecha", "Retro 82", (480.0, 420.0))] {
            let mut s = Shot::new(&dir, theme, size);
            s.click("fotos");
            s.w.app.apply(&s.w.ctx.clone(), Action::Encrypt);
            s.save(&format!("cifrar-{name}"));
            crate::crypt_dlg::tests::people(&mut s.w.app);
            s.save(&format!("cifrar-personas-{name}"));
            s.w.app.dialog = None;
            s.w.app.apply(&s.w.ctx.clone(), Action::NewKey);
            s.save(&format!("cifrar-claves-{name}"));
        }
    }
    if want("acciones") {
        let mut s = Shot::new(&dir, "Retro 82", (1100.0, 860.0));
        let own = s.w.app.cfg_dir.join("acciones");
        std::fs::create_dir_all(&own).unwrap();
        for (file, name) in [("fecha.cmd", "Poner la fecha delante"), ("enviar.cmd", "Enviar al servidor de casa"), ("pdf.ps1", "Pasar a PDF")] {
            let mark = if file.ends_with("cmd") { "::" } else { "#" };
            std::fs::write(own.join(file), format!("{mark} Nombre: {name}\r\n")).unwrap();
        }
        let at = s.find("hoja.xlsx");
        s.w.click_with(at, PointerButton::Secondary);
        let at = s.find("Acciones");
        s.hover(at);
        s.save("acciones");
    }
    if want("carpeta-menu") {
        let mut s = Shot::new(&dir, "Retro 82", (1100.0, 860.0));
        s.w.click_with(pos2(1050.0, 800.0), PointerButton::Secondary);
        let at = s.find("Ordenar por");
        s.hover(at);
        s.save("carpeta-menu");
    }
    if want("mover-a") {
        let mut s = Shot::new(&dir, "Retro 82", (1100.0, 860.0));
        let at = s.find("proyecto");
        s.w.click_with(at, PointerButton::Secondary);
        let at = s.find("Mover a");
        s.hover(at);
        s.save("mover-a");
    }
    if want("buscar") {
        let mut s = Shot::new(&dir, "Retro 82", wide);
        s.w.press(Key::F, Modifiers { ctrl: true, command: true, ..Modifiers::NONE });
        s.click("Contenido");
        let at = s.find("Texto dentro de los archivos");
        s.w.click(at);
        s.w.send(vec![Event::Text("puerto".into())]);
        s.w.until("lo encontrado", |a| !a.search.running && a.search.results.len() == 3);
        s.save("buscar-contenido");
        s.click("Archivos");
        s.w.until("los nombres", |a| !a.search.running);
        s.w.app.search.query = "a".into();
        s.click("Expresión regular");
        s.w.until("los nombres", |a| !a.search.running && !a.search.results.is_empty());
        s.save("buscar-nombres");
    }
    if want("pestañas") {
        let mut s = Shot::new(&dir, "Retro 82", wide);
        for loc in [luna_core::Location::Computer, luna_core::Location::Starred] {
            s.w.app.apply(&s.w.ctx.clone(), Action::GoNewTab(loc));
        }
        s.w.app.apply(&s.w.ctx.clone(), Action::SelectTab(0));
        s.w.app.apply(&s.w.ctx.clone(), Action::ToggleSplit);
        s.rest();
        s.save("pestañas-dividida");
        s.w.app.apply(&s.w.ctx.clone(), Action::SelectTab(1));
        s.save("pestañas-equipo");
    }
    if want("ruta") {
        let mut s = Shot::new(&dir, "Retro 82", wide);
        s.rest();
        let arrows = crate::spots::all("flecha");
        let at = arrows[arrows.len() - 1].center();
        s.w.click(at);
        s.w.until("las carpetas", |a| a.below.as_ref().is_some_and(|b| b.dirs.is_some()));
        s.save("ruta-lista");
    }
    for (name, font, size) in [("estrecha", 14.0, (480.0, 320.0)), ("grande", 20.0, (1100.0, 700.0)), ("grande-estrecha", 20.0, (640.0, 480.0))] {
        if want(&format!("ventana-{name}")) {
            let mut s = Shot::new(&dir, "Retro 82", size);
            s.w.app.s.ui_font_size = font;
            s.w.app.restyle(&s.w.ctx.clone());
            s.save(&format!("ventana-{name}"));
        }
    }
    for (name, mode) in [("compacta", 1), ("árbol", 4), ("columnas", 5)] {
        if want(&format!("vista-{name}")) {
            let mut s = Shot::new(&dir, "Retro 82", wide);
            s.w.app.apply(&s.w.ctx.clone(), Action::SetView(mode));
            s.click("proyecto");
            if mode == 4 {
                s.w.press(Key::ArrowRight, Modifiers::NONE);
            }
            s.rest();
            s.save(&format!("vista-{name}"));
        }
    }
    if want("confianza") {
        for (name, theme, size) in [("retro", "Retro 82", (1100.0, 800.0)), ("windows", "", (1100.0, 800.0)), ("estrecha", "Retro 82", (480.0, 420.0))] {
            let mut s = Shot::new(&dir, theme, size);
            let root = s.w.tmp.path().join("carpeta");
            s.w.app.ask_trust(&root, Action::Refresh);
            s.save(&format!("confianza-{name}"));
            s.w.app.dialog = Some(Dialog::Settings);
            s.w.app.settings_tab = 3;
            s.w.app.trust.add(&root).unwrap();
            s.save(&format!("confianza-ajustes-{name}"));
        }
    }
    if want("gestos") {
        use egui::{Event, Key, Modifiers, PointerButton};
        for (name, theme, mode) in [("retro", "Retro 82", 0), ("windows", "", 3), ("compacta", "Retro 82", 1)] {
            let mut s = Shot::new(&dir, theme, (1100.0, 800.0));
            s.w.app.apply(&s.w.ctx.clone(), Action::SetView(mode));
            s.w.send(vec![]);
            s.w.send(vec![]);
            // El recuadro, a medio estirar.
            let drawn: Vec<Rect> = s.w.app.pane().drawn.iter().map(|x| x.1).collect();
            let (from, to) = match mode {
                0 => (drawn[1].right_top() + vec2(-2.0, 30.0), drawn[8].center() + vec2(10.0, 0.0)),
                _ => (drawn[2].center() + vec2(60.0, 0.0), drawn[6].center() + vec2(-60.0, 6.0)),
            };
            let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            s.w.send(vec![Event::PointerMoved(from)]);
            s.w.send(vec![press(from, true)]);
            s.w.send(vec![Event::PointerMoved(from + (to - from) * 0.5)]);
            s.w.send(vec![Event::PointerMoved(to)]);
            s.save(&format!("gestos-recuadro-{name}"));
            s.w.send(vec![press(to, false)]);
            // El menú pedido con el teclado, con la primera fila señalada.
            s.w.press(Key::F10, Modifiers::SHIFT);
            s.save(&format!("gestos-menu-{name}"));
        }
    }
    if want("tarjetas") {
        for (name, theme, zoom, letter) in [("retro", "Retro 82", 3, 14.0), ("windows", "", 4, 14.0), ("claro", "Catppuccin Latte", 2, 18.0)] {
            let mut s = Shot::new(&dir, theme, (1200.0, 900.0));
            let root = s.w.tmp.path().join("carpeta");
            photo(800, 600, true).save(root.join("foto.png")).unwrap();
            photo(500, 900, false).save(root.join("retrato.png")).unwrap();
            photo(40, 30, true).save(root.join("pequeña.png")).unwrap();
            let page = s.w.tmp.path().join("1.png");
            photo(600, 900, true).save(&page).unwrap();
            luna_integrations::archive::compress(&[page], &root.join("aventuras.cbz"), luna_integrations::archive::Format::Zip, &Default::default()).unwrap();
            let fonts = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("Fonts");
            std::fs::copy(fonts.join("georgia.ttf"), root.join("georgia.ttf")).unwrap();
            std::fs::write(root.join("datos.json"), "{\n\t\"puerto\": 8080,\n\t\"nombre\": \"luna\",\n\t\"colores\": [\n\t\t\"rojo\",\n\t\t\"verde\"\n\t]\n}\n").unwrap();
            s.w.app.s.set_icons(luna_core::settings::FileIcons::Lines);
            s.w.app.s.icon_zoom = zoom;
            s.w.app.s.ui_font_size = letter;
            s.w.app.s.show_hidden = true;
            s.w.app.restyle(&s.w.ctx.clone());
            let key = luna_core::places::path_key(&root.join("fotos"));
            s.w.app.known.insert(key, crate::lineicons::Icon::Pictures);
            s.w.app.pane_mut().mode = 0;
            s.w.app.apply(&s.w.ctx.clone(), Action::Refresh);
            s.w.until("el listado", |a| !a.pane().loading && !a.pane().dirty);
            // Una carpeta que no se deja ver, de verdad; al acabar, se deja como estaba.
            let rights = |args: &[&str]| assert!(luna_platform::hidden_command("icacls").arg(root.join("proyecto")).args(args).output().unwrap().status.success());
            rights(&["/deny", "*S-1-1-0:(RD)"]);
            s.w.app.apply(&s.w.ctx.clone(), Action::Refresh);
            s.w.app.change_shared_lists(|st| luna_core::places::set_tag(st, &[root.join("app.py")], Some(3)));
            s.w.pick("aventuras.cbz");
            let at = s.find("app.py");
            s.hover(at);
            s.save(&format!("tarjetas-{name}"));
            rights(&["/remove:d", "*S-1-1-0"]);
        }
        // Los iconos de siempre, con las carpetas que llevan el suyo; y las listas, con líneas.
        for (name, icons, mode) in [("cid", luna_core::settings::FileIcons::Cid, 0), ("lista", luna_core::settings::FileIcons::Lines, 2)] {
            let mut s = Shot::new(&dir, "Retro 82", (1100.0, 700.0));
            s.w.app.s.set_icons(icons);
            let key = |n: &str| luna_core::places::path_key(&s.w.tmp.path().join("carpeta").join(n));
            let (a, b) = (key("fotos"), key("proyecto"));
            s.w.app.known.insert(a, crate::lineicons::Icon::Pictures);
            s.w.app.known.insert(b, crate::lineicons::Icon::Downloads);
            s.w.app.pane_mut().mode = mode;
            s.save(&format!("tarjetas-{name}"));
        }
    }
    for (name, theme) in [("windows", ""), ("retro", "Retro 82"), ("claro", "Catppuccin Latte")] {
        if !want(&format!("propiedades-{name}")) {
            continue;
        }
        let mut s = Shot::new(&dir, theme, (1500.0, 900.0));
        let root = s.w.tmp.path().join("carpeta");
        photo(1600, 1200, true).save(root.join("foto.png")).unwrap();
        crate::preview_tests::wav(&root.join("canción.wav"), 187);
        std::fs::write(format!("{}:Zone.Identifier", root.join("instalar.ps1").display()), "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://ejemplo.org/descargas/instalar.ps1\r\n").unwrap();
        s.w.app.apply(&s.w.ctx.clone(), Action::Refresh);
        s.w.finish();
        let open = |s: &mut Shot, names: &[&str], page: &str| {
            s.w.app.props.clear();
            for n in names {
                s.w.app.apply(&s.w.ctx.clone(), Action::PropertiesOf(vec![root.join(n)]));
                s.rest();
            }
            s.w.until("las propiedades", |a| a.props.iter().all(|p| p.at_rest()));
            if !page.is_empty() {
                let at = s.w.at(page);
                s.w.click(at);
            }
            s.rest();
        };
        for (n, names, page) in [("general", &["proyecto", "foto.png"][..], ""), ("permisos", &["instalar.ps1"], "Permisos"), ("carpeta", &["proyecto"], "Permisos"), ("metadatos", &["canción.wav"], "Metadatos"), ("abrir", &["notas.md"], "Abrir con")] {
            open(&mut s, names, page);
            s.save(&format!("propiedades-{name}-{n}"));
        }
        let drive = s.w.app.drives[0].root.clone();
        s.w.app.props.clear();
        s.w.app.apply(&s.w.ctx.clone(), Action::PropertiesOf(vec![drive]));
        s.save(&format!("propiedades-{name}-disco"));
    }
    if want("columnas") {
        use egui::{Event, Modifiers, PointerButton};
        for (name, theme, mode) in [("retro", "Retro 82", 3), ("windows", "", 5)] {
            let mut s = Shot::new(&dir, theme, (1200.0, 700.0));
            s.w.app.apply(&s.w.ctx.clone(), Action::SetView(mode));
            s.w.send(vec![]);
            if mode == 5 {
                s.w.pick("proyecto");
                s.w.until("la carpeta", |a| a.pane().columns.first().is_some_and(|c| !c.loading));
            }
            s.w.send(vec![]);
            let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            // Una raya, a medio llevar.
            let from = crate::spots::all("raya")[if mode == 5 { 0 } else { 1 }].center();
            let to = from + vec2(if mode == 5 { -70.0 } else { -60.0 }, 2.0);
            s.w.send(vec![Event::PointerMoved(from)]);
            s.w.send(vec![press(from, true)]);
            s.w.send(vec![Event::PointerMoved(from + (to - from) * 0.5)]);
            s.w.send(vec![Event::PointerMoved(to)]);
            s.save(&format!("columnas-ancho-{name}"));
            s.w.send(vec![press(to, false)]);
            if mode == 5 {
                continue;
            }
            // Y un título.
            let heads = crate::spots::all("columna");
            let (from, to) = (heads[3].center(), heads[2].center() - vec2(30.0, 0.0));
            s.w.pause();
            s.w.send(vec![Event::PointerMoved(from)]);
            s.w.send(vec![press(from, true)]);
            s.w.send(vec![Event::PointerMoved(from + (to - from) * 0.5)]);
            s.w.send(vec![Event::PointerMoved(to)]);
            s.save(&format!("columnas-mover-{name}"));
            s.w.send(vec![press(to, false)]);
        }
    }
    if want("ajustes") {
        let mut s = Shot::new(&dir, "Retro 82", (1100.0, 800.0));
        s.w.app.dialog = Some(Dialog::Settings);
        s.w.app.settings_tab = 1;
        s.w.app.settings_sub = 2;
        s.save("ajustes-ventana");
        let at = crate::spots::one("botones-ventana").center();
        s.w.click(at);
        s.save("ajustes-botones");
    }
    if want("espacio") {
        let w = Win::new(&["Fotos/", "Música/", "Vídeos/", "Proyectos/", "Documentos/", "vacía/", "copia.zip", "notas.md"]);
        // Con agujeros: miden mucho y no ocupan disco.
        for (name, mb) in [("Vídeos/viaje.mkv", 8200), ("Fotos/verano.raw", 3900), ("Proyectos/datos.bin", 1450), ("Música/disco.flac", 620), ("Documentos/libro.pdf", 85), ("copia.zip", 2300)] {
            std::fs::File::create(w.path(name)).unwrap().set_len(mb * 1_000_000).unwrap();
        }
        let mut s = Shot::of(&dir, w, "Retro 82", wide);
        s.w.app.s.sort_column = luna_core::view::SortColumn::Size as i64;
        s.w.app.s.sort_descending = true;
        s.w.app.pane_mut().mode = 3;
        s.w.app.s.folder_space = true;
        s.w.until("lo que ocupan", |a| a.spaces.at_rest());
        let at = s.find("Fotos");
        s.w.click(at);
        s.save("espacio-carpetas");
    }
    if want("paleta") {
        let mut s = Shot::new(&dir, "Retro 82", wide);
        for i in 0..2 {
            let to = s.w.app.pane().loc.clone();
            s.w.app.apply(&s.w.ctx.clone(), Action::GoNewTab(to));
            s.w.app.apply(&s.w.ctx.clone(), Action::PinTab(i));
        }
        s.save("paleta-pestañas-fijas");
        s.w.app.apply(&s.w.ctx.clone(), Action::Palette);
        s.w.write("pes");
        s.save("paleta");
    }
    for name in ["acerca", "atajos", "confirmar", "errores", "conflicto"] {
        if !want(&format!("dialogo-{name}")) {
            continue;
        }
        let mut s = Shot::new(&dir, "Retro 82", wide);
        s.w.app.dialog = match name {
            "acerca" => Some(Dialog::About),
            "atajos" => Some(Dialog::Shortcuts),
            "confirmar" => Some(Dialog::Confirm { title: "¿Mover a la papelera?".into(), text: "¿Mover 3 elementos a la papelera?".into(), ok: "Mover a la papelera".into(), action: Action::Refresh }),
            "errores" => Some(Dialog::Errors { title: "No se pudo copiar".into(), items: vec!["carta.docx: está en uso por otro programa".into(), "hoja.xlsx: no tienes permiso".into()] }),
            _ => None,
        };
        if name == "conflicto" {
            let (reply, _answers) = crossbeam_channel::unbounded();
            let q = luna_core::ops::ConflictQuestion { job: 1, name: "notas.md".into(), new_size: 2048, new_mtime: 1_700_000_000, new_is_dir: false, old_size: 1024, old_mtime: 1_690_000_000, old_is_dir: false, reply };
            s.w.app.conflicts.push_back(q);
            s.save("dialogo-conflicto");
        } else {
            s.save(&format!("dialogo-{name}"));
        }
    }
    if want("renombrar") {
        let mut s = Shot::new(&dir, "Retro 82", wide);
        s.w.app.pane_mut().mode = 3;
        s.click("notas.md");
        s.w.press(Key::F2, Modifiers::NONE);
        s.save("renombrar-lista");
        let mut s = Shot::new(&dir, "Retro 82", wide);
        s.click("notas.md");
        s.w.press(Key::F2, Modifiers::NONE);
        s.save("renombrar-iconos");
    }
    if want("terminal") {
        let mut s = Shot::new(&dir, "Retro 82", wide);
        s.w.app.s.terminal_shell = "cmd.exe".into();
        // Dos sesiones: la de Windows y la de una distribución.
        s.w.app.send_terminal(Path::new(r"\\wsl.localhost\Ubuntu\home\ana"));
        s.w.app.apply(&s.w.ctx.clone(), Action::ToggleTerminal);
        for _ in 0..8 {
            s.rest();
        }
        s.save("terminal");
    }
    for (_, key, _) in crate::winbtn::STYLES {
        if want(&format!("botones-{key}")) {
            let mut s = Shot::new(&dir, "Retro 82", (700.0, 120.0));
            s.w.app.s.window_buttons = key.to_string();
            s.hover(pos2(680.0, 20.0));
            s.save(&format!("botones-{key}"));
        }
    }
    // Los servidores (L18 y L19), contra el `sftp-server` de Git.
    let files = ["copias/", "fotos/", "proyectos/", "apuntes.md", "backup.tar.gz", "informe.pdf", "lista.txt", ".bashrc"];
    if want("L18-servidor") {
        if let Some((w, _dir)) = crate::remote_tests::server(&files) {
            use luna_platform::discover::{Announce, Found};
            let mut s = Shot::of(&dir, w, "Retro 82", (1100.0, 900.0));
            let found = Found { name: "Luna en Pixel 8".into(), host: "pixel.local".into(), address: Some("192.168.1.20".into()), port: 2222, txt: vec![("user".into(), "ana".into())] };
            s.w.app.nearby.news(Announce::Up(found), "este");
            crate::remote_tests::connect(&mut s.w);
            s.click("apuntes.md");
            s.save("L18-servidor");
        }
    }
    if want("L18-conectar") {
        let mut s = Shot::new(&dir, "Retro 82", (1100.0, 760.0));
        s.w.app.network_command(crate::network::Command::Dialog);
        s.rest();
        s.click("SFTP (SSH)");
        s.rest();
        s.w.write("servidor.local");
        s.save("L18-conectar-sftp");
    }
    for (name, prompt) in [
        ("L18-confiar", "The authenticity of host 'equipo' can't be established.\nED25519 key fingerprint is SHA256:q1Yw0b3WQv8hXb4nJm2cT9sKfLr7dEaP5oUiZyVxNkM.\nAre you sure you want to continue connecting (yes/no/[fingerprint])?"),
        ("L18-contrasena", "prueba@equipo's password:"),
    ] {
        if want(name) {
            if let Some((w, _dir)) = crate::remote_tests::server(&files) {
                let mut s = Shot::of(&dir, w, "Retro 82", wide);
                let prompt = prompt.to_owned();
                s.w.app.servers.connector = std::sync::Arc::new(move |_, mut ask| {
                    ask(&prompt);
                    Err(luna_integrations::remote::ConnectError::Cancelled)
                });
                s.w.app.connect_server(crate::remote_tests::address(), false);
                s.w.until("que pregunte", |a| a.dialog.is_some());
                s.save(name);
                s.w.press(Key::Escape, Modifiers::NONE);
            }
        }
    }
}
