//! Progreso e insignias que los programas ponen en su botón con `ITaskbarList3`.
//!
//! La ventana que los recibe cuelga de nuestra `Shell_TrayWnd` (ver `tray`), así que solo hay
//! progreso con la bandeja propia: como shell, siempre. En las ventanas de Explorer no se toca
//! nada: la nuestra se encuentra antes porque está más arriba, y si LightDesktop muere sin
//! despedirse desaparece con él y los programas vuelven a encontrar la de Explorer. Con
//! Explorer debajo se le reenvía todo, para que sus botones estén al día cuando vuelva.

use super::super::taskband_wire::{self as wire, Request};
use super::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicIsize, AtomicU64};
use std::sync::Arc;

const PROPERTY: PCWSTR = w!("TaskbandHWND");
const CLASS: PCWSTR = w!("LightDesktop.Taskband");

#[derive(Default)]
struct Marks {
    progress: wire::Model,
    badges: HashMap<isize, (u64, Arc<IconImage>)>,
    /// Ventanas a las que ya se ha dicho que tienen botón.
    announced: HashSet<isize>,
}

static MARKS: Mutex<Option<Marks>> = Mutex::new(None);
static BADGE_COUNTER: AtomicU64 = AtomicU64::new(0);
/// La ventana equivalente de Explorer, a la que se reenvía todo.
static EXPLORER: AtomicIsize = AtomicIsize::new(0);
static BUTTON_CREATED: AtomicU32 = AtomicU32::new(0);

// PROVISIONAL: lo que llega, en crudo.
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub fn taskband_log() -> Vec<String> {
    LOG.lock().clone()
}

/// Crea la ventana receptora dentro de nuestra bandeja, en el mismo hilo. Se va con ella.
pub(super) unsafe fn attach(tray: HWND, instance: HINSTANCE) {
    let class = WNDCLASSW { lpfnWndProc: Some(taskband_proc), hInstance: instance, lpszClassName: CLASS, ..Default::default() };
    // Si ya estaba registrada (la bandeja se ha reiniciado), vale igual.
    RegisterClassW(&class);
    let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, PCWSTR::null(), WS_CHILD, 0, 0, 0, 0, Some(tray), None, Some(instance), None) else { return };
    // Si LightDesktop tiene más privilegios que el programa, Windows no deja pasar sus mensajes.
    for message in [wire::SET_VALUE, wire::SET_STATE, wire::SET_OVERLAY, wire::SET_OVERLAY_TEXT] {
        let _ = ChangeWindowMessageFilterEx(hwnd, message, MSGFLT_ALLOW, None);
    }
    BUTTON_CREATED.store(RegisterWindowMessageW(w!("TaskbarButtonCreated")), Ordering::Relaxed);
    *MARKS.lock() = Some(Marks::default());
    let _ = SetPropW(tray, PROPERTY, Some(HANDLE(hwnd.0)));
}

pub(super) unsafe fn detach(tray: HWND) {
    let _ = RemovePropW(tray, PROPERTY);
    *MARKS.lock() = None;
    EXPLORER.store(0, Ordering::Relaxed);
}

unsafe fn explorer_taskband() -> Option<HWND> {
    if crate::platform::is_shell() {
        return None;
    }
    let cached = hwnd_of(EXPLORER.load(Ordering::Relaxed));
    if !cached.0.is_null() && IsWindow(Some(cached)).as_bool() {
        return Some(cached);
    }
    let found = HWND(GetPropW(tray_window()?, PROPERTY).0);
    EXPLORER.store(id_of(found), Ordering::Relaxed);
    (!found.0.is_null()).then_some(found)
}

unsafe extern "system" fn taskband_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg < WM_USER {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    {
        let mut log = LOG.lock();
        if log.len() >= 60 {
            log.remove(0);
        }
        {
            log.push(format!("{}{:+} {:x} {:x}", if InSendMessage().as_bool() { "" } else { "p" }, msg as i64 - WM_USER as i64, wparam.0, lparam.0));
        }
    }
    if let Some((window, request)) = wire::parse(msg, wparam.0, lparam.0) {
        apply(window, request);
    }
    if let Some(explorer) = explorer_taskband() {
        // Como ha llegado: los valores van sin esperar respuesta (así una avalancha no se atasca
        // en el camino) y las imágenes sí, porque el programa las destruye en cuanto volvamos.
        if !InSendMessage().as_bool() {
            let _ = PostMessageW(Some(explorer), msg, wparam, lparam);
            return LRESULT(0);
        }
        let mut result = 0usize;
        SendMessageTimeoutW(explorer, msg, wparam, lparam, SMTO_ABORTIFHUNG, 1000, Some(&mut result));
        return LRESULT(result as isize);
    }
    LRESULT(0)
}

unsafe fn apply(window: isize, request: Request) {
    // La imagen se copia ya, y fuera del candado.
    let image = match request {
        Request::Overlay(icon) if icon != 0 => tray::icon_to_image(HICON(icon as *mut c_void)),
        _ => None,
    };
    let mut marks = MARKS.lock();
    let Some(marks) = marks.as_mut() else { return };
    match (request, image) {
        (Request::Value(value), _) => marks.progress.set_value(window, value),
        (Request::Kind(kind), _) => marks.progress.set_kind(window, kind),
        (Request::Overlay(0), _) => {
            marks.badges.remove(&window);
        }
        (Request::Overlay(_), Some(image)) => {
            // La misma imagen otra vez no es una insignia nueva.
            if marks.badges.get(&window).map_or(true, |(_, before)| before.rgba != image.rgba) {
                let version = BADGE_COUNTER.fetch_add(1, Ordering::Relaxed) + 1;
                marks.badges.insert(window, (version, Arc::new(image)));
            }
        }
        // No se pudo leer: mejor la anterior que ninguna.
        (Request::Overlay(_), None) => {}
    }
}

/// Completa las ventanas de la barra con su progreso y su insignia. Se llama en el repaso de
/// ventanas (cuatro por segundo): es lo que limita los repintados aunque un programa mande mil
/// valores por segundo. Aprovecha para olvidar las cerradas y para avisar a las nuevas.
pub(super) unsafe fn complete(windows: &mut [WinInfo]) {
    let mut fresh = Vec::new();
    {
        let mut marks = MARKS.lock();
        let Some(marks) = marks.as_mut() else { return };
        let first = marks.announced.is_empty();
        let alive = |window: isize| IsWindow(Some(hwnd_of(window))).as_bool();
        marks.progress.retain(alive);
        marks.badges.retain(|window, _| alive(*window));
        marks.announced.retain(|window| windows.iter().any(|w| w.hwnd == *window));
        for window in windows.iter_mut() {
            window.progress = marks.progress.get(window.hwnd);
            window.badge = marks.badges.get(&window.hwnd).map_or(0, |(version, _)| *version);
            // Con Explorer en marcha, a las nuevas les avisa él; a las de antes hay que
            // recordárselo para que repitan aquí lo que ya le habían dicho.
            if marks.announced.insert(window.hwnd) && (first || crate::platform::is_shell()) {
                fresh.push(window.hwnd);
            }
        }
    }
    // Muchos programas no mandan nada hasta que se les dice que su botón ya existe.
    let message = BUTTON_CREATED.load(Ordering::Relaxed);
    if message != 0 {
        for window in fresh {
            let _ = SendNotifyMessageW(hwnd_of(window), message, WPARAM(0), LPARAM(0));
        }
    }
}

/// Imagen de la insignia de una ventana (`WinInfo::badge`).
pub fn window_badge(hwnd: isize) -> Option<Arc<IconImage>> {
    MARKS.lock().as_ref()?.badges.get(&hwnd).map(|(_, image)| image.clone())
}
