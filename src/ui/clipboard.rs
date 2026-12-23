//! La ventana de Win+V: lo último que se ha copiado, junto a donde se está escribiendo. Se elige con
//! las flechas o con el ratón y se pega en la ventana de antes.

use super::components::{self, Icon};
use crate::clipboard::{excerpt, Clip, Content, Open};
use crate::platform::{self, Monitor, PanelFocus};
use crate::state::{clipboard_viewport, Shared};
use crate::theme;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Key, Rect, Role, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2, WidgetInfo};
use std::sync::Arc;
use std::time::{Duration, Instant};

const WIDTH: f32 = 372.0;
const PAD: f32 = 10.0;
const HEADER: f32 = 42.0;
const FOOTER: f32 = 28.0;
const LINE: f32 = 18.0;
/// Renglones que se enseñan de cada texto.
const LINES: usize = 3;
const PICTURE: f32 = 88.0;
const GAP: f32 = 4.0;
/// Lo más que mide la lista; el resto, con la rueda.
const LIST: f32 = 400.0;
/// Alto sin nada que elegir: apagado o vacío.
const ALONE: f32 = 132.0;
/// Hueco con lo que se está escribiendo.
const MARGIN: f32 = 8.0;
/// Cuánto tiene que estar otra ventana delante para cerrarse.
const AWAY: Duration = Duration::from_millis(250);

impl Shared {
    pub fn toggle_clipboard(&self) {
        if self.clipboard.open.lock().is_some() {
            return self.close_clipboard("segunda pulsación", true);
        }
        let anchor = platform::typing_at();
        let monitor = {
            let shell = self.shell.read();
            let inside = |m: &Monitor| (m.x..m.x + m.width).contains(&anchor[0]) && (m.y..m.y + m.height).contains(&anchor[1]);
            shell.monitors.iter().position(inside).unwrap_or(0)
        };
        *self.clipboard.open.lock() = Some(Open { at: Instant::now(), monitor, anchor, before: platform::front_id() });
        self.repaint_clipboard();
    }

    /// `back`: el teclado vuelve a la ventana de antes. Si se ha pulsado en otra, es de esa.
    pub fn close_clipboard(&self, why: &'static str, back: bool) {
        let open = self.clipboard.open.lock().take();
        if let Some(open) = open {
            platform::hide_popup(platform::CLIPBOARD_TITLE, if back { open.before } else { 0 });
            *self.clipboard.closed.lock() = Some(why);
            self.repaint_bar();
            self.repaint_of(clipboard_viewport());
        }
    }

    /// Lo copiado ha cambiado. Con la ventana cerrada no hay nada que pintar.
    pub fn repaint_clipboard(&self) {
        if self.clipboard.open.lock().is_some() {
            // La barra es quien crea la ventana y le da el tamaño.
            self.repaint_bar();
            self.repaint_of(clipboard_viewport());
        }
    }

    /// Lo pone en el portapapeles y lo pega en la ventana de antes.
    fn paste_clip(&self, clip: Clip) {
        let Some(before) = self.clipboard.open.lock().as_ref().map(|open| open.before) else { return };
        self.close_clipboard("elegido", true);
        let _ = std::thread::Builder::new().name("ld-paste".into()).spawn(move || {
            // Si sigue en el portapapeles no se toca: conserva la letra y los colores del original.
            if platform::clipboard_is(clip.seq) || platform::clipboard_put(&clip.content).is_some() {
                platform::paste_into(before);
            }
        });
    }

    /// Para `/api/state`: solo cuentas.
    pub fn clipboard_json(&self) -> serde_json::Value {
        let mut json = self.clipboard.history.lock().to_json();
        json["open"] = self.clipboard.open.lock().is_some().into();
        json["closed"] = (*self.clipboard.closed.lock()).into();
        json
    }
}

/// Lo que se ve de un elemento.
struct Row {
    clip: Clip,
    text: String,
    height: f32,
    picture: Option<TextureHandle>,
}

fn row_height(content: &Content, text: &str) -> f32 {
    match content {
        Content::Text(_) => 16.0 + LINE * text.lines().count().max(1) as f32,
        Content::Image(_) => 16.0 + PICTURE + LINE,
    }
}

/// Lo que ocupa la lista entera.
fn list_height(shared: &Shared) -> Option<f32> {
    let history = shared.clipboard.history.lock();
    let rows = history.items();
    (!rows.is_empty()).then(|| {
        let sum: f32 = rows.iter().map(|clip| if let Content::Text(text) = &*clip.content { row_height(&clip.content, &excerpt(text, LINES)) } else { row_height(&clip.content, "") }).sum();
        sum + GAP * (rows.len() - 1) as f32
    })
}

pub fn height(shared: &Shared) -> f32 {
    list_height(shared).map_or(HEADER + ALONE, |list| HEADER + list.min(LIST) + FOOTER + PAD)
}

/// Debajo de lo que se escribe; si no cabe, encima. Sin salirse del monitor ni tapar la barra.
/// `bar`: lo que ocupa la barra arriba y abajo.
pub fn geometry(height: f32, anchor: [i32; 3], monitor: &Monitor, bar: [f32; 2]) -> Rect {
    let [x, y] = monitor.logical_pos();
    let [w, h] = monitor.logical_size();
    let room = Rect::from_min_max(pos2(x, y + bar[0]), pos2(x + w, y + h - bar[1])).shrink(MARGIN);
    let [left, top, bottom] = anchor.map(|v| v as f32 / monitor.scale);
    let size = vec2(WIDTH.min(room.width()), height.min(room.height()));
    let below = bottom + MARGIN;
    let above = top - MARGIN - size.y;
    let y = if below + size.y > room.bottom() && above >= room.top() { above } else { below };
    let at = pos2(left.min(room.right() - size.x).max(room.left()), y.min(room.bottom() - size.y).max(room.top()));
    Rect::from_min_size(at, size)
}

#[derive(Default)]
pub struct ClipboardUi {
    opened: Option<Instant>,
    placed: Option<[i32; 4]>,
    waited: u32,
    retaken: u32,
    had_focus: bool,
    away: Option<Instant>,
    /// La última vez que se pulsó el ratón.
    pressed: Option<Instant>,
    /// El elegido. Va por identidad: copiar algo con la ventana abierta no cambia de elemento.
    selected: u64,
    /// Hay que llevar la lista hasta el elegido.
    follow: bool,
    pointer: Option<egui::Pos2>,
    rows: Vec<Row>,
}

/// Coloca la ventana y vigila si se ha ido a otra cosa. `false` si se acaba de cerrar.
fn settle(ctx: &egui::Context, shared: &Shared, state: &mut ClipboardUi, open: Open, at: [i32; 4]) -> bool {
    const TITLE: &str = platform::CLIPBOARD_TITLE;
    if state.opened != Some(open.at) {
        *state = ClipboardUi { opened: Some(open.at), ..Default::default() };
        platform::mouse_pressed(); // solo cuentan los clics de ahora en adelante
    }
    if state.placed != Some(at) {
        // Hasta terminar el primer dibujo, la biblioteca de ventanas la vuelve a esconder.
        if !platform::popup_shown(TITLE) && state.waited < 20 {
            state.waited += 1;
            ctx.request_repaint();
            return true;
        }
        if platform::place_popup(TITLE, at, !state.had_focus) {
            state.placed = Some(at);
        }
    }
    let focus = if state.placed.is_some() { platform::popup_focus(TITLE) } else { PanelFocus::Moving };
    match focus {
        PanelFocus::Own => {
            state.had_focus = true;
            state.away = None;
            // Al pulsar fuera, el clic se puede ver antes que el cambio de foco.
            if platform::mouse_pressed() {
                state.pressed = Some(Instant::now());
            }
        }
        PanelFocus::Moving => {}
        focus => {
            let pressed = platform::mouse_pressed() || state.pressed.is_some_and(|at| at.elapsed() < Duration::from_millis(500));
            let away = state.away.get_or_insert_with(Instant::now).elapsed();
            // Recién abierta y sin que nadie haya pulsado nada, o si el foco se lo ha quedado la
            // barra por su cuenta, no es que se haya ido a otra cosa.
            let stolen = focus == PanelFocus::Lost || (state.retaken < 3 && open.at.elapsed() < Duration::from_secs(2));
            // El escritorio solo se queda el foco con un clic, que a veces ni le llega.
            if pressed || focus == PanelFocus::Desktop || (!stolen && away > AWAY) {
                shared.close_clipboard("otra ventana delante", false);
                return false;
            }
            if stolen {
                state.retaken += 1;
                platform::place_popup(TITLE, at, true);
            }
        }
    }
    // Perder el foco despierta a la ventana; a partir de ahí se mira hasta saber en qué queda.
    if state.away.is_some() || !state.had_focus {
        ctx.request_repaint_after(Duration::from_millis(80));
    }
    true
}

/// Vuelve a preparar lo que se ve si la lista ha cambiado.
fn refresh(ctx: &egui::Context, state: &mut ClipboardUi, items: Vec<Clip>) {
    if state.rows.iter().map(|row| row.clip.id).eq(items.iter().map(|clip| clip.id)) {
        // Copiarlo otra vez le cambia el número, no el sitio.
        for (row, clip) in state.rows.iter_mut().zip(items) {
            row.clip.seq = clip.seq;
        }
        return;
    }
    let place = state.rows.iter().position(|row| row.clip.id == state.selected).unwrap_or(0);
    let mut old = std::mem::take(&mut state.rows);
    state.rows = items
        .into_iter()
        .map(|clip| match old.iter().position(|row| row.clip.id == clip.id) {
            Some(at) => Row { clip, ..old.swap_remove(at) },
            None => {
                let (text, picture) = match &*clip.content {
                    Content::Text(text) => (excerpt(text, LINES), None),
                    Content::Image(picture) => {
                        let thumb = &picture.thumb;
                        let image = egui::ColorImage::from_rgba_premultiplied([thumb.width as usize, thumb.height as usize], &thumb.rgba);
                        let name = format!("Imagen · {} × {}", picture.size[0], picture.size[1]);
                        (name, Some(ctx.load_texture("portapapeles", image, egui::TextureOptions::LINEAR)))
                    }
                };
                Row { height: row_height(&clip.content, &text), text, picture, clip }
            }
        })
        .collect();
    // Borrado el elegido, el que ocupa su puesto.
    if !state.rows.iter().any(|row| row.clip.id == state.selected) {
        state.selected = state.rows.get(place).or(state.rows.last()).map_or(0, |row| row.clip.id);
    }
}

/// A qué puesto lleva una tecla.
fn moved(at: usize, count: usize, keys: &egui::InputState) -> usize {
    let pressed = |key: Key| keys.key_pressed(key);
    let last = count.saturating_sub(1);
    match () {
        _ if pressed(Key::ArrowDown) => if at >= last { 0 } else { at + 1 },
        _ if pressed(Key::ArrowUp) => if at == 0 { last } else { at - 1 },
        _ if pressed(Key::PageDown) => (at + 4).min(last),
        _ if pressed(Key::PageUp) => at.saturating_sub(4),
        _ if pressed(Key::Home) => 0,
        _ if pressed(Key::End) => last,
        _ => at,
    }
}

pub fn draw(ui: &mut Ui, shared: &Arc<Shared>, state: &mut ClipboardUi, at: Rect, scale: f32) {
    let ctx = ui.ctx().clone();
    let Some(open) = *shared.clipboard.open.lock() else { return };
    let px = [at.left(), at.top(), at.right(), at.bottom()].map(|v| (v * scale).round() as i32);
    if !settle(&ctx, shared, state, open, px) {
        return;
    }
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        return shared.close_clipboard("Esc", true);
    }
    let (on, items) = {
        let history = shared.clipboard.history.lock();
        (history.on(), history.items().to_vec())
    };
    refresh(&ctx, state, items);

    let accent = theme::accent(shared.config.read().accent);
    let p = ui.painter().clone();
    let full = ui.max_rect();
    p.rect_filled(full, 0.0, theme::bg0());
    p.rect(full, 0.0, theme::alpha(theme::panel(), 0.62), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
    components::gloss(&p, full, 0.0, 0.5);
    let header = Rect::from_min_size(full.min, vec2(full.width(), HEADER));
    p.text(pos2(header.left() + PAD + 6.0, header.center().y), Align2::LEFT_CENTER, "Portapapeles", theme::bold(14.0), theme::text());

    if state.rows.is_empty() {
        return alone(ui, shared, Rect::from_min_max(header.left_bottom(), full.max).shrink2(vec2(PAD + 6.0, 0.0)), on, accent);
    }
    if button(ui, header.right_center() - vec2(PAD, 0.0), "Borrar todo", accent) {
        shared.clipboard.history.lock().clear();
        return shared.repaint_clipboard();
    }

    // Con el foco en un botón, Intro es suyo.
    let free = ui.memory(|m| m.focused().is_none());
    let count = state.rows.len();
    let now = state.rows.iter().position(|row| row.clip.id == state.selected).unwrap_or(0);
    let next = ui.input(|i| moved(now, count, i));
    if next != now {
        state.selected = state.rows[next].clip.id;
        state.follow = true;
    }
    if ui.input(|i| i.key_pressed(Key::Delete)) {
        shared.clipboard.history.lock().remove(state.selected);
        return shared.repaint_clipboard();
    }
    if free && ui.input(|i| i.key_pressed(Key::Enter)) {
        return shared.paste_clip(state.rows[next].clip.clone());
    }

    let list = Rect::from_min_max(pos2(full.left() + PAD, header.bottom()), pos2(full.right() - PAD, full.bottom() - FOOTER - PAD));
    // El ratón elige al moverse: quieto debajo de la ventana, no le quita el sitio a las flechas.
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let pointing = pointer.is_some() && state.pointer.is_some_and(|last| Some(last) != pointer);
    state.pointer = pointer;
    let (mut paste, mut remove) = (None, None);
    ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(GAP);
            for row in &state.rows {
                let selected = row.clip.id == state.selected;
                // Sin foco de teclado propio: las flechas ya van por la lista.
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row.height), Sense::CLICK);
                resp.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, "Pegar"));
                if selected && state.follow {
                    ui.scroll_to_rect(rect, None);
                }
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let bin = Rect::from_center_size(pos2(rect.right() - 17.0, rect.top() + 17.0), Vec2::splat(24.0));
                let erase = ui.interact(bin, resp.id.with("borrar"), Sense::CLICK);
                erase.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Borrar"));
                let hovered = resp.hovered() || erase.hovered();
                if hovered && pointing {
                    state.selected = row.clip.id;
                }
                draw_row(ui, row, rect, selected, hovered, accent);
                if hovered || selected {
                    let color = if erase.hovered() { theme::text() } else { theme::text_faint() };
                    components::icon(ui.painter(), Icon::Close, Rect::from_center_size(bin.center(), Vec2::splat(9.0)), color);
                }
                if erase.clicked() {
                    remove = Some(row.clip.id);
                } else if resp.clicked() {
                    paste = Some(row.clip.clone());
                }
                erase.on_hover_text("Borrar");
            }
        });
    });
    state.follow = false;
    p.text(pos2(full.left() + PAD + 6.0, full.bottom() - FOOTER / 2.0 - 2.0), Align2::LEFT_CENTER, "Intro pega  ·  Supr borra  ·  Esc cierra", theme::body(11.5), theme::text_faint());

    if let Some(id) = remove {
        shared.clipboard.history.lock().remove(id);
        shared.repaint_clipboard();
    } else if let Some(clip) = paste {
        shared.paste_clip(clip);
    }
}

fn draw_row(ui: &Ui, row: &Row, rect: Rect, selected: bool, hovered: bool, accent: Color32) {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(rect, theme::radius(6.0), theme::white(if hovered { 0.07 } else { 0.035 }));
    let color = components::surface(&p, rect, 6.0, components::State::default().selected(selected), accent);
    let inside = rect.shrink2(vec2(10.0, 8.0));
    let width = inside.width() - 22.0;
    let mut y = inside.top();
    if let Some(picture) = &row.picture {
        let size = picture.resolution_vec2();
        let size = size * (width / size.x).min(PICTURE / size.y).min(1.0);
        p.image(picture.id(), Rect::from_min_size(pos2(inside.left(), y), size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        y += PICTURE;
    }
    let font = if row.picture.is_some() { theme::body(11.5) } else { theme::body(13.0) };
    for line in row.text.lines() {
        components::text_fit(&p, pos2(inside.left(), y + LINE / 2.0), Align2::LEFT_CENTER, width, line, font.clone(), color);
        y += LINE;
    }
}

/// Un botón de texto, alineado a la derecha de `right`.
fn button(ui: &Ui, right: egui::Pos2, label: &str, accent: Color32) -> bool {
    let width = ui.painter().layout_no_wrap(label.to_string(), theme::body(12.5), theme::text()).size().x + 18.0;
    let rect = Rect::from_min_max(right - vec2(width, 13.0), right + vec2(0.0, 13.0));
    let resp = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let color = components::surface(ui.painter(), rect, 6.0, components::State::of(&resp), accent);
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, theme::radius(6.0), Stroke::new(1.5, accent), StrokeKind::Inside);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, theme::body(12.5), color);
    resp.clicked()
}

/// Sin nada que elegir: o no hay nada todavía, o el historial está apagado.
fn alone(ui: &mut Ui, shared: &Arc<Shared>, area: Rect, on: bool, accent: Color32) {
    let text = if on {
        "Todavía no hay nada. Lo próximo que copies saldrá aquí."
    } else {
        "El historial está apagado. Si lo enciendes, recuerda lo último que copies: solo en la memoria, y se borra al cerrar LightDesktop. Las contraseñas que un gestor marque como privadas no entran."
    };
    let galley = ui.painter().layout(text.to_string(), theme::body(13.0), theme::text_dim(), area.width());
    ui.painter().galley(area.min, galley, theme::text_dim());
    if !on {
        let label = "Encender el historial";
        let rect = Rect::from_min_size(pos2(area.left(), area.bottom() - PAD - 32.0), vec2(area.width(), 32.0));
        let resp = ui.interact(rect, ui.scope_id().with("encender"), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let color = components::surface(ui.painter(), rect, 6.0, components::State::of(&resp).selected(true), accent);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, theme::bold(13.0), color);
        let enter = ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(Key::Enter));
        if resp.clicked() || enter {
            shared.update_config(|cfg| cfg.keyboard.clipboard_history = true);
            crate::workers::apply_keyboard(shared);
            shared.repaint_clipboard();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_next_to_the_caret_without_leaving_the_screen() {
        let monitor = Monitor { width: 1600, height: 900, scale: 1.0, ..Monitor::fallback() };
        let at = |anchor: [i32; 3]| geometry(300.0, anchor, &monitor, [0.0, 44.0]);
        assert_eq!(at([200, 100, 120]).min, pos2(200.0, 128.0), "debajo de lo que se escribe");
        assert_eq!(at([200, 700, 720]).max.y, 692.0, "o encima, si abajo no cabe");
        for anchor in [[1590, 890, 899], [-50, -50, -30], [0, 0, 0], [800, 450, 450]] {
            let rect = at(anchor);
            assert!(rect.left() >= 0.0 && rect.right() <= 1600.0 && rect.top() >= 0.0 && rect.bottom() <= 856.0, "{rect:?}");
        }
        // Con otra escala, las cuentas van en las unidades de la interfaz.
        let big = Monitor { x: 1600, width: 3840, height: 2160, scale: 2.0, ..Monitor::fallback() };
        assert_eq!(geometry(300.0, [2000, 200, 240], &big, [0.0, 44.0]).min, pos2(1000.0, 128.0));
    }
}
