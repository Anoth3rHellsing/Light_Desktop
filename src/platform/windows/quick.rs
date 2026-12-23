//! Lo que en la barra de Windows vive en "ajustes rápidos" y sin Explorer no existe: el volumen
//! del dispositivo de salida y el estado de la red.

use super::*;
use crate::platform::{Network, Volume};
use std::cell::RefCell;
use windows::core::implement;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
};
use windows::Win32::Networking::NetworkListManager::{INetworkListManager, INetworkListManagerEvents, INetworkListManagerEvents_Impl, NetworkListManager, NLM_CONNECTIVITY};

/// Cada cuánto se vuelve a preguntar cuál es el dispositivo de salida (puede cambiar: auriculares).
const ENDPOINT_TTL: Duration = Duration::from_secs(4);

thread_local! {
    // Los objetos COM son del hilo que los crea: uno por hilo (el de ventanas lee, la interfaz cambia).
    static ENDPOINT: RefCell<Option<(Instant, IAudioEndpointVolume)>> = const { RefCell::new(None) };
    static NETWORK: RefCell<Option<INetworkListManager>> = const { RefCell::new(None) };
}

unsafe fn open_endpoint() -> Option<IAudioEndpointVolume> {
    com_init();
    let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
    device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
}

/// Ejecuta `f` con el control de volumen del dispositivo de salida por defecto, si hay alguno.
fn with_endpoint<T>(f: impl FnOnce(&IAudioEndpointVolume) -> windows::core::Result<T>) -> Option<T> {
    ENDPOINT.with(|cell| {
        let mut cached = cell.borrow_mut();
        if cached.as_ref().map_or(true, |(at, _)| at.elapsed() > ENDPOINT_TTL) {
            *cached = unsafe { open_endpoint() }.map(|endpoint| (Instant::now(), endpoint));
        }
        let result = f(&cached.as_ref()?.1);
        if result.is_err() {
            // El dispositivo se ha ido (se desenchufó): la próxima vez se busca otro.
            *cached = None;
        }
        result.ok()
    })
}

pub fn set_volume(level: f32) -> bool {
    with_endpoint(|endpoint| unsafe { endpoint.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null()) }).is_some()
}

pub fn set_muted(muted: bool) -> bool {
    with_endpoint(|endpoint| unsafe { endpoint.SetMute(muted, std::ptr::null()) }).is_some()
}

/// ¿Hay red, y sale a internet? Es lo que Windows cree, lo mismo que enseña su icono. La llama el
/// hilo de ventanas, que desde la primera vez recibe un aviso si cambia (`notice::NETWORK`).
pub fn network() -> Network {
    NETWORK.with(|cell| {
        let mut cached = cell.borrow_mut();
        if cached.is_none() {
            com_init();
            *cached = unsafe { CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok() };
            if let Some(manager) = cached.as_ref() {
                unsafe { hear_network(manager) };
            }
        }
        let Some(manager) = cached.as_ref() else { return Network::Unknown };
        match unsafe { (manager.IsConnected(), manager.IsConnectedToInternet()) } {
            (_, Ok(internet)) if internet.as_bool() => Network::Internet,
            (Ok(connected), Ok(_)) if connected.as_bool() => Network::Local,
            (Ok(_), Ok(_)) => Network::Offline,
            _ => {
                *cached = None;
                Network::Unknown
            }
        }
    })
}

/// La pantalla de sonido y la de red de la Configuración de Windows.
pub fn open_sound_settings() -> bool {
    open_settings("ms-settings:sound")
}

pub fn open_network_settings() -> bool {
    open_settings("ms-settings:network")
}

// ---------------------------------------------------------------------------
// Avisos: en vez de preguntar el volumen y la red cada poco, Windows dice cuándo cambian
// ---------------------------------------------------------------------------

/// Sube cada vez que cambia el dispositivo de salida.
static OUTPUT: AtomicU32 = AtomicU32::new(0);

/// De qué ha aceptado avisar Windows (`notice::SOUND` y `notice::NETWORK`), para diagnóstico.
static HEARS: AtomicU32 = AtomicU32::new(0);

pub fn quick_hears() -> u32 {
    HEARS.load(Ordering::Relaxed)
}

#[implement(IAudioEndpointVolumeCallback)]
struct LevelChanged;

impl IAudioEndpointVolumeCallback_Impl for LevelChanged_Impl {
    fn OnNotify(&self, _data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        notice(crate::platform::notice::SOUND);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct OutputChanged;

#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for OutputChanged_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _id: &PCWSTR) -> windows::core::Result<()> {
        if flow == eRender && role == eMultimedia {
            OUTPUT.fetch_add(1, Ordering::Relaxed);
            notice(crate::platform::notice::SOUND);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _id: &PCWSTR, _key: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

#[implement(INetworkListManagerEvents)]
struct NetworkChanged;

impl INetworkListManagerEvents_Impl for NetworkChanged_Impl {
    fn ConnectivityChanged(&self, _now: NLM_CONNECTIVITY) -> windows::core::Result<()> {
        notice(crate::platform::notice::NETWORK);
        Ok(())
    }
}

/// El dispositivo de salida que se escucha.
struct Heard {
    output: u32,
    since: Instant,
    endpoint: Option<(IAudioEndpointVolume, IAudioEndpointVolumeCallback)>,
}

impl Heard {
    unsafe fn open(output: u32) -> Heard {
        let endpoint = open_endpoint().map(|endpoint| {
            let callback: IAudioEndpointVolumeCallback = LevelChanged.into();
            // Si no se deja escuchar, el volumen se sigue leyendo en cada repaso.
            let _ = endpoint.RegisterControlChangeNotify(&callback);
            (endpoint, callback)
        });
        Heard { output, since: Instant::now(), endpoint }
    }
}

impl Drop for Heard {
    fn drop(&mut self) {
        if let Some((endpoint, callback)) = &self.endpoint {
            // Un dispositivo que ya no está puede fallar aquí: da igual, tampoco avisará.
            let _ = unsafe { endpoint.UnregisterControlChangeNotify(callback) };
        }
    }
}

thread_local! {
    static HEARD: RefCell<Option<Heard>> = const { RefCell::new(None) };
}

/// Pide que se avise al cambiar de dispositivo de salida.
unsafe fn hear_output() {
    com_init();
    let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return };
    let client: IMMNotificationClient = OutputChanged.into();
    if enumerator.RegisterEndpointNotificationCallback(&client).is_ok() {
        // Vive lo que el programa: ni el objeto ni la suscripción se sueltan.
        std::mem::forget((enumerator, client));
        HEARS.fetch_or(crate::platform::notice::SOUND, Ordering::Relaxed);
    }
}

/// Pide que se avise de los cambios de red. Los avisos llegan como mensajes al hilo que lo pide.
unsafe fn hear_network(manager: &INetworkListManager) {
    let Ok(points) = manager.cast::<IConnectionPointContainer>() else { return };
    let Ok(point) = points.FindConnectionPoint(&INetworkListManagerEvents::IID) else { return };
    let events: INetworkListManagerEvents = NetworkChanged.into();
    if point.Advise(&events).is_ok() {
        std::mem::forget((point, events));
        HEARS.fetch_or(crate::platform::notice::NETWORK, Ordering::Relaxed);
    }
}

/// Cuántas veces ha dicho Windows que la salida de sonido es otra.
pub fn output_turn() -> u32 {
    OUTPUT.load(Ordering::Relaxed)
}

/// Volumen y silencio del dispositivo de salida. `None` si el equipo no tiene ninguno. La llama solo
/// el hilo de ventanas: el dispositivo se deja abierto, avisa cuando cambia (`notice::SOUND`) y no
/// se busca otro hasta que Windows dice que lo hay.
pub fn volume() -> Option<Volume> {
    HEARD.with(|cell| unsafe {
        let mut heard = cell.borrow_mut();
        let output = OUTPUT.load(Ordering::Relaxed);
        // Sin ninguno se insiste: al iniciar sesión el servicio de sonido puede llegar tarde.
        let missing = |heard: &Heard| heard.endpoint.is_none() && heard.since.elapsed() >= ENDPOINT_TTL;
        if heard.as_ref().is_none_or(|heard| heard.output != output || missing(heard)) {
            if heard.is_none() {
                hear_output();
            }
            *heard = Some(Heard::open(output));
        }
        let current = heard.as_mut()?;
        let endpoint = current.endpoint.as_ref().map(|(endpoint, _)| endpoint)?;
        let read = endpoint.GetMasterVolumeLevelScalar().and_then(|level| Ok(Volume { level: level.clamp(0.0, 1.0), muted: endpoint.GetMute()?.as_bool() }));
        if read.is_err() {
            // Se ha ido: dentro de un rato se busca otro.
            current.endpoint = None;
        }
        read.ok()
    })
}
