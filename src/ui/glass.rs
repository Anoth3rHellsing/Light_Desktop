//! Vidrio vivo. La textura es pequeña, compartida y estática. Sólo el reflejo sigue al puntero.
use super::{components, media};
use crate::{state::{Shared, Tab}, theme};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui};
use std::{sync::Arc, time::{Duration, Instant}};

pub const TITLE: &str = "LightDesktop Isla";

pub fn island_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("ld-activity")
}

pub fn discord_name(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    ["Discord.exe", "DiscordPTB.exe", "DiscordCanary.exe"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

pub fn dock_rect(full: Rect, count: usize, extra: f32) -> Rect {
    let w = (314.0 + count.min(32) as f32 * 46.0 + extra).min((full.width() - 16.0).max(1.0));
    Rect::from_center_size(full.center(), vec2(w, (full.height() - 14.0).max(1.0)))
}

pub fn lift(ui: &Ui, id: egui::Id, hot: bool) -> f32 {
    if theme::motion() && !theme::still() { ui.ctx().animate_bool_with_time(id.with("lift"), hot, 0.16) } else { 0.0 }
}

fn grain(ctx: &egui::Context) -> egui::TextureHandle {
    let key = egui::Id::unique("vidrio-relieve");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) { return t; }
    let mut seed = 1789u32;
    let mut rgba = Vec::with_capacity(128 * 128 * 4);
    for _ in 0..128 * 128 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let value = (seed >> 24) as u8;
        let v = if value > 128 { 255 } else { 0 };
        rgba.extend_from_slice(&[v, v, v, value.abs_diff(128) / 4]);
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([128, 128], &rgba);
    let mut options = egui::TextureOptions::LINEAR;
    options.wrap_mode = egui::TextureWrapMode::Repeat;
    let t = ctx.load_texture("vidrio-relieve", image, options);
    ctx.data_mut(|d| d.insert_temp(key, t.clone()));
    t
}

// Compartir el tinte entre ventanas sin tomar el bloqueo de configuración por cada tarjeta.
static TINT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_tint(cfg: &crate::config::Config) {
    let [r,g,b] = cfg.bar.tint.unwrap_or_else(|| cfg.accent.rgb());
    let rgba = [r,g,b,(cfg.bar.enabled && cfg.bar.dock) as u8];
    TINT.store(u32::from_le_bytes(rgba), std::sync::atomic::Ordering::Relaxed);
}

fn tint() -> Option<Color32> {
    let [r,g,b,on] = TINT.load(std::sync::atomic::Ordering::Relaxed).to_le_bytes();
    (on != 0 && !theme::high_contrast() && !theme::low_end()).then(|| Color32::from_rgb(r,g,b))
}

pub fn panel(p: &egui::Painter, rect: Rect, opacity: f32) -> bool {
    let Some(color) = tint() else { return false };
    if rect.height() < 32.0 || rect.width() < 32.0 || !p.clip_rect().intersects(rect) { return false; }
    let base = theme::mix(theme::panel(), color, 0.14);
    super::components::shadow(p, rect, 16.0);
    p.rect_filled(rect, 16.0, theme::alpha(base, opacity.clamp(0.70, 0.94)));
    let t = grain(p.ctx());
    let uv = Rect::from_min_size(pos2(0.0,0.0), rect.size()/128.0);
    p.add(egui::epaint::RectShape::filled(rect, 16.0, theme::white(0.38)).with_texture(t.id(), uv));
    p.rect_stroke(rect, 16.0, Stroke::new(1.0, theme::white(0.22)), StrokeKind::Inside);
    true
}

pub fn surface(ui: &Ui, rect: Rect, accent: Color32) {
    let p = ui.painter();
    let radius = rect.height() * 0.48;
    let base = theme::mix(Color32::from_rgb(12, 17, 29), tint().unwrap_or(accent), 0.32);
    p.rect_filled(rect, radius, if theme::high_contrast() { theme::bg0() } else { base });
    if !theme::high_contrast() && !theme::low_end() {
        let t = grain(ui.ctx());
        p.image(t.id(), rect, Rect::from_min_size(pos2(0.0, 0.0), rect.size() / 106.0), Color32::WHITE);
        let x = if theme::motion() { ui.input(|i| i.pointer.hover_pos()).map(|v| v.x) } else { None };
        let x = x.unwrap_or(rect.left() + rect.width() * 0.31);
        let clip = p.with_clip_rect(rect);
        for i in 0..12 {
            let k = i as f32 / 12.0;
            clip.circle_filled(pos2(x, rect.top() - 10.0), 16.0 + k * 78.0, theme::white(0.014));
        }
        p.line_segment([pos2(rect.left()+radius, rect.top()+1.0), pos2(rect.right()-radius, rect.top()+1.0)], Stroke::new(1.0, theme::white(0.38)));
    }
    p.rect_stroke(rect.shrink(0.5), radius, Stroke::new(1.0, theme::white(0.36)), StrokeKind::Inside);
}

#[derive(Default)]
pub struct Island {
    confirm: Option<(isize, Instant)>,
    #[cfg(windows)]
    shape: Option<(isize, [i32; 4], u8)>,
}

fn control(ui: &Ui, rect: Rect, name: &str, color: Color32) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(name), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    ui.painter().rect_filled(rect, 14.0, theme::alpha(color, if resp.hovered() { 0.29 } else { 0.12 }));
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, name, theme::bold(11.5), color);
    resp.clicked()
}

pub fn discord(shared: &Shared) -> Option<isize> {
    shared.shell.read().windows.iter().find(|w| discord_name(&w.exe)).map(|w| w.hwnd)
}

pub fn opacity(frost: u8) -> u8 {
    if theme::high_contrast() || theme::low_end() { 255 } else { (frost.clamp(72,98) as f32 * 2.55).round() as u8 }
}

pub fn island(ui: &mut Ui, shared: &Arc<Shared>, state: &mut Island, at: [i32; 4]) {
    let cfg = shared.view_config();
    let accent = theme::accent(cfg.accent);
    let r = ui.max_rect();
    #[cfg(windows)]
    crate::platform::shape_glass(TITLE, Some(at), [0,0,at[2]-at[0],at[3]-at[1]], opacity(cfg.bar.frost), &mut state.shape);
    #[cfg(not(windows))]
    let _ = at;
    surface(ui, r, accent);
    let cy = r.center().y;
    let mut right = r.right() - 12.0;
    if let Some(hwnd) = cfg.bar.discord_controls.then(|| discord(shared)).flatten() {
        let confirm = state.confirm.is_some_and(|(h, t)| h == hwnd && t.elapsed() < Duration::from_secs(3));
        let hang = Rect::from_center_size(pos2(right - 38.0, cy), vec2(76.0, 30.0));
        let mic = hang.translate(vec2(-80.0, 0.0));
        let mute = control(ui, mic, "Micrófono", Color32::WHITE);
        let leave = control(ui, hang, if confirm { "Confirmar" } else { "Colgar" }, Color32::from_rgb(255, 173, 169));
        if leave && !confirm {
            state.confirm = Some((hwnd, Instant::now()));
            ui.ctx().request_repaint();
            ui.ctx().request_repaint_after(Duration::from_secs(3));
        } else if mute || leave {
            state.confirm = None;
            #[cfg(windows)]
            crate::platform::discord_press(shared.clone(), hwnd, leave);
            ui.ctx().request_repaint();
        }
        right -= 164.0;
    } else { state.confirm = None; }
    let playing = cfg.bar.show_media.then(|| shared.media.fresh()).flatten();
    if let Some(now) = &playing {
        media::island_controls(ui, shared, now, pos2(right - 94.0, cy), accent);
        right -= 104.0;
    }
    let slot = Rect::from_min_max(pos2(r.left()+12.0, r.top()+4.0), pos2(right, r.bottom()-4.0));
    let mut artwork = false;
    let (title, line, color) = {
        let data = shared.widgets.read();
        let a = data.summary();
        let tasks = format!("{} / {} tareas", a.tasks_done, a.tasks_total);
        if let Some(msg) = data.toasts.last() {
            (msg.title.clone(), msg.message.clone(), accent)
        } else if a.attention > 0 {
            ("Agente en espera".to_owned(), tasks, theme::WARN)
        } else if let Some(now) = &playing {
            artwork = true;
            let (title, artist) = media::island_title(now);
            (title, if a.working > 0 { format!("{artist}  ·  {tasks}") } else { artist }, accent)
        } else if let Some(w) = data.widgets.iter().max_by_key(|w| w.updated) {
            (w.title.clone(), w.progress.map_or_else(|| w.source.clone(), |v| format!("{:.0} %", v * 100.0)), accent)
        } else if a.sessions > 0 {
            (format!("Agentes · {} activos", a.working), tasks, accent)
        } else {
            ("LightDesktop".to_owned(), "Abrir agentes".to_owned(), accent)
        }
    };
    let p = ui.painter();
    let center = pos2(slot.left()+13.0, cy);
    if let Some(track) = playing.as_ref().filter(|_| artwork) {
        media::cover(p, shared, track, Rect::from_center_size(center, vec2(28.0,28.0)), false);
    } else {
        p.circle_filled(center, 10.0, theme::alpha(color, 0.17));
        p.circle_stroke(center, 7.0, Stroke::new(1.0, color));
        p.circle_filled(center, 3.0, color);
    }
    let x = slot.left()+32.0;
    components::text_fit(p, pos2(x, cy-7.5), Align2::LEFT_CENTER, (right-x).max(8.0), &title, theme::bold(13.0), Color32::WHITE);
    components::text_fit(p, pos2(x, cy+8.0), Align2::LEFT_CENTER, (right-x).max(8.0), &line, theme::body(11.0), theme::white(0.82));
    if ui.interact(slot, ui.scope_id().with("agents"), Sense::click()).clicked() { shared.open_launcher(Some(Tab::Agents)); }
}

/// Composición reproducible que un cliente MCP puede diseñar sin enviar código.
pub fn orbits(p: &egui::Painter, rect: Rect, cfg: &crate::config::DesktopConfig, shared: &Shared, time: f32, accent: Color32) {
    let (progress, attention, busy) = {
        let store = shared.widgets.read();
        let summary = store.summary();
        let progress = store.widgets.iter().filter_map(|w| w.progress.map(|v| (w.updated,v))).max_by_key(|v| v.0)
            .map(|(_,v)| v.clamp(0.0,1.0)).unwrap_or_else(|| summary.tasks_done as f32 / summary.tasks_total.max(1) as f32);
        (progress, summary.attention > 0, summary.working > 0)
    };
    let tint = if attention { theme::WARN } else { accent };
    let mut seed = cfg.orbit_seed.wrapping_mul(0x9E37_79B9);
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.0
    };
    let size = rect.height().min(rect.width());
    let center = rect.center() + vec2((random()-0.5)*0.24, (random()-0.5)*0.16) * size;
    let tau = std::f32::consts::TAU;
    let rings = cfg.orbit_count.clamp(2,10);
    let tilt = (random()-0.5)*1.4;
    let speed = if busy { 0.13 } else { 0.038 };
    for i in 0..rings {
        let k = (i+1) as f32 / rings as f32;
        let angle = tilt + k*0.65 + 0.065*(time*0.14 + k*2.0).sin();
        let axis = vec2(angle.cos(),angle.sin()) * size * (0.10+0.42*k);
        let minor = vec2(-axis.y,axis.x)*(0.24 + 0.12*random());
        let point = |a: f32| center + axis*a.cos() + minor*a.sin();
        let pts = (0..96).map(|j| point(tau*j as f32/96.0)).collect();
        p.add(egui::Shape::closed_line(pts, Stroke::new(1.1, theme::alpha(tint,0.21))));
        let phase = if i==0 { tau * progress - tau/4.0 } else { random()*tau + time*speed/(0.6+k) };
        if i == 0 && progress > 0.0 {
            let pts = (0..=64).map(|j| point(tau*(progress*j as f32/64.0-0.25))).collect();
            p.add(egui::Shape::line(pts, Stroke::new(2.3, theme::alpha(tint,0.8))));
        }
        let at = point(phase);
        for j in (1..=6).rev() { p.circle_filled(at, 4.0*j as f32, theme::alpha(tint,0.055)); }
        p.circle_filled(at, if i==0 { 5.0 } else { 2.8 }, theme::mix(tint,Color32::WHITE,0.50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glass_fits_even_on_narrow_displays() {
        let screen = Rect::from_min_size(pos2(0.0,0.0), vec2(640.0,64.0));
        let dock = dock_rect(screen, 200, 94.0);
        assert_eq!(dock.center(), screen.center());
        assert!(screen.contains_rect(dock));
        assert_eq!(dock.bottom(),57.0);
    }
    #[test]
    fn discord_only_matches_desktop_clients() {
        assert!(discord_name(r"C:\Discord\Discord.exe"));
        assert!(!discord_name("notdiscord.exe"));
        assert!(!discord_name("Discord.exe.bak"));
    }
}
