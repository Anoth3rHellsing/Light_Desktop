//! Astra. Nebulosa, polvo estelar, eclipse y órbitas en una sola malla.
//! La semilla determina el cielo. El tiempo solo desplaza las luces y los satélites.

use super::wallpaper::{hash, shift, Scene};
use crate::theme;
use eframe::egui::{pos2, vec2, Color32, Mesh, Painter, Pos2, Rect, Vec2};
use std::f32::consts::{FRAC_PI_2, TAU};

pub(super) fn paint(p: &Painter, rect: Rect, scene: &Scene) {
    let reduced = theme::low_end() || theme::high_contrast();
    let time = if reduced || !theme::motion() || theme::software_drawing() { 0.0 } else { scene.time as f32 };
    super::worlds::sheet(p, |mesh| draw(mesh, rect, scene, time, reduced));
}

/// Luz elíptica con el borde transparente. Con cuatro puntas sirve de estrella.
fn light(mesh: &mut Mesh, at: Pos2, size: Vec2, color: Color32, sides: u32) {
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(at, color);
    for i in 0..sides {
        let (s, c) = (TAU * i as f32 / sides as f32).sin_cos();
        mesh.colored_vertex(at + vec2(c * size.x, s * size.y), Color32::TRANSPARENT);
        mesh.add_triangle(base, base + 1 + i, base + 1 + (i + 1) % sides);
    }
}

fn sky(mesh: &mut Mesh, rect: Rect, scene: &Scene, time: f32, reduced: bool) {
    let (cols, rows) = if reduced { (10u32, 6) } else { (40, 22) };
    let seed = scene.facts.orbit_seed;
    let phase = hash(seed) * TAU;
    let ink = theme::scenery(Color32::from_rgb(5, 8, 20));
    let blue = theme::scenery(theme::mix(Color32::from_rgb(46, 146, 244), scene.accent, 0.54));
    let rose = theme::scenery(theme::mix(Color32::from_rgb(192, 66, 202), shift(scene.accent, 0.95), 0.43));
    let breath = 0.88 + 0.08 * (time * 0.14).sin() + 0.06 * scene.energy;
    // Dos brazos inclinados de gas iluminado, con una franja de polvo en sombra.
    for row in 0..=rows {
        let v = row as f32 / rows as f32;
        for col in 0..=cols {
            let u = col as f32 / cols as f32;
            let i = row * (cols + 1) + col;
            let dust = hash(seed.wrapping_add(i));
            let twist = phase + 7.0 * u + 2.0 * v + time * 0.041;
            let d = v - 0.49 + 0.42 * (u - 0.5) + 0.10 * twist.sin() + 0.036 * (twist * 2.4 + v * 5.0).cos();
            let falloff = 1.0 - (1.4 * (u - 0.5).powi(2) + 1.9 * (v - 0.5).powi(2)).min(0.95);
            let cloud = (0.16 * (-9.0 * d * d).exp() + 0.20 * (-58.0 * (d + 0.12).powi(2)).exp()
                + 0.11 * (-180.0 * (d - 0.09).powi(2)).exp()) * (0.67 + 0.33 * dust);
            let hue = 0.5 + 0.48 * (5.0 * u + 2.8 * v + phase + time * 0.034).cos();
            let color = theme::mix(ink, theme::mix(blue, rose, hue), (0.038 + cloud) * falloff * breath);
            mesh.colored_vertex(pos2(rect.left() + u * rect.width(), rect.top() + v * rect.height()), color);
            if row > 0 && col > 0 {
                let up = i - cols - 1;
                mesh.add_triangle(up - 1, up, i - 1);
                mesh.add_triangle(up, i, i - 1);
            }
        }
    }

    // Las más cercanas derivan más deprisa. Cada estrella conserva su fase al repintar.
    let count = if reduced { 42u32 } else { 210 };
    for i in 0..count {
        let noise = |n: u32| hash(seed.wrapping_add(1024 + i * 5 + n));
        let depth = noise(0);
        let phase = noise(1) * TAU;
        let drift = phase + time * (0.012 + 0.03 * depth);
        let at = rect.min + vec2(rect.width() * noise(2), rect.height() * noise(3))
            + vec2(drift.sin(), drift.cos()) * (12.0 * depth);
        let twinkle = 0.5 + 0.5 * (time * (0.45 + depth) + phase).sin();
        let tint = theme::mix(theme::mix(blue, rose, noise(4)), Color32::WHITE, 0.62);
        let size = 0.95 + depth * (0.9 + twinkle);
        light(mesh, at, Vec2::splat(size), theme::alpha(tint, 0.45 + 0.52 * twinkle), 4);
        if !reduced && i % 15 == 0 {
            let flash = theme::alpha(tint, 0.21 + 0.49 * twinkle);
            light(mesh, at, vec2(size * 4.2, 0.9), flash, 4);
            light(mesh, at, vec2(0.9, size * 3.1), flash, 4);
        }
    }
}

fn draw(mesh: &mut Mesh, rect: Rect, scene: &Scene, time: f32, reduced: bool) {
    sky(mesh, rect, scene, time, reduced);
    let center = rect.center();
    let span = rect.width().min(rect.height()).max(1.0);
    let facts = scene.facts;
    let seed = facts.orbit_seed;
    let rays = theme::mix(scene.accent, Color32::WHITE, 0.28);
    let signal = if facts.waiting > 0 { theme::scenery(theme::WARN) } else { rays };
    let pulse = 0.5 + 0.5 * (time * 1.32).sin();
    let active = (facts.working.min(3) as f32 / 3.0 + scene.energy * 0.5).min(1.0);
    if !reduced {
        light(mesh, center, vec2(0.28, 0.12) * span, theme::alpha(scene.accent, 0.09 + 0.045 * active), 40);
        light(mesh, center, vec2(0.26, 0.0028) * span, theme::alpha(rays, 0.29 + 0.15 * pulse), 12);
    }

    let rings = facts.orbit_count.clamp(2, 10);
    let progress = facts.progress.clamp(0.0, 1.0);
    let steps = if reduced { 36 } else { 80 };
    for ring in 0..rings {
        let k = ring as f32 / (rings - 1) as f32;
        let phase = hash(seed.wrapping_add(3300 + ring as u32)) * TAU;
        let tilt = -0.23 + k * (0.23 * (phase + time * 0.035).sin() - 0.16);
        let (s, c) = tilt.sin_cos();
        let radius = span * (0.116 + 0.352 * k);
        let major = vec2(c, s) * radius;
        let minor = vec2(-s, c) * (radius * (0.53 - k * 0.16));
        let hue = if ring == 0 { signal } else { shift(rays, 0.14 + k * 0.78) };
        let fraction = if ring == 0 { progress } else { (phase / TAU + time * (0.016 - k * 0.012)).fract() };

        // Dos franjas con borde transparente. El primer arco va de las doce al
        // progreso real; en los siguientes la luz deja una estela al pasar.
        for step in 0..=steps {
            let f = step as f32 / steps as f32;
            let (sin, cos) = (f * TAU - FRAC_PI_2).sin_cos();
            let at = center + major * cos + minor * sin;
            let tangent = minor * cos - major * sin;
            let trail = (1.0 - (fraction - f).rem_euclid(1.0) * 4.2).max(0.0).powi(2);
            let lit = ring == 0 && progress > 0.0 && f <= progress;
            let strength = if lit { 0.94 } else if ring == 0 { 0.32 } else { 0.22 + 0.07 * sin + 0.56 * trail };
            let edge = vec2(-tangent.y, tangent.x).normalized() * if lit { 2.35 } else { 1.3 };
            let base = mesh.vertices.len() as u32;
            mesh.colored_vertex(at - edge, Color32::TRANSPARENT);
            mesh.colored_vertex(at, theme::alpha(hue, strength));
            mesh.colored_vertex(at + edge, Color32::TRANSPARENT);
            if step > 0 {
                for j in [base, base + 1] {
                    mesh.add_triangle(j - 3, j - 2, j);
                    mesh.add_triangle(j - 2, j + 1, j);
                }
            }
        }
        let (sin, cos) = (fraction * TAU - FRAC_PI_2).sin_cos();
        let at = center + major * cos + minor * sin;
        let size = (span * 0.0054).clamp(3.5, 8.5) * (1.0 + 0.21 * sin);
        if !reduced {
            light(mesh, at, Vec2::splat(size * (3.5 + active * pulse)), theme::alpha(hue, 0.50), 16);
        }
        light(mesh, at, Vec2::splat(size), hue, 12);
        light(mesh, at, Vec2::splat(size * 0.46), Color32::WHITE, 8);
    }

    // Eclipse. Un filo de luz irregular recorta el disco sobre la corona.
    let radius = span * 0.029;
    light(mesh, center, Vec2::splat(radius * 2.5), theme::alpha(signal, 0.40 + pulse * 0.15), 48);
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(center, theme::scenery(Color32::from_rgb(4, 6, 17)));
    let sides = if reduced { 24 } else { 64 };
    for i in 0..=sides {
        let angle = TAU * i as f32 / sides as f32;
        let (s, c) = angle.sin_cos();
        let radial = vec2(c, s) * radius;
        let shine = (0.5 + 0.5 * (angle + time * 0.34).cos()).powi(6);
        let rim = theme::mix(signal, Color32::WHITE, 0.18 + 0.82 * shine);
        let j = mesh.vertices.len() as u32;
        mesh.colored_vertex(center + radial * 0.94, theme::mix(theme::scenery(Color32::from_rgb(8, 12, 30)), rim, 0.22 * shine));
        mesh.colored_vertex(center + radial, rim);
        mesh.colored_vertex(center + radial * (1.10 + 0.35 * shine), Color32::TRANSPARENT);
        if i > 0 {
            mesh.add_triangle(base, j - 3, j);
            for b in [j, j + 1] {
                mesh.add_triangle(b - 3, b - 2, b);
                mesh.add_triangle(b - 2, b + 1, b);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WallpaperStyle;
    use crate::ui::wallpaper::Facts;

    #[test]
    fn ten_orbits_stay_within_budget_and_accept_any_seed() {
        let scene = Scene {
            style: WallpaperStyle::Astra, accent: Color32::WHITE, time: 4.0, energy: 1.0, dim: 0.0, image: None,
            facts: Facts { orbit_count: 10, orbit_seed: u32::MAX, ..Facts::SAMPLE },
        };
        let render = |scene: &Scene, reduced| {
            let mut mesh = Mesh::default();
            draw(&mut mesh, Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)), scene, 4.0, reduced);
            assert!(mesh.vertices.iter().all(|v| v.pos.x.is_finite() && v.pos.y.is_finite()));
            assert!(mesh.indices.iter().all(|&i| (i as usize) < mesh.vertices.len()));
            mesh
        };
        let normal = render(&scene, false);
        assert!(normal.vertices.len() <= 5700);
        assert!(render(&scene, true).vertices.len() < normal.vertices.len() / 2);
        let done = Scene { facts: Facts { progress: 1.0, ..scene.facts }, ..scene };
        let completed = render(&done, false);
        assert!(normal.vertices.iter().zip(&completed.vertices).any(|(a, b)| a.pos != b.pos));
    }
}
