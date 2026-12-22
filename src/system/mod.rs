//! Métricas del equipo: CPU, memoria, discos, red, batería y procesos.

pub mod gpu;
pub mod health;
pub mod usage;

use crate::state::Shared;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{Components, Disks, Networks, ProcessesToUpdate, System};

pub const HISTORY: usize = 90;

/// Ritmo al que se mide el equipo en este momento.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sampling {
    /// Una muestra por segundo.
    #[default]
    Live,
    /// Hay un juego abierto: una muestra cada tantos segundos.
    Slow(u32),
    /// Hay un juego abierto y se pidió no medir.
    Paused,
}

impl Sampling {
    /// ¿Toca medir, si la última muestra fue hace `since`?
    pub fn due(self, since: Duration) -> bool {
        match self {
            Sampling::Live => true,
            // Medio segundo de margen: el hilo despierta cada segundo, no en el instante exacto.
            Sampling::Slow(secs) => since + Duration::from_millis(500) >= Duration::from_secs(u64::from(secs)),
            Sampling::Paused => false,
        }
    }

    /// Los sondeos caros (discos, temperatura) se espacian todavía más con un juego abierto.
    pub fn stretch(self) -> u32 {
        if self == Sampling::Live { 1 } else { 6 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub total: u64,
    pub free: u64,
    pub kind: String,
    pub removable: bool,
    pub file_system: String,
}

impl DiskInfo {
    pub fn used_fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (1.0 - self.free as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub plugged: bool,
    pub saver: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ProcInfo {
    pub name: String,
    pub cpu: f32,
    pub mem: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Metrics {
    pub cpu: f32,
    pub cpu_history: VecDeque<f32>,
    pub mem_used: u64,
    pub mem_total: u64,
    pub mem_history: VecDeque<f32>,
    pub swap_used: u64,
    pub swap_total: u64,
    pub disks: Vec<DiskInfo>,
    pub net_rx: f64,
    pub net_tx: f64,
    pub net_history: VecDeque<f32>,
    pub uptime_secs: u64,
    pub battery: Option<Battery>,
    pub max_temp: Option<f32>,
    pub top_procs: Vec<ProcInfo>,
    pub cpu_name: String,
    pub cores: usize,
    pub host: String,
    pub os: String,
    pub samples: u64,
    /// Tarjeta gráfica más ocupada; None si el sistema no la publica o está desactivada.
    pub gpu: Option<gpu::GpuSample>,
    pub gpu_history: VecDeque<f32>,
    pub sampling: Sampling,
}

impl Metrics {
    pub fn mem_fraction(&self) -> f32 {
        if self.mem_total == 0 {
            0.0
        } else {
            (self.mem_used as f64 / self.mem_total as f64).clamp(0.0, 1.0) as f32
        }
    }
}

fn push(history: &mut VecDeque<f32>, value: f32) {
    if history.len() >= HISTORY {
        history.pop_front();
    }
    history.push_back(value);
}

pub fn fmt_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn fmt_rate(bytes_per_sec: f64) -> String {
    format!("{}/s", fmt_bytes(bytes_per_sec.max(0.0) as u64))
}

pub fn fmt_duration(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, (secs % 86_400) / 3600, (secs % 3600) / 60);
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m:02} min")
    } else {
        format!("{m} min")
    }
}

fn read_disks(disks: &Disks) -> Vec<DiskInfo> {
    let mut out: Vec<DiskInfo> = disks
        .iter()
        .filter(|d| d.total_space() > 0)
        .map(|d| DiskInfo {
            name: d.name().to_string_lossy().to_string(),
            mount: d.mount_point().to_string_lossy().to_string(),
            total: d.total_space(),
            free: d.available_space(),
            kind: match d.kind() {
                sysinfo::DiskKind::SSD => "SSD".to_string(),
                sysinfo::DiskKind::HDD => "HDD".to_string(),
                _ => String::new(),
            },
            removable: d.is_removable(),
            file_system: d.file_system().to_string_lossy().to_string(),
        })
        // En Linux aparecen montajes virtuales que no interesan en el panel.
        .filter(|d| !matches!(d.file_system.as_str(), "tmpfs" | "overlay" | "squashfs" | "devtmpfs"))
        .collect();
    out.sort_by(|a, b| a.mount.cmp(&b.mount));
    out.dedup_by(|a, b| a.mount == b.mount);
    out
}

/// Top de procesos por memoria, agrupados por nombre (los navegadores lanzan decenas).
/// Memoria en uso y cuántos procesos hay, una vez.
pub fn footprint() -> Option<(u64, u32)> {
    let mut sys = System::new().ok()?;
    sys.refresh_memory();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    Some((sys.used_memory(), sys.processes().len() as u32))
}

/// Todos los programas en marcha con la memoria que usan, de más a menos.
pub fn running_programs() -> Vec<ProcInfo> {
    #[cfg(not(windows))]
    if let Some(demo) = crate::platform::demo_programs() {
        return demo;
    }
    System::new().map(|mut sys| grouped_processes(&mut sys)).unwrap_or_default()
}

fn top_processes(sys: &mut System) -> Vec<ProcInfo> {
    let mut list = grouped_processes(sys);
    list.truncate(8);
    list
}

fn grouped_processes(sys: &mut System) -> Vec<ProcInfo> {
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let cores = sys.cpus().len().max(1) as f32;
    let mut list: Vec<ProcInfo> = sys
        .processes()
        .values()
        .map(|p| ProcInfo { name: p.name().to_string_lossy().to_string(), cpu: p.cpu_usage() / cores, mem: p.memory() })
        .collect();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    let mut grouped: Vec<ProcInfo> = Vec::new();
    for p in list {
        match grouped.last_mut() {
            Some(last) if last.name == p.name => {
                last.cpu += p.cpu;
                last.mem += p.mem;
            }
            _ => grouped.push(p),
        }
    }
    grouped.sort_by(|a, b| b.mem.cmp(&a.mem));
    grouped
}

/// Hilo de muestreo. Normalmente 1 s para CPU/memoria/red, GPU cada 2 s, temperatura cada 10 s,
/// discos cada 20 s y procesos solo si alguien los mira. Con un juego abierto baja al ritmo que
/// diga `Shared::sampling` (lento o en pausa) y lo caro se espacia todavía más.
pub fn spawn_sampler(shared: Arc<Shared>) {
    std::thread::Builder::new()
        .name("ld-metrics".into())
        .spawn(move || {
            let Ok(mut sys) = System::new() else { return };
            let mut disks = Disks::new_with_refreshed_list().ok();
            let mut networks = Networks::new_with_refreshed_list().ok();
            let mut components = Components::new_with_refreshed_list().ok();
            // Los contadores de la GPU se preparan ya: así la primera muestra trae dato.
            let mut gpu_probe = if shared.config.read().performance.gpu { crate::platform::GpuProbe::new() } else { None };
            let mut gpu_unavailable = false;
            let mut first = true;

            sys.refresh_cpu_all();
            sys.refresh_memory();
            {
                let mut m = shared.metrics.write();
                m.cpu_name = sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
                m.cores = sys.cpus().len();
                m.host = System::host_name().unwrap_or_default();
                m.os = System::long_os_version().unwrap_or_default();
                if let Some(d) = &disks {
                    m.disks = read_disks(d);
                }
            }

            let start = Instant::now();
            let mut last = start;
            let (mut last_disks, mut last_temp, mut last_gpu, mut last_procs, mut last_battery) = (start, start, start, start, start);
            loop {
                std::thread::sleep(Duration::from_millis(1000));
                if shared.quitting() {
                    break;
                }
                let sampling = shared.sampling();
                // La primera muestra se toma siempre: si se arranca con un juego abierto, que al
                // menos haya una cifra que enseñar.
                if !first && !sampling.due(last.elapsed()) {
                    // Sin medir: solo se anota el cambio de ritmo y, de tarde en tarde, la batería
                    // (leerla no cuesta nada y en un portátil importa aunque se esté jugando).
                    let battery = (last_battery.elapsed() >= Duration::from_secs(60)).then(|| {
                        last_battery = Instant::now();
                        crate::platform::battery()
                    });
                    let changed = {
                        let m = shared.metrics.read();
                        m.sampling != sampling || battery.is_some_and(|b| b != m.battery)
                    };
                    if changed {
                        let mut m = shared.metrics.write();
                        m.sampling = sampling;
                        if let Some(b) = battery {
                            m.battery = b;
                        }
                        drop(m);
                        shared.repaint_bar();
                    }
                    continue;
                }
                first = false;
                let dt = last.elapsed().as_secs_f64().max(0.2);
                last = Instant::now();
                let stretch = sampling.stretch();

                sys.refresh_cpu_usage();
                sys.refresh_memory();
                let (mut rx, mut tx) = (0u64, 0u64);
                if let Some(n) = networks.as_mut() {
                    n.refresh(true);
                    for (_, data) in n.iter() {
                        rx += data.received();
                        tx += data.transmitted();
                    }
                }

                let disks_now = if last_disks.elapsed() >= Duration::from_secs(20) * stretch {
                    last_disks = Instant::now();
                    disks.as_mut().map(|d| {
                        d.refresh(true);
                        read_disks(d)
                    })
                } else {
                    None
                };

                let temp = if last_temp.elapsed() >= Duration::from_secs(10) * stretch {
                    last_temp = Instant::now();
                    components.as_mut().map(|c| {
                        c.refresh(true);
                        c.iter().filter_map(|x| x.temperature()).filter(|t| t.is_finite() && *t > 0.0).fold(0.0f32, f32::max)
                    })
                } else {
                    None
                };

                let procs = if shared.detail_wanted() && last_procs.elapsed() >= Duration::from_millis(2500) {
                    last_procs = Instant::now();
                    Some(top_processes(&mut sys))
                } else {
                    None
                };

                // GPU: Some(lectura) cuando toca medir; Some(None) apaga la métrica.
                let gpu_wanted = shared.config.read().performance.gpu;
                let gpu_now = if !gpu_wanted {
                    gpu_probe = None;
                    gpu_unavailable = false;
                    Some(None)
                } else if gpu_unavailable {
                    None
                } else if gpu_probe.is_none() {
                    // La primera lectura solo prepara los contadores; el dato llega en la siguiente.
                    gpu_probe = crate::platform::GpuProbe::new();
                    gpu_unavailable = gpu_probe.is_none();
                    last_gpu = Instant::now();
                    None
                } else if last_gpu.elapsed() >= Duration::from_millis(1500) || sampling != Sampling::Live {
                    last_gpu = Instant::now();
                    gpu_probe.as_mut().map(|probe| probe.sample())
                } else {
                    None
                };

                last_battery = Instant::now();
                let battery = crate::platform::battery();

                {
                    let mut m = shared.metrics.write();
                    m.samples += 1;
                    m.sampling = sampling;
                    m.cpu = sys.global_cpu_usage().clamp(0.0, 100.0);
                    let cpu = m.cpu / 100.0;
                    push(&mut m.cpu_history, cpu);
                    m.mem_used = sys.used_memory();
                    m.mem_total = sys.total_memory();
                    let mem = m.mem_fraction();
                    push(&mut m.mem_history, mem);
                    m.swap_used = sys.used_swap();
                    m.swap_total = sys.total_swap();
                    m.net_rx = rx as f64 / dt;
                    m.net_tx = tx as f64 / dt;
                    let net = (m.net_rx + m.net_tx) as f32;
                    push(&mut m.net_history, net);
                    m.uptime_secs = System::uptime().unwrap_or(m.uptime_secs);
                    m.battery = battery;
                    if let Some(d) = disks_now {
                        m.disks = d;
                    }
                    if let Some(t) = temp {
                        m.max_temp = if t > 0.0 { Some(t) } else { None };
                    }
                    if let Some(p) = procs {
                        m.top_procs = p;
                    }
                    match gpu_now {
                        Some(Some(sample)) => {
                            push(&mut m.gpu_history, sample.usage / 100.0);
                            m.gpu = Some(sample);
                        }
                        // Lectura fallida suelta: se conserva el último dato.
                        Some(None) if gpu_wanted => {}
                        Some(None) => {
                            m.gpu = None;
                            m.gpu_history.clear();
                        }
                        None => {}
                    }
                }
                shared.repaint_bar();
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_formatting() {
        assert_eq!(fmt_bytes(512), "512 B");
        assert_eq!(fmt_bytes(1536), "1.5 KB");
        assert_eq!(fmt_bytes(250 * 1024 * 1024 * 1024), "250 GB");
        assert_eq!(fmt_rate(2.0 * 1024.0 * 1024.0), "2.0 MB/s");
    }

    #[test]
    fn duration_formatting() {
        assert_eq!(fmt_duration(59), "0 min");
        assert_eq!(fmt_duration(3 * 3600 + 5 * 60), "3 h 05 min");
        assert_eq!(fmt_duration(2 * 86_400 + 4 * 3600), "2 d 4 h");
    }

    #[test]
    fn sampling_rhythm() {
        let secs = Duration::from_secs;
        assert!(Sampling::Live.due(secs(0)));
        assert!(!Sampling::Paused.due(secs(3600)));
        assert!(!Sampling::Slow(10).due(secs(5)));
        assert!(Sampling::Slow(10).due(secs(10)));
        // El hilo despierta cada segundo con algo de retraso: no debe saltarse un turno por milisegundos.
        assert!(Sampling::Slow(10).due(Duration::from_millis(9_600)));
        assert_eq!(Sampling::Live.stretch(), 1);
        assert!(Sampling::Slow(10).stretch() > 1);
    }

    #[test]
    fn disk_fraction_is_safe() {
        let d = DiskInfo { total: 0, free: 0, ..Default::default() };
        assert_eq!(d.used_fraction(), 0.0);
        let d = DiskInfo { total: 100, free: 25, ..Default::default() };
        assert!((d.used_fraction() - 0.75).abs() < 1e-6);
    }
}
