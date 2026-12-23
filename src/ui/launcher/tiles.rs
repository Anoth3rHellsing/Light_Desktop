//! Las aplicaciones como azulejos y los resultados de una búsqueda.

use super::*;

pub(super) const TILE: egui::Vec2 = vec2(128.0, 118.0);
pub(super) const TILE_GAP: f32 = 10.0;

/// Lo que hace falta de una app para dibujar su tesela, copiado fuera del candado del catálogo.
#[derive(Clone)]
pub(super) struct Tile {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) icon_key: String,
    pub(super) category: &'static str,
    pub(super) source: Source,
    pub(super) target: String,
    pub(super) launches: u32,
    pub(super) favorite: bool,
    pub(super) pinned: bool,
    pub(super) hidden: bool,
    pub(super) search_key: String,
    /// En modo shell: por qué no se abre.
    pub(super) blocked: Option<&'static str>,
}

pub(super) fn collect_tiles(shared: &Shared, cfg: &Config) -> Vec<Tile> {
    let catalog = shared.catalog.read();
    catalog
        .apps
        .iter()
        .map(|a| Tile {
            id: a.id.clone(),
            name: a.name.clone(),
            icon_key: a.icon_key.clone(),
            category: apps::category(a.category(&cfg.apps)).id,
            source: a.source,
            target: a.target.clone(),
            launches: cfg.apps.launches.get(&a.id).copied().unwrap_or(0),
            favorite: cfg.apps.favorites.contains(&a.id),
            pinned: cfg.apps.pinned.contains(&a.id),
            hidden: !a.visible(&cfg.apps),
            search_key: a.search_key.clone(),
            blocked: a.without_explorer().filter(|_| crate::platform::is_shell()),
        })
        .collect()
}

/// Las aplicaciones que encajan, de mejor a peor y, a igualdad, la que más se abre. Los parecidos
/// solo cuentan si no hay ningún acierto.
pub(super) fn found<'a>(tiles: impl Iterator<Item = &'a Tile> + Clone, query: &str) -> Vec<&'a Tile> {
    let rank = |score: fn(&str, &str) -> u32| {
        let mut list: Vec<(u32, &Tile)> = tiles.clone().map(|t| (score(&t.search_key, query), t)).filter(|(score, _)| *score > 0).collect();
        list.sort_by(|(a, x), (b, y)| b.cmp(a).then(y.launches.cmp(&x.launches)).then_with(|| x.search_key.cmp(&y.search_key)));
        list
    };
    let mut list = rank(apps::key_score);
    if list.is_empty() {
        list = rank(apps::close_score);
    }
    list.into_iter().map(|(_, tile)| tile).collect()
}

/// Un resultado que no es una aplicación: ajuste, archivo, reciente o algo que ejecutar.
pub(super) fn search_row(ui: &mut egui::Ui, hit: &search::Hit, id: egui::Id, first: bool, width: f32, accent: Color32) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    if !ui.is_rect_visible(rect) && !focused {
        return false;
    }
    let resp = ui.interact(rect, id, Sense::click());
    named(&resp, Role::Button, format!("{}, {}", hit.title, hit.kind.label()));
    let p = ui.painter().clone();
    components::surface(&p, rect, 6.0, components::State::of(&resp).selected(first), accent);
    let icon = match hit.kind {
        search::Kind::Run => Icon::ChevronRight,
        search::Kind::Power => Icon::Power,
        search::Kind::Own | search::Kind::Setting => Icon::Sliders,
        search::Kind::Folder => Icon::Folder,
        search::Kind::Recent | search::Kind::File => Icon::File,
    };
    let color = if resp.hovered() || focused || first { accent } else { theme::text_dim() };
    components::icon(&p, icon, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(15.0, 15.0)), color);
    let kind = p.text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, hit.kind.label(), theme::body(12.0), theme::text_dim());
    let x = rect.left() + 42.0;
    let w = kind.left() - 16.0 - x;
    if hit.detail.is_empty() {
        components::text_block(&p, pos2(x, rect.center().y - 9.0), w, 1, &hit.title, theme::body(13.5), theme::text(), Align::Min);
    } else {
        components::text_block(&p, pos2(x, rect.top() + 4.0), w, 1, &hit.title, theme::body(13.5), theme::text(), Align::Min);
        components::text_block(&p, pos2(x, rect.top() + 22.0), w, 1, &hit.detail, theme::body(11.0), theme::text_dim(), Align::Min);
    }
    resp.clicked()
}

/// El resultado de una cuenta, en grande. Pulsarlo lo copia.
pub(super) fn answer_row(ui: &mut egui::Ui, answer: &calc::Answer, id: egui::Id, copied: bool, first: bool, width: f32, accent: Color32) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 68.0), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click());
    named(&resp, Role::Button, format!("{} es {}. {}", answer.note, answer.value, if copied { "Copiado" } else { "Copiar" }));
    let p = ui.painter().clone();
    components::surface(&p, rect, 10.0, components::State::of(&resp).selected(first), accent);
    let hint = if copied { "Copiado" } else if first { "Intro copia" } else { "Copiar" };
    let hint = p.text(pos2(rect.right() - 16.0, rect.center().y), Align2::RIGHT_CENTER, hint, theme::body(12.5), if copied { theme::text() } else { theme::text_dim() });
    if copied {
        components::icon(&p, Icon::Check, Rect::from_center_size(pos2(hint.left() - 13.0, hint.center().y), vec2(11.0, 11.0)), theme::OK);
    }
    let (x, w) = (rect.left() + 18.0, hint.left() - rect.left() - 54.0);
    components::text_fit(&p, pos2(x, rect.top() + 17.0), Align2::LEFT_CENTER, w, &format!("{} =", answer.note), theme::body(12.5), theme::text_dim());
    components::text_fit(&p, pos2(x, rect.top() + 43.0), Align2::LEFT_CENTER, w, &answer.value, theme::display(28.0), theme::text());
    resp.clicked()
}

pub(super) fn open_first(ctx: &egui::Context, shared: &Arc<Shared>, state: &mut LauncherUi, first: First) {
    match first {
        First::Answer(answer) => {
            ctx.copy_text(answer.copy.clone());
            state.answer_copied = Some((answer.copy, Instant::now()));
            ctx.request_repaint();
        }
        First::App(id) => {
            shared.launch_app(&id);
        }
        First::Hit(hit) => open_hit(shared, state, &hit),
    }
}

pub(super) fn open_hit(shared: &Arc<Shared>, state: &mut LauncherUi, hit: &search::Hit) {
    if hit.kind == search::Kind::Power {
        // No se hace desde aquí: se abre el menú con esa fila lista, que pide mantener pulsado.
        state.power_focus = crate::platform::PowerAction::ALL.into_iter().map(|action| action.id()).find(|id| *id == hit.target);
        state.power_open = true;
        shared.repaint_all();
    } else if hit.kind == search::Kind::Own {
        if let Some(section) = crate::ui::settings::Section::ALL.into_iter().find(|s| s.label() == hit.target) {
            state.settings = section;
            state.system_message = None;
        }
        // Escape desde Ajustes vuelve a donde se empezó a buscar.
        state.search.clear();
        let from = state.searched_from.take().unwrap_or(Tab::Library);
        state.jump(shared, from, Tab::Settings);
        shared.repaint_all();
    } else if search::open(hit) {
        shared.close_launcher();
    } else {
        shared.toast("No se pudo abrir", &hit.title, crate::widgets::ToastLevel::Error, 6, None);
    }
}

/// Tesela de aplicación: clic abre, clic derecho ordena. `first`: es la que abre Intro.
pub(super) fn app_tile(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, tile: &Tile, id: egui::Id, first: bool, rect: Rect) {
    let p = ui.painter().clone();
    let color = theme::rgb(apps::category(tile.category).color);
    let resp = ui.interact(rect, id, Sense::click());
    named(&resp, Role::Button, [tile.name.as_str(), &marks(tile).join(", ")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "));
    let hovered = resp.hovered();
    let hot = hovered || resp.has_focus() || first;
    let lift = ui.ctx().animate_bool_with_time(resp.id, hot, theme::secs(0.10));

    // Con el ratón encima se levanta y se inclina hacia él; el icono, que está más cerca, se mueve más.
    let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|_| hovered && theme::motion());
    let lean = pointer.map_or(egui::Vec2::ZERO, |at| ((at - rect.center()) / (rect.size() / 2.0)).clamp(-egui::Vec2::splat(1.0), egui::Vec2::splat(1.0))) * lift;
    let fill = theme::alpha(theme::mix(theme::panel(), color, 0.14 * lift), theme::panel_opacity(0.62 + 0.30 * lift));
    let edge = Stroke::new(1.0, theme::mix(theme::panel_hi(), color, lift));
    if lift > 0.01 && theme::motion() {
        solid::halo(&p, rect.center_bottom() + vec2(0.0, 2.0), rect.width() * 0.62, 0.20, color, 0.30 * lift);
        components::tilted_card(&p, rect.translate(vec2(0.0, -4.0 * lift)), 10.0, lean, fill, edge);
    } else {
        p.rect(rect, theme::radius(10.0), fill, edge, StrokeKind::Inside);
        components::gloss(&p, rect, 10.0, 0.7);
    }
    let rect = rect.translate(vec2(-2.0 * lean.x, -4.0 * lift - 2.0 * lean.y));
    let icon_rect = Rect::from_center_size(pos2(rect.center().x - 4.0 * lean.x, rect.top() + 40.0 - 2.0 * lift - 3.0 * lean.y), vec2(44.0, 44.0));
    components::app_icon(&p, shared, &tile.icon_key, &tile.name, icon_rect, color);
    let text_color = if tile.hidden || tile.blocked.is_some() { theme::text_faint() } else { theme::text() };
    components::text_block(&p, pos2(rect.left() + 8.0, rect.top() + 72.0), rect.width() - 16.0, 2, &tile.name, theme::body(12.5), text_color, Align::Center);
    if tile.favorite {
        components::icon(&p, Icon::Star, Rect::from_center_size(pos2(rect.right() - 14.0, rect.top() + 14.0), vec2(10.0, 10.0)), theme::text());
    }
    if tile.pinned {
        components::icon(&p, Icon::Pin, Rect::from_center_size(pos2(rect.left() + 14.0, rect.top() + 14.0), vec2(10.0, 10.0)), theme::text_dim());
    }

    if let Some(why) = tile.blocked {
        // Una esquina que no usa ninguna otra marca.
        let at = pos2(rect.right() - 14.0, rect.top() + if tile.favorite { 30.0 } else { 14.0 });
        p.circle(at, 7.0, theme::alpha(theme::WARN, 0.16), Stroke::new(1.0, theme::WARN));
        p.text(at, Align2::CENTER_CENTER, "!", theme::bold(10.5), theme::WARN);
        resp.clone().on_hover_text(why);
    }

    if resp.gained_focus() || (hovered && ui.input(|i| i.pointer.is_moving())) {
        state.inspected = Some(tile.id.clone());
    }
    if resp.clicked() {
        shared.launch_app(&tile.id);
    }
    let id = tile.id.clone();
    jump::context_menu(&resp, shared, &tile.id, |ui, list| {
        ui.set_min_width(210.0);
        if ui.button("Abrir").clicked() {
            shared.launch_app(&id);
            ui.close();
        }
        jump::items(ui, shared, &id, list);
        ui.separator();
        if ui.button(if tile.favorite { "Quitar de favoritas" } else { "Marcar como favorita" }).clicked() {
            shared.update_config(|c| Config::toggle_in(&mut c.apps.favorites, &id));
            ui.close();
        }
        if ui.button(if tile.pinned { "Quitar de la barra" } else { "Fijar en la barra" }).clicked() {
            shared.update_config(|c| Config::toggle_in(&mut c.apps.pinned, &id));
            ui.close();
        }
        ui.menu_button("Mover a…", |ui| {
            for category in CATEGORIES {
                if ui.radio(tile.category == category.id, category.name).clicked() {
                    shared.update_config(|c| {
                        c.apps.overrides.insert(id.clone(), category.id.to_string());
                    });
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui.button(if tile.hidden { "Volver a mostrar" } else { "Ocultar del Director" }).clicked() {
            shared.update_config(|c| {
                if !c.apps.hidden.remove(&id) {
                    c.apps.hidden.insert(id.clone());
                }
            });
            ui.close();
        }
    });
}

pub(super) fn marks(tile: &Tile) -> Vec<&'static str> {
    [(tile.favorite, "favorita"), (tile.pinned, "fijada en la barra"), (tile.hidden, "oculta")].into_iter().filter_map(|(on, name)| on.then_some(name)).collect()
}

pub(super) fn per_row(width: f32) -> usize {
    ((width + TILE_GAP) / (TILE.x + TILE_GAP)).floor().max(1.0) as usize
}

/// Teselas en `lines` filas como mucho. `row` distingue la misma app en dos sitios.
pub(super) fn tile_rows(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, row: &str, tiles: &[&Tile], origin: Pos2, width: f32, lines: usize) {
    let fit = per_row(width);
    for (i, tile) in tiles.iter().take(fit * lines).enumerate() {
        let at = vec2((i % fit) as f32 * (TILE.x + TILE_GAP), (i / fit) as f32 * (TILE.y + TILE_GAP));
        let id = ui.scope_id().with(("tile", row, &tile.id));
        state.entry.get_or_insert(id);
        app_tile(ui, shared, state, tile, id, false, Rect::from_min_size(origin + at, TILE));
    }
}
