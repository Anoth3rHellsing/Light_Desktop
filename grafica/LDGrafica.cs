using System; using System.IO; class P { static void Main(string[] a) { File.WriteAllText(a[0], "[" + Environment.GetEnvironmentVariable("WGPU_POWER_PREF") + "]"); } }
