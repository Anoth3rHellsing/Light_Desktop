//! El menú de clic derecho de la barra: el de una ventana (o varias juntas), el de una aplicación
//! fijada y el de un hueco. La barra mide lo que mide, así que sale en su propia ventana, que se
//! coloca y toma el teclado como la del panel rápido.
//!
//! Sus filas se deciden una vez, al enseñarlo: nada se mueve bajo el ratón.

use super::access::{self, Zoomed};
use super::quick_panel::Popup;
use super::{components, jump, settings};
use crate::apps::identity::{AppRef, Opening};
use crate::apps::Launch;
use crate::config::Config;
use crate::platform::jump_files::{JumpItem, JumpList, JumpOpen};
use crate::platform::{self, Monitor};
use crate::state::{menu_viewport, Shared, Tab, WinInfo};
use crate::theme;
use crate::widgets::ToastLevel;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FocusDirection, Id, Key, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo};
use std::sync::Arc;
use std::time::Instant;

const PAD: f32 = 6.0;
const ITEM: f32 = 30.0;
const TITLE: f32 = 25.0;
const LINE: f32 = 9.0;
/// Con lista de salto lleva nombres de archivo: más ancho.
const WIDE: f32 = 300.0;
const NARROW: f32 = 224.0;
/// Hueco entre el menú y la barra, el mismo que el de las miniaturas.
const GAP: f32 = 6.0;

/// Sobre qué se ha pulsado.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Windows(Vec<isize>),
    /// Una aplicación fijada, por su id del catálogo.
    Pinned(String),
    /// El icono de Bluetooth de la bandeja, como shell.
    Bluetooth,
    Gap,
}

pub struct Menu {
    monitor: usize,
    /// El centro del botón, en puntos desde el borde izquierdo del monitor.
    x: f32,
    target: Target,
    /// La aplicación de lo pulsado.
    app: Arc<AppRef>,
    /// Con qué nombre se ha pedido su lista de salto.
    jump: Option<String>,
    opened: Instant,
    /// La ventana que estaba delante: recupera el teclado al cerrarlo.
    before: isize,
    /// Vacío mientras se espera a la lista de salto.
    rows: Arc<Vec<Row>>,
    list: Option<Arc<JumpList>>,
    at: Option<(Rect, f32)>,
}

#[derive(Clone)]
enum Action {
    Jump(JumpItem),
    Open,
    Pin,
    Minimize,
    Restore,
    Close,
    Force,
    Desktop,
    Tasks,
    Settings,
    Quit,
    /// Una herramienta de Windows, con lo que hay que ejecutar.
    Tool(&'static str),
    Panel,
}

#[derive(Clone)]
enum Row {
    Title(String),
    Line,
    Item(Action, String),
}

impl Row {
    fn height(&self) -> f32 {
        match self {
            Row::Title(_) => TITLE,
            Row::Line => LINE,
            Row::Item(..) => ITEM,
        }
    }

    /// Lo que se cuenta por la API: qué es cada fila, nunca su texto.
    fn kind(&self) -> &'static str {
        match self {
            Row::Title(_) => "title",
            Row::Line => "line",
            Row::Item(action, _) => match action {
                Action::Jump(_) => "jump",
                Action::Open => "open",
                Action::Pin => "pin",
                Action::Minimize => "minimize",
                Action::Restore => "restore",
                Action::Close => "close",
                Action::Force => "force",
                Action::Desktop => "desktop",
                Action::Tasks => "tasks",
                Action::Settings => "settings",
                Action::Quit => "quit",
                Action::Tool(_) => "tool",
                Action::Panel => "panel",
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Qué lleva y dónde va
// ---------------------------------------------------------------------------

/// Lo que hay que saber de lo pulsado para decidir sus filas.
#[derive(Default)]
struct Facts {
    /// Una aplicación fijada: cómo se llama.
    pinned_name: Option<String>,
    /// Se sabe qué abrir para tener otra ventana.
    can_open: bool,
    /// `None`: no está en el catálogo, así que no se puede fijar.
    in_bar: Option<bool>,
    windows: usize,
    minimized: usize,
    /// Alguna no se deja cerrar.
    stuck: bool,
}

fn rows_of(facts: &Facts, list: Option<&JumpList>) -> Vec<Row> {
    let item = |action: Action, label: &str| Row::Item(action, label.to_string());
    let mut rows = Vec::new();
    if let Some(list) = list {
        let all = || list.tasks.iter().chain(list.sections.iter().flat_map(|s| &s.items));
        // Dos archivos con el mismo nombre solo se distinguen por su carpeta.
        let jump = |entry: &JumpItem| {
            let folder = match &entry.open {
                JumpOpen::File(path) if all().filter(|other| other.title == entry.title).count() > 1 => path.rsplit(['\\', '/']).nth(1).filter(|name| !name.is_empty()),
                _ => None,
            };
            let label = folder.map_or_else(|| entry.title.clone(), |folder| format!("{} ({folder})", entry.title));
            Row::Item(Action::Jump(entry.clone()), label)
        };
        rows.extend(list.tasks.iter().map(jump));
        for section in &list.sections {
            rows.push(Row::Title(section.title.clone()));
            rows.extend(section.items.iter().map(jump));
        }
        if !rows.is_empty() {
            rows.push(Row::Line);
        }
    }
    match &facts.pinned_name {
        Some(name) => rows.push(item(Action::Open, &format!("Abrir {name}"))),
        None if facts.can_open => rows.push(item(Action::Open, "Abrir otra ventana")),
        None => {}
    }
    if let Some(in_bar) = facts.in_bar {
        rows.push(item(Action::Pin, if in_bar { "Quitar de la barra" } else { "Fijar en la barra" }));
    }
    if facts.windows > 0 {
        if !rows.is_empty() && !matches!(rows.last(), Some(Row::Line)) {
            rows.push(Row::Line);
        }
        let many = facts.windows > 1;
        if facts.minimized < facts.windows {
            rows.push(item(Action::Minimize, if many { "Minimizar todas" } else { "Minimizar" }));
        }
        if facts.minimized > 0 {
            rows.push(item(Action::Restore, if many { "Restaurar todas" } else { "Restaurar" }));
        }
        rows.push(item(Action::Close, &if many { format!("Cerrar las {} ventanas", facts.windows) } else { "Cerrar ventana".to_string() }));
        if facts.stuck {
            rows.push(item(Action::Force, "Forzar el cierre"));
        }
    }
    rows
}

/// Cuándo ofrecer cerrarlo a la fuerza, que pierde lo que no se haya guardado: cuando por las buenas
/// no se puede. Con el Explorador, nunca: se llevaría todas sus carpetas (y la barra de Windows).
fn forceable(window: &WinInfo) -> bool {
    // Como shell, a las de la Tienda no hay quien les pase el recado: las cierra Explorer.
    let orphan = platform::is_shell() && window.who.hosted;
    let explorer = super::bar::exe_label(&window.exe).eq_ignore_ascii_case("explorer");
    !explorer && (orphan || platform::wont_close(window.hwnd))
}

fn gap_rows() -> Vec<Row> {
    vec![
        Row::Item(Action::Desktop, "Mostrar el escritorio".into()),
        Row::Item(Action::Tasks, "Administrador de tareas".into()),
        Row::Line,
        Row::Item(Action::Settings, "Ajustes de la barra".into()),
        Row::Item(Action::Quit, "Salir de LightDesktop…".into()),
    ]
}

/// Lo mismo que el de Windows, menos lo que lleva a la Configuración.
fn bluetooth_rows() -> Vec<Row> {
    vec![
        Row::Item(Action::Panel, "Encender, apagar y ver qué hay".into()),
        Row::Line,
        Row::Item(Action::Tool("DevicePairingWizard.exe"), "Añadir un dispositivo".into()),
        Row::Item(Action::Tool("fsquirt.exe -send"), "Enviar un archivo".into()),
        Row::Item(Action::Tool("fsquirt.exe -receive"), "Recibir un archivo".into()),
    ]
}

fn height(rows: &[Row]) -> f32 {
    rows.iter().map(Row::height).sum::<f32>() + PAD * 2.0
}

/// En una pantalla baja sobran los últimos de la lista de salto; lo demás tiene que estar.
fn fit(rows: &mut Vec<Row>, room: f32) {
    while height(rows) > room {
        let Some(last) = rows.iter().rposition(|row| matches!(row, Row::Item(Action::Jump(_), _))) else { return };
        rows.remove(last);
        // Un título (o la raya) sin nada encima tampoco dice nada.
        if last > 0 && matches!(rows[last - 1], Row::Title(_)) {
            rows.remove(last - 1);
        }
        if matches!(rows.first(), Some(Row::Line)) {
            rows.remove(0);
        }
    }
}

/// Junto a la barra, centrado en lo pulsado y sin salirse del monitor.
fn geometry(rows: &[Row], x: f32, monitor: &Monitor, bar_height: f32, top: bool) -> Rect {
    let [left, above] = monitor.logical_pos();
    let [w, h] = monitor.logical_size();
    let wide = rows.iter().any(|row| matches!(row, Row::Item(Action::Jump(_), _)));
    let size = vec2(if wide { WIDE } else { NARROW }, height(rows));
    let x = (x - size.x / 2.0).min(w - size.x - GAP).max(GAP);
    let y = if top { bar_height + GAP } else { h - bar_height - GAP - size.y };
    Rect::from_min_size(pos2(left + x, above + y.max(0.0)), size)
}

/// La fila elegible que toca al moverse con el teclado, dando la vuelta en los extremos.
fn step(count: usize, now: Option<usize>, key: Key) -> usize {
    match (key, now) {
        (Key::Home, _) | (Key::ArrowDown, None) => 0,
        (Key::End, _) | (Key::ArrowUp, None) => count - 1,
        (Key::ArrowUp, Some(at)) => (at + count - 1) % count,
        (_, Some(at)) => (at + 1) % count,
        (_, None) => 0,
    }
}

fn confirms(key: &Key) -> bool {
    matches!(key, Key::Enter | Key::Space)
}

/// Dónde acaba la marca tras esas teclas, si la han movido y si se ha elegido (lo que venga después
/// ya no cuenta).
fn walk(keys: &[Key], count: usize, mut now: Option<usize>) -> (Option<usize>, bool, bool) {
    let mut arrows = false;
    for key in keys.iter().filter(|_| count > 0) {
        match key {
            Key::ArrowDown | Key::ArrowUp | Key::Home | Key::End => {
                now = Some(step(count, now, *key));
                arrows = true;
            }
            key if confirms(key) && now.is_some() => return (now, arrows, true),
            _ => {}
        }
    }
    (now, arrows, false)
}

// ---------------------------------------------------------------------------
// Abrirlo y cerrarlo
// ---------------------------------------------------------------------------

fn failed(shared: &Shared, name: &str) {
    shared.toast("No se pudo abrir", name, ToastLevel::Error, 5, None);
}

/// Abre un programa fuera del hilo de la interfaz: Windows puede tardar en volver.
fn open_program(shared: &Arc<Shared>, open: Opening, name: String) {
    let shared = shared.clone();
    let _ = std::thread::Builder::new().name("ld-launch".into()).spawn(move || {
        let done = match &open {
            Opening::App(app) => platform::launch(app),
            Opening::Command(command) => platform::open_command(command),
        };
        if !done {
            let name = match &open {
                Opening::App(Launch::Path(path)) if name.is_empty() => super::bar::exe_label(path),
                _ => name,
            };
            failed(&shared, &name);
        }
    });
}

impl Shared {
    /// Otra ventana de una aplicación (Mayús+clic, como en Windows).
    pub fn open_another(self: &Arc<Self>, app: &AppRef) {
        match (&app.id, &app.open) {
            (Some(id), _) => drop(self.launch_app(id)),
            (None, Some(open)) => open_program(self, open.clone(), app.name.clone()),
            (None, None) => {}
        }
    }

    /// Al bajar el botón derecho: cuando se suelta, la lista suele estar ya y no hay que esperarla.
    /// Devuelve con qué nombre se ha pedido.
    pub fn expect_menu(self: &Arc<Self>, target: &Target, app: &AppRef, exe: &str) -> Option<String> {
        let id = match target {
            Target::Windows(_) => app.id.clone(),
            Target::Pinned(id) => Some(id.clone()),
            Target::Gap | Target::Bluetooth => None,
        };
        match id {
            Some(id) => {
                jump::request(self, &id);
                Some(id)
            }
            None if !app.declared.is_empty() => {
                jump::request_declared(self, &app.declared, exe);
                Some(app.declared.clone())
            }
            None => None,
        }
    }

    /// Una pulsación en una barra cierra el que haya: como la barra no toma el foco, él no se entera.
    /// Se recuerda cuál era para que esa misma pulsación no lo vuelva a abrir al soltarla.
    pub fn press_on_bar(&self) {
        let open = self.menu.lock().as_ref().map(|menu| (menu.target.clone(), menu.before));
        let closing = open.is_some();
        *self.menu_pressed.lock() = open;
        if closing {
            self.close_menu("clic en la barra");
        }
        self.close_clipboard("clic en la barra", true);
    }

    /// ¿Esta pulsación solo ha servido para cerrar el menú de este mismo botón?
    pub fn just_closed_menu(&self, target: &Target) -> bool {
        self.menu_pressed.lock().as_ref().is_some_and(|(closed, _)| closed == target)
    }

    pub fn open_menu(self: &Arc<Self>, monitor: usize, x: f32, target: Target, app: &Arc<AppRef>, exe: &str) {
        self.close_panel("menú de la barra");
        let jump = self.expect_menu(&target, app, exe);
        let app = match &target {
            Target::Pinned(id) => Arc::new(AppRef { id: Some(id.clone()), ..Default::default() }),
            _ => app.clone(),
        };
        // Recién cerrado otro, puede que Windows aún no haya terminado de devolver el foco.
        let before = match platform::front_id() {
            0 => self.menu_pressed.lock().as_ref().map_or(0, |(_, before)| *before),
            id => id,
        };
        *self.menu.lock() = Some(Menu { monitor, x, target, app, jump, opened: Instant::now(), before, rows: Default::default(), list: None, at: None });
        self.repaint_menu();
    }

    pub fn close_menu(&self, why: &'static str) {
        let open = self.menu.lock().take();
        if let Some(menu) = open {
            self.end_menu(why, menu.before);
        }
    }

    /// `before`: a quién se le devuelve el teclado (0: a nadie, porque se abre otra cosa que lo quiere).
    fn end_menu(&self, why: &'static str, before: isize) {
        platform::hide_panel(platform::MENU_TITLE, before);
        *self.menu_closed.lock() = Some(why);
        self.repaint_menu();
    }

    /// Y la barra principal: es quien crea y retira la ventana.
    fn repaint_menu(&self) {
        self.repaint_of(egui::ViewportId::ROOT);
        self.repaint_of(menu_viewport());
    }

    fn choose(self: &Arc<Self>, action: Action) {
        let Some(menu) = self.menu.lock().take() else { return };
        let windows = match &menu.target {
            Target::Windows(windows) => windows.as_slice(),
            _ => &[],
        };
        const CHOSEN: &str = "elegido";
        match action {
            // Mientras el menú tiene el foco, Windows deja que se lo pase a otra ventana.
            Action::Restore => {
                for hwnd in windows.iter().rev() {
                    platform::bring_window(*hwnd);
                }
                self.end_menu(CHOSEN, 0);
            }
            Action::Minimize | Action::Close | Action::Pin => {
                self.end_menu(CHOSEN, menu.before);
                match action {
                    Action::Minimize => windows.iter().for_each(|hwnd| platform::minimize_window(*hwnd)),
                    // Se le pide a cada una: puede preguntar si guardar, o decir que no.
                    Action::Close => windows.iter().for_each(|hwnd| platform::close_window(*hwnd)),
                    _ => {
                        if let Some(id) = &menu.app.id {
                            self.update_config(|c| Config::toggle_in(&mut c.apps.pinned, id));
                        }
                    }
                }
            }
            Action::Force => {
                self.end_menu(CHOSEN, menu.before);
                let shell = self.shell.read();
                let stuck: Vec<(isize, String, String)> =
                    shell.windows.iter().filter(|w| windows.contains(&w.hwnd) && forceable(w)).map(|w| (w.hwnd, w.exe.clone(), w.title.clone())).collect();
                drop(shell);
                let shared = self.clone();
                let _ = std::thread::Builder::new().name("ld-force".into()).spawn(move || {
                    for (hwnd, exe, title) in stuck {
                        if !platform::end_program(hwnd, &exe) {
                            shared.toast("Windows no deja cerrarlo", &title, ToastLevel::Error, 6, None);
                        }
                    }
                });
            }
            Action::Jump(item) => {
                self.end_menu(CHOSEN, 0);
                if let (Some(id), Some(list)) = (&menu.jump, menu.list) {
                    jump::open(self, id, list, item);
                }
            }
            Action::Open => {
                self.end_menu(CHOSEN, 0);
                self.open_another(&menu.app);
            }
            Action::Desktop => {
                self.end_menu(CHOSEN, 0);
                platform::toggle_show_desktop();
            }
            Action::Tasks => {
                self.end_menu(CHOSEN, 0);
                open_program(self, Opening::App(Launch::Path("taskmgr.exe".into())), "Administrador de tareas".into());
            }
            Action::Tool(command) => {
                self.end_menu(CHOSEN, 0);
                open_program(self, Opening::Command(command.into()), "La herramienta de Bluetooth de Windows".into());
            }
            Action::Panel => {
                self.end_menu(CHOSEN, menu.before);
                self.toggle_panel(menu.monitor);
            }
            Action::Settings => {
                self.end_menu(CHOSEN, 0);
                self.ui.lock().settings_section = Some(settings::Section::Bar);
                self.open_launcher(Some(Tab::Settings));
            }
            // Allí se sale manteniendo pulsado: desde un menú sería demasiado fácil sin querer.
            Action::Quit => {
                self.end_menu(CHOSEN, 0);
                self.ui.lock().settings_section = Some(settings::Section::Quit);
                self.open_launcher(Some(Tab::Settings));
            }
        }
    }
}

/// Lo llama la barra principal en cada vuelta: decide las filas en cuanto está la lista (o se ha
/// esperado bastante) y devuelve en qué monitor y dónde va su ventana, en los puntos de ella. `bar`: su alto y si está arriba.
pub fn prepare(shared: &Shared, ctx: &egui::Context, monitors: &[Monitor], bar: Option<(f32, bool)>) -> Option<(usize, Rect)> {
    let mut slot = shared.menu.lock();
    let menu = slot.as_mut()?;
    let shell = shared.shell.read();
    let open = |hwnd: &isize| shell.windows.iter().find(|w| w.hwnd == *hwnd);
    let gone = matches!(&menu.target, Target::Windows(windows) if !windows.iter().any(|hwnd| open(hwnd).is_some()));
    let (Some((bar_height, top)), Some(monitor), false) = (bar, monitors.get(menu.monitor), gone) else {
        drop((shell, slot));
        shared.close_menu(if gone { "ventana cerrada" } else { "sin barra" });
        return None;
    };
    let Zoomed { monitor, from_bar, .. } = access::fit(monitor, access::POPUP);
    let bar_height = bar_height * from_bar;
    let (list, loading) = menu.jump.as_deref().map_or((None, false), jump::current);
    let first = menu.rows.is_empty();
    if first {
        let waited = menu.opened.elapsed();
        if loading && waited < jump::WAIT {
            ctx.request_repaint_after(jump::WAIT - waited);
            return None;
        }
    }
    // Si llega tarde se añade solo con la barra abajo: crece hacia arriba y lo demás no se mueve.
    if first || (!top && menu.list.is_none() && list.as_ref().is_some_and(|list| list.count() > 0)) {
        let mut rows = match &menu.target {
            Target::Gap => gap_rows(),
            Target::Bluetooth => bluetooth_rows(),
            target => {
                let config = shared.config.read();
                let windows: Vec<_> = if let Target::Windows(windows) = target { windows.iter().filter_map(open).collect() } else { Vec::new() };
                let name = || menu.app.id.as_ref().and_then(|id| shared.catalog.read().get(id).map(|app| app.name.clone()));
                rows_of(
                    &Facts {
                        pinned_name: matches!(target, Target::Pinned(_)).then(name).flatten(),
                        can_open: menu.app.id.is_some() || menu.app.open.is_some(),
                        in_bar: menu.app.id.as_ref().map(|id| config.apps.pinned.contains(id)),
                        windows: windows.len(),
                        minimized: windows.iter().filter(|w| w.minimized).count(),
                        stuck: windows.iter().any(|w| forceable(w)),
                    },
                    list.as_deref(),
                )
            }
        };
        fit(&mut rows, monitor.logical_size()[1] - bar_height - GAP * 2.0);
        menu.rows = Arc::new(rows);
        menu.list = list;
        if !first {
            shared.repaint_of(menu_viewport());
        }
    }
    let rect = geometry(&menu.rows, menu.x * from_bar, &monitor, bar_height, top);
    menu.at = Some((rect, monitor.scale));
    Some((menu.monitor, rect))
}

/// Para las pruebas: qué filas hay y dónde, en píxeles de pantalla.
pub fn report(shared: &Shared) -> serde_json::Value {
    let menu = shared.menu.lock();
    let shown = menu.as_ref().and_then(|menu| menu.at.map(|at| (menu, at)));
    let px = |at: Rect, scale: f32| [at.left(), at.top(), at.right(), at.bottom()].map(|v| (v * scale).round() as i32);
    serde_json::json!({
        "monitor": shown.as_ref().map(|(menu, _)| menu.monitor),
        "known": shown.as_ref().map(|(menu, _)| menu.app.id.is_some()),
        "rect": shown.as_ref().map(|(_, (at, scale))| px(*at, *scale)),
        "rows": shown.map(|(menu, (at, scale))| {
            places(&menu.rows, at).map(|(row, rect)| serde_json::json!({ "kind": row.kind(), "rect": px(rect, scale) })).collect::<Vec<_>>()
        }),
        "closed": *shared.menu_closed.lock(),
    })
}

/// Cada fila con su sitio, de arriba abajo.
fn places(rows: &[Row], full: Rect) -> impl Iterator<Item = (&Row, Rect)> {
    let mut y = full.top() + PAD;
    rows.iter().map(move |row| {
        let rect = Rect::from_min_size(pos2(full.left() + PAD, y), vec2(full.width() - PAD * 2.0, row.height()));
        y = rect.bottom();
        (row, rect)
    })
}

// ---------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct MenuUi {
    popup: Popup,
    /// La marca la ha puesto el ratón: se va con él.
    by_mouse: bool,
    pointer: Option<egui::Pos2>,
}

pub fn draw(ui: &mut Ui, shared: &Arc<Shared>, state: &mut MenuUi, at: Rect, scale: f32) {
    let ctx = ui.ctx().clone();
    let Some((opened, rows)) = shared.menu.lock().as_ref().map(|menu| (menu.opened, menu.rows.clone())) else { return };
    let px = [at.left(), at.top(), at.right(), at.bottom()].map(|v| (v * scale).round() as i32);
    if !state.popup.is(opened) {
        *state = MenuUi::default();
    }
    if let Some(why) = state.popup.settle(&ctx, platform::MENU_TITLE, opened, px) {
        return shared.close_menu(why);
    }
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        return shared.close_menu("Esc");
    }
    let accent = theme::accent(shared.config.read().accent);
    let p = ui.painter().clone();
    let full = ui.max_rect();
    p.rect_filled(full, 0.0, theme::bg0());
    p.rect(full, 0.0, theme::alpha(theme::panel(), 0.62), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
    components::gloss(&p, full, 0.0, 0.5);

    let keys = ui.input(super::typed);
    let mut jumps = 0;
    let mut chosen = None;
    let mut items: Vec<(Id, &str, Rect, bool)> = Vec::new();
    let mut actions: Vec<&Action> = Vec::new();
    for (row, rect) in places(&rows, full) {
        match row {
            Row::Title(text) => {
                components::text_fit(&p, pos2(rect.left() + 10.0, rect.bottom() - 10.0), Align2::LEFT_CENTER, rect.width() - 20.0, text, theme::body(11.5), theme::text_faint());
            }
            Row::Line => {
                p.hline((rect.left() + 4.0)..=(rect.right() - 4.0), rect.center().y, Stroke::new(1.0, theme::line()));
            }
            Row::Item(action, label) => {
                // Por lo que es y no por su sitio: si llega la lista tarde, la marca no salta a otra.
                let many = matches!(action, Action::Jump(_) | Action::Tool(_));
                jumps += many as usize;
                let id = ui.scope_id().with(("fila", opened, row.kind(), if many { jumps } else { 0 }));
                let resp = ui.interact(rect, id, Sense::click());
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
                // Intro se atiende abajo, en su turno: la biblioteca lo da por hecho antes que las flechas.
                if resp.clicked_by(egui::PointerButton::Primary) || (resp.clicked() && !keys.iter().any(confirms)) {
                    chosen = Some(action.clone());
                }
                actions.push(action);
                items.push((id, label, rect, resp.is_pointer_button_down_on()));
            }
        }
    }
    if let Some(action) = chosen {
        return shared.choose(action);
    }

    // Una sola marca, la del foco: la mueven las flechas, el tabulador o el ratón, y la lee quien use
    // un lector de pantalla. Intro la elige.
    let focused = ctx.memory(|m| m.focused());
    let now = items.iter().position(|(id, ..)| Some(*id) == focused);
    let (walked, arrows, confirmed) = walk(&keys, items.len(), now);
    if let (Some(at), true) = (walked, confirmed) {
        return shared.choose(actions[at].clone());
    }
    let pointer = ui.input(|i| i.pointer.hover_pos());
    // Quieto encima no cuenta: las flechas mandan hasta que se vuelva a mover.
    let moved = std::mem::replace(&mut state.pointer, pointer) != pointer;
    let under = items.iter().position(|(_, _, rect, _)| pointer.is_some_and(|at| rect.contains(at)));
    let mark = match () {
        _ if arrows => {
            // Que la biblioteca no la mueva otra vez por su cuenta.
            ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
            state.by_mouse = false;
            walked
        }
        _ if under.is_some() && (moved || state.by_mouse) => {
            state.by_mouse = true;
            under
        }
        _ if state.by_mouse => None,
        _ => now,
    };
    if mark != now {
        ctx.memory_mut(|m| match (mark, now) {
            (Some(to), _) => m.request_focus(items[to].0),
            (None, Some(from)) => m.surrender_focus(items[from].0),
            _ => {}
        });
    }
    for (i, (_, label, rect, down)) in items.iter().enumerate() {
        let lit = mark == Some(i);
        if lit {
            p.rect_filled(*rect, theme::radius(5.0), theme::white(if *down { 0.14 } else { 0.08 }));
            if !state.by_mouse {
                p.rect_stroke(*rect, theme::radius(5.0), Stroke::new(1.5, accent), StrokeKind::Inside);
            }
        }
        let color: Color32 = if lit { theme::text() } else { theme::mix(theme::text(), theme::text_dim(), 0.35) };
        components::text_fit(&p, pos2(rect.left() + 10.0, rect.center().y), Align2::LEFT_CENTER, rect.width() - 20.0, label, theme::body(13.0), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::jump_files::{JumpApp, JumpSection};

    fn file(path: &str) -> JumpItem {
        JumpItem { title: path.rsplit('\\').next().unwrap().into(), detail: path.into(), open: JumpOpen::File(path.into()) }
    }

    fn list() -> JumpList {
        JumpList {
            app: JumpApp::default(),
            tasks: vec![JumpItem { title: "Nueva ventana".into(), detail: String::new(), open: JumpOpen::Link(Arc::from([1u8])) }],
            sections: vec![JumpSection { title: "Recientes".into(), items: vec![file("C:\\web\\index.html"), file("C:\\tienda\\index.html"), file("C:\\web\\notas.txt")] }],
        }
    }

    fn kinds(rows: &[Row]) -> Vec<&'static str> {
        rows.iter().map(Row::kind).collect()
    }

    fn labels(rows: &[Row]) -> Vec<&str> {
        rows.iter().filter_map(|row| if let Row::Item(_, label) = row { Some(label.as_str()) } else { None }).collect()
    }

    #[test]
    fn a_window_of_a_known_app_has_everything() {
        let facts = Facts { can_open: true, in_bar: Some(false), windows: 1, ..Default::default() };
        let rows = rows_of(&facts, Some(&list()));
        assert_eq!(kinds(&rows), ["jump", "title", "jump", "jump", "jump", "line", "open", "pin", "line", "minimize", "close"]);
        // Los que se llaman igual dicen su carpeta; los demás, no.
        assert_eq!(labels(&rows)[..4], ["Nueva ventana", "index.html (web)", "index.html (tienda)", "notas.txt"]);
    }

    #[test]
    fn what_is_not_known_is_not_offered() {
        // Sin aplicación conocida ni programa que abrir solo queda la ventana.
        assert_eq!(kinds(&rows_of(&Facts { windows: 1, minimized: 1, ..Default::default() }, None)), ["restore", "close"]);
        assert_eq!(kinds(&rows_of(&Facts { can_open: true, windows: 1, ..Default::default() }, Some(&JumpList::default()))), ["open", "line", "minimize", "close"]);
        // Forzar el cierre pierde lo que no se haya guardado: solo si por las buenas no se puede.
        assert_eq!(kinds(&rows_of(&Facts { windows: 1, stuck: true, ..Default::default() }, None)), ["minimize", "close", "force"]);
        let pinned = rows_of(&Facts { pinned_name: Some("Word".into()), can_open: true, in_bar: Some(true), ..Default::default() }, None);
        assert_eq!(labels(&pinned), ["Abrir Word", "Quitar de la barra"]);
    }

    #[test]
    fn a_group_acts_on_all_its_windows() {
        let rows = rows_of(&Facts { windows: 3, minimized: 1, ..Default::default() }, None);
        assert_eq!(labels(&rows), ["Minimizar todas", "Restaurar todas", "Cerrar las 3 ventanas"]);
    }

    #[test]
    fn a_short_screen_drops_the_end_of_the_list_first() {
        let facts = Facts { can_open: true, in_bar: Some(true), windows: 1, ..Default::default() };
        let full = rows_of(&facts, Some(&list()));
        let mut rows = full.clone();
        fit(&mut rows, height(&full) - 1.0);
        assert_eq!(kinds(&rows), ["jump", "title", "jump", "jump", "line", "open", "pin", "line", "minimize", "close"]);
        let room = height(&rows) - ITEM - 1.0;
        fit(&mut rows, room);
        assert_eq!(kinds(&rows), ["jump", "line", "open", "pin", "line", "minimize", "close"]);
        // Lo que no es la lista no se quita nunca.
        fit(&mut rows, 10.0);
        assert_eq!(kinds(&rows), ["open", "pin", "line", "minimize", "close"]);
    }

    #[test]
    fn it_stays_inside_the_monitor_and_off_the_bar() {
        let monitor = Monitor { x: 1920, y: 100, width: 1920, height: 1080, scale: 1.5, ..Monitor::fallback() };
        let rows = rows_of(&Facts { can_open: true, windows: 1, ..Default::default() }, Some(&list()));
        for top in [false, true] {
            for x in [0.0, 400.0, 1280.0] {
                let at = geometry(&rows, x, &monitor, 44.0, top);
                let (left, above) = (1920.0 / 1.5, 100.0 / 1.5);
                assert!(at.left() >= left + GAP - 0.01 && at.right() <= left + 1280.0 - GAP + 0.01, "{at:?}");
                if top {
                    assert!((at.top() - (above + 44.0 + GAP)).abs() < 0.01);
                } else {
                    assert!((at.bottom() - (above + 720.0 - 44.0 - GAP)).abs() < 0.01);
                }
            }
        }
    }

    #[test]
    fn arrows_go_around() {
        // Varias teclas entre dos dibujos: cuentan todas, y en su orden.
        use Key::{ArrowDown as Down, ArrowUp as Up, Enter};
        assert_eq!(walk(&[Down, Down, Down], 5, None), (Some(2), true, false));
        assert_eq!(walk(&[Up, Up, Enter], 5, None), (Some(3), true, true));
        assert_eq!(walk(&[Enter, Down], 5, Some(1)), (Some(1), false, true));
        assert_eq!(walk(&[Enter, Down], 5, None), (Some(0), true, false));
        assert_eq!(walk(&[Down, Enter], 0, None), (None, false, false));
        assert_eq!(step(3, None, Key::ArrowDown), 0);
        assert_eq!(step(3, None, Key::ArrowUp), 2);
        assert_eq!(step(3, Some(2), Key::ArrowDown), 0);
        assert_eq!(step(3, Some(0), Key::ArrowUp), 2);
        assert_eq!(step(3, Some(0), Key::End), 2);
        assert_eq!(step(3, Some(2), Key::Home), 0);
    }
}
