//! La pestaña Agentes: lo que hacen Claude Code y los demás, y cómo conectarlos.

use super::*;

fn exe_for_snippets() -> String {
    // La copia instalada es la que sigue ahí después de borrar la descarga.
    let installed = std::env::var("LOCALAPPDATA")
        .ok()
        .map(|dir| std::path::PathBuf::from(dir).join("Programs").join("LightDesktop").join("LightDesktop.exe"))
        .filter(|path| cfg!(windows) && path.exists());
    installed
        .or_else(|| std::env::current_exe().ok())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| "LightDesktop.exe".into())
}

/// Ajustes de hooks para `~/.claude/settings.json`.
///
/// Forma directa (`args`): Claude Code lanza el ejecutable tal cual, sin Git Bash ni PowerShell
/// de por medio. Así no aparece ninguna ventana de consola en cada evento (LightDesktop.exe no es
/// un programa de consola; el shell intermedio sí lo era) y da igual que la ruta tenga espacios.
pub fn hooks_snippet(exe: &str) -> String {
    let handler = serde_json::json!({ "type": "command", "command": exe, "args": ["hook"] });
    let plain = serde_json::json!([{ "hooks": [handler] }]);
    let tools = serde_json::json!([{ "matcher": "*", "hooks": [handler] }]);
    let hooks = serde_json::json!({
        "hooks": {
            "SessionStart": plain,
            "UserPromptSubmit": plain,
            "PreToolUse": tools,
            "PostToolUse": tools,
            "TaskCreated": plain,
            "TaskCompleted": plain,
            "Notification": plain,
            "Stop": plain,
            "SessionEnd": plain,
        }
    });
    serde_json::to_string_pretty(&hooks).unwrap_or_default()
}

/// ¿Tienen estos ajustes de Claude Code hooks de LightDesktop con la forma antigua, a través de
/// un shell? Esa forma abre y cierra una ventana de consola en cada evento.
pub fn hooks_go_through_a_shell(settings: &str) -> bool {
    let Ok(settings) = serde_json::from_str::<serde_json::Value>(settings) else { return false };
    let Some(events) = settings.get("hooks").and_then(|h| h.as_object()) else { return false };
    events
        .values()
        .filter_map(|groups| groups.as_array())
        .flatten()
        .filter_map(|group| group.get("hooks").and_then(|h| h.as_array()))
        .flatten()
        .any(|handler| {
            handler.get("type").and_then(|t| t.as_str()) == Some("command")
                && handler.get("args").is_none()
                && handler.get("command").and_then(|c| c.as_str()).map_or(false, |command| {
                    let command = command.to_lowercase();
                    command.contains("lightdesktop") && command.trim_end().ends_with("hook")
                })
        })
}

/// Los ajustes de usuario de Claude Code, si existen.
fn claude_settings_path() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR").map(std::path::PathBuf::from).or_else(|| {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
        Some(std::path::PathBuf::from(home).join(".claude"))
    })?;
    Some(dir.join("settings.json"))
}

/// Ejemplo de la API local. En Windows va en PowerShell: `curl` allí es un alias con otras reglas de comillas.
pub fn rest_snippet(port: u16, token: &str, windows: bool) -> String {
    let body = r#"{"id":"backup","title":"Copia de seguridad","progress":0.4}"#;
    let url = format!("http://127.0.0.1:{port}/api/widget");
    if windows {
        let auth = if token.is_empty() { String::new() } else { format!(" -Headers @{{Authorization='Bearer {token}'}}") };
        format!("Invoke-RestMethod -Method Post -Uri {url} -ContentType 'application/json'{auth} -Body '{body}'")
    } else {
        let auth = if token.is_empty() { String::new() } else { format!(" -H 'Authorization: Bearer {token}'") };
        format!("curl -X POST {url} -H 'Content-Type: application/json'{auth} -d '{body}'")
    }
}

fn code_box(ui: &mut egui::Ui, state: &mut LauncherUi, key: &'static str, title: &str, note: &str, code: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(title).font(theme::bold(13.5)).color(theme::text()));
    ui.label(egui::RichText::new(note).font(theme::body(12.0)).color(theme::text_dim()));
    egui::Frame::new()
        .fill(theme::alpha(theme::bg0(), 0.85))
        .stroke(Stroke::new(1.0, theme::line()))
        .corner_radius(6)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let preview: String = code.lines().take(5).collect::<Vec<_>>().join("\n");
            let more = code.lines().count() > 5;
            ui.label(egui::RichText::new(if more { format!("{preview}\n…") } else { preview }).font(theme::mono(11.0)).color(theme::text_dim()));
        });
    let copied = state.copied.map_or(false, |(k, at)| k == key && at.elapsed() < Duration::from_secs(2));
    let copy = ui.button(if copied { "Copiado" } else { "Copiar" });
    // Hay varios iguales: a quien no ve la pantalla se le dice cuál es.
    named(&copy, Role::Button, format!("{}: {title}", if copied { "Copiado" } else { "Copiar" }));
    if copy.clicked() {
        ui.ctx().copy_text(code.to_string());
        state.copied = Some((key, Instant::now()));
    }
}

pub(super) fn tab_agents(ui: &mut egui::Ui, shared: &Arc<Shared>, state: &mut LauncherUi, cfg: &Config, content: Rect, accent: Color32) {
    let p = ui.painter().clone();
    let side_w = 400.0f32.min(content.width() * 0.42);
    let main = Rect::from_min_max(content.min, pos2(content.right() - side_w - 28.0, content.bottom()));

    section_title(&p, pos2(main.left(), main.top() + 8.0), "Actividad", accent);
    let store = shared.widgets.read();
    let sessions: Vec<_> = store.sessions.iter().filter(|s| s.status != AgentStatus::Ended).collect();
    if sessions.is_empty() && store.widgets.is_empty() {
        p.text(pos2(main.left(), main.top() + 56.0), Align2::LEFT_CENTER, "Todavía no hay nada que mostrar", theme::display(22.0), theme::text());
        components::text_block(
            &p,
            pos2(main.left(), main.top() + 78.0),
            main.width().min(560.0),
            4,
            "Cuando conectes Claude Code verás aquí —y en el escritorio— en qué proyecto está, qué herramienta usa y cómo avanza su lista de tareas. Cualquier otra aplicación puede publicar sus propios widgets con las herramientas MCP o con la API local.",
            theme::body(13.5),
            theme::text_dim(),
            Align::Min,
        );
    } else {
        // Tarjetas en dos columnas, cada una en la columna más corta.
        let cols = if main.width() > 720.0 { 2 } else { 1 };
        let gap = 14.0;
        let card_w = (main.width() - gap * (cols as f32 - 1.0)) / cols as f32;
        let inner = card_w - 36.0;
        let ghost = p.with_clip_rect(Rect::NOTHING);
        enum Card<'a> {
            Session(&'a crate::widgets::AgentSession),
            Widget(&'a crate::widgets::Widget),
        }
        let area = main.with_min_y(main.top() + 28.0);
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            egui::ScrollArea::vertical().id_salt("actividad").auto_shrink(false).show(ui, |ui| {
                let (p, from) = (ui.painter().clone(), ui.cursor().min);
                let mut heights = vec![from.y; cols];
                let cards_list = sessions.iter().map(|s| Card::Session(s)).chain(store.widgets.iter().map(Card::Widget));
                for card in cards_list {
                    let measure = |painter: &Painter, origin: Pos2| match &card {
                        Card::Session(s) => cards::session(painter, s, origin, inner, 12, accent, state.time),
                        Card::Widget(w) => cards::widget(painter, w, origin, inner, 12, accent),
                    };
                    let h = measure(&ghost, pos2(0.0, 0.0)) + 32.0;
                    let col = (0..cols).min_by(|a, b| heights[*a].total_cmp(&heights[*b])).unwrap_or(0);
                    let rect = Rect::from_min_size(pos2(from.x + col as f32 * (card_w + gap), heights[col]), vec2(card_w, h));
                    components::panel(&p, rect, 0.60);
                    measure(&p, rect.min + vec2(18.0, 16.0));
                    heights[col] += h + gap;
                }
                let bottom = heights.iter().fold(from.y, |a, b| a.max(*b)) - gap;
                ui.allocate_rect(Rect::from_min_max(from, pos2(from.x + main.width(), bottom)), Sense::hover());
            });
        });
    }
    drop(store);

    // --- Conexión ---
    let side = Rect::from_min_max(pos2(content.right() - side_w, content.top()), content.max);
    components::panel(&p, side, 0.60);
    components::section_header(&p, side, "Conexión", accent);
    let port = shared.mcp_port.load(Ordering::Relaxed);
    let exe = exe_for_snippets();
    let url = format!("http://127.0.0.1:{port}/mcp");
    let header = if cfg.mcp.token.is_empty() { String::new() } else { format!(" --header \"Authorization: Bearer {}\"", cfg.mcp.token) };

    ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_max(side.min + vec2(18.0, 40.0), side.max - vec2(18.0, 12.0))), |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if port == 0 {
                let text = if cfg.mcp.enabled { "El servidor MCP está arrancando…" } else { "El servidor MCP está apagado. Se enciende en Ajustes › Agentes y MCP." };
                ui.label(egui::RichText::new(text).color(theme::WARN));
                return;
            }
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(12.0, 16.0), Sense::hover());
                components::dot(ui.painter(), dot.center(), 3.5, theme::OK);
                ui.label(egui::RichText::new(format!("Servidor MCP activo · {url}")).font(theme::body(12.5)).color(theme::text()));
            });
            code_box(ui, state, "mcp", "1 · Claude Code: herramientas MCP", "Claude podrá publicar widgets, avisarte y ordenar tus apps.", &format!("claude mcp add --transport http --scope user lightdesktop {url}{header}"));
            if state.hooks_checked.map_or(true, |(at, _)| at.elapsed() > Duration::from_secs(5)) {
                let old = claude_settings_path().and_then(|path| std::fs::read_to_string(path).ok()).map_or(false, |text| hooks_go_through_a_shell(&text));
                state.hooks_checked = Some((Instant::now(), old));
            }
            if state.hooks_checked.map_or(false, |(_, old)| old) {
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Tus hooks de Claude Code son de la forma antigua, que abre una ventana de comandos en cada acción. Sustitúyelos por el bloque de abajo.").font(theme::body(12.5)).color(theme::WARN));
            }
            code_box(ui, state, "hooks", "2 · Claude Code: tareas en vivo", "Pega esto en ~/.claude/settings.json. Así LightDesktop ve cada sesión sin que el modelo tenga que hacer nada, y sin ventanas de comandos.", &hooks_snippet(&exe));
            code_box(
                ui,
                state,
                "stdio",
                "3 · Claude Desktop y otros programas (stdio)",
                "Para los que solo admiten servidores por línea de comandos.",
                &serde_json::to_string_pretty(&serde_json::json!({ "mcpServers": { "lightdesktop": { "command": exe, "args": ["mcp"] } } })).unwrap_or_default(),
            );
            code_box(ui, state, "curl", "4 · Scripts y otras aplicaciones", "Sin MCP: una petición HTTP local basta para crear un widget.", &rest_snippet(port, &cfg.mcp.token, cfg!(windows)));
            keys::follow(ui);
        });
    });
}
