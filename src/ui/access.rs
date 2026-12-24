//! Accesibilidad: el tamaño de texto de Windows, en todas las ventanas, y los lectores de pantalla, en
//! el Director.
//!
//! eframe solo sabe hacerlo con la ventana principal, que aquí es la barra. Este complemento de egui
//! se pone entre Windows y el dibujo de cada ventana. Cada una se amplía entera, no solo sus letras:
//! así nada se corta ni se pisa. Por dentro no se entera: tiene menos puntos de pantalla, y más grandes.

use crate::platform::{self, Monitor};
use eframe::egui::accesskit::{Node, NodeId, Role, TreeUpdate};
use eframe::egui::{self, vec2, Event, RawInput, Rect, Vec2, ViewportId};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

/// El tamaño de texto de Windows, en tanto por ciento.
static SCALE: AtomicU32 = AtomicU32::new(100);
/// Cuánto se amplía cada ventana. Las que no están, nada.
static ZOOMS: Mutex<Vec<(ViewportId, f32)>> = Mutex::new(Vec::new());

/// Los puntos de pantalla que necesita cada cosa: se amplía hasta que solo quede eso.
pub const SCREEN: Vec2 = vec2(1000.0, 600.0);
pub const POPUP: Vec2 = vec2(853.0, 480.0);
const BAR: Vec2 = vec2(900.0, 480.0);
/// La barra está siempre a la vista y le quita sitio a todo lo demás: crece hasta la mitad más.
const BAR_MOST: f32 = 1.5;

/// Vuelve a mirar el tamaño de texto de Windows y dice si ha cambiado. Se llama al arrancar, cuando
/// Windows avisa y, por si acaso, al abrir el Director.
pub fn refresh() -> bool {
    let now = platform::text_scale().clamp(100, 225);
    SCALE.swap(now, Ordering::Relaxed) != now
}

pub fn text_scale() -> u32 {
    SCALE.load(Ordering::Relaxed)
}

fn scale_for(percent: u32, screen: Vec2, needs: Vec2) -> f32 {
    let room = (screen / needs).min_elem().max(1.0);
    (percent as f32 / 100.0).clamp(1.0, room)
}

/// Cuánto se amplía en ese monitor algo que necesita `needs` puntos para verse entero.
pub fn zoom(monitor: &Monitor, needs: Vec2) -> f32 {
    scale_for(text_scale(), monitor.logical_size().into(), needs)
}

pub fn bar_zoom(monitor: &Monitor) -> f32 {
    zoom(monitor, BAR).min(BAR_MOST)
}

/// Un monitor visto desde una ventana ampliada: sus medidas van en los puntos de esa ventana.
pub struct Zoomed {
    pub monitor: Monitor,
    pub zoom: f32,
    /// Por esto se pasa de puntos de la barra a puntos de la ventana.
    pub from_bar: f32,
}

pub fn zoomed(monitor: &Monitor, zoom: f32) -> Zoomed {
    Zoomed { monitor: Monitor { scale: monitor.scale * zoom, ..monitor.clone() }, zoom, from_bar: bar_zoom(monitor) / zoom }
}

/// Ampliado todo lo que deje algo que necesita `needs` puntos.
pub fn fit(monitor: &Monitor, needs: Vec2) -> Zoomed {
    zoomed(monitor, zoom(monitor, needs))
}

/// Lo que se amplía una ventana desde su próximo dibujo.
pub fn set_zoom(ctx: &egui::Context, id: ViewportId, zoom: f32) {
    if zoom != zoom_of(id) {
        let mut zooms = ZOOMS.lock();
        zooms.retain(|(other, _)| *other != id);
        zooms.push((id, zoom));
        drop(zooms);
        ctx.request_repaint_of(id);
    }
}

pub fn zoom_of(id: ViewportId) -> f32 {
    ZOOMS.lock().iter().find(|(other, _)| *other == id).map_or(1.0, |(_, zoom)| *zoom)
}

#[derive(Default)]
pub struct Access {
    /// De quién es el dibujo en curso.
    director: bool,
    scale: f32,
    reading: bool,
}

impl egui::Plugin for Access {
    fn debug_name(&self) -> &'static str {
        "accesibilidad"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut RawInput) {
        self.director = input.viewport_id == crate::state::launcher_viewport();
        // Describir la ventana cuesta en cada dibujo: solo si alguien escucha.
        let reading = self.director && platform::reader_active();
        if reading != self.reading {
            self.reading = reading;
            if reading { ctx.enable_accesskit() } else { ctx.disable_accesskit() }
        }
        if reading {
            input.events.extend(platform::reader_requests().into_iter().map(Event::AccessKitActionRequest));
        }
        self.scale = zoom_of(input.viewport_id);
        if self.scale > 1.0 {
            enlarge(input, self.scale);
        }
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        if let Some(ime) = &mut output.platform_output.ime {
            // Windows coloca ahí la ventana de escritura (acentos, emojis, chino…).
            ime.rect = ime.rect * self.scale;
            ime.cursor_rect = ime.cursor_rect * self.scale;
        }
        if !self.director {
            return;
        }
        if let Some(mut update) = output.platform_output.accesskit_update.take() {
            read_aloud(&mut update, &output.shapes);
            platform::reader_update(sound(update));
        }
    }
}

/// egui dibuja en puntos: más píxeles por punto y menos puntos de pantalla.
fn enlarge(input: &mut RawInput, scale: f32) {
    let id = input.viewport_id;
    if let Some(view) = input.viewports.get_mut(&id) {
        view.native_pixels_per_point = Some(view.native_pixels_per_point.unwrap_or(1.0) * scale);
        // De ahí salen los sitios en pantalla de los botones y de los iconos de la bandeja.
        for rect in [&mut view.inner_rect, &mut view.outer_rect].into_iter().flatten() {
            *rect = *rect / scale;
        }
    }
    input.screen_rect = input.screen_rect.map(|r| r / scale);
    for event in &mut input.events {
        match event {
            Event::PointerMoved(pos) | Event::PointerButton { pos, .. } | Event::Touch { pos, .. } => *pos = *pos / scale,
            Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } => *delta /= scale,
            _ => {}
        }
    }
}

/// Los textos que se pintan a mano no son controles, y egui no los cuenta. Los que caen dentro de
/// algo que se puede pulsar amplían su descripción; los demás se añaden como texto que se lee.
fn read_aloud(update: &mut TreeUpdate, shapes: &[egui::epaint::ClippedShape]) {
    let mut painted = Vec::new();
    for shape in shapes {
        painted_texts(&shape.shape, shape.clip_rect, &mut painted);
    }
    let speaks = |role: Role| !matches!(role, Role::Window | Role::GenericContainer | Role::ScrollView | Role::ScrollBar | Role::Unknown | Role::TextRun);
    let named: Vec<(usize, Rect)> = update.nodes.iter().enumerate().filter(|(_, (_, node))| speaks(node.role())).filter_map(|(i, (_, node))| node.bounds().map(|b| (i, Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32))))).collect();
    let mut taken: std::collections::HashSet<NodeId> = update.nodes.iter().map(|(id, _)| *id).collect();
    let mut loose = Vec::new();
    for (text, rect) in painted {
        if let Some((i, _)) = named.iter().filter(|(_, r)| r.contains(rect.center())).min_by(|(_, a), (_, b)| a.area().total_cmp(&b.area())) {
            let node = &mut update.nodes[*i].1;
            let known = |said: Option<&str>| said.is_some_and(|said| said.to_lowercase().contains(&text.to_lowercase()));
            // Las iniciales de un icono y los números que ya van en el nombre no dicen nada.
            if node.role() != Role::Label && node.role() != Role::TextInput && text.chars().count() > 2 && !known(node.label()) && !known(node.description()) {
                let more = node.description().map_or(text.clone(), |said| format!("{said}. {text}"));
                node.set_description(more);
            }
            continue;
        }
        // Por su sitio, para que un número que cambia sea el mismo texto y no uno nuevo.
        let id = NodeId(egui::Id::unique(("texto", rect.min.x.round() as i32, rect.min.y.round() as i32)).value());
        if taken.insert(id) {
            let mut node = Node::new(Role::Label);
            node.set_value(text);
            node.set_bounds(egui::accesskit::Rect { x0: rect.min.x.into(), y0: rect.min.y.into(), x1: rect.max.x.into(), y1: rect.max.y.into() });
            loose.push((id, node));
        }
    }
    let Some(root) = update.tree.as_ref().map(|t| t.root) else { return };
    if let Some((_, node)) = update.nodes.iter_mut().find(|(id, _)| *id == root) {
        for (id, _) in &loose {
            node.push_child(*id);
        }
        update.nodes.extend(loose);
    }
}

fn painted_texts(shape: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
    match shape {
        egui::Shape::Vec(all) => all.iter().for_each(|s| painted_texts(s, clip, out)),
        egui::Shape::Text(t) => {
            let rect = t.galley.rect.translate(t.pos.to_vec2());
            let text = t.galley.text().trim();
            if !text.is_empty() && clip.contains(rect.center()) && t.opacity_factor > 0.05 {
                out.push((text.to_string(), rect));
            }
        }
        _ => {}
    }
}

/// El foco puede ir a algo que no se dibuja hasta el siguiente: quien lee no admite un foco sin nodo.
fn sound(mut update: TreeUpdate) -> TreeUpdate {
    if !update.nodes.iter().any(|(id, _)| *id == update.focus) {
        if let Some(tree) = &update.tree {
            update.focus = tree.root;
        }
    }
    update
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn the_text_size_grows_only_as_far_as_it_fits() {
        assert_eq!(scale_for(100, vec2(1920.0, 1080.0), SCREEN), 1.0);
        assert_eq!(scale_for(150, vec2(1920.0, 1080.0), SCREEN), 1.5);
        assert!((scale_for(225, vec2(1366.0, 768.0), SCREEN) - 1.28).abs() < 0.01);
        assert_eq!(scale_for(200, vec2(800.0, 600.0), SCREEN), 1.0, "nunca menos que ahora");
        assert_eq!(scale_for(225, vec2(1920.0, 1080.0), POPUP), 2.25, "un menú cabe entero");
    }

    #[test]
    fn at_the_usual_size_nothing_changes() {
        let monitor = Monitor { x: 1920, y: 100, scale: 1.25, ..Monitor::fallback() };
        let same = zoomed(&monitor, scale_for(100, monitor.logical_size().into(), POPUP));
        assert_eq!((same.monitor, same.zoom, same.from_bar), (monitor, 1.0, 1.0));
        assert_eq!(zoom_of(ViewportId::ROOT), 1.0);
    }

    #[test]
    fn painted_text_is_read_and_details_join_their_button() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut output = ctx.run_ui(RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))), ..Default::default() }, |ui| {
            let row = Rect::from_min_size(pos2(10.0, 10.0), vec2(300.0, 40.0));
            let resp = ui.interact(row, ui.scope_id().with("fila"), egui::Sense::click());
            crate::ui::keys::named(&resp, Role::Button, "Temporales");
            for (y, text) in [(20.0, "Temporales"), (40.0, "6.0 GB"), (200.0, "Memoria")] {
                ui.painter().text(pos2(20.0, y), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(12.0), egui::Color32::WHITE);
            }
        });
        let mut update = output.platform_output.accesskit_update.take().unwrap();
        output.textures_delta.clear();
        read_aloud(&mut update, &output.shapes);
        let find = |role: Role| update.nodes.iter().filter(|(_, n)| n.role() == role).map(|(_, n)| n).collect::<Vec<_>>();
        assert_eq!(find(Role::Button)[0].description(), Some("6.0 GB"));
        assert_eq!(find(Role::Label).iter().map(|n| n.value()).collect::<Vec<_>>(), [Some("Memoria")]);
    }

    #[test]
    fn the_pointer_lands_where_it_is_seen() {
        let mut input = RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1500.0, 900.0))), events: vec![Event::PointerMoved(pos2(300.0, 150.0))], ..Default::default() };
        enlarge(&mut input, 1.5);
        assert_eq!(input.screen_rect.unwrap().size(), vec2(1000.0, 600.0));
        assert_eq!(input.events, [Event::PointerMoved(pos2(200.0, 100.0))]);
    }
}
