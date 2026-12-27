# El modo shell por los bordes: probarlo sin tocar el registro, barras acopladas de otros
# programas, cambio de resolución, fin de la sesión y vuelta a Explorer.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class S {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr GetShellWindow();
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int n);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint ms, out IntPtr r);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    public static string Exe(IntPtr h) { uint pid; GetWindowThreadProcessId(h, out pid); try { return System.Diagnostics.Process.GetProcessById((int)pid).ProcessName; } catch { return ""; } }
    public static string Shell() { IntPtr h = GetShellWindow(); return h == IntPtr.Zero ? "" : Exe(h); }
    public static string Rect(IntPtr h) { RECT r; GetWindowRect(h, out r); return r.L + "," + r.T + "," + r.R + "," + r.B; }
    // Contesta «respuesta en N ms», o -1 si no llega a tiempo.
    public static string Ask(IntPtr h, uint m, int w, int l) {
        IntPtr r; var c = System.Diagnostics.Stopwatch.StartNew();
        return SendMessageTimeoutW(h, m, (IntPtr)w, (IntPtr)l, 2, 5000, out r) == IntPtr.Zero ? "-1" : r + " en " + c.ElapsedMilliseconds + " ms";
    }
    public static List<string> Seen() {
        var list = new List<string>();
        EnumWindows((h, l) => {
            int cloak = 0; DwmGetWindowAttribute(h, 14, out cloak, 4); RECT r; GetWindowRect(h, out r);
            var c = new StringBuilder(256); var t = new StringBuilder(256); GetClassNameW(h, c, 256); GetWindowTextW(h, t, 256);
            if (IsWindowVisible(h) && cloak == 0 && r.R - r.L > 1 && r.B - r.T > 1) list.Add(Exe(h) + " | " + c + " | " + t);
            return true;
        }, IntPtr.Zero);
        return list;
    }
    public static void Chord(params byte[] keys) {
        foreach (byte k in keys) { keybd_event(k, 0, 0, UIntPtr.Zero); Thread.Sleep(50); }
        Array.Reverse(keys);
        foreach (byte k in keys) { keybd_event(k, 0, 2, UIntPtr.Zero); Thread.Sleep(50); }
    }
}
"@
# Un programa con una barra acoplada de las de siempre: pide sitio, lo toma y lo vuelve a pedir
# cuando le avisan. Apunta todo en un fichero.
$source = @'
using System; using System.Drawing; using System.IO; using System.Runtime.InteropServices; using System.Windows.Forms;
class Dock : Form {
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] struct ABD { public int cb; public IntPtr hWnd; public int msg; public int edge; public RECT rc; public IntPtr lParam; }
    [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(int m, ref ABD d);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int RegisterWindowMessageW(string s);
    static string log; int edge, thick; int buttonCreated = RegisterWindowMessageW("TaskbarButtonCreated");
    static void Say(string s) { File.AppendAllText(log, s + "\r\n"); }
    ABD Data() { ABD d = new ABD(); d.cb = Marshal.SizeOf(typeof(ABD)); d.hWnd = Handle; d.msg = 0x8010; d.edge = edge; return d; }
    static string Show(RECT r) { return r.L + "," + r.T + "," + r.R + "," + r.B; }
    void Place() {
        ABD d = Data(); Rectangle s = Screen.PrimaryScreen.Bounds;
        d.rc.L = s.Left; d.rc.T = s.Top; d.rc.R = s.Right; d.rc.B = s.Bottom; Fix(ref d.rc);
        SHAppBarMessage(2, ref d); Say("pregunta " + Show(d.rc));
        Fix(ref d.rc); SHAppBarMessage(3, ref d); Say("sitio " + Show(d.rc));
        Bounds = Rectangle.FromLTRB(d.rc.L, d.rc.T, d.rc.R, d.rc.B);
    }
    void Fix(ref RECT r) { if (edge == 0) r.R = r.L + thick; else if (edge == 1) r.B = r.T + thick; else if (edge == 2) r.L = r.R - thick; else r.T = r.B - thick; }
    protected override void WndProc(ref Message m) {
        if (m.Msg == 0x8010) { Say("aviso " + m.WParam + " " + m.LParam); if ((int)m.WParam == 1) Place(); }
        if (m.Msg == buttonCreated) Say("TaskbarButtonCreated");
        base.WndProc(ref m);
    }
    Dock(int edge, int thick) {
        this.edge = edge; this.thick = thick; Text = "Acoplada " + edge; StartPosition = FormStartPosition.Manual; BackColor = Color.SteelBlue;
        if (edge < 4) { FormBorderStyle = FormBorderStyle.None; ShowInTaskbar = false; TopMost = true; }
        Shown += delegate {
            if (edge > 3) { ABD t = Data(); long ok = (long)SHAppBarMessage(5, ref t); Say("barra " + ok + " " + t.edge + " " + Show(t.rc)); t = Data(); Say("estado " + SHAppBarMessage(4, ref t)); return; }
            ABD d = Data(); Say("alta " + SHAppBarMessage(0, ref d) + " bits " + IntPtr.Size * 8); Place();
        };
        FormClosed += delegate { if (edge < 4) { ABD d = Data(); SHAppBarMessage(1, ref d); Say("baja"); } };
    }
    [STAThread] static void Main(string[] a) { log = a[0]; Application.Run(new Dock(int.Parse(a[1]), int.Parse(a[2]))); }
}
'@
$app64 = BuildApp 'Acoplada' $source @('/platform:x64')
$app32 = BuildApp 'Acoplada32' $source @('/platform:x86')
function Dock([string]$exe, [int]$edge, [int]$thick) {
    $log = Join-Path $Out "acoplada-$edge.txt"; Remove-Item $log -ErrorAction SilentlyContinue
    $p = Start-Process $exe -ArgumentList "`"$log`" $edge $thick" -PassThru
    $null = WaitFor { (Test-Path $log) -and ((Get-Content $log) -match '^(sitio|estado)') } 15
    Start-Sleep -Milliseconds 700
    return $p
}
function LogOf([int]$edge) { @(Get-Content (Join-Path $Out "acoplada-$edge.txt") -ErrorAction SilentlyContinue) }
function LastPlace([int]$edge) { (LogOf $edge | Where-Object { $_ -like 'sitio *' } | Select-Object -Last 1) -replace '^sitio ', '' }
function Area() { (State).shell.work_areas[0] -join ',' }
function ShellLog() { (Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'shell.log') -Raw -ErrorAction SilentlyContinue) }

# --- Probarlo: Explorer se va por las buenas, sin tocar el registro ---
$manager = BuildApp 'Gestor' 'using System.Windows.Forms; class G { static void Main() { Application.Run(new Form { Text = "Gestor de prueba" }); } }'
@{ first_run_done = $true; motion = $false; mcp = @{ allow_launch = $true }; shell = @{ file_manager = $manager } } | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Encoding utf8
$winlogon = 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon'
$before = (Get-ItemProperty $winlogon -ErrorAction SilentlyContinue).Shell
Check 'antes manda Explorer' ([S]::Shell() -eq 'explorer') ([S]::Shell())
# El borde de arriba del primer botón de mantener pulsado: una raya larga del color de acento.
function HoldButton([int]$x, [int]$from, [int]$to) {
    $bmp = New-Object System.Drawing.Bitmap 300, ($to - $from); $g = [System.Drawing.Graphics]::FromImage($bmp)
    try {
        $g.CopyFromScreen($x, $from, 0, 0, $bmp.Size)
        for ($y = 0; $y -lt $bmp.Height; $y++) {
            $n = 0; foreach ($i in 0, 60, 120, 180, 240, 299) { $c = $bmp.GetPixel($i, $y); if ($c.G - $c.R -gt 35 -and $c.B - $c.R -gt 20) { $n++ } else { break } }
            if ($n -eq 6) { return $from + $y }
        }
    } finally { $g.Dispose(); $bmp.Dispose() }
    -1
}
# Desde Ajustes, como lo haría una persona: un clic no basta, hay que mantenerlo pulsado.
# El Director se cierra al perder el foco, y aquí cualquier ventana se lo puede quitar: se insiste.
function OpenPage() {
    foreach ($try in 1..5) {
        Invoke-RestMethod "http://127.0.0.1:$(Port)/api/open" -Method Post -Body '{"tab":"settings"}' -ContentType 'application/json' -TimeoutSec 10 | Out-Null
        if (-not (WaitFor { [T]::Seen('LightDesktop Director') } 15)) { continue }
        Start-Sleep -Seconds 2; [T]::Click(130, 440); Start-Sleep -Seconds 2
        $y = HoldButton 370 300 1000
        if ($y -gt 0) { return $y }
        Write-Host ("Intento {0}: Director a la vista {1}, delante {2}" -f $try, [T]::Seen('LightDesktop Director'), [S]::Exe([T]::GetForegroundWindow()))
    }
    -1
}
Start-Process $Exe
$null = WaitFor { [T]::Seen('LightDesktop Bar') } 40; Start-Sleep -Seconds 3
$button = OpenPage
Shot '0-ajustes'
Dato 'botón de probar' "y = $button"
[T]::Click(586, $button + 18); Start-Sleep -Seconds 3
Check 'un clic suelto no hace nada' ([S]::Shell() -eq 'explorer' -and [T]::Seen('LightDesktop Director'))
$button = if ([T]::Seen('LightDesktop Director')) { $button } else { OpenPage }
[T]::Press(586, $button + 18); $clock = [Diagnostics.Stopwatch]::StartNew()
$fired = WaitFor { (ShellLog) -match 'pedida desde Ajustes' } 12; [T]::Release()
Check 'mantenerlo pulsado sí' $fired ("{0:n1} s" -f $clock.Elapsed.TotalSeconds)
$clock.Restart()
$ok = WaitFor { [S]::Shell() -eq 'LightDesktop' } 45
Check 'probar: LightDesktop ocupa el sitio de Explorer' $ok ("{0} en {1:n1} s" -f [S]::Shell(), $clock.Elapsed.TotalSeconds)
if (-not $ok) { Dato 'shell.log' (ShellLog); Finish }
Start-Sleep -Seconds 6
Check 'Windows no vuelve a levantar Explorer' ([S]::Shell() -eq 'LightDesktop' -and -not (Get-Process explorer -ErrorAction SilentlyContinue)) "explorer: $(@(Get-Process explorer -ErrorAction SilentlyContinue).Count)"
Check 'el registro sigue igual' ((Get-ItemProperty $winlogon -ErrorAction SilentlyContinue).Shell -eq $before)
Dato 'shell.log' (ShellLog)
Shot '1-probando'

# --- Barras acopladas de otros programas ---
$own = Area; Dato 'zona solo con la barra' $own
$bar = $own.Split(',')[1]
$info = Dock $app64 4 0
Dato 'preguntas por la barra' (LogOf 4)
Check 'dónde está la barra' ((LogOf 4) -contains "barra 1 1 0,0,1920,$bar")
Check 'TaskbarButtonCreated llega a una ventana nueva' ((LogOf 4) -contains 'TaskbarButtonCreated')
$top = Dock $app64 1 30; $left = Dock $app32 0 120
Dato 'acoplada arriba' (LogOf 1); Dato 'acoplada a la izquierda (32 bits)' (LogOf 0)
Check 'arriba: debajo de la nuestra' ((LastPlace 1) -eq "0,$bar,1920,$([int]$bar + 30)") (LastPlace 1)
Check 'izquierda: entre medias' ((LastPlace 0) -eq "0,$([int]$bar + 30),120,1080") (LastPlace 0)
$both = "120,$([int]$bar + 30),1920,1080"
Check 'la zona de trabajo se recorta' (WaitFor { (Area) -eq $both } 5) (Area)
$note = Start-Process notepad -WindowStyle Maximized -PassThru; Start-Sleep -Seconds 3
Shot '2-acopladas'
Stop-Process -Id $note.Id -Force -ErrorAction SilentlyContinue

# Pantalla completa: se les avisa al entrar y al salir.
$full = Start-Process pwsh -ArgumentList '-NoProfile', '-Command', 'Add-Type -AssemblyName System.Windows.Forms; $f = [System.Windows.Forms.Form]::new(); $f.FormBorderStyle = 0; $f.BackColor = ''Black''; $f.Bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $f.StartPosition = 0; $f.Add_Shown({ $f.Activate() }); [System.Windows.Forms.Application]::Run($f)' -PassThru -WindowStyle Hidden
$told = WaitFor { (LogOf 1) -contains 'aviso 2 1' } 15
Stop-Process -Id $full.Id -Force -ErrorAction SilentlyContinue
$back = WaitFor { (LogOf 1) -contains 'aviso 2 0' } 10
Check 'avisa de la pantalla completa' ($told -and $back) "entra $told, sale $back"

# Otra resolución en caliente: todo se recoloca solo.
Set-DisplayResolution -Width 1600 -Height 900 -Force | Out-Null
$clock.Restart()
$want = "120,$([int]$bar + 30),1600,900"
$ok = WaitFor { (Area) -eq $want } 12
Check 'cambio de resolución: la zona se rehace' $ok ("{0} en {1:n1} s" -f (Area), $clock.Elapsed.TotalSeconds)
Check 'cambio de resolución: la barra ocupa el ancho' (WaitFor { [S]::Rect([T]::ByTitle('LightDesktop Bar')) -eq "0,0,1600,$bar" } 8) ([S]::Rect([T]::ByTitle('LightDesktop Bar')))
Shot '3-otra-resolucion'
Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null
Check 'vuelta a la resolución de antes' (WaitFor { (Area) -eq $both } 12) (Area)

# Una muere sin despedirse; la otra se despide.
Stop-Process -Id $top.Id -Force
Check 'muere una: devuelve su sitio' (WaitFor { (Area) -eq "120,$bar,1920,1080" } 8) (Area)
$null = [S]::Ask([T]::ByTitle('Acoplada 0'), 0x10, 0, 0)
Check 'se cierra la otra: queda como al principio' (WaitFor { (Area) -eq $own } 8) (Area)
Stop-Process -Id $info.Id, $left.Id -Force -ErrorAction SilentlyContinue

# --- Fin de la sesión ---
$session = [T]::ByTitle('LightDesktop Sesion')
$ask = [S]::Ask($session, 0x11, 0, 0); $end = [S]::Ask($session, 0x16, 1, 0)
Check 'apagado: contesta que sí en el acto' ($ask -match '^1 en (\d+) ms' -and [int]$Matches[1] -lt 200) $ask
Check 'apagado: guarda y no retrasa' ($end -match '^0 en (\d+) ms' -and [int]$Matches[1] -lt 1000 -and (ShellLog) -match 'fin de la sesión') $end

# --- Los servicios de bandeja de Windows ---
$tips = @((State).tray.icons | ForEach-Object tip)
Check 'servicios de bandeja: quitar hardware con seguridad' (WaitFor { $script:tips = @((State).tray.icons | ForEach-Object tip); $script:tips -match 'Safely Remove|hardware' } 10) ($tips -join ' | ')
Check 'servicios de bandeja: sin repetir el volumen' (-not ($tips -match 'Audio|Speakers|Volume')) ''
$process = Get-Process -Id (Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'runtime.json') -Raw | ConvertFrom-Json).pid
Dato 'memoria privada de LightDesktop (MB)' ([math]::Round($process.PrivateMemorySize64 / 1MB, 1))

# --- Aplicaciones de la Store que no se ven sin Explorer: se dice, en vez de que no pase nada ---
function Launch([string]$app) {
    $body = @{ jsonrpc = '2.0'; id = 1; method = 'tools/call'; params = @{ name = 'app_launch'; arguments = @{ app = $app } } } | ConvertTo-Json -Depth 6
    (Invoke-RestMethod "http://127.0.0.1:$(Port)/mcp" -Method Post -Body $body -ContentType 'application/json' -TimeoutSec 20).result.content[0].text
}
$null = WaitFor { -not (State).catalog.scanning } 5
Dato 'abrir Feedback Hub' (Launch 'Feedback Hub')
Check 'una app que no se ve: aviso con el motivo' (WaitFor { @((State).toasts | Where-Object { $_.title -like 'Feedback Hub*' -and $_.message -match 'Explorer' }).Count -eq 1 } 14) ((State).toasts | ConvertTo-Json -Compress)
Shot '4-app-sin-explorer'
$had = @(Get-Process explorer -ErrorAction SilentlyContinue | ForEach-Object Id)
Dato 'abrir Settings' (Launch 'Settings')
Check 'la Configuración abre el Panel de control' (WaitFor { [bool]([S]::Seen() -match 'CabinetWClass') } 12) (([S]::Seen() -match 'CabinetWClass') -join ' ')

# --- Otro gestor de archivos y programas de inicio ---
# Solo el Explorer que acaba de abrir esta prueba, nunca el que hubiera.
Get-Process explorer -ErrorAction SilentlyContinue | Where-Object { $had -notcontains $_.Id } | ForEach-Object { Stop-Process -Id $_.Id -Force }
[S]::Chord(0x5B, 0x45)
Check 'Win+E abre el gestor elegido' (WaitFor { [T]::Seen('Gestor de prueba') } 10)
Get-Process Gestor -ErrorAction SilentlyContinue | Stop-Process -Force
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'; $approved = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
Set-ItemProperty $run 'LDPrueba' 'C:\no-existe\nada.exe'
function Listed() { (& $Exe --startup-list | Out-String | ConvertFrom-Json).entries | Where-Object name -eq 'LDPrueba' }
$was = Listed
& $Exe --startup-off LDPrueba | Out-Host
$mark = (Get-ItemProperty $approved -ErrorAction SilentlyContinue).LDPrueba; $off = Listed
& $Exe --startup-on LDPrueba | Out-Host
$on = Listed
Check 'inicio: se apaga y se enciende con la marca de Windows' ($was.would_launch -and $off.disabled -and -not $off.would_launch -and $on.would_launch -and $mark.Count -eq 12 -and $mark[0] -eq 3) ("marca: " + (($mark | ForEach-Object { $_.ToString('x2') }) -join ' '))
Remove-ItemProperty $run 'LDPrueba' -ErrorAction SilentlyContinue; Remove-ItemProperty $approved 'LDPrueba' -ErrorAction SilentlyContinue

# --- Vuelta con el atajo: Explorer, y LightDesktop otra vez encima ---
[S]::Chord(0x11, 0x12, 0x10, 0x45)
Check 'el atajo devuelve Explorer' (WaitFor { [S]::Shell() -eq 'explorer' } 30) ([S]::Shell())
Check 'tras la prueba, LightDesktop encima como antes' (WaitFor { [T]::Seen('LightDesktop Bar') } 40)
Start-Sleep -Seconds 3
Shot '8-vuelta'

# --- Una caída en plena prueba la termina: Explorer, y LightDesktop encima ---
CloseLightDesktop
Start-Process $Exe -ArgumentList '--shell-try'
Check 'segunda prueba, desde la línea de órdenes' (WaitFor { [S]::Shell() -eq 'LightDesktop' } 45) ([S]::Shell())
Start-Sleep -Seconds 4
$old = (Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'runtime.json') -Raw | ConvertFrom-Json).pid
Stop-Process -Id $old -Force
Check 'caída en la prueba: vuelve Explorer' (WaitFor { [S]::Shell() -eq 'explorer' } 40) ([S]::Shell())
Check 'caída en la prueba: LightDesktop encima como antes' (WaitFor { [T]::Seen('LightDesktop Bar') -and [S]::Shell() -eq 'explorer' } 40)
Check 'caída en la prueba: el registro sigue igual' ((Get-ItemProperty $winlogon -ErrorAction SilentlyContinue).Shell -eq $before)
Dato 'shell.log' (ShellLog)
Shot '9-tras-caida'

# --- De shell a Explorer sin LightDesktop encima: la barra de Windows, como estaba ---
# Con LightDesktop cerrado a la fuerza, Explorer guarda al irse el «ocultar automáticamente» que le puso.
CloseLightDesktop
$stuck = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StuckRects3'
[void][T]::LeaveExplorer()
$gone = WaitFor { [S]::Shell() -eq '' } 20
Check 'Explorer se va con su barra escondida' ($gone -and ((Get-ItemProperty $stuck).Settings[8] -band 1) -eq 1) "guardado: $((Get-ItemProperty $stuck).Settings[8])"
Start-Process $Exe -ArgumentList '--shell'
Check 'como shell, sin ser una prueba' (WaitFor { [S]::Shell() -eq 'LightDesktop' } 45) ([S]::Shell())
Start-Sleep -Seconds 4
[S]::Chord(0x11, 0x12, 0x10, 0x45)
Check 'salida: Explorer de vuelta' (WaitFor { [S]::Shell() -eq 'explorer' } 30) ([S]::Shell())
$clock = [Diagnostics.Stopwatch]::StartNew(); $file = Join-Path $env:LIGHTDESKTOP_DATA_DIR 'taskbar_state.json'
$back = WaitFor { -not (Test-Path $file) } 35
Check 'salida: la barra de Windows no se queda escondiéndose' ($back -and -not [T]::AutoHide() -and -not (Get-Process LightDesktop -ErrorAction SilentlyContinue | Where-Object { [T]::Seen('LightDesktop Bar') })) ("{0:n1} s · ocultar automáticamente: {1}" -f $clock.Elapsed.TotalSeconds, [T]::AutoHide())
Start-Sleep -Seconds 2; Shot '10-explorer-solo'
Finish
