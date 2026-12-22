//! Lo que se arrastra desde otros programas y pasa por encima de la barra.
//!
//! La biblioteca de ventanas ya se registra como destino, pero solo avisa de los archivos y no dice
//! por dónde van. Aquí se cambia su destino por uno que apunta la posición y no acepta nada: soltar
//! algo en la barra es lo mismo que no soltarlo, y el programa de origen no da nada por movido.

use super::own_window;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::{w, IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT};
use windows::Win32::Foundation::{E_NOINTERFACE, HANDLE, POINTL, S_OK};
use windows::Win32::System::Ole::{IDropTarget, IDropTarget_Vtbl, OleInitialize, RegisterDragDrop, RevokeDragDrop, DROPEFFECT, DROPEFFECT_NONE};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::WindowsAndMessaging::{GetPropW, SetPropW};

/// Un destino por ventana de LightDesktop. No se destruyen nunca: hay dos o tres.
#[repr(C)]
struct Target {
    vtbl: &'static IDropTarget_Vtbl,
    title: String,
    wake: Box<dyn Fn() + Send + Sync>,
}

/// Dónde está lo que se arrastra: ventana de LightDesktop y píxeles de pantalla.
static OVER: Mutex<Option<(String, [i32; 2])>> = Mutex::new(None);
static TARGETS: Mutex<Option<HashMap<String, &'static Target>>> = Mutex::new(None);

static VTBL: IDropTarget_Vtbl = IDropTarget_Vtbl {
    base__: IUnknown_Vtbl { QueryInterface: query, AddRef: count, Release: count },
    DragEnter: enter,
    DragOver: over,
    DragLeave: leave,
    Drop: dropped,
};

unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    let known = *iid == IUnknown::IID || *iid == IDropTarget::IID;
    *out = if known { this } else { std::ptr::null_mut() };
    if known { S_OK } else { E_NOINTERFACE }
}

unsafe extern "system" fn count(_this: *mut c_void) -> u32 {
    1
}

pub static TRACE: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn trace(what: &str, title: &str, at: Option<POINTL>) {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() % 1_000_000;
    let mut list = TRACE.lock();
    list.push(format!("{t} {what} {title} {:?}", at.map(|p| (p.x, p.y))));
    if list.len() > 400 { list.remove(0); }
}

unsafe fn moved(this: *mut c_void, to: Option<POINTL>, effect: *mut DROPEFFECT) -> HRESULT {
    let target = &*(this as *const Target);
    let new = to.map(|p| (target.title.clone(), [p.x, p.y]));
    trace(if new.is_some() { "encima" } else { "fuera" }, &target.title, to);
    let changed = {
        let mut over = OVER.lock();
        // Al pasar de una ventana a otra, la que se deja no borra lo que ya ha apuntado la nueva.
        let stale = new.is_none() && over.as_ref().is_some_and(|(title, _)| *title != target.title);
        if stale || *over == new {
            false
        } else {
            *over = new;
            true
        }
    };
    if !effect.is_null() {
        *effect = DROPEFFECT_NONE;
    }
    if changed {
        (target.wake)();
    }
    S_OK
}

unsafe extern "system" fn enter(this: *mut c_void, _data: *mut c_void, _keys: MODIFIERKEYS_FLAGS, at: POINTL, effect: *mut DROPEFFECT) -> HRESULT {
    moved(this, Some(at), effect)
}

unsafe extern "system" fn over(this: *mut c_void, _keys: MODIFIERKEYS_FLAGS, at: POINTL, effect: *mut DROPEFFECT) -> HRESULT {
    moved(this, Some(at), effect)
}

unsafe extern "system" fn leave(this: *mut c_void) -> HRESULT {
    moved(this, None, std::ptr::null_mut())
}

unsafe extern "system" fn dropped(this: *mut c_void, _data: *mut c_void, _keys: MODIFIERKEYS_FLAGS, at: POINTL, effect: *mut DROPEFFECT) -> HRESULT {
    trace("SOLTADO", &(*(this as *const Target)).title, Some(at));
    moved(this, None, effect)
}

/// Vigila lo que se arrastre por encima de esa ventana de LightDesktop; `wake` se llama cada vez que
/// se mueve. Se puede repetir sin coste. Tiene que ser desde el hilo de la interfaz.
pub fn watch_drags(title: &str, wake: impl Fn() + Send + Sync + 'static) {
    unsafe {
        let Some(hwnd) = own_window(title) else { return };
        // La marca va en la propia ventana: Windows reutiliza los identificadores de las cerradas.
        let mark = w!("LightDesktopDrag");
        if !GetPropW(hwnd, mark).is_invalid() {
            return;
        }
        let target: &'static Target = TARGETS
            .lock()
            .get_or_insert_with(HashMap::new)
            .entry(title.to_string())
            .or_insert_with(|| Box::leak(Box::new(Target { vtbl: &VTBL, title: title.to_string(), wake: Box::new(wake) })));
        let _ = OleInitialize(None);
        let _ = RevokeDragDrop(hwnd);
        let raw = target as *const Target as *mut c_void;
        if let Some(target) = IDropTarget::from_raw_borrowed(&raw) {
            let r = RegisterDragDrop(hwnd, target);
            trace(&format!("registro {r:?}"), title, None);
            if r.is_ok() {
                let _ = SetPropW(hwnd, mark, Some(HANDLE(1 as *mut c_void)));
            }
        }
    }
}

/// Por dónde va lo que se arrastra, en píxeles de pantalla, si está encima de esa ventana.
pub fn drag_over(title: &str) -> Option<[i32; 2]> {
    OVER.lock().as_ref().filter(|(over, _)| over == title).map(|(_, at)| *at)
}
