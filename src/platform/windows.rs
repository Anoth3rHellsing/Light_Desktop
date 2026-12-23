//! Integración con Windows: barra (AppBar), ventanas, iconos, escaneo de apps y arranque.

use super::{bar_title, desktop_title, sort_monitors, BarLayer, IconImage, Monitor, LAUNCHER_TITLE};
use crate::apps::{stores, Launch, RawApp, Source};
use crate::bell::Fight;
use crate::config::{data_dir, BarPosition};
use crate::state::{desktop_group, DesktopItem, ShellSnapshot, WinInfo};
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
mod capture;
mod clipboard;
mod drag;
mod drives;
mod facts;
mod gpu;
mod identity;
mod index;
mod jumplist;
mod keyboard;
mod media;
mod net;
mod panel;
mod peer;
mod quick;
mod session;
mod shellmode;
mod taskband;
mod tray;
mod watch;
pub use admin::{create_admin_dir, is_elevated, is_own_run, own_by_admins, powershell_reader, run_admin, run_admin_job, run_powershell_admin, run_script_admin, toolkit_dir, user_sid, AdminJob, Signal};
pub use appbars::{docked_bars, docked_fullscreen};
pub use capture::capture_area;
pub use clipboard::{clipboard_is, clipboard_put, clipboard_unwatch, clipboard_watch, paste_into, typing_at};
pub use drag::{drag_over, watch_drags};
pub use drives::{discs, drive_left, drive_look, open_drive, take_drive_changes};
pub use facts::*;
pub use gpu::GpuProbe;
pub use index::{open_with_args, recent_folder, search_index, user_folders};
pub use jumplist::{jump_list, jump_open};
pub use keyboard::{language, next_language};
use keyboard::send_chord;
pub use media::*;
pub use net::{http_get, set_update_token, update_token, wait_for_exit};
pub use panel::*;
pub use peer::own_client;
pub use quick::*;
pub use session::{close_explorer, watch_session_end};
pub use shellmode::*;
pub use taskband::window_badge;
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

struct NativeTaskbar {
    /// Estado de "ocultar automáticamente" antes de tocar nada (para devolverlo al salir).
    original_autohide: Option<bool>,
    hidden: bool,
    peeking: bool,
}

static NATIVE: Mutex<NativeTaskbar> = Mutex::new(NativeTaskbar { original_autohide: None, hidden: false, peeking: false });

fn taskbar_state_file() -> PathBuf {
    data_dir().join("taskbar_state.json")
}

/// Ventanas de primer nivel de una clase que no son de este proceso.
unsafe fn foreign_windows_of_class(class: PCWSTR) -> Vec<HWND> {
    let own = GetCurrentProcessId();
    let mut found = Vec::new();
    let mut after: Option<HWND> = None;
    // El límite evita un bucle infinito si el orden de ventanas cambia mientras se recorre.
    for _ in 0..64 {
        match FindWindowExW(None, after, class, PCWSTR::null()) {
            Ok(hwnd) if !hwnd.0.is_null() => {
                if pid_of(hwnd) != own {
                    found.push(hwnd);
                }
                after = Some(hwnd);
            }
            _ => break,
        }
    }
    found
}

/// La barra de tareas de Explorer en el monitor principal.
unsafe fn tray_window() -> Option<HWND> {
    foreign_windows_of_class(w!("Shell_TrayWnd")).into_iter().next()
}

/// Todas las barras de Explorer: la principal y las de los demás monitores.
unsafe fn native_taskbars() -> Vec<HWND> {
    let mut all = foreign_windows_of_class(w!("Shell_TrayWnd"));
    all.extend(foreign_windows_of_class(w!("Shell_SecondaryTrayWnd")));
    all
}

unsafe fn taskbar_autohide() -> bool {
    let mut data = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
    (SHAppBarMessage(ABM_GETSTATE, &mut data) as u32 & ABS_AUTOHIDE) != 0
}

unsafe fn set_taskbar_autohide(autohide: bool) {
    let Some(tray) = tray_window() else { return };
    let mut data = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: tray,
        lParam: LPARAM(if autohide { ABS_AUTOHIDE as isize } else { ABS_ALWAYSONTOP as isize }),
        ..Default::default()
    };
    SHAppBarMessage(ABM_SETSTATE, &mut data);
}

/// Oculta (o devuelve) la barra de tareas de Windows. Se puede llamar a menudo:
/// Explorer a veces la vuelve a mostrar por su cuenta y hay que insistir.
pub fn set_native_taskbar_hidden(hidden: bool) {
    unsafe {
        let mut native = NATIVE.lock();
        if hidden {
            if native.original_autohide.is_none() {
                // Si quedó un fichero de un cierre brusco, ese es el estado original de verdad.
                let saved = std::fs::read_to_string(taskbar_state_file())
                    .ok()
                    .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                    .and_then(|v| v.get("autohide").and_then(|a| a.as_bool()));
                let original = saved.unwrap_or_else(|| taskbar_autohide());
                native.original_autohide = Some(original);
                let _ = crate::config::write_atomic(
                    &taskbar_state_file(),
                    serde_json::json!({ "autohide": original }).to_string().as_bytes(),
                );
                // En modo "ocultar automáticamente" la barra no reserva espacio en pantalla.
                set_taskbar_autohide(true);
            }
            native.hidden = true;
            let peeking = native.peeking;
            drop(native);
            let primary = tray_window();
            for taskbar in native_taskbars() {
                // Durante el vistazo a la bandeja la principal se queda visible.
                if peeking && Some(taskbar) == primary {
                    continue;
                }
                if IsWindowVisible(taskbar).as_bool() {
                    hide_taskbar(taskbar);
                }
            }
        } else if native.hidden || native.original_autohide.is_some() {
            drop(native);
            restore_native_taskbar();
        }
    }
}

/// Explorer acaba de enseñar esta ventana: si es una de sus barras y tiene que estar escondida, fuera
/// ya, sin esperar al próximo repaso.
unsafe fn hide_shown_taskbar(hwnd: HWND) -> bool {
    let class = class_of(hwnd);
    let primary = class == "Shell_TrayWnd";
    if !primary && class != "Shell_SecondaryTrayWnd" {
        return false;
    }
    let hide = {
        let native = NATIVE.lock();
        native.hidden && !(native.peeking && primary)
    };
    if hide {
        hide_taskbar(hwnd);
    }
    hide
}

/// Se espera a que Explorer lo haga: recolocando los monitores atiende antes lo que se le envía que
/// lo que se le deja en la cola (medido: la mitad de tiempo a la vista). Colgado, no se le espera.
unsafe fn hide_taskbar(hwnd: HWND) {
    let _ = if IsHungAppWindow(hwnd).as_bool() { ShowWindowAsync(hwnd, SW_HIDE) } else { ShowWindow(hwnd, SW_HIDE) };
}

/// Devuelve la barra de Windows a como estaba. También sirve de salida de emergencia (`--restore`).
pub fn restore_native_taskbar() {
    unsafe {
        let mut native = NATIVE.lock();
        let saved = std::fs::read_to_string(taskbar_state_file())
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v.get("autohide").and_then(|a| a.as_bool()));
        let original = native.original_autohide.or(saved).unwrap_or(false);
        set_taskbar_autohide(original);
        for taskbar in native_taskbars() {
            let _ = ShowWindow(taskbar, SW_SHOWNOACTIVATE);
        }
        // La bandeja propia manda la de Explorer al fondo de la pila; de fábrica va siempre encima.
        tray::restore_explorer_tray_order();
        native.original_autohide = None;
        native.hidden = false;
        native.peeking = false;
        let _ = std::fs::remove_file(taskbar_state_file());
    }
}

/// Muestra un momento la barra de Windows con el foco en la bandeja (iconos de segundo plano).
pub fn peek_native_taskbar(show: bool) {
    unsafe {
        {
            let mut native = NATIVE.lock();
            native.peeking = show;
        }
        let Some(tray) = tray_window() else { return };
        if show {
            let _ = ShowWindow(tray, SW_SHOWNOACTIVATE);
            send_win_combo('B');
        } else if NATIVE.lock().hidden {
            let _ = ShowWindow(tray, SW_HIDE);
        }
    }
}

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

#[derive(Clone, Copy, PartialEq)]
struct BarPlacement {
    hwnd: isize,
    edge: u32,
    monitor: (i32, i32, i32, i32),
    height: i32,
    /// Si la barra de Windows estaba oculta al colocarla: cambia dónde va la nuestra.
    native_hidden: bool,
}

/// Grosor de la barra de Windows oculta que hay en ese borde de ese monitor (0 si no hay).
///
/// Ocultar la ventana de la barra no le quita su hueco: Explorer lo sigue reservando salvo
/// que acepte el modo «ocultar automáticamente», y hay compilaciones de Windows 11 que
/// ignoran `ABM_SETSTATE`. En modo automático la ventana queda fuera de la pantalla y esto
/// devuelve 0 o un par de píxeles, que es justo lo que reserva.
unsafe fn hidden_taskbar_thickness(bounds: &RECT, edge: u32) -> i32 {
    let mut thickness = 0;
    for taskbar in native_taskbars() {
        let rect = window_rect(taskbar);
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        // Solo barras horizontales que estén en este monitor.
        if width <= height || rect.left >= bounds.right || rect.right <= bounds.left {
            continue;
        }
        let at_edge = if edge == ABE_TOP {
            rect.top <= bounds.top + 2 && rect.bottom > bounds.top && rect.bottom < bounds.bottom
        } else {
            rect.bottom >= bounds.bottom - 2 && rect.top < bounds.bottom && rect.top > bounds.top
        };
        if at_edge {
            let inside = if edge == ABE_TOP { rect.bottom - bounds.top } else { bounds.bottom - rect.top };
            thickness = thickness.max(inside);
        }
    }
    thickness
}

/// Reparte el sitio de nuestra barra a partir de lo que contesta `ABM_QUERYPOS`.
///
/// `queried_outer` es la distancia desde el borde del monitor hasta donde el sistema deja
/// empezar una barra nueva; `taskbar` es la parte de esa distancia que ocupa la barra de
/// Windows oculta. La ventana se dibuja encima de ese hueco (ahí no hay nada que ver) y solo
/// se reserva lo que sobresale. Devuelve `(inicio de la ventana, grosor a reservar)`, los dos
/// medidos desde el borde del monitor hacia dentro.
fn split_bar_span(queried_outer: i32, taskbar: i32, height: i32) -> (i32, i32) {
    let queried_outer = queried_outer.max(0);
    let covered = taskbar.clamp(0, queried_outer);
    let window_start = queried_outer - covered;
    (window_start, (height - covered).max(0))
}

struct BarState {
    registered: Option<isize>,
    placement: Option<BarPlacement>,
    rect: RECT,
    topmost: Option<bool>,
    /// "Siempre encima": si algo a pantalla completa la tapa, vuelve arriba.
    insist: bool,
    /// Barra de tareas de Explorer vista la última vez: si cambia, Explorer se ha reiniciado.
    shell: Option<isize>,
    /// "Aparecer con el ratón": hay algo a pantalla completa y la barra espera escondida.
    reveal: bool,
    /// En ese modo, la barra está ahora a la vista.
    shown: bool,
    /// Desde cuándo está el ratón en el borde (escondida) o lejos de la barra (a la vista).
    edge_since: Option<Instant>,
    away_since: Option<Instant>,
    /// Modo shell: cuándo se comprobó por última vez que el hueco de la barra sigue reservado.
    work_checked: Option<Instant>,
    /// Con Explorer: cuántas veces se ha mirado ya el hueco desde que se colocó, y cuándo toca otra.
    checks: Option<(u8, Instant)>,
    /// Cuántas veces se ha tenido que arreglar en este mismo sitio.
    fixes: (Option<BarPlacement>, u8),
}

/// Estado de cada barra, por índice de monitor.
static BARS: Mutex<BTreeMap<usize, BarState>> = Mutex::new(BTreeMap::new());

const WORK_AREA_RECHECK: Duration = Duration::from_secs(2);

/// Al cambiar los monitores o su escala, Explorer recoloca sus barras un poco después, y a veces deja
/// mal lo que cada una reserva. Se mira varias veces en los segundos siguientes, y se arregla.
const GAP_CHECK: Duration = Duration::from_millis(1300);
const GAP_CHECKS: u8 = 4;
const GAP_FIXES: u8 = 3;

/// Qué falla en la zona de trabajo: que no deja sitio a nuestra barra, y que lo guarda para la de
/// Windows, que está escondida (`native`: lo que mide).
fn gap_faults(work: &RECT, bounds: &RECT, bar: &RECT, top: bool, native: i32) -> (bool, bool) {
    let (above, below) = (work.top - bounds.top, bounds.bottom - work.bottom);
    let (ours, other, needed) = if top { (above, below, bar.bottom - bounds.top) } else { (below, above, bounds.bottom - bar.top) };
    (ours < needed, native > 2 && other == native)
}

/// Lo que mide de alto la barra de Windows de ese monitor, esté donde esté.
unsafe fn native_height(bounds: &RECT) -> i32 {
    let rects = native_taskbars().into_iter().map(|taskbar| window_rect(taskbar));
    let here = rects.filter(|r| r.right - r.left > r.bottom - r.top && r.left < bounds.right && r.right > bounds.left);
    here.map(|r| r.bottom - r.top).max().unwrap_or(0)
}

/// Cuando Explorer pierde así el modo, lo cuenta con un mensaje («ya hay una barra oculta en ese lado
/// de la pantalla»). Quien usa LightDesktop no ha ocultado nada: se le contesta por él. Solo a ese: un
/// aviso de un botón, sin nada que rellenar, que es de la barra de Windows.
unsafe fn dismiss_autohide_notice() {
    let taskbars = native_taskbars();
    for notice in foreign_windows_of_class(w!("#32770")) {
        if !IsWindowVisible(notice).as_bool() || !GetWindow(notice, GW_OWNER).is_ok_and(|owner| taskbars.contains(&owner)) {
            continue;
        }
        let Some(modern) = plain_notice(notice) else { continue };
        let _ = PostMessageW(Some(notice), WM_CLOSE, WPARAM(0), LPARAM(0));
        if modern {
            // Los cuadros modernos solo atienden a su botón: TDM_CLICK_BUTTON con IDOK.
            let _ = PostMessageW(Some(notice), WM_USER + 102, WPARAM(1), LPARAM(0));
        }
    }
}

/// ¿Es un mensaje con texto y un solo botón a la vista? «Ejecutar» y los demás cuadros de Explorer
/// tienen más cosas. `Some(true)` si es de los modernos (`TaskDialog`).
unsafe fn plain_notice(hwnd: HWND) -> Option<bool> {
    unsafe extern "system" fn look(child: HWND, seen: LPARAM) -> BOOL {
        let seen = &mut *(seen.0 as *mut (u32, bool, bool));
        match class_of(child).as_str() {
            "Button" => seen.0 += IsWindowVisible(child).as_bool() as u32,
            "DirectUIHWND" => seen.1 = true,
            "Static" | "CtrlNotifySink" | "ScrollBar" => {}
            _ => seen.2 |= IsWindowVisible(child).as_bool(),
        }
        true.into()
    }
    let mut seen = (0, false, false);
    let _ = EnumChildWindows(Some(hwnd), Some(look), LPARAM(&mut seen as *mut _ as isize));
    (seen.0 == 1 && !seen.2).then_some(seen.1)
}

unsafe fn check_gap(bar: &mut BarState, placement: &BarPlacement, bounds: &RECT) {
    let Some((done, at)) = bar.checks else { return };
    if Instant::now() < at {
        return;
    }
    let native = if placement.native_hidden { native_height(bounds) } else { 0 };
    let (work, top) = (work_area_of(*bounds), placement.edge == ABE_TOP);
    let (ours, theirs) = gap_faults(&work, bounds, &bar.rect, top, native);
    if bar.fixes.0 != Some(*placement) {
        bar.fixes = (Some(*placement), 0);
    }
    let next = Instant::now() + GAP_CHECK;
    if placement.native_hidden {
        dismiss_autohide_notice();
    }
    // Al cambiar de monitor principal, Explorer saca a veces sus barras del modo «ocultar
    // automáticamente» y vuelven a guardarse sitio aunque no se vean. El modo es de todas a la vez: se
    // ocupa solo la barra del principal, y sin insistir, que cada negativa es otro mensaje.
    let primary = bounds.left == 0 && bounds.top == 0;
    let lost = primary && bar.fixes.1 < 2 && placement.native_hidden && NATIVE.lock().original_autohide.is_some() && !taskbar_autohide();
    if !(ours || theirs || lost) || bar.fixes.1 >= GAP_FIXES {
        bar.checks = (done + 1 < GAP_CHECKS).then_some((done + 1, next));
        return;
    }
    bar.fixes.1 += 1;
    bar.checks = Some((0, next));
    if lost {
        set_taskbar_autohide(true);
    } else if theirs {
        // Sigue en ese modo, pero la zona de trabajo se quedó como estaba.
        let free = if top { RECT { bottom: bounds.bottom, ..work } } else { RECT { top: bounds.top, ..work } };
        set_work_area(*bounds, free);
    }
    if ours {
        // Se borra de la lista y en la próxima vuelta se apunta otra vez.
        leave_list(bar);
        bar.placement = None;
    }
}

/// ¿Falta por mirar el hueco de alguna barra recién colocada?
pub fn bars_settling() -> bool {
    BARS.lock().values().any(|bar| bar.checks.is_some())
}

/// Zona de trabajo de un monitor: donde caben las ventanas maximizadas.
unsafe fn work_area_of(monitor: RECT) -> RECT {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromRect(&monitor, MONITOR_DEFAULTTONEAREST), &mut info);
    info.rcWork
}

unsafe fn set_work_area(monitor: RECT, mut area: RECT) -> bool {
    let current = work_area_of(monitor);
    if current == area {
        return true;
    }
    // Windows aplica el cambio al monitor que contiene el rectángulo y recoloca las ventanas.
    SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut area as *mut RECT as *mut c_void), SPIF_SENDCHANGE).is_ok()
}

/// Modo shell: el hueco de la barra lo reservaba Explorer (las AppBar son cosa suya). Sin él se
/// fija a mano la zona de trabajo del monitor, que es lo que respetan las ventanas maximizadas.
unsafe fn reserve_work_area(placement: &BarPlacement) {
    let (left, top, right, bottom) = placement.monitor;
    let monitor = RECT { left, top, right, bottom };
    let area = appbars::set_own(&monitor, Some((placement.edge, placement.height)));
    set_work_area(monitor, area);
}

/// Devuelve al monitor el sitio de nuestra barra (se va o LightDesktop se cierra).
unsafe fn free_work_area(placement: &BarPlacement) {
    let (left, top, right, bottom) = placement.monitor;
    let monitor = RECT { left, top, right, bottom };
    let area = appbars::set_own(&monitor, None);
    set_work_area(monitor, area);
}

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

/// ¿Tiene Windows encendidos los efectos de animación? (Accesibilidad › Efectos visuales).
pub fn animations_enabled() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    on.as_bool()
}

/// Zona de trabajo actual de cada monitor, en píxeles: `[izquierda, arriba, derecha, abajo]`.
pub fn work_areas() -> Vec<[i32; 4]> {
    unsafe {
        monitors()
            .iter()
            .map(|monitor| {
                let area = work_area_of(rect_of(monitor));
                [area.left, area.top, area.right, area.bottom]
            })
            .collect()
    }
}

/// ¿Hay por encima de la barra alguna ventana ajena que ocupe toda su pantalla?
/// Pasa con juegos y reproductores que se declaran "siempre encima".
unsafe fn fullscreen_window_above(bar: HWND) -> bool {
    let own = GetCurrentProcessId();
    let bar_monitor = MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST);
    let mut current = bar;
    // El límite evita dar vueltas si el orden cambia mientras se recorre.
    for _ in 0..128 {
        let Ok(above) = GetWindow(current, GW_HWNDPREV) else { return false };
        if above.0.is_null() {
            return false;
        }
        current = above;
        if !IsWindowVisible(above).as_bool() || pid_of(above) == own || is_cloaked(above) {
            continue;
        }
        // Capas transparentes que ocupan toda la pantalla (superposiciones de juegos y de drivers,
        // atenuadores de brillo…): no tapan nada y pelearse con ellas no tiene sentido.
        if ex_style(above).0 & (WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 != 0 {
            continue;
        }
        if MonitorFromWindow(above, MONITOR_DEFAULTTONEAREST) == bar_monitor && covers_monitor(above) {
            return true;
        }
    }
    false
}

/// Coloca la barra de un monitor en su borde y reserva el hueco para que las ventanas
/// maximizadas no la tapen. Devuelve false mientras la ventana aún no existe.
/// La capa dice si va encima de todo, detrás de la aplicación a pantalla completa o escondida
/// hasta que el ratón toque el borde (eso último lo lleva `reveal_tick`).
pub fn place_bar(index: usize, monitor: &Monitor, position: BarPosition, height_pts: f32, layer: BarLayer) -> bool {
    unsafe {
        let Some(hwnd) = own_window(&bar_title(index)) else { return false };
        ensure_ex_style(hwnd, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
        bare(hwnd);

        let bounds = rect_of(monitor);
        let height = (height_pts * monitor.scale).round() as i32;
        let edge = if position == BarPosition::Top { ABE_TOP } else { ABE_BOTTOM };
        let native_hidden = {
            let native = NATIVE.lock();
            native.hidden && !native.peeking
        };
        let wanted = BarPlacement {
            hwnd: id_of(hwnd),
            edge,
            monitor: (bounds.left, bounds.top, bounds.right, bounds.bottom),
            height,
            native_hidden,
        };

        let mut bars = BARS.lock();
        if bars.get(&index).is_none_or(|bar| bar.placement != Some(wanted)) {
            // Al cambiar los monitores, otra barra nuestra puede seguir apuntada donde ahora está este:
            // Windows pondría esta debajo de aquella. Se borra de la lista y pide sitio cuando le toque.
            for other in bars.iter_mut().filter(|(other, _)| **other != index).map(|(_, bar)| bar) {
                if other.placement.is_some() && overlap(&other.rect, &bounds) {
                    leave_list(other);
                    other.placement = None;
                }
            }
        }
        let bar = bars.entry(index).or_insert(BarState {
            registered: None,
            placement: None,
            rect: RECT::default(),
            topmost: None,
            insist: false,
            shell: None,
            reveal: false,
            shown: false,
            edge_since: None,
            away_since: None,
            work_checked: None,
            checks: None,
            fixes: (None, 0),
        });
        // Al reiniciarse Explorer (pasa tras algunas actualizaciones y cuelgues) olvida qué barras
        // había: hay que volver a pedirle el hueco o las ventanas maximizadas se meten debajo.
        let shell = tray_window().map(id_of);
        if shell.is_some() {
            if bar.shell.is_some() && bar.shell != shell {
                bar.registered = None;
            }
            bar.shell = shell;
        }
        if bar.registered != Some(id_of(hwnd)) {
            let mut data = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                uCallbackMessage: APPBAR_CALLBACK,
                ..Default::default()
            };
            SHAppBarMessage(ABM_NEW, &mut data);
            bar.registered = Some(id_of(hwnd));
            bar.placement = None;
            bar.topmost = None;
            square_corners(hwnd);
        }

        if bar.placement != Some(wanted) {
            let mut rect = bounds;
            if edge == ABE_TOP {
                rect.bottom = rect.top + height;
            } else {
                rect.top = rect.bottom - height;
            }
            let mut data = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                uCallbackMessage: APPBAR_CALLBACK,
                uEdge: edge,
                rc: rect,
                ..Default::default()
            };
            SHAppBarMessage(ABM_QUERYPOS, &mut data);
            // El sistema puede mover el borde exterior (otras barras acopladas); el grosor lo
            // fijamos nosotros. Lo que empuja la barra de Windows que hemos ocultado no cuenta:
            // la nuestra va en su sitio, pegada al borde del monitor, y solo se reserva lo que
            // sobresale de ese hueco. Sin esto queda desplazada el alto de la barra de Windows.
            let queried_outer = if edge == ABE_TOP { data.rc.top - bounds.top } else { bounds.bottom - data.rc.bottom };
            let taskbar = if native_hidden { hidden_taskbar_thickness(&bounds, edge) } else { 0 };
            let (window_start, reserved) = split_bar_span(queried_outer, taskbar, height);
            let mut window = data.rc;
            if edge == ABE_TOP {
                window.top = bounds.top + window_start;
                window.bottom = window.top + height;
                data.rc.bottom = data.rc.top + reserved;
            } else {
                window.bottom = bounds.bottom - window_start;
                window.top = window.bottom - height;
                data.rc.top = data.rc.bottom - reserved;
            }
            SHAppBarMessage(ABM_SETPOS, &mut data);
            if super::is_shell() {
                // Sin Explorer nadie atiende esos mensajes: la barra va donde se pidió.
                window = rect;
            }
            bar.rect = window;
            bar.placement = Some(wanted);
            bar.topmost = None;
            bar.work_checked = None;
            bar.checks = (!super::is_shell()).then(|| (0, Instant::now() + GAP_CHECK));
        }
        check_gap(bar, &wanted, &bounds);
        if super::is_shell() && bar.work_checked.map_or(true, |at| at.elapsed() > WORK_AREA_RECHECK) {
            // Un cambio de resolución devuelve la zona de trabajo a la pantalla entera sin avisar.
            reserve_work_area(&wanted);
            bar.work_checked = Some(Instant::now());
        }

        let reveal = layer == BarLayer::Reveal;
        if bar.reveal != reveal {
            // El hilo de ventanas tiene otro plan: mirar el ratón, o dejar de mirarlo.
            notice(super::notice::PLANS);
            bar.reveal = reveal;
            bar.shown = false;
            bar.edge_since = None;
            bar.away_since = None;
        }
        let topmost = match layer {
            BarLayer::Top | BarLayer::Insist => true,
            BarLayer::Bottom => false,
            BarLayer::Reveal => bar.shown,
        };
        // Mientras está a la vista sobre una pantalla completa tampoco se deja tapar.
        let insist = layer == BarLayer::Insist || (reveal && bar.shown);
        if std::mem::replace(&mut bar.insist, insist) != insist {
            notice(super::notice::PLANS);
        }
        let rect = bar.rect;
        let current = window_rect(hwnd);
        let moved = current.left != rect.left
            || current.top != rect.top
            || current.right != rect.right
            || current.bottom != rect.bottom;
        if moved || bar.topmost != Some(topmost) {
            let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
            put(hwnd, after, [rect.left, rect.top, rect.right, rect.bottom], SWP_NOACTIVATE);
            if !topmost {
                // Con un juego a pantalla completa la barra se va al fondo del todo.
                let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            bar.topmost = Some(topmost);
        } else if bar.insist {
            raise_if_buried(hwnd, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        true
    }
}

/// Devuelve la barra arriba si perdió el "siempre encima" o si tiene encima una ventana a
/// pantalla completa. No hace nada (ni molesta al sistema) cuando ya está donde debe.
unsafe fn raise_if_buried(hwnd: HWND, flags: SET_WINDOW_POS_FLAGS) -> bool {
    if capture::active() || (ex_style(hwnd).contains(WS_EX_TOPMOST) && !fullscreen_window_above(hwnd)) {
        return false;
    }
    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
    true
}

static FIGHT: Mutex<Option<Fight>> = Mutex::new(None);

/// Lo llama el hilo de ventanas en cuanto cambia el orden: así la barra vuelve arriba enseguida
/// aunque la interfaz esté dibujando despacio. Devuelve cuántas barras tuvo que subir.
pub fn keep_bars_on_top() -> usize {
    keep_toasts_above_director();
    let now = Instant::now();
    let mut fight = FIGHT.lock();
    let fight = fight.get_or_insert(Fight::new(now));
    if !fight.may(now) {
        return 0;
    }
    let raised = unsafe {
        let bars: Vec<isize> = BARS.lock().values().filter(|b| b.insist).filter_map(|b| b.registered).collect();
        let mut raised = 0;
        for id in bars {
            let hwnd = hwnd_of(id);
            // Desde otro hilo la petición se encola: no espera a que la ventana la atienda.
            if IsWindow(Some(hwnd)).as_bool()
                && IsWindowVisible(hwnd).as_bool()
                && raise_if_buried(hwnd, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS)
            {
                raised += 1;
            }
        }
        raised
    };
    fight.looked(now, raised > 0);
    raised
}

/// ¿Hay alguna barra que no se deja tapar?
pub fn bars_insist() -> bool {
    BARS.lock().values().any(|bar| bar.insist)
}

/// ¿Hay avisos a la vista a la vez que el Director? Los dos quieren estar encima de todo.
pub fn toasts_over_director() -> bool {
    TOASTS_HWND.load(Ordering::Relaxed) != 0 && unsafe { own_window(LAUNCHER_TITLE) }.is_some()
}

/// ¿Se ha salido algo de su sitio sin avisar? Explorer se reinicia, vuelve a enseñar su barra o
/// alguien mueve la nuestra. Solo mira: lo arregla `place_bar` desde la interfaz, que así no tiene
/// que redibujarse cada poco por si acaso.
pub fn bars_astray() -> bool {
    unsafe {
        let shell = tray_window();
        let (hidden, peeking) = {
            let native = NATIVE.lock();
            (native.hidden, native.peeking)
        };
        if hidden && native_taskbars().into_iter().any(|taskbar| !(peeking && Some(taskbar) == shell) && IsWindowVisible(taskbar).as_bool()) {
            return true;
        }
        BARS.lock().values().any(|bar| {
            let (Some(id), Some(place)) = (bar.registered, bar.placement) else { return true };
            let hwnd = hwnd_of(id);
            let restarted = shell.is_some() && bar.shell != shell.map(id_of);
            let unreserved = || {
                let (left, top, right, bottom) = place.monitor;
                let area = work_area_of(RECT { left, top, right, bottom });
                super::is_shell() && if place.edge == ABE_TOP { area.top != top + place.height } else { area.bottom != bottom - place.height }
            };
            restarted || !IsWindowVisible(hwnd).as_bool() || window_rect(hwnd) != bar.rect || unreserved()
        })
    }
}

/// ¿Hay alguna barra escondida (o recién aparecida) pendiente del ratón?
pub fn reveal_active() -> bool {
    BARS.lock().values().any(|bar| bar.reveal)
}

/// Cuánto esperar hasta la próxima vez que se mire el ratón (ver `reveal_tick`).
static REVEAL_WAIT_MS: AtomicU32 = AtomicU32::new(50);
/// Dónde estaba el ratón la última vez.
static REVEAL_LAST: AtomicU32 = AtomicU32::new(u32::MAX);

pub fn reveal_wait() -> Duration {
    Duration::from_millis(REVEAL_WAIT_MS.load(Ordering::Relaxed) as u64)
}

/// Lleva las barras en modo "aparecer con el ratón": la que está escondida sale cuando el cursor
/// lleva `delay` pegado a su borde de la pantalla, y se vuelve a esconder poco después de que el
/// cursor la deje. Devuelve true si alguna cambió.
pub fn reveal_tick(delay: Duration) -> bool {
    /// Margen para volver a la barra sin que se esconda por salirse un momento.
    const LINGER: Duration = Duration::from_millis(650);
    unsafe {
        let mut info = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut info).is_err() {
            return false;
        }
        // Cursor oculto: un juego lo ha capturado para mover la cámara, o un vídeo lo esconde.
        // Que roce el borde sin verse no es pedir la barra.
        let visible = info.flags.0 & CURSOR_SHOWING.0 != 0;
        let point = info.ptScreenPos;
        let pressed = GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0;
        let now = Instant::now();
        let mut moves: Vec<(isize, RECT, u32, bool)> = Vec::new();
        // Con el ratón parado (o capturado por el juego) se mira menos.
        let place = point.x as u16 as u32 | (point.y as u16 as u32) << 16;
        let still = REVEAL_LAST.swap(place, Ordering::Relaxed) == place;
        let mut wait = if visible && !still { 50 } else { 150 };
        {
            let mut bars = BARS.lock();
            for bar in bars.values_mut().filter(|bar| bar.reveal) {
                let (Some(id), Some(place)) = (bar.registered, bar.placement) else { continue };
                let (left, top, right, bottom) = place.monitor;
                if bar.shown || bar.edge_since.is_some() {
                    wait = 50;
                }
                if !bar.shown {
                    let at_edge = point.x >= left
                        && point.x < right
                        && if place.edge == ABE_TOP { point.y >= top && point.y < top + 2 } else { point.y < bottom && point.y >= bottom - 2 };
                    // Con un botón apretado se está arrastrando o seleccionando algo: no es el momento.
                    if !(at_edge && visible && !pressed) {
                        bar.edge_since = None;
                    } else if now.duration_since(*bar.edge_since.get_or_insert(now)) >= delay {
                        bar.shown = true;
                        bar.insist = true;
                        bar.topmost = Some(true);
                        bar.edge_since = None;
                        bar.away_since = None;
                        moves.push((id, bar.rect, place.edge, true));
                    }
                } else {
                    let rect = bar.rect;
                    let over = point.x >= rect.left && point.x < rect.right && point.y >= rect.top - 8 && point.y < rect.bottom + 8;
                    // Su menú y las miniaturas de sus botones son parte de la barra.
                    let in_menu = || own_window(super::MENU_TITLE).is_some_and(|hwnd| IsWindowVisible(hwnd).as_bool());
                    let in_peek = || own_window(super::PEEK_TITLE).is_some_and(|hwnd| IsWindowVisible(hwnd).as_bool() && PtInRect(&window_rect(hwnd), point).as_bool());
                    if over || pressed || in_peek() || in_menu() {
                        bar.away_since = None;
                    } else if now.duration_since(*bar.away_since.get_or_insert(now)) >= LINGER {
                        bar.shown = false;
                        bar.insist = false;
                        bar.topmost = Some(false);
                        bar.away_since = None;
                        moves.push((id, rect, place.edge, false));
                    }
                }
            }
        }
        REVEAL_WAIT_MS.store(wait, Ordering::Relaxed);
        // Sin el candado: estas llamadas esperan a que la ventana (otro hilo) las atienda.
        for (id, rect, edge, show) in &moves {
            slide_bar(hwnd_of(*id), *rect, *edge, *show);
        }
        if !moves.is_empty() {
            // Si entretanto cambió la situación (el juego se cerró a mitad del movimiento), la
            // capa que acaba de quedar puede no ser la buena: `place_bar` la vuelve a fijar.
            let mut bars = BARS.lock();
            for (id, _, _, show) in &moves {
                if let Some(bar) = bars.values_mut().find(|bar| bar.registered == Some(*id)) {
                    if !bar.reveal || bar.shown != *show {
                        bar.topmost = None;
                    }
                }
            }
        }
        !moves.is_empty()
    }
}

/// Saca la barra por su borde (o la recoge hacia él) en unas décimas de segundo. La ventana no se
/// mueve: se va destapando por franjas, así nunca asoma en el monitor de al lado.
unsafe fn slide_bar(hwnd: HWND, rect: RECT, edge: u32, show: bool) {
    const STEPS: i32 = 7;
    const STEP: Duration = Duration::from_millis(16);
    if !IsWindow(Some(hwnd)).as_bool() {
        return;
    }
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    let uncover = |visible: i32| {
        let region = if edge == ABE_TOP { CreateRectRgn(0, 0, width, visible) } else { CreateRectRgn(0, height - visible, width, height) };
        // A partir de aquí la región es del sistema: no hay que liberarla.
        SetWindowRgn(hwnd, Some(region), true);
    };
    let layer = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    if show {
        uncover(0);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, layer);
        for step in 1..STEPS {
            uncover(height * step / STEPS);
            std::thread::sleep(STEP);
        }
    } else {
        for step in (1..STEPS).rev() {
            uncover(height * step / STEPS);
            std::thread::sleep(STEP);
        }
        uncover(0);
        // Al fondo: detrás de la aplicación a pantalla completa, y deja de ser "siempre encima".
        let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, layer);
    }
    SetWindowRgn(hwnd, None, true);
}

fn overlap(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Deja de contar entre las barras acopladas de Windows.
unsafe fn leave_list(bar: &mut BarState) {
    if let Some(hwnd) = bar.registered.take() {
        let mut data = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd_of(hwnd),
            ..Default::default()
        };
        SHAppBarMessage(ABM_REMOVE, &mut data);
    }
}

unsafe fn unregister_bar(bar: &mut BarState) {
    leave_list(bar);
    if let (true, Some(placement)) = (super::is_shell(), bar.placement) {
        free_work_area(&placement);
    }
    bar.placement = None;
    bar.topmost = None;
}

/// Libera el hueco reservado en pantalla por todas las barras.
pub fn release_bar() {
    unsafe {
        let mut bars = BARS.lock();
        for bar in bars.values_mut() {
            unregister_bar(bar);
        }
        bars.clear();
    }
}

/// Libera el hueco de la barra de un monitor (se desconectó o se desactivó en Ajustes).
pub fn release_bar_at(index: usize) {
    unsafe {
        if let Some(mut bar) = BARS.lock().remove(&index) {
            unregister_bar(&mut bar);
        }
    }
}

// ---------------------------------------------------------------------------
// Capa de escritorio y lanzador
// ---------------------------------------------------------------------------

unsafe extern "system" fn collect_visible(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<HWND>);
    if IsWindowVisible(hwnd).as_bool() {
        list.push(hwnd);
    }
    BOOL(1)
}

/// Ventanas de primer nivel visibles, de la más alta a la más baja.
unsafe fn visible_zorder() -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::with_capacity(64);
    let _ = EnumWindows(Some(collect_visible), LPARAM(&mut list as *mut Vec<HWND> as isize));
    list
}

fn is_shell_desktop_class(class: &str) -> bool {
    class == "Progman" || class == "WorkerW"
}

/// Mantiene la capa de escritorio de un monitor a pantalla completa, justo encima del
/// escritorio de Explorer y por debajo de todo lo demás (también cuando se pulsa Win+D).
pub fn place_desktop(desktop_index: usize, monitor: &Monitor) -> bool {
    unsafe {
        let Some(hwnd) = own_window(&desktop_title(desktop_index)) else { return false };
        ensure_ex_style(hwnd, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
        bare(hwnd);

        let monitor = rect_of(monitor);
        let current = window_rect(hwnd);
        if current.left != monitor.left
            || current.top != monitor.top
            || current.right != monitor.right
            || current.bottom != monitor.bottom
        {
            square_corners(hwnd);
            put(hwnd, HWND_TOP, [monitor.left, monitor.top, monitor.right, monitor.bottom], SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }

        let order: Vec<HWND> = visible_zorder().into_iter().filter(|h| *h != hwnd).collect();
        let full = visible_zorder();
        let me = full.iter().position(|h| *h == hwnd);
        let shell_top = order.iter().position(|h| is_shell_desktop_class(&class_of(*h)));

        match shell_top {
            Some(index) => {
                // ¿Ya estamos justo encima del escritorio? Las capas de los otros monitores
                // pueden quedar en medio: si no, se pelearían por el mismo sitio sin parar.
                let siblings: Vec<HWND> = (0..8).filter(|i| *i != desktop_index).filter_map(|i| own_window(&desktop_title(i))).collect();
                let in_place = me.map_or(false, |m| full[m + 1..].iter().find(|h| !siblings.contains(h)) == Some(&order[index]));
                if !in_place {
                    let after = if index == 0 {
                        HWND_TOP
                    } else {
                        let above = order[index - 1];
                        if ex_style(above).contains(WS_EX_TOPMOST) {
                            HWND_TOP
                        } else {
                            above
                        }
                    };
                    let _ = SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
            None => {
                if me.map_or(true, |m| m + 1 != full.len()) {
                    let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
        true
    }
}

/// El lanzador cubre un monitor entero y toma el foco (necesita teclado).
/// Quita el Director de la vista sin esperar a que se destruya su ventana.
pub fn hide_launcher() {
    unsafe {
        if let Some(hwnd) = own_window(LAUNCHER_TITLE) {
            if IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

/// Le da a la barra su turno de dibujo. Windows reparte el repintado de arriba abajo y solo
/// cuando no hay nada más en cola: con el Director encima y dibujando sin parar (un equipo lento
/// o sin gráfica), a la barra no le llegaría nunca. Un aviso en la cola sí pasa por delante: la
/// barra se dibuja en cuanto acaba el fotograma en curso. Se llama desde el hilo de la interfaz.
pub fn give_bar_a_turn() {
    unsafe {
        if let Some(hwnd) = own_window(super::BAR_TITLE) {
            let _ = PostMessageW(Some(hwnd), WM_PAINT, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn place_launcher(monitor: &Monitor) -> bool {
    unsafe {
        let Some(hwnd) = own_window(LAUNCHER_TITLE) else { return false };
        ensure_ex_style(hwnd, WS_EX_TOOLWINDOW);
        square_corners(hwnd);
        bare(hwnd);
        let monitor = rect_of(monitor);
        put(hwnd, HWND_TOPMOST, [monitor.left, monitor.top, monitor.right, monitor.bottom], SWP_SHOWWINDOW);
        take_front(hwnd);
        true
    }
}

/// Le da el teclado a una ventana nuestra que se acaba de pedir. Windows solo se lo concede a quien
/// recibió la última pulsación: si la ventana tarda en salir y entretanto otra ha pasado delante, lo
/// niega cuantas veces se pida, y Esc o las flechas irían a la otra. Un movimiento de ratón de cero
/// píxeles cuenta como pulsación nuestra.
unsafe fn take_front(hwnd: HWND) {
    if GetForegroundWindow() == hwnd || SetForegroundWindow(hwnd).as_bool() {
        return;
    }
    SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], std::mem::size_of::<INPUT>() as i32);
    if !SetForegroundWindow(hwnd).as_bool() {
        SwitchToThisWindow(hwnd, true);
    }
}

// ---------------------------------------------------------------------------
// Ventanas de otras aplicaciones
// ---------------------------------------------------------------------------

static EXE_CACHE: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);

unsafe fn exe_of(pid: u32) -> String {
    {
        let mut cache = EXE_CACHE.lock();
        let map = cache.get_or_insert_with(HashMap::new);
        if let Some(path) = map.get(&pid) {
            return path.clone();
        }
    }
    let mut path = String::new();
    if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
            path = String::from_utf16_lossy(&buf[..len as usize]);
        }
        let _ = CloseHandle(process);
    }
    EXE_CACHE.lock().get_or_insert_with(HashMap::new).insert(pid, path.clone());
    path
}

unsafe fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let ok = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        std::mem::size_of::<u32>() as u32,
    );
    ok.is_ok() && cloaked != 0
}

unsafe fn covers_monitor(hwnd: HWND) -> bool {
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(monitor, &mut info).as_bool() {
        return false;
    }
    let r = window_rect(hwnd);
    let m = info.rcMonitor;
    r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}

/// Foto del estado del escritorio: ventanas para la barra, ventana activa e inactividad.
pub fn snapshot() -> ShellSnapshot {
    unsafe {
        let own_pid = GetCurrentProcessId();
        let handles = monitors_with_handles();
        let monitor_of = |hwnd: HWND| {
            let handle = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            handles.iter().position(|(h, _)| *h == handle).unwrap_or(0)
        };
        let mut snap = ShellSnapshot {
            monitors: handles.iter().map(|(_, monitor)| monitor.clone()).collect(),
            covered: vec![false; handles.len().max(1)],
            fullscreen: vec![false; handles.len().max(1)],
            ..Default::default()
        };
        if snap.monitors.is_empty() {
            snap.monitors.push(Monitor::fallback());
        }

        let mut seen = std::collections::HashSet::new();
        let foreground = GetForegroundWindow();
        snap.foreground = id_of(foreground);
        if !foreground.0.is_null() {
            let pid = pid_of(foreground);
            seen.insert(pid);
            let class = class_of(foreground);
            let is_shell = is_shell_desktop_class(&class) || class == "Shell_TrayWnd";
            if pid != own_pid {
                snap.foreground_exe = exe_of(pid);
                if !is_shell && covers_monitor(foreground) {
                    snap.fullscreen_monitor = Some(monitor_of(foreground));
                }
            }
        }

        // En cada monitor manda la ventana de más arriba, sin contar las que siempre van encima.
        let mut decided = vec![false; snap.fullscreen.len()];
        for hwnd in visible_zorder() {
            let pid = pid_of(hwnd);
            if pid == own_pid {
                continue;
            }
            seen.insert(pid);
            let ex = ex_style(hwnd);
            if ex.contains(WS_EX_TOOLWINDOW) {
                continue;
            }
            let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
            if !owner.0.is_null() && !ex.contains(WS_EX_APPWINDOW) {
                continue;
            }
            let title = title_of(hwnd);
            if title.is_empty() || is_cloaked(hwnd) {
                continue;
            }
            let class = class_of(hwnd);
            if is_shell_desktop_class(&class) || class == "Shell_TrayWnd" || class == "Shell_SecondaryTrayWnd" {
                continue;
            }
            let minimized = IsIconic(hwnd).as_bool();
            let monitor = monitor_of(hwnd);
            let whole = !minimized && covers_monitor(hwnd);
            if let (false, false, Some(decided), Some(full)) = (minimized, ex.contains(WS_EX_TOPMOST), decided.get_mut(monitor), snap.fullscreen.get_mut(monitor)) {
                if !std::mem::replace(decided, true) {
                    *full = whole;
                }
            }
            if whole || (!minimized && IsZoomed(hwnd).as_bool()) {
                if let Some(covered) = snap.covered.get_mut(monitor) {
                    *covered = true;
                }
            }
            let attention = hwnd != foreground && shellmode::wants_attention(id_of(hwnd));
            snap.windows.push(WinInfo { hwnd: id_of(hwnd), title, exe: exe_of(pid), minimized, attention, monitor, ..Default::default() });
        }
        identity::complete(&mut snap.windows);
        // El programa de una de la Tienda es el suyo, no el anfitrión: también para los juegos.
        if let Some(front) = snap.windows.iter().find(|w| w.hwnd == snap.foreground) {
            snap.foreground_exe = front.exe.clone();
        }
        refresh_marks(&mut snap.windows);
        // Windows reutiliza los números de proceso: el de un programa cerrado puede ser luego otro.
        if let Some(known) = EXE_CACHE.lock().as_mut() {
            known.retain(|pid, _| seen.contains(pid));
        }

        let mut last = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut last).as_bool() {
            snap.idle_secs = GetTickCount().wrapping_sub(last.dwTime) / 1000;
        }
        snap
    }
}

/// Pone al día el progreso y las insignias de esas ventanas, sin volver a recorrerlas todas.
pub fn refresh_marks(windows: &mut [WinInfo]) {
    unsafe { taskband::complete(windows) }
}

/// Clic en una ventana de la barra: la trae al frente, o la minimiza si ya era la activa.
/// Expulsa una unidad extraíble: la cierra para todos, la desmonta (lo pendiente queda escrito) y
/// la suelta. Si algún programa tiene un archivo abierto no la fuerza: lo dice y la deja como está.
pub fn eject(mount: &str) -> Result<(), String> {
    use windows::Win32::Storage::FileSystem::{CreateFileW, GetDriveTypeW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows::Win32::System::Ioctl::{FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA};
    use windows::Win32::System::IO::DeviceIoControl;
    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_CDROM: u32 = 5;
    const READ: u32 = 0x8000_0000;
    const WRITE: u32 = 0x4000_0000;
    let letter = match mount.as_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => *letter as char,
        _ => return Err("no es una unidad con letra".into()),
    };
    unsafe {
        let access = match GetDriveTypeW(&HSTRING::from(format!("{letter}:\\"))) {
            DRIVE_REMOVABLE => READ | WRITE,
            // Un disco o una imagen montada: expulsarla es desmontarla.
            DRIVE_CDROM => READ,
            _ => return Err("no es una unidad extraíble".into()),
        };
        let volume = CreateFileW(&HSTRING::from(format!("\\\\.\\{letter}:")), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
            .map_err(|err| format!("Windows no deja abrirla ({})", err.message()))?;
        let order = |code: u32| DeviceIoControl(volume, code, None, 0, None, 0, None, None);
        // El antivirus o el indizador pueden tenerla cogida un momento.
        let locked = (0..10).any(|attempt| {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(200));
            }
            order(FSCTL_LOCK_VOLUME).is_ok()
        });
        let done = if !locked {
            Err("algún programa tiene archivos abiertos en ella".to_string())
        } else {
            order(FSCTL_DISMOUNT_VOLUME).and_then(|_| order(IOCTL_STORAGE_EJECT_MEDIA)).map_err(|err| err.message())
        };
        let _ = CloseHandle(volume);
        done
    }
}

/// Las ventanas visibles, de la usada hace menos a la usada hace más.
pub fn window_order() -> Vec<isize> {
    unsafe { visible_zorder().into_iter().map(|h| h.0 as isize).collect() }
}

/// Trae una ventana al frente. A diferencia de `activate_window`, no la minimiza si ya lo está.
pub fn bring_window(hwnd: isize) {
    let already = unsafe { GetForegroundWindow() == hwnd_of(hwnd) && !IsIconic(hwnd_of(hwnd)).as_bool() };
    if !already {
        activate_window(hwnd);
    }
}

/// Deja el selector de ventanas encima de todo. Con Alt+Tab no toma el foco: así, al soltar,
/// la ventana de la que se venía sigue siendo la anterior.
pub fn place_switcher(at: [i32; 4], focus: bool) -> bool {
    unsafe {
        let Some(hwnd) = own_window(super::SWITCHER_TITLE) else { return false };
        ensure_ex_style(hwnd, WS_EX_TOOLWINDOW);
        let flags = SWP_SHOWWINDOW;
        put(hwnd, HWND_TOPMOST, at, if focus { flags } else { flags | SWP_NOACTIVATE });
        if focus {
            take_front(hwnd);
        }
        true
    }
}

/// Dónde está el ratón ahora mismo, en píxeles de pantalla.
pub fn cursor_at() -> Option<[i32; 2]> {
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at) }.ok()?;
    Some([at.x, at.y])
}

/// La miniatura de un botón de la barra: encima de todo y sin tomar el foco.
pub fn place_peek(at: [i32; 4]) -> bool {
    unsafe {
        let Some(hwnd) = own_window(super::PEEK_TITLE) else { return false };
        ensure_ex_style(hwnd, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
        put(hwnd, HWND_TOPMOST, at, SWP_SHOWWINDOW | SWP_NOACTIVATE)
    }
}

/// La ventana de los avisos, si se ha enseñado (0 = no hay).
static TOASTS_HWND: AtomicIsize = AtomicIsize::new(0);

/// El Director también va encima de todo, y al abrirse taparía los avisos que ya estaban a la vista.
fn keep_toasts_above_director() {
    let id = TOASTS_HWND.load(Ordering::Relaxed);
    if id == 0 {
        return;
    }
    unsafe {
        let hwnd = hwnd_of(id);
        if !IsWindow(Some(hwnd)).as_bool() {
            TOASTS_HWND.store(0, Ordering::Relaxed);
            return;
        }
        let Some(director) = own_window(LAUNCHER_TITLE) else { return };
        let mut above = hwnd;
        while let Ok(next) = GetWindow(above, GW_HWNDPREV) {
            if next == director {
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                return;
            }
            above = next;
        }
    }
}

/// WS_EX_NOACTIVATE no basta cuando delante está otra ventana de este mismo programa: el clic le
/// quitaba el foco al Director, que se cierra al perderlo.
unsafe extern "system" fn toasts_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

/// La ventana de los avisos: encima de todo, sin tomar el foco y del tamaño justo, para que el resto
/// de la pantalla siga recibiendo los clics. Nace transparente al ratón (ver `app.rs`) y así sigue
/// hasta el primer dibujo: antes no tiene estos estilos y un clic le daría el foco.
pub fn place_toasts(at: [i32; 4], opacity: f32, round: bool, raise: bool) -> bool {
    unsafe {
        let Some(hwnd) = own_window(super::TOASTS_TITLE) else { return false };
        if TOASTS_HWND.swap(id_of(hwnd), Ordering::Relaxed) != id_of(hwnd) {
            let _ = SetWindowSubclass(hwnd, Some(toasts_proc), 0x4C45, 0);
        }
        let style = ex_style(hwnd);
        let wanted = (style | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED) & !WS_EX_TRANSPARENT;
        if style != wanted {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted.0 as isize);
        }
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (opacity.clamp(0.0, 1.0) * 255.0) as u8, LWA_ALPHA);
        let now = window_rect(hwnd);
        if !raise && [now.left, now.top, now.right, now.bottom] == at && IsWindowVisible(hwnd).as_bool() {
            return true;
        }
        let corners: i32 = if round { 2 } else { 1 }; // DWMWCP_ROUND, DWMWCP_DONOTROUND
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corners as *const i32 as *const c_void, std::mem::size_of::<i32>() as u32);
        put(hwnd, HWND_TOPMOST, at, SWP_SHOWWINDOW | SWP_NOACTIVATE)
    }
}

/// ¿Tiene el foco el selector? `None` mientras Windows lo está pasando de una ventana a otra.
pub fn switcher_has_focus() -> Option<bool> {
    unsafe {
        let front = GetForegroundWindow();
        let own = own_window(super::SWITCHER_TITLE)?;
        (!front.is_invalid()).then(|| front == own)
    }
}

/// ¿Ha enseñado ya la biblioteca de ventanas la del selector? Hasta terminar el primer dibujo la da
/// por escondida: enseñarla antes desde aquí acaba en que la vuelve a esconder y pierde el foco.
pub fn switcher_shown() -> bool {
    unsafe { own_window(super::SWITCHER_TITLE).is_some_and(|hwnd| IsWindowVisible(hwnd).as_bool()) }
}

/// El programa que está delante y la clase de su ventana (diagnóstico; sin el título).
pub fn front_window() -> String {
    unsafe {
        let front = GetForegroundWindow();
        let exe = exe_of(pid_of(front));
        format!("{} ({})", exe.rsplit('\\').next().unwrap_or_default(), class_of(front))
    }
}

/// ¿Se ha pulsado algún botón del ratón desde la última vez que se preguntó?
pub fn mouse_pressed() -> bool {
    // Sin parar en el primero: preguntar es lo que borra la marca de cada botón.
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().filter(|key| unsafe { GetAsyncKeyState(key.0 as i32) } != 0).count() > 0
}

pub fn hide_switcher() {
    show_previews(super::SWITCHER_TITLE, &[]);
    unsafe {
        if let Some(hwnd) = own_window(super::SWITCHER_TITLE) {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

struct Preview {
    /// Título de la ventana de LightDesktop que la enseña.
    host: &'static str,
    hwnd: isize,
    thumb: isize,
    area: [i32; 4],
}

/// Miniaturas en vivo puestas ahora mismo.
static PREVIEWS: Mutex<Vec<Preview>> = Mutex::new(Vec::new());

/// Coloca sobre una ventana de LightDesktop la imagen en vivo de cada ventana, sin deformarla, y retira las que
/// ya no están en la lista. Las compone Windows: aquí no se copia ni un píxel.
pub fn show_previews(host: &'static str, items: &[(isize, [i32; 4])]) {
    let mut shown = PREVIEWS.lock();
    if items.is_empty() && !shown.iter().any(|p| p.host == host) {
        return;
    }
    unsafe {
        shown.retain(|p| {
            let keep = p.host != host || items.iter().any(|(hwnd, _)| *hwnd == p.hwnd);
            if !keep {
                let _ = DwmUnregisterThumbnail(p.thumb);
            }
            keep
        });
        let Some(window) = own_window(host) else { return };
        for (hwnd, area) in items {
            let at = shown.iter().position(|p| p.host == host && p.hwnd == *hwnd);
            if at.is_some_and(|at| shown[at].area == *area) {
                continue;
            }
            let thumb = match at {
                Some(at) => shown[at].thumb,
                None => match DwmRegisterThumbnail(window, hwnd_of(*hwnd)) {
                    Ok(thumb) => {
                        shown.push(Preview { host, hwnd: *hwnd, thumb, area: *area });
                        thumb
                    }
                    Err(_) => continue,
                },
            };
            let size = DwmQueryThumbnailSourceSize(thumb).unwrap_or_default();
            let (w, h) = ((area[2] - area[0]) as f32, (area[3] - area[1]) as f32);
            let fit = if size.cx > 0 && size.cy > 0 { (w / size.cx as f32).min(h / size.cy as f32).min(1.0) } else { continue };
            let (dw, dh) = ((size.cx as f32 * fit) as i32, (size.cy as f32 * fit) as i32);
            let (x, y) = (area[0] + (w as i32 - dw) / 2, area[1] + (h as i32 - dh) / 2);
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: RECT { left: x, top: y, right: x + dw, bottom: y + dh },
                fVisible: true.into(),
                opacity: 255,
                ..Default::default()
            };
            let _ = DwmUpdateThumbnailProperties(thumb, &properties);
            if let Some(p) = shown.iter_mut().find(|p| p.host == host && p.hwnd == *hwnd) {
                p.area = *area;
            }
        }
    }
}

/// Cuántas miniaturas hay puestas ahora mismo (para las pruebas).
pub fn preview_count() -> usize {
    PREVIEWS.lock().len()
}

pub fn activate_window(hwnd: isize) {
    unsafe {
        let hwnd = hwnd_of(hwnd);
        if !IsWindow(Some(hwnd)).as_bool() {
            return;
        }
        if GetForegroundWindow() == hwnd && !IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
            return;
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if !SetForegroundWindow(hwnd).as_bool() {
            SwitchToThisWindow(hwnd, true);
        }
    }
}

/// Sin esperarla: puede ser de un programa que ahora no contesta.
pub fn minimize_window(hwnd: isize) {
    unsafe {
        let _ = ShowWindowAsync(hwnd_of(hwnd), SW_MINIMIZE);
    }
}

/// ¿Sigue existiendo esa ventana? (Aunque ahora no se vea: otro escritorio, escondida…)
pub fn window_alive(hwnd: isize) -> bool {
    unsafe { IsWindow(Some(hwnd_of(hwnd))).as_bool() }
}

pub fn close_window(hwnd: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd_of(hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

// ---------------------------------------------------------------------------
// Abrir cosas
// ---------------------------------------------------------------------------

unsafe fn shell_open(file: &str, params: Option<&str>) -> bool {
    let file = HSTRING::from(file);
    let params = params.map(HSTRING::from);
    let params_ptr = params.as_ref().map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr()));
    let result = ShellExecuteW(None, w!("open"), &file, params_ptr, PCWSTR::null(), SW_SHOWNORMAL);
    result.0 as isize > 32
}

pub fn launch(launch: &Launch) -> bool {
    unsafe {
        // Como shell, `explorer.exe` a secas no abre una carpeta: intenta ser el shell.
        if super::is_shell() && shellmode::is_bare_explorer(launch) {
            return shellmode::open_explorer();
        }
        match launch {
            Launch::AppsFolder(id) if super::is_shell() && id.to_ascii_lowercase().starts_with(crate::apps::WINDOWS_SETTINGS) => open_windows_settings(),
            Launch::AppsFolder(id) if super::is_shell() && id.contains('!') => shellmode::activate_app(id),
            Launch::AppsFolder(id) => {
                // `shell:AppsFolder` lo abre Explorer: sin él, lo mismo que tiene apuntado.
                if let Some((program, arguments)) = super::is_shell().then(|| jumplist::classic_app(id)).flatten() {
                    return shell_open(&program, (!arguments.is_empty()).then_some(arguments.as_str()));
                }
                let target = format!("shell:AppsFolder\\{id}");
                shell_open(&target, None) || shell_open("explorer.exe", Some(&target))
            }
            Launch::Path(path) => shellmode::open_with_manager(Some(path)) || shell_open(path, None),
            Launch::Url(url) => shell_open(url, None),
            // Pide permiso y puede tardar: lo abre `Shared::open_toolkit` en un hilo aparte.
            Launch::Toolkit => false,
        }
    }
}

/// Otra ventana de una aplicación, con lo que ella misma dice que hay que ejecutar.
pub fn open_command(command: &str) -> bool {
    let command = crate::startup::expand_env(command, |name| std::env::var(name).ok());
    let (program, arguments) = crate::startup::split_command(&command);
    !program.is_empty() && open_with_args(&program, &arguments)
}

pub fn open_path(path: &str) -> bool {
    launch(&Launch::Path(path.to_string()))
}

// ---------------------------------------------------------------------------
// Iconos
// ---------------------------------------------------------------------------

/// Pide al shell el icono de un fichero, acceso directo o elemento de `shell:AppsFolder`.
/// Debe llamarse desde un hilo con COM inicializado (el hilo de iconos lo hace).
pub fn extract_icon(key: &str, size: u32) -> Option<IconImage> {
    com_init();
    if key.starts_with(identity::RESOURCE) || key.starts_with(identity::WORN) {
        return identity::icon(key, size);
    }
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(key), None).ok()?;
        let factory: IShellItemImageFactory = item.cast().ok()?;
        let side = size as i32;
        let bitmap = factory
            .GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY)
            .or_else(|_| factory.GetImage(SIZE { cx: side, cy: side }, SIIGBF_RESIZETOFIT))
            .ok()?;

        let mut info = BITMAP::default();
        let got = GetObjectW(
            HGDIOBJ(bitmap.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut info as *mut BITMAP as *mut c_void),
        );
        let (width, height) = (info.bmWidth, info.bmHeight.abs());
        if got == 0 || width <= 0 || height <= 0 || width > 512 || height > 512 {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            return None;
        }

        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // de arriba abajo
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr() as *mut c_void),
            &mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        if lines == 0 {
            return None;
        }

        // BGRA -> RGBA. Si no trae canal alfa (todo a cero), lo damos por opaco.
        let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2);
            if !has_alpha {
                p[3] = 255;
            }
        }
        Some(IconImage { width: width as u32, height: height as u32, rgba: pixels })
    }
}

// ---------------------------------------------------------------------------
// Escaneo de aplicaciones
// ---------------------------------------------------------------------------

unsafe fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
    let text = pwstr_take(path);
    if text.is_empty() {
        None
    } else {
        Some(PathBuf::from(text))
    }
}

/// ¿Es una app de la Store de las de verdad (no un programa clásico empaquetado, como Terminal)?
/// Su marco lo pone Explorer; Windows lo apunta en «HostEnvironment» (1) de cada elemento.
unsafe fn drawn_by_explorer(item: &IShellItem) -> bool {
    use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;
    let mut key = Default::default();
    PSGetPropertyKeyFromName(w!("System.AppUserModel.HostEnvironment"), &mut key).is_ok()
        && item.cast::<IShellItem2>().and_then(|item| item.GetUInt32(&key)).map_or(false, |host| host == 1)
}

/// Todo lo que Windows lista en "Todas las aplicaciones" (clásicas y de la Store).
unsafe fn scan_apps_folder(out: &mut Vec<RawApp>) {
    let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None) else { return };
    let Ok(items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return };
    loop {
        let mut slot: [Option<IShellItem>; 1] = [None];
        let mut fetched = 0u32;
        if items.Next(&mut slot, Some(&mut fetched)).is_err() || fetched == 0 {
            break;
        }
        let Some(item) = slot[0].take() else { break };
        let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).map(|p| pwstr_take(p)).unwrap_or_default();
        let id = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map(|p| pwstr_take(p)).unwrap_or_default();
        if name.trim().is_empty() || id.is_empty() {
            continue;
        }
        let packaged = id.contains('!');
        let native_id = if packaged && drawn_by_explorer(&item) { crate::apps::DRAWN_BY_EXPLORER.to_string() } else { String::new() };
        out.push(RawApp {
            name,
            icon_key: format!("shell:AppsFolder\\{id}"),
            launch: Launch::AppsFolder(id),
            target: String::new(),
            folder: String::new(),
            source: if packaged { Source::Store } else { Source::StartMenu },
            native_id,
        });
    }
}

/// Resuelve el destino de un acceso directo .lnk.
unsafe fn resolve_link(path: &Path) -> String {
    resolve_link_with_arguments(path).0
}

/// Destino y argumentos de un acceso directo .lnk.
unsafe fn resolve_link_with_arguments(path: &Path) -> (String, String) {
    let nothing = || (String::new(), String::new());
    let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else {
        return nothing();
    };
    let Ok(file) = link.cast::<IPersistFile>() else { return nothing() };
    let wide_path = wide(&path.to_string_lossy());
    if file.Load(PCWSTR(wide_path.as_ptr()), STGM_READ).is_err() {
        return nothing();
    }
    let text = |buf: &[u16]| String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)]);
    let mut buf = [0u16; 1024];
    if link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_err() {
        return nothing();
    }
    let target = text(&buf);
    let mut buf = [0u16; 1024];
    let arguments = if link.GetArguments(&mut buf).is_ok() { text(&buf) } else { String::new() };
    (target, arguments)
}

/// Accesos directos del menú Inicio: aportan la ruta real y la carpeta, que ayudan a clasificar.
unsafe fn scan_start_menu(root: &Path, out: &mut Vec<RawApp>) {
    fn walk(dir: &Path, depth: usize, files: &mut Vec<PathBuf>) {
        if depth > 5 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, depth + 1, files);
            } else if path.extension().and_then(|e| e.to_str()).map_or(false, |e| e.eq_ignore_ascii_case("lnk")) {
                files.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(root, 0, &mut files);

    for path in files {
        let Some(name) = path.file_stem().map(|s| s.to_string_lossy().to_string()) else { continue };
        let folder = path
            .parent()
            .and_then(|p| p.strip_prefix(root).ok())
            .map(|p| p.to_string_lossy().replace('\\', " "))
            .unwrap_or_default();
        let lnk = path.to_string_lossy().to_string();
        out.push(RawApp {
            name,
            target: resolve_link(&path),
            folder,
            launch: Launch::Path(lnk.clone()),
            source: Source::StartMenu,
            icon_key: lnk,
            native_id: String::new(),
        });
    }
}

/// Lista completa de aplicaciones instaladas, sin clasificar.
pub fn scan_apps() -> Vec<RawApp> {
    com_init();
    let mut out = Vec::new();
    unsafe {
        scan_apps_folder(&mut out);
        for id in [&FOLDERID_CommonPrograms, &FOLDERID_Programs] {
            if let Some(root) = known_folder(id) {
                scan_start_menu(&root, &mut out);
            }
        }
    }

    // Steam: la ruta del cliente está en el registro.
    let steam_root = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Software\\Valve\\Steam")
        .ok()
        .and_then(|key| key.get_value::<String, _>("SteamPath").ok())
        .map(|p| PathBuf::from(p.replace('/', "\\")));
    if let Some(root) = steam_root {
        out.extend(stores::scan_steam(&root));
    }

    // Epic: manifiestos en ProgramData.
    let program_data = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
    let epic = PathBuf::from(program_data).join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests");
    out.extend(stores::scan_epic(&epic));
    out
}

// ---------------------------------------------------------------------------
// Escritorio, batería y salud
// ---------------------------------------------------------------------------

/// Ficheros de las carpetas Escritorio (usuario y pública).
pub fn desktop_items() -> Vec<DesktopItem> {
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    let mut out: Vec<DesktopItem> = Vec::new();
    let roots: Vec<PathBuf> = unsafe {
        [&FOLDERID_Desktop, &FOLDERID_PublicDesktop].into_iter().filter_map(|id| known_folder(id)).collect()
    };
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.file_attributes() & (HIDDEN | SYSTEM) != 0 {
                continue;
            }
            let file_name = entry.file_name().to_string_lossy().to_string();
            if file_name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let is_dir = meta.is_dir();
            let group = desktop_group(&file_name, is_dir);
            let lower = file_name.to_lowercase();
            let name = if !is_dir && (lower.ends_with(".lnk") || lower.ends_with(".url")) {
                file_name[..file_name.len() - 4].to_string()
            } else {
                file_name
            };
            out.push(DesktopItem { name, path: entry.path().to_string_lossy().to_string(), is_dir, group });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out.dedup_by(|a, b| a.path == b.path);
    out
}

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
// Instalación y arranque con Windows
// ---------------------------------------------------------------------------

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn installed_exe() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    Some(PathBuf::from(local).join("Programs").join("LightDesktop").join("LightDesktop.exe"))
}

fn start_menu_shortcut() -> Option<PathBuf> {
    unsafe { known_folder(&FOLDERID_Programs).map(|p| p.join("LightDesktop.lnk")) }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(RUN_KEY).map_err(|e| e.to_string())?;
    if enabled {
        // Preferimos la copia instalada; si no existe, el ejecutable actual.
        let exe = installed_exe()
            .filter(|p| p.exists())
            .or_else(|| std::env::current_exe().ok())
            .ok_or("no se pudo localizar el ejecutable")?;
        key.set_value("LightDesktop", &format!("\"{}\"", exe.display())).map_err(|e| e.to_string())
    } else {
        match key.delete_value("LightDesktop") {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Copia el ejecutable a %LOCALAPPDATA%\Programs\LightDesktop y crea el acceso del menú Inicio.
pub fn install_self() -> Result<String, String> {
    let target = installed_exe().ok_or("no existe LOCALAPPDATA")?;
    let current = std::env::current_exe().map_err(|e| e.to_string())?;
    if current != target {
        crate::update::put(&current, &target).map_err(|e| format!("no se pudo copiar el ejecutable: {e}"))?;
    }

    com_init();
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        link.SetPath(&HSTRING::from(target.to_string_lossy().as_ref())).map_err(|e| e.to_string())?;
        link.SetDescription(w!("LightDesktop: barra, fondo dinámico y lanzador")).map_err(|e| e.to_string())?;
        if let Some(shortcut) = start_menu_shortcut() {
            let file: IPersistFile = link.cast().map_err(|e| e.to_string())?;
            let wide_path = wide(&shortcut.to_string_lossy());
            file.Save(PCWSTR(wide_path.as_ptr()), true).map_err(|e| e.to_string())?;
        }
    }
    Ok(target.to_string_lossy().to_string())
}

/// Quita el arranque automático y el acceso directo (el ejecutable en uso no se puede borrar).
pub fn uninstall_self() -> Result<(), String> {
    set_autostart(false)?;
    if let Some(shortcut) = start_menu_shortcut() {
        let _ = std::fs::remove_file(shortcut);
    }
    restore_native_taskbar();
    Ok(())
}

// ---------------------------------------------------------------------------
// Atajo global y fuentes
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Modo shell: LightDesktop en lugar de Explorer
// ---------------------------------------------------------------------------

const WINLOGON_KEY: &str = "Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon";

/// Donde se guarda el shell que tuviera el usuario antes de instalar el nuestro (si no era Explorer).
fn previous_shell_file() -> PathBuf {
    data_dir().join("shell-previous")
}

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

/// El shell apuntado para este usuario, si lo hay (sin valor, Windows usa el de la máquina).
pub fn shell_command() -> Option<String> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let command: String = hkcu.open_subkey(WINLOGON_KEY).ok()?.get_value("Shell").ok()?;
    Some(command).filter(|c| !c.trim().is_empty())
}

/// Apunta LightDesktop como shell de este usuario (solo de este; no pide administrador).
/// Surte efecto en el siguiente inicio de sesión. Devuelve la orden apuntada.
pub fn shell_install() -> Result<String, String> {
    let exe = install_self()?;
    let command = format!("\"{exe}\" --shell");
    if let Some(previous) = shell_command().filter(|c| !crate::shell::is_ours(c)) {
        let _ = std::fs::create_dir_all(data_dir());
        std::fs::write(previous_shell_file(), previous).map_err(|e| format!("no se pudo guardar el shell anterior: {e}"))?;
    }
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(WINLOGON_KEY).map_err(|e| e.to_string())?;
    key.set_value("Shell", &command).map_err(|e| e.to_string())?;
    Ok(command)
}

/// Deja de ser el shell del usuario: vuelve el que hubiera antes o, lo normal, Explorer.
/// Devuelve false si el shell apuntado no era LightDesktop (y entonces no toca nada).
pub fn shell_uninstall() -> Result<bool, String> {
    if !shell_command().as_deref().map_or(false, crate::shell::is_ours) {
        return Ok(false);
    }
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(WINLOGON_KEY).map_err(|e| e.to_string())?;
    match std::fs::read_to_string(previous_shell_file()).ok().filter(|p| !p.trim().is_empty()) {
        Some(previous) => key.set_value("Shell", &previous.trim().to_string()).map_err(|e| e.to_string())?,
        None => key.delete_value("Shell").map_err(|e| e.to_string())?,
    }
    let _ = std::fs::remove_file(previous_shell_file());
    Ok(true)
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

#[cfg(test)]
mod tests {
    use super::{gap_faults, overlap, split_bar_span, RECT};

    #[test]
    fn a_wrong_gap_is_told_from_someone_elses_bar() {
        let rect = |left, top, right, bottom| RECT { left, top, right, bottom };
        // Vistos en Windows al cambiar de principal: el hueco de la escala de antes…
        let (bounds, bar) = (rect(-1920, 100, 0, 1180), rect(-1920, 100, 0, 155));
        assert_eq!(gap_faults(&rect(-1920, 144, 0, 1180), &bounds, &bar, true, 60), (true, false));
        // …y el de la barra de Windows, que está escondida.
        assert_eq!(gap_faults(&rect(-1920, 155, 0, 1120), &bounds, &bar, true, 60), (false, true));
        assert_eq!(gap_faults(&rect(-1920, 155, 0, 1180), &bounds, &bar, true, 60), (false, false));
        // La barra acoplada de otro programa no se toca, ni debajo ni delante de la nuestra.
        assert_eq!(gap_faults(&rect(-1920, 185, 0, 1140), &bounds, &bar, true, 60), (false, false));
        // Con la nuestra abajo.
        let bar = rect(-1920, 1125, 0, 1180);
        assert_eq!(gap_faults(&rect(-1920, 100, 0, 1125), &bounds, &bar, false, 60), (false, false));
        assert_eq!(gap_faults(&rect(-1920, 160, 0, 1136), &bounds, &bar, false, 60), (true, true));
    }

    #[test]
    fn a_bar_from_another_monitor_counts_only_if_it_crosses() {
        let rect = |left, top, right, bottom| RECT { left, top, right, bottom };
        // El principal pasa de 1920x1080 a 2560x1440: la barra del de la derecha seguía en 1920,0.
        let monitor = rect(0, 0, 2560, 1440);
        assert!(overlap(&rect(1920, 0, 3120, 55), &monitor));
        // Las de los monitores de al lado solo se tocan por el canto, también con coordenadas negativas.
        assert!(!overlap(&rect(2560, 0, 3926, 55), &monitor));
        assert!(!overlap(&rect(-1920, 100, 0, 155), &monitor));
        assert!(!overlap(&rect(0, -55, 1600, 0), &monitor));
    }

    #[test]
    fn bar_takes_the_place_of_the_hidden_taskbar() {
        // Barra de Windows de 32 px oculta en el mismo borde: la nuestra (44) empieza en el
        // borde del monitor y solo reserva los 12 px que sobresalen.
        assert_eq!(split_bar_span(32, 32, 44), (0, 12));
        // Barra de Windows más alta a otra escala (48 px al 100 %, 72 al 150 %).
        assert_eq!(split_bar_span(48, 48, 44), (0, 0));
        assert_eq!(split_bar_span(72, 72, 66), (0, 0));
        assert_eq!(split_bar_span(60, 60, 66), (0, 6));
    }

    #[test]
    fn bar_without_hidden_taskbar_reserves_its_full_height() {
        // Barra de Windows en otro borde, en modo automático o sin ocultar.
        assert_eq!(split_bar_span(0, 0, 44), (0, 44));
        // En modo automático Explorer reserva un par de píxeles.
        assert_eq!(split_bar_span(2, 2, 44), (0, 42));
    }

    #[test]
    fn other_docked_bars_still_push_ours() {
        // Otra barra acoplada de 30 px y ninguna de Windows oculta.
        assert_eq!(split_bar_span(30, 0, 44), (30, 44));
        // Barra de Windows oculta (32) más otra acoplada (18): solo se recupera lo de Windows.
        assert_eq!(split_bar_span(50, 32, 44), (18, 12));
        // El grosor medido nunca descuenta más de lo que el sistema desplazó.
        assert_eq!(split_bar_span(10, 32, 44), (0, 34));
        assert_eq!(split_bar_span(-3, 32, 44), (0, 44));
    }
}
