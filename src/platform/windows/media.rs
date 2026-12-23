//! Lo que se está reproduciendo (la «sesión multimedia» que publican Spotify, los navegadores y los
//! reproductores) y el volumen de cada aplicación.
//!
//! Lo primero va por avisos: su hilo duerme hasta que cambia algo.

use super::panel::{answer, com_ready};
use super::*;
use crate::platform::media::{choose, AppVolume, Can, Cover, MediaNews, MediaOrder, Player, Playing, Timeline, SETTLE};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::Media::Audio::{eMultimedia, eRender, AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator};

/// Lo que se espera antes de dar por ido a un reproductor: los navegadores se van y vuelven entre
/// un vídeo y el siguiente.
const VANISH: Duration = Duration::from_millis(1200);

/// Windows puede avisar de que un reproductor se va antes de quitarlo de su lista, y no repetirlo:
/// pasado esto, se mira otra vez.
const SECOND_LOOK: Duration = Duration::from_millis(2500);

// --- Diagnóstico temporal ---
fn trace(what: String) {
    use std::io::Write;
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let Some(path) = std::env::var_os("LD_MEDIA_LOG") else { return };
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{:.3} {what}", START.get_or_init(Instant::now).elapsed().as_secs_f64());
    }
}
fn describe(manager: &Manager) -> String {
    let Ok(all) = manager.GetSessions() else { return "GetSessions falla".into() };
    let list: Vec<String> = all.into_iter().map(|s| format!("{:?} {:?}", s.SourceAppUserModelId().map(|i| i.to_string()), s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|s| s.0))).collect();
    format!("{} [{}] actual {:?}", list.len(), list.join("; "), manager.GetCurrentSession().and_then(|s| s.SourceAppUserModelId()).map(|i| i.to_string()))
}
fn witness(manager: Manager) {
    let Some(path) = std::env::var_os("LD_MEDIA_LOG") else { return };
    let ask = std::path::PathBuf::from(path).with_extension("ask");
    std::thread::spawn(move || {
        com_ready();
        loop {
            std::thread::sleep(Duration::from_millis(500));
            if ask.is_file() {
                let _ = std::fs::remove_file(&ask);
                for _ in 0..10 {
                    trace(format!("TESTIGO de siempre: {}", describe(&manager)));
                    trace(format!("TESTIGO recién pedido: {}", answer!(Manager::RequestAsync()).map_or("no contesta".into(), |m| describe(&m))));
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
    });
}

/// Un reproductor, y los avisos que se le han pedido.
struct Wired {
    session: Session,
    id: String,
    tokens: [Option<i64>; 3],
}

impl Wired {
    fn new(session: Session, send: &Sender<MediaNews>) -> Option<Wired> {
        let id = session.SourceAppUserModelId().ok()?.to_string();
        let say = |news: MediaNews| {
            let send = send.clone();
            move || {
                let _ = send.send(news);
                Ok(())
            }
        };
        let (track, state, line) = (say(MediaNews::Track), say(MediaNews::State), say(MediaNews::Timeline));
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| track())).ok(),
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| state())).ok(),
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| line())).ok(),
        ];
        Some(Wired { session, id, tokens })
    }

    /// `None`: ya no tiene nada que reproducir. Mientras cambia de canción cuenta lo de antes.
    fn on(&self, before: bool) -> Option<bool> {
        match self.session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? {
            Status::Playing => Some(true),
            Status::Paused => Some(false),
            Status::Changing | Status::Opened => Some(before),
            _ => None,
        }
    }
}

impl Drop for Wired {
    fn drop(&mut self) {
        let [track, state, line] = self.tokens;
        let _ = track.map(|token| self.session.RemoveMediaPropertiesChanged(token));
        let _ = state.map(|token| self.session.RemovePlaybackInfoChanged(token));
        let _ = line.map(|token| self.session.RemoveTimelinePropertiesChanged(token));
    }
}

/// Lo leído la última vez de quien se enseña.
struct Shown {
    playing: Playing,
    /// Lo que dijo de por dónde iba, tal cual: si no lo ha vuelto a decir, manda la cuenta propia.
    stamp: (i64, i64, i64),
}

/// Sigue lo que suena hasta que se cierra `news`. `quiet`: ahora no interesa (hay un juego delante);
/// quien lo diga tendrá que mandar un `Refresh` cuando vuelva a interesar.
pub fn follow_media(news: &Receiver<MediaNews>, send: &Sender<MediaNews>, quiet: &dyn Fn() -> bool, publish: &dyn Fn(Option<Playing>)) {
    com_ready();
    let mut tries = 0;
    loop {
        if let Some(manager) = answer!(Manager::RequestAsync()) {
            tries = 0;
            if follow(&manager, news, send, quiet, publish).is_err() {
                return;
            }
            publish(None);
        }
        // Recién iniciada la sesión el servicio puede no estar todavía. Tras unos intentos se deja,
        // hasta que alguien vuelva a preguntar.
        tries += 1;
        let gone = if tries <= 5 { news.recv_timeout(Duration::from_secs(4 << tries)) == Err(RecvTimeoutError::Disconnected) } else { news.recv().is_err() };
        if gone {
            return;
        }
    }
}

/// Vuelve con `Ok` si Windows deja de contestar, y con `Err` si ya no hay nadie escuchando.
fn follow(manager: &Manager, news: &Receiver<MediaNews>, send: &Sender<MediaNews>, quiet: &dyn Fn() -> bool, publish: &dyn Fn(Option<Playing>)) -> Result<(), ()> {
    let (a, b) = (send.clone(), send.clone());
    witness(manager.clone());
    let tokens = (
        manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            trace("aviso SessionsChanged".into());
            let _ = a.send(MediaNews::Sessions);
            Ok(())
        })),
        manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            trace("aviso CurrentSessionChanged".into());
            let _ = b.send(MediaNews::Sessions);
            Ok(())
        })),
    );
    let result = follow_sessions(manager, news, send, quiet, publish);
    let _ = tokens.0.map(|token| manager.RemoveSessionsChanged(token));
    let _ = tokens.1.map(|token| manager.RemoveCurrentSessionChanged(token));
    result
}

fn follow_sessions(manager: &Manager, news: &Receiver<MediaNews>, send: &Sender<MediaNews>, quiet: &dyn Fn() -> bool, publish: &dyn Fn(Option<Playing>)) -> Result<(), ()> {
    let mut wired: Vec<Wired> = Vec::new();
    let mut shown: Option<Shown> = None;
    let (mut sessions, mut track) = (true, true);
    // Hasta cuándo se espera cada cosa.
    let (mut vanishing, mut settled, mut second_look): (Option<Instant>, Option<Instant>, Option<Instant>) = (None, None, None);
    let due = |at: Option<Instant>| at.is_some_and(|at| at <= Instant::now());
    loop {
        trace(format!("vuelta sesiones {sessions} pista {track}"));
        if sessions {
            wired.clear();
            trace("soltadas".into());
            let Ok(found) = manager.GetSessions() else { return Ok(()) };
            wired = found.into_iter().filter_map(|session| Wired::new(session, send)).collect();
        }
        trace(describe(manager));
        let main = manager.GetCurrentSession().and_then(|session| session.SourceAppUserModelId()).map(|id| id.to_string()).ok();
        let before = |id: &str| shown.as_ref().is_some_and(|s| s.playing.player.id == id && s.playing.on);
        let live: Vec<(usize, bool)> = wired.iter().enumerate().filter_map(|(i, w)| Some((i, w.on(before(&w.id))?))).collect();
        let chosen = choose(&live.iter().map(|(i, on)| (*on, main.as_ref() == Some(&wired[*i].id))).collect::<Vec<_>>()).map(|at| live[at].0);
        let now = chosen.and_then(|i| read(&wired[i], shown.as_ref(), track));
        trace(format!("vivas {} · leída {} · enseñada {} · segundo vistazo {:?}", live.len(), now.is_some(), shown.is_some(), second_look.map(|at| at.saturating_duration_since(Instant::now()))));
        // Se ha ido: por si vuelve enseguida, se espera un poco antes de decirlo.
        if now.is_none() && shown.is_some() && !due(vanishing) {
            vanishing.get_or_insert_with(|| Instant::now() + VANISH);
        } else {
            publish(now.as_ref().map(|s| s.playing.clone()));
            shown = now;
            vanishing = None;
        }

        // Las órdenes, a quien se está enseñando, aunque justo ahora no diga qué hace.
        let target = chosen.or_else(|| wired.iter().position(|w| shown.as_ref().is_some_and(|s| s.playing.player.id == w.id)));
        (sessions, track) = (false, false);
        loop {
            let first = if let Some(at) = [vanishing, settled, second_look].into_iter().flatten().min() {
                match news.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Ok(first) => first,
                    Err(RecvTimeoutError::Timeout) => {
                        if due(second_look) {
                            second_look = None;
                            (sessions, track) = (true, true);
                        }
                        settled = settled.filter(|at| !due(Some(*at)));
                        break;
                    }
                    Err(RecvTimeoutError::Disconnected) => return Err(()),
                }
            } else {
                news.recv().map_err(|_| ())?
            };
            if let MediaNews::Order(order) = first {
                // Lo que cambie llegará por su aviso, pero mientras tanto puede llegar lo de antes, y los
                // hay que dicen que sí y no hacen nada: pasado un momento se mira qué hay de verdad.
                if let Some(i) = target {
                    obey(&wired[i].session, order);
                }
                settled = Some(Instant::now() + SETTLE);
                continue;
            }
            let mut noted = |news: MediaNews| {
                sessions |= matches!(news, MediaNews::Sessions | MediaNews::Refresh);
                track |= matches!(news, MediaNews::Sessions | MediaNews::Refresh | MediaNews::Track);
            };
            noted(first);
            if quiet() {
                continue;
            }
            // Un cambio de canción trae varios avisos seguidos: se leen juntos.
            std::thread::sleep(Duration::from_millis(40));
            let mut orders = Vec::new();
            for next in news.try_iter() {
                match next {
                    MediaNews::Order(order) => orders.push(order),
                    other => noted(other),
                }
            }
            for order in orders {
                if let Some(i) = target {
                    obey(&wired[i].session, order);
                }
                settled = Some(Instant::now() + SETTLE);
            }
            if sessions {
                second_look = Some(Instant::now() + SECOND_LOOK);
            }
            break;
        }
    }
}

fn read(wired: &Wired, last: Option<&Shown>, track: bool) -> Option<Shown> {
    let last = last.filter(|s| s.playing.player.id == wired.id);
    let on = wired.on(last.is_some_and(|s| s.playing.on))?;
    let info = wired.session.GetPlaybackInfo().ok()?;
    let controls = info.Controls().ok()?;
    let is = |answer: windows::core::Result<bool>| answer.unwrap_or(false);

    let mut playing = match last {
        Some(last) => last.playing.clone(),
        None => Playing { player: player_of(&wired.id), ..Default::default() },
    };
    if track || last.is_none() {
        if let Some(media) = answer!(wired.session.TryGetMediaPropertiesAsync()) {
            playing.title = tidy(media.Title());
            playing.artist = tidy(media.Artist());
            if playing.artist.is_empty() {
                playing.artist = tidy(media.AlbumArtist());
            }
            playing.cover = media.Thumbnail().ok().and_then(|image| read_cover(&image)).map(Arc::new);
        }
    }
    if playing.title.is_empty() {
        // Parado y sin decir qué: no hay nada que enseñar.
        if !on {
            return None;
        }
        playing.title = playing.player.name.clone();
    }

    let now = Instant::now();
    let rate = info.PlaybackRate().and_then(|rate| rate.Value()).unwrap_or(1.0);
    let line = wired.session.GetTimelineProperties().ok();
    let (mut stamp, mut timeline, mut seekable) = ((0, 0, 0), None, false);
    if let Some(line) = &line {
        let ticks = |span: windows::core::Result<windows::Foundation::TimeSpan>| span.map_or(0, |span| span.Duration);
        let (start, end, at) = (ticks(line.StartTime()), ticks(line.EndTime()), ticks(line.Position()));
        let updated = line.LastUpdatedTime().map_or(0, |time| time.UniversalTime);
        stamp = (at, end - start, updated);
        seekable = ticks(line.MaxSeekTime()) > ticks(line.MinSeekTime());
        timeline = match last {
            Some(Shown { playing: Playing { timeline: Some(before), on: was_on, .. }, stamp: old }) if *old == stamp => {
                Some(if *was_on == on { *before } else { before.turned(*was_on, now) })
            }
            _ => Timeline::new(span(at - start), now.checked_sub(age(updated)).unwrap_or(now), span(end - start), rate),
        };
    }
    playing.on = on;
    playing.can = Can {
        toggle: is(controls.IsPlayPauseToggleEnabled()) || is(if on { controls.IsPauseEnabled() } else { controls.IsPlayEnabled() }),
        next: is(controls.IsNextEnabled()),
        previous: is(controls.IsPreviousEnabled()),
        seek: timeline.is_some() && seekable && is(controls.IsPlaybackPositionEnabled()),
    };
    playing.timeline = timeline;
    Some(Shown { playing, stamp })
}

/// Una sola línea y sin pasarse: lo escribe otro programa.
fn tidy(text: windows::core::Result<HSTRING>) -> String {
    text.map_or_else(|_| String::new(), |text| text.to_string().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect())
}

/// Windows cuenta en décimas de microsegundo.
fn span(ticks: i64) -> Duration {
    Duration::from_nanos(ticks.max(0) as u64 * 100)
}

/// Cuánto hace de una fecha de Windows (desde 1601). Hay reproductores que no la ponen.
fn age(updated: i64) -> Duration {
    const TO_1970: Duration = Duration::from_secs(11_644_473_600);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default() + TO_1970;
    now.checked_sub(span(updated)).filter(|age| *age < Duration::from_secs(24 * 3600)).unwrap_or_default()
}

fn read_cover(image: &IRandomAccessStreamReference) -> Option<Cover> {
    let stream = answer!(image.OpenReadAsync())?;
    let size = stream.Size().ok().filter(|size| (1..=Cover::MOST_BYTES).contains(size))?;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    let loaded = answer!(reader.LoadAsync(size as u32))?;
    let mut bytes = vec![0; loaded as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Cover::decode(&bytes)
}

/// Quién es: su nombre y su icono salen de la lista de aplicaciones de Windows, si está en ella.
fn player_of(id: &str) -> Player {
    let icon = format!("shell:AppsFolder\\{id}");
    let known = unsafe {
        SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(&icon), None).and_then(|item| item.GetDisplayName(SIGDN_NORMALDISPLAY)).map(|name| pwstr_take(name)).ok()
    };
    match known.filter(|name| !name.is_empty() && name != id) {
        Some(name) => Player { name, icon, id: id.to_string() },
        // Quien no se presenta de otra forma da el nombre de su programa.
        None if id.to_lowercase().ends_with(".exe") => Player { name: crate::system::usage::pretty_exe(id), icon: String::new(), id: id.to_string() },
        None => Player { name: "Reproductor".into(), icon: String::new(), id: id.to_string() },
    }
}

fn obey(session: &Session, order: MediaOrder) {
    let done = match order {
        MediaOrder::Play => answer!(session.TryPlayAsync()),
        MediaOrder::Pause => answer!(session.TryPauseAsync()),
        MediaOrder::Next => answer!(session.TrySkipNextAsync()),
        MediaOrder::Previous => answer!(session.TrySkipPreviousAsync()),
        MediaOrder::Seek(to) => {
            let start = session.GetTimelineProperties().and_then(|line| line.StartTime()).map_or(0, |start| start.Duration);
            answer!(session.TryChangePlaybackPositionAsync(start + (to.as_nanos() / 100) as i64))
        }
    };
    // Los hay que solo entienden el botón de siempre, el que hace las dos cosas. Si no han contestado
    // no se prueba: podrían haber hecho caso, y lo desharía.
    if done == Some(false) && matches!(order, MediaOrder::Play | MediaOrder::Pause) {
        let _ = answer!(session.TryTogglePlayPauseAsync());
    }
}

// ---------------------------------------------------------------------------
// Volumen por aplicación
// ---------------------------------------------------------------------------

/// Recorre lo que suena, o ha sonado y sigue abierto, por la salida de sonido en uso.
fn each_session(mut f: impl FnMut(String, &IAudioSessionControl2, &ISimpleAudioVolume)) -> windows::core::Result<()> {
    com_ready();
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let manager: IAudioSessionManager2 = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        for i in 0..sessions.GetCount()? {
            let Ok(control) = sessions.GetSession(i).and_then(|session| session.cast::<IAudioSessionControl2>()) else { continue };
            // `S_OK`: los sonidos del propio Windows. (`S_FALSE` también cuenta como éxito.)
            if control.IsSystemSoundsSession() == S_OK || control.GetState() == Ok(AudioSessionStateExpired) {
                continue;
            }
            let pid = control.GetProcessId().unwrap_or(0);
            let exe = if pid == 0 || pid == GetCurrentProcessId() { String::new() } else { exe_of(pid) };
            if let (false, Ok(volume)) = (exe.is_empty(), control.cast::<ISimpleAudioVolume>()) {
                f(exe, &control, &volume);
            }
        }
        Ok(())
    }
}

pub fn app_volumes() -> Vec<AppVolume> {
    let mut found = Vec::new();
    let _ = each_session(|exe, control, volume| unsafe {
        let (Ok(level), Ok(muted)) = (volume.GetMasterVolume(), volume.GetMute()) else { return };
        // Casi nadie pone nombre a su sesión, y Windows deja ahí referencias a sus recursos.
        let own = control.GetDisplayName().map(|name| pwstr_take(name)).ok().filter(|name| !name.trim().is_empty() && !name.starts_with('@'));
        let name = own.unwrap_or_else(|| crate::system::usage::pretty_exe(&exe));
        found.push(AppVolume { exe, name, level: level.clamp(0.0, 1.0), muted: muted.as_bool(), active: control.GetState() == Ok(AudioSessionStateActive) });
    });
    crate::platform::media::merge_volumes(found)
}

/// El nivel y el silencio de todo lo que suena de un programa.
pub fn set_app_volume(exe: &str, level: f32, muted: bool) -> bool {
    let mut done = false;
    let _ = each_session(|own, _, volume| unsafe {
        if own.eq_ignore_ascii_case(exe) {
            done |= volume.SetMasterVolume(level.clamp(0.0, 1.0), std::ptr::null()).is_ok() && volume.SetMute(muted, std::ptr::null()).is_ok();
        }
    });
    done
}
