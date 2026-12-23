//! Sólidos facetados en 3D, dibujados con la misma geometría que el resto de la interfaz.
//!
//! Son unas decenas de triángulos que se giran y proyectan en la CPU (microsegundos), sin
//! sombreadores propios: se ven igual con cualquier gráfica, también sin ella. No tienen reloj:
//! solo cuestan algo cuando la ventana que los lleva se está dibujando.

use crate::theme;
use eframe::egui::{pos2, Color32, Mesh, Painter, Pos2, Shape, Stroke};
use std::collections::BTreeSet;
use std::f32::consts::TAU;
use std::sync::OnceLock;

/// x a la derecha, y hacia abajo (como la pantalla), z hacia quien mira.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct V3(pub f32, pub f32, pub f32);

impl V3 {
    pub fn add(self, o: V3) -> V3 {
        V3(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }

    pub fn sub(self, o: V3) -> V3 {
        self.add(o.scale(-1.0))
    }

    pub fn scale(self, k: f32) -> V3 {
        V3(self.0 * k, self.1 * k, self.2 * k)
    }

    pub fn dot(self, o: V3) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }

    pub fn cross(self, o: V3) -> V3 {
        V3(self.1 * o.2 - self.2 * o.1, self.2 * o.0 - self.0 * o.2, self.0 * o.1 - self.1 * o.0)
    }

    pub fn unit(self) -> V3 {
        self.scale(1.0 / self.dot(self).sqrt().max(1e-6))
    }
}

/// De arriba a la izquierda y algo por delante.
const LIGHT: V3 = V3(-0.48, -0.70, 0.53);
/// Distancia de la cámara, en radios del sólido.
const CAMERA: f32 = 4.2;

/// Un giro ya calculado.
#[derive(Clone, Copy)]
pub struct Turn([V3; 3]);

impl Turn {
    /// Primero sobre su eje vertical y luego inclinado hacia quien mira.
    pub fn new(spin: f32, tilt: f32) -> Turn {
        let ((sa, ca), (sb, cb)) = (spin.sin_cos(), tilt.sin_cos());
        Turn([V3(ca, 0.0, sa), V3(sb * sa, cb, -sb * ca), V3(-cb * sa, sb, cb * ca)])
    }

    pub fn apply(&self, v: V3) -> V3 {
        V3(self.0[0].dot(v), self.0[1].dot(v), self.0[2].dot(v))
    }
}

pub fn project(center: Pos2, radius: f32, v: V3) -> Pos2 {
    let k = radius * CAMERA / (CAMERA - v.2).max(0.4);
    pos2(center.x + v.0 * k, center.y + v.1 * k)
}

pub struct Solid {
    points: Vec<V3>,
    faces: Vec<Vec<usize>>,
    normals: Vec<V3>,
    edges: Vec<(usize, usize)>,
}

impl Solid {
    fn new(points: Vec<V3>, mut faces: Vec<Vec<usize>>) -> Solid {
        // Tamaño 1 y todas las caras mirando hacia fuera, venga como venga la lista.
        let far = points.iter().map(|v| v.dot(*v).sqrt()).fold(1e-6, f32::max);
        let points: Vec<V3> = points.into_iter().map(|v| v.scale(1.0 / far)).collect();
        let normal = |f: &[usize]| points[f[1]].sub(points[f[0]]).cross(points[f[2]].sub(points[f[0]])).unit();
        for face in &mut faces {
            if normal(face).dot(middle(&points, face)) < 0.0 {
                face.reverse();
            }
        }
        let normals = faces.iter().map(|f| normal(f)).collect();
        let edges: BTreeSet<(usize, usize)> = faces
            .iter()
            .flat_map(|f| (0..f.len()).map(move |i| (f[i], f[(i + 1) % f.len()])))
            .map(|(a, b)| (a.min(b), a.max(b)))
            .collect();
        Solid { points, faces, normals, edges: edges.into_iter().collect() }
    }

    fn octahedron() -> Solid {
        Solid::spindle(4, 1.0, 1.0)
    }

    /// Dos pirámides por la base.
    fn spindle(sides: usize, up: f32, down: f32) -> Solid {
        let mut points: Vec<V3> = ring(sides, 1.0, 0.0);
        points.push(V3(0.0, -up, 0.0));
        points.push(V3(0.0, down, 0.0));
        let faces = (0..sides).flat_map(|i| [vec![i, (i + 1) % sides, sides], vec![i, (i + 1) % sides, sides + 1]]).collect();
        Solid::new(points, faces)
    }

    fn prism(sides: usize, half: f32) -> Solid {
        let mut points = ring(sides, 1.0, -half);
        points.extend(ring(sides, 1.0, half));
        let mut faces: Vec<Vec<usize>> = vec![(0..sides).collect(), (sides..sides * 2).collect()];
        faces.extend((0..sides).map(|i| vec![i, (i + 1) % sides, sides + (i + 1) % sides, sides + i]));
        Solid::new(points, faces)
    }

    /// Una gema tallada: mesa plana arriba, corona, y todo hacia un punto abajo.
    fn gem(sides: usize) -> Solid {
        let mut points = ring(sides, 0.58, -0.50);
        points.extend(ring(sides, 1.0, -0.12));
        points.push(V3(0.0, 0.92, 0.0));
        let mut faces: Vec<Vec<usize>> = vec![(0..sides).collect()];
        for i in 0..sides {
            let next = (i + 1) % sides;
            faces.push(vec![i, next, sides + next, sides + i]);
            faces.push(vec![sides + i, sides + next, sides * 2]);
        }
        Solid::new(points, faces)
    }

    fn tetrahedron() -> Solid {
        let points = vec![V3(1.0, 1.0, 1.0), V3(-1.0, -1.0, 1.0), V3(-1.0, 1.0, -1.0), V3(1.0, -1.0, -1.0)];
        Solid::new(points, vec![vec![0, 1, 2], vec![0, 1, 3], vec![0, 2, 3], vec![1, 2, 3]])
    }

    fn icosahedron() -> Solid {
        let g = (1.0 + 5f32.sqrt()) / 2.0;
        let mut points = Vec::new();
        for a in [-1.0, 1.0] {
            for b in [-g, g] {
                points.extend([V3(0.0, a, b), V3(a, b, 0.0), V3(b, 0.0, a)]);
            }
        }
        // Las caras son los tríos de vértices que están a la distancia de una arista (2).
        let near = |i: usize, j: usize| {
            let d: V3 = points[i].sub(points[j]);
            (d.dot(d) - 4.0).abs() < 0.01
        };
        let mut faces = Vec::new();
        for i in 0..12 {
            for j in i + 1..12 {
                for k in j + 1..12 {
                    if near(i, j) && near(j, k) && near(i, k) {
                        faces.push(vec![i, j, k]);
                    }
                }
            }
        }
        Solid::new(points, faces)
    }

    /// Cada cara pasa a ser un vértice y cada vértice, una cara.
    fn dual(&self) -> Solid {
        let points: Vec<V3> = self.faces.iter().map(|f| middle(&self.points, f)).collect();
        let faces = (0..self.points.len())
            .map(|v| {
                let axis = self.points[v].unit();
                let side = axis.cross(if axis.0.abs() < 0.8 { V3(1.0, 0.0, 0.0) } else { V3(0.0, 1.0, 0.0) }).unit();
                let other = axis.cross(side);
                let mut around: Vec<usize> = (0..self.faces.len()).filter(|f| self.faces[*f].contains(&v)).collect();
                around.sort_by(|a, b| {
                    let angle = |f: usize| points[f].dot(other).atan2(points[f].dot(side));
                    angle(*a).total_cmp(&angle(*b))
                });
                around
            })
            .collect();
        Solid::new(points, faces)
    }

    /// Cada triángulo en cuatro, sobre la esfera.
    fn geodesic() -> Solid {
        let base = Solid::icosahedron();
        let mut points: Vec<V3> = base.points.iter().map(|v| v.unit()).collect();
        let mut middles = std::collections::HashMap::new();
        let mut faces = Vec::new();
        for face in &base.faces {
            let mut mid = |a: usize, b: usize| {
                *middles.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    points.push(points[a].add(points[b]).unit());
                    points.len() - 1
                })
            };
            let (a, b, c) = (face[0], face[1], face[2]);
            let (ab, bc, ca) = (mid(a, b), mid(b, c), mid(c, a));
            faces.extend([vec![a, ab, ca], vec![b, bc, ab], vec![c, ca, bc], vec![ab, bc, ca]]);
        }
        Solid::new(points, faces)
    }

    /// Dos tetraedros cruzados: una estrella de ocho puntas.
    fn star() -> Solid {
        let mut points = Vec::new();
        for i in 0..8 {
            let s = |bit: i32| if i >> bit & 1 == 0 { -1.0 } else { 1.0 };
            points.push(V3(s(0), s(1), s(2)));
        }
        let core = Solid::octahedron();
        let at = points.len();
        points.extend(core.points.iter().copied());
        let mut faces = Vec::new();
        for tip in 0..8 {
            let near: Vec<usize> = (0..6).filter(|i| core.points[*i].dot(points[tip]) > 0.5).map(|i| at + i).collect();
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                faces.push(vec![tip, near[a], near[b]]);
            }
        }
        Solid::new(points, faces)
    }
}

fn ring(sides: usize, radius: f32, y: f32) -> Vec<V3> {
    (0..sides)
        .map(|i| {
            let a = TAU * i as f32 / sides as f32;
            V3(radius * a.cos(), y, radius * a.sin())
        })
        .collect()
}

fn middle(points: &[V3], face: &[usize]) -> V3 {
    face.iter().fold(V3(0.0, 0.0, 0.0), |sum, i| sum.add(points[*i])).scale(1.0 / face.len() as f32)
}

/// El sólido de cada categoría.
pub fn of_category(id: &str) -> &'static Solid {
    static ALL: OnceLock<Vec<(&str, Solid)>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        vec![
            ("work", Solid::prism(4, 0.707)),
            ("productivity", Solid::prism(6, 0.62)),
            ("ai", Solid::icosahedron()),
            ("dev", Solid::spindle(4, 1.25, 1.25)),
            ("games", Solid::star()),
            ("creative", Solid::gem(8)),
            ("internet", Solid::geodesic()),
            ("system", Solid::icosahedron().dual()),
            ("other", Solid::tetrahedron()),
        ]
    });
    all.iter().find(|(name, _)| *name == id).map(|(_, s)| s).unwrap_or(&all[8].1)
}

fn shade(color: Color32, normal: V3, height: f32) -> Color32 {
    let light = LIGHT.unit();
    let lit = normal.dot(light).max(0.0);
    let bounce = V3(2.0 * normal.dot(light) * normal.0 - light.0, 2.0 * normal.dot(light) * normal.1 - light.1, 2.0 * normal.dot(light) * normal.2 - light.2);
    let shine = bounce.2.max(0.0).powi(14) * 0.65;
    let rim = (1.0 - normal.2.abs()).powi(3) * 0.35;
    let dark = theme::mix(color, Color32::from_rgb(6, 9, 18), 0.80);
    let body = theme::mix(dark, color, 0.12 + 0.88 * lit - 0.14 * height);
    theme::mix(body, Color32::WHITE, shine + rim)
}

pub struct Look {
    pub center: Pos2,
    pub radius: f32,
    pub turn: Turn,
    pub color: Color32,
    pub alpha: f32,
}

/// El contorno de una nube de puntos (envolvente convexa), en orden.
fn outline(mut points: Vec<Pos2>) -> Vec<Pos2> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut hull: Vec<Pos2> = Vec::with_capacity(points.len() * 2);
    // Primero el lado de abajo y luego, de vuelta, el de arriba.
    for back in [false, true] {
        let start = hull.len();
        let mut add = |at: Pos2| {
            while hull.len() >= start + 2 {
                let (a, b) = (hull[hull.len() - 2], hull[hull.len() - 1]);
                if (b.x - a.x) * (at.y - a.y) - (b.y - a.y) * (at.x - a.x) > 0.0 {
                    break;
                }
                hull.pop();
            }
            hull.push(at);
        };
        if back { points.iter().rev().for_each(|p| add(*p)) } else { points.iter().for_each(|p| add(*p)) }
        hull.pop();
    }
    hull
}

/// Cristal: se ven las caras de detrás a través de las de delante.
pub fn draw(p: &Painter, solid: &Solid, look: &Look) {
    let points: Vec<V3> = solid.points.iter().map(|v| look.turn.apply(*v)).collect();
    let flat: Vec<Pos2> = points.iter().map(|v| project(look.center, look.radius, *v)).collect();
    if theme::low_end() {
        // Solo la silueta, de un color.
        let edge = Stroke::new((look.radius * 0.05).clamp(1.0, 2.0), theme::alpha(look.color, look.alpha));
        p.add(Shape::convex_polygon(outline(flat), theme::alpha(theme::mix(theme::panel(), look.color, 0.35), look.alpha), edge));
        return;
    }
    let mut order: Vec<(f32, usize, V3, bool)> = (0..solid.faces.len())
        .map(|f| {
            let (n, m) = (look.turn.apply(solid.normals[f]), middle(&points, &solid.faces[f]));
            (m.2, f, n, n.dot(V3(-m.0, -m.1, CAMERA - m.2)) > 0.0)
        })
        .collect();
    order.sort_by(|a, b| a.3.cmp(&b.3).then(a.0.total_cmp(&b.0)));

    let mut mesh = Mesh::default();
    let mut seen = vec![false; points.len()];
    for (_, f, n, front) in &order {
        let base = mesh.vertices.len() as u32;
        let face = &solid.faces[*f];
        for i in face {
            let color = if *front { shade(look.color, *n, points[*i].1) } else { shade(look.color, n.scale(-1.0), 0.6) };
            mesh.colored_vertex(flat[*i], theme::alpha(color, look.alpha * if *front { 0.84 } else { 0.42 }));
            seen[*i] |= front;
        }
        for k in 1..face.len() as u32 - 1 {
            mesh.add_triangle(base, base + k, base + k + 1);
        }
    }
    p.add(Shape::mesh(mesh));
    // Las aristas dan el filo y, de paso, tapan el escalonado del borde de las caras.
    let line = theme::mix(look.color, Color32::WHITE, 0.55);
    for (a, b) in &solid.edges {
        let front = seen[*a] && seen[*b];
        p.line_segment([flat[*a], flat[*b]], Stroke::new(1.0, theme::alpha(line, look.alpha * if front { 0.60 } else { 0.10 })));
    }
}

/// El mismo cristal dentro de una malla que ya se está llenando: sin pedir memoria y sin las
/// aristas de detrás. Es para los fondos, que se dibujan muchas veces por segundo.
pub fn cast(mesh: &mut Mesh, solid: &Solid, look: &Look) {
    const MOST: usize = 80;
    let mut points = [V3(0.0, 0.0, 0.0); MOST];
    let mut order = [(0.0f32, 0usize); MOST];
    let mut seen = [false; MOST];
    let (points, order) = (&mut points[..solid.points.len()], &mut order[..solid.faces.len()]);
    for (to, from) in points.iter_mut().zip(&solid.points) {
        *to = look.turn.apply(*from);
    }
    for (f, slot) in order.iter_mut().enumerate() {
        *slot = (middle(points, &solid.faces[f]).2, f);
    }
    order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    for back in [true, false] {
        for (_, f) in order.iter() {
            let (n, m) = (look.turn.apply(solid.normals[*f]), middle(points, &solid.faces[*f]));
            if (n.dot(V3(-m.0, -m.1, CAMERA - m.2)) <= 0.0) != back {
                continue;
            }
            let base = mesh.vertices.len() as u32;
            for i in &solid.faces[*f] {
                let color = if back { shade(look.color, n.scale(-1.0), 0.6) } else { shade(look.color, n, points[*i].1) };
                mesh.colored_vertex(project(look.center, look.radius, points[*i]), theme::alpha(color, look.alpha * if back { 0.42 } else { 0.84 }));
                seen[*i] |= !back;
            }
            for k in 1..solid.faces[*f].len() as u32 - 1 {
                mesh.add_triangle(base, base + k, base + k + 1);
            }
        }
    }
    let line = theme::alpha(theme::mix(look.color, Color32::WHITE, 0.55), look.alpha * 0.60);
    for (a, b) in &solid.edges {
        if seen[*a] && seen[*b] {
            super::worlds::thread(mesh, [*a, *b].into_iter().map(|i| (project(look.center, look.radius, points[i]), line)), 1.0);
        }
    }
}

/// Un resplandor redondo que se apaga hacia fuera.
pub fn halo(p: &Painter, center: Pos2, radius: f32, squash: f32, color: Color32, strength: f32) {
    if theme::low_end() {
        return;
    }
    const SIDES: u32 = 40;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, theme::alpha(color, strength));
    for (k, a) in [(0.45, 0.40), (1.0, 0.0)] {
        for i in 0..SIDES {
            let (s, c) = (TAU * i as f32 / SIDES as f32).sin_cos();
            mesh.colored_vertex(pos2(center.x + c * radius * k, center.y + s * radius * k * squash), theme::alpha(color, strength * a));
        }
    }
    for i in 0..SIDES {
        let (a, b) = (1 + i, 1 + (i + 1) % SIDES);
        mesh.add_triangle(0, a, b);
        mesh.add_triangle(a, a + SIDES, b);
        mesh.add_triangle(b, a + SIDES, b + SIDES);
    }
    p.add(Shape::mesh(mesh));
}

/// El núcleo de «Optimizar»: una esfera de 80 piezas. Las que faltan por hacer están sueltas
/// alrededor; al hacerlas encajan. `whole` 0..1 es cuánto está entero.
pub fn core(p: &Painter, center: Pos2, radius: f32, time: f32, whole: f32, scan: Option<f32>, accent: Color32, loose: Color32) {
    if theme::low_end() {
        return super::components::ring(p, center, radius * 0.9, radius * 0.16, whole, accent);
    }
    static PIECES: OnceLock<(Solid, Vec<usize>)> = OnceLock::new();
    let (solid, rank) = PIECES.get_or_init(|| {
        let solid = Solid::geodesic();
        // Un orden revuelto pero siempre el mismo (37 y 80 no comparten divisores).
        let rank = (0..solid.faces.len()).map(|i| (i * 37 + 11) % solid.faces.len()).collect();
        (solid, rank)
    });
    let turn = Turn::new(time * 0.22, 0.38);
    let count = solid.faces.len() as f32;
    halo(p, center, radius * 1.75, 1.0, accent, 0.05 + 0.13 * whole);
    halo(p, center, radius * 0.95, 1.0, theme::mix(accent, Color32::WHITE, 0.45), 0.55);

    let mut pieces: Vec<(f32, [Pos2; 3], Color32, f32)> = (0..solid.faces.len())
        .map(|f| {
            let fit = (whole * count - rank[f] as f32).clamp(0.0, 1.0);
            let fit = fit * fit * (3.0 - 2.0 * fit);
            let (out, normal) = (1.0 - fit, turn.apply(solid.normals[f]));
            let wobble = (time * 0.9 + rank[f] as f32).sin();
            let away = normal.scale(out * (0.16 + 0.42 * (rank[f] % 7) as f32 / 6.0 + 0.04 * wobble));
            let points: [V3; 3] = std::array::from_fn(|i| turn.apply(solid.points[solid.faces[f][i]]));
            let mid = points[0].add(points[1]).add(points[2]).scale(1.0 / 3.0);
            // Las sueltas, además, algo más pequeñas y ladeadas.
            let (s, c) = (out * 0.5 * wobble).sin_cos();
            let shown = points.map(|v| {
                let d = v.sub(mid).scale(0.94 - 0.20 * out);
                project(center, radius, mid.add(away).add(d.scale(c)).add(normal.cross(d).scale(s)))
            });
            let front = normal.2 > 0.0;
            let mut color = shade(theme::mix(loose, accent, fit), if front { normal } else { normal.scale(-1.0) }, 0.0);
            if let Some(scan) = scan {
                // Un barrido de luz de arriba abajo mientras se mira el equipo.
                let near = 1.0 - ((mid.1 - (scan * 2.6 - 1.3)).abs() / 0.35).min(1.0);
                color = theme::mix(color, Color32::WHITE, near * 0.6);
            }
            (mid.2 + away.2, shown, color, if front { 0.90 } else { 0.38 })
        })
        .collect();
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, points, color, alpha) in pieces {
        // De canto son una astilla: con borde, sus puntas saldrían disparadas.
        let (a, b) = (points[1] - points[0], points[2] - points[0]);
        let longest = a.length().max(b.length()).max((points[2] - points[1]).length());
        let thickness = (a.x * b.y - a.y * b.x).abs() / longest.max(0.01);
        if thickness < 0.8 {
            continue;
        }
        let edge = Stroke::new(0.8, theme::alpha(theme::mix(color, Color32::WHITE, 0.35), alpha * 0.8));
        p.add(Shape::convex_polygon(points.to_vec(), theme::alpha(color, alpha), if thickness < 6.0 { Stroke::NONE } else { edge }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_solid_is_closed_and_looks_outwards() {
        for category in crate::apps::CATEGORIES {
            let solid = of_category(category.id);
            // Euler: vértices − aristas + caras = 2, solo si está cerrado y sin repetir caras.
            assert_eq!(solid.points.len() as i32 - solid.edges.len() as i32 + solid.faces.len() as i32, 2, "{}", category.id);
            for (face, normal) in solid.faces.iter().zip(&solid.normals) {
                assert!(normal.dot(middle(&solid.points, face)) > 0.0, "{}", category.id);
            }
            assert!(solid.points.iter().all(|v| v.dot(*v) <= 1.0001));
        }
        assert_eq!(Solid::geodesic().faces.len(), 80);
        assert_eq!(Solid::icosahedron().dual().faces.len(), 12);
    }

    #[test]
    fn outline_keeps_only_the_corners() {
        let square = vec![pos2(0.0, 0.0), pos2(1.0, 1.0), pos2(2.0, 0.0), pos2(1.0, 0.0), pos2(2.0, 2.0), pos2(0.0, 2.0)];
        let hull = outline(square);
        assert_eq!(hull.len(), 4, "{hull:?}");
        assert!(!hull.contains(&pos2(1.0, 1.0)));
    }

    #[test]
    fn turning_keeps_the_size() {
        let turn = Turn::new(1.1, 0.4);
        let v = turn.apply(V3(0.3, -0.5, 0.7));
        assert!((v.dot(v) - 0.83).abs() < 1e-4);
        assert_eq!(project(pos2(10.0, 20.0), 50.0, V3(0.0, 0.0, 0.0)), pos2(10.0, 20.0));
        let (near, far) = (project(pos2(0.0, 0.0), 50.0, V3(1.0, 0.0, 0.9)), project(pos2(0.0, 0.0), 50.0, V3(1.0, 0.0, -0.9)));
        assert!(near.x > far.x, "lo cercano se ve más grande");
    }
}
