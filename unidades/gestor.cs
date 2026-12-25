using System; using System.IO; static class P { static void Main(string[] a) { File.AppendAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "gestor.txt"), string.Join("|", a) + "\n"); } }
