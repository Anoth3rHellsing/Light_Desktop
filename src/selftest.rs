//! Comprobaciones por línea de comandos. Sirven para verificar en una máquina real
//! (y en CI, sobre Windows de verdad) que el escaneo y las consultas al sistema funcionan.

use crate::apps::{self, Launch};
use crate::config::AppsConfig;
use crate::system::health;
use serde_json::json;

fn launch_json(launch: &Launch) -> serde_json::Value {
    match launch {
        Launch::AppsFolder(id) => json!({ "apps_folder": id }),
        Launch::Path(path) => json!({ "path": path }),
        Launch::Url(url) => json!({ "url": url }),
        Launch::Toolkit => json!({ "toolkit": crate::toolkit::VERSION }),
    }
}

/// `--scan`: catálogo completo en JSON.
pub fn scan() -> i32 {
    let started = std::time::Instant::now();
    let catalog = apps::build_catalog(crate::platform::scan_apps());
    let cfg = AppsConfig::default();
    let list: Vec<_> = catalog
        .iter()
        .map(|a| {
            json!({
                "id": a.id, "name": a.name, "category": a.category(&cfg), "source": a.source,
                "hidden": a.noise, "target": a.target, "launch": launch_json(&a.launch),
            })
        })
        .collect();
    let out = json!({ "count": list.len(), "scan_ms": started.elapsed().as_millis() as u64, "apps": list });
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    0
}

/// `--selftest`: un informe corto de cada integración. Código 1 si algo esencial falla.
pub fn run() -> i32 {
    let mut failures: Vec<String> = Vec::new();

    let started = std::time::Instant::now();
    let catalog = apps::build_catalog(crate::platform::scan_apps());
    let scan_ms = started.elapsed().as_millis() as u64;
    let cfg = AppsConfig::default();
    let visible: Vec<_> = catalog.iter().filter(|a| a.visible(&cfg)).collect();
    let mut by_category = serde_json::Map::new();
    for category in apps::CATEGORIES {
        let count = visible.iter().filter(|a| a.category(&cfg) == category.id).count();
        by_category.insert(category.id.to_string(), json!(count));
    }
    if cfg!(windows) && visible.is_empty() {
        failures.push("el escaneo no encontró ninguna aplicación".into());
    }

    // Iconos: los pedimos para unas cuantas apps reales.
    let mut icons_ok = 0;
    let mut icons_tried = 0;
    let mut icon_sample = Vec::new();
    for app in visible.iter().filter(|a| !a.icon_key.is_empty()).take(12) {
        icons_tried += 1;
        match crate::platform::extract_icon(&app.icon_key, 64) {
            Some(icon) => {
                let opaque = icon.rgba.chunks_exact(4).filter(|p| p[3] > 0).count();
                if icon.width > 0 && opaque > 0 {
                    icons_ok += 1;
                }
                icon_sample.push(json!({ "app": app.name, "size": format!("{}x{}", icon.width, icon.height), "opaque_pixels": opaque }));
            }
            None => icon_sample.push(json!({ "app": app.name, "size": null })),
        }
    }
    if cfg!(windows) && icons_tried > 0 && icons_ok == 0 {
        failures.push("no se pudo extraer ningún icono".into());
    }

    let snapshot = crate::platform::snapshot();
    let desktop = crate::platform::desktop_items(Default::default());
    let probe = crate::platform::health_probe();
    let battery = crate::platform::battery();
    let screen = crate::platform::primary_screen();
    if screen.width < 320.0 || screen.height < 200.0 {
        failures.push(format!("tamaño de pantalla inverosímil: {}x{}", screen.width, screen.height));
    }

    // Juegos reconocibles y, de las ventanas abiertas ahora, cuáles lo serían.
    let games = apps::games::GameIndex::build(&catalog, &cfg);
    let game_windows: Vec<&str> = snapshot.windows.iter().filter_map(|w| games.find(&w.exe)).collect();

    // Métricas: dos muestras separadas para que la CPU (y la GPU) tengan con qué comparar.
    let mut metrics = crate::system::Metrics::default();
    let mut gpu_probe = crate::platform::GpuProbe::new();
    let gpu_counters = gpu_probe.is_some();
    let gpu_started = std::time::Instant::now();
    if let Ok(mut sys) = sysinfo::System::new() {
        sys.refresh_cpu_usage();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        metrics.cpu = sys.global_cpu_usage();
        metrics.mem_total = sys.total_memory();
        metrics.mem_used = sys.used_memory();
        metrics.cores = sys.cpus().len();
        metrics.uptime_secs = sysinfo::System::uptime().unwrap_or(0);
    }
    if metrics.mem_total == 0 {
        failures.push("no se pudo leer la memoria del sistema".into());
    }
    let report = health::evaluate(&metrics, &probe);
    // Sin tarjeta con controlador WDDM (máquinas virtuales, CI) no hay lectura: no es un fallo.
    let gpu = gpu_probe.as_mut().and_then(|p| p.sample());
    let gpu_ms = gpu_started.elapsed().as_millis() as u64;

    let out = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "ok": failures.is_empty(),
        "failures": failures,
        "screen": { "width": screen.width, "height": screen.height, "scale": screen.scale },
        "monitors": snapshot.monitors.iter().map(|m| json!({
            "name": m.name, "primary": m.primary, "x": m.x, "y": m.y, "width": m.width, "height": m.height, "scale": m.scale,
        })).collect::<Vec<_>>(),
        "apps": {
            "total": catalog.len(), "visible": visible.len(), "scan_ms": scan_ms, "by_category": by_category,
            "sample": visible.iter().take(15).map(|a| json!({ "name": a.name, "category": a.category(&cfg), "source": a.source })).collect::<Vec<_>>(),
        },
        "icons": { "tried": icons_tried, "ok": icons_ok, "sample": icon_sample },
        "windows": {
            "count": snapshot.windows.len(),
            "foreground_exe": snapshot.foreground_exe,
            "titles": snapshot.windows.iter().take(10).map(|w| json!({ "title": w.title, "exe": w.exe, "monitor": w.monitor })).collect::<Vec<_>>(),
        },
        "desktop_items": desktop.iter().take(20).map(|d| json!({ "name": d.name, "group": d.group })).collect::<Vec<_>>(),
        "battery": battery.map(|b| json!({ "percent": b.percent, "plugged": b.plugged })),
        "metrics": { "cpu_percent": metrics.cpu, "cores": metrics.cores, "mem_total": metrics.mem_total, "mem_used": metrics.mem_used },
        "gpu": {
            "counters": gpu_counters, "elapsed_ms": gpu_ms,
            "sample": gpu.as_ref().map(|g| json!({ "name": g.name, "usage_percent": g.usage, "mem_used": g.mem_used, "mem_total": g.mem_total })),
        },
        "games": { "clues": games.len(), "open_now": game_windows },
        // Shell: si hay uno en la sesión ahora mismo y cuál tiene apuntado este usuario.
        "shell": {
            "session_has_shell": crate::platform::shell_window_exists(),
            "installed": crate::shell::status().installed,
            "command": crate::shell::status().command,
        },
        "health": {
            "score": report.score, "verdict": report.verdict(),
            "physical_disks": probe.physical_disks.iter().map(|d| json!({ "name": d.name, "media": d.media, "health": d.health, "size": d.size })).collect::<Vec<_>>(),
            "battery_wear": probe.battery_wear, "pending_reboot": probe.pending_reboot,
        },
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    if out["ok"] == true {
        0
    } else {
        1
    }
}

/// Media y máximo, en milisegundos, de ejecutar `f` varias veces.
fn time_ms(rounds: usize, mut f: impl FnMut()) -> serde_json::Value {
    let mut total = 0.0f64;
    let mut worst = 0.0f64;
    for _ in 0..rounds {
        let started = std::time::Instant::now();
        f();
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        total += ms;
        worst = worst.max(ms);
    }
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    json!({ "avg_ms": round(total / rounds.max(1) as f64), "max_ms": round(worst), "rounds": rounds })
}

/// `--bench`: cuánto cuesta cada cosa que LightDesktop mide en segundo plano, y qué supone eso
/// por segundo a ritmo normal y con el modo juego. Mide solo los hilos de fondo, no el dibujo.
pub fn bench() -> i32 {
    use sysinfo::{Components, Disks, Networks, ProcessesToUpdate, System};
    let pause = || std::thread::sleep(std::time::Duration::from_millis(120));
    let mut out = serde_json::Map::new();
    let avg = |v: &serde_json::Value| v["avg_ms"].as_f64().unwrap_or(0.0);

    let Ok(mut sys) = System::new() else {
        println!("{}", json!({ "ok": false, "error": "no se pudo abrir la información del sistema" }));
        return 1;
    };
    sys.refresh_cpu_all();
    let cpu_mem = time_ms(20, || {
        pause();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
    });
    // El tiempo de la espera no es coste: se descuenta.
    let cpu_mem = json!({ "avg_ms": ((avg(&cpu_mem) - 120.0).max(0.0) * 1000.0).round() / 1000.0, "rounds": 20 });

    let mut networks = Networks::new_with_refreshed_list().ok();
    let network = time_ms(20, || {
        if let Some(n) = networks.as_mut() {
            n.refresh(true);
        }
    });
    let mut disks = Disks::new_with_refreshed_list().ok();
    let disk = time_ms(5, || {
        if let Some(d) = disks.as_mut() {
            d.refresh(true);
        }
    });
    let mut components = Components::new_with_refreshed_list().ok();
    let temperature = time_ms(5, || {
        if let Some(c) = components.as_mut() {
            c.refresh(true);
        }
    });
    let processes = time_ms(5, || {
        sys.refresh_processes(ProcessesToUpdate::All, true);
    });
    // Lo que pesa el shell: Explorer y los procesos que arrancan con él, frente a LightDesktop.
    // Sirve para comparar la misma máquina con Explorer y sin él.
    const SHELL_PROCESSES: [&str; 9] = [
        "explorer", "startmenuexperiencehost", "searchhost", "searchapp", "shellexperiencehost",
        "textinputhost", "widgets", "sihost", "lightdesktop",
    ];
    let mut shell_processes = serde_json::Map::new();
    let (mut shell_memory, mut shell_cpu) = (0u64, 0u64);
    for name in SHELL_PROCESSES {
        let (mut count, mut memory, mut cpu_ms) = (0u32, 0u64, 0u64);
        for process in sys.processes().values() {
            let exe = process.name().to_string_lossy().to_lowercase();
            if exe.trim_end_matches(".exe") == name {
                count += 1;
                memory += process.memory();
                cpu_ms += process.accumulated_cpu_time();
            }
        }
        if count > 0 {
            if name != "lightdesktop" {
                shell_memory += memory;
                shell_cpu += cpu_ms;
            }
            shell_processes.insert(name.into(), json!({ "count": count, "memory_mb": (memory as f64 / 1048576.0 * 10.0).round() / 10.0, "cpu_ms_total": cpu_ms }));
        }
    }
    sys.refresh_memory();
    let shell_weight = json!({
        "session_has_shell": crate::platform::shell_window_exists(),
        "processes": shell_processes,
        "explorer_side_memory_mb": (shell_memory as f64 / 1048576.0 * 10.0).round() / 10.0,
        "explorer_side_cpu_ms_total": shell_cpu,
        "system_memory_used_mb": (sys.used_memory() as f64 / 1048576.0).round(),
        "process_count": sys.processes().len(),
    });
    let battery = time_ms(20, || {
        let _ = crate::platform::battery();
    });
    let snapshot = time_ms(20, || {
        let _ = crate::platform::snapshot();
    });
    let desktop_items = time_ms(5, || {
        let _ = crate::platform::desktop_items(Default::default());
    });
    let raise = time_ms(20, || {
        let _ = crate::platform::keep_bars_on_top();
    });
    // Con la barra escondida tras una pantalla completa: dónde está el ratón, de 7 a 20 veces por segundo.
    let reveal = time_ms(200, || {
        let _ = crate::platform::reveal_tick(std::time::Duration::from_secs(1));
    });

    let mut gpu_probe = crate::platform::GpuProbe::new();
    let mut gpu_sample = None;
    let gpu = match gpu_probe.as_mut() {
        Some(probe) => {
            std::thread::sleep(std::time::Duration::from_millis(600));
            let cost = time_ms(10, || {
                if let Some(sample) = probe.sample() {
                    gpu_sample = Some(sample);
                }
            });
            json!({ "counters": true, "avg_ms": cost["avg_ms"], "max_ms": cost["max_ms"], "reading": gpu_sample.is_some() })
        }
        None => json!({ "counters": false, "avg_ms": 0.0, "reading": false }),
    };

    let started = std::time::Instant::now();
    let catalog = apps::build_catalog(crate::platform::scan_apps());
    let scan_ms = started.elapsed().as_secs_f64() * 1000.0;
    let cfg = AppsConfig::default();
    let started = std::time::Instant::now();
    let index = apps::games::GameIndex::build(&catalog, &cfg);
    let index_ms = started.elapsed().as_secs_f64() * 1000.0;
    let windows = crate::platform::snapshot();
    let lookup = time_ms(200, || {
        let _ = index.find(&windows.foreground_exe);
        for w in &windows.windows {
            let _ = index.find(&w.exe);
        }
    });

    // Milisegundos de CPU por cada segundo de reloj, sumando cada tarea a su ritmo. Las ventanas,
    // sin contar los avisos de Windows: solo el repaso de respaldo.
    const BACKUP_SECS: f64 = 4.0;
    let gpu_ms = avg(&gpu);
    let live = avg(&cpu_mem) + avg(&network) / 3.0 + avg(&battery) + gpu_ms / 2.0 + avg(&temperature) / 10.0 + avg(&disk) / 20.0
        + (avg(&snapshot) + avg(&raise)) / BACKUP_SECS + avg(&desktop_items) / 4.0 + scan_ms / 180.0;
    let slow = |every: f64| {
        (avg(&cpu_mem) + avg(&network) + avg(&battery) + gpu_ms) / every + avg(&temperature) / 60.0 + avg(&disk) / 120.0
            + (avg(&snapshot) + avg(&raise)) / BACKUP_SECS + 7.0 * avg(&reveal)
    };
    let paused = avg(&battery) / 60.0 + (avg(&snapshot) + avg(&raise)) / BACKUP_SECS + 7.0 * avg(&reveal);
    let detail = live + avg(&network) * 2.0 / 3.0 + avg(&processes) / 2.5;
    let cores = sys.cpus().len().max(1) as f64;
    let share = |ms: f64| json!({
        "ms_per_second": (ms * 1000.0).round() / 1000.0,
        "percent_of_one_core": (ms / 10.0 * 1000.0).round() / 1000.0,
        "percent_of_whole_cpu": (ms / 10.0 / cores * 10000.0).round() / 10000.0,
    });

    out.insert("ok".into(), json!(true));
    out.insert("cores".into(), json!(cores));
    out.insert("windows_open".into(), json!(windows.windows.len()));
    out.insert("each".into(), json!({
        "cpu_and_memory": cpu_mem, "network": network, "battery": battery, "gpu": gpu, "temperature": temperature,
        "disks": disk, "processes_detail": processes, "window_snapshot": snapshot, "bar_on_top_check": raise, "bar_reveal_check": reveal,
        "desktop_items": desktop_items, "app_scan_ms": scan_ms.round(), "game_index_build_ms": (index_ms * 1000.0).round() / 1000.0,
        "game_lookup": lookup,
    }));
    out.insert("per_second".into(), json!({
        "normal": share(live),
        "normal_with_device_tab_open": share(detail),
        "game_slow_10s": share(slow(10.0)),
        "game_paused": share(paused),
    }));
    out.insert("shell_weight".into(), shell_weight);
    out.insert("note".into(), json!("Solo hilos de fondo (medición y sondeo de ventanas). El dibujo de la barra y del fondo animado va aparte."));
    println!("{}", serde_json::to_string_pretty(&serde_json::Value::Object(out)).unwrap_or_default());
    0
}
