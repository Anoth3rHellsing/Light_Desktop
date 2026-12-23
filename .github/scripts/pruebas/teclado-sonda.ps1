# Investigación (no aprueba ni suspende): qué atajos de la tecla Windows siguen vivos con Explorer y
# sin él, y si la tecla sola se puede quedar sin un gancho de teclado.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type -ReferencedAssemblies System.Threading.Thread, System.Diagnostics.Process, System.Collections, System.ComponentModel.Primitives @"
using System; using System.Collections.Generic; using System.Diagnostics; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class S {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] public struct MSG { public IntPtr h; public uint m; public IntPtr w, l; public uint t; public int x, y; }
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int n);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll", SetLastError = true)] static extern bool RegisterHotKey(IntPtr h, int id, uint mod, uint vk);
    [DllImport("user32.dll")] static extern bool UnregisterHotKey(IntPtr h, int id);
    [DllImport("user32.dll")] static extern int GetMessageW(out MSG m, IntPtr h, uint a, uint b);
    [DllImport("user32.dll")] static extern bool PostThreadMessageW(uint t, uint m, IntPtr w, IntPtr l);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int vk);
    [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint thread);
    [DllImport("user32.dll")] static extern int GetKeyboardLayoutList(int n, IntPtr[] l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr LoadKeyboardLayoutW(string id, uint flags);
    [DllImport("user32.dll")] static extern bool UnloadKeyboardLayout(IntPtr l);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    public static string Name(IntPtr h) {
        var c = new StringBuilder(256); var t = new StringBuilder(256); uint pid;
        GetClassNameW(h, c, 256); GetWindowTextW(h, t, 256); GetWindowThreadProcessId(h, out pid);
        string exe = "?"; try { exe = Process.GetProcessById((int)pid).ProcessName; } catch {}
        return exe + " | " + c + " | " + t;
    }
    public static string Front() { return Name(GetForegroundWindow()); }
    public static List<string> Seen() {
        var list = new List<string>();
        EnumWindows((h, l) => {
            int cloak = 0; DwmGetWindowAttribute(h, 14, out cloak, 4); RECT r; GetWindowRect(h, out r);
            if (IsWindowVisible(h) && cloak == 0 && r.R - r.L > 1 && r.B - r.T > 1) list.Add(Name(h) + " | " + r.L + "," + r.T + "," + r.R + "," + r.B);
            return true;
        }, IntPtr.Zero);
        return list;
    }
    public static string Try(uint mod, uint vk) {
        bool ok = RegisterHotKey(IntPtr.Zero, 77, mod, vk); int e = Marshal.GetLastWin32Error();
        if (ok) UnregisterHotKey(IntPtr.Zero, 77);
        return ok ? "libre" : "cogido (" + e + ")";
    }
    static void Down(byte vk) { keybd_event(vk, 0, 0, UIntPtr.Zero); }
    static void Up(byte vk) { keybd_event(vk, 0, 2, UIntPtr.Zero); }
    public static void Combo(byte[] keys) { foreach (byte k in keys) { Down(k); Thread.Sleep(50); } Array.Reverse(keys); foreach (byte k in keys) { Up(k); Thread.Sleep(30); } }
    public static void WinTap(int ms) { Down(0x5B); if (ms > 0) Thread.Sleep(ms); Up(0x5B); }
    // --- La tecla Windows sola con un atajo registrado y una tecla sin dueño de por medio.
    static uint loop; public static bool Mask; public static int Fired, Late, NoMask; public static string Registered = "";
    public static void Listen() {
        var ready = new ManualResetEvent(false);
        var t = new Thread(() => {
            loop = GetCurrentThreadId();
            bool a = RegisterHotKey(IntPtr.Zero, 1, 0x4008, 0x5B); int e = Marshal.GetLastWin32Error(); Registered = a ? "sí" : "no (" + e + ")"; ready.Set();
            MSG m;
            while (GetMessageW(out m, IntPtr.Zero, 0, 0) > 0) {
                if (m.m != 0x312) continue;
                if (GetAsyncKeyState(0x5B) >= 0) { Late++; continue; }
                if (Mask) { Down(0xE8); if (GetAsyncKeyState(0xE8) >= 0) NoMask++; Up(0xE8); }
                while (GetAsyncKeyState(0x5B) < 0) Thread.Sleep(5);
                Fired++;
            }
            UnregisterHotKey(IntPtr.Zero, 1);
        });
        t.IsBackground = true; t.Priority = ThreadPriority.Highest; t.Start(); ready.WaitOne(5000);
    }
    public static void Stop() { PostThreadMessageW(loop, 0x12, IntPtr.Zero, IntPtr.Zero); Thread.Sleep(300); }
    // --- Idioma
    public static string Layouts() { var l = new IntPtr[16]; int n = GetKeyboardLayoutList(16, l); var s = ""; for (int i = 0; i < n; i++) s += " " + l[i].ToInt64().ToString("X"); return n + ":" + s; }
    public static string FrontLayout() { uint pid; return GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), out pid)).ToInt64().ToString("X"); }
    public static IntPtr Load(string id) { return LoadKeyboardLayoutW(id, 0x80); }
    public static void Unload(IntPtr l) { UnloadKeyboardLayout(l); }
    public static void Ask(IntPtr l) { PostMessageW(GetForegroundWindow(), 0x50, IntPtr.Zero, l); }
}
"@
$app = BuildApp 'Texto' 'using System.Windows.Forms; static class V { [System.STAThread] static void Main() { var f = new Form { Text = "Texto de prueba", StartPosition = FormStartPosition.Manual, Left = 300, Top = 200, Width = 800, Height = 500 }; f.Controls.Add(new TextBox { Multiline = true, Dock = DockStyle.Fill }); Application.Run(f); } }'
$combos = [ordered]@{
    'Win' = @(8, 0x5B, @()); 'Win+1' = @(8, 0x31, @()); 'Win+9' = @(8, 0x39, @()); 'Win+Espacio' = @(8, 0x20, @(0x5B, 0x20)); 'Win+V' = @(8, 0x56, @(0x5B, 0x56))
    'Win+.' = @(8, 0xBE, @(0x5B, 0xBE)); 'Win+;' = @(8, 0xBA, @()); 'Win+Mayús+S' = @(12, 0x53, @(0x5B, 0x10, 0x53)); 'Win+ImpPant' = @(8, 0x2C, @(0x5B, 0x2C)); 'ImpPant' = @(0, 0x2C, @(0x2C)); 'Win+X' = @(8, 0x58, @(0x5B, 0x58)); 'Win+K' = @(8, 0x4B, @()); 'Win+P' = @(8, 0x50, @(0x5B, 0x50)); 'Win+U' = @(8, 0x55, @()); 'Win+H' = @(8, 0x48, @()); 'Win+G' = @(8, 0x47, @()); 'Win+Ctrl+Espacio' = @(10, 0x20, @())
}
$clip = 'HKCU:\Software\Microsoft\Clipboard'; $before = (Get-ItemProperty $clip -ErrorAction SilentlyContinue).EnableClipboardHistory
if (-not (Test-Path $clip)) { New-Item $clip | Out-Null }
Set-ItemProperty $clip EnableClipboardHistory 1 -Type DWord
function Probe([string]$label) {
    Dato "$label procesos" (@(Get-Process TextInputHost, ctfmon, ShellExperienceHost, sihost, SnippingTool, ScreenClippingHost -ErrorAction SilentlyContinue | ForEach-Object ProcessName) -join ' ')
    $free = [ordered]@{}; foreach ($k in $combos.Keys) { $free[$k] = [S]::Try($combos[$k][0], $combos[$k][1]) }
    Dato "$label registro" $free
    $w = Start-Process $app -PassThru; Start-Sleep -Seconds 2
    foreach ($k in $combos.Keys) {
        $keys = $combos[$k][2]; if (-not $keys.Count) { continue }
        [System.Windows.Forms.Clipboard]::SetText("texto $k")
        [void][T]::SetForegroundWindow([T]::ByTitle('Texto de prueba')); Start-Sleep -Milliseconds 600
        $seen = [S]::Seen(); $procs = @(Get-Process | ForEach-Object ProcessName | Sort-Object -Unique)
        [S]::Combo([byte[]]$keys); Start-Sleep -Seconds 4
        $new = @([S]::Seen() | Where-Object { $seen -notcontains $_ })
        $newProcs = @(Get-Process | ForEach-Object ProcessName | Sort-Object -Unique | Where-Object { $procs -notcontains $_ })
        Dato "$label $k" ([ordered]@{ ventanas = $new; procesos = $newProcs; delante = [S]::Front(); imagen = [System.Windows.Forms.Clipboard]::ContainsImage() })
        Shot ("sonda-$label-" + ($k -replace '[^A-Za-z0-9]', '_'))
        [T]::Tap(0x1B); Start-Sleep -Milliseconds 500; [T]::Tap(0x1B); Start-Sleep -Milliseconds 700
    }
    # Idioma del teclado
    [void][T]::SetForegroundWindow([T]::ByTitle('Texto de prueba')); Start-Sleep -Milliseconds 600
    $was = [S]::Layouts(); $es = [S]::Load('0000040A'); Start-Sleep -Milliseconds 500
    $a = [S]::FrontLayout(); [S]::Combo([byte[]](0x5B, 0x20)); Start-Sleep -Seconds 1; $b = [S]::FrontLayout()
    [S]::Ask($es); Start-Sleep -Milliseconds 700; $c = [S]::FrontLayout()
    Dato "$label idioma" "antes $was · ahora $([S]::Layouts()) · activo $a · tras Win+Espacio $b · tras pedirlo $c"
    [S]::Unload($es)
    Stop-Process -Id $w.Id -Force -ErrorAction SilentlyContinue
}
Dato 'recortes' "$((Get-Command SnippingTool.exe -ErrorAction SilentlyContinue).Source) · $(@(Get-AppxPackage *ScreenSketch* | ForEach-Object PackageFullName) -join ' ') · $(@(Get-AppxPackage *Client.CBS* | ForEach-Object PackageFullName) -join ' ')"

# --- Con Explorer ---
Probe 'explorer'
[S]::Listen(); Dato 'win sola registrada con Explorer' ([S]::Registered)
$w = Start-Process $app -PassThru; Start-Sleep -Seconds 2
foreach ($mask in $false, $true) {
    [S]::Mask = $mask
    foreach ($ms in 0, 10, 25, 50, 90) {
        [S]::Fired = 0; [S]::Late = 0; [S]::NoMask = 0; $start = 0; $front = ''
        foreach ($n in 1..6) {
            [void][T]::SetForegroundWindow([T]::ByTitle('Texto de prueba')); Start-Sleep -Milliseconds 500
            [S]::WinTap($ms); Start-Sleep -Milliseconds 900
            $f = [S]::Front(); if ($f -notmatch 'Texto de prueba') { $start++; $front = $f; [T]::Tap(0x1B); Start-Sleep -Milliseconds 500 }
        }
        Dato "win sola tapando=$mask $ms ms" "de 6: atajo $([S]::Fired), tarde $([S]::Late), sin tapar $([S]::NoMask), sale Inicio $start ($front)"
    }
}
# Con la tecla de por medio, ¿siguen las combinaciones?
$seen = [S]::Seen(); [S]::Combo([byte[]](0x5B, 0x52)); Start-Sleep -Seconds 2
Dato 'Win+R con la tecla de por medio' @([S]::Seen() | Where-Object { $seen -notcontains $_ }); [T]::Tap(0x1B)
[S]::Stop(); Stop-Process -Id $w.Id -Force -ErrorAction SilentlyContinue

# --- Sin él ---
StartLightDesktop -Shell
Probe 'shell'
if ($null -eq $before) { Remove-ItemProperty $clip EnableClipboardHistory -ErrorAction SilentlyContinue } else { Set-ItemProperty $clip EnableClipboardHistory $before -Type DWord }
Finish
