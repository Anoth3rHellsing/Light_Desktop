//! Los fondos en 3D: escenas pequeñas con cámara, suelo y luz, proyectadas y ordenadas en la CPU.
//!
//! Cada escena entera va en una sola malla que se reutiliza de un fotograma a otro, sin
//! sombreadores propios. Los datos que cuentan (la hora, la carga…) ya los tiene LightDesktop.

use super::solid::V3;
use super::wallpaper::{hash, shift, Scene};
use crate::theme;
use eframe::egui::{pos2, vec2, Color32, Mesh, Painter, Pos2, Rect, Shape, Vec2};
use std::cell::RefCell;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

thread_local! {
    /// Mallas ya usadas: cuando la gráfica termina con una, se vuelve a llenar sin pedir memoria.
    static SPARE: RefCell<Vec<Arc<Mesh>>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn sheet(p: &Painter, draw: impl FnOnce(&mut Mesh)) {
    let free = SPARE.with_borrow_mut(|all| all.iter().position(|m| Arc::strong_count(m) == 1).map(|i| all.swap_remove(i)));
    let mut mesh = free.unwrap_or_default();
    if let Some(mesh) = Arc::get_mut(&mut mesh) {
        // `Mesh::clear` tira la memoria de los vértices.
        mesh.vertices.clear();
        mesh.indices.clear();
        draw(mesh);
    }
    p.add(Shape::Mesh(mesh.clone()));
    SPARE.with_borrow_mut(|all| if all.len() < 6 { all.push(mesh) });
}

const UP: V3 = V3(0.0, 1.0, 0.0);

/// Aquí `y` va hacia arriba y el fondo de la escena está en las `z` negativas.
struct Camera {
    eye: V3,
    right: V3,
    up: V3,
    ahead: V3,
    /// Píxeles por unidad a distancia 1.
    focal: f32,
    center: Pos2,
}

impl Camera {
    fn new(eye: V3, target: V3, focal: f32, center: Pos2) -> Camera {
        let ahead = target.sub(eye).unit();
        let right = ahead.cross(UP).unit();
        Camera { eye, right, up: right.cross(ahead), ahead, focal, center }
    }

    fn depth(&self, v: V3) -> f32 {
        v.sub(self.eye).dot(self.ahead)
    }

    fn at(&self, v: V3) -> Pos2 {
        let d = v.sub(self.eye);
        let k = self.focal / d.dot(self.ahead).max(0.05);
        pos2(self.center.x + d.dot(self.right) * k, self.center.y - d.dot(self.up) * k)
    }
}

/// Un polígono convexo con un color por esquina y el borde suavizado (`soft` en píxeles).
fn face(mesh: &mut Mesh, points: &[Pos2], colors: &[Color32], soft: f32) {
    let n = points.len();
    let base = mesh.vertices.len() as u32;
    for (p, c) in points.iter().zip(colors) {
        mesh.colored_vertex(*p, *c);
    }
    for k in 1..n as u32 - 1 {
        mesh.add_triangle(base, base + k, base + k + 1);
    }
    if soft <= 0.0 {
        return;
    }
    let area: f32 = (0..n).map(|i| points[i].x * points[(i + 1) % n].y - points[(i + 1) % n].x * points[i].y).sum();
    let out = |a: Pos2, b: Pos2| vec2(b.y - a.y, a.x - b.x).normalized() * area.signum();
    for i in 0..n {
        let (a, b) = (out(points[(i + n - 1) % n], points[i]), out(points[i], points[(i + 1) % n]));
        let corner = a + b;
        // En las esquinas muy cerradas la punta no se dispara.
        mesh.colored_vertex(points[i] + corner * (soft / (1.0 + a.dot(b)).max(0.35)), Color32::TRANSPARENT);
        let (i, j) = (i as u32, (i as u32 + 1) % n as u32);
        let m = n as u32;
        mesh.add_triangle(base + i, base + j, base + m + i);
        mesh.add_triangle(base + j, base + m + j, base + m + i);
    }
}

fn flat(mesh: &mut Mesh, points: &[Pos2], color: Color32, soft: f32) {
    face(mesh, points, &[color; 8][..points.len()], soft);
}

fn sky(mesh: &mut Mesh, rect: Rect, stops: &[(f32, Color32)]) {
    for (i, (at, color)) in stops.iter().enumerate() {
        let base = mesh.vertices.len() as u32;
        let y = rect.top() + rect.height() * at;
        mesh.colored_vertex(pos2(rect.left(), y), *color);
        mesh.colored_vertex(pos2(rect.right(), y), *color);
        if i > 0 {
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base - 1, base + 1, base);
        }
    }
}

/// Un resplandor que se apaga hacia fuera.
fn glow(mesh: &mut Mesh, center: Pos2, rx: f32, ry: f32, color: Color32, strength: f32) {
    const SIDES: u32 = 28;
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(center, theme::alpha(color, strength));
    let rings = [(0.22, 0.66), (0.48, 0.28), (0.74, 0.08), (1.0, 0.0)];
    for (r, (k, a)) in rings.iter().enumerate() {
        for i in 0..SIDES {
            let (s, c) = (TAU * i as f32 / SIDES as f32).sin_cos();
            mesh.colored_vertex(pos2(center.x + c * rx * k, center.y + s * ry * k), theme::alpha(color, strength * a));
            let (a, b) = (base + 1 + r as u32 * SIDES + i, base + 1 + r as u32 * SIDES + (i + 1) % SIDES);
            if r == 0 {
                mesh.add_triangle(base, a, b);
            } else {
                mesh.add_triangle(a - SIDES, a, b - SIDES);
                mesh.add_triangle(b - SIDES, a, b);
            }
        }
    }
}

/// Una línea fina de bordes suaves que sigue los puntos que se le dan.
pub fn thread(mesh: &mut Mesh, points: impl Iterator<Item = (Pos2, Color32)>, width: f32) {
    let mut before: Option<(Pos2, Color32)> = None;
    let mut row = |at: Pos2, side: eframe::egui::Vec2, color: Color32, join: bool| {
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(at + side, Color32::TRANSPARENT);
        mesh.colored_vertex(at, color);
        mesh.colored_vertex(at - side, Color32::TRANSPARENT);
        if join {
            for k in [0, 1] {
                mesh.add_triangle(base - 3 + k, base - 2 + k, base + k);
                mesh.add_triangle(base - 2 + k, base + 1 + k, base + k);
            }
        }
    };
    let mut side = vec2(0.0, 0.0);
    let mut started = false;
    for (at, color) in points {
        if let Some((from, c)) = before {
            let d = (at - from).normalized();
            side = vec2(-d.y, d.x) * (0.5 + width * 0.5);
            row(from, side, c, started);
            started = true;
        }
        before = Some((at, color));
    }
    if let (Some((at, color)), true) = (before, started) {
        row(at, side, color, true);
    }
}

/// Un bloque recto apoyado en el suelo, girado y quizá más estrecho por arriba.
struct Block {
    x: f32,
    z: f32,
    half: [f32; 2],
    turn: f32,
    low: f32,
    high: f32,
    taper: f32,
}

impl Block {
    /// Las cuatro esquinas de abajo y las cuatro de arriba.
    fn corners(&self) -> [V3; 8] {
        let (s, c) = self.turn.sin_cos();
        std::array::from_fn(|i| {
            let (sx, sz) = ([-1.0, 1.0, 1.0, -1.0][i % 4], [-1.0, -1.0, 1.0, 1.0][i % 4]);
            let k = if i < 4 { 1.0 } else { self.taper };
            let (u, v) = (sx * self.half[0] * k, sz * self.half[1] * k);
            V3(self.x + u * c - v * s, if i < 4 { self.low } else { self.high }, self.z + u * s + v * c)
        })
    }

    /// Las caras que se ven, con su normal: `paint` recibe las cuatro esquinas (abajo, abajo, arriba, arriba).
    fn visible(&self, eye: V3, mut paint: impl FnMut(usize, V3, [V3; 4])) {
        let c = self.corners();
        for (i, f) in [[0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7], [4, 5, 6, 7]].into_iter().enumerate() {
            let q = f.map(|k: usize| c[k]);
            let mut n = q[1].sub(q[0]).cross(q[2].sub(q[0])).unit();
            let middle = V3(self.x, (self.low + self.high) * 0.5, self.z);
            if n.dot(q[0].add(q[2]).scale(0.5).sub(middle)) < 0.0 {
                n = n.scale(-1.0);
            }
            if n.dot(eye.sub(q[0])) > 0.0 {
                paint(i, n, q);
            }
        }
    }
}

/// El contorno de unos pocos puntos: el papel de regalo de toda la vida.
fn wrap(points: &[(Pos2, Color32); 8]) -> ([Pos2; 8], [Color32; 8], usize) {
    let mut out = ([Pos2::ZERO; 8], [Color32::TRANSPARENT; 8], 0);
    let first = (0..8).min_by(|a, b| points[*a].0.x.total_cmp(&points[*b].0.x)).unwrap_or(0);
    let mut at = first;
    while out.2 < 8 {
        out.0[out.2] = points[at].0;
        out.1[out.2] = points[at].1;
        out.2 += 1;
        let mut next = (at + 1) % 8;
        for i in 0..8 {
            let (a, b) = (points[next].0 - points[at].0, points[i].0 - points[at].0);
            if a.x * b.y - a.y * b.x < 0.0 {
                next = i;
            }
        }
        at = next;
        if at == first {
            break;
        }
    }
    out
}

fn ramp(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn tone(r: u8, g: u8, b: u8) -> Color32 {
    theme::scenery(Color32::from_rgb(r, g, b))
}

/// El acento para lo que hay que distinguir de un vistazo. En Grafito llega apagado: se aclara.
fn signal(accent: Color32) -> Color32 {
    if theme::style() == crate::config::UiStyle::Graphite { theme::mix(accent, Color32::WHITE, 0.62) } else { accent }
}

/// Dónde va lo importante: algo a la izquierda del centro, que a la derecha van los widgets.
fn stage(rect: Rect, y: f32) -> (Pos2, f32) {
    let size = rect.height().min(rect.width() * 0.80);
    (pos2(rect.left() + rect.width() * if rect.width() > rect.height() { 0.47 } else { 0.5 }, rect.top() + rect.height() * y), size)
}

// ---------------------------------------------------------------------------

/// Un reloj de sol: la sombra marca la hora y el aro de luz, los minutos.
pub fn solstice(p: &Painter, rect: Rect, s: &Scene) {
    let hour = s.facts.hour;
    let t = s.time as f32;
    let day = ramp(6.0, 8.5, hour) * (1.0 - ramp(18.5, 21.0, hour));
    let low = (1.0 - ((hour - 7.3) / 1.6).abs()).max(1.0 - ((hour - 19.7) / 1.6).abs()).clamp(0.0, 1.0);
    let (center, size) = stage(rect, 0.57);
    // Un poco de lado: así la aguja no tapa la piedra de las doce.
    let sway = 0.17 + 0.05 * (t * 0.045).sin();
    let cam = Camera::new(V3(3.6 * sway.sin(), 2.05 + 0.05 * (t * 0.031).cos(), 3.6 * sway.cos()), V3(0.0, 0.10, 0.0), size * 1.42, center);

    let sun = theme::mix(theme::mix(s.accent, Color32::WHITE, 0.62), s.accent, low * 0.8);
    let light_color = theme::mix(theme::mix(tone(96, 122, 170), s.accent, 0.25), sun, day);
    let night = tone(5, 7, 14);
    let far = theme::mix(night, light_color, 0.07 + 0.10 * day);
    let floor = theme::mix(tone(8, 11, 19), light_color, 0.17 + 0.17 * day);

    let mark = signal(s.accent);
    let hand = TAU * (hour % 12.0) / 12.0;
    let toward = V3(hand.sin(), 0.0, -hand.cos());
    // Más alta a mediodía: la aguja encoge un poco, como en un reloj de verdad.
    let reach = 1.12 - 0.22 * (PI * ((hour - 6.0) / 13.0).clamp(0.0, 1.0)).sin();
    let light = V3(-toward.0, 1.0 / reach, -toward.2).unit();
    let round = |a: f32, r: f32| V3(a.sin() * r, 0.0, -a.cos() * r);

    sheet(p, |mesh| {
        sky(mesh, rect, &[(0.0, night), (0.10, theme::mix(night, far, 0.6)), (1.0, far)]);
        // El suelo: un charco de luz que se pierde hacia fuera.
        const SIDES: usize = 56;
        let start = mesh.vertices.len() as u32;
        let pool = toward.scale(-0.55);
        for (r, k) in [(0.0, 1.0), (0.7, 0.92), (1.25, 0.68), (1.9, 0.36), (2.8, 0.12), (3.45, 0.0)] {
            for i in 0..SIDES {
                let v = round(TAU * i as f32 / SIDES as f32, r).add(pool.scale(1.0 - r / 3.45));
                mesh.colored_vertex(cam.at(v), theme::alpha(floor, k));
            }
        }
        for ring in 0..5u32 {
            for i in 0..SIDES as u32 {
                let (a, b) = (start + ring * SIDES as u32 + i, start + ring * SIDES as u32 + (i + 1) % SIDES as u32);
                mesh.add_triangle(a, b, a + SIDES as u32);
                mesh.add_triangle(b, b + SIDES as u32, a + SIDES as u32);
            }
        }
        // Lo grabado en el suelo.
        let groove = theme::alpha(light_color, 0.30);
        let circle = |r: f32| (0..=96).map(move |i| round(TAU * i as f32 / 96.0, r));
        thread(mesh, circle(1.26).map(|v| (cam.at(v), groove)), 0.6);
        thread(mesh, circle(0.74).map(|v| (cam.at(v), theme::alpha(light_color, 0.16))), 0.6);
        for i in 0..60 {
            let (a, long) = (TAU * i as f32 / 60.0, if i % 5 == 0 { 0.09 } else { 0.035 });
            thread(mesh, [round(a, 1.26), round(a, 1.26 + long)].into_iter().map(|v| (cam.at(v), groove)), 0.6);
        }
        // Los minutos, encendidos sobre el aro.
        let minutes = TAU * hour.fract();
        let steps = (minutes / TAU * 96.0).ceil().max(1.0) as usize;
        thread(mesh, (0..=steps).map(|i| {
            let k = i as f32 / steps as f32;
            (cam.at(round(minutes * k, 1.26)), theme::alpha(mark, 0.25 + 0.70 * k))
        }), 1.8);

        // Piedras: las doce horas y la aguja.
        let stone = |i: usize| {
            if i == 12 {
                return Block { x: 0.0, z: 0.0, half: [0.060, 0.060], turn: PI / 4.0, low: 0.0, high: 0.98, taper: 0.45 };
            }
            let a = TAU * i as f32 / 12.0;
            let v = round(a, 1.0);
            let high = if i % 3 == 0 { 0.50 } else { 0.30 };
            Block { x: v.0, z: v.2, half: [0.085, 0.040], turn: a, low: 0.0, high, taper: 0.90 }
        };
        let shade = theme::mix(night, floor, 0.10);
        for i in 0..13 {
            let c = stone(i).corners();
            let dark = if i == 12 { 0.88 } else { 0.62 };
            let points: [(Pos2, Color32); 8] = std::array::from_fn(|k| {
                let v = c[k];
                let drop = v.1 / light.1;
                (cam.at(V3(v.0 - light.0 * drop, 0.0, v.2 - light.2 * drop)), theme::alpha(shade, if k < 4 { dark } else { dark * if i == 12 { 0.75 } else { 0.25 } }))
            });
            let (points, colors, n) = wrap(&points);
            face(mesh, &points[..n], &colors[..n], 1.6);
        }
        let now = (hour % 12.0).floor() as usize % 12;
        let at = round(TAU * now as f32 / 12.0, 1.0);
        let foot = cam.at(at);
        glow(mesh, foot, size * 0.16, size * 0.085, mark, 0.34 + 0.05 * (t * 0.7).sin());

        let mut order: [usize; 13] = std::array::from_fn(|i| i);
        order.sort_unstable_by(|a, b| cam.depth(V3(stone(*b).x, 0.0, stone(*b).z)).total_cmp(&cam.depth(V3(stone(*a).x, 0.0, stone(*a).z))));
        let body = theme::mix(tone(20, 26, 40), light_color, 0.10);
        for i in order {
            let lit = i == now;
            stone(i).visible(cam.eye, |side, n, q| {
                let sun = n.dot(light).max(0.0);
                let edge = (1.0 - n.dot(cam.eye.sub(q[0]).unit()).abs()).powi(3) * 0.25;
                let mut top = theme::mix(body, light_color, (0.10 + 0.72 * sun * (0.45 + 0.55 * day) + edge).min(0.74));
                if lit {
                    top = theme::mix(theme::mix(top, mark, 0.66), night, 0.20);
                }
                let foot = if side == 4 { top } else { theme::mix(top, if lit { mark } else { night }, if lit { 0.10 } else { 0.55 }) };
                face(mesh, &q.map(|v| cam.at(v)), &[foot, foot, top, top], 1.0);
            });
        }
    });
}

/// Una ciudad de noche al otro lado del agua: cuanto más trabaja el equipo, más ventanas
/// encendidas, y un faro por cada agente trabajando o esperando.
pub fn city(p: &Painter, rect: Rect, s: &Scene) {
    /// Edificios por fila; tres filas, la del fondo primero: ya salen ordenadas.
    const ROW: usize = 24;
    let t = s.time as f32;
    let horizon = rect.top() + rect.height() * 0.66;
    // En vertical, la ciudad se aleja en vez de quedarse en cuatro edificios.
    let size = rect.height().min(rect.width() * 0.95);
    let aspect = (rect.width() / size.max(1.0)).max(1.0);
    let drift = 0.9 * (t * 0.02).sin();
    let cam = Camera::new(V3(drift, 0.55, 9.0), V3(drift * 0.4, 0.55, 0.0), size * 1.75, pos2(rect.center().x, horizon));
    let night = tone(4, 6, 12);
    let haze = theme::mix(tone(13, 18, 33), shift(s.accent, 0.30), 0.20 + 0.06 * s.energy);
    let light = V3(0.80, 0.45, 0.10).unit();
    let window = theme::mix(signal(s.accent), Color32::WHITE, 0.50);
    let level = 0.20 + 0.52 * s.energy;
    let spread = 2.95 * aspect;

    let block = |i: usize| {
        let id = i as u32 * 7 + 5;
        let (row, k) = (i / ROW, i % ROW);
        let far = [5.0, 2.4, 0.0][row];
        let u = ((k as f32 + 0.5 + 0.7 * (hash(id) - 0.5)) / ROW as f32) * 2.0 - 1.0;
        // Tres grupos de rascacielos y barrios bajos entre medias.
        let peak = |at: f32, wide: f32| (-(u - at).powi(2) / wide).exp();
        let profile = 0.30 + 1.05 * peak(-0.10, 0.030) + 0.75 * peak(0.52, 0.020) + 0.45 * peak(-0.66, 0.020);
        let high = profile * (0.35 + 1.25 * hash(id + 1).powf(1.4)) * [1.9, 1.25, 0.75][row] + 0.12;
        let half = (0.12 + 0.14 * hash(id + 2)) * (1.0 + 0.10 * far);
        Block { x: u * spread * (1.0 + far * 0.10), z: -far - 0.8 * hash(id + 3), half: [half, half * 0.9], turn: 0.35 * (hash(id + 4) - 0.5), low: 0.0, high, taper: if hash(id + 5) < 0.25 { 0.72 } else { 1.0 } }
    };
    // Los faros, en tejados separados y hacia el centro, donde nada los tapa.
    let beacons = [ROW + 10, ROW + 13, ROW + 7, 2 * ROW + 11, 2 * ROW + 18, 2 * ROW + 5];
    let lamp = |i: usize| {
        let place = beacons.iter().position(|b| *b == i)? as u8;
        if place < s.facts.waiting {
            Some((theme::scenery(theme::WARN), 0.75 + 0.25 * (t * 2.2).sin()))
        } else if place < s.facts.waiting + s.facts.working {
            Some((theme::mix(s.accent, Color32::WHITE, 0.75), 0.65 + 0.10 * (t * 0.9 + place as f32).sin()))
        } else {
            None
        }
    };

    sheet(p, |mesh| {
        let shore = ((cam.at(V3(0.0, 0.0, 0.0)).y - rect.top()) / rect.height()).min(0.98);
        sky(mesh, rect, &[(0.0, night), (0.30, theme::mix(night, haze, 0.30)), (0.66, haze), (shore, theme::mix(haze, night, 0.35)), (shore, theme::mix(haze, night, 0.55)), (1.0, night)]);
        glow(mesh, pos2(rect.center().x - rect.width() * 0.04, horizon), size * 0.95, size * 0.42, s.accent, 0.15 + 0.14 * s.energy);
        for i in 0..ROW * 3 {
            let (id, row, block) = (i as u32, i / ROW, block(i));
            let fog = [0.74, 0.42, 0.10][row];
            // Hacia los lados, donde van los iconos y los widgets, los barrios se apagan.
            let aside = 1.0 - 0.60 * ramp(0.25, 0.70, (block.x / spread).abs());
            // Las de lejos tienen menos plantas, pero más altas: en pantalla, igual de grandes.
            let floor = [0.190, 0.140, 0.105][row];
            block.visible(cam.eye, |side, n, q| {
                if q.iter().all(|v| cam.at(*v).x < rect.left()) || q.iter().all(|v| cam.at(*v).x > rect.right()) {
                    return;
                }
                let sun = n.dot(light).max(0.0);
                let top = theme::mix(theme::mix(tone(8, 11, 20), s.accent, 0.04 + 0.26 * sun), haze, fog);
                if side == 4 {
                    return flat(mesh, &q.map(|v| cam.at(v)), top, 0.8);
                }
                let foot = theme::mix(top, haze, 0.30);
                let front = side % 2 == 0;
                let below = |v: V3| cam.at(V3(v.0, -v.1 * 0.85, v.2));
                let sunk = theme::alpha(theme::mix(top, night, 0.25), 0.62);
                flat_down(mesh, &q.map(below), sunk);
                face(mesh, &q.map(|v| cam.at(v)), &[foot, foot, top, top], if front { 0.8 } else { 0.0 });
                if row == 0 && !front {
                    return;
                }
                let across = [2u32, 3, 3][row] - if front { 0 } else { 2 };
                let mut lights = 0.0;
                for f in 1..((block.high / floor) as u32).min(13) {
                    for k in 0..across {
                        let roll = hash(id * 977 + side as u32 * 131 + f * 17 + k);
                        let on = ((level - roll) * 9.0).clamp(0.0, 1.0);
                        if on <= 0.0 {
                            continue;
                        }
                        let (u, v) = ((k as f32 + 0.25) / across as f32, (f as f32 * floor + 0.02) / block.high);
                        let spot = |u: f32, v: f32| {
                            let (a, b) = (q[0].add(q[1].sub(q[0]).scale(u)), q[3].add(q[2].sub(q[3]).scale(u)));
                            cam.at(a.add(b.sub(a).scale(v)))
                        };
                        let (du, dv) = (0.50 / across as f32, 0.30 * floor / block.high);
                        let shine = on * (0.38 + 0.57 * hash(id * 31 + f * 7 + k)) * (1.0 - fog * 0.75) * aside;
                        lights += shine;
                        flat(mesh, &[spot(u, v), spot(u + du, v), spot(u + du, v + dv), spot(u, v + dv)], theme::alpha(window, shine), 0.0);
                    }
                }
                // Lo que esas ventanas dejan en el agua.
                if front && row > 0 && lights > 0.0 {
                    let trail = |k: f32| {
                        let foot = q[0].add(q[1].sub(q[0]).scale(k));
                        [below(foot), below(foot.add(V3(0.0, block.high * 0.9, 0.0)))]
                    };
                    let ([a, d], [b, c]) = (trail(0.36), trail(0.64));
                    flat_down(mesh, &[a, b, c, d], theme::alpha(window, (lights * 0.030).min(0.16)));
                }
            });
            if let Some((color, strength)) = lamp(i) {
                let roof = cam.at(V3(block.x, block.high, block.z));
                let tip = roof - vec2(0.0, size * 0.030);
                thread(mesh, [(roof, theme::alpha(color, 0.35)), (tip, theme::alpha(color, 0.9))].into_iter(), 1.4);
                thread(mesh, [(tip, theme::alpha(color, 0.55 * strength)), (tip - vec2(0.0, size * 0.34), theme::alpha(color, 0.0))].into_iter(), 2.4);
                glow(mesh, tip, size * 0.050, size * 0.050, color, strength);
            }
        }
    });
}

/// Un reflejo: entero arriba y nada abajo.
fn flat_down(mesh: &mut Mesh, points: &[Pos2; 4], color: Color32) {
    face(mesh, points, &[color, color, Color32::TRANSPARENT, Color32::TRANSPARENT], 0.0);
}

/// Papel plegado: un pliegue de Miura entero que respira bajo una luz rasante.
pub fn fold(p: &Painter, rect: Rect, s: &Scene) {
    const COLS: usize = 20;
    const ROWS: usize = 18;
    let t = s.time as f32;
    let size = rect.height();
    let aspect = (rect.width() / size.max(1.0)).max(0.9);
    let cam = Camera::new(V3(0.0, 4.4, 2.6), V3(0.0, 0.0, 0.05), size * 1.62, rect.center());
    let deep = tone(5, 8, 15);
    let paper = theme::mix(tone(24, 32, 50), s.accent, 0.20);
    let bright = theme::mix(s.accent, Color32::WHITE, 0.30);
    let a = 0.5 + 0.4 * (t * 0.03).sin();
    let light = V3(-0.85 * a.cos(), 0.30, -0.85 * a.sin()).unit();
    let wide = 4.2 * aspect / COLS as f32;
    let deep_row = 4.6 / ROWS as f32;

    sheet(p, |mesh| {
        sky(mesh, rect, &[(0.0, deep), (1.0, deep)]);
        let point = |i: usize, j: usize| {
            // Cuánto está plegado: una onda muy lenta que cruza la hoja.
            let (u, v) = (i as f32 / COLS as f32 - 0.5, j as f32 / ROWS as f32 - 0.5);
            let shut = 0.55 + 0.38 * (u * 3.4 + v * 2.2 - t * 0.10).sin() + 0.12 * s.energy;
            let zig = if i % 2 == 1 { 0.62 * deep_row * (0.6 + 0.6 * shut) } else { 0.0 };
            V3((i as f32 - COLS as f32 / 2.0) * wide, if j % 2 == 1 { 0.30 * shut } else { 0.0 }, (j as f32 - ROWS as f32 / 2.0) * deep_row + zig - 0.1)
        };
        for j in 0..ROWS {
            for i in 0..COLS {
                let q = [point(i, j), point(i + 1, j), point(i + 1, j + 1), point(i, j + 1)];
                let mut n = q[1].sub(q[0]).cross(q[3].sub(q[0])).unit();
                if n.1 < 0.0 {
                    n = n.scale(-1.0);
                }
                let sun = n.dot(light).max(0.0);
                let (u, v) = ((i as f32 + 0.5) / COLS as f32 - 0.42, (j as f32 + 0.5) / ROWS as f32 - 0.42);
                let fall = (-(u * u * 4.0 + v * v * 4.0)).exp();
                let shade = |low: f32| theme::mix(theme::mix(deep, paper, (0.25 + 0.75 * fall) * low), bright, sun.powf(1.5) * 0.55 * fall * low);
                // Los valles, más oscuros que las crestas.
                let (near, far) = if j % 2 == 0 { (shade(0.55), shade(1.0)) } else { (shade(1.0), shade(0.55)) };
                face(mesh, &q.map(|v| cam.at(v)), &[near, near, far, far], 0.0);
            }
        }
        for j in 0..=ROWS {
            if j % 2 == 0 {
                continue;
            }
            let v = j as f32 / ROWS as f32 - 0.42;
            thread(mesh, (0..=COLS).map(|i| {
                let u = i as f32 / COLS as f32 - 0.42;
                (cam.at(point(i, j)), theme::alpha(bright, 0.42 * (-(u * u * 5.0 + v * v * 5.0)).exp()))
            }), 0.7);
        }
    });
}

pub const BODIES: usize = crate::apps::CATEGORIES.len();

/// Un planetario con un cuerpo por categoría de aplicaciones, el mismo sólido que en el Director:
/// crece la que más se usa hoy y brilla la que tiene algo abierto.
pub fn planets(p: &Painter, rect: Rect, s: &Scene) {
    let t = s.time as f32;
    let (center, size) = stage(rect, 0.47);
    let size = size.min(rect.width() * 0.66);
    let cam = Camera::new(V3(0.0, 2.7, 5.2), V3(0.0, 0.0, 0.0), size * 1.75, center);
    /// Tramos de cada órbita: los justos para que no se noten las esquinas.
    const STEPS: [usize; BODIES] = [36, 40, 44, 48, 52, 56, 60, 64, 68];
    let night = tone(5, 7, 14);
    let low = theme::mix(tone(9, 12, 22), s.accent, 0.06);
    let line = theme::mix(s.accent, Color32::WHITE, 0.35);
    let orbit = |i: usize| 0.60 + 0.20 * i as f32;
    let place = |i: usize| {
        let a = 2.4 * i as f32 + 0.8 + t * 0.035 / orbit(i).powf(1.5);
        V3(a.cos() * orbit(i), 0.0, a.sin() * orbit(i))
    };
    sheet(p, |mesh| {
        sky(mesh, rect, &[(0.0, night), (1.0, low)]);
        glow(mesh, center, size * 0.85, size * 0.45, s.accent, 0.16);
        for i in 0..BODIES {
            let me = place(i);
            let from = me.2.atan2(me.0);
            thread(mesh, (0..=STEPS[i]).map(|k| {
                // Cada órbita se apaga por detrás de su planeta, como una estela.
                let u = k as f32 / STEPS[i] as f32;
                let a = from - TAU * u;
                (cam.at(V3(a.cos() * orbit(i), 0.0, a.sin() * orbit(i))), theme::alpha(line, 0.09 + 0.45 * (1.0 - u).powi(4)))
            }), 0.7);
        }
        // Un eclipse: el centro no compite con los planetas.
        let core = theme::mix(s.accent, Color32::WHITE, 0.55);
        glow(mesh, center, size * 0.20, size * 0.20, core, 0.75);
        let ring = |r: f32| (0..=48).map(move |i| center + Vec2::angled(TAU * i as f32 / 48.0) * r);
        let start = mesh.vertices.len() as u32;
        for at in ring(size * 0.052) {
            mesh.colored_vertex(at, night);
        }
        for i in 1..48 {
            mesh.add_triangle(start, start + i, start + i + 1);
        }
        thread(mesh, ring(size * 0.052).map(|at| (at, core)), 2.0);

        let mut order: [usize; BODIES] = std::array::from_fn(|i| i);
        order.sort_unstable_by(|a, b| cam.depth(place(*b)).total_cmp(&cam.depth(place(*a))));
        for i in order {
            let category = &crate::apps::CATEGORIES[i];
            let at = place(i);
            let color = theme::scenery(theme::rgb(category.color));
            let look = super::solid::Look {
                center: cam.at(at),
                radius: cam.focal / cam.depth(at) * (0.050 + 0.125 * s.facts.usage[i]),
                turn: super::solid::Turn::new(t * 0.12 + i as f32, 0.4),
                color,
                alpha: 1.0,
            };
            if s.facts.open[i] {
                glow(mesh, look.center, look.radius * 2.4, look.radius * 2.4, color, 0.42);
            }
            super::solid::cast(mesh, super::solid::of_category(category.id), &look);
        }
    });
}
