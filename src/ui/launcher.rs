//! El Director: lanzador a pantalla completa con pestañas.
//! DIRECTOR (inicio) · BIBLIOTECA (apps por categoría) · AGENTES · DISPOSITIVO · OPTIMIZAR · AJUSTES.
//! Aquí están la ventana, su cabecera y el teclado; cada pestaña, en `launcher/`, y las dos últimas, en
//! `optimize.rs` y `settings.rs`.

use super::components::{self, Icon};
use super::keys::{self, named, Grid, Press};
use super::settings::note;
use super::{cards, desktop, jump, solid, wallpaper};
use crate::apps::{self, normalize, Source, CATEGORIES};
use crate::calc;
use crate::config::{Config, WallpaperStyle};
use crate::search;
use crate::state::{Shared, Tab};
use crate::system::{self, health, Sampling};
use crate::theme;
use crate::widgets::AgentStatus;
use eframe::egui::accesskit::Role;
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, Key, Modifiers, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, UiBuilder};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod agents;
mod device;
mod director;
mod library;
mod onboarding;
mod power;
mod tiles;
use agents::*;
use device::tab_device;
use director::tab_director;
use library::{app_count, tab_library};
use onboarding::onboarding;
use power::power_menu;
use tiles::*;

const NAV_H: f32 = 76.0;
const FOOT_H: f32 = 40.0;
/// Hueco del botón de sesión y energía, a la derecha del buscador.
const POWER_W: f32 = 46.0;

/// Cómo se reparte la cabecera: en un monitor estrecho o muy ampliado no cabe todo.
struct NavFit {
    /// ¿Cabe el nombre junto al logo?
    brand: bool,
    search: f32,
    /// Tamaño de las letras de las pestañas y lo que ocupa cada una así.
    size: f32,
    tabs: Vec<f32>,
    gap: f32,
    /// Dónde empiezan las pestañas.
    start: f32,
}

/// Las pestañas van centradas si pueden y, si no, entre el logo y el buscador. Cuando ni así caben,
/// ceden por este orden el nombre, las letras, el ancho del buscador y el hueco entre pestañas: nada
/// se pisa. `measure` dice lo que ocupan con un tamaño de letra.
fn nav_fit(width: f32, side: f32, brand: f32, measure: impl Fn(f32) -> Vec<f32>) -> NavFit {
    let (mut size, mut tabs) = (13.0, measure(13.0));
    let gaps = (tabs.len() as f32 - 1.0).max(1.0);
    let ideal = (width * 0.22).clamp(170.0, 300.0);
    let left = |named: bool| side + if named { 32.0 + brand + 26.0 } else { 20.0 + 24.0 };
    let room = |named: bool, search: f32| width - side - POWER_W - search - 26.0 - left(named);
    let least = |tabs: &[f32]| tabs.iter().sum::<f32>() + 14.0 * gaps;
    let named = room(true, ideal.min(200.0)) >= least(&tabs);
    while !named && room(false, 150.0) < least(&tabs) && size > 10.5 {
        size -= 0.5;
        tabs = measure(size);
    }
    let search = (ideal + room(named, ideal) - least(&tabs)).clamp(60.0, ideal);
    let sum: f32 = tabs.iter().sum();
    let gap = ((room(named, search) - sum) / gaps).clamp(0.0, 44.0);
    let total = sum + gap * gaps;
    let start = ((width - total) / 2.0).min(left(named) + room(named, search) - total).max(left(named));
    NavFit { brand: named, search, size, tabs, gap, start }
}

pub struct LauncherUi {
    opened_seen: Option<Instant>,
    placed: bool,
    place_tries: u32,
    had_focus: bool,
    /// Lo que tarda un fotograma cuando el equipo no llega a la cadencia (0 si llega).
    frame_cost: f64,
    last_pause: f64,
    /// Fotogramas lentos seguidos: al llegar a `SLOW_LIMIT` se para el movimiento.
    slow_frames: u32,
    system_motion: bool,
    search: String,
    category: Option<&'static str>,
    show_hidden: bool,
    inspected: Option<String>,
    first_result: Option<First>,
    /// Intro llegó antes que los resultados: se abre lo primero que aparezca de esta búsqueda.
    open_when_found: Option<String>,
    /// La cuenta que se acaba de copiar.
    answer_copied: Option<(String, Instant)>,
    /// Teclas de este dibujo, en su orden, y las que esperan al siguiente (ver `keys`).
    presses: Vec<Press>,
    pending: Vec<egui::Event>,
    /// Dónde estaba el teclado al acabar el dibujo anterior y si era un campo de texto.
    last_focus: Option<(egui::Id, bool)>,
    /// A dónde baja la flecha desde el buscador, y las rejillas de esta pestaña.
    entry: Option<egui::Id>,
    grids: Vec<Grid>,
    power_layer: Option<egui::LayerId>,
    /// De dónde se viene, para que Escape vuelva: pestaña y categoría.
    trail: Vec<(Tab, Option<&'static str>)>,
    searched_from: Option<Tab>,
    time: f64,
    last_frame: Instant,
    image: Option<(String, Option<egui::TextureHandle>)>,
    copied: Option<(&'static str, Instant)>,
    /// Cuándo se miraron los hooks instalados en Claude Code y si pasan por un shell.
    hooks_checked: Option<(Instant, bool)>,
    pub quit_hold: f32,
    /// Menú de sesión y energía: abierto, y qué acción se está manteniendo pulsada y cuánto.
    power_open: bool,
    power_hold: Option<(crate::platform::PowerAction, f32)>,
    pub system_message: Option<(String, bool)>,
    /// Estado del modo shell; se relee del registro cada pocos segundos, no en cada fotograma.
    pub shell_status: Option<(Instant, crate::shell::Status)>,
    pub shell_ui: super::shell_settings::ShellUi,
    pub token_input: String,
    pub token_open: bool,
    pub settings: super::settings::Section,
    optimize: super::optimize::OptimizeUi,
    onboarding_autostart: bool,
    onboarding_hide_taskbar: bool,
    onboarding_low_end: bool,
}

impl Default for LauncherUi {
    fn default() -> Self {
        Self {
            opened_seen: None,
            placed: false,
            place_tries: 0,
            had_focus: false,
            frame_cost: 0.0,
            last_pause: FRAME_PAUSE,
            slow_frames: 0,
            system_motion: true,
            search: String::new(),
            category: None,
            show_hidden: false,
            inspected: None,
            first_result: None,
            open_when_found: None,
            answer_copied: None,
            presses: Vec::new(),
            pending: Vec::new(),
            last_focus: None,
            entry: None,
            grids: Vec::new(),
            power_layer: None,
            trail: Vec::new(),
            searched_from: None,
            time: 0.0,
            last_frame: Instant::now(),
            image: None,
            copied: None,
            hooks_checked: None,
            quit_hold: 0.0,
            power_open: false,
            power_hold: None,
            system_message: None,
            shell_status: None,
            shell_ui: Default::default(),
            token_input: String::new(),
            token_open: false,
            settings: Default::default(),
            optimize: Default::default(),
            onboarding_autostart: true,
            onboarding_hide_taskbar: true,
            onboarding_low_end: false,
        }
    }
}

/// Lo que abre Intro desde el buscador.
#[derive(Clone, PartialEq, Debug)]
enum First {
    Answer(calc::Answer),
    App(String),
    Hit(search::Hit),
}

impl LauncherUi {
    /// Salta a otra pestaña dejando apuntado de dónde se viene, para que Escape vuelva.
    fn jump(&mut self, shared: &Shared, from: Tab, to: Tab) {
        self.trail.push((from, self.category));
        shared.ui.lock().launcher_tab = to;
    }
}

fn search_id() -> egui::Id {
    egui::Id::unique("director-buscar")
}

fn section_title(p: &Painter, pos: Pos2, title: &str, accent: Color32) {
    p.rect_filled(Rect::from_center_size(pos2(pos.x + 1.5, pos.y), vec2(3.0, 11.0)), 1.0, accent);
    components::caps(p, pos2(pos.x + 12.0, pos.y), Align2::LEFT_CENTER, title, 11.0, theme::text_dim());
}

/// Cadencia de las animaciones del Director.
const FRAME_PAUSE: f64 = 0.033;
const SLOW_LIMIT: u32 = 25;

/// Cuánto esperar hasta el siguiente fotograma. En un equipo lento (o sin gráfica) dibujar el
/// Director puede tardar más que su cadencia; sin un respiro entre fotogramas Windows, que
/// reparte el repintado de arriba abajo, no llegaría nunca a las ventanas de debajo (la barra).
fn next_pause(frame_cost: &mut f64, last_pause: &mut f64, dt: f64) -> f64 {
    if dt > *last_pause + 0.008 {
        *frame_cost = dt.min(0.5);
    } else {
        *frame_cost *= 0.9;
    }
    *last_pause = FRAME_PAUSE.max(*frame_cost * 1.3);
    *last_pause
}

/// Apunta las teclas de este dibujo, en su orden, y aparta las que se resuelven al final
/// (`answer_keys`). Con un menú abierto manda el menú.
fn listen(ui: &mut egui::Ui, state: &mut LauncherUi) {
    let ctx = ui.ctx().clone();
    state.presses.clear();
    let mut waiting = std::mem::take(&mut state.pending);
    if egui::Popup::is_any_open(&ctx) {
        ui.input_mut(|i| i.events.splice(0..0, waiting).for_each(drop));
        return;
    }
    let mut later = Vec::new();
    let focus = ctx.memory(|m| m.focused());
    let (typing, in_search) = (ctx.text_edit_focused(), focus == Some(search_id()));
    // Un deslizador se mueve con las flechas de lado; un campo de texto, también.
    let sideways = !in_search && focus.is_some_and(|id| ctx.read_response(id).is_some_and(|r| r.sense.senses_drag() && !state.power_open));
    let mut presses = Vec::new();
    let mut typed = String::new();
    let mut erased = false;
    ui.input_mut(|i| {
        waiting.append(&mut i.events);
        // Escape cambia lo que hay (borra, vuelve): lo que se teclea detrás espera al dibujo siguiente.
        // Si no, un «Escape» y una palabra seguidos se borrarían juntos.
        let plain = |event: &egui::Event, wanted| matches!(event, egui::Event::Key { key, pressed: true, modifiers, .. } if modifiers.is_none() && *key == wanted);
        if let Some(at) = waiting.iter().position(|event| plain(event, Key::Escape)) {
            let (typed, rest): (Vec<_>, Vec<_>) = waiting.drain(at + 1..).partition(|event| matches!(event, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Paste(_)));
            later = typed;
            waiting.extend(rest);
        }
        waiting.retain(|event| match event {
            egui::Event::Key { key, pressed: true, modifiers, .. } if modifiers.is_none() => match key {
                key if keys::is_arrow(*key) => {
                    let mine = !(sideways && matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End));
                    if mine {
                        presses.push(Press::Move(*key));
                    }
                    true
                }
                // Si solo es un Intro sobre algo enfocado, egui ya lo cuenta como un clic.
                Key::Enter if in_search || focus.is_none() || !presses.is_empty() => {
                    presses.push(Press::Enter);
                    false
                }
                Key::Escape => {
                    presses.push(Press::Escape);
                    true
                }
                Key::Backspace if !typing && (!typed.is_empty() || !state.search.is_empty()) => {
                    if typed.pop().is_none() {
                        state.search.pop();
                    }
                    erased = true;
                    presses.push(Press::Text);
                    false
                }
                _ => true,
            },
            egui::Event::Text(text) | egui::Event::Paste(text) => {
                // El espacio pulsa lo que tiene el foco, salvo en mitad de una palabra.
                if typing || (text.trim().is_empty() && typed.is_empty()) {
                    if in_search {
                        presses.push(Press::Text);
                    }
                    return true;
                }
                typed.push_str(text);
                presses.push(Press::Text);
                false
            }
            _ => true,
        });
        i.events = waiting;
    });
    if !later.is_empty() {
        state.pending = later;
        ctx.request_repaint();
    }
    if !typed.is_empty() || erased {
        // Escribir desde cualquier sitio busca: el texto va al buscador, con el cursor detrás.
        state.search.push_str(&typed);
        ctx.memory_mut(|m| m.request_focus(search_id()));
        let mut edit = egui::text_edit::TextEditState::load(&ctx, search_id()).unwrap_or_default();
        edit.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(state.search.chars().count()))));
        edit.store(&ctx, search_id());
    }
    if presses.iter().any(|p| matches!(p, Press::Move(_))) {
        // Las flechas las lleva `answer_keys`: egui movería el foco por su cuenta.
        ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    }
    if !presses.is_empty() {
        state.open_when_found = None;
    }
    state.presses = presses;
}

/// Resuelve las teclas apuntadas. `true`: se ha abierto o cerrado algo y no hay más que dibujar.
fn answer_keys(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, tab: Tab, content: Rect, power_button: Rect) -> bool {
    let ctx = ui.ctx().clone();
    let presses = std::mem::take(&mut state.presses);
    let before = ctx.memory(|m| m.focused());
    if state.open_when_found.as_deref() == Some(state.search.trim()) {
        if let Some(first) = state.first_result.clone() {
            state.open_when_found = None;
            open_first(&ctx, shared, state, first);
            return true;
        }
    }
    let mut at = before;
    if !presses.is_empty() {
        let layer = state.power_layer.unwrap_or(ui.layer_id());
        let mut spots = keys::spots(ui, layer);
        if state.power_layer.is_some() {
            spots.extend(keys::spots(ui, ui.layer_id()).into_iter().filter(|s| s.rect == power_button));
        }
        // La entrada de cada pestaña es lo primero que se puede abrir; donde no se dice, lo primero.
        let entry = match state.power_layer {
            Some(_) => spots.first().map(|s| s.id),
            None => state.entry.or_else(|| spots.iter().find(|s| s.rect.top() >= content.top()).map(|s| s.id)),
        };
        let mut rest = presses.into_iter();
        while let Some(press) = rest.next() {
            match press {
                Press::Text => at = Some(search_id()),
                Press::Move(key) => {
                    let from = at.filter(|id| *id != search_id());
                    // De la fila de arriba se baja siempre al principio de la pestaña.
                    let above = state.power_layer.is_none() && key == Key::ArrowDown && spots.iter().any(|s| Some(s.id) == from && s.rect.bottom() < content.top());
                    match from {
                        _ if above => at = entry.or(at),
                        None if key == Key::ArrowDown || at.is_none() => at = entry.or(at),
                        None => {}
                        Some(id) => match keys::step(&spots, &state.grids, id, key) {
                            Some(next) => at = Some(next),
                            None if key == Key::ArrowUp && state.power_layer.is_none() => at = Some(search_id()),
                            None => {}
                        },
                    }
                }
                Press::Enter if at.is_none() || at == Some(search_id()) => {
                    if state.search.trim().is_empty() {
                        continue;
                    }
                    match state.first_result.clone() {
                        Some(first) => {
                            let stays = matches!(first, First::Answer(_));
                            open_first(&ctx, shared, state, first);
                            if !stays {
                                return true;
                            }
                        }
                        None => state.open_when_found = Some(state.search.trim().to_string()),
                    }
                }
                Press::Enter => {
                    // Se pulsa en el dibujo siguiente, cuando el foco ya está ahí; lo demás espera.
                    state.pending.push(keys::enter());
                    let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
                    state.pending.extend(rest.by_ref().filter_map(|p| match p {
                        Press::Move(k) => Some(key(k)),
                        Press::Enter => Some(key(Key::Enter)),
                        Press::Escape => Some(key(Key::Escape)),
                        Press::Text => None,
                    }));
                    ctx.request_repaint();
                }
                Press::Escape => {
                    let left_field = state.last_focus.take().is_some_and(|(id, text)| text && id != search_id());
                    if state.power_open {
                        state.power_open = false;
                        state.power_hold = None;
                        at = keys::spots(ui, ui.layer_id()).iter().find(|s| s.rect == power_button).map(|s| s.id);
                    } else if left_field {
                        // Escape en un campo solo sale del campo.
                    } else if !state.search.is_empty() {
                        state.search.clear();
                        at = Some(search_id());
                    } else if tab == Tab::Optimize && state.optimize.back() {
                    } else if let Some((from, category)) = state.trail.pop() {
                        state.category = category;
                        shared.ui.lock().launcher_tab = from;
                        at = Some(search_id());
                    } else {
                        shared.close_launcher();
                        return true;
                    }
                    ctx.request_repaint();
                }
            }
        }
    }
    if at != before {
        if let Some(id) = at {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        ctx.request_repaint();
    }
    state.last_focus = at.map(|id| (id, egui::text_edit::TextEditState::load(&ctx, id).is_some()));
    false
}

pub fn draw(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi) {
    let ctx = ui.ctx().clone();
    let cfg = shared.view_config();
    let accent = theme::accent(cfg.accent);
    let full = ui.max_rect();

    // Ya se pidió cerrar: la ventana se esconde ya y desaparece en la siguiente vuelta de la
    // barra, que es su dueña. Aquí no se pide repintar el Director: Windows reparte el repintado
    // de arriba abajo y, con el Director encima, la barra no llegaría nunca a cerrarlo.
    if !shared.ui.lock().launcher_open {
        super::thumb::forget(&ctx);
        crate::platform::hide_launcher();
        shared.repaint_bar();
        crate::platform::give_bar_a_turn();
        return;
    }
    // Y mientras está abierto, que la barra no se quede sin su turno.
    if shared.ui_beat.bar_starving() {
        shared.ui_beat.turns_given.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        crate::platform::give_bar_a_turn();
    }

    // --- Estado al abrir -----------------------------------------------------------------
    let (opened, onboarding_mode, mut tab, wanted_category, focus_search) = {
        let mut u = shared.ui.lock();
        (u.launcher_opened, u.onboarding, u.launcher_tab, u.library_category.take(), std::mem::take(&mut u.focus_search))
    };
    if state.opened_seen != Some(opened) {
        state.opened_seen = Some(opened);
        state.placed = false;
        state.place_tries = 0;
        state.had_focus = false;
        state.search.clear();
        state.searched_from = None;
        state.trail.clear();
        state.pending.clear();
        state.last_focus = None;
        state.open_when_found = None;
        state.answer_copied = None;
        state.inspected = None;
        state.quit_hold = 0.0;
        state.power_open = false;
        state.power_hold = None;
        state.slow_frames = 0;
        state.system_motion = crate::platform::animations_enabled();
    }
    if let Some(category) = wanted_category {
        state.category = Some(category);
    }
    if let Some(section) = shared.ui.lock().settings_section.take() {
        state.settings = section;
    }
    if !state.placed && state.place_tries < 40 {
        let target = {
            let monitor = shared.ui.lock().launcher_monitor;
            let shell = shared.shell.read();
            shell.monitors.get(monitor).or(shell.monitors.first()).cloned()
        };
        state.placed = target.map_or(true, |monitor| crate::platform::place_launcher(&monitor));
        state.place_tries += 1;
        ctx.request_repaint();
    }

    let real_dt = state.last_frame.elapsed();
    shared.ui_beat.director_frames.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    shared.ui_beat.director_ms.store(real_dt.as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
    let dt = real_dt.as_secs_f64().min(0.25);
    state.last_frame = Instant::now();
    state.time += dt;
    let mut pause = Duration::from_secs_f64(next_pause(&mut state.frame_cost, &mut state.last_pause, dt));
    if theme::low_end() {
        // Nada se mueve solo: se dibuja al tocar algo, y cada tanto por las cifras que cambian.
        let changing = onboarding_mode || matches!(tab, Tab::Device | Tab::Optimize);
        pause = super::rest(pause, Duration::from_secs(if changing { 2 } else { 60 }));
        (state.frame_cost, state.slow_frames) = (0.0, 0);
    }
    // Si el equipo no llega (sin gráfica, máquina virtual), todo se queda quieto hasta volver a abrir.
    state.slow_frames = if state.frame_cost > 0.09 { state.slow_frames + 1 } else { state.slow_frames.min(SLOW_LIMIT).saturating_sub((state.slow_frames < SLOW_LIMIT) as u32) };
    theme::set_motion(cfg.motion && state.system_motion && state.slow_frames < SLOW_LIMIT);

    // --- Teclado y cierre ----------------------------------------------------------------
    let (close_requested, focused) = ui.input(|i| (i.viewport().close_requested(), i.viewport().focused));
    if focused == Some(true) {
        state.had_focus = true;
    }
    if !onboarding_mode {
        let lost_focus = cfg!(windows) && state.had_focus && focused == Some(false);
        if close_requested || lost_focus {
            shared.close_launcher();
            return;
        }
        listen(ui, state);
        let step = ui.input_mut(|i| {
            if i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab) || i.consume_key(Modifiers::NONE, Key::PageUp) {
                -1
            } else if i.consume_key(Modifiers::CTRL, Key::Tab) || i.consume_key(Modifiers::NONE, Key::PageDown) {
                1
            } else {
                0
            }
        });
        if step != 0 {
            let index = Tab::ALL.iter().position(|t| *t == tab).unwrap_or(0) as i32;
            tab = Tab::ALL[(index + step).rem_euclid(Tab::ALL.len() as i32) as usize];
            shared.ui.lock().launcher_tab = tab;
            state.trail.clear();
            state.searched_from = None;
        }
    }

    // --- Fondo: el mismo del escritorio, atenuado -------------------------------------------
    let bg = ui.painter().clone();
    let image = if cfg.desktop.wallpaper == WallpaperStyle::Image {
        desktop::wallpaper_image(&ctx, &mut state.image, &cfg.desktop.image_path)
    } else {
        state.image = None;
        None
    };
    wallpaper::paint(&bg, full, &wallpaper::Scene { style: cfg.desktop.wallpaper, accent, time: state.time, energy: 0.0, dim: theme::backdrop_dim(cfg.desktop.wallpaper), image, facts: wallpaper::facts(shared, &cfg) });

    // Entrada: fundido y un pequeño ascenso.
    let appear = ctx.animate_value_with_time(ui.scope_id().with(("appear", opened)), 1.0, theme::secs(0.16));
    ui.multiply_opacity(appear.max(0.05));
    let p = ui.painter().clone();

    let tiles = collect_tiles(shared, &cfg);
    if onboarding_mode {
        onboarding(ui, shared, state, full, accent, &tiles);
        ctx.request_repaint_after(pause);
        return;
    }

    let side = (full.width() * 0.04).clamp(28.0, 72.0);

    // --- Navegación ---------------------------------------------------------------------------
    let nav = Rect::from_min_size(full.min, vec2(full.width(), NAV_H));
    components::header_surface(&p, nav);
    components::icon(&p, Icon::Logo, Rect::from_center_size(pos2(nav.left() + side + 10.0, nav.center().y), vec2(20.0, 20.0)), accent);
    let ghost = p.with_clip_rect(Rect::NOTHING);
    let caps_w = |label: &str, size: f32| components::caps(&ghost, pos2(0.0, 0.0), Align2::LEFT_CENTER, label, size, theme::text()).width();
    let fit = nav_fit(full.width(), side, caps_w("LightDesktop", 12.5), |size| Tab::ALL.iter().map(|t| caps_w(t.label(), size) + 4.0).collect());
    let (search_w, tab_gap, size, widths) = (fit.search, fit.gap, fit.size, fit.tabs);
    if fit.brand {
        components::caps(&p, pos2(nav.left() + side + 32.0, nav.center().y), Align2::LEFT_CENTER, "LightDesktop", 12.5, theme::text());
    }
    let mut tx = nav.left() + fit.start;
    for (candidate, w) in Tab::ALL.iter().zip(&widths) {
        let grow = (tab_gap / 2.0).min(12.0);
        let rect = Rect::from_min_size(pos2(tx - grow, nav.top() + 14.0), vec2(w + grow * 2.0, NAV_H - 28.0));
        let resp = ui.interact(rect, ui.scope_id().with(("tab", candidate.label())), Sense::click());
        let selected = *candidate == tab;
        named(&resp, Role::Tab, candidate.name());
        ctx.accesskit_node_builder(resp.id, |node| node.set_selected(selected));
        let color = if selected || resp.hovered() || resp.has_focus() { theme::text() } else { theme::text_dim() };
        let text = components::caps(&p, pos2(rect.center().x, nav.center().y), Align2::CENTER_CENTER, candidate.label(), size, color);
        if selected {
            let (l, r) = (ctx.animate_value_with_time(ui.scope_id().with("marca-i"), text.left(), theme::secs(0.16)), ctx.animate_value_with_time(ui.scope_id().with("marca-d"), text.right(), theme::secs(0.16)));
            p.rect_filled(Rect::from_min_max(pos2(l, nav.bottom() - 2.0), pos2(r, nav.bottom())), 1.0, accent);
        }
        if resp.clicked() {
            tab = *candidate;
            shared.ui.lock().launcher_tab = tab;
            state.trail.clear();
            state.searched_from = None;
        }
        tx += w + tab_gap;
    }

    let search = Rect::from_min_size(pos2(nav.right() - side - POWER_W - search_w, nav.center().y - 18.0), vec2(search_w, 36.0));
    let in_search = ctx.memory(|m| m.has_focus(search_id()));
    p.rect(search, theme::radius(8.0), theme::alpha(theme::panel(), 0.85), if in_search { Stroke::new(1.5, accent) } else { Stroke::new(1.0, theme::line_hi()) }, StrokeKind::Inside);
    components::icon(&p, Icon::Search, Rect::from_center_size(pos2(search.left() + 18.0, search.center().y), vec2(13.0, 13.0)), theme::text_dim());
    let field = Rect::from_min_max(pos2(search.left() + 34.0, search.top() + 4.0), pos2(search.right() - 8.0, search.bottom() - 4.0));
    let hint = if search_w < 230.0 { "Buscar…" } else { "Buscar apps, archivos, ajustes…" };
    let response = ui
        .scope_builder(UiBuilder::new().max_rect(field).layout(egui::Layout::left_to_right(Align::Center)), |ui| {
            let hint = egui::RichText::new(hint).color(theme::text_dim());
            ui.add(egui::TextEdit::singleline(&mut state.search).id(search_id()).hint_text(hint).frame(egui::Frame::NONE).desired_width(f32::INFINITY).font(theme::body(14.0)).align(egui::Align2::LEFT_CENTER).min_size(vec2(0.0, field.height())))
        })
        .inner;
    ctx.accesskit_node_builder(search_id(), |node| node.set_label("Buscar aplicaciones, archivos y ajustes"));
    if focus_search {
        response.request_focus();
    }
    // Escribir busca, se esté donde se esté; borrarlo todo vuelve a donde se estaba.
    if !state.search.trim().is_empty() {
        if state.searched_from.is_none() {
            state.searched_from = Some(tab);
        }
        if (response.changed() || state.presses.contains(&Press::Text)) && tab != Tab::Library {
            tab = Tab::Library;
            shared.ui.lock().launcher_tab = tab;
        }
    } else if let Some(from) = state.searched_from.take() {
        tab = from;
        shared.ui.lock().launcher_tab = tab;
    }

    // --- Contenido ---------------------------------------------------------------------------
    let content = Rect::from_min_max(pos2(full.left() + side, nav.bottom() + 24.0 + (1.0 - appear) * 10.0), pos2(full.right() - side, full.bottom() - FOOT_H - 18.0));
    state.entry = None;
    state.grids.clear();
    match tab {
        Tab::Director => tab_director(ui, shared, state, &cfg, content, accent, &tiles),
        Tab::Library => tab_library(ui, shared, state, content, accent, &tiles),
        Tab::Agents => tab_agents(ui, shared, state, &cfg, content, accent),
        Tab::Device => tab_device(ui, shared, content, accent),
        Tab::Optimize => super::optimize::tab(ui, shared, &mut state.optimize, content, accent, state.time),
        Tab::Settings => {
            // Ajustes trabaja con lo guardado, no con lo que LowEnd simplifica.
            let stored = shared.config.read().clone();
            super::settings::tab(ui, shared, state, &stored, content, accent)
        }
    }

    // --- Sesión y energía: encima de todo lo demás ---------------------------------------------
    let power_button = Rect::from_min_size(pos2(nav.right() - side - 36.0, nav.center().y - 18.0), vec2(36.0, 36.0));
    power_menu(ui, shared, state, power_button, accent);

    // --- Las teclas de este dibujo, ahora que se sabe qué hay en pantalla --------------------------
    if answer_keys(ui, shared, state, tab, content, power_button) {
        return;
    }
    // Dónde está el teclado: un anillo alrededor de lo que tiene el foco.
    if let Some(focused) = ctx.memory(|m| m.focused()).filter(|id| *id != search_id()).and_then(|id| ctx.read_response(id)) {
        let ring = focused.rect.expand(2.0).intersect(full.shrink(2.0));
        // Lo que asoma a medias de una lista no pinta su anillo sobre lo de alrededor.
        let clip = if content.contains(focused.rect.center()) { content.expand(8.0) } else { full };
        components::focus_ring(&ctx.layer_painter(focused.layer_id).with_clip_rect(clip), ring, accent);
    }

    // --- Pie: atajos y estado -----------------------------------------------------------------
    let foot = Rect::from_min_max(pos2(full.left(), full.bottom() - FOOT_H), full.max);
    p.hline(full.x_range(), foot.top(), Stroke::new(1.0, theme::line()));
    let mut fx = foot.left() + side;
    // Como shell, la tecla Windows es la del Director.
    let director_key = if crate::platform::shortcuts::Keys::of(&cfg, crate::platform::is_shell()).wants(crate::platform::shortcuts::WIN) { "Win" } else { "Ctrl+Alt+Espacio" };
    let port = shared.mcp_port.load(Ordering::Relaxed);
    let status = format!(
        "{} · MCP {} · v{}",
        app_count(tiles.iter().filter(|t| !t.hidden).count()),
        if port == 0 { "apagado".to_string() } else { format!("127.0.0.1:{port}") },
        env!("CARGO_PKG_VERSION")
    );
    let status = p.text(pos2(foot.right() - side, foot.center().y), Align2::RIGHT_CENTER, status, theme::body(11.5), theme::text_faint());
    let escape = if state.power_open || !state.search.is_empty() || !state.trail.is_empty() { "Volver" } else { "Cerrar" };
    for (key, label) in [("Esc", escape), ("Flechas", "Moverse"), ("Intro", "Abrir"), ("Ctrl+Tab", "Pestaña"), ("Clic derecho", "Opciones"), (director_key, "Director")] {
        let key_galley = p.layout_no_wrap(key.to_string(), theme::body(11.0), theme::text_dim());
        // Lo que no cabe no se pinta encima del estado.
        let label_galley = p.layout_no_wrap(label.to_string(), theme::body(11.5), theme::text_faint());
        if fx + key_galley.size().x + label_galley.size().x + 40.0 > status.left() {
            break;
        }
        let key_rect = Rect::from_min_size(pos2(fx, foot.center().y - 10.0), key_galley.size() + vec2(12.0, 6.0));
        p.rect(key_rect, theme::radius(4.0), theme::white(0.05), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
        p.galley(key_rect.min + vec2(6.0, 3.0), key_galley, theme::text_dim());
        let at = pos2(key_rect.right() + 7.0, foot.center().y - label_galley.size().y / 2.0);
        fx = at.x + label_galley.size().x + 22.0;
        p.galley(at, label_galley, theme::text_faint());
    }
    ctx.request_repaint_after(pause);
}

#[cfg(test)]
mod pause_tests {
    use super::*;

    #[test]
    fn a_fast_machine_keeps_the_cadence_and_a_slow_one_gets_gaps() {
        let (mut cost, mut last) = (0.0, FRAME_PAUSE);
        for _ in 0..20 {
            assert_eq!(next_pause(&mut cost, &mut last, 0.033), FRAME_PAUSE);
        }
        // Cada fotograma tarda 80 ms: tiene que haber esperas más largas que eso.
        let (mut cost, mut last, mut dt, mut gaps) = (0.0, FRAME_PAUSE, 0.08f64, 0);
        for _ in 0..40 {
            let pause = next_pause(&mut cost, &mut last, dt);
            if pause > 0.08 {
                gaps += 1;
            }
            dt = pause.max(0.08);
        }
        assert!(gaps >= 10, "solo {gaps} respiros");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::UiStyle;

    #[test]
    fn the_header_never_overlaps_itself() {
        let measure = |size: f32| [88.0f32, 104.0, 84.0, 112.0, 98.0, 82.0].iter().map(|w| w * size / 13.0).collect::<Vec<_>>();
        for width in [820.0f32, 960.0, 1093.0, 1280.0, 1707.0, 1920.0, 2560.0, 3840.0] {
            let side = (width * 0.04).clamp(28.0, 72.0);
            let fit = nav_fit(width, side, 118.0, measure);
            let logo = side + if fit.brand { 32.0 + 118.0 } else { 20.0 };
            let end = fit.start + fit.tabs.iter().sum::<f32>() + fit.gap * 5.0;
            assert!(fit.start >= logo + 20.0, "{width}: las pestañas pisan el logo");
            assert!(end <= width - side - POWER_W - fit.search - 20.0, "{width}: las pestañas pisan el buscador");
        }
        let wide = nav_fit(1920.0, 72.0, 118.0, measure);
        assert!(wide.brand && wide.search == 300.0 && wide.gap == 44.0 && wide.size == 13.0);
    }

    /// Dibuja una pantalla del Director sin ventana y devuelve dónde ha quedado un texto.
    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, find: &str, draw: &mut dyn FnMut(&mut egui::Ui, Rect)) -> Option<Rect> {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0));
        let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| draw(ui, screen.shrink2(vec2(60.0, 80.0))));
        out.textures_delta.clear();
        fn search(shape: &egui::Shape, find: &str) -> Option<Rect> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == find => Some(t.visual_bounding_rect()),
                egui::Shape::Vec(v) => v.iter().find_map(|s| search(s, find)),
                _ => None,
            }
        }
        out.shapes.iter().find_map(|s| search(&s.shape, find))
    }

    fn click(ctx: &egui::Context, text: &str, draw: &mut dyn FnMut(&mut egui::Ui, Rect)) {
        frame(ctx, vec![], text, draw);
        let at = frame(ctx, vec![], text, draw).unwrap_or_else(|| panic!("no se ve «{text}»")).center();
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(ctx, vec![egui::Event::PointerMoved(at)], text, draw);
        frame(ctx, vec![button(true)], text, draw);
        frame(ctx, vec![button(false)], text, draw);
    }

    #[test]
    fn what_is_clicked_in_settings_is_kept() {
        std::env::set_var("LIGHTDESKTOP_DATA_DIR", std::env::temp_dir().join(format!("ld-ajustes-test-{}", std::process::id())));
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let shared = Arc::new(Shared::new(Config::default(), true));
        let mut state = LauncherUi::default();
        let mut draw = |ui: &mut egui::Ui, content: Rect| {
            let cfg = shared.config.read().clone();
            super::super::settings::tab(ui, &shared, &mut state, &cfg, content, theme::accent(cfg.accent));
        };
        assert_eq!(shared.config.read().style, UiStyle::Lumen);
        click(&ctx, UiStyle::Graphite.label(), &mut draw);
        assert_eq!(shared.config.read().style, UiStyle::Graphite);
        let before = serde_json::to_value(&shared.config.read().performance).unwrap();
        click(&ctx, "Rendimiento", &mut draw);
        click(&ctx, "No medir", &mut draw);
        assert_ne!(serde_json::to_value(&shared.config.read().performance).unwrap(), before);
    }

    /// Lo que cuesta lo nuevo, para que no se dispare sin que nadie lo note.
    /// Un equipo lento junta varias teclas en un dibujo: cuentan todas y en su orden.
    #[test]
    fn what_is_typed_after_escape_is_not_erased_with_it() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut state = LauncherUi { search: "15% de 80".into(), ..Default::default() };
        let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let frame = |state: &mut LauncherUi, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                listen(ui, state);
                ui.add(egui::TextEdit::singleline(&mut state.search).id(search_id())).request_focus();
            });
            out.textures_delta.clear();
            std::mem::take(&mut state.presses)
        };
        frame(&mut state, vec![]);
        let text = |t: &str| egui::Event::Text(t.into());
        assert_eq!(frame(&mut state, vec![key(Key::Escape), text("no"), text("ve"), key(Key::Enter)]), [Press::Escape]);
        assert_eq!(state.search, "15% de 80");
        // Lo que hace `answer_keys` con ese Escape.
        state.search.clear();
        assert_eq!(frame(&mut state, vec![text("dades")]), [Press::Text, Press::Text, Press::Enter, Press::Text]);
        assert_eq!(state.search, "novedades");
    }

    #[test]
    fn the_solids_are_cheap() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0));
        let cost = |draw: &dyn Fn(&Painter, f64)| {
            let mut best = f64::MAX;
            for i in 0..30 {
                let started = Instant::now();
                let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| draw(ui.painter(), i as f64 * 0.1));
                out.textures_delta.clear();
                ctx.tessellate(out.shapes, 1.0);
                best = best.min(started.elapsed().as_secs_f64() * 1000.0);
            }
            best
        };
        let empty = cost(&|_, _| {});
        let nine = cost(&|p, t| {
            for (i, c) in CATEGORIES.iter().enumerate() {
                let look = solid::Look { center: pos2(100.0 + 180.0 * i as f32, 300.0), radius: 60.0, turn: solid::Turn::new(t as f32, 0.4), color: theme::rgb(c.color), alpha: 1.0 };
                solid::draw(p, solid::of_category(c.id), &look);
            }
        });
        let core = cost(&|p, t| solid::core(p, pos2(400.0, 400.0), 120.0, t as f32, 0.5, None, Color32::WHITE, Color32::GRAY));
        let relief = cost(&|p, t| wallpaper::paint(p, screen, &wallpaper::Scene { style: WallpaperStyle::Terrain, accent: Color32::WHITE, time: t, energy: 0.5, dim: 0.0, image: None, facts: wallpaper::Facts::SAMPLE }));
        println!("ms por fotograma: vacío {empty:.3} · nueve sólidos {nine:.3} · núcleo {core:.3} · relieve {relief:.3}");
        assert!(nine < 6.0 && core < 6.0 && relief < 12.0, "{nine:.2} {core:.2} {relief:.2} ms");
    }

    #[test]
    fn hooks_snippet_is_valid_settings_json() {
        let exe = "C:/Users/yo/AppData/Local/Programs/LightDesktop/LightDesktop.exe";
        let text = hooks_snippet(exe);
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let hooks = v["hooks"].as_object().unwrap();
        for event in ["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "TaskCreated", "TaskCompleted", "Notification", "Stop", "SessionEnd"] {
            let handler = &hooks[event][0]["hooks"][0];
            assert_eq!(handler["type"], "command", "{event}");
            // Sin shell: el ejecutable por un lado y sus argumentos por otro.
            assert_eq!(handler["command"], exe);
            assert_eq!(handler["args"], serde_json::json!(["hook"]));
            assert!(handler.get("shell").is_none());
        }
        assert_eq!(hooks["PreToolUse"][0]["matcher"], "*");
        assert!(hooks["Stop"][0].get("matcher").is_none());
    }

    #[test]
    fn rest_snippets_carry_the_token_only_when_set() {
        let ps = rest_snippet(47821, "", true);
        assert!(ps.starts_with("Invoke-RestMethod") && !ps.contains("Authorization"));
        assert!(rest_snippet(47821, "abc", true).contains("@{Authorization='Bearer abc'}"));
        let sh = rest_snippet(47821, "abc", false);
        assert!(sh.starts_with("curl ") && sh.contains("-H 'Authorization: Bearer abc'"));
        assert!(sh.contains("http://127.0.0.1:47821/api/widget"));
    }

    #[test]
    fn hooks_snippet_needs_no_quoting_for_paths_with_spaces() {
        let text = hooks_snippet("C:/Users/Ana Ruiz/LightDesktop.exe");
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let handler = &v["hooks"]["Stop"][0]["hooks"][0];
        assert_eq!(handler["command"], "C:/Users/Ana Ruiz/LightDesktop.exe");
        assert_eq!(handler["args"][0], "hook");
    }

    #[test]
    fn spots_the_old_hooks_that_open_a_console() {
        // Las tres formas que LightDesktop ha dado hasta ahora.
        for command in [
            "C:/Users/yo/AppData/Local/Programs/LightDesktop/LightDesktop.exe hook",
            "& \"C:/Users/Ana Ruiz/LightDesktop.exe\" hook",
            "\"/opt/light desktop/LightDesktop\" hook",
        ] {
            let settings = serde_json::json!({ "hooks": { "PreToolUse": [{ "matcher": "*", "hooks": [{ "type": "command", "shell": "powershell", "command": command }] }] } });
            assert!(hooks_go_through_a_shell(&settings.to_string()), "{command}");
        }
        // La forma nueva, los hooks de otros programas y un fichero roto no dan aviso.
        assert!(!hooks_go_through_a_shell(&hooks_snippet("C:/Users/yo/LightDesktop.exe")));
        let other = serde_json::json!({ "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "npm run lint" }] }] } });
        assert!(!hooks_go_through_a_shell(&other.to_string()));
        assert!(!hooks_go_through_a_shell("{ no es json"));
        assert!(!hooks_go_through_a_shell("{}"));
    }
}
