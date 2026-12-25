using System; using System.Drawing; using System.IO; using System.Runtime.InteropServices; using System.Threading; using System.Windows.Forms; using System.Windows.Shell;
static class P {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)] static extern void SetCurrentProcessExplicitAppUserModelID(string id);
    [DllImport("shell32.dll", PreserveSig = false)] static extern void SHGetPropertyStoreForWindow(IntPtr h, ref Guid iid, out IStore store);
    [ComImport, Guid("00021401-0000-0000-C000-000000000046")] class Link { }
    [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IShellLink {
        void GetPath(IntPtr a, int b, IntPtr c, int d); void GetIDList(out IntPtr a); void SetIDList(IntPtr a); void GetDescription(IntPtr a, int b); void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string a);
        void GetWorkingDirectory(IntPtr a, int b); void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string a); void GetArguments(IntPtr a, int b); void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string a);
        void GetHotkey(out short a); void SetHotkey(short a); void GetShowCmd(out int a); void SetShowCmd(int a); void GetIconLocation(IntPtr a, int b, out int c); void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string a, int b);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string a, int b); void Resolve(IntPtr a, int b); void SetPath([MarshalAs(UnmanagedType.LPWStr)] string a); }
    [StructLayout(LayoutKind.Sequential)] struct Key { public Guid id; public int pid; }
    [StructLayout(LayoutKind.Sequential)] struct Value { public short vt; short a, b, c; public IntPtr p; IntPtr q; }
    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IStore { void GetCount(out int n); void GetAt(int i, out Key k); void GetValue(ref Key k, out Value v); void SetValue(ref Key k, ref Value v); void Commit(); }
    static void SetId(IStore store, string id) { var k = new Key { id = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = 5 }; var v = new Value { vt = 31, p = Marshal.StringToCoTaskMemUni(id) }; store.SetValue(ref k, ref v); store.Commit(); }
    static string dir = AppDomain.CurrentDomain.BaseDirectory;
    [STAThread] static void Main(string[] a) {
        string exe = System.Reflection.Assembly.GetExecutingAssembly().Location;
        if (a.Length > 0 && a[0] == "--tarea") { File.WriteAllText(Path.Combine(dir, "tarea.txt"), a[1]); return; }
        if (a.Length > 0 && a[0] == "--acceso") { var link = (IShellLink)new Link(); link.SetPath(exe); SetId((IStore)link, a[2]); ((System.Runtime.InteropServices.ComTypes.IPersistFile)link).Save(a[1], true); return; }
        if (a.Length > 0 && a[0] == "--crear") {
            SetCurrentProcessExplicitAppUserModelID(a[1]);
            var app = new System.Windows.Application(); var jump = new JumpList();
            jump.JumpItems.Add(new JumpTask { Title = "Prueba: uno", ApplicationPath = exe, Arguments = "--tarea uno" });
            jump.JumpItems.Add(new JumpTask { Title = "Prueba: dos", ApplicationPath = exe, Arguments = "--tarea dos" });
            jump.JumpItems.Add(new JumpTask { Title = "Proyecto de prueba", CustomCategory = "Proyectos", ApplicationPath = exe, Arguments = "--tarea proyecto" });
            JumpList.SetJumpList(app, jump); jump.Apply(); Thread.Sleep(800); return;
        }
        int n = System.Diagnostics.Process.GetProcessesByName(Path.GetFileNameWithoutExtension(exe)).Length;
        string title = Path.GetFileNameWithoutExtension(exe) + " " + System.Diagnostics.Process.GetCurrentProcess().Id;
        Form f = new Form { Text = title, StartPosition = FormStartPosition.Manual, Location = new Point(500 + n * 40, 260 + n * 30), Size = new Size(640, 420), BackColor = Color.FromArgb(40, 90, 60 + n * 30 % 190) };
        string stubborn = Path.Combine(dir, "terca.txt");
        f.FormClosing += (s, e) => { File.WriteAllText(Path.Combine(dir, "cierre-" + System.Diagnostics.Process.GetCurrentProcess().Id + ".txt"), ""); if (File.Exists(stubborn)) e.Cancel = true; };
        if (a.Length > 1 && a[0] == "--ventana-id") { var iid = new Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"); IStore store; SHGetPropertyStoreForWindow(f.Handle, ref iid, out store); SetId(store, a[1]);
            var k = new Key { id = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = 5 }; Value v; store.GetValue(ref k, out v); File.WriteAllText(Path.Combine(dir, "identidad.txt"), v.vt + " " + Marshal.PtrToStringUni(v.p)); }
        Application.Run(f);
    }
}
