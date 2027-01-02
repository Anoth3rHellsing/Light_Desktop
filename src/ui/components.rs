//! Piezas de dibujo compartidas: texto recortado, paneles, medidores, iconos vectoriales.

use crate::config::UiStyle;
use crate::state::Shared;
use crate::theme;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use std::f32::consts::TAU;

/// Una línea de texto que se corta con "…" si no cabe en `max_width`.
pub fn text_fit(
    painter: &Painter,
    pos: Pos2,
    anchor: Align2,
    max_width: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping { max_width: max_width.max(8.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let galley = painter.layout_job(job);
    let rect = anchor.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// Texto en varias líneas (máx. `max_rows`), alineado dentro de `width`. Devuelve el alto usado.
pub fn text_block(
    painter: &Painter,
    top_left: Pos2,
    width: f32,
    max_rows: usize,
    text: &str,
    font: FontId,
    color: Color32,
    halign: egui::Align,
) -> f32 {
    let galley = block_layout(painter, width, max_rows, text, font, color, halign);
    let height = galley.size().y;
    let x = match halign {
        egui::Align::Center => top_left.x + width / 2.0,
        egui::Align::Max => top_left.x + width,
        egui::Align::Min => top_left.x,
    };
    painter.galley(pos2(x, top_left.y), galley, color);
    height
}

pub fn block_layout(painter: &Painter, width: f32, max_rows: usize, text: &str, font: FontId, color: Color32, halign: egui::Align) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, width.max(8.0));
    job.wrap.max_rows = max_rows;
    job.wrap.overflow_character = Some('…');
    job.halign = halign;
    painter.layout_job(job)
}

/// Etiqueta en mayúsculas con las letras separadas: la voz de los encabezados.
pub fn caps(painter: &Painter, pos: Pos2, anchor: Align2, text: &str, size: f32, color: Color32) -> Rect {
    let format = TextFormat {
        font_id: theme::display(size),
        color,
        extra_letter_spacing: size * 0.14,
        ..Default::default()
    };
    let mut job = LayoutJob::single_section(text.to_uppercase(), format);
    job.break_on_newline = false;
    let galley = painter.layout_job(job);
    let rect = anchor.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// Panel translúcido con filete.
pub fn panel(painter: &Painter, rect: Rect, opacity: f32) {
    if super::glass::panel(painter, rect, opacity) { return; }
    shadow(painter, rect, 10.0);
    painter.rect(rect, theme::radius(10.0), theme::alpha(theme::panel(), theme::panel_opacity(opacity)), Stroke::new(1.0, theme::line()), StrokeKind::Inside);
    gloss(painter, rect, 10.0, 1.0);
}

// ---------------------------------------------------------------------------
// Estados: la misma tabla para todo lo que se puede pulsar
// ---------------------------------------------------------------------------

/// Cómo está una pieza. En reposo no pinta nada encima de lo que tenga debajo.
#[derive(Clone, Copy, Default)]
pub struct State {
    /// 0..1: el ratón encima (o el foco del teclado), con una transición corta.
    pub hover: f32,
    pub pressed: bool,
    pub selected: bool,
    pub disabled: bool,
}

pub struct Face {
    pub fill: Color32,
    pub edge: Stroke,
    pub text: Color32,
}

impl State {
    pub fn of(resp: &egui::Response) -> State {
        let hot = resp.hovered() || resp.has_focus();
        State { hover: resp.ctx.animate_bool_with_time(resp.id.with("encima"), hot, 0.10), pressed: resp.is_pointer_button_down_on(), ..Default::default() }
    }

    pub fn selected(self, selected: bool) -> State {
        State { selected, ..self }
    }

    pub fn face(self, accent: Color32) -> Face {
        // Lo que no se puede usar no reacciona al ratón.
        let (hover, pressed) = if self.disabled { (0.0, false) } else { (self.hover, self.pressed) };
        let fill = match (self.selected, pressed) {
            (_, true) => theme::alpha(accent, 0.28),
            (true, _) => theme::alpha(accent, 0.20 + 0.05 * hover),
            _ => theme::alpha(theme::panel_hi(), 0.85 * hover),
        };
        let edge = if self.selected { Stroke::new(1.0, theme::alpha(accent, 0.85)) } else { Stroke::NONE };
        let text = if self.selected { theme::text() } else { theme::mix(theme::text_dim(), theme::text(), hover) };
        let fade = |c: Color32| if self.disabled { c.gamma_multiply(theme::DISABLED) } else { c };
        Face { fill: fade(fill), edge: Stroke::new(edge.width, fade(edge.color)), text: fade(text) }
    }
}

/// Fondo y borde de una pieza según su estado. Devuelve el color de lo que se escriba encima.
pub fn surface(painter: &Painter, rect: Rect, radius: f32, state: State, accent: Color32) -> Color32 {
    let face = state.face(accent);
    painter.rect(rect, theme::radius(radius), face.fill, face.edge, StrokeKind::Inside);
    face.text
}

/// Dónde está el teclado: un anillo de acento, separado de lo que rodea.
pub fn focus_ring(painter: &Painter, rect: Rect, accent: Color32) {
    painter.rect_stroke(rect, theme::radius(10.0), Stroke::new(2.0, accent), StrokeKind::Outside);
}

/// Sombra suave bajo un panel. Solo en Cristal: el vidrio flota sobre el fondo.
pub fn shadow(painter: &Painter, rect: Rect, radius: f32) {
    if theme::style() != UiStyle::Glass {
        return;
    }
    let shadow = egui::Shadow { offset: [0, 5], blur: 16, spread: 0, color: Color32::from_black_alpha(96) };
    painter.add(shadow.as_shape(rect, egui::CornerRadius::same(theme::radius(radius) as u8)));
}

/// Hasta qué parte de la altura llega el brillo del vidrio.
const SHEEN: f32 = 0.45;

/// Luz que cae desde arriba y se desvanece hasta cero: deprisa al principio y despacio al final,
/// para que no se vea dónde acaba.
fn sheen(painter: &Painter, rect: Rect, strength: f32) {
    const STEPS: u32 = 5;
    let mut mesh = egui::Mesh::default();
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let color = theme::white(strength * (1.0 - t).powi(2));
        let y = rect.top() + rect.height() * t;
        mesh.colored_vertex(pos2(rect.left(), y), color);
        mesh.colored_vertex(pos2(rect.right(), y), color);
        if i > 0 {
            let b = (i - 1) * 2;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Lámina de vidrio de borde a borde (la barra, la cabecera del Director). `below`: el canto de luz
/// mira hacia abajo.
fn glass_sheet(painter: &Painter, rect: Rect, below: bool) {
    painter.rect_filled(rect, 0.0, theme::alpha(theme::bg1(), 0.46));
    sheen(painter, Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + rect.height() * SHEEN)), 0.20);
    // Canto de luz hacia la pantalla y línea oscura que lo separa de lo demás.
    let (light, dark) = if below { (rect.bottom() - 1.5, rect.bottom() - 0.5) } else { (rect.top() + 1.5, rect.top() + 0.5) };
    painter.hline(rect.x_range(), light, Stroke::new(1.0, theme::white(0.26)));
    painter.hline(rect.x_range(), dark, Stroke::new(1.0, Color32::from_black_alpha(150)));
}

/// Cabecera del Director: en Cristal, del mismo vidrio que la barra; en los demás, una línea.
pub fn header_surface(painter: &Painter, rect: Rect) {
    if theme::style() == UiStyle::Glass {
        glass_sheet(painter, rect, true);
    } else {
        painter.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, theme::line()));
    }
}

/// Acabado de vidrio sobre un rectángulo ya pintado: brillo arriba, canto de luz por
/// dentro y canto oscuro por fuera. En los demás estilos no pinta nada.
/// `strength` 0..1 atenúa el efecto (para elementos pequeños o que aparecen con fundido).
pub fn gloss(painter: &Painter, rect: Rect, radius: f32, strength: f32) {
    if theme::style() != UiStyle::Glass || strength <= 0.01 || rect.height() < 12.0 {
        return;
    }
    let r = theme::radius(radius).min(rect.height() / 2.0);
    let top_a = theme::SHEEN_LIGHT * strength;
    let inner = rect.shrink(1.0);

    // Una tapa con las esquinas redondeadas y, debajo, la luz que se va apagando.
    let cap = Rect::from_min_max(inner.min, pos2(inner.right(), inner.top() + r));
    let corner = (r - 1.0).max(0.0) as u8;
    painter.rect_filled(cap, egui::CornerRadius { nw: corner, ne: corner, sw: 0, se: 0 }, theme::white(top_a));
    sheen(painter, Rect::from_min_max(cap.left_bottom(), pos2(inner.right(), (rect.top() + rect.height() * SHEEN).max(cap.bottom() + 2.0))), top_a);

    painter.rect_stroke(inner, (r - 1.0).max(0.0), Stroke::new(1.0, theme::white(0.20 * strength)), StrokeKind::Inside);
    painter.rect_stroke(rect, r, Stroke::new(1.0, Color32::from_black_alpha((120.0 * strength) as u8)), StrokeKind::Inside);
}

/// Fondo de la barra. En Cristal deja ver el fondo dinámico a través de un vidrio oscuro.
/// `backdrop` pinta ese fondo (recortado a la barra) cuando hace falta.
pub fn bar_surface(painter: &Painter, rect: Rect, top_bar: bool, backdrop: impl FnOnce(&Painter)) {
    let edge_y = if top_bar { rect.bottom() - 0.5 } else { rect.top() + 0.5 };
    match theme::style() {
        UiStyle::Lumen => {
            painter.rect_filled(rect, 0.0, theme::bg1());
            painter.hline(rect.x_range(), edge_y, Stroke::new(1.0, theme::line()));
        }
        UiStyle::Graphite => {
            painter.rect_filled(rect, 0.0, theme::bg1());
            painter.hline(rect.x_range(), edge_y, Stroke::new(1.0, theme::line_hi()));
        }
        UiStyle::Glass => {
            painter.rect_filled(rect, 0.0, theme::bg0());
            backdrop(&painter.with_clip_rect(rect));
            glass_sheet(painter, rect, top_bar);
        }
    }
}

/// Cabecera de sección: marca de acento + título en mayúsculas. Devuelve la y donde sigue el contenido.
pub fn section_header(painter: &Painter, rect: Rect, title: &str, accent: Color32) -> f32 {
    let y = rect.top() + 20.0;
    painter.rect_filled(Rect::from_center_size(pos2(rect.left() + 18.0, y), vec2(3.0, 11.0)), 1.0, accent);
    caps(painter, pos2(rect.left() + 28.0, y), Align2::LEFT_CENTER, title, 10.5, theme::text_dim());
    if theme::style() == UiStyle::Graphite {
        // Grafito separa con líneas.
        painter.hline((rect.left() + 1.0)..=(rect.right() - 1.0), rect.top() + 32.5, Stroke::new(1.0, theme::line()));
    }
    rect.top() + 40.0
}

fn arc_points(center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    let steps = (((to - from).abs() / TAU) * 72.0).ceil().max(2.0) as usize;
    (0..=steps)
        .map(|i| {
            let a = from + (to - from) * (i as f32 / steps as f32);
            pos2(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect()
}

/// Anillo de progreso que arranca arriba y avanza en sentido horario.
pub fn ring(painter: &Painter, center: Pos2, radius: f32, thickness: f32, fraction: f32, color: Color32) {
    painter.circle_stroke(center, radius, Stroke::new(thickness, theme::white(0.07)));
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.004 {
        let start = -TAU / 4.0;
        painter.add(Shape::line(arc_points(center, radius, start, start + TAU * fraction), Stroke::new(thickness, color)));
    }
}

/// Barra de progreso horizontal.
pub fn meter(painter: &Painter, rect: Rect, fraction: f32, color: Color32) {
    let radius = theme::rounded(rect.height() / 2.0);
    painter.rect_filled(rect, radius, theme::white(0.07));
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let width = (rect.width() * fraction).max(rect.height());
        painter.rect_filled(Rect::from_min_size(rect.min, vec2(width, rect.height())), radius, color);
    }
}

/// Gráfica de línea con relleno suave. `values` en 0..1, del más antiguo al más reciente.
pub fn sparkline(painter: &Painter, rect: Rect, values: &[f32], color: Color32) {
    if values.len() < 2 {
        painter.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, theme::white(0.08)));
        return;
    }
    let step = rect.width() / (values.len() - 1) as f32;
    let points: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| pos2(rect.left() + step * i as f32, rect.bottom() - rect.height() * v.clamp(0.0, 1.0)))
        .collect();

    let mut mesh = egui::Mesh::default();
    let top = theme::alpha(color, 0.28);
    let bottom = theme::alpha(color, 0.0);
    for (i, p) in points.iter().enumerate() {
        mesh.colored_vertex(*p, top);
        mesh.colored_vertex(pos2(p.x, rect.bottom()), bottom);
        if i > 0 {
            let base = (i as u32 - 1) * 2;
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 1, base + 3, base + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::line(points, Stroke::new(1.5, color)));
}

/// Tesela con iniciales para apps sin icono.
pub fn monogram(painter: &Painter, rect: Rect, name: &str, color: Color32) {
    let radius = theme::rounded(rect.width() * 0.22);
    painter.rect(rect, radius, theme::alpha(color, 0.16), Stroke::new(1.0, theme::alpha(color, 0.45)), StrokeKind::Inside);
    let mut initials = String::new();
    for word in name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).take(2) {
        if let Some(c) = word.chars().next() {
            initials.extend(c.to_uppercase());
        }
    }
    if initials.is_empty() {
        initials.push('·');
    }
    painter.text(rect.center(), Align2::CENTER_CENTER, initials, theme::display(rect.height() * 0.42), theme::mix(color, Color32::WHITE, 0.55));
}

/// Icono de la app (pedido al shell en segundo plano) o, mientras no llega, sus iniciales.
pub fn app_icon(painter: &Painter, shared: &Shared, icon_key: &str, name: &str, rect: Rect, color: Color32) {
    match shared.icons.get(icon_key) {
        Some(texture) => {
            painter.image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => monogram(painter, rect, name, color),
    }
}

pub fn dot(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    painter.circle_filled(center, radius + 2.5, theme::alpha(color, 0.18));
    painter.circle_filled(center, radius, color);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Logo,
    Search,
    Bell,
    Sliders,
    ChevronUp,
    ChevronLeft,
    ChevronRight,
    Close,
    Check,
    Folder,
    File,
    Star,
    Pin,
    Sun,
    Bluetooth,
    /// Con su carga, de 0 a 100.
    Battery(u8),
    Power,
    Volume,
    VolumeMuted,
    Network,
    NetworkOff,
}

/// Iconos dibujados a mano: no dependen de ninguna fuente instalada.
pub fn icon(painter: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new((s / 11.0).clamp(1.2, 2.2), color);
    let p = |x: f32, y: f32| pos2(c.x + x * s / 2.0, c.y + y * s / 2.0);
    match icon {
        Icon::Logo => {
            // Un rombo abierto con un punto de luz dentro.
            let pts = vec![p(0.0, -0.92), p(0.92, 0.0), p(0.0, 0.92), p(-0.92, 0.0)];
            painter.add(Shape::closed_line(pts, stroke));
            painter.add(Shape::convex_polygon(
                vec![p(0.0, -0.40), p(0.40, 0.0), p(0.0, 0.40), p(-0.40, 0.0)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Search => {
            painter.circle_stroke(p(-0.15, -0.15), s * 0.30, stroke);
            painter.line_segment([p(0.30, 0.30), p(0.80, 0.80)], stroke);
        }
        Icon::Bell => {
            let pts = vec![p(-0.62, 0.42), p(-0.42, 0.10), p(-0.42, -0.25), p(0.0, -0.70), p(0.42, -0.25), p(0.42, 0.10), p(0.62, 0.42)];
            painter.add(Shape::closed_line(pts, stroke));
            painter.line_segment([p(-0.16, 0.72), p(0.16, 0.72)], stroke);
        }
        Icon::Sliders => {
            for (y, knob) in [(-0.5, 0.3), (0.0, -0.35), (0.5, 0.1)] {
                painter.line_segment([p(-0.8, y), p(0.8, y)], stroke);
                painter.circle_filled(p(knob, y), s * 0.11, color);
            }
        }
        Icon::ChevronUp => {
            painter.add(Shape::line(vec![p(-0.55, 0.28), p(0.0, -0.28), p(0.55, 0.28)], stroke));
        }
        Icon::ChevronLeft => {
            painter.add(Shape::line(vec![p(0.28, -0.55), p(-0.28, 0.0), p(0.28, 0.55)], stroke));
        }
        Icon::ChevronRight => {
            painter.add(Shape::line(vec![p(-0.28, -0.55), p(0.28, 0.0), p(-0.28, 0.55)], stroke));
        }
        Icon::Close => {
            painter.line_segment([p(-0.5, -0.5), p(0.5, 0.5)], stroke);
            painter.line_segment([p(0.5, -0.5), p(-0.5, 0.5)], stroke);
        }
        Icon::Check => {
            painter.add(Shape::line(vec![p(-0.55, 0.05), p(-0.15, 0.45), p(0.6, -0.4)], stroke));
        }
        Icon::Folder => {
            let pts = vec![p(-0.8, -0.55), p(-0.2, -0.55), p(0.0, -0.3), p(0.8, -0.3), p(0.8, 0.6), p(-0.8, 0.6)];
            painter.add(Shape::closed_line(pts, stroke));
        }
        Icon::File => {
            let pts = vec![p(-0.55, -0.8), p(0.2, -0.8), p(0.55, -0.45), p(0.55, 0.8), p(-0.55, 0.8)];
            painter.add(Shape::closed_line(pts, stroke));
            painter.line_segment([p(-0.25, 0.05), p(0.25, 0.05)], stroke);
            painter.line_segment([p(-0.25, 0.4), p(0.25, 0.4)], stroke);
        }
        Icon::Star => {
            let pts: Vec<Pos2> = (0..10)
                .map(|i| {
                    let a = -TAU / 4.0 + TAU * i as f32 / 10.0;
                    let r = if i % 2 == 0 { 0.85 } else { 0.38 };
                    p(r * a.cos(), r * a.sin())
                })
                .collect();
            painter.add(Shape::closed_line(pts, stroke));
        }
        Icon::Pin => {
            painter.circle_stroke(p(0.0, -0.3), s * 0.26, stroke);
            painter.line_segment([p(0.0, 0.0), p(0.0, 0.85)], stroke);
        }
        Icon::Sun => {
            painter.circle_stroke(c, s * 0.20, stroke);
            for i in 0..8 {
                let (y, x) = (TAU * i as f32 / 8.0).sin_cos();
                painter.line_segment([p(0.68 * x, 0.68 * y), p(0.94 * x, 0.94 * y)], stroke);
            }
        }
        Icon::Bluetooth => {
            painter.add(Shape::line(vec![p(-0.48, -0.44), p(0.48, 0.44), p(0.0, 0.90), p(0.0, -0.90), p(0.48, -0.44), p(-0.48, 0.44)], stroke));
        }
        Icon::Battery(percent) => {
            let body = Rect::from_min_max(p(-0.95, -0.48), p(0.75, 0.48));
            painter.rect_stroke(body, s * 0.10, stroke, StrokeKind::Middle);
            painter.line_segment([p(0.95, -0.16), p(0.95, 0.16)], stroke);
            let inner = body.shrink(stroke.width + s * 0.05);
            painter.rect_filled(Rect::from_min_size(inner.min, vec2(inner.width() * percent.min(100) as f32 / 100.0, inner.height())), 0.0, color);
        }
        Icon::Volume | Icon::VolumeMuted => {
            // Altavoz: caja y cono; a la derecha, ondas o una cruz si está en silencio.
            let body = vec![p(-0.85, -0.28), p(-0.5, -0.28), p(-0.1, -0.68), p(-0.1, 0.68), p(-0.5, 0.28), p(-0.85, 0.28)];
            painter.add(Shape::closed_line(body, stroke));
            if icon == Icon::VolumeMuted {
                painter.line_segment([p(0.3, -0.3), p(0.9, 0.3)], stroke);
                painter.line_segment([p(0.9, -0.3), p(0.3, 0.3)], stroke);
            } else {
                for radius in [0.42f32, 0.82] {
                    let arc: Vec<Pos2> = (0..=8).map(|i| {
                        let a = (-0.9 + 1.8 * i as f32 / 8.0) * TAU / 8.0;
                        p(0.05 + radius * a.cos(), radius * a.sin())
                    }).collect();
                    painter.add(Shape::line(arc, stroke));
                }
            }
        }
        Icon::Network | Icon::NetworkOff => {
            // Un globo: círculo, ecuador y un meridiano.
            painter.circle_stroke(c, s * 0.42, stroke);
            painter.line_segment([p(-0.84, 0.0), p(0.84, 0.0)], stroke);
            // Sin repetir el primer punto: en una línea cerrada dejaría una arista de longitud cero.
            let meridian: Vec<Pos2> = (0..24).map(|i| {
                let a = TAU * i as f32 / 24.0;
                p(0.36 * a.cos(), 0.84 * a.sin())
            }).collect();
            painter.add(Shape::closed_line(meridian, stroke));
            if icon == Icon::NetworkOff {
                painter.line_segment([p(-0.9, 0.9), p(0.9, -0.9)], Stroke::new(stroke.width + 0.6, color));
            }
        }
        Icon::Power => {
            // Un círculo abierto por arriba con un trazo vertical: el símbolo de encendido.
            let arc: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let a = -TAU / 4.0 + TAU * (0.11 + 0.78 * i as f32 / 20.0);
                    p(0.72 * a.cos(), 0.08 + 0.72 * a.sin())
                })
                .collect();
            painter.add(Shape::line(arc, stroke));
            painter.line_segment([p(0.0, -0.85), p(0.0, -0.05)], stroke);
        }
    }
}

/// Muescas que ha girado la rueda en este fotograma: hacia arriba, en positivo.
pub fn wheel_notches(ui: &egui::Ui) -> f32 {
    ui.input(|i| {
        i.events
            .iter()
            .map(|event| match event {
                egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, .. } => delta.y,
                egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } => delta.y / 50.0,
                egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Page, delta, .. } => delta.y * 5.0,
                _ => 0.0,
            })
            .sum()
    })
}

/// Color de un disco: avisa con el mismo criterio que «Salud del equipo».
pub fn disk_color(used: f32, accent: Color32) -> Color32 {
    match crate::system::health::disk_level(1.0 - used) {
        crate::system::health::Level::Bad => theme::BAD,
        crate::system::health::Level::Warn => theme::WARN,
        _ => accent,
    }
}

/// Una tarjeta que se inclina hacia el puntero, como si flotara. `lean` va de -1 a 1 en cada eje.
pub fn tilted_card(painter: &Painter, rect: Rect, radius: f32, lean: egui::Vec2, fill: Color32, stroke: Stroke) {
    use super::solid::{project, V3};
    let r = theme::radius(radius).min(rect.height() / 2.0);
    let (w, h) = (rect.width() / 2.0, rect.height() / 2.0);
    let scale = w.max(h);
    let outline: Vec<Pos2> = [(w - r, r - h, -0.25), (w - r, h - r, 0.0), (r - w, h - r, 0.25), (r - w, r - h, 0.5)]
        .into_iter()
        .flat_map(|(x, y, from)| {
            (0..=5).map(move |i| {
                let a = TAU * (from + 0.25 * i as f32 / 5.0);
                (x + r * a.cos(), y + r * a.sin())
            })
        })
        .map(|(x, y)| {
            // La esquina bajo el puntero se hunde y la contraria se levanta.
            let depth = -(lean.x * x / w + lean.y * y / h) * 0.17;
            project(rect.center(), scale, V3(x / scale, y / scale, depth))
        })
        .collect();
    painter.add(Shape::convex_polygon(outline, fill, stroke));
}

/// Color de un nivel de carga: avisa con el mismo criterio que «Salud del equipo».
pub fn load_color(fraction: f32, accent: Color32) -> Color32 {
    match crate::system::health::load_level(fraction) {
        crate::system::health::Level::Bad => theme::BAD,
        crate::system::health::Level::Warn => theme::WARN,
        _ => accent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_looks_different() {
        let accent = Color32::from_rgb(110, 231, 208);
        let look = |s: State| {
            let f = s.face(accent);
            (f.fill, f.edge.color, f.text)
        };
        let (rest, hover) = (State::default(), State { hover: 1.0, ..Default::default() });
        let states = [rest, hover, State { pressed: true, ..hover }, rest.selected(true), State { disabled: true, ..rest }];
        for (i, a) in states.iter().enumerate() {
            for b in &states[i + 1..] {
                assert_ne!(look(*a), look(*b), "{i}");
            }
        }
        // Desactivado no reacciona al ratón.
        assert_eq!(look(State { disabled: true, ..hover }), look(State { disabled: true, ..rest }));
    }
}
