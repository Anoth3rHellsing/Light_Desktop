using System; using System.Drawing; using System.IO; using System.Runtime.InteropServices; using System.Windows.Forms;
class Dock : Form {
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] struct ABD { public int cb; public IntPtr hWnd; public int msg; public int edge; public RECT rc; public IntPtr lParam; }
    [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(int m, ref ABD d);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int RegisterWindowMessageW(string s);
    static string log; int edge, thick; int buttonCreated = RegisterWindowMessageW("TaskbarButtonCreated");
    static void Say(string s) { File.AppendAllText(log, s + "\r\n"); }
    ABD Data() { ABD d = new ABD(); d.cb = Marshal.SizeOf(typeof(ABD)); d.hWnd = Handle; d.msg = 0x8010; d.edge = edge; return d; }
    static string Show(RECT r) { return r.L + "," + r.T + "," + r.R + "," + r.B; }
    void Place() {
        ABD d = Data(); Rectangle s = Screen.PrimaryScreen.Bounds;
        d.rc.L = s.Left; d.rc.T = s.Top; d.rc.R = s.Right; d.rc.B = s.Bottom; Fix(ref d.rc);
        SHAppBarMessage(2, ref d); Say("pregunta " + Show(d.rc));
        Fix(ref d.rc); SHAppBarMessage(3, ref d); Say("sitio " + Show(d.rc));
        Bounds = Rectangle.FromLTRB(d.rc.L, d.rc.T, d.rc.R, d.rc.B);
    }
    void Fix(ref RECT r) { if (edge == 0) r.R = r.L + thick; else if (edge == 1) r.B = r.T + thick; else if (edge == 2) r.L = r.R - thick; else r.T = r.B - thick; }
    protected override void WndProc(ref Message m) {
        if (m.Msg == 0x8010) { Say("aviso " + m.WParam + " " + m.LParam); if ((int)m.WParam == 1) Place(); }
        if (m.Msg == buttonCreated) Say("TaskbarButtonCreated");
        base.WndProc(ref m);
    }
    Dock(int edge, int thick) {
        this.edge = edge; this.thick = thick; Text = "Acoplada " + edge; StartPosition = FormStartPosition.Manual; BackColor = Color.SteelBlue;
        if (edge < 4) { FormBorderStyle = FormBorderStyle.None; ShowInTaskbar = false; TopMost = true; }
        Shown += delegate {
            if (edge > 3) { ABD t = Data(); long ok = (long)SHAppBarMessage(5, ref t); Say("barra " + ok + " " + t.edge + " " + Show(t.rc)); t = Data(); Say("estado " + SHAppBarMessage(4, ref t)); return; }
            ABD d = Data(); Say("alta " + SHAppBarMessage(0, ref d) + " bits " + IntPtr.Size * 8); Place();
        };
        FormClosed += delegate { if (edge < 4) { ABD d = Data(); SHAppBarMessage(1, ref d); Say("baja"); } };
    }
    [STAThread] static void Main(string[] a) { log = a[0]; Application.Run(new Dock(int.Parse(a[1]), int.Parse(a[2]))); }
}
