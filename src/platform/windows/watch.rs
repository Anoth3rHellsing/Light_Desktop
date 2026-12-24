//! Los avisos de Windows que despiertan al hilo de ventanas. Sin ellos habría que recorrer todas
//! las ventanas varias veces por segundo para enterarse de que casi nunca cambia nada.
//!
//! Llegan por dos sitios. El gancho de shell (`shellmode`) cuenta lo que contaría a la barra de
//! tareas: ventanas nuevas, cerradas, activadas, con otro título o que piden atención. Aquí se pide
//! lo que él no dice, siempre fuera de contexto (Windows deja un mensaje en este hilo, no mete nada
//! en los demás programas) y solo de lo que ocurre pocas veces. Los movimientos de ventanas, que
//! son miles, se escuchan solo en la ventana activa y se descartan aquí mismo si no cambian nada.
//!
//! Lo que cambie sin avisar (un estilo, por ejemplo) lo recoge el repaso de respaldo.

use super::*;
use crate::platform::notice as bit;
use std::cell::RefCell;
use std::sync::OnceLock;
use windows::Win32::System::Registry::{RegNotifyChangeKeyValue, HKEY, REG_NOTIFY_CHANGE_LAST_SET};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};

static PENDING: AtomicU32 = AtomicU32::new(0);
static EVENT: OnceLock<isize> = OnceLock::new();
/// Cuántos avisos han llegado: del gancho de shell, de ventanas, movimientos y de orden.
static COUNTS: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];

fn event() -> HANDLE {
    HANDLE(*EVENT.get_or_init(|| unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.map_or(0, |h| h.0 as isize)) as *mut c_void)
}

/// Deja un aviso al hilo de ventanas. Repetir uno que aún no ha atendido no lo despierta otra vez.
pub fn notice(bits: u32) {
    if PENDING.fetch_or(bits, Ordering::SeqCst) & bits != bits {
        unsafe {
            let _ = SetEvent(event());
        }
    }
}

pub fn notices() -> u32 {
    PENDING.load(Ordering::SeqCst)
}

pub fn take_notices(bits: u32) -> u32 {
    PENDING.fetch_and(!bits, Ordering::SeqCst) & bits
}

/// Lo que avisa de que ha cambiado el tamaño de texto. Windows solo lo deja escrito en el registro.
struct TextWatch {
    key: winreg::RegKey,
    changed: HANDLE,
}

impl TextWatch {
    fn new() -> Option<TextWatch> {
        // Se crea si falta: Windows no lo hace hasta que se cambia por primera vez.
        let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey_with_flags(ACCESSIBILITY, winreg::enums::KEY_NOTIFY).ok()?.0;
        let changed = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.ok()?;
        let watch = TextWatch { key, changed };
        watch.arm().then_some(watch)
    }

    /// Vale para un solo aviso.
    fn arm(&self) -> bool {
        unsafe { RegNotifyChangeKeyValue(HKEY(self.key.raw_handle() as _), false, REG_NOTIFY_CHANGE_LAST_SET, Some(self.changed), true) }.is_ok()
    }
}

impl Drop for TextWatch {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.changed) };
    }
}

/// Duerme hasta que llegue un aviso nuevo o pase `limit`. Entretanto atiende los mensajes del hilo,
/// que es por donde llegan los avisos de `watch_windows` y los de la red.
pub fn wait_notice(limit: Duration) {
    let until = Instant::now() + limit;
    loop {
        // Hacia arriba: despertar un pelo antes de la hora sería despertar dos veces.
        let left = until.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000).min(3_600_000) as u32;
        let text = TEXT.with_borrow(|text| text.as_ref().map(|text| text.changed));
        let both = [event(), text.unwrap_or_default()];
        let handles = &both[..1 + text.is_some() as usize];
        let woke = unsafe { MsgWaitForMultipleObjectsEx(Some(handles), left, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        if text.is_some() && woke == WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
            // Antes de leerlo, para no perder otro cambio. Si han borrado la clave, se empieza de nuevo.
            TEXT.with_borrow_mut(|text| {
                if !text.as_ref().is_some_and(TextWatch::arm) {
                    *text = TextWatch::new();
                }
            });
            PENDING.fetch_or(bit::TEXT, Ordering::SeqCst);
            return;
        }
        if woke != WAIT_EVENT(WAIT_OBJECT_0.0 + handles.len() as u32) {
            if woke == WAIT_FAILED {
                std::thread::sleep(limit.min(Duration::from_millis(250)));
            }
            return;
        }
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
    }
}

/// (del gancho de shell, de ventanas, movimientos de la activa, cambios de orden), para diagnóstico.
pub fn notice_counts() -> [u32; 4] {
    COUNTS.each_ref().map(|count| count.load(Ordering::Relaxed))
}

/// Lo que cuenta el gancho de shell, traducido (ver `shellmode::hook_proc`).
pub(super) fn from_shell(code: u32) {
    // Sin documentar: una aplicación ha entrado o ha salido de pantalla completa.
    const HSHELL_FULLSCREENENTER: u32 = 53;
    const HSHELL_FULLSCREENEXIT: u32 = 54;
    COUNTS[0].fetch_add(1, Ordering::Relaxed);
    match code & !HSHELL_HIGHBIT {
        HSHELL_REDRAW if code & HSHELL_HIGHBIT == 0 => notice(bit::TITLES),
        HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED | HSHELL_WINDOWACTIVATED | HSHELL_GETMINRECT | HSHELL_REDRAW | HSHELL_WINDOWREPLACED
        | HSHELL_MONITORCHANGED | HSHELL_FULLSCREENENTER | HSHELL_FULLSCREENEXIT => notice(bit::WINDOWS),
        _ => {}
    }
}

/// Lo que importa de dónde está una ventana: si tapa su monitor y en cuál está.
#[derive(Clone, Copy, PartialEq, Default)]
struct Shape {
    covers: bool,
    zoomed: bool,
    iconic: bool,
    monitor: isize,
}

unsafe fn shape_of(hwnd: HWND) -> Shape {
    Shape {
        covers: covers_monitor(hwnd),
        zoomed: IsZoomed(hwnd).as_bool(),
        iconic: IsIconic(hwnd).as_bool(),
        monitor: MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize,
    }
}

#[derive(Default)]
struct Watched {
    /// La ventana activa, su hilo, cómo estaba y la escucha de sus movimientos.
    front: isize,
    thread: u32,
    shape: Shape,
    moves: Option<HWINEVENTHOOK>,
    order: Option<HWINEVENTHOOK>,
    /// El hilo de la barra de Windows y la escucha de lo que enseña.
    taskbar: u32,
    shows: Option<HWINEVENTHOOK>,
}

thread_local! {
    static WATCHED: RefCell<Watched> = RefCell::default();
    static TEXT: RefCell<Option<TextWatch>> = const { RefCell::new(None) };
}

unsafe fn listen(first: u32, last: u32, process: u32, thread: u32, flags: u32) -> Option<HWINEVENTHOOK> {
    let hook = SetWinEventHook(first, last, None, Some(on_event), process, thread, WINEVENT_OUTOFCONTEXT | flags);
    (!hook.is_invalid()).then_some(hook)
}

/// Pide los avisos. Hay que llamarla desde el hilo que después espera con `wait_notice`.
pub fn watch_windows() {
    com_init();
    TEXT.set(TextWatch::new());
    unsafe {
        // La activa se quiere saber también cuando es nuestra (el Director).
        listen(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0, 0, 0);
        listen(EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND, 0, 0, WINEVENT_SKIPOWNPROCESS);
        listen(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, 0, 0, WINEVENT_SKIPOWNPROCESS);
        // Aplicaciones de la Tienda y escritorios virtuales: existen, pero no se ven.
        listen(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, 0, 0, WINEVENT_SKIPOWNPROCESS);
        follow(GetForegroundWindow());
    }
}

/// Escucha los movimientos de la ventana activa, y de ninguna más: así se sabe al momento que se ha
/// maximizado o que ha pasado a pantalla completa.
unsafe fn follow(hwnd: HWND) {
    let mut process = 0;
    let thread = if hwnd.0.is_null() { 0 } else { GetWindowThreadProcessId(hwnd, Some(&mut process)) };
    let own = process == GetCurrentProcessId();
    WATCHED.with_borrow_mut(|watched| {
        watched.front = id_of(hwnd);
        if own || thread == 0 {
            return;
        }
        watched.shape = shape_of(hwnd);
        if watched.thread != thread {
            if let Some(old) = watched.moves.take() {
                let _ = UnhookWinEvent(old);
            }
            watched.moves = listen(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, process, thread, 0);
            watched.thread = thread;
        }
    });
}

/// Al poner un monitor o cambiar el principal, Explorer vuelve a enseñar sus barras encima de la
/// nuestra. Se escucha solo a su hilo, y se le sigue si Explorer se reinicia.
pub fn watch_taskbar() {
    WATCHED.with_borrow_mut(|watched| unsafe {
        let mut process = 0;
        let thread = if crate::platform::is_shell() { 0 } else { tray_window().map_or(0, |tray| GetWindowThreadProcessId(tray, Some(&mut process))) };
        if std::mem::replace(&mut watched.taskbar, thread) == thread {
            return;
        }
        if let Some(old) = watched.shows.take() {
            let _ = UnhookWinEvent(old);
        }
        if thread != 0 {
            watched.shows = listen(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, process, thread, 0);
        }
    });
}

/// Los cambios en el orden de las ventanas solo le importan a una barra que no se deja tapar.
pub fn watch_order(on: bool) {
    WATCHED.with_borrow_mut(|watched| unsafe {
        if on && watched.order.is_none() {
            watched.order = listen(EVENT_OBJECT_REORDER, EVENT_OBJECT_REORDER, 0, 0, 0);
        } else if !on {
            if let Some(old) = watched.order.take() {
                let _ = UnhookWinEvent(old);
            }
        }
    });
}

unsafe extern "system" fn on_event(_hook: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, child: i32, _thread: u32, _time: u32) {
    let whole = object == OBJID_WINDOW.0 && child == 0;
    let count = |at: usize| COUNTS[at].fetch_add(1, Ordering::Relaxed);
    match event {
        EVENT_OBJECT_LOCATIONCHANGE => {
            count(2);
            let moved = whole
                && WATCHED.with_borrow_mut(|watched| {
                    watched.front == id_of(hwnd) && {
                        let shape = shape_of(hwnd);
                        std::mem::replace(&mut watched.shape, shape) != shape
                    }
                });
            if moved {
                notice(bit::WINDOWS);
            }
        }
        EVENT_OBJECT_SHOW => {
            if whole && hide_shown_taskbar(hwnd) {
                count(1);
            }
        }
        // El orden de las ventanas principales es cosa del escritorio; lo demás son controles de dentro.
        EVENT_OBJECT_REORDER => {
            count(3);
            if hwnd == GetDesktopWindow() {
                notice(bit::ORDER);
            }
        }
        EVENT_SYSTEM_FOREGROUND => {
            count(1);
            follow(hwnd);
            notice(bit::WINDOWS);
        }
        _ if whole => {
            count(1);
            notice(bit::WINDOWS);
        }
        _ => {}
    }
}
