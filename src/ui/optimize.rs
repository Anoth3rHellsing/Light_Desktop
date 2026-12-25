//! OPTIMIZAR: limpiar, ajustar Windows, privacidad, arranque y deshacer (ver `crate::optimize`).

use super::components::{self, Icon};
use super::keys::{self, named};
use super::solid;
use crate::brakes::{Brake, Fix, Weight};
use crate::optimize::{self, Aim, Item, ItemState, Level, Phase, Plan, Section, View};
use crate::state::Shared;
use crate::system::fmt_bytes;
use crate::theme;
use eframe::egui::accesskit::Role;
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, Painter, Rect, Sense, Stroke, StrokeKind, UiBuilder};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

const ROW_H: f32 = 54.0;
/// Pasado este rato, al volver a la pestaña se mira el equipo otra vez.
const STALE: Duration = Duration::from_secs(900);

#[derive(Clone, Copy, PartialEq)]
enum Page {
    /// Lo que frena este equipo.
    Brakes,
    List(Section),
    History,
}

pub struct OptimizeUi {
    page: Page,
    /// Enseñando lo que se va a hacer, a falta de confirmarlo.
    review: bool,
    restore: bool,
    /// Lo marcado en el historial, por la primera clave de cada cambio: la posición se mueve al aplicar algo.
    undo: BTreeSet<String>,
    show_log: bool,
}

impl Default for OptimizeUi {
    fn default() -> Self {
        Self { page: Page::Brakes, review: false, restore: true, undo: BTreeSet::new(), show_log: false }
    }
}

impl OptimizeUi {
    /// Escape: de la revisión se vuelve a la lista. `false` si no hay nada de lo que volver.
    pub fn back(&mut self) -> bool {
        std::mem::take(&mut self.review)
    }
}

/// Casilla con contraste suficiente también sin marcar.
fn check(p: &Painter, rect: Rect, on: bool, hot: bool, accent: Color32) {
    let edge = if on || hot { accent } else { theme::text_dim() };
    let fill = if on { accent } else { theme::alpha(theme::bg0(), 0.55) };
    p.rect(rect, theme::radius(5.0), fill, Stroke::new(1.4, edge), StrokeKind::Inside);
    if on {
        components::icon(p, Icon::Check, rect.shrink(3.5), theme::bg0());
    }
}

/// Botón propio. `strong`: el que se espera que pulses.
fn button(ui: &mut egui::Ui, rect: Rect, id: &str, label: &str, strong: bool, enabled: bool, accent: Color32) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(("optimize", id)), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let hot = enabled && (resp.hovered() || resp.has_focus());
    let lift = ui.ctx().animate_bool_with_time(resp.id, hot, theme::secs(0.10));
    let p = ui.painter();
    let (fill, text, edge) = if strong && enabled {
        (theme::mix(accent, Color32::WHITE, 0.18 * lift), theme::bg0(), theme::mix(accent, Color32::WHITE, 0.4))
    } else {
        let text = if enabled { theme::text() } else { theme::text_faint() };
        (theme::mix(theme::panel_hi(), accent, 0.22 * lift), text, theme::mix(theme::panel_hi(), accent, 0.15 + 0.7 * lift))
    };
    p.rect(rect, theme::radius(8.0), fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    components::gloss(p, rect, 8.0, 0.8);
    components::text_fit(p, rect.center(), Align2::CENTER_CENTER, rect.width() - 16.0, label, theme::bold(14.0), text);
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Por dónde anda el núcleo: lo hecho, más lo que se va haciendo ahora.
fn wholeness(view: &View) -> f32 {
    let base = view.score().unwrap_or(0.0);
    match view.phase {
        Phase::Applying if view.progress.total > 0 => base + (1.0 - base) * (view.progress.step as f32 / view.progress.total as f32),
        _ => base,
    }
}

pub fn tab(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut OptimizeUi, content: Rect, accent: Color32, time: f64) {
    let (phase, stale) = {
        let view = shared.optimize.lock();
        (view.phase, view.read_at.is_some_and(|at| at.elapsed() > STALE) && view.phase == Phase::Ready && !state.review)
    };
    if phase == Phase::Idle || stale {
        optimize::read(shared);
    }

    let left_w = (content.width() * 0.27).clamp(290.0, 400.0);
    // En una pantalla de pie, el núcleo y sus botones no se separan medio metro.
    let left = Rect::from_min_size(content.min, vec2(left_w, content.height().min(900.0)));
    let right = Rect::from_min_max(pos2(left.right() + 26.0, content.top()), content.max);
    side(ui, shared, state, left, accent, time as f32);
    let phase = shared.optimize.lock().phase;
    match phase {
        Phase::Asking | Phase::Applying => running(ui, shared, right, accent),
        _ if state.review => review(ui, shared, state, right, accent),
        _ => lists(ui, shared, state, right, accent),
    }
}

/// Izquierda: el núcleo, los números y el botón.
fn side(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut OptimizeUi, rect: Rect, accent: Color32, time: f32) {
    let view = shared.optimize.lock();
    let p = ui.painter().clone();
    components::panel(&p, rect, 0.55);
    let controls_h = 226.0;
    let stage = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - controls_h));
    // Debajo van la nota y su pie: en una pantalla baja el núcleo encoge, no se les echa encima.
    let room = stage.height() - 64.0;
    let radius = (stage.width() * 0.27).min(room * 0.30).clamp(12.0, 118.0);
    let center = pos2(stage.center().x, stage.top() + room / 2.0 + 6.0);
    let whole = ui.ctx().animate_value_with_time(ui.scope_id().with("nucleo"), wholeness(&view), theme::secs(1.4));
    let scan = (view.phase == Phase::Reading && theme::motion()).then(|| (time * 0.55).fract());
    let loose = theme::mix(theme::panel_hi(), theme::text_dim(), 0.55);
    solid::core(&p.with_clip_rect(rect.intersect(p.clip_rect())), center, radius, if theme::motion() { time } else { 2.0 }, whole, scan, accent, loose);

    let y = stage.bottom() - 26.0;
    let (big, small) = match (view.phase, view.score()) {
        (Phase::Reading, None) => ("Mirando el equipo…".to_string(), "No se cambia nada".to_string()),
        (Phase::Asking, _) => ("Esperando permiso…".into(), "Windows lo está preguntando".into()),
        (Phase::Applying, _) => (format!("{} de {}", view.progress.step, view.progress.total), "pasos".into()),
        (_, Some(score)) => (format!("{:.0} %", score * 100.0), "de lo recomendado, hecho".into()),
        _ => ("Sin datos".into(), "No se pudo mirar el equipo".into()),
    };
    p.text(pos2(rect.center().x, y - 12.0), Align2::CENTER_CENTER, big, theme::display(30.0), theme::text());
    p.text(pos2(rect.center().x, y + 14.0), Align2::CENTER_CENTER, small, theme::body(12.5), theme::text_dim());

    let (x, w) = (rect.left() + 22.0, rect.width() - 44.0);
    let mut y = stage.bottom() + 8.0;
    let left_to_do = |s: Section| view.section(s).iter().filter(|i| i.recommended && !i.locked && matches!(i.state, ItemState::Pending | ItemState::Partial)).count();
    let facts = [
        ("Basura que se puede quitar", fmt_bytes(view.junk())),
        ("Ajustes recomendados sin hacer", (left_to_do(Section::Tweaks) + left_to_do(Section::Privacy)).to_string()),
        ("Programas que sobran al arrancar", left_to_do(Section::Startup).to_string()),
    ];
    for (label, value) in facts {
        let value = p.text(pos2(x + w, y + 9.0), Align2::RIGHT_CENTER, value, theme::bold(14.0), theme::text());
        components::text_fit(&p, pos2(x, y + 9.0), Align2::LEFT_CENTER, w - value.width() - 10.0, label, theme::body(13.0), theme::text_dim());
        y += 25.0;
    }
    y += 8.0;

    let picked = view.picked_items().count();
    let bytes = view.picked_bytes();
    let (phase, cancelling) = (view.phase, view.progress.cancelling);
    let marked: Vec<_> = view.history.iter().filter(|h| h.keys.first().is_some_and(|key| state.undo.contains(key))).collect();
    let marks = marked.len();
    let undo: Vec<String> = marked.iter().flat_map(|h| h.keys.clone()).collect();
    drop(view);

    let main = Rect::from_min_size(pos2(x, y), vec2(w, 44.0));
    match phase {
        Phase::Asking => {
            button(ui, main, "asking", "Responde al aviso de Windows", false, false, accent);
        }
        Phase::Applying => {
            if button(ui, main, "stop", if cancelling { "Parando al acabar este paso…" } else { "Detener" }, false, !cancelling, accent) {
                optimize::cancel(shared);
            }
        }
        _ if state.page == Page::History => {
            let label = if undo.is_empty() { "Marca qué quieres deshacer".to_string() } else { format!("Deshacer {}", plural(marks, "cambio", "cambios")) };
            if button(ui, main, "undo", &label, true, !undo.is_empty() && phase == Phase::Ready, accent) {
                state.undo.clear();
                optimize::apply(shared, Plan { undo, ..Default::default() });
            }
        }
        _ if state.review => {
            if button(ui, main, "apply", "Aplicar", true, picked > 0, accent) {
                state.review = false;
                let plan = Plan::from_view(&shared.optimize.lock(), state.restore);
                optimize::apply(shared, plan);
            }
        }
        _ => {
            let label = match picked {
                0 => "Nada marcado".to_string(),
                n if bytes > 0 => format!("Revisar {n} · libera {}", fmt_bytes(bytes)),
                n => format!("Revisar {}", plural(n, "cambio", "cambios")),
            };
            if button(ui, main, "review", &label, true, picked > 0 && phase == Phase::Ready, accent) {
                state.review = true;
            }
        }
    }
    y += 54.0;
    let half = (w - 10.0) / 2.0;
    let small = |i: f32| Rect::from_min_size(pos2(x + i * (half + 10.0), y), vec2(half, 34.0));
    if state.review {
        if button(ui, small(0.0), "back", "Volver", false, true, accent) {
            state.review = false;
        }
    } else if button(ui, small(0.0), "again", "Mirar otra vez", false, phase == Phase::Ready, accent) {
        optimize::read(shared);
    }
    // Vault, ESET, AnyDesk, informe…: lo que aquí no está sigue en su ventana.
    if button(ui, small(1.0), "toolbox", if half < 175.0 { "Herramientas" } else { "Todas las herramientas" }, false, !shared.toolkit.lock().opening, accent) {
        shared.open_toolkit();
    }
}

fn state_label(item: &Item, section: Section) -> (String, Color32) {
    match item.state {
        _ if item.locked => ("Protegido".into(), theme::text_faint()),
        _ if section == Section::Clean => match item.size {
            -1 => ("Al limpiar se sabrá".into(), theme::text_faint()),
            0 => ("Vacío".into(), theme::text_faint()),
            n => (fmt_bytes(n.max(0) as u64), theme::text()),
        },
        ItemState::Done if section == Section::Startup => ("Ya no arranca".into(), theme::OK),
        ItemState::Done => ("Hecho".into(), theme::OK),
        ItemState::Partial => (format!("Faltan {} de {}", item.pending, item.checks), theme::text_dim()),
        ItemState::Pending if section == Section::Startup && item.memory > 0 => (format!("Usa {}", fmt_bytes(item.memory)), theme::text()),
        ItemState::Pending if section == Section::Startup => ("Arranca".into(), theme::text_dim()),
        ItemState::Unknown => ("Sin comprobar".into(), theme::text_faint()),
        _ => (String::new(), theme::text_dim()),
    }
}

/// Derecha: secciones y su lista.
fn lists(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut OptimizeUi, rect: Rect, accent: Color32) {
    let p = ui.painter().clone();
    let mut view = shared.optimize.lock();

    // --- Secciones: si no caben en una fila, siguen en la de abajo ---
    let (mut x, mut chips_y) = (rect.left(), rect.top());
    let tab_h = 38.0;
    let mut chip = |ui: &mut egui::Ui, id: &str, label: &str, note: String, selected: bool| -> bool {
        let text = p.layout_no_wrap(label.to_string(), theme::bold(14.0), if selected { theme::text() } else { theme::text_dim() });
        let note = p.layout_no_wrap(note, theme::body(12.5), if selected { accent } else { theme::text_dim() });
        let width = text.size().x + note.size().x + 34.0;
        if x > rect.left() && x + width > rect.right() {
            (x, chips_y) = (rect.left(), chips_y + tab_h + 6.0);
        }
        let chip = Rect::from_min_size(pos2(x, chips_y), vec2(width, tab_h));
        let resp = ui.interact(chip, ui.scope_id().with(("seccion", id)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(Role::Button, true, selected, format!("{label}, {}", note.text())));
        if selected {
            p.rect(chip, theme::radius(9.0), theme::alpha(accent, 0.14), Stroke::new(1.0, theme::alpha(accent, 0.6)), StrokeKind::Inside);
        } else if resp.hovered() || resp.has_focus() {
            p.rect_filled(chip, theme::radius(9.0), theme::white(0.06));
        }
        let (ty, ny) = (chip.center().y - text.size().y / 2.0, chip.center().y - note.size().y / 2.0);
        let nx = chip.left() + 21.0 + text.size().x;
        p.galley(pos2(chip.left() + 13.0, ty), text, theme::text());
        p.galley(pos2(nx, ny), note, accent);
        x = chip.right() + 6.0;
        resp.clicked()
    };
    let brakes = view.brakes.as_ref().map_or("…".to_string(), |b| b.len().to_string());
    if chip(ui, "frenos", "Lo que frena", brakes, state.page == Page::Brakes) {
        state.page = Page::Brakes;
    }
    for section in Section::ALL {
        let note = match section {
            Section::Clean => fmt_bytes(view.junk()),
            _ => view.section(section).iter().filter(|i| i.actionable()).count().to_string(),
        };
        if chip(ui, section.label(), section.label(), note, state.page == Page::List(section)) {
            state.page = Page::List(section);
        }
    }
    if chip(ui, "historial", "Historial", view.history.len().to_string(), state.page == Page::History) {
        state.page = Page::History;
    }

    let mut top = chips_y + tab_h + 14.0;
    if let Some(done) = view.outcome.clone().filter(|o| o.changes > 0 || o.freed > 0 || o.warnings > 0 || o.error.is_some()) {
        top += outcome_banner(ui, &mut view, state, &done, Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), 0.0)), accent) + 14.0;
    }
    if let Some(err) = &view.failed {
        components::text_block(&p, pos2(rect.left(), top), rect.width(), 2, &format!("No se pudo mirar todo el equipo: {err}."), theme::body(13.0), theme::WARN, Align::Min);
        top += 28.0;
    }
    if let Some(err) = &shared.toolkit.lock().error {
        components::text_block(&p, pos2(rect.left(), top), rect.width(), 2, &format!("No se abrieron las herramientas: {err}."), theme::body(13.0), theme::WARN, Align::Min);
        top += 28.0;
    }
    let body = Rect::from_min_max(pos2(rect.left(), top), rect.max);
    let section = match state.page {
        Page::History => {
            drop(view);
            return history(ui, shared, state, body, accent);
        }
        Page::Brakes => return brakes_page(ui, shared, &view, state, body, accent),
        Page::List(section) => section,
    };

    // --- Explicación y marcar en bloque ---
    let mut ids: Vec<(String, bool)> = view.section(section).iter().filter(|i| i.actionable()).map(|i| (i.id.clone(), i.recommended && !i.caution)).collect();
    let all_on = !ids.is_empty() && ids.iter().filter(|(_, rec)| *rec).all(|(id, _)| view.is_picked(section, id)) && ids.iter().any(|(_, rec)| *rec);
    let label = if all_on { "Quitar marcas" } else { "Marcar lo recomendado" };
    let link = p.text(pos2(rect.right() - 4.0, top + 10.0), Align2::RIGHT_CENTER, label, theme::bold(13.0), accent);
    let block = ui.interact(link.expand(6.0), ui.scope_id().with("bloque"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    named(&block, Role::Button, label);
    if block.clicked() {
        for (id, rec) in ids.drain(..) {
            view.pick(section, &id, rec && !all_on);
        }
    }
    components::text_fit(&p, pos2(rect.left() + 2.0, top + 10.0), Align2::LEFT_CENTER, link.left() - rect.left() - 20.0, section.hint(), theme::body(13.0), theme::text_dim());
    top += 30.0;

    // --- Lista: primero lo que queda por hacer ---
    let hidden = |i: &Item| i.state == ItemState::Na || (section == Section::Clean && i.size == 0);
    let mut items: Vec<Item> = view.section(section).iter().filter(|i| !hidden(i)).cloned().collect();
    let skipped = view.section(section).len() - items.len();
    // Cada ajuste de Windows, con los que sirven para lo mismo; el arranque ya viene por lo que gasta.
    items.sort_by_key(|i| (i.aim, !i.actionable(), section != Section::Startup && !i.recommended));
    let groups: Vec<(Option<Aim>, &[Item])> = match section {
        Section::Tweaks => items.chunk_by(|a, b| a.aim == b.aim).map(|g| (Some(g[0].aim), g)).collect(),
        _ => vec![(None, &items[..])],
    };
    let reading = view.phase == Phase::Reading;
    let error = view.errors.iter().find(|(s, _)| *s == section).map(|(_, e)| e.clone());
    let area = Rect::from_min_max(pos2(rect.left(), top), rect.max);
    if items.is_empty() {
        let text = match (&error, reading) {
            (_, true) => "Mirando…".to_string(),
            (Some(err), _) => format!("No se pudo leer: {err}"),
            _ => "Nada por aquí: está todo en orden.".to_string(),
        };
        components::text_block(&p, pos2(area.left() + 2.0, area.top() + 10.0), area.width(), 3, &text, theme::body(14.0), theme::text_dim(), Align::Min);
        return;
    }
    let locked = view.busy() && !reading;
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        egui::ScrollArea::vertical().id_salt(("optimizar", section)).auto_shrink([false, false]).show(ui, |ui| {
            let width = ui.available_width() - 12.0;
            let cols = if width > 860.0 { 2 } else { 1 };
            let gap = 10.0;
            let col_w = (width - gap * (cols as f32 - 1.0)) / cols as f32;
            for (aim, items) in &groups {
                if let Some(aim) = aim {
                    let (head, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
                    let p = ui.painter();
                    let name = p.text(pos2(head.left() + 2.0, head.center().y), Align2::LEFT_CENTER, aim.label(), theme::bold(14.0), theme::text());
                    components::text_fit(p, pos2(name.right() + 12.0, head.center().y), Align2::LEFT_CENTER, width - name.width() - 16.0, aim.hint(), theme::body(12.5), theme::text_dim());
                }
                let rows = items.len().div_ceil(cols);
                let (all, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (ROW_H + 8.0)), Sense::hover());
                for (i, item) in items.iter().enumerate() {
                    let cell = Rect::from_min_size(pos2(all.left() + (i % cols) as f32 * (col_w + gap), all.top() + (i / cols) as f32 * (ROW_H + 8.0)), vec2(col_w, ROW_H));
                    if reachable(ui, cell) && row(ui, item, section, view.is_picked(section, &item.id), !locked, cell, accent) {
                        let on = !view.is_picked(section, &item.id);
                        view.pick(section, &item.id, on);
                    }
                }
            }
            if skipped > 0 {
                let text = match section {
                    Section::Clean => format!("{} sin nada dentro.", plural(skipped, "sitio", "sitios")),
                    _ => format!("{} no hacen nada en esta versión de Windows y no se enseñan.", plural(skipped, "ajuste", "ajustes")),
                };
                ui.label(egui::RichText::new(text).font(theme::body(12.5)).color(theme::text_faint()));
            }
            keys::follow(ui);
        });
    });
}

/// ¿Se dibuja esta fila? Las que se ven y unas cuantas más allá: las flechas tienen que tener a dónde ir.
fn reachable(ui: &egui::Ui, rect: Rect) -> bool {
    let ahead = if ui.memory(|m| m.focused().is_some()) { ROW_H * 6.0 } else { 0.0 };
    ui.clip_rect().expand(ahead).intersects(rect)
}

/// Lo que frena este equipo: qué pasa, por qué importa y a dónde ir. Debajo, si lo aplicado antes
/// ha servido de algo.
fn brakes_page(ui: &mut egui::Ui, shared: &Arc<Shared>, view: &View, state: &mut OptimizeUi, rect: Rect, accent: Color32) {
    let p = ui.painter().clone();
    let Some(brakes) = &view.brakes else {
        p.text(pos2(rect.left() + 2.0, rect.top() + 14.0), Align2::LEFT_CENTER, "Mirando…", theme::body(14.0), theme::text_dim());
        return;
    };
    let intro = if brakes.is_empty() { "No se ve nada que frene este equipo." } else { "Lo que más se nota en este equipo, por orden. Aquí se explica; el cambio lo haces tú." };
    components::text_fit(&p, pos2(rect.left() + 2.0, rect.top() + 10.0), Align2::LEFT_CENTER, rect.width() - 4.0, intro, theme::body(13.0), theme::text_dim());
    let area = Rect::from_min_max(pos2(rect.left(), rect.top() + 30.0), rect.max);
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        egui::ScrollArea::vertical().id_salt("frenos").auto_shrink([false, false]).show(ui, |ui| {
            for brake in brakes {
                brake_card(ui, shared, state, brake, accent);
                ui.add_space(8.0);
            }
            measured(ui, view, accent);
            keys::follow(ui);
        });
    });
}

fn brake_card(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut OptimizeUi, brake: &Brake, accent: Color32) {
    let action = match brake.fix {
        Fix::Page(_, label) | Fix::Panel(_, label) => Some(label),
        Fix::Section(Section::Clean) => Some("Ver limpieza"),
        Fix::Section(_) => Some("Ver arranque"),
        Fix::LowEnd if theme::low_end() => None,
        Fix::LowEnd => Some("Encender LowEnd"),
        Fix::ByHand => None,
    };
    let width = ui.available_width() - 12.0;
    let text_w = width - 28.0 - if action.is_some() { 200.0 } else { 14.0 };
    // Dos líneas caben siempre; si la explicación es más larga, la tarjeta crece.
    let detail = ui.painter().layout(brake.detail.clone(), theme::body(13.0), theme::text_dim(), text_w);
    let height = (36.0 + detail.size().y + 14.0).max(80.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let p = ui.painter().clone();
    let (color, tag) = match brake.weight {
        Weight::High => (theme::BAD, "Se nota mucho"),
        Weight::Medium => (theme::WARN, "Se nota"),
        Weight::Low => (theme::text_dim(), "Se nota poco"),
    };
    p.rect(rect, theme::radius(10.0), theme::alpha(theme::panel(), theme::panel_opacity(0.66)), Stroke::new(1.0, theme::line()), StrokeKind::Inside);
    components::gloss(&p, rect, 10.0, 0.5);
    p.rect_filled(Rect::from_min_size(pos2(rect.left() + 12.0, rect.top() + 14.0), vec2(3.0, rect.height() - 28.0)), 1.5, color);

    let mut right = rect.right() - 14.0;
    if let Some(label) = action {
        let at = Rect::from_min_size(pos2(rect.right() - 184.0, rect.center().y - 17.0), vec2(170.0, 34.0));
        if button(ui, at, brake.id, label, false, true, accent) {
            match brake.fix {
                Fix::Page(uri, _) => {
                    if !crate::platform::open_with_args(uri, "") {
                        shared.widgets.write().toast("No se ha podido abrir", "Esa página de Configuración no se abre sin el Explorador de Windows.", crate::widgets::ToastLevel::Warning, 8);
                    }
                }
                Fix::Panel(page, _) => {
                    if !crate::platform::open_with_args("control.exe", page) {
                        shared.widgets.write().toast("No se ha podido abrir", "El Panel de control no responde.", crate::widgets::ToastLevel::Warning, 8);
                    }
                }
                Fix::Section(section) => state.page = Page::List(section),
                Fix::LowEnd => shared.update_config(|c| c.performance.low_end = true),
                Fix::ByHand => {}
            }
        }
        right = at.left() - 16.0;
    }
    let x = rect.left() + 28.0;
    let tag = p.text(pos2(right, rect.top() + 21.0), Align2::RIGHT_CENTER, tag, theme::body(12.5), color);
    components::text_fit(&p, pos2(x, rect.top() + 21.0), Align2::LEFT_CENTER, tag.left() - x - 12.0, &brake.title, theme::bold(15.0), theme::text());
    p.galley(pos2(x, rect.top() + 36.0), detail, theme::text_dim());
}

/// Arranques de antes y de después de aplicar cambios. Si no ha servido, también se dice.
fn measured(ui: &mut egui::Ui, view: &View, accent: Color32) {
    let (title, detail) = match (view.effect, view.missing_boots) {
        (Some(e), _) => {
            let saved = e.before.memory as i64 - e.after.memory as i64;
            let title = if saved.unsigned_abs() < (100 << 20) {
                "Lo aplicado casi no ha cambiado el arranque".to_string()
            } else if saved > 0 {
                format!("El equipo arranca con {} más libres", fmt_bytes(saved as u64))
            } else {
                format!("El equipo arranca usando {} más que antes", fmt_bytes(saved.unsigned_abs()))
            };
            (title, format!("Antes: {} en uso y {} procesos. Ahora: {} y {}. Medido a los cuatro minutos de entrar, varios días.", fmt_bytes(e.before.memory), e.before.processes, fmt_bytes(e.after.memory), e.after.processes))
        }
        (None, Some(n)) if n > 0 => ("Midiendo si ha servido".to_string(), format!("Falta{} {} para comparar con cómo iba antes.", if n == 1 { "" } else { "n" }, plural(n, "arranque", "arranques"))),
        _ => return,
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 12.0, 62.0), Sense::hover());
    let p = ui.painter();
    p.rect(rect, theme::radius(10.0), theme::alpha(accent, 0.08), Stroke::new(1.0, theme::alpha(accent, 0.4)), StrokeKind::Inside);
    components::text_fit(p, pos2(rect.left() + 18.0, rect.top() + 21.0), Align2::LEFT_CENTER, rect.width() - 36.0, &title, theme::bold(15.0), theme::text());
    components::text_fit(p, pos2(rect.left() + 18.0, rect.top() + 42.0), Align2::LEFT_CENTER, rect.width() - 36.0, &detail, theme::body(13.0), theme::text_dim());
}

fn row(ui: &mut egui::Ui, item: &Item, section: Section, on: bool, enabled: bool, rect: Rect, accent: Color32) -> bool {
    let active = enabled && item.actionable();
    let resp = ui.interact(rect, ui.scope_id().with(("fila", section, &item.id)), if active { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, active, on, &item.name));
    let hot = active && (resp.hovered() || resp.has_focus());
    let p = ui.painter();
    let fill = theme::alpha(theme::mix(theme::panel(), accent, if on { 0.10 } else { 0.0 }), theme::panel_opacity(if item.actionable() { 0.66 } else { 0.30 }));
    let edge = if hot { accent } else if on { theme::alpha(accent, 0.45) } else { theme::line() };
    p.rect(rect, theme::radius(9.0), fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    components::gloss(p, rect, 9.0, 0.5);
    let mark = Rect::from_center_size(pos2(rect.left() + 23.0, rect.center().y), vec2(18.0, 18.0));
    if item.actionable() {
        check(p, mark, on, hot, accent);
    } else if item.state == ItemState::Done {
        components::icon(p, Icon::Check, mark.shrink(1.0), theme::OK);
    }
    let (label, color) = state_label(item, section);
    let state = p.text(pos2(rect.right() - 14.0, rect.center().y), Align2::RIGHT_CENTER, label, theme::body(12.5), color);
    let (x, w) = (rect.left() + 44.0, state.left() - rect.left() - 58.0);
    let name_color = if item.actionable() { theme::text() } else { theme::text_dim() };
    components::text_fit(p, pos2(x, rect.top() + 18.0), Align2::LEFT_CENTER, w, &item.name, theme::bold(14.0), name_color);
    let info_color = if item.caution && item.actionable() { theme::WARN } else { theme::text_dim() };
    components::text_fit(p, pos2(x, rect.top() + 36.0), Align2::LEFT_CENTER, w, &item.info, theme::body(12.0), info_color);
    let clicked = resp.clicked();
    if resp.hovered() && !item.info.is_empty() {
        resp.on_hover_text(&item.info);
    }
    clicked
}

/// Cómo fue lo último. Devuelve el alto que ocupa.
fn outcome_banner(ui: &mut egui::Ui, view: &mut View, state: &mut OptimizeUi, done: &optimize::Outcome, at: Rect, accent: Color32) -> f32 {
    let p = ui.painter().clone();
    let warnings: Vec<String> = view.progress.log.iter().filter(|(l, _)| *l == Level::Warn).map(|(_, t)| t.clone()).collect();
    let lines = if state.show_log { warnings.len().min(6) } else { 0 };
    let rect = Rect::from_min_size(at.min, vec2(at.width(), 56.0 + lines as f32 * 20.0 + if lines > 0 { 10.0 } else { 0.0 }));
    let color = if done.error.is_some() { theme::BAD } else { theme::OK };
    p.rect(rect, theme::radius(10.0), theme::alpha(color, 0.10), Stroke::new(1.0, theme::alpha(color, 0.5)), StrokeKind::Inside);
    p.text(pos2(rect.left() + 18.0, rect.top() + 19.0), Align2::LEFT_CENTER, done.title(), theme::bold(15.0), theme::text());
    let close = Rect::from_center_size(pos2(rect.right() - 24.0, rect.top() + 28.0), vec2(28.0, 28.0));
    let resp = ui.interact(close, ui.scope_id().with("cerrar-resultado"), Sense::click());
    named(&resp, Role::Button, "Cerrar este resultado");
    components::icon(&p, Icon::Close, close.shrink(8.0), if resp.hovered() { theme::text() } else { theme::text_dim() });
    if resp.clicked() {
        view.outcome = None;
        state.show_log = false;
    }
    let mut right = close.left() - 8.0;
    if !warnings.is_empty() {
        let label = if state.show_log { "Ocultar avisos" } else { "Ver avisos" };
        let link = p.text(pos2(right, rect.top() + 28.0), Align2::RIGHT_CENTER, label, theme::bold(13.0), accent);
        right = link.left() - 12.0;
        let resp = ui.interact(link.expand(6.0), ui.scope_id().with("avisos"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        named(&resp, Role::Button, label);
        if resp.clicked() {
            state.show_log = !state.show_log;
        }
    }
    components::text_fit(&p, pos2(rect.left() + 18.0, rect.top() + 38.0), Align2::LEFT_CENTER, right - rect.left() - 18.0, &done.text(), theme::body(13.0), theme::text_dim());
    for (i, text) in warnings.iter().take(lines).enumerate() {
        components::text_fit(&p, pos2(rect.left() + 18.0, rect.top() + 66.0 + i as f32 * 20.0), Align2::LEFT_CENTER, rect.width() - 36.0, text, theme::body(12.5), theme::text_dim());
    }
    rect.height()
}

/// Lo que se va a hacer, entero y en claro, antes de pedir permiso.
fn review(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut OptimizeUi, rect: Rect, accent: Color32) {
    let p = ui.painter().clone();
    let view = shared.optimize.lock();
    p.text(pos2(rect.left(), rect.top() + 16.0), Align2::LEFT_CENTER, "Esto es lo que se va a hacer", theme::display(26.0), theme::text());
    components::text_block(&p, pos2(rect.left(), rect.top() + 40.0), rect.width(), 2, "Windows pedirá permiso de administrador una vez. Los ajustes se pueden deshacer desde Historial; los archivos que se limpian, no.", theme::body(13.5), theme::text_dim(), Align::Min);
    let option = Rect::from_min_size(pos2(rect.left(), rect.top() + 72.0), vec2(rect.width().min(560.0), 34.0));
    let resp = ui.interact(option, ui.scope_id().with("restauracion"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(Role::CheckBox, true, state.restore, "Crear antes un punto de restauración"));
    check(&p, Rect::from_center_size(pos2(option.left() + 10.0, option.center().y), vec2(18.0, 18.0)), state.restore, resp.hovered() || resp.has_focus(), accent);
    p.text(pos2(option.left() + 30.0, option.center().y), Align2::LEFT_CENTER, "Crear antes un punto de restauración (tarda alrededor de un minuto)", theme::body(14.0), theme::text());
    if resp.clicked() {
        state.restore = !state.restore;
    }

    let area = Rect::from_min_max(pos2(rect.left(), rect.top() + 118.0), rect.max);
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        egui::ScrollArea::vertical().id_salt("revision").auto_shrink([false, false]).show(ui, |ui| {
            let width = ui.available_width() - 12.0;
            for section in Section::ALL {
                let items: Vec<&Item> = view.picked_items().filter(|(s, _)| *s == section).map(|(_, i)| i).collect();
                if items.is_empty() {
                    continue;
                }
                let cols = if width > 860.0 { 2 } else { 1 };
                let col_w = width / cols as f32;
                let (block, _) = ui.allocate_exact_size(vec2(width, 34.0 + items.len().div_ceil(cols) as f32 * 26.0 + 10.0), Sense::hover());
                let p = ui.painter();
                p.text(pos2(block.left(), block.top() + 14.0), Align2::LEFT_CENTER, format!("{} · {}", section.label(), items.len()), theme::bold(15.0), accent);
                p.hline(block.left()..=block.right(), block.top() + 30.0, Stroke::new(1.0, theme::line()));
                for (i, item) in items.iter().enumerate() {
                    let at = pos2(block.left() + (i % cols) as f32 * col_w, block.top() + 46.0 + (i / cols) as f32 * 26.0);
                    components::dot(p, pos2(at.x + 6.0, at.y), 2.5, if item.caution { theme::WARN } else { accent });
                    let size = if item.size > 0 { p.text(pos2(at.x + col_w - 24.0, at.y), Align2::RIGHT_CENTER, fmt_bytes(item.size as u64), theme::body(12.5), theme::text_dim()).width() } else { 0.0 };
                    components::text_fit(p, pos2(at.x + 20.0, at.y), Align2::LEFT_CENTER, col_w - size - 56.0, &item.name, theme::body(13.5), theme::text());
                }
            }
        });
    });
}

fn running(ui: &mut egui::Ui, shared: &Arc<Shared>, rect: Rect, accent: Color32) {
    let p = ui.painter().clone();
    let view = shared.optimize.lock();
    let progress = &view.progress;
    let title = match view.phase {
        Phase::Asking => "Windows está pidiendo permiso".to_string(),
        _ if progress.name.is_empty() => "Empezando…".into(),
        _ => progress.name.clone(),
    };
    components::text_fit(&p, pos2(rect.left(), rect.top() + 16.0), Align2::LEFT_CENTER, rect.width(), &title, theme::display(26.0), theme::text());
    let done = if progress.total > 0 { progress.step.saturating_sub(1) as f32 / progress.total as f32 } else { 0.0 };
    let done = ui.ctx().animate_value_with_time(ui.scope_id().with("avance"), done, theme::secs(0.4));
    components::meter(&p, Rect::from_min_size(pos2(rect.left(), rect.top() + 42.0), vec2(rect.width(), 8.0)), done, accent);
    let log = Rect::from_min_max(pos2(rect.left(), rect.top() + 72.0), rect.max);
    if progress.log.is_empty() {
        let text = if view.phase == Phase::Asking { "Si no ves el aviso, mira en la barra: puede estar parpadeando." } else { "Preparando las herramientas…" };
        p.text(pos2(log.left(), log.top() + 12.0), Align2::LEFT_CENTER, text, theme::body(14.0), theme::text_dim());
    }
    // Lo último, arriba: es lo que está pasando.
    let fit = (log.height() / 24.0) as usize;
    for (i, (level, text)) in progress.log.iter().rev().take(fit).enumerate() {
        let y = log.top() + 12.0 + i as f32 * 24.0;
        let color = match level {
            Level::Good => theme::OK,
            Level::Warn => theme::WARN,
            Level::Info => theme::text_faint(),
        };
        let fade = 1.0 - 0.75 * i as f32 / fit.max(1) as f32;
        p.circle_filled(pos2(log.left() + 5.0, y), 3.0, theme::alpha(color, fade));
        components::text_fit(&p, pos2(log.left() + 20.0, y), Align2::LEFT_CENTER, log.width() - 20.0, text, theme::body(13.5), theme::alpha(theme::text(), fade));
    }
}

fn history(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut OptimizeUi, rect: Rect, accent: Color32) {
    let view = shared.optimize.lock();
    let p = ui.painter().clone();
    if view.history.is_empty() {
        components::text_block(&p, pos2(rect.left() + 2.0, rect.top() + 4.0), rect.width(), 3, "Todavía no se ha cambiado nada desde aquí. Lo que apliques aparecerá en esta lista y podrás deshacerlo.", theme::body(14.0), theme::text_dim(), Align::Min);
        return;
    }
    components::text_fit(&p, pos2(rect.left() + 2.0, rect.top() + 10.0), Align2::LEFT_CENTER, rect.width(), "Lo que se ha cambiado, lo más reciente primero. Marca lo que quieras devolver a como estaba.", theme::body(13.0), theme::text_dim());
    let area = Rect::from_min_max(pos2(rect.left(), rect.top() + 30.0), rect.max);
    let enabled = view.phase == Phase::Ready;
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        egui::ScrollArea::vertical().id_salt("historial").auto_shrink([false, false]).show_rows(ui, ROW_H, view.history.len(), |ui, range| {
            for i in range {
                let past = &view.history[i];
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 12.0, ROW_H), Sense::hover());
                let can = enabled && past.back > 0;
                let resp = ui.interact(rect, ui.scope_id().with(("pasado", i)), if can { Sense::click() } else { Sense::hover() });
                let key = past.keys.first().cloned().unwrap_or_default();
                let on = state.undo.contains(&key);
                resp.widget_info(|| egui::WidgetInfo::selected(Role::CheckBox, can, on, format!("Deshacer {}, {}", past.name, past.when)));
                let hot = can && (resp.hovered() || resp.has_focus());
                let p = ui.painter();
                let edge = if hot { accent } else if on { theme::alpha(accent, 0.45) } else { theme::line() };
                p.rect(rect, theme::radius(9.0), theme::alpha(theme::panel(), theme::panel_opacity(0.6)), Stroke::new(1.0, edge), StrokeKind::Inside);
                if past.back > 0 {
                    check(p, Rect::from_center_size(pos2(rect.left() + 23.0, rect.center().y), vec2(18.0, 18.0)), on, hot, accent);
                }
                let note = match past.back as usize {
                    0 => "No se puede deshacer".to_string(),
                    n if n < past.keys.len() => format!("Se deshacen {n} de {}", past.keys.len()),
                    n => plural(n, "cambio", "cambios"),
                };
                let right = p.text(pos2(rect.right() - 14.0, rect.center().y), Align2::RIGHT_CENTER, note, theme::body(12.5), theme::text_dim());
                let w = right.left() - rect.left() - 58.0;
                components::text_fit(p, pos2(rect.left() + 44.0, rect.top() + 18.0), Align2::LEFT_CENTER, w, &past.name, theme::bold(14.0), theme::text());
                components::text_fit(p, pos2(rect.left() + 44.0, rect.top() + 36.0), Align2::LEFT_CENTER, w, &format!("{} · {}", past.section, past.when), theme::body(12.0), theme::text_dim());
                if resp.clicked() && !state.undo.remove(&key) {
                    state.undo.insert(key);
                }
            }
        });
    });
}
