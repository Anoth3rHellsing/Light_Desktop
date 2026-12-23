//! Nuestra barra en cada monitor: su sitio entre las barras acopladas, la zona de trabajo que deja libre,
//! en qué capa va y cómo asoma cuando está escondida.

use super::*;

#[derive(Clone, Copy, PartialEq)]
struct BarPlacement {
    hwnd: isize,
    edge: u32,
    monitor: (i32, i32, i32, i32),
    height: i32,
    /// Si la barra de Windows estaba oculta al colocarla: cambia dónde va la nuestra.
    native_hidden: bool,
}

/// Grosor de la barra de Windows oculta que hay en ese borde de ese monitor (0 si no hay).
///
/// Ocultar la ventana de la barra no le quita su hueco: Explorer lo sigue reservando salvo
/// que acepte el modo «ocultar automáticamente», y hay compilaciones de Windows 11 que
/// ignoran `ABM_SETSTATE`. En modo automático la ventana queda fuera de la pantalla y esto
/// devuelve 0 o un par de píxeles, que es justo lo que reserva.
unsafe fn hidden_taskbar_thickness(bounds: &RECT, edge: u32) -> i32 {
    let mut thickness = 0;
    for taskbar in native_taskbars() {
        let rect = window_rect(taskbar);
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        // Solo barras horizontales que estén en este monitor.
        if width <= height || rect.left >= bounds.right || rect.right <= bounds.left {
            continue;
        }
        let at_edge = if edge == ABE_TOP {
            rect.top <= bounds.top + 2 && rect.bottom > bounds.top && rect.bottom < bounds.bottom
        } else {
            rect.bottom >= bounds.bottom - 2 && rect.top < bounds.bottom && rect.top > bounds.top
        };
        if at_edge {
            let inside = if edge == ABE_TOP { rect.bottom - bounds.top } else { bounds.bottom - rect.top };
            thickness = thickness.max(inside);
        }
    }
    thickness
}

/// Reparte el sitio de nuestra barra a partir de lo que contesta `ABM_QUERYPOS`.
///
/// `queried_outer` es la distancia desde el borde del monitor hasta donde el sistema deja
/// empezar una barra nueva; `taskbar` es la parte de esa distancia que ocupa la barra de
/// Windows oculta. La ventana se dibuja encima de ese hueco (ahí no hay nada que ver) y solo
/// se reserva lo que sobresale. Devuelve `(inicio de la ventana, grosor a reservar)`, los dos
/// medidos desde el borde del monitor hacia dentro.
fn split_bar_span(queried_outer: i32, taskbar: i32, height: i32) -> (i32, i32) {
    let queried_outer = queried_outer.max(0);
    let covered = taskbar.clamp(0, queried_outer);
    let window_start = queried_outer - covered;
    (window_start, (height - covered).max(0))
}

pub(super) struct BarState {
    registered: Option<isize>,
    placement: Option<BarPlacement>,
    rect: RECT,
    topmost: Option<bool>,
    /// "Siempre encima": si algo a pantalla completa la tapa, vuelve arriba.
    insist: bool,
    /// Barra de tareas de Explorer vista la última vez: si cambia, Explorer se ha reiniciado.
    shell: Option<isize>,
    /// "Aparecer con el ratón": hay algo a pantalla completa y la barra espera escondida.
    reveal: bool,
    /// En ese modo, la barra está ahora a la vista.
    shown: bool,
    /// Desde cuándo está el ratón en el borde (escondida) o lejos de la barra (a la vista).
    edge_since: Option<Instant>,
    away_since: Option<Instant>,
    /// Modo shell: cuándo se comprobó por última vez que el hueco de la barra sigue reservado.
    work_checked: Option<Instant>,
    /// Con Explorer: cuántas veces se ha mirado ya el hueco desde que se colocó, y cuándo toca otra.
    checks: Option<(u8, Instant)>,
    /// Cuántas veces se ha tenido que arreglar en este mismo sitio.
    fixes: (Option<BarPlacement>, u8),
}

/// Estado de cada barra, por índice de monitor.
pub(super) static BARS: Mutex<BTreeMap<usize, BarState>> = Mutex::new(BTreeMap::new());
const WORK_AREA_RECHECK: Duration = Duration::from_secs(2);
/// Al cambiar los monitores o su escala, Explorer recoloca sus barras un poco después, y a veces deja
/// mal lo que cada una reserva. Se mira varias veces en los segundos siguientes, y se arregla.
const GAP_CHECK: Duration = Duration::from_millis(1300);
const GAP_CHECKS: u8 = 4;
const GAP_FIXES: u8 = 3;

/// Qué falla en la zona de trabajo: que no deja sitio a nuestra barra, y que lo guarda para la de
/// Windows, que está escondida (`native`: lo que mide).
fn gap_faults(work: &RECT, bounds: &RECT, bar: &RECT, top: bool, native: i32) -> (bool, bool) {
    let (above, below) = (work.top - bounds.top, bounds.bottom - work.bottom);
    let (ours, other, needed) = if top { (above, below, bar.bottom - bounds.top) } else { (below, above, bounds.bottom - bar.top) };
    (ours < needed, native > 2 && other == native)
}

unsafe fn check_gap(bar: &mut BarState, placement: &BarPlacement, bounds: &RECT) {
    let Some((done, at)) = bar.checks else { return };
    if Instant::now() < at {
        return;
    }
    let native = if placement.native_hidden { native_height(bounds) } else { 0 };
    let (work, top) = (work_area_of(*bounds), placement.edge == ABE_TOP);
    let (ours, theirs) = gap_faults(&work, bounds, &bar.rect, top, native);
    if bar.fixes.0 != Some(*placement) {
        bar.fixes = (Some(*placement), 0);
    }
    let next = Instant::now() + GAP_CHECK;
    if placement.native_hidden {
        dismiss_autohide_notice();
    }
    // Al cambiar de monitor principal, Explorer saca a veces sus barras del modo «ocultar
    // automáticamente» y vuelven a guardarse sitio aunque no se vean. El modo es de todas a la vez: se
    // ocupa solo la barra del principal, y sin insistir, que cada negativa es otro mensaje.
    let primary = bounds.left == 0 && bounds.top == 0;
    let lost = primary && bar.fixes.1 < 2 && placement.native_hidden && NATIVE.lock().original_autohide.is_some() && !taskbar_autohide();
    if !(ours || theirs || lost) || bar.fixes.1 >= GAP_FIXES {
        bar.checks = (done + 1 < GAP_CHECKS).then_some((done + 1, next));
        return;
    }
    bar.fixes.1 += 1;
    bar.checks = Some((0, next));
    if lost {
        set_taskbar_autohide(true);
    } else if theirs {
        // Sigue en ese modo, pero la zona de trabajo se quedó como estaba.
        let free = if top { RECT { bottom: bounds.bottom, ..work } } else { RECT { top: bounds.top, ..work } };
        set_work_area(*bounds, free);
    }
    if ours {
        // Se borra de la lista y en la próxima vuelta se apunta otra vez.
        leave_list(bar);
        bar.placement = None;
    }
}

/// ¿Falta por mirar el hueco de alguna barra recién colocada?
pub fn bars_settling() -> bool {
    BARS.lock().values().any(|bar| bar.checks.is_some())
}

/// Zona de trabajo de un monitor: donde caben las ventanas maximizadas.
unsafe fn work_area_of(monitor: RECT) -> RECT {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromRect(&monitor, MONITOR_DEFAULTTONEAREST), &mut info);
    info.rcWork
}

pub(super) unsafe fn set_work_area(monitor: RECT, mut area: RECT) -> bool {
    let current = work_area_of(monitor);
    if current == area {
        return true;
    }
    // Windows aplica el cambio al monitor que contiene el rectángulo. El 1 le pide que recoloque las
    // ventanas ya maximizadas, que si no se quedan donde estaban.
    SystemParametersInfoW(SPI_SETWORKAREA, 1, Some(&mut area as *mut RECT as *mut c_void), SPIF_SENDCHANGE).is_ok()
}

/// Modo shell: el hueco de la barra lo reservaba Explorer (las AppBar son cosa suya). Sin él se
/// fija a mano la zona de trabajo del monitor, que es lo que respetan las ventanas maximizadas.
unsafe fn reserve_work_area(placement: &BarPlacement) {
    let (left, top, right, bottom) = placement.monitor;
    let monitor = RECT { left, top, right, bottom };
    let area = appbars::set_own(&monitor, Some((placement.edge, placement.height)));
    set_work_area(monitor, area);
}

/// Devuelve al monitor el sitio de nuestra barra (se va o LightDesktop se cierra).
unsafe fn free_work_area(placement: &BarPlacement) {
    let (left, top, right, bottom) = placement.monitor;
    let monitor = RECT { left, top, right, bottom };
    let area = appbars::set_own(&monitor, None);
    set_work_area(monitor, area);
}

/// Zona de trabajo actual de cada monitor, en píxeles: `[izquierda, arriba, derecha, abajo]`.
pub fn work_areas() -> Vec<[i32; 4]> {
    unsafe {
        monitors()
            .iter()
            .map(|monitor| {
                let area = work_area_of(rect_of(monitor));
                [area.left, area.top, area.right, area.bottom]
            })
            .collect()
    }
}

/// ¿Hay por encima de la barra alguna ventana ajena que ocupe toda su pantalla?
/// Pasa con juegos y reproductores que se declaran "siempre encima".
unsafe fn fullscreen_window_above(bar: HWND) -> bool {
    let own = GetCurrentProcessId();
    let bar_monitor = MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST);
    let mut current = bar;
    // El límite evita dar vueltas si el orden cambia mientras se recorre.
    for _ in 0..128 {
        let Ok(above) = GetWindow(current, GW_HWNDPREV) else { return false };
        if above.0.is_null() {
            return false;
        }
        current = above;
        if !IsWindowVisible(above).as_bool() || pid_of(above) == own || is_cloaked(above) {
            continue;
        }
        // Capas transparentes que ocupan toda la pantalla (superposiciones de juegos y de drivers,
        // atenuadores de brillo…): no tapan nada y pelearse con ellas no tiene sentido.
        if ex_style(above).0 & (WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 != 0 {
            continue;
        }
        if MonitorFromWindow(above, MONITOR_DEFAULTTONEAREST) == bar_monitor && covers_monitor(above) {
            return true;
        }
    }
    false
}

/// Coloca la barra de un monitor en su borde y reserva el hueco para que las ventanas
/// maximizadas no la tapen. Devuelve false mientras la ventana aún no existe.
/// La capa dice si va encima de todo, detrás de la aplicación a pantalla completa o escondida
/// hasta que el ratón toque el borde (eso último lo lleva `reveal_tick`).
pub fn place_bar(index: usize, monitor: &Monitor, position: BarPosition, height_pts: f32, layer: BarLayer) -> bool {
    unsafe {
        let Some(hwnd) = own_window(&bar_title(index)) else { return false };
        ensure_ex_style(hwnd, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
        bare(hwnd);

        let bounds = rect_of(monitor);
        let height = (height_pts * monitor.scale).round() as i32;
        let edge = if position == BarPosition::Top { ABE_TOP } else { ABE_BOTTOM };
        let native_hidden = {
            let native = NATIVE.lock();
            native.hidden && !native.peeking
        };
        let wanted = BarPlacement {
            hwnd: id_of(hwnd),
            edge,
            monitor: (bounds.left, bounds.top, bounds.right, bounds.bottom),
            height,
            native_hidden,
        };

        let mut bars = BARS.lock();
        if bars.get(&index).is_none_or(|bar| bar.placement != Some(wanted)) {
            // Al cambiar los monitores, otra barra nuestra puede seguir apuntada donde ahora está este:
            // Windows pondría esta debajo de aquella. Se borra de la lista y pide sitio cuando le toque.
            for other in bars.iter_mut().filter(|(other, _)| **other != index).map(|(_, bar)| bar) {
                if other.placement.is_some() && overlap(&other.rect, &bounds) {
                    leave_list(other);
                    other.placement = None;
                }
            }
        }
        let bar = bars.entry(index).or_insert(BarState {
            registered: None,
            placement: None,
            rect: RECT::default(),
            topmost: None,
            insist: false,
            shell: None,
            reveal: false,
            shown: false,
            edge_since: None,
            away_since: None,
            work_checked: None,
            checks: None,
            fixes: (None, 0),
        });
        // Al reiniciarse Explorer (pasa tras algunas actualizaciones y cuelgues) olvida qué barras
        // había: hay que volver a pedirle el hueco o las ventanas maximizadas se meten debajo.
        let shell = tray_window().map(id_of);
        if shell.is_some() {
            if bar.shell.is_some() && bar.shell != shell {
                bar.registered = None;
            }
            bar.shell = shell;
        }
        if bar.registered != Some(id_of(hwnd)) {
            let mut data = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                uCallbackMessage: APPBAR_CALLBACK,
                ..Default::default()
            };
            SHAppBarMessage(ABM_NEW, &mut data);
            bar.registered = Some(id_of(hwnd));
            bar.placement = None;
            bar.topmost = None;
            square_corners(hwnd);
        }

        if bar.placement != Some(wanted) {
            let mut rect = bounds;
            if edge == ABE_TOP {
                rect.bottom = rect.top + height;
            } else {
                rect.top = rect.bottom - height;
            }
            let mut data = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                uCallbackMessage: APPBAR_CALLBACK,
                uEdge: edge,
                rc: rect,
                ..Default::default()
            };
            SHAppBarMessage(ABM_QUERYPOS, &mut data);
            // El sistema puede mover el borde exterior (otras barras acopladas); el grosor lo
            // fijamos nosotros. Lo que empuja la barra de Windows que hemos ocultado no cuenta:
            // la nuestra va en su sitio, pegada al borde del monitor, y solo se reserva lo que
            // sobresale de ese hueco. Sin esto queda desplazada el alto de la barra de Windows.
            let queried_outer = if edge == ABE_TOP { data.rc.top - bounds.top } else { bounds.bottom - data.rc.bottom };
            let taskbar = if native_hidden { hidden_taskbar_thickness(&bounds, edge) } else { 0 };
            let (window_start, reserved) = split_bar_span(queried_outer, taskbar, height);
            let mut window = data.rc;
            if edge == ABE_TOP {
                window.top = bounds.top + window_start;
                window.bottom = window.top + height;
                data.rc.bottom = data.rc.top + reserved;
            } else {
                window.bottom = bounds.bottom - window_start;
                window.top = window.bottom - height;
                data.rc.top = data.rc.bottom - reserved;
            }
            SHAppBarMessage(ABM_SETPOS, &mut data);
            if crate::platform::is_shell() {
                // Sin Explorer nadie atiende esos mensajes: la barra va donde se pidió.
                window = rect;
            }
            bar.rect = window;
            bar.placement = Some(wanted);
            bar.topmost = None;
            bar.work_checked = None;
            bar.checks = (!crate::platform::is_shell()).then(|| (0, Instant::now() + GAP_CHECK));
        }
        check_gap(bar, &wanted, &bounds);
        if crate::platform::is_shell() && bar.work_checked.map_or(true, |at| at.elapsed() > WORK_AREA_RECHECK) {
            // Un cambio de resolución devuelve la zona de trabajo a la pantalla entera sin avisar.
            reserve_work_area(&wanted);
            bar.work_checked = Some(Instant::now());
        }

        let reveal = layer == BarLayer::Reveal;
        if bar.reveal != reveal {
            diag(format!("place reveal {} -> {reveal}", bar.reveal));
            // El hilo de ventanas tiene otro plan: mirar el ratón, o dejar de mirarlo.
            notice(crate::platform::notice::PLANS);
            bar.reveal = reveal;
            bar.shown = false;
            bar.edge_since = None;
            bar.away_since = None;
        }
        let topmost = match layer {
            BarLayer::Top | BarLayer::Insist => true,
            BarLayer::Bottom => false,
            BarLayer::Reveal => bar.shown,
        };
        // Mientras está a la vista sobre una pantalla completa tampoco se deja tapar.
        let insist = layer == BarLayer::Insist || (reveal && bar.shown);
        if std::mem::replace(&mut bar.insist, insist) != insist {
            notice(crate::platform::notice::PLANS);
        }
        let rect = bar.rect;
        let current = window_rect(hwnd);
        let moved = current.left != rect.left
            || current.top != rect.top
            || current.right != rect.right
            || current.bottom != rect.bottom;
        if moved || bar.topmost != Some(topmost) {
            let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
            put(hwnd, after, [rect.left, rect.top, rect.right, rect.bottom], SWP_NOACTIVATE);
            if !topmost {
                // Con un juego a pantalla completa la barra se va al fondo del todo.
                let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            bar.topmost = Some(topmost);
        } else if bar.insist {
            raise_if_buried(hwnd, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        true
    }
}

/// Devuelve la barra arriba si perdió el "siempre encima" o si tiene encima una ventana a
/// pantalla completa. No hace nada (ni molesta al sistema) cuando ya está donde debe.
unsafe fn raise_if_buried(hwnd: HWND, flags: SET_WINDOW_POS_FLAGS) -> bool {
    if capture::active() || (ex_style(hwnd).contains(WS_EX_TOPMOST) && !fullscreen_window_above(hwnd)) {
        return false;
    }
    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
    true
}

static FIGHT: Mutex<Option<Fight>> = Mutex::new(None);

/// Lo llama el hilo de ventanas en cuanto cambia el orden: así la barra vuelve arriba enseguida
/// aunque la interfaz esté dibujando despacio. Devuelve cuántas barras tuvo que subir.
pub fn keep_bars_on_top() -> usize {
    keep_toasts_above_director();
    let now = Instant::now();
    let mut fight = FIGHT.lock();
    let fight = fight.get_or_insert(Fight::new(now));
    if !fight.may(now) {
        return 0;
    }
    let raised = unsafe {
        let bars: Vec<isize> = BARS.lock().values().filter(|b| b.insist).filter_map(|b| b.registered).collect();
        let mut raised = 0;
        for id in bars {
            let hwnd = hwnd_of(id);
            // Desde otro hilo la petición se encola: no espera a que la ventana la atienda.
            if IsWindow(Some(hwnd)).as_bool()
                && IsWindowVisible(hwnd).as_bool()
                && raise_if_buried(hwnd, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS)
            {
                raised += 1;
            }
        }
        raised
    };
    fight.looked(now, raised > 0);
    raised
}

/// ¿Hay alguna barra que no se deja tapar?
pub fn bars_insist() -> bool {
    BARS.lock().values().any(|bar| bar.insist)
}

/// ¿Hay avisos a la vista a la vez que el Director? Los dos quieren estar encima de todo.
pub fn toasts_over_director() -> bool {
    TOASTS_HWND.load(Ordering::Relaxed) != 0 && unsafe { own_window(LAUNCHER_TITLE) }.is_some()
}

/// ¿Se ha salido algo de su sitio sin avisar? Explorer se reinicia, vuelve a enseñar su barra o
/// alguien mueve la nuestra. Solo mira: lo arregla `place_bar` desde la interfaz, que así no tiene
/// que redibujarse cada poco por si acaso.
pub fn bars_astray() -> bool {
    unsafe {
        let shell = tray_window();
        let (hidden, peeking) = {
            let native = NATIVE.lock();
            (native.hidden, native.peeking)
        };
        if hidden && native_taskbars().into_iter().any(|taskbar| !(peeking && Some(taskbar) == shell) && IsWindowVisible(taskbar).as_bool()) {
            return true;
        }
        BARS.lock().values().any(|bar| {
            let (Some(id), Some(place)) = (bar.registered, bar.placement) else { return true };
            let hwnd = hwnd_of(id);
            let restarted = shell.is_some() && bar.shell != shell.map(id_of);
            let unreserved = || {
                let (left, top, right, bottom) = place.monitor;
                let area = work_area_of(RECT { left, top, right, bottom });
                crate::platform::is_shell() && if place.edge == ABE_TOP { area.top != top + place.height } else { area.bottom != bottom - place.height }
            };
            restarted || !IsWindowVisible(hwnd).as_bool() || window_rect(hwnd) != bar.rect || unreserved()
        })
    }
}

/// ¿Hay alguna barra escondida (o recién aparecida) pendiente del ratón?
fn diag(text: String) {
    static LAST: Mutex<String> = Mutex::new(String::new());
    let mut last = LAST.lock();
    if *last != text {
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("ld-diag.txt")) {
            use std::io::Write;
            let _ = writeln!(file, "{} {text}", chrono::Local::now().format("%H:%M:%S%.3f"));
        }
        *last = text;
    }
}

pub fn reveal_active() -> bool {
    BARS.lock().values().any(|bar| bar.reveal)
}

/// Cuánto esperar hasta la próxima vez que se mire el ratón (ver `reveal_tick`).
static REVEAL_WAIT_MS: AtomicU32 = AtomicU32::new(50);
/// Dónde estaba el ratón la última vez.
static REVEAL_LAST: AtomicU32 = AtomicU32::new(u32::MAX);

pub fn reveal_wait() -> Duration {
    Duration::from_millis(REVEAL_WAIT_MS.load(Ordering::Relaxed) as u64)
}

/// Lleva las barras en modo "aparecer con el ratón": la que está escondida sale cuando el cursor
/// lleva `delay` pegado a su borde de la pantalla, y se vuelve a esconder poco después de que el
/// cursor la deje. Devuelve true si alguna cambió.
pub fn reveal_tick(delay: Duration) -> bool {
    /// Margen para volver a la barra sin que se esconda por salirse un momento.
    const LINGER: Duration = Duration::from_millis(650);
    unsafe {
        let mut info = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut info).is_err() {
            return false;
        }
        // Cursor oculto: un juego lo ha capturado para mover la cámara, o un vídeo lo esconde.
        // Que roce el borde sin verse no es pedir la barra.
        let visible = info.flags.0 & CURSOR_SHOWING.0 != 0;
        let point = info.ptScreenPos;
        let pressed = GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0;
        let now = Instant::now();
        let mut moves: Vec<(isize, RECT, u32, bool)> = Vec::new();
        // Con el ratón parado (o capturado por el juego) se mira menos.
        let place = point.x as u16 as u32 | (point.y as u16 as u32) << 16;
        let still = REVEAL_LAST.swap(place, Ordering::Relaxed) == place;
        let mut wait = if visible && !still { 50 } else { 150 };
        {
            let mut bars = BARS.lock();
            for bar in bars.values_mut().filter(|bar| bar.reveal) {
                diag(format!("tick reg {:?} place {} visible {visible} flags {} y {} pressed {pressed} shown {} edge {} topmost {:?}", bar.registered, bar.placement.is_some(), info.flags.0, point.y, bar.shown, bar.edge_since.is_some(), bar.topmost));
                let (Some(id), Some(place)) = (bar.registered, bar.placement) else { continue };
                let (left, top, right, bottom) = place.monitor;
                if bar.shown || bar.edge_since.is_some() {
                    wait = 50;
                }
                if !bar.shown {
                    let at_edge = point.x >= left
                        && point.x < right
                        && if place.edge == ABE_TOP { point.y >= top && point.y < top + 2 } else { point.y < bottom && point.y >= bottom - 2 };
                    // Con un botón apretado se está arrastrando o seleccionando algo: no es el momento.
                    if !(at_edge && visible && !pressed) {
                        bar.edge_since = None;
                    } else if now.duration_since(*bar.edge_since.get_or_insert(now)) >= delay {
                        bar.shown = true;
                        bar.insist = true;
                        bar.topmost = Some(true);
                        bar.edge_since = None;
                        bar.away_since = None;
                        moves.push((id, bar.rect, place.edge, true));
                    }
                } else {
                    let rect = bar.rect;
                    let over = point.x >= rect.left && point.x < rect.right && point.y >= rect.top - 8 && point.y < rect.bottom + 8;
                    // Su menú y las miniaturas de sus botones son parte de la barra.
                    let in_menu = || own_window(crate::platform::MENU_TITLE).is_some_and(|hwnd| IsWindowVisible(hwnd).as_bool());
                    let in_peek = || own_window(crate::platform::PEEK_TITLE).is_some_and(|hwnd| IsWindowVisible(hwnd).as_bool() && PtInRect(&window_rect(hwnd), point).as_bool());
                    if over || pressed || in_peek() || in_menu() {
                        bar.away_since = None;
                    } else if now.duration_since(*bar.away_since.get_or_insert(now)) >= LINGER {
                        bar.shown = false;
                        bar.insist = false;
                        bar.topmost = Some(false);
                        bar.away_since = None;
                        moves.push((id, rect, place.edge, false));
                    }
                }
            }
        }
        REVEAL_WAIT_MS.store(wait, Ordering::Relaxed);
        // Sin el candado: estas llamadas esperan a que la ventana (otro hilo) las atienda.
        for (id, rect, edge, show) in &moves {
            slide_bar(hwnd_of(*id), *rect, *edge, *show);
            diag(format!("slide {show} topmost {} above {}", ex_style(hwnd_of(*id)).contains(WS_EX_TOPMOST), fullscreen_window_above(hwnd_of(*id))));
        }
        if !moves.is_empty() {
            // Si entretanto cambió la situación (el juego se cerró a mitad del movimiento), la
            // capa que acaba de quedar puede no ser la buena: `place_bar` la vuelve a fijar.
            let mut bars = BARS.lock();
            for (id, _, _, show) in &moves {
                if let Some(bar) = bars.values_mut().find(|bar| bar.registered == Some(*id)) {
                    if !bar.reveal || bar.shown != *show {
                        bar.topmost = None;
                    }
                }
            }
        }
        !moves.is_empty()
    }
}

/// Saca la barra por su borde (o la recoge hacia él) en unas décimas de segundo. La ventana no se
/// mueve: se va destapando por franjas, así nunca asoma en el monitor de al lado.
unsafe fn slide_bar(hwnd: HWND, rect: RECT, edge: u32, show: bool) {
    const STEPS: i32 = 7;
    const STEP: Duration = Duration::from_millis(16);
    if !IsWindow(Some(hwnd)).as_bool() {
        return;
    }
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    let uncover = |visible: i32| {
        let region = if edge == ABE_TOP { CreateRectRgn(0, 0, width, visible) } else { CreateRectRgn(0, height - visible, width, height) };
        // A partir de aquí la región es del sistema: no hay que liberarla.
        SetWindowRgn(hwnd, Some(region), true);
    };
    let layer = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    if show {
        uncover(0);
        let done = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, layer);
        let up = || ex_style(hwnd).contains(WS_EX_TOPMOST);
        diag(format!("sube: {done:?} arriba {} delante {:?} dueño {:?}", up(), class_of(GetForegroundWindow()), GetWindow(hwnd, GW_OWNER)));
        if !up() {
            let mut tried = Vec::new();
            let mut note = |name: &str| { let ok = up(); tried.push(format!("{name}={ok}")); if ok { let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, layer); } };
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, layer); note("repetir");
            let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, layer); let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, layer); note("quitar y poner");
            let _ = SetWindowPos(hwnd, Some(HWND_TOP), 0, 0, 0, 0, layer); let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, layer); note("arriba y encima");
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, layer | SWP_ASYNCWINDOWPOS); std::thread::sleep(Duration::from_millis(60)); note("desde su hilo");
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, layer | SWP_NOOWNERZORDER); note("sin dueño");
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, layer | SWP_NOSENDCHANGING); note("sin preguntar");
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, layer | SWP_FRAMECHANGED); note("con marco");
            let _ = ShowWindow(hwnd, SW_HIDE); let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, layer | SWP_SHOWWINDOW); note("esconder y enseñar");
            diag(format!("intentos: {}", tried.join(", ")));
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, layer);
        }
        for step in 1..STEPS {
            uncover(height * step / STEPS);
            std::thread::sleep(STEP);
        }
    } else {
        for step in (1..STEPS).rev() {
            uncover(height * step / STEPS);
            std::thread::sleep(STEP);
        }
        uncover(0);
        // Al fondo: detrás de la aplicación a pantalla completa, y deja de ser "siempre encima".
        let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, layer);
    }
    SetWindowRgn(hwnd, None, true);
}

fn overlap(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Deja de contar entre las barras acopladas de Windows.
unsafe fn leave_list(bar: &mut BarState) {
    if let Some(hwnd) = bar.registered.take() {
        let mut data = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd_of(hwnd),
            ..Default::default()
        };
        SHAppBarMessage(ABM_REMOVE, &mut data);
    }
}

unsafe fn unregister_bar(bar: &mut BarState) {
    leave_list(bar);
    if let (true, Some(placement)) = (crate::platform::is_shell(), bar.placement) {
        free_work_area(&placement);
    }
    bar.placement = None;
    bar.topmost = None;
}

/// Libera el hueco reservado en pantalla por todas las barras.
pub fn release_bar() {
    unsafe {
        let mut bars = BARS.lock();
        for bar in bars.values_mut() {
            unregister_bar(bar);
        }
        bars.clear();
    }
}

/// Libera el hueco de la barra de un monitor (se desconectó o se desactivó en Ajustes).
pub fn release_bar_at(index: usize) {
    unsafe {
        if let Some(mut bar) = BARS.lock().remove(&index) {
            unregister_bar(&mut bar);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{gap_faults, overlap, split_bar_span, RECT};

    #[test]
    fn a_wrong_gap_is_told_from_someone_elses_bar() {
        let rect = |left, top, right, bottom| RECT { left, top, right, bottom };
        // Vistos en Windows al cambiar de principal: el hueco de la escala de antes…
        let (bounds, bar) = (rect(-1920, 100, 0, 1180), rect(-1920, 100, 0, 155));
        assert_eq!(gap_faults(&rect(-1920, 144, 0, 1180), &bounds, &bar, true, 60), (true, false));
        // …y el de la barra de Windows, que está escondida.
        assert_eq!(gap_faults(&rect(-1920, 155, 0, 1120), &bounds, &bar, true, 60), (false, true));
        assert_eq!(gap_faults(&rect(-1920, 155, 0, 1180), &bounds, &bar, true, 60), (false, false));
        // La barra acoplada de otro programa no se toca, ni debajo ni delante de la nuestra.
        assert_eq!(gap_faults(&rect(-1920, 185, 0, 1140), &bounds, &bar, true, 60), (false, false));
        // Con la nuestra abajo.
        let bar = rect(-1920, 1125, 0, 1180);
        assert_eq!(gap_faults(&rect(-1920, 100, 0, 1125), &bounds, &bar, false, 60), (false, false));
        assert_eq!(gap_faults(&rect(-1920, 160, 0, 1136), &bounds, &bar, false, 60), (true, true));
    }

    #[test]
    fn a_bar_from_another_monitor_counts_only_if_it_crosses() {
        let rect = |left, top, right, bottom| RECT { left, top, right, bottom };
        // El principal pasa de 1920x1080 a 2560x1440: la barra del de la derecha seguía en 1920,0.
        let monitor = rect(0, 0, 2560, 1440);
        assert!(overlap(&rect(1920, 0, 3120, 55), &monitor));
        // Las de los monitores de al lado solo se tocan por el canto, también con coordenadas negativas.
        assert!(!overlap(&rect(2560, 0, 3926, 55), &monitor));
        assert!(!overlap(&rect(-1920, 100, 0, 155), &monitor));
        assert!(!overlap(&rect(0, -55, 1600, 0), &monitor));
    }

    #[test]
    fn bar_takes_the_place_of_the_hidden_taskbar() {
        // Barra de Windows de 32 px oculta en el mismo borde: la nuestra (44) empieza en el
        // borde del monitor y solo reserva los 12 px que sobresalen.
        assert_eq!(split_bar_span(32, 32, 44), (0, 12));
        // Barra de Windows más alta a otra escala (48 px al 100 %, 72 al 150 %).
        assert_eq!(split_bar_span(48, 48, 44), (0, 0));
        assert_eq!(split_bar_span(72, 72, 66), (0, 0));
        assert_eq!(split_bar_span(60, 60, 66), (0, 6));
    }

    #[test]
    fn bar_without_hidden_taskbar_reserves_its_full_height() {
        // Barra de Windows en otro borde, en modo automático o sin ocultar.
        assert_eq!(split_bar_span(0, 0, 44), (0, 44));
        // En modo automático Explorer reserva un par de píxeles.
        assert_eq!(split_bar_span(2, 2, 44), (0, 42));
    }

    #[test]
    fn other_docked_bars_still_push_ours() {
        // Otra barra acoplada de 30 px y ninguna de Windows oculta.
        assert_eq!(split_bar_span(30, 0, 44), (30, 44));
        // Barra de Windows oculta (32) más otra acoplada (18): solo se recupera lo de Windows.
        assert_eq!(split_bar_span(50, 32, 44), (18, 12));
        // El grosor medido nunca descuenta más de lo que el sistema desplazó.
        assert_eq!(split_bar_span(10, 32, 44), (0, 34));
        assert_eq!(split_bar_span(-3, 32, 44), (0, 44));
    }
}
