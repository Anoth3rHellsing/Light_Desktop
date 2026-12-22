# Compara en la misma máquina y en la misma sesión: Windows con Explorer, LightDesktop por encima
# de Explorer y LightDesktop en su lugar. Mide memoria, CPU, procesos y lo que tarda en salir.
# Uso: pwsh .github/scripts/comparativa.ps1 -Exe target\release\LightDesktop.exe -Out ci-out
# Cierra y arranca Explorer varias veces: es para la máquina de pruebas, no para un equipo en uso.
param([string]$Exe = 'target\release\LightDesktop.exe', [string]$Out = 'ci-out', [int]$Settle = 25, [int]$Window = 40, [int]$Rounds = 3)
$ErrorActionPreference = 'Continue'
if (-not $env:GITHUB_ACTIONS) { throw 'Solo en la máquina de pruebas: cierra Explorer.' }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path; $Exe = (Resolve-Path $Exe).Path
$env:LIGHTDESKTOP_DATA_DIR = Join-Path $Out 'data'
New-Item -ItemType Directory -Force $env:LIGHTDESKTOP_DATA_DIR | Out-Null
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null } catch {}

Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Seen {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("kernel32.dll")] static extern bool GetSystemTimes(out long idle, out long kernel, out long user);
    public static bool Class(string c) { IntPtr h = FindWindowW(c, null); return h != IntPtr.Zero && IsWindowVisible(h); }
    public static bool Title(string t) { IntPtr h = FindWindowW(null, t); return h != IntPtr.Zero && IsWindowVisible(h); }
    // Segundos de CPU ocupada en todo el equipo (el tiempo de núcleo incluye el ocioso).
    public static double Busy() { long i, k, u; GetSystemTimes(out i, out k, out u); return (k + u - i) / 1e7; }
}
"@
$windowExe = Join-Path $Out 'VentanaCI.exe'; $source = Join-Path $Out 'ventana.cs'
'using System.Windows.Forms; static class P { [System.STAThread] static void Main() { Application.Run(new Form { Text = "Ventana de prueba CI", WindowState = FormWindowState.Maximized }); } }' | Set-Content $source
& (Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe') /nologo /target:winexe "/out:$windowExe" /r:System.Windows.Forms.dll $source | Out-Host

# El escritorio de Windows es Explorer y los procesos que arrancan para él.
$explorerSide = 'explorer', 'StartMenuExperienceHost', 'SearchHost', 'SearchApp', 'ShellExperienceHost', 'ShellHost', 'TextInputHost', 'Widgets', 'WidgetService', 'WidgetBoard'
$cores = [Environment]::ProcessorCount

function Sample() {
    $raw = @{}
    foreach ($p in Get-CimInstance Win32_PerfRawData_PerfProc_Process -Property IDProcess, WorkingSetPrivate, PrivateBytes) { $raw[[int]$p.IDProcess] = $p }
    $rows = foreach ($p in Get-Process) {
        $side = if ($p.ProcessName -eq 'LightDesktop') { 'lightdesktop' } elseif ($explorerSide -contains $p.ProcessName) { 'explorer' } elseif ($p.ProcessName -eq 'dwm') { 'dwm' } else { $null }
        if ($side) {
            [pscustomobject]@{ side = $side; name = $p.ProcessName; id = $p.Id; cpu = [double]$p.CPU; own = [double]$raw[$p.Id].WorkingSetPrivate / 1MB; commit = [double]$raw[$p.Id].PrivateBytes / 1MB; threads = $p.Threads.Count; handles = $p.HandleCount }
        }
    }
    $os = Get-CimInstance Win32_OperatingSystem -Property FreePhysicalMemory, TotalVisibleMemorySize
    [pscustomobject]@{ rows = @($rows); busy = [Seen]::Busy(); used = ($os.TotalVisibleMemorySize - $os.FreePhysicalMemory) / 1KB; clock = [Diagnostics.Stopwatch]::GetTimestamp() / [Diagnostics.Stopwatch]::Frequency }
}
function CpuOf($sample, [string]$side) { [double](($sample.rows | Where-Object side -eq $side | Measure-Object cpu -Sum).Sum) }
function Measure-State([string]$case, [string]$state, [int]$round) {
    $a = Sample; Start-Sleep -Seconds $Window; $b = Sample
    $secs = $b.clock - $a.clock
    $row = [ordered]@{ caso = $case; estado = $state; ronda = $round }
    # Un proceso que haya nacido o muerto en medio restaría mal: solo cuentan los que siguen.
    $before = @{}; foreach ($p in $a.rows) { $before[$p.id] = $p.cpu }
    foreach ($side in 'explorer', 'lightdesktop', 'dwm') {
        $mine = @($b.rows | Where-Object side -eq $side)
        $spent = 0.0; foreach ($p in $mine) { $spent += $p.cpu - $(if ($before.ContainsKey($p.id)) { $before[$p.id] } else { 0 }) }
        $row["${side}_mb"] = [math]::Round(($mine | Measure-Object own -Sum).Sum, 1)
        $row["${side}_reservado_mb"] = [math]::Round(($mine | Measure-Object commit -Sum).Sum, 1)
        $row["${side}_cpu"] = [math]::Round(100 * $spent / $secs / $cores, 2)
        $row["${side}_procesos"] = $mine.Count
        $row["${side}_hilos"] = [int]($mine | Measure-Object threads -Sum).Sum
        $row["${side}_handles"] = [int]($mine | Measure-Object handles -Sum).Sum
    }
    $row.equipo_cpu = [math]::Round(100 * ($b.busy - $a.busy) / $secs / $cores, 2)
    $row.equipo_memoria_mb = [math]::Round($b.used, 0)
    $row.detalle = @($b.rows | Group-Object name | ForEach-Object { "$($_.Name)×$($_.Count) $([math]::Round(($_.Group | Measure-Object own -Sum).Sum))MB" }) -join ' · '
    [pscustomobject]$row
}
function Stop-Everything() {
    # El guardián primero: si ve caer a LightDesktop, devuelve Explorer.
    foreach ($p in @(Get-CimInstance Win32_Process -Filter "Name='LightDesktop.exe'" | Sort-Object { $_.CommandLine -notmatch '--shell-guard' })) { Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue }
    # Código de salida 1: el que Windows entiende como "no lo relances".
    & taskkill.exe /f /im explorer.exe 2>&1 | Out-Null
    foreach ($name in $explorerSide) { Get-Process $name -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue }
    Start-Sleep -Seconds 6
}
function Start-Timed([scriptblock]$start, [scriptblock]$ready) {
    $watch = [Diagnostics.Stopwatch]::StartNew(); & $start | Out-Null
    while (-not (& $ready) -and $watch.Elapsed.TotalSeconds -lt 40) { Start-Sleep -Milliseconds 20 }
    if (& $ready) { [math]::Round($watch.Elapsed.TotalMilliseconds) } else { $null }
}
function Shot([string]$name) {
    try {
        Add-Type -AssemblyName System.Windows.Forms, System.Drawing
        $b = [System.Windows.Forms.SystemInformation]::VirtualScreen; $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
        $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
        $bmp.Save((Join-Path $Out "$name.png")); $g.Dispose(); $bmp.Dispose()
    } catch { Write-Host "Captura fallida: $_" }
}

$explorerUp = { [Seen]::Class('Shell_TrayWnd') }; $barUp = { [Seen]::Title('LightDesktop Bar') }
$startExplorer = { Start-Process (Join-Path $env:WINDIR 'explorer.exe') }
$cases = @(
    @{ name = 'windows'; wallpaper = $null }
    @{ name = 'encima'; wallpaper = 'aurora' }
    @{ name = 'shell'; wallpaper = 'aurora' }
    @{ name = 'shell-fondo-fijo'; wallpaper = 'static' }
)
$rows = @(); $starts = @()
for ($round = 1; $round -le $Rounds; $round++) {
    # Cada ronda empieza por un caso distinto, para que la deriva de la máquina no caiga siempre en el mismo.
    foreach ($i in 0..($cases.Count - 1)) {
        $case = $cases[($i + $round - 1) % $cases.Count]
        Stop-Everything
        if ($case.wallpaper) { @{ first_run_done = $true; desktop = @{ wallpaper = $case.wallpaper } } | ConvertTo-Json | Set-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Encoding utf8 }
        $env:LIGHTDESKTOP_STARTUP = 'off'
        $ms = switch -Wildcard ($case.name) {
            'windows' { Start-Timed $startExplorer $explorerUp }
            'encima' { Start-Timed $startExplorer $explorerUp | Out-Null; Start-Sleep -Seconds 8; Start-Timed { Start-Process $Exe } $barUp }
            'shell*' { Start-Timed { Start-Process $Exe -ArgumentList '--shell' } $barUp }
        }
        $starts += [pscustomobject]@{ caso = $case.name; ronda = $round; ms = $ms }
        Start-Sleep -Seconds $Settle
        if ($round -eq 1) { Shot "comparativa-$($case.name)" }
        $rows += Measure-State $case.name 'a la vista' $round
        $win = Start-Process $windowExe -PassThru; Start-Sleep -Seconds 8
        $rows += Measure-State $case.name 'tapado' $round
        Stop-Process -Id $win.Id -Force -ErrorAction SilentlyContinue
        $rows[-2..-1] | ForEach-Object { Write-Host ("[DATO] " + ($_ | ConvertTo-Json -Compress)) }
        Write-Host "[DATO] $($case.name): en pantalla a los $ms ms"
        if ($case.name -like 'shell*' -and (Get-Process explorer -ErrorAction SilentlyContinue)) { Write-Host "[AVISO] Explorer ha vuelto en $($case.name)" }
    }
}
Stop-Everything
& $startExplorer

function Median($values) { $v = @($values | Where-Object { $null -ne $_ } | Sort-Object); if ($v.Count) { $v[[int][math]::Floor(($v.Count - 1) / 2)] } }
$summary = foreach ($g in $rows | Group-Object caso, estado) {
    $line = [ordered]@{ caso = $g.Group[0].caso; estado = $g.Group[0].estado }
    foreach ($field in $g.Group[0].PSObject.Properties.Name | Where-Object { $_ -notin 'caso', 'estado', 'ronda', 'detalle' }) { $line[$field] = Median @($g.Group.$field) }
    $line.arranque_ms = Median @(($starts | Where-Object caso -eq $line.caso).ms)
    [pscustomobject]$line
}
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$os = Get-CimInstance Win32_OperatingSystem
[ordered]@{ sistema = "$($os.Caption) $($os.Version)"; procesador = $cpu.Name.Trim(); hilos = $cores; memoria_mb = [math]::Round($os.TotalVisibleMemorySize / 1KB); grafica = @((Get-CimInstance Win32_VideoController).Name); segundos = $Window; rondas = $Rounds; resumen = @($summary); medidas = $rows; arranques = $starts } |
    ConvertTo-Json -Depth 6 | Set-Content (Join-Path $Out 'comparativa.json') -Encoding utf8
$summary | Format-List | Out-String | Write-Host
if (@($rows).Count -ne $cases.Count * 2 * $Rounds -or @($starts | Where-Object { $null -eq $_.ms }).Count) { Write-Host '[FALLO] faltan medidas'; exit 1 }
