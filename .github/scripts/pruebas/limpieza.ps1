# Limpiar y deshacer sin llevarse nada de más: temporales, enlaces, el archivo hosts, servicios y desinstalar.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
$modules = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..\toolkit\Modules')).Path
# Con el Windows PowerShell que usa LightDesktop, y los módulos cargados como los carga él.
$inner = Join-Path $Out 'dentro.ps1'
@'
param([string]$Modules, [string]$Work)
$ErrorActionPreference = 'Stop'
foreach ($name in 'EmiCore', 'EmiDisk', 'EmiPrivacy', 'EmiHealth') {
    New-Module -Name $name -ScriptBlock ([scriptblock]::Create([IO.File]::ReadAllText((Join-Path $Modules "$name.psm1")))) | Import-Module -Force -DisableNameChecking -Global
}
Initialize-EmiCore -RootPath $Work -DataPath (Join-Path $Work 'datos')
function Say([string]$name, [bool]$ok, [string]$detail = '') { "R|$name|$ok|$detail" }
function Aged([string]$path, [int]$days) { Set-Content -LiteralPath $path 'x'; $f = Get-Item -LiteralPath $path; $f.CreationTime = $f.LastWriteTime = (Get-Date).AddDays(-$days) }

Say 'guarda-de-enlaces' (Enable-EmiRedirectionGuard) "Windows $([Environment]::OSVersion.Version)"

$env:TEMP = Join-Path $Work 'temporal'; $null = New-Item -ItemType Directory $env:TEMP
Aged (Join-Path $env:TEMP 'viejo.tmp') 30; Aged (Join-Path $env:TEMP 'abierto.docx') 0
$null = Invoke-EmiCleanup -Ids @('TempUser')
Say 'temporales-recientes-se-quedan' ((Test-Path (Join-Path $env:TEMP 'abierto.docx')) -and -not (Test-Path (Join-Path $env:TEMP 'viejo.tmp'))) ((Get-ChildItem $env:TEMP).Name -join ', ')

$real = Join-Path $Work 'otra\Cache'; $null = New-Item -ItemType Directory $real; Aged (Join-Path $real 'importante.txt') 30
$link = Join-Path $Work 'enlace'; $null = New-Item -ItemType Junction $link -Target (Join-Path $Work 'otra')
$null = Clear-EmiPath (Join-Path $link 'Cache'); $null = Clear-EmiOldFiles -Path (Join-Path $link 'Cache')
Say 'detras-de-un-enlace-no-se-toca' (Test-Path (Join-Path $real 'importante.txt'))
$null = Clear-EmiPath $real
Say 'sin-enlace-si-se-vacia' (-not (Test-Path (Join-Path $real 'importante.txt')))

$hosts = Get-EmiHostsPath; $before = [IO.File]::ReadAllBytes($hosts)
$made = @(Invoke-EmiPrivacyItem -Id 'HostsBlock')[-1]
[IO.File]::AppendAllText($hosts, "10.1.2.3 despues.prueba`r`n")
$entry = @(Get-EmiJournal)[-1]
$undone = [string](Invoke-EmiUndoEntry $entry | Select-Object -Last 1)
$text = [IO.File]::ReadAllText($hosts)
$wanted = [Text.Encoding]::ASCII.GetString($before); if ($wanted -and -not $wanted.EndsWith("`n")) { $wanted += "`r`n" }
Say 'hosts-conserva-lo-de-despues' ($made -ge 1 -and $undone -eq 'Reverted' -and $text -eq ($wanted + "10.1.2.3 despues.prueba`r`n")) "aplicado: $made · $undone · $($before.Length) -> $((Get-Item $hosts).Length) bytes"
[IO.File]::WriteAllBytes($hosts, $before)

# Sin poder apuntarlo, el servicio vuelve a como estaba.
$mode = { (Get-CimInstance Win32_Service -Filter "Name='Spooler'").StartMode }
Set-Service Spooler -StartupType Manual
& (Get-Module EmiCore) { $script:Journal = 'Q:\no\hay\diario.jsonl' }
$changed = [bool](@(Set-EmiService -Name Spooler -StartupType Disabled)[-1])
Say 'servicio-sin-apuntar-vuelve' (-not $changed -and (& $mode) -eq 'Manual') "cambiado: $changed · queda en $(& $mode)"
Say 'sin-vuelta-no-promete' (-not (Test-EmiHealthReversible ([pscustomobject]@{ Kind = 'Command'; Action = 'AppxReinstall'; Reversible = $false })))
'@ | Set-Content $inner -Encoding utf8BOM
$work = Join-Path $Out 'trabajo'; New-Item -ItemType Directory -Force $work | Out-Null
$lines = @(& (Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe') -NoProfile -ExecutionPolicy Bypass -File $inner -Modules $modules -Work $work 2>&1 | ForEach-Object { "$_" })
$results = @($lines | Where-Object { $_ -like 'R|*' })
foreach ($line in $results) { $p = $line -split '\|', 4; Check $p[1] ($p[2] -eq 'True') $p[3] }
Check 'todo-comprobado' ($results.Count -eq 7) "$($results.Count) de 7"
if ($script:failures) { $lines | ForEach-Object { Write-Host "    $_" } }

# Desinstalar con el modo shell puesto: Windows no puede quedarse apuntando a un programa que se va a borrar.
$winlogon = 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon'
$shell = { [string](Get-ItemProperty $winlogon -Name Shell -ErrorAction SilentlyContinue).Shell }
Start-Process $Exe -ArgumentList '--shell-install' -NoNewWindow -Wait
$set = & $shell
$p = Start-Process $Exe -ArgumentList '--uninstall' -NoNewWindow -Wait -PassThru
Check 'desinstalar-quita-el-modo-shell' ($set -match '--shell' -and $p.ExitCode -eq 0 -and -not (& $shell)) "antes: $set · después: '$(& $shell)'"
Finish
