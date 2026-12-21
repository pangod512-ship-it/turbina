//! Piezas reutilizables: tema, tarjetas, barras, gráfico, formato y tareas en hilo.

use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Response, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};

pub const BG: Color32 = Color32::from_rgb(0x0f, 0x14, 0x19);
pub const PANEL: Color32 = Color32::from_rgb(0x13, 0x19, 0x20);
pub const CARD: Color32 = Color32::from_rgb(0x1b, 0x23, 0x2d);
pub const TRACK: Color32 = Color32::from_rgb(0x2a, 0x35, 0x42);
pub const ACCENT: Color32 = Color32::from_rgb(0x22, 0xd3, 0xee);
pub const BLUE: Color32 = Color32::from_rgb(0x3b, 0x82, 0xf6);
pub const OK: Color32 = Color32::from_rgb(0x34, 0xd3, 0x99);
pub const WARN: Color32 = Color32::from_rgb(0xfb, 0xbf, 0x24);
pub const DANGER: Color32 = Color32::from_rgb(0xf8, 0x71, 0x71);
pub const MUTED: Color32 = Color32::from_rgb(0x8b, 0x98, 0xa8);

/// Aplica el tema oscuro y el espaciado generoso.
pub fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = PANEL;
    v.faint_bg_color = Color32::from_rgb(0x17, 0x1e, 0x27);
    v.selection.bg_fill = BLUE.gamma_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    v.window_corner_radius = CornerRadius::same(14);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, TRACK);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(8);
    }
    v.widgets.inactive.bg_fill = TRACK;
    v.widgets.inactive.weak_bg_fill = TRACK;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x36, 0x44, 0x55);
    v.widgets.hovered.bg_fill = Color32::from_rgb(0x36, 0x44, 0x55);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(10.0, 10.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.interact_size.y = 28.0;
    });
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(CARD)
        .corner_radius(14)
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Color de una barra según su ocupación.
pub fn level_color(frac: f32) -> Color32 {
    if frac > 0.9 {
        DANGER
    } else if frac > 0.75 {
        WARN
    } else {
        ACCENT
    }
}

/// Verde < 65 °C, amarillo < 85 °C, rojo a partir de ahí.
pub fn temp_color(c: f32) -> Color32 {
    if c >= 85.0 {
        DANGER
    } else if c >= 65.0 {
        WARN
    } else {
        OK
    }
}

pub fn bar(ui: &mut Ui, frac: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 5, TRACK);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        let mut r = rect;
        r.set_width((rect.width() * f).max(10.0));
        p.rect_filled(r, 5, color);
    }
}

/// Interruptor tipo iOS. Devuelve la respuesta; `*on` cambia al hacer clic.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = Vec2::new(40.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let enabled = ui.is_enabled();
    let bg = if *on { BLUE } else { TRACK };
    let bg = if enabled { bg } else { bg.gamma_multiply(0.5) };
    let p = ui.painter();
    p.rect_filled(rect, 11, bg);
    let cx = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
    p.circle_filled(Pos2::new(cx, rect.center().y), 8.0, Color32::WHITE);
    resp
}

/// Gráfico de línea con valores 0..=1 (más antiguo a la izquierda).
pub fn history_chart<'a>(
    ui: &mut Ui,
    values: impl ExactSizeIterator<Item = &'a f32>,
    color: Color32,
    label: &str,
    max_points: usize,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 70.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 8, PANEL);
    for i in 1..4 {
        let y = rect.top() + rect.height() * i as f32 / 4.0;
        p.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, TRACK.gamma_multiply(0.5)),
        );
    }
    let n = values.len();
    let pts: Vec<Pos2> = values
        .enumerate()
        .map(|(i, v)| {
            // Alineado a la derecha: el dato más reciente toca el borde.
            let x = rect.right() - (n - 1 - i) as f32 * rect.width() / (max_points.max(2) - 1) as f32;
            let y = rect.bottom() - 4.0 - v.clamp(0.0, 1.0) * (rect.height() - 8.0);
            Pos2::new(x, y)
        })
        .collect();
    if pts.len() >= 2 {
        let mut area = pts.clone();
        area.push(Pos2::new(pts[pts.len() - 1].x, rect.bottom()));
        area.push(Pos2::new(pts[0].x, rect.bottom()));
        p.add(Shape::convex_polygon(
            area,
            color.gamma_multiply(0.15),
            Stroke::NONE,
        ));
        p.add(Shape::line(pts, Stroke::new(2.0, color)));
    }
    p.text(
        rect.left_top() + Vec2::new(8.0, 5.0),
        Align2::LEFT_TOP,
        label,
        FontId::proportional(12.0),
        MUTED,
    );
    p.rect_stroke(rect, 8, Stroke::new(1.0, TRACK), StrokeKind::Inside);
}

pub fn fmt_bytes(b: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = MB * 1024.0;
    let f = b as f64;
    if f >= GB {
        format!("{:.2} GB", f / GB)
    } else {
        format!("{:.0} MB", f / MB)
    }
}

pub fn fmt_mb(b: u64) -> String {
    format!("{:.1}", b as f64 / (1024.0 * 1024.0))
}

pub fn fmt_ghz(mhz: u32) -> String {
    format!("{:.2} GHz", mhz as f64 / 1000.0)
}

pub fn fmt_uptime(secs: u64) -> String {
    let d = secs / 86_400;
    let h = secs % 86_400 / 3600;
    let m = secs % 3600 / 60;
    if d > 0 {
        format!("{d} d {h} h {m} min")
    } else {
        format!("{h} h {m} min")
    }
}

pub fn title(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(22.0).strong());
}

pub fn muted(text: &str) -> egui::RichText {
    egui::RichText::new(text).color(MUTED)
}

pub fn accent_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(text).strong().color(Color32::WHITE)).fill(BLUE)
}


/// Tarea en segundo plano con resultado por `mpsc`.
pub struct Task<T> {
    rx: Option<Receiver<T>>,
}

impl<T: Send + 'static> Task<T> {
    pub fn idle() -> Self {
        Self { rx: None }
    }

    pub fn is_running(&self) -> bool {
        self.rx.is_some()
    }

    /// Lanza `f` en un hilo; despierta la UI al terminar.
    pub fn start(&mut self, ctx: &egui::Context, f: impl FnOnce() -> T + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }

    /// `Some(Ok(v))` al terminar; `Some(Err(()))` si el hilo murió sin responder.
    pub fn poll(&mut self) -> Option<Result<T, ()>> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(v) => {
                self.rx = None;
                Some(Ok(v))
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                Some(Err(()))
            }
        }
    }
}

pub const ERR_THREAD: &str = "La operación terminó de forma inesperada.";
