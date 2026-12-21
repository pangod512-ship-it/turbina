//! Pestaña Limpieza.

use eframe::egui::{self, RichText, Ui};

use super::widgets::{self, card, fmt_bytes, Task, OK, WARN};
use super::{confirm_modal, Shared};
use crate::sys::{self, CleanReport, CleanupTarget};

#[derive(Default)]
pub struct CleanupTab {
    targets: Vec<CleanupTarget>,
    selected: Vec<bool>,
    scanned: bool,
    report: Option<CleanReport>,
    confirming: bool,
    scan: Option<Task<anyhow::Result<Vec<CleanupTarget>>>>,
    clean: Option<Task<anyhow::Result<CleanReport>>>,
}

impl CleanupTab {
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let ctx = ui.ctx().clone();
        let scan = self.scan.get_or_insert_with(Task::idle);
        let clean = self.clean.get_or_insert_with(Task::idle);

        if let Some(r) = scan.poll() {
            if let Some(v) = sh.take(r) {
                self.selected = v.iter().map(|t| !t.requires_admin || sh.elevated).collect();
                self.targets = v;
                self.scanned = true;
            }
        }
        if let Some(r) = clean.poll() {
            if let Some(rep) = sh.take(r) {
                self.report = Some(rep);
            }
            // Re-analiza para mostrar los tamaños actualizados.
            scan.start(&ctx, sys::cleanup::scan);
        }
        let busy = scan.is_running() || clean.is_running();

        ui.horizontal(|ui| {
            widgets::title(ui, "Limpieza");
            if busy {
                ui.spinner();
            }
        });
        ui.label(widgets::muted("Archivos temporales y cachés que se pueden borrar con seguridad."));

        let total: u64 = self
            .targets
            .iter()
            .zip(&self.selected)
            .filter(|(_, s)| **s)
            .map(|(t, _)| t.size_bytes)
            .sum();
        let any = self.selected.iter().any(|s| *s);

        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, egui::Button::new("Analizar")).clicked() {
                self.report = None;
                if let Some(t) = self.scan.as_mut() {
                    t.start(&ctx, sys::cleanup::scan);
                }
            }
            if ui
                .add_enabled(!busy && any, widgets::accent_button("Limpiar"))
                .clicked()
            {
                self.confirming = true;
            }
            if self.scanned {
                ui.label(RichText::new(format!("Seleccionado: {}", fmt_bytes(total))).strong());
            }
        });

        if let Some(r) = &self.report {
            card(ui, |ui| {
                ui.label(RichText::new(format!("Liberados {}", fmt_bytes(r.freed_bytes))).color(OK).strong().size(16.0));
                ui.label(widgets::muted(&format!(
                    "{} archivos eliminados · {} omitidos (en uso)",
                    r.files_deleted, r.files_skipped
                )));
            });
        }

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if !self.scanned && !busy {
                ui.label("Pulsa «Analizar» para buscar archivos innecesarios.");
            }
            for (i, t) in self.targets.iter().enumerate() {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        let locked = t.requires_admin && !sh.elevated;
                        if locked {
                            self.selected[i] = false;
                        }
                        ui.add_enabled(!locked && !busy, egui::Checkbox::without_text(&mut self.selected[i]));
                        ui.vertical(|ui| {
                            ui.label(RichText::new(t.label).strong().size(15.0));
                            ui.label(widgets::muted(t.description));
                            if t.requires_admin {
                                ui.label(RichText::new("Requiere administrador").color(WARN).small());
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(fmt_bytes(t.size_bytes)).strong());
                                ui.label(widgets::muted(&format!("{} archivos", t.file_count)));
                            });
                        });
                    });
                });
            }
        });

        if self.confirming {
            let body = format!(
                "Se borran permanentemente {} de archivos. Esta acción no se puede deshacer.",
                fmt_bytes(total)
            );
            match confirm_modal(&ctx, "clean_modal", "Limpiar archivos", &body, "Borrar") {
                Some(true) => {
                    self.confirming = false;
                    let ids: Vec<&'static str> = self
                        .targets
                        .iter()
                        .zip(&self.selected)
                        .filter(|(_, s)| **s)
                        .map(|(t, _)| t.id)
                        .collect();
                    if let Some(t) = self.clean.as_mut() {
                        t.start(&ctx, move || sys::cleanup::clean(&ids));
                    }
                }
                Some(false) => self.confirming = false,
                None => {}
            }
        }
    }
}
