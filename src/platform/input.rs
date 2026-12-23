//! Que ningún clic ni tecla se pierda en un equipo lento.
//!
//! Si Windows tarda más de 250 ms en pedir el dibujo de una ventana (basta con que otra de las
//! nuestras esté dibujando despacio), eframe 0.38 recoge lo que le ha llegado y no lo usa: el clic
//! desaparece. Se evita pintando la que tiene algo pendiente antes de que se ponga a dibujar otra.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Message {
    /// Un botón del ratón, la rueda o una tecla.
    Input,
    Paint,
    Other,
}

/// Bastante por debajo de los 250 ms, y de sobra para que una ráfaga de teclas sea un solo dibujo.
const PATIENCE: Duration = Duration::from_millis(100);

/// La ventana que ha recibido algo y todavía no se ha dibujado, y desde cuándo.
#[derive(Default)]
pub struct Owed(Option<(isize, Instant)>);

impl Owed {
    /// Lo que hay que pintar antes de repartir un mensaje: la ventana con algo pendiente, y la que va
    /// a recibir ahora algo por si ya debía un dibujo de antes.
    pub fn before(&mut self, message: Message, window: isize, now: Instant) -> [Option<isize>; 2] {
        if message == Message::Paint && self.0.is_some_and(|(owing, _)| owing == window) {
            self.0 = None;
        }
        let due = self.0.take_if(|(owing, since)| match message {
            Message::Paint => true,
            Message::Input if *owing != window => true,
            _ => now.duration_since(*since) >= PATIENCE,
        });
        let due = due.map(|(owing, _)| owing);
        if message != Message::Input || self.0.is_some() {
            return [due, None];
        }
        self.0 = Some((window, now));
        [due, (due != Some(window)).then_some(window)]
    }
}

#[cfg(test)]
mod tests {
    use super::{Message::*, *};

    #[test]
    fn input_is_painted_before_another_window_paints() {
        let (mut owed, now) = (Owed::default(), Instant::now());
        assert_eq!(owed.before(Input, 1, now), [None, Some(1)]);
        // La misma ráfaga no pinta otra vez.
        assert_eq!(owed.before(Input, 1, now), [None, None]);
        assert_eq!(owed.before(Paint, 2, now), [Some(1), None]);
        assert_eq!(owed.before(Paint, 2, now), [None, None]);
    }

    #[test]
    fn its_own_paint_settles_it() {
        let (mut owed, now) = (Owed::default(), Instant::now());
        owed.before(Input, 1, now);
        assert_eq!(owed.before(Paint, 1, now), [None, None]);
        assert_eq!(owed.before(Paint, 2, now + PATIENCE), [None, None]);
    }

    #[test]
    fn it_never_waits_too_long() {
        let (mut owed, now) = (Owed::default(), Instant::now());
        owed.before(Input, 1, now);
        assert_eq!(owed.before(Other, 2, now), [None, None]);
        assert_eq!(owed.before(Other, 2, now + PATIENCE), [Some(1), None]);
        owed.before(Input, 1, now);
        assert_eq!(owed.before(Input, 2, now), [Some(1), Some(2)]);
        assert_eq!(owed.before(Input, 2, now + PATIENCE), [Some(2), None]);
    }
}
