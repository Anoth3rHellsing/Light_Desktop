//! Win+Mayús+S sin Explorer: la herramienta de recortes de Windows la abre él, así que sin él no sale.
//! Se congela la pantalla en una imagen, se elige una zona encima y se copia de esa misma imagen: lo
//! que se ve al elegir es lo que se guarda.

use super::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;

static BUSY: AtomicBool = AtomicBool::new(false);

/// ¿Se está eligiendo una zona? Mientras tanto, la barra no vuelve a ponerse encima.
pub(super) fn active() -> bool {
    BUSY.load(Ordering::Relaxed)
}

/// Lo que se está eligiendo. Vive en el hilo de la captura mientras dura.
struct Pick {
    /// La pantalla tal cual, la misma oscurecida, y donde se compone cada dibujo.
    shot: HDC,
    dark: HDC,
    back: HDC,
    from: Option<POINT>,
    to: POINT,
    done: Option<RECT>,
    over: bool,
}

thread_local! {
    static PICK: RefCell<Option<Pick>> = const { RefCell::new(None) };
}

fn rect_of(a: POINT, b: POINT) -> RECT {
    RECT { left: a.x.min(b.x), top: a.y.min(b.y), right: a.x.max(b.x), bottom: a.y.max(b.y) }
}

fn point_of(lparam: LPARAM) -> POINT {
    POINT { x: lparam.0 as i16 as i32, y: (lparam.0 >> 16) as i16 as i32 }
}

/// Un lienzo del tamaño de la pantalla, con su mapa de bits puesto.
unsafe fn canvas(screen: HDC, width: i32, height: i32) -> Option<HDC> {
    let bitmap = CreateCompatibleBitmap(screen, width, height);
    if bitmap.is_invalid() {
        return None;
    }
    let dc = CreateCompatibleDC(Some(screen));
    SelectObject(dc, HGDIOBJ(bitmap.0));
    Some(dc)
}

unsafe fn discard(dc: HDC) {
    let bitmap = GetCurrentObject(dc, OBJ_BITMAP);
    let _ = DeleteDC(dc);
    let _ = DeleteObject(bitmap);
}

unsafe extern "system" fn pick_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let handled = PICK.with(|pick| {
        let Ok(mut pick) = pick.try_borrow_mut() else { return false };
        let Some(pick) = pick.as_mut() else { return false };
        match msg {
            WM_ERASEBKGND => {}
            WM_PAINT => paint(hwnd, pick),
            WM_LBUTTONDOWN => {
                pick.from = Some(point_of(lparam));
                pick.to = point_of(lparam);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            WM_MOUSEMOVE => {
                if let Some(from) = pick.from {
                    // Solo lo que cambia: la zona de antes y la de ahora, con su marco.
                    let (old, new) = (rect_of(from, pick.to), rect_of(from, point_of(lparam)));
                    let mut both = RECT::default();
                    let _ = UnionRect(&mut both, &old, &new);
                    let both = RECT { left: both.left.min(old.left) - 3, top: both.top.min(old.top) - 3, right: both.right.max(old.right) + 3, bottom: both.bottom.max(old.bottom) + 3 };
                    pick.to = point_of(lparam);
                    let _ = InvalidateRect(Some(hwnd), Some(&both), false);
                }
            }
            WM_LBUTTONUP => {
                if let Some(from) = pick.from.take() {
                    let zone = rect_of(from, point_of(lparam));
                    // Un toque sin arrastrar no es una zona: se puede volver a empezar.
                    if zone.right - zone.left >= 4 && zone.bottom - zone.top >= 4 {
                        pick.done = Some(zone);
                        pick.over = true;
                    }
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            WM_KEYDOWN if wparam.0 == VK_RETURN.0 as usize => {
                pick.done = monitor_here(hwnd);
                pick.over = true;
            }
            WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => pick.over = true,
            WM_RBUTTONUP | WM_CLOSE => pick.over = true,
            // Alt+Tab o un aviso que se pone delante: se deja.
            WM_ACTIVATE if wparam.0 & 0xFFFF == 0 => {
                pick.over = true;
                // Llega sin pasar por la cola: hay que despertar al bucle para que lo vea.
                let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            }
            _ => return false,
        }
        true
    });
    if handled { LRESULT(if msg == WM_ERASEBKGND { 1 } else { 0 }) } else { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// El monitor en el que está el ratón, en coordenadas de la ventana.
unsafe fn monitor_here(hwnd: HWND) -> Option<RECT> {
    let mut at = POINT::default();
    GetCursorPos(&mut at).ok()?;
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
        return None;
    }
    let mut origin = RECT::default();
    GetWindowRect(hwnd, &mut origin).ok()?;
    let r = info.rcMonitor;
    Some(RECT { left: r.left - origin.left, top: r.top - origin.top, right: r.right - origin.left, bottom: r.bottom - origin.top })
}

unsafe fn paint(hwnd: HWND, pick: &Pick) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    let area = ps.rcPaint;
    let copy = |to: HDC, from: HDC, r: RECT| {
        let _ = BitBlt(to, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(from), r.left, r.top, SRCCOPY);
    };
    copy(pick.back, pick.dark, area);
    if let Some(from) = pick.from {
        let zone = rect_of(from, pick.to);
        copy(pick.back, pick.shot, zone);
        let brush = CreateSolidBrush(COLORREF(0x00FF_FFFF));
        FrameRect(pick.back, &RECT { left: zone.left - 1, top: zone.top - 1, right: zone.right + 1, bottom: zone.bottom + 1 }, brush);
        let _ = DeleteObject(HGDIOBJ(brush.0));
    } else if let Some(screen) = monitor_here(hwnd) {
        hint(hwnd, pick.back, screen);
    }
    copy(dc, pick.back, area);
    let _ = EndPaint(hwnd, &ps);
}

/// Qué se puede hacer, arriba del monitor en el que está el ratón. Se va al empezar a arrastrar.
unsafe fn hint(hwnd: HWND, dc: HDC, screen: RECT) {
    let scale = GetDpiForWindow(hwnd).max(96) as i32;
    let px = |v: i32| v * scale / 96;
    let font = CreateFontW(-px(15), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
    let before = SelectObject(dc, HGDIOBJ(font.0));
    let mut text: Vec<u16> = "Arrastra para elegir una zona  ·  Intro: toda la pantalla  ·  Esc: cancelar".encode_utf16().collect();
    let mut size = RECT::default();
    DrawTextW(dc, &mut text, &mut size, DT_CALCRECT | DT_SINGLELINE);
    let (w, h) = (size.right + px(36), size.bottom + px(20));
    let left = (screen.left + screen.right - w) / 2;
    let mut bubble = RECT { left, top: screen.top + px(28), right: left + w, bottom: screen.top + px(28) + h };
    let brush = CreateSolidBrush(COLORREF(0x0020_1611));
    FillRect(dc, &bubble, brush);
    let _ = DeleteObject(HGDIOBJ(brush.0));
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, COLORREF(0x00F5_EDE8));
    DrawTextW(dc, &mut text, &mut bubble, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(dc, before);
    let _ = DeleteObject(HGDIOBJ(font.0));
}

/// Deja elegir una zona, la copia y la guarda. Espera a que se termine: en su propio hilo.
/// `None`: cancelado. `Some(None)`: copiada, pero no se ha podido guardar.
pub fn capture_area() -> Option<Option<PathBuf>> {
    if BUSY.swap(true, Ordering::Relaxed) {
        return None;
    }
    let image = unsafe { choose() };
    BUSY.store(false, Ordering::Relaxed);
    let image = image?;
    let mut png = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut png);
    image::ImageEncoder::write_image(encoder, &image.rgba, image.width, image.height, image::ExtendedColorType::Rgba8).ok()?;
    super::clipboard::put_image(&image, &png)?;
    Some(save(&png))
}

/// En la carpeta de capturas de Windows, donde también deja las suyas Win+ImpPant.
fn save(png: &[u8]) -> Option<PathBuf> {
    // No existe hasta la primera captura.
    let folder = PathBuf::from(unsafe { pwstr_take(SHGetKnownFolderPath(&FOLDERID_Screenshots, KF_FLAG_CREATE, None).ok()?) });
    let path = folder.join(chrono::Local::now().format("Captura %Y-%m-%d %H%M%S.png").to_string());
    std::fs::write(&path, png).ok().map(|_| path)
}

unsafe fn choose() -> Option<IconImage> {
    let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
    let (width, height) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
    let screen = GetDC(None);
    let canvases: Vec<HDC> = (0..3).map_while(|_| canvas(screen, width, height)).collect();
    let mut zone = None;
    if let [shot, dark, back] = canvases[..] {
        let _ = BitBlt(shot, 0, 0, width, height, Some(screen), x, y, SRCCOPY | CAPTUREBLT);
        // `dark` nace en negro: la pantalla encima, a medias.
        let _ = AlphaBlend(dark, 0, 0, width, height, shot, 0, 0, width, height, BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 140, ..Default::default() });
        PICK.set(Some(Pick { shot, dark, back, from: None, to: POINT::default(), done: None, over: false }));
        zone = ask([x, y, width, height]);
        PICK.set(None);
    }
    let image = zone.and_then(|zone: RECT| {
        let (w, h) = (zone.right.min(width) - zone.left.max(0), zone.bottom.min(height) - zone.top.max(0));
        if w <= 0 || h <= 0 {
            return None;
        }
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let dc = CreateCompatibleDC(Some(screen));
        let before = SelectObject(dc, HGDIOBJ(bitmap.0));
        let copied = BitBlt(dc, 0, 0, w, h, Some(canvases[0]), zone.left.max(0), zone.top.max(0), SRCCOPY).is_ok();
        SelectObject(dc, before);
        let _ = DeleteDC(dc);
        let image = if copied { super::clipboard::bitmap_pixels(bitmap, u32::MAX) } else { None };
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        image?.ok()
    });
    for dc in canvases {
        discard(dc);
    }
    ReleaseDC(None, screen);
    image
}

/// La ventana en la que se elige, a pantalla completa en todos los monitores.
unsafe fn ask([x, y, width, height]: [i32; 4]) -> Option<RECT> {
    let instance = HINSTANCE(GetModuleHandleW(None).ok()?.0);
    let class = w!("LightDesktop.Captura");
    let cursor = LoadCursorW(None, IDC_CROSS).unwrap_or_default();
    // La segunda vez ya está registrada, y vale igual.
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(pick_proc), hInstance: instance, lpszClassName: class, hCursor: cursor, ..Default::default() });
    let before = GetForegroundWindow();
    let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, w!("LightDesktop Captura"), WS_POPUP, x, y, width, height, None, None, Some(instance), None).ok()?;
    let _ = ShowWindow(hwnd, SW_SHOW);
    if !SetForegroundWindow(hwnd).as_bool() {
        SwitchToThisWindow(hwnd, true);
    }
    let mut msg = MSG::default();
    let over = || PICK.with(|pick| pick.borrow().as_ref().is_none_or(|pick| pick.over));
    while !over() && GetMessageW(&mut msg, None, 0, 0).as_bool() {
        // El ratón es suyo mientras arrastra, aunque salga de la ventana.
        if msg.message == WM_LBUTTONDOWN {
            SetCapture(hwnd);
        }
        DispatchMessageW(&msg);
    }
    let _ = ReleaseCapture();
    if GetForegroundWindow() == hwnd && IsWindow(Some(before)).as_bool() {
        let _ = SetForegroundWindow(before);
    }
    let zone = PICK.with(|pick| pick.borrow().as_ref().and_then(|pick| pick.done));
    let _ = DestroyWindow(hwnd);
    zone
}
