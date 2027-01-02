//! Variante Win32. No arranca eframe, wgpu, MCP ni los monitores de widgets.
use crate::{platform, shell};

extern "C" {
    fn lite_main(mode: i32) -> i32;
}

pub fn selected(command: Option<&str>) -> bool {
    command.is_some_and(|cmd| shell::is_ours(cmd) && cmd.ends_with(" --shell --ultra-low-end"))
}

pub fn preview() -> i32 {
    unsafe { lite_main(0) }
}

#[no_mangle]
extern "C" fn lite_ready() -> u32 {
    let claimed = platform::claim_shell_window();
    shell::log(&format!(
        "LiteDesk listo, ventana de shell registrada: {claimed}"
    ));
    platform::signal_shell_ready();
    let _ = std::thread::Builder::new()
        .name("lite-startup".into())
        .spawn(|| {
            let config = crate::config::Config::load();
            if config.shell.startup_apps {
                crate::workers::startup_runner(std::sync::Arc::new(crate::state::Shared::new(
                    config, false,
                )));
            }
        });
    if crate::update::exe_path().is_some_and(|exe| crate::trial::counting(&exe)) {
        crate::trial::settled().as_millis() as u32
    } else {
        0
    }
}

// El temporizador solo se dispara si el escritorio sigue respondiendo.
#[no_mangle]
extern "C" fn lite_confirm_update() {
    if let Some(exe) = crate::update::exe_path() {
        crate::trial::confirm(&exe);
    }
}

#[no_mangle]
extern "C" fn lite_restore() -> i32 {
    platform::shell_uninstall().is_ok() as i32
}

#[no_mangle]
extern "C" fn lite_emergency() {
    shell::exit_now()
}

pub fn run() -> ! {
    if unsafe { lite_main(1) } == 0 {
        if let Some(exe) = crate::update::exe_path() {
            crate::trial::closed_well(&exe);
        }
        if !platform::session_ending() {
            shell::request_exit_to_explorer();
        }
    }
    shell::on_exit();
    std::process::exit(shell::EXIT_CODE)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_litedesk_shell() {
        assert!(selected(Some(
            r#""C:\Program Files\LightDesktop.exe" --shell --ultra-low-end"#
        )));
        assert!(!selected(Some("LightDesktop.exe --shell")));
        assert!(!selected(Some("LightDesktop.exe --litedesk-preview")));
        assert!(!selected(Some("other.exe --shell --ultra-low-end")));
        assert!(!selected(None));
    }
}

pub fn confirm() -> bool {
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        MessageBoxW(None,
            w!("¿Usar LiteDesk en lugar de Explorer al iniciar sesión con esta cuenta?\n\nSe instalará esta versión de LightDesktop en tu carpeta de programas. El cambio no cierra tu sesión actual.\n\nPara deshacerlo, pulsa la X de LiteDesk y elige Sí. En caso de fallo, pulsa Ctrl+Mayús+Esc y ejecuta explorer.exe desde el Administrador de tareas."),
            w!("Ultra Low end · Experimental"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND) == IDYES
    }
}
