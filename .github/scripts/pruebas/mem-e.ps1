param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1'); . (Join-Path $PSScriptRoot '..\mem-comun.ps1')
$env:LD_BIND = '65536'
Swap $Exe; StartLightDesktop @{}; Start-Sleep -Seconds 10; Row 'tiempo' 'inicio' -Map
for ($i = 1; $i -le 3; $i++) { Start-Sleep -Seconds 40; Row 'tiempo' "quieto $($i*40) s" }
for ($i = 1; $i -le 6; $i++) { foreach ($tab in 'director', 'library', 'ajustes') { Post '/api/open' @{ tab = $tab } | Out-Null; Start-Sleep -Milliseconds 1500 }; Post '/api/close' @{} | Out-Null; Start-Sleep -Seconds 6; Row 'tiempo' "vuelta $i" }
Start-Sleep -Seconds 30; Row 'tiempo' 'medio minuto después' -Map
Finish
