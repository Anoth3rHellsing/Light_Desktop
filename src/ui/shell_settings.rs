//! Ajustes › Modo shell: LightDesktop en el sitio de Explorer, contado en llano.
//!
//! Se puede probar y poner desde aquí, pero nunca de un clic: primero qué cambia y cómo se
//! vuelve, y después un botón que hay que mantener pulsado.

use super::launcher::LauncherUi;
use super::settings::{hold_button, note};
use crate::apps::{AppEntry, Launch};
use crate::config::Config;
use crate::platform;
use crate::startup::{Entry, Outcome};
use crate::state::Shared;
use crate::theme;
use eframe::egui::{self, vec2, Align, Color32, Layout};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Los segundos que hay que mantener pulsado para algo así de serio.
const HOLD: f32 = 1.5;

#[derive(Default)]
pub struct ShellUi {
    /// Los programas de inicio, leídos del registro cada pocos segundos mientras se miran.
    startup: Option<(Instant, Vec<Entry>)>,
    /// La ruta que se está escribiendo para otro gestor de archivos.
    manager: Option<String>,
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
    #[cfg(windows)]
    if crate::litedesk::selected(shell.command.as_deref()) {
        ui.label("Ultra Low end · LiteDesk sustituirá a Explorer al iniciar sesión.");
        note(ui, "Puedes cancelar el cambio en Rendimiento.");
        return;
    }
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
        if hold_button(ui, "Mantener pulsado para probarlo ahora", HOLD, accent) {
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
        if hold_button(ui, "Mantener pulsado para usarlo en cada inicio de sesión", HOLD, theme::WARN) {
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
    heading(ui, "Carpetas");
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
