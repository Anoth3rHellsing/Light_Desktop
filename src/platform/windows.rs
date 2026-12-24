//! Integración con Windows: barra (AppBar), ventanas, iconos, escaneo de apps y arranque.

use super::{bar_title, desktop_title, sort_monitors, BarLayer, IconImage, Monitor, LAUNCHER_TITLE};
use crate::apps::{stores, Launch, RawApp, Source};
use crate::bell::Fight;
use crate::config::{data_dir, BarPosition};
use crate::state::{desktop_group, shown_name, DesktopItem, ShellSnapshot, WinInfo};
use crate::system::health::{parse_probe_json, Probe};
use crate::system::Battery;
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

mod admin;
mod appbars;
mod apps;
mod bars;
mod capture;
mod clipboard;
mod contextmenu;
mod drag;
mod drives;
mod facts;
mod files;
mod gpu;
mod identity;
mod index;
mod install;
mod jumplist;
mod keyboard;
mod layers;
mod media;
mod net;
mod others;
mod panel;
mod peer;
mod quick;
mod reader;
mod session;
mod shellmode;
mod taskband;
mod taskbar;
mod tray;
mod watch;
pub use admin::{create_admin_dir, is_elevated, is_own_run, own_by_admins, powershell_reader, run_admin, run_admin_job, run_powershell_admin, run_script_admin, toolkit_dir, user_sid, AdminJob, Signal};
pub use appbars::{docked_bars, docked_fullscreen};
pub use apps::*;
pub use bars::*;
pub use capture::capture_area;
pub use clipboard::{clipboard_is, clipboard_put, clipboard_unwatch, clipboard_watch, paste_into, typing_at};
pub use drag::{drag_over, watch_drags};
pub use drives::{discs, drive_left, drive_look, eject, open_drive, take_drive_changes};
pub use facts::*;
pub use files::{clipboard_has_files, clipboard_mark, clipboard_text, desktop_can_undo, desktop_do, desktop_dropped, desktop_items, desktop_keys, desktop_last, desktop_over, desktop_refresh, desktop_spots, drag_out, pick_image, watch_desktop};
pub use gpu::GpuProbe;
pub use index::{open_with_args, recent_folder, search_index, user_folders};
pub use install::*;
pub use jumplist::{jump_list, jump_open};
pub use keyboard::{language, next_language};
use keyboard::send_chord;
pub use layers::*;
pub use media::*;
pub use net::{http_get, set_update_token, update_token, wait_for_exit};
pub use others::*;
pub use panel::*;
pub use peer::own_client;
pub use quick::*;
pub use reader::{reader_active, reader_requests, reader_update, reader_wake};
pub use session::{close_explorer, close_running, watch_session_end};
pub use shellmode::*;
pub use taskband::window_badge;
pub use taskbar::*;
pub use tray::{tray_active, tray_balloon_click, tray_click, tray_hover, tray_icon_image, tray_icons, tray_prune, tray_set_rects, tray_start, tray_stop, tray_take_balloons};
pub use watch::{notice, notice_counts, notices, take_notices, wait_notice, watch_order, watch_taskbar, watch_windows};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const APPBAR_CALLBACK: u32 = WM_APP + 77;

fn hwnd_of(value: isize) -> HWND {
    HWND(value as *mut c_void)
}

fn id_of(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

fn wide(text: &str) -> Vec<u16> {
    std::ffi::OsStr::new(text).encode_wide().chain(std::iter::once(0)).collect()
}

unsafe fn pwstr_take(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let text = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const c_void));
    text
}

/// Inicializa COM en el hilo actual (cada hilo que use el shell lo necesita).
fn com_init() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

pub fn init() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Si nos lanzan desde una terminal, escribimos en ella (somos una app sin consola).
pub fn attach_console() {
    unsafe {
        let _ = windows::Win32::System::Console::AttachConsole(windows::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
}

pub fn show_error(message: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(message), w!("LightDesktop"), MB_OK | MB_ICONERROR);
    }
}

/// Si se cae por algo que no es nuestro (la gráfica, una extensión del explorador), la barra de
/// Windows tampoco puede quedarse escondida: otro proceso la devuelve cuando este ha terminado.
pub fn restore_after_crash() {
    use windows::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
    // La orden se prepara ahora: al caerse, la memoria puede estar ya estropeada.
    static ORDER: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
    unsafe extern "system" fn crashed(_: *const EXCEPTION_POINTERS) -> i32 {
        static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if let Some(order) = ORDER.get().filter(|order| order.len() <= 1024 && !ONCE.swap(true, std::sync::atomic::Ordering::AcqRel)) {
            let mut line = [0u16; 1024]; // Windows pide poder escribir en ella
            line[..order.len()].copy_from_slice(order);
            let info = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
            let mut process = PROCESS_INFORMATION::default();
            let _ = CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW_FLAG, None, None, &info, &mut process);
        }
        0 // que Windows siga como siempre, con su informe del error
    }
    const CREATE_NO_WINDOW_FLAG: PROCESS_CREATION_FLAGS = PROCESS_CREATION_FLAGS(CREATE_NO_WINDOW);
    let Ok(exe) = std::env::current_exe() else { return };
    let order = format!("\"{}\" --restore {} {}\0", exe.display(), crate::update::AFTER_UPDATE, std::process::id());
    let _ = ORDER.set(order.encode_utf16().collect());
    unsafe { SetUnhandledExceptionFilter(Some(crashed)) };
}

/// Para lo que corre como administrador: las bibliotecas, solo de la carpeta de Windows.
pub fn only_system_dlls() {
    use windows::Win32::System::LibraryLoader::{SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32};
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}

pub fn acquire_single_instance() -> bool {
    unsafe {
        match CreateMutexW(None, true, w!("Local\\LightDesktop.SingleInstance")) {
            Ok(handle) => {
                let already = GetLastError() == ERROR_ALREADY_EXISTS;
                if already {
                    let _ = CloseHandle(handle);
                }
                // Si es nuestro, el handle se queda abierto hasta que termine el proceso.
                !already
            }
            Err(_) => true,
        }
    }
}

/// Hay otra instancia de LightDesktop en esta sesión (la que tiene el candado de instancia única).
pub fn instance_running() -> bool {
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("Local\\LightDesktop.SingleInstance")) {
            Ok(handle) => {
                let _ = CloseHandle(handle);
                true
            }
            Err(_) => false,
        }
    }
}

// ---------------------------------------------------------------------------
// Monitores y ventanas propias
// ---------------------------------------------------------------------------

unsafe extern "system" fn collect_monitor(handle: HMONITOR, _hdc: HDC, _rect: *mut RECT, lparam: LPARAM) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<(HMONITOR, Monitor)>);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(handle, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
        let rect = info.monitorInfo.rcMonitor;
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let len = info.szDevice.iter().position(|c| *c == 0).unwrap_or(info.szDevice.len());
        list.push((
            handle,
            Monitor {
                name: String::from_utf16_lossy(&info.szDevice[..len]),
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                x: rect.left,
                y: rect.top,
                width: rect.right - rect.left,
                height: rect.bottom - rect.top,
                scale: (dpi_x as f32 / 96.0).max(0.5),
            },
        ));
    }
    BOOL(1)
}

/// Monitores con su identificador del sistema, el principal primero.
unsafe fn monitors_with_handles() -> Vec<(HMONITOR, Monitor)> {
    let mut list: Vec<(HMONITOR, Monitor)> = Vec::with_capacity(4);
    let _ = EnumDisplayMonitors(None, None, Some(collect_monitor), LPARAM(&mut list as *mut Vec<(HMONITOR, Monitor)> as isize));
    sort_monitors(&mut list, |entry| &entry.1);
    list
}

pub fn monitors() -> Vec<Monitor> {
    let list: Vec<Monitor> = unsafe { monitors_with_handles() }.into_iter().map(|(_, monitor)| monitor).collect();
    if list.is_empty() {
        vec![Monitor::fallback()]
    } else {
        list
    }
}

fn rect_of(monitor: &Monitor) -> RECT {
    RECT { left: monitor.x, top: monitor.y, right: monitor.x + monitor.width, bottom: monitor.y + monitor.height }
}

/// Índice del monitor donde está el cursor (ahí se abre el Director).
pub fn cursor_monitor() -> usize {
    unsafe {
        let mut point = POINT::default();
        if GetCursorPos(&mut point).is_err() {
            return 0;
        }
        let handle = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        monitors_with_handles().iter().position(|(h, _)| *h == handle).unwrap_or(0)
    }
}

unsafe fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = GetClassNameW(hwnd, &mut buf);
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}

unsafe fn title_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let len = GetWindowTextW(hwnd, &mut buf);
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}

unsafe fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    pid
}

/// Busca una de nuestras ventanas por su título (winit no nos da el HWND de las secundarias).
unsafe fn own_window(title: &str) -> Option<HWND> {
    let hwnd = FindWindowW(PCWSTR::null(), &HSTRING::from(title)).ok()?;
    if hwnd.0.is_null() || pid_of(hwnd) != GetCurrentProcessId() {
        return None;
    }
    Some(hwnd)
}

unsafe fn ex_style(hwnd: HWND) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32)
}

/// Añade estilos extendidos si faltan (winit puede reescribirlos al cambiar la ventana).
unsafe fn ensure_ex_style(hwnd: HWND, wanted: WINDOW_EX_STYLE) {
    let current = ex_style(hwnd);
    if current.0 & wanted.0 != wanted.0 {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (current.0 | wanted.0) as isize);
    }
}

/// La biblioteca de ventanas deja a todas el estilo de las que tienen título, y Windows les dibuja un
/// borde (de un píxel, o de dos con la pantalla al 150 %): en lo que llega hasta el canto del monitor
/// se veía un marco alrededor. Aquí se le quita, no se le deja volver y nada pinta uno por su cuenta.
unsafe extern "system" fn bare_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        // Todo es interior: si no, la fila de arriba queda fuera, para que haya sombra, y se ve clara.
        WM_NCCALCSIZE if wparam.0 != 0 => LRESULT(0),
        WM_NCPAINT => LRESULT(0),
        // Con -1, Windows cambia de activa a inactiva sin repintar el título.
        WM_NCACTIVATE => DefSubclassProc(hwnd, msg, wparam, LPARAM(-1)),
        WM_STYLECHANGING if wparam.0 as i32 == GWL_STYLE.0 => {
            let result = DefSubclassProc(hwnd, msg, wparam, lparam);
            if let Some(change) = (lparam.0 as *mut STYLESTRUCT).as_mut() {
                change.styleNew &= !WS_CAPTION.0;
            }
            result
        }
        _ => DefSubclassProc(hwnd, msg, wparam, lparam),
    }
}

/// Sin marco ninguno, para lo que ocupa hasta el canto del monitor (ver `bare_proc`).
unsafe fn bare(hwnd: HWND) {
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
    let plain = style & !(WS_CAPTION.0 as isize);
    if style != plain {
        // Sin título y del tamaño del monitor, Explorer la tomaría por una aplicación a pantalla completa.
        let _ = SetWindowSubclass(hwnd, Some(bare_proc), 0x4C46, 0);
        let _ = SetPropW(hwnd, w!("NonRudeHWND"), Some(HANDLE(1 as *mut c_void)));
        SetWindowLongPtrW(hwnd, GWL_STYLE, plain);
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// Windows 11 redondea las esquinas de las ventanas: para barra y fondo no lo queremos.
unsafe fn square_corners(hwnd: HWND) {
    let preference: i32 = 1; // DWMWCP_DONOTROUND
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &preference as *const i32 as *const c_void,
        std::mem::size_of::<i32>() as u32,
    );
}

unsafe fn window_rect(hwnd: HWND) -> RECT {
    let mut rect = RECT::default();
    let _ = GetWindowRect(hwnd, &mut rect);
    rect
}

/// Pone una ventana nuestra en `at`, en píxeles. Al entrar en un monitor de otra escala, la
/// biblioteca de ventanas la agranda o la encoge por su cuenta mientras se está moviendo: la segunda
/// vez ya está en él y se queda como se pide.
unsafe fn put(hwnd: HWND, after: HWND, at: [i32; 4], flags: SET_WINDOW_POS_FLAGS) -> bool {
    // Todas las ventanas son de la misma clase, que nace sin color de fondo: hasta el primer dibujo se
    // veían en blanco, y en una pantalla grande sin tarjeta gráfica eso puede ser un segundo.
    static BACKGROUND: std::sync::Once = std::sync::Once::new();
    BACKGROUND.call_once(|| {
        let [r, g, b, _] = crate::theme::bg0().to_array().map(u32::from);
        SetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND, CreateSolidBrush(COLORREF(r | g << 8 | b << 16)).0 as isize);
    });
    let place = || SetWindowPos(hwnd, Some(after), at[0], at[1], at[2] - at[0], at[3] - at[1], flags).is_ok();
    let done = place();
    let now = window_rect(hwnd);
    if [now.left, now.top, now.right, now.bottom] == at { done } else { place() }
}

// ---------------------------------------------------------------------------
// Barra de tareas nativa
// ---------------------------------------------------------------------------

/// Pulsa Win+<tecla>: Win+A abre los ajustes rápidos, Win+N las notificaciones.
pub fn send_win_combo(key: char) {
    unsafe {
        let vk = VIRTUAL_KEY(key.to_ascii_uppercase() as u16);
        let make = |vk: VIRTUAL_KEY, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let inputs = [make(VK_LWIN, false), make(vk, false), make(vk, true), make(VK_LWIN, true)];
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

// ---------------------------------------------------------------------------
// Nuestra barra (AppBar)
// ---------------------------------------------------------------------------

/// Cede el equipo al juego: este proceso pasa a prioridad baja de CPU y de memoria y a los
/// núcleos y frecuencias de bajo consumo. Solo se toca el propio LightDesktop.
pub fn yield_to_game(on: bool) {
    fn set<T>(class: PROCESS_INFORMATION_CLASS, info: &T) {
        unsafe {
            // Windows antiguos no conocen alguna de las dos: sin ella se sigue igual.
            let _ = SetProcessInformation(GetCurrentProcess(), class, info as *const T as *const c_void, std::mem::size_of::<T>() as u32);
        }
    }
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), if on { BELOW_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS });
    }
    set(ProcessMemoryPriority, &MEMORY_PRIORITY_INFORMATION { MemoryPriority: if on { MEMORY_PRIORITY_LOW } else { MEMORY_PRIORITY_NORMAL } });
    // Al apagarlo se deja otra vez en manos de Windows (máscara de control a cero).
    let speed = if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 };
    set(ProcessPowerThrottling, &PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: speed, StateMask: speed });
}

/// La memoria de este proceso, en bytes: la que enseña el Administrador de tareas (lo privado que
/// está en la RAM) y toda la reservada, esté donde esté. La primera falta en Windows antiguos.
pub fn own_memory() -> (Option<u64>, u64) {
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
    let mut now = PROCESS_MEMORY_COUNTERS_EX2 { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
    unsafe {
        let known = K32GetProcessMemoryInfo(GetCurrentProcess(), &mut now as *mut _ as *mut PROCESS_MEMORY_COUNTERS, now.cb).as_bool();
        if known {
            return (Some(now.PrivateWorkingSetSize as u64), now.PrivateUsage as u64);
        }
        now.cb = std::mem::offset_of!(PROCESS_MEMORY_COUNTERS_EX2, PrivateWorkingSetSize) as u32;
        let _ = K32GetProcessMemoryInfo(GetCurrentProcess(), &mut now as *mut _ as *mut PROCESS_MEMORY_COUNTERS, now.cb);
        (None, now.PrivateUsage as u64)
    }
}

/// ¿Tiene Windows encendidos los efectos de animación? (Accesibilidad › Efectos visuales).
pub fn animations_enabled() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    on.as_bool()
}

/// Donde Windows apunta el tamaño del texto.
const ACCESSIBILITY: &str = r"Software\Microsoft\Accessibility";

/// Tamaño del texto (Accesibilidad › Tamaño del texto), en tanto por ciento: de 100 a 225.
pub fn text_scale() -> u32 {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(ACCESSIBILITY);
    key.and_then(|key| key.get_value("TextScaleFactor")).unwrap_or(100)
}

/// ¿Está puesto un tema de contraste (Accesibilidad › Temas de contraste)?
pub fn high_contrast() -> bool {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    let mut info = HIGHCONTRASTW { cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETHIGHCONTRAST, info.cbSize, Some(&mut info as *mut _ as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    info.dwFlags.contains(HCF_HIGHCONTRASTON)
}

// ---------------------------------------------------------------------------
// Ventanas de otras aplicaciones
// ---------------------------------------------------------------------------

/// Dónde está el ratón ahora mismo, en píxeles de pantalla.
pub fn cursor_at() -> Option<[i32; 2]> {
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at) }.ok()?;
    Some([at.x, at.y])
}

/// ¿Se ha pulsado algún botón del ratón desde la última vez que se preguntó?
pub fn mouse_pressed() -> bool {
    // Sin parar en el primero: preguntar es lo que borra la marca de cada botón.
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().filter(|key| unsafe { GetAsyncKeyState(key.0 as i32) } != 0).count() > 0
}

// ---------------------------------------------------------------------------
// Batería y salud
// ---------------------------------------------------------------------------

pub fn battery() -> Option<Battery> {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        GetSystemPowerStatus(&mut status).ok()?;
        // 128 = sin batería; 255 = desconocido.
        if status.BatteryFlag & 128 != 0 || status.BatteryFlag == 255 || status.BatteryLifePercent > 100 {
            return None;
        }
        Some(Battery {
            percent: status.BatteryLifePercent,
            charging: status.BatteryFlag & 8 != 0,
            plugged: status.ACLineStatus == 1,
            saver: status.SystemStatusFlag & 1 != 0,
        })
    }
}

/// Consulta lenta (PowerShell): estado SMART resumido y desgaste de la batería.
pub fn health_probe() -> Probe {
    const SCRIPT: &str = "$ErrorActionPreference='SilentlyContinue';\
        $d=@(Get-PhysicalDisk | Select-Object FriendlyName,@{n='MediaType';e={[string]$_.MediaType}},@{n='HealthStatus';e={[string]$_.HealthStatus}},Size);\
        $f=(Get-CimInstance -Namespace root/wmi -ClassName BatteryFullChargedCapacity | Select-Object -First 1).FullChargedCapacity;\
        $s=(Get-CimInstance -Namespace root/wmi -ClassName BatteryStaticData | Select-Object -First 1).DesignedCapacity;\
        [pscustomobject]@{disks=$d;full=$f;design=$s} | ConvertTo-Json -Depth 4 -Compress";

    let output = std::process::Command::new(admin::powershell().unwrap_or_else(|_| "powershell.exe".into()))
        .env_remove("PSModulePath") // la de PowerShell 7 no vale aquí
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", SCRIPT])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let mut probe = match output {
        Ok(out) => parse_probe_json(&String::from_utf8_lossy(&out.stdout)),
        Err(_) => Probe { done: true, ..Default::default() },
    };
    probe.pending_reboot = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\WindowsUpdate\\Auto Update\\RebootRequired")
        .is_ok();
    probe
}

// ---------------------------------------------------------------------------
// Modo shell: LightDesktop en lugar de Explorer
// ---------------------------------------------------------------------------

/// ¿Hay ya un shell en la sesión? (Explorer, normalmente.)
pub fn shell_window_exists() -> bool {
    unsafe { !GetShellWindow().0.is_null() }
}

/// `SetShellWindow` existe en user32 pero no está documentada: se busca al vuelo.
unsafe fn set_shell_window(hwnd: HWND) -> bool {
    let Ok(user32) = windows::Win32::System::LibraryLoader::GetModuleHandleW(w!("user32.dll")) else { return false };
    let Some(address) = windows::Win32::System::LibraryLoader::GetProcAddress(user32, windows::core::s!("SetShellWindow")) else { return false };
    let function: unsafe extern "system" fn(HWND) -> BOOL = std::mem::transmute(address);
    function(hwnd).as_bool()
}

/// Declara la capa de escritorio del monitor principal como ventana de shell de la sesión: es
/// lo que Windows y otros programas consultan para saber que hay un escritorio.
/// Devuelve false mientras esa ventana no exista (o si Windows no acepta el cambio).
pub fn claim_shell_window() -> bool {
    unsafe {
        let Some(hwnd) = own_window(&desktop_title(0)) else { return false };
        let mut claimed = GetShellWindow() == hwnd || set_shell_window(hwnd);
        if !claimed {
            // Los shells de referencia quitan antes "no activable"; `place_desktop` lo repone.
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_NOACTIVATE.0 as isize));
            claimed = set_shell_window(hwnd);
        }
        if claimed {
            // A la ventana de shell le llega Ctrl+Esc.
            watch_tasklist(hwnd);
        }
        claimed
    }
}

/// Avisa a Winlogon de que el escritorio ya está listo (quita antes la pantalla de bienvenida).
pub fn signal_shell_ready() {
    unsafe {
        if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, w!("ShellDesktopSwitchEvent")) {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
    }
}

/// Windows está cerrando la sesión o apagando.
pub fn session_ending() -> bool {
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}

/// Espera, sin consumir nada, a que termine un proceso. Si ya no existe, vuelve enseguida.
pub fn wait_process_exit(pid: u32) {
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(process, INFINITE);
            let _ = CloseHandle(process);
        }
    }
}

/// Arranca Explorer. Sin argumentos y sin otro shell en la sesión, se convierte en el shell.
pub fn start_explorer() -> bool {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    super::spawn_detached(&PathBuf::from(windir).join("explorer.exe"), &[])
}

pub fn show_info(message: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(message), w!("LightDesktop"), MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND);
    }
}

/// Un archivo como memoria de solo lectura, sin copiarlo: Windows trae las partes que se miran y las
/// comparte con quien ya lo tenga abierto. No se suelta nunca; es para las fuentes, que hacen falta
/// siempre. Mientras está así nadie puede acortarlo, y por eso vale tratarlo como fijo.
unsafe fn map_file(path: &Path) -> Option<&'static [u8]> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::System::Memory::{CreateFileMappingW, MapViewOfFile, FILE_MAP_READ, PAGE_READONLY};
    let file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len() as usize;
    let mapping = CreateFileMappingW(HANDLE(file.as_raw_handle()), None, PAGE_READONLY, 0, 0, PCWSTR::null()).ok()?;
    let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
    let _ = CloseHandle(mapping);
    (!view.Value.is_null() && size > 0).then(|| std::slice::from_raw_parts(view.Value as *const u8, size))
}

/// Fuentes del sistema para que la interfaz no parezca ajena a Windows.
pub fn load_ui_fonts() -> Vec<(String, &'static [u8])> {
    let fonts_dir = std::env::var("WINDIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("C:\\Windows")).join("Fonts");
    let mut out = Vec::new();
    for (name, candidates) in [
        ("ui", &["SegUIVar.ttf", "segoeui.ttf"][..]),
        ("ui-bold", &["seguisb.ttf", "segoeuib.ttf"][..]),
        ("display", &["bahnschrift.ttf", "seguisb.ttf"][..]),
    ] {
        for file in candidates {
            if let Some(bytes) = unsafe { map_file(&fonts_dir.join(file)) } {
                out.push((name.to_string(), bytes));
                break;
            }
        }
    }
    out
}
