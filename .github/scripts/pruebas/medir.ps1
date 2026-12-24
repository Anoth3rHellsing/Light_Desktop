param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
StartLightDesktop @{ desktop = @{ wallpaper = 'aurora' } }; Start-Sleep -Seconds 5
$script = Join-Path $Out "medir-usuario.ps1"; Get-Content (Join-Path $PSScriptRoot "..\medir.txt") -Raw -Encoding utf8 | Set-Content $script -Encoding utf8BOM
$text = powershell -NoProfile -ExecutionPolicy Bypass -File $script 2>&1 | Out-String -Width 300
$text -split "`n" | ForEach-Object { Write-Host "SALIDA $_" }
$up = WaitFor { [T]::Seen('LightDesktop Bar') } 30
Check 'acaba-abierto' $up "en marcha: $(@(Get-Process LightDesktop).Count)"
Check 'sin-caidas' (-not (Test-Path (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'caidas.log'))) (Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'caidas.log') -Raw -ErrorAction SilentlyContinue)
Finish
