//! Lectores de pantalla (Narrador, NVDA) en la ventana del Director: UI Automation, con AccessKit.
//! Mientras nadie pregunta, solo hay un mensaje más que mirar.

use super::*;
use accesskit_windows::Adapter;
use eframe::egui::accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use std::cell::RefCell;
use std::sync::atomic::AtomicBool;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static REQUESTS: Mutex<Vec<ActionRequest>> = Mutex::new(Vec::new());
static WAKE: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>> = std::sync::OnceLock::new();

thread_local! {
    // Todo pasa en el hilo de la ventana. Prestado, no bloqueado: Windows puede volver a entrar.
    static ADAPTER: RefCell<Option<(isize, Adapter)>> = const { RefCell::new(None) };
}

fn wake() {
    if let Some(wake) = WAKE.get() {
        wake();
    }
}

struct Actions;

impl ActionHandler for Actions {
    fn do_action(&mut self, request: ActionRequest) {
        REQUESTS.lock().push(request);
        wake();
    }
}

struct FirstAsk;

impl ActivationHandler for FirstAsk {
    /// Todavía no hay descripción: se hace en el próximo dibujo.
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        ACTIVE.store(true, Ordering::Relaxed);
        wake();
        None
    }
}

/// Qué hacer cuando un lector pregunta o pide algo: volver a dibujar el Director.
pub fn reader_wake(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(wake));
}

pub fn reader_active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub fn reader_requests() -> Vec<ActionRequest> {
    std::mem::take(&mut *REQUESTS.lock())
}

pub fn reader_update(update: TreeUpdate) {
    let events = ADAPTER.with(|slot| slot.try_borrow_mut().ok().and_then(|mut slot| slot.as_mut().and_then(|(_, adapter)| adapter.update_if_active(|| update))));
    // Con el préstamo ya devuelto: avisar puede hacer que Windows pregunte otra vez en el acto.
    if let Some(events) = events {
        events.raise();
    }
}

/// Se pone al enseñar el Director, antes de que nadie pregunte.
pub(super) unsafe fn attach(hwnd: HWND) {
    let new = ADAPTER.with(|slot| slot.try_borrow_mut().is_ok_and(|mut slot| {
        if slot.as_ref().is_some_and(|(own, _)| *own == id_of(hwnd)) {
            return false;
        }
        ACTIVE.store(false, Ordering::Relaxed);
        REQUESTS.lock().clear();
        *slot = Some((id_of(hwnd), Adapter::new(hwnd, GetForegroundWindow() == hwnd, Actions)));
        true
    }));
    if new {
        let _ = SetWindowSubclass(hwnd, Some(reader_proc), 0x4C46, 0);
    }
}

/// Lo que le toca a `hwnd`. Al cerrar y volver a abrir deprisa conviven dos ventanas del Director, y
/// lo que diga la vieja no es para la nueva.
fn with_adapter<T>(hwnd: HWND, f: impl FnOnce(&mut Adapter) -> Option<T>) -> Option<T> {
    ADAPTER.with(|slot| slot.try_borrow_mut().ok()?.as_mut().filter(|(own, _)| *own == id_of(hwnd)).and_then(|(_, adapter)| f(adapter)))
}

unsafe extern "system" fn reader_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_GETOBJECT => {
            let answer = with_adapter(hwnd, |adapter| adapter.handle_wm_getobject(wparam, lparam, &mut FirstAsk));
            if let Some(answer) = answer {
                return answer.into();
            }
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            let events = with_adapter(hwnd, |adapter| adapter.update_window_focus_state(msg == WM_SETFOCUS));
            if let Some(events) = events {
                events.raise();
            }
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(hwnd, Some(reader_proc), id);
            let gone = ADAPTER.with(|slot| slot.try_borrow_mut().ok().and_then(|mut slot| slot.take_if(|(own, _)| *own == id_of(hwnd))));
            if gone.is_some() {
                ACTIVE.store(false, Ordering::Relaxed);
            }
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}
