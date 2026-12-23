//! La pestaña Biblioteca: todas las aplicaciones y la ficha de la elegida.

use super::*;

pub(super) fn tab_library(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, content: Rect, accent: Color32, tiles: &[Tile]) {
    let p = ui.painter().clone();
    let rail_w = 226.0;
    let inspector_w = if content.width() >= 1150.0 { 290.0 } else { 0.0 };
    let rail = Rect::from_min_size(content.min, vec2(rail_w, content.height()));
    let grid_area = Rect::from_min_max(
        pos2(rail.right() + 26.0, content.top()),
        pos2(content.right() - if inspector_w > 0.0 { inspector_w + 26.0 } else { 0.0 }, content.bottom()),
    );

    let query = normalize(&state.search);
    let searching = !query.is_empty();
    let show_hidden = state.show_hidden;
    let current = state.category;
    let shown = |t: &Tile| show_hidden || !t.hidden;

    // --- Carril de categorías ---
    components::panel(&p, rail, 0.55);
    // En una pantalla baja las filas se juntan antes que pisarse.
    let step = ((rail.height() - 104.0) / CATEGORIES.len() as f32).clamp(26.0, 38.0);
    let mut y = rail.top() + 12.0;
    let rail_item = |ui: &mut egui::Ui, id: Option<&'static str>, name: &str, color: Color32, count: usize, y: f32| -> bool {
        let rect = Rect::from_min_size(pos2(rail.left() + 8.0, y), vec2(rail_w - 16.0, step - 2.0));
        let resp = ui.interact(rect, ui.scope_id().with(("rail", id.unwrap_or("all"))), Sense::click());
        let selected = !searching && current == id;
        resp.widget_info(|| egui::WidgetInfo::selected(Role::Button, true, selected, format!("{name}, {}", app_count(count))));
        let text_color = components::surface(&p, rect, 6.0, components::State::of(&resp).selected(selected), color);
        let at = pos2(rect.left() + 20.0, rect.center().y);
        match id {
            Some(id) => solid::draw(&p, solid::of_category(id), &solid::Look { center: at, radius: 9.5, turn: solid::Turn::new(0.6, 0.45), color, alpha: 1.0 }),
            None => components::icon(&p, Icon::Logo, Rect::from_center_size(at, vec2(15.0, 15.0)), color),
        }
        p.text(pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, name, theme::body(14.0), text_color);
        p.text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, count.to_string(), theme::body(12.0), theme::text_faint());
        resp.clicked()
    };

    let total = tiles.iter().filter(|t| shown(t)).count();
    // Elegir una categoría ya es estar aquí: Escape no deshace una búsqueda que se ha dejado atrás.
    let choose = |state: &mut LauncherUi, category| {
        state.category = category;
        state.search.clear();
        state.searched_from = None;
    };
    if rail_item(ui, None, "Todas", theme::text_dim(), total, y) {
        choose(state, None);
    }
    y += 40.0;
    p.hline((rail.left() + 16.0)..=(rail.right() - 16.0), y, Stroke::new(1.0, theme::line()));
    y += 6.0;
    for category in CATEGORIES {
        let count = tiles.iter().filter(|t| shown(t) && t.category == category.id).count();
        if rail_item(ui, Some(category.id), category.name, theme::rgb(category.color), count, y) {
            choose(state, Some(category.id));
        }
        y += step;
    }
    let hidden_count = tiles.iter().filter(|t| t.hidden).count();
    if hidden_count > 0 {
        let rect = Rect::from_min_max(pos2(rail.left() + 16.0, rail.bottom() - 40.0), pos2(rail.right() - 12.0, rail.bottom() - 10.0));
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.checkbox(&mut state.show_hidden, format!("Mostrar ocultas ({hidden_count})"));
        });
    }

    // --- Resultados ---
    let candidates = tiles.iter().filter(|t| shown(t));
    let list: Vec<&Tile> = if searching { found(candidates, &query) } else { candidates.filter(|t| state.category.map_or(true, |c| t.category == c)).collect() };
    let answer = if searching { calc::answer(&state.search) } else { None };
    // Archivos, ajustes y recientes: llegan un momento después que las aplicaciones.
    let (hits, busy) = if searching {
        shared.search_for(&state.search);
        let view = shared.search.lock();
        (view.hits.clone(), view.busy)
    } else {
        (Vec::new(), false)
    };
    state.first_result = if searching {
        answer.clone().map(First::Answer).or_else(|| list.first().map(|t| First::App(t.id.clone()))).or_else(|| hits.first().cloned().map(First::Hit))
    } else {
        None
    };
    // Mientras se escribe, lo que abre Intro se ve señalado; con el teclado en otra cosa, no.
    let in_search = searching && ui.memory(|m| m.has_focus(search_id()));
    if in_search {
        state.inspected = if let Some(First::App(id)) = &state.first_result { Some(id.clone()) } else { None };
    }

    let count = list.len() + hits.len() + answer.is_some() as usize;
    let (title, subtitle) = if searching {
        let what = match &state.first_result {
            _ if count == 0 => String::new(),
            Some(First::Answer(_)) => "Intro copia el resultado".to_string(),
            _ => format!("{}{}", if count == 1 { "1 resultado".to_string() } else { format!("{count} resultados") }, if in_search { " · Intro abre el primero" } else { "" }),
        };
        (format!("“{}”", state.search.trim()), what)
    } else {
        match state.category {
            Some(id) => (apps::category(id).name.to_string(), format!("{} · {}", app_count(count), apps::category(id).tagline)),
            None => ("Todas las aplicaciones".to_string(), app_count(count)),
        }
    };
    let title_rect = components::text_fit(&p, pos2(grid_area.left(), grid_area.top() + 16.0), Align2::LEFT_CENTER, grid_area.width() * 0.62, &title, theme::display(26.0), theme::text());
    components::text_fit(&p, pos2(title_rect.right() + 14.0, grid_area.top() + 20.0), Align2::LEFT_CENTER, grid_area.right() - title_rect.right() - 14.0, &subtitle, theme::body(12.5), theme::text_dim());

    if in_search {
        // El foco no sale del buscador: quien no ve la pantalla necesita oír qué ha salido.
        let first = match &state.first_result {
            Some(First::Answer(a)) => a.value.clone(),
            Some(First::App(id)) => tiles.iter().find(|t| t.id == *id).map(|t| t.name.clone()).unwrap_or_default(),
            Some(First::Hit(hit)) => hit.title.clone(),
            None if busy => String::new(),
            None => "Nada coincide".to_string(),
        };
        let told = ui.interact(title_rect, ui.scope_id().with("resultado"), Sense::hover());
        named(&told, Role::Status, if subtitle.is_empty() { first } else { format!("{first}. {subtitle}") });
        ui.ctx().accesskit_node_builder(told.id, |node| node.set_live(egui::accesskit::Live::Polite));
    }

    let scroll_rect = Rect::from_min_max(pos2(grid_area.left(), grid_area.top() + 46.0), grid_area.max);
    if count == 0 {
        let scanning = shared.catalog.read().scanning;
        let message = if scanning {
            "Leyendo las aplicaciones del equipo…"
        } else if busy {
            "Buscando…"
        } else if searching {
            "Nada coincide con la búsqueda. Aquí se buscan aplicaciones, archivos y ajustes, y también se hacen cuentas: 12*7, 15% de 80, 10 km a millas."
        } else {
            "Esta categoría está vacía. Para traer una aplicación aquí: clic derecho sobre ella › Mover a…"
        };
        components::text_block(&p, pos2(scroll_rect.left(), scroll_rect.top() + 14.0), scroll_rect.width().min(560.0), 3, message, theme::body(14.0), theme::text_dim(), Align::Min);
    } else {
        ui.scope_builder(UiBuilder::new().max_rect(scroll_rect), |ui| {
            // Cada búsqueda y cada categoría empieza arriba del todo.
            egui::ScrollArea::vertical().id_salt(("biblioteca", &query, state.category)).auto_shrink([false, false]).show(ui, |ui| {
                let width = ui.available_width() - 12.0;
                let cols = per_row(width);
                // Las columnas se reparten el ancho sobrante para no dejar un hueco a la derecha.
                let tile_w = (width - TILE_GAP * (cols as f32 - 1.0)) / cols as f32;
                let rows = list.len().div_ceil(cols);
                let base = ui.scope_id();
                let focused = ui.memory(|m| m.focused());
                // Aire arriba: la primera fila también se levanta.
                ui.add_space(8.0);
                if let Some(answer) = &answer {
                    let id = base.with("cuenta");
                    state.entry.get_or_insert(id);
                    let copied = state.answer_copied.as_ref().is_some_and(|(text, at)| *text == answer.copy && at.elapsed() < Duration::from_secs(3));
                    if answer_row(ui, answer, id, copied, in_search, width, accent) {
                        open_first(ui.ctx(), shared, state, First::Answer(answer.clone()));
                    }
                    ui.add_space(14.0);
                }
                let (area, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (TILE.y + TILE_GAP)), Sense::hover());
                let ids: Vec<egui::Id> = list.iter().map(|t| base.with(("tile", &t.id))).collect();
                for (i, tile) in list.iter().enumerate() {
                    let rect = Rect::from_min_size(
                        pos2(area.left() + (i % cols) as f32 * (tile_w + TILE_GAP), area.top() + (i / cols) as f32 * (TILE.y + TILE_GAP)),
                        vec2(tile_w, TILE.y),
                    );
                    // Lo que tiene el foco existe aunque aún no se vea: se está trayendo a la vista.
                    if ui.is_rect_visible(rect) || focused == Some(ids[i]) {
                        app_tile(ui, shared, state, tile, ids[i], i == 0 && in_search && answer.is_none(), rect);
                    }
                }
                state.entry = state.entry.or(ids.first().copied());
                state.grids.push(Grid { ids, cols });
                if !hits.is_empty() {
                    ui.add_space(if rows > 0 { 14.0 } else { 0.0 });
                    let (head, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
                    components::caps(ui.painter(), head.left_center(), Align2::LEFT_CENTER, "En el equipo", 10.5, theme::text_dim());
                    let ids: Vec<egui::Id> = (0..hits.len()).map(|i| base.with(("hit", i))).collect();
                    for (i, hit) in hits.iter().enumerate() {
                        let first = i == 0 && in_search && answer.is_none() && list.is_empty();
                        if search_row(ui, hit, ids[i], first, width, accent) {
                            open_hit(shared, state, hit);
                        }
                    }
                    state.entry = state.entry.or(ids.first().copied());
                    state.grids.push(Grid { ids, cols: 1 });
                }
                if busy {
                    ui.add_space(8.0);
                    note(ui, "Buscando en los archivos…");
                }
                keys::follow(ui);
            });
        });
    }

    // --- Ficha de la app señalada ---
    if inspector_w > 0.0 {
        let rect = Rect::from_min_max(pos2(content.right() - inspector_w, content.top()), content.max);
        components::panel(&p, rect, 0.55);
        let x = rect.left() + 20.0;
        let w = inspector_w - 40.0;
        match state.inspected.as_ref().and_then(|id| tiles.iter().find(|t| &t.id == id)) {
            None => {
                components::caps(&p, pos2(x, rect.top() + 26.0), Align2::LEFT_CENTER, "Ficha", 10.5, theme::text_dim());
                components::text_block(&p, pos2(x, rect.top() + 48.0), w, 4, "Señala una aplicación, con el ratón o con las flechas, para ver de dónde sale y cómo está clasificada.", theme::body(13.0), theme::text_faint(), Align::Min);
            }
            Some(tile) => {
                let category = apps::category(tile.category);
                let color = theme::rgb(category.color);
                components::app_icon(&p, shared, &tile.icon_key, &tile.name, Rect::from_min_size(pos2(x, rect.top() + 24.0), vec2(64.0, 64.0)), color);
                let mut y = rect.top() + 104.0;
                y += components::text_block(&p, pos2(x, y), w, 3, &tile.name, theme::display(21.0), theme::text(), Align::Min) + 10.0;

                let chip = p.layout_no_wrap(category.name.to_uppercase(), theme::display(10.5), color);
                let chip_rect = Rect::from_min_size(pos2(x, y), chip.size() + vec2(18.0, 10.0));
                p.rect(chip_rect, theme::radius(5.0), theme::alpha(color, 0.14), Stroke::new(1.0, theme::alpha(color, 0.5)), StrokeKind::Inside);
                p.galley(chip_rect.min + vec2(9.0, 5.0), chip, color);
                y += chip_rect.height() + 18.0;

                let row = |label: &str, value: &str, rows: usize, y: &mut f32| {
                    components::caps(&p, pos2(x, *y + 6.0), Align2::LEFT_CENTER, label, 9.0, theme::text_faint());
                    *y += 18.0;
                    *y += components::text_block(&p, pos2(x, *y), w, rows, value, theme::body(12.5), theme::text_dim(), Align::Min) + 12.0;
                };
                row("Origen", tile.source.label(), 1, &mut y);
                row("Veces abierta", &tile.launches.to_string(), 1, &mut y);
                if !tile.target.is_empty() {
                    // Los juegos de Steam y Epic se abren por su tienda: lo que se conoce es su carpeta.
                    let label = if tile.target.to_lowercase().ends_with(".exe") { "Ejecutable" } else { "Ubicación" };
                    row(label, &tile.target, 4, &mut y);
                }
                if let Some(why) = tile.blocked {
                    row("En modo shell", why, 4, &mut y);
                }
                let marks = marks(tile);
                if !marks.is_empty() {
                    row("Marcas", &marks.join(" · "), 2, &mut y);
                }
                let help = "Clic derecho o la tecla Menú: favorita, fijar, mover u ocultar.";
                components::text_block(&p, pos2(x, rect.bottom() - 46.0), w, 2, help, theme::body(12.0), theme::text_faint(), Align::Min);
            }
        }
    }
}

pub(super) fn app_count(n: usize) -> String {
    if n == 1 { "1 aplicación".to_string() } else { format!("{n} aplicaciones") }
}
