//! Capa de escritorio: fondo dinámico, widgets e iconos del Escritorio agrupados por tipo.

use super::{access, cards, components, icons, wallpaper};
use crate::config::{BarPosition, Config, WallpaperStyle};
use crate::state::{Shared, Tab};
use crate::system::{self, health};
use crate::theme;
use crate::widgets::AgentStatus;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Painter, Pos2, Rect, Sense, Stroke, StrokeKind};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MARGIN: f32 = 24.0;
pub const WIDGET_W: f32 = 340.0;
const GAP: f32 = 12.0;
const PAD: f32 = 18.0;

pub struct DesktopUi {
    last_place: Instant,
    last_frame: Instant,
    last_input: Instant,
    /// Tiempo de animación acumulado: se detiene cuando el fondo está en pausa.
    pub time: f64,
    energy: f32,
    icons: icons::IconsUi,
}

impl Default for DesktopUi {
    fn default() -> Self {
        let now = Instant::now();
        Self { last_place: crate::state::ago(Duration::from_secs(10)), last_frame: now, last_input: now, time: 0.0, energy: 0.0, icons: Default::default() }
    }
}

/// La imagen elegida como fondo. Una para todas las ventanas: en 4K cada copia son 33 MB.
struct Picture {
    path: String,
    /// Lo más ancho y lo más alto de los monitores que había al leerla.
    room: (u32, u32),
    texture: Option<egui::TextureHandle>,
    tried: Instant,
    loading: bool,
}

static PICTURE: Mutex<Option<Picture>> = Mutex::new(None);

/// A qué tamaño se guarda una imagen: lo justo para cubrir el monitor más grande, y 4K como mucho.
fn stored_size(image: (u32, u32), room: (u32, u32)) -> (u32, u32) {
    let (w, h) = (image.0.max(1) as f64, image.1.max(1) as f64);
    // Sin monitores todavía no se sabe: tal cual.
    let cover = if room.0 == 0 || room.1 == 0 { 1.0 } else { (room.0 as f64 / w).max(room.1 as f64 / h) };
    let scale = cover.min(3840.0 / w).min(2160.0 / h).min(1.0);
    ((w * scale).round().max(1.0) as u32, (h * scale).round().max(1.0) as u32)
}

/// Se lee aparte, para no parar la ventana, y mientras no está se ve el degradado. Si falla se vuelve
/// a probar: puede estar en una unidad que todavía no se ha conectado.
pub fn wallpaper_image(ctx: &egui::Context, shared: &Arc<Shared>, cfg: &Config) -> Option<egui::TextureHandle> {
    const AGAIN: Duration = Duration::from_secs(15);
    let mut slot = PICTURE.lock();
    let path = cfg.desktop.image_path.trim().trim_matches('"');
    if cfg.desktop.wallpaper != WallpaperStyle::Image || path.is_empty() {
        *slot = None;
        return None;
    }
    let room = shared.shell.read().monitors.iter().fold((0, 0), |room: (u32, u32), m| (room.0.max(m.width.max(0) as u32), room.1.max(m.height.max(0) as u32)));
    // Con un monitor más grande se vuelve a leer: la guardada se le quedaría corta.
    let same = slot.as_ref().filter(|picture| picture.path == path && picture.room.0 >= room.0 && picture.room.1 >= room.1);
    if let Some(picture) = same {
        if picture.texture.is_some() || picture.loading {
            return picture.texture.clone();
        }
        if let Some(left) = AGAIN.checked_sub(picture.tried.elapsed()) {
            ctx.request_repaint_after(left);
            return None;
        }
    }
    // Mientras llega la nueva se sigue viendo la de antes.
    let before = slot.take().and_then(|picture| picture.texture);
    *slot = Some(Picture { path: path.to_string(), room, texture: before.clone(), tried: Instant::now(), loading: true });
    let (ctx, shared, path) = (ctx.clone(), shared.clone(), path.to_string());
    let _ = std::thread::Builder::new().name("ld-wallpaper".into()).spawn(move || {
        let texture = std::fs::read(&path).ok().and_then(|bytes| image::load_from_memory(&bytes).ok()).map(|img| {
            let (width, height) = stored_size((img.width(), img.height()), room);
            let img = if width < img.width() || height < img.height() { img.thumbnail_exact(width, height) } else { img };
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            ctx.load_texture("wallpaper-image", pixels, egui::TextureOptions::LINEAR)
        });
        if let Some(picture) = PICTURE.lock().as_mut().filter(|picture| picture.path == path && picture.room == room) {
            *picture = Picture { path, room, texture, tried: Instant::now(), loading: false };
        }
        shared.repaint_all();
    });
    before
}

/// ¿Está elegida una imagen que no se ha podido abrir?
pub fn wallpaper_missing(desktop: &crate::config::DesktopConfig) -> bool {
    let path = desktop.image_path.trim().trim_matches('"');
    PICTURE.lock().as_ref().is_some_and(|picture| picture.path == path && !picture.loading && picture.texture.is_none())
}

/// ¿Hay algo que enseñar de los agentes? Quien no usa ninguno no tiene por qué verlos.
pub fn has_agents(shared: &Shared) -> bool {
    let store = shared.widgets.read();
    !store.widgets.is_empty() || store.sessions.iter().any(|s| s.status != AgentStatus::Ended)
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

// Cada widget prepara sus datos una vez y consulta su posición antes de pintar.
pub type WidgetFn = fn(&Painter, &Shared, &mut dyn FnMut(f32) -> Option<Pos2>, Color32, f64) -> f32;

pub fn w_clock(p: &Painter, _shared: &Shared, place: &mut dyn FnMut(f32) -> Option<Pos2>, accent: Color32, _t: f64) -> f32 {
    let h = 128.0;
    let Some(o) = place(h) else { return h };
    let rect = Rect::from_min_size(o, vec2(WIDGET_W, h));
    components::panel(p, rect, theme::over_wallpaper(0.62));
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

pub fn w_system(p: &Painter, shared: &Shared, place: &mut dyn FnMut(f32) -> Option<Pos2>, accent: Color32, _t: f64) -> f32 {
    let h = 156.0;
    let Some(o) = place(h) else { return h };
    let rect = Rect::from_min_size(o, vec2(WIDGET_W, h));
    components::panel(p, rect, theme::over_wallpaper(0.62));
    let y = components::section_header(p, rect, "Sistema", accent);
    let m = shared.metrics.read();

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

pub fn w_storage(p: &Painter, shared: &Shared, place: &mut dyn FnMut(f32) -> Option<Pos2>, accent: Color32, _t: f64) -> f32 {
    let disks = shared.metrics.read().disks.clone();
    let shown = disks.iter().take(5).count().max(1);
    let h = 52.0 + shown as f32 * 40.0;
    let Some(o) = place(h) else { return h };
    let rect = Rect::from_min_size(o, vec2(WIDGET_W, h));
    components::panel(p, rect, theme::over_wallpaper(0.62));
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
        components::meter(p, Rect::from_min_size(pos2(o.x + PAD, y + 19.0), vec2(WIDGET_W - PAD * 2.0, 5.0)), used, if health::counts(d) { components::disk_color(used, accent) } else { accent });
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

pub fn w_health(p: &Painter, shared: &Shared, place: &mut dyn FnMut(f32) -> Option<Pos2>, accent: Color32, _t: f64) -> f32 {
    let report = health::evaluate(&shared.metrics.read(), &shared.probe.read());
    // Solo lo que pide atención; si todo va bien, una línea.
    let issues: Vec<&health::Check> = report.checks.iter().filter(|c| matches!(c.level, health::Level::Warn | health::Level::Bad)).take(3).collect();
    let h = 112.0 + issues.len() as f32 * 22.0;
    let Some(o) = place(h) else { return h };
    let rect = Rect::from_min_size(o, vec2(WIDGET_W, h));
    components::panel(p, rect, theme::over_wallpaper(0.62));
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

pub fn w_agents(p: &Painter, shared: &Shared, place: &mut dyn FnMut(f32) -> Option<Pos2>, accent: Color32, t: f64) -> f32 {
    let store = shared.widgets.read();
    let inner = WIDGET_W - PAD * 2.0;
    let sessions: Vec<_> = store.sessions.iter().filter(|s| s.status != AgentStatus::Ended).take(3).collect();

    let mut body = 0.0;
    for s in &sessions {
        body += cards::compact_session_height(s) + 14.0;
    }
    for w in store.widgets.iter().take(4) {
        body += cards::compact_widget_height(p, w, inner) + 14.0;
    }
    let h = 40.0 + body + 6.0;
    let Some(o) = place(h) else { return h };
    let rect = Rect::from_min_size(o, vec2(WIDGET_W, h));
    components::panel(p, rect, theme::over_wallpaper(0.62));
    components::section_header(p, rect, "Agentes", accent);

    let mut y = o.y + 40.0;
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

pub fn w_usage(p: &Painter, shared: &Shared, place: &mut dyn FnMut(f32) -> Option<Pos2>, accent: Color32, _t: f64) -> f32 {
    let today = system::usage::today_key();
    let (active, top) = shared.usage.lock().summary(&today);
    let h = 84.0 + top.len() as f32 * 24.0;
    let Some(o) = place(h) else { return h };
    let rect = Rect::from_min_size(o, vec2(WIDGET_W, h));
    components::panel(p, rect, theme::over_wallpaper(0.62));
    let y = components::section_header(p, rect, "Uso de hoy", accent);
    let value = p.text(pos2(o.x + PAD, y + 14.0), Align2::LEFT_CENTER, system::fmt_duration(active as u64), theme::display(24.0), theme::text());
    p.text(pos2(value.right() + 8.0, y + 18.0), Align2::LEFT_CENTER, if active < 60.0 { "empieza a contar ahora" } else { "de pantalla activa" }, theme::body(11.5), theme::text_faint());

    let max = top.first().map(|(_, s)| *s).unwrap_or(1.0).max(1.0);
    let mut iy = y + 46.0;
    for (name, secs) in top.iter() {
        components::text_fit(p, pos2(o.x + PAD, iy), Align2::LEFT_CENTER, 104.0, name, theme::body(12.0), theme::text_dim());
        let time = p.text(pos2(o.x + WIDGET_W - PAD, iy), Align2::RIGHT_CENTER, system::fmt_duration(*secs as u64), theme::body(11.5), theme::text_faint());
        let bar = Rect::from_min_max(pos2(o.x + PAD + 112.0, iy - 2.0), pos2(time.left() - 10.0, iy + 2.0));
        components::meter(p, bar, (*secs / max) as f32, theme::alpha(accent, 0.85));
        iy += 24.0;
    }
    h
}

// ---------------------------------------------------------------------------

// Sólo espaciar las solicitudes del fondo. Los eventos siguen despertando a egui
// de inmediato y el tiempo de la escena sigue avanzando según el reloj real.
fn background_fps(limit: u32, idle: Duration) -> u32 {
    let cap = match idle.as_secs() {
        0..=14 => limit,
        15..=59 => 15,
        _ => 8,
    };
    limit.min(cap).max(1)
}

fn animating(cfg: &Config, shared: &Shared, monitor: usize) -> bool {
    if !wallpaper::is_animated(cfg.desktop.wallpaper) || (cfg.desktop.wallpaper == WallpaperStyle::Astra && (!cfg.motion || !theme::motion() || theme::high_contrast())) {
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
/// en Ajustes, también los iconos y los widgets.
pub fn draw(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut DesktopUi, monitor: usize) {
    let (place, monitor_count) = {
        let shell = shared.shell.read();
        (shell.monitors.get(monitor).cloned(), shell.monitors.len().max(1))
    };
    if state.last_place.elapsed() > Duration::from_millis(250) {
        if let Some(place) = &place {
            crate::platform::place_desktop(monitor, place);
        }
        state.last_place = Instant::now();
    }

    shared.ui_beat.desktop_frames.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let cfg = shared.view_config();
    let accent = theme::accent(cfg.accent);
    let full = ui.max_rect();
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    // El escritorio tampoco toma el foco: un clic en él cierra el panel rápido y el menú de la barra desde aquí.
    if ui.input(|i| i.pointer.any_pressed()) {
        if shared.panel_monitor().is_some() {
            shared.close_panel("clic en el escritorio");
        }
        shared.close_menu("clic en el escritorio");
    }
    if ui.input(|i| i.pointer.any_pressed()) {
        shared.close_clipboard("clic en el escritorio", false);
    }

    // --- Fondo ---------------------------------------------------------------------------
    let moving = animating(&cfg, shared, monitor);
    if ui.input(|i| i.pointer.any_down() || !i.events.is_empty()) {
        state.last_input = Instant::now();
    }
    let dt = state.last_frame.elapsed().as_secs_f64().min(0.25);
    state.last_frame = Instant::now();
    if moving {
        state.time += dt;
    }
    let target = if cfg.desktop.reactive { reactive_energy(shared) } else { 0.0 };
    state.energy += (target - state.energy) * (dt as f32 * 2.0).min(1.0);

    theme::set_wallpaper(cfg.desktop.wallpaper);
    let image = wallpaper_image(&ctx, shared, &cfg);
    wallpaper::paint_unzoomed(&p, full, &wallpaper::Scene { style: cfg.desktop.wallpaper, accent, time: state.time, energy: state.energy, dim: 0.0, image: image.as_ref(), facts: wallpaper::facts(shared, &cfg) });
    super::audio_light::paint(&p, full, shared, &cfg, moving, state.time);
    wallpaper::set_shown(state.time, state.energy);

    // --- Menú contextual del fondo (se declara antes que los elementos para quedar debajo) ---
    let background = ui.interact(full, ui.scope_id().with("desktop-bg"), Sense::CLICK | Sense::DRAG);
    background.context_menu(|ui| {
        ui.set_min_width(220.0);
        if cfg.desktop.show_icons {
            ui.menu_button("Nuevo", |ui| {
                for (label, folder) in [("Carpeta", true), ("Documento de texto", false)] {
                    if ui.button(label).clicked() {
                        state.icons.create(shared, folder);
                        ui.close();
                    }
                }
            });
            if ui.add_enabled(crate::platform::clipboard_has_files(), egui::Button::new("Pegar")).clicked() {
                state.icons.paste(shared);
                ui.close();
            }
            if crate::platform::desktop_can_undo() && ui.button("Deshacer").clicked() {
                state.icons.undo(shared);
                ui.close();
            }
            if ui.button("Actualizar").clicked() {
                state.icons.refresh(shared);
                ui.close();
            }
            ui.separator();
        }
        if ui.button("Abrir el Director").clicked() {
            shared.open_launcher(Some(Tab::Director));
            ui.close();
        }
        ui.menu_button("Fondo", |ui| {
            for style in WallpaperStyle::ALL {
                if cfg.performance.low_end && !matches!(style, WallpaperStyle::Astra | WallpaperStyle::Static) {
                    continue;
                }
                if ui.radio(cfg.desktop.wallpaper == style, style.label()).clicked() {
                    shared.update_config(|c| c.desktop.wallpaper = style);
                    ui.close();
                }
            }
        });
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
            shared.request_scan();
            ui.close();
        }
    });

    // --- Área útil: la barra tapa una franja ---------------------------------------------
    let mut area = full.shrink(MARGIN);
    if cfg.bar.enabled && cfg.bar.dock && cfg.bar.island_enabled && cfg.performance.low_end && monitor == 0 {
        area.min.y += 48.0 * place.as_ref().map_or(1.0, access::bar_zoom) / access::zoom_of(ctx.viewport_id());
    }
    let has_bar = cfg.bar.enabled && (monitor == 0 || cfg.bar.all_monitors);
    if has_bar && crate::platform::DESKTOP_UNDER_BAR {
        // En los puntos de aquí: la barra no se amplía lo mismo.
        let height = cfg.bar.height * place.as_ref().map_or(1.0, access::bar_zoom) / access::zoom_of(ctx.viewport_id());
        match cfg.bar.position {
            BarPosition::Top => area.min.y += height,
            BarPosition::Bottom => area.max.y -= height,
        }
    }

    // Lo que suena, si se quiere aquí.
    if cfg.desktop.widgets.media {
        shared.media.listen(shared);
    }

    // ¿Hay aquí algo que cambie cada segundo? Los demás widgets avisan o aguantan un minuto.
    let mut ticking = false;
    // Iconos y widgets viven en un solo monitor; los demás solo llevan el fondo.
    if monitor == cfg.desktop.content_monitor.min(monitor_count - 1) {
        // --- Widgets: columnas desde la derecha ----------------------------------------------
        let toggles = &cfg.desktop.widgets;
        ticking = (toggles.clock && !theme::still()) || toggles.system || (toggles.agents && !shared.widgets.read().sessions.is_empty());
        let widgets: Vec<(&str, WidgetFn, Option<Tab>)> = [
            (toggles.clock, "clock", w_clock as WidgetFn, None),
            (toggles.media && shared.media.fresh().is_some(), "media", super::media::w_media as WidgetFn, None),
            (toggles.agents && has_agents(shared), "agents", w_agents as WidgetFn, Some(Tab::Agents)),
            (toggles.system, "system", w_system as WidgetFn, Some(Tab::Device)),
            (toggles.health, "health", w_health as WidgetFn, Some(Tab::Device)),
            (toggles.storage, "storage", w_storage as WidgetFn, Some(Tab::Device)),
            (toggles.usage, "usage", w_usage as WidgetFn, Some(Tab::Device)),
        ]
        .into_iter()
        .filter(|(on, ..)| *on)
        .map(|(_, name, f, tab)| (name, f, tab))
        .collect();

        let mut column_x = area.right() - WIDGET_W;
        let mut y = area.top();
        let mut leftmost = area.right();
        // En pantallas estrechas los widgets ceden el sitio a los iconos: siguen en el Director.
        let icons_reserve = if cfg.desktop.show_icons { icons::width_wanted(&mut state.icons, &shared.desktop_items.read(), area.height()) + GAP * 2.0 } else { 0.0 };
        for (name, draw_widget, tab) in widgets {
            let mut chosen = None;
            let mut place = |height: f32| {
                let mut origin = pos2(column_x, y);
                if y + height > area.bottom() && y > area.top() {
                    origin = pos2(column_x - WIDGET_W - GAP, area.top());
                }
                let first_column = origin.x >= area.right() - WIDGET_W;
                if origin.x < area.left() || (!first_column && origin.x < area.left() + icons_reserve) {
                    return None;
                }
                chosen = Some(origin);
                chosen
            };
            let height = draw_widget(&p, shared, &mut place, accent, ui.input(|i| i.time));
            let Some(origin) = chosen else { continue };
            (column_x, y) = (origin.x, origin.y);
            leftmost = leftmost.min(column_x);
            if name == "media" {
                super::media::desktop_card(ui, shared, origin, accent);
            }
            if let Some(tab) = tab {
                let rect = Rect::from_min_size(origin, vec2(WIDGET_W, height));
                let resp = ui.interact(rect, ui.scope_id().with(("widget", name)), Sense::click());
                if resp.hovered() {
                    p.rect_stroke(rect, theme::radius(10.0), Stroke::new(1.0, theme::alpha(accent, 0.45)), StrokeKind::Inside);
                }
                if resp.clicked() {
                    shared.open_launcher(Some(tab));
                }
            }
            y += height + GAP;
        }

        // --- Iconos del escritorio por grupos, en columnas desde la izquierda -------------------
        if cfg.desktop.show_icons {
            let origin = place.as_ref().map_or([0, 0], |m| [m.x, m.y]);
            icons::draw(ui, shared, &mut state.icons, monitor, origin, area, leftmost - GAP * 2.0, &background, accent);
        }
    }

    // --- Cuándo repintar -------------------------------------------------------------------
    let covered = shared.shell.read().is_covered(monitor);
    let wait = if moving {
        Duration::from_secs_f32(1.0 / background_fps(cfg.desktop.fps, state.last_input.elapsed()) as f32)
    } else if covered {
        // Nadie lo ve, ni siquiera la hora: ni una vez por minuto, que sin gráfica cada dibujo a
        // pantalla completa cuesta más de un segundo de procesador. Al destaparse lo despierta el hilo de ventanas.
        return ctx.request_repaint_after(Duration::from_secs(600));
    } else if !ticking {
        Duration::MAX
    } else if shared.playing() {
        Duration::from_secs(5)
    } else {
        // Sin gráfica cada dibujo a pantalla completa cuesta más de un segundo de procesador.
        Duration::from_secs(if theme::software_drawing() { 10 } else if theme::still() { 5 } else { 1 })
    };
    // Los avisos los retira el hilo de ventanas, que ya pide repintar.
    let rest = super::rest(wait, wait.max(Duration::from_secs(60)));
    if wait < Duration::from_secs(5) {
        ctx.request_repaint_after(rest);
    } else {
        // Una espera larga pedida aquí se cumpliría aunque entretanto algo lo tape todo.
        shared.desktop_due(rest);
    }
}

#[cfg(test)]
mod tests {
    use super::stored_size;

    #[test]
    fn idle_caps_only_the_background() {
        let fps = |limit, secs| super::background_fps(limit, std::time::Duration::from_secs(secs));
        assert_eq!(fps(60, 14), 60);
        assert_eq!(fps(30, 15), 15);
        assert_eq!(fps(30, 60), 8);
        assert_eq!(fps(5, 60), 5);
        assert_eq!(fps(0, 0), 1);
    }

    #[test]
    fn a_picture_takes_what_the_biggest_screen_needs() {
        assert_eq!(stored_size((3840, 2160), (1920, 1080)), (1920, 1080));
        // Cubre por los dos lados, también con otra forma.
        assert_eq!(stored_size((4000, 3000), (1920, 1080)), (1920, 1440));
        assert_eq!(stored_size((3000, 4000), (1920, 1080)), (1620, 2160));
        // Nunca se agranda, ni pasa de 4K.
        assert_eq!(stored_size((1280, 720), (3840, 2160)), (1280, 720));
        assert_eq!(stored_size((7680, 4320), (5120, 2880)), (3840, 2160));
        assert_eq!(stored_size((7680, 4320), (0, 0)), (3840, 2160));
    }
}
