//! La pestaña «Optimizar»: las funciones de Another's Toolbox dentro del propio Director.
//!
//! LightDesktop no tiene permisos de administrador ni los conserva:
//!
//! - **Leer** no los necesita. `LightDesktop.ps1 -Read` dice qué se puede hacer, qué está hecho
//!   ya y cuánto ocupa la basura, sin cambiar nada.
//! - **Aplicar** pide un permiso por tanda. Un proceso elevado recibe el plan entero, lo cruza
//!   con su catálogo, lo hace, deja el resultado donde solo escriben los administradores y
//!   termina. No queda nada elevado esperando órdenes de otros programas.
//!
//! Todo lo que se cambia queda en el historial del Toolkit y se puede deshacer desde aquí.

use crate::boots::{Boots, Effect};
use crate::brakes::{self, Brake};
use crate::state::Shared;
use crate::system::memory::Program;
use crate::{platform, toolkit};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::BufRead;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SCRIPT: &str = "LightDesktop.ps1";
/// Una lectura normal tarda segundos; medir un disco muy lleno, algo más.
const READ_LIMIT: Duration = Duration::from_secs(240);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Section {
    Clean,
    Tweaks,
    Privacy,
    Startup,
    Apps,
}

impl Section {
    pub const ALL: [Section; 5] = [Section::Clean, Section::Tweaks, Section::Privacy, Section::Startup, Section::Apps];

    pub fn label(self) -> &'static str {
        match self {
            Section::Clean => "Limpieza",
            Section::Tweaks => "Windows",
            Section::Privacy => "Privacidad",
            Section::Startup => "Arranque",
            Section::Apps => "Apps de fábrica",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Section::Clean => "Archivos temporales y cachés. Lo que se borra no se puede recuperar.",
            Section::Tweaks => "Ajustes de Windows que quitan ruido o liberan recursos.",
            Section::Privacy => "Telemetría y publicidad. No toca Defender ni Windows Update.",
            Section::Startup => "Lo que se abre al encender. Quitarlo de aquí no lo desinstala.",
            Section::Apps => "Aplicaciones que vienen con Windows. Se pueden reinstalar desde Microsoft Store.",
        }
    }

    fn parse(name: &str) -> Option<Section> {
        Some(match name {
            "clean" => Section::Clean,
            "tweaks" => Section::Tweaks,
            "privacy" => Section::Privacy,
            "startup" => Section::Startup,
            "apps" => Section::Apps,
            _ => return None,
        })
    }
}

/// Para qué sirve un ajuste de Windows. Lo que es cuestión de gusto no se recomienda a nadie: ni
/// se marca solo ni baja la nota.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Aim {
    /// Menos cosas en marcha.
    Speed,
    /// Sitio en el disco.
    Space,
    /// Menos avisos, anuncios e interrupciones.
    #[default]
    Calm,
    Taste,
}

impl Aim {
    pub fn label(self) -> &'static str {
        match self {
            Aim::Speed => "Rendimiento",
            Aim::Space => "Espacio en disco",
            Aim::Calm => "Menos ruido",
            Aim::Taste => "A tu gusto",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Aim::Speed => "Quitan procesos y servicios que casi nadie usa.",
            Aim::Space => "Archivos grandes que Windows guarda por si acaso.",
            Aim::Calm => "Sugerencias, anuncios y reinicios a destiempo.",
            Aim::Taste => "No hacen más rápido el equipo: cambian cómo se ve o se maneja.",
        }
    }

    fn of(id: &str) -> Self {
        match id {
            "Widgets" | "GameDVR" | "DisableFSO" | "BgApps" | "Services" | "SvcXbox" | "SvcHotspot" | "SvcParental" | "SvcPca" | "SvcDoSvc" | "Tasks" | "NetworkOpt" | "PowerPlan" | "SysMain" | "WSearch" | "OneDrive"
            | "DisableTransparency" | "DisableAnimations" | "FastStartup" => Aim::Speed,
            "Hibernate" | "Reserved" | "DisableStorageSense" => Aim::Space,
            "StartRec" | "Context" | "Explorer" | "Copilot" | "Chat" | "TaskbarAlignLeft" | "HideTaskView" | "ShowEndTask" | "DisableSnapAssist" | "ForceDarkMode" | "HideGalleryNav" | "HideHomeFolder" | "HideOneDriveNav"
            | "DisableMouseAccel" | "DisableStickyKeys" | "DisableDragTray" => Aim::Taste,
            _ => Aim::Calm,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemState {
    Pending,
    /// Hecho a medias: parte de lo que toca ya está como debe.
    Partial,
    Done,
    /// No hace nada en esta edición o versión de Windows.
    Na,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub info: String,
    #[serde(rename = "rec")]
    pub recommended: bool,
    pub state: ItemState,
    pub pending: u32,
    pub checks: u32,
    /// Bytes que ocupa. -1: Windows no deja medirlo sin permisos.
    pub size: i64,
    pub scope: String,
    pub locked: bool,
    #[serde(skip)]
    pub caution: bool,
    #[serde(skip)]
    pub aim: Aim,
    /// Arranque: memoria que usa ahora mismo. 0: no está en marcha o no se sabe.
    #[serde(skip)]
    pub memory: u64,
}

impl Item {
    fn tidy(mut self, section: Section, hard_disk: bool) -> Self {
        for prefix in ["OJO: ", "AVISO: ", "AVANZADO: "] {
            if let Some(rest) = self.info.strip_prefix(prefix) {
                self.info = capital(rest);
                self.caution = true;
            }
        }
        self.caution |= self.info.contains("OJO") || self.info.contains("AVISO") || self.info.contains("PARA SIEMPRE");
        if self.scope.is_empty() {
            self.name = accents(&self.name);
            self.info = accents(&self.info);
        }
        if self.id == "WSearch" {
            self.info.push_str(". El buscador de LightDesktop también usa ese índice");
        }
        if section == Section::Tweaks {
            self.aim = Aim::of(&self.id);
            self.recommended &= self.aim != Aim::Taste;
            match self.id.as_str() {
                // Quien graba sus partidas la echa en falta: que lo decida.
                "GameDVR" => {
                    self.recommended = false;
                    self.info = "Quita Game Bar: Win+G y grabar partidas dejan de funcionar. Merece la pena si no se usa".into();
                }
                // En un disco duro, el inicio rápido es lo que hace soportable el encendido.
                "FastStartup" if hard_disk => {
                    self.recommended = false;
                    self.info = "Con el disco duro de este equipo, el encendido tardaría bastante más".into();
                }
                _ => {}
            }
        }
        self
    }

    /// ¿Queda algo por hacer?
    pub fn actionable(&self) -> bool {
        !self.locked && matches!(self.state, ItemState::Pending | ItemState::Partial | ItemState::Unknown)
    }

    /// LightDesktop también arranca solo, y no va a recomendar que lo quiten.
    fn is_own(&self) -> bool {
        self.name.eq_ignore_ascii_case("LightDesktop")
    }

    fn progress(&self) -> Option<f32> {
        match self.state {
            ItemState::Done => Some(1.0),
            ItemState::Pending => Some(0.0),
            ItemState::Partial if self.checks > 0 => Some(1.0 - self.pending as f32 / self.checks as f32),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Past {
    pub name: String,
    pub section: String,
    pub when: String,
    pub keys: Vec<String>,
    /// Cuántos de esos cambios se pueden deshacer.
    pub back: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Phase {
    #[default]
    Idle,
    Reading,
    Ready,
    /// Windows está preguntando.
    Asking,
    Applying,
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub total: u32,
    pub step: u32,
    pub name: String,
    pub log: Vec<(Level, String)>,
    pub cancelling: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Info,
    Good,
    Warn,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// Por qué no se pudo; vacío si terminó.
    pub error: Option<String>,
    pub changes: u32,
    pub freed: u64,
    pub warnings: u32,
    pub restore: Option<bool>,
    pub cancelled: bool,
    pub undo: bool,
}

/// Lo que se pide al proceso elevado. Solo nombres: el código está al otro lado.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Plan {
    pub run: String,
    pub sid: String,
    pub restore: bool,
    pub clean: Vec<String>,
    pub tweaks: Vec<String>,
    pub privacy: Vec<String>,
    pub startup_off: Vec<String>,
    pub startup_on: Vec<String>,
    pub apps: Vec<String>,
    pub undo: Vec<String>,
}

#[derive(Default)]
pub struct View {
    pub phase: Phase,
    pub items: [Vec<Item>; 5],
    pub errors: Vec<(Section, String)>,
    /// La lectura no pudo ni empezar.
    pub failed: Option<String>,
    pub picked: BTreeSet<(Section, String)>,
    pub history: Vec<Past>,
    pub progress: Progress,
    pub outcome: Option<Outcome>,
    pub read_at: Option<Instant>,
    /// Lo que frena el equipo, de más a menos. `None`: aún no se ha mirado.
    pub brakes: Option<Vec<Brake>>,
    /// Arranques medidos antes y después de lo aplicado.
    pub effect: Option<Effect>,
    /// Arranques que faltan para poder comparar.
    pub missing_boots: Option<usize>,
    hard_disk: bool,
    picked_once: bool,
    cancel: Option<platform::Signal>,
}

impl View {
    pub fn section(&self, section: Section) -> &[Item] {
        &self.items[section as usize]
    }

    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Reading | Phase::Asking | Phase::Applying)
    }

    pub fn is_picked(&self, section: Section, id: &str) -> bool {
        self.picked.contains(&(section, id.to_string()))
    }

    pub fn pick(&mut self, section: Section, id: &str, on: bool) {
        let key = (section, id.to_string());
        if on {
            self.picked.insert(key);
        } else {
            self.picked.remove(&key);
        }
    }

    /// De lo recomendado, cuánto está hecho (0..1). `None` hasta que haya algo que contar.
    pub fn score(&self) -> Option<f32> {
        let done: Vec<f32> = [Section::Tweaks, Section::Privacy, Section::Startup]
            .iter()
            .flat_map(|s| self.section(*s))
            .filter(|i| i.recommended && !i.locked)
            .filter_map(Item::progress)
            .collect();
        (!done.is_empty()).then(|| done.iter().sum::<f32>() / done.len() as f32)
    }

    pub fn junk(&self) -> u64 {
        self.section(Section::Clean).iter().filter(|i| i.recommended && i.size > 0).map(|i| i.size as u64).sum()
    }

    pub fn picked_bytes(&self) -> u64 {
        self.section(Section::Clean).iter().filter(|i| i.size > 0 && self.is_picked(Section::Clean, &i.id)).map(|i| i.size as u64).sum()
    }

    pub fn picked_items(&self) -> impl Iterator<Item = (Section, &Item)> {
        Section::ALL.into_iter().flat_map(move |s| self.section(s).iter().filter(move |i| self.is_picked(s, &i.id)).map(move |i| (s, i)))
    }

    /// Marca lo recomendado que falte y no lleve un aviso.
    pub fn pick_recommended(&mut self) {
        self.picked = Section::ALL
            .into_iter()
            .filter(|s| *s != Section::Apps)
            .flat_map(|s| self.section(s).iter().filter(move |i| wanted(s, i)).map(move |i| (s, i.id.clone())))
            .collect();
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Items { section, items } => {
                let Some(section) = Section::parse(&section) else { return };
                let hard_disk = self.hard_disk;
                let list = &mut self.items[section as usize];
                for item in items.into_iter().map(|i| i.tidy(section, hard_disk)) {
                    match list.iter_mut().find(|i| i.id == item.id) {
                        Some(old) => *old = item,
                        None => list.push(item),
                    }
                }
                if section == Section::Clean {
                    list.sort_by_key(|i| (!i.recommended, -i.size));
                }
            }
            Event::Error { section, text } => {
                if let Some(section) = Section::parse(&section) {
                    self.errors.push((section, text.lines().next().unwrap_or_default().to_string()));
                }
            }
            Event::Steps { total } => self.progress.total = total,
            Event::Step { n, name } => {
                self.phase = Phase::Applying;
                self.progress.step = n;
                self.progress.name = accents(&name);
            }
            Event::Log { level, text } => {
                let level = match level.as_str() {
                    "Ok" => Level::Good,
                    "Warn" | "Error" => Level::Warn,
                    _ => Level::Info,
                };
                self.progress.log.push((level, accents(&text)));
            }
            Event::End { ok, text, changes, freed, warnings, restore, cancelled } => {
                if self.phase != Phase::Reading {
                    let error = (!ok).then(|| if text.is_empty() { "terminó con un error".into() } else { text });
                    self.outcome = Some(Outcome { error, changes, freed, warnings, restore, cancelled, undo: false });
                }
            }
            Event::Run {} | Event::Did {} | Event::Hello {} => {}
        }
    }

    /// Cuánta memoria usa ahora lo que arranca solo; lo que más gasta, primero.
    fn weigh_startup(&mut self, running: &[Program]) {
        let list = &mut self.items[Section::Startup as usize];
        for item in list.iter_mut().filter(|i| i.state != ItemState::Done) {
            let command = if item.info.to_lowercase().ends_with(".lnk") { platform::link_target(&item.info) } else { item.info.clone() };
            item.memory = brakes::memory_of(&brakes::programs_in(&command), running).unwrap_or(0);
        }
        list.sort_by_key(|i| std::cmp::Reverse(i.memory));
    }

    /// Lo que se puede quitar del arranque y está en marcha: cuántos y cuánta memoria.
    pub fn startup_cost(&self) -> (usize, u64) {
        let on: Vec<u64> = self.section(Section::Startup).iter().filter(|i| i.actionable() && i.memory > 0 && !i.is_own()).map(|i| i.memory).collect();
        (on.len(), on.iter().sum())
    }

    fn after_reading(&mut self) {
        // Primera vez: lo recomendado. Después se respeta lo que hubiera marcado, si sigue pendiente.
        if !std::mem::replace(&mut self.picked_once, true) {
            self.pick_recommended();
        } else {
            let items = &self.items;
            self.picked.retain(|(s, id)| items[*s as usize].iter().any(|i| &i.id == id && i.actionable()));
        }
        self.read_at = Some(Instant::now());
    }
}

fn wanted(section: Section, item: &Item) -> bool {
    let left = matches!(item.state, ItemState::Pending | ItemState::Partial);
    item.recommended && !item.caution && !item.locked && left && (section != Section::Clean || item.size != 0)
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Event {
    Hello {},
    Run {},
    Did {},
    Items {
        section: String,
        items: Vec<Item>,
    },
    Error {
        section: String,
        text: String,
    },
    Steps {
        total: u32,
    },
    Step {
        n: u32,
        name: String,
    },
    Log {
        level: String,
        text: String,
    },
    End {
        #[serde(default = "yes")]
        ok: bool,
        #[serde(default)]
        text: String,
        #[serde(default)]
        changes: u32,
        #[serde(default)]
        freed: u64,
        #[serde(default)]
        warnings: u32,
        #[serde(default)]
        restore: Option<bool>,
        #[serde(default)]
        cancelled: bool,
    },
}

fn yes() -> bool {
    true
}

// ---------------------------------------------------------------------------
// Leer
// ---------------------------------------------------------------------------

/// Recorre la salida de una lectura. Bloquea.
fn read_events(mut on: impl FnMut(Event)) -> Result<(), String> {
    let dir = toolkit::readable_copy()?;
    let mut child = platform::powershell_reader(&dir.join(SCRIPT), "-Read")?;
    let out = child.stdout.take().ok_or("PowerShell no devuelve nada")?;
    let child = Arc::new(parking_lot::Mutex::new(child));
    let (finished, guard) = (Arc::new(std::sync::atomic::AtomicBool::new(false)), child.clone());
    let done = finished.clone();
    // Si algo se cuelga dentro (un disco que no responde), no se queda para siempre.
    std::thread::spawn(move || {
        let start = Instant::now();
        while start.elapsed() < READ_LIMIT && !done.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(500));
        }
        if !done.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = guard.lock().kill();
        }
    });
    let mut complete = false;
    for line in std::io::BufReader::new(out).lines() {
        let Ok(line) = line else { break };
        if let Ok(event) = serde_json::from_str::<Event>(&line) {
            complete |= matches!(event, Event::End { .. });
            on(event);
        }
    }
    finished.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = child.lock().wait();
    if complete {
        Ok(())
    } else {
        Err("la lectura se cortó antes de terminar".into())
    }
}

/// Lee el estado del equipo en segundo plano. No hace nada si ya hay algo en marcha.
pub fn read(shared: &Arc<Shared>) {
    {
        let mut view = shared.optimize.lock();
        if view.busy() {
            return;
        }
        view.phase = Phase::Reading;
        view.errors.clear();
        view.failed = None;
        view.history = read_history();
    }
    let shared = shared.clone();
    std::thread::spawn(move || {
        // Primero lo que se sabe en un momento: el resto tarda.
        let facts = platform::pc_facts();
        let (running, load) = (crate::system::running_programs(), platform::memory_load());
        let moment = |startup| {
            let reboot = shared.probe.read().pending_reboot;
            let mut now = brakes::Moment::from_metrics(&shared.metrics.read(), reboot, &platform::system_drive());
            (now.programs, now.load) = (running.clone(), load);
            now.startup = startup;
            now.modest = if shared.low_end() { None } else { shared.modest() };
            now
        };
        {
            let boots = Boots::load();
            let mut view = shared.optimize.lock();
            view.hard_disk = facts.hard_disk == Some(true);
            view.brakes = Some(brakes::find(&facts, &moment((0, 0))));
            (view.effect, view.missing_boots) = (boots.effect(), boots.missing());
        }
        shared.repaint_all();
        let result = read_events(|event| {
            shared.optimize.lock().event(event);
            shared.repaint_all();
        });
        let mut view = shared.optimize.lock();
        view.phase = Phase::Ready;
        view.failed = result.err();
        view.after_reading();
        view.weigh_startup(&running);
        view.brakes = Some(brakes::find(&facts, &moment(view.startup_cost())));
        drop(view);
        shared.repaint_all();
    });
}

fn state_dir() -> Option<std::path::PathBuf> {
    platform::toolkit_dir().and_then(|d| Some(d.parent()?.join("Estado")))
}

fn read_history() -> Vec<Past> {
    #[derive(Deserialize)]
    struct File {
        entries: Vec<Past>,
    }
    let text = state_dir().and_then(|d| std::fs::read_to_string(d.join("historial.json")).ok());
    let mut list = text.and_then(|t| serde_json::from_str::<File>(&t).ok()).map(|f| f.entries).unwrap_or_default();
    for past in &mut list {
        past.name = accents(&past.name);
        past.section = accents(if past.section == "Debloat" { "Apps de fábrica" } else { &past.section });
        past.when = day_and_time(&past.when);
    }
    list
}

/// «2026-12-21T19:04:33» → «21 dic 2026, 19:04». Lo que no tenga esa forma se deja como está.
fn day_and_time(when: &str) -> String {
    const MONTHS: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
    let parts = || {
        let (year, month) = (when.get(..4)?, when.get(5..7)?.parse::<usize>().ok()?);
        let day: u32 = when.get(8..10)?.parse().ok()?;
        Some(format!("{day} {} {year}, {}", MONTHS.get(month.checked_sub(1)?)?, when.get(11..16)?))
    };
    parts().unwrap_or_else(|| when.to_string())
}

/// `--optimize-read`: la lectura entera en JSON, para mirarla sin interfaz.
pub fn report() -> serde_json::Value {
    let mut view = View { phase: Phase::Reading, ..Default::default() };
    let started = Instant::now();
    let facts = platform::pc_facts();
    let facts_ms = started.elapsed().as_millis() as u64;
    view.hard_disk = facts.hard_disk == Some(true);
    // Cuándo llegó cada parte: dice en qué se va el tiempo.
    let mut steps = Vec::new();
    let result = read_events(|event| {
        if let Event::Items { section, items } = &event {
            let name = if items.len() == 1 { format!("{section} {}", items[0].id) } else { section.clone() };
            steps.push(serde_json::json!({ "step": name, "ms": started.elapsed().as_millis() as u64 }));
        } else if matches!(event, Event::Hello {}) {
            steps.push(serde_json::json!({ "step": "listo", "ms": started.elapsed().as_millis() as u64 }));
        }
        view.event(event);
    });
    view.after_reading();
    let asked = Instant::now();
    let (running, load) = (crate::system::running_programs(), platform::memory_load());
    let programs_ms = asked.elapsed().as_millis() as u64;
    view.weigh_startup(&running);
    let mem_fraction = if load.total > 0 { 1.0 - load.free as f32 / load.total as f32 } else { 0.0 };
    let now = brakes::Moment { mem_total: load.total, mem_fraction, load, programs: running.clone(), startup: view.startup_cost(), ..Default::default() };
    let sections: serde_json::Map<String, serde_json::Value> = Section::ALL
        .into_iter()
        .map(|s| {
            let items: Vec<_> = view
                .section(s)
                .iter()
                .map(|i| serde_json::json!({ "id": i.id, "name": i.name, "state": format!("{:?}", i.state), "recommended": i.recommended, "caution": i.caution, "size": i.size, "pending": i.pending, "checks": i.checks, "memory": i.memory, "aim": i.aim.label(), "picked": view.is_picked(s, &i.id) }))
                .collect();
            (s.label().to_string(), items.into())
        })
        .collect();
    serde_json::json!({
        "ok": result.is_ok(),
        "error": result.err(),
        "ms": started.elapsed().as_millis() as u64,
        "steps": steps,
        "facts": format!("{facts:?}"),
        "facts_ms": facts_ms,
        "memory": { "total": load.total, "free": load.free, "committed": load.committed, "paging_file": load.paging_file, "paged": load.paged },
        "programs": running.iter().map(|p| serde_json::json!({ "name": p.name, "count": p.count, "private": p.private, "asked": p.asked, "graphics": p.graphics.iter().map(|(card, bytes)| serde_json::json!({ "card": card, "bytes": bytes })).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        "programs_ms": programs_ms,
        "logon": platform::logon_time(),
        "footprint": crate::system::footprint(),
        "brakes": brakes::find(&facts, &now).iter().map(|b| serde_json::json!({ "id": b.id, "title": b.title, "detail": b.detail, "weight": format!("{:?}", b.weight) })).collect::<Vec<_>>(),
        "score": view.score(),
        "junk": view.junk(),
        "errors": view.errors.iter().map(|(s, t)| format!("{}: {t}", s.label())).collect::<Vec<_>>(),
        "sections": sections,
        "history": read_history().iter().map(|p| serde_json::json!({ "name": p.name, "when": p.when, "section": p.section, "keys": p.keys, "back": p.back })).collect::<Vec<_>>(),
    })
}

// ---------------------------------------------------------------------------
// Aplicar
// ---------------------------------------------------------------------------

impl Plan {
    pub fn from_view(view: &View, restore: bool) -> Plan {
        let mut plan = Plan { restore, ..Default::default() };
        for (section, item) in view.picked_items() {
            let list = match section {
                Section::Clean => &mut plan.clean,
                Section::Tweaks => &mut plan.tweaks,
                Section::Privacy => &mut plan.privacy,
                Section::Startup => &mut plan.startup_off,
                Section::Apps => &mut plan.apps,
            };
            list.push(item.id.clone());
        }
        plan
    }

    pub fn is_empty(&self) -> bool {
        [&self.clean, &self.tweaks, &self.privacy, &self.startup_off, &self.startup_on, &self.apps, &self.undo].iter().all(|l| l.is_empty())
    }

    fn encoded(&self) -> String {
        base64(serde_json::to_string(self).unwrap_or_default().as_bytes())
    }
}

/// Lanza el plan en un proceso elevado. Windows pide permiso si hace falta.
fn launch(encoded: &str) -> Result<platform::AdminJob, String> {
    let elevated = platform::is_elevated();
    if elevated {
        toolkit::install()?;
    }
    if toolkit::status() == toolkit::Status::Ready {
        let dir = platform::toolkit_dir().ok_or("no se encuentra Program Files")?;
        platform::run_script_admin(&dir.join(SCRIPT), &format!("-Plan {encoded}"))
    } else if elevated {
        Err("la copia de Program Files no coincide con la que se acaba de escribir".into())
    } else {
        let exe = crate::update::exe_path().ok_or("no se sabe dónde está el programa")?;
        platform::run_admin_job(&exe, &format!("--optimize {encoded}"))
    }
}

/// `--optimize <plan>`: la primera vez el permiso se pide para LightDesktop, que deja la copia
/// protegida del Toolkit en su sitio, aplica el plan con ella y termina.
pub fn run_elevated(encoded: &str) -> Result<(), String> {
    if encoded.is_empty() || !encoded.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')) {
        return Err("el plan no es válido".into());
    }
    if !platform::is_elevated() {
        return Err("hacen falta permisos de administrador".into());
    }
    let job = launch(encoded)?;
    while job.running() {
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

fn new_run() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default();
    format!("{now:x}{:x}", std::process::id())
}

/// Aplica un plan de principio a fin contando lo que pasa. Bloquea.
fn run(mut plan: Plan, mut on: impl FnMut(Event), started: impl FnOnce(Option<platform::Signal>)) -> Result<(), String> {
    plan.run = new_run();
    plan.sid = platform::user_sid().ok_or("no se sabe con qué usuario se trabaja")?;
    let file = state_dir().ok_or("no se encuentra Program Files")?.join("ultimo.jsonl");
    let signal = platform::Signal::new(&format!("Local\\LightDesktop-Optimizar-{}", plan.run));
    let job = launch(&plan.encoded())?;
    started(signal);
    let mut seen = 0;
    loop {
        // Antes de leer: si ya había terminado, esta es la última lectura y está completa.
        let running = job.running();
        let text = std::fs::read(&file).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        // El archivo puede ser todavía el de la vez anterior.
        if platform::is_own_run(&text, &plan.run) {
            let whole = text.rfind('\n').map_or("", |end| &text[..end]);
            for line in whole.lines().skip(seen) {
                seen += 1;
                if let Ok(event) = serde_json::from_str::<Event>(line) {
                    let end = matches!(event, Event::End { .. });
                    on(event);
                    if end {
                        return Ok(());
                    }
                }
            }
        }
        if !running {
            return Err("se cerró antes de terminar; lo que diera tiempo a hacer está en el historial".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

pub fn apply(shared: &Arc<Shared>, plan: Plan) {
    {
        let mut view = shared.optimize.lock();
        if view.busy() || plan.is_empty() {
            return;
        }
        view.phase = Phase::Asking;
        view.outcome = None;
        view.progress = Progress::default();
    }
    let undo = !plan.undo.is_empty();
    let shared = shared.clone();
    std::thread::spawn(move || {
        let result = run(
            plan,
            |event| {
                shared.optimize.lock().event(event);
                shared.repaint_all();
            },
            |signal| {
                shared.optimize.lock().cancel = signal;
                shared.repaint_all();
            },
        );
        let outcome = {
            let mut view = shared.optimize.lock();
            view.phase = Phase::Ready;
            view.cancel = None;
            let outcome = view.outcome.get_or_insert_with(Default::default);
            outcome.undo = undo;
            if let Err(err) = result {
                outcome.error = Some(err);
            }
            outcome.clone()
        };
        if outcome.changes > 0 {
            crate::boots::note_change();
        }
        use crate::widgets::{ToastLevel, ToastLink};
        let level = if outcome.error.is_some() { ToastLevel::Error } else { ToastLevel::Success };
        shared.toast(outcome.title(), &outcome.text(), level, 8, Some(ToastLink::Tab(crate::state::Tab::Optimize)));
        // Se vuelve a mirar el equipo: lo que diga la pantalla es lo que hay, no lo que se pidió.
        read(&shared);
        shared.repaint_all();
    });
}

/// Pide parar entre un paso y el siguiente: nunca a mitad de un cambio.
pub fn cancel(shared: &Shared) {
    let mut view = shared.optimize.lock();
    if let Some(signal) = &view.cancel {
        signal.set();
        view.progress.cancelling = true;
    }
}

impl Outcome {
    pub fn title(&self) -> &'static str {
        match () {
            _ if self.error.is_some() => "No se pudo terminar",
            _ if self.cancelled => "Detenido",
            _ if self.undo => "Cambios deshechos",
            _ => "Equipo optimizado",
        }
    }

    pub fn text(&self) -> String {
        if let Some(err) = &self.error {
            return format!("{}.", capital(err.trim_end_matches('.')));
        }
        let mut parts = Vec::new();
        if self.freed > 0 {
            parts.push(format!("{} liberados", crate::system::fmt_bytes(self.freed)));
        }
        match self.changes {
            0 if self.freed > 0 => {}
            0 => parts.push("sin cambios".into()),
            1 => parts.push("1 cambio".into()),
            n => parts.push(format!("{n} cambios")),
        }
        match self.warnings {
            0 => {}
            1 => parts.push("1 aviso".into()),
            n => parts.push(format!("{n} avisos")),
        }
        if self.restore == Some(false) {
            parts.push("sin punto de restauración".into());
        }
        let mut text = format!("{}.", capital(&parts.join(" · ")));
        if self.changes > 0 {
            text.push_str(" Algunos se notan al reiniciar.");
        }
        text
    }
}

/// `--optimize-apply <JSON>`: aplica un plan sin interfaz y dice cómo fue.
pub fn apply_report(json: &str) -> serde_json::Value {
    let parsed: Result<serde_json::Value, _> = serde_json::from_str(json);
    let Ok(value) = parsed else { return serde_json::json!({ "ok": false, "error": "el plan no es JSON" }) };
    let list = |key: &str| -> Vec<String> { value[key].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default() };
    let plan = Plan {
        restore: value["restore"].as_bool().unwrap_or(false),
        clean: list("clean"),
        tweaks: list("tweaks"),
        privacy: list("privacy"),
        startup_off: list("startup_off"),
        startup_on: list("startup_on"),
        apps: list("apps"),
        undo: list("undo"),
        ..Default::default()
    };
    let mut view = View { phase: Phase::Asking, ..Default::default() };
    let result = run(plan, |event| view.event(event), |_| {});
    let outcome = view.outcome.clone().unwrap_or_default();
    let error = result.err().or(outcome.error);
    serde_json::json!({
        "ok": error.is_none(), "error": error, "changes": outcome.changes, "freed": outcome.freed, "warnings": outcome.warnings,
        "steps": view.progress.total, "log": view.progress.log.iter().map(|(l, t)| format!("[{l:?}] {t}")).collect::<Vec<_>>(),
    })
}

// ---------------------------------------------------------------------------
// Texto
// ---------------------------------------------------------------------------

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// El código del Toolkit está escrito sin tildes para que lo lea cualquier PowerShell.
const ACCENTS: &[(&str, &str)] = &[
    ("aceleracion", "aceleración"), ("activacion", "activación"), ("actualizacion", "actualización"), ("ahi", "ahí"), ("aplicacion", "aplicación"), ("area", "área"),
    ("aqui", "aquí"), ("asi", "así"), ("automatica", "automática"), ("automaticamente", "automáticamente"), ("automatico", "automático"), ("basica", "básica"), ("boton", "botón"),
    ("busqueda", "búsqueda"), ("busquedas", "búsquedas"), ("cache", "caché"), ("caido", "caído"), ("caidas", "caídas"), ("clasico", "clásico"), ("ira", "irá"), ("fabrica", "fábrica"), ("catalogo", "catálogo"), ("caracteristica", "característica"), ("conexion", "conexión"),
    ("configuracion", "configuración"), ("contrasena", "contraseña"), ("contrasenas", "contraseñas"), ("daran", "darán"), ("demostracion", "demostración"), ("despues", "después"),
    ("diagnostico", "diagnóstico"), ("diagnosticos", "diagnósticos"), ("dia", "día"), ("dias", "días"), ("edicion", "edición"), ("energia", "energía"), ("envia", "envía"), ("envian", "envían"),
    ("envio", "envío"), ("esta", "está"), ("estan", "están"), ("galeria", "Galería"), ("grabacion", "grabación"), ("hibernacion", "hibernación"), ("indexacion", "indexación"), ("informacion", "información"),
    ("instalacion", "instalación"), ("integracion", "integración"), ("linea", "línea"), ("mas", "más"), ("menu", "menú"), ("metricas", "métricas"), ("minimo", "mínimo"), ("movil", "móvil"),
    ("navegacion", "navegación"), ("ningun", "ningún"), ("opcion", "opción"), ("optimizacion", "optimización"), ("pagina", "página"), ("podra", "podrá"), ("proteccion", "protección"), ("proximo", "próximo"),
    ("quedo", "quedó"), ("quitala", "quítala"), ("rapida", "rápida"), ("rapido", "rápido"), ("restauracion", "restauración"), ("seccion", "sección"), ("sesion", "sesión"),
    ("sincronizacion", "sincronización"), ("suspension", "suspensión"), ("tambien", "también"), ("telefonia", "telefonía"), ("telefono", "teléfono"), ("telemetria", "telemetría"), ("ubicacion", "ubicación"),
    ("util", "útil"), ("version", "versión"), ("virtualizacion", "virtualización"),
];

fn accents(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if word.is_empty() {
            return;
        }
        let lower = word.to_lowercase();
        match ACCENTS.iter().find(|(plain, _)| *plain == lower) {
            Some((_, good)) if word.chars().next().is_some_and(char::is_uppercase) => out.push_str(&capital(good)),
            Some((_, good)) => out.push_str(good),
            None => out.push_str(word),
        }
        word.clear();
    };
    for c in text.chars() {
        // Lo que lleva barras, puntos o guiones bajos pegados es una ruta o un nombre técnico.
        if c.is_alphanumeric() || matches!(c, '\\' | '_' | '$') {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= chunk.len() { ALPHABET[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(view: &mut View, line: &str) {
        view.event(serde_json::from_str(line).expect(line));
    }

    fn sample() -> View {
        let mut view = View { phase: Phase::Reading, ..Default::default() };
        feed(&mut view, r#"{"t":"hello","edition":"Pro","build":26100}"#);
        feed(&mut view, r#"{"t":"items","section":"tweaks","items":[
            {"id":"Suggest","name":"Quitar sugerencias","info":"tips","rec":true,"state":"pending","pending":4,"checks":4},
            {"id":"Tasks","name":"Tareas","info":"","rec":true,"state":"partial","pending":1,"checks":4},
            {"id":"Services","name":"Servicios","info":"","rec":true,"state":"done","pending":0,"checks":9},
            {"id":"Chat","name":"Chat","info":"","rec":false,"state":"na"},
            {"id":"WSearch","name":"Indexacion","info":"Menos disco","rec":false,"state":"pending","pending":1,"checks":1}]}"#);
        feed(&mut view, r#"{"t":"items","section":"privacy","items":[{"id":"Raro","name":"Raro","info":"OJO: rompe cosas","rec":true,"state":"pending","pending":1,"checks":1}]}"#);
        feed(&mut view, r#"{"t":"items","section":"startup","items":[
            {"id":"REG|HKCU:Run|Actualizacion","name":"Actualizacion","info":"C:\\a.exe","scope":"Usuario","rec":true,"locked":false,"state":"pending"},
            {"id":"REG|HKCU:Run|Audio","name":"Audio","info":"","scope":"Usuario","rec":true,"locked":true,"state":"pending"}]}"#);
        feed(&mut view, r#"{"t":"items","section":"clean","items":[{"id":"TempUser","name":"Temporales","info":"","rec":true,"state":"pending","size":2048}]}"#);
        feed(&mut view, r#"{"t":"items","section":"clean","items":[{"id":"Recycle","name":"Papelera","info":"Borra PARA SIEMPRE","rec":false,"state":"pending","size":4096}]}"#);
        feed(&mut view, r#"{"t":"items","section":"clean","items":[{"id":"Edge","name":"Cache","info":"","rec":true,"state":"done","size":0}]}"#);
        feed(&mut view, r#"{"t":"end"}"#);
        view.phase = Phase::Ready;
        view.after_reading();
        view
    }

    #[test]
    fn dates_are_written_as_people_do() {
        assert_eq!(day_and_time("2026-12-21T19:04:33.12+01:00"), "21 dic 2026, 19:04");
        assert_eq!(day_and_time("2026-01-03 08:10:00"), "3 ene 2026, 08:10");
        for odd in ["", "ayer", "2026-13-01T10:00", "2026-12-21", "año 2026, día 3 ñ"] {
            assert_eq!(day_and_time(odd), odd);
        }
    }

    #[test]
    fn only_safe_recommended_things_start_picked() {
        let view = sample();
        let plan = Plan::from_view(&view, true);
        assert_eq!(plan.tweaks, ["Suggest", "Tasks"]);
        assert!(plan.privacy.is_empty(), "lo que lleva aviso no se marca solo");
        assert_eq!(plan.startup_off, ["REG|HKCU:Run|Actualizacion"], "lo protegido tampoco");
        assert_eq!(plan.clean, ["TempUser"]);
        assert!(plan.apps.is_empty() && plan.undo.is_empty() && plan.restore);
        assert_eq!(view.junk(), 2048);
        assert_eq!(view.picked_bytes(), 2048);
    }

    #[test]
    fn the_score_counts_what_is_half_done() {
        // Suggest 0, Tasks 3/4, Services 1, Raro 0, arranque 0 (el protegido no cuenta)
        assert!((sample().score().unwrap() - 1.75 / 5.0).abs() < 1e-5);
        assert_eq!(View::default().score(), None);
    }

    #[test]
    fn matters_of_taste_are_nobodys_recommendation() {
        let line = r#"{"t":"items","section":"tweaks","items":[
            {"id":"Context","name":"Menu clasico","info":"","rec":true,"state":"pending","pending":1,"checks":1},
            {"id":"GameDVR","name":"Game Bar","info":"","rec":true,"state":"pending","pending":1,"checks":1},
            {"id":"FastStartup","name":"Inicio rapido","info":"","rec":true,"state":"pending","pending":1,"checks":1}]}"#;
        for hard_disk in [false, true] {
            let mut view = View { phase: Phase::Reading, hard_disk, ..Default::default() };
            feed(&mut view, line);
            view.after_reading();
            let picked = Plan::from_view(&view, false).tweaks;
            // En un disco duro, quitar el inicio rápido alarga el encendido.
            assert_eq!(picked, if hard_disk { vec![] } else { vec!["FastStartup"] });
            assert_eq!(view.section(Section::Tweaks)[0].aim, Aim::Taste);
        }
    }

    #[test]
    fn startup_is_ordered_by_what_it_costs_now() {
        let mut view = sample();
        let running = [Program { name: "a.exe".into(), private: 700, ..Default::default() }];
        view.weigh_startup(&running);
        assert_eq!(view.section(Section::Startup)[0].memory, 700);
        assert_eq!(view.startup_cost(), (1, 700));
    }

    #[test]
    fn picks_survive_a_new_reading_only_while_pending() {
        let mut view = sample();
        view.pick(Section::Tweaks, "WSearch", true);
        view.pick(Section::Tweaks, "Tasks", false);
        feed(&mut view, r#"{"t":"items","section":"tweaks","items":[{"id":"Suggest","name":"x","info":"","rec":true,"state":"done","checks":4}]}"#);
        view.after_reading();
        assert_eq!(Plan::from_view(&view, false).tweaks, ["WSearch"]);
        assert_eq!(view.section(Section::Tweaks).len(), 5, "una lectura nueva sustituye, no duplica");
    }

    #[test]
    fn a_run_is_told_step_by_step() {
        let mut view = View { phase: Phase::Asking, ..Default::default() };
        for line in [
            r#"{"t":"run","run":"abc"}"#,
            r#"{"t":"steps","total":2}"#,
            r#"{"t":"step","n":1,"name":"Cache de Google Chrome","kind":"clean","id":"Chrome"}"#,
            r#"{"t":"log","level":"Ok","text":"Listo"}"#,
            r#"{"t":"did","n":1,"made":0,"freed":10}"#,
        ] {
            feed(&mut view, line);
        }
        assert_eq!((view.phase, view.progress.total, view.progress.step), (Phase::Applying, 2, 1));
        assert_eq!(view.progress.name, "Caché de Google Chrome");
        feed(&mut view, r#"{"t":"end","ok":true,"changes":3,"freed":1048576,"warnings":1,"restore":false,"cancelled":false}"#);
        let outcome = view.outcome.unwrap();
        assert_eq!(outcome.title(), "Equipo optimizado");
        assert!(outcome.text().contains("3 cambios · 1 aviso · sin punto de restauración"), "{}", outcome.text());
        let mut view = View { phase: Phase::Applying, ..Default::default() };
        feed(&mut view, r#"{"t":"end","ok":false,"text":"no hay permiso","changes":0,"freed":0}"#);
        assert_eq!(view.outcome.unwrap().text(), "No hay permiso.");
    }

    #[test]
    fn warnings_leave_the_text_and_mark_the_item() {
        let view = sample();
        let item = &view.section(Section::Privacy)[0];
        assert!(item.caution && item.info == "Rompe cosas");
        assert!(view.section(Section::Clean).iter().any(|i| i.id == "Recycle" && i.caution));
        assert_eq!(view.section(Section::Clean)[0].id, "TempUser", "lo recomendado va primero");
    }

    #[test]
    fn spanish_gets_its_accents_back_but_names_do_not_change() {
        assert_eq!(accents("Cache de Windows Update (mas de 7 dias)"), "Caché de Windows Update (más de 7 días)");
        assert_eq!(accents("Telemetria: C:\\cache\\Version y Cache_Data"), "Telemetría: C:\\cache\\Version y Cache_Data");
        let view = sample();
        assert_eq!(view.section(Section::Startup)[0].name, "Actualizacion", "el nombre de un programa es suyo");
    }

    #[test]
    fn base64_matches_the_standard() {
        for (plain, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("{\"a\":\"ñ\"}", "eyJhIjoiw7EifQ==")] {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
        assert!(run_elevated("abc; rm").is_err());
        assert!(run_elevated("").is_err());
    }
}
