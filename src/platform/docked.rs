//! Barras acopladas de otros programas cuando LightDesktop es el shell.
//!
//! Con Explorer las lleva él; sin él, quien las atiende es la ventana `Shell_TrayWnd` nuestra.
//! Aquí está la parte que no toca Windows: qué barras hay, dónde puede ir cada una y qué queda
//! libre para las ventanas. Las reglas son las de Explorer: en un mismo borde se apilan por
//! orden de llegada (la nuestra, siempre pegada al borde) y las de los lados caben entre las de
//! arriba y abajo.

/// Izquierda, arriba, derecha, abajo, en píxeles.
pub type Area = [i32; 4];

pub const LEFT: u32 = 0;
pub const TOP: u32 = 1;
pub const RIGHT: u32 = 2;
pub const BOTTOM: u32 = 3;

/// Lo que se reparte de una petición: mover el borde de fuera de `area` hasta dejar sitio a `taken`.
fn cut(area: &mut Area, edge: u32, taken: Area) {
    match edge {
        LEFT => area[0] = area[0].max(taken[2]),
        TOP => area[1] = area[1].max(taken[3]),
        RIGHT => area[2] = area[2].min(taken[0]),
        _ => area[3] = area[3].min(taken[1]),
    }
}

fn horizontal(edge: u32) -> bool {
    edge == TOP || edge == BOTTOM
}

#[derive(Clone, Debug)]
struct Bar {
    hwnd: u32,
    callback: u32,
    /// Monitor, borde y rectángulo desde su último `ABM_SETPOS`; hasta entonces no ocupa nada.
    place: Option<(Area, u32, Area)>,
}

#[derive(Clone, Debug)]
struct Own {
    monitor: Area,
    edge: u32,
    height: i32,
}

#[derive(Default)]
pub struct Docked {
    bars: Vec<Bar>,
    own: Vec<Own>,
    /// Barras que se esconden solas: (ventana, borde, monitor). No reservan sitio.
    autohide: Vec<(u32, u32, Area)>,
}

impl Docked {
    pub const fn new() -> Self {
        Self { bars: Vec::new(), own: Vec::new(), autohide: Vec::new() }
    }

    /// `ABM_NEW`. Falso si esa ventana ya estaba apuntada.
    pub fn add(&mut self, hwnd: u32, callback: u32) -> bool {
        if let Some(bar) = self.bars.iter_mut().find(|b| b.hwnd == hwnd) {
            bar.callback = callback;
            return false;
        }
        self.bars.push(Bar { hwnd, callback, place: None });
        true
    }

    /// `ABM_REMOVE`, o el programa ha muerto. Verdadero si ocupaba sitio.
    pub fn remove(&mut self, hwnd: u32) -> bool {
        self.autohide.retain(|(h, _, _)| *h != hwnd);
        let Some(at) = self.bars.iter().position(|b| b.hwnd == hwnd) else { return false };
        self.bars.remove(at).place.is_some()
    }

    pub fn windows(&self) -> Vec<u32> {
        let mut all: Vec<u32> = self.bars.iter().map(|b| b.hwnd).chain(self.autohide.iter().map(|(h, _, _)| *h)).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// A quién avisar de un cambio (ventana y mensaje que pidió), salvo a quien lo provocó.
    pub fn listeners(&self, except: u32) -> Vec<(u32, u32)> {
        self.bars.iter().filter(|b| b.hwnd != except && b.callback != 0).map(|b| (b.hwnd, b.callback)).collect()
    }

    /// Los que tienen algo acoplado en ese monitor (para el aviso de pantalla completa).
    pub fn listeners_on(&self, monitor: Area) -> Vec<(u32, u32)> {
        self.bars.iter().filter(|b| b.callback != 0 && b.place.map_or(false, |(m, _, _)| m == monitor)).map(|b| (b.hwnd, b.callback)).collect()
    }

    /// `ABM_QUERYPOS`: dónde puede ir de verdad. Conserva el grosor pedido.
    pub fn query(&self, hwnd: u32, monitor: Area, edge: u32, wanted: Area) -> Area {
        let mut free = monitor;
        for own in self.own.iter().filter(|o| o.monitor == monitor && (o.edge == edge || !horizontal(edge))) {
            cut(&mut free, own.edge, own.rect());
        }
        // Las que llegaron antes van más afuera; a las que llegaron después ya se les avisará.
        let mut before = true;
        for bar in &self.bars {
            if bar.hwnd == hwnd {
                before = false;
                continue;
            }
            let Some((place, at, rect)) = bar.place else { continue };
            if place != monitor {
                continue;
            }
            if if at == edge { before } else { horizontal(at) && !horizontal(edge) } {
                cut(&mut free, at, rect);
            }
        }
        let mut rect = wanted;
        let (near, far) = if horizontal(edge) { (1, 3) } else { (0, 2) };
        let push = if edge == LEFT || edge == TOP { (free[near] - rect[near]).max(0) } else { (free[far] - rect[far]).min(0) };
        rect[near] += push;
        rect[far] += push;
        for side in 0..2 {
            rect[side] = rect[side].clamp(free[side], free[side + 2].max(free[side]));
            rect[side + 2] = rect[side + 2].clamp(rect[side], free[side + 2].max(rect[side]));
        }
        rect
    }

    /// `ABM_SETPOS`: el sitio que se queda, ya corregido. Una ventana que no se dio de alta no
    /// reserva nada (así lo hace Explorer).
    pub fn set(&mut self, hwnd: u32, monitor: Area, edge: u32, wanted: Area) -> Area {
        let rect = self.query(hwnd, monitor, edge, wanted);
        if let Some(bar) = self.bars.iter_mut().find(|b| b.hwnd == hwnd) {
            bar.place = Some((monitor, edge, rect));
        }
        rect
    }

    /// ¿Ha cambiado algo desde que se preguntó? Para no avisar a nadie si todo sigue igual.
    pub fn place_of(&self, hwnd: u32) -> Option<(Area, u32, Area)> {
        self.bars.iter().find(|b| b.hwnd == hwnd).and_then(|b| b.place)
    }

    /// Nuestra barra en un monitor, o `None` si ahí ya no hay.
    pub fn set_own(&mut self, monitor: Area, bar: Option<(u32, i32)>) {
        self.own.retain(|o| o.monitor != monitor);
        if let Some((edge, height)) = bar {
            self.own.push(Own { monitor, edge, height });
        }
    }

    /// Borde y rectángulo de nuestra barra en ese monitor.
    pub fn own_bar(&self, monitor: Area) -> Option<(u32, Area)> {
        self.own.iter().find(|o| o.monitor == monitor).map(|o| (o.edge, o.rect()))
    }

    /// Lo que queda para las ventanas en ese monitor.
    pub fn work_area(&self, monitor: Area) -> Area {
        let mut area = monitor;
        for own in self.own.iter().filter(|o| o.monitor == monitor) {
            cut(&mut area, own.edge, own.rect());
        }
        for (_, edge, rect) in self.bars.iter().filter_map(|b| b.place).filter(|(m, _, _)| *m == monitor) {
            let mut next = area;
            cut(&mut next, edge, rect);
            // Un programa que pide media pantalla o más se ha equivocado: sin esto, las ventanas
            // maximizadas se quedarían sin sitio.
            let side = if horizontal(edge) { 1 } else { 0 };
            if (next[side + 2] - next[side]) * 2 > monitor[side + 2] - monitor[side] {
                area = next;
            }
        }
        area
    }

    /// Los monitores han cambiado: lo reservado en los que ya no están deja de contar.
    pub fn keep_monitors(&mut self, monitors: &[Area]) {
        self.own.retain(|o| monitors.contains(&o.monitor));
        self.autohide.retain(|(_, _, m)| monitors.contains(m));
        for bar in &mut self.bars {
            if bar.place.map_or(false, |(m, _, _)| !monitors.contains(&m)) {
                bar.place = None;
            }
        }
    }

    /// `ABM_SETAUTOHIDEBAR`: solo cabe una por borde y monitor.
    pub fn set_autohide(&mut self, hwnd: u32, monitor: Area, edge: u32, on: bool) -> bool {
        let taken = self.autohide_at(monitor, edge);
        if !on {
            self.autohide.retain(|entry| *entry != (hwnd, edge, monitor));
            return taken == hwnd;
        }
        if taken == 0 {
            self.autohide.push((hwnd, edge, monitor));
        }
        taken == 0 || taken == hwnd
    }

    /// `ABM_GETAUTOHIDEBAR`: la ventana que hay en ese borde, o 0.
    pub fn autohide_at(&self, monitor: Area, edge: u32) -> u32 {
        self.autohide.iter().find(|(_, e, m)| *e == edge && *m == monitor).map_or(0, |(h, _, _)| *h)
    }

    /// Para el diagnóstico: borde y rectángulo de cada barra colocada.
    pub fn report(&self) -> Vec<(u32, Area)> {
        self.bars.iter().filter_map(|b| b.place).map(|(_, edge, rect)| (edge, rect)).collect()
    }
}

impl Own {
    fn rect(&self) -> Area {
        let [l, t, r, b] = self.monitor;
        if self.edge == TOP {
            [l, t, r, t + self.height]
        } else {
            [l, b - self.height, r, b]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = [0, 0, 1920, 1080];
    const SECOND: Area = [1920, 0, 3200, 1024];

    fn with_own_top() -> Docked {
        let mut d = Docked::new();
        d.set_own(SCREEN, Some((TOP, 44)));
        d
    }

    #[test]
    fn stacks_under_our_bar_and_frees_on_exit() {
        let mut d = with_own_top();
        assert_eq!(d.work_area(SCREEN), [0, 44, 1920, 1080]);
        assert!(d.add(7, 100) && !d.add(7, 101));
        assert_eq!(d.work_area(SCREEN), [0, 44, 1920, 1080], "darse de alta no ocupa sitio");
        assert_eq!(d.set(7, SCREEN, TOP, [0, 0, 1920, 30]), [0, 44, 1920, 74]);
        assert_eq!(d.work_area(SCREEN), [0, 74, 1920, 1080]);
        // Preguntar otra vez por sí misma no la empuja más.
        assert_eq!(d.query(7, SCREEN, TOP, [0, 0, 1920, 30]), [0, 44, 1920, 74]);
        assert!(d.remove(7) && !d.remove(7));
        assert_eq!(d.work_area(SCREEN), [0, 44, 1920, 1080]);
    }

    #[test]
    fn order_of_arrival_and_sides_between_top_and_bottom() {
        let mut d = with_own_top();
        for hwnd in 1..=4 {
            d.add(hwnd, 9);
        }
        assert_eq!(d.set(1, SCREEN, BOTTOM, [0, 1040, 1920, 1080]), [0, 1040, 1920, 1080]);
        assert_eq!(d.set(2, SCREEN, BOTTOM, [0, 1060, 1920, 1080]), [0, 1020, 1920, 1040]);
        assert_eq!(d.query(1, SCREEN, BOTTOM, [0, 1040, 1920, 1080]), [0, 1040, 1920, 1080], "la segunda no empuja a la primera");
        assert_eq!(d.set(3, SCREEN, LEFT, [0, 0, 100, 1080]), [0, 44, 100, 1020]);
        assert_eq!(d.set(4, SCREEN, RIGHT, [1820, 0, 1920, 1080]), [1820, 44, 1920, 1020]);
        assert_eq!(d.work_area(SCREEN), [100, 44, 1820, 1020]);
        // Se va la de abajo del todo: la otra, al volver a preguntar, baja.
        d.remove(1);
        assert_eq!(d.set(2, SCREEN, BOTTOM, [0, 1060, 1920, 1080]), [0, 1060, 1920, 1080]);
        assert_eq!(d.listeners(3), [(2, 9), (4, 9)]);
    }

    #[test]
    fn each_monitor_goes_on_its_own() {
        let mut d = with_own_top();
        d.add(1, 9);
        assert_eq!(d.set(1, SECOND, TOP, [1920, 0, 3200, 50]), [1920, 0, 3200, 50]);
        assert_eq!(d.work_area(SCREEN), [0, 44, 1920, 1080]);
        assert_eq!(d.work_area(SECOND), [1920, 50, 3200, 1024]);
        assert_eq!((d.listeners_on(SECOND), d.listeners_on(SCREEN)), (vec![(1, 9)], vec![]));
        // Se desenchufa: nada suyo queda contando en ningún sitio.
        d.keep_monitors(&[SCREEN]);
        assert_eq!((d.report(), d.work_area(SECOND)), (vec![], SECOND));
        assert_eq!(d.windows(), [1], "sigue apuntada: volverá a pedir sitio");
    }

    #[test]
    fn nonsense_does_not_eat_the_screen() {
        let mut d = with_own_top();
        d.add(1, 9);
        d.set(1, SCREEN, TOP, SCREEN);
        assert_eq!(d.work_area(SCREEN), [0, 44, 1920, 1080]);
        // Rectángulos del revés o fuera de la pantalla.
        for rect in [[500, 500, 100, 100], [-9000, -9000, -8000, -8000], [i32::MAX / 4, 0, i32::MAX / 2, 10]] {
            for edge in 0..4 {
                let [l, t, r, b] = d.query(1, SCREEN, edge, rect);
                assert!(l <= r && t <= b && l >= 0 && t >= 0 && r <= 1920 && b <= 1080, "{rect:?} {edge}");
            }
        }
        // Quien no se dio de alta no reserva.
        d.set(99, SCREEN, LEFT, [0, 0, 200, 1080]);
        assert_eq!(d.work_area(SCREEN), [0, 44, 1920, 1080]);
    }

    #[test]
    fn one_hidden_bar_per_edge() {
        let mut d = Docked::new();
        assert!(d.set_autohide(1, SCREEN, LEFT, true));
        assert!(!d.set_autohide(2, SCREEN, LEFT, true));
        assert!(d.set_autohide(2, SECOND, LEFT, true));
        assert_eq!((d.autohide_at(SCREEN, LEFT), d.autohide_at(SCREEN, TOP)), (1, 0));
        assert!(d.set_autohide(1, SCREEN, LEFT, false));
        assert_eq!(d.autohide_at(SCREEN, LEFT), 0);
        d.remove(2);
        assert_eq!(d.autohide_at(SECOND, LEFT), 0);
    }
}
