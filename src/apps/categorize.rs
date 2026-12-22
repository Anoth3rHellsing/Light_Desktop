//! Clasificación automática por reglas. El usuario (o un agente vía MCP) puede corregirla.

use super::{normalize, Source};

/// Palabras/frases que se buscan como palabras completas en el nombre y la carpeta del menú Inicio.
struct Rule {
    category: &'static str,
    names: &'static [&'static str],
    /// Fragmentos de la ruta del ejecutable (en minúsculas).
    paths: &'static [&'static str],
}

// El orden importa: gana la primera regla que coincide.
const RULES: &[Rule] = &[
    Rule {
        category: "ai",
        names: &[
            "claude", "chatgpt", "copilot", "ollama", "lm studio", "gemini", "perplexity", "gpt4all", "jan",
            "msty", "anythingllm", "comfyui", "stable diffusion", "automatic1111", "invokeai", "fooocus",
            "midjourney", "pinokio", "openai", "mistral", "le chat", "deepseek", "grok", "poe", "whisper",
            "elevenlabs", "open webui", "koboldcpp", "text generation webui", "cherry studio", "windsurf",
            "codex", "aider", "warp ai", "nvidia chatrtx", "chatrtx", "ai toolkit", "foundry local",
        ],
        paths: &["\\ollama\\", "\\lm studio\\", "\\anthropicclaude\\", "\\claude\\", "\\comfyui"],
    },
    Rule {
        category: "games",
        names: &[
            "steam", "epic games launcher", "epic games", "battle net", "riot client", "valorant",
            "league of legends", "minecraft", "minecraft launcher", "xbox", "gog galaxy", "ubisoft connect",
            "ea app", "ea", "origin", "roblox", "roblox player", "roblox studio", "genshin impact", "fortnite",
            "playnite", "itch", "retroarch", "dolphin", "pcsx2", "rpcs3", "yuzu", "ryujinx", "cemu",
            "rockstar games launcher", "geforce now", "amazon games", "heroic", "lutris", "curseforge",
            "overwolf", "game bar", "solitaire", "solitaire collection", "minesweeper", "destiny 2",
            "counter strike 2", "dota 2", "apex legends", "overwatch", "world of warcraft", "hearthstone",
            "diablo", "call of duty", "rocket league", "among us", "stardew valley", "terraria", "hades",
            "elden ring", "cyberpunk 2077", "baldur s gate 3", "the witcher 3", "red dead redemption 2",
            "grand theft auto v", "forza horizon", "halo infinite", "sea of thieves", "starfield",
            "prism launcher", "modrinth app", "playstation", "ps remote play", "parsec", "moonlight",
            "steam link", "nvidia app", "geforce experience",
        ],
        paths: &[
            "\\steamapps\\", "\\epic games\\", "\\riot games\\", "\\xboxgames\\", "\\gog galaxy\\games\\",
            "\\gog games\\", "\\ubisoft game launcher\\games\\", "\\ea games\\", "\\origin games\\",
            "\\battle.net\\", "\\rockstar games\\",
        ],
    },
    Rule {
        category: "dev",
        names: &[
            "visual studio code", "visual studio", "vs code", "vscode", "vscodium", "cursor", "zed",
            "intellij idea", "pycharm", "webstorm", "rider", "clion", "goland", "rustrover", "datagrip",
            "phpstorm", "rubymine", "android studio", "jetbrains toolbox", "fleet", "sublime text",
            "sublime merge", "notepad++", "neovim", "vim", "gvim", "emacs", "git", "git bash", "git gui",
            "git cmd", "github desktop", "gitkraken", "sourcetree", "fork", "tortoisegit", "docker desktop",
            "docker", "podman desktop", "postman", "insomnia", "bruno", "terminal", "windows terminal",
            "powershell", "powershell 7", "windows powershell", "windows powershell ise", "wsl", "ubuntu",
            "debian", "command prompt", "simbolo del sistema", "developer command prompt", "python", "idle",
            "node js", "node js command prompt", "anaconda navigator", "anaconda prompt", "jupyter notebook",
            "jupyterlab", "spyder", "rstudio", "dbeaver", "pgadmin 4", "mysql workbench", "tableplus",
            "sql server management studio", "azure data studio", "mongodb compass", "redis insight",
            "putty", "winscp", "filezilla", "wireshark", "fiddler", "cmake", "cmake gui", "qt creator",
            "unity hub", "unity", "unreal engine", "godot", "godot engine", "arduino ide", "platformio",
            "virtualbox", "oracle virtualbox", "vmware workstation", "hyper v manager", "wezterm",
            "alacritty", "tabby", "warp", "termius", "mobaxterm", "hxd", "ghidra", "ida", "x64dbg",
            "winmerge", "beyond compare", "meld", "kdiff3", "lazygit", "rancher desktop", "lens",
            "windbg", "dev home", "sandbox", "windows sandbox", "nodejs", "rust", "go", "java",
            "eclipse", "netbeans", "code blocks", "dev c++", "matlab", "octave", "tortoisesvn",
        ],
        paths: &["\\jetbrains\\", "\\microsoft vs code\\", "\\git\\", "\\nodejs\\", "\\python3", "\\docker\\"],
    },
    Rule {
        category: "work",
        names: &[
            "word", "excel", "powerpoint", "outlook", "outlook new", "outlook classic", "teams",
            "microsoft teams", "onenote", "access", "publisher", "project", "visio", "sharepoint",
            "onedrive", "microsoft 365", "microsoft 365 copilot", "office", "skype for business", "slack",
            "zoom", "zoom workplace", "webex", "google meet", "gotomeeting", "libreoffice",
            "libreoffice writer", "libreoffice calc", "libreoffice impress", "libreoffice draw",
            "libreoffice base", "libreoffice math", "openoffice", "wps office", "onlyoffice",
            "adobe acrobat", "acrobat reader", "adobe acrobat reader", "foxit pdf reader", "foxit reader",
            "pdf xchange editor", "sumatrapdf", "docusign", "sap logon", "sap gui", "salesforce", "jira",
            "confluence", "asana", "monday", "clickup", "basecamp", "anydesk", "teamviewer",
            "remote desktop connection", "conexion a escritorio remoto", "remote desktop", "rustdesk",
            "citrix workspace", "vmware horizon client", "cisco anyconnect", "globalprotect",
            "forticlient", "openvpn", "openvpn connect", "wireguard", "tailscale", "zerotier",
            "power bi desktop", "power bi", "tableau", "dynamics 365", "quickbooks", "sage", "contaplus",
            "factusol", "holded", "a3", "dropbox", "google drive", "box drive", "nextcloud", "mega",
            "megasync", "thunderbird", "mailspring", "em client", "proton mail", "proton drive",
            "loom", "krisp", "calendly", "lark", "dingtalk", "wechat work", "workplace chat",
            "power automate", "power apps", "company portal", "portal de empresa", "quick assist",
            "asistencia rapida",
        ],
        paths: &["\\microsoft office\\", "\\libreoffice", "\\zoom\\bin\\", "\\slack\\"],
    },
    Rule {
        category: "creative",
        names: &[
            "photoshop", "adobe photoshop", "illustrator", "adobe illustrator", "premiere pro",
            "adobe premiere pro", "after effects", "adobe after effects", "lightroom", "lightroom classic",
            "adobe lightroom", "indesign", "adobe indesign", "adobe xd", "audition", "adobe audition",
            "media encoder", "adobe media encoder", "creative cloud", "adobe creative cloud", "adobe express",
            "davinci resolve", "blender", "figma", "gimp", "inkscape", "krita", "affinity photo",
            "affinity designer", "affinity publisher", "canva", "capcut", "clipchamp",
            "microsoft clipchamp", "obs studio", "obs", "streamlabs", "streamlabs desktop", "audacity",
            "fl studio", "ableton live", "reaper", "cubase", "studio one", "bitwig studio", "ardour",
            "vlc media player", "vlc", "mpv", "mpc hc", "potplayer", "kodi", "plex", "jellyfin media player",
            "spotify", "itunes", "apple music", "apple tv", "tidal", "deezer", "youtube music",
            "amazon music", "foobar2000", "winamp", "musicbee", "aimp", "media player",
            "windows media player", "reproductor multimedia", "windows media player legacy", "fotos",
            "photos", "paint", "paint 3d", "paint net", "sketchbook", "clip studio paint", "aseprite",
            "handbrake", "shotcut", "kdenlive", "openshot video editor", "vegas pro", "filmora",
            "camtasia", "sharex", "greenshot", "lightshot", "sound recorder", "grabadora de sonido",
            "grabadora de voz", "camera", "camara", "netflix", "disney+", "prime video", "hbo max", "max",
            "twitch", "irfanview", "xnview", "faststone image viewer", "darktable", "rawtherapee",
            "sketchup", "autocad", "fusion 360", "autodesk fusion", "solidworks", "freecad", "cura",
            "ultimaker cura", "prusaslicer", "bambu studio", "orcaslicer", "substance 3d painter",
            "zbrush", "cinema 4d", "maya", "3ds max", "houdini", "musescore", "calibre", "kindle",
            "pinta", "penpot", "lunacy", "pixelmator", "voicemod", "nvidia broadcast", "steelseries gg",
        ],
        paths: &["\\adobe\\adobe ", "\\blender foundation\\", "\\videolan\\", "\\obs-studio\\"],
    },
    Rule {
        category: "internet",
        names: &[
            "google chrome", "chrome", "microsoft edge", "edge", "firefox", "mozilla firefox",
            "firefox developer edition", "brave", "brave browser", "opera", "opera gx", "opera browser",
            "opera gx browser", "vivaldi", "arc", "tor browser", "duckduckgo", "librewolf", "waterfox",
            "zen browser", "zen", "chromium", "internet explorer", "discord", "telegram",
            "telegram desktop", "whatsapp", "whatsapp desktop", "signal", "messenger", "skype", "element",
            "line", "wechat", "viber", "mattermost", "rocket chat", "guilded", "teamspeak", "teamspeak 3",
            "mumble", "mail", "correo", "qbittorrent", "utorrent", "bittorrent", "transmission",
            "deluge", "jdownloader 2", "internet download manager", "free download manager", "nordvpn",
            "expressvpn", "protonvpn", "proton vpn", "surfshark", "mullvad vpn", "cloudflare warp",
            "x", "twitter", "instagram", "facebook", "tiktok", "reddit", "linkedin", "pinterest",
            "bluesky", "mastodon", "threads", "phone link", "enlace movil", "feedly", "pocket",
        ],
        paths: &["\\google\\chrome\\", "\\mozilla firefox\\", "\\bravesoftware\\", "\\discord\\"],
    },
    Rule {
        category: "productivity",
        names: &[
            "notion", "notion calendar", "obsidian", "logseq", "evernote", "todoist", "ticktick",
            "microsoft to do", "to do", "trello", "miro", "anytype", "joplin", "standard notes",
            "simplenote", "roam research", "craft", "bear", "typora", "mark text", "zettlr",
            "calculator", "calculadora", "calendar", "calendario", "sticky notes", "notas rapidas",
            "clock", "reloj", "alarms clock", "alarmas y reloj", "notepad", "bloc de notas", "wordpad",
            "1password", "bitwarden", "keepass", "keepassxc", "lastpass", "dashlane", "nordpass",
            "proton pass", "enpass", "everything", "powertoys", "powertoys preview", "snipping tool",
            "recortes", "herramienta recortes", "snip sketch", "autohotkey", "ditto", "flow launcher",
            "listary", "wox", "keypirinha", "ueli", "raycast", "f lux", "espanso", "textexpander",
            "toggl track", "clockify", "rescuetime", "pomofocus", "focus to do", "forest", "anki",
            "zotero", "mendeley", "mendeley reference manager", "readwise", "raindrop io", "grammarly",
            "deepl", "languagetool", "google keep", "google calendar", "fantastical", "cron",
            "linear", "height", "superlist", "amie", "sunsama", "motion", "akiflow", "maps", "mapas",
            "weather", "el tiempo", "tips", "sugerencias", "people", "contactos", "7 zip",
            "7 zip file manager", "winrar", "peazip", "bandizip", "nanazip", "total commander",
            "files", "onecommander", "directory opus", "xyplorer", "q dir", "double commander",
            "translator", "traductor", "voice recorder", "feedback hub", "kde connect", "localsend",
            "syncthing", "rainmeter", "wallpaper engine", "lively wallpaper", "translucenttb",
            "fences", "start11", "startallback", "explorerpatcher", "retrobar", "lightdesktop",
            "quick look", "quicklook", "screentogif", "flameshot", "ticktick", "drawio", "draw io",
            "excalidraw", "xmind", "mindmanager", "freeplane", "scrivener", "libby", "pocket casts",
        ],
        paths: &[],
    },
    Rule {
        category: "system",
        names: &[
            "settings", "configuracion", "control panel", "panel de control", "task manager",
            "administrador de tareas", "another s toolbox", "registry editor", "editor del registro", "device manager",
            "administrador de dispositivos", "event viewer", "visor de eventos", "services", "servicios",
            "disk management", "administracion de discos", "disk cleanup", "liberador de espacio en disco",
            "defragment and optimize drives", "desfragmentar y optimizar unidades", "system information",
            "informacion del sistema", "system configuration", "configuracion del sistema",
            "resource monitor", "monitor de recursos", "performance monitor", "monitor de rendimiento",
            "computer management", "administracion de equipos", "task scheduler", "programador de tareas",
            "windows security", "seguridad de windows", "windows defender", "windows update",
            "microsoft store", "file explorer", "explorador de archivos", "run", "ejecutar",
            "windows tools", "herramientas de windows", "administrative tools", "herramientas administrativas",
            "character map", "mapa de caracteres", "magnifier", "lupa", "narrator", "narrador",
            "on screen keyboard", "teclado en pantalla", "steps recorder", "windows memory diagnostic",
            "diagnostico de memoria de windows", "recovery drive", "unidad de recuperacion",
            "odbc data sources", "iscsi initiator", "component services", "servicios de componentes",
            "local security policy", "print management", "windows backup", "copias de seguridad de windows",
            "get help", "obtener ayuda", "get started", "introduccion", "nvidia control panel",
            "panel de control de nvidia", "amd software", "amd software adrenalin edition",
            "intel graphics command center", "intel driver support assistant", "intel arc control",
            "realtek audio console", "realtek audio control", "dolby access", "dolby audio", "dts audio processing",
            "armoury crate", "msi center", "dragon center", "lenovo vantage", "dell supportassist",
            "supportassist", "my dell", "hp support assistant", "myhp", "hp smart", "asus myasus", "myasus",
            "logitech g hub", "logi options+", "logitech options", "razer synapse", "corsair icue", "icue",
            "nzxt cam", "msi afterburner", "rivatuner statistics server", "hwinfo64", "hwinfo",
            "hwmonitor", "cpu z", "gpu z", "crystaldiskinfo", "crystaldiskmark", "speccy", "ccleaner",
            "bleachbit", "revo uninstaller", "geek uninstaller", "bcuninstaller", "wiztree", "windirstat",
            "treesize free", "treesize", "spacesniffer", "process explorer", "process monitor", "autoruns",
            "sysinternals", "rufus", "balenaetcher", "ventoy", "macrium reflect", "veeam agent",
            "malwarebytes", "avast free antivirus", "avg antivirus free", "bitdefender", "kaspersky",
            "norton 360", "mcafee", "eset security", "samsung magician", "western digital dashboard",
            "openrgb", "signalrgb", "fancontrol", "fan control", "throttlestop", "core temp",
            "libre hardware monitor", "open hardware monitor", "display driver uninstaller", "winget",
            "app installer", "instalador de aplicacion", "windows subsystem for linux", "xbox accessories",
            "bluetooth", "printers scanners", "hp print and scan doctor", "epson scan 2", "canon ij scan utility",
            "microsoft pc manager", "pc manager", "pc health check", "comprobacion de estado del pc",
            "terminal services", "nvidia", "amd", "intel", "realtek", "java", "configure java",
            "about java", "check for updates", "vmware tools", "virtualbox guest additions",
        ],
        paths: &["\\windows\\system32\\", "\\windows kits\\", "\\nvidia corporation\\", "\\realtek\\"],
    },
];

const NOISE_WORDS: &[&str] = &[
    "uninstall", "uninstaller", "desinstalar", "desinstalador", "unins000", "readme", "read me", "leeme",
    "license", "licencia", "release notes", "notas de la version", "changelog", "documentation",
    "documentacion", "manual", "user guide", "guia del usuario", "help", "ayuda", "website", "sitio web",
    "web site", "homepage", "on the web", "en la web", "faq", "eula", "what s new", "novedades",
    "report a bug", "module docs", "manuals",
];

/// Palabras demasiado genéricas: solo cuentan si son el nombre completo de la app.
const EXACT_ONLY: &[&str] = &[
    "project", "access", "office", "files", "maps", "people", "clock", "tips", "mail", "line", "fork", "lens",
    "warp", "sandbox", "rust", "unity", "origin", "itch", "element", "signal", "threads", "motion", "cron",
    "height", "craft", "bear", "forest", "services", "settings", "sage", "mega", "loom", "lark", "paint",
    "photos", "camera", "maya", "calendar", "weather", "servicios", "reloj", "correo", "mapas", "contactos",
    "sugerencias", "fotos", "camara", "lupa", "ejecutar", "java", "publisher", "translator", "traductor",
];

fn loose(phrase: &str) -> bool {
    phrase.len() >= 4 && !EXACT_ONLY.contains(&phrase)
}

fn padded(text: &str) -> String {
    format!(" {} ", normalize(text))
}

fn has_word(haystack_padded: &str, phrase: &str) -> bool {
    let mut needle = String::with_capacity(phrase.len() + 2);
    needle.push(' ');
    needle.push_str(phrase);
    needle.push(' ');
    haystack_padded.contains(&needle)
}

/// Devuelve el id de categoría.
pub fn categorize(name: &str, target: &str, folder: &str, source: Source) -> &'static str {
    if matches!(source, Source::Steam | Source::Epic) {
        return "games";
    }

    let name_p = padded(name);
    let folder_p = padded(folder);
    let path = target.to_lowercase();

    // 1) Coincidencia exacta del nombre completo: lo más fiable ("Word", "X", "Go"…).
    let exact = name_p.trim();
    for rule in RULES {
        if rule.names.iter().any(|n| *n == exact) {
            return rule.category;
        }
    }

    // 2) Frase contenida en el nombre (solo frases de 4+ letras, para evitar falsos positivos).
    for rule in RULES {
        if rule.names.iter().any(|n| loose(n) && has_word(&name_p, n)) {
            return rule.category;
        }
    }

    // 3) Ruta del ejecutable.
    if !path.is_empty() {
        for rule in RULES {
            if rule.paths.iter().any(|p| path.contains(p)) {
                return rule.category;
            }
        }
    }

    // 4) Carpeta del menú Inicio ("Steam", "JetBrains", "Microsoft Office Tools"…).
    if folder_p.trim().len() >= 3 {
        for rule in RULES {
            if rule.names.iter().any(|n| loose(n) && has_word(&folder_p, n)) {
                return rule.category;
            }
        }
    }

    "other"
}

/// Entradas del menú Inicio que no son aplicaciones de verdad.
pub fn is_noise(name: &str, target: &str) -> bool {
    let name_p = padded(name);
    if NOISE_WORDS.iter().any(|w| has_word(&name_p, w)) {
        return true;
    }
    let t = target.to_lowercase();
    t.ends_with(".url") || t.ends_with(".txt") || t.ends_with(".chm") || t.ends_with(".pdf") || t.ends_with(".html")
        || t.ends_with(".htm")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat(name: &str) -> &'static str {
        categorize(name, "", "", Source::StartMenu)
    }

    #[test]
    fn well_known_apps() {
        let cases = [
            ("Word", "work"),
            ("Excel", "work"),
            ("Microsoft Teams", "work"),
            ("Outlook (new)", "work"),
            ("Slack", "work"),
            ("Zoom Workplace", "work"),
            ("Notion", "productivity"),
            ("Obsidian", "productivity"),
            ("Calculadora", "productivity"),
            ("PowerToys (Preview)", "productivity"),
            ("Claude", "ai"),
            ("ChatGPT", "ai"),
            ("Microsoft Copilot", "ai"),
            ("GitHub Copilot", "ai"),
            ("LM Studio", "ai"),
            ("Ollama", "ai"),
            ("Visual Studio Code", "dev"),
            ("Visual Studio 2022", "dev"),
            ("Git Bash", "dev"),
            ("Docker Desktop", "dev"),
            ("Windows Terminal", "dev"),
            ("PyCharm 2025.1", "dev"),
            ("Steam", "games"),
            ("Epic Games Launcher", "games"),
            ("Xbox", "games"),
            ("Minecraft Launcher", "games"),
            ("Blender", "creative"),
            ("OBS Studio", "creative"),
            ("Spotify", "creative"),
            ("Adobe Photoshop 2025", "creative"),
            ("VLC media player", "creative"),
            ("Google Chrome", "internet"),
            ("Microsoft Edge", "internet"),
            ("Discord", "internet"),
            ("WhatsApp", "internet"),
            ("Configuración", "system"),
            ("Another's Toolbox", "system"),
            ("Administrador de tareas", "system"),
            ("Microsoft Store", "system"),
            ("NVIDIA Control Panel", "system"),
            ("Algo Que No Existe 3000", "other"),
        ];
        for (name, expected) in cases {
            assert_eq!(cat(name), expected, "{name}");
        }
    }

    #[test]
    fn short_names_need_exact_match() {
        // "X" y "Go" solo cuentan como nombre completo, nunca como palabra suelta dentro de otro.
        assert_eq!(cat("X"), "internet");
        assert_eq!(cat("Plan X Pro"), "other");
        assert_eq!(cat("Go"), "dev");
        assert_eq!(cat("Ready Set Go Timer"), "other");
        assert_eq!(cat("Project"), "work");
        assert_eq!(cat("Project Zomboid"), "other");
    }

    #[test]
    fn games_by_source_and_path() {
        assert_eq!(categorize("Cualquier Cosa", "", "", Source::Steam), "games");
        assert_eq!(categorize("Cualquier Cosa", "", "", Source::Epic), "games");
        assert_eq!(
            categorize("Hollow Knight", "D:\\SteamLibrary\\steamapps\\common\\Hollow Knight\\hk.exe", "", Source::StartMenu),
            "games"
        );
        assert_eq!(categorize("Lanzador", "C:\\XboxGames\\Juego\\Content\\juego.exe", "", Source::StartMenu), "games");
    }

    #[test]
    fn folder_helps_when_name_does_not() {
        assert_eq!(categorize("Toolbox Helper", "", "JetBrains Toolbox", Source::StartMenu), "dev");
    }

    #[test]
    fn noise_detection() {
        assert!(is_noise("Uninstall Foo", ""));
        assert!(is_noise("Desinstalar Foo", ""));
        assert!(is_noise("Foo Website", ""));
        assert!(is_noise("Foo", "C:\\Foo\\readme.txt"));
        assert!(!is_noise("Foo", "C:\\Foo\\foo.exe"));
        assert!(!is_noise("Helper Studio", ""));
    }
}
