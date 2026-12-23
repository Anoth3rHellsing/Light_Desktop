//! El portapapeles: enterarse de que cambia, leerlo, ponerle algo y pegarlo en otra ventana. Lo que se
//! guarda y lo que no lo decide `crate::clipboard`; aquí no se escribe nada en ningún registro.

use super::*;
use crate::clipboard::{Content, Marks, Taken, MAX_IMAGE, MAX_PIXELS, MAX_TEXT};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_BITMAP, CF_DIB, CF_UNICODETEXT};

/// El hilo que escucha, si está encendido.
static LISTENER: AtomicU32 = AtomicU32::new(0);

/// Una ventana que nadie ve: el portapapeles pide una para avisar y para tener dueño.
unsafe fn hidden_window() -> Option<HWND> {
    CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), PCWSTR::null(), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).ok()
}

/// Llama a `on` con lo que se copie desde ahora, y con el número que Windows le da a ese contenido.
/// Windows avisa: mientras no se copia nada, el hilo está dormido.
pub fn clipboard_watch(on: impl Fn(Taken, u32) + Send + 'static) {
    clipboard_unwatch();
    let (ready, started) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("ld-clipboard".into()).spawn(move || unsafe {
        let window = hidden_window().filter(|hwnd| AddClipboardFormatListener(*hwnd).is_ok());
        let _ = ready.send(if window.is_some() { GetCurrentThreadId() } else { 0 });
        let Some(hwnd) = window else { return };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message != WM_CLIPBOARDUPDATE {
                DispatchMessageW(&msg);
                continue;
            }
            // Hay programas que copian en varios golpes: un instante, y se mira una sola vez.
            std::thread::sleep(Duration::from_millis(40));
            while PeekMessageW(&mut msg, Some(hwnd), WM_CLIPBOARDUPDATE, WM_CLIPBOARDUPDATE, PM_REMOVE).as_bool() {}
            let (taken, seq) = read(hwnd);
            on(taken, seq);
        }
        let _ = RemoveClipboardFormatListener(hwnd);
        let _ = DestroyWindow(hwnd);
    });
    if spawned.is_ok() {
        LISTENER.store(started.recv().unwrap_or(0), Ordering::Relaxed);
    }
}

pub fn clipboard_unwatch() {
    let thread = LISTENER.swap(0, Ordering::Relaxed);
    if thread != 0 {
        unsafe {
            let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Lo abre, aunque otro programa lo esté usando en este momento.
unsafe fn open_clipboard(owner: HWND) -> bool {
    (0..15).any(|i| {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(20));
        }
        OpenClipboard(Some(owner)).is_ok()
    })
}

unsafe fn format(name: PCWSTR) -> u32 {
    RegisterClipboardFormatW(name)
}

unsafe fn has(format: u32) -> bool {
    format != 0 && IsClipboardFormatAvailable(format).is_ok()
}

/// Copia un formato, con el portapapeles abierto. `Err` si pasa de `max` bytes.
unsafe fn copy_of(format: u32, max: usize) -> Option<Result<Vec<u8>, ()>> {
    let data = HGLOBAL(GetClipboardData(format).ok()?.0);
    let size = GlobalSize(data);
    if size == 0 {
        return None;
    }
    if size > max {
        return Some(Err(()));
    }
    let from = GlobalLock(data) as *const u8;
    if from.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(from, size).to_vec();
    let _ = GlobalUnlock(data);
    Some(Ok(bytes))
}

/// Lo que hay ahora mismo. Primero se mira si quien lo copió pide que no se guarde: en ese caso el
/// contenido no se llega ni a leer.
unsafe fn read(owner: HWND) -> (Taken, u32) {
    if !open_clipboard(owner) {
        return (Taken::Nothing, 0);
    }
    let taken = read_open();
    let seq = GetClipboardSequenceNumber();
    let _ = CloseClipboard();
    (taken, seq)
}

unsafe fn read_open() -> Taken {
    let can_include = format(w!("CanIncludeInClipboardHistory"));
    let marks = Marks {
        exclude: has(format(w!("ExcludeClipboardContentFromMonitorProcessing"))),
        ignore: has(format(w!("Clipboard Viewer Ignore"))),
        // Si no se entiende lo que dice, es que no.
        can_include: has(can_include).then(|| match copy_of(can_include, 64) {
            Some(Ok(bytes)) if bytes.len() >= 4 => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            _ => 0,
        }),
    };
    if marks.private() {
        return Taken::Private;
    }
    // Con las dos cosas (una tabla de Excel, por ejemplo), lo que se quiere casi siempre es el texto.
    if has(CF_UNICODETEXT.0 as u32) {
        return match copy_of(CF_UNICODETEXT.0 as u32, MAX_TEXT * 2) {
            Some(Ok(bytes)) => {
                let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|unit| *unit != 0).collect();
                let text = String::from_utf16_lossy(&units);
                if text.len() > MAX_TEXT { Taken::TooBig } else { Taken::Text(text) }
            }
            Some(Err(())) => Taken::TooBig,
            None => Taken::Nothing,
        };
    }
    let png = format(w!("PNG"));
    if has(png) {
        match copy_of(png, MAX_IMAGE) {
            Some(Ok(bytes)) => return Taken::Png(bytes),
            Some(Err(())) => return Taken::TooBig,
            None => {}
        }
    }
    // Windows da un mapa de bits a partir de cualquier otra imagen.
    if !has(CF_BITMAP.0 as u32) {
        return Taken::Nothing;
    }
    let Ok(bitmap) = GetClipboardData(CF_BITMAP.0 as u32) else { return Taken::Nothing };
    match bitmap_pixels(HBITMAP(bitmap.0), MAX_PIXELS) {
        Some(Ok(image)) => Taken::Pixels(image),
        Some(Err(())) => Taken::TooBig,
        None => Taken::Nothing,
    }
}

/// Los píxeles de un mapa de bits, opacos. `Err` si tiene más de `max`. No lo borra.
pub(super) unsafe fn bitmap_pixels(bitmap: HBITMAP, max: u32) -> Option<Result<IconImage, ()>> {
    let mut info = BITMAP::default();
    let got = GetObjectW(HGDIOBJ(bitmap.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut info as *mut BITMAP as *mut c_void));
    let (width, height) = (info.bmWidth, info.bmHeight.abs());
    if got == 0 || width <= 0 || height <= 0 {
        return None;
    }
    if width as u64 * height as u64 > max as u64 {
        return Some(Err(()));
    }
    let mut header = BITMAPINFO { bmiHeader: dib_header(width, -height), ..Default::default() }; // de arriba abajo
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    let dc = GetDC(None);
    let lines = GetDIBits(dc, bitmap, 0, height as u32, Some(rgba.as_mut_ptr() as *mut c_void), &mut header, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    if lines == 0 {
        return None;
    }
    for p in rgba.chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    Some(Ok(IconImage { width: width as u32, height: height as u32, rgba }))
}

fn dib_header(width: i32, height: i32) -> BITMAPINFOHEADER {
    BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: height, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }
}

/// Le pasa unos bytes a Windows, que a partir de ahí son suyos.
unsafe fn give(format: u32, bytes: &[u8]) -> bool {
    let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
    let to = GlobalLock(memory) as *mut u8;
    if to.is_null() {
        let _ = GlobalFree(Some(memory));
        return false;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
    let _ = GlobalUnlock(memory);
    if SetClipboardData(format, Some(HANDLE(memory.0))).is_err() {
        let _ = GlobalFree(Some(memory));
        return false;
    }
    true
}

/// El formato de imagen que entienden todos: cabecera y filas de abajo arriba. No tiene transparencia:
/// lo que la tuviera va sobre blanco.
fn dib_of(image: &IconImage) -> Vec<u8> {
    let (width, height) = (image.width as usize, image.height as usize);
    let header = dib_header(image.width as i32, image.height as i32);
    let mut out = Vec::with_capacity(header.biSize as usize + width * height * 4);
    out.extend_from_slice(unsafe { std::slice::from_raw_parts(&header as *const BITMAPINFOHEADER as *const u8, header.biSize as usize) });
    for row in image.rgba.chunks_exact(width * 4).rev() {
        for p in row.chunks_exact(4) {
            let a = p[3] as u32;
            let over = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
            out.extend_from_slice(&[over(p[2]), over(p[1]), over(p[0]), 255]);
        }
    }
    out
}

/// Pone algo en el portapapeles. Devuelve el número que Windows le ha dado.
pub fn clipboard_put(content: &Content) -> Option<u32> {
    match content {
        Content::Text(text) => {
            let bytes: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            put(|| unsafe { give(CF_UNICODETEXT.0 as u32, &bytes) })
        }
        Content::Image(picture) => put_image(&crate::clipboard::pixels(picture)?, &picture.png),
    }
}

/// Con el PNG además del formato de siempre: quien lo entiende recibe la imagen exacta.
pub(super) fn put_image(image: &IconImage, png: &[u8]) -> Option<u32> {
    let dib = dib_of(image);
    put(|| unsafe { give(CF_DIB.0 as u32, &dib) && give(format(w!("PNG")), png) })
}

fn put(fill: impl FnOnce() -> bool) -> Option<u32> {
    unsafe {
        let owner = hidden_window()?;
        let mut ok = false;
        if open_clipboard(owner) {
            let _ = EmptyClipboard();
            ok = fill();
            let _ = CloseClipboard();
        }
        let seq = GetClipboardSequenceNumber();
        let _ = DestroyWindow(owner);
        ok.then_some(seq)
    }
}

/// ¿Sigue en el portapapeles lo mismo que cuando Windows le puso ese número?
pub fn clipboard_is(seq: u32) -> bool {
    seq != 0 && unsafe { GetClipboardSequenceNumber() } == seq
}

/// Pega en una ventana, en cuanto esté delante y se suelten Mayús, Alt y compañía. Tarda: en su hilo.
pub fn paste_into(hwnd: isize) -> bool {
    let wait = |ready: &dyn Fn() -> bool| (0..80).any(|_| ready() || { std::thread::sleep(Duration::from_millis(15)); false });
    let held = [VK_LWIN, VK_RWIN, VK_MENU, VK_SHIFT, VK_CONTROL];
    wait(&|| unsafe { id_of(GetForegroundWindow()) } == hwnd)
        && wait(&|| !held.iter().any(|key| unsafe { GetAsyncKeyState(key.0 as i32) } < 0))
        && send_chord(&[VK_CONTROL, VIRTUAL_KEY('V' as u16)])
}

/// Dónde se está escribiendo (`[izquierda, arriba, abajo]`, en píxeles), o dónde está el ratón si la
/// ventana de delante no lo dice.
pub fn typing_at() -> [i32; 3] {
    unsafe {
        let front = GetForegroundWindow();
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if !front.is_invalid() && GetGUIThreadInfo(GetWindowThreadProcessId(front, None), &mut info).is_ok() && !info.hwndCaret.is_invalid() {
            let caret = info.rcCaret;
            let mut at = POINT { x: caret.left, y: caret.top };
            // Los hay que no lo mueven de la esquina: ese no dice nada.
            if caret.bottom > caret.top && (caret.left, caret.top) != (0, 0) && ClientToScreen(info.hwndCaret, &mut at).as_bool() {
                return [at.x, at.y, at.y + caret.bottom - caret.top];
            }
        }
    }
    let [x, y] = cursor_at().unwrap_or_default();
    [x, y, y]
}
