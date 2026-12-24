//! Cuando LightDesktop se cae.

use eframe::egui_wgpu::RenderState;

/// Solo para pruebas: con esta variable puesta al arrancar, provoca la caída que se escriba en el
/// fichero que diga (`gpu`, `panic` o `native`). Sin ella no hay ni hilo.
const REHEARSAL: &str = "LIGHTDESKTOP_CRASH_FILE";

pub fn rehearse(render: Option<&RenderState>) {
    let Some(path) = std::env::var_os(REHEARSAL) else { return };
    let device = render.map(|render| render.device.clone());
    if let Some(render) = render {
        eprintln!("ensayo: {:?}", render.adapter.get_info());
    }
    let _ = std::thread::Builder::new().name("ld-rehearse".into()).spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let what = std::fs::read_to_string(&path).unwrap_or_default();
        if what.trim().is_empty() || std::fs::remove_file(&path).is_err() {
            continue;
        }
        match what.trim() {
            "gpu" => {
                let done = device.as_ref().is_some_and(crate::platform::remove_graphics);
                eprintln!("ensayo: gráfica retirada: {done}");
            }
            "panic" => panic!("ensayo"),
            "native" => unsafe { std::ptr::null_mut::<u32>().write_volatile(1) },
            _ => {}
        }
    });
}
