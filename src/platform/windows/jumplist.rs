//! Las listas de salto: lo reciente, lo anclado y las tareas de cada aplicación.
//!
//! Los recientes los da `IApplicationDocumentLists`, que está documentada. Lo anclado y lo que pone la
//! propia aplicación solo está en sus ficheros (ver `jump_files.rs`). No depende de Explorer.

use super::*;
use crate::platform::jump_files::{categories, list_name, pinned_streams, Category, JumpApp, JumpItem, JumpList, JumpOpen, JumpSection};
use windows::core::{IUnknown, GUID, PCSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::StructuredStorage::{IStorage, PropVariantToStringAlloc, StgOpenStorage};
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};

const EXPLORER: &str = "Microsoft.Windows.Explorer";
const APP_USER_MODEL: GUID = GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3);
const KEY_APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: APP_USER_MODEL, pid: 5 };
const KEY_SEPARATOR: PROPERTYKEY = PROPERTYKEY { fmtid: APP_USER_MODEL, pid: 6 };
const KEY_TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9), pid: 2 };
const KEY_LINK_TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25), pid: 2 };
const KEY_LINK_ARGUMENTS: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x436f2667_14e2_4feb_b30a_146c53b5b674), pid: 100 };
/// Ningún fichero de estos se acerca: el tope es para no leer cualquier cosa.
const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_LINK: usize = 256 * 1024;
/// Se piden de más: algunos ya no existirán.
const ASK: u32 = 24;

// ---------------------------------------------------------------------------
// De quién es la lista
// ---------------------------------------------------------------------------

unsafe fn property(store: &IPropertyStore, key: &PROPERTYKEY) -> String {
    let Ok(value) = store.GetValue(key) else { return String::new() };
    if value.is_empty() {
        return String::new();
    }
    PropVariantToStringAlloc(&value).map(|p| pwstr_take(p)).unwrap_or_default()
}

/// El identificador que Windows da a un programa que no declara ninguno: su ruta, con las carpetas
/// conocidas cambiadas por su código.
unsafe fn id_from_exe(exe: &str) -> String {
    // De más concreta a menos: System32 está dentro de Windows.
    let folders = [FOLDERID_System, FOLDERID_SystemX86, FOLDERID_ProgramFilesX64, FOLDERID_ProgramFilesX86, FOLDERID_Windows];
    let lower = exe.to_lowercase();
    for id in &folders {
        let Some(folder) = known_folder(id) else { continue };
        let folder = format!("{}\\", folder.to_string_lossy());
        if lower.starts_with(&folder.to_lowercase()) && exe.is_char_boundary(folder.len()) {
            return format!("{{{id:?}}}\\{}", &exe[folder.len()..]);
        }
    }
    exe.to_string()
}

unsafe fn id_of_window(hwnd: HWND) -> String {
    SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd).map(|store| property(&store, &KEY_APP_ID)).unwrap_or_default()
}

/// El identificador con el que se instaló un programa de la Tienda o empaquetado.
unsafe fn id_of_package(pid: u32) -> Option<String> {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut text = [0u16; 256];
    let mut len = text.len() as u32;
    let found = GetApplicationUserModelId(process, &mut len, Some(PWSTR(text.as_mut_ptr())));
    let _ = CloseHandle(process);
    // La longitud cuenta el cero del final.
    (found == ERROR_SUCCESS && len > 1).then(|| String::from_utf16_lossy(&text[..len as usize - 1]))
}

/// Con qué identificadores puede estar en el catálogo la aplicación de una ventana, del que más
/// dice al que menos: el que declara la ventana, el de su paquete y el que sale de su programa.
pub fn window_ids(hwnd: isize, exe: &str) -> Vec<String> {
    unsafe {
        let hwnd = hwnd_of(hwnd);
        let from_exe = (!exe.is_empty()).then(|| id_from_exe(exe));
        [Some(id_of_window(hwnd)), id_of_package(pid_of(hwnd)), from_exe].into_iter().flatten().filter(|id| !id.is_empty()).collect()
    }
}

/// El programa y los argumentos de una aplicación clásica de `shell:AppsFolder`.
pub(super) unsafe fn classic_app(id: &str) -> Option<(String, String)> {
    com_init();
    let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(format!("shell:AppsFolder\\{id}")), None).ok()?;
    let text = |key: &PROPERTYKEY| item.GetString(key).map(|p| pwstr_take(p)).unwrap_or_default();
    Some((text(&KEY_LINK_TARGET), text(&KEY_LINK_ARGUMENTS))).filter(|(program, _)| !program.is_empty())
}

/// Los identificadores que declaran las ventanas abiertas de un programa.
unsafe fn ids_of_windows(exe: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for hwnd in visible_zorder() {
        if exe_of(pid_of(hwnd)).eq_ignore_ascii_case(exe) {
            let id = id_of_window(hwnd);
            if !id.is_empty() && !found.contains(&id) {
                found.push(id);
            }
        }
    }
    found
}

/// Con qué identificadores puede estar guardada la lista de una aplicación, cuál es su programa y si
/// el identificador es solo su ruta.
/// `shell:AppsFolder` ya usa el que le toca a cada una; solo hay que pensarlo cuando sale de la ruta
/// del programa, porque al arrancar puede ponerse otro (Steam, por ejemplo).
unsafe fn owners(launch: &Launch, target: &str) -> (Vec<String>, String, bool) {
    let is_exe = |path: &str| path.to_ascii_lowercase().ends_with(".exe");
    let mut exe = if is_exe(target) { target.to_string() } else { String::new() };
    let mut ids = Vec::new();
    let mut from_path = false;
    match launch {
        Launch::AppsFolder(id) => {
            if exe.is_empty() {
                let item = SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(format!("shell:AppsFolder\\{id}")), None);
                exe = item.and_then(|item| item.GetString(&KEY_LINK_TARGET)).map(|p| pwstr_take(p)).ok().filter(|path| is_exe(path)).unwrap_or_default();
            }
            from_path = is_exe(id) && id.contains('\\');
            ids.push(id.clone());
        }
        Launch::Path(path) if path.to_ascii_lowercase().ends_with(".lnk") => {
            let (program, arguments) = resolve_link_with_arguments(Path::new(path));
            let own = SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(path.as_str()), None)
                .and_then(|item| item.GetString(&KEY_APP_ID))
                .map(|p| pwstr_take(p))
                .unwrap_or_default();
            if is_exe(&program) {
                exe = program;
            }
            if !own.is_empty() {
                ids.push(own);
            } else if !exe.is_empty() && arguments.trim().is_empty() {
                // Con argumentos no es la aplicación, sino algo que se abre con ella.
                ids.push(id_from_exe(&exe));
                from_path = true;
            }
        }
        Launch::Path(path) if is_exe(path) => {
            exe = path.clone();
            ids.push(id_from_exe(path));
            from_path = true;
        }
        Launch::Path(_) | Launch::Url(_) | Launch::Toolkit => {}
    }
    if from_path && !exe.is_empty() {
        ids.extend(ids_of_windows(&exe));
    }
    let from_path = from_path && !exe.is_empty();
    (ids, exe, from_path)
}

// ---------------------------------------------------------------------------
// Leer
// ---------------------------------------------------------------------------

/// ¿Seguro que ya no existe? Solo se mira en discos del equipo: preguntar por un sitio de red puede
/// tardar medio minuto, y por un lector vacío, hacer saltar un aviso.
fn is_gone(path: &str) -> bool {
    const NO_ROOT: u32 = 1;
    const FIXED: u32 = 3;
    if path.as_bytes().get(1) != Some(&b':') || !path.is_char_boundary(2) {
        return false;
    }
    match unsafe { GetDriveTypeW(&HSTRING::from(format!("{}\\", &path[..2]))) } {
        NO_ROOT => true,
        FIXED => matches!(Path::new(path).try_exists(), Ok(false)),
        _ => false,
    }
}

fn is_local(path: &str) -> bool {
    path.as_bytes().get(1) == Some(&b':') && path.is_char_boundary(2) && unsafe { GetDriveTypeW(&HSTRING::from(format!("{}\\", &path[..2]))) } == 3
}

/// Un archivo o una carpeta, con el nombre que enseña Windows si es una carpeta («Documentos»).
unsafe fn file_item(path: String, item: Option<IShellItem>) -> Option<JumpItem> {
    if path.is_empty() || is_gone(&path) {
        return None;
    }
    let is_virtual = path.starts_with("::");
    let shown = if is_virtual || (is_local(&path) && Path::new(&path).is_dir()) {
        let item = item.or_else(|| SHCreateItemFromParsingName(&HSTRING::from(path.as_str()), None).ok());
        item.and_then(|item| item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()).map(|p| pwstr_take(p)).filter(|name| !name.is_empty())
    } else {
        None
    };
    let title = shown.unwrap_or_else(|| path.trim_end_matches('\\').rsplit('\\').next().unwrap_or(&path).to_string());
    let detail = if is_virtual { String::new() } else { path.clone() };
    Some(JumpItem { title, detail, open: JumpOpen::File(path) })
}

fn text_of(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)])
}

unsafe fn load_link(bytes: &[u8]) -> Option<IShellLinkW> {
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
    let stream = SHCreateMemStream(Some(bytes))?;
    link.cast::<IPersistStream>().ok()?.Load(&stream).ok()?;
    Some(link)
}

unsafe fn save_link(link: &IShellLinkW) -> Option<Vec<u8>> {
    let stream = SHCreateMemStream(None)?;
    link.cast::<IPersistStream>().ok()?.Save(&stream, true).ok()?;
    stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
    read_stream(&stream)
}

unsafe fn read_stream(stream: &IStream) -> Option<Vec<u8>> {
    let mut stat = STATSTG::default();
    stream.Stat(&mut stat, STATFLAG_NONAME).ok()?;
    let len = usize::try_from(stat.cbSize).ok().filter(|len| *len <= MAX_LINK * 4)?;
    let mut bytes = vec![0u8; len];
    let mut got = 0u32;
    stream.Read(bytes.as_mut_ptr() as *mut c_void, len as u32, Some(&mut got)).ok().ok()?;
    bytes.truncate(got as usize);
    Some(bytes)
}

/// Un acceso directo de una lista. Si solo apunta a un documento, cuenta como ese documento.
unsafe fn link_item(link: &IShellLinkW, bytes: &[u8]) -> Option<JumpItem> {
    let store = link.cast::<IPropertyStore>().ok();
    let own = |key| store.as_ref().map(|store| property(store, key)).unwrap_or_default();
    if !matches!(own(&KEY_SEPARATOR).as_str(), "" | "0") {
        return None;
    }
    let mut buf = [0u16; 2048];
    let path = link.GetPath(&mut buf, std::ptr::null_mut(), 0).map(|_| text_of(&buf)).unwrap_or_default();
    let mut buf = [0u16; 2048];
    let arguments = link.GetArguments(&mut buf).map(|_| text_of(&buf)).unwrap_or_default();

    let mut title = own(&KEY_TITLE);
    if title.starts_with('@') {
        let mut buf = [0u16; 512];
        title = SHLoadIndirectString(&HSTRING::from(title.as_str()), &mut buf, None).map(|_| text_of(&buf)).unwrap_or_default();
    }
    let is_program = [".exe", ".com", ".cmd", ".bat"].iter().any(|end| path.to_ascii_lowercase().ends_with(end));
    if arguments.is_empty() && !is_program {
        let (path, item) = if path.is_empty() {
            // Sin ruta: un sitio de Windows («Este equipo») o una aplicación de la Store.
            let pidl = link.GetIDList().ok()?;
            let item = SHCreateItemFromIDList::<IShellItem>(pidl).ok();
            CoTaskMemFree(Some(pidl as *const c_void));
            let name = item.as_ref().and_then(|item| item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok()).map(|p| pwstr_take(p)).unwrap_or_default();
            (name, item)
        } else {
            (path.clone(), None)
        };
        // Las tareas de la Store apuntan a la aplicación y el resto va en propiedades del acceso.
        if path.starts_with("::") && title.is_empty() || !path.is_empty() && !path.starts_with("::") && !path.contains('!') {
            let mut found = file_item(path, item)?;
            if !title.is_empty() {
                found.title = title;
            }
            return Some(found);
        }
    }
    if is_gone(&path) || bytes.len() > MAX_LINK {
        return None;
    }
    let mut buf = [0u16; 1024];
    let detail = link.GetDescription(&mut buf).map(|_| text_of(&buf)).ok().filter(|d| !d.is_empty() && !d.starts_with('@') && *d != title).unwrap_or_default();
    if title.is_empty() {
        title = Path::new(&path).file_stem().map(|s| s.to_string_lossy().to_string()).filter(|name| !name.is_empty())?;
    }
    Some(JumpItem { title, detail, open: JumpOpen::Link(bytes.into()) })
}

unsafe fn documents(app_id: &str, kind: APPDOCLISTTYPE) -> Vec<JumpItem> {
    if app_id.is_empty() {
        return Vec::new();
    }
    let read = || -> windows::core::Result<Vec<JumpItem>> {
        let lists: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
        lists.SetAppID(&HSTRING::from(app_id))?;
        let array: IObjectArray = lists.GetList(kind, ASK)?;
        let mut out = Vec::new();
        for i in 0..array.GetCount()?.min(ASK) {
            let Ok(object) = array.GetAt::<IUnknown>(i) else { continue };
            if let Ok(item) = object.cast::<IShellItem>() {
                let path = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).map(|p| pwstr_take(p)).unwrap_or_default();
                out.extend(file_item(path, Some(item)));
            } else if let Ok(link) = object.cast::<IShellLinkW>() {
                out.extend(save_link(&link).and_then(|bytes| link_item(&link, &bytes)));
            }
        }
        Ok(out)
    };
    read().unwrap_or_default()
}

unsafe fn pinned(folder: &Path, name: &str) -> Vec<JumpItem> {
    let file = folder.join("AutomaticDestinations").join(format!("{name}.automaticDestinations-ms"));
    if !std::fs::metadata(&file).is_ok_and(|m| m.len() <= MAX_FILE) {
        return Vec::new();
    }
    let path = wide(&file.to_string_lossy());
    let Ok(storage) = StgOpenStorage(PCWSTR(path.as_ptr()), None::<&IStorage>, STGM_READ | STGM_SHARE_DENY_WRITE, None, 0) else { return Vec::new() };
    let stream = |name: &str| storage.OpenStream(&HSTRING::from(name), None, STGM_READ | STGM_SHARE_EXCLUSIVE, 0).ok().and_then(|s| read_stream(&s));
    let Some(index) = stream("DestList") else { return Vec::new() };
    pinned_streams(&index)
        .iter()
        .take(ASK as usize)
        .filter_map(|name| stream(name))
        .filter_map(|bytes| link_item(&load_link(&bytes)?, &bytes))
        .collect()
}

/// «Mostrar elementos abiertos recientemente» de la Configuración de Windows.
fn tracks_documents() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced")
        .and_then(|key| key.get_value::<u32, _>("Start_TrackDocs"))
        .map_or(true, |on| on != 0)
}

fn custom_file(path: &Path) -> Vec<u8> {
    std::fs::metadata(path).ok().filter(|m| m.len() <= MAX_FILE).and_then(|_| std::fs::read(path).ok()).unwrap_or_default()
}

/// Hay programas que al arrancar se ponen un identificador que no consta en ningún otro sitio. Su
/// lista se reconoce porque las tareas los abren a ellos.
unsafe fn name_by_program(folder: &Path, exe: &str) -> Option<String> {
    let opens_it = |bytes: &[u8]| {
        let mut buf = [0u16; 2048];
        let Some(link) = load_link(bytes) else { return false };
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_ok() && text_of(&buf).eq_ignore_ascii_case(exe)
    };
    let files = std::fs::read_dir(folder.join("CustomDestinations")).ok()?.flatten().take(300);
    files.map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|e| e == "customDestinations-ms")).find_map(|path| {
        let data = custom_file(&path);
        // Mirar las primeras basta: todas las tareas de un programa suelen abrirlo a él.
        let found = categories(&data).iter().any(|c| matches!(c, Category::Tasks(links) if links.iter().take(3).any(|bytes| opens_it(bytes))));
        found.then(|| path.file_stem().map(|name| name.to_string_lossy().to_string())).flatten()
    })
}

/// Lo que hay guardado con ese nombre. Sin identificador no se pueden pedir los recientes.
unsafe fn read_list(folder: &Path, name: &str, app_id: &str, exe: &str) -> JumpList {
    let tracks = tracks_documents();
    let recent = || JumpSection { title: "Recientes".into(), items: documents(app_id, ADLT_RECENT) };
    let frequent = || JumpSection { title: "Frecuentes".into(), items: documents(app_id, ADLT_FREQUENT) };
    let items = |links: Vec<&[u8]>| links.into_iter().filter_map(|bytes| link_item(&load_link(bytes)?, bytes)).collect::<Vec<_>>();

    let (mut tasks, mut sections) = (Vec::new(), Vec::new());
    let custom = folder.join("CustomDestinations").join(format!("{name}.customDestinations-ms"));
    let custom = custom_file(&custom);
    let custom = categories(&custom);
    if custom.is_empty() && tracks {
        // Quien no pone nada tiene la lista de siempre; el Explorador, la de carpetas más usadas.
        sections.push(if app_id.eq_ignore_ascii_case(EXPLORER) { frequent() } else { recent() });
    }
    for category in custom {
        match category {
            Category::Tasks(links) => tasks.extend(items(links)),
            Category::Named(title, links) if tracks => sections.push(JumpSection { title, items: items(links) }),
            Category::Recent if tracks => sections.push(recent()),
            Category::Frequent if tracks => sections.push(frequent()),
            _ => {}
        }
    }
    JumpList::build(JumpApp { id: app_id.to_string(), exe: exe.to_string() }, tasks, pinned(folder, name), sections)
}

/// La lista de salto de una aplicación. Toca el disco: nunca desde el hilo de la interfaz.
pub fn jump_list(launch: &Launch, target: &str) -> JumpList {
    com_init();
    unsafe {
        let (ids, exe, from_path) = owners(launch, target);
        let folder = recent_folder().unwrap_or_default();
        let own = ids.iter().map(|id| read_list(&folder, &list_name(id), id, &exe)).find(|list| list.count() > 0);
        let other = || from_path.then(|| name_by_program(&folder, &exe)).flatten().map(|name| read_list(&folder, &name, "", &exe));
        let nothing = || JumpList { app: JumpApp { id: ids.first().cloned().unwrap_or_default(), exe: exe.clone() }, ..Default::default() };
        own.or_else(other).unwrap_or_else(nothing)
    }
}

// ---------------------------------------------------------------------------
// Abrir
// ---------------------------------------------------------------------------

/// Abre un elemento de la lista. Puede tardar lo que tarde en arrancar la aplicación.
pub fn jump_open(app: &JumpApp, item: &JumpItem) -> bool {
    com_init();
    unsafe {
        match &item.open {
            JumpOpen::File(path) if path.starts_with("::") => shell_open(&format!("shell:{path}"), None),
            JumpOpen::File(path) => open_with_app(app, path),
            JumpOpen::Link(bytes) => open_link(bytes),
        }
    }
}

/// Un archivo, con la aplicación de la que es la lista: `.txt` del Bloc de notas en el Bloc de notas
/// aunque se abran con otra cosa. Si no se puede, con la predeterminada.
unsafe fn open_with_app(app: &JumpApp, path: &str) -> bool {
    let extension = Path::new(path).extension().map(|e| format!(".{}", e.to_string_lossy()));
    let (Some(extension), false) = (extension, app.id.eq_ignore_ascii_case(EXPLORER)) else { return shell_open(path, None) };
    if app.id.contains('!') && activate_for_file(&app.id, path).is_ok() {
        return true;
    }
    handler_class(app, &extension).is_some_and(|class| open_as(path, &class))
        || !app.exe.is_empty() && shell_open(&app.exe, Some(&format!("\"{path}\"")))
        || shell_open(path, None)
}

/// Una aplicación de la Store abre archivos por aquí, no por su programa.
unsafe fn activate_for_file(app_id: &str, path: &str) -> windows::core::Result<u32> {
    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
    let items: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item)?;
    let manager: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
    manager.ActivateForFile(&HSTRING::from(app_id), &items, PCWSTR::null())
}

/// Abre un archivo como si fuera de esa clase. `IAssocHandler::Invoke` sería lo natural, pero puede
/// salir la ventana de elegir aplicación (visto en la CI) en vez de abrirse con la pedida.
unsafe fn open_as(path: &str, class: &str) -> bool {
    let (path, class) = (wide(path), wide(class));
    ShellExecuteExW(&mut SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_CLASSNAME | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(path.as_ptr()),
        lpClass: PCWSTR(class.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    })
    .is_ok()
}

/// La clase con la que esa aplicación tiene registrado ese tipo de archivo, si lo tiene.
unsafe fn handler_class(app: &JumpApp, extension: &str) -> Option<String> {
    let all = SHAssocEnumHandlers(&HSTRING::from(extension), ASSOC_FILTER_NONE).ok()?;
    for _ in 0..200 {
        let mut slot = [None];
        let mut got = 0u32;
        if all.Next(&mut slot, Some(&mut got)).is_err() || got == 0 {
            break;
        }
        let handler: IAssocHandler = slot[0].take()?;
        let name = handler.GetName().map(|p| pwstr_take(p)).unwrap_or_default();
        let id = handler.cast::<IObjectWithAppUserModelID>().and_then(|h| h.GetAppID()).map(|p| pwstr_take(p)).unwrap_or_default();
        if !app.exe.is_empty() && name.eq_ignore_ascii_case(&app.exe) || !id.is_empty() && id.eq_ignore_ascii_case(&app.id) {
            return handler.cast::<IObjectWithProgID>().and_then(|h| h.GetProgID()).map(|p| pwstr_take(p)).ok().filter(|class| !class.is_empty());
        }
    }
    None
}

/// Lo mismo que hacer doble clic en el acceso directo: respeta su carpeta, sus permisos y, en las de
/// la Store, cómo se activan.
unsafe fn open_link(bytes: &[u8]) -> bool {
    let Some(link) = load_link(bytes) else { return false };
    let invoke = || -> windows::core::Result<()> {
        let menu: IContextMenu = link.cast()?;
        let popup = CreatePopupMenu()?;
        let result = menu.QueryContextMenu(popup, 0, 1, 0x7FFF, CMF_DEFAULTONLY).ok().and_then(|_| {
            let chosen = GetMenuDefaultItem(popup, 0, GET_MENU_DEFAULT_ITEM_FLAGS(0));
            if chosen == u32::MAX {
                return Err(windows::core::Error::from(E_FAIL));
            }
            menu.InvokeCommand(&CMINVOKECOMMANDINFO {
                cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
                // El hilo acaba enseguida: que no deje nada a medias.
                fMask: SEE_MASK_NOASYNC,
                lpVerb: PCSTR((chosen - 1) as usize as *const u8),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            })
        });
        let _ = DestroyMenu(popup);
        result
    };
    invoke().is_ok()
}
