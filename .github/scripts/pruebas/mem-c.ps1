param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1'); . (Join-Path $PSScriptRoot '..\mem-comun.ps1')
$env:LD_BIND = '65536'
foreach ($v in 'normal', 'none', 'fake', 'normal') {
    $env:LD_ICON = $v; Swap $Exe; StartLightDesktop @{}; Start-Sleep -Seconds 8; Row $v 'quieto'
    Walk-Library; Row $v 'biblioteca recorrida'
    Post '/api/close' @{} | Out-Null; Start-Sleep -Seconds 6; Row $v 'cerrado' -Map
    Post '/api/mem' @{ op = 'olvidar' } | Out-Null; Start-Sleep -Seconds 5; Row $v 'iconos soltados'
    Post '/api/mem' @{ op = 'compactar' } | Out-Null; Start-Sleep -Seconds 3; Row $v 'compactado' -Map
    Walk-Library; Post '/api/close' @{} | Out-Null; Start-Sleep -Seconds 5; Row $v 'otra vez'
}
Finish
