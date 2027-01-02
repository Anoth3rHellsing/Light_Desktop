//! Fondos dinámicos. Todo se dibuja con geometría de egui (sin shaders propios),
//! así funciona igual con cualquier backend gráfico y cuesta muy poca GPU.

use crate::config::{Config, WallpaperStyle};
use crate::state::Shared;
use crate::theme;
use crate::widgets::AgentStatus;
use std::time::{Duration, Instant};
use super::worlds::{self, BODIES};
use eframe::egui::{self, pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

pub struct Scene<'a> {
    pub style: WallpaperStyle,
    pub accent: Color32,
    /// Segundos de animación.
    pub time: f64,
    /// 0..1: carga del equipo y actividad de agentes (aviva el fondo).
    pub energy: f32,
    /// 0 = normal; 1 = muy atenuado (para usarlo detrás del lanzador).
    pub dim: f32,
    pub image: Option<&'a egui::TextureHandle>,
    pub facts: Facts,
}

/// Lo que algunos fondos cuentan. Todo lo tenía ya LightDesktop: aquí no se mide nada, y no sale
/// ningún nombre, solo cantidades.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facts {
    /// Hora local, con decimales.
    pub hour: f32,
    /// Agentes trabajando y agentes que esperan algo del usuario.
    pub working: u8,
    pub waiting: u8,
    pub orbit_seed: u32,
    pub orbit_count: u8,
    pub progress: f32,
    /// Por categoría de aplicaciones: 0..1 según lo que se ha usado hoy, y si hay algo abierto.
    pub usage: [f32; BODIES],
    pub open: [bool; BODIES],
}

impl Facts {
    /// Para las miniaturas: un momento cualquiera en el que se ve bien de qué va cada fondo.
    pub const SAMPLE: Facts = Facts {
        hour: 10.4,
        working: 1,
        waiting: 0,
        orbit_seed: 47,
        orbit_count: 5,
        progress: 0.65,
        usage: [0.50, 0.15, 0.35, 1.0, 0.10, 0.25, 0.75, 0.10, 0.05],
        open: [false, false, false, true, false, false, true, false, false],
    };
}

/// Lo que cuenta ahora el fondo elegido. Se rehace cada par de segundos, no en cada fotograma.
pub fn facts(shared: &Shared, cfg: &Config) -> Facts {
    static LAST: parking_lot::Mutex<Option<(Instant, WallpaperStyle, Facts)>> = parking_lot::Mutex::new(None);
    let style = cfg.desktop.wallpaper;
    // En reposo los avisos de agentes pueden ser el único dibujo. No perderlos
    // por el caché de dos segundos del reloj y del historial de programas.
    if style == WallpaperStyle::Astra {
        let mut sky = Facts { orbit_seed: cfg.desktop.orbit_seed, orbit_count: cfg.desktop.orbit_count, progress: 0.0, working: 0, waiting: 0, ..Facts::SAMPLE };
        let store = shared.widgets.read();
        let summary = store.summary();
        sky.progress = store.widgets.iter().filter_map(|w| w.progress.map(|v| (w.updated, v))).max_by_key(|item| item.0)
            .map_or_else(|| summary.tasks_done as f32 / summary.tasks_total.max(1) as f32, |(_, value)| value.clamp(0.0, 1.0));
        sky.working = summary.working.min(255) as u8;
        sky.waiting = summary.attention.min(255) as u8;
        return sky;
    }
    let mut last = LAST.lock();
    if let Some((at, of, facts)) = *last {
        if of == style && at.elapsed() < Duration::from_secs(2) {
            return facts;
        }
    }
    let now = chrono::Local::now();
    let mut facts = Facts { hour: super::day_fraction(&now) * 24.0, working: 0, waiting: 0, usage: [0.0; BODIES], open: [false; BODIES], ..Facts::SAMPLE };
    if style == WallpaperStyle::City && cfg.desktop.reactive {
        let store = shared.widgets.read();
        let count = |status: AgentStatus| store.sessions.iter().filter(|s| s.status == status).count().min(3) as u8;
        (facts.working, facts.waiting) = (count(AgentStatus::Working), count(AgentStatus::Attention));
    }
    if style == WallpaperStyle::Planets && shared.demo {
        (facts.usage, facts.open) = (Facts::SAMPLE.usage, Facts::SAMPLE.open);
    } else if style == WallpaperStyle::Planets {
        let day = shared.usage.lock().day(&crate::system::usage::today_key());
        let catalog = shared.catalog.read();
        let place = |app: Option<&crate::apps::AppEntry>| {
            let app = app?;
            crate::apps::CATEGORIES.iter().position(|c| c.id == app.category(&cfg.apps))
        };
        for (program, secs) in &day.apps {
            if let Some(i) = place(catalog.by_program(program)) {
                facts.usage[i] += *secs as f32;
            }
        }
        let most = facts.usage.iter().copied().fold(0.0, f32::max);
        // Al empezar el día no hay nada medido: todos a medio tamaño.
        facts.usage = facts.usage.map(|secs| if most < 60.0 { 0.35 } else { (secs / most).sqrt() });
        for window in &shared.shell.read().windows {
            if let Some(i) = place(window.app.id.as_deref().and_then(|id| catalog.get(id)).or_else(|| catalog.by_program(&window.exe))) {
                facts.open[i] = true;
            }
        }
    }
    *last = Some((Instant::now(), style, facts));
    facts
}

fn rgb_f(c: Color32) -> [f32; 3] {
    [c.r() as f32, c.g() as f32, c.b() as f32]
}

fn from_f(c: [f32; 3]) -> Color32 {
    Color32::from_rgb(c[0].clamp(0.0, 255.0) as u8, c[1].clamp(0.0, 255.0) as u8, c[2].clamp(0.0, 255.0) as u8)
}

/// Gira el tono de un color mezclándolo con sus canales rotados: barato y suficiente.
pub fn shift(color: Color32, amount: f32) -> Color32 {
    let [r, g, b] = rgb_f(color);
    let t = amount.clamp(0.0, 1.0);
    from_f([r + (b - r) * t, g + (r - g) * t, b + (g - b) * t])
}

/// Ruido determinista 0..1 a partir de un índice.
pub fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x & 0x00FF_FFFF) as f32 / 16_777_215.0
}

/// Degradado vertical base con viñeta: lo comparten varios estilos.
fn base_gradient(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let (top, bottom) = (theme::scenery(top), theme::scenery(bottom));
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}

fn aurora(painter: &Painter, rect: Rect, s: &Scene) {
    const COLS: usize = 30;
    const ROWS: usize = 17;
    let t = s.time as f32;
    let aspect = rect.width() / rect.height().max(1.0);
    let glow = 0.62 + 0.38 * s.energy;

    // Tres luces que derivan despacio por la pantalla.
    let lights = [
        (0.30 + 0.22 * (t * 0.050).sin(), 0.35 + 0.20 * (t * 0.037).cos(), 0.42, rgb_f(s.accent)),
        (0.72 + 0.18 * (t * 0.041 + 1.7).cos(), 0.62 + 0.22 * (t * 0.031 + 0.4).sin(), 0.48, rgb_f(shift(s.accent, 0.75))),
        (0.50 + 0.30 * (t * 0.027 + 3.1).sin(), 0.15 + 0.12 * (t * 0.045 + 2.2).cos(), 0.36, rgb_f(shift(s.accent, 0.35))),
    ];
    let base = rgb_f(theme::scenery(Color32::from_rgb(7, 10, 17)));

    let mut mesh = egui::Mesh::default();
    for row in 0..=ROWS {
        for col in 0..=COLS {
            let u = col as f32 / COLS as f32;
            let v = row as f32 / ROWS as f32;
            let mut c = base;
            for (lx, ly, radius, color) in lights {
                let dx = (u - lx) * aspect;
                let dy = v - ly;
                let d2 = (dx * dx + dy * dy) / (radius * radius);
                let k = (-d2 * 1.6).exp() * 0.46 * glow;
                c[0] += color[0] * k;
                c[1] += color[1] * k;
                c[2] += color[2] * k;
            }
            // Viñeta: los bordes caen hacia el negro para que la barra y los widgets respiren.
            let edge = ((u - 0.5).powi(2) * 1.4 + (v - 0.5).powi(2) * 2.0).min(1.0);
            let fade = 1.0 - edge * 0.55;
            mesh.colored_vertex(
                pos2(rect.left() + u * rect.width(), rect.top() + v * rect.height()),
                from_f([c[0] * fade, c[1] * fade, c[2] * fade]),
            );
        }
    }
    let stride = (COLS + 1) as u32;
    for row in 0..ROWS as u32 {
        for col in 0..COLS as u32 {
            let i = row * stride + col;
            mesh.add_triangle(i, i + 1, i + stride);
            mesh.add_triangle(i + 1, i + stride + 1, i + stride);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn constellation(painter: &Painter, rect: Rect, s: &Scene) {
    base_gradient(painter, rect, Color32::from_rgb(8, 11, 19), Color32::from_rgb(4, 6, 10));
    let t = s.time as f32;
    let count = ((rect.width() * rect.height()) / 21_000.0).clamp(28.0, 96.0) as u32;
    let reach = 150.0;

    let points: Vec<Pos2> = (0..count)
        .map(|i| {
            let (bx, by) = (hash(i * 4 + 1), hash(i * 4 + 2));
            let (vx, vy) = (hash(i * 4 + 3) - 0.5, hash(i * 4 + 4) - 0.5);
            // Deriva lenta con rebote suave: seno sobre una fase propia de cada punto.
            let x = (bx + vx * 0.012 * t + 0.03 * (t * 0.11 + bx * 9.0).sin()).rem_euclid(1.0);
            let y = (by + vy * 0.012 * t + 0.03 * (t * 0.09 + by * 7.0).cos()).rem_euclid(1.0);
            pos2(rect.left() + x * rect.width(), rect.top() + y * rect.height())
        })
        .collect();

    let line_alpha = 0.16 + 0.14 * s.energy;
    for i in 0..points.len() {
        for j in (i + 1)..points.len() {
            let d = points[i].distance(points[j]);
            if d < reach {
                let a = (1.0 - d / reach) * line_alpha;
                painter.line_segment([points[i], points[j]], Stroke::new(1.0, theme::alpha(s.accent, a)));
            }
        }
    }
    for (i, p) in points.iter().enumerate() {
        let twinkle = 0.55 + 0.45 * (t * (0.4 + hash(i as u32 * 7) * 0.8) + i as f32).sin();
        let radius = 1.2 + hash(i as u32 * 13 + 5) * 1.6;
        painter.circle_filled(*p, radius, theme::alpha(theme::mix(s.accent, Color32::WHITE, 0.5), 0.35 + 0.5 * twinkle));
    }
}

fn waves(painter: &Painter, rect: Rect, s: &Scene) {
    base_gradient(painter, rect, Color32::from_rgb(7, 10, 18), Color32::from_rgb(10, 14, 24));
    let t = s.time as f32;
    let layers = 5;
    let step = 18.0;
    let cols = (rect.width() / step).ceil() as usize + 1;

    for layer in 0..layers {
        let depth = layer as f32 / (layers - 1) as f32; // 0 = lejos, 1 = cerca
        let base_y = rect.top() + rect.height() * (0.46 + 0.11 * layer as f32);
        let amplitude = rect.height() * (0.035 + 0.022 * depth) * (0.8 + 0.4 * s.energy);
        let speed = 0.10 + 0.07 * depth;
        let color = theme::mix(shift(s.accent, 0.7 - 0.6 * depth), theme::scenery(Color32::from_rgb(10, 14, 24)), 0.35);
        let crest = theme::alpha(color, 0.20 + 0.10 * depth);
        let trough = theme::alpha(color, 0.02);

        let mut mesh = egui::Mesh::default();
        let mut ridge = Vec::with_capacity(cols);
        for i in 0..cols {
            let x = rect.left() + i as f32 * step;
            let u = x / rect.width().max(1.0);
            let y = base_y
                + amplitude * (u * 5.2 + t * speed + layer as f32 * 1.3).sin()
                + amplitude * 0.45 * (u * 11.7 - t * speed * 1.6 + layer as f32).sin();
            mesh.colored_vertex(pos2(x, y), crest);
            mesh.colored_vertex(pos2(x, rect.bottom()), trough);
            ridge.push(pos2(x, y));
            if i > 0 {
                let b = (i as u32 - 1) * 2;
                mesh.add_triangle(b, b + 1, b + 2);
                mesh.add_triangle(b + 1, b + 3, b + 2);
            }
        }
        painter.add(Shape::mesh(mesh));
        painter.add(Shape::line(ridge, Stroke::new(1.0, theme::alpha(color, 0.35 + 0.25 * depth))));
    }
}

fn grid(painter: &Painter, rect: Rect, s: &Scene) {
    base_gradient(painter, rect, Color32::from_rgb(8, 11, 18), Color32::from_rgb(5, 7, 11));
    let t = s.time as f32;
    let spacing = 34.0;
    let cols = (rect.width() / spacing).ceil() as i32 + 1;
    let rows = (rect.height() / spacing).ceil() as i32 + 1;
    let mut mesh = egui::Mesh::default();
    let bright = theme::mix(s.accent, Color32::WHITE, 0.25);

    for row in 0..rows {
        for col in 0..cols {
            let x = rect.left() + col as f32 * spacing + spacing * 0.5;
            let y = rect.top() + row as f32 * spacing + spacing * 0.5;
            // Dos frentes de onda que se cruzan: el patrón nunca se repite igual.
            let w1 = ((col as f32 * 0.34 + row as f32 * 0.21) - t * 0.55).sin();
            let w2 = ((col as f32 * 0.13 - row as f32 * 0.29) + t * 0.32).sin();
            let v = ((w1 + w2) * 0.5).max(0.0).powf(2.2);
            let a = 0.05 + v * (0.42 + 0.3 * s.energy);
            let size = 1.4 + v * 2.2;
            mesh.add_colored_rect(Rect::from_center_size(pos2(x, y), vec2(size, size)), theme::alpha(bright, a));
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Un relieve de facetas en perspectiva que se recorre despacio bajo un sol tallado.
fn terrain(painter: &Painter, rect: Rect, s: &Scene) {
    const COLS: usize = 34;
    const ROWS: usize = 22;
    let t = s.time as f32 * 0.35;
    let sky = theme::mix(theme::scenery(Color32::from_rgb(5, 7, 14)), shift(s.accent, 0.6), 0.05);
    let haze = theme::mix(theme::scenery(Color32::from_rgb(9, 13, 24)), shift(s.accent, 0.35), 0.22 + 0.10 * s.energy);
    let horizon = rect.top() + rect.height() * 0.56;
    base_gradient(painter, Rect::from_min_max(rect.min, pos2(rect.right(), horizon)), sky, haze);
    base_gradient(painter, Rect::from_min_max(pos2(rect.left(), horizon), rect.max), haze, Color32::from_rgb(4, 6, 11));

    let unit = rect.height();
    let sun = pos2(rect.left() + rect.width() * 0.66, horizon - unit * 0.17);
    super::solid::halo(painter, sun, unit * 0.62, 0.85, s.accent, 0.20 + 0.10 * s.energy);
    // Detrás del Director estorbaría a lo que hay escrito: solo queda su resplandor.
    if s.dim <= 0.0 {
    let look = super::solid::Look { center: sun, radius: unit * 0.115, turn: super::solid::Turn::new(s.time as f32 * 0.06, 0.35), color: theme::mix(s.accent, Color32::WHITE, 0.25), alpha: 0.95 };
    super::solid::draw(painter, super::solid::of_category("internet"), &look);
    }

    // Un punto del suelo: x a lo ancho, z hacia el fondo; la altura sale solo de su sitio en el mundo.
    let step = 0.42;
    let first = (t / step).floor();
    let aspect = rect.width() / unit.max(1.0);
    let height = |x: f32, z: f32| {
        let hills = 0.34 * (x * 0.9 + 1.3).sin() * (z * 0.7).cos() + 0.22 * (x * 1.9 - z * 1.1).sin() + 0.10 * (x * 4.3 + z * 3.1).sin();
        // El valle por donde se pasa queda llano; las laderas suben hacia los lados.
        hills * (0.25 + (x.abs() * 0.32).min(1.1)) + (x.abs() * 0.10).min(0.45)
    };
    let mut points = Vec::with_capacity((COLS + 1) * (ROWS + 1));
    for row in 0..=ROWS {
        let z = (first + row as f32) * step;
        let far = z - t + 0.72;
        for col in 0..=COLS {
            let spread = 1.5 + far * 0.75;
            let x = (col as f32 / COLS as f32 * 2.0 - 1.0) * spread * aspect;
            let h = height(x, z);
            let k = 0.62 / far;
            points.push((pos2(rect.center().x + x * k * unit, horizon + (0.62 - h) * k * unit * 0.80), [x, h, z], far));
        }
    }
    let mut mesh = egui::Mesh::default();
    let light = {
        let l = [0.45f32, 0.62, 0.64];
        let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        [l[0] / n, l[1] / n, l[2] / n]
    };
    let ground = theme::mix(theme::scenery(Color32::from_rgb(12, 17, 30)), s.accent, 0.16);
    let lit = theme::mix(shift(s.accent, 0.12), Color32::WHITE, 0.10);
    for row in (0..ROWS).rev() {
        for col in 0..COLS {
            let i = row * (COLS + 1) + col;
            let (a, b, c, d) = (i, i + 1, i + COLS + 1, i + COLS + 2);
            for tri in if (row + first as usize + col) % 2 == 0 { [[a, b, c], [b, d, c]] } else { [[a, b, d], [a, d, c]] } {
                let [p0, p1, p2] = tri.map(|i| points[i].1);
                let (u, v) = ([p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]], [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]]);
                let mut n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6) * if n[1] < 0.0 { -1.0 } else { 1.0 };
                n = n.map(|c| c / len);
                let lambert = (n[0] * light[0] + n[1] * light[1] + n[2] * light[2]).max(0.0);
                let far = tri.iter().map(|i| points[*i].2).sum::<f32>() / 3.0;
                let fog = ((far - 1.2) / 6.6).clamp(0.0, 1.0).powf(0.8);
                let color = theme::mix(theme::mix(ground, lit, lambert.powf(3.0) * (0.50 + 0.25 * s.energy)), haze, fog);
                let base = mesh.vertices.len() as u32;
                for i in tri {
                    mesh.colored_vertex(points[i].0, color);
                }
                mesh.add_triangle(base, base + 1, base + 2);
            }
        }
    }
    painter.with_clip_rect(rect.intersect(painter.clip_rect())).add(Shape::mesh(mesh));
}

/// Quieto y sin nada encima: la primera luz sobre un horizonte. Es lo que se ve con LowEnd, así
/// que va en una sola malla que no pinta dos veces ningún píxel.
fn still(painter: &Painter, rect: Rect, s: &Scene) {
    const COLS: usize = 16;
    const ROWS: usize = 12;
    let top = rgb_f(theme::scenery(Color32::from_rgb(6, 8, 14)));
    let light = rgb_f(s.accent);
    let cool = rgb_f(shift(s.accent, 0.6));
    let aspect = rect.width() / rect.height().max(1.0);
    let mut mesh = egui::Mesh::default();
    for row in 0..=ROWS {
        for col in 0..=COLS {
            let (u, v) = (col as f32 / COLS as f32, row as f32 / ROWS as f32);
            let (dx, dy) = ((u - 0.44) * aspect, v - 0.78);
            // Un arco ancho y bajo, y otro más frío y más alto que lo recoge.
            let near = (-(dx * dx * 1.1 + dy * dy * 16.0)).exp() * 0.30;
            let wide = (-(dx * dx * 0.35 + dy * dy * 5.0)).exp() * 0.13;
            // Bajo el horizonte cae a negro.
            let ground = 1.0 - ((v - 0.80) / 0.20).clamp(0.0, 1.0) * 0.72;
            let c = std::array::from_fn(|i| (top[i] + light[i] * near + cool[i] * wide) * ground);
            mesh.colored_vertex(pos2(rect.left() + u * rect.width(), rect.top() + v * rect.height()), from_f(c));
            if row > 0 && col > 0 {
                let i = (row * (COLS + 1) + col) as u32;
                let up = i - COLS as u32 - 1;
                mesh.add_triangle(up - 1, up, i - 1);
                mesh.add_triangle(up, i, i - 1);
            }
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn image(painter: &Painter, rect: Rect, s: &Scene) {
    let Some(texture) = s.image else { return still(painter, rect, s) };
    // Recorte tipo "cover": llena la pantalla sin deformar.
    let size = texture.resolution_vec2();
    let screen_ratio = rect.width() / rect.height().max(1.0);
    let image_ratio = size.x / size.y.max(1.0);
    let uv = if image_ratio > screen_ratio {
        let w = screen_ratio / image_ratio;
        Rect::from_min_max(pos2(0.5 - w / 2.0, 0.0), pos2(0.5 + w / 2.0, 1.0))
    } else {
        let h = image_ratio / screen_ratio;
        Rect::from_min_max(pos2(0.0, 0.5 - h / 2.0), pos2(1.0, 0.5 + h / 2.0))
    };
    painter.image(texture.id(), rect, uv, Color32::WHITE);
    painter.rect_filled(rect, 0.0, Color32::from_black_alpha(70));
}

pub fn paint(painter: &Painter, rect: Rect, scene: &Scene) {
    // En Grafito el fondo es el mismo dibujo, pero sin color y más apagado.
    let neutral = Scene { accent: theme::mix(theme::scenery(scene.accent), Color32::BLACK, 0.45), ..*scene };
    let scene = if theme::style() == crate::config::UiStyle::Graphite { &neutral } else { scene };
    match scene.style {
        WallpaperStyle::Aurora => aurora(painter, rect, scene),
        WallpaperStyle::Astra => super::astra::paint(painter, rect, scene),
        WallpaperStyle::Constellation => constellation(painter, rect, scene),
        WallpaperStyle::Waves => waves(painter, rect, scene),
        WallpaperStyle::Grid => grid(painter, rect, scene),
        WallpaperStyle::Terrain => terrain(painter, rect, scene),
        WallpaperStyle::Solstice => worlds::solstice(painter, rect, scene),
        WallpaperStyle::Planets => worlds::planets(painter, rect, scene),
        WallpaperStyle::City => worlds::city(painter, rect, scene),
        WallpaperStyle::Fold => worlds::fold(painter, rect, scene),
        WallpaperStyle::Static => still(painter, rect, scene),
        WallpaperStyle::Image => image(painter, rect, scene),
    }
    if scene.dim > 0.0 {
        painter.rect_filled(rect, 0.0, theme::alpha(theme::backdrop_tint(), 0.86 * scene.dim.clamp(0.0, 1.0)));
    }
}

/// El fondo es un paisaje, no texto: en una ventana ampliada se queda como estaba, y así la barra de
/// Cristal sigue casando con lo que tiene debajo.
pub fn paint_unzoomed(painter: &Painter, rect: Rect, scene: &Scene) {
    let zoom = super::access::zoom_of(painter.ctx().viewport_id());
    if zoom == 1.0 {
        return paint(painter, rect, scene);
    }
    let layer = painter.layer_id();
    let start = painter.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    let mut large = painter.clone();
    large.set_clip_rect(painter.clip_rect() * zoom);
    paint(&large, rect * zoom, scene);
    painter.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        list.transform_range(start, list.next_idx(), egui::emath::TSTransform::from_scaling(1.0 / zoom));
    });
}

/// El instante y la energía con que se dibujó el escritorio por última vez, para que la barra de
/// Cristal pinte el mismo trozo que hay debajo.
static SHOWN: parking_lot::Mutex<(f64, f32)> = parking_lot::Mutex::new((0.0, 0.0));

pub fn shown() -> (f64, f32) {
    *SHOWN.lock()
}

pub fn set_shown(time: f64, energy: f32) {
    *SHOWN.lock() = (time, energy);
}

/// ¿Este estilo cambia con el tiempo? Si no, no hace falta repintar.
pub fn is_animated(style: WallpaperStyle) -> bool {
    !matches!(style, WallpaperStyle::Static | WallpaperStyle::Image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable_and_bounded() {
        for i in 0..2000 {
            let h = hash(i);
            assert!((0.0..=1.0).contains(&h));
            assert_eq!(h, hash(i));
        }
        // Reparto razonable: que no caiga todo en la misma mitad.
        let low = (0..2000).filter(|i| hash(*i) < 0.5).count();
        assert!((800..1200).contains(&low), "{low}");
    }

    const SCREEN: Rect = Rect { min: Pos2::ZERO, max: pos2(1920.0, 1080.0) };

    fn scene(style: WallpaperStyle, time: f64, energy: f32) -> Scene<'static> {
        Scene { style, accent: theme::accent(crate::config::Accent::Lumen), time, energy, dim: 0.0, image: None, facts: Facts { waiting: 1, working: 2, ..Facts::SAMPLE } }
    }

    const NEW: [WallpaperStyle; 6] = [WallpaperStyle::Astra, WallpaperStyle::Solstice, WallpaperStyle::Planets, WallpaperStyle::City, WallpaperStyle::Fold, WallpaperStyle::Static];

    /// Los widgets y los iconos van sobre un panel que deja ver el fondo: por debajo de su texto,
    /// ningún momento de la animación puede tener un brillo que lo borre.
    #[test]
    fn text_stays_readable_over_every_new_one() {
        let ctx = egui::Context::default();
        let light = |c: [f32; 3]| {
            let ch = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * ch(c[0] / 255.0) + 0.7152 * ch(c[1] / 255.0) + 0.0722 * ch(c[2] / 255.0)
        };
        for ui in crate::config::UiStyle::ALL {
            // Cristal multiplica por 0,80 y Grafito es opaco; 0,50 es el panel más fino (los iconos).
            let opacity = [0.50, 0.40, 0.96][ui as usize];
            let colors = theme::palette_of(ui);
            for style in WallpaperStyle::ALL {
                let (mut text, mut dim) = (f32::MAX, f32::MAX);
                for (i, accent) in crate::config::Accent::ALL.into_iter().enumerate() {
                    for time in 0..4 {
                        let mut scene = scene(style, (i * 4 + time) as f64 * 37.0, [0.0, 0.4, 1.0, 0.2][time]);
                        scene.accent = theme::accent(accent);
                        scene.facts.hour = (i * 4 + time) as f32 * 1.21;
                        let image = crate::ui::thumb::render(&ctx, &scene, SCREEN, [320, 180]);
                        let mut under: Vec<f32> = image.pixels().iter().map(|p| {
                            let mix = |a: u8, b: u8| a as f32 * (1.0 - opacity) + b as f32 * opacity;
                            light([mix(p.r(), colors.panel.r()), mix(p.g(), colors.panel.g()), mix(p.b(), colors.panel.b())])
                        }).collect();
                        under.sort_by(f32::total_cmp);
                        // Fuera el 0,5 % más claro: son destellos de unos pocos píxeles.
                        let worst = under[under.len() * 995 / 1000];
                        let contrast = |c: Color32| (light(rgb_f(c)) + 0.05) / (worst + 0.05);
                        (text, dim) = (text.min(contrast(colors.text)), dim.min(contrast(colors.text_dim)));
                    }
                }
                println!("{ui:?} {:<14} texto {text:.1} · secundario {dim:.1}", style.label());
                if NEW.contains(&style) {
                    assert!(text >= 4.5 && dim >= 3.0, "{ui:?} {style:?}: {text:.2} {dim:.2}");
                }
            }
        }
    }

    /// En el Director hay texto tenue que informa, y va directamente sobre el fondo o sobre paneles
    /// con su brillo: 4,5 el texto y lo secundario, y 3 lo tenue, con cualquier fondo.
    #[test]
    fn the_director_stays_readable_over_every_wallpaper() {
        let ctx = egui::Context::default();
        let over = |under: [f32; 3], c: Color32, a: f32| std::array::from_fn::<f32, 3, _>(|i| under[i] * (1.0 - a) + c.to_array()[i] as f32 * a);
        let light = |c: [f32; 3]| {
            let ch = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * ch(c[0] / 255.0) + 0.7152 * ch(c[1] / 255.0) + 0.0722 * ch(c[2] / 255.0)
        };
        let mut poor = Vec::new();
        for ui in crate::config::UiStyle::ALL {
            let colors = theme::palette_of(ui);
            let tint = theme::backdrop_tint_of(ui);
            let sheen = if ui == crate::config::UiStyle::Glass { theme::SHEEN_LIGHT } else { 0.0 };
            for style in WallpaperStyle::ALL {
                let dim = 0.86 * theme::backdrop_dim_of(ui, style);
                // Una imagen del usuario puede ser blanca.
                let white = style == WallpaperStyle::Image;
                let mut worst = [f32::MAX; 4];
                for i in 0..10 {
                    let mut scene = scene(style, i as f64 * 37.0, [0.0, 0.4, 1.0, 0.2][i % 4]);
                    scene.accent = theme::accent(crate::config::Accent::ALL[i % 5]);
                    scene.facts.hour = i as f32 * 2.4;
                    let image = crate::ui::thumb::render(&ctx, &scene, SCREEN, [240, 135]);
                    let brightest = |paint: &dyn Fn([f32; 3]) -> [f32; 3]| {
                        let mut all: Vec<f32> = image.pixels().iter().map(|p| light(paint(over(rgb_f(if white { Color32::WHITE } else { Color32::from_rgb(p.r(), p.g(), p.b()) }), tint, dim)))).collect();
                        all.sort_by(f32::total_cmp);
                        all[all.len() * 995 / 1000]
                    };
                    let bare = brightest(&|c| c);
                    let panel = brightest(&|c| over(over(c, colors.panel, theme::panel_opacity_of(ui, 0.55)), Color32::WHITE, sheen * 0.7));
                    let contrast = |c: Color32, under: f32| (light(rgb_f(c)) + 0.05) / (under + 0.05);
                    for (w, v) in worst.iter_mut().zip([contrast(colors.text_dim, bare), contrast(colors.text_faint, bare), contrast(colors.text_dim, panel), contrast(colors.text_faint, panel)]) {
                        *w = w.min(v);
                    }
                }
                println!("{ui:?} {:<14} fondo: secundario {:.1}, tenue {:.1} · panel: secundario {:.1}, tenue {:.1}", style.label(), worst[0], worst[1], worst[2], worst[3]);
                if worst[0] < 4.5 || worst[1] < 3.0 || worst[2] < 4.5 || worst[3] < 3.0 {
                    poor.push(format!("{ui:?} {style:?} {worst:.2?}"));
                }
            }
        }
        assert!(poor.is_empty(), "{poor:#?}");
    }

    fn vertices(ctx: &egui::Context, scene: &Scene, screen: Rect) -> usize {
        crate::ui::thumb::shapes(ctx, scene, screen).iter().map(|c| if let egui::epaint::Primitive::Mesh(m) = &c.primitive { m.vertices.len() } else { 0 }).sum()
    }

    /// Lo que cuesta cada fondo, a plena carga y también en una pantalla ancha y en una vertical.
    #[test]
    fn no_wallpaper_is_expensive() {
        let ctx = egui::Context::default();
        for style in WallpaperStyle::ALL {
            let (mut paint_ms, mut whole_ms) = (f64::MAX, f64::MAX);
            for i in 0..60 {
                let scene = scene(style, i as f64 * 0.1, 1.0);
                let layer = egui::LayerId::background();
                let started = Instant::now();
                paint(&Painter::new(ctx.clone(), layer, SCREEN), SCREEN, &scene);
                paint_ms = paint_ms.min(started.elapsed().as_secs_f64() * 1000.0);
                ctx.graphics_mut(|g| std::mem::take(g.entry(layer)));
                let started = Instant::now();
                crate::ui::thumb::shapes(&ctx, &scene, SCREEN);
                whole_ms = whole_ms.min(started.elapsed().as_secs_f64() * 1000.0);
            }
            let sizes = [(1920.0, 1080.0), (3440.0, 1440.0), (1080.0, 1920.0)];
            let most = sizes.map(|(w, h)| (0..8).map(|i| vertices(&ctx, &scene(style, i as f64 * 40.0, 1.0), Rect::from_min_size(Pos2::ZERO, vec2(w, h)))).max().unwrap());
            println!("{:<14} paint {paint_ms:.3} ms · con teselado {whole_ms:.3} ms · vértices {most:?}", style.label());
            assert!(whole_ms < 12.0, "{style:?}: {whole_ms:.2} ms");
            if NEW.contains(&style) {
                // Ninguno con más piezas que Relieve, tampoco en los peores casos.
                assert!(most.iter().all(|n| *n <= 5700), "{style:?}: {most:?}");
            }
        }
    }

    /// Para verlos sin abrir nada: deja un PNG de cada uno en `OUT`. Lo demás es optativo
    /// (`IDS=city,fold SIZE=2560x1080 UI=graphite ACCENT=amber TIME=60 HOUR=22.5 ENERGY=0.9 WAIT=1`).
    #[test]
    #[ignore = "solo dibuja, no comprueba nada"]
    fn pictures() {
        let env = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
        let number = |k: &str, d: &str| env(k, d).parse::<f32>().unwrap();
        let ctx = egui::Context::default();
        let size: Vec<usize> = env("SIZE", "1920x1080").split('x').map(|v| v.parse().unwrap()).collect();
        let ui = crate::config::UiStyle::ALL.into_iter().find(|s| format!("{s:?}").eq_ignore_ascii_case(&env("UI", "lumen")));
        theme::set_style(ui.unwrap());
        for id in env("IDS", "solstice,planets,city,fold").split(',') {
            let facts = Facts { hour: number("HOUR", "10.4"), working: number("WORK", "0") as u8, waiting: number("WAIT", "0") as u8, ..Facts::SAMPLE };
            let accent = theme::accent(crate::config::Accent::from_id(&env("ACCENT", "lumen")).unwrap());
            let scene = Scene { accent, facts, ..scene(WallpaperStyle::from_id(id).unwrap(), number("TIME", "0") as f64, number("ENERGY", "0.35")) };
            let image = crate::ui::thumb::render(&ctx, &scene, Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32)), [size[0], size[1]]);
            let rgb: Vec<u8> = image.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
            image::RgbImage::from_raw(size[0] as u32, size[1] as u32, rgb).unwrap().save(format!("{}/{id}{}.png", env("OUT", "."), env("TAG", ""))).unwrap();
        }
    }

    #[test]
    fn only_some_styles_animate() {
        assert!(is_animated(WallpaperStyle::Aurora));
        assert!(!is_animated(WallpaperStyle::Static));
        assert!(!is_animated(WallpaperStyle::Image));
    }
}
