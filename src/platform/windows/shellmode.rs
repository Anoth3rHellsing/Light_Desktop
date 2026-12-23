//! Lo que LightDesktop hace en lugar de Explorer cuando es el shell: atajos de la tecla Windows,
//! sesión y energía, programas de inicio y las pequeñas cosas del escritorio (Ejecutar, enseñar
//! el escritorio, esconder las ventanas minimizadas).

use super::*;
use crate::platform::shortcuts::{self, Keys, Registered, SHORTCUTS};
use crate::platform::{Arrow, Hotkey, Place, PowerAction};
use crate::startup::{self, Entry, Origin};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize};
use std::sync::Arc;
use windows::core::PCSTR;
use windows::Win32::Security::*;
use windows::Win32::System::DataExchange::{GlobalAddAtomW, GlobalFindAtomW};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::System::Shutdown::*;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

// ---------------------------------------------------------------------------
// Ventanas minimizadas
// ---------------------------------------------------------------------------

/// Sin shell, Windows deja cada ventana minimizada como un rótulo en la esquina del escritorio.
/// Explorer le dice al sistema que las esconda; aquí se hace lo mismo. No se deshace al salir:
/// Explorer lo quiere igual.
pub fn hide_minimized_windows() -> bool {
    unsafe {
        let mut metrics = MINIMIZEDMETRICS { cbSize: std::mem::size_of::<MINIMIZEDMETRICS>() as u32, ..Default::default() };
        let pointer = Some(&mut metrics as *mut MINIMIZEDMETRICS as *mut c_void);
        if SystemParametersInfoW(SPI_GETMINIMIZEDMETRICS, metrics.cbSize, pointer, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_err() {
            return false;
        }
        if metrics.iArrange.0 & ARW_HIDE != 0 {
            return true;
        }
        metrics.iArrange.0 |= ARW_HIDE;
        SystemParametersInfoW(SPI_SETMINIMIZEDMETRICS, metrics.cbSize, pointer, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok()
    }
}

// ---------------------------------------------------------------------------
// Atajos globales
// ---------------------------------------------------------------------------

/// Los que hay que tener puestos, y cuáles se pudieron registrar (para Ajustes y `/api/state`).
static KEYS: Mutex<Option<Keys>> = Mutex::new(None);
static REPORT: Mutex<Vec<Registered>> = Mutex::new(Vec::new());
/// El hilo que los atiende.
static LISTENER: AtomicU32 = AtomicU32::new(0);
/// Con la tecla Windows vienen tres cosas que se apagan por separado: ella sola, con las flechas y
/// con el espacio.
static WIN_ACTS: AtomicBool = AtomicBool::new(false);
static SNAP_ACTS: AtomicBool = AtomicBool::new(false);
static LANGUAGE_ACTS: AtomicBool = AtomicBool::new(false);

pub fn hotkey_report() -> Vec<Registered> {
    REPORT.lock().clone()
}

/// Cambia los atajos puestos, sin reiniciar nada.
pub fn set_shortcuts(keys: Keys) {
    if KEYS.lock().replace(keys.clone()) == Some(keys) {
        return;
    }
    let thread = LISTENER.load(Ordering::SeqCst);
    if thread != 0 {
        unsafe {
            let _ = PostThreadMessageW(thread, WM_RELOAD, WPARAM(0), LPARAM(0));
        }
    }
}

const WM_RELOAD: u32 = WM_APP + 1;

type Sink = Arc<dyn Fn(Hotkey) + Send + Sync>;
/// A dónde van los atajos, lleguen por donde lleguen.
static SINK: Mutex<Option<Sink>> = Mutex::new(None);
/// Empareja los dos caminos por los que llega la tecla Windows (ver `MenuKeyPairing`).
static PAIRING: Mutex<crate::platform::MenuKeyPairing> = Mutex::new(crate::platform::MenuKeyPairing::new());

fn fire(hotkey: Hotkey) {
    let sink = SINK.lock().clone();
    if let Some(sink) = sink {
        sink(hotkey);
    }
}

/// La tecla Windows o Ctrl+Esc, por el atajo registrado (`menu == false`) o por la orden del
/// sistema a la ventana de shell: actúa una vez por pulsación, llegue por donde llegue antes.
fn fire_menu_key(menu: bool) {
    let acts = PAIRING.lock().arrives(menu, Instant::now());
    if acts && WIN_ACTS.load(Ordering::Relaxed) {
        fire(Hotkey::Director);
    }
}

/// Contadores de la tecla Windows y de Ctrl+Esc, para diagnosticar por qué camino llegan.
static WIN_DOWN: AtomicU32 = AtomicU32::new(0);
static WIN_TAPS: AtomicU32 = AtomicU32::new(0);
static WIN_BROKEN_BY: AtomicU32 = AtomicU32::new(0);
static TASKLIST: AtomicU32 = AtomicU32::new(0);
static HOOK_EVENTS: AtomicU32 = AtomicU32::new(0);
static HOOK_FLASHES: AtomicU32 = AtomicU32::new(0);
/// Qué clases de aviso han llegado alguna vez (un bit por clase; las "con marca", 16 más arriba).
static HOOK_CODES: AtomicU32 = AtomicU32::new(0);

pub fn hook_codes() -> u32 {
    HOOK_CODES.load(Ordering::Relaxed)
}

/// (avisos de ventanas recibidos del sistema, cuántos eran "pide atención").
pub fn hook_stats() -> (u32, u32) {
    (HOOK_EVENTS.load(Ordering::Relaxed), HOOK_FLASHES.load(Ordering::Relaxed))
}

/// (veces que bajó la tecla Windows, veces que contó como sola, tecla que la estropeó la última
/// vez, avisos "abre el menú" recibidos del sistema).
pub fn key_stats() -> (u32, u32, u32, u32) {
    (WIN_DOWN.load(Ordering::Relaxed), WIN_TAPS.load(Ordering::Relaxed), WIN_BROKEN_BY.load(Ordering::Relaxed), TASKLIST.load(Ordering::Relaxed))
}

/// La ventana de shell a la que se ha puesto la escucha de "abre el menú".
static TASKLIST_WINDOW: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn tasklist_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_SYSCOMMAND && (wparam.0 & 0xFFF0) as u32 == SC_TASKLIST {
        TASKLIST.fetch_add(1, Ordering::Relaxed);
        fire_menu_key(true);
        return LRESULT(0);
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

/// Ctrl+Esc (y, según la versión de Windows, la tecla Windows sola) no llegan como atajos:
/// el sistema le manda a la ventana de shell la orden "abre el menú de inicio". Aquí se escucha.
/// Hay que llamarla desde el hilo dueño de la ventana.
pub(super) unsafe fn watch_tasklist(hwnd: HWND) {
    let window = hwnd.0 as isize;
    if TASKLIST_WINDOW.load(Ordering::Relaxed) == window {
        return;
    }
    if SetWindowSubclass(hwnd, Some(tasklist_proc), 0x4C44, 0).as_bool() {
        TASKLIST_WINDOW.store(window, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// Avisos del sistema sobre las ventanas (gancho de shell)
// ---------------------------------------------------------------------------

/// Ventanas que han pedido atención y todavía no se han atendido.
static ATTENTION: Mutex<Vec<isize>> = Mutex::new(Vec::new());
static SHELL_HOOK: AtomicU32 = AtomicU32::new(0);

pub(super) fn wants_attention(hwnd: isize) -> bool {
    let list = ATTENTION.lock();
    !list.is_empty() && list.contains(&hwnd)
}

unsafe extern "system" fn hook_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let hook = SHELL_HOOK.load(Ordering::Relaxed);
    if hook != 0 && msg == hook {
        HOOK_EVENTS.fetch_add(1, Ordering::Relaxed);
        let code = wparam.0 as u32;
        HOOK_CODES.fetch_or(1 << ((code & 0xF) + if code & HSHELL_HIGHBIT != 0 { 16 } else { 0 }), Ordering::Relaxed);
        const HSHELL_FLASH: u32 = HSHELL_REDRAW | HSHELL_HIGHBIT;
        const HSHELL_RUDEAPPACTIVATED: u32 = HSHELL_WINDOWACTIVATED | HSHELL_HIGHBIT;
        let window = lparam.0;
        let mut list = ATTENTION.lock();
        match wparam.0 as u32 {
            HSHELL_FLASH => {
                HOOK_FLASHES.fetch_add(1, Ordering::Relaxed);
                if GetForegroundWindow() != hwnd_of(window) && !list.contains(&window) && list.len() < 64 {
                    list.push(window);
                }
            }
            // Al pasar a primer plano o cerrarse deja de pedirla.
            HSHELL_WINDOWACTIVATED | HSHELL_RUDEAPPACTIVATED | HSHELL_WINDOWDESTROYED => list.retain(|other| *other != window),
            _ => {}
        }
        drop(list);
        match code {
            HSHELL_WINDOWACTIVATED | HSHELL_RUDEAPPACTIVATED => identity::activated(window),
            HSHELL_WINDOWDESTROYED => identity::forget(window),
            _ => {}
        }
        watch::from_shell(code);
        return LRESULT(0);
    }
    // Pantallas que se enchufan, cambian de tamaño o de escala.
    if msg == WM_DISPLAYCHANGE || (msg == WM_SETTINGCHANGE && wparam.0 as u32 == SPI_SETWORKAREA.0) {
        notice(crate::platform::notice::WINDOWS);
    }
    if msg == WM_DEVICECHANGE && crate::platform::is_shell() {
        drives::device_changed(wparam.0 as u32, lparam.0);
        return LRESULT(1);
    }
    // Como gestor de tareas del sistema, la orden "abre el menú de inicio" puede llegar aquí
    // en lugar de a la ventana de shell.
    if msg == WM_SYSCOMMAND && (wparam.0 & 0xFFF0) as u32 == SC_TASKLIST {
        TASKLIST.fetch_add(1, Ordering::Relaxed);
        fire_menu_key(true);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Sin Explorer no hay "ventana del gestor de tareas", y sin ella Windows no avisa de las
/// ventanas que piden atención (ni de parte de lo demás). Es lo que hace la barra de Explorer
/// al registrarse. La función existe en user32 pero no está documentada: se busca al vuelo.
unsafe fn become_task_manager(hwnd: HWND) -> bool {
    let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return false };
    let Some(address) = GetProcAddress(user32, windows::core::s!("SetTaskmanWindow")) else { return false };
    let set_taskman_window: unsafe extern "system" fn(HWND) -> BOOL = std::mem::transmute(address);
    set_taskman_window(hwnd).as_bool()
}

static TASKMAN: AtomicBool = AtomicBool::new(false);

/// ¿Se ha registrado LightDesktop como gestor de tareas del sistema? (Solo en modo shell.)
pub fn is_task_manager() -> bool {
    TASKMAN.load(Ordering::Relaxed)
}

/// Una ventana invisible a la que Windows avisa de lo que pasa con las demás. Es lo que usa la
/// barra de tareas; vale igual con Explorer en marcha que sin él. En modo shell (`shell`) ocupa
/// además el puesto de gestor de tareas, que Explorer ha dejado libre.
unsafe fn create_hook_window(shell: bool) -> bool {
    let Ok(module) = GetModuleHandleW(None) else { return false };
    let instance = HINSTANCE(module.0);
    let class = w!("LightDesktop.ShellHook");
    let definition = WNDCLASSW { lpfnWndProc: Some(hook_proc), hInstance: instance, lpszClassName: class, ..Default::default() };
    if RegisterClassW(&definition) == 0 {
        return false;
    }
    let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW, class, PCWSTR::null(), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None) else { return false };
    SHELL_HOOK.store(RegisterWindowMessageW(w!("SHELLHOOK")), Ordering::Relaxed);
    if shell {
        TASKMAN.store(become_task_manager(hwnd), Ordering::Relaxed);
        drives::start_drives();
    }
    RegisterShellHookWindow(hwnd).as_bool()
}

const ID_CTRL_ESC: usize = 3;
const ID_ALT_TAB: usize = 4;
const ID_ALT_SHIFT_TAB: usize = 5;
const ID_ALT_ESC: usize = 6;
const ID_WIN_LEFT: usize = 100;
const ID_WIN_RIGHT: usize = 101;

type Combo = (usize, Hotkey, HOT_KEY_MODIFIERS, u32);

/// Las teclas de cada atajo de la tabla.
fn combos(id: &str) -> Vec<Combo> {
    let win = |id: usize, hotkey: Hotkey, key: u32| vec![(id, hotkey, MOD_WIN, key)];
    match id {
        "director" => vec![(1, Hotkey::Director, MOD_CONTROL | MOD_ALT, VK_SPACE.0 as u32)],
        shortcuts::EMERGENCY => vec![(2, Hotkey::Emergency, MOD_CONTROL | MOD_ALT | MOD_SHIFT, 'E' as u32)],
        "switch" => vec![(ID_ALT_TAB, Hotkey::Switch(1), MOD_ALT, VK_TAB.0 as u32), (ID_ALT_SHIFT_TAB, Hotkey::Switch(-1), MOD_ALT | MOD_SHIFT, VK_TAB.0 as u32)],
        // La tecla Windows sola: "Win + ella misma". Se confirma al soltarla (ver `win_tap`). Las
        // flechas y el espacio se los reserva Windows, aunque sin Explorer no hace nada con ellos, y
        // no se dejan registrar: se atienden en el mismo sitio.
        shortcuts::WIN | "snap" | "language" => vec![(ID_WIN_LEFT, Hotkey::Director, MOD_WIN, VK_LWIN.0 as u32), (ID_WIN_RIGHT, Hotkey::Director, MOD_WIN, VK_RWIN.0 as u32)],
        "run" => win(10, Hotkey::Run, 'R' as u32),
        "files" => win(11, Hotkey::Files, 'E' as u32),
        "desktop" => win(12, Hotkey::ShowDesktop, 'D' as u32),
        "minimize" => win(13, Hotkey::MinimizeAll, 'M' as u32),
        "settings" => win(14, Hotkey::Settings, 'I' as u32),
        "system" => win(15, Hotkey::System, VK_PAUSE.0 as u32),
        shortcuts::LOCK => win(16, Hotkey::Lock, 'L' as u32),
        "windows" => win(17, Hotkey::Windows, VK_TAB.0 as u32),
        "clipboard" => win(18, Hotkey::Clipboard, 'V' as u32),
        "capture" => vec![(20, Hotkey::Capture, MOD_WIN | MOD_SHIFT, 'S' as u32)],
        "numbers" => (1..=9).map(|n| (20 + n, Hotkey::Number(n), MOD_WIN, '0' as u32 + n as u32)).collect(),
        _ => Vec::new(),
    }
}

/// Registra los atajos que se quieren y apunta cómo ha ido cada uno.
unsafe fn register(keys: &Keys) -> Vec<(usize, Hotkey)> {
    let mut tried: Vec<(usize, Hotkey, bool)> = Vec::new();
    let mut try_combo = |(id, hotkey, modifiers, key): Combo| {
        if let Some((_, _, ok)) = tried.iter().find(|(known, _, _)| *known == id) {
            return *ok;
        }
        let ok = RegisterHotKey(None, id as i32, modifiers | MOD_NOREPEAT, key).is_ok();
        tried.push((id, hotkey, ok));
        ok
    };
    let mut report = Vec::new();
    for row in SHORTCUTS.iter().filter(|row| keys.wants(row.id)) {
        let combos = combos(row.id);
        let hotkey = match row.id {
            "snap" => Hotkey::Snap(Arrow::Left),
            "language" => Hotkey::Language,
            _ => combos[0].1,
        };
        // Sin parar en el primero que falle: los demás pueden valer.
        let failed = combos.into_iter().filter(|combo| !try_combo(*combo)).count();
        report.push(Registered { id: row.id, keys: row.keys, hotkey, ok: failed == 0 });
    }
    if keys.shell && keys.wants(shortcuts::WIN) {
        // Normalmente falla: Windows lo reserva para la ventana de shell, y se lo entrega como un
        // mensaje (ver `watch_tasklist`).
        try_combo((ID_CTRL_ESC, Hotkey::Director, MOD_CONTROL, VK_ESCAPE.0 as u32));
    }
    WIN_ACTS.store(keys.wants(shortcuts::WIN), Ordering::Relaxed);
    SNAP_ACTS.store(keys.wants("snap"), Ordering::Relaxed);
    LANGUAGE_ACTS.store(keys.wants("language"), Ordering::Relaxed);
    *REPORT.lock() = report;
    tried.into_iter().filter(|(_, _, ok)| *ok).map(|(id, hotkey, _)| (id, hotkey)).collect()
}

/// Un hilo propio atiende los atajos, aparte de la interfaz: la salida de emergencia del modo
/// shell tiene que responder aunque la interfaz esté colgada.
///
/// Con Explorer en marcha solo hay Ctrl+Alt+Espacio y, si se pide, la tecla Windows sola. En modo
/// shell se añaden los que Explorer atendía. No hay gancho de teclado global: todo son atajos
/// registrados, que no cuestan nada mientras no se pulsan.
///
/// El mismo hilo recibe los avisos de ventanas que piden atención.
pub fn spawn_hotkey_listener(shell: bool, on: impl Fn(Hotkey) + Send + Sync + 'static) {
    *SINK.lock() = Some(Arc::new(on));
    let _ = std::thread::Builder::new().name("ld-hotkey".into()).spawn(move || unsafe {
        create_hook_window(shell);
        if shell {
            watch_drags();
        }
        // Casi siempre está dormido; cuando despierta, que nadie se le adelante.
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        // Primero se da a conocer y luego lee: así un cambio que llegue entretanto no se pierde.
        LISTENER.store(GetCurrentThreadId(), Ordering::SeqCst);
        let wanted = || KEYS.lock().clone().unwrap_or_default();
        let mut registered = register(&wanted());
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_TIMER && msg.hwnd.is_invalid() {
                drag_tick();
                continue;
            }
            if msg.message == WM_RELOAD && msg.hwnd.is_invalid() {
                for (id, _) in &registered {
                    let _ = UnregisterHotKey(None, *id as i32);
                }
                registered = register(&wanted());
                continue;
            }
            if msg.message != WM_HOTKEY {
                // Los avisos de ventanas llegan a la ventana del gancho.
                DispatchMessageW(&msg);
                continue;
            }
            let id = msg.wParam.0;
            if id == ID_ALT_TAB || id == ID_ALT_SHIFT_TAB {
                switch_while_alt_is_down(if id == ID_ALT_TAB { 1 } else { -1 }, &registered);
                continue;
            }
            if id == ID_WIN_LEFT || id == ID_WIN_RIGHT {
                WIN_DOWN.fetch_add(1, Ordering::Relaxed);
                if (!shell && !hush_start()) || !win_tap() {
                    continue;
                }
                WIN_TAPS.fetch_add(1, Ordering::Relaxed);
            }
            // La tecla Windows y Ctrl+Esc llegan además como orden de menú a la ventana de shell.
            if id == ID_WIN_LEFT || id == ID_WIN_RIGHT || id == ID_CTRL_ESC {
                fire_menu_key(false);
            } else if let Some((_, hotkey)) = registered.iter().find(|(registered_id, _)| *registered_id == id) {
                fire(*hotkey);
            }
        }
    });
}

/// Una tecla que ningún programa usa.
const NOBODYS_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// Con Explorer, la tecla Windows sola abre su menú Inicio al soltarla... salvo que entretanto se
/// haya pulsado otra. Se pulsa una sin dueño: Inicio no sale, y Win+letra sigue como siempre.
/// `false` si no se ha llegado a tiempo o no se puede (con un programa de administrador delante):
/// entonces la pulsación es de Windows y aquí no se hace nada.
unsafe fn hush_start() -> bool {
    let down = |key: VIRTUAL_KEY| GetAsyncKeyState(key.0 as i32) < 0;
    GetAsyncKeyState(NOBODYS_KEY.0 as i32); // borra la marca de la vez anterior
    (down(VK_LWIN) || down(VK_RWIN)) && send_chord(&[NOBODYS_KEY]) && GetAsyncKeyState(NOBODYS_KEY.0 as i32) != 0
}

/// La tecla Windows acaba de bajar. Devuelve `true` si se suelta sin haber tocado nada más: eso
/// es "la tecla Windows sola". Si entra otra tecla es una combinación (Win+R…) y la atiende su
/// propio atajo. Solo se mira el teclado mientras la tecla está pulsada.
unsafe fn win_tap() -> bool {
    // Con la marca de "pulsada desde la última vez" cuentan también los toques más cortos que un
    // repaso: hay programas que mandan Win+N de golpe.
    let touched = |key: i32| GetAsyncKeyState(key) != 0;
    let down = |key: i32| GetAsyncKeyState(key) < 0;
    let is_win = |key: i32| key == VK_LWIN.0 as i32 || key == VK_RWIN.0 as i32;
    // Lo que ya estuviera pulsado (o un teclado raro diga que lo está) no cuenta: con otra tecla
    // de por medio Windows ni siquiera habría avisado de la tecla Windows.
    let mut before = [false; 256];
    for key in 1..255 {
        before[key as usize] = !is_win(key) && down(key);
    }
    let started = Instant::now();
    loop {
        let released = !down(VK_LWIN.0 as i32) && !down(VK_RWIN.0 as i32);
        if let Some(other) = (1..255).find(|key| !is_win(*key) && !before[*key as usize] && touched(*key)) {
            // Que ha habido otra tecla, no cuál.
            WIN_BROKEN_BY.store(1, Ordering::Relaxed);
            if arrow_of(other).is_some() && SNAP_ACTS.load(Ordering::Relaxed) {
                snap_while_win_is_down();
            } else if other == VK_SPACE.0 as i32 && LANGUAGE_ACTS.load(Ordering::Relaxed) {
                language_while_win_is_down();
            }
            return false;
        }
        if released {
            // Un Win+R tan corto que ya ha terminado al llegar aquí: su atajo está esperando turno.
            let mut msg = MSG::default();
            return !PeekMessageW(&mut msg, None, WM_HOTKEY, WM_HOTKEY, PM_NOREMOVE).as_bool();
        }
        // Mantenerla mucho rato tampoco cuenta: se usa así para pensárselo o para Win+algo.
        if started.elapsed() > Duration::from_secs(3) {
            WIN_BROKEN_BY.store(0xFFFF, Ordering::Relaxed);
            return false;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// Alt+Tab, desde el primer toque hasta soltar Alt. Los siguientes toques llegan como el mismo
/// atajo; las flechas, Esc y la propia Alt se miran aquí porque el selector no tiene el foco.
unsafe fn switch_while_alt_is_down(first: i32, registered: &[(usize, Hotkey)]) {
    let down = |key: VIRTUAL_KEY| GetAsyncKeyState(key.0 as i32) < 0;
    let keys = [(VK_RIGHT, 1), (VK_DOWN, 1), (VK_LEFT, -1), (VK_UP, -1)];
    let mut held = keys.map(|(key, _)| down(key));
    // Esc con Alt pulsada es además un atajo de Windows (manda la ventana al fondo): mientras el
    // selector está abierto es suyo, y si aun así cambia algo, se deja como estaba.
    let origin = GetForegroundWindow();
    let owned = RegisterHotKey(None, ID_ALT_ESC as i32, MOD_ALT | MOD_NOREPEAT, VK_ESCAPE.0 as u32).is_ok();
    let release = || {
        if owned {
            let _ = UnregisterHotKey(None, ID_ALT_ESC as i32);
        }
    };
    let cancel = || {
        release();
        fire(Hotkey::SwitchCancel);
        std::thread::sleep(Duration::from_millis(60));
        if GetForegroundWindow() != origin && IsWindow(Some(origin)).as_bool() {
            let _ = SetForegroundWindow(origin);
        }
    };
    fire(Hotkey::Switch(first));
    let started = Instant::now();
    while down(VK_MENU) && started.elapsed() < Duration::from_secs(60) {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE).as_bool() {
            match msg.wParam.0 {
                ID_ALT_TAB => fire(Hotkey::Switch(1)),
                ID_ALT_SHIFT_TAB => fire(Hotkey::Switch(-1)),
                ID_ALT_ESC => return cancel(),
                // Otro atajo (la salida de emergencia, por ejemplo): manda él.
                id => {
                    release();
                    fire(Hotkey::SwitchCancel);
                    if let Some((_, hotkey)) = registered.iter().find(|(known, _)| *known == id) {
                        fire(*hotkey);
                    }
                    return;
                }
            }
        }
        if down(VK_ESCAPE) {
            return cancel();
        }
        for (at, (key, step)) in keys.iter().enumerate() {
            let now = down(*key);
            if now && !held[at] {
                fire(Hotkey::Switch(*step));
            }
            held[at] = now;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    release();
    fire(Hotkey::SwitchEnd);
}

fn arrow_of(key: i32) -> Option<Arrow> {
    ARROWS.iter().find(|(code, _)| *code == key).map(|(_, arrow)| *arrow)
}

const ARROWS: [(i32, Arrow); 4] =
    [(VK_LEFT.0 as i32, Arrow::Left), (VK_RIGHT.0 as i32, Arrow::Right), (VK_UP.0 as i32, Arrow::Up), (VK_DOWN.0 as i32, Arrow::Down)];

/// Win+Espacio: tantos idiomas como veces se pulse el espacio antes de soltar la tecla Windows. En
/// algunos equipos lo sigue atendiendo Windows aunque no esté Explorer: si al soltarla ya ha cambiado
/// él, aquí no se toca.
unsafe fn language_while_win_is_down() {
    let down = |key: VIRTUAL_KEY| GetAsyncKeyState(key.0 as i32) < 0;
    let layout = || GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
    let before = layout();
    let started = Instant::now();
    let (mut times, mut held) = (1, true);
    while (down(VK_LWIN) || down(VK_RWIN)) && started.elapsed() < Duration::from_secs(30) {
        let now = down(VK_SPACE);
        times += (now && !held) as u32;
        held = now;
        std::thread::sleep(Duration::from_millis(8));
    }
    std::thread::sleep(Duration::from_millis(150));
    if layout() == before {
        for _ in 0..times {
            fire(Hotkey::Language);
            // A la ventana le tiene que dar tiempo a cambiar antes de pedirle el siguiente.
            std::thread::sleep(Duration::from_millis(60));
        }
    }
}

/// Un paso por cada flecha que se pulse mientras siga bajada la tecla Windows. Con cualquier otra
/// tecla lo deja: será otro atajo, que espera en la cola de este mismo hilo.
unsafe fn snap_while_win_is_down() {
    let down = |key: i32| GetAsyncKeyState(key) < 0;
    let started = Instant::now();
    let mut held = [false; 4];
    while (down(VK_LWIN.0 as i32) || down(VK_RWIN.0 as i32)) && started.elapsed() < Duration::from_secs(30) {
        for (at, (key, arrow)) in ARROWS.iter().enumerate() {
            let now = down(*key);
            if now && !held[at] {
                fire(Hotkey::Snap(*arrow));
            }
            held[at] = now;
        }
        if ('0' as i32..='Z' as i32).any(down) {
            return;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

// ---------------------------------------------------------------------------
// Ejecutar, archivos, configuración, enseñar el escritorio
// ---------------------------------------------------------------------------

static RUN_OPEN: AtomicBool = AtomicBool::new(false);

/// El cuadro "Ejecutar" de Windows. Vive en shell32 (no en Explorer), así que sigue ahí.
pub fn run_dialog() {
    if RUN_OPEN.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new().name("ld-run".into()).spawn(|| unsafe {
        com_init();
        if let Ok(shell32) = LoadLibraryW(w!("shell32.dll")) {
            // Sin nombre público: se exporta por número (61) desde siempre.
            if let Some(entry) = GetProcAddress(shell32, PCSTR(61usize as *const u8)) {
                let run_file_dlg: unsafe extern "system" fn(HWND, HICON, PCWSTR, PCWSTR, PCWSTR, u32) = std::mem::transmute(entry);
                run_file_dlg(HWND::default(), HICON::default(), PCWSTR::null(), PCWSTR::null(), PCWSTR::null(), 0);
            }
        }
        RUN_OPEN.store(false, Ordering::SeqCst);
    });
    if spawned.is_err() {
        RUN_OPEN.store(false, Ordering::SeqCst);
        return;
    }
    // Quien recibe el atajo tiene permiso para traer ventanas al frente; el hilo del cuadro, no.
    unsafe {
        let own = GetCurrentProcessId();
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(25));
            let dialog = visible_zorder().into_iter().find(|hwnd| pid_of(*hwnd) == own && class_of(*hwnd) == "#32770");
            if let Some(dialog) = dialog {
                let _ = SetForegroundWindow(dialog);
                break;
            }
        }
    }
}

/// El gestor de archivos elegido en Ajustes; vacío, el de Windows.
static FILE_MANAGER: Mutex<String> = Mutex::new(String::new());

pub fn set_file_manager(program: &str) {
    *FILE_MANAGER.lock() = program.trim().to_string();
}

/// Abre `folder` (o el programa sin más) con el gestor elegido. Falso si no hay ninguno, si ya no
/// está instalado o si no arranca: entonces lo hace el de Windows.
pub(super) fn open_with_manager(folder: Option<&str>) -> bool {
    let program = FILE_MANAGER.lock().clone();
    if program.is_empty() || !crate::platform::is_shell() || !Path::new(&program).is_file() {
        return false;
    }
    if folder.map_or(false, |folder| !Path::new(folder).is_dir()) {
        return false;
    }
    unsafe { shell_open(&program, folder.map(startup::quoted).as_deref()) }
}

/// Abre el gestor de archivos: el elegido o el Explorador.
pub fn open_files() -> bool {
    open_with_manager(None) || open_explorer()
}

/// El Explorador de archivos en "Este equipo". Siempre con una carpeta: sin argumentos y sin otro
/// shell en la sesión, `explorer.exe` intentaría convertirse en el shell.
pub(super) fn open_explorer() -> bool {
    unsafe { shell_open("explorer.exe", Some(crate::platform::THIS_PC)) }
}

/// ¿Esto lanzaría `explorer.exe` a secas?
pub(super) unsafe fn is_bare_explorer(launch: &Launch) -> bool {
    let is_explorer = |path: &str| Path::new(path).file_name().map_or(false, |name| name.to_string_lossy().eq_ignore_ascii_case("explorer.exe"));
    match launch {
        Launch::AppsFolder(id) => id.eq_ignore_ascii_case("Microsoft.Windows.Explorer"),
        Launch::Path(path) if path.to_ascii_lowercase().ends_with(".lnk") => {
            let (target, arguments) = resolve_link_with_arguments(Path::new(path));
            is_explorer(&target) && arguments.trim().is_empty()
        }
        Launch::Path(path) => is_explorer(path),
        Launch::Url(_) | Launch::Toolkit => false,
    }
}

/// La Configuración de Windows.
pub fn open_windows_settings() -> bool {
    open_settings("ms-settings:")
}

/// Una página de la Configuración de Windows. Como shell, su panel clásico: la moderna no se abre.
pub fn open_settings(uri: &str) -> bool {
    if !crate::platform::is_shell() {
        return unsafe { shell_open(uri, None) };
    }
    match crate::platform::classic_panel(uri) {
        Some("") => unsafe { shell_open("control.exe", None) },
        Some(panel) => unsafe { shell_open("control.exe", Some(panel)) },
        None => false,
    }
}

/// Abre una app de la Store hablando directamente con el activador de Windows. Por
/// `shell:AppsFolder`, sin Explorer, la llamada no vuelve nunca.
pub(super) fn activate_app(id: &str) -> bool {
    com_init();
    unsafe {
        let manager: windows::core::Result<IApplicationActivationManager> = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER);
        manager.and_then(|m| m.ActivateApplication(&HSTRING::from(id), PCWSTR::null(), AO_NONE)).is_ok()
    }
}

// ---------------------------------------------------------------------------
// Acoplar ventanas (Win+flechas)
// ---------------------------------------------------------------------------

struct Snapped {
    hwnd: isize,
    place: Place,
    /// Cómo se dejó: si ya no está así, es que alguien la ha movido y vuelve a ser libre.
    rect: RECT,
    before: RECT,
}

static SNAPPED: Mutex<Vec<Snapped>> = Mutex::new(Vec::new());

/// Mueve la ventana activa a donde diga la flecha.
pub fn snap_window(arrow: Arrow) {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        // Ni la barra ni el Director, ni un juego a pantalla completa: solo ventanas que se dejan estirar.
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if hwnd.is_invalid() || pid == GetCurrentProcessId() || style & WS_THICKFRAME.0 == 0 {
            return;
        }
        let mut now = RECT::default();
        if GetWindowRect(hwnd, &mut now).is_err() {
            return;
        }
        let mut list = SNAPPED.lock();
        list.retain(|s| IsWindow(Some(hwnd_of(s.hwnd))).as_bool());
        let key = hwnd.0 as isize;
        let known = list.iter().position(|s| s.hwnd == key).map(|at| list.remove(at));
        let (place, before) = match known {
            _ if IsZoomed(hwnd).as_bool() => {
                let mut placement = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let _ = GetWindowPlacement(hwnd, &mut placement);
                (Place::Max, known_before(&known).unwrap_or(placement.rcNormalPosition))
            }
            Some(s) if s.rect == now => (s.place, s.before),
            _ => (Place::Free, now),
        };
        let next = place.after(arrow);
        settle(&mut list, hwnd, now, place, next, before, MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST));
    }
}

/// Lleva la ventana de `place` a `next` en ese monitor y recuerda cómo estaba.
unsafe fn settle(list: &mut Vec<Snapped>, hwnd: HWND, now: RECT, place: Place, next: Place, before: RECT, monitor: HMONITOR) {
    let key = hwnd.0 as isize;
    let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    let put = |r: RECT| {
        let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
    };
    match next {
        Place::Max => {
            let _ = ShowWindowAsync(hwnd, SW_MAXIMIZE);
            if place != Place::Free {
                list.push(Snapped { hwnd: key, place, rect: now, before });
            }
        }
        Place::Min => {
            let _ = ShowWindowAsync(hwnd, SW_MINIMIZE);
        }
        Place::Free => {
            if place == Place::Max {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            }
            put(before);
        }
        half => {
            if place == Place::Max {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            }
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let work = info.rcWork;
            let Some([left, top, right, bottom]) = half.rect([work.left, work.top, work.right, work.bottom]) else { return };
            // Las ventanas llevan un borde invisible: sin descontarlo quedaría un hueco entre dos mitades.
            let mut seen = RECT::default();
            let size = std::mem::size_of::<RECT>() as u32;
            let edge = if place != Place::Max && DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut seen as *mut RECT as *mut c_void, size).is_ok() {
                [seen.left - now.left, now.right - seen.right, now.bottom - seen.bottom].map(|v| v.clamp(0, 20))
            } else {
                let border = GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER) - 1;
                [border.clamp(0, 20); 3]
            };
            let target = RECT { left: left - edge[0], top, right: right + edge[1], bottom: bottom + edge[2] };
            put(target);
            list.push(Snapped { hwnd: key, place: half, rect: target, before });
        }
    }
}

// ---------------------------------------------------------------------------
// Acoplar ventanas arrastrándolas a un borde
// ---------------------------------------------------------------------------

struct Drag {
    hwnd: isize,
    start: RECT,
    /// Estaba maximizada: al arrastrarla Windows le devuelve su tamaño, y eso no es estirarla.
    zoomed: bool,
}

static DRAG: Mutex<Option<Drag>> = Mutex::new(None);
/// El rectángulo que enseña dónde va a caer, mientras se arrastra.
static HINT: AtomicIsize = AtomicIsize::new(0);
static DRAG_TIMER: AtomicUsize = AtomicUsize::new(0);

/// Pide a Windows que avise cuando empieza y cuando acaba de moverse una ventana. Entre medias no
/// hay nada en marcha; solo durante el arrastre se mira el ratón, veinte veces por segundo.
unsafe fn watch_drags() {
    let _ = SetWinEventHook(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND, None, Some(on_drag), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
}

/// ¿Quiere el usuario que las ventanas se acoplen? (Configuración › Multitarea.)
unsafe fn arranging_enabled() -> bool {
    let mut on = windows::core::BOOL(1);
    let _ = SystemParametersInfoW(SPI_GETWINARRANGING, 0, Some(&mut on as *mut _ as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    on.as_bool()
}

unsafe extern "system" fn on_drag(_hook: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, _child: i32, _thread: u32, _time: u32) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    if event == EVENT_SYSTEM_MOVESIZESTART {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let mut start = RECT::default();
        if style & WS_THICKFRAME.0 == 0 || GetWindowRect(hwnd, &mut start).is_err() || !arranging_enabled() {
            return;
        }
        *DRAG.lock() = Some(Drag { hwnd: hwnd.0 as isize, start, zoomed: IsZoomed(hwnd).as_bool() });
        // El de antes sigue en marcha si aquel programa murió a mitad del arrastre.
        let _ = KillTimer(None, DRAG_TIMER.swap(SetTimer(None, 0, 50, None), Ordering::Relaxed));
        return;
    }
    let _ = KillTimer(None, DRAG_TIMER.swap(0, Ordering::Relaxed));
    show_hint(None);
    let Some(drag) = DRAG.lock().take().filter(|d| d.hwnd == hwnd.0 as isize) else { return };
    let Some((now, target)) = drop_target(&drag) else { return };
    let mut list = SNAPPED.lock();
    list.retain(|s| IsWindow(Some(hwnd_of(s.hwnd))).as_bool());
    let known = list.iter().position(|s| s.hwnd == drag.hwnd).map(|at| list.remove(at)).filter(|s| s.rect == drag.start);
    match (target, known) {
        (Some((next, monitor)), known) => {
            // Lo que recuperará al soltarse: su tamaño de antes de acoplarla.
            let free = if drag.zoomed { now } else { drag.start };
            settle(&mut list, hwnd, now, Place::Free, next, known.map_or(free, |s| s.before), monitor);
        }
        // Se la han llevado de su mitad: vuelve a su tamaño, debajo del ratón.
        (None, Some(s)) => {
            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            let (width, height) = (s.before.right - s.before.left, s.before.bottom - s.before.top);
            let across = (cursor.x - now.left) as f32 / (now.right - now.left).max(1) as f32;
            let left = cursor.x - (width as f32 * across.clamp(0.0, 1.0)) as i32;
            let _ = SetWindowPos(hwnd, None, left, now.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
        (None, None) => {}
    }
}

/// Cómo está la ventana que se arrastra y dónde caería si se soltara ahora. `None` si no se está
/// moviendo: la están estirando, o se ha cancelado con Esc.
unsafe fn drop_target(drag: &Drag) -> Option<(RECT, Option<(Place, HMONITOR)>)> {
    let mut now = RECT::default();
    GetWindowRect(hwnd_of(drag.hwnd), &mut now).ok()?;
    let size = |r: &RECT| (r.right - r.left, r.bottom - r.top);
    if now == drag.start || (size(&now) != size(&drag.start) && !drag.zoomed) {
        return None;
    }
    let mut cursor = POINT::default();
    GetCursorPos(&mut cursor).ok()?;
    let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(monitor, &mut info).as_bool() {
        return None;
    }
    let screen = info.rcMonitor;
    let place = Place::at_edge([cursor.x, cursor.y], [screen.left, screen.top, screen.right, screen.bottom], info.rcWork.top);
    Some((now, place.map(|place| (place, monitor))))
}

/// Durante el arrastre: enseña el hueco en el que caería.
unsafe fn drag_tick() {
    if DRAG.lock().as_ref().is_none_or(|drag| !IsWindow(Some(hwnd_of(drag.hwnd))).as_bool()) {
        // Su programa ha muerto a mitad del arrastre: no va a llegar el aviso de que ha acabado.
        *DRAG.lock() = None;
        let _ = KillTimer(None, DRAG_TIMER.swap(0, Ordering::Relaxed));
        return show_hint(None);
    }
    let target = DRAG.lock().as_ref().and_then(|drag| drop_target(drag)).and_then(|(_, target)| target);
    show_hint(target.and_then(|(place, monitor)| {
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let work = [info.rcWork.left, info.rcWork.top, info.rcWork.right, info.rcWork.bottom];
        if place == Place::Max { Some(work) } else { place.rect(work) }
    }));
}

/// Una ventana lisa, translúcida y que no recibe el ratón. Es de este mismo hilo.
unsafe fn show_hint(at: Option<[i32; 4]>) {
    let mut hwnd = hwnd_of(HINT.load(Ordering::Relaxed));
    let Some([left, top, right, bottom]) = at else {
        if !hwnd.is_invalid() {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        return;
    };
    if hwnd.is_invalid() {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = w!("LightDesktop.Hueco");
        let brush = CreateSolidBrush(COLORREF(0x00D0_E76E));
        let definition = WNDCLASSW { lpfnWndProc: Some(hint_proc), hInstance: HINSTANCE(module.0), lpszClassName: class, hbrBackground: brush, ..Default::default() };
        RegisterClassW(&definition);
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        let Ok(new) = CreateWindowExW(ex, class, w!("LightDesktop Hueco"), WS_POPUP, 0, 0, 0, 0, None, None, Some(HINSTANCE(module.0)), None) else { return };
        let _ = SetLayeredWindowAttributes(new, COLORREF(0), 70, LWA_ALPHA);
        HINT.store(new.0 as isize, Ordering::Relaxed);
        hwnd = new;
    }
    const MARGIN: i32 = 6;
    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), left + MARGIN, top + MARGIN, right - left - 2 * MARGIN, bottom - top - 2 * MARGIN, SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

unsafe extern "system" fn hint_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, message, wparam, lparam)
}

fn known_before(known: &Option<Snapped>) -> Option<RECT> {
    known.as_ref().map(|s| s.before)
}

/// Ventanas que escondió el último "enseñar el escritorio", de arriba abajo.
static SHOWN_DESKTOP: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// Minimiza todas las ventanas. Devuelve las que ha minimizado, de arriba abajo.
pub fn minimize_all() -> Vec<isize> {
    let open: Vec<isize> = snapshot().windows.into_iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
    unsafe {
        for hwnd in &open {
            let _ = ShowWindowAsync(hwnd_of(*hwnd), SW_SHOWMINNOACTIVE);
        }
    }
    open
}

/// Win+D: esconde todo y, si se repite sin haber abierto nada entre medias, lo devuelve.
pub fn toggle_show_desktop() {
    let mut hidden = SHOWN_DESKTOP.lock();
    let anything_open = snapshot().windows.iter().any(|w| !w.minimized);
    if anything_open || hidden.is_empty() {
        drop(hidden);
        let minimized = minimize_all();
        *SHOWN_DESKTOP.lock() = minimized;
        return;
    }
    unsafe {
        // De abajo arriba, para que cada una quede donde estaba.
        for hwnd in hidden.drain(..).rev() {
            let hwnd = hwnd_of(hwnd);
            if IsWindow(Some(hwnd)).as_bool() && IsIconic(hwnd).as_bool() {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Sesión y energía
// ---------------------------------------------------------------------------

pub fn power_available() -> Vec<PowerAction> {
    unsafe {
        let sleep = IsPwrSuspendAllowed();
        let hibernate = IsPwrHibernateAllowed();
        PowerAction::ALL
            .into_iter()
            .filter(|action| match action {
                PowerAction::Sleep => sleep,
                PowerAction::Hibernate => hibernate,
                _ => true,
            })
            .collect()
    }
}

/// Apagar y reiniciar piden un privilegio que los programas tienen, pero apagado.
unsafe fn enable_shutdown_privilege() {
    let mut token = HANDLE::default();
    if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
        return;
    }
    let mut luid = LUID::default();
    if LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut luid).is_ok() {
        let privileges = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }] };
        let _ = AdjustTokenPrivileges(token, false, Some(&privileges), 0, None, None);
    }
    let _ = CloseHandle(token);
}

/// Ejecuta la acción. Suspender e hibernar no vuelven hasta que el equipo despierta: quien llame
/// no debe hacerlo desde el hilo de la interfaz.
pub fn power(action: PowerAction) -> Result<(), String> {
    unsafe {
        let planned = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
        let result = match action {
            PowerAction::Lock => LockWorkStation(),
            PowerAction::SignOut => ExitWindowsEx(EWX_LOGOFF, planned),
            PowerAction::Sleep | PowerAction::Hibernate => {
                return if SetSuspendState(action == PowerAction::Hibernate, false, false) { Ok(()) } else { Err("Windows no ha querido suspender el equipo".into()) };
            }
            PowerAction::Restart => {
                enable_shutdown_privilege();
                ExitWindowsEx(EWX_REBOOT, planned)
            }
            PowerAction::ShutDown => {
                enable_shutdown_privilege();
                // Con "inicio rápido" activado, como el botón de apagar de Windows.
                ExitWindowsEx(EWX_SHUTDOWN | EWX_POWEROFF | EWX_HYBRID_SHUTDOWN, planned)
            }
        };
        result.map_err(|err| err.message().to_string())
    }
}

// ---------------------------------------------------------------------------
// Programas de inicio
// ---------------------------------------------------------------------------

const CURRENT_VERSION: &str = "Software\\Microsoft\\Windows\\CurrentVersion";
const CURRENT_VERSION_32: &str = "Software\\Wow6432Node\\Microsoft\\Windows\\CurrentVersion";
const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved";

fn approved_disabled(root: &RegKey, list: &str, name: &str) -> bool {
    root.open_subkey_with_flags(format!("{APPROVED}\\{list}"), KEY_READ)
        .and_then(|key| key.get_raw_value(name))
        .map_or(false, |value| startup::is_disabled(&value.bytes))
}

fn read_run_key(machine: bool, wow64: bool, sub: &str, origin: Origin, approved: Option<&str>, out: &mut Vec<Entry>) {
    let root = RegKey::predef(if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER });
    let base = if wow64 { CURRENT_VERSION_32 } else { CURRENT_VERSION };
    let Ok(key) = root.open_subkey_with_flags(format!("{base}\\{sub}"), KEY_READ) else { return };
    for name in key.enum_values().flatten().map(|(name, _)| name) {
        // El valor por defecto de la clave (sin nombre) no es una entrada.
        if name.is_empty() {
            continue;
        }
        let Ok(command) = key.get_value::<String, _>(&name) else { continue };
        let disabled = approved.map_or(false, |list| approved_disabled(&root, list, &name));
        out.push(Entry { name, command, origin, machine, wow64, disabled });
    }
}

unsafe fn read_startup_folder(machine: bool, out: &mut Vec<Entry>) {
    let Some(folder) = known_folder(if machine { &FOLDERID_CommonStartup } else { &FOLDERID_Startup }) else { return };
    let Ok(files) = std::fs::read_dir(&folder) else { return };
    let root = RegKey::predef(if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER });
    let mut found: Vec<Entry> = files
        .flatten()
        .filter(|file| {
            // Fuera lo oculto y lo del sistema (desktop.ini) y las carpetas.
            file.metadata().map_or(false, |meta| meta.is_file() && meta.file_attributes() & (0x2 | 0x4) == 0)
        })
        .map(|file| {
            let name = file.file_name().to_string_lossy().into_owned();
            let disabled = approved_disabled(&root, "StartupFolder", &name);
            Entry { name, command: file.path().to_string_lossy().into_owned(), origin: Origin::Folder, machine, wow64: false, disabled }
        })
        .collect();
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out.extend(found);
}

/// Todo lo apuntado para arrancar con Windows, en el orden en que se lanzaría. Incluye lo
/// desactivado (marcado). `RunOnce` de la máquina no: no se puede borrar sin ser administrador,
/// y se lanzaría en cada inicio.
pub fn startup_entries() -> Vec<Entry> {
    let mut out = Vec::new();
    for machine in [true, false] {
        read_run_key(machine, false, "Policies\\Explorer\\Run", Origin::Policy, None, &mut out);
        read_run_key(machine, true, "Policies\\Explorer\\Run", Origin::Policy, None, &mut out);
    }
    for machine in [true, false] {
        read_run_key(machine, false, "Run", Origin::Run, Some("Run"), &mut out);
        read_run_key(machine, true, "Run", Origin::Run, Some("Run32"), &mut out);
    }
    read_run_key(false, false, "RunOnce", Origin::RunOnce, None, &mut out);
    read_run_key(false, true, "RunOnce", Origin::RunOnce, None, &mut out);
    unsafe {
        read_startup_folder(true, &mut out);
        read_startup_folder(false, &mut out);
    }
    out
}

/// Enciende o apaga una entrada del usuario con la misma marca que el Administrador de tareas:
/// la entrada sigue apuntada y lo ven igual los dos, él y Explorer.
pub fn startup_set(entry: &Entry, on: bool) -> Result<(), String> {
    if !entry.can_switch() {
        return Err("solo se puede cambiar lo de este usuario".into());
    }
    let list = match (entry.origin, entry.wow64) {
        (Origin::Folder, _) => "StartupFolder",
        (_, true) => "Run32",
        _ => "Run",
    };
    let now = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    let bytes = startup::approval(on, (now.dwHighDateTime as u64) << 32 | now.dwLowDateTime as u64);
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!("{APPROVED}\\{list}")).map_err(|e| e.to_string())?;
    key.set_raw_value(&entry.name, &winreg::RegValue { bytes: bytes.to_vec().into(), vtype: winreg::enums::REG_BINARY }).map_err(|e| e.to_string())
}

const STARTUP_ATOM: PCWSTR = w!("LightDesktop.StartupHasBeenRun");

/// La marca que deja Explorer cuando ya ha lanzado los programas de inicio de la sesión.
fn explorer_startup_marker() -> Option<(String, &'static str)> {
    let mut session = 0u32;
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session).ok()? };
    Some((format!("{CURRENT_VERSION}\\Explorer\\SessionInfo\\{session}"), "StartupHasBeenRun"))
}

/// ¿Se han lanzado ya los programas de inicio en esta sesión? Y quién: Explorer deja una marca en
/// el registro que desaparece al cerrar sesión; la nuestra es además un átomo global, que vive lo
/// que vive la sesión y no toca disco.
pub fn startup_already_run() -> Option<String> {
    unsafe {
        if GlobalFindAtomW(STARTUP_ATOM) != 0 {
            return Some("lightdesktop".into());
        }
    }
    let (session, marker) = explorer_startup_marker()?;
    RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(format!("{session}\\{marker}"), KEY_READ).ok().map(|_| "explorer".to_string())
}

/// Apunta que ya se han lanzado. También con la marca de Explorer: si más tarde toma él el mando
/// (salida de emergencia, caída), no los lanza por segunda vez.
pub fn startup_mark_run() {
    unsafe {
        if GlobalFindAtomW(STARTUP_ATOM) == 0 {
            GlobalAddAtomW(STARTUP_ATOM);
        }
    }
    // Volátil, como la de Explorer: los números de sesión se repiten tras reiniciar, y una marca
    // que sobreviviera dejaría el siguiente inicio de sesión sin programas.
    if let Some((session, marker)) = explorer_startup_marker() {
        let volatile = winreg::enums::REG_OPTION_VOLATILE;
        if let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_options_flags(session, volatile, winreg::enums::KEY_WRITE) {
            let _ = key.create_subkey_with_options_flags(marker, volatile, winreg::enums::KEY_WRITE);
        }
    }
}

/// Lanza una entrada. Las de `RunOnce` se borran antes, como hace Windows, salvo las que
/// empiezan por `!`, que se borran solo si el programa llegó a arrancar.
pub fn startup_launch(entry: &Entry) -> bool {
    let forget = || {
        let base = if entry.wow64 { CURRENT_VERSION_32 } else { CURRENT_VERSION };
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(format!("{base}\\RunOnce"), KEY_SET_VALUE) {
            let _ = key.delete_value(&entry.name);
        }
    };
    com_init();
    let once = entry.origin == Origin::RunOnce && !entry.machine;
    let deferred = entry.name.starts_with('!');
    if once && !deferred {
        forget();
    }
    let (file, arguments) = if entry.origin == Origin::Folder {
        (entry.command.clone(), String::new())
    } else {
        startup::split_command(&startup::expand_env(&entry.command, |name| std::env::var(name).ok()))
    };
    if file.is_empty() {
        return false;
    }
    let folder = Path::new(&file).parent().filter(|parent| parent.is_absolute()).map(|parent| HSTRING::from(parent.as_os_str()));
    let ok = unsafe {
        let file = HSTRING::from(file.as_str());
        let arguments = (!arguments.is_empty()).then(|| HSTRING::from(arguments.as_str()));
        let arguments = arguments.as_ref().map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr()));
        let folder = folder.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr()));
        ShellExecuteW(None, w!("open"), &file, arguments, folder, SW_SHOWNORMAL).0 as isize > 32
    };
    if once && deferred && ok {
        forget();
    }
    ok
}
