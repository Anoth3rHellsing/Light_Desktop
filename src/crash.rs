//! Cuando LightDesktop se cae: queda escrito por qué en `caidas.log` y se vuelve a abrir solo.
//!
//! La caída normal es perder la gráfica: al volver de la suspensión, o cuando su controlador se
//! actualiza o se reinicia, todo lo que un programa tenía en ella deja de existir. Rehacerlo por
//! dentro obligaría a eframe y a cada icono, letra e imagen a subirse otra vez. Volver a abrir el
//! programa hace lo mismo, tarda un par de segundos y sirve igual para cualquier otra caída.
//!
//! Quién lo reabre: como shell, el guardián de siempre (`shell::run_guard`); encima de Explorer, un
//! segundo proceso que se lanza justo al caer (`--crashed`). Con un límite, por si no hay forma.

use crate::config::data_dir;
use crate::platform;
use crate::state::Shared;
use chrono::{DateTime, FixedOffset, Local};
use eframe::egui_wgpu::RenderState;
use eframe::wgpu::{AdapterInfo, DeviceLostReason, DeviceType};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// `--crashed <pid> [--native <código> <módulo>] [opciones]`: recoge lo que ha dejado una caída.
pub const AFTER: &str = "--crashed";
const NATIVE: &str = "--native";
/// Se estaba cerrando a propósito: se apunta y se deja Windows como estaba, pero no se vuelve a abrir.
const CLOSING: &str = "--closing";
/// Las caídas que se perdonan seguidas; con más, algo no tiene arreglo y se deja de insistir.
pub const MAX: usize = 3;
const TOGETHER: Duration = Duration::from_secs(600);
/// Lo que se espera a que Windows vuelva a tener la gráfica antes de reabrir: sin ella se
/// arrancaría dibujando con el procesador, y así se quedaría.
const GRAPHICS_BACK: Duration = Duration::from_secs(10);
/// Líneas que se guardan.
const KEEP: usize = 40;

const GRAPHICS: &str = "gráfica";
const PANIC: &str = "error interno";
const OUTSIDE: &str = "fallo externo";
const NO_DRAWING: &str = "no pudo dibujar";

/// Cómo está abierto LightDesktop, apuntado al arrancar: al caerse ya no es momento de preguntar.
struct Life {
    exe: PathBuf,
    args: Vec<String>,
    mode: &'static str,
    shell: bool,
    touch_shell: bool,
}

static LIFE: OnceLock<Life> = OnceLock::new();
/// Con qué se dibuja, y lo que hay que guardar si se pierde.
static DRAWING: OnceLock<(AdapterInfo, Arc<Shared>)> = OnceLock::new();
/// Ya hay una caída en marcha. Perder la gráfica suele traer detrás un error al ir a dibujar.
static DYING: AtomicBool = AtomicBool::new(false);
/// Se está cerrando a propósito (ver `CLOSING`).
static LEAVING: AtomicBool = AtomicBool::new(false);

/// A partir de aquí se cierra porque alguien lo ha pedido.
pub fn closing() {
    LEAVING.store(true, Ordering::Release);
    platform::exceptions_note(CLOSING);
}

// ---------------------------------------------------------------------------
// Lo que queda escrito
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Crash {
    pub at: DateTime<FixedOffset>,
    pub version: String,
    pub pid: u32,
    pub mode: String,
    pub thread: String,
    pub cause: String,
    pub what: String,
    pub place: String,
}

impl Crash {
    fn parse(line: &str) -> Option<Self> {
        let mut parts = line.split(" | ").map(|part| part.trim().to_string());
        let mut next = || parts.next();
        Some(Self { at: DateTime::parse_from_rfc3339(&next()?).ok()?, version: next()?, pid: next()?.parse().ok()?, mode: next()?, thread: next()?, cause: next()?, what: next()?, place: next()? })
    }

    /// Una de hace semanas ya no le dice nada a nadie.
    pub fn is_fresh(&self) -> bool {
        (Local::now().fixed_offset() - self.at).num_days() < 7
    }

    /// Para Ajustes, en llano.
    pub fn summary(&self) -> String {
        let why = match self.cause.as_str() {
            GRAPHICS => "Windows reinició la gráfica".to_string(),
            NO_DRAWING => "no había forma de dibujar en la pantalla".to_string(),
            OUTSIDE => format!("por un fallo en {}", self.what.split_whitespace().last().and_then(|at| at.split('+').next()).filter(|name| *name != "?").unwrap_or("otro programa")),
            _ => "por un error suyo".to_string(),
        };
        format!("Se cerró solo el {}: {why}. El detalle está en caidas.log, en la carpeta de datos.", self.at.format("%d/%m a las %H:%M"))
    }
}

fn log_path() -> PathBuf {
    data_dir().join("caidas.log")
}

fn read() -> Vec<Crash> {
    std::fs::read_to_string(log_path()).unwrap_or_default().lines().filter_map(Crash::parse).collect()
}

/// Las de este mismo rato.
fn recent_of(all: &[Crash], now: DateTime<FixedOffset>) -> usize {
    all.iter().filter(|crash| (now - crash.at).to_std().is_ok_and(|age| age < TOGETHER)).count()
}

/// Cuántas lleva seguidas.
pub fn recent() -> usize {
    recent_of(&read(), Local::now().fixed_offset())
}

/// ¿Dejó escrito ese proceso por qué se cerraba?
pub fn explained(pid: u32) -> bool {
    read().last().is_some_and(|crash| crash.pid == pid)
}

/// La última. No cambia mientras el programa está abierto: la siguiente será la suya.
pub fn last() -> Option<&'static Crash> {
    static LAST: OnceLock<Option<Crash>> = OnceLock::new();
    LAST.get_or_init(|| read().pop()).as_ref()
}

pub fn to_json() -> serde_json::Value {
    let last = last().map(|c| serde_json::json!({ "at": c.at.to_rfc3339(), "version": c.version, "pid": c.pid, "mode": c.mode, "thread": c.thread, "cause": c.cause, "what": c.what, "place": c.place }));
    serde_json::json!({ "recent": recent(), "last": last })
}

/// `what`, ya limpio (ver `clean`).
fn note(pid: u32, mode: &str, cause: &str, what: &str, place: &str) {
    let thread = std::thread::current().name().unwrap_or("sin nombre").replace('|', "/");
    let now = Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
    let line = format!("{now} | {} | {pid} | {mode} | {thread} | {cause} | {what} | {place}", env!("CARGO_PKG_VERSION"));
    let old = std::fs::read_to_string(log_path()).unwrap_or_default();
    let mut lines: Vec<&str> = old.lines().collect();
    lines.drain(..(lines.len() + 1).saturating_sub(KEEP));
    lines.push(&line);
    let _ = crate::config::write_atomic(&log_path(), (lines.join("\n") + "\n").as_bytes());
}

fn note_own(cause: &str, what: &str, place: &str) {
    note(std::process::id(), LIFE.get().map_or("", |life| life.mode), cause, &clean(what), place);
}

/// Un mensaje de error puede llevar dentro el título de una ventana, una ruta o una clave: se quita
/// lo que va entre comillas, las rutas y lo que parezca un código largo.
fn clean(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ").replace('|', "/");
    // Nombres de Rust (`Option::unwrap()`, `None`), que son lo que explica el error.
    let harmless = |s: &str| matches!(s, "None" | "Some" | "Ok" | "Err") || s.contains("::") && s.chars().all(|c| c.is_ascii_alphanumeric() || "_:()<>&".contains(c));
    let mut plain = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find(['"', '`']) {
        let quote = &rest[at..at + 1];
        let (inside, after) = rest[at + 1..].split_once(quote).unwrap_or((&rest[at + 1..], ""));
        plain.push_str(&rest[..at]);
        plain.push_str(&format!("{quote}{}{quote}", if harmless(inside) { inside } else { "…" }));
        rest = after;
    }
    plain.push_str(rest);

    let mut out = String::new();
    let mut rest = plain.as_str();
    while let Some(at) = path_start(rest) {
        let end = [": ", "'", " (", ")"].iter().filter_map(|stop| rest[at + 2..].find(stop)).min().map_or(rest.len(), |i| at + 2 + i);
        out.push_str(&rest[..at]);
        out.push('…');
        rest = &rest[end..];
    }
    out.push_str(rest);
    let secret = |word: &&str| word.len() >= 20 && word.chars().any(|c| c.is_ascii_digit()) && word.chars().any(|c| c.is_ascii_alphabetic());
    out.split(' ').map(|word| if secret(&word) { "…" } else { word }).collect::<Vec<_>>().join(" ").chars().take(300).collect()
}

/// Dónde empieza una ruta: `C:\…`, `\\equipo\…` o `/home/…`.
fn path_start(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    (0..bytes.len().saturating_sub(3)).find(|&i| {
        let first = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        let drive = bytes[i].is_ascii_alphabetic() && bytes[i + 1] == b':' && matches!(bytes[i + 2], b'\\' | b'/');
        let share = bytes[i] == b'\\' && bytes[i + 1] == b'\\';
        let unix = bytes[i] == b'/' && bytes[i + 1].is_ascii_alphabetic();
        first && (drive || share || unix)
    })
}

/// `C:\…\egui-wgpu-0.38.1\src\renderer.rs` → `egui-wgpu-0.38.1/src/renderer.rs:1095`.
fn short_place(file: &str, line: u32) -> String {
    let parts: Vec<&str> = file.split(['\\', '/']).collect();
    format!("{}:{line}", parts[parts.len().saturating_sub(3)..].join("/"))
}

// ---------------------------------------------------------------------------
// La caída
// ---------------------------------------------------------------------------

/// Al arrancar, antes de tocar nada de Windows.
pub fn arm(exe: &Path, args: &[String], shell: bool, trial: bool, touch_shell: bool) {
    let mode = if trial { "prueba de shell" } else if shell { "shell" } else { "normal" };
    let life = LIFE.get_or_init(|| Life { exe: exe.to_path_buf(), args: again(args), mode, shell, touch_shell });
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if DYING.swap(true, Ordering::AcqRel) {
            // Lo lleva otro hilo, que termina el programa. Volver de aquí lo cortaría a medias.
            std::thread::sleep(Duration::from_secs(30));
            return;
        }
        let what = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let place = info.location().map_or(String::new(), |at| short_place(at.file(), at.line()));
        default_hook(info);
        // Si lo primero que se le pide a la gráfica perdida es otra superficie (al volver con otra
        // resolución, por ejemplo), wgpu no dice que se ha perdido: dice que la superficie no vale.
        if info.location().is_some_and(|at| at.file().contains("wgpu")) {
            graphics_lost(&what, &place);
        }
        note_own(PANIC, &what, &place);
        leave(life);
        // Sin esperar al informe de Windows. Y nunca con otro código (ver `shell::EXIT_CODE`).
        platform::end_now(crate::shell::EXIT_CODE);
    }));
    let tail = life.args.iter().map(|arg| format!(" \"{arg}\"")).collect::<String>();
    // Como shell se sale con el código que deja la decisión al guardián (ver `shell::EXIT_CODE`).
    platform::watch_exceptions(&format!("\"{}\" {AFTER} {}", exe.display(), std::process::id()), NATIVE, &tail, shell.then_some(crate::shell::EXIT_CODE));
}

/// Las opciones de este arranque que valen para el siguiente.
fn again(args: &[String]) -> Vec<String> {
    let mut skip = false;
    let keep = |arg: &&String| {
        let was = std::mem::replace(&mut skip, matches!(arg.as_str(), crate::update::AFTER_UPDATE | "--open"));
        !was && !skip
    };
    args.iter().filter(keep).cloned().collect()
}

/// Avisa en cuanto se pierda la gráfica, sin esperar a que algo falle al dibujar.
pub fn watch_graphics(render: &RenderState, shared: Arc<Shared>) {
    let (_, shared) = DRAWING.get_or_init(|| (render.adapter.get_info(), shared));
    render.device.set_device_lost_callback(move |reason, message| {
        if reason != DeviceLostReason::Unknown || shared.quitting() || DYING.swap(true, Ordering::AcqRel) {
            return;
        }
        // En otro hilo: este tiene cogido medio dispositivo.
        if std::thread::Builder::new().name("ld-crash".into()).spawn(move || graphics_lost(&message, "")).is_err() {
            DYING.store(false, Ordering::Release);
        }
    });
}

fn graphics_lost(message: &str, place: &str) -> ! {
    let drawing = DRAWING.get();
    note_own(GRAPHICS, &drawing.map_or(message.to_string(), |(info, _)| format!("{} ({:?}): {message}", info.name, info.backend)), place);
    if let Some((info, shared)) = drawing {
        shared.save_now();
        if info.device_type != DeviceType::Cpu && !LEAVING.load(Ordering::Acquire) {
            platform::wait_graphics(GRAPHICS_BACK);
        }
    }
    let Some(life) = LIFE.get() else { std::process::exit(1) };
    if recent() <= MAX {
        // No es que la versión no arranque, ni que el modo shell no funcione.
        crate::trial::closed_well(&life.exe);
        if life.shell {
            crate::shell::forgive();
        }
    }
    leave(life);
    platform::end_now(crate::shell::EXIT_CODE);
}

/// Deja Windows como estaba y, encima de Explorer, a alguien que vuelva a abrir LightDesktop.
fn leave(life: &Life) {
    if life.touch_shell {
        // Desde otro hilo y con un límite: este puede tener cogido lo que hace falta para devolver
        // la barra de Windows, y se quedaría esperándose a sí mismo.
        let (done, wait) = std::sync::mpsc::channel();
        for restore in [platform::restore_native_taskbar, platform::release_bar] {
            let done = done.clone();
            let _ = std::thread::Builder::new().spawn(move || {
                restore();
                let _ = done.send(());
            });
        }
        drop(done);
        let until = std::time::Instant::now() + Duration::from_secs(2);
        while wait.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).is_ok() {}
    }
    if !life.shell && !LEAVING.load(Ordering::Acquire) {
        reopen_after(life);
    }
}

fn reopen_after(life: &Life) {
    let pid = std::process::id().to_string();
    let args: Vec<&str> = [AFTER, &pid].into_iter().chain(life.args.iter().map(String::as_str)).collect();
    platform::spawn_detached(&life.exe, &args);
}

/// La interfaz no ha podido abrirse, o se ha cerrado con un error. Dice si se va a intentar otra vez.
pub fn no_drawing(error: &str, was_working: bool) -> bool {
    if DYING.swap(true, Ordering::AcqRel) {
        std::thread::sleep(Duration::from_secs(30));
    }
    // Recién abierto y sin nada detrás no es la gráfica volviendo: es que aquí no funciona.
    let retry = (was_working || recent() > 0) && !LEAVING.load(Ordering::Acquire);
    note_own(NO_DRAWING, error, "");
    let Some(life) = LIFE.get().filter(|_| retry && recent() <= MAX) else { return false };
    std::thread::sleep(Duration::from_secs(3));
    // Como shell lo reabre el guardián, que lleva su propia cuenta.
    if !life.shell {
        reopen_after(life);
    }
    true
}

/// `--crashed`: espera a que el que se ha caído termine de cerrarse, devuelve la barra de Windows y
/// lo vuelve a abrir.
pub fn run_after(args: &[String]) -> i32 {
    let Some(pid) = args.first().and_then(|pid| pid.parse().ok()) else { return 2 };
    let mut args = &args[1..];
    let has = |args: &[String], flag: &str| args.iter().any(|arg| arg == flag);
    let shell = has(args, "--shell");
    if let [flag, code, module, rest @ ..] = args {
        if flag == NATIVE {
            args = rest;
            let mode = if has(args, crate::shell::TRIAL) { "prueba de shell" } else if shell { "shell" } else { "normal" };
            // Solo el nombre de un fichero de programa: no hay nada que limpiar.
            note(pid, mode, OUTSIDE, &format!("{code} {}", module.replace('|', "/")), "");
        }
    }
    // Como shell, de lo demás se encarga el guardián.
    if shell || !platform::wait_for_exit(pid, Duration::from_secs(20)) || platform::session_ending() || platform::instance_running() {
        return 0;
    }
    if !has(args, "--no-shell") {
        platform::restore_native_taskbar();
    }
    if has(args, CLOSING) {
        return 0;
    }
    let Some(exe) = crate::update::exe_path() else { return 1 };
    // Una versión recién instalada ya tiene quien la relance, y lleva su propia cuenta.
    if recent() > MAX || crate::trial::counting(&exe) {
        return 0;
    }
    platform::spawn_detached(&exe, &args.iter().map(String::as_str).collect::<Vec<_>>());
    0
}

// ---------------------------------------------------------------------------
// Ensayos
// ---------------------------------------------------------------------------

/// Solo para pruebas: con esta variable puesta al arrancar, provoca la caída que se escriba en el
/// fichero que diga (`gpu`, `panic` o `native`; con «salir» delante, mientras se cierra). Sin ella no hay ni hilo.
const REHEARSAL: &str = "LIGHTDESKTOP_CRASH_FILE";

pub fn rehearse(render: Option<&RenderState>) {
    let Some(path) = std::env::var_os(REHEARSAL) else { return };
    let device = render.map(|render| render.device.clone());
    let _ = std::thread::Builder::new().name("ld-rehearse".into()).spawn(move || loop {
        std::thread::sleep(Duration::from_millis(300));
        let what = std::fs::read_to_string(&path).unwrap_or_default();
        // «siempre gpu»: también al volver a abrirse, para ver que hay un límite.
        let (always, what) = what.trim().strip_prefix("siempre ").map_or((false, what.trim()), |what| (true, what));
        if what.is_empty() || !always && std::fs::remove_file(&path).is_err() {
            continue;
        }
        let what = what.strip_prefix("salir ").map_or(what, |what| {
            if let Some((_, shared)) = DRAWING.get() {
                shared.request_quit();
            }
            what
        });
        match what {
            "gpu" => {
                device.as_ref().map(platform::remove_graphics);
            }
            "panic" => panic!("ensayo en C:\\Users\\alguien\\secreto.txt: \"título\""),
            "native" => unsafe { std::ptr::null_mut::<u32>().write_volatile(1) },
            _ => {}
        }
        std::thread::sleep(Duration::from_secs(60));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_private_is_written() {
        assert_eq!(clean("called `Option::unwrap()` on a `None` value"), "called `Option::unwrap()` on a `None` value");
        assert_eq!(clean("byte index 3 is not a char boundary; it is inside 'ñ' (bytes 2..4) of `Mi banco - Navegador`"), "byte index 3 is not a char boundary; it is inside 'ñ' (bytes 2..4) of `…`");
        assert_eq!(clean("abrir C:\\Users\\Ana María\\x.txt: Acceso denegado. (os error 5)"), "abrir …: Acceso denegado. (os error 5)");
        assert_eq!(clean("Err: Os { path: \"/home/ana/x\", code: 2 }"), "Err: Os { path: \"…\", code: 2 }");
        assert_eq!(clean("clave ghp_0123456789abcdefABCDEF no vale"), "clave … no vale");
        assert_eq!(clean("de \\\\servidor\\carpeta y /home/ana"), "de …");
        assert_eq!(clean("\\\\ñu\\x"), "…");
        assert_eq!(clean("/añil: no"), "…: no");
        assert_eq!(clean("sin cerrar \"Mi documento"), "sin cerrar \"…\"");
        assert_eq!(clean("Failed to create staging buffer for index data.\n Index count: 12"), "Failed to create staging buffer for index data. Index count: 12");
        assert!(clean(&"ñ".repeat(900)).chars().count() == 300);
    }

    #[test]
    fn a_line_survives_the_trip() {
        let line = "2026-12-24T03:04:05+01:00 | 0.2.9 | 77 | shell | main | gráfica | Tarjeta (Vulkan): Device is lost | ";
        let crash = Crash::parse(line).unwrap();
        assert_eq!((crash.pid, crash.cause.as_str(), crash.place.as_str()), (77, GRAPHICS, ""));
        assert!(crash.summary().starts_with("Se cerró solo el 24/12 a las 03:04: Windows reinició la gráfica."));
        assert!(Crash::parse("cualquier cosa").is_none());
        let outside = Crash { cause: OUTSIDE.into(), what: "c0000005 nvwgf2umx.dll+0x1234".into(), ..crash };
        assert!(outside.summary().contains("un fallo en nvwgf2umx.dll."));
    }

    #[test]
    fn only_the_ones_just_now_count() {
        let at = |text: &str| Crash::parse(&format!("{text} | 1 | 1 | normal | main | x | y | z")).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-12-24T03:10:00+01:00").unwrap();
        // La última está en el futuro: han cambiado el reloj, y no puede contar para siempre.
        let all = ["2026-12-23T03:09:00+01:00", "2026-12-24T03:01:00+01:00", "2026-12-24T02:09:00+00:00", "2026-12-24T09:00:00+01:00"].map(at);
        assert_eq!(recent_of(&all, now), 2);
    }

    #[test]
    fn places_and_options() {
        assert_eq!(short_place("C:\\Users\\alguien\\.cargo\\registry\\src\\index-1\\egui-wgpu-0.38.1\\src\\renderer.rs", 1095), "egui-wgpu-0.38.1/src/renderer.rs:1095");
        assert_eq!(short_place("src/main.rs", 3), "src/main.rs:3");
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(again(&args(&["--shell", "--after-update", "12", "--open", "ajustes", "--trial"])), args(&["--shell", "--trial"]));
    }
}
