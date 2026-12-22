# La bandeja propia, con Explorer debajo: un icono recién puesto tiene que llegar siempre, no casi siempre.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class B {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    // De quién es la primera bandeja: a esa le habla Windows.
    public static uint First() { uint pid; GetWindowThreadProcessId(FindWindowW("Shell_TrayWnd", null), out pid); return pid; }
}
"@
$tip = 'Icono de la prueba'
function Mine() { @((State).tray.icons | Where-Object { $_.tip -eq $tip }) }
$late = @(); $missing = @(); $blind = 0; $rounds = 0
foreach ($start in 1..3) {
    StartLightDesktop @{ bar = @{ tray = $true } }
    $null = WaitFor { (State).tray.active } 10; Start-Sleep -Seconds 4
    $own = (Get-Process LightDesktop | Sort-Object WorkingSet64 -Descending)[0].Id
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
}
$late | ForEach-Object { Dato 'tarde' $_ }; $missing | ForEach-Object { Dato 'perdido' $_ }
Check 'los-iconos-llegan' (-not $missing) "$rounds puestos, $($missing.Count) perdidos, $($late.Count) tarde"
Check 'con-su-dibujo' ($blind -eq 0) "$blind sin él"
Check 'al-quitarlo-se-va' (WaitFor { -not (Mine) } 3)
Finish
