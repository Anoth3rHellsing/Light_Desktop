//! Los avisos (`/api/notify`, globos de la bandeja, USB…): una ventana pequeña, siempre encima y
//! sin foco, en la esquina de la barra. Solo existe mientras hay alguno que enseñar.

use super::access;
use super::components::{self, Icon};
use crate::platform::{self, Monitor};
use crate::state::Shared;
use crate::theme;
use crate::widgets::{Toast, ToastLevel, ToastLink, TOAST_FADE};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Galley, Rect, Sense, Stroke, StrokeKind};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A la vez en pantalla; los demás esperan a que haya sitio.
const MAX_SHOWN: usize = 4;
const WIDTH: f32 = 380.0;
const PAD: f32 = 16.0;
const TILE: f32 = 30.0;
/// Donde empieza el texto, tras el icono.
const TEXT_X: f32 = PAD + TILE + 12.0;
/// A la derecha queda sitio para la cruz.
const TEXT_W: f32 = WIDTH - TEXT_X - 36.0;
/// Separación con la barra y con el borde de la pantalla.
const MARGIN: f32 = 12.0;

/// Lo que cabe enseñar ahora y dónde va, calculado antes de crear la ventana.
#[derive(Clone, PartialEq)]
pub struct Stack {
    /// En los puntos de su ventana, que está ampliada `zoom` veces.
    pub rect: Rect,
    pub zoom: f32,
    px: [i32; 4],
    /// Avisos, del más cercano a la barra al más lejano, con su alto.
    items: Vec<(u64, f32)>,
    top: bool,
}

#[derive(Default)]
pub struct ToastsUi {
    placed: bool,
    shown: Option<Stack>,
    /// Con las animaciones de Windows (o las de Ajustes) apagadas, aparecen sin fundido.
    animated: Option<bool>,
    /// Dónde estaba el ratón cuando apareció la ventana debajo de él.
    pointer: Option<egui::Pos2>,
    pointing: bool,
}

impl ToastsUi {
    /// ¿Hay que volver a dibujar la ventana, o ya enseña esto mismo?
    pub fn is_new(&self, stack: &Stack) -> bool {
        self.shown.as_ref() != Some(stack)
    }
}

/// Título y texto ya partidos en líneas. `ratio`: lo que se amplía su ventana más que la que los mide; con
/// la letra y el ancho así, salen los mismos píxeles, y por tanto las mismas líneas.
fn texts(layout: impl Fn(egui::text::LayoutJob) -> Arc<Galley>, toast: &Toast, ratio: f32) -> (Arc<Galley>, Option<Arc<Galley>>) {
    let job = |text: &str, mut font: egui::FontId, color, rows| {
        font.size *= ratio;
        let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, TEXT_W * ratio);
        job.wrap.max_rows = rows;
        job.wrap.overflow_character = Some('…');
        layout(job)
    };
    let message = (!toast.message.is_empty()).then(|| job(&toast.message, theme::body(12.5), theme::text_dim(), 3));
    (job(&toast.title, theme::bold(13.5), theme::text(), 2), message)
}

fn height_of(title: f32, message: Option<f32>) -> f32 {
    (title + message.map_or(0.0, |h| h + 3.0)).max(TILE) + 2.0 * 14.0
}

/// La esquina de la zona de trabajo donde está la barra, en píxeles: así tampoco tapa la barra de
/// Windows si está a la vista.
fn corner(area: [i32; 4], scale: f32, height: f32, top: bool) -> [i32; 4] {
    let px = |v: f32| (v * scale).round() as i32;
    let right = area[2] - px(MARGIN);
    let left = (right - px(WIDTH)).max(area[0]);
    if top {
        let y = area[1] + px(MARGIN);
        [left, y, right, y + px(height)]
    } else {
        let y = area[3] - px(MARGIN);
        [left, y - px(height), right, y]
    }
}

/// ¿Taparía `rect` los avisos, que salen en la esquina de la derecha?
pub fn under(monitor: &Monitor, rect: Rect) -> bool {
    rect.right() > monitor.logical_pos()[0] + monitor.logical_size()[0] - WIDTH - MARGIN * 2.0
}

/// Los avisos que tocan ahora, o `None` si no hay o si algo a pantalla completa los hace esperar.
/// `beside`: el píxel donde empieza lo que haya abierto en su esquina.
pub fn stack(ctx: &egui::Context, shared: &Shared, monitor: &Monitor, bar_height: f32, top: bool, beside: Option<i32>) -> Option<Stack> {
    if shared.widgets.read().toasts.is_empty() {
        return None;
    }
    let now = Instant::now();
    let fullscreen = shared.shell.read().fullscreen_monitor == Some(0);
    let toasts: Vec<Toast> = {
        let mut store = shared.widgets.write();
        store.expire_toasts(now);
        if fullscreen {
            store.hold_toasts(now);
            return None;
        }
        store.toasts.iter().take(MAX_SHOWN).cloned().collect()
    };
    let mut area = platform::work_areas().first().copied().unwrap_or([monitor.x, monitor.y, monitor.x + monitor.width, monitor.y + monitor.height]);
    if !platform::DESKTOP_UNDER_BAR {
        // Vista previa: nadie reserva el hueco de la barra.
        let bar = (bar_height * monitor.scale) as i32;
        if top { area[1] += bar } else { area[3] -= bar }
    }
    // El panel rápido (y el menú de lo que haya por ahí) sale en la misma esquina: los avisos, a su lado.
    if let Some(left) = beside {
        area[2] = area[2].min(left);
    }
    // Al lado de otra cosa queda menos sitio: antes que cortarse, crecen menos.
    let width = (area[2] - area[0]) as f32 / monitor.scale;
    let zoom = access::zoom(monitor, access::POPUP).min(width / (WIDTH + 2.0 * MARGIN)).max(1.0);
    let monitor = &access::zoomed(monitor, zoom).monitor;
    let room = (area[3] - area[1]) as f32 / monitor.scale - 2.0 * MARGIN;
    let ratio = zoom / access::zoom_of(ctx.viewport_id());
    let (mut items, mut height) = (Vec::new(), 0.0);
    for toast in &toasts {
        let (title, message) = texts(|job| ctx.fonts_mut(|f| f.layout_job(job)), toast, ratio);
        let h = height_of(title.size().y / ratio, message.map(|g| g.size().y / ratio)).ceil();
        if !items.is_empty() && height + h > room {
            break;
        }
        height += h;
        items.push((toast.id, h));
    }
    let px = corner(area, monitor.scale, height, top);
    let at = |i: usize| px[i] as f32 / monitor.scale;
    (!items.is_empty()).then(|| Stack { rect: Rect::from_min_max(pos2(at(0), at(1)), pos2(at(2), at(3))), zoom, px, items, top })
}

fn face(level: ToastLevel, accent: Color32) -> (Color32, Option<Icon>) {
    match level {
        ToastLevel::Info => (accent, Some(Icon::Bell)),
        ToastLevel::Success => (theme::OK, Some(Icon::Check)),
        ToastLevel::Warning => (theme::WARN, None),
        ToastLevel::Error => (theme::BAD, None),
    }
}

fn follow(shared: &Arc<Shared>, link: ToastLink) {
    // En su hilo: sin Explorer, abrir una carpeta puede tardar.
    let open = |open: Box<dyn FnOnce() -> bool + Send>| drop(std::thread::Builder::new().name("ld-toast".into()).spawn(open));
    match link {
        ToastLink::Tab(tab) => shared.open_launcher(Some(tab)),
        ToastLink::Settings(section) => {
            shared.ui.lock().settings_section = Some(section);
            shared.open_launcher(Some(crate::state::Tab::Settings));
        }
        ToastLink::TrayIcon(id) => platform::tray_balloon_click(id),
        ToastLink::Path(path) => open(Box::new(move || platform::open_path(&path))),
        ToastLink::Drive(letter) => open(Box::new(move || platform::open_drive(letter))),
    }
}

pub fn draw(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut ToastsUi, stack: &Stack) {
    let ctx = ui.ctx().clone();
    let now = Instant::now();
    let full = ui.max_rect();
    let animated = *state.animated.get_or_insert_with(|| !theme::still() && shared.config.read().motion && platform::animations_enabled());

    // Señalar para el tiempo de todos: si se fuera otro, el que se iba a pulsar se movería. Pero un
    // ratón quieto debajo de donde ha aparecido el aviso no está señalando nada.
    let pointer = ui.input(|i| i.pointer.hover_pos());
    state.pointing = match pointer {
        Some(at) => state.pointing || at.distance(*state.pointer.get_or_insert(at)) > 2.0,
        None => false,
    };
    if pointer.is_none() {
        state.pointer = None;
    }

    let ids: Vec<u64> = stack.items.iter().map(|(id, _)| *id).collect();
    let toasts: Vec<Toast> = {
        let mut store = shared.widgets.write();
        store.run_toasts(&ids, state.pointing, now);
        store.toasts.iter().filter(|t| ids.contains(&t.id)).cloned().collect()
    };
    let opacity = |t: &Toast| if animated { t.opacity(now) } else { 1.0 };

    let raise = !state.placed || state.is_new(stack);
    state.shown = Some(stack.clone());
    // La ventana sale antes que su primer dibujo: hasta entonces, invisible.
    let first = !state.placed;
    let strongest = if first { 0.0 } else { toasts.iter().map(opacity).fold(0.0, f32::max) };
    state.placed = platform::place_toasts(stack.px, strongest, theme::style() != crate::config::UiStyle::Graphite, raise);

    // --- Dibujo ---
    let accent = theme::accent(shared.config.read().accent);
    let p = ui.painter().clone();
    p.rect_filled(full, 0.0, theme::bg1());
    p.rect(full, 0.0, theme::alpha(theme::panel(), 0.85), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
    components::gloss(&p, full, 0.0, 0.8);
    let mut y = if stack.top { full.top() } else { full.bottom() };
    let mut chosen: Option<(u64, Option<ToastLink>)> = None;
    for (i, (id, height)) in stack.items.iter().enumerate() {
        let rect = Rect::from_min_size(pos2(full.left(), if stack.top { y } else { y - height }), vec2(full.width(), *height));
        y = if stack.top { rect.bottom() } else { rect.top() };
        if i > 0 {
            p.hline(rect.shrink2(vec2(PAD, 0.0)).x_range(), if stack.top { rect.top() } else { rect.bottom() }, Stroke::new(1.0, theme::line()));
        }
        let Some(toast) = toasts.iter().find(|t| t.id == *id) else { continue };
        let resp = ui.interact(rect, ui.scope_id().with(("aviso", id)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}. {}", toast.title, toast.message)));
        // La cruz solo lo cierra; el resto, además, lleva a donde lleve.
        let cross = Rect::from_center_size(pos2(rect.right() - 18.0, rect.top() + 20.0), vec2(26.0, 26.0));
        let close = ui.interact(cross, resp.id.with("cerrar"), Sense::click());
        close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Cerrar el aviso"));
        let hovered = resp.contains_pointer();

        let shown = opacity(toast);
        let p = ui.painter().with_clip_rect(rect).clone();
        let mut p = p;
        p.multiply_opacity(shown);
        if hovered {
            p.rect_filled(rect.shrink(1.0), 0.0, theme::white(0.05));
        }
        let (color, icon) = face(toast.level, accent);
        p.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, color);
        // Al entrar, el contenido llega desde el borde de la pantalla.
        let x = rect.left() + (1.0 - shown) * 10.0;
        let tile = Rect::from_min_size(pos2(x + PAD, rect.top() + 14.0), vec2(TILE, TILE));
        p.rect_filled(tile, theme::radius(6.0), theme::alpha(color, 0.16));
        match icon {
            Some(icon) => components::icon(&p, icon, tile.shrink(8.0), color),
            None => {
                p.text(tile.center(), Align2::CENTER_CENTER, "!", theme::bold(17.0), color);
            }
        }
        let (title, message) = texts(|job| p.layout_job(job), toast, 1.0);
        let mut text_y = rect.top() + 14.0;
        if message.is_none() {
            text_y += ((TILE - title.size().y) / 2.0).max(0.0);
        }
        let below = text_y + title.size().y + 3.0;
        p.galley(pos2(x + TEXT_X, text_y), title, theme::text());
        if let Some(message) = message {
            p.galley(pos2(x + TEXT_X, below), message, theme::text_dim());
        }
        if hovered {
            components::icon(&p, Icon::Close, cross.shrink(8.0), if close.hovered() { theme::text() } else { theme::text_dim() });
        }
        if toast.link.is_some() {
            let hint = if hovered { accent } else { theme::text_faint() };
            components::icon(&p, Icon::ChevronRight, Rect::from_center_size(pos2(cross.center().x, rect.bottom() - 19.0), vec2(10.0, 10.0)), hint);
            if hovered {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        if close.clicked() || resp.secondary_clicked() || resp.middle_clicked() {
            chosen = Some((*id, None));
        } else if resp.clicked() {
            chosen = Some((*id, toast.link.clone()));
        }
    }

    if let Some((id, link)) = chosen {
        shared.widgets.write().close_toast(id, now);
        ctx.request_repaint();
        if let Some(link) = link {
            follow(shared, link);
        }
        return;
    }

    // --- Cuándo volver a dibujar: durante los fundidos, y cuando el próximo empiece a irse ---
    if toasts.iter().any(|t| t.remaining(now).is_zero()) || toasts.len() < ids.len() {
        // La barra recoloca los que quedan o cierra la ventana.
        shared.repaint_bar();
        ctx.request_repaint_after(Duration::from_millis(100));
    } else if first {
        ctx.request_repaint_after(Duration::from_millis(16));
    } else if let Some(wait) = toasts.iter().filter_map(|t| next_change(t, now, animated, state.pointing)).min() {
        ctx.request_repaint_after(wait);
    }
}

/// Cuánto puede quedarse el aviso tal como está dibujado. `None`: hasta que se mueva el ratón.
fn next_change(toast: &Toast, now: Instant, animated: bool, pointing: bool) -> Option<Duration> {
    let left = toast.remaining(now);
    if animated && toast.opacity(now) < 1.0 {
        return Some(Duration::from_millis(16));
    }
    if pointing && left > TOAST_FADE {
        return None;
    }
    Some(if animated { left.saturating_sub(TOAST_FADE) } else { left }.max(Duration::from_millis(5)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_next_to_the_bar_and_on_screen() {
        for scale in [1.0, 1.5] {
            for top in [true, false] {
                let area = if top { [0, 66, 1920, 1080] } else { [0, 0, 1920, 1014] };
                let [l, t, r, b] = corner(area, scale, 200.0, top);
                assert!(l >= area[0] && t >= area[1] && r <= area[2] && b <= area[3]);
                assert_eq!((b - t, r - l), ((200.0 * scale) as i32, (WIDTH * scale) as i32));
                assert_eq!(if top { t - area[1] } else { area[3] - b }, (MARGIN * scale) as i32);
            }
        }
        // Un monitor más estrecho que el aviso.
        assert_eq!(corner([0, 0, 300, 600], 1.0, 80.0, false)[0], 0);
    }

    #[test]
    fn a_larger_toast_is_measured_as_it_will_be_drawn() {
        let mut store = crate::widgets::WidgetStore::default();
        store.toast("El disco D: está casi lleno", &"Libera espacio o mueve carpetas grandes. ".repeat(4), ToastLevel::Info, 8);
        let measure = |scale: f32, ratio: f32| {
            let ctx = egui::Context::default();
            theme::install_fonts(&ctx);
            ctx.set_pixels_per_point(scale);
            let mut sizes = Vec::new();
            for _ in 0..2 {
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    let (title, message) = texts(|job| ui.ctx().fonts_mut(|f| f.layout_job(job)), &store.toasts[0], ratio);
                    let message = message.unwrap();
                    sizes = vec![title.size().y / ratio, message.size().y / ratio, message.rows.len() as f32];
                });
                out.textures_delta.clear();
            }
            sizes
        };
        for (bar, toast) in [(1.5, 2.25), (1.25, 1.6), (1.5, 1.77)] {
            for (a, b) in measure(bar, toast / bar).into_iter().zip(measure(toast, 1.0)) {
                assert!((a - b).abs() < 0.1, "{bar} {toast}: {a} {b}");
            }
        }
    }

    #[test]
    fn a_still_toast_does_not_repaint() {
        let mut store = crate::widgets::WidgetStore::default();
        store.toast("Hola", "", ToastLevel::Info, 8);
        let t0 = Instant::now();
        store.run_toasts(&[1], false, t0);
        let later = t0 + Duration::from_secs(1);
        assert_eq!(next_change(&store.toasts[0], t0, true, false), Some(Duration::from_millis(16)));
        let wait = next_change(&store.toasts[0], later, true, false).unwrap();
        assert!(wait > Duration::from_secs(6) && wait < Duration::from_secs(7));
        assert_eq!(next_change(&store.toasts[0], later, true, true), None);
    }
}
