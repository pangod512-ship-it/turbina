//! Pestaña Equipo: componentes detectados y ajuste de inicio con Windows.

use eframe::egui::{self, RichText, Ui};

use super::widgets::{self, card, fmt_bytes, fmt_ghz, Task, OK, WARN};
use super::Shared;
use crate::sys::{self, HardwareInfo};

#[derive(Default)]
pub struct EquipoTab {
    info: Option<HardwareInfo>,
    detect: Option<Task<HardwareInfo>>,
    autostart: Option<bool>,
    autostart_task: Option<Task<anyhow::Result<bool>>>,
}

impl EquipoTab {
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let ctx = ui.ctx().clone();

        // Se detecta al abrir la pestaña por primera vez (no al arrancar minimizado).
        let detect = self.detect.get_or_insert_with(Task::idle);
        if self.info.is_none() && !detect.is_running() {
            detect.start(&ctx, sys::hardware::detect);
        }
        if let Some(r) = detect.poll() {
            match r {
                Ok(i) => self.info = Some(i),
                Err(()) => sh.error(widgets::ERR_THREAD),
            }
        }

        let task = self.autostart_task.get_or_insert_with(Task::idle);
        if self.autostart.is_none() && !task.is_running() {
            task.start(&ctx, || Ok(sys::autostart::is_enabled()));
        }
        if let Some(r) = task.poll() {
            if let Some(v) = sh.take(r) {
                self.autostart = Some(v);
            }
        }
        let busy = task.is_running();

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            widgets::title(ui, "Equipo");
            ui.label(widgets::muted("Componentes detectados automáticamente en este equipo."));

            card(ui, |ui| {
                ui.label(RichText::new("Inicio con Windows").size(16.0).strong());
                ui.label(widgets::muted(
                    "Abre Turbina minimizado y con permisos de administrador al iniciar sesión, sin el aviso de UAC.",
                ));
                ui.horizontal(|ui| {
                    let mut on = self.autostart.unwrap_or(false);
                    let can = sh.elevated && !busy && self.autostart.is_some();
                    let r = ui.add_enabled_ui(can, |ui| widgets::toggle(ui, &mut on)).inner;
                    if r.changed() {
                        self.autostart = None;
                        if let Some(t) = self.autostart_task.as_mut() {
                            t.start(&ctx, move || sys::autostart::set_enabled(on).map(|_| on));
                        }
                    }
                    if busy {
                        ui.spinner();
                    } else if self.autostart == Some(true) {
                        ui.label(RichText::new("Activado").color(OK));
                    } else {
                        ui.label(widgets::muted("Desactivado"));
                    }
                    if !sh.elevated {
                        ui.label(RichText::new("Requiere administrador").color(WARN).small());
                    }
                });
            });

            let Some(h) = self.info.clone() else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Detectando componentes…");
                });
                return;
            };

            card(ui, |ui| {
                section(ui, "Equipo");
                row(ui, "Fabricante", &h.manufacturer);
                row(ui, "Modelo", &h.model);
                if !h.motherboard.is_empty() {
                    row(ui, "Placa base", &h.motherboard);
                }
                row(ui, "Sistema", &h.os);
                match sys::hardware::battery() {
                    Some(b) => row(
                        ui,
                        "Batería",
                        &format!("{} %{}", b.percent, if b.charging { " · conectado" } else { " · con batería" }),
                    ),
                    None => row(ui, "Batería", "No tiene (equipo de escritorio)"),
                }
            });

            card(ui, |ui| {
                section(ui, "Procesador y memoria");
                row(ui, "CPU", &h.cpu_name);
                row(
                    ui,
                    "Núcleos",
                    &format!("{} núcleos / {} hilos · base {}", h.cpu_cores_physical, h.cpu_threads, fmt_ghz(h.cpu_base_mhz)),
                );
                row(ui, "RAM", &fmt_bytes(h.ram_total_bytes));
            });

            card(ui, |ui| {
                section(ui, "Gráficos");
                if h.gpus.is_empty() {
                    ui.label(widgets::muted("No se detectó ninguna GPU."));
                }
                for g in &h.gpus {
                    let vram = if g.vram_bytes > 0 { format!(" · {} VRAM", fmt_bytes(g.vram_bytes)) } else { String::new() };
                    row(ui, "GPU", &format!("{}{vram}", g.name));
                }
            });

            card(ui, |ui| {
                section(ui, "Almacenamiento");
                for d in &h.disks {
                    let extra = if d.removable { " · extraíble" } else { "" };
                    row(
                        ui,
                        &d.mount,
                        &format!("{} · {} · {}{extra}", if d.name.is_empty() { "Disco" } else { &d.name }, d.kind, fmt_bytes(d.total_bytes)),
                    );
                }
            });
        });
        // La batería cambia con el tiempo: refresco suave mientras se ve la pestaña.
        ctx.request_repaint_after(std::time::Duration::from_secs(5));
    }
}

fn section(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(16.0).strong());
    ui.add_space(2.0);
}

fn row(ui: &mut Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.add_sized([120.0, 20.0], egui::Label::new(widgets::muted(key)));
        ui.label(value);
    });
}
