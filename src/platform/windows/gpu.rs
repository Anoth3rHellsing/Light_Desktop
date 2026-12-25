//! Lectura de la GPU con los contadores de rendimiento de Windows (PDH): "GPU Engine" para
//! el uso y "GPU Adapter Memory" para la memoria de vídeo. Existen desde Windows 10 1709 con
//! controladores WDDM 2.x; si faltan, simplemente no hay métrica de GPU.

use super::*;
use crate::system::gpu::{adapter_of, busiest, luid_key, same_adapter, usage_by_adapter, GpuSample};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Performance::*;

/// Una tarjeta gráfica según DXGI: nombre, memoria dedicada y la clave que usan los contadores.
struct Adapter {
    key: String,
    name: String,
    dedicated: u64,
    /// Adaptador de software (el "Basic Render Driver" de Windows): no es una tarjeta.
    software: bool,
}

fn adapters() -> Vec<Adapter> {
    let mut out = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        for index in 0..16 {
            let Ok(adapter) = factory.EnumAdapters1(index) else { break };
            let Ok(desc) = adapter.GetDesc1() else { continue };
            let len = desc.Description.iter().position(|c| *c == 0).unwrap_or(desc.Description.len());
            out.push(Adapter {
                key: luid_key(desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart),
                name: String::from_utf16_lossy(&desc.Description[..len]).trim().to_string(),
                dedicated: desc.DedicatedVideoMemory as u64,
                software: desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
            });
        }
    }
    out
}

/// La tarjeta a la que está conectado el monitor principal: fabricante y modelo.
pub fn screen_card() -> Option<(u32, u32)> {
    let mut any = None;
    unsafe {
        let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        for adapter in (0..16).map_while(|index| factory.EnumAdapters1(index).ok()) {
            let Ok(desc) = adapter.GetDesc1() else { continue };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            for output in (0..16).map_while(|index| adapter.EnumOutputs(index).ok()) {
                let Ok(screen) = output.GetDesc() else { continue };
                let at = screen.DesktopCoordinates;
                // El principal es el que tiene el origen del escritorio.
                if screen.AttachedToDesktop.as_bool() && (at.left, at.top) == (0, 0) {
                    return Some((desc.VendorId, desc.DeviceId));
                }
                any = any.or(Some((desc.VendorId, desc.DeviceId)));
            }
        }
    }
    any
}

/// No hay más «tarjeta» que la que dibuja con el procesador. Sin ninguna, no se sabe.
pub(super) fn only_software() -> bool {
    let list = adapters();
    !list.is_empty() && list.iter().all(|a| a.software || a.name.starts_with("Microsoft Basic"))
}

/// Espera a que Windows vuelva a tener una tarjeta de verdad. En otro hilo: a un controlador a medio
/// arrancar se le puede preguntar y no contestar nunca.
pub fn wait_graphics(limit: Duration) {
    let (done, wait) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().spawn(move || {
        while !adapters().iter().any(|a| !a.software) {
            std::thread::sleep(Duration::from_millis(250));
        }
        let _ = done.send(());
    });
    let _ = wait.recv_timeout(limit);
}

pub struct GpuProbe {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    memory: Option<PDH_HCOUNTER>,
    /// Buffer reutilizado entre lecturas (PDH devuelve estructuras con punteros a su interior).
    buffer: Vec<u64>,
    adapters: Vec<Adapter>,
    adapters_read: std::time::Instant,
    /// Respaldo si DXGI no reconoce el adaptador: la tarjeta principal según el registro.
    name: String,
    mem_total: u64,
    primed: bool,
}

// Los identificadores de PDH no están atados a un hilo; el sondeo vive entero en el de métricas.
unsafe impl Send for GpuProbe {}

impl GpuProbe {
    pub fn new() -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let mut engines = PDH_HCOUNTER::default();
            if PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut engines) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            let mut memory = PDH_HCOUNTER::default();
            let memory = (PdhAddEnglishCounterW(query, w!("\\GPU Adapter Memory(*)\\Dedicated Usage"), 0, &mut memory) == 0).then_some(memory);
            let (name, mem_total) = main_adapter();
            let mut probe = Self {
                query,
                engines,
                memory,
                buffer: Vec::new(),
                adapters: adapters(),
                adapters_read: std::time::Instant::now(),
                name,
                mem_total,
                primed: false,
            };
            // Los porcentajes salen de comparar dos lecturas: la primera solo prepara.
            probe.primed = PdhCollectQueryData(query) == 0;
            Some(probe)
        }
    }

    /// Valores con formato de todas las instancias de un contador comodín.
    unsafe fn read(&mut self, counter: PDH_HCOUNTER, format: PDH_FMT) -> Vec<(String, PDH_FMT_COUNTERVALUE)> {
        let mut bytes = 0u32;
        let mut count = 0u32;
        let status = PdhGetFormattedCounterArrayW(counter, format, &mut bytes, &mut count, None);
        if status != PDH_MORE_DATA || bytes == 0 {
            return Vec::new();
        }
        // Algo de holgura: entre las dos llamadas pueden aparecer procesos nuevos.
        bytes += 4096;
        self.buffer.resize((bytes as usize).div_ceil(8), 0);
        let items = self.buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(counter, format, &mut bytes, &mut count, Some(items)) != 0 {
            return Vec::new();
        }
        (0..count as usize)
            .filter_map(|i| {
                let item = &*items.add(i);
                let valid = item.FmtValue.CStatus == PDH_CSTATUS_VALID_DATA || item.FmtValue.CStatus == PDH_CSTATUS_NEW_DATA;
                if !valid || item.szName.is_null() {
                    return None;
                }
                Some((item.szName.to_string().ok()?, item.FmtValue))
            })
            .collect()
    }

    pub fn sample(&mut self) -> Option<GpuSample> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            if !self.primed {
                self.primed = true;
                return None;
            }
            let engines = self.read(self.engines, PDH_FMT_DOUBLE);
            let usage = usage_by_adapter(engines.iter().map(|(name, value)| (name.as_str(), value.Anonymous.doubleValue)));
            let memory: HashMap<String, u64> = match self.memory {
                Some(counter) => self
                    .read(counter, PDH_FMT_LARGE)
                    .iter()
                    .filter_map(|(name, value)| Some((adapter_of(name)?.to_string(), value.Anonymous.largeValue.max(0) as u64)))
                    .collect(),
                None => HashMap::new(),
            };
            // Con una tarjeta de verdad presente, los adaptadores de software no cuentan.
            let hardware = self.adapters.iter().any(|a| !a.software);
            let skip = |adapter: &str| hardware && self.adapters.iter().any(|a| a.software && same_adapter(adapter, &a.key));
            let (adapter, value) = busiest(&usage, &memory, skip)?;
            let mut known = self.adapters.iter().find(|a| same_adapter(&adapter, &a.key));
            // Tarjeta que no estaba al empezar (externa, cambio de controlador): se vuelve a mirar.
            if known.is_none() && self.adapters_read.elapsed() > std::time::Duration::from_secs(30) {
                self.adapters = adapters();
                self.adapters_read = std::time::Instant::now();
                known = self.adapters.iter().find(|a| same_adapter(&adapter, &a.key));
            }
            let (name, mem_total) = match known {
                Some(a) => (a.name.clone(), a.dedicated),
                None => (self.name.clone(), self.mem_total),
            };
            Some(GpuSample { usage: value, mem_used: memory.get(&adapter).copied().unwrap_or(0), mem_total, name })
        }
    }
}

impl Drop for GpuProbe {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

/// Nombre y memoria dedicada de la tarjeta principal (la de más memoria), según el registro.
fn main_adapter() -> (String, u64) {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;
    const CLASS: &str = "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let mut best = (String::new(), 0u64);
    let Ok(class) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(CLASS) else { return best };
    for index in 0..16 {
        let Ok(key) = class.open_subkey(format!("{index:04}")) else { continue };
        let name: String = key.get_value("DriverDesc").unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        // Los controladores modernos guardan el tamaño en 64 bits; los antiguos, en 32 (y satura en 4 GB).
        let memory = key
            .get_value::<u64, _>("HardwareInformation.qwMemorySize")
            .or_else(|_| key.get_value::<u32, _>("HardwareInformation.MemorySize").map(u64::from))
            .unwrap_or(0);
        if best.0.is_empty() || memory > best.1 {
            best = (name, memory);
        }
    }
    best
}

/// Solo para pruebas (ver `crash::rehearse`): Windows da la gráfica por perdida para este proceso,
/// como al reiniciarse el controlador.
pub fn remove_graphics(device: &eframe::wgpu::Device) -> bool {
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct3D12::ID3D12Device5;
    unsafe {
        let device = device.as_hal::<eframe::wgpu::hal::api::Dx12>().and_then(|device| device.raw_device().cast::<ID3D12Device5>().ok());
        device.map(|device| device.RemoveDevice()).is_some()
    }
}
