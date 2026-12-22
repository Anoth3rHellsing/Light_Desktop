//! Bibliotecas de juegos: Steam y Epic Games. Solo lectura de sus ficheros de manifiesto.

use super::{Launch, RawApp, Source};
use std::path::{Path, PathBuf};

/// Extrae pares "clave" "valor" de una línea de un fichero VDF/ACF de Valve.
fn vdf_pair(line: &str) -> Option<(String, String)> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' if in_quotes => {
                if let Some(next) = chars.next() {
                    match next {
                        'n' => current.push('\n'),
                        't' => current.push('\t'),
                        other => current.push(other),
                    }
                }
            }
            '"' => {
                if in_quotes {
                    parts.push(std::mem::take(&mut current));
                }
                in_quotes = !in_quotes;
            }
            other if in_quotes => current.push(other),
            _ => {}
        }
    }
    if parts.len() == 2 {
        let value = parts.pop()?;
        let key = parts.pop()?;
        Some((key, value))
    } else {
        None
    }
}

/// Rutas de biblioteca que aparecen en `libraryfolders.vdf`.
pub fn steam_libraries(vdf: &str) -> Vec<String> {
    vdf.lines()
        .filter_map(vdf_pair)
        .filter(|(k, _)| k.eq_ignore_ascii_case("path"))
        .map(|(_, v)| v)
        .collect()
}

/// (appid, nombre) de un `appmanifest_*.acf`. Descarta runtimes y redistribuibles.
pub fn steam_manifest(acf: &str) -> Option<(String, String)> {
    let mut appid = None;
    let mut name = None;
    for (k, v) in acf.lines().filter_map(vdf_pair) {
        match k.to_lowercase().as_str() {
            "appid" if appid.is_none() => appid = Some(v),
            "name" if name.is_none() => name = Some(v),
            _ => {}
        }
    }
    let (appid, name) = (appid?, name?);
    let lower = name.to_lowercase();
    let is_tool = lower.contains("steamworks common redistributables")
        || lower.starts_with("proton ")
        || lower.starts_with("steam linux runtime")
        || lower.contains("steamvr")
        || lower == "steam controller configs";
    if is_tool || appid.is_empty() || name.trim().is_empty() || !appid.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((appid, name))
}

/// Carpeta del juego dentro de `steamapps/common`, según su manifiesto.
pub fn steam_install_dir(acf: &str) -> Option<String> {
    acf.lines().filter_map(vdf_pair).find(|(k, v)| k.eq_ignore_ascii_case("installdir") && !v.trim().is_empty()).map(|(_, v)| v)
}

/// Carpeta donde Epic instaló el juego.
pub fn epic_install_dir(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let dir = v.get("InstallLocation")?.as_str()?.trim();
    (!dir.is_empty()).then(|| dir.to_string())
}

/// (AppName, DisplayName) de un manifiesto `.item` del lanzador de Epic.
pub fn epic_manifest(json: &str) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let app_name = v.get("AppName")?.as_str()?.to_string();
    let display = v.get("DisplayName")?.as_str()?.to_string();
    // Los complementos (DLC) no son lanzables por sí solos.
    let is_app = v.get("bIsApplication").and_then(|b| b.as_bool()).unwrap_or(true);
    if !is_app || app_name.is_empty() || display.trim().is_empty() {
        return None;
    }
    Some((app_name, display))
}

/// Juegos de Steam a partir de la carpeta de instalación del cliente.
pub fn scan_steam(steam_root: &Path) -> Vec<RawApp> {
    let mut libraries: Vec<PathBuf> = vec![steam_root.to_path_buf()];
    if let Ok(vdf) = std::fs::read_to_string(steam_root.join("steamapps").join("libraryfolders.vdf")) {
        for path in steam_libraries(&vdf) {
            let path = PathBuf::from(path);
            if !libraries.iter().any(|l| l == &path) {
                libraries.push(path);
            }
        }
    }

    let mut out = Vec::new();
    for library in libraries {
        let Ok(entries) = std::fs::read_dir(library.join("steamapps")) else { continue };
        for entry in entries.flatten() {
            let file_name = entry.file_name().to_string_lossy().to_string();
            if !(file_name.starts_with("appmanifest_") && file_name.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
            if let Some((appid, name)) = steam_manifest(&text) {
                // La carpeta de instalación sirve para reconocer el juego cuando está en marcha.
                let install = steam_install_dir(&text)
                    .map(|dir| library.join("steamapps").join("common").join(dir).to_string_lossy().to_string())
                    .unwrap_or_default();
                out.push(RawApp {
                    name,
                    launch: Launch::Url(format!("steam://rungameid/{appid}")),
                    target: install,
                    folder: "Steam".into(),
                    source: Source::Steam,
                    icon_key: String::new(),
                    native_id: appid,
                });
            }
        }
    }
    out
}

/// Juegos de Epic a partir de la carpeta de manifiestos del lanzador.
pub fn scan_epic(manifests_dir: &Path) -> Vec<RawApp> {
    let Ok(entries) = std::fs::read_dir(manifests_dir) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        if entry.path().extension().and_then(|e| e.to_str()) != Some("item") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
        if let Some((app_name, display)) = epic_manifest(&text) {
            out.push(RawApp {
                name: display,
                launch: Launch::Url(format!("com.epicgames.launcher://apps/{app_name}?action=launch&silent=true")),
                target: epic_install_dir(&text).unwrap_or_default(),
                folder: "Epic Games".into(),
                source: Source::Epic,
                icon_key: String::new(),
                native_id: app_name,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_library_folders() {
        let vdf = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
		"apps"
		{
			"730"		"35000000000"
		}
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
	}
}"#;
        assert_eq!(steam_libraries(vdf), vec!["C:\\Program Files (x86)\\Steam".to_string(), "D:\\SteamLibrary".to_string()]);
    }

    #[test]
    fn parses_app_manifest_and_skips_tools() {
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"1145360\"\n\t\"Universe\"\t\t\"1\"\n\t\"name\"\t\t\"Hades\"\n\t\"installdir\"\t\t\"Hades\"\n}";
        assert_eq!(steam_manifest(acf), Some(("1145360".to_string(), "Hades".to_string())));
        assert_eq!(steam_install_dir(acf), Some("Hades".to_string()));

        let tool = "\"AppState\"\n{\n\t\"appid\"\t\t\"228980\"\n\t\"name\"\t\t\"Steamworks Common Redistributables\"\n}";
        assert_eq!(steam_manifest(tool), None);
        assert_eq!(steam_manifest("basura"), None);
    }

    #[test]
    fn parses_quoted_names_with_escapes() {
        assert_eq!(vdf_pair("\t\"name\"\t\t\"Tom \\\"The\\\" Game\""), Some(("name".into(), "Tom \"The\" Game".into())));
        assert_eq!(vdf_pair("\t\"solo-una\""), None);
    }

    #[test]
    fn parses_epic_manifest() {
        let json = r#"{"FormatVersion":0,"bIsApplication":true,"DisplayName":"Alan Wake 2","AppName":"dc9d2e595d0e4650b35d659f90d41059"}"#;
        assert_eq!(epic_manifest(json), Some(("dc9d2e595d0e4650b35d659f90d41059".to_string(), "Alan Wake 2".to_string())));
        assert_eq!(epic_install_dir(r#"{"InstallLocation":"D:\\Epic\\AlanWake2"}"#), Some("D:\\Epic\\AlanWake2".to_string()));
        assert_eq!(epic_install_dir(json), None);
        let dlc = r#"{"bIsApplication":false,"DisplayName":"DLC","AppName":"x"}"#;
        assert_eq!(epic_manifest(dlc), None);
        assert_eq!(epic_manifest("{"), None);
    }

    #[test]
    fn scans_a_fake_steam_tree() {
        let root = std::env::temp_dir().join(format!("ld-steam-test-{}", std::process::id()));
        let apps = root.join("steamapps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(apps.join("appmanifest_10.acf"), "\"appid\" \"10\"\n\"name\" \"Counter-Strike\"").unwrap();
        std::fs::write(apps.join("otro.txt"), "nada").unwrap();
        let found = scan_steam(&root);
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].launch, Launch::Url("steam://rungameid/10".into()));
        assert_eq!(found[0].source, Source::Steam);
    }
}
