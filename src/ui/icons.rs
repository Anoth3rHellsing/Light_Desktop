//! Los iconos del escritorio, apilados por tipo: selección, teclado, cambiar el nombre y arrastrar.
//! Lo que se hace con los archivos lo hace Windows (ver `platform::desktop_do`).

use super::components::{self, Icon, State};
use crate::platform::{self, DeskDone, DeskHost, DeskKey, DeskOp, DeskWant};
use crate::state::{shortcut_name, DesktopItem, Shared, DESKTOP_GROUPS};
use crate::theme;
use crate::widgets::ToastLevel;
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, Key, Pos2, PointerButton, Rect, Sense, Stroke, StrokeKind};
use parking_lot::Mutex;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CELL: f32 = 94.0;
const COLS: usize = 3;
const MAX_ROWS: usize = 4;
const GAP: f32 = 12.0;
pub const STACK_W: f32 = COLS as f32 * CELL + 16.0;
/// Lo que Windows no admite en un nombre.
const FORBIDDEN: [char; 9] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];
/// Entre el segundo clic pausado y ponerse a escribir: lo que tarda en no ser un doble clic.
const SLOW_CLICK: Duration = Duration::from_millis(600);

// ---------------------------------------------------------------------------
// Selección
// ---------------------------------------------------------------------------

/// Qué está elegido. `anchor` es desde donde cuenta Mayús; `cursor`, donde está el teclado.
#[derive(Default)]
pub struct Selection {
    chosen: BTreeSet<String>,
    anchor: Option<String>,
    cursor: Option<String>,
}

impl Selection {
    fn has(&self, path: &str) -> bool {
        self.chosen.contains(path)
    }

    fn only(&mut self, path: &str) {
        self.chosen = BTreeSet::from([path.to_string()]);
        self.anchor = Some(path.to_string());
        self.cursor = self.anchor.clone();
    }

    fn clear(&mut self) {
        self.chosen.clear();
    }

    /// Al pulsar. Sobre algo ya elegido no cambia nada todavía: puede ser el principio de un arrastre.
    fn press(&mut self, order: &[&str], path: &str, ctrl: bool, shift: bool) {
        if shift {
            let place = |wanted: &str| order.iter().position(|other| *other == wanted);
            let from = self.anchor.as_deref().and_then(place).unwrap_or(0);
            let to = place(path).unwrap_or(from);
            if !ctrl {
                self.chosen.clear();
            }
            self.chosen.extend(order[from.min(to)..=from.max(to)].iter().map(|path| path.to_string()));
            self.cursor = Some(path.to_string());
        } else if ctrl {
            self.chosen.insert(path.to_string());
            self.anchor = Some(path.to_string());
            self.cursor = self.anchor.clone();
        } else if !self.has(path) {
            self.only(path);
        }
    }

    /// Al soltar sin haber arrastrado. `was`: ya estaba elegido antes de pulsar.
    fn release(&mut self, path: &str, ctrl: bool, shift: bool, was: bool) {
        if shift {
        } else if !ctrl {
            self.only(path);
        } else if was {
            self.chosen.remove(path);
        }
    }

    /// Lo que ya no está en el escritorio deja de estar elegido.
    fn keep(&mut self, order: &[&str]) {
        let there = |path: &String| order.contains(&path.as_str());
        self.chosen.retain(there);
        self.anchor = self.anchor.take().filter(there);
        self.cursor = self.cursor.take().filter(there);
    }

    /// En el orden en que se ven, y con el del cursor el primero: es del que sale el menú.
    fn paths(&self, order: &[&str]) -> Vec<String> {
        let mut paths: Vec<String> = order.iter().filter(|path| self.has(path)).map(|path| path.to_string()).collect();
        if let Some(at) = self.cursor.as_ref().and_then(|cursor| paths.iter().position(|path| path == cursor)) {
            paths[..=at].rotate_right(1);
        }
        paths
    }
}

/// El icono más cercano en la dirección de una flecha.
fn neighbour(spots: &[(String, Rect)], from: &str, key: Key) -> Option<String> {
    let start = spots.iter().find(|(path, _)| path == from)?.1.center();
    spots
        .iter()
        .filter_map(|(path, rect)| {
            let d = rect.center() - start;
            let (ahead, aside) = match key {
                Key::ArrowRight => (d.x, d.y),
                Key::ArrowLeft => (-d.x, d.y),
                Key::ArrowDown => (d.y, d.x),
                _ => (-d.y, d.x),
            };
            // Lo que se sale de la fila o de la columna pesa más que la distancia.
            (ahead > 1.0).then(|| (ahead + aside.abs() * 3.0, path))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, path)| path.clone())
}

// ---------------------------------------------------------------------------
// Nombres
// ---------------------------------------------------------------------------

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Lo que se edita, y cuántas letras salen marcadas: todo menos la extensión.
fn editable(item: &DesktopItem) -> (String, usize) {
    let marked = match item.name.rsplit_once('.') {
        Some((stem, _)) if !item.is_dir && !stem.is_empty() && shortcut_name(file_name(&item.path)).is_none() => stem,
        _ => &item.name,
    };
    (item.name.clone(), marked.chars().count())
}

/// El nombre completo que hay que pedirle a Windows, o `None` si no hay nada que cambiar. La extensión
/// solo cambia si se ha escrito otra (y entonces Windows avisa); borrarla sin querer no cuenta.
fn new_name(item: &DesktopItem, typed: &str) -> Option<String> {
    let typed = typed.trim().trim_end_matches(['.', ' ']);
    if typed.is_empty() || typed == item.name {
        return None;
    }
    if platform::is_system_item(&item.path) || item.is_dir {
        return Some(typed.to_string());
    }
    let before = file_name(&item.path);
    let ext = before.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map(|(_, ext)| ext);
    let keeps = shortcut_name(before).is_some() || !typed.trim_start_matches('.').contains('.');
    Some(match ext {
        Some(ext) if keeps => format!("{typed}.{ext}"),
        _ => typed.to_string(),
    })
}

// ---------------------------------------------------------------------------
// Dónde va cada cosa
// ---------------------------------------------------------------------------

fn stack_height(count: usize, max_rows: usize) -> f32 {
    let rows = count.div_ceil(COLS).min(max_rows);
    let more = if count > COLS * max_rows { 24.0 } else { 0.0 };
    44.0 + rows as f32 * CELL + more + 8.0
}

/// Cuántas filas puede enseñar cada grupo para que quepan todos en esas columnas. Lo que no se ve
/// de un grupo sigue ahí, con la rueda.
fn rows_that_fit(counts: &[usize], height: f32, columns: usize) -> usize {
    (1..=MAX_ROWS).rev().find(|rows| columns_for(counts, height, *rows) <= columns).unwrap_or(1)
}

/// Las columnas que hacen falta para enseñar todos los grupos con esas filas como mucho.
fn columns_for(counts: &[usize], height: f32, rows: usize) -> usize {
    let (mut used, mut y) = (1, 0.0);
    for count in counts {
        let h = stack_height(*count, rows);
        if y + h > height && y > 0.0 {
            used += 1;
            y = 0.0;
        }
        y += h + GAP;
    }
    used
}

/// El ancho que necesitan los iconos para que salgan todos los grupos.
pub fn width_wanted(state: &mut IconsUi, items: &Arc<Vec<DesktopItem>>, height: f32) -> f32 {
    if let Some((previous, h, width)) = &state.reserve {
        if Arc::ptr_eq(previous, items) && *h == height {
            return *width;
        }
    }
    let counts: Vec<usize> = DESKTOP_GROUPS.iter().map(|group| items.iter().filter(|item| item.group == *group).count()).filter(|count| *count > 0).collect();
    let width = if counts.is_empty() { 0.0 } else { columns_for(&counts, height, 1) as f32 * (STACK_W + GAP) - GAP };
    state.reserve = Some((items.clone(), height, width));
    width
}

/// Los grupos que caben enteros. Si no caben todos ni con una fila, los últimos se juntan en uno: ahí
/// se llega con la rueda, y nada se queda sin salir.
fn fit_groups(counts: &[usize], height: f32, columns: usize) -> usize {
    if columns_for(counts, height, 1) <= columns {
        return counts.len();
    }
    let merged = |keep: usize| counts[..keep].iter().copied().chain([counts[keep..].iter().sum()]).collect::<Vec<_>>();
    (0..counts.len() - 1).rev().find(|keep| columns_for(&merged(*keep), height, 1) <= columns).unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Estado
// ---------------------------------------------------------------------------

struct Rename {
    path: String,
    text: String,
    marked: usize,
    started: bool,
    /// Dónde está el campo: puede tapar parte de los iconos de al lado.
    field: Rect,
    /// Se ha intentado escribir algo que Windows no admite.
    refused: bool,
}

struct Press {
    path: String,
    at: Pos2,
    was: bool,
    /// Las teclas que había al pulsar: al soltar pueden haberse ido ya.
    ctrl: bool,
    shift: bool,
    /// El teclado ya era del escritorio: un segundo clic cambia el nombre.
    focused: bool,
}

#[derive(Default)]
pub struct IconsUi {
    selection: Selection,
    press: Option<Press>,
    /// El elemento en el que se ha pulsado el botón derecho.
    menu_on: Option<String>,
    /// Los clics que ha visto y dónde el último, en píxeles de pantalla (para las pruebas).
    seen: [i32; 3],
    /// De dónde sale el recuadro y lo que ya estaba elegido (con Ctrl se suma).
    marquee: Option<(Pos2, BTreeSet<String>)>,
    carrying: bool,
    rename: Option<Rename>,
    rename_at: Option<(String, Instant)>,
    /// Recién creado: en cuanto salga en la lista, a ponerle nombre.
    christen: Option<(String, Instant)>,
    /// Lo que había antes de pegar o soltar algo: lo que aparezca de más, se selecciona.
    before: Option<(BTreeSet<String>, Instant)>,
    /// Lo cortado se ve apagado mientras el portapapeles siga siendo el mismo.
    cut: Option<(Vec<String>, u32)>,
    /// Primera fila visible de cada grupo.
    scroll: BTreeMap<&'static str, usize>,
    spots: Arc<Vec<(String, Rect)>>,
    layout: Option<Arc<Layout>>,
    reserve: Option<(Arc<Vec<DesktopItem>>, f32, f32)>,
    /// Dónde empezaba el monitor y a qué escala, la última vez que se dijo dónde están.
    told: ([i32; 2], f32),
    want: Option<DeskWant>,
    was_focused: bool,
}

/// Lo que contestan las operaciones, que acaban en otros hilos.
static DONE: Mutex<Vec<DeskDone>> = Mutex::new(Vec::new());
/// Qué hay dibujado y dónde, para las pruebas (en `/api/state`).
static STATS: Mutex<Option<Arc<Drawn>>> = Mutex::new(None);

struct Drawn {
    items: Arc<Vec<DesktopItem>>,
    spots: Arc<Vec<(String, Rect)>>,
    origin: [i32; 2],
    scale: f32,
    chosen: BTreeSet<String>,
    focused: bool,
    renaming: Option<String>,
    cut: usize,
    carrying: bool,
    seen: [i32; 3],
}

pub fn stats() -> serde_json::Value {
    let Some(s) = STATS.lock().clone() else { return serde_json::Value::Null };
    let pixels = |rect: &Rect| {
        let ([l, t], [r, b]) = (to_screen(s.origin, rect.min, s.scale), to_screen(s.origin, rect.max, s.scale));
        [l, t, r, b]
    };
    let name = |path: &str| s.items.iter().find(|item| item.path == path).map(|item| item.name.as_str()).unwrap_or_default();
    serde_json::json!({
        "icons": s.spots.iter().take(60).map(|(path, rect)| serde_json::json!({ "name": name(path), "rect": pixels(rect), "selected": s.chosen.contains(path) })).collect::<Vec<_>>(),
        "selected": s.chosen.len(), "focused": s.focused, "renaming": s.renaming,
        "cut": s.cut, "carrying": s.carrying, "seen": s.seen,
        "bin": s.items.iter().find(|item| item.path == platform::BIN).map(|item| item.icon.rsplit('?').next().unwrap_or_default()),
        "last": platform::desktop_last(), "over": platform::desktop_over().map(|path| file_name(&path).to_string()),
        "can_undo": platform::desktop_can_undo(),
    })
}

fn want(shared: &Shared) -> DeskWant {
    let cfg = shared.config.read();
    DeskWant { bin: cfg.desktop.show_bin, this_pc: cfg.desktop.show_this_pc, busy: false }
}

/// Lista los archivos del escritorio cuando Windows avisa de que han cambiado.
pub fn watch(shared: &Arc<Shared>) {
    let (a, b, c, d) = (shared.clone(), shared.clone(), shared.clone(), shared.clone());
    platform::watch_desktop(DeskHost {
        want: Box::new(move || DeskWant { busy: a.playing(), ..want(&a) }),
        items: Box::new(move |items| {
            let mut current = b.desktop_items.write();
            if **current != items {
                *current = Arc::new(items);
                drop(current);
                b.repaint_desktop();
            }
        }),
        // Con el panel rápido abierto ese clic solo lo cierra, y el teclado vuelve a quien lo tenía.
        clicked: Box::new(move || {
            let panel = d.panel_monitor().is_some();
            if panel {
                d.close_panel("clic en el escritorio");
            }
            !panel
        }),
        wake: Box::new(move || c.repaint_desktop()),
    });
}

/// Se lo pide a Windows. Los fallos que él no enseña salen como aviso.
fn run(shared: &Arc<Shared>, op: DeskOp) {
    let shared = shared.clone();
    platform::desktop_do(op, move |done| {
        match done {
            DeskDone::Failed(why) => shared.toast("No se ha podido hacer", &why, ToastLevel::Warning, 8, None),
            done => DONE.lock().push(done),
        }
        shared.repaint_desktop();
    });
}

impl IconsUi {
    /// Órdenes del menú del fondo.
    pub fn create(&mut self, shared: &Arc<Shared>, folder: bool) {
        run(shared, if folder { DeskOp::NewFolder } else { DeskOp::NewText });
    }

    pub fn paste(&mut self, shared: &Arc<Shared>) {
        self.expect_more(shared);
        run(shared, DeskOp::Paste);
    }

    pub fn undo(&mut self, shared: &Arc<Shared>) {
        self.expect_more(shared);
        run(shared, DeskOp::Undo);
    }

    pub fn refresh(&mut self, shared: &Arc<Shared>) {
        shared.icons.forget(shared.desktop_items.read().iter().map(|item| item.icon.as_str()));
        platform::desktop_refresh();
    }

    fn expect_more(&mut self, shared: &Shared) {
        let there = shared.desktop_items.read().iter().map(|item| item.path.clone()).collect();
        self.before = Some((there, Instant::now()));
    }

    fn start_rename(&mut self, item: &DesktopItem) {
        let (text, marked) = editable(item);
        self.selection.only(&item.path);
        self.rename_at = None;
        self.rename = Some(Rename { path: item.path.clone(), text, marked, started: false, field: Rect::NOTHING, refused: false });
    }

    /// Lo que han contestado las operaciones y lo que ha aparecido desde el último dibujo.
    fn catch_up(&mut self, shared: &Arc<Shared>, items: &[DesktopItem], groups: &Groups, order: &[&str]) {
        for done in std::mem::take(&mut *DONE.lock()) {
            match done {
                DeskDone::Rename(path) => {
                    if let Some(item) = items.iter().find(|item| item.path == path) {
                        self.start_rename(item);
                    }
                }
                DeskDone::Renamed { from, to } => {
                    if self.selection.has(&from) {
                        self.christen = None;
                        self.before = None;
                        self.selection.only(&to);
                    }
                }
                DeskDone::Created(path) => self.christen = Some((path, Instant::now())),
                DeskDone::Cut(paths) => self.cut = Some((paths, platform::clipboard_mark())),
                DeskDone::Failed(_) => {}
            }
        }
        if platform::desktop_dropped() {
            self.expect_more_than(order);
        }
        const PATIENCE: Duration = Duration::from_secs(10);
        if let Some((path, since)) = &self.christen {
            if let Some(item) = items.iter().find(|item| item.path.eq_ignore_ascii_case(path)) {
                self.christen = None;
                self.start_rename(item);
                self.show(items, groups, &item.path);
            } else if since.elapsed() > PATIENCE {
                self.christen = None;
            }
        }
        if let Some((before, since)) = &self.before {
            let new: BTreeSet<String> = order.iter().filter(|path| !before.contains(**path)).map(|path| path.to_string()).collect();
            let expired = since.elapsed() > PATIENCE;
            if !new.is_empty() && self.rename.is_none() && self.selection.chosen != new {
                self.selection.cursor = new.first().cloned();
                self.selection.anchor = self.selection.cursor.clone();
                if let Some(path) = self.selection.cursor.clone() {
                    self.show(items, groups, &path);
                }
                self.selection.chosen = new;
            }
            if expired {
                self.before = None;
            }
        }
        // El cambio de nombre llega antes que la lista nueva: hasta entonces no se da por perdido.
        if !items.is_empty() && !self.selection.chosen.iter().all(|path| order.contains(&path.as_str())) {
            let waiting = self.selection.chosen.len() == 1 && self.rename.is_none() && self.press.is_none();
            if !waiting {
                self.selection.keep(order);
            }
        }
        if self.cut.as_ref().is_some_and(|(_, mark)| *mark != platform::clipboard_mark()) {
            self.cut = None;
        }
        if self.rename.as_ref().is_some_and(|rename| !order.contains(&rename.path.as_str())) {
            self.rename = None;
        }
        let want = want(shared);
        if self.want.replace(want).is_some_and(|before| before != want) {
            platform::desktop_refresh();
        }
    }

    fn expect_more_than(&mut self, order: &[&str]) {
        // Puede haber aparecido ya: solo cuenta como nuevo lo que no estaba en el último dibujo.
        let there = match &self.layout {
            Some(previous) => previous.items.iter().map(|item| item.path.clone()).collect(),
            None => order.iter().map(|path| path.to_string()).collect(),
        };
        self.before = Some((there, Instant::now()));
    }

    /// Coloca el grupo de ese elemento de forma que se vea.
    fn show(&mut self, items: &[DesktopItem], groups: &Groups, path: &str) {
        for (group, members) in groups {
            if let Some(at) = members.iter().position(|&i| items[i].path == path) {
                self.scroll.insert(group, at / COLS);
            }
        }
    }
}

/// Cada grupo con lo suyo, como se va a dibujar.
type Groups = Vec<(&'static str, Vec<usize>)>;

struct Layout {
    items: Arc<Vec<DesktopItem>>,
    height: f32,
    columns: usize,
    groups: Groups,
    rows: usize,
}

impl Layout {
    fn new(items: Arc<Vec<DesktopItem>>, height: f32, columns: usize) -> Self {
        let mut groups: Groups = DESKTOP_GROUPS.iter().map(|group| {
            let indices = items.iter().enumerate().filter_map(|(i, item)| (item.group == *group).then_some(i)).collect::<Vec<_>>();
            (*group, indices)
        }).filter(|(_, members)| !members.is_empty()).collect();
        let counts = |groups: &Groups| groups.iter().map(|(_, members)| members.len()).collect::<Vec<_>>();
        let keep = fit_groups(&counts(&groups), height, columns);
        if keep < groups.len() {
            let rest = groups.split_off(keep).into_iter().flat_map(|(_, members)| members).collect();
            groups.push((if keep == 0 { "Escritorio" } else { "Lo demás" }, rest));
        }
        let rows = rows_that_fit(&counts(&groups), height, columns);
        Self { items, height, columns, groups, rows }
    }
}

/// Dibuja los grupos en columnas desde la izquierda de `area` hasta `limit` y atiende el ratón y el
/// teclado. `background` es la respuesta del fondo, que se declara antes para quedar debajo.
#[allow(clippy::too_many_arguments)]
pub fn draw(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut IconsUi, monitor: usize, origin: [i32; 2], area: Rect, limit: f32, background: &egui::Response, accent: Color32) {
    let ctx = ui.ctx().clone();
    let items = shared.desktop_items.read().clone();
    let columns = (((limit - area.left() + GAP) / (STACK_W + GAP)).floor() as usize).max(1);
    let layout = state.layout.as_ref()
        .filter(|l| Arc::ptr_eq(&l.items, &items) && l.height == area.height() && l.columns == columns)
        .cloned()
        .unwrap_or_else(|| Arc::new(Layout::new(items.clone(), area.height(), columns)));
    let groups = &layout.groups;
    let order: Vec<&str> = groups.iter().flat_map(|(_, members)| members).map(|&i| items[i].path.as_str()).collect();
    // El aviso de soltar y los archivos nuevos pueden llegar en el mismo fotograma.
    // Conservar el dibujo anterior hasta identificar qué se acaba de soltar.
    state.catch_up(shared, &items, groups, &order);
    state.layout = Some(layout.clone());

    // En la vista previa de Linux no hay quien dé el teclado a la ventana.
    let focused = !cfg!(windows) || ui.input(|i| i.focused);
    let menu_open = egui::Popup::is_any_open(&ctx);
    if state.was_focused && !focused {
        if menu_open {
            egui::Popup::close_all(&ctx);
        }
        if let Some(rename) = state.rename.take() {
            commit(shared, state, &items, rename);
        }
    }
    let was_focused = std::mem::replace(&mut state.was_focused, focused);
    let field = state.rename.as_ref().map_or(Rect::NOTHING, |rename| rename.field);
    let mine = |at: Pos2| ctx.layer_id_at(at) == Some(ui.layer_id()) && !field.contains(at);
    // Qué se ha pulsado, con las teclas que había en ese momento.
    let pressed = ui.input(|i| {
        i.events.iter().rev().find_map(|event| match event {
            egui::Event::PointerButton { button, pressed: true, modifiers, pos } => Some((*button, *modifiers, *pos)),
            _ => None,
        })
    });
    // El menú sale al soltar donde se pulsó, se tarde lo que se tarde, como en Windows: egui tiene un
    // tope de tiempo, y dibujando despacio se pasa.
    let mut menu_at: Option<(Option<String>, Pos2)> = None;
    for event in ui.input(|i| i.events.clone()) {
        let egui::Event::PointerButton { button: PointerButton::Secondary, pressed, pos, .. } = event else { continue };
        let path = state.spots.iter().find(|(_, rect)| rect.contains(pos)).map(|(path, _)| path.clone());
        if pressed {
            state.menu_on = path.filter(|_| mine(pos));
        } else {
            menu_at = Some((state.menu_on.take().filter(|on| Some(on) == path.as_ref()), pos));
        }
    }
    if let Some((_, _, at)) = pressed {
        let [x, y] = to_screen(origin, at, ctx.pixels_per_point());
        state.seen = [state.seen[0] + 1, x, y];
        state.rename_at = None;
        state.before = None;
    }
    if !ui.input(|i| i.pointer.any_down()) {
        state.carrying = false;
    }
    // En un equipo lento, pulsar y empezar a arrastrar llegan en el mismo fotograma, y egui daría por
    // pulsado lo que haya debajo del ratón al final: se llevaría otro archivo. Vale dónde se pulsó.
    let pressed_at = pressed.filter(|(button, _, at)| *button == PointerButton::Primary && mine(*at)).map(|(_, _, at)| at);
    if pressed_at.is_some() {
        state.press = None;
    }
    let mods = pressed.map_or_else(|| ui.input(|i| i.modifiers), |(_, mods, _)| mods);
    let (ctrl, shift) = (mods.command, mods.shift);
    let renaming = state.rename.is_some();

    // --- El fondo: deseleccionar y recuadro --------------------------------------------------
    if pressed.is_some() && (background.is_pointer_button_down_on() || background.clicked() || background.secondary_clicked()) && !ctrl && !shift {
        state.selection.clear();
    }
    let on_icon = pressed_at.is_some_and(|at| state.spots.iter().any(|(_, rect)| rect.contains(at)));
    if background.dragged_by(PointerButton::Primary) && state.marquee.is_none() && state.press.is_none() && !on_icon && !state.carrying {
        if let Some(from) = ui.input(|i| i.pointer.press_origin()) {
            state.marquee = Some((from, state.selection.chosen.clone()));
        }
    }
    let marquee = state.marquee.as_ref().and_then(|(from, _)| Some(Rect::from_two_pos(*from, ui.input(|i| i.pointer.latest_pos())?)));
    if !background.dragged_by(PointerButton::Primary) {
        state.marquee = None;
    }

    // --- Los grupos --------------------------------------------------------------------------
    let rows = layout.rows;
    let over = platform::desktop_over();
    let tone = if focused { accent } else { theme::text_dim() };
    let p = ui.painter().clone();
    let notches = if menu_open { 0.0 } else { components::wheel_notches(ui) };
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let mut spots: Vec<(String, Rect)> = Vec::new();
    let (mut x, mut y) = (area.left(), area.top());
    let mut editor: Option<Rect> = None;
    for (group, members) in groups {
        let height = stack_height(members.len(), rows);
        if y + height > area.bottom() && y > area.top() {
            x += STACK_W + GAP;
            y = area.top();
        }
        let rect = Rect::from_min_size(pos2(x, y), vec2(STACK_W, height));
        y += height + GAP;
        components::panel(&p, rect, theme::over_wallpaper(0.50));
        components::section_header(&p, rect, group, accent);
        p.text(pos2(rect.right() - 16.0, rect.top() + 20.0), Align2::RIGHT_CENTER, members.len().to_string(), theme::body(11.5), theme::text_faint());

        // Lo que no cabe se ve con la rueda, o pasando página en la línea de abajo.
        let last_row = members.len().div_ceil(COLS).saturating_sub(rows);
        let first_row = state.scroll.entry(group).or_default();
        *first_row = (*first_row).min(last_row);
        if notches != 0.0 && last_row > 0 && pointer.is_some_and(|at| rect.contains(at)) {
            let step = notches.abs().ceil() as usize;
            *first_row = if notches > 0.0 { first_row.saturating_sub(step) } else { (*first_row + step).min(last_row) };
        }
        let first = *first_row * COLS;
        let shown = &members[first..members.len().min(first + rows * COLS)];
        if last_row > 0 {
            let line = Rect::from_min_max(pos2(rect.left() + 8.0, rect.bottom() - 30.0), pos2(rect.right() - 8.0, rect.bottom() - 6.0));
            let next = ui.interact(line, ui.scope_id().with(("desk-more", group)), Sense::CLICK);
            let color = components::surface(&p, line, 6.0, State::of(&next), accent);
            p.text(line.center(), Align2::CENTER_CENTER, format!("{}–{} de {} · ver más", first + 1, first + shown.len(), members.len()), theme::body(11.5), color);
            if next.clicked() {
                *first_row = if *first_row >= last_row { 0 } else { (*first_row + rows).min(last_row) };
                ctx.request_repaint();
            }
        }

        for (i, &index) in shown.iter().enumerate() {
            let item = &items[index];
            let at = pos2(rect.left() + 8.0 + (i % COLS) as f32 * CELL, rect.top() + 44.0 + (i / COLS) as f32 * CELL);
            let cell = Rect::from_min_size(at, vec2(CELL, CELL)).shrink(3.0);
            // Sin foco de egui: aquí las flechas y el tabulador los lleva la selección.
            let resp = ui.interact(cell, ui.scope_id().with(("desk", &item.path)), Sense::CLICK | Sense::DRAG);
            let was = state.selection.has(&item.path);
            if let Some(at) = pressed_at.filter(|at| cell.contains(*at)) {
                state.press = Some(Press { path: item.path.clone(), at, was, ctrl, shift, focused: was_focused && focused && !renaming });
                state.selection.press(&order, &item.path, ctrl, shift);
            }
            if pressed.is_some_and(|(button, _, at)| button == PointerButton::Secondary && cell.contains(at) && mine(at)) {
                if was {
                    state.selection.cursor = Some(item.path.clone());
                } else {
                    state.selection.only(&item.path);
                }
            }
            if resp.clicked() {
                if let Some(press) = state.press.take().filter(|press| press.path == item.path) {
                    let alone = state.selection.chosen.len() == 1;
                    state.selection.release(&item.path, press.ctrl, press.shift, press.was);
                    let on_name = resp.interact_pointer_pos().is_some_and(|at| at.y > cell.top() + 52.0);
                    if press.was && press.focused && alone && on_name && !press.ctrl && !press.shift {
                        state.rename_at = Some((item.path.clone(), Instant::now() + SLOW_CLICK));
                    }
                }
            }
            if resp.double_clicked() {
                state.rename_at = None;
                run(shared, DeskOp::Open(vec![item.path.clone()]));
            }
            if let Some((_, at)) = menu_at.take_if(|(on, _)| on.as_ref() == Some(&item.path)) {
                let paths = state.selection.paths(&order);
                run(shared, DeskOp::Menu { paths, at: to_screen(origin, at, ctx.pixels_per_point()), extended: shift });
            }
            if let (Some(marquee), Some((_, base))) = (marquee, &state.marquee) {
                let inside = marquee.intersects(cell.shrink(8.0));
                let chosen = if ctrl { inside != base.contains(&item.path) } else { inside || (shift && base.contains(&item.path)) };
                if !chosen {
                    state.selection.chosen.remove(&item.path);
                } else if state.selection.chosen.insert(item.path.clone()) {
                    state.selection.cursor = Some(item.path.clone());
                    state.selection.anchor = Some(item.path.clone());
                }
            }

            let receiving = over.as_deref() == Some(item.path.as_str());
            let selected = state.selection.has(&item.path);
            let look = State::of(&resp).selected(selected || receiving);
            components::surface(&p, cell, 6.0, look, if receiving { accent } else { tone });
            let fade = if state.cut.as_ref().is_some_and(|(paths, _)| paths.contains(&item.path)) { 0.45 } else { 1.0 };
            draw_icon(&p, shared, item, Rect::from_center_size(pos2(cell.center().x, cell.top() + 30.0), vec2(40.0, 40.0)), accent, fade);
            let label = Rect::from_min_max(pos2(cell.left() + 3.0, cell.top() + 54.0), cell.max - vec2(3.0, 0.0));
            if state.rename.as_ref().is_some_and(|rename| rename.path == item.path) {
                editor = Some(label);
            } else {
                components::text_block(&p, label.min + vec2(0.0, 2.0), label.width(), 2, &item.name, theme::body(11.5), theme::text().gamma_multiply(fade), Align::Center);
                // El nombre entero, cuando no cabe.
                if item.name.chars().count() > 24 && !menu_open {
                    resp.on_hover_text(&item.name);
                }
            }
            spots.push((item.path.clone(), cell));
        }
    }
    let (down, now_at) = ui.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos()));
    if down && !state.carrying && state.press.as_ref().zip(now_at).is_some_and(|(press, now)| press.at.distance(now) > 5.0) {
        state.carrying = true;
        state.press = None;
        platform::drag_out(monitor, state.selection.paths(&order));
    }
    if let Some(marquee) = marquee {
        p.rect(marquee, 0.0, theme::alpha(accent, 0.12), Stroke::new(1.0, theme::alpha(accent, 0.8)), StrokeKind::Inside);
    }

    // --- Cambiar el nombre -------------------------------------------------------------------
    if let Some((path, when)) = state.rename_at.clone() {
        let left = when.saturating_duration_since(Instant::now());
        if left.is_zero() {
            if let Some(item) = items.iter().find(|item| item.path == path) {
                state.start_rename(item);
            }
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(left);
        }
    }
    if state.rename.is_some() && editor.is_none() && renaming {
        // Su grupo se ha movido con la rueda: se da por terminado.
        if let Some(rename) = state.rename.take() {
            commit(shared, state, &items, rename);
        }
    }
    let keys = platform::desktop_keys(state.rename.is_some());
    if let Some((rect, mut rename)) = editor.and_then(|rect| Some((rect, state.rename.take()?))) {
        match edit(ui, rect, area, &mut rename, keys.contains(&DeskKey::Paste), accent) {
            Editing::Going => state.rename = Some(rename),
            Editing::Done => commit(shared, state, &items, rename),
            Editing::Cancelled => {}
        }
    } else if !menu_open && !renaming {
        // Sin mirar si la ventana tiene el teclado: si la tecla ha llegado, lo tenía al pulsarla.
        keyboard(ui, shared, state, &items, &order, &spots, origin, &keys);
    }

    publish(state, monitor, origin, ctx.pixels_per_point(), &items, spots, focused);
}

fn to_screen(origin: [i32; 2], at: Pos2, scale: f32) -> [i32; 2] {
    [origin[0] + (at.x * scale).round() as i32, origin[1] + (at.y * scale).round() as i32]
}

fn draw_icon(p: &egui::Painter, shared: &Shared, item: &DesktopItem, rect: Rect, accent: Color32, fade: f32) {
    match shared.icons.get(&item.icon) {
        Some(texture) => {
            p.image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(fade));
        }
        None if item.group == "Accesos" => components::monogram(p, rect, &item.name, accent.gamma_multiply(fade)),
        None => {
            let glyph = if item.is_dir { Icon::Folder } else { Icon::File };
            p.rect(rect, theme::radius(9.0), theme::white(0.05), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
            components::icon(p, glyph, rect.shrink(11.0), theme::text_dim().gamma_multiply(fade));
        }
    }
}

enum Editing {
    Going,
    Done,
    Cancelled,
}

/// El campo para escribir el nombre, en el sitio del nombre. Algo más ancho, para ver lo que se escribe.
fn edit(ui: &mut egui::Ui, label: Rect, area: Rect, rename: &mut Rename, paste: bool, accent: Color32) -> Editing {
    let id = ui.scope_id().with("desk-rename");
    if paste {
        if let Some(text) = platform::clipboard_text() {
            let line = text.lines().next().unwrap_or_default().to_string();
            ui.input_mut(|i| i.events.push(egui::Event::Paste(line)));
        }
    }
    let font = theme::body(12.0);
    let text_w = ui.painter().layout_no_wrap(rename.text.clone(), font.clone(), Color32::WHITE).size().x;
    let width = (text_w + 22.0).clamp(label.width(), 260.0);
    let mut rect = Rect::from_center_size(pos2(label.center().x, label.top() + 13.0), vec2(width, 26.0));
    // Que no se salga de la pantalla ni quede fuera por la izquierda.
    let push = (area.left() - rect.left()).max(0.0) - (rect.right() - area.right()).max(0.0);
    rect = rect.translate(vec2(push, 0.0));
    rename.field = rect;
    ui.painter().rect(rect, theme::radius(4.0), theme::bg0(), Stroke::new(1.5, accent), StrokeKind::Outside);
    let field = egui::TextEdit::singleline(&mut rename.text)
        .id(id)
        .font(font)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::symmetric(6, 0))
        .align(Align2::CENTER_CENTER)
        .desired_width(rect.width())
        .min_size(rect.size());
    if !rename.started {
        // Antes de dibujarlo, para que ya le llegue lo que se haya tecleado en este mismo fotograma.
        rename.started = true;
        ui.memory_mut(|memory| memory.request_focus(id));
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
        let range = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(rename.marked));
        state.cursor.set_char_range(Some(range));
        state.store(ui.ctx(), id);
        ui.ctx().request_repaint();
    }
    let resp = ui.put(rect, field);
    if rename.text.contains(FORBIDDEN) {
        rename.text.retain(|c| !FORBIDDEN.contains(&c));
        rename.refused = true;
    }
    if rename.refused {
        let hint = pos2(rect.left(), rect.bottom() + 6.0);
        let text = "Un nombre no puede llevar \\ / : * ? \" < > |";
        let galley = ui.painter().layout_no_wrap(text.into(), theme::body(12.0), theme::text());
        let back = Rect::from_min_size(hint, galley.size() + vec2(16.0, 10.0));
        ui.painter().rect(back, theme::radius(6.0), theme::panel_hi(), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
        ui.painter().galley(hint + vec2(8.0, 5.0), galley, theme::text());
    }
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        Editing::Cancelled
    } else if resp.has_focus() {
        Editing::Going
    } else {
        Editing::Done
    }
}

fn commit(shared: &Arc<Shared>, _state: &mut IconsUi, items: &[DesktopItem], rename: Rename) {
    let Some(item) = items.iter().find(|item| item.path == rename.path) else { return };
    if let Some(name) = new_name(item, &rename.text) {
        run(shared, DeskOp::Rename { path: rename.path, name });
    }
}

#[allow(clippy::too_many_arguments)]
fn keyboard(ui: &egui::Ui, shared: &Arc<Shared>, state: &mut IconsUi, items: &[DesktopItem], order: &[&str], spots: &[(String, Rect)], origin: [i32; 2], keys: &[DeskKey]) {
    let events = ui.input(|i| i.events.clone());
    let chosen = state.selection.paths(order);
    // La Papelera y Este equipo ni se copian ni se borran.
    let files: Vec<String> = chosen.iter().filter(|path| !platform::is_system_item(path)).cloned().collect();
    for key in keys {
        match key {
            DeskKey::Paste => state.paste(shared),
            DeskKey::DeleteForever if !files.is_empty() => run(shared, DeskOp::Delete { paths: files.clone(), forever: true }),
            DeskKey::Menu => {
                if let Some((_, rect)) = chosen.first().and_then(|first| spots.iter().find(|(path, _)| path == first)) {
                    run(shared, DeskOp::Menu { paths: chosen.clone(), at: to_screen(origin, rect.center(), ui.ctx().pixels_per_point()), extended: false });
                }
            }
            DeskKey::DeleteForever => {}
        }
    }
    for event in events {
        match event {
            egui::Event::Copy if !files.is_empty() => run(shared, DeskOp::Copy(files.clone())),
            egui::Event::Cut if !files.is_empty() => run(shared, DeskOp::Cut(files.clone())),
            egui::Event::Key { key, pressed: true, modifiers, repeat, .. } => match key {
                Key::Delete if !repeat && !files.is_empty() => run(shared, DeskOp::Delete { paths: files.clone(), forever: false }),
                Key::Enter if !repeat && !chosen.is_empty() && !modifiers.any() => run(shared, DeskOp::Open(chosen.clone())),
                Key::F2 => {
                    if let Some(item) = chosen.first().and_then(|first| items.iter().find(|item| item.path == *first)) {
                        state.start_rename(item);
                        ui.ctx().request_repaint();
                    }
                }
                Key::F5 => state.refresh(shared),
                Key::Z if modifiers.command && !repeat => state.undo(shared),
                Key::A if modifiers.command => state.selection.chosen = order.iter().map(|path| path.to_string()).collect(),
                Key::Escape => state.selection.clear(),
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                    let next = match &state.selection.cursor {
                        Some(cursor) => neighbour(spots, cursor, key),
                        None => spots.first().map(|(path, _)| path.clone()),
                    };
                    if let Some(next) = next {
                        if modifiers.shift {
                            state.selection.press(order, &next, false, true);
                        } else {
                            state.selection.only(&next);
                        }
                    }
                }
                _ => continue,
            },
            _ => continue,
        }
        ui.ctx().request_repaint();
    }
}

/// Le dice a Windows (y a las pruebas) dónde ha quedado cada icono, si algo ha cambiado.
fn publish(state: &mut IconsUi, monitor: usize, origin: [i32; 2], scale: f32, items: &Arc<Vec<DesktopItem>>, spots: Vec<(String, Rect)>, focused: bool) {
    let pixels = |rect: &Rect| {
        let ([l, t], [r, b]) = (to_screen(origin, rect.min, scale), to_screen(origin, rect.max, scale));
        [l, t, r, b]
    };
    // Con otra escala u otro tamaño de texto pueden ser los mismos puntos y otros píxeles.
    if *state.spots != spots || state.told != (origin, scale) {
        state.told = (origin, scale);
        platform::desktop_spots(monitor, spots.iter().map(|(path, rect)| (path.clone(), pixels(rect))).collect());
        state.spots = Arc::new(spots);
    }
    let mut stats = STATS.lock();
    let renaming = state.rename.as_ref().map(|r| r.text.as_str());
    let cut = state.cut.as_ref().map_or(0, |(paths, _)| paths.len());
    if stats.as_ref().is_some_and(|s| {
        Arc::ptr_eq(items, &s.items) && Arc::ptr_eq(&state.spots, &s.spots)
            && s.origin == origin && s.scale == scale && s.focused == focused
            && s.seen == state.seen && s.carrying == state.carrying && s.cut == cut
            && s.renaming.as_deref() == renaming && s.chosen == state.selection.chosen
    }) {
        return;
    }
    *stats = Some(Arc::new(Drawn {
        items: items.clone(), spots: state.spots.clone(), origin, scale, focused,
        chosen: state.selection.chosen.clone(), renaming: renaming.map(str::to_owned),
        cut, carrying: state.carrying, seen: state.seen,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_uses_previous_frame_even_when_the_desktop_was_empty() {
        let mut state = IconsUi::default();
        state.layout = Some(Arc::new(Layout::new(Arc::new(Vec::new()), 600.0, 1)));
        state.expect_more_than(&["nuevo.txt"]);
        assert!(state.before.as_ref().unwrap().0.is_empty());

        let old = DesktopItem {
            name: "antes".into(), path: "antes".into(), is_dir: false,
            group: DESKTOP_GROUPS[0], icon: String::new(),
        };
        state.layout = Some(Arc::new(Layout::new(Arc::new(vec![old]), 600.0, 1)));
        state.expect_more_than(&["antes", "nuevo.txt"]);
        let before = &state.before.as_ref().unwrap().0;
        assert!(before.contains("antes"));
        assert!(!before.contains("nuevo.txt"));
    }

    #[test]
    fn layout_keeps_every_item_in_group_order() {
        let item = |i: usize| DesktopItem {
            name: i.to_string(), path: i.to_string(), is_dir: false,
            group: DESKTOP_GROUPS[i % 2], icon: String::new(),
        };
        let items = Arc::new((0..12).map(item).collect::<Vec<_>>());
        let small = Layout::new(items.clone(), 160.0, 1);
        let large = Layout::new(items, 1200.0, 3);
        assert_eq!(small.groups.len(), 1);
        assert_eq!(large.groups.len(), 2);
        for layout in [small, large] {
            let indices: Vec<_> = layout.groups.iter().flat_map(|(_, group)| group.iter().copied()).collect();
            assert_eq!(indices, vec![0, 2, 4, 6, 8, 10, 1, 3, 5, 7, 9, 11]);
        }
    }

    const ORDER: [&str; 5] = ["a", "b", "c", "d", "e"];

    fn chosen(selection: &Selection) -> String {
        ORDER.iter().filter(|path| selection.has(path)).copied().collect()
    }

    /// Un clic entero: pulsar y soltar.
    fn click(selection: &mut Selection, path: &str, ctrl: bool, shift: bool) {
        let was = selection.has(path);
        selection.press(&ORDER, path, ctrl, shift);
        selection.release(path, ctrl, shift, was);
    }

    #[test]
    fn clicks_select_like_windows() {
        let mut s = Selection::default();
        click(&mut s, "b", false, false);
        assert_eq!(chosen(&s), "b");
        click(&mut s, "d", true, false);
        assert_eq!(chosen(&s), "bd");
        click(&mut s, "b", true, false);
        assert_eq!(chosen(&s), "d");
        // Mayús cuenta desde el último clic sin Mayús, hacia los dos lados.
        click(&mut s, "b", false, false);
        click(&mut s, "d", false, true);
        assert_eq!(chosen(&s), "bcd");
        click(&mut s, "a", false, true);
        assert_eq!(chosen(&s), "ab");
        click(&mut s, "e", false, false);
        assert_eq!(chosen(&s), "e");
    }

    #[test]
    fn pressing_a_selected_icon_keeps_the_rest_until_release() {
        let mut s = Selection::default();
        click(&mut s, "a", false, false);
        click(&mut s, "c", true, false);
        s.press(&ORDER, "c", false, false);
        assert_eq!(chosen(&s), "ac", "si ahora se arrastra, van los dos");
        s.release("c", false, false, true);
        assert_eq!(chosen(&s), "c");
    }

    #[test]
    fn the_icon_under_the_menu_goes_first_and_the_missing_ones_leave() {
        let mut s = Selection::default();
        for path in ["a", "b", "d"] {
            click(&mut s, path, true, false);
        }
        assert_eq!(s.paths(&ORDER), ["d", "a", "b"]);
        s.keep(&["a", "c"]);
        assert_eq!(s.paths(&ORDER), ["a"]);
    }

    #[test]
    fn arrows_go_to_the_nearest_icon() {
        let at = |path: &str, x: f32, y: f32| (path.to_string(), Rect::from_center_size(pos2(x, y), vec2(80.0, 80.0)));
        let spots = [at("a", 0.0, 0.0), at("b", 94.0, 0.0), at("c", 0.0, 94.0), at("d", 400.0, 94.0)];
        let go = |from: &str, key: Key| neighbour(&spots, from, key);
        assert_eq!(go("a", Key::ArrowRight).as_deref(), Some("b"));
        assert_eq!(go("a", Key::ArrowDown).as_deref(), Some("c"));
        assert_eq!(go("c", Key::ArrowRight).as_deref(), Some("b"));
        assert_eq!(go("b", Key::ArrowLeft).as_deref(), Some("a"));
        assert_eq!(go("a", Key::ArrowUp), None);
    }

    fn item(file: &str, is_dir: bool) -> DesktopItem {
        DesktopItem { name: crate::state::shown_name(file, is_dir).into(), path: format!("C:\\Users\\x\\Desktop\\{file}"), is_dir, group: "Otros", icon: String::new() }
    }

    #[test]
    fn renaming_marks_the_name_and_keeps_the_extension() {
        assert_eq!(editable(&item("informe.final.pdf", false)), ("informe.final.pdf".into(), 13));
        assert_eq!(editable(&item("Proyecto v2.1", true)), ("Proyecto v2.1".into(), 13));
        assert_eq!(editable(&item("Juego 1.5.lnk", false)), ("Juego 1.5".into(), 9));
        assert_eq!(editable(&item(".gitignore", false)), (".gitignore".into(), 10));

        let name = |file: &str, is_dir: bool, typed: &str| new_name(&item(file, is_dir), typed);
        assert_eq!(name("foto.jpg", false, "playa"), Some("playa.jpg".into()));
        assert_eq!(name("foto.jpg", false, "playa.jpg"), Some("playa.jpg".into()));
        assert_eq!(name("notas.txt", false, "arranque.bat"), Some("arranque.bat".into()), "escrita a propósito; Windows avisa");
        assert_eq!(name("Juego.lnk", false, "Juego 1.5"), Some("Juego 1.5.lnk".into()));
        assert_eq!(name("Proyecto", true, "Proyecto v2.1"), Some("Proyecto v2.1".into()));
        assert_eq!(name("LICENSE", false, "LEEME"), Some("LEEME".into()));
        assert_eq!(name(".gitignore", false, ".dockerignore"), Some(".dockerignore".into()));
        assert_eq!(name("foto.jpg", false, " foto.jpg. "), None);
        assert_eq!(name("foto.jpg", false, "  "), None);
    }

    #[test]
    fn groups_shrink_until_they_all_fit() {
        assert_eq!(rows_that_fit(&[3, 2], 900.0, 1), 4);
        // Cuatro grupos de doce en dos columnas: con cuatro filas solo entra uno en cada una.
        let height = 2.0 * stack_height(12, 2) + GAP;
        assert_eq!(rows_that_fit(&[12, 12, 12, 12], height, 2), 2);
        assert_eq!(rows_that_fit(&[50; 8], 300.0, 1), 1, "ni así caben: se enseña lo que se pueda");
        // Lo que no cabe ni con una fila se junta en el último grupo: no falta nadie.
        let counts = [6, 2, 1, 1, 1, 1, 1];
        for (height, columns) in [(700.0, 1), (640.0, 1), (460.0, 1), (460.0, 2), (200.0, 1), (100.0, 1)] {
            let keep = fit_groups(&counts, height, columns);
            let mut shown = counts[..keep].to_vec();
            if keep < counts.len() {
                shown.push(counts[keep..].iter().sum());
            }
            assert_eq!(shown.iter().sum::<usize>(), 13);
            assert!(columns_for(&shown, height, rows_that_fit(&shown, height, columns)) <= columns, "{height} {columns} {shown:?}");
        }
    }
}
