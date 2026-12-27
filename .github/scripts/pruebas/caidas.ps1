# Si LightDesktop se cae (perder la gráfica, un error suyo, algo nativo) queda escrito y se vuelve a
# abrir como estaba, también a mitad de la prueba del modo shell. Y si no hay forma, deja de insistir.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class C {
    [DllImport("user32.dll")] static extern IntPtr GetShellWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint ms, out IntPtr r);
    public static uint ShellPid() { uint pid = 0; IntPtr h = GetShellWindow(); if (h != IntPtr.Zero) GetWindowThreadProcessId(h, out pid); return pid; }
    public static bool Power(IntPtr h, int what) { IntPtr r; return SendMessageTimeoutW(h, 0x218, (IntPtr)what, IntPtr.Zero, 2, 5000, out r) != IntPtr.Zero; }
}
"@
$order = Join-Path $Out 'caida.txt'; $env:LIGHTDESKTOP_CRASH_FILE = $order
$log = Join-Path $env:LIGHTDESKTOP_DATA_DIR 'caidas.log'
function Shell() { $id = [C]::ShellPid(); if ($id) { try { (Get-Process -Id $id).ProcessName } catch { '' } } else { '' } }
function Current() { try { [int](Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'runtime.json') -Raw | ConvertFrom-Json).pid } catch { 0 } }
function Alive([int]$id) { [bool](Get-Process -Id $id -ErrorAction SilentlyContinue) }
# El que atiende ahora, con la barra puesta, si no es el de antes.
function Next([int]$old) {
    $null = WaitFor { $script:now = Current; $now -ne 0 -and $now -ne $old -and (Alive $now) -and [T]::Seen('LightDesktop Bar') } 40
    if ($now -eq $old -or -not (Alive $now)) { 0 } else { $now }
}
# Provoca la caída y dice cuánto tarda en volver a haber barra.
function Fall([string]$what, [string]$name, [string]$cause, [string]$mode) {
    $old = Current; $clock = [Diagnostics.Stopwatch]::StartNew()
    Set-Content $order $what
    $new = Next $old; $took = $clock.Elapsed.TotalSeconds
    Check "$name`: se vuelve a abrir" ($new -ne 0) ("{0} -> {1} en {2:n1} s" -f $old, $new, $took)
    Start-Sleep -Seconds 3
    $last = try { (State).crashes.last } catch { $null }
    Check "$name`: queda escrito por qué" ($last.cause -eq $cause -and $last.mode -eq $mode -and $last.pid -eq $old) ($last | ConvertTo-Json -Compress)
}
function Mains() { @(Get-CimInstance Win32_Process -Filter "Name='LightDesktop.exe'" | Where-Object { $_.CommandLine -notmatch '--shell-guard|--update-guard' }).Count }
function ShellLog() { Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'shell.log') -Raw -ErrorAction SilentlyContinue }
$hides = [T]::AutoHide()
try {
    # --- Encima de Explorer ---
    StartLightDesktop @{}
    Fall 'gpu' 'gráfica' 'gráfica' 'normal'
    Shot '1-tras-perder-la-grafica'
    Fall 'panic' 'error propio' 'error interno' 'normal'
    Check 'nada privado en el registro' (-not ((Get-Content $log -Raw) -match 'alguien|secreto|título|Users')) (Get-Content $log -Tail 1)
    Fall 'native' 'fallo nativo' 'fallo externo' 'normal'
    Check 'fallo nativo: dice cuál y dónde' ((State).crashes.last.what -match '^c0000005 LightDesktop\.exe\+[0-9a-f]+$') (State).crashes.last.what
    Check 'uno solo en marcha' ((Mains) -eq 1) "$(Mains)"
    # La cuarta seguida ya no.
    Start-Sleep -Seconds 2; $old = Current; Set-Content $order 'gpu'
    $null = WaitFor { -not (Alive $old) } 15; Start-Sleep -Seconds 8
    Check 'a la cuarta deja de insistir' ((Mains) -eq 0) "$(Mains) en marcha"
    Check 'y la barra de Windows vuelve' ([T]::IsShown('Shell_TrayWnd'))
    Dato 'caidas.log' (Get-Content $log -Raw)
    Remove-Item $log
    # Cerrándolo a propósito, un fallo de última hora no lo vuelve a abrir.
    foreach ($what in 'panic', 'native') {
        StartLightDesktop @{}; Start-Sleep -Seconds 2; $old = Current; Set-Content $order "salir $what"
        $null = WaitFor { -not (Alive $old) } 15; Start-Sleep -Seconds 6
        Check "al cerrarlo, un fallo ($what) no lo vuelve a abrir" ((Mains) -eq 0 -and [T]::IsShown('Shell_TrayWnd')) "$(Mains) en marcha · $(Get-Content $log -Tail 1 -ErrorAction SilentlyContinue)"
    }
    Remove-Item $log -ErrorAction SilentlyContinue

    # --- Probando el modo shell ---
    Start-Process $Exe -ArgumentList '--shell-try'
    Check 'prueba del modo shell' (WaitFor { (Shell) -eq 'LightDesktop' } 45) (Shell)
    Start-Sleep -Seconds 4
    Fall 'gpu' 'gráfica, probando' 'gráfica' 'prueba de shell'
    Check 'gráfica, probando: sigue LightDesktop aunque sea el primer minuto' ((Shell) -eq 'LightDesktop' -and -not (Get-Process explorer -ErrorAction SilentlyContinue)) (Shell)
    Shot '2-grafica-probando'

    # La vuelta de la suspensión: lo que manda Windows, a mano.
    $session = [T]::ByTitle('LightDesktop Sesion'); $before = (State).ui.frames
    $sent = [C]::Power($session, 4) -and [C]::Power($session, 0x12)
    Start-Sleep -Seconds 2; $after = State
    Check 'vuelta de la suspensión: se nota y sigue' ($sent -and (ShellLog) -match 'el equipo se suspende' -and (ShellLog) -match 'vuelta de la suspensión' -and $after.ui.frames -gt $before) "dibujos: $before -> $($after.ui.frames)"

    Start-Sleep -Seconds 58
    Fall 'panic' 'error propio, probando' 'error interno' 'prueba de shell'
    Check 'error propio, pasado el primer minuto: sigue la prueba' ((Shell) -eq 'LightDesktop' -and -not (Get-Process explorer -ErrorAction SilentlyContinue)) (Shell)
    Shot '3-error-probando'
    # Y otra nada más arrancar: ahora sí vuelve Explorer.
    $old = Current; Set-Content $order 'panic'
    Check 'error propio en el primer minuto: vuelve Explorer' (WaitFor { (Shell) -eq 'explorer' } 40) (Shell)
    Check 'con LightDesktop encima' ((Next $old) -ne 0 -and (Shell) -eq 'explorer') "$(Current)"
    Dato 'caidas.log' (Get-Content $log -Raw)

    # --- La gráfica no vuelve nunca: la sesión acaba con Explorer, no dando vueltas ---
    CloseLightDesktop; Remove-Item $log
    Start-Process $Exe -ArgumentList '--shell-try'
    $null = WaitFor { (Shell) -eq 'LightDesktop' } 45; Start-Sleep -Seconds 3
    $clock = [Diagnostics.Stopwatch]::StartNew(); Set-Content $order 'siempre gpu'
    $null = WaitFor { (Shell) -eq 'explorer' } 60; Remove-Item $order
    $lines = @(Get-Content $log)
    Check 'sin gráfica que valga: vuelve Explorer' ((Shell) -eq 'explorer') ("{0} en {1:n1} s" -f (Shell), $clock.Elapsed.TotalSeconds)
    Check 'tras cuatro intentos, y todos se entienden como la gráfica' ($lines.Count -eq 4 -and @($lines -match '\| gráfica \|').Count -eq 4) ($lines -join ' · ')
    Dato 'shell.log' (ShellLog)
    Start-Sleep -Seconds 6; Shot '4-final'
    # Ni cerrarlo a la fuerza ni caerse sin Explorer delante hace olvidar cómo estaba la barra de Windows.
    $kept = Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'taskbar_state.json') -Raw -ErrorAction SilentlyContinue
    Check 'recuerda cómo estaba la barra de Windows' ($kept -and ($kept | ConvertFrom-Json).autohide -eq $hides) "antes: $hides · apuntado: $kept"
    CloseLightDesktop; & $Exe --restore | Out-Host
    Check 'y la deja igual' ([T]::AutoHide() -eq $hides -and [T]::IsShown('Shell_TrayWnd')) "ocultar automáticamente: $([T]::AutoHide())"
} catch { Broken $_ }
Finish
