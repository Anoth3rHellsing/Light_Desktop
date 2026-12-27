using System; using System.IO; using System.Runtime.InteropServices; using System.Threading;
static class P { static unsafe void Main(string[] a) {
    long left = long.Parse(a[0]); ulong x = 88172645463325252UL + (ulong)Environment.TickCount * (ulong)(a[1].Length + a[1][a[1].Length - 1]);
    while (left > 0) { ulong* p = (ulong*)Marshal.AllocHGlobal(64 << 20); for (int i = 0; i < 8 << 20; i++) { x ^= x << 13; x ^= x >> 7; x ^= x << 17; p[i] = x; } left -= 64 << 20; }
    File.WriteAllText(a[1], ""); Thread.Sleep(300000);
} }
