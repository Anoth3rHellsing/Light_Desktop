# Provisional: qué ocupa la memoria de LightDesktop y con qué motor de dibujo.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Mem {
    [StructLayout(LayoutKind.Sequential)] struct MBI { public IntPtr Base; public IntPtr AllocBase; public uint AllocProtect; public uint pad; public IntPtr Size; public uint State; public uint Protect; public uint Type; public uint pad2; }
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint a, bool b, int c);
    [DllImport("kernel32.dll")] static extern IntPtr VirtualQueryEx(IntPtr p, IntPtr at, out MBI m, IntPtr size);
    [StructLayout(LayoutKind.Sequential)] struct WS { public IntPtr Addr; public IntPtr Attr; }
    [DllImport("psapi.dll")] static extern bool QueryWorkingSetEx(IntPtr p, [In, Out] WS[] w, int size);
    // Regiones privadas confirmadas: cuántas hay de cada tamaño, y cuánto de ellas está en memoria.
    public static string Regions(int pid) {
        IntPtr p = OpenProcess(0x0410, false, pid); long at = 0; MBI m; var sizes = new SortedDictionary<long, long[]>(); long image = 0, mapped = 0, priv = 0;
        while (VirtualQueryEx(p, new IntPtr(at), out m, new IntPtr(Marshal.SizeOf(typeof(MBI)))) != IntPtr.Zero) {
            long size = m.Size.ToInt64();
            if (m.State == 0x1000) {
                if (m.Type == 0x1000000) image += size; else if (m.Type == 0x40000) mapped += size; else {
                    priv += size; long n = size / 4096, here = 0;
                    var w = new WS[Math.Min(n, 65536)]; for (int i = 0; i < w.Length; i++) w[i].Addr = new IntPtr(m.Base.ToInt64() + i * 4096L);
                    if ((m.Protect & 0x101) == 0 && QueryWorkingSetEx(p, w, w.Length * Marshal.SizeOf(typeof(WS)))) foreach (var x in w) if ((x.Attr.ToInt64() & 1) != 0) here += 4096;
                    long key = size >= (1 << 20) ? size >> 20 : 0; long[] e; if (!sizes.TryGetValue(key, out e)) sizes[key] = e = new long[3]; e[0]++; e[1] += size; e[2] += here;
                }
            }
            at = m.Base.ToInt64() + size;
        }
        string s = String.Format("privada {0} MB, imágenes {1} MB, archivos {2} MB; privadas por tamaño:", priv >> 20, image >> 20, mapped >> 20);
        foreach (var e in sizes) s += String.Format(" [{0} MB x{1}: {2} MB, {3} en memoria]", e.Key, e.Value[0], e.Value[1] >> 20, e.Value[2] >> 20); return s;
    }
}
"@
foreach ($backend in '', 'dx12', 'gl', 'vulkan', '') {
    if ($backend) { $env:WGPU_BACKEND = $backend } else { Remove-Item Env:WGPU_BACKEND -ErrorAction SilentlyContinue }
    CloseLightDesktop; Start-Sleep -Seconds 2; '{"first_run_done":true}' | Set-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json')
    $clock = [Diagnostics.Stopwatch]::StartNew(); $p = Start-Process $Exe -PassThru
    while (-not [T]::Seen('LightDesktop Bar') -and $clock.ElapsedMilliseconds -lt 20000) { Start-Sleep -Milliseconds 5 }
    $up = $clock.ElapsedMilliseconds; Start-Sleep -Seconds 14
    $p = Get-Process LightDesktop -ErrorAction SilentlyContinue | Sort-Object WorkingSet64 -Descending | Select-Object -First 1
    if (-not $p) { Dato "motor «$backend»" 'no arranca'; continue }
    $raw = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)" -Property WorkingSetPrivate, PrivateBytes
    Dato "motor «$backend»" ("{0} ms, propios {1:n1} MB, reservados {2:n1} MB, {3} hilos" -f $up, ($raw.WorkingSetPrivate / 1MB), ($raw.PrivateBytes / 1MB), $p.Threads.Count)
    Dato "motor «$backend», regiones" ([Mem]::Regions($p.Id))
    Dato "motor «$backend», bibliotecas" (($p.Modules | Sort-Object ModuleMemorySize -Descending | Select-Object -First 14 | ForEach-Object { "$($_.ModuleName) $([math]::Round($_.ModuleMemorySize / 1MB, 1))" }) -join ', ')
}
Remove-Item Env:WGPU_BACKEND -ErrorAction SilentlyContinue
Finish
