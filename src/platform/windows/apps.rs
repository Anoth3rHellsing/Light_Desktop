//! Las aplicaciones del equipo: encontrarlas, sacar su icono y abrirlas.

use super::*;

pub(super) unsafe fn shell_open(file: &str, params: Option<&str>) -> bool {
    // Se llama desde hilos sueltos, y hay extensiones de Windows que lo necesitan.
    com_init();
    let file = HSTRING::from(file);
    let params = params.map(HSTRING::from);
    let params_ptr = params.as_ref().map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr()));
    let result = ShellExecuteW(None, w!("open"), &file, params_ptr, PCWSTR::null(), SW_SHOWNORMAL);
    result.0 as isize > 32
}

pub fn launch(launch: &Launch) -> bool {
    unsafe {
        // Como shell, `explorer.exe` a secas no abre una carpeta: intenta ser el shell.
        if crate::platform::is_shell() && shellmode::is_bare_explorer(launch) {
            return shellmode::open_explorer();
        }
        match launch {
            Launch::AppsFolder(id) if crate::platform::is_shell() && id.to_ascii_lowercase().starts_with(crate::apps::WINDOWS_SETTINGS) => open_windows_settings(),
            Launch::AppsFolder(id) if crate::platform::is_shell() && id.contains('!') => shellmode::activate_app(id),
            Launch::AppsFolder(id) => {
                // `shell:AppsFolder` lo abre Explorer: sin él, lo mismo que tiene apuntado.
                if let Some((program, arguments)) = crate::platform::is_shell().then(|| jumplist::classic_app(id)).flatten() {
                    return shell_open(&program, (!arguments.is_empty()).then_some(arguments.as_str()));
                }
                let target = format!("shell:AppsFolder\\{id}");
                shell_open(&target, None) || shell_open("explorer.exe", Some(&target))
            }
            Launch::Path(path) => shellmode::open_with_manager(Some(path)) || shell_open(path, None),
            Launch::Url(url) => shell_open(url, None),
            // Pide permiso y puede tardar: lo abre `Shared::open_toolkit` en un hilo aparte.
            Launch::Toolkit => false,
        }
    }
}

/// Otra ventana de una aplicación, con lo que ella misma dice que hay que ejecutar.
pub fn open_command(command: &str) -> bool {
    let command = crate::startup::expand_env(command, |name| std::env::var(name).ok());
    let (program, arguments) = crate::startup::split_command(&command);
    !program.is_empty() && open_with_args(&program, &arguments)
}

pub fn open_path(path: &str) -> bool {
    launch(&Launch::Path(path.to_string()))
}

/// Pide al shell el icono de un fichero, acceso directo o elemento de `shell:AppsFolder`.
/// Debe llamarse desde un hilo con COM inicializado (el hilo de iconos lo hace).
pub fn extract_icon(key: &str, size: u32) -> Option<IconImage> {
    com_init();
    if key.starts_with(identity::RESOURCE) || key.starts_with(identity::WORN) {
        return identity::icon(key, size);
    }
    if let Some(bin) = files::bin_icon(key, size) {
        return bin;
    }
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(key), None).ok()?;
        let factory: IShellItemImageFactory = item.cast().ok()?;
        let side = size as i32;
        let bitmap = factory
            .GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY)
            .or_else(|_| factory.GetImage(SIZE { cx: side, cy: side }, SIIGBF_RESIZETOFIT))
            .ok()?;

        let mut info = BITMAP::default();
        let got = GetObjectW(
            HGDIOBJ(bitmap.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut info as *mut BITMAP as *mut c_void),
        );
        let (width, height) = (info.bmWidth, info.bmHeight.abs());
        if got == 0 || width <= 0 || height <= 0 || width > 512 || height > 512 {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            return None;
        }

        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // de arriba abajo
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr() as *mut c_void),
            &mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        if lines == 0 {
            return None;
        }

        // BGRA -> RGBA. Si no trae canal alfa (todo a cero), lo damos por opaco.
        let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2);
            if !has_alpha {
                p[3] = 255;
            }
        }
        Some(IconImage { width: width as u32, height: height as u32, rgba: pixels })
    }
}

pub(super) unsafe fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
    let text = pwstr_take(path);
    if text.is_empty() {
        None
    } else {
        Some(PathBuf::from(text))
    }
}

/// ¿Es una app de la Store de las de verdad (no un programa clásico empaquetado, como Terminal)?
/// Su marco lo pone Explorer; Windows lo apunta en «HostEnvironment» (1) de cada elemento.
unsafe fn drawn_by_explorer(item: &IShellItem) -> bool {
    use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;
    let mut key = Default::default();
    PSGetPropertyKeyFromName(w!("System.AppUserModel.HostEnvironment"), &mut key).is_ok()
        && item.cast::<IShellItem2>().and_then(|item| item.GetUInt32(&key)).map_or(false, |host| host == 1)
}

/// Todo lo que Windows lista en "Todas las aplicaciones" (clásicas y de la Store).
unsafe fn scan_apps_folder(out: &mut Vec<RawApp>) {
    let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None) else { return };
    let Ok(items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return };
    loop {
        let mut slot: [Option<IShellItem>; 1] = [None];
        let mut fetched = 0u32;
        if items.Next(&mut slot, Some(&mut fetched)).is_err() || fetched == 0 {
            break;
        }
        let Some(item) = slot[0].take() else { break };
        let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).map(|p| pwstr_take(p)).unwrap_or_default();
        let id = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map(|p| pwstr_take(p)).unwrap_or_default();
        if name.trim().is_empty() || id.is_empty() {
            continue;
        }
        let packaged = id.contains('!');
        let native_id = if packaged && drawn_by_explorer(&item) { crate::apps::DRAWN_BY_EXPLORER.to_string() } else { String::new() };
        out.push(RawApp {
            name,
            icon_key: format!("shell:AppsFolder\\{id}"),
            launch: Launch::AppsFolder(id),
            target: String::new(),
            folder: String::new(),
            source: if packaged { Source::Store } else { Source::StartMenu },
            native_id,
        });
    }
}

/// Resuelve el destino de un acceso directo .lnk.
pub(super) unsafe fn resolve_link(path: &Path) -> String {
    resolve_link_with_arguments(path).0
}

/// Destino y argumentos de un acceso directo .lnk.
pub(super) unsafe fn resolve_link_with_arguments(path: &Path) -> (String, String) {
    let nothing = || (String::new(), String::new());
    let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else {
        return nothing();
    };
    let Ok(file) = link.cast::<IPersistFile>() else { return nothing() };
    let wide_path = wide(&path.to_string_lossy());
    if file.Load(PCWSTR(wide_path.as_ptr()), STGM_READ).is_err() {
        return nothing();
    }
    let text = |buf: &[u16]| String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)]);
    let mut buf = [0u16; 1024];
    if link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_err() {
        return nothing();
    }
    let target = text(&buf);
    let mut buf = [0u16; 1024];
    let arguments = if link.GetArguments(&mut buf).is_ok() { text(&buf) } else { String::new() };
    (target, arguments)
}

/// Accesos directos del menú Inicio: aportan la ruta real y la carpeta, que ayudan a clasificar.
unsafe fn scan_start_menu(root: &Path, out: &mut Vec<RawApp>) {
    fn walk(dir: &Path, depth: usize, files: &mut Vec<PathBuf>) {
        if depth > 5 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, depth + 1, files);
            } else if path.extension().and_then(|e| e.to_str()).map_or(false, |e| e.eq_ignore_ascii_case("lnk")) {
                files.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(root, 0, &mut files);

    for path in files {
        let Some(name) = path.file_stem().map(|s| s.to_string_lossy().to_string()) else { continue };
        let folder = path
            .parent()
            .and_then(|p| p.strip_prefix(root).ok())
            .map(|p| p.to_string_lossy().replace('\\', " "))
            .unwrap_or_default();
        let lnk = path.to_string_lossy().to_string();
        out.push(RawApp {
            name,
            target: resolve_link(&path),
            folder,
            launch: Launch::Path(lnk.clone()),
            source: Source::StartMenu,
            icon_key: lnk,
            native_id: String::new(),
        });
    }
}

/// Lista completa de aplicaciones instaladas, sin clasificar.
pub fn scan_apps() -> Vec<RawApp> {
    com_init();
    let mut out = Vec::new();
    unsafe {
        scan_apps_folder(&mut out);
        for id in [&FOLDERID_CommonPrograms, &FOLDERID_Programs] {
            if let Some(root) = known_folder(id) {
                scan_start_menu(&root, &mut out);
            }
        }
    }

    // Steam: la ruta del cliente está en el registro.
    let steam_root = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Software\\Valve\\Steam")
        .ok()
        .and_then(|key| key.get_value::<String, _>("SteamPath").ok())
        .map(|p| PathBuf::from(p.replace('/', "\\")));
    if let Some(root) = steam_root {
        out.extend(stores::scan_steam(&root));
    }

    // Epic: manifiestos en ProgramData.
    let program_data = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
    let epic = PathBuf::from(program_data).join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests");
    out.extend(stores::scan_epic(&epic));
    out
}
