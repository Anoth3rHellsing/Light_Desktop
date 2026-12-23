//! El fondo de verdad, dibujado una sola vez en una imagen pequeña: así las miniaturas de Ajustes
//! no cuestan nada mientras se miran, por muchos que sean y por complicado que sea cada uno.

use super::wallpaper::{self, Facts, Scene};
use crate::config::{UiStyle, WallpaperStyle};
use crate::theme;
use eframe::egui::epaint::{ClippedPrimitive, Primitive, TessellationOptions, Tessellator, Vertex};
use eframe::egui::{pos2, vec2, Color32, ColorImage, Context, Id, LayerId, Order, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::Duration;

/// Las ya hechas, mientras no cambie nada de lo que se ve en ellas.
#[derive(Clone, Default)]
struct Album {
    look: Option<(Color32, UiStyle, [usize; 2])>,
    done: Vec<(WallpaperStyle, TextureHandle)>,
    /// La última pasada en la que se dibujó una: de una en una, para que Ajustes no se atasque al abrirse.
    pass: Option<u64>,
    photo: Photo,
}

/// La imagen del usuario, que se lee del disco en otro hilo.
#[derive(Clone, Default)]
struct Photo {
    path: String,
    /// `None` mientras se lee; dentro, lo que haya salido.
    read: Arc<Mutex<Option<Option<ColorImage>>>>,
}

fn album() -> Id {
    Id::unique("miniaturas de los fondos")
}

/// La miniatura de un fondo, o `None` si todavía no le ha tocado el turno.
pub fn get(ctx: &Context, style: WallpaperStyle, accent: Color32, size: Vec2, photo: &str) -> Option<TextureHandle> {
    let pixels = [size.x, size.y].map(|v| (v * ctx.pixels_per_point()).round().max(1.0) as usize);
    let look = Some((accent, theme::style(), pixels));
    let mut book = ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Album>(album())));
    if book.look != look {
        book.look = look;
        // La foto no cambia con el estilo.
        book.done.retain(|(s, _)| *s == WallpaperStyle::Image);
    }
    let photo = photo.trim().trim_matches('"');
    if style == WallpaperStyle::Image && book.photo.path != photo {
        book.photo = Photo { path: photo.to_string(), ..Default::default() };
        book.done.retain(|(s, _)| *s != WallpaperStyle::Image);
        let (path, read) = (photo.to_string(), book.photo.read.clone());
        std::thread::spawn(move || {
            let image = std::fs::read(path).ok().and_then(|bytes| image::load_from_memory(&bytes).ok());
            let small = image.map(|i| i.resize_to_fill(480, 270, image::imageops::FilterType::Triangle).to_rgb8());
            let small = small.map(|i| ColorImage::from_rgb([480, 270], i.as_raw()));
            *read.lock() = Some(small);
        });
    }
    let mut texture = book.done.iter().find(|(s, _)| *s == style).map(|(_, t)| t.clone());
    let pass = ctx.cumulative_pass_nr();
    if texture.is_none() && book.pass != Some(pass) {
        let picture = if style != WallpaperStyle::Image {
            // Como en una pantalla pequeña: los puntos y las líneas finas aún se reconocen.
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(720.0, 720.0 * size.y / size.x));
            // Retícula tiene ratos casi a oscuras: se elige uno encendido.
            let (time, energy) = if style == WallpaperStyle::Grid { (5.3, 1.0) } else { (8.0, 0.45) };
            Some(render(ctx, &Scene { style, accent, time, energy, dim: 0.0, image: None, facts: Facts::SAMPLE }, screen, pixels))
        } else if photo.is_empty() {
            None
        } else {
            let mut read = book.photo.read.lock();
            if read.is_none() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            read.as_mut().and_then(|r| r.take())
        };
        if let Some(picture) = picture {
            book.pass = Some(pass);
            let new = ctx.load_texture(format!("miniatura-{}", style.id()), picture, TextureOptions::LINEAR);
            book.done.push((style, new.clone()));
            texture = Some(new);
        }
    }
    if texture.is_none() && style != WallpaperStyle::Image {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(album(), book));
    texture
}

/// Fuera de Ajustes no hacen falta: que no ocupen memoria de vídeo.
pub fn forget(ctx: &Context) {
    ctx.data_mut(|d| d.remove_temp::<Album>(album()));
}

/// Una montaña y un sol: para cuando no hay imagen elegida, o no se puede leer.
pub fn no_photo(p: &Painter, rect: Rect) {
    p.rect_filled(rect, 0.0, theme::bg1());
    let at = |x: f32, y: f32| pos2(rect.left() + rect.width() * x, rect.top() + rect.height() * y);
    let color = theme::alpha(theme::text_faint(), 0.55);
    p.circle_filled(at(0.66, 0.32), rect.height() * 0.075, color);
    for (a, b, c) in [(0.26, 0.44, 0.62), (0.52, 0.64, 0.76)] {
        let tip = if a < 0.4 { 0.36 } else { 0.52 };
        p.add(eframe::egui::Shape::convex_polygon(vec![at(a, 0.74), at(b, tip), at(c, 0.74)], color, eframe::egui::Stroke::NONE));
    }
}

/// Dibuja la escena en una imagen de `size` píxeles, como si la pantalla midiera `screen`.
pub fn render(ctx: &Context, scene: &Scene, screen: Rect, size: [usize; 2]) -> ColorImage {
    // El doble de grande y luego a la mitad: los bordes salen suaves.
    let big = [size[0] * 2, size[1] * 2];
    let mut pixels = vec![[0.0f32; 3]; big[0] * big[1]];
    for part in shapes(ctx, scene, screen) {
        let ClippedPrimitive { clip_rect, primitive: Primitive::Mesh(mesh) } = part else { continue };
        for t in mesh.triangles() {
            fill(&mut pixels, big, screen, clip_rect, t.map(|i| mesh.vertices[i as usize]));
        }
    }
    let mut out = Vec::with_capacity(size[0] * size[1]);
    for y in 0..size[1] {
        for x in 0..size[0] {
            let at = |dx: usize, dy: usize| pixels[(y * 2 + dy) * big[0] + x * 2 + dx];
            let sum = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)].iter().fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]);
            out.push(Color32::from_rgb((sum[0] / 4.0).round() as u8, (sum[1] / 4.0).round() as u8, (sum[2] / 4.0).round() as u8));
        }
    }
    ColorImage::new(size, out)
}

/// Lo que se mandaría a la gráfica. Se pinta en una capa aparte y se saca de ella enseguida.
pub fn shapes(ctx: &Context, scene: &Scene, screen: Rect) -> Vec<ClippedPrimitive> {
    let layer = LayerId::new(Order::Background, Id::unique("miniatura de un fondo"));
    wallpaper::paint(&Painter::new(ctx.clone(), layer, screen), screen, scene);
    let list = ctx.graphics_mut(|g| std::mem::take(g.entry(layer)));
    Tessellator::new(1.0, TessellationOptions::default(), [1, 1], Vec::new()).tessellate_shapes(list.all_entries().cloned().collect())
}

/// Un triángulo con un color por esquina, mezclado con lo que ya hubiera.
fn fill(pixels: &mut [[f32; 3]], size: [usize; 2], screen: Rect, clip: Rect, corners: [Vertex; 3]) {
    let (sx, sy) = (size[0] as f32 / screen.width(), size[1] as f32 / screen.height());
    let p = corners.map(|v| [(v.pos.x - screen.left()) * sx, (v.pos.y - screen.top()) * sy]);
    let edge = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let area = edge(p[0], p[1], p[2]);
    if !area.is_finite() || area.abs() < 1e-6 {
        return;
    }
    let range = |axis: usize, from: f32, to: f32, max: usize| {
        let (lo, hi) = (p.iter().map(|q| q[axis]).fold(f32::MAX, f32::min).max(from), p.iter().map(|q| q[axis]).fold(f32::MIN, f32::max).min(to));
        ((lo - 0.5).ceil().max(0.0) as usize)..((hi - 0.5).floor().max(-1.0) + 1.0).min(max as f32) as usize
    };
    let columns = range(0, (clip.left() - screen.left()) * sx, (clip.right() - screen.left()) * sx, size[0]);
    let colors = corners.map(|v| v.color.to_array().map(|c| c as f32));
    // Un píxel justo en la arista entre dos triángulos es de uno solo.
    let owns = [(1, 2), (2, 0), (0, 1)].map(|(a, b): (usize, usize)| {
        let (dx, dy) = ((p[b][0] - p[a][0]) * area.signum(), (p[b][1] - p[a][1]) * area.signum());
        dy < 0.0 || (dy == 0.0 && dx > 0.0)
    });
    for y in range(1, (clip.top() - screen.top()) * sy, (clip.bottom() - screen.top()) * sy, size[1]) {
        for x in columns.clone() {
            let at = [x as f32 + 0.5, y as f32 + 0.5];
            let w = [edge(p[1], p[2], at) / area, edge(p[2], p[0], at) / area, edge(p[0], p[1], at) / area];
            if (0..3).any(|i| w[i] < 0.0 || (w[i] == 0.0 && !owns[i])) {
                continue;
            }
            let c: [f32; 4] = std::array::from_fn(|i| colors[0][i] * w[0] + colors[1][i] * w[1] + colors[2][i] * w[2]);
            let under = &mut pixels[y * size[0] + x];
            let keep = 1.0 - c[3] / 255.0;
            *under = std::array::from_fn(|i| (c[i] + under[i] * keep).min(255.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_thumbnail_is_drawn_once_and_one_per_frame() {
        let ctx = Context::default();
        let accent = theme::accent(crate::config::Accent::Lumen);
        let frame = |accent: Color32| {
            let mut seen = Vec::new();
            let mut out = ctx.run_ui(Default::default(), |_| seen = WallpaperStyle::ALL.map(|s| get(&ctx, s, accent, vec2(164.0, 92.0), "").map(|t| t.id())).to_vec());
            out.textures_delta.clear();
            seen
        };
        let drawn = |seen: &[Option<eframe::egui::TextureId>]| seen.iter().flatten().count();
        assert_eq!(drawn(&frame(accent)), 1);
        // «Imagen» sin imagen elegida no tiene qué enseñar: el dibujito lo pone quien la pide.
        let all = WallpaperStyle::ALL.len() - 1;
        for i in 2..=all {
            assert_eq!(drawn(&frame(accent)), i);
        }
        let ready = frame(accent);
        assert_eq!(ready, frame(accent), "ya hechas, no se vuelven a dibujar");
        assert_eq!(drawn(&frame(Color32::RED)), 1, "con otro acento, sí");
    }

    #[test]
    fn a_picture_is_what_would_be_on_screen() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(720.0, 405.0));
        for style in WallpaperStyle::ALL {
            let scene = Scene { style, accent: Color32::from_rgb(110, 231, 208), time: 8.0, energy: 0.4, dim: 0.0, image: None, facts: Facts::SAMPLE };
            let image = render(&Context::default(), &scene, screen, [160, 90]);
            let light: Vec<u32> = image.pixels().iter().map(|c| c.r() as u32 + c.g() as u32 + c.b() as u32).collect();
            // Ni un hueco sin pintar, ni una imagen lisa.
            assert!(light.iter().all(|l| *l > 0), "{style:?}");
            assert!(light.iter().max().unwrap() - light.iter().min().unwrap() > 20, "{style:?}");
        }
    }
}
