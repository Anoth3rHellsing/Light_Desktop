# Lo que comparten las pruebas sueltas. Al principio de cada una:
#   param([string]$Exe, [string]$Out)
#   . (Join-Path $PSScriptRoot 'comun.ps1')
# y al final: Finish
$ErrorActionPreference = 'Continue'
$script:failures = 0
$env:LIGHTDESKTOP_DATA_DIR = Join-Path $Out 'data'; $env:LIGHTDESKTOP_STARTUP = 'off'
New-Item -ItemType Directory -Force $env:LIGHTDESKTOP_DATA_DIR | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null } catch {}
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Threading;
public static class T {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    // La región de la isla puede ser mucho menor que la ventana que la contiene.
    [StructLayout(LayoutKind.Sequential)] struct Box { public int L, T, R, B; }
    [DllImport("gdi32.dll")] static extern IntPtr CreateRectRgn(int l, int t, int r, int b);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr obj);
    [DllImport("gdi32.dll")] static extern int GetRgnBox(IntPtr region, out Box box);
    [DllImport("user32.dll")] static extern int GetWindowRgn(IntPtr window, IntPtr region);
    public static int MaskHeight(string title) {
        var r = CreateRectRgn(0, 0, 0, 0);
        try {
            Box box;
            if (GetWindowRgn(ByTitle(title), r) == 0 || GetRgnBox(r, out box) == 0) return -1;
            return box.B - box.T;
        } finally { DeleteObject(r); }
    }
    public static IntPtr ByTitle(string t) { return FindWindowW(null, t); }
    public static IntPtr ByClass(string c) { return FindWindowW(c, null); }
    public static bool Seen(string t) { IntPtr h = FindWindowW(null, t); return h != IntPtr.Zero && IsWindowVisible(h); }
    public static bool IsShown(string c) { IntPtr h = FindWindowW(c, null); return h != IntPtr.Zero && IsWindowVisible(h); }
    public static void Move(int x, int y) { SetCursorPos(x, y); mouse_event(1, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(120); }
    public static void Click(int x, int y) { Move(x, y); mouse_event(2, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60); mouse_event(4, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(200); }
    public static void RightClick(int x, int y) { Move(x, y); mouse_event(8, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60); mouse_event(16, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(200); }
    public static void Press(int x, int y) { Move(x, y); mouse_event(2, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(120); }
    public static void Release() { mouse_event(4, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(200); }
    // Con el botón pulsado, despacio, como una persona.
    public static void Glide(int x, int y, int tx, int ty) { for (int i = 1; i <= 20; i++) { SetCursorPos(x + (tx - x) * i / 20, y + (ty - y) * i / 20); mouse_event(1, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(25); } }
    [StructLayout(LayoutKind.Sequential)] struct AppBar { public int size; public IntPtr hwnd; public uint message, edge; public int l, t, r, b; public IntPtr param; }
    [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint m, ref AppBar d);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    // ¿Está la barra de Windows en «ocultar automáticamente»?
    public static bool AutoHide() { AppBar d = new AppBar(); d.size = Marshal.SizeOf(d); return ((int)SHAppBarMessage(4, ref d) & 1) != 0; }
    // «Salir del Explorador»: se cierra por las buenas y guarda cómo tiene su barra.
    public static bool LeaveExplorer() { return PostMessageW(FindWindowW("Shell_TrayWnd", null), 0x400 + 436, IntPtr.Zero, IntPtr.Zero); }
    public static void Tap(byte vk) { keybd_event(vk, 0, 0, UIntPtr.Zero); Thread.Sleep(60); keybd_event(vk, 0, 2, UIntPtr.Zero); Thread.Sleep(60); }
}
"@
function Check([string]$name, [bool]$ok, [string]$detail = '') {
    if (-not $ok) { $script:failures++ }
    Write-Host ("[{0}] {1} {2}" -f $(if ($ok) { 'OK' } else { 'FALLO' }), $name, $detail)
}
# En el `catch` del bloque de una prueba: sin él, un error a medias se salta lo que queda y sale en verde.
function Broken($problem) { Check 'sin-cortes' $false "$($problem.Exception.Message) · $($problem.ScriptStackTrace -replace '\s*\n\s*', ' < ')" }
function Dato([string]$name, $value) { Write-Host ("[DATO] {0}: {1}" -f $name, $(if ($value -is [string]) { $value } else { $value | ConvertTo-Json -Compress -Depth 8 })) }
function Shot([string]$name) {
    $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height; $g = [System.Drawing.Graphics]::FromImage($bmp)
    try { $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size); $bmp.Save((Join-Path $Out "$name.png")) } catch { Write-Host "Captura '$name' fallida: $_" } finally { $g.Dispose(); $bmp.Dispose() }
}
function WaitFor([scriptblock]$condition, [int]$seconds = 20) {
    for ($i = 0; $i -lt $seconds * 4; $i++) { if (& $condition) { return $true }; Start-Sleep -Milliseconds 250 }
    return $false
}
# Compila un programa de C# (WinForms) para hacer de «otra aplicación». Devuelve la ruta del .exe.
function BuildApp([string]$name, [string]$source, [string[]]$options = @()) {
    $file = Join-Path $Out "$name.cs"; $exe = Join-Path $Out "$name.exe"; Set-Content $file $source -Encoding utf8
    & (Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe') /nologo /target:winexe "/out:$exe" /r:System.Windows.Forms.dll /r:System.Drawing.dll @options $file | Out-Host
    return $exe
}
# Y espera a que se vaya del todo: mientras el anterior no suelta su candado, uno nuevo cree que ya hay
# otro en marcha y se retira sin decir nada.
function CloseLightDesktop() {
    $old = @(Get-Process LightDesktop -ErrorAction SilentlyContinue)
    Get-CimInstance Win32_Process -Filter "Name='LightDesktop.exe'" | Sort-Object { $_.CommandLine -notmatch '--shell-guard' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    foreach ($p in $old) { try { [void]$p.WaitForExit(10000) } catch { } }
}
# Arranca LightDesktop encima de Explorer, o como shell (cierra Explorer) con -Shell.
# Ojo: tras dos caídas seguidas como shell se retira solo; no lo arranques así más de dos veces.
function StartLightDesktop([hashtable]$config = @{}, [switch]$Shell) {
    CloseLightDesktop
    $config['first_run_done'] = $true
    $config | ConvertTo-Json -Depth 8 | Set-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Encoding utf8
    if ($Shell) { & taskkill.exe /f /im explorer.exe 2>&1 | Out-Null; Start-Sleep -Seconds 3; Start-Process $Exe -ArgumentList '--shell' } else { Start-Process $Exe }
    $up = WaitFor { [T]::Seen('LightDesktop Bar') } 40
    Start-Sleep -Seconds 4
    Check 'arranca' $up $(if (-not $up) { "en marcha: $(@(Get-CimInstance Win32_Process -Filter "Name='LightDesktop.exe'" | ForEach-Object { "$($_.ProcessId) $($_.CommandLine)" }) -join ' · ')" })
}
# El tamaño de texto de Windows. La que lo toque acaba con `RestoreText`.
$textKey = 'HKCU:\Software\Microsoft\Accessibility'; $textKeyMissing = -not (Test-Path $textKey)
$textBefore = (Get-ItemProperty $textKey -Name TextScaleFactor -ErrorAction SilentlyContinue).TextScaleFactor
function SetText([int]$percent) { if (-not (Test-Path $textKey)) { New-Item $textKey -Force | Out-Null }; Set-ItemProperty $textKey -Name TextScaleFactor -Value $percent -Type DWord }
function RestoreText() {
    if ($null -ne $textBefore) { SetText $textBefore } else { Remove-ItemProperty $textKey -Name TextScaleFactor -ErrorAction SilentlyContinue }
    if ($textKeyMissing) { CloseLightDesktop; Remove-Item $textKey -Force -ErrorAction SilentlyContinue }
}
function Port() { (Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'runtime.json') -Raw | ConvertFrom-Json).port }
function State() { Invoke-RestMethod "http://127.0.0.1:$(Port)/api/state" -TimeoutSec 10 }
function Finish() { CloseLightDesktop; exit $(if ($script:failures) { 1 } else { 0 }) }
