# Another's Toolbox dentro de LightDesktop

Esta carpeta es una copia de **Another's Toolbox** (los archivos se llaman *Emi Toolkit*),
versión 0.4.0, de Anoth3rHellsing con asistencia de Claude (Anthropic):
<https://github.com/Anoth3rHellsing/EmiToolkit>, commit `9d77059`.

Está aquí para que LightDesktop la lleve dentro del `.exe`. Los cambios de verdad se hacen en su
repositorio; aquí solo hay uno propio, pendiente de llevar allí:

- `EmiToolkit.ps1`, línea 793: `.PSObject.BaseObject` en lugar de `.BaseObject`. Sobre una
  hashtable, lo segundo busca una clave llamada «BaseObject», da `$null` y *Inicio* salía vacío.

`LightDesktop.ps1` no es del Toolkit: es el motor de la pestaña *Optimizar* de LightDesktop y usa
sus módulos. Al actualizarlos, `cargo test` comprueba que siguen teniendo todo lo que necesita.

Para actualizarla: copiar `EmiToolkit.ps1`, `Modules/*.psm1`, `UI/MainWindow.xaml`, `LEEME.md` y
`changelog.txt`, y ajustar `VERSION` en `src/toolkit.rs` si cambia.

Licencia: MIT, la misma que LightDesktop.
