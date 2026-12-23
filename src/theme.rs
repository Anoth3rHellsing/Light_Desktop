//! Paleta, tipografías y estilo de los controles.

use crate::config::{Accent, UiStyle, WallpaperStyle};
use eframe::egui::{self, Color32, FontFamily, FontId};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;

/// Colores y trazos de un estilo visual. El acento y el fondo se eligen aparte.
pub struct Palette {
    pub bg0: Color32,
    pub bg1: Color32,
    pub panel: Color32,
    pub panel_hi: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    /// Opacidad de los filetes (blanco sobre oscuro).
    pub line: f32,
    pub line_hi: f32,
}

/// El original: azul noche, plano, paneles translúcidos discretos.
const LUMEN: Palette = Palette {
    bg0: Color32::from_rgb(6, 8, 12),
    bg1: Color32::from_rgb(11, 14, 20),
    panel: Color32::from_rgb(17, 22, 32),
    panel_hi: Color32::from_rgb(27, 34, 48),
    text: Color32::from_rgb(232, 237, 245),
    text_dim: Color32::from_rgb(160, 171, 189),
    text_faint: Color32::from_rgb(0x84, 0x90, 0xA4),
    line: 0.08,
    line_hi: 0.18,
};

/// Cristal: vidrio azulado que deja ver el fondo, con brillo y bordes de luz.
const GLASS: Palette = Palette {
    bg0: Color32::from_rgb(7, 12, 22),
    bg1: Color32::from_rgb(16, 26, 44),
    panel: Color32::from_rgb(44, 66, 100),
    panel_hi: Color32::from_rgb(70, 98, 140),
    text: Color32::from_rgb(246, 249, 253),
    text_dim: Color32::from_rgb(202, 214, 230),
    text_faint: Color32::from_rgb(0xAA, 0xB9, 0xCF),
    line: 0.20,
    line_hi: 0.36,
};

/// Grafito: gris neutro, opaco y de esquinas rectas.
const GRAPHITE: Palette = Palette {
    bg0: Color32::from_rgb(17, 17, 18),
    bg1: Color32::from_rgb(27, 27, 29),
    panel: Color32::from_rgb(37, 37, 40),
    panel_hi: Color32::from_rgb(54, 54, 58),
    text: Color32::from_rgb(238, 238, 238),
    text_dim: Color32::from_rgb(174, 174, 178),
    text_faint: Color32::from_rgb(0x96, 0x96, 0x9B),
    line: 0.11,
    line_hi: 0.24,
};

/// Con un tema de contraste de Windows: negro, blanco y líneas que se ven, sin nada translúcido.
const CONTRAST: Palette = Palette {
    bg0: Color32::BLACK,
    bg1: Color32::BLACK,
    panel: Color32::BLACK,
    panel_hi: Color32::from_rgb(44, 44, 44),
    text: Color32::WHITE,
    text_dim: Color32::from_rgb(236, 236, 236),
    text_faint: Color32::from_rgb(212, 212, 212),
    line: 0.55,
    line_hi: 0.85,
};

static HIGH_CONTRAST: AtomicBool = AtomicBool::new(false);

pub fn high_contrast() -> bool {
    HIGH_CONTRAST.load(Ordering::Relaxed)
}

pub fn set_high_contrast(on: bool) {
    HIGH_CONTRAST.store(on, Ordering::Relaxed);
}

/// Estilo en uso. Lo fija la ventana principal al empezar cada fotograma.
static STYLE: AtomicU8 = AtomicU8::new(0);

/// Movimiento y giros en 3D. Se apaga en Ajustes o solo, cuando el equipo no llega a dibujarlos.
static MOTION: AtomicBool = AtomicBool::new(true);
static SOFTWARE: AtomicBool = AtomicBool::new(false);

/// LowEnd: todo quieto y plano. Es lo único que hay que preguntar al dibujar algo nuevo.
static LOW_END: AtomicBool = AtomicBool::new(false);

pub fn low_end() -> bool {
    LOW_END.load(Ordering::Relaxed)
}

pub fn set_low_end(on: bool) {
    LOW_END.store(on, Ordering::Relaxed);
}

/// ¿Conviene que la pantalla entera no se redibuje sola? Con LowEnd, y también sin gráfica que
/// ayude: cada pasada por software cuesta más de un segundo de procesador.
pub fn still() -> bool {
    low_end() || software_drawing()
}

/// Duración de una transición: con LowEnd, ninguna.
pub fn secs(normal: f32) -> f32 {
    if low_end() { 0.0 } else { normal }
}

/// ¿Se dibuja por CPU? Pasa en máquinas virtuales y equipos sin tarjeta gráfica.
pub fn software_drawing() -> bool {
    SOFTWARE.load(Ordering::Relaxed)
}

pub fn set_software_drawing(on: bool) {
    SOFTWARE.store(on, Ordering::Relaxed);
}

pub fn set_motion(on: bool) {
    MOTION.store(on, Ordering::Relaxed);
}

pub fn motion() -> bool {
    MOTION.load(Ordering::Relaxed) && !low_end()
}

pub fn set_style(style: UiStyle) {
    STYLE.store(style as u8, Ordering::Relaxed);
}

pub fn style() -> UiStyle {
    // El alto contraste se dibuja como Grafito: opaco y con líneas.
    if high_contrast() {
        return UiStyle::Graphite;
    }
    match STYLE.load(Ordering::Relaxed) {
        1 => UiStyle::Glass,
        2 => UiStyle::Graphite,
        _ => UiStyle::Lumen,
    }
}

pub fn palette_of(style: UiStyle) -> &'static Palette {
    match style {
        UiStyle::Lumen => &LUMEN,
        UiStyle::Glass => &GLASS,
        UiStyle::Graphite => &GRAPHITE,
    }
}

pub fn palette() -> &'static Palette {
    if high_contrast() { &CONTRAST } else { palette_of(style()) }
}

pub fn bg0() -> Color32 {
    palette().bg0
}

pub fn bg1() -> Color32 {
    palette().bg1
}

pub fn panel() -> Color32 {
    palette().panel
}

pub fn panel_hi() -> Color32 {
    palette().panel_hi
}

pub fn text() -> Color32 {
    palette().text
}

pub fn text_dim() -> Color32 {
    palette().text_dim
}

pub fn text_faint() -> Color32 {
    palette().text_faint
}

/// Radio de esquina según el estilo. Solo hay tres (6 controles, 10 tarjetas, 14 ventanas) y lo que
/// se pida se lleva al más cercano; Cristal suaviza algo más los grandes y Grafito no redondea.
pub fn radius(base: f32) -> f32 {
    let step = match base {
        b if b <= 2.0 => b,
        b if b <= 7.0 => 6.0,
        b if b <= 11.0 => 10.0,
        _ => 14.0,
    };
    match style() {
        UiStyle::Lumen => step,
        UiStyle::Glass => if step >= 10.0 { step + 2.0 } else { step },
        UiStyle::Graphite => 0.0,
    }
}

/// Para formas redondeadas en proporción a su tamaño (medidores, teselas): recta en Grafito.
pub fn rounded(radius: f32) -> f32 {
    if style() == UiStyle::Graphite { 0.0 } else { radius }
}

static BUSY_WALLPAPER: AtomicBool = AtomicBool::new(false);

/// Relieve y Planetario llevan cuerpos con borde: a través de una tarjeta estorban al leer.
pub fn set_wallpaper(style: WallpaperStyle) {
    BUSY_WALLPAPER.store(matches!(style, WallpaperStyle::Terrain | WallpaperStyle::Planets), Ordering::Relaxed);
}

/// La opacidad de una tarjeta que va directamente sobre el fondo.
pub fn over_wallpaper(base: f32) -> f32 {
    if BUSY_WALLPAPER.load(Ordering::Relaxed) { base.max(0.84) } else { base }
}

/// Opacidad real de un panel que en el estilo original tendría `base`.
pub fn panel_opacity(base: f32) -> f32 {
    panel_opacity_of(style(), base)
}

pub fn panel_opacity_of(style: UiStyle, base: f32) -> f32 {
    match style {
        UiStyle::Lumen => base,
        // El vidrio deja pasar más fondo; el brillo y los bordes hacen el resto.
        UiStyle::Glass => base * 0.80,
        UiStyle::Graphite => base.max(0.96),
    }
}

/// Cuánto se atenúa el fondo detrás del Director (0 = nada, 1 = casi negro). Encima va texto: los
/// fondos claros se atenúan más, y una imagen, que puede ser blanca, más todavía.
pub fn backdrop_dim(over: WallpaperStyle) -> f32 {
    backdrop_dim_of(style(), over)
}

pub fn backdrop_dim_of(style: UiStyle, over: WallpaperStyle) -> f32 {
    let [plain, bright, image] = match style {
        UiStyle::Lumen => [0.72, 0.86, 0.96],
        UiStyle::Glass => [0.58, 0.76, 0.96],
        UiStyle::Graphite => [1.0; 3],
    };
    match over {
        WallpaperStyle::Terrain | WallpaperStyle::Solstice => bright,
        WallpaperStyle::Image => image,
        _ => plain,
    }
}

/// Cuánta luz cae sobre el borde de arriba de un panel de Cristal.
pub const SHEEN_LIGHT: f32 = 0.12;

/// Con qué color se atenúa: Cristal tiñe el fondo de azul en vez de apagarlo.
pub fn backdrop_tint() -> Color32 {
    backdrop_tint_of(style())
}

pub fn backdrop_tint_of(style: UiStyle) -> Color32 {
    match style {
        UiStyle::Glass => Color32::from_rgb(15, 31, 60),
        _ if high_contrast() => Color32::BLACK,
        _ => palette_of(style).bg0,
    }
}

/// Un color del fondo dinámico en el estilo en uso: en Grafito, sin tono.
pub fn scenery(color: Color32) -> Color32 {
    if style() != UiStyle::Graphite {
        return color;
    }
    let grey = 0.30 * color.r() as f32 + 0.59 * color.g() as f32 + 0.11 * color.b() as f32;
    Color32::from_gray(grey.round() as u8)
}

/// Opacidad de lo que no se puede usar ahora.
pub const DISABLED: f32 = 0.45;

pub const OK: Color32 = Color32::from_rgb(110, 231, 160);
pub const WARN: Color32 = Color32::from_rgb(255, 170, 70);
pub const BAD: Color32 = Color32::from_rgb(255, 107, 107);

pub fn accent(accent: Accent) -> Color32 {
    let [r, g, b] = accent.rgb();
    Color32::from_rgb(r, g, b)
}

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Mismo color con otra opacidad (0..1).
pub fn alpha(color: Color32, a: f32) -> Color32 {
    let a = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

pub fn white(a: f32) -> Color32 {
    alpha(Color32::WHITE, a)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}

pub fn line() -> Color32 {
    white(palette().line)
}

pub fn line_hi() -> Color32 {
    white(palette().line_hi)
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Tipografía de titulares (Bahnschrift en Windows).
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Carga las fuentes del sistema (si las hay) y define las familias "display" y "bold".
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let base: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut ui_first = base.clone();
    let mut bold = base.clone();
    let mut display = base.clone();

    for (name, bytes) in crate::platform::load_ui_fonts() {
        fonts.font_data.insert(name.clone(), Arc::new(egui::FontData::from_static(bytes)));
        match name.as_str() {
            "ui" => {
                ui_first.insert(0, name.clone());
                bold.insert(0, name.clone());
                display.insert(0, name);
            }
            "ui-bold" => bold.insert(0, name),
            "display" => display.insert(0, name),
            _ => {}
        }
    }
    fonts.families.insert(FontFamily::Proportional, ui_first);
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    fonts.families.insert(FontFamily::Name("display".into()), display);
    ctx.set_fonts(fonts);
}

/// Estilo oscuro propio para los controles estándar (ajustes, menús, campos de texto),
/// con la paleta del estilo visual en uso.
pub fn install_style(ctx: &egui::Context, accent_color: Color32) {
    let p = palette();
    let glass = style() == UiStyle::Glass;
    ctx.set_theme(egui::Theme::Dark);
    // Entre que se pulsa y se suelta puede caber un dibujo entero: donde cada uno tarda cerca de un
    // segundo, con el tope de fábrica (0,8 s) se perdían clics.
    ctx.options_mut(|o| o.input_options.max_click_duration = if still() { 4.0 } else { 0.8 });
    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = p.bg0;
        v.window_fill = if glass { mix(p.bg1, p.panel, 0.35) } else { p.panel };
        v.extreme_bg_color = mix(p.bg0, p.bg1, 0.5);
        v.faint_bg_color = p.panel;
        v.override_text_color = Some(p.text);
        v.hyperlink_color = accent_color;
        v.selection.bg_fill = alpha(accent_color, 0.30);
        v.selection.stroke = egui::Stroke::new(1.0, accent_color);
        v.window_stroke = egui::Stroke::new(1.0, line_hi());
        let window_radius = egui::CornerRadius::same(radius(8.0) as u8);
        v.window_corner_radius = window_radius;
        v.menu_corner_radius = window_radius;
        // Grafito separa con líneas, no con sombras.
        let flat = self::style() == UiStyle::Graphite;
        v.popup_shadow = if flat || low_end() { egui::Shadow::NONE } else { egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(140) } };
        v.handle_shape = if flat { egui::style::HandleShape::Rect { aspect_ratio: 0.5 } } else { egui::style::HandleShape::Circle };
        v.disabled_alpha = DISABLED;
        // Un cursor que parpadea redibuja la ventana entera dos veces por segundo.
        v.text_cursor.blink = !low_end();
        style.animation_time = secs(egui::Style::default().animation_time);

        // En Cristal los controles son vidrio claro sobre el panel; en el resto, relleno opaco.
        let control = if glass { alpha(mix(p.panel_hi, Color32::WHITE, 0.10), 0.55) } else { mix(p.panel, p.panel_hi, 0.6) };
        let corner = egui::CornerRadius::same(radius(6.0) as u8);
        v.widgets.noninteractive.bg_fill = p.panel;
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, line());
        v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, p.text_dim);
        v.widgets.noninteractive.corner_radius = corner;

        v.widgets.inactive.bg_fill = control;
        v.widgets.inactive.weak_bg_fill = control;
        // El borde es lo único que se ve de una casilla sin marcar.
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.5, alpha(p.text_faint, 0.85));
        v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, p.text);
        v.widgets.inactive.corner_radius = corner;

        v.widgets.hovered.bg_fill = mix(p.panel_hi, accent_color, 0.12);
        v.widgets.hovered.weak_bg_fill = mix(p.panel_hi, accent_color, 0.12);
        v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, alpha(accent_color, 0.7));
        v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, Color32::WHITE);
        v.widgets.hovered.corner_radius = corner;

        v.widgets.active.bg_fill = mix(p.panel_hi, accent_color, 0.35);
        v.widgets.active.weak_bg_fill = mix(p.panel_hi, accent_color, 0.35);
        v.widgets.active.bg_stroke = egui::Stroke::new(1.0, accent_color);
        v.widgets.active.fg_stroke = egui::Stroke::new(1.0, Color32::WHITE);
        v.widgets.active.corner_radius = corner;

        v.widgets.open = v.widgets.active;

        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.menu_margin = egui::Margin::same(8);
        style.interaction.selectable_labels = false;
        style.text_styles.insert(egui::TextStyle::Body, body(14.0));
        style.text_styles.insert(egui::TextStyle::Button, body(14.0));
        style.text_styles.insert(egui::TextStyle::Small, body(11.5));
        style.text_styles.insert(egui::TextStyle::Heading, display(20.0));
        style.text_styles.insert(egui::TextStyle::Monospace, mono(13.0));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Contraste WCAG entre dos colores opacos.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let lum = |c: Color32| {
            let ch = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        };
        let (hi, lo) = if lum(a) > lum(b) { (lum(a), lum(b)) } else { (lum(b), lum(a)) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn every_style_keeps_text_readable() {
        for style in UiStyle::ALL {
            let p = palette_of(style);
            // Texto principal y secundario sobre el panel más claro del estilo.
            assert!(contrast(p.text, p.panel_hi) >= 4.5, "{style:?}: texto");
            assert!(contrast(p.text_dim, p.panel) >= 4.5, "{style:?}: texto secundario");
            assert!(contrast(p.text_faint, p.panel) >= 4.5, "{style:?}: texto tenue");
        }
        // 7 es lo que pide el nivel más exigente.
        assert!(contrast(CONTRAST.text, CONTRAST.panel_hi) >= 7.0 && contrast(CONTRAST.text_faint, CONTRAST.panel_hi) >= 7.0);
    }
}
