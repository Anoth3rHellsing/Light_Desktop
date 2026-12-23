//! Barras acopladas de otros programas (`SHAppBarMessage`) cuando LightDesktop es el shell.
//!
//! Las peticiones llegan a nuestra ventana `Shell_TrayWnd` (ver `tray.rs`); quién va dónde lo
//! decide `docked`. Con Explorer en marcha nada de esto se usa: sigue siendo cosa suya.

use super::super::docked::{self, Area, Docked};
use super::super::tray_wire as wire;
use super::*;

/// La zona de trabajo ha cambiado: se aplica después de contestar, porque Windows se lo cuenta
/// a todas las ventanas y quien pregunta está esperando la respuesta.
pub(super) const WM_APPLY_DOCKED: u32 = WM_APP + 0x51;
/// Sobra para cualquier escritorio; evita que un programa averiado llene la lista.
const MAX_BARS: usize = 64;

/// Nunca se retiene mientras se llama a Windows: el hilo de la interfaz manda aquí mensajes con
/// `BARS` cogido.
static DOCKED: Mutex<Docked> = Mutex::new(Docked::new());
/// Monitor con algo a pantalla completa, el último del que se avisó.
static FULLSCREEN: Mutex<Vec<Area>> = Mutex::new(Vec::new());

fn area_of(rect: &RECT) -> Area {
    [rect.left, rect.top, rect.right, rect.bottom]
}

fn rect_from(area: Area) -> RECT {
    RECT { left: area[0], top: area[1], right: area[2], bottom: area[3] }
}

fn window_from(hwnd: u32) -> HWND {
    HWND(hwnd as i32 as isize as *mut c_void)
}

unsafe fn monitor_at(rect: Area) -> Area {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromRect(&rect_from(rect), MONITOR_DEFAULTTONEAREST), &mut info);
    area_of(&info.rcMonitor)
}

unsafe fn notify(listeners: Vec<(u32, u32)>, what: u32, on: bool) {
    for (hwnd, callback) in listeners {
        // Encolado: un programa colgado no puede parar al shell.
        let _ = PostMessageW(Some(window_from(hwnd)), callback, WPARAM(what as usize), LPARAM(on as isize));
    }
}

/// Contesta a una petición de otro programa. `None` si no se entiende.
pub(super) unsafe fn answer(tray: HWND, bytes: &[u8]) -> Option<LRESULT> {
    let request = wire::parse_appbar(bytes)?;
    let window = window_from(request.hwnd);
    // Nuestras propias barras ya se colocan solas (`place_bar`).
    if request.message != ABM_GETTASKBARPOS && pid_of(window) == GetCurrentProcessId() {
        return Some(LRESULT(1));
    }
    let mut dirty = false;
    let result = match request.message {
        ABM_NEW => {
            let mut docked = DOCKED.lock();
            IsWindow(Some(window)).as_bool() && docked.windows().len() < MAX_BARS && docked.add(request.hwnd, request.callback)
        }
        ABM_REMOVE => {
            dirty = DOCKED.lock().remove(request.hwnd);
            true
        }
        ABM_QUERYPOS => {
            let monitor = monitor_at(request.rect);
            let rect = DOCKED.lock().query(request.hwnd, monitor, request.edge, request.rect);
            reply(bytes, request.edge, rect)
        }
        ABM_SETPOS => {
            let monitor = monitor_at(request.rect);
            let rect = {
                let mut docked = DOCKED.lock();
                let before = docked.place_of(request.hwnd);
                let rect = docked.set(request.hwnd, monitor, request.edge, request.rect);
                dirty = docked.place_of(request.hwnd) != before;
                rect
            };
            reply(bytes, request.edge, rect)
        }
        ABM_GETTASKBARPOS => {
            let bar = DOCKED.lock().own_bar(monitor_at([0, 0, 1, 1]));
            bar.map_or(false, |(edge, rect)| reply(bytes, edge, rect))
        }
        // Ni escondida sola ni "no siempre encima": lo que contesta Explorer de fábrica.
        ABM_GETSTATE => false,
        ABM_GETAUTOHIDEBAR | ABM_GETAUTOHIDEBAREX => {
            let monitor = monitor_at(if request.message == ABM_GETAUTOHIDEBAREX { request.rect } else { [0, 0, 1, 1] });
            return Some(LRESULT(DOCKED.lock().autohide_at(monitor, request.edge) as i32 as isize));
        }
        ABM_SETAUTOHIDEBAR | ABM_SETAUTOHIDEBAREX => {
            let monitor = monitor_at(if request.message == ABM_SETAUTOHIDEBAREX { request.rect } else { [0, 0, 1, 1] });
            DOCKED.lock().set_autohide(request.hwnd, monitor, request.edge, request.param != 0)
        }
        // Orden de las ventanas acopladas y modo de la barra de Windows: nada que hacer.
        ABM_ACTIVATE | ABM_WINDOWPOSCHANGED | ABM_SETSTATE => true,
        _ => return None,
    };
    if dirty {
        let _ = PostMessageW(Some(tray), WM_APPLY_DOCKED, WPARAM(request.hwnd as usize), LPARAM(0));
    }
    Some(LRESULT(result as isize))
}

/// Deja el sitio concedido en la memoria que comparte `SHAppBarMessage` con quien pregunta.
unsafe fn reply(bytes: &[u8], edge: u32, rect: Area) -> bool {
    let Some((shared, pid)) = wire::appbar_shared(bytes) else { return false };
    let memory = SHLockShared(HANDLE(shared as usize as *mut c_void), pid);
    if memory.is_null() {
        return false;
    }
    wire::write_appbar_answer(std::slice::from_raw_parts_mut(memory as *mut u8, wire::APPBAR_SHARED_SIZE), edge, rect);
    let _ = SHUnlockShared(memory);
    true
}

/// Recorta (o devuelve) la zona de trabajo y avisa a las demás barras acopladas de que miren si
/// siguen en su sitio.
pub(super) unsafe fn apply(except: u32) {
    let (areas, listeners) = {
        let screens: Vec<Area> = monitors().iter().map(|m| area_of(&rect_of(m))).collect();
        let docked = DOCKED.lock();
        (screens.iter().map(|m| (*m, docked.work_area(*m))).collect::<Vec<_>>(), docked.listeners(except))
    };
    for (monitor, area) in areas {
        set_work_area(rect_from(monitor), rect_from(area));
    }
    notify(listeners, ABN_POSCHANGED, false);
}

/// Otra resolución u otros monitores: lo reservado en los que ya no están no cuenta, y cada
/// programa vuelve a pedir su sitio (así lo hace Explorer).
pub(super) unsafe fn display_changed() {
    let screens: Vec<Area> = monitors().iter().map(|m| area_of(&rect_of(m))).collect();
    DOCKED.lock().keep_monitors(&screens);
    apply(0);
}

/// Nuestra barra ocupa este borde del monitor (o ya no). Devuelve lo que queda libre.
pub(super) fn set_own(monitor: &RECT, bar: Option<(u32, i32)>) -> RECT {
    let mut docked = DOCKED.lock();
    docked.set_own(area_of(monitor), bar);
    rect_from(docked.work_area(area_of(monitor)))
}

/// Los programas que murieron sin despedirse sueltan su sitio. Barato si no hay ninguno.
pub(super) unsafe fn prune() {
    let windows = DOCKED.lock().windows();
    let dead: Vec<u32> = windows.into_iter().filter(|hwnd| !IsWindow(Some(window_from(*hwnd))).as_bool()).collect();
    if dead.is_empty() {
        return;
    }
    let mut dirty = false;
    {
        let mut docked = DOCKED.lock();
        for hwnd in dead {
            dirty |= docked.remove(hwnd);
        }
    }
    if dirty {
        apply(0);
    }
}

/// Algo se ha puesto (o ha dejado de estar) a pantalla completa: las barras acopladas de ese
/// monitor tienen que apartarse, como hacen con Explorer.
pub fn docked_fullscreen(monitors: &[&Monitor]) {
    let now: Vec<Area> = monitors.iter().map(|m| area_of(&rect_of(m))).collect();
    let before = std::mem::replace(&mut *FULLSCREEN.lock(), now.clone());
    if before == now || !crate::platform::is_shell() {
        return;
    }
    unsafe {
        let ended = before.iter().filter(|area| !now.contains(area)).map(|area| (*area, false));
        let begun = now.iter().filter(|area| !before.contains(area)).map(|area| (*area, true));
        for (area, on) in ended.chain(begun) {
            let listeners = DOCKED.lock().listeners_on(area);
            notify(listeners, ABN_FULLSCREENAPP, on);
        }
    }
}

/// Las barras acopladas de otros programas, para el diagnóstico: borde y rectángulo.
pub fn docked_bars() -> Vec<(u32, [i32; 4])> {
    DOCKED.lock().report()
}

const _: () = assert!(docked::TOP == ABE_TOP && docked::BOTTOM == ABE_BOTTOM && docked::LEFT == ABE_LEFT && docked::RIGHT == ABE_RIGHT);
