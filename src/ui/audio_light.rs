//! Aurora musical. El dispositivo de salida entrega un único nivel de pico.
//! No se abren flujos de audio, ni se guardan muestras ni se toca el micrófono.

use super::wallpaper::hash;
use crate::config::{Config, WallpaperStyle};
use crate::state::Shared;
use crate::theme;
use eframe::egui::{vec2, Color32, Mesh, Painter, Pos2, Rect, Shape, Vec2};
use std::sync::Arc;

#[derive(Clone, Copy, Default)]
struct Pulse {
    light: f32,
    spark: f32,
}

#[cfg(any(windows, test))]
#[derive(Default)]
struct Envelope {
    slow: f32,
    pulse: Pulse,
}

#[cfg(any(windows, test))]
impl Envelope {
    // La luz acompaña el volumen. Las estrellas responden a los ataques, no se
    // mantienen encendidas a máxima intensidad durante una nota larga.
    fn sample(&mut self, peak: f32, dt: f32) -> Pulse {
        let level = if peak.is_finite() { (peak.clamp(0.0, 1.0) - 0.003).max(0.0).sqrt() } else { 0.0 };
        let dt = dt.clamp(0.001, 0.3);
        let rate = if level > self.pulse.light { 13.0 } else { 3.5 };
        self.pulse.light += (level - self.pulse.light) * (1.0 - (-dt * rate).exp());
        let rise = ((level - self.slow - 0.04) * 2.3).clamp(0.0, 1.0);
        self.pulse.spark = (self.pulse.spark * (-dt * 5.6).exp()).max(rise);
        self.slow += (level - self.slow) * (1.0 - (-dt * 3.1).exp());
        self.pulse
    }
}

#[cfg(windows)]
mod meter {
    use super::{Envelope, Pulse};
    use parking_lot::Mutex;
    use std::sync::{mpsc, OnceLock};
    use std::time::{Duration, Instant};
    use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};

    // Un medidor para todas las pantallas. Los objetos COM nunca salen de este hilo.
    // Al tapar o parar el fondo dejan de llegar peticiones y el hilo se duerme.
    const ACTIVE: Duration = Duration::from_millis(320);
    static LIGHT: Mutex<Option<(Instant, Pulse)>> = Mutex::new(None);
    static REQUEST: OnceLock<Option<mpsc::SyncSender<Instant>>> = OnceLock::new();

    fn output() -> windows::core::Result<(IAudioMeterInformation, IAudioEndpointVolume)> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let out = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            Ok((out.Activate(CLSCTX_ALL, None)?, out.Activate(CLSCTX_ALL, None)?))
        }
    }

    fn listen(requests: mpsc::Receiver<Instant>) {
        if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() { return; }
        let mut env = Envelope::default();
        let mut last = Instant::now();
        while let Ok(mut requested) = requests.recv() {
            if requested.elapsed() >= ACTIVE { continue; }
            let generation = crate::platform::output_turn();
            let Ok((meter, volume)) = output() else {
                std::thread::sleep(Duration::from_secs(3));
                continue;
            };
            let opened = Instant::now();
            // Al renovar el dispositivo conservamos la envolvente. Si hubo una
            // pausa real, descartamos por completo la luz de la canción anterior.
            if last.elapsed() > ACTIVE { env = Envelope::default(); }
            let mut check_volume = opened;
            let mut muted = false;
            while requested.elapsed() < ACTIVE && generation == crate::platform::output_turn()
                && opened.elapsed() < Duration::from_secs(15) {
                let now = Instant::now();
                if now >= check_volume {
                    muted = unsafe { volume.GetMute() }.is_ok_and(|m| m.as_bool());
                    check_volume = now + Duration::from_millis(200);
                }
                let Ok(peak) = (unsafe { meter.GetPeakValue() }) else {
                    *LIGHT.lock() = None;
                    std::thread::sleep(Duration::from_secs(1));
                    break;
                };
                let pulse = env.sample(if muted { 0.0 } else { peak }, now.duration_since(last).as_secs_f32());
                *LIGHT.lock() = Some((now, pulse));
                last = now;
                std::thread::sleep(Duration::from_millis(33));
                if let Ok(t) = requests.try_recv() { requested = t; }
            }
        }
        unsafe { CoUninitialize() };
    }

    pub(super) fn current() -> Pulse {
        let sender = REQUEST.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel(1);
            std::thread::Builder::new().name("ld-aurora".into()).spawn(move || listen(rx)).ok()?;
            Some(tx)
        });
        if let Some(tx) = sender { let _ = tx.try_send(Instant::now()); }
        LIGHT.lock().as_ref().filter(|(t, _)| t.elapsed() < ACTIVE).map_or(Pulse::default(), |(_, p)| *p)
    }
}

// Abanico radial: todos los halos y destellos comparten una malla.
fn glow(mesh: &mut Mesh, at: Pos2, size: Vec2, color: Color32, spokes: &[Vec2]) {
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(at, color);
    for &d in spokes {
        mesh.colored_vertex(at + vec2(size.x * d.x, size.y * d.y), Color32::TRANSPARENT);
    }
    for i in 0..spokes.len() as u32 {
        mesh.add_triangle(base, base + 1 + i, base + 1 + (i + 1) % spokes.len() as u32);
    }
}

fn draw(p: &Painter, rect: Rect, pulse: Pulse, t: f32, accent: Color32) {
    if pulse.light.max(pulse.spark) < 0.012 { return; }
    let colors = [accent, Color32::from_rgb(94, 227, 255), Color32::from_rgb(255, 151, 210),
        Color32::from_rgb(255, 206, 127), Color32::from_rgb(166, 133, 255)];
    let mut mesh = Mesh::default();
    let n = ((rect.width() * rect.height() / 34_000.0) as u32).clamp(18, 72);
    let ring: [Vec2; 16] = std::array::from_fn(|i| Vec2::angled(std::f32::consts::TAU * i as f32 / 16.0));
    let star: [Vec2; 8] = std::array::from_fn(|i| ring[i * 2] * if i % 2 == 0 { 1.0 } else { 0.24 });
    mesh.vertices.reserve(51 + n as usize * 26);
    mesh.indices.reserve(144 + n as usize * 72);
    let center_y = |x: f32| rect.height() * (0.48 + 0.13 * (x * 5.6 + t * 0.18).sin());
    for i in 0..3 {
        let x = 0.21 + i as f32 * 0.29 + 0.06 * (t * 0.23 + i as f32).cos();
        let pos = rect.min + vec2(x * rect.width(), center_y(x));
        let radii = vec2(rect.width() * 0.30, rect.height() * (0.27 + pulse.light * 0.12));
        glow(&mut mesh, pos, radii, theme::alpha(colors[i], 0.19 * pulse.light + 0.05 * pulse.spark), &ring);
    }
    for i in 0..n {
        let phase = hash(i * 5) * std::f32::consts::TAU;
        let x = 0.06 + 0.88 * hash(i * 5 + 1) + 0.03 * (t * 0.17 + phase).cos();
        let y = center_y(x) + rect.height() * ((hash(i * 5 + 2) - 0.5) * 0.48 + 0.04 * (t * 0.27 + phase).sin());
        let pos = rect.min + vec2(x * rect.width(), y);
        let twinkle = (0.5 + 0.5 * (phase + t * (0.8 + hash(i * 5 + 3))).cos()).powi(3);
        let strength = (pulse.light * 0.46 + pulse.spark * 0.54) * (0.17 + 0.83 * twinkle);
        if strength < 0.045 { continue; }
        let color = colors[i as usize % colors.len()];
        let radius = 1.5 + strength * (3.0 + hash(i * 5 + 4) * 7.0);
        glow(&mut mesh, pos, Vec2::splat(radius * 3.5), theme::alpha(color, strength * 0.65), &ring);
        glow(&mut mesh, pos, vec2(radius, radius * 1.48), theme::alpha(theme::mix(color, Color32::WHITE, 0.63), (strength * 2.4).min(1.0)), &star);
    }
    p.add(Shape::mesh(mesh));
}

/// El reloj y la cadencia son los del fondo. El medidor nunca pide un repintado.
pub fn paint(p: &Painter, rect: Rect, shared: &Arc<Shared>, cfg: &Config, moving: bool, time: f64) {
    if !moving || cfg.desktop.wallpaper != WallpaperStyle::Aurora || !cfg.desktop.music_light
        || !cfg.motion || !theme::motion() || theme::high_contrast() || theme::still() {
        return;
    }
    shared.media.listen(shared);
    if !shared.media.sounding() { return; }
    #[cfg(windows)]
    let pulse = meter::current();
    #[cfg(not(windows))]
    let pulse = Pulse::default();
    draw(p, rect, pulse, time as f32, theme::accent(cfg.accent));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attacks_glitter_and_a_held_note_settles() {
        let mut env = Envelope::default();
        let onset = env.sample(0.60, 0.033);
        assert!(onset.spark > 0.8 && onset.light > 0.0);
        for _ in 0..90 { env.sample(0.60, 0.033); }
        assert!(env.pulse.spark < 0.01 && env.pulse.light > 0.7);
        for _ in 0..90 { env.sample(0.0, 0.033); }
        assert!(env.pulse.light < 0.001 && env.pulse.spark < 0.001);
    }

    #[test]
    fn silence_and_invalid_peaks_cannot_light_the_wallpaper() {
        let mut env = Envelope::default();
        for peak in [0.0, 0.001, -0.01, f32::NAN, f32::INFINITY] {
            let p = env.sample(peak, 0.1);
            assert_eq!((p.light, p.spark), (0.0, 0.0));
        }
    }

    #[test]
    fn a_soft_passage_followed_by_a_peak_triggers_a_second_burst() {
        let mut env = Envelope::default();
        for _ in 0..60 { env.sample(0.08, 0.033); }
        let before = env.pulse;
        let peak = env.sample(0.90, 0.033);
        assert!(before.spark < 0.01 && peak.spark > 0.9);
        assert!(peak.light > before.light);
        assert!(env.sample(0.0, 0.033).spark < peak.spark);
    }
}
