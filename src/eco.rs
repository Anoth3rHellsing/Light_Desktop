//! Mientras se juega, los programas de fondo ceden: menos prioridad y, donde Windows sabe, núcleos y
//! frecuencias de bajo consumo (lo que el Administrador de tareas llama «modo de eficiencia»). Viene
//! apagado. El juego no se toca, ni lo que se ve, suena o ayuda a jugar, y al dejar de tenerlo delante
//! cada programa vuelve a como estaba. Antes de tocar nada se apunta en un fichero: si LightDesktop se
//! cierra a medias, lo deshace al volver.

use crate::apps::games::LAUNCHERS;
use crate::state::ShellSnapshot;
use crate::system::memory::Process;
use crate::system::usage::pretty_exe;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Lo que el juego tiene que llevar delante: cambiar un momento de ventana no frena ni suelta nada.
const SETTLE: Duration = Duration::from_secs(5);
/// Cada cuánto se vuelve a mirar mientras se juega: programas nuevos y los que se ponen a sonar.
const LOOK: Duration = Duration::from_secs(15);

const NORMAL: u32 = 0x20;
const BELOW_NORMAL: u32 = 0x4000;
const IDLE: u32 = 0x40;
/// PROCESS_POWER_THROTTLING_EXECUTION_SPEED
const SPEED: u32 = 1;

/// Antitrampas, por cómo empieza el nombre. A estos no se les pregunta nada, ni para deshacer.
const ANTICHEATS: &[&str] = &["vgc", "vgtray", "vgm", "easyanticheat", "beservice", "faceit", "esea", "gamemon", "gameguard", "xigncode", "sguard"];

/// También por el principio: hablar, grabar, mandos y ratones, la gráfica. Frenarlos se notaría en la partida.
const NEVER: &[&str] = &[
    // Voz
    "discord", "vesktop", "teamspeak", "ts3client", "mumble", "ms-teams", "teams", "zoom", "skype", "telegram", "whatsapp", "slack", "signal",
    // Grabar, emitir y jugar a distancia
    "obs32", "obs64", "streamlabs", "xsplit", "medal", "overwolf", "parsec", "sunshine",
    // Sonido
    "voicemeeter", "krisp", "equalizerapo",
    // Mandos, teclados, ratones y realidad virtual
    "lghub", "razer", "rzsynapse", "icue", "steelseries", "ds4windows", "rewasd", "joytokey", "autohotkey", "vrserver", "vrcompositor", "ovrserver",
    // Gráfica, ventiladores y tiendas
    "nv", "radeon", "amdrs", "rtss", "msiafterburner", "riot",
];

fn anticheat(name: &str) -> bool {
    let name = name.to_lowercase();
    ANTICHEATS.iter().any(|start| name.starts_with(start))
}

fn never(name: &str) -> bool {
    let name = name.to_lowercase();
    anticheat(&name) || LAUNCHERS.contains(&name.as_str()) || NEVER.iter().any(|start| name.starts_with(start))
}

/// Cómo va un proceso: su clase de prioridad y PROCESS_POWER_THROTTLING_STATE.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speed {
    pub priority: u32,
    pub control: u32,
    pub state: u32,
}

impl Speed {
    /// Frenado. `None`: ya va así, o ha pedido él ir deprisa y sus razones tendrá.
    fn braked(self) -> Option<Speed> {
        let wants_speed = self.control & SPEED != 0 && self.state & SPEED == 0;
        if wants_speed || ![NORMAL, BELOW_NORMAL, IDLE].contains(&self.priority) {
            return None;
        }
        let priority = if self.priority == NORMAL { BELOW_NORMAL } else { self.priority };
        let slow = Speed { priority, control: self.control | SPEED, state: self.state | SPEED };
        (slow != self).then_some(slow)
    }
}

/// Lo que se le pide a Windows. Aparte, para probar lo demás sin él.
pub trait Os {
    fn processes(&self) -> Vec<Process>;
    /// Ruta de su ejecutable, en minúsculas. Vacía si no se deja preguntar.
    fn path(&self, pid: u32, born: i64) -> String;
    /// `None`: ya no está, o no se le puede cambiar (va como administrador, por ejemplo).
    fn speed(&self, pid: u32, born: i64) -> Option<Speed>;
    fn set_speed(&self, pid: u32, born: i64, speed: Speed) -> bool;
    /// Los que suenan o usan el micrófono ahora mismo.
    fn sounding(&self) -> Vec<u32>;
    /// Carpeta de Windows, en minúsculas y con barra final.
    fn windows_dir(&self) -> String;
    /// El propio LightDesktop y su sesión.
    fn own(&self) -> (u32, u32);
}

pub struct Windows;

impl Os for Windows {
    fn processes(&self) -> Vec<Process> {
        crate::platform::processes()
    }
    fn path(&self, pid: u32, born: i64) -> String {
        crate::platform::exe_path(pid, born).to_lowercase()
    }
    fn speed(&self, pid: u32, born: i64) -> Option<Speed> {
        crate::platform::speed_of(pid, born)
    }
    fn set_speed(&self, pid: u32, born: i64, speed: Speed) -> bool {
        crate::platform::set_speed(pid, born, speed)
    }
    fn sounding(&self) -> Vec<u32> {
        crate::platform::sounding()
    }
    fn windows_dir(&self) -> String {
        crate::platform::windows_dir().to_lowercase()
    }
    fn own(&self) -> (u32, u32) {
        crate::platform::own_session()
    }
}

/// Lo que hay delante mientras se juega.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub game: String,
    pub front: String,
    /// Programas con alguna ventana que el juego no tapa.
    pub visible: Vec<String>,
}

impl Scene {
    pub fn new(shell: &ShellSnapshot, game: String) -> Option<Scene> {
        if shell.foreground_exe.is_empty() {
            return None;
        }
        let own = shell.windows.iter().find(|w| w.hwnd == shell.foreground).map(|w| w.monitor).or(shell.fullscreen_monitor);
        let hidden = |monitor: usize| own == Some(monitor) && shell.is_fullscreen(monitor);
        let visible = shell.windows.iter().filter(|w| !w.minimized && !hidden(w.monitor)).map(|w| w.exe.to_lowercase()).collect();
        Some(Scene { game, front: shell.foreground_exe.to_lowercase(), visible })
    }
}

/// Un proceso de esta sesión, con lo que hace falta para decidir.
struct Candidate {
    pid: u32,
    parent: u32,
    born: i64,
    path: String,
    /// Es de los que no se tocan por su nombre.
    never: bool,
}

/// Los que se pueden frenar. No se toca lo que esté en `spared` (rutas) ni lo que ha abierto: un
/// navegador suena por un proceso y se ve por otro. Tampoco quien lo abrió, pero lo demás que haya
/// abierto ese, sí: un lanzador abre juegos y de todo. Lo de Windows, nunca.
fn background(all: &[Candidate], mut spared: HashSet<String>, heard: &[u32], is_game: &dyn Fn(&str) -> bool, limits: &dyn Fn(&Candidate) -> bool) -> Vec<(u32, i64)> {
    let by_pid: HashMap<u32, &Candidate> = all.iter().map(|c| (c.pid, c)).collect();
    // Windows reutiliza los números: un padre más joven que su hijo es otro. Y ser hijo de Explorer o
    // de LightDesktop no dice nada: lo abren todo.
    let parent = |c: &Candidate| by_pid.get(&c.parent).copied().filter(|p| p.pid != c.pid && p.born <= c.born && !limits(p));
    let line = |c: &Candidate| {
        let mut line: Vec<String> = Vec::new();
        let mut at = parent(c);
        while let Some(p) = at.filter(|_| line.len() < 16) {
            line.push(p.path.clone());
            at = parent(p);
        }
        line
    };
    spared.extend(all.iter().filter(|c| is_game(&c.path)).map(|c| c.path.clone()));
    spared.remove("");
    spared.extend(all.iter().filter(|c| heard.contains(&c.pid) && !c.path.is_empty()).map(|c| c.path.clone()));
    let elders: HashSet<String> = all.iter().filter(|c| spared.contains(&c.path)).flat_map(line).collect();
    let untouched = |c: &Candidate| c.never || spared.contains(&c.path);
    let below = |c: &Candidate| {
        let mut at = parent(c);
        for _ in 0..16 {
            let Some(p) = at else { return false };
            if untouched(p) {
                return true;
            }
            at = parent(p);
        }
        false
    };
    all.iter().filter(|c| !c.path.is_empty() && !limits(c) && !untouched(c) && !elders.contains(&c.path) && !below(c)).map(|c| (c.pid, c.born)).collect()
}

/// Uno frenado: cómo iba y cómo se le ha dejado.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Held {
    pid: u32,
    born: i64,
    name: String,
    before: Speed,
    ours: Speed,
}

impl Held {
    /// Lo devuelve a como estaba, salvo lo que él mismo haya cambiado entre tanto.
    fn let_go(&self, os: &dyn Os) {
        let Some(now) = os.speed(self.pid, self.born) else { return };
        let mut back = now;
        if now.priority == self.ours.priority {
            back.priority = self.before.priority;
        }
        if (now.control, now.state) == (self.ours.control, self.ours.state) {
            (back.control, back.state) = (self.before.control, self.before.state);
        }
        if back != now {
            os.set_speed(self.pid, self.born, back);
        }
    }
}

/// Lo que se cuenta en Ajustes y en la API.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Report {
    /// Ahora mismo, o la última vez.
    pub now: bool,
    pub game: String,
    pub processes: usize,
    pub programs: Vec<String>,
}

pub struct Eco {
    file: PathBuf,
    held: Vec<Held>,
    /// Qué juego hay delante, desde cuándo, y cuándo se miró por última vez.
    front: Option<(String, Instant)>,
    looked: Option<Instant>,
    /// Lo que ha sonado en esta partida: entre canción y canción no se frena.
    heard: HashSet<String>,
    paths: HashMap<(u32, i64), String>,
    pub report: Report,
}

impl Eco {
    pub fn new(file: PathBuf) -> Eco {
        Eco { file, held: Vec::new(), front: None, looked: None, heard: HashSet::new(), paths: HashMap::new(), report: Report::default() }
    }

    /// Lo que quedara frenado de una vez anterior que no acabó bien.
    pub fn recover(&mut self, os: &dyn Os) {
        let Ok(text) = std::fs::read(&self.file) else { return };
        self.held = serde_json::from_slice(&text).unwrap_or_default();
        self.release(os);
        let _ = std::fs::remove_file(&self.file);
    }

    /// `scene`: `None` si no se está jugando o está apagado. Dice si ha cambiado algo.
    pub fn tick(&mut self, os: &dyn Os, scene: Option<Scene>, is_game: &dyn Fn(&str) -> bool, now: Instant) -> bool {
        let front = scene.as_ref().map(|s| &s.front);
        let mut changed = false;
        if front != self.front.as_ref().map(|(front, _)| front) {
            changed = self.release(os);
            self.front = front.map(|front| (front.clone(), now));
        }
        let (Some(scene), Some((_, since))) = (scene, &self.front) else { return changed };
        if now.duration_since(*since) < SETTLE || self.looked.is_some_and(|at| now.duration_since(at) < LOOK) {
            return changed;
        }
        self.looked = Some(now);
        self.look(os, &scene, is_game) || changed
    }

    fn look(&mut self, os: &dyn Os, scene: &Scene, is_game: &dyn Fn(&str) -> bool) -> bool {
        let (own, session) = os.own();
        let all: Vec<Process> = os.processes().into_iter().filter(|p| p.session == session && p.pid != 0).collect();
        let mut paths = HashMap::new();
        let candidates: Vec<Candidate> = all
            .iter()
            .map(|p| {
                let never = never(&p.name);
                let key = (p.pid, p.born);
                let path = if never { String::new() } else { self.paths.remove(&key).unwrap_or_else(|| os.path(p.pid, p.born)) };
                paths.insert(key, path.clone());
                Candidate { pid: p.pid, parent: p.parent, born: p.born, path, never }
            })
            .collect();
        self.paths = paths;

        let heard = os.sounding();
        self.heard.extend(candidates.iter().filter(|c| heard.contains(&c.pid) && !c.path.is_empty()).map(|c| c.path.clone()));
        let mut spared = self.heard.clone();
        spared.insert(scene.front.clone());
        spared.extend(scene.visible.iter().cloned());
        let system = os.windows_dir();
        // Las dos mitades de LightDesktop, aunque se llamen de otra forma.
        let ours = candidates.iter().find(|c| c.pid == own).map(|c| c.path.clone()).unwrap_or_default();
        let limits = |c: &Candidate| c.pid == own || (!ours.is_empty() && c.path == ours) || c.path.starts_with(&system);
        let targets: HashSet<(u32, i64)> = background(&candidates, spared, &heard, is_game, &limits).into_iter().collect();

        let before = self.held.len();
        let (keep, go): (Vec<Held>, Vec<Held>) = std::mem::take(&mut self.held).into_iter().partition(|h| targets.contains(&(h.pid, h.born)));
        let inherited = inherited(&all, keep.iter().chain(&go));
        self.held = keep;
        for held in &go {
            held.let_go(os);
        }
        let known: HashSet<(u32, i64)> = self.held.iter().map(|h| (h.pid, h.born)).collect();
        let mut fresh = Vec::new();
        for process in all.iter().filter(|p| !known.contains(&(p.pid, p.born))) {
            let key = (process.pid, process.born);
            let target = targets.contains(&key);
            if !target && !inherited.contains(&key) {
                continue;
            }
            let Some(now) = os.speed(process.pid, process.born) else { continue };
            // Quien lo abrió iba frenado y Windows le ha dado lo mismo: lo suyo era ir normal.
            let lent = inherited.contains(&key) && now.priority == BELOW_NORMAL;
            let own = if lent { Speed { priority: NORMAL, ..now } } else { now };
            match own.braked().filter(|_| target) {
                Some(ours) => fresh.push(Held { pid: process.pid, born: process.born, name: process.name.clone(), before: own, ours }),
                None if own != now => {
                    os.set_speed(process.pid, process.born, own);
                }
                None => {}
            }
        }
        let changed = !fresh.is_empty() || self.held.len() != before;
        if changed {
            self.held.extend(fresh.iter().cloned());
            // Primero apuntado y después hecho.
            if !self.save() {
                self.held.truncate(self.held.len() - fresh.len());
                fresh.clear();
            }
            for h in &fresh {
                os.set_speed(h.pid, h.born, h.ours);
            }
            self.tell(scene.game.clone());
        }
        changed
    }

    /// Todo como estaba. Dice si había algo que soltar.
    pub fn release(&mut self, os: &dyn Os) -> bool {
        (self.looked, self.report.now) = (None, false);
        self.heard.clear();
        self.paths.clear();
        if self.held.is_empty() {
            return false;
        }
        let held = std::mem::take(&mut self.held);
        held.iter().for_each(|h| h.let_go(os));
        // Lo que abrieron mientras iban frenados: ya no hay quien preste nada, así que no saldrán más.
        let all = os.processes();
        for (pid, born) in inherited(&all, held.iter()) {
            if let Some(now) = os.speed(pid, born).filter(|now| now.priority == BELOW_NORMAL) {
                os.set_speed(pid, born, Speed { priority: NORMAL, ..now });
            }
        }
        let _ = std::fs::remove_file(&self.file);
        true
    }

    fn save(&self) -> bool {
        serde_json::to_vec(&self.held).is_ok_and(|text| crate::config::write_atomic(&self.file, &text).is_ok())
    }

    fn tell(&mut self, game: String) {
        let mut programs: Vec<String> = self.held.iter().map(|h| pretty_exe(&h.name)).collect();
        programs.sort_by_key(|name| name.to_lowercase());
        programs.dedup();
        self.report = Report { now: true, game, processes: self.held.len(), programs };
    }
}

/// Lo que han abierto los frenados que iban a velocidad normal, y lo que han abierto esos a su vez.
/// Windows da a un programa nuevo la prioridad de quien lo abre cuando es baja.
fn inherited<'a>(all: &[Process], held: impl Iterator<Item = &'a Held>) -> HashSet<(u32, i64)> {
    let mut lenders: HashMap<u32, i64> = HashMap::new();
    let mut known = HashSet::new();
    for h in held {
        known.insert((h.pid, h.born));
        if h.before.priority == NORMAL {
            lenders.insert(h.pid, h.born);
        }
    }
    let mut found = HashSet::new();
    let mut by_age: Vec<&Process> = all.iter().collect();
    by_age.sort_by_key(|p| p.born);
    for p in by_age {
        if !anticheat(&p.name) && !known.contains(&(p.pid, p.born)) && lenders.get(&p.parent).is_some_and(|born| *born <= p.born) {
            found.insert((p.pid, p.born));
            lenders.insert(p.pid, p.born);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const PLAIN: Speed = Speed { priority: NORMAL, control: 0, state: 0 };
    const SLOW: Speed = Speed { priority: BELOW_NORMAL, control: SPEED, state: SPEED };
    const GAME: &str = "d:\\juegos\\uno\\juego.exe";

    /// Un Windows de mentira. Nace todo en la sesión 1; `born` es el orden en que se abrió.
    #[derive(Default)]
    struct Fake {
        list: RefCell<Vec<(Process, String, Speed)>>,
        sounding: RefCell<Vec<u32>>,
        locked: Vec<u32>,
        asked: RefCell<Vec<u32>>,
    }

    impl Fake {
        /// Como Windows: quien va lento presta su prioridad a lo que abre.
        fn open(&self, pid: u32, parent: u32, path: &str) {
            let mut list = self.list.borrow_mut();
            let lent = list.iter().find(|(p, ..)| p.pid == parent).is_some_and(|(_, _, s)| s.priority == BELOW_NORMAL);
            let speed = if lent { Speed { priority: BELOW_NORMAL, ..PLAIN } } else { PLAIN };
            let name = path.rsplit('\\').next().unwrap().to_string();
            let born = list.len() as i64 + 1;
            list.push((Process { pid, parent, born, session: 1, name, ..Default::default() }, path.to_string(), speed));
        }
        fn put(&self, pid: u32, speed: Speed) {
            self.list.borrow_mut().iter_mut().find(|(p, ..)| p.pid == pid).unwrap().2 = speed;
        }
        fn at(&self, pid: u32) -> Speed {
            self.list.borrow().iter().find(|(p, ..)| p.pid == pid).unwrap().2
        }
        fn slow(&self) -> Vec<u32> {
            self.list.borrow().iter().filter(|(_, _, s)| *s == SLOW).map(|(p, ..)| p.pid).collect()
        }
    }

    impl Os for Fake {
        fn processes(&self) -> Vec<Process> {
            self.list.borrow().iter().map(|(p, ..)| p.clone()).collect()
        }
        fn path(&self, pid: u32, _born: i64) -> String {
            self.asked.borrow_mut().push(pid);
            self.list.borrow().iter().find(|(p, ..)| p.pid == pid).map(|(_, path, _)| path.clone()).unwrap_or_default()
        }
        fn speed(&self, pid: u32, born: i64) -> Option<Speed> {
            self.asked.borrow_mut().push(pid);
            self.list.borrow().iter().find(|(p, ..)| p.pid == pid && p.born == born && !self.locked.contains(&pid)).map(|(_, _, s)| *s)
        }
        fn set_speed(&self, pid: u32, born: i64, speed: Speed) -> bool {
            assert!(self.speed(pid, born).is_some());
            self.put(pid, speed);
            true
        }
        fn sounding(&self) -> Vec<u32> {
            self.sounding.borrow().clone()
        }
        fn windows_dir(&self) -> String {
            "c:\\windows\\".into()
        }
        fn own(&self) -> (u32, u32) {
            (2, 1)
        }
    }

    /// Explorer, LightDesktop con su guardián, un juego abierto desde una tienda y cosas de fondo.
    fn desk() -> Fake {
        let os = Fake::default();
        os.open(1, 0, "c:\\windows\\explorer.exe");
        os.open(2, 1, "c:\\ld\\lightdesktop.exe");
        os.open(3, 2, "c:\\ld\\lightdesktop.exe");
        os.open(10, 1, "c:\\tienda\\steam.exe");
        os.open(11, 10, GAME);
        os.open(12, 11, "d:\\juegos\\uno\\ayudante\\informe.exe");
        os.open(20, 2, "c:\\web\\navegador.exe");
        os.open(21, 20, "c:\\web\\navegador.exe");
        os.open(30, 1, "c:\\notas\\notas.exe");
        os.open(40, 1, "c:\\d\\discord.exe");
        os.open(41, 1, "c:\\riot\\vgtray.exe");
        os
    }

    fn eco(name: &str) -> Eco {
        let file = std::env::temp_dir().join(format!("ld-eco-{name}-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        Eco::new(file)
    }

    fn scene() -> Option<Scene> {
        Some(Scene { game: "Uno".into(), front: GAME.into(), visible: vec![] })
    }

    fn is_game(path: &str) -> bool {
        path == GAME
    }

    /// Lo bastante para que se decida a frenar.
    fn play(eco: &mut Eco, os: &Fake, start: Instant) -> Instant {
        eco.tick(os, scene(), &is_game, start);
        let later = start + SETTLE;
        eco.tick(os, scene(), &is_game, later);
        later
    }

    #[test]
    fn only_what_is_in_the_background_gives_way() {
        let (os, mut eco) = (desk(), eco("fondo"));
        let start = Instant::now();
        assert!(!eco.tick(&os, scene(), &is_game, start));
        assert!(os.slow().is_empty(), "un vistazo al juego no frena a nadie");
        assert!(eco.tick(&os, scene(), &is_game, start + SETTLE));
        assert_eq!(os.slow(), [20, 21, 30]);
        assert_eq!((eco.report.now, eco.report.processes, eco.report.programs.len()), (true, 3, 2));
        // Al salir del juego, todo como estaba y sin nada apuntado.
        assert!(eco.file.exists());
        assert!(eco.tick(&os, None, &is_game, start + SETTLE));
        assert!(os.slow().is_empty() && !eco.file.exists() && !eco.report.now);
        assert_eq!(eco.report.game, "Uno");
    }

    #[test]
    fn anticheats_are_not_even_asked() {
        let (os, mut eco) = (desk(), eco("antitrampas"));
        play(&mut eco, &os, Instant::now());
        os.open(42, 30, "c:\\riot\\vgc.exe");
        eco.release(&os);
        assert_eq!(os.at(42).priority, BELOW_NORMAL);
        assert!(!os.asked.borrow().iter().any(|pid| [41, 42].contains(pid)));
        assert!(never("VGC.exe") && never("EasyAntiCheat_EOS.exe") && never("obs64.exe") && !never("Obsidian.exe"));
    }

    #[test]
    fn what_sounds_or_shows_is_left_alone() {
        let (os, mut eco) = (desk(), eco("suena"));
        // Suena un proceso suelto del navegador: se libra entero.
        os.sounding.replace(vec![21]);
        let mut at = play(&mut eco, &os, Instant::now());
        assert_eq!(os.slow(), [30]);
        // Entre canción y canción tampoco se frena.
        os.sounding.replace(vec![]);
        at += LOOK;
        eco.tick(&os, scene(), &is_game, at);
        assert_eq!(os.slow(), [30]);
        // Y lo que se pone a sonar a mitad, se suelta.
        os.sounding.replace(vec![30]);
        at += LOOK;
        assert!(eco.tick(&os, scene(), &is_game, at));
        assert!(os.slow().is_empty());
        eco.release(&os);

        let watched = Some(Scene { visible: vec!["c:\\notas\\notas.exe".into()], ..scene().unwrap() });
        eco.tick(&os, watched.clone(), &is_game, at);
        os.sounding.replace(vec![]);
        eco.tick(&os, watched, &is_game, at + LOOK);
        assert_eq!(os.slow(), [20, 21]);
        eco.release(&os);
    }

    #[test]
    fn who_opened_the_game_is_spared_but_not_its_other_programs() {
        let (os, mut eco) = (Fake::default(), eco("lanzador"));
        os.open(1, 0, "c:\\windows\\explorer.exe");
        os.open(70, 1, "c:\\l\\lanzador.exe");
        os.open(71, 70, "c:\\e\\editor.exe");
        os.open(72, 70, GAME);
        os.open(73, 71, "c:\\e\\ayuda.exe");
        play(&mut eco, &os, Instant::now());
        assert_eq!(os.slow(), [71, 73]);
        eco.release(&os);
    }

    #[test]
    fn whoever_chose_a_speed_keeps_it() {
        let (mut os, mut eco) = (desk(), eco("elegido"));
        os.locked = vec![21];
        let high = Speed { priority: 0x80, ..PLAIN };
        let fast = Speed { control: SPEED, ..PLAIN };
        let idle = Speed { priority: IDLE, control: 4, state: 4 };
        os.open(50, 1, "c:\\a\\a.exe");
        os.open(51, 1, "c:\\b\\b.exe");
        os.open(52, 1, "c:\\c\\c.exe");
        os.put(50, high);
        os.put(51, fast);
        os.put(52, idle);
        play(&mut eco, &os, Instant::now());
        assert_eq!((os.at(50), os.at(51), os.at(21)), (high, fast, PLAIN));
        assert_eq!(os.at(52), Speed { priority: IDLE, control: 5, state: 5 }, "lo demás que tuviera pedido sigue");
        // Si cambia él mientras tanto, manda él.
        os.put(30, Speed { priority: IDLE, ..SLOW });
        eco.release(&os);
        assert_eq!((os.at(52), os.at(30), os.at(20)), (idle, Speed { priority: IDLE, ..PLAIN }, PLAIN));
    }

    #[test]
    fn nothing_opened_meanwhile_stays_slow() {
        let (os, mut eco) = (desk(), eco("hijos"));
        let at = play(&mut eco, &os, Instant::now());
        os.open(60, 30, "c:\\notas\\exportar.exe");
        os.open(61, 60, "c:\\otro\\discord.exe");
        assert_eq!(os.at(61).priority, BELOW_NORMAL, "Windows presta la prioridad baja");
        eco.tick(&os, scene(), &is_game, at + LOOK);
        assert_eq!((os.at(60), os.at(61)), (SLOW, PLAIN), "uno también es de fondo; el otro no se toca");
        // Otro que nace y no da tiempo a verlo, abierto por uno que ya no está.
        os.open(62, 60, "c:\\notas\\imprimir.exe");
        os.list.borrow_mut().retain(|(p, ..)| p.pid != 60);
        eco.release(&os);
        assert!(os.processes().iter().all(|p| os.at(p.pid) == PLAIN));
    }

    #[test]
    fn a_crash_does_not_leave_anything_slow() {
        let (os, mut first) = (desk(), eco("caida"));
        play(&mut first, &os, Instant::now());
        os.open(60, 30, "c:\\notas\\exportar.exe");
        let file = first.file.clone();
        drop(first);
        // Entre tanto se cerró uno y su número es ahora de otro, que va lento porque quiere.
        os.list.borrow_mut().retain(|(p, ..)| p.pid != 21);
        os.open(21, 1, "c:\\z\\z.exe");
        os.put(21, SLOW);
        let mut next = Eco::new(file.clone());
        next.recover(&os);
        assert_eq!((os.at(20), os.at(30), os.at(60), os.at(21)), (PLAIN, PLAIN, PLAIN, SLOW));
        assert!(!file.exists());
        next.recover(&os);
    }

    #[test]
    fn going_from_one_game_to_another_starts_over() {
        let (os, mut eco) = (desk(), eco("otro"));
        let at = play(&mut eco, &os, Instant::now());
        let other = Some(Scene { game: "Notas".into(), front: "c:\\notas\\notas.exe".into(), visible: vec![] });
        assert!(eco.tick(&os, other.clone(), &is_game, at));
        assert!(os.slow().is_empty());
        eco.tick(&os, other, &is_game, at + SETTLE);
        assert_eq!(os.slow(), [20, 21], "el de delante no se toca aunque no se conozca");
        eco.release(&os);
    }

    #[test]
    fn the_game_only_hides_its_own_screen() {
        use crate::state::WinInfo;
        let window = |hwnd, exe: &str, monitor, minimized| WinInfo { hwnd, exe: exe.into(), monitor, minimized, ..Default::default() };
        let mut shell = ShellSnapshot {
            windows: vec![window(1, "D:\\Juego.exe", 0, false), window(2, "C:\\tras.exe", 0, false), window(3, "C:\\lado.exe", 1, false), window(4, "C:\\abajo.exe", 1, true)],
            foreground: 1,
            foreground_exe: "D:\\Juego.exe".into(),
            fullscreen_monitor: Some(0),
            ..Default::default()
        };
        assert_eq!(Scene::new(&shell, String::new()).unwrap().visible, ["c:\\lado.exe"]);
        // En una ventana no tapa nada.
        shell.fullscreen_monitor = None;
        assert_eq!(Scene::new(&shell, String::new()).unwrap().visible.len(), 3);
        shell.foreground_exe.clear();
        assert!(Scene::new(&shell, String::new()).is_none());
    }
}
