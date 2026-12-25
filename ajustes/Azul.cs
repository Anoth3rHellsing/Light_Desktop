using System; using System.Drawing; using System.IO; using System.Runtime.InteropServices; using System.Windows.Forms;
static class P {
    delegate IntPtr Proc(IntPtr h, uint m, IntPtr w, IntPtr l);
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Class { public uint style; public Proc proc; public int a, b; public IntPtr inst, icon, cursor, back; public string menu, name; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Data { public int size; public IntPtr window; public uint id, flags, message; public IntPtr icon; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string tip; public uint state, mask; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string info; public uint version; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string title; public uint more; public Guid guid; public IntPtr balloon; }
    [StructLayout(LayoutKind.Sequential)] struct Id { public int size; public IntPtr window; public uint id; public Guid guid; }
    [StructLayout(LayoutKind.Sequential)] struct R { public int L, T, Ri, B; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern ushort RegisterClassW(ref Class c);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateWindowExW(uint x, string c, string t, uint s, int a, int b, int w, int h, IntPtr p, IntPtr m, IntPtr i, IntPtr z);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr DefWindowProcW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern bool Shell_NotifyIconW(uint m, ref Data d);
    [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref Id id, out R r);
    static Proc keep;
    [STAThread] static void Main(string[] a) {
        string dir = AppDomain.CurrentDomain.BaseDirectory; const string name = "BluetoothNotificationAreaIconWindowClass";
        keep = (h, m, w, l) => { if (m == 0x8001 && (int)l != 0x200) File.AppendAllText(Path.Combine(dir, "azul-clics.txt"), l + "\r\n"); return DefWindowProcW(h, m, w, l); };
        var c = new Class { proc = keep, name = name }; RegisterClassW(ref c);
        IntPtr window = CreateWindowExW(0, name, "", 0, 0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
        var d = new Data { window = window, id = 1, flags = 7, message = 0x8001, icon = SystemIcons.Information.Handle, tip = "Bluetooth de prueba" }; d.size = Marshal.SizeOf(d); Shell_NotifyIconW(0, ref d);
        var t = new Timer { Interval = 500 }; t.Tick += (s, e) => { var i = new Id { window = window, id = 1 }; i.size = Marshal.SizeOf(i); R r; if (Shell_NotifyIconGetRect(ref i, out r) == 0) File.WriteAllText(Path.Combine(dir, "azul-sitio.txt"), r.L + " " + r.T + " " + r.Ri + " " + r.B); }; t.Start();
        Application.Run();
    }
}
