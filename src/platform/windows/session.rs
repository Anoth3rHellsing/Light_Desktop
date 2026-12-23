//! El principio y el final de la sesión: cerrar Explorer para ocupar su sitio y guardar lo
//! pendiente cuando Windows se apaga.

use super::*;
use std::sync::OnceLock;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::IOleCommandTarget;

static ON_END: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Avisa de que la sesión se acaba de verdad (cerrar sesión, reiniciar, apagar). Windows lo
/// manda a las ventanas principales y mata el proceso en cuanto contestan: por eso va en una
/// ventana invisible con su propio hilo, que atiende aunque la interfaz esté ocupada dibujando.
pub fn watch_session_end(on_end: impl Fn() + Send + Sync + 'static) {
    if ON_END.set(Box::new(on_end)).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("ld-session".into()).stack_size(256 * 1024).spawn(|| unsafe {
        if crate::platform::is_shell() {
            // Como Explorer: el escritorio se cierra el último. Si un programa cancela el apagado
            // (un documento sin guardar), el shell sigue ahí.
            let _ = SetProcessShutdownParameters(0x100, 0);
        }
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSW { lpfnWndProc: Some(session_proc), hInstance: HINSTANCE(module.0), lpszClassName: w!("LightDesktop.Sesion"), ..Default::default() };
        RegisterClassW(&class);
        // Ni de mensajes ni hija de nadie: a esas no les llega el aviso.
        if CreateWindowExW(WS_EX_TOOLWINDOW, class.lpszClassName, w!("LightDesktop Sesion"), WS_POPUP, 0, 0, 0, 0, None, None, Some(class.hInstance), None).is_err() {
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    });
}

unsafe extern "system" fn session_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        // Nunca se retrasa un apagado: se contesta que sí en el acto y se guarda después, cuando
        // ya es seguro que nadie lo ha cancelado.
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                if let Some(on_end) = ON_END.get() {
                    on_end();
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

/// Los servicios de bandeja de Windows (quitar hardware con seguridad, Bluetooth, pantallas…). No
/// son programas aparte: son un componente que arranca Explorer dentro de él, y sin él no los
/// arranca nadie. Van en su propio hilo; el volumen, la red y la batería que traen se callan
/// (`tray_icons`), porque la barra ya los tiene.
pub(super) fn start_tray_services() {
    const SYS_TRAY: windows::core::GUID = windows::core::GUID::from_u128(0x35CEC8A3_2BE6_11D2_8773_92E220524153);
    const SHELL_SERVICE: windows::core::GUID = windows::core::GUID::from_u128(0x000214D2_0000_0000_C000_000000000046);
    const START: u32 = 2;
    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("ld-systray".into()).spawn(|| unsafe {
        com_init();
        let services: windows::core::Result<IOleCommandTarget> = CoCreateInstance(&SYS_TRAY, None, CLSCTX_INPROC_SERVER);
        let started = services.and_then(|s| s.Exec(&SHELL_SERVICE, START, 0, std::ptr::null(), std::ptr::null_mut()).map(|_| s));
        let _keep = match started {
            Ok(services) => services,
            Err(err) => return crate::shell::log(&format!("servicios de bandeja: no arrancan ({err})")),
        };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

/// La orden «Salir del Explorador» del propio Explorer (Ctrl+Mayús+clic derecho en su barra).
const WM_EXIT_EXPLORER: u32 = WM_USER + 436;

/// Pide a Explorer que se cierre él mismo y espera a que la sesión se quede sin shell. Así
/// termina por las buenas y Windows no lo vuelve a levantar. No lo mata: si no quiere, falso.
pub fn close_explorer(timeout: Duration) -> bool {
    unsafe {
        let Some(taskbar) = tray_window() else { return !super::shell_window_exists() };
        if PostMessageW(Some(taskbar), WM_EXIT_EXPLORER, WPARAM(0), LPARAM(0)).is_err() {
            return false;
        }
        let started = Instant::now();
        while started.elapsed() < timeout {
            std::thread::sleep(Duration::from_millis(200));
            if tray_window().is_none() && !super::shell_window_exists() {
                return true;
            }
        }
        false
    }
}
