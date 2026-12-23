//! Lo que queda apuntado en Windows: instalarse, arrancar con la sesión y ser el shell del usuario.

use super::*;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn installed_exe() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    Some(PathBuf::from(local).join("Programs").join("LightDesktop").join("LightDesktop.exe"))
}

fn start_menu_shortcut() -> Option<PathBuf> {
    unsafe { known_folder(&FOLDERID_Programs).map(|p| p.join("LightDesktop.lnk")) }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(RUN_KEY).map_err(|e| e.to_string())?;
    if enabled {
        // Preferimos la copia instalada; si no existe, el ejecutable actual.
        let exe = installed_exe()
            .filter(|p| p.exists())
            .or_else(|| std::env::current_exe().ok())
            .ok_or("no se pudo localizar el ejecutable")?;
        key.set_value("LightDesktop", &format!("\"{}\"", exe.display())).map_err(|e| e.to_string())
    } else {
        match key.delete_value("LightDesktop") {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Copia el ejecutable a %LOCALAPPDATA%\Programs\LightDesktop y crea el acceso del menú Inicio.
pub fn install_self() -> Result<String, String> {
    let target = installed_exe().ok_or("no existe LOCALAPPDATA")?;
    let current = std::env::current_exe().map_err(|e| e.to_string())?;
    if current != target {
        crate::update::put(&current, &target).map_err(|e| format!("no se pudo copiar el ejecutable: {e}"))?;
    }

    com_init();
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        link.SetPath(&HSTRING::from(target.to_string_lossy().as_ref())).map_err(|e| e.to_string())?;
        link.SetDescription(w!("LightDesktop: barra, fondo dinámico y lanzador")).map_err(|e| e.to_string())?;
        if let Some(shortcut) = start_menu_shortcut() {
            let file: IPersistFile = link.cast().map_err(|e| e.to_string())?;
            let wide_path = wide(&shortcut.to_string_lossy());
            file.Save(PCWSTR(wide_path.as_ptr()), true).map_err(|e| e.to_string())?;
        }
    }
    Ok(target.to_string_lossy().to_string())
}

/// Quita el arranque automático, el modo shell y el acceso directo (el ejecutable en uso no se puede
/// borrar). El shell, lo primero: apuntar a un programa borrado deja la sesión sin escritorio.
pub fn uninstall_self() -> Result<(), String> {
    shell_uninstall()?;
    set_autostart(false)?;
    if let Some(shortcut) = start_menu_shortcut() {
        let _ = std::fs::remove_file(shortcut);
    }
    restore_native_taskbar();
    Ok(())
}

const WINLOGON_KEY: &str = "Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon";

/// Donde se guarda el shell que tuviera el usuario antes de instalar el nuestro (si no era Explorer).
fn previous_shell_file() -> PathBuf {
    data_dir().join("shell-previous")
}

/// El shell apuntado para este usuario, si lo hay (sin valor, Windows usa el de la máquina).
pub fn shell_command() -> Option<String> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let command: String = hkcu.open_subkey(WINLOGON_KEY).ok()?.get_value("Shell").ok()?;
    Some(command).filter(|c| !c.trim().is_empty())
}

/// Apunta LightDesktop como shell de este usuario (solo de este; no pide administrador).
/// Surte efecto en el siguiente inicio de sesión. Devuelve la orden apuntada.
pub fn shell_install() -> Result<String, String> {
    let exe = install_self()?;
    let command = format!("\"{exe}\" --shell");
    if let Some(previous) = shell_command().filter(|c| !crate::shell::is_ours(c)) {
        let _ = std::fs::create_dir_all(data_dir());
        std::fs::write(previous_shell_file(), previous).map_err(|e| format!("no se pudo guardar el shell anterior: {e}"))?;
    }
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(WINLOGON_KEY).map_err(|e| e.to_string())?;
    key.set_value("Shell", &command).map_err(|e| e.to_string())?;
    Ok(command)
}

/// Deja de ser el shell del usuario: vuelve el que hubiera antes o, lo normal, Explorer.
/// Devuelve false si el shell apuntado no era LightDesktop (y entonces no toca nada).
pub fn shell_uninstall() -> Result<bool, String> {
    if !shell_command().as_deref().map_or(false, crate::shell::is_ours) {
        return Ok(false);
    }
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(WINLOGON_KEY).map_err(|e| e.to_string())?;
    match std::fs::read_to_string(previous_shell_file()).ok().filter(|p| !p.trim().is_empty()) {
        Some(previous) => key.set_value("Shell", &previous.trim().to_string()).map_err(|e| e.to_string())?,
        None => key.delete_value("Shell").map_err(|e| e.to_string())?,
    }
    let _ = std::fs::remove_file(previous_shell_file());
    Ok(true)
}
