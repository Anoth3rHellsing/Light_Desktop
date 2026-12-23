//! Accesibilidad del Director: el tamaño de texto de Windows y los lectores de pantalla.
//!
//! eframe solo sabe hacerlo con la ventana principal, que aquí es la barra. Este complemento de egui
//! se pone entre Windows y el dibujo del Director, y con las demás ventanas no hace nada.

use crate::platform;
use eframe::egui::accesskit::{Node, NodeId, Role, TreeUpdate};
use eframe::egui::{self, Event, RawInput, Rect};
use std::sync::atomic::{AtomicU32, Ordering};

/// Cuánto se amplía el Director, en tanto por ciento.
static SCALE: AtomicU32 = AtomicU32::new(100);

/// Vuelve a mirar el tamaño de texto de Windows. Se llama al abrir el Director.
pub fn refresh() {
    SCALE.store(platform::text_scale().clamp(100, 225), Ordering::Relaxed);
}

/// Se amplía entero, no solo las letras: así nada se corta ni se pisa. Hasta donde quepa.
fn scale_for(percent: u32, screen: egui::Vec2) -> f32 {
    let room = (screen.x / 1000.0).min(screen.y / 600.0).max(1.0);
    (percent as f32 / 100.0).clamp(1.0, room)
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
        if !self.director {
            return;
        }
        if reading {
            input.events.extend(platform::reader_requests().into_iter().map(Event::AccessKitActionRequest));
        }
        self.scale = input.screen_rect.map_or(1.0, |screen| scale_for(SCALE.load(Ordering::Relaxed), screen.size()));
        if self.scale > 1.0 {
            enlarge(input, self.scale);
        }
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        if !self.director {
            return;
        }
        if let Some(ime) = &mut output.platform_output.ime {
            // Windows coloca ahí la ventana de escritura (acentos, emojis, chino…).
            ime.rect = ime.rect * self.scale;
            ime.cursor_rect = ime.cursor_rect * self.scale;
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
    }
    input.screen_rect = input.screen_rect.map(|r| Rect::from_min_max(r.min / scale, r.max / scale));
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
    use eframe::egui::{pos2, vec2};

    #[test]
    fn the_text_size_grows_only_as_far_as_it_fits() {
        assert_eq!(scale_for(100, vec2(1920.0, 1080.0)), 1.0);
        assert_eq!(scale_for(150, vec2(1920.0, 1080.0)), 1.5);
        assert!((scale_for(225, vec2(1366.0, 768.0)) - 1.28).abs() < 0.01);
        assert_eq!(scale_for(200, vec2(800.0, 600.0)), 1.0, "nunca menos que ahora");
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
