# El tamaño de texto de Windows donde la barra lo nota de otra manera: en reposo con LowEnd, en los iconos
# de la bandeja propia, escondida tras un juego, al soltar archivos en el escritorio y como shell.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
. (Join-Path $PSScriptRoot '..\virtuales.ps1')
[Screens]::Exact(); $env:LIGHTDESKTOP_NEWS = 'off'
$started = [Diagnostics.Stopwatch]::StartNew()
function Mark([string]$what) { Write-Host ("--- {0:n0} s · {1}" -f $started.Elapsed.TotalSeconds, $what) }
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
    public static string Mouse() { var c = new CI { Size = Marshal.SizeOf(typeof(CI)) }; GetCursorInfo(ref c); return (c.Flags & 1) != 0 ? "a la vista" : "oculto"; }
    [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr h, int i);
    public static bool Topmost(IntPtr h) { return (GetWindowLongW(h, -20) & 8) != 0; }
    // La consola de la máquina tapa parte del escritorio: se minimiza y vuelve al acabar.
    public static void Show(IntPtr h, bool on) { ShowWindow(h, on ? 4 : 7); }
}
"@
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
$window = BuildApp 'Ventana' 'using System.Windows.Forms; static class P { [System.STAThread] static void Main() { Application.Run(new Form { Text = "Ventana de prueba", WindowState = FormWindowState.Maximized }); } }'
$game = BuildApp 'Juego' 'using System.Windows.Forms; using System.Drawing; static class P { [System.STAThread] static void Main() { var f = new Form { Text = "Juego de prueba", FormBorderStyle = FormBorderStyle.None, StartPosition = FormStartPosition.Manual, Bounds = Screen.PrimaryScreen.Bounds, BackColor = Color.Black }; f.Shown += (s, e) => f.Activate(); Application.Run(f); } }'

$bottom = $false
function BarNow() { , [Screens]::Rect([T]::ByTitle('LightDesktop Bar')) }
# La barra con ese alto, y la zona de trabajo justo lo que deja libre.
function BarIs([int]$tall) {
    $b = BarNow; $w = [Screens]::Areas(900, 500)[4..7]
    ($b -join ',') -eq $(if ($bottom) { "0,$(1080 - $tall),1920,1080" } else { "0,0,1920,$tall" }) -and ($w -join ',') -eq $(if ($bottom) { "0,0,1920,$(1080 - $tall)" } else { "0,$tall,1920,1080" })
}
function Places() { "barra $((BarNow) -join ',') · zona de trabajo $([Screens]::Areas(900, 500)[4..7] -join ',')" }
function TextTo([int]$percent, [int]$tall) { SetText $percent; Check "al-$percent" (WaitFor { (State).ui.text_scale -eq $percent -and (BarIs $tall) } 15) (Places) }

# --- En reposo ---
# Lo que se dibuja en unos segundos sin cambio de minuto. Algo de Windows puede despertarla una vez: una
# racha no se repite, y un gasto nuestro sale siempre. Con -Than, basta una vez en que no gaste más que eso.
# La barra se dibuja una vez cada tantos segundos: en 12 suele caer una, y a veces ninguna. Una no es de más.
function Rest([string]$name, $than) {
    $best = $null
    foreach ($try in 1..$(if ($than) { 3 } else { 2 })) {
        if ((Get-Date).Second -gt 44) { Start-Sleep -Seconds (62 - (Get-Date).Second) }
        $a = (State).ui; Start-Sleep -Seconds 12; $b = (State).ui
        $now = [pscustomobject]@{ barra = $b.frames - $a.frames; escritorio = $b.desktop_frames - $a.desktop_frames; director = $b.director_frames - $a.director_frames }
        Dato "$name, intento $try" $now
        if ($than -and $now.barra -le [math]::Max($than.barra, 1) -and $now.escritorio -le $than.escritorio -and $now.director -le $than.director) { return $now }
        if (-not $best -or $now.barra + $now.escritorio + $now.director -lt $best.barra + $best.escritorio + $best.director) { $best = $now }
        if ($best.barra + $best.escritorio + $best.director -eq 0) { break }
    }
    $best
}
function Post([string]$path, $body = @{}) { Invoke-RestMethod "http://127.0.0.1:$(Port)$path" -Method Post -ContentType 'application/json' -Body ($body | ConvertTo-Json -Compress) | Out-Null }
# Con el Director abierto y sin tocarlo.
function RestOpen([string]$name, $than) {
    Post '/api/open' @{ tab = 'director' }; [void](WaitFor { [T]::Seen('LightDesktop Director') } 10)
    [void](WaitFor { $n = (State).ui.director_frames; Start-Sleep -Milliseconds 1500; $n -gt 0 -and (State).ui.director_frames -eq $n } 12)
    Rest $name $than; Shot $name; Post '/api/close'; [void](WaitFor { -not [T]::Seen('LightDesktop Director') } 8)
}

# --- La bandeja ---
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

# --- Escondida tras algo a pantalla completa ---
# Siempre después de haber pulsado la barra: desde entonces, Windows pone pegas a subirla.
function CheckReveal([string]$name, [int]$tall) {
    $p = Start-Process $game -PassThru; [void](WaitFor { [T]::Seen('Juego de prueba') } 15)
    $over = [T]::ByTitle('Juego de prueba'); $bar = [T]::ByTitle('LightDesktop Bar')
    # Donde empieza a contar el ratón, y dentro de lo que ha crecido la barra.
    $edge = if ($bottom) { 1079 } else { 0 }; $deep = if ($bottom) { 1080 - $tall + 3 } else { $tall - 4 }
    [Z]::Push(960, 540); $hidden = WaitFor { -not [Z]::Above($bar, $over) } 10
    $clock = [Diagnostics.Stopwatch]::StartNew()
    [Z]::Push(960, $edge); $shown = WaitFor { [Z]::Above($bar, $over) } 10; $mouse = [Z]::Mouse()
    [Z]::Push(960, $deep); $arrived = $clock.ElapsedMilliseconds
    $where = (BarNow) -join ','; $right = $where -eq $(if ($bottom) { "0,$(1080 - $tall),1920,1080" } else { "0,0,1920,$tall" })
    # El juego es negro: lo que no lo sea en esa franja es la barra.
    $bmp = [System.Drawing.Bitmap]::new(1, $tall); $g = [System.Drawing.Graphics]::FromImage($bmp)
    $whole = WaitFor {
        $g.CopyFromScreen(700, $(if ($bottom) { 1080 - $tall } else { 0 }), 0, 0, $bmp.Size)
        $script:lit = @(0..($tall - 1) | Where-Object { $c = $bmp.GetPixel(0, $_); $c.R + $c.G + $c.B -gt 12 }).Count
        $script:lit -ge $tall - 2
    } 2
    $took = $clock.ElapsedMilliseconds; $lit = $script:lit; $g.Dispose(); $bmp.Dispose()
    Dato "completa-${name}: entera en ms desde que el ratón toca el borde" $(if ($whole) { $took } else { "no en $took" })
    Start-Sleep -Milliseconds ([math]::Max(1, 1500 - ($clock.ElapsedMilliseconds - $arrived))); $stays = [Z]::Above($bar, $over)
    Shot "completa-$name"
    # El reloj, pulsado también ahí.
    [T]::Click(1850, $deep); $panel = WaitFor { [T]::Seen('LightDesktop Panel') } 8; Start-Sleep -Milliseconds 400; Shot "completa-$name-panel"; [T]::Tap(0x1B); [void](WaitFor { -not [T]::Seen('LightDesktop Panel') } 8)
    [Z]::Push(960, 540); $gone = WaitFor { -not [Z]::Above($bar, $over) } 10
    Stop-Process -Id $p.Id -Force; $back = WaitFor { [Z]::Topmost($bar) } 10
    Check "completa-$name" ($hidden -and $shown -and $stays -and $right -and $lit -ge $tall - 2 -and $panel -and $gone -and $back) "se esconde $hidden · con el ratón $mouse sale $shown · sigue con el ratón a $deep $stays · $where, $lit filas pintadas · el reloj abre el panel $panel · se vuelve a esconder $gone · al cerrarlo queda siempre encima $back"
    [void](WaitFor { -not [T]::Seen('Juego de prueba') } 8)
}

# --- Una ventana maximizada, que sigue a la barra cuando cambia ---
function CheckZoomed([string]$name, [int[][]]$steps) {
    $p = Start-Process $window -PassThru; [void](WaitFor { [T]::Seen('Ventana de prueba') } 15); $h = [T]::ByTitle('Ventana de prueba')
    foreach ($step in $steps) {
        SetText $step[0]; $tall = $step[1]; $want = if ($bottom) { "0,0,1920,$(1080 - $tall)" } else { "0,$tall,1920,1080" }
        $ok = WaitFor { (BarIs $tall) -and ([Screens]::Seen($h) -join ',') -eq $want } 15
        Check "maximizada-$name-$($step[0])" $ok "ventana $([Screens]::Seen($h) -join ',') · $(Places)"
    }
    Shot "maximizada-$name"; Stop-Process -Id $p.Id -Force; [void](WaitFor { -not [T]::Seen('Ventana de prueba') } 8)
}

$desk = [Environment]::GetFolderPath('Desktop'); $file = Join-Path $desk 'LDt-suelto.txt'; $folder = Join-Path $desk 'LDt-carpeta'
$quiet = @{ performance = @{ low_end = $true }; bar = @{ tray = $true; own_panel = $true; show_metrics = $false }; desktop = @{ widgets = @{ system = $false } } }
try {
    SetText 100; New-Item -ItemType Directory $folder -Force | Out-Null; Set-Content $file 'de prueba'
    # --- LowEnd ---
    StartLightDesktop $quiet; [T]::Move(960, 700); Start-Sleep -Seconds 6
    $plain = Rest 'reposo al 100'; $plainOpen = RestOpen 'director al 100'
    TextTo 225 66
    $large = Rest 'reposo al 225' $plain; $largeOpen = RestOpen 'director al 225' $plainOpen
    Check 'reposo' ($large.barra -le [math]::Max($plain.barra, 1) -and $large.escritorio -le $plain.escritorio) "dibujos en 12 s: al 100, $($plain.barra) de la barra y $($plain.escritorio) del escritorio; al 225, $($large.barra) y $($large.escritorio)"
    Check 'reposo-director' ($largeOpen.director -le $plainOpen.director) "al 100, $($plainOpen.director) dibujos en 12 s; al 225, $($largeOpen.director)"
    Mark 'reposo'
    # Con LowEnd la barra se aparta del todo a pantalla completa: lo demás se mira sin él.
    $quiet.performance.low_end = $false; StartLightDesktop $quiet
    CheckTray 'arriba' 1.5; CheckReveal 'arriba' 66; CheckZoomed 'arriba' @(@(225, 66), @(100, 44), @(225, 66))
    Mark 'arriba'
    # --- Un archivo del escritorio, a una carpeta: con el texto cambiado en marcha, cada icono está en otro sitio ---
    TextTo 100 44; TextTo 150 66
    function At([string]$name) { $r = ((State).shell.desktop.drawn.icons | Where-Object name -like "$name*" | Select-Object -First 1).rect; if ($r) { , @([int](($r[0] + $r[2]) / 2), [int](($r[1] + $r[3]) / 2)) } }
    Start-Sleep -Seconds 1; $from = At 'LDt-suelto'; $to = At 'LDt-carpeta'
    # Lo que tape alguno de los dos, a un lado mientras tanto.
    $aside = @(foreach ($at in $from, $to) { if ($at) { $over = [Z]::Under($at[0], $at[1]); if ($over -ne [T]::ByTitle('LightDesktop Desktop')) { [Z]::Show($over, $false); $over; Start-Sleep -Milliseconds 600 } } })
    if ($from -and $to) { [T]::Press($from[0], $from[1]); [T]::Glide($from[0], $from[1], $to[0], $to[1]); Start-Sleep -Milliseconds 600; Shot 'soltar'; [T]::Release() }
    Check 'soltar-en-carpeta' (WaitFor { Test-Path (Join-Path $folder 'LDt-suelto.txt') } 8) "de $($from -join ',') a $($to -join ',')"
    foreach ($over in $aside) { [Z]::Show($over, $true) }

    # --- Con la barra abajo ---
    SetText 225; $bottom = $true; $quiet.bar.position = 'bottom'; StartLightDesktop $quiet
    CheckTray 'abajo' 1.5; CheckReveal 'abajo' 66; CheckZoomed 'abajo' @(@(100, 44), @(225, 66))
    Mark 'abajo'
    # --- Como shell ---
    $bottom = $false; $quiet.bar.position = 'top'; StartLightDesktop $quiet -Shell
    CheckZoomed 'shell' @(@(225, 66), @(100, 44), @(150, 66), @(225, 66)); CheckTray 'shell' 1.5; CheckReveal 'shell' 66
    TextTo 100 44; CheckTray 'shell-al-100' 1
    Mark 'shell'
} catch { Broken $_ } finally {
    RestoreText
    Remove-Item $file, $folder -Recurse -Force -ErrorAction SilentlyContinue
}
Finish
