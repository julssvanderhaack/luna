//! Tests that drive the window for thumbnails, the preview and the media
//! facts of the status bar. Every file is made by the test in a folder of
//! its own; the caches go to `<that folder>/cache`, and no program is run
//! (`Programs` says «not installed» while `fake_bin` is set).

use super::*;
use egui_kittest::kittest::Queryable as _;
use egui_kittest::Harness;
use luna_media::archive::Column as TreeColumn;
use luna_media::markdown::Block;
use luna_media::preview::Kind;

struct Window {
    h: Harness<'static, Option<App>>,
    base: PathBuf,
    dir: PathBuf,
}

/// A window on a new folder with these files in it. `settings` is added to
/// its settings file; `mode` is `view/mode`.
fn window(test: &str, mode: i64, settings: &str, files: &[(&str, Vec<u8>)]) -> Window {
    let base = std::env::temp_dir().join(format!("luna-rs-media-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("carpeta")).unwrap();
    let base = std::fs::canonicalize(&base).unwrap();
    let dir = base.join("carpeta");
    for (name, data) in files {
        std::fs::write(dir.join(name), data).unwrap();
    }
    let conf = base.join("luna.conf");
    std::fs::write(&conf, format!("[look]\nlanguage=es\ntheme=Indra\n\n[view]\nmode={mode}\n\n{settings}")).unwrap();
    let (start, bin) = (dir.clone(), base.join("papelera"));
    let h = Harness::builder().with_size(vec2(900.0, 600.0)).build_ui_state(
        move |ui, app: &mut Option<App>| match app {
            Some(app) => app.frame(ui),
            None => {
                let mut made = App::with_settings(ui.ctx(), Some(start.clone()), Some(conf.clone()));
                made.fake_bin = Some(FakeBin {
                    dir: bin.clone(),
                    held: Vec::new(),
                });
                *app = Some(made);
            }
        },
        None,
    );
    let mut w = Window { h, base, dir };
    w.until("the listing", |a| !a.loading && !a.refreshing && a.acts.is_empty());
    w
}

impl Window {
    fn app(&self) -> &App {
        self.h.state().as_ref().expect("the first frame makes the window")
    }

    fn app_mut(&mut self) -> &mut App {
        self.h.state_mut().as_mut().expect("the first frame makes the window")
    }

    fn until(&mut self, what: &str, done: impl Fn(&App) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            self.h.step();
            if self.h.state().as_ref().is_some_and(&done) {
                break;
            }
            assert!(Instant::now() < end, "waiting for: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
        self.h.step();
    }

    fn key(&mut self, key: Key) {
        self.h.key_press(key);
        self.h.step();
        self.h.step();
    }

    fn select(&mut self, names: &[&str]) {
        let paths: Vec<PathBuf> = names.iter().map(|n| self.dir.join(n)).collect();
        let app = self.app_mut();
        let shown = app.shown.clone();
        app.selection.only(&paths[0]);
        for p in &paths[1..] {
            app.selection.toggle(p);
        }
        assert_eq!(app.selection.entries(&shown).count(), names.len());
        self.h.step();
    }

    fn preview(&self) -> Option<&preview::Preview> {
        self.app().ui_media.preview.as_ref()
    }

    fn act(&mut self, act: Act) {
        self.app_mut().acts.push(super::super::Act::UiMedia(act));
        self.h.step();
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, _| if x < w / 2 { image::Rgb([255, 0, 0]) } else { image::Rgb([0, 0, 255]) });
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn zip(members: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write as _;
    let mut z = ::zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in members {
        z.start_file(*name, ::zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn has_picture(a: &App, path: &Path) -> bool {
    let Some(e) = a.shown.iter().find(|e| e.path == path) else { return false };
    let key = thumb::key(&e.path, e.mtime);
    a.ui_media.thumbs.borrow_mut().pictures.get(&key).is_some()
}

#[cfg(unix)]
fn inode(p: &Path) -> u64 {
    std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(p).unwrap())
}

#[cfg(not(unix))]
fn inode(p: &Path) -> u64 {
    std::fs::metadata(p)
        .unwrap()
        .modified()
        .unwrap()
        .elapsed()
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

#[test]
fn thb_04_16_a_picture_gets_a_thumbnail_and_the_second_visit_reads_it() {
    let mut w = window("miniatura", 0, "", &[("foto.png", png(800, 600))]);
    let foto = w.dir.join("foto.png");
    w.until("the thumbnail", |a| has_picture(a, &foto));
    // THB-16: 256 px wide, in `large` of the cache folder of the test.
    {
        let a = w.app();
        let mut thumbs = a.ui_media.thumbs.borrow_mut();
        let key = thumb::key(&foto, a.shown[0].mtime);
        assert_eq!(thumbs.pictures.get(&key).unwrap().resolution(), [256, 192]);
    }
    let cached = luna_media::cache::file_for(&w.base.join("cache").join("thumbnails"), "large", &foto);
    // THB-13: written after it is handed over.
    let end = Instant::now() + Duration::from_secs(10);
    while !cached.is_file() {
        assert!(Instant::now() < end, "{}", cached.display());
        std::thread::sleep(Duration::from_millis(5));
    }
    // And the rename is the last step: let any write in progress finish.
    std::thread::sleep(Duration::from_millis(50));
    let first = inode(&cached);
    // A second visit with the memory empty: the same file is read, not made again.
    w.app_mut().ui_media.thumbs = RefCell::new(Thumbs::default());
    w.until("the thumbnail again", |a| has_picture(a, &foto));
    assert_eq!(inode(&cached), first);
}

#[test]
fn thb_01_with_thumbnails_off_none_is_asked_for() {
    let mut w = window(
        "sin-miniaturas",
        0,
        "[thumbs]\nenabled=false\n",
        &[("foto.png", png(64, 64)), ("notas.txt", b"uno\n".to_vec())],
    );
    for _ in 0..10 {
        w.h.step();
    }
    let a = w.app();
    let thumbs = a.ui_media.thumbs.borrow();
    assert!(thumbs.pool.is_none() && thumbs.pictures.is_empty() && thumbs.peeks.is_empty());
    assert!(!w.base.join("cache").join("thumbnails").exists());
}

#[test]
fn thb_30_31_the_first_lines_of_a_text_on_its_icon() {
    let mut w = window("asomo", 0, "", &[("notas.txt", b"\n\nuno\n\tdos  \n\n".to_vec())]);
    let notas = w.dir.join("notas.txt");
    let found = |a: &App| -> Option<Vec<String>> {
        let e = a.shown.iter().find(|e| e.path == notas)?;
        a.ui_media.thumbs.borrow_mut().peeks.get(&thumb::key(&e.path, e.mtime)).cloned()
    };
    w.until("the first lines", |a| found(a).is_some());
    assert_eq!(found(w.app()).unwrap(), ["uno", "    dos"]);
    // In the list, at 22 px, there is no room for them: nothing is asked.
    assert_eq!(w.app().ui_media.thumbs.borrow().peeks.len(), 1);
}

#[test]
fn prv_01_08_space_opens_the_preview_arrows_walk_esc_closes() {
    let files = [
        ("a.png", png(40, 30)),
        ("b.txt", b"hola\nmundo\n".to_vec()),
        (
            "c.md",
            b"# T\xc3\xadtulo\n\nUn *p\xc3\xa1rrafo* con [enlace](https://example.org).\n\n- uno\n- dos\n\n| a | b |\n|---|---|\n| 1 | 2 |\n".to_vec(),
        ),
    ];
    let mut w = window("vista-previa", 2, "", &files);
    // PRV-02: nothing selected, nothing opens.
    w.key(Key::Space);
    assert!(w.preview().is_none());
    w.select(&["a.png"]);
    w.key(Key::Space);
    assert_eq!(w.preview().map(|p| p.entry.display_name()).as_deref(), Some("a.png"));
    // PRV-18: the picture and «W × H».
    w.until("the picture", |a| {
        a.ui_media.preview.as_ref().is_some_and(|p| p.picture.is_some() && p.facts == "40 × 30")
    });
    assert_eq!(w.preview().unwrap().kind, Some(Kind::Image));
    // PRV-03: 70 % × 80 % of the window, at least 520 × 400.
    assert_eq!(w.preview().unwrap().size, (630.0, 480.0));
    // PRV-08: → goes to the next item and the selection follows.
    w.key(Key::ArrowRight);
    assert_eq!(w.preview().unwrap().entry.display_name(), "b.txt");
    assert_eq!(w.app().selected().iter().map(|e| e.display_name()).collect::<Vec<_>>(), ["b.txt"]);
    // PRV-13: what belonged to the picture is gone at once.
    assert!(w.preview().unwrap().picture.is_none() && w.preview().unwrap().facts.is_empty());
    // PRV-40: the text.
    w.until("the text", |a| a.ui_media.preview.as_ref().is_some_and(|p| p.text.is_some()));
    assert_eq!(w.preview().unwrap().text.as_deref(), Some("hola\nmundo\n"));
    // PRV-39: Markdown as blocks.
    w.key(Key::ArrowDown);
    w.until("the Markdown", |a| a.ui_media.preview.as_ref().is_some_and(|p| p.blocks.is_some()));
    let blocks = w.preview().unwrap().blocks.clone().unwrap();
    assert!(matches!(&blocks[0], Block::Heading { level: 1, spans } if luna_media::markdown::plain(spans) == "Título"));
    assert!(blocks.iter().any(|b| matches!(b, Block::List { items, .. } if items.len() == 2)));
    assert!(blocks.iter().any(|b| matches!(b, Block::Table { .. })));
    // A link is clicked along its paragraph: it opens (in a test, it is
    // only recorded), and the rest of the text opens nothing.
    let para = w.h.get_by_label("Un párrafo con enlace.").rect();
    let mut x = para.left() + 2.0;
    while w.app().ui_media.md_opened.is_empty() && x < para.right() {
        w.h.get_by_label("Un párrafo con enlace.");
        let at = egui::pos2(x, para.center().y);
        w.h.hover_at(at);
        w.h.step();
        for pressed in [true, false] {
            w.h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        w.h.step();
        w.h.step();
        x += 6.0;
    }
    assert_eq!(w.app().ui_media.md_opened, ["https://example.org"]);
    assert!(x > para.left() + 60.0, "not the words before it");
    assert!(w.preview().is_some(), "the preview stays");
    // At the end, nothing happens.
    w.key(Key::ArrowRight);
    assert_eq!(w.preview().unwrap().entry.display_name(), "c.md");
    w.key(Key::ArrowLeft);
    w.key(Key::ArrowUp);
    assert_eq!(w.preview().unwrap().entry.display_name(), "a.png");
    // Esc closes; Space opens it again and closes it.
    w.key(Key::Escape);
    assert!(w.preview().is_none());
    w.key(Key::Space);
    assert!(w.preview().is_some());
    w.key(Key::Space);
    assert!(w.preview().is_none());
    // Intro opens the file shown (in a test, it is only recorded) and closes.
    w.key(Key::Space);
    w.key(Key::Enter);
    assert!(w.preview().is_none());
    assert_eq!(w.app().opened, [w.dir.join("a.png")]);
}

#[test]
fn prv_32_37_an_archive_shows_its_tree_and_a_member_opens() {
    let files = [(
        "paquete.zip",
        zip(&[("docs/a.txt", b"uno"), ("docs/sub/b.txt", b"dos dos"), ("docs/c.png", &png(4, 4))]),
    )];
    let mut w = window("comprimido", 2, "", &files);
    w.select(&["paquete.zip"]);
    w.key(Key::Space);
    w.until("the tree", |a| a.ui_media.preview.as_ref().is_some_and(|p| p.archive.is_some()));
    let p = w.preview().unwrap();
    assert_eq!(p.kind, Some(Kind::Archive));
    let view = p.archive.as_ref().unwrap();
    // PRV-34: the only root is shown open; the folder `sub` is made from the paths.
    assert_eq!(view.tree.roots.len(), 1);
    assert!(view.open.contains("docs"));
    let names: Vec<&str> = view.tree.roots[0].children.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["sub", "a.txt", "c.png"]);
    // PRV-35.
    assert!(p.facts.starts_with("3 archivos  ·  2 carpetas  ·  "), "{}", p.facts);
    assert!(p.facts.ends_with("\nDoble clic abre un archivo sin extraer el resto"), "{}", p.facts);
    // PRV-33: by name the other way round, folders last.
    w.act(Act::Sort(TreeColumn::Name));
    let names: Vec<String> = w.preview().unwrap().archive.as_ref().unwrap().tree.roots[0]
        .children
        .iter()
        .map(|n| n.name.clone())
        .collect();
    assert_eq!(names, ["c.png", "a.txt", "sub"]);
    // PRV-37: a member taken out to the private folder and opened (here, recorded).
    w.act(Act::Extract("docs/a.txt".into()));
    w.until("the copy opened", |a| !a.opened.is_empty());
    let opened = w.app().opened[0].clone();
    assert!(opened.starts_with(w.base.join("cache").join("luna").join("members")), "{}", opened.display());
    assert_eq!(std::fs::read(&opened).unwrap(), b"uno");
    assert_eq!(w.preview().unwrap().note, "Abierto «a.txt» (copia temporal)");
    // A member that is not there.
    w.act(Act::Extract("docs/no.txt".into()));
    w.until("the failure", |a| {
        a.ui_media.preview.as_ref().is_some_and(|p| p.note.starts_with("No se pudo extraer"))
    });
    assert_eq!(w.preview().unwrap().note, "No se pudo extraer: No está en el comprimido.");
}

#[test]
fn prv_20_without_its_program_a_pdf_says_so_and_nothing_runs() {
    let mut w = window("pdf", 0, "", &[("doc.pdf", b"%PDF-1.4\n".to_vec())]);
    w.select(&["doc.pdf"]);
    w.key(Key::Space);
    w.until("the message", |a| a.ui_media.preview.as_ref().is_some_and(|p| !p.message.is_empty()));
    assert_eq!(w.preview().unwrap().message, "Hace falta pdftoppm para ver las páginas");
    assert!(w.preview().unwrap().picture.is_none());
    // Its thumbnail is not made either, and not marked as failed on disk.
    let doc = w.dir.join("doc.pdf");
    let key = thumb::key(&doc, w.app().shown[0].mtime);
    w.until("no thumbnail", |a| a.ui_media.thumbs.borrow().failed.contains(&key));
    assert!(!w.base.join("cache").join("thumbnails").join("fail").exists());
}

#[test]
fn sta_04_05_the_status_bar_says_the_size_of_a_picture_and_the_days_of_photos() {
    let mut w = window(
        "estado",
        2,
        "",
        &[("a.png", png(800, 600)), ("b.png", png(20, 10)), ("c.txt", b"hola".to_vec())],
    );
    w.select(&["a.png"]);
    w.until("the size", |a| a.status_text().contains("800 × 600"));
    let text = w.app().status_text();
    assert!(text.starts_with("«a.png» seleccionado ("), "{text}");
    // STA-04: instead of the date.
    assert!(!text.contains("modificado"), "{text}");
    // A text has no media facts: its date.
    w.select(&["c.txt"]);
    assert!(w.app().status_text().contains("modificado"), "{}", w.app().status_text());
    // STA-05: two photos of the same day (that of the files).
    w.select(&["a.png", "b.png"]);
    w.until("the days", |a| a.status_text().contains("fotos todas del "));
    // Not with something that is not a picture.
    w.select(&["a.png", "c.txt"]);
    assert!(!w.app().status_text().contains("fotos"), "{}", w.app().status_text());
}

#[test]
fn mime_of_knows_archives_and_fonts_without_the_database() {
    let e = |name: &str| Entry {
        name: name.into(),
        path: PathBuf::from(name),
        is_dir: false,
        is_link: false,
        broken: false,
        hidden: false,
        size: Some(1),
        items: None,
        mode: 0,
        uid: None,
        gid: None,
        mtime: 0,
        link_target: None,
    };
    if kind::database().is_none() {
        assert_eq!(mime_of(&e("x.zip")), "application/zip");
        assert_eq!(mime_of(&e("x.tar.gz")), "application/x-compressed-tar");
        assert_eq!(mime_of(&e("x.ttf")), "font/ttf");
        assert_eq!(mime_of(&e("x.png")), "image/png");
    }
}

// ---- the 30 seconds of a song (CLP): no sound output is opened and no
// `ffmpeg` is started; the window gets two seconds of a constant level at
// 100 Hz into a recorder that the test plays by hand ----

#[cfg(feature = "sound")]
fn sounding(a: &App) -> Option<luna_media::clip::State> {
    a.ui_media.player.status().map(|s| s.0)
}

#[cfg(feature = "sound")]
fn recorder(w: &Window) -> luna_media::player::Recorder {
    w.app().ui_media.recorder.clone().expect("the tests' recorder")
}

#[cfg(feature = "sound")]
#[test]
fn clp_01_06_09_a_song_sounds_alone_p_pauses_and_the_next_file_stops_it() {
    use egui_kittest::kittest::Queryable as _;
    use luna_media::clip::State;
    let files = [("canción.mp3", vec![0u8; 16]), ("nota.txt", b"hola\n".to_vec())];
    let mut w = window("fragmento", 2, "", &files);
    w.select(&["canción.mp3"]);
    w.key(Key::Space);
    // CLP-01, PRV-42: it starts by itself; CLP-09: the player shows once
    // it sounds, with P in the line of keys.
    w.until("the player", |a| sounding(a) == Some(State::Playing));
    let rec = recorder(&w);
    assert_eq!(rec.events(), ["open 100"]);
    w.h.step();
    w.h.get_by_label("0:00 · fragmento 0:00–0:02");
    assert!(w.h.query_all_by_label_contains("P pausa").next().is_some());
    // CLP-06: while it sounds the window looks again every 250 ms.
    assert_eq!(w.app().ui_media.player.poll_ms(), Some(250));
    // CLP-08: the position is what the output took.
    rec.pull(100, 2);
    assert_eq!(w.app().ui_media.player.status().map(|s| s.1), Some(1.0));
    // P pauses and goes on.
    w.key(Key::P);
    assert_eq!(sounding(w.app()), Some(State::Paused));
    w.until("the output paused", |_| rec.events().contains(&"pause".to_string()));
    w.key(Key::P);
    assert_eq!(sounding(w.app()), Some(State::Playing));
    // PRV-13, CLP-07: the next file stops it at once and the player hides;
    // the output fades its last block and is closed on the worker's thread.
    w.key(Key::ArrowRight);
    assert_eq!(w.preview().unwrap().entry.display_name(), "nota.txt");
    assert!(sounding(w.app()).is_none());
    assert!(w.h.query_all_by_label_contains("P pausa").next().is_none());
    rec.pull(10, 2);
    w.until("the output closed", |_| rec.events().last().map(String::as_str) == Some("close"));
    // P is nothing without a player.
    w.key(Key::P);
    assert!(sounding(w.app()).is_none());
    // Back to the song: from its start again; Esc closes it.
    w.key(Key::ArrowLeft);
    w.until("the player again", |a| sounding(a) == Some(State::Playing));
    assert_eq!(rec.events().iter().filter(|e| *e == "open 100").count(), 2);
    w.key(Key::Escape);
    assert!(w.preview().is_none());
    rec.pull(10, 2);
    w.until("closed again", |_| rec.events().iter().filter(|e| *e == "close").count() == 2);
}

#[cfg(feature = "sound")]
#[test]
fn clp_09_p_after_the_end_plays_it_again() {
    use luna_media::clip::State;
    let mut w = window("otra-vez", 2, "", &[("corta.ogg", vec![0u8; 16])]);
    w.select(&["corta.ogg"]);
    w.key(Key::Space);
    w.until("the player", |a| sounding(a) == Some(State::Playing));
    let rec = recorder(&w);
    // All of it: 200 frames.
    for _ in 0..20 {
        rec.pull(10, 2);
    }
    w.until("the end", |a| sounding(a) == Some(State::Finished));
    let (_, position, plan) = w.app().ui_media.player.status().unwrap();
    assert_eq!((position, plan.length), (2.0, 2.0));
    // Finished, nobody asks any more, and the player stays with its tip.
    assert_eq!(w.app().ui_media.player.poll_ms(), None);
    w.until("the output closed", |_| rec.events().last().map(String::as_str) == Some("close"));
    w.key(Key::P);
    w.until("playing again", |a| sounding(a) == Some(State::Playing));
    assert_eq!(rec.events(), ["open 100", "close", "open 100"]);
}

#[cfg(feature = "sound")]
#[test]
fn prv_42_with_the_setting_off_a_song_is_silent() {
    let mut w = window("sin-fragmento", 2, "[behavior]\npreviewAudio=false\n", &[("canción.mp3", vec![0u8; 16])]);
    w.select(&["canción.mp3"]);
    w.key(Key::Space);
    assert!(w.preview().is_some());
    for _ in 0..10 {
        w.h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(w.app().ui_media.player.status().is_none());
    assert!(recorder(&w).events().is_empty());
    // And not P either.
    w.key(Key::P);
    assert!(recorder(&w).events().is_empty());
}

#[cfg(feature = "sound")]
#[test]
fn clp_01_set_17_the_setting_is_there_with_sound() {
    use egui_kittest::kittest::Queryable as _;
    let mut w = super::super::window_tests::window("ajuste-fragmento", 2, &["a.txt"]);
    w.key(egui::Modifiers::COMMAND, Key::Comma);
    w.button("Comportamiento");
    w.h.get_by_label("En la vista previa de una canción, escuchar 30 segundos de la mitad");
}

#[cfg(not(feature = "sound"))]
#[test]
fn clp_01_without_sound_there_is_no_player_nor_its_setting() {
    use egui_kittest::kittest::Queryable as _;
    let mut w = window("sin-sonido", 2, "", &[("canción.mp3", vec![0u8; 16])]);
    w.select(&["canción.mp3"]);
    w.key(Key::Space);
    assert!(w.preview().is_some());
    w.h.step();
    assert!(w.app().ui_media.player.status().is_none() && w.app().ui_media.recorder.is_none());
    assert!(w.h.query_all_by_label_contains("P pausa").next().is_none());
    drop(w);
    let mut w = super::super::window_tests::window("sin-ajuste-fragmento", 2, &["a.txt"]);
    w.key(egui::Modifiers::COMMAND, Key::Comma);
    w.button("Comportamiento");
    w.h.get_by_label("Abrir con un solo clic");
    assert!(w
        .h
        .query_by_label("En la vista previa de una canción, escuchar 30 segundos de la mitad")
        .is_none());
}
