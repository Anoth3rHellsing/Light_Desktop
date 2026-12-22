//! Lo que en la barra de Windows vive en "ajustes rápidos" y sin Explorer no existe: el volumen
//! del dispositivo de salida y el estado de la red.

use super::*;
use crate::platform::{Network, Volume};
use std::cell::RefCell;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::Networking::NetworkListManager::{INetworkListManager, NetworkListManager};

/// Cada cuánto se vuelve a preguntar cuál es el dispositivo de salida (puede cambiar: auriculares).
const ENDPOINT_TTL: Duration = Duration::from_secs(4);

thread_local! {
    // Los objetos COM son del hilo que los crea: uno por hilo (el de sondeo lee, la interfaz cambia).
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

/// Volumen y silencio del dispositivo de salida. `None` si el equipo no tiene ninguno.
pub fn volume() -> Option<Volume> {
    with_endpoint(|endpoint| unsafe { Ok(Volume { level: endpoint.GetMasterVolumeLevelScalar()?.clamp(0.0, 1.0), muted: endpoint.GetMute()?.as_bool() }) })
}

pub fn set_volume(level: f32) -> bool {
    with_endpoint(|endpoint| unsafe { endpoint.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null()) }).is_some()
}

pub fn set_muted(muted: bool) -> bool {
    with_endpoint(|endpoint| unsafe { endpoint.SetMute(muted, std::ptr::null()) }).is_some()
}

/// ¿Hay red, y sale a internet? Es lo que Windows cree, lo mismo que enseña su icono.
pub fn network() -> Network {
    NETWORK.with(|cell| {
        let mut cached = cell.borrow_mut();
        if cached.is_none() {
            com_init();
            *cached = unsafe { CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok() };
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
