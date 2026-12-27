//! La velocidad de otros procesos (ver `crate::eco`). Se piden solo los permisos justos, y el de
//! cambiarla únicamente para los que se van a frenar o soltar.

use super::panel::com_ready;
use super::*;
use crate::eco::Speed;
use windows::Win32::Media::Audio::{eAll, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;

/// Hace algo con un proceso si sigue siendo el que era: Windows reutiliza los números.
fn with<T>(pid: u32, born: i64, rights: PROCESS_ACCESS_RIGHTS, f: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | rights, false, pid).ok()?;
        let mut times = [FILETIME::default(); 4];
        let [created, exited, kernel, user] = &mut times;
        let same = GetProcessTimes(process, created, exited, kernel, user).is_ok() && (created.dwHighDateTime as i64) << 32 | created.dwLowDateTime as i64 == born;
        let result = if same { f(process) } else { None };
        let _ = CloseHandle(process);
        result
    }
}

pub fn exe_path(pid: u32, born: i64) -> String {
    with(pid, born, PROCESS_ACCESS_RIGHTS(0), |process| Some(unsafe { others::image_of(process) })).unwrap_or_default()
}

/// `None` también si no se le puede cambiar.
pub fn speed_of(pid: u32, born: i64) -> Option<Speed> {
    with(pid, born, PROCESS_SET_INFORMATION, |process| unsafe {
        let priority = GetPriorityClass(process);
        let mut power = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ..Default::default() };
        let size = std::mem::size_of_val(&power) as u32;
        // Los Windows que no lo conocen dejan los dos a cero, que es «lo que él decida».
        let _ = GetProcessInformation(process, ProcessPowerThrottling, &mut power as *mut _ as *mut c_void, size);
        (priority != 0).then_some(Speed { priority, control: power.ControlMask, state: power.StateMask })
    })
}

pub fn set_speed(pid: u32, born: i64, speed: Speed) -> bool {
    with(pid, born, PROCESS_SET_INFORMATION, |process| unsafe {
        let power = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: speed.control, StateMask: speed.state };
        let _ = SetProcessInformation(process, ProcessPowerThrottling, &power as *const _ as *const c_void, std::mem::size_of_val(&power) as u32);
        SetPriorityClass(process, PROCESS_CREATION_FLAGS(speed.priority)).ok()
    })
    .is_some()
}

/// Los procesos que suenan o escuchan por cualquier dispositivo: una llamada puede ir por otros
/// cascos, y quien graba no suena.
pub fn sounding() -> Vec<u32> {
    let mut found = Vec::new();
    let mut each = || -> windows::core::Result<()> {
        com_ready();
        unsafe {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let devices = enumerator.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE)?;
            for i in 0..devices.GetCount()? {
                let Ok(manager) = devices.Item(i).and_then(|device| device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)) else { continue };
                let Ok(sessions) = manager.GetSessionEnumerator() else { continue };
                for n in 0..sessions.GetCount().unwrap_or(0) {
                    let Ok(control) = sessions.GetSession(n).and_then(|session| session.cast::<IAudioSessionControl2>()) else { continue };
                    if control.GetState() == Ok(AudioSessionStateActive) {
                        found.extend(control.GetProcessId().ok().filter(|pid| *pid != 0));
                    }
                }
            }
        }
        Ok(())
    };
    let _ = each();
    found
}

/// Con barra final.
pub fn windows_dir() -> String {
    format!("{}\\", std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into()).trim_end_matches('\\'))
}

/// Este proceso y su sesión.
pub fn own_session() -> (u32, u32) {
    unsafe {
        let (pid, mut session) = (GetCurrentProcessId(), 0);
        let _ = ProcessIdToSessionId(pid, &mut session);
        (pid, session)
    }
}
