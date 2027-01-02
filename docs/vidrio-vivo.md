# Vidrio vivo

En **Ajustes → Apariencia** activa *Vidrio vivo*. El dock aparece abajo y la zona de actividad, en el centro superior de la pantalla principal. Desmarca la opción para recuperar la posición y altura anteriores. El dock conserva la reserva de espacio de la barra para que una ventana maximizada no lo tape.

En **Barra** puedes ajustar la opacidad del 72 al 98 % y elegir un tinte RGB independiente del acento. La transparencia usa la composición de Windows con una textura de grano reutilizable. No se capturan las ventanas de otras aplicaciones. En LowEnd y alto contraste se usa una superficie opaca. El reloj abre el panel rápido. El dock concentra las aplicaciones y deja las cifras de rendimiento en el escritorio y en Dispositivo.

## Actividad y voz

La cápsula muestra avisos, tareas y reproducción. Pulsa el texto para abrir Agentes. Los botones multimedia dependen del reproductor activo en Windows. La cápsula se oculta al abrir el Director, al jugar y a pantalla completa en el monitor principal.

Los controles de voz se habilitan por separado en **Barra**. Aparecen si LightDesktop encuentra una ventana del cliente de Discord. No indican por sí mismos que haya una llamada. *Micrófono* alterna el silencio. *Colgar* requiere pulsar *Confirmar* en tres segundos. En cada acción se buscan botones accesibles visibles en español o inglés. Si Discord está minimizado, no expone los botones, cambia sus etiquetas o hay varios candidatos, la orden puede fallar. No se usan credenciales ni combinaciones globales.

## Una composición para un agente

En **Escritorio** activa *Órbitas de agentes* para superponer la animación sobre cualquier fondo. También puedes pedirle a un cliente MCP que llame a `wallpaper_set` con estos argumentos.

```json
{"style":"aurora","accent":"violet","orbits":true,"seed":17,"rings":6}
```

La semilla acepta enteros de 0 a 4294967295 y se admiten de 2 a 10 órbitas. Los ajustes de composición se conservan entre sesiones. Para actualizar el arco interior llama a `widget_set` con el mismo identificador y un avance entre 0 y 1.

```json
{"id":"build","title":"Compilando","kind":"progress","progress":0.65,"ttl_seconds":120}
```

El arco sigue el indicador de progreso más reciente. En su ausencia usa la fracción de tareas terminadas. El ámbar indica una petición de atención. Para quitar la capa, llama a `wallpaper_set` con `{"orbits":false}`. La capa se dibuja con formas generadas localmente y comparte el reloj y las pausas del escritorio.
