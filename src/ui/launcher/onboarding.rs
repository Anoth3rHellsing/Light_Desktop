//! La primera vez: elegir estilo y repasar cómo han quedado las aplicaciones.

use super::*;

pub(super) fn onboarding(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, full: Rect, accent: Color32, tiles: &[Tile]) {
    let p = ui.painter().clone();
    let modest = shared.modest();
    let height = if modest.is_some() { 560.0f32 } else { 508.0 };
    let card = Rect::from_center_size(full.center(), vec2(620.0f32.min(full.width() - 40.0), height.min(full.height() - 40.0)));
    p.rect(card, theme::radius(14.0), theme::alpha(theme::panel(), 0.94), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
    let x = card.left() + 40.0;
    let w = card.width() - 80.0;

    components::icon(&p, Icon::Logo, Rect::from_min_size(pos2(x, card.top() + 38.0), vec2(26.0, 26.0)), accent);
    components::caps(&p, pos2(x + 40.0, card.top() + 51.0), Align2::LEFT_CENTER, "Bienvenida", 11.0, theme::text_dim());
    p.text(pos2(x, card.top() + 100.0), Align2::LEFT_CENTER, "Tu escritorio, ordenado", theme::display(32.0), theme::text());

    let (scanning, scans) = {
        let c = shared.catalog.read();
        (c.scanning, c.scans)
    };
    let ready = scans > 0 && !scanning;
    let visible = tiles.iter().filter(|t| !t.hidden).count();
    let mut y = card.top() + 136.0;
    if ready {
        let used = CATEGORIES.iter().filter(|c| tiles.iter().any(|t| !t.hidden && t.category == c.id)).count();
        components::text_block(&p, pos2(x, y), w, 2, &format!("He leído las aplicaciones de este equipo: {visible} repartidas en {used} categorías. Las que se instalen después aparecerán solas."), theme::body(14.0), theme::text_dim(), Align::Min);
        y += 52.0;
        // Reparto por categoría en una sola barra segmentada.
        let bar = Rect::from_min_size(pos2(x, y), vec2(w, 8.0));
        let mut cx = bar.left();
        for category in CATEGORIES {
            let count = tiles.iter().filter(|t| !t.hidden && t.category == category.id).count();
            if count == 0 {
                continue;
            }
            let seg = w * count as f32 / visible.max(1) as f32;
            p.rect_filled(Rect::from_min_size(pos2(cx, bar.top()), vec2((seg - 2.0).max(1.0), 8.0)), 2.0, theme::rgb(category.color));
            cx += seg;
        }
        y += 22.0;
        let mut lx = x;
        for category in CATEGORIES {
            let count = tiles.iter().filter(|t| !t.hidden && t.category == category.id).count();
            if count == 0 {
                continue;
            }
            p.circle_filled(pos2(lx + 4.0, y + 7.0), 3.5, theme::rgb(category.color));
            let label = p.text(pos2(lx + 13.0, y + 7.0), Align2::LEFT_CENTER, format!("{} {count}", category.name), theme::body(11.5), theme::text_dim());
            lx = label.right() + 14.0;
            if lx > x + w - 90.0 {
                lx = x;
                y += 20.0;
            }
        }
        y += 34.0;
    } else {
        components::text_block(&p, pos2(x, y), w, 2, "Estoy leyendo las aplicaciones de este equipo para ordenarlas por trabajo, juegos, productividad, IA y demás.", theme::body(14.0), theme::text_dim(), Align::Min);
        y += 56.0;
        // Barra indeterminada mientras dura el escaneo.
        let bar = Rect::from_min_size(pos2(x, y), vec2(w, 6.0));
        p.rect_filled(bar, 3.0, theme::white(0.07));
        let t = (state.time * 0.9).fract() as f32;
        let seg_w = w * 0.28;
        let left = bar.left() + (w + seg_w) * t - seg_w;
        let seg = Rect::from_min_max(pos2(left.max(bar.left()), bar.top()), pos2((left + seg_w).min(bar.right()), bar.bottom()));
        if seg.width() > 0.0 {
            p.rect_filled(seg, 3.0, accent);
        }
        y += 50.0;
    }

    ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_max(pos2(x, y), pos2(x + w, card.bottom() - 84.0))), |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.checkbox(&mut state.onboarding_hide_taskbar, "Sustituir la barra de tareas de Windows por la de LightDesktop");
        ui.horizontal(|ui| {
            ui.label("La barra nueva va");
            ui.selectable_value(&mut state.onboarding_position, BarPosition::Top, "Arriba");
            ui.selectable_value(&mut state.onboarding_position, BarPosition::Bottom, "Abajo");
        });
        ui.checkbox(&mut state.onboarding_autostart, "Instalar en mi perfil e iniciar con Windows");
        // Se ofrece, pero no se marca solo.
        if let Some(why) = &modest {
            ui.checkbox(&mut state.onboarding_low_end, "LowEnd, recomendado aquí: fondo quieto y sin efectos");
            note(ui, &format!("Motivo: {why}."));
        }
        note(ui, "Todo se cambia luego en Ajustes, y ahí mismo se sale o se desinstala. Al salir, Windows recupera su barra.");
    });

    let button = Rect::from_min_size(pos2(card.right() - 40.0 - 170.0, card.bottom() - 70.0), vec2(170.0, 42.0));
    let resp = ui.interact(button, ui.scope_id().with("start"), if ready { Sense::click() } else { Sense::hover() });
    named(&resp, Role::Button, if ready { "Empezar" } else { "Leyendo las aplicaciones del equipo" });
    let fill = if !ready { theme::white(0.06) } else if resp.hovered() || resp.has_focus() { theme::mix(accent, Color32::WHITE, 0.15) } else { accent };
    p.rect_filled(button, theme::radius(8.0), fill);
    p.text(button.center(), Align2::CENTER_CENTER, if ready { "Empezar" } else { "Un momento…" }, theme::bold(14.5), if ready { theme::bg0() } else { theme::text_faint() });
    p.text(pos2(x, button.center().y), Align2::LEFT_CENTER, "Ctrl+Alt+Espacio: tus aplicaciones y el buscador", theme::body(12.0), theme::text_faint());

    if ready && resp.clicked() {
        let (hide, low_end, position) = (state.onboarding_hide_taskbar, state.onboarding_low_end, state.onboarding_position);
        let mut autostart = false;
        if state.onboarding_autostart {
            match crate::platform::install_self().and_then(|_| crate::platform::set_autostart(true)) {
                Ok(()) => autostart = true,
                Err(err) => {
                    shared.toast("No se pudo instalar", &err, crate::widgets::ToastLevel::Warning, 8, None);
                }
            }
        }
        shared.update_config(|c| {
            c.first_run_done = true;
            c.news_seen = crate::news::latest().id().to_string();
            c.bar.hide_native_taskbar = hide;
            c.bar.position = position;
            c.autostart = autostart;
            c.performance.low_end |= low_end;
        });
        shared.ui.lock().onboarding = false;
    }
}
