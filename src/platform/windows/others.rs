//! Las ventanas de los demás programas: cuáles hay, cuál está delante, qué monitor tapan, y traerlas,
//! minimizarlas o cerrarlas.

use super::*;
use windows::Win32::System::ProcessStatus::EnumProcesses;

unsafe extern "system" fn collect_visible(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<HWND>);
    if IsWindowVisible(hwnd).as_bool() {
        list.push(hwnd);
    }
    BOOL(1)
}

/// Ventanas de primer nivel visibles, de la más alta a la más baja.
pub(super) unsafe fn visible_zorder() -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::with_capacity(64);
    let _ = EnumWindows(Some(collect_visible), LPARAM(&mut list as *mut Vec<HWND> as isize));
    list
}

pub(super) fn is_shell_desktop_class(class: &str) -> bool {
    class == "Progman" || class == "WorkerW"
}

static EXE_CACHE: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);

pub(super) unsafe fn exe_of(pid: u32) -> String {
    {
        let mut cache = EXE_CACHE.lock();
        let map = cache.get_or_insert_with(HashMap::new);
        if let Some(path) = map.get(&pid) {
            return path.clone();
        }
    }
    let mut path = String::new();
    if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
        path = image_of(process);
        let _ = CloseHandle(process);
    }
    EXE_CACHE.lock().get_or_insert_with(HashMap::new).insert(pid, path.clone());
    path
}

pub(super) unsafe fn image_of(process: HANDLE) -> String {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let known = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
    if known { String::from_utf16_lossy(&buf[..len as usize]) } else { String::new() }
}

pub(super) unsafe fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let ok = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        std::mem::size_of::<u32>() as u32,
    );
    ok.is_ok() && cloaked != 0
}

pub(super) unsafe fn covers_monitor(hwnd: HWND) -> bool {
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(monitor, &mut info).as_bool() {
        return false;
    }
    let r = window_rect(hwnd);
    let m = info.rcMonitor;
    // Maximizada donde no hay barra también lo tapa todo, pero no es pantalla completa: conserva el
    // título, y sus bordes se salen del monitor.
    if IsZoomed(hwnd).as_bool() && GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 && r.left < m.left && r.right > m.right {
        return false;
    }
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

/// El programa que está delante y la clase de su ventana (diagnóstico; sin el título).
pub fn front_window() -> String {
    unsafe {
        let front = GetForegroundWindow();
        let exe = exe_of(pid_of(front));
        format!("{} ({})", exe.rsplit('\\').next().unwrap_or_default(), class_of(front))
    }
}

/// Clic en una ventana de la barra: la trae al frente, o la minimiza si ya era la activa. Sin
/// esperarla: si su programa no contesta, se pararían la barra y los atajos.
pub fn activate_window(hwnd: isize) {
    unsafe {
        let hwnd = hwnd_of(hwnd);
        if !IsWindow(Some(hwnd)).as_bool() {
            return;
        }
        if GetForegroundWindow() == hwnd && !IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_MINIMIZE);
            return;
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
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

/// A cuáles se les ha pedido que se cierren, y cuándo.
static ASKED: Mutex<Vec<(isize, Instant)>> = Mutex::new(Vec::new());

pub fn close_window(hwnd: isize) {
    {
        let mut asked = ASKED.lock();
        asked.retain(|(other, _)| *other != hwnd && window_alive(*other));
        asked.push((hwnd, Instant::now()));
    }
    unsafe {
        let _ = PostMessageW(Some(hwnd_of(hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// ¿No responde, o ya se le ha pedido que se cierre y ahí sigue?
pub fn wont_close(hwnd: isize) -> bool {
    const PATIENCE: Duration = Duration::from_secs(2);
    let asked = ASKED.lock().iter().any(|(other, when)| *other == hwnd && when.elapsed() > PATIENCE);
    asked || unsafe { IsHungAppWindow(hwnd_of(hwnd)).as_bool() }
}

/// Cierra sin preguntar el programa de una ventana, y puede tardar un momento. `exe` es el suyo: en
/// las de la Tienda la ventana es de un proceso de Windows que comparten todas. `false` si no se puede.
pub fn end_program(hwnd: isize, exe: &str) -> bool {
    let is_host = crate::apps::identity::is_host;
    if exe.is_empty() || is_host(exe) {
        return false;
    }
    unsafe {
        let window = hwnd_of(hwnd);
        let owner = pid_of(window);
        if owner == 0 {
            return true;
        }
        let host = exe_of(owner);
        if !is_host(&host) {
            return end_process(owner, exe).unwrap_or(false);
        }
        let mut pids = [0u32; 4096];
        let mut bytes = 0;
        if EnumProcesses(pids.as_mut_ptr(), std::mem::size_of_val(&pids) as u32, &mut bytes).is_err() {
            return false;
        }
        let results: Vec<bool> = pids[..bytes as usize / 4].iter().filter_map(|pid| end_process(*pid, exe)).collect();
        if results.contains(&false) {
            return false;
        }
        // Sin Explorer nadie retira el marco, que se queda vacío en pantalla. Si es el único, su proceso
        // sobra (Windows lo arranca cuando hace falta); si no, basta con esconderlo.
        std::thread::sleep(Duration::from_millis(700));
        if IsWindowVisible(window).as_bool() {
            let alone = !visible_zorder().into_iter().any(|other| other != window && pid_of(other) == owner);
            if !(alone && end_process(owner, &host) == Some(true)) {
                let _ = ShowWindowAsync(window, SW_HIDE);
            }
        }
        true
    }
}

/// Termina un proceso si es de ese programa (si no, `None`). Se mira al ir a hacerlo, no lo que se
/// supiera de antes: los números de proceso se reutilizan.
unsafe fn end_process(pid: u32, exe: &str) -> Option<bool> {
    let Ok(process) = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return exe_of(pid).eq_ignore_ascii_case(exe).then_some(false);
    };
    let ended = image_of(process).eq_ignore_ascii_case(exe).then(|| TerminateProcess(process, 1).is_ok());
    let _ = CloseHandle(process);
    ended
}
