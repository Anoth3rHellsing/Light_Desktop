using System; using System.Drawing; using System.Diagnostics; using System.Runtime.InteropServices; using System.Windows.Forms;
[ComImport, Guid("ea1afb91-9e28-4b86-90e9-9e9f8a5eefaf"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface ITaskbarList3 {
    [PreserveSig] int HrInit(); [PreserveSig] int AddTab(IntPtr h); [PreserveSig] int DeleteTab(IntPtr h); [PreserveSig] int ActivateTab(IntPtr h); [PreserveSig] int SetActiveAlt(IntPtr h);
    [PreserveSig] int MarkFullscreenWindow(IntPtr h, bool full);
    [PreserveSig] int SetProgressValue(IntPtr h, ulong done, ulong total); [PreserveSig] int SetProgressState(IntPtr h, int state);
    [PreserveSig] int RegisterTab(IntPtr t, IntPtr h); [PreserveSig] int UnregisterTab(IntPtr t); [PreserveSig] int SetTabOrder(IntPtr t, IntPtr b); [PreserveSig] int SetTabActive(IntPtr t, IntPtr h, uint r);
    [PreserveSig] int ThumbBarAddButtons(IntPtr h, uint n, IntPtr b); [PreserveSig] int ThumbBarUpdateButtons(IntPtr h, uint n, IntPtr b); [PreserveSig] int ThumbBarSetImageList(IntPtr h, IntPtr l);
    [PreserveSig] int SetOverlayIcon(IntPtr h, IntPtr icon, [MarshalAs(UnmanagedType.LPWStr)] string text);
}
class App : Form {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int RegisterWindowMessageW(string n);
    [DllImport("user32.dll")] static extern bool DestroyIcon(IntPtr h);
    static int created = RegisterWindowMessageW("TaskbarButtonCreated");
    int buttons; bool auto; ITaskbarList3 bar;
    static ITaskbarList3 Make() { var b = (ITaskbarList3)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("56FDF344-FD6D-11d0-958A-006097C9A090"))); b.HrInit(); return b; }
    int Overlay(Color color, string text) {
        // El icono se destruye en cuanto vuelve la llamada, como permite Windows.
        using (var bmp = new Bitmap(32, 32)) { using (var g = Graphics.FromImage(bmp)) { g.Clear(Color.Transparent); g.FillEllipse(new SolidBrush(color), 1, 1, 29, 29); }
            IntPtr icon = bmp.GetHicon(); int r = bar.SetOverlayIcon(Handle, icon, text); DestroyIcon(icon); return r; }
    }
    protected override void WndProc(ref Message m) {
        if (m.Msg == created) { buttons++; if (auto) { bar.SetProgressState(Handle, 2); bar.SetProgressValue(Handle, 77, 100); } }
        if (m.Msg == 0x8001) { int a = (int)m.LParam; int r = -1; try { switch ((int)m.WParam) {
            case 0: r = buttons; break;
            case 1: r = bar.SetProgressValue(Handle, (ulong)a, 100); break;
            case 2: r = bar.SetProgressState(Handle, a); break;
            case 3: r = Overlay(a == 1 ? Color.Lime : Color.Red, "Mensajes sin leer"); break;
            case 4: r = bar.SetOverlayIcon(Handle, IntPtr.Zero, null); break;
            case 5: var w = Stopwatch.StartNew(); for (int i = 1; i <= a; i++) bar.SetProgressValue(Handle, (ulong)i, (ulong)a * 2); r = (int)w.ElapsedMilliseconds; break;
            case 6: for (int i = 0; i < a; i++) r = Overlay(Color.Red, "Mensaje " + i); break;
            case 7: bar = Make(); r = 0; break;
            case 8: r = bar.SetProgressValue(Handle, 3000000000UL, 4000000000UL); break;
        } } catch (Exception e) { r = Marshal.GetHRForException(e); } m.Result = (IntPtr)r; return; }
        base.WndProc(ref m);
    }
    [STAThread] static void Main(string[] a) { Application.EnableVisualStyles(); var f = new App { Text = a[0], auto = a.Length > 3, Left = int.Parse(a[1]), Top = int.Parse(a[2]), Width = 420, Height = 200, StartPosition = FormStartPosition.Manual }; f.bar = Make();
        f.Controls.Add(new Label { Text = a[0] + " (" + IntPtr.Size * 8 + " bits)", Dock = DockStyle.Fill }); Application.Run(f); }
}
