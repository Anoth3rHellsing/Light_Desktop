# Pasa las pruebas sueltas de `pruebas/`: una (-Solo nombre), todas o una parte. Cada una va en su propio
# proceso, con un tope de tiempo y con Explorer en marcha, y deja lo suyo en `Out\<nombre>`.
param([string]$Exe = 'target\release\LightDesktop.exe', [string]$Out = 'ci-out', [string]$Solo = '', [string]$Part = '1/1', [int]$Minutes = 12)
if (-not $env:GITHUB_ACTIONS) { throw 'Solo en la máquina de pruebas: algunas cierran Explorer.' }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path; $Exe = (Resolve-Path $Exe).Path
$scripts = @(Get-ChildItem (Join-Path $PSScriptRoot 'pruebas') -Filter '*.ps1' | Where-Object { $_.BaseName -ne 'comun' -and (-not $Solo -or $_.BaseName -eq $Solo) })
if ($Solo -and -not $scripts) { throw "No existe la prueba '$Solo'" }
# Entre varias máquinas (-Part 2/4): a cada una, una de cada tantas.
$turn, $of = $Part -split '/' | ForEach-Object { [int]$_ }
if ($Solo -eq 'musica') { $scripts = @((Get-Item (Join-Path $PSScriptRoot 'pruebas/fondos.ps1')), $scripts[0]) }
$scripts = @(for ($i = $turn - 1; $i -lt $scripts.Count; $i += $of) { $scripts[$i] })
# En una máquina recién hecha puede no existir hasta que algún programa se apunta, y las pruebas se apuntan.
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if (-not (Test-Path $run)) { $null = New-Item $run -Force }
$failed = @()
foreach ($script in $scripts) {
    $name = $script.BaseName
    Write-Host "::group::Prueba $name"
    if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe; Start-Sleep -Seconds 6 }
    $dir = Join-Path $Out $name; New-Item -ItemType Directory -Force $dir | Out-Null
    $p = Start-Process pwsh -ArgumentList "-NoProfile -STA -File `"$($script.FullName)`" -Exe `"$Exe`" -Out `"$dir`"" -NoNewWindow -PassThru
    # Sin leer Handle ahora, después no se sabría con qué código ha acabado.
    $null = $p.Handle
    if (-not $p.WaitForExit($Minutes * 60000)) { Stop-Process -Id $p.Id -Force; Write-Host "[FALLO] $name cortada a los $Minutes minutos"; $failed += $name }
    elseif ($p.ExitCode -ne 0) { $failed += $name }
    # El vigilante, el primero: si no, volvería a levantar lo que se está cerrando.
    Get-CimInstance Win32_Process -Filter "Name='LightDesktop.exe'" | Sort-Object { $_.CommandLine -notmatch '--shell-guard' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    # La siguiente empieza de cero: con la barra de Windows a la vista y un Explorer recién abierto.
    $restore = Start-Process $Exe -ArgumentList '--restore' -PassThru; $null = $restore.WaitForExit(15000)
    Stop-Process -Name explorer -Force -ErrorAction SilentlyContinue; Start-Sleep -Seconds 3
    if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe }
    Start-Sleep -Seconds 5
    Write-Host '::endgroup::'
}
if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe; Start-Sleep -Seconds 6 }
Write-Host ("Pruebas sueltas: {0}, con fallos: {1} {2}" -f $scripts.Count, $failed.Count, ($failed -join ', '))
if ($failed) { exit 1 }
