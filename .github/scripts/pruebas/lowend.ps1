# LowEnd frente al modo normal en la misma máquina: CPU y memoria de LightDesktop con el escritorio
# a la vista, tapado por una ventana maximizada y con una a pantalla completa que hace de juego.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
$seconds = 20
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
$rows = @()
function Case([string]$case) {
    $rows = @()
    $rows += Measure-State $case 'a la vista'
    $w = Start-Process $cover -PassThru; Start-Sleep -Seconds 5
    $rows += Measure-State $case 'tapado'
    Stop-Process -Id $w.Id -Force
    $w = Start-Process $game -PassThru; Start-Sleep -Seconds 5
    $rows += Measure-State $case 'con un juego'
    Shot "$case-juego"
    if ($case -eq 'lowend') {
        $s = State; $p = Mine
        Check 'jugando no se mide' ($s.sampling.mode -eq 'paused') ($s.sampling | ConvertTo-Json -Compress)
        Check 'jugando, prioridad baja' ("$($p.PriorityClass)" -eq 'BelowNormal') "$($p.PriorityClass)"
        # ¿Sirve de algo vaciar la memoria del proceso? Se mira cuánto vuelve sola.
        $before = [math]::Round($p.WorkingSet64 / 1MB, 1); [void][Threads]::EmptyWorkingSet($p.Handle)
        Start-Sleep -Seconds 1; $p.Refresh(); $emptied = [math]::Round($p.WorkingSet64 / 1MB, 1)
        Start-Sleep -Seconds 15; $p.Refresh(); $later = [math]::Round($p.WorkingSet64 / 1MB, 1)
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
Shot 'normal'
$rows += Case 'normal'
& Data 'dibujo por software' "$((State).ui.software_drawing)"
StartLightDesktop @{ performance = @{ low_end = $true } }
[T]::Move(960, 700); Start-Sleep -Seconds 12
Shot 'lowend'
$low = Case 'lowend'; $rows += $low
foreach ($r in $low) {
    Check "LowEnd en reposo: $($r.estado)" ($r.cpu -le 0.6 -and $r.fondo -le 2 -and $r.barra -le 8) "$($r.cpu) % de CPU, $($r.barra) dibujos de la barra y $($r.fondo) del escritorio en $seconds s"
}
$rows | Select-Object caso, estado, cpu, mb, reservado_mb, barra, fondo | Format-Table -AutoSize | Out-String | Write-Host
Finish
