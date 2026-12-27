using System; using System.Diagnostics; using System.IO; using System.Threading; using System.Windows.Forms; using System.Drawing;
static class P {
    static double x;
    [STAThread] static void Main(string[] a) {
        var t = new Thread(() => { var c = Stopwatch.StartNew(); long n = 0, next = 100; while (true) {
            for (int i = 0; i < 20000; i++) x = Math.Sqrt(x + i);
            n++; if (c.ElapsedMilliseconds >= next) { try { File.WriteAllText(a[0], n + " " + c.ElapsedMilliseconds); } catch { } next = c.ElapsedMilliseconds + 100; }
        } });
        t.IsBackground = true; t.Start();
        Application.Run(new Form { Text = "Juego de prueba", FormBorderStyle = FormBorderStyle.None, StartPosition = FormStartPosition.Manual, Bounds = Screen.PrimaryScreen.Bounds, BackColor = Color.DarkSlateBlue });
    }
}
