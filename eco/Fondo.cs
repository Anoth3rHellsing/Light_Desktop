using System; using System.Diagnostics; using System.IO; using System.Threading; using System.Windows.Forms;
static class P {
    static double x;
    [STAThread] static void Main(string[] a) {
        for (int k = 0; k < Environment.ProcessorCount * 2; k++) { var t = new Thread(() => { while (true) for (int i = 0; i < 20000; i++) x = Math.Sqrt(x + i); }); t.IsBackground = true; t.Start(); }
        var timer = new System.Windows.Forms.Timer { Interval = 200 };
        timer.Tick += (s, e) => { if (File.Exists(a[0])) { File.Delete(a[0]); Process.Start(new ProcessStartInfo(a[1]) { UseShellExecute = false }); } };
        timer.Start();
        Application.Run(new Form { Text = "Fondo", WindowState = FormWindowState.Minimized });
    }
}
