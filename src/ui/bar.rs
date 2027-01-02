//! La barra: Director, apps fijadas, ventanas abiertas, agentes, métricas y reloj.

use super::bar_menu::Target;
use super::components::{self, Icon};
use super::{vitral, wallpaper};
use crate::config::UiStyle;
use crate::platform::{self, TrayButton};
use crate::state::{Shared, Tab};
use crate::system::Sampling;
use crate::theme;
use crate::widgets::AgentStatus;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Sense, Stroke};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct BarUi {
    #[cfg(windows)]
    shape: Option<(isize, [i32; 4], u8)>,
    windows: super::windows_bar::WindowsUi,
    light: vitral::Light,
    /// Imágenes de los iconos de la bandeja ya subidas a la GPU, con su versión.
    tray_textures: HashMap<u64, (u64, egui::TextureHandle)>,
    tray_expanded: bool,
    tray_hovered: Option<u64>,
    /// Lo último que se le dijo a la plataforma sobre dónde están la barra y cada icono.
    tray_layout: ([i32; 4], Vec<(u64, [i32; 4])>),
}

/// Iconos de la bandeja a la vista mientras no se despliega.
const TRAY_COLLAPSED: usize = 6;
const TRAY_CELL: f32 = 26.0;
/// Lo que ocupa una aplicación fijada, con su hueco.
const PIN: f32 = 38.0;
/// Lo mínimo para las ventanas: el botón que dice cuántas hay y las enseña.
const WINDOWS_ROOM: f32 = 48.0;

/// Dibuja la bandeja propia de derecha a izquierda desde `right` y devuelve el nuevo borde.
fn draw_tray(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut BarUi, monitor: usize, bar: Rect, right: f32, room: f32) -> f32 {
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
        let menu = resp.secondary_clicked();
        if (resp.clicked() || menu) && platform::tray_is_bluetooth(icon.id) {
            if shared.just_closed_menu(&Target::Bluetooth) {
                // El segundo clic solo cierra el menú que abrió el primero.
            } else if menu {
                shared.open_menu(monitor, r.center().x, Target::Bluetooth, &Default::default(), "");
            } else if !resp.double_clicked() {
                shared.toggle_panel(monitor);
            }
        } else if resp.double_clicked() {
            platform::tray_click(icon.id, TrayButton::Left, true);
        } else if resp.clicked() {
            platform::tray_click(icon.id, TrayButton::Left, false);
        } else if menu {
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

pub fn hover_fill(ui: &egui::Ui, rect: Rect, hovered: bool, pressed: bool) {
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
    let full = ui.max_rect();
    let cfg = shared.view_config();
    let accent = theme::accent(cfg.accent);
    let painter = ui.painter().clone();
    let top_bar = cfg.bar.position == crate::config::BarPosition::Top;

    // En Cristal la barra es un vidrio sobre el fondo dinámico: se pinta el trozo que le toca,
    // como si la ventana fuese transparente (lo que hay debajo es siempre el escritorio).
    let playing = shared.playing();
    let dock = cfg.bar.dock && full.width() >= 480.0;
    let rich = dock && !cfg.performance.low_end && !theme::high_contrast();
    let mut backdrop = None;
    let open = if dock {
        let shell = shared.shell.read();
        let per_monitor = cfg.bar.windows_per_monitor && cfg.bar.all_monitors && shell.monitors.len() > 1;
        let windows = shell.windows.iter().filter(|w| !per_monitor || w.monitor == monitor);
        if rich && cfg.bar.same_app == crate::config::SameApp::Always {
            let mut apps = std::collections::HashSet::new();
            windows.filter(|w| w.app.key.is_empty() || apps.insert(&w.app.key)).count()
        } else { windows.count() }
    } else { 0 };
    let rect = if dock {
        let extra = if primary && platform::tray_active() { 190.0 } else { 0.0 };
        let count = open + cfg.apps.pinned.len();
        let rect = if rich { vitral::bounds(full, count, extra, primary) } else { super::glass::dock_rect(full, count, extra) };
        #[cfg(windows)]
        {
            let pixels = [rect.left(), rect.top(), rect.right(), rect.bottom()].map(|x| (x * ui.ctx().pixels_per_point()).round() as i32);
            platform::shape_glass(&platform::bar_title(monitor), None, pixels, super::glass::opacity(cfg.bar.frost), &mut state.shape);
        }
        super::glass::surface(ui, rect, accent);
        if rich {
            state.light.begin(ui, rect, cfg.motion && !playing);
            // Reservar la capa ahora; al final del dibujo conoceremos todos los iconos y sus posiciones.
            backdrop = Some((painter.add(egui::Shape::Noop), rect));
        }
        rect.shrink2(vec2(if rich { 14.0 } else { 8.0 }, 0.0))
    } else {
        #[cfg(windows)]
        if state.shape.is_some() {
            platform::shape_glass(&platform::bar_title(monitor), None, [0;4], 255, &mut state.shape);
        }
        full
    };
    if !dock {
    let image = if theme::style() == UiStyle::Glass { super::desktop::wallpaper_image(ui.ctx(), shared, &cfg) } else { None };
    components::bar_surface(&painter, rect, top_bar, |clipped| {
        let screen_h = shared.shell.read().monitors.get(monitor).map_or(rect.height(), |m| m.logical_size()[1] / super::access::bar_zoom(m)).max(rect.height());
        let top = if top_bar { rect.top() } else { rect.bottom() - screen_h };
        let screen = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), screen_h));
        // El mismo instante que se ve debajo, que también se para mientras se juega.
        let (time, energy) = wallpaper::shown();
        wallpaper::paint_unzoomed(clipped, screen, &wallpaper::Scene { style: cfg.desktop.wallpaper, accent, time, energy, dim: 0.0, image: image.as_ref(), facts: wallpaper::facts(shared, &cfg) });
    });
    }

    if ui.input(|i| i.pointer.any_pressed()) {
        shared.press_on_bar();
    }
    let cy = rect.center().y;
    let cell = |x: f32, w: f32| Rect::from_min_max(pos2(x, rect.top() + 6.0), pos2(x + w, rect.bottom() - 6.0));

    // --- Izquierda: Director + fijadas -------------------------------------------------
    let mut x = rect.left() + 6.0;
    let launcher_open = shared.ui.lock().launcher_open;
    {
        let r = cell(x, if rich { 51.0 } else { 44.0 });
        let resp = ui.interact(r, ui.scope_id().with("director"), Sense::click());
        let logo = if rich {
            state.light.tile(ui, r, accent, launcher_open, resp.is_pointer_button_down_on()).shrink(3.0)
        } else {
            if launcher_open {
                painter.rect_filled(r, theme::radius(6.0), theme::alpha(accent, 0.16));
            } else {
                hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
            }
            Rect::from_center_size(r.center(), vec2(18.0, 18.0))
        };
        components::icon(&painter, Icon::Logo, logo, accent);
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
    // Lo que ocupan; se dibujan al final, cuando se sabe dónde empieza la derecha.
    let pins = x;
    let pin = if rich { vitral::PITCH } else { PIN };
    let width_of = |count: usize| if count == 0 { 0.0 } else { count as f32 * pin + 6.0 };
    x += width_of(pinned.len()) + 8.0;

    // --- Derecha: se calcula de fuera hacia dentro ------------------------------------
    let mut right = rect.right() - 8.0;
    let now = chrono::Local::now();

    // Reloj. Clic: el panel rápido; con Explorer debajo, y si no se pide otra cosa, sus notificaciones
    // y su calendario.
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
        if ui.input(|i| i.pointer.any_pressed()) {
            shared.close_clipboard("clic en la barra", true);
        }
        painter.text(pos2(r.center().x, cy - 7.0), Align2::CENTER_CENTER, now.format("%H:%M").to_string(), theme::display(15.0), theme::text());
        painter.text(pos2(r.center().x, cy + 9.0), Align2::CENTER_CENTER, super::short_date(&now), theme::body(10.5), theme::text_dim());
        if resp.clicked() {
            if dock || platform::is_shell() || cfg.bar.own_panel {
                shared.toggle_panel(monitor);
            } else {
                platform::send_win_combo('N');
            }
        }
        right = r.left() - 4.0;
    }

    // Como shell, el volumen y la red van aquí: los ajustes rápidos de Windows son de Explorer.
    if primary && platform::is_shell() && !dock {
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

    // El idioma del teclado, si hay más de uno.
    let language = if primary && !dock { shared.language.read().clone() } else { None };
    if let Some(language) = language {
        let w = if language.variant.is_empty() { 40.0 } else { 44.0 };
        let r = cell(right - w, w);
        let resp = ui.interact(r, ui.scope_id().with("language"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Idioma del teclado: {}", language.name)));
        hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
        let color = if resp.hovered() { theme::text() } else { theme::text_dim() };
        if language.variant.is_empty() {
            painter.text(r.center(), Align2::CENTER_CENTER, &language.code, theme::body(12.0), color);
        } else {
            painter.text(pos2(r.center().x, cy - 6.5), Align2::CENTER_CENTER, &language.code, theme::body(12.0), color);
            painter.text(pos2(r.center().x, cy + 7.5), Align2::CENTER_CENTER, &language.variant, theme::body(10.0), theme::text_faint());
        }
        if resp.clicked() {
            shared.next_language();
        }
        // En una línea: en el alto de la barra no caben más.
        let layout = if language.layout.is_empty() { String::new() } else { format!(" · {}", language.layout) };
        resp.on_hover_text(format!("{}{layout} · clic: el siguiente", language.name));
        right = r.left() - 2.0;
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
                    shared.set_native_peek((!peeking).then(|| Instant::now() + Duration::from_secs(25)));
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
        right = draw_tray(ui, shared, state, monitor, rect, right, room);
    }
    right -= 4.0;
    separator(ui, right, rect);
    right -= 8.0;

    // Métricas (clic: pestaña Dispositivo).
    if cfg.bar.show_metrics && primary && !dock {
        let metrics = shared.metrics.read();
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
        let sampling = metrics.sampling;
        drop(metrics);
        let paused = sampling == Sampling::Paused;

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
        if sampling.for_game() {
            let detail = match sampling {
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
    if !dock && (summary.sessions > 0 || widgets_count > 0) {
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
        // Interrumpir a un agente no avisa: si hace rato que no dice nada, se deja de latir por él.
        working = summary.working > 0 && theme::motion() && shared.widgets.read().sessions.iter().any(|s| s.status == AgentStatus::Working && s.updated.elapsed() < Duration::from_secs(120));
        let tasks = if summary.tasks_total > 0 { format!(" · {} de {} tareas", summary.tasks_done, summary.tasks_total) } else { String::new() };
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

    // Lo que suena, si las ventanas dejan sitio.
    if primary && (cfg.bar.show_media || (dock && cfg.bar.island_enabled && cfg.bar.island_media)) {
        shared.media.listen(shared);
        if !dock {
            let own = cfg.bar.all_monitors && cfg.bar.windows_per_monitor;
            let windows = shared.shell.read().windows.iter().filter(|win| !own || win.monitor == monitor).count();
            right = super::media::bar_cell(ui, shared, rect, x, right, windows, accent);
        }
    }

    // --- Fijadas: las que quepan sin dejar a las ventanas sin sitio. Todas siguen en el Director. ---
    let reserve = if rich && open == 0 { 0.0 } else { WINDOWS_ROOM };
    let space = right - pins - 8.0 - reserve;
    let fit = (0..=pinned.len()).rev().find(|count| width_of(*count) <= space).unwrap_or(0);
    x = pins;
    for (id, name, icon_key, color) in pinned.iter().take(fit) {
        let r = cell(x, pin - 2.0);
        let resp = ui.interact(r, ui.scope_id().with(("pin", id)), Sense::click());
        let icon = if rich {
            let hue = shared.icons.hue(icon_key).unwrap_or_else(|| theme::rgb(*color));
            state.light.tile(ui, r, hue, false, resp.is_pointer_button_down_on())
        } else {
            hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
            let lift = if dock { super::glass::lift(ui, resp.id, resp.hovered()) } else { 0.0 };
            let size = if dock { 27.0 + lift * 5.0 } else { 22.0 };
            Rect::from_center_size(r.center() - vec2(0.0, lift * 4.0), vec2(size, size))
        };
        components::app_icon(&painter, shared, icon_key, name, icon, theme::rgb(*color));
        let target = Target::Pinned(id.clone());
        if resp.contains_pointer() && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary)) {
            shared.expect_menu(&target, &Default::default(), "");
        }
        if (resp.clicked() || resp.secondary_clicked()) && shared.just_closed_menu(&target) {
            // El segundo clic solo cierra el menú que abrió el primero.
        } else if resp.clicked() {
            shared.launch_app(id);
        } else if resp.secondary_clicked() {
            shared.open_menu(monitor, r.center().x, target, &Default::default(), "");
        }
        x += pin;
    }
    x = pins + width_of(fit);
    separator(ui, x, rect);
    x += 8.0;

    // --- Centro: ventanas abiertas ------------------------------------------------------
    super::windows_bar::draw(ui, shared, &mut state.windows, monitor, rect, x, right, &cfg, playing, rich.then_some(&mut state.light));
    if let Some((index, bounds)) = backdrop {
        let tint = cfg.bar.tint.map(theme::rgb).unwrap_or(accent);
        painter.set(index, state.light.mesh(bounds, tint));
    }

    // --- Clic derecho en un hueco -------------------------------------------------------
    // Se mira qué ha recibido el clic en vez de poner algo detrás de todo: eso se quedaría los que
    // caen justo al lado de un botón. Con la barra llena no hay huecos, así que también vale en lo
    // que no tiene un clic derecho propio.
    if let Some(at) = ui.input(|i| i.pointer.interact_pos().filter(|_| i.pointer.secondary_clicked())) {
        let plain = ["director", "clock", "metrics", "agents"].map(|name| ui.scope_id().with(name));
        if ui.ctx().viewport(|v| v.interact_widgets.clicked).is_none_or(|id| plain.contains(&id)) {
            shared.open_menu(monitor, at.x, Target::Gap, &Default::default(), "");
        }
    }

    // El latido del agente necesita repintar. Lo demás la despierta al cambiar (ventanas, avisos,
    // cifras, o que se la haya movido de su sitio: ver `shell_watcher` y `spawn_sampler`), así que
    // sola únicamente da la hora.
    let glass = !dock && theme::style() == UiStyle::Glass && theme::motion();
    let wait = match (playing, working, glass) {
        (false, true, _) => Duration::from_millis(80),
        (false, _, true) => Duration::from_secs(1),
        _ => Duration::MAX,
    };
    ui.ctx().request_repaint_after(super::rest(wait, Duration::MAX));
}
