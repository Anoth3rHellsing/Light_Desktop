//! La pestaña Director: las categorías y, debajo, lo que se usa y los widgets.

use super::*;

/// Las categorías como un escenario: nueve sólidos de cristal en arco, cada uno con su forma.
/// El conjunto se mueve un poco con el ratón, y el que se señala se adelanta y gira.
fn category_stage(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, rect: Rect, accent: Color32, tiles: &[Tile]) {
    let p = ui.painter().clone();
    let time = if theme::motion() { state.time as f32 } else { 0.0 };
    // Hacia dónde mira la cámara, con inercia.
    let aim = match ui.input(|i| i.pointer.hover_pos()) {
        Some(at) if theme::motion() => ((at.x - rect.center().x) / rect.width()).clamp(-0.6, 0.6),
        _ => 0.0,
    };
    let look = ui.ctx().animate_value_with_time(ui.scope_id().with("camara"), aim, theme::secs(0.5));

    let n = CATEGORIES.len();
    let slot = rect.width() / n as f32;
    let radius = (slot * 0.41).min(rect.height() * 0.21);
    let floor = rect.bottom() - 62.0;
    // Dónde cae cada uno: el centro, cerca; los extremos, más al fondo.
    let place = |i: f32| {
        let t = (i - (n as f32 - 1.0) / 2.0) / ((n as f32 - 1.0) / 2.0);
        let depth = t * t;
        (pos2(rect.center().x + t * (rect.width() - slot) / 2.0 - look * 26.0 * (1.0 - depth), floor - depth * rect.height() * 0.13), 1.0 - 0.26 * depth)
    };
    // El riel de luz por el que están colocados.
    let rail: Vec<Pos2> = (0..=48).map(|k| place(k as f32 / 48.0 * (n as f32 - 1.0)).0).collect();
    p.add(egui::Shape::line(rail.clone(), Stroke::new(5.0, theme::alpha(accent, 0.05))));
    p.add(egui::Shape::line(rail, Stroke::new(1.0, theme::alpha(accent, 0.30))));

    let hits: Vec<egui::Response> = CATEGORIES
        .iter()
        .enumerate()
        .map(|(i, category)| {
            let area = Rect::from_min_max(pos2(rect.left() + i as f32 * slot, rect.top() + 18.0), pos2(rect.left() + (i as f32 + 1.0) * slot, rect.bottom()));
            let resp = ui.interact(area, ui.scope_id().with(("node", category.id)), Sense::click());
            named(&resp, Role::Button, format!("Categoría {}", category.name));
            resp
        })
        .collect();
    let lifts: Vec<f32> = hits.iter().map(|r| ui.ctx().animate_bool_with_time(r.id, r.hovered() || r.has_focus(), theme::secs(0.22))).collect();
    let busiest = lifts.iter().copied().fold(0.0, f32::max);

    // De fuera adentro: los del centro están más cerca y van encima.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|i| std::cmp::Reverse((*i as i32 * 2 - n as i32 + 1).abs()));
    for i in order {
        let (category, resp, lift) = (&CATEGORIES[i], &hits[i], lifts[i]);
        let color = theme::rgb(category.color);
        let count = tiles.iter().filter(|t| !t.hidden && t.category == category.id).count();
        let (foot, scale) = place(i as f32);
        let r = radius * scale * (1.0 + 0.16 * lift);
        let shown = if count == 0 { 0.40 } else { 1.0 } * (1.0 - 0.35 * (busiest - lift).max(0.0));
        let bob = (time * 0.8 + i as f32 * 1.7).sin() * 2.5;
        let center = pos2(foot.x, foot.y - r - 16.0 - 12.0 * lift + bob);
        solid::halo(&p, foot, r * 1.25, 0.24, color, (0.26 + 0.34 * lift) * shown);
        if lift > 0.01 {
            solid::halo(&p, center, r * 1.9, 1.0, color, 0.16 * lift);
        }
        let turn = solid::Turn::new(0.5 + i as f32 * 0.7 + time * 0.28 + lift * 1.6, 0.36 + 0.10 * lift);
        solid::draw(&p, solid::of_category(category.id), &solid::Look { center, radius: r, turn, color, alpha: shown });

        let text = theme::mix(theme::text_dim(), theme::text(), 0.55 + 0.45 * lift);
        components::text_fit(&p, pos2(foot.x, rect.bottom() - 32.0), Align2::CENTER_CENTER, slot - 6.0, category.name, theme::bold(14.0), theme::alpha(text, shown.max(0.75)));
        let label = if count == 1 { "1 app".to_string() } else { format!("{count} apps") };
        p.text(pos2(foot.x, rect.bottom() - 13.0), Align2::CENTER_CENTER, label, theme::body(12.0), theme::text_faint());
        if resp.clicked() {
            state.jump(shared, Tab::Director, Tab::Library);
            state.category = Some(category.id);
        }
    }

    section_title(&p, pos2(rect.left(), rect.top() + 8.0), "Categorías", accent);
    if let Some(i) = lifts.iter().position(|l| *l > 0.5) {
        p.text(pos2(rect.right(), rect.top() + 8.0), Align2::RIGHT_CENTER, CATEGORIES[i].tagline, theme::body(13.0), theme::alpha(theme::text_dim(), lifts[i]));
    }
}

pub(super) fn tab_director(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, cfg: &Config, content: Rect, accent: Color32, tiles: &[Tile]) {
    let p = ui.painter().clone();
    let side_w = if content.width() >= 1180.0 { desktop::WIDGET_W } else { 0.0 };
    let main = Rect::from_min_max(content.min, pos2(content.right() - if side_w > 0.0 { side_w + 28.0 } else { 0.0 }, content.bottom()));

    let stage_h = (main.height() * 0.40).clamp(180.0, 370.0);
    category_stage(ui, shared, state, Rect::from_min_size(main.min, vec2(main.width(), stage_h)), accent, tiles);

    // Favoritas/fijadas y recientes.
    let mut y = main.top() + stage_h + 22.0;
    let visible: Vec<&Tile> = tiles.iter().filter(|t| !t.hidden).collect();
    let mut favorites: Vec<&Tile> = visible.iter().copied().filter(|t| t.favorite || t.pinned).collect();
    favorites.sort_by_key(|t| std::cmp::Reverse(t.launches));
    let recent: Vec<&Tile> = cfg.apps.recent.iter().filter_map(|id| visible.iter().copied().find(|t| &t.id == id)).collect();
    let mut most_used: Vec<&Tile> = visible.iter().copied().filter(|t| t.launches > 0).collect();
    most_used.sort_by_key(|t| std::cmp::Reverse(t.launches));

    const ROW_H: f32 = TILE.y + 48.0;
    let mut suggested: Vec<&Tile> = Vec::new();
    let mut rows: Vec<(&str, &[&Tile])> = [("Favoritas y fijadas", &favorites), ("Recientes", &recent), ("Más usadas", &most_used)].into_iter().filter(|(_, list)| !list.is_empty()).map(|(title, list)| (title, &list[..])).collect();
    let fresh = rows.is_empty();
    if fresh {
        // Sin historial todavía: una app de cada categoría, por turnos, para que haya por dónde empezar.
        for round in 0..4 {
            for category in CATEGORIES.iter().filter(|c| c.id != "other" && c.id != "system") {
                suggested.extend(visible.iter().copied().filter(|t| t.category == category.id).nth(round));
            }
        }
        if !suggested.is_empty() {
            rows.push(("Para empezar", &suggested));
        }
    }
    let fit = per_row(main.width());
    // Lo que sobra de alto se reparte: lo que no cabe en una fila sigue en la de abajo.
    let mut spare = ((main.bottom() + 4.0 - y - rows.len() as f32 * ROW_H + 18.0) / (TILE.y + TILE_GAP)).floor().max(0.0) as usize;
    for (title, list) in rows {
        if y + 30.0 + TILE.y > main.bottom() + 4.0 {
            break;
        }
        let extra = (list.len().div_ceil(fit) - 1).min(spare).min(2);
        spare -= extra;
        section_title(&p, pos2(main.left(), y + 8.0), title, accent);
        tile_rows(ui, shared, state, title, list, pos2(main.left(), y + 26.0), main.width(), 1 + extra);
        y += ROW_H + extra as f32 * (TILE.y + TILE_GAP);
    }
    if tiles.is_empty() {
        let text = if shared.catalog.read().scanning { "Leyendo las aplicaciones del equipo…" } else { "No se ha encontrado ninguna aplicación. Prueba a buscarlas otra vez en Ajustes › Inicio y actualizaciones." };
        components::text_block(&p, pos2(main.left(), y + 6.0), main.width(), 2, text, theme::body(14.0), theme::text_dim(), Align::Min);
    } else if fresh && y + 20.0 < main.bottom() {
        let text = "Con clic derecho sobre una app puedes marcarla como favorita, fijarla en la barra o cambiarla de categoría.";
        // «Ahora», en una pantalla de pie, va debajo.
        y += components::text_block(&p, pos2(main.left(), y), main.width(), 2, text, theme::body(12.5), theme::text_faint(), Align::Min) + 8.0;
    }

    // "Ahora": lo mismo que en el escritorio, a mano mientras el lanzador lo tapa. A la derecha si hay
    // ancho; en una pantalla de pie, debajo si sobra alto.
    let (left, mut wy, across) = if side_w > 0.0 { (content.right() - side_w, content.top(), 1) } else { (main.left(), y + 6.0, ((main.width() + 14.0) / (desktop::WIDGET_W + 14.0)) as usize) };
    if across == 0 || wy + 240.0 > content.bottom() {
        return;
    }
    section_title(&p, pos2(left, wy + 8.0), "Ahora", accent);
    wy += 28.0;
    let widgets: [(desktop_fn, Tab, &str); 4] = [
        (desktop::w_agents, Tab::Agents, "Agentes"),
        (desktop::w_health, Tab::Device, "Salud del equipo"),
        (desktop::w_system, Tab::Device, "Sistema"),
        (desktop::w_usage, Tab::Device, "Uso de hoy"),
    ];
    let ghost = p.with_clip_rect(Rect::NOTHING);
    let mut columns = vec![wy; across];
    for (i, (draw_widget, tab, name)) in widgets.into_iter().enumerate().skip(!desktop::has_agents(shared) as usize) {
        let h = draw_widget(&ghost, shared, pos2(0.0, 0.0), accent, state.time);
        let col = (0..across).min_by(|a, b| columns[*a].total_cmp(&columns[*b])).unwrap_or(0);
        let at = pos2(left + col as f32 * (desktop::WIDGET_W + 14.0), columns[col]);
        if at.y + h > content.bottom() {
            break;
        }
        draw_widget(&p, shared, at, accent, state.time);
        let rect = Rect::from_min_size(at, vec2(desktop::WIDGET_W, h));
        let resp = ui.interact(rect, ui.scope_id().with(("now", i)), Sense::click());
        named(&resp, Role::Button, format!("{name}: ver más"));
        if resp.hovered() {
            p.rect_stroke(rect, theme::radius(10.0), Stroke::new(1.0, theme::alpha(accent, 0.45)), StrokeKind::Inside);
        }
        if resp.clicked() {
            state.jump(shared, Tab::Director, tab);
        }
        columns[col] += h + 14.0;
    }
}

#[allow(non_camel_case_types)]
type desktop_fn = fn(&Painter, &Shared, Pos2, Color32, f64) -> f32;
