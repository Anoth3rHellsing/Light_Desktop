//! Bandeja del sistema propia (experimental).
//!
//! `Shell_NotifyIcon` entrega los iconos a la ventana de clase `Shell_TrayWnd` que esté más
//! arriba. Aquí se crea una invisible, se mantiene por encima de la de Explorer y se atiende
//! su protocolo; todo lo que llega se reenvía además a la bandeja de Explorer, que así
//! conserva su estado (y sigue mostrando los avisos emergentes) por si se desactiva la
//! nuestra. Es la técnica que usan los shells alternativos; el formato de los mensajes y el
//! modelo están en `tray_wire`.

use super::super::tray_wire::{self as wire, TrayModel};
use super::super::{IconImage, TrayButton, TrayIcon};
use super::*;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::Arc;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};

const TIMER_KEEP_ON_TOP: usize = 1;
const TIMER_REANNOUNCE: usize = 2;
/// Solo por si se escapa algún aviso de `watch_explorer`.
const KEEP_ON_TOP_MS: u32 = 5000;
/// Mensaje interno de la bandeja de Explorer que hay que reenviar sin esperar respuesta.
const WM_TRAY_POSTED: u32 = WM_USER + 372;

#[derive(Default)]
struct Host {
    model: TrayModel,
    images: HashMap<u64, (u64, Arc<IconImage>)>,
    /// Dónde está dibujado cada icono, en píxeles de pantalla (para `Shell_NotifyIconGetRect`).
    rects: HashMap<u64, [i32; 4]>,
    /// Dónde está la barra del monitor principal.
    bar: Option<[i32; 4]>,
    image_counter: u64,
    on_change: Option<Arc<dyn Fn() + Send + Sync>>,
}

static HOST: Mutex<Option<Host>> = Mutex::new(None);
/// Globos de aviso pendientes de enseñar: (título, texto, icono). Solo se guardan en modo shell.
static BALLOONS: Mutex<Vec<(String, String, u64)>> = Mutex::new(Vec::new());
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ORDER_HOOK: AtomicIsize = AtomicIsize::new(0);
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static NOTIFY_HWND: AtomicIsize = AtomicIsize::new(0);
static FORWARD_HWND: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
/// Hasta cuándo (GetTickCount) un "TaskbarCreated" recibido es el eco del nuestro.
static OWN_ANNOUNCE_UNTIL: AtomicU32 = AtomicU32::new(0);

/// Los identificadores viajan recortados a 32 bits; se recuperan extendiendo el signo.
fn handle_from_u32(value: u32) -> *mut c_void {
    value as i32 as isize as *mut c_void
}

fn changed() {
    let callback = HOST.lock().as_ref().and_then(|h| h.on_change.clone());
    if let Some(callback) = callback {
        callback();
    }
}

pub fn tray_active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Los globos de aviso que han pedido los programas desde la última vez. Con Explorer los
/// dibuja él; sin Explorer se perderían.
pub fn tray_take_balloons() -> Vec<(String, String, u64)> {
    std::mem::take(&mut *BALLOONS.lock())
}

pub fn tray_icons() -> Vec<TrayIcon> {
    let host = HOST.lock();
    let Some(host) = host.as_ref() else { return Vec::new() };
    host.model
        .entries()
        .iter()
        .filter(|e| !e.hidden && !(crate::platform::is_shell() && wire::shown_by_the_bar(&e.guid)))
        .map(|e| TrayIcon { id: e.id, tip: e.tip.clone(), image: host.images.get(&e.id).map_or(0, |(gen, _)| *gen) })
        .collect()
}

pub fn tray_icon_image(id: u64) -> Option<Arc<IconImage>> {
    HOST.lock().as_ref()?.images.get(&id).map(|(_, image)| image.clone())
}

/// La barra avisa de dónde está y dónde ha dibujado cada icono (píxeles de pantalla: izq.,
/// arriba, der., abajo). La ventana invisible se coloca encima de la barra: hay programas
/// que preguntan dónde está `Shell_TrayWnd` para abrir sus ventanas al lado.
pub fn tray_set_rects(bar: [i32; 4], rects: Vec<(u64, [i32; 4])>) {
    if let Some(host) = HOST.lock().as_mut() {
        host.rects = rects.into_iter().collect();
        host.bar = Some(bar);
    }
    apply_bounds();
}

/// Lleva las ventanas invisibles a donde está la barra (si ya existen y se sabe dónde es).
fn apply_bounds() {
    let (bar, area) = {
        let host = HOST.lock();
        let Some(host) = host.as_ref() else { return };
        let Some(bar) = host.bar else { return };
        // Los iconos, juntos, hacen de "área de notificación".
        let area = host.rects.values().fold(None, |acc: Option<[i32; 4]>, r| {
            Some(acc.map_or(*r, |a| [a[0].min(r[0]), a[1].min(r[1]), a[2].max(r[2]), a[3].max(r[3])]))
        });
        (bar, area)
    };
    let (tray, notify) = (TRAY_HWND.load(Ordering::SeqCst), NOTIFY_HWND.load(Ordering::SeqCst));
    let [left, top, right, bottom] = bar;
    if tray == 0 || right <= left || bottom <= top {
        return;
    }
    unsafe {
        // Sin esperar respuesta: la ventana es de otro hilo.
        let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS;
        let _ = SetWindowPos(hwnd_of(tray), None, left, top, right - left, bottom - top, flags);
        if notify != 0 {
            let [l, t, r, b] = area.unwrap_or([right - 1, top, right, bottom]);
            let _ = SetWindowPos(hwnd_of(notify), None, l - left, t - top, (r - l).max(1), (b - t).max(1), flags);
        }
    }
}

/// Arranca la bandeja propia. `on_change` se llama (desde otro hilo) cuando hay que repintar.
pub fn tray_start(on_change: impl Fn() + Send + Sync + 'static) {
    if ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    *HOST.lock() = Some(Host { on_change: Some(Arc::new(on_change)), ..Default::default() });
    let spawned = std::thread::Builder::new().name("ld-tray".into()).spawn(|| unsafe {
        run_host();
        TRAY_HWND.store(0, Ordering::SeqCst);
        NOTIFY_HWND.store(0, Ordering::SeqCst);
        *HOST.lock() = None;
        ACTIVE.store(false, Ordering::SeqCst);
    });
    if spawned.is_err() {
        *HOST.lock() = None;
        ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// Cierra la bandeja propia y deja la de Explorer como estaba. No bloquea.
pub fn tray_stop() {
    let hwnd = TRAY_HWND.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(Some(hwnd_of(hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// La bandeja de Explorer vuelve a ser una ventana "siempre encima", como de fábrica.
pub(super) unsafe fn restore_explorer_tray_order() {
    if let Some(tray) = tray_window() {
        let _ = SetWindowPos(tray, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

unsafe fn announce_taskbar() {
    let message = TASKBAR_CREATED.load(Ordering::Relaxed);
    if message != 0 {
        OWN_ANNOUNCE_UNTIL.store(GetTickCount().wrapping_add(3000), Ordering::Relaxed);
        let _ = SendNotifyMessageW(HWND_BROADCAST, message, WPARAM(0), LPARAM(0));
    }
}

unsafe fn keep_on_top(own: HWND) {
    let first = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default();
    if first != own {
        let _ = SetWindowPos(own, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Windows avisa en cuanto Explorer cambia el orden de sus ventanas. Un icono puesto mientras su
/// bandeja está encima de la nuestra no nos llega nunca, así que no vale con mirar cada tanto.
unsafe fn watch_explorer() {
    let old = ORDER_HOOK.swap(0, Ordering::Relaxed);
    if old != 0 {
        let _ = UnhookWinEvent(HWINEVENTHOOK(old as *mut c_void));
    }
    let Some(explorer) = tray_window() else { return };
    let hook = SetWinEventHook(EVENT_OBJECT_REORDER, EVENT_OBJECT_REORDER, None, Some(on_reorder), pid_of(explorer), 0, WINEVENT_OUTOFCONTEXT);
    ORDER_HOOK.store(hook.0 as isize, Ordering::Relaxed);
}

unsafe extern "system" fn on_reorder(_hook: HWINEVENTHOOK, _event: u32, hwnd: HWND, _object: i32, _child: i32, _thread: u32, _time: u32) {
    let own = TRAY_HWND.load(Ordering::SeqCst);
    // El orden de las ventanas principales es cosa del escritorio; lo demás son controles de dentro.
    if own != 0 && hwnd == GetDesktopWindow() {
        keep_on_top(hwnd_of(own));
    }
}

unsafe fn run_host() {
    let instance: HINSTANCE = GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default();
    let tray_class = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(tray_proc),
        hInstance: instance,
        lpszClassName: w!("Shell_TrayWnd"),
        ..Default::default()
    };
    let notify_class = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(notify_proc),
        hInstance: instance,
        lpszClassName: w!("TrayNotifyWnd"),
        ..Default::default()
    };
    if RegisterClassW(&tray_class) == 0 {
        eprintln!("bandeja: no se pudo registrar la clase de ventana");
        return;
    }
    let notify_registered = RegisterClassW(&notify_class) != 0;

    let width = GetSystemMetrics(SM_CXSCREEN);
    let created = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        w!("Shell_TrayWnd"),
        PCWSTR::null(),
        WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
        0,
        0,
        width,
        24,
        None,
        None,
        Some(instance),
        None,
    );
    let Ok(hwnd) = created else {
        eprintln!("bandeja: no se pudo crear la ventana");
        let _ = UnregisterClassW(w!("Shell_TrayWnd"), Some(instance));
        if notify_registered {
            let _ = UnregisterClassW(w!("TrayNotifyWnd"), Some(instance));
        }
        return;
    };
    if notify_registered {
        // Algunos programas buscan esta ventana hija para saber dónde está la bandeja.
        let child = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("TrayNotifyWnd"),
            PCWSTR::null(),
            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            width,
            24,
            Some(hwnd),
            None,
            Some(instance),
            None,
        );
        NOTIFY_HWND.store(child.map_or(0, id_of), Ordering::SeqCst);
    }
    taskband::attach(hwnd, instance);
    TRAY_HWND.store(id_of(hwnd), Ordering::SeqCst);
    apply_bounds();
    TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);

    // La de Explorer al fondo y la nuestra arriba: a partir de aquí los iconos llegan aquí.
    if let Some(explorer) = tray_window() {
        FORWARD_HWND.store(id_of(explorer), Ordering::Relaxed);
        let _ = SetWindowPos(explorer, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    keep_on_top(hwnd);
    // Como shell no hay bandeja de Explorer con la que disputarse el sitio: sobra vigilar.
    if !crate::platform::is_shell() {
        watch_explorer();
        SetTimer(Some(hwnd), TIMER_KEEP_ON_TOP, KEEP_ON_TOP_MS, None);
    }
    // Pide a todos los programas que vuelvan a registrar sus iconos.
    announce_taskbar();
    // Con LowEnd se ahorran: expulsar un USB está también en Director › Dispositivo.
    if crate::platform::is_shell() && !crate::theme::low_end() {
        session::start_tray_services();
    }

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    let _ = UnregisterClassW(w!("Shell_TrayWnd"), Some(instance));
    if notify_registered {
        let _ = UnregisterClassW(w!("TrayNotifyWnd"), Some(instance));
    }
    restore_explorer_tray_order();
}

unsafe fn forward_target() -> Option<HWND> {
    let cached = hwnd_of(FORWARD_HWND.load(Ordering::Relaxed));
    if !cached.0.is_null() && IsWindow(Some(cached)).as_bool() {
        return Some(cached);
    }
    let found = tray_window();
    FORWARD_HWND.store(found.map_or(0, id_of), Ordering::Relaxed);
    found
}

/// Pasa el mensaje a la bandeja de Explorer. Con tiempo límite: si Explorer está colgado no
/// queremos colgar con él a quien nos llamó.
unsafe fn forward(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(target) = forward_target() else { return DefWindowProcW(hwnd, msg, wparam, lparam) };
    if msg == WM_TRAY_POSTED {
        let _ = PostMessageW(Some(target), msg, wparam, lparam);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let mut result = 0usize;
    SendMessageTimeoutW(target, msg, wparam, lparam, SMTO_ABORTIFHUNG, 3000, Some(&mut result));
    LRESULT(result as isize)
}

/// Reenvía a Explorer un mensaje de barra acoplada (`SHAppBarMessage`) hecho desde este mismo
/// proceso, es decir, por nuestras propias barras.
///
/// `SHAppBarMessage` manda el mensaje a la ventana `Shell_TrayWnd` que esté más arriba, que con
/// la bandeja propia es la nuestra, y devuelve el rectángulo por memoria compartida con el
/// proceso de esa ventana. Si ese proceso es el que llama, la «memoria compartida» es un simple
/// puntero local: reenviado tal cual, Explorer no puede leerlo, no corrige la posición pedida
/// (`ABM_QUERYPOS`) y no reserva el hueco (`ABM_SETPOS`). Aquí se le da a Explorer una copia
/// que sí puede abrir y se trae de vuelta lo que conteste.
///
/// Devuelve `None` si el mensaje no es de este proceso o no lleva memoria compartida: entonces
/// vale el reenvío normal.
unsafe fn forward_own_appbar(wparam: WPARAM, kind: usize, bytes: &[u8]) -> Option<LRESULT> {
    let own = GetCurrentProcessId();
    let (shared, shared_pid) = wire::appbar_shared(bytes)?;
    if shared_pid != own || pid_of(HWND(wparam.0 as *mut c_void)) != own {
        return None;
    }
    let target = forward_target()?;
    let target_pid = pid_of(target);
    if target_pid == 0 || target_pid == own {
        return None;
    }
    let local = SHLockShared(HANDLE(shared as usize as *mut c_void), own);
    if local.is_null() {
        return None;
    }
    let size = wire::APPBAR_SHARED_SIZE;
    let remote = SHAllocShared(Some(local as *const c_void), size as u32, target_pid);
    if remote.0.is_null() {
        let _ = SHUnlockShared(local);
        return None;
    }
    let mut message = wire::appbar_with_shared(bytes, remote.0 as usize as u64, target_pid);
    let copy = COPYDATASTRUCT { dwData: kind, cbData: message.len() as u32, lpData: message.as_mut_ptr() as *mut c_void };
    let mut result = 0usize;
    SendMessageTimeoutW(
        target,
        WM_COPYDATA,
        wparam,
        LPARAM(&copy as *const COPYDATASTRUCT as isize),
        SMTO_ABORTIFHUNG,
        3000,
        Some(&mut result),
    );
    let answer = SHLockShared(remote, target_pid);
    if !answer.is_null() {
        std::ptr::copy_nonoverlapping(answer as *const u8, local as *mut u8, size);
        let _ = SHUnlockShared(answer);
    }
    let _ = SHFreeShared(remote, target_pid);
    let _ = SHUnlockShared(local);
    Some(LRESULT(result as isize))
}

unsafe extern "system" fn notify_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            if lparam.0 != 0 {
                let data = &*(lparam.0 as *const COPYDATASTRUCT);
                if !data.lpData.is_null() && data.cbData > 0 && data.cbData < 0x10000 {
                    let bytes = std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize);
                    match data.dwData {
                        wire::COPYDATA_NOTIFY_ICON => {
                            let ours = on_icon_message(bytes);
                            let explorer = forward(hwnd, msg, wparam, lparam);
                            return LRESULT((ours || explorer.0 != 0) as isize);
                        }
                        wire::COPYDATA_ICON_RECT => {
                            if let Some(corner) = icon_corner(bytes) {
                                return LRESULT(corner);
                            }
                        }
                        // Barras acopladas (la nuestra incluida): eso lo sigue llevando Explorer.
                        // Sin él, nosotros.
                        wire::COPYDATA_APPBAR => {
                            if crate::platform::is_shell() {
                                return appbars::answer(hwnd, bytes).unwrap_or_default();
                            }
                            if let Some(result) = forward_own_appbar(wparam, data.dwData, bytes) {
                                return result;
                            }
                        }
                        _ => {}
                    }
                }
            }
            forward(hwnd, msg, wparam, lparam)
        }
        appbars::WM_APPLY_DOCKED => {
            appbars::apply(wparam.0 as u32);
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            if crate::platform::is_shell() {
                appbars::display_changed();
                changed();
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_KEEP_ON_TOP {
                keep_on_top(hwnd);
            } else if wparam.0 == TIMER_REANNOUNCE {
                let _ = KillTimer(Some(hwnd), TIMER_REANNOUNCE);
                keep_on_top(hwnd);
                watch_explorer(); // es otro proceso
                announce_taskbar();
            }
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGED => {
            // Nadie debe llegar a ver esta ventana: si algo la muestra, se vuelve a esconder.
            let pos = &*(lparam.0 as *const WINDOWPOS);
            if pos.flags.contains(SWP_SHOWWINDOW) {
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_VISIBLE.0 as isize));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            let _ = KillTimer(Some(hwnd), TIMER_KEEP_ON_TOP);
            let hook = ORDER_HOOK.swap(0, Ordering::Relaxed);
            if hook != 0 {
                let _ = UnhookWinEvent(HWINEVENTHOOK(hook as *mut c_void));
            }
            taskband::detach(hwnd);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_ACTIVATEAPP | WM_COMMAND => forward(hwnd, msg, wparam, lparam),
        _ if msg >= WM_USER => {
            let taskbar_created = TASKBAR_CREATED.load(Ordering::Relaxed);
            if taskbar_created != 0 && msg == taskbar_created {
                // Explorer ya recibe este aviso por su cuenta. Si no es el eco del nuestro, es que
                // Explorer se ha reiniciado: volvemos a ponernos encima y a pedir los iconos.
                let now = GetTickCount();
                let own = OWN_ANNOUNCE_UNTIL.load(Ordering::Relaxed).wrapping_sub(now) <= 3000;
                if !own {
                    FORWARD_HWND.store(0, Ordering::Relaxed);
                    SetTimer(Some(hwnd), TIMER_REANNOUNCE, 1500, None);
                }
                return LRESULT(0);
            }
            forward(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Un programa ha llamado a `Shell_NotifyIcon`. Devuelve lo que le contestamos.
unsafe fn on_icon_message(bytes: &[u8]) -> bool {
    let Some(message) = wire::parse_tray_data(bytes) else { return false };
    // La imagen se copia ya: el programa puede destruir su HICON en cuanto volvamos.
    let wants_image = matches!(message.message, wire::NIM_ADD | wire::NIM_MODIFY) && message.flags & wire::NIF_ICON != 0;
    let image = if wants_image && message.hicon != 0 { icon_to_image(HICON(handle_from_u32(message.hicon))) } else { None };

    let applied = {
        let mut host = HOST.lock();
        let Some(host) = host.as_mut() else { return false };
        let applied = host.model.apply(&message);
        if let Some((id, hicon)) = applied.image {
            match image {
                Some(image) => {
                    host.image_counter += 1;
                    let generation = host.image_counter;
                    host.images.insert(id, (generation, Arc::new(image)));
                }
                // Sin icono a propósito: se queda con las iniciales.
                None if hicon == 0 => {
                    host.images.remove(&id);
                }
                // No se pudo leer: mejor la imagen anterior que ninguna.
                None => {}
            }
        }
        if let Some(id) = applied.removed {
            host.images.remove(&id);
            host.rects.remove(&id);
        }
        applied
    };
    let balloon = crate::platform::is_shell() && message.flags & wire::NIF_INFO != 0 && !message.info.trim().is_empty();
    if balloon {
        let (tip, id) = HOST.lock().as_ref().and_then(|host| host.model.find(message.hwnd, message.uid, &message.guid)).map(|entry| (entry.tip.clone(), entry.id)).unwrap_or_default();
        // Sin título, el nombre del icono dice al menos de quién viene.
        let title = if message.info_title.trim().is_empty() { tip } else { message.info_title.clone() };
        let mut balloons = BALLOONS.lock();
        if balloons.len() < 8 {
            balloons.push((title, message.info.clone(), id));
        }
    }
    if applied.changed || balloon {
        changed();
    }
    applied.accepted
}

/// Respuesta a `Shell_NotifyIconGetRect`, empaquetada en un LPARAM: primero pregunta la esquina y
/// después el tamaño, que Windows le suma.
fn icon_corner(bytes: &[u8]) -> Option<isize> {
    let query = wire::parse_icon_rect_query(bytes)?;
    let host = HOST.lock();
    let host = host.as_ref()?;
    let entry = host.model.find(query.hwnd, query.uid, &query.guid)?;
    let [left, top, right, bottom] = *host.rects.get(&entry.id)?;
    let (x, y) = match query.corner {
        1 => (left, top),
        2 => (right - left, bottom - top),
        _ => return None,
    };
    Some((((y as u16 as u32) << 16) | (x as u16 as u32)) as isize)
}

/// Copia un HICON a RGBA premultiplicado. Se dibuja sobre negro y sobre blanco: lo que cambia
/// entre los dos es transparencia. Vale igual para iconos con canal alfa y con máscara.
pub(super) unsafe fn icon_to_image(icon: HICON) -> Option<IconImage> {
    let mut info = ICONINFO::default();
    GetIconInfo(icon, &mut info).ok()?;
    let has_color = !info.hbmColor.is_invalid();
    let source = if has_color { info.hbmColor } else { info.hbmMask };
    let mut bitmap = BITMAP::default();
    let got = GetObjectW(HGDIOBJ(source.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bitmap as *mut BITMAP as *mut c_void));
    if has_color {
        let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
    }
    if !info.hbmMask.is_invalid() {
        let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
    }
    // Un icono monocromo guarda máscara e imagen apiladas: la altura real es la mitad.
    let natural = if got == 0 { 16 } else if has_color { bitmap.bmWidth.max(bitmap.bmHeight) } else { bitmap.bmWidth.max(bitmap.bmHeight / 2) };
    let side = natural.clamp(16, 64);

    let header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            biHeight: -side, // de arriba abajo
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let screen = GetDC(None);
    let dc = CreateCompatibleDC(Some(screen));
    ReleaseDC(None, screen);
    if dc.is_invalid() {
        return None;
    }
    let mut bits: *mut c_void = std::ptr::null_mut();
    let dib = match CreateDIBSection(Some(dc), &header, DIB_RGB_COLORS, &mut bits, None, 0) {
        Ok(dib) if !bits.is_null() => dib,
        Ok(dib) => {
            let _ = DeleteObject(HGDIOBJ(dib.0));
            let _ = DeleteDC(dc);
            return None;
        }
        Err(_) => {
            let _ = DeleteDC(dc);
            return None;
        }
    };
    let previous = SelectObject(dc, HGDIOBJ(dib.0));
    let len = (side * side * 4) as usize;
    let pixels = std::slice::from_raw_parts_mut(bits as *mut u8, len);

    pixels.fill(0);
    let drawn = DrawIconEx(dc, 0, 0, icon, side, side, 0, None, DI_NORMAL).is_ok();
    let _ = GdiFlush();
    let on_black = pixels.to_vec();
    pixels.fill(255);
    let _ = DrawIconEx(dc, 0, 0, icon, side, side, 0, None, DI_NORMAL);
    let _ = GdiFlush();
    let on_white = pixels.to_vec();

    SelectObject(dc, previous);
    let _ = DeleteObject(HGDIOBJ(dib.0));
    let _ = DeleteDC(dc);
    if !drawn {
        return None;
    }

    let mut rgba = vec![0u8; len];
    let mut any = false;
    for ((out, black), white) in rgba.chunks_exact_mut(4).zip(on_black.chunks_exact(4)).zip(on_white.chunks_exact(4)) {
        // Sobre blanco cada canal vale color + 255·(1 − alfa); sobre negro, solo el color.
        let gap = (0..3).map(|c| white[c].saturating_sub(black[c])).max().unwrap_or(0);
        let alpha = 255 - gap;
        any |= alpha != 0;
        out[0] = black[2].min(alpha);
        out[1] = black[1].min(alpha);
        out[2] = black[0].min(alpha);
        out[3] = alpha;
    }
    any.then_some(IconImage { width: side as u32, height: side as u32, rgba })
}

/// Envía al dueño del icono los mensajes de un clic, igual que haría la bandeja de Windows.
pub fn tray_click(id: u64, button: TrayButton, double: bool) {
    send_events(id, |version| {
        let mut events = Vec::with_capacity(3);
        match button {
            TrayButton::Left => {
                events.push(if double { wire::WM_LBUTTONDBLCLK } else { wire::WM_LBUTTONDOWN });
                events.push(wire::WM_LBUTTONUP);
                if version >= 3 {
                    events.push(wire::NIN_SELECT);
                }
            }
            TrayButton::Right => {
                events.push(wire::WM_RBUTTONDOWN);
                events.push(wire::WM_RBUTTONUP);
                if version >= 3 {
                    events.push(wire::WM_CONTEXTMENU);
                }
            }
            TrayButton::Middle => {
                events.push(wire::WM_MBUTTONDOWN);
                events.push(wire::WM_MBUTTONUP);
            }
        }
        events
    });
}

/// ¿Es el icono de Bluetooth de Windows? Como shell lo lleva dentro LightDesktop, y su menú abre la
/// Configuración, que sin Explorer solo da un error («Class not registered»).
pub fn tray_is_bluetooth(id: u64) -> bool {
    let window = HOST.lock().as_ref().and_then(|h| h.model.get(id).map(|e| e.hwnd));
    crate::platform::is_shell() && window.is_some_and(|hwnd| unsafe { class_of(HWND(handle_from_u32(hwnd))) } == "BluetoothNotificationAreaIconWindowClass")
}

/// Se ha pulsado el globo de aviso de un programa: él sabrá qué abrir.
pub fn tray_balloon_click(id: u64) {
    send_events(id, |_| vec![wire::NIN_BALLOONUSERCLICK]);
}

/// El ratón pasa por encima: algunos programas actualizan entonces su texto.
pub fn tray_hover(id: u64) {
    send_events(id, |_| vec![wire::WM_MOUSEMOVE]);
}

fn send_events(id: u64, events: impl FnOnce(u32) -> Vec<u32>) {
    let target = HOST.lock().as_ref().and_then(|h| h.model.get(id).map(|e| (e.hwnd, e.uid, e.callback, e.version)));
    let Some((hwnd, uid, callback, version)) = target else { return };
    unsafe {
        let window = HWND(handle_from_u32(hwnd));
        if !IsWindow(Some(window)).as_bool() {
            // El programa murió sin retirar su icono.
            let removed = HOST.lock().as_mut().map_or(false, |h| {
                h.images.remove(&id);
                h.rects.remove(&id);
                h.model.remove(id)
            });
            if removed {
                changed();
            }
            return;
        }
        if callback == 0 {
            return;
        }
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        // Sin esto el menú del programa no puede tomar el foco y no se cierra al hacer clic fuera.
        let _ = AllowSetForegroundWindow(pid_of(window));
        for event in events(version) {
            let (wparam, lparam) = wire::callback_params(version, uid, event, cursor.x, cursor.y);
            let _ = SendNotifyMessageW(window, callback, WPARAM(wparam), LPARAM(lparam));
        }
    }
}

/// Retira los iconos cuyos programas ya no existen. Barato: se puede llamar cada pocos segundos.
pub fn tray_prune() {
    if crate::platform::is_shell() {
        unsafe { appbars::prune() };
    }
    let entries: Vec<(u64, u32)> = HOST.lock().as_ref().map_or_else(Vec::new, |h| h.model.entries().iter().map(|e| (e.id, e.hwnd)).collect());
    let dead: Vec<u64> = entries
        .into_iter()
        .filter(|(_, hwnd)| unsafe { !IsWindow(Some(HWND(handle_from_u32(*hwnd)))).as_bool() })
        .map(|(id, _)| id)
        .collect();
    if dead.is_empty() {
        return;
    }
    if let Some(host) = HOST.lock().as_mut() {
        for id in &dead {
            host.images.remove(id);
            host.rects.remove(id);
            host.model.remove(*id);
        }
    }
    changed();
}
