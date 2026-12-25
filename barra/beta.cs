using System; using System.Drawing; using System.IO; using System.Windows.Forms;
static class P {
    static int open = 0;
    [STAThread] static void Main(string[] a) {
        string name = a[0]; int first = int.Parse(a[1]), count = int.Parse(a[2]); string log = a[3];
        for (int i = first; i < first + count; i++) {
            string title = name + " " + i;
            Form f = new Form { Text = title, StartPosition = FormStartPosition.Manual, Location = new Point(560 + i * 24, 300 + i * 16), Size = new Size(640, 420), AllowDrop = true, BackColor = Color.FromArgb(40 + i * 12 % 200, 90, name == "alfa" ? 160 : 60) };
            f.DragEnter += (s, e) => { e.Effect = DragDropEffects.Copy; };
            f.DragDrop += (s, e) => { File.AppendAllText(log, title + "|" + Path.GetFileName(((string[])e.Data.GetData(DataFormats.FileDrop))[0]) + "\n"); };
            f.FormClosed += (s, e) => { if (--open == 0) Application.Exit(); };
            open++; f.Show();
        }
        Application.Run();
    }
}
