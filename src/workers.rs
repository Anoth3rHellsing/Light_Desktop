//! Hilos de fondo: escaneo de apps, sondeo del escritorio, salud e iconos.

use crate::apps;
use crate::apps::games::GameIndex;
use crate::state::{GameState, IconState, Shared, ShellSnapshot};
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
    loop {
        let interval = scan_interval(shared.low_end());
        let requested = shared.rescan.swap(false, Ordering::Relaxed);
        // El repaso periódico espera si se está jugando: recorre disco y registro.
        if requested || (last.is_none_or(|at| at.elapsed() >= interval) && !shared.playing()) {
            shared.catalog.write().scanning = true;
            shared.repaint_all();
            let started = Instant::now();
            let mut raw = if shared.demo { apps::demo_apps() } else { crate::platform::scan_apps() };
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
            shared.repaint_all();
        }
        std::thread::sleep(Duration::from_millis(400));
        if shared.quitting() {
            break;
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

/// Cuatro veces por segundo (una si se está jugando): ventanas abiertas, ventana activa, uso,
/// juego en marcha y avisos caducados. La comprobación de que la barra sigue encima no afloja:
/// es justo con un juego delante cuando más falta hace, y no cuesta nada.
fn shell_poller(shared: Arc<Shared>) {
    let mut tick: u64 = 0;
    let mut last = Instant::now();
    let mut last_save = Instant::now();
    let mut last_items: Option<Instant> = None;
    let mut games = GameIndex::default();
    let mut games_key = (u32::MAX, u64::MAX);
    let mut beat: u64 = 0;
    let mut yielded = false;
    let mut config_seen = shared.config_rev.load(Ordering::Relaxed);
    loop {
        // Con una barra escondida tras una pantalla completa se mira el ratón más a menudo, para
        // que aparezca en cuanto toque el borde; el resto del tiempo, un latido cada 250 ms.
        if crate::platform::reveal_active() {
            let delay = Duration::from_millis(shared.config.read().bar.reveal_delay_ms as u64);
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(50));
                if crate::platform::reveal_tick(delay) {
                    shared.repaint_bar();
                }
            }
        } else {
            std::thread::sleep(Duration::from_millis(250));
        }
        if shared.quitting() {
            shared.usage.lock().save_if_dirty();
            break;
        }
        beat += 1;
        // La barra "siempre encima" vuelve arriba aquí, sin esperar a que la interfaz se repinte.
        crate::platform::keep_bars_on_top();
        let playing = shared.playing();
        if playing && beat % 4 != 0 {
            continue;
        }
        tick += 1;
        let dt = last.elapsed().as_secs_f64();
        last = Instant::now();

        // Al guardar un ajuste, sea desde donde sea.
        let rev = shared.config_rev.load(Ordering::Relaxed);
        if rev != config_seen {
            config_seen = rev;
            apply_keyboard(&shared);
        }

        // Volumen y red: solo como shell, que es cuando la barra los enseña. El volumen se mira
        // en cada vuelta (dos llamadas a un objeto ya abierto); la red, cada cinco segundos. Con
        // Explorer debajo, solo mientras está abierto el panel propio, si es que se usa.
        if crate::platform::is_shell() || shared.panel_monitor().is_some() {
            let mut quick = *shared.quick.read();
            quick.volume = crate::platform::volume();
            if tick % 20 == 1 || quick.network == crate::platform::Network::Unknown {
                quick.network = crate::platform::network();
            }
            if quick != *shared.quick.read() {
                *shared.quick.write() = quick;
                shared.repaint_panel(); // y la barra
            }
        }

        // Son dos preguntas a Windows que contesta al momento. Jugando no lo mira nadie.
        if !playing {
            shared.read_language();
        }

        let snapshot = crate::platform::snapshot();
        // Uso: solo cuenta si hay alguien delante (menos de 2 minutos sin tocar nada).
        if snapshot.idle_secs < 120 && !snapshot.foreground_exe.is_empty() {
            shared.usage.lock().record(&usage::today_key(), &snapshot.foreground_exe, dt);
        }
        let (changed, marks_changed) = {
            let mut current = shared.shell.write();
            let relevant = !current.same_layout(&snapshot);
            let marks = !current.same_marks(&snapshot);
            shared.monitor_count.store(snapshot.monitors.len().max(1), std::sync::atomic::Ordering::Relaxed);
            *current = snapshot;
            (relevant, marks)
        };

        // Juego en marcha: se recalcula cuando cambian las ventanas, el catálogo o los ajustes.
        let key = (shared.catalog.read().scans, shared.config_rev.load(Ordering::Relaxed));
        let rebuilt = key != games_key;
        if rebuilt {
            games_key = key;
            games = GameIndex::build(&shared.catalog.read().apps, &shared.config.read().apps);
        }
        if changed || rebuilt || tick == 1 {
            let game = detect_game(&games, &shared.shell.read());
            let mut current = shared.game.write();
            if *current != game {
                *current = game;
                drop(current);
                shared.repaint_all();
            }
        }

        let low_end = shared.low_end();
        if yielded != (low_end && shared.playing()) {
            yielded = !yielded;
            crate::platform::yield_to_game(yielded);
        }

        // Los iconos del escritorio no se releen mientras se juega: nadie los ve.
        if !playing && last_items.map_or(true, |at| at.elapsed() >= Duration::from_secs(if low_end { 15 } else { 4 })) {
            last_items = Some(Instant::now());
            let items = crate::platform::desktop_items();
            let mut current = shared.desktop_items.write();
            if *current != items {
                *current = items;
                drop(current);
                shared.repaint_desktop();
            }
        }

        let pruned = shared.widgets.write().prune();
        if changed || pruned {
            shared.repaint_all();
        } else if marks_changed {
            shared.repaint_bar();
        }

        // La barra de Windows vuelve a esconderse sola al acabar el vistazo a la bandeja.
        let peek_ended = {
            let mut ui = shared.ui.lock();
            match ui.peek_until {
                Some(until) if until <= Instant::now() => {
                    ui.peek_until = None;
                    true
                }
                _ => false,
            }
        };
        if peek_ended {
            crate::platform::peek_native_taskbar(false);
            shared.repaint_bar();
        }

        if last_save.elapsed() > Duration::from_secs(60) {
            shared.usage.lock().save_if_dirty();
            last_save = Instant::now();
        }
    }
}

/// Consulta lenta de salud: al arrancar y cada 6 horas.
fn health_prober(shared: Arc<Shared>) {
    std::thread::sleep(Duration::from_secs(4));
    loop {
        // Abre un PowerShell: con LowEnd, solo cuando alguien va a leer el resultado.
        while shared.low_end() && !shared.detail_wanted() {
            std::thread::sleep(Duration::from_secs(1));
            if shared.quitting() {
                return;
            }
        }
        let probe = crate::platform::health_probe();
        *shared.probe.write() = probe;
        shared.repaint_all();
        let until = Instant::now() + Duration::from_secs(6 * 3600);
        while Instant::now() < until {
            std::thread::sleep(Duration::from_secs(2));
            if shared.quitting() {
                return;
            }
        }
    }
}

/// Extrae iconos bajo demanda y los sube como texturas.
fn icon_loader(shared: Arc<Shared>, rx: std::sync::mpsc::Receiver<String>) {
    while let Ok(key) = rx.recv() {
        let Some(ctx) = shared.ctx().cloned() else { continue };
        let state = match crate::platform::extract_icon(&key, 64) {
            Some(icon) if icon.rgba.len() == (icon.width * icon.height * 4) as usize => {
                let image = egui::ColorImage::from_rgba_premultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
                IconState::Ready(ctx.load_texture(format!("icon:{key}"), image, egui::TextureOptions::LINEAR))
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
    spawn("ld-shell", move || shell_poller(s));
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

/// Los atajos llegan en su propio hilo, no en el de la interfaz: la salida de emergencia del
/// modo shell tiene que funcionar aunque la interfaz esté colgada.
fn on_hotkey(shared: &Arc<Shared>, hotkey: crate::platform::Hotkey) {
    use crate::platform::{self, Hotkey, PowerAction};
    match hotkey {
        Hotkey::Director => shared.toggle_launcher(),
        Hotkey::Emergency => crate::shell::exit_now(),
        Hotkey::Run => platform::run_dialog(),
        Hotkey::Files => {
            platform::open_files();
        }
        Hotkey::ShowDesktop => platform::toggle_show_desktop(),
        Hotkey::MinimizeAll => {
            platform::minimize_all();
        }
        Hotkey::Settings => {
            platform::open_windows_settings();
        }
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
fn startup_runner(shared: Arc<Shared>) {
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
        // Si falló (sin red, por ejemplo) se reintenta antes.
        wait = if status.phase == Phase::Failed && !status.needs_token { Duration::from_secs(1800).min(interval) } else { interval };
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
