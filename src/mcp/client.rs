//! Lado cliente: el puente MCP por stdio (`LightDesktop.exe mcp`) y el reenvío de hooks
//! de Claude Code (`LightDesktop.exe hook`). Ambos hablan con la app ya abierta por HTTP local.

use super::{runtime_file, static_response};
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

fn running_port() -> Option<u16> {
    let text = std::fs::read_to_string(runtime_file()).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    v.get("port")?.as_u64().and_then(|p| u16::try_from(p).ok())
}

fn token() -> String {
    crate::config::Config::peek().mcp.token
}

/// POST mínimo sobre HTTP/1.1. Devuelve (código, cuerpo).
pub fn http_post(port: u16, path: &str, body: &str, token: &str, timeout: Duration) -> std::io::Result<(u16, String)> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, timeout)?;
    stream.set_read_timeout(Some(timeout.max(Duration::from_secs(1)) * 4))?;
    stream.set_write_timeout(Some(timeout))?;
    let auth = if token.is_empty() { String::new() } else { format!("Authorization: Bearer {token}\r\n") };
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nAccept: application/json\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(request.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    stream.flush()?;

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    parse_response(&raw).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "respuesta HTTP no válida"))
}

fn parse_response(raw: &[u8]) -> Option<(u16, String)> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..split]).ok()?;
    let status: u16 = head.lines().next()?.split_whitespace().nth(1)?.parse().ok()?;
    let mut body = &raw[split + 4..];
    let length = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok());
    if let Some(len) = length {
        if len <= body.len() {
            body = &body[..len];
        }
    }
    Some((status, String::from_utf8_lossy(body).to_string()))
}

fn offline_response(msg: &Value) -> Option<Value> {
    if let Some(response) = static_response(msg) {
        return response;
    }
    let id = msg.get("id")?;
    if msg.get("method").and_then(Value::as_str) == Some("tools/call") {
        return Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "content": [{ "type": "text", "text": "LightDesktop no está abierto en este equipo. Ábrelo y vuelve a intentarlo." }],
                "isError": true
            }
        }));
    }
    Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Método no soportado" } }))
}

/// Puente stdio <-> HTTP: una línea JSON-RPC por mensaje, como pide el transporte stdio de MCP.
pub fn run_stdio_bridge() -> i32 {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let token = token();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let forwarded = running_port().and_then(|port| http_post(port, "/mcp", line, &token, Duration::from_secs(5)).ok());
        let reply: Option<String> = match forwarded {
            Some((200, body)) if !body.trim().is_empty() => Some(body.trim().to_string()),
            Some((202, _)) | Some((200, _)) => None,
            Some((401, _)) => serde_json::from_str::<Value>(line).ok().and_then(|msg| {
                msg.get("id").map(|id| {
                    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32001, "message": "LightDesktop rechazó el token MCP" } })
                        .to_string()
                })
            }),
            _ => match serde_json::from_str::<Value>(line) {
                Ok(Value::Array(items)) => {
                    let replies: Vec<Value> = items.iter().filter_map(offline_response).collect();
                    if replies.is_empty() {
                        None
                    } else {
                        Some(Value::Array(replies).to_string())
                    }
                }
                Ok(msg) => offline_response(&msg).map(|v| v.to_string()),
                Err(_) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "JSON mal formado" } }).to_string()),
            },
        };
        if let Some(reply) = reply {
            let mut out = stdout.lock();
            if writeln!(out, "{reply}").is_err() || out.flush().is_err() {
                break;
            }
        }
    }
    0
}

/// Reenvía a la app el JSON que Claude Code pasa a sus hooks. Nunca falla ni escribe nada:
/// un hook no debe frenar ni alterar la sesión del agente.
/// Pide a la instancia abierta que muestre el Director. `false` si no responde.
pub fn ask_running_instance_to_open() -> bool {
    match running_port() {
        Some(port) => http_post(port, "/api/open", "", &token(), Duration::from_millis(600)).is_ok(),
        None => false,
    }
}

pub fn run_hook() -> i32 {
    let mut input = String::new();
    let _ = std::io::stdin().lock().take(4 * 1024 * 1024).read_to_string(&mut input);
    if input.trim().is_empty() {
        return 0;
    }
    if let Some(port) = running_port() {
        let _ = http_post(port, "/api/hook", &input, &token(), Duration::from_millis(400));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_responses() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}extra";
        assert_eq!(parse_response(raw), Some((200, "{}".to_string())));
        let raw = b"HTTP/1.1 202 Accepted\r\n\r\n";
        assert_eq!(parse_response(raw), Some((202, String::new())));
        assert_eq!(parse_response(b"basura"), None);
    }

    #[test]
    fn offline_bridge_still_describes_itself() {
        let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} });
        assert_eq!(offline_response(&init).unwrap()["result"]["serverInfo"]["name"], "lightdesktop");
        let list = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
        assert!(offline_response(&list).unwrap()["result"]["tools"].is_array());
        let call = json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "notify" } });
        assert_eq!(offline_response(&call).unwrap()["result"]["isError"], true);
        assert!(offline_response(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    }

    #[test]
    fn end_to_end_over_http() {
        // Servidor real en un puerto libre + cliente propio: comprueba el camino completo.
        let dir = std::env::temp_dir().join(format!("ld-e2e-{}", std::process::id()));
        std::env::set_var("LIGHTDESKTOP_DATA_DIR", &dir);
        let mut cfg = crate::config::Config::default();
        cfg.mcp.port = 47990;
        let shared = std::sync::Arc::new(crate::state::Shared::new(cfg, false));
        crate::mcp::spawn_server(shared.clone());

        let mut port = 0;
        for _ in 0..100 {
            port = shared.mcp_port.load(std::sync::atomic::Ordering::Relaxed);
            if port != 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_ne!(port, 0, "el servidor no arrancó");

        let t = Duration::from_secs(2);
        let (status, body) = http_post(port, "/mcp", r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#, "", t).unwrap();
        assert_eq!(status, 200);
        assert!(body.contains("widget_set"));

        let (status, _) = http_post(port, "/mcp", r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, "", t).unwrap();
        assert_eq!(status, 202);

        let hook = r#"{"session_id":"abc","cwd":"/tmp/demo","hook_event_name":"UserPromptSubmit","prompt":"hola"}"#;
        let (status, _) = http_post(port, "/api/hook", hook, "", t).unwrap();
        assert_eq!(status, 204);
        assert_eq!(shared.widgets.read().sessions[0].project, "demo");

        let (status, body) = http_post(port, "/api/widget", r#"{"id":"w","value":42,"unit":"%"}"#, "", t).unwrap();
        assert_eq!(status, 200, "{body}");
        assert_eq!(shared.widgets.read().widgets[0].value, "42");

        let (status, _) = http_post(port, "/nada", "{}", "", t).unwrap();
        assert_eq!(status, 404);

        // Con token configurado, sin cabecera no se entra.
        shared.config.write().mcp.token = "secreto".into();
        let (status, _) = http_post(port, "/mcp", r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#, "", t).unwrap();
        assert_eq!(status, 401);
        let (status, _) = http_post(port, "/mcp", r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#, "secreto", t).unwrap();
        assert_eq!(status, 200);

        shared.request_quit();
    }
}
