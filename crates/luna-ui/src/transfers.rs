//! Transferencias activas. La ventana toma muestras aunque el panel esté cerrado.
use crate::app::LunaApp;
use crate::lineicons::{self, Icon};
use crate::theme::{alpha, mix};
use crate::widgets::{drop_frame, drop_place, flat_button, line, Look};
use egui::{pos2, vec2, Align2, Area, Id, Order, Rect, RichText, ScrollArea, Sense, Shape, Stroke, Ui};
use luna_core::bg::Cancel;
use luna_core::format;
use luna_core::i18n::{tr, trf};
use luna_core::ops::Progress;
use luna_core::remote::{is_remote_path, RemoteLocation};
use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

pub(crate) const TAB: u8 = 3;
// Mantener ocultas las transferencias breves en todas las barras y en el panel.
pub(crate) fn visible(progress: &Progress, elapsed: Duration) -> bool {
    progress.transfer.is_none() || elapsed >= Duration::from_millis(500)
}

const WINDOW: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_millis(250);

#[derive(Default)]
struct Rates {
    points: VecDeque<(Instant, f64)>,
    samples: VecDeque<(Instant, u64)>,
}

impl Rates {
    fn sample(&mut self, now: Instant, bytes: u64) {
        if let Some(&(at, previous)) = self.samples.back() {
            let dt = now.duration_since(at);
            if bytes < previous || dt > WINDOW {
                self.points.clear();
                self.samples.clear();
            } else if dt < STEP {
                return;
            } else {
                let rate = (bytes - previous) as f64 / dt.as_secs_f64();
                self.points.push_back((now, rate));
                while self.points.front().is_some_and(|(t, _)| now.duration_since(*t) > WINDOW) {
                    self.points.pop_front();
                }
            }
        }
        // Ventana por tiempo real: el intervalo entre repintados no es constante.
        self.samples.push_back((now, bytes));
        while self.samples.len() > 2 && now.duration_since(self.samples[1].0) >= Duration::from_secs(4) {
            self.samples.pop_front();
        }
    }

    fn mean(&self) -> Option<f64> {
        let &(now, done) = self.samples.back()?;
        let &(at, start) = self.samples.front()?;
        if done <= start || self.samples.iter().rev().take_while(|(_, n)| *n == done)
            .any(|(t, _)| now.duration_since(*t) >= Duration::from_secs(2)) {
            return None;
        }
        Some((done - start) as f64 / now.duration_since(at).as_secs_f64())
    }

    fn speed(&self) -> f64 {
        self.points.back().map_or(0.0, |p| p.1)
    }
}

struct Row {
    id: u64,
    progress: Progress,
    cancel: Cancel,
    rates: Rates,
}

impl Row {
    fn eta(&self) -> Option<f64> {
        let p = &self.progress;
        if p.counting || p.bytes_total == 0 || self.cancel.is_cancelled() {
            return None;
        }
        let left = p.bytes_total.saturating_sub(p.bytes_done);
        if left == 0 { return Some(0.0); }
        Some(left as f64 / self.rates.mean()?)
    }
}

pub(crate) fn time_left(eta: Option<f64>) -> String {
    match eta {
        Some(0.0) => tr("Finalizando…"),
        Some(secs) => crate::statusbar::duration(secs),
        None => tr("Calculando…"),
    }
}

#[derive(Default)]
pub(crate) struct Transfers {
    rows: Vec<Row>,
    pub(crate) open: bool,
    /// Dónde está el botón (arriba o abajo) del que cuelga la ventanita.
    pub(crate) anchor: Option<Rect>,
    pub(crate) from_bottom: bool,
}

impl Transfers {
    pub(crate) fn update(&mut self, jobs: &[(u64, Progress, Cancel)], now: Instant) {
        self.rows.retain(|row| jobs.iter().any(|(id, p, _)| *id == row.id && p.transfer.is_some()));
        for (id, p, cancel) in jobs {
            if p.transfer.is_none() {
                continue;
            }
            let row = if let Some(row) = self.rows.iter_mut().find(|row| row.id == *id) {
                row.progress.clone_from(p);
                row
            } else {
                self.rows.push(Row { id: *id, progress: p.clone(), cancel: cancel.clone(), rates: Rates::default() });
                self.rows.last_mut().unwrap()
            };
            row.rates.sample(now, p.bytes_done);
        }
        if self.rows.is_empty() {
            self.open = false;
            self.anchor = None;
        }
    }

    pub(crate) fn active(&self) -> bool {
        !self.rows.is_empty()
    }

    fn fraction(&self) -> Option<f32> {
        let (mut done, mut total) = (0.0, 0.0);
        for row in &self.rows {
            let p = &row.progress;
            if p.counting || p.bytes_total == 0 {
                return None;
            }
            done += p.bytes_done.min(p.bytes_total) as f64;
            total += p.bytes_total as f64;
        }
        (total > 0.0).then(|| (done / total) as f32)
    }

    pub(crate) fn time_for(&self, id: u64) -> Option<String> {
        self.rows.iter().find(|row| row.id == id).map(|row| time_left(row.eta()))
    }

    /// El resumen compacto de las transferencias: lo hecho del total (ficheros, o bytes si no
    /// se cuentan ficheros), la velocidad total en bytes por segundo y lo que falta (segundos),
    /// por la velocidad, si se puede estimar.
    pub(crate) fn summary(&self) -> (String, f64, Option<f64>) {
        let (mut files_done, mut files_total, mut bytes_done, mut bytes_total) = (0u64, 0u64, 0u64, 0u64);
        for row in &self.rows {
            let p = &row.progress;
            files_done += p.files_done;
            files_total += p.files_total;
            bytes_done += p.bytes_done;
            bytes_total += p.bytes_total;
        }
        let amount = if files_total > 0 {
            format!("{files_done}/{files_total}")
        } else if bytes_total > 0 {
            format!("{} / {}", format::size(bytes_done as i64, true), format::size(bytes_total as i64, true))
        } else {
            String::new()
        };
        let speed = self.rows.iter().map(|r| r.rates.speed()).sum();
        // Las transferencias avanzan en paralelo. La última en acabar marca el tiempo total.
        let eta = self.rows.iter().try_fold(0.0_f64, |longest, row| Some(longest.max(row.eta()?)));
        (amount, speed, eta)
    }
}

impl LunaApp {
    pub(crate) fn transfer_button(&mut self, ui: &mut Ui, r: Rect, spot: &'static str) {
        let lk = self.look();
        let open = self.transfers.open;
        crate::spots::mark(spot, r);
        let resp = ui.interact(r, Id::unique(spot), Sense::click());
        if open || resp.hovered() {
            ui.painter().rect_filled(r, lk.rad(r.height()), lk.raised);
        }
        let center = r.center();
        let radius = r.width().min(r.height()) * 0.40;
        let width = (radius * 0.18).max(1.6);
        let fraction = self.transfers.fraction();
        ui.painter().circle_stroke(center, radius, Stroke::new(width, mix(lk.surface, lk.muted, 0.4)));
        let start = if fraction.is_some() { -0.25 } else { ui.input(|i| i.time.fract()) as f32 };
        let arc = fraction.unwrap_or(0.24);
        if arc > 0.0 {
            let points = (0..=48).map(|i| {
                let angle = std::f32::consts::TAU * (start + arc * i as f32 / 48.0);
                center + vec2(angle.cos(), angle.sin()) * radius
            }).collect();
            ui.painter().add(Shape::line(points, Stroke::new(width, lk.accent)));
        }
        lineicons::draw(ui.painter(), center, radius * 1.32, Icon::Downloads, lk.fg);
        if resp.clicked() {
            self.transfers.open = !open;
            self.transfers.from_bottom = false;
        }
        if !self.transfers.from_bottom {
            self.transfers.anchor = Some(r);
        }
        let title = tr("Transferencias");
        resp.on_hover_text(fraction.map_or_else(|| title.clone(), |f| format!("{title} · {} %", percent(f))));
    }

    /// La ventanita de transferencias, colgada del botón que la abrió (el icono de arriba o el
    /// aviso de abajo): debajo o, si ahí no cabe, encima; se cierra al pulsar fuera o con Esc.
    pub(crate) fn transfers_popup(&mut self, ui: &mut Ui) {
        let Some(button) = self.transfers.anchor else { return };
        if !self.transfers.open {
            return;
        }
        let lk = self.look();
        let ctx = ui.ctx().clone();
        let screen = ctx.content_rect();
        let width = (400.0 * lk.k()).clamp(320.0, 560.0).min((screen.width() - 16.0).max(1.0));
        let want = (lk.size * 26.0 * self.transfers.rows.len() as f32).max(340.0);
        let (_, pivot, room) = drop_place(&ctx, button, want);
        let below = pivot == Align2::LEFT_TOP;
        // Pegada al borde del botón que mira al centro de la ventana, sin salirse.
        let left = if button.center().x > screen.center().x { button.right() - width } else { button.left() };
        let x = left.max(screen.left() + 8.0).min(screen.right() - 8.0 - width);
        let pos = if below { pos2(x, button.bottom() + 4.0) } else { pos2(x, button.top() - 4.0) };
        let pivot = if below { Align2::LEFT_TOP } else { Align2::LEFT_BOTTOM };
        let area = Area::new(Id::unique("transferencias-desplegable"))
            .order(Order::Tooltip)
            .pivot(pivot)
            .fixed_pos(pos)
            .show(&ctx, |ui| {
                let inset = (12.0 * lk.k()).round();
                drop_frame(&lk).inner_margin(inset).show(ui, |ui| {
                    ui.set_width((width - 2.0 * inset - 2.0).max(1.0));
                    let h = (room - 2.0 * inset - 2.0).max(50.0);
                    self.transfer_list(ui, h);
                });
            });
        if crate::widgets::closes(&ctx, area.response.rect, button) {
            self.transfers.open = false;
            self.transfers.anchor = None;
        }
    }

    pub(crate) fn transfers_panel(&mut self, ui: &mut Ui) {
        let lk = self.look();
        if !self.transfers.active() {
            ui.label(RichText::new(tr("No hay transferencias activas.")).color(lk.muted));
            if ui.link(tr("Historial de operaciones")).clicked() {
                self.side_tab = 2;
            }
            return;
        }
        self.transfer_list(ui, ui.available_height());
    }

    fn transfer_list(&self, ui: &mut Ui, height: f32) {
        let lk = self.look();
        ScrollArea::vertical().id_salt("transferencias").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            for (i, row) in self.transfers.rows.iter().enumerate() {
                if i > 0 {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);
                }
                ui.push_id(row.id, |ui| {
                    ui.set_width(ui.available_width());
                    card(ui, &lk, row);
                });
            }
        });
    }
}

fn percent(f: f32) -> u32 {
    (f.clamp(0.0, 1.0) * 100.0).floor() as u32
}

fn speed(rate: f64) -> String {
    format!("{}/s", format::size(rate.round() as i64, true))
}

fn path_text(path: &Path) -> String {
    RemoteLocation::from_path(path).map_or_else(|| path.display().to_string(), |at| {
        format!("{}://{}{}", at.server.protocol.scheme(), at.server.authority(), at.path)
    })
}

fn card(ui: &mut Ui, lk: &Look, row: &Row) {
    let p = &row.progress;
    let Some(file) = &p.transfer else { return };
    let kind = if file.moving {
        tr("Moviendo")
    } else if is_remote_path(&file.source) && !is_remote_path(&file.destination) {
        tr("Descargando")
    } else if is_remote_path(&file.destination) && !is_remote_path(&file.source) {
        tr("Subiendo")
    } else {
        tr("Copiando")
    };
    let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), lk.size * 1.6), Sense::hover());
    let close = Rect::from_min_size(pos2(header.right() - header.height(), header.top()), vec2(header.height(), header.height()));
    crate::spots::mark("cancelar-transferencia", close);
    let btn = flat_button(ui, lk, close, ui.scope_id().with("cancelar"), Icon::Close, false);
    if btn.on_hover_text(tr("Cancelar")).clicked() {
        row.cancel.cancel();
    }
    let status = if row.cancel.is_cancelled() {
        tr("Cancelando…")
    } else {
        crate::statusbar::fraction(p).map_or_else(|| tr("Calculando…"), |f| format!("{} %", percent(f)))
    };
    let right = close.left() - 8.0;
    let size = ui.painter().text(pos2(right, header.center().y), Align2::RIGHT_CENTER, status, lk.bold(1.0), lk.accent);
    line(ui.painter(), header.left_center(), size.left() - header.left() - 8.0, &kind, lk.bold(1.04), lk.fg);
    let source = path_text(&file.source);
    let dest = path_text(&file.destination);
    let name = RemoteLocation::from_path(&file.source).map(|at| at.name().to_owned())
        .or_else(|| file.source.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
    ui.add(egui::Label::new(RichText::new(&name).font(lk.font(0.94)).color(lk.fg)).truncate()).on_hover_text(&name);
    ui.add_space(4.0);
    let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0 * lk.k()), Sense::hover());
    let fraction = crate::statusbar::fraction(p);
    ui.painter().rect_filled(track, 3.0, lk.raised);
    if let Some(f) = fraction {
        if f > 0.0 {
            ui.painter().rect_filled(Rect::from_min_size(track.min, vec2(track.width() * f, track.height())), 3.0, lk.accent);
        }
    } else {
        let t = ui.input(|i| i.time.fract()) as f32;
        let bar = Rect::from_min_size(track.min + vec2(track.width() * (1.3 * t - 0.3), 0.0), vec2(track.width() * 0.3, track.height()));
        ui.painter().rect_filled(bar.intersect(track), 3.0, lk.accent);
    }
    if p.bytes_total > 0 {
        let amount = format!("{} / {}", format::size(p.bytes_done as i64, true), format::size(p.bytes_total as i64, true));
        ui.label(RichText::new(amount).font(lk.font(0.88)).color(lk.muted));
    }
    ui.add_space(6.0);
    let time = time_left(row.eta());
    let rate = row.rates.speed();
    ui.columns(2, |cols| {
        cols[0].label(RichText::new(tr("Velocidad")).font(lk.font(0.86)).color(lk.muted));
        cols[0].label(RichText::new(speed(rate)).font(lk.bold(1.06)).color(lk.fg))
            .on_hover_text(trf("Velocidad: %1", &[&format!("{} B/s", rate.round() as u64)]));
        cols[1].label(RichText::new(tr("Tiempo restante")).font(lk.font(0.86)).color(lk.muted));
        cols[1].label(RichText::new(time).font(lk.bold(1.06)).color(lk.fg));
    });
    ui.add_space(4.0);
    chart(ui, lk, &row.rates);
    ui.add_space(6.0);
    egui::Grid::new(ui.scope_id().with("rutas")).num_columns(2).spacing(vec2(12.0, 5.0)).show(ui, |ui| {
        for (label, path) in [(tr("Origen"), source), (tr("Destino"), dest)] {
            ui.label(RichText::new(label).font(lk.font(0.88)).color(lk.muted));
            ui.add(egui::Label::new(RichText::new(&path).font(lk.font(0.88)).color(lk.fg)).truncate().selectable(true)).on_hover_text(&path);
            ui.end_row();
        }
    });
}

fn chart(ui: &mut Ui, lk: &Look, rates: &Rates) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0 * lk.k()), Sense::hover());
    crate::spots::mark("gráfica-transferencia", rect);
    let painter = ui.painter_at(rect);
    let span = match (rates.points.front(), rates.points.back()) {
        (Some((first, _)), Some((last, _))) => last.duration_since(*first).as_secs_f32().ceil().clamp(5.0, WINDOW.as_secs_f32()),
        _ => 5.0,
    };
    let peak = rates.points.iter().map(|p| p.1).fold(0.0_f64, f64::max);
    let color = lk.accent;
    painter.rect_filled(rect, lk.rad(rect.height()), mix(lk.surface, color, 0.055));
    let grid = Stroke::new(1.0, alpha(color, 42));
    for i in 1..8 {
        painter.vline(rect.left() + rect.width() * i as f32 / 8.0, rect.y_range(), grid);
    }
    for i in 1..4 {
        painter.hline(rect.x_range(), rect.top() + rect.height() * i as f32 / 4.0, grid);
    }
    let plot = rect.shrink(3.0);
    if let Some(&(now, _)) = rates.points.back() {
        let mut points = Vec::with_capacity(rates.points.len());
        for &(t, value) in &rates.points {
            let x = plot.right() - plot.width() * now.duration_since(t).as_secs_f32() / span;
            let y = plot.bottom() - plot.height() * 0.88 * (value / peak.max(1.0)) as f32;
            points.push(pos2(x, y));
        }
        // Una sola malla evita costuras verticales entre las muestras.
        let mut fill = egui::Mesh::default();
        for (i, &point) in points.iter().enumerate() {
            fill.colored_vertex(point, alpha(color, 100));
            fill.colored_vertex(pos2(point.x, plot.bottom()), alpha(color, 30));
            if i > 0 {
                let j = (i * 2) as u32;
                fill.add_triangle(j - 2, j - 1, j);
                fill.add_triangle(j, j - 1, j + 1);
            }
        }
        painter.add(Shape::mesh(fill));
        painter.circle_filled(*points.last().unwrap(), 2.8, color);
        if points.len() > 1 {
            painter.add(Shape::line(points, Stroke::new(1.8, color)));
        }
    }
    response.on_hover_text(trf("Máximo: %1", &[&speed(peak)]));
    let (axis, _) = ui.allocate_exact_size(vec2(ui.available_width(), lk.size), Sense::hover());
    ui.painter().text(axis.left_center(), Align2::LEFT_CENTER, format!("−{span:.0} s"), lk.font(0.78), lk.muted);
    ui.painter().text(axis.right_center(), Align2::RIGHT_CENTER, tr("Ahora"), lk.font(0.78), lk.muted);
}

#[cfg(test)]
pub(crate) fn example(app: &mut LunaApp) {
    use luna_core::{bg::TransferFile, ops::JobHandle};
    let now = Instant::now();
    let mut progress = Progress {
        title: trf("Copiando %1", &["película.mkv"]),
        files_done: 3, files_total: 5,
        transfer: Some(TransferFile {
            source: "/home/luna/Vídeos/película.mkv".into(),
            destination: "/media/Disco/Cine/película.mkv".into(),
            moving: false,
        }.into()),
        ..Default::default()
    };
    let cancel = Cancel::default();
    for i in 0..=100 {
        let t = i as f64;
        progress.bytes_done += ((88.0 + 13.0 * (t * 0.18).sin() + 6.0 * (t * 0.9).sin()) * 262_144.0) as u64;
        app.transfers.update(&[(37, progress.clone(), cancel.clone())], now - STEP * (100 - i));
    }
    progress.bytes_total = progress.bytes_done * 100 / 64;
    app.jobs.push(JobHandle { id: 37, started: now - Duration::from_secs(25), progress: std::sync::Mutex::new(progress).into(), cancel, owner: 0 });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keys_tests::Win, spots};
    use luna_core::bg::TransferFile;

    #[test]
    fn velocidad_y_ventana_acotada() {
        let mut rates = Rates::default();
        let now = Instant::now();
        for i in 0..=200 {
            rates.sample(now + STEP * i, u64::from(i) * 2_621_440);
        }
        assert_eq!(rates.points.len(), 121);
        assert_eq!(speed(rates.speed()), "10 MiB/s");
        rates.sample(now + STEP * 201, 200 * 2_621_440);
        assert_eq!(rates.speed(), 0.0);
        rates.sample(now + STEP * 202, 5);
        assert!(rates.points.is_empty());
    }

    #[test]
    fn anillo_ponderado_y_trabajos_rapidos() {
        let mut transfers = Transfers::default();
        let p = |bytes_done, bytes_total| Progress {
            bytes_done, bytes_total,
            transfer: Some(TransferFile { source: "a".into(), destination: "b".into(), moving: false }.into()),
            ..Default::default()
        };
        let mut jobs = [(1, p(25, 100), Cancel::default()), (2, p(675, 900), Cancel::default())];
        let now = Instant::now();
        assert!(!visible(&jobs[0].1, Duration::from_millis(499)));
        assert!(visible(&jobs[0].1, Duration::from_millis(500)));
        assert!(visible(&Progress::default(), Duration::ZERO));
        transfers.update(&jobs, now);
        assert_eq!(transfers.fraction(), Some(0.7));
        jobs[0].1.counting = true;
        transfers.update(&jobs, now);
        assert_eq!(transfers.fraction(), None);
        transfers.update(&jobs[1..], now);
        assert_eq!(transfers.fraction(), Some(0.75));
    }

    #[test]
    fn resumen_ficheros_y_bytes() {
        let mut transfers = Transfers::default();
        let p = |files_done, files_total, bytes_done, bytes_total| Progress {
            files_done, files_total, bytes_done, bytes_total,
            transfer: Some(TransferFile { source: "a".into(), destination: "b".into(), moving: false }.into()),
            ..Default::default()
        };
        let jobs = [(1, p(3, 10, 30, 100), Cancel::default()), (2, p(2, 5, 60, 50), Cancel::default())];
        let now = Instant::now();
        transfers.update(&jobs, now);
        // Con totales de ficheros, se resumen los ficheros; la velocidad aún no tiene muestras.
        let (amount, speed, eta) = transfers.summary();
        assert_eq!(amount, "5/15");
        assert_eq!(speed, 0.0);
        assert_eq!(eta, None);
        // Sin totales de ficheros, se cae a los bytes (en base binaria).
        let jobs = [(1, p(3, 0, 0, 0), Cancel::default())];
        transfers.update(&jobs, now);
        assert_eq!(transfers.summary().0, "");
    }

    #[test]
    fn resumen_estima_lo_que_falta() {
        let mut transfers = Transfers::default();
        let p = |bytes_done, bytes_total| Progress {
            bytes_done, bytes_total,
            transfer: Some(TransferFile { source: "a".into(), destination: "b".into(), moving: false }.into()),
            ..Default::default()
        };
        let now = Instant::now();
        transfers.update(&[(1, p(100, 1000), Cancel::default())], now);
        // Dos segundos después van 200 bytes más → 100 B/s; faltan 700 B → 7 s.
        transfers.update(&[(1, p(300, 1000), Cancel::default())], now + Duration::from_secs(2));
        let (_, speed, eta) = transfers.summary();
        assert_eq!(speed, 100.0);
        assert_eq!(eta, Some(7.0));
    }

    #[test]
    fn tiempo_en_paralelo_pausa_y_reanudacion() {
        let mut transfers = Transfers::default();
        let now = Instant::now();
        let job = |id, bytes_done| (id, Progress {
            bytes_done, bytes_total: 1_000,
            transfer: Some(TransferFile { source: "a".into(), destination: "b".into(), moving: false }.into()),
            ..Default::default()
        }, Cancel::default());
        transfers.update(&[job(1, 0), job(2, 0)], now);
        transfers.update(&[job(1, 100), job(2, 500)], now + Duration::from_secs(1));
        assert_eq!(transfers.time_for(1).as_deref(), Some("9s"));
        assert_eq!(transfers.time_for(2).as_deref(), Some("1s"));
        assert_eq!(transfers.summary().2, Some(9.0));
        transfers.update(&[job(1, 100), job(2, 900)], now + Duration::from_secs(3));
        assert_eq!(transfers.summary().2, None);
        transfers.update(&[job(1, 400)], now + Duration::from_secs(4));
        assert_eq!(transfers.summary().2, Some(6.0));
        transfers.update(&[job(1, 1_000)], now + Duration::from_secs(5));
        assert_eq!(transfers.summary().2, Some(0.0));
    }

    #[test]
    fn descarga_con_el_tema_de_escritorio_y_la_barra_oculta() {
        let mut w = Win::new(&["a.txt"]);
        let dir = w.tmp.path().join("tema");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("colors.toml"), "background = \"#05182e\"\nforeground = \"#f6dcac\"\n").unwrap();
        w.app.desktop_theme = crate::themes::folder_theme(&dir);
        w.app.s.theme = crate::themes::SYSTEM.into();
        w.app.s.sidebar_visible = false;
        w.app.restyle(&w.ctx.clone());
        example(&mut w.app);
        let remote = "sftp://ana@equipo/cine/toma%201.mkv";
        w.app.jobs[0].progress.lock().unwrap().transfer = Some(TransferFile {
            source: remote.into(), destination: "/tmp/toma 1.mkv".into(), moving: false,
        }.into());
        w.send(vec![]);
        w.click(spots::one("cabecera-transferencias").center());
        assert!(w.sees("Descargando"));
        assert!(w.sees("toma 1.mkv"));
        assert_eq!(path_text(Path::new(remote)), "sftp://ana@equipo/cine/toma 1.mkv");
        assert!(spots::one("gráfica-transferencia").is_positive());
        w.app.jobs.clear();
    }

    #[test]
    fn abrir_y_cancelar_desde_la_barra_superior() {
        let mut w = Win::new(&["a.txt"]);
        w.app.s.sidebar_visible = false;
        example(&mut w.app);
        w.send(vec![]);
        w.click(spots::one("cabecera-transferencias").center());
        assert!(w.app.transfers.open);
        assert!(w.sees("Tiempo restante"));
        assert!(w.sees("64 %"));
        assert!(w.sees("película.mkv"));
        assert!(w.sees("Destino"));
        assert!(w.sees("Origen"));
        assert!(spots::one("gráfica-transferencia").is_positive());
        w.click(spots::one("cancelar-transferencia").center());
        assert!(w.app.jobs[0].cancel.is_cancelled());
        w.app.jobs.clear();
        w.send(vec![]);
        assert!(!w.app.transfers.open);
        assert!(spots::all("cabecera-transferencias").is_empty());
    }

    #[test]
    fn aviso_abajo_abre_la_ventanita() {
        let mut w = Win::new(&["a.txt"]);
        w.app.s.transfer_indicator = luna_core::settings::TransferIndicator::Bottom;
        example(&mut w.app);
        w.send(vec![]);
        // Arriba no hay icono; abajo, el aviso con el trabajo en marcha.
        assert!(spots::all("cabecera-transferencias").is_empty());
        assert!(w.sees("Copiando película.mkv"));
        // Al pulsar el aviso se abre la misma ventanita.
        w.click(spots::one("trabajo").center());
        assert!(w.app.transfers.open);
        assert!(w.sees("Tiempo restante"));
        assert!(w.sees("64 %"));
        assert!(w.sees("película.mkv"));
        assert!(w.sees("Destino"));
        assert!(spots::one("gráfica-transferencia").is_positive());
        w.app.jobs.clear();
        w.send(vec![]);
        assert!(!w.app.transfers.open);
    }

    #[test]
    fn icono_arriba_y_resumen_abajo() {
        let mut w = Win::new(&["a.txt"]);
        w.app.s.transfer_indicator = luna_core::settings::TransferIndicator::Both;
        example(&mut w.app);
        w.send(vec![]);
        // Arriba está el icono y abajo el resumen (no el aviso completo de cada trabajo).
        assert!(spots::one("cabecera-transferencias").is_positive());
        assert!(spots::one("resumen-transferencias").is_positive());
        assert!(spots::all("trabajo").is_empty());
        assert!(w.send(vec![]).iter().any(|(s, _)| s.starts_with("3/5 · ") && s.contains("faltan")));
        // El resumen también abre la ventanita.
        w.click(spots::one("resumen-transferencias").center());
        assert!(w.app.transfers.open);
        assert!(w.sees("Tiempo restante"));
        assert!(w.sees("64 %"));
        assert!(w.sees("película.mkv"));
        w.app.jobs.clear();
        w.send(vec![]);
        assert!(!w.app.transfers.open);
    }
}
