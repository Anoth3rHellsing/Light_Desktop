//! Datos del equipo para «Lo que frena este equipo» (`crate::brakes`). Todo sin permisos y rápido.

use super::*;
use crate::brakes::{parse_smbios, Facts, Screen};
use crate::system::memory::{Load, Process};
use windows::core::GUID;
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::Ioctl::{PropertyStandardQuery, StorageDeviceSeekPenaltyProperty, DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_PROPERTY_QUERY};
use windows::Win32::System::Power::{PowerGetActiveScheme, PowerReadACValueIndex};
use windows::Win32::System::ProcessStatus::{K32EnumPageFilesW, K32GetPerformanceInfo, ENUM_PAGE_FILE_INFORMATION, PERFORMANCE_INFORMATION};
use windows::Win32::System::RemoteDesktop::{WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfo, WTSINFOW, WTS_CURRENT_SESSION};
use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, RSMB};
use windows::Win32::System::SystemServices::{GUID_PROCESSOR_SETTINGS_SUBGROUP, GUID_PROCESSOR_THROTTLE_MAXIMUM};
use windows::Win32::System::IO::DeviceIoControl;

/// El plan «Economizador» de fábrica.
const POWER_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);

pub fn system_drive() -> String {
    std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
}

pub fn pc_facts() -> Facts {
    unsafe {
        let plan = active_plan();
        Facts {
            screens: screens(),
            memory: parse_smbios(&smbios()),
            hard_disk: system_on_hard_disk(),
            no_graphics: gpu::only_software(),
            saving_plan: plan == Some(POWER_SAVER),
            cpu_limit: plan.and_then(|plan| cpu_limit(&plan)),
            trim_off: trim_off(),
            cards: gpu::cards(),
        }
    }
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

/// El «estado máximo del procesador» de un plan, con el equipo enchufado.
unsafe fn cpu_limit(plan: &GUID) -> Option<u32> {
    let mut percent = 0u32;
    let read = PowerReadACValueIndex(None, Some(plan), Some(&GUID_PROCESSOR_SETTINGS_SUBGROUP), Some(&GUID_PROCESSOR_THROTTLE_MAXIMUM), &mut percent);
    (read == ERROR_SUCCESS).then_some(percent)
}

fn trim_off() -> bool {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey("SYSTEM\\CurrentControlSet\\Control\\FileSystem");
    key.and_then(|key| key.get_value::<u32, _>("DisableDeleteNotification")).is_ok_and(|off| off == 1)
}

/// La memoria del equipo entero y lo que hay en el archivo de paginación.
pub fn memory_load() -> Load {
    unsafe extern "system" fn add(sum: *mut c_void, file: *mut ENUM_PAGE_FILE_INFORMATION, _name: PCWSTR) -> BOOL {
        let sum = &mut *(sum as *mut (usize, usize));
        sum.0 += (*file).TotalSize;
        sum.1 += (*file).TotalInUse;
        true.into()
    }
    unsafe {
        let mut now = PERFORMANCE_INFORMATION { cb: std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
        if !K32GetPerformanceInfo(&mut now, now.cb).as_bool() {
            return Load::default();
        }
        let bytes = |pages: usize| (pages * now.PageSize) as u64;
        let mut files = (0usize, 0usize);
        let known = K32EnumPageFilesW(Some(add), &mut files as *mut _ as *mut c_void).as_bool();
        Load { total: bytes(now.PhysicalTotal), free: bytes(now.PhysicalAvailable), committed: bytes(now.CommitTotal), paging_file: known.then(|| bytes(files.0)), paged: bytes(files.1) }
    }
}

/// Todos los procesos con su memoria, de una vez y también los de otros usuarios: abriéndolos uno a
/// uno, sin permisos, no se pasa de los propios.
pub fn processes() -> Vec<Process> {
    #[link(name = "ntdll")]
    extern "system" {
        fn NtQuerySystemInformation(class: u32, out: *mut c_void, len: u32, needed: *mut u32) -> NTSTATUS;
    }
    const PROCESSES: u32 = 5;
    /// SYSTEM_PROCESS_INFORMATION, hasta donde hace falta. `windows` da como reservado lo del principio.
    #[repr(C)]
    struct Entry {
        next: u32,
        _threads: u32,
        private_in_ram: i64,
        _faults: [u32; 2],
        _cycles: u64,
        born: i64,
        _times: [i64; 2],
        name: UNICODE_STRING,
        _priority: i32,
        pid: usize,
        parent: usize,
        _handles: u32,
        session: u32,
        _key: usize,
        _virtual: [usize; 2],
        _page_faults: u32,
        _working_set: [usize; 2],
        _pools: [usize; 4],
        asked: usize,
    }
    // De ocho en ocho bytes, por la alineación.
    let mut buf = vec![0u64; 64 * 1024];
    let filled = loop {
        let mut needed = 0u32;
        let status = unsafe { NtQuerySystemInformation(PROCESSES, buf.as_mut_ptr() as *mut c_void, (buf.len() * 8) as u32, &mut needed) };
        match status {
            STATUS_SUCCESS => break needed as usize,
            // Con holgura: entre una llamada y otra nacen procesos.
            STATUS_INFO_LENGTH_MISMATCH if buf.len() < 8 << 20 => buf = vec![0; (needed as usize / 8).max(buf.len()) + 16 * 1024],
            _ => return Vec::new(),
        }
    };
    let (start, end) = (buf.as_ptr() as usize, buf.as_ptr() as usize + filled.min(buf.len() * 8));
    let mut found = Vec::new();
    let mut at = start;
    while at + std::mem::size_of::<Entry>() <= end {
        let entry = unsafe { &*(at as *const Entry) };
        let (text, len) = (entry.name.Buffer.0 as usize, entry.name.Length as usize);
        let name = if text >= start && text + len <= end { unsafe { String::from_utf16_lossy(std::slice::from_raw_parts(entry.name.Buffer.0, len / 2)) } } else { String::new() };
        found.push(Process { pid: entry.pid as u32, parent: entry.parent as u32, born: entry.born, session: entry.session, name, private: entry.private_in_ram.max(0) as u64, asked: entry.asked as u64 });
        if entry.next == 0 {
            break;
        }
        at += entry.next as usize;
    }
    found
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
