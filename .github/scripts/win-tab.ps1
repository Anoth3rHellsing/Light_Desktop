# Abre Win+Tab muchas veces con LightDesktop como shell y cuenta cuántas se queda abierto.
# Cierra Explorer: solo para la máquina de pruebas.
param([string]$Exe = 'target\release\LightDesktop.exe', [string]$Out = 'ci-out', [int]$Starts = 2, [int]$Times = 9)
$ErrorActionPreference = 'Continue'
if (-not $env:GITHUB_ACTIONS) { throw 'Solo en la máquina de pruebas: cierra Explorer.' }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path; $Exe = (Resolve-Path $Exe).Path
$env:LIGHTDESKTOP_DATA_DIR = Join-Path $Out 'data'; $env:LIGHTDESKTOP_STARTUP = 'off'
New-Item -ItemType Directory -Force $env:LIGHTDESKTOP_DATA_DIR | Out-Null
@{ first_run_done = $true } | ConvertTo-Json | Set-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Encoding utf8
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null } catch {}
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Threading;
public static class K {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    public static bool Seen(string t) { IntPtr h = FindWindowW(null, t); return h != IntPtr.Zero && IsWindowVisible(h); }
    public static bool Front(string t) { IntPtr h = FindWindowW(null, t); return h != IntPtr.Zero && h == GetForegroundWindow(); }
    public static void Tap(byte vk) { keybd_event(vk, 0, 0, UIntPtr.Zero); Thread.Sleep(60); keybd_event(vk, 0, 2, UIntPtr.Zero); Thread.Sleep(60); }
    public static void WinTab() { keybd_event(0x5B, 0, 0, UIntPtr.Zero); Thread.Sleep(60); Tap(0x09); keybd_event(0x5B, 0, 2, UIntPtr.Zero); }
}
"@
$windowExe = Join-Path $Out 'VentanaCI.exe'; $source = Join-Path $Out 'ventana.cs'
'using System.Windows.Forms; static class P { [System.STAThread] static void Main(string[] a) { Application.Run(new Form { Text = "Prueba " + a[0], Width = 700, Height = 420 }); } }' | Set-Content $source
& (Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe') /nologo /target:winexe "/out:$windowExe" /r:System.Windows.Forms.dll $source | Out-Host
$windows = 1..3 | ForEach-Object { Start-Process $windowExe -ArgumentList $_ -PassThru }
Start-Sleep -Seconds 3; $windows | ForEach-Object { $_.Refresh() }
function Switcher() { $port = (Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'runtime.json') -Raw | ConvertFrom-Json).port; (Invoke-RestMethod "http://127.0.0.1:$port/api/state" -TimeoutSec 10).shell.switcher }
# Dos arranques y no más: aquí se cierra a la fuerza, y tras dos caídas seguidas LightDesktop se
# retira y devuelve Explorer.
$stays = 0; $keys = 0; $total = 0
for ($s = 1; $s -le $Starts; $s++) {
    foreach ($p in @(Get-CimInstance Win32_Process -Filter "Name='LightDesktop.exe'" | Sort-Object { $_.CommandLine -notmatch '--shell-guard' })) { Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue }
    & taskkill.exe /f /im explorer.exe 2>&1 | Out-Null; Start-Sleep -Seconds 3
    Start-Process $Exe -ArgumentList '--shell'
    for ($i = 0; $i -lt 60 -and -not [K]::Seen('LightDesktop Bar'); $i++) { Start-Sleep -Milliseconds 500 }
    Start-Sleep -Seconds 6
    for ($n = 0; $n -lt $Times; $n++) {
        [void][K]::SetForegroundWindow($windows[$n % 3].MainWindowHandle); Start-Sleep -Milliseconds 900
        [K]::WinTab(); Start-Sleep -Milliseconds 2600; $total++
        $state = Switcher; $seen = $state.open -and [K]::Seen('LightDesktop Ventanas'); $front = [K]::Front('LightDesktop Ventanas')
        if ($seen) { $stays++; if ($front) { $keys++ } }
        Write-Host ("[DATO] arranque {0}, vez {1}: abierto {2}, con el teclado {3} · {4}" -f $s, ($n + 1), [bool]$seen, $front, ($state | Select-Object closed, focus | ConvertTo-Json -Compress -Depth 4))
        [K]::Tap(0x1B); Start-Sleep -Milliseconds 700
    }
}
$windows | Stop-Process -Force -ErrorAction SilentlyContinue
$ok = $stays -eq $total -and $keys -eq $total
Write-Host ("[{0}] win-tab abierto {1} de {2}, con el teclado {3}" -f $(if ($ok) { 'OK' } else { 'FALLO' }), $stays, $total, $keys)
if (-not $ok) { exit 1 }
