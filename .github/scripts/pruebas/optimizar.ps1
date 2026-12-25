# Pestaña «Optimizar»: cuánto tarda en mirar el equipo y qué dice de él.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
function Read-Pc([string]$name) {
    $file = Join-Path $Out "$name.json"
    $p = Start-Process $Exe -ArgumentList '--optimize-read' -NoNewWindow -Wait -PassThru -RedirectStandardOutput $file
    Get-Content $file -Raw -Encoding utf8 | ConvertFrom-Json
}
# Un programa que «arranca solo» y está en marcha: tiene que salir con lo que gasta.
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$pad = Start-Process (Join-Path $env:WINDIR 'System32\charmap.exe') -PassThru
# Dos más, para que haya un programa de tres procesos.
$more = 1..2 | ForEach-Object { Start-Process (Join-Path $env:WINDIR 'System32\charmap.exe') -PassThru }
Start-Sleep 2
Set-ItemProperty $run 'PruebaLD' ('"{0}" /algo' -f (Join-Path $env:WINDIR 'System32\charmap.exe'))
$files = 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem'; $trim = (Get-ItemProperty $files).DisableDeleteNotification
function CpuLimit([int]$percent) { powercfg /setacvalueindex scheme_current sub_processor PROCTHROTTLEMAX $percent; powercfg /setactive scheme_current }
foreach ($turn in 'primera', 'segunda') {
    # La segunda, con el procesador limitado y TRIM apagado.
    if ($turn -eq 'segunda') { $before = $r; CpuLimit 80; Set-ItemProperty $files DisableDeleteNotification 1 -Type DWord }
    $r = Read-Pc $turn
    Dato "$turn lectura" "$($r.ms) ms"
    $last = 0; foreach ($s in $r.steps) { Dato '  paso' ("{0,7} ms  {1}" -f ($s.ms - $last), $s.step); $last = $s.ms }
}
# Qué parte es de PowerShell y qué parte de lo que se le pide.
$ps = Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe'
Dato 'abrir PowerShell' ("{0:n0} ms" -f (Measure-Command { & $ps -NoProfile -Command '1' }).TotalMilliseconds)
Dato 'tareas programadas' (& $ps -NoProfile -Command '$a=(Measure-Command { $t=@(Get-ScheduledTask) }).TotalMilliseconds; $b=(Measure-Command { $t=@(Get-ScheduledTask) }).TotalMilliseconds; "{0:n0} ms y {1:n0} ms, {2} tareas" -f $a,$b,$t.Count')
Dato 'apps instaladas' (& $ps -NoProfile -Command '"{0:n0} ms" -f (Measure-Command { @(Get-AppxPackage) }).TotalMilliseconds')
Dato 'temporales' (& $ps -NoProfile -Command '$n=0; $ms=(Measure-Command { $n=@(Get-ChildItem $env:TEMP -Recurse -Force -File -ErrorAction SilentlyContinue).Count }).TotalMilliseconds; "{0} archivos, {1:n0} ms" -f $n,$ms')
$item = @($r.sections.Arranque | Where-Object { $_.name -eq 'PruebaLD' })[0]
Check 'arranque con su memoria' ($item.memory -gt 1MB) "$([math]::Round($item.memory / 1MB, 1)) MB; el proceso usa $([math]::Round((Get-Process -Id $pad.Id).WorkingSet64 / 1MB, 1)) MB"
Remove-ItemProperty $run 'PruebaLD'

# Quién se lleva la memoria: por programa, contra los contadores de rendimiento.
Dato 'leer los programas' "$($r.programs_ms) ms, $(@($r.programs).Count) programas; los que más: $((@($r.programs) | Select-Object -First 5 | ForEach-Object { "$($_.name) x$($_.count) $([math]::Round($_.private / 1MB)) MB, pedidos $([math]::Round($_.asked / 1MB))" }) -join ' · ')"
$three = @($r.programs | Where-Object { $_.name -eq 'charmap.exe' })
$raw = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Property Name, WorkingSetPrivate, PrivateBytes)
function Total($rows, [string]$what) { [double]($rows | Measure-Object $what -Sum).Sum }
$pads = @($raw | Where-Object { $_.Name -match '^charmap(#\d+)?$' })
Check 'procesos por programa' ($three.Count -eq 1 -and $three[0].count -eq 3 -and $pads.Count -eq 3) "$($three[0].count) de charmap"
$own, $asked = (Total $pads 'WorkingSetPrivate'), (Total $pads 'PrivateBytes')
Check 'memoria privada' ([math]::Abs($three[0].private - $own) -lt 3MB -and [math]::Abs($three[0].asked - $asked) -lt 3MB -and $asked -gt 1MB) "$([math]::Round($three[0].private / 1MB, 1)) y $([math]::Round($three[0].asked / 1MB, 1)) MB; Windows: $([math]::Round($own / 1MB, 1)) y $([math]::Round($asked / 1MB, 1))"
$system = Get-CimInstance Win32_OperatingSystem; $paging = @(Get-CimInstance Win32_PageFileUsage)
$committed = ($system.TotalVirtualMemorySize - $system.FreeVirtualMemory) * 1KB
Check 'memoria pedida' ([math]::Abs($r.memory.committed - $committed) -lt 600MB -and [math]::Abs($r.memory.total - $system.TotalVisibleMemorySize * 1KB) -lt 1MB) "$([math]::Round($r.memory.committed / 1GB, 2)) de $([math]::Round($r.memory.total / 1GB, 2)) GB; Windows: $([math]::Round($committed / 1GB, 2))"
$size, $used = (Total $paging 'AllocatedBaseSize'), (Total $paging 'CurrentUsage')
Check 'archivo de paginacion' ([math]::Abs($r.memory.paging_file / 1MB - $size) -lt 70 -and [math]::Abs($r.memory.paged / 1MB - $used) -lt 70) "$($r.memory.paging_file / 1MB) MB con $([math]::Round($r.memory.paged / 1MB)) dentro; Windows: $size y $used"
Check 'sin paginacion, solo si falta' ((@($r.brakes.id) -contains 'sin-paginacion') -eq ($size -eq 0))
# Aquí no hay gráfica: solo se ve si Windows da el contador. Que no lo haya no puede romper nada.
$counter = @(Get-Counter '\GPU Process Memory(*)\Shared Usage' -ErrorAction SilentlyContinue).CounterSamples
Dato 'memoria por la grafica' "Windows da $(@($counter).Count) procesos; LightDesktop, $(@($r.programs | Where-Object { $_.graphics }).Count) programas"

# Un usuario sin permisos ve lo mismo, también de los procesos que no son suyos.
try {
    $public = Join-Path $env:PUBLIC 'ld-optimizar'; New-Item -ItemType Directory -Force $public | Out-Null; $copy = Join-Path $public 'LightDesktop.exe'; Copy-Item $Exe $copy
    $word = ConvertTo-SecureString "Ld-$([guid]::NewGuid())" -AsPlainText -Force
    New-LocalUser 'ld-lee' -Password $word | Out-Null; $file = Join-Path $Out 'sin-permisos.json'
    $p = Start-Process $copy '--optimize-read' -WorkingDirectory $public -Credential (New-Object PSCredential 'ld-lee', $word) -NoNewWindow -PassThru -RedirectStandardOutput $file
    $null = $p.Handle; if (-not $p.WaitForExit(90000)) { Stop-Process -Id $p.Id -Force }
    $plain = Get-Content $file -Raw -Encoding utf8 | ConvertFrom-Json
    $services = { param($list) @($list | Where-Object { $_.name -eq 'svchost.exe' })[0] }
    $mine, $theirs = (& $services $r.programs), (& $services $plain.programs)
    Check 'sin permisos se ve igual' ($theirs.count -gt 5 -and $theirs.private -gt $mine.private * 0.6 -and $plain.memory.committed -gt 0 -and $plain.facts -match 'cpu_limit: Some\(80\)' -and $plain.facts -match 'trim_off: true') "svchost: $($theirs.count) procesos y $([math]::Round($theirs.private / 1MB)) MB; con permisos, $($mine.count) y $([math]::Round($mine.private / 1MB))"
} catch { Check 'sin permisos se ve igual' $false "$_" } finally { Remove-LocalUser 'ld-lee' -ErrorAction SilentlyContinue; Remove-Item -Recurse -Force $public -ErrorAction SilentlyContinue }

# Lo que frena: cada dato, contra lo que dice Windows por otro camino.
Dato 'datos del equipo' "$($r.facts_ms) ms  $($r.facts)"
foreach ($b in $r.brakes) { Dato '  frena' "$($b.weight)  $($b.title)" }
$modules = @(Get-CimInstance Win32_PhysicalMemory)
Check 'modulos de memoria' (([regex]::Matches($r.facts, 'Stick \{')).Count -eq $modules.Count) ("Windows ve {0}: {1}" -f $modules.Count, (($modules | ForEach-Object { "$($_.Capacity/1GB) GB a $($_.ConfiguredClockSpeed) de $($_.Speed)" }) -join ', '))
$video = @(Get-CimInstance Win32_VideoController | Where-Object { $_.CurrentRefreshRate -gt 1 })[0]
# En una máquina virtual Windows contesta 1: no hay con qué comparar.
if ($video) { Check 'hercios' ($r.facts -match "hz: $($video.CurrentRefreshRate),") "Windows: $($video.CurrentHorizontalResolution)x$($video.CurrentVerticalResolution) a $($video.CurrentRefreshRate)" }
$disk = Get-Partition -DriveLetter $env:SystemDrive[0] | Get-Disk | Get-PhysicalDisk
Check 'tipo de disco' ($r.facts -match 'hard_disk: (Some|None)') "Windows: $($disk.MediaType)"
Check 'plan de energia' (($r.facts -match 'saving_plan: true') -eq ("$(powercfg /getactivescheme)" -match 'a1841308')) "$(powercfg /getactivescheme)"
$procs = @(Get-Process).Count
Check 'medida de arranque' ([math]::Abs($r.footprint[1] - $procs) -lt 25 -and $r.footprint[0] -gt 500MB) "$([math]::Round($r.footprint[0] / 1GB, 2)) GB y $($r.footprint[1]) procesos; Windows cuenta $procs"
Check 'inicio de sesion' ($r.logon -gt 1600000000 -and $r.logon -le [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()) "$([DateTimeOffset]::FromUnixTimeSeconds([long]$r.logon))"
$taste = @($r.sections.Windows | Where-Object { $_.aim -eq 'A tu gusto' })
Check 'gustos sin marcar' ($taste.Count -gt 5 -and -not ($taste | Where-Object picked)) "$($taste.Count) ajustes de gusto"
Check 'procesador limitado' ($before.facts -match 'cpu_limit: Some\(100\)' -and $r.facts -match 'cpu_limit: Some\(80\)' -and @($r.brakes.id) -contains 'procesador-limitado' -and @($before.brakes.id) -notcontains 'procesador-limitado') "antes: $([regex]::Match($before.facts, 'cpu_limit: \w+(\(\d+\))?'))"
Check 'TRIM' (($before.facts -match 'trim_off: true') -eq ($trim -eq 1) -and $r.facts -match 'trim_off: true') "antes: $trim; $((fsutil behavior query DisableDeleteNotify) -join ' ')"
Check 'lee' ([bool]$r.ok) "errores: $(@($r.errors).Count)"

# La pestaña con esos avisos, y a dónde llevan sus botones.
StartLightDesktop
$null = Invoke-RestMethod "http://127.0.0.1:$(Port)/api/open" -Method Post -Body '{"tab":"optimize"}' -ContentType 'application/json' -TimeoutSec 10
Start-Sleep -Seconds 12; Shot 'lo-que-frena'
$gpu = (State).system.gpu
Check 'el uso de la grafica se sigue midiendo' ($gpu -or -not $counter) ($gpu | ConvertTo-Json -Compress)
CloseLightDesktop
foreach ($panel in @('powercfg.cpl,,3', 'Power Options'), @('sysdm.cpl,,3', 'System Properties')) {
    Start-Process control.exe $panel[0]
    $seen = WaitFor { [T]::Seen($panel[1]) } 15; Start-Sleep 1; Shot ($panel[0] -replace '\W.*')
    Check "abre $($panel[0])" $seen $panel[1]
    Get-Process rundll32, SystemPropertiesAdvanced, SystemPropertiesComputerName -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}
CpuLimit 100; if ($null -ne $trim) { Set-ItemProperty $files DisableDeleteNotification $trim -Type DWord } else { Remove-ItemProperty $files DisableDeleteNotification }
Stop-Process -Id (@($pad.Id) + @($more.Id)) -ErrorAction SilentlyContinue

# Un apuro de verdad: un programa de cinco procesos pide más memoria de la que hay y la llena con números
# al azar, que no se pueden comprimir. Parte acaba en el archivo de paginación.
$hog = BuildApp 'Gloton' @'
using System; using System.IO; using System.Runtime.InteropServices; using System.Threading;
static class P { static unsafe void Main(string[] a) {
    long left = long.Parse(a[0]); ulong x = 88172645463325252UL + (ulong)Environment.TickCount * (ulong)(a[1].Length + a[1][a[1].Length - 1]);
    while (left > 0) { ulong* p = (ulong*)Marshal.AllocHGlobal(64 << 20); for (int i = 0; i < 8 << 20; i++) { x ^= x << 13; x ^= x >> 7; x ^= x << 17; p[i] = x; } left -= 64 << 20; }
    File.WriteAllText(a[1], ""); Thread.Sleep(300000);
} }
'@ @('/unsafe', '/platform:x64', '/optimize')
try {
    $ram = $r.memory.total; $system = Get-CimInstance Win32_OperatingSystem
    $each = [long](($ram + 1.4GB - ($system.TotalVirtualMemorySize - $system.FreeVirtualMemory) * 1KB) / 5)
    $marks = 1..5 | ForEach-Object { Join-Path $Out "gloton-$_" }
    $eaters = $marks | ForEach-Object { Start-Process $hog $each, "`"$_`"" -PassThru }
    $full = WaitFor { @($marks | Where-Object { Test-Path $_ }).Count -eq 5 } 90
    $r = Read-Pc 'apuro'; $used = Total @(Get-CimInstance Win32_PageFileUsage) 'CurrentUsage'
    $brake = @($r.brakes | Where-Object { $_.id -eq 'memoria-llena' })[0]
    Dato 'en apuros' "llenos: $full · $($r.ms) ms · pedidos $([math]::Round($r.memory.committed / 1GB, 1)) de $([math]::Round($ram / 1GB, 1)) GB, en el disco $([math]::Round($r.memory.paged / 1MB)) MB (Windows: $used)"
    Check 'avisa de la memoria' ($brake.detail -match 'va al disco' -and $brake.detail -match 'Gloton \(5 procesos, 1\d,\d GB\)') "$($brake.title) · $($brake.detail)"
    Check 'lo que hay en el disco' ($r.memory.paged -ge 1GB -and [math]::Abs($r.memory.paged / 1MB - $used) -lt 400)
} catch { Broken $_ } finally { $eaters | Stop-Process -Force -ErrorAction SilentlyContinue }
Finish
