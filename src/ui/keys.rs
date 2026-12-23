//! Moverse por el Director con el teclado: las flechas van a lo que se ve, en su orden.
//!
//! egui solo atiende a una flecha por dibujo y no conoce lo que ha quedado fuera de la vista. Aquí
//! se apuntan todas las teclas y se resuelven al acabar de dibujar, cuando ya se sabe qué hay.

use eframe::egui::{self, Event, Id, Key, Modifiers, Rect, Ui};

/// Algo a lo que se puede llegar con el teclado.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub id: Id,
    pub rect: Rect,
}

/// Una rejilla (o una lista, con una columna): también lo que no cabe en pantalla.
#[derive(Clone, Default)]
pub struct Grid {
    pub ids: Vec<Id>,
    pub cols: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    Move(Key),
    Enter,
    Escape,
    /// Se ha escrito algo: el teclado vuelve al buscador.
    Text,
}

pub fn is_arrow(key: Key) -> bool {
    matches!(key, Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End)
}

pub fn enter() -> Event {
    Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
}

/// Lo que se puede enfocar en la capa de `ui`, según se acaba de dibujar y en ese orden.
pub fn spots(ui: &Ui, layer: egui::LayerId) -> Vec<Spot> {
    ui.ctx().viewport(|view| {
        let layers = view.this_pass.widgets.layers();
        layers.filter(|(id, _)| **id == layer).flat_map(|(_, widgets)| widgets).filter(|w| w.enabled && w.sense.is_focusable()).map(|w| Spot { id: w.id, rect: w.rect }).collect()
    })
}

/// A dónde lleva una flecha desde `from`. `None`: no hay nada por ese lado.
pub fn step(spots: &[Spot], grids: &[Grid], from: Id, key: Key) -> Option<Id> {
    if let Some((grid, i)) = grids.iter().find_map(|g| g.ids.iter().position(|id| *id == from).map(|i| (g, i))) {
        let (n, cols) = (grid.ids.len(), grid.cols.max(1));
        let inside = match key {
            Key::ArrowRight if cols > 1 => Some(i + 1).filter(|i| *i < n),
            Key::ArrowLeft => (i % cols > 0).then(|| i - 1),
            // La última fila puede estar a medias: se va a lo último que tenga.
            Key::ArrowDown => (i / cols < (n - 1) / cols).then(|| (i + cols).min(n - 1)),
            Key::ArrowUp => i.checked_sub(cols),
            Key::Home => Some(0),
            Key::End => Some(n - 1),
            _ => None,
        };
        if let Some(i) = inside {
            return Some(grid.ids[i]);
        }
    }
    let at = spots.iter().find(|s| s.id == from)?.rect;
    // Cuánto hay que avanzar hasta él, y cuánto queda a un lado. Lo que se solapa no está «más allá».
    let gap = |a: egui::Rangef, b: egui::Rangef| (b.min - a.max).max(a.min - b.max).max(0.0);
    let distance = |r: Rect| {
        let (ahead, aside) = match key {
            Key::ArrowDown => (r.top() - at.bottom(), gap(at.x_range(), r.x_range())),
            Key::ArrowUp => (at.top() - r.bottom(), gap(at.x_range(), r.x_range())),
            Key::ArrowRight => (r.left() - at.right(), gap(at.y_range(), r.y_range())),
            Key::ArrowLeft => (at.left() - r.right(), gap(at.y_range(), r.y_range())),
            _ => return None,
        };
        // Los bordes de dos piezas pegadas pueden pisarse un poco.
        (ahead > -6.0).then_some((ahead.max(0.0), aside))
    };
    let next = |straight: bool| {
        let near = spots.iter().filter(|s| s.id != from).filter_map(|s| distance(s.rect).map(|d| (s, d)));
        near.filter(|(_, (_, aside))| (*aside == 0.0) == straight)
            .min_by(|(a, x), (b, y)| {
                let along = |r: Rect| if matches!(key, Key::ArrowUp | Key::ArrowDown) { (r.center().x - at.center().x).abs() } else { (r.center().y - at.center().y).abs() };
                (x.0 + 2.0 * x.1).total_cmp(&(y.0 + 2.0 * y.1)).then(along(a.rect).total_cmp(&along(b.rect)))
            })
            .map(|(s, _)| s.id)
    };
    // Primero, lo que queda justo en esa dirección.
    next(true).or_else(|| next(false))
}

/// Dentro de una lista con desplazamiento: lo que recibe el foco se trae a la vista.
pub fn follow(ui: &mut Ui) {
    let Some(focused) = ui.memory(|m| m.focused()) else { return };
    let seen = ui.scope_id().with("foco-visto");
    if ui.data(|d| d.get_temp::<Id>(seen)) == Some(focused) {
        return;
    }
    ui.data_mut(|d| d.insert_temp(seen, focused));
    if let Some(resp) = ui.ctx().read_response(focused).filter(|r| r.layer_id == ui.layer_id() && ui.min_rect().contains(r.rect.center())) {
        reveal(ui, resp.rect);
    }
}

pub fn reveal(ui: &mut Ui, rect: Rect) {
    let how = if crate::theme::motion() { ui.style().scroll_animation } else { egui::style::ScrollAnimation::none() };
    ui.scroll_to_rect_animation(rect.expand(14.0), None, how);
}

/// Nombre y papel para los lectores de pantalla.
pub fn named(resp: &egui::Response, role: egui::accesskit::Role, name: impl ToString) {
    resp.widget_info(|| egui::WidgetInfo::labeled(role, resp.enabled(), name.to_string()));
}

/// ¿Se está manteniendo pulsado, con el ratón o con Intro o Espacio? `going`: ya se estaba. La
/// tecla tiene que empezar aquí: si venía apretada de antes, no cuenta.
fn held(ui: &Ui, resp: &egui::Response, going: bool) -> bool {
    let fresh = |e: &Event| matches!(e, Event::Key { key: Key::Enter | Key::Space, pressed: true, repeat: false, .. });
    resp.is_pointer_button_down_on() || (resp.has_focus() && ui.input(|i| (i.key_down(Key::Enter) || i.key_down(Key::Space)) && (going || i.events.iter().any(fresh))))
}

/// Lo que solo actúa tras mantenerlo pulsado `secs`: cuánto lleva, de 0 a 1, y si acaba de
/// cumplirse, una sola vez aunque se siga pulsando.
pub fn hold(ui: &Ui, resp: &egui::Response, secs: f32) -> (f32, bool) {
    #[derive(Clone, Copy)]
    struct Held {
        since: f64,
        pass: u64,
        fired: bool,
    }
    let id = resp.id.with("pulsado");
    // Del reloj y no sumando fotogramas: en un equipo lento hay pocos, y tardaría de más.
    let (now, pass) = (ui.input(|i| i.time), ui.ctx().cumulative_pass_nr());
    // Lo de antes solo vale si no se ha dejado de dibujar entretanto.
    let before = ui.data(|d| d.get_temp::<Held>(id)).filter(|h| pass <= h.pass + 1);
    if !held(ui, resp, before.is_some()) {
        ui.data_mut(|d| d.remove::<Held>(id));
        return (0.0, false);
    }
    let now_held = before.unwrap_or(Held { since: now, pass, fired: false });
    let progress = if now_held.fired { 0.0 } else { ((now - now_held.since) as f32 / secs).clamp(0.0, 1.0) };
    let done = progress >= 1.0;
    ui.data_mut(|d| d.insert_temp(id, Held { pass, fired: now_held.fired || done, ..now_held }));
    ui.ctx().request_repaint();
    (progress, done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    fn spot(name: &str, x: f32, y: f32, w: f32, h: f32) -> Spot {
        Spot { id: Id::unique(name), rect: Rect::from_min_size(pos2(x, y), vec2(w, h)) }
    }

    fn walk(spots: &[Spot], grids: &[Grid], from: &str, keys: &[Key]) -> Id {
        keys.iter().fold(Id::unique(from), |at, key| step(spots, grids, at, *key).unwrap_or(at))
    }

    #[test]
    fn arrows_go_to_what_is_seen() {
        use Key::*;
        // Una lista a la izquierda y dos filas de teselas a su derecha.
        let spots = [
            spot("lista 1", 0.0, 0.0, 200.0, 36.0),
            spot("lista 2", 0.0, 38.0, 200.0, 36.0),
            spot("a", 220.0, 0.0, 100.0, 100.0),
            spot("b", 330.0, 0.0, 100.0, 100.0),
            spot("c", 220.0, 110.0, 100.0, 100.0),
            spot("pie", 220.0, 400.0, 500.0, 30.0),
        ];
        for (from, keys, to) in [
            ("a", &[ArrowRight][..], "b"),
            ("b", &[ArrowDown], "pie"),
            ("a", &[ArrowDown, ArrowDown], "pie"),
            ("pie", &[ArrowUp, ArrowUp], "a"),
            ("a", &[ArrowLeft], "lista 2"),
            ("lista 1", &[ArrowDown, ArrowRight], "a"),
            ("c", &[ArrowLeft], "lista 2"),
            ("lista 1", &[ArrowUp], "lista 1"),
        ] {
            assert_eq!(walk(&spots, &[], from, keys), Id::unique(to), "{from} {keys:?}");
        }
    }

    #[test]
    fn a_grid_is_walked_even_where_it_is_not_seen() {
        use Key::*;
        // Siete en tres columnas; solo se ven las dos primeras filas y algo a la izquierda.
        let ids: Vec<Id> = (0..7).map(Id::unique).collect();
        let grid = Grid { ids: ids.clone(), cols: 3 };
        let mut spots: Vec<Spot> = (0..6).map(|i| Spot { id: ids[i], rect: Rect::from_min_size(pos2(100.0 + (i % 3) as f32 * 50.0, (i / 3) as f32 * 50.0), vec2(40.0, 40.0)) }).collect();
        spots.push(spot("lista", 0.0, 0.0, 80.0, 200.0));
        let grids = [grid];
        let go = |from: usize, keys: &[Key]| keys.iter().fold(ids[from], |at, key| step(&spots, &grids, at, *key).unwrap_or(at));
        assert_eq!(go(0, &[ArrowDown, ArrowDown]), ids[6]);
        assert_eq!(go(5, &[ArrowDown]), ids[6], "la última fila, a medias");
        assert_eq!(go(2, &[ArrowRight]), ids[3], "sigue en la fila de abajo");
        assert_eq!(go(6, &[ArrowUp, ArrowUp, ArrowUp]), ids[0]);
        assert_eq!(go(3, &[ArrowLeft]), Id::unique("lista"));
        assert_eq!(go(1, &[End, ArrowRight, Home]), ids[0]);
    }
}
