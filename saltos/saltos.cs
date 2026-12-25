using System; using System.Collections.Generic; using System.IO; using System.Runtime.InteropServices; using System.Threading; using System.Windows; using System.Windows.Shell;
static class P {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)] static extern void SetCurrentProcessExplicitAppUserModelID(string id);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern void SHAddToRecentDocs(uint kind, string path);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)] static extern void SHCreateItemFromParsingName(string path, IntPtr bind, ref Guid iid, [MarshalAs(UnmanagedType.IUnknown)] out object item);
    [ComImport, Guid("00021401-0000-0000-C000-000000000046")] class Link { }
    [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IShellLink {
        void GetPath(IntPtr a, int b, IntPtr c, int d); void GetIDList(out IntPtr a); void SetIDList(IntPtr a); void GetDescription(IntPtr a, int b); void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string a);
        void GetWorkingDirectory(IntPtr a, int b); void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string a); void GetArguments(IntPtr a, int b); void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string a);
        void GetHotkey(out short a); void SetHotkey(short a); void GetShowCmd(out int a); void SetShowCmd(int a); void GetIconLocation(IntPtr a, int b, out int c); void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string a, int b);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string a, int b); void Resolve(IntPtr a, int b); void SetPath([MarshalAs(UnmanagedType.LPWStr)] string a); }
    [StructLayout(LayoutKind.Sequential)] struct Key { public Guid id; public int pid; }
    [StructLayout(LayoutKind.Sequential)] struct Value { public short vt; short a, b, c; public IntPtr p; IntPtr q; }
    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IStore { void GetCount(out int n); void GetAt(int i, out Key k); void GetValue(ref Key k, out Value v); void SetValue(ref Key k, ref Value v); void Commit(); }
    // Sin documentar: solo la usa esta prueba, para anclar algo como lo haría una persona.
    [ComImport, Guid("f0ae1542-f497-484b-a175-a20db09144ba")] class Destinations { }
    [ComImport, Guid("e9c5ef8d-fd41-4f72-ba87-eb03bad5817c"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IDestinations {
        void Initialize([MarshalAs(UnmanagedType.LPWStr)] string id, IntPtr a, IntPtr b); void HasList(out int has); void GetList(int kind, int max, int flags, ref Guid iid, out IntPtr list);
        void AddUsagePoint([MarshalAs(UnmanagedType.IUnknown)] object item); void PinItem([MarshalAs(UnmanagedType.IUnknown)] object item, int index); }

    static void Note(string name, string text) { File.WriteAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, name), text); }
    [STAThread] static void Main(string[] a) {
        string exe = System.Reflection.Assembly.GetExecutingAssembly().Location;
        if (a.Length == 0) { Note("arrancado.txt", ""); return; }
        if (a[0] == "--tarea") { Note("tarea.txt", string.Join("|", a) + "|" + Environment.CurrentDirectory); return; }
        if (a[0] == "--acceso") { // ruta del .lnk, identificador
            var link = (IShellLink)new Link(); link.SetPath(exe);
            if (a.Length > 2) { var store = (IStore)link; var k = new Key { id = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = 5 }; var v = new Value { vt = 31, p = Marshal.StringToCoTaskMemUni(a[2]) }; store.SetValue(ref k, ref v); store.Commit(); }
            ((System.Runtime.InteropServices.ComTypes.IPersistFile)link).Save(a[1], true); return;
        }
        if (a[0] == "--anclar") { // identificador, archivo
            try {
                object item; var iid = new Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"); SHCreateItemFromParsingName(a[2], IntPtr.Zero, ref iid, out item);
                var list = (IDestinations)new Destinations(); list.Initialize(a[1], IntPtr.Zero, IntPtr.Zero); list.PinItem(item, -1); Note("anclar.txt", "ok");
            } catch (Exception e) { Note("anclar.txt", e.GetType().Name + " " + e.Message); }
            return;
        }
        if (a[0] == "--crear") { // identificador, carpeta, archivos…
            SetCurrentProcessExplicitAppUserModelID(a[1]);
            var app = new Application(); var jump = new JumpList(); jump.ShowRecentCategory = true;
            jump.JumpItems.Add(new JumpTask { Title = "Prueba: nota nueva", Description = "Descripción de la nota", ApplicationPath = exe, Arguments = "--tarea \"ñu y café\"", WorkingDirectory = a[2] });
            jump.JumpItems.Add(new JumpTask());
            jump.JumpItems.Add(new JumpTask { Title = "Prueba: otra tarea", ApplicationPath = exe, Arguments = "--tarea dos", WorkingDirectory = a[2] });
            jump.JumpItems.Add(new JumpTask { Title = "Proyecto de prueba", CustomCategory = "Proyectos", ApplicationPath = exe, Arguments = "--tarea proyecto", WorkingDirectory = a[2] });
            for (int i = 3; i < a.Length; i++) { SHAddToRecentDocs(3, a[i]); Thread.Sleep(300); }
            JumpList.SetJumpList(app, jump); jump.Apply(); Thread.Sleep(800); Note("creado.txt", ""); return;
        }
        Note("abierto.txt", a[0]);
    }
}
