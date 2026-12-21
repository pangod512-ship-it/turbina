//! Interfaz egui. Solo usa `crate::sys` a través de sus funciones públicas.

mod cleanup;
mod equipo;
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

/// `start_minimized`: la app se abre minimizada (la usa el inicio con Windows).
pub fn run(start_minimized: bool) -> eframe::Result<()> {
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
        Box::new(move |cc| {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let hwnd = match cc.window_handle().map(|w| w.as_raw()) {
                Ok(RawWindowHandle::Win32(h)) => Some(h.hwnd.get()),
                _ => None,
            };
            if let Some(h) = hwnd {
                if start_minimized {
                    // Antes del primer cuadro: la ventana nunca llega a verse abierta.
                    sys::memory::minimize_window(h);
                }
                sys::memory::trim_when_minimized(h);
            }
            let found = sys::update::Found::default();
            let ctx = cc.egui_ctx.clone();
            sys::update::spawn_background(hwnd, found.clone(), move || ctx.request_repaint());
            widgets::apply_theme(&cc.egui_ctx);
            Ok(Box::new(App::new(start_minimized, hwnd, found)))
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
    /// Versión nueva encontrada (por la búsqueda automática o a mano).
    pub update_found: sys::update::Found,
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
    Equipo,
}

impl Tab {
    const ALL: [Tab; 6] = [Tab::Home, Tab::Processes, Tab::Startup, Tab::Cleanup, Tab::Services, Tab::Equipo];

    fn label(self) -> &'static str {
        match self {
            Tab::Home => "Inicio",
            Tab::Processes => "Procesos",
            Tab::Startup => "Inicio de Windows",
            Tab::Cleanup => "Limpieza",
            Tab::Services => "Servicios",
            Tab::Equipo => "Equipo",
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
    equipo: equipo::EquipoTab,
    relaunch: Task<anyhow::Result<()>>,
    install: Task<anyhow::Result<std::path::PathBuf>>,
    update: Task<anyhow::Result<()>>,
    /// Esta copia es la de Program Files.
    running_installed: bool,
    install_dismissed: bool,
    update_dismissed: bool,
    /// Arranque minimizado (inicio con Windows): se comprueba en los primeros
    /// cuadros que la ventana quedó minimizada y, si no, se reintenta.
    minimize_on_start: bool,
    hwnd: Option<isize>,
    started: Instant,
    /// Último estado conocido de la ventana, para detectar el paso a minimizada.
    was_minimized: bool,
}

impl App {
    fn new(start_minimized: bool, hwnd: Option<isize>, update_found: sys::update::Found) -> Self {
        let mut monitor = Monitor::new();
        let snap = monitor.refresh();
        let mut shared = Shared {
            monitor,
            snap: SystemSnapshot::default(),
            cpu_hist: VecDeque::with_capacity(HISTORY_LEN),
            ram_hist: VecDeque::with_capacity(HISTORY_LEN),
            elevated: sys::elevation::is_elevated(),
            update_found,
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
            equipo: Default::default(),
            relaunch: Task::idle(),
            install: Task::idle(),
            update: Task::idle(),
            running_installed: sys::install::is_running_installed(),
            install_dismissed: false,
            update_dismissed: false,
            minimize_on_start: start_minimized,
            hwnd,
            started: Instant::now(),
            was_minimized: false,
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

        if self.minimize_on_start {
            // eframe muestra la ventana tras el primer cuadro; si eso la
            // restauró, se vuelve a minimizar. Solo durante los primeros 3 s:
            // después, si el usuario la abre, se queda abierta.
            if self.started.elapsed() > Duration::from_secs(3) {
                self.minimize_on_start = false;
            } else {
                match self.hwnd {
                    Some(h) if !sys::memory::is_window_minimized(h) => sys::memory::minimize_window(h),
                    None => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                    _ => {}
                }
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }

        // Minimizada: no se mide nada ni se pide repintar, así que la app
        // queda dormida (0 % CPU) hasta que el usuario la vuelva a abrir.
        // (eframe casi nunca llama aquí estando minimizada; el recorte de
        // memoria lo hace `sys::memory::trim_when_minimized`).
        let minimized = ctx.input(|i| i.viewport().minimized).unwrap_or(false);
        if minimized {
            self.was_minimized = true;
            return;
        }
        if self.was_minimized {
            // Al restaurar, el historial tendría un hueco: se reinicia la referencia.
            self.was_minimized = false;
            self.last_refresh = Instant::now() - Duration::from_secs(1);
        }

        // Muestreo del sistema: 1 vez por segundo, sin repintado continuo.
        if self.last_refresh.elapsed() >= Duration::from_secs(1) {
            let snap = self.shared.monitor.refresh();
            self.shared.record(snap);
            self.last_refresh = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_secs(1));

        // Las tres acciones abren otra copia de Turbina: esta se cierra.
        let done = [self.relaunch.poll(), self.update.poll(), self.install.poll().map(|r| r.map(|r| r.map(|_| ())))];
        for r in done.into_iter().flatten() {
            if self.shared.take(r).is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        self.banner(ui, &ctx);
        self.install_banner(ui, &ctx);
        self.update_banner(ui, &ctx);
        self.nav(ui);

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(22)))
            .show(ui, |ui| match self.tab {
                Tab::Home => self.home.ui(ui, &mut self.shared),
                Tab::Processes => self.processes.ui(ui, &mut self.shared),
                Tab::Startup => self.startup.ui(ui, &mut self.shared),
                Tab::Cleanup => self.cleanup.ui(ui, &mut self.shared),
                Tab::Services => self.services.ui(ui, &mut self.shared),
                Tab::Equipo => self.equipo.ui(ui, &mut self.shared),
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

    /// Ofrece instalar cuando se abre el `.exe` descargado (fuera de Program Files).
    fn install_banner(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.running_installed || self.install_dismissed || !self.shared.elevated {
            return;
        }
        let text = if sys::install::is_installed() {
            "Esta copia no es la instalada. Puedes reemplazar la instalada por esta versión."
        } else {
            "Instala Turbina para que se abra sola con Windows y aparezca en el menú Inicio."
        };
        info_banner(ui, "banner_instalar", text, |ui| {
            if self.install.is_running() {
                ui.spinner();
            } else {
                if ui.add(widgets::accent_button("Instalar")).clicked() {
                    self.install.start(ctx, sys::install::install);
                }
                if ui.button("Ahora no").clicked() {
                    self.install_dismissed = true;
                }
            }
        });
    }

    fn update_banner(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.update_dismissed {
            return;
        }
        let found = self.shared.update_found.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(rel) = found else { return };
        let text = format!("Nueva versión {} disponible (tienes la {}).", rel.version, sys::update::current_version());
        info_banner(ui, "banner_actualizar", &text, |ui| {
            if self.update.is_running() {
                ui.spinner();
                ui.label("Descargando…");
            } else {
                if ui.add(widgets::accent_button("Actualizar ahora")).clicked() {
                    self.update.start(ctx, move || sys::update::apply(&rel, false));
                }
                if ui.button("Más tarde").clicked() {
                    self.update_dismissed = true;
                }
            }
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

/// Franja informativa arriba de la ventana con botones a la derecha.
fn info_banner(ui: &mut egui::Ui, id: &str, text: &str, buttons: impl FnOnce(&mut egui::Ui)) {
    egui::Panel::top(id)
        .frame(
            Frame::new()
                .fill(Color32::from_rgb(0x10, 0x2a, 0x3a))
                .inner_margin(Margin::symmetric(16, 8)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(text).color(Color32::WHITE));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // Orden visual de izquierda a derecha.
                    ui.with_layout(Layout::left_to_right(Align::Center), buttons);
                });
            });
        });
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
