using System; using System.Drawing; using System.Runtime.InteropServices; using System.Windows.Forms;
// Una ventana que se abre sin quitarle el primer plano a nadie, como un programa en segundo plano.
class Quiet : Form { protected override bool ShowWithoutActivation { get { return true; } } }
static class Program {
    [StructLayout(LayoutKind.Sequential)] struct FLASHWINFO { public uint cbSize; public IntPtr hwnd; public uint dwFlags, uCount, dwTimeout; }
    [DllImport("user32.dll")] static extern bool FlashWindowEx(ref FLASHWINFO info);
    [STAThread] static void Main(string[] args) {
        bool attention = args.Length > 0 && args[0] == "atencion";
        Form form = attention ? new Quiet() : new Form();
        form.Text = attention ? "Ventana CI que pide atencion" : "Ventana de prueba CI";
        form.StartPosition = FormStartPosition.Manual;
        form.Bounds = attention ? new Rectangle(1080, 520, 520, 300) : new Rectangle(300, 200, 700, 420);
        form.BackColor = Color.FromArgb(24, 48, 64);
        if (args.Length > 0 && args[0] == "max") form.WindowState = FormWindowState.Maximized;
        if (attention) {
            // A los tres segundos pide atención ella misma, como hace un programa de mensajería:
            // su botón parpadea hasta que pasa a primer plano.
            var timer = new Timer { Interval = 3000 };
            timer.Tick += (s, e) => {
                timer.Stop();
                var info = new FLASHWINFO(); info.cbSize = (uint)Marshal.SizeOf(typeof(FLASHWINFO));
                info.hwnd = form.Handle; info.dwFlags = 15; info.uCount = 0; info.dwTimeout = 0;
                FlashWindowEx(ref info);
            };
            timer.Start();
        }
        Application.Run(form);
    }
}
