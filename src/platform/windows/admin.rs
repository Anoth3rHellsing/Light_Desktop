//! Lo que necesita permisos de administrador: pedirlos, y carpetas que solo escriben ellos.

use super::{pwstr_take, wide};
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::CreateDirectoryW;
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcess, OpenProcessToken, SetEvent, WaitForSingleObject, BELOW_NORMAL_PRIORITY_CLASS};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, ShellExecuteExW, ShellExecuteW, KF_FLAG_DEFAULT, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

/// Dueño: Administradores. Escriben SYSTEM y Administradores; los usuarios solo leen y ejecutan.
/// Sin heredar nada de la carpeta de arriba.
const ADMIN_ONLY: &str = "O:BAD:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";

/// La carpeta se pregunta a Windows y no a la variable de entorno, que el usuario puede cambiar.
pub fn toolkit_dir() -> Option<PathBuf> {
    let path = unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).ok()? };
    let base = unsafe { pwstr_take(path) };
    (!base.is_empty()).then(|| Path::new(&base).join("LightDesktop").join("Toolkit"))
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut info = TOKEN_ELEVATION::default();
        let mut size = 0u32;
        let ok = GetTokenInformation(token, TokenElevation, Some(&mut info as *mut _ as *mut c_void), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut size).is_ok();
        let _ = CloseHandle(token);
        ok && info.TokenIsElevated != 0
    }
}

/// Ejecuta algo como administrador; Windows pide permiso. Espera a la respuesta, no al programa.
pub fn run_admin(exe: &Path, params: &str, visible: bool) -> Result<(), String> {
    super::com_init();
    let show = if visible { SW_SHOWNORMAL } else { SW_HIDE };
    unsafe {
        let file = HSTRING::from(exe.as_os_str());
        let params = HSTRING::from(params);
        let code = ShellExecuteW(None, w!("runas"), &file, &params, PCWSTR::null(), show).0 as isize;
        let error = GetLastError();
        if code > 32 {
            Ok(())
        } else if error == ERROR_CANCELLED {
            Err("no se ha dado permiso de administrador".into())
        } else {
            Err(format!("Windows no ha podido abrirlo (código {code}, error {})", error.0))
        }
    }
}

pub(super) fn powershell() -> Result<PathBuf, String> {
    let mut buffer = [0u16; 260];
    let len = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err("no se encuentra la carpeta de Windows".into());
    }
    Ok(Path::new(&String::from_utf16_lossy(&buffer[..len])).join("WindowsPowerShell\\v1.0\\powershell.exe"))
}

fn powershell_command(params: &str, flags: u32) -> Result<Command, String> {
    let mut command = Command::new(powershell()?);
    command
        .raw_arg(params)
        // Si LightDesktop se abrió desde PowerShell 7, hereda su lista de módulos y Windows
        // PowerShell no encuentra los suyos. Sin ella, se la hace de nuevo.
        .env_remove("PSModulePath")
        .creation_flags(super::CREATE_NO_WINDOW | flags);
    Ok(command)
}

/// Abre un script de Windows PowerShell con ventana propia (WPF) como administrador.
pub fn run_powershell_admin(script: &Path) -> Result<(), String> {
    let params = format!("-NoProfile -ExecutionPolicy Bypass -STA -WindowStyle Hidden -File \"{}\"", script.display());
    if is_elevated() {
        powershell_command(&params, 0)?.spawn().map(|_| ()).map_err(|e| format!("no se pudo abrir PowerShell: {e}"))
    } else {
        run_admin(&powershell()?, &params, false)
    }
}

/// Un script sin permisos ni ventana, con prioridad baja, del que se lee lo que va diciendo.
pub fn powershell_reader(script: &Path, args: &str) -> Result<Child, String> {
    let params = format!("-NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"{}\" {args}", script.display());
    powershell_command(&params, BELOW_NORMAL_PRIORITY_CLASS.0)?
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("no se pudo abrir PowerShell: {e}"))
}

/// Un proceso elevado del que solo interesa saber si sigue en marcha.
pub enum AdminJob {
    Child(std::sync::Mutex<Child>),
    Elevated(HANDLE),
}

impl AdminJob {
    pub fn running(&self) -> bool {
        match self {
            AdminJob::Child(child) => child.lock().is_ok_and(|mut c| matches!(c.try_wait(), Ok(None))),
            AdminJob::Elevated(handle) => unsafe { WaitForSingleObject(*handle, 0) == WAIT_TIMEOUT },
        }
    }
}

impl Drop for AdminJob {
    fn drop(&mut self) {
        if let AdminJob::Elevated(handle) = self {
            unsafe {
                let _ = CloseHandle(*handle);
            }
        }
    }
}

/// Como `run_admin`, sin ventana y pudiendo preguntar después si sigue en marcha.
pub fn run_admin_job(exe: &Path, params: &str) -> Result<AdminJob, String> {
    super::com_init();
    let (file, params) = (HSTRING::from(exe.as_os_str()), HSTRING::from(params));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) if !info.hProcess.is_invalid() => Ok(AdminJob::Elevated(info.hProcess)),
        Ok(()) => Err("Windows no dice si se ha abierto".into()),
        Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Err("no se ha dado permiso de administrador".into()),
        Err(e) => Err(format!("Windows no ha podido abrirlo: {e}")),
    }
}

/// Ejecuta como administrador un script sin ventana.
pub fn run_script_admin(script: &Path, args: &str) -> Result<AdminJob, String> {
    let params = format!("-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{}\" {args}", script.display());
    if is_elevated() {
        let child = powershell_command(&params, 0)?
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("no se pudo abrir PowerShell: {e}"))?;
        Ok(AdminJob::Child(std::sync::Mutex::new(child)))
    } else {
        run_admin_job(&powershell()?, &params)
    }
}

/// El identificador (SID) de quien usa LightDesktop.
pub fn user_sid() -> Option<String> {
    process_user(unsafe { GetCurrentProcess() })
}

/// El de quien usa un proceso, si se deja mirar.
pub(super) fn process_user(process: HANDLE) -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let mut size = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut size);
        // De 8 en 8 bytes: la estructura lleva un puntero y tiene que quedar alineada.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let read = GetTokenInformation(token, TokenUser, Some(buffer.as_mut_ptr() as *mut c_void), size, &mut size);
        let _ = CloseHandle(token);
        read.ok()?;
        let user = &*(buffer.as_ptr() as *const TOKEN_USER);
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).ok()?;
        let sid = text.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(text.0 as *mut c_void)));
        sid
    }
}

/// Un aviso con nombre que otro proceso de la misma sesión puede consultar.
pub struct Signal(HANDLE);

unsafe impl Send for Signal {}

impl Signal {
    pub fn new(name: &str) -> Option<Self> {
        unsafe { CreateEventW(None, true, false, &HSTRING::from(name)) }.ok().map(Self)
    }

    pub fn set(&self) {
        unsafe {
            let _ = SetEvent(self.0);
        }
    }
}

impl Drop for Signal {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// ¿Es de esta tanda lo que hay en el archivo de resultados?
pub fn is_own_run(text: &str, run: &str) -> bool {
    text.lines().next().is_some_and(|first| first.contains(run))
}

struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    fn admin_only() -> Result<Self, String> {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(ADMIN_ONLY), SDDL_REVISION_1, &mut sd, None) }
            .map_err(|e| format!("permisos no válidos: {e}"))?;
        Ok(Self(sd))
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.0 .0)));
        }
    }
}

/// Crea la carpeta ya protegida: no hay un instante en el que otro pueda escribir en ella.
pub fn create_admin_dir(path: &Path) -> Result<(), String> {
    let sd = Descriptor::admin_only()?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0 .0,
        bInheritHandle: false.into(),
    };
    let name = wide(&path.to_string_lossy());
    unsafe { CreateDirectoryW(PCWSTR(name.as_ptr()), Some(&attributes)) }.map_err(|e| format!("no se pudo crear {}: {e}", path.display()))
}

/// Deja a los Administradores como dueños de todo lo que hay dentro. Según la directiva del
/// equipo, lo que crea un administrador queda a nombre de su cuenta, y el dueño de un archivo
/// siempre puede cambiar sus permisos, también cuando ya no está elevado.
pub fn own_by_admins(path: &Path) -> Result<(), String> {
    let sd = Descriptor::admin_only()?;
    let mut owner = PSID::default();
    let mut defaulted = false.into();
    unsafe { GetSecurityDescriptorOwner(sd.0, &mut owner, &mut defaulted) }.map_err(|e| e.to_string())?;
    let mut pending = vec![path.to_path_buf()];
    while let Some(item) = pending.pop() {
        let name = wide(&item.to_string_lossy());
        let result = unsafe { SetNamedSecurityInfoW(PCWSTR(name.as_ptr()), SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, Some(owner), None, None, None) };
        if result != ERROR_SUCCESS {
            return Err(format!("no se pudo proteger {} (error {})", item.display(), result.0));
        }
        if item.is_dir() {
            let entries = std::fs::read_dir(&item).map_err(|e| e.to_string())?;
            pending.extend(entries.flatten().map(|entry| entry.path()));
        }
    }
    Ok(())
}
