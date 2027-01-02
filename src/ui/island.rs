//! La isla nace del marco. La ventana permanece fija y sólo cambia su región nativa.
//! Sin sondeo del ratón ni animación permanente cuando está recogida.
use super::{components, glass, media};
use crate::{
    config::{Config, IslandPosition},
    platform::{self, Monitor},
    state::{Shared, Tab},
    theme,
};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};
use std::{sync::Arc, time::{Duration, Instant}};

const WIDTH: f32 = 400.0;
const ROW: f32 = 59.0;
const PEEK: f32 = 12.0;
const HALF_TAB: f32 = 57.0;
const GRACE: Duration = Duration::from_millis(265);

fn anchored(x: i32, screen: i32, width: i32, margin: i32, anchor: IslandPosition) -> i32 {
    let spare = (screen - width).max(0);
    let inset = margin.min(spare / 2);
    x + match anchor {
        IslandPosition::Left => inset,
        IslandPosition::Center => spare / 2,
        IslandPosition::Right => spare - inset,
    }
}

pub fn placement(m: &Monitor, scale: f32, cfg: &Config, shared: &Shared) -> [i32; 4] {
    let px = |v: f32| (v * scale).round() as i32;
    let (width, height, top) = if cfg.performance.low_end {
        let mut w = 244.0;
        if cfg.bar.island_media && shared.media.fresh().is_some() { w += 104.0; }
        if cfg.bar.discord_controls && glass::discord(shared).is_some() { w += 164.0; }
        (w, 48.0, 10.0)
    } else {
        (WIDTH, 202.0, 0.0)
    };
    let w = px(width).min((m.width - px(16.0)).max(1));
    let x = anchored(m.x, m.width, w, px(16.0), cfg.bar.island_position);
    let y = m.y + px(top);
    [x, y, x + w, y + px(height)]
}

#[derive(Default)]
pub struct Edge {
    phase: f32,
    tick: Option<Instant>,
    leaving: Option<Instant>,
    confirm: Option<(isize, Instant)>,
    #[cfg(windows)]
    mask: platform::GlassMask,
}

fn smooth(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn body(width: f32, phase: f32, extra_rows: u8) -> Rect {
    let half = HALF_TAB.min(width / 2.0);
    let span = half + (width * 0.5 - 14.0 - half).max(0.0) * smooth(phase * 1.42);
    // El borde llega antes que el contenido y rebota unos pocos puntos al soltarlo.
    let bottom = PEEK + (64.0 + ROW * extra_rows as f32) * smooth(phase * 1.22)
        + 3.5 * smooth((phase - 0.54) * 4.0) * (1.0 - smooth((phase - 0.79) / 0.21));
    Rect::from_min_max(pos2(width * 0.5 - span, 0.0), pos2(width * 0.5 + span, bottom))
}

impl Edge {
    fn update(&mut self, ui: &Ui, inside: bool, motion: bool) {
        let now = Instant::now();
        let dt = self.tick.replace(now).map_or(0.016, |t| now.duration_since(t).as_secs_f32().min(0.042));
        let open = if inside {
            self.leaving = None;
            true
        } else if self.phase > 0.0 {
            let elapsed = now.duration_since(*self.leaving.get_or_insert(now));
            if elapsed < GRACE { ui.ctx().request_repaint_after(GRACE - elapsed); }
            elapsed < GRACE
        } else { false };
        if !open { self.confirm = None; }
        let target = if open { 1.0 } else { 0.0 };
        if self.phase == target { return; }
        self.phase = if motion && !theme::still() && theme::motion() && platform::animations_enabled() {
            (self.phase + dt * if open { 3.2 } else { -4.9 }).clamp(0.0, 1.0)
        } else { target };
        // Un último pase registra las áreas de interacción en su posición definitiva.
        ui.ctx().request_repaint();
    }
}

pub fn draw(ui: &mut Ui, shared: &Arc<Shared>, state: &mut Edge, at: [i32; 4]) {
    let cfg = shared.view_config();
    let w = ui.max_rect().width();
    let px = ui.ctx().pixels_per_point();
    let pointer = platform::cursor_at().map(|[x,y]| pos2((x-at[0]) as f32 / px, (y-at[1]) as f32 / px))
        .or_else(|| ui.input(|i| i.pointer.hover_pos()));
    let track = cfg.bar.island_media.then(|| shared.media.fresh()).flatten();
    let discord = cfg.bar.discord_controls.then(|| glass::discord(shared)).flatten();
    let rows = u8::from(track.is_some()) + u8::from(discord.is_some());
    let hit = body(w, if state.phase > 0.0 { 1.0 } else { 0.0 }, rows);
    state.update(ui, pointer.is_some_and(|p| hit.contains(p)), cfg.motion);
    let shape = body(w, state.phase, rows);
    #[cfg(windows)]
    platform::shape_notch(at, [shape.left(), 0.0, shape.right(), shape.bottom()].map(|v| (v * px).round() as i32), &mut state.mask);
    #[cfg(windows)]
    ui.painter().rect_filled(ui.max_rect(), 0.0, Color32::BLACK);
    #[cfg(not(windows))]
    ui.painter().rect_filled(shape, 18.0, Color32::BLACK);

    let accent = glass::tint().unwrap_or_else(|| theme::accent(cfg.accent));
    let light = theme::mix(accent, Color32::WHITE, 0.32);
    let info = shared.widgets.read();
    let summary = info.summary();
    let color = if summary.attention > 0 { theme::WARN } else { light };
    let p = ui.painter();
    let tip = pos2(w * 0.5, shape.bottom() - 5.5);
    let span = 18.0 + 5.0 * state.phase;
    p.rect_filled(Rect::from_center_size(tip, vec2(span * 2.0, 2.5)), 2.0, theme::white(0.35));
    for (x, c) in [(-1.0, color), (1.0, if track.is_some() { Color32::from_rgb(97, 231, 184) } else { accent })] {
        let at = tip + vec2(x * (span + 9.0), 0.0);
        p.circle_filled(at, 4.5, theme::alpha(c, 0.16));
        p.circle_filled(at, 2.0, c);
    }
    if state.phase <= 0.20 { return; }
    let fraction = summary.tasks_done as f32 / summary.tasks_total.max(1) as f32;
    let tasks = format!("{} de {} tareas", summary.tasks_done, summary.tasks_total);
    let (title, line, progress) = if let Some(t) = info.toasts.last() {
        (t.title.clone(), t.message.clone(), fraction)
    } else if summary.attention > 0 {
        ("Agente en espera".to_owned(), tasks, fraction)
    } else if let Some(widget) = info.widgets.iter().max_by_key(|w| w.updated) {
        (widget.title.clone(), widget.progress.map_or_else(|| widget.source.clone(), |v| format!("Progreso  ·  {:.0} %", v * 100.0)), widget.progress.unwrap_or(fraction))
    } else if summary.sessions > 0 {
        (format!("Agentes  ·  {} activos", summary.working), tasks, fraction)
    } else {
        ("LightDesktop".to_owned(), "Abrir agentes".to_owned(), 0.0)
    };
    drop(info);

    let amount = smooth((state.phase - 0.20) / 0.54);
    ui.multiply_opacity(amount);
    let row = |i: u8| {
        let t = smooth((state.phase - 0.20 - i as f32 * 0.10) / 0.60);
        let y = 38.0 + ROW * i as f32 - (1.0 - t) * (19.0 + 8.0 * i as f32);
        Rect::from_center_size(pos2(w * 0.5, y), vec2((w - 48.0).max(1.0), 52.0))
    };
    let first = row(0);
    let gear = Rect::from_center_size(first.right_center() - vec2(26.0, 0.0), vec2(38.0, 38.0));
    let card = Rect::from_min_max(first.min, pos2(gear.left() - 5.0, first.bottom()));
    let agents = ui.interact(card, ui.scope_id().with("agents"), Sense::click());
    let panel = ui.interact(gear, ui.scope_id().with("panel"), Sense::click());
    agents.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Abrir agentes"));
    panel.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Panel rápido"));
    if agents.clicked() { shared.open_launcher(Some(Tab::Agents)); }
    if panel.clicked() { shared.toggle_panel(0); }
    let p = ui.painter();
    bubble(p, card, color, agents.hovered());
    let jewel = card.left_center() + vec2(26.0, 0.0);
    components::ring(p, jewel, 15.5, 2.0, progress, color);
    prism(p, jewel, color);
    labels(p, card.left_center() + vec2(53.0, 0.0), card.width() - 68.0, &title, &line, color);
    p.circle_filled(gear.center(), 23.0, theme::white(if panel.hovered() { 0.22 } else { 0.105 }));
    components::icon(p, components::Icon::Sliders, gear.shrink(9.0), Color32::WHITE);

    if let Some(now) = track.as_ref() {
        let r = row(1);
        let ink = Color32::from_rgb(116, 234, 197);
        bubble(p, r, ink, false);
        let cover = Rect::from_center_size(r.left_center() + vec2(28.0, 0.0), vec2(36.0, 36.0));
        media::cover(p, shared, now, cover, false);
        let (title, artist) = media::island_title(now);
        labels(p, r.left_center() + vec2(56.0, -1.0), r.width() - 172.0, &title, &artist, ink);
        if let Some(t) = media::island_progress(now) {
            let rail = Rect::from_min_size(r.left_bottom() + vec2(56.0, -8.0), vec2((r.width()-174.0).max(2.0), 2.0));
            components::meter(p, rail, t, ink);
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        media::island_controls(ui, shared, now, r.right_center() - vec2(103.0, 0.0), ink);
    }
    if let Some(hwnd) = discord {
        let r = row(rows);
        let violet = Color32::from_rgb(176, 178, 255);
        bubble(p, r, violet, false);
        let badge = r.left_center() + vec2(28.0, 0.0);
        for (i, h) in [5.0, 12.0, 21.0, 10.0, 6.0].into_iter().enumerate() {
            p.rect_filled(Rect::from_center_size(badge + vec2(4.0 * i as f32 - 8.0, 0.0), vec2(2.6, h)), 2.0, violet);
        }
        labels(p, r.left_center() + vec2(51.0, 0.0), r.width()-236.0, "Discord", "Controles de voz", violet);
        let hang = Rect::from_center_size(r.right_center() - vec2(49.0, 0.0), vec2(82.0, 32.0));
        let mic = hang.translate(vec2(-87.0, 0.0));
        let armed = state.confirm.is_some_and(|(id, time)| id == hwnd && time.elapsed() < Duration::from_secs(3));
        let mute = glass::control(ui, mic, "Micrófono", Color32::WHITE);
        let leave = glass::control(ui, hang, if armed { "Confirmar" } else { "Colgar" }, Color32::from_rgb(255, 156, 158));
        if leave && !armed {
            state.confirm = Some((hwnd, Instant::now()));
            ui.ctx().request_repaint();
            ui.ctx().request_repaint_after(Duration::from_secs(3));
        } else if mute || leave {
            state.confirm = None;
            #[cfg(windows)]
            platform::discord_press(shared.clone(), hwnd, leave);
            ui.ctx().request_repaint();
        }
    } else { state.confirm = None; }
}

fn labels(p: &egui::Painter, origin: Pos2, width: f32, title: &str, line: &str, ink: Color32) {
    components::text_fit(p, origin - vec2(0.0, 8.0), Align2::LEFT_CENTER, width.max(1.0), title, theme::bold(13.5), Color32::WHITE);
    components::text_fit(p, origin + vec2(0.0, 8.0), Align2::LEFT_CENTER, width.max(1.0), line, theme::body(11.5), ink);
}

fn bubble(p: &egui::Painter, r: Rect, light: Color32, hot: bool) {
    let base = if theme::high_contrast() { Color32::BLACK } else { Color32::from_gray(18) };
    p.rect_filled(r, 24.0, theme::mix(base, light, if hot { 0.22 } else { 0.09 }));
    p.rect_stroke(r, 24.0, Stroke::new(1.0, theme::alpha(light, if theme::high_contrast() { 1.0 } else { 0.23 })), StrokeKind::Inside);
}

fn prism(p: &egui::Painter, at: Pos2, light: Color32) {
    let top = at - vec2(0.0, 11.0);
    let bottom = at + vec2(0.0, 11.0);
    for (d, color) in [(-1.0, light), (1.0, Color32::from_rgb(112, 209, 240))] {
        let side = at + vec2(d * 9.0, 0.0);
        p.add(egui::Shape::convex_polygon(vec![top, at, side], color, Stroke::NONE));
        p.add(egui::Shape::convex_polygon(vec![bottom, at, side], theme::mix(color, Color32::from_rgb(83, 46, 197), 0.62), Stroke::NONE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edges_are_relative_to_the_primary_screen() {
        assert_eq!(anchored(-1920, 1920, 400, 16, IslandPosition::Left), -1904);
        assert_eq!(anchored(-1920, 1920, 400, 16, IslandPosition::Center), -1160);
        assert_eq!(anchored(-1920, 1920, 400, 16, IslandPosition::Right), -416);
        assert_eq!(anchored(0, 350, 334, 16, IslandPosition::Right), 8);
    }

    #[test]
    fn mask_covers_only_the_visible_rows() {
        for rows in 0..=2 {
            assert_eq!(body(WIDTH, 0.0, rows).size(), vec2(114.0, PEEK));
            assert_eq!(body(WIDTH, 1.0, rows).height(), 76.0 + ROW * rows as f32);
            for i in 0..=100 {
                let r = body(WIDTH, i as f32 / 100.0, rows);
                assert!(r.left() >= 14.0 && r.right() <= WIDTH - 14.0 && r.bottom() <= 202.0);
            }
        }
    }
}
