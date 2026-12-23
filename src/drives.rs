//! Unidades que llegan y se van (un USB, una imagen montada) cuando LightDesktop es el shell: con
//! Explorer debajo ya avisa él. Windows dice qué letras cambian (`platform::take_drive_changes`);
//! aquí se decide qué contar. De la unidad solo se lee cómo se llama: nunca se ejecuta nada suyo.

use crate::platform::{self, DriveState};
use crate::state::Shared;
use crate::widgets::{ToastLevel, ToastLink};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::Duration;

/// Lo que se espera a que una unidad recién llegada se deje leer.
const TRIES: u32 = 12;
const PAUSE: Duration = Duration::from_millis(250);

/// Letras que cambian, una por bit (A es el 0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub came: u32,
    pub gone: u32,
}

/// Las que han llegado y siguen puestas, con el número de su llegada.
struct Seen {
    here: [u32; 26],
    count: u32,
}

static SEEN: Mutex<Seen> = Mutex::new(Seen { here: [0; 26], count: 0 });

impl Seen {
    /// Devuelve las que se van y las que llegan. Windows cuenta cada llegada más de una vez.
    fn apply(&mut self, change: Change) -> (Vec<usize>, Vec<(usize, u32)>) {
        let on = |mask: u32| (0..26usize).filter(move |at| mask & (1 << at) != 0);
        let gone: Vec<usize> = on(change.gone).collect();
        gone.iter().for_each(|at| self.here[*at] = 0);
        let mut came = Vec::new();
        for at in on(change.came) {
            if self.here[at] == 0 {
                self.count += 1;
                self.here[at] = self.count;
                came.push((at, self.count));
            }
        }
        (gone, came)
    }

    fn is_here(&self, at: usize, arrival: u32) -> bool {
        self.here[at] == arrival
    }
}

fn letter(at: usize) -> char {
    (b'A' + at as u8) as char
}

/// El título de su aviso, que también sirve para encontrarlo cuando se va.
pub fn title(letter: char) -> String {
    format!("Unidad {letter} conectada")
}

/// Lo que dice el aviso: el texto y si al pulsarlo se puede abrir.
fn message(label: &str, state: DriveState) -> (String, bool) {
    if state == DriveState::Unreadable {
        return ("Windows no reconoce su formato.".into(), false);
    }
    let name = if label.trim().is_empty() { String::new() } else { format!("{}. ", label.trim()) };
    let eject = if state == DriveState::Fixed { "" } else { " Se expulsa en Director › Dispositivo." };
    (format!("{name}Pulsa aquí para abrirla.{eject}"), true)
}

/// Lo llama el hilo de ventanas al recibir el aviso de Windows.
pub fn changed(shared: &Arc<Shared>) {
    for change in platform::take_drive_changes() {
        let (gone, came) = SEEN.lock().apply(change);
        for at in gone {
            forget(shared, letter(at));
        }
        for (at, arrival) in came {
            let shared = shared.clone();
            // Un disco que arranca o un lector sin nada tardan en contestar.
            let _ = std::thread::Builder::new().name("ld-drive".into()).spawn(move || arrived(&shared, at, arrival));
        }
    }
}

/// Fuera su aviso y su sitio en los paneles, sin esperar a la próxima medida.
fn forget(shared: &Shared, letter: char) {
    platform::drive_left(letter);
    shared.widgets.write().drop_drive(letter);
    shared.metrics.write().disks.retain(|disk| !disk.mount.to_ascii_uppercase().starts_with(&format!("{letter}:")));
    shared.measure_disks();
    shared.repaint_all();
}

fn arrived(shared: &Shared, at: usize, arrival: u32) {
    let letter = letter(at);
    let mut found = (String::new(), DriveState::Empty);
    for attempt in 0..TRIES {
        if attempt > 0 {
            std::thread::sleep(PAUSE);
        }
        found = platform::drive_look(letter);
        // Sin formato puede ser que aún se esté montando.
        if !matches!(found.1, DriveState::Empty | DriveState::Unreadable) {
            break;
        }
    }
    let (label, state) = found;
    let mut seen = SEEN.lock();
    if !seen.is_here(at, arrival) {
        return; // ya se ha ido
    }
    match state {
        DriveState::Ignored => return,
        // Un lector de tarjetas vacío: ya avisará cuando le metan una.
        DriveState::Empty => {
            seen.here[at] = 0;
            return;
        }
        _ => {}
    }
    let (text, opens) = message(&label, state);
    // Con el candado puesto: si se va ahora, su aviso se retira después de ponerlo.
    shared.toast(&title(letter), &text, ToastLevel::Info, 10, opens.then_some(ToastLink::Drive(letter)));
    drop(seen);
    shared.measure_disks();
    shared.repaint_all();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_drive_is_told_once_until_it_leaves() {
        let mut seen = Seen { here: [0; 26], count: 0 };
        let e = 1 << 4;
        let came = |mask| Change { came: mask, gone: 0 };
        assert_eq!(seen.apply(came(e | 1 << 5)), (vec![], vec![(4, 1), (5, 2)]));
        assert_eq!(seen.apply(came(e)), (vec![], vec![]), "el mismo aviso, repetido");
        assert!(seen.is_here(4, 1));
        assert_eq!(seen.apply(Change { came: 0, gone: e }), (vec![4], vec![]));
        assert!(!seen.is_here(4, 1));
        // Otro disco en la misma letra, contado de una vez, es otra llegada.
        assert_eq!(seen.apply(came(e)).1, [(4, 3)]);
        assert_eq!(seen.apply(Change { came: e, gone: e }), (vec![4], vec![(4, 4)]));
        assert!(!seen.is_here(4, 3) && seen.is_here(4, 4));
        assert_eq!((letter(0), letter(25)), ('A', 'Z'));
    }

    #[test]
    fn the_notice_only_offers_what_can_be_done() {
        assert_eq!(message(" FOTOS ", DriveState::Removable), ("FOTOS. Pulsa aquí para abrirla. Se expulsa en Director › Dispositivo.".into(), true));
        assert_eq!(message("", DriveState::Fixed), ("Pulsa aquí para abrirla.".into(), true));
        assert!(!message("", DriveState::Unreadable).1);
    }
}
