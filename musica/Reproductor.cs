using System; using System.IO; using System.Drawing; using System.Runtime.InteropServices; using System.Runtime.InteropServices.WindowsRuntime; using System.Windows.Forms;
using Windows.Media; using Windows.Storage.Streams;
[ComImport, Guid("ddb0472d-c911-4a1f-86d9-dc3d71a95f5a"), InterfaceType(ComInterfaceType.InterfaceIsIInspectable)]
interface Interop { SystemMediaTransportControls GetForWindow(IntPtr window, [In] ref Guid iid); }
static class Reproductor {
    static string log; static SystemMediaTransportControls smtc; static int track = 0; static TimeSpan at = TimeSpan.FromSeconds(30); static DateTime since = DateTime.UtcNow;
    static void Log(string s) { File.AppendAllText(log, s + "\r\n"); }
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
    [STAThread] static void Main(string[] a) {
        log = a[0]; var f = new Form { Text = "Reproductor de prueba", StartPosition = FormStartPosition.Manual, Left = 100, Top = 760, Width = 420, Height = 200 };
        var clock = new Timer { Interval = 2000 }; clock.Tick += (x, y) => { if (smtc.PlaybackStatus == MediaPlaybackStatus.Playing) Time(); };
        f.Load += (x, y) => { try {
            var factory = (Interop)WindowsRuntimeMarshal.GetActivationFactory(typeof(SystemMediaTransportControls)); var iid = new Guid("99FA3FF4-1742-42A6-902E-087D41F965EC");
            smtc = factory.GetForWindow(f.Handle, ref iid); smtc.IsEnabled = smtc.IsPlayEnabled = smtc.IsPauseEnabled = smtc.IsNextEnabled = smtc.IsPreviousEnabled = true;
            smtc.ButtonPressed += (s, e) => f.BeginInvoke((Action)(() => { Log("boton " + e.Button);
                if (e.Button == SystemMediaTransportControlsButton.Pause) { Set(Now()); smtc.PlaybackStatus = MediaPlaybackStatus.Paused; } else if (e.Button == SystemMediaTransportControlsButton.Play) { Set(at); smtc.PlaybackStatus = MediaPlaybackStatus.Playing; }
                else { track = (track + (e.Button == SystemMediaTransportControlsButton.Next ? 1 : 3)) % 4; Set(TimeSpan.Zero); Show(); } }));
            smtc.PlaybackPositionChangeRequested += (s, e) => f.BeginInvoke((Action)(() => { Set(e.RequestedPlaybackPosition); Log("mover " + (int)at.TotalSeconds); Time(); }));
            smtc.PlaybackStatus = MediaPlaybackStatus.Playing; Show(); clock.Start(); Log("publicado"); 
        } catch (Exception e) { Log("ERROR " + e); } };
        Application.Run(f);
    }
}
