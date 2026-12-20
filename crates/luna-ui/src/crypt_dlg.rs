//! Cifrar y descifrar con GnuPG (GPG). Las contraseñas las pide GnuPG en su propia ventana: por
//! Luna no pasan.

use crate::app::{Action, Dialog, LunaApp};
use crate::chores::{Done, Load};
use crate::widgets::{self, line, Button, Flow, Look, Part};
use egui::{pos2, vec2, Id, Key as K, Modifiers, Rect, RichText, Sense, Ui};
use luna_core::bg::{Task, Waker};
use luna_core::i18n::{tr, trf};
use luna_core::names;
use luna_integrations::gpg::{self, Key, Mode, Outcome};
use std::collections::HashSet;
use std::path::PathBuf;

/// «Comprimir y cifrar» (GPG-12).
pub struct CryptWin {
    paths: Vec<PathBuf>,
    name: String,
    /// Para unas personas, y no con una contraseña.
    people: bool,
    keys: Vec<Key>,
    error: Option<String>,
    load: Option<Load<Result<Vec<Key>, String>>>,
    /// A quién se le cifra (sus huellas), y si ya se han marcado las propias.
    marked: HashSet<String>,
    seen: bool,
    /// Con qué clave propia se firma.
    sign: Option<String>,
    sel: Option<usize>,
    focus: bool,
    warn: Option<String>,
}

/// «Crear mi par de claves» (GPG-31).
pub struct NewKeyWin {
    name: String,
    email: String,
    focus: bool,
}

impl CryptWin {
    /// Vuelve a leer las claves, si ya se habían pedido.
    pub fn reload(&mut self, waker: &Waker) {
        if self.seen || self.load.is_some() {
            self.load = Some(Load::new(waker, |_| gpg::load_keys()));
        }
    }

    /// Pone las claves leídas: las propias, marcadas la primera vez; y las demás, como estaban
    /// (GPG-13).
    fn take(&mut self, read: Result<Vec<Key>, String>) {
        self.error = None;
        match read {
            Ok(keys) => {
                if !self.seen && !keys.is_empty() {
                    self.marked.extend(keys.iter().filter(|k| k.own && k.valid).map(|k| k.fpr.clone()));
                }
                self.seen |= !keys.is_empty();
                self.marked.retain(|f| keys.iter().any(|k| k.valid && k.fpr == *f));
                self.sign = self.sign.take().filter(|f| keys.iter().any(|k| k.can_sign && k.fpr == *f));
                self.keys = keys;
            }
            Err(why) => self.error = Some(why),
        }
    }

    /// Cómo se cifra; o por qué no se puede aún (GPG-14).
    fn mode(&self) -> Result<Mode, String> {
        if names::validate(self.name.trim()).is_err() {
            return Err(tr("Escribe un nombre válido para el archivo cifrado."));
        }
        if !self.people {
            return Ok(Mode::Password);
        }
        let recipients: Vec<String> = self.keys.iter().filter(|k| self.marked.contains(&k.fpr)).map(|k| k.fpr.clone()).collect();
        if recipients.is_empty() {
            return Err(tr("Marca al menos una persona."));
        }
        Ok(Mode::Keys { recipients, sign: self.sign.clone() })
    }

    /// Las personas, con qué clave se firma y los botones de las claves.
    fn people(&mut self, ui: &mut Ui, lk: &Look, r: Rect, acts: &mut Vec<Action>) {
        // De abajo arriba: los botones, la firma y, en lo que queda, la lista.
        let buttons = [(tr("Importar clave…"), Action::PickKey), (tr("Crear mi par de claves…"), Action::NewKey), (tr("Gestionar claves (Kleopatra)…"), Action::KeyManager)];
        let shown = &buttons[..if gpg::key_manager().is_some() { 3 } else { 2 }];
        let widths: Vec<f32> = shown.iter().map(|(l, _)| widgets::text_w(ui, l, lk.bold(1.0)) + 30.0).collect();
        let mut flow = Flow::new(lk, r);
        for w in &widths {
            flow.next(*w);
        }
        let h = flow.bottom() - 8.0 - r.top();
        let mut flow = Flow::new(lk, r.with_min_y(r.bottom() - h));
        for ((label, act), w) in shown.iter().zip(widths) {
            if widgets::fill_button_at(ui, lk, flow.next(w), Id::unique(("cifrar", label)), label, false).clicked() {
                acts.push(act.clone());
            }
        }
        let y = r.bottom() - h - 10.0;
        let row = Rect::from_min_max(pos2(r.left(), y - lk.bh()), pos2(r.right(), y));
        let label = tr("Firmar con mi clave:");
        let label_w = (widgets::text_w(ui, &label, lk.font(1.0)) + 14.0).min(r.width() * 0.5);
        line(ui.painter(), row.left_center(), label_w, &label, lk.font(1.0), lk.fg);
        let own: Vec<&Key> = self.keys.iter().filter(|k| k.can_sign).collect();
        let names: Vec<String> = std::iter::once(tr("(sin firmar)")).chain(own.iter().map(|k| k.label())).collect();
        let now = self.sign.as_ref().and_then(|f| own.iter().position(|k| k.fpr == *f)).map_or(0, |i| i + 1);
        if let Some(i) = widgets::combo(ui, lk, row.with_min_x(row.left() + label_w), Id::unique("cifrar-firma"), &names, now) {
            self.sign = i.checked_sub(1).map(|i| own[i].fpr.clone());
        }

        let list = r.with_max_y(row.top() - 10.0);
        widgets::list_frame(ui, lk, list);
        if self.keys.is_empty() {
            let text = match &self.error {
                Some(why) => why.clone(),
                None if self.load.is_some() => tr("Cargando…"),
                None => tr("Aún no hay claves: crea la tuya o importa la de quien vaya a abrirlo."),
            };
            let g = ui.painter().layout(text, lk.font(1.0), lk.muted, list.width() - 24.0);
            ui.painter().galley(list.center() - g.size() * 0.5, g, lk.muted);
            return;
        }
        let rh = widgets::row_h(lk);
        let moved = widgets::list_keys(ui, &mut self.sel, self.keys.len(), (list.height() / rh) as usize);
        let mut flip = None;
        if !ui.ctx().text_edit_focused() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, K::Space)) {
            flip = self.sel;
        }
        let mut picked = None;
        widgets::rows(ui, list, Id::unique("cifrar-claves"), self.keys.len(), rh, moved.then_some(self.sel).flatten(), |ui, i, r| {
            let k = &self.keys[i];
            let resp = ui.interact(r, Id::unique(("cifrar-clave", &k.fpr)), Sense::click());
            widgets::row_back(ui, lk, r, self.sel == Some(i), resp.hovered());
            // Las que no valen (caducadas, revocadas o que no son para cifrar) no se marcan.
            if k.valid && widgets::check_at(ui, lk, pos2(r.left() + 20.0, r.center().y), Id::unique(("cifrar-marca", &k.fpr)), self.marked.contains(&k.fpr)) {
                flip = Some(i);
            }
            if resp.clicked() {
                picked = Some(i);
            }
            let (_, cut) = line(ui.painter(), pos2(r.left() + 38.0, r.center().y), r.width() - 48.0, &k.label(), lk.font(1.0), if k.valid { lk.fg } else { lk.muted });
            let tip = if !k.valid { tr("Esta clave no vale para cifrar: está caducada o revocada, o no es para eso.") } else if cut { k.label() } else { String::new() };
            if !tip.is_empty() {
                resp.on_hover_text(tip);
            }
        });
        self.sel = picked.or(self.sel);
        if let Some(k) = flip.and_then(|i| self.keys.get(i)).filter(|k| k.valid) {
            if !self.marked.remove(&k.fpr) {
                self.marked.insert(k.fpr.clone());
            }
        }
    }
}

/// Lo que ha salido, para la barra de estado y la ventana de avisos.
fn done(t: &Task, title: String, o: Outcome) -> Done {
    let mut d = Done::ok(o.messages.join("  ·  "));
    if !o.errors.is_empty() || t.is_cancelled() {
        let first = o.errors.first().cloned().unwrap_or_default();
        d = Done::failed(t, title, first.lines().next().unwrap_or("").to_string(), o.errors);
    }
    Done { created: o.created, ..d }
}

impl LunaApp {
    /// «Comprimir y cifrar…», con lo seleccionado.
    pub fn open_crypt(&mut self) {
        let paths = self.pane().selected_paths();
        if paths.is_empty() {
            return;
        }
        let w = CryptWin { name: gpg::suggested_name(&paths), paths, people: false, keys: Vec::new(), error: None, load: None, marked: HashSet::new(), seen: false, sign: None, sel: None, focus: true, warn: None };
        self.open_dialog(Dialog::Crypt(Box::new(w)));
    }

    /// Pinta la ventana; devuelve si sigue abierta.
    pub fn crypt_dialog(&mut self, ctx: &egui::Context, w: &mut CryptWin, acts: &mut Vec<Action>) -> bool {
        if let Some(read) = w.load.as_mut().and_then(|l| l.get()).map(|r| std::mem::replace(r, Ok(Vec::new()))) {
            w.load = None;
            w.take(read);
        }
        let lk = self.look();
        let mut hit = None;
        let shown = widgets::modal_fixed(ctx, "cifrar", &lk, vec2(620.0, 560.0) * lk.k(), &tr("Comprimir y cifrar"), |ui, r| {
            let enter = ui.input(|i| i.key_pressed(K::Enter));
            let (ok, cancel) = (tr("Cifrar"), tr("Cancelar"));
            let foot = widgets::foot_buttons(ui, &lk, r, &[Button { label: &ok, primary: true, ..Default::default() }, Button { label: &cancel, ..Default::default() }]);
            hit = foot.hit.or(enter.then_some(0));
            if let Some(why) = &w.warn {
                line(ui.painter(), foot.free.left_center(), foot.free.width() - 12.0, why, lk.font(1.0), lk.pal.red);
            }
            widgets::at_least(ui, foot.above, Id::unique("cifrar-cuerpo"), if w.people { 380.0 } else { 260.0 } * lk.k(), |ui, r| {
                let what = match w.paths.as_slice() {
                    [one] => trf("Cifrar «%1»", &[&one.file_name().unwrap_or_default().to_string_lossy()]),
                    many => trf("Cifrar %1 elementos", &[&many.len().to_string()]),
                };
                let mut y = r.top() + lk.size;
                line(ui.painter(), pos2(r.left(), y), r.width(), &what, lk.bold(1.0), lk.fg);
                y += lk.size * 1.2;
                let label = tr("Guardar como:");
                let label_w = (widgets::text_w(ui, &label, lk.font(1.0)) + 14.0).min(r.width() * 0.4);
                let row = Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), y + lk.bh()));
                line(ui.painter(), row.left_center(), label_w, &label, lk.font(1.0), lk.fg);
                let resp = widgets::field_at(ui, &lk, row.with_min_x(row.left() + label_w), Id::unique("cifrar-nombre"), &mut w.name, "");
                if std::mem::take(&mut w.focus) {
                    resp.request_focus();
                }
                if resp.changed() {
                    w.warn = None;
                }
                let mut flow = Flow::new(&lk, r.with_min_y(row.bottom() + 14.0));
                for (people, label) in [(false, tr("Con una contraseña")), (true, tr("Para estas personas (con sus claves públicas)"))] {
                    let at = flow.next(widgets::text_w(ui, &label, lk.bold(1.0)) + 30.0);
                    if widgets::fill_button_at(ui, &lk, at, Id::unique(("cifrar-modo", people)), &label, w.people == people).clicked() {
                        (w.people, w.warn) = (people, None);
                        // Las claves se leen la primera vez que se elige (GPG-13).
                        if people && !w.seen && w.load.is_none() {
                            w.load = Some(Load::new(&self.waker, |_| gpg::load_keys()));
                        }
                    }
                }
                let rest = r.with_min_y(flow.bottom() + 4.0);
                if w.people {
                    return w.people(ui, &lk, rest, acts);
                }
                let mut y = rest.top();
                for text in [tr("GnuPG te pedirá la contraseña (dos veces) en su propia ventana al pulsar «Cifrar»."), tr("Cifrado AES-256. Quien tenga la contraseña podrá abrirlo (también con Kleopatra o gpg).")] {
                    let g = ui.painter().layout(text, lk.font(1.0), lk.muted, rest.width());
                    let h = g.size().y;
                    ui.painter().galley(pos2(rest.left(), y), g, lk.muted);
                    y += h + 8.0;
                }
            });
        });
        match hit {
            Some(0) => match w.mode() {
                Ok(mode) => {
                    let (paths, name) = (std::mem::take(&mut w.paths), w.name.trim().to_string());
                    self.chore(tr("Cifrando…"), move |t| done(t, tr("Cifrar"), gpg::encrypt(&paths, &name, &mode, t)));
                    false
                }
                Err(why) => {
                    w.warn = Some(why);
                    true
                }
            },
            Some(_) => false,
            None => !shown.esc,
        }
    }

    /// «Descifrar aquí» (GPG-20…26): uno tras otro, en la misma carpeta.
    pub fn decrypt(&mut self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.chore(tr("Descifrando…"), move |t| done(t, tr("Descifrar"), gpg::decrypt(&paths, t)));
        }
    }

    pub fn import_key(&mut self, file: PathBuf) {
        self.chore(tr("Importando la clave…"), move |t| match gpg::import_key(&file) {
            Ok(said) => Done::ok(said),
            Err(why) => Done::failed(t, tr("Importar clave pública"), why.clone(), vec![why]),
        });
    }

    pub fn open_new_key(&mut self) {
        self.open_dialog(Dialog::NewKey(Box::new(NewKeyWin { name: std::env::var("USERNAME").unwrap_or_default(), email: String::new(), focus: true })));
    }

    /// Pinta «Crear mi par de claves»; devuelve si sigue abierta.
    pub fn new_key_dialog(&mut self, ctx: &egui::Context, w: &mut NewKeyWin) -> bool {
        let lk = self.look();
        let ready = !w.name.trim().is_empty();
        let (mut go, mut cancel) = (ctx.input(|i| i.key_pressed(K::Enter)), false);
        let shown = widgets::modal(ctx, "crear-claves", &lk, 520.0, &tr("Crear mi par de claves"), |ui, part| match part {
            Part::Body => {
                for (i, (label, text)) in [(tr("Nombre:"), &mut w.name), (tr("Correo:"), &mut w.email)].into_iter().enumerate() {
                    ui.label(RichText::new(label).font(lk.font(1.0)).color(lk.fg));
                    let resp = widgets::field(ui, &lk, Id::unique(("crear-claves", i)), text, "", 2000.0);
                    if i == 0 && std::mem::take(&mut w.focus) {
                        resp.request_focus();
                    }
                }
                let note = tr("GnuPG te pedirá en su propia ventana la contraseña con la que se guardará tu clave privada.");
                ui.add(egui::Label::new(RichText::new(note).font(lk.font(1.0)).color(lk.muted)).wrap());
            }
            Part::Foot => {
                widgets::buttons_right(ui, |ui| {
                    cancel = widgets::outline_button(ui, &lk, &tr("Cancelar"), false).clicked();
                    go |= widgets::outline_button_if(ui, &lk, &tr("Crear"), true, ready).clicked();
                });
            }
            Part::Head => {}
        });
        if go && ready {
            let (name, email) = (w.name.clone(), w.email.clone());
            self.chore(tr("Creando las claves…"), move |t| match gpg::create_key(&name, &email, t) {
                Ok(said) => Done::ok(said),
                Err(why) => Done::failed(t, tr("Crear mi par de claves"), why.lines().next().unwrap_or("").to_string(), vec![why]),
            });
            return false;
        }
        !cancel && !shown.esc
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::keys_tests::Win;

    fn key(fpr: &str, uid: &str, own: bool, valid: bool) -> Key {
        Key { fpr: fpr.into(), keyid: format!("00000000{fpr}"), uid: uid.into(), valid, verified: own, own, can_sign: own }
    }

    fn win(a: &mut LunaApp) -> &mut CryptWin {
        match &mut a.dialog {
            Some(Dialog::Crypt(w)) => w,
            _ => panic!("no está la ventana"),
        }
    }

    /// Pone la ventana en «para estas personas», con unas cuantas claves inventadas.
    pub fn people(a: &mut LunaApp) {
        let w = win(a);
        w.people = true;
        w.take(Ok(vec![key("3F2A9C01", "Ana Pérez <ana@example.com>", false, true), key("77B0D4E2", "Luis <luis@example.com>", false, true), key("A90C55D1", "Yo <yo@example.com>", true, true), key("01020304", "Una clave vieja <vieja@example.com>", false, false)]));
    }

    /// Las entradas del menú solo salen con GnuPG; la ventana, sin tocar ninguna clave de verdad.
    #[test]
    fn la_ventana() {
        let mut w = Win::new(&["a.txt", "b.txt.gpg"]);
        w.app.has_gpg = false;
        w.menu("b.txt.gpg", &[]);
        assert!(!w.sees("Descifrar aquí") && !w.sees("Comprimir y cifrar…"));
        w.press(K::Escape, Modifiers::NONE);
        w.app.has_gpg = true;
        w.menu("b.txt.gpg", &[]);
        assert!(w.sees("Descifrar aquí"));
        w.press(K::Escape, Modifiers::NONE);
        w.menu("a.txt", &[]);
        assert!(!w.sees("Descifrar aquí"));
        w.pick("Comprimir y cifrar…");
        w.send(vec![]);
        assert!(w.sees("Cifrar «a.txt»") && win(&mut w.app).name == "a.txt.gpg");
        assert_eq!(win(&mut w.app).mode(), Ok(Mode::Password));

        // Para unas personas: hace falta alguna, y las que no valen no se marcan.
        win(&mut w.app).people = true;
        win(&mut w.app).take(Ok(vec![key("AAAA1111", "Ana", false, true), key("BBBB2222", "Yo", true, true), key("CCCC3333", "Caducada", false, false)]));
        for size in [(1100.0, 1000.0), (480.0, 420.0)] {
            w.size = size.into();
            w.send(vec![]);
            assert!(w.sees("Cifrar") && w.sees("Cancelar") && w.sees("Yo  (BBBB2222)  · tú"), "{size:?}: {:?}", w.send(vec![]));
        }
        w.size = vec2(1100.0, 1000.0);
        w.send(vec![]);
        assert_eq!(win(&mut w.app).mode(), Ok(Mode::Keys { recipients: vec!["BBBB2222".into()], sign: None }));
        w.pick("(sin firmar)");
        w.send(vec![]);
        w.pick("Yo  (BBBB2222)  · tú");
        for _ in 0..3 {
            w.send(vec![]);
        }
        // El foco sigue en el nombre: con él no se marca nada. Fuera de él, las flechas y el
        // espacio.
        w.ctx.memory_mut(|m| m.stop_text_input());
        w.press(K::ArrowDown, Modifiers::NONE);
        w.press(K::Space, Modifiers::NONE);
        let both = Mode::Keys { recipients: vec!["AAAA1111".into(), "BBBB2222".into()], sign: Some("BBBB2222".into()) };
        assert_eq!(win(&mut w.app).mode(), Ok(both));
        // Al volver a leerlas se conserva lo marcado que siga valiendo.
        win(&mut w.app).take(Ok(vec![key("AAAA1111", "Ana", false, true), key("DDDD4444", "Nueva", true, true)]));
        assert_eq!(win(&mut w.app).mode(), Ok(Mode::Keys { recipients: vec!["AAAA1111".into()], sign: None }));
        win(&mut w.app).take(Ok(Vec::new()));
        assert!(win(&mut w.app).mode().is_err() && w.sees("Aún no hay claves: crea la tuya o importa la de quien vaya a abrirlo."));
        w.pick("Cifrar");
        assert!(w.sees("Marca al menos una persona.") && w.app.chores.is_empty());
        win(&mut w.app).name = "a/b".into();
        w.press(K::Enter, Modifiers::NONE);
        assert!(w.sees("Escribe un nombre válido para el archivo cifrado."));
        // Crear las claves se abre encima, y al cerrarla sigue la de antes.
        w.pick("Crear mi par de claves…");
        assert!(matches!(w.app.dialog, Some(Dialog::NewKey(_))));
        w.send(vec![]);
        w.press(K::Escape, Modifiers::NONE);
        assert!(matches!(w.app.dialog, Some(Dialog::Crypt(_))));
    }
}
