//! La barra de estado, como la de Cid: abajo a la izquierda sus botones (barra lateral, vista
//! dividida, modo de vista y terminal), lo que está en marcha, un punto con el estado de la
//! carpeta y lo seleccionado; y a la derecha, el sitio que queda en el disco.

use crate::app::{Action, Dialog, LunaApp, Tone};
use crate::chores::Load;
use crate::lineicons::{self, Icon};
use crate::menus;
use crate::theme::alpha;
use crate::topbar::{view_modes, view_names};
use crate::widgets::{flat_button, line, text_w, Look};
use egui::{pos2, vec2, Align2, Context, Id, Popup, Rect, RectAlign, Response, Sense, Stroke, Ui, Vec2};
use luna_core::format;
use luna_core::bg::Cancel;
use luna_core::i18n::{tr, trf};
use luna_core::ops::Progress;
use luna_core::settings::TransferIndicator;
use luna_core::Entry;
use luna_integrations::media;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

/// Lo que se espera a que se pare en algo: al pasar con las flechas no se lee cada archivo.
const REST: Duration = Duration::from_millis(120);

/// Lo que se ha leído de dentro de lo elegido, que se recuerda.
#[derive(Default)]
pub struct Facts {
    /// De qué se está leyendo, y desde cuándo está elegido.
    of: u64,
    since: Option<Instant>,
    reading: Option<Load<Option<String>>>,
    known: HashMap<u64, Option<String>>,
}

enum Inside {
    /// No hay nada que leer, o no se ha podido.
    Nothing,
    Reading,
    Text(String),
}

/// El alto de la barra.
pub fn height(lk: &Look) -> f32 {
    (lk.size * 2.0).round()
}

/// Cuánto va hecho (0…1), o nada mientras se cuenta lo que hay que hacer.
pub(crate) fn fraction(p: &Progress) -> Option<f32> {
    if p.counting {
        None
    } else if p.bytes_total > 0 {
        Some((p.bytes_done as f32 / p.bytes_total as f32).clamp(0.0, 1.0))
    } else if p.files_total > 0 {
        Some((p.files_done as f32 / p.files_total as f32).clamp(0.0, 1.0))
    } else {
        Some(0.0)
    }
}

/// Lo que falta en «5m 40s», «12s» o «2h 5m» (redondeando hacia arriba).
pub(crate) fn duration(secs: f64) -> String {
    let s = secs.ceil().max(1.0) as u64;
    if s < 60 {
        format!("{s}s")
    } else if s < 3600 {
        format!("{}m {}s", s / 60, s % 60)
    } else {
        format!("{}h {}m", s / 3600, (s % 3600) / 60)
    }
}

impl LunaApp {
    pub fn status_bar(&mut self, ui: &mut Ui, bar: Rect, acts: &mut Vec<Action>) {
        let lk = self.look();
        let pal = self.pal;
        let y = bar.center().y;
        ui.painter().hline(bar.x_range(), bar.top(), Stroke::new(1.0, lk.border));
        let side = (bar.height() * 1.25).round();
        let mut x = bar.left() + 4.0;
        let button = |ui: &mut Ui, x: &mut f32, icon: Icon, on: bool, name: &'static str| {
            let r = Rect::from_min_max(pos2(*x, bar.top() + 3.0), pos2(*x + side, bar.bottom() - 2.0));
            *x += side + 3.0;
            crate::spots::mark(name, r);
            flat_button(ui, &lk, r, Id::unique(("estado", name)), icon, on)
        };
        let resp = button(ui, &mut x, Icon::Sidebar, self.s.sidebar_visible, "estado-lateral");
        if resp.clicked() {
            acts.push(Action::ToggleSidebar);
        }
        resp.on_hover_text(tr("Barra lateral (F9)"));
        let resp = button(ui, &mut x, Icon::Split, self.tab().panes.len() > 1, "estado-dividida");
        if resp.clicked() {
            acts.push(Action::ToggleSplit);
        }
        resp.on_hover_text(tr("Vista dividida (F3)"));
        let mode = self.pane().mode.clamp(0, 5);
        let view = button(ui, &mut x, lineicons::VIEWS[mode as usize], false, "estado-vista");
        menus::show(&lk, Popup::menu(&view).align(RectAlign::TOP_START).gap(7.0), |m| view_modes(m, mode, acts));
        view.on_hover_text(format!("{}{}", tr("Modo de vista: "), view_names()[mode as usize]));
        let resp = button(ui, &mut x, Icon::Terminal, self.terms.open, "estado-terminal");
        if resp.clicked() {
            acts.push(Action::ToggleTerminal);
        }
        resp.on_hover_text(tr("Terminal (F4)"));
        x += 11.0;

        // A la derecha, la rama de git y lo que queda libre en el disco, si caben con lo demás.
        let mut right = bar.right() - 12.0;
        if mode == 0 {
            let percent = format!("{}%", (self.s.icon_px() / 64.0 * 100.0).round() as u32);
            let percent_w = text_w(ui, &percent, lk.font(1.0));
            let width = side * 2.0 + percent_w + 12.0;
            if right - x >= width + 38.0 {
                let left = right - width;
                let button_rect = |left| Rect::from_min_max(pos2(left, bar.top() + 3.0), pos2(left + side, bar.bottom() - 2.0));

                let minus = button_rect(left);
                crate::spots::mark("estado-zoom-menos", minus);
                let resp = flat_button(ui, &lk, minus, Id::unique("estado-zoom-menos"), Icon::Minus, false);
                if resp.clicked() {
                    acts.push(Action::Zoom(-1));
                }
                resp.on_hover_text(tr("Iconos más pequeños"));

                // La cifra, pulsarla devuelve el zoom al 100 %.
                let pct = Rect::from_min_max(pos2(left + side + 3.0, bar.top() + 3.0), pos2(left + side + 3.0 + percent_w, bar.bottom() - 2.0));
                crate::spots::mark("estado-zoom-cien", pct);
                let resp = ui.interact(pct, Id::unique("estado-zoom-cien"), Sense::click());
                let color = if resp.hovered() { lk.fg } else { lk.muted };
                line(ui.painter(), pos2(pct.left(), y), percent_w, &percent, lk.font(1.0), color);
                if resp.clicked() {
                    acts.push(Action::Zoom((2 - self.s.icon_zoom) as i32));
                }
                resp.on_hover_text(tr("Restablecer al 100 %"));

                let plus = button_rect(left + side + percent_w + 6.0);
                crate::spots::mark("estado-zoom-mas", plus);
                let resp = flat_button(ui, &lk, plus, Id::unique("estado-zoom-mas"), Icon::Plus, false);
                if resp.clicked() {
                    acts.push(Action::Zoom(1));
                }
                resp.on_hover_text(tr("Iconos más grandes"));
                right = left - 8.0;
            }
        }
        let branch = self.branch_w(ui, &lk).filter(|w| right - w - 12.0 - x >= 150.0 * lk.k());
        if let Some((free, total)) = self.pane().free {
            let iec = self.s.size_iec;
            let text = trf("%1 libres de %2", &[&format::size(free as i64, iec), &format::size(total as i64, iec)]);
            let w = text_w(ui, &text, lk.font(1.0));
            if right - w - 18.0 - branch.map_or(0.0, |b| b + 12.0) - x >= 150.0 * lk.k() {
                ui.painter().text(pos2(right, y), Align2::RIGHT_CENTER, text, lk.font(1.0), lk.muted);
                right -= w + 18.0;
            }
        }

        if let Some(w) = branch {
            self.branch_chip(ui, &lk, Rect::from_min_max(pos2(right - w, bar.top() + 3.0), pos2(right, bar.bottom() - 2.0)), acts);
            right -= w + 12.0;
        }

        // Lo que está en marcha: su nombre, por dónde va y una × para cancelarlo. Las
        // transferencias van aquí según el ajuste: como aviso (abajo), como resumen (arriba y
        // abajo) o nada (solo el icono de arriba); lo demás, siempre como aviso.
        let indicator = self.s.transfer_indicator;
        let (transfers, others): (Vec<_>, Vec<_>) = self.job_progress().into_iter().partition(|(_, p, _)| p.transfer.is_some());
        for (id, prog, cancel) in &others {
            self.job_row(ui, &lk, bar, &mut x, right, *id, prog, cancel);
        }
        match indicator {
            TransferIndicator::Top => {}
            TransferIndicator::Bottom => {
                for (id, prog, cancel) in &transfers {
                    self.job_row(ui, &lk, bar, &mut x, right, *id, prog, cancel);
                }
            }
            TransferIndicator::Both => {
                if !transfers.is_empty() {
                    if let Some((end, resp)) = self.transfer_summary(ui, &lk, bar, x - 4.0, right) {
                        if resp.clicked() {
                            self.transfers.open = !self.transfers.open;
                            self.transfers.from_bottom = true;
                        }
                        if self.transfers.from_bottom {
                            self.transfers.anchor = Some(resp.rect);
                        }
                        x = end + 16.0;
                    }
                }
            }
        }

        // Las subventanas guardadas: pulsarlas las abre otra vez.
        for i in 0..self.parked.len() {
            let room = right - x - 110.0 * lk.k();
            if room < 90.0 * lk.k() {
                break;
            }
            x = self.parked_chip(ui, &lk, bar, x - 4.0, room.min(240.0 * lk.k()), i, acts) + 16.0;
        }

        // Verde, al día; amarillo, leyendo o trabajando; rojo, no se puede leer.
        let p = self.pane();
        // Lo que ha salido bien, en verde; lo que se ha tirado, en naranja.
        let tone = if self.status.is_some() { self.status_tone } else { Tone::Plain };
        let dot = if p.error.is_some() {
            pal.red
        } else if p.loading || !transfers.is_empty() || !others.is_empty() {
            pal.yellow
        } else if tone == Tone::Warn {
            pal.orange
        } else {
            pal.green
        };
        if right - x < 30.0 {
            return;
        }
        ui.painter().circle_filled(pos2(x, y), 4.0, dot);
        x += 14.0;
        let (state, detail) = self.state_text(ui.ctx());
        let color = match tone {
            Tone::Plain => lk.fg,
            Tone::Good => pal.green,
            Tone::Warn => pal.orange,
        };
        let (w, _) = line(ui.painter(), pos2(x, y), right - x, &state, lk.bold(1.0), color);
        x += w + 18.0;
        if right - x > 40.0 && !detail.is_empty() {
            line(ui.painter(), pos2(x, y), right - x, &detail, lk.font(1.0), lk.muted);
        }
    }

    /// La ficha de una subventana guardada; devuelve dónde acaba.
    #[allow(clippy::too_many_arguments)]
    fn parked_chip(&mut self, ui: &mut Ui, lk: &Look, bar: Rect, left: f32, room: f32, i: usize, acts: &mut Vec<Action>) -> f32 {
        let (title, how, busy) = match &mut self.parked[i] {
            Dialog::Dupes(w) => {
                w.search.receive();
                (w.search.title(), w.search.status.clone(), w.search.searching())
            }
            Dialog::GitText(w) => (w.title.clone(), String::new(), w.busy()),
            Dialog::GitLog(w) => (w.title.clone(), String::new(), w.busy()),
            Dialog::Compare(w) => {
                w.cmp.receive();
                (w.cmp.title(), w.cmp.status.clone(), w.cmp.busy())
            }
            _ => return left,
        };
        let y = bar.center().y;
        let w = (19.0 + text_w(ui, &title, lk.font(1.0)) + 28.0).min(room);
        let r = Rect::from_min_size(pos2(left, bar.top() + 3.0), vec2(w, bar.height() - 5.0));
        crate::spots::mark("guardada", r);
        let resp = ui.interact(r, Id::unique(("guardada", i)), Sense::click());
        let p = ui.painter();
        let color = if busy { lk.pal.yellow } else { lk.accent };
        p.rect_filled(r, 4.0, alpha(color, if resp.hovered() { 71 } else { 41 }));
        p.circle_filled(pos2(r.left() + 10.0, y), 3.5, color);
        line(p, pos2(r.left() + 19.0, y), w - 46.0, &title, lk.font(1.0), lk.fg);
        let close = Rect::from_center_size(pos2(r.right() - 12.0, y), Vec2::splat(16.0));
        crate::spots::mark("guardada-cerrar", close);
        if flat_button(ui, lk, close, Id::unique(("guardada-cerrar", i)), Icon::Close, false).on_hover_text(tr("Cerrar")).clicked() {
            acts.push(Action::DropParked(i));
        } else if resp.clicked() {
            acts.push(Action::Unpark(i));
        }
        resp.on_hover_text(if how.is_empty() { title } else { format!("{title}\n{how}") });
        r.right()
    }

    /// La ficha de un trabajo; devuelve dónde acaba y su respuesta (para abrir la ventanita).
    #[allow(clippy::too_many_arguments)]
    fn job_chip(&self, ui: &mut Ui, lk: &Look, bar: Rect, left: f32, room: f32, id: u64, prog: &Progress) -> Option<(f32, Response)> {
        let y = bar.center().y;
        let done = fraction(prog);
        let pct_w = text_w(ui, "100 %", lk.font(1.0));
        // La barra encoge si no hay sitio, y el nombre se corta.
        let eta = self.transfers.time_for(id);
        let suffix = eta.as_ref().map(|t| format!(" · {t}")).unwrap_or_default();
        let eta_w = text_w(ui, &suffix, lk.font(1.0));
        let show_time = eta.is_some() && room >= 140.0 * lk.k() + eta_w;
        let fixed = 19.0 + 10.0 + 8.0 + pct_w + 28.0 + if show_time { eta_w } else { 0.0 };
        let title_w = text_w(ui, &prog.title, lk.font(1.0));
        let track_w = (room - fixed - title_w).clamp(40.0, 130.0);
        let name_w = title_w.min(room - fixed - track_w).max(0.0);
        let w = fixed + name_w + track_w;
        let r = Rect::from_min_size(pos2(left, bar.top() + 3.0), vec2(w, bar.height() - 5.0));
        crate::spots::mark("trabajo", r);
        // Un aviso de transferencia abre la ventanita al pulsarlo; los demás solo se enseñan.
        let resp = ui.interact(r, Id::unique(("trabajo", id)), if prog.transfer.is_some() { Sense::click() } else { Sense::hover() });
        let p = ui.painter();
        p.rect_filled(r, 4.0, alpha(lk.pal.yellow, if resp.hovered() { 71 } else { 41 }));
        p.circle_filled(pos2(r.left() + 10.0, y), 3.5, lk.pal.yellow);
        line(p, pos2(r.left() + 19.0, y), name_w + 1.0, &prog.title, lk.font(1.0), lk.fg);
        let track = Rect::from_min_size(pos2(r.left() + 29.0 + name_w, y - 3.0), vec2(track_w, 6.0));
        p.rect_filled(track, 3.0, lk.raised);
        let fill = match done {
            Some(f) => Rect::from_min_size(track.min, vec2(track_w * f, 6.0)),
            None => {
                // Contando: un trozo que va de un lado a otro.
                let t = ui.input(|i| (i.time * 0.9).fract()) as f32;
                let pace = if ui.input(|i| i.focused) { 40 } else { 500 };
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(pace));
                Rect::from_min_size(pos2(track.left() + (track_w * 1.3) * t - track_w * 0.3, track.top()), vec2(track_w * 0.3, 6.0)).intersect(track)
            }
        };
        if fill.is_positive() {
            p.rect_filled(fill, 3.0, lk.accent);
        }
        if let Some(f) = done {
            p.text(pos2(track.right() + 8.0 + pct_w, y), Align2::RIGHT_CENTER, format!("{} %", (f * 100.0).floor()), lk.font(1.0), lk.muted);
        }
        if show_time {
            p.text(pos2(track.right() + 8.0 + pct_w, y), Align2::LEFT_CENTER, &suffix, lk.font(1.0), lk.fg);
        }
        let tip = eta.map_or_else(|| prog.title.clone(), |t| format!("{}\n{} · {t}", prog.title, tr("Tiempo restante")));
        let resp = resp.on_hover_text(tip);
        Some((r.right(), resp))
    }

    /// Una ficha de trabajo con su ×; las de transferencia abren la ventanita al pulsarse.
    #[allow(clippy::too_many_arguments)]
    fn job_row(&mut self, ui: &mut Ui, lk: &Look, bar: Rect, x: &mut f32, right: f32, id: u64, prog: &Progress, cancel: &Cancel) {
        let room = right - *x - 110.0 * lk.k();
        if room < 150.0 * lk.k() {
            return;
        }
        let Some((end, resp)) = self.job_chip(ui, lk, bar, *x - 4.0, room.max(120.0), id, prog) else { return };
        if resp.clicked() {
            self.transfers.open = !self.transfers.open;
            self.transfers.from_bottom = true;
            self.transfers.anchor = Some(resp.rect);
        }
        let close = Rect::from_center_size(pos2(end - 12.0, bar.center().y), Vec2::splat(16.0));
        if flat_button(ui, lk, close, Id::unique(("cancelar", id)), Icon::Close, false).on_hover_text(tr("Cancelar")).clicked() {
            cancel.cancel();
        }
        *x = end + 16.0;
    }

    /// El resumen compacto de las transferencias: lo hecho del total y la velocidad (binaria).
    /// Se pulsa para abrir la ventanita. Devuelve dónde acaba y su respuesta.
    fn transfer_summary(&self, ui: &mut Ui, lk: &Look, bar: Rect, left: f32, right: f32) -> Option<(f32, Response)> {
        let room = right - left - 12.0;
        if room < 90.0 * lk.k() {
            return None;
        }
        let y = bar.center().y;
        let (amount, speed, remaining) = self.transfers.summary();
        let rate = format!("{}/s", format::size(speed.round() as i64, true));
        let time = crate::transfers::time_left(remaining);
        let eta = match remaining {
            Some(s) if s > 1.0 => trf("faltan %1", &[&time]),
            Some(s) if s > 0.0 => trf("falta %1", &[&time]),
            _ => time.clone(),
        };
        let details = if amount.is_empty() { rate.clone() } else { format!("{amount} · {rate}") };
        let full = format!("{details} · {eta}");
        let measure = |text: &str| text_w(ui, text, lk.font(1.0)) + 32.0;
        let text = [full.clone(), format!("{details} · {time}"), format!("{rate} · {time}")]
            .into_iter().find(|t| measure(t) <= room).unwrap_or(time);
        let w = measure(&text).min(room);
        let r = Rect::from_min_size(pos2(left, bar.top() + 3.0), vec2(w, bar.height() - 5.0));
        crate::spots::mark("resumen-transferencias", r);
        let resp = ui.interact(r, Id::unique("resumen-transferencias"), Sense::click());
        let p = ui.painter();
        p.rect_filled(r, 4.0, alpha(lk.pal.yellow, if resp.hovered() { 71 } else { 41 }));
        p.circle_filled(pos2(r.left() + 10.0, y), 3.5, lk.pal.yellow);
        let (_, cut) = line(p, pos2(r.left() + 19.0, y), w - 30.0, &text, lk.font(1.0), lk.fg);
        let resp = if cut || text != full { resp.on_hover_text(full) } else { resp.on_hover_text(tr("Transferencias")) };
        Some((r.right(), resp))
    }

    /// Lo que dice la barra: el último aviso, lo seleccionado o cuántos elementos hay; y, en
    /// gris, lo que ocupa lo seleccionado y lo que se sabe de ello (STA-03).
    fn state_text(&mut self, ctx: &Context) -> (String, String) {
        if let Some((s, _)) = &self.status {
            return (s.clone(), String::new());
        }
        let p = self.pane();
        if p.loading && p.entries.is_empty() {
            return (tr("Cargando…"), String::new());
        }
        let inside = self.inside(ctx);
        let (p, iec) = (self.pane(), self.s.size_iec);
        let mut about = Vec::new();
        let state = match p.selection().as_slice() {
            [] => format::item_count(p.visible.len() as i64),
            [e] => {
                if !e.is_dir {
                    about.push(format::size(e.size, iec));
                }
                match inside {
                    Inside::Reading => {}
                    Inside::Text(t) => about.push(t),
                    Inside::Nothing if e.mtime <= 0 => {}
                    // En la papelera, la fecha es la de cuando se tiró.
                    Inside::Nothing if e.original.is_some() => about.push(trf("eliminado %1", &[&format::when(e.mtime)])),
                    Inside::Nothing => about.push(trf("modificado %1", &[&format::when(e.mtime)])),
                }
                format!("«{}»", e.display)
            }
            many => {
                let bytes: i64 = many.iter().filter(|e| !e.is_dir).map(|e| e.size.max(0)).sum();
                if bytes > 0 {
                    about.push(format::size(bytes, iec));
                }
                if let Inside::Text(t) = inside {
                    about.push(trf("fotos %1", &[&t]));
                }
                trf("%1 de %2 seleccionados", &[&many.len().to_string(), &p.visible.len().to_string()])
            }
        };
        about.retain(|s| !s.is_empty());
        (state, about.join(format::SEP))
    }

    /// Lo que se lee de dentro de lo elegido: lo que mide una foto, lo que dura una canción o un
    /// vídeo (STA-04), o de cuándo son unas fotos (STA-05).
    fn inside(&mut self, ctx: &Context) -> Inside {
        let sel = self.pane().selection();
        let is = |e: &Entry, kinds: &[&str]| !e.is_dir && !e.broken && !e.unreadable && !e.online_only && e.size > 0 && kinds.iter().any(|k| e.mime.starts_with(k));
        let one = match sel.as_slice() {
            [e] if is(e, &["image/", "video/", "audio/"]) => true,
            many if (2..=2000).contains(&many.len()) && many.iter().all(|e| is(e, &["image/"])) => false,
            _ => return Inside::Nothing,
        };
        let mut h = DefaultHasher::new();
        sel.iter().for_each(|e| (&e.path, e.mtime, e.size).hash(&mut h));
        let of = h.finish();
        if let Some(t) = self.facts.known.get(&of) {
            return t.clone().map_or(Inside::Nothing, Inside::Text);
        }
        if self.facts.of != of || self.facts.since.is_none() {
            (self.facts.of, self.facts.since, self.facts.reading) = (of, Some(Instant::now()), None);
        }
        if let Some(r) = &mut self.facts.reading {
            let Some(text) = r.take() else { return Inside::Reading };
            self.facts.reading = None;
            if self.facts.known.len() >= 500 {
                self.facts.known.clear();
            }
            self.facts.known.insert(of, text.clone());
            return text.map_or(Inside::Nothing, Inside::Text);
        }
        let wait = REST.saturating_sub(self.facts.since.map_or(REST, |t| t.elapsed()));
        if !wait.is_zero() {
            ctx.request_repaint_after(wait);
            return Inside::Reading;
        }
        // De la red no se lee nada: podría tardar.
        let sel = self.pane().selection();
        let far = sel.iter().any(|e| self.is_network(&e.path));
        let (paths, mime) = (sel.iter().map(|e| e.path.clone()).collect::<Vec<_>>(), sel[0].mime);
        let read = Load::new(&self.waker, move |t| match (far, one) {
            (true, _) => None,
            (_, true) => media::brief(&paths[0], mime),
            _ => media::photo_range(&paths, t),
        });
        self.facts.reading = Some(read);
        Inside::Reading
    }
}

#[cfg(test)]
mod tests {
    use super::duration;

    #[test]
    fn lo_que_falta() {
        assert_eq!(duration(12.0), "12s");
        assert_eq!(duration(59.9), "1m 0s");
        assert_eq!(duration(340.0), "5m 40s");
        assert_eq!(duration(3600.0), "1h 0m");
        assert_eq!(duration(7500.0), "2h 5m");
    }
}
