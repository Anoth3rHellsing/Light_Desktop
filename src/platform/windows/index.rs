//! El índice de búsqueda de Windows, consultado como una base de datos. Es un servicio aparte:
//! no depende de Explorer.

use super::*;
use windows::core::{BSTR, GUID};
use windows::Win32::System::Com::{CLSIDFromProgID, IDispatch, DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPPARAMS};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Recent};

/// Llama a un método (o lee una propiedad) de un objeto COM por su nombre.
pub(super) unsafe fn call(object: &IDispatch, name: &str, flags: DISPATCH_FLAGS, mut args: Vec<VARIANT>) -> windows::core::Result<VARIANT> {
    let wide = HSTRING::from(name);
    let mut id = 0;
    object.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(wide.as_ptr()), 1, 0, &mut id)?;
    args.reverse(); // Van del último al primero.
    let params = DISPPARAMS { rgvarg: args.as_mut_ptr(), rgdispidNamedArgs: std::ptr::null_mut(), cArgs: args.len() as u32, cNamedArgs: 0 };
    let mut result = VARIANT::default();
    object.Invoke(id, &GUID::zeroed(), 0, flags, &params, Some(&mut result), None, None)?;
    Ok(result)
}

/// Archivos cuyo nombre tiene palabras que empiezan así, los más recientes primero.
/// `words` solo puede llevar letras y números: van dentro de la consulta.
pub fn search_index(words: &[String], limit: usize) -> Result<Vec<(String, bool)>, String> {
    if words.is_empty() || words.iter().any(|w| !w.chars().all(char::is_alphanumeric)) {
        return Ok(Vec::new());
    }
    com_init();
    let wanted = words.iter().map(|w| format!("CONTAINS(System.FileName, '\"{w}*\"')")).collect::<Vec<_>>().join(" AND ");
    let sql = format!("SELECT TOP {limit} System.ItemPathDisplay, System.ItemType FROM SystemIndex WHERE SCOPE='file:' AND {wanted} ORDER BY System.DateModified DESC");
    let read = || -> windows::core::Result<String> {
        unsafe {
            let id = CLSIDFromProgID(w!("ADODB.Recordset"))?;
            let records: IDispatch = CoCreateInstance(&id, None, CLSCTX_INPROC_SERVER)?;
            let source = "Provider=Search.CollatorDSO;Extended Properties='Application=Windows';";
            call(&records, "Open", DISPATCH_METHOD, vec![VARIANT::from(sql.as_str()), VARIANT::from(source)])?;
            let empty = bool::try_from(&call(&records, "EOF", DISPATCH_PROPERTYGET, vec![])?)?;
            let text = if empty {
                String::new()
            } else {
                // Todas las filas de una vez: columnas separadas por tabuladores y filas por saltos.
                let args = vec![VARIANT::from(2i32), VARIANT::from(limit as i32), VARIANT::from("\t"), VARIANT::from("\n"), VARIANT::from("")];
                BSTR::try_from(&call(&records, "GetString", DISPATCH_METHOD, args)?)?.to_string()
            };
            let _ = call(&records, "Close", DISPATCH_METHOD, vec![]);
            Ok(text)
        }
    };
    let text = read().map_err(|err| format!("el índice de Windows no responde: {err}"))?;
    Ok(text
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(path, _)| !path.is_empty())
        .map(|(path, kind)| (path.to_string(), kind.eq_ignore_ascii_case("Directory")))
        .collect())
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(raw.0 as *const _));
        path
    }
}

/// Escritorio, Documentos y Descargas, estén donde estén (OneDrive los mueve).
pub fn user_folders() -> Vec<PathBuf> {
    [FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads].iter().filter_map(known_folder).collect()
}

pub fn recent_folder() -> Option<PathBuf> {
    known_folder(&FOLDERID_Recent)
}

/// Abre una ruta, una dirección o un programa, con parámetros si los lleva.
pub fn open_with_args(target: &str, args: &str) -> bool {
    if target.starts_with("ms-settings:") {
        return open_settings(target);
    }
    if args.is_empty() {
        return super::open_path(target);
    }
    com_init();
    unsafe { shell_open(target, Some(args)) }
}
