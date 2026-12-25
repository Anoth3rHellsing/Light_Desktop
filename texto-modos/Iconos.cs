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
