//! Lo que enseña y cambia el panel rápido, y su ventana. Todo lo que lee va en el hilo del panel
//! (`ui::quick_panel`), que solo existe mientras está abierto.

use super::index::call;
use super::*;
use crate::platform::{Bluetooth, PanelFocus, DESKTOP_TITLE, PANEL_TITLE};
use windows::core::{s, PCSTR};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::Networking::NetworkListManager::{INetworkListManager, NetworkListManager, NLM_ENUM_NETWORK_CONNECTED};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Variant::VARIANT;

/// Deja COM listo para cualquier hilo que no lo inicie por su cuenta, y para siempre: iniciarlo y
/// cerrarlo en cada apertura dejaría colgando lo que Windows guarda entre una y otra.
fn com_ready() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let _ = CoIncrementMTAUsage();
    });
}

// ---------------------------------------------------------------------------
// Sonido, red y batería
// ---------------------------------------------------------------------------

/// Nombre del dispositivo por el que suena el equipo: «Altavoces (Realtek Audio)».
pub fn output_name() -> Option<String> {
    com_ready();
    let friendly_name = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        let name = device.OpenPropertyStore(STGM_READ).ok()?.GetValue(&friendly_name).ok()?.to_string();
        (!name.is_empty()).then_some(name)
    }
}

/// Nombre de la red conectada; si hay varias, el de la que sale a internet.
pub fn network_name() -> Option<String> {
    com_ready();
    unsafe {
        let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
        let networks = manager.GetNetworks(NLM_ENUM_NETWORK_CONNECTED).ok()?;
        let mut first = None;
        loop {
            let (mut one, mut count) = ([None], 0);
            if networks.Next(&mut one, Some(&mut count)).is_err() || count == 0 {
                return first;
            }
            let Some(network) = one[0].take() else { return first };
            let Ok(name) = network.GetName().map(|name| name.to_string()) else { continue };
            if network.IsConnectedToInternet().is_ok_and(|yes| yes.as_bool()) {
                return Some(name);
            }
            first.get_or_insert(name);
        }
    }
}

/// Segundos de batería que quedan. Windows no lo sabe enchufado ni en los primeros minutos.
pub fn battery_left() -> Option<u32> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status).ok()? };
    (status.BatteryLifeTime != u32::MAX).then_some(status.BatteryLifeTime)
}

// ---------------------------------------------------------------------------
// Brillo
// ---------------------------------------------------------------------------

/// Quien manda en el brillo de una pantalla.
pub enum Backlight {
    /// El panel de un portátil, por WMI.
    Laptop(IDispatch),
    /// Un monitor que obedece por el cable (DDC/CI): cada orden tarda décimas de segundo.
    Wired { api: Wired, monitors: Vec<PhysicalMonitor>, handle: HANDLE, min: u32, max: u32 },
}

/// Como lo declara Windows, sin huecos entre los campos.
#[repr(C, packed(1))]
#[derive(Clone, Copy)]
pub struct PhysicalMonitor {
    handle: HANDLE,
    description: [u16; 128],
}

/// Las funciones de `dxva2.dll`. Se cargan al usarlas: enlazadas, un Windows sin esa biblioteca no
/// podría ni arrancar LightDesktop.
#[derive(Clone, Copy)]
pub struct Wired {
    count: unsafe extern "system" fn(HMONITOR, *mut u32) -> BOOL,
    list: unsafe extern "system" fn(HMONITOR, u32, *mut PhysicalMonitor) -> BOOL,
    free: unsafe extern "system" fn(u32, *const PhysicalMonitor) -> BOOL,
    get: unsafe extern "system" fn(HANDLE, *mut u32, *mut u32, *mut u32) -> i32,
    set: unsafe extern "system" fn(HANDLE, u32) -> i32,
}

impl Wired {
    unsafe fn load() -> Option<Wired> {
        let library = LoadLibraryW(w!("dxva2.dll")).ok()?;
        let find = |name: PCSTR| GetProcAddress(library, name);
        Some(Wired {
            count: std::mem::transmute(find(s!("GetNumberOfPhysicalMonitorsFromHMONITOR"))?),
            list: std::mem::transmute(find(s!("GetPhysicalMonitorsFromHMONITOR"))?),
            free: std::mem::transmute(find(s!("DestroyPhysicalMonitors"))?),
            get: std::mem::transmute(find(s!("GetMonitorBrightness"))?),
            set: std::mem::transmute(find(s!("SetMonitorBrightness"))?),
        })
    }
}

impl Backlight {
    /// El de un monitor, con su nivel de 0 a 1. `None` si no se deja cambiar.
    pub fn open(monitor: usize) -> Option<(Backlight, f32)> {
        com_ready();
        let handles = unsafe { monitors_with_handles() };
        let handle = handles.get(monitor)?.0;
        // Con una sola pantalla lo normal es un portátil, que contesta al momento. Con varias hay que
        // preguntar antes a la del panel, para no cambiar el brillo de otra.
        if handles.len() == 1 {
            Self::laptop().or_else(|| Self::wired(handle))
        } else {
            Self::wired(handle).or_else(Self::laptop)
        }
    }

    fn laptop() -> Option<(Backlight, f32)> {
        let service = unsafe { wmi() }.ok()?;
        let level = unsafe { wmi_level(&service) }.ok()?;
        Some((Backlight::Laptop(service), level))
    }

    fn wired(handle: HMONITOR) -> Option<(Backlight, f32)> {
        unsafe {
            let api = Wired::load()?;
            let mut count = 0;
            if !(api.count)(handle, &mut count).as_bool() || count == 0 {
                return None;
            }
            let mut monitors = vec![PhysicalMonitor { handle: HANDLE::default(), description: [0; 128] }; count as usize];
            if !(api.list)(handle, count, monitors.as_mut_ptr()).as_bool() {
                return None;
            }
            // Desde aquí, al soltarlo se devuelven los monitores.
            let mut found = Backlight::Wired { api, handle: monitors[0].handle, monitors, min: 0, max: 0 };
            let Backlight::Wired { api, handle, min, max, .. } = &mut found else { return None };
            let mut now = 0;
            // Por el cable se pierde alguna respuesta de vez en cuando.
            let answered = (0..2).any(|_| (api.get)(*handle, min, &mut now, max) != 0);
            if !answered || *max <= *min {
                return None;
            }
            let level = now.saturating_sub(*min) as f32 / (*max - *min) as f32;
            Some((found, level.clamp(0.0, 1.0)))
        }
    }

    /// Vuelve a leerlo si es barato: las teclas del portátil también lo cambian.
    pub fn level(&self) -> Option<f32> {
        match self {
            Backlight::Laptop(service) => unsafe { wmi_level(service) }.ok(),
            Backlight::Wired { .. } => None,
        }
    }

    pub fn set(&self, level: f32) -> bool {
        let level = level.clamp(0.0, 1.0);
        unsafe {
            match self {
                Backlight::Laptop(service) => wmi_item(service, "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active = TRUE")
                    .and_then(|methods| call(&methods, "WmiSetBrightness", DISPATCH_METHOD, vec![VARIANT::from(0i32), VARIANT::from((level * 100.0).round() as i32)]))
                    .is_ok(),
                Backlight::Wired { api, handle, min, max, .. } => (api.set)(*handle, min + ((max - min) as f32 * level).round() as u32) != 0,
            }
        }
    }
}

impl Drop for Backlight {
    fn drop(&mut self) {
        if let Backlight::Wired { api, monitors, .. } = self {
            unsafe {
                let _ = (api.free)(monitors.len() as u32, monitors.as_ptr());
            }
        }
    }
}

unsafe fn wmi() -> windows::core::Result<IDispatch> {
    let id = CLSIDFromProgID(w!("WbemScripting.SWbemLocator"))?;
    let locator: IDispatch = CoCreateInstance(&id, None, CLSCTX_INPROC_SERVER)?;
    IDispatch::try_from(&call(&locator, "ConnectServer", DISPATCH_METHOD, vec![VARIANT::from("."), VARIANT::from("root\\wmi")])?)
}

/// La primera respuesta a una consulta; un error si no hay ninguna.
unsafe fn wmi_item(service: &IDispatch, query: &str) -> windows::core::Result<IDispatch> {
    let found = IDispatch::try_from(&call(service, "ExecQuery", DISPATCH_METHOD, vec![VARIANT::from(query)])?)?;
    IDispatch::try_from(&call(&found, "ItemIndex", DISPATCH_METHOD, vec![VARIANT::from(0i32)])?)
}

unsafe fn wmi_level(service: &IDispatch) -> windows::core::Result<f32> {
    let panel = wmi_item(service, "SELECT * FROM WmiMonitorBrightness WHERE Active = TRUE")?;
    let percent = i32::try_from(&call(&panel, "CurrentBrightness", DISPATCH_PROPERTYGET, vec![])?)?;
    Ok((percent as f32 / 100.0).clamp(0.0, 1.0))
}

// ---------------------------------------------------------------------------
// Bluetooth
// ---------------------------------------------------------------------------

/// Espera a una petición de WinRT, con un tope: sin Explorer hay alguna que no contesta nunca.
macro_rules! answer {
    ($request:expr) => {
        $request.ok().and_then(|request| {
            let started = Instant::now();
            // 0: todavía en ello.
            while request.Status().ok()?.0 == 0 {
                if started.elapsed() > Duration::from_secs(3) {
                    let _ = request.Cancel();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            request.GetResults().ok()
        })
    };
}

fn bluetooth_radio() -> Option<Radio> {
    com_ready();
    answer!(Radio::GetRadiosAsync())?.into_iter().find(|radio| radio.Kind() == Ok(RadioKind::Bluetooth))
}

/// `None` si el equipo no tiene Bluetooth.
pub fn bluetooth() -> Option<Bluetooth> {
    let on = bluetooth_radio()?.State() == Ok(RadioState::On);
    let mut devices: Vec<String> = Vec::new();
    if on {
        // Los de siempre (auriculares) y los de bajo consumo (ratones, relojes) van en listas aparte.
        let connected = BluetoothConnectionStatus::Connected;
        for filter in [BluetoothDevice::GetDeviceSelectorFromConnectionStatus(connected), BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(connected)] {
            let Some(found) = filter.ok().and_then(|filter| answer!(DeviceInformation::FindAllAsyncAqsFilter(&filter))) else { continue };
            for name in found.into_iter().filter_map(|device| device.Name().ok()).map(|name| name.to_string()) {
                if !name.is_empty() && !devices.contains(&name) {
                    devices.push(name);
                }
            }
        }
    }
    Some(Bluetooth { on, devices })
}

/// Enciende o apaga el Bluetooth. `false` si Windows no lo permite.
pub fn set_bluetooth(on: bool) -> bool {
    let Some(radio) = bluetooth_radio() else { return false };
    let _ = answer!(Radio::RequestAccessAsync());
    answer!(radio.SetStateAsync(if on { RadioState::On } else { RadioState::Off })) == Some(RadioAccessStatus::Allowed)
}

pub fn open_bluetooth_settings() -> bool {
    open_settings("ms-settings:bluetooth")
}

// ---------------------------------------------------------------------------
// Su ventana
// ---------------------------------------------------------------------------

/// La ventana que está delante, para devolverle el foco al cerrar el panel.
pub fn front_id() -> isize {
    unsafe { id_of(GetForegroundWindow()) }
}

/// Pone encima de todo una de nuestras ventanas emergentes y le da el teclado.
pub fn place_popup(title: &str, at: [i32; 4], focus: bool) -> bool {
    unsafe {
        let Some(hwnd) = own_window(title) else { return false };
        ensure_ex_style(hwnd, WS_EX_TOOLWINDOW);
        let flags = if focus { SWP_SHOWWINDOW } else { SWP_SHOWWINDOW | SWP_NOACTIVATE };
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), at[0], at[1], at[2] - at[0], at[3] - at[1], flags);
        if focus && GetForegroundWindow() != hwnd && !SetForegroundWindow(hwnd).as_bool() {
            SwitchToThisWindow(hwnd, true);
        }
        true
    }
}

pub fn place_panel(at: [i32; 4], focus: bool) -> bool {
    place_popup(PANEL_TITLE, at, focus)
}

/// ¿La ha enseñado ya la biblioteca de ventanas? (Ver `switcher_shown`.)
pub fn popup_shown(title: &str) -> bool {
    unsafe { own_window(title).is_some_and(|hwnd| IsWindowVisible(hwnd).as_bool()) }
}

pub fn panel_shown() -> bool {
    popup_shown(PANEL_TITLE)
}

/// ¿Es de las nuestras que nunca se quedan el teclado (la barra, el escritorio)? Aun así Windows se
/// lo da a veces, cuando LightDesktop ya está delante.
unsafe fn is_backstage(hwnd: HWND) -> bool {
    pid_of(hwnd) == GetCurrentProcessId() && ex_style(hwnd).contains(WS_EX_NOACTIVATE)
}

/// Quién tiene el teclado, visto desde una de nuestras ventanas emergentes.
pub fn popup_focus(title: &str) -> PanelFocus {
    unsafe {
        let front = GetForegroundWindow();
        match own_window(title) {
            Some(own) if own == front => PanelFocus::Own,
            Some(_) if front.is_invalid() => PanelFocus::Moving,
            Some(_) if is_backstage(front) => {
                let mut at = POINT::default();
                let over = GetCursorPos(&mut at).is_ok() && WindowFromPoint(at) == front;
                if over && title_of(front).starts_with(DESKTOP_TITLE) { PanelFocus::Desktop } else { PanelFocus::Lost }
            }
            Some(_) => PanelFocus::Other,
            None => PanelFocus::Moving,
        }
    }
}

pub fn panel_focus() -> PanelFocus {
    popup_focus(PANEL_TITLE)
}

/// Esconde una ventana emergente ya, sin esperar a que se destruya. Si nadie más ha tomado el
/// teclado, vuelve a `before`.
pub fn hide_popup(title: &str, before: isize) {
    unsafe {
        let Some(hwnd) = own_window(title) else { return };
        let before = hwnd_of(before);
        let front = GetForegroundWindow();
        if (front == hwnd || is_backstage(front)) && IsWindowVisible(before).as_bool() && !IsIconic(before).as_bool() {
            let _ = SetForegroundWindow(before);
        }
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn hide_panel(before: isize) {
    hide_popup(PANEL_TITLE, before)
}
