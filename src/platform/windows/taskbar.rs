//! La barra de tareas de Windows: esconderla sin que Explorer guarde su sitio, enseñarla un momento y
//! devolverla como estaba.

use super::*;

pub(super) struct NativeTaskbar {
    /// Estado de "ocultar automáticamente" antes de tocar nada (para devolverlo al salir).
    pub(super) original_autohide: Option<bool>,
    pub(super) hidden: bool,
    pub(super) peeking: bool,
}

pub(super) static NATIVE: Mutex<NativeTaskbar> = Mutex::new(NativeTaskbar { original_autohide: None, hidden: false, peeking: false });

fn taskbar_state_file() -> PathBuf {
    data_dir().join("taskbar_state.json")
}

/// Cómo estaba «ocultar automáticamente» antes de tocarlo, según quedó apuntado.
fn saved_autohide() -> Option<bool> {
    let text = std::fs::read_to_string(taskbar_state_file()).ok()?;
    serde_json::from_str::<serde_json::Value>(&text).ok()?.get("autohide")?.as_bool()
}

/// Ventanas de primer nivel de una clase que no son de este proceso.
unsafe fn foreign_windows_of_class(class: PCWSTR) -> Vec<HWND> {
    let own = GetCurrentProcessId();
    let mut found = Vec::new();
    let mut after: Option<HWND> = None;
    // El límite evita un bucle infinito si el orden de ventanas cambia mientras se recorre.
    for _ in 0..64 {
        match FindWindowExW(None, after, class, PCWSTR::null()) {
            Ok(hwnd) if !hwnd.0.is_null() => {
                if pid_of(hwnd) != own {
                    found.push(hwnd);
                }
                after = Some(hwnd);
            }
            _ => break,
        }
    }
    found
}

/// La barra de tareas de Explorer en el monitor principal.
pub(super) unsafe fn tray_window() -> Option<HWND> {
    foreign_windows_of_class(w!("Shell_TrayWnd")).into_iter().next()
}

/// Todas las barras de Explorer: la principal y las de los demás monitores.
pub(super) unsafe fn native_taskbars() -> Vec<HWND> {
    let mut all = foreign_windows_of_class(w!("Shell_TrayWnd"));
    all.extend(foreign_windows_of_class(w!("Shell_SecondaryTrayWnd")));
    all
}

pub(super) unsafe fn taskbar_autohide() -> bool {
    let mut data = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
    (SHAppBarMessage(ABM_GETSTATE, &mut data) as u32 & ABS_AUTOHIDE) != 0
}

pub(super) unsafe fn set_taskbar_autohide(autohide: bool) {
    let Some(tray) = tray_window() else { return };
    let mut data = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: tray,
        lParam: LPARAM(if autohide { ABS_AUTOHIDE as isize } else { ABS_ALWAYSONTOP as isize }),
        ..Default::default()
    };
    SHAppBarMessage(ABM_SETSTATE, &mut data);
}

/// Oculta (o devuelve) la barra de tareas de Windows. Se puede llamar a menudo:
/// Explorer a veces la vuelve a mostrar por su cuenta y hay que insistir.
pub fn set_native_taskbar_hidden(hidden: bool) {
    unsafe {
        let mut native = NATIVE.lock();
        if hidden {
            if native.original_autohide.is_none() {
                // Si quedó un fichero de un cierre brusco, ese es el estado original de verdad.
                let original = saved_autohide().unwrap_or_else(|| taskbar_autohide());
                native.original_autohide = Some(original);
                let _ = crate::config::write_atomic(
                    &taskbar_state_file(),
                    serde_json::json!({ "autohide": original }).to_string().as_bytes(),
                );
                // En modo "ocultar automáticamente" la barra no reserva espacio en pantalla.
                set_taskbar_autohide(true);
            }
            native.hidden = true;
            let peeking = native.peeking;
            drop(native);
            let primary = tray_window();
            for taskbar in native_taskbars() {
                // Durante el vistazo a la bandeja la principal se queda visible.
                if peeking && Some(taskbar) == primary {
                    continue;
                }
                if IsWindowVisible(taskbar).as_bool() {
                    hide_taskbar(taskbar);
                }
            }
        } else if native.hidden || native.original_autohide.is_some() {
            drop(native);
            restore_native_taskbar();
        }
    }
}

/// Explorer acaba de enseñar esta ventana: si es una de sus barras y tiene que estar escondida, fuera
/// ya, sin esperar al próximo repaso.
pub(super) unsafe fn hide_shown_taskbar(hwnd: HWND) -> bool {
    let class = class_of(hwnd);
    let primary = class == "Shell_TrayWnd";
    if !primary && class != "Shell_SecondaryTrayWnd" {
        return false;
    }
    let hide = {
        let native = NATIVE.lock();
        native.hidden && !(native.peeking && primary)
    };
    if hide {
        hide_taskbar(hwnd);
    }
    hide
}

/// Se espera a que Explorer lo haga: recolocando los monitores atiende antes lo que se le envía que
/// lo que se le deja en la cola (medido: la mitad de tiempo a la vista). Colgado, no se le espera.
unsafe fn hide_taskbar(hwnd: HWND) {
    let _ = if IsHungAppWindow(hwnd).as_bool() { ShowWindowAsync(hwnd, SW_HIDE) } else { ShowWindow(hwnd, SW_HIDE) };
}

/// Devuelve la barra de Windows a como estaba.
pub fn restore_native_taskbar() {
    unsafe {
        let mut native = NATIVE.lock();
        // Sin Explorer (como shell) no hay a quién devolvérsela, y lo apuntado se queda: él guardó el modo
        // «ocultar automáticamente» al cerrarse, y sin el apunte pasaría por ser el que tenía el usuario.
        if explorer_has_taskbar() {
            if let Some(original) = native.original_autohide.or_else(saved_autohide) {
                set_taskbar_autohide(original);
            }
            for taskbar in native_taskbars() {
                let _ = ShowWindow(taskbar, SW_SHOWNOACTIVATE);
            }
            // La bandeja propia manda la de Explorer al fondo de la pila; de fábrica va siempre encima.
            tray::restore_explorer_tray_order();
            let _ = std::fs::remove_file(taskbar_state_file());
        }
        native.original_autohide = None;
        native.hidden = false;
        native.peeking = false;
    }
}

/// La salida de emergencia (`--restore`): si no se sabe cómo estaba, siempre a la vista.
pub fn reset_native_taskbar() {
    if saved_autohide().is_none() {
        unsafe { set_taskbar_autohide(false) };
    }
    restore_native_taskbar();
}

/// Explorer vuelve y LightDesktop no se queda encima: si al cerrarse guardó el modo que le pusimos, se
/// le quita. Recién abierto aún no hace caso, así que se insiste hasta que se mantiene.
pub fn restore_taskbar_when_back(limit: Duration, taken: impl Fn() -> bool) {
    let Some(original) = saved_autohide() else { return };
    let started = Instant::now();
    let mut held = 0;
    while held < 8 && started.elapsed() < limit && !taken() {
        std::thread::sleep(Duration::from_millis(250));
        unsafe {
            if !explorer_has_taskbar() {
                continue;
            }
            if taskbar_autohide() == original {
                held += 1;
            } else {
                held = 0;
                set_taskbar_autohide(original);
            }
        }
    }
    if held == 8 {
        let _ = std::fs::remove_file(taskbar_state_file());
    }
}

/// Como shell, LightDesktop pone una ventana de la misma clase que la barra de Explorer: esa no cuenta.
unsafe fn explorer_has_taskbar() -> bool {
    let own = std::env::current_exe().ok().and_then(|exe| exe.file_name().map(|name| name.to_ascii_lowercase()));
    foreign_windows_of_class(w!("Shell_TrayWnd")).into_iter().any(|taskbar| {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid_of(taskbar)) else { return true };
        let image = others::image_of(process);
        let _ = CloseHandle(process);
        Path::new(&image).file_name().map(|name| name.to_ascii_lowercase()) != own
    })
}

/// Muestra un momento la barra de Windows con el foco en la bandeja (iconos de segundo plano).
pub fn peek_native_taskbar(show: bool) {
    unsafe {
        {
            let mut native = NATIVE.lock();
            native.peeking = show;
        }
        let Some(tray) = tray_window() else { return };
        if show {
            let _ = ShowWindow(tray, SW_SHOWNOACTIVATE);
            send_win_combo('B');
        } else if NATIVE.lock().hidden {
            let _ = ShowWindow(tray, SW_HIDE);
        }
    }
}

/// Lo que mide de alto la barra de Windows de ese monitor, esté donde esté.
pub(super) unsafe fn native_height(bounds: &RECT) -> i32 {
    let rects = native_taskbars().into_iter().map(|taskbar| window_rect(taskbar));
    let here = rects.filter(|r| r.right - r.left > r.bottom - r.top && r.left < bounds.right && r.right > bounds.left);
    here.map(|r| r.bottom - r.top).max().unwrap_or(0)
}

/// Cuando Explorer pierde así el modo, lo cuenta con un mensaje («ya hay una barra oculta en ese lado
/// de la pantalla»). Quien usa LightDesktop no ha ocultado nada: se le contesta por él. Solo a ese: un
/// aviso de un botón, sin nada que rellenar, que es de la barra de Windows.
pub(super) unsafe fn dismiss_autohide_notice() {
    let taskbars = native_taskbars();
    for notice in foreign_windows_of_class(w!("#32770")) {
        if !IsWindowVisible(notice).as_bool() || !GetWindow(notice, GW_OWNER).is_ok_and(|owner| taskbars.contains(&owner)) {
            continue;
        }
        let Some(modern) = plain_notice(notice) else { continue };
        let _ = PostMessageW(Some(notice), WM_CLOSE, WPARAM(0), LPARAM(0));
        if modern {
            // Los cuadros modernos solo atienden a su botón: TDM_CLICK_BUTTON con IDOK.
            let _ = PostMessageW(Some(notice), WM_USER + 102, WPARAM(1), LPARAM(0));
        }
    }
}

/// ¿Es un mensaje con texto y un solo botón a la vista? «Ejecutar» y los demás cuadros de Explorer
/// tienen más cosas. `Some(true)` si es de los modernos (`TaskDialog`).
unsafe fn plain_notice(hwnd: HWND) -> Option<bool> {
    unsafe extern "system" fn look(child: HWND, seen: LPARAM) -> BOOL {
        let seen = &mut *(seen.0 as *mut (u32, bool, bool));
        match class_of(child).as_str() {
            "Button" => seen.0 += IsWindowVisible(child).as_bool() as u32,
            "DirectUIHWND" => seen.1 = true,
            "Static" | "CtrlNotifySink" | "ScrollBar" => {}
            _ => seen.2 |= IsWindowVisible(child).as_bool(),
        }
        true.into()
    }
    let mut seen = (0, false, false);
    let _ = EnumChildWindows(Some(hwnd), Some(look), LPARAM(&mut seen as *mut _ as isize));
    (seen.0 == 1 && !seen.2).then_some(seen.1)
}
