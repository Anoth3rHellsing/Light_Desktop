//! Lo que suena: el widget «Sonando» del escritorio, su sitio en el panel rápido y el de la barra.
//!
//! Lo cuenta Windows por avisos (`platform::follow_media`) y aquí se guarda solo en memoria. La
//! posición no se pregunta: se calcula al dibujar, y nadie dibuja solo para moverla más de una vez
//! por segundo.

use super::components;
use crate::platform::media::{Cover, MediaNews, MediaOrder, Player, Playing, SETTLE};
use crate::platform;
use crate::state::{panel_viewport, Shared};
use crate::theme;
use eframe::egui::epaint::RectShape;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Key, Painter, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, Vec2, WidgetInfo};
use parking_lot::{Mutex, RwLock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Lo que sigue a la vista algo en pausa: quien para la música y se va no la quiere ahí para siempre.
const PAUSED: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub struct Media {
    now: RwLock<Option<Now>>,
    news: Mutex<Option<Sender<MediaNews>>>,
    /// Ha habido novedades mientras se jugaba, y no se han leído.
    stale: AtomicBool,
}

#[derive(Clone)]
pub struct Now {
    playing: Playing,
    cover: Option<TextureHandle>,
    glow: Option<TextureHandle>,
    paused: Option<Instant>,
    /// La última orden de pausar, seguir o mover: por un momento manda ella.
    ordered: Option<Instant>,
}

impl Media {
    /// Lo llama quien vaya a enseñarlo: si nadie lo enseña, ni siquiera se empieza a escuchar.
    pub fn listen(&self, shared: &Arc<Shared>) {
        let mut news = self.news.lock();
        if let Some(news) = &*news {
            if self.stale.load(Ordering::Relaxed) && !shared.playing() {
                self.stale.store(false, Ordering::Relaxed);
                let _ = news.send(MediaNews::Refresh);
            }
            return;
        }
        let (send, received) = std::sync::mpsc::channel();
        *news = Some(send.clone());
        let shared = shared.clone();
        let _ = std::thread::Builder::new().name("ld-media".into()).spawn(move || {
            let quiet = || {
                let playing = shared.playing();
                if playing {
                    shared.media.stale.store(true, Ordering::Relaxed);
                }
                playing
            };
            platform::follow_media(&received, &send, &quiet, &|now| shared.media.publish(&shared, now));
        });
    }

    /// Vuelve a leerlo todo: sirve también para insistir si Windows no contestaba.
    pub fn refresh(&self) {
        if let Some(news) = &*self.news.lock() {
            let _ = news.send(MediaNews::Refresh);
        }
    }

    /// Lo único que se cuenta fuera de la interfaz.
    pub fn sounding(&self) -> bool {
        self.now.read().as_ref().is_some_and(|now| now.playing.on)
    }

    /// Lo que hay, aunque lleve horas en pausa.
    pub fn now(&self) -> Option<Now> {
        self.now.read().clone()
    }

    /// Lo que merece un sitio fijo a la vista.
    pub fn fresh(&self) -> Option<Now> {
        self.now().filter(|now| now.paused.is_none_or(|since| since.elapsed() < PAUSED))
    }

    fn publish(&self, shared: &Shared, playing: Option<Playing>) {
        let same = {
            let mut now = self.now.write();
            // Lo que Windows cuenta justo después de una orden puede ser de antes de ella: si se
            // hiciera caso, el botón volvería atrás y el siguiente clic mandaría lo contrario.
            let fresh = now.as_ref().filter(|now| now.ordered.is_some_and(|at| at.elapsed() < SETTLE));
            let playing = match fresh {
                Some(now) => playing.map(|playing| playing.obeying(&now.playing)),
                None => playing,
            };
            match (&mut *now, playing) {
                (None, None) => true,
                (now, None) => {
                    *now = None;
                    false
                }
                (Some(now), Some(playing)) if now.playing.looks_like(&playing, Instant::now()) => {
                    now.playing = playing;
                    true
                }
                (now, Some(playing)) => {
                    let before = now.take();
                    *now = Some(Now::new(shared, playing, before));
                    false
                }
            }
        };
        if !same {
            repaint(shared);
        }
    }

    /// Manda la orden y lo enseña ya como quedará: si el reproductor no hace caso, vuelve solo.
    fn order(&self, shared: &Shared, order: MediaOrder) {
        if let Some(Now { playing, paused, ordered, .. }) = &mut *self.now.write() {
            let at = Instant::now();
            if !matches!(order, MediaOrder::Next | MediaOrder::Previous) {
                *ordered = Some(at);
            }
            match order {
                MediaOrder::Play | MediaOrder::Pause => {
                    playing.timeline = playing.timeline.map(|line| line.turned(playing.on, at));
                    playing.on = order == MediaOrder::Play;
                    *paused = (!playing.on).then_some(at);
                }
                MediaOrder::Seek(to) => {
                    if let Some(line) = &mut playing.timeline {
                        (line.at, line.taken) = (to, at);
                    }
                }
                MediaOrder::Next | MediaOrder::Previous => {}
            }
        }
        if let Some(news) = &*self.news.lock() {
            let _ = news.send(MediaNews::Order(order));
        }
        repaint(shared);
    }
}

fn repaint(shared: &Shared) {
    shared.repaint_bar();
    shared.repaint_desktop();
    shared.repaint_of(panel_viewport());
}

impl Now {
    fn new(shared: &Shared, playing: Playing, before: Option<Now>) -> Now {
        let ordered = before.as_ref().and_then(|before| before.ordered);
        let paused = (!playing.on).then(|| before.as_ref().and_then(|before| before.paused).unwrap_or_else(Instant::now));
        // Una carátula ya subida no se sube otra vez.
        let (cover, glow) = match before {
            Some(before) if before.playing.cover == playing.cover => (before.cover, before.glow),
            _ => {
                let upload = |name: &str, side: u32, rgba: &[u8]| {
                    let pixels = egui::ColorImage::from_rgba_unmultiplied([side as usize; 2], rgba);
                    shared.ctx().map(|ctx| ctx.load_texture(name, pixels, egui::TextureOptions::LINEAR))
                };
                let cover = playing.cover.as_deref();
                (cover.and_then(|c| upload("sonando", c.side, &c.rgba)), cover.and_then(|c| upload("sonando-luz", Cover::GLOW, &c.glow)))
            }
        };
        Now { playing, cover, glow, paused, ordered }
    }
}

/// "3:07", "1:02:30"
fn clock(time: Duration) -> String {
    let secs = time.as_secs();
    match secs / 3600 {
        0 => format!("{}:{:02}", secs / 60, secs % 60),
        hours => format!("{hours}:{:02}:{:02}", secs / 60 % 60, secs % 60),
    }
}

/// El icono del reproductor. Si Windows no lo tiene en su lista, el de su ventana.
fn player_icon(shared: &Shared, player: &Player) -> Option<TextureHandle> {
    if !player.icon.is_empty() {
        return shared.icons.get(&player.icon);
    }
    let exe = shared.shell.read().windows.iter().filter(|win| win.app.id.is_some() || win.app.by_exe).map(|win| &win.exe).find(|exe| exe.rsplit(['\\', '/']).next().is_some_and(|name| name.eq_ignore_ascii_case(&player.id))).cloned()?;
    shared.icons.get(&exe)
}

// ---------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------

const WHOLE: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

#[derive(Clone, Copy, PartialEq)]
enum Glyph {
    Play,
    Pause,
    Next,
    Previous,
    Note,
}

fn glyph(p: &Painter, glyph: Glyph, c: Pos2, size: f32, color: Color32) {
    let s = size / 2.0;
    let at = |x: f32, y: f32| pos2(c.x + x * s, c.y + y * s);
    let bar = |x: f32, half: f32| p.rect_filled(Rect::from_min_max(at(x - 0.17, -half), at(x + 0.17, half)), theme::rounded(s * 0.1), color);
    match glyph {
        // Un pelo a la derecha: el centro de un triángulo no es el de su caja.
        Glyph::Play => {
            p.add(Shape::convex_polygon(vec![at(-0.55, -0.85), at(0.9, 0.0), at(-0.55, 0.85)], color, Stroke::NONE));
        }
        Glyph::Pause => {
            bar(-0.42, 0.78);
            bar(0.42, 0.78);
        }
        Glyph::Next | Glyph::Previous => {
            let way = if glyph == Glyph::Next { 1.0 } else { -1.0 };
            p.add(Shape::convex_polygon(vec![at(-0.75 * way, -0.72), at(0.5 * way, 0.0), at(-0.75 * way, 0.72)], color, Stroke::NONE));
            bar(0.68 * way, 0.72);
        }
        Glyph::Note => {
            let stroke = Stroke::new((size / 11.0).max(1.2), color);
            p.circle_filled(at(-0.35, 0.62), s * 0.30, color);
            p.add(Shape::line(vec![at(-0.09, 0.60), at(-0.09, -0.85), at(0.62, -0.60), at(0.62, -0.20)], stroke));
        }
    }
}

/// Un botón redondo (recto en Grafito). El principal va relleno, y es el que cambia de nombre: si con
/// él cambiara de identidad, se perdería el clic que llega justo entonces.
fn button(ui: &Ui, center: Pos2, side: f32, what: Glyph, name: &str, enabled: bool, main: bool, accent: Color32) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(side));
    let resp = ui.interact(rect, ui.scope_id().with(("sonando", if main { "principal" } else { name })), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    let (hot, pressed) = (enabled && resp.hovered(), enabled && resp.is_pointer_button_down_on());
    let p = ui.painter();
    let radius = theme::radius(side / 2.0);
    let color = if main {
        let fill = if pressed { theme::mix(accent, theme::bg0(), 0.25) } else if hot { theme::mix(accent, Color32::WHITE, 0.25) } else { accent };
        p.rect_filled(rect, radius, if enabled { fill } else { theme::white(0.10) });
        if enabled { theme::bg0() } else { theme::text_faint() }
    } else {
        if hot || pressed {
            p.rect_filled(rect, radius, theme::white(if pressed { 0.16 } else { 0.09 }));
        }
        if !enabled {
            theme::alpha(theme::text_faint(), 0.45)
        } else if hot {
            theme::text()
        } else {
            theme::text_dim()
        }
    };
    if resp.has_focus() {
        p.rect_stroke(rect.expand(2.0), theme::radius(side / 2.0 + 2.0), Stroke::new(1.5, accent), StrokeKind::Outside);
    }
    glyph(p, what, center, side * 0.40, color);
    resp.clicked()
}

pub(super) fn island_progress(now: &Now) -> Option<f32> {
    now.playing.timeline.as_ref().map(|line| line.fraction(now.playing.on, Instant::now()))
}

pub fn island_title(now: &Now) -> (String, String) {
    let song = &now.playing;
    (song.title.clone(), if song.artist.is_empty() { song.player.name.clone() } else { song.artist.clone() })
}

pub fn island_controls(ui: &Ui, shared: &Shared, now: &Now, at: Pos2, accent: Color32) {
    let Playing { on, can, .. } = &now.playing;
    if button(ui, at + vec2(12.0, 0.0), 26.0, Glyph::Previous, "Anterior", can.previous, false, accent) {
        shared.media.order(shared, MediaOrder::Previous);
    }
    if toggle(ui, at + vec2(45.0, 0.0), *on, can.toggle, accent) {
        shared.media.order(shared, if *on { MediaOrder::Pause } else { MediaOrder::Play });
    }
    if button(ui, at + vec2(78.0, 0.0), 26.0, Glyph::Next, "Siguiente", can.next, false, accent) {
        shared.media.order(shared, MediaOrder::Next);
    }
}

fn toggle(ui: &Ui, center: Pos2, on: bool, enabled: bool, accent: Color32) -> bool {
    button(ui, center, 30.0, if on { Glyph::Pause } else { Glyph::Play }, if on { "Pausar" } else { "Reproducir" }, enabled, true, accent)
}

pub(super) fn cover(p: &Painter, shared: &Shared, now: &Now, rect: Rect, badge: bool) {
    let radius = theme::radius(8.0);
    let icon = player_icon(shared, &now.playing.player);
    match &now.cover {
        Some(texture) => {
            let tint = if now.playing.on { Color32::WHITE } else { Color32::from_gray(150) };
            p.add(RectShape::filled(rect, radius, tint).with_texture(texture.id(), WHOLE));
            if let Some(icon) = icon.filter(|_| badge) {
                // De qué aplicación es, en la esquina.
                let small = Rect::from_center_size(rect.right_bottom() - vec2(7.0, 7.0), Vec2::splat(18.0));
                p.rect_filled(small.expand(2.5), theme::radius(6.0), theme::panel());
                p.image(icon.id(), small, WHOLE, Color32::WHITE);
            }
        }
        None => {
            p.rect_filled(rect, radius, theme::white(0.06));
            match icon {
                Some(icon) => {
                    p.image(icon.id(), Rect::from_center_size(rect.center(), rect.size() * 0.5), WHOLE, Color32::WHITE);
                }
                None => glyph(p, Glyph::Note, rect.center(), rect.width() * 0.42, theme::text_faint()),
            }
        }
    }
    p.rect_stroke(rect, radius, Stroke::new(1.0, theme::white(0.10)), StrokeKind::Inside);
}

/// La línea de por dónde va, con el ratón: si está agarrada y el punto elegido, de 0 a 1.
fn grab(ui: &Ui, id: egui::Id, track: Rect) -> (Response, bool, Option<f32>) {
    let resp = ui.interact(track.expand2(vec2(4.0, 7.0)), id, Sense::click_and_drag());
    let down = resp.is_pointer_button_down_on() || resp.dragged();
    let at = resp.interact_pointer_pos().filter(|_| down || resp.clicked() || resp.drag_stopped()).map(|pointer| ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0));
    // Si dibujar tarda, egui ve soltar demasiado tarde y no lo cuenta ni como clic ni como arrastre:
    // vale el último punto en que estuvo agarrada.
    let time = ui.input(|i| i.time);
    let held: Option<(f32, f64)> = ui.data_mut(|data| data.remove_temp(id));
    if let Some(at) = at.filter(|_| down) {
        ui.data_mut(|data| data.insert_temp(id, (at, time)));
    }
    let to = at.or(held.filter(|(_, when)| !down && time - when < 5.0).map(|(at, _)| at));
    (resp, down, to)
}

/// Alto de `card`: la carátula y, debajo, la línea de por dónde va.
fn card_height(side: f32) -> f32 {
    side + 17.0
}

/// Carátula, qué es, botones y por dónde va. Igual en el escritorio que en el panel.
fn card(ui: &Ui, shared: &Shared, now: &Now, at: Pos2, width: f32, side: f32, desktop: bool, accent: Color32) {
    let p = ui.painter();
    let Playing { title, artist, on, can, timeline, .. } = &now.playing;
    let picture = Rect::from_min_size(at, Vec2::splat(side));
    cover(p, shared, now, picture, desktop);

    let x = picture.right() + 14.0;
    let room = at.x + width - x;
    components::text_fit(p, pos2(x, at.y + 9.0), Align2::LEFT_CENTER, room, title, theme::bold(14.5), theme::text());
    let line = if artist.is_empty() { &now.playing.player.name } else { artist };
    components::text_fit(p, pos2(x, at.y + 27.0), Align2::LEFT_CENTER, room, line, theme::body(12.5), theme::text_dim());

    let y = picture.bottom() - 13.0;
    if button(ui, pos2(x + 12.0, y), 26.0, Glyph::Previous, "Anterior", can.previous, false, accent) {
        shared.media.order(shared, MediaOrder::Previous);
    }
    if toggle(ui, pos2(x + 45.0, y), *on, can.toggle, accent) {
        shared.media.order(shared, if *on { MediaOrder::Pause } else { MediaOrder::Play });
    }
    if button(ui, pos2(x + 78.0, y), 26.0, Glyph::Next, "Siguiente", can.next, false, accent) {
        shared.media.order(shared, MediaOrder::Next);
    }

    let track = Rect::from_min_size(pos2(at.x, picture.bottom() + 12.0), vec2(width, 4.0));
    let Some(line) = timeline else { return };
    let mut position = line.position(*on, Instant::now());
    let mut fraction = line.fraction(*on, Instant::now());
    let mut held = false;
    if can.seek {
        let id = ui.scope_id().with(("sonando", "posición"));
        let (resp, down, chosen) = grab(ui, id, track);
        resp.widget_info(|| WidgetInfo::slider(true, position.as_secs_f64(), "Por dónde va"));
        let mut wanted = None;
        if let Some(to) = chosen {
            fraction = to;
            position = line.length.mul_f32(fraction);
            // Hasta que se suelta solo se enseña: cada salto le cuesta al reproductor.
            wanted = (!down).then_some(position);
        }
        if resp.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
            let steps = ui.input(|i| i.num_presses(Key::ArrowRight) as i32 - i.num_presses(Key::ArrowLeft) as i32);
            if steps != 0 {
                let five = Duration::from_secs(5 * steps.unsigned_abs() as u64);
                wanted = Some(if steps > 0 { (position + five).min(line.length) } else { position.saturating_sub(five) });
            }
        }
        held = down || resp.hovered() || resp.has_focus();
        if let Some(to) = wanted {
            shared.media.order(shared, MediaOrder::Seek(to));
        }
    }
    let tint = if *on { accent } else { theme::text_faint() };
    components::meter(p, track, fraction, tint);
    if held {
        p.circle_filled(pos2(track.left() + track.width() * fraction, track.center().y), 6.0, theme::text());
    }
    // Quieta, los segundos mentirían: se da solo lo que dura.
    let quiet = if desktop { theme::still() } else { theme::low_end() };
    let text = if quiet && *on { clock(line.length) } else { format!("{} / {}", clock(position), clock(line.length)) };
    if room > 200.0 {
        p.text(pos2(at.x + width, y), Align2::RIGHT_CENTER, text, theme::body(11.5), theme::text_faint());
    }
}

// --- En el escritorio ---

const PAD: f32 = 18.0;
const SIDE: f32 = 78.0;

/// El fondo del widget y su cabecera; lo que se pulsa va aparte, en `desktop_card`.
pub fn w_media(p: &Painter, shared: &Shared, place: &mut dyn FnMut(f32) -> Option<Pos2>, accent: Color32, _t: f64) -> f32 {
    let height = 42.0 + card_height(SIDE) + 16.0;
    let Some(o) = place(height) else { return height };
    let Some(now) = shared.media.fresh() else { return height };
    let rect = Rect::from_min_size(o, vec2(super::desktop::WIDGET_W, height));
    components::panel(p, rect, 0.62);
    // El color de la carátula tiñe el panel. Grafito es liso, y LowEnd también.
    if let Some(glow) = now.glow.filter(|_| theme::style() != crate::config::UiStyle::Graphite && !theme::low_end()) {
        let inner = Rect::from_min_max(pos2(0.12, 0.12), pos2(0.88, 0.88));
        p.add(RectShape::filled(rect.shrink(1.0), theme::radius(9.0), Color32::from_white_alpha(if now.playing.on { 58 } else { 26 })).with_texture(glow.id(), inner));
    }
    components::section_header(p, rect, if now.playing.on { "Sonando" } else { "En pausa" }, accent);
    if !now.playing.artist.is_empty() {
        components::text_fit(p, pos2(rect.right() - PAD, rect.top() + 20.0), Align2::RIGHT_CENTER, 150.0, &now.playing.player.name, theme::body(11.5), theme::text_faint());
    }
    height
}

pub fn desktop_card(ui: &Ui, shared: &Shared, o: Pos2, accent: Color32) {
    if let Some(now) = shared.media.fresh() {
        card(ui, shared, &now, o + vec2(PAD, 42.0), super::desktop::WIDGET_W - PAD * 2.0, SIDE, true, accent);
    }
}

// --- En el panel rápido ---

const PANEL_SIDE: f32 = 72.0;
/// Con lo que lo separa de lo que va debajo.
pub const PANEL_HEIGHT: f32 = PANEL_SIDE + 17.0 + 13.0;

pub fn panel_card(ui: &Ui, shared: &Shared, at: Pos2, width: f32, accent: Color32) {
    let Some(now) = shared.media.now() else { return };
    card(ui, shared, &now, at, width, PANEL_SIDE, false, accent);
    if now.playing.on && now.playing.timeline.is_some() && !theme::low_end() {
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
}

// --- En la barra ---

/// Lo que necesita cada ventana abierta para que su botón se lea.
const WINDOW: f32 = 128.0;

/// Título y pausa, solo si las `windows` ventanas abiertas siguen cabiendo. Devuelve el borde nuevo.
pub fn bar_cell(ui: &Ui, shared: &Shared, bar: Rect, left: f32, right: f32, windows: usize, accent: Color32) -> f32 {
    let Some(now) = shared.media.fresh() else { return right };
    let p = ui.painter();
    let Playing { title, on, can, .. } = &now.playing;
    let text = p.layout_no_wrap(title.clone(), theme::body(12.5), theme::text()).size().x.min(150.0);
    let width = text + 42.0;
    if right - left - width < windows as f32 * WINDOW + 8.0 {
        return right;
    }
    let rect = Rect::from_min_max(pos2(right - width, bar.top() + 6.0), pos2(right, bar.bottom() - 6.0));
    let resp = ui.interact(rect, ui.scope_id().with("sonando"), if can.toggle { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, can.toggle, format!("{} {title}", if *on { "Pausar" } else { "Reproducir" })));
    super::bar::hover_fill(ui, rect, can.toggle && resp.hovered(), can.toggle && resp.is_pointer_button_down_on());
    let hot = can.toggle && resp.hovered();
    // El dibujo es lo que hará el clic, como en cualquier reproductor.
    let sign = if !can.toggle { Glyph::Note } else if *on { Glyph::Pause } else { Glyph::Play };
    glyph(p, sign, pos2(rect.left() + 16.0, rect.center().y), 12.0, if *on { accent } else { theme::text_dim() });
    let color = if hot { theme::text() } else if *on { theme::text_dim() } else { theme::text_faint() };
    components::text_fit(p, pos2(rect.left() + 30.0, rect.center().y), Align2::LEFT_CENTER, text + 2.0, title, theme::body(12.5), color);
    if resp.clicked() {
        shared.media.order(shared, if *on { MediaOrder::Pause } else { MediaOrder::Play });
    }
    rect.left() - 8.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo que se elige al pulsar en `x` y soltar. `together`: todo cae en el mismo dibujo.
    fn seek(x: f32, gap: f64, together: bool) -> Vec<f32> {
        let ctx = egui::Context::default();
        let at = pos2(x, 50.0);
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let mut frames = vec![vec![], vec![egui::Event::PointerMoved(at)]];
        frames.extend(if together { vec![vec![button(true), button(false)]] } else { vec![vec![button(true)], vec![button(false)]] });
        frames.push(vec![]);
        let mut chosen = Vec::new();
        for (n, events) in frames.into_iter().enumerate() {
            let input = egui::RawInput { time: Some(n as f64 * gap), events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 100.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                let (_, down, to) = grab(ui, egui::Id::unique("línea"), Rect::from_min_size(pos2(100.0, 48.0), vec2(100.0, 4.0)));
                chosen.extend(to.filter(|_| !down));
            });
            out.textures_delta.clear();
        }
        chosen
    }

    #[test]
    fn a_seek_is_sent_once_however_slow_the_screen_is() {
        // Sin gráfica, entre pulsar y soltar pasa más de un segundo, o cabe todo en un dibujo.
        let cases = [(0.016, false), (0.016, true), (1.5, false), (1.5, true)];
        let sent: Vec<_> = cases.iter().map(|(gap, together)| seek(175.0, *gap, *together)).collect();
        assert_eq!(sent, vec![vec![0.75]; 4], "{cases:?}");
        assert!(seek(250.0, 0.016, false).is_empty(), "fuera de la línea");
    }

    #[test]
    fn a_click_right_after_the_button_changes_still_counts() {
        let ctx = egui::Context::default();
        let at = pos2(50.0, 50.0);
        let button_event = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        // Sonando dos dibujos; en el tercero ya está en pausa y llega, junto, el siguiente clic.
        let frames = [(true, vec![egui::Event::PointerMoved(at)]), (true, vec![]), (false, vec![button_event(true), button_event(false)])];
        let mut clicks = 0;
        for (n, (on, events)) in frames.into_iter().enumerate() {
            let input = egui::RawInput { time: Some(n as f64 * 0.1), events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| clicks += toggle(ui, at, on, true, Color32::WHITE) as u32);
            out.textures_delta.clear();
        }
        assert_eq!(clicks, 1);
    }

    #[test]
    fn times_read_like_a_player() {
        assert_eq!(clock(Duration::from_secs(7)), "0:07");
        assert_eq!(clock(Duration::from_secs(187)), "3:07");
        assert_eq!(clock(Duration::from_millis(59_900)), "0:59");
        assert_eq!(clock(Duration::from_secs(3750)), "1:02:30");
    }
}
