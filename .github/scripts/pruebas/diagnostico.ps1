# Diagnóstico temporal: cuándo no sale la barra escondida.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
. (Join-Path $PSScriptRoot '..\virtuales.ps1')
[Screens]::Exact(); $env:LIGHTDESKTOP_NEWS = 'off'
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Z {
    [DllImport("user32.dll")] static extern IntPtr GetTopWindow(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
    // ¿Está `a` por encima de `b`?
    public static bool Above(IntPtr a, IntPtr b) { for (IntPtr h = GetTopWindow(IntPtr.Zero); h != IntPtr.Zero; h = GetWindow(h, 2)) { if (h == a) return true; if (h == b) return false; } return false; }
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int how);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(long p);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint how);
    public static IntPtr Under(int x, int y) { return GetAncestor(WindowFromPoint((long)y << 32 | (uint)x), 2); }
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
    [StructLayout(LayoutKind.Sequential)] struct CI { public int Size, Flags; public IntPtr Cursor; public int X, Y; }
    [DllImport("user32.dll")] static extern bool GetCursorInfo(ref CI c);
    // Lo menea un píxel: si no, aquí Windows lo da por oculto, y con el puntero oculto la barra no sale.
    public static void Push(int x, int y) { SetCursorPos(x, y); mouse_event(1, 1, 0, 0, UIntPtr.Zero); mouse_event(1, -1, 0, 0, UIntPtr.Zero); }
    public static string Mouse() { var c = new CI { Size = Marshal.SizeOf(typeof(CI)) }; GetCursorInfo(ref c); return "indicadores " + c.Flags + " en " + c.X + "," + c.Y + ", botón " + GetAsyncKeyState(1) + ", delante " + (GetForegroundWindow() == Game ? "el juego" : "otra"); }
    public static IntPtr Game; [DllImport("user32.dll")] static extern short GetAsyncKeyState(int k); [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    // La consola de la máquina tapa parte del escritorio: se minimiza y vuelve al acabar.
    public static void Show(IntPtr h, bool on) { ShowWindow(h, on ? 4 : 7); }
}
"@

$code = 'using System.Windows.Forms; using System.Drawing; static class P { [System.STAThread] static void Main() { var f = new Form { Text = "Juego de prueba", FormBorderStyle = FormBorderStyle.None, StartPosition = FormStartPosition.Manual, Bounds = Screen.PrimaryScreen.Bounds, BackColor = Color.Black }; f.Shown += (s, e) => f.Activate(); Application.Run(f); } }'
$plain = BuildApp 'Juego' $code; $known = BuildApp 'VALORANT-Win64-Shipping' $code
function Probe([string]$name, $app, [int]$pause) {
    $p = Start-Process $app -PassThru; [void](WaitFor { [T]::Seen('Juego de prueba') } 15)
    $over = [T]::ByTitle('Juego de prueba'); $bar = [T]::ByTitle('LightDesktop Bar'); [Z]::Game = $over
    [Z]::Push(960, 540); $hidden = WaitFor { -not [Z]::Above($bar, $over) } 10; Start-Sleep -Milliseconds $pause
    [Z]::Push(960, 0); $clock = [Diagnostics.Stopwatch]::StartNew(); $shown = WaitFor { [Z]::Above($bar, $over) } 5; $took = $clock.ElapsedMilliseconds; $mouse = [Z]::Mouse()
    $again = 'no hace falta'
    if (-not $shown) { [Z]::Push(960, 540); Start-Sleep 1; [Z]::Push(960, 0); $again = WaitFor { [Z]::Above($bar, $over) } 5 }
    Dato $name "se esconde $hidden · sale $shown en $took ms · otra vez $again · $mouse · repasos $((State).shell.watch | ConvertTo-Json -Compress) · juego $((State).system.game | ConvertTo-Json -Compress)"
    [Z]::Push(960, 540); Start-Sleep -Milliseconds 1200; Stop-Process -Id $p.Id -Force; Start-Sleep -Seconds 1
}
# Dos iconos de colores lisos (con los de la máquina, los que caben sin desplegar la bandeja). Cada 0,2 s apunta dónde le dicen que está cada uno, y siempre, quién recibe un clic.
$tray = BuildApp 'Iconos' @'
using System; using System.Drawing; using System.IO; using System.Reflection; using System.Runtime.InteropServices; using System.Windows.Forms;
static class P {
    [StructLayout(LayoutKind.Sequential)] struct ID { public int cb; public IntPtr h; public int id; public Guid guid; }
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
    [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref ID i, out RECT r);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr c);
    static object Field(NotifyIcon i, string name) { return typeof(NotifyIcon).GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).GetValue(i); }
    [STAThread] static void Main(string[] a) {
        SetProcessDpiAwarenessContext(new IntPtr(-4));
        var colors = new[] { Color.FromArgb(230, 0, 200), Color.FromArgb(0, 200, 60) }; var icons = new NotifyIcon[2];
        for (int n = 0; n < 2; n++) {
            var bmp = new Bitmap(32, 32); using (var g = Graphics.FromImage(bmp)) g.Clear(colors[n]);
            int me = n; icons[n] = new NotifyIcon { Icon = Icon.FromHandle(bmp.GetHicon()), Text = "Color " + n, Visible = true };
            icons[n].MouseUp += (s, e) => File.AppendAllText(a[0], me + " " + e.Button + "\n");
        }
        var t = new Timer { Interval = 200 };
        t.Tick += (s, e) => {
            string all = "";
            foreach (var i in icons) {
                var id = new ID { cb = Marshal.SizeOf(typeof(ID)), h = ((NativeWindow)Field(i, "window")).Handle, id = Convert.ToInt32(Field(i, "id")) }; RECT r;
                all += Shell_NotifyIconGetRect(ref id, out r) == 0 ? r.L + "," + r.T + "," + r.R + "," + r.B + " " : "no ";
            }
            try { File.WriteAllText(a[1], all.Trim()); } catch { }
        };
        t.Start(); Application.Run();
    }
}
'@
$bottom = $false
function BarNow() { , [Screens]::Rect([T]::ByTitle('LightDesktop Bar')) }
function CheckTray([string]$name, [double]$zoom) {
    $log = Join-Path $Out 'clics.txt'; $file = Join-Path $Out 'sitios.txt'; Remove-Item $log, $file -ErrorAction SilentlyContinue
    $p = Start-Process $tray -ArgumentList "`"$log`"", "`"$file`"" -PassThru
    [T]::Move(960, 700)
    $colors = @(@(230, 0, 200), @(0, 200, 60)); $size = "$(26 * $zoom)x$(32 * $zoom)"
    # El dibujo mide 16 puntos y va en el centro de su sitio: sus cuatro esquinas, del color; por fuera, no.
    $see = {
        $script:said = "$(Get-Content $file -Raw -ErrorAction SilentlyContinue)".Trim(); $script:places = @($script:said -split ' ')
        if ($places.Count -ne 2 -or $places -contains 'no') { return $false }
        # Hasta que la barra se queda con la bandeja contesta Explorer, y sus sitios no están en ella.
        $b = BarNow; $script:wrong = foreach ($place in $places) { $r = [int[]]($place -split ','); if ($r[0] -lt 9 -or $r[2] -gt 1911 -or $r[1] -lt $b[1] -or $r[3] -gt $b[3]) { "$place no está en la barra ($($b -join ','))" } }
        if ($script:wrong) { return $false }
        $bmp = [System.Drawing.Bitmap]::new(1920, $b[3] - $b[1]); $g = [System.Drawing.Graphics]::FromImage($bmp)
        try {
            $g.CopyFromScreen(0, $b[1], 0, 0, $bmp.Size)
            $script:wrong = for ($n = 0; $n -lt 2; $n++) {
                $r = [int[]]($places[$n] -split ','); if ("$($r[2] - $r[0])x$($r[3] - $r[1])" -ne $size) { "el $n mide $($r[2] - $r[0])x$($r[3] - $r[1]), no $size" }
                $x = ($r[0] + $r[2]) / 2; $y = ($r[1] + $r[3]) / 2 - $b[1]; $half = 8 * $zoom
                foreach ($corner in @(-1, -1), @(1, -1), @(-1, 1), @(1, 1)) {
                    foreach ($edge in @(($half - 2), $true), @(($half + 2), $false)) {
                        $c = $bmp.GetPixel([int]($x + $corner[0] * $edge[0]), [int]($y + $corner[1] * $edge[0])); $w = $colors[$n]
                        $is = [Math]::Abs($c.R - $w[0]) + [Math]::Abs($c.G - $w[1]) + [Math]::Abs($c.B - $w[2]) -lt 60
                        if ($is -ne $edge[1]) { "el $n, a $($edge[0]) del centro: $($c.R),$($c.G),$($c.B)" }
                    }
                }
            }
        } finally { $g.Dispose(); $bmp.Dispose() }
        -not $script:wrong
    }
    $ok = WaitFor $see 15; Shot "bandeja-$name"
    Check "bandeja-$name-sitio" $ok "$said · $($wrong -join ' · ')"
    $got = @()
    if ($places.Count -eq 2 -and $places -notcontains 'no') {
        foreach ($n in 0, 1, 1) {
            $r = [int[]]($places[$n] -split ','); $at = @([int](($r[0] + $r[2]) / 2), [int](($r[1] + $r[3]) / 2)); $want = @(Get-Content $log -ErrorAction SilentlyContinue).Count
            if ($want -lt 2) { [T]::Click($at[0], $at[1]) } else { [T]::RightClick($at[0], $at[1]) }
            [void](WaitFor { @(Get-Content $log -ErrorAction SilentlyContinue).Count -gt $want } 5)
        }
        $got = @(Get-Content $log -ErrorAction SilentlyContinue)
    }
    Check "bandeja-$name-clics" (($got -join ', ') -eq '0 Left, 1 Left, 1 Right') ($got -join ', ')
    Stop-Process -Id $p.Id -Force; [T]::Move(960, 700)
}

$diag = Join-Path $env:TEMP 'ld-diag.txt'
function Told([string]$name) { Dato "$name, por dentro" (@(Get-Content $diag -ErrorAction SilentlyContinue | Select-Object -Last 14) -join "`n    "); Remove-Item $diag -ErrorAction SilentlyContinue }
function Icons($act) {
    $i = Start-Process $tray -ArgumentList "`"$Out\c.txt`"", "`"$Out\s.txt`"" -PassThru
    [void](WaitFor { $r = "$(Get-Content "$Out\s.txt" -Raw -ErrorAction SilentlyContinue)".Split(' ')[0] -split ','; $r.Count -eq 4 -and [int]$r[1] -lt 60 } 15)
    $r = [int[]]("$(Get-Content "$Out\s.txt" -Raw)".Split(' ')[0] -split ','); & $act ([int](($r[0] + $r[2]) / 2)) ([int](($r[1] + $r[3]) / 2)); Start-Sleep 1; Stop-Process -Id $i.Id -Force; [T]::Move(960, 700)
}
$cfg = @{ bar = @{ tray = $true; own_panel = $true } }
try {
    SetText 100
    StartLightDesktop $cfg; Icons { param($x, $y) [T]::Move($x, $y) }; Probe 'solo por encima' $plain 700; Told 'solo por encima'
    Icons { param($x, $y) [T]::Click($x, $y) }; Probe 'izquierdo' $plain 700; Told 'izquierdo'
    StartLightDesktop $cfg; Icons { param($x, $y) [T]::RightClick($x, $y) }; Probe 'derecho' $plain 700; Told 'derecho'
    StartLightDesktop $cfg; [T]::Click(1000, 22); [T]::Move(960, 700); Probe 'hueco de la barra' $plain 700; Told 'hueco de la barra'
    StartLightDesktop $cfg; [T]::Click(1870, 22); Start-Sleep 2; [T]::Tap(0x1B); Start-Sleep 1; [T]::Move(960, 700); Probe 'reloj' $plain 700; Told 'reloj'
} catch { Broken $_ } finally { RestoreText }
Finish
