//! El idioma del teclado y mandar pulsaciones.

use super::*;
use crate::platform::Language;
use windows::Win32::Globalization::{GetLocaleInfoW, LOCALE_SISO3166CTRYNAME, LOCALE_SLOCALIZEDDISPLAYNAME, LOCALE_SNATIVELANGUAGENAME};
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

/// Pulsa las teclas en orden y las suelta al revés.
pub(super) fn send_chord(keys: &[VIRTUAL_KEY]) -> bool {
    let make = |vk: &VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: *vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
    let inputs: Vec<INPUT> = keys.iter().map(|vk| make(vk, false)).chain(keys.iter().rev().map(|vk| make(vk, true))).collect();
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) == inputs.len() as u32 }
}

/// Los idiomas instalados y cómo se llaman, para no preguntarlo en cada repaso.
static KNOWN: Mutex<Vec<(isize, Language)>> = Mutex::new(Vec::new());
/// El último activo que se supo: las consolas clásicas no lo dicen.
static LAST: AtomicIsize = AtomicIsize::new(0);

fn installed() -> Vec<isize> {
    unsafe {
        let mut list = [HKL::default(); 32];
        let count = GetKeyboardLayoutList(Some(&mut list)).clamp(0, 32) as usize;
        list[..count].iter().map(|layout| layout.0 as isize).collect()
    }
}

fn locale_text(language: u32, kind: u32) -> String {
    let mut text = [0u16; 128];
    let len = unsafe { GetLocaleInfoW(language, kind, Some(&mut text)) };
    String::from_utf16_lossy(&text[..(len - 1).max(0) as usize])
}

/// El nombre de la distribución («United States-International»), que solo está en el registro.
fn layout_name(layout: isize) -> Option<String> {
    let layouts = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts").ok()?;
    let device = (layout as u32) >> 16;
    let text = |key: &str| layouts.open_subkey(key).ok()?.get_value::<String, _>("Layout Text").ok();
    if device & 0xF000 != 0xF000 {
        return text(&format!("{device:08X}"));
    }
    // Las variantes van por un número aparte.
    let id = format!("{:04x}", device & 0x0FFF);
    layouts.enum_keys().flatten().find(|key| layouts.open_subkey(key).ok().and_then(|k| k.get_value::<String, _>("Layout Id").ok()).is_some_and(|found| found.eq_ignore_ascii_case(&id))).and_then(|key| text(&key))
}

fn describe(layouts: &[isize]) -> Vec<(isize, Language)> {
    let names = layouts.iter().map(|layout| {
        let language = *layout as u32 & 0xFFFF;
        let code: String = locale_text(language, LOCALE_SNATIVELANGUAGENAME).chars().take(3).collect::<String>().to_uppercase();
        let name = locale_text(language, LOCALE_SLOCALIZEDDISPLAYNAME);
        let layout_name = layout_name(*layout).unwrap_or_default();
        Language { code, variant: locale_text(language, LOCALE_SISO3166CTRYNAME), name, layout: layout_name }
    });
    let mut names: Vec<Language> = names.collect();
    crate::platform::tell_apart(&mut names);
    layouts.iter().copied().zip(names).collect()
}

/// El de la ventana de delante, o el último que se supo.
fn active() -> isize {
    let layout = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None)).0 as isize };
    if layout != 0 { layout } else { LAST.load(Ordering::Relaxed) }
}

/// El idioma con el que escribe la ventana de delante. `None` si solo hay uno instalado.
pub fn language() -> Option<Language> {
    let layouts = installed();
    if layouts.len() < 2 {
        return None;
    }
    let active = active();
    let mut known = KNOWN.lock();
    if !known.iter().map(|(layout, _)| *layout).eq(layouts.iter().copied()) {
        *known = describe(&layouts);
    }
    let (layout, language) = known.iter().find(|(layout, _)| *layout == active).or(known.first())?;
    LAST.store(*layout, Ordering::Relaxed);
    Some(language.clone())
}

/// Pide a la ventana de delante que pase al siguiente idioma instalado, que es lo que hace Windows.
pub fn next_language() {
    let layouts = installed();
    if layouts.len() < 2 {
        return;
    }
    let active = active();
    let now = layouts.iter().position(|layout| *layout == active).unwrap_or(0);
    let next = layouts[(now + 1) % layouts.len()];
    unsafe {
        let front = GetForegroundWindow();
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let focus = GetGUIThreadInfo(GetWindowThreadProcessId(front, None), &mut info).is_ok() && !info.hwndFocus.is_invalid();
        let _ = PostMessageW(Some(if focus { info.hwndFocus } else { front }), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(next));
    }
    LAST.store(next, Ordering::Relaxed);
}
