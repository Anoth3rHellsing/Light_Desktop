//! Servidor MCP local (HTTP en 127.0.0.1) + API sencilla para scripts y hooks.
//!
//! - `POST /mcp`        JSON-RPC 2.0 (transporte "Streamable HTTP", respuestas JSON).
//! - `POST /api/hook`   eventos de los hooks de Claude Code.
//! - `POST /api/widget` crea/actualiza un widget sin pasar por MCP.
//! - `POST /api/notify` aviso en pantalla.
//! - `GET  /api/state`  widgets y sesiones actuales.

pub mod client;
mod http;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod peer;

use crate::apps::{self, match_score, normalize};
use crate::config::{data_dir, write_atomic, Accent, WallpaperStyle};
use crate::state::Shared;
use crate::system::{fmt_bytes, health};
use crate::widgets::ToastLevel;
use http::{Reply, Request};
use serde_json::{json, Value};
use std::net::TcpListener;
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// Mensajes que se admiten en un lote: cada uno puede dar una respuesta larga.
const MAX_BATCH: usize = 100;

pub fn runtime_file() -> std::path::PathBuf {
    data_dir().join("runtime.json")
}

fn rpc_result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn text_result(text: impl Into<String>, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text.into() }], "isError": is_error })
}

/// Progreso e insignia de una ventana. De la insignia, el tamaño y el color del centro: basta para
/// saber si la imagen ha llegado bien.
fn window_marks_json(window: &crate::state::WinInfo) -> Value {
    let badge = (window.badge != 0).then(|| crate::platform::window_badge(window.hwnd)).flatten().map(|image| {
        let at = ((image.height / 2 * image.width + image.width / 2) * 4) as usize;
        json!({ "size": image.width, "center": image.rgba.get(at..at + 3).unwrap_or_default().iter().map(|c| format!("{c:02x}")).collect::<String>() })
    });
    json!({
        "exe": window.exe.rsplit(['\\', '/']).next().unwrap_or_default(),
        "hwnd": window.hwnd,
        "progress": window.progress.map(|p| json!({ "kind": format!("{:?}", p.kind).to_lowercase(), "percent": (p.value * 100.0).round() as u32 })),
        "badge": badge,
    })
}

/// Definición de las herramientas. Es estática: el puente stdio puede anunciarla sin la app abierta.
pub fn tool_definitions() -> Value {
    let task_items = json!({
        "type": "array",
        "description": "Lista de tareas. Cada elemento es un texto o un objeto {title, status, detail}.",
        "items": {
            "anyOf": [
                { "type": "string" },
                {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string" },
                        "title": { "type": "string" },
                        "status": { "type": "string", "enum": ["pending", "in_progress", "completed", "failed"] },
                        "detail": { "type": "string" }
                    },
                    "required": ["title"]
                }
            ]
        }
    });
    let category_ids: Vec<&str> = apps::CATEGORIES.iter().map(|c| c.id).collect();
    json!([
        {
            "name": "widget_set",
            "title": "Crear o actualizar un widget",
            "description": "Muestra o actualiza un widget en el escritorio de LightDesktop. Úsalo para enseñar al usuario el progreso de una tarea larga, una lista de tareas, una métrica o una nota. Llamar otra vez con el mismo id lo actualiza.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Identificador estable del widget (p. ej. 'build-api')." },
                    "title": { "type": "string" },
                    "source": { "type": "string", "description": "Quién lo publica (p. ej. 'Claude Code', 'CI')." },
                    "kind": { "type": "string", "enum": ["tasks", "progress", "metric", "text"], "description": "Si se omite se deduce de los campos enviados." },
                    "tasks": task_items,
                    "progress": { "type": "number", "description": "Avance de 0 a 1 (o de 0 a 100)." },
                    "value": { "type": ["string", "number"], "description": "Valor grande para kind=metric." },
                    "unit": { "type": "string" },
                    "text": { "type": "string", "description": "Texto libre (máx. 600 caracteres)." },
                    "ttl_seconds": { "type": "integer", "description": "El widget desaparece solo pasado este tiempo." }
                },
                "required": ["id"]
            }
        },
        {
            "name": "widget_remove",
            "title": "Quitar un widget",
            "description": "Elimina un widget del escritorio por su id.",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] }
        },
        {
            "name": "widget_list",
            "title": "Listar widgets y sesiones",
            "description": "Devuelve los widgets publicados y las sesiones de agentes que LightDesktop está mostrando.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "notify",
            "title": "Aviso en pantalla",
            "description": "Muestra un aviso breve en una esquina de la pantalla, por encima de las ventanas (por ejemplo, al terminar una tarea larga). Con un juego o un vídeo a pantalla completa espera a que termine.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "message": { "type": "string" },
                    "level": { "type": "string", "enum": ["info", "success", "warning", "error"] },
                    "seconds": { "type": "integer", "description": "Duración en pantalla (2-60, por defecto 8)." },
                    "open": { "type": "string", "enum": ["director", "library", "agents", "device", "optimize", "settings"], "description": "Pestaña del Director que se abre al pulsarlo (opcional)." }
                },
                "required": ["title"]
            }
        },
        {
            "name": "system_status",
            "title": "Estado del equipo",
            "description": "CPU, memoria, discos, batería, salud del dispositivo y uso de hoy.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "apps_list",
            "title": "Aplicaciones instaladas",
            "description": "Lista las aplicaciones detectadas en el equipo con su categoría. Se puede filtrar por categoría o por texto.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category": { "type": "string", "enum": category_ids },
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "description": "Máximo de resultados (por defecto 200)." }
                }
            }
        },
        {
            "name": "app_set_category",
            "title": "Reclasificar una aplicación",
            "description": "Mueve una aplicación a otra categoría del lanzador. Sirve para ordenar lo que la clasificación automática dejó en 'Otros'.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "app": { "type": "string", "description": "Id o nombre de la aplicación." },
                    "category": { "type": "string", "enum": category_ids }
                },
                "required": ["app", "category"]
            }
        },
        {
            "name": "app_launch",
            "title": "Abrir una aplicación",
            "description": "Abre una aplicación del catálogo. Solo funciona si el usuario lo ha permitido en Ajustes > MCP.",
            "inputSchema": { "type": "object", "properties": { "app": { "type": "string" } }, "required": ["app"] }
        },
        {
            "name": "wallpaper_set",
            "title": "Cambiar el fondo",
            "description": "Cambia el estilo del fondo dinámico y/o el color de acento. 'solstice' es un reloj de sol con la hora, 'planets' un planetario con lo que más se usa hoy, 'city' una ciudad que se enciende con la carga y los agentes, 'fold' papel plegado y 'terrain' un relieve. Elige 'astra' para un cielo orbital reproducible según 'seed' y 'rings'. El arco interior sigue el último progreso de widget_set o las tareas de los agentes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "style": { "type": "string", "enum": WallpaperStyle::ALL.map(WallpaperStyle::id) },
                    "orbits": { "type": "boolean", "description": "Compatibilidad con clientes anteriores. true elige Astra y false vuelve a Aurora si Astra estaba activo." },
                    "seed": { "type": "integer", "minimum": 0, "maximum": 4294967295u64 },
                    "rings": { "type": "integer", "minimum": 2, "maximum": 10 },
                    "accent": { "type": "string", "enum": ["lumen", "amber", "violet", "coral", "ice"] }
                }
            }
        }
    ])
}

fn initialize_result(params: &Value) -> Value {
    let requested = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
    let version = if PROTOCOL_VERSIONS.contains(&requested) { requested } else { PROTOCOL_VERSIONS[0] };
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": "lightdesktop", "title": "LightDesktop", "version": env!("CARGO_PKG_VERSION") },
        "instructions": "LightDesktop es el escritorio del usuario. Usa widget_set para que vea el progreso de tareas largas, notify para avisarle al terminar y apps_list/app_set_category para ordenar sus aplicaciones."
    })
}

/// Parte del protocolo que no necesita la app en marcha (la usa también el puente stdio).
/// Devuelve None si el mensaje requiere estado (tools/call) o no se reconoce.
pub fn static_response(msg: &Value) -> Option<Option<Value>> {
    let method = msg.get("method").and_then(Value::as_str)?;
    let id = msg.get("id");
    let Some(id) = id else {
        // Notificación: nunca se responde.
        return Some(None);
    };
    let empty = json!({});
    let params = msg.get("params").unwrap_or(&empty);
    match method {
        "initialize" => Some(Some(rpc_result(id, initialize_result(params)))),
        "ping" => Some(Some(rpc_result(id, json!({})))),
        "tools/list" => Some(Some(rpc_result(id, json!({ "tools": tool_definitions() })))),
        _ => None,
    }
}

/// Procesa un mensaje JSON-RPC. None = no hay nada que responder (notificación).
pub fn handle_message(shared: &Arc<Shared>, msg: &Value) -> Option<Value> {
    if !msg.is_object() || msg.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Some(rpc_error(&Value::Null, -32600, "Petición JSON-RPC no válida"));
    }
    if let Some(response) = static_response(msg) {
        return response;
    }
    let Some(id) = msg.get("id") else { return None };
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        // Respuesta de un cliente a algo que nunca pedimos: se ignora.
        return None;
    };
    let empty = json!({});
    let params = msg.get("params").unwrap_or(&empty);
    match method {
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").unwrap_or(&empty);
            if !tool_definitions().as_array().map_or(false, |t| t.iter().any(|d| d["name"] == name)) {
                return Some(rpc_error(id, -32602, &format!("Herramienta desconocida: {name}")));
            }
            let result = match call_tool(shared, name, args) {
                Ok(text) => text_result(text, false),
                Err(text) => text_result(text, true),
            };
            Some(rpc_result(id, result))
        }
        _ => Some(rpc_error(id, -32601, &format!("Método no soportado: {method}"))),
    }
}

/// Cuerpo HTTP -> respuesta (None = 202 sin cuerpo). Admite lotes.
pub fn handle_payload(shared: &Arc<Shared>, body: &str) -> Option<String> {
    let parsed: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return Some(rpc_error(&Value::Null, -32700, "JSON mal formado").to_string()),
    };
    match parsed {
        Value::Array(items) => {
            if items.is_empty() {
                return Some(rpc_error(&Value::Null, -32600, "Lote vacío").to_string());
            }
            if items.len() > MAX_BATCH {
                return Some(rpc_error(&Value::Null, -32600, "Lote demasiado grande").to_string());
            }
            let responses: Vec<Value> = items.iter().filter_map(|m| handle_message(shared, m)).collect();
            if responses.is_empty() {
                None
            } else {
                Some(Value::Array(responses).to_string())
            }
        }
        other => handle_message(shared, &other).map(|v| v.to_string()),
    }
}

fn arg_str<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn system_status_json(shared: &Arc<Shared>) -> Value {
    let m = shared.metrics.read().clone();
    let probe = shared.probe.read().clone();
    let report = health::evaluate(&m, &probe);
    let today = crate::system::usage::today_key();
    let (active, top) = {
        let usage = shared.usage.lock();
        (usage.day(&today).active_secs, usage.top_apps(&today, 5))
    };
    json!({
        "host": m.host,
        "os": m.os,
        "cpu": { "name": m.cpu_name, "cores": m.cores, "usage_percent": (m.cpu * 10.0).round() / 10.0 },
        "memory": { "used": fmt_bytes(m.mem_used), "total": fmt_bytes(m.mem_total), "used_percent": (m.mem_fraction() * 100.0).round() },
        "gpu": m.gpu.as_ref().map(|g| json!({
            "name": g.name, "usage_percent": (g.usage * 10.0).round() / 10.0,
            "memory_used": fmt_bytes(g.mem_used), "memory_total": if g.mem_total > 0 { json!(fmt_bytes(g.mem_total)) } else { Value::Null },
        })),
        "sampling": match m.sampling {
            crate::system::Sampling::Live => json!({ "mode": "live", "every_secs": 1 }),
            crate::system::Sampling::Slow(secs) => json!({ "mode": "slow", "every_secs": secs }),
            crate::system::Sampling::Paused => json!({ "mode": "paused" }),
            crate::system::Sampling::Spaced(secs) => json!({ "mode": if shared.low_end() { "low_end" } else { "unseen" }, "every_secs": secs }),
        },
        "game": shared.game.read().as_ref().map(|g| json!({ "name": g.name, "foreground": g.foreground })),
        "eco": { "on": shared.config.read().performance.brake_background, "last": *shared.eco_report.read() },
        "disks": m.disks.iter().map(|d| json!({
            "mount": d.mount, "kind": d.kind, "free": fmt_bytes(d.free), "total": fmt_bytes(d.total),
            "used_percent": (d.used_fraction() * 100.0).round(), "removable": d.removable,
        })).collect::<Vec<_>>(),
        "battery": m.battery.map(|b| json!({ "percent": b.percent, "charging": b.charging, "plugged": b.plugged })),
        "uptime": crate::system::fmt_duration(m.uptime_secs),
        "health": {
            "score": report.score,
            "verdict": report.verdict(),
            "checks": report.checks.iter().map(|c| json!({
                "label": c.label, "detail": c.detail,
                "level": match c.level { health::Level::Ok => "ok", health::Level::Warn => "warning", health::Level::Bad => "critical", health::Level::Unknown => "unknown" },
            })).collect::<Vec<_>>(),
        },
        "usage_today": {
            "active": crate::system::fmt_duration(active as u64),
            "top_apps": top.iter().map(|(name, secs)| json!({ "app": name, "time": crate::system::fmt_duration(*secs as u64) })).collect::<Vec<_>>(),
        },
    })
}

fn call_tool(shared: &Arc<Shared>, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "widget_set" => {
            let id = shared.widgets.write().upsert_from_json(args)?;
            shared.repaint_all();
            Ok(format!("Widget '{id}' publicado en el escritorio."))
        }
        "widget_remove" => {
            let id = arg_str(args, "id");
            if id.is_empty() {
                return Err("falta 'id'".into());
            }
            let removed = shared.widgets.write().remove(id);
            shared.repaint_all();
            if removed {
                Ok(format!("Widget '{id}' eliminado."))
            } else {
                Err(format!("No existe ningún widget con id '{id}'."))
            }
        }
        "widget_list" => {
            let state = shared.widgets.read().to_json();
            serde_json::to_string_pretty(&state).map_err(|e| e.to_string())
        }
        "notify" => {
            let title = arg_str(args, "title");
            if title.trim().is_empty() {
                return Err("falta 'title'".into());
            }
            let seconds = args.get("seconds").and_then(Value::as_u64).unwrap_or(8);
            let link = crate::state::Tab::parse(arg_str(args, "open")).map(crate::widgets::ToastLink::Tab);
            shared.toast(title, arg_str(args, "message"), ToastLevel::parse(arg_str(args, "level")), seconds, link);
            Ok("Aviso mostrado.".into())
        }
        "system_status" => serde_json::to_string_pretty(&system_status_json(shared)).map_err(|e| e.to_string()),
        "apps_list" => {
            let cfg = shared.config.read().apps.clone();
            let catalog = shared.catalog.read();
            let category = arg_str(args, "category");
            let wanted = if category.is_empty() {
                None
            } else {
                Some(apps::resolve_category(category).ok_or_else(|| format!("Categoría desconocida: {category}"))?.id)
            };
            let query = normalize(arg_str(args, "query"));
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(200).clamp(1, 1000) as usize;
            let list: Vec<Value> = catalog
                .apps
                .iter()
                .filter(|a| a.visible(&cfg))
                .filter(|a| wanted.map_or(true, |c| a.category(&cfg) == c))
                .filter(|a| match_score(a, &query) > 0)
                .take(limit)
                .map(|a| json!({ "id": a.id, "name": a.name, "category": a.category(&cfg), "source": a.source }))
                .collect();
            let summary = json!({
                "total_visible": catalog.visible_count(&cfg),
                "returned": list.len(),
                "scanning": catalog.scanning,
                "apps": list,
            });
            serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())
        }
        "app_set_category" => {
            let category = apps::resolve_category(arg_str(args, "category"))
                .ok_or_else(|| format!("Categoría desconocida: {}", arg_str(args, "category")))?;
            let (id, app_name) = {
                let catalog = shared.catalog.read();
                let app = catalog.find(arg_str(args, "app")).ok_or_else(|| format!("No encuentro la app '{}'", arg_str(args, "app")))?;
                (app.id.clone(), app.name.clone())
            };
            shared.update_config(|cfg| {
                cfg.apps.overrides.insert(id, category.id.to_string());
            });
            Ok(format!("'{app_name}' ahora está en {}.", category.name))
        }
        "app_launch" => {
            if !shared.config.read().mcp.allow_launch {
                return Err("El usuario no ha permitido abrir aplicaciones por MCP. Se activa en LightDesktop > Ajustes > MCP.".into());
            }
            let id = {
                let catalog = shared.catalog.read();
                catalog.find(arg_str(args, "app")).map(|a| a.id.clone()).ok_or_else(|| format!("No encuentro la app '{}'", arg_str(args, "app")))?
            };
            let app_name = shared.launch_app(&id).unwrap_or_default();
            Ok(format!("Abriendo {app_name}."))
        }
        "wallpaper_set" => {
            let style = arg_str(args, "style");
            let accent = arg_str(args, "accent");
            let orbits = args.get("orbits").map(|v| v.as_bool().ok_or("orbits debe ser booleano")).transpose()?;
            let seed = args.get("seed").map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or("seed fuera de rango")).transpose()?;
            let rings = args.get("rings").map(|v| v.as_u64().filter(|n| (2..=10).contains(n)).ok_or("rings debe estar entre 2 y 10")).transpose()?;
            if style.is_empty() && accent.is_empty() && orbits.is_none() && seed.is_none() && rings.is_none() {
                return Err("indica style, accent, orbits, seed o rings".into());
            }
            let style = if style.is_empty() {
                None
            } else {
                Some(WallpaperStyle::from_id(style).ok_or_else(|| format!("Estilo desconocido: {style}"))?)
            };
            let accent = if accent.is_empty() {
                None
            } else {
                Some(Accent::from_id(accent).ok_or_else(|| format!("Acento desconocido: {accent}"))?)
            };
            shared.update_config(|cfg| {
                if let Some(n) = seed { cfg.desktop.orbit_seed = n; }
                if let Some(n) = rings { cfg.desktop.orbit_count = n as u8; }
                if orbits == Some(true) {
                    cfg.desktop.wallpaper = WallpaperStyle::Astra;
                } else if let Some(s) = style {
                    cfg.desktop.wallpaper = s;
                } else if orbits == Some(false) && cfg.desktop.wallpaper == WallpaperStyle::Astra {
                    cfg.desktop.wallpaper = WallpaperStyle::Aurora;
                }
                if let Some(a) = accent {
                    cfg.accent = a;
                }
            });
            Ok("Fondo actualizado.".into())
        }
        other => Err(format!("Herramienta desconocida: {other}")),
    }
}

// ---------------------------------------------------------------------------
// Servidor HTTP
// ---------------------------------------------------------------------------

/// El nombre de una dirección, sin el puerto.
fn host_name(host: &str) -> &str {
    match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or(""),
        None => host.rsplit_once(':').map_or(host, |(name, _)| name),
    }
}

/// Este equipo, llamado por uno de sus nombres: aquí no se atiende a nadie más.
fn is_local(host: &str) -> bool {
    let name = host_name(host);
    name.eq_ignore_ascii_case("localhost") || matches!(name, "127.0.0.1" | "::1")
}

/// Un navegador dice siempre desde qué página pide las cosas; los demás programas, nunca. Solo
/// valen las páginas de este equipo.
fn origin_allowed(origin: Option<&str>) -> bool {
    let Some(origin) = origin else { return true };
    origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://")).is_some_and(is_local)
}

/// Lo que se comprueba antes de leer el cuerpo. `Some`: rechazada (o ya contestada).
fn gate(shared: &Shared, request: &Request) -> Option<Reply> {
    if !request.header("Host").map_or(true, is_local) || !origin_allowed(request.header("Origin")) {
        return Some(Reply::error(403, "origen no permitido"));
    }
    if request.ends.is_some_and(|(from, here)| !crate::platform::own_client(from, here)) {
        return Some(Reply::error(403, "solo para quien ha abierto LightDesktop"));
    }
    // De una página, solo JSON.
    let from_page = request.header("Origin").is_some() || request.header("Sec-Fetch-Site").is_some();
    let json = request.header("Content-Type").and_then(|kind| kind.split(';').next()).is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json"));
    if request.method == "POST" && from_page && !json {
        return Some(Reply::error(415, "se espera application/json"));
    }
    if request.method == "GET" && (request.path == "/health" || request.path.is_empty()) {
        return Some(Reply::json(200, json!({ "name": "LightDesktop", "version": env!("CARGO_PKG_VERSION"), "mcp": "/mcp" }).to_string()));
    }
    let token = shared.config.read().mcp.token.clone();
    if !token.is_empty() && request.header("Authorization") != Some(format!("Bearer {token}").as_str()) {
        return Some(Reply::error(401, "falta el token o no coincide"));
    }
    None
}

fn serve(shared: &Arc<Shared>, request: &Request) -> Reply {
    let Ok(body) = std::str::from_utf8(&request.body) else {
        return Reply::error(400, "cuerpo ilegible (se espera UTF-8)");
    };
    match (request.method.as_str(), request.path.as_str()) {
        ("POST", "/mcp") => match handle_payload(shared, body) {
            Some(response) => Reply::json(200, response),
            None => Reply::empty(202),
        },
        // No ofrecemos flujo SSE iniciado por el servidor ni sesiones.
        ("GET", "/mcp") | ("DELETE", "/mcp") => Reply::not_allowed("POST"),
        ("POST", "/api/hook") => {
            if let Ok(event) = serde_json::from_str::<Value>(body) {
                let show_prompts = shared.config.read().mcp.show_prompts;
                shared.widgets.write().apply_hook(&event, show_prompts);
                shared.repaint_all();
            }
            Reply::empty(204)
        }
        ("POST", "/api/widget") => match serde_json::from_str::<Value>(body) {
            Ok(args) => {
                let result = shared.widgets.write().upsert_from_json(&args);
                shared.repaint_all();
                match result {
                    Ok(id) => Reply::json(200, json!({ "ok": true, "id": id }).to_string()),
                    Err(error) => Reply::json(400, json!({ "ok": false, "error": error }).to_string()),
                }
            }
            Err(_) => Reply::json(400, json!({ "ok": false, "error": "JSON mal formado" }).to_string()),
        },
        ("POST", "/api/notify") => match serde_json::from_str::<Value>(body) {
            Ok(args) => match call_tool(shared, "notify", &args) {
                Ok(_) => Reply::json(200, json!({ "ok": true }).to_string()),
                Err(error) => Reply::json(400, json!({ "ok": false, "error": error }).to_string()),
            },
            Err(_) => Reply::json(400, json!({ "ok": false, "error": "JSON mal formado" }).to_string()),
        },
        // Lo usa una segunda instancia para traer al frente la que ya está abierta.
        ("POST", "/api/open") => {
            // Cuerpo opcional: {"tab": "library" | "agents" | "device" | "settings" | "director"}, o
            // "windows" para el selector de ventanas.
            let tab = serde_json::from_str::<Value>(body).ok().and_then(|v| v.get("tab").and_then(Value::as_str).map(str::to_string));
            if tab.as_deref() == Some("windows") {
                shared.switcher_show(crate::platform::cursor_monitor());
            } else {
                shared.open_launcher(tab.as_deref().and_then(crate::state::Tab::parse));
            }
            Reply::empty(204)
        }
        ("POST", "/api/close") => {
            shared.close_launcher();
            Reply::empty(204)
        }
        // Actualización: {"action": "check" | "install" | "restart"}.
        ("POST", "/api/update") => {
            use crate::update::{Command, Phase};
            let action = serde_json::from_str::<Value>(body).ok().and_then(|v| v.get("action").and_then(Value::as_str).map(str::to_string)).unwrap_or_else(|| "check".into());
            let result = match action.as_str() {
                "check" | "install" => {
                    let command = if action == "install" { Command::Install } else { Command::Check };
                    if shared.request_update(command) { Ok(()) } else { Err("las actualizaciones no están en marcha".to_string()) }
                }
                // Solo si hay una versión instalada esperando.
                "restart" if shared.update.read().phase == Phase::Ready => crate::update::restart(shared),
                "restart" => Err("no hay ninguna versión instalada pendiente de reiniciar".to_string()),
                _ => Err("acción desconocida".to_string()),
            };
            match result {
                Ok(()) => Reply::json(200, json!({ "ok": true }).to_string()),
                Err(error) => Reply::json(400, json!({ "ok": false, "error": error }).to_string()),
            }
        }
        ("GET", "/api/state") => {
            let mut state = shared.widgets.read().to_json();
            state["system"] = system_status_json(shared);
            state["shell"] = crate::shell::status_json();
            state["shell"]["switcher"] = json!({ "open": shared.switcher.lock().as_ref().map(|s| json!({ "windows": s.windows.len(), "index": s.index, "title": s.windows.get(s.index).map(|w| w.title.clone()) })), "previews": crate::platform::preview_count(), "closed": shared.switcher_closed.lock().map(|(why, ms)| json!({ "why": why, "after_ms": ms })), "focus": shared.switcher_focus.lock().as_ref().map(|(times, ms, front)| json!({ "retaken": times, "after_ms": ms, "from": front })) });
            state["shell"]["hotkeys"] = crate::platform::hotkey_report()
                .iter()
                .map(|key| json!({ "id": key.id, "keys": key.keys, "action": key.hotkey.what(), "registered": key.ok }))
                .collect();
            {
                let (win_down, win_taps, win_broken_by, tasklist) = crate::platform::key_stats();
                let (hook_events, hook_flashes) = crate::platform::hook_stats();
                state["shell"]["keys"] = json!({ "win_down": win_down, "win_taps": win_taps, "win_broken_by": win_broken_by, "tasklist": tasklist, "hook_events": hook_events, "hook_flashes": hook_flashes, "hook_codes": format!("{:#x}", crate::platform::hook_codes()), "task_manager": crate::platform::is_task_manager() });
            }
            {
                use std::sync::atomic::Ordering::Relaxed;
                let beat = &shared.ui_beat;
                state["own_memory"] = {
                    let (active, reserved) = crate::platform::own_memory();
                    let mb = |bytes: u64| (bytes as f64 / 104_857.6).round() / 10.0;
                    json!({ "active_mb": active.map(mb), "reserved_mb": mb(reserved), "drawn_with": shared.drawn_with.get() })
                };
                state["ui"] = json!({
                    "frames": beat.frames.load(Relaxed),
                    "logic": beat.logic.load(Relaxed),
                    "idle_ms": beat.last_frame.lock().elapsed().as_millis() as u64,
                    "minimized": beat.minimized.load(Relaxed),
                    "director_open": shared.ui.lock().launcher_open,
                    "director_frames": beat.director_frames.load(Relaxed),
                    "desktop_frames": beat.desktop_frames.load(Relaxed),
                    "software_drawing": crate::theme::software_drawing(),
                    "director_ms": beat.director_ms.load(Relaxed),
                    "reader": crate::platform::reader_active(),
                    "text_scale": crate::ui::access::text_scale(),
                    "turns_given": beat.turns_given.load(Relaxed),
                });
            }
            state["shell"]["work_areas"] = json!(crate::platform::work_areas());
            state["shell"]["docked"] = crate::platform::docked_bars().iter().map(|(edge, rect)| json!({ "edge": edge, "rect": rect })).collect();
            state["shell"]["power"] = crate::platform::power_available().iter().map(|action| action.id()).collect();
            {
                let quick = *shared.quick.read();
                state["shell"]["quick"] = json!({
                    "volume": quick.volume.map(|v| json!({ "percent": (v.level * 100.0).round() as u32, "muted": v.muted })),
                    "network": quick.network.id(),
                });
                // Solo si suena algo: qué es no sale de la interfaz.
                state["shell"]["media"] = json!({ "sounding": shared.media.sounding() });
                let info = shared.panel_info.read();
                state["shell"]["panel"] = json!({
                    "monitor": shared.panel_monitor(),
                    "closed": *shared.panel_closed.lock(),
                    "output": info.output,
                    "network": info.network.is_some(),
                    "brightness": info.brightness.map(|level| (level * 100.0).round() as u32),
                    "bluetooth": info.bluetooth.as_ref().map(|b| b.on),
                });
            }
            {
                let items = shared.desktop_items.read();
                state["shell"]["desktop"] = json!({
                    "items": items.len(),
                    "names": items.iter().take(60).map(|item| item.name.clone()).collect::<Vec<_>>(),
                    "drawn": crate::ui::icons::stats(),
                });
            }
            state["shell"]["menu"] = crate::ui::bar_menu::report(&shared);
            state["clipboard"] = shared.clipboard_json();
            state["keyboard"] = json!({ "language": shared.language.read().as_ref().map(|l| json!({ "code": l.code, "variant": l.variant })) });
            state["jump_lists"] = crate::ui::jump::stats();
            state["startup"] = shared.startup.read().to_json();
            {
                // Sin títulos: solo cuántas ventanas hay y qué programas piden atención.
                let shell = shared.shell.read();
                state["shell"]["windows"] = json!({
                    "count": shell.windows.len(),
                    "attention": shell.windows.iter().filter(|w| w.attention).map(|w| w.exe.rsplit(['\\', '/']).next().unwrap_or_default().to_string()).collect::<Vec<_>>(),
                    "marks": shell.windows.iter().filter(|w| w.progress.is_some() || w.badge != 0).map(window_marks_json).collect::<Vec<_>>(),
                });
            }
            {
                // Qué hay dibujado y dónde, para las pruebas; tampoco lleva títulos.
                let bar = shared.taskbar.lock();
                state["shell"]["taskbar"] = json!({
                    "buttons": bar.buttons.iter().map(|b| json!({ "monitor": b.monitor, "exe": b.exe.rsplit(['\\', '/']).next().unwrap_or_default(), "key": b.app.key, "app": b.app.id, "name": b.app.label(&b.exe), "own_icon": shared.icons.is_ready(b.app.icon(&b.exe)), "icon": b.app.icon(&b.exe), "windows": b.windows, "rect": b.rect })).collect::<Vec<_>>(),
                    "cards": bar.cards.iter().map(|(hwnd, rect)| json!({ "window": hwnd, "rect": rect })).collect::<Vec<_>>(),
                });
            }
            state["shell"]["watch"] = json!({ "passes": shared.passes.load(Ordering::Relaxed), "notices": crate::platform::notice_counts(), "quick": crate::platform::quick_hears() });
            state["crashes"] = crate::crash::to_json();
            state["update"] = shared.update.read().to_json();
            state["tray"] = json!({
                "active": crate::platform::tray_active(),
                "icons": crate::platform::tray_icons().iter().map(|i| json!({ "tip": i.tip, "has_image": i.image != 0 })).collect::<Vec<_>>(),
            });
            Reply::json(200, state.to_string())
        }
        _ => Reply::error(404, "ruta desconocida"),
    }
}

/// Arranca el servidor en 127.0.0.1. Si el puerto está ocupado prueba los 9 siguientes.
pub fn spawn_server(shared: Arc<Shared>) {
    let (enabled, base) = {
        let cfg = shared.config.read();
        (cfg.mcp.enabled, cfg.mcp.port)
    };
    if !enabled {
        return;
    }
    let _ = std::thread::Builder::new().name("ld-mcp".into()).spawn(move || {
        let Some((listener, port)) = (base..base.saturating_add(10)).find_map(|port| Some((TcpListener::bind(("127.0.0.1", port)).ok()?, port))) else {
            eprintln!("MCP: no hay ningún puerto libre entre {base} y {}", base.saturating_add(9));
            shared.toast(
                "MCP sin puerto libre",
                &format!("No se pudo abrir ningún puerto entre {base} y {}.", base.saturating_add(9)),
                ToastLevel::Warning,
                12,
                None,
            );
            return;
        };
        shared.mcp_port.store(port, Ordering::Relaxed);
        let _ = write_atomic(&runtime_file(), json!({ "port": port, "pid": std::process::id() }).to_string().as_bytes());

        // Se reciben varias a la vez, pero se atienden de una en una.
        let turn = parking_lot::Mutex::new(());
        let doorman = shared.clone();
        http::run(listener, http::Limits::default(), move |request| gate(&doorman, request), move |request| {
            let _turn = turn.lock();
            serve(&shared, request)
        });
    });
}

/// Al salir: que nadie busque ya el servidor en ese puerto.
pub fn close(shared: &Shared) {
    if shared.mcp_port.load(Ordering::Relaxed) != 0 {
        let _ = std::fs::remove_file(runtime_file());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn shared() -> Arc<Shared> {
        let dir = std::env::temp_dir().join(format!("ld-mcp-test-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::env::set_var("LIGHTDESKTOP_DATA_DIR", &dir);
        let shared = Shared::new(Config::default(), false);
        shared.catalog.write().replace(apps::build_catalog(apps::demo_apps()));
        Arc::new(shared)
    }

    fn call(shared: &Arc<Shared>, name: &str, args: Value) -> Value {
        let msg = json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": name, "arguments": args } });
        handle_message(shared, &msg).unwrap()["result"].clone()
    }

    #[test]
    fn initialize_negotiates_version() {
        let s = shared();
        let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } });
        let r = handle_message(&s, &msg).unwrap();
        assert_eq!(r["id"], 1);
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(r["result"]["serverInfo"]["name"], "lightdesktop");

        let msg = json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } });
        assert_eq!(handle_message(&s, &msg).unwrap()["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
    }

    #[test]
    fn notifications_get_no_response_and_unknown_methods_error() {
        let s = shared();
        assert!(handle_message(&s, &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
        assert!(handle_payload(&s, r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        let r = handle_message(&s, &json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" })).unwrap();
        assert_eq!(r["error"]["code"], -32601);
        let r: Value = serde_json::from_str(&handle_payload(&s, "{no es json").unwrap()).unwrap();
        assert_eq!(r["error"]["code"], -32700);
        let r = handle_message(&s, &json!({ "id": 3, "method": "ping" })).unwrap();
        assert_eq!(r["error"]["code"], -32600);
    }

    #[test]
    fn tools_list_has_valid_schemas() {
        let s = shared();
        let r = handle_message(&s, &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })).unwrap();
        let tools = r["result"]["tools"].as_array().unwrap();
        assert!(tools.len() >= 8);
        for tool in tools {
            assert!(tool["name"].is_string());
            assert!(tool["description"].as_str().unwrap().len() > 10);
            assert_eq!(tool["inputSchema"]["type"], "object");
        }
    }

    #[test]
    fn widget_tools_roundtrip() {
        let s = shared();
        let r = call(&s, "widget_set", json!({ "id": "deploy", "title": "Despliegue", "progress": 0.5 }));
        assert_eq!(r["isError"], false);
        assert_eq!(s.widgets.read().widgets.len(), 1);

        let listed = call(&s, "widget_list", json!({}));
        assert!(listed["content"][0]["text"].as_str().unwrap().contains("Despliegue"));

        assert_eq!(call(&s, "widget_set", json!({ "title": "sin id" }))["isError"], true);
        assert_eq!(call(&s, "widget_remove", json!({ "id": "deploy" }))["isError"], false);
        assert_eq!(call(&s, "widget_remove", json!({ "id": "deploy" }))["isError"], true);
    }

    #[test]
    fn unknown_tool_is_a_protocol_error() {
        let s = shared();
        let msg = json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": "rm_rf", "arguments": {} } });
        assert_eq!(handle_message(&s, &msg).unwrap()["error"]["code"], -32602);
    }

    #[test]
    fn apps_can_be_listed_and_recategorized() {
        let s = shared();
        let r = call(&s, "apps_list", json!({ "category": "Juegos" }));
        let text = r["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("Steam"), "{text}");
        assert!(!text.contains("Excel"));

        let r = call(&s, "app_set_category", json!({ "app": "Gestor Interno ACME", "category": "work" }));
        assert_eq!(r["isError"], false, "{r}");
        let cfg = s.config.read().apps.clone();
        let catalog = s.catalog.read();
        assert_eq!(catalog.find("gestor interno acme").unwrap().category(&cfg), "work");

        drop(catalog);
        assert_eq!(call(&s, "app_set_category", json!({ "app": "Steam", "category": "inventada" }))["isError"], true);
        assert_eq!(call(&s, "app_set_category", json!({ "app": "no-existe-xyz", "category": "work" }))["isError"], true);
    }

    #[test]
    fn launch_is_refused_unless_enabled() {
        let s = shared();
        let r = call(&s, "app_launch", json!({ "app": "Steam" }));
        assert_eq!(r["isError"], true);
        assert!(r["content"][0]["text"].as_str().unwrap().contains("Ajustes"));
    }

    #[test]
    fn wallpaper_and_notify() {
        let s = shared();
        assert_eq!(call(&s, "wallpaper_set", json!({ "style": "waves", "accent": "amber" }))["isError"], false);
        assert_eq!(s.config.read().desktop.wallpaper, WallpaperStyle::Waves);
        assert_eq!(s.config.read().accent, Accent::Amber);
        // Lo que se anuncia es justo lo que se acepta.
        let tools = tool_definitions();
        let listed = tools.as_array().unwrap().iter().find(|t| t["name"] == "wallpaper_set").unwrap()["inputSchema"]["properties"]["style"]["enum"].clone();
        assert_eq!(listed.as_array().unwrap().len(), WallpaperStyle::ALL.len());
        for style in listed.as_array().unwrap() {
            assert_eq!(call(&s, "wallpaper_set", json!({ "style": style }))["isError"], false, "{style}");
            assert_eq!(s.config.read().desktop.wallpaper.id(), style);
        }
        assert_eq!(call(&s, "wallpaper_set", json!({ "style": "plasma" }))["isError"], true);
        assert_eq!(call(&s, "wallpaper_set", json!({}))["isError"], true);
        assert_eq!(call(&s, "wallpaper_set", json!({"orbits":true,"seed":17,"rings":7}))["isError"], false);
        assert_eq!(s.view_config().desktop.wallpaper, WallpaperStyle::Astra);
        assert_eq!(call(&s, "wallpaper_set", json!({"style":"waves"}))["isError"], false);
        assert_eq!(s.view_config().desktop.wallpaper, WallpaperStyle::Waves);
        assert_eq!(call(&s, "wallpaper_set", json!({"style":"astra"}))["isError"], false);
        assert_eq!(call(&s, "wallpaper_set", json!({"orbits":false}))["isError"], false);
        assert_eq!(s.view_config().desktop.wallpaper, WallpaperStyle::Aurora);
        assert_eq!(s.view_config().desktop.orbit_count, 7);
        assert_eq!(call(&s, "wallpaper_set", json!({"seed":8,"rings":11}))["isError"], true);
        assert_eq!(s.view_config().desktop.orbit_seed, 17);

        assert_eq!(call(&s, "notify", json!({ "title": "Hecho", "level": "success" }))["isError"], false);
        assert_eq!(s.widgets.read().toasts.len(), 1);
        assert_eq!(call(&s, "notify", json!({ "message": "sin título" }))["isError"], true);
    }

    #[test]
    fn batches_mix_requests_and_notifications() {
        let s = shared();
        let body = r#"[{"jsonrpc":"2.0","id":1,"method":"ping"},{"jsonrpc":"2.0","method":"notifications/initialized"}]"#;
        let r: Value = serde_json::from_str(&handle_payload(&s, body).unwrap()).unwrap();
        assert_eq!(r.as_array().unwrap().len(), 1);

        let many = json!(vec![json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }); MAX_BATCH + 1]).to_string();
        let r: Value = serde_json::from_str(&handle_payload(&s, &many).unwrap()).unwrap();
        assert_eq!(r["error"]["code"], -32600);
    }

    #[test]
    fn only_this_machine_by_name() {
        for host in ["localhost", "LOCALHOST:47821", "127.0.0.1", "127.0.0.1:47821", "[::1]", "[::1]:47821"] {
            assert!(is_local(host), "{host}");
        }
        for host in ["", "example.com", "example.com:47821", "localhost.example.com", "127.0.0.1.example.com:47821", "192.168.1.2:47821", "localhost@example.com", "[fe80::1]:47821"] {
            assert!(!is_local(host), "{host}");
        }
    }

    #[test]
    fn nothing_copied_can_be_asked_for() {
        let s = shared();
        let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
        let tools = handle_message(&s, &msg).unwrap()["result"]["tools"].to_string().to_lowercase();
        assert!(!tools.contains("clipboard") && !tools.contains("portapapeles"));
        // En `/api/state`, solo cuentas y síes o noes.
        fn plain(value: &Value) -> bool {
            value.as_object().is_none_or(|map| map.iter().all(|(key, value)| key == "closed" || value.is_number() || value.is_boolean()))
        }
        assert!(plain(&s.clipboard_json()), "{}", s.clipboard_json());
    }

    #[test]
    fn origin_check_blocks_foreign_sites() {
        assert!(origin_allowed(None));
        assert!(origin_allowed(Some("http://localhost:3000")));
        assert!(origin_allowed(Some("http://127.0.0.1")));
        assert!(origin_allowed(Some("http://[::1]:8080")));
        assert!(!origin_allowed(Some("https://evil.example")));
        assert!(!origin_allowed(Some("http://localhost.evil.example")));
        assert!(!origin_allowed(Some("null")));
    }

    /// El servidor de verdad, en un puerto libre.
    fn live(token: &str) -> (Arc<Shared>, u16) {
        let s = shared();
        {
            let mut cfg = s.config.write();
            cfg.mcp.port = TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
            cfg.mcp.token = token.into();
        }
        spawn_server(s.clone());
        for _ in 0..500 {
            match s.mcp_port.load(Ordering::Relaxed) {
                0 => std::thread::sleep(std::time::Duration::from_millis(10)),
                port => return (s, port),
            }
        }
        panic!("el servidor no arranca");
    }

    fn ask(port: u16, line: &str, headers: &str, body: &str) -> u16 {
        let request = format!("{line} HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n{body}", body.len());
        http::tests::status(&http::tests::send(port, request.as_bytes()))
    }

    #[test]
    fn server_answers_programs_and_not_pages() {
        let (s, port) = live("");
        let host = format!("Host: 127.0.0.1:{port}\r\n");
        let widget = r#"{"id":"backup","title":"Copia de seguridad","progress":0.4}"#;
        // Como lo piden curl, PowerShell, los hooks y un programa sin más.
        assert_eq!(ask(port, "GET /api/state", &host, ""), 200);
        assert_eq!(ask(port, "GET /health", "", ""), 200);
        for kind in ["Content-Type: application/json\r\n", "Content-Type: application/x-www-form-urlencoded\r\n", ""] {
            assert_eq!(ask(port, "POST /api/widget", &format!("{host}{kind}"), widget), 200, "{kind}");
        }
        assert_eq!(s.widgets.read().widgets.len(), 1);
        assert_eq!(client::http_post(port, "/mcp", r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#, "", std::time::Duration::from_secs(5)).unwrap().0, 200);
        assert_eq!(ask(port, "GET /mcp", &host, ""), 405);
        assert_eq!(ask(port, "GET /nada", &host, ""), 404);
        // Mirar no cambia nada: las órdenes van solo por POST.
        for path in ["/api/open", "/api/close", "/api/update", "/api/widget", "/api/notify", "/api/hook"] {
            assert_eq!(ask(port, &format!("GET {path}"), &host, ""), 404, "{path}");
        }

        s.close_launcher();
        let other = format!("Host: example.com:{port}\r\n");
        for line in ["GET /api/state", "GET /health", "POST /api/open", "POST /mcp"] {
            assert_eq!(ask(port, line, &other, ""), 403, "{line}");
        }
        assert_eq!(ask(port, "POST /api/open", &format!("{host}Origin: https://example.com\r\nContent-Type: application/json\r\n"), ""), 403);
        // Una página de este equipo, solo con JSON.
        let page = format!("{host}Origin: http://localhost:3000\r\n");
        assert_eq!(ask(port, "POST /api/widget", &format!("{page}Content-Type: text/plain\r\n"), widget), 415);
        assert_eq!(ask(port, "POST /api/widget", &format!("{host}Sec-Fetch-Site: cross-site\r\n"), widget), 415);
        assert_eq!(ask(port, "POST /api/widget", &format!("{page}Content-Type: application/json; charset=utf-8\r\n"), widget), 200);
        assert_eq!(ask(port, "OPTIONS /api/widget", &page, ""), 404);
        assert!(!s.ui.lock().launcher_open);
    }

    #[test]
    fn token_is_required_when_set() {
        let (_s, port) = live("secreto");
        assert_eq!(ask(port, "GET /api/state", "", ""), 401);
        assert_eq!(ask(port, "GET /api/state", "Authorization: Bearer otro\r\n", ""), 401);
        assert_eq!(ask(port, "GET /api/state", "Authorization: Bearer secreto\r\n", ""), 200);
        assert_eq!(ask(port, "GET /health", "", ""), 200);
    }
}
