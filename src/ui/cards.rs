//! Tarjetas de agentes y widgets MCP. Las usan el escritorio y la pestaña Agentes.
//! Cada función dibuja desde `origin` con el ancho dado y devuelve el alto que ocupó,
//! así se pueden medir primero con un pintor recortado y colocar después.

use super::components::{self, Icon};
use crate::theme;
use crate::widgets::{AgentSession, AgentStatus, TaskItem, TaskStatus, Widget, WidgetKind};
use eframe::egui::{pos2, vec2, Align, Align2, Color32, Painter, Pos2, Rect, Stroke};

pub fn status_color(status: AgentStatus, accent: Color32) -> Color32 {
    match status {
        AgentStatus::Working => accent,
        AgentStatus::Attention => theme::WARN,
        AgentStatus::Idle => theme::text_faint(),
        AgentStatus::Ended => theme::text_faint(),
    }
}

fn task_row(painter: &Painter, origin: Pos2, width: f32, task: &TaskItem, accent: Color32) -> f32 {
    let center = pos2(origin.x + 7.0, origin.y + 9.0);
    let (color, text_color) = match task.status {
        TaskStatus::Completed => (theme::OK, theme::text_faint()),
        TaskStatus::InProgress => (accent, theme::text()),
        TaskStatus::Failed => (theme::BAD, theme::text_dim()),
        TaskStatus::Pending => (theme::text_faint(), theme::text_dim()),
    };
    match task.status {
        TaskStatus::Completed => components::icon(painter, Icon::Check, Rect::from_center_size(center, vec2(10.0, 10.0)), color),
        TaskStatus::InProgress => {
            painter.circle_filled(center, 4.0, color);
        }
        TaskStatus::Failed => components::icon(painter, Icon::Close, Rect::from_center_size(center, vec2(8.0, 8.0)), color),
        TaskStatus::Pending => {
            painter.circle_stroke(center, 3.5, Stroke::new(1.2, color));
        }
    }
    components::text_fit(painter, pos2(origin.x + 20.0, origin.y + 9.0), Align2::LEFT_CENTER, width - 20.0, &task.title, theme::body(12.5), text_color);
    20.0
}

/// Lista de tareas: primero las que están en curso, luego pendientes; las hechas al final.
fn task_list(painter: &Painter, origin: Pos2, width: f32, tasks: &[TaskItem], max: usize, accent: Color32) -> f32 {
    let rank = |s: TaskStatus| match s {
        TaskStatus::InProgress => 0,
        TaskStatus::Failed => 1,
        TaskStatus::Pending => 2,
        TaskStatus::Completed => 3,
    };
    let mut ordered: Vec<&TaskItem> = tasks.iter().collect();
    ordered.sort_by_key(|t| rank(t.status));
    let mut y = origin.y;
    for task in ordered.iter().take(max) {
        y += task_row(painter, pos2(origin.x, y), width, task, accent);
    }
    if ordered.len() > max {
        painter.text(pos2(origin.x + 20.0, y + 8.0), Align2::LEFT_CENTER, format!("+{} más", ordered.len() - max), theme::body(11.5), theme::text_faint());
        y += 18.0;
    }
    y - origin.y
}

fn tasks_progress(painter: &Painter, origin: Pos2, width: f32, tasks: &[TaskItem], accent: Color32) -> f32 {
    let done = tasks.iter().filter(|t| t.status == TaskStatus::Completed).count();
    let label = format!("{done}/{}", tasks.len());
    let label_rect = painter.text(pos2(origin.x + width, origin.y + 5.0), Align2::RIGHT_CENTER, label, theme::body(11.5), theme::text_dim());
    let bar = Rect::from_min_max(pos2(origin.x, origin.y + 3.0), pos2(label_rect.left() - 10.0, origin.y + 7.0));
    components::meter(painter, bar, done as f32 / tasks.len().max(1) as f32, accent);
    18.0
}

// Alturas de las tarjetas compactas (tres tareas). No ordenar tareas ni
// construir las formas de la tarjeta para decidir en qué columna cabe.
fn compact_tasks(n: usize) -> f32 {
    if n == 0 { return 0.0; }
    18.0 + n.min(3) as f32 * 20.0 + if n > 3 { 18.0 } else { 0.0 }
}

pub fn compact_session_height(s: &AgentSession) -> f32 {
    let activity = if s.activity.is_empty() { 0.0 } else { 20.0 };
    let tasks = if s.tasks.is_empty() { 0.0 } else { 4.0 + compact_tasks(s.tasks.len()) };
    24.0 + 18.0 + activity + tasks
}

pub fn compact_widget_height(p: &Painter, w: &Widget, width: f32) -> f32 {
    let body = match w.kind {
        WidgetKind::Tasks => compact_tasks(w.tasks.len()),
        WidgetKind::Progress => 20.0,
        WidgetKind::Metric => if w.progress.is_some() { 48.0 } else { 36.0 },
        WidgetKind::Text => 0.0,
    };
    let text = if w.text.is_empty() {
        0.0
    } else {
        components::block_layout(p, width, 2, &w.text, theme::body(12.5), theme::text_dim(), Align::Min).size().y + 4.0
    };
    24.0 + body + text
}

/// Sesión de un agente (Claude Code): proyecto, estado, actividad y plan.
pub fn session(painter: &Painter, s: &AgentSession, origin: Pos2, width: f32, max_tasks: usize, accent: Color32, time: f64) -> f32 {
    let color = status_color(s.status, accent);
    let mut y = origin.y;

    // Latido mientras trabaja: se nota de reojo sin distraer.
    let pulse = if s.status == AgentStatus::Working { 0.6 + 0.4 * ((time * 3.2).sin() as f32) } else { 1.0 };
    components::dot(painter, pos2(origin.x + 6.0, y + 9.0), 3.5, theme::alpha(color, pulse));

    let status = painter.text(pos2(origin.x + width, y + 9.0), Align2::RIGHT_CENTER, s.status.label(), theme::body(11.5), color);
    let title = if s.project.is_empty() { s.source.as_str() } else { s.project.as_str() };
    components::text_fit(painter, pos2(origin.x + 20.0, y + 9.0), Align2::LEFT_CENTER, status.left() - origin.x - 30.0, title, theme::bold(14.0), theme::text());
    y += 24.0;

    let meta = format!("{} · {}", s.source, super::ago(s.updated.elapsed()));
    components::text_fit(painter, pos2(origin.x + 20.0, y + 6.0), Align2::LEFT_CENTER, width - 20.0, &meta, theme::body(11.0), theme::text_faint());
    y += 18.0;

    if !s.activity.is_empty() {
        components::text_fit(painter, pos2(origin.x + 20.0, y + 8.0), Align2::LEFT_CENTER, width - 20.0, &s.activity, theme::body(12.5), theme::text_dim());
        y += 20.0;
    }
    if !s.prompt.is_empty() && max_tasks > 3 {
        y += 2.0;
        y += components::text_block(painter, pos2(origin.x + 20.0, y), width - 20.0, 2, &format!("“{}”", s.prompt), theme::body(12.0), theme::text_faint(), Align::Min);
        y += 4.0;
    }
    if !s.tasks.is_empty() {
        y += 4.0;
        y += tasks_progress(painter, pos2(origin.x + 20.0, y), width - 20.0, &s.tasks, accent);
        y += task_list(painter, pos2(origin.x + 20.0, y), width - 20.0, &s.tasks, max_tasks, accent);
    }
    y - origin.y
}

/// Widget publicado por MCP o por la API local.
pub fn widget(painter: &Painter, w: &Widget, origin: Pos2, width: f32, max_tasks: usize, accent: Color32) -> f32 {
    let mut y = origin.y;
    let source_rect = if w.source.is_empty() {
        Rect::from_min_size(pos2(origin.x + width, y), vec2(0.0, 0.0))
    } else {
        painter.text(pos2(origin.x + width, y + 9.0), Align2::RIGHT_CENTER, &w.source, theme::body(11.0), theme::text_faint())
    };
    components::text_fit(painter, pos2(origin.x, y + 9.0), Align2::LEFT_CENTER, source_rect.left() - origin.x - 10.0, &w.title, theme::bold(13.5), theme::text());
    y += 24.0;

    match w.kind {
        WidgetKind::Tasks => {
            if !w.tasks.is_empty() {
                y += tasks_progress(painter, pos2(origin.x, y), width, &w.tasks, accent);
                y += task_list(painter, pos2(origin.x, y), width, &w.tasks, max_tasks, accent);
            }
        }
        WidgetKind::Progress => {
            let p = w.progress.unwrap_or(0.0);
            let label = painter.text(pos2(origin.x + width, y + 6.0), Align2::RIGHT_CENTER, format!("{:.0} %", p * 100.0), theme::body(12.0), theme::text_dim());
            components::meter(painter, Rect::from_min_max(pos2(origin.x, y + 3.0), pos2(label.left() - 10.0, y + 9.0)), p, accent);
            y += 20.0;
        }
        WidgetKind::Metric => {
            let value = painter.text(pos2(origin.x, y + 16.0), Align2::LEFT_CENTER, &w.value, theme::display(28.0), theme::text());
            if !w.unit.is_empty() {
                painter.text(pos2(value.right() + 6.0, y + 20.0), Align2::LEFT_CENTER, &w.unit, theme::body(13.0), theme::text_dim());
            }
            y += 36.0;
            if let Some(p) = w.progress {
                components::meter(painter, Rect::from_min_size(pos2(origin.x, y), vec2(width, 4.0)), p, accent);
                y += 12.0;
            }
        }
        WidgetKind::Text => {}
    }
    if !w.text.is_empty() {
        let rows = if max_tasks > 3 { 6 } else { 2 };
        y += components::text_block(painter, pos2(origin.x, y), width, rows, &w.text, theme::body(12.5), theme::text_dim(), Align::Min);
        y += 4.0;
    }
    y - origin.y
}
