//! Pestaña Procesos: tabla ordenable con filtro y cierre con confirmación.

use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Ui};

use super::widgets::{self, fmt_mb, Task, DANGER};
use super::{confirm_modal, Shared};
use crate::sys::{self, ProcessInfo};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Name,
    Pid,
    Mem,
    Cpu,
}

pub struct ProcessesTab {
    list: Vec<ProcessInfo>,
    last: Option<Instant>,
    filter: String,
    sort: SortBy,
    desc: bool,
    pending_kill: Option<(u32, String)>,
    kill: Task<anyhow::Result<()>>,
}

impl Default for ProcessesTab {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            last: None,
            filter: String::new(),
            sort: SortBy::Mem,
            desc: true,
            pending_kill: None,
            kill: Task::idle(),
        }
    }
}

impl ProcessesTab {
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let ctx = ui.ctx().clone();

        if let Some(r) = self.kill.poll() {
            if sh.take(r).is_some() {
                sh.info("Proceso cerrado.");
            }
            self.last = None;
        }

        // Refresco cada 2 s, solo mientras esta pestaña se dibuja.
        let due = self.last.is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        if due {
            self.list = sh.monitor.processes();
            self.last = Some(Instant::now());
            self.apply_sort();
        }
        ctx.request_repaint_after(Duration::from_secs(2));

        ui.horizontal(|ui| {
            widgets::title(ui, "Procesos");
            if self.kill.is_running() {
                ui.spinner();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Filtro:");
            ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("nombre o PID").desired_width(240.0));
            ui.label(widgets::muted(&format!("{} procesos", self.list.len())));
        });

        let filter = self.filter.to_lowercase();
        let mut resort = false;
        let mut ask = None;
        let busy = self.kill.is_running();

        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                let widths = [260.0, 70.0, 110.0, 80.0];
                for (i, (label, key)) in [
                    ("Nombre", SortBy::Name),
                    ("PID", SortBy::Pid),
                    ("Memoria (MB)", SortBy::Mem),
                    ("CPU %", SortBy::Cpu),
                ]
                .into_iter()
                .enumerate()
                {
                    let active = self.sort == key;
                    // Hueco a la derecha para el triángulo de orden (la fuente no trae flechas).
                    let text = if active { format!("{label}    ") } else { label.to_string() };
                    let b = egui::Button::new(RichText::new(text).strong())
                        .fill(egui::Color32::TRANSPARENT)
                        .min_size(egui::vec2(widths[i], 24.0));
                    let resp = ui.add(b);
                    if active {
                        sort_triangle(ui, &resp, label, self.desc);
                    }
                    if resp.clicked() {
                        if self.sort == key {
                            self.desc = !self.desc;
                        } else {
                            self.sort = key;
                            self.desc = key != SortBy::Name;
                        }
                        resort = true;
                    }
                }
            });
            ui.separator();
            let rows: Vec<&ProcessInfo> = self
                .list
                .iter()
                .filter(|p| {
                    filter.is_empty()
                        || p.name.to_lowercase().contains(&filter)
                        || p.pid.to_string().contains(&filter)
                })
                .collect();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 30.0, rows.len(), |ui, range| {
                for p in &rows[range] {
                    ui.horizontal(|ui| {
                        ui.add_sized([260.0, 24.0], egui::Label::new(&p.name).truncate());
                        ui.add_sized([70.0, 24.0], egui::Label::new(p.pid.to_string()));
                        ui.add_sized([110.0, 24.0], egui::Label::new(fmt_mb(p.mem_bytes)));
                        ui.add_sized([80.0, 24.0], egui::Label::new(format!("{:.1}", p.cpu_pct)));
                        let b = egui::Button::new(RichText::new("Cerrar").color(DANGER));
                        let r = ui.add_enabled(!p.is_critical && !busy, b);
                        let r = if p.is_critical { r.on_disabled_hover_text("Proceso crítico de Windows") } else { r };
                        if r.clicked() {
                            ask = Some((p.pid, p.name.clone()));
                        }
                    });
                }
            });
        });

        if resort {
            self.apply_sort();
        }
        if let Some(a) = ask {
            self.pending_kill = Some(a);
        }
        if let Some((pid, name)) = self.pending_kill.clone() {
            let body = format!("¿Cerrar «{name}» (PID {pid})? Se perderá el trabajo sin guardar.");
            match confirm_modal(&ctx, "kill_modal", "Cerrar proceso", &body, "Cerrar") {
                Some(true) => {
                    self.pending_kill = None;
                    self.kill.start(&ctx, move || sys::process::kill(pid));
                }
                Some(false) => self.pending_kill = None,
                None => {}
            }
        }
    }

}

/// Dibuja un triángulo hacia abajo (desc) o arriba (asc) a la derecha del texto de la cabecera.
fn sort_triangle(ui: &Ui, resp: &egui::Response, label: &str, desc: bool) {
    // El botón centra "label + 4 espacios"; el triángulo va en el hueco de esos espacios.
    let font = egui::TextStyle::Button.resolve(ui.style());
    let measure = |t: &str| ui.painter().layout_no_wrap(t.to_owned(), font.clone(), egui::Color32::WHITE).size().x;
    let full = measure(&format!("{label}    "));
    let text_right = resp.rect.center().x - full / 2.0 + measure(label);
    let c = egui::pos2(text_right + 10.0, resp.rect.center().y);
    let (s, h) = (4.5, 4.0);
    let pts = if desc {
        vec![egui::pos2(c.x - s, c.y - h / 2.0), egui::pos2(c.x + s, c.y - h / 2.0), egui::pos2(c.x, c.y + h)]
    } else {
        vec![egui::pos2(c.x - s, c.y + h / 2.0), egui::pos2(c.x + s, c.y + h / 2.0), egui::pos2(c.x, c.y - h)]
    };
    ui.painter().add(egui::Shape::convex_polygon(pts, widgets::ACCENT, egui::Stroke::NONE));
}

impl ProcessesTab {
    fn apply_sort(&mut self) {
        let desc = self.desc;
        match self.sort {
            SortBy::Name => self.list.sort_by_key(|p| p.name.to_lowercase()),
            SortBy::Pid => self.list.sort_by_key(|p| p.pid),
            SortBy::Mem => self.list.sort_by_key(|p| p.mem_bytes),
            SortBy::Cpu => self.list.sort_by(|a, b| a.cpu_pct.total_cmp(&b.cpu_pct)),
        }
        if desc {
            self.list.reverse();
        }
    }
}
