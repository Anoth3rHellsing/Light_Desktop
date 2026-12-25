using System; using System.IO; using System.Media; using System.Windows.Forms;
static class P {
    [STAThread] static void Main() {
        const int rate = 44100; var data = new MemoryStream(); var w = new BinaryWriter(data);
        w.Write(new[] { 'R', 'I', 'F', 'F' }); w.Write(36 + rate * 2); w.Write(new[] { 'W', 'A', 'V', 'E', 'f', 'm', 't', ' ' }); w.Write(16); w.Write((short)1); w.Write((short)1); w.Write(rate); w.Write(rate * 2); w.Write((short)2); w.Write((short)16); w.Write(new[] { 'd', 'a', 't', 'a' }); w.Write(rate * 2);
        for (int i = 0; i < rate; i++) w.Write((short)(6000 * Math.Sin(i * 2 * Math.PI * 440 / rate)));
        data.Position = 0; new SoundPlayer(data).PlayLooping();
        Application.Run(new Form { Text = "tono", Left = 200, Top = 300, Width = 500, Height = 300, StartPosition = FormStartPosition.Manual });
    }
}
