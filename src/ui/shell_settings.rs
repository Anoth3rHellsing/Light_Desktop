//! Ajustes › Modo shell: LightDesktop en el sitio de Explorer, contado en llano.
//!
//! Se puede probar y poner desde aquí, pero nunca de un clic: primero qué cambia y cómo se
//! vuelve, y después un botón que hay que mantener pulsado.

use super::launcher::LauncherUi;
use super::settings::note;
use crate::apps::{AppEntry, Launch};
use crate::config::Config;
use crate::platform;
use crate::startup::{Entry, Outcome};
use crate::state::Shared;
use crate::theme;
use eframe::egui::{self, vec2, Align, Align2, Color32, Layout, Rect, Sense, Stroke, StrokeKind};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Lo que hay que mantener pulsado para algo así de serio.
const HOLD: f32 = 1.5;

struct Held {
    label: &'static str,
    /// Cuándo se pulsó, en el reloj de egui.
    since: f64,
    /// Ya ha actuado: aunque siga pulsado, no se repite.
    fired: bool,
}

#[derive(Default)]
pub struct ShellUi {
    /// El botón que se está manteniendo pulsado.
    held: Option<Held>,
    /// Los programas de inicio, leídos del registro cada pocos segundos mientras se miran.
    startup: Option<(Instant, Vec<Entry>)>,
    /// La ruta que se está escribiendo para otro gestor de archivos.
    manager: Option<String>,
}

/// Botón que solo actúa tras mantenerlo pulsado. Devuelve verdadero una vez.
fn hold_button(ui: &mut egui::Ui, held: &mut Option<Held>, label: &'static str, color: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().min(460.0), 36.0), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let mut progress = 0.0;
    if resp.is_pointer_button_down_on() {
        // Del reloj y no sumando fotogramas: en un equipo lento hay pocos, y tardaría de más.
        let now = ui.input(|i| i.time);
        if held.as_ref().map_or(true, |h| h.label != label) {
            *held = Some(Held { label, since: now, fired: false });
        }
        if let Some(h) = held.as_ref().filter(|h| !h.fired) {
            progress = ((now - h.since) as f32 / HOLD).clamp(0.0, 1.0);
            ui.ctx().request_repaint();
        }
    } else if held.as_ref().is_some_and(|h| h.label == label) {
        *held = None;
    }
    let p = ui.painter();
    p.rect(rect, theme::radius(7.0), theme::alpha(color, 0.10), Stroke::new(1.0, theme::alpha(color, if resp.hovered() { 0.8 } else { 0.45 })), StrokeKind::Inside);
    if progress > 0.0 {
        p.rect_filled(Rect::from_min_size(rect.min, vec2(rect.width() * progress, rect.height())), theme::radius(7.0), theme::alpha(color, 0.35));
    }
    p.text(rect.center(), Align2::CENTER_CENTER, label, theme::bold(13.0), theme::text());
    if progress >= 1.0 {
        *held = Some(Held { label, since: 0.0, fired: true });
        return true;
    }
    false
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(text).font(theme::bold(14.0)).color(theme::text()));
}

fn point(ui: &mut egui::Ui, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(egui::RichText::new("•").font(theme::bold(13.0)).color(theme::text_dim()));
        ui.add(egui::Label::new(egui::RichText::new(text).font(theme::body(13.0)).color(theme::text_dim())).wrap());
    });
}

pub fn draw(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, edit: &mut Config, shell: &crate::shell::Status, accent: Color32) {
    ui.label(match (shell.active, shell.installed) {
        (true, true) => "LightDesktop está en el sitio de Explorer, y así será en cada inicio de sesión de este usuario.",
        (true, false) => "LightDesktop está en el sitio de Explorer, solo en esta sesión.",
        (false, true) => "Ahora manda Explorer. En el próximo inicio de sesión de este usuario, LightDesktop ocupará su sitio.",
        (false, false) => "Ahora manda Explorer y LightDesktop va encima. Es lo normal, y lo recomendado.",
    });
    if !shell.active {
        note(ui, "El modo shell es experimental: LightDesktop arranca en lugar de Explorer, el programa de Windows que pone el escritorio, la barra de tareas y el menú Inicio.");
        heading(ui, "Qué cambia");
        point(ui, "No están la barra, el menú Inicio ni los avisos de Windows: solo los de LightDesktop. Las carpetas se siguen abriendo igual.");
        point(ui, "La Configuración de Windows no se abre; en su lugar salen los paneles clásicos. Muchas aplicaciones de la Microsoft Store tampoco: estando en modo shell, la Biblioteca marca cuáles.");
        point(ui, "Solo afecta a este usuario de Windows. No hace falta ser administrador y los archivos no se tocan.");
    }
    heading(ui, "Cómo se vuelve");
    point(ui, "Ctrl+Alt+Mayús+E abre Explorer al momento, aunque LightDesktop no responda.");
    point(ui, "Si se cierra solo dos veces seguidas al arrancar, vuelve Explorer y deja de intentarlo.");
    point(ui, "Con la pantalla vacía: Ctrl+Mayús+Esc, «Ejecutar nueva tarea» y escribir explorer.exe.");

    if !shell.active {
        heading(ui, "Probarlo");
        note(ui, "Cierra Explorer, con las carpetas que haya abiertas, y pone LightDesktop en su sitio hasta que se vuelva, se cierre la sesión o falle algo. No deja nada cambiado.");
        if hold_button(ui, &mut state.shell_ui.held, "Mantener pulsado para probarlo ahora", accent) {
            if let Err(err) = crate::shell::try_now(shared) {
                state.system_message = Some((format!("No se pudo probar: {err}"), true));
            }
        }
    }
    if shell.installed {
        if ui.button("Volver a Explorer en el próximo inicio de sesión").clicked() {
            state.system_message = Some(match platform::shell_uninstall() {
                Ok(_) => ("El próximo inicio de sesión será con Explorer.".to_string(), false),
                Err(err) => (format!("No se pudo deshacer: {err}"), true),
            });
            state.shell_status = None;
        }
    } else {
        if !shell.active {
            note(ui, "También se puede dejar puesto. Conviene haberlo probado antes.");
        }
        if hold_button(ui, &mut state.shell_ui.held, "Mantener pulsado para usarlo en cada inicio de sesión", theme::WARN) {
            state.system_message = Some(match platform::shell_install() {
                Ok(_) => ("Hecho: empieza en el próximo inicio de sesión de este usuario. Desde aquí mismo se deshace.".to_string(), false),
                Err(err) => (format!("No se pudo dejar puesto: {err}"), true),
            });
            state.shell_status = None;
        }
    }
    if shell.active {
        note(ui, "Para salir ahora: Ajustes › Salir.");
    }

    if !(shell.active || shell.installed) {
        return;
    }
    heading(ui, "Teclado y carpetas");
    ui.checkbox(&mut edit.shell.win_keys, "Tecla Windows y sus atajos")
        .on_hover_text("La tecla Windows abre el Director. Win+R ejecutar, Win+E archivos, Win+D escritorio, Win+M minimizar todo, Win+flechas acoplar, Win+I panel de control, Win+Pausa dispositivo. Se aplica al reiniciar LightDesktop.");
    if shell.active {
        let taken: Vec<&str> = platform::hotkey_report().iter().filter(|(hotkey, _, ok)| !ok && *hotkey != platform::Hotkey::Lock).map(|(_, keys, _)| *keys).collect();
        if !taken.is_empty() {
            ui.label(egui::RichText::new(format!("En uso por otro programa: {}.", taken.join(", "))).font(theme::body(11.5)).color(theme::WARN));
        }
    }
    file_manager(ui, shared, &mut state.shell_ui, edit);
    startup_list(ui, shared, state, edit, shell);
}

/// Ejecutables de los gestores de archivos conocidos. Todos aceptan la carpeta como argumento.
const MANAGERS: [&str; 15] = [
    "totalcmd64.exe", "totalcmd.exe", "doublecmd.exe", "dopus.exe", "freecommander.exe", "onecommander.exe", "xyplorer.exe", "explorer++.exe",
    "q-dir.exe", "q-dir_x64.exe", "fman.exe", "mucommander.exe", "salamand.exe", "multicommander.exe", "speedcommander.exe",
];

/// Los que hay instalados: nombre y ruta del programa.
fn installed_managers(apps: &[AppEntry]) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = apps
        .iter()
        .filter_map(|app| {
            let path = match &app.launch {
                _ if app.target.to_lowercase().ends_with(".exe") => &app.target,
                Launch::Path(path) => path,
                _ => return None,
            };
            let file = path.rsplit(['\\', '/']).next()?.to_lowercase();
            MANAGERS.contains(&file.as_str()).then(|| (app.name.clone(), path.clone()))
        })
        .collect();
    found.sort();
    found.dedup_by(|a, b| a.1.eq_ignore_ascii_case(&b.1));
    found
}

fn file_manager(ui: &mut egui::Ui, shared: &Arc<Shared>, shell_ui: &mut ShellUi, edit: &mut Config) {
    const WINDOWS: &str = "Explorador de archivos";
    let chosen = edit.shell.file_manager.clone();
    ui.horizontal_wrapped(|ui| {
        ui.label("Abrir las carpetas con");
        let known = installed_managers(&shared.catalog.read().apps);
        let file = |path: &str| path.rsplit(['\\', '/']).next().unwrap_or_default().to_string();
        let shown = if chosen.is_empty() { WINDOWS.to_string() } else { known.iter().find(|(_, path)| *path == chosen).map_or_else(|| file(&chosen), |(name, _)| name.clone()) };
        egui::ComboBox::from_id_salt("gestor-de-archivos").selected_text(shown).width(230.0).show_ui(ui, |ui| {
            if ui.selectable_label(chosen.is_empty(), WINDOWS).clicked() {
                edit.shell.file_manager.clear();
                shell_ui.manager = None;
            }
            for (name, path) in &known {
                if ui.selectable_label(*path == chosen, name).on_hover_text(path).clicked() {
                    edit.shell.file_manager = path.clone();
                    shell_ui.manager = None;
                }
            }
            if ui.selectable_label(false, "Otro programa…").clicked() {
                shell_ui.manager = Some(chosen.clone());
            }
        });
    });
    if let Some(path) = shell_ui.manager.as_mut() {
        let clean = path.trim().trim_matches('"').to_string();
        let good = clean.to_lowercase().ends_with(".exe") && std::path::Path::new(&clean).is_file();
        let mut done = false;
        ui.horizontal(|ui| {
            done = ui.add_enabled(good, egui::Button::new("Usar")).clicked();
            ui.add(egui::TextEdit::singleline(path).hint_text("Ruta del programa: C:\\…\\programa.exe").desired_width(f32::INFINITY));
        });
        if !good && !clean.is_empty() {
            note(ui, "Ahí no hay ningún programa.");
        }
        if done {
            edit.shell.file_manager = clean;
            shell_ui.manager = None;
        }
    }
    if !chosen.is_empty() && !std::path::Path::new(&chosen).is_file() {
        ui.label(egui::RichText::new("Ese programa ya no está: mientras tanto se usa el Explorador de archivos.").font(theme::body(12.0)).color(theme::WARN));
    }
}

fn startup_list(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, edit: &mut Config, shell: &crate::shell::Status) {
    heading(ui, "Programas de inicio");
    ui.checkbox(&mut edit.shell.startup_apps, "Abrir los programas que arrancan con Windows")
        .on_hover_text("Sin Explorer, si no los abre LightDesktop no los abre nadie.");
    let report = shared.startup.read().clone();
    if shell.active {
        note(ui, &format!("En esta sesión: {}.", report.summary().to_lowercase()));
    }
    if !edit.shell.startup_apps {
        return;
    }
    let list = &mut state.shell_ui.startup;
    if list.as_ref().map_or(true, |(at, _)| at.elapsed() > Duration::from_secs(5)) {
        let mut entries: Vec<Entry> = platform::startup_entries().into_iter().filter(|e| !e.is_own() && !e.command.trim().is_empty()).collect();
        entries.sort_by_key(|e| (!e.can_switch(), e.title().to_lowercase()));
        *list = Some((Instant::now(), entries));
    }
    let entries = list.as_ref().map(|(_, entries)| entries.clone()).unwrap_or_default();
    let mut switched = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        for entry in &entries {
            ui.horizontal(|ui| {
                let mut on = !entry.disabled;
                ui.allocate_ui_with_layout(vec2(ui.available_width() - 190.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().interact_size.x = 0.0;
                    let why = if entry.can_switch() { "" } else if entry.machine { "\n\nEs de todos los usuarios: se enciende y se apaga en el Administrador de tareas." } else { "\n\nWindows no deja apagarlo." };
                    let check = ui.add_enabled(entry.can_switch(), egui::Checkbox::new(&mut on, ()));
                    let name = ui.add(egui::Label::new(egui::RichText::new(entry.title()).color(if entry.can_switch() { theme::text() } else { theme::text_dim() })).truncate());
                    name.on_hover_text(format!("{}{why}", entry.command));
                    if check.changed() {
                        switched = Some((entry.clone(), on));
                    }
                });
                let (text, color) = match report.outcome(entry) {
                    Outcome::Opened => ("Abierto", theme::OK),
                    Outcome::Failed => ("No se pudo abrir", theme::BAD),
                    Outcome::Queued => ("En cola", theme::text_dim()),
                    Outcome::Off => ("Apagado", theme::text_faint()),
                    Outcome::NextTime => ("Al iniciar sesión", theme::text_dim()),
                };
                ui.label(egui::RichText::new(text).font(theme::body(12.5)).color(color));
            });
        }
    });
    if entries.is_empty() {
        note(ui, "No hay ninguno apuntado.");
    }
    if let Some((entry, on)) = switched {
        if let Err(err) = platform::startup_set(&entry, on) {
            state.system_message = Some((format!("No se pudo cambiar {}: {err}", entry.title()), true));
        }
        state.shell_ui.startup = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::{build_catalog, RawApp, Source};

    #[test]
    fn holding_works_with_few_frames_and_fires_once() {
        let ctx = egui::Context::default();
        let (mut held, mut fired) = (None, Vec::new());
        let at = egui::pos2(40.0, 30.0);
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        let mut frame = |time: f64, events: Vec<egui::Event>| {
            let input = egui::RawInput { time: Some(time), events, screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 200.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                if hold_button(ui, &mut held, "Probar", Color32::WHITE) {
                    fired.push(time);
                }
            });
            out.textures_delta.clear();
        };
        frame(0.0, vec![]);
        frame(0.1, vec![egui::Event::PointerMoved(at)]);
        // Un clic suelto no hace nada, aunque el siguiente fotograma tarde mucho.
        frame(0.2, vec![press(true)]);
        frame(3.0, vec![press(false)]);
        // A dos fotogramas por segundo.
        for (time, events) in [(4.0, vec![press(true)]), (4.5, vec![]), (5.0, vec![]), (5.5, vec![]), (6.0, vec![]), (9.0, vec![])] {
            frame(time, events);
        }
        assert_eq!(fired, [5.5]);
    }

    #[test]
    fn known_file_managers_are_offered_once() {
        let raw = |name: &str, path: &str, target: &str| RawApp {
            name: name.into(),
            launch: Launch::Path(path.into()),
            target: target.into(),
            folder: String::new(),
            source: Source::StartMenu,
            icon_key: String::new(),
            native_id: String::new(),
        };
        let apps = build_catalog(vec![
            raw("Total Commander", r"C:\menu\tc.lnk", r"C:\totalcmd\TOTALCMD64.EXE"),
            raw("Total Commander 64 bit", r"C:\menu\tc64.lnk", r"c:\totalcmd\totalcmd64.exe"),
            raw("Explorador de archivos", r"C:\menu\e.lnk", r"C:\Windows\explorer.exe"),
            raw("Explorer++", r"D:\portable\Explorer++.exe", ""),
            raw("Sin ruta", r"C:\menu\doublecmd.lnk", ""),
        ]);
        let found = installed_managers(&apps);
        assert_eq!(found.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["Explorer++", "Total Commander"]);
    }
}
