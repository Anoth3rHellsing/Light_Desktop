//! Lo que frena este equipo, con datos suyos: la pantalla por debajo de sus hercios, la memoria
//! por debajo de su velocidad, Windows en un disco duro… Son cosas que se notan de verdad y que
//! ningún ajuste del registro arregla. Solo mira y explica; lo que se hace lo decide la persona.

use crate::optimize::Section;
use crate::system::gpu::{same_adapter, Card};
use crate::system::memory::{Load, Program};
use crate::system::{fmt_bytes, Metrics};

/// Una pantalla y lo más rápido que puede ir con su resolución actual.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    pub best_hz: u32,
}

/// Un módulo de memoria, según la placa.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stick {
    pub bytes: u64,
    /// Lo que admite, en millones de transferencias por segundo. 0: no se sabe.
    pub rated: u16,
    pub running: u16,
    /// Suelto, en una ranura (y no soldado a la placa).
    pub slotted: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    pub slots: usize,
    pub sticks: Vec<Stick>,
}

/// Lo que hay que preguntar a Windows. Es rápido y no pide permisos.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub screens: Vec<Screen>,
    pub memory: Memory,
    /// Windows está en un disco que gira.
    pub hard_disk: Option<bool>,
    /// No hay más tarjeta gráfica que la de emergencia de Windows.
    pub no_graphics: bool,
    /// Plan de energía Economizador.
    pub saving_plan: bool,
    /// Hasta dónde deja llegar al procesador el plan activo con el equipo enchufado, en tanto por ciento.
    pub cpu_limit: Option<u32>,
    /// Windows no avisa al disco de lo que se borra.
    pub trim_off: bool,
    pub cards: Vec<Card>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Weight {
    High,
    Medium,
    Low,
}

/// A dónde se va para arreglarlo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fix {
    /// Página de Configuración y texto del botón.
    Page(&'static str, &'static str),
    /// Una página del Panel de control de siempre, y texto del botón.
    Panel(&'static str, &'static str),
    Section(Section),
    /// El modo de LightDesktop para equipos modestos.
    LowEnd,
    /// No es cosa de Windows: el texto dice qué hacer.
    ByHand,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Brake {
    pub id: &'static str,
    pub weight: Weight,
    pub title: String,
    pub detail: String,
    pub fix: Fix,
}

/// Lo que ya sabe LightDesktop de sus mediciones.
#[derive(Clone, Debug, Default)]
pub struct Moment {
    pub mem_total: u64,
    /// Media reciente, no un pico.
    pub mem_fraction: f32,
    pub load: Load,
    pub programs: Vec<Program>,
    pub system_free: Option<(u64, u64)>,
    pub uptime_secs: u64,
    pub pending_reboot: bool,
    pub battery_saver: bool,
    pub on_battery: bool,
    /// Programas que arrancan solos y están en marcha: cuántos y cuánta memoria usan.
    pub startup: (usize, u64),
    /// Por qué convendría LowEnd, si aún está apagado.
    pub modest: Option<String>,
}

impl Moment {
    pub fn from_metrics(m: &Metrics, pending_reboot: bool, system_drive: &str) -> Self {
        let recent: Vec<f32> = m.mem_history.iter().rev().take(30).copied().collect();
        let mem_fraction = if recent.is_empty() { m.mem_fraction() } else { recent.iter().sum::<f32>() / recent.len() as f32 };
        Self {
            mem_total: m.mem_total,
            mem_fraction,
            system_free: m.disks.iter().find(|d| !system_drive.is_empty() && d.mount.to_lowercase().starts_with(&system_drive.to_lowercase())).map(|d| (d.free, d.total)),
            uptime_secs: m.uptime_secs,
            pending_reboot,
            battery_saver: m.battery.is_some_and(|b| b.saver),
            on_battery: m.battery.is_some_and(|b| !b.plugged),
            ..Default::default()
        }
    }
}

const GB: u64 = 1 << 30;

/// A partir de aquí, la memoria está llena.
const FULL: f32 = 0.85;

/// ¿Se ha pedido más memoria de la que hay, y se nota? Algo de paginación es normal, y pedir de más sin
/// usarlo, también. Por eso hacen falta las tres cosas: más pedido que memoria física; 1 GB ya en el
/// disco (en equipos pequeños, la décima parte de su memoria), y que con eso de vuelta en la RAM
/// estuviera llena. No basta con mirar la RAM: Windows la vacía a costa del disco y parece que sobra.
fn spilling(now: &Moment) -> bool {
    let whole = now.mem_total as f32;
    now.load.committed > now.mem_total && now.load.paged >= GB.min(now.mem_total / 10) && now.mem_fraction * whole + now.load.paged as f32 > FULL * whole
}

/// Por debajo de esto, lo que gasta la gráfica no merece una línea.
const GRAPHICS_WORTH_SAYING: u64 = 200 << 20;

/// «Tal programa (15 procesos, 6,0 GB)» de los tres que más.
fn heaviest(programs: &[Program], bytes: impl Fn(&Program) -> u64) -> String {
    let mut list: Vec<&Program> = programs.iter().filter(|p| bytes(p) > 0).collect();
    list.sort_by_key(|p| std::cmp::Reverse(bytes(p)));
    let told = list.iter().take(3).map(|p| {
        let count = if p.count > 1 { format!("{} procesos, ", p.count) } else { String::new() };
        let graphics = if p.by_graphics() >= GRAPHICS_WORTH_SAYING { format!(", {} por la gráfica", fmt_bytes(p.by_graphics())) } else { String::new() };
        format!("{} ({count}{}{graphics})", p.label(), fmt_bytes(bytes(p)))
    });
    told.collect::<Vec<_>>().join(", ")
}

/// Lo que tiene que gastar un programa por otra gráfica para avisar: menos no se nota ni con 8 GB, y los
/// contadores de Windows no son tan finos.
const BORROWED: u64 = 400 << 20;

/// Dibujan en cualquier gráfica que tenga una pantalla, y con cuál van no se elige.
const DRAWS_EVERYWHERE: [&str; 2] = ["dwm.exe", "csrss.exe"];

/// La gráfica de la pantalla principal, y los programas que gastan memoria del equipo a través de otra
/// con menos memoria propia: con cuál y cuánta. En un portátil suele ser al revés (la pantalla va con la
/// integrada y los juegos con la buena) y ahí no hay nada que arreglar.
fn on_another_card<'a>(cards: &'a [Card], programs: &'a [Program]) -> Option<(&'a Card, Vec<(&'a Program, &'a Card, u64)>)> {
    let main = cards.iter().find(|c| c.main_screen)?;
    let lesser = |adapter: &str| cards.iter().find(|c| !c.main_screen && c.own_memory < main.own_memory && same_adapter(adapter, &c.key));
    let spent = programs.iter().filter(|p| !DRAWS_EVERYWHERE.iter().any(|name| p.name.eq_ignore_ascii_case(name)));
    let mut found: Vec<_> = spent.flat_map(|p| p.graphics.iter().filter_map(move |(adapter, bytes)| Some((p, lesser(adapter)?, *bytes)))).filter(|(_, _, bytes)| *bytes >= BORROWED).collect();
    found.sort_by_key(|(_, _, bytes)| std::cmp::Reverse(*bytes));
    (!found.is_empty()).then_some((main, found))
}

pub fn find(facts: &Facts, now: &Moment) -> Vec<Brake> {
    let mut found = Vec::new();
    let mut add = |id, weight, title: String, detail: String, fix| found.push(Brake { id, weight, title, detail, fix });

    if facts.no_graphics {
        add(
            "graficos",
            Weight::High,
            "Falta el controlador de la tarjeta gráfica".into(),
            "Windows está dibujando con el procesador: los juegos y los vídeos van a tirones. Instala el controlador de NVIDIA, AMD o Intel, o deja que lo busque Windows Update.".into(),
            Fix::Page("ms-settings:windowsupdate-optionalupdates", "Buscar controlador"),
        );
    }
    if facts.hard_disk == Some(true) {
        add(
            "disco-duro",
            Weight::High,
            "Windows está en un disco duro, no en un SSD".into(),
            "Es lo que más alarga el encendido y el abrir programas. Pasarlo a un SSD se nota más que todos los ajustes de esta pestaña juntos.".into(),
            Fix::ByHand,
        );
    }
    for screen in facts.screens.iter().filter(|s| s.hz > 1 && s.best_hz >= s.hz + 10) {
        // En batería, bajar los hercios suele ser cosa del propio portátil.
        let weight = if now.on_battery { Weight::Low } else { Weight::High };
        add(
            "hercios",
            weight,
            format!("La pantalla va a {} Hz y puede ir a {}", screen.hz, screen.best_hz),
            format!("A {}×{} se vería más fluido sin que cueste nada en el escritorio. Se cambia en la configuración avanzada de pantalla.", screen.width, screen.height),
            Fix::Page("ms-settings:display-advanced", "Cambiar hercios"),
        );
    }

    let (full, spilling) = (now.mem_fraction > FULL, spilling(now));
    if now.mem_total > 0 && (full || spilling) {
        let title = if full { format!("La memoria está al {:.0} %", now.mem_fraction * 100.0) } else { format!("Los programas piden {} de memoria y hay {}", fmt_bytes(now.load.committed), fmt_bytes(now.mem_total)) };
        // Con parte en el disco, lo que se ve en la RAM engaña: el más glotón puede ser el que ya no está.
        let (why, who) = if spilling {
            (format!("Lo que no cabe va al disco, que es mucho más lento: ahora hay {} allí.", fmt_bytes(now.load.paged)), heaviest(&now.programs, Program::wanted))
        } else if now.load.paging_file == Some(0) {
            ("Si se llena del todo, sin archivo de paginación los programas fallan o se cierran.".to_string(), heaviest(&now.programs, Program::in_ram))
        } else {
            ("Cuando se llena, Windows usa el disco en su lugar y todo se arrastra.".to_string(), heaviest(&now.programs, Program::in_ram))
        };
        let who = if who.is_empty() { who } else { format!(" Lo que más {}: {who}.", if spilling { "pide" } else { "usa" }) };
        add("memoria-llena", if now.mem_fraction > 0.93 { Weight::High } else { Weight::Medium }, title, why + &who, Fix::Section(Section::Startup));
    } else if now.mem_total > 0 && now.mem_total < 5 * GB {
        add(
            "poca-memoria",
            Weight::Medium,
            format!("El equipo tiene {} de memoria", fmt_bytes(now.mem_total)),
            "Es justo para Windows 11. Cuantos menos programas arranquen solos, más queda para lo que se está usando.".into(),
            Fix::Section(Section::Startup),
        );
    }
    if let Some((main, found)) = on_another_card(&facts.cards, &now.programs) {
        let (program, card, bytes) = found[0];
        let also: Vec<String> = found.iter().skip(1).filter(|(p, _, _)| p.name != program.name).take(2).map(|(p, _, bytes)| format!("{} ({})", p.label(), fmt_bytes(*bytes))).collect();
        let also = if also.is_empty() { String::new() } else { format!(" También {}.", also.join(" y ")) };
        add(
            "otra-grafica",
            Weight::Medium,
            format!("{} usa {} de memoria por otra gráfica", program.label(), fmt_bytes(bytes)),
            format!("Según Windows, y es aproximado: dibuja con {}, que coge memoria del equipo, y no con {}, la de tu pantalla.{also} En Gráficos se elige con cuál va cada programa, aunque alguno decide por su cuenta. Cuenta al volver a abrirlo.", card.name, main.name),
            Fix::Page("ms-settings:display-advancedgraphics", "Elegir gráfica"),
        );
    }
    if now.load.paging_file == Some(0) {
        add(
            "sin-paginacion",
            // Con mucha memoria hay quien lo quita y no lo echa de menos.
            if now.mem_total >= 31 * GB { Weight::Low } else { Weight::Medium },
            "Windows no tiene archivo de paginación".into(),
            "Si la memoria se llena, los programas fallan o se cierran en vez de ir más lentos. Lo normal es que lo administre Windows: en Rendimiento › Opciones avanzadas › Memoria virtual.".into(),
            Fix::Panel("sysdm.cpl,,3", "Ver opciones"),
        );
    }
    let slow = facts.memory.sticks.iter().filter(|s| s.running > 0 && s.rated > s.running && (s.rated - s.running) as f32 > s.rated as f32 * 0.05);
    if let Some(stick) = slow.max_by_key(|s| s.rated - s.running) {
        add(
            "memoria-lenta",
            Weight::Medium,
            format!("La memoria va a {} y admite {}", stick.running, stick.rated),
            "Suele faltar activar su perfil (XMP o EXPO) en la BIOS de la placa. En juegos que dependen del procesador se nota.".into(),
            Fix::ByHand,
        );
    }
    if let ([only], true) = (&facts.memory.sticks[..], facts.memory.slots > 1) {
        if only.slotted {
            add(
                "un-modulo",
                Weight::Low,
                "Hay un solo módulo de memoria".into(),
                format!("Con dos iguales la memoria trabaja el doble de ancha; con gráficos integrados puede ser mucha diferencia. Ahora hay uno de {} y {} ranuras.", fmt_bytes(only.bytes), facts.memory.slots),
                Fix::ByHand,
            );
        }
    }

    if let Some((free, total)) = now.system_free.filter(|(_, total)| *total > 0) {
        use crate::system::health::{disk_level, Level};
        let level = disk_level(free as f32 / total as f32);
        if matches!(level, Level::Warn | Level::Bad) {
            add(
                "sin-sitio",
                if level == Level::Bad { Weight::High } else { Weight::Medium },
                format!("Quedan {} libres en el disco de Windows", fmt_bytes(free)),
                "Con el disco casi lleno, las actualizaciones fallan y la memoria de intercambio no tiene sitio.".into(),
                Fix::Section(Section::Clean),
            );
        }
    }
    // En un disco duro no hace nada: solo cuenta si se sabe que es un SSD.
    if facts.trim_off && facts.hard_disk == Some(false) {
        add(
            "trim-apagado",
            Weight::Low,
            "Windows no avisa al SSD de lo que se borra".into(),
            "Es lo que se llama TRIM, y sin él escribir se va haciendo más lento con el tiempo. Se enciende en un Terminal de administrador con: fsutil behavior set DisableDeleteNotify 0".into(),
            Fix::ByHand,
        );
    }
    if facts.saving_plan && !now.on_battery {
        add(
            "plan-ahorro",
            Weight::High,
            "El plan de energía es Economizador".into(),
            "Mantiene el procesador lento aunque el equipo esté enchufado. Con Equilibrado gasta casi lo mismo en reposo y responde antes.".into(),
            Fix::Page("ms-settings:powersleep", "Cambiar plan"),
        );
    } else if now.battery_saver {
        add("ahorro", Weight::Low, "El ahorro de batería está encendido".into(), "Baja el rendimiento a propósito. Enchufa el equipo para jugar o para trabajo pesado.".into(), Fix::Page("ms-settings:batterysaver", "Ver ahorro"));
    }
    // Con el Economizador, cambiar de plan ya lo arregla.
    if let Some(limit) = facts.cpu_limit.filter(|limit| (1..100).contains(limit) && !facts.saving_plan) {
        add(
            "procesador-limitado",
            match limit {
                _ if now.on_battery => Weight::Low,
                0..=80 => Weight::High,
                _ => Weight::Medium,
            },
            format!("Enchufado, el procesador no pasa del {limit} %"),
            "Lo pone el plan de energía. Hay quien lo baja a propósito, para menos ruido o calor; si no es tu caso, súbelo a 100 % en Administración de energía del procesador › Estado máximo.".into(),
            Fix::Panel("powercfg.cpl,,3", "Ver el plan"),
        );
    }
    let (count, bytes) = now.startup;
    if count >= 3 && bytes > now.mem_total / 20 {
        add(
            "arranque",
            if bytes > now.mem_total / 8 { Weight::Medium } else { Weight::Low },
            format!("{count} programas que arrancan solos usan {}", fmt_bytes(bytes)),
            "Quitarlos del arranque no los desinstala: se abren cuando hacen falta.".into(),
            Fix::Section(Section::Startup),
        );
    }
    if let Some(why) = &now.modest {
        add("modesto", Weight::Medium, "Es un equipo modesto: LowEnd le quita trabajo".into(), format!("Por esto: {why}. Con LowEnd, LightDesktop deja los efectos, apenas mide nada y se aparta del todo al jugar."), Fix::LowEnd);
    }
    if now.pending_reboot {
        add("reinicio", Weight::Low, "Windows espera un reinicio".into(), "Hay una actualización a medio instalar. Hasta reiniciar puede ir más lento.".into(), Fix::Page("ms-settings:windowsupdate", "Ver actualización"));
    } else if now.uptime_secs > 14 * 86_400 {
        add(
            "encendido",
            Weight::Low,
            format!("El equipo lleva {} días sin reiniciarse", now.uptime_secs / 86_400),
            "Apagar no siempre cuenta: con el inicio rápido, Windows guarda parte de lo que había. Reiniciar sí lo limpia.".into(),
            Fix::ByHand,
        );
    }
    found.sort_by_key(|b| b.weight);
    found
}

/// Los módulos de memoria que declara la placa (tabla SMBIOS tal cual la da Windows). No se fía de
/// ningún tamaño: una tabla rota da menos módulos, no un fallo.
pub fn parse_smbios(raw: &[u8]) -> Memory {
    let mut memory = Memory::default();
    // Cabecera de Windows: 4 bytes de versión y 4 con el largo de la tabla.
    let mut rest = raw.get(8..).unwrap_or_default();
    while rest.len() >= 4 {
        let (kind, len) = (rest[0], rest[1] as usize);
        if len < 4 || len > rest.len() || kind == 127 {
            break;
        }
        let fields = &rest[..len];
        let word = |at: usize| fields.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        if kind == 17 {
            memory.slots += 1;
            let bytes = match word(0x0C) {
                0 | 0xFFFF => 0,
                0x7FFF => fields.get(0x1C..0x20).map_or(0, |b| (u32::from_le_bytes([b[0], b[1], b[2], b[3]]) & 0x7FFF_FFFF) as u64) << 20,
                kb if kb & 0x8000 != 0 => ((kb & 0x7FFF) as u64) << 10,
                mb => (mb as u64) << 20,
            };
            if bytes > 0 {
                let speed = |v: u16| if v == 0xFFFF { 0 } else { v };
                // 9: DIMM; 13: SODIMM.
                memory.sticks.push(Stick { bytes, rated: speed(word(0x15)), running: speed(word(0x20)), slotted: matches!(fields.get(0x0E), Some(9 | 13)) });
            }
        }
        // Detrás van sus textos, acabados en dos ceros.
        let texts = &rest[len..];
        let Some(end) = texts.windows(2).position(|w| w == [0, 0]) else { break };
        rest = &texts[end + 2..];
    }
    memory
}

/// Los programas que nombra una orden de arranque. `Update.exe --processStart Discord.exe` son dos.
pub fn programs_in(command: &str) -> Vec<String> {
    let lower = command.to_lowercase();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find(".exe") {
        let end = from + at + 4;
        let start = lower[..end].rfind(['\\', '/', '"', '\'', '=']).map_or(0, |i| i + 1).max(from);
        let name = lower[start..end].trim();
        // Sin barras de por medio, el nombre es la última palabra.
        let name = if start == from && from > 0 { name.rsplit(' ').next().unwrap_or(name) } else { name };
        // Los que solo sirven para abrir a otro no dicen nada de quién gasta.
        if !name.is_empty() && !matches!(name, "rundll32.exe" | "cmd.exe" | "powershell.exe" | "wscript.exe" | "explorer.exe") && !found.iter().any(|f| f == name) {
            found.push(name.to_string());
        }
        from = end;
    }
    found
}

/// Memoria que usan ahora esos programas (la suma de sus procesos). `None`: no están en marcha.
pub fn memory_of(programs: &[String], running: &[Program]) -> Option<u64> {
    let total: u64 = running.iter().filter(|p| programs.iter().any(|name| p.name.eq_ignore_ascii_case(name))).map(Program::in_ram).sum();
    (total > 0).then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(facts: &Facts, now: &Moment) -> Vec<&'static str> {
        find(facts, now).iter().map(|b| b.id).collect()
    }

    const MB: u64 = 1 << 20;

    fn program(name: &str, count: usize, private: u64, asked: u64) -> Program {
        Program { name: name.into(), count, private, asked, graphics: Vec::new() }
    }

    fn brake(facts: &Facts, now: &Moment, id: &str) -> Option<Brake> {
        find(facts, now).into_iter().find(|b| b.id == id)
    }

    #[test]
    fn a_healthy_computer_has_nothing_to_say() {
        let facts = Facts {
            screens: vec![Screen { width: 1920, height: 1080, hz: 59, best_hz: 60 }],
            memory: Memory { slots: 4, sticks: vec![Stick { bytes: 8 * GB, rated: 3200, running: 3200, slotted: true }; 2] },
            hard_disk: Some(false),
            ..Default::default()
        };
        let now = Moment { mem_total: 16 * GB, mem_fraction: 0.4, system_free: Some((200 * GB, 500 * GB)), uptime_secs: 3600, startup: (6, 100 << 20), ..Default::default() };
        assert!(ids(&facts, &now).is_empty(), "{:?}", find(&facts, &now));
        // Sin datos tampoco se inventa nada.
        assert!(ids(&Facts::default(), &Moment::default()).is_empty());
    }

    #[test]
    fn the_worst_comes_first() {
        let facts = Facts {
            screens: vec![Screen { width: 2560, height: 1440, hz: 60, best_hz: 144 }],
            memory: Memory { slots: 2, sticks: vec![Stick { bytes: 4 * GB, rated: 3200, running: 2133, slotted: true }] },
            hard_disk: Some(true),
            ..Default::default()
        };
        let now = Moment { mem_total: 4 * GB, mem_fraction: 0.6, system_free: Some((2 * GB, 100 * GB)), startup: (4, GB), ..Default::default() };
        assert_eq!(ids(&facts, &now), ["disco-duro", "hercios", "sin-sitio", "poca-memoria", "memoria-lenta", "arranque", "un-modulo"]);
        // En batería, menos hercios es lo esperable.
        let unplugged = Moment { on_battery: true, ..now };
        assert_eq!(find(&facts, &unplugged).iter().find(|b| b.id == "hercios").unwrap().weight, Weight::Low);
    }

    /// 16 GB al 82 %, con 23 pedidos y 2,5 en el disco.
    fn overbooked() -> Moment {
        let mut drawing = program("dibujo.exe", 1, 50 * MB, 60 * MB);
        drawing.graphics = vec![("luid_0x00000000_0x0000A001_phys_0".into(), 850 * MB)];
        Moment {
            mem_total: 16 * GB,
            mem_fraction: 0.82,
            load: Load { total: 16 * GB, free: 3 * GB, committed: 23 * GB, paging_file: Some(9 * GB), paged: 2560 * MB },
            programs: vec![program("taller.exe", 15, 6 * GB, 8 * GB), drawing, program("nota.exe", 1, 90 * MB, 100 * MB), program("dormido.exe", 2, 20 * MB, 3 * GB)],
            ..Default::default()
        }
    }

    #[test]
    fn asking_for_more_memory_than_there_is_counts_as_full() {
        let now = overbooked();
        let full = brake(&Facts::default(), &now, "memoria-llena").unwrap();
        assert_eq!((full.weight, full.title.as_str()), (Weight::Medium, "Los programas piden 23,0 GB de memoria y hay 16,0 GB"));
        // El que Windows ya ha mandado al disco también sale.
        assert!(full.detail.contains("Taller (15 procesos, 8,0 GB), Dormido (2 procesos, 3,0 GB), Dibujo (900 MB, 850 MB por la gráfica)."), "{}", full.detail);
        assert!(full.detail.contains("ahora hay 2,5 GB allí"), "{}", full.detail);

        // Sin pasarse de lo que hay, lo de siempre: a partir del 85 %, y por lo que ocupan ahora.
        let fits = Moment { load: Load { committed: 14 * GB, ..now.load }, ..overbooked() };
        assert_eq!(brake(&Facts::default(), &fits, "memoria-llena"), None);
        let full = brake(&Facts::default(), &Moment { mem_fraction: 0.9, ..fits }, "memoria-llena").unwrap();
        assert_eq!(full.title, "La memoria está al 90 %");
        assert!(full.detail.contains("Lo que más usa: Taller (15 procesos, 6,0 GB), Dibujo (900 MB, 850 MB por la gráfica), Nota (90,0 MB)."), "{}", full.detail);
    }

    #[test]
    fn a_little_paging_is_normal() {
        let with = |total: u64, fraction: f32, committed: u64, paged: u64| spilling(&Moment { mem_total: total, mem_fraction: fraction, load: Load { committed, paged, ..Default::default() }, ..Default::default() });
        assert!(with(16 * GB, 0.80, 17 * GB, GB));
        assert!(with(16 * GB, 0.15, 18 * GB, 15 * GB), "la RAM parece libre porque está todo en el disco");
        assert!(!with(16 * GB, 0.82, 23 * GB, 600 * MB), "poco en el disco");
        assert!(!with(16 * GB, 0.82, 15 * GB, 3 * GB), "lo pedido cabe");
        assert!(!with(16 * GB, 0.50, 23 * GB, 3 * GB), "cabría de sobra");
        // En un equipo pequeño se nota con menos.
        assert!(with(4 * GB, 0.80, 5 * GB, 500 * MB));
        assert!(!with(0, 0.0, 0, 0));
    }

    fn two_cards() -> Facts {
        let card = |low: u32, name: &str, own_memory, main_screen| Card { key: crate::system::gpu::luid_key(0, low), name: name.into(), own_memory, main_screen };
        Facts { cards: vec![card(0xA001, "Integrada", 512 * MB, false), card(0xD3B1, "Dedicada", 8 * GB, true)], ..Default::default() }
    }

    #[test]
    fn programs_on_the_other_card_are_told() {
        let (facts, mut now) = (two_cards(), overbooked());
        let found = brake(&facts, &now, "otra-grafica").unwrap();
        assert_eq!(found.title, "Dibujo usa 850 MB de memoria por otra gráfica");
        assert!(found.detail.contains("Según Windows") && found.detail.contains("con Integrada") && found.detail.contains("con Dedicada") && !found.detail.contains("También"), "{}", found.detail);
        assert_eq!(found.fix, Fix::Page("ms-settings:display-advancedgraphics", "Elegir gráfica"));
        // Las ventanas las dibuja Windows en todas; poco gasto no se cuenta; y otro más, en la misma tarjeta.
        for (name, bytes, told) in [("dwm.exe", 900 * MB, false), ("poco.exe", 399 * MB, false), ("visor.exe", 400 * MB, true)] {
            now.programs.push(Program { graphics: vec![("luid_0x00000000_0x0000a001_phys_0".into(), bytes)], ..program(name, 1, MB, MB) });
            assert_eq!(brake(&facts, &now, "otra-grafica").unwrap().detail.contains("También Visor (400 MB)."), told);
        }
        // Sin saber cuál lleva la pantalla, o si la otra es la buena (un portátil), no se dice nada.
        let mut laptop = two_cards();
        laptop.cards.iter_mut().for_each(|c| c.main_screen = !c.main_screen);
        now.programs[1].graphics[0].0 = "luid_0x00000000_0x0000D3B1_phys_0".into();
        assert_eq!(brake(&laptop, &now, "otra-grafica"), None);
        laptop.cards.iter_mut().for_each(|c| c.main_screen = false);
        assert_eq!(brake(&laptop, &now, "otra-grafica"), None);
    }

    #[test]
    fn settings_that_hold_the_computer_back() {
        let facts = Facts { trim_off: true, hard_disk: Some(false), cpu_limit: Some(80), ..Default::default() };
        let now = Moment { mem_total: 16 * GB, load: Load { paging_file: Some(0), ..Default::default() }, ..Default::default() };
        assert_eq!(ids(&facts, &now), ["procesador-limitado", "sin-paginacion", "trim-apagado"]);
        // TRIM no pinta nada en un disco duro; tampoco se avisa si no se sabe qué disco es.
        for disk in [Some(true), None] {
            assert_eq!(brake(&Facts { hard_disk: disk, ..facts.clone() }, &now, "trim-apagado"), None);
        }
        assert_eq!(brake(&Facts { cpu_limit: Some(99), ..Default::default() }, &now, "procesador-limitado").unwrap().weight, Weight::Medium);
        for (limit, saving_plan) in [(Some(100), false), (Some(0), false), (None, false), (Some(50), true)] {
            assert_eq!(brake(&Facts { cpu_limit: limit, saving_plan, ..Default::default() }, &now, "procesador-limitado"), None);
        }
        // Sin saber si hay archivo de paginación, no se da por hecho que falte.
        assert!(ids(&Facts::default(), &Moment { mem_total: 16 * GB, ..Default::default() }).is_empty());
        let full = brake(&Facts::default(), &Moment { mem_fraction: 0.9, ..now }, "memoria-llena").unwrap();
        assert!(!full.detail.contains("usa el disco"), "{}", full.detail);
    }

    /// Un módulo (tipo 17) con sus campos hasta la velocidad configurada.
    fn module(size: u16, extended: u32, rated: u16, running: u16) -> Vec<u8> {
        let mut m = vec![0u8; 0x22];
        (m[0], m[1], m[0x0E]) = (17, 0x22, 9);
        m[0x0C..0x0E].copy_from_slice(&size.to_le_bytes());
        m[0x15..0x17].copy_from_slice(&rated.to_le_bytes());
        m[0x1C..0x20].copy_from_slice(&extended.to_le_bytes());
        m[0x20..0x22].copy_from_slice(&running.to_le_bytes());
        m.extend(b"DIMM A\0Marca\0\0");
        m
    }

    #[test]
    fn memory_modules_are_read_from_the_board() {
        let mut raw = vec![0u8; 8];
        raw.extend([0, 5, 0, 0, 1, 0, 0]); // otra tabla, sin textos
        raw.extend(module(8192, 0, 3200, 2133));
        raw.extend(module(0, 0, 0, 0));
        raw.extend(module(0x7FFF, 32768, 6000, 0xFFFF));
        raw.extend([127, 4, 0, 0, 0, 0]);
        let memory = parse_smbios(&raw);
        assert_eq!(memory.slots, 3);
        assert_eq!(memory.sticks, [Stick { bytes: 8 * GB, rated: 3200, running: 2133, slotted: true }, Stick { bytes: 32 * GB, rated: 6000, running: 0, slotted: true }]);
        // Cortada por cualquier sitio, no revienta.
        for end in 0..raw.len() {
            parse_smbios(&raw[..end]);
        }
        parse_smbios(&[255; 64]);
    }

    #[test]
    fn startup_commands_name_their_programs() {
        assert_eq!(programs_in(r#""C:\Program Files\Steam\steam.exe" -silent"#), ["steam.exe"]);
        assert_eq!(programs_in(r"C:\Users\yo\AppData\Local\Discord\Update.exe --processStart Discord.exe"), ["update.exe", "discord.exe"]);
        assert_eq!(programs_in(r"C:\Program Files\Mi Programa\Mi Programa.exe /tray"), ["mi programa.exe"]);
        assert_eq!(programs_in(r"rundll32.exe C:\algo.dll,Entrada"), Vec::<String>::new());
        assert!(programs_in("Tarea programada  \\Algo\\").is_empty());
        let running = [program("Discord.exe", 2, 300, 0), program("otro.exe", 1, 9, 0)];
        assert_eq!(memory_of(&["update.exe".into(), "discord.exe".into()], &running), Some(300));
        assert_eq!(memory_of(&["steam.exe".into()], &running), None);
    }
}
