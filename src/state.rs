//! Estado compartido entre la interfaz y los hilos de fondo.

use crate::apps::identity::{AppRef, Identity};
use crate::apps::{Catalog, Launch};
use crate::bell::Bell;
use crate::config::Config;
use crate::system::health::Probe;
use crate::system::usage::UsageStore;
use crate::system::{Metrics, Sampling};
use crate::widgets::WidgetStore;
use eframe::egui;
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Director,
    Library,
    Agents,
    Device,
    Optimize,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::Director, Tab::Library, Tab::Agents, Tab::Device, Tab::Optimize, Tab::Settings];

    /// Acepta el nombre en inglés o en español, en minúsculas.
    pub fn parse(name: &str) -> Option<Tab> {
        Some(match name {
            "director" | "home" | "inicio" => Tab::Director,
            "library" | "biblioteca" => Tab::Library,
            "agents" | "agentes" => Tab::Agents,
            "device" | "dispositivo" => Tab::Device,
            "optimize" | "optimizar" => Tab::Optimize,
            "settings" | "ajustes" => Tab::Settings,
            _ => return None,
        })
    }

    /// Como se dice, no como se rotula: lo leen los lectores de pantalla.
    pub fn name(self) -> &'static str {
        match self {
            Tab::Director => "Director",
            Tab::Library => "Biblioteca",
            Tab::Agents => "Agentes",
            Tab::Device => "Dispositivo",
            Tab::Optimize => "Optimizar",
            Tab::Settings => "Ajustes",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tab::Director => "DIRECTOR",
            Tab::Library => "BIBLIOTECA",
            Tab::Agents => "AGENTES",
            Tab::Device => "DISPOSITIVO",
            Tab::Optimize => "OPTIMIZAR",
            Tab::Settings => "AJUSTES",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WinInfo {
    pub hwnd: isize,
    pub title: String,
    pub exe: String,
    pub minimized: bool,
    /// Pide atención (su botón parpadearía en la barra de Windows).
    pub attention: bool,
    /// Índice (en `ShellSnapshot::monitors`) del monitor donde está la ventana.
    pub monitor: usize,
    /// Progreso que la aplicación enseña en su botón (una descarga, una copia…).
    pub progress: Option<Progress>,
    /// Insignia de la aplicación (mensajes sin leer…): versión de su imagen, 0 si no tiene.
    /// La imagen se pide con `platform::window_badge`.
    pub badge: u64,
    /// Lo que Windows sabe de ella y, con eso y el catálogo, de qué aplicación es.
    pub who: Arc<Identity>,
    pub app: Arc<AppRef>,
}

/// Con qué empiezan las claves de icono que son el de una ventana: sobran cuando se cierra.
pub const WINDOW_ICON: &str = "window:";

impl WinInfo {
    fn marks(&self) -> (Option<Progress>, u64) {
        (self.progress, self.badge)
    }

    /// La misma ventana en el mismo estado, sin contar el progreso ni la insignia.
    fn same_window(&self, other: &WinInfo) -> bool {
        // Desmontada campo a campo: uno nuevo tendrá que decidir aquí de qué lado cae.
        let WinInfo { hwnd, title, exe, minimized, attention, monitor, app, who: _, progress: _, badge: _ } = self;
        *hwnd == other.hwnd && *minimized == other.minimized && *attention == other.attention && *monitor == other.monitor && *title == other.title && *exe == other.exe && *app == other.app
    }
}

/// Progreso en el botón de una ventana, como en la barra de tareas de Windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub kind: ProgressKind,
    /// De 0 a 1. Con `Busy` no significa nada.
    pub value: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressKind {
    /// Trabajando, sin saber cuánto falta.
    Busy,
    Normal,
    Paused,
    Error,
}

/// Foto del escritorio de Windows que toma el hilo de ventanas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShellSnapshot {
    pub windows: Vec<WinInfo>,
    pub foreground: isize,
    pub foreground_exe: String,
    /// Monitores conectados, el principal primero.
    pub monitors: Vec<crate::platform::Monitor>,
    /// Monitor donde la ventana activa ocupa toda la pantalla (juego, vídeo): su barra se aparta.
    pub fullscreen_monitor: Option<usize>,
    /// Por monitor: lo ocupa entero una aplicación, aunque ahora se esté usando otra en otro monitor.
    pub fullscreen: Vec<bool>,
    /// Por monitor: hay una ventana maximizada tapando el escritorio y el fondo deja de animarse.
    pub covered: Vec<bool>,
    pub idle_secs: u32,
}

impl ShellSnapshot {
    pub fn all_covered(&self) -> bool {
        !self.covered.is_empty() && self.covered.iter().all(|covered| *covered)
    }

    pub fn is_fullscreen(&self, monitor: usize) -> bool {
        self.fullscreen_monitor == Some(monitor) || self.fullscreen.get(monitor).copied().unwrap_or(false)
    }

    pub fn is_covered(&self, monitor: usize) -> bool {
        self.covered.get(monitor).copied().unwrap_or(false)
    }

    /// Todo menos el tiempo de inactividad, que cambia en cada muestra, y los adornos de los
    /// botones, que solo le importan a la barra (`same_marks`).
    pub fn same_layout(&self, other: &ShellSnapshot) -> bool {
        self.windows.len() == other.windows.len()
            && self.windows.iter().zip(&other.windows).all(|(a, b)| a.same_window(b))
            && self.foreground == other.foreground
            && self.monitors == other.monitors
            && self.fullscreen_monitor == other.fullscreen_monitor
            && self.fullscreen == other.fullscreen
            && self.covered == other.covered
    }

    pub fn same_marks(&self, other: &ShellSnapshot) -> bool {
        same_marks(&self.windows, &other.windows)
    }
}

/// Mismo progreso y mismas insignias.
pub fn same_marks(a: &[WinInfo], b: &[WinInfo]) -> bool {
    a.iter().map(WinInfo::marks).eq(b.iter().map(WinInfo::marks))
}

/// Juego de la categoría Juegos que está abierto ahora mismo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameState {
    pub name: String,
    /// Es la ventana activa (no está minimizado ni detrás de otra cosa).
    pub foreground: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DesktopItem {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub group: &'static str,
    /// Con qué se pide su icono: la ruta, salvo la Papelera, que tiene dos.
    pub icon: String,
}

/// El nombre que se enseña: a los accesos directos se les quita la extensión.
pub fn shown_name(file_name: &str, is_dir: bool) -> &str {
    if is_dir { file_name } else { shortcut_name(file_name).unwrap_or(file_name) }
}

/// El nombre de un acceso directo sin su extensión; `None` si es otra cosa.
pub fn shortcut_name(file_name: &str) -> Option<&str> {
    let (name, ext) = file_name.rsplit_once('.')?;
    (!name.is_empty() && (ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("url"))).then_some(name)
}

/// Grupo en el que se apila un elemento del escritorio, por extensión.
pub fn desktop_group(file_name: &str, is_dir: bool) -> &'static str {
    if is_dir {
        return "Carpetas";
    }
    let ext = file_name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "lnk" | "url" | "exe" | "appref-ms" | "bat" | "cmd" | "msi" => "Accesos",
        "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "pdf" | "xls" | "xlsx" | "ods" | "csv" | "ppt" | "pptx"
        | "odp" | "epub" | "one" => "Documentos",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "heic" | "tif" | "tiff" | "psd" | "ico" | "avif" => {
            "Imágenes"
        }
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "wmv" => "Multimedia",
        "zip" | "rar" | "7z" | "tar" | "gz" | "iso" | "xz" | "bz2" => "Comprimidos",
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "json" | "html" | "css" | "c" | "cpp" | "h" | "cs" | "java"
        | "go" | "sh" | "ps1" | "toml" | "yaml" | "yml" | "xml" | "sql" | "ipynb" => "Código",
        _ => "Otros",
    }
}

pub const DESKTOP_GROUPS: [&str; 8] =
    ["Accesos", "Carpetas", "Documentos", "Imágenes", "Multimedia", "Código", "Comprimidos", "Otros"];

pub enum IconState {
    Pending,
    Missing,
    Ready(egui::TextureHandle, Option<egui::Color32>),
}

#[derive(Default)]
pub struct IconCache {
    map: Mutex<HashMap<String, IconState>>,
    tx: Mutex<Option<Sender<String>>>,
}

impl IconCache {
    pub fn set_sender(&self, tx: Sender<String>) {
        *self.tx.lock() = Some(tx);
    }

    /// Devuelve la textura si ya está; si no, la pide al hilo de iconos y devuelve None.
    pub fn get(&self, key: &str) -> Option<egui::TextureHandle> {
        if key.is_empty() {
            return None;
        }
        let mut map = self.map.lock();
        match map.get(key) {
            Some(IconState::Ready(tex, _)) => Some(tex.clone()),
            Some(_) => None,
            None => {
                map.insert(key.to_string(), IconState::Pending);
                drop(map);
                if let Some(tx) = self.tx.lock().as_ref() {
                    let _ = tx.send(key.to_string());
                }
                None
            }
        }
    }

    pub fn store(&self, key: &str, state: IconState) {
        self.map.lock().insert(key.to_string(), state);
    }

    /// El color se descarta junto con la textura, incluso al cambiar el icono de una ventana.
    pub fn hue(&self, key: &str) -> Option<egui::Color32> {
        match self.map.lock().get(key) {
            Some(IconState::Ready(_, hue)) => *hue,
            _ => None,
        }
    }

    /// ¿Se ha podido sacar? (Para las pruebas; no lo pide.)
    pub fn is_ready(&self, key: &str) -> bool {
        matches!(self.map.lock().get(key), Some(IconState::Ready(..)))
    }

    /// Suelta los iconos de ventanas que ya no están.
    pub fn forget_windows(&self, windows: &[WinInfo]) {
        self.map.lock().retain(|key, _| !key.starts_with(WINDOW_ICON) || windows.iter().any(|w| w.app.icon == *key));
    }

    /// Los vuelve a pedir la próxima vez que se dibujen.
    pub fn forget<'a>(&self, keys: impl Iterator<Item = &'a str>) {
        let mut map = self.map.lock();
        for key in keys {
            // Uno pendiente ya viene de camino.
            if !matches!(map.get(key), Some(IconState::Pending)) {
                map.remove(key);
            }
        }
    }
}

/// Con LowEnd, segundos entre medidas de CPU y memoria si nadie las está mirando.
pub const LOW_END_SECS: u32 = 15;
/// Sin LowEnd, cuando algo a pantalla completa tapa todo lo que las enseña.
const UNSEEN_SECS: u32 = 10;

/// Peticiones de la interfaz que cruzan ventanas (barra -> lanzador, etc.).
pub struct UiState {
    pub launcher_open: bool,
    pub launcher_tab: Tab,
    pub launcher_opened: Instant,
    /// Monitor donde se abre el Director: aquel en el que está el cursor al pedirlo.
    pub launcher_monitor: usize,
    pub onboarding: bool,
    /// La barra de Windows se muestra un momento para llegar a la bandeja.
    pub peek_until: Option<Instant>,
    pub focus_search: bool,
    pub library_category: Option<&'static str>,
    /// La sección de Ajustes en la que abrir.
    pub settings_section: Option<crate::ui::settings::Section>,
}

/// Lo que en la barra de Windows vive en "ajustes rápidos".
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quick {
    /// `None`: el equipo no tiene dispositivo de salida.
    pub volume: Option<crate::platform::Volume>,
    pub network: crate::platform::Network,
}

/// Los timbres de los hilos de fondo. El de ventanas tiene el suyo en `platform::notice`.
#[derive(Default)]
pub struct Bells {
    pub apps: Bell,
    pub metrics: Bell,
    pub health: Bell,
}

pub struct Shared {
    pub config: RwLock<Config>,
    effective: RwLock<Arc<Config>>,
    pub catalog: RwLock<Catalog>,
    pub metrics: RwLock<Metrics>,
    pub probe: RwLock<Probe>,
    pub usage: Mutex<UsageStore>,
    pub widgets: RwLock<WidgetStore>,
    pub shell: RwLock<ShellSnapshot>,
    pub desktop_items: RwLock<Arc<Vec<DesktopItem>>>,
    /// Lo mantiene el hilo de ventanas comparando las ventanas abiertas con el catálogo.
    pub game: RwLock<Option<GameState>>,
    /// Los programas de fondo que ceden mientras se juega. Lo lleva el hilo de ventanas.
    pub eco: Mutex<crate::eco::Eco>,
    pub eco_report: RwLock<crate::eco::Report>,
    /// Volumen y red, para la barra (solo se miden en modo shell: con Explorer son cosa suya).
    pub quick: RwLock<Quick>,
    /// Idioma del teclado de la ventana activa. `None`: solo hay uno, o la barra no lo enseña.
    pub language: RwLock<Option<crate::platform::Language>>,
    /// El historial de Win+V (modo shell).
    pub clipboard: crate::clipboard::Clipboard,
    /// Qué pasó con los programas de inicio en este arranque (modo shell).
    pub startup: RwLock<crate::startup::Report>,
    /// La última acción de sesión o energía que Windows rechazó.
    pub power_error: Mutex<Option<String>>,
    pub toolkit: Mutex<ToolkitView>,
    pub optimize: Mutex<crate::optimize::View>,
    /// Las ventanas secundarias que existen ahora mismo.
    viewports: Mutex<Vec<egui::ViewportId>>,
    /// El selector de ventanas, si está abierto.
    pub switcher: Mutex<Option<crate::ui::switcher::Switcher>>,
    /// Las veces que se le devolvió el foco al abrirse, cuándo y quién lo tenía (diagnóstico).
    pub switcher_focus: Mutex<Option<(u32, u64, String)>>,
    /// Por qué se cerró la última vez y a los cuántos milisegundos (diagnóstico).
    pub switcher_closed: Mutex<Option<(&'static str, u64)>>,
    /// La ventana cuyo botón de la barra tiene el ratón encima.
    pub peek: Mutex<Option<crate::ui::switcher::Peek>>,
    /// El ratón (o algo que se arrastra) está encima de la propia miniatura.
    pub peek_hover: AtomicBool,
    /// El orden de los botones de ventana, común a todas las barras.
    pub taskbar: Mutex<crate::ui::windows_bar::Taskbar>,
    /// El panel rápido, si está abierto; lo que enseña, y por qué se cerró la última vez (diagnóstico).
    pub panel: Mutex<Option<crate::ui::quick_panel::Panel>>,
    pub panel_info: RwLock<crate::ui::quick_panel::Info>,
    pub panel_closed: Mutex<Option<&'static str>>,
    /// El menú de clic derecho de la barra: lo mismo, y el que cerró la última pulsación en ella.
    pub menu: Mutex<Option<crate::ui::bar_menu::Menu>>,
    pub menu_closed: Mutex<Option<&'static str>>,
    pub menu_pressed: Mutex<Option<(crate::ui::bar_menu::Target, isize)>>,
    /// Lo que suena. Es privado: no se guarda ni se cuenta fuera.
    pub media: crate::ui::media::Media,
    /// Archivos, ajustes y recientes que encajan con lo escrito en el buscador del Director.
    pub search: Mutex<crate::search::View>,
    /// Latido de la interfaz: vueltas con dibujo, vueltas sin él y cuándo fue la última con dibujo.
    pub ui_beat: UiBeat,
    /// Con qué biblioteca gráfica y qué tarjeta se dibuja (diagnóstico).
    pub drawn_with: OnceLock<String>,
    /// Cómo va la actualización automática.
    pub update: RwLock<crate::update::Status>,
    update_tx: Mutex<Option<std::sync::mpsc::Sender<crate::update::Command>>>,
    /// Cambia con cada ajuste guardado (para rehacer lo que dependa de la configuración).
    pub config_rev: AtomicU64,
    /// Cambia cuando las ventanas o los monitores se han movido y la barra tiene que comprobar su sitio.
    pub layout_rev: AtomicU64,
    /// Repasos de ventanas desde el arranque (diagnóstico).
    pub passes: AtomicU64,
    /// Los discos han cambiado y hay que volver a mirarlos.
    pub disks_stale: AtomicBool,
    pub bells: Bells,
    desktop_due: Mutex<Option<Instant>>,
    pub icons: IconCache,
    pub ui: Mutex<UiState>,
    ctx: OnceLock<egui::Context>,
    pub mcp_port: AtomicU16,
    /// Copia del número de monitores para no tomar el candado de `shell` al repintar.
    pub monitor_count: AtomicUsize,
    detail_until: Mutex<Instant>,
    rescan: AtomicBool,
    quit: AtomicBool,
    pub demo: bool,
}

/// La barra del monitor principal es la ventana raíz; las demás, ventanas secundarias.
/// Lo que la interfaz cuenta de Another's Toolbox.
#[derive(Default)]
pub struct ToolkitView {
    /// Esperando al permiso de administrador.
    pub opening: bool,
    pub error: Option<String>,
}

/// Para saber desde fuera si la ventana principal (la barra) sigue dibujando.
pub struct UiBeat {
    pub frames: AtomicU64,
    pub logic: AtomicU64,
    pub last_frame: Mutex<Instant>,
    pub minimized: std::sync::atomic::AtomicBool,
    /// Alguien pidió repintar la barra y todavía no le ha llegado el turno.
    pub bar_wanted: std::sync::atomic::AtomicBool,
    /// Fotogramas del Director, lo que tardó el último (ms) y turnos cedidos a la barra.
    pub director_frames: AtomicU64,
    /// Fotogramas de la capa de escritorio, sumando todos los monitores.
    pub desktop_frames: AtomicU64,
    pub director_ms: AtomicU64,
    pub turns_given: AtomicU64,
}

impl Default for UiBeat {
    fn default() -> Self {
        Self {
            frames: AtomicU64::new(0),
            logic: AtomicU64::new(0),
            last_frame: Mutex::new(Instant::now()),
            minimized: Default::default(),
            bar_wanted: Default::default(),
            director_frames: AtomicU64::new(0),
            desktop_frames: AtomicU64::new(0),
            director_ms: AtomicU64::new(0),
            turns_given: AtomicU64::new(0),
        }
    }
}

impl UiBeat {
    /// ¿Lleva la barra demasiado sin dibujar? Windows reparte el repintado de arriba abajo: con
    /// el Director encima y un equipo lento (o sin gráfica) a la barra no le llegaría nunca.
    pub fn bar_starving(&self) -> bool {
        let idle = self.last_frame.lock().elapsed();
        Self::starving(idle, self.bar_wanted.load(Ordering::Relaxed))
    }

    /// Si la barra tiene algo pendiente, un cuarto de segundo ya es mucho; si no, se le da una
    /// vuelta por segundo para lo que tenga programado ella sola (el reloj, la bandeja…).
    pub fn starving(idle: Duration, wanted: bool) -> bool {
        idle > Duration::from_millis(if wanted { 250 } else { 1000 })
    }
}

/// Hace un rato. Rust no promete que ese momento quepa en el reloj, y restar sin mirar cerraría el
/// programa si no cupiera.
pub fn ago(time: Duration) -> Instant {
    let now = Instant::now();
    now.checked_sub(time).unwrap_or(now)
}

pub fn bar_viewport(monitor: usize) -> egui::ViewportId {
    if monitor == 0 {
        egui::ViewportId::ROOT
    } else {
        egui::ViewportId::from_hash_of(("lightdesktop-bar", monitor))
    }
}

pub fn desktop_viewport(monitor: usize) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("lightdesktop-desktop", monitor))
}

pub fn peek_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("lightdesktop-peek")
}

pub fn panel_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("lightdesktop-panel")
}

pub fn menu_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("lightdesktop-menu")
}

pub fn clipboard_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("lightdesktop-clipboard")
}

pub fn switcher_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("lightdesktop-switcher")
}

pub fn toasts_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("lightdesktop-toasts")
}

pub fn launcher_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("lightdesktop-launcher")
}

impl Shared {
    pub fn new(config: Config, demo: bool) -> Self {
        let now = Instant::now();
        let onboarding = !config.first_run_done;
        let monitors = crate::platform::monitors();
        let monitor_count = monitors.len().max(1);
        Self {
            effective: RwLock::new(Arc::new(config.effective())),
            config: RwLock::new(config),
            catalog: RwLock::new(Catalog::default()),
            metrics: RwLock::new(Metrics::default()),
            probe: RwLock::new(Probe::default()),
            usage: Mutex::new(UsageStore::load()),
            widgets: RwLock::new(WidgetStore::default()),
            shell: RwLock::new(ShellSnapshot { covered: vec![false; monitors.len()], monitors, ..Default::default() }),
            desktop_items: RwLock::new(Arc::default()),
            game: RwLock::new(None),
            eco: Mutex::new(crate::eco::Eco::new(crate::config::data_dir().join("eco.json"))),
            eco_report: RwLock::default(),
            quick: RwLock::new(Quick::default()),
            language: RwLock::new(None),
            clipboard: Default::default(),
            startup: RwLock::new(crate::startup::Report::default()),
            power_error: Mutex::new(None),
            toolkit: Mutex::new(ToolkitView::default()),
            optimize: Mutex::new(crate::optimize::View::default()),
            switcher: Mutex::new(None),
            viewports: Mutex::default(),
            switcher_focus: Mutex::new(None),
            switcher_closed: Mutex::new(None),
            peek: Mutex::new(None),
            peek_hover: AtomicBool::new(false),
            taskbar: Default::default(),
            panel: Mutex::new(None),
            panel_info: Default::default(),
            panel_closed: Mutex::new(None),
            menu: Mutex::new(None),
            menu_closed: Mutex::new(None),
            menu_pressed: Mutex::new(None),
            media: Default::default(),
            search: Mutex::new(crate::search::View::default()),
            ui_beat: UiBeat::default(),
            drawn_with: OnceLock::new(),
            update: RwLock::new(crate::update::Status::default()),
            update_tx: Mutex::new(None),
            config_rev: AtomicU64::new(0),
            layout_rev: AtomicU64::new(0),
            passes: AtomicU64::new(0),
            disks_stale: AtomicBool::new(false),
            bells: Bells::default(),
            desktop_due: Mutex::default(),
            icons: IconCache::default(),
            ui: Mutex::new(UiState {
                launcher_open: onboarding,
                launcher_tab: Tab::Director,
                launcher_opened: now,
                launcher_monitor: 0,
                onboarding,
                peek_until: None,
                focus_search: false,
                library_category: None,
                settings_section: None,
            }),
            ctx: OnceLock::new(),
            mcp_port: AtomicU16::new(0),
            monitor_count: AtomicUsize::new(monitor_count),
            detail_until: Mutex::new(now),
            rescan: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            demo,
        }
    }

    pub fn set_ctx(&self, ctx: egui::Context) {
        let _ = self.ctx.set(ctx);
    }

    pub fn ctx(&self) -> Option<&egui::Context> {
        self.ctx.get()
    }

    /// Pide repintar una ventana, solo si existe: egui crea en el acto la que no conoce y, si quien
    /// acaba entonces su vuelta no es la barra, sale una ventana en blanco que se queda el foco.
    pub fn repaint_of(&self, viewport: egui::ViewportId) {
        if let Some(ctx) = self.living(viewport) {
            ctx.request_repaint_of(viewport);
        }
    }

    fn repaint_once(&self, viewport: egui::ViewportId) {
        if let Some(ctx) = self.living(viewport) {
            ctx.request_repaint_after_for(std::time::Duration::from_millis(1), viewport);
        }
    }

    fn living(&self, viewport: egui::ViewportId) -> Option<&egui::Context> {
        let alive = viewport == egui::ViewportId::ROOT || self.viewports.lock().contains(&viewport);
        self.ctx.get().filter(|_| alive)
    }

    /// Las ventanas que la barra principal mantiene en esta vuelta. Las nuevas, a dibujar ya.
    pub fn set_viewports(&self, ctx: &egui::Context, now: Vec<egui::ViewportId>) {
        let before = std::mem::replace(&mut *self.viewports.lock(), now.clone());
        for id in now.into_iter().filter(|id| !before.contains(id)) {
            ctx.request_repaint_of(id);
        }
    }

    pub fn monitor_count(&self) -> usize {
        self.monitor_count.load(Ordering::Relaxed).max(1)
    }

    pub fn repaint_bar(&self) {
        if self.view_config().bar.dock {
            self.repaint_of(crate::ui::glass::island_id());
        }
        self.ui_beat.bar_wanted.store(true, Ordering::Relaxed);
        for monitor in 0..self.monitor_count() {
            self.repaint_of(bar_viewport(monitor));
        }
    }

    /// Solo han cambiado unas cifras: basta un dibujo. (`request_repaint` pide siempre dos, por si
    /// algo tiene que recolocarse, y con esto se pagaría el doble cada segundo.)
    pub fn repaint_bar_once(&self) {
        for monitor in 0..self.monitor_count() {
            self.repaint_once(bar_viewport(monitor));
        }
    }

    /// El escritorio quiere otro dibujo dentro de `wait`. Lo pide el hilo de ventanas a su hora, si
    /// para entonces sigue a la vista.
    pub fn desktop_due(&self, wait: Duration) {
        let at = Instant::now() + wait;
        let mut due = self.desktop_due.lock();
        *due = Some(due.map_or(at, |before| before.min(at)));
        crate::platform::notice(crate::platform::notice::PLANS);
    }

    /// ¿Cuándo le toca?
    pub fn next_desktop(&self) -> Option<Instant> {
        *self.desktop_due.lock()
    }

    pub fn draw_due_desktop(&self) {
        *self.desktop_due.lock() = None;
        self.repaint_desktop();
    }

    /// Lo tapado no se dibuja: cuando se destapa, el repaso de ventanas lo pide otra vez.
    pub fn repaint_desktop(&self) {
        for monitor in 0..self.monitor_count() {
            // Si alguien la está cambiando ahora mismo, se dibuja y ya está.
            if self.shell.try_read().is_some_and(|shell| shell.is_covered(monitor)) {
                continue;
            }
            // Un dibujo y no dos cuando la pantalla entera sale cara (ver `repaint_bar_once`).
            if crate::theme::still() {
                self.repaint_once(desktop_viewport(monitor));
            } else {
                self.repaint_of(desktop_viewport(monitor));
            }
        }
    }

    pub fn repaint_all(&self) {
        self.repaint_bar();
        self.repaint_desktop();
        self.repaint_of(launcher_viewport());
    }

    /// Mira si ha cambiado el tamaño de texto de Windows. La barra cambia de alto con él: que se
    /// recoloque ya.
    pub fn check_text_scale(&self) {
        if crate::ui::access::refresh() {
            self.layout_rev.fetch_add(1, Ordering::Relaxed);
            self.repaint_all();
        }
    }

    pub fn quitting(&self) -> bool {
        self.quit.load(Ordering::Relaxed)
    }

    pub fn set_update_channel(&self, sender: std::sync::mpsc::Sender<crate::update::Command>) {
        *self.update_tx.lock() = Some(sender);
    }

    /// Pide al hilo de actualizaciones que compruebe (o instale) ahora.
    pub fn request_update(&self, command: crate::update::Command) -> bool {
        self.update_tx.lock().as_ref().map_or(false, |sender| sender.send(command).is_ok())
    }

    pub fn request_quit(&self) {
        self.quit.store(true, Ordering::SeqCst);
        crate::crash::closing();
        self.wake_workers();
        self.repaint_bar();
    }

    /// Ha cambiado algo de lo que depende lo que hacen los hilos de fondo: que vuelvan a mirar.
    pub fn wake_workers(&self) {
        self.bells.apps.ring();
        self.bells.metrics.ring();
        self.bells.health.ring();
        crate::platform::notice(crate::platform::notice::WINDOWS);
    }

    /// Pide volver a buscar las aplicaciones instaladas.
    pub fn request_scan(&self) {
        self.rescan.store(true, Ordering::SeqCst);
        self.bells.apps.ring();
    }

    /// ¿Se ha pedido? Contestar es darlo por atendido.
    pub fn take_scan_request(&self) -> bool {
        self.rescan.swap(false, Ordering::SeqCst)
    }

    /// La barra de Windows se enseña hasta `until`; el hilo de ventanas la vuelve a esconder.
    pub fn set_native_peek(&self, until: Option<Instant>) {
        self.ui.lock().peek_until = until;
        crate::platform::peek_native_taskbar(until.is_some());
        crate::platform::notice(crate::platform::notice::PLANS);
    }

    /// La interfaz está mostrando procesos: el muestreo detallado sigue activo unos segundos.
    pub fn want_detail(&self) {
        let now = Instant::now();
        let before = std::mem::replace(&mut *self.detail_until.lock(), now + Duration::from_secs(8));
        if before <= now {
            self.bells.metrics.ring();
            self.bells.health.ring();
        }
    }

    pub fn detail_wanted(&self) -> bool {
        *self.detail_until.lock() > Instant::now()
    }

    /// La configuración que se aplica, con lo que LowEnd simplifica (ver `Config::effective`).
    pub fn view_config(&self) -> Arc<Config> {
        self.effective.read().clone()
    }

    fn note_launch(&self, id: &str) {
        let mut cfg = self.config.write();
        cfg.note_launch(id);
        *self.effective.write() = Arc::new(cfg.effective());
    }

    pub fn low_end(&self) -> bool {
        self.config.read().performance.low_end
    }

    /// Por qué convendría encender LowEnd en este equipo, si es que conviene.
    pub fn modest(&self) -> Option<String> {
        let m = self.metrics.read();
        crate::system::modest(m.physical_cores, m.mem_total, crate::theme::software_drawing())
    }

    /// Juego abierto, si el modo juego está activado en Ajustes.
    pub fn active_game(&self) -> Option<GameState> {
        let game = self.game.read().clone()?;
        if self.low_end() {
            return Some(game);
        }
        (self.config.read().performance.game_mode != crate::config::GameMode::Off).then_some(game)
    }

    /// ¿Hay algo a pantalla completa que tape las cifras de la barra y las del escritorio?
    fn figures_unseen(&self) -> bool {
        let screens = {
            let shell = self.shell.read();
            let Some(full) = shell.fullscreen_monitor else { return false };
            // La barra de otro monitor sigue a la vista.
            shell.all_covered() && (shell.monitors.len() == 1 || (full == 0 && !self.config.read().bar.all_monitors))
        };
        screens && !self.detail_wanted() && !crate::platform::bars_insist() && self.panel_monitor().is_none() && !self.ui.lock().launcher_open
    }

    /// Ritmo de medición que toca: normal, o el del modo juego mientras haya un juego abierto.
    pub fn sampling(&self) -> Sampling {
        if self.low_end() {
            // Mientras se juega, nada; y si no, casi nada salvo que se esté mirando.
            return match (self.playing(), self.detail_wanted()) {
                (true, _) => Sampling::Paused,
                (_, true) => Sampling::Live,
                _ => Sampling::Spaced(LOW_END_SECS),
            };
        }
        if self.game.read().is_none() {
            return if self.figures_unseen() { Sampling::Spaced(UNSEEN_SECS) } else { Sampling::Live };
        }
        let cfg = self.config.read();
        match cfg.performance.game_mode {
            crate::config::GameMode::Off => Sampling::Live,
            crate::config::GameMode::Slow => Sampling::Slow(cfg.performance.game_interval_secs),
            crate::config::GameMode::Pause => Sampling::Paused,
        }
    }

    /// Se está jugando ahora mismo (juego delante y modo juego activo): la interfaz también afloja.
    /// Con LowEnd cuenta como juego cualquier cosa a pantalla completa: no hace falta conocerlo.
    pub fn playing(&self) -> bool {
        if self.low_end() && self.shell.read().fullscreen_monitor.is_some() {
            return true;
        }
        self.active_game().is_some_and(|g| g.foreground)
    }

    /// Lo que hay delante si se juega y los programas de fondo tienen que ceder.
    pub fn eco_scene(&self) -> Option<crate::eco::Scene> {
        if self.demo || !self.config.read().performance.brake_background {
            return None;
        }
        let known = self.game.read().as_ref().filter(|g| g.foreground).map(|g| g.name.clone());
        let shell = self.shell.read();
        // Como en `playing`: con LowEnd vale cualquier cosa a pantalla completa.
        let game = known.or_else(|| (self.low_end() && shell.fullscreen_monitor.is_some()).then(|| crate::system::usage::pretty_exe(&shell.foreground_exe)))?;
        crate::eco::Scene::new(&shell, game)
    }

    pub fn save_config(&self) {
        // De uno en uno: que no acabe en el disco la penúltima.
        static TURN: Mutex<()> = Mutex::new(());
        let _turn = TURN.lock();
        let snapshot = self.config.read().clone();
        snapshot.save();
    }

    /// Guarda lo que solo está en memoria, sin esperar por nadie: el proceso está a punto de morir y
    /// la interfaz podría tener cogido un candado y no soltarlo.
    pub fn save_now(&self) {
        if let Some(mut usage) = self.usage.try_lock_for(Duration::from_millis(500)) {
            usage.save_if_dirty();
        }
        if let Some(cfg) = self.config.try_read_for(Duration::from_millis(500)) {
            cfg.save();
        }
    }

    /// El equipo vuelve de la suspensión: todo se mira ya, sin esperar a que le toque a cada cosa. Y se
    /// dibuja, que es como se sabe si la gráfica sigue ahí.
    pub fn woke_up(&self) {
        use crate::platform::notice;
        crate::platform::notice(notice::WINDOWS | notice::ORDER | notice::SOUND | notice::NETWORK | notice::TEXT);
        self.layout_rev.fetch_add(1, Ordering::Relaxed);
        self.bells.metrics.ring();
        self.repaint_all();
    }

    /// Modifica la configuración, la guarda y repinta todo.
    pub fn update_config(&self, change: impl FnOnce(&mut Config)) {
        self.change_config(change);
        self.save_config();
    }

    fn change_config(&self, change: impl FnOnce(&mut Config)) {
        {
            let mut cfg = self.config.write();
            change(&mut cfg);
            cfg.sanitize();
            *self.effective.write() = Arc::new(cfg.effective());
        }
        self.config_rev.fetch_add(1, Ordering::Relaxed);
        self.wake_workers();
        self.repaint_all();
    }

    /// Lo mismo, pero al disco va cuando se deja de cambiar: un deslizador o un campo de texto cambian
    /// en cada paso, y esperar cada vez al disco daría tirones. Al salir se guarda siempre.
    pub fn update_config_soon(self: &Arc<Self>, change: impl FnOnce(&mut Config)) {
        static WAITING: AtomicBool = AtomicBool::new(false);
        self.change_config(change);
        if WAITING.swap(true, Ordering::AcqRel) {
            return;
        }
        let shared = self.clone();
        let spawned = std::thread::Builder::new().name("ld-save".into()).spawn(move || {
            loop {
                let seen = shared.config_rev.load(Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(400));
                if shared.config_rev.load(Ordering::Relaxed) == seen {
                    break;
                }
            }
            WAITING.store(false, Ordering::Release);
            shared.save_config();
        });
        if spawned.is_err() {
            WAITING.store(false, Ordering::Release);
            self.save_config();
        }
    }

    /// Win+Mayús+S sin Explorer: se elige una zona, y va al portapapeles y a la carpeta de capturas.
    pub fn capture(self: &Arc<Self>) {
        let shared = self.clone();
        let _ = std::thread::Builder::new().name("ld-capture".into()).spawn(move || {
            use crate::widgets::{ToastLevel, ToastLink};
            match crate::platform::capture_area() {
                Some(Some(path)) => {
                    let link = ToastLink::Path(path.to_string_lossy().into_owned());
                    shared.toast("Captura copiada", "También está en la carpeta Capturas de pantalla. Pulsa para abrirla.", ToastLevel::Success, 6, Some(link));
                }
                Some(None) => shared.toast("Captura copiada", "No se ha podido guardar en un archivo: solo está en el portapapeles.", ToastLevel::Warning, 6, None),
                None => {}
            }
        });
    }

    /// Con Explorer debajo ya lo enseña su barra: solo si se pide.
    pub fn shows_language(&self) -> bool {
        let cfg = self.config.read();
        cfg.bar.enabled && (crate::platform::is_shell() || cfg.keyboard.language_in_bar)
    }

    /// La ventana lo cambia cuando le llega: se lee un momento después, sin esperar al repaso.
    pub fn next_language(self: &Arc<Self>) {
        crate::platform::next_language();
        let shared = self.clone();
        let _ = std::thread::Builder::new().name("ld-language".into()).spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            shared.read_language();
        });
    }

    pub fn read_language(&self) {
        let language = self.shows_language().then(crate::platform::language).flatten();
        if *self.language.read() != language {
            *self.language.write() = language;
            self.repaint_bar();
        }
    }

    pub fn open_launcher(&self, tab: Option<Tab>) {
        // Aquí y no al dibujar: cerrado y abierto entre dos dibujos, se quedaría el de antes.
        self.check_text_scale();
        {
            let mut ui = self.ui.lock();
            if !ui.launcher_open {
                ui.launcher_open = true;
                ui.launcher_opened = Instant::now();
                ui.launcher_monitor = crate::platform::cursor_monitor();
                ui.focus_search = true;
            }
            if let Some(tab) = tab {
                ui.launcher_tab = tab;
            }
        }
        self.repaint_all();
    }

    pub fn close_launcher(&self) {
        self.ui.lock().launcher_open = false;
        // La barra es quien retira la ventana del Director; el Director solo necesita una
        // vuelta más para esconderse.
        self.repaint_all();
    }

    fn close_switcher(&self, why: &'static str) -> Option<crate::ui::switcher::Switcher> {
        let closed = self.switcher.lock().take()?;
        *self.switcher_closed.lock() = Some((why, closed.opened.elapsed().as_millis() as u64));
        Some(closed)
    }

    fn open_switcher(&self, monitor: usize, pinned: bool, step: i32) {
        use crate::ui::switcher::Switcher;
        let windows = Switcher::ordered(self.shell.read().windows.clone(), &crate::platform::window_order());
        *self.switcher_focus.lock() = None;
        *self.switcher.lock() = Switcher::new(windows, monitor, pinned, step);
    }

    fn repaint_switcher(&self) {
        // La ventana la crea y la retira la barra principal.
        self.repaint_of(egui::ViewportId::ROOT);
        self.repaint_of(switcher_viewport());
    }

    /// Enseña un aviso, o lo guarda si hay algo a pantalla completa. Su ventana la crea la barra.
    pub fn toast(&self, title: &str, message: &str, level: crate::widgets::ToastLevel, seconds: u64, link: Option<crate::widgets::ToastLink>) {
        self.widgets.write().toast_to(title, message, level, seconds, link);
        self.repaint_bar();
    }

    /// Que los discos se miren ya, sin esperar a la próxima medida.
    pub fn measure_disks(&self) {
        self.disks_stale.store(true, Ordering::Relaxed);
        self.bells.metrics.ring();
    }

    /// La primera vez que se abre una versión con novedades, un aviso que lleva a ellas. Solo uno, y
    /// nunca a quien acaba de instalar: para él todo es nuevo. `LIGHTDESKTOP_NEWS=off` lo calla.
    pub fn announce_news(&self) {
        let news = crate::news::latest();
        let due = {
            let cfg = self.config.read();
            cfg.first_run_done && cfg.news_seen != news.id()
        };
        if !due || std::env::var("LIGHTDESKTOP_NEWS").is_ok_and(|v| v == "off") {
            return;
        }
        self.update_config(|c| c.news_seen = news.id().to_string());
        let link = crate::widgets::ToastLink::Settings(crate::ui::settings::Section::Startup);
        self.toast("LightDesktop tiene novedades", &format!("{}. Pulsa para verlas; se quedan en Ajustes › Inicio y actualizaciones.", news.title.split(" · ").next().unwrap_or_default()), crate::widgets::ToastLevel::Info, 12, Some(link));
    }

    /// Expulsa una unidad extraíble y dice cómo ha ido.
    pub fn eject(self: &std::sync::Arc<Self>, mount: &str) {
        let (shared, mount) = (self.clone(), mount.to_string());
        let _ = std::thread::Builder::new().name("ld-eject".into()).spawn(move || {
            use crate::widgets::ToastLevel;
            let name = mount.trim_end_matches(['\\', '/']);
            match crate::platform::eject(&mount) {
                Ok(()) => shared.toast(&format!("Ya puedes quitar {name}"), "Todo lo pendiente está guardado.", ToastLevel::Success, 8, None),
                Err(why) => shared.toast(&format!("No se ha podido expulsar {name}"), &format!("Motivo: {why}."), ToastLevel::Warning, 10, Some(crate::widgets::ToastLink::Tab(Tab::Device))),
            }
            shared.repaint_all();
        });
    }

    pub fn set_peek(&self, monitor: usize, peek: Option<crate::ui::switcher::Peek>) {
        let mut shown = self.peek.lock();
        // Cada barra solo retira la suya.
        if *shown == peek || (peek.is_none() && shown.as_ref().is_some_and(|p| p.monitor != monitor)) {
            return;
        }
        if peek.is_none() {
            self.peek_hover.store(false, Ordering::Relaxed);
            let mut taskbar = self.taskbar.lock();
            taskbar.cards.clear();
            taskbar.peek = None;
        }
        *shown = peek;
        drop(shown);
        self.repaint_of(egui::ViewportId::ROOT);
        self.repaint_of(peek_viewport());
    }

    /// Elegida una ventana en las miniaturas: al frente, y las miniaturas sobran.
    pub fn peek_pick(&self, hwnd: isize) {
        crate::platform::bring_window(hwnd);
        let monitor = self.peek.lock().as_ref().map(|p| p.monitor);
        if let Some(monitor) = monitor {
            self.set_peek(monitor, None);
        }
    }

    /// Un paso de Alt+Tab: abre el selector o avanza en él.
    pub fn switcher_step(&self, step: i32) {
        let open = self.switcher.lock().as_mut().map(|s| s.step(step)).is_some();
        if !open {
            self.open_switcher(crate::platform::cursor_monitor(), false, step);
        }
        self.repaint_switcher();
    }

    /// Todas las ventanas, a elegir con el ratón o el teclado.
    pub fn switcher_show(&self, monitor: usize) {
        if self.close_switcher("segunda pulsación").is_none() {
            self.open_switcher(monitor, true, 0);
        }
        self.repaint_switcher();
    }

    pub fn switcher_commit(&self) {
        let chosen = self.close_switcher("elegida").and_then(|s| s.windows.get(s.index).map(|w| w.hwnd));
        if let Some(hwnd) = chosen {
            crate::platform::bring_window(hwnd);
        }
        self.repaint_switcher();
    }

    pub fn switcher_cancel(&self, why: &'static str) {
        self.close_switcher(why);
        self.repaint_switcher();
    }

    pub fn toggle_launcher(&self) {
        let open = self.ui.lock().launcher_open;
        if open {
            self.close_launcher();
        } else {
            self.open_launcher(None);
        }
    }

    /// Bloquear, suspender, cerrar sesión, reiniciar o apagar. Va en un hilo aparte: suspender no
    /// vuelve hasta que el equipo despierta.
    pub fn power(self: &std::sync::Arc<Self>, action: crate::platform::PowerAction) {
        *self.power_error.lock() = None;
        let shared = self.clone();
        let spawned = std::thread::Builder::new().name("ld-power".into()).spawn(move || match crate::platform::power(action) {
            Ok(()) => shared.close_launcher(),
            Err(err) => {
                *shared.power_error.lock() = Some(format!("{}: {err}", action.label()));
                shared.repaint_all();
            }
        });
        if spawned.is_err() {
            *self.power_error.lock() = Some(format!("{}: no se pudo empezar", action.label()));
        }
    }

    /// Busca más allá de las aplicaciones. Los ajustes salen al momento; lo que toca el disco, en un
    /// hilo aparte y solo cuando se deja de teclear. Repetir la misma búsqueda no hace nada.
    pub fn search_for(self: &std::sync::Arc<Self>, text: &str) {
        let text = text.trim();
        {
            let mut view = self.search.lock();
            if view.query == text {
                return;
            }
            *view = crate::search::View { query: text.to_string(), hits: crate::search::instant(text), busy: !text.is_empty() };
        }
        if text.is_empty() {
            return;
        }
        let (shared, text) = (self.clone(), text.to_string());
        let spawned = std::thread::Builder::new().name("ld-search".into()).spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(160));
            let outdated = || shared.search.lock().query != text;
            if outdated() {
                return;
            }
            let found = crate::search::find(&text, &outdated);
            {
                let mut view = shared.search.lock();
                if view.query != text {
                    return;
                }
                view.hits = found.hits;
                view.busy = false;
            }
            shared.repaint_all();
        });
        if spawned.is_err() {
            self.search.lock().busy = false;
        }
    }

    /// Abre Another's Toolbox. En un hilo aparte: Windows pide permiso de administrador y no se
    /// vuelve hasta que alguien contesta.
    pub fn open_toolkit(self: &std::sync::Arc<Self>) {
        {
            let mut view = self.toolkit.lock();
            if std::mem::replace(&mut view.opening, true) {
                return;
            }
            view.error = None;
        }
        let shared = self.clone();
        let spawned = std::thread::Builder::new().name("ld-toolkit".into()).spawn(move || {
            let result = crate::toolkit::open();
            {
                let mut view = shared.toolkit.lock();
                view.opening = false;
                view.error = result.as_ref().err().cloned();
            }
            let level = if result.is_ok() { crate::widgets::ToastLevel::Info } else { crate::widgets::ToastLevel::Error };
            let (title, text) = match result {
                Ok(()) => (format!("Abriendo {}", crate::toolkit::NAME), "Tarda unos segundos en aparecer.".to_string()),
                Err(err) => (format!("No se pudo abrir {}", crate::toolkit::NAME), err),
            };
            shared.widgets.write().toast(&title, &text, level, 6);
            if level == crate::widgets::ToastLevel::Info {
                // Su ventana saldría debajo del Director.
                shared.close_launcher();
            }
            shared.repaint_all();
        });
        if spawned.is_err() {
            *self.toolkit.lock() = ToolkitView { opening: false, error: Some("no se pudo empezar".into()) };
        }
    }

    /// Abre una app del catálogo y anota el lanzamiento. Devuelve su nombre si existía.
    pub fn launch_app(self: &std::sync::Arc<Self>, id: &str) -> Option<String> {
        let (name, launch, hidden): (String, Launch, Option<&'static str>) = {
            let catalog = self.catalog.read();
            let app = catalog.get(id)?;
            (app.name.clone(), app.launch.clone(), app.without_explorer().filter(|_| app.needs_explorer))
        };
        if launch == Launch::Toolkit {
            self.open_toolkit();
            self.note_launch(id);
            self.save_config();
            return Some(name);
        }
        // Windows puede tardar en volver, o esperar a que se conteste un aviso: que no congele la barra.
        let (shared, title, id) = (self.clone(), name.clone(), id.to_string());
        let _ = std::thread::Builder::new().name("ld-launch".into()).spawn(move || {
            // Las de otras aplicaciones no cuentan: que se abra algo a la vez no quiere decir que sea esta.
            let seen = |shared: &Self| shared.shell.read().windows.iter().filter(|w| w.app.id.as_deref().is_none_or(|app| app == id)).map(|w| w.hwnd).collect::<Vec<_>>();
            let before = seen(&shared);
            let hidden = hidden.filter(|_| crate::platform::is_shell());
            if hidden.is_some() {
                // Sin Explorer Windows puede tardar mucho en contestar, o decir que no: en los dos casos
                // lo que hay que contar es el motivo, y a su hora.
                let _ = std::thread::Builder::new().name("ld-activate".into()).spawn(move || crate::platform::launch(&launch));
            } else if !crate::platform::launch(&launch) {
                shared.toast("No se pudo abrir", &title, crate::widgets::ToastLevel::Error, 5, None);
                return;
            }
            shared.note_launch(&id);
            shared.save_config();
            // Windows dice que la ha abierto aunque su ventana no vaya a verse nunca: se mira, y si
            // no sale nada se cuenta el motivo.
            let Some(why) = hidden else { return };
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(8) {
                std::thread::sleep(Duration::from_millis(500));
                if seen(&shared).iter().any(|hwnd| !before.contains(hwnd)) {
                    return;
                }
            }
            shared.toast(&format!("{title} no se puede abrir así"), why, crate::widgets::ToastLevel::Warning, 10, None);
        });
        self.close_launcher();
        Some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_groups_by_extension() {
        assert_eq!(desktop_group("Informe.PDF", false), "Documentos");
        assert_eq!(desktop_group("Chrome.lnk", false), "Accesos");
        assert_eq!(desktop_group("foto.jpeg", false), "Imágenes");
        assert_eq!(desktop_group("main.rs", false), "Código");
        assert_eq!(desktop_group("backup.7z", false), "Comprimidos");
        assert_eq!(desktop_group("sin_extension", false), "Otros");
        assert_eq!(desktop_group("Proyectos.v2", true), "Carpetas");
        for group in ["Accesos", "Documentos", "Imágenes", "Código", "Comprimidos", "Otros", "Carpetas", "Multimedia"] {
            assert!(DESKTOP_GROUPS.contains(&group));
        }
    }

    #[test]
    fn ago_does_not_fall_before_the_clock_began() {
        assert!(ago(Duration::from_secs(10)).elapsed() < Duration::from_secs(12));
        // Más de lo que cabe en cualquier reloj.
        assert!(ago(Duration::MAX).elapsed() < Duration::from_secs(2));
    }
}
