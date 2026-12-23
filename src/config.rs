//! Configuración persistente (JSON en %APPDATA%\LightDesktop\config.json).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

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

/// Escritura atómica: fichero temporal + rename, para no corromper nada si se corta la luz.
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum BarPosition {
    Top,
    Bottom,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperStyle {
    Aurora,
    Constellation,
    Waves,
    Grid,
    Terrain,
    Static,
    Image,
}

impl WallpaperStyle {
    pub const ALL: [WallpaperStyle; 7] = [
        WallpaperStyle::Aurora,
        WallpaperStyle::Constellation,
        WallpaperStyle::Waves,
        WallpaperStyle::Grid,
        WallpaperStyle::Terrain,
        WallpaperStyle::Static,
        WallpaperStyle::Image,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WallpaperStyle::Aurora => "Aurora",
            WallpaperStyle::Constellation => "Constelación",
            WallpaperStyle::Waves => "Mareas",
            WallpaperStyle::Grid => "Retícula",
            WallpaperStyle::Terrain => "Relieve",
            WallpaperStyle::Static => "Estático",
            WallpaperStyle::Image => "Imagen",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            WallpaperStyle::Aurora => "aurora",
            WallpaperStyle::Constellation => "constellation",
            WallpaperStyle::Waves => "waves",
            WallpaperStyle::Grid => "grid",
            WallpaperStyle::Terrain => "terrain",
            WallpaperStyle::Static => "static",
            WallpaperStyle::Image => "image",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.id() == id.trim().to_lowercase())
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
    pub enabled: bool,
    pub position: BarPosition,
    /// Alto en puntos lógicos (se escala con el DPI).
    pub height: f32,
    /// Oculta la barra de tareas de Windows mientras LightDesktop está abierto.
    pub hide_native_taskbar: bool,
    pub show_metrics: bool,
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
        Self { enabled: true, position: BarPosition::Top, height: 44.0, hide_native_taskbar: true, show_metrics: true, all_monitors: true, windows_per_monitor: true, same_app: SameApp::WhenFull, tray: false, on_fullscreen: FullscreenBar::Reveal, reveal_delay_ms: 250, always_on_top: None }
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
}

impl Default for PerformanceConfig {
    fn default() -> Self {
        Self { low_end: false, game_mode: GameMode::Slow, game_interval_secs: 10, gpu: true }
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
}

impl Default for WidgetToggles {
    fn default() -> Self {
        Self { clock: true, system: true, storage: true, health: true, agents: true, usage: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct DesktopConfig {
    pub enabled: bool,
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
            wallpaper: WallpaperStyle::Aurora,
            image_path: String::new(),
            fps: 30,
            pause_when_covered: true,
            pause_on_battery: true,
            reactive: true,
            show_icons: true,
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
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self { startup_apps: true, win_keys: true }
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
        if !cfg.performance.low_end {
            return cfg;
        }
        cfg.motion = false;
        if cfg.style == UiStyle::Glass {
            cfg.style = UiStyle::Lumen;
        }
        cfg.desktop.wallpaper = WallpaperStyle::Static;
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

    pub fn load() -> Self {
        match std::fs::read(Self::path()) {
            Ok(bytes) => match serde_json::from_slice::<Config>(&bytes) {
                Ok(mut cfg) => {
                    cfg.sanitize();
                    cfg
                }
                Err(err) => {
                    // No pisamos un fichero que no entendemos: lo apartamos para que se pueda recuperar.
                    eprintln!("config.json ilegible ({err}); se usa la configuración por defecto");
                    let _ = std::fs::rename(Self::path(), data_dir().join("config.broken.json"));
                    Config::default()
                }
            },
            Err(_) => Config::default(),
        }
    }

    pub fn save(&self) {
        match serde_json::to_vec_pretty(self) {
            Ok(bytes) => {
                if let Err(err) = write_atomic(&Self::path(), &bytes) {
                    eprintln!("no se pudo guardar config.json: {err}");
                }
            }
            Err(err) => eprintln!("no se pudo serializar la configuración: {err}"),
        }
    }

    pub fn sanitize(&mut self) {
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
        assert!(cfg.desktop.widgets.clock);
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
