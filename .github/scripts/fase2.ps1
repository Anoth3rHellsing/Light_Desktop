# Investigación de la fase 2 del modo shell (issues 15, 16 y 17): qué sigue funcionando sin Explorer.
# Se ejecuta dos veces, con Explorer y con LightDesktop como shell, y se comparan las respuestas.
# No aprueba ni suspende nada: anota datos en fase2-<etiqueta>.json.
param([string]$Label, [string]$Out, [string]$WindowExe)
$ErrorActionPreference = 'Continue'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class F2 {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int n);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool r);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    public static string Name(IntPtr h) {
        var c = new StringBuilder(256); var t = new StringBuilder(256); uint pid;
        GetClassNameW(h, c, 256); GetWindowTextW(h, t, 256); GetWindowThreadProcessId(h, out pid);
        string exe = "?"; try { exe = System.Diagnostics.Process.GetProcessById((int)pid).ProcessName; } catch {}
        return exe + " | " + c + " | " + t;
    }
    // Ventanas que se ven de verdad: visibles, con tamaño y sin "cloak" del compositor.
    public static List<string> Seen() {
        var list = new List<string>();
        EnumWindows((h, l) => {
            int cloak = 0; DwmGetWindowAttribute(h, 14, out cloak, 4); RECT r; GetWindowRect(h, out r);
            if (IsWindowVisible(h) && cloak == 0 && r.R - r.L > 1 && r.B - r.T > 1) list.Add(Name(h) + " | " + r.L + "," + r.T + "," + r.R + "," + r.B);
            return true;
        }, IntPtr.Zero);
        return list;
    }
    public static IntPtr OfPid(int wanted) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => { uint pid; GetWindowThreadProcessId(h, out pid); if (pid == wanted && IsWindowVisible(h)) { found = h; return false; } return true; }, IntPtr.Zero);
        return found;
    }
    public static string Rect(IntPtr h) { RECT r; GetWindowRect(h, out r); return r.L + "," + r.T + "," + r.R + "," + r.B; }
    public static void Down(byte vk) { keybd_event(vk, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(60); }
    public static void Up(byte vk) { keybd_event(vk, 0, 2, UIntPtr.Zero); System.Threading.Thread.Sleep(60); }
    // Las flechas son teclas extendidas: sin la marca, el sistema las toma por las del teclado numérico.
    public static void WinArrow(byte vk) { Down(0x5B); keybd_event(vk, 0, 1, UIntPtr.Zero); System.Threading.Thread.Sleep(60); keybd_event(vk, 0, 3, UIntPtr.Zero); System.Threading.Thread.Sleep(60); Up(0x5B); }
    public static void Place(IntPtr h, int x, int y, int w, int hh) { MoveWindow(h, x, y, w, hh, true); SetForegroundWindow(h); }
    public static void Drag(int x, int y, int tx, int ty) {
        SetCursorPos(x, y); System.Threading.Thread.Sleep(150); mouse_event(2, 0, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(150);
        for (int i = 1; i <= 25; i++) { SetCursorPos(x + (tx - x) * i / 25, y + (ty - y) * i / 25); System.Threading.Thread.Sleep(20); }
        System.Threading.Thread.Sleep(700); mouse_event(4, 0, 0, 0, UIntPtr.Zero);
    }
    public static void Close(IntPtr h) { PostMessageW(h, 0x10, IntPtr.Zero, IntPtr.Zero); }
}
"@
$found = [ordered]@{ etiqueta = $Label }
function Note([string]$name, $value) { $found[$name] = $value; $found | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $Out "fase2-$Label.json") -Encoding utf8; Write-Host ("[DATO] {0} · {1}: {2}" -f $Label, $name, ($value | ConvertTo-Json -Compress -Depth 5)) }
function Shot([string]$name) {
    try {
        $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
        $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height; $g = [System.Drawing.Graphics]::FromImage($bmp)
        $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
        $bmp.Save((Join-Path $Out "14-fase2-$Label-$name.png"), [System.Drawing.Imaging.ImageFormat]::Png); $g.Dispose(); $bmp.Dispose()
    } catch {}
}
# Lo que aparece en pantalla al hacer algo.
function NewWindows([scriptblock]$action, [int]$seconds) {
    $before = [F2]::Seen(); $result = & $action
    $new = @()
    for ($i = 0; $i -lt $seconds * 2; $i++) { Start-Sleep -Milliseconds 500; $new = @([F2]::Seen() | Where-Object { $before -notcontains $_ }); if ($new.Count) { break } }
    Start-Sleep -Seconds 2
    return [ordered]@{ resultado = "$result"; ventanas = @([F2]::Seen() | Where-Object { $before -notcontains $_ }) }
}
# Sin Explorer hay llamadas que no vuelven nunca: cada una va en su proceso y con límite de tiempo.
$activator = Join-Path $Out 'fase2-activar.ps1'
@'
param([string]$Mode, [string]$Target, [string]$Arguments)
if ($Mode -eq 'abrir') { (New-Object -ComObject Shell.Application).ShellExecute($Target, $Arguments); 'enviado'; exit }
Add-Type @"
using System; using System.Runtime.InteropServices;
[ComImport, Guid("45BA127D-10A8-46EA-8AB7-56EA9078943C")] public class F2Activator {}
[ComImport, Guid("2e941141-7f97-4756-ba1d-9decde894a3d"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IF2Activation { [PreserveSig] int ActivateApplication([MarshalAs(UnmanagedType.LPWStr)] string id, [MarshalAs(UnmanagedType.LPWStr)] string args, int options, out uint pid); }
public static class F2App { public static string Activate(string id) { uint pid = 0; int hr = ((IF2Activation)new F2Activator()).ActivateApplication(id, null, 2, out pid); return "0x" + hr.ToString("X8") + " pid " + pid; } }
"@
[F2App]::Activate($Target)
'@ | Set-Content $activator -Encoding utf8BOM
$ps51 = Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe'
function Limited([string]$script, [string]$arguments, [int]$seconds = 20) {
    $text = Join-Path $Out 'fase2-salida.txt'
    # Windows PowerShell no puede heredar la lista de módulos de PowerShell 7.
    $modules = $env:PSModulePath; $env:PSModulePath = $null
    try { $p = Start-Process $ps51 -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$script`" $arguments" -WindowStyle Hidden -PassThru -RedirectStandardOutput $text } finally { $env:PSModulePath = $modules }
    $ended = $p.WaitForExit($seconds * 1000)
    if (-not $ended) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 500 }
    $said = "$(Get-Content $text -Raw -Encoding utf8 -ErrorAction SilentlyContinue)".Trim()
    if ($ended) { return $said } else { return "SIN RESPUESTA en $seconds s. $said" }
}
function CloseSettings { Get-Process SystemSettings -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Seconds 2 }

$shellParts = 'explorer', 'sihost', 'ShellExperienceHost', 'StartMenuExperienceHost', 'SearchHost', 'ShellHost', 'ApplicationFrameHost', 'RuntimeBroker', 'TextInputHost', 'svchost', 'ctfmon'
$running = [ordered]@{}
foreach ($part in $shellParts) { $running[$part] = @(Get-Process $part -ErrorAction SilentlyContinue).Count }
Note 'procesos' $running
Note 'windows' ((Get-CimInstance Win32_OperatingSystem).Caption + ' ' + [Environment]::OSVersion.Version)
Note 'servicios' (@(Get-Service WSearch, WpnService, 'WpnUserService*', 'cbdhsvc*', ShellHWDetection -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Name)=$($_.Status)/$($_.StartType)" }) -join ' ')

# --- 16: Ajustes y apps de la Store ---
Note 'ajustes-enlace' (NewWindows { Limited $activator '-Mode abrir -Target ms-settings:network' } 12); Shot 'ajustes'
CloseSettings
Note 'ajustes-activador' (NewWindows { Limited $activator '-Mode activar -Target windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel' } 12)
CloseSettings
$store = @(Get-StartApps | Where-Object { $_.AppID -match '!' })
Note 'apps-empaquetadas' @($store | ForEach-Object { "$($_.Name) = $($_.AppID)" })
$sample = $store | Where-Object { $_.AppID -match 'WindowsTerminal|SecHealthUI|Notepad|Calculator' } | Select-Object -First 1
if ($sample) {
    $known = @(Get-Process | ForEach-Object Id)
    Note 'app-appsfolder' (NewWindows { Limited $activator "-Mode abrir -Target shell:AppsFolder\$($sample.AppID)" } 12)
    Get-Process | Where-Object { $known -notcontains $_.Id -and $_.ProcessName -match 'WindowsTerminal|SecHealthUI|Notepad|Calculator' } | Stop-Process -Force -ErrorAction SilentlyContinue; Start-Sleep -Seconds 2
    Note 'app-activador' (NewWindows { Limited $activator "-Mode activar -Target $($sample.AppID)" } 12)
    Get-Process | Where-Object { $known -notcontains $_.Id -and $_.ProcessName -match 'WindowsTerminal|SecHealthUI|Notepad|Calculator' } | Stop-Process -Force -ErrorAction SilentlyContinue; Start-Sleep -Seconds 2
}

# Una app corriente del menú Inicio (sin paquete), por los dos caminos que usa LightDesktop.
$plain = Get-StartApps | Where-Object { $_.AppID -notmatch '!|^http' -and $_.Name -match 'Firefox|Chrome|Paint|Character Map' } | Select-Object -First 1
if ($plain) {
    Note 'app-corriente' "$($plain.Name) = $($plain.AppID)"
    foreach ($way in @(@('directo', "-Mode abrir -Target `"shell:AppsFolder\$($plain.AppID)`""), @('explorer', "-Mode abrir -Target explorer.exe -Arguments `"shell:AppsFolder\$($plain.AppID)`""))) {
        $known = @(Get-Process | ForEach-Object Id)
        Note "app-corriente-$($way[0])" (NewWindows { Limited $activator $way[1] } 12)
        Get-Process firefox, chrome, mspaint, charmap -ErrorAction SilentlyContinue | Where-Object { $known -notcontains $_.Id } | Stop-Process -Force -ErrorAction SilentlyContinue
    }
}

# Paneles clásicos que harían el mismo papel que las páginas de Ajustes.
$classic = [ordered]@{}
foreach ($panel in 'desk.cpl', 'mmsys.cpl', 'ncpa.cpl', 'powercfg.cpl', 'main.cpl', 'appwiz.cpl', 'timedate.cpl', 'intl.cpl', 'sysdm.cpl', 'inetcpl.cpl', 'printers', 'userpasswords2') {
    $before = @(Get-Process | ForEach-Object Id)
    $classic[$panel] = (NewWindows { Limited $activator "-Mode abrir -Target control.exe -Arguments $panel" } 6).ventanas
    Get-Process rundll32, control, SystemSettings, SystemPropertiesComputerName, Netplwiz, explorer -ErrorAction SilentlyContinue | Where-Object { $before -notcontains $_.Id } | Stop-Process -Force -ErrorAction SilentlyContinue
    if ($Label -eq 'explorer') { (New-Object -ComObject Shell.Application).Windows() | ForEach-Object { try { $_.Quit() } catch {} } }
    Start-Sleep -Milliseconds 700
}
Note 'paneles-clasicos' $classic

# --- 15: notificaciones. WinRT solo se alcanza desde Windows PowerShell 5.1 ---
$toast = Join-Path $Out 'fase2-aviso.ps1'
@'
param([string]$Mode)
$ErrorActionPreference = 'Stop'
[void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
[void][Windows.UI.Notifications.Management.UserNotificationListener, Windows.UI.Notifications.Management, ContentType = WindowsRuntime]
[void][Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom, ContentType = WindowsRuntime]
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$id = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
$asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
function Await($op, [type]$type) { $t = $asTask.MakeGenericMethod($type).Invoke($null, @($op)); if ($t.Wait(8000)) { $t.Result } else { throw 'sin respuesta en 8 s' } }
if ($Mode -eq 'enviar') {
    $xml = New-Object Windows.Data.Xml.Dom.XmlDocument
    $xml.LoadXml('<toast duration="long"><visual><binding template="ToastGeneric"><text>Aviso de CI</text><text>Enviado para saber si se ve</text></binding></visual></toast>')
    $n = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($id)
    "permiso del emisor: $($n.Setting)"
    $n.Show((New-Object Windows.UI.Notifications.ToastNotification $xml))
} else {
    try { "guardados en el historial: $(@([Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory($id)).Count)" } catch { "historial: $($_.Exception.Message)" }
    try {
        $l = [Windows.UI.Notifications.Management.UserNotificationListener]::Current
        "acceso de escucha: $($l.GetAccessStatus())"
        "al pedirlo: $(Await $l.RequestAccessAsync() ([Windows.UI.Notifications.Management.UserNotificationListenerAccessStatus]))"
        $list = Await $l.GetNotificationsAsync([Windows.UI.Notifications.NotificationKinds]::Toast) ([System.Collections.Generic.IReadOnlyList[Windows.UI.Notifications.UserNotification]])
        "avisos leídos: $($list.Count)"
        foreach ($u in $list) { $b = $u.Notification.Visual.GetBinding([Windows.UI.Notifications.KnownNotificationBindings]::ToastGeneric); "leído: $(@($b.GetTextElements() | ForEach-Object Text) -join ' / ')" }
    } catch { "escucha: $($_.Exception.GetBaseException().Message)" }
}
'@ | Set-Content $toast -Encoding utf8BOM
Note 'aviso-en-pantalla' (NewWindows { Limited $toast '-Mode enviar' } 8); Shot 'aviso'
Note 'aviso-lectura' @((Limited $toast '-Mode leer' 45) -split "`r?`n")

# --- 17: cambio de ventana y acople ---
$a = Start-Process $WindowExe -PassThru; Start-Sleep -Seconds 2
$b = Start-Process $WindowExe -ArgumentList 'max' -PassThru; Start-Sleep -Seconds 2
$ha = [F2]::OfPid($a.Id); $hb = [F2]::OfPid($b.Id)
$front = { switch ([F2]::GetForegroundWindow()) { $ha { 'A' } $hb { 'B' } default { [F2]::Name($_) } } }
[F2]::Place($ha, 300, 200, 700, 420); Start-Sleep -Milliseconds 500; [void](& $front)
$from = & $front; $seenBefore = [F2]::Seen()
[F2]::Down(0x12); [F2]::Down(0x09); [F2]::Up(0x09); Start-Sleep -Milliseconds 1200
$switcher = @([F2]::Seen() | Where-Object { $seenBefore -notcontains $_ }); Shot 'alt-tab'
[F2]::Up(0x12); Start-Sleep -Seconds 1
Note 'alt-tab' ([ordered]@{ delante_antes = $from; delante_despues = (& $front); selector = $switcher })
Stop-Process -Id $b.Id -Force; Start-Sleep -Seconds 1
$snap = [ordered]@{}
foreach ($k in @(@('izquierda', 0x25), @('derecha', 0x27), @('arriba', 0x26), @('abajo', 0x28))) {
    [F2]::Place($ha, 300, 200, 700, 420); Start-Sleep -Milliseconds 700
    [F2]::WinArrow([byte]$k[1]); Start-Sleep -Seconds 2; $snap[$k[0]] = [F2]::Rect($ha); if ($k[0] -eq 'izquierda') { Shot 'acople' }
    [F2]::Down(0x1B); [F2]::Up(0x1B)
}
Note 'win-flechas' $snap
if ([F2]::Rect($ha) -match '-32000') { [void](Add-Type -PassThru -Name F2Show -Namespace X -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);')::ShowWindow($ha, 9); Start-Sleep -Seconds 1 }
[F2]::Place($ha, 300, 200, 700, 420); Start-Sleep -Milliseconds 700
[F2]::Drag(560, 214, 0, 500); Start-Sleep -Seconds 2
Note 'arrastrar-al-borde' ([F2]::Rect($ha)); [F2]::Down(0x1B); [F2]::Up(0x1B)
Note 'win-tab' (NewWindows { [F2]::Down(0x5B); [F2]::Down(0x09); [F2]::Up(0x09); [F2]::Up(0x5B) } 4); Shot 'win-tab'
[F2]::Down(0x1B); [F2]::Up(0x1B)
Note 'zona-de-trabajo' "$([System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea)"
Stop-Process -Id $a.Id -Force -ErrorAction SilentlyContinue
