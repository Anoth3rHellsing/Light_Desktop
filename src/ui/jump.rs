//! La lista de salto dentro del menú de cada aplicación, en el Director y en la barra.
//!
//! Se lee en un hilo aparte al pedir el menú y se guarda un momento. El menú espera un instante a que
//! llegue: si se abriera antes, crecería y las opciones se moverían bajo el ratón.

use crate::apps::{build_catalog, Catalog, Launch};
use crate::platform::jump_files::{JumpItem, JumpList};
use crate::state::Shared;
use crate::theme;
use eframe::egui::{self, Popup, RichText, SetOpenCommand};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Lo que se guarda una lista: abrir el menú dos veces seguidas no la lee dos veces.
const KEEP: Duration = Duration::from_secs(10);
/// Lo que espera el menú. Normalmente llega mucho antes; si no, se añade al llegar.
pub const WAIT: Duration = Duration::from_millis(300);
const WIDTH: f32 = 300.0;

#[derive(Default)]
struct Slot {
    list: Option<Arc<JumpList>>,
    /// Cuándo llegó la última lista.
    read: Option<Instant>,
    loading: bool,
}

static LISTS: Mutex<Option<HashMap<String, Slot>>> = Mutex::new(None);
/// Leídas desde el arranque, elementos de la última y lo que tardó (ms). Solo cuentas: es lo que sale por la API.
static STATS: Mutex<(u32, usize, u64)> = Mutex::new((0, 0, 0));

pub fn stats() -> serde_json::Value {
    let (reads, items, ms) = *STATS.lock();
    serde_json::json!({ "reads": reads, "last_items": items, "last_ms": ms })
}

/// Pide la lista de una aplicación, si no se acaba de leer.
pub fn request(shared: &Arc<Shared>, id: &str) {
    let Some((launch, target)) = shared.catalog.read().get(id).map(|app| (app.launch.clone(), app.target.clone())) else { return };
    read(shared, id, launch, target);
}

/// La de quien no está en el catálogo, por el identificador que declara su ventana.
pub fn request_declared(shared: &Arc<Shared>, id: &str, exe: &str) {
    read(shared, id, Launch::AppsFolder(id.to_string()), exe.to_string());
}

fn read(shared: &Arc<Shared>, id: &str, launch: Launch, target: String) {
    {
        let mut lists = LISTS.lock();
        let lists = lists.get_or_insert_with(HashMap::new);
        let fresh = |slot: &Slot| slot.read.is_some_and(|at| at.elapsed() < KEEP);
        // Las viejas de otras aplicaciones no hacen falta para nada.
        lists.retain(|other, slot| other == id || slot.loading || fresh(slot));
        let slot = lists.entry(id.to_string()).or_default();
        if slot.loading || fresh(slot) {
            return;
        }
        slot.loading = true;
    }
    let (shared, key) = (shared.clone(), id.to_string());
    let read = move || {
        let start = Instant::now();
        let list = crate::platform::jump_list(&launch, &target);
        {
            let mut stats = STATS.lock();
            *stats = (stats.0 + 1, list.count(), start.elapsed().as_millis() as u64);
        }
        finish(&key, Some(Arc::new(list)));
        shared.repaint_all();
    };
    if std::thread::Builder::new().name("ld-jump".into()).spawn(read).is_err() {
        finish(id, None);
    }
}

fn finish(id: &str, list: Option<Arc<JumpList>>) {
    if let Some(slot) = LISTS.lock().as_mut().and_then(|lists| lists.get_mut(id)) {
        *slot = Slot { list, read: Some(Instant::now()), loading: false };
    }
}

/// La lista, si se ha leído, y si se está leyendo ahora.
pub fn current(id: &str) -> (Option<Arc<JumpList>>, bool) {
    LISTS.lock().as_ref().and_then(|lists| lists.get(id)).map_or((None, false), |slot| (slot.list.clone(), slot.loading))
}

/// El menú de clic derecho de una aplicación. A `content` le llega su lista, vacía si no hay nada.
pub fn context_menu(resp: &egui::Response, shared: &Arc<Shared>, id: &str, content: impl FnOnce(&mut egui::Ui, &Arc<JumpList>)) {
    let asked = resp.id.with("lista-de-salto");
    let ctx = &resp.ctx;
    let mut open = None;
    if resp.hovered() && ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary)) {
        // Al bajar el botón: cuando se suelta, la lista suele estar ya y el menú no espera nada.
        request(shared, id);
    }
    // Con el teclado: la tecla Menú o Mayús+F10, sobre lo que tiene el foco.
    let by_key = resp.has_focus() && ctx.input(|i| i.key_pressed(egui::Key::Menu) || (i.modifiers.shift && i.key_pressed(egui::Key::F10)));
    if by_key || resp.secondary_clicked() {
        ctx.data_mut(|data| data.insert_temp(asked.with("tecla"), by_key));
        request(shared, id);
        ctx.data_mut(|data| data.insert_temp(asked, Instant::now()));
    } else if resp.clicked() {
        ctx.data_mut(|data| data.remove::<Instant>(asked));
        open = Some(SetOpenCommand::Bool(false));
    }
    if let Some(since) = ctx.data(|data| data.get_temp::<Instant>(asked)) {
        let waited = since.elapsed();
        if waited >= WAIT || !current(id).1 {
            ctx.data_mut(|data| data.remove::<Instant>(asked));
            open = Some(SetOpenCommand::Bool(true));
        } else {
            ctx.request_repaint_after(WAIT - waited);
        }
    }
    let mut menu = Popup::context_menu(resp).open_memory(open);
    if ctx.data(|data| data.get_temp(asked.with("tecla"))) == Some(true) {
        menu = menu.at_position(resp.rect.center());
    }
    menu.show(|ui| {
        let list = current(id).0.unwrap_or_default();
        content(ui, &list)
    });
}

/// Las tareas y, debajo, lo anclado, lo reciente y lo que ponga la aplicación.
pub fn items(ui: &mut egui::Ui, shared: &Arc<Shared>, id: &str, list: &Arc<JumpList>) {
    let mut chosen = None;
    let mut row = |ui: &mut egui::Ui, item: &JumpItem| {
        let resp = ui.add(egui::Button::new(item.title.as_str()).truncate());
        let resp = if item.detail.is_empty() { resp } else { resp.on_hover_text(item.detail.as_str()) };
        if resp.clicked() {
            chosen = Some(item.clone());
            ui.close();
        }
    };
    if list.count() > 0 {
        ui.set_width(WIDTH);
    }
    for task in &list.tasks {
        row(ui, task);
    }
    for section in &list.sections {
        ui.separator();
        ui.add(egui::Label::new(RichText::new(section.title.as_str()).font(theme::body(11.5)).color(theme::text_dim())).selectable(false).truncate());
        for item in &section.items {
            row(ui, item);
        }
    }
    if let Some(item) = chosen {
        open(shared, id, list.clone(), item);
    }
}

/// En un hilo aparte: Windows no vuelve hasta que la aplicación está en marcha.
pub fn open(shared: &Arc<Shared>, id: &str, list: Arc<JumpList>, item: JumpItem) {
    let (owner, key) = (shared.clone(), id.to_string());
    let _ = std::thread::Builder::new().name("ld-jump".into()).spawn(move || {
        if !crate::platform::jump_open(&list.app, &item) {
            owner.widgets.write().toast("No se pudo abrir", &item.title, crate::widgets::ToastLevel::Error, 6);
            owner.repaint_all();
        }
        // Lo que se acaba de abrir cambia el orden de los recientes.
        if let Some(lists) = LISTS.lock().as_mut() {
            lists.remove(&key);
        }
    });
    shared.close_launcher();
}

/// `--jump-list <aplicación>`: lo mismo que el menú, por consola.
pub fn report(text: &str) -> serde_json::Value {
    let mut catalog = Catalog::default();
    catalog.replace(build_catalog(crate::platform::scan_apps()));
    let by_id = catalog.apps.iter().find(|app| matches!(&app.launch, Launch::AppsFolder(id) if id.eq_ignore_ascii_case(text)));
    // Lo que no está en el catálogo se toma por un identificador.
    let (launch, target) = by_id.or_else(|| catalog.find(text)).map_or_else(|| (Launch::AppsFolder(text.to_string()), String::new()), |app| (app.launch.clone(), app.target.clone()));
    let start = Instant::now();
    let list = crate::platform::jump_list(&launch, &target);
    let items = |items: &[JumpItem]| items.iter().map(|item| serde_json::json!({ "title": item.title, "detail": item.detail })).collect::<Vec<_>>();
    serde_json::json!({
        "app": list.app.id,
        "program": list.app.exe,
        "ms": start.elapsed().as_millis() as u64,
        "tasks": items(&list.tasks),
        "sections": list.sections.iter().map(|s| serde_json::json!({ "title": s.title, "items": items(&s.items) })).collect::<Vec<_>>(),
    })
}
