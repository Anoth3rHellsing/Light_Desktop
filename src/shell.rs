//! LightDesktop como shell de Windows (en lugar de Explorer): ciclo de vida y red de seguridad.
//!
//! El modo shell solo se activa con `--shell` y si no hay ya otro shell en la sesión. La regla es
//! que la sesión nunca se quede sin nada en pantalla:
//!
//! - salida voluntaria («volver a Explorer») → arranca Explorer;
//! - caída → LightDesktop vuelve a arrancar (probándolo desde Ajustes, solo si ya llevaba un minuto);
//! - dos arranques seguidos que no aguantan un minuto → deja de ser el shell del usuario y
//!   arranca Explorer.
//!
//! Tras una caída puede relanzarlo Windows (Winlogon vuelve a arrancar el shell apuntado cuando
//! muere con un código distinto de 1) o, si no lo hace, el guardián: un segundo proceso mínimo de
//! este mismo ejecutable (`--shell-guard`) que solo espera a que el principal termine. Por eso la
//! cuenta de arranques fallidos la lleva el propio arranque, en un fichero, y vale la relance
//! quien la relance.

use crate::config::data_dir;
use crate::platform;
use std::path::PathBuf;
use std::time::Duration;

/// En modo shell nunca se sale con 0: Winlogon interpreta ese código como «el shell ha
/// terminado, arranca el de la máquina». Con 1 no hace nada, y decide el guardián.
pub const EXIT_CODE: i32 = 1;

/// Un arranque que no llega a este tiempo cuenta como «no consigue arrancar».
const EARLY: Duration = Duration::from_secs(60);
/// Arranques fallidos seguidos que se toleran antes de devolver el mando a Explorer.
const MAX_EARLY: u32 = 2;
/// Lo que espera el guardián tras una caída para ver si Windows ya ha relanzado el shell. Si el propio
/// programa dejó escrito por qué se cerraba, salió con `EXIT_CODE` y no hay a quién esperar.
const SETTLE: Duration = Duration::from_secs(3);
/// Una cuenta más vieja que esto es de otra ocasión (otro inicio de sesión) y no se suma.
const STALE: Duration = Duration::from_secs(600);

/// Opción que acompaña a `--shell` cuando solo se está probando desde Ajustes: al volver a
/// Explorer, LightDesktop se abre otra vez encima, como estaba.
pub const TRIAL: &str = "--trial";
/// Lo que se espera a que Explorer se cierre solo al ir a probar. No se le mata: si no quiere,
/// no hay prueba.
const EXPLORER_LEAVES: Duration = Duration::from_secs(12);
/// Y cuánto se vigila después, por si la orden le llega tarde.
const EXPLORER_LATE: Duration = Duration::from_secs(180);
/// Lo que se le da a LightDesktop para ocupar el sitio antes de devolvérselo a Explorer.
const TRIAL_STARTS: Duration = Duration::from_secs(45);
/// Lo que se espera a la barra de un Explorer recién abierto para dejarla como la tenía el usuario.
const TASKBAR_BACK: Duration = Duration::from_secs(30);

const INTENT_EXPLORER: &str = "explorer";
/// Otro proceso ya ha devuelto el mando a Explorer: al guardián no le queda nada por hacer.
const INTENT_HANDLED: &str = "handled";

fn intent_path() -> PathBuf {
    data_dir().join("shell-exit")
}

fn early_path() -> PathBuf {
    data_dir().join("shell-early-crashes")
}

fn log_path() -> PathBuf {
    data_dir().join("shell.log")
}

/// Qué hace un arranque en modo shell según los fallidos que lleva detrás.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Run,
    /// No arranca: se quita como shell del usuario y vuelve Explorer.
    FallBack,
}

/// La decisión al arrancar y la nueva cuenta de arranques sin confirmar.
pub fn on_start(early_before: u32) -> (Start, u32) {
    if early_before >= MAX_EARLY {
        (Start::FallBack, 0)
    } else {
        (Start::Run, early_before + 1)
    }
}

/// Qué hace el guardián cuando el proceso principal termina.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardAction {
    /// Salida voluntaria: Explorer toma el relevo.
    StartExplorer,
    /// Windows ya ha puesto otro shell en marcha: no hay nada que hacer.
    Leave,
    /// Caída y nadie lo ha relanzado: se vuelve a lanzar LightDesktop.
    Relaunch,
    /// No arranca: se quita como shell del usuario y vuelve Explorer.
    FallBack,
}

pub fn decide(intent: Option<&str>, shell_present: bool, early: u32) -> GuardAction {
    if intent == Some(INTENT_EXPLORER) {
        GuardAction::StartExplorer
    } else if shell_present || intent == Some(INTENT_HANDLED) {
        GuardAction::Leave
    } else if early >= MAX_EARLY {
        GuardAction::FallBack
    } else {
        GuardAction::Relaunch
    }
}

/// Una caída a mitad de la prueba: ¿se sigue probando, o vuelve Explorer? Sigue si ya llevaba más del
/// primer minuto, no se está cayendo una y otra vez y Windows no ha puesto ya a Explorer.
pub fn trial_goes_on(early: u32, shell_present: bool, recent: usize) -> bool {
    early == 0 && !shell_present && recent <= crate::crash::MAX
}

/// Estado para Ajustes, `--selftest` y `/api/state`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Esta instancia es el shell de la sesión.
    pub active: bool,
    /// LightDesktop está apuntado como shell de este usuario (se aplica al iniciar sesión).
    pub installed: bool,
    /// La orden apuntada en el registro, sea nuestra o de otro programa.
    pub command: Option<String>,
}

pub fn is_ours(command: &str) -> bool {
    command.to_lowercase().contains("lightdesktop")
}

pub fn status() -> Status {
    let command = platform::shell_command();
    Status { active: platform::is_shell(), installed: command.as_deref().map_or(false, is_ours), command }
}

pub fn status_json() -> serde_json::Value {
    let s = status();
    serde_json::json!({ "active": s.active, "installed": s.installed, "command": s.command })
}

/// Arranque en modo shell: apunta el intento y pone en marcha al guardián. Devuelve `false` si
/// los arranques anteriores no aguantaron: entonces ya ha devuelto el mando a Explorer y este
/// proceso solo tiene que terminar (con `EXIT_CODE`).
pub fn begin(trial: bool) -> bool {
    let _ = std::fs::remove_file(intent_path());
    let (start, early) = on_start(read_early());
    write_early(early);
    if start == Start::FallBack {
        fall_back("arranque");
        return false;
    }
    log(&format!("arranque: intento {early}{}", if trial { " (de prueba)" } else { "" }));
    if !spawn_guard(trial) {
        log("no se pudo iniciar el guardián, se restaura el escritorio anterior");
        write_early(0);
        if !trial {
            let _ = platform::shell_uninstall();
        }
        if !platform::shell_window_exists() {
            platform::start_explorer();
        }
        return false;
    }
    // Pasado el primer minuto, el arranque se da por bueno.
    let _ = std::thread::Builder::new().name("shell-settled".into()).stack_size(64 * 1024).spawn(|| {
        std::thread::sleep(EARLY);
        write_early(0);
    });
    true
}

fn spawn_guard(trial: bool) -> bool {
    let pid = std::process::id().to_string();
    let mut args = vec!["--shell-guard", pid.as_str()];
    if trial {
        args.push(TRIAL);
    }
    spawn_self(&args)
}

fn spawn_self(args: &[&str]) -> bool {
    std::env::current_exe().map_or(false, |exe| platform::spawn_detached(&exe, args))
}

/// Ajustes › Modo shell › probar: cierra esta instancia y deja a otro proceso el relevo (cerrar
/// Explorer y arrancar en su sitio). No se apunta nada en el registro.
pub fn try_now(shared: &crate::state::Shared) -> Result<(), String> {
    if !spawn_self(&["--shell-try", &std::process::id().to_string()]) {
        return Err("no se pudo abrir LightDesktop otra vez".into());
    }
    log("prueba: pedida desde Ajustes");
    shared.close_launcher();
    shared.request_quit();
    // Igual que al reiniciar tras una actualización: si la interfaz no cierra a tiempo, se cierra.
    let _ = std::thread::Builder::new().name("ld-try".into()).spawn(|| {
        std::thread::sleep(Duration::from_secs(4));
        platform::release_bar();
        platform::restore_native_taskbar();
        std::process::exit(0);
    });
    Ok(())
}

/// `--shell-try [pid]`: espera a que se cierre la instancia normal, pide a Explorer que se vaya y
/// arranca LightDesktop en su sitio. Se queda mirando hasta que hay algo en pantalla: a partir
/// de ahí responde el guardián.
pub fn run_try(pid: Option<u32>) -> i32 {
    if let Some(pid) = pid {
        platform::wait_for_exit(pid, Duration::from_secs(20));
    }
    if platform::instance_running() {
        log("prueba: LightDesktop sigue abierto; no se cambia nada");
        return 1;
    }
    // Si a LightDesktop lo cerraron a la fuerza, la barra de Windows sigue escondida, y Explorer lo
    // guardaría así al cerrarse.
    platform::restore_native_taskbar();
    if platform::shell_window_exists() && !platform::close_explorer(EXPLORER_LEAVES) {
        log("prueba: Explorer no se ha cerrado; no se cambia nada");
        spawn_self(&[]);
        // La orden ya está dada: puede acabar cerrándose más tarde, y entonces nadie lo levantaría.
        let watch = std::thread::spawn(|| bring_explorer_back(EXPLORER_LATE));
        platform::show_info("Explorer no se ha querido cerrar, así que no se ha cambiado nada. Suele pasar con una copia de archivos en marcha.");
        let _ = watch.join();
        return 1;
    }
    log("prueba: Explorer cerrado; arranca LightDesktop en su lugar");
    write_early(0);
    let started = std::time::Instant::now();
    if spawn_self(&["--shell", TRIAL]) {
        while started.elapsed() < TRIAL_STARTS {
            std::thread::sleep(Duration::from_millis(500));
            if platform::shell_window_exists() {
                return 0;
            }
        }
        if platform::instance_running() {
            return 0;
        }
    }
    let back = platform::start_explorer();
    log(&format!("prueba: LightDesktop no ha arrancado; Explorer arrancado: {back}"));
    1
}

/// Durante un rato, si la sesión se queda sin escritorio, lo devuelve.
fn bring_explorer_back(watch: Duration) {
    let started = std::time::Instant::now();
    let mut missing = 0;
    while started.elapsed() < watch && !platform::session_ending() {
        std::thread::sleep(Duration::from_secs(1));
        missing = if platform::shell_window_exists() { 0 } else { missing + 1 };
        if missing == 3 {
            log(&format!("prueba: Explorer se ha cerrado tarde; arrancado otra vez: {}", platform::start_explorer()));
            return;
        }
    }
}

/// Deja dicho que la salida es voluntaria y que Explorer debe tomar el relevo. Después hay que
/// terminar el proceso (cerrando la interfaz o con `exit_now`).
pub fn request_exit_to_explorer() {
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(intent_path(), INTENT_EXPLORER);
    write_early(0);
}

/// Salir del todo. Como shell es pasarle el relevo a Explorer: lo arranca el guardián.
pub fn leave(shared: &crate::state::Shared) {
    if platform::is_shell() {
        request_exit_to_explorer();
    }
    shared.request_quit();
}

/// Salida de emergencia desde cualquier hilo, aunque la interfaz esté colgada.
pub fn exit_now() -> ! {
    request_exit_to_explorer();
    std::process::exit(EXIT_CODE);
}

/// Antes de reiniciarse para usar una versión recién instalada: no cuenta como arranque fallido.
/// No se deja dicho nada más: si la versión nueva no llega a arrancar, el guardián la relanza.
pub fn before_restart() {
    write_early(0);
    log("reinicio para usar la versión recién instalada");
}

/// Se ha perdido la gráfica: no es un arranque fallido, por pronto que sea.
pub fn forgive() {
    write_early(0);
}

/// La versión que no arrancaba se ha quitado: los intentos fallidos eran suyos.
pub fn undone() {
    write_early(0);
    log("la versión nueva no arrancaba: vuelve la anterior");
}

/// Al terminar el proceso principal por las buenas: cerrar sesión o apagar no es una caída.
pub fn on_exit() {
    if platform::session_ending() {
        write_early(0);
    }
}

/// Windows cierra la sesión o se apaga. El proceso muere en cuanto esto vuelve: guarda lo que
/// solo está en memoria y deja dicho que no ha sido una caída.
pub fn on_session_end(shared: &crate::state::Shared) {
    let started = std::time::Instant::now();
    shared.save_now();
    if platform::is_shell() {
        write_early(0);
        log(&format!("fin de la sesión: todo guardado en {} ms", started.elapsed().as_millis()));
    }
}

fn read_early() -> u32 {
    let path = early_path();
    let fresh = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map_or(false, |age| age < STALE);
    if !fresh {
        return 0;
    }
    std::fs::read_to_string(path).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0)
}

fn write_early(count: u32) {
    if count == 0 {
        let _ = std::fs::remove_file(early_path());
    } else {
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(early_path(), count.to_string());
    }
}

/// Una línea por decisión en `shell.log`, para poder saber después qué pasó. Se recorta solo.
pub fn log(line: &str) {
    use std::io::Write;
    let path = log_path();
    let _ = std::fs::create_dir_all(data_dir());
    if std::fs::metadata(&path).map_or(false, |m| m.len() > 32 * 1024) {
        let _ = std::fs::remove_file(&path);
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{now} [{}] {line}", std::process::id());
    }
}

/// Deja de ser el shell del usuario, arranca Explorer si la sesión sigue sin shell y lo cuenta.
fn fall_back(who: &str) {
    write_early(0);
    let _ = std::fs::write(intent_path(), INTENT_HANDLED);
    let removed = platform::shell_uninstall().unwrap_or(false);
    let started = !platform::shell_window_exists() && platform::start_explorer();
    log(&format!("{who}: {MAX_EARLY} arranques fallidos seguidos; quitado como shell: {removed}; Explorer arrancado: {started}"));
    // Quien llama puede ser el propio LightDesktop que no arrancaba: aquí no hay otro que la quiera escondida.
    platform::restore_taskbar_when_back(TASKBAR_BACK, || false);
    let mut message = String::from("LightDesktop se cerró dos veces seguidas nada más arrancar como shell, así que se ha abierto Explorer en su lugar.");
    if removed {
        message.push_str("\n\nTambién ha dejado de ser el shell de este usuario: el próximo inicio de sesión será con Explorer. Para volver a intentarlo: LightDesktop.exe --shell-install");
    }
    platform::show_info(&message);
}

/// Espera a que haya un shell en marcha.
fn wait_for_shell(limit: Duration) -> bool {
    let started = std::time::Instant::now();
    while !platform::shell_window_exists() {
        if started.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    true
}

/// Se acabó la prueba: todo como estaba, con LightDesktop encima de Explorer.
fn end_trial() {
    wait_for_shell(Duration::from_secs(30));
    log(&format!("guardián: fin de la prueba; LightDesktop abierto encima: {}", spawn_self(&[])));
}

/// `--shell-guard <pid>`: espera sin gastar nada a que el proceso principal termine y actúa.
/// No abre ventanas, ni hilos, ni toca la gráfica: es este mismo ejecutable, casi sin cargar.
pub fn run_guard(pid: u32, trial: bool) -> i32 {
    platform::wait_process_exit(pid);
    // Cerrar sesión o apagar también mata al principal: ahí no hay nada que rescatar.
    if platform::session_ending() {
        write_early(0);
        return 0;
    }
    let read_intent = || std::fs::read_to_string(intent_path()).ok().map(|t| t.trim().to_string());
    let mut intent = read_intent();
    if intent.as_deref() != Some(INTENT_EXPLORER) {
        // Una caída: Windows suele relanzar el shell por su cuenta. Se le deja un momento.
        if !crate::crash::explained(pid) {
            std::thread::sleep(SETTLE);
        }
        if platform::session_ending() {
            write_early(0);
            return 0;
        }
        intent = read_intent();
    }
    let intent = intent.as_deref();
    let shell_present = platform::instance_running() || platform::shell_window_exists();
    // Con una versión recién instalada no se rinde: al siguiente arranque vuelve la anterior.
    let on_trial = crate::update::exe_path().map_or(false, |exe| crate::trial::pending(&exe));
    let early = if on_trial { read_early().min(MAX_EARLY - 1) } else { read_early() };
    let action = decide(intent, shell_present, early);
    if trial && action != GuardAction::StartExplorer && !platform::instance_running() {
        if trial_goes_on(early, shell_present, crate::crash::recent()) && spawn_self(&["--shell", TRIAL]) {
            log("guardián: caída durante la prueba, que ya funcionaba; relanzado");
            return 0;
        }
        // Si no, la prueba se acaba: el registro sigue diciendo Explorer, así que Windows lo suele
        // levantar él mismo. Se le espera, y si no viene se arranca. Si el programa llegó a despedirse,
        // no va a venir: con `EXIT_CODE`, para él no ha habido caída.
        write_early(0);
        let _ = std::fs::remove_file(intent_path());
        let came = wait_for_shell(if crate::crash::explained(pid) { Duration::ZERO } else { Duration::from_secs(10) });
        log(&format!("guardián: caída durante la prueba; Explorer de vuelta por Windows: {came}"));
        if !came {
            platform::start_explorer();
        }
        end_trial();
        return 0;
    }
    if action != GuardAction::Leave {
        let _ = std::fs::remove_file(intent_path());
    }
    match action {
        GuardAction::StartExplorer => {
            write_early(0);
            let started = !shell_present && platform::start_explorer();
            log(&format!("guardián: salida voluntaria; Explorer arrancado: {started}"));
            if trial && started {
                end_trial();
            } else {
                platform::restore_taskbar_when_back(TASKBAR_BACK, platform::instance_running);
            }
        }
        GuardAction::Leave => log("guardián: caída; ya se ha ocupado otro (Windows ha relanzado el shell)"),
        GuardAction::Relaunch => {
            let relaunched = if trial { spawn_self(&["--shell", TRIAL]) } else { spawn_self(&["--shell"]) };
            log(&format!("guardián: caída; relanzado: {relaunched}"));
            if !relaunched {
                platform::start_explorer();
            }
        }
        GuardAction::FallBack => fall_back("guardián"),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voluntary_exit_hands_over_to_explorer() {
        assert_eq!(decide(Some("explorer"), false, 1), GuardAction::StartExplorer);
        assert_eq!(decide(Some("explorer"), false, 5), GuardAction::StartExplorer);
    }

    #[test]
    fn a_crash_relaunches_unless_windows_already_did() {
        assert_eq!(decide(None, false, 1), GuardAction::Relaunch);
        assert_eq!(decide(None, true, 1), GuardAction::Leave);
        // Aunque toque rendirse: si ya hay un shell en marcha, decide él al arrancar.
        assert_eq!(decide(None, true, 2), GuardAction::Leave);
        // Y si ese ya se ha rendido y ha abierto Explorer, tampoco se relanza nada.
        assert_eq!(decide(Some("handled"), false, 0), GuardAction::Leave);
        // Un fichero de intención con otra cosa no es una salida voluntaria.
        assert_eq!(decide(Some(""), false, 0), GuardAction::Relaunch);
    }

    #[test]
    fn two_failed_starts_in_a_row_give_up() {
        // Primer arranque y primer reintento: adelante, apuntando el intento.
        assert_eq!(on_start(0), (Start::Run, 1));
        assert_eq!(on_start(1), (Start::Run, 2));
        // Con dos fallidos detrás no se intenta una tercera vez, lo vea quien lo vea.
        assert_eq!(on_start(2), (Start::FallBack, 0));
        assert_eq!(decide(None, false, 2), GuardAction::FallBack);
    }

    #[test]
    fn a_trial_survives_a_crash_once_it_has_settled() {
        assert!(trial_goes_on(0, false, 1));
        // En el primer minuto, con Explorer ya de vuelta o una y otra vez: se acabó.
        assert!(!trial_goes_on(1, false, 1));
        assert!(!trial_goes_on(0, true, 1));
        assert!(!trial_goes_on(0, false, crate::crash::MAX + 1));
    }

    #[test]
    fn recognises_its_own_registry_entry() {
        assert!(is_ours(r#""C:\Users\ana\AppData\Local\Programs\LightDesktop\LightDesktop.exe" --shell"#));
        assert!(!is_ours("explorer.exe"));
        assert!(!is_ours(r"C:\Program Files\Cairo Shell\CairoDesktop.exe"));
    }
}
