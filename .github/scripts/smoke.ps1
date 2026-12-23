# Prueba de humo en Windows real: ejecuta LightDesktop.exe, comprueba que responde y guarda capturas.
# Uso: pwsh .github/scripts/smoke.ps1 -Exe target\release\LightDesktop.exe -Out ci-out
param(
    [string]$Exe = "target\release\LightDesktop.exe",
    [string]$Out = "ci-out"
)
$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$Exe = (Resolve-Path $Exe).Path
$env:LIGHTDESKTOP_DATA_DIR = Join-Path $Out 'data'
New-Item -ItemType Directory -Force $env:LIGHTDESKTOP_DATA_DIR | Out-Null

# La credencial de GitHub de esta ejecución solo se usa para una consulta (sección 9): fuera del
# entorno, para que no la herede ningún LightDesktop de los que se arrancan aquí.
$realToken = $env:LIGHTDESKTOP_GITHUB_TOKEN
$env:LIGHTDESKTOP_GITHUB_TOKEN = $null

$checks = [ordered]@{}
function Check([string]$name, [bool]$ok, [string]$detail = '') {
    $checks[$name] = [ordered]@{ ok = $ok; detail = $detail }
    Write-Host ("[{0}] {1} {2}" -f $(if ($ok) { 'OK' } else { 'FALLO' }), $name, $detail)
}

try { Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null } catch { Write-Host "Resolución sin cambiar: $_" }

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
function Shot([string]$name) {
    try {
        $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
        $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
        $bmp.Save((Join-Path $Out "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
        $g.Dispose(); $bmp.Dispose()
    } catch { Write-Host "Captura '$name' fallida: $_" }
}

function RunCli([string]$name, [string[]]$Arguments) {
    $p = Start-Process -FilePath $Exe -ArgumentList $Arguments -NoNewWindow -Wait -PassThru `
        -RedirectStandardOutput (Join-Path $Out "$name.json") -RedirectStandardError (Join-Path $Out "$name.err")
    return $p.ExitCode
}

function Api([string]$method, [string]$path, $body = $null) {
    $runtime = Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'runtime.json') -Raw | ConvertFrom-Json
    $uri = "http://127.0.0.1:$($runtime.port)$path"
    if ($null -eq $body) { return Invoke-RestMethod -Method $method -Uri $uri -TimeoutSec 10 }
    $json = if ($body -is [string]) { $body } else { $body | ConvertTo-Json -Depth 8 -Compress }
    return Invoke-RestMethod -Method $method -Uri $uri -ContentType 'application/json' -Body $json -TimeoutSec 10
}

# --- 1. Línea de comandos ---------------------------------------------------------------
$code = RunCli 'version' @('--version')
Check 'version' ($code -eq 0) (Get-Content (Join-Path $Out 'version.json') -Raw)

$code = RunCli 'selftest' @('--selftest')
$selftest = $null
try { $selftest = Get-Content (Join-Path $Out 'selftest.json') -Raw | ConvertFrom-Json } catch {}
Check 'selftest' ($code -eq 0 -and $null -ne $selftest -and $selftest.ok) ("apps visibles: {0}, iconos: {1}/{2}, ventanas: {3}" -f $selftest.apps.visible, $selftest.icons.ok, $selftest.icons.tried, $selftest.windows.count)

$code = RunCli 'scan' @('--scan')
$scan = $null
try { $scan = Get-Content (Join-Path $Out 'scan.json') -Raw | ConvertFrom-Json } catch {}
Check 'scan' ($code -eq 0 -and $null -ne $scan -and $scan.count -gt 0) ("{0} apps en {1} ms" -f $scan.count, $scan.scan_ms)

# El buscador del Director, más allá de las aplicaciones. Se repite sin Explorer en la sección 10.
function SearchCheck([string]$suffix) {
    $file = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'Presupuesto CI 2026.txt'
    New-Item -ItemType Directory -Force (Split-Path $file) | Out-Null
    Set-Content -LiteralPath $file -Value 'prueba' -Encoding utf8
    $r = @{}
    foreach ($q in @(@('ajuste', 'resolucion'), @('archivo', 'presupuesto'), @('comando', 'ipconfig /all'))) {
        RunCli "buscar-$($q[0])$suffix" @('--search', $q[1]) | Out-Null
        try { $r[$q[0]] = Get-Content (Join-Path $Out "buscar-$($q[0])$suffix.json") -Raw | ConvertFrom-Json } catch {}
    }
    Remove-Item -LiteralPath $file -Force
    $ok = @($r.ajuste.hits | Where-Object { $_.target -eq 'ms-settings:display' }).Count -eq 1 -and
        @($r.archivo.hits | Where-Object { $_.target -eq $file }).Count -eq 1 -and
        @($r.comando.hits | Where-Object { $_.target -like '*\ipconfig.exe' }).Count -eq 1
    Check "buscador$suffix" $ok ("ajuste: {0} · archivo: {1} en {2} ms · comando: {3} · índice de Windows: {4} {5}" -f $r.ajuste.hits[0].title, @($r.archivo.hits).Count, $r.archivo.ms, $r.comando.hits[0].target, $r.archivo.index, $r.archivo.index_error)
}
SearchCheck ''

# El índice de Windows viene apagado en esta máquina; en un PC normal está en marcha y es el camino
# principal. Se enciende, se comprueba y se deja como estaba, para probar los dos.
try {
    $indexed = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'Contrato indexado CI.txt'
    New-Item -ItemType Directory -Force (Split-Path $indexed) | Out-Null
    Set-Service WSearch -StartupType Manual -ErrorAction Stop; Start-Service WSearch -ErrorAction Stop
    Set-Content -LiteralPath $indexed -Value 'prueba' -Encoding utf8
    $clock = [Diagnostics.Stopwatch]::StartNew(); $r = $null; $hit = $false
    while (-not $hit -and $clock.Elapsed.TotalSeconds -lt 150) {
        Start-Sleep -Seconds 5
        RunCli 'buscar-indice' @('--search', 'contrato index') | Out-Null
        try { $r = Get-Content (Join-Path $Out 'buscar-indice.json') -Raw | ConvertFrom-Json } catch {}
        $hit = $r.index -and @($r.hits | Where-Object { $_.target -eq $indexed }).Count -eq 1
    }
    Check 'buscador-indice-de-windows' $hit ("responde: {0} {1} · encontrado: {2} · {3} ms · a los {4:0} s" -f $r.index, $r.index_error, (@($r.hits | ForEach-Object { $_.target }) -join ' | '), $r.ms, $clock.Elapsed.TotalSeconds)
} catch { Check 'buscador-indice-de-windows' $false "$_" } finally {
    Remove-Item -LiteralPath $indexed -Force -ErrorAction SilentlyContinue
    Stop-Service WSearch -Force -ErrorAction SilentlyContinue; Set-Service WSearch -StartupType Disabled -ErrorAction SilentlyContinue
}

# --- 2. Primer arranque: bienvenida -----------------------------------------------------
$app = Start-Process -FilePath $Exe -ArgumentList '--demo' -PassThru
Start-Sleep -Seconds 15
Shot '1-bienvenida'
Check 'primer-arranque' (-not $app.HasExited) 'el proceso sigue vivo tras 15 s'
if (-not $app.HasExited) { Stop-Process -Id $app.Id -Force }
Start-Sleep -Seconds 2
RunCli 'restore-1' @('--restore') | Out-Null

# --- 3. Uso normal: barra, escritorio, MCP y Director --------------------------------------
Set-Content -Path (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Value '{"first_run_done": true}' -Encoding utf8
$app = Start-Process -FilePath $Exe -ArgumentList '--demo' -PassThru
Start-Sleep -Seconds 12
Shot '2-escritorio'
Check 'arranque' (-not $app.HasExited) 'el proceso sigue vivo tras 12 s'

try {
    $health = Api 'Get' '/health'
    Check 'http' $true ($health | ConvertTo-Json -Compress)
} catch { Check 'http' $false "$_" }

try {
    $r = Api 'Post' '/api/widget' @{ id = 'ci'; title = 'Prueba desde CI'; source = 'GitHub Actions'; progress = 0.5; text = 'Widget creado por la API local' }
    Check 'api-widget' ([bool]$r.ok) ($r | ConvertTo-Json -Compress)
} catch { Check 'api-widget' $false "$_" }

try {
    $init = Api 'Post' '/mcp' @{ jsonrpc = '2.0'; id = 1; method = 'initialize'; params = @{ protocolVersion = '2025-06-18'; capabilities = @{}; clientInfo = @{ name = 'ci'; version = '1' } } }
    $tools = Api 'Post' '/mcp' @{ jsonrpc = '2.0'; id = 2; method = 'tools/list' }
    $call = Api 'Post' '/mcp' @{ jsonrpc = '2.0'; id = 3; method = 'tools/call'; params = @{ name = 'widget_set'; arguments = @{ id = 'ci-mcp'; title = 'Tareas por MCP'; tasks = @(@{ title = 'Compilar'; status = 'completed' }, @{ title = 'Probar'; status = 'in_progress' }) } } }
    @{ initialize = $init; tools = $tools; call = $call } | ConvertTo-Json -Depth 12 | Set-Content (Join-Path $Out 'mcp.json')
    Check 'mcp' ($init.result.serverInfo.name -eq 'lightdesktop' -and $tools.result.tools.Count -ge 5 -and -not $call.result.isError) ("{0} herramientas" -f $tools.result.tools.Count)
} catch { Check 'mcp' $false "$_" }

# LightDesktop.exe no tiene consola. PowerShell no espera a un programa así ni le cierra la
# entrada si es el último de la tubería; por eso aquí siempre hay algo detrás (Out-String, Out-Null).
try {
    $bridge = '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"system_status","arguments":{}}}' | & $Exe mcp | Out-String
    $bridge | Set-Content (Join-Path $Out 'stdio.json')
    Check 'puente-stdio' ($bridge -match '"result"' -and $bridge -notmatch '"isError":true') ''
} catch { Check 'puente-stdio' $false "$_" }

function HookSeen([string]$id) {
    Start-Sleep -Seconds 2
    $state = Api 'Get' '/api/state'
    return [bool]($state.sessions | Where-Object { $_.id -eq $id })
}
function HookJson([string]$id) {
    return '{"session_id":"' + $id + '","cwd":"C:\\repos\\demo","hook_event_name":"UserPromptSubmit","prompt":"Hola desde CI"}'
}

try {
    HookJson 'ci-directo' | & $Exe hook | Out-Null
    Check 'hook' (HookSeen 'ci-directo') 'tubería directa'
} catch { Check 'hook' $false "$_" }

# Como lo lanzaba Claude Code con los fragmentos anteriores: a través de Git Bash o de PowerShell.
# Siguen funcionando, pero ese shell es el que abre una ventana de comandos en cada evento.
try {
    $bash = Join-Path $env:ProgramFiles 'Git\bin\bash.exe'
    $unix = $Exe -replace '\\', '/'
    HookJson 'ci-bash' | & $bash -c "$unix hook" | Out-Null
    Check 'hook-git-bash' (HookSeen 'ci-bash') $bash
} catch { Check 'hook-git-bash' $false "$_" }

try {
    HookJson 'ci-powershell' | powershell.exe -NoProfile -Command "& '$Exe' hook" | Out-Null
    Check 'hook-powershell' (HookSeen 'ci-powershell') 'powershell.exe -Command'
} catch { Check 'hook-powershell' $false "$_" }

# Como lo deja ahora el fragmento de la pestaña Agentes: el ejecutable directamente, sin shell.
# Sin shell no hay programa de consola de por medio, y LightDesktop.exe tampoco lo es (subsistema
# 2 = ventanas; 3 sería consola), así que Windows no abre ninguna ventana de comandos.
try {
    $bytes = [IO.File]::ReadAllBytes($Exe)
    $pe = [BitConverter]::ToInt32($bytes, 0x3C)
    $subsystem = [BitConverter]::ToUInt16($bytes, $pe + 24 + 68)
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $Exe; $psi.Arguments = 'hook'; $psi.UseShellExecute = $false; $psi.RedirectStandardInput = $true
    $direct = [System.Diagnostics.Process]::Start($psi)
    $direct.StandardInput.Write((HookJson 'ci-sin-shell')); $direct.StandardInput.Close()
    $exited = $direct.WaitForExit(10000)
    Check 'hook-sin-shell' ($exited -and $direct.ExitCode -eq 0 -and (HookSeen 'ci-sin-shell') -and $subsystem -eq 2) ("termina: {0} · código: {1} · subsistema del .exe: {2}" -f $exited, $direct.ExitCode, $subsystem)
} catch { Check 'hook-sin-shell' $false "$_" }

try {
    Api 'Get' '/api/state' | ConvertTo-Json -Depth 12 | Set-Content (Join-Path $Out 'state.json')
} catch { Write-Host "No se pudo guardar el estado: $_" }

Start-Sleep -Seconds 2
Shot '3-widgets'
foreach ($tab in 'director', 'library', 'agents', 'device', 'settings') {
    try { Api 'Post' '/api/open' @{ tab = $tab } | Out-Null } catch { Write-Host "No se pudo abrir $tab : $_" }
    Start-Sleep -Seconds 6
    Shot "4-director-$tab"
}
Check 'sigue-vivo' (-not $app.HasExited) 'tras recorrer el Director'

# --- 4. Cierre brusco y recuperación de la barra de Windows ---------------------------------
if (-not $app.HasExited) { Stop-Process -Id $app.Id -Force }
Start-Sleep -Seconds 2
Shot '5-tras-cierre-forzado'
$code = RunCli 'restore' @('--restore')
Start-Sleep -Seconds 3
Shot '6-barra-de-windows-restaurada'
Check 'restore' ($code -eq 0) ''

# --- 5. Bandeja del sistema propia (experimental) -------------------------------------------
# Un icono de verdad, creado por este mismo script, tiene que aparecer en la bandeja de LightDesktop.
Set-Content -Path (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Value '{"first_run_done": true, "bar": {"tray": true}}' -Encoding utf8
$app = Start-Process -FilePath $Exe -ArgumentList '--demo' -PassThru
Start-Sleep -Seconds 12
$notify = $null
try {
    $notify = New-Object System.Windows.Forms.NotifyIcon
    $notify.Icon = [System.Drawing.SystemIcons]::Information
    $notify.Text = 'Icono de prueba de CI'
    $notify.Visible = $true
    Start-Sleep -Seconds 2
    $tray = (Api 'Get' '/api/state').tray
    $mine = @($tray.icons | Where-Object { $_.tip -eq 'Icono de prueba de CI' })
    Check 'bandeja-alta' ($tray.active -and $mine.Count -eq 1 -and $mine[0].has_image) ("activa: {0}, iconos: {1}" -f $tray.active, @($tray.icons).Count)

    $notify.Text = 'Icono de prueba cambiado'
    Start-Sleep -Seconds 1
    $tray = (Api 'Get' '/api/state').tray
    Check 'bandeja-cambio' (@($tray.icons | Where-Object { $_.tip -eq 'Icono de prueba cambiado' }).Count -eq 1) ''
    $tray | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $Out 'tray.json')
    Shot '7-bandeja'

    $notify.Visible = $false
    $notify.Dispose()
    $notify = $null
    Start-Sleep -Seconds 1
    $tray = (Api 'Get' '/api/state').tray
    Check 'bandeja-baja' (@($tray.icons | Where-Object { $_.tip -like 'Icono de prueba*' }).Count -eq 0) ("quedan {0} iconos" -f @($tray.icons).Count)
} catch { Check 'bandeja' $false "$_" } finally { if ($null -ne $notify) { $notify.Dispose() } }
Check 'bandeja-sigue-vivo' (-not $app.HasExited) ''
if (-not $app.HasExited) { Stop-Process -Id $app.Id -Force }
Start-Sleep -Seconds 2
$code = RunCli 'restore-2' @('--restore')
Check 'restore-tras-bandeja' ($code -eq 0) ''

# --- 6. Coste de la medición en segundo plano -------------------------------------------------
$code = RunCli 'bench' @('--bench')
$bench = $null
try { $bench = Get-Content (Join-Path $Out 'bench.json') -Raw | ConvertFrom-Json } catch {}
Check 'coste-medicion' ($code -eq 0 -and $null -ne $bench -and $bench.ok) ("normal: {0} ms/s ({1} % de un núcleo) · juego lento: {2} ms/s · pausa: {3} ms/s · GPU: contadores={4}, lectura={5}" -f `
    $bench.per_second.normal.ms_per_second, $bench.per_second.normal.percent_of_one_core, $bench.per_second.game_slow_10s.ms_per_second, `
    $bench.per_second.game_paused.ms_per_second, $bench.each.gpu.counters, $bench.each.gpu.reading)

# --- 7. Barra frente a la pantalla completa y modo juego, con un "juego" de verdad -------------
# Un programa propio a pantalla completa y "siempre encima", con acceso directo en el menú Inicio
# y movido a la categoría Juegos: LightDesktop tiene que reconocerlo y bajar el ritmo de medición.
# La barra, por defecto, se esconde detrás y sale al llevar el ratón al borde; con la opción
# "siempre encima" se queda por delante.
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ZOrder {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(IntPtr cls, string title);
    [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint cmd);
    [DllImport("user32.dll")] public static extern IntPtr GetTopWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr h, int index);
    public static int Index(IntPtr target) {
        int i = 0;
        for (IntPtr h = GetTopWindow(IntPtr.Zero); h != IntPtr.Zero; h = GetWindow(h, 2)) { if (h == target) return i; i++; }
        return -1;
    }
    public static bool Topmost(IntPtr h) { return (GetWindowLongW(h, -20) & 0x8) != 0; }

    [StructLayout(LayoutKind.Sequential)] public struct CURSORINFO { public int cbSize; public int flags; public IntPtr hCursor; public int x; public int y; }
    [DllImport("user32.dll")] public static extern bool GetCursorInfo(ref CURSORINFO info);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
    // Coloca el cursor y lo menea un píxel, como haría un ratón de verdad.
    public static void MoveMouse(int x, int y) {
        SetCursorPos(x, y);
        mouse_event(1, 1, 0, 0, UIntPtr.Zero);
        mouse_event(1, -1, 0, 0, UIntPtr.Zero);
    }
    public static string Cursor() {
        var c = new CURSORINFO(); c.cbSize = Marshal.SizeOf(typeof(CURSORINFO));
        GetCursorInfo(ref c);
        return "cursor en " + c.x + "," + c.y + (c.flags == 1 ? ", visible" : ", indicadores " + c.flags);
    }
}
"@
function CpuSeconds($process, [int]$seconds) {
    $process.Refresh(); $before = $process.TotalProcessorTime.TotalSeconds
    Start-Sleep -Seconds $seconds
    $process.Refresh(); return [math]::Round($process.TotalProcessorTime.TotalSeconds - $before, 3)
}
$gameTitle = 'Juego de prueba CI'
$gameDir = Join-Path $Out 'juego'
$gameExe = Join-Path $gameDir 'JuegoCI.exe'
$link = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\$gameTitle.lnk"
$game = $null
$app = $null
try {
    New-Item -ItemType Directory -Force $gameDir | Out-Null
    $source = Join-Path $gameDir 'juego.cs'
    @"
using System; using System.Drawing; using System.Windows.Forms;
static class Program {
    [STAThread] static void Main() {
        var form = new Form { Text = "$gameTitle", FormBorderStyle = FormBorderStyle.None, StartPosition = FormStartPosition.Manual,
            Bounds = Screen.PrimaryScreen.Bounds, TopMost = true, BackColor = Color.FromArgb(34, 22, 64) };
        form.Controls.Add(new Label { Text = "JUEGO DE PRUEBA: pantalla completa y siempre encima", ForeColor = Color.White, AutoSize = true,
            Font = new Font("Segoe UI", 26), Location = new Point(80, 240) });
        Application.Run(form);
    }
}
"@ | Set-Content $source -Encoding utf8
    $csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    & $csc /nologo /target:winexe "/out:$gameExe" /r:System.Windows.Forms.dll /r:System.Drawing.dll $source | Out-String | Write-Host
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($link)
    $shortcut.TargetPath = $gameExe
    $shortcut.Save()

    RunCli 'scan-juego' @('--scan') | Out-Null
    $entry = (Get-Content (Join-Path $Out 'scan-juego.json') -Raw | ConvertFrom-Json).apps | Where-Object { $_.name -eq $gameTitle } | Select-Object -First 1
    Check 'juego-en-catalogo' ($null -ne $entry) ("id: {0}, categoría automática: {1}, destino: {2}" -f $entry.id, $entry.category, $entry.target)

    $configPath = Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json'
    $config = @{ first_run_done = $true; apps = @{ overrides = @{ "$($entry.id)" = 'games' } }; performance = @{ game_mode = 'slow'; game_interval_secs = 5 } }
    $config | ConvertTo-Json -Depth 5 | Set-Content $configPath -Encoding utf8
    $app = Start-Process -FilePath $Exe -PassThru
    Start-Sleep -Seconds 14
    $before = (Api 'Get' '/api/state').system
    Check 'sin-juego' ($null -eq $before.game -and $before.sampling.mode -eq 'live') ("ritmo: {0}, GPU: {1}" -f $before.sampling.mode, ($before.gpu | ConvertTo-Json -Compress))
    $bar = [ZOrder]::FindWindowW([IntPtr]::Zero, 'LightDesktop Bar')
    $cpuIdle = CpuSeconds $app 10

    $game = Start-Process -FilePath $gameExe -PassThru
    Start-Sleep -Seconds 6
    $during = (Api 'Get' '/api/state').system
    Check 'juego-detectado' ($during.game.name -eq $gameTitle) ("juego: {0}, delante: {1}" -f $during.game.name, $during.game.foreground)
    Check 'juego-ritmo-lento' ($during.sampling.mode -eq 'slow' -and $during.sampling.every_secs -eq 5) ($during.sampling | ConvertTo-Json -Compress)
    $window = [ZOrder]::FindWindowW([IntPtr]::Zero, $gameTitle)
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $midX = [int]($screen.Width / 2); $midY = [int]($screen.Height / 2)

    # Por defecto: la barra se esconde detrás del juego y sale con el ratón en el borde de arriba.
    [ZOrder]::MoveMouse($midX, $midY)
    Start-Sleep -Seconds 3
    $barAt = [ZOrder]::Index($bar); $gameAt = [ZOrder]::Index($window)
    Check 'barra-escondida-tras-pantalla-completa' ($barAt -ge 0 -and $gameAt -ge 0 -and $barAt -gt $gameAt -and -not [ZOrder]::Topmost($bar)) ("barra en {0}, juego en {1} (0 = arriba del todo); {2}" -f $barAt, $gameAt, [ZOrder]::Cursor())
    Shot '8-barra-escondida'
    [ZOrder]::MoveMouse($midX, 0)
    Start-Sleep -Milliseconds 1500
    $barAt = [ZOrder]::Index($bar); $gameAt = [ZOrder]::Index($window)
    Check 'barra-aparece-con-el-raton' ($barAt -ge 0 -and $barAt -lt $gameAt -and [ZOrder]::Topmost($bar)) ("barra en {0}, juego en {1}; {2}" -f $barAt, $gameAt, [ZOrder]::Cursor())
    Shot '8-barra-aparece-con-raton'
    Start-Sleep -Seconds 3
    $barAt = [ZOrder]::Index($bar); $gameAt = [ZOrder]::Index($window)
    Check 'barra-aguanta-con-el-raton-encima' ($barAt -ge 0 -and $barAt -lt $gameAt) ("barra en {0}, juego en {1}" -f $barAt, $gameAt)
    [ZOrder]::MoveMouse($midX, $midY)
    Start-Sleep -Seconds 3
    $barAt = [ZOrder]::Index($bar); $gameAt = [ZOrder]::Index($window)
    Check 'barra-se-esconde-al-apartar-el-raton' ($barAt -gt $gameAt -and -not [ZOrder]::Topmost($bar)) ("barra en {0}, juego en {1}; {2}" -f $barAt, $gameAt, [ZOrder]::Cursor())
    $cpuGame = CpuSeconds $app 10

    # Con "siempre encima": la barra no cede ni ante una ventana a pantalla completa y siempre-encima.
    Stop-Process -Id $app.Id -Force
    Start-Sleep -Seconds 2
    $config.bar = @{ on_fullscreen = 'on_top' }
    $config | ConvertTo-Json -Depth 5 | Set-Content $configPath -Encoding utf8
    $app = Start-Process -FilePath $Exe -PassThru
    Start-Sleep -Seconds 14
    $bar = [ZOrder]::FindWindowW([IntPtr]::Zero, 'LightDesktop Bar')
    $barAt = [ZOrder]::Index($bar); $gameAt = [ZOrder]::Index($window)
    Check 'barra-sobre-pantalla-completa' ($barAt -ge 0 -and $gameAt -ge 0 -and $barAt -lt $gameAt -and [ZOrder]::Topmost($bar)) ("barra en {0}, juego en {1} (0 = arriba del todo), juego siempre-encima: {2}" -f $barAt, $gameAt, [ZOrder]::Topmost($window))
    Shot '8-barra-sobre-juego'
    Start-Sleep -Seconds 8
    $barAt = [ZOrder]::Index($bar); $gameAt = [ZOrder]::Index($window)
    Check 'barra-sigue-encima' ($barAt -ge 0 -and $barAt -lt $gameAt) ("barra en {0}, juego en {1}" -f $barAt, $gameAt)
    Stop-Process -Id $game.Id -Force; $game = $null
    Start-Sleep -Seconds 4
    $after = (Api 'Get' '/api/state').system
    Check 'juego-cerrado' ($null -eq $after.game -and $after.sampling.mode -eq 'live') ("ritmo: {0}" -f $after.sampling.mode)

    # Informativo: el runner dibuja por software (sin GPU), así que la parte de dibujo sale muy por encima de un PC real.
    [ordered]@{
        segundos_medidos = 10
        cpu_segundos_sin_juego = $cpuIdle; cpu_segundos_con_juego = $cpuGame
        porcentaje_de_un_nucleo_sin_juego = [math]::Round($cpuIdle * 10, 1); porcentaje_de_un_nucleo_con_juego = [math]::Round($cpuGame * 10, 1)
        memoria_mb = [math]::Round((Get-Process -Id $app.Id).WorkingSet64 / 1MB, 1)
        nota = 'Proceso completo (dibujo incluido) en una máquina virtual sin GPU: sirve para comparar los dos modos, no como cifra absoluta.'
    } | ConvertTo-Json | Set-Content (Join-Path $Out 'consumo.json')
    Write-Host ("Consumo del proceso en 10 s: sin juego {0} s de CPU, con juego {1} s" -f $cpuIdle, $cpuGame)
} catch { Check 'modo-juego' $false "$_" } finally {
    if ($null -ne $game -and -not $game.HasExited) { Stop-Process -Id $game.Id -Force }
    if ($null -ne $app -and -not $app.HasExited) { Stop-Process -Id $app.Id -Force }
    Remove-Item $link -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $gameDir -ErrorAction SilentlyContinue
}
Start-Sleep -Seconds 2
$code = RunCli 'restore-3' @('--restore')
Check 'restore-tras-juego' ($code -eq 0) ''

# --- 8. Estilos visuales: una captura de cada uno ---------------------------------------------
foreach ($style in 'glass', 'graphite') {
    @{ first_run_done = $true; style = $style } | ConvertTo-Json | Set-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Encoding utf8
    $app = Start-Process -FilePath $Exe -ArgumentList '--demo' -PassThru
    Start-Sleep -Seconds 12
    Shot "9-estilo-$style-escritorio"
    try { Api 'Post' '/api/open' @{ tab = 'director' } | Out-Null } catch { Write-Host "No se pudo abrir el Director: $_" }
    Start-Sleep -Seconds 3
    Shot "9-estilo-$style-director"
    Check "estilo-$style" (-not $app.HasExited) 'sigue vivo tras dibujar escritorio y Director'
    if (-not $app.HasExited) { Stop-Process -Id $app.Id -Force }
    Start-Sleep -Seconds 2
    RunCli "restore-estilo-$style" @('--restore') | Out-Null
}

# --- 9. Actualización automática ---------------------------------------------------------------
# Sobre una copia del programa, nunca sobre el recién compilado. Primero contra GitHub de verdad
# (solo consultar) y luego contra un GitHub de mentira en este equipo, que sí "publica" una versión.
$upd = Join-Path $Out 'actualizacion'
New-Item -ItemType Directory -Force $upd | Out-Null
$updExe = Join-Path $upd 'LightDesktop.exe'
$newExe = Join-Path $upd 'version-nueva.bin'
$updLog = Join-Path $Out 'actualizacion-peticiones.txt'
Copy-Item $Exe $updExe -Force
# La "versión nueva" es el mismo programa con una marca al final: funciona igual y se distingue.
Copy-Item $Exe $newExe -Force
$mark = [Text.Encoding]::ASCII.GetBytes('LIGHTDESKTOP-VERSION-DE-PRUEBA')
$stream = [IO.File]::Open($newExe, 'Append'); $stream.Write($mark, 0, $mark.Length); $stream.Close()
function Sha([string]$path) { if (Test-Path $path) { (Get-FileHash -Algorithm SHA256 $path).Hash.ToLower() } else { '' } }
$oldSha = Sha $updExe
$newSha = Sha $newExe

function RunUpd([string]$name, [string[]]$Arguments, [string]$stdin = $null) {
    $file = Join-Path $Out "$name.json"
    $inFile = Join-Path $Out "$name.in"
    if ($null -ne $stdin) { Set-Content -Path $inFile -Value $stdin -NoNewline -Encoding ascii } else { Set-Content -Path $inFile -Value '' -NoNewline }
    $p = Start-Process -FilePath $updExe -ArgumentList $Arguments -NoNewWindow -Wait -PassThru `
        -RedirectStandardInput $inFile -RedirectStandardOutput $file -RedirectStandardError (Join-Path $Out "$name.err")
    Remove-Item $inFile -ErrorAction SilentlyContinue
    $json = $null
    try { $json = Get-Content $file -Raw | ConvertFrom-Json } catch {}
    return @{ code = $p.ExitCode; json = $json; raw = (Get-Content $file -Raw -ErrorAction SilentlyContinue) }
}
# Las peticiones que ha recibido el GitHub de prueba desde la línea $from (el registro no se puede
# borrar mientras el servidor lo tiene abierto).
function Requests([int]$from = 0) { @(Get-Content $updLog -ErrorAction SilentlyContinue | Select-Object -Skip $from) }
function UpdState($r) { if ($null -ne $r.json) { "estado $($r.json.state), última $($r.json.latest), error '$($r.json.error)', salida $($r.code)" } else { "sin respuesta legible, salida $($r.code): $($r.raw)" } }
function FakeGitHub([int]$port, [string]$mode = '', [string]$program = $newExe, [string]$tag = 'v99.0.0') {
    $python = (Get-Command python -ErrorAction SilentlyContinue).Source
    if (-not $python) { throw 'no hay python para el GitHub de prueba' }
    $script = Join-Path $PSScriptRoot 'fake_github.py'
    $list = @($script, "$port", $tag, $program, $updLog)
    if ($mode) { $list += $mode }
    $server = Start-Process -FilePath $python -ArgumentList $list -PassThru -WindowStyle Hidden
    foreach ($i in 1..40) {
        try { Invoke-WebRequest -Uri "http://127.0.0.1:$port/" -TimeoutSec 2 -SkipHttpErrorCheck | Out-Null; break } catch { Start-Sleep -Milliseconds 250 }
    }
    return $server
}

$server = $null
$app = $null
try {
    # a) GitHub de verdad, con la credencial de esta ejecución (no se escribe en ningún sitio).
    if ($realToken) {
        $env:LIGHTDESKTOP_GITHUB_TOKEN = $realToken
        $r = RunUpd 'actualizacion-github' @('--update-check')
        $env:LIGHTDESKTOP_GITHUB_TOKEN = $null
        Check 'actualizacion-consulta-github' ($r.code -eq 0 -and $null -ne $r.json -and @('up_to_date', 'available') -contains $r.json.state) (UpdState $r)
    } else {
        Write-Host 'Sin credencial de GitHub en esta ejecución: no se consulta el GitHub de verdad.'
    }

    # De aquí en adelante, todo contra este equipo y con una credencial inventada.
    $env:LIGHTDESKTOP_GITHUB_TOKEN = $null
    $env:LIGHTDESKTOP_UPDATE_API = 'http://127.0.0.1:47931'

    # b) El token guardado en el Administrador de credenciales se usa, y se puede borrar.
    $server = FakeGitHub 47931
    $saved = RunUpd 'actualizacion-token' @('--update-token') 'token-inventado-de-ci'
    $r = RunUpd 'actualizacion-ver' @('--update-check')
    $withToken = @(Requests | Where-Object { $_ -like '/repos/*' -and $_ -like '*auth=True' }).Count
    Check 'actualizacion-token-guardado' ($saved.code -eq 0 -and $withToken -ge 1) "guardar: salida $($saved.code) · consultas con credencial: $withToken"
    Check 'actualizacion-detecta-version' ($r.code -eq 0 -and $r.json.state -eq 'available' -and $r.json.latest -eq '99.0.0' -and (Sha $updExe) -eq $oldSha) ((UpdState $r) + ' · el programa no se ha tocado: ' + ((Sha $updExe) -eq $oldSha))
    $cleared = RunUpd 'actualizacion-token-borrado' @('--update-token') ''
    $seen = (Requests).Count
    RunUpd 'actualizacion-sin-token' @('--update-check') | Out-Null
    $withToken = @(Requests $seen | Where-Object { $_ -like '*auth=True' }).Count
    Check 'actualizacion-token-borrado' ($cleared.code -eq 0 -and $withToken -eq 0) "borrar: salida $($cleared.code) · consultas con credencial después: $withToken"
    Stop-Process -Id $server.Id -Force; $server = $null
    $env:LIGHTDESKTOP_GITHUB_TOKEN = 'token-inventado-de-ci'

    # c) Una descarga que no coincide con su suma no se instala.
    $server = FakeGitHub 47932 'bad'
    $env:LIGHTDESKTOP_UPDATE_API = 'http://127.0.0.1:47932'
    $r = RunUpd 'actualizacion-suma-mala' @('--update-install')
    Check 'actualizacion-rechaza-suma-mala' ($r.code -ne 0 -and $r.json.state -eq 'failed' -and (Sha $updExe) -eq $oldSha) ((UpdState $r) + ' · el programa no se ha tocado: ' + ((Sha $updExe) -eq $oldSha))
    Stop-Process -Id $server.Id -Force; $server = $null

    # d) En marcha: la encuentra sola, la baja, la comprueba y la deja instalada.
    $seen = (Requests).Count
    $server = FakeGitHub 47933
    $env:LIGHTDESKTOP_UPDATE_API = 'http://127.0.0.1:47933'
    $app = Start-Process -FilePath $updExe -ArgumentList '--demo' -PassThru
    $state = $null
    foreach ($i in 1..45) {
        Start-Sleep -Seconds 2
        try { $state = (Api 'Get' '/api/state').update } catch {}
        if ($null -ne $state -and @('ready', 'failed') -contains $state.state) { break }
    }
    $requests = @(Requests $seen)
    $leaks = @($requests | Where-Object { $_ -like '/blob/*' -and $_ -like '*auth=True' }).Count
    $authed = @($requests | Where-Object { $_ -like '/repos/*' -and $_ -like '*auth=True' }).Count
    Check 'actualizacion-se-instala-sola' ($null -ne $state -and $state.state -eq 'ready' -and (Sha $updExe) -eq $newSha -and (Sha "$updExe.old") -eq $oldSha) "estado $($state.state), última $($state.latest), error '$($state.error)' · el programa es el nuevo: $((Sha $updExe) -eq $newSha) · el anterior queda al lado: $((Sha "$updExe.old") -eq $oldSha)"
    Check 'actualizacion-credencial-solo-a-la-api' ($authed -ge 1 -and $leaks -eq 0) "peticiones: $($requests.Count) · a la API con credencial: $authed · al almacén con credencial: $leaks"
    try { Api 'Post' '/api/open' @{ tab = 'settings' } | Out-Null } catch {}
    Start-Sleep -Seconds 3
    Shot '12-actualizacion-instalada'

    # Sale otra versión antes de haber reiniciado: el .old está en uso (es el programa en marcha)
    # y Windows no deja pisarlo, pero se tiene que poder instalar igual.
    Stop-Process -Id $server.Id -Force; $server = $null
    $thirdExe = Join-Path $upd 'version-tercera.bin'
    Copy-Item $newExe $thirdExe -Force
    $stream = [IO.File]::Open($thirdExe, 'Append'); $stream.Write($mark, 0, $mark.Length); $stream.Close()
    $newSha = Sha $thirdExe
    $server = FakeGitHub 47933 '' $thirdExe 'v100.0.0'
    Api 'Post' '/api/update' @{ action = 'install' } | Out-Null
    foreach ($i in 1..20) {
        Start-Sleep -Seconds 1
        try { $state = (Api 'Get' '/api/state').update } catch {}
        if ($state.state -eq 'failed' -or ($state.state -eq 'ready' -and $state.latest -eq '100.0.0')) { break }
    }
    Check 'actualizacion-segunda-sin-reiniciar' ($state.state -eq 'ready' -and $state.latest -eq '100.0.0' -and (Sha $updExe) -eq $newSha -and (Sha "$updExe.old") -eq $oldSha) ("estado $($state.state), última $($state.latest), error '$($state.error)' · el programa es el nuevo: " + ((Sha $updExe) -eq $newSha))

    # Y si la siguiente comprobación falla (sin red), se sigue pudiendo reiniciar para usarla.
    Stop-Process -Id $server.Id -Force; $server = $null
    $before = $state.checked
    Api 'Post' '/api/update' @{ action = 'check' } | Out-Null
    foreach ($i in 1..40) {
        Start-Sleep -Seconds 1
        try { $state = (Api 'Get' '/api/state').update } catch {}
        if ($null -ne $state.checked -and $state.checked -ne $before) { break }
    }
    Check 'actualizacion-sigue-lista-sin-red' ($state.checked -ne $before -and $state.state -eq 'ready' -and $state.latest -eq '100.0.0') "estado $($state.state), última $($state.latest)"

    # e) Reiniciar para usarla: arranca la nueva, se cierra la anterior y se limpia lo que sobra.
    $oldPid = $app.Id
    try { Api 'Post' '/api/update' @{ action = 'restart' } | Out-Null } catch { Write-Host "Reinicio: $_" }
    $gone = $app.WaitForExit(30000)
    $newPid = 0
    foreach ($i in 1..30) {
        Start-Sleep -Seconds 2
        try {
            $runtime = Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'runtime.json') -Raw | ConvertFrom-Json
            if ($runtime.pid -ne $oldPid -and (Api 'Get' '/health')) { $newPid = [int]$runtime.pid; break }
        } catch {}
    }
    $newPath = ''
    try { $newPath = (Get-Process -Id $newPid -ErrorAction Stop).Path } catch {}
    # La anterior se guarda hasta que la nueva lleva un rato en marcha.
    foreach ($i in 1..60) { if (-not (Test-Path "$updExe.old*") -and -not (Test-Path "$updExe.trial")) { break }; Start-Sleep -Seconds 1 }
    Start-Sleep -Seconds 2
    $instances = @(Get-Process -Name LightDesktop -ErrorAction SilentlyContinue).Count
    Check 'actualizacion-reinicia' ($gone -and $newPid -ne 0 -and $newPath -eq $updExe -and $instances -eq 1) "proceso $oldPid -> $newPid · el anterior se cerró: $gone · instancias: $instances · programa: $newPath"
    Check 'actualizacion-limpia-la-anterior' (-not (Test-Path "$updExe.old*") -and (Sha $updExe) -eq $newSha) "queda algún .old: $(Test-Path "$updExe.old*") · sigue siendo el nuevo: $((Sha $updExe) -eq $newSha)"
    Shot '12-actualizacion-reiniciada'
} catch { Check 'actualizacion' $false "$_" } finally {
    if ($null -ne $server -and -not $server.HasExited) { Stop-Process -Id $server.Id -Force }
    Get-Process -Name LightDesktop -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $updExe } | Stop-Process -Force
    $env:LIGHTDESKTOP_UPDATE_API = $null
    $env:LIGHTDESKTOP_GITHUB_TOKEN = $null
    try { Set-Content -Path (Join-Path $Out 'vacio.in') -Value '' -NoNewline; Start-Process -FilePath $Exe -ArgumentList '--update-token' -NoNewWindow -Wait -RedirectStandardInput (Join-Path $Out 'vacio.in') -RedirectStandardOutput (Join-Path $Out 'vacio.out') | Out-Null } catch {}
    Remove-Item (Join-Path $Out 'vacio.in'), (Join-Path $Out 'vacio.out') -ErrorAction SilentlyContinue
    # El programa de prueba pesa lo que el de verdad: no hace falta en el informe.
    Remove-Item -Recurse -Force $upd -ErrorAction SilentlyContinue
}
Start-Sleep -Seconds 2
RunCli 'restore-actualizacion' @('--restore') | Out-Null

# --- 9 bis. Another's Toolbox (Emi Toolkit) incluido ------------------------------------------
# Solo se abre y se lee: aquí no se pulsa nada que cambie Windows.
$tkDir = Join-Path $env:ProgramFiles 'LightDesktop\Toolkit'
function TkStatus([string]$name, [string]$option = '--toolkit-status') {
    $code = RunCli $name @($option)
    $json = $null
    try { $json = Get-Content (Join-Path $Out "$name.json") -Raw | ConvertFrom-Json } catch {}
    return @{ code = $code; status = "$($json.status)"; elevated = [bool]$json.elevated; version = "$($json.version)" }
}
# Quién, además de los administradores y el sistema, podría cambiar esos archivos.
function TkWriters([string[]]$also = @()) {
    $trusted = @('S-1-5-18', 'S-1-5-32-544') + $also
    $write = 0x2 -bor 0x4 -bor 0x10 -bor 0x40 -bor 0x100 -bor 0x10000 -bor 0x40000 -bor 0x80000 -bor 0x10000000 -bor 0x40000000
    foreach ($item in @(Get-Item -LiteralPath $tkDir) + @(Get-ChildItem -LiteralPath $tkDir -Recurse -Force)) {
        $acl = Get-Acl -LiteralPath $item.FullName
        $owner = $acl.GetOwner([Security.Principal.SecurityIdentifier]).Value
        if ($trusted -notcontains $owner) { "$($item.Name): dueño $owner" }
        foreach ($rule in $acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])) {
            if ($rule.AccessControlType -eq 'Allow' -and $trusted -notcontains $rule.IdentityReference.Value -and ([int64]$rule.FileSystemRights -band $write)) { "$($item.Name): escribe $($rule.IdentityReference.Value)" }
        }
    }
}
try {
    $before = TkStatus 'toolkit-antes'
    $installed = TkStatus 'toolkit-instalar' '--toolkit-install'
    Check 'toolkit-instala' ($before.status -eq 'missing' -and $installed.code -eq 0 -and $installed.status -eq 'ready') "antes: $($before.status) · después: $($installed.status) · versión $($installed.version)"
    $writers = @(TkWriters)
    Check 'toolkit-carpeta-protegida' ((Test-Path $tkDir) -and $writers.Count -eq 0) $(if ($writers.Count) { ($writers | Select-Object -First 5) -join '; ' } else { "solo administradores, $(@(Get-ChildItem $tkDir -Recurse -File).Count) archivos" })

    # Si la copia no es la que lleva el programa, al abrirlo se rehace.
    Add-Content -LiteralPath (Join-Path $tkDir 'Modules\EmiCore.psm1') -Value '# cambiado'
    $changed = TkStatus 'toolkit-cambiado'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $tk = Start-Process -FilePath $Exe -ArgumentList '--toolkit' -PassThru
    $tkWindow = $null
    while (-not $tkWindow -and $clock.Elapsed.TotalSeconds -lt 90) {
        Start-Sleep -Milliseconds 500
        $tkWindow = Get-Process powershell -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -like "Another's Toolbox*" } | Select-Object -First 1
    }
    $seconds = [math]::Round($clock.Elapsed.TotalSeconds, 1)
    $after = TkStatus 'toolkit-despues'
    Check 'toolkit-rehace-la-copia' ($changed.status -eq 'outdated' -and $after.status -eq 'ready') "cambiada: $($changed.status) · al abrir: $($after.status)"
    # Con otro título es su aviso de que la carpeta no está protegida, y se queda ahí parado.
    Check 'toolkit-se-abre' ($null -ne $tkWindow -and $tkWindow.MainWindowTitle -notmatch 'protegida') $(if ($tkWindow) { "«$($tkWindow.MainWindowTitle)» en $seconds s" } else { "sin ventana en $seconds s" })

    # «Inicio» se rellena en segundo plano; con el fallo de la línea 793 se quedaba vacío.
    $texts = @()
    if ($tkWindow) {
        Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
        $wait = [Diagnostics.Stopwatch]::StartNew()
        do {
            Start-Sleep -Seconds 2
            $root = [System.Windows.Automation.AutomationElement]::FromHandle($tkWindow.MainWindowHandle)
            $texts = @($root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object { $_.Current.Name } | Where-Object { $_ })
        } until (($texts -match 'Ejecutando como administrador|SIN administrador') -or $wait.Elapsed.TotalSeconds -gt 60)
        $texts | Set-Content (Join-Path $Out 'toolkit-textos.txt') -Encoding utf8
        Shot '13-toolkit'
    }
    $log = Get-ChildItem (Join-Path $env:ProgramData 'EmiToolkit') -Filter 'EmiToolkit_*.log' -ErrorAction SilentlyContinue | Select-Object -Last 1
    if ($log) { Copy-Item $log.FullName (Join-Path $Out 'toolkit.log') }
    $errors = @()
    if ($log) { $errors = @(Select-String -Path (Join-Path $Out 'toolkit.log') -Pattern 'Error al (refrescar|consultar)') }
    $filled = [bool]($texts -match 'Ejecutando como administrador') -and [bool]($texts -match 'cambios registrados')
    Check 'toolkit-inicio-relleno' ($filled -and $errors.Count -eq 0) "textos: $($texts.Count) · como administrador: $([bool]($texts -match 'Ejecutando como administrador')) · errores en su historial: $($errors.Count)"
    if ($tkWindow) { [void]$tkWindow.CloseMainWindow(); if (-not $tkWindow.WaitForExit(10000)) { Stop-Process -Id $tkWindow.Id -Force } }

    $removed = TkStatus 'toolkit-quitar' '--toolkit-remove'
    Check 'toolkit-se-quita' ($removed.code -eq 0 -and $removed.status -eq 'missing' -and -not (Test-Path $tkDir) -and (Test-Path (Join-Path $env:ProgramData 'EmiToolkit'))) "carpeta: $(Test-Path $tkDir) · su historial se conserva: $(Test-Path (Join-Path $env:ProgramData 'EmiToolkit'))"
} catch { Check 'toolkit-se-abre' $false "$_" } finally {
    if ($tkWindow -and -not $tkWindow.HasExited) { Stop-Process -Id $tkWindow.Id -Force }
}

# --- 9 ter. Pestaña «Optimizar» ------------------------------------------------------------------
# Leer no cambia nada. Se aplica un solo ajuste, inofensivo, y se deshace: esta máquina se tira
# al acabar, pero lo que se comprueba es que el equipo queda como estaba.
$endTask = 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings'
function EndTaskValue { (Get-ItemProperty -LiteralPath $endTask -Name 'TaskbarEndTask' -ErrorAction SilentlyContinue).TaskbarEndTask }
function Optimize([string]$name, [string]$plan = '') {
    $arguments = if ($plan) { @('--optimize-apply', ('"' + $plan.Replace('"', '\"') + '"')) } else { @('--optimize-read') }
    [void](RunCli $name $arguments)
    try { Get-Content (Join-Path $Out "$name.json") -Raw -Encoding utf8 | ConvertFrom-Json } catch { [pscustomobject]@{ ok = $false; error = 'sin respuesta' } }
}
function OptimizeState($report, [string]$id) { "$(@($report.sections.PSObject.Properties | ForEach-Object { $_.Value } | Where-Object { $_.id -eq $id })[0].state)" }
try {
    if ($null -ne (EndTaskValue)) { Remove-ItemProperty -LiteralPath $endTask -Name 'TaskbarEndTask' }
    $journal = Join-Path $env:ProgramData 'EmiToolkit'
    $journalBefore = @(Get-ChildItem $journal -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Name) $($_.Length)" }) -join '|'
    $read = Optimize 'optimizar-leer'
    $counts = @($read.sections.PSObject.Properties | ForEach-Object { "$($_.Name) $(@($_.Value).Count)" })
    $journalAfter = @(Get-ChildItem $journal -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Name) $($_.Length)" }) -join '|'
    Check 'optimizar-lee' ($read.ok -and @($read.errors).Count -eq 0 -and @($read.sections.Limpieza).Count -gt 5 -and @($read.sections.Windows).Count -gt 20) "$($counts -join ' · ') · $($read.ms) ms · errores: $(@($read.errors) -join '; ') $($read.error)"
    Check 'optimizar-leer-no-cambia' ((OptimizeState $read 'ShowEndTask') -eq 'Pending' -and $null -eq (EndTaskValue) -and $journalBefore -eq $journalAfter) "ajuste: $(OptimizeState $read 'ShowEndTask') · valor: $(EndTaskValue) · historial igual: $($journalBefore -eq $journalAfter)"

    $apply = Optimize 'optimizar-aplicar' '{"tweaks":["ShowEndTask","NoExiste"]}'
    $value = EndTaskValue
    $done = Optimize 'optimizar-hecho'
    $entry = @($done.history)[0]
    Check 'optimizar-aplica' ($apply.ok -and $apply.steps -eq 1 -and $apply.changes -eq 1 -and $value -eq 1 -and (OptimizeState $done 'ShowEndTask') -eq 'Done') "pasos: $($apply.steps) · cambios: $($apply.changes) · valor: $value · ahora: $(OptimizeState $done 'ShowEndTask') · $($apply.error)"
    $stateDir = Join-Path $env:ProgramFiles 'LightDesktop\Estado'
    $tkDir = $stateDir
    # Hereda los permisos de Archivos de programa, que incluyen al instalador de Windows y al
    # dueño de cada archivo; los dueños se comprueban aparte y solo pueden ser administradores.
    $writers = @(TkWriters 'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464', 'S-1-3-0')
    Check 'optimizar-estado-protegido' ((Test-Path (Join-Path $stateDir 'historial.json')) -and $writers.Count -eq 0) $(if ($writers.Count) { ($writers | Select-Object -First 4) -join '; ' } else { 'solo escriben los administradores' })

    $undo = Optimize 'optimizar-deshacer' ('{"undo":["' + (@($entry.keys) -join '","') + '"]}')
    $again = Optimize 'optimizar-deshecho'
    Check 'optimizar-deshace' ("$($entry.name)" -match 'Finalizar tarea' -and $undo.ok -and $undo.changes -eq 1 -and $null -eq (EndTaskValue) -and (OptimizeState $again 'ShowEndTask') -eq 'Pending') "historial: $($entry.name) · deshechos: $($undo.changes) · valor: $(EndTaskValue) · ahora: $(OptimizeState $again 'ShowEndTask') · $($undo.error)"

    # Y la pestaña, con lo que haya en este equipo.
    @{ first_run_done = $true } | ConvertTo-Json | Set-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Encoding utf8
    $app = Start-Process -FilePath $Exe -ArgumentList '--demo' -PassThru
    Start-Sleep -Seconds 10
    Api 'Post' '/api/open' @{ tab = 'optimize' } | Out-Null
    Start-Sleep -Seconds ([math]::Min(60, 25 + [int]($read.ms / 1000)))
    Shot '14-optimizar'
    Check 'optimizar-pestana' (-not $app.HasExited) 'sigue vivo con la pestaña abierta'
    if (-not $app.HasExited) { Stop-Process -Id $app.Id -Force }
    Start-Sleep -Seconds 2
    [void](RunCli 'restore-optimizar' @('--restore'))
} catch { Check 'optimizar-lee' $false "$_" } finally {
    if ($app -and -not $app.HasExited) { Stop-Process -Id $app.Id -Force }
}

# --- 10. Modo shell: LightDesktop sin Explorer --------------------------------------------------
# Se apunta como shell del usuario, se cierra Explorer y se arranca como lo haría Windows al
# iniciar sesión (userinit). Después se prueban la salida de emergencia y las caídas: tras una,
# LightDesktop vuelve (una sola instancia, la relance Windows o el guardián) y dos seguidas
# devuelven el mando a Explorer.
# No es un inicio de sesión real: no se pasa por la pantalla de inicio de sesión.
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ShellProbe {
    [DllImport("user32.dll")] public static extern IntPtr GetShellWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    public static int ShellPid() {
        IntPtr h = GetShellWindow();
        if (h == IntPtr.Zero) return 0;
        uint pid; GetWindowThreadProcessId(h, out pid); return (int)pid;
    }
    // Ctrl+Alt+Mayús+E
    public static void Emergency() {
        byte[] keys = { 0x11, 0x12, 0x10, 0x45 };
        foreach (byte k in keys) keybd_event(k, 0, 0, UIntPtr.Zero);
        Array.Reverse(keys);
        foreach (byte k in keys) keybd_event(k, 0, 2, UIntPtr.Zero);
    }
}
"@
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ShellFx {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct MINIMIZEDMETRICS { public int cbSize, iWidth, iHorzGap, iVertGap, iArrange; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool SystemParametersInfoW(uint action, uint param, ref RECT r, uint flags);
    [DllImport("user32.dll")] public static extern bool SystemParametersInfoW(uint action, uint param, ref MINIMIZEDMETRICS m, uint flags);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    public static int[] Rect(IntPtr h) { RECT r; GetWindowRect(h, out r); return new int[] { r.Left, r.Top, r.Right, r.Bottom }; }
    public static int[] WorkArea() { RECT r = new RECT(); SystemParametersInfoW(0x30, 0, ref r, 0); return new int[] { r.Left, r.Top, r.Right, r.Bottom }; }
    // ARW_HIDE (8): las ventanas minimizadas no dejan un rótulo en el escritorio.
    public static bool MinimizedHidden() {
        MINIMIZEDMETRICS m = new MINIMIZEDMETRICS(); m.cbSize = Marshal.SizeOf(typeof(MINIMIZEDMETRICS));
        SystemParametersInfoW(0x2B, (uint)m.cbSize, ref m, 0);
        return (m.iArrange & 8) != 0;
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string title);
    public static int PidOf(IntPtr h) { uint pid; GetWindowThreadProcessId(h, out pid); return (int)pid; }
    // PowerShell pasa una cadena vacía donde se le da un nulo: los nulos se ponen aquí.
    public static IntPtr ByTitle(string title) { return FindWindowW(null, title); }
    [DllImport("user32.dll", EntryPoint = "GetForegroundWindow")] public static extern IntPtr Foreground();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    public static IntPtr ByClass(string cls) { return FindWindowW(cls, null); }
    public static bool Visible(string title) { IntPtr h = FindWindowW(null, title); return h != IntPtr.Zero && IsWindowVisible(h); }
    // El cuadro de diálogo visible de un proceso (el de Ejecutar, por ejemplo).
    public static IntPtr DialogOf(int pid) {
        for (IntPtr h = FindWindowExW(IntPtr.Zero, IntPtr.Zero, "#32770", null); h != IntPtr.Zero; h = FindWindowExW(IntPtr.Zero, h, "#32770", null))
            if (PidOf(h) == pid && IsWindowVisible(h)) return h;
        return IntPtr.Zero;
    }
    public static IntPtr[] AllOf(string cls) {
        var all = new System.Collections.Generic.List<IntPtr>();
        for (IntPtr h = FindWindowExW(IntPtr.Zero, IntPtr.Zero, cls, null); h != IntPtr.Zero; h = FindWindowExW(IntPtr.Zero, h, cls, null)) if (IsWindowVisible(h)) all.Add(h);
        return all.ToArray();
    }
    public static void Close(IntPtr h) { PostMessageW(h, 0x10, IntPtr.Zero, IntPtr.Zero); }
    [StructLayout(LayoutKind.Sequential)] public struct FLASHWINFO { public uint cbSize; public IntPtr hwnd; public uint dwFlags, uCount, dwTimeout; }
    [DllImport("user32.dll")] public static extern bool FlashWindowEx(ref FLASHWINFO info);
    // Lo que hace un programa para pedir atención: su botón parpadea en la barra.
    public static void Flash(IntPtr h) {
        FLASHWINFO info = new FLASHWINFO(); info.cbSize = (uint)Marshal.SizeOf(typeof(FLASHWINFO));
        info.hwnd = h; info.dwFlags = 3; info.uCount = 6; info.dwTimeout = 0;
        FlashWindowEx(ref info);
    }
    // La tecla Windows sola (vk = 0) o con otra tecla.
    public static void Win(byte vk) {
        keybd_event(0x5B, 0, 0, UIntPtr.Zero);
        if (vk != 0) { System.Threading.Thread.Sleep(60); keybd_event(vk, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(60); keybd_event(vk, 0, 2, UIntPtr.Zero); }
        System.Threading.Thread.Sleep(80);
        keybd_event(0x5B, 0, 2, UIntPtr.Zero);
    }
    public static void Key(byte vk, bool up) { keybd_event(vk, 0, up ? 2u : 0u, UIntPtr.Zero); System.Threading.Thread.Sleep(60); }
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    // Arrastra desde un punto hasta otro, despacio y parándose al final, como una persona.
    public static void Drag(int x, int y, int tx, int ty) {
        SetCursorPos(x, y); System.Threading.Thread.Sleep(200);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(200);
        for (int i = 1; i <= 20; i++) { SetCursorPos(x + (tx - x) * i / 20, y + (ty - y) * i / 20); mouse_event(1, 0, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(25); }
        System.Threading.Thread.Sleep(700);
        mouse_event(4, 0, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(700);
    }
    public static void CtrlEsc() {
        keybd_event(0x11, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(40);
        keybd_event(0x1B, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(60);
        keybd_event(0x1B, 0, 2, UIntPtr.Zero); System.Threading.Thread.Sleep(40);
        keybd_event(0x11, 0, 2, UIntPtr.Zero);
    }
}
"@
# En otro proceso y con un tope: sin Explorer hay cosas que se quedan colgadas.
function Investigate([string]$label) {
    $p = Start-Process pwsh -ArgumentList "-NoProfile -STA -File `"$(Join-Path $PSScriptRoot 'fase2.ps1')`" -Label $label -Out `"$Out`" -WindowExe `"$windowExe`"" -NoNewWindow -PassThru
    if (-not $p.WaitForExit(420000)) { Stop-Process -Id $p.Id -Force; Write-Host "Investigación '$label' cortada a los 7 minutos" }
    Get-Process VentanaCI -ErrorAction SilentlyContinue | Stop-Process -Force
}
function LdProcesses() { @(Get-CimInstance Win32_Process -Filter "Name='LightDesktop.exe'" | Select-Object ProcessId, CommandLine) }
function ShellMains() { @(LdProcesses | Where-Object { $_.CommandLine -match '--shell(\s|$)' }) }
function ShellMain() { ShellMains | Select-Object -First 1 }
function ShellGuard() { LdProcesses | Where-Object { $_.CommandLine -match '--shell-guard' } | Select-Object -First 1 }
function ExplorerRunning() { $null -ne (Get-Process explorer -ErrorAction SilentlyContinue) }
function WaitFor([scriptblock]$condition, [int]$seconds) {
    for ($i = 0; $i -lt $seconds * 2; $i++) { if (& $condition) { return $true }; Start-Sleep -Milliseconds 500 }
    return $false
}
function UserShell() { (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon' -Name Shell -ErrorAction SilentlyContinue).Shell }
function CloseExplorer() {
    # Código de salida 1: el que Windows entiende como "no lo relances".
    & taskkill.exe /f /im explorer.exe 2>&1 | Out-Null
    Start-Sleep -Seconds 5
}
$installed = Join-Path $env:LOCALAPPDATA 'Programs\LightDesktop\LightDesktop.exe'
# Lo que relanza Windows no hereda LIGHTDESKTOP_DATA_DIR: usa la carpeta de datos normal.
$appData = Join-Path $env:APPDATA 'LightDesktop'
$appDataExisted = Test-Path $appData
# Una ventana corriente, con su propio bucle de mensajes, para maximizar y minimizar.
$windowTitle = 'Ventana de prueba CI'
$attentionTitle = 'Ventana CI que pide atencion'
$windowExe = Join-Path $Out 'VentanaCI.exe'
$windowSource = Join-Path $Out 'ventana.cs'
@"
using System; using System.Drawing; using System.Runtime.InteropServices; using System.Windows.Forms;
// Una ventana que se abre sin quitarle el primer plano a nadie, como un programa en segundo plano.
class Quiet : Form { protected override bool ShowWithoutActivation { get { return true; } } }
static class Program {
    [StructLayout(LayoutKind.Sequential)] struct FLASHWINFO { public uint cbSize; public IntPtr hwnd; public uint dwFlags, uCount, dwTimeout; }
    [DllImport("user32.dll")] static extern bool FlashWindowEx(ref FLASHWINFO info);
    [STAThread] static void Main(string[] args) {
        bool attention = args.Length > 0 && args[0] == "atencion";
        Form form = attention ? new Quiet() : new Form();
        form.Text = attention ? "$attentionTitle" : "$windowTitle";
        form.StartPosition = FormStartPosition.Manual;
        form.Bounds = attention ? new Rectangle(1080, 520, 520, 300) : new Rectangle(300, 200, 700, 420);
        form.BackColor = Color.FromArgb(24, 48, 64);
        if (args.Length > 0 && args[0] == "max") form.WindowState = FormWindowState.Maximized;
        if (attention) {
            // A los tres segundos pide atención ella misma, como hace un programa de mensajería:
            // su botón parpadea hasta que pasa a primer plano.
            var timer = new Timer { Interval = 3000 };
            timer.Tick += (s, e) => {
                timer.Stop();
                var info = new FLASHWINFO(); info.cbSize = (uint)Marshal.SizeOf(typeof(FLASHWINFO));
                info.hwnd = form.Handle; info.dwFlags = 15; info.uCount = 0; info.dwTimeout = 0;
                FlashWindowEx(ref info);
            };
            timer.Start();
        }
        Application.Run(form);
    }
}
"@ | Set-Content $windowSource -Encoding utf8
& (Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe') /nologo /target:winexe "/out:$windowExe" /r:System.Windows.Forms.dll /r:System.Drawing.dll $windowSource | Out-String | Write-Host
function TestWindow() { [ShellFx]::ByTitle($windowTitle) }
# Programas de inicio de mentira: cada uno deja un fichero al arrancar.
$startupOut = Join-Path $Out 'inicio'
$spacedDir = Join-Path $startupOut 'con espacios'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$runOnceKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\RunOnce'
$approvedKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$startupFile = Join-Path ([Environment]::GetFolderPath('Startup')) 'LD-CI-Carpeta.cmd'
$sessionMarker = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\$((Get-Process -Id $PID).SessionId)\StartupHasBeenRun"
function StartupRan([string]$name) { Test-Path (Join-Path $startupOut "$name.txt") }
try {
    @{ first_run_done = $true; mcp = @{ allow_launch = $true } } | ConvertTo-Json | Set-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Encoding utf8
    # El que arranca Windows usa la carpeta de datos normal: que tampoco empiece por la bienvenida.
    if (-not $appDataExisted) {
        New-Item -ItemType Directory -Force $appData | Out-Null
        @{ first_run_done = $true } | ConvertTo-Json | Set-Content (Join-Path $appData 'config.json') -Encoding utf8
    }
    $before = UserShell
    $code = RunCli 'shell-install' @('--shell-install')
    $command = UserShell
    Check 'shell-install' ($code -eq 0 -and $command -like '*LightDesktop.exe" --shell') ("antes: '{0}' · ahora: '{1}'" -f $before, $command)

    # Con Explorer en marcha, --shell no hace nada especial: no debe quitarle el sitio.
    $app = Start-Process -FilePath $installed -ArgumentList '--shell' -PassThru
    Start-Sleep -Seconds 10
    $state = Api 'Get' '/api/state'
    Check 'shell-respeta-a-explorer' ($state.shell.active -eq $false -and $null -eq (ShellGuard) -and [ShellProbe]::ShellPid() -ne $app.Id) ("activo: {0}, apuntado: {1}" -f $state.shell.active, $state.shell.installed)
    Stop-Process -Id $app.Id -Force
    Start-Sleep -Seconds 2
    RunCli 'restore-shell-0' @('--restore') | Out-Null

    # Lo mismo con Explorer y sin él (más abajo), para comparar. Solo anota datos.
    Investigate 'explorer'

    CloseExplorer
    Check 'explorer-cerrado' (-not (ExplorerRunning) -and [ShellProbe]::ShellPid() -eq 0) 'sin shell en la sesión'
    Shot '10-sin-explorer'

    # Para probar más abajo la actualización siendo el shell: el LightDesktop que arranque ahora
    # buscará versiones en este equipo (donde todavía no hay nadie escuchando), no en GitHub.
    $env:LIGHTDESKTOP_UPDATE_API = 'http://127.0.0.1:47930'
    $env:LIGHTDESKTOP_GITHUB_TOKEN = 'token-inventado-de-ci'

    # Como al iniciar sesión: userinit lee el shell del usuario y lo arranca.
    Start-Process -FilePath (Join-Path $env:WINDIR 'System32\userinit.exe')
    $viaUserinit = WaitFor { $null -ne (ShellMain) } 20
    $explorerCameBack = ExplorerRunning
    Check 'userinit-arranca-lightdesktop' ($viaUserinit -and -not $explorerCameBack) ("LightDesktop: {0} · Explorer: {1} · orden: {2}" -f $viaUserinit, $explorerCameBack, (ShellMain).CommandLine)
    if (-not $viaUserinit) {
        if ($explorerCameBack) { CloseExplorer }
        Start-Process -FilePath $installed -ArgumentList '--shell' | Out-Null
        WaitFor { $null -ne (ShellMain) } 15 | Out-Null
    }
    Start-Sleep -Seconds 12
    $main = ShellMain; $guard = ShellGuard
    $state = Api 'Get' '/api/state'
    Check 'shell-activo' ($state.shell.active -eq $true -and $state.shell.installed -eq $true) ("activo: {0}, apuntado: {1}" -f $state.shell.active, $state.shell.installed)
    Check 'shell-guardian' ($null -ne $guard -and $guard.CommandLine -match "--shell-guard $($main.ProcessId)") ("principal: {0} · guardián: {1}" -f $main.ProcessId, $guard.CommandLine)
    Check 'shell-ventana' ([ShellProbe]::ShellPid() -eq $main.ProcessId) ("la ventana de shell es del proceso {0}; LightDesktop es el {1}" -f [ShellProbe]::ShellPid(), $main.ProcessId)
    $barWindow = [ZOrder]::FindWindowW([IntPtr]::Zero, 'LightDesktop Bar')
    Check 'shell-barra' ($barWindow -ne [IntPtr]::Zero -and [ZOrder]::Topmost($barWindow)) 'barra en pantalla y siempre encima, sin Explorer'
    Check 'shell-sin-explorer' (-not (ExplorerRunning)) 'Explorer no ha vuelto solo'
    Shot '10-shell-escritorio'
    try { Api 'Post' '/api/open' @{ tab = 'settings' } | Out-Null } catch {}
    Start-Sleep -Seconds 3
    Shot '10-shell-ajustes'
    # El Director se cierra de verdad y no deja nada tapando la pantalla.
    function UiBeat() {
        try { $u = (Api 'Get' '/api/state').ui; "dibujos {0}, vueltas {1}, {2} ms sin dibujar, minimizada {3}, Director abierto {4} (fotogramas {5}, el último {6} ms, turnos cedidos a la barra {7})" -f $u.frames, $u.logic, $u.idle_ms, $u.minimized, $u.director_open, $u.director_frames, $u.director_ms, $u.turns_given } catch { 'sin datos' }
    }
    function BarInfo() { "barra visible {0}, minimizada {1}, en {2}" -f [ShellFx]::IsWindowVisible($barWindow), [ShellFx]::IsIconic($barWindow), ([ShellFx]::Rect($barWindow) -join ',') }
    $beatOpen = UiBeat
    try { Api 'Post' '/api/close' @{} | Out-Null } catch {}
    $closed = WaitFor { -not [ShellFx]::Visible('LightDesktop Director') } 6
    Check 'shell-director-se-cierra' $closed ("con el Director abierto: {0} · tras cerrarlo: {1} · {2}" -f $beatOpen, (UiBeat), (BarInfo))
    try { Api 'Post' '/api/open' @{ tab = 'director' } | Out-Null } catch {}
    Start-Sleep -Seconds 3
    # Con el Director abierto (y luego con otra ventana encima) la barra tiene que seguir dibujando.
    function BarDraws() {
        try {
            $before = (Api 'Get' '/api/state').ui.frames
            Api 'Post' '/api/notify' @{ title = 'CI'; message = 'latido' } | Out-Null
            Start-Sleep -Seconds 2
            $after = (Api 'Get' '/api/state').ui.frames
            return @(($after -gt $before), ("dibujos: {0} -> {1}" -f $before, $after))
        } catch { return @($false, "sin datos: $_") }
    }
    $draws = BarDraws
    Check 'shell-barra-viva-con-director' $draws[0] ("{0} · {1} · {2}" -f $draws[1], (UiBeat), (BarInfo))

    # --- Lo que hacía Explorer y ahora hace LightDesktop ---------------------------------------
    $state = Api 'Get' '/api/state'
    # Zona de trabajo: sin Explorer nadie reserva el hueco de la barra; una ventana maximizada
    # tiene que quedarse debajo de ella, no detrás.
    $barRect = [ShellFx]::Rect($barWindow); $work = [ShellFx]::WorkArea()
    $maxed = Start-Process -FilePath $windowExe -ArgumentList 'max' -PassThru
    WaitFor { (TestWindow) -ne [IntPtr]::Zero } 10 | Out-Null
    Start-Sleep -Seconds 2
    $winRect = [ShellFx]::Rect((TestWindow))
    # Al abrirse otra ventana el Director se quita de en medio, como un menú.
    $yielded = WaitFor { -not [ShellFx]::Visible('LightDesktop Director') } 6
    Check 'shell-director-cede-el-paso' $yielded ("{0} · {1}" -f (UiBeat), (BarInfo))
    if (-not $yielded) { try { Api 'Post' '/api/close' @{} | Out-Null } catch {}; Start-Sleep -Seconds 2 }
    $draws = BarDraws
    Check 'shell-barra-viva-con-ventanas' $draws[0] ("{0} · {1}" -f $draws[1], (BarInfo))
    Shot '11-shell-ventana-maximizada'
    Check 'shell-zona-de-trabajo' ($work[1] -eq $barRect[3] -and $barRect[3] -gt 0 -and $winRect[1] -ge ($work[1] - 16) -and $winRect[1] -le $work[1] -and $winRect[3] -le ($work[3] + 16)) `
        ("barra: {0} · zona de trabajo: {1} · ventana maximizada: {2} · según LightDesktop: {3}" -f ($barRect -join ','), ($work -join ','), ($winRect -join ','), (($state.shell.work_areas | ForEach-Object { $_ -join ',' }) -join ' | '))
    Stop-Process -Id $maxed.Id -Force -ErrorAction SilentlyContinue
    Check 'shell-minimizadas-escondidas' ([ShellFx]::MinimizedHidden()) 'las ventanas minimizadas no dejan un rótulo en el escritorio'

    # Atajos de la tecla Windows.
    $pending = @($state.shell.hotkeys | Where-Object { -not $_.registered -and $_.keys -ne 'Win+L' } | ForEach-Object { $_.keys })
    Check 'shell-atajos-registrados' (@($state.shell.hotkeys).Count -ge 10 -and $pending.Count -eq 0) ("registrados: {0} de {1} · sin registrar: {2}" -f @($state.shell.hotkeys | Where-Object { $_.registered }).Count, @($state.shell.hotkeys).Count, ($pending -join ', '))
    # Por qué camino llegan la tecla Windows y Ctrl+Esc (para saber qué falla si falla).
    function KeyStats() {
        try { $k = (Api 'Get' '/api/state').shell.keys; "Win bajó {0}, sola {1}, estropeada por tecla {2}, avisos de menú {3}" -f $k.win_down, $k.win_taps, $k.win_broken_by, $k.tasklist } catch { 'sin datos' }
    }
    $directorBefore = [ShellFx]::Visible('LightDesktop Director')
    [ShellFx]::Win(0); Start-Sleep -Seconds 3
    $directorAfter = [ShellFx]::Visible('LightDesktop Director')
    [ShellFx]::Win(0); Start-Sleep -Seconds 3
    $directorAgain = [ShellFx]::Visible('LightDesktop Director')
    if ($directorAgain) { Shot '11-shell-tecla-windows' }
    Check 'shell-tecla-windows' ($directorAfter -ne $directorBefore -and $directorAgain -eq $directorBefore) ("Director a la vista: {0} -> {1} -> {2} · {3}" -f $directorBefore, $directorAfter, $directorAgain, (KeyStats))
    $directorBefore = [ShellFx]::Visible('LightDesktop Director')
    [ShellFx]::CtrlEsc(); Start-Sleep -Seconds 3
    $directorAfter = [ShellFx]::Visible('LightDesktop Director')
    [ShellFx]::CtrlEsc(); Start-Sleep -Seconds 3
    $directorAgain = [ShellFx]::Visible('LightDesktop Director')
    Check 'shell-ctrl-esc' ($directorAfter -ne $directorBefore -and $directorAgain -eq $directorBefore) ("Director a la vista: {0} -> {1} -> {2} · {3}" -f $directorBefore, $directorAfter, $directorAgain, (KeyStats))
    if ([ShellFx]::Visible('LightDesktop Director')) { try { Api 'Post' '/api/close' @{} | Out-Null } catch { [ShellFx]::Win(0) }; Start-Sleep -Seconds 2 }

    # Win+D esconde las ventanas y, repetido, las devuelve.
    $normal = Start-Process -FilePath $windowExe -PassThru
    WaitFor { (TestWindow) -ne [IntPtr]::Zero } 10 | Out-Null
    Start-Sleep -Seconds 2
    [ShellFx]::Win(0x44)
    $hidden = WaitFor { [ShellFx]::IsIconic((TestWindow)) } 6
    Start-Sleep -Seconds 1
    [ShellFx]::Win(0x44)
    $shown = WaitFor { -not [ShellFx]::IsIconic((TestWindow)) } 6
    Check 'shell-win-d' ($hidden -and $shown) ("minimizada: {0} · devuelta: {1}" -f $hidden, $shown)

    # Win+flechas: mitad izquierda, cuarto de arriba, vuelta a la mitad y, con la contraria, a su sitio.
    $area = [ShellFx]::WorkArea(); $middle = ($area[0] + $area[2]) / 2; $half = ($area[1] + $area[3]) / 2
    function Near($r, $l, $t, $rr, $b) { [math]::Abs($r[0] - $l) -le 10 -and [math]::Abs($r[1] - $t) -le 2 -and [math]::Abs($r[2] - $rr) -le 10 -and [math]::Abs($r[3] - $b) -le 10 }
    [void][ShellFx]::SetForegroundWindow((TestWindow)); Start-Sleep -Milliseconds 500
    $free = [ShellFx]::Rect((TestWindow)); $steps = @()
    foreach ($key in 0x25, 0x26, 0x28, 0x27) { [ShellFx]::Win($key); Start-Sleep -Seconds 1; $steps += , [ShellFx]::Rect((TestWindow)); if ($key -eq 0x25) { Shot '11-shell-acoplada' } }
    $snapped = (Near $steps[0] $area[0] $area[1] $middle $area[3]) -and (Near $steps[1] $area[0] $area[1] $middle $half) -and (Near $steps[2] $area[0] $area[1] $middle $area[3]) -and (($steps[3] -join ',') -eq ($free -join ','))
    Check 'shell-win-flechas' $snapped ("suelta: {0} · izquierda: {1} · arriba: {2} · abajo: {3} · derecha: {4}" -f ($free -join ','), ($steps[0] -join ','), ($steps[1] -join ','), ($steps[2] -join ','), ($steps[3] -join ','))

    # Arrastrada al borde izquierdo se acopla a esa mitad; arrastrada fuera, recupera su tamaño.
    $before = [ShellFx]::Rect((TestWindow)); $grab = @([int](($before[0] + $before[2]) / 2), ($before[1] + 14))
    [ShellFx]::Drag($grab[0], $grab[1], 0, [int](($area[1] + $area[3]) / 2)); Start-Sleep -Milliseconds 500; $left = [ShellFx]::Rect((TestWindow))
    Shot '11-shell-arrastrada-al-borde'
    [ShellFx]::Drag([int](($left[0] + $left[2]) / 2), ($left[1] + 14), [int]$middle, [int]$half); Start-Sleep -Milliseconds 500; $back = [ShellFx]::Rect((TestWindow))
    $sameSize = ($back[2] - $back[0]) -eq ($before[2] - $before[0]) -and ($back[3] - $back[1]) -eq ($before[3] - $before[1])
    Check 'shell-arrastrar-al-borde' ((Near $left $area[0] $area[1] $middle $area[3]) -and $sameSize -and -not [ShellFx]::Visible('LightDesktop Hueco')) ("suelta: {0} · al borde: {1} · arrastrada fuera: {2}" -f ($before -join ','), ($left -join ','), ($back -join ','))
    [void][ShellFx]::SetForegroundWindow((TestWindow)); Start-Sleep -Milliseconds 300

    # Alt+Tab con dos ventanas: un toque vuelve a la anterior; mantenida, enseña las ventanas con su
    # imagen en vivo; Esc lo deja como estaba. Win+Tab lo deja abierto hasta elegir.
    function Switcher() { (Api 'Get' '/api/state').shell.switcher }
    $other = Start-Process -FilePath 'charmap.exe' -PassThru
    $otherUp = WaitFor { $other.Refresh(); $other.MainWindowHandle -ne [IntPtr]::Zero } 10
    if ($otherUp) {
        [void][ShellFx]::SetForegroundWindow($other.MainWindowHandle); Start-Sleep -Seconds 2
        $tab = 0x09; $alt = 0x12
        $from = [ShellFx]::Foreground()
        [ShellFx]::Key($alt, $false); [ShellFx]::Key($tab, $false); [ShellFx]::Key($tab, $true); [ShellFx]::Key($alt, $true)
        $tapped = WaitFor { [ShellFx]::Foreground() -eq (TestWindow) } 5
        Check 'shell-alt-tab' ($from -eq $other.MainWindowHandle -and $tapped) ("venía de la otra ventana: {0} · vuelve a la anterior: {1}" -f ($from -eq $other.MainWindowHandle), $tapped)
        [ShellFx]::Key($alt, $false); [ShellFx]::Key($tab, $false); [ShellFx]::Key($tab, $true); Start-Sleep -Seconds 2
        $held = Switcher; $seen = [ShellFx]::Visible('LightDesktop Ventanas'); $focusKept = [ShellFx]::Foreground() -eq (TestWindow)
        Shot '11-shell-alt-tab'
        [ShellFx]::Key(0x1B, $false); [ShellFx]::Key(0x1B, $true); [ShellFx]::Key($alt, $true); Start-Sleep -Seconds 1
        $after = Switcher
        Check 'shell-alt-tab-mantenida' ($seen -and $held.open.windows -ge 2 -and $held.previews -ge 2 -and $focusKept -and $null -eq $after.open -and $after.previews -eq 0 -and [ShellFx]::Foreground() -eq (TestWindow)) `
            ("a la vista: {0} · {1} · sin quitar el foco: {2} · tras Esc: {3} · sigue en la misma: {4}" -f $seen, ($held | ConvertTo-Json -Compress), $focusKept, ($after | ConvertTo-Json -Compress), ([ShellFx]::Foreground() -eq (TestWindow)))
        # El ratón quieto sobre el botón de una ventana: su miniatura, junto a la barra.
        $barRect = [ShellFx]::Rect([ShellFx]::ByTitle('LightDesktop Bar')); $peeked = $false
        for ($px = [int](($barRect[0] + $barRect[2]) * 0.16); $px -lt $barRect[2] * 0.6 -and -not $peeked; $px += 60) {
            [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point $px, ([int](($barRect[1] + $barRect[3]) / 2)); Start-Sleep -Milliseconds 900
            $peeked = [ShellFx]::Visible('LightDesktop Miniatura') -and (Switcher).previews -ge 1
        }
        Shot '11-shell-miniatura'
        [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point ([int]($barRect[2] / 2)), 700
        $gone = WaitFor { -not [ShellFx]::Visible('LightDesktop Miniatura') -and (Switcher).previews -eq 0 } 5
        Check 'shell-miniatura' ($peeked -and $gone) ("sale al parar el ratón en x={0}: {1} · se va al quitarlo: {2} · barra: {3}" -f $px, $peeked, $gone, ($barRect -join ','))
        # Varias veces seguidas: el foco va y viene al abrirse, y a veces se cerraba solo.
        $stays = 0; $why = @()
        foreach ($n in 1..4) {
            [ShellFx]::Win($tab); Start-Sleep -Milliseconds 2500; $s = Switcher
            if ($s.open -and [ShellFx]::Visible('LightDesktop Ventanas')) { $stays++; [ShellFx]::Key(0x1B, $false); [ShellFx]::Key(0x1B, $true) } else { $why += ($s.closed | ConvertTo-Json -Compress) }
            [void](WaitFor { $null -eq (Switcher).open } 5)
            [void][ShellFx]::SetForegroundWindow((TestWindow)); Start-Sleep -Milliseconds 700
        }
        Check 'shell-win-tab-se-queda' ($stays -eq 4) ("abierto {0} de 4 · se cerró por: {1}" -f $stays, ($why -join ' '))
        [ShellFx]::Win($tab); Start-Sleep -Seconds 2
        $pinned = Switcher; $seen = [ShellFx]::Visible('LightDesktop Ventanas')
        [ShellFx]::Key(0x27, $false); [ShellFx]::Key(0x27, $true); [ShellFx]::Key(0x0D, $false); [ShellFx]::Key(0x0D, $true)
        $chosen = WaitFor { [ShellFx]::Foreground() -eq $other.MainWindowHandle } 5
        Check 'shell-win-tab' ($seen -and $null -ne $pinned.open -and $chosen -and $null -eq (Switcher).open) ("a la vista: {0} · {1} · flecha e Intro eligen la otra: {2}" -f $seen, ($pinned | ConvertTo-Json -Compress), $chosen)
    } else { Check 'shell-alt-tab' $false 'no se abrió la segunda ventana' }
    Stop-Process -Id $other.Id -Force -ErrorAction SilentlyContinue
    [void][ShellFx]::SetForegroundWindow((TestWindow)); Start-Sleep -Milliseconds 500

    # Una app de la Store, abierta desde LightDesktop. Por el camino de antes se quedaba colgado.
    # Terminal usa un solo proceso para todas sus ventanas: se cuentan ventanas.
    $terminals = [ShellFx]::AllOf('CASCADIA_HOSTING_WINDOW_CLASS')
    try { $said = (Api 'Post' '/mcp' @{ jsonrpc = '2.0'; id = 40; method = 'tools/call'; params = @{ name = 'app_launch'; arguments = @{ app = 'Terminal' } } }).result.content[0].text } catch { $said = "$_" }
    $opened = WaitFor { @([ShellFx]::AllOf('CASCADIA_HOSTING_WINDOW_CLASS') | Where-Object { $terminals -notcontains $_ }).Count -gt 0 } 15
    $draws = BarDraws
    Check 'shell-app-de-la-store' ($opened -and $draws[0]) ("respuesta: {0} · abierta: {1} · la barra sigue viva: {2} · avisos: {3}" -f $said, $opened, $draws[1], ((Api 'Get' '/api/state').toasts | ConvertTo-Json -Compress))
    [ShellFx]::AllOf('CASCADIA_HOSTING_WINDOW_CLASS') | Where-Object { $terminals -notcontains $_ } | ForEach-Object { [ShellFx]::Close($_) }
    # Win+I: el Panel de control en lugar de la Configuración moderna, que sin Explorer no se abre.
    $folders = [ShellFx]::ByClass('CabinetWClass')
    [ShellFx]::Win(0x49)
    $panel = WaitFor { $h = [ShellFx]::ByClass('CabinetWClass'); $h -ne [IntPtr]::Zero -and $h -ne $folders } 12
    if ($panel) { Shot '11-shell-panel-de-control'; [ShellFx]::Close([ShellFx]::ByClass('CabinetWClass')); Start-Sleep -Seconds 2 }
    Check 'shell-win-i' $panel 'se abre el Panel de control'
    [void][ShellFx]::SetForegroundWindow((TestWindow))

    # El escritorio de LightDesktop es la ventana de shell: a pantalla completa y debajo de todo.
    $deskWindow = [ZOrder]::FindWindowW([IntPtr]::Zero, 'LightDesktop Desktop')
    $deskRect = [ShellFx]::Rect($deskWindow); $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $firstWindow = TestWindow
    Check 'shell-escritorio-al-fondo' ($deskWindow -ne [IntPtr]::Zero -and [ZOrder]::Index($deskWindow) -gt [ZOrder]::Index($firstWindow) -and $deskRect[0] -eq 0 -and $deskRect[1] -eq 0 -and $deskRect[2] -eq $screen.Width -and $deskRect[3] -eq $screen.Height) `
        ("escritorio en {0} de la pila, ventana de prueba en {1} · tamaño {2}" -f [ZOrder]::Index($deskWindow), [ZOrder]::Index($firstWindow), ($deskRect -join ','))
    $deskFile = Join-Path ([Environment]::GetFolderPath('Desktop')) 'LD-CI-prueba.txt'
    Set-Content $deskFile 'prueba' -Encoding ascii
    $seen = WaitFor { @((Api 'Get' '/api/state').shell.desktop.names) -contains 'LD-CI-prueba.txt' } 15
    Check 'shell-escritorio-ve-ficheros' $seen 'un fichero nuevo en el Escritorio aparece sin Explorer'
    Remove-Item $deskFile -Force -ErrorAction SilentlyContinue

    # Una ventana que pide atención (el botón que parpadea en la barra de Windows).
    # La abre en segundo plano y es ella la que, a los tres segundos, pide atención.
    $other = Start-Process -FilePath $windowExe -ArgumentList 'atencion' -PassThru
    $asked = WaitFor { @((Api 'Get' '/api/state').shell.windows.attention) -contains 'VentanaCI.exe' } 12
    if ($asked) { Shot '11-shell-pide-atencion' }
    $hookState = (Api 'Get' '/api/state').shell.keys
    $attentionWindow = [ShellFx]::ByTitle($attentionTitle)
    Check 'shell-ventana-pide-atencion' $asked ("piden atención: {0} · avisos de ventanas recibidos: {1} (clases {5}), de atención: {2} · gestor de tareas: {6} · la ventana existe: {3}, está en primer plano: {4}" -f (@((Api 'Get' '/api/state').shell.windows.attention) -join ', '), $hookState.hook_events, $hookState.hook_flashes, ($attentionWindow -ne [IntPtr]::Zero), ([ShellFx]::Foreground() -eq $attentionWindow), $hookState.hook_codes, $hookState.task_manager)
    Stop-Process -Id $normal.Id, $other.Id -Force -ErrorAction SilentlyContinue

    # Bandeja sin Explorer: los iconos de los programas llegan a la barra, y sus globos de aviso también.
    $notify = $null
    try {
        $notify = New-Object System.Windows.Forms.NotifyIcon
        $notify.Icon = [System.Drawing.SystemIcons]::Information
        $notify.Text = 'Icono de prueba sin Explorer'
        $notify.Visible = $true
        Start-Sleep -Seconds 2
        $tray = (Api 'Get' '/api/state').tray
        $mine = @($tray.icons | Where-Object { $_.tip -eq 'Icono de prueba sin Explorer' })
        Check 'shell-bandeja' ($tray.active -and $mine.Count -eq 1 -and $mine[0].has_image) ("activa: {0}, iconos: {1} ({2})" -f $tray.active, @($tray.icons).Count, (@($tray.icons | ForEach-Object { $_.tip }) -join ' | '))
        $notify.ShowBalloonTip(5000, 'Globo de CI', 'Aviso de prueba sin Explorer', [System.Windows.Forms.ToolTipIcon]::Info)
        $ballooned = WaitFor { @((Api 'Get' '/api/state').toasts | Where-Object { $_.title -eq 'Globo de CI' }).Count -eq 1 } 6
        if ($ballooned) { Shot '11-shell-bandeja-y-globo' }
        Check 'shell-bandeja-globo' $ballooned ("avisos en pantalla: {0} · {1}" -f ((Api 'Get' '/api/state').toasts | ConvertTo-Json -Compress), (UiBeat))
    } catch { Check 'shell-bandeja' $false "$_" } finally { if ($null -ne $notify) { $notify.Dispose() } }

    # Volumen y red en la barra (en esta máquina puede no haber dispositivo de sonido).
    $quick = (Api 'Get' '/api/state').shell.quick
    Check 'shell-volumen-y-red' ($null -ne $quick -and $quick.network -ne 'unknown' -and ($null -eq $quick.volume -or ($quick.volume.percent -ge 0 -and $quick.volume.percent -le 100))) ($quick | ConvertTo-Json -Compress)

    SearchCheck '-sin-explorer'
    try { Api 'Post' '/api/open' @{ tab = 'library' } | Out-Null; Start-Sleep -Seconds 3; [System.Windows.Forms.SendKeys]::SendWait('pantalla'); Start-Sleep -Seconds 3; Shot '11-shell-buscador' } catch {}
    try { Api 'Post' '/api/close' @{} | Out-Null; Start-Sleep -Seconds 2 } catch {}

    Investigate 'lightdesktop'

    # Win+R: el cuadro Ejecutar de Windows, que ahora abre LightDesktop.
    [ShellFx]::Win(0x52)
    $runShown = WaitFor { [ShellFx]::DialogOf($main.ProcessId) -ne [IntPtr]::Zero } 8
    if ($runShown) { Start-Sleep -Seconds 1; Shot '11-shell-ejecutar' }
    Check 'shell-win-r' $runShown 'el cuadro Ejecutar pertenece a LightDesktop'
    $dialog = [ShellFx]::DialogOf($main.ProcessId)
    if ($dialog -ne [IntPtr]::Zero) { [ShellFx]::Close($dialog); Start-Sleep -Seconds 1 }

    # Win+E: una ventana del Explorador de archivos, sin que Explorer se quede con el escritorio.
    [ShellFx]::Win(0x45)
    $folderShown = WaitFor { [ShellFx]::ByClass('CabinetWClass') -ne [IntPtr]::Zero } 20
    Start-Sleep -Seconds 2
    if ($folderShown) { Shot '11-shell-archivos' }
    Check 'shell-win-e-abre-archivos' ($folderShown -and [ShellProbe]::ShellPid() -eq $main.ProcessId -and $null -ne (ShellMain)) `
        ("ventana de carpeta: {0} · el shell sigue siendo LightDesktop: {1} · procesos explorer: {2}" -f $folderShown, ([ShellProbe]::ShellPid() -eq $main.ProcessId), @(Get-Process explorer -ErrorAction SilentlyContinue).Count)
    # Esa ventana es un explorer.exe: fuera, para que lo que sigue vea la sesión sin Explorer.
    if (ExplorerRunning) { CloseExplorer }

    # Sesión y energía: se comprueba que están ofrecidas, no se pulsa ninguna.
    Check 'shell-energia' (@($state.shell.power) -contains 'lock' -and @($state.shell.power) -contains 'shut_down' -and @($state.shell.power) -contains 'restart' -and @($state.shell.power) -contains 'sign_out') ("acciones: {0}" -f (@($state.shell.power) -join ', '))

    # Programas de inicio: en esta sesión ya los lanzó Explorer al entrar; no se repiten.
    Check 'inicio-ya-lanzado-por-explorer' ($state.startup.state -eq 'already_run' -and $state.startup.already_run_by -eq 'explorer' -and @($state.startup.launched).Count -eq 0) ($state.startup | ConvertTo-Json -Compress)
    $code = RunCli 'startup-list' @('--startup-list')
    $listed = $null
    try { $listed = Get-Content (Join-Path $Out 'startup-list.json') -Raw | ConvertFrom-Json } catch {}
    Check 'inicio-lista' ($code -eq 0 -and $null -ne $listed) ("entradas en esta máquina: {0} · se lanzarían: {1}" -f @($listed.entries).Count, $listed.would_launch)

    # Lo que pesa cada lado, con la misma herramienta en los dos casos.
    $guardMb = [math]::Round((Get-Process -Id $guard.ProcessId).WorkingSet64 / 1MB, 1)
    $code = RunCli 'bench-sin-explorer' @('--bench')
    $without = $null
    try { $without = Get-Content (Join-Path $Out 'bench-sin-explorer.json') -Raw | ConvertFrom-Json } catch {}
    Check 'peso-del-shell' ($code -eq 0 -and $null -ne $without) ("lado Explorer con Explorer: {0} MB · sin Explorer: {1} MB · memoria en uso del sistema: {2} -> {3} MB · guardián: {4} MB" -f `
        $bench.shell_weight.explorer_side_memory_mb, $without.shell_weight.explorer_side_memory_mb, $bench.shell_weight.system_memory_used_mb, $without.shell_weight.system_memory_used_mb, $guardMb)

    # Reiniciar para usar una versión recién instalada, siendo el shell: la nueva toma el relevo
    # y sigue siendo el shell; no vuelve Explorer ni queda más de un LightDesktop.
    $shellNew = Join-Path $Out 'shell-version-nueva.bin'
    $fake = $null
    try {
        Copy-Item $installed $shellNew -Force
        $stream = [IO.File]::Open($shellNew, 'Append'); $stream.Write($mark, 0, $mark.Length); $stream.Close()
        $fake = FakeGitHub 47930 '' $shellNew
        $beforeRestart = ShellMain
        Api 'Post' '/api/update' @{ action = 'install' } | Out-Null
        $ready = WaitFor { try { (Api 'Get' '/api/state').update.state -eq 'ready' } catch { $false } } 40
        $updState = $null; try { $updState = (Api 'Get' '/api/state').update } catch {}
        Stop-Process -Id $fake.Id -Force; $fake = $null
        try { Api 'Post' '/api/update' @{ action = 'restart' } | Out-Null } catch { Write-Host "Reinicio como shell: $_" }
        $took = WaitFor { $m = ShellMain; $null -ne $m -and $m.ProcessId -ne $beforeRestart.ProcessId -and [ShellProbe]::ShellPid() -eq $m.ProcessId } 40
        # Lo que tarda el guardián del anterior en decidir que no tiene nada que hacer.
        Start-Sleep -Seconds 7
        $mains = @(ShellMains)
        $stateNow = $null; try { $stateNow = Api 'Get' '/api/state' } catch {}
        Check 'shell-reinicia-tras-actualizar' ($ready -and $took -and $mains.Count -eq 1 -and -not (ExplorerRunning) -and $stateNow.shell.active -eq $true -and (Sha $installed) -eq (Sha $shellNew) -and $null -ne (ShellGuard)) `
            ("instalada: {0} (estado {1}, error '{2}') · proceso {3} -> {4} · es el shell: {5} · instancias: {6} · Explorer: {7} · es el programa nuevo: {8} · guardián: {9}" -f $ready, $updState.state, $updState.error, $beforeRestart.ProcessId, (ShellMain).ProcessId, $stateNow.shell.active, $mains.Count, (ExplorerRunning), ((Sha $installed) -eq (Sha $shellNew)), (ShellGuard).CommandLine)
        $main = ShellMain; $guard = ShellGuard
    } catch { Check 'shell-reinicia-tras-actualizar' $false "$_" } finally {
        if ($null -ne $fake -and -not $fake.HasExited) { Stop-Process -Id $fake.Id -Force }
        Remove-Item $shellNew -ErrorAction SilentlyContinue
    }

    # Salida de emergencia: Ctrl+Alt+Mayús+E cierra LightDesktop y el guardián arranca Explorer.
    [ShellProbe]::Emergency()
    $back = WaitFor { (ExplorerRunning) -and [ShellProbe]::ShellPid() -ne 0 -and $null -eq (ShellMain) } 25
    Check 'shell-salida-de-emergencia' ($back -and (UserShell) -eq $command) ("Explorer de vuelta: {0} · LightDesktop cerrado: {1} · sigue apuntado como shell: {2}" -f (ExplorerRunning), ($null -eq (ShellMain)), ((UserShell) -eq $command))
    Shot '10-shell-vuelta-con-atajo'
    Start-Sleep -Seconds 3
    $work = [ShellFx]::WorkArea()
    Check 'shell-zona-devuelta' ($work[1] -eq 0) ("zona de trabajo con Explorer de vuelta: {0}" -f ($work -join ','))

    # Caída con código de error (como un fallo de verdad). Windows puede relanzar por su cuenta
    # el shell apuntado y el guardián también lo intenta: tiene que volver una instancia, y solo una.
    CloseExplorer
    # Como en un inicio de sesión de verdad: nadie ha lanzado todavía los programas de inicio.
    # Solo se lanzan los de prueba (LD-CI…), no lo que tenga apuntado esta máquina.
    New-Item -ItemType Directory -Force $spacedDir | Out-Null
    Set-Content (Join-Path $spacedDir 'escribe.cmd') "@echo %1> `"$startupOut\%1.txt`"" -Encoding ascii
    Set-Content $startupFile "@echo carpeta> `"$startupOut\carpeta.txt`"" -Encoding ascii
    Set-ItemProperty $runKey 'LD-CI-Activa' "%ComSpec% /c echo activa> `"$startupOut\activa.txt`""
    Set-ItemProperty $runKey 'LD-CI-Comillas' "`"$spacedDir\escribe.cmd`" comillas"
    Set-ItemProperty $runKey 'LD-CI-Desactivada' "%ComSpec% /c echo desactivada> `"$startupOut\desactivada.txt`""
    if (-not (Test-Path $approvedKey)) { New-Item $approvedKey -Force | Out-Null }
    Set-ItemProperty $approvedKey 'LD-CI-Desactivada' ([byte[]](3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)) -Type Binary
    if (-not (Test-Path $runOnceKey)) { New-Item $runOnceKey -Force | Out-Null }
    Set-ItemProperty $runOnceKey 'LD-CI-UnaVez' "%ComSpec% /c echo unavez> `"$startupOut\unavez.txt`""
    $markerBefore = Test-Path $sessionMarker
    Remove-Item $sessionMarker -Force -ErrorAction SilentlyContinue
    $env:LIGHTDESKTOP_STARTUP_ONLY = 'LD-CI'
    Start-Process -FilePath $installed -ArgumentList '--shell' | Out-Null
    WaitFor { $null -ne (ShellMain) -and $null -ne (ShellGuard) } 15 | Out-Null
    $ran = WaitFor { (StartupRan 'activa') -and (StartupRan 'comillas') -and (StartupRan 'unavez') -and (StartupRan 'carpeta') } 25
    Start-Sleep -Seconds 3
    $startup = $null; try { $startup = (Api 'Get' '/api/state').startup } catch {}
    $onceLeft = $null -ne (Get-ItemProperty $runOnceKey -Name 'LD-CI-UnaVez' -ErrorAction SilentlyContinue)
    Check 'inicio-lanza-programas' ($ran -and -not (StartupRan 'desactivada') -and $startup.state -eq 'run') `
        ("Run: {0} · con comillas y espacios: {1} · RunOnce: {2} · carpeta Inicio: {3} · desactivada en el Administrador de tareas: {4} · {5}" -f (StartupRan 'activa'), (StartupRan 'comillas'), (StartupRan 'unavez'), (StartupRan 'carpeta'), (StartupRan 'desactivada'), ($startup | ConvertTo-Json -Compress -Depth 4))
    Check 'inicio-runonce-se-borra' (-not $onceLeft) 'la entrada de RunOnce ya no está en el registro'
    Check 'inicio-deja-la-marca' (Test-Path $sessionMarker) ("marca de sesión de Explorer antes: {0} · borrada para la prueba · ahora: {1}" -f $markerBefore, (Test-Path $sessionMarker))
    Remove-Item (Join-Path $startupOut '*.txt') -Force -ErrorAction SilentlyContinue
    $first = (ShellMain).ProcessId
    Stop-Process -Id $first -Force
    # Arrancar de nuevo y hacerse con el sitio del shell lleva unos segundos en esta máquina.
    WaitFor { $m = ShellMain; $null -ne $m -and $m.ProcessId -ne $first -and [ShellProbe]::ShellPid() -eq $m.ProcessId } 40 | Out-Null
    Start-Sleep -Seconds 4
    $mains = ShellMains
    $back = if ($mains.Count -gt 0) { $mains[0] } else { $null }
    $isShell = $null -ne $back -and [ShellProbe]::ShellPid() -eq $back.ProcessId
    # Quién lo ha relanzado lo dice el guardián: o lo hace él, o encuentra que Windows se le adelantó.
    $guardSaid = Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'shell.log') -ErrorAction SilentlyContinue | Where-Object { $_ -match 'guardi' } | Select-Object -Last 1
    Check 'shell-caida-vuelve-una-sola' ($mains.Count -eq 1 -and $back.ProcessId -ne $first -and $isShell -and -not (ExplorerRunning)) `
        ("proceso {0} -> {1} · instancias: {2} · es el shell: {3} · Explorer: {4} · {5}" -f $first, $back.ProcessId, $mains.Count, $isShell, (ExplorerRunning), ($guardSaid -replace '^\d+ \[\d+\] ', ''))
    Shot '10-shell-tras-caida'
    Check 'inicio-no-se-repite-tras-caida' (@(Get-ChildItem $startupOut -Filter '*.txt' -ErrorAction SilentlyContinue).Count -eq 0) 'el LightDesktop relanzado no vuelve a lanzar los programas de inicio'
    [ShellProbe]::Emergency()
    $obeyed = WaitFor { (ExplorerRunning) -and [ShellProbe]::ShellPid() -ne 0 -and $null -eq (ShellMain) } 25
    Check 'shell-relanzado-obedece-al-atajo' $obeyed ("Explorer de vuelta: {0} · LightDesktop cerrado: {1}" -f (ExplorerRunning), ($null -eq (ShellMain)))
    # Explorer toma el mando en la misma sesión: tampoco él debe lanzarlos por segunda vez.
    Start-Sleep -Seconds 20
    Check 'inicio-explorer-no-repite' (@(Get-ChildItem $startupOut -Filter '*.txt' -ErrorAction SilentlyContinue).Count -eq 0) ("ficheros nuevos: {0}" -f ((Get-ChildItem $startupOut -Filter '*.txt' -ErrorAction SilentlyContinue | ForEach-Object Name) -join ', '))

    # Guardián a solas: con código 1 Windows no relanza nada (es el que usa para "no lo toques").
    # Una caída relanza LightDesktop; la segunda seguida devuelve el mando a Explorer.
    Get-Process LightDesktop -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    foreach ($dir in @($env:LIGHTDESKTOP_DATA_DIR, $appData)) { Remove-Item (Join-Path $dir 'shell-early-crashes') -ErrorAction SilentlyContinue }
    CloseExplorer
    Start-Process -FilePath $installed -ArgumentList '--shell' | Out-Null
    WaitFor { $null -ne (ShellMain) -and $null -ne (ShellGuard) } 15 | Out-Null
    Start-Sleep -Seconds 6
    $first = (ShellMain).ProcessId
    & taskkill.exe /f /pid $first 2>&1 | Out-Null
    $relaunched = WaitFor { $m = ShellMain; $null -ne $m -and $m.ProcessId -ne $first -and $null -ne (ShellGuard) } 25
    $second = (ShellMain).ProcessId
    Check 'shell-caida-relanza' ($relaunched -and (ShellMains).Count -eq 1 -and -not (ExplorerRunning)) ("proceso {0} -> {1} · instancias: {2}" -f $first, $second, (ShellMains).Count)
    Start-Sleep -Seconds 6
    $alive = $false; try { $alive = (Api 'Get' '/api/state').shell.active } catch {}
    Check 'shell-relanzado-responde' $alive 'el relanzado vuelve a ser el shell y atiende la API'
    & taskkill.exe /f /pid $second 2>&1 | Out-Null
    $fellBack = WaitFor { (ExplorerRunning) -and [ShellProbe]::ShellPid() -ne 0 } 25
    Start-Sleep -Seconds 3
    Check 'shell-dos-caidas-vuelve-explorer' ($fellBack -and $null -eq (ShellMain) -and [string]::IsNullOrEmpty((UserShell))) ("Explorer: {0} · LightDesktop: {1} · shell apuntado: '{2}'" -f (ExplorerRunning), ($null -ne (ShellMain)), (UserShell))
    Shot '10-shell-vuelta-tras-caidas'
} catch { Check 'modo-shell' $false "$_" } finally {
    Get-Process LightDesktop, VentanaCI -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    foreach ($name in 'LD-CI-Activa', 'LD-CI-Comillas', 'LD-CI-Desactivada') { Remove-ItemProperty $runKey -Name $name -ErrorAction SilentlyContinue }
    Remove-ItemProperty $approvedKey -Name 'LD-CI-Desactivada' -ErrorAction SilentlyContinue
    Remove-ItemProperty $runOnceKey -Name 'LD-CI-UnaVez' -ErrorAction SilentlyContinue
    Remove-Item $startupFile -Force -ErrorAction SilentlyContinue
    Remove-Item Env:LIGHTDESKTOP_STARTUP_ONLY -ErrorAction SilentlyContinue
    $env:LIGHTDESKTOP_UPDATE_API = $null
    $env:LIGHTDESKTOP_GITHUB_TOKEN = $null
    Start-Sleep -Seconds 1
    if (-not (ExplorerRunning)) { Start-Process explorer.exe; Start-Sleep -Seconds 6 }
    $code = RunCli 'shell-uninstall' @('--shell-uninstall')
    Check 'shell-uninstall' ($code -eq 0 -and [string]::IsNullOrEmpty((UserShell)) -and (ExplorerRunning)) ("shell apuntado: '{0}' · Explorer en marcha: {1}" -f (UserShell), (ExplorerRunning))
    RunCli 'restore-shell' @('--restore') | Out-Null
    Copy-Item (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'shell.log') (Join-Path $Out 'shell-log.txt') -ErrorAction SilentlyContinue
    Copy-Item (Join-Path $appData 'shell.log') (Join-Path $Out 'shell-log-relanzado-por-windows.txt') -ErrorAction SilentlyContinue
    if (-not $appDataExisted) { Remove-Item -Recurse -Force $appData -ErrorAction SilentlyContinue }
}
$failed = @($checks.Keys | Where-Object { -not $checks[$_].ok })
[ordered]@{ ok = ($failed.Count -eq 0); failed = $failed; checks = $checks } | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $Out 'summary.json')
Remove-Item -Recurse -Force $env:LIGHTDESKTOP_DATA_DIR -ErrorAction SilentlyContinue
if ($failed.Count -gt 0) { Write-Host "Fallos: $($failed -join ', ')"; exit 1 }
Write-Host 'Prueba de humo superada.'
exit 0
