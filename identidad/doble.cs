using System; using System.Drawing; using System.IO; using System.Runtime.InteropServices; using System.Threading; using System.Windows.Forms;
[ComImport, Guid("ea1afb91-9e28-4b86-90e9-9e9f8a5eefaf"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface ITaskbarList3 {
    [PreserveSig] int HrInit(); [PreserveSig] int AddTab(IntPtr h); [PreserveSig] int DeleteTab(IntPtr h); [PreserveSig] int ActivateTab(IntPtr h); [PreserveSig] int SetActiveAlt(IntPtr h);
    [PreserveSig] int MarkFullscreenWindow(IntPtr h, bool full);
    [PreserveSig] int SetProgressValue(IntPtr h, ulong done, ulong total); [PreserveSig] int SetProgressState(IntPtr h, int state);
    [PreserveSig] int RegisterTab(IntPtr t, IntPtr h); [PreserveSig] int UnregisterTab(IntPtr t); [PreserveSig] int SetTabOrder(IntPtr t, IntPtr b); [PreserveSig] int SetTabActive(IntPtr t, IntPtr h, uint r);
    [PreserveSig] int ThumbBarAddButtons(IntPtr h, uint n, IntPtr b); [PreserveSig] int ThumbBarUpdateButtons(IntPtr h, uint n, IntPtr b); [PreserveSig] int ThumbBarSetImageList(IntPtr h, IntPtr l);
    [PreserveSig] int SetOverlayIcon(IntPtr h, IntPtr icon, [MarshalAs(UnmanagedType.LPWStr)] string text);
}
class P : Form {
    [DllImport("shell32.dll", PreserveSig = false)] static extern void SHGetPropertyStoreForWindow(IntPtr h, ref Guid iid, out IStore store);
    [StructLayout(LayoutKind.Sequential)] struct Key { public Guid id; public int pid; }
    [StructLayout(LayoutKind.Sequential)] struct Value { public short vt; short a, b, c; public IntPtr p; IntPtr q; }
    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IStore { void GetCount(out int n); void GetAt(int i, out Key k); void GetValue(ref Key k, out Value v); void SetValue(ref Key k, ref Value v); void Commit(); }
    static void Set(IStore store, int pid, string text) { var k = new Key { id = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = pid }; var v = new Value { vt = 31, p = Marshal.StringToCoTaskMemUni(text) }; store.SetValue(ref k, ref v); }
    static string Option(string[] a, string name) { int at = Array.IndexOf(a, name); return at < 0 ? null : a[at + 1]; }
    static int count;
    ITaskbarList3 bar;
    protected override void WndProc(ref Message m) {
        if (m.Msg == 0x8001) { int arg = (int)m.LParam; int r = -1;
            if (bar == null) { bar = (ITaskbarList3)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("56FDF344-FD6D-11d0-958A-006097C9A090"))); bar.HrInit(); }
            if ((int)m.WParam == 1) r = bar.SetProgressValue(Handle, (ulong)arg, 100);
            if ((int)m.WParam == 2) using (var bmp = new Bitmap(32, 32)) { using (var g = Graphics.FromImage(bmp)) g.FillEllipse(Brushes.Red, 1, 1, 29, 29); r = bar.SetOverlayIcon(Handle, bmp.GetHicon(), "aviso"); }
            m.Result = (IntPtr)r; return; }
        // Colgada de verdad: deja de atender durante ese rato.
        if (m.Msg == 0x8002) { Thread.Sleep((int)m.LParam); return; }
        base.WndProc(ref m);
    }
    [STAThread] static void Main(string[] a) {
        if (a[0] == "--abierta") { File.WriteAllText(a[1], "sí"); return; }
        var color = Color.FromArgb(a[1].EndsWith("A") ? 200 : 40, a[1].EndsWith("B") ? 150 : 90, a[1].EndsWith("A") ? 50 : 170);
        var f = new P { Text = a[0], StartPosition = FormStartPosition.Manual, Location = new Point(300 + new Random().Next(400), 200 + new Random().Next(200)), Size = new Size(640, 420), BackColor = color };
        using (var bmp = new Bitmap(32, 32)) { using (var g = Graphics.FromImage(bmp)) g.Clear(color); f.Icon = Icon.FromHandle(bmp.GetHicon()); }
        Action declare = () => { var iid = new Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"); IStore store; SHGetPropertyStoreForWindow(f.Handle, ref iid, out store);
            if (Option(a, "--orden") != null) Set(store, 2, Option(a, "--orden")); if (Option(a, "--icono") != null) Set(store, 3, Option(a, "--icono")); if (Option(a, "--nombre") != null) Set(store, 4, Option(a, "--nombre"));
            Set(store, 5, a[1]); store.Commit(); };
        string late = Option(a, "--tarde");
        if (a[1] != "-" && late == null) declare();
        if (late != null) { var t = new System.Windows.Forms.Timer { Interval = int.Parse(late) }; t.Tick += delegate { t.Stop(); declare(); }; t.Start(); }
        Application.Run(f);
    }
}
