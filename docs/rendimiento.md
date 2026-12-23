# Lo que gasta LightDesktop

Medido en las máquinas de prueba, que son virtuales y no tienen tarjeta gráfica. En un PC con ella, las cifras de dibujo son otras.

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

## LowEnd

En la misma máquina (2 hilos, dibujando por software):

| CPU de LightDesktop | Normal | LowEnd |
|---|---|---|
| Escritorio a la vista | 8 – 9,5 % | 0,3 % |
| Una ventana delante | 1 – 1,2 % | 0,1 – 0,2 % |
| Un juego delante | 1 – 1,1 % | menos de 0,5 % |

No se ha probado en un equipo antiguo de verdad.
