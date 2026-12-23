# LightDesktop

Un escritorio distinto para Windows 10 y 11, escrito en Rust: una barra propia en lugar de la barra de tareas, un fondo dinámico con widgets, los iconos del Escritorio ordenados por tipo y un lanzador a pantalla completa —el **Director**— que clasifica todo lo que tienes instalado en Trabajo, Productividad, IA, Desarrollo, Juegos, Creatividad, Internet y Sistema.

Lleva dentro un servidor **MCP** local: Claude Code y cualquier otra aplicación pueden publicar en el escritorio sus tareas, su progreso y sus avisos.

![Escritorio con la barra, los iconos agrupados y los widgets](docs/escritorio.jpg)

> Las capturas de este README salen de la vista previa de desarrollo con datos de ejemplo (`--demo`). Las de Windows real las genera la CI en cada commit: están en la rama [`ci-results`](../../tree/ci-results).

## Qué hace

| | |
|---|---|
| **Barra** | Sustituye a la barra de tareas: botón del Director, apps fijadas, ventanas abiertas (clic para traer al frente o minimizar, clic central para cerrar, clic derecho para sus tareas y recientes), estado de los agentes, CPU, GPU, RAM, batería y reloj. Con un juego o un vídeo a pantalla completa se esconde y vuelve al llevar el ratón al borde (o, si lo prefieres, se queda siempre encima). La barra de Windows se oculta mientras LightDesktop está abierto y vuelve al salir. Opcionalmente (experimental), también los iconos de la bandeja del sistema. |
| **Fondo dinámico** | Aurora, Constelación, Mareas, Retícula, Relieve, Solsticio (un reloj de sol que da la hora), Planetario (un cuerpo por categoría: crece lo que más usas hoy), Ciudad (más ventanas encendidas cuanta más carga, y un faro ámbar si un agente te necesita), Pliegue, Estático o una imagen tuya. Se eligen por miniatura en Ajustes. Puede reaccionar a la carga del equipo y a la actividad de los agentes. Se pausa solo cuando una ventana maximizada lo tapa o cuando tiras de batería. |
| **Iconos ordenados** | Lo que hay en tu carpeta Escritorio, agrupado por tipo: Accesos, Carpetas, Documentos, Imágenes, Código, Comprimidos… Agruparlos no mueve ni renombra ningún archivo. Se manejan como en Windows: recuadro, Ctrl y Mayús para elegir, F2 para cambiar el nombre, Supr a la Papelera, `Ctrl+Z`, copiar y pegar con el Explorador, y arrastrar hacia otros programas o desde ellos. El clic derecho abre el menú de Windows, con lo que añaden tus programas. La Papelera y Este equipo se ponen o se quitan en Ajustes. |
| **Widgets** | Reloj, agentes, sistema, salud, espacio en disco y uso de hoy. Más los que publique cualquier programa por MCP o por HTTP. |
| **Lo que suena** | Si algo se está reproduciendo (Spotify, el navegador, cualquier reproductor que use los controles multimedia de Windows), aparece en el escritorio con su carátula y sus botones, en el panel rápido y, si queda sitio, en la barra. El panel también ajusta el volumen de cada aplicación. Qué suena no se guarda ni sale por la API: solo si hay algo sonando o no. |
| **Director** | Lanzador a pantalla completa con seis pestañas: Director, Biblioteca, Agentes, Dispositivo, Optimizar y Ajustes. `Ctrl+Alt+Espacio` lo abre desde cualquier sitio. |
| **Catálogo de apps** | Lee las aplicaciones instaladas en el primer arranque y vuelve a mirar cada 3 minutos: menú Inicio, apps de la Store, Steam y Epic Games. Las clasifica solo y tú (o un agente) puedes corregirlo con clic derecho › *Mover a…* Ese mismo menú trae lo que la app ofrece en la barra de Windows: sus tareas, lo anclado y lo último que abrió. |
| **Avisos** | Los de LightDesktop, los agentes y los programas salen junto a la barra, por encima de lo que tengas abierto y sin quitarte el teclado. Con el ratón encima no se van; a pantalla completa esperan a que acabes. |
| **3D** | Cada categoría del Director es un sólido de cristal con su propia forma, y las fichas de las apps se inclinan hacia el ratón. Son unas decenas de triángulos por sólido, sin sombreadores: alrededor de 0,1 ms de CPU por fotograma en la prueba automática, y nada con el Director cerrado. Se paran solos si Windows tiene las animaciones apagadas o si el equipo no llega, y se apagan en Ajustes › Apariencia. |
| **Estilos** | Tres aspectos para toda la interfaz, además del color de acento: *Lumen* (el original), *Cristal* (vidrio translúcido con brillo, al estilo Aero) y *Grafito* (gris neutro, opaco, esquinas rectas). |
| **Modo juego** | Cuando hay abierto un juego de tu categoría Juegos, la medición del equipo baja de ritmo o se pausa, y el fondo animado y el repaso de aplicaciones se detienen. |
| **LowEnd** | Un interruptor para equipos muy modestos: fondo quieto, nada animado y casi nada de medición. Ver [LowEnd](#lowend). |
| **Salud y uso** | Nota de 0 a 100 a partir del estado de salud que Windows da de los discos, espacio libre, memoria, desgaste de la batería y reinicios pendientes. Tiempo de pantalla por aplicación, hoy y los últimos días. Todo se queda en tu equipo. |

![El Director: categorías, apps sugeridas y lo que está pasando ahora](docs/director.jpg)

**El Director, con el teclado y para cualquiera.** Ábrelo y escribe: busca aplicaciones, archivos y ajustes aunque haya erratas, y resuelve cuentas («15% de 80») y conversiones; Intro abre o copia el resultado. Las flechas se mueven por lo que se ve y Escape vuelve un paso. Respeta el tamaño de texto y los temas de contraste de Windows, y da nombre y papel a sus controles para los lectores de pantalla.

![Biblioteca: todas las apps por categoría, con su ficha](docs/biblioteca.jpg)

## Instalar

1. Descarga `LightDesktop.exe` de [Releases](../../releases) (las versiones son las `v*`; la prerelease `ci-latest` es siempre la última compilación de `main`, para probar lo más reciente).
2. Ábrelo. La primera vez lee tus aplicaciones y te pregunta dos cosas: si sustituye la barra de tareas y si se instala en tu perfil para arrancar con Windows.

Es un único ejecutable, sin instalador ni permisos de administrador. «Instalar» significa copiarse a `%LOCALAPPDATA%\Programs\LightDesktop`, crear un acceso en el menú Inicio y añadirse al inicio de sesión. Los ajustes viven en `%APPDATA%\LightDesktop`.

Windows SmartScreen avisará al abrirlo porque el ejecutable no está firmado: *Más información › Ejecutar de todas formas*.

### Si algo va mal

LightDesktop oculta la barra de tareas de Windows y la devuelve al cerrarse, también si termina por un error interno. Si lo matas desde el Administrador de tareas no le da tiempo; en ese caso, o en cualquier otro en que te quedes sin barra:

```
LightDesktop.exe --restore
```

Para salir: Director › Ajustes › *Mantén pulsado para salir*.

Los ajustes se guardan en `config.json`, en la carpeta de datos (`%APPDATA%\LightDesktop`). `config.bak.json` es la última configuración buena: se usa sola si la otra se estropea.

### Opciones de línea de comandos

```
LightDesktop.exe                 Inicia LightDesktop
  --demo                         Datos de ejemplo (agentes y widgets ficticios)
  --open <pestaña>               Arranca con el Director abierto (director, biblioteca, agentes, dispositivo, ajustes)
  --no-shell                     No toca la barra de Windows ni reserva espacio en pantalla
  --restore                      Devuelve la barra de tareas de Windows
  --install / --uninstall        Instala o desinstala en tu perfil (y deja de ser el shell)
  --shell                        Arranca como shell de Windows si Explorer no está en marcha (experimental)
  --shell-try                    Lo prueba como shell sin dejar nada cambiado
  --shell-install / --shell-uninstall   Apunta o quita LightDesktop como shell de este usuario
  --startup-list                 Enseña los programas de inicio y cuáles lanzaría, sin lanzar nada
  --startup-on / --startup-off <nombre>   Enciende o apaga un programa de inicio
  --scan                         Lista en JSON las apps detectadas y su categoría
  --selftest                     Comprueba la integración con el equipo (JSON)
  --bench                        Mide cuánto cuesta la medición en segundo plano en este equipo (JSON)
  --update-check                 Mira si hay una versión más nueva publicada, sin instalarla (JSON)
  --update-install               Descarga e instala la última versión si es más nueva (JSON)
  --update-token                 Guarda el token de GitHub que le llegue por la entrada estándar (vacío: lo borra)
  --jump-list <aplicación>       Lo que esa app ofrece en su menú: tareas, anclados y recientes (JSON)
  --search <texto>               Lo que encuentra el buscador además de las aplicaciones (JSON)
  --toolkit                      Abre Another's Toolbox (pide permiso de administrador)
  --toolkit-status               Dice si está instalado y si es la versión que lleva el programa (JSON)
  --toolkit-remove               Quita su copia de Program Files (administrador); no toca su historial para deshacer
  mcp                            Puente MCP por stdio hacia la instancia abierta
  hook                           Reenvía un evento de hook de Claude Code
```

## Optimizar

![Pestaña Optimizar: qué se puede limpiar y ajustar, antes de tocar nada](docs/optimizar.jpg)

La pestaña **Optimizar** del Director limpia, ajusta y deshace sin salir de LightDesktop: basura que se puede quitar, ajustes de Windows, privacidad, programas de inicio y aplicaciones de fábrica. Usa las mismas funciones que Another's Toolbox, que va dentro.

- **Lo que frena este equipo** sale lo primero, al momento y por orden: la pantalla por debajo de sus hercios, la memoria por debajo de su velocidad, Windows en un disco duro, el plan de energía en Economizador, poco sitio, demasiado al arrancar… Son cosas que se notan más que cualquier ajuste. LightDesktop las explica y abre el sitio; no las cambia.
- **Solo recomienda lo que sirve para algo.** Los ajustes de Windows van agrupados por para qué son (rendimiento, espacio, menos ruido o gusto). Los de gusto no se marcan solos ni bajan la nota, y tampoco Game Bar, que es con lo que se graban partidas.
- **El arranque dice lo que cuesta:** cuánta memoria usa ahora mismo cada programa que arranca solo, de más a menos.
- **Si ha servido, se ve medido.** A los cuatro minutos de cada inicio de sesión LightDesktop apunta la memoria en uso y los procesos. Con tres arranques medidos antes de aplicar cambios y tres después, los compara; si no ha cambiado nada, también lo dice.
- **Mirar no cambia nada y no pide permiso.** Cada ajuste dice si ya está hecho, a medias o pendiente en tu equipo, y cada limpieza, cuánto ocupa.
- **Aplicar pide permiso una vez por tanda.** Antes ves la lista entera de lo que se va a hacer y puedes crear un punto de restauración. Un proceso aparte hace esos cambios y se cierra: LightDesktop nunca se queda como administrador.
- **Lo que pide solo puede salir del catálogo.** El proceso con permisos comprueba cada identificador, que se ejecuta desde `Program Files` y que el permiso lo ha dado tu misma cuenta.
- **Historial** agrupa lo que se cambió por ajuste y permite deshacerlo. Los archivos que se limpian no se recuperan.
- Los ajustes que pueden romper algo (servicios de Xbox, aplicaciones en segundo plano…) llevan el aviso a la vista y nunca se marcan solos.

`LightDesktop.exe --optimize-read` da la misma lectura en JSON.

## Mantenimiento: Another's Toolbox

LightDesktop lleva dentro [Another's Toolbox](https://github.com/Anoth3rHellsing/EmiToolkit) (Emi Toolkit) 0.4.0: limpieza de disco, optimización de Windows 11, telemetría, programas de inicio, informe de salud y un historial para deshacer. Se abre desde Director › Dispositivo › *Mantenimiento*, buscándolo en la Biblioteca o con `LightDesktop.exe --toolkit`.

- **LightDesktop sigue sin ser administrador.** Al abrirlo, Windows pide permiso solo para el Toolkit, que corre en su propio proceso y con su propia ventana.
- **Su copia vive en `Program Files\LightDesktop\Toolkit`**, donde solo escriben los administradores. Si alguien la cambia, o si LightDesktop se actualiza con otra versión, se rehace al abrirlo.
- Si ya usas el Toolkit por tu cuenta, no se toca tu carpeta. El historial para deshacer (`ProgramData\EmiToolkit`) es el mismo para los dos.

## Agentes y MCP

![Pestaña Agentes: sesiones de Claude Code, widgets externos y cómo conectarse](docs/agentes.jpg)

LightDesktop escucha solo en `127.0.0.1` (puerto 47821 por defecto). La pestaña **Agentes** del Director tiene estos mismos fragmentos con tu puerto y tu ruta, listos para copiar.

### Claude Code: tareas en vivo (hooks)

Con esto en `~/.claude/settings.json` (en Windows, `%USERPROFILE%\.claude\settings.json`), cada sesión de Claude Code aparece en el escritorio con su proyecto, lo que está haciendo y su lista de tareas, sin que el modelo tenga que hacer nada:

```json
{
  "hooks": {
    "SessionStart":     [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "UserPromptSubmit": [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "PreToolUse":       [{ "matcher": "*", "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "PostToolUse":      [{ "matcher": "*", "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "TaskCreated":      [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "TaskCompleted":    [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "Notification":     [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "Stop":             [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }],
    "SessionEnd":       [{ "hooks": [{ "type": "command", "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe", "args": ["hook"] }] }]
  }
}
```

El hook solo observa: lee el evento, lo reenvía a LightDesktop y termina con código 0 sin escribir nada, así que no aprueba ni bloquea ninguna herramienta. Si LightDesktop está cerrado, no hace nada. El texto de tus prompts solo se muestra si lo dejas activado en Ajustes › MCP.

El ejecutable va en `command` y `hook` en `args`: así Claude Code lo lanza directamente, sin Git Bash ni PowerShell de por medio, y no aparece ninguna ventana de comandos en cada acción. Tampoco hacen falta comillas si la ruta tiene espacios.

**Si ves ventanas de comandos que se abren y se cierran** cada vez que Claude Code hace algo, tienes el fragmento antiguo (`"command": "…LightDesktop.exe hook"`, todo junto): sustitúyelo por este. La pestaña Agentes avisa cuando lo detecta. La forma con `args` necesita un Claude Code reciente.

### Claude Code: herramientas MCP

```
claude mcp add --transport http --scope user lightdesktop http://127.0.0.1:47821/mcp
```

Con esto Claude puede usar:

| Herramienta | Para qué |
|---|---|
| `widget_set` | Crear o actualizar un widget: lista de tareas, progreso, métrica o texto |
| `widget_remove`, `widget_list` | Quitar un widget; ver lo que hay publicado |
| `notify` | Un aviso breve en el escritorio |
| `system_status` | CPU, memoria, discos, batería, salud y uso de hoy |
| `apps_list`, `app_set_category` | Consultar el catálogo y recolocar apps mal clasificadas |
| `app_launch` | Abrir una app. Desactivado salvo que lo permitas en Ajustes › MCP |
| `wallpaper_set` | Cambiar el fondo o el color de acento |

### Claude Desktop y otros clientes MCP

Para clientes que solo aceptan servidores por línea de comandos, el propio ejecutable hace de puente stdio:

```json
{
  "mcpServers": {
    "lightdesktop": {
      "command": "C:/Users/TU_USUARIO/AppData/Local/Programs/LightDesktop/LightDesktop.exe",
      "args": ["mcp"]
    }
  }
}
```

En Claude Code, lo mismo sería `claude mcp add --transport stdio --scope user lightdesktop -- "C:/ruta/LightDesktop.exe" mcp`.

### Cualquier otra aplicación

Sin MCP, basta una petición HTTP local. En PowerShell:

```powershell
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:47821/api/widget -ContentType 'application/json' -Body '{"id":"backup","title":"Copia de seguridad","progress":0.4}'
```

| Ruta | |
|---|---|
| `POST /api/widget` | Crea o actualiza un widget (mismos campos que `widget_set`) |
| `POST /api/notify` | Muestra un aviso: `{"title": "...", "message": "..."}` |
| `POST /api/hook` | Recibe un evento de hook de Claude Code |
| `POST /api/open` | Abre el Director; opcional `{"tab": "library"}`, o `"windows"` para el selector de ventanas |
| `POST /api/close` | Cierra el Director |
| `POST /api/update` | Actualizaciones: `{"action": "check"}`, `"install"` o `"restart"` (reinicia para usar la versión ya instalada) |
| `GET /api/state` | Widgets, sesiones, estado del sistema, actualizaciones e iconos de la bandeja propia en JSON |
| `POST /mcp` | MCP por HTTP (JSON-RPC) |

Seguridad: el servidor no acepta conexiones de fuera del equipo ni de otras cuentas de Windows abiertas en él, solo atiende a quien lo llama `127.0.0.1`, `localhost` o `[::1]` (cabecera `Host`), rechaza las peticiones que lleguen desde una página web de fuera (cabecera `Origin`), limita el tamaño y la duración de cada petición, y admite un token opcional (Ajustes › MCP) que entonces hay que enviar como `Authorization: Bearer …`.

**Sobre «Claude Duet» y otros asistentes:** LightDesktop no depende de ningún producto concreto. Todo lo que hable MCP (HTTP o stdio) o pueda hacer un `POST` local puede publicar widgets. La integración que está hecha a medida y probada con eventos reales es la de Claude Code mediante hooks.

## Dispositivo

![Pestaña Dispositivo: salud, rendimiento, espacio y uso](docs/dispositivo.jpg)

La GPU sale de los contadores de rendimiento de Windows («GPU Engine» y «GPU Adapter Memory»), los mismos que alimentan el Administrador de tareas: funciona con cualquier fabricante y no necesita permisos de administrador. Se muestra la tarjeta que más trabaja en cada momento, con su memoria de vídeo dedicada. En equipos sin controlador WDDM 2.x (máquinas virtuales, escritorio remoto básico) esos contadores no existen y la métrica simplemente no aparece. Se puede apagar en *Ajustes › Rendimiento*.

## Estilos

*Ajustes › Apariencia › Estilo.* El cambio es inmediato y se combina con cualquier color de acento y cualquier fondo.

| | |
|---|---|
| **Lumen** | El original: azul noche, plano, paneles translúcidos discretos. |
| **Cristal** | Paneles de vidrio azulado que dejan ver el fondo, con banda de brillo, canto de luz y sombra suave. La barra es una lámina de vidrio sobre el fondo dinámico. |
| **Grafito** | Gris neutro, paneles opacos y esquinas rectas. El más sobrio. |

![Estilo Cristal](docs/estilo-cristal.jpg)

![Estilo Cristal en el Director](docs/estilo-cristal-director.jpg)

![Estilo Grafito](docs/estilo-grafito.jpg)

El vidrio de Cristal está dibujado, no es transparencia real de la ventana: la barra pinta el trozo de fondo dinámico que le corresponde y le pone el vidrio encima. Así se ve igual en cualquier tarjeta gráfica y no depende de los efectos de Windows. La consecuencia es que, si desactivas la capa de escritorio de LightDesktop y usas el fondo de Windows, la barra sigue mostrando el fondo de LightDesktop.

## La barra y la pantalla completa

Con el ratón quieto sobre el botón de una ventana sale su miniatura en vivo (la compone Windows: LightDesktop no copia la imagen): un clic en ella trae la ventana y la aspa la cierra. Los botones de una misma aplicación van juntos y, cuando no caben con su título, se funden en uno que dice cuántas ventanas tiene y las enseña todas (en Ajustes › Barra se elige si siempre, nunca o solo entonces). Si ni así caben, un botón «+N» enseña el resto.

**Cada botón es su aplicación.** Las webs instaladas van aparte del navegador, las de la Tienda llevan su nombre y su icono, y los programas de Java, Python, PowerShell o las consolas de Windows no se mezclan entre sí.

Los botones se cambian de sitio arrastrándolos. Y al arrastrar un archivo, pararse medio segundo sobre un botón (o sobre una de las miniaturas) trae esa ventana al frente para soltarlo dentro.

En el uso normal la barra está siempre fija y encima de todo: reserva su franja, las ventanas maximizadas llegan hasta ella y nada la tapa. Además, Windows avisa a LightDesktop en cuanto algo cambia el orden de las ventanas: si la barra pierde la condición de «siempre encima», o Explorer se reinicia y olvida su hueco, lo recupera.

Lo que cambia es qué hace cuando la aplicación activa ocupa **toda la pantalla** (un juego en ventana sin bordes, un vídeo, una presentación). Se elige en *Ajustes › Barra › Con una aplicación a pantalla completa*:

| Opción | Qué hace |
| --- | --- |
| **Aparece con el ratón** (por defecto) | La barra se esconde detrás de la aplicación y no le quita ni un píxel. Al llevar el ratón al borde de la pantalla donde está la barra (arriba o abajo, según la tengas), sale por encima de la aplicación; se vuelve a esconder algo más de medio segundo después de que el ratón la deje. |
| **Siempre encima** | No se esconde nunca: tapa esa franja de la aplicación, y si otra ventana «siempre encima» se le pone delante, vuelve arriba. |
| **Se aparta** | Se queda detrás hasta que la aplicación deja la pantalla completa. |

Detalles de «Aparece con el ratón»:

- *Espera* (250 ms por defecto, ajustable de 0 a 1 s): el tiempo que el ratón tiene que quedarse en el borde. Evita que la barra salte al rozarlo de pasada; súbelo si te aparece sin querer.
- No aparece si el cursor está **oculto** (el juego lo ha capturado para mover la cámara, o el reproductor lo esconde) ni mientras tienes un botón del ratón apretado.
- Mientras está a la vista funciona entera (ventanas, Director, bandeja) y no le quita el foco al juego.
- `Ctrl+Alt+Espacio` sigue abriendo el Director desde cualquier sitio, con la barra escondida o no.
- Coste: solo mientras hay una barra escondida se consulta la posición del ratón, hasta 20 veces por segundo mientras se mueve y unas 7 si está quieto (una llamada al sistema cada vez; `--bench` la mide como `bar_reveal_check` y ya va sumada en las cifras del modo juego).

Lo que no puede hacer nadie desde fuera: dibujar sobre un juego en **pantalla completa exclusiva** (el modo en que el juego toma el control directo de la pantalla). Ahí no se ve ninguna otra ventana; si quieres poder sacar la barra mientras juegas, pon el juego en «ventana sin bordes». Tampoco se impone a las superposiciones transparentes (las de Steam, Discord o los controladores gráficos), que no tapan nada, ni al menú Inicio y demás superficies del propio Windows.

### Clic derecho en la barra

En una ventana, un grupo o una aplicación fijada salen sus tareas y archivos recientes, y debajo abrir otra ventana, fijarla o quitarla, minimizar y cerrar. En un hueco: mostrar el escritorio, Administrador de tareas y ajustes de la barra. Se maneja también con flechas, Intro y Escape. Mayús+clic en un botón abre otra ventana de esa aplicación.

## Teclado

*Ajustes › Teclado* enseña cada atajo, si está libre y un interruptor para apagarlo.

Con Explorer debajo, `Win+1…9`, `Win+Espacio`, `Win+V` y `Win+Mayús+S` siguen siendo de Windows. Si quieres, la tecla Windows sola abre el Director en vez del menú Inicio, y la barra enseña el idioma del teclado: las dos opciones vienen apagadas. No hay gancho de teclado: LightDesktop solo mira si tocas otra tecla mientras tienes Windows pulsada, y no guarda cuál.

**Historial del portapapeles** (como shell, con `Win+V`): viene apagado. Vive solo en memoria y se borra al cerrar; guarda como mucho 25 elementos y respeta lo que los gestores de contraseñas marcan como privado. Por la API y el MCP solo se ve cuántos elementos hay, nunca su contenido.

## Rendimiento y modo juego

**Lo que cuesta medir.** La medición vive en hilos de fondo que duermen casi todo el tiempo: una vez por segundo se leen CPU, memoria y red; la GPU cada 2 s, la temperatura cada 10 s, los discos cada 20 s, y la lista de procesos solo mientras tienes abierta la pestaña Dispositivo. Las ventanas no se sondean: Windows avisa cuando cambian, y hay un repaso de respaldo cada 4 s. `LightDesktop.exe --bench` cronometra cada una de esas lecturas en tu equipo y calcula lo que suman por segundo; la CI lo ejecuta en Windows real y guarda el resultado en `bench.json`.

En la máquina de la CI (Windows Server virtual, 2 núcleos), en dos ejecuciones, salió esto:

| Ritmo | Trabajo de fondo por segundo | De un núcleo |
|---|---|---|
| Normal | 3,2 – 7,5 ms | 0,3 – 0,8 % |
| Normal, con la pestaña Dispositivo abierta | 4,5 – 9,8 ms | 0,5 – 1 % |
| Juego abierto, *medir despacio* (10 s) | 0,3 – 0,6 ms | 0,03 – 0,06 % |
| Juego abierto, *no medir* | 0,03 – 0,07 ms | menos de 0,01 % |

Lo que más pesa a ritmo normal no es leer la CPU ni la GPU (0,5 – 1,5 ms y menos de 0,1 ms por lectura), sino la red (1,5 – 3 ms por lectura) y el repaso del catálogo de aplicaciones (140 – 370 ms cada 3 minutos). Son tiempos de reloj, así que el coste real de CPU es igual o menor.

**Lo que cuesta dibujar** es otra partida, y la mayor: el fondo animado (a 30 fps por defecto). Ya se detenía cuando una ventana maximizada lo tapaba o al tirar de batería. En la misma máquina de la CI, que no tiene tarjeta gráfica y dibuja por software (el peor caso posible), el proceso entero gastó 17 s de CPU en 10 s con el fondo animándose y 1,7 s con un juego delante: diez veces menos. En un PC con GPU el dibujo lo hace la tarjeta y esas cifras absolutas no valen; lo que sí vale es la proporción y la conclusión: si quieres ahorrar, baja los fps del fondo o usa uno estático antes que tocar la medición.

**Frente a Explorer.** Medido con `.github/scripts/comparativa.ps1` en la máquina de la CI (Windows Server 2025, 2 hilos, sin tarjeta gráfica), tres rondas, valor central:

| Con el escritorio a la vista | Solo Windows | LightDesktop encima | LightDesktop en su lugar |
|---|---|---|---|
| Memoria propia del escritorio | 87 MB | 120 MB | 40 MB |
| Memoria reservada | 115 MB | 405 MB | 300 MB |
| Procesos | 4 | 5 | 3 |
| CPU, dibujando por software | 0,1 % | 36 % | 38 % |
| CPU, con una ventana maximizada delante | 0 % | 8 % | 8 % |
| Sale en pantalla en | 0,25 s | 0,7 s (además de Explorer) | 0,9 s |

La CPU de esa tabla es casi toda dibujo sin tarjeta gráfica: la medición de fondo gasta un 0,2 %. Falta medirlo en un PC con GPU. Sin tarjeta gráfica el fondo se queda quieto a propósito. Para repetirla: `gh workflow run ci.yml -f solo=comparativa`.

**Modo juego** (*Ajustes › Rendimiento › Con un juego abierto*):

- *Medir igual*: no cambia nada.
- *Medir despacio* (por defecto): una medida cada 10 s (ajustable de 2 a 120 s). Temperatura y discos se espacian seis veces más.
- *No medir*: la medición se detiene hasta que cierres el juego; la barra muestra un guion en lugar de cifras viejas. La batería se sigue leyendo una vez por minuto.

Mientras el juego es la ventana activa, además: el fondo animado se queda quieto, la barra solo se redibuja con un aviso o al cambiar el minuto, y no se repasan el catálogo de aplicaciones ni los iconos del escritorio. La barra avisa con una etiqueta «JUEGO» de que las cifras ya no van en tiempo real.

**Qué cuenta como juego:** todo lo que esté en la categoría Juegos de la Biblioteca —lo que LightDesktop clasifica solo (Steam, Epic, juegos de la Store, accesos directos reconocidos) y lo que tú muevas ahí con clic derecho › *Mover a…*—, menos los lanzadores de las tiendas (tener Steam abierto no es estar jugando). Se reconoce por el ejecutable que está en marcha: el del acceso directo, cualquiera dentro de la carpeta de instalación del juego o el paquete de la Store. Si un juego no se detecta, muévelo a Juegos; si algo que no es un juego activa el modo, sácalo de esa categoría.

### LowEnd

*Ajustes › Rendimiento › LowEnd* (también se ofrece en la bienvenida). Para un equipo con poca memoria, sin tarjeta gráfica o que solo se usa para jugar:

- El fondo es un degradado quieto y nada se mueve: ni transiciones ni 3D. Cristal se ve como Lumen, sin transparencias.
- La GPU no se mide; CPU y memoria, cada 15 s. Los widgets Sistema y Salud no salen en el escritorio; siguen en Director › Dispositivo.
- Con algo a pantalla completa no se mide nada, la barra se aparta del todo y LightDesktop baja su prioridad y devuelve a Windows la memoria que no usa.

No cambia tus ajustes: al apagarlo vuelven como estaban. En la máquina de la CI (2 hilos, dibujando por software):

| CPU de LightDesktop | Normal | LowEnd |
|---|---|---|
| Escritorio a la vista | 8 – 9,5 % | 0,3 % |
| Una ventana delante | 1 – 1,2 % | 0,1 – 0,2 % |
| Un juego delante | 1 – 1,1 % | menos de 0,5 % |

No se ha probado en un equipo antiguo de verdad.

## Bandeja del sistema (experimental)

*Ajustes › Barra › Bandeja en la barra.* Requiere tener oculta la barra de Windows.

Los iconos de segundo plano (Discord, Steam, la nube, el antivirus…) pasan a dibujarse en la barra de LightDesktop, a la izquierda de los ajustes rápidos. Clic, doble clic, clic derecho y clic central llegan al programa como en la bandeja de Windows; al pasar el ratón se ve su texto. Si hay más de seis, una flecha despliega el resto.

Cómo funciona: cuando un programa llama a `Shell_NotifyIcon`, Windows entrega el mensaje a la ventana de clase `Shell_TrayWnd` que esté más arriba. LightDesktop crea una invisible, la mantiene por encima de la de Explorer y atiende ese protocolo. Es la misma técnica que usa [RetroBar](https://github.com/dremin/RetroBar) a través de [ManagedShell](https://github.com/cairoshell/ManagedShell), cuyo código sirvió de referencia del protocolo. Todo lo que llega se reenvía además a Explorer, que conserva su propia bandeja al día: al apagar la opción o cerrar LightDesktop no se pierde ningún icono.

Con ella llegan también el **progreso** (una descarga, una copia) y las **insignias** (mensajes sin leer) que los programas ponen en su botón de la barra de Windows. Sin ella, con Explorer debajo, no hay forma de verlos.

Lo que no hace:

- **Red, volumen y batería de Windows 11 no son iconos de bandeja** (son parte de la propia barra de Windows), así que no aparecen: siguen en los ajustes rápidos (`Win+A`).
- **Programas abiertos como administrador:** su icono se ve, pero Windows no deja que una aplicación normal les envíe los clics.
- **Iconos que ya existían al activar la opción:** se piden de nuevo con el aviso estándar `TaskbarCreated`. Los programas que no lo atienden no aparecen hasta que actualizan su icono o se reinician.
- No conviene usarla a la vez que otro shell que haga lo mismo (RetroBar, Cairo): competirían por los iconos.

## Modo shell (experimental)

LightDesktop puede arrancar **en lugar de Explorer**, como shell de Windows. Están la base y la red de seguridad (fase 0 del [plan](https://github.com/Anoth3rHellsing/Light_Desktop/issues/1)) y parte de la fase 1, lo que hacía Explorer sin que se notara. Sirve para probar, todavía no para el día a día.

**Probarlo sin dejar nada cambiado.** En *Ajustes › Modo shell*, «Mantener pulsado para probarlo ahora» cierra Explorer y pone LightDesktop en su sitio sin tocar el registro. Se vuelve con `Ctrl+Alt+Mayús+E`; si algo falla durante la prueba, vuelve Explorer solo.

**Para dejarlo puesto, mejor en otro usuario de Windows, no en el tuyo.** El cambio es por usuario y no pide administrador. Se hace desde el mismo sitio o con estas órdenes:

| Orden | Qué hace |
| --- | --- |
| `LightDesktop.exe --shell-install` | Copia el programa a tu perfil y lo apunta como shell de este usuario. Se aplica al iniciar sesión. |
| `LightDesktop.exe --shell-uninstall` | Lo deshace: el siguiente inicio de sesión vuelve a ser con Explorer (o con el shell que tuvieras antes). |
| `LightDesktop.exe --shell-try` | Lo prueba ahora, como el botón. Con LightDesktop cerrado. |
| `LightDesktop.exe --shell` | Arranca como shell. Si Explorer ya está en marcha no le quita el sitio: se comporta como siempre. |

El cambio es un valor del registro, `Shell`, en `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon`.

**Si algo va mal**, por orden:

1. `Ctrl+Alt+Mayús+E`: cierra LightDesktop y arranca Explorer. Funciona aunque la interfaz esté colgada.
2. *Ajustes › Salir › Mantén pulsado para volver a Explorer*.
3. Si LightDesktop se cae, vuelve a arrancar: lo relanza Windows (que vuelve a lanzar el shell apuntado cuando muere con un error) o, si no, un segundo proceso suyo (el guardián). Nunca quedan dos a la vez. Si **dos arranques seguidos no aguantan el primer minuto**, se abre Explorer y LightDesktop deja de ser el shell del usuario.
4. A mano: `Ctrl+Mayús+Esc` → *Ejecutar nueva tarea* → `explorer.exe`.
5. Desde otra cuenta, o en modo seguro: borrar el valor `Shell` de la clave de arriba.

El guardián es este mismo ejecutable con `--shell-guard`: no abre ventanas ni hilos, solo espera a que el proceso principal termine, así que no consume CPU. Cada decisión (arranque, relanzamiento, vuelta a Explorer) queda apuntada en `shell.log`, en la carpeta de datos.

**Lo que hace en lugar de Explorer:**

- **Reserva la franja de la barra.** Las ventanas maximizadas llegan hasta ella y no la tapan, en cada pantalla. Al salir, la devuelve.
- **Las ventanas minimizadas desaparecen** de la pantalla (se recuperan desde la barra) en vez de quedarse como un rótulo en la esquina.
- **La tecla Windows abre el Director**, igual que `Ctrl+Esc`. `Win+R` abre Ejecutar, `Win+E` el Explorador de archivos, `Win+D` enseña el escritorio (y repetido, devuelve las ventanas), `Win+M` minimiza todo, `Win+flechas` acopla la ventana a una mitad o a un cuarto (también arrastrándola hasta un borde), `Alt+Tab` y `Win+Tab` enseñan las ventanas abiertas con su imagen en vivo (con `Alt+Tab` se elige al soltar; con `Win+Tab`, con el ratón, las flechas o Intro), `Win+1…9` abre o trae la aplicación de esa posición de la barra, `Win+V` enseña lo último copiado (si lo enciendes), `Win+Espacio` cambia el idioma del teclado, `Win+Mayús+S` captura una zona de la pantalla, `Win+I` abre el Panel de control (la Configuración moderna no funciona sin Explorer) y `Win+Pausa` el estado del equipo. `Win+L` sigue bloqueando: eso es de Windows. No hay gancho de teclado: son atajos registrados y avisos del propio Windows, que no cuestan nada mientras no se pulsan. Se apagan uno a uno en *Ajustes › Teclado*.
- **Sesión y energía:** el botón de encendido del Director (arriba a la derecha) bloquea, suspende, hiberna, cierra sesión, reinicia y apaga. Lo que cierra programas pide mantener pulsado.
- **Lanza los programas de inicio** (`Run`, `RunOnce` del usuario, directivas y la carpeta Inicio), una sola vez por sesión, poco a poco y respetando lo que esté desactivado en el Administrador de tareas. Deja la misma marca que Explorer, así que si luego vuelves a Explorer en la misma sesión él tampoco los repite. `LightDesktop.exe --startup-list` enseña qué hay apuntado y qué lanzaría, sin lanzar nada. En *Ajustes › Modo shell* está la lista, con lo que se abrió y lo que falló, y se encienden y apagan uno a uno.
- **El Explorador de archivos sigue disponible** como aplicación: las carpetas se abren en sus ventanas de siempre sin que Explorer vuelva a quedarse con el escritorio. Si prefieres otro gestor de archivos, se elige en *Ajustes › Modo shell*.
- **Hace sitio a las barras acopladas de otros programas** y les avisa cuando algo se pone a pantalla completa. Si uno se cierra de golpe, recupera su hueco.
- **La bandeja del sistema es la de LightDesktop**, siempre encendida (sin Explorer no hay otra). Los globos de aviso de los programas salen como avisos de LightDesktop. Arranca también los iconos del propio Windows, como «Quitar hardware con seguridad» (salvo con LowEnd).
- **Volumen y red en la barra**, junto al reloj: la rueda sube y baja el volumen, un clic silencia y el botón derecho abre los ajustes de sonido; el icono de red dice si hay internet, solo red local o nada, y abre los ajustes de red.
- **El reloj abre un panel propio** en la pantalla donde se pulsa: calendario, volumen, brillo, red, Bluetooth y batería. Lo que el equipo no tiene no sale. La salida de sonido se ve, pero se cambia en los ajustes de sonido: Windows no da una forma documentada de hacerlo. Con Explorer debajo, el reloj abre lo de Windows salvo que marques «El reloj abre el panel de LightDesktop» en *Ajustes › Barra*.
- **Las ventanas que piden atención** (un mensaje nuevo, una descarga terminada) laten en ámbar en la barra hasta que las miras.
- **Unidades USB e imágenes.** Como shell, avisa al conectar un USB o montar una imagen y, si pulsas el aviso, la abre con tu gestor de archivos. Al quitarla desaparece de todas partes. Nunca ejecuta nada de la unidad. Se expulsa desde *Director › Dispositivo*: la desmonta con todo guardado y, si algún programa tiene archivos abiertos en ella, lo dice en vez de forzarla. (Probado con discos virtuales e imágenes ISO; con un USB de verdad, todavía no.)

**Límites del escritorio:** los iconos no se colocan a mano, porque van agrupados por tipo, y `Ctrl+Z` deshace cambios de nombre y borrados, pero no lo pegado, movido o creado.

**Límites que no dependen de nosotros,** medidos en la CI:

- **Notificaciones modernas** (correo, Teams, el antivirus): Windows no deja leerlas a un programa sin empaquetar. Los globos clásicos de la bandeja sí salen.
- **La Configuración moderna no se abre sin Explorer.** LightDesktop abre el panel clásico de cada cosa cuando lo hay; pantalla e impresoras no tienen.
- **Panel de emojis** (`Win+.`): es de Explorer y sin él no se abre.
- **Escritorios virtuales:** los lleva Explorer y no hay una forma documentada de sustituirlo.
- **Muchas aplicaciones de la Microsoft Store no se ven sin Explorer,** porque es él quien dibuja su ventana. La Biblioteca las marca y, si abres una y no aparece, explica por qué. Otras, como Terminal, funcionan. Game Bar y las de Xbox están sin probar.

Si necesitas algo de esto, usa LightDesktop encima de Explorer, que es como viene.

## Actualizaciones

*Ajustes › Inicio y actualizaciones.* LightDesktop mira cada seis horas (y poco después de arrancar) si hay una [release](../../releases) `vX.Y.Z` más nueva que la que tienes. Cada commit que llega a `main` y pasa todas las pruebas en Windows [sale solo como release](#ci-y-versiones), así que la aplicación instalada sigue al repositorio. Las compilaciones de prueba (`ci-latest`, `ci-dev`) y las versiones previas (`v1.0.0-beta.1`) no cuentan.

| Modo | |
|---|---|
| **Automáticas** (por defecto) | La descarga, la comprueba y la deja instalada. Avisa, y entra en uso la próxima vez que arranque LightDesktop o al pulsar *Reiniciar para usarla*. Nunca se reinicia solo. |
| **Solo avisar** | Avisa de que existe; se instala con *Instalar la X*. |
| **No buscar** | No hace ninguna consulta. Queda el botón *Buscar ahora*. |

Cómo lo hace:

- Baja `LightDesktop.exe` y `SHA256SUMS.txt` de la release y solo instala si la suma SHA-256 coincide. Una descarga a medias o alterada por el camino se descarta y el programa no se toca.
- Sustituye el ejecutable allí donde esté: el que está en marcha pasa a llamarse `LightDesktop.exe.old` (Windows permite renombrar un programa abierto) y el nuevo ocupa su sitio. Antes de sustituirlo se comprueba que el nuevo se abre. El `.old` se guarda hasta que la versión nueva lleva un minuto en marcha; si no arranca, la anterior vuelve sola y esa versión no se instala otra vez por su cuenta. Si sale otra versión antes de que hayas reiniciado, se instala igual (`.old1`, `.old2`…). Si la carpeta no se puede escribir, falla y lo dice.
- Con un juego en marcha no consulta ni descarga nada.
- En [modo shell](#modo-shell-experimental), *Reiniciar para usarla* arranca la versión nueva como shell en el sitio de la anterior: no vuelve Explorer ni cuenta como una caída.
- Solo habla con `api.github.com` y con el almacén de descargas al que GitHub redirige.

**No hace falta ninguna cuenta ni token.** Si usas una copia privada de este repositorio, GitHub sí pide uno: crea un [token de acceso personal de grano fino](https://github.com/settings/personal-access-tokens) con permiso *Contents: Read-only* y pégalo en *Ajustes › Inicio y actualizaciones › Token…* o con

```
echo TU_TOKEN | LightDesktop.exe --update-token
```

Se guarda en el Administrador de credenciales de Windows, no en `config.json`, y solo se envía a `api.github.com` (la descarga, que GitHub sirve desde otro dominio, va sin él).

Lo que no hace: el ejecutable no va firmado, así que la suma SHA-256 protege de descargas rotas o manipuladas por el camino, no de una release publicada por alguien que se haya hecho con la cuenta de GitHub.

## Limitaciones conocidas

- **Por defecto no es el shell de Windows.** Explorer sigue ejecutándose por debajo; LightDesktop se pone encima del escritorio y oculta la barra de tareas. Es deliberado: si LightDesktop falla, Windows sigue funcionando. Existe un [modo shell](#modo-shell-experimental) experimental, todavía incompleto.
- **Varios monitores:** cada pantalla tiene su fondo y, si quieres, su barra (con sus ventanas), con su resolución y su escala, también en vertical o a la izquierda de la principal. Los iconos y los widgets van en la que elijas en Ajustes, y el Director se abre donde esté el cursor. Se pueden enchufar, quitar o cambiar de principal en marcha, aunque entonces la barra de Windows puede asomar un instante. Una aplicación a pantalla completa solo tapa la barra de su monitor. La CI lo prueba con monitores virtuales a distinta escala; con pantallas de verdad, todavía no.
- **La bandeja del sistema propia es experimental y viene apagada.** Sin ella, los botones de la derecha abren el centro de notificaciones (`Win+N`), los ajustes rápidos (`Win+A`) y muestran un momento la barra de Windows para llegar a los iconos de segundo plano. Con ella (ver [Bandeja del sistema](#bandeja-del-sistema-experimental)) esos iconos se dibujan en la barra, con los límites que se explican allí.
- **GPU:** se mide el uso y la memoria de vídeo, no la temperatura ni la velocidad de los ventiladores (Windows no las publica sin el software del fabricante).
- La salud de los discos se lee con PowerShell (`Get-PhysicalDisk`); en equipos donde esté bloqueado, esa comprobación aparece como desconocida y no resta nota.

## Compilar

Hace falta [Rust](https://rustup.rs) estable.

```
cargo build --release
```

El resultado es `target\release\LightDesktop.exe`. En Linux el mismo comando genera una vista previa con datos de ejemplo, útil para trabajar en la interfaz sin Windows a mano.

```
cargo test
```

### CI y versiones

- **Cada push a `main`** ([`ci.yml`](.github/workflows/ci.yml)) compila el `.exe` en Windows, pasa los tests y lo prueba en cinco máquinas a la vez: arranca la aplicación, habla con su servidor MCP, simula un hook y guarda capturas de pantalla. El `.exe` queda en la prerelease `ci-latest` (y como artefacto de la ejecución), y el informe con las capturas en la rama `ci-results`. Cualquier otra rama se puede probar igual lanzando el flujo a mano (*Actions › CI › Run workflow*): su `.exe` va a la prerelease `ci-dev` y su informe a la rama `ci-results-dev`.
- **Si todo pasa, ese mismo push a `main` publica una versión.** Con `version = "0.2.0"` en `Cargo.toml`, la ejecución número 57 de la CI compila y publica `v0.2.57`, con `LightDesktop.exe` y su suma SHA-256. No hay que etiquetar nada: el histórico de versiones es la pestaña Releases, y de ahí se [actualizan solos](#actualizaciones) los LightDesktop instalados. Si alguna prueba falla, no se publica y nadie se actualiza a esa compilación.
- **Para cambiar de serie** (de `0.2.x` a `0.3.x`), sube `version` en `Cargo.toml` a `0.3.0`: la siguiente será `v0.3.58`.
- **Las etiquetas `vX.Y.Z` puestas a mano** ([`release.yml`](.github/workflows/release.yml)) siguen funcionando, y sirven sobre todo para versiones previas (`v0.2.0-beta.1`), que no se ofrecen como actualización.

## Licencia

MIT. Ver [LICENSE](LICENSE). Incluye una copia de Another's Toolbox, con la misma licencia: ver [CREDITOS.md](toolkit/CREDITOS.md). Y una de [eframe](https://github.com/emilk/egui) (MIT) con un cambio: ver [vendor](vendor/README.md).
