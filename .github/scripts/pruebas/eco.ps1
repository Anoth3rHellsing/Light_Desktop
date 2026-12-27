# Frenar los programas de fondo mientras se juega: quién cede y quién no, cuánto gana el juego, y que
# todo vuelva a como estaba al cambiar de ventana, al cerrar el juego y tras una caída.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
. (Join-Path $PSScriptRoot '..\virtuales.ps1')
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class E {
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int id);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll")] static extern uint GetPriorityClass(IntPtr h);
    [DllImport("kernel32.dll")] static extern bool GetProcessInformation(IntPtr h, int what, uint[] value, int size);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int how);
    // Clase de prioridad en hexadecimal (20 normal, 4000 baja) y las máscaras del consumo.
    public static string Of(int pid) {
        IntPtr h = OpenProcess(0x1000, false, pid); if (h == IntPtr.Zero) return "";
        var power = new uint[] { 1, 0, 0 }; uint priority = GetPriorityClass(h); bool known = GetProcessInformation(h, 4, power, 12); CloseHandle(h);
        return priority.ToString("x") + " " + (known ? power[1] + "/" + power[2] : "?");
    }
}
"@
$plain = '20 0/0'; $slow = '4000 1/1'
$steps = Join-Path $Out 'avance.txt'; $order = Join-Path $Out 'abre.txt'
# Con este nombre LightDesktop lo reconoce como juego. Un hilo no para de hacer cuentas y apunta cuántas lleva.
$game = BuildApp 'League of Legends' @'
using System; using System.Diagnostics; using System.IO; using System.Threading; using System.Windows.Forms; using System.Drawing;
static class P {
    static double x;
    [STAThread] static void Main(string[] a) {
        var t = new Thread(() => { var c = Stopwatch.StartNew(); long n = 0, next = 100; while (true) {
            for (int i = 0; i < 20000; i++) x = Math.Sqrt(x + i);
            n++; if (c.ElapsedMilliseconds >= next) { try { File.WriteAllText(a[0], n + " " + c.ElapsedMilliseconds); } catch { } next = c.ElapsedMilliseconds + 100; }
        } });
        t.IsBackground = true; t.Start();
        Application.Run(new Form { Text = "Juego de prueba", FormBorderStyle = FormBorderStyle.None, StartPosition = FormStartPosition.Manual, Bounds = Screen.PrimaryScreen.Bounds, BackColor = Color.DarkSlateBlue });
    }
}
'@
$idle = 'using System.Windows.Forms; static class P { [System.STAThread] static void Main() { Application.Run(new Form { Text = "NOMBRE", WindowState = FormWindowState.Minimized }); } }'
$child = BuildApp 'Hijo' ($idle -replace 'NOMBRE', 'Hijo'); $guard = BuildApp 'vgtray' ($idle -replace 'NOMBRE', 'Antitrampas')
# Se come el procesador y, cuando se le pide, abre otro.
$busy = BuildApp 'Fondo' @'
using System; using System.Diagnostics; using System.IO; using System.Threading; using System.Windows.Forms;
static class P {
    static double x;
    [STAThread] static void Main(string[] a) {
        for (int k = 0; k < Environment.ProcessorCount * 2; k++) { var t = new Thread(() => { while (true) for (int i = 0; i < 20000; i++) x = Math.Sqrt(x + i); }); t.IsBackground = true; t.Start(); }
        var timer = new System.Windows.Forms.Timer { Interval = 200 };
        timer.Tick += (s, e) => { if (File.Exists(a[0])) { File.Delete(a[0]); Process.Start(new ProcessStartInfo(a[1]) { UseShellExecute = false }); } };
        timer.Start();
        Application.Run(new Form { Text = "Fondo", WindowState = FormWindowState.Minimized });
    }
}
'@
$tone = BuildApp 'tono' @'
using System; using System.IO; using System.Media; using System.Windows.Forms;
static class P {
    [STAThread] static void Main() {
        const int rate = 44100; var data = new MemoryStream(); var w = new BinaryWriter(data);
        w.Write(new[] { 'R', 'I', 'F', 'F' }); w.Write(36 + rate * 2); w.Write(new[] { 'W', 'A', 'V', 'E', 'f', 'm', 't', ' ' }); w.Write(16); w.Write((short)1); w.Write((short)1);
        w.Write(rate); w.Write(rate * 2); w.Write((short)2); w.Write((short)16); w.Write(new[] { 'd', 'a', 't', 'a' }); w.Write(rate * 2);
        for (int i = 0; i < rate; i++) w.Write((short)(6000 * Math.Sin(i * 2 * Math.PI * 440 / rate)));
        data.Position = 0; new SoundPlayer(data).PlayLooping();
        Application.Run(new Form { Text = "tono", WindowState = FormWindowState.Minimized });
    }
}
'@
$mine = @()
function Launch([string]$path, [string[]]$with = @()) { $p = if ($with) { Start-Process $path -ArgumentList $with -PassThru } else { Start-Process $path -PassThru }; $script:mine += $p; $p }
function Play() { $p = Launch $game @("`"$steps`""); [void](WaitFor { [T]::Seen('Juego de prueba') } 10); [void][T]::SetForegroundWindow([T]::ByTitle('Juego de prueba')); $p }
function Stop-Game($p) { Stop-Process -Id $p.Id -Force; [void]$p.WaitForExit(5000) }
function Reading() { for ($i = 0; $i -lt 40; $i++) { try { $n, $ms = (Get-Content $steps -Raw -ErrorAction Stop).Trim() -split ' '; if ($ms) { return @([double]$n, [double]$ms) } } catch { }; Start-Sleep -Milliseconds 20 } }
# Cuentas por segundo del juego.
function Pace([int]$seconds = 10) { $a = Reading; Start-Sleep -Seconds $seconds; $b = Reading; [math]::Round(1000 * ($b[0] - $a[0]) / ($b[1] - $a[1])) }
function Eco() { (State).system.eco }
try {
    $sound = $false
    try { $sound = AddSoundCard } catch { Dato 'instalación' "$_" }
    $f = Launch $busy @("`"$order`"", "`"$child`""); $v = Launch $guard
    $t = if ($sound) { Launch $tone }

    # --- Apagado, como viene ---
    StartLightDesktop @{ performance = @{ brake_background = $false } }
    $g = Play
    Check 'reconoce el juego' (WaitFor { (State).system.game.foreground } 15) "$((State).system.game | ConvertTo-Json -Compress)"
    Start-Sleep -Seconds 10
    Check 'apagado no toca a nadie' ([E]::Of($f.Id) -eq $plain -and [E]::Of($g.Id) -eq $plain) "fondo $([E]::Of($f.Id)), juego $([E]::Of($g.Id))"
    $before = Pace
    Stop-Game $g

    # --- Encendido ---
    StartLightDesktop @{ performance = @{ brake_background = $true } }
    Start-Sleep -Seconds 8
    Check 'sin juego no frena' ([E]::Of($f.Id) -eq $plain) ([E]::Of($f.Id))
    $clock = [Diagnostics.Stopwatch]::StartNew(); $g = Play
    Check 'frena lo de fondo' (WaitFor { [E]::Of($f.Id) -eq $slow } 25) "$([E]::Of($f.Id)) a los $([int]$clock.Elapsed.TotalSeconds) s"
    $ld = Get-Process LightDesktop | Sort-Object WorkingSet64 -Descending | Select-Object -First 1
    Check 'ni el juego, ni el antitrampas, ni LightDesktop' ([E]::Of($g.Id) -eq $plain -and [E]::Of($v.Id) -eq $plain -and [E]::Of($ld.Id) -eq $plain) "$([E]::Of($g.Id)) · $([E]::Of($v.Id)) · $([E]::Of($ld.Id))"
    if ($t) { Check 'ni lo que suena' ([E]::Of($t.Id) -eq $plain) ([E]::Of($t.Id)) } else { Dato 'sin tarjeta de sonido' 'hoy no se prueba lo que suena' }
    $eco = Eco; Dato 'frenados' $eco.last
    Check 'lo cuenta' ($eco.on -and $eco.last.now -and $eco.last.programs -contains 'Fondo' -and $eco.last.programs -notcontains 'tono') "$($eco.last.processes) procesos"
    $after = Pace
    Check 'el juego va más deprisa' ($after -gt $before * 1.15) "de $before a $after cuentas por segundo ($([math]::Round($after / [math]::Max($before, 1), 2)) veces), con $([Environment]::ProcessorCount) núcleos y $([Environment]::ProcessorCount * 2) hilos de fondo"
    Shot 'jugando'

    # Uno que nace de otro frenado.
    Set-Content $order 'abre'; [void](WaitFor { Get-Process Hijo -ErrorAction SilentlyContinue } 15)
    $h = Get-Process Hijo -ErrorAction SilentlyContinue | Select-Object -First 1
    Dato 'recién nacido de uno frenado' "$(if ($h) { [E]::Of($h.Id) } else { 'no ha salido' })"

    # --- Cambiar de ventana y volver ---
    $w = [T]::ByTitle('Juego de prueba')
    $clock.Restart(); [void][E]::ShowWindow($w, 6)
    $free = WaitFor { [E]::Of($f.Id) -eq $plain } 10; $ms = [int]$clock.ElapsedMilliseconds
    Check 'al cambiar de ventana, suelta' ($free -and $ms -lt 6000) "$([E]::Of($f.Id)) en $ms ms"
    Check 'y lo que nació frenado' ($h -and (WaitFor { [E]::Of($h.Id) -eq $plain } 3)) "$(if ($h) { [E]::Of($h.Id) })"
    [void][E]::ShowWindow($w, 9); [void][T]::SetForegroundWindow($w)
    Check 'al volver, frena otra vez' (WaitFor { [E]::Of($f.Id) -eq $slow } 25) ([E]::Of($f.Id))

    # --- Una caída con todo frenado ---
    CloseLightDesktop
    $file = Join-Path $env:LIGHTDESKTOP_DATA_DIR 'eco.json'
    Check 'tras una caída queda apuntado' ([E]::Of($f.Id) -eq $slow -and (Test-Path $file)) "$([E]::Of($f.Id))"
    Stop-Game $g
    StartLightDesktop @{ performance = @{ brake_background = $true } }
    $ld = Get-Process LightDesktop | Sort-Object WorkingSet64 -Descending | Select-Object -First 1
    Check 'y al volver lo arregla' ((WaitFor { [E]::Of($f.Id) -eq $plain } 10) -and -not (Test-Path $file)) "fondo $([E]::Of($f.Id))"
    Check 'LightDesktop no se queda lento' ([E]::Of($ld.Id) -eq $plain) ([E]::Of($ld.Id))

    # --- Cerrar LightDesktop con el juego delante ---
    $g = Play
    [void](WaitFor { [E]::Of($f.Id) -eq $slow } 25); $was = [E]::Of($f.Id)
    & taskkill.exe /im LightDesktop.exe 2>&1 | Out-Null
    $gone = WaitFor { -not (Get-Process LightDesktop -ErrorAction SilentlyContinue) } 10
    if ($gone) { Check 'al cerrar LightDesktop, suelta' ($was -eq $slow -and [E]::Of($f.Id) -eq $plain) "de $was a $([E]::Of($f.Id))" } else { Dato 'cerrar por las buenas' 'no se ha dejado: no se prueba' }
    Stop-Game $g
} catch { Broken $_ }
$mine | ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
Get-Process Hijo -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
CloseLightDesktop
RemoveSoundCard
Finish
