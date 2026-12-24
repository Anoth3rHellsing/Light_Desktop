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
$title = 'LightDesktop Menú'
function Menu() { (State).shell.menu }
function Kinds() { @((Menu).rows | ForEach-Object kind) -join ' ' }
function Buttons([string]$exe) { @((State).shell.taskbar.buttons | Where-Object { $_.exe -eq $exe }) }
function Middle($rect) { , @([int](($rect[0] + $rect[2]) / 2), [int](($rect[1] + $rect[3]) / 2)) }
$script:nudge = 0
function OpenMenu($at) {
    # Entrando por otro píxel: si el ratón vuelve justo a donde salió, el clic se pierde.
    $script:nudge = ($script:nudge + 1) % 5; [T]::RightClick($at[0] + $script:nudge, $at[1])
    $null = WaitFor { [T]::Seen($title) -and [T]::GetForegroundWindow() -eq [T]::ByTitle($title) } 8; Start-Sleep -Milliseconds 500
}
function Pick([string]$kind, [int]$index = 0) { $row = @((Menu).rows | Where-Object kind -eq $kind)[$index]; if ($row) { $at = Middle $row.rect; [T]::Click($at[0], $at[1]) } else { Write-Host "no hay fila '$kind'" } }
# El trozo de arriba de la pantalla, dentro del registro: las capturas no siempre se pueden bajar.
function Picture([string]$name, [int]$x, [int]$w = 420, [int]$h = 300) {
    Shot $name; $x = [math]::Max(0, [math]::Min(1920 - $w, $x)); $bmp = New-Object System.Drawing.Bitmap $w, $h; $g = [System.Drawing.Graphics]::FromImage($bmp); $m = New-Object IO.MemoryStream
    try { $g.CopyFromScreen($x, 0, 0, 0, $bmp.Size); $bmp.Save($m, [System.Drawing.Imaging.ImageFormat]::Jpeg) } finally { $g.Dispose(); $bmp.Dispose() }
    $text = [Convert]::ToBase64String($m.ToArray()); for ($i = 0; $i -lt $text.Length; $i += 4000) { Write-Host "[IMAGEN $name] $($text.Substring($i, [Math]::Min(4000, $text.Length - $i)))" }
}
# Uno que no se deja cerrar, como el que se ha quedado atascado.
$stubborn = BuildApp 'Terca' 'using System.Windows.Forms; static class P { [System.STAThread] static void Main() { var f = new Form { Text = "Terca", Width = 500, Height = 300 }; f.FormClosing += (s, e) => e.Cancel = true; Application.Run(f); } }'
# Y uno con el icono de Bluetooth de Windows, que aquí no hay: apunta su sitio y los clics que le llegan.
$blue = BuildApp 'Azul' @'
using System; using System.Drawing; using System.IO; using System.Runtime.InteropServices; using System.Windows.Forms;
static class P {
    delegate IntPtr Proc(IntPtr h, uint m, IntPtr w, IntPtr l);
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Class { public uint style; public Proc proc; public int a, b; public IntPtr inst, icon, cursor, back; public string menu, name; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Data { public int size; public IntPtr window; public uint id, flags, message; public IntPtr icon; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string tip; public uint state, mask; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string info; public uint version; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string title; public uint more; public Guid guid; public IntPtr balloon; }
    [StructLayout(LayoutKind.Sequential)] struct Id { public int size; public IntPtr window; public uint id; public Guid guid; }
    [StructLayout(LayoutKind.Sequential)] struct R { public int L, T, Ri, B; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern ushort RegisterClassW(ref Class c);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateWindowExW(uint x, string c, string t, uint s, int a, int b, int w, int h, IntPtr p, IntPtr m, IntPtr i, IntPtr z);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr DefWindowProcW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern bool Shell_NotifyIconW(uint m, ref Data d);
    [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref Id id, out R r);
    static Proc keep;
    [STAThread] static void Main(string[] a) {
        string dir = AppDomain.CurrentDomain.BaseDirectory; const string name = "BluetoothNotificationAreaIconWindowClass";
        keep = (h, m, w, l) => { if (m == 0x8001 && (int)l != 0x200) File.AppendAllText(Path.Combine(dir, "azul-clics.txt"), l + "\r\n"); return DefWindowProcW(h, m, w, l); };
        var c = new Class { proc = keep, name = name }; RegisterClassW(ref c);
        IntPtr window = CreateWindowExW(0, name, "", 0, 0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
        var d = new Data { window = window, id = 1, flags = 7, message = 0x8001, icon = SystemIcons.Information.Handle, tip = "Bluetooth de prueba" }; d.size = Marshal.SizeOf(d); Shell_NotifyIconW(0, ref d);
        var t = new Timer { Interval = 500 }; t.Tick += (s, e) => { var i = new Id { window = window, id = 1 }; i.size = Marshal.SizeOf(i); R r; if (Shell_NotifyIconGetRect(ref i, out r) == 0) File.WriteAllText(Path.Combine(dir, "azul-sitio.txt"), r.L + " " + r.T + " " + r.Ri + " " + r.B); }; t.Start();
        Application.Run();
    }
}
'@
try {
    # --- Con Explorer: solo cuando por las buenas no se puede ---
    Start-Process 'ms-settings:'; $p = Start-Process $stubborn -PassThru
    StartLightDesktop @{}; $null = WaitFor { (Buttons 'Terca.exe') -and (Buttons 'SystemSettings.exe') } 20
    $at = Middle (Buttons 'Terca.exe')[0].rect
    OpenMenu $at; $first = Kinds; Pick 'close'; Start-Sleep -Seconds 3
    OpenMenu $at; $second = Kinds; Picture 'terca' ($at[0] - 200); Pick 'force'; $dead = $p.WaitForExit(6000)
    Check 'forzar-solo-si-no-se-deja' ($first -match 'close' -and $first -notmatch 'force' -and $second -match 'close force') "antes: $first · tras pedírselo: $second"
    Check 'forzar-la-cierra' ($dead -and (WaitFor { -not (Buttons 'Terca.exe') } 5))
    OpenMenu (Middle (Buttons 'SystemSettings.exe')[0].rect); $kinds = Kinds; [T]::Tap(0x1B); Start-Sleep -Milliseconds 700
    Check 'configuracion-con-explorer-sin-forzar' ($kinds -match 'close' -and $kinds -notmatch 'force') $kinds

    # --- Como shell: la Configuración que ya estaba abierta ---
    StartLightDesktop @{} -Shell; $null = WaitFor { Buttons 'SystemSettings.exe' } 15
    $at = Middle (Buttons 'SystemSettings.exe')[0].rect
    OpenMenu $at; $kinds = Kinds; Picture 'configuracion' ($at[0] - 200); Pick 'close'; Start-Sleep -Seconds 4; $stays = @(Buttons 'SystemSettings.exe').Count
    Dato 'pedirle que se cierre' "sigue: $stays"
    if ($stays) { OpenMenu $at; Pick 'force' }
    $gone = WaitFor { -not (Buttons 'SystemSettings.exe') } 8; Start-Sleep -Seconds 1
    Check 'configuracion-se-puede-forzar' ($kinds -match 'close force' -and $gone -and -not (Get-Process SystemSettings -ErrorAction SilentlyContinue)) $kinds
    $frames = [A]::All('^vista .*ApplicationFrameWindow'); Shot 'sin-configuracion'
    Check 'y-no-deja-el-marco' ($frames.Count -eq 0) "$frames"

    # --- El icono de Bluetooth ---
    $p = Start-Process $blue -PassThru; $spot = Join-Path $Out 'azul-sitio.txt'; $clicks = Join-Path $Out 'azul-clics.txt'
    $null = WaitFor { ((State).tray.icons | Where-Object tip -eq 'Bluetooth de prueba') -and (Test-Path $spot) } 15; Start-Sleep -Seconds 1
    $r = (Get-Content $spot) -split ' ' | ForEach-Object { [int]$_ }; $at = Middle $r
    [T]::Click($at[0], $at[1]); $panel = WaitFor { [T]::Seen('LightDesktop Panel') } 8; Start-Sleep -Seconds 1; Picture 'bluetooth-panel' 1500 420 700
    Check 'bluetooth-abre-el-panel' $panel "icono en $($r -join ',')"
    [T]::Tap(0x1B); $null = WaitFor { -not [T]::Seen('LightDesktop Panel') } 5; Start-Sleep -Milliseconds 500
    OpenMenu $at; $kinds = Kinds; Picture 'bluetooth-menu' ($at[0] - 200)
    Check 'bluetooth-tiene-su-menu' ($kinds -eq 'panel line tool tool tool') $kinds
    Pick 'tool'; $wizard = WaitFor { [A]::All('^vista .*DevicePairingWizard') } 12; Shot 'bluetooth-anadir'
    Check 'bluetooth-anadir-dispositivo' $wizard "$([A]::All('DevicePairingWizard'))"
    Get-Process DevicePairingWizard -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Seconds 1
    OpenMenu $at; Pick 'tool' 1; $send = WaitFor { [A]::All('^vista .*fsquirt') } 12
    Check 'bluetooth-enviar-archivo' $send "$([A]::All('fsquirt'))"
    Get-Process fsquirt -ErrorAction SilentlyContinue | Stop-Process -Force
    Check 'bluetooth-sin-el-menu-de-windows' (-not (Test-Path $clicks) -and -not [A]::All('^vista \| LightDesktop \| #32770')) "$(Get-Content $clicks -ErrorAction SilentlyContinue)"
    Stop-Process -Id $p.Id -Force
} catch { Broken $_ }
Finish
