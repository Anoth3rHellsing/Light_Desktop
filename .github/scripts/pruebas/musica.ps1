# SONDEO provisional: ¿se puede leer lo que suena desde un .exe sin empaquetar, con Explorer y sin él?
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
$fx = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'; $meta = Join-Path $env:WINDIR 'System32\WinMetadata'
$refs = @("/r:$meta\Windows.Foundation.winmd", "/r:$meta\Windows.Media.winmd", "/r:$meta\Windows.Storage.winmd", "/r:$fx\System.Runtime.dll", "/r:$fx\System.Runtime.InteropServices.WindowsRuntime.dll", "/r:$fx\System.Threading.Tasks.dll")
$player = @'
using System; using System.IO; using System.Drawing; using System.Runtime.InteropServices; using System.Runtime.InteropServices.WindowsRuntime; using System.Windows.Forms;
using Windows.Media; using Windows.Storage.Streams;
[ComImport, Guid("ddb0472d-c911-4a1f-86d9-dc3d71a95f5a"), InterfaceType(ComInterfaceType.InterfaceIsIInspectable)]
interface Interop { SystemMediaTransportControls GetForWindow(IntPtr window, [In] ref Guid iid); }
static class Reproductor {
    static string log; static SystemMediaTransportControls smtc; static int track = 0; static TimeSpan at = TimeSpan.FromSeconds(30);
    static void Log(string s) { File.AppendAllText(log, s + "\r\n"); }
    static byte[] Cover(Color c) { using (var b = new Bitmap(300, 300)) using (var g = Graphics.FromImage(b)) using (var m = new MemoryStream()) { g.Clear(c); g.FillEllipse(Brushes.White, 100, 100, 100, 100); b.Save(m, System.Drawing.Imaging.ImageFormat.Png); return m.ToArray(); } }
    static void Show() {
        var u = smtc.DisplayUpdater; u.ClearAll(); u.Type = MediaPlaybackType.Music; u.MusicProperties.Title = "Cancion secreta " + track; u.MusicProperties.Artist = "Grupo de prueba";
        var s = new InMemoryRandomAccessStream(); var w = new DataWriter(s); w.WriteBytes(Cover(track % 2 == 0 ? Color.FromArgb(230, 40, 60) : Color.FromArgb(40, 90, 230)));
        var saved = w.StoreAsync(); while (saved.Status == Windows.Foundation.AsyncStatus.Started) System.Threading.Thread.Sleep(2); w.DetachStream(); s.Seek(0);
        u.Thumbnail = RandomAccessStreamReference.CreateFromStream(s); u.Update(); Time();
    }
    static void Time() { var t = new SystemMediaTransportControlsTimelineProperties(); t.StartTime = t.MinSeekTime = TimeSpan.Zero; t.EndTime = t.MaxSeekTime = TimeSpan.FromSeconds(200); t.Position = at; smtc.UpdateTimelineProperties(t); }
    [STAThread] static void Main(string[] a) {
        log = a[0]; var f = new Form { Text = "Reproductor de prueba", StartPosition = FormStartPosition.Manual, Left = 100, Top = 700, Width = 420, Height = 200 };
        f.Load += (x, y) => { try {
            var factory = (Interop)WindowsRuntimeMarshal.GetActivationFactory(typeof(SystemMediaTransportControls)); var iid = new Guid("99FA3FF4-1742-42A6-902E-087D41F965EC");
            smtc = factory.GetForWindow(f.Handle, ref iid); smtc.IsEnabled = smtc.IsPlayEnabled = smtc.IsPauseEnabled = smtc.IsNextEnabled = smtc.IsPreviousEnabled = true;
            smtc.ButtonPressed += (s, e) => f.BeginInvoke((Action)(() => { Log("boton " + e.Button);
                if (e.Button == SystemMediaTransportControlsButton.Pause) smtc.PlaybackStatus = MediaPlaybackStatus.Paused; else if (e.Button == SystemMediaTransportControlsButton.Play) smtc.PlaybackStatus = MediaPlaybackStatus.Playing;
                else { track += e.Button == SystemMediaTransportControlsButton.Next ? 1 : -1; at = TimeSpan.Zero; Show(); } }));
            smtc.PlaybackPositionChangeRequested += (s, e) => f.BeginInvoke((Action)(() => { at = e.RequestedPlaybackPosition; Log("mover " + (int)at.TotalSeconds); Time(); }));
            smtc.PlaybackStatus = MediaPlaybackStatus.Playing; Show(); Log("publicado");
        } catch (Exception e) { Log("ERROR " + e); } };
        Application.Run(f);
    }
}
'@
$reader = @'
using System; using System.IO; using Windows.Media.Control; using System.Threading;
static class Lector {
static bool Wait<T>(Windows.Foundation.IAsyncOperation<T> op) { for (int i = 0; i < 500 && op.Status == Windows.Foundation.AsyncStatus.Started; i++) Thread.Sleep(10); return op.Status == Windows.Foundation.AsyncStatus.Completed; }
static void Main(string[] a) { try {
    var clock = System.Diagnostics.Stopwatch.StartNew(); Action<string> log = s => File.AppendAllText(a[0], clock.ElapsedMilliseconds + " " + s + "\r\n");
    var op = GlobalSystemMediaTransportControlsSessionManager.RequestAsync();
    if (!Wait(op)) { log("RequestAsync no contesta"); return; } var m = op.GetResults(); log("gestor");
    m.SessionsChanged += (s, e) => log("aviso sesiones"); m.CurrentSessionChanged += (s, e) => log("aviso actual");
    foreach (var s in m.GetSessions()) { log("sesion " + s.SourceAppUserModelId + " " + s.GetPlaybackInfo().PlaybackStatus + " " + s.GetTimelineProperties().Position + "/" + s.GetTimelineProperties().EndTime);
        var p = s.TryGetMediaPropertiesAsync(); log(Wait(p) ? "titulo " + p.GetResults().Title + " caratula " + (p.GetResults().Thumbnail != null) : "sin propiedades");
        s.MediaPropertiesChanged += (x, e) => log("aviso titulo"); s.PlaybackInfoChanged += (x, e) => log("aviso estado"); s.TimelinePropertiesChanged += (x, e) => log("aviso posicion");
        foreach (var name in new[] { "siguiente", "pausa", "mover" }) { var o = name == "siguiente" ? s.TrySkipNextAsync() : name == "pausa" ? s.TryPauseAsync() : s.TryChangePlaybackPositionAsync(TimeSpan.FromSeconds(120).Ticks); log(name + " " + (Wait(o) ? o.GetResults().ToString() : "no contesta")); Thread.Sleep(700); } }
    Thread.Sleep(3000); log("fin"); } catch (Exception e) { File.AppendAllText(a[0], "ERROR " + e + "\r\n"); } } }
'@
$playerExe = BuildApp 'Reproductor' $player $refs; $readerExe = BuildApp 'Lector' $reader $refs
Get-ChildItem $Out | ForEach-Object { Dato 'fichero' "$($_.Name) $($_.Length)" }
Get-Service | Where-Object Name -match 'NPSM|Audio' | ForEach-Object { Dato 'servicio' "$($_.Name) $($_.Status) $($_.StartType)" }
Start-Service Audiosrv -ErrorAction SilentlyContinue
Dato 'salidas de sonido' (@(Get-PnpDevice -Class AudioEndpoint -ErrorAction SilentlyContinue | ForEach-Object { $_.FriendlyName }) -join ' | ')
foreach ($mode in 'con Explorer', 'sin Explorer') {
    if ($mode -ne 'con Explorer') { & taskkill.exe /f /im explorer.exe 2>&1 | Out-Null; Start-Sleep -Seconds 3 }
    $pl = Join-Path $Out 'rep.log'; $rl = Join-Path $Out 'lec.log'; Remove-Item $pl, $rl -ErrorAction SilentlyContinue
    $p = Start-Process $playerExe -ArgumentList "`"$pl`"" -PassThru; Start-Sleep -Seconds 4
    $r = Start-Process $readerExe -ArgumentList "`"$rl`"" -PassThru; [void]$r.WaitForExit(30000)
    Dato "$mode · reproductor" ((Get-Content $pl -ErrorAction SilentlyContinue) -join ' // '); Dato "$mode · lector" ((Get-Content $rl -ErrorAction SilentlyContinue) -join ' // ')
    Get-Service | Where-Object Name -match 'NPSM' | ForEach-Object { Dato 'servicio' "$($_.Name) $($_.Status)" }
    Stop-Process -Id $p.Id, $r.Id -Force -ErrorAction SilentlyContinue
}
Finish
