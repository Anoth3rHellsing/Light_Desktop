using System; using System.Drawing; using System.IO; using System.Windows.Forms;
static class P {
    [STAThread] static void Main(string[] a) {
        Form f = new Form { Text = "otra app", StartPosition = FormStartPosition.Manual, Location = new Point(1010, 620), Size = new Size(360, 300), AllowDrop = true, BackColor = Color.SteelBlue };
        f.DragEnter += (s, e) => { e.Effect = DragDropEffects.Copy; };
        f.DragDrop += (s, e) => { foreach (string file in (string[])e.Data.GetData(DataFormats.FileDrop)) File.AppendAllText(a[1], "recibe " + Path.GetFileName(file) + "\n"); };
        f.MouseDown += (s, e) => {
            DragDropEffects end = f.DoDragDrop(new DataObject(DataFormats.FileDrop, new string[] { File.ReadAllText(a[0]).Trim() }), DragDropEffects.Copy | DragDropEffects.Move | DragDropEffects.Link);
            File.AppendAllText(a[1], "suelta " + end + "\n");
        };
        Application.Run(f);
    }
}
