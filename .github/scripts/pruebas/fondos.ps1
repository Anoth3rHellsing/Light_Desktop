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
# Brillo de una rejilla de puntos de toda la pantalla menos la barra.
function Look([string]$name) {
    Clear-Screen; Shot $name; $bmp = New-Object System.Drawing.Bitmap (Join-Path $Out "$name.png")
    $dots = @()
    for ($y = 0; $y -lt 36; $y++) { for ($x = 0; $x -lt 64; $x++) { $c = $bmp.GetPixel([int]($bmp.Width * ($x + 0.5) / 64), [int]($bmp.Height * (0.08 + 0.025 * $y))); $dots += [int](($c.R + $c.G + $c.B) / 3) } }
    $bmp.Dispose(); , $dots
}
# La captura en letras, para juzgarla desde el registro: cuanto más densa la letra, más luz.
function Sketch($dots) {
    for ($y = 0; $y -lt 36; $y += 2) { $line = ''; for ($x = 0; $x -lt 64; $x++) { $line += ' .:-=+*#%@'[[math]::Min(9, [int][math]::Floor($dots[$y * 64 + $x] / 14))] }; Write-Host "    |$line|" }
}
# Sin otras ventanas delante: en el ejecutor salen la consola y, a veces, algún aviso de Windows.
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Others {
    delegate bool Each(IntPtr h, IntPtr p);
    struct R { public int L, T, Rt, B; }
    [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr p);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
    [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr h, int how);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int what, out int value, int size);
    // Las minimiza y dice cuáles eran. De LightDesktop solo valen las suyas de siempre.
    public static List<string> Minimize() {
        var found = new List<string>();
        EnumWindows((h, p) => {
            R r; int cloaked = 0; if (!IsWindowVisible(h) || IsIconic(h) || !GetWindowRect(h, out r) || r.Rt - r.L < 40 || r.B - r.T < 40) return true;
            DwmGetWindowAttribute(h, 14, out cloaked, 4); if (cloaked != 0) return true;
            var title = new StringBuilder(200); var cls = new StringBuilder(200); GetWindowTextW(h, title, 200); GetClassNameW(h, cls, 200);
            if (title.ToString().StartsWith("LightDesktop ") || cls.ToString() == "Progman" || cls.ToString() == "WorkerW" || cls.ToString().StartsWith("Shell_")) return true;
            int pid; GetWindowThreadProcessId(h, out pid); string who = "?"; try { who = System.Diagnostics.Process.GetProcessById(pid).ProcessName; } catch {}
            found.Add(who + " «" + title + "» " + cls + " " + (r.Rt - r.L) + "x" + (r.B - r.T) + " en " + r.L + "," + r.T);
            ShowWindowAsync(h, 6); return true;
        }, IntPtr.Zero);
        return found;
    }
}
"@
$script:strangers = @()
function Clear-Screen() { $seen = @([Others]::Minimize()); if ($seen) { $script:strangers += $seen; Dato 'ventanas ajenas' ($seen -join ' | '); Start-Sleep -Seconds 2 } }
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
Clear-Screen
StartLightDesktop @{ desktop = $bare }
[T]::Move(900, 1000)
$tool = (Mcp 'tools/list' @{}).tools | Where-Object name -eq 'wallpaper_set'
$styles = @($tool.inputSchema.properties.style.enum)
Check 'la herramienta anuncia los nuevos' (@('solstice', 'planets', 'city', 'fold', 'astra') | Where-Object { $_ -notin $styles }).Count.Equals(0) ($styles -join ', ')
Dato 'dibujo por software' "$((State).ui.software_drawing)"
$old = @('aurora', 'constellation', 'waves', 'grid', 'terrain', 'static', 'image'); $looks = @{}; $cost = @{}; $last = ''
foreach ($style in $styles | Where-Object { $_ -ne 'image' }) {
    $before = (State).ui.desktop_frames
    $r = Mcp 'tools/call' @{ name = 'wallpaper_set'; arguments = @{ style = $style } }
    $drawn = WaitFor { (State).ui.desktop_frames -gt $before } 20
    # El primer dibujo puede llegar a la pantalla más tarde que a la cuenta.
    Start-Sleep -Seconds 3
    $looks[$style] = Look "fondo-$style"
    Sketch $looks[$style]
    # Puede bastar un solo dibujo, pero tiene que ser el del nuevo y no el que había.
    $moved = if ($last) { Apart $looks[$style] $looks[$last] } else { 99 }; $last = $style
    $console = @($looks[$style] | Where-Object { $_ -eq 204 }).Count
    $spread = ($looks[$style] | Measure-Object -Maximum -Minimum); $saved = (Saved).desktop
    Check "$style se pone y se dibuja" ($r.isError -eq $false -and $drawn -and $moved -gt 2 -and $spread.Maximum -gt $spread.Minimum + 4 -and $console -lt 5) "brillo de $($spread.Minimum) a $($spread.Maximum), media $([math]::Round(($looks[$style] | Measure-Object -Average).Average, 1)), a $([math]::Round($moved, 1)) del anterior, $((State).ui.desktop_frames - $before) dibujos"
    $real = if ($saved.wallpaper_new) { $saved.wallpaper_new } else { $saved.wallpaper }
    Check "$style se guarda como lo entiende una versión anterior" ($real -eq $style -and $saved.wallpaper -in $old) "wallpaper=$($saved.wallpaper) wallpaper_new=$($saved.wallpaper_new)"
    $p = Mine; $cpu = $p.TotalProcessorTime.TotalMilliseconds; $frames = (State).ui.desktop_frames; Start-Sleep -Seconds 6; $p.Refresh()
    $cost[$style] = $p.TotalProcessorTime.TotalMilliseconds - $cpu
    Dato "$style en reposo, 6 s" "$([math]::Round($cost[$style])) ms de CPU, $((State).ui.desktop_frames - $frames) dibujos"
}
foreach ($style in 'solstice', 'planets', 'city', 'fold', 'astra') {
    $near = $looks.Keys | Where-Object { $_ -ne $style } | ForEach-Object { [pscustomobject]@{ n = $_; d = Apart $looks[$style] $looks[$_] } } | Sort-Object d | Select-Object -First 1
    Check "$style no se parece a otro" ($near.d -gt 2) "el más cercano, $($near.n), a $([math]::Round($near.d, 1))"
}

# --- Ciudad enciende un faro ámbar si un agente espera respuesta ---
# Solo el centro: un aviso en la esquina también puede ser ámbar.
function Amber([string]$name) {
    Clear-Screen; Shot $name; $bmp = New-Object System.Drawing.Bitmap (Join-Path $Out "$name.png"); $n = 0
    for ($y = [int]($bmp.Height * 0.08); $y -lt $bmp.Height * 0.9; $y += 2) { for ($x = [int]($bmp.Width * 0.3); $x -lt $bmp.Width * 0.6; $x += 2) { $c = $bmp.GetPixel($x, $y); if ($c.R -gt 110 -and $c.R -gt $c.G * 1.3 -and $c.G -gt $c.B * 1.3) { $n++ } } }
    $bmp.Dispose(); $n
}
# Se cambia de fondo y se vuelve para que lo dibuje de nuevo en el momento.
function Repaint([string]$style) { foreach ($s in 'static', $style) { $f = (State).ui.desktop_frames; $null = Mcp 'tools/call' @{ name = 'wallpaper_set'; arguments = @{ style = $s } }; $null = WaitFor { (State).ui.desktop_frames -gt $f } 20; Start-Sleep -Seconds 3 } }
Repaint 'city'; $quiet = Amber 'ciudad-sin-agentes'
$null = Post '/api/hook' @{ hook_event_name = 'SessionStart'; session_id = 'prueba'; cwd = 'C:\prueba' }
$null = Post '/api/hook' @{ hook_event_name = 'Notification'; session_id = 'prueba'; cwd = 'C:\prueba'; message = 'Necesita permiso' }
Repaint 'city'; $asked = Amber 'ciudad-te-necesita'
Check 'Ciudad: faro ámbar si un agente te necesita' ($asked -gt $quiet + 20) "$quiet puntos ámbar sin agentes, $asked con uno esperando"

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
Check 'LightDesktop no abre ventanas de más' (-not ($script:strangers -match '^(LightDesktop|WerFault)')) ($script:strangers -match '^(LightDesktop|WerFault)' -join ' | ')
# El nuevo modo es optativo. Verificar tanto la capa de actividad como la composición MCP.
$glass = @{ show_icons = $false; widgets = @{ clock = $true; agents = $true; system = $false; health = $false; storage = $false; usage = $false } }
StartLightDesktop @{ accent = 'violet'; style = 'glass'; bar = @{ dock = $true; frost = 86; tint = @(151,126,235) }; desktop = $glass }
$orbits = Mcp 'tools/call' @{ name = 'wallpaper_set'; arguments = @{ style = 'astra'; seed = 17; rings = 6 } }
$null = Mcp 'tools/call' @{ name = 'widget_set'; arguments = @{ id = 'ci-orbit'; title = 'Preparando el escritorio'; kind = 'progress'; progress = 0.65 } }
$seen = WaitFor { [T]::Seen('LightDesktop Isla') -and [T]::Seen('LightDesktop Bar') } 30
Check 'dock e isla visibles' $seen
Check 'composición de agente' (-not $orbits.isError -and (WaitFor { $d = (Saved).desktop; $d.wallpaper_new -eq 'astra' -and $d.orbit_seed -eq 17 -and $d.orbit_count -eq 6 } 10))
$null = Mcp 'tools/call' @{ name = 'wallpaper_set'; arguments = @{ style = 'waves' } }
Check 'se puede salir de Astra' (WaitFor { $d = (Saved).desktop; $d.wallpaper -eq 'waves' -and -not $d.agent_orbits -and -not $d.wallpaper_new } 10)
$null = Mcp 'tools/call' @{ name = 'wallpaper_set'; arguments = @{ style = 'astra' } }
# Cuatro iconos diferentes para ver el vitral en una máquina recién instalada.
$example = @'
using System.Windows.Forms;
class Example {
    [System.STAThread] static void Main() {
        var f = new Form { Text = Application.ProductName, WindowState = FormWindowState.Minimized };
        Application.Run(f);
    }
}
'@
$tiles = @()
try {
    foreach ($ink in 'MediumSpringGreen','White','DeepSkyBlue','Coral') {
        $file = Join-Path $Out "$ink.ico"
        $bmp = [Drawing.Bitmap]::new(48,48)
        $g = [Drawing.Graphics]::FromImage($bmp)
        $g.SmoothingMode = 'AntiAlias'
        $g.FillEllipse([Drawing.Brushes]::$ink, 1,1,46,46)
        $g.DrawString($ink.Substring(0,1), [Drawing.Font]::new('Segoe UI',19,[Drawing.FontStyle]::Bold), [Drawing.Brushes]::MidnightBlue, 9,6)
        $ico = [Drawing.Icon]::FromHandle($bmp.GetHicon())
        $stream = [IO.File]::Create($file)
        try { $ico.Save($stream) } finally { $stream.Dispose(); $ico.Dispose(); $g.Dispose(); $bmp.Dispose() }
        $demo = BuildApp $ink $example @("/win32icon:$file")
        $tiles += Start-Process $demo -PassThru
    }
    [T]::Move(910,1040)
    Start-Sleep -Seconds 4
    $island = 'LightDesktop Isla'
    Check 'sólo la pestaña recibe clics' (WaitFor { $h = [T]::MaskHeight($island); $h -gt 0 -and $h -lt 25 } 12)
    Shot 'vidrio-vivo'
    [T]::Move(960,1)
    Check 'la isla se despliega desde el marco' (WaitFor { [T]::MaskHeight($island) -gt 54 } 12)
    [T]::Move(960,38)
    Start-Sleep -Seconds 2
    Check 'permanece abierta sobre la burbuja' ([T]::MaskHeight($island) -gt 54)
    Shot 'vitral-abierto'
    [T]::Move(960,390)
    Check 'la isla devuelve el espacio al salir' (WaitFor { $h = [T]::MaskHeight($island); $h -gt 0 -and $h -lt 25 } 12)
} finally { $tiles | Stop-Process -Force -ErrorAction SilentlyContinue }
$null = Post '/api/open' @{ tab = 'agentes' }
$quiet = WaitFor { [T]::Seen('LightDesktop Director') -and -not [T]::Seen('LightDesktop Isla') } 30
Check 'la isla cede ante el Director' $quiet
Start-Sleep -Seconds 4
Shot 'vidrio-agentes'
Finish
