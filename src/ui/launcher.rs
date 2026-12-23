//! El Director: lanzador a pantalla completa con pestañas.
//! DIRECTOR (inicio) · BIBLIOTECA (apps por categoría) · AGENTES · DISPOSITIVO · OPTIMIZAR · AJUSTES.
//! Las dos últimas están en `optimize.rs` y `settings.rs`.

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
const TILE: egui::Vec2 = vec2(128.0, 118.0);
const TILE_GAP: f32 = 10.0;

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

/// Lo que hace falta de una app para dibujar su tesela, copiado fuera del candado del catálogo.
#[derive(Clone)]
struct Tile {
    id: String,
    name: String,
    icon_key: String,
    category: &'static str,
    source: Source,
    target: String,
    launches: u32,
    favorite: bool,
    pinned: bool,
    hidden: bool,
    search_key: String,
    /// En modo shell: por qué no se abre.
    blocked: Option<&'static str>,
}

fn collect_tiles(shared: &Shared, cfg: &Config) -> Vec<Tile> {
    let catalog = shared.catalog.read();
    catalog
        .apps
        .iter()
        .map(|a| Tile {
            id: a.id.clone(),
            name: a.name.clone(),
            icon_key: a.icon_key.clone(),
            category: apps::category(a.category(&cfg.apps)).id,
            source: a.source,
            target: a.target.clone(),
            launches: cfg.apps.launches.get(&a.id).copied().unwrap_or(0),
            favorite: cfg.apps.favorites.contains(&a.id),
            pinned: cfg.apps.pinned.contains(&a.id),
            hidden: !a.visible(&cfg.apps),
            search_key: a.search_key.clone(),
            blocked: a.without_explorer().filter(|_| crate::platform::is_shell()),
        })
        .collect()
}

/// Las aplicaciones que encajan, de mejor a peor y, a igualdad, la que más se abre. Los parecidos
/// solo cuentan si no hay ningún acierto.
fn found<'a>(tiles: impl Iterator<Item = &'a Tile> + Clone, query: &str) -> Vec<&'a Tile> {
    let rank = |score: fn(&str, &str) -> u32| {
        let mut list: Vec<(u32, &Tile)> = tiles.clone().map(|t| (score(&t.search_key, query), t)).filter(|(score, _)| *score > 0).collect();
        list.sort_by(|(a, x), (b, y)| b.cmp(a).then(y.launches.cmp(&x.launches)).then_with(|| x.search_key.cmp(&y.search_key)));
        list
    };
    let mut list = rank(apps::key_score);
    if list.is_empty() {
        list = rank(apps::close_score);
    }
    list.into_iter().map(|(_, tile)| tile).collect()
}

/// Un resultado que no es una aplicación: ajuste, archivo, reciente o algo que ejecutar.
fn search_row(ui: &mut egui::Ui, hit: &search::Hit, id: egui::Id, first: bool, width: f32, accent: Color32) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    if !ui.is_rect_visible(rect) && !focused {
        return false;
    }
    let resp = ui.interact(rect, id, Sense::click());
    named(&resp, Role::Button, format!("{}, {}", hit.title, hit.kind.label()));
    let p = ui.painter().clone();
    components::surface(&p, rect, 6.0, components::State::of(&resp).selected(first), accent);
    let icon = match hit.kind {
        search::Kind::Run => Icon::ChevronRight,
        search::Kind::Own | search::Kind::Setting => Icon::Sliders,
        search::Kind::Folder => Icon::Folder,
        search::Kind::Recent | search::Kind::File => Icon::File,
    };
    let color = if resp.hovered() || focused || first { accent } else { theme::text_dim() };
    components::icon(&p, icon, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(15.0, 15.0)), color);
    let kind = p.text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, hit.kind.label(), theme::body(12.0), theme::text_dim());
    let x = rect.left() + 42.0;
    let w = kind.left() - 16.0 - x;
    if hit.detail.is_empty() {
        components::text_block(&p, pos2(x, rect.center().y - 9.0), w, 1, &hit.title, theme::body(13.5), theme::text(), Align::Min);
    } else {
        components::text_block(&p, pos2(x, rect.top() + 4.0), w, 1, &hit.title, theme::body(13.5), theme::text(), Align::Min);
        components::text_block(&p, pos2(x, rect.top() + 22.0), w, 1, &hit.detail, theme::body(11.0), theme::text_dim(), Align::Min);
    }
    resp.clicked()
}

/// El resultado de una cuenta, en grande. Pulsarlo lo copia.
fn answer_row(ui: &mut egui::Ui, answer: &calc::Answer, id: egui::Id, copied: bool, first: bool, width: f32, accent: Color32) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 68.0), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click());
    named(&resp, Role::Button, format!("{} es {}. {}", answer.note, answer.value, if copied { "Copiado" } else { "Copiar" }));
    let p = ui.painter().clone();
    components::surface(&p, rect, 10.0, components::State::of(&resp).selected(first), accent);
    let hint = if copied { "Copiado" } else if first { "Intro copia" } else { "Copiar" };
    let hint = p.text(pos2(rect.right() - 16.0, rect.center().y), Align2::RIGHT_CENTER, hint, theme::body(12.5), if copied { theme::text() } else { theme::text_dim() });
    if copied {
        components::icon(&p, Icon::Check, Rect::from_center_size(pos2(hint.left() - 13.0, hint.center().y), vec2(11.0, 11.0)), theme::OK);
    }
    let (x, w) = (rect.left() + 18.0, hint.left() - rect.left() - 54.0);
    components::text_fit(&p, pos2(x, rect.top() + 17.0), Align2::LEFT_CENTER, w, &format!("{} =", answer.note), theme::body(12.5), theme::text_dim());
    components::text_fit(&p, pos2(x, rect.top() + 43.0), Align2::LEFT_CENTER, w, &answer.value, theme::display(28.0), theme::text());
    resp.clicked()
}

fn open_first(ctx: &egui::Context, shared: &Arc<Shared>, state: &mut LauncherUi, first: First) {
    match first {
        First::Answer(answer) => {
            ctx.copy_text(answer.copy.clone());
            state.answer_copied = Some((answer.copy, Instant::now()));
            ctx.request_repaint();
        }
        First::App(id) => {
            shared.launch_app(&id);
        }
        First::Hit(hit) => open_hit(shared, state, &hit),
    }
}

fn open_hit(shared: &Arc<Shared>, state: &mut LauncherUi, hit: &search::Hit) {
    if hit.kind == search::Kind::Own {
        if let Some(section) = super::settings::Section::ALL.into_iter().find(|s| s.label() == hit.target) {
            state.settings = section;
            state.system_message = None;
        }
        // Escape desde Ajustes vuelve a donde se empezó a buscar.
        state.search.clear();
        let from = state.searched_from.take().unwrap_or(Tab::Library);
        state.jump(shared, from, Tab::Settings);
        shared.repaint_all();
    } else if search::open(hit) {
        shared.close_launcher();
    } else {
        shared.toast("No se pudo abrir", &hit.title, crate::widgets::ToastLevel::Error, 6, None);
    }
}

/// Tesela de aplicación: clic abre, clic derecho ordena. `first`: es la que abre Intro.
fn app_tile(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, tile: &Tile, id: egui::Id, first: bool, rect: Rect) {
    let p = ui.painter().clone();
    let color = theme::rgb(apps::category(tile.category).color);
    let resp = ui.interact(rect, id, Sense::click());
    named(&resp, Role::Button, [tile.name.as_str(), &marks(tile).join(", ")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "));
    let hovered = resp.hovered();
    let hot = hovered || resp.has_focus() || first;
    let lift = ui.ctx().animate_bool_with_time(resp.id, hot, theme::secs(0.10));

    // Con el ratón encima se levanta y se inclina hacia él; el icono, que está más cerca, se mueve más.
    let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|_| hovered && theme::motion());
    let lean = pointer.map_or(egui::Vec2::ZERO, |at| ((at - rect.center()) / (rect.size() / 2.0)).clamp(-egui::Vec2::splat(1.0), egui::Vec2::splat(1.0))) * lift;
    let fill = theme::alpha(theme::mix(theme::panel(), color, 0.14 * lift), theme::panel_opacity(0.62 + 0.30 * lift));
    let edge = Stroke::new(1.0, theme::mix(theme::panel_hi(), color, lift));
    if lift > 0.01 && theme::motion() {
        solid::halo(&p, rect.center_bottom() + vec2(0.0, 2.0), rect.width() * 0.62, 0.20, color, 0.30 * lift);
        components::tilted_card(&p, rect.translate(vec2(0.0, -4.0 * lift)), 10.0, lean, fill, edge);
    } else {
        p.rect(rect, theme::radius(10.0), fill, edge, StrokeKind::Inside);
        components::gloss(&p, rect, 10.0, 0.7);
    }
    let rect = rect.translate(vec2(-2.0 * lean.x, -4.0 * lift - 2.0 * lean.y));
    let icon_rect = Rect::from_center_size(pos2(rect.center().x - 4.0 * lean.x, rect.top() + 40.0 - 2.0 * lift - 3.0 * lean.y), vec2(44.0, 44.0));
    components::app_icon(&p, shared, &tile.icon_key, &tile.name, icon_rect, color);
    let text_color = if tile.hidden || tile.blocked.is_some() { theme::text_faint() } else { theme::text() };
    components::text_block(&p, pos2(rect.left() + 8.0, rect.top() + 72.0), rect.width() - 16.0, 2, &tile.name, theme::body(12.5), text_color, Align::Center);
    if tile.favorite {
        components::icon(&p, Icon::Star, Rect::from_center_size(pos2(rect.right() - 14.0, rect.top() + 14.0), vec2(10.0, 10.0)), theme::text());
    }
    if tile.pinned {
        components::icon(&p, Icon::Pin, Rect::from_center_size(pos2(rect.left() + 14.0, rect.top() + 14.0), vec2(10.0, 10.0)), theme::text_dim());
    }

    if let Some(why) = tile.blocked {
        // Una esquina que no usa ninguna otra marca.
        let at = pos2(rect.right() - 14.0, rect.top() + if tile.favorite { 30.0 } else { 14.0 });
        p.circle(at, 7.0, theme::alpha(theme::WARN, 0.16), Stroke::new(1.0, theme::WARN));
        p.text(at, Align2::CENTER_CENTER, "!", theme::bold(10.5), theme::WARN);
        resp.clone().on_hover_text(why);
    }

    if resp.gained_focus() || (hovered && ui.input(|i| i.pointer.is_moving())) {
        state.inspected = Some(tile.id.clone());
    }
    if resp.clicked() {
        shared.launch_app(&tile.id);
    }
    let id = tile.id.clone();
    jump::context_menu(&resp, shared, &tile.id, |ui, list| {
        ui.set_min_width(210.0);
        if ui.button("Abrir").clicked() {
            shared.launch_app(&id);
            ui.close();
        }
        jump::items(ui, shared, &id, list);
        ui.separator();
        if ui.button(if tile.favorite { "Quitar de favoritas" } else { "Marcar como favorita" }).clicked() {
            shared.update_config(|c| Config::toggle_in(&mut c.apps.favorites, &id));
            ui.close();
        }
        if ui.button(if tile.pinned { "Quitar de la barra" } else { "Fijar en la barra" }).clicked() {
            shared.update_config(|c| Config::toggle_in(&mut c.apps.pinned, &id));
            ui.close();
        }
        ui.menu_button("Mover a…", |ui| {
            for category in CATEGORIES {
                if ui.radio(tile.category == category.id, category.name).clicked() {
                    shared.update_config(|c| {
                        c.apps.overrides.insert(id.clone(), category.id.to_string());
                    });
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui.button(if tile.hidden { "Volver a mostrar" } else { "Ocultar del Director" }).clicked() {
            shared.update_config(|c| {
                if !c.apps.hidden.remove(&id) {
                    c.apps.hidden.insert(id.clone());
                }
            });
            ui.close();
        }
    });
}

fn marks(tile: &Tile) -> Vec<&'static str> {
    [(tile.favorite, "favorita"), (tile.pinned, "fijada en la barra"), (tile.hidden, "oculta")].into_iter().filter_map(|(on, name)| on.then_some(name)).collect()
}

fn per_row(width: f32) -> usize {
    ((width + TILE_GAP) / (TILE.x + TILE_GAP)).floor().max(1.0) as usize
}

/// Teselas en `lines` filas como mucho. `row` distingue la misma app en dos sitios.
fn tile_rows(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, row: &str, tiles: &[&Tile], origin: Pos2, width: f32, lines: usize) {
    let fit = per_row(width);
    for (i, tile) in tiles.iter().take(fit * lines).enumerate() {
        let at = vec2((i % fit) as f32 * (TILE.x + TILE_GAP), (i / fit) as f32 * (TILE.y + TILE_GAP));
        let id = ui.scope_id().with(("tile", row, &tile.id));
        state.entry.get_or_insert(id);
        app_tile(ui, shared, state, tile, id, false, Rect::from_min_size(origin + at, TILE));
    }
}

fn section_title(p: &Painter, pos: Pos2, title: &str, accent: Color32) {
    p.rect_filled(Rect::from_center_size(pos2(pos.x + 1.5, pos.y), vec2(3.0, 11.0)), 1.0, accent);
    components::caps(p, pos2(pos.x + 12.0, pos.y), Align2::LEFT_CENTER, title, 11.0, theme::text_dim());
}

// ---------------------------------------------------------------------------
// DIRECTOR
// ---------------------------------------------------------------------------

/// Las categorías como un escenario: nueve sólidos de cristal en arco, cada uno con su forma.
/// El conjunto se mueve un poco con el ratón, y el que se señala se adelanta y gira.
fn category_stage(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, rect: Rect, accent: Color32, tiles: &[Tile]) {
    let p = ui.painter().clone();
    let time = if theme::motion() { state.time as f32 } else { 0.0 };
    // Hacia dónde mira la cámara, con inercia.
    let aim = match ui.input(|i| i.pointer.hover_pos()) {
        Some(at) if theme::motion() => ((at.x - rect.center().x) / rect.width()).clamp(-0.6, 0.6),
        _ => 0.0,
    };
    let look = ui.ctx().animate_value_with_time(ui.scope_id().with("camara"), aim, theme::secs(0.5));

    let n = CATEGORIES.len();
    let slot = rect.width() / n as f32;
    let radius = (slot * 0.41).min(rect.height() * 0.25);
    let floor = rect.bottom() - 62.0;
    // Dónde cae cada uno: el centro, cerca; los extremos, más al fondo.
    let place = |i: f32| {
        let t = (i - (n as f32 - 1.0) / 2.0) / ((n as f32 - 1.0) / 2.0);
        let depth = t * t;
        (pos2(rect.center().x + t * (rect.width() - slot) / 2.0 - look * 26.0 * (1.0 - depth), floor - depth * rect.height() * 0.13), 1.0 - 0.26 * depth)
    };
    // El riel de luz por el que están colocados.
    let rail: Vec<Pos2> = (0..=48).map(|k| place(k as f32 / 48.0 * (n as f32 - 1.0)).0).collect();
    p.add(egui::Shape::line(rail.clone(), Stroke::new(5.0, theme::alpha(accent, 0.05))));
    p.add(egui::Shape::line(rail, Stroke::new(1.0, theme::alpha(accent, 0.30))));

    let hits: Vec<egui::Response> = CATEGORIES
        .iter()
        .enumerate()
        .map(|(i, category)| {
            let area = Rect::from_min_max(pos2(rect.left() + i as f32 * slot, rect.top() + 18.0), pos2(rect.left() + (i as f32 + 1.0) * slot, rect.bottom()));
            let resp = ui.interact(area, ui.scope_id().with(("node", category.id)), Sense::click());
            named(&resp, Role::Button, format!("Categoría {}", category.name));
            resp
        })
        .collect();
    let lifts: Vec<f32> = hits.iter().map(|r| ui.ctx().animate_bool_with_time(r.id, r.hovered() || r.has_focus(), theme::secs(0.22))).collect();
    let busiest = lifts.iter().copied().fold(0.0, f32::max);

    // De fuera adentro: los del centro están más cerca y van encima.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|i| std::cmp::Reverse((*i as i32 * 2 - n as i32 + 1).abs()));
    for i in order {
        let (category, resp, lift) = (&CATEGORIES[i], &hits[i], lifts[i]);
        let color = theme::rgb(category.color);
        let count = tiles.iter().filter(|t| !t.hidden && t.category == category.id).count();
        let (foot, scale) = place(i as f32);
        let r = radius * scale * (1.0 + 0.16 * lift);
        let shown = if count == 0 { 0.40 } else { 1.0 } * (1.0 - 0.35 * (busiest - lift).max(0.0));
        let bob = (time * 0.8 + i as f32 * 1.7).sin() * 2.5;
        let center = pos2(foot.x, foot.y - r - 16.0 - 12.0 * lift + bob);
        solid::halo(&p, foot, r * 1.25, 0.24, color, (0.26 + 0.34 * lift) * shown);
        if lift > 0.01 {
            solid::halo(&p, center, r * 1.9, 1.0, color, 0.16 * lift);
        }
        let turn = solid::Turn::new(0.5 + i as f32 * 0.7 + time * 0.28 + lift * 1.6, 0.36 + 0.10 * lift);
        solid::draw(&p, solid::of_category(category.id), &solid::Look { center, radius: r, turn, color, alpha: shown });

        let text = theme::mix(theme::text_dim(), theme::text(), 0.55 + 0.45 * lift);
        components::text_fit(&p, pos2(foot.x, rect.bottom() - 32.0), Align2::CENTER_CENTER, slot - 6.0, category.name, theme::bold(14.0), theme::alpha(text, shown.max(0.75)));
        let label = if count == 1 { "1 app".to_string() } else { format!("{count} apps") };
        p.text(pos2(foot.x, rect.bottom() - 13.0), Align2::CENTER_CENTER, label, theme::body(12.0), theme::text_faint());
        if resp.clicked() {
            state.jump(shared, Tab::Director, Tab::Library);
            state.category = Some(category.id);
        }
    }

    section_title(&p, pos2(rect.left(), rect.top() + 8.0), "Categorías", accent);
    if let Some(i) = lifts.iter().position(|l| *l > 0.5) {
        p.text(pos2(rect.right(), rect.top() + 8.0), Align2::RIGHT_CENTER, CATEGORIES[i].tagline, theme::body(13.0), theme::alpha(theme::text_dim(), lifts[i]));
    }
}

fn tab_director(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, cfg: &Config, content: Rect, accent: Color32, tiles: &[Tile]) {
    let p = ui.painter().clone();
    let side_w = if content.width() >= 1180.0 { desktop::WIDGET_W } else { 0.0 };
    let main = Rect::from_min_max(content.min, pos2(content.right() - if side_w > 0.0 { side_w + 28.0 } else { 0.0 }, content.bottom()));

    let stage_h = (main.height() * 0.40).clamp(180.0, 370.0);
    category_stage(ui, shared, state, Rect::from_min_size(main.min, vec2(main.width(), stage_h)), accent, tiles);

    // Favoritas/fijadas y recientes.
    let mut y = main.top() + stage_h + 22.0;
    let visible: Vec<&Tile> = tiles.iter().filter(|t| !t.hidden).collect();
    let mut favorites: Vec<&Tile> = visible.iter().copied().filter(|t| t.favorite || t.pinned).collect();
    favorites.sort_by_key(|t| std::cmp::Reverse(t.launches));
    let recent: Vec<&Tile> = cfg.apps.recent.iter().filter_map(|id| visible.iter().copied().find(|t| &t.id == id)).collect();
    let mut most_used: Vec<&Tile> = visible.iter().copied().filter(|t| t.launches > 0).collect();
    most_used.sort_by_key(|t| std::cmp::Reverse(t.launches));

    const ROW_H: f32 = TILE.y + 48.0;
    let mut suggested: Vec<&Tile> = Vec::new();
    let mut rows: Vec<(&str, &[&Tile])> = [("Favoritas y fijadas", &favorites), ("Recientes", &recent), ("Más usadas", &most_used)].into_iter().filter(|(_, list)| !list.is_empty()).map(|(title, list)| (title, &list[..])).collect();
    let fresh = rows.is_empty();
    if fresh {
        // Sin historial todavía: una app de cada categoría, por turnos, para que haya por dónde empezar.
        for round in 0..4 {
            for category in CATEGORIES.iter().filter(|c| c.id != "other" && c.id != "system") {
                suggested.extend(visible.iter().copied().filter(|t| t.category == category.id).nth(round));
            }
        }
        if !suggested.is_empty() {
            rows.push(("Para empezar", &suggested));
        }
    }
    let fit = per_row(main.width());
    // Lo que sobra de alto se reparte: lo que no cabe en una fila sigue en la de abajo.
    let mut spare = ((main.bottom() + 4.0 - y - rows.len() as f32 * ROW_H + 18.0) / (TILE.y + TILE_GAP)).floor().max(0.0) as usize;
    for (title, list) in rows {
        if y + 30.0 + TILE.y > main.bottom() + 4.0 {
            break;
        }
        let extra = (list.len().div_ceil(fit) - 1).min(spare).min(2);
        spare -= extra;
        section_title(&p, pos2(main.left(), y + 8.0), title, accent);
        tile_rows(ui, shared, state, title, list, pos2(main.left(), y + 26.0), main.width(), 1 + extra);
        y += ROW_H + extra as f32 * (TILE.y + TILE_GAP);
    }
    if tiles.is_empty() {
        let text = if shared.catalog.read().scanning { "Leyendo las aplicaciones del equipo…" } else { "No se ha encontrado ninguna aplicación. Prueba a buscarlas otra vez en Ajustes › Inicio y actualizaciones." };
        components::text_block(&p, pos2(main.left(), y + 6.0), main.width(), 2, text, theme::body(14.0), theme::text_dim(), Align::Min);
    } else if fresh && y + 20.0 < main.bottom() {
        let text = "Con clic derecho sobre una app puedes marcarla como favorita, fijarla en la barra o cambiarla de categoría.";
        components::text_block(&p, pos2(main.left(), y), main.width(), 2, text, theme::body(12.5), theme::text_faint(), Align::Min);
    }

    // "Ahora": lo mismo que en el escritorio, a mano mientras el lanzador lo tapa. A la derecha si hay
    // ancho; en una pantalla de pie, debajo si sobra alto.
    let (left, mut wy, across) = if side_w > 0.0 { (content.right() - side_w, content.top(), 1) } else { (main.left(), y + 6.0, ((main.width() + 14.0) / (desktop::WIDGET_W + 14.0)) as usize) };
    if across == 0 || wy + 240.0 > content.bottom() {
        return;
    }
    section_title(&p, pos2(left, wy + 8.0), "Ahora", accent);
    wy += 28.0;
    let widgets: [(desktop_fn, Tab, &str); 4] = [
        (desktop::w_agents, Tab::Agents, "Agentes"),
        (desktop::w_health, Tab::Device, "Salud del equipo"),
        (desktop::w_system, Tab::Device, "Sistema"),
        (desktop::w_usage, Tab::Device, "Uso de hoy"),
    ];
    let ghost = p.with_clip_rect(Rect::NOTHING);
    let mut columns = vec![wy; across];
    for (i, (draw_widget, tab, name)) in widgets.into_iter().enumerate() {
        let h = draw_widget(&ghost, shared, pos2(0.0, 0.0), accent, state.time);
        let col = (0..across).min_by(|a, b| columns[*a].total_cmp(&columns[*b])).unwrap_or(0);
        let at = pos2(left + col as f32 * (desktop::WIDGET_W + 14.0), columns[col]);
        if at.y + h > content.bottom() {
            break;
        }
        draw_widget(&p, shared, at, accent, state.time);
        let rect = Rect::from_min_size(at, vec2(desktop::WIDGET_W, h));
        let resp = ui.interact(rect, ui.scope_id().with(("now", i)), Sense::click());
        named(&resp, Role::Button, format!("{name}: ver más"));
        if resp.hovered() {
            p.rect_stroke(rect, theme::radius(10.0), Stroke::new(1.0, theme::alpha(accent, 0.45)), StrokeKind::Inside);
        }
        if resp.clicked() {
            state.jump(shared, Tab::Director, tab);
        }
        columns[col] += h + 14.0;
    }
}

#[allow(non_camel_case_types)]
type desktop_fn = fn(&Painter, &Shared, Pos2, Color32, f64) -> f32;

// ---------------------------------------------------------------------------
// BIBLIOTECA
// ---------------------------------------------------------------------------

fn tab_library(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, content: Rect, accent: Color32, tiles: &[Tile]) {
    let p = ui.painter().clone();
    let rail_w = 226.0;
    let inspector_w = if content.width() >= 1150.0 { 290.0 } else { 0.0 };
    let rail = Rect::from_min_size(content.min, vec2(rail_w, content.height()));
    let grid_area = Rect::from_min_max(
        pos2(rail.right() + 26.0, content.top()),
        pos2(content.right() - if inspector_w > 0.0 { inspector_w + 26.0 } else { 0.0 }, content.bottom()),
    );

    let query = normalize(&state.search);
    let searching = !query.is_empty();
    let show_hidden = state.show_hidden;
    let current = state.category;
    let shown = |t: &Tile| show_hidden || !t.hidden;

    // --- Carril de categorías ---
    components::panel(&p, rail, 0.55);
    // En una pantalla baja las filas se juntan antes que pisarse.
    let step = ((rail.height() - 104.0) / CATEGORIES.len() as f32).clamp(26.0, 38.0);
    let mut y = rail.top() + 12.0;
    let rail_item = |ui: &mut egui::Ui, id: Option<&'static str>, name: &str, color: Color32, count: usize, y: f32| -> bool {
        let rect = Rect::from_min_size(pos2(rail.left() + 8.0, y), vec2(rail_w - 16.0, step - 2.0));
        let resp = ui.interact(rect, ui.scope_id().with(("rail", id.unwrap_or("all"))), Sense::click());
        let selected = !searching && current == id;
        resp.widget_info(|| egui::WidgetInfo::selected(Role::Button, true, selected, format!("{name}, {}", app_count(count))));
        let text_color = components::surface(&p, rect, 6.0, components::State::of(&resp).selected(selected), color);
        let at = pos2(rect.left() + 20.0, rect.center().y);
        match id {
            Some(id) => solid::draw(&p, solid::of_category(id), &solid::Look { center: at, radius: 9.5, turn: solid::Turn::new(0.6, 0.45), color, alpha: 1.0 }),
            None => components::icon(&p, Icon::Logo, Rect::from_center_size(at, vec2(15.0, 15.0)), color),
        }
        p.text(pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, name, theme::body(14.0), text_color);
        p.text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, count.to_string(), theme::body(12.0), theme::text_faint());
        resp.clicked()
    };

    let total = tiles.iter().filter(|t| shown(t)).count();
    // Elegir una categoría ya es estar aquí: Escape no deshace una búsqueda que se ha dejado atrás.
    let choose = |state: &mut LauncherUi, category| {
        state.category = category;
        state.search.clear();
        state.searched_from = None;
    };
    if rail_item(ui, None, "Todas", theme::text_dim(), total, y) {
        choose(state, None);
    }
    y += 40.0;
    p.hline((rail.left() + 16.0)..=(rail.right() - 16.0), y, Stroke::new(1.0, theme::line()));
    y += 6.0;
    for category in CATEGORIES {
        let count = tiles.iter().filter(|t| shown(t) && t.category == category.id).count();
        if rail_item(ui, Some(category.id), category.name, theme::rgb(category.color), count, y) {
            choose(state, Some(category.id));
        }
        y += step;
    }
    let hidden_count = tiles.iter().filter(|t| t.hidden).count();
    if hidden_count > 0 {
        let rect = Rect::from_min_max(pos2(rail.left() + 16.0, rail.bottom() - 40.0), pos2(rail.right() - 12.0, rail.bottom() - 10.0));
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.checkbox(&mut state.show_hidden, format!("Mostrar ocultas ({hidden_count})"));
        });
    }

    // --- Resultados ---
    let candidates = tiles.iter().filter(|t| shown(t));
    let list: Vec<&Tile> = if searching { found(candidates, &query) } else { candidates.filter(|t| state.category.map_or(true, |c| t.category == c)).collect() };
    let answer = if searching { calc::answer(&state.search) } else { None };
    // Archivos, ajustes y recientes: llegan un momento después que las aplicaciones.
    let (hits, busy) = if searching {
        shared.search_for(&state.search);
        let view = shared.search.lock();
        (view.hits.clone(), view.busy)
    } else {
        (Vec::new(), false)
    };
    state.first_result = if searching {
        answer.clone().map(First::Answer).or_else(|| list.first().map(|t| First::App(t.id.clone()))).or_else(|| hits.first().cloned().map(First::Hit))
    } else {
        None
    };
    // Mientras se escribe, lo que abre Intro se ve señalado; con el teclado en otra cosa, no.
    let in_search = searching && ui.memory(|m| m.has_focus(search_id()));
    if in_search {
        state.inspected = if let Some(First::App(id)) = &state.first_result { Some(id.clone()) } else { None };
    }

    let count = list.len() + hits.len() + answer.is_some() as usize;
    let (title, subtitle) = if searching {
        let what = match &state.first_result {
            _ if count == 0 => String::new(),
            Some(First::Answer(_)) => "Intro copia el resultado".to_string(),
            _ => format!("{}{}", if count == 1 { "1 resultado".to_string() } else { format!("{count} resultados") }, if in_search { " · Intro abre el primero" } else { "" }),
        };
        (format!("“{}”", state.search.trim()), what)
    } else {
        match state.category {
            Some(id) => (apps::category(id).name.to_string(), format!("{} · {}", app_count(count), apps::category(id).tagline)),
            None => ("Todas las aplicaciones".to_string(), app_count(count)),
        }
    };
    let title_rect = components::text_fit(&p, pos2(grid_area.left(), grid_area.top() + 16.0), Align2::LEFT_CENTER, grid_area.width() * 0.62, &title, theme::display(26.0), theme::text());
    components::text_fit(&p, pos2(title_rect.right() + 14.0, grid_area.top() + 20.0), Align2::LEFT_CENTER, grid_area.right() - title_rect.right() - 14.0, &subtitle, theme::body(12.5), theme::text_dim());

    if in_search {
        // El foco no sale del buscador: quien no ve la pantalla necesita oír qué ha salido.
        let first = match &state.first_result {
            Some(First::Answer(a)) => a.value.clone(),
            Some(First::App(id)) => tiles.iter().find(|t| t.id == *id).map(|t| t.name.clone()).unwrap_or_default(),
            Some(First::Hit(hit)) => hit.title.clone(),
            None if busy => String::new(),
            None => "Nada coincide".to_string(),
        };
        let told = ui.interact(title_rect, ui.scope_id().with("resultado"), Sense::hover());
        named(&told, Role::Status, if subtitle.is_empty() { first } else { format!("{first}. {subtitle}") });
        ui.ctx().accesskit_node_builder(told.id, |node| node.set_live(egui::accesskit::Live::Polite));
    }

    let scroll_rect = Rect::from_min_max(pos2(grid_area.left(), grid_area.top() + 46.0), grid_area.max);
    if count == 0 {
        let scanning = shared.catalog.read().scanning;
        let message = if scanning {
            "Leyendo las aplicaciones del equipo…"
        } else if busy {
            "Buscando…"
        } else if searching {
            "Nada coincide con la búsqueda. Aquí se buscan aplicaciones, archivos y ajustes, y también se hacen cuentas: 12*7, 15% de 80, 10 km a millas."
        } else {
            "Esta categoría está vacía. Para traer una aplicación aquí: clic derecho sobre ella › Mover a…"
        };
        components::text_block(&p, pos2(scroll_rect.left(), scroll_rect.top() + 14.0), scroll_rect.width().min(560.0), 3, message, theme::body(14.0), theme::text_dim(), Align::Min);
    } else {
        ui.scope_builder(UiBuilder::new().max_rect(scroll_rect), |ui| {
            // Cada búsqueda y cada categoría empieza arriba del todo.
            egui::ScrollArea::vertical().id_salt(("biblioteca", &query, state.category)).auto_shrink([false, false]).show(ui, |ui| {
                let width = ui.available_width() - 12.0;
                let cols = per_row(width);
                // Las columnas se reparten el ancho sobrante para no dejar un hueco a la derecha.
                let tile_w = (width - TILE_GAP * (cols as f32 - 1.0)) / cols as f32;
                let rows = list.len().div_ceil(cols);
                let base = ui.scope_id();
                let focused = ui.memory(|m| m.focused());
                // Aire arriba: la primera fila también se levanta.
                ui.add_space(8.0);
                if let Some(answer) = &answer {
                    let id = base.with("cuenta");
                    state.entry.get_or_insert(id);
                    let copied = state.answer_copied.as_ref().is_some_and(|(text, at)| *text == answer.copy && at.elapsed() < Duration::from_secs(3));
                    if answer_row(ui, answer, id, copied, in_search, width, accent) {
                        open_first(ui.ctx(), shared, state, First::Answer(answer.clone()));
                    }
                    ui.add_space(14.0);
                }
                let (area, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (TILE.y + TILE_GAP)), Sense::hover());
                let ids: Vec<egui::Id> = list.iter().map(|t| base.with(("tile", &t.id))).collect();
                for (i, tile) in list.iter().enumerate() {
                    let rect = Rect::from_min_size(
                        pos2(area.left() + (i % cols) as f32 * (tile_w + TILE_GAP), area.top() + (i / cols) as f32 * (TILE.y + TILE_GAP)),
                        vec2(tile_w, TILE.y),
                    );
                    // Lo que tiene el foco existe aunque aún no se vea: se está trayendo a la vista.
                    if ui.is_rect_visible(rect) || focused == Some(ids[i]) {
                        app_tile(ui, shared, state, tile, ids[i], i == 0 && in_search && answer.is_none(), rect);
                    }
                }
                state.entry = state.entry.or(ids.first().copied());
                state.grids.push(Grid { ids, cols });
                if !hits.is_empty() {
                    ui.add_space(if rows > 0 { 14.0 } else { 0.0 });
                    let (head, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
                    components::caps(ui.painter(), head.left_center(), Align2::LEFT_CENTER, "En el equipo", 10.5, theme::text_dim());
                    let ids: Vec<egui::Id> = (0..hits.len()).map(|i| base.with(("hit", i))).collect();
                    for (i, hit) in hits.iter().enumerate() {
                        let first = i == 0 && in_search && answer.is_none() && list.is_empty();
                        if search_row(ui, hit, ids[i], first, width, accent) {
                            open_hit(shared, state, hit);
                        }
                    }
                    state.entry = state.entry.or(ids.first().copied());
                    state.grids.push(Grid { ids, cols: 1 });
                }
                if busy {
                    ui.add_space(8.0);
                    note(ui, "Buscando en los archivos…");
                }
                keys::follow(ui);
            });
        });
    }

    // --- Ficha de la app señalada ---
    if inspector_w > 0.0 {
        let rect = Rect::from_min_max(pos2(content.right() - inspector_w, content.top()), content.max);
        components::panel(&p, rect, 0.55);
        let x = rect.left() + 20.0;
        let w = inspector_w - 40.0;
        match state.inspected.as_ref().and_then(|id| tiles.iter().find(|t| &t.id == id)) {
            None => {
                components::caps(&p, pos2(x, rect.top() + 26.0), Align2::LEFT_CENTER, "Ficha", 10.5, theme::text_dim());
                components::text_block(&p, pos2(x, rect.top() + 48.0), w, 4, "Señala una aplicación, con el ratón o con las flechas, para ver de dónde sale y cómo está clasificada.", theme::body(13.0), theme::text_faint(), Align::Min);
            }
            Some(tile) => {
                let category = apps::category(tile.category);
                let color = theme::rgb(category.color);
                components::app_icon(&p, shared, &tile.icon_key, &tile.name, Rect::from_min_size(pos2(x, rect.top() + 24.0), vec2(64.0, 64.0)), color);
                let mut y = rect.top() + 104.0;
                y += components::text_block(&p, pos2(x, y), w, 3, &tile.name, theme::display(21.0), theme::text(), Align::Min) + 10.0;

                let chip = p.layout_no_wrap(category.name.to_uppercase(), theme::display(10.5), color);
                let chip_rect = Rect::from_min_size(pos2(x, y), chip.size() + vec2(18.0, 10.0));
                p.rect(chip_rect, theme::radius(5.0), theme::alpha(color, 0.14), Stroke::new(1.0, theme::alpha(color, 0.5)), StrokeKind::Inside);
                p.galley(chip_rect.min + vec2(9.0, 5.0), chip, color);
                y += chip_rect.height() + 18.0;

                let row = |label: &str, value: &str, rows: usize, y: &mut f32| {
                    components::caps(&p, pos2(x, *y + 6.0), Align2::LEFT_CENTER, label, 9.0, theme::text_faint());
                    *y += 18.0;
                    *y += components::text_block(&p, pos2(x, *y), w, rows, value, theme::body(12.5), theme::text_dim(), Align::Min) + 12.0;
                };
                row("Origen", tile.source.label(), 1, &mut y);
                row("Veces abierta", &tile.launches.to_string(), 1, &mut y);
                if !tile.target.is_empty() {
                    // Los juegos de Steam y Epic se abren por su tienda: lo que se conoce es su carpeta.
                    let label = if tile.target.to_lowercase().ends_with(".exe") { "Ejecutable" } else { "Ubicación" };
                    row(label, &tile.target, 4, &mut y);
                }
                if let Some(why) = tile.blocked {
                    row("En modo shell", why, 4, &mut y);
                }
                let marks = marks(tile);
                if !marks.is_empty() {
                    row("Marcas", &marks.join(" · "), 2, &mut y);
                }
                let help = "Clic derecho o la tecla Menú: favorita, fijar, mover u ocultar.";
                components::text_block(&p, pos2(x, rect.bottom() - 46.0), w, 2, help, theme::body(12.0), theme::text_faint(), Align::Min);
            }
        }
    }
}

fn app_count(n: usize) -> String {
    if n == 1 { "1 aplicación".to_string() } else { format!("{n} aplicaciones") }
}

// ---------------------------------------------------------------------------
// AGENTES
// ---------------------------------------------------------------------------

fn exe_for_snippets() -> String {
    // La copia instalada es la que sigue ahí después de borrar la descarga.
    let installed = std::env::var("LOCALAPPDATA")
        .ok()
        .map(|dir| std::path::PathBuf::from(dir).join("Programs").join("LightDesktop").join("LightDesktop.exe"))
        .filter(|path| cfg!(windows) && path.exists());
    installed
        .or_else(|| std::env::current_exe().ok())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| "LightDesktop.exe".into())
}

/// Ajustes de hooks para `~/.claude/settings.json`.
///
/// Forma directa (`args`): Claude Code lanza el ejecutable tal cual, sin Git Bash ni PowerShell
/// de por medio. Así no aparece ninguna ventana de consola en cada evento (LightDesktop.exe no es
/// un programa de consola; el shell intermedio sí lo era) y da igual que la ruta tenga espacios.
pub fn hooks_snippet(exe: &str) -> String {
    let handler = serde_json::json!({ "type": "command", "command": exe, "args": ["hook"] });
    let plain = serde_json::json!([{ "hooks": [handler] }]);
    let tools = serde_json::json!([{ "matcher": "*", "hooks": [handler] }]);
    let hooks = serde_json::json!({
        "hooks": {
            "SessionStart": plain,
            "UserPromptSubmit": plain,
            "PreToolUse": tools,
            "PostToolUse": tools,
            "TaskCreated": plain,
            "TaskCompleted": plain,
            "Notification": plain,
            "Stop": plain,
            "SessionEnd": plain,
        }
    });
    serde_json::to_string_pretty(&hooks).unwrap_or_default()
}

/// ¿Tienen estos ajustes de Claude Code hooks de LightDesktop con la forma antigua, a través de
/// un shell? Esa forma abre y cierra una ventana de consola en cada evento.
pub fn hooks_go_through_a_shell(settings: &str) -> bool {
    let Ok(settings) = serde_json::from_str::<serde_json::Value>(settings) else { return false };
    let Some(events) = settings.get("hooks").and_then(|h| h.as_object()) else { return false };
    events
        .values()
        .filter_map(|groups| groups.as_array())
        .flatten()
        .filter_map(|group| group.get("hooks").and_then(|h| h.as_array()))
        .flatten()
        .any(|handler| {
            handler.get("type").and_then(|t| t.as_str()) == Some("command")
                && handler.get("args").is_none()
                && handler.get("command").and_then(|c| c.as_str()).map_or(false, |command| {
                    let command = command.to_lowercase();
                    command.contains("lightdesktop") && command.trim_end().ends_with("hook")
                })
        })
}

/// Los ajustes de usuario de Claude Code, si existen.
fn claude_settings_path() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR").map(std::path::PathBuf::from).or_else(|| {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
        Some(std::path::PathBuf::from(home).join(".claude"))
    })?;
    Some(dir.join("settings.json"))
}

/// Ejemplo de la API local. En Windows va en PowerShell: `curl` allí es un alias con otras reglas de comillas.
pub fn rest_snippet(port: u16, token: &str, windows: bool) -> String {
    let body = r#"{"id":"backup","title":"Copia de seguridad","progress":0.4}"#;
    let url = format!("http://127.0.0.1:{port}/api/widget");
    if windows {
        let auth = if token.is_empty() { String::new() } else { format!(" -Headers @{{Authorization='Bearer {token}'}}") };
        format!("Invoke-RestMethod -Method Post -Uri {url} -ContentType 'application/json'{auth} -Body '{body}'")
    } else {
        let auth = if token.is_empty() { String::new() } else { format!(" -H 'Authorization: Bearer {token}'") };
        format!("curl -X POST {url} -H 'Content-Type: application/json'{auth} -d '{body}'")
    }
}

fn code_box(ui: &mut egui::Ui, state: &mut LauncherUi, key: &'static str, title: &str, note: &str, code: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(title).font(theme::bold(13.5)).color(theme::text()));
    ui.label(egui::RichText::new(note).font(theme::body(12.0)).color(theme::text_dim()));
    egui::Frame::new()
        .fill(theme::alpha(theme::bg0(), 0.85))
        .stroke(Stroke::new(1.0, theme::line()))
        .corner_radius(6)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let preview: String = code.lines().take(5).collect::<Vec<_>>().join("\n");
            let more = code.lines().count() > 5;
            ui.label(egui::RichText::new(if more { format!("{preview}\n…") } else { preview }).font(theme::mono(11.0)).color(theme::text_dim()));
        });
    let copied = state.copied.map_or(false, |(k, at)| k == key && at.elapsed() < Duration::from_secs(2));
    let copy = ui.button(if copied { "Copiado" } else { "Copiar" });
    // Hay varios iguales: a quien no ve la pantalla se le dice cuál es.
    named(&copy, Role::Button, format!("{}: {title}", if copied { "Copiado" } else { "Copiar" }));
    if copy.clicked() {
        ui.ctx().copy_text(code.to_string());
        state.copied = Some((key, Instant::now()));
    }
}

fn tab_agents(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, cfg: &Config, content: Rect, accent: Color32) {
    let p = ui.painter().clone();
    let side_w = 400.0f32.min(content.width() * 0.42);
    let main = Rect::from_min_max(content.min, pos2(content.right() - side_w - 28.0, content.bottom()));

    section_title(&p, pos2(main.left(), main.top() + 8.0), "Actividad", accent);
    let store = shared.widgets.read();
    let sessions: Vec<_> = store.sessions.iter().filter(|s| s.status != AgentStatus::Ended).collect();
    if sessions.is_empty() && store.widgets.is_empty() {
        p.text(pos2(main.left(), main.top() + 56.0), Align2::LEFT_CENTER, "Todavía no hay nada que mostrar", theme::display(22.0), theme::text());
        components::text_block(
            &p,
            pos2(main.left(), main.top() + 78.0),
            main.width().min(560.0),
            4,
            "Cuando conectes Claude Code verás aquí —y en el escritorio— en qué proyecto está, qué herramienta usa y cómo avanza su lista de tareas. Cualquier otra aplicación puede publicar sus propios widgets con las herramientas MCP o con la API local.",
            theme::body(13.5),
            theme::text_dim(),
            Align::Min,
        );
    } else {
        // Tarjetas en dos columnas, cada una en la columna más corta.
        let cols = if main.width() > 720.0 { 2 } else { 1 };
        let gap = 14.0;
        let card_w = (main.width() - gap * (cols as f32 - 1.0)) / cols as f32;
        let inner = card_w - 36.0;
        let mut heights = vec![main.top() + 28.0; cols];
        let ghost = p.with_clip_rect(Rect::NOTHING);
        enum Card<'a> {
            Session(&'a crate::widgets::AgentSession),
            Widget(&'a crate::widgets::Widget),
        }
        let cards_list = sessions.iter().map(|s| Card::Session(s)).chain(store.widgets.iter().map(Card::Widget));
        for card in cards_list {
            let measure = |painter: &Painter, origin: Pos2| match &card {
                Card::Session(s) => cards::session(painter, s, origin, inner, 12, accent, state.time),
                Card::Widget(w) => cards::widget(painter, w, origin, inner, 12, accent),
            };
            let h = measure(&ghost, pos2(0.0, 0.0)) + 32.0;
            let col = (0..cols).min_by(|a, b| heights[*a].total_cmp(&heights[*b])).unwrap_or(0);
            if heights[col] + h > main.bottom() {
                continue;
            }
            let rect = Rect::from_min_size(pos2(main.left() + col as f32 * (card_w + gap), heights[col]), vec2(card_w, h));
            components::panel(&p, rect, 0.60);
            measure(&p, rect.min + vec2(18.0, 16.0));
            heights[col] += h + gap;
        }
    }
    drop(store);

    // --- Conexión ---
    let side = Rect::from_min_max(pos2(content.right() - side_w, content.top()), content.max);
    components::panel(&p, side, 0.60);
    components::section_header(&p, side, "Conexión", accent);
    let port = shared.mcp_port.load(Ordering::Relaxed);
    let exe = exe_for_snippets();
    let url = format!("http://127.0.0.1:{port}/mcp");
    let header = if cfg.mcp.token.is_empty() { String::new() } else { format!(" --header \"Authorization: Bearer {}\"", cfg.mcp.token) };

    ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_max(side.min + vec2(18.0, 40.0), side.max - vec2(18.0, 12.0))), |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if port == 0 {
                let text = if cfg.mcp.enabled { "El servidor MCP está arrancando…" } else { "El servidor MCP está apagado. Se enciende en Ajustes › Agentes y MCP." };
                ui.label(egui::RichText::new(text).color(theme::WARN));
                return;
            }
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(12.0, 16.0), Sense::hover());
                components::dot(ui.painter(), dot.center(), 3.5, theme::OK);
                ui.label(egui::RichText::new(format!("Servidor MCP activo · {url}")).font(theme::body(12.5)).color(theme::text()));
            });
            code_box(ui, state, "mcp", "1 · Claude Code: herramientas MCP", "Claude podrá publicar widgets, avisarte y ordenar tus apps.", &format!("claude mcp add --transport http --scope user lightdesktop {url}{header}"));
            if state.hooks_checked.map_or(true, |(at, _)| at.elapsed() > Duration::from_secs(5)) {
                let old = claude_settings_path().and_then(|path| std::fs::read_to_string(path).ok()).map_or(false, |text| hooks_go_through_a_shell(&text));
                state.hooks_checked = Some((Instant::now(), old));
            }
            if state.hooks_checked.map_or(false, |(_, old)| old) {
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Tus hooks de Claude Code son de la forma antigua, que abre una ventana de comandos en cada acción. Sustitúyelos por el bloque de abajo.").font(theme::body(12.5)).color(theme::WARN));
            }
            code_box(ui, state, "hooks", "2 · Claude Code: tareas en vivo", "Pega esto en ~/.claude/settings.json. Así LightDesktop ve cada sesión sin que el modelo tenga que hacer nada, y sin ventanas de comandos.", &hooks_snippet(&exe));
            code_box(
                ui,
                state,
                "stdio",
                "3 · Claude Desktop y otros programas (stdio)",
                "Para los que solo admiten servidores por línea de comandos.",
                &serde_json::to_string_pretty(&serde_json::json!({ "mcpServers": { "lightdesktop": { "command": exe, "args": ["mcp"] } } })).unwrap_or_default(),
            );
            code_box(ui, state, "curl", "4 · Scripts y otras aplicaciones", "Sin MCP: una petición HTTP local basta para crear un widget.", &rest_snippet(port, &cfg.mcp.token, cfg!(windows)));
            keys::follow(ui);
        });
    });
}

// ---------------------------------------------------------------------------
// DISPOSITIVO
// ---------------------------------------------------------------------------

/// Los paneles a su tamaño; si no caben en la pantalla, se desplazan.
fn tab_device(ui: &mut egui::Ui, shared: &Arc<Shared>, content: Rect, accent: Color32) {
    ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
        egui::ScrollArea::vertical().id_salt("dispositivo").auto_shrink([false, false]).show(ui, |ui| {
            let memory = ui.scope_id().with("alto-total");
            let needed = ui.data(|d| d.get_temp::<f32>(memory)).unwrap_or(0.0);
            let bar = if needed > content.height() + 1.0 { 14.0 } else { 0.0 };
            let (rect, _) = ui.allocate_exact_size(vec2(content.width() - bar, needed), Sense::hover());
            let height = device_panels(ui, shared, Rect::from_min_size(rect.min, vec2(rect.width(), content.height())), accent);
            if (height - needed).abs() > 0.5 {
                ui.data_mut(|d| d.insert_temp(memory, height));
                ui.ctx().request_repaint();
            }
            keys::follow(ui);
        });
    });
}

/// Devuelve el alto que ocupan.
fn device_panels(ui: &mut egui::Ui, shared: &Arc<Shared>, content: Rect, accent: Color32) -> f32 {
    shared.want_detail();
    let p = ui.painter().clone();
    let m = shared.metrics.read().clone();
    let report = health::evaluate(&m, &shared.probe.read());
    let gap = 16.0;
    // Cada panel mide lo que ocupa su contenido, que se sabe del dibujo anterior: sin medio panel vacío.
    let memory = ui.scope_id().with("altos");
    let ctx = ui.ctx().clone();
    let tall = |i: usize| ctx.data(|d| d.get_temp::<f32>(memory.with(i)));
    let measured = |i: usize, height: f32| {
        if tall(i).is_none_or(|h| (h - height).abs() > 0.5) {
            ctx.data_mut(|d| d.insert_temp(memory.with(i), height));
            ctx.request_repaint();
        }
    };
    const CARE_H: f32 = 154.0;
    // De pie (una pantalla girada), dos columnas y dos pisos; si no, tres columnas.
    let upright = content.width() < 1080.0 && content.height() > 1300.0;
    let col_w = if upright { (content.width() - gap) / 2.0 } else { (content.width() - gap * 2.0) / 3.0 };
    let below = |i: usize| content.top() + tall(i).unwrap_or(content.height() / 2.0) + gap;
    let column = |i: usize| {
        let (x, top) = match i {
            1 if upright => (0, below(0)),
            2 if upright => (1, content.top()),
            _ => (i, content.top()),
        };
        let room = content.bottom() - top - if i == 2 { CARE_H + gap } else { 0.0 };
        Rect::from_min_size(pos2(content.left() + x as f32 * (col_w + gap), top), vec2(col_w, tall(i).unwrap_or(room)))
    };
    let pad = 22.0;

    // --- Salud ---
    let rect = column(0);
    components::panel(&p, rect, 0.60);
    let mut y = components::section_header(&p, rect, "Salud del equipo", accent) + 6.0;
    let color = desktop::level_color(report.level());
    let center = pos2(rect.left() + pad + 56.0, y + 56.0);
    components::ring(&p, center, 52.0, 8.0, report.score as f32 / 100.0, color);
    p.text(pos2(center.x, center.y - 4.0), Align2::CENTER_CENTER, report.score.to_string(), theme::display(38.0), theme::text());
    components::caps(&p, pos2(center.x, center.y + 24.0), Align2::CENTER_CENTER, "de 100", 8.5, theme::text_faint());
    p.text(pos2(center.x + 78.0, y + 40.0), Align2::LEFT_CENTER, report.verdict(), theme::display(28.0), theme::text());
    let room = col_w - pad * 2.0 - 134.0;
    if room > 100.0 {
        components::text_block(&p, pos2(center.x + 78.0, y + 60.0), room, 4, "Nota calculada con las comprobaciones de abajo. Nada sale de este equipo.", theme::body(12.0), theme::text_dim(), Align::Min);
    }
    y += 132.0;
    for check in &report.checks {
        p.hline((rect.left() + pad)..=(rect.right() - pad), y, Stroke::new(1.0, theme::line()));
        level_mark(&p, pos2(rect.left() + pad + 6.0, y + 22.0), check.level);
        components::text_fit(&p, pos2(rect.left() + pad + 22.0, y + 15.0), Align2::LEFT_CENTER, col_w - pad * 2.0 - 22.0, &check.label, theme::bold(13.0), theme::text());
        components::text_fit(&p, pos2(rect.left() + pad + 22.0, y + 31.0), Align2::LEFT_CENTER, col_w - pad * 2.0 - 22.0, &check.detail, theme::body(12.0), theme::text_dim());
        y += 44.0;
    }
    measured(0, y + 10.0 - rect.top());

    // --- Rendimiento ---
    let rect = column(1);
    components::panel(&p, rect, 0.60);
    let mut y = components::section_header(&p, rect, "Rendimiento", accent);
    let x = rect.left() + pad;
    let w = col_w - pad * 2.0;
    // Con un juego abierto las cifras no van en tiempo real: se dice aquí mismo.
    let rhythm = match m.sampling {
        // Con LowEnd se mide al ritmo normal mientras esta pestaña está a la vista.
        Sampling::Live | Sampling::Spaced(_) => None,
        Sampling::Slow(secs) => Some(format!("juego abierto · una medida cada {secs} s")),
        Sampling::Paused => Some("juego abierto · medición en pausa".to_string()),
    };
    if let Some(text) = rhythm {
        components::text_fit(&p, pos2(rect.right() - pad, rect.top() + 20.0), Align2::RIGHT_CENTER, w - 130.0, &text, theme::body(11.5), theme::WARN);
    }

    let cpu_color = components::load_color(m.cpu / 100.0, accent);
    let value = p.text(pos2(x, y + 18.0), Align2::LEFT_CENTER, format!("{:.0} %", m.cpu), theme::display(30.0), theme::text());
    components::caps(&p, pos2(value.right() + 10.0, y + 22.0), Align2::LEFT_CENTER, "CPU", 10.0, theme::text_dim());
    let cpu_name = m.cpu_name.replace("(R)", "").replace("(TM)", "").replace(" CPU", "").replace(" Processor", "");
    components::text_fit(&p, pos2(x + w, y + 22.0), Align2::RIGHT_CENTER, w - value.width() - 50.0, &format!("{} · {} hilos", cpu_name.split_whitespace().collect::<Vec<_>>().join(" "), m.cores), theme::body(11.5), theme::text_faint());
    let cpu: Vec<f32> = m.cpu_history.iter().copied().collect();
    components::sparkline(&p, Rect::from_min_size(pos2(x, y + 42.0), vec2(w, 60.0)), &cpu, cpu_color);
    y += 120.0;

    let mem = m.mem_fraction();
    p.text(pos2(x, y), Align2::LEFT_CENTER, "Memoria", theme::bold(13.0), theme::text());
    p.text(pos2(x + w, y), Align2::RIGHT_CENTER, format!("{} de {}", system::fmt_bytes(m.mem_used), system::fmt_bytes(m.mem_total)), theme::body(12.0), theme::text_dim());
    components::meter(&p, Rect::from_min_size(pos2(x, y + 13.0), vec2(w, 6.0)), mem, components::load_color(mem, accent));
    y += 40.0;

    if let Some(gpu) = &m.gpu {
        let load = gpu.usage / 100.0;
        p.text(pos2(x, y), Align2::LEFT_CENTER, "Gráfica", theme::bold(13.0), theme::text());
        let memory = match gpu.mem_fraction() {
            Some(_) => format!(" · {} de {}", system::fmt_bytes(gpu.mem_used), system::fmt_bytes(gpu.mem_total)),
            None if gpu.mem_used > 0 => format!(" · {} de vídeo", system::fmt_bytes(gpu.mem_used)),
            None => String::new(),
        };
        let value = p.text(pos2(x + w, y), Align2::RIGHT_CENTER, format!("{:.0} %{memory}", gpu.usage), theme::body(12.0), theme::text_dim());
        components::text_fit(&p, pos2(x + 62.0, y), Align2::LEFT_CENTER, w - 62.0 - value.width() - 10.0, &gpu.name, theme::body(11.5), theme::text_faint());
        let history: Vec<f32> = m.gpu_history.iter().copied().collect();
        components::sparkline(&p, Rect::from_min_size(pos2(x, y + 14.0), vec2(w, 30.0)), &history, components::load_color(load, accent));
        y += 62.0;
    }

    p.text(pos2(x, y), Align2::LEFT_CENTER, "Red", theme::bold(13.0), theme::text());
    p.text(pos2(x + w, y), Align2::RIGHT_CENTER, format!("bajada {} · subida {}", system::fmt_rate(m.net_rx), system::fmt_rate(m.net_tx)), theme::body(12.0), theme::text_dim());
    let peak = m.net_history.iter().copied().fold(1.0f32, f32::max);
    let net: Vec<f32> = m.net_history.iter().map(|v| v / peak).collect();
    components::sparkline(&p, Rect::from_min_size(pos2(x, y + 14.0), vec2(w, 36.0)), &net, theme::alpha(accent, 0.8));
    y += 70.0;

    let mut facts = vec![("Encendido", system::fmt_duration(m.uptime_secs))];
    if let Some(b) = m.battery {
        facts.push(("Batería", format!("{} %{}", b.percent, if b.charging { " · cargando" } else if b.plugged { " · enchufado" } else { "" })));
    }
    if let Some(t) = m.max_temp {
        facts.push(("Temperatura", format!("{t:.0} °C")));
    }
    for (label, value) in facts {
        p.text(pos2(x, y), Align2::LEFT_CENTER, label, theme::bold(13.0), theme::text());
        p.text(pos2(x + w, y), Align2::RIGHT_CENTER, value, theme::body(12.0), theme::text_dim());
        y += 26.0;
    }

    y += 8.0;
    components::caps(&p, pos2(x, y), Align2::LEFT_CENTER, "Procesos por memoria", 9.5, theme::text_faint());
    y += 20.0;
    if m.top_procs.is_empty() {
        p.text(pos2(x, y), Align2::LEFT_CENTER, "Midiendo…", theme::body(12.0), theme::text_faint());
    }
    for proc in &m.top_procs {
        components::text_fit(&p, pos2(x, y), Align2::LEFT_CENTER, w - 150.0, &system::usage::pretty_exe(&proc.name), theme::body(12.5), theme::text_dim());
        p.text(pos2(x + w - 80.0, y), Align2::RIGHT_CENTER, format!("{:.0} %", proc.cpu / m.cores.max(1) as f32), theme::body(12.0), theme::text_faint());
        p.text(pos2(x + w, y), Align2::RIGHT_CENTER, system::fmt_bytes(proc.mem), theme::body(12.0), theme::text_dim());
        y += 22.0;
    }
    if m.top_procs.is_empty() {
        y += 22.0;
    }
    measured(1, y + 6.0 - rect.top());

    // --- Mantenimiento ---
    let rect = column(2);
    let care = Rect::from_min_size(pos2(rect.left(), rect.bottom() + gap), vec2(col_w, CARE_H));
    toolkit_panel(ui, shared, care, accent);

    // --- Espacio y uso ---
    components::panel(&p, rect, 0.60);
    let mut y = components::section_header(&p, rect, "Espacio", accent);
    let x = rect.left() + pad;
    for d in m.disks.iter().take(5) {
        let used = d.used_fraction();
        let name = d.mount.trim_end_matches(['\\', '/']);
        let name = if name.is_empty() { "/" } else { name };
        let kind = if d.removable { "extraíble".to_string() } else { d.kind.clone() };
        let free = p.text(pos2(x + w, y + 6.0), Align2::RIGHT_CENTER, format!("{} libres de {}", system::fmt_bytes(d.free), system::fmt_bytes(d.total)), theme::body(12.0), theme::text_dim());
        let room = free.left() - x - 12.0 - if d.removable { 74.0 } else { 0.0 };
        let named = components::text_fit(&p, pos2(x, y + 6.0), Align2::LEFT_CENTER, room, &format!("{name}  {kind}"), theme::bold(13.0), theme::text());
        if d.removable {
            let r = Rect::from_min_size(pos2(named.right() + 10.0, y - 5.0), vec2(64.0, 22.0));
            let resp = ui.interact(r, ui.scope_id().with(("expulsar", &d.mount)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Expulsar {name}")));
            p.rect(r, theme::radius(5.0), theme::alpha(accent, if resp.hovered() { 0.20 } else { 0.08 }), Stroke::new(1.0, theme::alpha(accent, 0.45)), egui::StrokeKind::Inside);
            p.text(r.center(), Align2::CENTER_CENTER, "Expulsar", theme::body(11.5), theme::text());
            if resp.clicked() {
                shared.eject(&d.mount);
            }
        }
        components::meter(&p, Rect::from_min_size(pos2(x, y + 20.0), vec2(w, 6.0)), used, if health::counts(d) { components::disk_color(used, accent) } else { accent });
        y += 44.0;
    }
    y += 6.0;
    p.hline((rect.left() + pad)..=(rect.right() - pad), y, Stroke::new(1.0, theme::line()));
    y += 20.0;
    components::caps(&p, pos2(x, y), Align2::LEFT_CENTER, "Uso de hoy", 10.5, theme::text_dim());
    y += 28.0;

    let today = system::usage::today_key();
    let (active, top, days) = {
        let usage = shared.usage.lock();
        (usage.day(&today).active_secs, usage.top_apps(&today, 5), usage.last_days(7))
    };
    let value = p.text(pos2(x, y), Align2::LEFT_CENTER, system::fmt_duration(active as u64), theme::display(26.0), theme::text());
    p.text(pos2(value.right() + 10.0, y + 4.0), Align2::LEFT_CENTER, "activo hoy", theme::body(12.0), theme::text_faint());
    y += 30.0;
    let max = top.first().map(|(_, s)| *s).unwrap_or(1.0).max(1.0);
    for (name, secs) in &top {
        components::text_fit(&p, pos2(x, y), Align2::LEFT_CENTER, 120.0, name, theme::body(12.5), theme::text_dim());
        let time = p.text(pos2(x + w, y), Align2::RIGHT_CENTER, system::fmt_duration(*secs as u64), theme::body(12.0), theme::text_faint());
        components::meter(&p, Rect::from_min_max(pos2(x + 130.0, y - 2.5), pos2(time.left() - 10.0, y + 2.5)), (*secs / max) as f32, theme::alpha(accent, 0.85));
        y += 24.0;
    }

    // Últimos 7 días en barras.
    if days.len() > 1 {
        y += 12.0;
        components::caps(&p, pos2(x, y), Align2::LEFT_CENTER, "Últimos días", 9.5, theme::text_faint());
        y += 16.0;
        let chart = Rect::from_min_size(pos2(x, y), vec2(w, 64.0));
        let peak = days.iter().map(|(_, s)| *s).fold(1.0f64, f64::max);
        let slot = chart.width() / days.len() as f32;
        for (i, (label, secs)) in days.iter().enumerate() {
            let h = (chart.height() * (*secs / peak) as f32).max(2.0);
            let bar = Rect::from_min_max(pos2(chart.left() + slot * i as f32 + slot * 0.22, chart.bottom() - h), pos2(chart.left() + slot * (i as f32 + 1.0) - slot * 0.22, chart.bottom()));
            let last = i + 1 == days.len();
            p.rect_filled(bar, 3.0, theme::alpha(accent, if last { 0.95 } else { 0.45 }));
            p.text(pos2(bar.center().x, chart.bottom() + 12.0), Align2::CENTER_CENTER, label, theme::body(10.0), theme::text_faint());
        }
        y = chart.bottom() + 26.0;
    }
    measured(2, y + 6.0 - rect.top());
    (0..3).map(|i| column(i).bottom() + if i == 2 { CARE_H + gap } else { 0.0 }).fold(0.0, f32::max) - content.top()
}

/// Cómo va una comprobación: la forma lo dice igual que el color.
fn level_mark(p: &Painter, center: Pos2, level: health::Level) {
    let color = desktop::level_color(level);
    let at = Rect::from_center_size(center, vec2(11.0, 11.0));
    match level {
        health::Level::Ok => components::icon(p, Icon::Check, at, color),
        health::Level::Bad => components::icon(p, Icon::Close, at.shrink(1.0), color),
        health::Level::Warn => {
            p.circle_filled(center, 7.0, theme::alpha(color, 0.20));
            p.text(center, Align2::CENTER_CENTER, "!", theme::bold(12.0), color);
        }
        health::Level::Unknown => {
            p.hline((center.x - 4.0)..=(center.x + 4.0), center.y, Stroke::new(1.5, color));
        }
    }
}

/// Another's Toolbox: LightDesktop mira y explica; lo que cambia Windows se hace en su ventana,
/// que es la que tiene permisos de administrador.
fn toolkit_panel(ui: &mut egui::Ui, shared: &Arc<Shared>, rect: Rect, accent: Color32) {
    let p = ui.painter().clone();
    components::panel(&p, rect, 0.60);
    let y = components::section_header(&p, rect, "Mantenimiento", accent);
    let (x, w) = (rect.left() + 22.0, rect.width() - 44.0);
    let (opening, error) = {
        let view = shared.toolkit.lock();
        (view.opening, view.error.clone())
    };
    let (text, color) = match &error {
        _ if opening => ("Esperando el permiso de administrador…".to_string(), theme::text_dim()),
        Some(err) => (format!("No se abrió: {err}."), theme::WARN),
        None => ("Limpiar el disco, optimizar Windows, telemetría, arranque e informe de salud. Enseña qué va a cambiar y casi todo se puede deshacer.".to_string(), theme::text_dim()),
    };
    components::text_block(&p, pos2(x, y - 4.0), w, 3, &text, theme::body(12.5), color, Align::Min);
    let button = Rect::from_min_size(pos2(x, rect.bottom() - 48.0), vec2(w.min(230.0), 32.0));
    let label = egui::RichText::new(format!("Abrir {}", crate::toolkit::NAME)).font(theme::bold(13.0));
    if ui.add_enabled_ui(!opening, |ui| ui.put(button, egui::Button::new(label))).inner.clicked() {
        shared.open_toolkit();
    }
    let room = rect.right() - 22.0 - button.right() - 12.0;
    let hint = if room > 122.0 { "Pide administrador" } else { "Pide permiso" };
    if room > 70.0 {
        components::text_fit(&p, pos2(button.right() + 12.0, button.center().y), Align2::LEFT_CENTER, room, hint, theme::body(12.0), theme::text_faint());
    }
}

// ---------------------------------------------------------------------------
// Bienvenida (primer arranque)
// ---------------------------------------------------------------------------

fn onboarding(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, full: Rect, accent: Color32, tiles: &[Tile]) {
    let p = ui.painter().clone();
    let modest = shared.modest();
    let height = if modest.is_some() { 506.0f32 } else { 470.0 };
    let card = Rect::from_center_size(full.center(), vec2(620.0f32.min(full.width() - 40.0), height.min(full.height() - 40.0)));
    p.rect(card, theme::radius(14.0), theme::alpha(theme::panel(), 0.94), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
    let x = card.left() + 40.0;
    let w = card.width() - 80.0;

    components::icon(&p, Icon::Logo, Rect::from_min_size(pos2(x, card.top() + 38.0), vec2(26.0, 26.0)), accent);
    components::caps(&p, pos2(x + 40.0, card.top() + 51.0), Align2::LEFT_CENTER, "Bienvenida", 11.0, theme::text_dim());
    p.text(pos2(x, card.top() + 100.0), Align2::LEFT_CENTER, "Tu escritorio, ordenado", theme::display(32.0), theme::text());

    let (scanning, scans) = {
        let c = shared.catalog.read();
        (c.scanning, c.scans)
    };
    let ready = scans > 0 && !scanning;
    let visible = tiles.iter().filter(|t| !t.hidden).count();
    let mut y = card.top() + 136.0;
    if ready {
        let used = CATEGORIES.iter().filter(|c| tiles.iter().any(|t| !t.hidden && t.category == c.id)).count();
        components::text_block(&p, pos2(x, y), w, 2, &format!("He leído las aplicaciones de este equipo: {visible} repartidas en {used} categorías. Las que se instalen después aparecerán solas."), theme::body(14.0), theme::text_dim(), Align::Min);
        y += 52.0;
        // Reparto por categoría en una sola barra segmentada.
        let bar = Rect::from_min_size(pos2(x, y), vec2(w, 8.0));
        let mut cx = bar.left();
        for category in CATEGORIES {
            let count = tiles.iter().filter(|t| !t.hidden && t.category == category.id).count();
            if count == 0 {
                continue;
            }
            let seg = w * count as f32 / visible.max(1) as f32;
            p.rect_filled(Rect::from_min_size(pos2(cx, bar.top()), vec2((seg - 2.0).max(1.0), 8.0)), 2.0, theme::rgb(category.color));
            cx += seg;
        }
        y += 22.0;
        let mut lx = x;
        for category in CATEGORIES {
            let count = tiles.iter().filter(|t| !t.hidden && t.category == category.id).count();
            if count == 0 {
                continue;
            }
            p.circle_filled(pos2(lx + 4.0, y + 7.0), 3.5, theme::rgb(category.color));
            let label = p.text(pos2(lx + 13.0, y + 7.0), Align2::LEFT_CENTER, format!("{} {count}", category.name), theme::body(11.5), theme::text_dim());
            lx = label.right() + 14.0;
            if lx > x + w - 90.0 {
                lx = x;
                y += 20.0;
            }
        }
        y += 34.0;
    } else {
        components::text_block(&p, pos2(x, y), w, 2, "Estoy leyendo las aplicaciones de este equipo para ordenarlas por trabajo, juegos, productividad, IA y demás.", theme::body(14.0), theme::text_dim(), Align::Min);
        y += 56.0;
        // Barra indeterminada mientras dura el escaneo.
        let bar = Rect::from_min_size(pos2(x, y), vec2(w, 6.0));
        p.rect_filled(bar, 3.0, theme::white(0.07));
        let t = (state.time * 0.9).fract() as f32;
        let seg_w = w * 0.28;
        let left = bar.left() + (w + seg_w) * t - seg_w;
        let seg = Rect::from_min_max(pos2(left.max(bar.left()), bar.top()), pos2((left + seg_w).min(bar.right()), bar.bottom()));
        if seg.width() > 0.0 {
            p.rect_filled(seg, 3.0, accent);
        }
        y += 50.0;
    }

    ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_max(pos2(x, y), pos2(x + w, card.bottom() - 84.0))), |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.checkbox(&mut state.onboarding_hide_taskbar, "Sustituir la barra de tareas de Windows por la de LightDesktop");
        ui.checkbox(&mut state.onboarding_autostart, "Instalar en mi perfil e iniciar con Windows");
        // Se ofrece, pero no se marca solo.
        if let Some(why) = &modest {
            ui.checkbox(&mut state.onboarding_low_end, "LowEnd, recomendado aquí: fondo quieto y sin efectos").on_hover_text(why);
        }
        note(ui, "Todo se puede cambiar luego en Ajustes. Al salir, Windows recupera su barra.");
    });

    let button = Rect::from_min_size(pos2(card.right() - 40.0 - 170.0, card.bottom() - 70.0), vec2(170.0, 42.0));
    let resp = ui.interact(button, ui.scope_id().with("start"), if ready { Sense::click() } else { Sense::hover() });
    named(&resp, Role::Button, if ready { "Empezar" } else { "Leyendo las aplicaciones del equipo" });
    let fill = if !ready { theme::white(0.06) } else if resp.hovered() || resp.has_focus() { theme::mix(accent, Color32::WHITE, 0.15) } else { accent };
    p.rect_filled(button, theme::radius(8.0), fill);
    p.text(button.center(), Align2::CENTER_CENTER, if ready { "Empezar" } else { "Un momento…" }, theme::bold(14.5), if ready { theme::bg0() } else { theme::text_faint() });
    p.text(pos2(x, button.center().y), Align2::LEFT_CENTER, "Ctrl+Alt+Espacio abre este panel cuando quieras", theme::body(12.0), theme::text_faint());

    if ready && resp.clicked() {
        let (hide, low_end) = (state.onboarding_hide_taskbar, state.onboarding_low_end);
        let mut autostart = false;
        if state.onboarding_autostart {
            match crate::platform::install_self().and_then(|_| crate::platform::set_autostart(true)) {
                Ok(()) => autostart = true,
                Err(err) => {
                    shared.toast("No se pudo instalar", &err, crate::widgets::ToastLevel::Warning, 8, None);
                }
            }
        }
        shared.update_config(|c| {
            c.first_run_done = true;
            c.news_seen = crate::news::latest().id().to_string();
            c.bar.hide_native_taskbar = hide;
            c.autostart = autostart;
            c.performance.low_end |= low_end;
        });
        shared.ui.lock().onboarding = false;
    }
}

// ---------------------------------------------------------------------------

/// El botón de encendido del Director y su menú: bloquear, suspender, cerrar sesión, reiniciar y
/// apagar. Lo que cierra programas pide mantener pulsado, para que no se dispare sin querer.
fn power_menu(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, button: Rect, accent: Color32) {
    const HOLD_SECS: f32 = 0.8;
    const ROW_H: f32 = 38.0;
    let p = ui.painter().clone();
    let resp = ui.interact(button, ui.scope_id().with("power-button"), Sense::click()).on_hover_text("Sesión y energía");
    named(&resp, Role::Button, "Sesión y energía");
    let lit = state.power_open || resp.hovered() || resp.has_focus();
    p.rect(button, theme::radius(8.0), theme::alpha(theme::panel(), 0.85), Stroke::new(1.0, if lit { theme::alpha(accent, 0.8) } else { theme::line_hi() }), StrokeKind::Inside);
    components::icon(&p, Icon::Power, Rect::from_center_size(button.center(), vec2(15.0, 15.0)), if lit { theme::text() } else { theme::text_dim() });
    if resp.clicked() {
        state.power_open = !state.power_open;
        state.power_hold = None;
    }
    state.power_layer = None;
    if !state.power_open {
        return;
    }

    let actions = crate::platform::power_available();
    let error = shared.power_error.lock().clone();
    let width = 250.0;
    let height = 16.0 + actions.len() as f32 * ROW_H + 26.0 + if error.is_some() { 34.0 } else { 0.0 };
    let menu = Rect::from_min_size(pos2(button.right() - width, button.bottom() + 8.0), vec2(width, height));
    // Tapa lo que hay debajo: un clic en el menú no puede abrir la app que queda detrás.
    let area = egui::Area::new(ui.scope_id().with("power-menu")).order(egui::Order::Foreground).fixed_pos(menu.min).show(ui.ctx(), |ui| {
        let (_, backdrop) = ui.allocate_exact_size(menu.size(), Sense::CLICK);
        let p = ui.painter().clone();
        components::shadow(&p, menu, 10.0);
        p.rect_filled(menu, theme::radius(10.0), theme::bg0());
        p.rect(menu, theme::radius(10.0), theme::panel(), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        let mut y = menu.top() + 8.0;
        let mut holding = None;
        for action in &actions {
            let row = Rect::from_min_size(pos2(menu.left() + 8.0, y), vec2(width - 16.0, ROW_H - 4.0));
            let resp = ui.interact(row, ui.scope_id().with(("power", action.id())), Sense::click_and_drag());
            let hold = action.needs_hold();
            let color = if hold { theme::BAD } else { accent };
            named(&resp, Role::MenuItem, if hold { format!("{}: mantén pulsado", action.label()) } else { action.label().to_string() });
            if resp.hovered() || resp.has_focus() {
                p.rect(row, theme::radius(6.0), theme::alpha(color, 0.10), Stroke::new(1.0, theme::alpha(color, 0.55)), StrokeKind::Inside);
            }
            let mut fire = !hold && resp.clicked();
            let going = state.power_hold.filter(|(held, _)| held == action).map(|(_, secs)| secs);
            if hold && keys::held(ui, &resp, going.is_some()) {
                let held = going.unwrap_or(0.0) + dt;
                holding = Some((*action, held));
                p.rect_filled(Rect::from_min_size(row.min, vec2(row.width() * (held / HOLD_SECS).min(1.0), row.height())), theme::radius(6.0), theme::alpha(color, 0.35));
                fire = held >= HOLD_SECS;
                ui.ctx().request_repaint();
            }
            p.text(pos2(row.left() + 12.0, row.center().y), Align2::LEFT_CENTER, action.label(), theme::bold(13.5), theme::text());
            if hold {
                p.text(pos2(row.right() - 10.0, row.center().y), Align2::RIGHT_CENTER, "mantén pulsado", theme::body(11.5), theme::text_faint());
            }
            if fire {
                holding = None;
                state.power_open = false;
                shared.power(*action);
            }
            y += ROW_H;
        }
        state.power_hold = holding;
        p.text(pos2(menu.left() + 20.0, y + 10.0), Align2::LEFT_CENTER, "Win+L bloquea desde cualquier sitio", theme::body(11.5), theme::text_faint());
        if let Some(error) = &error {
            components::text_fit(&p, pos2(menu.left() + 20.0, y + 36.0), Align2::LEFT_CENTER, width - 40.0, error, theme::body(11.5), theme::BAD);
        }
        backdrop
    });
    // Un clic fuera lo cierra (el del propio botón ya lo ha alternado arriba).
    let clicked_outside = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().map_or(false, |pos| !menu.contains(pos) && !button.contains(pos)));
    if clicked_outside {
        state.power_open = false;
        state.power_hold = None;
    }
    state.power_layer = Some(area.response.layer_id);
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
