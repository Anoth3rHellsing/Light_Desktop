//! Todo lo que toca el sistema operativo. `windows.rs` es la implementación real;
//! `stub.rs` permite compilar y previsualizar la interfaz en otros sistemas.

pub const BAR_TITLE: &str = "LightDesktop Bar";
pub const DESKTOP_TITLE: &str = "LightDesktop Desktop";
pub const LAUNCHER_TITLE: &str = "LightDesktop Director";
pub const SWITCHER_TITLE: &str = "LightDesktop Ventanas";
pub const PEEK_TITLE: &str = "LightDesktop Miniatura";
pub const TOASTS_TITLE: &str = "LightDesktop Avisos";
pub const PANEL_TITLE: &str = "LightDesktop Panel";
pub const MENU_TITLE: &str = "LightDesktop Menú";
pub const CLIPBOARD_TITLE: &str = "LightDesktop Portapapeles";

/// En Windows la capa de escritorio ocupa toda la pantalla y la barra va encima;
/// en la vista previa (sin gestor de ventanas) se coloca al lado para que no la tape.
pub const DESKTOP_UNDER_BAR: bool = cfg!(windows);

/// En qué capa se coloca la barra de un monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarLayer {
    /// Siempre encima, como cualquier barra de tareas.
    Top,
    /// Siempre encima y, si algo a pantalla completa la tapa, vuelve arriba.
    Insist,
    /// Detrás de la aplicación a pantalla completa.
    Bottom,
    /// Detrás de la aplicación a pantalla completa hasta que el ratón toca el borde.
    Reveal,
}

/// Icono en RGBA con alfa premultiplicado.
pub struct IconImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Cómo está una unidad al mirarla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveState {
    /// De red o de mentira: no es cosa nuestra.
    Ignored,
    /// Sin nada dentro, o que aún no contesta.
    Empty,
    /// Sin formato, o con uno que Windows no entiende.
    Unreadable,
    Fixed,
    /// Se puede expulsar.
    Removable,
}

/// De qué se puede avisar al hilo de ventanas (ver `notice`). Se suman.
pub mod notice {
    /// Ha cambiado algo en las ventanas, los monitores o los ajustes: repasar ya.
    pub const WINDOWS: u32 = 1;
    /// Títulos: sin prisa, que los hay que cambian sesenta veces por segundo.
    pub const TITLES: u32 = 2;
    /// Progreso e insignias de los botones.
    pub const MARKS: u32 = 4;
    /// Qué ventana está encima de cuál.
    pub const ORDER: u32 = 8;
    pub const SOUND: u32 = 16;
    pub const NETWORK: u32 = 32;
    /// Solo despertar: ha cambiado cuándo toca lo siguiente.
    pub const PLANS: u32 = 64;
    /// Unidades que llegan o se van (modo shell).
    pub const DRIVES: u32 = 128;
    /// El tamaño de texto de Windows.
    pub const TEXT: u32 = 256;
}

pub mod docked;
pub mod jump_files;
pub mod media;
pub mod shortcuts;
pub mod taskband_wire;
pub mod tray_wire;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayButton {
    Left,
    Right,
    Middle,
}

/// Un icono visible de la bandeja del sistema, listo para dibujar.
#[derive(Clone, Debug)]
pub struct TrayIcon {
    pub id: u64,
    pub tip: String,
    /// Cambia cada vez que el programa cambia la imagen (0 = todavía no ha mandado ninguna).
    pub image: u64,
}

/// Monitor principal en puntos lógicos.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub width: f32,
    pub height: f32,
    pub scale: f32,
}

/// Un monitor, en píxeles físicos dentro del escritorio virtual de Windows.
/// En las listas el principal va siempre el primero.
#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub name: String,
    pub primary: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Escala de la interfaz (1.0 = 96 ppp).
    pub scale: f32,
}

impl Monitor {
    pub fn fallback() -> Self {
        Self { name: "DISPLAY1".into(), primary: true, x: 0, y: 0, width: 1920, height: 1080, scale: 1.0 }
    }

    pub fn logical_pos(&self) -> [f32; 2] {
        [self.x as f32 / self.scale, self.y as f32 / self.scale]
    }

    pub fn logical_size(&self) -> [f32; 2] {
        [self.width as f32 / self.scale, self.height as f32 / self.scale]
    }
}

/// Orden estable: el principal primero y el resto de izquierda a derecha y de arriba abajo.
pub fn sort_monitors<T>(list: &mut [T], monitor: impl Fn(&T) -> &Monitor) {
    list.sort_by(|a, b| {
        let (a, b) = (monitor(a), monitor(b));
        b.primary.cmp(&a.primary).then(a.x.cmp(&b.x)).then(a.y.cmp(&b.y))
    });
}

/// Cada monitor tiene su barra y su capa de escritorio; las ventanas se buscan por título.
pub fn bar_title(index: usize) -> String {
    if index == 0 { BAR_TITLE.to_string() } else { format!("{BAR_TITLE} {}", index + 1) }
}

pub fn desktop_title(index: usize) -> String {
    if index == 0 { DESKTOP_TITLE.to_string() } else { format!("{DESKTOP_TITLE} {}", index + 1) }
}

pub fn primary_screen() -> Screen {
    let monitor = monitors().into_iter().next().unwrap_or_else(Monitor::fallback);
    let [width, height] = monitor.logical_size();
    Screen { width, height, scale: monitor.scale }
}

/// Esta instancia es el shell de la sesión (arrancó con `--shell` y no había otro).
static SHELL_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn is_shell() -> bool {
    SHELL_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_shell_mode(on: bool) {
    SHELL_MODE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Volumen del dispositivo de salida por defecto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    /// De 0 a 1.
    pub level: f32,
    pub muted: bool,
}

/// Lo que Windows cree del estado de la red.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Network {
    #[default]
    Unknown,
    Offline,
    /// Conectado a una red que no sale a internet.
    Local,
    Internet,
}

impl Network {
    pub fn id(self) -> &'static str {
        match self {
            Network::Unknown => "unknown",
            Network::Offline => "offline",
            Network::Local => "local",
            Network::Internet => "internet",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Network::Unknown => "Red: sin datos",
            Network::Offline => "Sin conexión",
            Network::Local => "Conectado, sin internet",
            Network::Internet => "Conectado a internet",
        }
    }
}

/// Un idioma del teclado, como se enseña en la barra.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Language {
    /// Tres letras: ESP, ENG…
    pub code: String,
    /// Solo si hace falta para distinguirlo de otro con las mismas letras: el país, o un número.
    pub variant: String,
    /// «Español (España)»
    pub name: String,
    /// La distribución de las teclas, como la llama Windows.
    pub layout: String,
}

/// Deja la variante solo a los que se confundirían sin ella.
pub fn tell_apart(list: &mut [Language]) {
    let codes: Vec<(String, String)> = list.iter().map(|l| (l.code.clone(), l.variant.clone())).collect();
    for (i, language) in list.iter_mut().enumerate() {
        let same = |both: bool| codes.iter().filter(|(code, variant)| *code == codes[i].0 && (!both || *variant == codes[i].1)).count() > 1;
        if !same(false) {
            language.variant.clear();
        } else if same(true) {
            language.variant = codes[..=i].iter().filter(|other| **other == codes[i]).count().to_string();
        }
    }
}

/// Un equipo sin Bluetooth no tiene ninguno.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bluetooth {
    pub on: bool,
    /// Los dispositivos conectados ahora mismo.
    pub devices: Vec<String>,
}

/// Quién tiene el teclado mientras una de nuestras ventanas emergentes está abierta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelFocus {
    Own,
    /// Windows lo está pasando de una ventana a otra.
    Moving,
    /// Lo tiene la barra o el escritorio, que no lo quieren para nada.
    Lost,
    /// El escritorio, con el ratón encima: han pulsado en él.
    Desktop,
    /// Otra ventana.
    Other,
}

/// Acciones de sesión y energía.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    Lock,
    SignOut,
    Sleep,
    Hibernate,
    Restart,
    ShutDown,
}

impl PowerAction {
    pub const ALL: [PowerAction; 6] = [PowerAction::Lock, PowerAction::SignOut, PowerAction::Sleep, PowerAction::Hibernate, PowerAction::Restart, PowerAction::ShutDown];

    pub fn label(self) -> &'static str {
        match self {
            PowerAction::Lock => "Bloquear",
            PowerAction::SignOut => "Cerrar sesión",
            PowerAction::Sleep => "Suspender",
            PowerAction::Hibernate => "Hibernar",
            PowerAction::Restart => "Reiniciar",
            PowerAction::ShutDown => "Apagar",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            PowerAction::Lock => "lock",
            PowerAction::SignOut => "sign_out",
            PowerAction::Sleep => "sleep",
            PowerAction::Hibernate => "hibernate",
            PowerAction::Restart => "restart",
            PowerAction::ShutDown => "shut_down",
        }
    }

    /// Las que cierran programas piden mantener pulsado; bloquear y suspender no pierden nada.
    pub fn needs_hold(self) -> bool {
        matches!(self, PowerAction::SignOut | PowerAction::Restart | PowerAction::ShutDown)
    }
}

/// Atajos globales. Los de la tecla Windows solo se registran en modo shell: con Explorer en
/// marcha son suyos (ver `shortcuts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hotkey {
    /// Ctrl+Alt+Espacio; en modo shell también la tecla Windows sola y Ctrl+Esc.
    Director,
    /// Ctrl+Alt+Mayús+E: salida de emergencia del modo shell.
    Emergency,
    /// Win+R
    Run,
    /// Win+E
    Files,
    /// Win+D
    ShowDesktop,
    /// Win+M
    MinimizeAll,
    /// Win+I
    Settings,
    /// Win+Pausa
    System,
    /// Win+L
    Lock,
    /// Win+flechas
    Snap(Arrow),
    /// Alt+Tab (y las flechas con Alt pulsada): 1 adelante, -1 atrás.
    Switch(i32),
    /// Se ha soltado Alt: a la ventana elegida.
    SwitchEnd,
    /// Esc con Alt pulsada.
    SwitchCancel,
    /// Win+Tab
    Windows,
    /// Win+1…9: el puesto de la barra, desde 1.
    Number(usize),
    /// Win+V
    Clipboard,
    /// Win+Espacio
    Language,
    /// Win+Mayús+S
    Capture,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

/// Dónde está acoplada una ventana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Free,
    Max,
    Min,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Place {
    /// A dónde lleva cada flecha: los mismos pasos que da Explorer dentro de una pantalla.
    pub fn after(self, arrow: Arrow) -> Place {
        use Place::*;
        match (arrow, self) {
            (Arrow::Left, Right) | (Arrow::Right, Left) | (Arrow::Down, Max) => Free,
            (Arrow::Left, TopLeft | TopRight) => TopLeft,
            (Arrow::Left, BottomLeft | BottomRight) => BottomLeft,
            (Arrow::Left, _) => Left,
            (Arrow::Right, TopLeft | TopRight) => TopRight,
            (Arrow::Right, BottomLeft | BottomRight) => BottomRight,
            (Arrow::Right, _) => Right,
            (Arrow::Up, Left | TopLeft) => TopLeft,
            (Arrow::Up, Right | TopRight) => TopRight,
            (Arrow::Up, BottomLeft) | (Arrow::Down, TopLeft) => Left,
            (Arrow::Up, BottomRight) | (Arrow::Down, TopRight) => Right,
            (Arrow::Up, _) => Max,
            (Arrow::Down, Left) => BottomLeft,
            (Arrow::Down, Right) => BottomRight,
            (Arrow::Down, _) => Min,
        }
    }

    /// Dónde cae una ventana que se suelta con el ratón en `at`: los bordes de los lados, a media
    /// pantalla (cerca de una esquina, a un cuarto); el de arriba, o la barra si está ahí, maximiza.
    pub fn at_edge([x, y]: [i32; 2], [l, t, r, b]: [i32; 4], work_top: i32) -> Option<Place> {
        const NEAR: i32 = 2;
        if x < l || x >= r || y < t || y >= b {
            return None;
        }
        let corner = (b - t) / 6;
        let (above, below) = (y < t + corner, y >= b - corner);
        if x < l + NEAR {
            Some(if above { Place::TopLeft } else if below { Place::BottomLeft } else { Place::Left })
        } else if x >= r - NEAR {
            Some(if above { Place::TopRight } else if below { Place::BottomRight } else { Place::Right })
        } else if y < (t + NEAR).max(work_top) {
            Some(Place::Max)
        } else {
            None
        }
    }

    /// Su hueco en la zona de trabajo (`[izquierda, arriba, derecha, abajo]`); `None` si no es una mitad ni un cuarto.
    pub fn rect(self, [l, t, r, b]: [i32; 4]) -> Option<[i32; 4]> {
        let (x, y) = ((l + r) / 2, (t + b) / 2);
        Some(match self {
            Place::Left => [l, t, x, b],
            Place::Right => [x, t, r, b],
            Place::TopLeft => [l, t, x, y],
            Place::TopRight => [x, t, r, y],
            Place::BottomLeft => [l, y, x, b],
            Place::BottomRight => [x, y, r, b],
            Place::Free | Place::Max | Place::Min => return None,
        })
    }
}

// ---------------------------------------------------------------------------
// Los elementos del escritorio
// ---------------------------------------------------------------------------

/// Los dos del sistema que pueden salir en el escritorio, con el nombre que les da Windows.
pub const BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
pub const THIS_PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";

/// La Papelera y Este equipo no son archivos: ni se copian ni se borran.
pub fn is_system_item(path: &str) -> bool {
    path.starts_with("::")
}

/// Lo que se le pide a Windows con los elementos del escritorio. Todo pasa por sus operaciones, con
/// sus preguntas, su Papelera y su «deshacer».
#[derive(Clone, Debug, PartialEq)]
pub enum DeskOp {
    Open(Vec<String>),
    /// El menú de Windows. `extended`: con Mayús, enseña además las órdenes menos usadas.
    Menu { paths: Vec<String>, at: [i32; 2], extended: bool },
    /// A la Papelera; con `forever`, del todo (Windows pregunta antes).
    Delete { paths: Vec<String>, forever: bool },
    /// `name` va completo, con su extensión.
    Rename { path: String, name: String },
    Copy(Vec<String>),
    Cut(Vec<String>),
    Paste,
    NewFolder,
    NewText,
    /// Deshace lo último que se borró o se cambió de nombre desde este escritorio.
    Undo,
}

/// Cómo ha acabado, si hay algo que contar.
#[derive(Clone, Debug, PartialEq)]
pub enum DeskDone {
    /// En el menú de Windows han elegido «Cambiar nombre».
    Rename(String),
    Renamed { from: String, to: String },
    Created(String),
    /// Están en el portapapeles, a la espera de que se peguen.
    Cut(Vec<String>),
    Failed(String),
}

/// Teclas que la biblioteca de ventanas se queda o cambia por otras (y que el escritorio necesita).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeskKey {
    /// Ctrl+V o Mayús+Insert.
    Paste,
    /// Mayús+Supr.
    DeleteForever,
    /// La tecla de menú o Mayús+F10.
    Menu,
}

/// Qué enseña el escritorio y si ahora mismo se puede leer el disco (con un juego delante, no).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeskWant {
    pub bin: bool,
    pub this_pc: bool,
    pub busy: bool,
}

/// Lo que el vigilante del escritorio necesita del resto del programa.
pub struct DeskHost {
    pub want: Box<dyn Fn() -> DeskWant + Send + Sync>,
    /// La lista, cada vez que se vuelve a leer.
    pub items: Box<dyn Fn(Vec<crate::state::DesktopItem>) + Send + Sync>,
    /// Van a pulsar en el escritorio. ¿Toma el teclado?
    pub clicked: Box<dyn Fn() -> bool + Send + Sync>,
    /// Hay que volver a dibujar el escritorio.
    pub wake: Box<dyn Fn() + Send + Sync>,
}

/// El panel clásico que hace el papel de una página de `ms-settings:`. La Configuración moderna no
/// se abre sin Explorer (comprobado en la CI, `fase2.ps1`); estos paneles, sí.
pub fn classic_panel(uri: &str) -> Option<&'static str> {
    Some(match uri.strip_prefix("ms-settings:")? {
        "" => "",
        "sound" => "mmsys.cpl",
        "network" | "network-wifi" | "network-ethernet" | "network-vpn" => "ncpa.cpl",
        "network-proxy" => "inetcpl.cpl",
        "powersleep" => "powercfg.cpl",
        "mousetouchpad" => "main.cpl",
        "appsfeatures" => "appwiz.cpl",
        "dateandtime" => "timedate.cpl",
        "regionlanguage" => "intl.cpl",
        "about" => "sysdm.cpl",
        "otherusers" => "userpasswords2",
        _ => return None,
    })
}

impl Hotkey {
    pub fn what(self) -> &'static str {
        match self {
            Hotkey::Director => "Abrir o cerrar el Director",
            Hotkey::Emergency => "Volver a Explorer",
            Hotkey::Run => "Ejecutar",
            Hotkey::Files => "Explorador de archivos",
            Hotkey::ShowDesktop => "Enseñar el escritorio",
            Hotkey::MinimizeAll => "Minimizar todo",
            Hotkey::Settings => "Configuración de Windows",
            Hotkey::System => "Estado del equipo",
            Hotkey::Lock => "Bloquear",
            Hotkey::Snap(_) => "Acoplar la ventana",
            Hotkey::Switch(_) | Hotkey::SwitchEnd | Hotkey::SwitchCancel => "Cambiar de ventana",
            Hotkey::Windows => "Ver las ventanas abiertas",
            Hotkey::Number(_) => "Abrir o traer un puesto de la barra",
            Hotkey::Clipboard => "Historial del portapapeles",
            Hotkey::Language => "Cambiar el idioma del teclado",
            Hotkey::Capture => "Capturar una zona de la pantalla",
        }
    }
}

/// En modo shell, pulsar la tecla Windows llega por dos caminos: el atajo registrado y la orden
/// "abre el menú de inicio" que el sistema manda a la ventana de shell. Llegan por hilos
/// distintos y, con la interfaz ocupada, separados por lo que tarde en dibujarse un fotograma:
/// no se pueden emparejar por tiempo. Se emparejan por turno: el primero que llega actúa y el
/// siguiente del otro camino se descarta. Ctrl+Esc solo llega como orden de menú, y actúa.
#[derive(Default)]
pub struct MenuKeyPairing {
    keys: u32,
    menus: u32,
    last: Option<std::time::Instant>,
}

impl MenuKeyPairing {
    /// Pasado este rato sin noticias, lo que quedara sin pareja ya no la espera.
    const FORGET: std::time::Duration = std::time::Duration::from_secs(3);

    pub const fn new() -> Self {
        Self { keys: 0, menus: 0, last: None }
    }

    /// Llega un aviso (`menu`: la orden del sistema; si no, el atajo). ¿Actúa?
    pub fn arrives(&mut self, menu: bool, now: std::time::Instant) -> bool {
        if self.last.is_some_and(|last| now.saturating_duration_since(last) > Self::FORGET) {
            self.keys = 0;
            self.menus = 0;
        }
        self.last = Some(now);
        let (mine, other) = if menu { (&mut self.menus, &mut self.keys) } else { (&mut self.keys, &mut self.menus) };
        if *other > 0 {
            *other -= 1;
            false
        } else {
            *mine += 1;
            true
        }
    }
}

/// Lanza un programa suelto: sin consola, sin heredar la entrada ni la salida, y sin esperarlo.
pub fn spawn_detached(exe: &std::path::Path, args: &[&str]) -> bool {
    use std::process::{Command, Stdio};
    let mut command = Command::new(exe);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        command.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    command.spawn().is_ok()
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(not(windows))]
mod stub;
#[cfg(not(windows))]
pub use self::stub::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_walk_through_halves_and_quarters() {
        use Place::*;
        let walk = |start: Place, arrows: &[Arrow]| arrows.iter().fold(start, |place, arrow| place.after(*arrow));
        assert_eq!(walk(Free, &[Arrow::Left]), Left);
        assert_eq!(walk(Free, &[Arrow::Left, Arrow::Up]), TopLeft);
        assert_eq!(walk(Free, &[Arrow::Left, Arrow::Up, Arrow::Right, Arrow::Down, Arrow::Down]), BottomRight);
        assert_eq!(walk(Free, &[Arrow::Left, Arrow::Right]), Free);
        assert_eq!(walk(Free, &[Arrow::Up, Arrow::Down]), Free);
        assert_eq!(walk(Free, &[Arrow::Down]), Min);
        assert_eq!(walk(Max, &[Arrow::Right]), Right);
    }

    #[test]
    fn halves_fill_the_work_area_without_gaps() {
        let area = [0, 44, 1921, 1080];
        let (left, right) = (Place::Left.rect(area).unwrap(), Place::Right.rect(area).unwrap());
        assert_eq!((left[0], left[2], right[2]), (0, right[0], 1921));
        assert_eq!(Place::BottomRight.rect(area).unwrap(), [960, 562, 1921, 1080]);
        assert!(Place::Max.rect(area).is_none());
    }

    #[test]
    fn pages_without_a_classic_panel_say_so() {
        assert_eq!(classic_panel("ms-settings:sound"), Some("mmsys.cpl"));
        assert_eq!(classic_panel("ms-settings:"), Some(""));
        assert_eq!(classic_panel("ms-settings:display"), None);
    }

    #[test]
    fn primary_monitor_sorts_first_and_titles_are_unique() {
        let m = |name: &str, primary: bool, x: i32| Monitor { name: name.into(), primary, x, y: 0, width: 1920, height: 1080, scale: 1.0 };
        let mut list = vec![m("izquierda", false, -1920), m("derecha", false, 1920), m("principal", true, 0)];
        sort_monitors(&mut list, |m| m);
        assert_eq!(list.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["principal", "izquierda", "derecha"]);

        assert_eq!(bar_title(0), BAR_TITLE);
        assert_ne!(bar_title(1), bar_title(2));
        assert_ne!(desktop_title(1), desktop_title(0));
    }

    #[test]
    fn windows_key_acts_once_whichever_way_it_arrives() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        // Tecla Windows: atajo y, enseguida, orden de menú. Una sola acción.
        let mut pairing = MenuKeyPairing::new();
        assert!(pairing.arrives(false, at(0)));
        assert!(!pairing.arrives(true, at(20)));
        // Con la interfaz ocupada la orden de menú llega un segundo y pico más tarde: sigue siendo una.
        assert!(pairing.arrives(false, at(5_000)));
        assert!(!pairing.arrives(true, at(6_400)));
        // Y si llega antes la orden de menú que el atajo, lo mismo.
        assert!(pairing.arrives(true, at(10_000)));
        assert!(!pairing.arrives(false, at(10_050)));
        // Ctrl+Esc solo trae orden de menú: cada pulsación actúa.
        assert!(pairing.arrives(true, at(20_000)));
        assert!(pairing.arrives(true, at(21_000)));
        // Una tecla Windows justo después sigue contando una vez (y no dos, ni ninguna).
        let acted = [pairing.arrives(false, at(21_500)), pairing.arrives(true, at(21_520))];
        assert_eq!(acted.iter().filter(|acted| **acted).count(), 1);
        // Dos pulsaciones seguidas antes de que llegue ninguna orden de menú: dos acciones.
        let mut pairing = MenuKeyPairing::new();
        assert!(pairing.arrives(false, at(0)));
        assert!(pairing.arrives(false, at(400)));
        assert!(!pairing.arrives(true, at(900)));
        assert!(!pairing.arrives(true, at(950)));
        // Si el sistema no manda orden de menú, lo pendiente se olvida y Ctrl+Esc vuelve a actuar.
        let mut pairing = MenuKeyPairing::new();
        assert!(pairing.arrives(false, at(0)));
        assert!(pairing.arrives(true, at(4_000)));
    }

    #[test]
    fn languages_say_only_what_tells_them_apart() {
        let l = |code: &str, variant: &str| Language { code: code.into(), variant: variant.into(), ..Default::default() };
        let mut list = [l("ESP", "ES"), l("ENG", "US"), l("ENG", "GB"), l("FRA", "FR"), l("FRA", "FR")];
        tell_apart(&mut list);
        assert_eq!(list.map(|l| l.variant), ["", "US", "GB", "1", "2"]);
    }

    #[test]
    fn dropping_a_window_on_an_edge_snaps_it() {
        let screen = [1920, 0, 3840, 1080];
        let at = |x, y| Place::at_edge([x, y], screen, 44);
        assert_eq!(at(1920, 540), Some(Place::Left));
        assert_eq!(at(3839, 540), Some(Place::Right));
        assert_eq!(at(1920, 10), Some(Place::TopLeft));
        assert_eq!(at(3839, 1079), Some(Place::BottomRight));
        // La barra de arriba cuenta como el borde.
        assert_eq!(at(2800, 0), Some(Place::Max));
        assert_eq!(at(2800, 43), Some(Place::Max));
        assert_eq!(at(2800, 44), None);
        assert_eq!(at(2800, 1079), None);
        assert_eq!(at(1000, 0), None, "otro monitor");
    }

    #[test]
    fn logical_geometry_follows_scale() {
        let m = Monitor { name: "4k".into(), primary: false, x: 3840, y: 0, width: 3840, height: 2160, scale: 2.0 };
        assert_eq!(m.logical_pos(), [1920.0, 0.0]);
        assert_eq!(m.logical_size(), [1920.0, 1080.0]);
    }
}
