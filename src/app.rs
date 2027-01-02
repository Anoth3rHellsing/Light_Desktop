//! Ventana raíz (la barra del monitor principal) y las secundarias: las barras de los demás
//! monitores, una capa de escritorio por monitor y el Director.

use crate::config::FullscreenBar;
use crate::platform::{self, BarLayer, Monitor};
use crate::state::{bar_viewport, clipboard_viewport, desktop_viewport, launcher_viewport, menu_viewport, panel_viewport, peek_viewport, switcher_viewport, toasts_viewport, Shared};
use crate::theme;
use crate::ui::access::{self, Zoomed, POPUP, SCREEN};
use crate::ui::{bar, bar_menu, clipboard, desktop, launcher, quick_panel, switcher, toasts};
use crate::widgets::{ToastLevel, ToastLink};
use eframe::egui;
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct LightDesktopApp {
    shared: Arc<Shared>,
    /// Estado de cada barra y de cada capa de escritorio, por índice de monitor.
    bars: Vec<Arc<Mutex<bar::BarUi>>>,
    island: Arc<Mutex<crate::ui::glass::Island>>,
    desktops: Vec<Arc<Mutex<desktop::DesktopUi>>>,
    launcher: Arc<Mutex<launcher::LauncherUi>>,
    switcher: Arc<Mutex<switcher::SwitcherUi>>,
    peek_ui: Arc<Mutex<switcher::PeekUi>>,
    toasts: Arc<Mutex<toasts::ToastsUi>>,
    panel: Arc<Mutex<quick_panel::PanelUi>>,
    menu: Arc<Mutex<bar_menu::MenuUi>>,
    clipboard: Arc<Mutex<clipboard::ClipboardUi>>,
    last_maintenance: Instant,
    /// Con qué ventanas y con qué ajustes se hizo.
    maintained: (u64, u64),
    styled: Option<(crate::config::Accent, crate::config::UiStyle, bool, bool)>,
    bar_hidden: bool,
    /// Barras secundarias que tienen hueco reservado en pantalla.
    placed_bars: usize,
    tray_prune_tick: u32,
    tray_retry_at: Instant,
    /// `--no-shell`: no toca la barra de Windows ni reserva espacio (pruebas).
    touch_shell: bool,
    /// Modo shell: la capa de escritorio ya es la ventana de shell de la sesión.
    shell_claimed: bool,
    /// Modo shell: ya se avisó a Winlogon de que el escritorio está listo.
    shell_ready: bool,
}

impl LightDesktopApp {
    pub fn new(cc: &eframe::CreationContext<'_>, shared: Arc<Shared>, touch_shell: bool) -> Self {
        shared.set_ctx(cc.egui_ctx.clone());
        theme::install_fonts(&cc.egui_ctx);
        theme::set_high_contrast(platform::high_contrast());
        cc.egui_ctx.add_plugin(access::Access::default());
        let director = shared.clone();
        platform::reader_wake(move || director.repaint_of(launcher_viewport()));
        if let Some(render) = &cc.wgpu_render_state {
            theme::set_software_drawing(render.adapter.get_info().device_type == eframe::wgpu::DeviceType::Cpu);
            crate::crash::watch_graphics(render, shared.clone());
        }
        crate::crash::rehearse(cc.wgpu_render_state.as_ref());
        if let Some(monitor) = shared.shell.read().monitors.first() {
            access::set_zoom(&cc.egui_ctx, bar_viewport(0), access::bar_zoom(monitor));
        }
        if let Some(card) = cc.wgpu_render_state.as_ref().map(|render| render.adapter.get_info()) {
            let _ = shared.drawn_with.set(format!("{:?} · {}", card.backend, card.name));
        }
        shared.announce_news();
        Self {
            shared,
            bars: Vec::new(),
            island: Default::default(),
            desktops: Vec::new(),
            launcher: Arc::new(Mutex::new(launcher::LauncherUi::default())),
            switcher: Default::default(),
            peek_ui: Default::default(),
            toasts: Default::default(),
            panel: Default::default(),
            menu: Default::default(),
            clipboard: Default::default(),
            last_maintenance: crate::state::ago(Duration::from_secs(10)),
            maintained: (u64::MAX, u64::MAX),
            styled: None,
            bar_hidden: false,
            placed_bars: 0,
            tray_prune_tick: 0,
            tray_retry_at: Instant::now(),
            touch_shell,
            shell_claimed: false,
            shell_ready: false,
        }
    }

    fn monitors(&self) -> Vec<Monitor> {
        let monitors = self.shared.shell.read().monitors.clone();
        if monitors.is_empty() {
            vec![Monitor::fallback()]
        } else {
            monitors
        }
    }

    /// Mantiene cada barra en su monitor y la de Windows fuera de la vista.
    fn maintain(&mut self, ctx: &egui::Context, monitors: &[Monitor]) {
        use std::sync::atomic::Ordering::Relaxed;
        let now = (self.shared.layout_rev.load(Relaxed), self.shared.config_rev.load(Relaxed));
        // Si algo se ha movido, casi en el acto; si no, no hace falta mirar en cada dibujo.
        let every = Duration::from_millis(if now != self.maintained { 60 } else { 400 });
        let since = self.last_maintenance.elapsed();
        if since < every {
            // Lo que haya traído este dibujo (un globo de la bandeja, un USB) no puede quedarse
            // hasta el siguiente, que puede tardar un minuto.
            ctx.request_repaint_after(every - since);
            return;
        }
        self.maintained = now;
        self.last_maintenance = Instant::now();
        theme::set_high_contrast(platform::high_contrast());
        let bar_cfg = &self.shared.view_config().bar;

        let bars = if !bar_cfg.enabled {
            0
        } else if bar_cfg.all_monitors {
            monitors.len()
        } else {
            1
        };
        if bar_cfg.enabled {
            if self.bar_hidden {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                self.bar_hidden = false;
            }
        } else if !self.bar_hidden {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.bar_hidden = true;
        }

        if self.touch_shell {
            // Con un juego o un vídeo a pantalla completa, la barra de ese monitor cambia de capa, y
            // sigue así aunque entretanto se use otro monitor.
            let fullscreen: Vec<bool> = {
                let shell = self.shared.shell.read();
                (0..monitors.len()).map(|index| shell.is_fullscreen(index)).collect()
            };
            platform::docked_fullscreen(&monitors.iter().zip(&fullscreen).filter(|(_, full)| **full).map(|(monitor, _)| monitor).collect::<Vec<_>>());
            for (index, monitor) in monitors.iter().enumerate().take(bars) {
                // Qué hace entonces lo decide Ajustes › Barra.
                let layer = match (bar_cfg.on_fullscreen, fullscreen[index]) {
                    (FullscreenBar::OnTop, _) => BarLayer::Insist,
                    (_, false) => BarLayer::Top,
                    (FullscreenBar::Yield, true) => BarLayer::Bottom,
                    (FullscreenBar::Reveal, true) => BarLayer::Reveal,
                };
                if !platform::place_bar(index, monitor, bar_cfg.position, bar_cfg.height * access::bar_zoom(monitor), layer) {
                    // Su ventana aún no existe (un monitor recién enchufado).
                    ctx.request_repaint_after(Duration::from_millis(500));
                }
                let shared = self.shared.clone();
                platform::watch_drags(&platform::bar_title(index), move || shared.repaint_bar());
            }
            if platform::bars_settling() {
                ctx.request_repaint_after(Duration::from_millis(1400));
            }
            // Monitores desconectados o barras desactivadas: devuelven su hueco.
            for index in bars..self.placed_bars.max(bars) {
                platform::release_bar_at(index);
            }
            self.placed_bars = bars;
            // Como shell no hay barra de Windows que esconder.
            if !platform::is_shell() {
                platform::set_native_taskbar_hidden(bar_cfg.enabled && bar_cfg.hide_native_taskbar);
            }
        }
        if platform::is_shell() {
            if !self.shell_claimed {
                self.shell_claimed = platform::claim_shell_window();
            }
            // "Listo" es con la barra ya en pantalla (o, si está desactivada, con el escritorio).
            if !self.shell_ready && (self.placed_bars > 0 || self.shell_claimed) {
                platform::signal_shell_ready();
                self.shell_ready = true;
            }
            if !(self.shell_claimed && self.shell_ready) {
                ctx.request_repaint_after(Duration::from_secs(3));
            }
        }

        // Bandeja propia: solo tiene sentido si la barra de Windows está oculta (si no, habría dos).
        // Como shell no hay otra bandeja: la propia va siempre.
        let want_tray = bar_cfg.enabled
            && if platform::is_shell() {
                true
            } else {
                bar_cfg.tray && if cfg!(windows) { self.touch_shell && bar_cfg.hide_native_taskbar } else { true }
            };
        if want_tray != platform::tray_active() {
            if !want_tray {
                platform::tray_stop();
                self.tray_retry_at = Instant::now();
            } else if Instant::now() >= self.tray_retry_at {
                // Si no consigue arrancar no se insiste en cada vuelta.
                self.tray_retry_at = Instant::now() + Duration::from_secs(30);
                let shared = self.shared.clone();
                platform::tray_start(move || shared.repaint_bar());
            }
            ctx.request_repaint_after(Duration::from_secs(31));
            self.shared.repaint_bar();
        } else if want_tray {
            self.tray_prune_tick = self.tray_prune_tick.wrapping_add(1);
            if self.tray_prune_tick % 4 == 0 || theme::low_end() {
                platform::tray_prune();
            }
            // Los globos de aviso de los programas salen como avisos de LightDesktop.
            let balloons = platform::tray_take_balloons();
            if !balloons.is_empty() {
                for (title, text, icon) in balloons {
                    let title = if title.trim().is_empty() { "Aviso" } else { title.as_str() };
                    self.shared.toast(title, &text, ToastLevel::Info, 8, Some(ToastLink::TrayIcon(icon)));
                }
            }
        }
    }
}

/// Dónde nace una ventana, en píxeles: la biblioteca lo calcula con la escala de otro monitor.
fn born_at(title: &str, rect: egui::Rect, scale: f32) {
    if let Ok(mut places) = eframe::BORN_AT.lock() {
        places.insert(title.to_string(), [rect.left(), rect.top(), rect.right(), rect.bottom()].map(|v| (v * scale).round() as i32));
    }
}

/// Dónde va una ventana ampliada: `rect` está en sus puntos, y la biblioteca cuenta en los del monitor.
fn put(window: egui::ViewportBuilder, rect: egui::Rect, zoom: f32) -> egui::ViewportBuilder {
    window.with_position(rect.min * zoom).with_inner_size(rect.size() * zoom)
}

/// Posición y tamaño de una ventana que ocupa un monitor entero, en puntos lógicos.
fn monitor_geometry(monitor: &Monitor) -> (egui::Pos2, egui::Vec2) {
    let [x, y] = monitor.logical_pos();
    let [w, h] = monitor.logical_size();
    (egui::pos2(x, y), egui::vec2(w, h))
}

impl eframe::App for LightDesktopApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let beat = &self.shared.ui_beat;
        beat.logic.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        beat.minimized.store(ctx.input(|i| i.viewport().minimized) == Some(true), std::sync::atomic::Ordering::Relaxed);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shared.ui_beat.frames.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.shared.ui_beat.bar_wanted.store(false, std::sync::atomic::Ordering::Relaxed);
        *self.shared.ui_beat.last_frame.lock() = Instant::now();
        if self.shared.quitting() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        // El estilo visual se fija antes de dibujar nada: todas las ventanas leen la misma paleta.
        let cfg = self.shared.view_config();
        let look = (cfg.accent, cfg.style, cfg.performance.low_end, theme::high_contrast());
        theme::set_style(look.1);
        crate::ui::glass::set_tint(&cfg);
        theme::set_low_end(look.2);
        if self.styled != Some(look) {
            theme::install_style(&ctx, theme::accent(look.0));
            self.styled = Some(look);
            // Sin nada que se mueva basta una imagen en cola: una pantalla menos de memoria por ventana.
            frame.set_wgpu_surface_config(if look.2 { eframe::SurfaceConfig::LOW_LATENCY } else { eframe::WgpuConfiguration::default().surface });
            self.shared.repaint_all();
        }
        let monitors = self.monitors();
        self.maintain(&ctx, &monitors);
        while self.bars.len() < monitors.len() {
            self.bars.push(Arc::new(Mutex::new(bar::BarUi::default())));
            self.desktops.push(Arc::new(Mutex::new(desktop::DesktopUi::default())));
        }

        // El tamaño de texto de Windows: con cada barra crece lo que ocupa.
        let bar_height = |monitor: &Monitor| if cfg.bar.enabled { cfg.bar.height * access::bar_zoom(monitor) } else { 0.0 };
        for (index, monitor) in monitors.iter().enumerate() {
            access::set_zoom(&ctx, bar_viewport(index), access::bar_zoom(monitor));
            access::set_zoom(&ctx, desktop_viewport(index), access::zoom(monitor, SCREEN));
        }

        // La barra del monitor principal es esta misma ventana.
        bar::draw(ui, &self.shared, &mut self.bars[0].lock(), 0);

        let bar_top = cfg.bar.position == crate::config::BarPosition::Top;

        let mut viewports = Vec::new();
        if cfg.bar.enabled && cfg.bar.dock && !self.shared.shell.read().is_fullscreen(0)
            && !self.shared.ui.lock().launcher_open && !self.shared.playing() {
            use crate::ui::glass;
            let m = &monitors[0];
            let zoom = access::bar_zoom(m);
            let scale = zoom * m.scale;
            let music = cfg.bar.show_media && self.shared.media.fresh().is_some();
            let voice = cfg.bar.discord_controls && glass::discord(&self.shared).is_some();
            let width: f32 = 244.0 + if music { 104.0 } else { 0.0 } + if voice { 164.0 } else { 0.0 };
            let w = ((width * scale).round() as i32).min((m.width - 16).max(1));
            let x = m.x + (m.width - w) / 2;
            let y = m.y + (10.0 * scale).round() as i32;
            let at = [x, y, x+w, y+(48.0 * scale).round() as i32];
            let rect = egui::Rect::from_min_max(egui::pos2(x as f32, y as f32) / scale, egui::pos2(at[2] as f32, at[3] as f32) / scale);
            let id = glass::island_id();
            viewports.push(id);
            access::set_zoom(&ctx, id, zoom);
            born_at(glass::TITLE, rect, scale);
            let shared = self.shared.clone();
            let state = self.island.clone();
            ctx.show_viewport_deferred(id, put(egui::ViewportBuilder::default()
                .with_title(glass::TITLE).with_decorations(false).with_taskbar(false)
                .with_resizable(false).with_active(false).with_always_on_top(), rect, zoom),
                move |ui, _| glass::island(ui, &shared, &mut state.lock(), at));
        } else {
            *self.island.lock() = Default::default();
        }

        // Barras de los demás monitores.
        if cfg.bar.enabled && cfg.bar.all_monitors {
            for (index, monitor) in monitors.iter().enumerate().skip(1) {
                let (pos, size) = monitor_geometry(monitor);
                let height = bar_height(monitor);
                let y = if bar_top { pos.y } else { pos.y + size.y - height };
                let shared = self.shared.clone();
                let state = self.bars[index].clone();
                viewports.push(bar_viewport(index));
                ctx.show_viewport_deferred(
                    bar_viewport(index),
                    egui::ViewportBuilder::default()
                        .with_title(platform::bar_title(index))
                        .with_decorations(false)
                        .with_taskbar(false)
                        .with_resizable(false)
                        .with_active(false)
                        .with_always_on_top()
                        .with_position([pos.x, y])
                        .with_inner_size([size.x, height]),
                    move |ui, _class| {
                        bar::draw(ui, &shared, &mut state.lock(), index);
                    },
                );
            }
        }

        // Capa de escritorio: en todos los monitores o solo en el de los widgets.
        if cfg.desktop.enabled {
            let content = cfg.desktop.content_monitor.min(monitors.len() - 1);
            for (index, monitor) in monitors.iter().enumerate() {
                if !cfg.desktop.all_monitors && index != content {
                    continue;
                }
                let (mut pos, mut size) = monitor_geometry(monitor);
                // Vista previa fuera de Windows: el escritorio se coloca junto a la barra, no debajo.
                let has_bar = cfg.bar.enabled && (index == 0 || cfg.bar.all_monitors);
                if !platform::DESKTOP_UNDER_BAR && has_bar {
                    size.y -= bar_height(monitor);
                    if bar_top {
                        pos.y += bar_height(monitor);
                    }
                }
                let shared = self.shared.clone();
                let state = self.desktops[index].clone();
                viewports.push(desktop_viewport(index));
                ctx.show_viewport_deferred(
                    desktop_viewport(index),
                    egui::ViewportBuilder::default()
                        .with_title(platform::desktop_title(index))
                        .with_decorations(false)
                        .with_taskbar(false)
                        .with_resizable(false)
                        .with_active(false)
                        .with_position(pos)
                        .with_inner_size(size),
                    move |ui, _class| {
                        desktop::draw(ui, &shared, &mut state.lock(), index);
                    },
                );
            }
        }

        let switching = self.shared.switcher.lock().as_ref().map(|s| (s.windows.len(), s.monitor.min(monitors.len() - 1), s.pinned, s.quiet()));
        if let Some((_, _, _, Some(quiet))) = switching {
            ctx.request_repaint_after(quiet);
        } else if let Some((count, monitor, pinned, None)) = switching {
            let (rect, zoomed) = switcher::place(count, &monitors[monitor]);
            let shared = self.shared.clone();
            let state = self.switcher.clone();
            viewports.push(switcher_viewport());
            born_at(platform::SWITCHER_TITLE, rect, zoomed.monitor.scale);
            access::set_zoom(&ctx, switcher_viewport(), zoomed.zoom);
            ctx.show_viewport_deferred(
                switcher_viewport(),
                put(egui::ViewportBuilder::default(), rect, zoomed.zoom)
                    .with_title(platform::SWITCHER_TITLE)
                    .with_decorations(false)
                    .with_taskbar(false)
                    .with_resizable(false)
                    .with_active(pinned)
                    .with_always_on_top(),
                move |ui, _class| switcher::draw(ui, &shared, &mut state.lock()),
            );
        } else {
            platform::show_previews(platform::SWITCHER_TITLE, &[]);
        }

        // Las miniaturas del botón que tiene el ratón encima.
        let peek = self.shared.peek.lock().clone().filter(|p| cfg.bar.enabled && p.monitor < monitors.len());
        if let Some(mut peek) = peek {
            let place = access::fit(&monitors[peek.monitor], POPUP);
            peek.x *= place.from_bar;
            let (rect, layout) = switcher::peek_geometry(&peek, &place.monitor, cfg.bar.height * place.from_bar, bar_top);
            let scale = place.monitor.scale;
            let shared = self.shared.clone();
            let state = self.peek_ui.clone();
            viewports.push(peek_viewport());
            born_at(platform::PEEK_TITLE, rect, scale);
            access::set_zoom(&ctx, peek_viewport(), place.zoom);
            ctx.show_viewport_deferred(
                peek_viewport(),
                put(egui::ViewportBuilder::default(), rect, place.zoom)
                    .with_title(platform::PEEK_TITLE)
                    .with_decorations(false)
                    .with_taskbar(false)
                    .with_resizable(false)
                    .with_active(false)
                    .with_always_on_top(),
                move |ui, _class| switcher::draw_peek(ui, &shared, &mut state.lock(), &peek, &layout, rect, scale),
            );
        } else {
            self.peek_ui.lock().closed();
            platform::show_previews(platform::PEEK_TITLE, &[]);
        }

        // El panel rápido, junto al reloj que lo abrió.
        let mut beside = None;
        let panel = self.shared.panel_monitor();
        if panel.is_some_and(|index| !cfg.bar.enabled || index >= monitors.len()) {
            self.shared.close_panel("sin barra");
        } else if let Some(index) = panel {
            let Zoomed { monitor, zoom, from_bar } = access::fit(&monitors[index], quick_panel::NEEDS);
            let scale = monitor.scale;
            let place = quick_panel::geometry(quick_panel::parts(&self.shared), &monitor, cfg.bar.height * from_bar, bar_top);
            let shared = self.shared.clone();
            let state = self.panel.clone();
            viewports.push(panel_viewport());
            born_at(platform::PANEL_TITLE, place.rect, scale);
            access::set_zoom(&ctx, panel_viewport(), zoom);
            if index == 0 {
                beside = Some((place.rect.left() * scale) as i32);
            }
            ctx.show_viewport_deferred(
                panel_viewport(),
                put(egui::ViewportBuilder::default(), place.rect, zoom)
                    .with_title(platform::PANEL_TITLE)
                    .with_decorations(false)
                    .with_taskbar(false)
                    .with_resizable(false)
                    .with_always_on_top(),
                move |ui, _class| quick_panel::draw(ui, &shared, &mut state.lock(), &place, scale),
            );
        }

        // El menú de clic derecho de la barra. Mientras espera a su lista de salto aún no hay ventana.
        if let Some((index, rect)) = bar_menu::prepare(&self.shared, &ctx, &monitors, cfg.bar.enabled.then_some((cfg.bar.height, bar_top))) {
            let Zoomed { monitor, zoom, .. } = access::fit(&monitors[index], POPUP);
            let scale = monitor.scale;
            let shared = self.shared.clone();
            let state = self.menu.clone();
            viewports.push(menu_viewport());
            born_at(platform::MENU_TITLE, rect, scale);
            access::set_zoom(&ctx, menu_viewport(), zoom);
            if index == 0 && toasts::under(&monitor, rect) {
                beside = Some((rect.left() * scale) as i32);
            }
            ctx.show_viewport_deferred(
                menu_viewport(),
                put(egui::ViewportBuilder::default(), rect, zoom)
                    .with_title(platform::MENU_TITLE)
                    .with_decorations(false)
                    .with_taskbar(false)
                    .with_resizable(false)
                    .with_always_on_top(),
                move |ui, _class| bar_menu::draw(ui, &shared, &mut state.lock(), rect, scale),
            );
        }

        // El historial del portapapeles, junto a lo que se estuviera escribiendo.
        let open = *self.shared.clipboard.open.lock();
        if let Some(open) = open {
            let Zoomed { monitor, zoom, from_bar } = access::fit(&monitors[open.monitor.min(monitors.len() - 1)], POPUP);
            let scale = monitor.scale;
            let bar_height = cfg.bar.height * from_bar;
            let bar = match (cfg.bar.enabled, bar_top) {
                (false, _) => [0.0, 0.0],
                (true, true) => [bar_height, 0.0],
                (true, false) => [0.0, bar_height],
            };
            let rect = clipboard::geometry(clipboard::height(&self.shared), open.anchor, &monitor, bar);
            let shared = self.shared.clone();
            let state = self.clipboard.clone();
            viewports.push(clipboard_viewport());
            born_at(platform::CLIPBOARD_TITLE, rect, scale);
            access::set_zoom(&ctx, clipboard_viewport(), zoom);
            ctx.show_viewport_deferred(
                clipboard_viewport(),
                put(egui::ViewportBuilder::default(), rect, zoom)
                    .with_title(platform::CLIPBOARD_TITLE)
                    .with_decorations(false)
                    .with_taskbar(false)
                    .with_resizable(false)
                    .with_always_on_top(),
                move |ui, _class| clipboard::draw(ui, &shared, &mut state.lock(), rect, scale),
            );
        } else {
            // Las muestras de lo copiado tampoco se quedan.
            *self.clipboard.lock() = Default::default();
        }

        // Los avisos: su ventana solo existe mientras hay alguno que enseñar.
        if let Some(stack) = toasts::stack(&ctx, &self.shared, &monitors[0], bar_height(&monitors[0]), cfg.bar.enabled && bar_top, beside) {
            let shared = self.shared.clone();
            let state = self.toasts.clone();
            if state.lock().is_new(&stack) {
                ctx.request_repaint_of(toasts_viewport());
            }
            viewports.push(toasts_viewport());
            access::set_zoom(&ctx, toasts_viewport(), stack.zoom);
            ctx.show_viewport_deferred(
                toasts_viewport(),
                put(egui::ViewportBuilder::default(), stack.rect, stack.zoom)
                    .with_title(platform::TOASTS_TITLE)
                    .with_decorations(false)
                    .with_taskbar(false)
                    .with_resizable(false)
                    .with_active(false)
                    // Solo hasta el primer dibujo: lo quita `place_toasts`.
                    .with_mouse_passthrough(cfg!(windows))
                    .with_always_on_top(),
                move |ui, _class| toasts::draw(ui, &shared, &mut state.lock(), &stack),
            );
        } else {
            *self.toasts.lock() = Default::default();
        }

        let (launcher_open, launcher_monitor) = {
            let ui_state = self.shared.ui.lock();
            (ui_state.launcher_open, ui_state.launcher_monitor.min(monitors.len() - 1))
        };
        if launcher_open {
            let (pos, size) = monitor_geometry(&monitors[launcher_monitor]);
            let shared = self.shared.clone();
            let state = self.launcher.clone();
            viewports.push(launcher_viewport());
            access::set_zoom(&ctx, launcher_viewport(), access::zoom(&monitors[launcher_monitor], SCREEN));
            born_at(platform::LAUNCHER_TITLE, egui::Rect::from_min_size(pos, size), monitors[launcher_monitor].scale);
            ctx.show_viewport_deferred(
                launcher_viewport(),
                egui::ViewportBuilder::default()
                    .with_title(platform::LAUNCHER_TITLE)
                    .with_decorations(false)
                    .with_taskbar(false)
                    .with_resizable(false)
                    .with_always_on_top()
                    .with_position(pos)
                    .with_inner_size(size),
                move |ui, _class| {
                    launcher::draw(ui, &shared, &mut state.lock());
                },
            );
        }
        self.shared.set_viewports(&ctx, viewports);
    }

    fn on_exit(&mut self) {
        if self.touch_shell {
            platform::release_bar();
            platform::restore_native_taskbar();
        }
        self.shared.request_quit();
        self.shared.usage.lock().save_if_dirty();
        self.shared.save_config();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::bg1().to_normalized_gamma_f32()
    }
}
