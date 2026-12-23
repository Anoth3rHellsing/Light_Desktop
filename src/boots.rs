//! Si optimizar ha servido de algo, medido: en cada inicio de sesión se apunta, siempre al mismo
//! rato de entrar, cuánta memoria hay en uso y cuántos procesos. Con unos cuantos de antes y de
//! después de aplicar cambios se puede comparar sin promesas.

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;

/// Segundos desde que se entra hasta que se mide: ya ha arrancado todo lo que arranca solo.
const SETTLED: i64 = 240;
/// Pasado este margen ya no es comparable: la persona lleva un rato usando el equipo.
const LATE: i64 = 60;
const KEEP: usize = 60;
/// Cuántos arranques se comparan a cada lado, y cuántos hacen falta para decir algo.
const SIDE: usize = 5;
const ENOUGH: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Boot {
    /// Cuándo se entró, en segundos desde 1970.
    pub at: i64,
    pub memory: u64,
    pub processes: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Boots {
    pub boots: Vec<Boot>,
    /// Cuándo se aplicaron cambios desde «Optimizar».
    pub changes: Vec<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effect {
    pub before: Boot,
    pub after: Boot,
}

fn middle(boots: &[Boot]) -> Boot {
    let mid = |mut v: Vec<u64>| {
        v.sort_unstable();
        v[v.len() / 2]
    };
    Boot { at: boots[0].at, memory: mid(boots.iter().map(|b| b.memory).collect()), processes: mid(boots.iter().map(|b| b.processes as u64).collect()) as u32 }
}

impl Boots {
    fn file() -> std::path::PathBuf {
        crate::config::data_dir().join("arranques.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn save(&self) {
        if let Ok(text) = serde_json::to_string(self) {
            let _ = crate::config::write_atomic(&Self::file(), text.as_bytes());
        }
    }

    fn add(&mut self, boot: Boot) -> bool {
        // Bloquear y desbloquear no es entrar otra vez.
        if self.boots.iter().any(|b| (b.at - boot.at).abs() < 5) {
            return false;
        }
        self.boots.push(boot);
        let extra = self.boots.len().saturating_sub(KEEP);
        self.boots.drain(..extra);
        true
    }

    /// Los arranques de antes del primer cambio que tiene bastantes detrás, y los de después del
    /// último. `None` si no hay con qué comparar: ni lo habrá, por mucho que se espere.
    fn sides(&self) -> Option<(Vec<Boot>, Vec<Boot>)> {
        let until = |change: i64| -> Vec<Boot> { self.boots.iter().filter(|b| b.at < change).copied().collect() };
        let mut changes = self.changes.clone();
        changes.sort_unstable();
        let before = changes.iter().map(|c| until(*c)).find(|b| b.len() >= ENOUGH)?;
        let last = *changes.last()?;
        Some((before, self.boots.iter().filter(|b| b.at > last).copied().collect()))
    }

    pub fn effect(&self) -> Option<Effect> {
        let (before, after) = self.sides()?;
        let tail = |v: &[Boot]| middle(&v[v.len().saturating_sub(SIDE)..]);
        (after.len() >= ENOUGH).then(|| Effect { before: tail(&before), after: tail(&after) })
    }

    /// Cuántos arranques faltan por medir para poder comparar. `None`: no se va a poder.
    pub fn missing(&self) -> Option<usize> {
        Some(ENOUGH.saturating_sub(self.sides()?.1.len()))
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Se ha aplicado (o deshecho) algo.
pub fn note_change() {
    let mut boots = Boots::load();
    boots.changes.push(now());
    let extra = boots.changes.len().saturating_sub(KEEP);
    boots.changes.drain(..extra);
    boots.save();
}

/// Mide este arranque una vez, si LightDesktop ha entrado con la sesión, y no vuelve a despertar.
pub fn spawn(shared: Arc<crate::state::Shared>) {
    let Some(logon) = crate::platform::logon_time() else { return };
    let wait = logon + SETTLED - now();
    if wait < -LATE || wait > SETTLED {
        return;
    }
    let _ = std::thread::Builder::new().name("ld-arranque".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs(wait.max(0) as u64));
        // Si el equipo se ha suspendido por el camino, este no vale.
        if shared.quitting() || now() > logon + SETTLED + LATE {
            return;
        }
        let Some((memory, processes)) = crate::system::footprint() else { return };
        let mut boots = Boots::load();
        if boots.add(Boot { at: logon, memory, processes }) {
            boots.save();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boot(at: i64, memory: u64, processes: u32) -> Boot {
        Boot { at, memory, processes }
    }

    #[test]
    fn it_only_speaks_with_enough_boots_on_each_side() {
        let mut b = Boots::default();
        for i in 0..6 {
            // Uno con algo raro abierto no mueve la mediana.
            assert!(b.add(boot(100 + i * 10, if i == 4 { 9000 } else { 500 }, 200)));
        }
        assert!(!b.add(boot(151, 1, 1)), "el mismo inicio de sesión no cuenta dos veces");
        assert_eq!((b.effect(), b.missing()), (None, None));
        b.changes = vec![200, 260];
        b.add(boot(230, 1, 1)); // a medio cambiar: no es ni antes ni después
        b.add(boot(300, 400, 150));
        b.add(boot(310, 420, 160));
        assert_eq!((b.effect(), b.missing()), (None, Some(1)));
        b.add(boot(320, 410, 155));
        let e = b.effect().unwrap();
        assert_eq!((e.before.memory, e.before.processes, e.after.memory, e.after.processes), (500, 200, 410, 155));
    }

    #[test]
    fn it_promises_nothing_without_a_before() {
        let mut b = Boots { changes: vec![50], ..Default::default() };
        b.add(boot(100, 1, 1));
        assert_eq!((b.effect(), b.missing()), (None, None));
        // Con un cambio más tarde ya hay un antes: lo medido desde el primero.
        b.add(boot(110, 1, 1));
        b.add(boot(120, 1, 1));
        b.changes.push(130);
        assert_eq!(b.missing(), Some(3));
    }

    #[test]
    fn it_does_not_grow_forever() {
        let mut b = Boots::default();
        for i in 0..200 {
            b.add(boot(i * 100, 1, 1));
        }
        assert_eq!((b.boots.len(), b.boots[KEEP - 1].at), (KEEP, 19_900));
    }
}
