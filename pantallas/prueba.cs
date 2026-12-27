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
