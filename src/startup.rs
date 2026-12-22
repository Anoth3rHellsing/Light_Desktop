//! Programas de inicio cuando LightDesktop es el shell.
//!
//! Al iniciar sesión, Explorer lanza todo lo que está apuntado para arrancar con Windows. Si el
//! shell es otro, nadie lo hace. Aquí está lo que no depende del sistema: qué entradas se lanzan,
//! cuáles se saltan y cómo se parte cada orden. Leer el registro y lanzar es cosa de `platform`.

use serde_json::{json, Value};

/// De dónde sale una entrada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Clave `Run`.
    Run,
    /// Clave `RunOnce`: se lanza una vez y se borra.
    RunOnce,
    /// Clave `Policies\Explorer\Run`.
    Policy,
    /// Carpeta Inicio del menú Inicio.
    Folder,
}

impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Origin::Run => "Run",
            Origin::RunOnce => "RunOnce",
            Origin::Policy => "Directiva",
            Origin::Folder => "Carpeta Inicio",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Nombre del valor del registro o del fichero.
    pub name: String,
    /// La orden tal como está apuntada, o la ruta del fichero de la carpeta Inicio.
    pub command: String,
    pub origin: Origin,
    /// De la máquina (HKLM o carpeta de todos los usuarios) en vez del usuario.
    pub machine: bool,
    /// Variante de 32 bits del registro (`Wow6432Node`).
    pub wow64: bool,
    /// Desactivada por el usuario en el Administrador de tareas.
    pub disabled: bool,
}

/// El Administrador de tareas guarda en `StartupApproved` un bloque binario por entrada: si el
/// primer byte es impar, está desactivada.
pub fn is_disabled(approved: &[u8]) -> bool {
    approved.first().map_or(false, |first| first % 2 == 1)
}

/// Sustituye `%NOMBRE%` por su valor. Lo que no existe se deja como está, igual que Windows.
pub fn expand_env(text: &str, var: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                match var(name) {
                    Some(value) => out.push_str(&value),
                    None => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Parte una orden del registro en programa y argumentos.
///
/// Las hay entre comillas, sin comillas con espacios en la ruta (`C:\Program Files\X\x.exe /bg`)
/// y con programas del sistema sin ruta (`rundll32 algo.dll,Entrada`).
pub fn split_command(command: &str) -> (String, String) {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        return match rest.find('"') {
            Some(end) => (rest[..end].to_string(), rest[end + 1..].trim().to_string()),
            None => (rest.to_string(), String::new()),
        };
    }
    // Sin comillas: el programa llega hasta la primera extensión ejecutable seguida de un espacio.
    let lower = command.to_ascii_lowercase();
    let mut cut: Option<usize> = None;
    for ext in [".exe", ".cmd", ".bat", ".com"] {
        let mut from = 0;
        while let Some(found) = lower[from..].find(ext) {
            let end = from + found + ext.len();
            let boundary = lower[end..].chars().next().map_or(true, char::is_whitespace);
            if boundary {
                cut = Some(cut.map_or(end, |c: usize| c.min(end)));
                break;
            }
            from = end;
        }
    }
    let cut = cut.or_else(|| command.find(char::is_whitespace)).unwrap_or(command.len());
    (command[..cut].to_string(), command[cut..].trim().to_string())
}

/// ¿La orden arranca el propio LightDesktop? Se mira el programa, no la ruta entera: una app
/// instalada dentro de una carpeta llamada "LightDesktop" no es LightDesktop.
fn launches_us(command: &str) -> bool {
    let (program, _) = split_command(command);
    let file = program.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase();
    file == "lightdesktop.exe" || file == "lightdesktop"
}

/// Lo que se va a lanzar, en orden: fuera las desactivadas, la propia de LightDesktop (ya está en
/// marcha: es el shell) y las repetidas.
pub fn plan(entries: &[Entry]) -> Vec<Entry> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for entry in entries {
        if entry.disabled || launches_us(&entry.command) || entry.command.trim().is_empty() {
            continue;
        }
        let key = entry.command.trim().to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(entry.clone());
    }
    out
}

/// Por qué no se lanzan los programas de inicio, si no se lanzan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Run,
    /// Esta instancia no es el shell: de eso se encarga Explorer.
    NotShell,
    /// Desactivado en Ajustes.
    Disabled,
    /// Ya se lanzaron en esta sesión (por Explorer o por un arranque anterior de LightDesktop).
    AlreadyRun,
}

/// `already_run`: quién los lanzó ya en esta sesión. `forced` es solo para pruebas.
pub fn verdict(is_shell: bool, enabled: bool, already_run: Option<&str>, forced: bool) -> Verdict {
    if !is_shell {
        Verdict::NotShell
    } else if !enabled {
        Verdict::Disabled
    } else if already_run.is_some() && !forced {
        Verdict::AlreadyRun
    } else {
        Verdict::Run
    }
}

/// Un programa de inicio ya lanzado (o que no se pudo lanzar).
#[derive(Clone, Debug)]
pub struct Launched {
    pub name: String,
    pub command: String,
    pub ok: bool,
}

/// Lo que pasó con los programas de inicio en este arranque, para Ajustes y `/api/state`.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// `None` hasta que se decide.
    pub verdict: Option<Verdict>,
    /// Quién los había lanzado ya, si es el caso.
    pub already_run_by: Option<String>,
    pub launched: Vec<Launched>,
    /// Cuántas quedan por lanzar.
    pub pending: usize,
    /// Cuántas están desactivadas en el Administrador de tareas.
    pub disabled: usize,
}

impl Report {
    pub fn summary(&self) -> String {
        match self.verdict {
            None => "Pendiente".into(),
            Some(Verdict::NotShell) => "Los lanza Explorer".into(),
            Some(Verdict::Disabled) => "Desactivado".into(),
            Some(Verdict::AlreadyRun) => match self.already_run_by.as_deref() {
                Some("explorer") => "Ya los lanzó Explorer en esta sesión".into(),
                _ => "Ya se lanzaron en esta sesión".into(),
            },
            Some(Verdict::Run) => {
                let failed = self.launched.iter().filter(|l| !l.ok).count();
                let mut text = format!("{} lanzados", self.launched.len() - failed);
                if self.pending > 0 {
                    text.push_str(&format!(", {} en cola", self.pending));
                }
                if failed > 0 {
                    text.push_str(&format!(", {failed} con error"));
                }
                if self.disabled > 0 {
                    text.push_str(&format!(", {} desactivados", self.disabled));
                }
                text
            }
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "state": match self.verdict {
                None => "pending",
                Some(Verdict::Run) => "run",
                Some(Verdict::NotShell) => "not_shell",
                Some(Verdict::Disabled) => "disabled",
                Some(Verdict::AlreadyRun) => "already_run",
            },
            "already_run_by": self.already_run_by,
            "pending": self.pending,
            "disabled": self.disabled,
            "launched": self.launched.iter().map(|l| json!({ "name": l.name, "command": l.command, "ok": l.ok })).collect::<Vec<_>>(),
        })
    }
}

/// `--startup-list`: lo que hay apuntado y lo que se lanzaría, sin lanzar nada.
pub fn list_json() -> Value {
    let entries = crate::platform::startup_entries();
    let planned = plan(&entries);
    json!({
        "already_run_by": crate::platform::startup_already_run(),
        "would_launch": planned.len(),
        "entries": entries.iter().map(|e| {
            let (file, args) = if e.origin == Origin::Folder { (e.command.clone(), String::new()) } else { split_command(&e.command) };
            json!({
                "name": e.name,
                "command": e.command,
                "file": file,
                "args": args,
                "origin": e.origin.label(),
                "machine": e.machine,
                "wow64": e.wow64,
                "disabled": e.disabled,
                "would_launch": planned.contains(e),
            })
        }).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, command: &str) -> Entry {
        Entry { name: name.into(), command: command.into(), origin: Origin::Run, machine: false, wow64: false, disabled: false }
    }

    #[test]
    fn splits_the_commands_windows_really_has() {
        let split = |c: &str| {
            let (file, args) = split_command(c);
            (file, args)
        };
        assert_eq!(split(r#""C:\Program Files\Discord\Update.exe" --processStart Discord.exe"#), (r"C:\Program Files\Discord\Update.exe".into(), "--processStart Discord.exe".into()));
        assert_eq!(split(r"C:\Program Files\Steam\steam.exe -silent"), (r"C:\Program Files\Steam\steam.exe".into(), "-silent".into()));
        assert_eq!(split(r"C:\Windows\system32\SecurityHealthSystray.exe"), (r"C:\Windows\system32\SecurityHealthSystray.exe".into(), String::new()));
        assert_eq!(split("rundll32 shell32.dll,Control_RunDLL"), ("rundll32".into(), "shell32.dll,Control_RunDLL".into()));
        assert_eq!(split(r"%windir%\system32\cmd.EXE /c echo hola"), (r"%windir%\system32\cmd.EXE".into(), "/c echo hola".into()));
        // Un ".exe" en mitad de un nombre no corta: "a.exe.config" no es el programa.
        assert_eq!(split(r"C:\x\tool.exe.old\run.cmd /q"), (r"C:\x\tool.exe.old\run.cmd".into(), "/q".into()));
        assert_eq!(split(r#""C:\sin cerrar\x.exe"#), (r"C:\sin cerrar\x.exe".into(), String::new()));
        assert_eq!(split("   "), (String::new(), String::new()));
    }

    #[test]
    fn expands_variables_like_windows() {
        let var = |name: &str| match name.to_ascii_lowercase().as_str() {
            "windir" => Some(r"C:\Windows".to_string()),
            "localappdata" => Some(r"C:\Users\ana\AppData\Local".to_string()),
            _ => None,
        };
        assert_eq!(expand_env(r"%windir%\system32\x.exe", var), r"C:\Windows\system32\x.exe");
        assert_eq!(expand_env(r"%LOCALAPPDATA%\App\a.exe --p=%windir%", var), r"C:\Users\ana\AppData\Local\App\a.exe --p=C:\Windows");
        assert_eq!(expand_env("100% seguro", var), "100% seguro");
        assert_eq!(expand_env("%NOEXISTE%\\x", var), "%NOEXISTE%\\x");
        assert_eq!(expand_env("%%", var), "%%");
    }

    #[test]
    fn task_manager_switch_is_the_first_byte() {
        assert!(!is_disabled(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(!is_disabled(&[6, 0, 0, 0]));
        assert!(is_disabled(&[3, 0, 0, 0, 0x5a, 0x11]));
        assert!(is_disabled(&[7]));
        assert!(!is_disabled(&[]));
    }

    #[test]
    fn plan_skips_disabled_own_and_repeated() {
        let mut disabled = entry("OneDrive", r"C:\x\OneDrive.exe /background");
        disabled.disabled = true;
        let entries = vec![
            entry("Discord", r#""C:\x\Update.exe" --processStart Discord.exe"#),
            disabled,
            entry("LightDesktop", r#""C:\Users\ana\AppData\Local\Programs\LightDesktop\LightDesktop.exe""#),
            entry("Discord (otra vez)", r#""c:\x\update.exe" --processStart Discord.exe"#),
            entry("Vacía", "  "),
            entry("Steam", r"C:\x\steam.exe -silent"),
            entry("Sin comillas", r"C:\Program Files\LightDesktop\LightDesktop.exe --tray"),
            // Vive en una carpeta con nuestro nombre, pero es otro programa.
            entry("Vecina", r#""C:\proyectos\LightDesktop\ci-out\Vecina.exe" --inicio"#),
        ];
        let names: Vec<String> = plan(&entries).into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["Discord", "Steam", "Vecina"]);
    }

    #[test]
    fn only_a_shell_at_a_real_logon_launches_them() {
        assert_eq!(verdict(false, true, None, false), Verdict::NotShell);
        assert_eq!(verdict(true, false, None, false), Verdict::Disabled);
        assert_eq!(verdict(true, true, None, false), Verdict::Run);
        // Explorer ya los lanzó al iniciar sesión, o LightDesktop se ha reiniciado tras una caída.
        assert_eq!(verdict(true, true, Some("explorer"), false), Verdict::AlreadyRun);
        assert_eq!(verdict(true, true, Some("lightdesktop"), false), Verdict::AlreadyRun);
        assert_eq!(verdict(true, true, Some("explorer"), true), Verdict::Run);
    }

    #[test]
    fn report_reads_well() {
        let mut report = Report { verdict: Some(Verdict::Run), ..Default::default() };
        report.launched.push(Launched { name: "A".into(), command: "a.exe".into(), ok: true });
        report.launched.push(Launched { name: "B".into(), command: "b.exe".into(), ok: false });
        report.pending = 2;
        report.disabled = 1;
        assert_eq!(report.summary(), "1 lanzados, 2 en cola, 1 con error, 1 desactivados");
        assert_eq!(report.to_json()["launched"][1]["ok"], false);
        let seen = Report { verdict: Some(Verdict::AlreadyRun), already_run_by: Some("explorer".into()), ..Default::default() };
        assert_eq!(seen.summary(), "Ya los lanzó Explorer en esta sesión");
    }
}
