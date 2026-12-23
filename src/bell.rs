//! Un timbre para cada hilo de fondo: duerme hasta que alguien lo toca o le llega su hora, en vez
//! de despertar cada poco a mirar si hay algo que hacer.

use parking_lot::{Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Bell {
    rung: Mutex<bool>,
    wake: Condvar,
}

impl Bell {
    pub fn ring(&self) {
        *self.rung.lock() = true;
        self.wake.notify_all();
    }

    /// Espera al timbre o a que pase `limit` (`None`: lo que haga falta). Si sonó antes de llegar
    /// aquí, no espera. Devuelve si ha sonado.
    pub fn wait(&self, limit: Option<Duration>) -> bool {
        // Un plazo que no cabe en el reloj es no tener plazo.
        let until = limit.and_then(|limit| Instant::now().checked_add(limit));
        let mut rung = self.rung.lock();
        while !*rung {
            match until {
                Some(until) if self.wake.wait_until(&mut rung, until).timed_out() => break,
                Some(_) => {}
                None => self.wake.wait(&mut rung),
            }
        }
        std::mem::take(&mut *rung)
    }
}

/// Cuándo toca el siguiente repaso de ventanas, según lo que Windows va avisando. Los avisos se
/// agrupan: abrir un programa manda varios seguidos, y uno que anima su título, sesenta por segundo.
#[derive(Debug)]
pub struct Pace {
    /// El último repaso.
    last: Instant,
    /// El primer aviso con prisa, y el primero sin ella, que siguen sin atender.
    urgent: Option<Instant>,
    calm: Option<Instant>,
    /// Repasos seguidos que ha habido solo por avisos sin prisa.
    streak: u32,
    /// Un segundo vistazo tras un cambio: hay ventanas que se terminan de hacer después de avisar.
    echo: Option<Instant>,
}

impl Pace {
    /// Lo que se espera por si llegan más avisos de lo mismo.
    const GATHER: Duration = Duration::from_millis(20);
    /// Entre dos repasos con prisa.
    const URGENT_GAP: Duration = Duration::from_millis(100);
    /// Entre dos sin prisa: al principio, y cuando la cosa no para.
    const CALM_GAP: Duration = Duration::from_millis(250);
    const BUSY_GAP: Duration = Duration::from_millis(1000);
    const BUSY_AFTER: u32 = 8;
    const ECHO: Duration = Duration::from_millis(600);

    pub fn new(now: Instant) -> Pace {
        Pace { last: now, urgent: Some(now), calm: None, streak: 0, echo: None }
    }

    pub fn note(&mut self, now: Instant, urgent: bool, calm: bool) {
        if urgent {
            self.urgent.get_or_insert(now);
        }
        if calm {
            self.calm.get_or_insert(now);
        }
    }

    /// `rest`: cada cuánto se repasa aunque nadie avise. `idle`: nadie está mirando los títulos.
    pub fn due(&self, rest: Duration, idle: bool) -> Instant {
        let gap = if idle || self.streak >= Self::BUSY_AFTER { Self::BUSY_GAP } else { Self::CALM_GAP };
        let urgent = self.urgent.map(|at| (at + Self::GATHER).max(self.last + Self::URGENT_GAP));
        let calm = self.calm.map(|at| (at + Self::GATHER).max(self.last + gap));
        [urgent, calm, self.echo].into_iter().flatten().fold(self.last + rest, Instant::min)
    }

    /// Se acaba de repasar; `changed`: algo era distinto.
    pub fn done(&mut self, now: Instant, changed: bool) {
        let only_calm = self.urgent.is_none() && self.calm.is_some();
        self.streak = if only_calm && now.duration_since(self.last) < Self::BUSY_GAP * 2 { self.streak + 1 } else { 0 };
        self.echo = if self.urgent.is_some() && changed { Some(now + Self::ECHO) } else { self.echo.filter(|at| *at > now) };
        self.last = now;
        (self.urgent, self.calm) = (None, None);
    }
}

/// La disputa de la barra con otra ventana que insiste tanto como ella en estar encima.
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Fight {
    since: Option<Instant>,
    last: Instant,
    times: u32,
    /// Desde cuándo se la ve en su sitio, si la última vez estaba.
    calm: Option<Instant>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Fight {
    /// Un rato en su sitio y se da por terminada: lo siguiente que la tape empieza de cero.
    const PEACE: Duration = Duration::from_millis(300);

    pub fn new(now: Instant) -> Fight {
        Fight { since: None, last: now, times: 0, calm: None }
    }

    fn over(&self, now: Instant) -> bool {
        self.calm.is_some_and(|calm| now.duration_since(calm) >= Self::PEACE)
    }

    /// ¿Toca mirar? Las primeras veces, siempre; si la cosa sigue, cuatro por segundo, y si no hay
    /// manera, solo de vez en cuando: no se entra en una pelea sin fin.
    pub fn may(&self, now: Instant) -> bool {
        let Some(since) = self.since.filter(|_| !self.over(now)) else { return true };
        let gap = match self.last.duration_since(since) {
            long if long > Duration::from_millis(2500) => 5000,
            _ if self.times < 4 => 0,
            _ => 250,
        };
        now.duration_since(self.last) >= Duration::from_millis(gap)
    }

    pub fn looked(&mut self, now: Instant, raised: bool) {
        if self.over(now) {
            *self = Fight { calm: self.calm, ..Fight::new(now) };
        }
        if raised {
            self.since.get_or_insert(now);
            self.last = now;
            self.times += 1;
            self.calm = None;
        } else {
            self.calm.get_or_insert(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const REST: Duration = Duration::from_secs(4);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Un segundo largo de avisos cada `every` milisegundos: cuántos repasos cuesta.
    fn flood(every: u64, urgent: bool, seconds: u64) -> usize {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        pace.done(start, false);
        let mut passes = 0;
        for at in 0..seconds * 1000 {
            let now = start + ms(at);
            if at % every == 0 {
                pace.note(now, urgent, !urgent);
            }
            if pace.due(REST, false) <= now {
                pace.done(now, true);
                passes += 1;
            }
        }
        passes
    }

    #[test]
    fn a_bell_rung_before_waiting_is_not_lost() {
        let bell = Bell::default();
        bell.ring();
        bell.ring();
        assert!(bell.wait(None));
        assert!(!bell.wait(Some(ms(5))), "solo suena una vez");
    }

    #[test]
    fn a_bell_wakes_whoever_waits() {
        let bell = Arc::new(Bell::default());
        let other = bell.clone();
        let waiting = std::thread::spawn(move || other.wait(Some(Duration::from_secs(20))));
        std::thread::sleep(ms(20));
        bell.ring();
        assert!(waiting.join().unwrap());
        assert!(!bell.wait(Some(Duration::ZERO)));
        // Un plazo imposible es esperar sin plazo, no reventar.
        bell.ring();
        assert!(bell.wait(Some(Duration::MAX)));
    }

    #[test]
    fn notices_are_answered_at_once_but_in_groups() {
        let t = Instant::now();
        let mut pace = Pace::new(t);
        pace.done(t, false);
        assert_eq!(pace.due(REST, false), t + REST, "sin avisos, el repaso de respaldo");
        let late = t + ms(2000);
        pace.note(late, true, false);
        pace.note(late + ms(10), true, true);
        assert_eq!(pace.due(REST, false), late + ms(20));
        pace.done(late + ms(20), true);
        // Lo que venga pegado espera un poco, y siempre hay un segundo vistazo.
        assert_eq!(pace.due(REST, false), late + ms(620));
        pace.note(late + ms(30), true, false);
        assert_eq!(pace.due(REST, false), late + ms(120));
        pace.done(late + ms(120), false);
        assert_eq!(pace.due(REST, false), late + ms(620), "el segundo vistazo sigue en pie");
        pace.done(late + ms(620), false);
        assert_eq!(pace.due(REST, false), late + ms(620) + REST);
    }

    #[test]
    fn a_flood_of_titles_does_not_cost_a_pass_each() {
        // 60 por segundo: cuatro repasos el primer rato y luego uno por segundo.
        assert!(flood(16, false, 2) <= 9, "{}", flood(16, false, 2));
        assert!(flood(16, false, 10) <= 18, "{}", flood(16, false, 10));
        // Ventanas que se abren y se cierran sin parar: con prisa, pero con tope.
        assert!(flood(5, true, 3) <= 31, "{}", flood(5, true, 3));
        // Un título por segundo se ve a su hora.
        assert!(flood(1000, false, 10) >= 9);
    }

    #[test]
    fn the_bar_does_not_fight_forever() {
        // Otra ventana se sube cada 10 ms: la barra contesta al momento y luego afloja.
        let start = Instant::now();
        let mut fight = Fight::new(start);
        let mut raises = Vec::new();
        for ms in (0..20_000).step_by(10) {
            let now = start + Duration::from_millis(ms);
            if fight.may(now) {
                fight.looked(now, true);
                raises.push(ms);
            }
        }
        assert_eq!(raises[..4], [0, 10, 20, 30]);
        assert!(raises.iter().filter(|ms| **ms < 3000).count() <= 16, "{raises:?}");
        assert!(raises.iter().filter(|ms| **ms > 4000).count() <= 4, "{raises:?}");
        // La otra se cansa: en cuanto pasa un rato sin que la tapen, se vuelve a contestar en el acto.
        let later = start + Duration::from_secs(30);
        assert!(fight.may(later));
        fight.looked(later, false);
        let again = later + Duration::from_millis(400);
        assert!(fight.may(again));
        fight.looked(again, true);
        assert_eq!(fight.times, 1);
    }

    #[test]
    fn windows_that_cover_the_bar_now_and_then_are_not_a_fight() {
        let start = Instant::now();
        let mut fight = Fight::new(start);
        for n in 0..50 {
            let covered = start + Duration::from_millis(900 * n);
            assert!(fight.may(covered), "la {n}");
            fight.looked(covered, true);
            // Al subir la barra cambia el orden, y Windows también avisa de eso.
            let echo = covered + Duration::from_millis(5);
            assert!(fight.may(echo));
            fight.looked(echo, false);
        }
    }
}
