//! El menú de Windows para los elementos del escritorio, con lo que añaden los demás programas.
//!
//! Va en el hilo de la operación (ver `files.rs`): los complementos se cargan dentro de LightDesktop
//! y alguno tarda segundos; con otro hilo, lo que espera es el menú y no la interfaz.

use super::files::{delete, Children};
use super::*;
use crate::platform::{is_system_item, DeskDone};
use std::cell::RefCell;
use windows::core::PCSTR;

/// El primer número del menú: el 0 es «no han elegido nada».
const FIRST: u32 = 1;

thread_local! {
    /// El menú abierto en este hilo. Los submenús (Abrir con, Enviar a…) se rellenan y se dibujan
    /// pidiéndoselo al complemento cuando su ventana recibe estos mensajes.
    static OPEN: RefCell<Option<IContextMenu>> = const { RefCell::new(None) };
}

pub(super) unsafe fn menu_message(msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    if !matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
        return None;
    }
    let menu = OPEN.with(|open| open.try_borrow().ok().and_then(|menu| menu.clone()))?;
    if let Ok(menu) = menu.cast::<IContextMenu3>() {
        let mut result = LRESULT(0);
        return menu.HandleMenuMsg2(msg, wparam, lparam, Some(&mut result)).ok().map(|()| result);
    }
    if msg == WM_MENUCHAR {
        return None;
    }
    let menu = menu.cast::<IContextMenu2>().ok()?;
    menu.HandleMenuMsg(msg, wparam, lparam).ok()?;
    // Dibujar y medir contestan «hecho»; abrir un submenú, cero.
    Some(LRESULT(if msg == WM_INITMENUPOPUP { 0 } else { 1 }))
}

/// El nombre interno de una orden (`delete`, `rename`…), igual en todos los idiomas.
unsafe fn verb_of(menu: &IContextMenu, offset: u32) -> String {
    let mut buffer = [0u16; 128];
    match menu.GetCommandString(offset as usize, GCS_VERBW, None, windows::core::PSTR(buffer.as_mut_ptr() as *mut u8), buffer.len() as u32) {
        Ok(()) => String::from_utf16_lossy(&buffer[..buffer.iter().position(|c| *c == 0).unwrap_or(0)]).to_lowercase(),
        Err(_) => String::new(),
    }
}

/// Da una orden por su nombre interno, sin enseñar el menú.
pub(super) unsafe fn invoke(menu: &IContextMenu, owner: HWND, verb: &str) -> windows::core::Result<()> {
    // Algunos no aceptan órdenes hasta que se les ha pedido el menú.
    let handle = CreatePopupMenu()?;
    let _ = menu.QueryContextMenu(handle, 0, FIRST, 0x7FFF, CMF_NORMAL);
    let mut name: Vec<u8> = verb.bytes().collect();
    name.push(0);
    let command = CMINVOKECOMMANDINFO { cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32, hwnd: owner, lpVerb: PCSTR(name.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default() };
    let result = menu.InvokeCommand(&command);
    let _ = DestroyMenu(handle);
    result
}

/// El monitor en cuyo escritorio cae ese punto.
unsafe fn desktop_at(x: i32, y: i32) -> usize {
    monitors().iter().position(|m| (m.x..m.x + m.width as i32).contains(&x) && (m.y..m.y + m.height as i32).contains(&y)).unwrap_or(0)
}

/// Enseña el menú y hace lo que se elija. Cambiar el nombre es cosa del escritorio, que lo devuelve;
/// borrar pasa por `delete`, para que Ctrl+Z también lo deshaga.
pub(super) unsafe fn show(owner: HWND, paths: &[String], [x, y]: [i32; 2], extended: bool) -> windows::core::Result<Option<DeskDone>> {
    let children = Children::find(paths).ok_or(windows::core::Error::from(ERROR_FILE_NOT_FOUND))?;
    let menu: IContextMenu = children.object(owner)?;
    let handle = CreatePopupMenu()?;
    let flags = CMF_NORMAL | CMF_CANRENAME | CMF_ITEMMENU | if extended { CMF_EXTENDEDVERBS } else { 0 };
    menu.QueryContextMenu(handle, 0, FIRST, 0x7FFF, flags).ok()?;
    // Sin estar delante, el menú no se cierra al pulsar fuera.
    let _ = SetForegroundWindow(owner);
    OPEN.with(|open| *open.borrow_mut() = Some(menu.clone()));
    let picked = TrackPopupMenuEx(handle, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, x, y, owner, None).0 as u32;
    OPEN.with(|open| *open.borrow_mut() = None);
    let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
    // El teclado vuelve al escritorio, salvo que hayan pulsado en otra ventana.
    if GetForegroundWindow() == owner {
        focus_desktop(desktop_at(x, y));
    }
    if picked < FIRST {
        let _ = DestroyMenu(handle);
        return Ok(None);
    }
    let offset = picked - FIRST;
    let down = |key: VIRTUAL_KEY| GetKeyState(key.0 as i32) < 0;
    let files = !paths.iter().any(|path| is_system_item(path));
    let verb = verb_of(&menu, offset);
    super::files::note(format!("elegido «{verb}»"));
    let result = match verb.as_str() {
        "rename" => Ok(paths.first().map(|path| DeskDone::Rename(path.clone()))),
        "delete" if files => delete(owner, paths, down(VK_SHIFT)).map(|()| None),
        verb => {
            let id = offset as usize;
            let mut mask = SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE;
            if down(VK_SHIFT) {
                mask |= CMIC_MASK_SHIFT_DOWN;
            }
            if down(VK_CONTROL) {
                mask |= CMIC_MASK_CONTROL_DOWN;
            }
            let command = CMINVOKECOMMANDINFOEX {
                cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                fMask: mask,
                hwnd: owner,
                lpVerb: PCSTR(id as *const u8),
                lpVerbW: PCWSTR(id as *const u16),
                nShow: SW_SHOWNORMAL.0,
                ptInvoke: POINT { x, y },
                ..Default::default()
            };
            let done = menu.InvokeCommand(&command as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO);
            if matches!(verb, "cut" | "copy") {
                // Este hilo no va a durar lo que el portapapeles.
                let _ = windows::Win32::System::Ole::OleFlushClipboard();
            }
            done.map(|()| (verb == "cut").then(|| DeskDone::Cut(paths.to_vec())))
        }
    };
    let _ = DestroyMenu(handle);
    result
}
