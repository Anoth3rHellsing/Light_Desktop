//! La sección «Teclado» de Ajustes: qué hace cada atajo, si está libre, y un interruptor para cada uno.

use super::components;
use super::settings::note;
use crate::config::Config;
use crate::platform::shortcuts::{Keys, Registered, Shortcut, When, EMERGENCY, LOCK, SHORTCUTS, WIN};
use crate::platform::{hotkey_report, is_shell};
use crate::theme;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Sense, Ui};
use std::time::Duration;

const ROW: f32 = 32.0;
/// Donde empieza lo que hace cada uno, y el hueco de cómo está.
const WHAT: f32 = 196.0;
const STATE: f32 = 150.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Status {
    Ready,
    /// Otro programa lo cogió antes.
    Taken,
    Off,
    /// Lo hace Windows por su cuenta: no hay nada que apagar.
    Windows,
    /// Se acaba de cambiar.
    Changing,
}

fn status(row: &Shortcut, keys: &Keys, report: &[Registered]) -> Status {
    let known = report.iter().find(|r| r.id == row.id);
    match (keys.wants(row.id), known) {
        (true, _) if row.id == LOCK => Status::Windows,
        (true, Some(r)) => if r.ok { Status::Ready } else { Status::Taken },
        (true, None) | (false, Some(_)) => Status::Changing,
        (false, None) => Status::Off,
    }
}

impl Status {
    fn label(self) -> (&'static str, Color32) {
        match self {
            Status::Ready => ("Listo", theme::OK),
            Status::Taken => ("Lo usa otro programa", theme::WARN),
            Status::Off => ("Apagado", theme::text_faint()),
            Status::Windows => ("Lo hace Windows", theme::text_faint()),
            Status::Changing => ("", theme::text_faint()),
        }
    }
}

pub fn section(ui: &mut Ui, edit: &mut Config, accent: Color32) {
    let shell = is_shell();
    if shell {
        ui.checkbox(&mut edit.shell.win_keys, "Tecla Windows y sus atajos").on_hover_text("Apagado, la tecla Windows no hace nada.");
        // Sin Win+V no habría forma de verlo: tampoco se guarda.
        let reachable = Keys::of(edit, shell).wants("clipboard");
        ui.add_enabled(reachable, egui::Checkbox::new(&mut edit.keyboard.clipboard_history, "Historial del portapapeles"));
        note(ui, "Win+V enseña lo último que has copiado, texto e imágenes. Solo está en la memoria: se borra al apagarlo o al cerrar LightDesktop, y no se guarda lo que un gestor de contraseñas marque como privado.");
    } else {
        ui.checkbox(&mut edit.keyboard.win_opens_director, "La tecla Windows abre el Director");
        note(ui, "En vez del menú Inicio, y solo si se pulsa sola: Win con otra tecla sigue siendo de Windows. Mientras la tienes pulsada, LightDesktop mira si tocas alguna otra; ni antes ni después mira el teclado, y no guarda qué teclas son. Con un programa de administrador delante, abre Inicio como siempre.");
        if edit.keyboard.win_opens_director && hotkey_report().iter().any(|key| key.id == WIN && !key.ok) {
            ui.label(egui::RichText::new("Otro programa tiene cogida la tecla Windows: mientras siga abierto, no funcionará.").font(theme::body(12.5)).color(theme::WARN));
        }
        ui.checkbox(&mut edit.keyboard.language_in_bar, "Idioma del teclado en la barra");
        note(ui, "Sale si hay más de uno instalado. Un clic pasa al siguiente.");
    }
    ui.add_space(6.0);
    ui.label(egui::RichText::new("Atajos").font(theme::bold(15.0)).color(theme::text()));

    let keys = Keys::of(edit, shell);
    let report = hotkey_report();
    let mut changing = false;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for row in SHORTCUTS.iter().filter(|row| row.when == When::Always || shell) {
            let status = status(row, &keys, &report);
            changing |= status == Status::Changing;
            let mut on = keys.wants(row.id);
            // La salida de emergencia no se quita, y sin la tecla Windows no hay ninguno de los suyos.
            let fixed = [EMERGENCY, LOCK].contains(&row.id) || (row.when == When::ShellWin && !edit.shell.win_keys);
            if draw_row(ui, row, status, &mut on, fixed, accent) {
                if on {
                    edit.keyboard.off.remove(row.id);
                } else {
                    edit.keyboard.off.insert(row.id.to_string());
                }
            }
        }
    });
    if changing {
        ui.ctx().request_repaint_after(Duration::from_millis(150));
    }
    if !shell {
        note(ui, "Los demás (Win+V, Win+número, Win+flechas…) son de Windows y funcionan como siempre. Cuando LightDesktop es el shell, los lleva él y se eligen aquí.");
    }
}

/// `true` si se ha cambiado.
fn draw_row(ui: &mut Ui, row: &Shortcut, status: Status, on: &mut bool, fixed: bool, accent: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), if fixed { Sense::hover() } else { Sense::click() });
    let (label, color) = status.label();
    let changed = resp.clicked();
    if changed {
        *on = !*on;
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, !fixed, *on, format!("{}: {}. {label}", row.keys, row.what)));
    let p = ui.painter();
    if resp.hovered() && !fixed {
        p.rect_filled(rect, theme::radius(5.0), theme::white(0.05));
    }
    if resp.has_focus() {
        p.rect_stroke(rect, theme::radius(5.0), egui::Stroke::new(1.5, accent), egui::StrokeKind::Inside);
    }
    let y = rect.center().y;
    // El interruptor: relleno y a la derecha, encendido.
    let track = Rect::from_center_size(pos2(rect.left() + 24.0, y), vec2(28.0, 15.0));
    let fade = if fixed { 0.4 } else { 1.0 };
    let (fill, knob) = if *on { (theme::alpha(accent, 0.85 * fade), track.right() - 7.5) } else { (theme::white(0.12 * fade), track.left() + 7.5) };
    p.rect_filled(track, theme::radius(7.5), fill);
    let dot = Rect::from_center_size(pos2(knob, y), vec2(10.0, 10.0));
    p.rect_filled(dot, theme::radius(5.0), theme::alpha(if *on { theme::bg0() } else { theme::text_dim() }, if fixed { 0.6 } else { 1.0 }));

    let strong = if *on { theme::text() } else { theme::text_faint() };
    p.text(pos2(rect.left() + 50.0, y), Align2::LEFT_CENTER, row.keys, theme::bold(13.0), strong);
    let dim = if *on { theme::text_dim() } else { theme::text_faint() };
    components::text_fit(p, pos2(rect.left() + WHAT, y), Align2::LEFT_CENTER, rect.width() - WHAT - STATE - 12.0, row.what, theme::body(13.0), dim);
    p.text(pos2(rect.right() - 8.0, y), Align2::RIGHT_CENTER, label, theme::body(12.0), color);
    p.hline(rect.x_range(), rect.bottom(), egui::Stroke::new(1.0, theme::line()));
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Hotkey;

    #[test]
    fn a_row_says_how_it_is() {
        let row = |id: &str| SHORTCUTS.iter().find(|row| row.id == id).unwrap();
        let mut keys = Keys { shell: true, win: true, ..Default::default() };
        let report = [Registered { id: "run", keys: "Win+R", hotkey: Hotkey::Run, ok: true }, Registered { id: "files", keys: "Win+E", hotkey: Hotkey::Files, ok: false }];
        assert_eq!(status(row("run"), &keys, &report), Status::Ready);
        assert_eq!(status(row("files"), &keys, &report), Status::Taken);
        assert_eq!(status(row("desktop"), &keys, &report), Status::Changing);
        assert_eq!(status(row(LOCK), &keys, &report), Status::Windows);
        keys.off = ["run", "desktop"].map(String::from).into();
        assert_eq!(status(row("run"), &keys, &report), Status::Changing);
        assert_eq!(status(row("desktop"), &keys, &report), Status::Off);
        keys.win = false;
        assert_eq!(status(row(WIN), &keys, &[]), Status::Off);
    }
}
