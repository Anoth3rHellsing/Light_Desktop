# Dynamic Glass

Activa **Ajustes → Apariencia → Dynamic Glass**. Si ya usabas Vidrio vivo, se conserva tu elección. Desactivar el dock recupera la barra anterior con su alto y su posición.

El dock reserva 82 puntos de alto y deja aire por encima y por debajo. El color se calcula al cargar cada icono. La luz se mezcla con el tinte que elijas y se extiende a los vecinos al mover el puntero. El dibujo de los iconos crece sin mover las zonas de clic. La textura del vidrio se genera una vez y la transparencia la compone Windows. No se hacen capturas de otras aplicaciones.

En **Ajustes → Barra** elige el tinte y la opacidad del 72 al 98 %. El reloj abre el panel rápido. LowEnd conserva la cápsula visible y el dock compacto de 64 puntos. LowEnd y alto contraste usan un acabado opaco.

## Isla de actividad

Acerca el ratón a la pestaña negra del borde superior de la pantalla principal. Se despliega al entrar y se recoge al salir. Solo su silueta ocupa espacio de clic. Pulsa la actividad para abrir Agentes o el icono de controles para abrir el panel rápido. La isla se oculta al abrir el Director, al jugar y a pantalla completa en ese monitor.

En **Barra** puedes apagar la isla, colocarla a la izquierda, en el centro o a la derecha, y elegir qué controles aparecen.

- **Reproductor** muestra la carátula, el título, el progreso y los botones que ofrezca la sesión multimedia de Windows.
- **Discord** es experimental y viene apagado. La burbuja indica que se detectó el cliente de escritorio. Para alternar el silencio pulsa *Micrófono*. Para desconectar pulsa *Colgar* y luego *Confirmar* en tres segundos. Se buscan botones accesibles visibles en español o inglés. Si están ocultos, faltan o hay varios candidatos, la acción puede fallar. No se usan credenciales ni atajos globales.

## Astra

Elige **Ajustes → Apariencia → Astra** para ver una nebulosa con eclipse, polvo estelar y órbitas. Al seleccionar otro fondo, Astra desaparece. Si ya tenías activadas las órbitas de agentes, se elige Astra al migrar tus ajustes. LowEnd conserva una escena estática simplificada.

En **Escritorio** puedes variar las órbitas. Un agente conectado puede llamar a `wallpaper_set` con una semilla de 0 a 4294967295 y de 2 a 10 órbitas.

```json
{"style":"astra","accent":"violet","seed":17,"rings":6}
```

Para actualizar el arco interior llama a `widget_set` con el mismo identificador y un avance entre 0 y 1.

```json
{"id":"build","title":"Compilando","kind":"progress","progress":0.65,"ttl_seconds":120}
```

Sin un indicador reciente, el arco sigue la fracción de tareas terminadas. El ámbar indica una petición de atención. Para cambiar, por ejemplo, a Ondas, envía `{"style":"waves"}`. Se mantiene la compatibilidad con la opción anterior `orbits`.

## Aurora

En **Ajustes → Apariencia → Aurora** puedes activar o desactivar *Aurora al ritmo de la música*. Los cambios rápidos de intensidad encienden destellos de colores. El nivel sostenido ilumina el cielo.

Durante la reproducción multimedia se muestrea el indicador de nivel de la salida predeterminada de Windows. Otros sonidos simultáneos también pueden influir. No se graba audio ni se usa el micrófono. Si el fondo está detenido, no se solicita la medición. La luz comparte la cadencia del fondo y se desactiva con LowEnd, dibujo por software, alto contraste o movimiento deshabilitado.
