//! Selector de ventanas: Alt+Tab y Win+Tab cuando no está Explorer, y el botón «+N» de la barra.
//!
//! Las miniaturas las pone Windows (DWM) encima de esta ventana, en vivo y sin copiar nada:
//! aquí solo se dibuja el marco y se dice dónde va cada una.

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

/// Dónde va la ventana en su monitor, en puntos lógicos.
pub fn geometry(count: usize, monitor: &Monitor) -> Rect {
    let [x, y] = monitor.logical_pos();
    let [w, h] = monitor.logical_size();
    let (cols, card) = layout(count, vec2(w * 0.86, h * 0.80) - Vec2::splat(PAD * 2.0));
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
        // En píxeles de verdad: con pantallas de distinta escala, los puntos lógicos no bastan.
        let monitors = shared.shell.read().monitors.clone();
        let monitor = monitors.get(monitor).or(monitors.first()).cloned().unwrap_or_else(Monitor::fallback);
        let at = geometry(windows.len(), &monitor);
        let at = [at.left(), at.top(), at.right(), at.bottom()].map(|v| (v * monitor.scale).round() as i32);
        if pinned {
            platform::mouse_pressed(); // solo cuentan los clics de ahora en adelante
        }
        if platform::place_switcher(at, pinned) {
            state.placed = Some(opened);
        } else {
            ctx.request_repaint();
        }
    }

    // --- Teclado (con Alt pulsada lo atiende el hilo de los atajos) ---
    if pinned {
        let (escape, enter, step) = ui.input(|i| {
            let step = i.key_pressed(Key::ArrowRight) as i32 + i.key_pressed(Key::Tab) as i32 * if i.modifiers.shift { -1 } else { 1 } - i.key_pressed(Key::ArrowLeft) as i32;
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
                if state.retaken.0 != Some(opened) {
                    state.retaken = (Some(opened), 0);
                }
                // Recién abierto y sin que nadie haya pulsado el ratón: no es que se haya ido a
                // otra cosa, es que Windows le ha dado el foco a otra. Lo recupera.
                if state.retaken.1 < 3 && opened.elapsed() < Duration::from_secs(2) && !platform::mouse_pressed() {
                    state.retaken.1 += 1;
                    state.placed = None;
                    *shared.switcher_focus.lock() = Some((state.retaken.1, opened.elapsed().as_millis() as u64, platform::front_window()));
                }
                let away = state.away.get_or_insert_with(Instant::now).elapsed();
                if state.had_focus && away > AWAY {
                    return shared.switcher_cancel("otra ventana delante");
                }
                if !state.had_focus && away > AWAY && opened.elapsed() < Duration::from_secs(3) {
                    state.placed = None;
                }
            }
            None => {}
        }
        if state.away.is_some() || !state.had_focus || state.placed.is_none() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if enter {
            return shared.switcher_commit();
        }
        if step != 0 {
            shared.switcher_step(step);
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
        let label = crate::ui::bar::exe_label(&win.exe);
        let icon = Rect::from_center_size(pos2(rect.left() + 18.0, rect.top() + HEAD / 2.0), vec2(18.0, 18.0));
        components::app_icon(&p, shared, &win.exe, &label, icon, accent);
        let color = if selected { theme::text() } else { theme::text_dim() };
        components::text_fit(&p, pos2(rect.left() + 34.0, icon.center().y), Align2::LEFT_CENTER, card.x - 42.0, &win.title, theme::body(13.0), color);
        // Debajo de la miniatura, por si no llega (una ventana minimizada no la tiene).
        let picture = Rect::from_min_max(pos2(rect.left() + 6.0, rect.top() + HEAD), rect.max - Vec2::splat(6.0));
        p.rect_filled(picture, theme::radius(5.0), theme::alpha(theme::bg0(), 0.7));
        components::app_icon(&p, shared, &win.exe, &label, Rect::from_center_size(picture.center(), Vec2::splat((picture.height() * 0.45).min(56.0))), accent);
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
// Miniatura de un botón de la barra
// ---------------------------------------------------------------------------

/// La ventana cuyo botón tiene el ratón encima.
#[derive(Clone, PartialEq)]
pub struct Peek {
    pub win: WinInfo,
    /// Barra en la que está el botón, y su centro, en puntos lógicos de ese monitor.
    pub monitor: usize,
    pub x: f32,
}

/// Junto a la barra, centrada en el botón y sin salirse del monitor.
pub fn peek_geometry(peek: &Peek, monitor: &Monitor, bar_height: f32, top: bool) -> Rect {
    let [x, y] = monitor.logical_pos();
    let [w, h] = monitor.logical_size();
    // Una ventana minimizada no tiene imagen: solo el título.
    let size = vec2(272.0f32.min(w), if peek.win.minimized { HEAD } else { HEAD + 160.0 });
    let left = (peek.x - size.x / 2.0).clamp(0.0, (w - size.x).max(0.0));
    let from = if top { bar_height + 6.0 } else { h - bar_height - 6.0 - size.y };
    Rect::from_min_size(pos2(x + left, y + from), size)
}

pub fn draw_peek(ui: &mut egui::Ui, shared: &Arc<Shared>, placed: &mut Option<[i32; 4]>, peek: &Peek, at: Rect, scale: f32) {
    let px = [at.left(), at.top(), at.right(), at.bottom()].map(|v| (v * scale).round() as i32);
    if *placed != Some(px) {
        if platform::place_peek(px) {
            *placed = Some(px);
        } else {
            ui.ctx().request_repaint();
        }
    }
    let full = ui.max_rect();
    let accent = theme::accent(shared.config.read().accent);
    let p = ui.painter().clone();
    p.rect(full, 0.0, theme::panel(), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
    let label = crate::ui::bar::exe_label(&peek.win.exe);
    let icon = Rect::from_center_size(pos2(full.left() + 18.0, full.top() + HEAD / 2.0), vec2(18.0, 18.0));
    components::app_icon(&p, shared, &peek.win.exe, &label, icon, accent);
    components::text_fit(&p, pos2(full.left() + 34.0, icon.center().y), Align2::LEFT_CENTER, full.width() - 42.0, &peek.win.title, theme::body(13.0), theme::text());
    if peek.win.minimized {
        return platform::show_previews(PEEK_TITLE, &[]);
    }
    let picture = Rect::from_min_max(pos2(full.left() + 6.0, full.top() + HEAD), full.max - Vec2::splat(6.0));
    p.rect_filled(picture, theme::radius(5.0), theme::alpha(theme::bg0(), 0.7));
    components::app_icon(&p, shared, &peek.win.exe, &label, Rect::from_center_size(picture.center(), Vec2::splat(48.0)), accent);
    let scale = ui.ctx().pixels_per_point();
    let area = [picture.left(), picture.top(), picture.right(), picture.bottom()].map(|v| (v * scale).round() as i32);
    platform::show_previews(PEEK_TITLE, &[(peek.win.hwnd, area)]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(hwnd: isize, minimized: bool) -> WinInfo {
        WinInfo { hwnd, title: String::new(), exe: String::new(), minimized, attention: false, monitor: 0 }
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
    fn the_preview_stays_on_its_monitor() {
        let monitor = Monitor { x: 1920, ..Monitor::fallback() };
        for top in [true, false] {
            for x in [0.0, 900.0, 1919.0] {
                for minimized in [true, false] {
                    let rect = peek_geometry(&Peek { win: win(1, minimized), monitor: 1, x }, &monitor, 44.0, top);
                    assert!(rect.left() >= 1920.0 && rect.right() <= 3840.0);
                    let clear = if top { rect.top() >= 44.0 } else { rect.bottom() <= 1080.0 - 44.0 };
                    assert!(clear, "tapa la barra: {rect:?}");
                }
            }
        }
    }
}
