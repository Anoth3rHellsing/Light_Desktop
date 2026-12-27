using System; using System.Drawing; using System.IO; using System.Windows.Forms;
class Otra : Form {
    int clicks;
    [STAThread] static void Main(string[] a) { Application.Run(new Otra(a[0], a.Length > 1 ? a[1] : "")); }
    Otra(string mode, string log) {
        Text = "Otra " + mode + " 0"; BackColor = mode == "full" ? Color.DarkRed : Color.SteelBlue; StartPosition = FormStartPosition.Manual; Bounds = Screen.PrimaryScreen.Bounds;
        if (mode == "full") FormBorderStyle = FormBorderStyle.None; else if (mode == "max") WindowState = FormWindowState.Maximized; else Bounds = new Rectangle(300, 300, 500, 300);
        MouseDown += delegate { clicks++; Text = "Otra " + mode + " " + clicks; };
        if (mode == "globo") {
            var icon = new NotifyIcon { Icon = SystemIcons.Information, Text = "Globo de prueba", Visible = true };
            icon.BalloonTipClicked += delegate { File.WriteAllText(log, "clic"); };
            var t = new Timer { Interval = 3000 }; t.Tick += delegate { t.Stop(); icon.ShowBalloonTip(9000, "Mensaje nuevo", "Pulsa para leerlo", ToolTipIcon.Info); }; t.Start();
        }
    }
}
