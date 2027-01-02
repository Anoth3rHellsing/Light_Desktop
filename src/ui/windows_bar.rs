//! Los botones de las ventanas abiertas: su orden, cuándo se juntan los de una misma aplicación,
//! cómo se arrastran y qué enseñan. Lo que se decide aquí no depende de cómo se dibuja.

use super::bar_menu::Target;
use super::{components, vitral};
use super::switcher::Peek;
use crate::apps::identity::AppRef;
use crate::config::{Config, SameApp};
use crate::platform;
use crate::state::{Progress, ProgressKind, Shared, WinInfo};
use crate::theme;
use eframe::egui::{self, pos2, vec2, Align2, Color32, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const GAP: f32 = 4.0;
const NARROW: f32 = 38.0;
const WIDEST: f32 = 196.0;
/// Con menos ancho que esto el título ya no dice nada: solo el icono.
const TITLED: f32 = 92.0;
/// Y con menos que esto se lee tan poco que es mejor juntar los de una misma aplicación.
const ROOMY: f32 = 124.0;

/// Lo que hay que esperar sobre un botón para ver su miniatura.
const PEEK_AFTER: Duration = Duration::from_millis(400);
/// Con una ya a la vista, para pasar a la de otro botón, y solo si no se va camino de ella: en
/// diagonal se cruzan los botones de al lado.
const PEEK_SWITCH: Duration = Duration::from_millis(120);
/// Lo que aguanta la miniatura desde que el ratón deja el botón: el rato de llegar hasta ella.
const PEEK_LINGER: Duration = Duration::from_millis(400);
/// Con algo a cuestas, lo que hay que pararse para que la ventana venga al frente.
pub const DROP_AFTER: Duration = Duration::from_millis(500);
/// Por debajo de esto es un clic con mal pulso, no un arrastre.
const DRAG_FROM: f32 = 6.0;

// ---------------------------------------------------------------------------
// Orden y grupos
// ---------------------------------------------------------------------------

/// ¿Son de la misma aplicación? Las que no dicen cuál es van por su cuenta.
fn same_app(a: &WinInfo, b: &WinInfo) -> bool {
    a.hwnd == b.hwnd || (!a.app.key.is_empty() && a.app.key == b.app.key)
}

/// Pone al día el orden: las nuevas, detrás de las de su aplicación o al final. Una ventana que
/// falta pero sigue viva (escondida, en otro escritorio) conserva su sitio.
pub fn keep_order(order: &mut Vec<isize>, windows: &[WinInfo], alive: impl Fn(isize) -> bool) {
    order.retain(|h| windows.iter().any(|w| w.hwnd == *h) || alive(*h));
    for win in windows {
        if order.contains(&win.hwnd) {
            continue;
        }
        let last = order.iter().rposition(|h| windows.iter().any(|w| w.hwnd == *h && same_app(w, win)));
        order.insert(last.map_or(order.len(), |at| at + 1), win.hwnd);
    }
}

/// Las ventanas por aplicación, en su orden.
fn group<'a>(order: &[isize], windows: impl Iterator<Item = &'a WinInfo> + Clone) -> Vec<Vec<&'a WinInfo>> {
    let mut groups: Vec<Vec<&WinInfo>> = Vec::new();
    for hwnd in order {
        let Some(win) = windows.clone().find(|w| w.hwnd == *hwnd) else { continue };
        match groups.iter_mut().find(|g| same_app(g[0], win)) {
            Some(g) => g.push(win),
            None => groups.push(vec![win]),
        }
    }
    groups
}

/// Coloca en `order` las ventanas de `new` en ese orden, sin mover las que no están en la lista
/// (las de otra pantalla).
fn reorder(order: &mut [isize], new: &[isize]) {
    let mut next = new.iter();
    for slot in order.iter_mut().filter(|h| new.contains(h)) {
        if let Some(hwnd) = next.next() {
            *slot = *hwnd;
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Button {
    windows: Vec<isize>,
    /// A qué aplicación pertenece: los del mismo número van seguidos.
    group: usize,
}

impl Button {
    /// Lo que la identifica de un fotograma a otro.
    fn key(&self) -> isize {
        self.windows[0]
    }
}

struct Row {
    buttons: Vec<Button>,
    width: f32,
    /// Los que caben; el resto lo dice «+N».
    shown: usize,
}

/// Reparte el hueco: cada ventana con su botón y, si no caben con título, se van fundiendo las
/// aplicaciones con más ventanas hasta que quepan.
fn arrange(groups: &[Vec<isize>], available: f32, mode: SameApp) -> Row {
    let width = |n: usize| ((available - GAP * (n as f32 - 1.0)) / n.max(1) as f32).clamp(NARROW, WIDEST);
    let mut merged: Vec<bool> = groups.iter().map(|g| mode == SameApp::Always && g.len() > 1).collect();
    let count = |merged: &[bool]| groups.iter().zip(merged).map(|(g, m)| if *m { 1 } else { g.len() }).sum::<usize>();
    while mode == SameApp::WhenFull && width(count(&merged)) < ROOMY {
        // A igualdad, por la ventana y no por el sitio: moverlas no cambia cuál se funde.
        let next = (0..groups.len()).filter(|i| !merged[*i] && groups[*i].len() > 1).max_by_key(|i| (groups[*i].len(), groups[*i].iter().min()));
        match next {
            Some(i) => merged[i] = true,
            None => break,
        }
    }
    let mut buttons = Vec::new();
    for (i, windows) in groups.iter().enumerate() {
        if merged[i] {
            buttons.push(Button { windows: windows.clone(), group: i });
        } else {
            buttons.extend(windows.iter().map(|h| Button { windows: vec![*h], group: i }));
        }
    }
    let fits = ((available + GAP) / (NARROW + GAP)).floor() as usize;
    let shown = if buttons.len() > fits { fits.saturating_sub(1) } else { buttons.len() };
    Row { width: width(buttons.len()), shown, buttons }
}

/// Cómo queda la fila con el botón `from` arrastrado hasta `center` (en botones: 0,5 es el centro
/// del primero). Dentro de su aplicación cambia de sitio él solo; fuera, se la lleva entera.
fn dragged(buttons: &[Button], from: usize, center: f32) -> Vec<Button> {
    let own = buttons[from].group;
    let start = buttons.iter().position(|b| b.group == own).unwrap_or(from);
    let mut mine: Vec<Button> = buttons.iter().filter(|b| b.group == own).cloned().collect();
    let end = start + mine.len() - 1;
    let slot = (center.max(0.0).floor() as usize).clamp(start, end);
    let moving = mine.remove(from - start);
    mine.insert(slot - start, moving);

    let mut out: Vec<Button> = Vec::with_capacity(buttons.len());
    let mut mine = Some(mine);
    let mut i = 0;
    while i < buttons.len() {
        let group = buttons[i].group;
        let len = buttons[i..].iter().take_while(|b| b.group == group).count();
        if group != own {
            // Pasa al otro lado al cruzar la mitad de la aplicación vecina.
            let middle = i as f32 + len as f32 / 2.0;
            let stays_before = if i < start { center > middle + 0.5 } else { center > middle - 0.5 };
            if !stays_before {
                out.extend(mine.take().into_iter().flatten());
            }
            out.extend_from_slice(&buttons[i..i + len]);
        }
        i += len;
    }
    out.extend(mine.take().into_iter().flatten());
    out
}

/// El centro de un botón que se arrastra, sin salirse de la fila.
fn keep_in_row(x: f32, left: f32, width: f32, shown: usize) -> f32 {
    let first = left + width / 2.0;
    // Con un solo botón los dos extremos son el mismo, y al redondear pueden salir cruzados.
    x.clamp(first, (first + (width + GAP) * shown.saturating_sub(1) as f32).max(first))
}

/// Qué botón hay en `x`, contando desde el borde izquierdo de la fila.
fn button_at(x: f32, width: f32, shown: usize) -> Option<usize> {
    let slot = ((x + GAP / 2.0) / (width + GAP)).floor();
    (slot >= 0.0 && (slot as usize) < shown).then_some(slot as usize)
}

// ---------------------------------------------------------------------------
// Win+número
// ---------------------------------------------------------------------------

/// Lo que hace un puesto de la barra al llamarlo por su número.
#[derive(Debug, PartialEq)]
enum Turn {
    /// No tiene ventanas: se abre la aplicación.
    Open,
    Bring(isize),
    Minimize(isize),
}

/// Como Windows: trae la ventana usada hace menos; si ya hay una suya delante, pasa a la siguiente o,
/// si es la única, la minimiza. `recent`: todas, de la usada hace menos a la usada hace más.
fn turn(windows: &[isize], front: isize, recent: &[isize]) -> Turn {
    match (windows, windows.iter().position(|w| *w == front)) {
        ([], _) => Turn::Open,
        ([only], Some(_)) => Turn::Minimize(*only),
        (_, Some(at)) => Turn::Bring(windows[(at + 1) % windows.len()]),
        _ => Turn::Bring(recent.iter().copied().find(|w| windows.contains(w)).unwrap_or(windows[0])),
    }
}

impl Shared {
    /// Win+1…9. Los puestos se cuentan como se ven: primero las fijadas y luego los botones de ventana.
    pub fn press_place(self: &Arc<Self>, place: usize) {
        let cfg = self.view_config();
        if !cfg.bar.enabled || place == 0 {
            return;
        }
        let pinned: Vec<(String, String)> = {
            let catalog = self.catalog.read();
            cfg.apps.pinned.iter().filter_map(|id| catalog.get(id)).map(|app| (app.id.clone(), app.target.clone())).collect()
        };
        let app = pinned.get(place - 1);
        let windows = {
            let shell = self.shell.read();
            let monitor = if cfg.bar.all_monitors { platform::cursor_monitor() } else { 0 };
            let taskbar = self.taskbar.lock();
            match app {
                // Las que haya abiertas de esa aplicación, en el orden de sus botones.
                Some((id, target)) => taskbar.order.iter().copied().filter(|h| shell.windows.iter().any(|w| w.hwnd == *h && w.app.is(id, target, &w.exe))).collect(),
                None => match taskbar.buttons.iter().filter(|b| b.monitor == monitor).nth(place - 1 - pinned.len()) {
                    Some(button) => button.windows.clone(),
                    None => return,
                },
            }
        };
        match (turn(&windows, platform::front_id(), &platform::window_order()), app) {
            (Turn::Bring(hwnd), _) => {
                self.close_launcher();
                platform::bring_window(hwnd);
            }
            // Estando delante, esto la minimiza.
            (Turn::Minimize(hwnd), _) => platform::activate_window(hwnd),
            (Turn::Open, Some((id, _))) => {
                self.launch_app(id);
            }
            (Turn::Open, None) => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Qué enseña un botón
// ---------------------------------------------------------------------------

/// Lo peor manda y, de lo que se sabe cuánto lleva, la media.
fn joint_progress(all: impl Iterator<Item = Progress>) -> Option<Progress> {
    let rank = |kind: ProgressKind| match kind {
        ProgressKind::Busy => 0,
        ProgressKind::Normal => 1,
        ProgressKind::Paused => 2,
        ProgressKind::Error => 3,
    };
    let (mut kind, mut sum, mut known) = (None, 0.0, 0);
    for p in all {
        if kind.is_none_or(|k| rank(p.kind) > rank(k)) {
            kind = Some(p.kind);
        }
        if p.kind != ProgressKind::Busy {
            sum += p.value.clamp(0.0, 1.0);
            known += 1;
        }
    }
    kind.map(|kind| Progress { kind, value: if known > 0 { sum / known as f32 } else { 0.0 } })
}

/// El nombre de la aplicación. Si no se conoce, el que ponen sus ventanas («Documento 1 - Word»),
/// si todas acaban igual, o el del programa.
fn group_name(windows: &[&WinInfo]) -> String {
    if !windows[0].app.name.is_empty() {
        return windows[0].app.name.clone();
    }
    let tail = |title: &str| [" - ", " — ", " – "].iter().filter_map(|dash| title.rsplit_once(dash)).map(|(_, end)| end.trim().to_string()).min_by_key(String::len);
    match tail(&windows[0].title) {
        Some(name) if !name.is_empty() && windows.iter().all(|w| tail(&w.title).as_ref() == Some(&name)) => name,
        _ => super::bar::exe_label(&windows[0].exe),
    }
}

// ---------------------------------------------------------------------------
// Cuándo sale la miniatura y cuándo se va
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Hover {
    over: Option<(isize, Instant)>,
    left: Option<Instant>,
    /// Tras un clic la miniatura sobra hasta que el ratón vuelva a entrar.
    muted: Option<isize>,
    /// Abierta con un clic: el segundo la cierra.
    pinned: Option<isize>,
}

impl Hover {
    /// `over`: botón con el ratón encima. `shown`: el de la miniatura a la vista. `inside`: el ratón
    /// está en la propia miniatura; `toward`: va hacia ella. Devuelve cuál toca enseñar y cuándo
    /// volver a mirar.
    fn step(&mut self, now: Instant, over: Option<isize>, shown: Option<isize>, inside: bool, toward: bool) -> (Option<isize>, Option<Duration>) {
        let left_of = |total: Duration, since: Instant| total.checked_sub(now.saturating_duration_since(since)).filter(|d| !d.is_zero());
        let result = match over {
            None => {
                self.over = None;
                self.muted = None;
                if shown.is_none() || inside {
                    self.left = None;
                    (shown, None)
                } else {
                    match left_of(PEEK_LINGER, *self.left.get_or_insert(now)) {
                        Some(wait) => (shown, Some(wait)),
                        None => (None, None),
                    }
                }
            }
            Some(key) => {
                self.left = None;
                if self.muted != Some(key) {
                    self.muted = None;
                }
                let since = match self.over {
                    Some((before, since)) if before == key && !(toward && shown.is_some()) => since,
                    _ => now,
                };
                self.over = Some((key, since));
                if self.muted.is_some() {
                    (None, None)
                } else if shown == Some(key) {
                    (shown, None)
                } else {
                    match left_of(if shown.is_some() { PEEK_SWITCH } else { PEEK_AFTER }, since) {
                        Some(wait) => (shown, Some(wait)),
                        None => (Some(key), None),
                    }
                }
            }
        };
        if result.0 != self.pinned {
            self.pinned = None;
        }
        result
    }

    /// Con el menú abierto no se enseña ninguna, ni al cerrarlo hasta que el ratón vuelva a entrar.
    fn hush(&mut self, over: Option<isize>) {
        *self = Hover { muted: over, ..Default::default() };
    }

    /// Clic en un botón fundido: la lista, ya; con ella abierta por otro clic, fuera.
    fn toggle(&mut self, key: isize, now: Instant) {
        if self.pinned == Some(key) {
            self.muted = Some(key);
        } else {
            self.pinned = Some(key);
            self.muted = None;
            self.over = Some((key, now.checked_sub(PEEK_AFTER).unwrap_or(now)));
        }
    }
}

/// Pararse un rato encima de una ventana (o de su botón) con algo a cuestas.
#[derive(Default)]
pub struct Dwell {
    over: Option<(isize, Instant)>,
}

impl Dwell {
    /// Devuelve la ventana que hay que traer y cuándo volver a mirar. Mientras no esté delante se
    /// insiste: Windows no siempre deja a la primera que un programa que no es el activo la traiga.
    pub fn step(&mut self, now: Instant, over: Option<isize>, front: isize) -> (Option<isize>, Option<Duration>) {
        let Some(key) = over else {
            self.over = None;
            return (None, None);
        };
        let since = match self.over {
            Some((before, since)) if before == key => since,
            _ => now,
        };
        self.over = Some((key, since));
        if front == key {
            return (None, None);
        }
        match DROP_AFTER.checked_sub(now.saturating_duration_since(since)).filter(|d| !d.is_zero()) {
            Some(wait) => (None, Some(wait)),
            None => {
                self.over = Some((key, now));
                (Some(key), Some(DROP_AFTER))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------

/// Lo que comparten las barras de todas las pantallas.
#[derive(Default)]
pub struct Taskbar {
    order: Vec<isize>,
    /// Lo que hay dibujado, en píxeles de pantalla (para las pruebas).
    pub buttons: Vec<Shown>,
    pub cards: Vec<(isize, [i32; 4])>,
    /// Dónde está la ventana de las miniaturas.
    pub peek: Option<[i32; 4]>,
}

pub struct Shown {
    pub monitor: usize,
    pub exe: String,
    pub app: Arc<AppRef>,
    pub windows: Vec<isize>,
    pub rect: [i32; 4],
}

struct Drag {
    key: isize,
    /// Del centro del botón a donde se agarró.
    grab: f32,
    from: Pos2,
    moved: bool,
    /// Mayús al pulsar: si dibujar tarda, al soltar puede que ya no lo esté.
    shift: bool,
}

#[derive(Default)]
pub struct WindowsUi {
    hover: Hover,
    drop: Dwell,
    drag: Option<Drag>,
    /// Altura del ratón en el fotograma anterior.
    last_y: Option<f32>,
    /// Insignias ya subidas a la GPU, con su versión.
    badges: HashMap<isize, (u64, egui::TextureHandle)>,
}

/// De puntos de esta ventana a píxeles de pantalla, y al revés.
pub struct Pixels {
    scale: f32,
    origin: Pos2,
}

impl Pixels {
    pub fn of(ui: &egui::Ui) -> Pixels {
        Pixels { scale: ui.ctx().pixels_per_point(), origin: ui.input(|i| i.viewport().inner_rect).map_or(Pos2::ZERO, |r| r.min) }
    }

    pub fn rect(&self, r: Rect) -> [i32; 4] {
        let at = |v: f32, o: f32| ((o + v) * self.scale).round() as i32;
        [at(r.left(), self.origin.x), at(r.top(), self.origin.y), at(r.right(), self.origin.x), at(r.bottom(), self.origin.y)]
    }

    pub fn point(&self, [x, y]: [i32; 2]) -> Pos2 {
        pos2(x as f32 / self.scale - self.origin.x, y as f32 / self.scale - self.origin.y)
    }
}

fn badge_texture(ui: &egui::Ui, state: &mut WindowsUi, hwnd: isize, version: u64) -> Option<egui::TextureId> {
    if state.badges.get(&hwnd).map(|(v, _)| *v) != Some(version) {
        let image = platform::window_badge(hwnd)?;
        let pixels = egui::ColorImage::from_rgba_premultiplied([image.width as usize, image.height as usize], &image.rgba);
        let texture = ui.ctx().load_texture(format!("badge-{hwnd}"), pixels, egui::TextureOptions::LINEAR);
        state.badges.insert(hwnd, (version, texture));
    }
    state.badges.get(&hwnd).map(|(_, texture)| texture.id())
}

/// El progreso, de fondo y con una raya abajo: se lee también sin título.
fn paint_progress(ui: &egui::Ui, r: Rect, progress: Progress, accent: Color32, playing: bool) {
    let color = match progress.kind {
        ProgressKind::Busy | ProgressKind::Normal => accent,
        ProgressKind::Paused => theme::WARN,
        ProgressKind::Error => theme::BAD,
    };
    let radius = theme::radius(6.0);
    let line = Rect::from_min_max(pos2(r.left(), r.bottom() - 2.5), r.max);
    // Recortado, para que las esquinas del relleno sean las del botón.
    let part = |from: f32, to: f32| {
        let x = |v: f32| r.left() + r.width() * v.clamp(0.0, 1.0);
        ui.painter().with_clip_rect(Rect::from_x_y_ranges(x(from)..=x(to), r.y_range()).intersect(ui.clip_rect()))
    };
    ui.painter().with_clip_rect(line.intersect(ui.clip_rect())).rect_filled(r, radius, theme::white(0.10));
    let (from, to) = if progress.kind == ProgressKind::Busy {
        // Sin saber cuánto falta: un tramo que va pasando. Quieto si no toca animar.
        let still = playing || !theme::motion() || !platform::animations_enabled();
        let t = if still { 0.5 } else { (ui.input(|i| i.time) / 1.8).fract() as f32 };
        if !still {
            // Sin gráfica cada fotograma cuesta de verdad.
            ui.ctx().request_repaint_after(Duration::from_millis(if theme::software_drawing() { 400 } else { 90 }));
        }
        (t * 1.3 - 0.3, t * 1.3)
    } else {
        part(0.0, progress.value).rect_filled(r, radius, theme::alpha(color, 0.15));
        // Que se vea que hay algo aunque acabe de empezar.
        (0.0, progress.value.max(0.04))
    };
    let bright = part(from, to);
    bright.with_clip_rect(bright.clip_rect().intersect(line)).rect_filled(r, radius, theme::alpha(color, 0.9));
}

/// Dibuja los botones entre `x` y `right`.
#[allow(clippy::too_many_arguments)]
pub fn draw(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut WindowsUi, monitor: usize, bar: Rect, left: f32, right: f32, cfg: &Config, playing: bool, mut light: Option<&mut vitral::Light>) {
    let accent = theme::accent(cfg.accent);
    let top_bar = cfg.bar.position == crate::config::BarPosition::Top;
    let now = Instant::now();
    let shell = shared.shell.read().clone();
    // Con una barra por monitor, cada una enseña las ventanas que tiene delante.
    let per_monitor = cfg.bar.all_monitors && cfg.bar.windows_per_monitor && shell.monitors.len() > 1;
    let windows = shell.windows.iter().filter(|w| !per_monitor || w.monitor == monitor);
    let order = {
        let mut taskbar = shared.taskbar.lock();
        keep_order(&mut taskbar.order, &shell.windows, platform::window_alive);
        taskbar.order.clone()
    };
    state.badges.retain(|hwnd, _| shell.windows.iter().any(|w| w.hwnd == *hwnd && w.badge != 0));
    let groups: Vec<Vec<isize>> = group(&order, windows).iter().map(|g| g.iter().map(|w| w.hwnd).collect()).collect();
    let available = (right - left).max(0.0);
    // El dock solo muestra iconos. Evitar que se agrupen por falta de sitio para títulos.
    let total = groups.iter().map(Vec::len).sum::<usize>();
    let all_fit = total as f32 * vitral::PITCH <= available + GAP;
    let mode = if light.is_some() && all_fit && cfg.bar.same_app == SameApp::WhenFull { SameApp::Never } else { cfg.bar.same_app };
    let mut row = if available > 40.0 { arrange(&groups, available, mode) } else { Row { buttons: Vec::new(), width: NARROW, shown: 0 } };
    if cfg.bar.dock { row.width = row.width.min(if light.is_some() { vitral::PITCH - GAP } else { 46.0 }); }
    let visible = row.buttons.iter().take(row.shown).map(|b| b.windows.len()).sum::<usize>();
    let compact = row.width < TITLED;
    let step = row.width + GAP;
    let cell = |x: f32, w: f32| Rect::from_min_max(pos2(x, bar.top() + 6.0), pos2(x + w, bar.bottom() - 6.0));
    let at_slot = |i: usize| cell(left + step * i as f32, row.width);
    // Se puede acertar en todo el alto de la barra, también en el borde mismo de la pantalla.
    let reach = |r: Rect| Rect::from_min_max(pos2(r.left() - GAP / 2.0, bar.top()), pos2(r.right() + GAP / 2.0, bar.bottom()));

    // Si ni apretadas caben todas, un botón dice cuántas faltan y las enseña.
    if total > visible && available > 40.0 {
        let r = cell(right - NARROW, NARROW);
        let resp = ui.interact(reach(r), ui.scope_id().with("mas-ventanas"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} ventanas más", total - visible)));
        super::bar::hover_fill(ui, r, resp.hovered(), resp.is_pointer_button_down_on());
        ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("+{}", total - visible), theme::bold(13.0), theme::text());
        if resp.clicked() {
            shared.switcher_show(monitor);
        }
    }

    // --- Arrastre de un botón ---
    // Se lee de lo que ha pasado, no de lo que hay ahora: si el equipo va lento, pulsar y salir
    // corriendo cae en el mismo fotograma y egui lo daría por empezado en otro botón.
    let (pointer, down, press, release) = ui.input(|i| {
        let (mut press, mut release) = (None, false);
        for event in &i.events {
            match event {
                egui::Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers } => (press, release) = (Some((*pos, modifiers.shift)), false),
                egui::Event::PointerButton { button: PointerButton::Primary, pressed: false, .. } => release = true,
                _ => {}
            }
        }
        (i.pointer.latest_pos(), i.pointer.primary_down(), press, release)
    });
    if let Some((from, shift)) = press {
        let under = button_at(from.x - left, row.width, row.shown).filter(|_| bar.contains(from));
        state.drag = under.map(|i| Drag { key: row.buttons[i].key(), grab: from.x - at_slot(i).center().x, from, moved: false, shift });
    } else if !down && !release {
        state.drag = None;
    }
    let dragging = state.drag.as_ref().and_then(|d| row.buttons.iter().take(row.shown).position(|b| b.key() == d.key));
    if dragging.is_none() {
        state.drag = None; // la ventana se ha cerrado por el camino
    }
    let mut center = 0.0;
    if let (Some(drag), Some(at)) = (state.drag.as_mut(), pointer) {
        drag.moved |= (at.x - drag.from.x).abs() > DRAG_FROM;
        center = keep_in_row(at.x - drag.grab, left, row.width, row.shown);
    }
    let moving = dragging.filter(|_| state.drag.as_ref().is_some_and(|d| d.moved));
    let preview = match moving {
        Some(from) => dragged(&row.buttons, from, (center - left + GAP / 2.0) / step),
        None => row.buttons.clone(),
    };

    // --- Algo que se arrastra desde otro programa ---
    let pixels = Pixels::of(ui);
    let carried = platform::drag_over(&platform::bar_title(monitor)).map(|at| pixels.point(at));
    let carried_over = carried.and_then(|at| button_at(at.x - left, row.width, row.shown)).map(|i| row.buttons[i].clone());

    let mut over = None;
    let mut shown = Vec::with_capacity(row.shown);
    // El que se arrastra, el último: va por encima de los demás.
    let mut slots: Vec<usize> = (0..row.shown.min(preview.len())).collect();
    let moving_key = moving.map(|i| row.buttons[i].key());
    slots.sort_by_key(|i| Some(preview[*i].key()) == moving_key);
    for slot in slots {
        let button = &preview[slot];
        let key = button.key();
        let wins: Vec<&WinInfo> = button.windows.iter().filter_map(|h| shell.windows.iter().find(|w| w.hwnd == *h)).collect();
        let Some(first) = wins.first() else { continue };
        let merged = wins.len() > 1;
        let id = ui.scope_id().with(("win", key));
        let lifted = Some(key) == moving_key;
        let home = at_slot(slot);
        let r = if lifted {
            Rect::from_center_size(pos2(center, home.center().y), home.size())
        } else {
            // Mientras se arrastra, las demás se apartan deslizándose.
            let time = if moving.is_some() && theme::motion() && platform::animations_enabled() { 0.12 } else { 0.0 };
            home.translate(vec2(ui.ctx().animate_value_with_time(id.with("x"), home.left(), time) - home.left(), 0.0))
        };
        let resp = ui.interact(reach(r), id, Sense::click());
        let title = if merged { group_name(&wins) } else { first.title.clone() };
        let front = wins.iter().find(|w| w.hwnd == shell.foreground && !w.minimized);
        let active = front.is_some();
        let minimized = wins.iter().all(|w| w.minimized);
        let attention = !active && wins.iter().any(|w| w.attention);
        resp.widget_info(|| {
            let name = if merged { format!("{title}, {} ventanas", wins.len()) } else { title.clone() };
            egui::WidgetInfo::selected(egui::Role::Button, true, active, name)
        });

        let painter = ui.painter().clone();
        let radius = theme::radius(6.0);
        if lifted {
            painter.rect(r, radius, theme::mix(theme::panel(), Color32::WHITE, 0.10), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
        }
        let hot = resp.hovered() && moving.is_none() || carried_over.as_ref().is_some_and(|b| b.key() == key);
        if active && !lifted && light.is_none() {
            painter.rect_filled(r, radius, theme::white(0.09));
        } else if attention {
            // Pide atención: un latido ámbar, como el botón que parpadea en la barra de Windows.
            let still = playing || !theme::motion();
            let pulse = if still { 1.0 } else { 0.5 + 0.5 * (ui.input(|i| i.time) * 3.2).sin() as f32 };
            painter.rect(r, radius, theme::alpha(theme::WARN, 0.14 + 0.16 * pulse), Stroke::new(1.0, theme::alpha(theme::WARN, 0.55 + 0.35 * pulse)), StrokeKind::Inside);
            if !still {
                ui.ctx().request_repaint_after(super::rest(Duration::from_millis(50), Duration::MAX));
            }
        } else if light.is_none() {
            super::bar::hover_fill(ui, r, hot, resp.is_pointer_button_down_on());
        }
        if carried_over.as_ref().is_some_and(|b| b.key() == key) {
            painter.rect_stroke(r, radius, Stroke::new(1.0, theme::alpha(accent, 0.8)), StrokeKind::Inside);
        }
        if let Some(progress) = joint_progress(wins.iter().filter_map(|w| w.progress)) {
            paint_progress(ui, r, progress, accent, playing);
        }

        let cy = r.center().y;
        let icon = first.app.icon(&first.exe);
        let mut hue = accent;
        let icon_rect = if let Some(lens) = light.as_deref_mut() {
            hue = shared.icons.hue(icon).unwrap_or(accent);
            lens.tile(ui, r, hue, active, resp.is_pointer_button_down_on() && !lifted)
        } else {
            let lift = if cfg.bar.dock { super::glass::lift(ui, resp.id, hot) } else { 0.0 };
            let size = if cfg.bar.dock { 26.0 + lift * 6.0 } else { 18.0 };
            Rect::from_center_size(if compact { r.center() - vec2(0.0, lift * 4.0) } else { pos2(r.left() + 17.0, cy) }, vec2(size, size))
        };
        let tint = if minimized { theme::text_faint() } else { theme::text_dim() };
        components::app_icon(&painter, shared, icon, &first.app.label(&first.exe), icon_rect, tint);
        if let Some(win) = wins.iter().find(|w| w.badge != 0) {
            if let Some(texture) = badge_texture(ui, state, win.hwnd, win.badge) {
                let at = Rect::from_center_size(icon_rect.right_bottom() - vec2(1.0, 2.0), vec2(12.0, 12.0));
                painter.image(texture, at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
        let mut text_right = r.right() - 8.0;
        if merged {
            // Cuántas hay dentro: al final del título o, sin él, en la esquina del icono.
            let galley = painter.layout_no_wrap(wins.len().to_string(), theme::bold(if compact { 10.0 } else { 11.0 }), if active { theme::text() } else { theme::text_dim() });
            let size = vec2((galley.size().x + 8.0).max(if compact { 13.0 } else { 17.0 }), if compact { 13.0 } else { 17.0 });
            let at = if compact { icon_rect.right_top() + vec2(2.0, 0.0) } else { pos2(r.right() - 8.0 - size.x / 2.0, cy) };
            let pill = Rect::from_center_size(at, size);
            painter.rect(pill, theme::radius(size.y / 2.0), if compact { theme::mix(theme::panel(), Color32::WHITE, 0.16) } else { theme::white(0.09) }, Stroke::NONE, StrokeKind::Inside);
            painter.galley(pill.center() - galley.size() / 2.0, galley, theme::text());
            text_right = pill.left() - 4.0;
        }
        if !compact {
            let color = if active || attention { theme::text() } else if minimized { theme::text_faint() } else { theme::text_dim() };
            components::text_fit(&painter, pos2(r.left() + 32.0, cy), Align2::LEFT_CENTER, text_right - r.left() - 32.0, &title, theme::body(12.5), color);
        }
        // Marca en el borde que toca la pantalla: activa = línea de acento; abierta = punto (dos si son varias).
        let mark_y = if light.is_some() { bar.bottom() - 5.0 } else if top_bar { bar.bottom() - 1.5 } else { bar.top() + 1.5 };
        let mark = |dx: f32, w: f32, color: Color32| {
            painter.rect_filled(Rect::from_center_size(pos2(r.center().x + dx, mark_y), vec2(w, 2.5)), 1.0, color);
        };
        if active {
            mark(0.0, 22.0, hue);
        } else if attention {
            mark(0.0, 22.0, theme::WARN);
        } else if merged && !minimized {
            mark(-4.0, 5.0, theme::white(0.28));
            mark(4.0, 5.0, theme::white(0.28));
        } else if !minimized {
            mark(0.0, 5.0, theme::white(0.28));
        }

        // --- Ratón ---
        if resp.contains_pointer() {
            over = Some(key);
        }
        // Pulsado mucho rato pero sin moverlo sigue siendo un clic.
        let still = release && state.drag.as_ref().is_some_and(|d| d.key == key && !d.moved);
        let target = Target::Windows(button.windows.clone());
        if resp.contains_pointer() && ui.input(|i| i.pointer.button_pressed(PointerButton::Secondary)) {
            shared.expect_menu(&target, &first.app, &first.exe);
        }
        let clicked = resp.clicked() || (still && resp.contains_pointer());
        if (clicked || resp.secondary_clicked()) && shared.just_closed_menu(&target) {
            // El segundo clic solo cierra el menú que abrió el primero.
        } else if resp.secondary_clicked() {
            shared.open_menu(monitor, r.center().x, target, &first.app, &first.exe);
        } else if clicked && state.drag.as_ref().is_some_and(|d| d.key == key && d.shift) {
            state.hover.muted = Some(key);
            shared.open_another(&first.app);
        } else if clicked {
            if merged {
                state.hover.toggle(key, now);
            } else {
                state.hover.muted = Some(key);
                platform::activate_window(key);
            }
        }
        if resp.middle_clicked() && !merged {
            // En uno fundido se cierran de una en una, desde sus miniaturas.
            platform::close_window(key);
        }
        shown.push(Shown { monitor, exe: first.exe.clone(), app: first.app.clone(), windows: button.windows.clone(), rect: pixels.rect(r) });
    }
    if release {
        if moving.is_some() {
            let new: Vec<isize> = preview.iter().flat_map(|b| b.windows.iter().copied()).collect();
            reorder(&mut shared.taskbar.lock().order, &new);
            state.hover.muted = moving_key;
            ui.ctx().request_repaint();
        }
        state.drag = None;
    }
    shown.sort_by_key(|b| b.rect[0]);
    {
        let mut taskbar = shared.taskbar.lock();
        taskbar.buttons.retain(|b| b.monitor != monitor && b.monitor < shell.monitors.len());
        taskbar.buttons.extend(shown);
    }

    // --- Traer al frente la ventana sobre la que se para lo arrastrado ---
    let single = carried_over.as_ref().filter(|b| b.windows.len() == 1).map(Button::key);
    let (fire, drop_wait) = state.drop.step(now, single, shell.foreground);
    if let Some(hwnd) = fire {
        platform::bring_window(hwnd);
    }

    // --- Miniaturas ---
    if carried.is_some() {
        // Con algo a cuestas solo hacen falta las de un botón fundido, para elegir cuál.
        over = carried_over.filter(|b| b.windows.len() > 1).map(|b| b.key());
    }
    // La ventana que daba nombre al grupo puede haberse cerrado.
    let current = |hwnd: isize| row.buttons.iter().find(|b| b.windows.contains(&hwnd)).map(Button::key);
    let before = shared.peek.lock().as_ref().filter(|p| p.monitor == monitor).and_then(|p| p.wins.iter().find_map(|w| current(w.hwnd)));
    // Se le pregunta a Windows dónde está el ratón: con el equipo lento, los avisos de que ha salido
    // de la barra o de que ha entrado en las miniaturas llegan tarde, y se cambiaba a las del botón
    // que solo había cruzado.
    let real = platform::cursor_at();
    let within = |[left, top, right, bottom]: [i32; 4], [x, y]: [i32; 2]| x >= left && x < right && y >= top && y < bottom;
    if real.is_some_and(|at| !within(pixels.rect(bar), at)) {
        over = None;
    }
    let told = shared.peek_hover.load(std::sync::atomic::Ordering::Relaxed);
    let inside = match (real, shared.taskbar.lock().peek) {
        (Some(at), Some(peek)) => within(peek, at),
        _ => told,
    };
    let y = real.map(|at| pixels.point(at)).or(carried).or(pointer).map(|at| if top_bar { at.y } else { -at.y });
    let toward = matches!((state.last_y, y), (Some(before), Some(now)) if now > before);
    state.last_y = y;
    let menu = shared.menu.lock().is_some();
    if menu {
        state.hover.hush(over);
    }
    let (key, wait) = if moving.is_some() || menu { (None, None) } else { state.hover.step(now, over, before, inside, toward) };
    // Si las miniaturas aún no saben que tienen el ratón, tampoco avisarán de que se va.
    let wait = wait.or((inside && !told && key.is_some()).then_some(PEEK_LINGER));
    let peek = key.and_then(|key| {
        let slot = row.buttons.iter().take(row.shown).position(|b| b.key() == key)?;
        let wins = row.buttons[slot].windows.iter().filter_map(|h| shell.windows.iter().find(|w| w.hwnd == *h)).cloned().collect();
        Some(Peek { wins, monitor, x: at_slot(slot).center().x })
    });
    shared.set_peek(monitor, peek);
    for wait in [wait, drop_wait].into_iter().flatten() {
        ui.ctx().request_repaint_after(wait);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(hwnd: isize, exe: &str) -> WinInfo {
        let exe = format!("C:\\{exe}.exe");
        let app = Arc::new(crate::apps::identity::resolve(&Default::default(), &Default::default(), &exe));
        WinInfo { hwnd, title: format!("{hwnd} - {exe}"), exe, app, ..Default::default() }
    }

    fn groups(order: &[isize], windows: &[WinInfo]) -> Vec<Vec<isize>> {
        group(order, windows.iter()).iter().map(|g| g.iter().map(|w| w.hwnd).collect()).collect()
    }

    fn keys(buttons: &[Button]) -> Vec<isize> {
        buttons.iter().flat_map(|b| b.windows.clone()).collect()
    }

    #[test]
    fn a_new_window_joins_its_app() {
        let mut order = Vec::new();
        let mut windows = vec![win(1, "a"), win(2, "b")];
        keep_order(&mut order, &windows, |_| false);
        windows.insert(0, win(3, "A"));
        keep_order(&mut order, &windows, |_| false);
        assert_eq!(order, [1, 3, 2]);
        // Al cerrarse la primera, su aplicación no pierde el sitio.
        windows.retain(|w| w.hwnd != 1);
        keep_order(&mut order, &windows, |_| false);
        assert_eq!(order, [3, 2]);
        // Una que se esconde un rato vuelve a donde estaba.
        keep_order(&mut order, &windows[1..], |_| true);
        keep_order(&mut order, &windows, |_| true);
        assert_eq!(order, [3, 2]);
        assert_eq!(groups(&[1, 2, 3], &[win(1, "a"), win(2, "b"), win(3, "a")]), [vec![1, 3], vec![2]]);
    }

    #[test]
    fn windows_that_do_not_say_their_app_stay_apart() {
        let windows = [win(1, "ApplicationFrameHost"), win(2, "ApplicationFrameHost"), WinInfo { hwnd: 3, ..Default::default() }, WinInfo { hwnd: 4, ..Default::default() }];
        assert_eq!(groups(&[1, 2, 3, 4], &windows).len(), 4);
    }

    #[test]
    fn apps_merge_only_when_titles_do_not_fit() {
        let groups = [vec![1, 2, 3], vec![4], vec![5, 6]];
        let count = |available: f32, mode| arrange(&groups, available, mode).buttons.len();
        assert_eq!(count(1200.0, SameApp::WhenFull), 6);
        assert_eq!(count(1200.0, SameApp::Always), 3);
        // Primero la que más tiene; con eso ya caben.
        let row = arrange(&groups, 520.0, SameApp::WhenFull);
        assert_eq!(row.buttons.iter().map(|b| b.windows.len()).collect::<Vec<_>>(), [3, 1, 1, 1]);
        assert!(row.width >= ROOMY);
        assert_eq!(count(300.0, SameApp::WhenFull), 3);
        assert_eq!(count(150.0, SameApp::Never), 6);
        // Nunca se sale del hueco, quepan o no.
        for available in (50..900).step_by(7) {
            for mode in [SameApp::WhenFull, SameApp::Always, SameApp::Never] {
                let row = arrange(&groups, available as f32, mode);
                let used = row.shown as f32 * (row.width + GAP) - GAP + if row.shown < row.buttons.len() { NARROW + GAP } else { 0.0 };
                assert!(used <= available as f32 + 0.1, "{available}: {used}");
            }
        }
    }

    #[test]
    fn the_menu_keeps_the_pictures_away() {
        let (start, mut hover) = (Instant::now(), Hover::default());
        let at = |ms: u64| start + Duration::from_millis(ms);
        hover.step(at(0), Some(1), None, false, false);
        hover.hush(Some(1));
        // Cerrado el menú con el ratón aún en el botón, tampoco salen de golpe.
        assert_eq!(hover.step(at(5000), Some(1), None, false, false), (None, None));
        hover.step(at(5100), None, None, false, false);
        hover.step(at(5200), Some(1), None, false, false);
        assert_eq!(hover.step(at(5200) + PEEK_AFTER, Some(1), None, false, false).0, Some(1));
    }

    #[test]
    fn dragging_reorders_apps_and_windows() {
        // a a | b | c c c
        let row = arrange(&[vec![1, 2], vec![3], vec![4, 5, 6]], 2000.0, SameApp::Never).buttons;
        let to = |from: usize, center: f32| keys(&dragged(&row, from, center));
        assert_eq!(to(0, 0.5), [1, 2, 3, 4, 5, 6]);
        assert_eq!(to(0, 1.6), [2, 1, 3, 4, 5, 6], "dentro de su aplicación, él solo");
        assert_eq!(to(2, 1.8), [1, 2, 3, 4, 5, 6], "aún no ha cruzado la mitad");
        assert_eq!(to(2, 1.4), [3, 1, 2, 4, 5, 6]);
        assert_eq!(to(2, 4.2), [1, 2, 4, 5, 6, 3]);
        assert_eq!(to(5, 0.5), [6, 4, 5, 1, 2, 3], "fuera, con toda la aplicación");
        // Un botón fundido se mueve con todo lo que lleva dentro.
        let row = arrange(&[vec![1, 2], vec![3], vec![4, 5, 6]], 2000.0, SameApp::Always).buttons;
        assert_eq!(keys(&dragged(&row, 0, 2.5)), [3, 4, 5, 6, 1, 2]);
        assert_eq!(keys(&dragged(&row, 2, -3.0)), [4, 5, 6, 1, 2, 3]);
        // Nunca se pierde ninguno.
        for from in 0..3 {
            for center in -2..10 {
                let mut all = keys(&dragged(&row, from, center as f32 / 2.0));
                all.sort();
                assert_eq!(all, [1, 2, 3, 4, 5, 6]);
            }
        }
    }

    #[test]
    fn reordering_one_screen_leaves_the_others_alone() {
        let mut order = vec![1, 10, 2, 11, 3];
        reorder(&mut order, &[3, 1, 2]);
        assert_eq!(order, [3, 10, 1, 11, 2]);
    }

    #[test]
    fn the_button_under_a_point() {
        assert_eq!(button_at(0.0, 100.0, 3), Some(0));
        assert_eq!(button_at(103.0, 100.0, 3), Some(1));
        assert_eq!(button_at(311.0, 100.0, 3), None);
        assert_eq!(button_at(-10.0, 100.0, 3), None);
    }

    #[test]
    fn a_number_brings_cycles_and_minimizes() {
        let recent = [9, 3, 1, 2];
        assert_eq!(turn(&[], 9, &recent), Turn::Open);
        assert_eq!(turn(&[1, 2, 3], 9, &recent), Turn::Bring(3), "la usada hace menos");
        assert_eq!(turn(&[1, 2, 3], 3, &recent), Turn::Bring(1), "y luego, por orden");
        assert_eq!(turn(&[1, 2, 3], 1, &recent), Turn::Bring(2));
        assert_eq!(turn(&[1], 1, &recent), Turn::Minimize(1));
        assert_eq!(turn(&[7], 9, &recent), Turn::Bring(7), "aunque Windows no la cuente entre las recientes");
    }

    #[test]
    fn a_group_shows_the_worst_and_the_average() {
        let p = |kind, value| Progress { kind, value };
        assert_eq!(joint_progress([].into_iter()), None);
        let mix = joint_progress([p(ProgressKind::Normal, 0.2), p(ProgressKind::Busy, 0.9), p(ProgressKind::Paused, 0.6)].into_iter()).unwrap();
        assert_eq!(mix.kind, ProgressKind::Paused);
        assert!((mix.value - 0.4).abs() < 1e-5);
        assert_eq!(joint_progress([p(ProgressKind::Busy, 0.0)].into_iter()).unwrap().kind, ProgressKind::Busy);
    }

    #[test]
    fn the_name_of_a_group_comes_from_its_titles() {
        let named = |title: &str| WinInfo { title: title.into(), exe: "C:\\winword.exe".into(), ..Default::default() };
        assert_eq!(group_name(&[&named("Uno - copia - Word"), &named("Dos — Word")]), "Word");
        assert_eq!(group_name(&[&named("Uno - Word"), &named("Opciones")]), "Winword");
    }

    #[test]
    fn the_preview_waits_and_survives_the_trip() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut hover = Hover::default();
        assert_eq!(hover.step(at(0), Some(1), None, false, false), (None, Some(PEEK_AFTER)));
        assert_eq!(hover.step(at(400), Some(1), None, false, false).0, Some(1));
        // Rozar el botón de al lado camino de la miniatura no la cambia; pararse en él, sí.
        assert_eq!(hover.step(at(450), Some(2), Some(1), false, false).0, Some(1));
        assert_eq!(hover.step(at(600), Some(2), Some(1), false, false).0, Some(2));
        // En diagonal hacia la miniatura se puede tardar lo que haga falta.
        assert_eq!(hover.step(at(610), Some(3), Some(2), false, true).0, Some(2));
        assert_eq!(hover.step(at(690), Some(3), Some(2), false, true).0, Some(2));
        // Por el hueco entre la barra y la miniatura aguanta, y dentro se queda.
        assert_eq!(hover.step(at(700), None, Some(2), false, false).0, Some(2));
        assert_eq!(hover.step(at(900), None, Some(2), true, false), (Some(2), None));
        assert_eq!(hover.step(at(9000), None, Some(2), false, false).0, Some(2));
        assert_eq!(hover.step(at(9000 + 400), None, Some(2), false, false).0, None);
    }

    #[test]
    fn a_click_opens_the_list_and_another_closes_it() {
        let t0 = Instant::now() + Duration::from_secs(5);
        let mut hover = Hover::default();
        assert_eq!(hover.step(t0, Some(1), None, false, false).0, None);
        hover.toggle(1, t0);
        assert_eq!(hover.step(t0, Some(1), None, false, false).0, Some(1));
        hover.toggle(1, t0);
        assert_eq!(hover.step(t0, Some(1), Some(1), false, false).0, None);
        // Hasta que el ratón sale y vuelve a entrar no reaparece.
        assert_eq!(hover.step(t0 + Duration::from_secs(9), Some(1), None, false, false).0, None);
        hover.step(t0 + Duration::from_secs(10), None, None, false, false);
        hover.step(t0 + Duration::from_secs(11), Some(1), None, false, false);
        assert_eq!(hover.step(t0 + Duration::from_secs(12), Some(1), None, false, false).0, Some(1));
    }

    #[test]
    fn stopping_over_a_button_brings_its_window() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut dwell = Dwell::default();
        assert_eq!(dwell.step(at(0), Some(1), 9).0, None);
        assert_eq!(dwell.step(at(300), Some(2), 9).0, None);
        assert_eq!(dwell.step(at(700), Some(2), 9).0, None);
        assert_eq!(dwell.step(at(800), Some(2), 9).0, Some(2));
        // Si no ha venido, se insiste; en cuanto está delante, ya no.
        assert_eq!(dwell.step(at(900), Some(2), 9).0, None);
        assert_eq!(dwell.step(at(1300), Some(2), 9).0, Some(2));
        assert_eq!(dwell.step(at(5000), Some(2), 2), (None, None));
        dwell.step(at(5100), None, 9);
        assert_eq!(dwell.step(at(5200), Some(2), 9).1, Some(DROP_AFTER));
    }

    #[test]
    fn a_dragged_button_stays_in_the_row_wherever_it_starts() {
        for i in 0..20_000 {
            let left = 60.0 + i as f32 * 0.0713;
            for shown in [0, 1, 3] {
                let first = left + WIDEST / 2.0;
                let end = keep_in_row(f32::MAX, left, WIDEST, shown);
                assert_eq!(keep_in_row(0.0, left, WIDEST, shown), first);
                assert!((end - first - (WIDEST + GAP) * shown.saturating_sub(1) as f32).abs() < 0.01);
            }
        }
    }
}
