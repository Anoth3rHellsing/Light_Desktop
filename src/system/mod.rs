//! Métricas del equipo: CPU, memoria, discos, red, batería y procesos.

pub mod gpu;
pub mod health;
pub mod memory;
pub mod usage;

use crate::state::Shared;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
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
    /// LowEnd sin ningún juego delante: una muestra cada tantos segundos.
    Spaced(u32),
}

impl Sampling {
    /// Lo que falta para medir otra vez, si la última muestra fue hace `since`. `None`: no toca.
    pub fn left(self, since: Duration) -> Option<Duration> {
        let every = match self {
            Sampling::Live => 1,
            Sampling::Slow(secs) | Sampling::Spaced(secs) => u64::from(secs),
            Sampling::Paused => return None,
        };
        Some(Duration::from_secs(every).saturating_sub(since))
    }

    /// Los sondeos caros (discos, temperatura) se espacian todavía más con un juego abierto.
    pub fn stretch(self) -> u32 {
        if self.for_game() { 6 } else { 1 }
    }

    /// ¿Es por un juego? (Para avisar de que las cifras no van en tiempo real.)
    pub fn for_game(self) -> bool {
        matches!(self, Sampling::Slow(_) | Sampling::Paused)
    }
}

#[derive(Clone, Debug, Default)]
pub struct DiskInfo {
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
    /// Lo que ocupa en la RAM, contando lo que comparte con otros. Para repartir culpas, `memory`.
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
    /// Núcleos de verdad, sin contar los hilos dobles (0 si no se sabe).
    pub physical_cores: usize,
    pub host: String,
    pub os: String,
    pub samples: u64,
    /// Tarjeta gráfica más ocupada; None si el sistema no la publica o está desactivada.
    pub gpu: Option<gpu::GpuSample>,
    pub gpu_history: VecDeque<f32>,
    pub sampling: Sampling,
}

impl Metrics {
    /// Lo que enseña la barra, redondeado como allí (y cuántos discos hay, por los USB que
    /// llegan): mientras no cambie, no hay nada que volver a dibujar.
    fn on_bar(&self) -> (i32, i32, Option<i32>, Option<Battery>, Sampling, usize) {
        let whole = |v: f32| v.round() as i32;
        (whole(self.cpu), whole(self.mem_fraction() * 100.0), self.gpu.as_ref().map(|g| whole(g.usage)), self.battery, self.sampling, self.disks.len())
    }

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
        format!("{value:.1} {}", UNITS[unit]).replace('.', ",")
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
    #[cfg(not(windows))]
    if let Some((disks, _)) = crate::platform::demo_pc() {
        return disks;
    }
    let mut out: Vec<DiskInfo> = disks
        .iter()
        .filter(|d| d.total_space() > 0)
        .map(|d| DiskInfo {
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
    out.extend(crate::platform::discs());
    out.sort_by(|a, b| a.mount.cmp(&b.mount));
    out.dedup_by(|a, b| a.mount == b.mount);
    out
}

/// Por qué a este equipo le convendría LowEnd, o `None` si va sobrado. Solo sirve para ofrecerlo.
pub fn modest(physical_cores: usize, mem_total: u64, software_drawing: bool) -> Option<String> {
    const GB: u64 = 1024 * 1024 * 1024;
    let mut why = Vec::new();
    if (1..=2).contains(&physical_cores) {
        why.push(if physical_cores == 1 { "un núcleo".to_string() } else { "dos núcleos".to_string() });
    }
    // Un equipo de 4 GB declara algo menos: el resto se lo queda la gráfica.
    if mem_total > 0 && mem_total <= 4 * GB + GB / 4 {
        why.push(format!("{:.0} GB de memoria", (mem_total as f64 / GB as f64).max(1.0)));
    }
    if software_drawing {
        why.push("dibuja sin ayuda de la gráfica".to_string());
    }
    (!why.is_empty()).then(|| why.join(", "))
}

/// Memoria en uso y cuántos procesos hay, una vez.
pub fn footprint() -> Option<(u64, u32)> {
    let mut sys = System::new().ok()?;
    sys.refresh_memory();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    Some((sys.used_memory(), sys.processes().len() as u32))
}

/// Todos los programas en marcha con la memoria que usan, de más a menos. Es una lectura suelta, para
/// quien la pide: no se hace de fondo.
pub fn running_programs() -> Vec<memory::Program> {
    memory::by_program(crate::platform::processes(), &crate::platform::gpu_use())
}

/// Top de procesos por memoria, agrupados por nombre (los navegadores lanzan decenas).
fn top_processes(sys: &mut System) -> Vec<ProcInfo> {
    #[cfg(not(windows))]
    if let Some((_, programs)) = crate::platform::demo_pc() {
        return programs;
    }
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
            let mut gpu_probe = if shared.view_config().performance.gpu { crate::platform::GpuProbe::new() } else { None };
            let mut gpu_unavailable = false;
            let mut first = true;

            sys.refresh_cpu_all();
            sys.refresh_memory();
            {
                let mut m = shared.metrics.write();
                m.cpu_name = sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
                m.cores = sys.cpus().len();
                m.physical_cores = System::physical_core_count().unwrap_or(0);
                m.mem_total = sys.total_memory();
                m.host = System::host_name().unwrap_or_default();
                m.os = System::long_os_version().unwrap_or_default();
                if let Some(d) = &disks {
                    m.disks = read_disks(d);
                }
            }

            let start = Instant::now();
            let (mut last, mut last_net) = (start, start);
            let (mut last_disks, mut last_temp, mut last_gpu, mut last_procs, mut last_battery) = (start, start, start, start, start);
            loop {
                // La primera muestra se toma siempre: si se arranca con un juego abierto, que al
                // menos haya una cifra que enseñar.
                let rhythm = |sampling| if first { Sampling::Live } else { sampling };
                let left = rhythm(shared.sampling()).left(last.elapsed());
                if left != Some(Duration::ZERO) && !shared.disks_stale.load(Ordering::Relaxed) {
                    // Suena si cambia el ritmo: se abre o se cierra un juego, alguien mira las cifras…
                    let battery = Duration::from_secs(60);
                    shared.bells.metrics.wait(Some(left.map_or(battery, |left| left.min(battery))));
                }
                if shared.quitting() {
                    break;
                }
                // Ha llegado o se ha ido una unidad: solo se miran los discos, a cualquier ritmo.
                if shared.disks_stale.swap(false, Ordering::Relaxed) {
                    if let Some(d) = disks.as_mut() {
                        last_disks = Instant::now();
                        d.refresh(true);
                        let found = read_disks(d);
                        shared.metrics.write().disks = found;
                        shared.repaint_all();
                    }
                }
                let sampling = shared.sampling();
                if rhythm(sampling).left(last.elapsed()) != Some(Duration::ZERO) {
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
                last = Instant::now();
                let stretch = sampling.stretch();

                sys.refresh_cpu_usage();
                sys.refresh_memory();
                // La red cuesta el doble que CPU y memoria juntas y la barra no la enseña: cada
                // segundo solo si alguien la mira; en el widget, cada 3, y tapado, cada 10.
                let net_every = match (shared.detail_wanted(), shared.shell.read().all_covered()) {
                    (true, _) => 0,
                    (_, false) => 2_500,
                    (_, true) => 9_500,
                };
                let net = if last_net.elapsed() >= Duration::from_millis(net_every) {
                    let dt = last_net.elapsed().as_secs_f64().max(0.2);
                    last_net = Instant::now();
                    let (mut rx, mut tx) = (0u64, 0u64);
                    if let Some(n) = networks.as_mut() {
                        n.refresh(true);
                        for (_, data) in n.iter() {
                            rx += data.received();
                            tx += data.transmitted();
                        }
                    }
                    Some((rx as f64 / dt, tx as f64 / dt))
                } else {
                    None
                };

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
                let gpu_wanted = shared.view_config().performance.gpu;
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

                let shown = {
                    let mut m = shared.metrics.write();
                    let before = m.on_bar();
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
                    if let Some((rx, tx)) = net {
                        (m.net_rx, m.net_tx) = (rx, tx);
                        push(&mut m.net_history, (rx + tx) as f32);
                    }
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
                    // La primera muestra avisa siempre: hasta ahí la barra no tenía cifras.
                    m.samples == 1 || m.on_bar() != before
                };
                if shown {
                    shared.repaint_bar_once();
                }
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
        assert_eq!(fmt_bytes(1536), "1,5 KB");
        assert_eq!(fmt_bytes(250 * 1024 * 1024 * 1024), "250 GB");
        assert_eq!(fmt_rate(2.0 * 1024.0 * 1024.0), "2,0 MB/s");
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
        assert_eq!(Sampling::Live.left(Duration::from_millis(300)), Some(Duration::from_millis(700)));
        assert_eq!(Sampling::Live.left(secs(5)), Some(Duration::ZERO));
        assert_eq!(Sampling::Paused.left(secs(3600)), None);
        assert_eq!(Sampling::Slow(10).left(secs(4)), Some(secs(6)));
        assert_eq!(Sampling::Spaced(15).left(secs(15)), Some(Duration::ZERO));
        assert_eq!(Sampling::Live.stretch(), 1);
        assert!(Sampling::Slow(10).stretch() > 1);
    }

    #[test]
    fn the_bar_only_changes_when_its_figures_do() {
        let m = Metrics { cpu: 12.1, mem_used: 500, mem_total: 1000, ..Default::default() };
        assert_eq!(m.on_bar(), Metrics { cpu: 12.4, mem_used: 501, ..m.clone() }.on_bar());
        assert_ne!(m.on_bar(), Metrics { cpu: 13.0, ..m.clone() }.on_bar());
        assert_ne!(m.on_bar(), Metrics { sampling: Sampling::Paused, ..m.clone() }.on_bar());
    }

    #[test]
    fn low_end_is_only_offered_to_modest_machines() {
        const GB: u64 = 1 << 30;
        assert_eq!(modest(6, 16 * GB, false), None);
        assert_eq!(modest(2, 4 * GB - GB / 8, false).as_deref(), Some("dos núcleos, 4 GB de memoria"));
        assert_eq!(modest(4, 8 * GB, true).as_deref(), Some("dibuja sin ayuda de la gráfica"));
        // Sin datos todavía no se dice nada.
        assert_eq!(modest(0, 0, false), None);
    }

    #[test]
    fn disk_fraction_is_safe() {
        let d = DiskInfo { total: 0, free: 0, ..Default::default() };
        assert_eq!(d.used_fraction(), 0.0);
        let d = DiskInfo { total: 100, free: 25, ..Default::default() };
        assert!((d.used_fraction() - 0.75).abs() < 1e-6);
    }
}
