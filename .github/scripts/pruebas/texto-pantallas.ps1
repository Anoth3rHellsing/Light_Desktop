# El tamaño de texto de Windows con monitores de escalas distintas: en cada uno, la barra, el Director, el
# selector, el panel, las miniaturas y el menú crecen lo que cabe, en su sitio y sin salirse, y el ratón
# acierta con ellos. Los monitores los pone el mismo controlador que en `pantallas.ps1`.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
. (Join-Path $PSScriptRoot '..\virtuales.ps1')
[Screens]::Exact()
$started = [Diagnostics.Stopwatch]::StartNew()
function Mark([string]$what) { Write-Host ("--- {0:n0} s · {1}" -f $started.Elapsed.TotalSeconds, $what) }
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W {
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int cmd);
    public static void Send(IntPtr h, int x, int y, int w, int hh) { ShowWindow(h, 9); SetWindowPos(h, IntPtr.Zero, x, y, w, hh, 0x14); }
    public static void Zoom(IntPtr h) { ShowWindow(h, 3); }
}
"@
$source = @'
using System; using System.Drawing; using System.Runtime.InteropServices; using System.Windows.Forms;
static class P {
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr c);
    [STAThread] static void Main(string[] a) {
        SetProcessDpiAwarenessContext(new IntPtr(-4));
        Application.Run(new Form { Text = a[0], StartPosition = FormStartPosition.Manual, Location = new Point(300, 300), Size = new Size(700, 450), BackColor = Color.FromArgb(30, 110, 160), AutoScaleMode = AutoScaleMode.None });
    }
}
'@

# --- Los monitores ---
$ready = $false
try { $ready = AddDisplays 2 @('1366x768', '1920x1080', '1920x1200', '2560x1440') } catch { Dato 'instalación' "$_" }
if (-not $ready) { Dato 'sin monitores virtuales' 'hoy no se han podido poner: no se prueba nada'; RemoveDisplays; exit 0 }
$names = [Screens]::Names($true)
$real = ($names | Where-Object { $_ -notmatch 'Virtual Display' } | Select-Object -First 1) -replace '\|.*', ''
$left, $right = $names | Where-Object { $_ -match 'Virtual Display' } | Select-Object -First 2 | ForEach-Object { $_ -replace '\|.*', '' }
function Mon([string]$dev, [int]$x, [int]$y, [int]$w, [int]$h, [int]$scale, [int]$turn = 0) { @{ dev = $dev; x = $x; y = $y; w = $w; h = $h; scale = $scale; turn = $turn } }
# El primero es el principal, y va en 0,0. Quedan en el orden de LightDesktop: ese y los demás de izquierda a derecha.
function Arrange([hashtable[]]$list) {
    $codes = @(); $first = $true
    foreach ($m in $list) { $codes += [Screens]::Put($m.dev, $m.x, $m.y, $m.w, $m.h, $m.turn, $first); $first = $false }
    foreach ($dev in $real, $left, $right) { if ($dev -notin $list.dev) { $codes += [Screens]::Put($dev, 0, 0, 0, 0, 0, $false) } }
    $codes += [Screens]::Apply()
    $scales = foreach ($m in $list) { [Screens]::Scale($m.dev, $m.scale) }
    $script:mons = @($list[0]) + @($list | Select-Object -Skip 1 | Sort-Object { $_.x })
    $wrong = @($codes | Where-Object { $_ -ne 0 }) + @($scales | Where-Object { $_ })
    if ($wrong) { Dato 'monitores' "Windows no ha aceptado algo: códigos $($codes -join ',') · escalas $($scales -join ',')" }
}

# --- Lo que debería medir cada cosa ---
$text = 225; $bottom = $false
# Lo que crece en ese monitor algo que necesita esos puntos para verse entero.
function Grows($m, [double]$w, [double]$h) { $k = $m.scale / 100; [Math]::Max(1.0, [Math]::Min($text / 100, [Math]::Min($m.w / $k / $w, $m.h / $k / $h))) }
function BarGrows($m) { [Math]::Min(1.5, (Grows $m 900 480)) }
function Whole($m) { , @($m.x, $m.y, ($m.x + $m.w), ($m.y + $m.h)) }
function BarRect($m) {
    $h = [int][Math]::Round(44 * (BarGrows $m) * $m.scale / 100, [MidpointRounding]::AwayFromZero)
    if ($bottom) { , @($m.x, ($m.y + $m.h - $h), ($m.x + $m.w), ($m.y + $m.h)) } else { , @($m.x, $m.y, ($m.x + $m.w), ($m.y + $h)) }
}
function Free($m) { $r = Whole $m; $b = BarRect $m; if ($bottom) { $r[3] = $b[1] } else { $r[1] = $b[3] }; , $r }
function RectOf([string]$title) { if ([T]::Seen($title)) { , [Screens]::Rect([T]::ByTitle($title)) } }
function Same($a, $b, [int]$slack = 0) { if (-not $a -or -not $b) { return $false }; foreach ($i in 0..3) { if ([Math]::Abs($a[$i] - $b[$i]) -gt $slack) { return $false } }; return $true }
function Near([double]$a, [double]$b, [double]$slack = 2) { [Math]::Abs($a - $b) -le $slack }
function Inside($r, $m) { $r -and $r[0] -ge $m.x -and $r[1] -ge $m.y -and $r[2] -le $m.x + $m.w -and $r[3] -le $m.y + $m.h }
# Lo que separa una ventana de la barra que la abre.
function Gap($r, $m) { $b = BarRect $m; if ($bottom) { $b[1] - $r[3] } else { $r[1] - $b[3] } }
function BarName([int]$i) { if ($i) { "LightDesktop Bar $($i + 1)" } else { 'LightDesktop Bar' } }
function DeskName([int]$i) { if ($i) { "LightDesktop Desktop $($i + 1)" } else { 'LightDesktop Desktop' } }

function Wrong() {
    if ((State).ui.text_scale -ne $text) { 'aún no sabe el tamaño de texto' }
    for ($i = 0; $i -lt $mons.Count; $i++) {
        $m = $mons[$i]; $area = [Screens]::Areas($m.x + 5, $m.y + 5)
        if (-not (Same $area[0..3] (Whole $m))) { "Windows tiene el monitor $i en $($area[0..3] -join ',')" }
        if (-not (Same (RectOf (DeskName $i)) (Whole $m))) { "fondo $i en $((RectOf (DeskName $i)) -join ',')" }
        if (-not (Same (RectOf (BarName $i)) (BarRect $m))) { "barra $i en $((RectOf (BarName $i)) -join ','), no en $((BarRect $m) -join ',')" }
        if (-not (Same $area[4..7] (Free $m))) { "zona de trabajo $i en $($area[4..7] -join ','), no en $((Free $m) -join ',')" }
    }
}
function CheckPlaces([string]$name) {
    $clock = [Diagnostics.Stopwatch]::StartNew(); $ok = WaitFor { @(Wrong).Count -eq 0 } 25; $took = $clock.ElapsedMilliseconds
    # Y que se quede así.
    Start-Sleep -Milliseconds 1000; $wrong = @(Wrong)
    Check $name ($ok -and -not $wrong) $(if ($wrong) { $wrong -join ' · ' } else { "en $took ms · barras: $((0..($mons.Count - 1) | ForEach-Object { (BarRect $mons[$_]) -join ',' }) -join ' | ')" })
    ShotAll $name
}
function ShotAll([string]$name, $m = $null) {
    $d = if ($m) { @($m.x, $m.y, $m.w, $m.h) } else { [Screens]::Desk() }
    $bmp = [System.Drawing.Bitmap]::new($d[2], $d[3]); $g = [System.Drawing.Graphics]::FromImage($bmp)
    try { $g.CopyFromScreen($d[0], $d[1], 0, 0, $bmp.Size); $bmp.Save((Join-Path $Out "$name.png")) } catch { Dato "captura $name" "$_" } finally { $g.Dispose(); $bmp.Dispose() }
}

function Post([string]$path, $body = @{}) { Invoke-RestMethod "http://127.0.0.1:$(Port)$path" -Method Post -ContentType 'application/json' -Body ($body | ConvertTo-Json -Compress) | Out-Null }
# Con Esc se va, si tiene el teclado: sin gráfica puede tardar en quedárselo.
function Closes([string]$name, [string]$title) {
    $h = [T]::ByTitle($title); [void](WaitFor { [T]::GetForegroundWindow() -eq $h } 8); [T]::Tap(0x1B)
    if (-not (WaitFor { -not [T]::Seen($title) } 8)) { Check "$name-esc" $false 'no se cierra con Esc' }
}
# Espera a que la ventana esté donde debe (`$good`) y la deja en `$script:r`.
function Appears([string]$title, [scriptblock]$good) { WaitFor { $script:r = RectOf $title; $script:r -and (& $good) } 12 }

function CheckWindows([string]$name, [int[]]$which) {
    foreach ($i in $which) {
        $m = $mons[$i]; $k = $m.scale / 100; $popup = (Grows $m 853 480) * $k; $middle = @(($m.x + [int]($m.w / 2)), ($m.y + [int]($m.h * 0.6)))
        [T]::Move($middle[0], $middle[1])
        # Director: el monitor entero.
        $drawn = (State).ui.director_frames; Post '/api/open' @{ tab = 'director' }
        $ok = Appears 'LightDesktop Director' { Same $r (Whole $m) }; [void](WaitFor { (State).ui.director_frames -ge $drawn + 3 } 15)
        Check "$name-director-$i" ($ok -and (Same (RectOf 'LightDesktop Director') (Whole $m))) "$((RectOf 'LightDesktop Director') -join ',')"
        ShotAll "$name-director-$i" $m; Post '/api/close'; [void](WaitFor { -not [T]::Seen('LightDesktop Director') } 8)
        # Selector: en el centro.
        Post '/api/open' @{ tab = 'windows' }
        $ok = Appears 'LightDesktop Ventanas' { (Inside $r $m) -and (Near (($r[0] + $r[2]) / 2) ($m.x + $m.w / 2)) -and (Near (($r[1] + $r[3]) / 2) ($m.y + $m.h / 2)) }
        Start-Sleep -Milliseconds 500; Check "$name-selector-$i" $ok "$($r -join ',')"
        ShotAll "$name-selector-$i" $m; Closes "$name-selector-$i" 'LightDesktop Ventanas'
        # Panel: en la esquina del reloj, que es donde se pulsa.
        $b = BarRect $m; $bar = (BarGrows $m) * $k; $panel = (Grows $m 1083 480) * $k
        [T]::Click($m.x + $m.w - [int](47 * $bar), [int](($b[1] + $b[3]) / 2))
        $ok = Appears 'LightDesktop Panel' { (Inside $r $m) -and (Near (Gap $r $m) (6 * $panel)) -and (Near ($m.x + $m.w - $r[2]) (6 * $panel)) -and ((Near ($r[2] - $r[0]) (340 * $panel)) -or (Near ($r[2] - $r[0]) (673 * $panel))) }
        Start-Sleep -Milliseconds 500; Check "$name-panel-$i" $ok ("{0} · crece {1:n2}" -f ($r -join ','), ($panel / $k))
        ShotAll "$name-panel-$i" $m; Closes "$name-panel-$i" 'LightDesktop Panel'
        # Miniatura del botón de una ventana que está en ese monitor: un clic en ella trae la ventana.
        [W]::Send($hwnd, $m.x + 60, $m.y + 300, 700, 450); [void][T]::SetForegroundWindow($other)
        $here = $i; $script:button = $null; [void](WaitFor { $script:button = (State).shell.taskbar.buttons | Where-Object { $_.monitor -eq $here -and $_.windows -contains [long]$hwnd } | Select-Object -First 1; $script:button } 8)
        if (-not $button) { Check "$name-boton-$i" $false 'la ventana no está en esa barra'; continue }
        $q = $button.rect; $at = @([int](($q[0] + $q[2]) / 2), [int](($q[1] + $q[3]) / 2))
        [T]::Move($at[0] - 6, $at[1]); [T]::Move($at[0], $at[1])
        $ok = Appears 'LightDesktop Miniatura' { (Inside $r $m) -and (Near (Gap $r $m) (6 * $popup)) -and ((Near (($r[0] + $r[2]) / 2) $at[0] 3) -or $r[0] -eq $m.x) }
        $script:card = $null; [void](WaitFor { $script:card = (State).shell.taskbar.cards | Where-Object { $_.window -eq [long]$hwnd } | Select-Object -First 1; $script:card } 5)
        Start-Sleep -Milliseconds 400; ShotAll "$name-miniatura-$i" $m
        $where = $r; $front = $false
        if ($card) { $c = $card.rect; [T]::Move($at[0], $at[1]); [T]::Click([int](($c[0] + $c[2]) / 2), [int](($c[1] + $c[3]) / 2)); $front = WaitFor { [T]::GetForegroundWindow() -eq $hwnd } 6 }
        Check "$name-miniatura-$i" ($ok -and $front) "$($where -join ',') · botón $($q -join ',') · su tarjeta $($card.rect -join ',') · el clic la trae: $front"
        [T]::Move($middle[0], $middle[1]); [void](WaitFor { -not [T]::Seen('LightDesktop Miniatura') } 6)
        # Menú
        [T]::RightClick($at[0], $at[1])
        $ok = Appears 'LightDesktop Menú' { (Inside $r $m) -and (Same $r (State).shell.menu.rect 1) -and (Near (Gap $r $m) (6 * $popup)) -and (Near ($r[2] - $r[0]) (224 * $popup) 3) }
        Start-Sleep -Milliseconds 400; Check "$name-menu-$i" $ok ("{0} · crece {1:n2}" -f ($r -join ','), ($popup / $k))
        ShotAll "$name-menu-$i" $m; Closes "$name-menu-$i" 'LightDesktop Menú'
        [T]::Move($middle[0], $middle[1])
    }
    Mark $name
}
# Los avisos salen en el principal.
function CheckToast([string]$name) {
    $m = $mons[0]; $area = Free $m; $size = 380 * (Grows $m 853 480) * $m.scale / 100
    Post '/api/notify' @{ title = 'Copia terminada'; message = 'Todo guardado.'; seconds = 6 }
    $ok = Appears 'LightDesktop Avisos' { $r[0] -ge $area[0] -and $r[1] -ge $area[1] -and $r[2] -le $area[2] -and $r[3] -le $area[3] -and (Near ($r[2] - $r[0]) $size) }
    Start-Sleep -Milliseconds 500; Check "$name-aviso" $ok "$($r -join ',') · libre $($area -join ',') · ancho esperado $([int]$size)"
    ShotAll "$name-aviso" $m; [void](WaitFor { -not [T]::Seen('LightDesktop Avisos') } 15)
}
function CheckZoomed([string]$name) {
    $bad = @()
    foreach ($m in $mons) {
        [W]::Send($hwnd, $m.x + 120, $m.y + 200, 700, 450); Start-Sleep -Milliseconds 200; [W]::Zoom($hwnd)
        if (-not (WaitFor { Same ([Screens]::Seen($hwnd)) (Free $m) } 5)) { $bad += "llega a $([Screens]::Seen($hwnd) -join ','), no a $((Free $m) -join ',')" }
    }
    Check $name (-not $bad) ($bad -join ' · ')
    [W]::Send($hwnd, $mons[0].x + 300, $mons[0].y + 300, 700, 450)
}

try {
    $app = BuildApp 'prueba' $source
    Arrange @((Mon $real 0 0 1920 1080 100), (Mon $left -2560 -200 2560 1440 150), (Mon $right 1920 0 1200 1920 125 1))
    SetText 225
    $window = Start-Process $app -ArgumentList '"ventana de prueba"' -PassThru; $second = Start-Process $app -ArgumentList '"otra ventana"' -PassThru
    [void](WaitFor { [T]::Seen('ventana de prueba') -and [T]::Seen('otra ventana') } 15)
    $hwnd = [T]::ByTitle('ventana de prueba'); $other = [T]::ByTitle('otra ventana')
    Mark 'monitores'
    StartLightDesktop @{ bar = @{ all_monitors = $true; own_panel = $true } }
    CheckPlaces 'tres'; CheckZoomed 'tres-maximizada'; CheckToast 'tres'
    CheckWindows 'tres' (0..2)
    # En marcha: el texto de siempre, y otra vez grande.
    SetText 100; $text = 100; CheckPlaces 'al-100'
    SetText 150; $text = 150; CheckPlaces 'al-150'
    # Otro principal, otras escalas y la barra abajo.
    SetText 225; $text = 225
    Arrange @((Mon $left 0 0 2560 1440 200), (Mon $real -1920 100 1920 1080 125), (Mon $right 2560 0 1366 768 125))
    CheckPlaces 'otros'; CheckToast 'otros'
    $bottom = $true; StartLightDesktop @{ bar = @{ all_monitors = $true; own_panel = $true; position = 'bottom' } }
    CheckPlaces 'abajo'; CheckZoomed 'abajo-maximizada'; CheckToast 'abajo'
    CheckWindows 'abajo' (0..2)
} catch { Broken $_ } finally {
    Stop-Process -Id $window.Id, $second.Id -Force -ErrorAction SilentlyContinue
    CloseLightDesktop; RestoreText
    Arrange @((Mon $real 0 0 1920 1080 100)); RemoveDisplays
    Mark 'fin'
}
Finish
