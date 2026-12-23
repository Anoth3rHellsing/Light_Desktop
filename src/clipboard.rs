//! Historial del portapapeles, para Win+V cuando LightDesktop es el shell. Apagado de serie.
//!
//! Lo copiado puede ser cualquier cosa, también una contraseña: vive solo en la memoria de este
//! programa, con tope, y se borra al apagarlo o al cerrar. No se guarda lo que quien copia pide que no
//! se guarde, y de aquí solo salen cuentas (`to_json`): ni registros, ni MCP, ni avisos. Por eso
//! nada de este fichero sabe escribirse como texto (`Debug`).

use crate::platform::{self, IconImage};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::Instant;

/// Los mismos que guarda Windows.
pub const MAX_ITEMS: usize = 25;
/// Más largo que esto no se elige de una lista: se vuelve a copiar.
pub const MAX_TEXT: usize = 512 * 1024;
pub const MAX_IMAGE: usize = 8 * 1024 * 1024;
/// Entre todo. Al pasarse salen los más antiguos.
const MAX_TOTAL: usize = 24 * 1024 * 1024;
/// Una pantalla 8K cabe; más allá, solo mirarla ocuparía demasiado.
pub const MAX_PIXELS: u32 = 7680 * 4320;
/// La imagen de muestra, en píxeles.
const THUMB: [u32; 2] = [560, 176];

/// Con qué pide un programa que lo copiado no se guarde. Lo ponen los gestores de contraseñas.
#[derive(Clone, Copy, Default)]
pub struct Marks {
    /// `ExcludeClipboardContentFromMonitorProcessing`: basta con que esté.
    pub exclude: bool,
    /// `Clipboard Viewer Ignore`: lo mismo, más antiguo.
    pub ignore: bool,
    /// `CanIncludeInClipboardHistory`: 0 es que no.
    pub can_include: Option<u32>,
}

impl Marks {
    pub fn private(self) -> bool {
        self.exclude || self.ignore || self.can_include == Some(0)
    }
}

/// Lo que había en el portapapeles al mirarlo.
pub enum Taken {
    /// Nada que sepamos guardar (archivos, formatos propios de un programa).
    Nothing,
    Private,
    TooBig,
    Text(String),
    /// Ya venía así de quien lo copió.
    Png(Vec<u8>),
    Pixels(IconImage),
}

pub enum Content {
    Text(String),
    Image(Picture),
}

pub struct Picture {
    pub png: Vec<u8>,
    pub size: [u32; 2],
    pub thumb: IconImage,
}

impl Content {
    fn bytes(&self) -> usize {
        match self {
            Content::Text(text) => text.len(),
            Content::Image(picture) => picture.png.len() + picture.thumb.rgba.len(),
        }
    }

    fn same(&self, other: &Content) -> bool {
        match (self, other) {
            (Content::Text(a), Content::Text(b)) => a == b,
            (Content::Image(a), Content::Image(b)) => a.size == b.size && a.png == b.png,
            _ => false,
        }
    }

    /// Prepara lo que se ha leído. `None` si no se guarda.
    fn of(taken: Taken) -> Option<Content> {
        match taken {
            Taken::Text(text) if text.len() <= MAX_TEXT && !text.trim().is_empty() => Some(Content::Text(text)),
            Taken::Png(png) => decode(&png).and_then(|pixels| picture(png, &pixels)).map(Content::Image),
            Taken::Pixels(IconImage { width, height, rgba }) => {
                let pixels = image::RgbaImage::from_raw(width, height, rgba)?;
                let mut png = Vec::new();
                pixels.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
                picture(png, &pixels).map(Content::Image)
            }
            _ => None,
        }
    }
}

/// Los píxeles de un PNG, si no es descomunal.
fn decode(png: &[u8]) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_PIXELS as u64 * 8);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    (image.width().checked_mul(image.height())? <= MAX_PIXELS).then(|| image.into_rgba8())
}

fn picture(png: Vec<u8>, pixels: &image::RgbaImage) -> Option<Picture> {
    let (width, height) = pixels.dimensions();
    if width == 0 || height == 0 || png.len() > MAX_IMAGE {
        return None;
    }
    let fit = (THUMB[0] as f32 / width as f32).min(THUMB[1] as f32 / height as f32).min(1.0);
    let side = |v: u32| ((v as f32 * fit).round() as u32).max(1);
    let mut small = image::imageops::thumbnail(pixels, side(width), side(height));
    // Como lo quieren las texturas: el color ya multiplicado por su transparencia.
    for p in small.pixels_mut() {
        let a = p[3] as u32;
        for c in 0..3 {
            p[c] = (p[c] as u32 * a / 255) as u8;
        }
    }
    let thumb = IconImage { width: small.width(), height: small.height(), rgba: small.into_raw() };
    Some(Picture { png, size: [width, height], thumb })
}

/// Los píxeles de una imagen guardada, para devolverla al portapapeles.
pub fn pixels(picture: &Picture) -> Option<IconImage> {
    let image = decode(&picture.png)?;
    Some(IconImage { width: image.width(), height: image.height(), rgba: image.into_raw() })
}

#[derive(Clone)]
pub struct Clip {
    pub id: u64,
    pub content: Arc<Content>,
    /// El número que Windows le dio al portapapeles con esto dentro: mientras no cambie, sigue ahí.
    pub seq: u32,
}

#[derive(Default)]
pub struct History {
    on: bool,
    /// Lo último, delante.
    items: Vec<Clip>,
    next: u64,
    /// Desde que se encendió: lo que alguien pidió no guardar y lo que no cabía.
    private: u32,
    too_big: u32,
}

impl History {
    pub fn on(&self) -> bool {
        self.on
    }

    /// Al apagarlo no queda nada.
    pub fn switch(&mut self, on: bool) {
        *self = History { on, next: self.next, ..Default::default() };
    }

    pub fn items(&self) -> &[Clip] {
        &self.items
    }

    /// Lo pone el primero. Si ya estaba, lo sube.
    fn push(&mut self, content: Content, seq: u32) {
        // Se ha podido apagar mientras se preparaba.
        if !self.on {
            return;
        }
        let known = self.items.iter().position(|clip| clip.content.same(&content));
        let clip = match known {
            Some(at) => Clip { seq, ..self.items.remove(at) },
            None => {
                self.next += 1;
                Clip { id: self.next, content: Arc::new(content), seq }
            }
        };
        self.items.insert(0, clip);
        let (mut total, mut keep) = (0, 0);
        for clip in self.items.iter().take(MAX_ITEMS) {
            total += clip.content.bytes();
            if total > MAX_TOTAL {
                break;
            }
            keep += 1;
        }
        self.items.truncate(keep.max(1));
    }

    pub fn remove(&mut self, id: u64) {
        self.items.retain(|clip| clip.id != id);
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Lo único que se cuenta fuera.
    pub fn to_json(&self) -> serde_json::Value {
        let images = self.items.iter().filter(|clip| matches!(*clip.content, Content::Image(_))).count();
        serde_json::json!({ "on": self.on, "items": self.items.len(), "images": images, "private": self.private, "too_big": self.too_big })
    }
}

/// La ventana del historial, abierta.
#[derive(Clone, Copy)]
pub struct Open {
    pub at: Instant,
    pub monitor: usize,
    /// Junto a qué sale, en píxeles: el cursor de escribir o el ratón (`[izquierda, arriba, abajo]`).
    pub anchor: [i32; 3],
    /// La ventana en la que se va a pegar.
    pub before: isize,
}

#[derive(Default)]
pub struct Clipboard {
    pub history: Arc<Mutex<History>>,
    pub open: Mutex<Option<Open>>,
    /// Por qué se cerró la última vez (diagnóstico).
    pub closed: Mutex<Option<&'static str>>,
}

impl Clipboard {
    /// Enciende o apaga la escucha. Apagada no hay nada: ni hilo, ni ventana, ni memoria.
    pub fn switch(&self, on: bool, changed: impl Fn() + Send + 'static) {
        {
            let mut history = self.history.lock();
            if history.on() == on {
                return;
            }
            history.switch(on);
        }
        if !on {
            return platform::clipboard_unwatch();
        }
        let history = self.history.clone();
        platform::clipboard_watch(move |taken, seq| {
            match taken {
                Taken::Private => history.lock().private += 1,
                Taken::TooBig => history.lock().too_big += 1,
                taken => match Content::of(taken) {
                    Some(content) => history.lock().push(content, seq),
                    None => return,
                },
            }
            changed();
        });
    }
}

/// Un texto en unas pocas líneas: sin la sangría común ni renglones en blanco.
pub fn excerpt(text: &str, lines: usize) -> String {
    let mut out = String::new();
    // Lo que no se va a ver no se recorre: puede ser medio mega.
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()).take(lines) {
        if !out.is_empty() {
            out.push('\n');
        }
        out.extend(line.chars().take(200).map(|c| if c == '\t' { ' ' } else { c }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Content {
        Content::of(Taken::Text(text.into())).unwrap_or_else(|| panic!("no se guardó"))
    }

    fn on() -> History {
        let mut history = History::default();
        history.switch(true);
        history
    }

    fn texts(history: &History) -> Vec<String> {
        history.items.iter().map(|clip| if let Content::Text(text) = &*clip.content { text.clone() } else { "imagen".into() }).collect()
    }

    #[test]
    fn whoever_copies_can_ask_not_to_keep_it() {
        assert!(!Marks::default().private());
        assert!(Marks { exclude: true, ..Default::default() }.private());
        assert!(Marks { ignore: true, ..Default::default() }.private());
        assert!(Marks { can_include: Some(0), ..Default::default() }.private());
        assert!(!Marks { can_include: Some(1), ..Default::default() }.private());
    }

    #[test]
    fn keeps_the_latest_and_does_not_repeat() {
        let mut history = on();
        for (i, copied) in ["a", "b", "a", "c"].iter().enumerate() {
            history.push(text(copied), i as u32);
        }
        assert_eq!(texts(&history), ["c", "a", "b"]);
        assert_eq!(history.items[1].seq, 2, "recuerda la última vez que se copió");
        for i in 0..60 {
            history.push(text(&format!("n{i}")), 0);
        }
        assert_eq!(history.items.len(), MAX_ITEMS);
        assert_eq!(texts(&history)[0], "n59");
        let id = history.items[1].id;
        history.remove(id);
        assert_eq!(texts(&history)[1], "n57");
        history.clear();
        assert!(history.items.is_empty() && history.on());
    }

    #[test]
    fn turning_it_off_forgets_everything() {
        let mut history = on();
        history.push(text("secreto"), 1);
        history.switch(false);
        assert!(history.items.is_empty());
        history.push(text("tarde"), 2);
        assert!(history.items.is_empty(), "lo que llega después de apagarlo tampoco entra");
    }

    #[test]
    fn there_is_a_limit_for_everything() {
        assert!(Content::of(Taken::Text("x".repeat(MAX_TEXT + 1))).is_none());
        assert!(Content::of(Taken::Text(" \n\t ".into())).is_none());
        assert!(Content::of(Taken::Png(b"no es una imagen".to_vec())).is_none());
        let mut history = on();
        for i in 0..MAX_ITEMS {
            let mut big = format!("{i:03}");
            big.extend(std::iter::repeat_n('x', 200_000));
            history.push(text(&big), 0);
            history.push(Content::Image(Picture { png: vec![i as u8; 2_000_000], size: [1, 1], thumb: IconImage { width: 1, height: 1, rgba: vec![0; 4] } }), 0);
        }
        let total: usize = history.items.iter().map(|clip| clip.content.bytes()).sum();
        assert!(total <= MAX_TOTAL && history.items.len() > 10, "{} elementos, {total} bytes", history.items.len());
    }

    #[test]
    fn images_come_back_as_they_were() {
        let rgba: Vec<u8> = (0..300 * 400 * 4).map(|i| if i % 4 == 3 { 255 } else { (i * 7 % 251) as u8 }).collect();
        let Some(Content::Image(kept)) = Content::of(Taken::Pixels(IconImage { width: 300, height: 400, rgba: rgba.clone() })) else { panic!("no se guardó") };
        assert_eq!((kept.size, kept.thumb.height, kept.thumb.width), ([300, 400], 176, 132));
        assert!(pixels(&kept).is_some_and(|back| back.rgba == rgba && back.width == 300));
        // El mismo dibujo dos veces es uno.
        let mut history = on();
        for _ in 0..2 {
            history.push(Content::of(Taken::Pixels(IconImage { width: 300, height: 400, rgba: rgba.clone() })).unwrap_or_else(|| panic!()), 0);
        }
        assert_eq!(history.items.len(), 1);
    }

    #[test]
    fn only_counts_get_out() {
        let mut history = on();
        history.push(text("hunter2"), 1);
        history.private = 3;
        let json = history.to_json().to_string();
        assert!(!json.contains("hunter2"));
        assert_eq!(history.to_json(), serde_json::json!({ "on": true, "items": 1, "images": 0, "private": 3, "too_big": 0 }));
    }

    #[test]
    fn excerpts_are_short_and_dense() {
        assert_eq!(excerpt("\n\n    fn main() {\n\n\t\tprintln!();\n    }\n", 2), "fn main() {\nprintln!();");
        assert_eq!(excerpt(&"x".repeat(5000), 3).len(), 200);
    }
}
