# Pestaña «Optimizar»: cuánto tarda en mirar el equipo y qué dice de él.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
function Read-Pc([string]$name) {
    $file = Join-Path $Out "$name.json"
    $p = Start-Process $Exe -ArgumentList '--optimize-read' -NoNewWindow -Wait -PassThru -RedirectStandardOutput $file
    Get-Content $file -Raw -Encoding utf8 | ConvertFrom-Json
}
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
Check 'lee' ([bool]$r.ok) "errores: $(@($r.errors).Count)"
Finish
