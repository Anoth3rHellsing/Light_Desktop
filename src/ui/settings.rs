//! AJUSTES: una lista de secciones a la izquierda y una sola a la vista.

use super::launcher::LauncherUi;
use super::{components, keys, thumb};
use crate::config::{IslandPosition, Accent, BarPosition, Config, FullscreenBar, GameMode, SameApp, UiStyle, WallpaperStyle};
use crate::state::{Shared, Tab};
use crate::theme;
use eframe::egui::accesskit::Role;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Sense, Stroke, StrokeKind, UiBuilder};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Section {
    #[default]
    Look,
    Bar,
    Desktop,
    Keyboard,
    Performance,
    Agents,
    Startup,
    Shell,
    Quit,
}

impl Section {
    pub const ALL: [Section; 9] = [Section::Look, Section::Bar, Section::Desktop, Section::Keyboard, Section::Performance, Section::Agents, Section::Startup, Section::Shell, Section::Quit];

    pub fn label(self) -> &'static str {
        match self {
            Section::Look => "Apariencia",
            Section::Bar => "Barra",
            Section::Desktop => "Escritorio",
            Section::Keyboard => "Teclado",
            Section::Performance => "Rendimiento",
            Section::Agents => "Agentes y MCP",
            Section::Startup => "Inicio y actualizaciones",
            Section::Shell => "Modo shell",
            Section::Quit => "Salir",
        }
    }
}

/// Una miniatura con marco y nombre debajo. Devuelve dónde dibujar y si se ha pulsado.
fn card(ui: &mut egui::Ui, id: &str, label: &str, size: egui::Vec2, selected: bool, accent: Color32) -> (Rect, bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(size.x, size.y + 26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, format!("{id}: {label}")));
    let picture = Rect::from_min_size(rect.min, size);
    let edge = if selected { Stroke::new(2.0, accent) } else { Stroke::new(1.0, if resp.hovered() || resp.has_focus() { theme::text_dim() } else { theme::line_hi() }) };
    ui.painter().rect_stroke(picture.expand(2.0), theme::radius(4.0), edge, StrokeKind::Outside);
    let color = if selected || resp.hovered() { theme::text() } else { theme::text_dim() };
    ui.painter().text(pos2(picture.center().x, rect.bottom() - 8.0), Align2::CENTER_CENTER, label, theme::body(13.0), color);
    (picture, resp.clicked())
}

/// El Director en pequeño, con los colores y las esquinas de ese estilo.
fn style_card(ui: &mut egui::Ui, style: UiStyle, selected: bool, accent: Color32) -> bool {
    let (rect, clicked) = card(ui, "Estilo", style.label(), vec2(168.0, 96.0), selected, accent);
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let colors = theme::palette_of(style);
    let (radius, opacity) = match style {
        UiStyle::Lumen => (4.0, 0.9),
        UiStyle::Glass => (6.0, 0.55),
        UiStyle::Graphite => (0.0, 1.0),
    };
    p.rect_filled(rect, 0.0, colors.bg0);
    if style != UiStyle::Graphite {
        let glow = if style == UiStyle::Glass { 0.55 } else { 0.22 };
        super::solid::halo(&p, rect.left_top() + vec2(120.0, 26.0), 90.0, 0.8, accent, glow);
    }
    let panel = |r: Rect| {
        p.rect(r, radius, theme::alpha(colors.panel, opacity), Stroke::new(1.0, theme::white(colors.line)), StrokeKind::Inside);
        if style == UiStyle::Glass {
            p.rect_filled(Rect::from_min_max(r.min + vec2(1.0, 1.0), pos2(r.right() - 1.0, r.top() + r.height() * 0.4)), radius, theme::white(0.13));
        }
    };
    panel(Rect::from_min_size(rect.min + vec2(10.0, 22.0), vec2(44.0, 62.0)));
    for i in 0..4 {
        let at = rect.min + vec2(62.0 + (i % 2) as f32 * 50.0, 22.0 + (i / 2) as f32 * 33.0);
        panel(Rect::from_min_size(at, vec2(44.0, 28.0)));
        p.rect_filled(Rect::from_min_size(at + vec2(8.0, 12.0), vec2(26.0, 3.0)), 1.0, colors.text_dim);
    }
    p.rect_filled(Rect::from_min_size(rect.min + vec2(10.0, 9.0), vec2(34.0, 4.0)), 1.0, colors.text);
    p.rect_filled(Rect::from_min_size(rect.min + vec2(62.0, 9.0), vec2(22.0, 4.0)), 1.0, accent);
    clicked
}

/// El fondo de verdad, en pequeño y quieto: una imagen que se dibuja una sola vez.
fn wallpaper_card(ui: &mut egui::Ui, style: WallpaperStyle, selected: bool, accent: Color32, photo: &str) -> bool {
    let size = vec2(164.0, 92.0);
    let (rect, clicked) = card(ui, "Fondo", style.label(), size, selected, accent);
    // Lo que no está a la vista no se dibuja hasta que se baje a ello.
    if !ui.is_rect_visible(rect) {
        return clicked;
    }
    match thumb::get(ui.ctx(), style, accent, size, photo) {
        Some(texture) => {
            ui.painter().image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None if style == WallpaperStyle::Image => thumb::no_photo(ui.painter(), rect),
        None => {
            ui.painter().rect_filled(rect, 0.0, theme::bg1());
        }
    }
    clicked
}

/// Actualizaciones, dentro de «Inicio y actualizaciones».
fn update_settings(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, edit: &mut Config) {
    use crate::config::UpdateMode;
    use crate::update::{Command, Phase};
    ui.add_space(6.0);
    ui.label(egui::RichText::new("Actualizaciones").font(theme::bold(15.0)).color(theme::text()));
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut edit.update.mode, UpdateMode::Auto, "Automáticas");
        ui.selectable_value(&mut edit.update.mode, UpdateMode::Notify, "Solo avisar");
        ui.selectable_value(&mut edit.update.mode, UpdateMode::Off, "No buscar");
    });
    let status = shared.update.read().clone();
    let busy = matches!(status.phase, Phase::Checking | Phase::Downloading);
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(!busy, egui::Button::new("Buscar ahora")).clicked() {
            shared.request_update(Command::Check);
        }
        match status.phase {
            Phase::Available => {
                if ui.button(format!("Instalar la {}", status.latest.as_deref().unwrap_or("nueva"))).clicked() {
                    shared.request_update(Command::Install);
                }
            }
            Phase::Ready => {
                if ui.button("Reiniciar para usarla").clicked() {
                    if let Err(err) = crate::update::restart(shared) {
                        state.system_message = Some((err, true));
                    }
                }
            }
            _ => {}
        }
    });
    let color = match status.phase {
        Phase::Failed => theme::BAD,
        Phase::Ready | Phase::Available => theme::OK,
        _ => theme::text_faint(),
    };
    ui.label(egui::RichText::new(format!("Versión {} · {}", env!("CARGO_PKG_VERSION"), status.summary())).font(theme::body(12.5)).color(color));
    if let Some(crash) = crate::crash::last().filter(|crash| crash.is_fresh()) {
        note(ui, &crash.summary());
    }
    if status.needs_token {
        ui.horizontal(|ui| {
            let saved = ui.button("Guardar").clicked();
            ui.add(egui::TextEdit::singleline(&mut state.token_input).password(true).hint_text("clave (token) de GitHub, solo lectura").desired_width(f32::INFINITY));
            if saved {
                match crate::platform::set_update_token(Some(&state.token_input)) {
                    Ok(()) => {
                        state.system_message = Some((if state.token_input.trim().is_empty() { "Clave borrada".into() } else { "Clave guardada".into() }, false));
                        state.token_input.clear();
                        shared.request_update(Command::Check);
                    }
                    Err(err) => state.system_message = Some((format!("No se pudo guardar la clave: {err}"), true)),
                }
            }
        });
        note(ui, "Solo hace falta si el repositorio es privado: una clave (token) de GitHub con permiso de lectura. Se guarda cifrada en el Administrador de credenciales de Windows, no en la configuración.");
    }
}

/// Lo que trae esta versión.
fn news(ui: &mut egui::Ui) {
    let news = crate::news::latest();
    ui.add_space(10.0);
    ui.label(egui::RichText::new("Novedades").font(theme::bold(15.0)).color(theme::text()));
    note(ui, &news.title);
    for item in &news.items {
        let mut job = egui::text::LayoutJob::default();
        for (text, strong) in &item.parts {
            let (font, color) = if *strong { (theme::bold(13.5), theme::text()) } else { (theme::body(13.5), theme::text_dim()) };
            job.append(text, 0.0, egui::TextFormat { font_id: font, color, ..Default::default() });
        }
        ui.horizontal_top(|ui| {
            if item.bullet {
                let (dot, _) = ui.allocate_exact_size(vec2(6.0, 18.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 2.0, theme::text_dim());
            }
            ui.add(egui::Label::new(job).wrap());
        });
    }
}

/// Un deslizador con su nombre delante, como los demás controles.
fn slider(ui: &mut egui::Ui, name: &str, slider: egui::Slider<'_>) -> egui::Response {
    ui.horizontal(|ui| {
        let label = ui.label(name).id;
        ui.add(slider).labelled_by(label)
    })
    .inner
}

static PICKING: AtomicBool = AtomicBool::new(false);

/// La ventana de Windows de abrir archivos, en su hilo. El Director se quita de en medio y vuelve
/// después: con los dos a la vez comparten el teclado, y donde dibujar cuesta se escribe a tirones.
fn pick_image(shared: &Arc<Shared>) {
    if PICKING.swap(true, Ordering::Relaxed) {
        return;
    }
    shared.close_launcher();
    let shared = shared.clone();
    let spawned = std::thread::Builder::new().name("ld-pick".into()).spawn(move || {
        if let Some(path) = crate::platform::pick_image() {
            shared.update_config(|c| {
                c.desktop.image_path = path;
                c.desktop.wallpaper = WallpaperStyle::Image;
            });
        }
        PICKING.store(false, Ordering::Relaxed);
        shared.ui.lock().settings_section = Some(Section::Look);
        shared.open_launcher(Some(Tab::Settings));
    });
    if spawned.is_err() {
        PICKING.store(false, Ordering::Relaxed);
    }
}

/// Por qué están apagados los controles de al lado.
fn low_end_note(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(format!("LowEnd está encendido: {text}")).font(theme::body(12.5)).color(theme::text_dim()));
}

/// El interruptor que manda sobre los demás, el primero de «Rendimiento».
fn low_end_settings(ui: &mut egui::Ui, shared: &Arc<Shared>, edit: &mut Config, accent: Color32) {
    ui.checkbox(&mut edit.performance.low_end, egui::RichText::new("LowEnd").font(theme::bold(15.0)));
    note(ui, "Para equipos modestos: fondo quieto, sin efectos y con las mediciones al mínimo.");
    if edit.performance.low_end {
        note(ui, "Los demás ajustes no se pierden: al apagarlo vuelve todo como estaba. Con algo a pantalla completa delante, LightDesktop deja de medir y cede el equipo.");
    } else if let Some(why) = shared.modest() {
        ui.label(egui::RichText::new(format!("Recomendado en este equipo: {why}.")).font(theme::body(12.5)).color(accent));
    }
}

/// Lo de ceder a los programas de fondo, con lo que hizo la última vez: jugando no se ve esto.
fn eco_settings(ui: &mut egui::Ui, shared: &Arc<Shared>, edit: &mut Config) {
    ui.checkbox(&mut edit.performance.brake_background, "Frenar los programas de fondo mientras juegas");
    note(ui, "Con el juego delante, los demás le dejan paso: menos prioridad y bajo consumo. El juego no se toca, ni lo que suena, lo que se ve en otra pantalla, los chats de voz o los antitrampas. Al salir o cambiar de ventana, todo vuelve a como estaba.");
    let report = shared.eco_report.read();
    if edit.performance.brake_background && report.processes > 0 {
        let when = if report.now { "Ahora" } else { "La última vez" };
        ui.label(egui::RichText::new(format!("{when}, con {}: {}.", report.game, braked(&report.programs))).font(theme::body(12.5)).color(theme::text_dim()));
    }
}

/// «Navegador, Notas, Editor y 4 más».
fn braked(programs: &[String]) -> String {
    const SHOWN: usize = 6;
    match programs {
        [] => String::new(),
        [one] => one.clone(),
        few if few.len() <= SHOWN => format!("{} y {}", few[..few.len() - 1].join(", "), few[few.len() - 1]),
        many => format!("{} y {} más", many[..SHOWN - 1].join(", "), many.len() - SHOWN + 1),
    }
}

pub fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(theme::body(12.5)).color(theme::text_faint()));
}

/// Botón que solo actúa tras mantenerlo pulsado `secs`, con el ratón, Intro o Espacio.
pub fn hold_button(ui: &mut egui::Ui, label: &str, secs: f32, color: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().min(460.0), 36.0), Sense::click_and_drag());
    keys::named(&resp, Role::Button, label);
    let (progress, done) = keys::hold(ui, &resp, secs);
    let lit = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    p.rect(rect, theme::radius(7.0), theme::alpha(color, 0.10), Stroke::new(1.0, theme::alpha(color, if lit { 0.8 } else { 0.45 })), StrokeKind::Inside);
    if progress > 0.0 {
        p.rect_filled(Rect::from_min_size(rect.min, vec2(rect.width() * progress, rect.height())), theme::radius(7.0), theme::alpha(color, 0.35));
    }
    p.text(rect.center(), Align2::CENTER_CENTER, label, theme::bold(13.0), theme::text());
    done
}

pub fn tab(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, cfg: &Config, content: Rect, accent: Color32) {
    let mut edit = cfg.clone();
    let monitor_count = shared.monitor_count();

    if state.shell_status.as_ref().map_or(true, |(at, _)| at.elapsed() > Duration::from_secs(3)) {
        state.shell_status = Some((Instant::now(), crate::shell::status()));
    }
    let shell = state.shell_status.as_ref().map(|(_, s)| s.clone()).unwrap_or_default();

    // --- Secciones ---
    let rail = Rect::from_min_size(content.min, vec2(236.0, content.height()));
    components::panel(ui.painter(), rail, 0.55);
    let mut y = rail.top() + 12.0;
    // En una pantalla baja las filas se juntan: la de salir no se pisa con las demás.
    let step = ((rail.height() - 72.0) / (Section::ALL.len() - 1) as f32).clamp(28.0, 44.0);
    for section in Section::ALL {
        let mut row = Rect::from_min_size(pos2(rail.left() + 8.0, y), vec2(rail.width() - 16.0, step - 4.0));
        if section == Section::Quit {
            row = Rect::from_min_size(pos2(rail.left() + 8.0, rail.bottom() - 12.0 - row.height()), row.size());
        }
        let resp = ui.interact(row, ui.scope_id().with(("ajustes", section.label())), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, state.settings == section, section.label()));
        let selected = state.settings == section;
        let p = ui.painter();
        let color = components::surface(p, row, 6.0, components::State::of(&resp).selected(selected), accent);
        p.text(pos2(row.left() + 14.0, row.center().y), Align2::LEFT_CENTER, section.label(), if selected { theme::bold(14.0) } else { theme::body(14.0) }, color);
        if resp.clicked() {
            state.settings = section;
            state.system_message = None;
        }
        y += step;
    }
    if state.settings != Section::Look {
        thumb::forget(ui.ctx());
    }

    let rect = Rect::from_min_max(pos2(rail.right() + 20.0, content.top()), content.max);
    let rect = rect.with_max_x(rect.right().min(rect.left() + 960.0));
    components::panel(ui.painter(), rect, 0.60);
    ui.painter().text(rect.min + vec2(28.0, 34.0), Align2::LEFT_CENTER, state.settings.label(), theme::display(26.0), theme::text());
    let inner = Rect::from_min_max(rect.min + vec2(28.0, 66.0), rect.max - vec2(16.0, 16.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        egui::ScrollArea::vertical().id_salt(("ajustes", state.settings.label())).auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 11.0);
            ui.set_max_width(720.0);
            section(ui, shared, state, cfg, &mut edit, monitor_count, &shell, accent);
            keys::follow(ui);
            if let Some((message, is_error)) = &state.system_message {
                ui.label(egui::RichText::new(message).font(theme::body(12.0)).color(if *is_error { theme::BAD } else { theme::OK }));
            }
        });
    });

    if !cfg.with_settings(&edit).same_as(cfg) {
        let update_mode = edit.update.mode;
        shared.update_config_soon(|c| *c = c.with_settings(&edit));
        crate::platform::set_file_manager(&edit.shell.file_manager);
        // Al encenderlas no se espera a la siguiente ronda.
        if update_mode != cfg.update.mode && update_mode != crate::config::UpdateMode::Off {
            shared.request_update(crate::update::Command::Check);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn section(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, cfg: &Config, edit: &mut Config, monitor_count: usize, shell: &crate::shell::Status, accent: Color32) {
    let _ = cfg;
    let low = edit.performance.low_end;
    match state.settings {
        Section::Look => {
            ui.checkbox(&mut edit.bar.dock, "Dynamic Glass · dock flotante e isla");
            if edit.bar.dock {
                note(ui, "Cada aplicación tiñe una pieza del vitral. En Barra puedes elegir el tinte y configurar la isla. LowEnd conserva el diseño compacto de Vidrio vivo.");
            }
            ui.label("Estilo");
            ui.horizontal_wrapped(|ui| {
                for style in UiStyle::ALL {
                    ui.add_enabled_ui(!(low && style == UiStyle::Glass), |ui| {
                        if style_card(ui, style, edit.style == style, theme::accent(edit.accent)) {
                            edit.style = style;
                        }
                    });
                }
            });
            if low && edit.style == UiStyle::Glass {
                low_end_note(ui, "Cristal se ve como Lumen, sin transparencias ni brillos.");
            }
            note(
                ui,
                match edit.style {
                    UiStyle::Lumen => "El original: oscuro, plano y sobrio.",
                    UiStyle::Glass => "Paneles de vidrio con brillo que dejan ver el fondo, al estilo Aero.",
                    UiStyle::Graphite => "Gris neutro, opaco y de esquinas rectas.",
                },
            );
            ui.add_space(2.0);
            ui.label("Color de acento");
            ui.horizontal(|ui| {
                for option in Accent::ALL {
                    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(Role::RadioButton, true, edit.accent == option, format!("Color de acento: {}", option.label())));
                    let resp = resp.on_hover_text(option.label());
                    let color = theme::accent(option);
                    ui.painter().circle_filled(rect.center(), 11.0, color);
                    if edit.accent == option {
                        ui.painter().circle_stroke(rect.center(), 15.0, Stroke::new(1.5, color));
                        components::icon(ui.painter(), components::Icon::Check, Rect::from_center_size(rect.center(), vec2(10.0, 10.0)), theme::bg0());
                    } else if resp.hovered() {
                        ui.painter().circle_stroke(rect.center(), 15.0, Stroke::new(1.0, theme::line_hi()));
                    }
                    if resp.clicked() {
                        edit.accent = option;
                    }
                }
                ui.label(egui::RichText::new(edit.accent.label()).color(theme::text_dim()));
            });
            ui.add_space(6.0);
            ui.label("Fondo dinámico");
            if low {
                low_end_note(ui, "Astra se queda quieto y los demás fondos usan un degradado. Puedes desactivar LowEnd en Rendimiento.");
            }
            ui.vertical(|ui| {
                note(ui, edit.desktop.wallpaper.about());
                if !low && edit.desktop.wallpaper == WallpaperStyle::Image {
                    ui.horizontal(|ui| {
                        if ui.button("Elegir imagen…").clicked() {
                            pick_image(shared);
                        }
                        ui.add(egui::TextEdit::singleline(&mut edit.desktop.image_path).hint_text("o escribe aquí su ruta").desired_width(f32::INFINITY));
                    });
                    if super::desktop::wallpaper_missing(&edit.desktop) {
                        ui.label(egui::RichText::new("No se ha podido abrir esa imagen. Mientras tanto se ve otro fondo.").font(theme::body(12.5)).color(theme::BAD));
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    for style in WallpaperStyle::ALL {
                        if low && !matches!(style, WallpaperStyle::Static | WallpaperStyle::Astra) { continue; }
                        if wallpaper_card(ui, style, edit.desktop.wallpaper == style, accent, &edit.desktop.image_path) {
                            edit.desktop.wallpaper = style;
                            if style == WallpaperStyle::Image && edit.desktop.image_path.trim().is_empty() {
                                pick_image(shared);
                            }
                        }
                    }
                });
                ui.add_space(6.0);
                if !low && edit.desktop.wallpaper == WallpaperStyle::Aurora {
                    ui.checkbox(&mut edit.desktop.music_light, "Aurora al ritmo de la música");
                    note(ui, "Los destellos siguen la intensidad de la salida de audio de Windows durante la reproducción. Otros sonidos del equipo también pueden influir.");
                }
                if edit.desktop.wallpaper == WallpaperStyle::Astra {
                    note(ui, "En Escritorio puedes variar las órbitas de Astra. Al elegir otro fondo desaparecen.");
                }
                ui.add_enabled(!low, egui::Checkbox::new(&mut edit.motion, "Movimiento y giros en 3D"));
            });
            note(ui, "Sin marcar, los sólidos del Director se quedan quietos. También se paran solos si Windows tiene las animaciones apagadas o si el equipo no llega a dibujarlos con soltura.");
        }
        Section::Performance => {
            low_end_settings(ui, shared, edit, accent);
            ui.separator();
            #[cfg(windows)]
            {
                let pending = crate::litedesk::selected(shell.command.as_deref());
                ui.label(egui::RichText::new("Ultra Low end  ·  Experimental").font(theme::bold(16.0)).color(accent));
                note(ui, "LiteDesk sustituye a Explorer como escritorio al iniciar sesión. Usa una barra básica, buscador y archivos en la pantalla principal. Sin widgets, bandeja de sistema, MCP ni efectos 3D.");
                note(ui, "El ahorro de RAM depende del equipo. Ctrl+Alt+Espacio abre el menú. Ctrl+Alt+Mayús+E vuelve a Explorer en esta sesión.");
                ui.checkbox(&mut edit.shell.startup_apps, "Lanzar los programas de inicio en modo shell");
                if pending {
                    ui.label("Próximo inicio de sesión · LiteDesk");
                    if ui.button("Cancelar Ultra Low end y restaurar el escritorio anterior").clicked() {
                        state.system_message = Some(match crate::platform::shell_uninstall() {
                            Ok(_) => ("Cambio cancelado.".into(), false),
                            Err(err) => (err, true),
                        });
                        state.shell_status = None;
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Probar sin cambiar Windows").clicked() {
                            if !std::env::current_exe().is_ok_and(|exe| crate::platform::spawn_detached(&exe, &["--litedesk-preview"])) {
                                state.system_message = Some(("No se pudo abrir la vista previa.".into(), true));
                            }
                        }
                        if hold_button(ui, "Mantener pulsado para activar al iniciar sesión…", 1.5, theme::WARN) && crate::litedesk::confirm() {
                            state.system_message = Some(match crate::platform::install_shell_variant(true) {
                                Ok(_) => ("LiteDesk se activará cuando vuelvas a iniciar sesión.".into(), false),
                                Err(err) => (format!("No se pudo activar LiteDesk: {err}"), true),
                            });
                            state.shell_status = None;
                        }
                    });
                }
                ui.separator();
            }
            ui.add_space(8.0);
            eco_settings(ui, shared, edit);
            let low = edit.performance.low_end;
            ui.add_space(8.0);
            if low {
                low_end_note(ui, &format!("la GPU no se mide; CPU y memoria, cada {} s o al abrir Dispositivo. Jugando, nada.", crate::state::LOW_END_SECS));
            }
            ui.add_enabled_ui(!low, |ui| {
                ui.checkbox(&mut edit.performance.gpu, "Medir también la GPU");
                ui.add_space(2.0);
                ui.label("Con un juego abierto");
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut edit.performance.game_mode, GameMode::Off, "Medir igual");
                    ui.selectable_value(&mut edit.performance.game_mode, GameMode::Slow, "Medir despacio");
                    ui.selectable_value(&mut edit.performance.game_mode, GameMode::Pause, "No medir");
                });
                if edit.performance.game_mode == GameMode::Slow {
                    slider(ui, "Una medida cada", egui::Slider::new(&mut edit.performance.game_interval_secs, 2..=120).logarithmic(true).suffix(" s"));
                }
            });
            if low {
                return;
            }
            let game = shared.game.read().clone();
            note(
                ui,
                &match (&game, edit.performance.game_mode) {
                    (Some(g), GameMode::Off) => format!("Ahora: {} abierto, midiendo como siempre.", g.name),
                    (Some(g), GameMode::Slow) => format!("Ahora: {} abierto, una medida cada {} s.", g.name, edit.performance.game_interval_secs),
                    (Some(g), GameMode::Pause) => format!("Ahora: {} abierto, medición en pausa.", g.name),
                    (None, GameMode::Off) => "Se mide una vez por segundo, haya juego o no.".to_string(),
                    (None, _) => "Ahora no hay ningún juego abierto: una medida por segundo.".to_string(),
                },
            );
            note(ui, "Cuenta como juego todo lo que esté en la categoría Juegos de la Biblioteca. Con el juego delante también se paran el fondo animado y el repaso de aplicaciones.");
        }
        Section::Bar => {
            ui.checkbox(&mut edit.bar.dock, if low { "Dock flotante e isla compacta" } else { "Dynamic Glass · Dock flotante e isla" });
            if edit.bar.dock {
                let mut custom = edit.bar.tint.is_some();
                ui.horizontal(|ui| {
                    ui.checkbox(&mut custom, "Tinte personalizado");
                    if custom {
                        let mut rgb = edit.bar.tint.unwrap_or_else(|| edit.accent.rgb());
                        ui.color_edit_button_srgb(&mut rgb);
                        edit.bar.tint = Some(rgb);
                    } else {
                        edit.bar.tint = None;
                    }
                });
                slider(ui, "Opacidad", egui::Slider::new(&mut edit.bar.frost, 72..=98).suffix(" %"));
                ui.checkbox(&mut edit.bar.island_enabled, "Isla de actividad");
                if edit.bar.island_enabled {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Borde superior");
                        for (position, label) in [(IslandPosition::Left,"Izquierda"), (IslandPosition::Center,"Centro"), (IslandPosition::Right,"Derecha")] {
                            ui.selectable_value(&mut edit.bar.island_position, position, label);
                        }
                    });
                    note(ui, if low { "En LowEnd la cápsula permanece visible sin animación." } else { "Acerca el puntero a la pestaña negra del borde para desplegar las burbujas." });
                    ui.checkbox(&mut edit.bar.island_media, "Reproductor y controles multimedia");
                    ui.checkbox(&mut edit.bar.discord_controls, "Micrófono y colgar en Discord (experimental)");
                    if edit.bar.discord_controls {
                        note(ui, "Requiere los botones accesibles de Discord para Windows en español o inglés. Pulsa Colgar y confirma en tres segundos.");
                    }
                }
            } else {
                ui.horizontal(|ui| {
                    ui.label("Posición");
                    ui.selectable_value(&mut edit.bar.position, BarPosition::Top, "Arriba");
                    ui.selectable_value(&mut edit.bar.position, BarPosition::Bottom, "Abajo");
                });
                slider(ui, "Alto", egui::Slider::new(&mut edit.bar.height, 36.0..=60.0).step_by(2.0).fixed_decimals(0));
            }
            ui.label("Con una aplicación a pantalla completa").on_hover_text("Qué hace la barra cuando un juego, un vídeo u otra aplicación ocupa toda la pantalla.");
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!low, |ui| ui.selectable_value(&mut edit.bar.on_fullscreen, FullscreenBar::Reveal, "Aparece con el ratón"))
                    .inner
                    .on_hover_text("Se esconde y sale al llevar el ratón al borde de la pantalla donde está la barra.");
                ui.selectable_value(&mut edit.bar.on_fullscreen, FullscreenBar::OnTop, "Siempre encima")
                    .on_hover_text("No se esconde nunca: tapa esa franja de la aplicación.");
                ui.selectable_value(&mut edit.bar.on_fullscreen, FullscreenBar::Yield, "Se aparta")
                    .on_hover_text("Se queda detrás hasta que la aplicación deja la pantalla completa.");
            });
            if low && edit.bar.on_fullscreen == FullscreenBar::Reveal {
                low_end_note(ui, "la barra se aparta del todo, para no vigilar el ratón mientras juegas.");
            } else if edit.bar.on_fullscreen == FullscreenBar::Reveal {
                slider(ui, "Espera", egui::Slider::new(&mut edit.bar.reveal_delay_ms, 0..=1000).step_by(50.0).suffix(" ms"))
                    .on_hover_text("Tiempo que el ratón tiene que quedarse en el borde antes de que salga la barra. Súbelo si te aparece sin querer.");
            }
            if crate::platform::is_shell() {
                // Sin Explorer no hay barra de Windows que esconder ni otra bandeja que elegir.
                note(ui, "Como shell, los iconos de segundo plano y sus avisos van siempre en esta barra.");
            } else {
                ui.checkbox(&mut edit.bar.hide_native_taskbar, "Ocultar la barra de tareas de Windows");
                ui.add_enabled(edit.bar.hide_native_taskbar, egui::Checkbox::new(&mut edit.bar.tray, "Bandeja en la barra (experimental)"));
                note(
                    ui,
                    if edit.bar.tray && edit.bar.hide_native_taskbar {
                        "Los iconos de segundo plano se dibujan aquí. Red, volumen y batería siguen en Ajustes rápidos."
                    } else {
                        "La barra de Windows vuelve sola al salir. Sus iconos de segundo plano siguen a mano con la flecha."
                    },
                );
            }
            if !crate::platform::is_shell() {
                ui.checkbox(&mut edit.bar.own_panel, "El reloj abre el panel de LightDesktop");
                note(ui, if edit.bar.own_panel { "Calendario, lo que suena, volumen por aplicación, brillo y Bluetooth. Las notificaciones de Windows siguen en la campana." } else { "Sin marcar, el reloj abre las notificaciones y el calendario de Windows." });
            }
            ui.label("Ventanas de una misma aplicación");
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut edit.bar.same_app, SameApp::WhenFull, "Un botón si no caben")
                    .on_hover_text("Cada ventana tiene su botón mientras quepan con su título; si no, las de cada aplicación se juntan en uno.");
                ui.selectable_value(&mut edit.bar.same_app, SameApp::Always, "Siempre un botón");
                ui.selectable_value(&mut edit.bar.same_app, SameApp::Never, "Un botón por ventana");
            });
            if !edit.bar.dock { ui.checkbox(&mut edit.bar.show_media, "Mostrar lo que suena, si queda sitio"); }
            if !edit.bar.dock { ui.checkbox(&mut edit.bar.show_metrics, "Mostrar CPU, GPU, RAM y batería"); }
            if !edit.bar.dock && low && edit.bar.show_metrics {
                low_end_note(ui, &format!("sin GPU, y las cifras cambian cada {} s.", crate::state::LOW_END_SECS));
            }
            if monitor_count > 1 {
                ui.checkbox(&mut edit.bar.all_monitors, "Una barra en cada pantalla");
                ui.add_enabled(edit.bar.all_monitors, egui::Checkbox::new(&mut edit.bar.windows_per_monitor, "Cada barra muestra las ventanas de su pantalla"));
            }
        }
        Section::Desktop => {
            if edit.desktop.wallpaper == WallpaperStyle::Astra {
                ui.label("Astra · órbitas de agentes");
                slider(ui, "Órbitas", egui::Slider::new(&mut edit.desktop.orbit_count, 2..=10));
                if ui.button("Variar composición").clicked() {
                    edit.desktop.orbit_seed = edit.desktop.orbit_seed.wrapping_add(1);
                }
                note(ui, "La luz avanza con las tareas, cambia a ámbar si se necesita tu atención y se puede configurar por MCP.");
            }
            ui.checkbox(&mut edit.desktop.enabled, "Escritorio de LightDesktop: fondo, iconos y widgets");
            ui.checkbox(&mut edit.desktop.show_icons, "Iconos del Escritorio agrupados por tipo");
            ui.indent("iconos-del-sistema", |ui| {
                ui.add_enabled(edit.desktop.show_icons, egui::Checkbox::new(&mut edit.desktop.show_bin, "Papelera"));
                ui.add_enabled(edit.desktop.show_icons, egui::Checkbox::new(&mut edit.desktop.show_this_pc, "Este equipo"));
            });
            if monitor_count > 1 {
                ui.checkbox(&mut edit.desktop.all_monitors, "Fondo en todas las pantallas");
                ui.horizontal_wrapped(|ui| {
                    ui.label("Iconos y widgets en la pantalla");
                    for index in 0..monitor_count {
                        let label = if index == 0 { "1 · principal".to_string() } else { (index + 1).to_string() };
                        // Sin tocar lo elegido si esa pantalla no está ahora: puede volver.
                        if ui.selectable_label(edit.desktop.content_monitor.min(monitor_count - 1) == index, label).clicked() {
                            edit.desktop.content_monitor = index;
                        }
                    }
                });
            }
            ui.add_space(4.0);
            ui.label("Widgets");
            ui.columns(2, |cols| {
                cols[0].checkbox(&mut edit.desktop.widgets.clock, "Reloj");
                cols[0].checkbox(&mut edit.desktop.widgets.agents, "Agentes");
                cols[0].add_enabled(!low, egui::Checkbox::new(&mut edit.desktop.widgets.system, "Sistema"));
                cols[1].add_enabled(!low, egui::Checkbox::new(&mut edit.desktop.widgets.health, "Salud"));
                cols[1].checkbox(&mut edit.desktop.widgets.storage, "Espacio");
                cols[1].checkbox(&mut edit.desktop.widgets.usage, "Uso de hoy");
                cols[0].checkbox(&mut edit.desktop.widgets.media, "Sonando").on_hover_text("Lo que se está reproduciendo, con su carátula y sus botones. Solo aparece mientras hay algo.");
            });
            if low {
                low_end_note(ui, "Sistema y Salud no salen en el escritorio (siguen en Director › Dispositivo) y el fondo no se mueve.");
            }
            ui.add_space(6.0);
            ui.add_enabled_ui(!low, |ui| {
                ui.label("Movimiento del fondo");
                slider(ui, "Imágenes por segundo", egui::Slider::new(&mut edit.desktop.fps, 5..=60));
                note(ui, "Cuantas menos, menos consumo; 30 es fluido de sobra.");
                ui.checkbox(&mut edit.desktop.reactive, "El fondo reacciona a la carga y a los agentes");
                ui.checkbox(&mut edit.desktop.pause_when_covered, "Pausar si una ventana maximizada lo tapa");
                ui.checkbox(&mut edit.desktop.pause_on_battery, "Pausar con batería");
            });
        }
        Section::Startup => {
            if ui.checkbox(&mut edit.autostart, "Iniciar LightDesktop con Windows").changed() {
                match crate::platform::set_autostart(edit.autostart) {
                    Ok(()) => state.system_message = None,
                    Err(err) => {
                        state.system_message = Some((format!("No se pudo cambiar el inicio automático: {err}"), true));
                        edit.autostart = !edit.autostart;
                    }
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Instalar en este equipo").clicked() {
                    state.system_message = Some(match crate::platform::install_self() {
                        Ok(path) => (format!("Instalado en {path}"), false),
                        Err(err) => (format!("No se pudo instalar: {err}"), true),
                    });
                }
                if ui.button("Buscar aplicaciones otra vez").clicked() {
                    shared.request_scan();
                }
            });
            let (count, scanning) = {
                let c = shared.catalog.read();
                (c.apps.len(), c.scanning)
            };
            note(ui, &if scanning { "Buscando aplicaciones…".to_string() } else { format!("{count} aplicaciones y accesos encontrados. Se repasa cada {} minutos.", crate::workers::scan_interval(low).as_secs() / 60) });
            update_settings(ui, shared, state, edit);
            news(ui);
        }
        Section::Keyboard => super::shortcuts::section(ui, edit, accent),
        Section::Shell => super::shell_settings::draw(ui, shared, state, edit, shell, accent),
        Section::Agents => {
            note(ui, "Los asistentes como Claude Code pueden enseñar aquí sus tareas y avisarte. Si no usas ninguno, puedes apagarlo.");
            ui.checkbox(&mut edit.mcp.enabled, "Conexión con agentes (servidor MCP, solo desde este equipo)");
            ui.horizontal(|ui| {
                ui.label("Puerto");
                ui.add(egui::DragValue::new(&mut edit.mcp.port).range(1024..=65000));
                ui.label("Clave");
                ui.add(egui::TextEdit::singleline(&mut edit.mcp.token).hint_text("opcional").desired_width(f32::INFINITY));
            });
            note(ui, "Activar, puerto y clave (token) se aplican al reiniciar LightDesktop.");
            ui.checkbox(&mut edit.mcp.allow_launch, "Permitir que los agentes abran aplicaciones");
            ui.checkbox(&mut edit.mcp.show_prompts, "Mostrar en las tarjetas el principio de lo que has pedido");
        }
        Section::Quit => {
            let as_shell = crate::platform::is_shell();
            note(ui, if as_shell { "Cierra LightDesktop y arranca Explorer en su lugar." } else { "Cierra LightDesktop y devuelve la barra de tareas de Windows." });
            // Mantener pulsado: salir sin querer dejaría el escritorio "desnudo" de golpe.
            if hold_button(ui, if as_shell { "Mantén pulsado para volver a Explorer" } else { "Mantén pulsado para salir" }, 0.9, theme::BAD) {
                crate::shell::leave(shared);
            }
            if crate::update::exe_path().is_some_and(|exe| crate::platform::is_installed_copy(&exe)) {
                ui.add_space(16.0);
                ui.label(egui::RichText::new("Desinstalar").font(theme::bold(15.0)).color(theme::text()));
                note(ui, &format!("Quita el programa, su acceso directo y el inicio con Windows. Se quedan tus ajustes, en {}, y lo cambiado en Optimizar: si lo quieres como estaba, deshazlo antes en su Historial.", crate::config::data_dir().display()));
                if hold_button(ui, "Mantén pulsado para quitarlo de este equipo", 1.5, theme::BAD) {
                    match crate::platform::uninstall_self() {
                        Ok(()) => {
                            edit.autostart = false;
                            crate::shell::leave(shared);
                        }
                        Err(err) => state.system_message = Some((format!("No se pudo quitar: {err}"), true)),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Key, Modifiers};

    /// Cuándo actúa un botón de 1,5 s con lo que se va pulsando. `focus`: en qué dibujo recibe el teclado.
    fn fired(focus: Option<usize>, frames: Vec<(f64, Vec<Event>)>) -> Vec<f64> {
        let (ctx, mut fired) = (egui::Context::default(), Vec::new());
        for (n, (time, events)) in frames.into_iter().enumerate() {
            let input = egui::RawInput { time: Some(time), events, screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 200.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                if focus == Some(n) {
                    ui.memory_mut(|m| m.request_focus(ui.next_auto_id()));
                }
                if hold_button(ui, "Probar", 1.5, Color32::WHITE) {
                    fired.push(time);
                }
            });
            out.textures_delta.clear();
        }
        fired
    }

    #[test]
    fn holding_works_with_few_frames_and_fires_once() {
        let at = egui::pos2(40.0, 30.0);
        let press = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let frames = vec![
            (0.0, vec![]),
            (0.1, vec![Event::PointerMoved(at)]),
            // Un clic suelto no hace nada, aunque el siguiente fotograma tarde mucho.
            (0.2, vec![press(true)]),
            (3.0, vec![press(false)]),
            // A dos fotogramas por segundo.
            (4.0, vec![press(true)]),
            (4.5, vec![]),
            (5.0, vec![]),
            (5.5, vec![]),
            (6.0, vec![]),
            (9.0, vec![]),
        ];
        assert_eq!(fired(None, frames), [5.5]);
    }

    #[test]
    fn holding_works_with_the_keyboard_too() {
        let key = |pressed, repeat| Event::Key { key: Key::Enter, physical_key: None, pressed, repeat, modifiers: Modifiers::NONE };
        let frames = vec![
            (0.0, vec![]),
            // Una pulsación corta no hace nada.
            (0.1, vec![key(true, false)]),
            (0.3, vec![key(false, false)]),
            (1.0, vec![key(true, false)]),
            (1.7, vec![key(true, true)]),
            (2.4, vec![key(true, true)]),
            (2.6, vec![key(true, true)]),
            (5.0, vec![key(false, false)]),
        ];
        assert_eq!(fired(Some(0), frames), [2.6]);
        // Si ya venía apretada de otro sitio, no cuenta.
        assert!(fired(Some(1), vec![(0.0, vec![key(true, false)]), (0.1, vec![]), (0.2, vec![key(true, true)]), (2.0, vec![key(true, true)])]).is_empty());
    }
}
