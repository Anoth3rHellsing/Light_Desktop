//! Lo que queda apuntado en Windows: instalarse, arrancar con la sesión y ser el shell del usuario.

use super::*;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// Lo que sale en Ajustes › Aplicaciones instaladas.
const LISTED_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\LightDesktop";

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
    list_as_installed();
    Ok(target.to_string_lossy().to_string())
}

/// Que se pueda quitar desde Windows, como cualquier programa, y con su versión al día.
pub fn list_as_installed() {
    let Some(exe) = installed_exe().filter(|exe| exe.is_file()) else { return };
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let Ok((key, _)) = hkcu.create_subkey(LISTED_KEY) else { return };
    let path = exe.display();
    let folder = exe.parent().map(|dir| dir.display().to_string()).unwrap_or_default();
    let texts = [
        ("DisplayName", "LightDesktop".to_string()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_string()),
        ("DisplayIcon", format!("{path},0")),
        ("Publisher", "LightDesktop".to_string()),
        ("InstallLocation", folder),
        ("UninstallString", format!("\"{path}\" --uninstall")),
    ];
    for (name, text) in &texts {
        let _ = key.set_value(name, text);
    }
    for name in ["NoModify", "NoRepair"] {
        let _ = key.set_value(name, &1u32);
    }
    let size = std::fs::metadata(&exe).map_or(0, |meta| (meta.len() / 1024) as u32);
    let _ = key.set_value("EstimatedSize", &size);
}

/// ¿Es este el programa instalado, y no uno abierto desde Descargas?
pub fn is_installed_copy(exe: &Path) -> bool {
    installed_exe().is_some_and(|there| there.to_string_lossy().eq_ignore_ascii_case(&exe.to_string_lossy()))
}

/// Un programa en marcha no se puede borrar, pero sí mover: lo que esté en uso acaba en la carpeta
/// temporal, que Windows vacía. La carpeta se quita solo si no queda nada de otro.
fn remove_files() {
    let Some(exe) = installed_exe() else { return };
    let Some(folder) = exe.parent() else { return };
    let temp = std::env::temp_dir();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.to_lowercase().starts_with("lightdesktop.exe") || std::fs::remove_file(entry.path()).is_ok() {
            continue;
        }
        let _ = std::fs::rename(entry.path(), temp.join(format!("{name}.{}.tmp", std::process::id())));
    }
    let _ = std::fs::remove_dir(folder);
}

/// Quita el modo shell, el arranque automático, el acceso directo, el programa y su sitio en la lista
/// de Windows. El shell, lo primero: apuntar a un programa borrado deja la sesión sin escritorio.
/// Los ajustes se quedan.
pub fn uninstall_self() -> Result<(), String> {
    shell_uninstall()?;
    set_autostart(false)?;
    if let Some(shortcut) = start_menu_shortcut() {
        let _ = std::fs::remove_file(shortcut);
    }
    remove_files();
    match winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).delete_subkey_all(LISTED_KEY) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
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
    install_shell_variant(false)
}

pub fn install_shell_variant(ultra: bool) -> Result<String, String> {
    let exe = install_self()?;
    let mut command = format!("\"{exe}\" --shell");
    if ultra {
        command.push_str(" --ultra-low-end");
    }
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
