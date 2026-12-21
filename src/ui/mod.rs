//! Interfaz egui. Solo usa `crate::sys` a través de sus funciones públicas.

mod cleanup;
mod home;
mod processes;
mod services;
mod startup;
mod widgets;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, RichText};

use crate::sys::{self, monitor::Monitor, SystemSnapshot};
use widgets::{Task, ACCENT, BG, CARD, DANGER, ERR_THREAD, OK, PANEL};

const HISTORY_LEN: usize = 60;

pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Turbina")
            .with_inner_size([960.0, 640.0])
            .with_min_inner_size([760.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Turbina",
        options,
        Box::new(|cc| {
            widgets::apply_theme(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    )
}

/// Aviso temporal en pantalla.
struct Toast {
    text: String,
    error: bool,
    until: Instant,
}

/// Estado compartido entre pestañas.
pub struct Shared {
    pub monitor: Monitor,
    pub snap: SystemSnapshot,
    pub cpu_hist: VecDeque<f32>,
    pub ram_hist: VecDeque<f32>,
    pub elevated: bool,
    toast: Option<Toast>,
}

impl Shared {
    pub fn error(&mut self, text: impl Into<String>) {
        self.push_toast(text.into(), true, 8);
    }

    pub fn info(&mut self, text: impl Into<String>) {
        self.push_toast(text.into(), false, 5);
    }

    fn push_toast(&mut self, text: String, error: bool, secs: u64) {
        self.toast = Some(Toast {
            text,
            error,
            until: Instant::now() + Duration::from_secs(secs),
        });
    }

    /// Convierte el resultado de una tarea en valor, mostrando el error si lo hay.
    pub fn take<T>(&mut self, r: Result<anyhow::Result<T>, ()>) -> Option<T> {
        match r {
            Ok(Ok(v)) => Some(v),
            Ok(Err(e)) => {
                self.error(format!("{e:#}"));
                None
            }
            Err(()) => {
                self.error(ERR_THREAD);
                None
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Home,
    Processes,
    Startup,
    Cleanup,
    Services,
}

impl Tab {
    const ALL: [Tab; 5] = [Tab::Home, Tab::Processes, Tab::Startup, Tab::Cleanup, Tab::Services];

    fn label(self) -> &'static str {
        match self {
            Tab::Home => "Inicio",
            Tab::Processes => "Procesos",
            Tab::Startup => "Inicio de Windows",
            Tab::Cleanup => "Limpieza",
            Tab::Services => "Servicios",
        }
    }
}

struct App {
    tab: Tab,
    shared: Shared,
    last_refresh: Instant,
    home: home::HomeTab,
    processes: processes::ProcessesTab,
    startup: startup::StartupTab,
    cleanup: cleanup::CleanupTab,
    services: services::ServicesTab,
    relaunch: Task<anyhow::Result<()>>,
}

impl App {
    fn new() -> Self {
        let mut monitor = Monitor::new();
        let snap = monitor.refresh();
        let mut shared = Shared {
            monitor,
            snap: SystemSnapshot::default(),
            cpu_hist: VecDeque::with_capacity(HISTORY_LEN),
            ram_hist: VecDeque::with_capacity(HISTORY_LEN),
            elevated: sys::elevation::is_elevated(),
            toast: None,
        };
        shared.record(snap);
        Self {
            tab: Tab::Home,
            shared,
            last_refresh: Instant::now(),
            home: Default::default(),
            processes: Default::default(),
            startup: Default::default(),
            cleanup: Default::default(),
            services: Default::default(),
            relaunch: Task::idle(),
        }
    }
}

impl Shared {
    fn record(&mut self, snap: SystemSnapshot) {
        let ram = if snap.ram_total_bytes > 0 {
            snap.ram_used_bytes as f32 / snap.ram_total_bytes as f32
        } else {
            0.0
        };
        push_capped(&mut self.cpu_hist, (snap.cpu_usage_pct / 100.0).clamp(0.0, 1.0));
        push_capped(&mut self.ram_hist, ram.clamp(0.0, 1.0));
        self.snap = snap;
    }
}

fn push_capped(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= HISTORY_LEN {
        q.pop_front();
    }
    q.push_back(v);
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Muestreo del sistema: 1 vez por segundo, sin repintado continuo.
        if self.last_refresh.elapsed() >= Duration::from_secs(1) {
            let snap = self.shared.monitor.refresh();
            self.shared.record(snap);
            self.last_refresh = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_secs(1));

        if let Some(r) = self.relaunch.poll() {
            if self.shared.take(r).is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        self.banner(ui, &ctx);
        self.nav(ui);

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(22)))
            .show(ui, |ui| match self.tab {
                Tab::Home => self.home.ui(ui, &mut self.shared),
                Tab::Processes => self.processes.ui(ui, &mut self.shared),
                Tab::Startup => self.startup.ui(ui, &mut self.shared),
                Tab::Cleanup => self.cleanup.ui(ui, &mut self.shared),
                Tab::Services => self.services.ui(ui, &mut self.shared),
            });

        self.toast(&ctx);
    }
}

impl App {
    fn banner(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.shared.elevated {
            return;
        }
        egui::Panel::top("banner")
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(0x3a, 0x2f, 0x10))
                    .inner_margin(Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Algunas funciones necesitan permisos de administrador")
                            .color(widgets::WARN),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.relaunch.is_running() {
                            ui.spinner();
                        } else if ui.button("Reiniciar como administrador").clicked() {
                            self.relaunch
                                .start(ctx, sys::elevation::relaunch_as_admin);
                        }
                    });
                });
            });
    }

    fn nav(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("nav")
            .exact_size(190.0)
            .resizable(false)
            .frame(Frame::new().fill(PANEL).inner_margin(Margin::same(14)))
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.label(RichText::new("Turbina").size(24.0).strong().color(ACCENT));
                ui.label(widgets::muted("Optimizador ligero"));
                ui.add_space(14.0);
                for t in Tab::ALL {
                    let sel = self.tab == t;
                    let text = RichText::new(t.label()).size(15.0);
                    let text = if sel { text.strong().color(ACCENT) } else { text };
                    let b = egui::Button::new(text)
                        .fill(if sel { CARD } else { Color32::TRANSPARENT })
                        .min_size(egui::vec2(ui.available_width(), 36.0))
                        .corner_radius(10);
                    if ui.add(b).clicked() {
                        self.tab = t;
                    }
                }
            });
    }

    fn toast(&mut self, ctx: &egui::Context) {
        let Some(t) = &self.shared.toast else { return };
        let now = Instant::now();
        if now >= t.until {
            self.shared.toast = None;
            return;
        }
        ctx.request_repaint_after(t.until - now);
        let (color, fill) = if t.error {
            (DANGER, Color32::from_rgb(0x3a, 0x1c, 0x1f))
        } else {
            (OK, Color32::from_rgb(0x12, 0x33, 0x2a))
        };
        let mut close = false;
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -18.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(fill)
                    .stroke(egui::Stroke::new(1.0, color))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(520.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&t.text).color(Color32::WHITE));
                            if ui.small_button("×").clicked() {
                                close = true;
                            }
                        });
                    });
            });
        if close {
            self.shared.toast = None;
        }
    }
}

/// Diálogo modal de confirmación. Devuelve `Some(true)` confirmar, `Some(false)` cancelar.
pub fn confirm_modal(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    body: &str,
    ok_label: &str,
) -> Option<bool> {
    let mut result = None;
    let m = egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.label(RichText::new(title).size(18.0).strong());
        ui.add_space(4.0);
        ui.label(body);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui
                .add(egui::Button::new(RichText::new(ok_label).color(Color32::WHITE)).fill(DANGER.gamma_multiply(0.7)))
                .clicked()
            {
                result = Some(true);
            }
            if ui.button("Cancelar").clicked() {
                result = Some(false);
            }
        });
    });
    if result.is_none() && m.should_close() {
        result = Some(false);
    }
    result
}
