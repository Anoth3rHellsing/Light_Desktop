# De qué aplicación es cada botón de la barra: programas que declaran su identificador (a tiempo o
# tarde), dos en un mismo .exe, intérpretes, webs de Chrome y Edge y aplicaciones de la Tienda.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class I {
    delegate bool Each(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsHungAppWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int how);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint t, out IntPtr r);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int n);
    public static string Name(IntPtr h) { var s = new System.Text.StringBuilder(300); GetWindowTextW(h, s, 300); return s.ToString(); }
    // Visibles, por clase y por trozo del título.
    public static long[] Find(string cls, string part) {
        var found = new System.Collections.Generic.List<long>();
        EnumWindows((h, l) => { int cloak; DwmGetWindowAttribute(h, 14, out cloak, 4); var c = new System.Text.StringBuilder(200); GetClassNameW(h, c, 200);
            if (IsWindowVisible(h) && cloak == 0 && c.ToString().StartsWith(cls) && Name(h).IndexOf(part, StringComparison.OrdinalIgnoreCase) >= 0 && Name(h) != "") found.Add((long)h); return true; }, IntPtr.Zero);
        return found.ToArray();
    }
    public static long Do(long h, int what, int arg) { IntPtr r; return SendMessageTimeoutW((IntPtr)h, 0x8001, (IntPtr)what, (IntPtr)arg, 0, 10000, out r) == IntPtr.Zero ? -98 : (long)r; }
}
"@
# título identificador|- [--tarde ms] [--nombre x] [--orden x] [--icono x]. Al cerrarse sus ventanas, acaba.
$source = @'
using System; using System.Drawing; using System.IO; using System.Runtime.InteropServices; using System.Threading; using System.Windows.Forms;
[ComImport, Guid("ea1afb91-9e28-4b86-90e9-9e9f8a5eefaf"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface ITaskbarList3 {
    [PreserveSig] int HrInit(); [PreserveSig] int AddTab(IntPtr h); [PreserveSig] int DeleteTab(IntPtr h); [PreserveSig] int ActivateTab(IntPtr h); [PreserveSig] int SetActiveAlt(IntPtr h);
    [PreserveSig] int MarkFullscreenWindow(IntPtr h, bool full);
    [PreserveSig] int SetProgressValue(IntPtr h, ulong done, ulong total); [PreserveSig] int SetProgressState(IntPtr h, int state);
    [PreserveSig] int RegisterTab(IntPtr t, IntPtr h); [PreserveSig] int UnregisterTab(IntPtr t); [PreserveSig] int SetTabOrder(IntPtr t, IntPtr b); [PreserveSig] int SetTabActive(IntPtr t, IntPtr h, uint r);
    [PreserveSig] int ThumbBarAddButtons(IntPtr h, uint n, IntPtr b); [PreserveSig] int ThumbBarUpdateButtons(IntPtr h, uint n, IntPtr b); [PreserveSig] int ThumbBarSetImageList(IntPtr h, IntPtr l);
    [PreserveSig] int SetOverlayIcon(IntPtr h, IntPtr icon, [MarshalAs(UnmanagedType.LPWStr)] string text);
}
class P : Form {
    [DllImport("shell32.dll", PreserveSig = false)] static extern void SHGetPropertyStoreForWindow(IntPtr h, ref Guid iid, out IStore store);
    [StructLayout(LayoutKind.Sequential)] struct Key { public Guid id; public int pid; }
    [StructLayout(LayoutKind.Sequential)] struct Value { public short vt; short a, b, c; public IntPtr p; IntPtr q; }
    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IStore { void GetCount(out int n); void GetAt(int i, out Key k); void GetValue(ref Key k, out Value v); void SetValue(ref Key k, ref Value v); void Commit(); }
    static void Set(IStore store, int pid, string text) { var k = new Key { id = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = pid }; var v = new Value { vt = 31, p = Marshal.StringToCoTaskMemUni(text) }; store.SetValue(ref k, ref v); }
    static string Option(string[] a, string name) { int at = Array.IndexOf(a, name); return at < 0 ? null : a[at + 1]; }
    static int count;
    ITaskbarList3 bar;
    protected override void WndProc(ref Message m) {
        if (m.Msg == 0x8001) { int arg = (int)m.LParam; int r = -1;
            if (bar == null) { bar = (ITaskbarList3)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("56FDF344-FD6D-11d0-958A-006097C9A090"))); bar.HrInit(); }
            if ((int)m.WParam == 1) r = bar.SetProgressValue(Handle, (ulong)arg, 100);
            if ((int)m.WParam == 2) using (var bmp = new Bitmap(32, 32)) { using (var g = Graphics.FromImage(bmp)) g.FillEllipse(Brushes.Red, 1, 1, 29, 29); r = bar.SetOverlayIcon(Handle, bmp.GetHicon(), "aviso"); }
            m.Result = (IntPtr)r; return; }
        // Colgada de verdad: deja de atender durante ese rato.
        if (m.Msg == 0x8002) { Thread.Sleep((int)m.LParam); return; }
        base.WndProc(ref m);
    }
    [STAThread] static void Main(string[] a) {
        if (a[0] == "--abierta") { File.WriteAllText(a[1], "sí"); return; }
        var color = Color.FromArgb(a[1].EndsWith("A") ? 200 : 40, a[1].EndsWith("B") ? 150 : 90, a[1].EndsWith("A") ? 50 : 170);
        var f = new P { Text = a[0], StartPosition = FormStartPosition.Manual, Location = new Point(300 + new Random().Next(400), 200 + new Random().Next(200)), Size = new Size(640, 420), BackColor = color };
        using (var bmp = new Bitmap(32, 32)) { using (var g = Graphics.FromImage(bmp)) g.Clear(color); f.Icon = Icon.FromHandle(bmp.GetHicon()); }
        Action declare = () => { var iid = new Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"); IStore store; SHGetPropertyStoreForWindow(f.Handle, ref iid, out store);
            if (Option(a, "--orden") != null) Set(store, 2, Option(a, "--orden")); if (Option(a, "--icono") != null) Set(store, 3, Option(a, "--icono")); if (Option(a, "--nombre") != null) Set(store, 4, Option(a, "--nombre"));
            Set(store, 5, a[1]); store.Commit(); };
        string late = Option(a, "--tarde");
        if (a[1] != "-" && late == null) declare();
        if (late != null) { var t = new System.Windows.Forms.Timer { Interval = int.Parse(late) }; t.Tick += delegate { t.Stop(); declare(); }; t.Start(); }
        Application.Run(f);
    }
}
'@
$doble = BuildApp 'doble' $source @('/codepage:65001')
$own = @()
function Buttons() { @((State).shell.taskbar.buttons) }
function ButtonOf([long]$hwnd) { Buttons | Where-Object { $_.windows -contains $hwnd } | Select-Object -First 1 }
function Show($b) { if ($b) { '{0} · «{1}» · app {2} · icono {3} ({4}) · {5} ventanas' -f $b.key, $b.name, $b.app, $b.own_icon, $b.icon, $b.windows.Count } else { 'sin botón' } }
function Middle($rect) { , @([int](($rect[0] + $rect[2]) / 2), [int](($rect[1] + $rect[3]) / 2)) }
function Hwnd([string]$title) { [long][T]::ByTitle($title) }
function OpenApp([string]$title, [string]$id, [string[]]$more = @()) {
    $all = @("`"$title`"", $id) + $more; $script:own += Start-Process $doble -ArgumentList $all -PassThru
    [void](WaitFor { (Hwnd $title) -ne 0 -and (ButtonOf (Hwnd $title)) } 15); Hwnd $title
}
$script:nudge = 0
function Near($at) { $script:nudge = ($script:nudge + 1) % 7; , @(($at[0] + $script:nudge), $at[1]) }
function Menu() { (State).shell.menu }
function OpenMenu([long]$hwnd) {
    $p = Near (Middle (ButtonOf $hwnd).rect); [T]::RightClick($p[0], $p[1]); [void](WaitFor { (Menu).rect -and [T]::Seen('LightDesktop Menú') } 8); Start-Sleep -Milliseconds 500; Menu
}
function Pick([string]$kind) { $row = @((Menu).rows | Where-Object kind -eq $kind)[0]; if ($row) { $at = Middle $row.rect; [T]::Click($at[0], $at[1]) } else { Write-Host "no hay fila '$kind'" } }
function CloseWindow([long]$hwnd) { [void][I]::PostMessageW([IntPtr]$hwnd, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) }

# Una web que se puede instalar, servida aquí mismo.
$web = Join-Path $Out 'web'; New-Item -ItemType Directory -Force $web | Out-Null
foreach ($side in 192, 512) { $bmp = New-Object System.Drawing.Bitmap $side, $side; $g = [System.Drawing.Graphics]::FromImage($bmp); $g.Clear([System.Drawing.Color]::MediumVioletRed); $bmp.Save((Join-Path $web "$side.png")); $g.Dispose(); $bmp.Dispose() }
Set-Content (Join-Path $web 'index.html') '<!doctype html><html lang="es"><head><meta charset="utf-8"><title>Notas de prueba</title><link rel="manifest" href="m.json"><link rel="icon" href="192.png"></head><body style="background:#c71585"><h1>Notas</h1></body></html>' -Encoding utf8
Set-Content (Join-Path $web 'm.json') '{"name":"Notas de prueba","short_name":"Notas","start_url":"/index.html","scope":"/","display":"standalone","icons":[{"src":"192.png","sizes":"192x192","type":"image/png"},{"src":"512.png","sizes":"512x512","type":"image/png"}]}' -Encoding utf8
$port = 47911
$server = Start-Process pwsh -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', "`$l=[Net.HttpListener]::new(); `$l.Prefixes.Add('http://localhost:$port/'); `$l.Start(); while(`$true){ `$c=`$l.GetContext(); `$n=`$c.Request.Url.AbsolutePath.Trim('/'); if(-not `$n){`$n='index.html'}; `$f=Join-Path '$web' `$n; if(Test-Path `$f){ `$b=[IO.File]::ReadAllBytes(`$f); `$c.Response.ContentType=@{'.html'='text/html; charset=utf-8';'.json'='application/manifest+json';'.png'='image/png'}[[IO.Path]::GetExtension(`$f)]; `$c.Response.OutputStream.Write(`$b,0,`$b.Length) } else { `$c.Response.StatusCode=404 }; `$c.Response.Close() }"
$own += $server

StartLightDesktop @{ bar = @{ position = 'bottom'; same_app = 'always'; tray = $true } }
[void](WaitFor { (State).tray.active } 15)

# ===== Dos aplicaciones en un mismo programa =====
$a1 = OpenApp 'Doble A1' 'LD.Prueba.A'; $b1 = OpenApp 'Doble B1' 'LD.Prueba.B'; $a2 = OpenApp 'Doble A2' 'LD.Prueba.A'; $plain = OpenApp 'Doble sin nada' '-'
$grouped = WaitFor { $a = ButtonOf $a1; $a.windows.Count -eq 2 -and $a.windows -contains $a2 -and (ButtonOf $b1).windows.Count -eq 1 -and (ButtonOf $plain).windows.Count -eq 1 } 6
Check 'dos en un mismo exe' ($grouped -and (ButtonOf $a1).key -eq 'id:ld.prueba.a' -and (ButtonOf $b1).key -eq 'id:ld.prueba.b' -and (ButtonOf $plain).key -like 'exe:*doble.exe') ("{0} | {1} | {2}" -f (Show (ButtonOf $a1)), (Show (ButtonOf $b1)), (Show (ButtonOf $plain)))
Check 'cada una con su icono' (WaitFor { (ButtonOf $a1).own_icon -and (ButtonOf $b1).own_icon -and (ButtonOf $a1).icon -like 'window:*' } 8) ("{0} · {1}" -f (ButtonOf $a1).icon, (ButtonOf $b1).icon)

# --- El identificador llega tarde, sin que cambie nada más en la ventana ---
$late = OpenApp 'Tardona' 'LD.Prueba.A' @('--tarde', '7000'); $clock = [Diagnostics.Stopwatch]::StartNew(); $first = (ButtonOf $late).key
$joined = WaitFor { (ButtonOf $late).key -eq 'id:ld.prueba.a' } 30
Check 'el que lo dice tarde' ($first -like 'exe:*' -and $joined -and (ButtonOf $a1).windows.Count -eq 3) ("antes {0}, después {1}, a los {2:n1} s" -f $first, (ButtonOf $late).key, $clock.Elapsed.TotalSeconds)
CloseWindow $late; [void](WaitFor { (ButtonOf $a1).windows.Count -eq 2 } 5)

# --- Lo que la ventana dice de sí misma ---
$mark = Join-Path $Out 'abierta.txt'; $cmd = '"\"{0}\" --abierta \"{1}\""' -f $doble, $mark
$told = OpenApp 'Con todo' 'LD.Prueba.Dicha' @('--nombre', '"Aplicación dicha"', '--orden', $cmd, '--icono', '"%SystemRoot%\System32\shell32.dll,-16"')
$ok = WaitFor { $b = ButtonOf $told; $b.name -eq 'Aplicación dicha' -and $b.own_icon -and $b.icon -like 'res:*' } 8
Check 'nombre, icono y orden declarados' $ok (Show (ButtonOf $told))
$m = OpenMenu $told; Shot 'menu-de-la-declarada'; Pick 'open'
Check 'abrir otra ejecuta su orden' (WaitFor { Test-Path $mark } 10) (@($m.rows | ForEach-Object kind) -join ' ')
CloseWindow $told

# --- Progreso, insignia y miniaturas, por grupo ---
[void][I]::Do($a1, 1, 40); [void][I]::Do($a2, 1, 80); [void][I]::Do($b1, 2, 0)
$marks = { param($h) (State).shell.windows.marks | Where-Object { $_.hwnd -eq $h } }
Check 'progreso e insignia' (WaitFor { (& $marks $a1).progress.percent -eq 40 -and (& $marks $a2).progress.percent -eq 80 -and (& $marks $b1).badge } 5) ((State).shell.windows.marks | ConvertTo-Json -Compress -Depth 6)
$at = Middle (ButtonOf $a1).rect; [T]::Move(960, 500); [T]::Move($at[0], $at[1])
$cards = WaitFor { $c = @((State).shell.taskbar.cards | ForEach-Object window); $c.Count -eq 2 -and $c -contains $a1 -and $c -contains $a2 } 6
Start-Sleep -Milliseconds 600; Shot 'grupo-con-miniaturas'
Check 'miniaturas del grupo' $cards ((State).shell.taskbar.cards | ConvertTo-Json -Compress)
[T]::Move(960, 500); Start-Sleep -Milliseconds 700
# --- Ordenar arrastrando: la aplicación entera, y nada más ---
$from = Near (Middle (ButtonOf $a1).rect); $to = Middle (ButtonOf $b1).rect
[T]::Press($from[0], $from[1]); [T]::Glide($from[0], $from[1], $to[0] + 25, $to[1]); Start-Sleep -Milliseconds 300; Shot 'arrastrando'; [T]::Release()
Check 'orden al arrastrar' (WaitFor { (ButtonOf $a1).rect[0] -gt (ButtonOf $b1).rect[0] -and (ButtonOf $a1).windows.Count -eq 2 } 4) ("A en {0}, B en {1}, sin nada en {2}" -f (ButtonOf $a1).rect[0], (ButtonOf $b1).rect[0], (ButtonOf $plain).rect[0])

# --- Una ventana colgada no para a las demás ---
[void][I]::PostMessageW([IntPtr]$b1, 0x8002, [IntPtr]::Zero, [IntPtr]14000); Start-Sleep -Milliseconds 200; $clock = [Diagnostics.Stopwatch]::StartNew()
[void](WaitFor { [I]::IsHungAppWindow([IntPtr]$b1) } 9); $hung = [I]::IsHungAppWindow([IntPtr]$b1)
# Delante, para que LightDesktop quiera volver a preguntarle.
[void][T]::SetForegroundWindow([IntPtr]$b1); $mid = [Diagnostics.Stopwatch]::StartNew()
$new = OpenApp 'Mientras tanto' 'LD.Prueba.C'; $seen = WaitFor { (ButtonOf $new).key -eq 'id:ld.prueba.c' } 5; $took = $mid.ElapsedMilliseconds
Check 'una colgada no bloquea' ($hung -and $seen -and [I]::IsHungAppWindow([IntPtr]$b1)) ("colgada {0}, la nueva se conoce en {1} ms y la otra sigue colgada: {2} · la colgada: {3}" -f $hung, $took, [I]::IsHungAppWindow([IntPtr]$b1), (ButtonOf $b1).key)
CloseWindow $new; [void](WaitFor { -not [I]::IsHungAppWindow([IntPtr]$b1) } 15)

# --- Cerrar desde el menú: las de la aplicación y ninguna más ---
[void](OpenMenu $a1); Pick 'close'
Check 'cerrar el grupo' (WaitFor { -not [I]::IsWindow([IntPtr]$a1) -and -not [I]::IsWindow([IntPtr]$a2) } 8) ("quedan B {0} y la otra {1}" -f [I]::IsWindow([IntPtr]$b1), [I]::IsWindow([IntPtr]$plain))
Check 'las otras del mismo exe siguen' ([I]::IsWindow([IntPtr]$b1) -and [I]::IsWindow([IntPtr]$plain))

# ===== Intérpretes =====
foreach ($n in 'uno', 'dos') { Set-Content (Join-Path $Out "guion-$n.ps1") "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.Text = 'Ventana $n'; [Windows.Forms.Application]::Run(`$f)" -Encoding utf8
    # Sin consola y sin «oculto», que también escondería su ventana.
    $start = New-Object System.Diagnostics.ProcessStartInfo 'powershell.exe', "-NoProfile -ExecutionPolicy Bypass -File `"$(Join-Path $Out "guion-$n.ps1")`""; $start.UseShellExecute = $false; $start.CreateNoWindow = $true
    $own += [System.Diagnostics.Process]::Start($start) }
[void](WaitFor { (Hwnd 'Ventana uno') -and (Hwnd 'Ventana dos') -and (ButtonOf (Hwnd 'Ventana uno')) -and (ButtonOf (Hwnd 'Ventana dos')) } 20)
[void](WaitFor { (ButtonOf (Hwnd 'Ventana uno')).name -eq 'Guion-uno' -and (ButtonOf (Hwnd 'Ventana dos')).name -eq 'Guion-dos' } 6); $one = ButtonOf (Hwnd 'Ventana uno'); $two = ButtonOf (Hwnd 'Ventana dos')
Check 'dos guiones de PowerShell' ($one.name -eq 'Guion-uno' -and $two.name -eq 'Guion-dos' -and $one.key -ne $two.key) ("{0} | {1}" -f (Show $one), (Show $two))
[void][T]::SetForegroundWindow([IntPtr](Hwnd 'Ventana uno')); $script:used = $null
[void](WaitFor { (State).system.usage_today.top_apps | Where-Object { "$($_ | ConvertTo-Json -Compress)" -match 'Guion-uno' } } 12); $used = (State).system.usage_today.top_apps | ConvertTo-Json -Compress
Check 'el uso, por su nombre' ($used -match 'Guion-uno') $used
foreach ($msc in 'services.msc', 'eventvwr.msc') { Start-Process mmc.exe -ArgumentList "$env:WINDIR\System32\$msc" }
[void](WaitFor { @([I]::Find('MMCMainFrame', '')).Count -ge 2 -and @(Buttons | Where-Object { $_.exe -eq 'mmc.exe' }).Count -ge 2 } 40)
# Mientras carga su consola no contesta, y a una ventana colgada se le pregunta más tarde.
$clock = [Diagnostics.Stopwatch]::StartNew()
[void](WaitFor { $script:consoles = @(Buttons | Where-Object { $_.exe -eq 'mmc.exe' }); $consoles.Count -ge 2 -and -not ($consoles | Where-Object name -eq 'Mmc') } 25)
Dato 'mmc: hasta saber las dos (ms)' $clock.ElapsedMilliseconds; Start-Sleep -Seconds 2
$consoles = @(Buttons | Where-Object { $_.exe -eq 'mmc.exe' })
Check 'dos consolas de mmc' ($consoles.Count -eq 2 -and $consoles[0].key -ne $consoles[1].key -and $consoles[0].name -ne $consoles[1].name -and -not ($consoles | Where-Object name -eq 'Mmc')) (@($consoles | ForEach-Object { Show $_ }) -join ' | ')
if (Get-Command pythonw.exe -ErrorAction SilentlyContinue) {
    Set-Content (Join-Path $Out 'dibujo.py') "import tkinter`nr = tkinter.Tk(); r.title('Ventana de Python'); r.mainloop()"
    $own += Start-Process pythonw.exe -PassThru -ArgumentList "`"$(Join-Path $Out 'dibujo.py')`""
    if (WaitFor { (Hwnd 'Ventana de Python') -and (ButtonOf (Hwnd 'Ventana de Python')) } 15) { Check 'un programa de Python' (WaitFor { (ButtonOf (Hwnd 'Ventana de Python')).name -eq 'Dibujo' } 6) (Show (ButtonOf (Hwnd 'Ventana de Python'))) } else { Dato 'Python' 'sin ventana (¿sin tkinter?)' }
}
$javac = if ($env:JAVA_HOME) { Join-Path $env:JAVA_HOME 'bin\javac.exe' } else { 'javac.exe' }
if (Get-Command $javac -ErrorAction SilentlyContinue) {
    Set-Content (Join-Path $Out 'Pintor.java') 'public class Pintor { public static void main(String[] a) { javax.swing.JFrame f = new javax.swing.JFrame("Ventana de Java"); f.setSize(300, 200); f.setVisible(true); } }' -Encoding ascii
    & $javac -d $Out (Join-Path $Out 'Pintor.java') | Out-Host
    $own += Start-Process ($javac -replace 'javac', 'javaw') -PassThru -ArgumentList '-cp', "`"$Out`"", 'Pintor'
    if (WaitFor { (Hwnd 'Ventana de Java') -and (ButtonOf (Hwnd 'Ventana de Java')) } 20) { Check 'un programa de Java' (WaitFor { (ButtonOf (Hwnd 'Ventana de Java')).name -eq 'Pintor' } 6) (Show (ButtonOf (Hwnd 'Ventana de Java'))) } else { Dato 'Java' 'sin ventana' }
}
Shot 'interpretes'
Get-Process mmc -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
$own | Where-Object { $_.Id -ne $server.Id -and -not $_.HasExited } | Stop-Process -Force -ErrorAction SilentlyContinue

# ===== Webs de Chrome y de Edge =====
$browsers = @(@{ name = 'chrome'; path = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"; policy = 'HKLM:\SOFTWARE\Policies\Google\Chrome'; data = "$env:LOCALAPPDATA\Google\Chrome\User Data" }, @{ name = 'msedge'; path = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"; policy = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge'; data = "$env:LOCALAPPDATA\Microsoft\Edge\User Data" })
# Cómo ha quedado instalada la web, según Windows.
function Installed() { (New-Object -ComObject Shell.Application).NameSpace('shell:AppsFolder').Items() | Where-Object { $_.Name -match '^Notas' } | Select-Object -First 1 }
function Webs() { @([I]::Find('Chrome_WidgetWin_1', 'Notas de prueba')) }
foreach ($browser in $browsers) {
    $name = $browser.name
    if (-not (Test-Path $browser.path)) { Dato $name 'no está'; continue }
    $had = Test-Path $browser.policy; New-Item $browser.policy -Force | Out-Null; $hadData = Test-Path $browser.data
    # Así se instala una web sin nadie delante. Con el perfil de siempre: con otro cambian los identificadores.
    New-ItemProperty $browser.policy -Name WebAppInstallForceList -Force -Value "[{`"url`":`"http://localhost:$port/index.html`",`"default_launch_container`":`"window`",`"create_desktop_shortcut`":true}]" | Out-Null
    $common = @('--no-first-run', '--no-default-browser-check', '--disable-gpu', '--hide-crash-restore-bubble')
    # En el ejecutor el navegador se queda colgado a veces nada más abrirse («Chrome is unresponsive»): otra vez desde el principio.
    for ($try = 1; $try -le 3; $try++) {
        Start-Process $browser.path -ArgumentList ($common + @('--window-size=900,600', 'about:blank')); [void](WaitFor { @([I]::Find('Chrome_WidgetWin_1', '')).Count -ge 1 } 25)
        $normal = @([I]::Find('Chrome_WidgetWin_1', ''))[0]
        Start-Process $browser.path -ArgumentList ($common + @('--window-size=700,500', "--app=http://localhost:$port/index.html"))
        if (WaitFor { @(Webs).Count -ge 1 } 25) { break }
        Dato "$name no abre la web" "intento $try"
        if ($try -lt 3) { Get-Process $name -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue; [void](WaitFor { @([I]::Find('Chrome_WidgetWin_1', '')).Count -eq 0 } 10); Start-Sleep -Seconds 2 }
    }
    $app = @(Webs)[0]
    [void](WaitFor { (ButtonOf $app) -and (ButtonOf $normal) -and (ButtonOf $app).key -ne (ButtonOf $normal).key } 10)
    $n = ButtonOf $normal; $w = ButtonOf $app
    Check "$name`: una web no es el navegador" ($n -and $w -and $n.key -ne $w.key -and $n.app -and -not $w.app -and $w.name -eq 'localhost') ("navegador: {0} | web: {1}" -f (Show $n), (Show $w))
    Check "$name`: la web con su icono" (WaitFor { $b = ButtonOf $app; $b.own_icon -and $b.icon -match '^(window|res):' } 10) (ButtonOf $app).icon
    if ($name -eq 'chrome') {
        $before = @([I]::Find('Chrome_WidgetWin_1', '')); Start-Process $browser.path -ArgumentList ($common + @('"--profile-directory=Profile 1"', '--window-size=600,400', 'about:blank'))
        [void](WaitFor { @([I]::Find('Chrome_WidgetWin_1', '') | Where-Object { $before -notcontains $_ }).Count -ge 1 } 20); $other = @([I]::Find('Chrome_WidgetWin_1', '') | Where-Object { $before -notcontains $_ })[0]
        Check 'chrome: otro perfil es el mismo navegador' (WaitFor { (ButtonOf $other).key -eq $n.key } 8) (Show (ButtonOf $other)); CloseWindow $other
    }
    # --- Instalada de verdad ---
    $clock = [Diagnostics.Stopwatch]::StartNew(); [void](WaitFor { Installed } 40); $item = Installed; $dir = Get-ChildItem $browser.data -Recurse -Directory -Filter '_crx_*' -Depth 4 -ErrorAction SilentlyContinue | Select-Object -First 1
    Dato "$name`: web instalada" ("{0} = {1} · {2} · {3:n0} s" -f $item.Name, $item.Path, $dir.Name, $clock.Elapsed.TotalSeconds)
    if ($item -or $dir) {
        CloseWindow $app; [void](WaitFor { (Webs).Count -eq 0 } 8)
        if ($item) { Start-Process "shell:AppsFolder\$($item.Path)" } else { Start-Process $browser.path -ArgumentList ($common + @("--app-id=$($dir.Name -replace '^_crx_', '')")) }
        [void](WaitFor { (Webs).Count -ge 1 } 25); $installed = (Webs)[0]
        [void](WaitFor { (ButtonOf $installed).name -match '^Notas' -and (ButtonOf $installed).own_icon } 25); $i = ButtonOf $installed
        Check "$name`: una web instalada" ($i.key -ne (ButtonOf $normal).key -and $i.exe -eq "$name.exe" -and $i.name -match '^Notas' -and $i.own_icon) (Show $i)
        [void](OpenMenu $installed); Shot "web-instalada-$name"; $kinds = @((Menu).rows | ForEach-Object kind) -join ' '; $many = (Webs).Count
        if ($item) {
            Pick 'open'; $two = WaitFor { (Webs).Count -gt $many } 15
            Check "$name`: su menú abre otra" ($two -and (WaitFor { (ButtonOf $installed).windows.Count -eq $many + 1 } 6)) ("{0} · {1}" -f $kinds, (Show (ButtonOf $installed)))
        } else { Dato "$name`: su menú" $kinds; [T]::Tap(0x1B); Start-Sleep -Milliseconds 500 }
    } else { Shot "web-$name" }
    Get-Process $name -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    if ($had) { Remove-ItemProperty $browser.policy -Name WebAppInstallForceList } else { Remove-Item $browser.policy -Recurse -Force }
    [void](WaitFor { @([I]::Find('Chrome_WidgetWin_1', '')).Count -eq 0 } 10)
    # Para que la del siguiente no se confunda con esta.
    Get-ChildItem ([Environment]::GetFolderPath('Programs')), ([Environment]::GetFolderPath('Desktop')) -Recurse -Filter 'Notas*.lnk' -ErrorAction SilentlyContinue | Remove-Item -Force
    Get-AppxPackage 'localhost-*' | Remove-AppxPackage -ErrorAction SilentlyContinue
    if (-not (WaitFor { -not (Installed) } 15)) { Dato "$name`: queda en Windows" (Installed).Path }
    if (-not $hadData) { Remove-Item $browser.data -Recurse -Force -ErrorAction SilentlyContinue }
}

# ===== De la Tienda =====
Dato 'empaquetadas que hay' @(Get-StartApps | Where-Object { $_.AppID -match '!' } | ForEach-Object { "$($_.Name) = $($_.AppID)" })
foreach ($store in @(@{ uri = 'ms-settings:'; exe = 'SystemSettings.exe'; id = 'immersivecontrolpanel' }, @{ uri = 'windowsdefender:'; exe = 'SecHealthUI.exe'; id = 'SecHealthUI' })) {
    Start-Process $store.uri
    $shown = WaitFor { Buttons | Where-Object { $_.icon -match $store.id -or $_.exe -eq $store.exe } } 25; Start-Sleep -Seconds 1
    $b = Buttons | Where-Object { $_.icon -match $store.id -or $_.exe -eq $store.exe } | Select-Object -First 1
    if (-not $shown) { Dato "$($store.uri) sin botón" @(Buttons | ForEach-Object { Show $_ }); if ($store.uri -eq 'ms-settings:') { Check 'Ajustes tiene botón' $false }; continue }
    [void](WaitFor { (ButtonOf $b.windows[0]).own_icon } 8); $b = ButtonOf $b.windows[0]
    Check "$($store.uri) con su nombre y su icono" ($b.name -and $b.name -notmatch 'ApplicationFrameHost' -and $b.own_icon -and $b.app) ("{0} · {1}" -f $b.exe, (Show $b))
    # Minimizada, Windows la suspende y la saca del marco: tiene que seguir siendo ella.
    [void][I]::ShowWindow([IntPtr]$b.windows[0], 6); Start-Sleep -Seconds 6
    Check "$($store.uri) minimizada sigue igual" ((ButtonOf $b.windows[0]).key -eq $b.key -and (ButtonOf $b.windows[0]).exe -eq $b.exe) (Show (ButtonOf $b.windows[0]))
}
Shot 'de-la-tienda'; $used = (State).system.usage_today.top_apps | ConvertTo-Json -Compress; Dato 'uso' $used
Get-Process SystemSettings, SecHealthUI -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue

# ===== Como shell =====
StartLightDesktop @{ bar = @{ position = 'bottom'; same_app = 'always' } } -Shell
$own = @(); $a1 = OpenApp 'Doble A1' 'LD.Prueba.A'; $a2 = OpenApp 'Doble A2' 'LD.Prueba.A'; $b1 = OpenApp 'Doble B1' 'LD.Prueba.B'
Check 'como shell, igual' (WaitFor { (ButtonOf $a1).windows.Count -eq 2 -and (ButtonOf $b1).windows.Count -eq 1 -and (ButtonOf $b1).own_icon } 8) ("{0} | {1}" -f (Show (ButtonOf $a1)), (Show (ButtonOf $b1)))
Dato 'avisos y repasos' (State).shell.watch
Shot 'como-shell'
$own + $server | Where-Object { -not $_.HasExited } | Stop-Process -Force -ErrorAction SilentlyContinue
Finish
