# El menú de clic derecho de la barra: de una ventana, de varias juntas, de una aplicación fijada y de
# un hueco. Con un programa propio que tiene su lista de salto, y todo con el ratón y el teclado de verdad.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Diagnostics; using System.Runtime.InteropServices; using System.Threading;
public static class M {
    public delegate bool Each(IntPtr h, IntPtr l);
    [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Ri, B; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
    public static int[] Rect(IntPtr h) { R r; GetWindowRect(h, out r); return new int[] { r.L, r.T, r.Ri, r.B }; }
    public static string Name(IntPtr h) { var s = new System.Text.StringBuilder(200); GetWindowTextW(h, s, 200); return s.ToString(); }
    // Sin esperar entre una y otra: caen todas en el mismo dibujo.
    public static void Burst(byte[] keys) { foreach (byte k in keys) { keybd_event(k, 0, 0, UIntPtr.Zero); keybd_event(k, 0, 2, UIntPtr.Zero); } }
    public static void Shift(bool down) { keybd_event(0x10, 0, down ? 0u : 2u, UIntPtr.Zero); Thread.Sleep(80); }
    // Ventanas nuestras a la vista que no son ninguna de las conocidas (todas llevan título).
    public static int Blank() {
        int found = 0; var ours = new System.Collections.Generic.HashSet<int>();
        foreach (Process p in Process.GetProcessesByName("LightDesktop")) ours.Add(p.Id);
        EnumWindows((h, l) => {
            int pid; GetWindowThreadProcessId(h, out pid); if (!ours.Contains(pid) || !IsWindowVisible(h)) return true;
            var c = new System.Text.StringBuilder(200); GetClassNameW(h, c, 200);
            if (c.ToString() == "Window Class" && !Name(h).StartsWith("LightDesktop ")) found++;
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
"@
# Cada vez que se abre, una ventana más. «terca» no se deja cerrar; con --ventana-id, el identificador
# lo dice la ventana, que es lo único que la une con su aplicación.
$source = @'
using System; using System.Drawing; using System.IO; using System.Runtime.InteropServices; using System.Threading; using System.Windows.Forms; using System.Windows.Shell;
static class P {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)] static extern void SetCurrentProcessExplicitAppUserModelID(string id);
    [DllImport("shell32.dll", PreserveSig = false)] static extern void SHGetPropertyStoreForWindow(IntPtr h, ref Guid iid, out IStore store);
    [ComImport, Guid("00021401-0000-0000-C000-000000000046")] class Link { }
    [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IShellLink {
        void GetPath(IntPtr a, int b, IntPtr c, int d); void GetIDList(out IntPtr a); void SetIDList(IntPtr a); void GetDescription(IntPtr a, int b); void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string a);
        void GetWorkingDirectory(IntPtr a, int b); void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string a); void GetArguments(IntPtr a, int b); void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string a);
        void GetHotkey(out short a); void SetHotkey(short a); void GetShowCmd(out int a); void SetShowCmd(int a); void GetIconLocation(IntPtr a, int b, out int c); void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string a, int b);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string a, int b); void Resolve(IntPtr a, int b); void SetPath([MarshalAs(UnmanagedType.LPWStr)] string a); }
    [StructLayout(LayoutKind.Sequential)] struct Key { public Guid id; public int pid; }
    [StructLayout(LayoutKind.Sequential)] struct Value { public short vt; short a, b, c; public IntPtr p; IntPtr q; }
    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IStore { void GetCount(out int n); void GetAt(int i, out Key k); void GetValue(ref Key k, out Value v); void SetValue(ref Key k, ref Value v); void Commit(); }
    static void SetId(IStore store, string id) { var k = new Key { id = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = 5 }; var v = new Value { vt = 31, p = Marshal.StringToCoTaskMemUni(id) }; store.SetValue(ref k, ref v); store.Commit(); }
    static string dir = AppDomain.CurrentDomain.BaseDirectory;
    [STAThread] static void Main(string[] a) {
        string exe = System.Reflection.Assembly.GetExecutingAssembly().Location;
        if (a.Length > 0 && a[0] == "--tarea") { File.WriteAllText(Path.Combine(dir, "tarea.txt"), a[1]); return; }
        if (a.Length > 0 && a[0] == "--acceso") { var link = (IShellLink)new Link(); link.SetPath(exe); SetId((IStore)link, a[2]); ((System.Runtime.InteropServices.ComTypes.IPersistFile)link).Save(a[1], true); return; }
        if (a.Length > 0 && a[0] == "--crear") {
            SetCurrentProcessExplicitAppUserModelID(a[1]);
            var app = new System.Windows.Application(); var jump = new JumpList();
            jump.JumpItems.Add(new JumpTask { Title = "Prueba: uno", ApplicationPath = exe, Arguments = "--tarea uno" });
            jump.JumpItems.Add(new JumpTask { Title = "Prueba: dos", ApplicationPath = exe, Arguments = "--tarea dos" });
            jump.JumpItems.Add(new JumpTask { Title = "Proyecto de prueba", CustomCategory = "Proyectos", ApplicationPath = exe, Arguments = "--tarea proyecto" });
            JumpList.SetJumpList(app, jump); jump.Apply(); Thread.Sleep(800); return;
        }
        int n = System.Diagnostics.Process.GetProcessesByName(Path.GetFileNameWithoutExtension(exe)).Length;
        string title = Path.GetFileNameWithoutExtension(exe) + " " + System.Diagnostics.Process.GetCurrentProcess().Id;
        Form f = new Form { Text = title, StartPosition = FormStartPosition.Manual, Location = new Point(500 + n * 40, 260 + n * 30), Size = new Size(640, 420), BackColor = Color.FromArgb(40, 90, 60 + n * 30 % 190) };
        string stubborn = Path.Combine(dir, "terca.txt");
        f.FormClosing += (s, e) => { File.WriteAllText(Path.Combine(dir, "cierre-" + System.Diagnostics.Process.GetCurrentProcess().Id + ".txt"), ""); if (File.Exists(stubborn)) e.Cancel = true; };
        if (a.Length > 1 && a[0] == "--ventana-id") { var iid = new Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"); IStore store; SHGetPropertyStoreForWindow(f.Handle, ref iid, out store); SetId(store, a[1]);
            var k = new Key { id = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = 5 }; Value v; store.GetValue(ref k, out v); File.WriteAllText(Path.Combine(dir, "identidad.txt"), v.vt + " " + Marshal.PtrToStringUni(v.p)); }
        Application.Run(f);
    }
}
'@
$wpf = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\WPF'
$gamma = BuildApp 'gamma' $source @("/lib:$wpf", '/r:PresentationFramework.dll', '/r:PresentationCore.dll', '/r:WindowsBase.dll', '/r:System.Xaml.dll', '/codepage:65001')
$nadie = Join-Path $Out 'nadie.exe'; Copy-Item $gamma $nadie
$id = 'LightDesktop.Prueba.Menu'; $link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Gammadina.lnk'
Start-Process $gamma -ArgumentList '--acceso', "`"$link`"", $id -Wait
Start-Process $gamma -ArgumentList '--crear', $id -Wait
$task = Join-Path $Out 'tarea.txt'; $stubborn = Join-Path $Out 'terca.txt'
# A quién se le ha pedido que se cierre.
function Asked() { @(Get-ChildItem $Out -Filter 'cierre-*.txt') }
# Windows tarda un poco en añadir a sus aplicaciones un acceso directo nuevo.
function InWindows() { (New-Object -ComObject Shell.Application).NameSpace('shell:AppsFolder').Items() | Where-Object Name -eq 'Gammadina' | ForEach-Object Path }
Dato 'la aplicación, según Windows' "$(InWindows)"; $clock = [Diagnostics.Stopwatch]::StartNew()
[void](WaitFor { (InWindows) -eq $id } 30); Dato 'y tras esperar' "$(InWindows) · $($clock.ElapsedMilliseconds) ms"

$title = 'LightDesktop Menú'
function Menu() { (State).shell.menu }
function Front() { [long][T]::GetForegroundWindow() }
function FrontName() { [M]::Name([T]::GetForegroundWindow()) }
function Buttons([string]$exe) { @((State).shell.taskbar.buttons | Where-Object { $_.exe -eq $exe }) }
# Las ventanas de un programa, de la primera a la última de la barra.
function Windows([string]$exe) { @(Buttons $exe | ForEach-Object { $_.windows }) }
function Middle($rect) { , @([int](($rect[0] + $rect[2]) / 2), [int](($rect[1] + $rect[3]) / 2)) }
function Where-Button([long]$hwnd) { Middle (((State).shell.taskbar.buttons | Where-Object { $_.windows -contains $hwnd } | Select-Object -First 1).rect) }
function Kinds($menu) { @($menu.rows | ForEach-Object kind) -join ' ' }
$script:nudge = 0
# Entrando por otro píxel: si el ratón vuelve justo a donde salió, winit no avisa y el clic se pierde.
function Near($at) { $script:nudge = ($script:nudge + 1) % 7; , @(($at[0] + $script:nudge), $at[1]) }
function Up() { [T]::Seen($title) -and [T]::GetForegroundWindow() -eq [T]::ByTitle($title) }
function OpenMenu($at) {
    $p = Near $at; $clock = [Diagnostics.Stopwatch]::StartNew(); [T]::RightClick($p[0], $p[1])
    $script:up = WaitFor { Up } 8; $script:took = $clock.ElapsedMilliseconds
    # Un momento más, para que lo que haya que pintar esté pintado.
    Start-Sleep -Milliseconds 500; Menu
}
function Pick($menu, [string]$kind, [int]$index = 0) {
    $row = @($menu.rows | Where-Object kind -eq $kind)[$index]
    if (-not $row) { Write-Host "no hay fila '$kind'"; return }
    $at = Middle $row.rect; [T]::Click($at[0], $at[1])
}
# Cerrado de verdad, y sin volver a abrirse solo.
function Gone() { $gone = WaitFor { -not [T]::Seen($title) } 6; Start-Sleep -Milliseconds 700; $gone -and -not [T]::Seen($title) -and $null -eq (Menu).rect }
function Bring([long]$hwnd) { [void][T]::SetForegroundWindow([IntPtr]$hwnd); [void](WaitFor { (Front) -eq $hwnd } 4) }
function OpenWindow([string]$exe, [string[]]$arguments = @()) {
    $name = Split-Path $exe -Leaf; $before = Windows $name
    if ($arguments) { Start-Process $exe -ArgumentList $arguments } else { Start-Process $exe }
    [void](WaitFor { (Windows $name).Count -gt $before.Count } 10)
    [long](Windows $name | Where-Object { $before -notcontains $_ } | Select-Object -First 1)
}
function Fits($menu, [string]$edge) {
    $r = $menu.rect; $w = [M]::Rect([T]::ByTitle($title)); $bar = [M]::Rect([T]::ByTitle('LightDesktop Bar'))
    $beside = if ($edge -eq 'bottom') { $w[3] -le $bar[1] -and $w[3] -ge $bar[1] - 12 } else { $w[1] -ge $bar[3] -and $w[1] -le $bar[3] + 12 }
    $script:fits = "menú $($w -join ',') · barra $($bar -join ',')"
    $beside -and $w[0] -ge 0 -and $w[2] -le 1920 -and ($w -join ',') -eq ($r -join ',')
}
# El trozo de la captura con el menú, pequeño y dentro del log: los artefactos no siempre se pueden bajar.
function Picture([string]$name) {
    Shot $name
    try {
        $m = (Menu).rect; if (-not $m) { return }
        $x = [math]::Max(0, $m[0] - 90); $y = [math]::Max(0, $m[1] - 60); $w = [math]::Min(1920 - $x, $m[2] - $m[0] + 180); $h = [math]::Min(1080 - $y, $m[3] - $m[1] + 120)
        $all = [System.Drawing.Image]::FromFile((Join-Path $Out "$name.png")); $cut = New-Object System.Drawing.Bitmap $w, $h; $g = [System.Drawing.Graphics]::FromImage($cut)
        $g.DrawImage($all, 0, 0, (New-Object System.Drawing.Rectangle $x, $y, $w, $h), 'Pixel'); $memory = New-Object IO.MemoryStream; $cut.Save($memory, [System.Drawing.Imaging.ImageFormat]::Jpeg)
        $text = [Convert]::ToBase64String($memory.ToArray()); for ($i = 0; $i -lt $text.Length; $i += 4000) { Write-Host "[IMAGEN $name] $($text.Substring($i, [Math]::Min(4000, $text.Length - $i)))" }
        $g.Dispose(); $all.Dispose()
    } catch { Write-Host "sin imagen: $_" }
}

# ===== Con Explorer, la barra abajo =====
StartLightDesktop @{ bar = @{ position = 'bottom' } }
$one = OpenWindow $gamma; $two = OpenWindow $nadie
Bring $one
$at = Where-Button $one
# Recién arrancado y sin gráfica, la primera vez puede tardar segundos.
$first = OpenMenu $at; Dato 'primer menú' "$took ms"; [T]::Tap(0x1B); [void](Gone)

# --- La ventana de una aplicación conocida ---
Bring $one
$m = OpenMenu $at
Dato 'menú de una ventana' "$took ms · $(Kinds $m)"
Check 'menu-se-abre-con-el-teclado' $up "delante: $(FrontName)"
Check 'menu-de-una-ventana' ((Kinds $m) -eq 'jump jump title jump line open pin line minimize close' -and $m.known) (Kinds $m)
Check 'menu-pegado-a-la-barra' (Fits $m 'bottom') $fits
Picture 'menu-ventana'
Start-Sleep -Milliseconds 900
Check 'menu-sin-miniatura' (@((State).shell.taskbar.cards).Count -eq 0 -and -not [T]::Seen('LightDesktop Miniatura'))
[T]::Tap(0x1B); $gone = Gone
Check 'menu-escape' ($gone -and (Front) -eq $one) "$((Menu).closed) · delante: $(FrontName)"
Start-Sleep -Milliseconds 700
Check 'menu-sin-miniatura-al-cerrar' (-not [T]::Seen('LightDesktop Miniatura')) 'con el ratón aún en el botón'

# --- El mismo botón lo cierra, con cualquiera de los dos clics, y no hace nada más ---
foreach ($button in 'derecho', 'izquierdo') {
    [void](OpenMenu $at); $opened = $up; $p = Near $at
    if ($button -eq 'derecho') { [T]::RightClick($p[0], $p[1]) } else { [T]::Click($p[0], $p[1]) }
    $gone = Gone
    Check "menu-segundo-clic-$button" ($opened -and $gone -and (Front) -eq $one -and -not [M]::IsIconic([IntPtr]$one)) "$((Menu).closed) · delante: $(FrontName)"
}
# --- Otro botón: pasa a ser el suyo ---
[void](OpenMenu $at); $m = OpenMenu (Where-Button $two)
Check 'menu-de-otro-boton' ($up -and (Kinds $m) -eq 'open line minimize close' -and -not $m.known) (Kinds $m)
Picture 'menu-desconocida'
# --- Clic fuera ---
[T]::Click(400, 560); $gone = Gone
Check 'menu-clic-en-el-escritorio' $gone (Menu).closed
Bring $two; [void](OpenMenu $at); $w = [M]::Rect([IntPtr]$one); [T]::Click($w[0] + 30, $w[3] - 30); $gone = Gone
Check 'menu-clic-en-otra-ventana' ($gone -and (Front) -ne [long][T]::ByTitle($title)) "$((Menu).closed) · delante: $(FrontName)"
# Recién abierto, que es cuando el menú insiste en quedarse el teclado: con un clic fuera no debe.
$stuck = 0; $why = @()
foreach ($i in 1..6) {
    Bring $two; $p = Near $at; [T]::RightClick($p[0], $p[1]); $opened = WaitFor { Up } 8
    [T]::Click($w[0] + 30 + 9 * $i, $w[3] - 30); if (-not $opened -or -not (Gone)) { $stuck++; [T]::Tap(0x1B); [void](Gone) }; $why += (Menu).closed
}
Check 'menu-clic-fuera-seis-veces' ($stuck -eq 0) "$stuck se quedan · $($why -join ', ')"

# --- La lista de salto, con el ratón y con el teclado ---
Remove-Item $task -ErrorAction SilentlyContinue
$m = OpenMenu $at; Pick $m 'jump' 1; $ran = WaitFor { Test-Path $task } 15; Start-Sleep -Milliseconds 300
Check 'menu-tarea-con-el-raton' ($ran -and (Get-Content $task -Raw) -eq 'dos' -and (Gone)) "$(if ($ran) { Get-Content $task -Raw })"
Remove-Item $task -ErrorAction SilentlyContinue
$m = OpenMenu $at; [T]::Tap(0x28); [T]::Tap(0x28); [T]::Tap(0x28); Start-Sleep -Milliseconds 400; Picture 'menu-teclado'; [T]::Tap(0x0D)
$ran = WaitFor { Test-Path $task } 15; Start-Sleep -Milliseconds 300
Check 'menu-tarea-con-el-teclado' ($ran -and (Get-Content $task -Raw) -eq 'proyecto' -and (Gone)) "$(if ($ran) { Get-Content $task -Raw })"
Remove-Item $task -ErrorAction SilentlyContinue
$m = OpenMenu $at; [M]::Burst(@(0x28, 0x28, 0x28, 0x0D)); $ran = WaitFor { Test-Path $task } 15; Start-Sleep -Milliseconds 300
Check 'menu-teclas-seguidas' ($ran -and (Get-Content $task -Raw) -eq 'proyecto' -and (Gone)) "$(if ($ran) { Get-Content $task -Raw })"

# --- Minimizar y restaurar ---
Bring $one; $m = OpenMenu $at; [T]::Tap(0x26); [T]::Tap(0x26); [T]::Tap(0x0D)
$down = WaitFor { [M]::IsIconic([IntPtr]$one) } 5; Start-Sleep -Milliseconds 800
$m = OpenMenu $at; $kinds = Kinds $m; Pick $m 'restore'
$back = WaitFor { (Front) -eq $one -and -not [M]::IsIconic([IntPtr]$one) } 5
Check 'menu-minimizar-y-restaurar' ($down -and $back -and $kinds -match 'line restore close$') "minimiza: $down · vuelve delante: $back · $kinds"

# --- Otra ventana: por el menú y con Mayús+clic ---
$m = OpenMenu $at; Pick $m 'open'
$more = WaitFor { (Windows 'gamma.exe').Count -eq 2 } 10; $three = [long](Windows 'gamma.exe' | Where-Object { $_ -ne $one })
Check 'menu-abrir-otra' ($more -and (WaitFor { (Front) -eq $three } 5)) "delante: $(FrontName)"
$m = OpenMenu (Where-Button $two); Pick $m 'open'
$more = WaitFor { (Windows 'nadie.exe').Count -eq 2 } 10
Check 'menu-abrir-otra-de-una-desconocida' $more "$((Windows 'nadie.exe').Count) ventanas"
$p = Near (Where-Button $one); [T]::Move($p[0], $p[1]); [M]::Shift($true); [T]::Click($p[0], $p[1]); [M]::Shift($false)
$more = WaitFor { (Windows 'gamma.exe').Count -eq 3 } 10; Start-Sleep -Milliseconds 800
$p = Near (Where-Button $one); [T]::Click($p[0], $p[1]); $came = WaitFor { (Front) -eq $one } 5; Start-Sleep -Seconds 1
Check 'mayus-clic' ($more -and $came -and (Windows 'gamma.exe').Count -eq 3) "abre otra: $more · el clic normal vuelve a traerla: $came · $((Windows 'gamma.exe').Count) ventanas"

# --- La identidad que dice la ventana: su programa no está en ningún menú de Inicio ---
$fourth = OpenWindow $nadie @('--ventana-id', $id); Dato 'identidad de la ventana' "$(Get-Content (Join-Path $Out 'identidad.txt') -Raw)"
$m = OpenMenu (Where-Button $fourth)
Check 'menu-por-la-identidad-de-la-ventana' ($m.known -and (Kinds $m) -match '^jump jump title jump') (Kinds $m)
[T]::Tap(0x1B); [void](Gone)

# --- Cerrar se pide, no se impone ---
Set-Content $stubborn ''; Asked | Remove-Item
$m = OpenMenu (Where-Button $fourth); Pick $m 'close'; $asked = WaitFor { (Asked).Count -eq 1 } 6; Start-Sleep -Seconds 1
$alive = [M]::IsWindow([IntPtr]$fourth); Remove-Item $stubborn
$m = OpenMenu (Where-Button $fourth); Pick $m 'close'; $closed = WaitFor { -not [M]::IsWindow([IntPtr]$fourth) } 6
Check 'menu-cerrar' ($asked -and $alive -and $closed) "se le pide: $asked · si dice que no, sigue: $alive · si no, se cierra: $closed"

# --- Fijar, y el menú de la fijada ---
function Pinned() { @((Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Raw | ConvertFrom-Json).apps.pinned) }
$pins = (Pinned).Count
$m = OpenMenu (Where-Button $one); Pick $m 'pin'; $pinned = WaitFor { (Pinned).Count -eq $pins + 1 } 5; Start-Sleep -Seconds 1
# Cada una ocupa 38 puntos, desde los 56 del Director; esta es la última.
$pin = @((56 + 38 * $pins + 14), (Where-Button $one)[1])
$m = OpenMenu $pin; $kinds = Kinds $m; Picture 'menu-fijada'; Pick $m 'pin'
$unpinned = WaitFor { (Pinned).Count -eq $pins } 5
Check 'menu-fijar-y-quitar' ($pinned -and $unpinned -and $kinds -eq 'jump jump title jump line open pin') "fija: $pinned · quita: $unpinned · $kinds"

# --- Un hueco de la barra ---
function Gap() { $last = @((State).shell.taskbar.buttons | Sort-Object { $_.rect[2] })[-1].rect; , @(($last[2] + 40), [int](($last[1] + $last[3]) / 2)) }
Bring $one; $m = OpenMenu (Gap); Picture 'menu-hueco'
Check 'menu-de-un-hueco' ($up -and (Kinds $m) -eq 'desktop tasks line settings quit' -and (Fits $m 'bottom')) "$(Kinds $m) · $fits"
Pick $m 'desktop'; $hidden = WaitFor { [M]::IsIconic([IntPtr]$one) -and [M]::IsIconic([IntPtr]$two) } 6; Start-Sleep -Seconds 1
$m = OpenMenu (Gap); Pick $m 'desktop'; $shown = WaitFor { -not [M]::IsIconic([IntPtr]$one) -and -not [M]::IsIconic([IntPtr]$two) } 6
Check 'menu-mostrar-el-escritorio' ($hidden -and $shown) "esconde: $hidden · devuelve: $shown"
$m = OpenMenu (Gap); Pick $m 'settings'; $director = WaitFor { (State).ui.director_open -and [T]::Seen('LightDesktop Director') } 8; Start-Sleep -Seconds 3; Shot 'menu-ajustes'
[T]::Tap(0x1B); $left = WaitFor { -not (State).ui.director_open } 6
Check 'menu-ajustes-de-la-barra' ($director -and $left) "abre: $director · se cierra: $left"

# --- En la esquina, con avisos ---
Invoke-RestMethod "http://127.0.0.1:$(Port)/api/notify" -Method Post -ContentType 'application/json' -Body '{"title":"Aviso de prueba","message":"No se tapan","level":"info","seconds":25}' | Out-Null
$seen = WaitFor { [T]::Seen('LightDesktop Avisos') } 8
$m = OpenMenu @(1870, $at[1]); $apart = WaitFor { $n = [M]::Rect([T]::ByTitle('LightDesktop Avisos')); $n[2] -le (Menu).rect[0] } 5
$n = [M]::Rect([T]::ByTitle('LightDesktop Avisos')); Shot 'menu-avisos'
Check 'menu-y-avisos-no-se-tapan' ($seen -and $up -and $apart -and (Fits $m 'bottom')) "aviso $($n -join ',') · menú $($m.rect -join ',')"
[T]::Tap(0x1B); [void](Gone)

# --- Una y otra vez ---
$bad = 0; $blank = 0; $times = @()
foreach ($n in 1..10) {
    Bring $one; [void](OpenMenu (Where-Button $one)); $times += $took
    if (-not $up) { $bad++ }
    [T]::Tap(0x1B)
    foreach ($wait in 1..8) { $blank = [math]::Max($blank, [M]::Blank()); Start-Sleep -Milliseconds 100 }
    if ([T]::Seen($title) -or (Front) -ne $one) { $bad++; [T]::Tap(0x1B); Start-Sleep -Seconds 1 }
}
Check 'menu-diez-veces' ($bad -eq 0) "$bad fallos · $($times -join ', ') ms"
Check 'menu-sin-ventanas-en-blanco' ($blank -eq 0) "$blank a la vez"
$raw = State | ConvertTo-Json -Depth 12
Check 'la API no dice qué hay en el menú' (-not $raw.Contains('Prueba: uno'))
Get-Process gamma, nadie -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Seconds 1

# ===== Como shell, la barra arriba y las ventanas de una aplicación juntas =====
StartLightDesktop @{ bar = @{ position = 'top'; same_app = 'always' } } -Shell
$one = OpenWindow $gamma; $two = OpenWindow $gamma; $three = OpenWindow $gamma
[void](WaitFor { (Buttons 'gamma.exe').Count -eq 1 } 5)
$at = Where-Button $one
$m = OpenMenu $at; [T]::Tap(0x1B); [void](Gone)
Bring $three; $m = OpenMenu $at
Check 'shell-menu-de-un-grupo' ($up -and (Kinds $m) -eq 'jump jump title jump line open pin line minimize close' -and (Fits $m 'top')) "$took ms · $(Kinds $m) · $fits"
Picture 'menu-grupo-shell'
Pick $m 'minimize'; $down = WaitFor { @($one, $two, $three | Where-Object { [M]::IsIconic([IntPtr]$_) }).Count -eq 3 } 6; Start-Sleep -Milliseconds 800
$m = OpenMenu $at; $kinds = Kinds $m; Pick $m 'restore'; $back = WaitFor { @($one, $two, $three | Where-Object { [M]::IsIconic([IntPtr]$_) }).Count -eq 0 } 6
Check 'shell-minimizar-y-restaurar-todas' ($down -and $back -and $kinds -match 'line restore close$') "minimiza: $down · devuelve: $back · $kinds"
Remove-Item $task -ErrorAction SilentlyContinue
$m = OpenMenu $at; Pick $m 'jump' 0; $ran = WaitFor { Test-Path $task } 15
Check 'shell-tarea' $ran
$m = OpenMenu $at; Pick $m 'open'; $more = WaitFor { (Windows 'gamma.exe').Count -eq 4 } 15
Check 'shell-abrir-otra' $more "$((Windows 'gamma.exe').Count) ventanas"

# --- El panel rápido y el menú se dan paso ---
$clock = @(1873, $at[1]); $panel = 'LightDesktop Panel'
$p = Near $clock; [T]::Click($p[0], $p[1]); $open = WaitFor { [T]::Seen($panel) } 8; Start-Sleep -Milliseconds 700
$m = OpenMenu $at; $swap = $up -and -not [T]::Seen($panel)
$p = Near $clock; [T]::Click($p[0], $p[1]); $again = WaitFor { [T]::Seen($panel) -and -not [T]::Seen($title) } 8
Check 'shell-panel-y-menu' ($open -and $swap -and $again) "panel: $open · lo cambia el menú: $swap · y al revés: $again"
[T]::Tap(0x1B); [void](WaitFor { -not [T]::Seen($panel) } 6); Start-Sleep -Milliseconds 700

$m = OpenMenu (Gap); Pick $m 'tasks'; $tasks = WaitFor { [bool](Get-Process Taskmgr -ErrorAction SilentlyContinue) } 15; Start-Sleep -Seconds 2; Shot 'menu-administrador'
Check 'shell-administrador-de-tareas' $tasks
Get-Process Taskmgr -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Seconds 1
Asked | Remove-Item
$m = OpenMenu $at; Pick $m 'close'; $closed = WaitFor { -not (Get-Process gamma -ErrorAction SilentlyContinue) } 10
Check 'shell-cerrar-todas' ($closed -and (Asked).Count -eq 4) "cerradas: $closed · avisadas: $((Asked).Count)"

Get-Process gamma, nadie -ErrorAction SilentlyContinue | Stop-Process -Force
Remove-Item $link -ErrorAction SilentlyContinue
Finish
