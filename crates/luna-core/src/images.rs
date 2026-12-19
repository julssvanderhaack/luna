//! Turning, shrinking and converting images with ImageMagick (PAN-93,
//! PAN-94, MNU-32): what `magick` is asked, under what name each copy is
//! written, and what the status bar says.
//!
//! One command at a time, at a low priority. A copy never goes over a file
//! that is there. Paths are handed over whole (absolute, or starting with
//! `./`): ImageMagick reads a name that starts with `-` as an option, one
//! with `@` as a list of files and one with `|` as a command to run.

use crate::i18n::{tr, Lang};
use crate::i18n_tools::fill;
use crate::jobs::Control;
use crate::proc::{self, Cmd};
use std::path::{Path, PathBuf};

/// MNU-32: the submenu is there only with `magick` installed.
pub fn installed() -> bool {
    proc::find_program("magick").is_some()
}

/// MNU-32: for images that are not SVG (all of the selection must be).
pub fn editable(mime: &str) -> bool {
    mime.starts_with("image/") && !mime.contains("svg")
}

/// MNU-32: «Girar a la derecha», with « (N)» when there are several.
pub fn turn_label(right: bool, count: usize, lang: Lang) -> String {
    let base = tr(lang, if right { "Girar a la derecha" } else { "Girar a la izquierda" });
    if count > 1 {
        format!("{base} ({count})")
    } else {
        base.to_string()
    }
}

/// The sizes of «Reducir tamaño (copia)» (PAN-93, MNU-32).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shrink {
    Max3840,
    Max1920,
    Max1280,
    Half,
}

impl Shrink {
    pub const ALL: [Shrink; 4] = [Shrink::Max3840, Shrink::Max1920, Shrink::Max1280, Shrink::Half];

    /// What `-resize` is given. `>`: only what is bigger is made smaller.
    pub fn geometry(self) -> &'static str {
        match self {
            Shrink::Max3840 => "3840x3840>",
            Shrink::Max1920 => "1920x1920>",
            Shrink::Max1280 => "1280x1280>",
            Shrink::Half => "50%",
        }
    }

    /// What the copy's name gets after the original's.
    pub fn suffix(self) -> &'static str {
        match self {
            Shrink::Max3840 => " (3840 px)",
            Shrink::Max1920 => " (1920 px)",
            Shrink::Max1280 => " (1280 px)",
            Shrink::Half => " (50 %)",
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        tr(
            lang,
            match self {
                Shrink::Max3840 => "Máximo 3840 px (4K)",
                Shrink::Max1920 => "Máximo 1920 px",
                Shrink::Max1280 => "Máximo 1280 px",
                Shrink::Half => "La mitad (50 %)",
            },
        )
    }
}

/// The formats of «Convertir a (copia)» (MNU-32).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Jpg,
    Png,
    Webp,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Jpg, Format::Png, Format::Webp];

    pub fn extension(self) -> &'static str {
        match self {
            Format::Jpg => "jpg",
            Format::Png => "png",
            Format::Webp => "webp",
        }
    }

    /// As the menu and the status bar write it.
    pub fn name(self) -> &'static str {
        match self {
            Format::Jpg => "JPG",
            Format::Png => "PNG",
            Format::Webp => "WEBP",
        }
    }

    /// Is a file with this extension already of this format?
    pub fn is(self, extension: &str) -> bool {
        let e = extension.to_lowercase();
        e == self.extension() || (self == Format::Jpg && e == "jpeg")
    }
}

/// What to do to each image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    /// In the file itself; `true` is to the right.
    Turn(bool),
    /// In a copy.
    Shrink(Shrink),
    /// In a copy.
    Convert(Format),
}

/// A path ImageMagick cannot take for anything but a file.
fn whole(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        Path::new(".").join(path)
    }
}

fn magick() -> Cmd {
    let mut c = Cmd::new("magick");
    c.low_priority = true;
    c
}

/// PAN-93: `magick mogrify -auto-orient -rotate 90|-90 <file>`.
pub fn turn_cmd(file: &Path, right: bool) -> Cmd {
    magick()
        .args(["mogrify", "-auto-orient", "-rotate", if right { "90" } else { "-90" }])
        .arg(whole(file))
}

/// PAN-93: `magick <file> -auto-orient -resize <geometry> <copy>`.
pub fn shrink_cmd(file: &Path, shrink: Shrink, copy: &Path) -> Cmd {
    magick().arg(whole(file)).args(["-auto-orient", "-resize", shrink.geometry()]).arg(whole(copy))
}

/// PAN-93: `magick <file> -auto-orient [-quality 92] <copy>`; the quality
/// only for JPG.
pub fn convert_cmd(file: &Path, format: Format, copy: &Path) -> Cmd {
    let mut c = magick().arg(whole(file)).arg("-auto-orient");
    if format == Format::Jpg {
        c = c.args(["-quality", "92"]);
    }
    c.arg(whole(copy))
}

/// PAN-93: `base.ext`, or the first of `base (2).ext`, `base (3).ext`… that
/// nothing has. Never over what is there.
pub fn free_name(base: &str, ext: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let dot = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    let first = format!("{base}{dot}");
    if !taken(&first) {
        return first;
    }
    (2u64..).map(|n| format!("{base} ({n}){dot}")).find(|n| !taken(n)).expect("some number is free")
}

fn split(file: &Path) -> (String, String) {
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = file.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    (stem, ext)
}

/// The command for one image, and the copy it makes (none when it is
/// turned in place). `None` when there is nothing to do: converting what
/// already is of that format. `taken` says whether a name is in use beside
/// the image.
pub fn plan(file: &Path, task: Task, taken: &dyn Fn(&str) -> bool) -> Option<(Cmd, Option<PathBuf>)> {
    let (stem, ext) = split(file);
    let beside = |name: String| file.parent().unwrap_or(Path::new("")).join(name);
    match task {
        Task::Turn(right) => Some((turn_cmd(file, right), None)),
        Task::Shrink(s) => {
            let copy = beside(free_name(&format!("{stem}{}", s.suffix()), &ext, taken));
            Some((shrink_cmd(file, s, &copy), Some(copy)))
        }
        Task::Convert(f) if f.is(&ext) => None,
        Task::Convert(f) => {
            let copy = beside(free_name(&stem, f.extension(), taken));
            Some((convert_cmd(file, f, &copy), Some(copy)))
        }
    }
}

/// How a batch went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub done: usize,
    pub failed: usize,
    /// The copies made: what the view selects.
    pub created: Vec<PathBuf>,
    /// `magick` is not installed: nothing was done.
    pub missing: bool,
}

/// PAN-94: the status bar when it ends.
pub fn status(task: Task, outcome: &Outcome, lang: Lang) -> String {
    if outcome.missing {
        return fill(tr(lang, "Falta el programa «%1»."), &["magick"]);
    }
    let n = outcome.done.to_string();
    let mut text = match (task, outcome.done) {
        (Task::Turn(_), 1) => tr(lang, "Imagen girada").to_string(),
        (Task::Turn(_), _) => fill(tr(lang, "%1 imágenes giradas"), &[&n]),
        (Task::Shrink(_), 1) => tr(lang, "Copia reducida creada").to_string(),
        (Task::Shrink(_), _) => fill(tr(lang, "%1 copias reducidas creadas"), &[&n]),
        (Task::Convert(f), 1) => fill(tr(lang, "Imagen convertida a %1"), &[f.name()]),
        (Task::Convert(f), _) => fill(tr(lang, "%1 imágenes convertidas a %2"), &[&n, f.name()]),
    };
    if outcome.failed > 0 {
        text.push_str(&fill(tr(lang, " (%1 con errores)"), &[&outcome.failed.to_string()]));
    }
    text
}

/// PAN-93: does `task` to each of `files`, one command at a time. Meant for
/// a thread of its own; `control` shows how far it is and stops it between
/// two images (the one in hand is killed, and what it was writing removed).
pub fn run(files: &[PathBuf], task: Task, control: &Control) -> Outcome {
    let mut outcome = Outcome::default();
    control.update(|p| p.files_total = files.len() as u64);
    for file in files {
        if control.cancelled() {
            break;
        }
        control.update(|p| p.current = file.file_name().unwrap_or_default().to_string_lossy().into_owned());
        let folder = file.parent().unwrap_or(Path::new("")).to_path_buf();
        let Some((cmd, copy)) = plan(file, task, &|name| std::fs::symlink_metadata(folder.join(name)).is_ok()) else {
            // Already of that format: skipped, and not an error.
            control.update(|p| p.files_done += 1);
            continue;
        };
        match proc::run(&cmd, None, None, Some(control)) {
            Ok(out) if out.ok() => {
                outcome.done += 1;
                outcome.created.extend(copy);
            }
            Ok(out) => {
                if let Some(copy) = copy {
                    let _ = std::fs::remove_file(copy);
                }
                if !out.cancelled {
                    outcome.failed += 1;
                }
            }
            Err(proc::RunError::Missing(_)) => {
                outcome.missing = true;
                break;
            }
            Err(proc::RunError::Io(_)) => outcome.failed += 1,
        }
        control.update(|p| p.files_done += 1);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mnu_32_what_the_submenu_offers() {
        assert!(editable("image/jpeg") && editable("image/png") && editable("image/webp"));
        assert!(!editable("image/svg+xml") && !editable("text/plain") && !editable("inode/directory"));
        assert_eq!(turn_label(true, 1, Lang::Es), "Girar a la derecha");
        assert_eq!(turn_label(false, 3, Lang::Es), "Girar a la izquierda (3)");
        assert_eq!(
            Shrink::ALL.map(|s| s.label(Lang::Es)),
            ["Máximo 3840 px (4K)", "Máximo 1920 px", "Máximo 1280 px", "La mitad (50 %)"]
        );
        assert_eq!(Format::ALL.map(Format::name), ["JPG", "PNG", "WEBP"]);
    }

    #[test]
    fn pan_93_what_magick_is_asked() {
        let c = turn_cmd(Path::new("/f/a b.jpg"), true);
        assert_eq!(
            (c.program.to_str(), c.argv(), c.low_priority),
            (
                Some("magick"),
                vec!["mogrify".into(), "-auto-orient".into(), "-rotate".into(), "90".into(), "/f/a b.jpg".to_string()],
                true
            )
        );
        assert_eq!(turn_cmd(Path::new("/f/a.jpg"), false).argv()[3], "-90");
        #[cfg(unix)]
        {
            // `nice -n 10 magick …`
            let built = c.command();
            assert_eq!(built.get_program(), "nice");
        }
        assert_eq!(
            shrink_cmd(Path::new("/f/a.png"), Shrink::Max1920, Path::new("/f/a (1920 px).png")).argv(),
            ["/f/a.png", "-auto-orient", "-resize", "1920x1920>", "/f/a (1920 px).png"]
        );
        assert_eq!(Shrink::ALL.map(Shrink::geometry), ["3840x3840>", "1920x1920>", "1280x1280>", "50%"]);
        assert_eq!(Shrink::ALL.map(Shrink::suffix), [" (3840 px)", " (1920 px)", " (1280 px)", " (50 %)"]);
        assert_eq!(
            convert_cmd(Path::new("/f/a.png"), Format::Jpg, Path::new("/f/a.jpg")).argv(),
            ["/f/a.png", "-auto-orient", "-quality", "92", "/f/a.jpg"]
        );
        assert_eq!(
            convert_cmd(Path::new("/f/a.jpg"), Format::Webp, Path::new("/f/a.webp")).argv(),
            ["/f/a.jpg", "-auto-orient", "/f/a.webp"]
        );
        // A name is never an option, a list or a command to ImageMagick.
        for odd in ["-resize.png", "@lista.png", "|id.png"] {
            let arg = &turn_cmd(Path::new(odd), true).argv()[4];
            assert!(arg.starts_with("./") || arg.starts_with(".\\"), "{arg}");
        }
    }

    #[test]
    fn pan_93_names_of_the_copies() {
        let none = |_: &str| false;
        assert_eq!(free_name("a (50 %)", "jpg", &none), "a (50 %).jpg");
        let taken = |n: &str| ["a.jpg", "a (2).jpg"].contains(&n);
        assert_eq!(free_name("a", "jpg", &taken), "a (3).jpg");
        assert_eq!(free_name("sin-extension", "", &none), "sin-extension");

        let (cmd, copy) = plan(Path::new("/f/foto.JPG"), Task::Shrink(Shrink::Half), &none).unwrap();
        assert_eq!(copy, Some(PathBuf::from("/f/foto (50 %).JPG")));
        assert_eq!(cmd.argv()[4], "/f/foto (50 %).JPG");
        let (_, copy) = plan(Path::new("/f/foto.png"), Task::Convert(Format::Jpg), &|n| n == "foto.jpg").unwrap();
        assert_eq!(copy, Some(PathBuf::from("/f/foto (2).jpg")));
        // Already of that format: nothing to do.
        assert_eq!(plan(Path::new("/f/foto.JPEG"), Task::Convert(Format::Jpg), &none), None);
        assert_eq!(plan(Path::new("/f/foto.png"), Task::Convert(Format::Png), &none), None);
        assert!(plan(Path::new("/f/foto.jpg"), Task::Convert(Format::Webp), &none).is_some());
        // Turning is in the file itself.
        assert_eq!(plan(Path::new("/f/foto.png"), Task::Turn(false), &none).unwrap().1, None);
    }

    #[test]
    fn pan_94_what_the_status_bar_says() {
        let o = |done, failed| Outcome {
            done,
            failed,
            ..Outcome::default()
        };
        assert_eq!(status(Task::Turn(true), &o(1, 0), Lang::Es), "Imagen girada");
        assert_eq!(status(Task::Turn(false), &o(4, 0), Lang::Es), "4 imágenes giradas");
        assert_eq!(status(Task::Shrink(Shrink::Half), &o(1, 0), Lang::Es), "Copia reducida creada");
        assert_eq!(
            status(Task::Shrink(Shrink::Half), &o(3, 1), Lang::Es),
            "3 copias reducidas creadas (1 con errores)"
        );
        assert_eq!(status(Task::Convert(Format::Jpg), &o(1, 0), Lang::Es), "Imagen convertida a JPG");
        assert_eq!(
            status(Task::Convert(Format::Webp), &o(2, 2), Lang::Es),
            "2 imágenes convertidas a WEBP (2 con errores)"
        );
        assert_eq!(status(Task::Convert(Format::Png), &o(2, 0), Lang::En), "2 images converted to PNG");
        let missing = Outcome {
            missing: true,
            ..Outcome::default()
        };
        assert_eq!(status(Task::Turn(true), &missing, Lang::Es), "Falta el programa «magick».");
    }

    /// With the real program, when there is one: a picture is made, turned,
    /// shrunk and converted, and no copy goes over another. Ignored because
    /// ImageMagick may not be installed.
    #[test]
    #[ignore = "needs ImageMagick (magick)"]
    fn pan_93_real_magick() {
        let d = std::env::temp_dir().join(format!("luna-rs-img-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let a = d.join("a.png");
        let made = proc::run(&Cmd::new("magick").args(["-size", "40x20", "xc:red"]).arg(&a), None, None, None).unwrap();
        assert!(made.ok(), "{}", made.stderr_text());
        let size = |p: &Path| {
            proc::run(&Cmd::new("magick").args(["identify", "-format", "%wx%h"]).arg(p), None, None, None)
                .unwrap()
                .stdout_text()
        };
        let control = Control::default();
        assert_eq!(size(&a), "40x20");
        let o = run(std::slice::from_ref(&a), Task::Turn(true), &control);
        assert_eq!((o.done, o.failed, size(&a).as_str()), (1, 0, "20x40"));
        let o = run(std::slice::from_ref(&a), Task::Shrink(Shrink::Half), &control);
        assert_eq!(o.created, [d.join("a (50 %).png")]);
        assert_eq!(size(&o.created[0]), "10x20");
        let again = run(std::slice::from_ref(&a), Task::Shrink(Shrink::Half), &control);
        assert_eq!(again.created, [d.join("a (50 %) (2).png")]);
        let o = run(&[a.clone(), d.join("no-existe.png")], Task::Convert(Format::Jpg), &control);
        assert_eq!((o.done, o.failed, o.created.clone()), (1, 1, vec![d.join("a.jpg")]));
        assert!(!d.join("no-existe.jpg").exists());
        assert_eq!(status(Task::Convert(Format::Jpg), &o, Lang::Es), "Imagen convertida a JPG (1 con errores)");
        // Converting to what it already is does nothing, and is no error.
        let control = Control::default();
        let o = run(std::slice::from_ref(&a), Task::Convert(Format::Png), &control);
        assert_eq!((o.done, o.failed, o.created.len()), (0, 0, 0));
        assert_eq!(control.progress().files_done, 1);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
