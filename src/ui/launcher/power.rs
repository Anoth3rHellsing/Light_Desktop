//! El botón de encendido y su menú.

use super::*;

/// El botón de encendido del Director y su menú: bloquear, suspender, cerrar sesión, reiniciar y
/// apagar. Lo que cierra programas pide mantener pulsado, para que no se dispare sin querer.
pub(super) fn power_menu(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, button: Rect, accent: Color32) {
    const HOLD_SECS: f32 = 0.8;
    const ROW_H: f32 = 38.0;
    let p = ui.painter().clone();
    let resp = ui.interact(button, ui.scope_id().with("power-button"), Sense::click()).on_hover_text("Sesión y energía");
    named(&resp, Role::Button, "Sesión y energía");
    let lit = state.power_open || resp.hovered() || resp.has_focus();
    p.rect(button, theme::radius(8.0), theme::alpha(theme::panel(), 0.85), Stroke::new(1.0, if lit { theme::alpha(accent, 0.8) } else { theme::line_hi() }), StrokeKind::Inside);
    components::icon(&p, Icon::Power, Rect::from_center_size(button.center(), vec2(15.0, 15.0)), if lit { theme::text() } else { theme::text_dim() });
    if resp.clicked() {
        state.power_open = !state.power_open;
        state.power_hold = None;
    }
    state.power_layer = None;
    if !state.power_open {
        return;
    }

    let actions = crate::platform::power_available();
    let error = shared.power_error.lock().clone();
    let width = 250.0;
    let height = 16.0 + actions.len() as f32 * ROW_H + 26.0 + if error.is_some() { 34.0 } else { 0.0 };
    let menu = Rect::from_min_size(pos2(button.right() - width, button.bottom() + 8.0), vec2(width, height));
    // Tapa lo que hay debajo: un clic en el menú no puede abrir la app que queda detrás.
    let area = egui::Area::new(ui.scope_id().with("power-menu")).order(egui::Order::Foreground).fixed_pos(menu.min).show(ui.ctx(), |ui| {
        let (_, backdrop) = ui.allocate_exact_size(menu.size(), Sense::CLICK);
        let p = ui.painter().clone();
        components::shadow(&p, menu, 10.0);
        p.rect_filled(menu, theme::radius(10.0), theme::bg0());
        p.rect(menu, theme::radius(10.0), theme::panel(), Stroke::new(1.0, theme::line_hi()), StrokeKind::Inside);
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        let mut y = menu.top() + 8.0;
        let mut holding = None;
        for action in &actions {
            let row = Rect::from_min_size(pos2(menu.left() + 8.0, y), vec2(width - 16.0, ROW_H - 4.0));
            let resp = ui.interact(row, ui.scope_id().with(("power", action.id())), Sense::click_and_drag());
            let hold = action.needs_hold();
            let color = if hold { theme::BAD } else { accent };
            named(&resp, Role::MenuItem, if hold { format!("{}: mantén pulsado", action.label()) } else { action.label().to_string() });
            if resp.hovered() || resp.has_focus() {
                p.rect(row, theme::radius(6.0), theme::alpha(color, 0.10), Stroke::new(1.0, theme::alpha(color, 0.55)), StrokeKind::Inside);
            }
            let mut fire = !hold && resp.clicked();
            let going = state.power_hold.filter(|(held, _)| held == action).map(|(_, secs)| secs);
            if hold && keys::held(ui, &resp, going.is_some()) {
                let held = going.unwrap_or(0.0) + dt;
                holding = Some((*action, held));
                p.rect_filled(Rect::from_min_size(row.min, vec2(row.width() * (held / HOLD_SECS).min(1.0), row.height())), theme::radius(6.0), theme::alpha(color, 0.35));
                fire = held >= HOLD_SECS;
                ui.ctx().request_repaint();
            }
            p.text(pos2(row.left() + 12.0, row.center().y), Align2::LEFT_CENTER, action.label(), theme::bold(13.5), theme::text());
            if hold {
                p.text(pos2(row.right() - 10.0, row.center().y), Align2::RIGHT_CENTER, "mantén pulsado", theme::body(11.5), theme::text_faint());
            }
            if fire {
                holding = None;
                state.power_open = false;
                shared.power(*action);
            }
            y += ROW_H;
        }
        state.power_hold = holding;
        p.text(pos2(menu.left() + 20.0, y + 10.0), Align2::LEFT_CENTER, "Win+L bloquea desde cualquier sitio", theme::body(11.5), theme::text_faint());
        if let Some(error) = &error {
            components::text_fit(&p, pos2(menu.left() + 20.0, y + 36.0), Align2::LEFT_CENTER, width - 40.0, error, theme::body(11.5), theme::BAD);
        }
        backdrop
    });
    // Un clic fuera lo cierra (el del propio botón ya lo ha alternado arriba).
    let clicked_outside = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().map_or(false, |pos| !menu.contains(pos) && !button.contains(pos)));
    if clicked_outside {
        state.power_open = false;
        state.power_hold = None;
    }
    state.power_layer = Some(area.response.layer_id);
}
