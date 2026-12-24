# Como shell: Configuración, que sin Explorer no se deja cerrar, y el icono de Bluetooth.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class A {
    delegate bool Each(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each p, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr w, Each p, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
    static string Class(IntPtr h) { var s = new StringBuilder(200); GetClassNameW(h, s, 200); return s.ToString(); }
    static string Text(IntPtr h) { var s = new StringBuilder(300); GetWindowTextW(h, s, 300); return s.ToString(); }
    static string Exe(IntPtr h) { uint pid; GetWindowThreadProcessId(h, out pid); try { return System.Diagnostics.Process.GetProcessById((int)pid).ProcessName; } catch { return ""; } }
    public static List<string> All(string pattern) {
        var list = new List<string>(); var re = new System.Text.RegularExpressions.Regex(pattern, System.Text.RegularExpressions.RegexOptions.IgnoreCase);
        EnumWindows((h, l) => { string s = (IsWindowVisible(h) ? "vista" : "oculta") + " | " + Exe(h) + " | " + Class(h) + " | " + Text(h);
            if (Class(h) == "#32770") EnumChildWindows(h, (c, m) => { if (Text(c) != "") s += " · " + Text(c); return true; }, IntPtr.Zero);
            if (re.IsMatch(s)) list.Add(s); return true; }, IntPtr.Zero);
        return list;
    }
}
"@
$system = Join-Path $env:WINDIR 'System32'
Dato 'windows' "$((Get-CimInstance Win32_OperatingSystem).Caption) $([Environment]::OSVersion.Version)"
foreach ($file in 'DevicePairingWizard.exe', 'fsquirt.exe', 'bthprops.cpl', 'stobject.dll', 'BluetoothApis.dll', 'BthpanContextHandler.dll', 'bthudtask.exe') {
    $path = Join-Path $system $file; if (-not (Test-Path $path)) { Dato $file 'no está'; continue }
    $text = [Text.Encoding]::Unicode.GetString([IO.File]::ReadAllBytes($path)); $odd = [Text.Encoding]::Unicode.GetString([IO.File]::ReadAllBytes($path), 1, (Get-Item $path).Length - 1)
    $found = @([regex]::Matches($text + $odd, '[\x20-\x7e]{6,}') | ForEach-Object Value | Where-Object { $_ -match 'ms-settings|WindowClass|NotificationArea|fsquirt|DevicePairing|control\.exe' } | Select-Object -Unique -First 25)
    Dato $file $found
}
$opener = BuildApp 'Abridor' 'using System; using System.Runtime.InteropServices; static class P { [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern IntPtr ShellExecuteW(IntPtr h, string v, string f, string a, string d, int s); [STAThread] static void Main(string[] a) { System.IO.File.WriteAllText(a[1], "" + ShellExecuteW(IntPtr.Zero, "open", a[0], null, null, 1)); } }'
try {
    Start-Process 'ms-settings:'; $null = WaitFor { [A]::All('SystemSettings|ApplicationFrameWindow').Count } 20; Start-Sleep -Seconds 4
    StartLightDesktop @{} -Shell; Start-Sleep -Seconds 3
    function Settings() { @((State).shell.taskbar.buttons | Where-Object { $_.exe -eq 'SystemSettings.exe' }) }
    Dato 'configuración, en la barra' (Settings); Dato 'sus ventanas' ([A]::All('SystemSettings|ApplicationFrame|CoreWindow')); Shot 'configuracion'
    $hwnd = (Settings)[0].windows[0]
    if ($hwnd) {
        [void][A]::PostMessageW([IntPtr]$hwnd, 0x10, 0, 0); Start-Sleep -Seconds 5
        Dato 'tras pedirle que se cierre' ([A]::All('SystemSettings|ApplicationFrame|CoreWindow')); Dato 'su botón' (Settings); Shot 'pedido'
        Get-Process SystemSettings -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Seconds 5
        Dato 'tras matarla' ([A]::All('SystemSettings|ApplicationFrame|CoreWindow')); Dato 'su botón, sin ella' @((State).shell.taskbar.buttons); Shot 'muerta'
    }
    $said = Join-Path $Out 'dicho.txt'; $p = Start-Process $opener -ArgumentList 'ms-settings:bluetooth', "`"$said`"" -PassThru; Start-Sleep -Seconds 6
    Dato 'enlace a Configuración sin Explorer' @([A]::All('Abridor|#32770')); Dato 'y contesta' "$(Get-Content $said -ErrorAction SilentlyContinue)"; Shot 'enlace'
    $p | Stop-Process -Force -ErrorAction SilentlyContinue
    foreach ($tool in @(@('DevicePairingWizard.exe', ''), @('fsquirt.exe', '-send'))) {
        $path = Join-Path $system $tool[0]; if (-not (Test-Path $path)) { continue }
        $p = if ($tool[1]) { Start-Process $path $tool[1] -PassThru } else { Start-Process $path -PassThru }; Start-Sleep -Seconds 6
        Dato $tool[0] @([A]::All('Pairing|fsquirt|#32770|NativeHWND')); Shot $tool[0]; $p | Stop-Process -Force -ErrorAction SilentlyContinue
    }
} catch { Broken $_ }
Finish
