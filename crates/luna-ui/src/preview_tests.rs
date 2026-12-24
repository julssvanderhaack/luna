//! La vista previa con Espacio, con Luna entera y archivos hechos aquí, en carpetas temporales:
//! cómo se abre y se recorre, y qué enseña de cada cosa.

use crate::app::{Action, Dialog};
use crate::chores::Load;
use crate::keys_tests::{Win, CTRL};
use crate::layout_tests::{added, apart};
use egui::{Event, Key, Modifiers};
use luna_core::bg::Task;
use luna_integrations::{archive, office};
use std::path::Path;

const NONE: Modifiers = Modifiers::NONE;

/// Un PDF de `n` páginas de 300 × 400 puntos, con una raya de color en cada una.
pub fn pdf(path: &Path, n: usize) {
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 3 + i * 2)).collect();
    let mut objects = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_string(), format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" "))];
    for i in 0..n {
        let body = format!("{} 0.4 0.6 rg 40 {} 220 60 re f 0.8 g 40 60 220 8 re f 40 80 220 8 re f 40 100 160 8 re f", i as f32 / n as f32, 300 - i % 12 * 20);
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Resources << >> /Contents {} 0 R >>", 4 + i * 2));
        objects.push(format!("<< /Length {} >>\nstream\n{body}\nendstream", body.len()));
    }
    let (mut out, mut at) = ("%PDF-1.4\n".to_string(), Vec::new());
    for (i, o) in objects.iter().enumerate() {
        at.push(out.len());
        out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let xref = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    at.iter().for_each(|a| out += &format!("{a:010} 00000 n \n"));
    out += &format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
    std::fs::write(path, out).unwrap();
}

/// Un WAV de silencio de `seconds` segundos.
pub fn wav(path: &Path, seconds: u32) {
    let (rate, data) = (44_100u32, 44_100 * 4 * seconds);
    let mut b = Vec::new();
    b.extend(b"RIFF");
    b.extend((36 + data).to_le_bytes());
    b.extend(b"WAVEfmt ");
    for v in [16u32.to_le_bytes(), [1, 0, 2, 0], rate.to_le_bytes(), (rate * 4).to_le_bytes(), [4, 0, 16, 0]] {
        b.extend(v);
    }
    b.extend(b"data");
    b.extend(data.to_le_bytes());
    b.resize(b.len() + data as usize, 0);
    std::fs::write(path, b).unwrap();
}

/// Lo que enseña, cuando acaba de leer.
pub fn shows(w: &mut Win) -> String {
    w.until("la vista previa", |a| matches!(&a.dialog, Some(Dialog::Preview(p)) if !p.is_reading()));
    let Some(Dialog::Preview(p)) = &w.app.dialog else { unreachable!() };
    p.shows()
}

fn is_open(w: &Win) -> bool {
    matches!(w.app.dialog, Some(Dialog::Preview(_)))
}

/// La lista otra vez, con lo que se ha escrito en la carpeta.
fn refresh(w: &mut Win) {
    w.app.apply(&w.ctx.clone(), Action::Refresh);
    w.finish();
}

/// Lo que enseña de `name`.
fn of(w: &mut Win, name: &str) -> String {
    if is_open(w) {
        w.press(Key::Escape, NONE);
    }
    assert!(!is_open(w));
    w.pick(name);
    w.press(Key::Space, NONE);
    shows(w)
}

#[test]
fn se_abre_y_se_recorre() {
    let mut w = Win::new(&["a dentro/", "a dentro/x", "b.txt", "c.txt", "d.txt"]);
    std::fs::write(w.path("b.txt"), "uno\r\n\tdos\n").unwrap();
    // Sin nada elegido, nada.
    w.press(Key::Space, NONE);
    assert!(!is_open(&w));
    assert_eq!(of(&mut w, "b.txt"), "b.txt: texto [\"uno\", \"\\tdos\"] | ");
    assert!(w.sees("b.txt") && w.sees("←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar"));
    // Con las cuatro flechas, y lo elegido detrás va con ella; en los extremos se queda.
    for (key, want) in [
        (Key::ArrowRight, "c.txt"), (Key::ArrowDown, "d.txt"), (Key::ArrowDown, "d.txt"), (Key::ArrowLeft, "c.txt"),
        (Key::ArrowUp, "b.txt"), (Key::ArrowUp, "a dentro"), (Key::ArrowLeft, "a dentro"),
    ] {
        w.press(key, NONE);
        assert!(shows(&mut w).starts_with(&format!("{want}: ")), "{key:?}: {}", shows(&mut w));
        assert_eq!(w.chosen(), [want], "{key:?}");
    }
    assert_eq!(shows(&mut w), "a dentro: icono | 1 elemento");

    // La cierran Espacio, Esc y la equis; con la tecla pulsada ni se cierra ni se vuelve a abrir.
    let key = |pressed| Event::Key { key: Key::Space, physical_key: None, pressed, repeat: false, modifiers: NONE };
    w.press(Key::Escape, NONE);
    for open in [true, false] {
        for _ in 0..5 {
            w.send(vec![key(true), Event::Text(" ".into())]);
            w.send(vec![]);
            assert_eq!(is_open(&w), open);
        }
        w.send(vec![key(false)]);
    }
    of(&mut w, "c.txt");
    w.press(Key::Escape, NONE);
    assert!(!is_open(&w));
    of(&mut w, "c.txt");
    let close = crate::spots::one("cerrar-vista");
    w.click(close.center());
    assert!(!is_open(&w));
    // Ctrl+Espacio sigue siendo quitar y poner en lo elegido.
    w.press(Key::Space, CTRL);
    assert!(!is_open(&w) && w.chosen().is_empty());
}

#[test]
fn con_varios_elegidos() {
    let mut w = Win::new(&["a.txt", "b.txt", "c.txt"]);
    w.pick("b.txt");
    w.press(Key::ArrowRight, Modifiers::SHIFT);
    assert_eq!(w.chosen(), ["b.txt", "c.txt"]);
    // El actual, si está elegido; se pasa de uno a otro de los elegidos y siguen estándolo.
    w.press(Key::Space, NONE);
    assert!(shows(&mut w).starts_with("c.txt: "));
    w.press(Key::ArrowUp, NONE);
    assert!(shows(&mut w).starts_with("b.txt: "));
    w.press(Key::ArrowUp, NONE);
    assert!(shows(&mut w).starts_with("b.txt: "), "sale de lo elegido");
    // Al cerrarla, con Espacio o con Esc, sigue todo elegido.
    for close in [Key::Space, Key::Escape] {
        w.press(close, NONE);
        assert!(!is_open(&w));
        assert_eq!(w.chosen(), ["b.txt", "c.txt"]);
        w.press(Key::Space, NONE);
        assert!(shows(&mut w).starts_with("b.txt: "));
    }
}

/// Al escribir un nombre, el espacio es suyo solo si hay alguno que siga así.
#[test]
fn escribiendo_un_nombre() {
    let mut w = Win::new(&["mis fotos/", "mis notas.txt", "otra.txt"]);
    w.write("mis n");
    assert_eq!((w.chosen(), is_open(&w)), (vec!["mis notas.txt".to_string()], false));
    w.pause();
    w.write("ot ");
    assert_eq!((w.chosen(), is_open(&w)), (vec!["otra.txt".to_string()], true));
    // Lo que se teclea con ella abierta no mueve la lista.
    w.write("mi");
    assert_eq!((w.chosen(), is_open(&w)), (vec!["otra.txt".to_string()], true));
    w.press(Key::Escape, NONE);
    w.write("m");
    assert_eq!(w.chosen(), ["mis fotos"]);
}

#[test]
fn intro_lo_abre() {
    let mut w = Win::new(&["sub/", "sub/x.txt", "a.txt"]);
    of(&mut w, "a.txt");
    w.press(Key::Enter, NONE);
    assert!(!is_open(&w));
    assert_eq!(w.app.launched, [w.path("a.txt")]);
    of(&mut w, "sub");
    w.press(Key::Enter, NONE);
    assert!(!is_open(&w));
    w.until("la carpeta", |a| a.pane().loc.dir().is_some_and(|d| d.ends_with("sub")) && !a.pane().loading && !a.pane().dirty);
    assert_eq!((w.names(), w.app.launched.len()), (vec!["x.txt".to_string()], 1));
}

#[test]
fn de_cada_cosa() {
    let mut w = Win::new(&["vacío.txt", "carpeta vacía/"]);
    let put = |w: &Win, name: &str, bytes: &[u8]| std::fs::write(w.path(name), bytes).unwrap();
    let picture = image::RgbImage::from_fn(3000, 1000, |x, y| image::Rgb([(x / 12) as u8, (y / 4) as u8, 90]));
    picture.save(w.path("foto.png")).unwrap();
    picture.save(w.path("foto.jpg")).unwrap();
    image::RgbImage::from_pixel(20, 10, image::Rgb([1, 2, 3])).save(w.path("icono.png")).unwrap();
    std::fs::copy(w.path("icono.png"), w.path("sin nombre de imagen")).unwrap();
    pdf(&w.path("libro.pdf"), 3);
    pdf(&w.path("una.pdf"), 1);
    put(&w, "roto.pdf", b"%PDF-1.4 nada");
    put(&w, "rota.png", b"\x89PNG\r\n\x1a\n\0\0nada");
    put(&w, "leeme.md", "# Título\n\nUn *texto* con [enlace](https://example.com).\n\n- uno\n- dos\n".as_bytes());
    put(&w, "largo.log", &b"0123456789abcde\n".repeat(40_000));
    put(&w, "datos.bin", b"\0\x01\x02\x03binario\0\0");
    put(&w, "raro.qwe", "texto con una extensión rara".as_bytes());
    put(&w, "tipos.ts", b"export const a = 1;\n");
    put(&w, "carta.docx", b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
    refresh(&mut w);

    // Entera y sin ampliar; las grandes ya vienen reducidas a lo que se ve.
    let big = of(&mut w, "foto.png");
    let side: f32 = big.split("imagen ").nth(1).unwrap().split('×').next().unwrap().parse().unwrap();
    assert!(side < 1000.0 && side > 600.0 && big.ends_with(" | 3000 × 1000"), "{big}");
    let jpeg = of(&mut w, "foto.jpg");
    assert!(jpeg.starts_with("foto.jpg: imagen ") && jpeg.ends_with(" | 3000 × 1000"), "{jpeg}");
    assert_eq!(of(&mut w, "icono.png"), "icono.png: imagen 20×10 | 20 × 10");
    assert_eq!(of(&mut w, "sin nombre de imagen"), "sin nombre de imagen: imagen 20×10 | 20 × 10");
    assert_eq!(of(&mut w, "rota.png"), "rota.png: icono | ");

    // Un PDF, página a página, sin pasarse.
    let page = |w: &mut Win, want: &str| {
        let s = shows(w);
        assert!(s.contains(": imagen ") && s.ends_with(&format!(" | {want}")), "{want}: {s}");
    };
    of(&mut w, "libro.pdf");
    for (key, n) in [(Key::PageUp, 1), (Key::PageDown, 2), (Key::PageDown, 3), (Key::PageDown, 3), (Key::PageUp, 2)] {
        w.press(key, NONE);
        page(&mut w, &format!("Página {n} de 3  ·  RePág/AvPág para pasar"));
    }
    of(&mut w, "una.pdf");
    page(&mut w, "");
    assert_eq!(of(&mut w, "roto.pdf"), "roto.pdf: icono | No se puede mostrar (¿protegido?)");

    assert_eq!(of(&mut w, "leeme.md"), "leeme.md: markdown [\"Título\", \"Un texto con enlace.\", \"uno\", \"dos\"] | ");
    let long = of(&mut w, "largo.log");
    assert_eq!(long.matches("0123456789abcde").count(), 512 * 1024 / 16);
    assert!(long.ends_with("\"\", \"… (solo los primeros 512 KB)\"] | "), "{}", &long[long.len() - 200..]);
    assert_eq!(of(&mut w, "datos.bin"), "datos.bin: icono | ");
    assert_eq!(of(&mut w, "raro.qwe"), "raro.qwe: texto [\"texto con una extensión rara\"] | ");
    assert_eq!(of(&mut w, "tipos.ts"), "tipos.ts: texto [\"export const a = 1;\"] | ");
    assert_eq!(of(&mut w, "vacío.txt"), "vacío.txt: texto [\"prueba\"] | ");
    put(&w, "vacío.txt", b"");
    refresh(&mut w);
    assert_eq!(of(&mut w, "vacío.txt"), "vacío.txt: icono | Está vacío.");
    assert_eq!(of(&mut w, "carpeta vacía"), "carpeta vacía: icono | 0 elementos");
    if !office::available() {
        assert_eq!(of(&mut w, "carta.docx"), "carta.docx: icono | Instala LibreOffice para ver las páginas");
    }
    // Lo que solo está en la nube no se toca: se descargaría.
    w.press(Key::Escape, NONE);
    let p = w.app.pane_mut();
    p.entries.iter_mut().find(|e| e.display == "icono.png").unwrap().online_only = true;
    assert_eq!(of(&mut w, "icono.png"), "icono.png: icono | Solo está en la nube: al abrirlo se descarga.");
}

#[test]
fn fotograma_y_reproduccion_de_video() {
    if !std::process::Command::new("ffmpeg").arg("-version").output().is_ok_and(|out| out.status.success()) {
        return;
    }
    let mut w = Win::new(&[]);
    let movie = w.path("muestra.mp4");
    let made = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=64x48:r=12", "-t", "2", "-c:v", "mpeg4"])
        .arg(&movie).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    refresh(&mut w);
    let shown = of(&mut w, "muestra.mp4");
    assert!(shown.contains("imagen 64×48"), "{shown}");
    w.press(Key::P, NONE);
    w.until("la reproducción del vídeo", |a| {
        matches!(&a.dialog, Some(Dialog::Preview(p)) if p.shows().contains("imagen 640×360"))
    });
    w.press(Key::Escape, NONE);
    assert!(!is_open(&w));
}

#[cfg(target_os = "linux")]
#[test]
fn portada_de_word_moderno_y_antiguo() {
    if !office::available() || std::process::Command::new("pdftoppm").arg("-v").output().is_err() {
        return;
    }
    let mut w = Win::new(&[]);
    let input = w.tmp.path().join("portada.rtf");
    std::fs::write(&input, br"{\rtf1\ansi\fs48 Portada de prueba\par}").unwrap();
    let profile = w.tmp.path().join("writer");
    for format in ["docx", "doc:MS Word 97"] {
        let out = std::process::Command::new("soffice")
            .arg(format!("-env:UserInstallation=file://{}", profile.display()))
            .args(["--headless", "--convert-to", format, "--outdir"])
            .arg(w.path("")).arg(&input).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    std::fs::copy(input, w.path("portada.rtf")).unwrap();
    refresh(&mut w);
    for name in ["portada.docx", "portada.doc", "portada.rtf"] {
        let result = of(&mut w, name);
        assert!(result.contains(": imagen "), "{result}");
    }
}

/// Un documento de LibreOffice de los planos: un XML, sin zip.
#[cfg(target_os = "linux")]
fn flat(mime: &str, tag: &str, body: &str) -> String {
    format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
 xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
 xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
 xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
 office:mimetype="application/vnd.oasis.opendocument.{mime}" office:version="1.2">
 <office:body><office:{tag}>{body}</office:{tag}></office:body>
</office:document>"#)
}

/// Las presentaciones de PowerPoint que se abren ya proyectándose, la de ahora y la de antes.
#[cfg(target_os = "linux")]
#[test]
fn vista_previa_de_powerpoint() {
    if !office::available() || std::process::Command::new("pdftoppm").arg("-v").output().is_err() {
        return;
    }
    let mut w = Win::new(&[]);
    w.app.s.thumbs_enabled = false;
    let input = w.tmp.path().join("charla.fodp");
    std::fs::write(&input, flat("presentation", "presentation", r#"<draw:page draw:name="Primera"/><draw:page draw:name="Segunda"/>"#)).unwrap();
    let profile = w.tmp.path().join("impress");
    for format in ["ppsx", "pps"] {
        let out = std::process::Command::new("soffice")
            .arg(format!("-env:UserInstallation=file://{}", profile.display()))
            .args(["--headless", "--convert-to", format, "--outdir"])
            .arg(w.path("")).arg(&input).output().unwrap();
        assert!(w.path(&format!("charla.{format}")).is_file(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    refresh(&mut w);
    for name in ["charla.ppsx", "charla.pps"] {
        let result = of(&mut w, name);
        assert!(result.contains(": imagen ") && result.contains("Página 1 de 2"), "{result}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn vista_previa_de_opendocument() {
    if !office::available() || std::process::Command::new("pdftoppm").arg("-v").output().is_err() {
        return;
    }
    let mut w = Win::new(&[]);
    w.app.s.thumbs_enabled = false;
    let samples = [
        ("fodt", "text", "text", r#"<text:p>Luna</text:p>"#),
        ("fods", "spreadsheet", "spreadsheet", r#"<table:table table:name="Luna"><table:table-row><table:table-cell office:value-type="string"><text:p>Luna</text:p></table:table-cell></table:table-row></table:table>"#),
        ("fodg", "graphics", "drawing", r#"<draw:page draw:name="Luna"/>"#),
        ("fodp", "presentation", "presentation", r#"<draw:page draw:name="Primera"/><draw:page draw:name="Segunda"/>"#),
    ];
    for (ext, mime, tag, body) in samples {
        std::fs::write(w.path(&format!("muestra.{ext}")), flat(mime, tag, body)).unwrap();
    }
    refresh(&mut w);
    for (ext, ..) in samples {
        let result = of(&mut w, &format!("muestra.{ext}"));
        assert!(result.contains(": imagen "), "{result}");
    }
    w.press(Key::PageDown, NONE);
    assert!(shows(&mut w).contains("Página 2 de 2"));
}

#[test]
fn codigo_y_configuracion_tienen_sintaxis() {
    let source = |name, line: &str| crate::preview_syntax::highlight(std::path::Path::new(name), &[line.into()], || false)
        .unwrap_or_default().into_iter().flatten().map(|(_, ink)| ink).collect::<Vec<_>>();
    let rust = source("main.rs", "let texto = \"Luna\"; // nota");
    assert!(rust.contains(&1) && rust.contains(&2) && rust.contains(&4), "{rust:?}");
    let toml = source("luna.toml", "enabled = true");
    assert!(toml.contains(&3), "{toml:?}");
}

#[test]
fn dentro_de_un_comprimido() {
    let mut w = Win::new(&["cosas/", "cosas/hondo/", "cosas/hondo/z.txt", "cosas/b.txt", "cosas/a.txt", "solo.txt"]);
    std::fs::write(w.path("cosas/b.txt"), "x".repeat(3000)).unwrap();
    let (zip, all) = (w.path("todo.zip"), [w.path("cosas"), w.path("solo.txt")]);
    archive::compress(&all, &zip, archive::Format::Zip, &Task::default()).unwrap();
    std::fs::write(w.path("roto.zip"), "PK\x03\x04 no es un zip").unwrap();
    refresh(&mut w);
    let start = of(&mut w, "todo.zip");
    assert_eq!(start, "todo.zip: comprimido [\"cosas\", \"solo.txt\"] | 4 archivos  ·  2 carpetas  ·  3,0 kB sin comprimir\nDoble clic abre un archivo sin extraer el resto");
    let twice = |w: &mut Win, text: &str| {
        // Que no cuente con el clic de antes.
        w.pause();
        let at = w.at(text);
        w.click(at);
        w.click(at);
        w.pause();
    };
    // Una carpeta se despliega; las columnas ordenan.
    twice(&mut w, "cosas");
    assert!(shows(&mut w).contains("[\"cosas\", \"  hondo\", \"  a.txt\", \"  b.txt\", \"solo.txt\"]"), "{}", shows(&mut w));
    w.pick("Tamaño");
    w.pick("Tamaño");
    assert!(shows(&mut w).contains("[\"cosas\", \"  hondo\", \"  b.txt\", \"  a.txt\", \"solo.txt\"]"), "{}", shows(&mut w));
    // Un archivo se abre sin sacar los demás, y ella sigue abierta.
    assert!(w.app.launched.is_empty());
    twice(&mut w, "b.txt");
    assert!(shows(&mut w).ends_with(" | Abierto «b.txt» (copia temporal)"), "{}", shows(&mut w));
    let [file] = &w.app.launched[..] else { panic!("{:?}", w.app.launched) };
    assert!(file.ends_with("b.txt") && file.starts_with(w.tmp.path().join("cache")), "{file:?}");
    assert_eq!(std::fs::read_to_string(file).unwrap().len(), 3000);
    // Si entretanto se pasa a otro, no se abre (aquí se tarda en sacarlo lo que se quiera).
    let (tx, rx) = crossbeam_channel::bounded::<()>(1);
    let path = w.path("solo.txt");
    let load = Load::new(&w.app.waker, move |_| {
        let _ = rx.recv();
        Ok(path)
    });
    let Some(Dialog::Preview(p)) = &mut w.app.dialog else { panic!("cerrada") };
    p.member = Some(("solo.txt".into(), load));
    w.press(Key::ArrowUp, NONE);
    tx.send(()).unwrap();
    shows(&mut w);
    for _ in 0..20 {
        w.send(vec![]);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(w.app.launched.len(), 1);
    assert!(of(&mut w, "roto.zip").starts_with("roto.zip: icono | No se puede leer el contenido.\n"));
}

/// El ajuste de escuchar va aparte de los datos, que salen siempre. En las pruebas, sin volumen.
#[test]
fn de_una_cancion() {
    let mut w = Win::new(&["b.txt"]);
    wav(&w.path("a.wav"), 70);
    refresh(&mut w);
    let facts = of(&mut w, "a.wav");
    for want in ["Duración: 1:10", "Canales: 2 (estéreo)", "Frecuencia de muestreo: 44.1 kHz"] {
        assert!(facts.contains(want), "{want}: {facts}");
    }
    let playing = |w: &Win| match &w.app.dialog {
        Some(Dialog::Preview(p)) => p.sound(),
        _ => None,
    };
    assert!(playing(&w).is_none());
    w.press(Key::P, NONE);
    assert!(playing(&w).is_none());

    w.press(Key::Escape, NONE);
    w.app.s.preview_audio = true;
    of(&mut w, "a.wav");
    let start = std::time::Instant::now();
    while playing(&w).is_none_or(|n| n.state == luna_platform::ClipState::Loading) {
        assert!(start.elapsed().as_secs() < 20);
        w.send(vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let Some(now) = playing(&w).filter(|n| n.state != luna_platform::ClipState::Failed) else {
        return eprintln!("sin sonido en este equipo");
    };
    // Treinta segundos, de en medio; P y el botón la paran y la siguen.
    assert_eq!((now.state, now.start, now.length), (luna_platform::ClipState::Playing, 20.0, 30.0));
    assert!(w.sees("P pausa  ·  ←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar"));
    let state = |w: &mut Win, want: luna_platform::ClipState| {
        let what = format!("{want:?}");
        w.until(&what, |a| matches!(&a.dialog, Some(Dialog::Preview(p)) if p.sound().is_some_and(|n| n.state == want)));
    };
    w.press(Key::P, NONE);
    state(&mut w, luna_platform::ClipState::Paused);
    let button = crate::spots::one("sonido").center();
    w.click(button);
    state(&mut w, luna_platform::ClipState::Playing);
    // Al pasar a otro se calla.
    w.press(Key::ArrowDown, NONE);
    assert!(shows(&mut w).starts_with("b.txt: "));
    assert!(playing(&w).is_none());
}

/// En el Árbol se recorre lo desplegado y en Columnas, la columna en la que se está.
#[test]
fn en_el_arbol_y_en_columnas() {
    let files = ["fotos/", "fotos/mar.txt", "fotos/playa.txt", "viajes/", "z.txt"];
    let mut w = Win::new(&files);
    w.app.apply(&w.ctx.clone(), Action::SetView(4));
    w.pick("fotos");
    w.press(Key::ArrowRight, NONE);
    w.wait_for("playa.txt");
    w.press(Key::Space, NONE);
    for want in ["mar.txt", "playa.txt", "viajes", "z.txt", "z.txt"] {
        w.press(Key::ArrowDown, NONE);
        assert!(shows(&mut w).starts_with(&format!("{want}: ")), "{want}: {}", shows(&mut w));
        assert_eq!(w.chosen(), [want]);
    }

    let mut w = Win::new(&files);
    w.app.apply(&w.ctx.clone(), Action::SetView(5));
    w.pick("fotos");
    w.wait_for("mar.txt");
    assert!(of(&mut w, "mar.txt").starts_with("mar.txt: "));
    for (key, want) in [(Key::ArrowUp, "mar.txt"), (Key::ArrowDown, "playa.txt"), (Key::ArrowDown, "playa.txt")] {
        w.press(key, NONE);
        assert!(shows(&mut w).starts_with(&format!("{want}: ")), "{want}: {}", shows(&mut w));
        assert_eq!(w.chosen(), [want]);
    }
}

/// Pasando deprisa solo se lee donde se para.
#[test]
fn con_la_flecha_pulsada() {
    let names: Vec<String> = (10..50).map(|i| format!("{i}.txt")).collect();
    let mut w = Win::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
    std::fs::write(w.path("45.txt"), "aquí").unwrap();
    w.press(Key::ArrowDown, NONE);
    w.press(Key::Space, NONE);
    for _ in 10..45 {
        let ev = Event::Key { key: Key::ArrowDown, physical_key: None, pressed: true, repeat: true, modifiers: NONE };
        w.send(vec![ev]);
    }
    let Some(Dialog::Preview(p)) = &w.app.dialog else { panic!("cerrada") };
    assert!(p.shows().starts_with("45.txt: icono | ") && p.is_reading(), "{}", p.shows());
    assert_eq!(shows(&mut w), "45.txt: texto [\"aquí\"] | ");
}

/// Con la ventana pequeña y la letra grande, nada se pisa: cede la ayuda y luego el contenido.
#[test]
fn en_poco_sitio() {
    let mut w = Win::new(&["carpeta/", "nota.md", "carta.docx", "texto con un nombre larguísimo que no cabe entero en ninguna ventana pequeña.txt"]);
    wav(&w.path("a.wav"), 70);
    pdf(&w.path("libro.pdf"), 12);
    image::RgbImage::from_pixel(900, 1600, image::Rgb([1, 2, 3])).save(w.path("alta.png")).unwrap();
    archive::compress(&[w.path("carpeta"), w.path("nota.md")], &w.path("todo.zip"), archive::Format::Zip, &Task::default()).unwrap();
    w.app.s.preview_audio = true;
    refresh(&mut w);
    let names = w.names();
    assert_eq!(names.len(), 8);
    for font in [14.0, 20.0] {
        w.app.s.ui_font_size = font;
        w.app.restyle(&w.ctx.clone());
        for (x, y) in [(1100.0, 700.0), (600.0, 420.0), (480.0, 320.0)] {
            w.size = egui::vec2(x, y);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, w.size);
            for name in &names {
                let key = luna_core::places::path_key(&w.path(name));
                w.app.pane_mut().select_only(key);
                w.send(vec![]);
                let behind = w.send(vec![]);
                w.press(Key::Space, NONE);
                shows(&mut w);
                if name == "a.wav" {
                    w.until("el sonido", |a| matches!(&a.dialog, Some(Dialog::Preview(p)) if p.sound().is_some_and(|n| n.state != luna_platform::ClipState::Loading)));
                }
                w.send(vec![]);
                let seen = added(w.send(vec![]), &behind);
                let at = format!("{x}×{y}, letra {font}, {name}");
                apart(&at, &seen);
                let area = crate::spots::one("contenido");
                for (text, r) in seen.iter().filter(|t| !area.contains_rect(t.1)) {
                    assert!(screen.contains_rect(*r) && !area.shrink(2.0).intersects(*r), "{at}: «{text}» {r:?}, contenido {area:?}");
                }
                w.press(Key::Escape, NONE);
            }
        }
    }
}

/// Con un botón elegido con el tabulador, Espacio lo pulsa a él.
#[test]
fn el_foco_manda() {
    let mut w = Win::new(&["a.txt"]);
    w.pick("a.txt");
    w.press(Key::Tab, NONE);
    assert!(w.ctx.memory(|m| m.focused().is_some()));
    w.press(Key::Space, NONE);
    assert!(!is_open(&w));
    // Al volver a la lista, otra vez la vista previa.
    assert!(of(&mut w, "a.txt").starts_with("a.txt: "));
}

/// Pasando páginas con la tecla pulsada se llega a la que toca.
#[test]
fn muchas_paginas() {
    let mut w = Win::new(&[]);
    pdf(&w.path("libro.pdf"), 30);
    refresh(&mut w);
    of(&mut w, "libro.pdf");
    for _ in 0..24 {
        let ev = Event::Key { key: Key::PageDown, physical_key: None, pressed: true, repeat: true, modifiers: NONE };
        w.send(vec![ev]);
    }
    let Some(Dialog::Preview(p)) = &w.app.dialog else { panic!("cerrada") };
    assert!(p.is_reading());
    assert!(shows(&mut w).ends_with(" | Página 25 de 30  ·  RePág/AvPág para pasar"), "{}", shows(&mut w));
}
