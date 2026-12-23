# Varios monitores con escalas distintas: barra, fondo, zona de trabajo, Director, panel, menú,
# miniaturas, selector y avisos en el que toca; quitar uno, volver a ponerlo y cambiar el principal.
# Los monitores los pone un controlador virtual que solo existe en esta máquina (ver `../virtuales.ps1`).
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
. (Join-Path $PSScriptRoot '..\virtuales.ps1')
[Screens]::Exact()
$started = [Diagnostics.Stopwatch]::StartNew()
function Mark([string]$what) { Write-Host ("--- {0:n0} s · {1}" -f $started.Elapsed.TotalSeconds, $what) }

Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class S {
    delegate bool Each(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    // Las ventanas de LightDesktop a la vista, de arriba abajo: «título|identificador».
    public static string[] Ours() {
        var list = new List<string>();
        EnumWindows((h, l) => { if (IsWindowVisible(h)) { var s = new System.Text.StringBuilder(200); GetWindowTextW(h, s, 200); var t = s.ToString(); if (t.StartsWith("LightDesktop") || t == "ventana de prueba" || t == "otra ventana") list.Add(t + "|" + (long)h); } return true; }, IntPtr.Zero);
        return list.ToArray();
    }
    // Mensajes de Windows en pantalla («ya hay una barra oculta en ese lado»): nadie los ha pedido.
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint c);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, Each f, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
    static string Inside(IntPtr h) {
        var parts = new List<string>();
        EnumChildWindows(h, (c, l) => { var s = new System.Text.StringBuilder(80); GetClassNameW(c, s, 80); parts.Add(s + (IsWindowVisible(c) ? "" : " (oculto)")); return true; }, IntPtr.Zero);
        return string.Join(", ", parts);
    }
    // `before`: los que ya tenía la máquina al empezar.
    public static List<long> before = new List<long>();
    public static string[] Messages(bool start) {
        var list = new List<string>();
        EnumWindows((h, l) => { var s = new System.Text.StringBuilder(200); GetClassNameW(h, s, 200); if (s.ToString() == "#32770" && IsWindowVisible(h) && !before.Contains((long)h)) { if (start) before.Add((long)h); GetWindowTextW(h, s, 200); var o = GetWindow(h, 4); var c = new System.Text.StringBuilder(80); GetClassNameW(o, c, 80); list.Add("«" + s + "» " + (long)h + (IsWindowEnabled(h) ? "" : " sin atender") + " de " + c + " con " + Inside(h)); } return true; }, IntPtr.Zero);
        return list.ToArray();
    }
    public static string Front() { var s = new System.Text.StringBuilder(200); GetWindowTextW(GetForegroundWindow(), s, 200); return s.ToString(); }
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    public static void Send(IntPtr h, int x, int y, int w, int hh) { ShowWindow(h, 9); SetWindowPos(h, IntPtr.Zero, x, y, w, hh, 0x14); }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, int[] r);
    [StructLayout(LayoutKind.Sequential)] struct Bar { public int size; public IntPtr h; public uint msg, edge; public int l, t, r, b; public IntPtr p; }
    [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint m, ref Bar b);
    // Las barras de Windows y si están en «ocultar automáticamente».
    public static void Hide(bool on) { var bar = new Bar { size = Marshal.SizeOf(typeof(Bar)), h = FindTray(), p = new IntPtr(on ? 1 : 2) }; SHAppBarMessage(10, ref bar); }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
    static IntPtr FindTray() { return FindWindowW("Shell_TrayWnd", null); }
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    // Una barra ajena escondida en el borde de abajo del monitor principal.
    public static string Claim(IntPtr h, bool on) { var bar = new Bar { size = Marshal.SizeOf(typeof(Bar)), h = h, edge = 3, p = new IntPtr(on ? 1 : 0) }; return SHAppBarMessage(8, ref bar).ToString(); }
    public static IntPtr Message() { IntPtr found = IntPtr.Zero; EnumWindows((h, l) => { var s = new System.Text.StringBuilder(200); GetClassNameW(h, s, 200); if (s.ToString() == "#32770" && IsWindowVisible(h) && !before.Contains((long)h)) found = h; return true; }, IntPtr.Zero); return found; }
    public static string State() { var bar = new Bar { size = Marshal.SizeOf(typeof(Bar)) }; return SHAppBarMessage(4, ref bar).ToString(); }
    public static string Trays() {
        var bar = new Bar { size = Marshal.SizeOf(typeof(Bar)) }; var text = "estado " + SHAppBarMessage(4, ref bar);
        EnumWindows((h, l) => { var s = new System.Text.StringBuilder(80); GetClassNameW(h, s, 80); if (s.ToString().EndsWith("TrayWnd")) { var r = new int[4]; GetWindowRect(h, r); text += " · " + s + " " + string.Join(",", r) + (IsWindowVisible(h) ? " a la vista" : ""); } return true; }, IntPtr.Zero);
        return text;
    }
    public static void Zoom(IntPtr h) { ShowWindow(h, 3); }
}
"@
$there = @([S]::Messages($true)); if ($there) { Dato 'mensajes que ya había' ($there -join ', ') }
$source = @'
using System; using System.Drawing; using System.IO; using System.Runtime.InteropServices; using System.Windows.Forms;
static class P {
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr c);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int hh, uint f);
    [STAThread] static void Main(string[] a) {
        SetProcessDpiAwarenessContext(new IntPtr(-4));
        Form f = new Form { Text = a[1], StartPosition = FormStartPosition.Manual, Location = new Point(300, 300), Size = new Size(700, 450), BackColor = Color.FromArgb(30, 110, 160), AutoScaleMode = AutoScaleMode.None };
        // Lo que diga el archivo: «pantalla x y w h» o «normal».
        var t = new Timer { Interval = 150 }; string last = "";
        t.Tick += (s, e) => {
            string now; try { now = File.ReadAllText(a[0]).Trim(); } catch { return; }
            if (now == last) return; last = now; var w = now.Split(' ');
            if (w[0] == "pantalla") { f.WindowState = FormWindowState.Normal; f.FormBorderStyle = FormBorderStyle.None; SetWindowPos(f.Handle, IntPtr.Zero, int.Parse(w[1]), int.Parse(w[2]), int.Parse(w[3]), int.Parse(w[4]), 0); f.Activate(); }
            if (w[0] == "normal") { f.FormBorderStyle = FormBorderStyle.Sizable; f.Size = new Size(700, 450); }
        };
        t.Start(); Application.Run(f);
    }
}
'@

# --- Los monitores ---
$modes = '1366x768', '1600x900', '1920x1080', '1920x1200', '2560x1440'
$ready = $false
try { $ready = AddDisplays 2 $modes } catch { Dato 'instalación' "$_" }
Mark 'controlador'
Dato 'aparatos' ([Screens]::Names($true))
if (-not $ready) {
    Dato 'sin monitores virtuales' 'hoy no se han podido poner: no se prueba nada'
    RemoveDisplays; exit 0
}
$real = ([Screens]::Names($true) | Where-Object { $_ -notmatch 'Virtual Display' } | Select-Object -First 1) -replace '\|.*', ''
$left, $right = [Screens]::Names($true) | Where-Object { $_ -match 'Virtual Display' } | Select-Object -First 2 | ForEach-Object { $_ -replace '\|.*', '' }

# Un monitor: dónde, cuánto mide ya girado, a qué escala.
function Mon([string]$dev, [int]$x, [int]$y, [int]$w, [int]$h, [int]$scale, [int]$turn = 0) { @{ dev = $dev; x = $x; y = $y; w = $w; h = $h; scale = $scale; turn = $turn } }
# El primero es el principal, y va en 0,0. Los que no estén se quitan del escritorio.
function Arrange([hashtable[]]$list) {
    $codes = @(); $first = $true
    foreach ($m in $list) { $codes += [Screens]::Put($m.dev, $m.x, $m.y, $m.w, $m.h, $m.turn, $first); $first = $false }
    foreach ($dev in $real, $left, $right) { if ($dev -notin $list.dev) { $codes += [Screens]::Put($dev, 0, 0, 0, 0, 0, $false) } }
    $codes += [Screens]::Apply()
    $scales = foreach ($m in $list) { [Screens]::Scale($m.dev, $m.scale) }
    # En el orden de LightDesktop: el principal y los demás de izquierda a derecha.
    $script:mons = @($list[0]) + @($list | Select-Object -Skip 1 | Sort-Object { $_.x }, { $_.y })
    $wrong = @($codes | Where-Object { $_ -ne 0 }) + @($scales | Where-Object { $_ })
    if ($wrong) { Dato 'monitores' "Windows no ha aceptado algo: códigos $($codes -join ',') · escalas $($scales -join ',')" }
}
function BarName([int]$i) { if ($i) { "LightDesktop Bar $($i + 1)" } else { 'LightDesktop Bar' } }
function DeskName([int]$i) { if ($i) { "LightDesktop Desktop $($i + 1)" } else { 'LightDesktop Desktop' } }
function RectOf([string]$title) { $h = [T]::ByTitle($title); if ([T]::Seen($title)) { , [Screens]::Rect($h) } }
function Same($a, $b, [int]$slack = 0) { if (-not $a -or -not $b) { return $false }; foreach ($i in 0..3) { if ([Math]::Abs($a[$i] - $b[$i]) -gt $slack) { return $false } }; return $true }
function Whole($m) { , @($m.x, $m.y, ($m.x + $m.w), ($m.y + $m.h)) }
$height = 44; $all = $true
$bottom = $false
function BarRect([int]$i) {
    $m = $mons[$i]; $h = [int][Math]::Round($height * $m.scale / 100, [MidpointRounding]::AwayFromZero)
    if ($bottom) { , @($m.x, ($m.y + $m.h - $h), ($m.x + $m.w), ($m.y + $m.h)) } else { , @($m.x, $m.y, ($m.x + $m.w), ($m.y + $h)) }
}
# Lo que queda libre en el monitor.
function Free([int]$i) { $r = Whole $mons[$i]; if ($all -or $i -eq 0) { $b = BarRect $i; if ($bottom) { $r[3] = $b[1] } else { $r[1] = $b[3] } }; , $r }
# Lo que no está en su sitio, en palabras.
function Wrong() {
    $bars = if ($all) { $mons.Count } else { 1 }
    for ($i = 0; $i -lt $mons.Count; $i++) {
        $m = $mons[$i]; $whole = Whole $m; $area = [Screens]::Areas($m.x + 5, $m.y + 5)
        if (-not (Same $area[0..3] $whole)) { "Windows tiene el monitor $i en $($area[0..3] -join ',')" }
        $desk = RectOf (DeskName $i); if (-not (Same $desk $whole)) { "fondo $i en $($desk -join ',')" }
        if ($i -lt $bars) { $bar = RectOf (BarName $i); $wantBar = BarRect $i; if (-not (Same $bar $wantBar)) { "barra $i en $($bar -join ','), no en $($wantBar -join ',')" } }
        $want = Free $i
        if (-not (Same $area[4..7] $want)) { "zona de trabajo $i en $($area[4..7] -join ','), no en $($want -join ',')" }
    }
    foreach ($i in $mons.Count..4) { if ([T]::Seen((DeskName $i))) { "sobra el fondo $i" } }
    foreach ($i in $bars..4) { if ([T]::Seen((BarName $i))) { "sobra la barra $i" } }
}
function Look() { $script:messages = @([S]::Messages($false)); if ($script:messages) { $script:seen = $script:messages } }
function CheckPlaces([string]$name, [int]$seconds = 20) {
    $clock = [Diagnostics.Stopwatch]::StartNew(); $ok = WaitFor { Look; @(Wrong).Count -eq 0 } $seconds; $took = $clock.ElapsedMilliseconds
    # Lo que haya tenido que arreglar por el camino.
    if ($took -gt 2500 -or -not $ok) { Dato "$name, barras de Windows" ([S]::Trays()) }
    # Y que se quede así.
    Start-Sleep -Milliseconds 1200; $wrong = @(Wrong)
    # El de Explorer puede salir; LightDesktop lo cierra en un par de segundos.
    [void](WaitFor { Look; -not $script:messages } 8)
    if ($script:messages) { Check "$name-sin-mensajes" $false "mensajes de Windows en pantalla: $($script:messages -join ', ')" }
    elseif ($script:seen) { Dato "$name, mensajes que han salido y se han cerrado" ($script:seen -join ', '); $script:seen = $null }
    Check $name ($ok -and -not $wrong) $(if ($wrong) { $wrong -join ' · ' } else { "en su sitio en $took ms" })
    ShotAll $name
}
# Una captura entera, reducida, y cada monitor a su tamaño si se pide.
function ShotAll([string]$name, [switch]$Each) {
    $d = [Screens]::Desk(); $bmp = [System.Drawing.Bitmap]::new($d[2], $d[3]); $g = [System.Drawing.Graphics]::FromImage($bmp)
    try {
        $g.CopyFromScreen($d[0], $d[1], 0, 0, $bmp.Size); $bmp.Save((Join-Path $Out "$name.png"))
        if ($Each) { for ($i = 0; $i -lt $mons.Count; $i++) { $m = $mons[$i]; $part = $bmp.Clone([System.Drawing.Rectangle]::new($m.x - $d[0], $m.y - $d[1], $m.w, $m.h), $bmp.PixelFormat); $part.Save((Join-Path $Out "$name-$i.png")); $part.Dispose() } }
    } catch { Dato "captura $name" "$_" } finally { $g.Dispose(); $bmp.Dispose() }
}

# Lo que se ve de verdad: que no quede ningún monitor en negro y que en los cantos no haya una raya
# (el borde de Windows, un hueco o un píxel de más). Se mira donde solo están la barra y el fondo.
function CheckPixels([string]$name) {
    foreach ($t in 'ventana de prueba', 'otra ventana') { $h = [T]::ByTitle($t); if ($h -ne [IntPtr]::Zero) { [S]::Send($h, $mons[0].x + 300, $mons[0].y + 300, 500, 300) } }
    $see = {
        $script:bad = for ($i = 0; $i -lt $mons.Count; $i++) {
            $m = $mons[$i]; $bmp = [System.Drawing.Bitmap]::new($m.w, $m.h); $g = [System.Drawing.Graphics]::FromImage($bmp)
            try {
                $g.CopyFromScreen($m.x, $m.y, 0, 0, $bmp.Size)
                $most = 0; for ($x = 20; $x -lt $m.w; $x += 97) { for ($y = 20; $y -lt $m.h; $y += 97) { $c = $bmp.GetPixel($x, $y); $most = [Math]::Max($most, $c.R + $c.G + $c.B) } }
                if ($most -lt 30) { "monitor $i en negro"; continue }
                $w = $m.w - 1; $h = $m.h - 1; $low = [int]($m.h * 0.8); $far = [int]($m.w * 0.55)
                foreach ($e in @('arriba', $far, 0, 0, 1), @('izquierda', 0, $low, 1, 0), @('derecha', $w, $low, -1, 0), @('abajo', $far, $h, 0, -1)) {
                    $a = $bmp.GetPixel($e[1], $e[2]); $b = $bmp.GetPixel($e[1] + 4 * $e[3], $e[2] + 4 * $e[4])
                    if ([Math]::Abs($a.R - $b.R) + [Math]::Abs($a.G - $b.G) + [Math]::Abs($a.B - $b.B) -gt 30) { "monitor $i, $($e[0]): $($a.R),$($a.G),$($a.B) junto a $($b.R),$($b.G),$($b.B)" }
                }
            } catch { "monitor ${i}: $_" } finally { $g.Dispose(); $bmp.Dispose() }
        }
        -not $script:bad
    }
    $ok = WaitFor $see 5; Check "$name-pintado" $ok "$($script:bad -join ' · ')"
}

# Recién arrancado tiene trabajo (el catálogo, los iconos), y sin gráfica más; pero tiene que acabar:
# una pelea por el sitio de una ventana no acabaría nunca.
function CheckQuiet([string]$name) {
    $p = Get-Process LightDesktop | Sort-Object CPU | Select-Object -Last 1; $spent = @()
    foreach ($try in 1..12) {
        $cpu = $p.TotalProcessorTime.TotalMilliseconds; Start-Sleep -Seconds 2; $p.Refresh()
        $spent += [math]::Round($p.TotalProcessorTime.TotalMilliseconds - $cpu); if ($spent[-1] -lt 600) { break }
    }
    Check "$name-en-reposo" ($spent[-1] -lt 600) "ms de CPU cada 2 s: $($spent -join ', ')"
}

$order = Join-Path $Out 'orden.txt'; Set-Content $order 'normal'
$app = BuildApp 'prueba' $source


# SONDA TEMPORAL: el mensaje de Explorer, provocado.
function Watch([string]$what, [int]$ms) {
    $clock = [Diagnostics.Stopwatch]::StartNew(); $last = $null; $story = @()
    while ($clock.ElapsedMilliseconds -lt $ms) {
        $now = "estado $([S]::State()) · " + (@([S]::Messages($false)) -join ' + ')
        if ($now -ne $last) { $story += "$($clock.ElapsedMilliseconds) ms $now"; $last = $now }
        Start-Sleep -Milliseconds 100
    }
    Dato $what ($story -join ' | ')
}
$form = [System.Windows.Forms.Form]::new(); $form.Text = 'barra ajena'; $form.ShowInTaskbar = $false; $form.Show(); $h = $form.Handle
Dato 'la barra ajena se apunta' ([S]::Claim($h, $true))
[S]::Hide($true); Watch 'sin LightDesktop' 4000
$m = [S]::Message()
if ($m -ne [IntPtr]::Zero) {
    [void][S]::PostMessageW($m, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Watch 'tras WM_CLOSE' 1500
    [void][S]::PostMessageW($m, 0x400 + 102, [IntPtr]1, [IntPtr]::Zero); Watch 'tras TDM_CLICK_BUTTON' 1500
    $m = [S]::Message(); if ($m -ne [IntPtr]::Zero) { [void][S]::PostMessageW($m, 0x111, [IntPtr]2, [IntPtr]::Zero); Watch 'tras WM_COMMAND 2' 1500; [void][S]::PostMessageW($m, 0x111, [IntPtr]1, [IntPtr]::Zero); Watch 'tras WM_COMMAND 1' 1500 }
}
[S]::Hide($false); Start-Sleep 1
StartLightDesktop @{ bar = @{ all_monitors = $true } }; Watch 'con LightDesktop, la barra ajena sigue' 20000
Dato 'la barra ajena se va' ([S]::Claim($h, $false)); $form.Close()
StartLightDesktop @{ bar = @{ all_monitors = $true } }; Watch 'con LightDesktop, sin ella' 8000
CloseLightDesktop; Arrange @((Mon $real 0 0 1920 1080 100)); RemoveDisplays; Mark 'fin'; Finish
