//! LightDesktop: barra, fondo dinámico, lanzador y widgets MCP para Windows.

// En release no abrimos consola: somos una aplicación de escritorio.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod apps;
mod bell;
mod boots;
mod brakes;
mod calc;
mod clipboard;
mod config;
mod crash;
mod drives;
mod eco;
mod mcp;
mod news;
mod optimize;
mod platform;
mod search;
mod selftest;
mod shell;
#[cfg(windows)]
mod litedesk;
mod startup;
mod state;
mod system;
mod theme;
mod toolkit;
mod trial;
mod ui;
mod update;
mod widgets;
mod workers;

use eframe::egui;
use std::sync::Arc;

const HELP: &str = "\
LightDesktop — barra, fondo dinámico, lanzador y widgets MCP para Windows

Uso: LightDesktop.exe [opción]

  (sin opciones)   Inicia LightDesktop
  --demo           Inicia con datos de ejemplo (agentes y widgets ficticios)
  --open <pestaña> Abre el Director en director, biblioteca, agentes, dispositivo, optimizar o ajustes
  --no-shell       No oculta la barra de Windows ni reserva espacio en pantalla
  --shell          Arranca como shell de Windows, en lugar de Explorer (experimental).
                   Solo tiene efecto si Explorer no está en marcha en la sesión
  --litedesk-preview  Prueba Ultra Low end sin cambiar el shell ni el inicio de sesión
  --shell-install  Apunta LightDesktop como shell de este usuario (próximo inicio de sesión)
  --shell-uninstall  Deja de ser el shell de este usuario: vuelve Explorer
  --restore        Devuelve la barra de tareas de Windows a su estado original
  --install        Copia el programa a tu perfil, crea el acceso directo y lo inicia con Windows
  --uninstall      Cierra LightDesktop y lo quita de este equipo; los ajustes se quedan
  --startup-list   Lista los programas de inicio de Windows y cuáles lanzaría (JSON)
  --startup-on <nombre>, --startup-off <nombre>
                   Enciende o apaga uno, con la misma marca que el Administrador de tareas
  --scan           Lista las aplicaciones detectadas y su categoría (JSON)
  --selftest       Comprueba la integración con este equipo e imprime un informe (JSON)
  --update-check   Mira si hay una versión más nueva publicada (JSON), sin instalarla
  --update-install Descarga e instala la última versión si es más nueva (JSON)
  --update-token   Guarda el token de GitHub que llegue por stdin (vacío: lo borra)
  --search <texto> Lo que encuentra el buscador además de las aplicaciones (JSON)
  --jump-list <app> Sus archivos recientes, lo anclado y sus tareas (JSON). Vale el nombre de
                   la aplicación o su identificador de Windows
  --toolkit        Abre Another's Toolbox, el mantenimiento de Windows (pide administrador)
  --toolkit-status Dice si está instalado y si es la versión que lleva este programa (JSON)
  --optimize-read  Dice qué hay por optimizar en este equipo, sin cambiar nada (JSON)
  --optimize-apply Aplica un plan en JSON (pide administrador); para pruebas
  --toolkit-remove Quita su copia de Program Files (administrador); no toca su historial
  --version        Muestra la versión

  mcp              Puente MCP por stdio hacia la instancia abierta
  hook             Reenvía un evento de hook de Claude Code (JSON por stdin)
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);

    // Subcomandos que hablan por stdin/stdout: nada de consola ni de ventanas.
    match args.first().map(String::as_str) {
        Some("mcp") => std::process::exit(mcp::client::run_stdio_bridge()),
        Some("hook") => std::process::exit(mcp::client::run_hook()),
        // El guardián del modo shell: solo espera. Va antes de cargar nada más.
        Some("--shell-guard") => {
            let code = args.get(1).and_then(|pid| pid.parse().ok()).map_or(2, |pid| shell::run_guard(pid, has(shell::TRIAL)));
            std::process::exit(code);
        }
        // El relevo de Explorer a LightDesktop al probar el modo shell desde Ajustes.
        Some("--shell-try") => std::process::exit(shell::run_try(args.get(1).and_then(|pid| pid.parse().ok()))),
        Some(crash::AFTER) => std::process::exit(crash::run_after(&args[1..])),
        Some(trial::GUARD) => std::process::exit(trial::run_guard(&args[1..])),
        _ => {}
    }

    #[cfg(windows)]
    if has("--litedesk-preview") {
        std::process::exit(litedesk::preview());
    }

    // Antes de nada: tras una actualización el fichero en marcha cambia de nombre.
    let _ = update::exe_path();

    if has("--update-check") || has("--update-install") || has("--update-token") {
        platform::attach_console();
        platform::init();
        std::process::exit(update_command(has("--update-token"), has("--update-install")));
    }

    if has("--toolkit") {
        platform::only_system_dlls();
        // Suele llegar elevado y sin terminal: si algo falla, se dice en un cuadro.
        platform::init();
        if let Err(err) = toolkit::open() {
            platform::show_error(&format!("No se pudo abrir {}: {err}.", toolkit::NAME));
            std::process::exit(1);
        }
        return;
    }

    if let Some(at) = args.iter().position(|a| a == "--optimize") {
        // Llega elevado y sin ventana desde la pestaña «Optimizar».
        platform::only_system_dlls();
        platform::init();
        if let Err(err) = optimize::run_elevated(args.get(at + 1).map_or("", |s| s)) {
            platform::show_error(&format!("No se pudo optimizar: {err}."));
            std::process::exit(1);
        }
        return;
    }

    if has("--optimize-read") || has("--optimize-apply") {
        platform::attach_console();
        let at = args.iter().position(|a| a == "--optimize-apply");
        let report = at.map_or_else(optimize::report, |at| optimize::apply_report(args.get(at + 1).map_or("", |s| s)));
        println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
        std::process::exit((report["ok"] != true) as i32);
    }

    if let Some(at) = args.iter().position(|a| a == "--search") {
        platform::attach_console();
        println!("{}", serde_json::to_string_pretty(&search::report(&args[at + 1..].join(" "))).unwrap_or_default());
        return;
    }

    if let Some(at) = args.iter().position(|a| a == "--jump-list") {
        platform::attach_console();
        println!("{}", serde_json::to_string_pretty(&ui::jump::report(&args[at + 1..].join(" "))).unwrap_or_default());
        return;
    }

    if has("--toolkit-status") || has("--toolkit-install") || has("--toolkit-remove") {
        platform::attach_console();
        let result = if has("--toolkit-install") {
            toolkit::install().map(|_| ())
        } else if has("--toolkit-remove") {
            toolkit::remove()
        } else {
            Ok(())
        };
        println!("{}", serde_json::to_string_pretty(&toolkit::status_json()).unwrap_or_default());
        if let Err(err) = &result {
            eprintln!("{err}");
        }
        std::process::exit(result.is_err() as i32);
    }

    if let Some(at) = args.iter().position(|a| a == "--startup-on" || a == "--startup-off") {
        platform::attach_console();
        let result = startup::switch(args.get(at + 1).map_or("", |s| s), args[at] == "--startup-on");
        match &result {
            Ok(text) => println!("{text}"),
            Err(err) => eprintln!("No se ha cambiado nada: {err}"),
        }
        std::process::exit(result.is_err() as i32);
    }

    let after = args.iter().position(|a| a == update::AFTER_UPDATE).and_then(|i| args.get(i + 1)).and_then(|pid| pid.parse::<u32>().ok());
    if has("--help") || has("-h") || has("--version") || has("--scan") || has("--selftest") || has("--bench") || has("--restore") || has("--install") || has("--uninstall") || has("--shell-install") || has("--shell-uninstall") || has("--startup-list") {
        platform::attach_console();
        platform::init();
        let code = if has("--help") || has("-h") {
            println!("{HELP}");
            0
        } else if has("--version") {
            println!("LightDesktop {}", env!("CARGO_PKG_VERSION"));
            0
        } else if has("--scan") {
            selftest::scan()
        } else if has("--startup-list") {
            println!("{}", serde_json::to_string_pretty(&startup::list_json()).unwrap_or_default());
            0
        } else if has("--selftest") {
            selftest::run()
        } else if has("--bench") {
            selftest::bench()
        } else if has("--restore") {
            platform::reset_native_taskbar();
            println!("Barra de tareas de Windows restaurada.");
            0
        } else if has("--shell-install") {
            match platform::shell_install() {
                Ok(command) => {
                    println!("LightDesktop será el shell de este usuario desde el próximo inicio de sesión.");
                    println!("Orden apuntada: {command}");
                    println!("Para deshacerlo: LightDesktop.exe --shell-uninstall");
                    println!("Si algo va mal dentro de la sesión: Ctrl+Alt+Mayús+E, o Ctrl+Mayús+Esc > Ejecutar nueva tarea > explorer.exe");
                    0
                }
                Err(err) => {
                    eprintln!("No se pudo apuntar como shell: {err}");
                    1
                }
            }
        } else if has("--shell-uninstall") {
            match platform::shell_uninstall() {
                Ok(true) => {
                    println!("LightDesktop ya no es el shell de este usuario. El próximo inicio de sesión será con el shell anterior (Explorer, salvo que hubiera otro).");
                    0
                }
                Ok(false) => {
                    println!("LightDesktop no estaba apuntado como shell de este usuario; no se ha cambiado nada.");
                    0
                }
                Err(err) => {
                    eprintln!("No se pudo deshacer: {err}");
                    1
                }
            }
        } else if has("--install") {
            match platform::install_self().and_then(|path| platform::set_autostart(true).map(|_| path)) {
                Ok(path) => {
                    let mut cfg = config::Config::load();
                    cfg.autostart = true;
                    cfg.save();
                    println!("Instalado en {path}. Se iniciará con Windows.");
                    0
                }
                Err(err) => {
                    eprintln!("No se pudo instalar: {err}");
                    1
                }
            }
        } else {
            // El modo shell se quita antes de cerrar nada: si algo falla a medias, vuelve Explorer.
            let done = platform::shell_uninstall().and_then(|_| {
                platform::close_running(std::time::Duration::from_secs(15));
                platform::uninstall_self()
            });
            match done {
                Ok(()) => {
                    let mut cfg = config::Config::load();
                    cfg.autostart = false;
                    cfg.save();
                    println!("LightDesktop ya no está en este equipo. Los ajustes siguen en {}.", config::data_dir().display());
                    0
                }
                Err(err) => {
                    eprintln!("No se pudo desinstalar: {err}");
                    1
                }
            }
        };
        std::process::exit(code);
    }

    platform::init();
    // Recién actualizado: la versión anterior aún se está cerrando.
    if let Some(pid) = after {
        platform::wait_for_exit(pid, std::time::Duration::from_secs(20));
    }
    if !platform::acquire_single_instance() {
        if has("--shell") {
            // Windows y el guardián pueden relanzar el shell a la vez: el que llega segundo se
            // retira sin hacer ruido y sin el código 0, que haría arrancar el shell de la máquina.
            std::process::exit(shell::EXIT_CODE);
        }
        // Ya hay una instancia: le pedimos que abra el Director y salimos.
        mcp::client::ask_running_instance_to_open();
        return;
    }

    // Recién actualizado: si la versión nueva no consigue arrancar, vuelve la anterior.
    let exe = update::exe_path().unwrap_or_default();
    let on_trial = trial::on_start(&exe);
    if on_trial == trial::Start::Undone {
        shell::undone();
        let mut again: Vec<&str> = args.iter().map(String::as_str).collect();
        if let Some(at) = again.iter().position(|a| *a == update::AFTER_UPDATE) {
            again.drain(at..(at + 2).min(again.len()));
        }
        let pid = std::process::id().to_string();
        again.extend([update::AFTER_UPDATE, &pid]);
        platform::spawn_detached(&exe, &again);
        std::process::exit(shell::EXIT_CODE);
    }

    let demo = has("--demo");
    let touch_shell = !has("--no-shell");

    // Ser el shell hay que pedirlo (`--shell`, que es lo que se apunta en el registro) y solo
    // vale si la sesión no tiene ya uno: con Explorer en marcha se sigue como siempre, encima.
    let shell_mode = has("--shell") && touch_shell && !platform::shell_window_exists();
    platform::set_shell_mode(shell_mode);
    let trial = shell_mode && has(shell::TRIAL);
    if shell_mode && !shell::begin(trial) {
        // Los arranques anteriores no aguantaron: Explorer ya tiene el mando.
        std::process::exit(shell::EXIT_CODE);
    }
    if shell_mode {
        #[cfg(windows)]
        if !trial && (has("--ultra-low-end") || litedesk::selected(platform::shell_command().as_deref())) {
            litedesk::run();
        }
        platform::hide_minimized_windows();
    } else if on_trial == trial::Start::Trying {
        trial::spawn_guard(&exe, &args);
    }

    // Si algo revienta, que quede escrito, la barra de Windows no se quede escondida y se vuelva a abrir.
    crash::arm(&exe, &args, shell_mode, trial, touch_shell);

    // Un escritorio pasa el día encendido: la gráfica que lleva la pantalla, que ya está despierta, y si
    // no se sabe cuál es, la que menos gaste. Con otra, cada dibujo se copia de una a otra por la memoria.
    // Hasta la 0.2.548 se apuntaba «low» en el entorno: lo heredaba la versión nueva al reiniciarse, que
    // ya no miraba la pantalla, y todo programa abierto desde aquí.
    let own_card = graphics_are_ours(std::env::var("WGPU_POWER_PREF").ok().as_deref());
    if own_card {
        std::env::remove_var("WGPU_POWER_PREF");
        if let Some(card) = platform::screen_card() {
            let _ = eframe::DRAW_WITH.set(card);
        }
    }

    let cfg = config::Config::load();
    theme::set_low_end(cfg.performance.low_end);
    platform::set_file_manager(&cfg.shell.file_manager);
    // El tamaño de texto de Windows agranda la barra.
    ui::access::refresh();
    let shared = Arc::new(state::Shared::new(cfg, demo));
    let bar = &shared.view_config().bar;
    let bar_height = bar.height * platform::monitors().first().map_or(1.0, ui::access::bar_zoom);
    let bar_bottom = bar.position == config::BarPosition::Bottom;
    if demo {
        workers::seed_demo(&shared);
    }
    workers::spawn_all(&shared);
    if trial {
        shared.toast("LightDesktop hace ahora de Windows Explorer", "Es solo una prueba. Para volver: Ctrl+Alt+Mayús+E.", widgets::ToastLevel::Info, 20, None);
    }
    let (ending, ours, leaving, waking) = (shared.clone(), exe.clone(), shared.clone(), shared.clone());
    platform::watch_session_end(
        move || {
            // Apagar el equipo no es una caída de la versión recién instalada.
            trial::closed_well(&ours);
            shell::on_session_end(&ending);
        },
        move || shell::leave(&leaving),
        move |awake| {
            shell::log(if awake { "vuelta de la suspensión" } else { "el equipo se suspende" });
            if awake {
                waking.woke_up();
            }
        },
    );
    if platform::is_installed_copy(&exe) {
        let _ = std::thread::Builder::new().name("ld-listed".into()).stack_size(128 * 1024).spawn(platform::list_as_installed);
    }
    // `--open <pestaña>`: arranca con el Director abierto (capturas y accesos directos).
    if let Some(name) = args.iter().position(|a| a == "--open").and_then(|i| args.get(i + 1)) {
        let tab = state::Tab::parse(&name.to_lowercase()).unwrap_or(state::Tab::Director);
        shared.open_launcher(Some(tab));
    }

    let screen = platform::primary_screen();
    let y = if bar_bottom { screen.height - bar_height } else { 0.0 };
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(platform::BAR_TITLE)
            .with_decorations(false)
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_always_on_top()
            .with_position([0.0, y])
            .with_inner_size([screen.width, bar_height]),
        ..Default::default()
    };

    // La biblioteca gráfica reserva de entrada bloques de cientos de megas, pensados para juegos:
    // aquí todo cabe en unos pocos.
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        if own_card {
            setup.power_preference = eframe::wgpu::PowerPreference::LowPower;
        }
        let base = setup.device_descriptor.clone();
        setup.device_descriptor = Arc::new(move |adapter| {
            let mut wanted = eframe::wgpu::DeviceDescriptor { memory_hints: eframe::wgpu::MemoryHints::MemoryUsage, ..base(adapter) };
            // Con DirectX 12, sitio para un millón de texturas y tablas: 61 MB reservados. Aquí no llegan a mil.
            wanted.required_limits.max_non_sampler_bindings = 65_536;
            wanted
        });
    }

    let app_shared = shared.clone();
    let started = std::time::Instant::now();
    let result = eframe::run_native(
        "LightDesktop",
        options,
        Box::new(move |cc| Ok(Box::new(app::LightDesktopApp::new(cc, app_shared, touch_shell)))),
    );

    // Pase lo que pase al salir, Windows recupera su barra.
    if touch_shell {
        platform::release_bar();
        platform::restore_native_taskbar();
    }
    shared.request_quit();
    // Y los programas que cedían el paso a un juego, su velocidad.
    shared.eco.lock().release(&eco::Windows);
    mcp::close(&shared);
    if let Err(err) = result {
        // Al volver de la suspensión la gráfica puede tardar en estar lista: se insiste un poco.
        let again = crash::no_drawing(&err.to_string(), started.elapsed().as_secs() >= 60);
        // En modo shell no se bloquea aquí con un cuadro de diálogo: el guardián ya está relanzando.
        // Tampoco con una versión a prueba: se vuelve a intentar o vuelve la anterior.
        if !again && !shell_mode && on_trial != trial::Start::Trying {
            platform::show_error(&format!("LightDesktop no pudo iniciar la interfaz gráfica:\n{err}"));
        }
        std::process::exit(1);
    }
    trial::closed_well(&exe);
    if shell_mode {
        shell::on_exit();
        // Nunca 0 (ver `shell::EXIT_CODE`); qué pasa ahora lo decide el guardián.
        std::process::exit(shell::EXIT_CODE);
    }
}

/// ¿Elige LightDesktop la gráfica? «low» es lo que dejaban apuntado sus versiones anteriores; con
/// cualquier otra cosa, manda quien la haya puesto.
fn graphics_are_ours(asked: Option<&str>) -> bool {
    asked.is_none_or(|asked| asked.eq_ignore_ascii_case("low"))
}

/// `--update-check`, `--update-install` y `--update-token`: lo mismo que hace el hilo de
/// actualizaciones, pero a mano y contando el resultado por la salida.
fn update_command(save_token: bool, install: bool) -> i32 {
    if save_token {
        let mut token = String::new();
        let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut token);
        let token = token.trim();
        return match platform::set_update_token(Some(token)) {
            Ok(()) => {
                println!("{}", if token.is_empty() { "Token borrado." } else { "Token guardado en el Administrador de credenciales." });
                0
            }
            Err(err) => {
                eprintln!("No se pudo guardar el token: {err}");
                1
            }
        };
    }
    let Some(exe) = update::exe_path() else {
        eprintln!("No se sabe dónde está el programa.");
        return 1;
    };
    let source = update::Source::from_system();
    let status = update::run(&source, &update::Version::current(), install, &exe, &|url, headers, max| platform::http_get(url, headers, max), &|_| {});
    println!("{}", serde_json::to_string_pretty(&status.to_json()).unwrap_or_default());
    i32::from(status.phase == update::Phase::Failed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_choice_of_an_older_version_is_not_kept() {
        assert!(super::graphics_are_ours(None));
        assert!(super::graphics_are_ours(Some("low")));
        assert!(!super::graphics_are_ours(Some("high")));
        assert!(!super::graphics_are_ours(Some("none")));
    }
}
