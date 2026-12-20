//! Comprimir y extraer (ARC-20…23): la ventana del formato y el trabajo, en segundo plano.

use crate::app::{Action, Dialog, LunaApp};
use crate::chores::Done;
use crate::menus::Menu;
use crate::picker::{Pick, Picker};
use crate::widgets::{self, Look, Part};
use egui::{Id, Key, RichText};
use luna_core::i18n::{tr, trf};
use luna_core::{names, Entry};
use luna_integrations::archive::{self, Format};
use std::path::{Path, PathBuf};

pub struct PackWin {
    paths: Vec<PathBuf>,
    /// Dónde se deja: la carpeta que se ve.
    dir: PathBuf,
    /// Sin la extensión, que la pone el formato.
    name: String,
    format: Format,
    formats: Vec<(Format, String)>,
    focus: bool,
}

/// Para quién es cada formato.
fn about(f: Format) -> String {
    match f {
        Format::Zip => tr("El que se abre en cualquier equipo."),
        Format::TarGz => tr("El habitual en Linux."),
        Format::TarXz => tr("El que menos ocupa, pero tarda más."),
        Format::TarZst => tr("El más rápido; hace falta un programa reciente para abrirlo."),
        Format::SevenZ => tr("Ocupa poco; se abre con 7-Zip."),
    }
}

impl PackWin {
    /// El nombre que tendrá: si ya hay algo que se llama así, otro.
    fn file_name(&self) -> Result<String, String> {
        let ext = format!(".{}", self.format.extension());
        let name = self.name.trim();
        // Por si se ha escrito con la extensión.
        let cut = name.len().checked_sub(ext.len()).filter(|i| name.is_char_boundary(*i) && name[*i..].eq_ignore_ascii_case(&ext));
        let full = format!("{}{ext}", cut.map_or(name, |i| &name[..i]));
        if full == ext {
            return Err(tr("Falta el nombre."));
        }
        names::validate(&full).map_err(|b| b.message())?;
        Ok(names::unique_name(&self.dir, &full))
    }
}

impl LunaApp {
    /// «Comprimir…», con lo seleccionado.
    pub fn open_pack(&mut self) {
        let (Some(dir), paths) = (self.pane().loc.dir().map(|d| d.to_path_buf()), self.pane().selected_paths()) else { return };
        if paths.is_empty() {
            return;
        }
        let formats = archive::formats().into_iter().map(|f| (f, format!(".{}", f.extension()))).collect();
        self.open_dialog(Dialog::Pack(Box::new(PackWin { name: archive::suggested_name(&paths), paths, dir, format: Format::Zip, formats, focus: true })));
    }

    /// Pinta la ventana; devuelve si sigue abierta.
    pub fn pack_dialog(&mut self, ctx: &egui::Context, w: &mut PackWin) -> bool {
        let lk = self.look();
        let name = w.file_name();
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let (mut go, mut cancel) = (enter, false);
        let title = match w.paths.as_slice() {
            [one] => trf("Comprimir «%1»", &[&one.file_name().unwrap_or_default().to_string_lossy()]),
            many => trf("Comprimir %1 elementos", &[&many.len().to_string()]),
        };
        let shown = widgets::modal(ctx, "comprimir", &lk, 600.0, &title, |ui, part| match part {
            Part::Body => {
                label(ui, &lk, &tr("Nombre:"));
                let resp = widgets::field(ui, &lk, Id::unique("comprimir-nombre"), &mut w.name, "", 2000.0);
                if std::mem::take(&mut w.focus) || (enter && name.is_err()) {
                    resp.request_focus();
                }
                ui.add_space(2.0);
                label(ui, &lk, &tr("Formato:"));
                ui.horizontal_wrapped(|ui| widgets::choice(ui, &lk, &mut w.format, &w.formats));
                ui.label(RichText::new(about(w.format)).font(lk.font(1.0)).color(lk.muted));
                ui.add_space(2.0);
                let (text, color) = match &name {
                    Ok(n) => (trf("Se creará «%1» en esta carpeta.", &[n]), lk.fg),
                    Err(why) => (why.clone(), lk.pal.red),
                };
                ui.add(egui::Label::new(RichText::new(text).font(lk.font(1.0)).color(color)).wrap());
            }
            Part::Foot => {
                widgets::buttons_right(ui, |ui| {
                    cancel = widgets::outline_button(ui, &lk, &tr("Cancelar"), false).clicked();
                    go |= widgets::outline_button_if(ui, &lk, &tr("Comprimir"), true, name.is_ok()).clicked();
                });
            }
            Part::Head => {}
        });
        // El formato puede haber cambiado en este mismo fotograma.
        if let (true, Ok(name)) = (go, w.file_name()) {
            self.pack(std::mem::take(&mut w.paths), w.dir.join(name), w.format);
            return false;
        }
        !cancel && !shown.esc
    }

    fn pack(&mut self, paths: Vec<PathBuf>, dest: PathBuf, format: Format) {
        let name = dest.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.chore(trf("Comprimiendo «%1»…", &[&name]), move |t| match archive::compress(&paths, &dest, format, t) {
            Ok(left) => {
                let mut status = trf("Creado «%1»", &[&name]);
                if left > 0 {
                    status += &format!("  ·  {}", trf("%1 enlaces sin guardar", &[&left.to_string()]));
                }
                Done { status, created: vec![dest], ..Default::default() }
            }
            Err(why) => Done::failed(t, tr("Comprimir"), tr("Error al comprimir"), vec![why]),
        });
    }

    /// «Extraer en…»: la ventana para elegir la carpeta.
    pub fn pick_extract(&mut self, paths: Vec<PathBuf>) {
        let Some(first) = paths.first() else { return };
        // Se empieza en la del otro panel, si está dividida: es a donde se suele querer llevar.
        let t = self.tab();
        let other = (t.panes.len() > 1).then(|| &t.panes[1 - t.active]).and_then(|p| p.loc.dir());
        let dir = other.or_else(|| self.pane().loc.dir()).or_else(|| first.parent()).map(Path::to_path_buf);
        let dir = dir.unwrap_or_else(|| self.kf.home.clone());
        let waker = self.waker.clone();
        self.open_dialog(Dialog::Pick(Box::new(Picker::new(Pick::Extract(paths), dir, waker))));
    }

    /// Cada comprimido, en su propia carpeta: junto a él («Extraer aquí») o dentro de `into`.
    pub fn extract(&mut self, paths: Vec<PathBuf>, into: Option<PathBuf>) {
        let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let title = match paths.as_slice() {
            [] => return,
            [one] => trf("Extrayendo «%1»…", &[&name(one)]),
            many => trf("Extrayendo %1 comprimidos…", &[&many.len().to_string()]),
        };
        self.chore(title, move |t| {
            let (mut created, mut errors, mut skipped, mut replaced) = (Vec::new(), Vec::new(), 0, 0);
            for p in &paths {
                let done = match &into {
                    Some(dir) => archive::extract_into(p, dir, t),
                    None => archive::extract(p, t),
                };
                match done {
                    Ok(x) => {
                        skipped += x.skipped;
                        replaced += x.replaced;
                        created.push(x.path);
                    }
                    Err(_) if t.is_cancelled() => break,
                    Err(why) => errors.push(format!("{}: {why}", name(p))),
                }
            }
            // En otra carpeta, se dice cuál.
            let mut status = match (created.as_slice(), &into) {
                ([], _) => String::new(),
                ([one], None) => trf("Extraído en «%1»", &[&name(one)]),
                ([one], Some(_)) => trf("Extraído en «%1»", &[&one.to_string_lossy()]),
                (many, None) => trf("Extraídos %1 comprimidos", &[&many.len().to_string()]),
                (many, Some(d)) => trf("Extraídos %1 comprimidos en «%2»", &[&many.len().to_string(), &d.to_string_lossy()]),
            };
            if skipped > 0 {
                status += &format!("  ·  {}", trf("%1 enlaces sin extraer", &[&skipped.to_string()]));
            }
            if replaced > 0 {
                status += &format!("  ·  {}", trf("%1 enlaces sustituidos: los simbólicos requieren el modo de desarrollador", &[&replaced.to_string()]));
            }
            let mut d = Done::ok(status);
            if !errors.is_empty() || t.is_cancelled() {
                d = Done::failed(t, tr("Extraer"), tr("Error al extraer"), errors);
            }
            Done { created, ..d }
        });
    }
}

/// El nombre de un campo, encima de él.
fn label(ui: &mut egui::Ui, lk: &Look, text: &str) {
    ui.label(RichText::new(text).font(lk.font(1.0)).color(lk.fg));
}

/// Las entradas del menú: extraer lo que sea un comprimido, y comprimir.
pub fn items(m: &mut Menu, sel: &[&Entry], acts: &mut Vec<Action>) {
    let packed: Vec<PathBuf> = sel.iter().filter(|e| !e.is_dir && archive::is_archive(&e.path)).map(|e| e.path.clone()).collect();
    if !packed.is_empty() {
        if m.item(tr("Extraer aquí"), "") {
            acts.push(Action::Extract(packed.clone()));
        }
        if m.item(tr("Extraer en…"), "") {
            acts.push(Action::PickExtract(packed));
        }
    }
    if m.item(tr("Comprimir…"), "") {
        acts.push(Action::Pack);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys_tests::{Win, CTRL};
    use egui::Modifiers;

    /// Comprimir desde el menú, con otro formato y otro nombre, y extraerlo.
    #[test]
    fn ida_y_vuelta() {
        let mut w = Win::new(&["año nuevo.txt", "sub/", "sub/dentro.txt"]);
        w.menu("año nuevo.txt", &[]);
        assert!(!w.sees("Extraer aquí"));
        w.pick("Comprimir…");
        w.send(vec![]);
        // Con el nombre del archivo y el foco en él, Intro ya vale.
        assert!(w.sees("Se creará «año nuevo.zip» en esta carpeta."));
        w.press(Key::Enter, Modifiers::NONE);
        assert!(w.app.dialog.is_none());
        assert_eq!(w.finish(), "Creado «año nuevo.zip»");
        w.send(vec![]);
        assert_eq!(w.chosen(), ["año nuevo.zip"]);

        // Todo junto: se propone el nombre de la carpeta. Escrito con su extensión no la repite, y
        // si ya existe se llama de otra forma.
        w.press(Key::A, CTRL);
        w.app.apply(&w.ctx.clone(), Action::Pack);
        w.send(vec![]);
        assert!(w.sees("Comprimir 3 elementos") && w.sees("Se creará «carpeta.zip» en esta carpeta."));
        w.pick(".tar.gz");
        assert!(w.sees("Se creará «carpeta.tar.gz» en esta carpeta.") && w.sees("El habitual en Linux."));
        w.pick(".zip");
        for (typed, want) in [("año nuevo.ZIP", "Se creará «año nuevo (copia).zip» en esta carpeta."), ("", "Falta el nombre."), ("a/b", "")] {
            match &mut w.app.dialog {
                Some(Dialog::Pack(p)) => p.name = typed.into(),
                _ => panic!("no está la ventana"),
            }
            w.send(vec![]);
            assert!(want.is_empty() || w.sees(want), "«{typed}»: {:?}", w.send(vec![]));
        }
        // Con un nombre que no vale, ni Intro ni el botón hacen nada.
        w.press(Key::Enter, Modifiers::NONE);
        w.pick("Comprimir");
        assert!(w.app.dialog.is_some() && w.app.chores.is_empty());
        w.press(Key::Escape, Modifiers::NONE);
        assert!(w.app.dialog.is_none());

        w.menu("año nuevo.zip", &[]);
        w.pick("Extraer aquí");
        assert_eq!(w.finish(), "Extraído en «año nuevo»");
        w.send(vec![]);
        assert_eq!(w.chosen(), ["año nuevo"]);
        assert_eq!(std::fs::read_to_string(w.path("año nuevo").join("año nuevo.txt")).unwrap(), "prueba");
    }

    /// Lo que no es un comprimido lo dice y no deja nada a medias; lo demás se extrae.
    #[test]
    fn uno_estropeado() {
        let mut w = Win::new(&["a.txt", "roto.zip"]);
        archive::compress(&[w.path("a.txt")], &w.path("bueno.zip"), Format::Zip, &Default::default()).unwrap();
        let list = vec![w.path("bueno.zip"), w.path("roto.zip")];
        w.app.apply(&w.ctx.clone(), Action::Extract(list));
        assert_eq!(w.finish(), "Error al extraer");
        assert!(matches!(&w.app.dialog, Some(Dialog::Errors { title, items }) if title == "Extraer" && items.len() == 1 && items[0].starts_with("roto.zip: ")));
        assert!(w.path("bueno").is_dir() && !w.path("roto").exists());
    }

    /// «Extraer en…»: se elige la carpeta y lo extraído va ahí, en una suya que no pisa nada.
    #[test]
    fn en_otra_carpeta() {
        let mut w = Win::new(&["a.txt", "destino/", "destino/a/"]);
        archive::compress(&[w.path("a.txt")], &w.path("a.zip"), Format::Zip, &Default::default()).unwrap();
        w.app.apply(&w.ctx.clone(), Action::Refresh);
        w.until("el comprimido", |a| !a.pane().loading && a.pane().entries.iter().any(|e| e.display == "a.zip"));
        let ready = |w: &mut Win| {
            w.until("las carpetas", |a| matches!(&a.dialog, Some(Dialog::Pick(p)) if !p.loading()));
            w.send(vec![]);
            w.send(vec![]);
        };

        w.menu("a.zip", &[]);
        w.pick("Extraer en…");
        ready(&mut w);
        assert!(w.sees("Extraer «a.zip» en…"));
        // Cancelar no hace nada.
        w.press(Key::Escape, Modifiers::NONE);
        assert!(w.app.dialog.is_none() && w.app.chores.is_empty() && !w.path("a").exists());

        w.menu("a.zip", &[]);
        w.pick("Extraer en…");
        ready(&mut w);
        w.pick("destino");
        w.pick("Extraer aquí");
        let made = w.path("destino").join("a (copia)");
        assert_eq!(w.finish(), format!("Extraído en «{}»", made.display()));
        assert_eq!(std::fs::read_to_string(made.join("a.txt")).unwrap(), "prueba");
        assert!(!w.path("a").exists(), "no se ha extraído junto al comprimido");

        // En una que ya no está, se dice y no queda nada.
        w.app.apply(&w.ctx.clone(), Action::ExtractInto(vec![w.path("a.zip")], w.path("no está")));
        assert_eq!(w.finish(), "Error al extraer");
        assert!(matches!(&w.app.dialog, Some(Dialog::Errors { items, .. }) if items.len() == 1));
        assert!(!w.path("no está").exists());
    }

    /// Lo que pasa con los enlaces se dice en la barra de estado.
    #[test]
    #[cfg(windows)]
    fn los_enlaces_se_cuentan() {
        let mut w = Win::new(&["sub/", "sub/datos/", "sub/datos/a.txt", "ajena/"]);
        luna_platform::junction(&w.path("sub").join("datos"), &w.path("sub").join("atajo")).unwrap();
        luna_platform::junction(&w.path("ajena"), &w.path("sub").join("fuera")).unwrap();
        w.app.pack(vec![w.path("sub")], w.path("sub.zip"), Format::Zip);
        assert_eq!(w.finish(), "Creado «sub.zip»  ·  1 enlaces sin guardar");
        w.app.apply(&w.ctx.clone(), Action::Extract(vec![w.path("sub.zip")]));
        let status = w.finish();
        // Sin permiso para enlaces simbólicos sale una unión, y se avisa.
        assert!(status.starts_with("Extraído en «sub (copia)»"), "{status}");
        assert!(w.path("sub (copia)").join(r"sub\atajo\a.txt").exists() && !w.path("sub (copia)").join(r"sub\fuera").exists());
    }
}
