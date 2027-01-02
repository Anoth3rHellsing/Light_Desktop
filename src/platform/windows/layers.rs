//! Las demás ventanas de LightDesktop: el escritorio, el Director, el selector, la miniatura de la barra
//! y los avisos. Dónde va cada una, encima de qué, y con el teclado o sin él.

use super::*;

/// Mantiene la capa de escritorio de un monitor a pantalla completa, justo encima del
/// escritorio de Explorer y por debajo de todo lo demás (también cuando se pulsa Win+D).
pub fn place_desktop(desktop_index: usize, monitor: &Monitor) -> bool {
    unsafe {
        let Some(hwnd) = own_window(&desktop_title(desktop_index)) else { return false };
        ensure_ex_style(hwnd, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
        files::adopt(desktop_index, hwnd);
        bare(hwnd);

        let monitor = rect_of(monitor);
        let current = window_rect(hwnd);
        if current.left != monitor.left
            || current.top != monitor.top
            || current.right != monitor.right
            || current.bottom != monitor.bottom
        {
            square_corners(hwnd);
            put(hwnd, HWND_TOP, [monitor.left, monitor.top, monitor.right, monitor.bottom], SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }

        let order: Vec<HWND> = visible_zorder().into_iter().filter(|h| *h != hwnd).collect();
        let full = visible_zorder();
        let me = full.iter().position(|h| *h == hwnd);
        let shell_top = order.iter().position(|h| is_shell_desktop_class(&class_of(*h)));

        match shell_top {
            Some(index) => {
                // ¿Ya estamos justo encima del escritorio? Las capas de los otros monitores
                // pueden quedar en medio: si no, se pelearían por el mismo sitio sin parar.
                let siblings: Vec<HWND> = (0..8).filter(|i| *i != desktop_index).filter_map(|i| own_window(&desktop_title(i))).collect();
                let in_place = me.map_or(false, |m| full[m + 1..].iter().find(|h| !siblings.contains(h)) == Some(&order[index]));
                if !in_place {
                    let after = if index == 0 {
                        HWND_TOP
                    } else {
                        let above = order[index - 1];
                        if ex_style(above).contains(WS_EX_TOPMOST) {
                            HWND_TOP
                        } else {
                            above
                        }
                    };
                    let _ = files::while_placing(|| SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE));
                }
            }
            None => {
                if me.map_or(true, |m| m + 1 != full.len()) {
                    let _ = files::while_placing(|| SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE));
                }
            }
        }
        true
    }
}

/// El lanzador cubre un monitor entero y toma el foco (necesita teclado).
/// Quita el Director de la vista sin esperar a que se destruya su ventana.
pub fn hide_launcher() {
    unsafe {
        if let Some(hwnd) = own_window(LAUNCHER_TITLE) {
            if IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

/// Le da a la barra su turno de dibujo. Windows reparte el repintado de arriba abajo y solo
/// cuando no hay nada más en cola: con el Director encima y dibujando sin parar (un equipo lento
/// o sin gráfica), a la barra no le llegaría nunca. Un aviso en la cola sí pasa por delante: la
/// barra se dibuja en cuanto acaba el fotograma en curso. Se llama desde el hilo de la interfaz.
pub fn give_bar_a_turn() {
    unsafe {
        if let Some(hwnd) = own_window(crate::platform::BAR_TITLE) {
            let _ = PostMessageW(Some(hwnd), WM_PAINT, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn place_launcher(monitor: &Monitor) -> bool {
    unsafe {
        let Some(hwnd) = own_window(LAUNCHER_TITLE) else { return false };
        ensure_ex_style(hwnd, WS_EX_TOOLWINDOW);
        square_corners(hwnd);
        reader::attach(hwnd);
        bare(hwnd);
        let monitor = rect_of(monitor);
        put(hwnd, HWND_TOPMOST, [monitor.left, monitor.top, monitor.right, monitor.bottom], SWP_SHOWWINDOW);
        take_front(hwnd);
        true
    }
}

/// Le da el teclado a una ventana nuestra que se acaba de pedir. Windows solo se lo concede a quien
/// recibió la última pulsación: si la ventana tarda en salir y entretanto otra ha pasado delante, lo
/// niega cuantas veces se pida, y Esc o las flechas irían a la otra. Un movimiento de ratón de cero
/// píxeles cuenta como pulsación nuestra.
pub(super) unsafe fn take_front(hwnd: HWND) {
    if GetForegroundWindow() == hwnd || SetForegroundWindow(hwnd).as_bool() {
        return;
    }
    SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], std::mem::size_of::<INPUT>() as i32);
    if !SetForegroundWindow(hwnd).as_bool() {
        SwitchToThisWindow(hwnd, true);
    }
}

/// Deja el selector de ventanas encima de todo. Con Alt+Tab no toma el foco: así, al soltar,
/// la ventana de la que se venía sigue siendo la anterior.
pub fn place_switcher(at: [i32; 4], focus: bool) -> bool {
    unsafe {
        let Some(hwnd) = own_window(crate::platform::SWITCHER_TITLE) else { return false };
        ensure_ex_style(hwnd, WS_EX_TOOLWINDOW);
        let flags = SWP_SHOWWINDOW;
        put(hwnd, HWND_TOPMOST, at, if focus { flags } else { flags | SWP_NOACTIVATE });
        if focus {
            take_front(hwnd);
        }
        true
    }
}

/// La miniatura de un botón de la barra: encima de todo y sin tomar el foco.
pub fn place_peek(at: [i32; 4]) -> bool {
    unsafe {
        let Some(hwnd) = own_window(crate::platform::PEEK_TITLE) else { return false };
        ensure_ex_style(hwnd, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
        put(hwnd, HWND_TOPMOST, at, SWP_SHOWWINDOW | SWP_NOACTIVATE)
    }
}

/// La ventana de los avisos, si se ha enseñado (0 = no hay).
pub(super) static TOASTS_HWND: AtomicIsize = AtomicIsize::new(0);

/// El Director también va encima de todo, y al abrirse taparía los avisos que ya estaban a la vista.
pub(super) fn keep_toasts_above_director() {
    let id = TOASTS_HWND.load(Ordering::Relaxed);
    if id == 0 {
        return;
    }
    unsafe {
        let hwnd = hwnd_of(id);
        if !IsWindow(Some(hwnd)).as_bool() {
            TOASTS_HWND.store(0, Ordering::Relaxed);
            return;
        }
        let Some(director) = own_window(LAUNCHER_TITLE) else { return };
        let mut above = hwnd;
        while let Ok(next) = GetWindow(above, GW_HWNDPREV) {
            if next == director {
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                return;
            }
            above = next;
        }
    }
}

/// WS_EX_NOACTIVATE no basta cuando delante está otra ventana de este mismo programa: el clic le
/// quitaba el foco al Director, que se cierra al perderlo.
unsafe extern "system" fn toasts_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

/// La ventana de los avisos: encima de todo, sin tomar el foco y del tamaño justo, para que el resto
/// de la pantalla siga recibiendo los clics. Nace transparente al ratón (ver `app.rs`) y así sigue
/// hasta el primer dibujo: antes no tiene estos estilos y un clic le daría el foco.
pub fn place_toasts(at: [i32; 4], opacity: f32, round: bool, raise: bool) -> bool {
    unsafe {
        let Some(hwnd) = own_window(crate::platform::TOASTS_TITLE) else { return false };
        if TOASTS_HWND.swap(id_of(hwnd), Ordering::Relaxed) != id_of(hwnd) {
            let _ = SetWindowSubclass(hwnd, Some(toasts_proc), 0x4C45, 0);
        }
        let style = ex_style(hwnd);
        let wanted = (style | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED) & !WS_EX_TRANSPARENT;
        if style != wanted {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted.0 as isize);
        }
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (opacity.clamp(0.0, 1.0) * 255.0) as u8, LWA_ALPHA);
        let now = window_rect(hwnd);
        if !raise && [now.left, now.top, now.right, now.bottom] == at && IsWindowVisible(hwnd).as_bool() {
            return true;
        }
        let corners: i32 = if round { 2 } else { 1 }; // DWMWCP_ROUND, DWMWCP_DONOTROUND
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corners as *const i32 as *const c_void, std::mem::size_of::<i32>() as u32);
        put(hwnd, HWND_TOPMOST, at, SWP_SHOWWINDOW | SWP_NOACTIVATE)
    }
}

/// ¿Tiene el foco el selector? `None` mientras Windows lo está pasando de una ventana a otra.
pub fn switcher_has_focus() -> Option<bool> {
    unsafe {
        let front = GetForegroundWindow();
        let own = own_window(crate::platform::SWITCHER_TITLE)?;
        (!front.is_invalid()).then(|| front == own)
    }
}

/// ¿Ha enseñado ya la biblioteca de ventanas la del selector? Hasta terminar el primer dibujo la da
/// por escondida: enseñarla antes desde aquí acaba en que la vuelve a esconder y pierde el foco.
pub fn switcher_shown() -> bool {
    unsafe { own_window(crate::platform::SWITCHER_TITLE).is_some_and(|hwnd| IsWindowVisible(hwnd).as_bool()) }
}

pub fn hide_switcher() {
    show_previews(crate::platform::SWITCHER_TITLE, &[]);
    unsafe {
        if let Some(hwnd) = own_window(crate::platform::SWITCHER_TITLE) {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

struct Preview {
    /// Título de la ventana de LightDesktop que la enseña.
    host: &'static str,
    hwnd: isize,
    thumb: isize,
    area: [i32; 4],
}

/// Miniaturas en vivo puestas ahora mismo.
static PREVIEWS: Mutex<Vec<Preview>> = Mutex::new(Vec::new());

/// Coloca sobre una ventana de LightDesktop la imagen en vivo de cada ventana, sin deformarla, y retira las que
/// ya no están en la lista. Las compone Windows: aquí no se copia ni un píxel.
pub fn show_previews(host: &'static str, items: &[(isize, [i32; 4])]) {
    let mut shown = PREVIEWS.lock();
    if items.is_empty() && !shown.iter().any(|p| p.host == host) {
        return;
    }
    unsafe {
        shown.retain(|p| {
            let keep = p.host != host || items.iter().any(|(hwnd, _)| *hwnd == p.hwnd);
            if !keep {
                let _ = DwmUnregisterThumbnail(p.thumb);
            }
            keep
        });
        let Some(window) = own_window(host) else { return };
        for (hwnd, area) in items {
            let at = shown.iter().position(|p| p.host == host && p.hwnd == *hwnd);
            if at.is_some_and(|at| shown[at].area == *area) {
                continue;
            }
            let thumb = match at {
                Some(at) => shown[at].thumb,
                None => match DwmRegisterThumbnail(window, hwnd_of(*hwnd)) {
                    Ok(thumb) => {
                        shown.push(Preview { host, hwnd: *hwnd, thumb, area: *area });
                        thumb
                    }
                    Err(_) => continue,
                },
            };
            let size = DwmQueryThumbnailSourceSize(thumb).unwrap_or_default();
            let (w, h) = ((area[2] - area[0]) as f32, (area[3] - area[1]) as f32);
            let fit = if size.cx > 0 && size.cy > 0 { (w / size.cx as f32).min(h / size.cy as f32).min(1.0) } else { continue };
            let (dw, dh) = ((size.cx as f32 * fit) as i32, (size.cy as f32 * fit) as i32);
            let (x, y) = (area[0] + (w as i32 - dw) / 2, area[1] + (h as i32 - dh) / 2);
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: RECT { left: x, top: y, right: x + dw, bottom: y + dh },
                fVisible: true.into(),
                opacity: 255,
                ..Default::default()
            };
            let _ = DwmUpdateThumbnailProperties(thumb, &properties);
            if let Some(p) = shown.iter_mut().find(|p| p.host == host && p.hwnd == *hwnd) {
                p.area = *area;
            }
        }
    }
}

/// Cuántas miniaturas hay puestas ahora mismo (para las pruebas).
pub fn preview_count() -> usize {
    PREVIEWS.lock().len()
}

/// La región recorta tanto el dibujo como los clics. Windows toma posesión al instalarla.
pub type GlassMask = Option<(isize, [i32; 4], u8)>;

pub fn shape_glass(title: &str, position: Option<[i32; 4]>, bounds: [i32; 4], alpha: u8, cache: &mut GlassMask) {
    shape_window(title, position, bounds, alpha, cache, false);
}

pub fn shape_notch(at: [i32; 4], bounds: [i32; 4], cache: &mut GlassMask) {
    shape_window(crate::ui::glass::TITLE, Some(at), bounds, 255, cache, true);
}

// La región también recorta el área de clic. La ventana conserva el tamaño máximo
// para no recrear la superficie gráfica a cada paso del despliegue.
fn notch_points([l, _, r, b]: [i32; 4]) -> [POINT; 36] {
    let mut path = [POINT::default(); 36];
    let lip = l.min(b / 4).max(1);
    let radius = (b - lip).min((r - l) / 13).max(1);
    for i in 0..=8 {
        let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_2 / 8.0).sin_cos();
        path[i] = POINT { x: l - lip + (s * lip as f32).round() as i32, y: lip - (c * lip as f32).round() as i32 };
        path[i+9] = POINT { x: l + radius - (c * radius as f32).round() as i32, y: b - radius + (s * radius as f32).round() as i32 };
    }
    for i in 0..18 {
        path[35-i] = POINT { x: l + r - path[i].x, y: path[i].y };
    }
    path
}

fn shape_window(title: &str, position: Option<[i32; 4]>, bounds: [i32; 4], alpha: u8, cache: &mut GlassMask, notch: bool) {
    unsafe {
        let Some(hwnd) = own_window(title) else { return };
        if bounds == [0; 4] {
            let _ = SetWindowRgn(hwnd, None, true);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex_style(hwnd) & !WS_EX_LAYERED).0 as isize);
            *cache = None;
            return;
        }
        let wanted = (id_of(hwnd), bounds, alpha);
        if let Some(at) = position {
            let r = window_rect(hwnd);
            if cache.is_none() || [r.left,r.top,r.right,r.bottom] != at || !IsWindowVisible(hwnd).as_bool() {
                put(hwnd, HWND_TOPMOST, at, SWP_SHOWWINDOW | SWP_NOACTIVATE);
            }
        }
        if *cache == Some(wanted) && ex_style(hwnd).contains(WS_EX_LAYERED) { return; }
        ensure_ex_style(hwnd, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED);
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
        let [l,t,r,b] = bounds;
        let d = (b-t).max(1);
        let region = if notch {
            CreatePolygonRgn(&notch_points(bounds), WINDING)
        } else {
            CreateRoundRectRgn(l, t, r+1, b+1, d, d)
        };
        if region.0.is_null() { return; }
        if SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        } else {
            *cache = Some(wanted);
        }
    }
}

/// Una acción explícita por clic, sin atajos globales, lectura de mensajes ni tokens.
pub fn discord_press(shared: std::sync::Arc<crate::state::Shared>, id: isize, leave: bool) {
    use std::sync::atomic::AtomicBool;
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) { return; }
    if std::thread::Builder::new().name("ld-voice".into()).spawn(move || {
        let ok = unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                let result = invoke_discord(hwnd_of(id), leave).unwrap_or(false);
                CoUninitialize();
                result
            } else { false }
        };
        BUSY.store(false, Ordering::Release);
        if !ok {
            shared.toast("Discord", "No identifiqué los controles de voz. Abre Discord y comprueba la llamada.", crate::widgets::ToastLevel::Warning, 5, None);
        }
    }).is_err() { BUSY.store(false, Ordering::Release); }
}

unsafe fn invoke_discord(hwnd: HWND, leave: bool) -> windows::core::Result<bool> {
    use windows::Win32::UI::Accessibility::*;
    use windows::Win32::System::Variant::VARIANT;
    let pid = pid_of(hwnd);
    if pid == 0 || !crate::ui::glass::discord_name(&others::exe_of(pid)) { return Ok(false); }
    let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let root = automation.ElementFromHandle(hwnd)?;
    let buttons = automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
    let matches = root.FindAll(TreeScope_Descendants, &buttons)?;
    let mut mic = None;
    let mut disconnect = None;
    let count = matches.Length()?;
    if count > 600 { return Ok(false); }
    for i in 0..count {
        let el = matches.GetElement(i)?;
        if !el.CurrentIsEnabled()?.as_bool() || el.CurrentIsOffscreen()?.as_bool() { continue; }
        let name = el.CurrentName()?.to_string().trim().to_lowercase();
        let slot = match name.as_str() {
            "mute" | "unmute" | "silenciar" | "activar micrófono" | "silenciar micrófono" | "dejar de silenciar" | "quitar silencio" => &mut mic,
            "disconnect" | "disconnect from voice" | "desconectar" | "desconectarse" | "colgar" | "leave call" | "salir de la llamada" => &mut disconnect,
            _ => continue,
        };
        if slot.replace(el).is_some() { return Ok(false); }
    }
    // Si falta uno de los dos botones o hay varios, no adivinar.
    let (Some(mic), Some(hang)) = (mic, disconnect) else { return Ok(false) };
    if pid_of(hwnd) != pid { return Ok(false); }
    let target = if leave { hang } else { mic };
    let action: IUIAutomationInvokePattern = target.GetCurrentPatternAs(UIA_InvokePatternId)?;
    action.Invoke()?;
    Ok(true)
}
