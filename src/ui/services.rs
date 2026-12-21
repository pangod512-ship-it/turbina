//! Pestaña Servicios.

use eframe::egui::{self, RichText, Ui};

use super::widgets::{self, card, Task, MUTED, OK, WARN};
use super::{confirm_modal, Shared};
use crate::sys::{self, ServiceItem, ServiceStartType, ServiceStatus};

struct ApplyResult {
    ok: usize,
    errors: Vec<String>,
}

#[derive(Default)]
pub struct ServicesTab {
    items: Vec<ServiceItem>,
    loaded: bool,
    confirm_all: bool,
    list: Option<Task<anyhow::Result<Vec<ServiceItem>>>>,
    apply: Option<Task<ApplyResult>>,
}

fn type_text(t: ServiceStartType) -> &'static str {
    match t {
        ServiceStartType::Automatic => "Automático",
        ServiceStartType::AutomaticDelayed => "Automático (retrasado)",
        ServiceStartType::Manual => "Manual",
        ServiceStartType::Disabled => "Deshabilitado",
        ServiceStartType::Other => "Otro",
    }
}

fn status_text(s: ServiceStatus) -> (&'static str, egui::Color32) {
    match s {
        ServiceStatus::Running => ("En ejecución", OK),
        ServiceStatus::Stopped => ("Detenido", MUTED),
        ServiceStatus::Other => ("Otro", MUTED),
    }
}

impl ServicesTab {
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let ctx = ui.ctx().clone();
        let list = self.list.get_or_insert_with(Task::idle);
        let apply = self.apply.get_or_insert_with(Task::idle);

        if let Some(r) = list.poll() {
            if let Some(v) = sh.take(r) {
                self.items = v;
            }
        }
        let mut reload = !self.loaded;
        if let Some(r) = apply.poll() {
            match r {
                Ok(res) => {
                    if res.errors.is_empty() {
                        sh.info(format!("{} servicio(s) actualizados.", res.ok));
                    } else {
                        sh.error(format!(
                            "{} actualizados; fallaron {}: {}",
                            res.ok,
                            res.errors.len(),
                            res.errors.join(" · ")
                        ));
                    }
                }
                Err(()) => sh.error(super::ERR_THREAD),
            }
            reload = true;
        }
        if reload && !list.is_running() {
            self.loaded = true;
            list.start(&ctx, sys::services::list);
        }
        let busy = list.is_running() || apply.is_running();
        let can_change = sh.elevated && !busy;

        ui.horizontal(|ui| {
            widgets::title(ui, "Servicios");
            if busy {
                ui.spinner();
            }
        });
        ui.label(widgets::muted("Servicios de Windows que normalmente se pueden pasar a manual o desactivar."));
        if !sh.elevated {
            ui.label(RichText::new("Cambiar servicios requiere permisos de administrador.").color(WARN));
        }

        let pending = self.items.iter().filter(|s| s.start_type != s.recommended_start_type).count();
        ui.horizontal(|ui| {
            let b = widgets::accent_button("Aplicar todos los recomendados");
            let r = ui.add_enabled(can_change && pending > 0, b);
            if r.clicked() {
                self.confirm_all = true;
            }
            ui.label(widgets::muted(&format!("{pending} pendientes")));
        });

        let mut one: Option<(String, ServiceStartType)> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for s in &self.items {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&s.display_name).strong().size(15.0));
                        let (txt, col) = status_text(s.status);
                        ui.label(RichText::new(txt).color(col).small());
                    });
                    ui.label(widgets::muted(s.reason));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("Actual: {}", type_text(s.start_type)));
                        ui.label("·");
                        ui.label(RichText::new(format!("Recomendado: {}", type_text(s.recommended_start_type))).color(widgets::ACCENT));
                    });
                    ui.horizontal(|ui| {
                        let rec = s.start_type != s.recommended_start_type;
                        if ui.add_enabled(can_change && rec, egui::Button::new("Aplicar recomendado")).clicked() {
                            one = Some((s.name.clone(), s.recommended_start_type));
                        }
                        let def = s.start_type != s.default_start_type;
                        let b = egui::Button::new(format!("Restaurar predeterminado ({})", type_text(s.default_start_type)));
                        if ui.add_enabled(can_change && def, b).clicked() {
                            one = Some((s.name.clone(), s.default_start_type));
                        }
                    });
                });
            }
        });

        if let Some(job) = one {
            self.start_apply(&ctx, vec![job]);
        }
        if self.confirm_all {
            let body = format!("Se cambiará el tipo de inicio de {pending} servicio(s) al valor recomendado. Puedes restaurarlos después.");
            match confirm_modal(&ctx, "svc_modal", "Aplicar recomendados", &body, "Aplicar") {
                Some(true) => {
                    self.confirm_all = false;
                    let jobs = self
                        .items
                        .iter()
                        .filter(|s| s.start_type != s.recommended_start_type)
                        .map(|s| (s.name.clone(), s.recommended_start_type))
                        .collect();
                    self.start_apply(&ctx, jobs);
                }
                Some(false) => self.confirm_all = false,
                None => {}
            }
        }
    }

    fn start_apply(&mut self, ctx: &egui::Context, jobs: Vec<(String, ServiceStartType)>) {
        if let Some(t) = self.apply.as_mut() {
            t.start(ctx, move || {
                let mut res = ApplyResult { ok: 0, errors: Vec::new() };
                for (name, ty) in jobs {
                    match sys::services::set_start_type(&name, ty) {
                        Ok(()) => res.ok += 1,
                        Err(e) => res.errors.push(format!("{name}: {e:#}")),
                    }
                }
                res
            });
        }
    }
}
