# Los fondos: cada uno se pone por MCP, se ve en pantalla distinto de los demás y en reposo gasta lo
# mismo que los de siempre; el elegido se guarda de forma que una versión anterior pueda leerlo, y
# un valor desconocido no se lleva por delante el resto de la configuración.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
$config = Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json'
function Saved() { Get-Content $config -Raw | ConvertFrom-Json }
function Post([string]$path, $body) { Invoke-RestMethod "http://127.0.0.1:$(Port)$path" -Method Post -Body ($body | ConvertTo-Json -Depth 8) -ContentType 'application/json' -Headers @{ Accept = 'application/json, text/event-stream' } -TimeoutSec 10 }
function Mcp([string]$method, $params) { (Post '/mcp' @{ jsonrpc = '2.0'; id = 1; method = $method; params = $params }).result }
function Mine() { Get-Process LightDesktop -ErrorAction SilentlyContinue | Sort-Object WorkingSet64 -Descending | Select-Object -First 1 }
# Una rejilla de puntos del centro de la pantalla, donde solo hay fondo.
function Look([string]$name) {
    Shot $name; $bmp = New-Object System.Drawing.Bitmap (Join-Path $Out "$name.png")
    $dots = @()
    for ($y = 0; $y -lt 30; $y++) { for ($x = 0; $x -lt 40; $x++) { $c = $bmp.GetPixel([int]($bmp.Width * (0.20 + 0.015 * $x)), [int]($bmp.Height * (0.20 + 0.02 * $y))); $dots += [int](($c.R + $c.G + $c.B) / 3) } }
    $bmp.Dispose(); , $dots
}
function Apart($a, $b) { $sum = 0; for ($i = 0; $i -lt $a.Count; $i++) { $sum += [math]::Abs($a[$i] - $b[$i]) }; $sum / $a.Count }

# Sin widgets ni iconos: en medio de la pantalla solo hay fondo.
$bare = @{ show_icons = $false; widgets = @{ clock = $false; system = $false; storage = $false; health = $false; agents = $false; usage = $false } }

# --- Una configuración de una versión que aún no existe ---
StartLightDesktop @{ accent = 'violet'; style = 'del futuro'; desktop = @{ wallpaper = 'terrain'; wallpaper_new = 'del futuro'; fps = 24 }; bar = @{ height = 50 } }
$null = Mcp 'tools/call' @{ name = 'wallpaper_set'; arguments = @{ style = 'terrain' } }
$kept = WaitFor { (Saved).desktop.fps -eq 24 } 10; $now = Saved
Check 'un valor desconocido no pierde lo demás' ($kept -and $now.accent -eq 'violet' -and $now.bar.height -eq 50 -and $now.style -eq 'lumen') "acento $($now.accent), barra $($now.bar.height), estilo $($now.style), fps $($now.desktop.fps)"
Check 'el fichero original queda aparte' (Test-Path (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.broken.json'))

# --- Cada fondo ---
StartLightDesktop @{ desktop = $bare }
[T]::Move(900, 1000)
$tool = (Mcp 'tools/list' @{}).tools | Where-Object name -eq 'wallpaper_set'
$styles = @($tool.inputSchema.properties.style.enum)
Check 'la herramienta anuncia los nuevos' (@('solstice', 'planets', 'city', 'fold') | Where-Object { $_ -notin $styles }).Count.Equals(0) ($styles -join ', ')
Dato 'dibujo por software' "$((State).ui.software_drawing)"
$old = @('aurora', 'constellation', 'waves', 'grid', 'terrain', 'static', 'image'); $looks = @{}; $cost = @{}
foreach ($style in $styles | Where-Object { $_ -ne 'image' }) {
    $before = (State).ui.desktop_frames
    $r = Mcp 'tools/call' @{ name = 'wallpaper_set'; arguments = @{ style = $style } }
    $drawn = WaitFor { (State).ui.desktop_frames -gt $before + 1 } 20
    # El primer dibujo puede llegar a la pantalla más tarde que a la cuenta.
    Start-Sleep -Seconds 3
    $looks[$style] = Look "fondo-$style"
    $spread = ($looks[$style] | Measure-Object -Maximum -Minimum); $saved = (Saved).desktop
    Check "$style se pone y se dibuja" ($r.isError -eq $false -and $drawn -and $spread.Maximum -gt $spread.Minimum + 4) "brillo de $($spread.Minimum) a $($spread.Maximum), media $([math]::Round(($looks[$style] | Measure-Object -Average).Average, 1))"
    $real = if ($saved.wallpaper_new) { $saved.wallpaper_new } else { $saved.wallpaper }
    Check "$style se guarda como lo entiende una versión anterior" ($real -eq $style -and $saved.wallpaper -in $old) "wallpaper=$($saved.wallpaper) wallpaper_new=$($saved.wallpaper_new)"
    $p = Mine; $cpu = $p.TotalProcessorTime.TotalMilliseconds; $frames = (State).ui.desktop_frames; Start-Sleep -Seconds 6; $p.Refresh()
    $cost[$style] = $p.TotalProcessorTime.TotalMilliseconds - $cpu
    Dato "$style en reposo, 6 s" "$([math]::Round($cost[$style])) ms de CPU, $((State).ui.desktop_frames - $frames) dibujos"
}
foreach ($style in 'solstice', 'planets', 'city', 'fold') {
    $near = $looks.Keys | Where-Object { $_ -ne $style } | ForEach-Object { [pscustomobject]@{ n = $_; d = Apart $looks[$style] $looks[$_] } } | Sort-Object d | Select-Object -First 1
    Check "$style no se parece a otro" ($near.d -gt 2) "el más cercano, $($near.n), a $([math]::Round($near.d, 1))"
}

# --- El selector con miniaturas, y al reiniciar sigue el elegido ---
$null = Mcp 'tools/call' @{ name = 'wallpaper_set'; arguments = @{ style = 'city' } }
$null = WaitFor { (Saved).desktop.wallpaper_new -eq 'city' } 10
$file = Saved; $again = $bare.Clone(); $again.wallpaper = $file.desktop.wallpaper; $again.wallpaper_new = $file.desktop.wallpaper_new
StartLightDesktop @{ desktop = $again }
$null = Mcp 'tools/call' @{ name = 'wallpaper_set'; arguments = @{ accent = 'ice' } }
$null = WaitFor { (Saved).accent -eq 'ice' } 10
Check 'al reiniciar sigue el mismo' ((Saved).desktop.wallpaper_new -eq 'city')
$null = Post '/api/open' @{ tab = 'ajustes' }
$null = WaitFor { (State).ui.director_frames -gt 14 } 40; Start-Sleep -Seconds 6
Shot 'ajustes'
# Las miniaturas ya están hechas: con ellas a la vista no se dibuja más que en otra pestaña.
function Pace() { $a = (State).ui.director_frames; $p = Mine; $cpu = $p.TotalProcessorTime.TotalMilliseconds; Start-Sleep -Seconds 6; $p.Refresh(); [pscustomobject]@{ dibujos = (State).ui.director_frames - $a; cpu_ms = [math]::Round($p.TotalProcessorTime.TotalMilliseconds - $cpu) } }
$with = Pace
$null = Post '/api/open' @{ tab = 'agentes' }; Start-Sleep -Seconds 4; $other = Pace
Dato 'Director abierto, 6 s' ([pscustomobject]@{ ajustes = $with; agentes = $other })
Check 'las miniaturas no hacen dibujar más' ($with.dibujos -le $other.dibujos * 1.5 + 6) "$($with.dibujos) dibujos en Ajustes, $($other.dibujos) en Agentes"
Check 'el Director sigue abierto' ([T]::Seen('LightDesktop Director'))
Finish
