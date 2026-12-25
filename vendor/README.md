# Copias con cambios

## eframe 0.38.1

Copia de [eframe](https://github.com/emilk/egui/tree/main/crates/eframe) (MIT o Apache 2.0; aquí, bajo MIT) sin la parte web y con cinco cambios, marcados con «LightDesktop»: en `run_ui_and_paint`, `on_window_event`, `initialize_window` (con `BORN_AT`, de `src/lib.rs`) e `init_run_state` (con `one_backend_each`) de `src/native/wgpu_integration.rs` y en `prepare_raw_input` de `src/native/epi_integration.rs`.

Cuando una ventana pide dibujarse y pasa un cuarto de segundo sin poder, eframe hace una pasada sin interfaz. En las ventanas que no son la principal (aquí, casi todas) esa pasada recoge los clics y las teclas pendientes y los descarta. Los de la principal sí se guardan, pero se los llevaba la primera ventana que se dibujara después, que casi nunca era ella. En un equipo lento se perdían pulsaciones.

El tercero es de winit: si el ratón sale de una ventana y vuelve por el mismo punto exacto, avisa de que ha entrado pero no de dónde está, y el clic siguiente se perdía. Con la entrada se repite el último punto conocido; si es otro, winit lo dice a continuación.

El cuarto también: una ventana nueva se enseña antes de recibir su tamaño y su sitio, y esos los calcula con la escala del monitor en que ha nacido. Con varios monitores de distinta escala salía un momento donde no era, hasta su primer dibujo. Las que apuntan su sitio en `BORN_AT` nacen ocultas y se enseñan ya colocadas.

El quinto es de memoria: wgpu prepara a la vez Vulkan, DirectX 12 y OpenGL, dibuja con uno y los otros se quedan cargados, cada uno con su controlador. Aquí se prueban de uno en uno, primero DirectX 12, que en Windows gasta menos, y solo con una tarjeta de verdad (la de `DRAW_WITH`, de `src/lib.rs`, si está: la que lleva la pantalla); si ninguno sirve, todos a la vez, como antes. Con `WGPU_BACKEND` manda lo que diga la variable.

Los dos ficheros de la rama principal de egui siguen igual a 23 de diciembre de 2026. Cuando lo arreglen, se borra esta carpeta y el `[patch.crates-io]` de `Cargo.toml`.
