//! Selector de ventanas: Alt+Tab y Win+Tab cuando no está Explorer, y el botón «+N» de la barra.
//!
//! Las miniaturas las pone Windows (DWM) encima de esta ventana, en vivo y sin copiar nada:
//! aquí solo se dibuja el marco y se dice dónde va cada una.

use super::access::{self, Zoomed};
use super::{components, solid};
use crate::platform::{self, Monitor, PEEK_TITLE, SWITCHER_TITLE};
use crate::state::{Shared, WinInfo};
use crate::theme;
use eframe::egui::{self, pos2, vec2, Align2, Key, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PAD: f32 = 26.0;
const GAP: f32 = 14.0;
/// Alto del renglón con el icono y el título, encima de cada miniatura.
const HEAD: f32 = 34.0;

/// Lo que se está enseñando.
pub struct Switcher {
    pub windows: Vec<WinInfo>,
    pub index: usize,
    pub monitor: usize,
    /// Se queda abierto hasta elegir (Win+Tab, «+N»); si no, dura lo que Alt esté pulsada.
    pub pinned: bool,
    pub opened: Instant,
}

/// Un toque rápido de Alt+Tab cambia de ventana sin llegar a enseñar el selector.
const QUIET: Duration = Duration::from_millis(110);

/// Cuánto tiene que estar otra ventana delante para dar el selector por abandonado.
const AWAY: Duration = Duration::from_millis(300);

impl Switcher {
    pub fn new(windows: Vec<WinInfo>, monitor: usize, pinned: bool, step: i32) -> Option<Switcher> {
        let mut new = Switcher { index: 0, windows, monitor, pinned, opened: Instant::now() };
        if new.windows.is_empty() {
            return None;
        }
        new.step(step);
        Some(new)
    }

    /// Cuánto falta para enseñarlo.
    pub fn quiet(&self) -> Option<Duration> {
        QUIET.checked_sub(self.opened.elapsed()).filter(|left| !self.pinned && !left.is_zero())
    }

    pub fn step(&mut self, by: i32) {
        self.index = (self.index as i32 + by).rem_euclid(self.windows.len() as i32) as usize;
    }

    /// Las ventanas, de la usada hace menos a la usada hace más, y las minimizadas al final.
    pub fn ordered(mut windows: Vec<WinInfo>, zorder: &[isize]) -> Vec<WinInfo> {
        windows.sort_by_key(|w| (w.minimized, zorder.iter().position(|h| *h == w.hwnd).unwrap_or(usize::MAX)));
        windows
    }
}

/// Columnas y tamaño de cada tarjeta para que quepan `n` en `space`.
fn layout(n: usize, space: Vec2) -> (usize, Vec2) {
    let mut width = 300.0f32;
    loop {
        let card = vec2(width, HEAD + width * 0.60);
        let cols = (((space.x + GAP) / (card.x + GAP)).floor() as usize).clamp(1, n.max(1));
        let rows = n.div_ceil(cols);
        if rows as f32 * (card.y + GAP) - GAP <= space.y || width < 96.0 {
            // Repartidas: 3 y 2 mejor que 4 y 1.
            return (n.div_ceil(rows.max(1)).max(1), card);
        }
        width *= 0.94;
    }
}

/// Dónde va la ventana, y ampliada cuánto: con el tamaño de texto de Windows crece mientras cada tarjeta
/// tenga sitio para un título que se entienda.
pub fn place(count: usize, monitor: &Monitor) -> (Rect, Zoomed) {
    let zoomed = largest(count, monitor, access::zoom(monitor, access::POPUP));
    (geometry(count, &zoomed.monitor), zoomed)
}

fn largest(count: usize, monitor: &Monitor, most: f32) -> Zoomed {
    let sizes = (0..).map(|i| most - 0.1 * i as f32).take_while(|zoom| *zoom > 1.0);
    let roomy = sizes.map(|zoom| access::zoomed(monitor, zoom)).find(|z| layout(count, space(&z.monitor)).1.x >= 200.0);
    roomy.unwrap_or_else(|| access::zoomed(monitor, 1.0))
}

/// El sitio para las tarjetas.
fn space(monitor: &Monitor) -> Vec2 {
    let [w, h] = monitor.logical_size();
    vec2(w * 0.86, h * 0.80) - Vec2::splat(PAD * 2.0)
}

/// Dónde va en su monitor, en puntos lógicos.
fn geometry(count: usize, monitor: &Monitor) -> Rect {
    let [x, y] = monitor.logical_pos();
    let [w, h] = monitor.logical_size();
    let (cols, card) = layout(count, space(monitor));
    let rows = count.div_ceil(cols);
    let size = vec2(cols as f32 * (card.x + GAP) - GAP, rows as f32 * (card.y + GAP) - GAP) + Vec2::splat(PAD * 2.0);
    Rect::from_center_size(pos2(x + w / 2.0, y + h / 2.0), size)
}

#[derive(Default)]
pub struct SwitcherUi {
    placed: Option<Instant>,
    had_focus: bool,
    /// Desde cuándo está delante otra ventana.
    away: Option<Instant>,
    /// Fotogramas esperando a que la ventana exista de verdad.
    waited: u32,
    /// Desde cuándo está en pantalla. No vale contar desde que se pide: en un equipo lento, o en una
    /// pantalla muy grande, puede tardar segundos en salir.
    shown: Option<Instant>,
    /// Cuántas veces se le ha devuelto el foco en esta apertura.
    retaken: (Option<Instant>, u32),
}

pub fn draw(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut SwitcherUi) {
    let ctx = ui.ctx().clone();
    let full = ui.max_rect();
    let (windows, index, monitor, pinned, opened) = match &*shared.switcher.lock() {
        Some(s) => (s.windows.clone(), s.index, s.monitor, s.pinned, s.opened),
        None => return platform::hide_switcher(),
    };
    if state.placed != Some(opened) && !platform::switcher_shown() && state.waited < 20 {
        state.waited += 1;
        ctx.request_repaint();
    } else if state.placed != Some(opened) {
        state.waited = 0;
        state.had_focus = false;
        state.away = None;
        if state.retaken.0 != Some(opened) {
            state.retaken = (Some(opened), 0);
            state.shown = None;
        }
        // En píxeles de verdad: con pantallas de distinta escala, los puntos lógicos no bastan.
        let monitors = shared.shell.read().monitors.clone();
        let monitor = monitors.get(monitor).or(monitors.first()).cloned().unwrap_or_else(Monitor::fallback);
        let (at, zoomed) = place(windows.len(), &monitor);
        let at = [at.left(), at.top(), at.right(), at.bottom()].map(|v| (v * zoomed.monitor.scale).round() as i32);
        if pinned {
            platform::mouse_pressed(); // solo cuentan los clics de ahora en adelante
        }
        if platform::place_switcher(at, pinned) {
            state.placed = Some(opened);
            state.shown.get_or_insert_with(Instant::now);
        } else {
            ctx.request_repaint();
        }
    }

    // --- Teclado (con Alt pulsada lo atiende el hilo de los atajos) ---
    if pinned {
        let (escape, enter, step) = ui.input(|i| {
            // Mayús, la de cada pulsación: si dibujar tarda, ahora puede que ya esté suelta.
            let step = i.events.iter().map(|event| match event {
                egui::Event::Key { key: Key::ArrowRight, pressed: true, .. } => 1,
                egui::Event::Key { key: Key::ArrowLeft, pressed: true, .. } => -1,
                egui::Event::Key { key: Key::Tab, pressed: true, modifiers, .. } => if modifiers.shift { -1 } else { 1 },
                _ => 0,
            });
            let step: i32 = step.sum();
            (i.key_pressed(Key::Escape), i.key_pressed(Key::Enter), step)
        });
        if escape {
            return shared.switcher_cancel("Esc");
        }
        // Al abrirse, el foco puede ir y volver un instante: solo cuenta como "se ha ido a otra
        // cosa" si otra ventana se queda delante. Y si nunca llegó a tenerlo, lo vuelve a pedir.
        // Mientras no está colocado no se mira nada: el foco todavía no le toca.
        let focus = if state.placed == Some(opened) { platform::switcher_has_focus() } else { None };
        match focus {
            Some(true) => {
                state.had_focus = true;
                state.away = None;
            }
            Some(false) => {
                let shown = state.shown.map_or(Duration::ZERO, |at| at.elapsed());
                // Recién abierto y sin que nadie haya pulsado el ratón: no es que se haya ido a
                // otra cosa, es que Windows le ha dado el foco a otra. Lo recupera.
                if state.retaken.1 < 3 && shown < Duration::from_secs(2) && !platform::mouse_pressed() {
                    state.retaken.1 += 1;
                    state.placed = None;
                    *shared.switcher_focus.lock() = Some((state.retaken.1, opened.elapsed().as_millis() as u64, platform::front_window()));
                }
                let away = state.away.get_or_insert_with(Instant::now).elapsed();
                if state.had_focus && away > AWAY {
                    return shared.switcher_cancel("otra ventana delante");
                }
                if !state.had_focus && away > AWAY && shown < Duration::from_secs(3) {
                    state.placed = None;
                }
            }
            None => {}
        }
        // Pasado un rato sin que Windows le dé el foco no se insiste: queda el ratón.
        let settling = state.shown.is_none_or(|at| at.elapsed() < Duration::from_secs(3));
        if state.placed.is_none() || (settling && !state.had_focus) || (state.had_focus && state.away.is_some()) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if step != 0 {
            shared.switcher_step(step);
        }
        if enter {
            return shared.switcher_commit();
        }
    }

    // --- Dibujo ---
    let accent = theme::accent(shared.config.read().accent);
    let p = ui.painter().clone();
    p.rect_filled(full, 0.0, theme::bg0());
    p.rect(full, 0.0, theme::alpha(theme::panel(), 0.55), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
    let (cols, card) = layout(windows.len(), full.size() - Vec2::splat(PAD * 2.0) + Vec2::splat(0.5));
    let mut previews = Vec::with_capacity(windows.len());
    let scale = ctx.pixels_per_point();
    for (i, win) in windows.iter().enumerate() {
        let at = full.min + Vec2::splat(PAD) + vec2((i % cols) as f32 * (card.x + GAP), (i / cols) as f32 * (card.y + GAP));
        let rect = Rect::from_min_size(at, card);
        let resp = ui.interact(rect, ui.scope_id().with(("ventana", win.hwnd)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, i == index, &win.title));
        let selected = i == index;
        if selected {
            solid::halo(&p, rect.center(), card.x * 0.78, card.y / card.x * 1.1, accent, 0.28);
        }
        let edge = if selected { Stroke::new(2.0, accent) } else { Stroke::new(1.0, if resp.hovered() { theme::text_dim() } else { theme::line_hi() }) };
        p.rect(rect.expand(if selected { 3.0 } else { 0.0 }), theme::radius(9.0), theme::mix(theme::panel(), accent, if selected { 0.14 } else { 0.0 }), edge, StrokeKind::Inside);
        let label = win.app.label(&win.exe);
        let icon = Rect::from_center_size(pos2(rect.left() + 18.0, rect.top() + HEAD / 2.0), vec2(18.0, 18.0));
        components::app_icon(&p, shared, win.app.icon(&win.exe), &label, icon, accent);
        let color = if selected { theme::text() } else { theme::text_dim() };
        components::text_fit(&p, pos2(rect.left() + 34.0, icon.center().y), Align2::LEFT_CENTER, card.x - 42.0, &win.title, theme::body(13.0), color);
        // Debajo de la miniatura, por si no llega (una ventana minimizada no la tiene).
        let picture = Rect::from_min_max(pos2(rect.left() + 6.0, rect.top() + HEAD), rect.max - Vec2::splat(6.0));
        p.rect_filled(picture, theme::radius(5.0), theme::alpha(theme::bg0(), 0.7));
        components::app_icon(&p, shared, win.app.icon(&win.exe), &label, Rect::from_center_size(picture.center(), Vec2::splat((picture.height() * 0.45).min(56.0))), accent);
        if win.minimized {
            p.text(picture.center_bottom() - vec2(0.0, 10.0), Align2::CENTER_CENTER, "Minimizada", theme::body(11.0), theme::text_faint());
        } else {
            let px = |v: f32| (v * scale).round() as i32;
            previews.push((win.hwnd, [px(picture.left()), px(picture.top()), px(picture.right()), px(picture.bottom())]));
        }
        if resp.clicked() {
            if let Some(s) = shared.switcher.lock().as_mut() {
                s.index = i;
            }
            shared.switcher_commit();
        } else if resp.middle_clicked() {
            platform::close_window(win.hwnd);
            shared.switcher_cancel("ventana cerrada");
        }
    }
    platform::show_previews(SWITCHER_TITLE, &previews);
}

// ---------------------------------------------------------------------------
// Miniaturas de un botón de la barra
// ---------------------------------------------------------------------------

/// Las ventanas del botón que tiene el ratón encima.
#[derive(Clone, PartialEq)]
pub struct Peek {
    pub wins: Vec<WinInfo>,
    /// Barra en la que está el botón, y su centro, en puntos lógicos de ese monitor.
    pub monitor: usize,
    pub x: f32,
}

/// Cómo se reparten las miniaturas dentro de su ventana.
pub struct PeekLayout {
    pub size: Vec2,
    pub cards: Vec<Rect>,
    /// Con imagen; si no, una lista de títulos.
    pub pictures: bool,
}

const CARD: f32 = 272.0;
/// Más estrecha que esto, la imagen no se distingue: mejor la lista.
const CARD_MIN: f32 = 156.0;

/// En fila mientras se distingan; si son demasiadas (o están todas minimizadas, y no hay imagen que
/// enseñar), una lista, en las columnas que hagan falta.
pub fn peek_layout(minimized: &[bool], room: Vec2) -> PeekLayout {
    let n = minimized.len().max(1);
    let width = (room.x / n as f32).min(CARD);
    if minimized.iter().any(|m| !m) && (width >= CARD_MIN || n == 1) {
        let card = vec2(width, HEAD + width * 0.588);
        let cards = (0..n).map(|i| Rect::from_min_size(pos2(i as f32 * width, 0.0), card)).collect();
        return PeekLayout { size: vec2(width * n as f32, card.y), cards, pictures: true };
    }
    let rows = ((room.y / HEAD).floor() as usize).clamp(1, n);
    let cols = n.div_ceil(rows);
    let rows = n.div_ceil(cols);
    let card = vec2((room.x / cols as f32).min(CARD), HEAD);
    let cards = (0..n).map(|i| Rect::from_min_size(pos2((i / rows) as f32 * card.x, (i % rows) as f32 * card.y), card)).collect();
    PeekLayout { size: vec2(card.x * cols as f32, card.y * rows as f32), cards, pictures: false }
}

/// Junto a la barra, centrada en el botón y sin salirse del monitor.
pub fn peek_geometry(peek: &Peek, monitor: &Monitor, bar_height: f32, top: bool) -> (Rect, PeekLayout) {
    let [x, y] = monitor.logical_pos();
    let [w, h] = monitor.logical_size();
    let minimized: Vec<bool> = peek.wins.iter().map(|w| w.minimized).collect();
    let layout = peek_layout(&minimized, vec2(w - 16.0, (h - bar_height) * 0.8));
    let size = layout.size;
    let left = (peek.x - size.x / 2.0).clamp(0.0, (w - size.x).max(0.0));
    let from = if top { bar_height + 6.0 } else { h - bar_height - 6.0 - size.y };
    (Rect::from_min_size(pos2(x + left, y + from), size), layout)
}

#[derive(Default)]
pub struct PeekUi {
    placed: Option<[i32; 4]>,
    drop: super::windows_bar::Dwell,
}

impl PeekUi {
    pub fn closed(&mut self) {
        *self = PeekUi::default();
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_peek(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut PeekUi, peek: &Peek, layout: &PeekLayout, at: Rect, scale: f32) {
    let px = [at.left(), at.top(), at.right(), at.bottom()].map(|v| (v * scale).round() as i32);
    if state.placed != Some(px) {
        if platform::place_peek(px) {
            state.placed = Some(px);
            let shared = shared.clone();
            platform::watch_drags(PEEK_TITLE, move || {
                if let Some(ctx) = shared.ctx() {
                    ctx.request_repaint_of(crate::state::peek_viewport());
                }
            });
        } else {
            ui.ctx().request_repaint();
        }
    }
    let full = ui.max_rect();
    let pixels = super::windows_bar::Pixels::of(ui);
    let accent = theme::accent(shared.config.read().accent);
    let foreground = shared.shell.read().foreground;
    let p = ui.painter().clone();
    p.rect(full, 0.0, theme::panel(), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);

    // Lo que se arrastra desde otro programa no mueve el ratón de esta ventana: llega aparte.
    let carried = platform::drag_over(PEEK_TITLE).map(|at| pixels.point(at));
    let inside = carried.is_some() || ui.input(|i| i.pointer.hover_pos()).is_some_and(|at| full.contains(at));
    if shared.peek_hover.swap(inside, std::sync::atomic::Ordering::Relaxed) != inside {
        // Quien decide si se queda o se va es la barra.
        ui.ctx().request_repaint_of(crate::state::bar_viewport(peek.monitor));
    }

    let mut previews = Vec::with_capacity(peek.wins.len());
    let mut under = None;
    let mut cards = Vec::with_capacity(peek.wins.len());
    for (win, card) in peek.wins.iter().zip(&layout.cards) {
        let rect = card.translate(full.min.to_vec2());
        let resp = ui.interact(rect, ui.scope_id().with(("miniatura", win.hwnd)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, win.hwnd == foreground, &win.title));
        let over = carried.is_some_and(|at| rect.contains(at));
        if over {
            under = Some(win.hwnd);
        }
        let close = Rect::from_center_size(pos2(rect.right() - 18.0, rect.top() + HEAD / 2.0), Vec2::splat(22.0));
        let shut = ui.interact(close, ui.scope_id().with(("cerrar", win.hwnd)), Sense::click());
        shut.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Cerrar {}", win.title)));
        let hot = over || resp.hovered() || shut.hovered();
        if hot {
            p.rect_filled(rect.shrink(1.0), theme::radius(5.0), theme::white(if resp.is_pointer_button_down_on() { 0.13 } else { 0.08 }));
        }
        let label = win.app.label(&win.exe);
        let icon = Rect::from_center_size(pos2(rect.left() + 18.0, rect.top() + HEAD / 2.0), vec2(18.0, 18.0));
        components::app_icon(&p, shared, win.app.icon(&win.exe), &label, icon, accent);
        let color = if win.attention { theme::WARN } else if win.minimized && !hot { theme::text_dim() } else { theme::text() };
        let room = if hot { close.left() - 4.0 } else { rect.right() - 8.0 } - (rect.left() + 34.0);
        components::text_fit(&p, pos2(rect.left() + 34.0, icon.center().y), Align2::LEFT_CENTER, room, &win.title, theme::body(13.0), color);
        if hot && carried.is_none() {
            if shut.hovered() {
                p.rect_filled(close, theme::radius(5.0), theme::alpha(theme::BAD, 0.30));
            }
            components::icon(&p, components::Icon::Close, Rect::from_center_size(close.center(), vec2(10.0, 10.0)), if shut.hovered() { theme::text() } else { theme::text_dim() });
        }
        if win.hwnd == foreground && !win.minimized && peek.wins.len() > 1 {
            // La activa, con la misma raya que su botón.
            p.rect_filled(Rect::from_min_max(pos2(rect.left() + 6.0, rect.bottom() - 3.0), pos2(rect.right() - 6.0, rect.bottom() - 1.0)), 1.0, accent);
        }
        if layout.pictures {
            let picture = Rect::from_min_max(pos2(rect.left() + 6.0, rect.top() + HEAD), rect.max - Vec2::splat(6.0));
            p.rect_filled(picture, theme::radius(5.0), theme::alpha(theme::bg0(), 0.7));
            if win.minimized {
                p.text(picture.center(), Align2::CENTER_CENTER, "Minimizada", theme::body(12.0), theme::text_faint());
            } else {
                components::app_icon(&p, shared, win.app.icon(&win.exe), &label, Rect::from_center_size(picture.center(), Vec2::splat(48.0)), accent);
                previews.push((win.hwnd, Rect::from_min_max(picture.min - full.min.to_vec2(), picture.max - full.min.to_vec2())));
            }
        }
        cards.push((win.hwnd, pixels.rect(rect)));
        if shut.clicked() || resp.middle_clicked() {
            platform::close_window(win.hwnd);
        } else if resp.clicked() {
            shared.peek_pick(win.hwnd);
        }
    }
    // Pararse encima con algo a cuestas trae esa ventana, igual que en su botón.
    let (fire, wait) = state.drop.step(Instant::now(), under, foreground);
    if let Some(hwnd) = fire {
        platform::bring_window(hwnd);
    }
    if let Some(wait) = wait {
        ui.ctx().request_repaint_after(wait);
    }
    if shared.peek.lock().is_some() {
        let mut taskbar = shared.taskbar.lock();
        taskbar.cards = cards;
        taskbar.peek = Some(px);
    }
    let scale = ui.ctx().pixels_per_point();
    let previews: Vec<_> = previews.into_iter().map(|(hwnd, r)| (hwnd, [r.left(), r.top(), r.right(), r.bottom()].map(|v| (v * scale).round() as i32))).collect();
    platform::show_previews(PEEK_TITLE, &previews);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(hwnd: isize, minimized: bool) -> WinInfo {
        WinInfo { hwnd, title: String::new(), exe: String::new(), minimized, ..Default::default() }
    }

    #[test]
    fn the_order_is_the_one_of_use() {
        let list = Switcher::ordered(vec![win(1, false), win(2, true), win(3, false), win(4, false)], &[3, 2, 1, 4]);
        assert_eq!(list.iter().map(|w| w.hwnd).collect::<Vec<_>>(), [3, 1, 4, 2]);
        // Un toque de Alt+Tab va a la anterior, y hacia atrás da la vuelta.
        assert_eq!(Switcher::new(list.clone(), 0, false, 1).unwrap().index, 1);
        assert_eq!(Switcher::new(list, 0, false, -1).unwrap().index, 3);
        assert_eq!(Switcher::new(vec![win(1, false)], 0, false, 1).unwrap().index, 0);
        assert!(Switcher::new(vec![], 0, false, 1).is_none());
    }

    #[test]
    fn any_number_of_windows_fits_on_screen() {
        for monitor in [Monitor::fallback(), Monitor { width: 1366, height: 768, ..Monitor::fallback() }] {
            for n in 1..=60 {
                let rect = geometry(n, &monitor);
                assert!(rect.width() <= monitor.width as f32 && rect.height() <= monitor.height as f32, "{n}: {rect:?}");
                // La ventana, con su tamaño, reparte las tarjetas igual que se calculó.
                let (cols, _) = layout(n, rect.size() - Vec2::splat(PAD * 2.0) + Vec2::splat(0.5));
                assert!(cols >= 1 && cols <= n);
            }
        }
    }

    #[test]
    fn larger_text_never_pushes_a_window_out() {
        for monitor in [Monitor::fallback(), Monitor { width: 1366, height: 768, ..Monitor::fallback() }] {
            assert!(largest(3, &monitor, 1.6).zoom > 1.2, "con pocas, crece");
            for n in 1..=60 {
                assert_eq!(largest(n, &monitor, 1.0).zoom, 1.0);
                let z = largest(n, &monitor, 1.6);
                let px = geometry(n, &z.monitor) * z.monitor.scale;
                assert!(px.width() <= monitor.width as f32 && px.height() <= monitor.height as f32, "{n}: {px:?}");
            }
        }
    }

    #[test]
    fn pictures_become_a_list_when_they_would_be_tiny() {
        let room = vec2(1900.0, 800.0);
        assert!(peek_layout(&[false], room).pictures);
        assert!(peek_layout(&[false, true, false], room).pictures);
        // Una minimizada no tiene imagen: solo su título.
        assert_eq!(peek_layout(&[true], room).size.y, HEAD);
        assert!(!peek_layout(&[true, true], room).pictures);
        let many = peek_layout(&[false; 30], room);
        assert!(!many.pictures && many.size.y <= room.y && many.size.x <= room.x);
    }

    #[test]
    fn the_preview_stays_on_its_monitor() {
        let monitor = Monitor { x: 1920, ..Monitor::fallback() };
        for top in [true, false] {
            for x in [0.0, 900.0, 1919.0] {
                for (n, minimized) in [(1, true), (1, false), (3, false), (12, false), (80, true)] {
                    let wins = (0..n).map(|h| win(h, minimized)).collect();
                    let (rect, layout) = peek_geometry(&Peek { wins, monitor: 1, x }, &monitor, 44.0, top);
                    assert!(rect.left() >= 1920.0 && rect.right() <= 3840.0);
                    let clear = if top { rect.top() >= 44.0 && rect.bottom() <= 1080.0 } else { rect.top() >= 0.0 && rect.bottom() <= 1080.0 - 44.0 };
                    assert!(clear, "tapa la barra: {rect:?}");
                    assert_eq!(layout.cards.len(), n as usize);
                    let all = Rect::from_min_size(pos2(0.0, 0.0), layout.size).expand(0.1);
                    assert!(layout.cards.iter().all(|c| all.contains_rect(*c)));
                }
            }
        }
    }
}
