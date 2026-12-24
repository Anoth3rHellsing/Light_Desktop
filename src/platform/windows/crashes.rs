//! Las caídas que no son un `panic`: algo nativo (la gráfica, una extensión del explorador) que
//! revienta dentro del programa.

use super::*;
use std::sync::OnceLock;
use windows::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT};

struct Order {
    /// La orden se prepara al arrancar: al caerse, la memoria puede estar ya estropeada.
    head: Vec<u16>,
    tail: Vec<u16>,
    exit: Option<i32>,
}

static ORDER: OnceLock<Order> = OnceLock::new();
/// Una opción más para la orden, si las cosas han cambiado desde que se preparó.
static NOTE: OnceLock<Vec<u16>> = OnceLock::new();

/// Una línea que se escribe sin pedir memoria.
struct Line {
    text: [u16; 2048], // Windows pide poder escribir en ella
    len: usize,
}

impl Line {
    fn put(&mut self, text: &[u16]) {
        let room = self.text.len() - 1 - self.len;
        let text = &text[..text.len().min(room)];
        self.text[self.len..self.len + text.len()].copy_from_slice(text);
        self.len += text.len();
    }

    fn hex(&mut self, value: usize) {
        let digits = (usize::BITS - (value | 1).leading_zeros()).div_ceil(4);
        for digit in (0..digits).rev() {
            self.put(&[u16::from(b"0123456789abcdef"[value >> (digit * 4) & 0xF])]);
        }
    }
}

/// Dónde ha sido: el nombre del fichero, sin su carpeta, y a qué distancia de su principio.
unsafe fn put_place(line: &mut Line, address: *const c_void) {
    let mut module = HMODULE::default();
    let from = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let _ = GetModuleHandleExW(from, PCWSTR(address as *const u16), &mut module);
    let mut path = [0u16; 512];
    let len = if module.is_invalid() { 0 } else { GetModuleFileNameW(Some(module), &mut path) as usize };
    let name = path[..len].rsplit(|c| *c == u16::from(b'\\')).next().unwrap_or_default();
    if name.is_empty() {
        return line.put(&[u16::from(b'?')]);
    }
    for c in name {
        // Un espacio la partiría en dos opciones.
        line.put(&[if *c <= 32 || *c == u16::from(b'"') { u16::from(b'_') } else { *c }]);
    }
    line.put(&[u16::from(b'+')]);
    line.hex(address as usize - module.0 as usize);
}

unsafe extern "system" fn crashed(info: *const EXCEPTION_POINTERS) -> i32 {
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Some(order) = ORDER.get().filter(|_| !ONCE.swap(true, Ordering::AcqRel)) else { return 0 };
    let (code, address) = info.as_ref().and_then(|info| info.ExceptionRecord.as_ref()).map_or((0, std::ptr::null()), |record| (record.ExceptionCode.0 as u32, record.ExceptionAddress as *const c_void));
    let mut line = Line { text: [0; 2048], len: 0 };
    line.put(&order.head);
    line.hex(code as usize);
    line.put(&[u16::from(b' ')]);
    put_place(&mut line, address);
    line.put(&order.tail);
    if let Some(note) = NOTE.get() {
        line.put(note);
    }
    let info = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut process = PROCESS_INFORMATION::default();
    let _ = CreateProcessW(None, Some(PWSTR(line.text.as_mut_ptr())), None, None, false, PROCESS_CREATION_FLAGS(CREATE_NO_WINDOW), None, None, &info, &mut process);
    if let Some(exit) = order.exit {
        end_now(exit);
    }
    0 // que Windows siga como siempre, con su informe del error
}

/// Si algo nativo revienta, lanza `<head> <native> <código> <módulo+sitio><tail>`: otro proceso, sano,
/// apunta lo que ha pasado, devuelve la barra de Windows y vuelve a abrir este. Con `exit`, además se
/// sale en el acto con ese código.
pub fn watch_exceptions(head: &str, native: &str, tail: &str, exit: Option<i32>) {
    let _ = ORDER.set(Order { head: format!("{head} {native} ").encode_utf16().collect(), tail: tail.encode_utf16().collect(), exit });
    unsafe { SetUnhandledExceptionFilter(Some(crashed)) };
}

/// Añade una opción a la orden de `watch_exceptions`.
pub fn exceptions_note(option: &str) {
    let _ = NOTE.set(format!(" {option}").encode_utf16().collect());
}

/// Termina ya, sin despedirse de las bibliotecas: con la gráfica perdida, la suya puede no contestar.
pub fn end_now(code: i32) -> ! {
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), code as u32);
    }
    std::process::abort()
}
