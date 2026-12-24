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

# --- Novedades: un aviso la primera vez y ninguno la segunda ---
$quiet = $env:LIGHTDESKTOP_NEWS; Remove-Item Env:LIGHTDESKTOP_NEWS -ErrorAction SilentlyContinue
function NewsToasts() { @((State).notices | Where-Object { $_.title -eq 'LightDesktop tiene novedades' }).Count + @((State).toasts | Where-Object { $_.title -eq 'LightDesktop tiene novedades' }).Count }
Fresh @{ performance = @{ low_end = $true } }
$first = WaitFor { (NewsToasts) -ge 1 } 15; Shot 'novedades-aviso'
Stop-All; Start-Process $Exe
$null = WaitFor { [T]::Seen('LightDesktop Bar') } 40; Start-Sleep -Seconds 5
$again = @((State).toasts | Where-Object { $_.title -eq 'LightDesktop tiene novedades' }).Count
Check 'novedades-una-vez' ($first -and $again -eq 0) "la primera: $first · avisos al volver a abrir: $again"
$env:LIGHTDESKTOP_NEWS = 'off'

# --- Lo que cuesta cerrado y lo que tarda en abrir, sin nadie escuchando ---
function Mem() { $p = Get-Process LightDesktop | Sort-Object WorkingSet64 -Descending | Select-Object -First 1; [math]::Round((Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)" -Property PrivateBytes).PrivateBytes / 1MB, 1) }
function Cpu() { (Get-Process LightDesktop | Measure-Object -Property { $_.TotalProcessorTime.TotalMilliseconds } -Sum).Sum }
Dato 'exe-mb' ([math]::Round((Get-Item $Exe).Length / 1MB, 2))
function Mine() { (Get-Process LightDesktop | Sort-Object WorkingSet64 -Descending | Select-Object -First 1).Id }
function Idle([string]$name) {
    $ui = (State).ui; $f = $ui.director_frames; $id = Mine; $a = [Threads]::Times($id); $c = Cpu; $each = @()
    foreach ($i in 1..10) { $was = Cpu; Start-Sleep -Seconds 1; $each += [math]::Round((Cpu) - $was) }
    $spent = [math]::Round((Cpu) - $c); $b = [Threads]::Times($id); $end = (State).ui; $now = $end.director_frames
    $who = ($b.Keys | ForEach-Object { [pscustomobject]@{ n = $_; ms = [math]::Round($b[$_] - $(if ($a.ContainsKey($_)) { $a[$_] } else { 0 })) } } | Where-Object ms -ge 10 | Sort-Object ms -Descending | Select-Object -First 6 | ForEach-Object { "$($_.n) $($_.ms)" }) -join ', '
    Dato $name @{ dibujos = $now - $f; barra = $end.frames - $ui.frames; fondo = $end.desktop_frames - $ui.desktop_frames; cpu_ms = $spent; mb = Mem; hilos = $who; por_segundo = ($each -join ' '); procesos = @(Get-Process LightDesktop).Count }
    $now - $f
}
$idle = Idle 'cerrado-antes'
$times = @(foreach ($i in 1..4) {
    $clock = [Diagnostics.Stopwatch]::StartNew(); $f = (State).ui.director_frames; Post '/api/open' @{ tab = 'director' }
    while (-not ([T]::Seen($title) -and [T]::GetForegroundWindow() -eq [T]::ByTitle($title)) -and $clock.ElapsedMilliseconds -lt 15000) { Start-Sleep -Milliseconds 5 }
    $clock.ElapsedMilliseconds; Start-Sleep -Seconds 1; CloseDirector; Start-Sleep -Milliseconds 700
})
Dato 'abrir-ms' $times

# --- Un lector de pantalla ---
OpenDirector
Dato 'abierto-sin-lector' @{ mb = Mem; dibujo_ms = (State).ui.director_ms; lector = (State).ui.reader }
$tab = HearFor { $_.kind -eq 'TabItem' -and $_.name -eq 'Biblioteca' }
Check 'lector-pestanas' ($null -ne $tab) (Summary)
$edit = Heard | Where-Object { $_.kind -eq 'Edit' -and $_.name -like 'Buscar*' } | Select-Object -First 1
Check 'lector-buscador' ($null -ne $edit) $edit.name
$focus = ''; $null = WaitFor { $script:focus = Focused; $script:focus -like 'Edit*Buscar*' } 10
Check 'lector-foco-en-el-buscador' ($focus -like 'Edit*Buscar*') $focus
Dato 'abierto-con-lector' @{ lector = (State).ui.reader; mb = Mem; dibujo_ms = (State).ui.director_ms; elementos = @(Heard).Count }
if ($tab) {
    $clicked = try { ($tab.el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)).Invoke(); 'invocado' } catch { try { ($tab.el.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern)).Select(); 'elegido' } catch { "no se puede: $_" } }
    $rail = HearFor { $_.name -like 'Todas, *aplicaci*' } 10
    Check 'lector-pulsa-una-pestana' ($null -ne $rail) "$clicked · $($rail.name)"
}

# --- Con el teclado ---
CloseDirector; OpenDirector
Keys '{DOWN}'; $one = ''; $null = WaitFor { $script:one = Focused; $script:one -like 'Button*' } 10
Keys '{RIGHT}'; $two = ''; $null = WaitFor { $script:two = Focused; $script:two -like 'Button*' -and $script:two -ne $script:one } 10
Shot 'teclado-flechas'
Check 'flechas' ($one -like 'Button*' -and $two -like 'Button*' -and $one -ne $two) "abajo: $one · derecha: $two"
$had = try { Get-Clipboard -Raw } catch { $null }
Set-Clipboard 'nada'
Keys '12*7'; $answer = HearFor { $_.name -like '84*' } 10
Check 'escribir-busca-y-hace-cuentas' ($null -ne $answer) $answer.name
Shot 'cuenta'
Keys '{ENTER}'; $copied = WaitFor { (Get-Clipboard -Raw) -match '^84\s*$' } 8
Check 'intro-copia-en-windows' $copied "portapapeles: «$(Get-Clipboard -Raw)»"
Keys '{ESC}'; $stays = IsOpen
Set-Clipboard '15% de 80'; Keys '^v'; $pasted = HearFor { $_.name -like '12.*' -or $_.name -like '12 *' -or $_.name -eq '12' } 10
Check 'escape-vuelve-y-se-pega-desde-windows' ($stays -and $null -ne $pasted) "sigue abierto: $stays · $($pasted.name)"
if ($null -ne $had) { Set-Clipboard $had } else { Set-Clipboard -Value $null }
Keys '{ESC}'
# Todo seguido, sin esperar a que se dibuje: borrar lo de antes, escribir y abrir. Varias veces,
# porque el reparto de las teclas entre dibujos cambia de una a otra.
$bursts = @(foreach ($i in 1..5) {
    CloseDirector; OpenDirector; Keys '15'; $null = HearFor { $_.kind -eq 'Text' -and $_.name -like '*15*' } 8
    [System.Windows.Forms.SendKeys]::SendWait('{ESC}novedades{ENTER}')
    $news = HearFor { $_.name -like 'Novedades*' } 15
    if ($news) { 'bien' } else { "mal (abierto: $(IsOpen), delante: $([T]::GetForegroundWindow() -eq [T]::ByTitle($title)), $(Summary))" }
})
Shot 'novedades'
Check 'teclas-seguidas-cuentan-todas' (@($bursts | Where-Object { $_ -ne 'bien' }).Count -eq 0) ($bursts -join ' · ')
Keys '{ESC}'; $back = HearFor { $_.name -like 'Categor*' } 10; $open = IsOpen
Keys '{ESC}'; $closed = WaitFor { -not (IsOpen) } 10
Check 'escape-paso-a-paso' ($open -and $null -ne $back -and $closed) "vuelve al Director: $($back.name) · se cierra: $closed"

# --- Cerrado, después de haber tenido un lector ---
Start-Sleep -Seconds 3
$after = Idle 'cerrado-despues'
foreach ($i in 1..3) {
    OpenDirector; Keys 'novedades'; Start-Sleep -Seconds 1; CloseDirector; Start-Sleep -Seconds 3
    $after = [math]::Max($after, (Idle "cerrado-buscando-$i"))
}
Check 'cerrado-no-dibuja' ($idle -eq 0 -and $after -eq 0) "dibujos del Director en 10 s: $idle antes, $after después"

# --- Lo mismo recorrido sin nadie escuchando y con un lector: lo que cuesta de verdad ---
function Tour([bool]$reader) {
    Fresh @{ performance = @{ low_end = $true } }; $odd = @()
    foreach ($tab in 'director', 'library', 'device', 'settings') { OpenDirector $tab; Start-Sleep -Seconds 2; if ($reader) { $null = HearFor { $_.kind -eq 'TabItem' } 10; $null = Heard }; $heard = (State).ui.reader; if ($reader -ne $heard) { $odd += $tab }; $ms = (State).ui.director_ms; CloseDirector; Start-Sleep -Milliseconds 500 }
    Start-Sleep -Seconds 3
    Dato "recorrido-$(if ($reader) { 'con' } else { 'sin' })-lector" @{ mb = Mem; lector = $heard; dibujo_ms = $ms; lector_tras_cerrar = (State).ui.reader }
    $odd
}
$without = Tour $false; $with = Tour $true
Check 'el-lector-solo-si-alguien-pregunta' (@($without).Count -eq 0 -and @($with).Count -eq 0) "de más sin lector: $(@($without) -join ', ') · de menos con él: $(@($with) -join ', ')"

# --- Tamaño del texto (Accesibilidad › Tamaño del texto) ---
$key = 'HKCU:\Software\Microsoft\Accessibility'; $made = -not (Test-Path $key); if ($made) { New-Item $key -Force | Out-Null }
$old = (Get-ItemProperty $key -Name TextScaleFactor -ErrorAction SilentlyContinue).TextScaleFactor
function SearchHeight() { $e = HearFor { $_.kind -eq 'Edit' } 15; if ($e) { $e.rect.Height } else { 0 } }
OpenDirector; $small = SearchHeight; CloseDirector
Set-ItemProperty $key -Name TextScaleFactor -Value 150 -Type DWord
Start-Sleep -Seconds 1; OpenDirector
# El lector puede dar aún lo del dibujo de antes: se apunta cada altura que da y cuándo.
$heights = @(); $since = [Diagnostics.Stopwatch]::StartNew(); $big = 0
$null = WaitFor { $script:big = SearchHeight; if (@($heights)[-1].alto -ne $big) { $script:heights += @{ alto = $big; ms = $since.ElapsedMilliseconds } }; $big -gt $small * 1.3 } 12
Dato 'tamano-del-texto-alturas' $heights
Shot 'texto-150'
$library = HearFor { $_.kind -eq 'TabItem' -and $_.name -eq 'Biblioteca' } 10
Add-Type 'using System; using System.Text; using System.Runtime.InteropServices; public static class U { [StructLayout(LayoutKind.Sequential)] public struct P { public int X, Y; } [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Ri, B; } [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(P p); [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder t, int n); [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r); [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr h, int i); [DllImport("user32.dll")] static extern IntPtr GetTopWindow(IntPtr h); [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint c); [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h); public static string At(int x, int y) { return Tell(WindowFromPoint(new P { X = x, Y = y })); } static string Tell(IntPtr h) { var t = new StringBuilder(99); GetWindowTextW(h, t, 99); R r; GetWindowRect(h, out r); return t + " " + r.L + "," + r.T + "," + r.Ri + "," + r.B + ((GetWindowLongW(h, -20) & 8) != 0 ? " encima" : ""); } public static string Order() { var o = new StringBuilder(); int n = 0; for (var h = GetTopWindow(IntPtr.Zero); h != IntPtr.Zero && n < 14; h = GetWindow(h, 2)) if (IsWindowVisible(h)) { o.Append(Tell(h) + " / "); n++; } return o.ToString(); } }'
Dato 'clic-debajo' "$([U]::At(556, 57)) · $([U]::Order())"
$pre = (State).ui | ConvertTo-Json -Compress; $pidPre = (Get-Process LightDesktop | ForEach-Object Id) -join ','
if ($library) { [T]::Click([int]($library.rect.X + $library.rect.Width / 2), [int]($library.rect.Y + $library.rect.Height / 2)) }
$rail = HearFor { $_.name -like 'Todas, *aplicaci*' } 10
Shot 'tras-el-clic'
Dato 'clic-antes' "$pre · procesos $pidPre · pestaña $($library.rect)"
Dato 'clic-despues' "$((State).ui | ConvertTo-Json -Compress) · procesos $((Get-Process LightDesktop | ForEach-Object Id) -join ',')"
Dato 'clic-oye' ((Heard | Select-Object -First 60 | ForEach-Object { "$($_.kind) «$($_.name)» $($_.rect)" }) -join ' · ')
Dato 'clic-avisos' ((State).toasts | ConvertTo-Json -Compress -Depth 4)
Dato 'clic-caidas' (Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'caidas.log') -Raw -ErrorAction SilentlyContinue)
$all = [System.Drawing.Image]::FromFile((Join-Path $Out 'tras-el-clic.png')); $cut = New-Object System.Drawing.Bitmap $all, 1152, 648; $m = New-Object IO.MemoryStream; $cut.Save($m, [System.Drawing.Imaging.ImageFormat]::Jpeg); $all.Dispose(); $x = [Convert]::ToBase64String($m.ToArray()); for ($i = 0; $i -lt $x.Length; $i += 4000) { Write-Host "[IMAGEN clic] $($x.Substring($i, [Math]::Min(4000, $x.Length - $i)))" }
if ($null -ne $old) { Set-ItemProperty $key -Name TextScaleFactor -Value $old -Type DWord } else { Remove-ItemProperty $key -Name TextScaleFactor -ErrorAction SilentlyContinue }
if ($made) { Remove-Item $key -Force -ErrorAction SilentlyContinue }
CloseDirector
Check 'tamano-del-texto' ($small -gt 0 -and [math]::Abs($big / [math]::Max($small, 1) - 1.5) -lt 0.08) "alto del buscador: $small → $big"
Check 'tamano-del-texto-el-raton-acierta' ($null -ne $rail) $rail.name

# --- Tema de contraste ---
$flags = [HC]::Get()
try {
    $set = [HC]::Set($flags -bor 1); $null = WaitFor { ([HC]::Get() -band 1) -eq 1 } 10; Start-Sleep -Seconds 3
    OpenDirector 'settings'; Start-Sleep -Seconds 2; Shot 'contraste'
    $bmp = New-Object System.Drawing.Bitmap (Join-Path $Out 'contraste.png'); $h = $bmp.Height; $dark = 0; $n = 0
    foreach ($y in [int]($h * 0.3), [int]($h * 0.5), [int]($h * 0.7)) { foreach ($x in 330, 340, 350, 360) { $c = $bmp.GetPixel($x, $y); $n++; if ($c.R + $c.G + $c.B -lt 30) { $dark++ } } }
    $bmp.Dispose()
    Check 'tema-de-contraste' ($set -and $dark -ge $n - 2) "puesto: $set · negro en $dark de $n puntos"
} catch { Broken $_ } finally { $null = [HC]::Set($flags -band (-bnot 1)); $null = WaitFor { ([HC]::Get() -band 1) -eq 0 } 10 }
CloseDirector; Start-Sleep -Seconds 2
Check 'contraste-quitado' (([HC]::Get() -band 1) -eq 0)

# --- Los tres estilos, a la vista ---
foreach ($style in 'lumen', 'glass', 'graphite') {
    Fresh @{ style = $style; performance = @{ low_end = $true }; desktop = @{ wallpaper = 'terrain' } }
    OpenDirector 'device'; Start-Sleep -Seconds 3; Shot "estilo-$style"; CloseDirector
}
if ($null -ne $quiet) { $env:LIGHTDESKTOP_NEWS = $quiet }
Finish
