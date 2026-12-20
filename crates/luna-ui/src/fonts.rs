//! Las tipografías, como en Cid: las que trae Luna (las de Cid: Ubuntu para la
//! interfaz y JetBrains Mono para lo monoespaciado), las de Windows por defecto
//! (Segoe UI y Cascadia Mono, WIN32-43) y cualquier familia instalada, que se busca
//! leyendo las tablas de cada fichero de las carpetas de tipografías.

use egui::{FontData, FontDefinitions, FontFamily};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Los nombres con que se guardan las tipografías que trae Luna.
pub const OWN_UI: &str = "Ubuntu";
pub const OWN_MONO: &str = "JetBrains Mono";

#[derive(Clone, Debug)]
pub struct Family {
    pub name: String,
    pub mono: bool,
    regular: (PathBuf, u32),
    bold: Option<(PathBuf, u32)>,
    italic: Option<(PathBuf, u32)>,
}

/// Una cara de una familia, con las medidas de fontconfig (peso 80 la normal y 200 la
/// negrita; ancho 100 el normal).
struct Face {
    family: String,
    mono: bool,
    weight: f32,
    slant: f32,
    width: f32,
    file: PathBuf,
    index: u32,
}

/// Las carpetas de tipografías: la del sistema y la del usuario.
fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(w) = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")) {
        dirs.push(PathBuf::from(w).join("Fonts"));
    }
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(l).join(r"Microsoft\Windows\Fonts"));
    }
    dirs
}

/// Las caras instaladas: se leen las tablas `name`, `OS/2` y `post` de cada fichero.
fn faces() -> Vec<Face> {
    let mut v = Vec::new();
    #[cfg(target_os = "linux")]
    if let Ok(output) = std::process::Command::new("fc-list").args(["--format", "%{file}\\n"]).output() {
        if output.status.success() {
            let mut paths = std::collections::HashSet::new();
            for path in String::from_utf8_lossy(&output.stdout).lines().map(PathBuf::from) {
                if paths.insert(path.clone()) { v.extend(sfnt::scan(&path)); }
            }
            return v;
        }
    }
    for d in font_dirs() {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            let file = e.path();
            let ext = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if matches!(ext.as_str(), "ttf" | "otf" | "ttc") {
                v.extend(sfnt::scan(&file));
            }
        }
    }
    v
}

/// Lo justo del formato de las tipografías (TrueType / OpenType) para saber de cada
/// cara su familia, su peso, si es cursiva y si es monoespaciada, sin leer el fichero entero.
mod sfnt {
    use super::Face;
    use std::fs::File;
    use std::io::{Read, Seek, SeekFrom};
    use std::path::Path;

    fn u16be(b: &[u8], at: usize) -> Option<u16> {
        Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
    }

    fn u32be(b: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
    }

    fn read_at(f: &mut File, at: u64, len: usize) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; len];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut buf).ok()?;
        Some(buf)
    }

    /// La familia: mejor la tipográfica (16, que junta todos los pesos) que la de
    /// siempre (1); en inglés si la hay.
    fn family(name: &[u8]) -> Option<String> {
        let count = u16be(name, 2)? as usize;
        let strings = u16be(name, 4)? as usize;
        let mut best: Option<(u32, String)> = None;
        for i in 0..count {
            let r = 6 + i * 12;
            let (platform, lang, id) = (u16be(name, r)?, u16be(name, r + 4)?, u16be(name, r + 6)?);
            if id != 1 && id != 16 {
                continue;
            }
            let (len, off) = (u16be(name, r + 8)? as usize, u16be(name, r + 10)? as usize);
            let Some(raw) = name.get(strings + off..strings + off + len) else { continue };
            let text = match platform {
                // Windows y Unicode: UTF-16; Macintosh: (casi) ASCII.
                0 | 3 => String::from_utf16_lossy(&raw.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
                1 => raw.iter().map(|b| *b as char).collect(),
                _ => continue,
            };
            if text.trim().is_empty() {
                continue;
            }
            let score = if id == 16 { 100 } else { 0 } + if platform == 3 { 10 } else { 0 } + if lang == 0x409 || platform != 3 { 5 } else { 0 };
            if best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, text.trim().to_string()));
            }
        }
        best.map(|b| b.1)
    }

    fn face(f: &mut File, at: u64, file: &Path, index: u32) -> Option<Face> {
        let head = read_at(f, at, 12)?;
        let tables = u16be(&head, 4)? as usize;
        let dir = read_at(f, at + 12, tables * 16)?;
        let table = |f: &mut File, tag: &[u8; 4], max: usize| -> Option<Vec<u8>> {
            let r = (0..tables).map(|i| i * 16).find(|r| &dir[*r..*r + 4] == tag)?;
            let (off, len) = (u32be(&dir, r + 8)? as u64, u32be(&dir, r + 12)? as usize);
            read_at(f, off, len.min(max))
        };
        let family = family(&table(f, b"name", 2_000_000)?)?;
        // Las ocultas y las verticales.
        if family.starts_with(['.', '@']) {
            return None;
        }
        let os2 = table(f, b"OS/2", 96).unwrap_or_default();
        let class = u16be(&os2, 4).unwrap_or(400) as f32;
        // El peso de OpenType (400, 700) en el de fontconfig (80, 200).
        let weight = match class as u32 {
            0..=150 => 0.0,
            151..=250 => 40.0,
            251..=350 => 50.0,
            351..=450 => 80.0,
            451..=550 => 100.0,
            551..=650 => 180.0,
            651..=750 => 200.0,
            751..=850 => 205.0,
            _ => 210.0,
        };
        let width = match u16be(&os2, 6).unwrap_or(5) {
            1 => 50.0,
            2 => 62.5,
            3 => 75.0,
            4 => 87.5,
            6 => 112.5,
            7 => 125.0,
            8 => 150.0,
            9 => 200.0,
            _ => 100.0,
        };
        let italic = u16be(&os2, 62).is_some_and(|s| s & 0x201 != 0);
        let post = table(f, b"post", 32).unwrap_or_default();
        // Monoespaciada: lo dice `post` o la clasificación Panose.
        let mono = u32be(&post, 12).is_some_and(|x| x != 0) || os2.get(35) == Some(&9);
        Some(Face { family, mono, weight, slant: if italic { 100.0 } else { 0.0 }, width, file: file.to_path_buf(), index })
    }

    /// Las caras de un fichero (una, o las de una colección `.ttc`).
    pub fn scan(file: &Path) -> Vec<Face> {
        let Ok(mut f) = File::open(file) else { return vec![] };
        let Some(head) = read_at(&mut f, 0, 12) else { return vec![] };
        let offsets: Vec<u64> = if &head[..4] == b"ttcf" {
            let n = u32be(&head, 8).unwrap_or(0).min(64) as usize;
            let Some(table) = read_at(&mut f, 12, n * 4) else { return vec![] };
            (0..n).filter_map(|i| u32be(&table, i * 4)).map(u64::from).collect()
        } else {
            vec![0]
        };
        offsets.into_iter().enumerate().filter_map(|(i, at)| face(&mut f, at, file, i as u32)).collect()
    }
}

/// Las familias instaladas (las que egui sabe leer: TTF, OTF y TTC), por orden alfabético.
pub fn scan() -> Vec<Family> {
    let mut by_name: std::collections::BTreeMap<String, (bool, Vec<Face>)> = Default::default();
    for f in faces() {
        let entry = by_name.entry(f.family.clone()).or_insert((false, vec![]));
        entry.0 |= f.mono;
        entry.1.push(f);
    }
    let mut v = Vec::new();
    for (name, (mono, faces)) in by_name {
        let pick = |italic: bool, weight: f32| {
            faces
                .iter()
                .filter(|f| (f.slant > 0.0) == italic)
                .min_by(|a, b| {
                    let k = |f: &Face| (f.weight - weight).abs() + (f.width - 100.0).abs() * 2.0;
                    k(a).partial_cmp(&k(b)).unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|f| (f.file.clone(), f.index, f.weight))
        };
        let Some(regular) = pick(false, 80.0) else { continue };
        let bold = pick(false, 200.0).filter(|b| b.2 > regular.2 + 40.0);
        let italic = pick(true, 80.0);
        v.push(Family {
            name,
            mono,
            regular: (regular.0, regular.1),
            bold: bold.map(|b| (b.0, b.1)),
            italic: italic.map(|b| (b.0, b.1)),
        });
    }
    v.sort_by_key(|f| f.name.to_lowercase());
    v
}

static LIST: Mutex<Option<Arc<Vec<Family>>>> = Mutex::new(None);

/// Las familias instaladas; se buscan una vez.
pub fn list() -> Arc<Vec<Family>> {
    let mut l = LIST.lock().unwrap_or_else(|e| e.into_inner());
    l.get_or_insert_with(|| Arc::new(scan())).clone()
}

/// Ya se buscaron (para no bloquear la interfaz: si no, se buscan en segundo plano).
pub fn listed() -> Option<Arc<Vec<Family>>> {
    LIST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn load(fonts: &mut FontDefinitions, key: &str, face: &(PathBuf, u32)) -> bool {
    match std::fs::read(&face.0) {
        Ok(bytes) => {
            let mut data = FontData::from_owned(bytes);
            data.index = face.1;
            fonts.font_data.insert(key.to_string(), Arc::new(data));
            true
        }
        Err(_) => false,
    }
}

/// La monoespaciada de Windows que se usa por defecto (Cascadia Mono, o Consolas si no está).
pub fn windows_mono_name() -> &'static str {
    if font_dirs().iter().any(|d| d.join("CascadiaMono.ttf").exists()) { "Cascadia Mono" } else { "Consolas" }
}

/// El primero de esos ficheros de las carpetas de tipografías que se pueda leer.
fn system_file(names: &[&str]) -> Option<Vec<u8>> {
    let dirs = font_dirs();
    names.iter().find_map(|n| dirs.iter().find_map(|d| std::fs::read(d.join(n)).ok()))
}

/// Pone las tipografías de egui. `ui` y `mono` son nombres de familia: vacío para las
/// de Windows (Segoe UI y Cascadia Mono o Consolas), [`OWN_UI`] / [`OWN_MONO`] para las
/// que trae Luna, u otra instalada. Familias que quedan: `Proportional`, `bold`,
/// `Monospace`, `mono-bold` y `mono-italic`.
pub fn install(ctx: &egui::Context, ui: &str, mono: &str) {
    let mut fonts = FontDefinitions::default();
    let add_static = |fonts: &mut FontDefinitions, name: &str, data: &'static [u8]| {
        fonts.font_data.insert(name.to_string(), Arc::new(FontData::from_static(data)));
    };
    add_static(&mut fonts, "ubuntu", include_bytes!("../assets/fonts/Ubuntu-Regular.ttf"));
    add_static(&mut fonts, "ubuntu-bold", include_bytes!("../assets/fonts/Ubuntu-Bold.ttf"));
    add_static(&mut fonts, "jbmono", include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"));
    add_static(&mut fonts, "jbmono-bold", include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf"));
    add_static(&mut fonts, "jbmono-italic", include_bytes!("../assets/fonts/JetBrainsMono-Italic.ttf"));
    let add = |fonts: &mut FontDefinitions, key: &str, data: Vec<u8>| {
        fonts.font_data.insert(key.to_owned(), Arc::new(FontData::from_owned(data)));
        true
    };
    // Las de Windows, que quedan siempre de respaldo.
    let win_ui = system_file(&["segoeui.ttf", "SegUIVar.ttf"]).is_some_and(|d| add(&mut fonts, "win-ui", d));
    let win_bold = system_file(&["seguisb.ttf", "segoeuib.ttf"]).is_some_and(|d| add(&mut fonts, "win-ui-bold", d));
    let win_mono = system_file(&["CascadiaMono.ttf", "consola.ttf"]).is_some_and(|d| add(&mut fonts, "win-mono", d));
    let win_mono_i = system_file(&["CascadiaMonoItalic.ttf", "consolai.ttf"]).is_some_and(|d| add(&mut fonts, "win-mono-italic", d));
    let sym = system_file(&["seguisym.ttf"]).is_some_and(|d| add(&mut fonts, "sym", d));
    // Los glifos de las Nerd Fonts (para los indicadores de oh-my-posh y compañía).
    let nerd = system_file(&[
        "JetBrainsMonoNerdFont-Regular.ttf",
        "JetBrainsMonoNerdFontMono-Regular.ttf",
        "CaskaydiaCoveNerdFont-Regular.ttf",
        "CaskaydiaCoveNerdFontMono-Regular.ttf",
        "CaskaydiaMonoNerdFont-Regular.ttf",
        "CaskaydiaMonoNerdFontMono-Regular.ttf",
        "MesloLGSNerdFont-Regular.ttf",
        "FiraCodeNerdFont-Regular.ttf",
        "HackNerdFont-Regular.ttf",
    ])
    .is_some_and(|d| add(&mut fonts, "nerd", d));
    // Los emojis, en color, con la tipografía de emojis del sistema.
    let emoji = system_file(&["seguiemj.ttf"]).is_some_and(|d| add(&mut fonts, "emoji-color", d));

    // Las elegidas, por delante de todas.
    let (mut uf, mut ub): (Option<&str>, Option<&str>) = (None, None);
    let (mut ed, mut eb, mut ei): (Option<&str>, Option<&str>, Option<&str>) = (None, None, None);
    let ui = ui.trim();
    let mono = mono.trim();
    if ui.eq_ignore_ascii_case(OWN_UI) {
        (uf, ub) = (Some("ubuntu"), Some("ubuntu-bold"));
    } else if ui.eq_ignore_ascii_case(OWN_MONO) {
        (uf, ub) = (Some("jbmono"), Some("jbmono-bold"));
    }
    if mono.eq_ignore_ascii_case(OWN_MONO) {
        (ed, eb, ei) = (Some("jbmono"), Some("jbmono-bold"), Some("jbmono-italic"));
    }
    let need_ui = !ui.is_empty() && uf.is_none();
    let need_mono = !mono.is_empty() && ed.is_none();
    if need_ui || need_mono {
        let all = list();
        if need_ui {
            if let Some(f) = all.iter().find(|f| f.name.eq_ignore_ascii_case(ui)) {
                if load(&mut fonts, "uif", &f.regular) {
                    uf = Some("uif");
                    ub = Some(if f.bold.as_ref().is_some_and(|b| load(&mut fonts, "uif-bold", b)) { "uif-bold" } else { "uif" });
                }
            }
        }
        if need_mono {
            if let Some(f) = all.iter().find(|f| f.name.eq_ignore_ascii_case(mono)) {
                if load(&mut fonts, "ed", &f.regular) {
                    ed = Some("ed");
                    eb = Some(if f.bold.as_ref().is_some_and(|b| load(&mut fonts, "ed-bold", b)) { "ed-bold" } else { "ed" });
                    ei = Some(if f.italic.as_ref().is_some_and(|b| load(&mut fonts, "ed-italic", b)) { "ed-italic" } else { "ed" });
                }
            }
        }
    }

    // Las de egui, al final de cada familia.
    let egui_prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let egui_mono = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let chain = |first: &[Option<&str>], extra: &[(&str, bool)], rest: &[String]| -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        let push = |s: &str, v: &mut Vec<String>| {
            if !v.iter().any(|x| x == s) {
                v.push(s.to_string());
            }
        };
        for s in first.iter().flatten() {
            push(s, &mut v);
        }
        for (s, ok) in extra {
            if *ok {
                push(s, &mut v);
            }
        }
        for s in rest {
            push(s, &mut v);
        }
        v
    };
    // Tras la elegida: la de Windows (cubre griego, cirílico, árabe…), la de Luna, los
    // emojis en color y los símbolos de Segoe.
    let prop = chain(
        &[uf],
        &[("win-ui", win_ui), ("ubuntu", true), ("emoji-color", emoji), ("sym", sym)],
        &egui_prop,
    );
    let bold = chain(
        &[ub],
        &[("win-ui-bold", win_bold), ("ubuntu-bold", true)],
        &prop,
    );
    let mono_rest = chain(&[], &[("nerd", nerd), ("emoji-color", emoji), ("sym", sym)], &egui_mono);
    let mono_fam = chain(&[ed], &[("win-mono", win_mono), ("jbmono", true)], &mono_rest);
    let mono_bold = chain(&[eb, ed], &[("win-mono", win_mono), ("jbmono-bold", true)], &mono_rest);
    let mono_italic = chain(&[ei, ed], &[("win-mono-italic", win_mono_i), ("win-mono", win_mono), ("jbmono-italic", true)], &mono_rest);
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    fonts.families.insert(FontFamily::Monospace, mono_fam);
    fonts.families.insert(FontFamily::Name("mono-bold".into()), mono_bold);
    fonts.families.insert(FontFamily::Name("mono-italic".into()), mono_italic);
    ctx.set_fonts(fonts);
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Las de Windows: Arial con su negrita y su cursiva, y Consolas monoespaciada.
    #[test]
    fn del_sistema() {
        let all = scan();
        let arial = all.iter().find(|f| f.name == "Arial").expect("Arial");
        assert!(!arial.mono && arial.bold.is_some() && arial.italic.is_some());
        assert!(all.iter().any(|f| f.name == "Consolas" && f.mono));
        assert!(all.iter().all(|f| !f.name.starts_with('@')));
    }

    /// Todas las familias quedan definidas, con la elegida delante.
    #[test]
    fn familias() {
        let ctx = egui::Context::default();
        // Se aplican al empezar el siguiente fotograma (y sus texturas se descartan).
        let frame = |ctx: &egui::Context| ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
        install(&ctx, OWN_UI, OWN_MONO);
        frame(&ctx);
        let names = ctx.fonts(|f| f.definitions().families.clone());
        assert_eq!(names[&FontFamily::Proportional][0], "ubuntu");
        assert_eq!(names[&FontFamily::Monospace][0], "jbmono");
        for fam in ["bold", "mono-bold", "mono-italic"] {
            assert!(names.contains_key(&FontFamily::Name(fam.into())), "{fam}");
        }
        install(&ctx, "", "Consolas");
        frame(&ctx);
        let names = ctx.fonts(|f| f.definitions().families.clone());
        assert_eq!(names[&FontFamily::Monospace][0], "ed");
    }
}
