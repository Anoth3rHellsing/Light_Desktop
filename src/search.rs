//! Lo que encuentra el buscador del Director además de las aplicaciones: páginas de Ajustes,
//! documentos recientes, archivos y, si lo escrito es una ruta, una dirección o un comando, abrirlo.
//!
//! Los archivos salen del índice de Windows (rápido y ya hecho). Si está apagado, se miran a mano
//! las carpetas del usuario, con un límite de tiempo y de profundidad.

use crate::apps::{close_score, normalize};
use crate::ui::settings::Section;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Run,
    /// Apagar, reiniciar y demás: abre su menú, no lo hace.
    Power,
    /// Una sección de los Ajustes de LightDesktop.
    Own,
    Setting,
    Recent,
    File,
    Folder,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Run => "Abrir",
            Kind::Power => "Energía",
            Kind::Own => "LightDesktop",
            Kind::Setting => "Ajustes de Windows",
            Kind::Recent => "Reciente",
            Kind::File => "Archivo",
            Kind::Folder => "Carpeta",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    /// Ruta, dirección o programa.
    pub target: String,
    pub args: String,
}

/// Lo que se ve ahora mismo en el buscador.
#[derive(Default)]
pub struct View {
    pub query: String,
    pub hits: Vec<Hit>,
    pub busy: bool,
}

const MAX_SETTINGS: usize = 6;
const MAX_RECENT: usize = 5;
const MAX_FILES: usize = 20;

/// Nombre, otras formas de buscarlo y página de `ms-settings:`.
const SETTINGS: &[(&str, &str, &str)] = &[
    ("Pantalla", "resolucion escala brillo monitor hdr luz nocturna", "display"),
    ("Gráficos", "gpu tarjeta grafica rendimiento juegos", "display-advancedgraphics"),
    ("Sonido", "volumen altavoces microfono auriculares audio", "sound"),
    ("Volumen por aplicación", "mezclador audio sonido", "apps-volume"),
    ("Notificaciones", "avisos no molestar", "notifications"),
    ("Energía y suspensión", "bateria apagar pantalla suspender", "powersleep"),
    ("Almacenamiento", "disco espacio limpiar", "storagesense"),
    ("Multitarea", "acoplar ventanas alt tab escritorios", "multitasking"),
    ("Portapapeles", "copiar pegar historial", "clipboard"),
    ("Escritorio remoto", "rdp conectar", "remotedesktop"),
    ("Acerca de este equipo", "sistema version windows especificaciones nombre", "about"),
    ("Bluetooth y dispositivos", "emparejar mando auriculares", "bluetooth"),
    ("Impresoras y escáneres", "imprimir", "printers"),
    ("Ratón", "puntero cursor velocidad", "mousetouchpad"),
    ("Panel táctil", "touchpad gestos", "devices-touchpad"),
    ("Escritura", "teclado autocorreccion", "typing"),
    ("Reproducción automática", "usb tarjeta autoplay", "autoplay"),
    ("Red e Internet", "conexion estado", "network"),
    ("Wi-Fi", "wifi inalambrica red", "network-wifi"),
    ("Ethernet", "cable red ip dns", "network-ethernet"),
    ("VPN", "red privada", "network-vpn"),
    ("Proxy", "red", "network-proxy"),
    ("Modo avión", "bluetooth wifi apagar", "network-airplanemode"),
    ("Zona con cobertura inalámbrica", "compartir internet hotspot", "network-mobilehotspot"),
    ("Fondo de pantalla", "personalizacion imagen", "personalization-background"),
    ("Colores", "tema oscuro claro acento", "colors"),
    ("Temas", "personalizacion apariencia", "themes"),
    ("Pantalla de bloqueo", "salvapantallas", "lockscreen"),
    ("Barra de tareas", "iconos", "taskbar"),
    ("Fuentes", "tipografia letra", "fonts"),
    ("Aplicaciones instaladas", "desinstalar programas quitar", "appsfeatures"),
    ("Aplicaciones predeterminadas", "navegador abrir con", "defaultapps"),
    ("Características opcionales", "componentes", "optionalfeatures"),
    ("Aplicaciones de inicio", "arranque autoarranque", "startupapps"),
    ("Tu información", "cuenta usuario foto", "yourinfo"),
    ("Opciones de inicio de sesión", "pin contraseña huella hello", "signinoptions"),
    ("Otros usuarios", "familia cuentas", "otherusers"),
    ("Fecha y hora", "reloj zona horaria", "dateandtime"),
    ("Idioma y región", "teclado formato", "regionlanguage"),
    ("Modo de juego", "gaming", "gaming-gamemode"),
    ("Barra de juego", "game bar xbox grabar", "gaming-gamebar"),
    ("Accesibilidad", "facilidad de acceso", "easeofaccess"),
    ("Tamaño del texto", "letra grande accesibilidad", "easeofaccess-display"),
    ("Privacidad y seguridad", "permisos", "privacy"),
    ("Permisos del micrófono", "privacidad", "privacy-microphone"),
    ("Permisos de la cámara", "privacidad webcam", "privacy-webcam"),
    ("Seguridad de Windows", "antivirus defender", "windowsdefender"),
    ("Windows Update", "actualizar actualizaciones", "windowsupdate"),
    ("Recuperación", "restablecer reiniciar formatear", "recovery"),
    ("Activación", "licencia clave", "activation"),
    ("Buscar mi dispositivo", "perdido robado", "findmydevice"),
    ("Programadores", "desarrollador modo", "developers"),
];

/// Lo de LightDesktop: nombre, otras formas de buscarlo y sección de sus Ajustes.
const OWN: &[(&str, &str, Section)] = &[
    ("Estilo y color de acento", "apariencia tema lumen cristal grafito oscuro", Section::Look),
    ("Fondo dinámico", "pantalla imagen animado movimiento aurora relieve", Section::Look),
    ("Barra de LightDesktop", "posicion arriba abajo alto bandeja iconos ventanas", Section::Bar),
    ("Escritorio y widgets", "reloj iconos fps", Section::Desktop),
    ("Atajos de teclado", "tecla windows portapapeles historial idioma", Section::Keyboard),
    ("Rendimiento y LowEnd", "lento modesto consumo juego medir gpu", Section::Performance),
    ("Agentes y MCP", "claude servidor puerto token", Section::Agents),
    ("Iniciar con Windows", "arranque inicio instalar autoarranque", Section::Startup),
    ("Actualizaciones y novedades", "actualizar version nuevo", Section::Startup),
    ("Salir de LightDesktop", "cerrar quitar desinstalar", Section::Quit),
];

/// ¿Empieza alguna palabra del texto por cada palabra buscada? Las dos cosas, ya normalizadas.
fn matches(text: &str, query: &str) -> bool {
    !query.is_empty() && query.split(' ').all(|wanted| text.split(' ').any(|word| word.starts_with(wanted)))
}

/// Lo que encaja de una tabla, primero lo que lo hace por su nombre. Si no hay nada, lo que se
/// parezca: «volmen» también encuentra Volumen.
fn pick<T>(table: impl Iterator<Item = (&'static str, &'static str, T)> + Clone, query: &str) -> Vec<(&'static str, T)> {
    let query = normalize(query);
    if query.chars().count() < 2 {
        return Vec::new();
    }
    let find = |fits: &dyn Fn(&str) -> bool| {
        let mut found: Vec<(bool, &'static str, T)> = table
            .clone()
            .filter_map(|(name, words, extra)| {
                let own = normalize(name);
                let by_name = fits(&own);
                (by_name || fits(&format!("{own} {}", normalize(words)))).then_some((!by_name, name, extra))
            })
            .collect();
        found.sort_by_key(|(by_words, ..)| *by_words);
        found.into_iter().map(|(_, name, extra)| (name, extra)).collect::<Vec<_>>()
    };
    let exact = find(&|text| matches(text, &query));
    if exact.is_empty() { find(&|text| close_score(text, &query) > 0) } else { exact }
}

/// Páginas de Ajustes de Windows que encajan.
pub fn settings(query: &str) -> Vec<Hit> {
    // Como shell solo se ofrecen las que tienen un panel clásico: las demás no se abrirían.
    let pages = SETTINGS.iter().copied().filter(|(_, _, page)| !crate::platform::is_shell() || crate::platform::classic_panel(&format!("ms-settings:{page}")).is_some());
    let hit = |(name, page): (&str, &str)| Hit { kind: Kind::Setting, title: name.to_string(), detail: String::new(), target: format!("ms-settings:{page}"), args: String::new() };
    pick(pages, query).into_iter().map(hit).take(MAX_SETTINGS).collect()
}

/// Apagar, reiniciar, bloquear… si se escribe al menos su principio.
fn power(query: &str) -> impl Iterator<Item = Hit> {
    use crate::platform::PowerAction;
    let query = normalize(query);
    let words = |action| match action {
        PowerAction::Lock => "bloquear pantalla",
        PowerAction::SignOut => "cerrar sesion",
        PowerAction::Sleep => "suspender dormir",
        PowerAction::Hibernate => "hibernar",
        PowerAction::Restart => "reiniciar equipo ordenador pc",
        PowerAction::ShutDown => "apagar equipo ordenador pc",
    };
    let wanted = move |action: &PowerAction| query.chars().count() >= 4 && matches(words(*action), &query);
    crate::platform::power_available().into_iter().filter(wanted).map(|action| Hit {
        kind: Kind::Power,
        title: action.label().to_string(),
        detail: if action.needs_hold() { "Abre el menú: ahí se mantiene pulsado" } else { "Abre el menú de sesión y energía" }.to_string(),
        target: action.id().to_string(),
        args: String::new(),
    })
}

/// Lo que se sabe al momento, sin tocar el disco: energía, los Ajustes de LightDesktop y los de Windows.
pub fn instant(query: &str) -> Vec<Hit> {
    let own = pick(OWN.iter().copied(), query).into_iter().take(3).map(|(name, section)| Hit {
        kind: Kind::Own,
        title: name.to_string(),
        detail: format!("Ajustes › {}", section.label()),
        target: section.label().to_string(),
        args: String::new(),
    });
    power(query).chain(own).chain(settings(query)).collect()
}

/// Si lo escrito es una dirección, una ruta que existe o un programa del sistema, abrirlo tal cual.
fn run(text: &str) -> Option<Hit> {
    let text = text.trim();
    let hit = |detail: &str, target: &str, args: &str| {
        Some(Hit { kind: Kind::Run, title: text.to_string(), detail: detail.to_string(), target: target.to_string(), args: args.to_string() })
    };
    let lower = text.to_lowercase();
    if (lower.starts_with("https://") || lower.starts_with("http://")) && !text.contains(' ') {
        return hit("Dirección web", text, "");
    }
    if lower.starts_with("www.") && !text.contains(' ') {
        return hit("Dirección web", &format!("https://{text}"), "");
    }
    let path = text.trim_matches('"');
    // Una ruta de red se ofrece sin comprobarla: preguntar por ella ya conectaría con el otro equipo.
    if path.len() > 3 && path.starts_with("\\\\") {
        return hit("Carpeta de red", path, "");
    }
    if Path::new(path).is_absolute() && Path::new(path).exists() {
        return hit("Ruta", path, "");
    }
    let (program, args) = text.split_once(' ').unwrap_or((text, ""));
    let program = find_program(program)?;
    hit("Comando", &program.to_string_lossy(), args.trim())
}

/// Un programa del PATH, por su nombre. Solo nombres sueltos: nada de rutas relativas.
fn find_program(name: &str) -> Option<PathBuf> {
    if name.len() < 2 || !name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '+')) {
        return None;
    }
    let known = ["exe", "cmd", "bat", "com", "msc", "cpl"];
    let has_extension = Path::new(name).extension().map_or(false, |e| known.contains(&e.to_string_lossy().to_lowercase().as_str()));
    for dir in std::env::split_paths(&std::env::var_os("PATH")?).filter(|dir| dir.is_absolute()) {
        if has_extension {
            let file = dir.join(name);
            if file.is_file() {
                return Some(file);
            }
        } else if let Some(file) = known.iter().map(|e| dir.join(format!("{name}.{e}"))).find(|file| file.is_file()) {
            return Some(file);
        }
    }
    None
}

/// Documentos abiertos hace poco: Windows deja un acceso directo de cada uno.
fn recent(folder: &Path, query: &str) -> Vec<Hit> {
    let mut found: Vec<(std::time::SystemTime, Hit)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.extension().map_or(false, |e| e.eq_ignore_ascii_case("lnk")) {
                return None;
            }
            let title = path.file_stem()?.to_string_lossy().to_string();
            // Las páginas de Ajustes y otras direcciones también dejan rastro aquí.
            if title.contains("ms-") || !matches(&normalize(&title), query) {
                return None;
            }
            let when = entry.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            Some((when, Hit { kind: Kind::Recent, title, detail: "Abierto hace poco".into(), target: path.to_string_lossy().to_string(), args: String::new() }))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, hit)| hit).take(MAX_RECENT).collect()
}

fn file_hit(path: &Path, is_dir: bool) -> Option<Hit> {
    Some(Hit {
        kind: if is_dir { Kind::Folder } else { Kind::File },
        title: path.file_name()?.to_string_lossy().to_string(),
        detail: path.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
        target: path.to_string_lossy().to_string(),
        args: String::new(),
    })
}

/// Recorre unas carpetas nivel a nivel: lo que está más a mano sale antes.
fn walk(roots: Vec<PathBuf>, query: &str, limit: Duration, stop: &dyn Fn() -> bool) -> Vec<Hit> {
    let start = Instant::now();
    let mut pending: std::collections::VecDeque<(PathBuf, u8)> = roots.into_iter().map(|r| (r, 0)).collect();
    let mut found = Vec::new();
    while let Some((dir, depth)) = pending.pop_front() {
        if start.elapsed() > limit || stop() {
            break;
        }
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            // `file_type` no sigue los enlaces: así no hay vueltas infinitas.
            let is_dir = entry.file_type().map_or(false, |t| t.is_dir());
            if name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            if matches(&normalize(&name), query) {
                found.extend(file_hit(&entry.path(), is_dir));
                if found.len() >= MAX_FILES {
                    return found;
                }
            }
            if is_dir && depth < 4 && name != "node_modules" {
                pending.push_back((entry.path(), depth + 1));
            }
        }
    }
    found
}

pub struct Found {
    pub hits: Vec<Hit>,
    /// De dónde han salido los archivos: `None`, del índice; si no, por qué no se pudo usar.
    pub index_error: Option<String>,
}

/// La búsqueda completa. Toca el disco: nunca desde el hilo de la interfaz.
pub fn find(text: &str, stop: &dyn Fn() -> bool) -> Found {
    let mut hits: Vec<Hit> = run(text).into_iter().collect();
    hits.extend(instant(text));
    let normalized = normalize(text);
    let query = normalized.trim();
    let mut index_error = None;
    if query.chars().count() >= 2 && !stop() {
        if let Some(folder) = crate::platform::recent_folder() {
            hits.extend(recent(&folder, query));
        }
        let words: Vec<String> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect();
        let files = match crate::platform::search_index(&words, MAX_FILES) {
            Ok(paths) => paths.iter().filter_map(|(path, is_dir)| file_hit(Path::new(path), *is_dir)).collect(),
            Err(err) => {
                index_error = Some(err);
                walk(crate::platform::user_folders(), query, Duration::from_millis(1500), stop)
            }
        };
        hits.extend(files);
    }
    Found { hits, index_error }
}

/// Abre lo que está fuera de LightDesktop; una sección suya (`Kind::Own`) la enseña el Director.
pub fn open(hit: &Hit) -> bool {
    crate::platform::open_with_args(&hit.target, &hit.args)
}

/// `--search <texto>`: lo mismo que el buscador, por consola.
pub fn report(text: &str) -> serde_json::Value {
    let start = Instant::now();
    let found = find(text, &|| false);
    serde_json::json!({
        "query": text,
        "ms": start.elapsed().as_millis() as u64,
        "index": found.index_error.is_none(),
        "index_error": found.index_error,
        "hits": found.hits.iter().map(|h| serde_json::json!({ "kind": h.kind.label(), "title": h.title, "detail": h.detail, "target": h.target })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_words_offer_the_menu_first() {
        let first = |query: &str| instant(query).first().map(|hit| (hit.kind, hit.target.clone()));
        assert_eq!(first("apagar"), Some((Kind::Power, "shut_down".into())));
        assert_eq!(first("apagar el equipo").map(|(kind, _)| kind), None);
        assert_eq!(first("reiniciar"), Some((Kind::Power, "restart".into())));
        assert_eq!(first("cerrar sesión"), Some((Kind::Power, "sign_out".into())));
        // Dos letras no bastan, y lo demás sigue como estaba.
        assert!(instant("re").iter().all(|hit| hit.kind != Kind::Power));
        assert!(instant("pantalla").iter().any(|hit| hit.kind == Kind::Setting));
    }

    #[test]
    fn settings_are_found_by_name_and_by_other_words() {
        assert_eq!(settings("pantalla")[0].title, "Pantalla");
        assert_eq!(settings("gráf")[0].target, "ms-settings:display-advancedgraphics");
        assert!(settings("desinstalar").iter().any(|h| h.title == "Aplicaciones instaladas"));
        assert_eq!(settings("windows upd").len(), 1);
        assert!(settings("p").is_empty(), "una letra encajaría con media lista");
        assert!(settings("zzz").is_empty());
        assert_eq!(settings("sonodo")[0].title, "Sonido");
        assert_eq!(instant("fondo din")[0].kind, Kind::Own);
        assert_eq!(instant("novedades")[0].detail, "Ajustes › Inicio y actualizaciones");
    }

    #[test]
    fn addresses_are_offered_and_plain_words_are_not() {
        assert_eq!(run("www.rust-lang.org").unwrap().target, "https://www.rust-lang.org");
        assert_eq!(run("https://github.com").unwrap().detail, "Dirección web");
        assert_eq!(run("\\\\nas\\fotos").unwrap().detail, "Carpeta de red");
        assert!(run("una palabra cualquiera").is_none());
        assert!(run("..\\algo").is_none());
        assert!(run("no-existe-este-programa --x").is_none());
    }

    #[test]
    fn walks_folders_from_the_nearest_and_stops() {
        let root = std::env::temp_dir().join(format!("ld-search-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Trabajo/2026")).unwrap();
        std::fs::write(root.join("Trabajo/2026/Factura enero.pdf"), "x").unwrap();
        std::fs::write(root.join("factura.txt"), "x").unwrap();
        std::fs::write(root.join(".factura-oculta"), "x").unwrap();
        let titles = |hits: Vec<Hit>| hits.into_iter().map(|h| h.title).collect::<Vec<_>>();
        let limit = Duration::from_secs(5);
        assert_eq!(titles(walk(vec![root.clone()], "factura", limit, &|| false)), ["factura.txt", "Factura enero.pdf"]);
        assert_eq!(titles(walk(vec![root.clone()], "enero fact", limit, &|| false)), ["Factura enero.pdf"]);
        assert!(walk(vec![root.clone()], "factura", limit, &|| true).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}
