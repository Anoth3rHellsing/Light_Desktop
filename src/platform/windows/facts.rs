//! Datos del equipo para «Lo que frena este equipo» (`crate::brakes`). Todo sin permisos y rápido.

use super::*;
use crate::brakes::{parse_smbios, Facts, Screen};
use windows::core::GUID;
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::Ioctl::{PropertyStandardQuery, StorageDeviceSeekPenaltyProperty, DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_PROPERTY_QUERY};
use windows::Win32::System::Power::PowerGetActiveScheme;
use windows::Win32::System::RemoteDesktop::{WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfo, WTSINFOW, WTS_CURRENT_SESSION};
use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, RSMB};
use windows::Win32::System::IO::DeviceIoControl;

/// El plan «Economizador» de fábrica.
const POWER_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);

pub fn system_drive() -> String {
    std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
}

pub fn pc_facts() -> Facts {
    unsafe { Facts { screens: screens(), memory: parse_smbios(&smbios()), hard_disk: system_on_hard_disk(), no_graphics: gpu::only_software(), saving_plan: active_plan() == Some(POWER_SAVER) } }
}

/// Los hercios de cada pantalla y los mejores que admite sin cambiar de resolución.
unsafe fn screens() -> Vec<Screen> {
    let mut found = Vec::new();
    for index in 0.. {
        let mut device = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        if !EnumDisplayDevicesW(PCWSTR::null(), index, &mut device, 0).as_bool() {
            break;
        }
        if !device.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) {
            continue;
        }
        let name = PCWSTR(device.DeviceName.as_ptr());
        let read = |mode| {
            let mut out = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
            EnumDisplaySettingsW(name, mode, &mut out).as_bool().then_some(out)
        };
        let Some(now) = read(ENUM_CURRENT_SETTINGS) else { continue };
        let interlaced = |m: &DEVMODEW| m.Anonymous2.dmDisplayFlags & DM_INTERLACED.0 != 0;
        let mut best = now.dmDisplayFrequency;
        for n in 0..4096 {
            let Some(mode) = read(ENUM_DISPLAY_SETTINGS_MODE(n)) else { break };
            if (mode.dmPelsWidth, mode.dmPelsHeight, mode.dmBitsPerPel) == (now.dmPelsWidth, now.dmPelsHeight, now.dmBitsPerPel) && !interlaced(&mode) {
                best = best.max(mode.dmDisplayFrequency);
            }
        }
        found.push(Screen { width: now.dmPelsWidth, height: now.dmPelsHeight, hz: now.dmDisplayFrequency, best_hz: best });
    }
    found
}

unsafe fn smbios() -> Vec<u8> {
    let size = GetSystemFirmwareTable(RSMB, 0, None) as usize;
    // Una tabla de verdad son unos pocos KB.
    if size == 0 || size > 1 << 20 {
        return Vec::new();
    }
    let mut raw = vec![0u8; size];
    let read = GetSystemFirmwareTable(RSMB, 0, Some(&mut raw)) as usize;
    raw.truncate(read);
    raw
}

/// ¿Al disco de Windows le cuesta moverse de un sitio a otro? Es decir: ¿gira?
unsafe fn system_on_hard_disk() -> Option<bool> {
    let path = HSTRING::from(format!("\\\\.\\{}", system_drive()));
    // Sin pedir leer ni escribir: solo así no hacen falta permisos.
    let disk = CreateFileW(&path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?;
    let query = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceSeekPenaltyProperty, QueryType: PropertyStandardQuery, ..Default::default() };
    let mut answer = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    let mut read = 0u32;
    let done = DeviceIoControl(
        disk,
        IOCTL_STORAGE_QUERY_PROPERTY,
        Some(&query as *const _ as *const c_void),
        std::mem::size_of_val(&query) as u32,
        Some(&mut answer as *mut _ as *mut c_void),
        std::mem::size_of_val(&answer) as u32,
        Some(&mut read),
        None,
    );
    let _ = CloseHandle(disk);
    done.ok()?;
    (read as usize >= std::mem::size_of_val(&answer)).then_some(answer.IncursSeekPenalty)
}

unsafe fn active_plan() -> Option<GUID> {
    let mut plan: *mut GUID = std::ptr::null_mut();
    if PowerGetActiveScheme(None, &mut plan) != ERROR_SUCCESS || plan.is_null() {
        return None;
    }
    let id = *plan;
    let _ = LocalFree(Some(HLOCAL(plan as *mut c_void)));
    Some(id)
}

/// Cuándo se inició esta sesión, en segundos desde 1970.
pub fn logon_time() -> Option<i64> {
    unsafe {
        let mut data = PWSTR::null();
        let mut size = 0u32;
        WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfo, &mut data, &mut size).ok()?;
        let at = (size as usize >= std::mem::size_of::<WTSINFOW>()).then(|| (*(data.0 as *const WTSINFOW)).LogonTime);
        WTSFreeMemory(data.0 as *mut c_void);
        // Décimas de microsegundo desde 1601.
        at.filter(|t| *t > 0).map(|t| t / 10_000_000 - 11_644_473_600)
    }
}

/// A qué programa lleva un acceso directo.
pub fn link_target(path: &str) -> String {
    com_init();
    unsafe { resolve_link(Path::new(path)) }
}
