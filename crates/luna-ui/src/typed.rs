//! Teclear en una carpeta lleva al archivo que se llama así (PAN-61): se elige y se enseña, sin
//! esconder los demás ni pasar por el panel «Buscar». Lo que se va tecleando se ve en una esquina
//! mientras vale; si nada se llama así, en rojo.

use crate::app::LunaApp;
use crate::lineicons::{self, Icon};
use crate::pane::{Pane, Start};
use crate::views::elide_middle;
use crate::widgets::{line, text_w};
use egui::{pos2, vec2, Event, Key, Rect, Stroke, StrokeKind, Ui};
use luna_core::collate::fold;
use luna_core::i18n::tr;
use luna_core::places::path_key;
use std::time::Duration;

/// Segundos que vale lo tecleado desde la última tecla. Mientras, se ve.
const LIFE: f64 = 3.0;
/// Segundos sin teclear tras los que lo siguiente puede ser ya otro nombre: lo es si, junto con lo
/// de antes, no lleva a ninguno.
const PAUSE: f64 = 1.0;
/// Lo que separa el letrero de los bordes.
const GAP: f32 = 14.0;

/// Lo tecleado en un panel.
#[derive(Default)]
pub struct Typed {
    text: String,
    /// Cuándo fue la última tecla (segundos).
    at: f64,
    /// Dónde empieza lo de después de cada pausa.
    pauses: Vec<usize>,
    /// Nada se llama así.
    missed: bool,
    /// Se está borrando con Retroceso.
    erasing: bool,
    /// Dónde se ha pintado el elegido, si no es de la primera columna (los de esa, en `drawn`).
    pub over: Option<Rect>,
}

impl Typed {
    pub fn clear(&mut self) {
        *self = Typed::default();
    }

    /// ¿No ha llevado a ninguno?
    pub fn missed(&self) -> bool {
        self.missed
    }

    /// Los segundos que le quedan.
    fn left(&self, now: f64) -> f64 {
        if self.text.is_empty() { 0.0 } else { self.at + LIFE - now }
    }
}

/// Cómo casa un nombre con lo tecleado, de mejor a peor.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Fit {
    /// Se llama así.
    Whole,
    /// Así, y la extensión.
    Stem,
    /// Empieza así.
    Start,
    /// Así empieza otra de sus palabras.
    Word,
    /// Lo lleva dentro.
    Inside,
}

impl Fit {
    /// Los dos, ya sin mayúsculas ni tildes.
    fn of(name: &str, want: &str) -> Option<Fit> {
        if let Some(rest) = name.strip_prefix(want) {
            let ext = rest.strip_prefix('.').is_some_and(|e| !e.is_empty() && !e.contains(['.', ' ']));
            return Some(if rest.is_empty() { Fit::Whole } else if ext { Fit::Stem } else { Fit::Start });
        }
        let mut inside = name.match_indices(want).peekable();
        inside.peek()?;
        let word = inside.any(|(at, _)| !name[..at].ends_with(char::is_alphanumeric));
        Some(if word { Fit::Word } else { Fit::Inside })
    }
}

impl Pane {
    /// La columna en la que está el de las flechas (fuera de la vista Columnas, la única) y su fila.
    fn here(&self) -> (usize, Option<usize>) {
        self.current_at().map_or((0, None), |(level, pos)| (level, Some(pos)))
    }

    fn fit(&self, level: usize, pos: usize, want: &str) -> Option<Fit> {
        Fit::of(&fold(&self.level_row(level, pos).display), want)
    }

    /// El que mejor casa con `want` en esa columna, mirando desde la fila `from`: entre los que
    /// casan igual, el primero. Los que casan peor que `most` no valen, y mejor que `least` no
    /// tiene premio.
    fn best(&self, want: &str, level: usize, from: usize, least: Fit, most: Fit) -> Option<usize> {
        let n = self.level_rows(level);
        let fits = (0..n).map(|i| (from + i) % n).filter_map(|pos| Some((self.fit(level, pos, want)?, pos)));
        fits.filter(|(fit, _)| *fit <= most).min_by_key(|(fit, _)| (*fit).max(least)).map(|(_, pos)| pos)
    }

    /// El que se llama `want`. Una letra sola busca a partir del siguiente (`on`), y repetirla va
    /// pasando por los que empiezan por ella; con más, el actual también vale.
    fn named(&self, want: &str, most: Fit, on: bool) -> Option<(usize, usize)> {
        let (level, at) = self.here();
        let (at, next) = (at.unwrap_or(0), at.map_or(0, |pos| pos + on as usize));
        let first = want.chars().next()?.to_string();
        let again = want.len() > first.len() && want.replace(&first, "").is_empty();
        let pos = if again {
            // Salvo que alguno empiece así de verdad: «11.jpg».
            let whole = self.best(want, level, at, Fit::Whole, Fit::Start);
            whole.or_else(|| self.best(&first, level, next, Fit::Start, most))
        } else {
            self.best(want, level, if want == first { next } else { at }, Fit::Whole, most)
        };
        Some((level, pos?))
    }

    /// Va al que se llama como lo tecleado. Si no hay ninguno, se queda donde está.
    pub(crate) fn go_to_typed(&mut self, on: bool) {
        let t = &self.typed;
        let mut hit = self.named(&fold(&t.text), Fit::Inside, on);
        if hit.is_none() {
            // Quizá lo de después de una pausa era ya otro nombre: el más largo que lleve a alguno.
            let other = t.pauses.iter().find_map(|from| {
                let rest = t.text[*from..].trim_start();
                Some((t.text.len() - rest.len(), self.named(&fold(rest), Fit::Word, on)?))
            });
            if let Some((cut, found)) = other {
                hit = Some(found);
                self.typed.text.drain(..cut);
                self.typed.pauses.retain_mut(|from| {
                    *from = from.saturating_sub(cut);
                    *from > 0
                });
            }
        }
        self.typed.missed = hit.is_none();
        let Some((level, pos)) = hit else { return };
        self.select_only(path_key(&self.level_row(level, pos).path));
        self.scroll_to_current = true;
        if level == 0 {
            // Si no se ve, a la mitad de la lista y no al borde.
            self.start.get_or_insert(Start::At(self.offset));
        }
    }

    /// Añade `text` a lo tecleado. `now`: segundos.
    fn type_on(&mut self, text: &str, now: f64) {
        let t = &mut self.typed;
        // Un espacio solo cuenta dentro de un nombre ya empezado.
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        let text = if t.text.is_empty() { text.trim_start() } else { &text };
        if text.is_empty() {
            return;
        }
        if now - t.at > PAUSE && !t.text.is_empty() {
            t.pauses.push(t.text.len());
        }
        t.text.push_str(text);
        (t.at, t.erasing) = (now, false);
        self.go_to_typed(true);
    }

    /// Retroceso quita la última letra. Si no hay nada tecleado, no es para esto.
    fn type_back(&mut self, repeat: bool, now: f64) -> bool {
        let t = &mut self.typed;
        if t.text.pop().is_none() {
            // Dejarlo pulsado borra lo tecleado; no sigue subiendo de carpeta.
            t.erasing &= repeat;
            return t.erasing;
        }
        t.pauses.retain(|from| *from < t.text.len());
        (t.at, t.erasing, t.missed) = (now, true, false);
        if !t.text.is_empty() {
            self.go_to_typed(false);
        }
        true
    }

    /// ¿Todavía no se sabe lo que hay en la carpeta?
    fn unread(&self) -> bool {
        self.loading && self.entries.is_empty()
    }

    /// ¿El espacio es del nombre que se teclea? Lo es si alguno sigue así, o si ya no había ninguno;
    /// si no, es el de la vista previa. También lo es el que llega tras una pausa, salvo que se
    /// venga tecleando despacio.
    fn space_goes_on(&self, now: f64) -> bool {
        let t = &self.typed;
        if t.text.is_empty() || now - t.at > PAUSE && t.pauses.is_empty() {
            return false;
        }
        let want = fold(&format!("{} ", t.text));
        let (level, at) = self.here();
        t.missed
            || at.is_some_and(|pos| self.fit(level, pos, &want).is_some())
            || (0..self.level_rows(level)).any(|pos| self.fit(level, pos, &want).is_some_and(|fit| fit <= Fit::Start))
    }
}

impl LunaApp {
    /// Lo que se teclea en la lista. Las letras llevan al que se llama así; Retroceso quita la
    /// última, y Esc o pulsar en cualquier sitio lo dan por acabado. Dice si ha habido letras.
    pub(crate) fn name_keys(&mut self, ctx: &egui::Context) -> bool {
        let p = self.pane_mut();
        let mut any = false;
        ctx.input_mut(|i| {
            let (now, plain) = (i.time, !i.modifiers.ctrl && !i.modifiers.alt);
            if i.pointer.any_pressed() {
                p.typed.clear();
            } else if p.unread() {
                // Mientras se lee la carpeta, espera.
                p.typed.at = now;
            } else if !p.typed.text.is_empty() && p.typed.left(now) <= 0.0 {
                p.typed.clear();
            }
            i.events.retain(|e| match e {
                Event::Key { key: Key::Escape, pressed: true, .. } => {
                    p.typed.clear();
                    true
                }
                Event::Key { key: Key::Backspace, pressed: true, repeat, modifiers, .. } if modifiers.is_none() => !p.type_back(*repeat, now),
                Event::Key { key: Key::Space, pressed: true, .. } if plain && p.space_goes_on(now) => {
                    p.type_on(" ", now);
                    false
                }
                // El espacio ya ha llegado como tecla.
                Event::Text(text) if plain && text != " " => {
                    p.type_on(text, now);
                    any = true;
                    true
                }
                _ => true,
            });
        });
        any
    }

    /// Lo tecleado, en la esquina de abajo; en la de arriba, si ahí tapa al elegido.
    pub(crate) fn draw_typed(&self, ui: &Ui, p: &Pane) {
        let left = p.typed.left(ui.input(|i| i.time));
        if left <= 0.0 {
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_secs_f64(left));
        let lk = self.look();
        let missed = p.typed.missed && !p.unread();
        let why = if missed { tr("Nada se llama así") } else { String::new() };
        let (color, edge) = if missed { (lk.pal.red, lk.pal.red) } else { (lk.fg, lk.accent) };
        let (font, small, h) = (lk.font(1.0), lk.font(0.92), lk.bh());
        // La lupa, lo tecleado con su cursor y, si no hay ninguno, por qué no se mueve.
        let ends = h + (lk.size * 0.9).round();
        let room = (p.area.width() - 2.0 * GAP - ends).max(0.0);
        let why_w = text_w(ui, &why, small.clone());
        let text = elide_middle(ui, &p.typed.text, &font, room);
        let wide = text_w(ui, &text, font.clone());
        let apart = (lk.size * 0.9).round();
        let tells = missed && wide + apart + why_w <= room;
        let w = ends + wide + if tells { apart + why_w } else { 0.0 };
        let at = |y: f32| Rect::from_min_size(pos2(p.area.right() - GAP - w, y), vec2(w, h));
        let below = at(p.area.bottom() - GAP - h);
        let current = p.current_pos();
        let mut chosen = p.drawn.iter().filter(|(pos, _)| Some(*pos) == current).map(|(_, r)| *r).chain(p.typed.over);
        let hides = chosen.any(|r| r.intersects(below));
        let r = if hides { at(p.area.top() + GAP) } else { below };
        crate::spots::mark("tecleado", r);
        let painter = ui.painter();
        painter.rect(r, lk.rad(h), lk.surface, Stroke::new(1.0, edge), StrokeKind::Inside);
        lineicons::draw(painter, pos2(r.left() + h * 0.5, r.center().y), h * 0.46, Icon::Search, lk.muted);
        let x = r.left() + h * 0.92;
        line(painter, pos2(x, r.center().y), wide + 1.0, &text, font, color);
        let end = x + wide + 1.5;
        painter.vline(end, r.center().y - h * 0.26..=r.center().y + h * 0.26, Stroke::new(1.0, edge));
        if tells {
            line(painter, pos2(end + apart, r.center().y), why_w + 1.0, &why, small, lk.muted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Action, Dialog};
    use crate::keys_tests::{Win, CTRL};
    use crate::spots;
    use egui::Modifiers;

    const NO: Modifiers = Modifiers::NONE;

    /// Teclea con esos segundos entre letra y letra.
    fn slowly(w: &mut Win, text: &str, wait: f64) {
        for c in text.chars() {
            w.write(&c.to_string());
            w.wait(wait);
        }
    }

    /// Lo que mide el letrero, si se ve.
    fn label(w: &mut Win) -> Option<Rect> {
        w.send(vec![]);
        spots::all("tecleado").pop()
    }

    #[test]
    fn como_casa_un_nombre() {
        let fits = [
            ("informe", Some(Fit::Whole)),
            ("informe.txt", Some(Fit::Stem)),
            ("informe 2.txt", Some(Fit::Start)),
            ("informe.v2.txt", Some(Fit::Start)),
            ("informes.txt", Some(Fit::Start)),
            ("2026-informe.txt", Some(Fit::Word)),
            ("miinforme de informes.txt", Some(Fit::Word)),
            ("miinforme.txt", Some(Fit::Inside)),
            ("inform.txt", None),
        ];
        for (name, fit) in fits {
            assert_eq!(Fit::of(name, "informe"), fit, "{name}");
        }
    }

    #[test]
    fn despacio_tambien_vale() {
        let mut w = Win::new(&["entrada.txt", "indice.txt", "informe.txt", "inventario.txt", "manual.txt", "receta.txt", "vacaciones.txt"]);
        slowly(&mut w, "inv", 1.5);
        assert_eq!(w.chosen(), ["inventario.txt"]);
        // Tras una pausa, lo que junto con lo de antes no lleva a ninguno es otro nombre.
        w.write("man");
        assert_eq!(w.chosen(), ["manual.txt"]);
        assert!(w.sees("man"));
        // También si empieza como seguía el anterior: de corrido o despacio.
        for wait in [0.0, 1.5] {
            w.pause();
            w.write("inv");
            w.wait(1.5);
            slowly(&mut w, "ent", wait);
            assert_eq!(w.chosen(), ["inventario.txt"]);
            slowly(&mut w, "ra", wait);
            assert_eq!(w.chosen(), ["entrada.txt"]);
            assert!(w.sees("entra"));
        }
        // Pero sin pausa es una errata: no se mueve, y lo dice.
        w.pause();
        w.write("invm");
        assert_eq!(w.chosen(), ["inventario.txt"]);
        assert!(w.sees("invm") && w.sees("Nada se llama así"));
    }

    #[test]
    fn con_una_parte_del_nombre() {
        let mut w = Win::new(&["2026-factura agua.txt", "2026-factura luz.txt", "abeja.txt", "informe 2.txt", "informe.txt", "otro informe.txt"]);
        w.write("agua");
        assert_eq!(w.chosen(), ["2026-factura agua.txt"]);
        w.pause();
        w.write("Factura L");
        assert_eq!(w.chosen(), ["2026-factura luz.txt"]);
        // Antes que ninguno, el que se llama justo así, aunque lo elegido también case.
        w.pause();
        w.write("informe 2");
        assert_eq!(w.chosen(), ["informe 2.txt"]);
        w.pause();
        w.write("informe");
        assert_eq!(w.chosen(), ["informe.txt"]);
    }

    /// Repetir una letra va pasando, pero un número puede llamarse así.
    #[test]
    fn numeros_repetidos() {
        let mut w = Win::new(&["1.jpg", "2.jpg", "10.jpg", "11.jpg", "110.jpg", "22.jpg"]);
        for name in ["11", "22", "110", "10", "1"] {
            w.write(name);
            assert_eq!(w.chosen(), [format!("{name}.jpg")]);
            w.pause();
        }
    }

    #[test]
    fn retroceso_quita_la_ultima_letra() {
        let mut w = Win::new(&["informe.txt", "inventario.txt", "notas.txt"]);
        let here = w.app.pane().loc.clone();
        w.write("inxx");
        assert!(w.sees("Nada se llama así"));
        w.press(Key::Backspace, NO);
        w.press(Key::Backspace, NO);
        assert!(w.sees("in") && !w.sees("Nada se llama así"));
        assert_eq!(w.chosen(), ["informe.txt"]);
        w.write("v");
        assert_eq!(w.chosen(), ["inventario.txt"]);
        // Al quitar letras, lo elegido sigue si aún vale.
        w.press(Key::Backspace, NO);
        w.press(Key::Backspace, NO);
        assert_eq!(w.chosen(), ["inventario.txt"]);

        // Dejarlo pulsado lo borra, pero no sigue subiendo de carpeta.
        w.write("nv");
        let key = |pressed| Event::Key { key: Key::Backspace, physical_key: None, pressed, repeat: false, modifiers: NO };
        for _ in 0..10 {
            w.send(vec![key(true)]);
        }
        w.send(vec![key(false)]);
        assert_eq!((label(&mut w), &w.app.pane().loc), (None, &here));
        // Sin nada tecleado, y cuando ya no vale, es la carpeta superior.
        w.press(Key::Backspace, NO);
        assert_ne!(w.app.pane().loc, here);
        w.app.apply(&w.ctx.clone(), Action::Back);
        w.finish();
        w.write("inv");
        w.pause();
        w.press(Key::Backspace, NO);
        assert_ne!(w.app.pane().loc, here);
    }

    #[test]
    fn lo_tecleado_se_ve_mientras_vale() {
        let mut w = Win::new(&["informe.txt", "inventario.txt", "notas.txt"]);
        assert_eq!(label(&mut w), None);
        w.write("Inv");
        assert!(label(&mut w).is_some() && w.sees("Inv"));
        w.wait(2.5);
        assert!(w.sees("Inv") && w.repaint_in <= Duration::from_secs(1), "{:?}", w.repaint_in);
        w.wait(0.6);
        assert_eq!((label(&mut w), w.chosen()), (None, vec!["inventario.txt".to_string()]));

        // Esc, pulsar en otro sitio, las flechas y cualquier orden lo dan por acabado.
        w.write("inv");
        w.press(Key::Escape, NO);
        assert_eq!((label(&mut w), w.chosen()), (None, vec!["inventario.txt".to_string()]));
        w.write("inv");
        w.click(pos2(900.0, 500.0));
        assert_eq!(label(&mut w), None);
        w.write("inf");
        w.press(Key::ArrowRight, NO);
        assert_eq!((label(&mut w), w.chosen()), (None, vec!["inventario.txt".to_string()]));
        w.write("n");
        assert_eq!(w.chosen(), ["notas.txt"]);
        w.press(Key::C, CTRL);
        assert_eq!(label(&mut w), None);
        w.write("inv");
        w.press(Key::F2, NO);
        assert!(w.app.pane().rename.is_some() && label(&mut w).is_none());
        // Y en un campo, lo escrito es suyo.
        w.write("ado");
        assert_eq!((label(&mut w), w.app.pane().rename.as_ref().map(|r| r.text.as_str())), (None, Some("ado.txt")));
    }

    /// El espacio es del nombre si alguno sigue así; si no, abre la vista previa.
    #[test]
    fn el_espacio_de_un_nombre() {
        let open = |w: &Win| matches!(w.app.dialog, Some(Dialog::Preview(_)));
        let mut w = Win::new(&["2026-agua mineral.txt", "agua.txt", "mis fotos/", "mis notas.txt"]);
        w.write("mis n");
        assert_eq!((w.chosen(), open(&w)), (vec!["mis notas.txt".to_string()], false));
        // El que lleva «agua » dentro no es el elegido ni empieza así.
        w.pause();
        w.write("agua ");
        assert_eq!((w.chosen(), open(&w)), (vec!["agua.txt".to_string()], true));
        w.press(Key::Escape, NO);
        // Si ya no había ninguno, sigue siendo de lo que se escribe.
        w.pause();
        w.write("mis zetas de ayer");
        assert_eq!((w.chosen(), open(&w)), (vec!["mis notas.txt".to_string()], false));
        assert!(w.sees("mis zetas de ayer") && w.sees("Nada se llama así"));
        // Tecleando despacio, el espacio también llega despacio.
        w.pause();
        slowly(&mut w, "mis n", 1.5);
        assert_eq!((w.chosen(), open(&w)), (vec!["mis notas.txt".to_string()], false));
        // Pero quien se para a mirar lo que ha encontrado quiere verlo.
        w.pause();
        w.write("mis");
        w.wait(1.5);
        w.write(" ");
        assert_eq!((w.chosen(), open(&w)), (vec!["mis fotos".to_string()], true));
    }

    /// Lo que no se veía queda a la vista y el letrero no lo tapa, en ninguna vista.
    #[test]
    fn te_lleva_hasta_el() {
        let files: Vec<String> = (0..400).map(|n| format!("archivo {n:03}.txt")).collect();
        let mut w = Win::new(&files.iter().map(|f| f.as_str()).collect::<Vec<_>>());
        for mode in [0, 1, 2, 3, 4, 5] {
            w.app.apply(&w.ctx.clone(), Action::SetView(mode));
            for name in ["archivo 399", "archivo 200", "archivo 000", "archivo 013", "archivo 211", "399", "387"] {
                w.pause();
                w.write(name);
                let label = label(&mut w).unwrap();
                let p = w.app.pane();
                let pos = p.current_pos().unwrap();
                let r = p.drawn.iter().find(|(i, _)| *i == pos).unwrap_or_else(|| panic!("vista {mode}: no se ve {name}")).1;
                assert!(w.chosen()[0].contains(name), "vista {mode}: {:?}", w.chosen());
                assert!(p.area.expand(1.0).contains_rect(r), "vista {mode}, {name}: {r:?} en {:?}", p.area);
                assert!(!label.intersects(r), "vista {mode}, {name}: el letrero lo tapa");
                assert!(p.area.contains_rect(label), "vista {mode}: {label:?}");
            }
        }
    }

    /// En la vista Columnas, en la columna en la que se está.
    #[test]
    fn en_cada_columna() {
        let mut w = Win::new(&["mapa.txt", "viajes/", "viajes/billetes.txt", "viajes/hoteles.txt", "viajes/mapa de Roma.txt", "zeta.txt"]);
        w.app.apply(&w.ctx.clone(), Action::SetView(5));
        w.write("via");
        assert_eq!(w.chosen(), ["viajes"]);
        w.pause();
        w.pick("viajes");
        w.wait_for("hoteles.txt");
        w.write("map");
        assert_eq!(w.app.pane().selected_paths(), [w.path("mapa.txt")]);
        w.pause();
        w.pick("viajes");
        w.wait_for("hoteles.txt");
        w.pick("hoteles.txt");
        w.write("map");
        assert_eq!(w.app.pane().selected_paths(), [w.path("viajes").join("mapa de Roma.txt")]);
        // Al dejar esa vista ya no se busca en ella.
        w.pause();
        w.app.apply(&w.ctx.clone(), Action::SetView(2));
        w.write("zet");
        assert_eq!(w.chosen(), ["zeta.txt"]);
    }

    /// También se ve lo elegido, y el letrero no lo tapa, en una columna del final.
    #[test]
    fn en_la_ultima_columna() {
        let mut files: Vec<String> = ["a/", "a/b/", "a/b/c/"].map(String::from).to_vec();
        files.extend((0..200).map(|n| format!("a/b/c/{n:03}.txt")));
        let mut w = Win::new(&files.iter().map(|f| f.as_str()).collect::<Vec<_>>());
        w.app.apply(&w.ctx.clone(), Action::SetView(5));
        for (folder, inside) in [("a", "b"), ("b", "c"), ("c", "000.txt")] {
            w.pause();
            w.wait_for(folder);
            w.pick(folder);
            w.wait_for(inside);
        }
        w.pause();
        w.pick("000.txt");
        let mut above = 0;
        for name in ["199", "100", "198", "000", "018", "019", "020", "021", "022", "023", "199"] {
            w.pause();
            w.write(name);
            for _ in 0..40 {
                w.send(vec![]);
            }
            let label = label(&mut w).unwrap();
            let p = w.app.pane();
            let r = p.typed.over.unwrap_or_else(|| panic!("no se ve {name}"));
            assert_eq!(p.selected_paths(), [w.path("a/b/c").join(format!("{name}.txt"))]);
            assert!(r.top() >= p.area.top() - 1.0 && r.bottom() <= p.area.bottom() + 1.0, "{name}: {r:?} en {:?}", p.area);
            assert!(r.right() > p.area.right() - 40.0 && !label.intersects(r), "{name}: {r:?} y {label:?}");
            // El que no se veía queda en medio, con los de alrededor.
            assert!(name != "100" || (r.center().y - p.area.center().y).abs() < 2.0 * r.height(), "{r:?} en {:?}", p.area);
            above += (label.center().y < p.area.center().y) as usize;
        }
        assert!(above > 0, "ninguno quedaba debajo del letrero");
    }

    /// Lo tecleado antes de que se lea la carpeta espera a que llegue.
    #[test]
    fn mientras_se_lee_la_carpeta() {
        let mut w = Win::new(&["informe.txt", "mis notas.txt"]);
        let p = w.app.pane_mut();
        (p.loading, p.dirty) = (true, true);
        p.entries.clear();
        slowly(&mut w, "mis n", 2.0);
        w.wait(8.0);
        assert!(w.chosen().is_empty() && w.sees("mis n") && !w.sees("Nada se llama así"));
        w.app.apply(&w.ctx.clone(), Action::Refresh);
        w.until("el listado", |a| !a.pane().loading && !a.pane().dirty);
        assert_eq!(w.chosen(), ["mis notas.txt"]);
        // Lo que ya no vale no se mueve si aparece luego uno que se llama así.
        w.write("xx");
        assert!(w.sees("Nada se llama así"));
        w.pause();
        std::fs::write(w.path("mis nxx.txt"), "").unwrap();
        w.app.apply(&w.ctx.clone(), Action::Refresh);
        w.until("el nuevo", |a| !a.pane().loading && a.pane().visible.len() == 3);
        assert_eq!(w.chosen(), ["mis notas.txt"]);
    }

    /// Intro abre lo encontrado, y dentro se empieza otro nombre, aunque aún no se haya leído.
    #[test]
    fn intro_lo_abre_y_se_sigue_dentro() {
        for wait in [true, false] {
            let mut w = Win::new(&["mapa.txt", "viajes/", "viajes/billetes.txt", "viajes/mapa de Roma.txt"]);
            w.write("via");
            w.press(Key::Enter, NO);
            if wait {
                w.finish();
                assert_eq!(label(&mut w), None);
            }
            w.write("map");
            w.finish();
            assert!(w.app.pane().loc.dir().unwrap().ends_with("viajes"));
            assert_eq!(w.chosen(), ["mapa de Roma.txt"], "esperando: {wait}");
            assert!(w.sees("map"));
        }
    }

    /// Después de usar el buscador se sigue pudiendo ir a un archivo de la carpeta.
    #[test]
    fn desde_los_resultados_del_buscador() {
        let mut w = Win::new(&["sub/", "sub/notas.txt", "sub/otra.txt", "sub/plano.txt"]);
        w.press(Key::F, CTRL);
        w.write("notas");
        w.until("lo encontrado", |a| !a.search.running && !a.search.results.is_empty());
        w.pick("notas.txt");
        w.finish();
        assert!(w.app.pane().loc.dir().unwrap().ends_with("sub") && w.app.search.has_keys());
        w.write("pla");
        assert_eq!(w.chosen(), ["plano.txt"]);
        assert_eq!((w.app.search.has_keys(), w.app.search.query.as_str()), (false, "notas"));
        // Y las demás teclas van ya a la lista.
        w.press(Key::ArrowLeft, NO);
        assert_eq!(w.chosen(), ["otra.txt"]);
    }
}
