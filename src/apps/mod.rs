//! Catálogo de aplicaciones: modelo, categorías y fusión de lo que devuelve el escaneo.

pub mod categorize;
pub mod games;
pub mod identity;
pub mod stores;

use crate::config::AppsConfig;
use serde::Serialize;
use std::collections::HashMap;

pub struct Category {
    pub id: &'static str,
    pub name: &'static str,
    pub tagline: &'static str,
    pub color: [u8; 3],
    /// Dos letras para el sello de la categoría.
    pub sigil: &'static str,
}

pub const CATEGORIES: &[Category] = &[
    Category { id: "work", name: "Trabajo", tagline: "Ofimática, reuniones y empresa", color: [0x5B, 0x9D, 0xFF], sigil: "TR" },
    Category { id: "productivity", name: "Productividad", tagline: "Notas, tareas y utilidades", color: [0x6E, 0xE7, 0xD0], sigil: "PR" },
    Category { id: "ai", name: "IA", tagline: "Asistentes y modelos", color: [0xC4, 0x9B, 0xFF], sigil: "IA" },
    Category { id: "dev", name: "Desarrollo", tagline: "Código, terminales y datos", color: [0xF5, 0xB8, 0x4B], sigil: "DV" },
    Category { id: "games", name: "Juegos", tagline: "Biblioteca y lanzadores", color: [0xFF, 0x7A, 0x6B], sigil: "JG" },
    Category { id: "creative", name: "Creatividad", tagline: "Diseño, vídeo y audio", color: [0xFF, 0x8F, 0xC7], sigil: "CR" },
    Category { id: "internet", name: "Internet", tagline: "Navegadores y mensajería", color: [0x7F, 0xD4, 0xFF], sigil: "IN" },
    Category { id: "system", name: "Sistema", tagline: "Ajustes, drivers y mantenimiento", color: [0x9A, 0xA7, 0xB8], sigil: "SI" },
    Category { id: "other", name: "Otros", tagline: "Sin clasificar todavía", color: [0x78, 0x82, 0x92], sigil: "OT" },
];

pub fn category(id: &str) -> &'static Category {
    CATEGORIES.iter().find(|c| c.id == id).unwrap_or(&CATEGORIES[CATEGORIES.len() - 1])
}

pub fn category_exists(id: &str) -> bool {
    CATEGORIES.iter().any(|c| c.id == id)
}

/// Acepta el id ("games") o el nombre visible ("Juegos"), sin distinguir mayúsculas.
pub fn resolve_category(text: &str) -> Option<&'static Category> {
    let t = text.trim().to_lowercase();
    CATEGORIES.iter().find(|c| c.id == t || c.name.to_lowercase() == t)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    StartMenu,
    Store,
    Steam,
    Epic,
    Demo,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::StartMenu => "Menú Inicio",
            Source::Store => "Microsoft Store",
            Source::Steam => "Steam",
            Source::Epic => "Epic Games",
            Source::Demo => "Demostración",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// Elemento de `shell:AppsFolder` (AUMID o nombre de análisis del shell).
    AppsFolder(String),
    /// Ruta a un .lnk, .exe o documento.
    Path(String),
    /// Protocolo: steam://, com.epicgames.launcher://…
    Url(String),
    /// Another's Toolbox, que va dentro de LightDesktop (ver `toolkit.rs`).
    Toolkit,
}

/// `native_id` de las aplicaciones de la Microsoft Store cuya ventana dibuja Explorer.
pub const DRAWN_BY_EXPLORER: &str = "uwp";
/// La Configuración de Windows, la única de ellas con sustituto (los paneles clásicos).
pub const WINDOWS_SETTINGS: &str = "windows.immersivecontrolpanel_";

/// Lo que produce el escaneo, antes de clasificar.
#[derive(Clone, Debug)]
pub struct RawApp {
    pub name: String,
    pub launch: Launch,
    /// Ruta del ejecutable real si se conoce (ayuda a clasificar).
    pub target: String,
    /// Subcarpeta del menú Inicio, si la hay.
    pub folder: String,
    pub source: Source,
    /// Clave con la que se pide el icono al shell.
    pub icon_key: String,
    /// Identificador propio de la fuente (appid de Steam, etc.).
    pub native_id: String,
}

#[derive(Clone, Debug)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub launch: Launch,
    pub target: String,
    pub folder: String,
    pub source: Source,
    pub icon_key: String,
    pub auto_category: &'static str,
    /// Desinstaladores, léame, enlaces web… se ocultan por defecto.
    pub noise: bool,
    pub search_key: String,
    /// Su ventana la dibuja Explorer: sin él (modo shell) no llega a verse.
    pub needs_explorer: bool,
}

impl AppEntry {
    pub fn category<'a>(&'a self, cfg: &'a AppsConfig) -> &'a str {
        match cfg.overrides.get(&self.id) {
            Some(cat) if category_exists(cat) => cat.as_str(),
            _ => self.auto_category,
        }
    }

    /// Qué pasa con ella en modo shell, si es que pasa algo.
    pub fn without_explorer(&self) -> Option<&'static str> {
        match &self.launch {
            Launch::AppsFolder(id) if id.to_ascii_lowercase().starts_with(WINDOWS_SETTINGS) => Some("Sin Explorer no se abre: en su lugar sale el Panel de control."),
            _ if self.needs_explorer => Some("Su ventana la pone Explorer, así que en modo shell no llega a aparecer."),
            _ => None,
        }
    }

    pub fn visible(&self, cfg: &AppsConfig) -> bool {
        !self.noise && !cfg.hidden.contains(&self.id)
    }
}

#[derive(Default)]
pub struct Catalog {
    pub apps: Vec<AppEntry>,
    pub scanning: bool,
    pub scans: u32,
    pub last_scan_ms: u128,
    index: HashMap<String, usize>,
}

impl Catalog {
    pub fn get(&self, id: &str) -> Option<&AppEntry> {
        self.index.get(id).and_then(|&i| self.apps.get(i))
    }

    /// Busca por id exacto o, si no, por nombre (sin distinguir mayúsculas ni acentos).
    pub fn find(&self, text: &str) -> Option<&AppEntry> {
        if let Some(app) = self.get(text) {
            return Some(app);
        }
        let key = normalize(text);
        self.apps
            .iter()
            .find(|a| a.search_key == key)
            .or_else(|| self.apps.iter().find(|a| !key.is_empty() && a.search_key.contains(&key)))
    }

    /// La que tiene ese identificador en `shell:AppsFolder`.
    pub fn with_id(&self, id: &str) -> Option<&AppEntry> {
        self.apps.iter().find(|app| !id.is_empty() && matches!(&app.launch, Launch::AppsFolder(own) if own.eq_ignore_ascii_case(id)))
    }

    /// La de un programa, por su ruta. Con los juegos de una tienda, que solo dicen su carpeta, vale
    /// estar en ella.
    pub fn by_exe(&self, exe: &str) -> Option<&AppEntry> {
        let exe = exe.to_lowercase();
        let (folder, name) = exe.rsplit_once('\\').unwrap_or(("", &exe));
        match name {
            "" => return None,
            "explorer.exe" => return self.with_id("Microsoft.Windows.Explorer"),
            _ => {}
        }
        // Varias entradas pueden abrir el mismo programa: la del nombre más corto es la suya.
        let same = self.apps.iter().filter(|app| app.target.to_lowercase() == exe).min_by_key(|app| (app.noise, app.name.len()));
        same.or_else(|| {
            let inside = |dir: &str| !dir.is_empty() && format!("{folder}\\").starts_with(&format!("{}\\", dir.to_lowercase().trim_end_matches('\\')));
            self.apps.iter().find(|app| matches!(app.source, Source::Steam | Source::Epic) && inside(&app.target))
        })
    }

    /// La aplicación a la que pertenece un programa ("Code.exe", "Code"), si está en el catálogo.
    pub fn by_program(&self, exe: &str) -> Option<&AppEntry> {
        let name = crate::system::usage::pretty_exe(exe);
        if name.is_empty() {
            return None;
        }
        let key = normalize(&name);
        self.apps
            .iter()
            .find(|a| {
                let file = a.target.rsplit(['\\', '/']).next().unwrap_or_default();
                file.get(..name.len()).is_some_and(|stem| stem.eq_ignore_ascii_case(&name)) && matches!(file.get(name.len()..), Some("" | ".exe" | ".EXE"))
            })
            .or_else(|| self.apps.iter().find(|a| !key.is_empty() && a.search_key == key))
    }

    pub fn replace(&mut self, apps: Vec<AppEntry>) {
        self.index = apps.iter().enumerate().map(|(i, a)| (a.id.clone(), i)).collect();
        self.apps = apps;
    }

    pub fn count_in(&self, cfg: &AppsConfig, category_id: &str) -> usize {
        self.apps.iter().filter(|a| a.visible(cfg) && a.category(cfg) == category_id).count()
    }

    pub fn visible_count(&self, cfg: &AppsConfig) -> usize {
        self.apps.iter().filter(|a| a.visible(cfg)).count()
    }
}

/// Minúsculas, sin acentos y solo alfanuméricos separados por un espacio.
pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_space = true;
    for ch in text.chars().flat_map(|c| c.to_lowercase()) {
        let ch = match ch {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            other => other,
        };
        if ch.is_alphanumeric() || ch == '+' || ch == '#' {
            out.push(ch);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

fn slug(text: &str) -> String {
    normalize(text).replace(' ', "-")
}

fn source_rank(source: Source) -> u8 {
    match source {
        Source::Steam | Source::Epic => 3,
        Source::Store => 2,
        Source::StartMenu => 1,
        Source::Demo => 0,
    }
}

/// Fusiona duplicados (mismo nombre desde varias fuentes), clasifica y ordena.
pub fn build_catalog(raw: Vec<RawApp>) -> Vec<AppEntry> {
    let mut by_name: HashMap<String, RawApp> = HashMap::new();
    let mut order: Vec<String> = Vec::new();

    for app in raw {
        let key = normalize(&app.name);
        if key.is_empty() {
            continue;
        }
        match by_name.get_mut(&key) {
            None => {
                order.push(key.clone());
                by_name.insert(key, app);
            }
            Some(existing) => {
                // Nos quedamos con la fuente más específica, pero sin perder la ruta real ni la carpeta.
                let (mut keep, other) = if source_rank(app.source) > source_rank(existing.source) {
                    (app, existing.clone())
                } else {
                    (existing.clone(), app)
                };
                if keep.target.is_empty() {
                    keep.target = other.target;
                }
                if keep.folder.is_empty() {
                    keep.folder = other.folder;
                }
                if keep.icon_key.is_empty() {
                    keep.icon_key = other.icon_key;
                }
                *existing = keep;
            }
        }
    }

    let mut apps: Vec<AppEntry> = order
        .into_iter()
        .filter_map(|key| by_name.remove(&key).map(|raw| (key, raw)))
        .map(|(key, raw)| {
            let id = match raw.source {
                Source::Steam => format!("steam:{}", raw.native_id),
                Source::Epic => format!("epic:{}", slug(&raw.native_id)),
                _ => format!("app:{}", slug(&raw.name)),
            };
            let auto_category = categorize::categorize(&raw.name, &raw.target, &raw.folder, raw.source);
            let noise = categorize::is_noise(&raw.name, &raw.target);
            AppEntry {
                id,
                name: raw.name,
                launch: raw.launch,
                target: raw.target,
                folder: raw.folder,
                source: raw.source,
                icon_key: raw.icon_key,
                auto_category,
                noise,
                search_key: key,
                needs_explorer: raw.source != Source::Steam && raw.source != Source::Epic && raw.native_id == DRAWN_BY_EXPLORER,
            }
        })
        .collect();

    apps.sort_by(|a, b| a.search_key.cmp(&b.search_key));
    apps
}

/// Puntuación de búsqueda: 0 = no coincide. Prefijo > inicio de palabra > subcadena.
pub fn match_score(app: &AppEntry, query_norm: &str) -> u32 {
    key_score(&app.search_key, query_norm)
}

pub fn key_score(key: &str, query_norm: &str) -> u32 {
    if query_norm.is_empty() {
        return 1;
    }
    if key == query_norm {
        return 1000;
    }
    if key.starts_with(query_norm) {
        return 800;
    }
    if key.split(' ').any(|w| w.starts_with(query_norm)) {
        return 600;
    }
    if key.contains(query_norm) {
        return 400;
    }
    // Las palabras, en cualquier orden: "code visual".
    if query_norm.contains(' ') && query_norm.split(' ').all(|q| key.split(' ').any(|w| w.starts_with(q))) {
        return 350;
    }
    // Iniciales: "vsc" -> "visual studio code".
    let initials: String = key.split(' ').filter_map(|w| w.chars().next()).collect();
    if query_norm.len() >= 2 && initials.starts_with(query_norm) {
        return 300;
    }
    0
}

/// Como `match_score`, pero perdonando erratas: "chrme" encuentra Chrome. Quien busca lo usa solo si
/// no hay nada que encaje bien, para no mezclar parecidos con aciertos. 0 = ni parecido.
pub fn close_score(key: &str, query_norm: &str) -> u32 {
    let mut worst = 0;
    for wanted in query_norm.split(' ').filter(|w| !w.is_empty()) {
        let Some(mistakes) = key.split(' ').filter_map(|word| mistakes(word, wanted)).min() else { return 0 };
        worst = worst.max(mistakes);
    }
    if query_norm.is_empty() { 0 } else { 200 - 50 * worst as u32 }
}

/// Erratas que hay que perdonar para que `wanted` sea el principio de `word`, si no son demasiadas:
/// una desde cuatro letras y dos desde ocho. Una letra de más, de menos, cambiada o dos cruzadas.
fn mistakes(word: &str, wanted: &str) -> Option<usize> {
    let (word, wanted): (Vec<char>, Vec<char>) = (word.chars().collect(), wanted.chars().collect());
    let allowed = match wanted.len() {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    };
    // Solo cuenta el principio de la palabra, que es lo que se teclea.
    let word = &word[..word.len().min(wanted.len() + allowed)];
    let (mut before, mut last): (Vec<usize>, Vec<usize>) = (Vec::new(), (0..=word.len()).collect());
    for (i, a) in wanted.iter().enumerate() {
        let mut row = vec![i + 1];
        for (j, b) in word.iter().enumerate() {
            let mut cost = (last[j] + (a != b) as usize).min(last[j + 1] + 1).min(row[j] + 1);
            if i > 0 && j > 0 && *a == word[j - 1] && wanted[i - 1] == *b {
                cost = cost.min(before[j - 1] + 1);
            }
            row.push(cost);
        }
        before = std::mem::replace(&mut last, row);
    }
    last.into_iter().min().filter(|m| *m <= allowed)
}

pub const DEMO_GAME_DIR: &str = "D:\\SteamLibrary\\steamapps\\common\\ELDEN RING";

/// Lo que trae LightDesktop y Windows no conoce: sale en la Biblioteca y en el buscador.
pub fn built_in() -> RawApp {
    let exe = crate::update::exe_path().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    RawApp {
        name: crate::toolkit::NAME.to_string(),
        launch: Launch::Toolkit,
        target: String::new(),
        folder: String::new(),
        source: Source::StartMenu,
        icon_key: exe,
        native_id: String::new(),
    }
}

/// Catálogo de ejemplo: lo usan la vista previa fuera de Windows, `--demo` y los tests.
pub fn demo_apps() -> Vec<RawApp> {
    const NAMES: &[&str] = &[
        "Word", "Excel", "PowerPoint", "Outlook", "Microsoft Teams", "Slack", "Zoom Workplace", "OneDrive",
        "Adobe Acrobat", "AnyDesk", "Power BI Desktop", "Notion", "Obsidian", "Todoist", "Calculadora",
        "Bloc de notas", "PowerToys (Preview)", "Bitwarden", "Everything", "7-Zip File Manager", "Recortes",
        "Claude", "ChatGPT", "Microsoft Copilot", "LM Studio", "Ollama", "ComfyUI", "Visual Studio Code",
        "Windows Terminal", "Git Bash", "Docker Desktop", "GitHub Desktop", "Postman", "PyCharm 2026.1",
        "DBeaver", "Steam", "Epic Games Launcher", "Xbox", "Minecraft Launcher", "Hades", "Stardew Valley",
        "Elden Ring", "Rocket League", "Blender", "Figma", "OBS Studio", "Spotify", "VLC media player",
        "Adobe Photoshop 2026", "DaVinci Resolve", "Fotos", "Google Chrome", "Microsoft Edge", "Firefox",
        "Discord", "WhatsApp", "Telegram Desktop", "Configuración", "Administrador de tareas",
        "Microsoft Store", "Panel de control de NVIDIA", "Seguridad de Windows", "HWiNFO64",
        "Explorador de archivos", "Uninstall Hades", "Gestor Interno ACME", "Kiosko Almacén",
    ];
    const STORE: &[&str] = &["Calculadora", "Fotos", "Microsoft Store", "Seguridad de Windows"];
    NAMES
        .iter()
        .map(|name| RawApp {
            name: name.to_string(),
            launch: Launch::Path(format!("/demo/{name}")),
            // Un juego con carpeta conocida, para poder simular el modo juego.
            // Y los programas de las ventanas de ejemplo, para que se sepa de quién son.
            target: match *name {
                "Elden Ring" => DEMO_GAME_DIR,
                "Visual Studio Code" => "Code.exe",
                "Word" => "WINWORD.EXE",
                "Excel" => "EXCEL.EXE",
                "Claude" => "claude.exe",
                _ => "",
            }
            .to_string(),
            folder: String::new(),
            source: Source::Demo,
            icon_key: String::new(),
            native_id: if STORE.contains(name) { DRAWN_BY_EXPLORER.to_string() } else { String::new() },
        })
        .collect()
}


#[cfg(test)]
mod tests {
    use super::*;

    fn raw(name: &str, source: Source, target: &str) -> RawApp {
        RawApp {
            name: name.into(),
            launch: Launch::Path(format!("C:\\{name}.lnk")),
            target: target.into(),
            folder: String::new(),
            source,
            icon_key: String::new(),
            native_id: "42".into(),
        }
    }

    #[test]
    fn says_what_does_not_open_without_explorer() {
        let store = |name: &str, id: &str, native: &str| RawApp { launch: Launch::AppsFolder(id.into()), native_id: native.into(), ..raw(name, Source::Store, "") };
        let apps = build_catalog(vec![
            store("Fotos", "Microsoft.Windows.Photos_8wekyb3d8bbwe!App", DRAWN_BY_EXPLORER),
            store("Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", ""),
            store("Configuración", "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", DRAWN_BY_EXPLORER),
            raw("Notepad", Source::StartMenu, ""),
        ]);
        let why = |name: &str| apps.iter().find(|a| a.name == name).unwrap().without_explorer();
        assert!(why("Fotos").unwrap().contains("Explorer") && why("Configuración").unwrap().contains("Panel de control"));
        assert_eq!((why("Terminal"), why("Notepad")), (None, None));
    }

    #[test]
    fn normalize_strips_accents_and_symbols() {
        assert_eq!(normalize("  Configuración (Beta)™ "), "configuracion beta");
        assert_eq!(normalize("Notepad++"), "notepad++");
        assert_eq!(normalize("C# Tools"), "c# tools");
    }

    #[test]
    fn duplicates_merge_and_keep_best_source() {
        let apps = build_catalog(vec![
            raw("Hades", Source::StartMenu, "D:\\SteamLibrary\\steamapps\\common\\Hades\\Hades.exe"),
            raw("HADES", Source::Steam, ""),
            raw("Notion", Source::StartMenu, ""),
        ]);
        assert_eq!(apps.len(), 2);
        let hades = apps.iter().find(|a| a.search_key == "hades").unwrap();
        assert_eq!(hades.source, Source::Steam);
        assert_eq!(hades.id, "steam:42");
        assert!(hades.target.contains("steamapps"), "la ruta de la otra fuente se conserva");
        assert_eq!(hades.auto_category, "games");
    }

    #[test]
    fn overrides_and_hidden_are_respected() {
        let apps = build_catalog(vec![raw("Notion", Source::StartMenu, "")]);
        let mut cfg = AppsConfig::default();
        assert_eq!(apps[0].category(&cfg), "productivity");
        cfg.overrides.insert(apps[0].id.clone(), "work".into());
        assert_eq!(apps[0].category(&cfg), "work");
        cfg.overrides.insert(apps[0].id.clone(), "no-existe".into());
        assert_eq!(apps[0].category(&cfg), "productivity");
        cfg.hidden.insert(apps[0].id.clone());
        assert!(!apps[0].visible(&cfg));
    }

    #[test]
    fn search_ranks_prefix_over_substring() {
        let apps = build_catalog(vec![
            raw("Visual Studio Code", Source::StartMenu, ""),
            raw("Code Compare", Source::StartMenu, ""),
        ]);
        let vsc = apps.iter().find(|a| a.search_key.starts_with("visual")).unwrap();
        let cc = apps.iter().find(|a| a.search_key.starts_with("code")).unwrap();
        assert!(match_score(cc, "code") > match_score(vsc, "code"));
        assert!(match_score(vsc, "vsc") > 0);
        assert_eq!(match_score(vsc, "zzz"), 0);
    }

    #[test]
    fn typos_are_forgiven_but_not_too_much() {
        for (key, query) in [
            ("google chrome", "chrme"),
            ("google chrome", "chorme"),
            ("google chrome", "crome"),
            ("spotify", "spotfy"),
            ("visual studio code", "visaul"),
            ("visual studio code", "studio cdoe"),
            ("adobe photoshop 2026", "fotoshop"),
            ("calculadora", "calculdaro"),
        ] {
            assert!(close_score(key, query) > 0, "{query} → {key}");
        }
        for (key, query) in [("word", "wrd"), ("steam", "spot"), ("excel", "edge"), ("google chrome", "chrme zzzz"), ("obsidian", ""), ("notion", "discord")] {
            assert_eq!(close_score(key, query), 0, "{query} → {key}");
        }
        assert!(close_score("discord", "discrod") > close_score("photoshop", "fotoshop"));
    }

    #[test]
    fn catalog_find_by_id_or_name() {
        let mut catalog = Catalog::default();
        catalog.replace(build_catalog(vec![raw("Visual Studio Code", Source::StartMenu, "")]));
        assert!(catalog.find("app:visual-studio-code").is_some());
        assert!(catalog.find("visual studio CODE").is_some());
        assert!(catalog.find("studio").is_some());
        assert!(catalog.find("gimp").is_none());
    }
}
