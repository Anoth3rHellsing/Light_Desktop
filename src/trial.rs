//! Una versión recién instalada está a prueba hasta que aguanta un rato en marcha. Si no arranca,
//! vuelve la anterior ella sola: con las actualizaciones automáticas, nadie tendría que saber
//! deshacer una versión que se cierra al abrirse.
//!
//! Todo se apunta junto al programa, donde también está la versión anterior (`.old`):
//! - `.trial`: versión a prueba, arranques sin confirmar y cómo se llama la anterior;
//! - `.rejected`: la última que no arrancó, para no volver a instalarla sola.

use crate::platform;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Arranques sin confirmar que se toleran antes de volver a la anterior. Más de uno: apagar el
/// equipo nada más abrirlo no es culpa de la versión.
const MAX_STARTS: u32 = 2;
/// Lo que tiene que aguantar en marcha para darla por buena.
const SETTLED: Duration = Duration::from_secs(60);
/// `--update-guard <pid> [opciones]`: relanza el programa si se cierra solo mientras está a prueba.
pub const GUARD: &str = "--update-guard";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Trial {
    version: String,
    starts: u32,
    /// Nombre de la versión anterior, en la misma carpeta.
    good: String,
}

impl Trial {
    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let trial = Self { version: lines.next()?.to_string(), starts: lines.next()?.parse().ok()?, good: lines.next()?.to_string() };
        // Solo un nombre: nunca un fichero de otra carpeta.
        let plain = Path::new(&trial.good).file_name().map_or(false, |name| name == trial.good.as_str());
        (plain && !trial.version.is_empty()).then_some(trial)
    }

    fn read(exe: &Path) -> Option<Self> {
        Self::parse(&std::fs::read_to_string(file(exe)).ok()?)
    }

    fn write(&self, exe: &Path) -> std::io::Result<()> {
        crate::config::write_durable(&file(exe), format!("{}\n{}\n{}\n", self.version, self.starts, self.good).as_bytes())
    }
}

fn file(exe: &Path) -> PathBuf {
    crate::update::sibling(exe, ".trial")
}

fn rejected_file(exe: &Path) -> PathBuf {
    crate::update::sibling(exe, ".rejected")
}

/// Se acaba de instalar `version`, y la que estaba ha quedado en `old`. Si la que estaba tampoco
/// había demostrado nada, la buena sigue siendo la de antes.
pub fn begin(exe: &Path, version: &str, old: &Path) {
    let known = Trial::read(exe).map(|trial| trial.good).filter(|good| exe.with_file_name(good).is_file());
    let Some(good) = known.or_else(|| Some(old.file_name()?.to_str()?.to_string())) else { return };
    let _ = std::fs::remove_file(rejected_file(exe));
    let _ = Trial { version: version.to_string(), starts: 0, good }.write(exe);
}

/// La versión a la que se volvería: no se borra ni se pisa.
pub fn kept(exe: &Path) -> Option<PathBuf> {
    Trial::read(exe).map(|trial| exe.with_file_name(trial.good))
}

pub fn pending(exe: &Path) -> bool {
    file(exe).exists()
}

/// Está a prueba y este arranque aún no se ha dado por bueno: si se cae, `run_guard` lo relanza.
pub fn counting(exe: &Path) -> bool {
    Trial::read(exe).map_or(false, |trial| trial.starts > 0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// Nada a prueba.
    Normal,
    /// A prueba: queda apuntado que lo ha intentado.
    Trying,
    /// No arrancaba: en el sitio del programa vuelve a estar la anterior. Hay que lanzarla y salir.
    Undone,
}

/// Al arrancar, antes de nada que pueda fallar.
pub fn on_start(exe: &Path) -> Start {
    let Some(mut trial) = Trial::read(exe) else {
        // Una nota ilegible contaría como una prueba que no acaba nunca, y sin acabarla no se actualiza.
        let _ = std::fs::remove_file(file(exe));
        return Start::Normal;
    };
    let good = exe.with_file_name(&trial.good);
    if !good.is_file() {
        let _ = std::fs::remove_file(file(exe));
        return Start::Normal;
    }
    if trial.starts >= MAX_STARTS && undo(exe, &good) {
        let _ = std::fs::write(rejected_file(exe), format!("{}\nsin contar\n", trial.version));
        let _ = std::fs::remove_file(file(exe));
        return Start::Undone;
    }
    trial.starts += 1;
    // Si no se puede apuntar, no hay cuenta que llevar: se sigue como siempre.
    if trial.write(exe).is_ok() { Start::Trying } else { Start::Normal }
}

/// La anterior vuelve a su sitio y la que falla ocupa el suyo: la borrará la limpieza de siempre.
fn undo(exe: &Path, good: &Path) -> bool {
    let bad = crate::update::sibling(exe, ".bad");
    let _ = std::fs::remove_file(&bad);
    if std::fs::rename(exe, &bad).is_err() {
        return false;
    }
    if std::fs::rename(good, exe).is_err() {
        // Que no se quede sin ejecutable.
        let _ = std::fs::rename(&bad, exe);
        return false;
    }
    let _ = std::fs::rename(&bad, good);
    true
}

/// Cerrar el programa por las buenas no es una caída.
pub fn closed_well(exe: &Path) {
    if let Some(mut trial) = Trial::read(exe).filter(|trial| trial.starts > 0) {
        trial.starts = 0;
        let _ = trial.write(exe);
    }
}

/// Lleva un rato en marcha y dibujando: es la buena. Si entre tanto se ha instalado otra, la nota
/// ya es de esa y no se toca.
pub fn confirm(exe: &Path) {
    if counting(exe) {
        let _ = std::fs::remove_file(file(exe));
    }
}

/// Cuánto hay que esperar para confirmarla. En las pruebas, menos.
pub fn settled() -> Duration {
    if std::env::var_os(crate::update::API_ENV).is_some() { Duration::from_secs(20) } else { SETTLED }
}

/// La última versión que no arrancó, y si todavía no se ha avisado de ello.
pub fn rejected(exe: &Path) -> Option<(String, bool)> {
    let text = std::fs::read_to_string(rejected_file(exe)).ok()?;
    let mut lines = text.lines();
    Some((lines.next().filter(|version| !version.is_empty())?.to_string(), lines.next().is_some()))
}

pub fn told(exe: &Path, version: &str) {
    let _ = std::fs::write(rejected_file(exe), version);
}

/// Deja un segundo proceso esperando mientras dura la prueba. Como shell no hace falta: ya está el
/// guardián del modo shell.
pub fn spawn_guard(exe: &Path, args: &[String]) {
    let pid = std::process::id().to_string();
    let mut all: Vec<&str> = vec![GUARD, &pid];
    all.extend(args.iter().map(String::as_str));
    platform::spawn_detached(exe, &all);
}

pub fn run_guard(args: &[String]) -> i32 {
    let (Some(pid), Some(exe)) = (args.first().and_then(|pid| pid.parse().ok()), crate::update::exe_path()) else { return 2 };
    while pending(&exe) && !platform::wait_for_exit(pid, Duration::from_secs(1)) {}
    // Un cierre a propósito deja la cuenta a cero.
    if counting(&exe) && !platform::session_ending() && !platform::instance_running() {
        let args: Vec<&str> = args[1..].iter().map(String::as_str).collect();
        platform::spawn_detached(&exe, &args);
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ld-trial-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("LightDesktop.exe");
        std::fs::write(&exe, b"uno").unwrap();
        exe
    }

    fn update(exe: &Path, bytes: &[u8], version: &str) {
        let old = crate::update::install(bytes, exe).unwrap();
        begin(exe, version, &old);
    }

    #[test]
    fn a_version_that_never_settles_is_undone() {
        let exe = folder("vuelve");
        assert_eq!(on_start(&exe), Start::Normal);
        update(&exe, b"dos", "0.2.0");
        assert_eq!((on_start(&exe), on_start(&exe)), (Start::Trying, Start::Trying));
        assert_eq!(std::fs::read(&exe).unwrap(), b"dos");
        assert_eq!(on_start(&exe), Start::Undone);
        assert_eq!(std::fs::read(&exe).unwrap(), b"uno");
        assert_eq!(rejected(&exe), Some(("0.2.0".into(), true)));
        told(&exe, "0.2.0");
        assert_eq!(rejected(&exe), Some(("0.2.0".into(), false)));
        // La anterior ya no está a prueba, y de la mala no queda nada tras la limpieza.
        assert_eq!(on_start(&exe), Start::Normal);
        crate::update::clean_leftovers(&exe);
        let left = std::fs::read_dir(exe.parent().unwrap()).unwrap().count();
        assert_eq!(left, 2, "el programa y la nota");
        // Instalar otra borra la nota.
        update(&exe, b"tres", "0.3.0");
        assert_eq!(rejected(&exe), None);
    }

    #[test]
    fn settling_or_closing_well_clears_the_count() {
        let exe = folder("aguanta");
        update(&exe, b"dos", "0.2.0");
        for _ in 0..5 {
            assert_eq!(on_start(&exe), Start::Trying);
            closed_well(&exe);
        }
        confirm(&exe);
        assert!(pending(&exe), "sin arrancar no hay nada que confirmar");
        assert_eq!(on_start(&exe), Start::Trying);
        confirm(&exe);
        assert!(!pending(&exe));
        assert_eq!(on_start(&exe), Start::Normal);
        assert_eq!(std::fs::read(&exe).unwrap(), b"dos");
    }

    #[test]
    fn a_second_update_keeps_the_last_version_known_to_work() {
        let exe = folder("dos-seguidas");
        update(&exe, b"dos", "0.2.0");
        update(&exe, b"tres", "0.3.0");
        for _ in 0..MAX_STARTS {
            assert_eq!(on_start(&exe), Start::Trying);
        }
        assert_eq!(on_start(&exe), Start::Undone);
        assert_eq!(std::fs::read(&exe).unwrap(), b"uno");
    }

    #[test]
    fn a_damaged_or_foreign_note_is_ignored() {
        let exe = folder("nota");
        for text in ["", "0.2.0", "0.2.0\nx\nLightDesktop.exe.old", "0.2.0\n9\n../otro.exe", "0.2.0\n9\n", "0.2.0\n9\nno-existe.old"] {
            std::fs::write(file(&exe), text).unwrap();
            assert_eq!(on_start(&exe), Start::Normal, "{text:?}");
            assert!(!pending(&exe), "{text:?}");
            assert_eq!(std::fs::read(&exe).unwrap(), b"uno");
        }
    }
}
