# Lo que suena: el widget «Sonando», la barra y el panel rápido, con Explorer debajo y como shell.
# Lo publica un reproductor de prueba, igual que harían Spotify o un navegador. De paso, el panel
# propio encima de Explorer. El volumen por aplicación necesita una salida de sonido de verdad, y la
# máquina de pruebas no tiene ninguna.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Diagnostics; using System.Runtime.InteropServices;
public static class P {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr h, out IntPtr text);
    public static int[] Rect(IntPtr h) { RECT r; GetWindowRect(h, out r); return new int[] { r.L, r.T, r.R, r.B }; }
    // Hilos de LightDesktop con ese nombre, y el procesador que llevan gastado (ms).
    public static double[] Threads(string name) {
        int found = 0; double spent = 0;
        foreach (Process p in Process.GetProcessesByName("LightDesktop")) foreach (ProcessThread t in p.Threads) {
            IntPtr h = OpenThread(0x0800, false, (uint)t.Id), text = IntPtr.Zero; if (h == IntPtr.Zero) continue;
            if (GetThreadDescription(h, out text) >= 0 && Marshal.PtrToStringUni(text) == name) { found++; spent += t.TotalProcessorTime.TotalMilliseconds; }
            CloseHandle(h);
        }
        return new double[] { found, spent };
    }
}
"@
$fx = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'; $meta = Join-Path $env:WINDIR 'System32\WinMetadata'
$refs = @("/r:$meta\Windows.Foundation.winmd", "/r:$meta\Windows.Media.winmd", "/r:$meta\Windows.Storage.winmd", "/r:$fx\System.Runtime.dll", "/r:$fx\System.Runtime.InteropServices.WindowsRuntime.dll")
# Cuatro canciones: carátula roja, azul, una que no es una imagen y otra que pesa demasiado. Cuenta
# por dónde va cada dos segundos, como hacen casi todos.
$player = BuildApp 'Reproductor' @'
using System; using System.IO; using System.Drawing; using System.Runtime.InteropServices; using System.Runtime.InteropServices.WindowsRuntime; using System.Windows.Forms;
using Windows.Media; using Windows.Storage.Streams;
[ComImport, Guid("ddb0472d-c911-4a1f-86d9-dc3d71a95f5a"), InterfaceType(ComInterfaceType.InterfaceIsIInspectable)]
interface Interop { SystemMediaTransportControls GetForWindow(IntPtr window, [In] ref Guid iid); }
static class Reproductor {
    static string log; static SystemMediaTransportControls smtc; static int track = 0; static TimeSpan at = TimeSpan.FromSeconds(30); static DateTime since = DateTime.UtcNow;
    static void Log(string s) { File.AppendAllText(log, s + " @" + DateTime.Now.ToString("ss.fff") + "\r\n"); }
    static TimeSpan Now() { return smtc.PlaybackStatus == MediaPlaybackStatus.Playing ? at + (DateTime.UtcNow - since) : at; }
    static void Set(TimeSpan to) { at = to; since = DateTime.UtcNow; }
    static byte[] Cover() {
        if (track == 2) return System.Text.Encoding.ASCII.GetBytes("esto no es una imagen, por mucho que lo diga");
        if (track == 3) return new byte[9 * 1024 * 1024];
        using (var b = new Bitmap(300, 300)) using (var g = Graphics.FromImage(b)) using (var m = new MemoryStream()) { g.Clear(track == 0 ? Color.FromArgb(230, 40, 60) : Color.FromArgb(40, 90, 230)); g.FillEllipse(Brushes.White, 100, 100, 100, 100); b.Save(m, System.Drawing.Imaging.ImageFormat.Png); return m.ToArray(); }
    }
    static void Show() {
        var u = smtc.DisplayUpdater; u.ClearAll(); u.Type = MediaPlaybackType.Music; u.MusicProperties.Title = "Cancion secreta " + (track + 1); u.MusicProperties.Artist = "Grupo de prueba";
        var s = new InMemoryRandomAccessStream(); var w = new DataWriter(s); w.WriteBytes(Cover());
        var saved = w.StoreAsync(); while (saved.Status == Windows.Foundation.AsyncStatus.Started) System.Threading.Thread.Sleep(2); w.DetachStream(); s.Seek(0);
        u.Thumbnail = RandomAccessStreamReference.CreateFromStream(s); u.Update(); Time();
    }
    static void Time() { var t = new SystemMediaTransportControlsTimelineProperties(); t.StartTime = t.MinSeekTime = TimeSpan.Zero; t.EndTime = t.MaxSeekTime = TimeSpan.FromSeconds(200); t.Position = Now(); smtc.UpdateTimelineProperties(t); }
    // Lo que Windows cuenta de él a los demás.
    static void Told() { try {
        var op = Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager.RequestAsync(); while (op.Status == Windows.Foundation.AsyncStatus.Started) System.Threading.Thread.Sleep(5);
        foreach (var s in op.GetResults().GetSessions()) { var c = s.GetPlaybackInfo().Controls; var t = s.GetTimelineProperties(); Log("cuenta " + s.GetPlaybackInfo().PlaybackStatus + " " + c.IsPlaybackPositionEnabled + " " + (int)t.EndTime.TotalSeconds + " " + (int)t.MaxSeekTime.TotalSeconds + " " + (int)t.Position.TotalSeconds); }
    } catch (Exception e) { Log("ERROR " + e.Message); } }
    static void Watch() { try {
        var op = Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager.RequestAsync(); while (op.Status == Windows.Foundation.AsyncStatus.Started) System.Threading.Thread.Sleep(5);
        var m = op.GetResults(); var before = "";
        for (;;) { string now; try { var all = m.GetSessions(); if (all.Count == 0) now = "sin sesiones"; else { var i = all[0].GetPlaybackInfo(); var c = i.Controls; now = i.PlaybackStatus + " pausa " + c.IsPauseEnabled + " seguir " + c.IsPlayEnabled + " alternar " + c.IsPlayPauseToggleEnabled + " posicion " + c.IsPlaybackPositionEnabled + " fin " + (int)all[0].GetTimelineProperties().MaxSeekTime.TotalSeconds; } } catch (Exception e) { now = "error " + e.GetType().Name; }
            if (now != before) { Log("vigila " + now); before = now; } System.Threading.Thread.Sleep(3); }
    } catch (Exception e) { Log("ERROR " + e.Message); } }
    [STAThread] static void Main(string[] a) {
        log = a[0]; var f = new Form { Text = "Reproductor de prueba", StartPosition = FormStartPosition.Manual, Left = 100, Top = 760, Width = 420, Height = 200 };
        var clock = new Timer { Interval = 2000 }; clock.Tick += (x, y) => { if (smtc.PlaybackStatus == MediaPlaybackStatus.Playing) Time(); };
        f.Load += (x, y) => { try {
            var factory = (Interop)WindowsRuntimeMarshal.GetActivationFactory(typeof(SystemMediaTransportControls)); var iid = new Guid("99FA3FF4-1742-42A6-902E-087D41F965EC");
            smtc = factory.GetForWindow(f.Handle, ref iid); smtc.IsEnabled = smtc.IsPlayEnabled = smtc.IsPauseEnabled = smtc.IsNextEnabled = smtc.IsPreviousEnabled = true;
            smtc.ButtonPressed += (s, e) => f.BeginInvoke((Action)(() => { Log("boton " + e.Button);
                if (e.Button == SystemMediaTransportControlsButton.Pause) { Set(Now()); smtc.PlaybackStatus = MediaPlaybackStatus.Paused; } else if (e.Button == SystemMediaTransportControlsButton.Play) { Set(at); smtc.PlaybackStatus = MediaPlaybackStatus.Playing; System.Threading.ThreadPool.QueueUserWorkItem(z => { foreach (int wait in new[] { 0, 100, 300 }) { System.Threading.Thread.Sleep(wait); Told(); } }); }
                else { track = (track + (e.Button == SystemMediaTransportControlsButton.Next ? 1 : 3)) % 4; Set(TimeSpan.Zero); Show(); } }));
            smtc.PlaybackPositionChangeRequested += (s, e) => f.BeginInvoke((Action)(() => { Set(e.RequestedPlaybackPosition); Log("mover " + (int)at.TotalSeconds); Time(); }));
            smtc.PlaybackStatus = MediaPlaybackStatus.Playing; Show(); clock.Start(); Log("publicado"); new System.Threading.Thread(Watch) { IsBackground = true }.Start(); 
        } catch (Exception e) { Log("ERROR " + e); } };
        Application.Run(f);
    }
}
'@ $refs
$window = Start-Process (BuildApp 'Ventana' 'using System.Windows.Forms; static class V { [System.STAThread] static void Main() { Application.Run(new Form { Text = "Ventana de prueba", StartPosition = FormStartPosition.Manual, Left = 200, Top = 200, Width = 800, Height = 500 }); } }') -PassThru

$log = Join-Path $Out 'reproductor.log'; $panel = 'LightDesktop Panel'; $clock = @(1873, 22)
function StartPlayer() { Remove-Item $log -ErrorAction SilentlyContinue; $script:song = Start-Process $player -ArgumentList "`"$log`"" -PassThru; $ok = WaitFor { (Test-Path $log) -and (Get-Content $log -Raw) -match 'publicado' } 20; if (-not $ok) { Dato 'reproductor' "$(Get-Content $log -Raw -ErrorAction SilentlyContinue)" } }
function Heard([string]$what) { return @(Get-Content $log -ErrorAction SilentlyContinue | Where-Object { $_ -match $what }).Count }
function Sounding() { (State).shell.media.sounding }
function Pixel([int]$x, [int]$y) { $b = New-Object System.Drawing.Bitmap 1, 1; $g = [System.Drawing.Graphics]::FromImage($b); try { $g.CopyFromScreen($x, $y, 0, 0, $b.Size); return $b.GetPixel(0, 0) } finally { $g.Dispose(); $b.Dispose() } }
# De qué color es la carátula en ese punto; en pausa va más oscura.
function Hue([int]$x, [int]$y) { $c = Pixel $x $y; if ($c.R -gt 90 -and $c.R -gt 2 * $c.B) { 'roja' } elseif ($c.B -gt 90 -and $c.B -gt 2 * $c.R) { 'azul' } else { 'ninguna' } }
function Open() { return [T]::Seen($panel) }
function Front([string]$title) { return (WaitFor { [T]::GetForegroundWindow() -eq [T]::ByTitle($title) } 5) }
function OpenPanel() {
    [void][T]::SetForegroundWindow([T]::ByTitle('Ventana de prueba')); Start-Sleep -Milliseconds 500
    [T]::Move($clock[0] - 4, $clock[1]); [T]::Click($clock[0], $clock[1])
    $shown = WaitFor { Open } 10; $front = Front $panel; Start-Sleep -Milliseconds 700
    return ($shown -and $front -and (Open))
}
function Closed() { $gone = WaitFor { -not (Open) } 6; Start-Sleep -Milliseconds 1200; return ($gone -and -not (Open) -and $null -eq (State).shell.panel.monitor) }
# Pulsa y espera a que el reproductor lo cuente.
function Press([int]$x, [int]$y, [string]$what) { $before = Heard $what; [T]::Move($x + 3, $y + 2); [T]::Click($x, $y); return (WaitFor { (Heard $what) -gt $before } 8) }

# El widget, solo en su columna: la tarjeta empieza en (1574, 110) y la carátula mide 78.
$cover = @(1584, 120); $pause = @(1711, 175); $next = @(1744, 175)
$config = @{ bar = @{ own_panel = $true; show_metrics = $false }; desktop = @{ wallpaper = 'static'; show_icons = $false; widgets = @{ clock = $false; system = $false; storage = $false; health = $false; agents = $false; usage = $false } } }

# --- Con Explorer ---
StartLightDesktop $config
Check 'musica-nada' (-not (Sounding) -and (Hue @cover) -eq 'ninguna') 'sin reproductor no hay nada'
StartPlayer
Check 'musica-se-oye' (WaitFor { Sounding } 15) 'Windows lo cuenta y llega'
Check 'musica-caratula' (WaitFor { (Hue @cover) -eq 'roja' } 15) "$(Hue @cover)"
Start-Sleep -Seconds 2; Shot 'musica-escritorio'
Check 'musica-siguiente' ((Press $next[0] $next[1] 'boton Next') -and (WaitFor { (Hue @cover) -eq 'azul' } 10)) "carátula $(Hue @cover)"
Check 'musica-pausa' ((Press $pause[0] $pause[1] 'boton Pause') -and (WaitFor { -not (Sounding) } 8)) ''
Start-Sleep -Seconds 1; Shot 'musica-en-pausa'
Check 'musica-reanudar' ((Press $pause[0] $pause[1] 'boton Play') -and (WaitFor { Sounding } 8)) ''
# La línea mide 304 y dura 200 s. Cada vez, justo después de pausar y seguir.
$missed = @()
foreach ($to in 150, 40, 120, 60, 170, 90, 30, 140, 50, 110, 80, 160) {
    $frames = (State).ui.desktop_frames; $since = Get-Date
    $ok = Press (1574 + [int]($to * 304 / 200)) 202 'mover'
    $moved = [int]((Get-Content $log | Where-Object { $_ -match '^mover' } | Select-Object -Last 1) -replace '^mover (\d+).*', '$1')
    if (-not $ok -or [math]::Abs($moved - $to) -gt 2) { $missed += "a ${to}: $moved" }
    Dato 'musica-mover' ("a {0}: {1}, llega {2}, {3:N0} ms, {4} dibujos" -f $to, $moved, $ok, ((Get-Date) - $since).TotalMilliseconds, ((State).ui.desktop_frames - $frames))
    [void](Press $pause[0] $pause[1] 'boton Pause'); [void](Press $pause[0] $pause[1] 'boton Play')
}
Check 'musica-mover' ($missed.Count -eq 0) "fallan $($missed.Count) de 12 · $($missed -join '; ')"
Dato 'musica-lo-que-cuenta' (@(Get-Content $log | Where-Object { $_ -match '^(cuenta|ERROR)' }) -join ' // ')
# Muchas veces seguidas, en el escritorio y en la barra: ni una se pierde. `sounding` cambia en cuanto
# la interfaz recibe el clic, así que dice si lo que falta es el clic o la orden.
$lost = @()
for ($i = 0; $i -lt 40; $i++) {
    $at = if ($i % 4 -lt 2) { $pause } else { @(1700, 22) }; $was = Sounding; $what = if ($was) { 'Pause' } else { 'Play' }; $before = Heard "boton $what"
    [T]::Move($at[0] + 3, $at[1] + 2); [T]::Click($at[0], $at[1])
    $felt = WaitFor { (Sounding) -ne $was } 4; $obeyed = WaitFor { (Heard "boton $what") -gt $before } 4
    if (-not ($felt -and $obeyed)) { $lost += "$i $what $(Get-Date -Format ss.fff) en $($at -join ','): clic $felt, orden $obeyed" }
}
if ($lost) { Dato 'musica-registro' (@(Get-Content $log | Where-Object { $_ -notmatch '^cuenta' } | Select-Object -Last 60) -join ' // ') }
Check 'musica-ninguna-perdida' ($lost.Count -eq 0) "fallan $($lost.Count) de 40 · $($lost -join ' · ')"
Dato 'musica-vigila' (@(Get-Content $log | Where-Object { $_ -match '^vigila' } | ForEach-Object { $_ -replace ' @.*' } | Group-Object | ForEach-Object { "$($_.Count)x $($_.Name)" }) -join ' // ')
# De control: los mismos clics en algo que no tiene que ver, el reloj, que abre y cierra el panel.
$others = 0
for ($i = 0; $i -lt 20; $i++) { $was = $null -ne (State).shell.panel.monitor; [T]::Move($clock[0] - 3, $clock[1] + 2); [T]::Click($clock[0], $clock[1]); if (-not (WaitFor { ($null -ne (State).shell.panel.monitor) -ne $was } 4)) { $others++ } }
Dato 'musica-control' "en el reloj se pierden $others de 20"
if ($null -ne (State).shell.panel.monitor) { [T]::Tap(0x1B); Start-Sleep -Seconds 1 }
# En la barra, a la izquierda de los accesos de Windows.
Check 'musica-barra' ((Press 1700 22 'boton Pause') -and (WaitFor { -not (Sounding) } 8) -and (Press 1700 22 'boton Play')) 'pausa y sigue'
[void](Press $next[0] $next[1] 'boton Next'); Start-Sleep -Seconds 2; $bad = Hue @cover; Shot 'musica-sin-caratula'
[void](Press $next[0] $next[1] 'boton Next'); Start-Sleep -Seconds 3; $big = Hue @cover
Check 'musica-caratulas-malas' ($bad -eq 'ninguna' -and $big -eq 'ninguna' -and (Sounding)) "rota: $bad, enorme: $big"
Check 'musica-vuelta' ((Press $next[0] $next[1] 'boton Next') -and (WaitFor { (Hue @cover) -eq 'roja' } 10)) 'la siguiente vuelve a tenerla'

# Lo que cuenta fuera: sí o no, y nada más. Y en disco, nada.
$secret = 'secreta|Grupo de prueba'
$told = Invoke-RestMethod "http://127.0.0.1:$(Port)/api/state" -TimeoutSec 10 | ConvertTo-Json -Depth 20 | Select-String $secret -Quiet
$kept = Get-ChildItem $env:LIGHTDESKTOP_DATA_DIR -Recurse -File | Select-String $secret -List
Check 'musica-privada' (-not $told -and -not $kept) "en /api/state: $([bool]$told), en disco: $(@($kept).Count)"

# Sonando, con avisos de por dónde va cada dos segundos: el escritorio no se repinta por eso.
$before = (State).ui.desktop_frames; $spent = [P]::Threads('ld-media'); Start-Sleep -Seconds 12
$drawn = (State).ui.desktop_frames - $before; $after = [P]::Threads('ld-media')
Check 'musica-quieta' ($drawn -le 4 -and $after[0] -eq 1) "$drawn dibujos del escritorio en 12 s, $($after[0]) hilo"
Dato 'musica-procesador' ("{0:N0} ms en 12 s" -f ($after[1] - $spent[1]))

# --- El panel propio encima de Explorer ---
Check 'panel-explorer-se-abre' (OpenPanel) "$(Get-Process explorer -ErrorAction SilentlyContinue | Measure-Object | ForEach-Object Count) Explorer"
$r = [P]::Rect([T]::ByTitle($panel)); $card = @(($r[0] + 16), ($r[1] + 297))
Check 'panel-lee-la-red' (WaitFor { (State).shell.quick.network -ne 'unknown' } 8) ((State).shell.quick | ConvertTo-Json -Compress)
Check 'panel-caratula' (WaitFor { (Hue ($card[0] + 10) ($card[1] + 10)) -eq 'roja' } 8) "panel $($r -join ',')"
Shot 'musica-panel'
Check 'panel-pausa' ((Press ($card[0] + 131) ($card[1] + 59) 'boton Pause') -and (WaitFor { -not (Sounding) } 8) -and (Open)) 'y sigue abierto'
Check 'panel-reanudar' ((Press ($card[0] + 131) ($card[1] + 59) 'boton Play') -and (WaitFor { Sounding } 8)) ''
[T]::Tap(0x1B); $closed = Closed
Check 'panel-explorer-escape' ($closed -and (Front 'Ventana de prueba')) "$((State).shell.panel.closed)"
$opened = OpenPanel; [T]::Click($clock[0], $clock[1]); $closed = Closed
Check 'panel-explorer-segundo-clic' ($opened -and $closed -and (Front 'Ventana de prueba')) "abierto: $opened, cerrado: $closed · $((State).shell.panel.closed)"
foreach ($place in @(@('ventana', 500, 450), @('escritorio', 1200, 900), @('barra', 900, 22))) {
    $opened = OpenPanel; [T]::Click($place[1], $place[2]); $closed = Closed
    Check "panel-explorer-clic-en-$($place[0])" ($opened -and $closed -and (Front 'Ventana de prueba')) "abierto: $opened, cerrado: $closed · $((State).shell.panel.closed)"
}
# Otra ventana que se pone delante, sin clic: la fila de la red abre la Configuración de Windows.
$opened = OpenPanel; $r = [P]::Rect([T]::ByTitle($panel)); [T]::Click($r[0] + 150, $r[3] - 16 - 24); $closed = Closed
Check 'panel-explorer-red' ($opened -and $closed) "abierto: $opened, cerrado: $closed · $((State).shell.panel.closed)"
Get-Process SystemSettings -ErrorAction SilentlyContinue | Stop-Process -Force

# El reproductor se cierra de golpe: desaparece todo.
Stop-Process -Id $song.Id -Force
Check 'musica-se-va' ((WaitFor { -not (Sounding) } 10) -and (WaitFor { (Hue @cover) -eq 'ninguna' } 10)) "$(Hue @cover)"
Shot 'musica-cerrada'

# --- Como shell, con LowEnd, y el reproductor abierto de antes ---
StartPlayer
$config.performance = @{ low_end = $true }; $config.bar.own_panel = $false
StartLightDesktop $config -Shell
Check 'musica-shell' ((WaitFor { Sounding } 20) -and (WaitFor { (Hue @cover) -eq 'roja' } 15)) "sin Explorer: $($null -eq (Get-Process explorer -ErrorAction SilentlyContinue)), carátula $(Hue @cover)"
Check 'musica-shell-siguiente' ((Press $next[0] $next[1] 'boton Next') -and (WaitFor { (Hue @cover) -eq 'azul' } 10)) "carátula $(Hue @cover)"
$before = (State).ui.desktop_frames; Start-Sleep -Seconds 8; $drawn = (State).ui.desktop_frames - $before
Check 'musica-shell-quieta' ($drawn -le 3) "$drawn dibujos del escritorio en 8 s"
Check 'musica-shell-panel' (OpenPanel) ''
$r = [P]::Rect([T]::ByTitle($panel)); $card = @(($r[0] + 16), ($r[1] + 297)); Start-Sleep -Seconds 1; Shot 'musica-shell'
Check 'musica-shell-pausa' ((Press ($card[0] + 131) ($card[1] + 59) 'boton Pause') -and (WaitFor { -not (Sounding) } 8)) ''
[T]::Tap(0x1B); Check 'musica-shell-escape' (Closed) ''
Stop-Process -Id $song.Id, $window.Id -Force -ErrorAction SilentlyContinue
Check 'musica-shell-se-va' (WaitFor { (Hue @cover) -eq 'ninguna' } 10) "$(Hue @cover)"
Finish
