# Agentes y MCP

![Pestaña Agentes: sesiones de Claude Code, widgets externos y cómo conectarse](agentes.jpg)

LightDesktop escucha solo en `127.0.0.1` (puerto 47821 por defecto). La pestaña **Agentes** del Director tiene estos mismos fragmentos con tu puerto y tu ruta, listos para copiar.

## Claude Code: tareas en vivo (hooks)

Con esto en `~/.claude/settings.json` (en Windows, `%USERPROFILE%\.claude\settings.json`), cada sesión de Claude Code aparece en el escritorio con su proyecto, lo que está haciendo y su lista de tareas, sin que el modelo tenga que hacer nada:

```json
{
  "hooks": {
    "SessionStart":     [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "UserPromptSubmit": [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "PreToolUse":       [{ "matcher": "*", "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "PostToolUse":      [{ "matcher": "*", "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "TaskCreated":      [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "TaskCompleted":    [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "Notification":     [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "Stop":             [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "SessionEnd":       [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }]
  }
}
```

El hook solo observa: lee el evento, lo reenvía a LightDesktop y termina con código 0 sin escribir nada, así que no aprueba ni bloquea ninguna herramienta. Si LightDesktop está cerrado, no hace nada. El texto de tus prompts solo se muestra si lo dejas activado en Ajustes › Agentes y MCP.

El ejecutable va en `command` y `hook` en `args`: así Claude Code lo lanza directamente, sin Git Bash ni PowerShell de por medio, y no aparece ninguna ventana de comandos en cada acción. Tampoco hacen falta comillas si la ruta tiene espacios.

**Si ves ventanas de comandos que se abren y se cierran** cada vez que Claude Code hace algo, tienes el fragmento antiguo (`"command": "…LightDesktop.exe hook"`, todo junto): sustitúyelo por este. La pestaña Agentes avisa cuando lo detecta. La forma con `args` necesita un Claude Code reciente.

## Claude Code: herramientas MCP

```
claude mcp add --transport http --scope user lightdesktop http://127.0.0.1:47821/mcp
```

Con esto Claude puede usar:

| Herramienta | Para qué |
|---|---|
| `widget_set` | Crear o actualizar un widget: lista de tareas, progreso, métrica o texto |
| `widget_remove`, `widget_list` | Quitar un widget; ver lo que hay publicado |
| `notify` | Un aviso breve en el escritorio |
| `system_status` | CPU, memoria, discos, batería, salud y uso de hoy |
| `apps_list`, `app_set_category` | Consultar el catálogo y recolocar apps mal clasificadas |
| `app_launch` | Abrir una app. Desactivado salvo que lo permitas en Ajustes › Agentes y MCP |
| `wallpaper_set` | Cambiar el fondo o el color de acento |

## Claude Desktop y otros clientes MCP

Para clientes que solo aceptan servidores por línea de comandos, el propio ejecutable hace de puente stdio:

```json
{
  "mcpServers": {
    "lightdesktop": {
      "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe",
      "args": ["mcp"]
    }
  }
}
```

En Claude Code, lo mismo sería `claude mcp add --transport stdio --scope user lightdesktop -- "C:/ruta/LightDesktop.exe" mcp`.

## Cualquier otra aplicación

Sin MCP, basta una petición HTTP local. En PowerShell:

```powershell
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:47821/api/widget -ContentType 'application/json' -Body '{"id":"backup","title":"Copia de seguridad","progress":0.4}'
```

| Ruta | |
|---|---|
| `POST /api/widget` | Crea o actualiza un widget (mismos campos que `widget_set`) |
| `POST /api/notify` | Muestra un aviso: `{"title": "...", "message": "..."}` |
| `POST /api/hook` | Recibe un evento de hook de Claude Code |
| `POST /api/open` | Abre el Director; opcional `{"tab": "library"}`, o `"windows"` para el selector de ventanas |
| `POST /api/close` | Cierra el Director |
| `POST /api/update` | Actualizaciones: `{"action": "check"}`, `"install"` o `"restart"` (reinicia para usar la versión ya instalada) |
| `GET /api/state` | Widgets, sesiones, estado del sistema, actualizaciones, iconos de la bandeja propia y la memoria que ocupa LightDesktop (`own_memory`) en JSON |
| `POST /mcp` | MCP por HTTP (JSON-RPC) |

Seguridad: el servidor no acepta conexiones de fuera del equipo ni de otras cuentas de Windows abiertas en él, solo atiende a quien lo llama `127.0.0.1`, `localhost` o `[::1]` (cabecera `Host`), rechaza las peticiones que lleguen desde una página web de fuera (cabecera `Origin`), limita el tamaño y la duración de cada petición, y admite un token opcional (Ajustes › Agentes y MCP) que entonces hay que enviar como `Authorization: Bearer …`.

**Sobre «Claude Duet» y otros asistentes:** LightDesktop no depende de ningún producto concreto. Todo lo que hable MCP (HTTP o stdio) o pueda hacer un `POST` local puede publicar widgets. La integración que está hecha a medida y probada con eventos reales es la de Claude Code mediante hooks.
