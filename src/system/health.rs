//! Salud del dispositivo: una nota de 0 a 100 con las comprobaciones que la explican.

use super::{fmt_bytes, fmt_duration, Metrics};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Ok,
    Warn,
    Bad,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub label: String,
    pub detail: String,
    pub level: Level,
}

/// Estado físico de un disco según Windows (Get-PhysicalDisk).
#[derive(Clone, Debug, Default)]
pub struct PhysicalDisk {
    pub name: String,
    pub media: String,
    /// "Healthy", "Warning", "Unhealthy"…
    pub health: String,
    pub size: u64,
}

/// Datos que requieren consultar al sistema (lento): se refrescan cada pocas horas.
#[derive(Clone, Debug, Default)]
pub struct Probe {
    pub done: bool,
    pub physical_disks: Vec<PhysicalDisk>,
    /// Desgaste de la batería: 0.0 = como nueva, 1.0 = sin capacidad.
    pub battery_wear: Option<f32>,
    pub pending_reboot: bool,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub score: u8,
    pub checks: Vec<Check>,
}

impl Default for Report {
    fn default() -> Self {
        Self { score: 100, checks: Vec::new() }
    }
}

impl Report {
    pub fn verdict(&self) -> &'static str {
        match self.score {
            90..=100 => "Excelente",
            75..=89 => "Bien",
            50..=74 => "Atención",
            _ => "Crítico",
        }
    }

    pub fn level(&self) -> Level {
        match self.score {
            75..=100 => Level::Ok,
            50..=74 => Level::Warn,
            _ => Level::Bad,
        }
    }
}

/// Qué significa la parte libre de un disco. Un solo criterio para toda la interfaz.
pub fn disk_level(free: f32) -> Level {
    if free < 0.05 {
        Level::Bad
    } else if free < 0.12 {
        Level::Warn
    } else {
        Level::Ok
    }
}

/// ¿Cuenta este disco para la salud? Un USB o una partición pequeña llenos no son un problema, y
/// tampoco se pintan como si lo fueran.
pub fn counts(disk: &crate::system::DiskInfo) -> bool {
    !disk.removable && disk.total > 8 * 1024 * 1024 * 1024
}

/// Qué significa la parte ocupada de la memoria. El mismo criterio para los medidores de carga.
pub fn load_level(used: f32) -> Level {
    if used > 0.93 {
        Level::Bad
    } else if used > 0.85 {
        Level::Warn
    } else {
        Level::Ok
    }
}

pub fn evaluate(m: &Metrics, probe: &Probe) -> Report {
    let mut score: i32 = 100;
    let mut checks = Vec::new();
    let mut add = |label: &str, detail: String, level: Level, penalty: i32, score: &mut i32| {
        *score -= penalty;
        checks.push(Check { label: label.to_string(), detail, level });
    };

    // Discos físicos (SMART resumido por Windows).
    if probe.physical_disks.is_empty() {
        let detail = if probe.done { "Windows no informa del estado" } else { "Comprobando…" };
        add("Discos", detail.to_string(), Level::Unknown, 0, &mut score);
    }
    for disk in &probe.physical_disks {
        let label = if disk.name.is_empty() { "Disco".to_string() } else { format!("Disco {}", disk.name) };
        let size = if disk.size > 0 { format!(" · {}", fmt_bytes(disk.size)) } else { String::new() };
        let media = if disk.media.is_empty() || disk.media == "Unspecified" { String::new() } else { format!(" · {}", disk.media) };
        match disk.health.to_lowercase().as_str() {
            "healthy" | "ok" | "0" => add(&label, format!("Sano{media}{size}"), Level::Ok, 0, &mut score),
            "warning" | "1" => add(&label, format!("Con avisos{media}{size}: haz copia de seguridad"), Level::Warn, 25, &mut score),
            "unhealthy" | "2" => add(&label, format!("En mal estado{media}{size}: sustitúyelo"), Level::Bad, 45, &mut score),
            _ => add(&label, format!("Estado desconocido{media}{size}"), Level::Unknown, 0, &mut score),
        }
    }

    // Espacio libre en unidades fijas.
    for disk in m.disks.iter().filter(|d| counts(d)) {
        let free = 1.0 - disk.used_fraction();
        let mount = disk.mount.trim_end_matches(['\\', '/']);
        let label = format!("Espacio en {}", if mount.is_empty() { "/" } else { mount });
        let detail = format!("{} libres de {}", fmt_bytes(disk.free), fmt_bytes(disk.total));
        let level = disk_level(free);
        let cost = match level {
            Level::Bad => 25,
            Level::Warn => 12,
            _ => 0,
        };
        add(&label, detail, level, cost, &mut score);
    }

    // Memoria: media reciente, no un pico puntual.
    if m.mem_total > 0 {
        let recent: Vec<f32> = m.mem_history.iter().rev().take(30).copied().collect();
        let avg = if recent.is_empty() { m.mem_fraction() } else { recent.iter().sum::<f32>() / recent.len() as f32 };
        let detail = format!("{} de {} en uso", fmt_bytes(m.mem_used), fmt_bytes(m.mem_total));
        let level = load_level(avg);
        let cost = match level {
            Level::Bad => 15,
            Level::Warn => 7,
            _ => 0,
        };
        add("Memoria", detail, level, cost, &mut score);
    }

    // Temperatura (solo si el equipo la expone).
    if let Some(t) = m.max_temp {
        let detail = format!("{t:.0} °C máx.");
        if t >= 95.0 {
            add("Temperatura", detail, Level::Bad, 15, &mut score);
        } else if t >= 85.0 {
            add("Temperatura", detail, Level::Warn, 7, &mut score);
        } else {
            add("Temperatura", detail, Level::Ok, 0, &mut score);
        }
    }

    // Batería.
    if let Some(wear) = probe.battery_wear {
        let capacity = ((1.0 - wear) * 100.0).round().clamp(0.0, 100.0);
        let detail = format!("{capacity:.0} % de su capacidad original");
        if wear > 0.40 {
            add("Batería", detail, Level::Bad, 18, &mut score);
        } else if wear > 0.20 {
            add("Batería", detail, Level::Warn, 8, &mut score);
        } else {
            add("Batería", detail, Level::Ok, 0, &mut score);
        }
    }

    // Reinicios.
    if probe.pending_reboot {
        add("Actualizaciones", "Hay un reinicio pendiente".to_string(), Level::Warn, 5, &mut score);
    }
    if m.uptime_secs > 0 {
        let detail = format!("Encendido desde hace {}", fmt_duration(m.uptime_secs));
        if m.uptime_secs > 14 * 86_400 {
            add("Tiempo encendido", format!("{detail}: conviene reiniciar"), Level::Warn, 5, &mut score);
        } else {
            add("Tiempo encendido", detail, Level::Ok, 0, &mut score);
        }
    }

    Report { score: score.clamp(0, 100) as u8, checks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::DiskInfo;

    const GB: u64 = 1024 * 1024 * 1024;

    fn metrics() -> Metrics {
        Metrics {
            mem_total: 16 * GB,
            mem_used: 6 * GB,
            uptime_secs: 3600,
            disks: vec![DiskInfo { mount: "C:\\".into(), total: 500 * GB, free: 200 * GB, ..Default::default() }],
            ..Default::default()
        }
    }

    #[test]
    fn healthy_machine_scores_full() {
        let probe = Probe {
            done: true,
            physical_disks: vec![PhysicalDisk { name: "NVMe".into(), media: "SSD".into(), health: "Healthy".into(), size: 500 * GB }],
            battery_wear: Some(0.05),
            pending_reboot: false,
        };
        let report = evaluate(&metrics(), &probe);
        assert_eq!(report.score, 100);
        assert_eq!(report.verdict(), "Excelente");
        assert!(report.checks.iter().all(|c| c.level == Level::Ok));
    }

    #[test]
    fn failing_disk_and_low_space_drop_the_score() {
        let mut m = metrics();
        m.disks[0].free = 10 * GB; // 2 % libre
        let probe = Probe {
            done: true,
            physical_disks: vec![PhysicalDisk { name: "HDD".into(), media: "HDD".into(), health: "Unhealthy".into(), size: 500 * GB }],
            battery_wear: None,
            pending_reboot: true,
        };
        let report = evaluate(&m, &probe);
        assert_eq!(report.score, 100 - 45 - 25 - 5);
        assert_eq!(report.level(), Level::Bad);
    }

    #[test]
    fn unknown_probe_does_not_penalize() {
        let report = evaluate(&metrics(), &Probe::default());
        assert_eq!(report.score, 100);
        assert!(report.checks.iter().any(|c| c.level == Level::Unknown));
    }

    #[test]
    fn removable_and_tiny_volumes_are_ignored() {
        let mut m = metrics();
        m.disks.push(DiskInfo { mount: "E:\\".into(), total: 64 * GB, free: 0, removable: true, ..Default::default() });
        m.disks.push(DiskInfo { mount: "Z:\\".into(), total: GB, free: 0, ..Default::default() });
        let report = evaluate(&m, &Probe { done: true, ..Default::default() });
        assert_eq!(report.score, 100);
    }

    #[test]
    fn score_never_underflows() {
        let mut m = metrics();
        m.disks[0].free = 0;
        m.mem_used = m.mem_total;
        m.max_temp = Some(101.0);
        m.uptime_secs = 40 * 86_400;
        let probe = Probe {
            done: true,
            physical_disks: vec![
                PhysicalDisk { health: "Unhealthy".into(), ..Default::default() },
                PhysicalDisk { health: "Unhealthy".into(), ..Default::default() },
            ],
            battery_wear: Some(0.9),
            pending_reboot: true,
        };
        assert_eq!(evaluate(&m, &probe).score, 0);
    }
}

/// Interpreta el JSON que devuelve la consulta de PowerShell (ver `platform::health_probe`).
pub fn parse_probe_json(text: &str) -> Probe {
    let mut probe = Probe { done: true, ..Default::default() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text.trim()) else { return probe };

    let as_text = |v: &serde_json::Value| match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let as_u64 = |v: &serde_json::Value| match v {
        serde_json::Value::Number(n) => n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64)).unwrap_or(0),
        serde_json::Value::String(s) => s.trim().parse().unwrap_or(0),
        _ => 0,
    };

    // ConvertTo-Json devuelve un objeto suelto cuando solo hay un disco.
    let disks: Vec<&serde_json::Value> = match v.get("disks") {
        Some(serde_json::Value::Array(list)) => list.iter().collect(),
        Some(obj @ serde_json::Value::Object(_)) => vec![obj],
        _ => Vec::new(),
    };
    for d in disks {
        let media = match as_text(d.get("MediaType").unwrap_or(&serde_json::Value::Null)).as_str() {
            "3" => "HDD".to_string(),
            "4" => "SSD".to_string(),
            "5" => "SCM".to_string(),
            "0" => String::new(),
            other => other.to_string(),
        };
        let health = match as_text(d.get("HealthStatus").unwrap_or(&serde_json::Value::Null)).as_str() {
            "0" => "Healthy".to_string(),
            "1" => "Warning".to_string(),
            "2" => "Unhealthy".to_string(),
            other => other.to_string(),
        };
        probe.physical_disks.push(PhysicalDisk {
            name: as_text(d.get("FriendlyName").unwrap_or(&serde_json::Value::Null)).trim().to_string(),
            media,
            health,
            size: as_u64(d.get("Size").unwrap_or(&serde_json::Value::Null)),
        });
    }

    let full = as_u64(v.get("full").unwrap_or(&serde_json::Value::Null));
    let design = as_u64(v.get("design").unwrap_or(&serde_json::Value::Null));
    if full > 0 && design > 0 {
        probe.battery_wear = Some((1.0 - full as f32 / design as f32).clamp(0.0, 1.0));
    }
    probe
}

#[cfg(test)]
mod probe_tests {
    use super::*;

    #[test]
    fn parses_disk_list_and_battery() {
        let json = r#"{"disks":[{"FriendlyName":"Samsung SSD 980 PRO 1TB ","MediaType":"SSD","HealthStatus":"Healthy","Size":1000204886016},
            {"FriendlyName":"WDC","MediaType":3,"HealthStatus":1,"Size":"2000398934016"}],"full":40000,"design":50000}"#;
        let p = parse_probe_json(json);
        assert!(p.done);
        assert_eq!(p.physical_disks.len(), 2);
        assert_eq!(p.physical_disks[0].name, "Samsung SSD 980 PRO 1TB");
        assert_eq!(p.physical_disks[1].media, "HDD");
        assert_eq!(p.physical_disks[1].health, "Warning");
        assert_eq!(p.physical_disks[1].size, 2000398934016);
        assert!((p.battery_wear.unwrap() - 0.2).abs() < 1e-6);
    }

    #[test]
    fn single_disk_object_and_missing_battery() {
        let p = parse_probe_json(r#"{"disks":{"FriendlyName":"NVMe","MediaType":4,"HealthStatus":0,"Size":1},"full":null,"design":null}"#);
        assert_eq!(p.physical_disks.len(), 1);
        assert_eq!(p.physical_disks[0].media, "SSD");
        assert_eq!(p.physical_disks[0].health, "Healthy");
        assert!(p.battery_wear.is_none());
    }

    #[test]
    fn garbage_is_tolerated() {
        let p = parse_probe_json("Get-PhysicalDisk : no se reconoce");
        assert!(p.done);
        assert!(p.physical_disks.is_empty());
    }
}
