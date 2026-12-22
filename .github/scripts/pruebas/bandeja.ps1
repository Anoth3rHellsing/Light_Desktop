# La bandeja propia, con Explorer debajo: un icono recién puesto tiene que llegar siempre, no casi siempre.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Diagnostics; using System.Runtime.InteropServices; using System.Threading;
public static class B {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    // De quién es la primera bandeja: a esa le habla Windows.
    public static uint First() { uint pid; GetWindowThreadProcessId(FindWindowW("Shell_TrayWnd", null), out pid); return pid; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr p, IntPtr after, string c, string t);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint flags);
    // Explorer sube su bandeja: sin esperar respuesta, para que lo haga su propio hilo, como cuando sale de él.
    public static void Raise(uint own) {
        IntPtr h = IntPtr.Zero; uint pid;
        while ((h = FindWindowExW(IntPtr.Zero, h, "Shell_TrayWnd", null)) != IntPtr.Zero) {
            GetWindowThreadProcessId(h, out pid); if (pid != own) { SetWindowPos(h, new IntPtr(-1), 0, 0, 0, 0, 0x4013); return; }
        }
    }
    // Vigila sin parar cuándo deja de ser la nuestra, y cuánto dura.
    public static int Times; public static double Longest, Total; static volatile bool on;
    public static void Watch(uint own) {
        Times = 0; Longest = Total = 0; on = true;
        new Thread(() => {
            double since = -1; var clock = Stopwatch.StartNew();
            while (on) {
                double now = clock.Elapsed.TotalMilliseconds; bool lost = First() != own;
                if (lost && since < 0) { since = now; Times++; }
                if (!lost && since >= 0) { Total += now - since; Longest = Math.Max(Longest, now - since); since = -1; }
                Thread.Sleep(1);
            }
        }) { IsBackground = true, Priority = ThreadPriority.AboveNormal }.Start();
    }
    public static string Stop() { on = false; Thread.Sleep(50); return string.Format("{0} veces, la más larga {1:n0} ms, {2:n0} ms en total", Times, Longest, Total); }
}
"@
# Un programa que al arrancar pone su icono, como hacen los de verdad.
$program = BuildApp 'Icono' 'using System.Windows.Forms; using System.Drawing; static class P { [System.STAThread] static void Main(string[] a) { var i = new NotifyIcon { Icon = SystemIcons.Shield, Text = a[0], Visible = true }; Application.Run(); } }'
$tip = 'Icono de la prueba'
function Mine() { @((State).tray.icons | Where-Object { $_.tip -eq $tip }) }
$late = @(); $missing = @(); $blind = 0; $rounds = 0
foreach ($start in 1..3) {
    StartLightDesktop @{ bar = @{ tray = $true } }
    $null = WaitFor { (State).tray.active } 10; Start-Sleep -Seconds 4
    $own = (Get-Process LightDesktop | Sort-Object WorkingSet64 -Descending)[0].Id
    [B]::Watch($own)
    foreach ($n in 1..12) {
        $rounds++; $name = "Programa $start-$n"; $p = Start-Process $program -ArgumentList "`"$name`"" -PassThru
        if (-not (WaitFor { (State).tray.icons | Where-Object { $_.tip -eq $name } } 5)) { $missing += "arranque $start, programa $n" }
        Stop-Process -Id $p.Id -Force
    }
    Dato "Explorer se pone encima, arranque $start, abriendo programas" ([B]::Stop()); [B]::Watch($own)
    foreach ($n in 1..15) {
        $rounds++; $before = [B]::First() -eq $own
        $icon = New-Object System.Windows.Forms.NotifyIcon
        $icon.Icon = [System.Drawing.SystemIcons]::Information; $icon.Text = $tip
        $clock = [Diagnostics.Stopwatch]::StartNew(); $icon.Visible = $true; $took = $clock.ElapsedMilliseconds
        $after = [B]::First() -eq $own
        while (-not (Mine) -and $clock.ElapsedMilliseconds -lt 2500) { Start-Sleep -Milliseconds 40 }
        $found = Mine; $where = "arranque $start, icono ${n}: puesto en $took ms; la primera bandeja era nuestra: antes $before, después $after"
        if (-not $found) { $missing += $where } elseif ($clock.ElapsedMilliseconds -gt 1000) { $late += "$where; visto a los $($clock.ElapsedMilliseconds) ms" }
        if ($found -and -not $found[0].has_image) { $blind++ }
        $icon.Visible = $false; $icon.Dispose(); Start-Sleep -Milliseconds (60 + 37 * $n)
    }
    Dato "Explorer se pone encima, arranque $start, mismo programa" ([B]::Stop()); [B]::Watch($own)
    foreach ($n in 1..20) { [B]::Raise($own); Start-Sleep -Milliseconds (130 + 17 * $n) }
    $said = [B]::Stop(); Check "recupera-el-sitio-$start" ([B]::Times -ge 1 -and [B]::Longest -lt 40) "obligado 20 veces: $said"
}
$late | ForEach-Object { Dato 'tarde' $_ }; $missing | ForEach-Object { Dato 'perdido' $_ }
Check 'los-iconos-llegan' (-not $missing) "$rounds puestos, $($missing.Count) perdidos, $($late.Count) tarde"
Check 'con-su-dibujo' ($blind -eq 0) "$blind sin él"
Check 'al-quitarlo-se-va' (WaitFor { -not (Mine) } 3)
Finish
