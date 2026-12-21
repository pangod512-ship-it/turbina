//! Pestaña Inicio: RAM, CPU, discos, tiempo encendido, botón Impulsar e historial.

use eframe::egui::{self, RichText, Ui};

use super::widgets::{self, bar, card, fmt_bytes, fmt_ghz, fmt_uptime, level_color, Task, ACCENT, BLUE, OK};
use super::Shared;
use crate::sys::{self, BoostReport};

#[derive(Default)]
pub struct HomeTab {
    boost: Option<Task<anyhow::Result<BoostReport>>>,
    last: Option<BoostReport>,
}

impl HomeTab {
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let ctx = ui.ctx().clone();
        let task = self.boost.get_or_insert_with(Task::idle);
        if let Some(r) = task.poll() {
            if let Some(rep) = sh.take(r) {
                self.last = Some(rep);
            }
        }
        let running = task.is_running();

        egui::ScrollArea::vertical().show(ui, |ui| {
            widgets::title(ui, "Inicio");
            let snap = sh.snap.clone();

            ui.columns(2, |cols| {
                card(&mut cols[0], |ui| {
                    ui.label(widgets::muted("Memoria RAM"));
                    ui.label(
                        RichText::new(format!(
                            "{} / {}",
                            fmt_bytes(snap.ram_used_bytes),
                            fmt_bytes(snap.ram_total_bytes)
                        ))
                        .size(22.0)
                        .strong(),
                    );
                    let f = frac(snap.ram_used_bytes, snap.ram_total_bytes);
                    bar(ui, f, level_color(f));
                    ui.label(widgets::muted(&format!("{:.0} % en uso", f * 100.0)));
                });
                card(&mut cols[1], |ui| {
                    ui.label(widgets::muted(&format!("CPU · {}", snap.cpu_name)));
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{:.0} %", snap.cpu_usage_pct))
                                .size(22.0)
                                .strong(),
                        );
                        let cur = if snap.cpu_current_mhz > 0 {
                            fmt_ghz(snap.cpu_current_mhz)
                        } else {
                            "— GHz".to_owned()
                        };
                        ui.label(RichText::new(cur).size(22.0).color(ACCENT));
                    });
                    bar(ui, snap.cpu_usage_pct / 100.0, level_color(snap.cpu_usage_pct / 100.0));
                    ui.label(widgets::muted(&format!(
                        "Base {} · {} núcleos / {} hilos",
                        fmt_ghz(snap.cpu_base_mhz),
                        snap.cpu_cores_physical,
                        snap.cpu_threads
                    )));
                });
            });

            card(ui, |ui| {
                ui.label(widgets::muted("Temperaturas"));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 34.0;
                    temp_item(ui, "CPU", snap.cpu_temp_c, "Sin sensor");
                    for g in &snap.gpus {
                        temp_item(ui, &short_gpu_name(&g.name), g.temp_c, "Sin dato / en reposo");
                    }
                });
            });

            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Impulsar").size(18.0).strong());
                        if running {
                            ui.label(widgets::muted("Liberando memoria…"));
                        } else if let Some(r) = &self.last {
                            let freed = r.ram_used_before.saturating_sub(r.ram_used_after);
                            ui.label(
                                RichText::new(format!("Liberados {}", fmt_mb_text(freed)))
                                    .color(OK)
                                    .strong(),
                            );
                            ui.label(widgets::muted(&format!(
                                "{} procesos optimizados{}",
                                r.processes_trimmed,
                                if r.standby_purged { " · lista standby vaciada" } else { "" }
                            )));
                        } else {
                            ui.label(widgets::muted("Libera RAM recortando procesos inactivos."));
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if running {
                            ui.spinner();
                        } else {
                            let b = egui::Button::new(
                                RichText::new("Impulsar").size(18.0).strong().color(egui::Color32::WHITE),
                            )
                            .fill(BLUE)
                            .corner_radius(12)
                            .min_size(egui::vec2(170.0, 48.0));
                            if ui.add(b).clicked() {
                                if let Some(t) = self.boost.as_mut() {
                                    t.start(&ctx, sys::memory::boost);
                                }
                            }
                        }
                    });
                });
            });

            ui.columns(2, |cols| {
                card(&mut cols[0], |ui| {
                    ui.label(widgets::muted("Discos"));
                    if snap.disks.is_empty() {
                        ui.label("Sin datos");
                    }
                    for d in &snap.disks {
                        let used = d.total_bytes.saturating_sub(d.free_bytes);
                        let f = frac(used, d.total_bytes);
                        ui.label(format!(
                            "{} {} — {} libres de {}",
                            d.mount,
                            d.name,
                            fmt_bytes(d.free_bytes),
                            fmt_bytes(d.total_bytes)
                        ));
                        bar(ui, f, level_color(f));
                    }
                });
                card(&mut cols[1], |ui| {
                    ui.label(widgets::muted("Tiempo encendido"));
                    ui.label(RichText::new(fmt_uptime(snap.uptime_secs)).size(22.0).strong());
                });
            });

            card(ui, |ui| {
                ui.label(widgets::muted("Últimos 60 s"));
                widgets::history_chart(ui, sh.cpu_hist.iter(), ACCENT, "CPU", super::HISTORY_LEN);
                widgets::history_chart(ui, sh.ram_hist.iter(), BLUE, "RAM", super::HISTORY_LEN);
            });
        });
    }
}

/// Un valor de temperatura con color según lo caliente que está.
fn temp_item(ui: &mut Ui, label: &str, temp: Option<f32>, missing: &str) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).strong());
        match temp {
            Some(t) => {
                ui.label(RichText::new(format!("{t:.0} °C")).size(24.0).strong().color(widgets::temp_color(t)));
            }
            None => {
                ui.label(RichText::new("—").size(24.0).color(widgets::MUTED));
                ui.label(widgets::muted(missing).small());
            }
        }
    });
}

/// "NVIDIA GeForce GTX 1650 Ti" -> "GPU GeForce GTX 1650 Ti"; quita marcas registradas.
fn short_gpu_name(name: &str) -> String {
    let n = name.replace("(R)", "").replace("(TM)", "").replace("NVIDIA ", "").replace("AMD ", "");
    format!("GPU {}", n.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn frac(a: u64, b: u64) -> f32 {
    if b == 0 {
        0.0
    } else {
        (a as f64 / b as f64) as f32
    }
}

fn fmt_mb_text(b: u64) -> String {
    format!("{} MB", (b as f64 / (1024.0 * 1024.0)).round() as u64)
}
