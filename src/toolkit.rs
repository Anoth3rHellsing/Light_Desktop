//! Another's Toolbox (Emi Toolkit) dentro de LightDesktop.
//!
//! El Toolkit es una aplicación de PowerShell que trabaja como administrador, y eso manda en
//! cómo se guarda: si su carpeta la pudiera escribir el usuario, cualquier programa podría
//! cambiar el código que luego corre con permisos de administrador. Por eso:
//!
//! - Va incrustado en el ejecutable y se escribe en `Program Files\LightDesktop\Toolkit`, donde
//!   solo escriben los administradores.
//! - LightDesktop nunca se eleva a sí mismo para seguir en marcha. Si la copia está al día abre
//!   directamente el Toolkit pidiendo permiso; si falta o es de otra versión, el permiso se pide
//!   para `LightDesktop.exe --toolkit`, que la escribe, la abre y termina. Siempre un solo aviso.

use crate::platform;
use std::path::{Path, PathBuf};

pub const NAME: &str = "Another's Toolbox";
/// La de `toolkit/EmiToolkit.ps1` (hay una prueba que lo comprueba).
pub const VERSION: &str = "0.4.0";
const MAIN: &str = "EmiToolkit.ps1";

macro_rules! bundle {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../toolkit/", $name)) as &[u8])),*]
    };
}

const FILES: &[(&str, &[u8])] = bundle![
    "EmiToolkit.ps1",
    "LightDesktop.ps1",
    "LEEME.md",
    "CREDITOS.md",
    "changelog.txt",
    "Modules/EmiApps.psm1",
    "Modules/EmiCore.psm1",
    "Modules/EmiDebloat.psm1",
    "Modules/EmiDisk.psm1",
    "Modules/EmiFirewall.psm1",
    "Modules/EmiHealth.psm1",
    "Modules/EmiPrivRecs.psm1",
    "Modules/EmiPrivacy.psm1",
    "Modules/EmiProcess.psm1",
    "Modules/EmiStartup.psm1",
    "Modules/EmiSystem.psm1",
    "Modules/EmiTweaks.psm1",
    "Modules/EmiVault.psm1",
    "Modules/EmiVortex.psm1",
    "UI/MainWindow.xaml",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Missing,
    /// Hay una copia, pero no es la que lleva este ejecutable.
    Outdated,
    Ready,
}

impl Status {
    pub fn id(self) -> &'static str {
        match self {
            Status::Missing => "missing",
            Status::Outdated => "outdated",
            Status::Ready => "ready",
        }
    }
}

pub fn status() -> Status {
    platform::toolkit_dir().map_or(Status::Missing, |dir| status_in(&dir))
}

fn status_in(dir: &Path) -> Status {
    if !dir.join(MAIN).is_file() {
        return Status::Missing;
    }
    let same = |(name, bytes): &(&str, &[u8])| std::fs::read(dir.join(name)).is_ok_and(|found| found == *bytes);
    if FILES.iter().all(same) {
        Status::Ready
    } else {
        Status::Outdated
    }
}

/// Escribe la copia en Program Files. Necesita ser administrador.
pub fn install() -> Result<PathBuf, String> {
    let dir = platform::toolkit_dir().ok_or("no se encuentra Program Files")?;
    if !platform::is_elevated() {
        return Err("hacen falta permisos de administrador".into());
    }
    if status_in(&dir) != Status::Ready {
        write_to(&dir)?;
    }
    Ok(dir)
}

/// Los mismos archivos donde se puedan leer sin permisos, para lo que no cambia nada. Lo que
/// corre como administrador no sale nunca de aquí: siempre es la copia de Program Files.
pub fn readable_copy() -> Result<PathBuf, String> {
    if let Some(dir) = platform::toolkit_dir().filter(|dir| status_in(dir) == Status::Ready) {
        return Ok(dir);
    }
    let dir = crate::config::data_dir().join("toolkit-lectura");
    for (name, bytes) in FILES {
        let file = dir.join(name);
        if std::fs::read(&file).is_ok_and(|found| found == *bytes) {
            continue;
        }
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("no se pudo crear {}: {e}", parent.display()))?;
        }
        std::fs::write(&file, bytes).map_err(|e| format!("no se pudo escribir {name}: {e}"))?;
    }
    Ok(dir)
}

/// Primero entera en una carpeta vecina y luego se cambia por la anterior, para no dejar nunca
/// una mezcla de dos versiones.
fn write_to(dir: &Path) -> Result<(), String> {
    let fresh = dir.with_extension("nuevo");
    remove_dir(&fresh)?;
    if let Some(parent) = fresh.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("no se pudo crear {}: {e}", parent.display()))?;
    }
    platform::create_admin_dir(&fresh)?;
    for (name, bytes) in FILES {
        let file = fresh.join(name);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("no se pudo crear {}: {e}", parent.display()))?;
        }
        std::fs::write(&file, bytes).map_err(|e| format!("no se pudo escribir {name}: {e}"))?;
    }
    platform::own_by_admins(&fresh)?;
    remove_dir(dir)?;
    std::fs::rename(&fresh, dir).map_err(|e| format!("no se pudo dejar la copia en su sitio: {e}"))
}

fn remove_dir(dir: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("no se pudo quitar {}: {e}", dir.display())),
        _ => Ok(()),
    }
}

/// Quita la copia de Program Files. El historial para deshacer, que el Toolkit guarda en
/// `ProgramData\EmiToolkit`, no se toca: sin él no se podría volver atrás.
pub fn remove() -> Result<(), String> {
    let dir = platform::toolkit_dir().ok_or("no se encuentra Program Files")?;
    if dir.exists() && !platform::is_elevated() {
        return Err("hacen falta permisos de administrador".into());
    }
    remove_dir(&dir)
}

/// Abre el Toolkit. Bloquea mientras Windows pide permiso: se llama desde un hilo aparte.
pub fn open() -> Result<(), String> {
    let elevated = platform::is_elevated();
    if elevated {
        install()?;
    }
    if status() == Status::Ready {
        let dir = platform::toolkit_dir().ok_or("no se encuentra Program Files")?;
        platform::run_powershell_admin(&dir.join(MAIN))
    } else if elevated {
        Err("la copia de Program Files no coincide con la que se acaba de escribir".into())
    } else {
        let exe = crate::update::exe_path().ok_or("no se sabe dónde está el programa")?;
        platform::run_admin(&exe, "--toolkit", true)
    }
}

pub fn status_json() -> serde_json::Value {
    serde_json::json!({
        "name": NAME,
        "version": VERSION,
        "status": status().id(),
        "folder": platform::toolkit_dir().map(|d| d.to_string_lossy().to_string()),
        "files": FILES.len(),
        "bytes": FILES.iter().map(|(_, b)| b.len()).sum::<usize>(),
        "elevated": platform::is_elevated(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(name: &str) -> String {
        let (_, bytes) = FILES.iter().find(|(n, _)| *n == name).expect("falta en el paquete");
        String::from_utf8_lossy(bytes).into_owned()
    }

    #[test]
    fn the_bundle_has_everything_the_script_loads() {
        let main = text(MAIN);
        assert!(main.contains(&format!("$script:AppVersion = '{VERSION}'")), "VERSION no es la del script");
        let list = main.split("$ModuleNames = @(").nth(1).and_then(|s| s.split(')').next()).expect("lista de módulos");
        let modules: Vec<&str> = list.split(',').map(|m| m.trim().trim_matches('\'')).collect();
        assert!(modules.len() > 10);
        for module in modules {
            assert!(FILES.iter().any(|(n, _)| *n == format!("Modules/{module}.psm1")), "falta {module}");
        }
        assert!(text("UI/MainWindow.xaml").contains("<Window"));
    }

    #[test]
    fn the_engine_only_uses_what_the_toolkit_has() {
        // El motor llama a los módulos por su nombre: si una versión nueva los cambia, que se note aquí.
        let engine = text("LightDesktop.ps1");
        let modules: String = FILES.iter().filter(|(n, _)| n.ends_with(".psm1")).map(|(n, _)| text(n)).collect();
        let mut names: Vec<&str> = engine.split(|c: char| !c.is_alphanumeric() && c != '-').filter(|w| w.contains("-Emi")).collect();
        names.sort();
        names.dedup();
        assert!(names.len() > 25, "{names:?}");
        for name in names {
            assert!(modules.contains(&format!("function {name} ")), "falta {name}");
        }
        // Windows PowerShell lee como ANSI lo que no lleva marca de UTF-8.
        assert!(engine.starts_with('\u{feff}'));
    }

    #[test]
    fn home_is_not_left_empty_by_the_hashtable_bug() {
        assert!(!text(MAIN).contains("$data = $data.BaseObject"));
    }

    #[test]
    fn a_copy_is_ready_only_when_every_byte_matches() {
        let dir = std::env::temp_dir().join(format!("ld-toolkit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(status_in(&dir), Status::Missing);
        write_to(&dir).unwrap();
        assert_eq!(status_in(&dir), Status::Ready);
        std::fs::write(dir.join("Modules/EmiCore.psm1"), "otra cosa").unwrap();
        std::fs::write(dir.join("Modules/sobra.psm1"), "de otra versión").unwrap();
        assert_eq!(status_in(&dir), Status::Outdated);
        write_to(&dir).unwrap();
        assert_eq!(status_in(&dir), Status::Ready);
        assert!(!dir.join("Modules/sobra.psm1").exists());
        assert!(!dir.with_extension("nuevo").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
