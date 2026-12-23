//! Lo que Windows sabe de cada ventana: qué identificador declara, de qué paquete es su programa, qué
//! ejecuta y cómo se llama.
//!
//! Se pregunta una vez por ventana, en un hilo aparte: el de ventanas espera un instante por las
//! nuevas y, si alguna tarda, sigue sin ella y ya le avisarán. Hay programas que declaran su
//! identificador después de enseñar la ventana, así que se repite unas pocas veces al principio y,
//! más tarde, cuando se activa. Nunca de forma periódica.

use super::jumplist::{id_from_exe, id_of_package, indirect, property, APP_USER_MODEL, KEY_APP_ID};
use super::*;
use crate::apps::identity::{is_host, runs_scripts, script_of, Identity};
use parking_lot::{Condvar, MutexGuard};
use std::sync::Arc;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};

const KEY_COMMAND: PROPERTYKEY = PROPERTYKEY { fmtid: APP_USER_MODEL, pid: 2 };
const KEY_ICON: PROPERTYKEY = PROPERTYKEY { fmtid: APP_USER_MODEL, pid: 3 };
const KEY_NAME: PROPERTYKEY = PROPERTYKEY { fmtid: APP_USER_MODEL, pid: 4 };

/// Lo que espera el repaso a que se sepa de quién son las ventanas nuevas. Suele tardar menos de un
/// milisegundo; así el botón sale ya con su icono.
const PATIENCE: Duration = Duration::from_millis(60);
/// Cuánto después de cada respuesta se vuelve a preguntar.
const AGAIN: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(4), Duration::from_secs(15)];
/// Pasado eso, al activarse, si no se acaba de preguntar.
const FRESH: Duration = Duration::from_secs(5);
/// A una ventana colgada no se le pregunta; se prueba más tarde, cada vez con menos prisa.
const HUNG: Duration = Duration::from_secs(2);
const HUNG_MOST: Duration = Duration::from_secs(60);

/// Claves de icono que no son una ruta: un recurso ("programa,índice") y el que lleva una ventana.
pub(super) const RESOURCE: &str = "res:";
pub(super) const WORN: &str = crate::state::WINDOW_ICON;

#[derive(Clone, PartialEq)]
struct Answer {
    who: Arc<Identity>,
    /// El programa de verdad de una de la Tienda.
    program: String,
}

struct Known {
    /// Windows reutiliza los números de ventana: con otro proceso u otro hilo, es otra.
    owner: (u32, u32),
    exe: String,
    answer: Option<Answer>,
    asked: Option<Instant>,
    /// Cuándo toca preguntar.
    due: Option<Instant>,
    checks: usize,
    hung: Duration,
    /// El hilo de ventanas ya la ha enseñado con lo que se sabía: si cambia, hay que avisarle.
    shown: bool,
}

static KNOWN: Mutex<Option<HashMap<isize, Known>>> = Mutex::new(None);
static WORK: Condvar = Condvar::new();
static ANSWERED: Condvar = Condvar::new();

unsafe fn owner_of(hwnd: isize) -> (u32, u32) {
    let mut process = 0;
    let thread = GetWindowThreadProcessId(hwnd_of(hwnd), Some(&mut process));
    (process, thread)
}

/// Completa las ventanas de la barra con lo que se sabe de ellas. La llama el hilo de ventanas.
pub(super) unsafe fn complete(windows: &mut [WinInfo]) {
    let mut guard = KNOWN.lock();
    if guard.is_none() {
        *guard = Some(HashMap::new());
        let _ = std::thread::Builder::new().name("ld-identity".into()).spawn(ask_thread);
    }
    let now = Instant::now();
    let mut fresh = Vec::new();
    if let Some(known) = guard.as_mut() {
        for window in windows.iter() {
            let owner = owner_of(window.hwnd);
            if known.get(&window.hwnd).is_none_or(|k| k.owner != owner) {
                known.insert(window.hwnd, Known { owner, exe: window.exe.clone(), answer: None, asked: None, due: Some(now), checks: 0, hung: HUNG, shown: false });
                fresh.push(window.hwnd);
            }
        }
        // Las que se esconden siguen siendo las mismas.
        known.retain(|hwnd, _| windows.iter().any(|w| w.hwnd == *hwnd) || IsWindow(Some(hwnd_of(*hwnd))).as_bool());
    }
    if !fresh.is_empty() {
        WORK.notify_one();
        let waiting = |known: &Option<HashMap<isize, Known>>| known.as_ref().is_some_and(|known| fresh.iter().any(|hwnd| known.get(hwnd).is_some_and(|k| k.asked.is_none())));
        while waiting(&guard) && !ANSWERED.wait_until(&mut guard, now + PATIENCE).timed_out() {}
    }
    let Some(known) = guard.as_mut() else { return };
    for window in windows {
        let Some(k) = known.get_mut(&window.hwnd) else { continue };
        k.shown = true;
        if let Some(answer) = &k.answer {
            window.who = answer.who.clone();
            if !answer.program.is_empty() {
                window.exe = answer.program.clone();
            }
        }
    }
}

/// Una ventana ha pasado delante: buen momento para ver si ya dice quién es.
pub(super) fn activated(hwnd: isize) {
    let mut guard = KNOWN.lock();
    let Some(k) = guard.as_mut().and_then(|known| known.get_mut(&hwnd)) else { return };
    if k.due.is_none() && k.asked.is_none_or(|at| at.elapsed() >= FRESH) {
        k.due = Some(Instant::now());
        WORK.notify_one();
    }
}

pub(super) fn forget(hwnd: isize) {
    if let Some(known) = KNOWN.lock().as_mut() {
        known.remove(&hwnd);
    }
}

fn ask_thread() {
    com_init();
    let mut guard = KNOWN.lock();
    loop {
        let next = guard.as_ref().and_then(|known| known.iter().filter_map(|(hwnd, k)| k.due.map(|due| (due, *hwnd))).min());
        let Some((due, hwnd)) = next else {
            WORK.wait(&mut guard);
            continue;
        };
        if due > Instant::now() {
            WORK.wait_until(&mut guard, due);
            continue;
        }
        let Some((owner, exe, before)) = guard.as_ref().and_then(|known| known.get(&hwnd)).map(|k| (k.owner, k.exe.clone(), k.answer.clone())) else { continue };
        // Sin el candado: Windows puede tardar en contestar.
        let found = MutexGuard::unlocked(&mut guard, || unsafe { (!IsHungAppWindow(hwnd_of(hwnd)).as_bool()).then(|| ask(hwnd, owner.0, &exe)) });
        let now = Instant::now();
        let Some(k) = guard.as_mut().and_then(|known| known.get_mut(&hwnd)).filter(|k| k.owner == owner) else { continue };
        k.asked = Some(now);
        let mut changed = false;
        match found {
            None => {
                k.due = Some(now + k.hung);
                k.hung = (k.hung * 2).min(HUNG_MOST);
            }
            Some(answer) => {
                k.due = AGAIN.get(k.checks).map(|wait| now + *wait);
                k.checks += 1;
                let answer = keep(before, answer);
                if k.answer.as_ref() != Some(&answer) {
                    k.answer = Some(answer);
                    changed = std::mem::take(&mut k.shown);
                }
            }
        }
        ANSWERED.notify_all();
        if changed {
            notice(crate::platform::notice::WINDOWS);
        }
    }
}

/// Al minimizar una de la Tienda, Windows saca su contenido del marco y ya no se ve de quién es: lo
/// que se supo sigue valiendo.
fn keep(before: Option<Answer>, mut now: Answer) -> Answer {
    if let Some(before) = before.filter(|before| before.who.hosted && now.who.hosted) {
        if now.who.window.is_empty() && now.who.package.is_empty() {
            return before;
        }
        if now.program.is_empty() {
            now.program = before.program;
        }
    }
    now
}

unsafe fn ask(hwnd: isize, process: u32, exe: &str) -> Answer {
    let window = hwnd_of(hwnd);
    let hosted = is_host(exe);
    let mut who = Identity { hosted, ..Default::default() };
    if let Ok(store) = SHGetPropertyStoreForWindow::<IPropertyStore>(window) {
        who.window = property(&store, &KEY_APP_ID);
        // Lo demás solo cuenta si dice quién es (y así lo pide la documentación).
        if !who.window.is_empty() {
            who.command = property(&store, &KEY_COMMAND);
            who.name = readable(property(&store, &KEY_NAME));
            who.icon = Some(property(&store, &KEY_ICON)).filter(|icon| !icon.is_empty()).map(|icon| format!("{RESOURCE}{icon}")).unwrap_or_default();
        }
    }
    let mut program = String::new();
    if hosted {
        // El contenido es una ventana de otro proceso dentro del marco.
        let content = FindWindowExW(Some(window), None, w!("Windows.UI.Core.CoreWindow"), None).unwrap_or_default();
        let inside = if content.0.is_null() { 0 } else { pid_of(content) };
        if inside != 0 && inside != process {
            who.package = id_of_package(inside).unwrap_or_default();
            program = exe_of(inside);
        }
    } else {
        who.package = id_of_package(process).unwrap_or_default();
    }
    if !hosted && runs_scripts(exe) {
        who.script = command_line(process).and_then(|line| script_of(exe, &line)).unwrap_or_default();
    }
    let path = [who.script.as_str(), &program, exe].into_iter().find(|path| !path.is_empty()).unwrap_or_default();
    if !path.is_empty() && !is_host(path) {
        who.path_id = id_from_exe(path);
    }
    // La de la Tienda declara su identificador en el marco: es el mismo del paquete.
    let packaged = if hosted && !who.window.is_empty() { &who.window } else { &who.package };
    if who.name.is_empty() && !packaged.is_empty() {
        who.name = name_in_apps_folder(packaged);
    }
    // Una web instalada no dice cómo se llama ni cómo se abre, pero Windows la tiene en su lista.
    let web = who.window.contains("._crx_");
    if !hosted && (web || who.window.contains('!')) && who.command.is_empty() {
        let name = name_in_apps_folder(&who.window);
        who.installed = !name.is_empty();
        if who.installed && who.name.is_empty() {
            who.name = name;
        }
    }
    // Sin acceso directo, ni eso; su título empieza por su nombre.
    if web && who.name.is_empty() {
        let mut title = [0u16; 256];
        let len = InternalGetWindowText(window, &mut title).max(0) as usize;
        who.name = String::from_utf16_lossy(&title[..len]).split(" - ").next().unwrap_or_default().trim().to_string();
    }
    if hosted && !who.window.is_empty() {
        who.package = std::mem::take(&mut who.window);
        who.command = String::new();
    }
    // Quien no trae icono lo lleva puesto en la ventana. En las demás no hace falta preguntarlo.
    if !hosted && who.icon.is_empty() && !(who.window.is_empty() && who.script.is_empty()) {
        who.own_icon = worn_icon(window).map(|icon| format!("{WORN}{hwnd}:{icon}|{exe}")).unwrap_or_default();
    }
    Answer { who: Arc::new(who), program }
}

unsafe fn readable(name: String) -> String {
    let name = if name.starts_with('@') { indirect(&name) } else { name };
    name.trim().chars().take(120).collect()
}

unsafe fn name_in_apps_folder(id: &str) -> String {
    let item: windows::core::Result<IShellItem> = SHCreateItemFromParsingName(&HSTRING::from(format!("shell:AppsFolder\\{id}")), None);
    item.and_then(|item| item.GetDisplayName(SIGDN_NORMALDISPLAY)).map(|p| pwstr_take(p)).unwrap_or_default()
}

/// La orden con la que se arrancó un proceso. Al contrario que leer su memoria, también se puede con
/// los que tienen más privilegios (`mmc` casi siempre los tiene).
unsafe fn command_line(process: u32) -> Option<String> {
    #[link(name = "ntdll")]
    extern "system" {
        fn NtQueryInformationProcess(process: HANDLE, class: u32, out: *mut c_void, len: u32, needed: *mut u32) -> i32;
    }
    const COMMAND_LINE: u32 = 60;
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
    // Una UNICODE_STRING con el texto detrás. De ocho en ocho bytes, por la alineación.
    let mut buf = vec![0u64; 9 * 1024];
    let mut needed = 0u32;
    let status = NtQueryInformationProcess(handle, COMMAND_LINE, buf.as_mut_ptr() as *mut c_void, (buf.len() * 8) as u32, &mut needed);
    let _ = CloseHandle(handle);
    if status < 0 {
        return None;
    }
    let text = &*(buf.as_ptr() as *const UNICODE_STRING);
    let start = text.Buffer.0 as usize;
    let (from, len) = (buf.as_ptr() as usize, text.Length as usize);
    if text.Buffer.is_null() || start < from || start + len > from + buf.len() * 8 {
        return None;
    }
    Some(String::from_utf16_lossy(std::slice::from_raw_parts(text.Buffer.0, len / 2)))
}

// ---------------------------------------------------------------------------
// Iconos
// ---------------------------------------------------------------------------

unsafe fn worn_icon(window: HWND) -> Option<isize> {
    let ask = |kind: u32| {
        let mut result = 0usize;
        SendMessageTimeoutW(window, WM_GETICON, WPARAM(kind as usize), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 200, Some(&mut result));
        (result != 0).then_some(result as isize)
    };
    let of_class = |index| Some(GetClassLongPtrW(window, index) as isize).filter(|icon| *icon != 0);
    ask(ICON_BIG).or_else(|| of_class(GCLP_HICON)).or_else(|| ask(ICON_SMALL2)).or_else(|| of_class(GCLP_HICONSM))
}

/// Los iconos que no saca el shell: el recurso que declara una ventana y el que lleva puesto.
pub(super) fn icon(key: &str, size: u32) -> Option<IconImage> {
    unsafe {
        if let Some(place) = key.strip_prefix(RESOURCE) {
            let place = crate::startup::expand_env(place, |name| std::env::var(name).ok());
            let (path, index) = place.rsplit_once(',').and_then(|(path, index)| Some((path, index.trim().parse().ok()?))).unwrap_or((&place, 0));
            let path = path.trim().trim_matches('"');
            let mut icon = HICON::default();
            // Un número negativo es el del recurso, no su posición: esta función entiende los dos.
            let found = SHDefExtractIconW(&HSTRING::from(path), index, 0, Some(&mut icon), None, size);
            if found.is_err() || icon.is_invalid() {
                // Puede ser una imagen suelta o el recurso de un paquete: que lo intente el shell.
                return extract_icon(path, size);
            }
            let image = tray::icon_to_image(icon);
            let _ = DestroyIcon(icon);
            return image;
        }
        let (worn, exe) = key.strip_prefix(WORN)?.split_once('|')?;
        let icon = worn.split_once(':').and_then(|(_, icon)| icon.parse::<isize>().ok());
        icon.and_then(|icon| tray::icon_to_image(HICON(icon as *mut c_void))).or_else(|| extract_icon(exe, size))
    }
}
