//! Uso de la GPU. Windows lo publica en contadores de rendimiento con una instancia por
//! proceso y motor ("pid_1234_luid_0x0_0xD3B1_phys_0_eng_0_engtype_3D"); aquí se agregan
//! como hace el Administrador de tareas. Solo texto y números: se puede probar en cualquier sitio.

use std::collections::HashMap;

/// Una lectura de la tarjeta gráfica más ocupada.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuSample {
    /// 0..100.
    pub usage: f32,
    /// Memoria de vídeo dedicada en uso (bytes); 0 si no se conoce.
    pub mem_used: u64,
    /// Memoria de vídeo dedicada total (bytes); 0 si no se conoce.
    pub mem_total: u64,
    pub name: String,
}

impl GpuSample {
    pub fn mem_fraction(&self) -> Option<f32> {
        (self.mem_total > 0).then(|| (self.mem_used as f64 / self.mem_total as f64).clamp(0.0, 1.0) as f32)
    }
}

/// Texto que sigue a `key` hasta el siguiente campo conocido (o el final).
fn field<'a>(instance: &'a str, key: &str, next: &[&str]) -> Option<&'a str> {
    let start = instance.find(key)? + key.len();
    let rest = &instance[start..];
    let end = next.iter().filter_map(|n| rest.find(n)).min().unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Adaptador ("luid_…_phys_N") de una instancia de "GPU Engine" o de "GPU Adapter Memory".
pub fn adapter_of(instance: &str) -> Option<&str> {
    let start = instance.find("luid_")?;
    let rest = &instance[start..];
    let end = rest.find("_eng_").unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Motor (3D, copia, decodificación de vídeo…) dentro de su adaptador.
fn engine_of(instance: &str) -> Option<&str> {
    field(instance, "_eng_", &["_engtype_"])
}

/// Uso de cada adaptador: se suman los procesos de cada motor y cuenta el motor más cargado.
pub fn usage_by_adapter<'a>(engines: impl IntoIterator<Item = (&'a str, f64)>) -> HashMap<String, f32> {
    let mut per_engine: HashMap<(String, String), f64> = HashMap::new();
    for (instance, value) in engines {
        if !value.is_finite() || value <= 0.0 {
            continue;
        }
        let (Some(adapter), Some(engine)) = (adapter_of(instance), engine_of(instance)) else { continue };
        *per_engine.entry((adapter.to_string(), engine.to_string())).or_insert(0.0) += value;
    }
    let mut per_adapter: HashMap<String, f32> = HashMap::new();
    for ((adapter, _), value) in per_engine {
        let slot = per_adapter.entry(adapter).or_insert(0.0);
        *slot = slot.max(value.min(100.0) as f32);
    }
    per_adapter
}

/// RAM que gastan los procesos a través de cada gráfica (la «memoria de GPU compartida» de Windows).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuUse {
    /// Proceso, gráfica y bytes.
    pub by_process: Vec<(u32, String, u64)>,
    pub by_card: HashMap<String, u64>,
}

/// Lee las instancias de "GPU Process Memory" ("pid_1234_luid_…_phys_0") y de "GPU Adapter Memory".
pub fn shared_use<'a>(processes: impl IntoIterator<Item = (&'a str, u64)>, cards: impl IntoIterator<Item = (&'a str, u64)>) -> GpuUse {
    let by_process = processes.into_iter().filter(|(_, bytes)| *bytes > 0);
    GpuUse {
        by_process: by_process.filter_map(|(name, bytes)| Some((field(name, "pid_", &["_luid_"])?.parse().ok()?, adapter_of(name)?.to_string(), bytes))).collect(),
        by_card: cards.into_iter().filter_map(|(name, bytes)| Some((adapter_of(name)?.to_string(), bytes))).collect(),
    }
}

/// Una tarjeta gráfica del equipo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    /// Como la nombran los contadores, sin el "_phys_N" del final.
    pub key: String,
    pub name: String,
    /// Memoria suya. Las integradas tienen poca o ninguna: usan la del equipo.
    pub own_memory: u64,
    /// Lleva la pantalla principal.
    pub main_screen: bool,
}

/// Clave con la que los contadores nombran a un adaptador, a partir de su identificador (LUID).
pub fn luid_key(high: u32, low: u32) -> String {
    format!("luid_0x{high:08x}_0x{low:08x}")
}

/// ¿La instancia `adapter` ("luid_…_phys_N") pertenece al adaptador de clave `key`?
pub fn same_adapter(adapter: &str, key: &str) -> bool {
    adapter.len() >= key.len() && adapter[..key.len()].eq_ignore_ascii_case(key)
}

/// El adaptador que más trabaja y su uso. Con empate gana el de más memoria dedicada en uso.
/// `skip` descarta adaptadores (los de software, cuando hay una tarjeta de verdad).
pub fn busiest(usage: &HashMap<String, f32>, memory: &HashMap<String, u64>, skip: impl Fn(&str) -> bool) -> Option<(String, f32)> {
    let mut adapters: Vec<&String> = usage.keys().chain(memory.keys()).filter(|a| !skip(a)).collect();
    adapters.sort();
    adapters.dedup();
    adapters
        .into_iter()
        .map(|a| (a, usage.get(a).copied().unwrap_or(0.0), memory.get(a).copied().unwrap_or(0)))
        .max_by(|a, b| a.1.total_cmp(&b.1).then(a.2.cmp(&b.2)))
        .map(|(adapter, value, _)| (adapter.clone(), value))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DGPU: &str = "luid_0x00000000_0x0000D3B1_phys_0";
    const IGPU: &str = "luid_0x00000000_0x0000A001_phys_0";

    #[test]
    fn parses_instance_names() {
        let name = "pid_1234_luid_0x00000000_0x0000D3B1_phys_0_eng_3_engtype_VideoDecode";
        assert_eq!(adapter_of(name), Some(DGPU));
        assert_eq!(engine_of(name), Some("3"));
        assert_eq!(adapter_of(DGPU), Some(DGPU));
        assert_eq!(adapter_of("_Total"), None);
    }

    #[test]
    fn sums_processes_and_takes_the_busiest_engine() {
        let engines = [
            // Dos procesos en el motor 3D de la dedicada: 30 + 25 = 55.
            (format!("pid_10_{DGPU}_eng_0_engtype_3D"), 30.0),
            (format!("pid_20_{DGPU}_eng_0_engtype_3D"), 25.0),
            // La decodificación de vídeo va aparte y es menor.
            (format!("pid_20_{DGPU}_eng_3_engtype_VideoDecode"), 12.0),
            (format!("pid_30_{IGPU}_eng_0_engtype_3D"), 4.0),
            (format!("pid_30_{IGPU}_eng_1_engtype_Copy"), f64::NAN),
            ("basura".to_string(), 80.0),
        ];
        let usage = usage_by_adapter(engines.iter().map(|(n, v)| (n.as_str(), *v)));
        assert_eq!(usage.len(), 2);
        assert!((usage[DGPU] - 55.0).abs() < 1e-3);
        assert!((usage[IGPU] - 4.0).abs() < 1e-3);

        let memory = HashMap::from([(DGPU.to_string(), 3_000_000_000u64), (IGPU.to_string(), 200_000_000)]);
        assert_eq!(busiest(&usage, &memory, |_| false), Some((DGPU.to_string(), 55.0)));
        // Descartando la dedicada (p. ej. un adaptador de software) queda la otra.
        assert_eq!(busiest(&usage, &memory, |a| a == DGPU), Some((IGPU.to_string(), 4.0)));
        // La clave que sale del identificador del adaptador casa con el nombre del contador.
        assert_eq!(luid_key(0, 0xD3B1), "luid_0x00000000_0x0000d3b1");
        assert!(same_adapter(DGPU, &luid_key(0, 0xD3B1)));
        assert!(!same_adapter(IGPU, &luid_key(0, 0xD3B1)));
        assert!(!same_adapter("luid_0x0", &luid_key(0, 0xD3B1)));
    }

    #[test]
    fn idle_machine_still_reports_the_main_adapter() {
        // Nada trabajando: se elige la tarjeta con más memoria dedicada ocupada.
        let memory = HashMap::from([(DGPU.to_string(), 900_000_000u64), (IGPU.to_string(), 100_000_000)]);
        assert_eq!(busiest(&HashMap::new(), &memory, |_| false), Some((DGPU.to_string(), 0.0)));
        assert_eq!(busiest(&HashMap::new(), &HashMap::new(), |_| false), None);
        // Un motor saturado por varios procesos no pasa de 100.
        let usage = usage_by_adapter([("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 80.0), ("pid_2_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 70.0)]);
        assert_eq!(usage["luid_0x0_0x1_phys_0"], 100.0);
    }

    #[test]
    fn shared_memory_is_told_by_process_and_card() {
        let (first, second) = (format!("pid_1234_{IGPU}"), format!("pid_8_{DGPU}"));
        let read = shared_use([(first.as_str(), 900), (second.as_str(), 0), ("pid_x_luid_0x0_0x1_phys_0", 5), ("_Total", 7)], [(IGPU, 1000), ("raro", 1)]);
        assert_eq!(read.by_process, [(1234, IGPU.to_string(), 900)]);
        assert_eq!(read.by_card, HashMap::from([(IGPU.to_string(), 1000)]));
    }

    #[test]
    fn memory_fraction() {
        let sample = GpuSample { usage: 10.0, mem_used: 2, mem_total: 8, name: String::new() };
        assert_eq!(sample.mem_fraction(), Some(0.25));
        assert_eq!(GpuSample::default().mem_fraction(), None);
    }
}
