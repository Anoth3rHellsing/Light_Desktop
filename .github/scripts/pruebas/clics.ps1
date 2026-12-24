# El Director con el teclado, para un lector de pantalla (UI Automation), con el tamaño de texto y el
# contraste de Windows, y lo que cuesta. Lo que se toca de Windows se deja como estaba.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class HC {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Info { public int size; public uint flags; public IntPtr scheme; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SystemParametersInfoW")] static extern bool Spi(uint what, int size, ref Info info, uint how);
    public static uint Get() { var i = new Info(); i.size = Marshal.SizeOf(i); Spi(0x42, i.size, ref i, 0); return i.flags; }
    // Sin guardarlo en el perfil: dura lo que la sesión, y aquí se quita antes.
    public static bool Set(uint flags) { var i = new Info(); i.size = Marshal.SizeOf(i); Spi(0x42, i.size, ref i, 0); i.flags = flags; return Spi(0x43, i.size, ref i, 0); }
}
"@
Add-Type @"
using System; using System.Collections.Generic; using System.Diagnostics; using System.Runtime.InteropServices; using System.Text;
public static class Threads {
    [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, int id);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr h, out IntPtr text);
    [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr p);
    [DllImport("ntdll.dll")] static extern int NtQueryInformationThread(IntPtr h, int what, out IntPtr value, int size, IntPtr got);
    // Milisegundos de CPU de cada hilo, por su nombre o, si no tiene, por la biblioteca que lo creó.
    public static Dictionary<string, double> Times(int pid) {
        var result = new Dictionary<string, double>();
        var process = Process.GetProcessById(pid);
        var modules = new List<ProcessModule>(); foreach (ProcessModule m in process.Modules) modules.Add(m);
        foreach (ProcessThread t in process.Threads) {
            string name = ""; IntPtr h = OpenThread(0x0840, false, t.Id);
            if (h != IntPtr.Zero) {
                IntPtr text; if (GetThreadDescription(h, out text) >= 0) { name = Marshal.PtrToStringUni(text); LocalFree(text); }
                if (String.IsNullOrEmpty(name)) {
                    IntPtr start; NtQueryInformationThread(h, 9, out start, IntPtr.Size, IntPtr.Zero);
                    foreach (var m in modules) { long d = start.ToInt64() - m.BaseAddress.ToInt64(); if (d >= 0 && d < m.ModuleMemorySize) name = "(" + m.ModuleName + ")"; }
                }
                CloseHandle(h);
            }
            double ms = 0; try { ms = t.TotalProcessorTime.TotalMilliseconds; } catch {}
            double old; result.TryGetValue(name ?? "", out old); result[name ?? ""] = old + ms;
        }
        return result;
    }
}
"@
$title = 'LightDesktop Director'
$A = [System.Windows.Automation.AutomationElement]
# Con el de antes ya fuera del todo: si aún tiene el candado de instancia única, el nuevo le cede el paso y no queda ninguno.
function Stop-All() { CloseLightDesktop; $null = WaitFor { -not (Get-Process LightDesktop -ErrorAction SilentlyContinue) } 20 }
function Fresh([hashtable]$config) {
    Stop-All
    StartLightDesktop $config
    if (-not [T]::Seen('LightDesktop Bar')) { Dato 'no-arranca' @{ procesos = @(Get-Process LightDesktop -ErrorAction SilentlyContinue).Count; cierres = @(Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Id = 1000, 1001; StartTime = (Get-Date).AddMinutes(-2) } -ErrorAction SilentlyContinue | Where-Object Message -like '*LightDesktop*' | ForEach-Object { ($_.Message -split "`n")[0..3] -join ' ' }) } }
}
function Post([string]$path, $body = @{}) { Invoke-RestMethod "http://127.0.0.1:$(Port)$path" -Method Post -ContentType 'application/json' -Body ($body | ConvertTo-Json) -TimeoutSec 10 | Out-Null }
function OpenDirector([string]$tab = 'director') {
    Post '/api/open' @{ tab = $tab }
    $null = WaitFor { [T]::Seen($title) -and [T]::GetForegroundWindow() -eq [T]::ByTitle($title) } 20
    Start-Sleep -Milliseconds 800
}
function CloseDirector() { Post '/api/close'; $null = WaitFor { -not [T]::Seen($title) } 10 }
function IsOpen() { (State).ui.director_open }
function Root() { $h = [T]::ByTitle($title); if ($h -eq [IntPtr]::Zero) { return $null }; $A::FromHandle($h) }
# Todo lo que oye un lector: papel, nombre, valor y sitio.
function Heard() {
    $root = Root; if (-not $root) { return @() }
    try {
        @($root.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object {
            $c = $_.Current; [pscustomobject]@{ kind = $c.ControlType.ProgrammaticName -replace '^ControlType\.', ''; name = $c.Name; rect = $c.BoundingRectangle; el = $_ }
        })
    } catch { @() }
}
function HearFor([scriptblock]$match, [int]$seconds = 20) {
    $script:found = $null
    $null = WaitFor { $script:found = Heard | Where-Object $match | Select-Object -First 1; $null -ne $script:found } $seconds
    $script:found
}
function Focused() { try { $f = $A::FocusedElement.Current; '{0} «{1}»' -f ($f.ControlType.ProgrammaticName -replace '^ControlType\.', ''), $f.Name } catch { '' } }
function Keys([string]$keys) { [System.Windows.Forms.SendKeys]::SendWait($keys); Start-Sleep -Milliseconds 250 }
function Summary() { (Heard | Select-Object -First 14 | ForEach-Object { "$($_.kind) «$($_.name)»" }) -join ' · ' }


Add-Type 'using System; using System.Text; using System.Runtime.InteropServices; public static class U { [StructLayout(LayoutKind.Sequential)] public struct P { public int X, Y; } [DllImport("user32.dll")] static extern bool GetCursorPos(out P p); [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(P p); [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder t, int n); public static string Under() { P p; GetCursorPos(out p); var t = new StringBuilder(99); GetWindowTextW(WindowFromPoint(p), t, 99); return p.X + "," + p.Y + " " + t; } }'
function Tab() { Heard | Where-Object { $_.kind -eq 'TabItem' -and $_.name -eq 'Biblioteca' } | Select-Object -First 1 }
function Spot($t) { if ($t) { '{0:n0},{1:n0} {2:n0}x{3:n0}' -f $t.rect.X, $t.rect.Y, $t.rect.Width, $t.rect.Height } else { 'nada' } }
$key = 'HKCU:\Software\Microsoft\Accessibility'; if (-not (Test-Path $key)) { New-Item $key -Force | Out-Null }
Fresh @{}; OpenDirector; $null = HearFor { $_.kind -eq 'Edit' } 15; CloseDirector
$bad = 0; $clock = [Diagnostics.Stopwatch]::StartNew()
foreach ($n in 1..40) {
    if ($clock.Elapsed.TotalSeconds -gt 270) { break }
    $changed = $n % 2 -eq 1
    if ($changed) { Set-ItemProperty $key -Name TextScaleFactor -Value 100 -Type DWord; Start-Sleep -Milliseconds 700; Set-ItemProperty $key -Name TextScaleFactor -Value 150 -Type DWord; Start-Sleep -Seconds 1 }
    OpenDirector; $t = HearFor { $_.kind -eq 'TabItem' -and $_.name -eq 'Biblioteca' } 10; $spot = Spot $t; $before = (State).ui
    if ($t) { [T]::Click([int]($t.rect.X + $t.rect.Width / 2), [int]($t.rect.Y + $t.rect.Height / 2)) }
    $under = [U]::Under(); $rail = HearFor { $_.name -like 'Todas, *aplicaci*' } 5; $after = (State).ui
    $line = "$n cambiado=$changed bien=$($null -ne $rail) sitio=$spot luego=$(Spot (Tab)) ratón=$under dibujos=$($before.director_frames)->$($after.director_frames) abierto=$($after.director_open)"
    if (-not $rail) {
        $bad++; Shot "mal-$n"; $line += " oye: $(Summary)"
        if ($t) { [T]::Click([int]($t.rect.X + $t.rect.Width / 2), [int]($t.rect.Y + $t.rect.Height / 2)) }
        $line += " · segundo clic: $($null -ne (HearFor { $_.name -like 'Todas, *aplicaci*' } 5))"
        if ($bad -le 2) { $all = [System.Drawing.Image]::FromFile((Join-Path $Out "mal-$n.png")); $cut = New-Object System.Drawing.Bitmap $all, 960, 540; $m = New-Object IO.MemoryStream; $cut.Save($m, [System.Drawing.Imaging.ImageFormat]::Jpeg); $all.Dispose(); $x = [Convert]::ToBase64String($m.ToArray()); for ($i = 0; $i -lt $x.Length; $i += 4000) { Write-Host "[IMAGEN mal-$n] $($x.Substring($i, [Math]::Min(4000, $x.Length - $i)))" } }
    }
    Write-Host "RONDA $line"; CloseDirector
}
Remove-ItemProperty $key -Name TextScaleFactor -ErrorAction SilentlyContinue
Check 'clics' ($bad -eq 0) "$bad mal"
Finish
