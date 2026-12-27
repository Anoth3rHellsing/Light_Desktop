//! Implementación de relleno para compilar y previsualizar fuera de Windows.
//! Los datos de ejemplo solo existen aquí: en Windows todo sale del sistema real.

use super::jump_files::{JumpApp, JumpItem, JumpList, JumpOpen, JumpSection};
use super::{DeskDone, DeskHost, DeskKey, DeskOp, DeskWant, IconImage, Monitor, TrayButton, TrayIcon};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use crate::apps::identity::{runs_scripts, script_of, Identity};
use crate::apps::{Launch, RawApp};
use crate::config::BarPosition;
use crate::state::{desktop_group, DesktopItem, ShellSnapshot, Progress, ProgressKind, WinInfo};
use crate::system::health::{PhysicalDisk, Probe};
use crate::system::Battery;

pub fn init() {}

fn preview_instance_file() -> std::path::PathBuf {
    crate::config::data_dir().join("preview-instance.pid")
}

/// En la vista previa no hay candado de verdad: solo se apunta el proceso, para ensayar al
/// guardián del modo shell.
pub fn acquire_single_instance() -> bool {
    if instance_running() && std::env::var("LD_PREVIEW_SINGLE").is_ok() {
        return false;
    }
    let _ = std::fs::create_dir_all(crate::config::data_dir());
    let _ = std::fs::write(preview_instance_file(), std::process::id().to_string());
    true
}

pub fn instance_running() -> bool {
    std::fs::read_to_string(preview_instance_file())
        .ok()
        .and_then(|t| t.trim().parse::<u32>().ok())
        .map_or(false, |pid| pid != std::process::id() && std::path::Path::new(&format!("/proc/{pid}")).exists())
}

/// Monitores simulados, uno al lado del otro: `LD_PREVIEW_SIZE=1600x900 LD_PREVIEW_MONITORS=2`.
pub fn monitors() -> Vec<Monitor> {
    let parse = |v: String| {
        let (w, h) = v.split_once('x')?;
        Some((w.trim().parse::<i32>().ok()?, h.trim().parse::<i32>().ok()?))
    };
    let (width, height) = std::env::var("LD_PREVIEW_SIZE").ok().and_then(parse).unwrap_or((1600, 900));
    let count = std::env::var("LD_PREVIEW_MONITORS").ok().and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(1).clamp(1, 4);
    (0..count)
        .map(|i| Monitor { name: format!("PREVIEW{}", i + 1), primary: i == 0, x: i * width, y: 0, width, height, scale: 1.0 })
        .collect()
}

pub fn cursor_monitor() -> usize {
    std::env::var("LD_PREVIEW_CURSOR").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

static NOTICES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static NOTICE_BELL: std::sync::LazyLock<crate::bell::Bell> = std::sync::LazyLock::new(Default::default);

pub fn watch_windows() {}
pub fn watch_order(_on: bool) {}

pub fn watch_taskbar() {}
pub fn notice(bits: u32) {
    if NOTICES.fetch_or(bits, std::sync::atomic::Ordering::SeqCst) & bits != bits {
        NOTICE_BELL.ring();
    }
}
pub fn notices() -> u32 {
    NOTICES.load(std::sync::atomic::Ordering::SeqCst)
}
pub fn take_notices(bits: u32) -> u32 {
    NOTICES.fetch_and(!bits, std::sync::atomic::Ordering::SeqCst) & bits
}
pub fn wait_notice(limit: std::time::Duration) {
    NOTICE_BELL.wait(Some(limit));
}
pub fn notice_counts() -> [u32; 4] {
    [0; 4]
}
pub fn refresh_marks(_windows: &mut [WinInfo]) {}

pub fn snapshot() -> ShellSnapshot {
    static DRIVE: std::sync::Once = std::sync::Once::new();
    if std::env::var("LD_PREVIEW_DRIVE").is_ok() {
        DRIVE.call_once(|| notice(super::notice::DRIVES));
    }
    let monitors = monitors();
    let second = monitors.len().min(2) - 1;
    let progress = std::env::var("LD_PREVIEW_PROGRESS").is_ok();
    let win = |hwnd: isize, title: &str, exe: &str, minimized: bool, monitor: usize| WinInfo {
        hwnd,
        title: title.to_string(),
        exe: exe.to_string(),
        minimized,
        // LD_PREVIEW_ATTENTION: una ventana pide atención, para ver cómo queda en la barra.
        attention: hwnd == 3 && std::env::var("LD_PREVIEW_ATTENTION").is_ok(),
        monitor,
        // LD_PREVIEW_PROGRESS: dos ventanas con progreso y una con insignia.
        progress: match hwnd {
            1 if progress => Some(Progress { kind: ProgressKind::Normal, value: 0.62 }),
            3 if progress => Some(Progress { kind: ProgressKind::Error, value: 0.35 }),
            _ => None,
        },
        badge: (progress && hwnd == 2) as u64,
        ..Default::default()
    };
    let mut windows = vec![
        win(1, "lightdesktop — Visual Studio Code", "Code.exe", false, 0),
        win(2, "Claude", "claude.exe", false, 0),
        win(3, "Presupuesto Q1.xlsx — Excel", "EXCEL.EXE", true, 0),
        win(4, "Terminal", "WindowsTerminal.exe", false, second),
        win(5, "Spotify", "Spotify.exe", true, second),
    ];
    // LD_PREVIEW_APPS: dos de la Tienda, una web instalada y una consola de administración.
    if std::env::var("LD_PREVIEW_APPS").is_ok() {
        let who = |package: &str, window: &str, name: &str| Arc::new(Identity { package: package.into(), window: window.into(), name: name.into(), hosted: !package.is_empty(), ..Default::default() });
        let console = |exe: &str, command: &str| Arc::new(Identity { script: Some(exe).filter(|exe| runs_scripts(exe)).and_then(|exe| script_of(exe, command)).unwrap_or_default(), ..Default::default() });
        let host = "ApplicationFrameHost.exe";
        windows.extend([
            WinInfo { who: who("Calculadora!App", "", "Calculadora"), ..win(20, "Calculadora", host, false, 0) },
            WinInfo { who: who("Calculadora!App", "", "Calculadora"), ..win(21, "Calculadora — Científica", host, false, 0) },
            WinInfo { who: who("Reloj!App", "", "Reloj"), ..win(22, "Reloj", host, true, 0) },
            WinInfo { who: who("", "Chrome._crx_notas", "Notas"), ..win(23, "Lista de la compra — Notas", "chrome.exe", false, 0) },
            WinInfo { who: console("mmc.exe", "mmc.exe C:\\Windows\\System32\\services.msc /s"), ..win(24, "Servicios", "mmc.exe", false, 0) },
        ]);
    }
    // LD_PREVIEW_WINDOWS=n añade ventanas, para ver la barra y el selector llenos.
    let extra = std::env::var("LD_PREVIEW_WINDOWS").ok().and_then(|n| n.parse::<isize>().ok()).unwrap_or(0);
    windows.extend((0..extra).map(|n| win(100 + n, &format!("Documento {} — Word", n + 1), "WINWORD.EXE", false, 0)));
    // LD_PREVIEW_GAME=front|back simula un juego del catálogo de ejemplo abierto.
    let game = std::env::var("LD_PREVIEW_GAME").unwrap_or_default();
    let game_exe = format!("{}\\Game\\eldenring.exe", crate::apps::DEMO_GAME_DIR);
    if !game.is_empty() {
        windows.push(win(6, "ELDEN RING", &game_exe, game != "front", 0));
    }
    let front = game == "front";
    ShellSnapshot {
        windows,
        foreground: if front { 6 } else { 1 },
        foreground_exe: if front { game_exe } else { "Code.exe".into() },
        covered: vec![false; monitors.len()],
        monitors,
        fullscreen_monitor: None,
        fullscreen: Vec::new(),
        idle_secs: 0,
    }
}

/// Un círculo rojo, como el de los mensajes sin leer.
pub fn window_badge(_hwnd: isize) -> Option<Arc<IconImage>> {
    const SIDE: u32 = 16;
    let rgba = (0..SIDE * SIDE)
        .flat_map(|i| {
            let (dx, dy) = ((i % SIDE) as f32 - 7.5, (i / SIDE) as f32 - 7.5);
            if dx * dx + dy * dy <= 60.0 { [220, 60, 60, 255] } else { [0; 4] }
        })
        .collect();
    Some(Arc::new(IconImage { width: SIDE, height: SIDE, rgba }))
}

pub fn activate_window(_hwnd: isize) {}
pub fn bring_window(_hwnd: isize) {}
pub fn preview_count() -> usize {
    0
}
/// LD_PREVIEW_DRIVE: al arrancar llega una unidad (ver `snapshot`).
pub fn take_drive_changes() -> Vec<crate::drives::Change> {
    vec![crate::drives::Change { came: 1 << 4, gone: 0 }]
}
pub fn drive_look(_letter: char) -> (String, super::DriveState) {
    ("FOTOS 2026".into(), super::DriveState::Removable)
}
pub fn drive_left(_letter: char) {}
pub fn discs() -> Vec<crate::system::DiskInfo> {
    Vec::new()
}
pub fn open_drive(letter: char) -> bool {
    eprintln!("[vista previa] abrir la unidad {letter}");
    true
}
pub fn eject(_mount: &str) -> Result<(), String> {
    Err("solo en Windows".into())
}
pub fn close_window(hwnd: isize) {
    eprintln!("[vista previa] cerrar la ventana {hwnd}");
}
/// LD_PREVIEW_STUCK=1: ninguna se deja cerrar.
pub fn wont_close(_hwnd: isize) -> bool {
    std::env::var_os("LD_PREVIEW_STUCK").is_some()
}
pub fn end_program(hwnd: isize, exe: &str) -> bool {
    eprintln!("[vista previa] forzar el cierre de {exe} (ventana {hwnd})");
    true
}
pub fn minimize_window(hwnd: isize) {
    eprintln!("[vista previa] minimizar la ventana {hwnd}");
}
/// Sus programas ya dicen a qué aplicación del catálogo de ejemplo pertenecen.
pub fn window_alive(_hwnd: isize) -> bool {
    false
}
pub fn watch_drags(_title: &str, _wake: impl Fn() + Send + Sync + 'static) {}
/// LD_PREVIEW_DRAG=x,y: algo se arrastra por encima de la barra en ese punto.
pub fn drag_over(title: &str) -> Option<[i32; 2]> {
    let at = std::env::var("LD_PREVIEW_DRAG").ok().filter(|_| title == super::BAR_TITLE)?;
    let (x, y) = at.split_once(',')?;
    Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
}
pub fn set_native_taskbar_hidden(_hidden: bool) {}
pub fn restore_native_taskbar() {}
pub fn reset_native_taskbar() {}
pub fn restore_taskbar_when_back(_limit: std::time::Duration, _taken: impl Fn() -> bool) {}
pub fn peek_native_taskbar(_show: bool) {}
pub fn send_win_combo(_key: char) {}

// Bandeja de ejemplo para la vista previa: iconos generados, sin programas detrás.
static TRAY_ACTIVE: AtomicBool = AtomicBool::new(false);
const DEMO_TRAY: [(&str, [u8; 3]); 8] = [
    ("Sincronización al día\nNube personal", [62, 146, 255]),
    ("Discord", [114, 137, 218]),
    ("Steam · 2 descargas", [102, 192, 244]),
    ("Gestor de contraseñas", [86, 196, 132]),
    ("Copia de seguridad: hace 2 h", [236, 172, 78]),
    ("Auriculares · 80 %", [226, 104, 122]),
    ("VPN desconectada", [160, 160, 172]),
    ("Docker Desktop", [36, 150, 237]),
];

/// GPU de mentira para la vista previa: una curva suave en vez de contadores del sistema.
pub struct GpuProbe {
    started: std::time::Instant,
}

impl GpuProbe {
    pub fn new() -> Option<Self> {
        (std::env::var("LD_PREVIEW_NO_GPU").is_err()).then(|| Self { started: std::time::Instant::now() })
    }

    pub fn sample(&mut self) -> Option<crate::system::gpu::GpuSample> {
        let t = self.started.elapsed().as_secs_f32();
        let usage = 34.0 + 22.0 * (t * 0.35).sin() + 9.0 * (t * 1.3).sin();
        Some(crate::system::gpu::GpuSample {
            usage: usage.clamp(0.0, 100.0),
            mem_used: (2.4 * 1024.0 * 1024.0 * 1024.0) as u64,
            mem_total: 8 * 1024 * 1024 * 1024,
            name: "GPU de ejemplo".into(),
        })
    }
}

pub fn tray_start(_on_change: impl Fn() + Send + Sync + 'static) {
    TRAY_ACTIVE.store(true, Ordering::Relaxed);
}
pub fn tray_stop() {
    TRAY_ACTIVE.store(false, Ordering::Relaxed);
}
pub fn tray_active() -> bool {
    TRAY_ACTIVE.load(Ordering::Relaxed)
}
pub fn tray_icons() -> Vec<TrayIcon> {
    if !tray_active() {
        return Vec::new();
    }
    // El último no trae imagen: así se ve también el icono de reserva.
    DEMO_TRAY
        .iter()
        .enumerate()
        .map(|(i, (tip, _))| TrayIcon { id: i as u64 + 1, tip: tip.to_string(), image: (i + 1 < DEMO_TRAY.len()) as u64 })
        .collect()
}
/// LD_PREVIEW_BLUETOOTH_ICON=n: el icono `n` hace de él.
pub fn tray_is_bluetooth(id: u64) -> bool {
    std::env::var("LD_PREVIEW_BLUETOOTH_ICON").is_ok_and(|n| n == id.to_string())
}
pub fn tray_icon_image(id: u64) -> Option<Arc<IconImage>> {
    let [r, g, b] = DEMO_TRAY.get((id as usize).checked_sub(1)?)?.1;
    let side = 32u32;
    let mut rgba = vec![0u8; (side * side * 4) as usize];
    for y in 0..side {
        for x in 0..side {
            let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
            let distance = (dx * dx + dy * dy).sqrt();
            let alpha = (14.5 - distance).clamp(0.0, 1.0);
            let light = if distance < 6.0 { 1.0 } else { 0.72 };
            let i = ((y * side + x) * 4) as usize;
            rgba[i] = (r as f32 * light * alpha) as u8;
            rgba[i + 1] = (g as f32 * light * alpha) as u8;
            rgba[i + 2] = (b as f32 * light * alpha) as u8;
            rgba[i + 3] = (255.0 * alpha) as u8;
        }
    }
    Some(Arc::new(IconImage { width: side, height: side, rgba }))
}
pub fn tray_click(id: u64, button: TrayButton, double: bool) {
    eprintln!("[vista previa] bandeja: icono {id}, {button:?}{}", if double { " doble" } else { "" });
}
pub fn tray_hover(_id: u64) {}
pub fn tray_set_rects(_bar: [i32; 4], _rects: Vec<(u64, [i32; 4])>) {}
pub fn tray_prune() {}
pub fn tray_take_balloons() -> Vec<(String, String, u64)> {
    Vec::new()
}
pub fn tray_balloon_click(_id: u64) {}

pub fn place_bar(_index: usize, _monitor: &Monitor, _position: BarPosition, _height_pts: f32, _layer: super::BarLayer) -> bool {
    true
}
pub fn keep_bars_on_top() -> usize {
    0
}
pub fn bars_insist() -> bool {
    false
}
pub fn bars_astray() -> bool {
    false
}
pub fn toasts_over_director() -> bool {
    false
}
pub fn reveal_active() -> bool {
    false
}
pub fn reveal_wait() -> std::time::Duration {
    std::time::Duration::from_millis(50)
}
pub fn reveal_tick(_delay: std::time::Duration) -> bool {
    false
}
pub fn release_bar() {}
pub fn release_bar_at(_index: usize) {}
pub fn place_desktop(_index: usize, _monitor: &Monitor) -> bool {
    true
}
pub fn hide_launcher() {}
pub fn give_bar_a_turn() {}

pub fn place_launcher(_monitor: &Monitor) -> bool {
    true
}

pub fn launch(launch: &Launch) -> bool {
    eprintln!("[vista previa] abrir {launch:?}");
    true
}

/// En la vista previa se busca en la carpeta que diga LIGHTDESKTOP_SEARCH_DIR.
pub fn user_folders() -> Vec<std::path::PathBuf> {
    std::env::var_os("LIGHTDESKTOP_SEARCH_DIR").map(Into::into).into_iter().collect()
}

pub fn recent_folder() -> Option<std::path::PathBuf> {
    None
}

pub fn search_index(_words: &[String], _limit: usize) -> Result<Vec<(String, bool)>, String> {
    Err("el índice de Windows no existe aquí".into())
}

/// Listas de ejemplo para unas cuantas aplicaciones; las demás no tienen, como en un equipo real.
pub fn jump_list(launch: &Launch, _target: &str) -> JumpList {
    let Launch::Path(path) = launch else { return JumpList::default() };
    let file = |path: &str| JumpItem {
        title: path.rsplit('\\').next().unwrap_or(path).to_string(),
        detail: path.to_string(),
        open: JumpOpen::File(path.to_string()),
    };
    let task = |title: &str| JumpItem { title: title.to_string(), detail: String::new(), open: JumpOpen::Link(title.as_bytes().into()) };
    let section = |title: &str, paths: &[&str]| JumpSection { title: title.to_string(), items: paths.iter().map(|path| file(path)).collect() };
    // LD_PREVIEW_JUMP_MS: un disco lento, para ver el menú cuando la lista llega tarde.
    if let Some(ms) = std::env::var("LD_PREVIEW_JUMP_MS").ok().and_then(|ms| ms.parse().ok()) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    let (tasks, pinned, rest) = match path.rsplit('/').next().unwrap_or_default() {
        "Google Chrome" | "Microsoft Edge" => (vec![task("Nueva ventana"), task("Nueva ventana de incógnito")], vec![], vec![]),
        "Visual Studio Code" => (
            vec![task("Nueva ventana")],
            vec![],
            vec![section("Carpetas recientes", &["D:\\Proyectos\\lightdesktop", "D:\\Proyectos\\web-tienda", "C:\\Users\\ejemplo\\Notas"])],
        ),
        "Word" | "Excel" | "Bloc de notas" => (
            vec![],
            vec![file("D:\\Trabajo\\Plantilla de factura.docx")],
            vec![section(
                "Recientes",
                &["D:\\Trabajo\\2026\\Contrato de alquiler, versión revisada y firmada por las dos partes.docx", "D:\\Trabajo\\Acta de la reunión.docx", "\\\\nas\\compartido\\Inventario.docx"],
            )],
        ),
        "Explorador de archivos" => (
            vec![],
            vec![file("C:\\Users\\ejemplo\\Descargas"), file("C:\\Users\\ejemplo\\Documentos")],
            vec![section("Frecuentes", &["D:\\Trabajo", "D:\\Fotos\\2026"])],
        ),
        _ => return JumpList::default(),
    };
    JumpList::build(JumpApp::default(), tasks, pinned, rest)
}

pub fn jump_open(_app: &JumpApp, item: &JumpItem) -> bool {
    eprintln!("[vista previa] de la lista de salto: {}", item.title);
    true
}

pub fn open_with_args(target: &str, args: &str) -> bool {
    eprintln!("[vista previa] abrir {target} {args}");
    true
}

pub fn open_command(command: &str) -> bool {
    eprintln!("[vista previa] ejecutar {command}");
    true
}

pub fn open_path(path: &str) -> bool {
    eprintln!("[vista previa] abrir {path}");
    true
}

pub fn extract_icon(_key: &str, _size: u32) -> Option<IconImage> {
    None
}

pub fn scan_apps() -> Vec<RawApp> {
    crate::apps::demo_apps()
}

pub fn desktop_items(want: DeskWant) -> Vec<DesktopItem> {
    let item = |file: &str, is_dir: bool| DesktopItem {
        name: crate::state::shown_name(file, is_dir).to_string(),
        path: format!("/demo/Desktop/{file}"),
        is_dir,
        group: desktop_group(file, is_dir),
        icon: format!("/demo/Desktop/{file}"),
    };
    let system = |name: &str, path: &str| DesktopItem { name: name.into(), path: path.into(), is_dir: true, group: "Accesos", icon: path.into() };
    let mut out = Vec::new();
    if want.this_pc {
        out.push(system("Este equipo", super::THIS_PC));
    }
    if want.bin {
        out.push(system("Papelera de reciclaje", super::BIN));
    }
    let mut files = vec![
        item("Visual Studio Code.lnk", false),
        item("Steam.lnk", false),
        item("Claude.lnk", false),
        item("Proyectos", true),
        item("Facturas 2026", true),
        item("Presupuesto Q1.xlsx", false),
        item("Contrato.pdf", false),
        item("Notas reunión.md", false),
        item("captura-panel.png", false),
        item("logo-final.svg", false),
        item("backup-web.zip", false),
        item("deploy.ps1", false),
    ];
    // LD_PREVIEW_DESKTOP=n: un escritorio con n documentos más.
    let extra = std::env::var("LD_PREVIEW_DESKTOP").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    files.extend((1..=extra).map(|n| item(&format!("Informe {n:02} del proyecto.docx"), false)));
    out.extend(files);
    out
}

static DESK_HOST: std::sync::OnceLock<DeskHost> = std::sync::OnceLock::new();

pub fn watch_desktop(host: DeskHost) {
    let _ = DESK_HOST.set(host);
    desktop_refresh();
}

pub fn desktop_refresh() {
    let _ = std::thread::spawn(|| {
        if let Some(host) = DESK_HOST.get() {
            (host.items)(desktop_items((host.want)()));
        }
    });
}

/// Aquí no hay archivos que tocar: solo se contesta lo que hace falta para ver la interfaz.
pub fn desktop_do(op: DeskOp, reply: impl Fn(DeskDone) + Send + 'static) {
    *LAST_OP.lock().unwrap() = format!("{op:?}");
    match op {
        DeskOp::Menu { paths, .. } => reply(DeskDone::Rename(paths[0].clone())),
        DeskOp::Cut(paths) => reply(DeskDone::Cut(paths)),
        _ => {}
    }
}
static LAST_OP: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// LD_PREVIEW_UNDO=1: hay algo que deshacer.
pub fn desktop_can_undo() -> bool {
    std::env::var("LD_PREVIEW_UNDO").is_ok()
}
pub fn desktop_last() -> String {
    LAST_OP.lock().unwrap().clone()
}
pub fn desktop_keys(_typing: bool) -> Vec<DeskKey> {
    Vec::new()
}
pub fn desktop_spots(_monitor: usize, _spots: Vec<(String, [i32; 4])>) {}
/// LD_PREVIEW_OVER=ruta: algo se arrastra por encima de ese elemento.
pub fn desktop_over() -> Option<String> {
    std::env::var("LD_PREVIEW_OVER").ok()
}
pub fn desktop_dropped() -> bool {
    false
}
pub fn drag_out(_monitor: usize, _paths: Vec<String>) {}
pub fn clipboard_has_files() -> bool {
    true
}
pub fn clipboard_mark() -> u32 {
    0
}
pub fn clipboard_text() -> Option<String> {
    None
}

pub fn battery() -> Option<Battery> {
    (!preview_panel_min()).then_some(Battery { percent: 82, charging: false, plugged: std::env::var("LD_PREVIEW_UNPLUGGED").is_err(), saver: false })
}

pub fn health_probe() -> Probe {
    Probe {
        done: true,
        physical_disks: vec![PhysicalDisk {
            name: "NVMe (vista previa)".into(),
            media: "SSD".into(),
            health: "Healthy".into(),
            size: 1_000_204_886_016,
        }],
        battery_wear: Some(0.08),
        pending_reboot: false,
    }
}

pub fn set_autostart(_enabled: bool) -> Result<(), String> {
    Err("solo disponible en Windows".into())
}

pub fn install_self() -> Result<String, String> {
    Err("solo disponible en Windows".into())
}

pub fn uninstall_self() -> Result<(), String> {
    Err("solo disponible en Windows".into())
}

// --- Lo que hace el shell en lugar de Explorer, simulado ------------------------------------
// No hay teclado global ni registro: lo que "se lanza" o "se apaga" queda apuntado en ficheros
// de la carpeta de datos, para poder ensayar la lógica fuera de Windows.

fn preview_note(file: &str, line: &str) -> bool {
    use std::io::Write;
    let _ = std::fs::create_dir_all(crate::config::data_dir());
    std::fs::OpenOptions::new().create(true).append(true).open(crate::config::data_dir().join(file)).and_then(|mut f| writeln!(f, "{line}")).is_ok()
}

/// LD_PREVIEW_CLIPS: además, se pulsa Win+V poco después de arrancar.
pub fn spawn_hotkey_listener(_shell: bool, on: impl Fn(super::Hotkey) + Send + Sync + 'static) {
    if std::env::var("LD_PREVIEW_CLIPS").is_ok() {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            on(super::Hotkey::Clipboard);
        });
    }
}

pub fn key_stats() -> (u32, u32, u32, u32) {
    (0, 0, 0, 0)
}

pub fn hook_stats() -> (u32, u32) {
    (0, 0)
}
pub fn hook_codes() -> u32 {
    0
}
pub fn is_task_manager() -> bool {
    false
}

pub fn window_order() -> Vec<isize> {
    Vec::new()
}

pub fn place_switcher(_at: [i32; 4], _focus: bool) -> bool {
    true
}

pub fn hide_switcher() {}
pub fn switcher_shown() -> bool {
    true
}
pub fn front_window() -> String {
    String::new()
}
pub fn mouse_pressed() -> bool {
    false
}
pub fn switcher_has_focus() -> Option<bool> {
    Some(true)
}

pub fn cursor_at() -> Option<[i32; 2]> {
    None
}

pub fn place_peek(_at: [i32; 4]) -> bool {
    true
}

pub fn place_toasts(_at: [i32; 4], _opacity: f32, _round: bool, _raise: bool) -> bool {
    true
}

pub fn show_previews(_host: &'static str, _items: &[(isize, [i32; 4])]) {}

pub fn snap_window(_arrow: super::Arrow) {}

static KEYS: parking_lot::Mutex<Option<super::shortcuts::Keys>> = parking_lot::Mutex::new(None);

pub fn set_shortcuts(keys: super::shortcuts::Keys) {
    *KEYS.lock() = Some(keys);
}

/// LD_PREVIEW_TAKEN=files,run: esos los tiene otro programa.
pub fn hotkey_report() -> Vec<super::shortcuts::Registered> {
    let Some(keys) = KEYS.lock().clone() else { return Vec::new() };
    let taken = std::env::var("LD_PREVIEW_TAKEN").unwrap_or_default();
    super::shortcuts::SHORTCUTS
        .iter()
        .filter(|row| keys.wants(row.id))
        .map(|row| super::shortcuts::Registered { id: row.id, keys: row.keys, hotkey: super::Hotkey::Director, ok: !taken.split(',').any(|id| id == row.id) })
        .collect()
}

/// LD_PREVIEW_LANGUAGES=ESP,ENG/US: los idiomas instalados; un clic pasa de uno a otro.
static LANGUAGE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn language() -> Option<super::Language> {
    let list = std::env::var("LD_PREVIEW_LANGUAGES").ok()?;
    let list: Vec<&str> = list.split(',').collect();
    let one = list[LANGUAGE.load(std::sync::atomic::Ordering::Relaxed) % list.len()];
    let (code, variant) = one.split_once('/').unwrap_or((one, ""));
    Some(super::Language { code: code.into(), variant: variant.into(), name: "Español (España)".into(), layout: "Spanish".into() })
}

pub fn next_language() {
    LANGUAGE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// LD_PREVIEW_CLIPS=1: unas cuantas cosas copiadas, para ver la ventana llena.
pub fn clipboard_watch(on: impl Fn(crate::clipboard::Taken, u32) + Send + 'static) {
    use crate::clipboard::Taken;
    if std::env::var("LD_PREVIEW_CLIPS").is_err() {
        return;
    }
    let pixels = |w: u32, h: u32| IconImage { width: w, height: h, rgba: (0..w * h).flat_map(|i| [(i % w * 255 / w) as u8, (i / w * 255 / h) as u8, 140, 255]).collect() };
    for text in ["cargo test --locked", "Una nota más larga, de las que ocupan varios renglones y no caben enteras en el ancho de la ventana.\nSegundo renglón.\nTercero.\nCuarto, que ya no se ve.", "https://example.com/una/direccion?con=parametros"] {
        on(Taken::Text(text.into()), 1);
    }
    on(Taken::Pixels(pixels(1280, 720)), 2);
    on(Taken::Text("    fn main() {\n        println!(\"hola\");\n    }".into()), 3);
    on(Taken::Pixels(pixels(90, 300)), 4);
    on(Taken::Text("Lo último copiado".into()), 5);
}
pub fn clipboard_unwatch() {}
pub fn capture_area() -> Option<Option<std::path::PathBuf>> {
    None
}
pub fn clipboard_put(_content: &crate::clipboard::Content) -> Option<u32> {
    preview_note("preview-actions.log", "clipboard_put").then_some(9)
}
pub fn clipboard_is(seq: u32) -> bool {
    seq == 5
}
pub fn paste_into(hwnd: isize) -> bool {
    preview_note("preview-actions.log", &format!("paste_into {hwnd}"))
}
pub fn typing_at() -> [i32; 3] {
    [420, 300, 320]
}


pub fn hide_minimized_windows() -> bool {
    true
}
pub fn yield_to_game(on: bool) {
    preview_note("preview-actions.log", &format!("yield_to_game {on}"));
}
/// Aquí no se frena nada de verdad: no hay de quién preguntar.
pub fn exe_path(_pid: u32, _born: i64) -> String {
    String::new()
}
pub fn speed_of(_pid: u32, _born: i64) -> Option<crate::eco::Speed> {
    None
}
pub fn set_speed(_pid: u32, _born: i64, _speed: crate::eco::Speed) -> bool {
    false
}
pub fn sounding() -> Vec<u32> {
    Vec::new()
}
pub fn windows_dir() -> String {
    String::new()
}
pub fn own_session() -> (u32, u32) {
    (std::process::id(), 0)
}
pub fn own_memory() -> (Option<u64>, u64) {
    (None, 0)
}
pub fn animations_enabled() -> bool {
    true
}

/// `LD_PREVIEW_TEXT_SCALE=150` y `LD_PREVIEW_CONTRAST=1`: como si se hubieran puesto en Windows.
pub fn text_scale() -> u32 {
    std::env::var("LD_PREVIEW_TEXT_SCALE").ok().and_then(|v| v.parse().ok()).unwrap_or(100)
}

pub fn high_contrast() -> bool {
    std::env::var("LD_PREVIEW_CONTRAST").is_ok()
}

/// `LD_PREVIEW_READER=1`: como si hubiera un lector de pantalla. Lo que oiría se apunta en un fichero.
pub fn reader_active() -> bool {
    std::env::var("LD_PREVIEW_READER").is_ok()
}

pub fn reader_wake(_wake: impl Fn() + Send + Sync + 'static) {}

pub fn reader_requests() -> Vec<eframe::egui::accesskit::ActionRequest> {
    Vec::new()
}

pub fn reader_update(update: eframe::egui::accesskit::TreeUpdate) {
    let said: Vec<String> = update.nodes.iter().map(|(id, node)| format!("{}{:?} «{}» {}", if *id == update.focus { "> " } else { "  " }, node.role(), node.label().or(node.value()).unwrap_or_default(), node.description().unwrap_or_default())).collect();
    let _ = std::fs::write(crate::config::data_dir().join("preview-reader.log"), said.join("\n"));
}

pub fn work_areas() -> Vec<[i32; 4]> {
    monitors().iter().map(|m| [m.x, m.y, m.x + m.width, m.y + m.height]).collect()
}
pub fn docked_bars() -> Vec<(u32, [i32; 4])> {
    Vec::new()
}
pub fn bars_settling() -> bool {
    false
}

pub fn docked_fullscreen(_monitors: &[&Monitor]) {}
pub fn run_dialog() {
    preview_note("preview-actions.log", "run");
}
pub fn open_files() -> bool {
    preview_note("preview-actions.log", "files")
}
pub fn open_windows_settings() -> bool {
    preview_note("preview-actions.log", "settings")
}
pub fn minimize_all() -> Vec<isize> {
    preview_note("preview-actions.log", "minimize-all");
    Vec::new()
}
pub fn toggle_show_desktop() {
    preview_note("preview-actions.log", "show-desktop");
}

// Volumen y red de mentira: el volumen se guarda en memoria para poder probar la rueda.
static PREVIEW_VOLUME: std::sync::Mutex<(f32, bool)> = std::sync::Mutex::new((0.62, false));

pub fn output_turn() -> u32 {
    0
}

pub fn volume() -> Option<super::Volume> {
    if std::env::var("LD_PREVIEW_NO_AUDIO").is_ok() {
        return None;
    }
    let (level, muted) = *PREVIEW_VOLUME.lock().unwrap();
    Some(super::Volume { level, muted })
}
pub fn set_volume(level: f32) -> bool {
    PREVIEW_VOLUME.lock().unwrap().0 = level.clamp(0.0, 1.0);
    true
}
pub fn set_muted(muted: bool) -> bool {
    PREVIEW_VOLUME.lock().unwrap().1 = muted;
    true
}
pub fn quick_hears() -> u32 {
    0
}

pub fn network() -> super::Network {
    match std::env::var("LD_PREVIEW_NETWORK").as_deref() {
        Ok("offline") => super::Network::Offline,
        Ok("local") => super::Network::Local,
        _ => super::Network::Internet,
    }
}
pub fn open_sound_settings() -> bool {
    preview_note("preview-actions.log", "sound-settings")
}
pub fn open_network_settings() -> bool {
    preview_note("preview-actions.log", "network-settings")
}

// Lo del panel rápido. LD_PREVIEW_PANEL=min: un equipo de sobremesa, sin brillo, batería ni Bluetooth.
fn preview_panel_min() -> bool {
    std::env::var("LD_PREVIEW_PANEL").as_deref() == Ok("min")
}
static PREVIEW_BLUETOOTH: AtomicBool = AtomicBool::new(true);

pub fn output_name() -> Option<String> {
    volume().map(|_| "Altavoces (Realtek Audio)".into())
}
pub fn network_name() -> Option<String> {
    (network() != super::Network::Offline).then(|| "Casa".into())
}
pub fn battery_left() -> Option<u32> {
    Some(3 * 3600 + 25 * 60)
}
pub fn bluetooth() -> Option<super::Bluetooth> {
    let on = PREVIEW_BLUETOOTH.load(Ordering::Relaxed);
    let devices = if on { vec!["Auriculares de diadema".into(), "Ratón".into()] } else { Vec::new() };
    (!preview_panel_min()).then_some(super::Bluetooth { on, devices })
}
pub fn set_bluetooth(on: bool) -> bool {
    PREVIEW_BLUETOOTH.store(on, Ordering::Relaxed);
    true
}
pub fn open_bluetooth_settings() -> bool {
    preview_note("preview-actions.log", "bluetooth-settings")
}

// LD_PREVIEW_MEDIA=si|pausa|directo|larga|sin-caratula: algo suena. Las órdenes funcionan de mentira.
pub fn follow_media(news: &std::sync::mpsc::Receiver<super::media::MediaNews>, _send: &std::sync::mpsc::Sender<super::media::MediaNews>, _quiet: &dyn Fn() -> bool, publish: &dyn Fn(Option<super::media::Playing>)) {
    use super::media::{Can, Cover, MediaNews, MediaOrder, Player, Playing, Timeline};
    use std::time::{Duration, Instant};
    let Ok(mode) = std::env::var("LD_PREVIEW_MEDIA") else { return };
    let songs = [("Marea baja", "Los Ejemplos", 214), ("Otra ciudad", "Vera Prueba", 187), ("Kilómetro cero", "Los Ejemplos", 243)];
    let cover = |n: usize| {
        // Un sol sobre el horizonte, con los colores de cada canción.
        let [sky, sea] = [[[250.0, 150.0, 90.0], [60.0, 40.0, 110.0]], [[90.0, 200.0, 190.0], [20.0, 60.0, 90.0]], [[230.0, 90.0, 130.0], [70.0, 20.0, 60.0]]][n];
        let image = image::RgbaImage::from_fn(300, 300, |x, y| {
            let (dx, dy, t) = (x as f32 - 150.0, y as f32 - 170.0, y as f32 / 300.0);
            let sun = y < 190 && dx * dx + dy * dy < 5200.0;
            let mix = |i: usize| if sun { 250.0 - 30.0 * i as f32 } else { sky[i] * (1.0 - t) + sea[i] * t } * if y >= 190 && y % 14 < 4 { 1.25 } else { 1.0 };
            image::Rgba([mix(0) as u8, mix(1) as u8, mix(2) as u8, 255])
        });
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).ok()?;
        Cover::decode(png.get_ref()).map(Arc::new)
    };
    let song = |n: usize, at: u64, on: bool| {
        let (title, artist, secs) = songs[n];
        let live = mode == "directo";
        Playing {
            player: Player { name: "Spotify".into(), icon: "C:/Spotify/Spotify.exe".into(), id: "Spotify.exe".into() },
            title: if mode == "larga" { "Concierto para cuerda, viento y tres ascensores en si bemol menor (en vivo)".into() } else { title.to_string() },
            artist: if live { String::new() } else { artist.to_string() },
            cover: if mode == "sin-caratula" { None } else { cover(n) },
            on,
            timeline: Timeline::new(Duration::from_secs(at), Instant::now(), Duration::from_secs(if live { 0 } else { secs }), 1.0),
            can: Can { toggle: true, next: !live, previous: !live, seek: !live },
        }
    };
    let mut n = 0;
    let mut now = song(0, 67, mode != "pausa");
    publish(Some(now.clone()));
    while let Ok(news) = news.recv() {
        let at = Instant::now();
        let MediaNews::Order(order) = news else { continue };
        match order {
            MediaOrder::Play | MediaOrder::Pause => {
                now.timeline = now.timeline.map(|line| line.turned(now.on, at));
                now.on = order == MediaOrder::Play;
            }
            MediaOrder::Next | MediaOrder::Previous => {
                n = (n + if order == MediaOrder::Next { 1 } else { 2 }) % 3;
                now = song(n, 0, now.on);
            }
            MediaOrder::Seek(to) => now.timeline = now.timeline.map(|line| Timeline { at: to, taken: at, ..line }),
        }
        publish(Some(now.clone()));
    }
}

static PREVIEW_APPS: std::sync::Mutex<Vec<super::media::AppVolume>> = std::sync::Mutex::new(Vec::new());

/// LD_PREVIEW_APPS=n: cuántas aplicaciones suenan.
pub fn app_volumes() -> Vec<super::media::AppVolume> {
    let count = std::env::var("LD_PREVIEW_APPS").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut apps = PREVIEW_APPS.lock().unwrap();
    if apps.is_empty() {
        let names = [("Spotify", 0.62, false), ("Discord", 1.0, false), ("Brave", 0.4, true), ("Steam", 0.8, false), ("Zen", 0.55, false), ("Código", 0.3, false), ("Vídeo", 0.9, false), ("Notas", 0.2, false)];
        apps.extend(names.into_iter().take(count).map(|(name, level, muted)| super::media::AppVolume { exe: format!("C:/{name}/{name}.exe"), name: name.into(), level, muted, active: true }));
    }
    super::media::merge_volumes(apps.clone())
}
pub fn set_app_volume(exe: &str, level: f32, muted: bool) -> bool {
    PREVIEW_APPS.lock().unwrap().iter_mut().filter(|app| app.exe == exe).for_each(|app| (app.level, app.muted) = (level, muted));
    true
}

pub struct Backlight;

impl Backlight {
    pub fn open(_monitor: usize) -> Option<(Backlight, f32)> {
        (!preview_panel_min()).then_some((Backlight, 0.7))
    }
    pub fn level(&self) -> Option<f32> {
        None
    }
    pub fn set(&self, _level: f32) -> bool {
        true
    }
}

pub fn front_id() -> isize {
    0
}
pub fn place_panel(_title: &str, _at: [i32; 4], _focus: bool) -> bool {
    true
}
pub fn panel_shown(_title: &str) -> bool {
    true
}
pub fn cursor_over_front() -> bool {
    false
}

pub fn panel_focus(_title: &str) -> super::PanelFocus {
    super::PanelFocus::Own
}

pub fn hide_panel(_title: &str, _before: isize) {}

pub fn power_available() -> Vec<super::PowerAction> {
    super::PowerAction::ALL.to_vec()
}
pub fn power(action: super::PowerAction) -> Result<(), String> {
    if std::env::var("LD_PREVIEW_POWER_FAILS").is_ok() {
        return Err("la vista previa no puede".into());
    }
    preview_note("preview-actions.log", &format!("power {}", action.id()));
    Ok(())
}

/// Entradas de inicio de mentira: una por línea en `preview-startup.txt`, como
/// `nombre|orden`, `nombre|orden|off` (desactivada), `|once` (RunOnce) o `|all` (de la máquina).
pub fn startup_entries() -> Vec<crate::startup::Entry> {
    use crate::startup::{Entry, Origin};
    let text = std::fs::read_to_string(crate::config::data_dir().join("preview-startup.txt")).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('|');
            let (name, command, flag) = (parts.next()?, parts.next()?, parts.next().unwrap_or(""));
            Some(Entry {
                name: name.to_string(),
                command: command.to_string(),
                origin: if flag == "once" { Origin::RunOnce } else { Origin::Run },
                machine: flag == "all",
                wow64: false,
                disabled: flag == "off",
            })
        })
        .collect()
}
pub fn startup_set(entry: &crate::startup::Entry, on: bool) -> Result<(), String> {
    let path = crate::config::data_dir().join("preview-startup.txt");
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let plain = format!("{}|{}", entry.name, entry.command);
    let lines: Vec<String> = text.lines().map(|line| if line.starts_with(&plain) { if on { plain.clone() } else { format!("{plain}|off") } } else { line.to_string() }).collect();
    std::fs::write(path, lines.join("\n")).map_err(|e| e.to_string())
}
pub fn set_file_manager(_program: &str) {}
pub fn startup_already_run() -> Option<String> {
    if std::env::var("LD_PREVIEW_EXPLORER_STARTED").is_ok() {
        return Some("explorer".into());
    }
    crate::config::data_dir().join("preview-startup-run").exists().then(|| "lightdesktop".to_string())
}
pub fn startup_mark_run() {
    preview_note("preview-startup-run", "1");
}
pub fn startup_launch(entry: &crate::startup::Entry) -> bool {
    preview_note("preview-startup.log", &format!("{}|{}", entry.name, entry.command)) && !entry.command.contains("no-existe")
}

// --- Modo shell, simulado: lo justo para ensayar al guardián fuera de Windows ---------------
// El "registro" es un fichero y "arrancar Explorer" deja una línea en otro.

fn preview_shell_file() -> std::path::PathBuf {
    crate::config::data_dir().join("preview-shell-command")
}

pub fn shell_window_exists() -> bool {
    std::env::var("LD_PREVIEW_EXPLORER").is_ok()
}
pub fn claim_shell_window() -> bool {
    true
}
pub fn signal_shell_ready() {}
pub fn watch_session_end(_on_end: impl Fn() + Send + Sync + 'static, _on_quit: impl Fn() + Send + Sync + 'static, _on_power: impl Fn(bool) + Send + Sync + 'static) {}

pub fn close_running(_timeout: std::time::Duration) -> bool {
    true
}

pub fn list_as_installed() {}

pub fn is_installed_copy(_exe: &std::path::Path) -> bool {
    cfg!(debug_assertions)
}

pub fn pick_image() -> Option<String> {
    None
}
/// `LD_PREVIEW_EXPLORER_STAYS`: como si Explorer no quisiera cerrarse.
pub fn close_explorer(_timeout: std::time::Duration) -> bool {
    std::env::var("LD_PREVIEW_EXPLORER_STAYS").is_err()
}
pub fn session_ending() -> bool {
    false
}
pub fn shell_command() -> Option<String> {
    std::fs::read_to_string(preview_shell_file()).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}
pub fn shell_install() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let command = format!("\"{}\" --shell", exe.display());
    let _ = std::fs::create_dir_all(crate::config::data_dir());
    std::fs::write(preview_shell_file(), &command).map_err(|e| e.to_string())?;
    Ok(command)
}
pub fn shell_uninstall() -> Result<bool, String> {
    if !shell_command().as_deref().map_or(false, crate::shell::is_ours) {
        return Ok(false);
    }
    std::fs::remove_file(preview_shell_file()).map(|_| true).map_err(|e| e.to_string())
}
pub fn wait_process_exit(pid: u32) {
    while std::path::Path::new(&format!("/proc/{pid}")).exists() {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}
pub fn start_explorer() -> bool {
    use std::io::Write;
    let path = crate::config::data_dir().join("preview-explorer.log");
    std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| writeln!(f, "explorer")).is_ok()
}
pub fn show_info(message: &str) {
    eprintln!("{message}");
}

pub fn load_ui_fonts() -> Vec<(String, &'static [u8])> {
    Vec::new()
}

pub fn attach_console() {}

/// Cliente HTTP mínimo para la vista previa: solo habla con este mismo equipo (el servidor de
/// pruebas de la actualización automática). En Windows se usa WinHTTP.
pub fn http_get(url: &str, headers: &[(&str, String)], max: usize) -> Result<crate::update::Response, String> {
    use std::io::{Read, Write};
    let (secure, host, port, path) = crate::update::split_url(url).ok_or("dirección no válida")?;
    if secure || !(host == "127.0.0.1" || host == "localhost") {
        return Err("la vista previa no sale a internet".into());
    }
    let mut stream = std::net::TcpStream::connect((host.as_str(), port)).map_err(|e| format!("sin conexión con {host}: {e}"))?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(10)));
    let mut request = format!("GET {path} HTTP/1.0\r\nHost: {host}:{port}\r\nConnection: close\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    stream.take(max as u64 + 65536).read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let cut = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("respuesta sin cabeceras")?;
    let head = String::from_utf8_lossy(&raw[..cut]).to_string();
    let status = head.split_whitespace().nth(1).and_then(|code| code.parse().ok()).ok_or("respuesta sin código")?;
    let location = head.lines().find_map(|line| line.split_once(':').filter(|(name, _)| name.eq_ignore_ascii_case("location")).map(|(_, value)| value.trim().to_string()));
    let body = raw[cut + 4..].to_vec();
    if body.len() > max {
        return Err("la respuesta es más grande de lo esperado".into());
    }
    Ok(crate::update::Response { status, body, location })
}

static PREVIEW_TOKEN: parking_lot::Mutex<Option<String>> = parking_lot::Mutex::new(None);

pub fn update_token() -> Option<String> {
    PREVIEW_TOKEN.lock().clone()
}

pub fn set_update_token(token: Option<&str>) -> Result<(), String> {
    *PREVIEW_TOKEN.lock() = token.map(str::trim).filter(|token| !token.is_empty()).map(str::to_string);
    Ok(())
}

pub fn own_client(_: std::net::SocketAddr, _: std::net::SocketAddr) -> bool {
    true
}

pub fn watch_exceptions(_head: &str, _native: &str, _tail: &str, _exit: Option<i32>) {}

pub fn exceptions_note(_option: &str) {}

pub fn end_now(code: i32) -> ! {
    std::process::exit(code)
}

pub fn screen_card() -> Option<(u32, u32)> {
    None
}

pub fn wait_graphics(_limit: std::time::Duration) {}

pub fn remove_graphics(_device: &eframe::wgpu::Device) -> bool {
    false
}

pub fn only_system_dlls() {}

pub fn wait_for_exit(pid: u32, timeout: std::time::Duration) -> bool {
    let started = std::time::Instant::now();
    while std::path::Path::new(&format!("/proc/{pid}")).exists() && started.elapsed() < timeout {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    !std::path::Path::new(&format!("/proc/{pid}")).exists()
}

pub fn show_error(message: &str) {
    eprintln!("{message}");
}

// --- Permisos de administrador (solo Windows) --------------------------------------------------

/// `LIGHTDESKTOP_TOOLKIT_DIR` solo existe en la vista previa, para probar sin Program Files.
pub fn toolkit_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("LIGHTDESKTOP_TOOLKIT_DIR").map(Into::into)
}

pub fn is_elevated() -> bool {
    false
}

pub fn run_admin(_exe: &std::path::Path, _params: &str, _visible: bool) -> Result<(), String> {
    Err("solo funciona en Windows".into())
}

pub fn run_powershell_admin(_script: &std::path::Path) -> Result<(), String> {
    Err("solo funciona en Windows".into())
}

/// Carpeta con `lectura.jsonl` y `ultimo.jsonl` de ejemplo, para ver la pestaña «Optimizar».
fn optimize_demo() -> Option<std::path::PathBuf> {
    std::env::var_os("LIGHTDESKTOP_OPTIMIZE_DEMO").map(Into::into)
}

pub fn powershell_reader(_script: &std::path::Path, _args: &str) -> Result<std::process::Child, String> {
    let demo = optimize_demo().ok_or("solo funciona en Windows")?;
    std::process::Command::new("cat").arg(demo.join("lectura.jsonl")).stdout(std::process::Stdio::piped()).spawn().map_err(|e| e.to_string())
}

/// Va escribiendo el resultado de ejemplo línea a línea, como haría el proceso elevado.
pub struct AdminJob(std::thread::JoinHandle<()>);

impl AdminJob {
    pub fn running(&self) -> bool {
        !self.0.is_finished()
    }
}

pub fn run_admin_job(_exe: &std::path::Path, _params: &str) -> Result<AdminJob, String> {
    let demo = optimize_demo().ok_or("solo funciona en Windows")?;
    let out = toolkit_dir().and_then(|d| Some(d.parent()?.join("Estado"))).ok_or("falta LIGHTDESKTOP_TOOLKIT_DIR")?;
    let lines = std::fs::read_to_string(demo.join("ultimo.jsonl")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    std::fs::write(out.join("ultimo.jsonl"), "").map_err(|e| e.to_string())?;
    Ok(AdminJob(std::thread::spawn(move || {
        let mut text = String::new();
        for line in lines.lines() {
            text.push_str(line);
            text.push('\n');
            let _ = std::fs::write(out.join("ultimo.jsonl"), &text);
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
    })))
}

pub fn run_script_admin(script: &std::path::Path, args: &str) -> Result<AdminJob, String> {
    run_admin_job(script, args)
}

pub fn user_sid() -> Option<String> {
    Some("S-1-5-21-0-0-0-1001".into())
}

pub struct Signal;

impl Signal {
    pub fn new(_name: &str) -> Option<Self> {
        Some(Self)
    }

    pub fn set(&self) {}
}

/// El resultado de ejemplo está grabado: no puede llevar el número de esta tanda.
pub fn is_own_run(text: &str, _run: &str) -> bool {
    !text.is_empty()
}

pub fn create_admin_dir(path: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir(path).map_err(|e| e.to_string())
}

pub fn own_by_admins(_path: &std::path::Path) -> Result<(), String> {
    Ok(())
}

pub fn system_drive() -> String {
    "C:".into()
}

/// Un equipo de ejemplo con varias cosas que mejorar.
pub fn pc_facts() -> crate::brakes::Facts {
    use crate::brakes::{Facts, Memory, Screen, Stick};
    use crate::system::gpu::Card;
    if optimize_demo().is_none() {
        return Facts::default();
    }
    Facts {
        screens: vec![Screen { width: 2560, height: 1440, hz: 60, best_hz: 144 }],
        memory: Memory { slots: 4, sticks: vec![Stick { bytes: 8 << 30, rated: 3200, running: 2133, slotted: true }; 2] },
        hard_disk: Some(false),
        cpu_limit: Some(100),
        cards: vec![
            Card { key: "luid_0x00000000_0x0000d3b1".into(), name: "Tarjeta dedicada".into(), own_memory: 8 << 30, main_screen: true },
            Card { key: "luid_0x00000000_0x0000a001".into(), name: "Gráfica integrada".into(), own_memory: 512 << 20, main_screen: false },
        ],
        ..Default::default()
    }
}

pub fn logon_time() -> Option<i64> {
    None
}

pub fn link_target(path: &str) -> String {
    path.to_string()
}

/// Los programas de la lectura de ejemplo, en marcha: un proceso de cada tantos MB en la RAM y pedidos.
pub fn processes() -> Vec<crate::system::memory::Process> {
    if optimize_demo().is_none() {
        return Vec::new();
    }
    let demo = [("Discord.exe", 6, 102, 160), ("Spotify.exe", 4, 97, 130), ("Navegador.exe", 15, 410, 545), ("Editor de fotos.exe", 1, 52, 70), ("LightDesktop.exe", 1, 70, 90)];
    let one_by_one = demo.iter().enumerate().flat_map(|(i, &(name, count, private, asked))| (0..count).map(move |n| (i as u32 * 100 + n + 1, name, private, asked)));
    one_by_one.map(|(pid, name, private, asked)| crate::system::memory::Process { pid, name: name.into(), private: private << 20, asked: asked << 20, ..Default::default() }).collect()
}

/// El editor de la lectura de ejemplo dibuja con la gráfica que no es la de la pantalla.
pub fn gpu_use() -> crate::system::gpu::GpuUse {
    crate::system::gpu::shared_use([("pid_301_luid_0x00000000_0x0000A001_phys_0", 850 << 20)], [])
}

pub fn memory_load() -> crate::system::memory::Load {
    if optimize_demo().is_none() {
        return Default::default();
    }
    crate::system::memory::Load { total: 16 << 30, free: 3 << 30, committed: 23 << 30, paging_file: Some(9 << 30), paged: 2560 << 20 }
}

/// LD_PREVIEW_PC=1: los discos y los procesos de un equipo con Windows, para las capturas.
pub fn demo_pc() -> Option<(Vec<crate::system::DiskInfo>, Vec<crate::system::ProcInfo>)> {
    std::env::var("LD_PREVIEW_PC").ok()?;
    let disk = |mount: &str, free: u64, total: u64, kind: &str| crate::system::DiskInfo { mount: mount.into(), total: total << 30, free: free << 30, kind: kind.into(), removable: false, file_system: "NTFS".into() };
    let program = |(name, mb, cpu): (&str, u64, f32)| crate::system::ProcInfo { name: name.into(), cpu, mem: mb << 20 };
    let programs = [("chrome.exe", 412, 6.1), ("Code.exe", 326, 9.4), ("Discord.exe", 148, 1.2), ("Spotify.exe", 121, 2.0), ("claude.exe", 104, 3.3), ("explorer.exe", 88, 0.4), ("LightDesktop.exe", 70, 1.0), ("OneDrive.exe", 41, 0.1)];
    Some((vec![disk("C:", 48, 476, "SSD"), disk("D:", 612, 931, "HDD")], programs.map(program).to_vec()))
}

pub fn keep_input(_options: &mut eframe::NativeOptions) {}
