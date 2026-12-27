//! ¿El programa que está delante es un juego? Se decide con el catálogo: todo lo que esté en
//! la categoría Juegos (clasificado solo o movido a mano) menos los lanzadores de las tiendas.

use super::{AppEntry, Launch};
use crate::config::AppsConfig;
use std::collections::HashMap;

/// Clientes de tiendas: están en Juegos, pero tenerlos abiertos no es estar jugando.
pub const LAUNCHERS: &[&str] = &[
    "steam.exe",
    "steamwebhelper.exe",
    "steamservice.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "battle.net.exe",
    "battle.net launcher.exe",
    "ubisoftgamelauncher.exe",
    "galaxyclient.exe",
    "galaxyclient helper.exe",
    "upc.exe",
    "ubisoftconnect.exe",
    "eadesktop.exe",
    "ealauncher.exe",
    "origin.exe",
    "riotclientservices.exe",
    "riotclientux.exe",
    "xboxpcapp.exe",
    "xboxapp.exe",
    "gamebar.exe",
    "playnite.desktopapp.exe",
    "heroic.exe",
    "itch.exe",
    "amazon games.exe",
    "minecraftlauncher.exe",
];

/// Juegos cuyo acceso directo abre el cliente de la tienda: el juego en sí hay que conocerlo.
const KNOWN: &[(&str, &str)] = &[("league of legends.exe", "League of Legends"), ("valorant-win64-shipping.exe", "VALORANT")];

/// Minúsculas, barras de Windows y sin barra final: así se comparan las rutas.
fn norm(path: &str) -> String {
    path.trim().trim_matches('"').replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

#[derive(Default)]
pub struct GameIndex {
    /// Ejecutable exacto -> nombre del juego.
    exes: HashMap<String, String>,
    /// Carpeta de instalación (con barra final) -> nombre.
    dirs: Vec<(String, String)>,
    /// Juegos de la Store: trozos del nombre de paquete que aparecen en la ruta instalada.
    packages: Vec<(String, String, String)>,
}

impl GameIndex {
    pub fn build(apps: &[AppEntry], cfg: &AppsConfig) -> Self {
        let mut index = GameIndex::default();
        for app in apps.iter().filter(|a| !a.noise && a.category(cfg) == "games") {
            let target = norm(&app.target);
            if !target.is_empty() && !LAUNCHERS.contains(&file_name(&target)) {
                if target.ends_with(".exe") {
                    // El acceso directo suele apuntar a un lanzador propio del juego: vale toda su
                    // carpeta, salvo que sea una carpeta genérica (raíz de disco o de Windows).
                    if let Some((dir, _)) = target.rsplit_once('\\') {
                        if dir.matches('\\').count() >= 2 && !dir.contains("\\windows") {
                            index.dirs.push((format!("{dir}\\"), app.name.clone()));
                        }
                    }
                    index.exes.insert(target, app.name.clone());
                } else {
                    index.dirs.push((format!("{target}\\"), app.name.clone()));
                }
            }
            // "Familia_editor!App": instalado en …\WindowsApps\Familia_versión_arq__editor\…
            if let Launch::AppsFolder(id) = &app.launch {
                if let Some((family, _)) = id.split_once('!') {
                    if let Some((name, publisher)) = family.rsplit_once('_') {
                        index.packages.push((format!("\\{}_", name.to_lowercase()), format!("__{}\\", publisher.to_lowercase()), app.name.clone()));
                    }
                }
            }
        }
        // La carpeta más concreta primero (un juego dentro de la biblioteca de otro lanzador).
        index.dirs.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        index
    }

    /// Cuántas pistas (ejecutables, carpetas y paquetes) sirven para reconocer juegos.
    pub fn len(&self) -> usize {
        self.exes.len() + self.dirs.len() + self.packages.len()
    }

    /// Nombre del juego al que pertenece un ejecutable en marcha, si lo es.
    pub fn find(&self, exe_path: &str) -> Option<&str> {
        let path = norm(exe_path);
        if path.is_empty() || LAUNCHERS.contains(&file_name(&path)) {
            return None;
        }
        if let Some(name) = self.exes.get(&path) {
            return Some(name);
        }
        if let Some((_, name)) = KNOWN.iter().find(|(exe, _)| *exe == file_name(&path)) {
            return Some(name);
        }
        if let Some((_, name)) = self.dirs.iter().find(|(dir, _)| path.starts_with(dir.as_str())) {
            return Some(name);
        }
        self.packages.iter().find(|(name, publisher, _)| path.contains(name.as_str()) && path.contains(publisher.as_str())).map(|(_, _, name)| name.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::{build_catalog, RawApp, Source};

    fn raw(name: &str, source: Source, target: &str, launch: Launch) -> RawApp {
        RawApp { name: name.into(), launch, target: target.into(), folder: String::new(), source, icon_key: String::new(), native_id: name.into() }
    }

    fn catalog() -> Vec<AppEntry> {
        build_catalog(vec![
            raw("Hades", Source::Steam, "D:\\SteamLibrary\\steamapps\\common\\Hades", Launch::Url("steam://rungameid/1".into())),
            raw("Steam", Source::StartMenu, "C:\\Program Files (x86)\\Steam\\steam.exe", Launch::Path("steam.lnk".into())),
            raw("Stardew Valley", Source::StartMenu, "E:\\Juegos\\Stardew Valley\\Stardew Valley.exe", Launch::Path("sv.lnk".into())),
            raw("Minecraft Launcher", Source::Store, "", Launch::AppsFolder("Microsoft.4297127D64EC6_8wekyb3d8bbwe!Minecraft".into())),
            raw("Notion", Source::StartMenu, "C:\\Users\\yo\\AppData\\Local\\Programs\\Notion\\Notion.exe", Launch::Path("notion.lnk".into())),
        ])
    }

    #[test]
    fn riot_games_are_known_but_their_client_is_not_a_game() {
        let index = GameIndex::build(&[], &AppsConfig::default());
        assert_eq!(index.find("C:\\Riot Games\\League of Legends\\Game\\League of Legends.exe"), Some("League of Legends"));
        assert_eq!(index.find("C:\\Riot Games\\League of Legends\\LeagueClientUx.exe"), None);
        assert_eq!(index.find("C:\\Riot Games\\Riot Client\\RiotClientServices.exe"), None);
    }

    #[test]
    fn finds_games_by_exe_folder_and_package() {
        let apps = catalog();
        let cfg = AppsConfig::default();
        let index = GameIndex::build(&apps, &cfg);
        // Juego de Steam: cualquier ejecutable dentro de su carpeta.
        assert_eq!(index.find("D:\\SteamLibrary\\steamapps\\common\\Hades\\x64\\Hades.exe"), Some("Hades"));
        assert_eq!(index.find("d:/steamlibrary/steamapps/common/hades/Hades.exe"), Some("Hades"));
        // Acceso directo: el ejecutable exacto y los demás de su carpeta.
        assert_eq!(index.find("E:\\Juegos\\Stardew Valley\\Stardew Valley.exe"), Some("Stardew Valley"));
        assert_eq!(index.find("E:\\Juegos\\Stardew Valley\\bin\\juego.exe"), Some("Stardew Valley"));
        // Juego de la Store por su paquete.
        assert_eq!(
            index.find("C:\\Program Files\\WindowsApps\\Microsoft.4297127D64EC6_1.9.2.0_x64__8wekyb3d8bbwe\\Minecraft.exe"),
            Some("Minecraft Launcher")
        );
        // Ni el cliente de Steam ni una aplicación cualquiera.
        assert_eq!(index.find("C:\\Program Files (x86)\\Steam\\steam.exe"), None);
        assert_eq!(index.find("C:\\Program Files (x86)\\Steam\\bin\\cef\\steamwebhelper.exe"), None);
        assert_eq!(index.find("C:\\Users\\yo\\AppData\\Local\\Programs\\Notion\\Notion.exe"), None);
        assert_eq!(index.find(""), None);
    }

    #[test]
    fn follows_the_users_own_classification() {
        let apps = catalog();
        let mut cfg = AppsConfig::default();
        let notion = apps.iter().find(|a| a.name == "Notion").unwrap().id.clone();
        let hades = apps.iter().find(|a| a.name == "Hades").unwrap().id.clone();
        // Lo que el usuario mueve a Juegos cuenta; lo que saca, deja de contar.
        cfg.overrides.insert(notion, "games".into());
        cfg.overrides.insert(hades, "work".into());
        let index = GameIndex::build(&apps, &cfg);
        assert_eq!(index.find("C:\\Users\\yo\\AppData\\Local\\Programs\\Notion\\Notion.exe"), Some("Notion"));
        assert_eq!(index.find("D:\\SteamLibrary\\steamapps\\common\\Hades\\Hades.exe"), None);
    }
}
