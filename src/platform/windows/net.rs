//! Red y credenciales para la actualización automática: WinHTTP (viene con Windows, usa su
//! proxy y sus certificados, y no añade nada al ejecutable) y el Administrador de credenciales.

use super::*;
use crate::update::Response;
use windows::core::PWSTR;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Credentials::*;

/// Cierra el identificador de WinHTTP al salir, pase lo que pase.
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

impl Handle {
    fn checked(self, what: &str) -> Result<Self, String> {
        if self.0.is_null() {
            Err(format!("{what}: {}", windows::core::Error::from_thread().message()))
        } else {
            Ok(self)
        }
    }
}

/// Una petición GET. Las redirecciones no se siguen: quien llama decide qué cabeceras lleva
/// cada salto (el token de GitHub no debe salir de su API).
pub fn http_get(url: &str, headers: &[(&str, String)], max: usize) -> Result<Response, String> {
    let (secure, host, port, path) = crate::update::split_url(url).ok_or("dirección no válida")?;
    let failed = |what: &str, error: windows::core::Error| format!("{what} {host}: {}", error.message());
    unsafe {
        let session = Handle(WinHttpOpen(w!("LightDesktop"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0)).checked("no se pudo abrir la red")?;
        let _ = WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 60_000);
        let connect = Handle(WinHttpConnect(session.0, &HSTRING::from(host.as_str()), port, 0)).checked("no se pudo conectar")?;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let request = Handle(WinHttpOpenRequest(connect.0, w!("GET"), &HSTRING::from(path.as_str()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags)).checked("no se pudo preparar la petición")?;
        WinHttpSetOption(Some(request.0 as *const c_void), WINHTTP_OPTION_DISABLE_FEATURE, Some(&WINHTTP_DISABLE_REDIRECTS.to_ne_bytes())).map_err(|e| failed("no se pudo preparar la petición a", e))?;
        let block: Vec<u16> = headers.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect::<String>().encode_utf16().collect();
        if !block.is_empty() {
            WinHttpAddRequestHeaders(request.0, &block, WINHTTP_ADDREQ_FLAG_ADD).map_err(|e| failed("no se pudo preparar la petición a", e))?;
        }
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(|e| failed("sin conexión con", e))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(|e| failed("sin respuesta de", e))?;

        let mut status = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as *mut c_void), &mut size, std::ptr::null_mut())
            .map_err(|e| failed("respuesta rara de", e))?;

        // Las direcciones firmadas del almacén de GitHub son largas.
        let mut buffer = vec![0u16; 8192];
        let mut size = (buffer.len() * 2) as u32;
        let location = WinHttpQueryHeaders(request.0, WINHTTP_QUERY_LOCATION, PCWSTR::null(), Some(buffer.as_mut_ptr() as *mut c_void), &mut size, std::ptr::null_mut())
            .ok()
            .map(|_| String::from_utf16_lossy(&buffer[..(size as usize / 2).min(buffer.len())]).trim_end_matches('\0').to_string())
            .filter(|location| !location.is_empty());

        let mut body = Vec::new();
        loop {
            let mut available = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut available).map_err(|e| failed("se cortó la descarga de", e))?;
            if available == 0 {
                break;
            }
            let start = body.len();
            if start + available as usize > max {
                return Err("la respuesta es más grande de lo esperado".into());
            }
            body.resize(start + available as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(request.0, body[start..].as_mut_ptr() as *mut c_void, available, &mut read).map_err(|e| failed("se cortó la descarga de", e))?;
            body.truncate(start + read as usize);
            if read == 0 {
                break;
            }
        }
        Ok(Response { status, body, location })
    }
}

const CREDENTIAL: &str = "LightDesktop:github-token";

/// El token de GitHub guardado en el Administrador de credenciales de Windows (cifrado para
/// este usuario). No se guarda en `config.json` ni se enseña en ningún sitio.
pub fn update_token() -> Option<String> {
    unsafe {
        let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
        CredReadW(&HSTRING::from(CREDENTIAL), CRED_TYPE_GENERIC, None, &mut credential).ok()?;
        if credential.is_null() {
            return None;
        }
        let entry = &*credential;
        let token = if entry.CredentialBlob.is_null() {
            String::new()
        } else {
            String::from_utf8_lossy(std::slice::from_raw_parts(entry.CredentialBlob, entry.CredentialBlobSize as usize)).trim().to_string()
        };
        CredFree(credential as *const c_void);
        (!token.is_empty()).then_some(token)
    }
}

/// Guarda el token (o lo borra con `None` o una cadena vacía).
pub fn set_update_token(token: Option<&str>) -> Result<(), String> {
    unsafe {
        match token.map(str::trim).filter(|token| !token.is_empty()) {
            None => match CredDeleteW(&HSTRING::from(CREDENTIAL), CRED_TYPE_GENERIC, None) {
                Err(error) if error.code() != ERROR_NOT_FOUND.to_hresult() => Err(error.message()),
                _ => Ok(()),
            },
            Some(token) => {
                let mut blob = token.as_bytes().to_vec();
                let mut target = wide(CREDENTIAL);
                let mut user = wide("LightDesktop");
                let credential = CREDENTIALW {
                    Type: CRED_TYPE_GENERIC,
                    TargetName: PWSTR(target.as_mut_ptr()),
                    CredentialBlobSize: blob.len() as u32,
                    CredentialBlob: blob.as_mut_ptr(),
                    Persist: CRED_PERSIST_LOCAL_MACHINE,
                    UserName: PWSTR(user.as_mut_ptr()),
                    ..Default::default()
                };
                CredWriteW(&credential, 0).map_err(|error| error.message())
            }
        }
    }
}

/// Espera a que termine otro proceso (el LightDesktop que se está actualizando).
pub fn wait_for_exit(pid: u32, timeout: Duration) -> bool {
    unsafe {
        // Si no se puede abrir es que ya no existe.
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true };
        let gone = WaitForSingleObject(process, timeout.as_millis() as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(process);
        gone
    }
}
