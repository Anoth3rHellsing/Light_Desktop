//! Lo que frena este equipo, con datos suyos: la pantalla por debajo de sus hercios, la memoria
//! por debajo de su velocidad, Windows en un disco duro… Son cosas que se notan de verdad y que
//! ningún ajuste del registro arregla. Solo mira y explica; lo que se hace lo decide la persona.

use crate::optimize::Section;
use crate::system::{fmt_bytes, Metrics, ProcInfo};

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
    pub heaviest: Vec<ProcInfo>,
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

    if now.mem_total > 0 && now.mem_fraction > 0.85 {
        let who: Vec<String> = now.heaviest.iter().take(3).map(|p| format!("{} ({})", crate::system::usage::pretty_exe(&p.name), fmt_bytes(p.mem))).collect();
        let who = if who.is_empty() { String::new() } else { format!(" Lo que más usa: {}.", who.join(", ")) };
        add(
            "memoria-llena",
            if now.mem_fraction > 0.93 { Weight::High } else { Weight::Medium },
            format!("La memoria está al {:.0} %", now.mem_fraction * 100.0),
            format!("Cuando se llena, Windows usa el disco en su lugar y todo se arrastra.{who}"),
            Fix::Section(Section::Startup),
        );
    } else if now.mem_total > 0 && now.mem_total < 5 * GB {
        add(
            "poca-memoria",
            Weight::Medium,
            format!("El equipo tiene {} de memoria", fmt_bytes(now.mem_total)),
            "Es justo para Windows 11. Cuantos menos programas arranquen solos, más queda para lo que se está usando.".into(),
            Fix::Section(Section::Startup),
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
pub fn memory_of(programs: &[String], running: &[ProcInfo]) -> Option<u64> {
    let total: u64 = running.iter().filter(|p| programs.iter().any(|name| p.name.eq_ignore_ascii_case(name))).map(|p| p.mem).sum();
    (total > 0).then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(facts: &Facts, now: &Moment) -> Vec<&'static str> {
        find(facts, now).iter().map(|b| b.id).collect()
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
        let running = [ProcInfo { name: "Discord.exe".into(), cpu: 0.0, mem: 300 }, ProcInfo { name: "otro.exe".into(), cpu: 0.0, mem: 9 }];
        assert_eq!(memory_of(&["update.exe".into(), "discord.exe".into()], &running), Some(300));
        assert_eq!(memory_of(&["steam.exe".into()], &running), None);
    }
}
