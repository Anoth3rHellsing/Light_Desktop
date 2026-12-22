//! Capa de escritorio: fondo dinámico, widgets e iconos del Escritorio agrupados por tipo.

use super::components::{self, Icon};
use super::{cards, wallpaper};
use crate::config::{BarPosition, Config, WallpaperStyle};
use crate::state::{DesktopItem, Shared, Tab, DESKTOP_GROUPS};
use crate::system::{self, health};
use crate::theme;
use crate::widgets::{AgentStatus, ToastLevel};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, Painter, Pos2, Rect, Sense, Stroke, StrokeKind};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MARGIN: f32 = 28.0;
pub const WIDGET_W: f32 = 340.0;
const GAP: f32 = 14.0;
const PAD: f32 = 18.0;

pub struct DesktopUi {
    last_place: Instant,
    last_frame: Instant,
    /// Tiempo de animación acumulado: se detiene cuando el fondo está en pausa.
    pub time: f64,
    energy: f32,
    image: Option<(String, Option<egui::TextureHandle>)>,
    selected: Option<String>,
}

impl Default for DesktopUi {
    fn default() -> Self {
        let now = Instant::now();
        Self { last_place: now - Duration::from_secs(10), last_frame: now, time: 0.0, energy: 0.0, image: None, selected: None }
    }
}

/// Carga (una vez por ruta) la imagen elegida como fondo.
pub fn wallpaper_image<'a>(
    ctx: &egui::Context,
    slot: &'a mut Option<(String, Option<egui::TextureHandle>)>,
    path: &str,
) -> Option<&'a egui::TextureHandle> {
    if path.trim().is_empty() {
        return None;
    }
    if slot.as_ref().map(|(p, _)| p.as_str()) != Some(path) {
        let texture = std::fs::read(path.trim().trim_matches('"')).ok().and_then(|bytes| image::load_from_memory(&bytes).ok()).map(|img| {
            // 4K como mucho: más no aporta nada y ocupa memoria de vídeo.
            let img = if img.width() > 3840 || img.height() > 2160 { img.thumbnail(3840, 2160) } else { img };
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            ctx.load_texture("wallpaper-image", pixels, egui::TextureOptions::LINEAR)
        });
        *slot = Some((path.to_string(), texture));
    }
    slot.as_ref().and_then(|(_, t)| t.as_ref())
}

/// 0..1 según la carga del equipo y lo reciente del último evento de un agente.
pub fn reactive_energy(shared: &Shared) -> f32 {
    let cpu = shared.metrics.read().cpu / 100.0;
    let pulse = shared
        .widgets
        .read()
        .last_pulse
        .map(|t| (1.0 - t.elapsed().as_secs_f32() / 2.5).clamp(0.0, 1.0))
        .unwrap_or(0.0);
    (cpu * 0.6 + pulse * 0.7).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// Widgets: cada uno dibuja desde `o` y devuelve su alto (incluido el panel).
// ---------------------------------------------------------------------------

type WidgetFn = fn(&Painter, &Shared, Pos2, Color32, f64) -> f32;

pub fn w_clock(p: &Painter, _shared: &Shared, o: Pos2, accent: Color32, _t: f64) -> f32 {
    let h = 128.0;
    let rect = Rect::from_min_size(o, vec2(WIDGET_W, h));
    components::panel(p, rect, 0.62);
    let now = chrono::Local::now();
    let time = p.text(pos2(o.x + PAD, o.y + 54.0), Align2::LEFT_CENTER, now.format("%H:%M").to_string(), theme::display(58.0), theme::text());
    // El segundero obliga a redibujar la pantalla entera cada segundo.
    if !theme::still() {
        p.text(pos2(time.right() + 8.0, o.y + 68.0), Align2::LEFT_CENTER, now.format("%S").to_string(), theme::display(18.0), theme::alpha(accent, 0.9));
    }
    let date = super::long_date(&now);
    components::caps(p, pos2(o.x + PAD + 2.0, o.y + 102.0), Align2::LEFT_CENTER, &date, 11.0, theme::text_dim());
    h
}

pub fn w_system(p: &Painter, shared: &Shared, o: Pos2, accent: Color32, _t: f64) -> f32 {
    let h = 156.0;
    let rect = Rect::from_min_size(o, vec2(WIDGET_W, h));
    components::panel(p, rect, 0.62);
    let y = components::section_header(p, rect, "Sistema", accent);
    let m = shared.metrics.read().clone();

    let mut gauges = vec![("CPU", m.cpu / 100.0, format!("{:.0}", m.cpu))];
    if let Some(gpu) = &m.gpu {
        gauges.push(("GPU", gpu.usage / 100.0, format!("{:.0}", gpu.usage)));
    }
    gauges.push(("RAM", m.mem_fraction(), format!("{:.0}", m.mem_fraction() * 100.0)));
    // Con tres anillos se aprietan un poco para dejar sitio a la gráfica y a la red.
    let (radius, step, font) = if gauges.len() > 2 { (25.0, 62.0, 16.0) } else { (30.0, 92.0, 19.0) };
    let paused = m.sampling == system::Sampling::Paused;
    for (i, (label, fraction, value)) in gauges.iter().enumerate() {
        let center = pos2(o.x + PAD + radius + 6.0 + i as f32 * step, y + 44.0);
        let fraction = if paused { 0.0 } else { *fraction };
        components::ring(p, center, radius, 5.0, fraction, components::load_color(fraction, accent));
        p.text(pos2(center.x, center.y - 3.0), Align2::CENTER_CENTER, if paused { "–" } else { value.as_str() }, theme::display(font), theme::text());
        components::caps(p, pos2(center.x, center.y + radius * 0.43), Align2::CENTER_CENTER, label, 8.0, theme::text_faint());
    }

    let used = radius * 2.0 + 12.0 + (gauges.len() as f32 - 1.0) * step + 16.0;
    let x = o.x + PAD + used.max(196.0);
    let w = WIDGET_W - PAD * 2.0 - used.max(196.0);
    let cpu: Vec<f32> = m.cpu_history.iter().copied().collect();
    components::sparkline(p, Rect::from_min_size(pos2(x, y + 8.0), vec2(w, 34.0)), &cpu, accent);
    for (row, (down, rate)) in [(true, m.net_rx), (false, m.net_tx)].into_iter().enumerate() {
        let cy = y + 58.0 + row as f32 * 18.0;
        // Flechita dibujada: las fuentes por defecto no traen ↓ ↑.
        let (tip, tail) = if down { (cy + 4.0, cy - 4.0) } else { (cy - 4.0, cy + 4.0) };
        let stroke = Stroke::new(1.3, theme::text_faint());
        p.line_segment([pos2(x + 4.0, tail), pos2(x + 4.0, tip)], stroke);
        p.line_segment([pos2(x + 1.0, tip + (tail - tip).signum() * 3.0), pos2(x + 4.0, tip)], stroke);
        p.line_segment([pos2(x + 7.0, tip + (tail - tip).signum() * 3.0), pos2(x + 4.0, tip)], stroke);
        let rate = if paused { "–".to_string() } else { system::fmt_rate(rate) };
        p.text(pos2(x + 14.0, cy), Align2::LEFT_CENTER, rate, theme::body(11.5), theme::text_dim());
    }
    components::text_fit(
        p,
        pos2(o.x + PAD, o.y + h - 16.0),
        Align2::LEFT_CENTER,
        WIDGET_W - PAD * 2.0,
        &match m.sampling {
            system::Sampling::Live => format!("{} de {} · encendido {}", system::fmt_bytes(m.mem_used), system::fmt_bytes(m.mem_total), system::fmt_duration(m.uptime_secs)),
            system::Sampling::Slow(secs) => format!("{} de {} · juego abierto, cada {secs} s", system::fmt_bytes(m.mem_used), system::fmt_bytes(m.mem_total)),
            system::Sampling::Spaced(secs) => format!("{} de {} · cada {secs} s", system::fmt_bytes(m.mem_used), system::fmt_bytes(m.mem_total)),
            system::Sampling::Paused => "Juego abierto · medición en pausa".to_string(),
        },
        theme::body(11.0),
        theme::text_faint(),
    );
    h
}

pub fn w_storage(p: &Painter, shared: &Shared, o: Pos2, accent: Color32, _t: f64) -> f32 {
    let disks = shared.metrics.read().disks.clone();
    let shown = disks.iter().take(5).count().max(1);
    let h = 52.0 + shown as f32 * 40.0;
    let rect = Rect::from_min_size(o, vec2(WIDGET_W, h));
    components::panel(p, rect, 0.62);
    let mut y = components::section_header(p, rect, "Espacio", accent);
    if disks.is_empty() {
        p.text(pos2(o.x + PAD, y + 10.0), Align2::LEFT_CENTER, "Leyendo unidades…", theme::body(12.5), theme::text_faint());
        return h;
    }
    for d in disks.iter().take(5) {
        let used = d.used_fraction();
        let name = d.mount.trim_end_matches(['\\', '/']);
        let name = if name.is_empty() { "/" } else { name };
        let kind = if d.removable { "extraíble".to_string() } else { d.kind.clone() };
        let label = if kind.is_empty() { name.to_string() } else { format!("{name}  {kind}") };
        p.text(pos2(o.x + PAD, y + 6.0), Align2::LEFT_CENTER, label, theme::bold(12.5), theme::text());
        p.text(
            pos2(o.x + WIDGET_W - PAD, y + 6.0),
            Align2::RIGHT_CENTER,
            format!("{} libres de {}", system::fmt_bytes(d.free), system::fmt_bytes(d.total)),
            theme::body(11.5),
            theme::text_dim(),
        );
        components::meter(p, Rect::from_min_size(pos2(o.x + PAD, y + 19.0), vec2(WIDGET_W - PAD * 2.0, 5.0)), used, components::disk_color(used, accent));
        y += 40.0;
    }
    h
}

pub fn level_color(level: health::Level) -> Color32 {
    match level {
        health::Level::Ok => theme::OK,
        health::Level::Warn => theme::WARN,
        health::Level::Bad => theme::BAD,
        health::Level::Unknown => theme::text_faint(),
    }
}

pub fn w_health(p: &Painter, shared: &Shared, o: Pos2, accent: Color32, _t: f64) -> f32 {
    let report = health::evaluate(&shared.metrics.read(), &shared.probe.read());
    // Solo lo que pide atención; si todo va bien, una línea.
    let issues: Vec<&health::Check> = report.checks.iter().filter(|c| matches!(c.level, health::Level::Warn | health::Level::Bad)).take(3).collect();
    let h = 112.0 + issues.len() as f32 * 22.0;
    let rect = Rect::from_min_size(o, vec2(WIDGET_W, h));
    components::panel(p, rect, 0.62);
    let y = components::section_header(p, rect, "Salud del equipo", accent);

    let color = level_color(report.level());
    let center = pos2(o.x + PAD + 30.0, y + 28.0);
    components::ring(p, center, 26.0, 5.0, report.score as f32 / 100.0, color);
    p.text(center, Align2::CENTER_CENTER, report.score.to_string(), theme::display(19.0), theme::text());
    p.text(pos2(o.x + PAD + 76.0, y + 18.0), Align2::LEFT_CENTER, report.verdict(), theme::display(20.0), theme::text());
    let ok = report.checks.iter().filter(|c| c.level == health::Level::Ok).count();
    let line = if issues.is_empty() { format!("{ok} comprobaciones correctas") } else { format!("{} aviso{} · {ok} correctas", issues.len(), if issues.len() == 1 { "" } else { "s" }) };
    p.text(pos2(o.x + PAD + 76.0, y + 40.0), Align2::LEFT_CENTER, line, theme::body(12.0), theme::text_dim());

    let mut iy = y + 70.0;
    for check in issues {
        components::dot(p, pos2(o.x + PAD + 5.0, iy), 3.0, level_color(check.level));
        components::text_fit(p, pos2(o.x + PAD + 18.0, iy), Align2::LEFT_CENTER, WIDGET_W - PAD * 2.0 - 18.0, &format!("{} · {}", check.label, check.detail), theme::body(12.0), theme::text_dim());
        iy += 22.0;
    }
    h
}

pub fn w_agents(p: &Painter, shared: &Shared, o: Pos2, accent: Color32, t: f64) -> f32 {
    let store = shared.widgets.read();
    let inner = WIDGET_W - PAD * 2.0;
    let mut y = o.y + 40.0;
    let sessions: Vec<_> = store.sessions.iter().filter(|s| s.status != AgentStatus::Ended).take(3).collect();

    // El panel va debajo del contenido, así que primero medimos con un pintor recortado.
    let ghost = p.with_clip_rect(Rect::NOTHING);
    let mut body = 0.0;
    for s in &sessions {
        body += cards::session(&ghost, s, pos2(0.0, 0.0), inner, 3, accent, t) + 14.0;
    }
    for w in store.widgets.iter().take(4) {
        body += cards::widget(&ghost, w, pos2(0.0, 0.0), inner, 3, accent) + 14.0;
    }
    let empty = sessions.is_empty() && store.widgets.is_empty();
    if empty {
        body = 52.0;
    }
    let h = 40.0 + body + 6.0;
    let rect = Rect::from_min_size(o, vec2(WIDGET_W, h));
    components::panel(p, rect, 0.62);
    components::section_header(p, rect, "Agentes", accent);

    if empty {
        p.text(pos2(o.x + PAD, y + 8.0), Align2::LEFT_CENTER, "Ningún agente conectado", theme::body(13.0), theme::text_dim());
        p.text(pos2(o.x + PAD, y + 30.0), Align2::LEFT_CENTER, "Conecta Claude Code en Director › Agentes", theme::body(11.5), theme::text_faint());
        return h;
    }
    let mut first = true;
    for s in &sessions {
        if !first {
            p.hline((o.x + PAD)..=(o.x + WIDGET_W - PAD), y - 7.0, Stroke::new(1.0, theme::line()));
        }
        y += cards::session(p, s, pos2(o.x + PAD, y), inner, 3, accent, t) + 14.0;
        first = false;
    }
    for w in store.widgets.iter().take(4) {
        if !first {
            p.hline((o.x + PAD)..=(o.x + WIDGET_W - PAD), y - 7.0, Stroke::new(1.0, theme::line()));
        }
        y += cards::widget(p, w, pos2(o.x + PAD, y), inner, 3, accent) + 14.0;
        first = false;
    }
    h
}

pub fn w_usage(p: &Painter, shared: &Shared, o: Pos2, accent: Color32, _t: f64) -> f32 {
    let today = system::usage::today_key();
    let (active, top) = {
        let usage = shared.usage.lock();
        (usage.day(&today).active_secs, usage.top_apps(&today, 4))
    };
    let h = 84.0 + top.len() as f32 * 24.0;
    let rect = Rect::from_min_size(o, vec2(WIDGET_W, h));
    components::panel(p, rect, 0.62);
    let y = components::section_header(p, rect, "Uso de hoy", accent);
    let value = p.text(pos2(o.x + PAD, y + 14.0), Align2::LEFT_CENTER, system::fmt_duration(active as u64), theme::display(24.0), theme::text());
    p.text(pos2(value.right() + 8.0, y + 18.0), Align2::LEFT_CENTER, "de pantalla activa", theme::body(11.5), theme::text_faint());

    let max = top.first().map(|(_, s)| *s).unwrap_or(1.0).max(1.0);
    let mut iy = y + 46.0;
    for (name, secs) in &top {
        components::text_fit(p, pos2(o.x + PAD, iy), Align2::LEFT_CENTER, 104.0, name, theme::body(12.0), theme::text_dim());
        let time = p.text(pos2(o.x + WIDGET_W - PAD, iy), Align2::RIGHT_CENTER, system::fmt_duration(*secs as u64), theme::body(11.5), theme::text_faint());
        let bar = Rect::from_min_max(pos2(o.x + PAD + 112.0, iy - 2.0), pos2(time.left() - 10.0, iy + 2.0));
        components::meter(p, bar, (*secs / max) as f32, theme::alpha(accent, 0.85));
        iy += 24.0;
    }
    h
}

// ---------------------------------------------------------------------------
// Iconos del escritorio, apilados por tipo
// ---------------------------------------------------------------------------

const CELL: f32 = 94.0;
const STACK_COLS: usize = 3;
const STACK_MAX_ROWS: usize = 4;

fn stack_height(count: usize) -> f32 {
    let rows = count.div_ceil(STACK_COLS).min(STACK_MAX_ROWS);
    let more = if count > STACK_COLS * STACK_MAX_ROWS { 22.0 } else { 0.0 };
    44.0 + rows as f32 * CELL + more + 8.0
}

fn draw_stack(
    ui: &mut egui::Ui,
    shared: &Shared,
    state: &mut DesktopUi,
    origin: Pos2,
    group: &str,
    items: &[&DesktopItem],
    accent: Color32,
) {
    let width = STACK_COLS as f32 * CELL + 16.0;
    let rect = Rect::from_min_size(origin, vec2(width, stack_height(items.len())));
    let p = ui.painter().clone();
    components::panel(&p, rect, 0.50);
    components::section_header(&p, rect, group, accent);
    p.text(pos2(rect.right() - 16.0, rect.top() + 20.0), Align2::RIGHT_CENTER, items.len().to_string(), theme::body(11.5), theme::text_faint());

    let visible = STACK_COLS * STACK_MAX_ROWS;
    for (i, item) in items.iter().take(visible).enumerate() {
        let col = i % STACK_COLS;
        let row = i / STACK_COLS;
        let cell = Rect::from_min_size(pos2(origin.x + 8.0 + col as f32 * CELL, origin.y + 44.0 + row as f32 * CELL), vec2(CELL, CELL)).shrink(3.0);
        let resp = ui.interact(cell, ui.scope_id().with(("desk", &item.path)), Sense::click());
        let selected = state.selected.as_deref() == Some(item.path.as_str());
        if selected {
            p.rect(cell, theme::radius(8.0), theme::alpha(accent, 0.14), Stroke::new(1.0, theme::alpha(accent, 0.55)), StrokeKind::Inside);
        } else if resp.hovered() {
            p.rect_filled(cell, theme::radius(8.0), theme::white(0.07));
        }
        let icon_rect = Rect::from_center_size(pos2(cell.center().x, cell.top() + 30.0), vec2(40.0, 40.0));
        match shared.icons.get(&item.path) {
            Some(texture) => {
                p.image(texture.id(), icon_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None if item.group == "Accesos" => components::monogram(&p, icon_rect, &item.name, accent),
            None => {
                let glyph = if item.is_dir { Icon::Folder } else { Icon::File };
                p.rect(icon_rect, theme::radius(9.0), theme::white(0.05), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
                components::icon(&p, glyph, icon_rect.shrink(11.0), theme::text_dim());
            }
        }
        components::text_block(&p, pos2(cell.left() + 3.0, cell.top() + 56.0), cell.width() - 6.0, 2, &item.name, theme::body(11.5), theme::text(), Align::Center);
        if resp.clicked() {
            state.selected = Some(item.path.clone());
        }
        if resp.double_clicked() {
            crate::platform::open_path(&item.path);
        }
    }
    if items.len() > visible {
        p.text(pos2(rect.center().x, rect.bottom() - 18.0), Align2::CENTER_CENTER, format!("+{} más en la carpeta", items.len() - visible), theme::body(11.5), theme::text_faint());
    }
}

// ---------------------------------------------------------------------------

fn toast_color(level: ToastLevel, accent: Color32) -> Color32 {
    match level {
        ToastLevel::Info => accent,
        ToastLevel::Success => theme::OK,
        ToastLevel::Warning => theme::WARN,
        ToastLevel::Error => theme::BAD,
    }
}

/// Avisos (herramienta `notify` y errores propios), centrados arriba.
pub fn draw_toasts(p: &Painter, shared: &Shared, area: Rect, accent: Color32) {
    let toasts = shared.widgets.read().toasts.clone();
    let mut y = area.top() + 8.0;
    for toast in toasts.iter().rev().take(3) {
        let w = 420.0f32.min(area.width() - 40.0);
        let h = if toast.message.is_empty() { 44.0 } else { 62.0 };
        // Entra y sale con un fundido corto.
        let age = toast.created.elapsed().as_secs_f32();
        let left = toast.until.saturating_duration_since(Instant::now()).as_secs_f32();
        let fade = if theme::still() { 1.0 } else { (age / 0.2).min(1.0).min(left / 0.4).clamp(0.0, 1.0) };
        let rect = Rect::from_min_size(pos2(area.center().x - w / 2.0, y - (1.0 - fade) * 8.0), vec2(w, h));
        let color = toast_color(toast.level, accent);
        p.rect(rect, theme::radius(10.0), theme::alpha(theme::panel(), 0.96 * fade), Stroke::new(1.0, theme::alpha(color, 0.5 * fade)), StrokeKind::Inside);
        components::gloss(p, rect, 10.0, fade);
        p.rect_filled(Rect::from_min_size(rect.left_top() + vec2(0.0, 10.0), vec2(3.0, h - 20.0)), 1.5, theme::alpha(color, fade));
        components::text_fit(p, pos2(rect.left() + 18.0, rect.top() + 22.0), Align2::LEFT_CENTER, w - 36.0, &toast.title, theme::bold(13.5), theme::alpha(theme::text(), fade));
        if !toast.message.is_empty() {
            components::text_fit(p, pos2(rect.left() + 18.0, rect.top() + 42.0), Align2::LEFT_CENTER, w - 36.0, &toast.message, theme::body(12.5), theme::alpha(theme::text_dim(), fade));
        }
        y += h + 8.0;
    }
}

fn animating(cfg: &Config, shared: &Shared, monitor: usize) -> bool {
    if !wallpaper::is_animated(cfg.desktop.wallpaper) {
        return false;
    }
    // Sin tarjeta gráfica cada fotograma lo pinta la CPU: el fondo se queda quieto.
    if theme::software_drawing() {
        return false;
    }
    // Con un juego delante el fondo se queda quieto aunque el juego no tape esta pantalla.
    if shared.playing() {
        return false;
    }
    if cfg.desktop.pause_when_covered && shared.shell.read().is_covered(monitor) {
        return false;
    }
    if cfg.desktop.pause_on_battery {
        if let Some(b) = shared.metrics.read().battery {
            if !b.plugged {
                return false;
            }
        }
    }
    true
}

/// Dibuja la capa de escritorio de un monitor: el fondo siempre y, en el monitor elegido
/// en Ajustes, también los iconos, los widgets y los avisos.
pub fn draw(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut DesktopUi, monitor: usize) {
    let (target, monitor_count) = {
        let shell = shared.shell.read();
        (shell.monitors.get(monitor).cloned(), shell.monitors.len().max(1))
    };
    if state.last_place.elapsed() > Duration::from_millis(250) {
        if let Some(target) = &target {
            crate::platform::place_desktop(monitor, target);
        }
        state.last_place = Instant::now();
    }

    shared.ui_beat.desktop_frames.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let cfg = shared.view_config();
    let accent = theme::accent(cfg.accent);
    let full = ui.max_rect();
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();

    // --- Fondo ---------------------------------------------------------------------------
    let moving = animating(&cfg, shared, monitor);
    let dt = state.last_frame.elapsed().as_secs_f64().min(0.25);
    state.last_frame = Instant::now();
    if moving {
        state.time += dt;
    }
    let target = if cfg.desktop.reactive { reactive_energy(shared) } else { 0.0 };
    state.energy += (target - state.energy) * (dt as f32 * 2.0).min(1.0);

    let image = if cfg.desktop.wallpaper == WallpaperStyle::Image {
        wallpaper_image(&ctx, &mut state.image, &cfg.desktop.image_path)
    } else {
        state.image = None;
        None
    };
    wallpaper::paint(&p, full, &wallpaper::Scene { style: cfg.desktop.wallpaper, accent, time: state.time, energy: state.energy, dim: 0.0, image });

    // --- Menú contextual del fondo (se declara antes que los elementos para quedar debajo) ---
    let background = ui.interact(full, ui.scope_id().with("desktop-bg"), Sense::click());
    if background.clicked() {
        state.selected = None;
    }
    background.context_menu(|ui| {
        ui.set_min_width(200.0);
        if ui.button("Abrir el Director").clicked() {
            shared.open_launcher(Some(Tab::Director));
            ui.close();
        }
        if !cfg.performance.low_end {
            ui.menu_button("Fondo", |ui| {
                for style in WallpaperStyle::ALL {
                    if ui.radio(cfg.desktop.wallpaper == style, style.label()).clicked() {
                        shared.update_config(|c| c.desktop.wallpaper = style);
                        ui.close();
                    }
                }
            });
        }
        if ui.button("Dispositivo").clicked() {
            shared.open_launcher(Some(Tab::Device));
            ui.close();
        }
        if ui.button("Ajustes").clicked() {
            shared.open_launcher(Some(Tab::Settings));
            ui.close();
        }
        ui.separator();
        if ui.button("Volver a escanear aplicaciones").clicked() {
            shared.rescan.store(true, std::sync::atomic::Ordering::Relaxed);
            ui.close();
        }
    });

    // --- Área útil: la barra tapa una franja ---------------------------------------------
    let mut area = full.shrink(MARGIN);
    let has_bar = cfg.bar.enabled && (monitor == 0 || cfg.bar.all_monitors);
    if has_bar && crate::platform::DESKTOP_UNDER_BAR {
        match cfg.bar.position {
            BarPosition::Top => area.min.y += cfg.bar.height,
            BarPosition::Bottom => area.max.y -= cfg.bar.height,
        }
    }

    // Iconos, widgets y avisos viven en un solo monitor; los demás solo llevan el fondo.
    if monitor == cfg.desktop.content_monitor.min(monitor_count - 1) {
        // --- Widgets: columnas desde la derecha ----------------------------------------------
        let toggles = &cfg.desktop.widgets;
        let widgets: Vec<(&str, WidgetFn, Option<Tab>)> = [
            (toggles.clock, "clock", w_clock as WidgetFn, None),
            (toggles.agents, "agents", w_agents as WidgetFn, Some(Tab::Agents)),
            (toggles.system, "system", w_system as WidgetFn, Some(Tab::Device)),
            (toggles.health, "health", w_health as WidgetFn, Some(Tab::Device)),
            (toggles.storage, "storage", w_storage as WidgetFn, Some(Tab::Device)),
            (toggles.usage, "usage", w_usage as WidgetFn, Some(Tab::Device)),
        ]
        .into_iter()
        .filter(|(on, ..)| *on)
        .map(|(_, name, f, tab)| (name, f, tab))
        .collect();

        let ghost = p.with_clip_rect(Rect::NOTHING);
        let mut column_x = area.right() - WIDGET_W;
        let mut y = area.top();
        let mut leftmost = area.right();
        // En pantallas estrechas los widgets ceden una columna a los iconos: siguen en el Director.
        let stack_w = STACK_COLS as f32 * CELL + 16.0;
        let icons_reserve = if cfg.desktop.show_icons && !shared.desktop_items.read().is_empty() { stack_w + GAP * 2.0 } else { 0.0 };
        for (name, draw_widget, tab) in widgets {
            let height = draw_widget(&ghost, shared, pos2(0.0, 0.0), accent, state.time);
            if y + height > area.bottom() && y > area.top() {
                column_x -= WIDGET_W + GAP;
                y = area.top();
            }
            let first_column = column_x >= area.right() - WIDGET_W;
            if column_x < area.left() || (!first_column && column_x < area.left() + icons_reserve) {
                break; // pantalla pequeña: lo que no cabe no se dibuja a medias
            }
            let origin = pos2(column_x, y);
            draw_widget(&p, shared, origin, accent, ui.input(|i| i.time));
            leftmost = leftmost.min(column_x);
            if let Some(tab) = tab {
                let rect = Rect::from_min_size(origin, vec2(WIDGET_W, height));
                let resp = ui.interact(rect, ui.scope_id().with(("widget", name)), Sense::click());
                if resp.hovered() {
                    p.rect_stroke(rect, 10.0, Stroke::new(1.0, theme::alpha(accent, 0.45)), StrokeKind::Inside);
                }
                if resp.clicked() {
                    shared.open_launcher(Some(tab));
                }
            }
            y += height + GAP;
        }

        // --- Iconos del escritorio por grupos, en columnas desde la izquierda -------------------
        if cfg.desktop.show_icons {
            let items = shared.desktop_items.read().clone();
            let limit = leftmost - GAP * 2.0;
            let mut x = area.left();
            let mut sy = area.top();
            for group in DESKTOP_GROUPS {
                let members: Vec<&DesktopItem> = items.iter().filter(|i| i.group == group).collect();
                if members.is_empty() {
                    continue;
                }
                let height = stack_height(members.len());
                if sy + height > area.bottom() && sy > area.top() {
                    x += stack_w + GAP;
                    sy = area.top();
                }
                if x + stack_w > limit {
                    break;
                }
                draw_stack(ui, shared, state, pos2(x, sy), group, &members, accent);
                sy += height + GAP;
            }
        }

        draw_toasts(&p, shared, area, accent);
    }

    // --- Cuándo repintar -------------------------------------------------------------------
    let has_toasts = !shared.widgets.read().toasts.is_empty();
    let covered = shared.shell.read().is_covered(monitor);
    let wait = if moving {
        Duration::from_secs_f32(1.0 / cfg.desktop.fps.max(1) as f32)
    } else if has_toasts && !theme::still() {
        Duration::from_millis(50)
    } else if covered {
        // Nadie lo ve, ni siquiera la hora: ni una vez por minuto, que sin gráfica cada dibujo a
        // pantalla completa cuesta más de un segundo de procesador. Al destaparse lo despierta el sondeo.
        return ctx.request_repaint_after(Duration::from_secs(600));
    } else if shared.playing() {
        Duration::from_secs(5)
    } else {
        Duration::from_secs(if theme::still() { 5 } else { 1 })
    };
    // Los avisos los retira el hilo de sondeo, que ya pide repintar.
    ctx.request_repaint_after(super::rest(wait, wait.max(Duration::from_secs(60))));
}
