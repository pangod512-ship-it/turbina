//! Pestaña Inicio de Windows.

use eframe::egui::{self, RichText, Ui};

use super::widgets::{self, card, toggle, Task, WARN};
use super::Shared;
use crate::sys::{self, StartupItem, StartupLocation};

type ListResult = anyhow::Result<Vec<StartupItem>>;

#[derive(Default)]
pub struct StartupTab {
    items: Vec<StartupItem>,
    loaded: bool,
    list: Option<Task<ListResult>>,
    change: Option<Task<anyhow::Result<()>>>,
}

fn location_text(l: &StartupLocation) -> &'static str {
    match l {
        StartupLocation::UserRun => "Registro del usuario (HKCU\\Run)",
        StartupLocation::MachineRun => "Registro del equipo (HKLM\\Run)",
        StartupLocation::UserStartupFolder => "Carpeta Inicio del usuario",
        StartupLocation::CommonStartupFolder => "Carpeta Inicio común",
    }
}

fn needs_admin(l: &StartupLocation) -> bool {
    matches!(l, StartupLocation::MachineRun | StartupLocation::CommonStartupFolder)
}

impl StartupTab {
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let ctx = ui.ctx().clone();
        let list = self.list.get_or_insert_with(Task::idle);
        let change = self.change.get_or_insert_with(Task::idle);

        if let Some(r) = list.poll() {
            if let Some(v) = sh.take(r) {
                self.items = v;
            }
        }
        let mut reload = !self.loaded;
        if let Some(r) = change.poll() {
            sh.take(r);
            reload = true;
        }
        if reload && !list.is_running() {
            self.loaded = true;
            list.start(&ctx, sys::startup::list);
        }
        let busy = list.is_running() || change.is_running();

        ui.horizontal(|ui| {
            widgets::title(ui, "Inicio de Windows");
            if busy {
                ui.spinner();
            }
        });
        ui.label(widgets::muted("Programas que se abren al iniciar sesión. Desactivar los innecesarios acelera el arranque."));

        let mut toggled: Option<(StartupItem, bool)> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if self.items.is_empty() && !busy {
                ui.label("No hay programas de inicio.");
            }
            for it in &self.items {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&it.name).strong().size(15.0));
                            ui.label(widgets::muted(location_text(&it.location)));
                            ui.add(egui::Label::new(widgets::muted(&it.command)).truncate());
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let admin = needs_admin(&it.location);
                            let locked = admin && !sh.elevated;
                            let mut on = it.enabled;
                            let r = ui.add_enabled_ui(!busy && !locked, |ui| toggle(ui, &mut on)).inner;
                            if r.changed() {
                                toggled = Some((it.clone(), on));
                            }
                            if admin {
                                ui.label(RichText::new("Requiere admin").color(WARN).small());
                            }
                        });
                    });
                });
            }
        });

        if let Some((item, on)) = toggled {
            if let Some(t) = self.change.as_mut() {
                t.start(&ctx, move || sys::startup::set_enabled(&item, on));
            }
        }
    }
}
