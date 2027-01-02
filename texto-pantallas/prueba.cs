using System; using System.Drawing; using System.Runtime.InteropServices; using System.Windows.Forms;
static class P {
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr c);
    [STAThread] static void Main(string[] a) {
        SetProcessDpiAwarenessContext(new IntPtr(-4));
        Application.Run(new Form { Text = a[0], StartPosition = FormStartPosition.Manual, Location = new Point(300, 300), Size = new Size(700, 450), BackColor = Color.FromArgb(30, 110, 160), AutoScaleMode = AutoScaleMode.None });
    }
}
