//! El panel rápido: calendario, lo que suena, volumen (también por aplicación), brillo, red,
//! Bluetooth y batería. Sale del reloj de la barra cuando LightDesktop es el shell; con Explorer
//! debajo todo eso lo lleva Windows, salvo que se elija este en Ajustes.
//!
//! Mientras está cerrado no cuesta nada. Al abrirse arranca un hilo que lee lo que es lento
//! (un monitor externo tarda décimas de segundo en contestar) y cumple los cambios; se acaba solo
//! al cerrarse, porque su canal de órdenes se va con el panel.

use super::components::{self, Icon};
use crate::platform::media::AppVolume;
use crate::platform::{self, Bluetooth, Monitor, Network, Volume};
use crate::state::{panel_viewport, Shared};
use crate::theme;
use chrono::{Datelike, Days, NaiveDate};
use eframe::egui::{self, pos2, vec2, Align2, Key, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PAD: f32 = 16.0;
/// Ancho de cada columna.
const COLUMN: f32 = 308.0;
/// Separación entre el calendario y lo demás.
const SPLIT: f32 = 25.0;
const DATE: f32 = 34.0;
const MONTH: f32 = 34.0;
const WEEKDAYS: f32 = 20.0;
const WEEK: f32 = 28.0;
const SOUND: f32 = 58.0;
/// «Volumen por aplicación», y cada una de ellas al desplegarlo.
const APPS: f32 = 30.0;
const APP: f32 = 42.0;
const MOST_APPS: usize = 6;
const BRIGHTNESS: f32 = 38.0;
const ROW: f32 = 48.0;
/// Hueco entre el panel y la barra, y entre el panel y el borde del monitor.
const MARGIN: f32 = 6.0;

/// Los puntos que necesita en su forma ancha, con sitio al lado para los avisos.
pub const NEEDS: Vec2 = vec2(1083.0, 480.0);

/// Cada cuánto se repasa lo que puede cambiar solo mientras el panel está a la vista.
const REFRESH: Duration = Duration::from_secs(3);
/// Cuánto tiene que estar otra ventana delante para dar el panel por abandonado.
const AWAY: Duration = Duration::from_millis(250);
/// Lo que se respeta un cambio de volumen hecho aquí antes de volver a creer a la última lectura.
const HOLD: Duration = Duration::from_millis(600);

// ---------------------------------------------------------------------------
// Estado
// ---------------------------------------------------------------------------

/// El panel abierto.
pub struct Panel {
    pub monitor: usize,
    pub opened: Instant,
    /// La ventana que estaba delante: recupera el teclado al cerrarlo.
    before: isize,
    orders: Sender<Order>,
}

enum Order {
    Brightness(f32),
    Bluetooth(bool),
    App { exe: String, level: f32, muted: bool },
    /// Algo ha cambiado: volver a mirarlo sin esperar al repaso.
    Look,
}

/// Lo que solo se lee con el panel abierto. Se guarda de una vez para otra: así se abre ya completo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    /// Por dónde suena el equipo.
    pub output: Option<String>,
    pub network: Option<String>,
    pub battery_secs: Option<u32>,
    /// `None`: esta pantalla no se deja cambiar el brillo.
    pub brightness: Option<f32>,
    /// `None`: el equipo no tiene.
    pub bluetooth: Option<Bluetooth>,
    /// Windows no dejó encenderlo o apagarlo.
    pub bluetooth_stuck: bool,
    /// Lo que suena, y lo que ha sonado desde que se abrió el panel.
    pub apps: Vec<AppVolume>,
    /// Con su volumen por aplicación a la vista.
    pub apps_open: bool,
}

impl Shared {
    /// El monitor en el que está abierto.
    pub fn panel_monitor(&self) -> Option<usize> {
        self.panel.lock().as_ref().map(|panel| panel.monitor)
    }

    pub fn toggle_panel(self: &Arc<Self>, monitor: usize) {
        self.close_menu("panel");
        // Fuera del `match`: ahí el candado duraría hasta el final, y repintar vuelve a pedirlo.
        let open = self.panel.lock().take();
        let before = match open {
            Some(open) if open.monitor == monitor => {
                platform::hide_panel(platform::PANEL_TITLE, open.before);
                *self.panel_closed.lock() = Some("segunda pulsación");
                return self.repaint_panel();
            }
            // Pasa de un monitor a otro: la ventana de antes sigue siendo la misma.
            Some(open) => open.before,
            None => platform::front_id(),
        };
        // Siempre plegado: el panel se abre pequeño.
        self.panel_info.write().apps_open = false;
        self.media.listen(self);
        self.media.refresh();
        let (orders, received) = std::sync::mpsc::channel();
        let opened = Instant::now();
        *self.panel.lock() = Some(Panel { monitor, opened, before, orders });
        platform::notice(platform::notice::SOUND | platform::notice::NETWORK);
        let shared = self.clone();
        let _ = std::thread::Builder::new().name("ld-panel".into()).spawn(move || attend(&shared, monitor, opened, received));
        self.repaint_panel();
    }

    pub fn close_panel(&self, why: &'static str) {
        let open = self.panel.lock().take();
        if let Some(open) = open {
            platform::hide_panel(platform::PANEL_TITLE, open.before);
            *self.panel_closed.lock() = Some(why);
        }
        self.repaint_panel();
    }

    /// Lo cierra sin devolver el teclado: se acaba de abrir otra ventana, que es quien lo quiere.
    fn leave_panel(&self) {
        if self.panel.lock().take().is_some() {
            platform::hide_panel(platform::PANEL_TITLE, 0);
            *self.panel_closed.lock() = Some("ajustes de Windows");
        }
        self.repaint_panel();
    }

    /// Ha cambiado la salida de sonido.
    pub fn look_panel(&self) {
        self.order(Order::Look);
    }

    fn order(&self, order: Order) {
        if let Some(panel) = &*self.panel.lock() {
            let _ = panel.orders.send(order);
        }
    }

    /// Y la barra: es quien crea y retira la ventana, y la que marca el reloj.
    pub fn repaint_panel(&self) {
        self.repaint_bar();
        self.repaint_of(panel_viewport());
    }
}

/// El hilo del panel. Primero lo que contesta al momento, y lo lento después.
fn attend(shared: &Shared, monitor: usize, opened: Instant, orders: Receiver<Order>) {
    let publish = |change: &dyn Fn(&mut Info)| {
        // Si ya se ha cerrado (o es otro), esto no le interesa a nadie.
        if !shared.panel.lock().as_ref().is_some_and(|panel| panel.opened == opened) {
            return;
        }
        let mut info = shared.panel_info.read().clone();
        change(&mut info);
        if info != *shared.panel_info.read() {
            *shared.panel_info.write() = info;
            shared.repaint_panel();
        }
    };
    let quick = || {
        let (output, network, secs) = (platform::output_name(), platform::network_name(), platform::battery_left());
        publish(&|info| {
            info.output = output.clone();
            info.network = network.clone();
            info.battery_secs = secs;
        });
    };
    let bluetooth = |stuck: bool| {
        let now = platform::bluetooth();
        publish(&|info| {
            info.bluetooth = now.clone();
            info.bluetooth_stuck = stuck;
        });
    };
    let mut heard: Vec<String> = Vec::new();
    let mut volumes = || {
        let mut now = platform::app_volumes();
        // Una que calla un momento no se va de la lista, ni una silenciada: se movería todo bajo el ratón.
        now.retain(|app| {
            let known = heard.contains(&app.exe);
            if !known && (app.active || app.muted) {
                heard.push(app.exe.clone());
            }
            known || app.active || app.muted
        });
        publish(&|info| info.apps = now.clone());
    };
    quick();
    volumes();
    let light = platform::Backlight::open(monitor);
    publish(&|info| info.brightness = light.as_ref().map(|(_, level)| *level));
    bluetooth(false);
    let light = light.map(|(light, _)| light);
    let mut stuck = false;
    loop {
        match orders.recv_timeout(REFRESH) {
            Ok(first) => {
                // Arrastrar la barra manda decenas de órdenes: solo cuenta la última.
                let (mut level, mut radio, mut look, mut apps) = (None, None, false, Vec::<(String, f32, bool)>::new());
                for order in std::iter::once(first).chain(orders.try_iter()) {
                    match order {
                        Order::Brightness(to) => level = Some(to),
                        Order::Bluetooth(on) => radio = Some(on),
                        Order::Look => look = true,
                        Order::App { exe, level, muted } => {
                            apps.retain(|(other, ..)| *other != exe);
                            apps.push((exe, level, muted));
                        }
                    }
                }
                if !apps.is_empty() {
                    for (exe, level, muted) in &apps {
                        platform::set_app_volume(exe, *level, *muted);
                    }
                }
                if look {
                    quick();
                }
                if look || !apps.is_empty() {
                    volumes();
                }
                if let (Some(level), Some(light)) = (level, &light) {
                    light.set(level);
                }
                if let Some(on) = radio {
                    stuck = !platform::set_bluetooth(on) && !platform::open_bluetooth_settings();
                    bluetooth(stuck);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                quick();
                volumes();
                if let Some(level) = light.as_ref().and_then(|light| light.level()) {
                    publish(&|info| info.brightness = Some(level));
                }
                bluetooth(stuck);
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

// ---------------------------------------------------------------------------
// Calendario
// ---------------------------------------------------------------------------

/// El primer día del mes que está a `months` meses del de `day`.
fn month_from(day: NaiveDate, months: i32) -> NaiveDate {
    let count = day.year() * 12 + day.month0() as i32 + months;
    NaiveDate::from_ymd_opt(count.div_euclid(12), count.rem_euclid(12) as u32 + 1, 1).unwrap_or(day)
}

/// Las seis semanas que se enseñan de un mes, desde el lunes de la primera. Siempre seis: el panel
/// no cambia de tamaño al pasar de un mes a otro.
fn month_days(first: NaiveDate) -> [NaiveDate; 42] {
    let monday = first - Days::new(first.weekday().num_days_from_monday() as u64);
    std::array::from_fn(|i| monday + Days::new(i as u64))
}

/// "3 h 25 min", "40 min"
fn duration_text(secs: u32) -> String {
    let minutes = secs / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{} min", m.max(1)),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

// ---------------------------------------------------------------------------
// Dónde va
// ---------------------------------------------------------------------------

/// Las partes que este equipo tiene.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Parts {
    /// Algo suena, o está en pausa.
    media: bool,
    /// Aplicaciones con volumen propio, y si están desplegadas.
    apps: usize,
    open: bool,
    brightness: bool,
    bluetooth: bool,
    battery: bool,
}

pub fn parts(shared: &Shared) -> Parts {
    let info = shared.panel_info.read();
    Parts { media: shared.media.now().is_some(), apps: info.apps.len(), open: info.apps_open, brightness: info.brightness.is_some(), bluetooth: info.bluetooth.is_some(), battery: shared.metrics.read().battery.is_some() }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub rect: Rect,
    /// El calendario, al lado de lo demás en vez de encima.
    wide: bool,
    /// Aplicaciones que caben desplegadas.
    apps: usize,
    /// Lo que suena está a la vista.
    media: bool,
}

/// Pegado a la barra, en la esquina del reloj. Si no cabe de alto, el calendario va al lado.
pub fn geometry(parts: Parts, monitor: &Monitor, bar_height: f32, top: bool) -> Place {
    let [x, y] = monitor.logical_pos();
    let [w, h] = monitor.logical_size();
    let calendar = DATE + MONTH + WEEKDAYS + WEEK * 6.0;
    let rows = 1 + parts.bluetooth as u32 + parts.battery as u32;
    let controls = if parts.media { super::media::PANEL_HEIGHT } else { 0.0 } + SOUND + if parts.apps > 0 { APPS } else { 0.0 } + if parts.brightness { BRIGHTNESS } else { 0.0 } + 8.0 + ROW * rows as f32;
    let tall = calendar + SPLIT + controls + PAD * 2.0;
    let room = h - bar_height - MARGIN * 2.0;
    // Contando con sitio para un par de aplicaciones: desplegarlas no lo cambia todo de lado.
    let wide = tall + APP * parts.apps.min(2) as f32 > room;
    let mut free = room - if wide { controls + PAD * 2.0 } else { tall };
    // En una pantalla mínima no cabría ni una: al desplegarlas, lo que suena les deja su sitio.
    let gives_way = parts.media && parts.open && parts.apps > 0 && free < APP;
    let less = if gives_way { super::media::PANEL_HEIGHT } else { 0.0 };
    free += less;
    let apps = if parts.open { parts.apps.min(MOST_APPS).min((free / APP).max(0.0) as usize) } else { 0 };
    let more = APP * apps as f32 - less;
    let size = if wide { vec2(COLUMN * 2.0 + SPLIT + PAD * 2.0, calendar.max(controls + more) + PAD * 2.0) } else { vec2(COLUMN + PAD * 2.0, tall + more) };
    let from = if top { bar_height + MARGIN } else { h - bar_height - MARGIN - size.y };
    Place { rect: Rect::from_min_size(pos2(x + (w - size.x - MARGIN).max(0.0), y + from), size), wide, apps, media: parts.media && !gives_way }
}

// ---------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------

/// Una ventana de la barra que toma el teclado (este panel, el menú): se coloca, se queda el foco y
/// dice cuándo hay que cerrarla.
#[derive(Default)]
pub struct Popup {
    opened: Option<Instant>,
    placed: Option<[i32; 4]>,
    had_focus: bool,
    /// Se ha pulsado el ratón desde que se abrió.
    pressed: bool,
    /// Dónde estaba el ratón al abrirse.
    cursor: Option<[i32; 2]>,
    /// Desde cuándo está delante otra ventana.
    away: Option<Instant>,
    /// Fotogramas esperando a que la ventana exista de verdad.
    waited: u32,
    /// Desde cuándo está en pantalla: en un equipo lento, o en una pantalla muy grande, puede tardar
    /// segundos en salir, y contando desde que se pide no quedaba tiempo de recuperar el foco.
    shown: Option<Instant>,
    /// Veces que se le ha devuelto el foco al abrirse, y la última.
    retaken: u32,
    asked: Option<Instant>,
}

impl Popup {
    /// ¿Es la misma que en el fotograma anterior?
    pub fn is(&self, opened: Instant) -> bool {
        self.opened == Some(opened)
    }

    /// Coloca la ventana y vigila si se ha ido a otra cosa: entonces devuelve por qué cerrarla.
    pub fn settle(&mut self, ctx: &egui::Context, title: &str, opened: Instant, at: [i32; 4]) -> Option<&'static str> {
        if !self.is(opened) {
            *self = Popup { opened: Some(opened), cursor: platform::cursor_at(), ..Default::default() };
            platform::mouse_pressed(); // solo cuentan los clics de ahora en adelante
        }
        if self.placed != Some(at) {
            // Hasta terminar el primer dibujo, la biblioteca de ventanas la vuelve a esconder.
            if !platform::panel_shown(title) && self.waited < 20 {
                self.waited += 1;
                ctx.request_repaint();
                return None;
            }
            // Al crecer, sin quitarle el foco a quien lo tenga.
            if platform::place_panel(title, at, !self.had_focus) {
                self.placed = Some(at);
                self.shown.get_or_insert_with(Instant::now);
            }
        }
        use platform::PanelFocus;
        match if self.placed.is_some() { platform::panel_focus(title) } else { PanelFocus::Moving } {
            PanelFocus::Own => {
                self.had_focus = true;
                self.away = None;
            }
            // Lo cierra también el propio escritorio, pero a veces el clic solo le llega como foco.
            PanelFocus::Desktop => return Some("clic en el escritorio"),
            // Un clic en la barra lo cierra desde allí; si no ha habido, es que Windows se lo ha dado
            // por su cuenta.
            PanelFocus::Lost => {
                self.away.get_or_insert_with(Instant::now);
                // Al pinchar en otra ventana, el foco a veces pasa un momento por aquí: preguntar por el
                // clic lo borra, así que se apunta, o al llegar a la otra ventana parecería que no lo hubo.
                let clicked = platform::mouse_pressed();
                self.pressed |= clicked;
                if !clicked {
                    platform::place_panel(title, at, true);
                }
            }
            PanelFocus::Other => {
                // Windows no siempre cuenta el clic. Un ratón que se ha movido hasta esa ventana dice lo mismo.
                self.pressed |= platform::mouse_pressed() || (platform::cursor_at() != self.cursor && platform::cursor_over_front());
                // Recién abierto y sin que nadie haya pulsado nada, tampoco es que se haya ido a otra cosa.
                // Si aún no lo ha tenido, sin prisa: en un equipo lento, varias peticiones seguidas se
                // gastan antes de que Windows acabe de traer delante la ventana anterior.
                let (most, wait) = if self.had_focus { (3, Duration::ZERO) } else { (8, AWAY) };
                let recent = self.shown.is_some_and(|at| at.elapsed() < Duration::from_secs(2));
                if self.retaken < most && recent && !self.pressed && self.asked.is_none_or(|at| at.elapsed() >= wait) {
                    self.retaken += 1;
                    self.asked = Some(Instant::now());
                    platform::place_panel(title, at, true);
                }
                if self.away.get_or_insert_with(Instant::now).elapsed() > AWAY && (self.had_focus || self.pressed) {
                    return Some("otra ventana delante");
                }
            }
            PanelFocus::Moving => {}
        }
        // Perder el foco despierta a la ventana; a partir de ahí se mira hasta saber en qué queda.
        if self.away.is_some() || !self.had_focus {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        None
    }
}

#[derive(Default)]
pub struct PanelUi {
    popup: Popup,
    /// El mes que se mira, contado desde el de hoy.
    month: i32,
    volume: Option<(Instant, Volume)>,
}

pub fn draw(ui: &mut Ui, shared: &Arc<Shared>, state: &mut PanelUi, place: &Place, scale: f32) {
    let Place { rect: at, wide, .. } = *place;
    let ctx = ui.ctx().clone();
    let Some(opened) = shared.panel.lock().as_ref().map(|panel| panel.opened) else { return };
    let px = [at.left(), at.top(), at.right(), at.bottom()].map(|v| (v * scale).round() as i32);
    if !state.popup.is(opened) {
        *state = PanelUi::default();
    }
    if let Some(why) = state.popup.settle(&ctx, platform::PANEL_TITLE, opened, px) {
        return shared.close_panel(why);
    }
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        return shared.close_panel("Esc");
    }
    let accent = theme::accent(shared.config.read().accent);
    let p = ui.painter().clone();
    let full = ui.max_rect();
    p.rect_filled(full, 0.0, theme::bg0());
    p.rect(full, 0.0, theme::alpha(theme::panel(), 0.62), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
    components::gloss(&p, full, 0.0, 0.5);

    let left = Rect::from_min_size(full.min + Vec2::splat(PAD), vec2(COLUMN, 0.0));
    let bottom = calendar(ui, state, left, accent);
    let start = if wide {
        let x = left.right() + SPLIT / 2.0;
        p.vline(x, (full.top() + PAD)..=(full.bottom() - PAD), Stroke::new(1.0, theme::line()));
        pos2(left.right() + SPLIT, left.top())
    } else {
        p.hline(left.x_range(), bottom + SPLIT / 2.0, Stroke::new(1.0, theme::line()));
        pos2(left.left(), bottom + SPLIT)
    };
    controls(ui, shared, state, Rect::from_min_size(start, vec2(COLUMN, 0.0)), place, accent);
    // Por si cambia el día con el panel abierto.
    ctx.request_repaint_after(Duration::from_secs(60));
}

/// Marca de foco del teclado y fondo al pasar el ratón.
fn touched(ui: &Ui, rect: Rect, resp: &Response, accent: egui::Color32) {
    if resp.is_pointer_button_down_on() || resp.hovered() {
        ui.painter().rect_filled(rect, theme::radius(7.0), theme::white(if resp.is_pointer_button_down_on() { 0.12 } else { 0.06 }));
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, theme::radius(7.0), Stroke::new(1.5, accent), StrokeKind::Inside);
    }
}

/// `id` es siempre el mismo aunque el nombre cambie con lo que hace: si cambiara, un clic a medias o el
/// foco del teclado se quedarían en un botón que ya no existe.
fn icon_button(ui: &Ui, rect: Rect, glyph: Icon, size: f32, id: &str, name: &str, accent: egui::Color32) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    touched(ui, rect, &resp, accent);
    let color = if resp.hovered() || resp.has_focus() { theme::text() } else { theme::text_dim() };
    components::icon(ui.painter(), glyph, Rect::from_center_size(rect.center(), Vec2::splat(size)), color);
    resp
}

/// El altavoz: silencia o devuelve el sonido. Cierto si lo han pulsado.
fn speaker(ui: &Ui, rect: Rect, volume: &platform::Volume, accent: egui::Color32) -> bool {
    let silent = volume.muted || volume.level <= 0.004;
    let name = if volume.muted { "Volver a oír" } else { "Silenciar" };
    icon_button(ui, rect, if silent { Icon::VolumeMuted } else { Icon::Volume }, 17.0, "altavoz", name, accent).on_hover_text(name).clicked()
}

/// Dibuja el calendario y devuelve dónde acaba.
fn calendar(ui: &Ui, state: &mut PanelUi, area: Rect, accent: egui::Color32) -> f32 {
    let p = ui.painter();
    let now = chrono::Local::now();
    let today = now.date_naive();
    let mut y = area.top();
    components::text_fit(p, pos2(area.left(), y + 13.0), Align2::LEFT_CENTER, COLUMN, &capitalized(&super::long_date(&now)), theme::display(19.0), theme::text());
    y += DATE;

    let shown = month_from(today, state.month);
    let title = format!("{} {}", capitalized(super::MONTHS[shown.month0() as usize]), shown.year());
    let line = y + MONTH / 2.0;
    let mut step = 0;
    // El nombre del mes lleva de vuelta a hoy cuando se está mirando otro.
    if state.month == 0 {
        p.text(pos2(area.left(), line), Align2::LEFT_CENTER, &title, theme::bold(13.5), theme::text_dim());
    } else {
        let width = p.layout_no_wrap(title.clone(), theme::bold(13.5), theme::text()).size().x;
        let rect = Rect::from_min_max(pos2(area.left() - 7.0, line - 13.0), pos2(area.left() + width + 7.0, line + 13.0));
        let resp = ui.interact(rect, ui.scope_id().with("hoy"), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{title}. Volver a hoy")));
        touched(ui, rect, &resp, accent);
        p.text(pos2(area.left(), line), Align2::LEFT_CENTER, &title, theme::bold(13.5), accent);
        if resp.clicked() {
            step = -state.month;
        }
        resp.on_hover_text("Volver a hoy");
    }
    let arrow = |x: f32| Rect::from_center_size(pos2(x, line), Vec2::splat(28.0));
    if icon_button(ui, arrow(area.right() - 44.0), Icon::ChevronLeft, 12.0, "mes-antes", "Mes anterior", accent).clicked() {
        step = -1;
    }
    if icon_button(ui, arrow(area.right() - 14.0), Icon::ChevronRight, 12.0, "mes-despues", "Mes siguiente", accent).clicked() {
        step = 1;
    }
    y += MONTH;

    let width = COLUMN / 7.0;
    let at = |i: usize, y: f32| pos2(area.left() + width * (i as f32 + 0.5), y);
    for (i, name) in ["L", "M", "X", "J", "V", "S", "D"].into_iter().enumerate() {
        p.text(at(i, y + WEEKDAYS / 2.0 - 1.0), Align2::CENTER_CENTER, name, theme::body(11.0), theme::text_faint());
    }
    y += WEEKDAYS;
    let grid = Rect::from_min_size(pos2(area.left(), y), vec2(COLUMN, WEEK * 6.0));
    for (i, day) in month_days(shown).into_iter().enumerate() {
        let center = at(i % 7, y + WEEK * ((i / 7) as f32 + 0.5));
        let color = if day == today {
            p.rect_filled(Rect::from_center_size(center, Vec2::splat(26.0)), theme::radius(13.0), accent);
            theme::bg0()
        } else if day.month() != shown.month() {
            theme::alpha(theme::text_faint(), 0.45)
        } else if i % 7 >= 5 {
            theme::text_dim()
        } else {
            theme::text()
        };
        let font = if day == today { theme::bold(13.0) } else { theme::body(13.0) };
        p.text(center, Align2::CENTER_CENTER, day.day().to_string(), font, color);
    }

    // Rueda sobre los días, RePág y AvPág; y las flechas mientras no estén moviendo otra cosa.
    if ui.rect_contains_pointer(grid) {
        step -= components::wheel_notches(ui).clamp(-1.0, 1.0).round() as i32;
    }
    let free = ui.memory(|m| m.focused().is_none());
    ui.input(|i| {
        step += i.num_presses(Key::PageDown) as i32 - i.num_presses(Key::PageUp) as i32;
        if free {
            step += i.num_presses(Key::ArrowRight) as i32 - i.num_presses(Key::ArrowLeft) as i32;
        }
    });
    if step != 0 {
        // Cien años en cada dirección.
        state.month = (state.month + step).clamp(-1200, 1200);
        ui.ctx().request_repaint();
    }
    grid.bottom()
}

fn controls(ui: &Ui, shared: &Arc<Shared>, state: &mut PanelUi, area: Rect, place: &Place, accent: egui::Color32) {
    let info = shared.panel_info.read().clone();
    let quick = *shared.quick.read();
    let mut y = area.top();
    let strip = |y: f32, height: f32| Rect::from_min_size(pos2(area.left(), y), vec2(COLUMN, height));

    // --- Lo que suena ---
    if place.media {
        super::media::panel_card(ui, shared, pos2(area.left(), y), COLUMN, accent);
        y += super::media::PANEL_HEIGHT;
    }

    // --- Sonido ---
    let now = match state.volume {
        Some((when, volume)) if when.elapsed() < HOLD => Some(volume),
        _ => quick.volume,
    };
    if let Some(volume) = now {
        let mut wanted = volume;
        let silent = volume.muted || volume.level <= 0.004;
        if speaker(ui, Rect::from_min_size(pos2(area.left(), y), Vec2::splat(32.0)), &volume, accent) {
            wanted.muted = !volume.muted;
        }
        if let Some(level) = slider(ui, strip(y, 32.0), "Volumen", volume.level, !silent, accent) {
            wanted.level = level;
            // Mover el volumen con el sonido apagado lo vuelve a encender.
            wanted.muted = false;
        }
        if wanted != volume {
            if wanted.level != volume.level {
                platform::set_volume(wanted.level);
            }
            if wanted.muted != volume.muted {
                platform::set_muted(wanted.muted);
            }
            state.volume = Some((Instant::now(), wanted));
            shared.quick.write().volume = Some(wanted);
            shared.repaint_panel();
        }
    } else {
        components::icon(ui.painter(), Icon::VolumeMuted, Rect::from_center_size(pos2(area.left() + 16.0, y + 16.0), Vec2::splat(17.0)), theme::text_faint());
        ui.painter().text(pos2(area.left() + 40.0, y + 16.0), Align2::LEFT_CENTER, "Sin salida de sonido", theme::body(13.0), theme::text_dim());
    }
    // Por dónde suena. Windows no ofrece a los programas una forma prevista de cambiarlo: se elige allí.
    let output = info.output.as_deref().filter(|_| now.is_some()).unwrap_or("Configurar el sonido");
    let rect = Rect::from_min_size(pos2(area.left() + 32.0, y + 31.0), vec2(COLUMN - 32.0, 22.0));
    let resp = ui.interact(rect, ui.scope_id().with("salida"), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Salida de sonido: {output}")));
    touched(ui, rect, &resp, accent);
    let color = if resp.hovered() || resp.has_focus() { theme::text() } else { theme::text_dim() };
    let text = components::text_fit(ui.painter(), pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, rect.width() - 32.0, output, theme::body(12.0), color);
    components::icon(ui.painter(), Icon::ChevronRight, Rect::from_center_size(pos2(text.right() + 10.0, rect.center().y + 0.5), Vec2::splat(8.0)), color);
    if resp.clicked() {
        platform::open_sound_settings();
        return shared.leave_panel();
    }
    resp.on_hover_text("Elegir por dónde suena");
    y += SOUND;
    if !info.apps.is_empty() {
        app_volumes(ui, shared, &info, strip(y, APPS), place.apps, accent);
        y += APPS + APP * place.apps as f32;
    }

    // --- Brillo ---
    if let Some(level) = info.brightness {
        components::icon(ui.painter(), Icon::Sun, Rect::from_center_size(pos2(area.left() + 16.0, y + 16.0), Vec2::splat(18.0)), theme::text_dim());
        if let Some(level) = slider(ui, strip(y, 32.0), "Brillo", level, true, accent) {
            shared.panel_info.write().brightness = Some(level);
            shared.order(Order::Brightness(level));
            ui.ctx().request_repaint();
        }
        y += BRIGHTNESS;
    }
    y += 8.0;

    // --- Red ---
    let (glyph, state_text, live) = match quick.network {
        Network::Offline => (Icon::NetworkOff, "Sin conexión", false),
        Network::Local => (Icon::Network, "Sin salida a internet", true),
        Network::Internet => (Icon::Network, "Conectado", true),
        Network::Unknown => (Icon::Network, "Buscando…", false),
    };
    let name = info.network.as_deref().filter(|_| live).unwrap_or("Red");
    let resp = row(ui, strip(y, ROW), Row { glyph, title: name, text: state_text, live, warn: quick.network == Network::Local, action: Some(&format!("{name}: {state_text}. Abrir las conexiones de red")), selected: None }, accent);
    components::icon(ui.painter(), Icon::ChevronRight, Rect::from_center_size(pos2(area.right() - 10.0, y + ROW / 2.0), Vec2::splat(10.0)), theme::text_faint());
    if resp.clicked() {
        platform::open_network_settings();
        return shared.leave_panel();
    }
    y += ROW;

    // --- Bluetooth ---
    if let Some(Bluetooth { on, devices }) = &info.bluetooth {
        let text = match devices.len() {
            _ if info.bluetooth_stuck => "Windows no permite cambiarlo".to_string(),
            _ if !on => "Apagado".to_string(),
            0 => "Encendido".to_string(),
            _ => devices.join(" · "),
        };
        let resp = row(ui, strip(y, ROW), Row { glyph: Icon::Bluetooth, title: "Bluetooth", text: &text, live: *on, warn: false, action: Some(&format!("Bluetooth: {text}")), selected: Some(*on) }, accent);
        if resp.clicked() {
            // La respuesta de Windows tarda un poco; si dice que no, vuelve a como estaba.
            if let Some(bluetooth) = &mut shared.panel_info.write().bluetooth {
                bluetooth.on = !on;
                bluetooth.devices.clear();
            }
            shared.order(Order::Bluetooth(!on));
            ui.ctx().request_repaint();
        }
        y += ROW;
    }

    // --- Batería ---
    if let Some(battery) = shared.metrics.read().battery {
        let left = info.battery_secs.filter(|_| !battery.plugged).map(|secs| format!("Quedan {}", duration_text(secs)));
        let text = left.unwrap_or_else(|| if battery.charging { "Cargando" } else if battery.plugged { "Enchufado" } else { "Con batería" }.to_string());
        let text = if battery.saver { format!("{text} · ahorro de batería") } else { text };
        let low = !battery.plugged && battery.percent <= 20;
        let title = format!("{} %", battery.percent);
        row(ui, strip(y, ROW), Row { glyph: Icon::Battery(battery.percent), title: &title, text: &text, live: battery.plugged, warn: low, action: None, selected: None }, accent);
    }
}

/// «Volumen por aplicación»: plegado, los iconos de lo que suena; desplegado, una fila para cada una.
fn app_volumes(ui: &Ui, shared: &Arc<Shared>, info: &Info, head: Rect, shown: usize, accent: egui::Color32) {
    let p = ui.painter();
    let open = info.apps_open;
    let rect = Rect::from_min_max(pos2(head.left() + 32.0, head.top()), pos2(head.right(), head.bottom() - 6.0));
    let resp = ui.interact(rect, ui.scope_id().with("aplicaciones"), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, open, "Volumen por aplicación"));
    touched(ui, rect, &resp, accent);
    let color = if open || resp.hovered() || resp.has_focus() { theme::text() } else { theme::text_dim() };
    p.text(pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, "Volumen por aplicación", theme::body(12.0), color);
    let (x, y, dip) = (rect.right() - 14.0, rect.center().y, if open { -2.0 } else { 2.0 });
    p.add(egui::Shape::line(vec![pos2(x - 4.0, y - dip), pos2(x, y + dip), pos2(x + 4.0, y - dip)], Stroke::new(1.3, color)));
    if resp.clicked() {
        shared.panel_info.write().apps_open = !open;
        shared.repaint_panel();
    }
    if !open {
        for (i, app) in info.apps.iter().filter(|app| app.active).take(4).enumerate() {
            let small = Rect::from_center_size(pos2(x - 22.0 - i as f32 * 21.0, y), Vec2::splat(16.0));
            components::app_icon(p, shared, &app.exe, &app.name, small, accent);
        }
        return;
    }
    if info.apps.len() > shown {
        p.text(pos2(x - 14.0, y), Align2::RIGHT_CENTER, format!("y {} más", info.apps.len() - shown), theme::body(11.0), theme::text_faint());
    }
    // Las que suenan primero, por si no caben todas; en pantalla, por su nombre: no bailan.
    let mut order: Vec<usize> = (0..info.apps.len()).collect();
    order.sort_by_key(|i| !info.apps[*i].active);
    order.truncate(shown);
    order.sort_unstable();
    for (row, app) in order.into_iter().map(|i| &info.apps[i]).enumerate() {
        let top = head.bottom() + APP * row as f32;
        let silent = app.muted || app.level <= 0.004;
        let mut wanted = (app.level, app.muted);

        let name = if app.muted { format!("Volver a oír {}", app.name) } else { format!("Silenciar {}", app.name) };
        let button = Rect::from_min_size(pos2(head.left(), top + 4.0), Vec2::splat(32.0));
        let resp = ui.interact(button, ui.scope_id().with(("silenciar", &app.exe)), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        touched(ui, button, &resp, accent);
        if resp.hovered() || app.muted {
            // El dibujo del altavoz dice qué hace el botón; quieto, manda el icono de la aplicación.
            components::icon(p, if app.muted { Icon::VolumeMuted } else { Icon::Volume }, Rect::from_center_size(button.center(), Vec2::splat(16.0)), if resp.hovered() { theme::text() } else { theme::text_faint() });
        } else {
            components::app_icon(p, shared, &app.exe, &app.name, Rect::from_center_size(button.center(), Vec2::splat(22.0)), accent);
        }
        if resp.clicked() {
            wanted.1 = !app.muted;
        }
        resp.on_hover_text(name);

        components::text_fit(p, pos2(head.left() + 42.0, top + 9.0), Align2::LEFT_CENTER, COLUMN - 96.0, &app.name, theme::body(11.5), if app.active && !silent { theme::text() } else { theme::text_dim() });
        let line = Rect::from_min_max(pos2(head.left(), top + 17.0), pos2(head.right(), top + 37.0));
        if let Some(level) = slider(ui, line, &format!("Volumen de {}", app.name), app.level, !silent, accent) {
            wanted = (level, false);
        }
        if wanted != (app.level, app.muted) {
            if let Some(app) = shared.panel_info.write().apps.iter_mut().find(|other| other.exe == app.exe) {
                (app.level, app.muted) = wanted;
            }
            shared.order(Order::App { exe: app.exe.clone(), level: wanted.0, muted: wanted.1 });
            ui.ctx().request_repaint();
        }
    }
}

struct Row<'a> {
    glyph: Icon,
    title: &'a str,
    text: &'a str,
    /// Encendido o conectado: su icono lleva el acento.
    live: bool,
    warn: bool,
    /// Qué hace al pulsarla, para quien no la ve. Sin esto no se pulsa.
    action: Option<&'a str>,
    /// Con interruptor, y cómo está.
    selected: Option<bool>,
}

fn row(ui: &Ui, rect: Rect, row: Row, accent: egui::Color32) -> Response {
    let rect = rect.shrink2(vec2(0.0, 2.0)).expand2(vec2(6.0, 0.0));
    let resp = ui.interact(rect, ui.scope_id().with(("fila", row.selected.is_some(), row.action.is_some())), if row.action.is_some() { Sense::click() } else { Sense::hover() });
    if let Some(action) = row.action {
        resp.widget_info(|| match row.selected {
            Some(on) => WidgetInfo::selected(Role::Switch, true, on, action),
            None => WidgetInfo::labeled(Role::Button, true, action),
        });
        touched(ui, rect, &resp, accent);
    }
    let p = ui.painter();
    let tile = Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), Vec2::splat(32.0));
    let color = if row.warn { theme::WARN } else if row.live { accent } else { theme::text_dim() };
    p.rect_filled(tile, theme::radius(8.0), if row.live || row.warn { theme::alpha(color, 0.16) } else { theme::white(0.06) });
    components::icon(p, row.glyph, Rect::from_center_size(tile.center(), Vec2::splat(17.0)), color);
    let (x, room) = (tile.right() + 11.0, rect.right() - tile.right() - if row.selected.is_some() { 66.0 } else { 36.0 });
    components::text_fit(p, pos2(x, rect.center().y - 8.0), Align2::LEFT_CENTER, room, row.title, theme::body(13.5), theme::text());
    components::text_fit(p, pos2(x, rect.center().y + 9.0), Align2::LEFT_CENTER, room, row.text, theme::body(11.5), theme::text_dim());
    if let Some(on) = row.selected {
        let track = Rect::from_center_size(pos2(rect.right() - 25.0, rect.center().y), vec2(36.0, 20.0));
        let knob = pos2(if on { track.right() - 10.0 } else { track.left() + 10.0 }, track.center().y);
        let radius = theme::radius(10.0).min(10.0);
        if on {
            p.rect_filled(track, radius, accent);
        } else {
            p.rect(track, radius, theme::white(0.05), Stroke::new(1.2, theme::alpha(theme::text_faint(), 0.8)), StrokeKind::Inside);
        }
        p.rect_filled(Rect::from_center_size(knob, Vec2::splat(12.0)), theme::radius(6.0), if on { theme::bg0() } else { theme::text_dim() });
    }
    resp
}

/// Una barra que se arrastra, se mueve con la rueda y, con el teclado, con las flechas. Devuelve el
/// nivel nuevo si ha cambiado.
fn slider(ui: &Ui, line: Rect, name: &str, level: f32, lit: bool, accent: egui::Color32) -> Option<f32> {
    let track = Rect::from_min_max(pos2(line.left() + 42.0, line.center().y - 2.0), pos2(line.right() - 46.0, line.center().y + 2.0));
    let id = ui.scope_id().with(name);
    let resp = ui.interact(Rect::from_x_y_ranges(track.x_range().expand(9.0), line.y_range()), id, Sense::click_and_drag());
    resp.widget_info(|| WidgetInfo::slider(true, (level * 100.0).round() as f64, name));
    let mut wanted = level;
    if let Some(at) = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on() || resp.clicked()) {
        wanted = (at.x - track.left()) / track.width();
    }
    // Pasos de dos puntos, como la rueda sobre la barra.
    if resp.hovered() {
        wanted += components::wheel_notches(ui) * 0.02;
    }
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        ui.input(|i| {
            wanted += (i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32) * 0.02;
            if i.key_pressed(Key::Home) {
                wanted = 0.0;
            } else if i.key_pressed(Key::End) {
                wanted = 1.0;
            }
        });
    }
    // En puntos enteros: es lo que se enseña y lo que aceptan las pantallas.
    let wanted = (wanted.clamp(0.0, 1.0) * 100.0).round() / 100.0;
    let changed = ((wanted - level) * 100.0).round() != 0.0;
    let level = if changed { wanted } else { level };

    let p = ui.painter();
    let color = if lit { accent } else { theme::text_faint() };
    components::meter(p, track, level, color);
    let knob = pos2(track.left() + track.width() * level, track.center().y);
    let held = resp.hovered() || resp.is_pointer_button_down_on() || resp.has_focus();
    if resp.has_focus() {
        p.circle_stroke(knob, 10.5, Stroke::new(1.5, accent));
    }
    p.circle_filled(knob, if held { 7.5 } else { 6.5 }, if lit { theme::text() } else { theme::text_dim() });
    p.text(pos2(line.right(), line.center().y), Align2::RIGHT_CENTER, format!("{:.0}", level * 100.0), theme::body(13.0), if lit { theme::text() } else { theme::text_faint() });
    changed.then_some(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn months_go_on_across_the_year() {
        assert_eq!(month_from(day(2026, 12, 31), 1), day(2027, 1, 1));
        assert_eq!(month_from(day(2026, 1, 31), -1), day(2025, 12, 1));
        assert_eq!(month_from(day(2026, 1, 31), 1), day(2026, 2, 1), "febrero no tiene 31");
        assert_eq!(month_from(day(2026, 5, 15), 0), day(2026, 5, 1));
        assert_eq!(month_from(day(2026, 5, 15), -29), day(2023, 12, 1));
        assert_eq!(month_from(day(2026, 5, 15), 24), day(2028, 5, 1));
    }

    #[test]
    fn a_second_click_right_after_the_first_counts_too() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(pos2(10.0, 10.0), Vec2::splat(32.0));
        let mut volume = platform::Volume { level: 0.8, muted: false };
        let at = rect.center();
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        // Un equipo lento: cada dibujo se encuentra ya con lo siguiente que ha hecho el ratón.
        for (events, muted) in [(vec![egui::Event::PointerMoved(at)], false), (vec![button(true)], false), (vec![button(false)], true), (vec![button(true)], true), (vec![button(false)], false)] {
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                if speaker(ui, rect, &volume, egui::Color32::WHITE) {
                    volume.muted = !volume.muted;
                }
            });
            out.textures_delta.clear();
            assert_eq!(volume.muted, muted);
        }
    }

    #[test]
    fn weeks_start_on_monday_and_show_the_whole_month() {
        for months in -60..=60 {
            let first = month_from(day(2026, 12, 22), months);
            let days = month_days(first);
            assert_eq!(days[0].weekday(), chrono::Weekday::Mon);
            assert!(days[..7].contains(&first), "el día 1 está en la primera semana");
            let own = days.iter().filter(|d| d.month() == first.month() && d.year() == first.year()).count();
            let leap = first.year() % 4 == 0;
            let expected = match first.month() {
                2 if leap => 29,
                2 => 28,
                4 | 6 | 9 | 11 => 30,
                _ => 31,
            };
            assert_eq!(own, expected, "{first}");
        }
        // Diciembre de 2026 empieza en martes.
        assert_eq!(month_days(day(2026, 12, 1))[1], day(2026, 12, 1));
        assert!(month_days(day(2028, 2, 1)).contains(&day(2028, 2, 29)));
        // 2100 no es bisiesto aunque sea múltiplo de 4.
        assert!(!month_days(day(2100, 2, 1)).iter().any(|d| d.month() == 2 && d.day() == 29));
    }

    #[test]
    fn the_time_left_reads_well() {
        assert_eq!(duration_text(3 * 3600 + 25 * 60 + 40), "3 h 25 min");
        assert_eq!(duration_text(7200), "2 h");
        assert_eq!(duration_text(2400), "40 min");
        assert_eq!(duration_text(20), "1 min");
        assert_eq!(capitalized("miércoles, 16"), "Miércoles, 16");
    }

    #[test]
    fn it_fits_next_to_the_bar_on_any_monitor() {
        let at = |x: i32, width: i32, height: i32, scale: f32| Monitor { x, width, height, scale, ..Monitor::fallback() };
        let monitors = [at(0, 1920, 1080, 1.0), at(1920, 1920, 1080, 1.5), at(-1366, 1366, 768, 1.0), at(0, 1366, 768, 1.25), at(0, 1920, 1080, 2.0), at(0, 1280, 720, 1.5)];
        for monitor in monitors {
            for n in 0..64 {
                let parts = Parts { media: n & 8 != 0, apps: [0, 1, 3, 12][n >> 4], open: n & 3 != 0, brightness: n & 1 != 0, bluetooth: n & 2 != 0, battery: n & 4 != 0 };
                for top in [true, false] {
                    let ([x, y], [w, h]) = (monitor.logical_pos(), monitor.logical_size());
                    let Place { rect, wide, apps, media } = geometry(parts, &monitor, 44.0, top);
                    let folded = geometry(Parts { open: false, ..parts }, &monitor, 44.0, top);
                    assert!(folded.wide == wide && folded.apps == 0, "desplegar no cambia la forma");
                    assert!(folded.media == parts.media && (media || !parts.media || apps > 0));
                    assert!(!parts.open || apps >= parts.apps.min(1), "{monitor:?} {parts:?}: ni una");
                    let free = if top { Rect::from_min_max(pos2(x, y + 44.0), pos2(x + w, y + h)) } else { Rect::from_min_max(pos2(x, y), pos2(x + w, y + h - 44.0)) };
                    assert!(free.contains_rect(rect), "{monitor:?} {parts:?}: {rect:?}");
                    // Pegado a la barra.
                    let gap = if top { rect.top() - free.top() } else { free.bottom() - rect.bottom() };
                    assert!((gap - MARGIN).abs() < 0.01);
                }
            }
        }
    }
}
