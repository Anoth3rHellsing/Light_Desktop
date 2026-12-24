# DIAGNÓSTICO TEMPORAL
Add-Type -TypeDefinition @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text; using System.Linq;
public static class Mem {
    [StructLayout(LayoutKind.Sequential)] struct MBI { public IntPtr Base, Alloc; public uint AllocProtect; public ushort Part; public ushort pad; public UIntPtr Size; public uint State, Protect, Type; public uint pad2; }
    [StructLayout(LayoutKind.Sequential)] struct WSX { public IntPtr Addr; public ulong Attr; }
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint a, bool b, int pid);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll")] static extern UIntPtr VirtualQueryEx(IntPtr p, IntPtr a, out MBI m, UIntPtr n);
    [DllImport("psapi.dll")] static extern bool QueryWorkingSetEx(IntPtr p, [In, Out] WSX[] v, int n);
    [DllImport("psapi.dll", CharSet = CharSet.Unicode)] static extern uint GetMappedFileNameW(IntPtr p, IntPtr a, StringBuilder s, int n);
    class Block { public string Kind; public long Commit, Priv; public string Name = ""; public bool Guard; }
    public static string[] Map(int pid, int top) {
        var p = OpenProcess(0x0410, false, pid); long at = 0; MBI m; var blocks = new Dictionary<long, Block>();
        while (VirtualQueryEx(p, new IntPtr(at), out m, new UIntPtr((uint)Marshal.SizeOf(typeof(MBI)))) != UIntPtr.Zero) {
            long size = (long)m.Size.ToUInt64(); if (size <= 0) break; at = m.Base.ToInt64() + size;
            if (m.State != 0x1000) continue;
            long key = m.Alloc.ToInt64(); Block b; if (!blocks.TryGetValue(key, out b)) { blocks[key] = b = new Block { Kind = m.Type == 0x20000 ? "privada" : m.Type == 0x40000 ? "archivo" : "imagen" }; if (m.Type != 0x20000) { var s = new StringBuilder(300); GetMappedFileNameW(p, m.Base, s, 300); b.Name = System.IO.Path.GetFileName(s.ToString()); } }
            if ((m.Protect & 0x100) != 0) b.Guard = true;
            bool own = m.Type == 0x20000 || (m.Protect & 0xCC) != 0; if (own) b.Commit += size;
            int pages = (int)(size / 4096); var v = new WSX[Math.Min(pages, 65536)];
            for (int done = 0; done < pages; done += v.Length) { int n = Math.Min(v.Length, pages - done); for (int i = 0; i < n; i++) v[i] = new WSX { Addr = new IntPtr(m.Base.ToInt64() + (long)(done + i) * 4096) }; if (n < v.Length) { var w = new WSX[n]; Array.Copy(v, w, n); QueryWorkingSetEx(p, w, n * 16); for (int i = 0; i < n; i++) if ((w[i].Attr & 1) != 0 && (w[i].Attr & 0x8000) == 0) b.Priv += 4096; } else { QueryWorkingSetEx(p, v, n * 16); for (int i = 0; i < n; i++) if ((v[i].Attr & 1) != 0 && (v[i].Attr & 0x8000) == 0) b.Priv += 4096; } }
        }
        CloseHandle(p); var res = new List<string>(); Func<long, string> mb = x => (x / 1048576.0).ToString("0.0");
        foreach (var g in blocks.Values.GroupBy(b => b.Guard ? "pilas" : b.Kind)) res.Add("TOTAL " + g.Key + ": " + g.Count() + " bloques, reservado " + mb(g.Sum(b => b.Commit)) + ", activo privado " + mb(g.Sum(b => b.Priv)));
        res.Add("privada por tamaño: " + string.Join(" · ", blocks.Values.Where(b => b.Kind == "privada" && !b.Guard).GroupBy(b => { int c = 0; while ((65536L << c) < b.Commit) c++; return c; }).OrderBy(g => g.Key).Select(g => "≤" + (64L << g.Key) + "K:" + g.Count() + "/" + mb(g.Sum(b => b.Commit)) + "/" + mb(g.Sum(b => b.Priv)))));
        res.Add("bloques grandes (reservado/activo): " + string.Join(" · ", blocks.Values.Where(b => b.Kind == "privada").OrderByDescending(b => b.Commit).Take(top).Select(b => mb(b.Commit) + "/" + mb(b.Priv))));
        res.Add("bibliotecas (propio): " + string.Join(" · ", blocks.Values.Where(b => b.Kind != "privada").GroupBy(b => b.Name).Select(g => new { g.Key, C = g.Sum(b => b.Commit), P = g.Sum(b => b.Priv) }).OrderByDescending(g => Math.Max(g.C, g.P)).Take(14).Select(g => g.Key + " " + mb(g.C) + "/" + mb(g.P))));
        return res.ToArray();
    }
}
"@
function Post([string]$path, $body) { Invoke-RestMethod "http://127.0.0.1:$(Port)$path" -Method Post -Body ($body | ConvertTo-Json -Depth 8) -ContentType 'application/json' -Headers @{ Accept = 'application/json, text/event-stream' } -TimeoutSec 10 }
function Mine() { Get-Process | Where-Object { $_.Path -eq $script:Exe } | Sort-Object WorkingSet64 -Descending | Select-Object -First 1 }
function Row([string]$case, [string]$when, [switch]$Map) {
    $p = Mine; if (-not $p) { Dato "$case · $when" 'no está'; return }
    $raw = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)" -Property WorkingSetPrivate, PrivateBytes
    $s = State; $own = $s.own_memory
    Dato "$case · $when" ("activa {0:n1} · reservada {1:n1} · en uso {2:n1} · manejadores {3} · hilos {4} · cpu {5:n1} · pide {6:n1} · {7} · iconos {8} · montones {9} · {10}" -f ($raw.WorkingSetPrivate / 1MB), ($raw.PrivateBytes / 1MB), ($p.WorkingSet64 / 1MB), $p.HandleCount, $p.Threads.Count, $p.TotalProcessorTime.TotalSeconds, $own.heap.live_mb, $own.drawn_with, $own.icons, ($own.heap.heaps -join " "), $own.heap.gpu)
    if ($Map) { if ($own) { Write-Host "    heap: $($own.heap.classes -join ' · ')" }; [Mem]::Map($p.Id, 30) | ForEach-Object { Write-Host "    [MAPA] $_" } }
}
function Swap([string]$path) { CloseLightDesktop; Start-Sleep -Seconds 1; $script:Exe = $path }
function Old() { $dir = Join-Path $Out 'v470'; New-Item -ItemType Directory -Force $dir | Out-Null; $old = Join-Path $dir 'LightDesktop.exe'; Invoke-WebRequest 'https://github.com/Anoth3rHellsing/Light_Desktop/releases/download/v0.2.470/LightDesktop.exe' -OutFile $old; $old }

Add-Type 'using System; using System.Runtime.InteropServices; public static class W { [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, int d, UIntPtr e); public static void Down() { mouse_event(0x800, 0, 0, -480, UIntPtr.Zero); } }'
function Walk-Library() { Post '/api/open' @{ tab = 'library' } | Out-Null; Start-Sleep -Seconds 3; [T]::Move(960, 700); 1..14 | ForEach-Object { [W]::Down(); Start-Sleep -Milliseconds 300 }; Start-Sleep -Seconds 2 }
