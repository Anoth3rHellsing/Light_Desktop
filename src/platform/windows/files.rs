//! Los archivos del escritorio: qué hay, avisos de cambios, arrastrar y soltar, y las operaciones.
//!
//! Aquí no se toca ningún archivo directamente: se le pide al shell de Windows, que es quien pregunta,
//! resuelve los nombres repetidos, usa la Papelera y sabe deshacer. Cada operación va en su hilo, con
//! su ventana: la interfaz no espera a nadie. El hilo que vigila el escritorio es también el que
//! recibe lo que se suelta en él.

use super::*;
use crate::platform::{is_system_item, DeskDone, DeskHost, DeskKey, DeskOp, DeskWant, BIN, THIS_PC};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize};
use std::sync::OnceLock;
use windows::core::{implement, IUnknown, Ref, HRESULT};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET};

// ---------------------------------------------------------------------------
// Qué hay en el escritorio
// ---------------------------------------------------------------------------

/// Escritorio del usuario y el que comparten todos.
fn desktop_folders() -> Vec<PathBuf> {
    unsafe { [&FOLDERID_Desktop, &FOLDERID_PublicDesktop].into_iter().filter_map(|id| super::known_folder(id)).collect() }
}

unsafe fn system_item(path: &str, icon: String) -> Option<DesktopItem> {
    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
    let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).map(|p| pwstr_take(p)).ok()?;
    Some(DesktopItem { name, path: path.to_string(), is_dir: true, group: "Accesos", icon })
}

/// Lo que enseña el escritorio: la Papelera y Este equipo si se han pedido, y los archivos de las
/// carpetas Escritorio (usuario y pública).
pub fn desktop_items(want: DeskWant) -> Vec<DesktopItem> {
    com_init();
    let mut out: Vec<DesktopItem> = Vec::new();
    for root in desktop_folders() {
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0 {
                continue;
            }
            let file_name = entry.file_name().to_string_lossy().to_string();
            if file_name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let is_dir = meta.is_dir();
            let path = entry.path().to_string_lossy().to_string();
            out.push(DesktopItem { name: shown_name(&file_name, is_dir).to_string(), icon: path.clone(), path, is_dir, group: desktop_group(&file_name, is_dir) });
        }
    }
    out.sort_by_cached_key(|item| item.name.to_lowercase());
    out.dedup_by(|a, b| a.path == b.path);
    // Los del sistema, los primeros.
    unsafe {
        if want.bin {
            let state = if bin_has_something() { "?full" } else { "?empty" };
            out.splice(0..0, system_item(BIN, format!("{BIN}{state}")));
        }
        if want.this_pc {
            out.splice(0..0, system_item(THIS_PC, THIS_PC.to_string()));
        }
    }
    out
}

/// La carpeta de este usuario en la Papelera de cada disco fijo.
fn bin_folders() -> Vec<PathBuf> {
    static SID: OnceLock<Option<String>> = OnceLock::new();
    const DRIVE_FIXED: u32 = 3;
    let Some(sid) = SID.get_or_init(user_sid) else { return Vec::new() };
    let drives = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|bit| drives & (1 << bit) != 0)
        .map(|bit| format!("{}:\\", (b'A' + bit) as char))
        .filter(|root| unsafe { GetDriveTypeW(&HSTRING::from(root.as_str())) } == DRIVE_FIXED)
        .map(|root| Path::new(&root).join("$Recycle.Bin").join(sid))
        .collect()
}

/// Basta encontrar algo con su ficha: preguntárselo a Windows las cuenta todas, y puede haber miles.
/// Una ficha (`$I…`) sin su archivo (`$R…`) no cuenta: Windows deja alguna al restaurar.
fn bin_has_something() -> bool {
    bin_folders().iter().any(|dir| {
        std::fs::read_dir(dir).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let card = name.get(..2).is_some_and(|start| start.eq_ignore_ascii_case("$I"));
                card && dir.join(format!("$R{}", &name[2..])).symlink_metadata().is_ok()
            })
        })
    })
}

/// El icono de la Papelera según esté llena o vacía: el que haya elegido el usuario o el de Windows.
/// Preguntando por el elemento, Windows contesta a veces con el de hace un momento.
pub(super) fn bin_icon(key: &str, size: u32) -> Option<Option<IconImage>> {
    let state = key.strip_prefix(BIN)?.strip_prefix('?')?;
    unsafe {
        let class = format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\CLSID\\{}\\DefaultIcon", &BIN[2..]);
        let chosen = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(class).and_then(|key| key.get_value::<String, _>(state)).ok();
        let load = |file: &[u16], index: i32| {
            let mut icon = HICON::default();
            let found = SHDefExtractIconW(PCWSTR(file.as_ptr()), index, 0, Some(&mut icon), None, size).is_ok() && !icon.is_invalid();
            found.then(|| {
                let image = tray::icon_to_image(icon);
                let _ = DestroyIcon(icon);
                image
            })?
        };
        let custom = chosen.and_then(|location| {
            let mut file = wide(&location);
            file.resize(file.len().max(260), 0);
            let index = PathParseIconLocationW(PWSTR(file.as_mut_ptr()));
            load(&file, index)
        });
        Some(custom.or_else(|| {
            let mut info = SHSTOCKICONINFO { cbSize: std::mem::size_of::<SHSTOCKICONINFO>() as u32, ..Default::default() };
            SHGetStockIconInfo(if state == "full" { SIID_RECYCLERFULL } else { SIID_RECYCLER }, SHGSI_ICONLOCATION, &mut info).ok()?;
            let file = info.szPath;
            load(&file, info.iIcon)
        }))
    }
}

// ---------------------------------------------------------------------------
// Los mismos elementos, como los ve el shell
// ---------------------------------------------------------------------------

/// Elementos del Escritorio de Windows, que junta la carpeta del usuario, la pública y los del
/// sistema: así un menú o un arrastre pueden llevar de todo a la vez, como en el Explorador.
pub(super) struct Children {
    pub folder: IShellFolder,
    list: Vec<*mut ITEMIDLIST>,
}

impl Drop for Children {
    fn drop(&mut self) {
        for item in &self.list {
            unsafe { ILFree(Some(*item)) };
        }
    }
}

unsafe fn name_in(folder: &IShellFolder, item: *const ITEMIDLIST, how: SHGDNF) -> String {
    let mut name = STRRET::default();
    if folder.GetDisplayNameOf(item, how, &mut name).is_err() {
        return String::new();
    }
    let mut text = PWSTR::null();
    match StrRetToStrW(&mut name, Some(item), &mut text) {
        Ok(()) => pwstr_take(text),
        Err(_) => String::new(),
    }
}

impl Children {
    /// `None` si falta alguno: antes no hacer nada que hacerlo con parte de lo elegido.
    pub unsafe fn find(paths: &[String]) -> Option<Children> {
        Children::among(SHGetDesktopFolder().ok()?, paths)
    }

    unsafe fn among(folder: IShellFolder, paths: &[String]) -> Option<Children> {
        let mut found: Vec<*mut ITEMIDLIST> = vec![std::ptr::null_mut(); paths.len()];
        for (slot, path) in found.iter_mut().zip(paths).filter(|(_, path)| is_system_item(path)) {
            let mut attributes = 0;
            let _ = folder.ParseDisplayName(HWND::default(), None, &HSTRING::from(path.as_str()), None, slot, &mut attributes);
        }
        let mut left = found.iter().filter(|item| item.is_null()).count();
        let mut items = None;
        if left > 0 && folder.EnumObjects(HWND::default(), (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0 | SHCONTF_INCLUDEHIDDEN.0) as u32, &mut items).is_ok() {
            while let Some(items) = items.as_ref().filter(|_| left > 0) {
                let mut slot = [std::ptr::null_mut()];
                if items.Next(&mut slot, None) != S_OK || slot[0].is_null() {
                    break;
                }
                let path = name_in(&folder, slot[0], SHGDN_FORPARSING).to_lowercase();
                match (0..paths.len()).find(|i| found[*i].is_null() && paths[*i].to_lowercase() == path) {
                    Some(i) => {
                        found[i] = slot[0];
                        left -= 1;
                    }
                    None => ILFree(Some(slot[0])),
                }
            }
        }
        let children = Children { folder, list: found };
        (!children.list.is_empty() && children.list.iter().all(|item| !item.is_null())).then_some(children)
    }

    /// El objeto que hace de menú, de destino o de datos de estos elementos.
    pub unsafe fn object<T: Interface>(&self, owner: HWND) -> windows::core::Result<T> {
        let list: Vec<*const ITEMIDLIST> = self.list.iter().map(|item| *item as *const _).collect();
        self.folder.GetUIObjectOf(owner, &list, None)
    }
}

// ---------------------------------------------------------------------------
// Un hilo por operación
// ---------------------------------------------------------------------------

const HAND_BACK: u32 = WM_APP + 1;

/// Devuelve el teclado al escritorio si lo tiene algo de esta operación (o nadie). Si el usuario se ha
/// ido entretanto a otra ventana, allí se queda.
pub(super) unsafe fn hand_back(owner: HWND) {
    let front = GetForegroundWindow();
    let ours = front.is_invalid()
        || front == owner
        || GetWindow(front, GW_OWNER).is_ok_and(|parent| parent == owner)
        || GetWindowThreadProcessId(front, None) == GetCurrentThreadId();
    if ours {
        take_focus(hwnd_of(FOCUSED.load(Ordering::Relaxed)));
    }
}

thread_local! {
    /// La última ventana que ha estado delante, si era la del progreso de una operación nuestra.
    static PROGRESS: Cell<isize> = const { Cell::new(0) };
}

/// Al terminar, la ventana de progreso de Windows desaparece y el teclado pasa a la que haya detrás,
/// que nunca es el escritorio: la tecla siguiente se la llevaría otro programa. Si sigue a la vista
/// es que el usuario se ha ido a otra ventana, y allí se queda.
unsafe extern "system" fn on_front(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    let own = pid_of(hwnd) == GetCurrentProcessId();
    let progress = own && class_of(hwnd) == "OperationStatusWindow";
    let before = PROGRESS.replace(if progress { id_of(hwnd) } else { 0 });
    if before != 0 && !own && !IsWindowVisible(hwnd_of(before)).as_bool() && GetForegroundWindow() == hwnd {
        take_focus(hwnd_of(FOCUSED.load(Ordering::Relaxed)));
    }
}

unsafe extern "system" fn owner_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Una pregunta de Windows está a punto de cerrarse: si no, el teclado pasaría a la ventana que
    // haya detrás y la tecla siguiente ya no sería para el escritorio.
    if msg == WM_ENABLE && wparam.0 != 0 {
        hand_back(hwnd);
    }
    // Lo mismo si al cerrarse una suya Windows se lo da a esta, que no se ve. Con el menú abierto sí
    // le toca tenerlo.
    if msg == WM_ACTIVATE && wparam.0 & 0xFFFF != 0 {
        let _ = PostMessageW(Some(hwnd), HAND_BACK, WPARAM(0), LPARAM(0));
    }
    if msg == HAND_BACK && !contextmenu::is_open() {
        hand_back(hwnd);
        return LRESULT(0);
    }
    match contextmenu::menu_message(msg, wparam, lparam) {
        Some(result) => result,
        None => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// La ventana, que no se ve, de la que cuelgan los menús y las preguntas de Windows: en medio de la
/// pantalla en la que está el ratón, para que salgan ahí.
unsafe fn owner_window() -> HWND {
    let Ok(module) = GetModuleHandleW(None) else { return HWND::default() };
    let class = w!("LightDesktop.Archivos");
    // Las siguientes veces ya está registrada.
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(owner_proc), hInstance: HINSTANCE(module.0), lpszClassName: class, ..Default::default() });
    let monitors = monitors();
    let [x, y] = monitors.get(cursor_monitor()).map_or([0, 0], |m| [m.x + m.width / 2, m.y + m.height / 2]);
    CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("LightDesktop"), WS_POPUP, x, y, 0, 0, None, None, Some(HINSTANCE(module.0)), None).unwrap_or_default()
}

unsafe fn pump_messages() {
    let mut msg = MSG::default();
    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

/// Hace algo en un hilo nuevo, con COM y una ventana. Después el hilo se queda un rato durmiendo: el
/// programa en el que se ha soltado algo, o el propio Windows, pueden seguir leyendo de los objetos
/// que nacieron en él. `settled` se mira mientras tanto, cada medio segundo, hasta que dice que sí.
fn on_own_thread(name: &str, work: impl FnOnce(HWND) -> Box<dyn FnMut() -> bool> + Send + 'static) {
    const LINGER: Duration = Duration::from_secs(60);
    let _ = std::thread::Builder::new().name(name.to_string()).spawn(move || unsafe {
        let _ = OleInitialize(None);
        // Windows cuenta aquí los hilos que ha lanzado y que todavía dependen de este.
        let mut running = Box::new(0i32);
        let mut thread_ref: Option<IUnknown> = None;
        let _ = SHCreateThreadRef(&mut *running, &mut thread_ref);
        let _ = SHSetThreadRef(thread_ref.as_ref());
        let owner = owner_window();
        let hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_front), 0, 0, WINEVENT_OUTOFCONTEXT);
        let mut settled = work(owner);
        let ended = Instant::now();
        let mut done = false;
        loop {
            done = done || settled();
            let busy = std::ptr::read_volatile(&*running) > 1;
            let left = LINGER.saturating_sub(ended.elapsed());
            if left.is_zero() && !busy {
                break;
            }
            // Una operación larga no necesita que se la mire tan a menudo.
            let wait = if !done && !left.is_zero() { Duration::from_millis(500) } else { left.max(Duration::from_secs(5)) };
            MsgWaitForMultipleObjectsEx(None, wait.as_millis() as u32, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            pump_messages();
        }
        let _ = UnhookWinEvent(hook);
        let _ = DestroyWindow(owner);
        let _ = SHSetThreadRef(None);
        drop(thread_ref);
        OleUninitialize();
    });
}

/// Sin nada pendiente después.
fn finished() -> Box<dyn FnMut() -> bool> {
    Box::new(|| true)
}

// ---------------------------------------------------------------------------
// Operaciones
// ---------------------------------------------------------------------------

/// Lo que se puede deshacer con Ctrl+Z desde el escritorio. El «deshacer» de Windows lo lleva
/// Explorer (y también recibe estas operaciones); como shell no hay Explorer que lo lleve.
enum Undo {
    Renamed { now: String, before: String },
    /// Las rutas que tienen ahora dentro de la Papelera.
    Deleted(Vec<String>),
}

static UNDO: Mutex<Vec<Undo>> = Mutex::new(Vec::new());

fn remember(step: Undo) {
    let mut steps = UNDO.lock();
    if steps.len() >= 20 {
        steps.remove(0);
    }
    steps.push(step);
}

pub fn desktop_can_undo() -> bool {
    !UNDO.lock().is_empty()
}

/// Lo que cuenta Windows de cada elemento mientras trabaja.
#[derive(Default)]
struct Log {
    created: Option<String>,
    binned: Vec<String>,
}

#[implement(IFileOperationProgressSink)]
struct Sink(Rc<RefCell<Log>>);

unsafe fn full_path(item: &IShellItem) -> Option<String> {
    item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok().map(|p| pwstr_take(p)).filter(|path| !path.is_empty())
}

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn PostDeleteItem(&self, _flags: u32, _item: Ref<IShellItem>, result: HRESULT, binned: Ref<IShellItem>) -> windows::core::Result<()> {
        // Sin sitio en la Papelera no hay nada que recuperar.
        if let Some(binned) = binned.as_ref().filter(|_| result.is_ok()) {
            if let Ok(path) = unsafe { binned.GetDisplayName(SIGDN_FILESYSPATH).map(|p| pwstr_take(p)) } {
                self.0.borrow_mut().binned.push(path);
            }
        }
        Ok(())
    }
    fn PostNewItem(&self, _flags: u32, _folder: Ref<IShellItem>, _name: &PCWSTR, _template: &PCWSTR, _attributes: u32, result: HRESULT, item: Ref<IShellItem>) -> windows::core::Result<()> {
        if let Some(item) = item.as_ref().filter(|_| result.is_ok()) {
            self.0.borrow_mut().created = unsafe { full_path(item) };
        }
        Ok(())
    }
    fn StartOperations(&self) -> windows::core::Result<()> { Ok(()) }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> { Ok(()) }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> { Ok(()) }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> { Ok(()) }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> { Ok(()) }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> { Ok(()) }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> { Ok(()) }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> { Ok(()) }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> windows::core::Result<()> { Ok(()) }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> { Ok(()) }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> { Ok(()) }
    fn ResetTimer(&self) -> windows::core::Result<()> { Ok(()) }
    fn PauseTimer(&self) -> windows::core::Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> windows::core::Result<()> { Ok(()) }
}

/// Prepara una operación de Windows, la deja hacer y devuelve lo que ha contado.
unsafe fn operate(owner: HWND, flags: FILEOPERATION_FLAGS, plan: impl FnOnce(&IFileOperation) -> windows::core::Result<()>) -> windows::core::Result<Log> {
    let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
    operation.SetOwnerWindow(owner)?;
    operation.SetOperationFlags(flags)?;
    let log = Rc::new(RefCell::new(Log::default()));
    let sink: IFileOperationProgressSink = Sink(log.clone()).into();
    let cookie = operation.Advise(&sink)?;
    plan(&operation)?;
    let result = operation.PerformOperations();
    let _ = operation.Unadvise(cookie);
    let log = log.take();
    result.map(|()| log)
}

unsafe fn item_at(path: &str) -> windows::core::Result<IShellItem> {
    SHCreateItemFromParsingName(&HSTRING::from(path), None)
}

pub(super) unsafe fn delete(owner: HWND, paths: &[String], forever: bool) -> windows::core::Result<()> {
    // Sin FOF_ALLOWUNDO se borra del todo, y Windows lo pregunta. Con él va a la Papelera, y si no
    // cabe o la unidad no tiene, también pregunta.
    let flags = if forever { FILEOPERATION_FLAGS(0) } else { FOF_ALLOWUNDO | FOF_WANTNUKEWARNING | FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD };
    let log = operate(owner, flags, |operation| {
        for path in paths.iter().filter(|path| !is_system_item(path)) {
            operation.DeleteItem(&item_at(path)?, None)?;
        }
        Ok(())
    })?;
    if !log.binned.is_empty() {
        remember(Undo::Deleted(log.binned));
    }
    Ok(())
}

/// Cambia el nombre como lo hace el Explorador: es la carpeta quien avisa si cambia la extensión y
/// pregunta si el nombre ya existe. Devuelve la ruta nueva.
unsafe fn rename(owner: HWND, path: &str, name: &str) -> windows::core::Result<String> {
    let children = Children::find(&[path.to_string()]).ok_or(windows::core::Error::from(ERROR_FILE_NOT_FOUND))?;
    // FORPARSING: el nombre va entero. Sin eso, con las extensiones ocultas Windows la añade otra vez.
    let how = if is_system_item(path) { SHGDN_INFOLDER } else { SHGDNF(SHGDN_INFOLDER.0 | SHGDN_FORPARSING.0) };
    let mut renamed = std::ptr::null_mut();
    children.folder.SetNameOf(Some(owner), children.list[0], &HSTRING::from(name), how, Some(&mut renamed))?;
    if renamed.is_null() {
        // Los del sistema no cambian de sitio al cambiar de nombre.
        return Ok(path.to_string());
    }
    let now = name_in(&children.folder, renamed, SHGDN_FORPARSING);
    ILFree(Some(renamed));
    Ok(now)
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default()
}

unsafe fn undo(owner: HWND) -> windows::core::Result<Option<DeskDone>> {
    // Lo que se quiere deshacer puede estar acabando todavía. Esta misma operación también cuenta.
    let asked = Instant::now();
    while RUNNING.load(Ordering::Relaxed) > 1 && asked.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(30));
    }
    let step = UNDO.lock().pop();
    match step {
        Some(Undo::Renamed { now, before }) => {
            let back = rename(owner, &now, &before)?;
            Ok(Some(DeskDone::Renamed { from: now, to: back }))
        }
        Some(Undo::Deleted(items)) => {
            let bin: IShellItem = SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
            let children = Children::among(bin.BindToHandler(None, &BHID_SFObject)?, &items).ok_or(windows::core::Error::from(ERROR_FILE_NOT_FOUND))?;
            let menu: IContextMenu = children.object(owner)?;
            contextmenu::invoke(&menu, owner, "undelete")?;
            Ok(None)
        }
        None => Ok(None),
    }
}

unsafe fn new_item(owner: HWND, name: &str, attributes: FILE_FLAGS_AND_ATTRIBUTES) -> windows::core::Result<Option<DeskDone>> {
    let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)?;
    let flags = FOF_ALLOWUNDO | FOF_RENAMEONCOLLISION | FOFX_ADDUNDORECORD;
    let log = operate(owner, flags, |operation| operation.NewItem(&folder, attributes.0, &HSTRING::from(name), None, None))?;
    Ok(log.created.map(DeskDone::Created))
}

fn drop_effect_format() -> FORMATETC {
    let kind = unsafe { RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) };
    FORMATETC { cfFormat: kind as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

/// Copiar y cortar son lo mismo: la diferencia es lo que se pide que haga quien lo pegue.
unsafe fn to_clipboard(owner: HWND, paths: &[String], cut: bool) -> windows::core::Result<()> {
    let children = Children::find(paths).ok_or(windows::core::Error::from(ERROR_FILE_NOT_FOUND))?;
    let data: IDataObject = children.object(owner)?;
    let memory = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of::<u32>())?;
    let slot = GlobalLock(memory) as *mut u32;
    if !slot.is_null() {
        *slot = if cut { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0 };
        let _ = GlobalUnlock(memory);
    }
    let medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: memory }, pUnkForRelease: std::mem::ManuallyDrop::new(None) };
    data.SetData(&drop_effect_format(), &medium, true)?;
    OleSetClipboard(&data)?;
    // Se deja copiado: el portapapeles sigue valiendo cuando este hilo ya no esté.
    OleFlushClipboard()
}

unsafe fn wanted_effect(data: &IDataObject) -> Option<DROPEFFECT> {
    let mut medium = data.GetData(&drop_effect_format()).ok()?;
    let slot = GlobalLock(medium.u.hGlobal) as *const u32;
    let effect = (!slot.is_null()).then(|| *slot);
    let _ = GlobalUnlock(medium.u.hGlobal);
    ReleaseStgMedium(&mut medium);
    effect.map(|bits| DROPEFFECT(bits & (DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0))).filter(|effect| effect.0 != 0)
}

/// Los archivos (con ruta) que lleva algo que se arrastra o está en el portapapeles.
unsafe fn paths_in(data: &IDataObject) -> Vec<PathBuf> {
    let format = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    let Ok(mut medium) = data.GetData(&format) else { return Vec::new() };
    let files = HDROP(medium.u.hGlobal.0);
    let count = DragQueryFileW(files, u32::MAX, None);
    let paths = (0..count)
        .map(|i| {
            let mut buffer = vec![0u16; DragQueryFileW(files, i, None) as usize + 1];
            let len = DragQueryFileW(files, i, Some(&mut buffer)) as usize;
            PathBuf::from(String::from_utf16_lossy(&buffer[..len]))
        })
        .collect();
    ReleaseStgMedium(&mut medium);
    paths
}

/// Pegar es soltar en la carpeta del Escritorio lo que hay en el portapapeles, con la tecla que
/// corresponde a si se copió o se cortó: es lo que hace el Explorador.
unsafe fn paste(owner: HWND) -> windows::core::Result<Box<dyn FnMut() -> bool>> {
    let data = OleGetClipboard()?;
    let effect = wanted_effect(&data).unwrap_or(DROPEFFECT_COPY);
    let keys = if effect.contains(DROPEFFECT_COPY) { MK_CONTROL } else if effect.contains(DROPEFFECT_MOVE) { MK_SHIFT } else { MK_CONTROL | MK_SHIFT };
    let target: IDropTarget = SHGetDesktopFolder()?.CreateViewObject(owner)?;
    let at = POINTL::default();
    let mut now = effect;
    target.DragEnter(&data, keys | MK_LBUTTON, at, &mut now)?;
    let mut now = effect;
    target.Drop(&data, keys | MK_LBUTTON, at, &mut now)?;
    if effect.contains(DROPEFFECT_COPY) {
        return Ok(finished());
    }
    // Lo cortado se pega una vez: cuando ya no está donde estaba, el portapapeles se vacía.
    let (moved, mark) = (paths_in(&data), GetClipboardSequenceNumber());
    Ok(Box::new(move || {
        if moved.is_empty() || GetClipboardSequenceNumber() != mark {
            return true;
        }
        if moved.iter().any(|path| path.exists()) {
            return false;
        }
        let _ = OleSetClipboard(None);
        true
    }))
}

/// ¿Hay en el portapapeles algo que se pueda pegar en una carpeta?
pub fn clipboard_has_files() -> bool {
    unsafe {
        let virtual_files = RegisterClipboardFormatW(CFSTR_FILEDESCRIPTORW);
        IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() || IsClipboardFormatAvailable(virtual_files).is_ok()
    }
}

/// Cambia cada vez que alguien copia algo.
pub fn clipboard_mark() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// El texto del portapapeles, para pegarlo al cambiar un nombre.
pub fn clipboard_text() -> Option<String> {
    unsafe {
        OpenClipboard(None).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|handle| {
            let memory = HGLOBAL(handle.0);
            let start = GlobalLock(memory) as *const u16;
            let text = (!start.is_null()).then(|| {
                let all = std::slice::from_raw_parts(start, GlobalSize(memory) / 2);
                String::from_utf16_lossy(&all[..all.iter().position(|c| *c == 0).unwrap_or(all.len())])
            });
            let _ = GlobalUnlock(memory);
            text
        });
        let _ = CloseClipboard();
        text
    }
}

/// Operaciones en marcha.
static RUNNING: AtomicUsize = AtomicUsize::new(0);

fn first_word(text: &str) -> String {
    text.split([' ', '(']).next().unwrap_or_default().to_string()
}

/// Se lo pide a Windows en un hilo aparte. `reply` se llama desde ese hilo, si hay algo que contar.
pub fn desktop_do(op: DeskOp, reply: impl Fn(DeskDone) + Send + 'static) {
    let what = first_word(&format!("{op:?}"));
    note(format!("{what}…"));
    RUNNING.fetch_add(1, Ordering::Relaxed);
    on_own_thread("ld-files", move |owner| unsafe {
        let mut after = finished();
        let result = match &op {
            DeskOp::Open(paths) => {
                for path in paths {
                    // Las carpetas del sistema se abren como el Explorador abre «Este equipo».
                    let ok = if is_system_item(path) { shell_open("explorer.exe", Some(path)) } else { super::open_path(path) };
                    if !ok {
                        reply(DeskDone::Failed(format!("Windows no ha podido abrir «{}».", file_name(path))));
                    }
                }
                Ok(None)
            }
            DeskOp::Menu { paths, at, extended } => contextmenu::show(owner, paths, *at, *extended),
            DeskOp::Delete { paths, forever } => delete(owner, paths, *forever).map(|()| None),
            DeskOp::Rename { path, name } => rename(owner, path, name).map(|now| {
                if !is_system_item(path) && now != *path {
                    remember(Undo::Renamed { now: now.clone(), before: file_name(path) });
                }
                Some(DeskDone::Renamed { from: path.clone(), to: now })
            }),
            DeskOp::Copy(paths) => to_clipboard(owner, paths, false).map(|()| None),
            DeskOp::Cut(paths) => to_clipboard(owner, paths, true).map(|()| Some(DeskDone::Cut(paths.clone()))),
            DeskOp::Paste => paste(owner).map(|check| {
                after = check;
                None
            }),
            DeskOp::NewFolder => new_item(owner, "Nueva carpeta", FILE_ATTRIBUTE_DIRECTORY),
            DeskOp::NewText => new_item(owner, "Nuevo documento de texto.txt", FILE_ATTRIBUTE_NORMAL),
            DeskOp::Undo => undo(owner),
        };
        // Sin las rutas: solo qué se pedía y cómo ha acabado.
        let end = match &result {
            Ok(done) => done.as_ref().map_or("bien".to_string(), |done| first_word(&format!("{done:?}"))),
            Err(error) => error.to_string(),
        };
        note(format!("{what}: {end}"));
        match result {
            Ok(Some(done)) => reply(done),
            Ok(None) => {}
            // De los demás fallos avisa Windows, que tiene el detalle.
            Err(error) if error.code() == HRESULT::from(ERROR_FILE_NOT_FOUND) => reply(DeskDone::Failed("Ya no está en el escritorio.".into())),
            Err(_) => {}
        }
        RUNNING.fetch_sub(1, Ordering::Relaxed);
        hand_back(owner);
        desktop_refresh();
        after
    });
}

/// Lo último que se ha pedido y cómo ha acabado, para las pruebas.
static LAST: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(super) fn note(what: String) {
    let mut last = LAST.lock();
    if last.len() >= 6 {
        last.remove(0);
    }
    last.push(what);
}

/// Teclas y clics que han llegado al escritorio, y los clics que han llegado sin moverse antes por él.
static GOT: [AtomicUsize; 3] = [AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0)];
/// El ratón no está sobre el escritorio.
static AWAY: AtomicBool = AtomicBool::new(true);

pub fn desktop_last() -> String {
    let [keys, clicks, blind] = [0, 1, 2].map(|i| GOT[i].load(Ordering::Relaxed));
    format!("{} · {keys} teclas, {clicks} clics ({blind} sin moverse)", LAST.lock().join(", "))
}

// ---------------------------------------------------------------------------
// La ventana del escritorio
// ---------------------------------------------------------------------------

/// Mientras la coloca `place_desktop`. El resto del tiempo nadie la cambia de altura: al tomar el
/// teclado, Windows la pondría delante de todo.
static PLACING: AtomicBool = AtomicBool::new(false);
/// Se está escribiendo un nombre: las teclas son del texto.
static TYPING: AtomicBool = AtomicBool::new(false);
static KEYS: Mutex<Vec<DeskKey>> = Mutex::new(Vec::new());

pub(super) unsafe fn while_placing<T>(place: impl FnOnce() -> T) -> T {
    PLACING.store(true, Ordering::Relaxed);
    let result = place();
    PLACING.store(false, Ordering::Relaxed);
    result
}

unsafe fn desk_key(vk: u16) -> Option<DeskKey> {
    let down = |key: VIRTUAL_KEY| GetKeyState(key.0 as i32) < 0;
    let (ctrl, shift, alt) = (down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU));
    let paste = (vk == b'V' as u16 && ctrl && !shift && !alt) || (vk == VK_INSERT.0 && shift && !ctrl);
    if paste {
        return Some(DeskKey::Paste);
    }
    if TYPING.load(Ordering::Relaxed) {
        return None;
    }
    match VIRTUAL_KEY(vk) {
        VK_DELETE if shift && !ctrl => Some(DeskKey::DeleteForever),
        VK_APPS => Some(DeskKey::Menu),
        VK_F10 if shift => Some(DeskKey::Menu),
        _ => None,
    }
}

/// Está con los controles comunes, que no se usan para nada más.
const WM_MOUSELEAVE: u32 = 0x02A3;

unsafe extern "system" fn desk_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => _ = GOT[0].fetch_add(1, Ordering::Relaxed),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            GOT[1].fetch_add(1, Ordering::Relaxed);
            // Si se acaba de cerrar una ventana que estaba debajo del ratón, el clic puede llegar sin
            // que antes se haya movido por aquí, y sin saber dónde está el ratón no se le hace caso.
            if AWAY.swap(false, Ordering::Relaxed) {
                GOT[2].fetch_add(1, Ordering::Relaxed);
                DefSubclassProc(hwnd, WM_MOUSEMOVE, wparam, lparam);
            }
        }
        WM_MOUSEMOVE => AWAY.store(false, Ordering::Relaxed),
        WM_MOUSELEAVE => AWAY.store(true, Ordering::Relaxed),
        _ => {}
    }
    match msg {
        // El teclado, en cuanto se pulsa y no al dibujar: en un equipo lento la tecla siguiente
        // llegaría antes, y sería para la ventana que estuviera delante.
        WM_MOUSEACTIVATE => {
            let takes = HOST.get().is_none_or(|host| (host.clicked)());
            TAKES.store(takes, Ordering::Relaxed);
            if !takes {
                return LRESULT(MA_NOACTIVATE as isize);
            }
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN if TAKES.swap(true, Ordering::Relaxed) => {
            FOCUSED.store(id_of(hwnd), Ordering::Relaxed);
            take_focus(hwnd);
        }
        WM_WINDOWPOSCHANGING if !PLACING.load(Ordering::Relaxed) => {
            let position = &mut *(lparam.0 as *mut WINDOWPOS);
            position.flags |= SWP_NOZORDER;
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if let Some(key) = desk_key(wparam.0 as u16) {
                KEYS.lock().push(key);
                if let Some(host) = HOST.get() {
                    (host.wake)();
                }
                return LRESULT(0);
            }
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

/// Las teclas que han llegado desde la última vez. `typing`: ahora se está escribiendo un nombre.
pub fn desktop_keys(typing: bool) -> Vec<DeskKey> {
    TYPING.store(typing, Ordering::Relaxed);
    std::mem::take(&mut *KEYS.lock())
}

/// El último escritorio en el que se ha pulsado.
static FOCUSED: AtomicIsize = AtomicIsize::new(0);
/// El clic que está llegando le da el teclado.
static TAKES: AtomicBool = AtomicBool::new(true);

/// Le da el teclado a una capa de escritorio, sin moverla del fondo.
unsafe fn take_focus(hwnd: HWND) {
    if GetForegroundWindow() != hwnd && !SetForegroundWindow(hwnd).as_bool() {
        note("sin permiso para tomar el teclado".into());
    }
}

/// Prepara una capa de escritorio recién creada: se queda al fondo y acepta archivos. Desde el hilo
/// de la interfaz; se puede repetir sin coste.
pub(super) unsafe fn adopt(monitor: usize, hwnd: HWND) {
    if ex_style(hwnd).contains(WS_EX_ACCEPTFILES) {
        DragAcceptFiles(hwnd, false);
    }
    let mark = w!("LightDesktopFiles");
    if !GetPropW(hwnd, mark).is_invalid() || HOST.get().is_none() {
        return;
    }
    let _ = SetPropW(hwnd, mark, Some(HANDLE(1 as *mut c_void)));
    let _ = SetWindowSubclass(hwnd, Some(desk_proc), 0x4C46, 0);
    // El destino de la biblioteca de ventanas lo registró este hilo y solo él puede quitarlo; el
    // nuestro lo pone el hilo que vigila, para que un arrastre lento no pare la interfaz.
    let _ = RevokeDragDrop(hwnd);
    QUEUE.lock().windows.push((monitor, id_of(hwnd)));
    ring();
}

// ---------------------------------------------------------------------------
// Avisos de cambios
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Queue {
    refresh: bool,
    windows: Vec<(usize, isize)>,
}

static HOST: OnceLock<DeskHost> = OnceLock::new();
static QUEUE: Mutex<Queue> = Mutex::new(Queue { refresh: false, windows: Vec::new() });
/// Despierta al hilo que vigila.
static BELL: OnceLock<isize> = OnceLock::new();

fn ring() {
    if let Some(bell) = BELL.get() {
        let _ = unsafe { SetEvent(HANDLE(*bell as *mut c_void)) };
    }
}

/// Vuelve a leer el escritorio.
pub fn desktop_refresh() {
    QUEUE.lock().refresh = true;
    ring();
}

/// Carpetas de las que Windows avisa cuando cambian.
struct Watch {
    folder: PathBuf,
    handle: HANDLE,
}

impl Watch {
    fn new(folder: PathBuf) -> Option<Watch> {
        let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES;
        let inside = folder.ends_with("$Recycle.Bin");
        let handle = unsafe { FindFirstChangeNotificationW(&HSTRING::from(folder.as_path()), inside, what) }.ok().filter(|handle| !handle.is_invalid())?;
        Some(Watch { folder, handle })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = unsafe { FindCloseChangeNotification(self.handle) };
    }
}

/// Las del Escritorio y, de las Papeleras, solo la del disco de Windows: vigilar la de los demás
/// impediría expulsar un disco USB. Las otras se miran al releer.
fn folders_to_watch(want: DeskWant) -> Vec<PathBuf> {
    let mut folders = desktop_folders();
    if want.bin {
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_uppercase();
        // La de todos, y lo de dentro: al vaciarla, Windows puede borrar y volver a crear la de este
        // usuario, y de una carpeta borrada ya no avisa.
        folders.push(PathBuf::from(format!("{system}\\$Recycle.Bin")));
    }
    folders
}

/// Vigila el escritorio en su propio hilo, que duerme hasta que Windows avisa.
pub fn watch_desktop(host: DeskHost) {
    if HOST.set(host).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("ld-desktop".into()).spawn(|| unsafe {
        let _ = OleInitialize(None);
        let Ok(bell) = CreateEventW(None, false, false, None) else { return };
        let _ = BELL.set(bell.0 as isize);
        let owner = owner_window();
        let Some(host) = HOST.get() else { return };
        // Un guardado son varios avisos seguidos: se lee una vez, un momento después del primero.
        const SETTLE: Duration = Duration::from_millis(150);
        let mut dirty = Some(Instant::now() - SETTLE);
        let mut watches: Vec<Watch> = Vec::new();
        let mut blind = false;
        let mut targets: Vec<IDropTarget> = Vec::new();
        loop {
            let busy = dirty.is_some() && (host.want)().busy;
            let wait = match dirty {
                // Con un juego delante el escritorio no se ve: se lee al acabar.
                Some(_) if busy => 2000,
                Some(since) => SETTLE.saturating_sub(since.elapsed()).as_millis() as u32,
                // Alguna carpeta no se deja vigilar (una unidad de red caída): se prueba de vez en cuando.
                None if blind => 60_000,
                None => u32::MAX,
            };
            let handles: Vec<HANDLE> = std::iter::once(bell).chain(watches.iter().map(|watch| watch.handle)).collect();
            let woke = MsgWaitForMultipleObjectsEx(Some(&handles), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            pump_messages();
            let woke = (woke.0 - WAIT_OBJECT_0.0) as usize;
            if (1..handles.len()).contains(&woke) {
                dirty.get_or_insert_with(Instant::now);
                if FindNextChangeNotification(watches[woke - 1].handle).is_err() {
                    watches.remove(woke - 1);
                }
                continue;
            }
            let queue = std::mem::take(&mut *QUEUE.lock());
            for (monitor, window) in queue.windows {
                let hwnd = hwnd_of(window);
                let target: IDropTarget = DeskDrop { monitor, hwnd, owner, over: Default::default() }.into();
                match RegisterDragDrop(hwnd, &target) {
                    Ok(()) => targets.push(target),
                    Err(error) => note(format!("RegisterDragDrop: {error}")),
                }
            }
            if queue.refresh || (dirty.is_none() && blind && woke == WAIT_TIMEOUT.0 as usize) {
                dirty.get_or_insert_with(Instant::now);
            }
            if dirty.is_some_and(|since| since.elapsed() >= SETTLE) && !(host.want)().busy {
                dirty = None;
                let want = (host.want)();
                // OneDrive mueve la carpeta Escritorio de sitio: se vuelve a preguntar cada vez.
                let folders = folders_to_watch(want);
                watches.retain(|watch| folders.contains(&watch.folder));
                blind = false;
                for folder in folders {
                    if !watches.iter().any(|watch| watch.folder == folder) {
                        match Watch::new(folder.clone()) {
                            Some(watch) => watches.push(watch),
                            // Una Papelera sin estrenar o un escritorio público que no existe no cuentan.
                            None => blind |= folder.exists() || folder.starts_with("\\\\"),
                        }
                    }
                }
                (host.items)(desktop_items(want));
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Soltar en el escritorio
// ---------------------------------------------------------------------------

/// Dónde está cada icono, en píxeles de pantalla, por monitor.
static SPOTS: Mutex<BTreeMap<usize, Vec<(String, [i32; 4])>>> = Mutex::new(BTreeMap::new());
/// El elemento que recibiría lo que se arrastra.
static OVER: Mutex<Option<String>> = Mutex::new(None);
/// Lo que se está arrastrando desde este mismo escritorio.
static CARRIED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Se ha soltado algo aquí; lo recoge la interfaz para seleccionarlo cuando aparezca.
static DROPPED: AtomicBool = AtomicBool::new(false);

pub fn desktop_spots(monitor: usize, spots: Vec<(String, [i32; 4])>) {
    SPOTS.lock().insert(monitor, spots);
}

pub fn desktop_over() -> Option<String> {
    OVER.lock().clone()
}

pub fn desktop_dropped() -> bool {
    DROPPED.swap(false, Ordering::Relaxed)
}

fn set_over(path: Option<String>) {
    let changed = {
        let mut over = OVER.lock();
        let changed = *over != path;
        *over = path;
        changed
    };
    if let Some(host) = HOST.get().filter(|_| changed) {
        (host.wake)();
    }
}

#[derive(Default, Clone)]
struct Over {
    data: Option<IDataObject>,
    helper: Option<IDropTargetHelper>,
    /// Lo que hay debajo del ratón, reciba archivos o no.
    under: Option<String>,
    /// Quien los recibe: el elemento de debajo o la carpeta del Escritorio.
    target: Option<IDropTarget>,
    /// Es la propia carpeta y no un elemento.
    background: bool,
}

/// El destino de una capa de escritorio. No decide nada: le pasa el arrastre al destino que el shell
/// tiene para lo que haya debajo del ratón, que sabe si toca mover, copiar o abrir con ese programa.
#[implement(IDropTarget)]
struct DeskDrop {
    monitor: usize,
    hwnd: HWND,
    owner: HWND,
    over: RefCell<Over>,
}

impl DeskDrop {
    fn spot(&self, at: &POINTL) -> Option<String> {
        let spots = SPOTS.lock();
        let found = spots.get(&self.monitor)?.iter().find(|(_, [l, t, r, b])| (*l..*r).contains(&at.x) && (*t..*b).contains(&at.y))?.0.clone();
        // Lo que se arrastra no se puede soltar en sí mismo: debajo está el escritorio.
        (!CARRIED.lock().contains(&found)).then_some(found)
    }

    /// Cambiar de sitio algo del escritorio dentro del escritorio no es nada: los iconos van por
    /// grupos. Con Ctrl sí (hace una copia), y con el botón derecho pregunta Windows.
    fn stays(&self, over: &Over, keys: MODIFIERKEYS_FLAGS) -> bool {
        const MK_ALT: u32 = 0x20;
        over.background && !CARRIED.lock().is_empty() && keys.0 & (MK_CONTROL.0 | MK_SHIFT.0 | MK_RBUTTON.0 | MK_ALT) == 0
    }

    unsafe fn aim(&self, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Over {
        let allowed = *effect;
        let mut over = self.over.borrow().clone();
        let under = self.spot(at);
        if over.target.is_none() || over.under != under {
            if let Some(before) = over.target.take() {
                let _ = before.DragLeave();
            }
            let item = under.as_ref().and_then(|path| Children::find(std::slice::from_ref(path))?.object::<IDropTarget>(self.owner).ok());
            over.background = item.is_none();
            over.target = item.or_else(|| SHGetDesktopFolder().ok()?.CreateViewObject(self.owner).ok());
            over.under = under;
            set_over(if over.background { None } else { over.under.clone() });
            *self.over.borrow_mut() = over.clone();
            if let (Some(target), Some(data)) = (&over.target, &over.data) {
                if target.DragEnter(data, keys, *at, effect).is_err() {
                    *effect = DROPEFFECT_NONE;
                }
            }
        } else if let Some(target) = &over.target {
            if target.DragOver(keys, *at, effect).is_err() {
                *effect = DROPEFFECT_NONE;
            }
        }
        if self.stays(&over, keys) {
            *effect = allowed & DROPEFFECT_MOVE;
        }
        over
    }

    fn end(&self) -> Over {
        set_over(None);
        self.over.take()
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for DeskDrop_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe {
            let helper: Option<IDropTargetHelper> = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
            *self.over.borrow_mut() = Over { data: data.cloned(), helper, ..Default::default() };
            let over = self.aim(keys, at, effect);
            if let (Some(helper), Some(data)) = (&over.helper, &over.data) {
                let _ = helper.DragEnter(self.hwnd, data, &POINT { x: at.x, y: at.y }, *effect);
            }
        }
        Ok(())
    }

    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe {
            let over = self.aim(keys, at, effect);
            if let Some(helper) = &over.helper {
                let _ = helper.DragOver(&POINT { x: at.x, y: at.y }, *effect);
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        let over = self.end();
        unsafe {
            if let Some(helper) = &over.helper {
                let _ = helper.DragLeave();
            }
            if let Some(target) = &over.target {
                let _ = target.DragLeave();
            }
        }
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe {
            let allowed = *effect;
            let over = self.aim(keys, at, effect);
            self.end();
            let data = data.ok()?;
            if let Some(helper) = &over.helper {
                let _ = helper.Drop(data, &POINT { x: at.x, y: at.y }, *effect);
            }
            let Some(target) = &over.target else { return Ok(()) };
            if self.stays(&over, keys) {
                let _ = target.DragLeave();
                *effect = DROPEFFECT_NONE;
                return Ok(());
            }
            if over.background {
                DROPPED.store(true, Ordering::Relaxed);
            }
            *effect = allowed;
            let result = target.Drop(data, keys, *at, effect);
            // Soltar en la Papelera la llena, y puede ser la de otro disco.
            desktop_refresh();
            result
        }
    }
}

// ---------------------------------------------------------------------------
// Arrastrar desde el escritorio
// ---------------------------------------------------------------------------

/// Empieza a arrastrar esos elementos con el objeto del propio shell. En su hilo, enganchado a la
/// entrada del de la interfaz (el botón se pulsó en una ventana suya): así la barra sigue viva.
pub fn drag_out(monitor: usize, paths: Vec<String>) {
    unsafe {
        let Some(hwnd) = own_window(&desktop_title(monitor)) else { return };
        let (window, ui_thread) = (id_of(hwnd), GetCurrentThreadId());
        *CARRIED.lock() = paths.clone();
        on_own_thread("ld-drag", move |owner| {
            let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
            let result = Children::find(&paths).ok_or(windows::core::Error::from(ERROR_FILE_NOT_FOUND)).and_then(|children| {
                let data: IDataObject = children.object(owner)?;
                let me = GetCurrentThreadId();
                // Bloq Mayús y las demás que se quedan puestas.
                let mut keys: [u8; 256] = std::array::from_fn(|vk| (GetKeyState(vk as i32) & 1) as u8);
                let joined = AttachThreadInput(me, ui_thread, true).as_bool();
                // Al engancharse, Windows olvida qué teclas y botones están pulsados, y sin botón el
                // arrastre acabaría nada más empezar.
                for (vk, state) in keys.iter_mut().enumerate().skip(1) {
                    if GetAsyncKeyState(vk as i32) < 0 {
                        *state |= 0x80;
                    }
                }
                let _ = SetKeyboardState(&keys);
                // Si ya lo han soltado, empezar ahora sería soltarlo donde esté el ratón.
                let result = if GetAsyncKeyState(button.0 as i32) < 0 {
                    SHDoDragDrop(Some(owner), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK)
                } else {
                    Ok(DROPEFFECT_NONE)
                };
                if joined {
                    let _ = AttachThreadInput(me, ui_thread, false);
                }
                result
            });
            // Aunque el destino diga que se ha movido, aquí no se borra nada: quien mueve de verdad
            // ya se ha llevado el original.
            note(match result {
                Ok(effect) => format!("arrastrar: {}", effect.0),
                Err(error) => format!("arrastrar: {error}"),
            });
            CARRIED.lock().clear();
            // El botón se soltó en el arrastre: la ventana todavía lo cree pulsado. Antes, un movimiento
            // dentro de ella: con el ratón fuera, la interfaz no hace caso de los botones.
            let _ = PostMessageW(Some(hwnd_of(window)), WM_MOUSEMOVE, WPARAM(0), LPARAM(0x0001_0001));
            let _ = PostMessageW(Some(hwnd_of(window)), WM_LBUTTONUP, WPARAM(0), LPARAM(0x0001_0001));
            desktop_refresh();
            finished()
        });
    }
}

/// La ventana de Windows de abrir archivos, para elegir una imagen. Va en un hilo aparte: no vuelve
/// hasta que se elige o se cancela.
pub fn pick_image() -> Option<String> {
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    com_init();
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetTitle(w!("Elegir la imagen del fondo")).ok()?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Imágenes (PNG, JPG)"), pszSpec: w!("*.png;*.jpg;*.jpeg") }]).ok()?;
        dialog.SetOptions(dialog.GetOptions().ok()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_DONTADDTORECENT).ok()?;
        // El Director, que va encima de todo, se está cerrando: hasta que no esté, la taparía.
        let started = Instant::now();
        while FindWindowW(None, &HSTRING::from(LAUNCHER_TITLE)).is_ok_and(|director| IsWindowVisible(director).as_bool()) && started.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(30));
        }
        dialog.Show(None).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const c_void));
        path
    }
}
