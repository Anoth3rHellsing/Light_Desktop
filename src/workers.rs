//! Hilos de fondo: escaneo de apps, sondeo del escritorio, salud e iconos.

use crate::apps;
use crate::apps::games::GameIndex;
use crate::apps::identity;
use crate::bell::Pace;
use crate::eco;
use crate::platform::{self, notice};
use crate::state::{GameState, IconState, Shared, ShellSnapshot, WinInfo};
use crate::system::usage;
use eframe::egui;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(err) = std::thread::Builder::new().name(name.to_string()).spawn(f) {
        eprintln!("no se pudo crear el hilo {name}: {err}");
    }
}

/// Cada cuánto se repasan solas: recorre disco y registro, y en un disco viejo se nota.
pub fn scan_interval(low_end: bool) -> Duration {
    Duration::from_secs(if low_end { 3600 } else { 180 })
}

/// Escanea las aplicaciones al arrancar, cuando se pide y cada pocos minutos
/// (así las que se instalan después aparecen solas).
fn app_scanner(shared: Arc<Shared>) {
    let mut last: Option<Instant> = None;
    while !shared.quitting() {
        let left = last.map_or(Duration::ZERO, |at| scan_interval(shared.low_end()).saturating_sub(at.elapsed()));
        // El repaso periódico espera si se está jugando: recorre disco y registro.
        let playing = shared.playing();
        if !shared.take_scan_request() && !(left.is_zero() && !playing) {
            // Al dejar de jugar, al cambiar un ajuste y al pedirlo suena el timbre.
            shared.bells.apps.wait((!playing).then_some(left));
            continue;
        }
        shared.catalog.write().scanning = true;
        if shared.ui.lock().launcher_open {
            shared.repaint_of(crate::state::launcher_viewport());
        }
        let started = Instant::now();
        let mut raw = if shared.demo { apps::demo_apps() } else { platform::scan_apps() };
        raw.push(apps::built_in());
        let entries = apps::build_catalog(raw);
        {
            let mut catalog = shared.catalog.write();
            catalog.replace(entries);
            catalog.scanning = false;
            catalog.scans += 1;
            catalog.last_scan_ms = started.elapsed().as_millis();
        }
        last = Some(Instant::now());
        // Puede que lo que está abierto sea un juego y hasta ahora no se supiera.
        platform::notice(notice::WINDOWS);
        shared.repaint_bar();
        if shared.ui.lock().launcher_open {
            shared.repaint_of(crate::state::launcher_viewport());
        }
        if shared.view_config().desktop.wallpaper == crate::config::WallpaperStyle::Planets {
            shared.repaint_desktop();
        }
    }
}

/// Juego abierto según la foto del escritorio: primero la ventana activa, luego las demás.
fn detect_game(index: &GameIndex, snapshot: &ShellSnapshot) -> Option<GameState> {
    if let Some(name) = index.find(&snapshot.foreground_exe) {
        return Some(GameState { name: name.to_string(), foreground: true });
    }
    snapshot.windows.iter().find_map(|w| index.find(&w.exe)).map(|name| GameState { name: name.to_string(), foreground: false })
}

/// De qué aplicación es cada ventana. Lo de las que siguen igual ya se sabe, salvo que haya cambiado
/// el catálogo (`rescanned`).
fn identify(shared: &Shared, windows: &mut [WinInfo], rescanned: bool) {
    let (catalog, before) = (shared.catalog.read(), shared.shell.read());
    for window in windows {
        let same = |old: &&WinInfo| old.hwnd == window.hwnd && Arc::ptr_eq(&old.who, &window.who) && old.exe == window.exe && !old.app.key.is_empty();
        let known = before.windows.iter().find(same).filter(|_| !rescanned).map(|old| old.app.clone());
        window.app = known.unwrap_or_else(|| Arc::new(identity::resolve(&catalog, &window.who, &window.exe)));
    }
}

/// Cada cuánto se repasan las ventanas aunque Windows no avise de nada: hay cosas que no cuenta
/// (un programa que cambia de estilo, un Explorer que vuelve a enseñar su barra).
const REST: Duration = Duration::from_secs(4);
/// Entre dos repintados por progreso o insignias, y entre dos vistazos cuando algo disputa el sitio.
const BEAT: Duration = Duration::from_millis(250);
/// Cambiar de idioma con Alt+Mayús es cosa de Windows y de la ventana activa: no avisa a nadie más.
/// Solo se mira con más de un idioma y la barra enseñándolo.
const LANGUAGE_BEAT: Duration = Duration::from_millis(400);
/// Volver a preguntar por la red, por si se escapa un aviso.
const NETWORK_REST: Duration = Duration::from_secs(60);

/// Los avisos que no esperan al ritmo de los repasos.
const AT_ONCE: u32 = notice::ORDER | notice::SOUND | notice::NETWORK | notice::PLANS | notice::DRIVES | notice::TEXT;

/// El hilo de ventanas: cuáles hay abiertas, cuál está delante, el uso, el juego en marcha y lo que
/// caduca. Duerme hasta que Windows avisa de algo (ver `platform::watch_windows`) o llega la hora de
/// lo siguiente. También devuelve la barra a su sitio, sin esperar a que la interfaz se repinte.
fn shell_watcher(shared: Arc<Shared>) {
    platform::watch_windows();
    if !shared.demo {
        shared.eco.lock().recover(&eco::Windows);
    }
    let start = Instant::now();
    let mut pace = Pace::new(start);
    let mut last = start; // el repaso anterior, para el uso
    let (mut last_save, mut last_beat, mut last_reveal, mut last_marks) = (start, start, start, start);
    let mut last_network = None::<Instant>;
    let mut last_output = platform::output_turn();
    let mut games = GameIndex::default();
    let mut games_key = (u32::MAX, u64::MAX);
    let mut identified = u32::MAX;
    let (mut playing, mut yielded) = (false, false);
    let mut sampling = shared.sampling();
    let mut config_seen = shared.config_rev.load(Ordering::Relaxed);
    let mut last_language = start;
    while !shared.quitting() {
        // --- Cuándo toca lo siguiente ---
        let now = Instant::now();
        let bits = platform::notices();
        pace.note(now, bits & notice::WINDOWS != 0, bits & notice::TITLES != 0);
        let insist = platform::bars_insist();
        platform::watch_order(insist);
        // Con algo tapando un monitor entero, además de los avisos, un vistazo cada poco: una
        // aplicación que se queda la pantalla para ella sola puede no decir nada.
        let disputed = (insist && shared.shell.read().covered.contains(&true)) || platform::toasts_over_director();
        let reveal = platform::reveal_active();
        let peek_until = shared.ui.lock().peek_until;
        let desktop = shared.next_desktop();
        let expiry = shared.widgets.read().next_expiry(now).map(|left| now + left);
        let language = !playing && shared.language.read().is_some();
        let next = [
            Some(pace.due(REST, playing)),
            disputed.then(|| last_beat + BEAT),
            reveal.then(|| last_reveal + platform::reveal_wait()),
            (bits & notice::MARKS != 0).then(|| last_marks + BEAT),
            language.then(|| last_language + LANGUAGE_BEAT),
            peek_until,
            expiry,
            desktop,
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(now);
        let at_once = bits & AT_ONCE;
        if at_once == 0 && next > now {
            platform::wait_notice(next - now);
            continue;
        }

        // --- Lo que no espera ---
        let bits = platform::take_notices(AT_ONCE);
        if bits & notice::DRIVES != 0 {
            crate::drives::changed(&shared);
        }
        if bits & notice::TEXT != 0 {
            shared.check_text_scale();
        }
        let pass = pace.due(REST, playing) <= now;
        if bits & notice::ORDER != 0 || pass || (disputed && last_beat + BEAT <= now) {
            last_beat = now;
            platform::keep_bars_on_top();
        }
        // Una barra escondida tras una pantalla completa aparece en cuanto el ratón toca el borde.
        if reveal && last_reveal + platform::reveal_wait() <= now {
            let delay = Duration::from_millis(shared.config.read().bar.reveal_delay_ms as u64);
            if platform::reveal_tick(delay) {
                // Con la barra a la vista las cifras vuelven a su ritmo.
                shared.bells.metrics.ring();
                shared.repaint_bar();
            }
            last_reveal = Instant::now();
        }
        if peek_until.is_some_and(|until| until <= now) {
            // La barra de Windows vuelve a esconderse sola al acabar el vistazo a la bandeja.
            shared.set_native_peek(None);
            shared.repaint_bar();
        }
        if expiry.is_some_and(|at| at <= now) && shared.widgets.write().prune() {
            shared.repaint_all();
        }
        if desktop.is_some_and(|at| at <= now) {
            shared.draw_due_desktop();
        }
        // Son dos preguntas a Windows que contesta al momento. Jugando no lo mira nadie.
        if !playing && (pass || (language && last_language + LANGUAGE_BEAT <= now)) {
            last_language = now;
            shared.read_language();
        }
        // Volumen y red: solo como shell, que es cuando la barra los enseña. Con Explorer debajo,
        // solo mientras está abierto el panel propio, si es que se usa.
        if platform::is_shell() || shared.panel_monitor().is_some() {
            let network = bits & notice::NETWORK != 0 || last_network.is_none_or(|at| at.elapsed() >= NETWORK_REST);
            // Al iniciar sesión el servicio de red puede llegar tarde.
            let network = network || (pass && shared.quick.read().network == platform::Network::Unknown);
            if network || pass || bits & notice::SOUND != 0 {
                let mut quick = *shared.quick.read();
                quick.volume = platform::volume();
                let output = platform::output_turn();
                if std::mem::replace(&mut last_output, output) != output {
                    shared.look_panel(); // el nombre de la salida y lo que suena por ella
                }
                if network {
                    quick.network = platform::network();
                    last_network = Some(now);
                }
                if quick != *shared.quick.read() {
                    *shared.quick.write() = quick;
                    shared.repaint_panel(); // y la barra
                }
            }
        }
        if platform::notices() & notice::MARKS != 0 && last_marks + BEAT <= now {
            platform::take_notices(notice::MARKS);
            last_marks = now;
            let mut windows = shared.shell.read().windows.clone();
            platform::refresh_marks(&mut windows);
            let mut current = shared.shell.write();
            if !crate::state::same_marks(&current.windows, &windows) {
                current.windows = windows;
                drop(current);
                shared.repaint_bar();
            }
        }
        if !pass {
            continue;
        }

        // --- El repaso de ventanas ---
        platform::watch_taskbar();
        let bits = platform::take_notices(notice::WINDOWS | notice::TITLES);
        let quiet = bits == 0;
        // Al guardar un ajuste, sea desde donde sea.
        let rev = shared.config_rev.load(Ordering::Relaxed);
        if std::mem::replace(&mut config_seen, rev) != rev {
            apply_keyboard(&shared);
        }
        shared.passes.fetch_add(1, Ordering::Relaxed);
        let mut snapshot = platform::snapshot();
        let scans = shared.catalog.read().scans;
        identify(&shared, &mut snapshot.windows, std::mem::replace(&mut identified, scans) != scans);
        let dt = last.elapsed().as_secs_f64();
        last = Instant::now();
        let (changed, marks_changed, before) = {
            let mut current = shared.shell.write();
            let relevant = !current.same_layout(&snapshot);
            let marks = !current.same_marks(&snapshot);
            shared.monitor_count.store(snapshot.monitors.len().max(1), Ordering::Relaxed);
            (relevant, marks, std::mem::replace(&mut *current, snapshot))
        };
        pace.done(Instant::now(), changed);
        // Uso: el tiempo desde el repaso anterior es de la que estaba delante hasta ahora, y solo
        // cuenta si había alguien.
        let attended = usage::attended(dt, shared.shell.read().idle_secs as f64);
        if !before.foreground_exe.is_empty() {
            // Lo guardado va por el programa; el nombre, solo si el programa no dice cuál es.
            let named = before.windows.iter().find(|w| w.hwnd == before.foreground).and_then(|w| w.app.counted.as_deref());
            shared.usage.lock().record(&usage::today_key(), named.unwrap_or(&before.foreground_exe), attended);
        }
        if changed {
            shared.icons.forget_windows(&shared.shell.read().windows);
        }

        // Juego en marcha: se recalcula cuando cambian las ventanas, el catálogo o los ajustes.
        let key = (shared.catalog.read().scans, shared.config_rev.load(Ordering::Relaxed));
        let rebuilt = key != games_key;
        if rebuilt {
            games_key = key;
            games = GameIndex::build(&shared.catalog.read().apps, &shared.config.read().apps);
        }
        let mut game_changed = false;
        if changed || rebuilt {
            let game = detect_game(&games, &shared.shell.read());
            let mut current = shared.game.write();
            if *current != game {
                *current = game;
                game_changed = true;
            }
        }
        let was_playing = std::mem::replace(&mut playing, shared.playing());
        if game_changed || was_playing != playing {
            shared.bells.apps.ring();
        }
        let rhythm = shared.sampling();
        if std::mem::replace(&mut sampling, rhythm) != rhythm {
            shared.bells.metrics.ring();
        }
        if yielded != (shared.low_end() && playing) {
            yielded = !yielded;
            platform::yield_to_game(yielded);
        }
        let scene = shared.eco_scene();
        {
            let mut eco = shared.eco.lock();
            // Al cerrar se suelta todo desde `main`: que no se frene nada después.
            if !shared.quitting() && eco.tick(&eco::Windows, scene, &|path| games.find(path).is_some(), Instant::now()) {
                *shared.eco_report.write() = eco.report.clone();
            }
        }

        // Algo ha pasado (o no avisa nadie), pero no con las ventanas: puede ser cosa de la barra.
        let astray = !changed && bits != notice::TITLES && platform::bars_astray();
        if changed || astray {
            shared.layout_rev.fetch_add(1, Ordering::Relaxed);
        }
        if quiet && platform::tray_active() {
            platform::tray_prune();
        }
        let pruned = shared.widgets.write().prune();
        if changed || pruned || game_changed {
            shared.repaint_all();
        } else if marks_changed || astray {
            shared.repaint_bar();
        }

        if last_save.elapsed() > Duration::from_secs(60) {
            shared.usage.lock().save_if_dirty();
            last_save = Instant::now();
        }
    }
    shared.usage.lock().save_if_dirty();
}

/// Consulta lenta de salud: al arrancar y cada 6 horas.
fn health_prober(shared: Arc<Shared>) {
    let mut wait = Duration::from_secs(4);
    loop {
        let until = Instant::now() + wait;
        // Abre un PowerShell: con LowEnd, solo cuando alguien va a leer el resultado.
        loop {
            if shared.quitting() {
                return;
            }
            let left = until.saturating_duration_since(Instant::now());
            let unwanted = shared.low_end() && !shared.detail_wanted();
            if left.is_zero() && !unwanted {
                break;
            }
            shared.bells.health.wait((!left.is_zero()).then_some(left));
        }
        let probe = platform::health_probe();
        *shared.probe.write() = probe;
        shared.repaint_all();
        wait = Duration::from_secs(6 * 3600);
    }
}

/// Extrae iconos bajo demanda y los sube como texturas.
fn icon_loader(shared: Arc<Shared>, rx: std::sync::mpsc::Receiver<String>) {
    while let Ok(key) = rx.recv() {
        let Some(ctx) = shared.ctx().cloned() else { continue };
        let state = match crate::platform::extract_icon(&key, 64) {
            Some(icon) if icon.rgba.len() == (icon.width * icon.height * 4) as usize => {
                let image = egui::ColorImage::from_rgba_premultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
                let hue = crate::ui::vitral::dominant(&icon.rgba);
                IconState::Ready(ctx.load_texture(format!("icon:{key}"), image, egui::TextureOptions::LINEAR), hue)
            }
            _ => IconState::Missing,
        };
        shared.icons.store(&key, state);
        shared.repaint_all();
    }
}

pub fn spawn_all(shared: &Arc<Shared>) {
    let (tx, rx) = std::sync::mpsc::channel();
    shared.icons.set_sender(tx);

    let s = shared.clone();
    spawn("ld-icons", move || icon_loader(s, rx));
    let s = shared.clone();
    spawn("ld-apps", move || app_scanner(s));
    let s = shared.clone();
    spawn("ld-shell", move || shell_watcher(s));
    crate::ui::icons::watch(shared);
    let s = shared.clone();
    spawn("ld-health", move || health_prober(s));

    crate::system::spawn_sampler(shared.clone());
    crate::boots::spawn(shared.clone());
    crate::mcp::spawn_server(shared.clone());

    let s = shared.clone();
    if crate::platform::is_shell() {
        spawn("ld-startup", move || startup_runner(s));
    } else {
        shared.startup.write().verdict = Some(crate::startup::Verdict::NotShell);
    }

    let s = shared.clone();
    apply_keyboard(shared);
    crate::platform::spawn_hotkey_listener(crate::platform::is_shell(), move |hotkey| on_hotkey(&s, hotkey));

    let (update_tx, update_rx) = std::sync::mpsc::channel();
    shared.set_update_channel(update_tx);
    let s = shared.clone();
    spawn("ld-update", move || updater(s, update_rx));
}

/// Pone en marcha lo que diga la configuración sobre atajos y portapapeles. Repetirlo no hace nada.
pub fn apply_keyboard(shared: &Arc<Shared>) {
    let shell = crate::platform::is_shell();
    let (keys, history) = {
        let cfg = shared.config.read();
        let keys = crate::platform::shortcuts::Keys::of(&cfg, shell);
        // Con Explorer, Win+V es de Windows y tiene su propio historial; y sin Win+V no habría forma
        // de verlo ni de borrarlo.
        let history = cfg.keyboard.clipboard_history && keys.wants("clipboard");
        (keys, history)
    };
    crate::platform::set_shortcuts(keys);
    let s = shared.clone();
    shared.clipboard.switch(history, move || s.repaint_clipboard());
}

/// Lo que abre un programa puede quedarse esperando a un aviso de Windows: fuera del hilo de los
/// atajos, que tienen que seguir contestando.
fn aside(open: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name("ld-launch".into()).spawn(open);
}

/// Los atajos llegan en su propio hilo, no en el de la interfaz: la salida de emergencia del
/// modo shell tiene que funcionar aunque la interfaz esté colgada.
fn on_hotkey(shared: &Arc<Shared>, hotkey: crate::platform::Hotkey) {
    use crate::platform::{Hotkey, PowerAction};
    match hotkey {
        Hotkey::Director => shared.toggle_launcher(),
        Hotkey::Emergency => crate::shell::exit_now(),
        Hotkey::Run => platform::run_dialog(),
        Hotkey::Files => aside(|| {
            platform::open_files();
        }),
        Hotkey::ShowDesktop => platform::toggle_show_desktop(),
        Hotkey::MinimizeAll => {
            platform::minimize_all();
        }
        Hotkey::Settings => aside(|| {
            platform::open_windows_settings();
        }),
        Hotkey::System => shared.open_launcher(Some(crate::state::Tab::Device)),
        Hotkey::Lock => shared.power(PowerAction::Lock),
        Hotkey::Snap(arrow) => platform::snap_window(arrow),
        Hotkey::Switch(step) => shared.switcher_step(step),
        Hotkey::SwitchEnd => shared.switcher_commit(),
        Hotkey::SwitchCancel => shared.switcher_cancel("cancelado con el teclado"),
        Hotkey::Windows => shared.switcher_show(platform::cursor_monitor()),
        Hotkey::Number(place) => shared.press_place(place),
        Hotkey::Clipboard => shared.toggle_clipboard(),
        Hotkey::Language => shared.next_language(),
        Hotkey::Capture => shared.capture(),
    }
}

/// Modo shell: lanza los programas apuntados para arrancar con Windows, que es cosa del shell.
/// Solo una vez por sesión, y poco a poco para no competir con el propio arranque.
pub(crate) fn startup_runner(shared: Arc<Shared>) {
    use crate::startup::{self, Launched, Verdict};
    // Solo para pruebas: `force` los lanza aunque ya se hayan lanzado; `off` no los lanza.
    let test = std::env::var("LIGHTDESKTOP_STARTUP").unwrap_or_default();
    let enabled = shared.config.read().shell.startup_apps && !shared.demo && test != "off";
    let already = crate::platform::startup_already_run();
    let verdict = startup::verdict(crate::platform::is_shell(), enabled, already.as_deref(), test == "force");
    {
        let mut report = shared.startup.write();
        report.verdict = Some(verdict);
        report.already_run_by = already.clone();
    }
    if verdict != Verdict::Run {
        crate::shell::log(&format!("inicio: no se lanza nada ({verdict:?}, ya lanzados por {already:?})"));
        return;
    }
    // La marca va antes: si LightDesktop cae a medias, el relanzado no los repite.
    crate::platform::startup_mark_run();
    let entries = crate::platform::startup_entries();
    let mut planned = startup::plan(&entries);
    // Solo para pruebas: lanzar únicamente las entradas cuyo nombre empieza así.
    if let Ok(prefix) = std::env::var("LIGHTDESKTOP_STARTUP_ONLY") {
        planned.retain(|entry| entry.name.starts_with(&prefix));
    }
    {
        let mut report = shared.startup.write();
        report.disabled = entries.iter().filter(|entry| entry.disabled).count();
        report.pending = planned.len();
    }
    // Primero el escritorio: la barra y el fondo ya están en pantalla cuando empiezan a abrirse.
    std::thread::sleep(Duration::from_millis(1500));
    for entry in planned {
        if shared.quitting() {
            break;
        }
        let ok = crate::platform::startup_launch(&entry);
        let mut report = shared.startup.write();
        report.launched.push(Launched { name: entry.name, command: entry.command, ok });
        report.pending = report.pending.saturating_sub(1);
        drop(report);
        std::thread::sleep(Duration::from_millis(400));
    }
    crate::shell::log(&format!("inicio: {}", shared.startup.read().summary()));
    let failed = shared.startup.read().failed().join(", ");
    if !failed.is_empty() {
        shared.toast("No se ha abierto todo lo del inicio", &format!("{failed}. La lista está en Ajustes › Modo shell."), crate::widgets::ToastLevel::Warning, 12, None);
    }
    shared.repaint_all();
}

/// La versión recién instalada se da por buena cuando lleva un rato en marcha y dibujando.
fn settle_trial(shared: &Shared, exe: &std::path::Path) {
    while crate::trial::pending(exe) && !shared.quitting() {
        std::thread::sleep(crate::trial::settled());
        if shared.ui_beat.frames.load(Ordering::Relaxed) >= 2 {
            crate::trial::confirm(exe);
            if !crate::trial::pending(exe) {
                crate::update::clean_leftovers(exe);
            }
            return;
        }
    }
}

/// Actualización automática. Duerme hasta la siguiente comprobación o hasta que se le pida una
/// desde Ajustes: entre medias no hace nada.
fn updater(shared: Arc<Shared>, commands: std::sync::mpsc::Receiver<crate::update::Command>) {
    use crate::config::UpdateMode;
    use crate::update::{self, Command, Phase, Version};
    use crate::state::Tab;
    use crate::widgets::{ToastLevel, ToastLink};
    use std::sync::mpsc::RecvTimeoutError;

    let Some(exe) = update::exe_path() else { return };
    // La versión anterior, si esta llegó por una actualización; mientras está a prueba, se guarda.
    if crate::trial::pending(&exe) {
        let (s, exe) = (shared.clone(), exe.clone());
        spawn("ld-trial", move || settle_trial(&s, &exe));
    } else {
        update::clean_leftovers(&exe);
    }
    if let Some((version, true)) = crate::trial::rejected(&exe) {
        let text = format!("Se cerraba al abrirse, así que ha vuelto la {}. Se instalará sola la siguiente que salga.", env!("CARGO_PKG_VERSION"));
        shared.toast(&format!("La versión {version} no funciona en este equipo"), &text, ToastLevel::Warning, 20, Some(ToastLink::Tab(Tab::Settings)));
        crate::trial::told(&exe, &version);
    }
    // Con lo que hay ya instalado, aunque todavía no esté en uso.
    let mut current = Version::current();
    let mut pending: Option<String> = None;
    // En una compilación de desarrollo no se sustituye sola (salvo en las pruebas).
    let testing = std::env::var_os(update::API_ENV).is_some();
    let auto_allowed = !cfg!(debug_assertions) || testing;
    // La primera comprobación, con el arranque ya asentado.
    let mut wait = Duration::from_secs(if testing { 3 } else { 90 });
    loop {
        let command = match commands.recv_timeout(wait) {
            Ok(command) => Some(command),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if shared.quitting() {
            return;
        }
        let cfg = shared.config.read().update.clone();
        let interval = Duration::from_secs(cfg.check_hours as u64 * 3600);
        if command.is_none() {
            // Con datos de ejemplo no se busca nada (salvo en las pruebas, que no salen del equipo).
            if cfg.mode == UpdateMode::Off || (shared.demo && !testing) {
                wait = interval;
                continue;
            }
            // Una cosa cada vez: primero, que esta demuestre que funciona.
            if crate::trial::pending(&exe) && pending.is_none() {
                wait = Duration::from_secs(if testing { 2 } else { 30 });
                continue;
            }
            // Con un juego en marcha no se toca ni la red ni el disco.
            if shared.game.read().is_some() {
                wait = Duration::from_secs(600);
                continue;
            }
        }
        let install = command == Some(Command::Install) || (cfg.mode == UpdateMode::Auto && auto_allowed);
        let before = shared.update.read().phase;
        let publish = |status: update::Status| {
            *shared.update.write() = status;
            shared.repaint_all();
        };
        let source = update::Source::from_system();
        let run = |install| update::run(&source, &current, install, &exe, &|url, headers, max| crate::platform::http_get(url, headers, max), &publish);
        // La que no arrancó aquí no se vuelve a poner sola: solo si se pide.
        let rejected = crate::trial::rejected(&exe).map(|(version, _)| version).filter(|_| command != Some(Command::Install));
        let mut status = run(install && rejected.is_none());
        let refused = rejected.is_some() && status.latest == rejected;
        if install && !refused && status.phase == Phase::Available {
            status = run(true);
        }
        drop(source);
        match status.phase {
            Phase::Ready => {
                if let Some(version) = status.latest.as_deref() {
                    current = Version::parse(version).unwrap_or(current);
                    pending = Some(version.to_string());
                    shared.toast(&format!("LightDesktop {version} instalada"), "Entra en uso al reiniciar LightDesktop (Ajustes › Inicio y actualizaciones).", ToastLevel::Success, 12, Some(ToastLink::Tab(Tab::Settings)));
                }
            }
            Phase::Available if before != Phase::Available && !refused => {
                let version = status.latest.clone().unwrap_or_default();
                shared.toast(&format!("Hay una versión nueva: {version}"), "Se instala desde Ajustes › Inicio y actualizaciones.", ToastLevel::Info, 12, Some(ToastLink::Tab(Tab::Settings)));
            }
            _ => {}
        }
        // Si falló por la red, se reintenta antes.
        wait = if status.phase == Phase::Failed && status.retry_soon && !status.needs_token { Duration::from_secs(1800).min(interval) } else { interval };
        status.keep_pending(pending.as_deref());
        publish(status);
    }
}

/// Sesiones y widgets de ejemplo para `--demo` (capturas y pruebas visuales).
pub fn seed_demo(shared: &Shared) {
    use serde_json::json;
    let mut store = shared.widgets.write();
    let base = |id: &str, cwd: &str, event: &str| json!({ "session_id": id, "cwd": cwd, "hook_event_name": event });

    let mut e = base("demo-1", "C:\\dev\\lightdesktop", "UserPromptSubmit");
    e["prompt"] = json!("Añade el widget de uso semanal y arregla el parpadeo de la barra");
    store.apply_hook(&e, true);
    let mut e = base("demo-1", "C:\\dev\\lightdesktop", "PostToolUse");
    e["tool_name"] = json!("TodoWrite");
    e["tool_input"] = json!({ "todos": [
        { "content": "Leer el módulo de uso", "status": "completed" },
        { "content": "Gráfica de 7 días", "status": "completed" },
        { "content": "Corregir repintado de la barra", "status": "in_progress" },
        { "content": "Tests del agrupado por día", "status": "pending" },
        { "content": "Actualizar el README", "status": "pending" }
    ] });
    store.apply_hook(&e, true);
    let mut e = base("demo-1", "C:\\dev\\lightdesktop", "PreToolUse");
    e["tool_name"] = json!("Edit");
    e["tool_input"] = json!({ "file_path": "C:\\dev\\lightdesktop\\src\\ui\\bar.rs" });
    store.apply_hook(&e, true);

    let mut e = base("demo-2", "C:\\dev\\tienda-api", "Notification");
    e["message"] = json!("Necesita permiso para ejecutar las migraciones");
    store.apply_hook(&e, true);

    let _ = store.upsert_from_json(&json!({
        "id": "ci", "title": "CI · rama main", "source": "GitHub Actions", "kind": "progress", "progress": 0.72,
        "text": "Compilando LightDesktop.exe (release)"
    }));
    let _ = store.upsert_from_json(&json!({
        "id": "ventas", "title": "Pedidos de hoy", "source": "Tienda", "kind": "metric", "value": 128, "unit": "pedidos"
    }));
}
