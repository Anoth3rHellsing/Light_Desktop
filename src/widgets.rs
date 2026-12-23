//! Widgets que llegan desde fuera: herramientas MCP, la API local y los hooks de Claude Code.

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const MAX_WIDGETS: usize = 24;
const MAX_TASKS: usize = 40;
const MAX_TEXT: usize = 600;
const SESSION_TTL: Duration = Duration::from_secs(6 * 3600);
const ENDED_TTL: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
}

impl TaskStatus {
    pub fn parse(text: &str) -> TaskStatus {
        match text.trim().to_lowercase().replace(['-', ' '], "_").as_str() {
            "in_progress" | "running" | "active" | "doing" | "working" | "en_curso" => TaskStatus::InProgress,
            "completed" | "complete" | "done" | "success" | "ok" | "hecho" | "completada" => TaskStatus::Completed,
            "failed" | "error" | "blocked" | "cancelled" | "canceled" | "fallida" => TaskStatus::Failed,
            _ => TaskStatus::Pending,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct TaskItem {
    pub id: String,
    pub title: String,
    pub status: TaskStatus,
    pub detail: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
    Tasks,
    Progress,
    Metric,
    Text,
}

impl WidgetKind {
    pub fn parse(text: &str) -> Option<WidgetKind> {
        match text.trim().to_lowercase().as_str() {
            "tasks" | "list" | "todo" | "todos" => Some(WidgetKind::Tasks),
            "progress" => Some(WidgetKind::Progress),
            "metric" | "value" | "stat" => Some(WidgetKind::Metric),
            "text" | "note" | "markdown" => Some(WidgetKind::Text),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Widget {
    pub id: String,
    pub title: String,
    pub source: String,
    pub kind: WidgetKind,
    pub tasks: Vec<TaskItem>,
    pub progress: Option<f32>,
    pub text: String,
    pub value: String,
    pub unit: String,
    pub updated: Instant,
    pub expires: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Working,
    /// El agente espera algo del usuario (permiso, respuesta…).
    Attention,
    /// Ha terminado el turno y espera el siguiente mensaje.
    Idle,
    Ended,
}

impl AgentStatus {
    pub fn label(self) -> &'static str {
        match self {
            AgentStatus::Working => "Trabajando",
            AgentStatus::Attention => "Te necesita",
            AgentStatus::Idle => "En espera",
            AgentStatus::Ended => "Terminada",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AgentSession {
    pub id: String,
    pub source: String,
    pub project: String,
    pub cwd: String,
    pub status: AgentStatus,
    pub activity: String,
    pub prompt: String,
    pub tasks: Vec<TaskItem>,
    pub tools_used: u32,
    pub started: Instant,
    pub updated: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToastLevel {
    Info,
    Success,
    Warning,
    Error,
}

impl ToastLevel {
    pub fn parse(text: &str) -> ToastLevel {
        match text.trim().to_lowercase().as_str() {
            "success" | "ok" | "done" => ToastLevel::Success,
            "warning" | "warn" => ToastLevel::Warning,
            "error" | "fail" | "failed" => ToastLevel::Error,
            _ => ToastLevel::Info,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            ToastLevel::Info => "info",
            ToastLevel::Success => "success",
            ToastLevel::Warning => "warning",
            ToastLevel::Error => "error",
        }
    }
}

/// A dónde lleva un aviso al pulsarlo.
#[derive(Clone, Debug, PartialEq)]
pub enum ToastLink {
    /// Una pestaña del Director.
    Tab(crate::state::Tab),
    /// Una sección de Ajustes.
    Settings(crate::ui::settings::Section),
    /// Una carpeta o un archivo.
    Path(String),
    /// Una unidad que se ha conectado.
    Drive(char),
    /// El icono de la bandeja que lo mandó: el programa decide qué hacer con el clic.
    TrayIcon(u64),
}

/// Lo que tarda un aviso en aparecer y en irse.
pub const TOAST_FADE: Duration = Duration::from_millis(180);
/// Al dejar de señalarlo le queda al menos esto: que no se vaya de golpe.
const TOAST_AFTER_HOVER: Duration = Duration::from_secs(2);
/// Avisos esperando a la vez; los que llegan de más desplazan al más antiguo sin enseñar.
const MAX_TOASTS: usize = 8;
const MAX_NOTICES: usize = 20;

/// Un aviso pendiente o a la vista. Su tiempo solo corre mientras se ve.
#[derive(Clone, Debug)]
pub struct Toast {
    pub id: u64,
    pub title: String,
    pub message: String,
    pub level: ToastLevel,
    pub link: Option<ToastLink>,
    created: Instant,
    left: Duration,
    /// Desde cuándo corre su tiempo.
    since: Option<Instant>,
    /// Desde cuándo está a la vista.
    shown: Option<Instant>,
    closing: bool,
}

impl Toast {
    pub fn is_shown(&self) -> bool {
        self.shown.is_some()
    }

    pub fn remaining(&self, now: Instant) -> Duration {
        self.left.saturating_sub(self.since.map_or(Duration::ZERO, |t| now.saturating_duration_since(t)))
    }

    /// 0..1: entra y sale con un fundido corto.
    pub fn opacity(&self, now: Instant) -> f32 {
        let age = self.shown.map_or(Duration::ZERO, |t| now.saturating_duration_since(t));
        let fade = TOAST_FADE.as_secs_f32();
        (age.as_secs_f32() / fade).min(self.remaining(now).as_secs_f32() / fade).min(1.0)
    }

    fn run(&mut self, now: Instant) {
        self.shown.get_or_insert(now);
        self.since.get_or_insert(now);
    }

    fn pause(&mut self, now: Instant) {
        if self.since.is_some() && !self.closing {
            self.left = self.remaining(now).max(TOAST_AFTER_HOVER);
            self.since = None;
        }
    }

    /// Un aviso que no se ha podido enseñar deja de tener sentido pasado un rato: antes si solo
    /// informaba, más tarde si pedía hacer algo.
    fn is_stale(&self, now: Instant) -> bool {
        let keep = match self.level {
            ToastLevel::Info | ToastLevel::Success => 10 * 60,
            ToastLevel::Warning | ToastLevel::Error => 60 * 60,
        };
        self.shown.is_none() && now.saturating_duration_since(self.created) > Duration::from_secs(keep)
    }
}

/// Un aviso ya recibido, para el historial.
#[derive(Clone, Debug)]
pub struct Notice {
    pub id: u64,
    pub title: String,
    pub message: String,
    pub level: ToastLevel,
    pub link: Option<ToastLink>,
    pub at: chrono::DateTime<chrono::Local>,
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct AgentSummary {
    pub sessions: usize,
    pub working: usize,
    pub attention: usize,
    pub tasks_done: usize,
    pub tasks_total: usize,
}

#[derive(Default)]
pub struct WidgetStore {
    pub widgets: Vec<Widget>,
    pub sessions: Vec<AgentSession>,
    /// Avisos por enseñar o a la vista, del más antiguo al más reciente.
    pub toasts: Vec<Toast>,
    /// Los últimos avisos recibidos, el más reciente al final (no se guardan en disco).
    pub notices: VecDeque<Notice>,
    last_toast: u64,
    /// Instante del último evento de un agente: el fondo "late" con ello.
    pub last_pulse: Option<Instant>,
}

fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn one_line(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    clip(&flat, max)
}

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or(path)
}

/// Convierte la lista de tareas que mandan los clientes: cadenas sueltas u objetos.
pub fn parse_tasks(value: Option<&Value>) -> Vec<TaskItem> {
    let Some(items) = value.and_then(Value::as_array) else { return Vec::new() };
    items
        .iter()
        .take(MAX_TASKS)
        .enumerate()
        .filter_map(|(i, item)| match item {
            Value::String(title) => Some(TaskItem {
                id: (i + 1).to_string(),
                title: one_line(title, 140),
                status: TaskStatus::Pending,
                detail: String::new(),
            }),
            Value::Object(_) => {
                let title = ["title", "content", "subject", "name", "text"]
                    .iter()
                    .map(|k| str_of(item, k))
                    .find(|s| !s.is_empty())?;
                let id = match item.get("id") {
                    Some(Value::String(s)) => clip(s, 80),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => (i + 1).to_string(),
                };
                Some(TaskItem {
                    id,
                    title: one_line(title, 140),
                    status: TaskStatus::parse(str_of(item, "status")),
                    detail: one_line(str_of(item, "detail"), 140),
                })
            }
            _ => None,
        })
        .collect()
}

impl WidgetStore {
    /// Crea o actualiza un widget a partir de los argumentos de `widget_set`.
    pub fn upsert_from_json(&mut self, args: &Value) -> Result<String, String> {
        let id = one_line(str_of(args, "id"), 64);
        if id.is_empty() {
            return Err("falta 'id'".into());
        }
        let tasks = parse_tasks(args.get("tasks"));
        let progress = args.get("progress").and_then(Value::as_f64).map(|p| {
            // Aceptamos 0..1 y también 0..100.
            let p = if p > 1.0 { p / 100.0 } else { p };
            p.clamp(0.0, 1.0) as f32
        });
        let value = match args.get("value") {
            Some(Value::String(s)) => one_line(s, 24),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        let text = clip(str_of(args, "text"), MAX_TEXT);

        let kind = WidgetKind::parse(str_of(args, "kind")).unwrap_or(if !tasks.is_empty() {
            WidgetKind::Tasks
        } else if !value.is_empty() {
            WidgetKind::Metric
        } else if progress.is_some() {
            WidgetKind::Progress
        } else {
            WidgetKind::Text
        });

        let now = Instant::now();
        let expires = args
            .get("ttl_seconds")
            .and_then(Value::as_u64)
            .filter(|s| *s > 0)
            .map(|s| now + Duration::from_secs(s.min(7 * 24 * 3600)));

        let title = one_line(str_of(args, "title"), 80);
        let widget = Widget {
            title: if title.is_empty() { id.clone() } else { title },
            source: one_line(str_of(args, "source"), 40),
            id: id.clone(),
            kind,
            tasks,
            progress,
            text,
            value,
            unit: one_line(str_of(args, "unit"), 12),
            updated: now,
            expires,
        };

        if let Some(existing) = self.widgets.iter_mut().find(|w| w.id == id) {
            *existing = widget;
        } else {
            if self.widgets.len() >= MAX_WIDGETS {
                return Err(format!("demasiados widgets (máximo {MAX_WIDGETS}); elimina alguno con widget_remove"));
            }
            self.widgets.push(widget);
        }
        if expires.is_some() {
            // Quien lo retira a su hora está dormido y no sabe que hay una nueva.
            crate::platform::notice(crate::platform::notice::PLANS);
        }
        self.last_pulse = Some(now);
        Ok(id)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.widgets.len();
        self.widgets.retain(|w| w.id != id);
        self.widgets.len() != before
    }

    pub fn toast(&mut self, title: &str, message: &str, level: ToastLevel, seconds: u64) {
        self.toast_to(title, message, level, seconds, None);
    }

    /// Un aviso que, al pulsarlo, lleva a algún sitio.
    pub fn toast_to(&mut self, title: &str, message: &str, level: ToastLevel, seconds: u64, link: Option<ToastLink>) {
        self.last_toast += 1;
        let toast = Toast {
            id: self.last_toast,
            title: one_line(title, 80),
            message: one_line(message, 240),
            level,
            link,
            created: Instant::now(),
            left: Duration::from_secs(seconds.clamp(2, 60)),
            since: None,
            shown: None,
            closing: false,
        };
        self.notices.push_back(Notice {
            id: toast.id,
            title: toast.title.clone(),
            message: toast.message.clone(),
            level,
            link: toast.link.clone(),
            at: chrono::Local::now(),
        });
        if self.notices.len() > MAX_NOTICES {
            self.notices.pop_front();
        }
        self.toasts.push(toast);
        if self.toasts.len() > MAX_TOASTS {
            let oldest = self.toasts.iter().position(|t| !t.is_shown()).unwrap_or(0);
            self.toasts.remove(oldest);
        }
    }

    /// Una unidad ya no está: fuera su aviso, también de la lista de los pasados.
    pub fn drop_drive(&mut self, letter: char) {
        let (link, title) = (Some(ToastLink::Drive(letter)), crate::drives::title(letter));
        self.toasts.retain(|t| t.link != link && t.title != title);
        self.notices.retain(|n| n.link != link && n.title != title);
    }

    /// Los avisos `ids` están a la vista: su tiempo corre, salvo con el ratón encima.
    pub fn run_toasts(&mut self, ids: &[u64], paused: bool, now: Instant) {
        for toast in self.toasts.iter_mut().filter(|t| ids.contains(&t.id)) {
            toast.run(now);
            if paused {
                toast.pause(now);
            }
        }
    }

    /// Hay algo a pantalla completa: los que estaban a la vista vuelven a esperar.
    pub fn hold_toasts(&mut self, now: Instant) {
        for toast in &mut self.toasts {
            toast.pause(now);
            toast.shown = None;
        }
    }

    /// Cierra un aviso; se va con el mismo fundido que si se le acabara el tiempo.
    pub fn close_toast(&mut self, id: u64, now: Instant) {
        if let Some(toast) = self.toasts.iter_mut().find(|t| t.id == id && !t.closing) {
            toast.left = toast.remaining(now).min(TOAST_FADE);
            toast.since = Some(now);
            toast.closing = true;
        }
    }

    /// Quita los avisos terminados y los que ya no tiene sentido enseñar.
    pub fn expire_toasts(&mut self, now: Instant) {
        self.toasts.retain(|t| !t.remaining(now).is_zero() && !t.is_stale(now));
    }

    /// Cuánto falta para que caduque lo primero, si algo tiene la hora puesta.
    pub fn next_expiry(&self, now: Instant) -> Option<Duration> {
        let widgets = self.widgets.iter().filter_map(|w| w.expires).map(|at| at.saturating_duration_since(now));
        let toasts = self.toasts.iter().filter(|t| t.since.is_some()).map(|t| t.remaining(now));
        let sessions = self.sessions.iter().filter(|s| s.status == AgentStatus::Ended).map(|s| ENDED_TTL.saturating_sub(now.saturating_duration_since(s.updated)));
        widgets.chain(toasts).chain(sessions).min()
    }

    /// Elimina lo caducado. Devuelve true si cambió algo (hay que repintar).
    pub fn prune(&mut self) -> bool {
        let now = Instant::now();
        let before = (self.widgets.len(), self.sessions.len(), self.toasts.len());
        self.widgets.retain(|w| w.expires.map_or(true, |t| t > now));
        self.expire_toasts(now);
        self.sessions.retain(|s| {
            let age = now.duration_since(s.updated);
            if s.status == AgentStatus::Ended {
                age < ENDED_TTL
            } else {
                age < SESSION_TTL
            }
        });
        before != (self.widgets.len(), self.sessions.len(), self.toasts.len())
    }

    pub fn summary(&self) -> AgentSummary {
        let mut s = AgentSummary::default();
        for session in self.sessions.iter().filter(|s| s.status != AgentStatus::Ended) {
            s.sessions += 1;
            match session.status {
                AgentStatus::Working => s.working += 1,
                AgentStatus::Attention => s.attention += 1,
                _ => {}
            }
            s.tasks_total += session.tasks.len();
            s.tasks_done += session.tasks.iter().filter(|t| t.status == TaskStatus::Completed).count();
        }
        for widget in self.widgets.iter().filter(|w| w.kind == WidgetKind::Tasks) {
            s.tasks_total += widget.tasks.len();
            s.tasks_done += widget.tasks.iter().filter(|t| t.status == TaskStatus::Completed).count();
        }
        s
    }

    /// Procesa el JSON que Claude Code entrega a sus hooks (`LightDesktop.exe hook`).
    /// Devuelve false si el evento no traía sesión y se ignoró.
    pub fn apply_hook(&mut self, event: &Value, show_prompts: bool) -> bool {
        let session_id = &clip(str_of(event, "session_id"), 200);
        if session_id.is_empty() {
            return false;
        }
        let name = str_of(event, "hook_event_name");
        let cwd = str_of(event, "cwd");
        let now = Instant::now();

        if name == "SessionEnd" {
            if let Some(s) = self.sessions.iter_mut().find(|s| s.id == *session_id) {
                s.status = AgentStatus::Ended;
                s.activity = "Sesión cerrada".into();
                s.updated = now;
            }
            return true;
        }

        let idx = match self.sessions.iter().position(|s| s.id == *session_id) {
            Some(i) => i,
            None => {
                if self.sessions.len() >= 12 {
                    // Sale la más antigua.
                    if let Some((oldest, _)) = self.sessions.iter().enumerate().min_by_key(|(_, s)| s.updated) {
                        self.sessions.remove(oldest);
                    }
                }
                self.sessions.push(AgentSession {
                    id: session_id.to_string(),
                    source: "Claude Code".into(),
                    project: String::new(),
                    cwd: String::new(),
                    status: AgentStatus::Idle,
                    activity: "Sesión iniciada".into(),
                    prompt: String::new(),
                    tasks: Vec::new(),
                    tools_used: 0,
                    started: now,
                    updated: now,
                });
                self.sessions.len() - 1
            }
        };
        let s = &mut self.sessions[idx];
        s.updated = now;
        if !cwd.is_empty() {
            s.cwd = clip(cwd, 400);
            s.project = clip(file_name(cwd), 80);
        }

        let tool = str_of(event, "tool_name");
        let empty = json!({});
        let input = event.get("tool_input").unwrap_or(&empty);

        match name {
            "SessionStart" => {
                s.status = AgentStatus::Idle;
                s.activity = "Sesión iniciada".into();
            }
            "UserPromptSubmit" => {
                s.status = AgentStatus::Working;
                s.activity = "Pensando…".into();
                s.prompt = if show_prompts { one_line(str_of(event, "prompt"), 120) } else { String::new() };
            }
            "PreToolUse" => {
                s.status = AgentStatus::Working;
                s.activity = describe_tool(tool, input);
            }
            "PostToolUse" => {
                s.status = AgentStatus::Working;
                s.tools_used += 1;
                match tool {
                    "TodoWrite" => {
                        let todos = parse_tasks(input.get("todos"));
                        if !todos.is_empty() || input.get("todos").is_some() {
                            s.tasks = todos;
                        }
                    }
                    "TaskCreate" => {
                        let title = ["subject", "title", "description"]
                            .iter()
                            .map(|k| str_of(input, k))
                            .find(|t| !t.is_empty())
                            .unwrap_or("");
                        let title = one_line(title, 140);
                        // El evento TaskCreated puede haber registrado ya esta misma tarea.
                        let known = s.tasks.iter().any(|t| t.title == title);
                        if !title.is_empty() && !known && s.tasks.len() < MAX_TASKS {
                            let id = task_id_from_response(event.get("tool_response"))
                                .unwrap_or_else(|| (s.tasks.len() + 1).to_string());
                            s.tasks.push(TaskItem { id, title, status: TaskStatus::Pending, detail: String::new() });
                        }
                    }
                    "TaskUpdate" => {
                        let id = match input.get("taskId").or_else(|| input.get("task_id")).or_else(|| input.get("id")) {
                            Some(Value::String(v)) => clip(v, 80),
                            Some(Value::Number(n)) => n.to_string(),
                            _ => String::new(),
                        };
                        let status = str_of(input, "status");
                        if status == "deleted" {
                            s.tasks.retain(|t| t.id != id);
                        } else if let Some(task) = s.tasks.iter_mut().find(|t| t.id == id) {
                            if !status.is_empty() {
                                task.status = TaskStatus::parse(status);
                            }
                            let subject = str_of(input, "subject");
                            if !subject.is_empty() {
                                task.title = one_line(subject, 140);
                            }
                        }
                    }
                    _ => {}
                }
            }
            "Notification" => {
                s.status = AgentStatus::Attention;
                let message = one_line(str_of(event, "message"), 120);
                s.activity = if message.is_empty() { "Necesita tu atención".into() } else { message };
            }
            "Stop" => {
                s.status = AgentStatus::Idle;
                s.activity = "Turno terminado".into();
            }
            // Eventos documentados de la lista de tareas: `task_id` y `task_subject`.
            "TaskCreated" | "TaskCompleted" => {
                let id = match event.get("task_id") {
                    Some(Value::String(v)) => clip(v, 80),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                };
                let subject = one_line(str_of(event, "task_subject"), 140);
                let status = if name == "TaskCompleted" { TaskStatus::Completed } else { TaskStatus::Pending };
                let found = s.tasks.iter().position(|t| (!id.is_empty() && t.id == id) || (!subject.is_empty() && t.title == subject));
                match found {
                    Some(i) => {
                        if !id.is_empty() {
                            s.tasks[i].id = id;
                        }
                        if name == "TaskCompleted" {
                            s.tasks[i].status = status;
                        }
                    }
                    None if !subject.is_empty() && s.tasks.len() < MAX_TASKS => {
                        let id = if id.is_empty() { (s.tasks.len() + 1).to_string() } else { id };
                        s.tasks.push(TaskItem { id, title: subject, status, detail: String::new() });
                    }
                    None => {}
                }
                if s.status != AgentStatus::Attention {
                    s.status = AgentStatus::Working;
                }
            }
            "SubagentStop" | "PreCompact" | "PostCompact" => {}
            _ => {}
        }
        self.last_pulse = Some(now);
        true
    }

    pub fn to_json(&self) -> Value {
        let now = Instant::now();
        json!({
            "widgets": self.widgets.iter().map(|w| json!({
                "id": w.id,
                "title": w.title,
                "source": w.source,
                "kind": w.kind,
                "tasks": w.tasks,
                "progress": w.progress,
                "text": w.text,
                "value": w.value,
                "unit": w.unit,
                "age_seconds": now.duration_since(w.updated).as_secs(),
            })).collect::<Vec<_>>(),
            "sessions": self.sessions.iter().map(|s| json!({
                "id": s.id,
                "source": s.source,
                "project": s.project,
                "status": s.status,
                "activity": s.activity,
                "tasks": s.tasks,
                "tools_used": s.tools_used,
                "age_seconds": now.duration_since(s.updated).as_secs(),
            })).collect::<Vec<_>>(),
            "toasts": self.toasts.iter().filter(|t| !t.remaining(now).is_zero()).map(|t| json!({ "title": t.title, "message": t.message, "shown": t.is_shown() })).collect::<Vec<_>>(),
            "notices": self.notices.iter().rev().map(|n| json!({ "id": n.id, "title": n.title, "message": n.message, "level": n.level.id(), "opens": n.link.is_some(), "at": n.at.to_rfc3339() })).collect::<Vec<_>>(),
        })
    }
}

fn task_id_from_response(response: Option<&Value>) -> Option<String> {
    let r = response?;
    let candidate = r
        .get("task")
        .and_then(|t| t.get("id"))
        .or_else(|| r.get("id"))
        .or_else(|| r.get("taskId"))?;
    match candidate {
        Value::String(s) if !s.is_empty() => Some(clip(s, 80)),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Texto corto y legible de lo que está haciendo el agente.
fn describe_tool(tool: &str, input: &Value) -> String {
    let path = ["file_path", "path", "notebook_path"].iter().map(|k| str_of(input, k)).find(|s| !s.is_empty());
    let text = match tool {
        "Bash" | "PowerShell" => {
            let desc = str_of(input, "description");
            let what = if desc.is_empty() { str_of(input, "command") } else { desc };
            format!("Terminal · {what}")
        }
        "Read" => format!("Leyendo {}", file_name(path.unwrap_or("archivo"))),
        "Edit" | "MultiEdit" | "NotebookEdit" => format!("Editando {}", file_name(path.unwrap_or("archivo"))),
        "Write" => format!("Escribiendo {}", file_name(path.unwrap_or("archivo"))),
        "Grep" | "Glob" => format!("Buscando {}", str_of(input, "pattern")),
        "WebFetch" => format!("Web · {}", str_of(input, "url")),
        "WebSearch" => format!("Buscando en la web · {}", str_of(input, "query")),
        "Task" | "Agent" => format!("Subagente · {}", str_of(input, "description")),
        "TodoWrite" | "TaskCreate" | "TaskUpdate" => "Actualizando el plan".to_string(),
        "" => "Usando una herramienta".to_string(),
        other if other.starts_with("mcp__") => {
            let mut parts = other.splitn(3, "__").skip(1);
            let server = parts.next().unwrap_or("mcp");
            let name = parts.next().unwrap_or("");
            format!("MCP {server} · {name}")
        }
        other => other.to_string(),
    };
    one_line(&text, 110)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widget_upsert_infers_kind_and_normalizes_progress() {
        let mut store = WidgetStore::default();
        store.upsert_from_json(&json!({"id": "build", "title": "Compilación", "progress": 45})).unwrap();
        assert_eq!(store.widgets[0].kind, WidgetKind::Progress);
        assert!((store.widgets[0].progress.unwrap() - 0.45).abs() < 1e-6);

        store
            .upsert_from_json(&json!({"id": "build", "tasks": ["uno", {"title": "dos", "status": "in-progress"}]}))
            .unwrap();
        assert_eq!(store.widgets.len(), 1, "mismo id = se actualiza");
        assert_eq!(store.widgets[0].kind, WidgetKind::Tasks);
        assert_eq!(store.widgets[0].tasks[1].status, TaskStatus::InProgress);
        assert_eq!(store.widgets[0].title, "build", "sin título se usa el id");

        assert!(store.upsert_from_json(&json!({"title": "sin id"})).is_err());
        assert!(store.remove("build"));
        assert!(!store.remove("build"));
    }

    #[test]
    fn widget_limit_is_enforced() {
        let mut store = WidgetStore::default();
        for i in 0..MAX_WIDGETS {
            store.upsert_from_json(&json!({"id": format!("w{i}"), "text": "x"})).unwrap();
        }
        assert!(store.upsert_from_json(&json!({"id": "uno-mas", "text": "x"})).is_err());
        // Actualizar uno existente sigue funcionando aunque esté lleno.
        assert!(store.upsert_from_json(&json!({"id": "w0", "text": "y"})).is_ok());
    }

    #[test]
    fn ttl_expires_widgets() {
        let mut store = WidgetStore::default();
        store.upsert_from_json(&json!({"id": "a", "text": "x", "ttl_seconds": 3600})).unwrap();
        assert!(!store.prune());
        let left = store.next_expiry(Instant::now()).unwrap();
        assert!(left > Duration::ZERO && left <= Duration::from_secs(3600), "{left:?}");
        store.widgets[0].expires = Some(Instant::now() - Duration::from_secs(1));
        assert_eq!(store.next_expiry(Instant::now()), Some(Duration::ZERO));
        assert!(store.prune());
        assert!(store.widgets.is_empty());
    }

    #[test]
    fn a_notice_goes_away_with_its_drive() {
        let mut store = WidgetStore::default();
        store.toast_to("Unidad E conectada", "", ToastLevel::Info, 8, Some(ToastLink::Drive('E')));
        // Sin formato no se puede abrir, pero también se va.
        store.toast("Unidad E conectada", "", ToastLevel::Info, 8);
        store.toast_to("Unidad F conectada", "", ToastLevel::Info, 8, Some(ToastLink::Drive('F')));
        store.toast("Otra cosa", "", ToastLevel::Info, 8);
        store.drop_drive('E');
        assert_eq!((store.toasts.len(), store.notices.len()), (2, 2));
        assert!(store.toasts.iter().all(|t| !t.title.contains(" E ")));
    }

    #[test]
    fn a_toast_only_spends_its_time_while_seen() {
        let mut store = WidgetStore::default();
        store.toast("Copia terminada", "", ToastLevel::Success, 5);
        let id = store.toasts[0].id;
        let t0 = Instant::now();
        let at = |s: f32| t0 + Duration::from_secs_f32(s);
        // Sin enseñar (un juego delante) no se gasta.
        store.expire_toasts(at(120.0));
        assert_eq!(store.toasts[0].remaining(at(120.0)), Duration::from_secs(5));
        store.run_toasts(&[id], false, at(120.0));
        assert_eq!(store.toasts[0].opacity(at(120.0)), 0.0);
        assert_eq!(store.toasts[0].opacity(at(121.0)), 1.0);
        // Con el ratón encima se para, y al irse le queda un margen.
        store.run_toasts(&[id], true, at(124.5));
        store.expire_toasts(at(300.0));
        store.run_toasts(&[id], false, at(300.0));
        assert_eq!(store.toasts[0].remaining(at(300.0)), TOAST_AFTER_HOVER);
        // Cerrarlo a mano manda, aunque el ratón siga encima.
        store.close_toast(id, at(301.0));
        store.run_toasts(&[id], true, at(301.1));
        store.expire_toasts(at(301.2));
        assert!(store.toasts.is_empty());
        assert_eq!(store.notices.len(), 1);
    }

    #[test]
    fn toasts_held_too_long_are_dropped() {
        let mut store = WidgetStore::default();
        store.toast("Descarga lista", "", ToastLevel::Info, 5);
        store.toast("Disco casi lleno", "", ToastLevel::Warning, 5);
        let ids: Vec<u64> = store.toasts.iter().map(|t| t.id).collect();
        let t0 = Instant::now();
        store.run_toasts(&ids, false, t0);
        store.hold_toasts(t0 + Duration::from_secs(1));
        store.expire_toasts(t0 + Duration::from_secs(20 * 60));
        assert_eq!(store.toasts.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Disco casi lleno"]);
        store.expire_toasts(t0 + Duration::from_secs(2 * 3600));
        assert!(store.toasts.is_empty());
    }

    #[test]
    fn a_flood_of_toasts_keeps_what_is_on_screen() {
        let mut store = WidgetStore::default();
        store.toast("Primero", "", ToastLevel::Info, 5);
        store.run_toasts(&[1], false, Instant::now());
        for i in 0..40 {
            store.toast(&format!("Aviso {i}"), "", ToastLevel::Info, 5);
        }
        assert_eq!(store.toasts.len(), MAX_TOASTS);
        assert_eq!((store.toasts[0].title.as_str(), store.toasts[MAX_TOASTS - 1].title.as_str()), ("Primero", "Aviso 39"));
        assert_eq!((store.notices.len(), store.notices[MAX_NOTICES - 1].title.as_str()), (MAX_NOTICES, "Aviso 39"));
    }

    #[test]
    fn claude_code_hook_lifecycle() {
        let mut store = WidgetStore::default();
        let base = |event: &str| json!({"session_id": "s1", "cwd": "C:\\dev\\mi-proyecto", "hook_event_name": event});

        assert!(store.apply_hook(&base("SessionStart"), true));
        assert_eq!(store.sessions[0].project, "mi-proyecto");
        assert_eq!(store.sessions[0].status, AgentStatus::Idle);

        let mut prompt = base("UserPromptSubmit");
        prompt["prompt"] = json!("Arregla el test que falla\nen el módulo de pagos");
        store.apply_hook(&prompt, true);
        assert_eq!(store.sessions[0].status, AgentStatus::Working);
        assert_eq!(store.sessions[0].prompt, "Arregla el test que falla en el módulo de pagos");

        let mut pre = base("PreToolUse");
        pre["tool_name"] = json!("Edit");
        pre["tool_input"] = json!({"file_path": "C:\\dev\\mi-proyecto\\src\\pagos.rs"});
        store.apply_hook(&pre, true);
        assert_eq!(store.sessions[0].activity, "Editando pagos.rs");

        let mut todo = base("PostToolUse");
        todo["tool_name"] = json!("TodoWrite");
        todo["tool_input"] = json!({"todos": [
            {"content": "Reproducir", "status": "completed", "activeForm": "Reproduciendo"},
            {"content": "Arreglar", "status": "in_progress", "activeForm": "Arreglando"},
            {"content": "Verificar", "status": "pending", "activeForm": "Verificando"}
        ]});
        store.apply_hook(&todo, true);
        assert_eq!(store.sessions[0].tasks.len(), 3);
        let summary = store.summary();
        assert_eq!((summary.sessions, summary.working, summary.tasks_done, summary.tasks_total), (1, 1, 1, 3));

        let mut notif = base("Notification");
        notif["message"] = json!("Claude needs your permission to use Bash");
        store.apply_hook(&notif, true);
        assert_eq!(store.summary().attention, 1);

        store.apply_hook(&base("Stop"), true);
        assert_eq!(store.sessions[0].status, AgentStatus::Idle);

        store.apply_hook(&base("SessionEnd"), true);
        assert_eq!(store.sessions[0].status, AgentStatus::Ended);
        assert_eq!(store.summary().sessions, 0);
    }

    #[test]
    fn task_tools_create_and_update() {
        let mut store = WidgetStore::default();
        let mut create = json!({"session_id": "s", "hook_event_name": "PostToolUse", "tool_name": "TaskCreate"});
        create["tool_input"] = json!({"subject": "Escribir tests"});
        create["tool_response"] = json!({"task": {"id": "7"}});
        store.apply_hook(&create, true);
        assert_eq!(store.sessions[0].tasks[0].id, "7");

        let mut update = json!({"session_id": "s", "hook_event_name": "PostToolUse", "tool_name": "TaskUpdate"});
        update["tool_input"] = json!({"taskId": "7", "status": "completed"});
        store.apply_hook(&update, true);
        assert_eq!(store.sessions[0].tasks[0].status, TaskStatus::Completed);

        update["tool_input"] = json!({"taskId": "7", "status": "deleted"});
        store.apply_hook(&update, true);
        assert!(store.sessions[0].tasks.is_empty());
    }

    #[test]
    fn task_events_do_not_duplicate_tool_tasks() {
        let mut store = WidgetStore::default();
        // Primero llega el evento, luego el PostToolUse de la misma tarea.
        store.apply_hook(&json!({"session_id": "s", "hook_event_name": "TaskCreated", "task_id": "3", "task_subject": "Revisar el instalador"}), true);
        let mut create = json!({"session_id": "s", "hook_event_name": "PostToolUse", "tool_name": "TaskCreate"});
        create["tool_input"] = json!({"subject": "Revisar el instalador"});
        store.apply_hook(&create, true);
        assert_eq!(store.sessions[0].tasks.len(), 1);
        assert_eq!(store.sessions[0].tasks[0].id, "3");

        store.apply_hook(&json!({"session_id": "s", "hook_event_name": "TaskCompleted", "task_id": "3", "task_subject": "Revisar el instalador"}), true);
        assert_eq!(store.sessions[0].tasks[0].status, TaskStatus::Completed);

        // Una tarea completada que no habíamos visto crear también aparece.
        store.apply_hook(&json!({"session_id": "s", "hook_event_name": "TaskCompleted", "task_id": 9, "task_subject": "Publicar"}), true);
        assert_eq!(store.sessions[0].tasks.len(), 2);
        assert_eq!(store.sessions[0].tasks[1].id, "9");
    }

    #[test]
    fn prompts_can_be_hidden_and_events_without_session_are_ignored() {
        let mut store = WidgetStore::default();
        assert!(!store.apply_hook(&json!({"hook_event_name": "Stop"}), true));
        store.apply_hook(&json!({"session_id": "s", "hook_event_name": "UserPromptSubmit", "prompt": "secreto"}), false);
        assert_eq!(store.sessions[0].prompt, "");
    }

    #[test]
    fn describe_mcp_and_bash_tools() {
        assert_eq!(describe_tool("mcp__github__create_issue", &json!({})), "MCP github · create_issue");
        assert_eq!(
            describe_tool("Bash", &json!({"command": "cargo test", "description": "Ejecuta los tests"})),
            "Terminal · Ejecuta los tests"
        );
    }
}
