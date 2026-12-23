//! Qué unidades hay y cuándo cambian. Windows se lo cuenta a todas las ventanas principales
//! (`WM_DEVICECHANGE`); aquí lo oye la del gancho de shell, y solo se atiende siendo el shell.

use super::*;
use crate::drives::Change;
use crate::platform::DriveState;
use crate::system::DiskInfo;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, QueryDosDeviceW};
use windows::Win32::System::Diagnostics::Debug::{SetThreadErrorMode, SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, THREAD_ERROR_MODE};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_CDROM: u32 = 5;

/// Las letras que había la última vez.
static LETTERS: AtomicU32 = AtomicU32::new(0);
static CHANGES: Mutex<Vec<Change>> = Mutex::new(Vec::new());
/// Los discos ópticos y las imágenes que han llegado: la medida de discos no los cuenta.
static DISCS: Mutex<Vec<DiskInfo>> = Mutex::new(Vec::new());

pub(super) fn start_drives() {
    LETTERS.store(unsafe { GetLogicalDrives() }, Ordering::Relaxed);
}

/// `WM_DEVICECHANGE`. Se compara además qué letras hay: no todas las formas de poner una avisan igual.
pub(super) unsafe fn device_changed(event: u32, data: isize) {
    let now = GetLogicalDrives();
    let before = LETTERS.swap(now, Ordering::Relaxed);
    let mut change = Change { came: now & !before, gone: before & !now };
    if data != 0 && (event == DBT_DEVICEARRIVAL || event == DBT_DEVICEREMOVECOMPLETE) && (*(data as *const DEV_BROADCAST_HDR)).dbch_devicetype == DBT_DEVTYP_VOLUME {
        let volume = &*(data as *const DEV_BROADCAST_VOLUME);
        if volume.dbcv_flags.0 & DBTF_NET.0 == 0 {
            // También un disco que entra en un lector que ya tenía su letra.
            *(if event == DBT_DEVICEARRIVAL { &mut change.came } else { &mut change.gone }) |= volume.dbcv_unitmask;
        }
    }
    if change != Change::default() {
        CHANGES.lock().push(change);
        notice(crate::platform::notice::DRIVES);
    }
}

pub fn take_drive_changes() -> Vec<Change> {
    std::mem::take(&mut *CHANGES.lock())
}

/// Cómo se llama una unidad y qué es. Puede tardar: nunca desde el hilo de ventanas.
pub fn drive_look(letter: char) -> (String, DriveState) {
    let root = HSTRING::from(format!("{letter}:\\"));
    unsafe {
        let kind = GetDriveTypeW(&root);
        let mut device = [0u16; 512];
        // Una letra puesta a mano sobre una carpeta (`subst`) no es una unidad.
        let folder = QueryDosDeviceW(&HSTRING::from(format!("{letter}:")), Some(&mut device)) > 4 && String::from_utf16_lossy(&device[..4]) == "\\??\\";
        if folder || !matches!(kind, 0 | 1 | DRIVE_REMOVABLE | DRIVE_FIXED | DRIVE_CDROM) {
            return (String::new(), DriveState::Ignored);
        }
        // Sin esto, un lector vacío haría salir una ventana de Windows.
        let mut mode = THREAD_ERROR_MODE(0);
        let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX, Some(&mut mode));
        let mut label = [0u16; 256];
        let mut system = [0u16; 64];
        let read = GetVolumeInformationW(&root, Some(&mut label), None, None, None, Some(&mut system));
        let (mut total, mut free) = (0u64, 0u64);
        if read.is_ok() && kind == DRIVE_CDROM {
            let _ = GetDiskFreeSpaceExW(&root, None, Some(&mut total), Some(&mut free));
        }
        let _ = SetThreadErrorMode(mode, None);
        let label = jumplist::text_of(&label);
        let state = match read {
            Ok(()) if kind == DRIVE_REMOVABLE => DriveState::Removable,
            Ok(()) if kind == DRIVE_CDROM => {
                let mut discs = DISCS.lock();
                discs.retain(|disc| !disc.mount.starts_with(letter));
                discs.push(DiskInfo { mount: format!("{letter}:\\"), total, free, kind: "Disco".into(), removable: true, file_system: jumplist::text_of(&system) });
                DriveState::Removable
            }
            Ok(()) => DriveState::Fixed,
            Err(err) if err.code() == ERROR_UNRECOGNIZED_VOLUME.to_hresult() => DriveState::Unreadable,
            // Cifrada y sin abrir: está, y al abrirla Windows pide la contraseña.
            Err(err) if err.code().0 as u32 == 0x8031_0000 => DriveState::Fixed,
            Err(_) => DriveState::Empty,
        };
        (label, state)
    }
}

pub fn drive_left(letter: char) {
    DISCS.lock().retain(|disc| !disc.mount.starts_with(letter));
}

pub fn discs() -> Vec<DiskInfo> {
    DISCS.lock().clone()
}

/// Abre la carpeta de una unidad. Con el programa delante y no con `ShellExecute` sobre la unidad:
/// lo que Windows hace por defecto con un disco puede ser lo que diga su `autorun.inf`.
pub fn open_drive(letter: char) -> bool {
    let root = format!("{letter}:\\");
    shellmode::open_with_manager(Some(&root)) || unsafe { shell_open("explorer.exe", Some(&root)) }
}

/// Expulsa una unidad extraíble: la cierra para todos, la desmonta (lo pendiente queda escrito) y
/// la suelta. Si algún programa tiene un archivo abierto no la fuerza: lo dice y la deja como está.
pub fn eject(mount: &str) -> Result<(), String> {
    use windows::Win32::Storage::FileSystem::{CreateFileW, GetDriveTypeW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows::Win32::System::Ioctl::{FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA};
    use windows::Win32::System::IO::DeviceIoControl;
    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_CDROM: u32 = 5;
    const READ: u32 = 0x8000_0000;
    const WRITE: u32 = 0x4000_0000;
    let letter = match mount.as_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => *letter as char,
        _ => return Err("no es una unidad con letra".into()),
    };
    unsafe {
        let access = match GetDriveTypeW(&HSTRING::from(format!("{letter}:\\"))) {
            DRIVE_REMOVABLE => READ | WRITE,
            // Un disco o una imagen montada: expulsarla es desmontarla.
            DRIVE_CDROM => READ,
            _ => return Err("no es una unidad extraíble".into()),
        };
        let volume = CreateFileW(&HSTRING::from(format!("\\\\.\\{letter}:")), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
            .map_err(|err| format!("Windows no deja abrirla ({})", err.message()))?;
        let order = |code: u32| DeviceIoControl(volume, code, None, 0, None, 0, Some(&mut 0), None);
        // El antivirus o el indizador pueden tenerla cogida un momento.
        let locked = (0..10).any(|attempt| {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(200));
            }
            order(FSCTL_LOCK_VOLUME).is_ok()
        });
        let done = if !locked {
            Err("algún programa tiene archivos abiertos en ella".to_string())
        } else {
            order(FSCTL_DISMOUNT_VOLUME).and_then(|_| order(IOCTL_STORAGE_EJECT_MEDIA)).map_err(|err| err.message())
        };
        let _ = CloseHandle(volume);
        done
    }
}
