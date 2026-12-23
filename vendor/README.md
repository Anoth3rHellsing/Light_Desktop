# Copias con cambios

## eframe 0.38.1

Copia de [eframe](https://github.com/emilk/egui/tree/main/crates/eframe) (MIT o Apache 2.0; aquí, bajo MIT) sin la parte web y con un solo cambio, en `run_ui_and_paint` de `src/native/wgpu_integration.rs`, marcado con «LightDesktop».

Cuando una ventana pide dibujarse y pasa un cuarto de segundo sin poder, eframe hace una pasada sin interfaz. En las ventanas que no son la principal (aquí, casi todas) esa pasada recoge los clics y las teclas pendientes y los descarta. En un equipo lento se perdían pulsaciones.

`src/native/wgpu_integration.rs` de la rama principal de egui sigue igual a 23 de diciembre de 2026. Cuando lo arreglen, se borra esta carpeta y el `[patch.crates-io]` de `Cargo.toml`.
