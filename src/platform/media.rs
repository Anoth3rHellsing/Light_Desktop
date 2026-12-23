//! Lo que se está reproduciendo y cuánto suena cada aplicación: lo que no depende de Windows.
//!
//! Es privado: no se escribe en disco ni sale por el servidor local.

use std::sync::Arc;
use std::time::{Duration, Instant};

/// La aplicación que está sonando.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Player {
    pub name: String,
    /// Con qué pedir su icono; vacío si Windows no sabe cuál es.
    pub icon: String,
    /// Cómo se presenta ella ante Windows: a veces, el nombre de su programa.
    pub id: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playing {
    pub player: Player,
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Cover>>,
    /// Suena; si no, está en pausa.
    pub on: bool,
    pub timeline: Option<Timeline>,
    pub can: Can,
}

/// Las órdenes que acepta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Can {
    pub toggle: bool,
    pub next: bool,
    pub previous: bool,
    pub seek: bool,
}

/// Por dónde iba en un momento dado: lo de después se calcula, sin volver a preguntar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timeline {
    pub at: Duration,
    pub taken: Instant,
    pub length: Duration,
    pub rate: f64,
}

/// Más largo que esto es una emisión en directo: no hay final hacia el que avanzar.
const LONGEST: Duration = Duration::from_secs(24 * 3600);

impl Timeline {
    /// `None` si no hay un final conocido.
    pub fn new(at: Duration, taken: Instant, length: Duration, rate: f64) -> Option<Timeline> {
        let rate = if rate.is_finite() && rate > 0.0 { rate.min(16.0) } else { 1.0 };
        (length >= Duration::from_secs(1) && length <= LONGEST).then_some(Timeline { at: at.min(length), taken, length, rate })
    }

    pub fn position(&self, on: bool, now: Instant) -> Duration {
        let gone = if on { now.saturating_duration_since(self.taken).mul_f64(self.rate) } else { Duration::ZERO };
        (self.at + gone).min(self.length)
    }

    /// Se ha parado o reanudado sin que el reproductor diga por dónde va: sigue desde donde estaba.
    pub fn turned(&self, was_on: bool, now: Instant) -> Timeline {
        Timeline { at: self.position(was_on, now), taken: now, ..*self }
    }

    pub fn fraction(&self, on: bool, now: Instant) -> f32 {
        (self.position(on, now).as_secs_f64() / self.length.as_secs_f64()) as f32
    }
}

/// Lo que se tarda en creer a Windows después de una orden: hasta entonces puede contar lo de antes.
pub const SETTLE: Duration = Duration::from_millis(1500);

impl Playing {
    /// Lo recién leído, sin deshacer lo que se acaba de ordenar sobre `shown`.
    pub fn obeying(mut self, shown: &Playing) -> Playing {
        if self.player.id == shown.player.id && self.title == shown.title {
            self.on = shown.on;
            if self.timeline.is_some() && shown.timeline.is_some() {
                self.timeline = shown.timeline;
            }
        }
        self
    }

    /// ¿Se vería igual? Los reproductores cuentan por dónde van cada pocos segundos: si es por donde
    /// ya se calculaba, no hay nada que repintar.
    pub fn looks_like(&self, other: &Playing, now: Instant) -> bool {
        let near = match (&self.timeline, &other.timeline) {
            (Some(a), Some(b)) => a.length == b.length && a.rate == b.rate && a.position(self.on, now).abs_diff(b.position(other.on, now)) < Duration::from_millis(1500),
            (None, None) => true,
            _ => false,
        };
        near && self.on == other.on && self.can == other.can && self.title == other.title && self.artist == other.artist && self.player == other.player && self.cover == other.cover
    }
}

/// Lo que despierta a quien sigue la reproducción.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaNews {
    /// Hay reproductores nuevos, o alguno se ha ido.
    Sessions,
    Track,
    State,
    Timeline,
    /// Volver a leerlo todo.
    Refresh,
    Order(MediaOrder),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaOrder {
    Play,
    Pause,
    Next,
    Previous,
    Seek(Duration),
}

/// Entre varios reproductores (`(suena, es el que Windows tiene por principal)`), cuál se enseña.
pub fn choose(players: &[(bool, bool)]) -> Option<usize> {
    let main = players.iter().position(|(_, main)| *main);
    main.filter(|i| players[*i].0).or_else(|| players.iter().position(|(on, _)| *on)).or(main).or(if players.is_empty() { None } else { Some(0) })
}

// ---------------------------------------------------------------------------
// La carátula
// ---------------------------------------------------------------------------

/// Cuadrada, en RGBA. Se guarda ya pequeña: la original puede ocupar cien veces más.
#[derive(Clone)]
pub struct Cover {
    pub side: u32,
    pub rgba: Vec<u8>,
    /// La misma en `GLOW` × `GLOW`: el color que da al fondo.
    pub glow: Vec<u8>,
    id: u64,
}

impl PartialEq for Cover {
    fn eq(&self, other: &Cover) -> bool {
        self.id == other.id
    }
}

impl std::fmt::Debug for Cover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cover({}×{0})", self.side)
    }
}

impl Cover {
    /// El doble de lo que ocupa dibujada, para pantallas de mucha densidad.
    pub const SIDE: u32 = 152;
    pub const GLOW: u32 = 4;
    /// Lo que se acepta leer de un reproductor.
    pub const MOST_BYTES: u64 = 8 * 1024 * 1024;
    const MOST_SIDE: u32 = 5000;

    /// `None` si no es una imagen, está rota o es descomunal: la manda otro programa.
    pub fn decode(bytes: &[u8]) -> Option<Cover> {
        use std::hash::{Hash, Hasher};
        if bytes.is_empty() || bytes.len() as u64 > Self::MOST_BYTES {
            return None;
        }
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(Self::MOST_SIDE);
        limits.max_image_height = Some(Self::MOST_SIDE);
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        let whole = reader.decode().ok()?;
        // Las de los vídeos son apaisadas: se queda el centro.
        let side = whole.width().min(whole.height());
        if side < 8 {
            return None;
        }
        let square = whole.crop_imm((whole.width() - side) / 2, (whole.height() - side) / 2, side, side);
        let small = if side > Self::SIDE { square.resize_exact(Self::SIDE, Self::SIDE, image::imageops::FilterType::Triangle) } else { square };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut hasher);
        Some(Cover {
            side: small.width(),
            glow: small.resize_exact(Self::GLOW, Self::GLOW, image::imageops::FilterType::Triangle).to_rgba8().into_raw(),
            rgba: small.to_rgba8().into_raw(),
            id: hasher.finish(),
        })
    }
}

// ---------------------------------------------------------------------------
// Volumen por aplicación
// ---------------------------------------------------------------------------

/// Una aplicación que suena, o que ha sonado y sigue abierta.
#[derive(Clone, Debug, PartialEq)]
pub struct AppVolume {
    /// Su programa: varias sesiones del mismo cuentan como una.
    pub exe: String,
    pub name: String,
    /// De 0 a 1.
    pub level: f32,
    pub muted: bool,
    /// Suena ahora mismo.
    pub active: bool,
}

/// Junta las sesiones de cada programa: se oye lo que la más alta, y calla si callan todas.
pub fn merge_volumes(sessions: Vec<AppVolume>) -> Vec<AppVolume> {
    let mut apps: Vec<AppVolume> = Vec::new();
    for session in sessions {
        match apps.iter_mut().find(|app| app.exe.eq_ignore_ascii_case(&session.exe)) {
            // Las que no suenan guardan niveles viejos: manda la que se oye.
            Some(app) if app.active == session.active => {
                app.level = app.level.max(session.level);
                app.muted &= session.muted;
            }
            Some(app) if session.active => *app = AppVolume { name: std::mem::take(&mut app.name), ..session },
            Some(_) => {}
            None => apps.push(session),
        }
    }
    apps.sort_by_key(|app| app.name.to_lowercase());
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(width, height, image::Rgba(color)).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_late_report_does_not_undo_an_order() {
        let at = Instant::now();
        let song = |title: &str, on: bool, secs: u64| Playing { title: title.into(), on, timeline: Timeline::new(Duration::from_secs(secs), at, Duration::from_secs(200), 1.0), ..Default::default() };
        // Se ha pausado y movido a 150, y llega lo de antes.
        let kept = song("una", true, 30).obeying(&song("una", false, 150));
        assert!(!kept.on && kept.timeline.unwrap().at == Duration::from_secs(150));
        // Otra canción es otra cosa: vale lo que diga Windows.
        let other = song("otra", true, 0).obeying(&song("una", false, 150));
        assert!(other.on && other.timeline.unwrap().at.is_zero());
    }

    #[test]
    fn the_position_moves_by_itself_and_never_past_the_end() {
        let t0 = Instant::now();
        let at = |secs| t0 + Duration::from_secs(secs);
        let line = Timeline::new(Duration::from_secs(30), t0, Duration::from_secs(200), 1.0).unwrap();
        assert_eq!(line.position(true, at(10)).as_secs(), 40);
        assert_eq!(line.position(false, at(10)).as_secs(), 30, "en pausa no avanza");
        assert_eq!(line.position(true, at(900)).as_secs(), 200);
        assert!((line.fraction(true, at(70)) - 0.5).abs() < 0.001);
        assert_eq!(Timeline::new(Duration::ZERO, t0, Duration::from_secs(200), 2.0).unwrap().position(true, at(10)).as_secs(), 20);
        // Diez segundos sonando, un minuto parada y otros cinco sonando.
        let resumed = line.turned(true, at(10)).turned(false, at(70));
        assert_eq!(resumed.position(true, at(75)).as_secs(), 45);
        // En directo, sin final, o con una velocidad imposible.
        assert!(Timeline::new(Duration::ZERO, t0, Duration::ZERO, 1.0).is_none());
        assert!(Timeline::new(Duration::ZERO, t0, Duration::from_secs(400 * 3600), 1.0).is_none());
        assert_eq!(Timeline::new(Duration::ZERO, t0, Duration::from_secs(60), f64::NAN).unwrap().rate, 1.0);
        assert_eq!(Timeline::new(Duration::from_secs(99), t0, Duration::from_secs(60), 1.0).unwrap().at.as_secs(), 60);
    }

    #[test]
    fn a_routine_position_report_changes_nothing() {
        let t0 = Instant::now();
        let line = |at, taken| Timeline::new(Duration::from_secs(at), t0 + Duration::from_secs(taken), Duration::from_secs(200), 1.0);
        let song = |timeline| Playing { title: "Uno".into(), on: true, timeline, ..Default::default() };
        let now = t0 + Duration::from_secs(6);
        assert!(song(line(10, 0)).looks_like(&song(line(15, 5)), now), "va por donde se calculaba");
        assert!(!song(line(10, 0)).looks_like(&song(line(90, 5)), now), "ha saltado");
        assert!(!song(line(10, 0)).looks_like(&song(None), now));
        assert!(!song(line(10, 0)).looks_like(&Playing { on: false, ..song(line(10, 0)) }, now));
    }

    #[test]
    fn the_player_that_sounds_wins() {
        assert_eq!(choose(&[]), None);
        assert_eq!(choose(&[(false, false), (true, false), (false, true)]), Some(1), "suena otro que no es el principal");
        assert_eq!(choose(&[(true, false), (true, true)]), Some(1), "suenan dos: el principal");
        assert_eq!(choose(&[(false, false), (false, true)]), Some(1), "todo en pausa");
        assert_eq!(choose(&[(false, false)]), Some(0));
    }

    #[test]
    fn covers_come_out_square_and_small() {
        let cover = Cover::decode(&png(640, 360, [200, 20, 40, 255])).unwrap();
        assert_eq!((cover.side, cover.rgba.len()), (Cover::SIDE, (Cover::SIDE * Cover::SIDE * 4) as usize));
        assert_eq!(cover.glow.len(), (Cover::GLOW * Cover::GLOW * 4) as usize);
        assert_eq!(&cover.rgba[..4], &[200, 20, 40, 255]);
        assert_eq!(Cover::decode(&png(48, 48, [1, 2, 3, 255])).unwrap().side, 48, "una pequeña no se agranda");
        assert!(cover == Cover::decode(&png(640, 360, [200, 20, 40, 255])).unwrap() && cover != Cover::decode(&png(640, 360, [0, 0, 0, 255])).unwrap());
    }

    #[test]
    fn a_bad_cover_is_no_cover() {
        assert!(Cover::decode(&[]).is_none());
        assert!(Cover::decode(b"esto no es una imagen").is_none());
        let good = png(300, 300, [9, 9, 9, 255]);
        assert!(Cover::decode(&good[..good.len() / 2]).is_none(), "cortada");
        assert!(Cover::decode(&png(3, 3, [0; 4])).is_none(), "un punto no es una carátula");
        // Dice medir 60000×60000: no se llega a reservar nada.
        let mut huge = good.clone();
        huge[16..24].copy_from_slice(&[0, 0, 0xEA, 0x60, 0, 0, 0xEA, 0x60]);
        assert!(Cover::decode(&huge).is_none());
        assert!(Cover::decode(&vec![0; Cover::MOST_BYTES as usize + 1]).is_none());
    }

    #[test]
    fn sessions_of_one_program_are_one_row() {
        let session = |exe: &str, level, muted, active| AppVolume { exe: exe.into(), name: exe.into(), level, muted, active };
        let apps = merge_volumes(vec![
            session("spotify.exe", 0.9, false, true),
            session("Chrome.exe", 0.2, true, true),
            session("chrome.exe", 0.6, false, true),
            session("chrome.exe", 1.0, false, false),
        ]);
        assert_eq!(apps.len(), 2);
        assert_eq!((apps[0].exe.as_str(), apps[0].level, apps[0].muted, apps[0].active), ("Chrome.exe", 0.6, false, true));
        let late = merge_volumes(vec![session("a.exe", 1.0, false, false), session("a.exe", 0.3, true, true)]);
        assert_eq!((late[0].level, late[0].muted, late[0].active), (0.3, true, true));
    }
}
