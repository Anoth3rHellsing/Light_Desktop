//! Configuración persistente (JSON en %APPDATA%\LightDesktop\config.json).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Carpeta de datos. Se puede forzar con `LIGHTDESKTOP_DATA_DIR` (tests, modo portable).
pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("LIGHTDESKTOP_DATA_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("LightDesktop");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join("lightdesktop");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("lightdesktop");
    }
    PathBuf::from(".lightdesktop")
}

/// Escritura atómica: fichero temporal + rename. Nadie lo ve a medias.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    replace(path, bytes, false)
}

/// Además espera a que esté en el disco: sin eso, tras un corte de luz puede quedar el nombre nuevo
/// con el contenido vacío. Tarda; no es para lo que se escribe cada poco.
pub fn write_durable(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    replace(path, bytes, true)
}

fn replace(path: &Path, bytes: &[u8], sync: bool) -> std::io::Result<()> {
    use std::io::Write;
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Uno distinto cada vez: dos hilos (o dos procesos) guardando a la vez no se mezclan.
    let turn = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}-{turn}.tmp", std::process::id()));
    let written = std::fs::File::create(&tmp)
        .and_then(|mut file| file.write_all(bytes).and_then(|_| if sync { file.sync_all() } else { Ok(()) }))
        .and_then(|_| put_in_place(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp); // disco lleno: que no quede el trozo
    }
    written
}

/// Windows no deja sustituir un fichero mientras otro programa lo lee (un antivirus, una copia de
/// seguridad). Es cosa de milisegundos: se insiste un poco, un tercio de segundo como mucho.
fn put_in_place(tmp: &Path, path: &Path) -> std::io::Result<()> {
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    let mut wait = 5;
    loop {
        match std::fs::rename(tmp, path) {
            Err(e) if cfg!(windows) && wait <= 160 && matches!(e.raw_os_error(), Some(ACCESS_DENIED | SHARING_VIOLATION)) => {
                std::thread::sleep(std::time::Duration::from_millis(wait));
                wait *= 2;
            }
            done => return done,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum BarPosition {
    Top,
    Bottom,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum IslandPosition {
    Left,
    Right,
    #[default]
    #[serde(other)]
    Center,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WallpaperStyle {
    Aurora,
    Astra,
    Constellation,
    Waves,
    Grid,
    Terrain,
    Solstice,
    Planets,
    City,
    Fold,
    Static,
    Image,
}

impl WallpaperStyle {
    pub const ALL: [WallpaperStyle; 12] = [
        WallpaperStyle::Aurora,
        WallpaperStyle::Astra,
        WallpaperStyle::Constellation,
        WallpaperStyle::Waves,
        WallpaperStyle::Grid,
        WallpaperStyle::Terrain,
        WallpaperStyle::Solstice,
        WallpaperStyle::Planets,
        WallpaperStyle::City,
        WallpaperStyle::Fold,
        WallpaperStyle::Static,
        WallpaperStyle::Image,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WallpaperStyle::Aurora => "Aurora",
            WallpaperStyle::Astra => "Astra",
            WallpaperStyle::Constellation => "Constelación",
            WallpaperStyle::Waves => "Mareas",
            WallpaperStyle::Grid => "Retícula",
            WallpaperStyle::Terrain => "Relieve",
            WallpaperStyle::Solstice => "Solsticio",
            WallpaperStyle::Planets => "Planetario",
            WallpaperStyle::City => "Ciudad",
            WallpaperStyle::Fold => "Pliegue",
            WallpaperStyle::Static => "Estático",
            WallpaperStyle::Image => "Imagen",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            WallpaperStyle::Aurora => "aurora",
            WallpaperStyle::Astra => "astra",
            WallpaperStyle::Constellation => "constellation",
            WallpaperStyle::Waves => "waves",
            WallpaperStyle::Grid => "grid",
            WallpaperStyle::Terrain => "terrain",
            WallpaperStyle::Solstice => "solstice",
            WallpaperStyle::Planets => "planets",
            WallpaperStyle::City => "city",
            WallpaperStyle::Fold => "fold",
            WallpaperStyle::Static => "static",
            WallpaperStyle::Image => "image",
        }
    }

    /// Qué se ve en él, para quien lo elige.
    pub fn about(self) -> &'static str {
        match self {
            WallpaperStyle::Aurora => "Tres luces que derivan despacio.",
            WallpaperStyle::Astra => "Un cielo de estrellas y órbitas. El arco interior sigue el avance de tus agentes y se vuelve ámbar si te necesitan.",
            WallpaperStyle::Constellation => "Puntos que se unen al pasar cerca.",
            WallpaperStyle::Waves => "Olas lentas, una detrás de otra.",
            WallpaperStyle::Grid => "Una trama de puntos que ondula.",
            WallpaperStyle::Terrain => "Un paisaje de facetas que se recorre sin prisa.",
            WallpaperStyle::Solstice => "Un reloj de sol con la hora de verdad: la piedra encendida es la hora, con las doce al fondo, y el aro cuenta los minutos.",
            WallpaperStyle::Planets => "Un cuerpo por cada categoría de aplicaciones: crece la que más usas hoy y brilla la que tienes abierta.",
            WallpaperStyle::City => "Cuanto más trabaja el equipo, más ventanas encendidas. Un faro blanco es un agente trabajando; uno ámbar, un agente que te necesita.",
            WallpaperStyle::Fold => "Una hoja plegada que respira bajo una luz rasante.",
            WallpaperStyle::Static => "Un horizonte quieto: lo que menos gasta.",
            WallpaperStyle::Image => "Una imagen tuya.",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.id() == id.trim().to_lowercase())
    }

    /// Los que había cuando un fondo desconocido hacía ilegible la configuración entera.
    fn known_since_the_start(self) -> bool {
        use WallpaperStyle::*;
        matches!(self, Aurora | Constellation | Waves | Grid | Terrain | Static | Image)
    }
}

/// El fondo se guarda de forma que una versión anterior pueda leerlo: en `wallpaper`, siempre uno
/// que ya conocía, y el de verdad, si es más nuevo, al lado, en `wallpaper_new`.
mod wallpaper_format {
    use super::WallpaperStyle;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize, Default)]
    #[serde(default)]
    struct Stored {
        wallpaper: serde_json::Value,
        // El viejo ajuste se consume al leer. Al cambiar de fondo no vuelve a aparecer.
        #[serde(skip_serializing)]
        agent_orbits: bool,
        #[serde(skip_serializing_if = "serde_json::Value::is_null")]
        wallpaper_new: serde_json::Value,
    }

    /// Lo que ve en su lugar una versión que no conoce el nuevo.
    const STAND_IN: WallpaperStyle = WallpaperStyle::Terrain;

    pub fn serialize<S: Serializer>(style: &WallpaperStyle, to: S) -> Result<S::Ok, S::Error> {
        let old = style.known_since_the_start();
        let wallpaper = if old { *style } else { STAND_IN };
        Stored { agent_orbits: false, wallpaper: wallpaper.id().into(), wallpaper_new: if old { Default::default() } else { style.id().into() } }.serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<WallpaperStyle, D::Error> {
        let stored = Stored::deserialize(from)?;
        if stored.agent_orbits {
            return Ok(WallpaperStyle::Astra);
        }
        let read = |v: &serde_json::Value| v.as_str().and_then(WallpaperStyle::from_id);
        let base = read(&stored.wallpaper);
        // Si alguien ha cambiado después `wallpaper` a mano, manda eso.
        let new = read(&stored.wallpaper_new).filter(|_| base == Some(STAND_IN));
        Ok(new.or(base).unwrap_or(super::DesktopConfig::default().wallpaper))
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Accent {
    Lumen,
    Amber,
    Violet,
    Coral,
    Ice,
}

impl Accent {
    pub const ALL: [Accent; 5] = [Accent::Lumen, Accent::Amber, Accent::Violet, Accent::Coral, Accent::Ice];

    pub fn label(self) -> &'static str {
        match self {
            Accent::Lumen => "Menta",
            Accent::Amber => "Oro",
            Accent::Violet => "Violeta",
            Accent::Coral => "Rosa",
            Accent::Ice => "Hielo",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Accent::Lumen => "lumen",
            Accent::Amber => "amber",
            Accent::Violet => "violet",
            Accent::Coral => "coral",
            Accent::Ice => "ice",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.id() == id.trim().to_lowercase())
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Accent::Lumen => [0x6E, 0xE7, 0xD0],
            Accent::Amber => [0xF2, 0xD4, 0x6B],
            Accent::Violet => [0xA7, 0x8B, 0xFA],
            Accent::Coral => [0xFF, 0x8F, 0xB8],
            Accent::Ice => [0x8E, 0xC5, 0xFF],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct BarConfig {
    /// Dock recortado y cápsula de actividad. Las instalaciones existentes conservan su barra.
    pub dock: bool,
    pub discord_controls: bool,
    pub island_enabled: bool,
    pub island_media: bool,
    pub island_position: IslandPosition,
    pub frost: u8,
    pub tint: Option<[u8; 3]>,
    pub enabled: bool,
    pub position: BarPosition,
    /// Alto en puntos lógicos (se escala con el DPI).
    pub height: f32,
    /// Oculta la barra de tareas de Windows mientras LightDesktop está abierto.
    pub hide_native_taskbar: bool,
    pub show_metrics: bool,
    /// Título y pausa de lo que suena, si queda sitio.
    pub show_media: bool,
    /// Con Explorer debajo, el reloj abre el panel propio y no el de Windows.
    pub own_panel: bool,
    /// Una barra en cada monitor (si no, solo en el principal).
    pub all_monitors: bool,
    /// Con varias barras, cada una enseña solo las ventanas de su monitor.
    pub windows_per_monitor: bool,
    /// Qué se hace con las ventanas de una misma aplicación.
    pub same_app: SameApp,
    /// Bandeja del sistema propia: los iconos de segundo plano se dibujan en la barra.
    /// Experimental; solo actúa si además se oculta la barra de Windows.
    pub tray: bool,
    /// Qué hace la barra cuando la aplicación activa ocupa toda la pantalla.
    pub on_fullscreen: FullscreenBar,
    /// Con `Reveal`: milisegundos que el ratón tiene que quedarse en el borde para que aparezca.
    pub reveal_delay_ms: u32,
    /// Ajuste anterior (un sí/no); solo se lee para traducirlo a `on_fullscreen`.
    #[serde(skip_serializing)]
    always_on_top: Option<bool>,
}

/// Los botones de las ventanas de una misma aplicación van siempre juntos; esto es cuándo se
/// funden en uno solo.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum SameApp {
    /// Cuando no caben todos con su título.
    WhenFull,
    Always,
    Never,
}

/// Comportamiento de la barra frente a juegos, vídeos y demás aplicaciones a pantalla completa.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum FullscreenBar {
    /// Se aparta y no vuelve hasta que la aplicación deja la pantalla completa.
    Yield,
    /// Se esconde y aparece al llevar el ratón al borde de la pantalla donde está la barra.
    Reveal,
    /// Se queda encima, tapando esa franja de la aplicación.
    OnTop,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self { dock: false, discord_controls: false, island_enabled: true, island_media: true, island_position: IslandPosition::Center, frost: 86, tint: None, enabled: true, position: BarPosition::Top, height: 44.0, hide_native_taskbar: true, show_metrics: true, show_media: true, own_panel: false, all_monitors: true, windows_per_monitor: true, same_app: SameApp::WhenFull, tray: false, on_fullscreen: FullscreenBar::Reveal, reveal_delay_ms: 250, always_on_top: None }
    }
}

/// Aspecto general de la interfaz (independiente del color de acento y del fondo).
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum UiStyle {
    /// El original: oscuro, plano y sobrio.
    Lumen,
    /// Paneles de vidrio translúcido con brillo, al estilo Aero.
    Glass,
    /// Gris neutro, opaco y de esquinas rectas.
    Graphite,
}

impl UiStyle {
    pub const ALL: [UiStyle; 3] = [UiStyle::Lumen, UiStyle::Glass, UiStyle::Graphite];

    pub fn label(self) -> &'static str {
        match self {
            UiStyle::Lumen => "Lumen",
            UiStyle::Glass => "Cristal",
            UiStyle::Graphite => "Grafito",
        }
    }
}

/// Qué hace la medición del equipo mientras hay un juego en primer plano.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum GameMode {
    /// Nada: se mide igual que siempre.
    Off,
    /// Se mide de tarde en tarde (`game_interval_secs`).
    Slow,
    /// No se mide hasta que el juego deja de estar delante.
    Pause,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct PerformanceConfig {
    /// Para equipos modestos: manda sobre otros ajustes sin tocarlos (ver `Config::effective`).
    pub low_end: bool,
    pub game_mode: GameMode,
    /// Segundos entre muestras con `GameMode::Slow`.
    pub game_interval_secs: u32,
    /// Muestra el uso de la GPU junto a CPU y RAM.
    pub gpu: bool,
    /// Con un juego delante, los programas de fondo ceden (ver `eco`).
    pub brake_background: bool,
}

impl Default for PerformanceConfig {
    fn default() -> Self {
        Self { low_end: false, game_mode: GameMode::Slow, game_interval_secs: 10, gpu: true, brake_background: false }
    }
}

/// Qué hacer cuando se publica una versión nueva de LightDesktop.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateMode {
    /// No se consulta nada.
    Off,
    /// Se avisa, y se instala cuando lo pidas.
    Notify,
    /// Se descarga e instala sola; entra en uso al reiniciar LightDesktop.
    Auto,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct UpdateConfig {
    pub mode: UpdateMode,
    /// Horas entre comprobaciones.
    pub check_hours: u32,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self { mode: UpdateMode::Auto, check_hours: 6 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct WidgetToggles {
    pub clock: bool,
    pub system: bool,
    pub storage: bool,
    pub health: bool,
    pub agents: bool,
    pub usage: bool,
    /// Lo que suena. Solo ocupa sitio mientras hay algo.
    pub media: bool,
}

impl Default for WidgetToggles {
    fn default() -> Self {
        Self { clock: true, system: true, storage: true, health: true, agents: true, usage: true, media: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct DesktopConfig {
    pub music_light: bool,
    pub orbit_seed: u32,
    pub orbit_count: u8,
    pub enabled: bool,
    #[serde(flatten, with = "wallpaper_format")]
    pub wallpaper: WallpaperStyle,
    pub image_path: String,
    /// Fotogramas por segundo del fondo animado.
    pub fps: u32,
    /// Detiene la animación cuando una ventana maximizada tapa el escritorio.
    pub pause_when_covered: bool,
    /// Detiene la animación con batería (sin cargador).
    pub pause_on_battery: bool,
    /// El fondo reacciona a la carga del equipo y a la actividad de los agentes.
    pub reactive: bool,
    pub show_icons: bool,
    /// Con los iconos: la Papelera y Este equipo.
    pub show_bin: bool,
    pub show_this_pc: bool,
    pub widgets: WidgetToggles,
    /// Fondo dinámico en todos los monitores (si no, solo en el de los widgets).
    pub all_monitors: bool,
    /// Monitor que lleva los iconos y los widgets (0 = principal).
    pub content_monitor: usize,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            music_light: true,
            orbit_seed: 47,
            orbit_count: 5,
            wallpaper: WallpaperStyle::Aurora,
            image_path: String::new(),
            fps: 30,
            pause_when_covered: true,
            pause_on_battery: true,
            reactive: true,
            show_icons: true,
            show_bin: true,
            show_this_pc: false,
            widgets: WidgetToggles::default(),
            all_monitors: true,
            content_monitor: 0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct McpConfig {
    pub enabled: bool,
    pub port: u16,
    /// Si no está vacío, las peticiones deben traer `Authorization: Bearer <token>`.
    pub token: String,
    /// Permite que los clientes MCP abran aplicaciones del catálogo.
    pub allow_launch: bool,
    /// Muestra un fragmento del prompt de Claude Code en el widget de agentes.
    pub show_prompts: bool,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self { enabled: true, port: 47821, token: String::new(), allow_launch: false, show_prompts: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct AppsConfig {
    /// id de app -> id de categoría elegida a mano.
    pub overrides: BTreeMap<String, String>,
    pub hidden: BTreeSet<String>,
    pub favorites: Vec<String>,
    /// Apps fijadas en la barra.
    pub pinned: Vec<String>,
    pub launches: BTreeMap<String, u32>,
    pub recent: Vec<String>,
}

/// Lo que LightDesktop hace solo cuando es el shell de Windows.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ShellConfig {
    /// Lanzar al iniciar sesión los programas apuntados para arrancar con Windows.
    pub startup_apps: bool,
    /// La tecla Windows y sus combinaciones (Win+R, Win+E, Win+D…).
    pub win_keys: bool,
    /// El programa que abre las carpetas (ruta del .exe). Vacío: el Explorador de archivos.
    pub file_manager: String,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self { startup_apps: true, win_keys: true, file_manager: String::new() }
    }
}

/// Teclado y portapapeles.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct KeyboardConfig {
    /// Atajos apagados uno a uno (los `id` de `platform::shortcuts`).
    pub off: BTreeSet<String>,
    /// Con Explorer debajo: la tecla Windows sola abre el Director en vez del menú Inicio.
    pub win_opens_director: bool,
    /// Con Explorer debajo: el idioma del teclado en la barra. Como shell sale siempre.
    pub language_in_bar: bool,
    /// Como shell: Win+V recuerda lo que se copia.
    pub clipboard_history: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub first_run_done: bool,
    /// Las últimas novedades de las que se ha avisado (ver `news`).
    pub news_seen: String,
    pub autostart: bool,
    pub accent: Accent,
    pub style: UiStyle,
    /// Sólidos que giran y piezas que se inclinan. Sin él, todo se ve igual pero quieto.
    pub motion: bool,
    pub performance: PerformanceConfig,
    pub bar: BarConfig,
    pub desktop: DesktopConfig,
    pub mcp: McpConfig,
    pub apps: AppsConfig,
    pub shell: ShellConfig,
    pub keyboard: KeyboardConfig,
    pub update: UpdateConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            first_run_done: false,
            news_seen: String::new(),
            autostart: false,
            accent: Accent::Lumen,
            style: UiStyle::Lumen,
            motion: true,
            performance: PerformanceConfig::default(),
            bar: BarConfig::default(),
            desktop: DesktopConfig::default(),
            mcp: McpConfig::default(),
            apps: AppsConfig::default(),
            shell: ShellConfig::default(),
            keyboard: KeyboardConfig::default(),
            update: UpdateConfig::default(),
        }
    }
}

impl Config {
    /// La configuración después de pasar por Ajustes: manda todo lo editado salvo lo que esa
    /// pantalla no enseña. Se parte de lo editado y no al revés para que un ajuste nuevo se
    /// guarde aunque nadie se acuerde de apuntarlo aquí (el estilo estuvo así sin guardarse).
    pub fn with_settings(&self, edit: &Config) -> Config {
        Config {
            first_run_done: self.first_run_done,
            news_seen: self.news_seen.clone(),
            // Pueden haber cambiado por MCP o por un lanzamiento mientras tanto.
            apps: self.apps.clone(),
            ..edit.clone()
        }
    }

    /// La configuración que se aplica de verdad. Con LowEnd encendido se simplifica aquí, y solo
    /// aquí: lo que eligió el usuario sigue guardado tal cual y vuelve al apagarlo. Lo que dibuja
    /// lee esta; lo que guarda (Ajustes), la original.
    pub fn effective(&self) -> Config {
        let mut cfg = self.clone();
        if cfg.bar.dock {
            cfg.bar.height = cfg.bar.height.max(if cfg.performance.low_end { 64.0 } else { 82.0 });
            cfg.bar.position = BarPosition::Bottom;
        }
        if !cfg.performance.low_end {
            return cfg;
        }
        cfg.motion = false;
        if cfg.style == UiStyle::Glass {
            cfg.style = UiStyle::Lumen;
        }
        if cfg.desktop.wallpaper != WallpaperStyle::Astra {
            cfg.desktop.wallpaper = WallpaperStyle::Static;
        }
        cfg.desktop.music_light = false;
        cfg.desktop.reactive = false;
        // Uno vive de medir a cada segundo y el otro, de una consulta larga a Windows.
        cfg.desktop.widgets.system = false;
        cfg.desktop.widgets.health = false;
        cfg.performance.gpu = false;
        cfg.performance.game_mode = GameMode::Pause;
        // Quien deja la barra encima lo sigue teniendo; lo que se ahorra es vigilar el ratón
        // mientras se juega (y que la barra salga al mover la cámara contra el borde).
        if cfg.bar.on_fullscreen == FullscreenBar::Reveal {
            cfg.bar.on_fullscreen = FullscreenBar::Yield;
        }
        cfg
    }

    pub fn same_as(&self, other: &Config) -> bool {
        serde_json::to_value(self).ok() == serde_json::to_value(other).ok()
    }

    pub fn path() -> PathBuf {
        data_dir().join("config.json")
    }

    /// Solo para mirarla (`hook`, `mcp`): si algo está mal, lo arregla el programa, no esto.
    pub fn peek() -> Self {
        Self::read(&Self::path()).ok().or_else(|| Self::salvage(&std::fs::read(Self::path()).ok()?)).unwrap_or_default()
    }

    fn read(path: &Path) -> std::io::Result<Self> {
        let mut cfg: Config = serde_json::from_slice(&std::fs::read(path)?).map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        cfg.sanitize();
        Ok(cfg)
    }

    pub fn load() -> Self {
        Self::load_from(&data_dir())
    }

    /// Si no se entiende, se aparta para que se pueda recuperar y vale la última que se entendió.
    fn load_from(dir: &Path) -> Self {
        use std::io::ErrorKind;
        let (path, last_good) = (dir.join("config.json"), dir.join("config.bak.json"));
        // Otro programa (un antivirus, una copia de seguridad) puede tenerla cogida un momento.
        let read = (0..5).find_map(|turn| match Self::read(&path) {
            Err(err) if turn < 4 && !matches!(err.kind(), ErrorKind::NotFound | ErrorKind::InvalidData) => {
                std::thread::sleep(std::time::Duration::from_millis(150));
                None
            }
            done => Some(done),
        });
        match read {
            Some(Ok(cfg)) => {
                if let Some(bytes) = std::fs::read(&path).ok().filter(|bytes| std::fs::read(&last_good).map_or(true, |old| old != *bytes)) {
                    let _ = write_durable(&last_good, &bytes);
                }
                cfg
            }
            // Sin fichero es la primera vez, o lo han borrado para empezar de cero.
            Some(Err(err)) if err.kind() == ErrorKind::NotFound => Config::default(),
            // Está, pero no se deja leer: se queda como está.
            Some(Err(err)) if err.kind() != ErrorKind::InvalidData => Self::read(&last_good).unwrap_or_default(),
            _ => {
                eprintln!("config.json no se entiende entero; se conserva lo que sí");
                let cfg = std::fs::read(&path).ok().and_then(|bytes| Self::salvage(&bytes)).or_else(|| Self::read(&last_good).ok());
                let _ = std::fs::rename(&path, dir.join("config.broken.json"));
                let Some(cfg) = cfg else { return Config::default() };
                let _ = serde_json::to_vec_pretty(&cfg).map(|bytes| write_durable(&path, &bytes));
                cfg
            }
        }
    }

    /// Lo que se entienda de un fichero con algún valor que esta versión no conoce (de una más
    /// nueva, o mal escrito a mano): cada ajuste por separado, y el que no vale se queda de fábrica.
    /// Nada, si ni siquiera es JSON.
    fn salvage(bytes: &[u8]) -> Option<Config> {
        use serde_json::Value;
        let mut best = serde_json::to_value(Config::default()).unwrap_or_default();
        let Ok(Value::Object(sections)) = serde_json::from_slice::<Value>(bytes) else { return None };
        let mut keep = |section: &str, key: Option<&str>, value: Value| {
            let mut next = best.clone();
            match key {
                Some(key) if next[section].is_object() => next[section][key] = value,
                Some(_) => return,
                None => next[section] = value,
            }
            if Config::deserialize(&next).is_ok() {
                best = next;
            }
        };
        for (section, value) in sections {
            match value {
                Value::Object(fields) => fields.into_iter().for_each(|(key, value)| keep(&section, Some(&key), value)),
                value => keep(&section, None, value),
            }
        }
        let mut cfg: Config = serde_json::from_value(best).ok()?;
        cfg.sanitize();
        Some(cfg)
    }

    pub fn save(&self) {
        match serde_json::to_vec_pretty(self) {
            Ok(bytes) => {
                if let Err(err) = write_durable(&Self::path(), &bytes) {
                    eprintln!("no se pudo guardar config.json: {err}");
                }
            }
            Err(err) => eprintln!("no se pudo serializar la configuración: {err}"),
        }
    }

    pub fn sanitize(&mut self) {
        self.bar.frost = self.bar.frost.clamp(72, 98);
        self.desktop.orbit_count = self.desktop.orbit_count.clamp(2, 10);
        self.bar.height = self.bar.height.clamp(32.0, 72.0);
        self.bar.reveal_delay_ms = self.bar.reveal_delay_ms.min(2000);
        // Quien desmarcó el antiguo "siempre encima" pidió que la barra se apartara.
        if self.bar.always_on_top.take() == Some(false) {
            self.bar.on_fullscreen = FullscreenBar::Yield;
        }
        self.desktop.fps = self.desktop.fps.clamp(5, 60);
        self.performance.game_interval_secs = self.performance.game_interval_secs.clamp(2, 120);
        self.update.check_hours = self.update.check_hours.clamp(1, 168);
        if self.mcp.port < 1024 {
            self.mcp.port = McpConfig::default().port;
        }
    }

    /// Registra un lanzamiento: contador + lista de recientes (máx. 12, sin repetidos).
    pub fn note_launch(&mut self, app_id: &str) {
        *self.apps.launches.entry(app_id.to_string()).or_insert(0) += 1;
        self.apps.recent.retain(|id| id != app_id);
        self.apps.recent.insert(0, app_id.to_string());
        self.apps.recent.truncate(12);
    }

    pub fn toggle_in(list: &mut Vec<String>, id: &str) {
        if let Some(pos) = list.iter().position(|x| x == id) {
            list.remove(pos);
        } else {
            list.push(id.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn saving_waits_for_whoever_is_reading_the_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = std::env::temp_dir().join(format!("ld-leyendo-{}.json", std::process::id()));
        write_atomic(&path, b"uno").unwrap();
        // Como lo abren muchos programas: dejan leer y escribir, pero no sustituirlo.
        let reader = std::fs::OpenOptions::new().read(true).share_mode(3).open(&path).unwrap();
        let other = path.with_extension("otro");
        std::fs::write(&other, b"dos").unwrap();
        assert!(std::fs::rename(&other, &path).is_err(), "si Windows ya lo dejara, sobraría insistir");
        let _ = std::fs::remove_file(&other);
        let done = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(40));
            drop(reader);
        });
        write_atomic(&path, b"dos").unwrap();
        done.join().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"dos");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_damaged_file_gives_way_to_the_last_good_one() {
        let dir = std::env::temp_dir().join(format!("ld-config-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        assert!(!Config::load_from(&dir).first_run_done, "sin nada, la de fábrica");
        std::fs::write(&path, r#"{"first_run_done":true,"bar":{"height":50.0}}"#).unwrap();
        assert_eq!(Config::load_from(&dir).bar.height, 50.0);
        // Vacía, a medias o llena de ceros, como la deja un corte de luz.
        for broken in [&b""[..], &br#"{"first_run_done":tr"#[..], &[0u8; 64][..]] {
            std::fs::write(&path, broken).unwrap();
            let cfg = Config::load_from(&dir);
            assert!(cfg.first_run_done && cfg.bar.height == 50.0);
            assert_eq!(std::fs::read(dir.join("config.broken.json")).unwrap(), broken);
            assert_eq!(Config::load_from(&dir).bar.height, 50.0, "queda arreglada");
        }
        // Borrada a propósito: se empieza de cero.
        std::fs::remove_file(&path).unwrap();
        assert!(!Config::load_from(&dir).first_run_done);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn many_at_once_never_leave_it_half_written() {
        let dir = std::env::temp_dir().join(format!("ld-config-many-{}", std::process::id()));
        let path = dir.join("config.json");
        std::thread::scope(|scope| {
            for n in 0..6usize {
                let path = &path;
                scope.spawn(move || {
                    for _ in 0..30 {
                        let _ = write_atomic(path, format!("[{}1]", "1,".repeat(n * 4000)).as_bytes());
                        if let Ok(text) = std::fs::read(path) {
                            assert!(serde_json::from_slice::<Vec<u8>>(&text).is_ok());
                        }
                    }
                });
            }
        });
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn defaults_roundtrip() {
        let cfg = Config::default();
        let json = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.bar.position, BarPosition::Top);
        assert_eq!(back.mcp.port, 47821);
    }

    #[test]
    fn partial_config_fills_defaults() {
        let cfg: Config = serde_json::from_str(r#"{"bar":{"position":"bottom"}}"#).unwrap();
        assert_eq!(cfg.bar.position, BarPosition::Bottom);
        assert!(cfg.bar.enabled);
        assert!(cfg.desktop.widgets.clock && cfg.desktop.widgets.media);
        assert!(cfg.bar.show_media && !cfg.bar.own_panel);
        assert_eq!(cfg.bar.same_app, SameApp::WhenFull);
        assert_eq!(cfg.keyboard, KeyboardConfig::default());
        assert!(!cfg.keyboard.clipboard_history && !cfg.keyboard.win_opens_director, "apagados de serie");
    }

    #[test]
    fn fullscreen_bar_defaults_and_legacy_switch() {
        let cfg: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg.bar.on_fullscreen, FullscreenBar::Reveal);
        let mut old: Config = serde_json::from_str(r#"{"bar":{"always_on_top":false}}"#).unwrap();
        old.sanitize();
        assert_eq!(old.bar.on_fullscreen, FullscreenBar::Yield);
        let mut kept: Config = serde_json::from_str(r#"{"bar":{"always_on_top":true,"on_fullscreen":"on_top"}}"#).unwrap();
        kept.sanitize();
        assert_eq!(kept.bar.on_fullscreen, FullscreenBar::OnTop);
        assert!(!serde_json::to_string(&kept).unwrap().contains("always_on_top"));
    }

    #[test]
    fn low_end_rules_without_losing_anything() {
        let mut cfg = Config { style: UiStyle::Glass, ..Default::default() };
        cfg.desktop.wallpaper = WallpaperStyle::Terrain;
        assert!(cfg.effective().same_as(&cfg), "apagado no cambia nada");
        cfg.performance.low_end = true;
        let now = cfg.effective();
        assert_eq!((now.style, now.desktop.wallpaper, now.motion, now.performance.gpu), (UiStyle::Lumen, WallpaperStyle::Static, false, false));
        assert_eq!(now.bar.on_fullscreen, FullscreenBar::Yield);
        assert!(!now.desktop.widgets.system && now.desktop.widgets.clock);
        // Lo elegido sigue en su sitio, también después de guardarlo y leerlo.
        let mut back: Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        back.performance.low_end = false;
        assert_eq!((back.style, back.desktop.wallpaper, back.motion), (UiStyle::Glass, WallpaperStyle::Terrain, true));
        // Con la barra siempre encima no se discute.
        cfg.bar.on_fullscreen = FullscreenBar::OnTop;
        assert_eq!(cfg.effective().bar.on_fullscreen, FullscreenBar::OnTop);
        assert!(!serde_json::from_str::<Config>(r#"{"performance":{"gpu":false}}"#).unwrap().performance.low_end);
    }

    #[test]
    fn legacy_orbits_migrate_once_and_do_not_cover_other_wallpapers() {
        let mut cfg: Config = serde_json::from_str(r#"{"desktop":{"wallpaper":"aurora","agent_orbits":true,"orbit_seed":13}}"#).unwrap();
        assert_eq!(cfg.desktop.wallpaper, WallpaperStyle::Astra);
        assert_eq!(cfg.desktop.orbit_seed, 13);
        assert!(cfg.desktop.music_light && cfg.bar.island_enabled && cfg.bar.island_media);
        assert_eq!(cfg.bar.island_position, IslandPosition::Center);
        cfg.bar.dock = true;
        assert_eq!(cfg.effective().bar.height, 82.0);
        cfg.performance.low_end = true;
        let low = cfg.effective();
        assert_eq!(low.bar.height, 64.0);
        assert!(!low.motion && !low.desktop.music_light);
        assert_eq!(low.desktop.wallpaper, WallpaperStyle::Astra);
        cfg.desktop.wallpaper = WallpaperStyle::Waves;
        let json = serde_json::to_value(cfg).unwrap();
        assert!(json["desktop"].get("agent_orbits").is_none());
        assert_eq!(serde_json::from_value::<Config>(json).unwrap().desktop.wallpaper, WallpaperStyle::Waves);
    }

    #[test]
    fn a_new_wallpaper_survives_an_older_version() {
        for style in WallpaperStyle::ALL {
            let mut cfg = Config::default();
            cfg.desktop.wallpaper = style;
            let json = serde_json::to_value(&cfg).unwrap();
            let back: Config = serde_json::from_value(json.clone()).unwrap();
            assert_eq!(back.desktop.wallpaper, style);
            // Lo que lee una versión anterior es siempre un fondo que conocía.
            let seen = WallpaperStyle::from_id(json["desktop"]["wallpaper"].as_str().unwrap()).unwrap();
            assert!(seen.known_since_the_start());
            assert_eq!(json["desktop"].get("wallpaper_new").is_some(), seen != style);
        }
        let read = |desktop: &str| serde_json::from_str::<Config>(&format!(r#"{{"desktop":{desktop}}}"#)).unwrap().desktop;
        assert_eq!(read(r#"{"wallpaper":"waves"}"#).wallpaper, WallpaperStyle::Waves);
        assert_eq!(read(r#"{"wallpaper":"city"}"#).wallpaper, WallpaperStyle::City);
        assert_eq!(read(r#"{"wallpaper":"waves","wallpaper_new":"city"}"#).wallpaper, WallpaperStyle::Waves);
        // Uno que todavía no existe no se lleva por delante lo demás.
        let later = read(r#"{"wallpaper":"terrain","wallpaper_new":"del futuro","fps":24}"#);
        assert_eq!((later.wallpaper, later.fps), (WallpaperStyle::Terrain, 24));
        assert_eq!(read(r#"{"wallpaper":"del futuro","fps":24}"#).wallpaper, WallpaperStyle::Aurora);
    }

    #[test]
    fn an_unknown_value_only_loses_itself() {
        let text = r#"{"accent":"turquesa","style":"glass","bar":{"position":"bottom","same_app":"de otra manera","always_on_top":false},"apps":{"favorites":["a"]},"otra":{"cosa":1}}"#;
        assert!(serde_json::from_str::<Config>(text).is_err());
        let cfg = Config::salvage(text.as_bytes()).unwrap();
        assert_eq!((cfg.accent, cfg.style), (Accent::Lumen, UiStyle::Glass));
        assert_eq!((cfg.bar.position, cfg.bar.same_app, cfg.bar.on_fullscreen), (BarPosition::Bottom, SameApp::WhenFull, FullscreenBar::Yield));
        assert_eq!(cfg.apps.favorites, ["a"]);
        assert!(Config::salvage(b"{ roto").is_none());
        // Lo que se salva queda escrito: al siguiente arranque sigue ahí, y sin lo desconocido.
        let dir = std::env::temp_dir().join(format!("ld-config-salvage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.json"), text).unwrap();
        for _ in 0..2 {
            assert_eq!(Config::load_from(&dir).style, UiStyle::Glass);
        }
        assert_eq!(std::fs::read(dir.join("config.broken.json")).unwrap(), text.as_bytes());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn launches_keep_recent_unique() {
        let mut cfg = Config::default();
        cfg.note_launch("a");
        cfg.note_launch("b");
        cfg.note_launch("a");
        assert_eq!(cfg.apps.recent, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(cfg.apps.launches["a"], 2);
    }

    #[test]
    fn sanitize_clamps() {
        let mut cfg = Config::default();
        cfg.bar.height = 500.0;
        cfg.desktop.fps = 0;
        cfg.mcp.port = 80;
        cfg.sanitize();
        assert_eq!(cfg.bar.height, 72.0);
        assert_eq!(cfg.desktop.fps, 5);
        assert_eq!(cfg.mcp.port, 47821);
    }
}
