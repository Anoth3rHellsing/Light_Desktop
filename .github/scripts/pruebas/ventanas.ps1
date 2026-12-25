# LightDesktop en reposo: cuántas veces por segundo despierta cada hilo y cuánto procesador gasta,
# con el escritorio a la vista, tapado y con un juego; y que por despertar menos no se entere más
# tarde de nada: ventanas que se abren y se cierran, avalanchas de títulos y ventanas que tapan la barra.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
$seconds = 10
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
    static Dictionary<long, string> names = new Dictionary<long, string>();
    static string NameOf(int pid, int id) {
        string name; long key = ((long)pid << 32) | (uint)id; if (names.TryGetValue(key, out name)) return name;
        name = ""; IntPtr h = OpenThread(0x0840, false, id);
        if (h != IntPtr.Zero) {
            IntPtr text; if (GetThreadDescription(h, out text) >= 0) { name = Marshal.PtrToStringUni(text); LocalFree(text); }
            if (String.IsNullOrEmpty(name)) {
                IntPtr start; NtQueryInformationThread(h, 9, out start, IntPtr.Size, IntPtr.Zero);
                foreach (ProcessModule m in Process.GetProcessById(pid).Modules) { long d = start.ToInt64() - m.BaseAddress.ToInt64(); if (d >= 0 && d < m.ModuleMemorySize) name = "(" + m.ModuleName + ")"; }
            }
            CloseHandle(h);
        }
        return names[key] = name;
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
    [DllImport("user32.dll")] static extern int SetWindowLongW(IntPtr h, int index, int value);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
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
    // Cambia los estilos sin SetWindowPos detrás: Windows no avisa a nadie.
    public static void Styles(IntPtr h, int ex) { Do(() => SetWindowLongW(h, -20, ex)); }
    // Una aplicación que mueve el ratón ella misma, como hacen muchos juegos.
    public static void Cursor(int ms, int each) { Do(() => { var c = Stopwatch.StartNew(); int i = 0; while (c.ElapsedMilliseconds < ms) { i++; SetCursorPos(900 + i % 9, 600 + i % 7); MSG m; while (PeekMessageW(out m, IntPtr.Zero, 0, 0, 1)) DispatchMessageW(ref m); Thread.Sleep(each); } }); }
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    public static int Wide(IntPtr h) { RECT r; GetWindowRect(h, out r); return r.R - r.L; }
    public static bool Visible(IntPtr h) { return IsWindowVisible(h); }
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
    public static void Push(int x, int y) { SetCursorPos(x, y); mouse_event(1, 1, 0, 0, UIntPtr.Zero); mouse_event(1, -1, 0, 0, UIntPtr.Zero); }
    [StructLayout(LayoutKind.Sequential)] struct CI { public int Size, Flags; public IntPtr Cursor; public int X, Y; }
    [DllImport("user32.dll")] static extern bool GetCursorInfo(ref CI c);
    public static string Mouse() { var c = new CI { Size = Marshal.SizeOf(typeof(CI)) }; GetCursorInfo(ref c); return (c.Flags & 1) != 0 ? "a la vista" : "oculto"; }
    // Milisegundos hasta que la ventana se ve.
    public static double Until(string title, int limit) { var c = Stopwatch.StartNew(); while (c.ElapsedMilliseconds < limit) { IntPtr h = FindWindowW(null, title); if (h != IntPtr.Zero && IsWindowVisible(h)) return c.Elapsed.TotalMilliseconds; Thread.Sleep(1); } return -1; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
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

# --- Lo que cuesta cada repaso ---
$file = Join-Path $Out 'coste.json'; Start-Process $Exe -ArgumentList '--bench' -RedirectStandardOutput $file -Wait -WindowStyle Hidden
try { $cost = (Get-Content $file -Raw | ConvertFrom-Json); Dato 'coste de cada repaso (ms)' ([ordered]@{ ventanas = $cost.windows_open; repaso = $cost.each.window_snapshot; barra = $cost.each.bar_on_top_check; raton = $cost.each.bar_reveal_check; cifras = $cost.each.cpu_and_memory; red = $cost.each.network }) } catch { Write-Host "sin --bench: $_" }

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
foreach ($i in 1..6) {
    $n = Count; $opened += Took { $script:win = [V]::Open("Ventana $i", 0, 300, 300, 500, 300, 1) } { (Count) -gt $n }
    Start-Sleep -Milliseconds (300 + 37 * $i); $n = Count; $hidden += Took { [V]::Show($win, 0) } { (Count) -lt $n }
    [V]::Show($win, 4); [void](WaitFor { (Count) -ge $n } 4); Start-Sleep -Milliseconds (300 + 29 * $i)
    $n = Count; $closed += Took { [V]::Close($win) } { (Count) -lt $n }; Start-Sleep -Milliseconds 200
}
# Una que cambia de estilo sin que Windows avise a nadie: la recoge el repaso de respaldo.
$win = [V]::Open('Mudable', 0, 300, 300, 500, 300, 1); Start-Sleep -Seconds 2; $n = Count
$clock = [Diagnostics.Stopwatch]::StartNew(); [V]::Styles($win, 0x80); $told = WaitFor { (Count) -lt $n } 8
Check 'cambio de estilo sin aviso' ($told -and $clock.ElapsedMilliseconds -lt 6000) "$($clock.ElapsedMilliseconds) ms"; [V]::Close($win)
Dato 'ventana nueva' (Figures $opened); Dato 'ventana escondida' (Figures $hidden); Dato 'ventana cerrada' (Figures $closed)

# --- Una avalancha de títulos: 60 por segundo ---
$win = [V]::Open('Títulos', 0, 300, 300, 500, 300, 1); Start-Sleep -Seconds 2
$p = Mine; $before = State; $a = [Hilos]::Read($p.Id); $clock = [Diagnostics.Stopwatch]::StartNew(); $sent = 0
while ($clock.ElapsedMilliseconds -lt 10000) { [V]::Title($win, "Título $sent"); $sent++; while ($clock.ElapsedMilliseconds -lt $sent * 1000 / 60) { Start-Sleep -Milliseconds 2 } }
$b = [Hilos]::Read($p.Id); $after = State; $threads = [Hilos]::Between($a, $b)
$shellMs = ($threads | Where-Object Name -eq 'ld-shell').Ms / 10
Dato 'avalancha de títulos' ("{0} títulos en 10 s: hilo de ventanas {1:n1} despertares/s y {2:n2} ms/s; barra {3} dibujos" -f $sent, (($threads | Where-Object Name -eq 'ld-shell').Wakes / 10), $shellMs, ($after.ui.frames - $before.ui.frames))
Check 'los títulos no cuestan un repaso cada uno' ($shellMs -lt 20 -and ($threads | Where-Object Name -eq 'ld-shell').Wakes / 10 -le 12 -and $after.ui.frames - $before.ui.frames -le 80)

# --- Una aplicación que mueve el ratón sin parar ---
$a = [Hilos]::Read($p.Id); $n = (State).shell.watch; [V]::Cursor(5000, 4); $b = [Hilos]::Read($p.Id); $m = (State).shell.watch
$t = [Hilos]::Between($a, $b) | Where-Object Name -eq 'ld-shell'
Dato 'ratón movido por la aplicación de delante' ("hilo de ventanas {0:n1} despertares/s y {1:n2} ms/s; {2} repasos; avisos {3}" -f ($t.Wakes / 5), ($t.Ms / 5), ($m.passes - $n.passes), ($m.notices[2] - $n.notices[2]))
[V]::Close($win)

# --- Un juego se reconoce en cuanto sale ---
$game = BuildApp 'VALORANT-Win64-Shipping' 'using System.Windows.Forms; using System.Drawing; static class P { [System.STAThread] static void Main() { var f = new Form { Text = "Juego de prueba", FormBorderStyle = FormBorderStyle.None, StartPosition = FormStartPosition.Manual, Bounds = Screen.PrimaryScreen.Bounds, BackColor = Color.DarkSlateBlue }; f.Shown += (s, e) => f.Activate(); Application.Run(f); } }'
$found = @(); $gone = @()
foreach ($i in 1..4) {
    $g = Start-Process $game -PassThru; [void][V]::Until('Juego de prueba', 15000)
    $found += Took {} { (State).system.game.foreground -eq $true }; Start-Sleep -Milliseconds (900 + 57 * $i)
    $gone += Took { Stop-Process -Id $g.Id -Force } { $null -eq (State).system.game }; Start-Sleep -Milliseconds (700 + 41 * $i)
}
Dato 'juego reconocido' (Figures $found); Dato 'juego cerrado' (Figures $gone)
Check 'el juego se reconoce al momento' (@($found | Where-Object { $_ -gt 500 }).Count -eq 0) (Figures $found)

# --- La barra que aparece con el ratón ---
$bar = [T]::ByTitle('LightDesktop Bar'); $g = Start-Process $game -PassThru; [void][V]::Until('Juego de prueba', 15000); Start-Sleep -Seconds 2; $cover = [T]::ByTitle('Juego de prueba'); $shown = @(); $left = @()
foreach ($i in 1..5) {
    [V]::Push(960, 700); [void](WaitFor { -not [V]::Above($bar, $cover) } 5); Start-Sleep -Milliseconds (600 + 43 * $i)
    $mouse = [V]::Mouse(); $shown += Took { [V]::Push(960, 0) } { [V]::Above($bar, $cover) }
    $left += Took { [V]::Push(960, 700) } { -not [V]::Above($bar, $cover) }
}
Dato 'puntero' $mouse; Dato 'barra al tocar el borde' (Figures $shown); Dato 'barra recogida' (Figures $left)
Check 'la barra sale al tocar el borde' (@($shown | Where-Object { $_ -gt 900 }).Count -eq 0) (Figures $shown)
Stop-Process -Id $g.Id -Force; [T]::Move(960, 700)

# --- Explorer se reinicia: su barra vuelve a esconderse y la nuestra a su sitio ---
Get-Process explorer -ErrorAction SilentlyContinue | Stop-Process -Force; $clock = [Diagnostics.Stopwatch]::StartNew()
if (-not (WaitFor { [T]::ByClass('Shell_TrayWnd') -ne [IntPtr]::Zero } 6)) { Start-Process (Join-Path $env:WINDIR 'explorer.exe') }
$native = { $h = [T]::ByClass('Shell_TrayWnd'); $h -ne [IntPtr]::Zero -and [V]::Visible($h) }
[void](WaitFor $native 20); $clock.Restart(); $hiddenAgain = WaitFor { -not (& $native) -and [T]::ByClass('Shell_TrayWnd') -ne [IntPtr]::Zero } 20
Check 'Explorer reiniciado: su barra se esconde' $hiddenAgain "$($clock.ElapsedMilliseconds) ms"
Start-Sleep -Seconds 6; $area = (State).shell.work_areas[0]
Check 'Explorer reiniciado: el hueco de la barra sigue' ($area[1] -gt 0 -and $area[1] -lt 80) ($area -join ', ')

# --- La pantalla cambia de tamaño ---
$took = Took { Set-DisplayResolution -Width 1280 -Height 720 -Force | Out-Null } { [V]::Wide([T]::ByTitle('LightDesktop Bar')) -eq 1280 }
$back = Took { Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null } { [V]::Wide([T]::ByTitle('LightDesktop Bar')) -eq 1920 }
Check 'la barra sigue a la pantalla' ($took -lt 3500 -and $back -lt 3500) "$took ms al encoger y $back ms al volver (cuenta lo que tarda Windows)"

# --- La barra, siempre encima ---
Start-Timed @{ bar = @{ on_fullscreen = 'on_top' } } 'siempre encima'
$bar = [T]::ByTitle('LightDesktop Bar')
function Attack([string]$name, [scriptblock]$prepare, [scriptblock]$attack) {
    $times = @()
    foreach ($i in 1..4) {
        $script:win = & $prepare; Start-Sleep -Milliseconds (900 + 43 * $i)
        $times += [math]::Round([V]::Back($bar, $win, 4000, [Action]$attack)); [V]::Close($win); Start-Sleep -Milliseconds (500 + 31 * $i)
    }
    Dato "barra tapada: $name" (Figures $times)
    # Una de cuatro puede pillar a la máquina dibujando el fondo con el procesador (se han visto 424 ms).
    # Si solo volviera con el repaso de cada pocos segundos, tardarían más todas.
    $late = @($times | Where-Object { $_ -lt 0 -or $_ -gt 400 }); $lost = @($times | Where-Object { $_ -lt 0 -or $_ -gt 1000 })
    Check "la barra vuelve: $name" ($late.Count -le 1 -and $lost.Count -eq 0) (Figures $times)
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
$cover = Cover
# Un aviso de otro programa a todas las ventanas (Windows actualizándose, por ejemplo) las despierta a
# todas: una racha no se repite, y un gasto nuestro sale siempre.
foreach ($try in 1..3) { $lowCovered = Idle 'lowend, tapado'; if ($lowCovered.despertares -le 4) { break } }
[V]::Close($cover)

# --- Como shell ---
$shellStart = StartLightDesktop -Shell; Start-Sleep -Seconds 8
$cover = Cover; $shell = Idle 'shell, tapado'; [V]::Close($cover)
$s = (State).shell; Check 'como shell, Windows avisa de la red' (($s.watch.quick -band 32) -ne 0) "avisa de $($s.watch.quick) (16 sonido, 32 red); $($s.quick | ConvertTo-Json -Compress)"
# --- Lo prometido: en reposo nadie despierta para mirar si hay algo que hacer ---
foreach ($r in $rows) {
    foreach ($limit in @(@('ld-apps', 0.2), @('ld-mcp', 0.4), @('ld-health', 0.2), @('ld-shell', $(if ($r.caso -match '^(normal|shell), tapado') { 12 } else { 2.5 })))) {
        $w = WakesOf $r $limit[0]; Check "$($r.caso): $($limit[0]) duerme" ($w -le $limit[1]) "$w despertares/s"
    }
}
Check 'LowEnd tapado, casi parado' ($lowCovered.despertares -le 4 -and $lowCovered.barra -le 1) "$($lowCovered.despertares) despertares/s"
$rows | Select-Object caso, despertares, cpu, barra, fondo, mb, reservado | Format-Table -AutoSize | Out-String | Write-Host
Finish
