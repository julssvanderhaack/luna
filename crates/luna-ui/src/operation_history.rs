//! Operaciones terminadas de la ventana, mostradas en el panel lateral.

use crate::app::LunaApp;
use chrono::{DateTime, Local};
use egui::{CollapsingHeader, RichText, ScrollArea, Ui};
use luna_core::i18n::{tr, trf};
use luna_core::ops::{self, JobResult};
use std::path::PathBuf;

pub(crate) struct Operation {
    id: u64,
    time: DateTime<Local>,
    title: String,
    detail: String,
    paths: Vec<(PathBuf, PathBuf)>,
    errors: Vec<String>,
}

impl LunaApp {
    pub(crate) fn record_job(&mut self, job: &JobResult) {
        let detail = if job.cancelled {
            tr("Cancelado.")
        } else if !job.errors.is_empty() {
            tr("Hubo problemas")
        } else {
            tr("Terminado")
        };
        let title = ops::title(&job.spec);
        self.record_operation(title, detail, job.pairs.clone(), job.errors.clone());
    }

    pub(crate) fn record_operation(
        &mut self,
        title: String,
        detail: String,
        paths: Vec<(PathBuf, PathBuf)>,
        errors: Vec<String>,
    ) {
        let id = self.operation_history.front().map_or(0, |last| last.id + 1);
        self.operation_history.push_front(Operation { id, time: Local::now(), title, detail, paths, errors });
        self.operation_history.truncate(100);
    }

    pub(crate) fn operations_panel(&self, ui: &mut Ui) {
        let lk = self.look();
        if self.operation_history.is_empty() {
            ui.label(RichText::new(tr("Todavía no hay operaciones.")).color(lk.muted));
            return;
        }

        ScrollArea::vertical().id_salt("historial-operaciones").auto_shrink([false, false]).show(ui, |ui| {
            for op in &self.operation_history {
                let timestamp = op.time.format("%d/%m %H:%M:%S").to_string();
                let color = if op.errors.is_empty() { lk.muted } else { lk.pal.red };
                CollapsingHeader::new(&op.title).id_salt(op.id).show(ui, |ui| {
                    if !op.paths.is_empty() {
                        ui.label(trf("%1 elementos", &[&op.paths.len().to_string()]));
                    }
                    for (source, destination) in &op.paths {
                        let path = if source.as_os_str().is_empty() || source == destination {
                            destination.display().to_string()
                        } else if destination.as_os_str().is_empty() {
                            source.display().to_string()
                        } else {
                            format!("{} → {}", source.display(), destination.display())
                        };
                        ui.add(egui::Label::new(path).wrap().selectable(true));
                    }
                    for error in &op.errors {
                        ui.label(RichText::new(error).color(lk.pal.red));
                    }
                });
                ui.label(RichText::new(format!("{timestamp} · {}", op.detail)).font(lk.font(0.85)).color(color));
                ui.separator();
            }
        });
    }
}
