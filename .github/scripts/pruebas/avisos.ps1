# Los avisos: ventana propia, encima de cualquier otra, sin quitar el foco ni los clics.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
$title = 'LightDesktop Avisos'
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class A {
    [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Ri, B; }
    [StructLayout(LayoutKind.Sequential)] public struct P { public int X, Y; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(P p);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint f);
    [DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
    [DllImport("user32.dll")] static extern bool GetLayeredWindowAttributes(IntPtr h, out uint key, out byte alpha, out uint flags);
    [DllImport("user32.dll")] static extern bool SystemParametersInfoW(uint a, uint b, out int c, uint d);
    public static int[] Rect(IntPtr h) { R r; GetWindowRect(h, out r); return new int[] { r.L, r.T, r.Ri, r.B }; }
    public static IntPtr At(int x, int y) { return GetAncestor(WindowFromPoint(new P { X = x, Y = y }), 2); }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder s, int n);
    public static string Name(IntPtr h) { var s = new System.Text.StringBuilder(200); GetWindowTextW(h, s, 200); return s.ToString(); }
    public static long Ex(IntPtr h) { return GetWindowLongPtrW(h, -20).ToInt64(); }
    public static int Alpha(IntPtr h) { uint k, f; byte a; return GetLayeredWindowAttributes(h, out k, out a, out f) ? a : -1; }
    public static bool Animations() { int on; SystemParametersInfoW(0x1042, 0, out on, 0); return on != 0; }
    [DllImport("user32.dll", EntryPoint = "SystemParametersInfoW")] static extern bool Set(uint a, uint b, IntPtr c, uint d);
    public static void Animate() { Set(0x1043, 0, new IntPtr(1), 2); }
}
"@
# Una ventana que cuenta sus clics y, con «full», ocupa la pantalla entera sin bordes.
$app = BuildApp 'otra' @'
using System; using System.Drawing; using System.IO; using System.Windows.Forms;
class Otra : Form {
    int clicks;
    [STAThread] static void Main(string[] a) { Application.Run(new Otra(a[0], a.Length > 1 ? a[1] : "")); }
    Otra(string mode, string log) {
        Text = "Otra " + mode + " 0"; BackColor = mode == "full" ? Color.DarkRed : Color.SteelBlue; StartPosition = FormStartPosition.Manual; Bounds = Screen.PrimaryScreen.Bounds;
        if (mode == "full") FormBorderStyle = FormBorderStyle.None; else if (mode == "max") WindowState = FormWindowState.Maximized; else Bounds = new Rectangle(300, 300, 500, 300);
        MouseDown += delegate { clicks++; Text = "Otra " + mode + " " + clicks; };
        if (mode == "globo") {
            var icon = new NotifyIcon { Icon = SystemIcons.Information, Text = "Globo de prueba", Visible = true };
            icon.BalloonTipClicked += delegate { File.WriteAllText(log, "clic"); };
            var t = new Timer { Interval = 3000 }; t.Tick += delegate { t.Stop(); icon.ShowBalloonTip(9000, "Mensaje nuevo", "Pulsa para leerlo", ToolTipIcon.Info); }; t.Start();
        }
    }
}
'@
function Notify([hashtable]$what) { Invoke-RestMethod "http://127.0.0.1:$(Port)/api/notify" -Method Post -ContentType 'application/json; charset=utf-8' -Body ([Text.Encoding]::UTF8.GetBytes(($what | ConvertTo-Json))) | Out-Null }
function Post([string]$path, [string]$body = '{}') { try { Invoke-RestMethod "http://127.0.0.1:$(Port)$path" -Method Post -ContentType 'application/json' -Body $body | Out-Null } catch { Write-Host $_ } }
function Toasts() { [T]::ByTitle($title) }
function Pixel([int]$x, [int]$y) { $b = New-Object System.Drawing.Bitmap 1, 1; $g = [System.Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($x, $y, 0, 0, $b.Size); $c = $b.GetPixel(0, 0); $g.Dispose(); $b.Dispose(); '{0:X2}{1:X2}{2:X2}' -f $c.R, $c.G, $c.B }
function Middle() { $r = [A]::Rect((Toasts)); return @([int](($r[0] + $r[2]) / 2), [int](($r[1] + $r[3]) / 2)) }
function Where-Is($seen, $m) { $s = State; "a la vista: {0} · en {1},{2} está «{3}» · delante: «{4}» · {5} · avisos: {6}" -f $seen, $m[0], $m[1], [A]::Name([A]::At($m[0], $m[1])), [A]::Name([T]::GetForegroundWindow()), ($s.ui | ConvertTo-Json -Compress), ($s.toasts | ConvertTo-Json -Compress) }
# A la vista de verdad: hasta su primer dibujo la ventana está, pero transparente.
function Shown([int]$seconds = 6) { WaitFor { [T]::Seen($title) -and [A]::Alpha((Toasts)) -gt 0 } $seconds }
function Gone([int]$seconds = 6) { WaitFor { (Toasts) -eq [IntPtr]::Zero } $seconds }
$long = 'Quedan 3 GB libres de 500 GB. Libera espacio desde Optimizar o mueve las carpetas grandes a otra unidad; si se llena del todo, algunos programas pueden dejar de guardar tu trabajo sin avisar.'

# La máquina de pruebas las trae apagadas; en un PC corriente están encendidas.
[A]::Animate()
StartLightDesktop @{}
Dato 'animaciones de Windows' ([A]::Animations())
$p = Start-Process $app -ArgumentList 'max' -PassThru
$null = WaitFor { $p.Refresh(); $p.MainWindowHandle -ne [IntPtr]::Zero } 10
$front = $p.MainWindowHandle
[T]::Click(600, 600); Start-Sleep -Milliseconds 700
Check 'otra-ventana-delante' ([T]::GetForegroundWindow() -eq $front)
Check 'sin-avisos-no-hay-ventana' ((Toasts) -eq [IntPtr]::Zero)

# --- Encima, sin el foco y del tamaño justo ---
Notify @{ title = 'El disco D: está casi lleno'; message = $long; level = 'warning'; seconds = 40 }
# El canto izquierdo del aviso es de su color: lo que se ve ahí dice si la ventana parpadea en blanco o en negro antes de dibujarse.
# Solo cuenta desde que la ventana es visible: antes todavía no tiene opacidad.
$alphas = @(); $edge = @(); for ($i = 0; $i -lt 60; $i++) { $h = Toasts; if ([T]::Seen($title)) { $a = [A]::Alpha($h); if ($alphas[-1] -ne $a) { $alphas += $a }; $c = Pixel 1529 100; if ($edge[-1] -ne $c) { $edge += $c } }; Start-Sleep -Milliseconds 10 }
Dato 'canto del aviso al entrar (la de detrás: SteelBlue, 4682B4)' $edge
Dato 'opacidades al entrar' $alphas
Check 'aviso-visible' (Shown)
# Sin gráfica no hay fundido a propósito: sale de golpe, y el primer instante transparente puede verse o no.
$soft = (State).ui.software_drawing
Check 'entra-como-toca' ($alphas[-1] -eq 255 -and $(if ($soft) { -not ($alphas | Where-Object { $_ -notin 0, 255 }) } else { $alphas.Count -ge 2 })) ("sin gráfica: {0} · {1}" -f $soft, ($alphas -join ' '))
Start-Sleep -Milliseconds 800
$h = Toasts; $r = [A]::Rect($h); $m = Middle; Dato 'rectángulo' $r; Dato 'zona de trabajo' (State).shell.work_areas
Check 'aviso-encima' ([A]::At($m[0], $m[1]) -eq $h -and [A]::At($r[0] + 4, $r[3] - 4) -eq $h)
Check 'aviso-dibujado' ((Pixel ($r[0] + 1) $m[1]) -eq 'FFAA46') (Pixel ($r[0] + 1) $m[1])
Check 'aviso-sin-foco' ([T]::GetForegroundWindow() -eq $front)
Check 'aviso-no-sale-en-alt-tab' (([A]::Ex($h) -band 0x08000080) -eq 0x08000080) ('{0:x}' -f [A]::Ex($h))
Check 'alrededor-es-de-la-otra' ([A]::At($r[0] - 6, $m[1]) -eq $front -and [A]::At($m[0], $r[3] + 6) -eq $front)
Notify @{ title = 'Copia terminada'; level = 'success'; seconds = 40 }
$grown = WaitFor { $n = [A]::Rect((Toasts)); ($n[3] - $n[1]) -gt ($r[3] - $r[1]) + 20 } 4
Check 'dos-avisos-una-ventana' $grown; Shot 'avisos-sobre-ventana-maximizada'

# --- Quieto no gasta ---
$ld = Get-Process LightDesktop | Sort-Object WorkingSet64 -Descending | Select-Object -First 1
$cpu = { $ld.Refresh(); $ld.TotalProcessorTime.TotalMilliseconds }
$a = & $cpu; Start-Sleep -Seconds 5; $b = & $cpu
Dato 'CPU con avisos quietos (ms en 5 s)' ([int]($b - $a))

# --- Clic: los cierra de uno en uno y no llega a la de detrás ---
$p.Refresh(); $before = $p.MainWindowTitle
$r = [A]::Rect((Toasts)); [T]::Click($r[0] + 150, $r[1] + 30)
Check 'clic-cierra-uno' (WaitFor { $n = [A]::Rect((Toasts)); (Toasts) -ne [IntPtr]::Zero -and ($n[3] - $n[1]) -lt ($r[3] - $r[1]) - 20 } 4)
$m = Middle; [T]::Click($m[0], $m[1])
Check 'clic-cierra-el-ultimo' (Gone 4)
$p.Refresh(); Check 'clic-no-llega-detras' ($p.MainWindowTitle -eq $before) $p.MainWindowTitle
Check 'clic-no-quita-el-foco' ([T]::GetForegroundWindow() -eq $front)
[T]::Move(600, 600); Start-Sleep -Seconds 1
$a = & $cpu; Start-Sleep -Seconds 5; $b = & $cpu
Dato 'CPU sin avisos (ms en 5 s)' ([int]($b - $a))

# --- Se va solo, y con el ratón encima no ---
$clock = [Diagnostics.Stopwatch]::StartNew()
Notify @{ title = 'Aviso corto'; seconds = 3 }
$seen = Shown; $gone = Gone 8
Check 'se-va-solo' ($seen -and $gone -and $clock.Elapsed.TotalSeconds -gt 2.5) ('{0:n1} s' -f $clock.Elapsed.TotalSeconds)
Notify @{ title = 'Aviso con el ratón encima'; seconds = 3 }
$seen = Shown; $m = Middle; [T]::Move($m[0], $m[1]); [T]::Move($m[0] + 20, $m[1] + 3); Start-Sleep -Seconds 6
Check 'raton-encima-lo-detiene' ($seen -and [T]::Seen($title)); Shot 'aviso-con-el-raton-encima'
[T]::Move(600, 600)
Check 'al-irse-el-raton-se-va' (Gone 6)

# --- Lleva a algún sitio, y se ve también con el Director abierto ---
# Quién ha estado delante durante unos segundos, con el momento de cada cambio.
function Trace([int]$ms) {
    $clock = [Diagnostics.Stopwatch]::StartNew(); $steps = @(); $last = ''
    while ($clock.ElapsedMilliseconds -lt $ms) {
        $now = '{0}{1}{2}' -f [A]::Name([T]::GetForegroundWindow()), $(if ((Toasts) -ne [IntPtr]::Zero) { ' +avisos' }), $(if ([T]::Seen('LightDesktop Director')) { ' +director' })
        if ($now -ne $last) { $steps += "$($clock.ElapsedMilliseconds) $now"; $last = $now }; Start-Sleep -Milliseconds 5
    }
    $steps -join ' | '
}
$stays = @(); $ghost = $false
for ($n = 1; $n -le 6; $n++) {
    Post '/api/close'; $null = WaitFor { [T]::ByTitle('LightDesktop Director') -eq [IntPtr]::Zero } 10; [T]::Click(600, 600)
    Notify @{ title = 'Mira el equipo'; message = 'Abre Dispositivo'; seconds = 30; open = 'device' }
    $null = Shown; Start-Sleep -Milliseconds 500; $m = Middle; [T]::Click($m[0], $m[1]); $trace = Trace 4000; $ui = (State).ui
    if ($trace -match 'egui window') { $ghost = $true }
    $stays += $ui.director_open; Write-Host "  [DATO] apertura ${n}: $($ui.director_open) · $trace"
}
Check 'clic-abre-su-destino' ($stays -notcontains $false) ($stays -join ' ')
Check 'sin-ventanas-fantasma' (-not $ghost)
Notify @{ title = 'Con el Director abierto'; seconds = 30 }
$clock = [Diagnostics.Stopwatch]::StartNew(); $seen = Shown 10; Dato 'tarda en salir con el Director dibujando (ms)' $clock.ElapsedMilliseconds
Start-Sleep -Seconds 1; $m = Middle
Check 'encima-del-director' ($seen -and [A]::At($m[0], $m[1]) -eq (Toasts) -and (State).ui.director_open) (Where-Is $seen $m); Shot 'aviso-sobre-el-director'
[T]::Press($m[0], $m[1]); Dato 'delante con el botón pulsado' ([A]::Name([T]::GetForegroundWindow())); [T]::Release(); $closed = Gone 8; Start-Sleep -Seconds 1
Check 'cerrarlo-no-cierra-el-director' ($closed -and (State).ui.director_open) (Where-Is $closed $m)
# Al abrirse, el foco puede ir y volver un instante: no debe cerrarse solo.
function Reopened() { Post '/api/close'; Start-Sleep -Seconds 1; Post '/api/open' '{"tab":"director"}'; Start-Sleep -Seconds 4; (State).ui.director_open }
$plain = @(1..5 | ForEach-Object { Reopened }); $with = @(1..5 | ForEach-Object { Notify @{ title = "Reabrir $_"; seconds = 3 }; Reopened })
Check 'reabierto-se-queda' (($plain + $with) -notcontains $false) ("sin avisos: {0} · con uno: {1}" -f ($plain -join ' '), ($with -join ' '))
Post '/api/close'; $null = WaitFor { [T]::ByTitle('LightDesktop Director') -eq [IntPtr]::Zero } 10; $null = Gone 10
Notify @{ title = 'Antes de abrir el Director'; seconds = 30 }; $null = Shown; Post '/api/open' '{"tab":"director"}'
$null = WaitFor { [A]::Name([T]::GetForegroundWindow()) -eq 'LightDesktop Director' } 10; $m = Middle; $over = WaitFor { [A]::At($m[0], $m[1]) -eq (Toasts) } 10; Start-Sleep -Seconds 2
Check 'el-director-no-lo-tapa' ($over -and [A]::At($m[0], $m[1]) -eq (Toasts) -and (State).ui.director_open) (Where-Is (Toasts) $m)
[T]::Click($m[0], $m[1]); Check 'el-de-antes-se-cierra' (Gone 8); Post '/api/close'; Start-Sleep -Seconds 1

# --- Pantalla completa: esperan ---
$full = Start-Process $app -ArgumentList 'full' -PassThru
$null = WaitFor { $full.Refresh(); $full.MainWindowHandle -ne [IntPtr]::Zero } 10
[T]::Click(900, 600); Start-Sleep -Milliseconds 1200
Check 'pantalla-completa-delante' ([T]::GetForegroundWindow() -eq $full.MainWindowHandle)
Notify @{ title = 'Llegó durante el vídeo'; message = 'Sale al terminar'; seconds = 5 }
$never = $true; $when = @(); for ($i = 0; $i -lt 28; $i++) { if ([T]::Seen($title)) { $never = $false; $when += "{0} ms, delante «{1}»" -f ($i * 250), [A]::Name([T]::GetForegroundWindow()) }; Start-Sleep -Milliseconds 250 }
$held = @((State).toasts | Where-Object { $_.title -eq 'Llegó durante el vídeo' -and -not $_.shown })
Check 'a-pantalla-completa-espera' ($never -and $held.Count -eq 1) ('vista: {0} · avisos: {1} · {2}' -f ($when -join '; '), ((State).toasts | ConvertTo-Json -Compress), ((State).ui | ConvertTo-Json -Compress)); Shot 'pantalla-completa'
Stop-Process -Id $full.Id -Force
Check 'sale-al-terminar' (Shown 6)
# Y si la pantalla completa llega con el aviso ya a la vista, se retira y vuelve.
$full = Start-Process $app -ArgumentList 'full' -PassThru; Start-Sleep -Seconds 2; [T]::Click(900, 600)
$hidden = WaitFor { -not [T]::Seen($title) } 3; Stop-Process -Id $full.Id -Force
Check 'se-retira-y-vuelve' ($hidden -and (Shown 6)); $null = Gone 9
Dato 'historial' @((State).notices | ForEach-Object { $_.title })
Check 'historial' (@((State).notices).Count -ge 7 -and (State).notices[0].title -eq 'Llegó durante el vídeo')
Stop-Process -Id $p.Id -Force

# --- Como shell y con la barra abajo: el globo de un programa, y su clic le llega ---
StartLightDesktop @{ style = 'glass'; bar = @{ position = 'bottom' } } -Shell
$mark = Join-Path $Out 'globo.txt'
$globo = Start-Process $app -ArgumentList "globo `"$mark`"" -PassThru
$seen = Shown 15; Start-Sleep -Seconds 1
Check 'globo-de-un-programa' $seen; Shot 'globo-como-shell'
if ($seen) {
    $r = [A]::Rect((Toasts)); $m = Middle; Dato 'rectángulo abajo' $r; Dato 'zona de trabajo' (State).shell.work_areas
    Check 'junto-a-la-barra-de-abajo' ($r[3] -lt 1080 -and $r[3] -gt 980)
    [T]::Click($m[0], $m[1])
    Check 'el-programa-recibe-el-clic' (WaitFor { Test-Path $mark } 5)
}
Stop-Process -Id $globo.Id -Force
CloseLightDesktop; Start-Process explorer.exe; Start-Sleep -Seconds 5

# --- Con la barra desactivada también ---
CloseLightDesktop
@{ first_run_done = $true; bar = @{ enabled = $false } } | ConvertTo-Json | Set-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Encoding utf8
Remove-Item (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'runtime.json') -ErrorAction SilentlyContinue
Start-Process $Exe; $null = WaitFor { Test-Path (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'runtime.json') } 20; Start-Sleep -Seconds 5
Notify @{ title = 'Sin barra'; seconds = 6 }
Check 'sin-barra-tambien-salen' (Shown 5); Shot 'aviso-sin-barra'
Finish
