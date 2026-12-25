using System; using System.Drawing; using System.IO; using System.Windows.Forms;
static class P {
    [STAThread] static void Main(string[] a) {
        Form f = new Form { Text = "origen", StartPosition = FormStartPosition.Manual, Location = new Point(40, 700), Size = new Size(300, 220), BackColor = Color.DarkOrange };
        f.MouseDown += (s, e) => {
            DataObject data = new DataObject(DataFormats.FileDrop, new string[] { a[0] });
            DragDropEffects end = f.DoDragDrop(data, DragDropEffects.Copy | DragDropEffects.Move);
            File.AppendAllText(a[1], end + "\n");
        };
        Application.Run(f);
    }
}
