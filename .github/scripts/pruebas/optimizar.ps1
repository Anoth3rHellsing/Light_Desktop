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
Start-Sleep 2
Set-ItemProperty $run 'PruebaLD' ('"{0}" /algo' -f (Join-Path $env:WINDIR 'System32\charmap.exe'))
foreach ($turn in 'primera', 'segunda') {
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
Remove-ItemProperty $run 'PruebaLD'; Stop-Process -Id $pad.Id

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
Check 'lee' ([bool]$r.ok) "errores: $(@($r.errors).Count)"
Finish
