//! La pestaña Dispositivo: uso, salud, discos y piezas del equipo.

use super::*;

/// Los paneles a su tamaño; si no caben en la pantalla, se desplazan.
pub(super) fn tab_device(ui: &mut egui::Ui, shared: &Arc<Shared>, content: Rect, accent: Color32) {
    ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
        egui::ScrollArea::vertical().id_salt("dispositivo").auto_shrink([false, false]).show(ui, |ui| {
            let memory = ui.scope_id().with("alto-total");
            let needed = ui.data(|d| d.get_temp::<f32>(memory)).unwrap_or(0.0);
            let bar = if needed > content.height() + 1.0 { 14.0 } else { 0.0 };
            let (rect, _) = ui.allocate_exact_size(vec2(content.width() - bar, needed), Sense::hover());
            let height = device_panels(ui, shared, Rect::from_min_size(rect.min, vec2(rect.width(), content.height())), accent);
            if (height - needed).abs() > 0.5 {
                ui.data_mut(|d| d.insert_temp(memory, height));
                ui.ctx().request_repaint();
            }
            keys::follow(ui);
        });
    });
}

/// Devuelve el alto que ocupan.
fn device_panels(ui: &mut egui::Ui, shared: &Arc<Shared>, content: Rect, accent: Color32) -> f32 {
    shared.want_detail();
    let p = ui.painter().clone();
    let m = shared.metrics.read().clone();
    let report = health::evaluate(&m, &shared.probe.read());
    let gap = 16.0;
    // Cada panel mide lo que ocupa su contenido, que se sabe del dibujo anterior: sin medio panel vacío.
    let memory = ui.scope_id().with("altos");
    let ctx = ui.ctx().clone();
    let tall = |i: usize| ctx.data(|d| d.get_temp::<f32>(memory.with(i)));
    let measured = |i: usize, height: f32| {
        if tall(i).is_none_or(|h| (h - height).abs() > 0.5) {
            ctx.data_mut(|d| d.insert_temp(memory.with(i), height));
            ctx.request_repaint();
        }
    };
    const CARE_H: f32 = 154.0;
    // De pie (una pantalla girada), dos columnas y dos pisos; si no, tres columnas.
    let upright = content.width() < 1080.0 && content.height() > 1300.0;
    let col_w = if upright { (content.width() - gap) / 2.0 } else { (content.width() - gap * 2.0) / 3.0 };
    let below = |i: usize| content.top() + tall(i).unwrap_or(content.height() / 2.0) + gap;
    let column = |i: usize| {
        let (x, top) = match i {
            1 if upright => (0, below(0)),
            2 if upright => (1, content.top()),
            _ => (i, content.top()),
        };
        let room = content.bottom() - top - if i == 2 { CARE_H + gap } else { 0.0 };
        Rect::from_min_size(pos2(content.left() + x as f32 * (col_w + gap), top), vec2(col_w, tall(i).unwrap_or(room)))
    };
    let pad = 22.0;

    // --- Salud ---
    let rect = column(0);
    components::panel(&p, rect, 0.60);
    let mut y = components::section_header(&p, rect, "Salud del equipo", accent) + 6.0;
    let color = desktop::level_color(report.level());
    let center = pos2(rect.left() + pad + 56.0, y + 56.0);
    components::ring(&p, center, 52.0, 8.0, report.score as f32 / 100.0, color);
    p.text(pos2(center.x, center.y - 4.0), Align2::CENTER_CENTER, report.score.to_string(), theme::display(38.0), theme::text());
    components::caps(&p, pos2(center.x, center.y + 24.0), Align2::CENTER_CENTER, "de 100", 8.5, theme::text_faint());
    p.text(pos2(center.x + 78.0, y + 40.0), Align2::LEFT_CENTER, report.verdict(), theme::display(28.0), theme::text());
    let room = col_w - pad * 2.0 - 134.0;
    if room > 100.0 {
        components::text_block(&p, pos2(center.x + 78.0, y + 60.0), room, 4, "Nota calculada con las comprobaciones de abajo. Nada sale de este equipo.", theme::body(12.0), theme::text_dim(), Align::Min);
    }
    y += 132.0;
    for check in &report.checks {
        p.hline((rect.left() + pad)..=(rect.right() - pad), y, Stroke::new(1.0, theme::line()));
        level_mark(&p, pos2(rect.left() + pad + 6.0, y + 22.0), check.level);
        components::text_fit(&p, pos2(rect.left() + pad + 22.0, y + 15.0), Align2::LEFT_CENTER, col_w - pad * 2.0 - 22.0, &check.label, theme::bold(13.0), theme::text());
        components::text_fit(&p, pos2(rect.left() + pad + 22.0, y + 31.0), Align2::LEFT_CENTER, col_w - pad * 2.0 - 22.0, &check.detail, theme::body(12.0), theme::text_dim());
        y += 44.0;
    }
    measured(0, y + 10.0 - rect.top());

    // --- Rendimiento ---
    let rect = column(1);
    components::panel(&p, rect, 0.60);
    let mut y = components::section_header(&p, rect, "Rendimiento", accent);
    let x = rect.left() + pad;
    let w = col_w - pad * 2.0;
    // Con un juego abierto las cifras no van en tiempo real: se dice aquí mismo.
    let rhythm = match m.sampling {
        // Con LowEnd se mide al ritmo normal mientras esta pestaña está a la vista.
        Sampling::Live | Sampling::Spaced(_) => None,
        Sampling::Slow(secs) => Some(format!("juego abierto · una medida cada {secs} s")),
        Sampling::Paused => Some("juego abierto · medición en pausa".to_string()),
    };
    if let Some(text) = rhythm {
        components::text_fit(&p, pos2(rect.right() - pad, rect.top() + 20.0), Align2::RIGHT_CENTER, w - 130.0, &text, theme::body(11.5), theme::WARN);
    }

    let cpu_color = components::load_color(m.cpu / 100.0, accent);
    let value = p.text(pos2(x, y + 18.0), Align2::LEFT_CENTER, format!("{:.0} %", m.cpu), theme::display(30.0), theme::text());
    components::caps(&p, pos2(value.right() + 10.0, y + 22.0), Align2::LEFT_CENTER, "CPU", 10.0, theme::text_dim());
    let cpu_name = m.cpu_name.replace("(R)", "").replace("(TM)", "").replace(" CPU", "").replace(" Processor", "");
    components::text_fit(&p, pos2(x + w, y + 22.0), Align2::RIGHT_CENTER, w - value.width() - 50.0, &format!("{} · {} hilos", cpu_name.split_whitespace().collect::<Vec<_>>().join(" "), m.cores), theme::body(11.5), theme::text_faint());
    let cpu: Vec<f32> = m.cpu_history.iter().copied().collect();
    components::sparkline(&p, Rect::from_min_size(pos2(x, y + 42.0), vec2(w, 60.0)), &cpu, cpu_color);
    y += 120.0;

    let mem = m.mem_fraction();
    p.text(pos2(x, y), Align2::LEFT_CENTER, "Memoria", theme::bold(13.0), theme::text());
    p.text(pos2(x + w, y), Align2::RIGHT_CENTER, format!("{} de {}", system::fmt_bytes(m.mem_used), system::fmt_bytes(m.mem_total)), theme::body(12.0), theme::text_dim());
    components::meter(&p, Rect::from_min_size(pos2(x, y + 13.0), vec2(w, 6.0)), mem, components::load_color(mem, accent));
    y += 40.0;

    if let Some(gpu) = &m.gpu {
        let load = gpu.usage / 100.0;
        p.text(pos2(x, y), Align2::LEFT_CENTER, "Gráfica", theme::bold(13.0), theme::text());
        let memory = match gpu.mem_fraction() {
            Some(_) => format!(" · {} de {}", system::fmt_bytes(gpu.mem_used), system::fmt_bytes(gpu.mem_total)),
            None if gpu.mem_used > 0 => format!(" · {} de vídeo", system::fmt_bytes(gpu.mem_used)),
            None => String::new(),
        };
        let value = p.text(pos2(x + w, y), Align2::RIGHT_CENTER, format!("{:.0} %{memory}", gpu.usage), theme::body(12.0), theme::text_dim());
        components::text_fit(&p, pos2(x + 62.0, y), Align2::LEFT_CENTER, w - 62.0 - value.width() - 10.0, &gpu.name, theme::body(11.5), theme::text_faint());
        let history: Vec<f32> = m.gpu_history.iter().copied().collect();
        components::sparkline(&p, Rect::from_min_size(pos2(x, y + 14.0), vec2(w, 30.0)), &history, components::load_color(load, accent));
        y += 62.0;
    }

    p.text(pos2(x, y), Align2::LEFT_CENTER, "Red", theme::bold(13.0), theme::text());
    p.text(pos2(x + w, y), Align2::RIGHT_CENTER, format!("bajada {} · subida {}", system::fmt_rate(m.net_rx), system::fmt_rate(m.net_tx)), theme::body(12.0), theme::text_dim());
    let peak = m.net_history.iter().copied().fold(1.0f32, f32::max);
    let net: Vec<f32> = m.net_history.iter().map(|v| v / peak).collect();
    components::sparkline(&p, Rect::from_min_size(pos2(x, y + 14.0), vec2(w, 36.0)), &net, theme::alpha(accent, 0.8));
    y += 70.0;

    let mut facts = vec![("Encendido", system::fmt_duration(m.uptime_secs))];
    if let Some(b) = m.battery {
        facts.push(("Batería", format!("{} %{}", b.percent, if b.charging { " · cargando" } else if b.plugged { " · enchufado" } else { "" })));
    }
    if let Some(t) = m.max_temp {
        facts.push(("Temperatura", format!("{t:.0} °C")));
    }
    for (label, value) in facts {
        p.text(pos2(x, y), Align2::LEFT_CENTER, label, theme::bold(13.0), theme::text());
        p.text(pos2(x + w, y), Align2::RIGHT_CENTER, value, theme::body(12.0), theme::text_dim());
        y += 26.0;
    }

    y += 8.0;
    components::caps(&p, pos2(x, y), Align2::LEFT_CENTER, "Procesos por memoria", 9.5, theme::text_faint());
    y += 20.0;
    if m.top_procs.is_empty() {
        p.text(pos2(x, y), Align2::LEFT_CENTER, "Midiendo…", theme::body(12.0), theme::text_faint());
    }
    for proc in &m.top_procs {
        components::text_fit(&p, pos2(x, y), Align2::LEFT_CENTER, w - 150.0, &system::usage::pretty_exe(&proc.name), theme::body(12.5), theme::text_dim());
        p.text(pos2(x + w - 80.0, y), Align2::RIGHT_CENTER, format!("{:.0} %", proc.cpu / m.cores.max(1) as f32), theme::body(12.0), theme::text_faint());
        p.text(pos2(x + w, y), Align2::RIGHT_CENTER, system::fmt_bytes(proc.mem), theme::body(12.0), theme::text_dim());
        y += 22.0;
    }
    if m.top_procs.is_empty() {
        y += 22.0;
    }
    measured(1, y + 6.0 - rect.top());

    // --- Mantenimiento ---
    let rect = column(2);
    let care = Rect::from_min_size(pos2(rect.left(), rect.bottom() + gap), vec2(col_w, CARE_H));
    toolkit_panel(ui, shared, care, accent);

    // --- Espacio y uso ---
    components::panel(&p, rect, 0.60);
    let mut y = components::section_header(&p, rect, "Espacio", accent);
    let x = rect.left() + pad;
    for d in m.disks.iter().take(5) {
        let used = d.used_fraction();
        let name = d.mount.trim_end_matches(['\\', '/']);
        let name = if name.is_empty() { "/" } else { name };
        let kind = if d.removable { "extraíble".to_string() } else { d.kind.clone() };
        let free = p.text(pos2(x + w, y + 6.0), Align2::RIGHT_CENTER, format!("{} libres de {}", system::fmt_bytes(d.free), system::fmt_bytes(d.total)), theme::body(12.0), theme::text_dim());
        let room = free.left() - x - 12.0 - if d.removable { 74.0 } else { 0.0 };
        let named = components::text_fit(&p, pos2(x, y + 6.0), Align2::LEFT_CENTER, room, &format!("{name}  {kind}"), theme::bold(13.0), theme::text());
        if d.removable {
            let r = Rect::from_min_size(pos2(named.right() + 10.0, y - 5.0), vec2(64.0, 22.0));
            let resp = ui.interact(r, ui.scope_id().with(("expulsar", &d.mount)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Expulsar {name}")));
            p.rect(r, theme::radius(5.0), theme::alpha(accent, if resp.hovered() { 0.20 } else { 0.08 }), Stroke::new(1.0, theme::alpha(accent, 0.45)), egui::StrokeKind::Inside);
            p.text(r.center(), Align2::CENTER_CENTER, "Expulsar", theme::body(11.5), theme::text());
            if resp.clicked() {
                shared.eject(&d.mount);
            }
        }
        components::meter(&p, Rect::from_min_size(pos2(x, y + 20.0), vec2(w, 6.0)), used, if health::counts(d) { components::disk_color(used, accent) } else { accent });
        y += 44.0;
    }
    y += 6.0;
    p.hline((rect.left() + pad)..=(rect.right() - pad), y, Stroke::new(1.0, theme::line()));
    y += 20.0;
    components::caps(&p, pos2(x, y), Align2::LEFT_CENTER, "Uso de hoy", 10.5, theme::text_dim());
    y += 28.0;

    let today = system::usage::today_key();
    let (active, top, days) = {
        let usage = shared.usage.lock();
        (usage.day(&today).active_secs, usage.top_apps(&today, 5), usage.last_days(7))
    };
    let value = p.text(pos2(x, y), Align2::LEFT_CENTER, system::fmt_duration(active as u64), theme::display(26.0), theme::text());
    p.text(pos2(value.right() + 10.0, y + 4.0), Align2::LEFT_CENTER, "activo hoy", theme::body(12.0), theme::text_faint());
    y += 30.0;
    let max = top.first().map(|(_, s)| *s).unwrap_or(1.0).max(1.0);
    for (name, secs) in &top {
        components::text_fit(&p, pos2(x, y), Align2::LEFT_CENTER, 120.0, name, theme::body(12.5), theme::text_dim());
        let time = p.text(pos2(x + w, y), Align2::RIGHT_CENTER, system::fmt_duration(*secs as u64), theme::body(12.0), theme::text_faint());
        components::meter(&p, Rect::from_min_max(pos2(x + 130.0, y - 2.5), pos2(time.left() - 10.0, y + 2.5)), (*secs / max) as f32, theme::alpha(accent, 0.85));
        y += 24.0;
    }

    // Últimos 7 días en barras.
    if days.len() > 1 {
        y += 12.0;
        components::caps(&p, pos2(x, y), Align2::LEFT_CENTER, "Últimos días", 9.5, theme::text_faint());
        y += 16.0;
        let chart = Rect::from_min_size(pos2(x, y), vec2(w, 64.0));
        let peak = days.iter().map(|(_, s)| *s).fold(1.0f64, f64::max);
        let slot = chart.width() / days.len() as f32;
        for (i, (label, secs)) in days.iter().enumerate() {
            let h = (chart.height() * (*secs / peak) as f32).max(2.0);
            let bar = Rect::from_min_max(pos2(chart.left() + slot * i as f32 + slot * 0.22, chart.bottom() - h), pos2(chart.left() + slot * (i as f32 + 1.0) - slot * 0.22, chart.bottom()));
            let last = i + 1 == days.len();
            p.rect_filled(bar, 3.0, theme::alpha(accent, if last { 0.95 } else { 0.45 }));
            p.text(pos2(bar.center().x, chart.bottom() + 12.0), Align2::CENTER_CENTER, label, theme::body(10.0), theme::text_faint());
        }
        y = chart.bottom() + 26.0;
    }
    measured(2, y + 6.0 - rect.top());
    (0..3).map(|i| column(i).bottom() + if i == 2 { CARE_H + gap } else { 0.0 }).fold(0.0, f32::max) - content.top()
}

/// Cómo va una comprobación: la forma lo dice igual que el color.
fn level_mark(p: &Painter, center: Pos2, level: health::Level) {
    let color = desktop::level_color(level);
    let at = Rect::from_center_size(center, vec2(11.0, 11.0));
    match level {
        health::Level::Ok => components::icon(p, Icon::Check, at, color),
        health::Level::Bad => components::icon(p, Icon::Close, at.shrink(1.0), color),
        health::Level::Warn => {
            p.circle_filled(center, 7.0, theme::alpha(color, 0.20));
            p.text(center, Align2::CENTER_CENTER, "!", theme::bold(12.0), color);
        }
        health::Level::Unknown => {
            p.hline((center.x - 4.0)..=(center.x + 4.0), center.y, Stroke::new(1.5, color));
        }
    }
}

/// Another's Toolbox: LightDesktop mira y explica; lo que cambia Windows se hace en su ventana,
/// que es la que tiene permisos de administrador.
fn toolkit_panel(ui: &mut egui::Ui, shared: &Arc<Shared>, rect: Rect, accent: Color32) {
    let p = ui.painter().clone();
    components::panel(&p, rect, 0.60);
    let y = components::section_header(&p, rect, "Mantenimiento", accent);
    let (x, w) = (rect.left() + 22.0, rect.width() - 44.0);
    let (opening, error) = {
        let view = shared.toolkit.lock();
        (view.opening, view.error.clone())
    };
    let (text, color) = match &error {
        _ if opening => ("Esperando el permiso de administrador…".to_string(), theme::text_dim()),
        Some(err) => (format!("No se abrió: {err}."), theme::WARN),
        None => ("Limpiar el disco, optimizar Windows, telemetría, arranque e informe de salud. Enseña qué va a cambiar y casi todo se puede deshacer.".to_string(), theme::text_dim()),
    };
    components::text_block(&p, pos2(x, y - 4.0), w, 3, &text, theme::body(12.5), color, Align::Min);
    let button = Rect::from_min_size(pos2(x, rect.bottom() - 48.0), vec2(w.min(230.0), 32.0));
    let label = egui::RichText::new(format!("Abrir {}", crate::toolkit::NAME)).font(theme::bold(13.0));
    if ui.add_enabled_ui(!opening, |ui| ui.put(button, egui::Button::new(label))).inner.clicked() {
        shared.open_toolkit();
    }
    let room = rect.right() - 22.0 - button.right() - 12.0;
    let hint = if room > 122.0 { "Pide administrador" } else { "Pide permiso" };
    if room > 70.0 {
        components::text_fit(&p, pos2(button.right() + 12.0, button.center().y), Align2::LEFT_CENTER, room, hint, theme::body(12.0), theme::text_faint());
    }
}
