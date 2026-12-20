//! Los gestos en las vistas: el recuadro con el que se elige arrastrando por el hueco (PAN-15),
//! los botones de atrás y adelante del ratón (KEY-62), Ctrl con la rueda (KEY-63) y dos dedos
//! hacia un lado en el panel táctil (KEY-65).

use crate::app::{Action, LunaApp};
use crate::pane::Pane;
use crate::theme::alpha;
use crate::widgets::{covered, Look};
use egui::style::ScrollAnimation;
use egui::{vec2, Context, Event, Key, MouseWheelUnit, PointerButton, Popup, Pos2, Rangef, RawInput, Rect, Stroke, StrokeKind, TouchPhase, Ui, Vec2, ViewportCommand};
use std::collections::HashSet;

/// A menos de esto de un borde, el recuadro hace pasar la vista.
const EDGE: f32 = 16.0;
/// Lo que mide una muesca de la rueda, como en egui.
const NOTCH: f32 = 40.0;

/// Qué se hace con lo que toca un recuadro.
#[derive(Clone, Copy, PartialEq)]
enum Mix {
    /// Queda elegido solo eso.
    Only,
    /// Con Mayús: eso, y además lo que ya lo estaba.
    Add,
    /// Con Ctrl: lo que no estaba elegido pasa a estarlo, y al revés.
    Flip,
}

/// El recuadro que se está estirando.
pub struct Band {
    /// Dónde se pulsó, en la ventana, hasta que la vista sabe a qué altura suya corresponde.
    pressed: Option<Pos2>,
    /// Lo mismo, contado desde el principio de lo que enseña la vista: así se queda en su sitio
    /// mientras esta se desplaza.
    from: Vec2,
    mix: Mix,
    /// Lo que estaba elegido al empezar.
    before: HashSet<String>,
    /// En cuál de las columnas de la vista Columnas (en las demás, la 0); `None`: aún no se sabe.
    level: Option<usize>,
    rect: Rect,
    clip: Rect,
    /// ¿Se ha estirado hacia el final de la lista?
    onward: bool,
}

impl Pane {
    /// Empieza un recuadro donde se pulsó.
    pub fn band_start(&mut self, ui: &Ui, from: Pos2, level: Option<usize>) {
        let m = ui.input(|i| i.modifiers);
        self.band = Some(Band {
            pressed: Some(from),
            from: Vec2::ZERO,
            mix: if m.ctrl { Mix::Flip } else if m.shift { Mix::Add } else { Mix::Only },
            before: self.selected.clone(),
            level,
            rect: Rect::NOTHING,
            clip: Rect::NOTHING,
            onward: true,
        });
    }

    /// En la vista Columnas, se queda en esta si se pulsó en ella (o a la derecha de la última).
    pub fn band_level(&mut self, level: usize, column: Rect, last: bool) -> bool {
        let Some(b) = self.band.as_mut().filter(|b| b.level.is_none()) else { return false };
        let here = last || b.pressed.is_some_and(|at| at.x <= column.right());
        if here {
            b.level = Some(level);
        }
        here
    }

    /// El recuadro en la ventana, si lo hay y es de esa columna. Cerca de un borde, o más allá,
    /// la vista va pasando por debajo. `side`: hacia dónde sigue la lista (0 = a la derecha,
    /// 1 = hacia abajo).
    pub fn band_at(&mut self, ui: &Ui, level: usize, side: usize) -> Option<Rect> {
        let b = self.band.as_mut().filter(|b| b.level == Some(level))?;
        let origin = ui.max_rect().min;
        if let Some(at) = b.pressed.take() {
            b.from = at - origin;
        }
        let (at, dt) = ui.input(|i| (i.pointer.latest_pos(), i.stable_dt.min(0.05)));
        let (at, from) = (at?, origin + b.from);
        b.clip = ui.clip_rect();
        b.rect = Rect::from_two_pos(from, at);
        b.onward = at[side] >= from[side];
        // Más deprisa cuanto más lejos.
        let past = |x: f32, r: Rangef| ((r.min + EDGE - x).max(0.0) - (x - r.max + EDGE).max(0.0)) * 12.0;
        let push = vec2(past(at.x, b.clip.x_range()), past(at.y, b.clip.y_range()));
        if push != Vec2::ZERO {
            let top = Vec2::splat(2400.0);
            ui.scroll_with_delta_animation(push.clamp(-top, top) * dt, ScrollAnimation::none());
            ui.ctx().request_repaint();
        }
        Some(b.rect)
    }

    /// Lo que toca el recuadro (`hits`, en el orden de la lista) queda elegido.
    pub fn band_pick(&mut self, hits: Vec<String>) {
        let Some(b) = &self.band else { return };
        let mut set = if b.mix == Mix::Only { HashSet::new() } else { b.before.clone() };
        for k in &hits {
            if b.mix == Mix::Flip && b.before.contains(k) {
                set.remove(k);
            } else {
                set.insert(k.clone());
            }
        }
        self.selected = set;
        // Las flechas siguen por donde acaba, y Mayús cuenta desde donde empezó.
        let (first, last) = if b.onward { (hits.first(), hits.last()) } else { (hits.last(), hits.first()) };
        if let (Some(first), Some(last)) = (first, last) {
            self.anchor = Some(first.clone());
            self.current = Some(last.clone());
        }
    }

    /// Esc: como si no se hubiera empezado.
    pub fn band_undo(&mut self) {
        if let Some(b) = self.band.take() {
            self.selected = b.before;
        }
    }

    pub fn band_paint(&self, ui: &Ui, lk: &Look) {
        if let Some(b) = self.band.as_ref().filter(|b| b.rect.is_finite()) {
            let p = ui.painter().with_clip_rect(b.clip);
            p.rect_filled(b.rect, 0.0, alpha(lk.accent, 36));
            p.rect_stroke(b.rect, 0.0, Stroke::new(1.0, alpha(lk.accent, 200)), StrokeKind::Inside);
            crate::spots::mark("recuadro", b.rect);
        }
    }
}

/// ¿Lo que se mueve es un dedo en la pantalla? Entonces arrastrar desplaza, no elige ni lleva.
pub fn by_touch(ui: &Ui) -> bool {
    ui.input(|i| i.any_touches())
}

/// Lo que se lleva sumado de los gestos, que llegan a trozos.
#[derive(Default)]
pub struct Gestures {
    /// Lo que hay que hacer en el fotograma que viene.
    pub acts: Vec<Action>,
    /// Muescas de la rueda con Ctrl que aún no llegan a un tamaño, y cuándo fue la última.
    zoom: f32,
    turned: f64,
    /// Lo que llevan recorrido dos dedos.
    slide: Vec2,
    /// Cuándo fue el último trozo, y si el gesto ya ha hecho lo suyo.
    last: f64,
    done: bool,
}

impl Gestures {
    /// Atrás o adelante en el panel `i`.
    fn go(&mut self, i: usize, active: usize, back: bool) {
        if i != active {
            self.acts.push(Action::FocusPane(i));
        }
        self.acts.push(if back { Action::Back } else { Action::Forward });
    }
}

impl LunaApp {
    /// Copiar, cortar y pegar. La capa de la ventana convertiría esas teclas en sus propios
    /// sucesos, sin la tecla, y los archivos se quedarían sin Ctrl+C, Ctrl+X, Ctrl+V ni
    /// Mayús+Supr. Por eso eso se le quita (`lib::run`) y se hace aquí, y solo donde se trata de
    /// texto: en los campos, las subventanas y el terminal.
    pub fn clipboard_keys(&mut self, ctx: &Context, raw: &mut RawInput) {
        let files = self.dialog.is_none() && self.conflicts.is_empty() && self.props_front.is_none() && !ctx.text_edit_focused() && !self.terms.has_focus();
        if files {
            return;
        }
        let mut paste = false;
        raw.events.retain_mut(|e| {
            let Event::Key { key, pressed: true, modifiers: m, .. } = *e else { return true };
            // Las mismas teclas que mira egui.
            if key == Key::Cut || (m.command_only() && key == Key::X) || (m.shift && key == Key::Delete) {
                *e = Event::Cut;
            } else if key == Key::Copy || (m.command_only() && key == Key::C) || (m.ctrl && key == Key::Insert) {
                *e = Event::Copy;
            } else if key == Key::Paste || (m.command_only() && key == Key::V) || (m.shift && key == Key::Insert) {
                paste = true;
                return false;
            }
            true
        });
        if paste {
            // Lo que haya en el portapapeles llega como texto en el fotograma siguiente.
            ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
        }
    }

    /// Mira lo que llega del ratón y del panel táctil antes que egui, y se queda con lo que es de
    /// las vistas.
    pub fn take_gestures(&mut self, ctx: &Context, raw: &mut RawInput) {
        // Con una subventana o un menú delante, nada.
        if self.dialog.is_some() || !self.conflicts.is_empty() || Popup::is_any_open(ctx) {
            self.gesture = Gestures::default();
            return;
        }
        let (mut at, time) = ctx.input(|i| (i.pointer.latest_pos(), i.time));
        let now = raw.time.unwrap_or(time);
        let tab = &self.tabs[self.cur_tab];
        let over = |at: Option<Pos2>| at.filter(|at| !covered(ctx, *at)).and_then(|at| tab.panes.iter().position(|p| p.area.contains(at)));
        let g = &mut self.gesture;
        raw.events.retain(|e| match *e {
            Event::PointerMoved(p) => {
                at = Some(p);
                true
            }
            Event::PointerButton { pos, button: button @ (PointerButton::Extra1 | PointerButton::Extra2), pressed, .. } => {
                if pressed && !covered(ctx, pos) {
                    g.go(over(Some(pos)).unwrap_or(tab.active), tab.active, button == PointerButton::Extra1);
                }
                false
            }
            Event::MouseWheel { unit, delta, phase, modifiers: m, .. } => {
                let (Some(i), Some(pos)) = (over(at), at) else { return true };
                if m.command && !m.shift && !m.alt && delta.y != 0.0 {
                    // Un tamaño por muesca; el panel táctil las da a trozos.
                    let by = match unit {
                        MouseWheelUnit::Line => delta.y,
                        MouseWheelUnit::Point => delta.y / NOTCH,
                        MouseWheelUnit::Page => delta.y.signum(),
                    };
                    if by * g.zoom < 0.0 || now - g.turned > 1.0 {
                        g.zoom = 0.0;
                    }
                    g.turned = now;
                    g.zoom += by;
                    let levels = g.zoom.trunc();
                    g.zoom -= levels;
                    if levels != 0.0 {
                        g.acts.push(Action::ZoomAt(i, levels as i32, pos));
                    }
                    return false;
                }
                // En Windows las muescas enteras son de un ratón; los dedos van por fracciones.
                let finger = match unit {
                    MouseWheelUnit::Line => delta.x.fract() != 0.0 || delta.y.fract() != 0.0,
                    MouseWheelUnit::Point => true,
                    MouseWheelUnit::Page => false,
                };
                if !finger || !m.is_none() {
                    return true;
                }
                if phase == TouchPhase::Start || now - g.last > 0.3 {
                    (g.slide, g.done) = (Vec2::ZERO, false);
                }
                g.last = now;
                if g.done {
                    // Lo que queda del gesto, también lo que sigue solo por la inercia.
                    return false;
                }
                g.slide += if unit == MouseWheelUnit::Line { delta * NOTCH } else { delta };
                let s = g.slide;
                if tab.panes[i].sideways || s.x.abs() < 100.0 || s.x.abs() < 2.0 * s.y.abs() {
                    return true;
                }
                g.done = true;
                g.go(i, tab.active, s.x > 0.0);
                false
            }
            _ => true,
        });
    }
}
