//! Icons from a freedesktop icon theme: the Yaru set Luna ships (ICO-06) or
//! one installed on the system. Files are found once, decoded on first use
//! and kept as textures.

use egui::{Color32, ColorImage, Painter, Rect, TextureHandle, TextureOptions};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A file of the theme. `size` is that of its folder: pixels for a PNG
/// (`16x16@2x` is 32), the nominal size for an SVG, and 0 for `scalable`.
#[derive(Clone, Debug, PartialEq)]
struct Found {
    size: u32,
    svg: bool,
    path: PathBuf,
}

pub struct Icons {
    /// Icon name → which theme of the chain has it (0 is the chosen one) and its files there.
    files: HashMap<String, (usize, Vec<Found>)>,
    cache: RefCell<HashMap<(String, u32, bool), Option<TextureHandle>>>,
    logo: RefCell<HashMap<u32, Option<TextureHandle>>>,
}

/// Luna's own icon, for the menu button (ICO-13).
const LOGO: &[u8] = include_bytes!("../../../data/luna.svg");

/// Where icon themes may be, best first (ICO-03): the user's, the system's,
/// and then those that come with Luna (ICO-05), so that a theme installed on
/// the system wins over Luna's copy of it.
fn theme_roots() -> Vec<PathBuf> {
    theme_roots_marked().into_iter().map(|(p, _)| p).collect()
}

/// The same folders, each told whether it is one of Luna's own (where the
/// icons that come with it are) or the system's.
fn theme_roots_marked() -> Vec<(PathBuf, bool)> {
    let mut v: Vec<(PathBuf, bool)> = Vec::new();
    let mut system: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::var_os("LUNA_ICONS") {
        v.push((dir.into(), true));
    }
    if let Some(home) = luna_platform::home() {
        system.push(home.join(".icons"));
        system.push(home.join(".local/share/icons"));
    }
    let data: Vec<PathBuf> = std::env::var_os("XDG_DATA_DIRS")
        .map(|d| std::env::split_paths(&d).collect())
        .unwrap_or_default();
    system.extend(data.iter().map(|d| d.join("icons")));
    system.push("/usr/share/icons".into());
    v.extend(system.into_iter().map(|p| (p, false)));
    if let Some(exe) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_owned)) {
        v.push((exe.join("../share/luna/icons"), true));
        v.push((exe.join("icons"), true)); // beside the program, as on Windows
        v.push((exe.join("../Resources/icons"), true)); // inside a macOS bundle
    }
    v.extend(data.iter().map(|d| (d.join("luna/icons"), true)));
    // A development build run from the source tree.
    v.push((Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/icons"), true));
    v.retain(|(p, _)| p.is_dir());
    v
}

/// SET-13: the icon themes installed, by name, as Luna 1.5.1's
/// `Icons::installedThemes`: each folder with an `index.theme` that has
/// icons (not a cursor theme), not `default` nor `hicolor`, sorted without
/// minding capitals. Each says whether only Luna has it («incluido en Luna»).
pub fn installed_themes() -> Vec<(String, bool)> {
    installed_themes_in(&theme_roots_marked())
}

fn installed_themes_in(roots: &[(PathBuf, bool)]) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    for (root, bundled) in roots {
        let Ok(dir) = std::fs::read_dir(root) else { continue };
        for entry in dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == "default" || name == "hicolor" {
                continue;
            }
            let is_theme = std::fs::read_to_string(entry.path().join("index.theme")).is_ok_and(|index| index.lines().any(|l| l.starts_with("Directories=")));
            if !is_theme {
                continue;
            }
            match out.iter_mut().find(|(n, _)| *n == name) {
                Some((_, only_luna)) => *only_luna &= *bundled, // the system has it too
                None => out.push((name, *bundled)),
            }
        }
    }
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out
}

/// What «Seguir al sistema» follows now: the desktop's theme, or Adwaita.
pub fn system_theme() -> String {
    luna_platform::desktop_icon_theme().unwrap_or_else(|| "Adwaita".to_string())
}

/// The folder of a theme and the names of those it inherits from (ICO-04, ICO-07).
fn find_theme(roots: &[PathBuf], name: &str) -> Option<(PathBuf, Vec<String>)> {
    for root in roots {
        let dir = root.join(name);
        let Ok(index) = std::fs::read_to_string(dir.join("index.theme")) else {
            continue;
        };
        if !index.lines().any(|l| l.starts_with("Directories=")) {
            continue; // a cursor theme
        }
        let inherits = index
            .lines()
            .find_map(|l| l.strip_prefix("Inherits="))
            .map(|l| l.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        return Some((dir, inherits));
    }
    None
}

/// `48x48`, `48x48@2x`, `48` → pixels; `scalable…` and `symbolic` → 0.
fn dir_size(name: &str) -> Option<u32> {
    if name.starts_with("scalable") || name == "symbolic" {
        return Some(0);
    }
    let (base, scale) = match name.split_once('@') {
        Some((b, s)) => (b, s.trim_end_matches('x').parse::<u32>().ok()?),
        None => (name, 1),
    };
    let side = base.split('x').next()?.parse::<u32>().ok()?;
    Some(side * scale)
}

/// Adds every icon file of a theme folder: `<size>/<context>/name.png` (Yaru,
/// Adwaita) or `<context>/<size>/name.svg` (Papirus, Breeze).
fn index_theme(dir: &Path, files: &mut HashMap<String, (usize, Vec<Found>)>, rank: usize) {
    let subdirs = |d: &Path| -> Vec<(String, PathBuf)> {
        std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
            .collect()
    };
    for (first, first_dir) in subdirs(dir) {
        for (second, second_dir) in subdirs(&first_dir) {
            let Some(size) = dir_size(&first).or_else(|| dir_size(&second)) else {
                continue;
            };
            for f in std::fs::read_dir(&second_dir).into_iter().flatten().flatten() {
                let path = f.path();
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
                if ext != "png" && ext != "svg" {
                    continue;
                }
                let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                    continue;
                };
                let found = Found { size, svg: ext == "svg", path };
                // A name the chosen theme has is never taken from one it inherits from.
                let list = files.entry(stem).or_insert_with(|| (rank, Vec::new()));
                if list.0 == rank {
                    list.1.push(found);
                }
            }
        }
    }
}

/// The file to draw at `points` on a screen that needs `pixels` for it: the
/// smallest that is big enough (a PNG by its pixels, an SVG by its nominal
/// size, since it scales), else the scalable one, else the biggest there is.
fn pick(found: &[Found], points: u32, pixels: u32) -> Option<&Found> {
    // How big it is for what is wanted, in thousandths.
    let fit = |f: &Found| f.size as u64 * 1000 / if f.svg { points.max(1) } else { pixels.max(1) } as u64;
    let sized = || found.iter().filter(|f| f.size > 0);
    sized()
        .filter(|f| fit(f) >= 1000)
        .min_by_key(|f| (fit(f), !f.svg))
        .or_else(|| found.iter().find(|f| f.size == 0))
        .or_else(|| sized().max_by_key(|f| fit(f)))
}

/// Decoded pixels: RGBA, with the colours already multiplied by the alpha or not.
struct Pixels {
    size: [usize; 2],
    rgba: Vec<u8>,
    premultiplied: bool,
}

impl Pixels {
    /// Keeps the shape and drops the colours: white, to be tinted when
    /// painted (what GTK does to `-symbolic` icons).
    fn whiten(&mut self) {
        for px in self.rgba.as_chunks_mut::<4>().0 {
            let a = px[3];
            px.copy_from_slice(&[a, a, a, a]);
        }
        self.premultiplied = true;
    }

    fn image(&self) -> ColorImage {
        if self.premultiplied {
            ColorImage::from_rgba_premultiplied(self.size, &self.rgba)
        } else {
            ColorImage::from_rgba_unmultiplied(self.size, &self.rgba)
        }
    }
}

/// An SVG drawn into a square of `px` pixels.
fn render_svg(data: &[u8], px: u32) -> Option<Pixels> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(data, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    let size = tree.size();
    let scale = px as f32 / size.width().max(size.height());
    let (dx, dy) = ((px as f32 - size.width() * scale) / 2.0, (px as f32 - size.height() * scale) / 2.0);
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale).post_translate(dx, dy),
        &mut pixmap.as_mut(),
    );
    Some(Pixels {
        size: [px as usize, px as usize],
        rgba: pixmap.data().to_vec(),
        premultiplied: true,
    })
}

fn decode(path: &Path, px: u32) -> Option<Pixels> {
    let data = std::fs::read(path).ok()?;
    if path.extension().is_some_and(|e| e == "svg") {
        return render_svg(&data, px);
    }
    let img = image::load_from_memory(&data).ok()?.to_rgba8();
    Some(Pixels {
        size: [img.width() as usize, img.height() as usize],
        rgba: img.into_raw(),
        premultiplied: false,
    })
}

impl Icons {
    /// ICO-02: `look/iconTheme`; if empty, the desktop's; if it has none,
    /// Adwaita. What the chosen theme and those it inherits from lack is
    /// taken from hicolor and, in the end, from the Yaru set that comes with Luna.
    pub fn new(setting: &str) -> Icons {
        let roots = theme_roots();
        let mut files = HashMap::new();
        let first = Some(setting.to_string())
            .filter(|s| !s.is_empty())
            .or_else(luna_platform::desktop_icon_theme)
            .unwrap_or_else(|| "Adwaita".to_string());
        let mut todo: Vec<String> = vec![first];
        let mut last_resort = vec!["Yaru".to_string(), "hicolor".to_string()];
        let mut done: Vec<String> = Vec::new();
        loop {
            if todo.is_empty() {
                match last_resort.pop() {
                    Some(name) => todo.push(name),
                    None => break,
                }
            }
            let name = todo.remove(0);
            if done.contains(&name) {
                continue;
            }
            if let Some((dir, inherits)) = find_theme(&roots, &name) {
                index_theme(&dir, &mut files, done.len());
                todo.extend(inherits);
            }
            done.push(name);
        }
        Icons {
            files,
            cache: RefCell::new(HashMap::new()),
            logo: RefCell::new(HashMap::new()),
        }
    }

    fn texture(&self, ctx: &egui::Context, name: &str, points: u32, px: u32, tinted: bool) -> Option<TextureHandle> {
        let key = (name.to_string(), px, tinted);
        if let Some(t) = self.cache.borrow().get(&key) {
            return t.clone();
        }
        let made = self
            .files
            .get(name)
            .and_then(|(_, found)| pick(found, points, px))
            .and_then(|f| decode(&f.path, px))
            .map(|mut img| {
                if tinted {
                    img.whiten();
                }
                ctx.load_texture(format!("icono:{name}:{px}"), img.image(), TextureOptions::LINEAR)
            });
        self.cache.borrow_mut().insert(key, made.clone());
        made
    }

    /// Paints the first of `names` the theme has, filling `rect`. With `tint`
    /// the icon is drawn in that one colour. False if the theme has none of them.
    pub fn paint<S: AsRef<str>>(&self, p: &Painter, rect: Rect, names: &[S], tint: Option<Color32>) -> bool {
        let px = (rect.width() * p.pixels_per_point()).round().max(1.0) as u32;
        for name in names {
            if let Some(tex) = self.texture(p.ctx(), name.as_ref(), rect.width().round() as u32, px, tint.is_some()) {
                let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                p.image(tex.id(), rect, uv, tint.unwrap_or(Color32::WHITE));
                return true;
            }
        }
        false
    }

    pub fn paint_logo(&self, p: &Painter, rect: Rect) {
        let px = (rect.width() * p.pixels_per_point()).round().max(1.0) as u32;
        let tex = self
            .logo
            .borrow_mut()
            .entry(px)
            .or_insert_with(|| render_svg(LOGO, px).map(|img| p.ctx().load_texture("luna", img.image(), TextureOptions::LINEAR)))
            .clone();
        if let Some(tex) = tex {
            let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            p.image(tex.id(), rect, uv, Color32::WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_13_the_icon_themes_installed() {
        let root = std::env::temp_dir().join(format!("luna-rs-temas-{}", std::process::id()));
        let (system, ours) = (root.join("sistema"), root.join("luna"));
        let theme = |base: &Path, name: &str, index: &str| {
            std::fs::create_dir_all(base.join(name)).unwrap();
            std::fs::write(base.join(name).join("index.theme"), index).unwrap();
        };
        let icons = "[Icon Theme]\nName=X\nDirectories=48x48/apps\n";
        theme(&system, "Papirus", icons);
        theme(&system, "adwaita", icons);
        theme(&system, "Yaru", icons);
        theme(&system, "hicolor", icons);
        theme(&system, "default", icons);
        theme(&system, "Bibata", "[Icon Theme]\nName=Bibata cursors\n"); // a cursor theme
        std::fs::create_dir_all(system.join("sin-index")).unwrap();
        theme(&ours, "Yaru", icons);
        theme(&ours, "Solo-Luna", icons);
        let found = installed_themes_in(&[(system.clone(), false), (ours.clone(), true)]);
        assert_eq!(
            found,
            [
                ("adwaita".to_string(), false),
                ("Papirus".to_string(), false),
                ("Solo-Luna".to_string(), true),
                ("Yaru".to_string(), false), // the system has it too
            ]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn theme_folders_tell_their_size() {
        assert_eq!(dir_size("48x48"), Some(48));
        assert_eq!(dir_size("16x16@2x"), Some(32));
        assert_eq!(dir_size("scalable"), Some(0));
        assert_eq!(dir_size("scalable-max-32"), Some(0));
        assert_eq!(dir_size("64"), Some(64));
        assert_eq!(dir_size("mimetypes"), None);
        assert_eq!(dir_size("symbolic"), Some(0));
    }

    #[test]
    fn the_smallest_file_that_is_big_enough_wins() {
        let png = |size: u32| Found {
            size,
            svg: false,
            path: PathBuf::from(format!("{size}.png")),
        };
        let svg = |size: u32| Found {
            size,
            svg: true,
            path: PathBuf::from(format!("{size}.svg")),
        };
        let found = vec![png(16), png(48), png(96), png(256)];
        assert_eq!(pick(&found, 64, 64).unwrap().size, 96);
        assert_eq!(pick(&found, 16, 16).unwrap().size, 16);
        assert_eq!(pick(&found, 512, 512).unwrap().size, 256);
        assert_eq!(pick(&[png(16), svg(0)], 64, 64).unwrap().size, 0);
        assert!(pick(&[], 16, 16).is_none());
        // On a 2× screen a PNG must have the pixels, while an SVG keeps the
        // drawing made for that size (Breeze draws 16 and 64 differently).
        assert_eq!(pick(&found, 16, 32).unwrap().size, 48);
        let breeze = vec![svg(16), svg(22), svg(32), svg(64)];
        assert_eq!(pick(&breeze, 16, 32).unwrap().size, 16);
        assert_eq!(pick(&breeze, 64, 128).unwrap().size, 64);
        assert_eq!(pick(&breeze, 96, 96).unwrap().size, 64);
    }

    #[test]
    fn ico_07_a_theme_wins_over_those_it_inherits_from() {
        let base = std::env::temp_dir().join(format!("luna-rs-iconos-{}", std::process::id()));
        for (theme, file) in [
            ("mio", "48x48/places/folder.png"),
            ("base", "48x48/places/folder.png"),
            ("base", "48x48/places/user-home.png"),
        ] {
            let f = base.join(theme).join(file);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b"").unwrap();
        }
        let mut files = HashMap::new();
        index_theme(&base.join("mio"), &mut files, 0);
        index_theme(&base.join("base"), &mut files, 1);
        assert!(files["folder"].1.iter().all(|f| f.path.starts_with(base.join("mio"))) && files["folder"].1.len() == 1);
        assert!(files["user-home"].1[0].path.starts_with(base.join("base")));
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// ICO-06: the set that comes with Luna has what the window asks for.
    #[test]
    fn ico_06_the_bundled_set_has_the_icons_of_the_window() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/icons/Yaru");
        let mut files = HashMap::new();
        index_theme(&dir, &mut files, 0);
        for name in [
            "folder",
            "text-x-generic",
            "image-x-generic",
            "application-pdf",
            "unknown",
            "user-home-symbolic",
            "folder-documents-symbolic",
            "folder-download-symbolic",
            "user-trash-symbolic",
            "drive-harddisk-symbolic",
            "starred-symbolic",
            "document-open-recent-symbolic",
            "list-add-symbolic",
        ] {
            assert!(files.contains_key(name), "Yaru has no {name}");
        }
        let logo = render_svg(LOGO, 32).expect("the logo is drawn");
        assert!(logo.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        let mut tinted = Pixels {
            size: [1, 2],
            rgba: vec![200, 10, 10, 255, 0, 0, 0, 0],
            premultiplied: false,
        };
        tinted.whiten();
        assert_eq!(tinted.rgba, [255, 255, 255, 255, 0, 0, 0, 0]);
    }
}
