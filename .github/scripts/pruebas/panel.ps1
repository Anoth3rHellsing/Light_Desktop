# El panel rápido: se abre desde el reloj cuando LightDesktop es el shell, pegado a la barra, toma
# el teclado mientras está abierto y lo devuelve al cerrarse. Con Explorer, el reloj sigue siendo suyo.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Diagnostics; using System.Runtime.InteropServices;
public static class P {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr h, out IntPtr text);
    delegate bool Each(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
    // Ventanas nuestras a la vista que no son ninguna de las conocidas (todas llevan título).
    public static int Blank() {
        int found = 0; var ours = new System.Collections.Generic.HashSet<int>();
        foreach (Process p in Process.GetProcessesByName("LightDesktop")) ours.Add(p.Id);
        EnumWindows((h, l) => {
            int pid; GetWindowThreadProcessId(h, out pid); if (!ours.Contains(pid) || !IsWindowVisible(h)) return true;
            var t = new System.Text.StringBuilder(200); GetWindowTextW(h, t, 200); var c = new System.Text.StringBuilder(200); GetClassNameW(h, c, 200);
            if (c.ToString() == "Window Class" && !t.ToString().StartsWith("LightDesktop ")) found++;
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static int[] Rect(IntPtr h) { RECT r; GetWindowRect(h, out r); return new int[] { r.L, r.T, r.R, r.B }; }
    // Hilos de LightDesktop con ese nombre.
    public static int Threads(string name) {
        int found = 0;
        foreach (Process p in Process.GetProcessesByName("LightDesktop")) foreach (ProcessThread t in p.Threads) {
            IntPtr h = OpenThread(0x0800, false, (uint)t.Id), text = IntPtr.Zero; if (h == IntPtr.Zero) continue;
            if (GetThreadDescription(h, out text) >= 0 && Marshal.PtrToStringUni(text) == name) found++;
            CloseHandle(h);
        }
        return found;
    }
}
"@
$panel = 'LightDesktop Panel'; $clock = @(1873, 22)
function Open() { return [T]::Seen($panel) }
function Front([string]$title) { return (WaitFor { [T]::GetForegroundWindow() -eq [T]::ByTitle($title) } 5) }
function Panel() { (State).shell.panel }
function OpenPanel() {
    [void][T]::SetForegroundWindow([T]::ByTitle('Ventana de prueba')); Start-Sleep -Milliseconds 500
    # Entrando por otro píxel: si el ratón vuelve justo a donde salió, winit no avisa y el clic se pierde.
    [T]::Move($clock[0] - 4, $clock[1]); [T]::Click($clock[0], $clock[1])
    $shown = WaitFor { Open } 10; $front = Front $panel; Start-Sleep -Milliseconds 700
    return ($shown -and $front -and (Open))
}
# Cerrado de verdad, y sin volver a abrirse solo.
function Closed() { $gone = WaitFor { -not (Open) } 6; Start-Sleep -Milliseconds 1200; return ($gone -and -not (Open) -and $null -eq (Panel).monitor) }

$app = BuildApp 'Ventana' 'using System.Windows.Forms; static class V { [System.STAThread] static void Main() { Application.Run(new Form { Text = "Ventana de prueba", StartPosition = FormStartPosition.Manual, Left = 200, Top = 200, Width = 800, Height = 500 }); } }'
$window = Start-Process $app -PassThru; Start-Sleep -Seconds 2
# En la máquina de pruebas el servicio de sonido suele estar parado.
Start-Service Audiosrv -ErrorAction SilentlyContinue

# --- Con Explorer: el reloj sigue abriendo lo de Windows ---
StartLightDesktop
[T]::Click($clock[0], $clock[1]); Start-Sleep -Seconds 3
Check 'panel-explorer-lo-suyo' (-not (Open) -and $null -eq (Panel).monitor) 'el reloj no abre el nuestro'
Shot 'panel-explorer'
[T]::Tap(0x1B)

# --- Como shell ---
StartLightDesktop -Shell
Check 'panel-se-abre' (OpenPanel) ("con el teclado; {0}" -f ((Panel) | ConvertTo-Json -Compress))
$r = [P]::Rect([T]::ByTitle($panel)); $bar = [P]::Rect([T]::ByTitle('LightDesktop Bar'))
Check 'panel-pegado-a-la-barra' ($r[1] -ge $bar[3] -and $r[1] -le $bar[3] + 10 -and $r[2] -le 1920 -and $r[2] -ge 1900 -and $r[3] -le 1080 -and $r[3] - $r[1] -gt 300) "panel $($r -join ',') · barra $($bar -join ',')"
$read = WaitFor { (Panel).network } 10
Start-Sleep -Seconds 4
Check 'panel-lee-la-red' $read ((State).shell | Select-Object quick, panel | ConvertTo-Json -Compress -Depth 4)
Check 'panel-un-hilo-abierto' ([P]::Threads('ld-panel') -eq 1) "$([P]::Threads('ld-panel'))"
Shot 'panel-abierto'

# Volumen: lo que dice /api/state lo vuelve a leer de Windows cuatro veces por segundo.
$volume = (State).shell.quick.volume
if ($null -eq $volume) { Dato 'panel-volumen' 'esta máquina no tiene salida de sonido: sin comprobar' } else {
    # La barra va de x=58 a x=278 dentro del panel; se pulsa a un cuarto y luego a tres.
    $rows = $r[1] + 313
    foreach ($to in 25, 75) { [T]::Click($r[0] + 58 + [int](220 * $to / 100), $rows); Start-Sleep -Milliseconds 1500; $now = (State).shell.quick.volume.percent; Check "panel-volumen-$to" ([math]::Abs($now - $to) -le 2) "Windows: $now" }
}

# Teclado: dos meses adelante; Escape lo cierra y el foco vuelve a la ventana de antes.
[T]::Tap(0x22); [T]::Tap(0x22); 1..5 | ForEach-Object { [T]::Tap(0x09) }; Start-Sleep -Milliseconds 700; Shot 'panel-teclado'
[T]::Tap(0x1B)
$closed = Closed
Check 'panel-escape' ($closed -and (Front 'Ventana de prueba')) "cerrado: $closed · $((Panel).closed)"
Check 'panel-cerrado-no-lee' ([P]::Threads('ld-panel') -eq 0) "$([P]::Threads('ld-panel')) hilos"

# El mismo botón lo cierra, y no lo reabre.
$opened = OpenPanel; [T]::Click($clock[0], $clock[1]); $closed = Closed
Check 'panel-segundo-clic' ($opened -and $closed -and (Front 'Ventana de prueba')) "abierto: $opened, cerrado: $closed · $((Panel).closed)"

# Clic fuera: en otra ventana, en el escritorio y en otra parte de la barra.
foreach ($place in @(@('ventana', 500, 450), @('escritorio', 1200, 900), @('barra', 900, 22))) {
    $opened = OpenPanel; [T]::Click($place[1], $place[2]); $closed = Closed
    Check "panel-clic-en-$($place[0])" ($opened -and $closed -and (Front 'Ventana de prueba')) "abierto: $opened, cerrado: $closed · $((Panel).closed)"
}

# Una y otra vez: el fallo que hubo aquí (el reloj no respondía tras cerrarlo) salía solo a veces.
$bad = 0; $blank = [P]::Blank()
foreach ($n in 1..10) {
    if (-not (OpenPanel)) { $bad++ }
    [T]::Click(1200, 900)
    foreach ($wait in 1..12) { $blank = [math]::Max($blank, [P]::Blank()); Start-Sleep -Milliseconds 100 }
    if (Open) { $bad++; [T]::Tap(0x1B); Start-Sleep -Seconds 1 }
}
Check 'panel-diez-veces' ($bad -eq 0) "$bad fallos"
Check 'panel-sin-ventanas-en-blanco' ($blank -eq 0) "$blank a la vez"

# La fila de la red abre las conexiones de Windows y aparta el panel.
$opened = OpenPanel
[T]::Click($r[0] + 150, $r[3] - 16 - 24); $closed = Closed
$connections = WaitFor { [T]::ByClass('CabinetWClass') -ne [IntPtr]::Zero } 15; Start-Sleep -Seconds 1; Shot 'panel-red'
Check 'panel-abre-la-red' ($opened -and $closed -and $connections) "abierto: $opened, cerrado: $closed, conexiones: $connections"
Stop-Process -Id $window.Id -Force -ErrorAction SilentlyContinue
Finish
