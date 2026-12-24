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
    // «Ocultar automáticamente» de las barras de Windows, y una barra ajena escondida abajo en el principal.
    public static void Hide(bool on) { var bar = new Bar { size = Marshal.SizeOf(typeof(Bar)), h = FindWindowW("Shell_TrayWnd", null), p = new IntPtr(on ? 1 : 2) }; SHAppBarMessage(10, ref bar); }
    public static bool Claim(IntPtr h, bool on) { var bar = new Bar { size = Marshal.SizeOf(typeof(Bar)), h = h, edge = 3, p = new IntPtr(on ? 1 : 0) }; return SHAppBarMessage(8, ref bar) != IntPtr.Zero; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
    // Barras de Windows a la vista: con LightDesktop, ninguna.
    public static int Shown() { int n = 0; EnumWindows((h, l) => { var s = new System.Text.StringBuilder(80); GetClassNameW(h, s, 80); if (s.ToString().EndsWith("TrayWnd") && IsWindowVisible(h)) n++; return true; }, IntPtr.Zero); return n; }
    // Vigila las barras de Windows y apunta cada rato que se ve cada una: cuándo, cuánto, cuál y dónde.
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string t);
    static System.Threading.Thread eye; static volatile bool eyeing; static System.Collections.Generic.List<string> spells;
    static long worst;
    public static void Eye() {
        spells = new System.Collections.Generic.List<string>(); worst = 0; eyeing = true;
        eye = new System.Threading.Thread(() => {
            var clock = System.Diagnostics.Stopwatch.StartNew(); var since = new System.Collections.Generic.Dictionary<long, long>(); var where = new System.Collections.Generic.Dictionary<long, string>();
            while (true) {
                bool last = !eyeing; long now = clock.ElapsedMilliseconds; var seen = new System.Collections.Generic.HashSet<long>();
                foreach (var c in new[] { "Shell_TrayWnd", "Shell_SecondaryTrayWnd" })
                    for (var h = FindWindowExW(IntPtr.Zero, IntPtr.Zero, c, null); h != IntPtr.Zero; h = FindWindowExW(IntPtr.Zero, h, c, null)) {
                        if (last || !IsWindowVisible(h)) continue;
                        seen.Add((long)h); var r = new int[4]; GetWindowRect(h, r);
                        if (!since.ContainsKey((long)h)) since[(long)h] = now;
                        where[(long)h] = (c == "Shell_TrayWnd" ? "principal " : "otra ") + string.Join(",", r);
                    }
                foreach (var h in new System.Collections.Generic.List<long>(since.Keys)) if (!seen.Contains(h)) {
                    var took = now - since[h]; worst = Math.Max(worst, took); spells.Add("a los " + since[h] + " ms, " + took + " ms, " + where[h]); since.Remove(h);
                }
                if (last) return;
                System.Threading.Thread.Sleep(20);
            }
        }); eye.IsBackground = true; eye.Start();
    }
    public static long Rest() { eyeing = false; eye.Join(); return worst; }
    public static string[] Spells() { return spells.ToArray(); }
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
    $taskbars = [S]::Shown(); if ($taskbars) { "se ven $taskbars barras de Windows" }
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
# Explorer enseña sus barras cada vez que cambian los monitores: LightDesktop las esconde en unos
# cientos de ms (sin el aviso tardaba entre 2,4 y 3,1 s al poner uno).
function Taskbars([string]$name) { $worst = [S]::Rest(); Check "$name-sin-barras-de-windows" ($worst -lt 1500) "el rato más largo, $worst ms · $([S]::Spells() -join ' | ')" }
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
Arrange @((Mon $real 0 0 1920 1080 100), (Mon $left -2560 -200 2560 1440 150), (Mon $right 1920 0 1200 1920 125 1))
Start-Sleep -Seconds 2
Dato 'monitores' ([System.Windows.Forms.Screen]::AllScreens | ForEach-Object { "$($_.DeviceName) $($_.Bounds) $($_.Primary)" })
$window = Start-Process $app -ArgumentList "`"$order`"", '"ventana de prueba"' -PassThru
$second = Start-Process $app -ArgumentList "`"$order.no`"", '"otra ventana"' -PassThru
Mark 'arranca LightDesktop'
StartLightDesktop @{ bar = @{ all_monitors = $true; own_panel = $true } }
foreach ($w in @{ id = 'ci'; title = 'Compilación'; source = 'CI'; kind = 'progress'; progress = 0.6 }, @{ id = 'n'; title = 'Pedidos'; kind = 'metric'; value = 128 }) { Invoke-RestMethod "http://127.0.0.1:$(Port)/api/widget" -Method Post -ContentType 'application/json' -Body ($w | ConvertTo-Json) | Out-Null }
CheckPlaces 'tres-monitores'; CheckPixels 'tres-monitores'; CheckQuiet 'tres-monitores'
ShotAll 'tres-monitores' -Each

# --- Una ventana maximizada llega justo hasta la barra ---
$hwnd = [T]::ByTitle('ventana de prueba')
function CheckZoomed([string]$name) {
    $bad = @()
    for ($i = 0; $i -lt $mons.Count; $i++) {
        $m = $mons[$i]; [S]::Send($hwnd, $m.x + 120, $m.y + 200, 700, 450); Start-Sleep -Milliseconds 200; [S]::Zoom($hwnd)
        $want = Free $i
        if (-not (WaitFor { Same ([Screens]::Seen($hwnd)) $want } 3)) { $bad += "en el $i llega a $([Screens]::Seen($hwnd) -join ','), no a $($want -join ',')" }
        Start-Sleep -Milliseconds 500; ShotAll "$name-$i"
    }
    Check $name (-not $bad) ($bad -join ' · ')
    [S]::Send($hwnd, $mons[0].x + 300, $mons[0].y + 300, 700, 450)
}
CheckZoomed 'maximizada'; Mark 'maximizada'

# --- Lo que se abre, en el monitor del ratón y a su escala ---
function Inside($r, $m) { $r -and $r[0] -ge $m.x -and $r[1] -ge $m.y -and $r[2] -le $m.x + $m.w -and $r[3] -le $m.y + $m.h }
function Post([string]$path, $body = $null) { Invoke-RestMethod "http://127.0.0.1:$(Port)$path" -Method Post -ContentType 'application/json' -Body $(if ($body) { $body | ConvertTo-Json -Compress } else { '' }) | Out-Null }
function Gone([string]$title) { WaitFor { -not [T]::Seen($title) } 6 }
# Tiene que quedarse el teclado (en esta máquina, sin gráfica, puede tardar) y con Esc irse; si no,
# taparía además lo que se prueba después.
function Closes([string]$name, [string]$title) {
    $has = WaitFor { [S]::Front() -eq $title } 5; $front = [S]::Front(); [T]::Tap(0x1B)
    if (-not (Gone $title) -or -not $has) { Check "$name-esc" $false "con el teclado: $has · delante: $front, y ahora $([S]::Front()) · $((State).shell | Select-Object switcher, panel | ConvertTo-Json -Compress -Depth 5)" }
}
# ¿Se ve en blanco? Recién abierta, una ventana sin dibujar todavía lo estaría.
function Blank([string]$title) {
    $r = RectOf $title; if (-not $r) { return }
    $w = $r[2] - $r[0]; $h = $r[3] - $r[1]; $bmp = [System.Drawing.Bitmap]::new($w, $h); $g = [System.Drawing.Graphics]::FromImage($bmp)
    try {
        $g.CopyFromScreen($r[0], $r[1], 0, 0, $bmp.Size)
        # Por detrás pueden verse letras o widgets claros: cuenta una ventana casi toda blanca, o una franja
        # blanca de lado a lado arriba (el título de Windows).
        $white = { param($x, $y) $c = $bmp.GetPixel([int]$x, [int]$y); [Math]::Min($c.R, [Math]::Min($c.G, $c.B)) -gt 200 }
        $all = 0; $top = 0
        foreach ($x in 1..12) { if (& $white ($w * $x / 13) 5) { $top++ }; foreach ($y in 1..12) { if (& $white ($w * $x / 13) ($h * $y / 13)) { $all++ } } }
        if ($all -ge 40 -or $top -ge 5) { $script:blank += "$title ($all de 144 puntos, $top de 12 arriba)"; $bmp.Save((Join-Path $Out "blanco-$(@($script:blank).Count)-$($title -replace '\W', '-').png")) }
    } catch { } finally { $g.Dispose(); $bmp.Dispose() }
}
function CheckWindows([string]$name) {
    $sizes = @{}; $script:blank = @()
    for ($i = 0; $i -lt $mons.Count; $i++) {
        $m = $mons[$i]; $k = $m.scale / 100; $mid = @(($m.x + [int]($m.w / 2)), ($m.y + [int]($m.h * 0.7))); $bar = BarRect $i
        # El Director y el selector se abren aquí sin tecla ni ratón, y con otra ventana delante: aun así
        # tienen que quedarse el teclado (se cierran con Esc).
        [T]::Move($mid[0], $mid[1])
        # Director
        Post '/api/open' @{ tab = 'director' }
        $ok = WaitFor { Same (RectOf 'LightDesktop Director') (Whole $m) } 10; Blank 'LightDesktop Director'; Start-Sleep -Milliseconds 900
        Check "$name-director-$i" ($ok -and (Same (RectOf 'LightDesktop Director') (Whole $m))) "$((RectOf 'LightDesktop Director') -join ',') · monitor $((Whole $m) -join ',')"
        ShotAll "$name-director-$i"; Post '/api/close'; [void](Gone 'LightDesktop Director')
        # Selector
        Post '/api/open' @{ tab = 'windows' }; [void](WaitFor { [T]::Seen('LightDesktop Ventanas') } 8); Blank 'LightDesktop Ventanas'; Start-Sleep -Milliseconds 700
        $r = RectOf 'LightDesktop Ventanas'; $sizes["selector$i"] = if ($r) { ($r[2] - $r[0]) / $k }
        $centred = $r -and [Math]::Abs(($r[0] + $r[2]) / 2 - $m.x - $m.w / 2) -le 2 -and [Math]::Abs(($r[1] + $r[3]) / 2 - $m.y - $m.h / 2) -le 2
        Check "$name-selector-$i" ((Inside $r $m) -and $centred) "$($r -join ',') · $((State).shell.switcher | ConvertTo-Json -Compress -Depth 4)"
        ShotAll "$name-selector-$i"; Closes "$name-selector-$i" 'LightDesktop Ventanas'
        # Panel del reloj
        $clock = @(($m.x + $m.w - [int](47 * $k)), ($m.y + [int](22 * $k)))
        [T]::Move($clock[0] - 5, $clock[1]); [T]::Click($clock[0], $clock[1]); [void](WaitFor { [T]::Seen('LightDesktop Panel') } 8); Blank 'LightDesktop Panel'; Start-Sleep -Milliseconds 700
        $r = RectOf 'LightDesktop Panel'; $sizes["panel$i"] = if ($r) { ($r[2] - $r[0]) / $k }
        $near = $r -and [Math]::Abs($r[1] - $bar[3] - 6 * $k) -le 1 -and [Math]::Abs($m.x + $m.w - $r[2] - 6 * $k) -le 1
        Check "$name-panel-$i" ((Inside $r $m) -and $near) "$($r -join ',') · barra $($bar -join ',') · ancho en puntos $($sizes["panel$i"])"
        ShotAll "$name-panel-$i"; Closes "$name-panel-$i" 'LightDesktop Panel'
        # Miniaturas y menú del botón de una ventana, que está en ese monitor
        [S]::Send($hwnd, $m.x + 60, $m.y + 260, 700, 450)
        $here = $i; $button = $null; [void](WaitFor { $script:button = (State).shell.taskbar.buttons | Where-Object { $_.monitor -eq $here -and $_.windows -contains [long]$hwnd } | Select-Object -First 1; $script:button } 6); $button = $script:button
        if (-not $button) { Check "$name-boton-$i" $false 'la ventana no está en esa barra'; continue }
        $b = $button.rect; $at = @([int](($b[0] + $b[2]) / 2), [int](($b[1] + $b[3]) / 2))
        [T]::Move($at[0] - 6, $at[1]); [T]::Move($at[0], $at[1]); [void](WaitFor { [T]::Seen('LightDesktop Miniatura') } 6); Start-Sleep -Milliseconds 700
        $r = RectOf 'LightDesktop Miniatura'; $sizes["miniatura$i"] = if ($r) { ($r[2] - $r[0]) / $k }
        Check "$name-miniatura-$i" ((Inside $r $m) -and [Math]::Abs($r[1] - $bar[3] - 6 * $k) -le 1 -and ([Math]::Abs(($r[0] + $r[2]) / 2 - $at[0]) -le 3 -or $r[0] -eq $m.x)) "$($r -join ',') · botón $($b -join ',')"
        ShotAll "$name-miniatura-$i"
        [T]::RightClick($at[0] + 3, $at[1]); [void](WaitFor { [T]::Seen('LightDesktop Menú') } 8); Blank 'LightDesktop Menú'; Start-Sleep -Milliseconds 600
        $r = RectOf 'LightDesktop Menú'; $want = (State).shell.menu.rect; $sizes["menu$i"] = if ($r) { ($r[2] - $r[0]) / $k }
        Check "$name-menu-$i" ((Inside $r $m) -and (Same $r $want 1)) "$($r -join ',') · debía $($want -join ',')"
        ShotAll "$name-menu-$i"; Closes "$name-menu-$i" 'LightDesktop Menú'
        [T]::Move($mid[0] + 4, $mid[1]); [void](Gone 'LightDesktop Miniatura')
    }
    Check "$name-sin-fogonazos" (-not $script:blank) "en blanco al abrirse: $($script:blank -join ', ')"
    Dato "$name-anchos en puntos" (($sizes.GetEnumerator() | Sort-Object Name | ForEach-Object { '{0}={1:n1}' -f $_.Name, $_.Value }) -join ' ')
}
CheckWindows 'abre'; Mark 'ventanas'
Post '/api/notify' @{ title = 'Aviso de prueba'; message = 'Sale en el principal'; seconds = 5 }
[void](WaitFor { [T]::Seen('LightDesktop Avisos') } 8); Start-Sleep -Milliseconds 600; $r = RectOf 'LightDesktop Avisos'
Check 'aviso' (Inside $r $mons[0]) "$($r -join ',')"; ShotAll 'aviso'

# --- Pantalla completa en uno ---
function Layers() { $names = [S]::Ours() | ForEach-Object { ($_ -split '\|')[0] }; $app = [array]::IndexOf($names, 'ventana de prueba'); for ($i = 0; $i -lt $mons.Count; $i++) { [array]::IndexOf($names, (BarName $i)) -lt $app } }
$m = $mons[1]; Set-Content $order "pantalla $($m.x) $($m.y) $($m.w) $($m.h)"
$ok = WaitFor { $l = @(Layers); $l[0] -and -not $l[1] -and $l[2] } 8; Start-Sleep -Milliseconds 500; ShotAll 'completa'
Check 'pantalla-completa' $ok "encima de la aplicación: $((Layers) -join ',')"
# Al seguir trabajando en otro monitor, el vídeo sigue entero.
$other = [T]::ByTitle('otra ventana'); [S]::Send($other, 1000, 500, 700, 450); [T]::Click(1300, 750); $front = WaitFor { [T]::GetForegroundWindow() -eq $other } 3
Start-Sleep -Milliseconds 1500; $l = @(Layers); ShotAll 'completa-y-otra-cosa'
Check 'pantalla-completa-sin-foco' ($front -and $l[0] -and -not $l[1] -and $l[2]) "delante la otra: $front · encima de la aplicación: $($l -join ',')"
Set-Content $order 'normal'; Start-Sleep -Milliseconds 800; [S]::Send($hwnd, 300, 300, 700, 450); Mark 'pantalla completa'

# --- Cambiar de principal, de escala y quitar uno, en marcha ---
[S]::Eye(); Arrange @((Mon $left 0 0 2560 1440 200), (Mon $real -1920 100 1920 1080 125), (Mon $right 2560 0 1366 768 125))
CheckPlaces 'otro-principal'; CheckPixels 'otro-principal'; ShotAll 'otro-principal' -Each; Taskbars 'otro-principal'
CheckZoomed 'maximizada-otro'
CheckWindows 'abre-otro'; Mark 'otro principal'
# Con la barra abajo, que es donde está la de Windows (escondida).
StartLightDesktop @{ bar = @{ all_monitors = $true; position = 'bottom' }; desktop = @{ content_monitor = 2 } }; $bottom = $true
CheckPlaces 'abajo'; CheckZoomed 'maximizada-abajo'
[S]::Eye(); Arrange @((Mon $left 0 0 1600 900 150), (Mon $real -1920 0 1920 1080 100))
CheckPlaces 'uno-menos'; CheckPixels 'uno-menos'; ShotAll 'uno-menos' -Each; Taskbars 'uno-menos'
[S]::Eye(); Arrange @((Mon $real 0 0 1920 1080 150), (Mon $left 0 -900 1600 900 125), (Mon $right 1920 200 1920 1200 100))
CheckPlaces 'vuelve'; CheckPixels 'vuelve'; ShotAll 'vuelve' -Each; Taskbars 'vuelve'
Mark 'quitar y poner'

# Con la barra solo en el principal, los demás quedan enteros para las ventanas.
# Y con la barra escondida de otro programa abajo: a Explorer no le deja esconder la suya y saca un
# mensaje, que LightDesktop tiene que cerrar.
CloseLightDesktop; [S]::Hide($false); $form = [System.Windows.Forms.Form]::new(); $form.ShowInTaskbar = $false; $form.Show()
$claimed = [S]::Claim($form.Handle, $true)
StartLightDesktop @{ bar = @{ all_monitors = $false } }; $bottom = $false; $all = $false
$shown = 0; $calm = 0; foreach ($i in 1..60) { Look; if ($script:messages) { $shown++; $calm = 0 } else { $calm++ }; if ($calm -ge 20) { break }; Start-Sleep -Milliseconds 200 }
Check 'mensaje-de-explorer' ($claimed -and $calm -ge 20) "barra ajena: $claimed · a la vista en $shown miradas de 0,2 s · $($script:messages -join ', ')"
[void][S]::Claim($form.Handle, $false); $form.Close(); $script:seen = $null; [S]::Hide($true)
CheckPlaces 'solo-principal'; CheckZoomed 'maximizada-solo-principal'; CheckPixels 'solo-principal'; ShotAll 'solo-principal'; $all = $true

# --- Como shell, la zona de trabajo la reserva LightDesktop ---
StartLightDesktop @{ bar = @{ all_monitors = $true } } -Shell; $bottom = $false
CheckPlaces 'shell'; CheckPixels 'shell'
CheckZoomed 'maximizada-shell'
Arrange @((Mon $left 0 0 2560 1440 150), (Mon $real -1920 0 1920 1080 100), (Mon $right 2560 0 1200 1920 125 1))
CheckPlaces 'shell-otro-principal'; CheckPixels 'shell-otro-principal'; ShotAll 'shell-otro-principal'
Arrange @((Mon $left 0 0 2560 1440 150))
CheckPlaces 'shell-uno-solo'; CheckPixels 'shell-uno-solo'; CheckQuiet 'shell-uno-solo'; ShotAll 'shell-uno-solo'; Mark 'shell'

Stop-Process -Id $window.Id, $second.Id -Force -ErrorAction SilentlyContinue
CloseLightDesktop
Arrange @((Mon $real 0 0 1920 1080 100)); RemoveDisplays
Dato 'al acabar' ([Screens]::Names($false))
Mark 'fin'
Finish
