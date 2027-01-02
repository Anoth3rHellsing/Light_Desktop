//! El vitral del dock. Cada aplicación tiñe las facetas vecinas, más al acercar el ratón.
//! El dibujo no tiene reloj propio: solo se anima mientras la luz alcanza al puntero.

use super::wallpaper::{hash, shift};
use crate::{platform, theme};
use eframe::egui::{pos2, vec2, Color32, Mesh, Pos2, Rect, Shape, Stroke, StrokeKind, Ui};
use std::time::{Duration, Instant};

pub const PITCH: f32 = 57.0;

/// Una sola pasada en el hilo de iconos. El negro de la silueta y los píxeles casi
/// transparentes no cuentan. Ponderar el color evita que gane el fondo de una baldosa blanca.
pub fn dominant(rgba: &[u8]) -> Option<Color32> {
    let mut bins = [[0u64; 4]; 64];
    let mut solid = false;
    for pixel in rgba.chunks_exact(4) {
        let alpha = pixel[3] as u64;
        if alpha < 144 { continue; }
        solid = true;
        let channel = |c: u8| ((c as u64 * 255 + alpha / 2) / alpha).min(255);
        let (r, g, b) = (channel(pixel[0]), channel(pixel[1]), channel(pixel[2]));
        let high = r.max(g).max(b);
        if high < 55 { continue; }
        let chroma = high - r.min(g).min(b);
        let weight = alpha * (48 + chroma) * high;
        let slot = ((r >> 6) * 16 + (g >> 6) * 4 + (b >> 6)) as usize;
        let bin = &mut bins[slot];
        bin[0] += weight;
        bin[1] += r * weight;
        bin[2] += g * weight;
        bin[3] += b * weight;
    }
    let [n, r, g, b] = bins.into_iter().max_by_key(|bin| bin[0])?;
    // Un glifo monocromo negro sobre transparencia necesita luz blanca en el cristal oscuro.
    if n == 0 { return solid.then_some(Color32::WHITE); }
    let color = Color32::from_rgb((r / n) as u8, (g / n) as u8, (b / n) as u8);
    let high = color.r().max(color.g()).max(color.b());
    Some(theme::mix(color, Color32::WHITE, (168.0 - high as f32).max(0.0) / 330.0))
}

pub fn bounds(full: Rect, count: usize, extra: f32, primary: bool) -> Rect {
    // Espacio para Director, separadores, accesos del sistema, reloj y un margen en ambos extremos.
    let tools = if primary && !platform::is_shell() { 104.0 } else { 0.0 };
    let width = 208.0 + tools + extra + PITCH * count as f32;
    Rect::from_center_size(full.center(), vec2(width.min((full.width() - 16.0).max(1.0)), (full.height() - 14.0).max(1.0)))
}

#[derive(Default)]
pub struct Light {
    x: f32,
    strength: f32,
    moving: bool,
    last: Option<Instant>,
    lamps: Vec<(f32, Color32, f32)>,
}

fn falloff(distance: f32, radius: f32) -> f32 {
    let v = (distance / radius).clamp(-1.0, 1.0);
    (1.0 - v * v).powi(2)
}

impl Light {
    pub fn begin(&mut self, ui: &Ui, rect: Rect, allow_motion: bool) {
        self.lamps.clear();
        let target = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));
        let now = Instant::now();
        let dt = self.last.replace(now).map_or(0.016, |last| now.duration_since(last).as_secs_f32().min(0.032));
        let x = target.map_or(self.x, |p| p.x);
        let strength = if target.is_some() { 1.0 } else { 0.0 };
        self.moving = allow_motion && !theme::still() && theme::motion() && platform::animations_enabled();
        if !self.moving {
            self.x = x;
            self.strength = strength;
            return;
        }
        if self.strength == 0.0 { self.x = x; }
        self.x += (x - self.x) * (1.0 - (-dt * 29.0).exp());
        self.strength += (strength - self.strength) * (1.0 - (-dt * 22.0).exp());
        if (x - self.x).abs() > 0.35 || (strength - self.strength).abs() > 0.012 {
            ui.ctx().request_repaint_after(Duration::from_millis(12));
        } else {
            self.x = x;
            self.strength = strength;
        }
    }

    /// Los rectángulos de interacción se mantienen quietos, aunque suban los iconos.
    pub fn tile(&mut self, ui: &Ui, cell: Rect, color: Color32, active: bool, pressed: bool) -> Rect {
        let p = ui.painter();
        let x = cell.center().x;
        let proximity = self.strength * falloff(x - self.x, 88.0);
        self.lamps.push((x, color, 1.0 + 1.25 * proximity + if active { 0.42 } else { 0.0 }));
        let intensity = if active { 0.19 } else { 0.08 } + proximity * 0.17;
        let lift = if !self.moving { 0.0 } else if pressed { -0.6 } else { proximity };
        let side = (43.0 + 6.0 * lift).min(cell.width() - 2.0).min(cell.height());
        let tile = Rect::from_center_size(cell.center() - vec2(0.0, 1.0 + 4.0 * lift), vec2(side, side));
        let corner = side * 0.31;
        p.rect_filled(tile.translate(vec2(0.0, 2.0 + 2.0 * lift)), corner, Color32::from_black_alpha(60));
        p.rect_filled(tile, corner, theme::alpha(color, intensity));
        p.rect_stroke(tile, corner, Stroke::new(1.0, theme::white(0.12 + 0.18 * proximity)), StrokeKind::Inside);
        let mid = tile.center().x;
        p.hline((mid - 8.0)..=(mid + 8.0), tile.top() + 0.75, Stroke::new(1.0, theme::white(intensity + 0.09)));
        tile.shrink(4.0)
    }

    /// La luz de varios iconos se mezcla en el mismo vértice. El puntero ensancha
    /// la zona de influencia y arrastra el color a su paso.
    fn stain(&self, at: Pos2, rect: Rect, tint: Color32) -> Color32 {
        let u = (at.x - rect.left()) / rect.width();
        let y = (at.y - rect.center().y) / rect.height();
        let phase = (u * 9.0 + y * 1.7).sin() * 0.5 + 0.5;
        let base = shift(tint, phase * 0.90);
        let mut total = 0.35;
        let mut rgb = [base.r(), base.g(), base.b()].map(|v| v as f32 * total);
        for &(x, color, strength) in &self.lamps {
            let weight = falloff(at.x - x + y * 22.0, 67.0 * strength.sqrt()) * strength;
            rgb[0] += weight * color.r() as f32;
            rgb[1] += weight * color.g() as f32;
            rgb[2] += weight * color.b() as f32;
            total += weight;
        }
        let [r,g,b] = rgb.map(|v| (v / total).round() as u8);
        Color32::from_rgb(r,g,b)
    }

    /// Una sola malla bajo toda la fila. Los bordes interiores se inclinan al paso
    /// del ratón; la silueta sigue siempre el contorno de la cápsula.
    pub fn mesh(&self, rect: Rect, tint: Color32) -> Shape {
        let mut mesh = Mesh::default();
        let rect = rect.shrink(1.5);
        if rect.height() <= 0.0 || rect.width() <= 0.0 { return Shape::Noop; }
        let cols = (rect.width() / 33.0).ceil().clamp(4.0, 100.0) as u32;
        let step = rect.width() / cols as f32;
        let radius = rect.height() / 2.0;
        let mut before = [(Pos2::ZERO, tint); 4];
        for col in 0..=cols {
            let mut points = before;
            for row in 0..4 {
                let id = col * 4 + row as u32;
                let at = rect.left() + col as f32 * step;
                let d = self.x - at;
                let travel = self.strength * falloff(d, 125.0);
                let bend = if self.moving { d * travel * (row as f32 - 1.5) * 0.002 } else { 0.0 };
                let shift = (hash(id) - 0.5) * 0.52 + bend;
                let dx = if col == 0 || col == cols { 0.0 } else { shift * step };
                let x = (at + dx).clamp(rect.left(), rect.right());
                let distance = (x - rect.left()).min(rect.right() - x);
                let half = (radius.powi(2) - (radius - distance).max(0.0).powi(2)).max(0.0).sqrt();
                let y = match row {
                    0 => -1.0,
                    1 => -0.32 + (hash(id + 357) - 0.5) * 0.43,
                    2 => 0.41 + (hash(id + 673) - 0.5) * 0.39,
                    _ => 1.0,
                };
                let pt = pos2(x, rect.center().y + y * half);
                let c = self.stain(pt, rect, tint);
                points[row] = (pt, theme::mix(c, Color32::WHITE, travel * 0.22));
            }
            if col > 0 {
                for row in 0..3 {
                    let mut quad = [before[row], points[row], points[row+1], before[row+1]];
                    let id = col * 3 + row as u32;
                    if hash(id) > 0.5 { quad.rotate_left(1); }
                    for (side, indices) in [[0,1,2],[0,2,3]].iter().enumerate() {
                        let strength = 0.15 + 0.30 * hash(id * 2 + side as u32 + 711);
                        let base = mesh.vertices.len() as u32;
                        for &index in indices {
                            let (point, color) = quad[index];
                            let edge = ((point.y - rect.center().y).abs() / radius).min(1.0);
                            mesh.colored_vertex(point, theme::alpha(color, strength * (0.45 + edge * 0.64)));
                        }
                        mesh.add_triangle(base, base+1, base+2);
                    }
                }
            }
            before = points;
        }
        Shape::mesh(mesh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_adds_one_slot_per_app_until_the_monitor_fills() {
        let full = Rect::from_min_size(pos2(800.0, 450.0), vec2(1024.0, 82.0));
        let few = bounds(full, 3, 0.0, false);
        assert_eq!(few.height(), 68.0);
        assert_eq!(bounds(full, 4, 0.0, false).width() - few.width(), PITCH);
        let many = bounds(full, 40, 190.0, false);
        assert_eq!(many.center(), full.center());
        assert_eq!(many.width(), full.width() - 16.0);
    }

    #[test]
    fn logo_ignores_transparency_black_shadows_and_white_backplate() {
        assert_eq!(dominant(&[0,0,0,0, 0,0,0,100]), None);
        assert_eq!(dominant(&[0,0,0,0, 0,0,0,255]), Some(Color32::WHITE));
        assert_eq!(dominant(&[0,0,0,255, 255,255,255,255]), Some(Color32::WHITE));
        let icon = [255,255,255,255, 255,255,255,255, 29,185,84,255, 0,0,0,255];
        assert_eq!(dominant(&icon), Some(Color32::from_rgb(29,185,84)));
        assert_eq!(dominant(&[0,160,0,160]), Some(Color32::GREEN));
    }

    #[test]
    fn light_spreads_to_neighbours_without_animating_at_rest() {
        let mut light = Light::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(800.0,68.0));
        let at = rect.center();
        light.lamps.push((at.x, Color32::GREEN, 1.0));
        assert!(light.stain(at,rect,Color32::BLUE).g() > 165);
        let neighbour = at + vec2(PITCH,0.0);
        let before = light.stain(neighbour, rect, Color32::BLUE);
        light.lamps[0].2 = 2.0;
        assert!(light.stain(neighbour, rect, Color32::BLUE).g() > before.g());
        assert_eq!(falloff(120.0, 88.0), 0.0);
    }
}
