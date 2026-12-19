//! «Imagen ▸»: girar, reducir y convertir (MNU-32, PAN-93 y PAN-94).

use crate::app::{Action, LunaApp};
use crate::chores::Done;
use crate::menus::Menu;
use luna_core::i18n::{tr, trf};
use luna_core::Entry;
use luna_integrations::images::{self, Edit, Kind};
use std::path::PathBuf;

/// El submenú, si todo lo seleccionado son imágenes (las de trazos, como los SVG, no valen).
pub fn menu(m: &mut Menu, sel: &[&Entry], acts: &mut Vec<Action>) {
    if !sel.iter().all(|e| !e.is_dir && e.mime.starts_with("image/") && !e.mime.starts_with("image/svg")) {
        return;
    }
    let paths: Vec<PathBuf> = sel.iter().map(|e| e.path.clone()).collect();
    let many = if paths.len() == 1 { String::new() } else { format!(" ({})", paths.len()) };
    let mut picked = None;
    m.sub(tr("Imagen"), |m| {
        for (right, label) in [(true, tr("Girar a la derecha")), (false, tr("Girar a la izquierda"))] {
            if m.item(format!("{label}{many}"), "") {
                picked = Some(Edit::Rotate { right });
            }
        }
        m.sep();
        m.sub(tr("Reducir tamaño (copia)"), |m| {
            for (what, label) in [(Edit::Fit(3840), tr("Máximo 3840 px (4K)")), (Edit::Fit(1920), tr("Máximo 1920 px")), (Edit::Fit(1280), tr("Máximo 1280 px")), (Edit::Half, tr("La mitad (50 %)"))] {
                if m.item(label, "") {
                    picked = Some(what);
                }
            }
        });
        m.sub(tr("Convertir a (copia)"), |m| {
            for kind in Kind::ALL {
                // Las que ya son de ese formato se saltan.
                if m.item_if(!paths.iter().all(|p| kind.is(p)), kind.extension().to_uppercase(), "") {
                    picked = Some(Edit::Convert(kind));
                }
            }
        });
    });
    acts.extend(picked.map(|what| Action::Images(what, paths)));
}

impl LunaApp {
    pub fn edit_images(&mut self, what: Edit, paths: Vec<PathBuf>) {
        let title = match what {
            Edit::Rotate { .. } => tr("Girando imágenes…"),
            Edit::Fit(_) | Edit::Half => tr("Reduciendo imágenes…"),
            Edit::Convert(_) => tr("Convirtiendo imágenes…"),
        };
        self.chore(title, move |t| {
            let out = images::edit(&paths, what, t);
            let n = out.done.to_string();
            let mut status = match (what, out.done) {
                (_, 0) => String::new(),
                (Edit::Rotate { .. }, 1) => tr("Imagen girada"),
                (Edit::Rotate { .. }, _) => trf("%1 imágenes giradas", &[&n]),
                (Edit::Fit(_) | Edit::Half, 1) => tr("Copia reducida creada"),
                (Edit::Fit(_) | Edit::Half, _) => trf("%1 copias reducidas creadas", &[&n]),
                (Edit::Convert(k), 1) => trf("Imagen convertida a %1", &[&k.extension().to_uppercase()]),
                (Edit::Convert(k), _) => trf("%1 imágenes convertidas a %2", &[&n, &k.extension().to_uppercase()]),
            };
            if out.errors.is_empty() && !t.is_cancelled() {
                return Done { status, created: out.created, ..Default::default() };
            }
            status = match out.done {
                0 => tr("No se ha podido con la imagen"),
                _ => trf("%1 (%2 con errores)", &[&status, &out.errors.len().to_string()]),
            };
            Done { created: out.created, ..Done::failed(t, tr("Imagen"), status, out.errors) }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Dialog;
    use crate::keys_tests::Win;
    use image::{ImageReader, Rgb, RgbImage};

    fn size(p: &std::path::Path) -> (u32, u32) {
        ImageReader::open(p).unwrap().into_dimensions().unwrap()
    }

    #[test]
    fn del_menu() {
        let mut w = Win::new(&["a.txt", "dibujo.svg", "mal.jpg", "sub/"]);
        RgbImage::from_pixel(2000, 1000, Rgb([9, 99, 199])).save(w.path("foto.png")).unwrap();
        w.app.apply(&w.ctx.clone(), Action::Refresh);
        w.finish();
        for not in ["a.txt", "dibujo.svg", "sub"] {
            w.menu(not, &[]);
            assert!(!w.sees("Imagen"), "{not}");
            w.press(egui::Key::Escape, egui::Modifiers::NONE);
        }
        w.menu("foto.png", &["Imagen"]);
        w.pick("Girar a la derecha");
        assert_eq!(w.finish(), "Imagen girada");
        assert_eq!(size(&w.path("foto.png")), (1000, 2000));

        w.menu("foto.png", &["Imagen", "Reducir tamaño (copia)"]);
        w.pick("Máximo 1280 px");
        assert_eq!(w.finish(), "Copia reducida creada");
        w.send(vec![]);
        assert_eq!(w.chosen(), ["foto (1280 px).png"]);
        assert_eq!(size(&w.path("foto (1280 px).png")), (640, 1280));

        // A PNG no, que ya lo es.
        w.menu("foto.png", &["Imagen", "Convertir a (copia)"]);
        w.pick("PNG");
        assert!(w.app.chores.is_empty() && w.sees("WEBP"));
        w.pick("JPG");
        assert_eq!(w.finish(), "Imagen convertida a JPG");
        assert_eq!(size(&w.path("foto.jpg")), (1000, 2000));

        // Varias: lo que falla se cuenta, y lo demás se hace.
        let list = ["foto.png", "foto.jpg", "mal.jpg"].map(|n| w.path(n)).to_vec();
        w.app.apply(&w.ctx.clone(), Action::Images(Edit::Rotate { right: false }, list));
        assert_eq!(w.finish(), "2 imágenes giradas (1 con errores)");
        assert!(matches!(&w.app.dialog, Some(Dialog::Errors { title, items }) if title == "Imagen" && items.len() == 1 && items[0].starts_with("mal.jpg: ")));
        assert_eq!((size(&w.path("foto.png")), std::fs::read_to_string(w.path("mal.jpg")).unwrap().as_str()), ((2000, 1000), "prueba"));
    }
}
