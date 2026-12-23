//! Bandeja del sistema: el formato de los mensajes y el modelo de iconos.
//!
//! Cuando un programa llama a `Shell_NotifyIcon`, Windows busca la ventana de clase
//! `Shell_TrayWnd` y le envía un `WM_COPYDATA` con la estructura que se descifra aquí.
//! Quien posea la ventana de esa clase que esté más arriba recibe los iconos: es lo que
//! hacen los shells alternativos (la técnica está documentada en el proyecto ManagedShell,
//! que usa RetroBar). Este módulo no toca el sistema: solo bytes, para poder probarlo.

pub const NIM_ADD: u32 = 0;
pub const NIM_MODIFY: u32 = 1;
pub const NIM_DELETE: u32 = 2;
pub const NIM_SETFOCUS: u32 = 3;
pub const NIM_SETVERSION: u32 = 4;

pub const NIF_MESSAGE: u32 = 0x01;
pub const NIF_ICON: u32 = 0x02;
pub const NIF_TIP: u32 = 0x04;
pub const NIF_STATE: u32 = 0x08;
/// Globo de aviso: `szInfo` y `szInfoTitle`.
pub const NIF_INFO: u32 = 0x10;
pub const NIF_GUID: u32 = 0x20;

const NIS_HIDDEN: u32 = 0x01;

/// `dwData` del `WM_COPYDATA`: qué tipo de petición llega a la ventana de la bandeja.
pub const COPYDATA_APPBAR: usize = 0;
pub const COPYDATA_NOTIFY_ICON: usize = 1;
pub const COPYDATA_ICON_RECT: usize = 3;

/// Mensajes de ratón que se devuelven al dueño del icono.
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_CONTEXTMENU: u32 = 0x007B;
pub const NIN_SELECT: u32 = 0x0400;
pub const NIN_BALLOONUSERCLICK: u32 = 0x0405;

// Desplazamientos dentro de SHELLTRAYDATA: 8 bytes de cabecera y un NOTIFYICONDATAW con
// los identificadores de 32 bits (así viaja siempre, también entre procesos de 64 bits).
const HEADER: usize = 8;
const OFF_HWND: usize = HEADER + 4;
const OFF_UID: usize = HEADER + 8;
const OFF_FLAGS: usize = HEADER + 12;
const OFF_CALLBACK: usize = HEADER + 16;
const OFF_HICON: usize = HEADER + 20;
const OFF_TIP: usize = HEADER + 24;
const TIP_CHARS: usize = 128;
const OFF_STATE: usize = HEADER + 280;
const OFF_STATE_MASK: usize = HEADER + 284;
const OFF_INFO: usize = HEADER + 288;
const INFO_CHARS: usize = 256;
const OFF_VERSION: usize = HEADER + 800;
const OFF_INFO_TITLE: usize = HEADER + 804;
const INFO_TITLE_CHARS: usize = 64;
const OFF_GUID: usize = HEADER + 936;
/// Hasta `uCallbackMessage` incluido: lo mínimo para identificar un icono.
const MIN_LEN: usize = HEADER + 24;

/// Una llamada a `Shell_NotifyIcon` tal como llega a la bandeja.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrayMessage {
    pub message: u32,
    pub hwnd: u32,
    pub uid: u32,
    pub flags: u32,
    pub callback: u32,
    pub hicon: u32,
    pub tip: String,
    pub state: u32,
    pub state_mask: u32,
    pub version: u32,
    pub guid: [u8; 16],
    /// Texto y título del globo de aviso (solo con `NIF_INFO`).
    pub info: String,
    pub info_title: String,
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    bytes.get(offset..offset + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn utf16_at(bytes: &[u8], offset: usize, max_chars: usize) -> String {
    let mut units = Vec::with_capacity(max_chars);
    for i in 0..max_chars {
        let Some(pair) = bytes.get(offset + i * 2..offset + i * 2 + 2) else { break };
        let unit = u16::from_le_bytes([pair[0], pair[1]]);
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    String::from_utf16_lossy(&units)
}

fn guid_at(bytes: &[u8], offset: usize) -> [u8; 16] {
    let mut guid = [0u8; 16];
    if let Some(slice) = bytes.get(offset..offset + 16) {
        guid.copy_from_slice(slice);
    }
    guid
}

/// Descifra el `lpData` de un `WM_COPYDATA` con `dwData == 1`. Los campos que no caben
/// en un mensaje corto (programas antiguos) quedan a cero.
pub fn parse_tray_data(bytes: &[u8]) -> Option<TrayMessage> {
    if bytes.len() < MIN_LEN {
        return None;
    }
    Some(TrayMessage {
        message: u32_at(bytes, 4),
        hwnd: u32_at(bytes, OFF_HWND),
        uid: u32_at(bytes, OFF_UID),
        flags: u32_at(bytes, OFF_FLAGS),
        callback: u32_at(bytes, OFF_CALLBACK),
        hicon: u32_at(bytes, OFF_HICON),
        tip: utf16_at(bytes, OFF_TIP, TIP_CHARS),
        state: u32_at(bytes, OFF_STATE),
        state_mask: u32_at(bytes, OFF_STATE_MASK),
        version: u32_at(bytes, OFF_VERSION),
        guid: guid_at(bytes, OFF_GUID),
        info: utf16_at(bytes, OFF_INFO, INFO_CHARS),
        info_title: utf16_at(bytes, OFF_INFO_TITLE, INFO_TITLE_CHARS),
    })
}

/// Petición de `Shell_NotifyIconGetRect` (`dwData == 3`): dónde está dibujado un icono.
#[derive(Clone, Debug, PartialEq)]
pub struct IconRectQuery {
    /// 1 = esquina superior izquierda, 2 = esquina inferior derecha.
    pub corner: u32,
    pub hwnd: u32,
    pub uid: u32,
    pub guid: [u8; 16],
}

pub fn parse_icon_rect_query(bytes: &[u8]) -> Option<IconRectQuery> {
    if bytes.len() < 40 {
        return None;
    }
    Some(IconRectQuery { corner: u32_at(bytes, 4), hwnd: u32_at(bytes, 16), uid: u32_at(bytes, 20), guid: guid_at(bytes, 24) })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrayEntry {
    /// Identificador propio, estable mientras el icono exista.
    pub id: u64,
    pub hwnd: u32,
    pub uid: u32,
    pub guid: [u8; 16],
    pub callback: u32,
    pub version: u32,
    pub tip: String,
    pub hidden: bool,
}

impl TrayEntry {
    fn matches(&self, hwnd: u32, uid: u32, guid: &[u8; 16]) -> bool {
        (*guid != [0u8; 16] && *guid == self.guid) || (hwnd != 0 && self.hwnd == hwnd && self.uid == uid)
    }
}

/// Volumen, red y batería de los servicios de bandeja de Windows: la barra ya los tiene.
pub fn shown_by_the_bar(guid: &[u8; 16]) -> bool {
    // {7820AE73…5-23E3-4229-82C1-E41CB67D5B9C}
    (0x73..=0x75).contains(&guid[0]) && guid[1..] == [0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C]
}

/// Resultado de aplicar un mensaje al modelo.
#[derive(Debug, Default, PartialEq)]
pub struct Applied {
    /// Lo que la bandeja responde al programa (el BOOL de `Shell_NotifyIcon`).
    pub accepted: bool,
    /// La lista visible cambió y hay que repintar.
    pub changed: bool,
    /// El icono `id` tiene imagen nueva (`hicon`; 0 = sin imagen).
    pub image: Option<(u64, u32)>,
    /// El icono `id` ya no existe.
    pub removed: Option<u64>,
}

#[derive(Default)]
pub struct TrayModel {
    entries: Vec<TrayEntry>,
    next_id: u64,
}

impl TrayModel {
    pub fn entries(&self) -> &[TrayEntry] {
        &self.entries
    }

    pub fn get(&self, id: u64) -> Option<&TrayEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn find(&self, hwnd: u32, uid: u32, guid: &[u8; 16]) -> Option<&TrayEntry> {
        self.entries.iter().find(|e| e.matches(hwnd, uid, guid))
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        self.entries.len() != before
    }

    pub fn apply(&mut self, m: &TrayMessage) -> Applied {
        let no_guid = m.guid == [0u8; 16];
        if m.hwnd == 0 && (no_guid || m.message == NIM_ADD) {
            return Applied::default();
        }
        let position = self.entries.iter().position(|e| e.matches(m.hwnd, m.uid, &m.guid));

        match m.message {
            NIM_ADD | NIM_MODIFY => {
                let existed = position.is_some();
                let index = match position {
                    Some(index) => index,
                    None => {
                        // Un MODIFY de un icono que no conocemos: se registró antes de que
                        // arrancáramos. Lo adoptamos con lo que traiga este mensaje.
                        if m.hwnd == 0 {
                            return Applied::default();
                        }
                        self.next_id += 1;
                        self.entries.push(TrayEntry {
                            id: self.next_id,
                            hwnd: m.hwnd,
                            uid: m.uid,
                            guid: [0u8; 16],
                            callback: 0,
                            version: 0,
                            tip: String::new(),
                            hidden: false,
                        });
                        self.entries.len() - 1
                    }
                };
                let entry = &mut self.entries[index];
                let before = (entry.tip.clone(), entry.hidden);
                if m.flags & NIF_STATE != 0 && m.state_mask & NIS_HIDDEN != 0 {
                    entry.hidden = m.state & NIS_HIDDEN != 0;
                }
                if m.flags & NIF_TIP != 0 && !m.tip.is_empty() {
                    entry.tip = m.tip.clone();
                }
                if m.flags & NIF_GUID != 0 {
                    entry.guid = m.guid;
                }
                if m.flags & NIF_MESSAGE != 0 {
                    entry.callback = m.callback;
                }
                if (1..=4).contains(&m.version) {
                    entry.version = m.version;
                }
                if m.hwnd != 0 {
                    entry.hwnd = m.hwnd;
                    entry.uid = m.uid;
                }
                let image = (m.flags & NIF_ICON != 0).then_some((entry.id, m.hicon));
                Applied {
                    accepted: existed || m.message == NIM_ADD,
                    changed: !existed || image.is_some() || before != (entry.tip.clone(), entry.hidden),
                    image,
                    removed: None,
                }
            }
            NIM_DELETE => match position {
                Some(index) => {
                    let entry = self.entries.remove(index);
                    Applied { accepted: true, changed: true, image: None, removed: Some(entry.id) }
                }
                None => Applied::default(),
            },
            NIM_SETVERSION => {
                if m.version > 4 {
                    return Applied::default();
                }
                if let Some(index) = position {
                    self.entries[index].version = m.version;
                }
                Applied { accepted: true, ..Default::default() }
            }
            NIM_SETFOCUS => Applied { accepted: true, ..Default::default() },
            _ => Applied::default(),
        }
    }
}

/// `wParam` y `lParam` del mensaje que recibe el dueño del icono. Desde la versión 4 el
/// ratón va en `wParam` y el identificador en la mitad alta de `lParam`; antes, al revés.
pub fn callback_params(version: u32, uid: u32, message: u32, x: i32, y: i32) -> (usize, isize) {
    if version > 3 {
        let point = (x as u16 as usize) | ((y as u16 as usize) << 16);
        let event = (message & 0xFFFF) | ((uid & 0xFFFF) << 16);
        (point, event as isize)
    } else {
        (uid as usize, message as isize)
    }
}

// ---------------------------------------------------------------------------
// Mensajes de barra acoplada (`SHAppBarMessage`)
// ---------------------------------------------------------------------------
//
// Llegan como `WM_COPYDATA` con `dwData = COPYDATA_APPBAR` y 64 bytes:
//
//   0  APPBARDATA de 40 bytes (cbSize, hWnd de 32 bits, uCallbackMessage, uEdge, rc, lParam)
//  40  dwMessage (ABM_*)
//  48  memoria compartida con el rectángulo de ida y vuelta, o 0 si el mensaje no devuelve nada
//  56  proceso en el que vale esa memoria: el de la ventana `Shell_TrayWnd` que recibe
//
// La memoria compartida guarda otra copia del APPBARDATA de 40 bytes.

const APPBAR_MESSAGE_SIZE: usize = 64;
const APPBAR_SHARED_AT: usize = 48;
const APPBAR_SHARED_PID_AT: usize = 56;

/// Tamaño del APPBARDATA que viaja en la memoria compartida.
pub const APPBAR_SHARED_SIZE: usize = 40;

/// Memoria compartida de un mensaje de barra acoplada y el proceso en el que vale.
/// `None` si el mensaje no tiene ese formato o no lleva memoria compartida.
pub fn appbar_shared(bytes: &[u8]) -> Option<(u64, u32)> {
    if bytes.len() != APPBAR_MESSAGE_SIZE {
        return None;
    }
    let shared = u64::from_le_bytes(bytes[APPBAR_SHARED_AT..APPBAR_SHARED_AT + 8].try_into().ok()?);
    let pid = u32::from_le_bytes(bytes[APPBAR_SHARED_PID_AT..APPBAR_SHARED_PID_AT + 4].try_into().ok()?);
    (shared != 0).then_some((shared, pid))
}

/// Una petición de barra acoplada ya leída.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppbarRequest {
    /// `ABM_*`.
    pub message: u32,
    pub hwnd: u32,
    pub callback: u32,
    pub edge: u32,
    pub rect: [i32; 4],
    pub param: i64,
}

pub fn parse_appbar(bytes: &[u8]) -> Option<AppbarRequest> {
    if bytes.len() != APPBAR_MESSAGE_SIZE {
        return None;
    }
    Some(AppbarRequest { message: u32_at(bytes, 40), ..parse_appbar_data(bytes) })
}

/// Lo que hay dentro del APPBARDATA de 40 bytes, venga en el mensaje o en la memoria compartida.
fn parse_appbar_data(bytes: &[u8]) -> AppbarRequest {
    let side = |i: usize| u32_at(bytes, 16 + i * 4) as i32;
    AppbarRequest {
        message: 0,
        hwnd: u32_at(bytes, 4),
        callback: u32_at(bytes, 8),
        edge: u32_at(bytes, 12),
        rect: [side(0), side(1), side(2), side(3)],
        param: (u32_at(bytes, 32) as u64 | (u32_at(bytes, 36) as u64) << 32) as i64,
    }
}

/// Escribe la respuesta (borde y rectángulo) sobre el APPBARDATA de la memoria compartida.
pub fn write_appbar_answer(shared: &mut [u8], edge: u32, rect: [i32; 4]) {
    if shared.len() < APPBAR_SHARED_SIZE {
        return;
    }
    shared[12..16].copy_from_slice(&edge.to_le_bytes());
    for (i, side) in rect.iter().enumerate() {
        shared[16 + i * 4..20 + i * 4].copy_from_slice(&side.to_le_bytes());
    }
}

/// El mismo mensaje apuntando a otra memoria compartida, válida en el proceso `pid`.
pub fn appbar_with_shared(bytes: &[u8], shared: u64, pid: u32) -> Vec<u8> {
    let mut message = bytes.to_vec();
    if message.len() == APPBAR_MESSAGE_SIZE {
        message[APPBAR_SHARED_AT..APPBAR_SHARED_AT + 8].copy_from_slice(&shared.to_le_bytes());
        message[APPBAR_SHARED_PID_AT..APPBAR_SHARED_PID_AT + 4].copy_from_slice(&pid.to_le_bytes());
    }
    message
}

#[cfg(test)]
mod appbar_tests {
    use super::*;

    #[test]
    fn knows_the_icons_the_bar_already_has() {
        let guid = |first: u8| [first, 0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C];
        assert!(shown_by_the_bar(&guid(0x73)) && shown_by_the_bar(&guid(0x75)));
        // Quitar hardware con seguridad, y los que no llevan identificador.
        assert!(!shown_by_the_bar(&guid(0x78)) && !shown_by_the_bar(&[0; 16]));
    }

    /// ABM_QUERYPOS tal como lo manda shell32 (capturado en Windows 11).
    fn sample(shared: u64, pid: u32) -> Vec<u8> {
        let mut m = vec![0u8; 64];
        m[0..4].copy_from_slice(&40u32.to_le_bytes());
        m[4..8].copy_from_slice(&0x0009_001au32.to_le_bytes());
        m[12..16].copy_from_slice(&1u32.to_le_bytes());
        m[40..44].copy_from_slice(&2u32.to_le_bytes());
        m[48..56].copy_from_slice(&shared.to_le_bytes());
        m[56..60].copy_from_slice(&pid.to_le_bytes());
        m
    }

    #[test]
    fn reads_and_replaces_the_shared_memory() {
        let message = sample(0x1e7_c26a_ce90, 3996);
        assert_eq!(appbar_shared(&message), Some((0x1e7_c26a_ce90, 3996)));

        let patched = appbar_with_shared(&message, 0xc0cc, 8968);
        assert_eq!(appbar_shared(&patched), Some((0xc0cc, 8968)));
        // El resto del mensaje no cambia.
        assert_eq!(patched[..48], message[..48]);
        assert_eq!(patched[60..], message[60..]);
    }

    #[test]
    fn reads_a_request_and_writes_the_answer() {
        let mut message = sample(0xc0cc, 3996);
        message[8..12].copy_from_slice(&0x8001u32.to_le_bytes());
        for (i, side) in [-10i32, 0, 1920, 30].iter().enumerate() {
            message[16 + i * 4..20 + i * 4].copy_from_slice(&side.to_le_bytes());
        }
        message[32..40].copy_from_slice(&(-1i64).to_le_bytes());
        let request = parse_appbar(&message).unwrap();
        assert_eq!(request, AppbarRequest { message: 2, hwnd: 0x0009_001a, callback: 0x8001, edge: 1, rect: [-10, 0, 1920, 30], param: -1 });
        assert_eq!(parse_appbar(&message[..63]), None);

        let mut shared = message[..APPBAR_SHARED_SIZE].to_vec();
        write_appbar_answer(&mut shared, 3, [-5, 44, 1900, 74]);
        let answer = parse_appbar_data(&shared);
        assert_eq!((answer.hwnd, answer.edge, answer.rect, answer.param), (0x0009_001a, 3, [-5, 44, 1900, 74], -1));
        write_appbar_answer(&mut shared[..10], 0, [0; 4]);
    }

    #[test]
    fn ignores_messages_without_shared_memory_or_of_another_size() {
        // ABM_NEW, ABM_REMOVE, ABM_GETSTATE… no devuelven rectángulo.
        assert_eq!(appbar_shared(&sample(0, 3996)), None);
        assert_eq!(appbar_shared(&sample(0xc0cc, 8968)[..48]), None);
        assert_eq!(appbar_with_shared(&[1, 2, 3], 7, 7), vec![1, 2, 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL_LEN: usize = HEADER + 956;

    fn put_u32(buf: &mut [u8], offset: usize, value: u32) {
        buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn message(kind: u32, hwnd: u32, uid: u32, flags: u32, tip: &str) -> Vec<u8> {
        let mut buf = vec![0u8; FULL_LEN];
        put_u32(&mut buf, 0, 0x3475_3423);
        put_u32(&mut buf, 4, kind);
        put_u32(&mut buf, HEADER, 956);
        put_u32(&mut buf, OFF_HWND, hwnd);
        put_u32(&mut buf, OFF_UID, uid);
        put_u32(&mut buf, OFF_FLAGS, flags);
        put_u32(&mut buf, OFF_CALLBACK, 0x8001);
        put_u32(&mut buf, OFF_HICON, 0x00AB_CDEF);
        for (i, unit) in tip.encode_utf16().take(TIP_CHARS - 1).enumerate() {
            buf[OFF_TIP + i * 2..OFF_TIP + i * 2 + 2].copy_from_slice(&unit.to_le_bytes());
        }
        buf
    }

    #[test]
    fn reads_a_balloon() {
        let mut bytes = message(NIM_MODIFY, 0x1234, 7, NIF_INFO, "");
        let put = |buf: &mut Vec<u8>, offset: usize, text: &str| {
            for (i, unit) in text.encode_utf16().enumerate() {
                buf[offset + i * 2..offset + i * 2 + 2].copy_from_slice(&unit.to_le_bytes());
            }
        };
        put(&mut bytes, OFF_INFO, "La copia de seguridad ha terminado");
        put(&mut bytes, OFF_INFO_TITLE, "Copias");
        let m = parse_tray_data(&bytes).unwrap();
        assert_eq!((m.info.as_str(), m.info_title.as_str()), ("La copia de seguridad ha terminado", "Copias"));
        // El título no pisa el número de versión, que va justo antes.
        assert_eq!(m.version, 0);
    }

    #[test]
    fn parses_an_add_message() {
        let bytes = message(NIM_ADD, 0x1234, 7, NIF_MESSAGE | NIF_ICON | NIF_TIP, "Sincronización al día");
        let m = parse_tray_data(&bytes).unwrap();
        assert_eq!((m.message, m.hwnd, m.uid, m.callback, m.hicon), (NIM_ADD, 0x1234, 7, 0x8001, 0x00AB_CDEF));
        assert_eq!(m.tip, "Sincronización al día");
        assert!(parse_tray_data(&bytes[..20]).is_none());
        // Un mensaje recortado sigue identificando el icono; lo que falta queda a cero.
        let short = parse_tray_data(&bytes[..MIN_LEN + 10]).unwrap();
        assert_eq!((short.hwnd, short.uid, short.version), (0x1234, 7, 0));
    }

    #[test]
    fn icon_lifecycle() {
        let mut model = TrayModel::default();
        let add = parse_tray_data(&message(NIM_ADD, 10, 1, NIF_MESSAGE | NIF_ICON | NIF_TIP, "Uno")).unwrap();
        let applied = model.apply(&add);
        assert!(applied.accepted && applied.changed);
        let id = model.entries()[0].id;
        assert_eq!(applied.image, Some((id, 0x00AB_CDEF)));

        // Repetir el ADD (pasa tras "TaskbarCreated") no duplica.
        assert!(model.apply(&add).accepted);
        assert_eq!(model.entries().len(), 1);

        let mut modify = parse_tray_data(&message(NIM_MODIFY, 10, 1, NIF_TIP, "Dos")).unwrap();
        let applied = model.apply(&modify);
        assert!(applied.accepted && applied.changed && applied.image.is_none());
        assert_eq!(model.get(id).unwrap().tip, "Dos");

        // El mismo texto otra vez no pide repintar.
        assert!(!model.apply(&modify).changed);

        modify.flags = NIF_STATE;
        modify.state = 1;
        modify.state_mask = 1;
        model.apply(&modify);
        assert!(model.get(id).unwrap().hidden);

        let delete = parse_tray_data(&message(NIM_DELETE, 10, 1, 0, "")).unwrap();
        assert_eq!(model.apply(&delete).removed, Some(id));
        assert!(model.entries().is_empty());
        assert!(!model.apply(&delete).accepted);
    }

    #[test]
    fn unknown_icon_is_adopted_on_modify_and_matched_by_guid() {
        let mut model = TrayModel::default();
        let mut modify = parse_tray_data(&message(NIM_MODIFY, 20, 3, NIF_TIP | NIF_GUID, "Antiguo")).unwrap();
        modify.guid = [9u8; 16];
        let applied = model.apply(&modify);
        assert!(!applied.accepted && applied.changed);
        assert_eq!(model.entries().len(), 1);

        // Mismo GUID desde otra ventana: sigue siendo el mismo icono.
        modify.hwnd = 21;
        assert!(model.apply(&modify).accepted);
        assert_eq!(model.entries().len(), 1);
        assert_eq!(model.entries()[0].hwnd, 21);

        // Sin ventana y sin GUID no hay a quién avisar: se ignora.
        let orphan = parse_tray_data(&message(NIM_ADD, 0, 1, NIF_TIP, "x")).unwrap();
        assert_eq!(model.apply(&orphan), Applied::default());
    }

    #[test]
    fn version_changes_how_clicks_are_delivered() {
        let mut model = TrayModel::default();
        model.apply(&parse_tray_data(&message(NIM_ADD, 30, 5, NIF_MESSAGE, "")).unwrap());
        let mut set = parse_tray_data(&message(NIM_SETVERSION, 30, 5, 0, "")).unwrap();
        set.version = 4;
        assert!(model.apply(&set).accepted);
        assert_eq!(model.entries()[0].version, 4);
        set.version = 9;
        assert!(!model.apply(&set).accepted);

        assert_eq!(callback_params(0, 5, WM_LBUTTONUP, 100, 200), (5, WM_LBUTTONUP as isize));
        let (wparam, lparam) = callback_params(4, 5, WM_CONTEXTMENU, 100, 200);
        assert_eq!(wparam, 100 | (200 << 16));
        assert_eq!(lparam, (WM_CONTEXTMENU | (5 << 16)) as isize);
        // Coordenadas negativas (monitor a la izquierda del principal) caben en 16 bits con signo.
        let (wparam, _) = callback_params(4, 5, WM_LBUTTONUP, -10, 20);
        assert_eq!(wparam as u16 as i16, -10);
    }

    #[test]
    fn rect_query() {
        let mut buf = vec![0u8; 40];
        put_u32(&mut buf, 4, 2);
        put_u32(&mut buf, 16, 77);
        put_u32(&mut buf, 20, 3);
        let q = parse_icon_rect_query(&buf).unwrap();
        assert_eq!((q.corner, q.hwnd, q.uid), (2, 77, 3));
        assert!(parse_icon_rect_query(&buf[..30]).is_none());
    }
}
