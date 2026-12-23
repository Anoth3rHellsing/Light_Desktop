# LightDesktop en reposo: cuántas veces por segundo despierta cada hilo y cuánto procesador gasta,
# con el escritorio a la vista, tapado y con un juego; y que por despertar menos no se entere más
# tarde de nada: ventanas que se abren y se cierran, avalanchas de títulos y ventanas que tapan la barra.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
$seconds = 12
Add-Type @"
using System; using System.Collections.Generic; using System.Collections.Concurrent; using System.Diagnostics; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public class Hilo { public string Name; public double Ms; public long Wakes; }
public static class Hilos {
    [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int what, IntPtr buffer, int size, out int needed);
    [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, int id);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr h, out IntPtr text);
    [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr p);
    [DllImport("ntdll.dll")] static extern int NtQueryInformationThread(IntPtr h, int what, out IntPtr value, int size, IntPtr got);
    static Dictionary<int, string> names = new Dictionary<int, string>();
    static string NameOf(int pid, int id) {
        string name; if (names.TryGetValue(id, out name)) return name;
        name = ""; IntPtr h = OpenThread(0x0840, false, id);
        if (h != IntPtr.Zero) {
            IntPtr text; if (GetThreadDescription(h, out text) >= 0) { name = Marshal.PtrToStringUni(text); LocalFree(text); }
            if (String.IsNullOrEmpty(name)) {
                IntPtr start; NtQueryInformationThread(h, 9, out start, IntPtr.Size, IntPtr.Zero);
                foreach (ProcessModule m in Process.GetProcessById(pid).Modules) { long d = start.ToInt64() - m.BaseAddress.ToInt64(); if (d >= 0 && d < m.ModuleMemorySize) name = "(" + m.ModuleName + ")"; }
            }
            CloseHandle(h);
        }
        return names[id] = name;
    }
    // Lo que el planificador de Windows lleva apuntado de cada hilo: cambios de contexto y tiempo.
    public static Dictionary<int, Hilo> Read(int pid) {
        int size = 1 << 20, needed; IntPtr buffer;
        while (true) { buffer = Marshal.AllocHGlobal(size); if (NtQuerySystemInformation(5, buffer, size, out needed) == 0) break; Marshal.FreeHGlobal(buffer); size *= 2; }
        var found = new Dictionary<int, Hilo>();
        for (IntPtr at = buffer; ; at = IntPtr.Add(at, Marshal.ReadInt32(at))) {
            if (Marshal.ReadInt64(at, 0x50) == pid) {
                for (int i = 0; i < Marshal.ReadInt32(at, 4); i++) {
                    IntPtr t = IntPtr.Add(at, 0x100 + i * 80); int id = (int)Marshal.ReadInt64(t, 48);
                    found[id] = new Hilo { Name = NameOf(pid, id), Ms = (Marshal.ReadInt64(t, 0) + Marshal.ReadInt64(t, 8)) / 10000.0, Wakes = (uint)Marshal.ReadInt32(t, 64) };
                }
            }
            if (Marshal.ReadInt32(at) == 0) break;
        }
        Marshal.FreeHGlobal(buffer); return found;
    }
    public static List<Hilo> Between(Dictionary<int, Hilo> a, Dictionary<int, Hilo> b) {
        var sum = new Dictionary<string, Hilo>();
        foreach (var e in b) {
            Hilo old; a.TryGetValue(e.Key, out old); Hilo s; if (!sum.TryGetValue(e.Value.Name, out s)) sum[e.Value.Name] = s = new Hilo { Name = e.Value.Name };
            s.Ms += e.Value.Ms - (old == null ? 0 : old.Ms); s.Wakes += e.Value.Wakes - (old == null ? 0 : old.Wakes);
        }
        var list = new List<Hilo>(sum.Values); list.Sort((x, y) => y.Wakes.CompareTo(x.Wakes)); return list;
    }
}
// Ventanas de otra aplicación (esta), en un hilo que las atiende.
public static class V {
    [StructLayout(LayoutKind.Sequential)] struct MSG { public IntPtr h; public uint m; public IntPtr w, l; public uint t; public int x, y; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateWindowExW(uint ex, string c, string t, uint style, int x, int y, int w, int h, IntPtr p, IntPtr m, IntPtr i, IntPtr l);
    [DllImport("user32.dll")] static extern bool PeekMessageW(out MSG m, IntPtr h, uint a, uint b, uint r);
    [DllImport("user32.dll")] static extern bool TranslateMessage(ref MSG m);
    [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref MSG m);
    [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int how);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool SetWindowTextW(IntPtr h, string t);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint flags);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetTopWindow(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
    [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr h, int index);
    [DllImport("winmm.dll")] public static extern uint timeBeginPeriod(uint ms);
    static BlockingCollection<Action> orders; 
    static void Start() {
        timeBeginPeriod(1);
        orders = new BlockingCollection<Action>();
        new Thread(() => { while (true) { MSG m; while (PeekMessageW(out m, IntPtr.Zero, 0, 0, 1)) { TranslateMessage(ref m); DispatchMessageW(ref m); } Action a; if (orders.TryTake(out a, 2)) a(); } }) { IsBackground = true }.Start();
    }
    static void Do(Action a) { if (orders == null) Start(); var done = new ManualResetEventSlim(); orders.Add(() => { a(); done.Set(); }); done.Wait(); }
    // how: 1 con el foco, 4 sin él.
    public static IntPtr Open(string title, uint ex, int x, int y, int w, int h, int how) {
        IntPtr r = IntPtr.Zero; Do(() => { r = CreateWindowExW(ex, "Static", title, 0x80000000, x, y, w, h, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero); ShowWindow(r, how); if (how == 1) SetForegroundWindow(r); }); return r;
    }
    public static void Close(IntPtr h) { Do(() => DestroyWindow(h)); }
    public static void Show(IntPtr h, int how) { Do(() => ShowWindow(h, how)); }
    public static void Title(IntPtr h, string t) { Do(() => SetWindowTextW(h, t)); }
    public static void Place(IntPtr h, int after, int x, int y, int w, int t, uint flags) { Do(() => SetWindowPos(h, new IntPtr(after), x, y, w, t, flags)); }
    public static bool Topmost(IntPtr h) { return (GetWindowLongW(h, -20) & 8) != 0; }
    // ¿Está `a` por encima de `b`?
    public static bool Above(IntPtr a, IntPtr b) { for (IntPtr h = GetTopWindow(IntPtr.Zero); h != IntPtr.Zero; h = GetWindow(h, 2)) { if (h == a) return true; if (h == b) return false; } return false; }
    // Milisegundos que tarda la barra en volver a estar encima.
    public static double Back(IntPtr bar, IntPtr other, int limit, Action attack) {
        timeBeginPeriod(1); var clock = Stopwatch.StartNew(); attack();
        bool lost = false; double since = 0;
        while (clock.ElapsedMilliseconds < limit) {
            bool above = Above(bar, other) && Topmost(bar);
            if (!above && !lost) { lost = true; since = clock.Elapsed.TotalMilliseconds; }
            if (above && lost) return clock.Elapsed.TotalMilliseconds - since;
            if (!lost && clock.ElapsedMilliseconds > 600) return 0;
            Thread.Sleep(1);
        }
        return -1;
    }
}
"@
$cores = [Environment]::ProcessorCount
function Mine() { Get-Process LightDesktop -ErrorAction SilentlyContinue | Sort-Object WorkingSet64 -Descending | Select-Object -First 1 }
$rows = @()
function Idle([string]$case, [int]$for = $seconds) {
    $p = Mine; $before = (State).ui; $a = [Hilos]::Read($p.Id); $clock = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds $for
    $b = [Hilos]::Read($p.Id); $s = $clock.Elapsed.TotalSeconds; $after = (State).ui
    $threads = [Hilos]::Between($a, $b); $wakes = ($threads | Measure-Object Wakes -Sum).Sum; $ms = ($threads | Measure-Object Ms -Sum).Sum
    $raw = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)" -Property WorkingSetPrivate, PrivateBytes
    $row = [pscustomobject][ordered]@{ caso = $case; despertares = [math]::Round($wakes / $s, 1); cpu = [math]::Round($ms / $s / 10 / $cores, 2); barra = $after.frames - $before.frames; fondo = $after.desktop_frames - $before.desktop_frames
        mb = [math]::Round($raw.WorkingSetPrivate / 1MB, 1); reservado = [math]::Round($raw.PrivateBytes / 1MB, 1); hilos = $threads }
    Dato $case ("{0} despertares/s, {1} % de CPU, barra {2} y fondo {3} dibujos en {4} s, {5} MB ({6} reservados)" -f $row.despertares, $row.cpu, $row.barra, $row.fondo, $for, $row.mb, $row.reservado)
    Dato "$case, por hilo (despertares/s · ms/s)" (($threads | Where-Object { $_.Wakes / $s -ge 0.15 -or $_.Ms -ge 1 } | ForEach-Object { "{0} {1:n1}·{2:n1}" -f $_.Name, ($_.Wakes / $s), ($_.Ms / $s) }) -join ', ')
    $script:rows += $row; $row
}
function WakesOf($row, [string]$name, [int]$for = $seconds) { $t = $row.hilos | Where-Object Name -eq $name; if ($t) { [math]::Round($t.Wakes / $for, 2) } else { 0 } }
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $sw = $screen.Width; $sh = $screen.Height
function Cover() { $h = [V]::Open('Tapa de prueba', 0, 0, 0, $sw, $sh, 1); Start-Sleep -Seconds 5; $h }
function Start-Timed([hashtable]$config, [string]$name) {
    CloseLightDesktop; Start-Sleep -Seconds 1; $config['first_run_done'] = $true
    $config | ConvertTo-Json -Depth 8 | Set-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Encoding utf8
    $clock = [Diagnostics.Stopwatch]::StartNew(); Start-Process $Exe
    while (-not [T]::Seen('LightDesktop Bar') -and $clock.ElapsedMilliseconds -lt 40000) { Start-Sleep -Milliseconds 5 }
    Dato "en pantalla ($name)" "$($clock.ElapsedMilliseconds) ms"
    Check "arranca ($name)" ([T]::Seen('LightDesktop Bar'))
    [void](WaitFor { try { (State).ui.frames -gt 2 } catch { $false } } 20); [T]::Move(960, 700); Start-Sleep -Seconds 12
}

# --- Normal ---
Start-Timed @{} 'normal'
Dato 'dibujo por software' "$((State).ui.software_drawing)"
$seen = Idle 'normal, a la vista'
$cover = Cover; $covered = Idle 'normal, tapado'; [V]::Close($cover); Start-Sleep -Seconds 2

# --- Se entera igual de pronto: abrir, minimizar y cerrar ventanas ---
function Count() { (State).shell.windows.count }
function Took([scriptblock]$act, [scriptblock]$seen) { $clock = [Diagnostics.Stopwatch]::StartNew(); & $act; while (-not (& $seen) -and $clock.ElapsedMilliseconds -lt 4000) { Start-Sleep -Milliseconds 5 }; $clock.ElapsedMilliseconds }
function Figures($list) { $m = $list | Measure-Object -Average -Maximum; "media {0:n0} ms, peor {1:n0} ms ({2})" -f $m.Average, $m.Maximum, ($list -join ', ') }
$opened = @(); $closed = @(); $hidden = @()
foreach ($i in 1..10) {
    $n = Count; $opened += Took { $script:win = [V]::Open("Ventana $i", 0, 300, 300, 500, 300, 1) } { (Count) -gt $n }
    Start-Sleep -Milliseconds (300 + 37 * $i); $n = Count; $hidden += Took { [V]::Show($win, 0) } { (Count) -lt $n }
    [V]::Show($win, 4); [void](WaitFor { (Count) -ge $n } 4); Start-Sleep -Milliseconds (300 + 29 * $i)
    $n = Count; $closed += Took { [V]::Close($win) } { (Count) -lt $n }; Start-Sleep -Milliseconds 200
}
Dato 'ventana nueva' (Figures $opened); Dato 'ventana escondida' (Figures $hidden); Dato 'ventana cerrada' (Figures $closed)

# --- Una avalancha de títulos: 60 por segundo ---
$win = [V]::Open('Títulos', 0, 300, 300, 500, 300, 1); Start-Sleep -Seconds 2
$p = Mine; $before = State; $a = [Hilos]::Read($p.Id); $clock = [Diagnostics.Stopwatch]::StartNew(); $sent = 0
while ($clock.ElapsedMilliseconds -lt 10000) { [V]::Title($win, "Título $sent"); $sent++; while ($clock.ElapsedMilliseconds -lt $sent * 1000 / 60) { Start-Sleep -Milliseconds 2 } }
$b = [Hilos]::Read($p.Id); $after = State; $threads = [Hilos]::Between($a, $b)
$shellMs = ($threads | Where-Object Name -eq 'ld-shell').Ms / 10
Dato 'avalancha de títulos' ("{0} títulos en 10 s: hilo de ventanas {1:n1} despertares/s y {2:n2} ms/s; barra {3} dibujos" -f $sent, (($threads | Where-Object Name -eq 'ld-shell').Wakes / 10), $shellMs, ($after.ui.frames - $before.ui.frames))
[V]::Close($win)

# --- La barra, siempre encima ---
Start-Timed @{ bar = @{ on_fullscreen = 'on_top' } } 'siempre encima'
$bar = [T]::ByTitle('LightDesktop Bar')
function Attack([string]$name, [scriptblock]$prepare, [scriptblock]$attack) {
    $times = @()
    foreach ($i in 1..6) {
        $script:win = & $prepare; Start-Sleep -Milliseconds (900 + 43 * $i)
        $times += [math]::Round([V]::Back($bar, $win, 4000, [Action]$attack)); [V]::Close($win); Start-Sleep -Milliseconds (500 + 31 * $i)
    }
    Dato "barra tapada: $name" (Figures $times)
    Check "la barra vuelve: $name" (@($times | Where-Object { $_ -lt 0 -or $_ -gt 400 }).Count -eq 0) (Figures $times)
}
$TOP = 0x8
Attack 'una nueva, con el foco' { [V]::Open('Tapadera', $TOP, 0, 0, $sw, $sh, 0) } { [V]::Show($win, 1) }
Attack 'una nueva, sin el foco' { [V]::Open('Tapadera', $TOP, 0, 0, $sw, $sh, 0) } { [V]::Show($win, 4) }
Attack 'una pequeña que crece' { [V]::Open('Tapadera', $TOP, 300, 300, 400, 300, 4) } { [V]::Place($win, 0, 0, 0, $sw, $sh, 0x14) }
Attack 'la de delante, que crece' { [V]::Open('Tapadera', $TOP, 300, 300, 400, 300, 1) } { [V]::Place($win, 0, 0, 0, $sw, $sh, 0x14) }
Attack 'insiste en subirse' { [V]::Open('Tapadera', $TOP, 0, 0, $sw, $sh, 1) } { [V]::Place($win, -1, 0, 0, 0, 0, 0x13) }
Attack 'le quitan el sitio' { [V]::Open('Tapadera', 0, 0, 0, $sw, $sh, 1) } { [V]::Place($bar, -2, 0, 0, 0, 0, 0x13); [V]::Place($win, 0, 0, 0, 0, 0, 0x13) }

# --- LowEnd ---
Start-Timed @{ performance = @{ low_end = $true } } 'lowend'
$lowSeen = Idle 'lowend, a la vista'
$cover = Cover; $lowCovered = Idle 'lowend, tapado'; [V]::Close($cover)

# --- Como shell ---
$shellStart = StartLightDesktop -Shell; Start-Sleep -Seconds 8
$cover = Cover; $shell = Idle 'shell, tapado'; [V]::Close($cover)
$rows | Select-Object caso, despertares, cpu, barra, fondo, mb, reservado | Format-Table -AutoSize | Out-String | Write-Host
Finish
