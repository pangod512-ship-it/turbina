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
    auto_update: Option<bool>,
    check: Option<Task<anyhow::Result<Option<sys::update::Release>>>>,
    uninstall: Option<Task<anyhow::Result<()>>>,
    confirm_uninstall: bool,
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

            self.turbina_card(ui, sh);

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

impl EquipoTab {
    /// Versión, actualizaciones y desinstalación.
    fn turbina_card(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let ctx = ui.ctx().clone();
        let check = self.check.get_or_insert_with(Task::idle);
        if let Some(r) = check.poll() {
            match sh.take(r) {
                Some(Some(rel)) => {
                    sh.info(format!("Hay una versión nueva: {}", rel.version));
                    *sh.update_found.lock().unwrap_or_else(|e| e.into_inner()) = Some(rel);
                }
                Some(None) => sh.info(format!("Tienes la última versión ({}).", sys::update::current_version())),
                None => {}
            }
        }
        let uninstall = self.uninstall.get_or_insert_with(Task::idle);
        if let Some(r) = uninstall.poll() {
            if sh.take(r).is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        let auto = *self.auto_update.get_or_insert_with(sys::update::auto_enabled);
        let installed = sys::install::is_running_installed();

        card(ui, |ui| {
            ui.label(RichText::new("Turbina").size(16.0).strong());
            row(ui, "Versión", sys::update::current_version());
            let place = if installed {
                sys::install::install_dir().display().to_string()
            } else {
                "Sin instalar (copia suelta)".to_string()
            };
            row(ui, "Instalada en", &place);

            ui.horizontal(|ui| {
                let busy = self.check.as_ref().is_some_and(Task::is_running);
                if busy {
                    ui.spinner();
                    ui.label("Buscando…");
                } else if ui.button("Buscar actualizaciones").clicked() {
                    if let Some(t) = self.check.as_mut() {
                        t.start(&ctx, sys::update::check);
                    }
                }
            });
            ui.horizontal(|ui| {
                let mut on = auto;
                if widgets::toggle(ui, &mut on).changed() {
                    match sys::update::set_auto(on) {
                        Ok(()) => self.auto_update = Some(on),
                        Err(e) => sh.error(format!("{e:#}")),
                    }
                }
                ui.label("Instalar actualizaciones automáticamente");
            });
            ui.label(widgets::muted(
                "Busca versiones nuevas al arrancar y cada 12 horas. Si está activado, la instala sola cuando la ventana está minimizada.",
            ));

            if installed {
                ui.add_space(6.0);
                let busy = self.uninstall.as_ref().is_some_and(Task::is_running);
                ui.add_enabled_ui(sh.elevated && !busy, |ui| {
                    if ui.button(RichText::new("Desinstalar Turbina").color(widgets::DANGER)).clicked() {
                        self.confirm_uninstall = true;
                    }
                });
            }
        });

        if self.confirm_uninstall {
            if let Some(yes) = super::confirm_modal(
                &ctx,
                "confirmar_desinstalar",
                "Desinstalar Turbina",
                "Se quitan el inicio con Windows, los accesos directos y la carpeta de Program Files. La app se cerrará.",
                "Desinstalar",
            ) {
                self.confirm_uninstall = false;
                if yes {
                    if let Some(t) = self.uninstall.as_mut() {
                        t.start(&ctx, sys::install::uninstall);
                    }
                }
            }
        }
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
