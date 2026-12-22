# LowEnd frente al modo normal en la misma máquina: CPU y memoria de LightDesktop con el escritorio
# a la vista, tapado por una ventana maximizada y con una a pantalla completa que hace de juego.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
$seconds = 15
Add-Type @"
using System; using System.Collections.Generic; using System.Diagnostics; using System.Runtime.InteropServices; using System.Text;
public static class Threads {
    [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, int id);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr h, out IntPtr text);
    [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr p);
    [DllImport("ntdll.dll")] static extern int NtQueryInformationThread(IntPtr h, int what, out IntPtr value, int size, IntPtr got);
    [DllImport("psapi.dll")] public static extern bool EmptyWorkingSet(IntPtr process);
    // Milisegundos de CPU de cada hilo, por su nombre o, si no tiene, por la biblioteca que lo creó.
    public static Dictionary<string, double> Times(int pid) {
        var result = new Dictionary<string, double>();
        var process = Process.GetProcessById(pid);
        var modules = new List<ProcessModule>(); foreach (ProcessModule m in process.Modules) modules.Add(m);
        foreach (ProcessThread t in process.Threads) {
            string name = ""; IntPtr h = OpenThread(0x0840, false, t.Id);
            if (h != IntPtr.Zero) {
                IntPtr text; if (GetThreadDescription(h, out text) >= 0) { name = Marshal.PtrToStringUni(text); LocalFree(text); }
                if (String.IsNullOrEmpty(name)) {
                    IntPtr start; NtQueryInformationThread(h, 9, out start, IntPtr.Size, IntPtr.Zero);
                    foreach (var m in modules) { long d = start.ToInt64() - m.BaseAddress.ToInt64(); if (d >= 0 && d < m.ModuleMemorySize) name = "(" + m.ModuleName + ")"; }
                }
                CloseHandle(h);
            }
            double ms = 0; try { ms = t.TotalProcessorTime.TotalMilliseconds; } catch {}
            double old; result.TryGetValue(name ?? "", out old); result[name ?? ""] = old + ms;
        }
        return result;
    }
}
"@
$cover = BuildApp 'Ventana' 'using System.Windows.Forms; static class P { [System.STAThread] static void Main() { Application.Run(new Form { Text = "Ventana de prueba", WindowState = FormWindowState.Maximized }); } }'
$game = BuildApp 'Juego' 'using System.Windows.Forms; using System.Drawing; static class P { [System.STAThread] static void Main() { var f = new Form { Text = "Juego de prueba", FormBorderStyle = FormBorderStyle.None, StartPosition = FormStartPosition.Manual, Bounds = Screen.PrimaryScreen.Bounds, BackColor = Color.DarkSlateBlue }; f.Shown += (s, e) => f.Activate(); Application.Run(f); } }'
$cores = [Environment]::ProcessorCount
function Mine() { Get-Process LightDesktop -ErrorAction SilentlyContinue | Sort-Object WorkingSet64 -Descending | Select-Object -First 1 }
function Measure-State([string]$case, [string]$state) {
    $p = Mine; if (-not $p) { Check "$case · $state" $false 'LightDesktop no está'; return }
    $ui = (State).ui; $a = [Threads]::Times($p.Id); $clock = [Diagnostics.Stopwatch]::StartNew(); $p.Refresh(); $cpu = $p.TotalProcessorTime.TotalMilliseconds
    Start-Sleep -Seconds $seconds
    $p.Refresh(); $ms = $clock.Elapsed.TotalMilliseconds; $spent = $p.TotalProcessorTime.TotalMilliseconds - $cpu
    $b = [Threads]::Times($p.Id); $uj = (State).ui
    $raw = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)" -Property WorkingSetPrivate, PrivateBytes
    $row = [ordered]@{ caso = $case; estado = $state; cpu = [math]::Round(100 * $spent / $ms / $cores, 2); mb = [math]::Round($raw.WorkingSetPrivate / 1MB, 1); reservado_mb = [math]::Round($raw.PrivateBytes / 1MB, 1)
        barra = $uj.frames - $ui.frames; fondo = $uj.desktop_frames - $ui.desktop_frames; director = $uj.director_frames - $ui.director_frames }
    $row.hilos = ($b.Keys | ForEach-Object { [pscustomobject]@{ n = $_; ms = $b[$_] - $(if ($a.ContainsKey($_)) { $a[$_] } else { 0 }) } } | Where-Object ms -ge 1 | Sort-Object ms -Descending | Select-Object -First 9 | ForEach-Object { "$($_.n) $([math]::Round($_.ms))" }) -join ', '
    & Data "$case · $state" ([pscustomobject]$row)
    [pscustomobject]$row
}
# Que gastar menos no sea por no pintar: colores distintos y brillo máximo en cada zona de la pantalla.
function Painted([string]$name) {
    $size = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $bmp = New-Object System.Drawing.Bitmap (Join-Path $Out "$name.png")
    $zones = [ordered]@{ barra = @(0, 0, $size.Width, 40); reloj = @([int]($size.Width - 370), 60, 340, 140); fondo = @([int]($size.Width * 0.4), [int]($size.Height * 0.5), 300, 300) }
    $seen = [ordered]@{}
    foreach ($z in $zones.Keys) {
        $x0, $y0, $w, $h = $zones[$z]; $colors = @{}; $max = 0
        for ($x = $x0; $x -lt $x0 + $w; $x += 3) { for ($y = $y0; $y -lt $y0 + $h; $y += 3) { $c = $bmp.GetPixel($x, $y); $colors[$c.ToArgb()] = 1; $max = [math]::Max($max, $c.G) } }
        $seen[$z] = "$($colors.Count) colores, brillo $max"
        if ($z -ne 'fondo') { Check "$name · se pinta: $z" ($colors.Count -gt 20 -and $max -gt 180) $seen[$z] }
    }
    $bmp.Dispose(); & Data "$name · fondo" $seen['fondo']
}
$rows = @()
function Case([string]$case) {
    $rows = @()
    $rows += Measure-State $case 'a la vista'
    $w = Start-Process $cover -PassThru; Start-Sleep -Seconds 5
    $rows += Measure-State $case 'tapado'
    Stop-Process -Id $w.Id -Force
    $w = Start-Process $game -PassThru; Start-Sleep -Seconds 5
    # Al taparse aún queda pendiente el dibujo del siguiente minuto; después, ninguno.
    if ($case -eq 'lowend') { Start-Sleep -Seconds (63 - (Get-Date).Second) }
    $rows += Measure-State $case 'con un juego'
    Shot "$case-juego"
    if ($case -eq 'lowend') {
        $s = (State).system; $p = Mine
        Check 'jugando no se mide' ($s.sampling.mode -eq 'paused') ($s.sampling | ConvertTo-Json -Compress)
        Check 'jugando, prioridad baja' ("$($p.PriorityClass)" -eq 'BelowNormal') "$($p.PriorityClass)"
        # ¿Sirve de algo vaciar la memoria del proceso? Se mira cuánto vuelve sola.
        $before = [math]::Round($p.WorkingSet64 / 1MB, 1); [void][Threads]::EmptyWorkingSet($p.Handle)
        Start-Sleep -Seconds 1; $p.Refresh(); $emptied = [math]::Round($p.WorkingSet64 / 1MB, 1)
        Start-Sleep -Seconds 15; $p.Refresh(); $later = [math]::Round($p.WorkingSet64 / 1MB, 1)
        $later = "$later ($([math]::Round((Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)" -Property WorkingSetPrivate).WorkingSetPrivate / 1MB, 1)) propios)"
    }
    Stop-Process -Id $w.Id -Force
    if ($case -eq 'lowend') {
        Start-Sleep -Seconds 5; $p = Mine; $p.Refresh()
        & Data 'vaciar la memoria al jugar (MB en uso)' "antes $before, vaciada $emptied, a los 15 s $later, al volver al escritorio $([math]::Round($p.WorkingSet64 / 1MB, 1))"
        Check 'al salir del juego, prioridad normal' ("$($p.PriorityClass)" -eq 'Normal') "$($p.PriorityClass)"
    }
    $rows
}
StartLightDesktop @{ performance = @{ low_end = $false } }
[T]::Move(960, 700); Start-Sleep -Seconds 12
Shot 'normal'; Painted 'normal'
$rows += Case 'normal'
& Data 'dibujo por software' "$((State).ui.software_drawing)"
StartLightDesktop @{ performance = @{ low_end = $true } }
[T]::Move(960, 700); Start-Sleep -Seconds 12
Shot 'lowend'; Painted 'lowend'
$low = Case 'lowend'; $rows += $low
# El Director abierto sin tocarlo, y lo que queda de memoria al cerrarlo.
function Post([string]$path, $body) { Invoke-RestMethod "http://127.0.0.1:$(Port)$path" -Method Post -Body ($body | ConvertTo-Json) -ContentType 'application/json' -TimeoutSec 10 | Out-Null }
Post '/api/open' @{ tab = 'director' }; Start-Sleep -Seconds 6
Shot 'lowend-director'
$open = Measure-State 'lowend' 'Director abierto'
Check 'LowEnd: el Director abierto no se redibuja solo' ($open.director -le 8) "$($open.director) dibujos en $seconds s, $($open.cpu) % de CPU"
Post '/api/close' @{}; Start-Sleep -Seconds 6
$rows += $open; $rows += Measure-State 'lowend' 'Director ya cerrado'
foreach ($r in $low) {
    # A la vista puede caer dentro el cambio de minuto: un dibujo de la pantalla entera.
    $clock = if ($r.estado -eq 'a la vista') { 1 } else { 0 }
    Check "LowEnd en reposo: $($r.estado)" ($r.fondo -le $clock -and $r.barra -le 8 -and $r.cpu -le 0.6 + 3 * $r.fondo) "$($r.cpu) % de CPU, $($r.barra) dibujos de la barra y $($r.fondo) del escritorio en $seconds s"
}
foreach ($v in 'con tramado', 'sin tramado') {
    $env:LD_SIN_TRAMADO = if ($v -eq 'sin tramado') { '1' } else { $null }
    StartLightDesktop @{ performance = @{ low_end = $true } }
    Start-Sleep -Seconds 12
    foreach ($gap in 200, 1500) {
        $p = Mine; $a = $p.TotalProcessorTime.TotalMilliseconds; $f = (State).ui
        for ($i = 0; $i -lt 10; $i++) { Post '/api/widget' @{ id = 'x'; title = 'Prueba'; progress = $i / 10 }; Start-Sleep -Milliseconds $gap }
        $p.Refresh(); $g = (State).ui
        & Data "$v, cada $gap ms" "$([math]::Round($p.TotalProcessorTime.TotalMilliseconds - $a)) ms de CPU en $($g.desktop_frames - $f.desktop_frames) dibujos del escritorio y $($g.frames - $f.frames) de la barra"
    }
}
$rows | Select-Object caso, estado, cpu, mb, reservado_mb, barra, fondo | Format-Table -AutoSize | Out-String | Write-Host
Finish
