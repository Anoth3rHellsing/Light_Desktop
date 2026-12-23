//! Actualización automática desde las versiones publicadas en GitHub.
//!
//! Cada pocas horas se pregunta cuál es la última versión. Si es más nueva que esta, se descarga
//! `LightDesktop.exe`, se comprueba su SHA-256 contra el `SHA256SUMS.txt` de la misma versión y
//! se deja en el sitio del ejecutable actual: entra en uso la próxima vez que arranque
//! LightDesktop. No hay nada en marcha entre comprobación y comprobación.
//!
//! Aquí va la lógica, que no depende de Windows; las peticiones las hace `platform::http_get`.

use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

pub const REPO: &str = "Anoth3rHellsing/Light_Desktop";
pub const ASSET: &str = "LightDesktop.exe";
pub const SUMS: &str = "SHA256SUMS.txt";
const GITHUB_API: &str = "https://api.github.com";
/// Variable de entorno con un token de GitHub (para un repositorio privado).
pub const TOKEN_ENV: &str = "LIGHTDESKTOP_GITHUB_TOKEN";
/// Solo para pruebas: otro servidor en lugar de GitHub. Únicamente se acepta este mismo equipo.
pub const API_ENV: &str = "LIGHTDESKTOP_UPDATE_API";

/// Con qué empieza un programa de verdad: un `.exe` en Windows, un ELF en la vista previa de Linux.
const EXE_MAGIC: &[u8] = if cfg!(windows) { b"MZ" } else { b"\x7fELF" };

const MAX_JSON: usize = 2 * 1024 * 1024;
const MAX_SUMS: usize = 64 * 1024;
const MAX_EXE: usize = 256 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Versiones
// ---------------------------------------------------------------------------

/// `1.4.0`, `v1.4`, `2.0.0-beta.2`…
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    core: [u64; 3],
    pre: Option<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().trim_start_matches(['v', 'V']);
        let text = text.split_once('+').map_or(text, |(version, _build)| version);
        let (core_text, pre) = match text.split_once('-') {
            Some((core, pre)) if !pre.is_empty() => (core, Some(pre.to_string())),
            Some(_) => return None,
            None => (text, None),
        };
        let mut core = [0u64; 3];
        let mut parts = core_text.split('.');
        for (index, slot) in core.iter_mut().enumerate() {
            match parts.next() {
                Some(part) => *slot = part.parse().ok()?,
                None if index == 0 => return None,
                None => break,
            }
        }
        if parts.next().is_some() {
            return None;
        }
        Some(Self { core, pre })
    }

    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self { core: [0, 0, 0], pre: None })
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.core[0], self.core[1], self.core[2])?;
        match &self.pre {
            Some(pre) => write!(f, "-{pre}"),
            None => Ok(()),
        }
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.core.cmp(&other.core).then_with(|| match (&self.pre, &other.pre) {
            (None, None) => Ordering::Equal,
            // Una versión de prueba va antes que la definitiva.
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => {
                let (mut a, mut b) = (a.split('.'), b.split('.'));
                loop {
                    match (a.next(), b.next()) {
                        (None, None) => return Ordering::Equal,
                        (None, Some(_)) => return Ordering::Less,
                        (Some(_), None) => return Ordering::Greater,
                        (Some(x), Some(y)) => {
                            let order = match (x.parse::<u64>(), y.parse::<u64>()) {
                                (Ok(x), Ok(y)) => x.cmp(&y),
                                (Ok(_), Err(_)) => Ordering::Less,
                                (Err(_), Ok(_)) => Ordering::Greater,
                                (Err(_), Err(_)) => x.cmp(y),
                            };
                            if order != Ordering::Equal {
                                return order;
                            }
                        }
                    }
                }
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// ---------------------------------------------------------------------------
// Lo que publica GitHub
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    /// Dirección del fichero en la API (no la de descarga directa: esa no vale con token).
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub tag: String,
    pub version: Version,
    pub exe: Option<Asset>,
    pub sums: Option<Asset>,
}

pub fn parse_release(json: &[u8]) -> Result<Release, String> {
    let value: serde_json::Value = serde_json::from_slice(json).map_err(|_| "GitHub ha respondido algo que no se entiende".to_string())?;
    let tag = value.get("tag_name").and_then(|v| v.as_str()).ok_or("la versión publicada no tiene etiqueta")?.to_string();
    let version = Version::parse(&tag).ok_or_else(|| format!("la etiqueta «{tag}» no es un número de versión"))?;
    let asset = |wanted: &str| {
        value.get("assets")?.as_array()?.iter().find_map(|asset| {
            let name = asset.get("name")?.as_str()?;
            if !name.eq_ignore_ascii_case(wanted) {
                return None;
            }
            Some(Asset { name: name.to_string(), url: asset.get("url")?.as_str()?.to_string(), size: asset.get("size")?.as_u64()? })
        })
    };
    Ok(Release { exe: asset(ASSET), sums: asset(SUMS), tag, version })
}

/// La suma que `SHA256SUMS.txt` da para un fichero (`<hash>  nombre` o `<hash> *nombre`).
pub fn expected_hash(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.trim().split_once(char::is_whitespace)?;
        let name = name.trim().trim_start_matches('*');
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        (name.eq_ignore_ascii_case(file) && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hash.to_ascii_lowercase())
    })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

// ---------------------------------------------------------------------------
// Peticiones
// ---------------------------------------------------------------------------

pub struct Response {
    pub status: u32,
    pub body: Vec<u8>,
    /// A dónde manda una redirección (no se siguen solas).
    pub location: Option<String>,
}

/// `(dirección, cabeceras, tamaño máximo de la respuesta)`.
pub type Fetch<'a> = &'a dyn Fn(&str, &[(&str, String)], usize) -> Result<Response, String>;

/// De dónde se actualiza y con qué credencial.
pub struct Source {
    pub api: String,
    pub token: Option<String>,
}

impl Source {
    pub fn new(api_override: Option<String>, token: Option<String>) -> Self {
        let api = api_override.filter(|api| is_loopback(api)).map(|api| api.trim_end_matches('/').to_string());
        Self { api: api.unwrap_or_else(|| GITHUB_API.to_string()), token: token.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) }
    }

    pub fn from_system() -> Self {
        let token = std::env::var(TOKEN_ENV).ok().filter(|t| !t.trim().is_empty()).or_else(crate::platform::update_token);
        Self::new(std::env::var(API_ENV).ok(), token)
    }

    fn headers(&self, accept: &str) -> Vec<(&'static str, String)> {
        let mut headers = vec![
            ("Accept", accept.to_string()),
            ("User-Agent", format!("LightDesktop/{}", env!("CARGO_PKG_VERSION"))),
            ("X-GitHub-Api-Version", "2022-11-28".to_string()),
        ];
        if let Some(token) = &self.token {
            headers.push(("Authorization", format!("Bearer {token}")));
        }
        headers
    }

    /// ¿Es una dirección de la propia API? Solo a ella se le manda el token.
    fn owns(&self, url: &str) -> bool {
        url.strip_prefix(self.api.as_str()).map_or(false, |rest| rest.starts_with('/'))
    }
}

/// `(¿cifrada?, servidor, puerto, ruta)` de una dirección `http://` o `https://`.
pub fn split_url(url: &str) -> Option<(bool, String, u16, String)> {
    let (secure, rest) = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
        (Some(rest), _) => (true, rest),
        (_, Some(rest)) => (false, rest),
        _ => return None,
    };
    let (authority, path) = match rest.find(['/', '?', '#']) {
        Some(cut) => (&rest[..cut], &rest[cut..]),
        None => (rest, "/"),
    };
    // `usuario@servidor` sirve para disfrazar a dónde va una dirección: no se admite.
    if authority.is_empty() || authority.contains('@') || !path.starts_with('/') {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (authority, if secure { 443 } else { 80 }),
    };
    (!host.is_empty()).then(|| (secure, host.to_string(), port, path.to_string()))
}

/// `http://127.0.0.1:puerto` o `http://localhost:puerto` (para las pruebas).
fn is_loopback(url: &str) -> bool {
    matches!(split_url(url), Some((false, host, _, _)) if host == "127.0.0.1" || host == "localhost")
}

#[derive(Debug, PartialEq)]
pub enum CheckError {
    /// El repositorio no se deja ver sin credencial (es privado) o la credencial no vale.
    NeedsToken(String),
    Other(String),
}

impl CheckError {
    pub fn message(&self) -> &str {
        match self {
            Self::NeedsToken(message) | Self::Other(message) => message,
        }
    }
}

/// Pregunta a la API. Si el repositorio ha cambiado de nombre, GitHub contesta con su dirección
/// nueva: se sigue una vez, y solo dentro de la propia API, porque la petición lleva el token.
fn ask(source: &Source, path: &str, fetch: Fetch) -> Result<Response, CheckError> {
    let headers = source.headers("application/vnd.github+json");
    let first = fetch(&format!("{}{path}", source.api), &headers, MAX_JSON).map_err(CheckError::Other)?;
    match (first.status, &first.location) {
        (301 | 302 | 307 | 308, Some(moved)) if source.owns(moved) => fetch(moved, &headers, MAX_JSON).map_err(CheckError::Other),
        _ => Ok(first),
    }
}

/// La última versión publicada (las de prueba y los borradores no cuentan). `None`: no hay ninguna.
pub fn latest(source: &Source, fetch: Fetch) -> Result<Option<Release>, CheckError> {
    let response = ask(source, &format!("/repos/{REPO}/releases/latest"), fetch)?;
    match (response.status, source.token.is_some()) {
        (200, _) => parse_release(&response.body).map(Some).map_err(CheckError::Other),
        // Con credencial, "no existe" puede ser que aún no haya versiones o que el token no
        // alcance a este repositorio: se distingue preguntando por el propio repositorio.
        (404, true) => {
            let repo = ask(source, &format!("/repos/{REPO}"), fetch)?;
            match repo.status {
                200 => Ok(None),
                404 => Err(CheckError::NeedsToken("el token no tiene acceso al repositorio de LightDesktop".into())),
                status => Err(CheckError::Other(format!("GitHub ha respondido {status}"))),
            }
        }
        // Sin ella GitHub responde lo mismo para "no hay versiones" que para "es privado".
        (404, false) => Err(CheckError::NeedsToken("no hay versiones publicadas, o el repositorio es privado y hace falta un token".into())),
        (401, _) => Err(CheckError::NeedsToken("GitHub no acepta el token (caducado o mal copiado)".into())),
        (403 | 429, _) => Err(CheckError::Other("GitHub ha rechazado la consulta (demasiadas seguidas o token sin permiso)".into())),
        (status, _) => Err(CheckError::Other(format!("GitHub ha respondido {status}"))),
    }
}

/// Baja un fichero de una versión. GitHub responde con una redirección a su almacén: esa segunda
/// petición va sin el token, que es solo para la API.
pub fn download(source: &Source, asset: &Asset, max: usize, fetch: Fetch) -> Result<Vec<u8>, String> {
    if !source.owns(&asset.url) {
        return Err(format!("{} apunta fuera de GitHub", asset.name));
    }
    if asset.size as usize > max {
        return Err(format!("{} es demasiado grande ({} MB)", asset.name, asset.size / 1_048_576));
    }
    let first = fetch(&asset.url, &source.headers("application/octet-stream"), max)?;
    let body = match first.status {
        200 => first.body,
        301 | 302 | 303 | 307 | 308 => {
            let location = first.location.ok_or("redirección sin destino")?;
            // Nunca a una conexión sin cifrar (salvo en las pruebas, que no salen de este equipo).
            if !(location.starts_with("https://") || (is_loopback(&source.api) && is_loopback(&location))) {
                return Err("redirección a una dirección no segura".into());
            }
            let plain = [("Accept", "application/octet-stream".to_string()), ("User-Agent", format!("LightDesktop/{}", env!("CARGO_PKG_VERSION")))];
            let second = fetch(&location, &plain, max)?;
            if second.status != 200 {
                return Err(format!("la descarga de {} ha respondido {}", asset.name, second.status));
            }
            second.body
        }
        status => return Err(format!("la descarga de {} ha respondido {status}", asset.name)),
    };
    if body.len() as u64 != asset.size {
        return Err(format!("{} ha llegado incompleto ({} de {} bytes)", asset.name, body.len(), asset.size));
    }
    Ok(body)
}

/// Baja el ejecutable de una versión y lo da por bueno solo si su SHA-256 es el publicado. El fallo
/// dice también si fue de la descarga, y entonces puede ir bien dentro de un rato.
pub fn fetch_verified(source: &Source, release: &Release, fetch: Fetch) -> Result<Vec<u8>, (String, bool)> {
    let (bad, network) = (|e: String| (e, false), |e: String| (e, true));
    let exe = release.exe.as_ref().ok_or_else(|| bad(format!("la versión {} no trae {ASSET}", release.tag)))?;
    let sums = release.sums.as_ref().ok_or_else(|| bad(format!("la versión {} no trae {SUMS}: no se instala sin poder comprobarla", release.tag)))?;
    let sums = download(source, sums, MAX_SUMS, fetch).map_err(network)?;
    let expected = expected_hash(&String::from_utf8_lossy(&sums), ASSET).ok_or_else(|| bad(format!("{SUMS} no dice nada de {ASSET}")))?;
    let bytes = download(source, exe, MAX_EXE, fetch).map_err(network)?;
    if sha256_hex(&bytes) != expected {
        return Err(bad("el ejecutable descargado no coincide con su suma SHA-256: se descarta".into()));
    }
    if bytes.len() < 4096 || !bytes.starts_with(EXE_MAGIC) {
        return Err(bad("lo descargado no es un programa para este sistema".into()));
    }
    Ok(bytes)
}

// ---------------------------------------------------------------------------
// Sustituir el ejecutable
// ---------------------------------------------------------------------------

static EXE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();

/// Dónde está el programa. Se apunta al arrancar: después de una actualización el fichero en
/// marcha ya tiene otro nombre.
pub fn exe_path() -> Option<PathBuf> {
    EXE.get_or_init(|| std::env::current_exe().ok()).clone()
}

/// Arranca la versión recién instalada con las mismas opciones y cierra esta. La nueva espera
/// a que esta termine antes de empezar.
pub fn restart(shared: &crate::state::Shared) -> Result<(), String> {
    let exe = exe_path().ok_or("no se sabe dónde está el programa")?;
    let mut args: Vec<String> = Vec::new();
    let mut skip = false;
    for arg in std::env::args().skip(1) {
        if std::mem::take(&mut skip) {
            continue;
        }
        match arg.as_str() {
            // `--open` era para aquel arranque, no para este.
            AFTER_UPDATE | "--open" => skip = true,
            _ => args.push(arg),
        }
    }
    let touch_shell = !args.iter().any(|arg| arg == "--no-shell");
    // Como shell de Windows: el relevo no es una caída, y nunca se sale con 0 (Windows
    // arrancaría Explorer). Si la versión nueva no llegara a arrancar, el guardián relanza.
    let as_shell = crate::platform::is_shell();
    args.push(AFTER_UPDATE.to_string());
    args.push(std::process::id().to_string());
    std::process::Command::new(&exe).args(&args).spawn().map_err(|e| format!("no se pudo arrancar la versión nueva ({e})"))?;
    if as_shell {
        crate::shell::before_restart();
    }
    shared.close_launcher();
    shared.request_quit();
    // La versión nueva está esperando a que esta termine. El cierre normal pasa por la interfaz;
    // si no llega a tiempo (un equipo lento con el Director abierto), se termina igualmente,
    // dejando la barra de Windows en su sitio como en cualquier otra salida.
    let _ = std::thread::Builder::new().name("ld-restart".into()).spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(4));
        if touch_shell {
            crate::platform::release_bar();
            crate::platform::restore_native_taskbar();
        }
        std::process::exit(if as_shell { crate::shell::EXIT_CODE } else { 0 });
    });
    Ok(())
}

/// Opción con la que arranca la versión nueva: `--after-update <pid de la anterior>`.
pub const AFTER_UPDATE: &str = "--after-update";

pub fn sibling(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    exe.with_file_name(name)
}

/// Con cuántos nombres se prueba para apartar la versión anterior (`.old`, `.old1`, `.old2`…).
const MAX_OLD: usize = 32;

fn old_names(exe: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    (0..MAX_OLD).map(move |n| sibling(exe, &if n == 0 { ".old".to_string() } else { format!(".old{n}") }))
}

/// ¿Se puede escribir junto al programa?
fn room(exe: &Path) -> Result<(), String> {
    let new = sibling(exe, ".new");
    let tried = std::fs::write(&new, b"");
    let _ = std::fs::remove_file(&new);
    tried.map_err(|e| format!("no se puede escribir junto al programa ({e})"))
}

/// Deja `bytes` en el sitio de `exe`. Windows permite renombrar un programa en marcha: el actual
/// pasa a `.old` (lo sigue usando este proceso) y el nuevo ocupa su nombre. Si ese `.old` sigue
/// en uso (segunda actualización sin haber reiniciado, o un puente MCP abierto desde antes),
/// Windows no deja borrarlo ni pisarlo: se usa el siguiente nombre libre.
/// Devuelve dónde ha quedado el anterior.
pub fn install(bytes: &[u8], exe: &Path) -> Result<PathBuf, String> {
    let new = sibling(exe, ".new");
    write_synced(&new, bytes).map_err(|e| {
        let _ = std::fs::remove_file(&new);
        format!("no se puede escribir junto al programa ({e})")
    })?;
    // Con los mismos permisos que el actual (en Linux, el de ejecutarse).
    if let Ok(meta) = std::fs::metadata(exe) {
        let _ = std::fs::set_permissions(&new, meta.permissions());
    }
    if let Err(error) = opens(&new) {
        let _ = std::fs::remove_file(&new);
        return Err(error);
    }
    let kept = crate::trial::kept(exe);
    let old = old_names(exe).filter(|old| Some(old) != kept.as_ref()).find(|old| {
        let _ = std::fs::remove_file(old);
        matches!(std::fs::symlink_metadata(old), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    });
    let Some(old) = old else {
        let _ = std::fs::remove_file(&new);
        return Err("quedan demasiadas versiones anteriores en uso: reinicia el equipo".into());
    };
    if let Err(error) = std::fs::rename(exe, &old) {
        let _ = std::fs::remove_file(&new);
        return Err(format!("no se puede apartar la versión actual ({error})"));
    }
    if let Err(error) = std::fs::rename(&new, exe) {
        // Que no se quede sin ejecutable.
        let _ = std::fs::rename(&old, exe);
        let _ = std::fs::remove_file(&new);
        return Err(format!("no se puede colocar la versión nueva ({error})"));
    }
    Ok(old)
}

/// Copia este programa a su carpeta definitiva. Si ya hay uno, puede estar en marcha: se sustituye
/// igual que en una actualización.
pub fn put(from: &Path, to: &Path) -> Result<(), String> {
    let bytes = std::fs::read(from).map_err(|e| e.to_string())?;
    match std::fs::read(to) {
        Ok(there) if there == bytes => Ok(()),
        Ok(_) => install(&bytes, to).map(|old| crate::trial::begin(to, env!("CARGO_PKG_VERSION"), &old)),
        Err(_) => crate::config::write_durable(to, &bytes).map_err(|e| e.to_string()),
    }
}

/// Hasta que esté de verdad en el disco: tras un corte de luz no puede quedar un programa a medias
/// con el nombre del bueno.
fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    std::io::Write::write_all(&mut file, bytes)?;
    file.sync_all()
}

/// Antes de ponerla en su sitio: que Windows la deje abrir y sepa decir su versión. Lo que falle
/// después, ya en marcha, lo resuelve `trial`.
fn opens(new: &Path) -> Result<(), String> {
    if cfg!(test) {
        return Ok(()); // en las pruebas no es un programa
    }
    let failed = |why: String| format!("la versión descargada no se abre en este equipo ({why})");
    let mut child = std::process::Command::new(new)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| failed(e.to_string()))?;
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(failed(status.to_string())),
            Ok(None) if started.elapsed() < std::time::Duration::from_secs(60) => std::thread::sleep(std::time::Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed("no contesta".into()));
            }
        }
    }
}

/// Restos de actualizaciones anteriores. Los que sigan en uso se quedan para otra vez.
pub fn clean_leftovers(exe: &Path) {
    for old in old_names(exe) {
        let _ = std::fs::remove_file(old);
    }
    let _ = std::fs::remove_file(sibling(exe, ".new"));
    let _ = std::fs::remove_file(sibling(exe, ".bad"));
}

// ---------------------------------------------------------------------------
// Estado, para Ajustes y la API
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Todavía no se ha comprobado nada.
    Idle,
    Checking,
    UpToDate,
    /// Hay una versión nueva y no se instala sola (modo "solo avisar").
    Available,
    Downloading,
    /// Instalada: entra en uso al reiniciar LightDesktop.
    Ready,
    Failed,
}

impl Phase {
    pub fn id(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Checking => "checking",
            Self::UpToDate => "up_to_date",
            Self::Available => "available",
            Self::Downloading => "downloading",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Status {
    pub phase: Phase,
    pub latest: Option<String>,
    pub error: Option<String>,
    pub needs_token: bool,
    /// Falló por la red: tiene sentido volver a probar pronto. Lo demás seguiría fallando igual, y
    /// cada intento baja el programa entero.
    pub retry_soon: bool,
    pub checked: Option<chrono::DateTime<chrono::Local>>,
}

impl Default for Status {
    fn default() -> Self {
        Self { phase: Phase::Idle, latest: None, error: None, needs_token: false, retry_soon: false, checked: None }
    }
}

impl Status {
    /// Una línea para Ajustes.
    pub fn summary(&self) -> String {
        let latest = self.latest.as_deref().unwrap_or("?");
        let when = self.checked.map(|at| format!(" · comprobado a las {}", at.format("%H:%M"))).unwrap_or_default();
        match self.phase {
            Phase::Idle => "Todavía no se ha comprobado.".to_string(),
            Phase::Checking => "Comprobando…".to_string(),
            Phase::UpToDate if self.latest.is_none() => format!("Aún no hay versiones publicadas{when}"),
            Phase::UpToDate => format!("Estás al día{when}"),
            Phase::Available => format!("Hay una versión nueva: {latest}{when}"),
            Phase::Downloading => format!("Descargando la versión {latest}…"),
            Phase::Ready => format!("Versión {latest} instalada: entra en uso al reiniciar LightDesktop"),
            Phase::Failed => format!("No se pudo: {}{when}", self.error.as_deref().unwrap_or("error desconocido")),
        }
    }

    /// Con una versión ya instalada a la espera de reiniciar, que la siguiente comprobación no
    /// encuentre nada o falle (sin red, por ejemplo) no quita que se pueda reiniciar para usarla.
    pub fn keep_pending(&mut self, pending: Option<&str>) {
        if let (Some(version), Phase::UpToDate | Phase::Failed) = (pending, self.phase) {
            *self = Self { phase: Phase::Ready, latest: Some(version.to_string()), checked: self.checked, ..Default::default() };
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "current": env!("CARGO_PKG_VERSION"),
            "state": self.phase.id(),
            "latest": self.latest,
            "error": self.error,
            "needs_token": self.needs_token,
            "checked": self.checked.map(|at| at.to_rfc3339()),
        })
    }
}

/// Lo que se le puede pedir al hilo de actualizaciones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Comprobar ahora y seguir el modo configurado.
    Check,
    /// Comprobar ahora e instalar si hay versión nueva, aunque el modo sea "solo avisar".
    Install,
}

/// Una vuelta completa: comprobar y, si toca, descargar e instalar. `set` publica cada paso.
pub fn run(source: &Source, current: &Version, install_it: bool, exe: &Path, fetch: Fetch, set: &dyn Fn(Status)) -> Status {
    let now = || Some(chrono::Local::now());
    set(Status { phase: Phase::Checking, ..Default::default() });
    let release = match latest(source, fetch) {
        Ok(Some(release)) => release,
        Ok(None) => return Status { phase: Phase::UpToDate, checked: now(), ..Default::default() },
        Err(error) => {
            return Status { phase: Phase::Failed, error: Some(error.message().to_string()), needs_token: matches!(error, CheckError::NeedsToken(_)), retry_soon: true, checked: now(), latest: None }
        }
    };
    let latest = Some(release.version.to_string());
    if release.version <= *current {
        return Status { phase: Phase::UpToDate, latest, checked: now(), ..Default::default() };
    }
    if !install_it {
        return Status { phase: Phase::Available, latest, checked: now(), ..Default::default() };
    }
    set(Status { phase: Phase::Downloading, latest: latest.clone(), ..Default::default() });
    // Lo que no depende de la red se mira antes de bajar nada, y no se repite cada media hora.
    let failed = |error, retry_soon| Status { phase: Phase::Failed, latest: latest.clone(), error: Some(error), retry_soon, checked: now(), needs_token: false };
    if let Err(error) = room(exe) {
        return failed(error, false);
    }
    let bytes = match fetch_verified(source, &release, fetch) {
        Ok(bytes) => bytes,
        Err((error, network)) => return failed(error, network),
    };
    match install(&bytes, exe) {
        Ok(old) => {
            crate::trial::begin(exe, &release.version.to_string(), &old);
            Status { phase: Phase::Ready, latest, checked: now(), ..Default::default() }
        }
        Err(error) => failed(error, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_parse_and_compare() {
        assert_eq!(v("v1.2.3"), v("1.2.3"));
        assert_eq!(v("1.2"), v("1.2.0"));
        assert_eq!(v("0.3.0+build.7"), v("0.3.0"));
        assert!(v("0.2.0") > v("0.1.9"));
        assert!(v("0.10.0") > v("0.9.0"));
        assert!(v("1.0.0") > v("1.0.0-rc.1"));
        assert!(v("1.0.0-rc.2") > v("1.0.0-rc.1"));
        assert!(v("1.0.0-rc.10") > v("1.0.0-rc.9"));
        assert!(v("1.0.0-beta") < v("1.0.0-rc"));
        assert_eq!(v("2.1.0-beta.2").to_string(), "2.1.0-beta.2");
        for bad in ["", "ci-latest", "v", "1.2.3.4", "1.x", "1.2-"] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn reads_the_checksum_file() {
        let sums = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789ABCDEF  LightDesktop.exe\nffff  otro.zip\n";
        assert_eq!(expected_hash(sums, "LightDesktop.exe").unwrap(), "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef");
        assert_eq!(expected_hash(&sums.replace("  LightDesktop", " *dist/LightDesktop"), "lightdesktop.exe").unwrap().len(), 64);
        assert!(expected_hash(sums, "otro.zip").is_none());
        assert!(expected_hash("", "LightDesktop.exe").is_none());
        // La suma conocida de "abc".
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    /// Un GitHub de mentira: apunta cada petición y responde lo que se le haya preparado.
    struct Fake {
        exe: Vec<u8>,
        sums: String,
        tag: &'static str,
        seen: RefCell<Vec<(String, bool)>>,
    }

    impl Fake {
        fn new(tag: &'static str) -> Self {
            let mut exe = EXE_MAGIC.to_vec();
            exe.extend(std::iter::repeat(7u8).take(8000));
            let sums = format!("{}  LightDesktop.exe\n", sha256_hex(&exe));
            Self { exe, sums, tag, seen: RefCell::new(Vec::new()) }
        }

        fn fetch(&self, url: &str, headers: &[(&str, String)], _max: usize) -> Result<Response, String> {
            let authorized = headers.iter().any(|(name, _)| *name == "Authorization");
            self.seen.borrow_mut().push((url.to_string(), authorized));
            let ok = |body: Vec<u8>| Ok(Response { status: 200, body, location: None });
            let to = |location: &str| Ok(Response { status: 302, body: Vec::new(), location: Some(location.to_string()) });
            match url {
                "https://api.github.com/repos/Anoth3rHellsing/Light_Desktop/releases/latest" => ok(serde_json::json!({
                    "tag_name": self.tag,
                    "assets": [
                        { "name": "LightDesktop.exe", "url": "https://api.github.com/repos/Anoth3rHellsing/Light_Desktop/releases/assets/1", "size": self.exe.len() },
                        { "name": "SHA256SUMS.txt", "url": "https://api.github.com/repos/Anoth3rHellsing/Light_Desktop/releases/assets/2", "size": self.sums.len() },
                    ],
                })
                .to_string()
                .into_bytes()),
                "https://api.github.com/repos/Anoth3rHellsing/Light_Desktop/releases/assets/1" => to("https://objects.githubusercontent.com/exe?firma=1"),
                "https://api.github.com/repos/Anoth3rHellsing/Light_Desktop/releases/assets/2" => to("https://objects.githubusercontent.com/sums?firma=1"),
                "https://objects.githubusercontent.com/exe?firma=1" => ok(self.exe.clone()),
                "https://objects.githubusercontent.com/sums?firma=1" => ok(self.sums.clone().into_bytes()),
                _ => Ok(Response { status: 404, body: Vec::new(), location: None }),
            }
        }
    }

    fn temp_exe(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ld-update-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("LightDesktop.exe");
        std::fs::write(&exe, b"version vieja").unwrap();
        exe
    }

    #[test]
    fn installs_a_newer_release_and_keeps_the_token_for_the_api() {
        let fake = Fake::new("v0.2.0");
        let exe = temp_exe("instala");
        let source = Source::new(None, Some("secreto".into()));
        let status = run(&source, &v("0.1.0"), true, &exe, &|url, headers, max| fake.fetch(url, headers, max), &|_| {});
        assert_eq!(status.phase, Phase::Ready, "{:?}", status.error);
        assert_eq!(status.latest.as_deref(), Some("0.2.0"));
        assert_eq!(std::fs::read(&exe).unwrap(), fake.exe);
        assert_eq!(std::fs::read(sibling(&exe, ".old")).unwrap(), b"version vieja");
        assert!(!sibling(&exe, ".new").exists());
        // El token va a la API y a nadie más.
        for (url, authorized) in fake.seen.borrow().iter() {
            assert_eq!(*authorized, url.starts_with("https://api.github.com/"), "{url}");
        }
        clean_leftovers(&exe);
        assert!(!sibling(&exe, ".old").exists());
    }

    #[test]
    fn nothing_changes_when_up_to_date_or_only_notifying() {
        let fake = Fake::new("v0.2.0");
        let exe = temp_exe("al-dia");
        let source = Source::new(None, None);
        let fetch = |url: &str, headers: &[(&str, String)], max: usize| fake.fetch(url, headers, max);
        assert_eq!(run(&source, &v("0.2.0"), true, &exe, &fetch, &|_| {}).phase, Phase::UpToDate);
        assert_eq!(run(&source, &v("0.3.0-beta.1"), true, &exe, &fetch, &|_| {}).phase, Phase::UpToDate);
        assert_eq!(run(&source, &v("0.1.0"), false, &exe, &fetch, &|_| {}).phase, Phase::Available);
        assert_eq!(std::fs::read(&exe).unwrap(), b"version vieja");
    }

    #[test]
    fn a_download_that_does_not_match_its_checksum_is_thrown_away() {
        let mut fake = Fake::new("v0.2.0");
        fake.sums = format!("{}  LightDesktop.exe\n", sha256_hex(b"otra cosa"));
        let exe = temp_exe("suma");
        let status = run(&Source::new(None, None), &v("0.1.0"), true, &exe, &|url, headers, max| fake.fetch(url, headers, max), &|_| {});
        assert_eq!(status.phase, Phase::Failed);
        assert!(!status.retry_soon, "volver a bajarlo daría lo mismo");
        assert!(status.error.unwrap().contains("SHA-256"));
        assert_eq!(std::fs::read(&exe).unwrap(), b"version vieja");
        assert!(!sibling(&exe, ".old").exists() && !sibling(&exe, ".new").exists());
    }

    #[test]
    fn follows_a_renamed_repository_only_inside_the_api() {
        let fake = Fake::new("v9.0.0");
        let source = Source::new(None, Some("t".into()));
        let old = format!("https://api.github.com/repos/{REPO}/releases/latest");
        let moved_to = |target: &'static str| {
            let (fake, old) = (&fake, &old);
            move |url: &str, headers: &[(&str, String)], max: usize| match url {
                _ if url == old => Ok(Response { status: 301, body: Vec::new(), location: Some(target.to_string()) }),
                "https://api.github.com/repositories/7/releases/latest" => fake.fetch(old, headers, max),
                _ => panic!("no debería preguntar a {url}"),
            }
        };
        let found = latest(&source, &moved_to("https://api.github.com/repositories/7/releases/latest"));
        assert!(matches!(found, Ok(Some(_))));
        // Fuera de la API no se va: el token iría detrás.
        assert!(latest(&source, &moved_to("https://example.com/releases/latest")).is_err());
    }

    #[test]
    fn a_private_repository_asks_for_a_token() {
        let missing = |_: &str, _: &[(&str, String)], _: usize| Ok(Response { status: 404, body: Vec::new(), location: None });
        let exe = temp_exe("privado");
        let status = run(&Source::new(None, None), &v("0.1.0"), true, &exe, &missing, &|_| {});
        assert!(status.phase == Phase::Failed && status.needs_token);
        // Con un token que no alcanza al repositorio, GitHub responde igual: se dice, no se calla.
        let source = Source::new(None, Some("t".into()));
        let status = run(&source, &v("0.1.0"), true, &exe, &missing, &|_| {});
        assert!(status.phase == Phase::Failed && status.needs_token && status.error.unwrap().contains("acceso"));
        // Si el repositorio sí se ve, es que aún no hay versiones.
        let empty = |url: &str, _: &[(&str, String)], _: usize| {
            Ok(Response { status: if url.ends_with(REPO) { 200 } else { 404 }, body: Vec::new(), location: None })
        };
        let status = run(&source, &v("0.1.0"), true, &exe, &empty, &|_| {});
        assert!(status.phase == Phase::UpToDate && status.latest.is_none());
    }

    #[test]
    fn a_second_update_works_while_the_old_version_is_still_in_use() {
        let exe = temp_exe("segunda");
        // Un `.old` que no se deja borrar ni pisar, como un programa en marcha en Windows.
        let busy = sibling(&exe, ".old");
        std::fs::create_dir_all(busy.join("en-uso")).unwrap();
        install(b"version nueva", &exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"version nueva");
        assert_eq!(std::fs::read(sibling(&exe, ".old1")).unwrap(), b"version vieja");
        assert!(busy.is_dir());
        clean_leftovers(&exe);
        assert!(!sibling(&exe, ".old1").exists() && exe.exists());
    }

    #[test]
    fn copying_itself_replaces_whatever_was_there() {
        let from = temp_exe("copia");
        let to = from.parent().unwrap().join("Programs/LightDesktop.exe");
        put(&from, &to).unwrap();
        put(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"version vieja");
        assert!(!sibling(&to, ".old").exists(), "igual: no se toca");
        std::fs::write(&from, b"version nueva").unwrap();
        put(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"version nueva");
        assert_eq!(std::fs::read(sibling(&to, ".old")).unwrap(), b"version vieja");
    }

    #[test]
    fn an_installed_version_stays_ready_after_later_checks() {
        for phase in [Phase::UpToDate, Phase::Failed] {
            let mut status = Status { phase, error: Some("sin red".into()), needs_token: true, ..Default::default() };
            status.keep_pending(Some("0.2.0"));
            assert!(status.phase == Phase::Ready && status.latest.as_deref() == Some("0.2.0") && status.error.is_none() && !status.needs_token);
        }
        // Sin nada pendiente, o con otra más nueva, se queda como estaba.
        let mut status = Status { phase: Phase::Failed, ..Default::default() };
        status.keep_pending(None);
        assert_eq!(status.phase, Phase::Failed);
        let mut status = Status { phase: Phase::Available, latest: Some("0.3.0".into()), ..Default::default() };
        status.keep_pending(Some("0.2.0"));
        assert!(status.phase == Phase::Available && status.latest.as_deref() == Some("0.3.0"));
    }

    #[test]
    fn refuses_files_outside_github_and_insecure_redirects() {
        let source = Source::new(None, Some("secreto".into()));
        let never = |url: &str, _: &[(&str, String)], _: usize| -> Result<Response, String> { panic!("no debería pedirse {url}") };
        let foreign = Asset { name: "LightDesktop.exe".into(), url: "https://api.github.com.evil.example/x".into(), size: 10 };
        assert!(download(&source, &foreign, 100, &never).is_err());
        let asset = Asset { name: "LightDesktop.exe".into(), url: "https://api.github.com/repos/a/b/releases/assets/1".into(), size: 10 };
        let insecure = |_: &str, _: &[(&str, String)], _: usize| Ok(Response { status: 302, body: Vec::new(), location: Some("http://example.com/x".into()) });
        assert!(download(&source, &asset, 100, &insecure).unwrap_err().contains("no segura"));
        // El servidor de pruebas solo vale si es este mismo equipo.
        assert_eq!(Source::new(Some("http://127.0.0.1:9000/".into()), None).api, "http://127.0.0.1:9000");
        assert_eq!(Source::new(Some("http://example.com".into()), None).api, GITHUB_API);
        assert_eq!(Source::new(Some("https://127.0.0.1.example.com".into()), None).api, GITHUB_API);
        assert_eq!(Source::new(Some("http://127.0.0.1:80@example.com/".into()), None).api, GITHUB_API);
        assert_eq!(split_url("https://api.github.com/repos/a/b?x=1"), Some((true, "api.github.com".into(), 443, "/repos/a/b?x=1".into())));
        assert_eq!(split_url("http://127.0.0.1:8123"), Some((false, "127.0.0.1".into(), 8123, "/".into())));
        assert!(split_url("ftp://x/y").is_none() && split_url("https://").is_none());
    }
}
