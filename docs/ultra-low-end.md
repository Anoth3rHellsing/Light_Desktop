# Ultra Low end · Experimental

LiteDesk es un módulo Win32 integrado en LightDesktop. Al iniciarse como escritorio sustituye a Explorer para esta cuenta. No abre la interfaz 3D, los widgets ni el servidor MCP. La versión experimental ofrece un menú de aplicaciones, accesos a carpetas, reloj y una barra básica en la pantalla principal. No incluye bandeja de sistema. Algunas acciones de Windows, como abrir la papelera, pueden iniciar procesos de Explorer.

## Probar sin cambiar el inicio de sesión

Usa `LightDesktop.exe --litedesk-preview` o el botón **Probar sin cambiar Windows** en Ajustes → Rendimiento. Puedes hacerlo aunque ya esté abierto LightDesktop. Pulsa F2 para cambiar el fondo y la X para salir. La vista previa mantiene Explorer y no mide el ahorro de una sesión real.

## Activar

1. Si tienes una versión anterior de LightDesktop sobre Explorer, ciérrala desde Ajustes → Salir. Abre la nueva versión con `LightDesktop.exe --open ajustes`.
2. En Rendimiento → Ultra Low end, revisa si quieres lanzar los programas de inicio. Activa el modo y confirma. Se copiará esta compilación a la carpeta de programas de tu perfil y se configurará como escritorio de tu cuenta. Puedes cancelar el cambio en el mismo panel antes de cerrar sesión.
3. Guarda el trabajo, cierra sesión y vuelve a entrar. En LiteDesk verás «Ultra Low end · Experimental». Ctrl+Alt+Espacio abre el menú y Win+E abre Archivos. La barra forma parte del escritorio y puede quedar cubierta por otras ventanas.

## Volver al escritorio anterior

- En LiteDesk, pulsa la X y elige **Sí** para desactivar el modo y volver a Explorer. **No** vuelve a Explorer solo durante esa sesión.
- Si la interfaz no responde, pulsa Ctrl+Alt+Mayús+E para pedir al guardián que inicie Explorer. El cambio de esta sesión no cancela el modo experimental.
- Si no aparece el escritorio, pulsa Ctrl+Mayús+Esc. Desde el Administrador de tareas, ejecuta `explorer.exe`. Para revertir el cambio de los próximos inicios, ejecuta también `"%LOCALAPPDATA%\Programs\LightDesktop\LightDesktop.exe" --shell-uninstall`. Si el ejecutable instalado no está disponible, usa la copia extraída con el mismo argumento.
- Conserva una copia del ejecutable hasta restaurar el escritorio anterior. La recuperación automática del modo shell intenta restaurarlo tras dos fallos consecutivos de arranque.

## Medir el ahorro

Compara dos inicios de sesión con las mismas aplicaciones de inicio, resolución y tiempo de espera. Mira la memoria en uso de todo el equipo y la memoria privada de los procesos. Incluye el guardián de LightDesktop y cualquier proceso de Explorer que siga abierto. El consumo de la vista previa por sí solo no indica cuánta memoria se libera.
