//! La barra: Director, apps fijadas, ventanas abiertas, agentes, métricas y reloj.

use super::components::{self, Icon};
use super::wallpaper;
use crate::config::{UiStyle, WallpaperStyle};
use crate::platform::{self, TrayButton};
use crate::state::{Shared, Tab};
use crate::system::Sampling;
use crate::theme;
use crate::widgets::AgentStatus;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Sense, Stroke, StrokeKind};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct BarUi {
    /// Orden estable de las ventanas (por antigüedad), no por quién está encima.
    order: Vec<isize>,
    /// Imágenes de los iconos de la bandeja ya subidas a la GPU, con su versión.
    tray_textures: HashMap<u64, (u64, egui::TextureHandle)>,
    tray_expanded: bool,
    tray_hovered: Option<u64>,
    /// Lo último que se le dijo a la plataforma sobre dónde están la barra y cada icono.
    tray_layout: ([i32; 4], Vec<(u64, [i32; 4])>),
    /// Imagen de fondo (estilo Cristal con fondo de imagen): la barra la deja ver.
    image: Option<(String, Option<egui::TextureHandle>)>,
    /// Botón de ventana con el ratón encima, y desde cuándo.
    hovered: Option<(isize, Instant)>,
}

/// Lo que hay que esperar sobre un botón para ver su miniatura.
const PEEK_AFTER: Duration = Duration::from_millis(400);

/// Iconos de la bandeja a la vista mientras no se despliega.
const TRAY_COLLAPSED: usize = 6;
const TRAY_CELL: f32 = 26.0;

/// Dibuja la bandeja propia de derecha a izquierda desde `right` y devuelve el nuevo borde.
fn draw_tray(ui: &mut egui::Ui, state: &mut BarUi, bar: Rect, right: f32, room: f32) -> f32 {
    let icons = platform::tray_icons();
    state.tray_textures.retain(|id, _| icons.iter().any(|i| i.id == *id));
    if icons.is_empty() {
        state.tray_expanded = false;
    }
    let painter = ui.painter().clone();
    let cell = |x: f32, w: f32| Rect::from_min_max(pos2(x, bar.top() + 6.0), pos2(x + w, bar.bottom() - 6.0));

    // Cuántos caben: desplegada no puede comerse toda la barra.
    let fit = ((room / TRAY_CELL).floor() as usize).max(1);
    let overflow = icons.len() > TRAY_COLLAPSED.min(fit);
    let shown = if state.tray_expanded { icons.len().min(fit) } else { icons.len().min(TRAY_COLLAPSED).min(fit) };
    let hidden = icons.len() - shown;

    let mut x = right - TRAY_CELL * shown as f32;
    let start = x;
    let mut hovered = None;
    let mut rects = Vec::with_capacity(shown);
    // Píxeles de pantalla: hay programas que colocan sus ventanas junto a su icono.
    let scale = ui.ctx().pixels_per_point();
    let origin = ui.input(|i| i.viewport().inner_rect).map_or(egui::Pos2::ZERO, |r| r.min);
    let px = |r: Rect| {
        let at = |v: f32, o: f32| ((o + v) * scale).round() as i32;
        [at(r.left(), origin.x), at(r.top(), origin.y), at(r.right(), origin.x), at(r.bottom(), origin.y)]
    };

    for icon in icons.iter().take(shown) {
        let r = cell(x, TRAY_CELL);
        let resp = ui.interact(r, ui.scope_id().with(("tray", icon.id)), Sense::click());
        hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
        let image_rect = Rect::from_center_size(r.center(), vec2(16.0, 16.0));

        let cached = state.tray_textures.get(&icon.id).map(|(version, _)| *version);
        if icon.image != 0 && cached != Some(icon.image) {
            if let Some(image) = platform::tray_icon_image(icon.id) {
                let pixels = egui::ColorImage::from_rgba_premultiplied([image.width as usize, image.height as usize], &image.rgba);
                let texture = ui.ctx().load_texture(format!("tray-{}", icon.id), pixels, egui::TextureOptions::LINEAR);
                state.tray_textures.insert(icon.id, (icon.image, texture));
            }
        } else if icon.image == 0 {
            state.tray_textures.remove(&icon.id);
        }
        match state.tray_textures.get(&icon.id) {
            Some((_, texture)) => {
                painter.image(texture.id(), image_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => components::monogram(&painter, image_rect, &icon.tip, theme::text_dim()),
        }

        if resp.hovered() {
            hovered = Some((icon.id, icon.tip.clone()));
        }
        if resp.double_clicked() {
            platform::tray_click(icon.id, TrayButton::Left, true);
        } else if resp.clicked() {
            platform::tray_click(icon.id, TrayButton::Left, false);
        }
        if resp.secondary_clicked() {
            platform::tray_click(icon.id, TrayButton::Right, false);
        }
        if resp.middle_clicked() {
            platform::tray_click(icon.id, TrayButton::Middle, false);
        }

        rects.push((icon.id, px(r)));
        x += TRAY_CELL;
    }
    let layout = (px(bar), rects);
    if layout != state.tray_layout {
        platform::tray_set_rects(layout.0, layout.1.clone());
        state.tray_layout = layout;
    }
    if icons.is_empty() {
        return right;
    }

    let mut left = start;
    if overflow {
        let r = cell(left - 22.0, 22.0);
        let resp = ui.interact(r, ui.scope_id().with("tray-more"), Sense::click());
        hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
        let color = if resp.hovered() { theme::text() } else { theme::text_dim() };
        let glyph = if state.tray_expanded { Icon::ChevronRight } else { Icon::ChevronLeft };
        components::icon(&painter, glyph, Rect::from_center_size(r.center(), vec2(12.0, 12.0)), color);
        if !state.tray_expanded && hidden > 0 {
            painter.text(pos2(r.center().x, r.bottom() - 4.0), Align2::CENTER_CENTER, format!("+{hidden}"), theme::body(8.5), theme::text_faint());
        }
        if resp.clicked() {
            state.tray_expanded = !state.tray_expanded;
        }
        left = r.left();
    }

    // El texto del icono se enseña dentro de la propia barra: la ventana no tiene más alto.
    let hovered_id = hovered.as_ref().map(|(id, _)| *id);
    if hovered_id != state.tray_hovered {
        state.tray_hovered = hovered_id;
        if let Some(id) = hovered_id {
            platform::tray_hover(id);
        }
    }
    if let Some((_, tip)) = hovered {
        let text = tip.lines().map(str::trim).filter(|l| !l.is_empty()).take(2).collect::<Vec<_>>().join(" · ");
        if !text.is_empty() {
            let top = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("tray-tip")));
            let max_w = (left - bar.left() - 24.0).clamp(80.0, 420.0);
            let galley = top.layout_no_wrap(text.clone(), theme::body(12.5), theme::text());
            let w = (galley.size().x + 22.0).min(max_w);
            let r = Rect::from_min_max(pos2(left - 6.0 - w, bar.top() + 6.0), pos2(left - 6.0, bar.bottom() - 6.0));
            top.rect(r, theme::radius(6.0), theme::mix(theme::bg1(), Color32::WHITE, 0.08), Stroke::new(1.0, theme::line()), egui::StrokeKind::Inside);
            components::text_fit(&top, pos2(r.left() + 11.0, r.center().y), Align2::LEFT_CENTER, w - 22.0, &text, theme::body(12.5), theme::text());
        }
    }
    left - 2.0
}

fn hover_fill(ui: &egui::Ui, rect: Rect, hovered: bool, pressed: bool) {
    if pressed {
        ui.painter().rect_filled(rect, theme::radius(6.0), theme::white(0.12));
    } else if hovered {
        ui.painter().rect_filled(rect, theme::radius(6.0), theme::white(0.07));
    }
}

fn separator(ui: &egui::Ui, x: f32, rect: Rect) {
    ui.painter().vline(x, (rect.center().y - 9.0)..=(rect.center().y + 9.0), Stroke::new(1.0, theme::line()));
}

/// Nombre de ejecutable legible para las iniciales cuando no hay icono.
pub fn exe_label(exe: &str) -> String {
    crate::system::usage::pretty_exe(exe)
}

/// Dibuja la barra de un monitor. La del principal (`monitor == 0`) lleva además las métricas
/// y los accesos a lo que sigue viviendo en la barra de Windows.
pub fn draw(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut BarUi, monitor: usize) {
    let primary = monitor == 0;
    let rect = ui.max_rect();
    let cfg = shared.config.read().clone();
    let accent = theme::accent(cfg.accent);
    let painter = ui.painter().clone();
    let top_bar = cfg.bar.position == crate::config::BarPosition::Top;

    // En Cristal la barra es un vidrio sobre el fondo dinámico: se pinta el trozo que le toca,
    // como si la ventana fuese transparente (lo que hay debajo es siempre el escritorio).
    let playing = shared.playing();
    let image = if theme::style() == UiStyle::Glass && cfg.desktop.wallpaper == WallpaperStyle::Image {
        super::desktop::wallpaper_image(ui.ctx(), &mut state.image, &cfg.desktop.image_path)
    } else {
        state.image = None;
        None
    };
    components::bar_surface(&painter, rect, top_bar, |clipped| {
        let screen_h = shared.shell.read().monitors.get(monitor).map_or(rect.height(), |m| m.logical_size()[1]).max(rect.height());
        let top = if top_bar { rect.top() } else { rect.bottom() - screen_h };
        let screen = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), screen_h));
        // Mientras se juega no se anima: el trozo de fondo se queda quieto.
        let time = if playing { 0.0 } else { shared.started.elapsed().as_secs_f64() };
        wallpaper::paint(clipped, screen, &wallpaper::Scene { style: cfg.desktop.wallpaper, accent, time, energy: 0.0, dim: 0.0, image });
    });

    let cy = rect.center().y;
    let cell = |x: f32, w: f32| Rect::from_min_max(pos2(x, rect.top() + 6.0), pos2(x + w, rect.bottom() - 6.0));

    // --- Izquierda: Director + fijadas -------------------------------------------------
    let mut x = rect.left() + 6.0;
    let launcher_open = shared.ui.lock().launcher_open;
    {
        let r = cell(x, 44.0);
        let resp = ui.interact(r, ui.scope_id().with("director"), Sense::click());
        if launcher_open {
            painter.rect_filled(r, theme::radius(6.0), theme::alpha(accent, 0.16));
        } else {
            hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
        }
        components::icon(&painter, Icon::Logo, Rect::from_center_size(r.center(), vec2(18.0, 18.0)), accent);
        if resp.clicked() {
            shared.toggle_launcher();
        }
        x = r.right() + 6.0;
    }

    let pinned: Vec<(String, String, String, [u8; 3])> = {
        let catalog = shared.catalog.read();
        cfg.apps
            .pinned
            .iter()
            .filter_map(|id| catalog.get(id))
            .map(|a| (a.id.clone(), a.name.clone(), a.icon_key.clone(), crate::apps::category(a.category(&cfg.apps)).color))
            .collect()
    };
    for (id, name, icon_key, color) in &pinned {
        let r = cell(x, 36.0);
        let resp = ui.interact(r, ui.scope_id().with(("pin", id)), Sense::click());
        hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
        components::app_icon(&painter, shared, icon_key, name, Rect::from_center_size(r.center(), vec2(22.0, 22.0)), theme::rgb(*color));
        if resp.clicked() {
            shared.launch_app(id);
        }
        x = r.right() + 2.0;
    }
    if !pinned.is_empty() {
        x += 6.0;
    }
    separator(ui, x, rect);
    x += 8.0;

    // --- Derecha: se calcula de fuera hacia dentro ------------------------------------
    let mut right = rect.right() - 8.0;
    let now = chrono::Local::now();

    // Reloj. Clic: el panel rápido; con Explorer debajo, sus notificaciones y su calendario.
    {
        let w = 78.0;
        let r = cell(right - w, w);
        let resp = ui.interact(r, ui.scope_id().with("clock"), Sense::click());
        let panel = shared.panel_monitor();
        if panel == Some(monitor) {
            painter.rect_filled(r, theme::radius(6.0), theme::alpha(accent, 0.16));
        } else {
            hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
        }
        // Pulsar en otra parte de la barra lo cierra: como la barra no toma el foco, él no se entera.
        if panel.is_some() && !resp.contains_pointer() && ui.input(|i| i.pointer.any_pressed()) {
            shared.close_panel("clic en la barra");
        }
        painter.text(pos2(r.center().x, cy - 7.0), Align2::CENTER_CENTER, now.format("%H:%M").to_string(), theme::display(15.0), theme::text());
        painter.text(pos2(r.center().x, cy + 9.0), Align2::CENTER_CENTER, super::short_date(&now), theme::body(10.5), theme::text_dim());
        let seen: Vec<String> = ui.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::PointerButton { .. } | egui::Event::PointerGone | egui::Event::PointerMoved(_))).map(|e| format!("{e:?}")).collect());
        if !seen.is_empty() {
            super::quick_panel::trace(&format!("BARRA clic {} encima {} contiene {} {}", resp.clicked(), resp.hovered(), resp.contains_pointer(), seen.join(";")));
        }
        if resp.clicked() {
            if platform::is_shell() {
                shared.toggle_panel(monitor);
            } else {
                platform::send_win_combo('N');
            }
        }
        right = r.left() - 4.0;
    }

    // Como shell, el volumen y la red van aquí: los ajustes rápidos de Windows son de Explorer.
    if primary && platform::is_shell() {
        let quick = *shared.quick.read();
        if let Some(volume) = quick.volume {
            let w = 58.0;
            let r = cell(right - w, w);
            let resp = ui.interact(r, ui.scope_id().with("volume"), Sense::click());
            hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
            let silent = volume.muted || volume.level <= 0.004;
            let color = if silent { theme::text_faint() } else if resp.hovered() { theme::text() } else { theme::text_dim() };
            components::icon(&painter, if silent { Icon::VolumeMuted } else { Icon::Volume }, Rect::from_center_size(pos2(r.left() + 17.0, cy), vec2(15.0, 15.0)), color);
            painter.text(pos2(r.right() - 7.0, cy), Align2::RIGHT_CENTER, format!("{:.0}", volume.level * 100.0), theme::body(12.0), color);
            // Rueda: dos puntos por muesca, como Windows. Clic: silencio. Clic derecho: Sonido.
            let mut changed = volume;
            if resp.hovered() {
                let notches = components::wheel_notches(ui);
                if notches != 0.0 {
                    changed.level = (volume.level + notches * 0.02).clamp(0.0, 1.0);
                    // Subir el volumen con el sonido apagado lo vuelve a encender.
                    if notches > 0.0 {
                        changed.muted = false;
                    }
                }
            }
            if resp.clicked() {
                changed.muted = !volume.muted;
            }
            if resp.secondary_clicked() {
                platform::open_sound_settings();
            }
            if changed != volume {
                if changed.level != volume.level {
                    platform::set_volume(changed.level);
                }
                if changed.muted != volume.muted {
                    platform::set_muted(changed.muted);
                }
                // Sin esperar al siguiente repaso: la barra responde a la rueda al momento.
                shared.quick.write().volume = Some(changed);
                ui.ctx().request_repaint();
            }
            resp.on_hover_text(if volume.muted { "Volumen: en silencio".to_string() } else { format!("Volumen: {:.0} %", volume.level * 100.0) });
            right = r.left() - 2.0;
        }
        {
            use platform::Network;
            let r = cell(right - 30.0, 30.0);
            let resp = ui.interact(r, ui.scope_id().with("network"), Sense::click());
            hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
            let (glyph, color) = match quick.network {
                Network::Internet => (Icon::Network, if resp.hovered() { theme::text() } else { theme::text_dim() }),
                Network::Local => (Icon::Network, theme::WARN),
                Network::Offline => (Icon::NetworkOff, theme::BAD),
                Network::Unknown => (Icon::Network, theme::text_faint()),
            };
            components::icon(&painter, glyph, Rect::from_center_size(r.center(), vec2(15.0, 15.0)), color);
            if resp.clicked() {
                platform::open_network_settings();
            }
            resp.on_hover_text(quick.network.label());
            right = r.left() - 2.0;
        }
    }

    // Accesos a lo que vive en la barra de Windows: notificaciones, ajustes rápidos y bandeja.
    let peeking = shared.ui.lock().peek_until.map_or(false, |t| t > Instant::now());
    // Con la bandeja propia los iconos van en la barra y el vistazo a la de Windows sobra.
    let own_tray = primary && platform::tray_active();
    for (name, glyph, active) in [("bell", Icon::Bell, false), ("quick", Icon::Sliders, false), ("tray", Icon::ChevronUp, peeking)] {
        // Notificaciones, ajustes rápidos y bandeja de Windows son de Explorer: sin él no existen.
        if !primary || platform::is_shell() || (own_tray && name == "tray") {
            break;
        }
        let r = cell(right - 30.0, 30.0);
        let resp = ui.interact(r, ui.scope_id().with(name), Sense::click());
        if active {
            painter.rect_filled(r, theme::radius(6.0), theme::alpha(accent, 0.16));
        } else {
            hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
        }
        let color = if resp.hovered() || active { theme::text() } else { theme::text_dim() };
        components::icon(&painter, glyph, Rect::from_center_size(r.center(), vec2(14.0, 14.0)), color);
        if resp.clicked() {
            match name {
                "bell" => crate::platform::send_win_combo('N'),
                "quick" => crate::platform::send_win_combo('A'),
                _ => {
                    let mut ui_state = shared.ui.lock();
                    if peeking {
                        ui_state.peek_until = None;
                        drop(ui_state);
                        crate::platform::peek_native_taskbar(false);
                    } else {
                        ui_state.peek_until = Some(Instant::now() + Duration::from_secs(25));
                        drop(ui_state);
                        crate::platform::peek_native_taskbar(true);
                    }
                }
            }
        }
        right = r.left() - 2.0;
    }
    if !own_tray {
        // Al volver a activarla hay que contarle otra vez dónde está todo.
        state.tray_layout = Default::default();
        state.tray_textures.clear();
    }
    if own_tray {
        let room = (right - x - 260.0).max(TRAY_CELL);
        right = draw_tray(ui, state, rect, right, room);
    }
    right -= 4.0;
    separator(ui, right, rect);
    right -= 8.0;

    // Métricas (clic: pestaña Dispositivo).
    if cfg.bar.show_metrics && primary {
        let metrics = shared.metrics.read().clone();
        let mut items: Vec<(&str, String, f32)> = Vec::new();
        if let Some(b) = metrics.battery {
            items.push((if b.charging { "CARGA" } else { "BAT" }, format!("{} %", b.percent), 1.0 - b.percent as f32 / 100.0));
        }
        items.push(("RAM", format!("{:.0} %", metrics.mem_fraction() * 100.0), metrics.mem_fraction()));
        if let Some(gpu) = &metrics.gpu {
            items.push(("GPU", format!("{:.0} %", gpu.usage), gpu.usage / 100.0));
        }
        items.push(("CPU", format!("{:.0} %", metrics.cpu), metrics.cpu / 100.0));
        // En pausa no hay dato que enseñar: mejor un guion que un número viejo.
        let paused = metrics.sampling == Sampling::Paused;

        let w = 52.0;
        let total = w * items.len() as f32;
        let area = cell(right - total, total);
        let resp = ui.interact(area, ui.scope_id().with("metrics"), Sense::click());
        hover_fill(ui, area, resp.hovered(), resp.is_pointer_button_down_on());
        for (i, (label, value, load)) in items.iter().rev().enumerate() {
            let cx = area.left() + w * (i as f32 + 0.5);
            let battery = *label == "BAT" || *label == "CARGA";
            // En batería "carga" es lo que falta: poca batería = rojo, igual que mucha CPU.
            let color = components::load_color(if battery { *load * 1.05 } else { *load }, theme::text());
            components::caps(&painter, pos2(cx, cy - 8.0), Align2::CENTER_CENTER, label, 8.5, theme::text_faint());
            if paused && !battery {
                painter.text(pos2(cx, cy + 7.0), Align2::CENTER_CENTER, "–", theme::body(12.0), theme::text_faint());
            } else {
                painter.text(pos2(cx, cy + 7.0), Align2::CENTER_CENTER, value, theme::body(12.0), color);
            }
        }
        if resp.clicked() {
            shared.open_launcher(Some(Tab::Device));
        }
        right = area.left() - 6.0;

        // Modo juego: avisa de que las cifras de al lado ya no van en tiempo real.
        if metrics.sampling != Sampling::Live {
            let detail = match metrics.sampling {
                Sampling::Slow(secs) => format!("cada {secs} s"),
                _ => "en pausa".to_string(),
            };
            let w = 62.0;
            let r = cell(right - w, w);
            let resp = ui.interact(r, ui.scope_id().with("game-mode"), Sense::click());
            painter.rect(r, theme::radius(6.0), theme::alpha(theme::WARN, if resp.hovered() { 0.16 } else { 0.09 }), Stroke::new(1.0, theme::alpha(theme::WARN, 0.30)), egui::StrokeKind::Inside);
            components::caps(&painter, pos2(r.center().x, cy - 8.0), Align2::CENTER_CENTER, "Juego", 8.5, theme::WARN);
            painter.text(pos2(r.center().x, cy + 7.0), Align2::CENTER_CENTER, detail, theme::body(10.5), theme::text_dim());
            if resp.clicked() {
                shared.open_launcher(Some(Tab::Settings));
            }
            right = r.left() - 6.0;
        }
        separator(ui, right, rect);
        right -= 8.0;
    }

    // Agentes: qué está haciendo Claude Code (u otro cliente MCP) ahora mismo.
    let (summary, headline, widgets_count) = {
        let store = shared.widgets.read();
        let summary = store.summary();
        let headline = store
            .sessions
            .iter()
            .filter(|s| s.status != AgentStatus::Ended)
            .max_by_key(|s| (s.status == AgentStatus::Attention, s.status == AgentStatus::Working, s.updated))
            .map(|s| (s.project.clone(), s.activity.clone(), s.status));
        (summary, headline, store.widgets.len())
    };
    let mut working = false;
    if summary.sessions > 0 || widgets_count > 0 {
        let (text, color) = match &headline {
            Some((project, activity, status)) if summary.sessions == 1 => {
                let who = if project.is_empty() { "Agente" } else { project.as_str() };
                (format!("{who} · {activity}"), super::cards::status_color(*status, accent))
            }
            Some(_) => {
                let mut parts = vec![format!("{} agentes", summary.sessions)];
                if summary.attention > 0 {
                    parts.push(format!("{} te necesita{}", summary.attention, if summary.attention == 1 { "" } else { "n" }));
                } else if summary.working > 0 {
                    parts.push(format!("{} trabajando", summary.working));
                }
                let color = if summary.attention > 0 { theme::WARN } else if summary.working > 0 { accent } else { theme::text_faint() };
                (parts.join(" · "), color)
            }
            None => (format!("{widgets_count} widget{}", if widgets_count == 1 { "" } else { "s" }), theme::text_faint()),
        };
        working = summary.working > 0;
        let tasks = if summary.tasks_total > 0 { format!("  {}/{}", summary.tasks_done, summary.tasks_total) } else { String::new() };
        let max_w = ((right - x) * 0.42).clamp(120.0, 340.0);
        let galley = painter.layout_no_wrap(format!("{text}{tasks}"), theme::body(12.5), theme::text());
        let w = (galley.size().x + 34.0).min(max_w);
        let r = cell(right - w, w);
        let resp = ui.interact(r, ui.scope_id().with("agents"), Sense::click());
        painter.rect(r, theme::radius(6.0), theme::alpha(color, if resp.hovered() { 0.16 } else { 0.09 }), Stroke::new(1.0, theme::alpha(color, 0.30)), egui::StrokeKind::Inside);
        let pulse = if working && !playing { 0.55 + 0.45 * ((ui.input(|i| i.time) * 3.2).sin() as f32) } else { 1.0 };
        components::dot(&painter, pos2(r.left() + 13.0, cy), 3.5, theme::alpha(color, pulse));
        components::text_fit(&painter, pos2(r.left() + 25.0, cy), Align2::LEFT_CENTER, w - 33.0, &format!("{text}{tasks}"), theme::body(12.5), theme::text());
        if resp.clicked() {
            shared.open_launcher(Some(Tab::Agents));
        }
        right = r.left() - 8.0;
    }

    // --- Centro: ventanas abiertas ------------------------------------------------------
    let shell = shared.shell.read().clone();
    // Con una barra por monitor, cada una enseña las ventanas que tiene delante.
    let per_monitor = cfg.bar.all_monitors && cfg.bar.windows_per_monitor && shell.monitors.len() > 1;
    let mine = |w: &crate::state::WinInfo| !per_monitor || w.monitor == monitor;
    state.order.retain(|h| shell.windows.iter().any(|w| w.hwnd == *h && mine(w)));
    for w in shell.windows.iter().filter(|w| mine(w)) {
        if !state.order.contains(&w.hwnd) {
            state.order.push(w.hwnd);
        }
    }
    let available = (right - x).max(0.0);
    let count = state.order.len();
    let mut hovered = None;
    if count > 0 && available > 40.0 {
        let gap = 4.0;
        // Si ni apretadas caben todas, un botón dice cuántas faltan y las enseña.
        let fits = ((available + gap) / (38.0 + gap)).floor() as usize;
        let shown = if count > fits { fits.saturating_sub(1) } else { count };
        if count > shown {
            let r = cell(right - 38.0, 38.0);
            let resp = ui.interact(r, ui.scope_id().with("mas-ventanas"), Sense::click());
            hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
            painter.text(r.center(), Align2::CENTER_CENTER, format!("+{}", count - shown), theme::bold(13.0), theme::text());
            if resp.clicked() {
                shared.switcher_show(monitor);
            }
        }
        let width = ((available - gap * (count as f32 - 1.0)) / count as f32).clamp(38.0, 196.0);
        let compact = width < 92.0;
        for hwnd in state.order.clone().into_iter().take(shown) {
            let Some(win) = shell.windows.iter().find(|w| w.hwnd == hwnd) else { continue };
            let r = cell(x, width);
            let resp = ui.interact(r, ui.scope_id().with(("win", hwnd)), Sense::click());
            let active = shell.foreground == hwnd && !win.minimized;
            if active {
                painter.rect_filled(r, theme::radius(6.0), theme::white(0.09));
            } else if win.attention {
                // Pide atención: un latido ámbar, como el botón que parpadea en la barra de Windows.
                let pulse = 0.5 + 0.5 * (ui.input(|i| i.time) * 3.2).sin() as f32;
                painter.rect(r, theme::radius(6.0), theme::alpha(theme::WARN, 0.14 + 0.16 * pulse), Stroke::new(1.0, theme::alpha(theme::WARN, 0.55 + 0.35 * pulse)), StrokeKind::Inside);
                ui.ctx().request_repaint_after(Duration::from_millis(50));
            } else {
                hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
            }
            let icon_rect = if compact {
                Rect::from_center_size(r.center(), vec2(18.0, 18.0))
            } else {
                Rect::from_center_size(pos2(r.left() + 17.0, cy), vec2(18.0, 18.0))
            };
            let tint = if win.minimized { theme::text_faint() } else { theme::text_dim() };
            components::app_icon(&painter, shared, &win.exe, &exe_label(&win.exe), icon_rect, tint);
            if !compact {
                let color = if active || win.attention { theme::text() } else if win.minimized { theme::text_faint() } else { theme::text_dim() };
                components::text_fit(&painter, pos2(r.left() + 32.0, cy), Align2::LEFT_CENTER, width - 40.0, &win.title, theme::body(12.5), color);
            }
            // Marca en el borde que toca la pantalla: activa = línea de acento; abierta = punto.
            let mark_y = if top_bar { rect.bottom() - 1.5 } else { rect.top() + 1.5 };
            if active {
                painter.rect_filled(Rect::from_center_size(pos2(r.center().x, mark_y), vec2(22.0, 2.5)), 1.0, accent);
            } else if win.attention {
                painter.rect_filled(Rect::from_center_size(pos2(r.center().x, mark_y), vec2(22.0, 2.5)), 1.0, theme::WARN);
            } else if !win.minimized {
                painter.rect_filled(Rect::from_center_size(pos2(r.center().x, mark_y), vec2(5.0, 2.5)), 1.0, theme::white(0.28));
            }
            if resp.hovered() {
                hovered = Some((win.clone(), r.center().x));
            }
            if resp.clicked() {
                // Con el clic la miniatura sobra hasta que el ratón vuelva a entrar.
                state.hovered = Some((hwnd, Instant::now() + Duration::from_secs(3600)));
                crate::platform::activate_window(hwnd);
            }
            if resp.middle_clicked() {
                crate::platform::close_window(hwnd);
            }
            x = r.right() + gap;
        }
    }

    match &hovered {
        None => state.hovered = None,
        Some((win, _)) if state.hovered.is_none_or(|(hwnd, _)| hwnd != win.hwnd) => {
            // Con una miniatura ya a la vista, la del botón de al lado sale sin esperar.
            let showing = shared.peek.lock().is_some();
            state.hovered = Some((win.hwnd, if showing { Instant::now() - PEEK_AFTER } else { Instant::now() }));
        }
        _ => {}
    }
    let waited = state.hovered.map(|(_, since)| since.elapsed());
    let peek = hovered.filter(|_| waited.is_some_and(|w| w >= PEEK_AFTER)).map(|(win, x)| super::switcher::Peek { win, monitor, x });
    if peek.is_none() && waited.is_some_and(|w| w < PEEK_AFTER) {
        ui.ctx().request_repaint_after(PEEK_AFTER);
    }
    shared.set_peek(monitor, peek);

    // El latido del agente necesita repintar; el reloj y las métricas, una vez por segundo.
    // Mientras se juega la barra apenas se redibuja (los cambios de ventanas la despiertan igual).
    let wait = if playing { 5000 } else if working { 80 } else { 1000 };
    ui.ctx().request_repaint_after(Duration::from_millis(wait));
}
