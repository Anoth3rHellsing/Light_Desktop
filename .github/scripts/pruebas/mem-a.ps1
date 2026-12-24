param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1'); . (Join-Path $PSScriptRoot '..\mem-comun.ps1')
$new = $Exe; $old = Old
$first = $true
foreach ($v in @(@('v470', $old, @{}), @('todas', $new, @{ LD_TURNS = '0' }), @('turnos', $new, @{}), @('solo dx12', $new, @{ WGPU_BACKEND = 'dx12' }), @('solo dx12 + 64k', $new, @{ WGPU_BACKEND = 'dx12'; LD_BIND = '65536' }), @('turnos + 16k', $new, @{ LD_BIND = '16384' }), @('v470 otra vez', $old, @{}))) {
    Swap $v[1]; foreach ($k in $v[2].Keys) { Set-Item "env:$k" $v[2][$k] }
    $t = [Diagnostics.Stopwatch]::StartNew(); StartLightDesktop @{}; $up = $t.Elapsed.TotalSeconds; Start-Sleep -Seconds 12
    foreach ($k in $v[2].Keys) { Remove-Item "env:$k" }
    Row $v[0] "a los 16 s (arranque $([math]::Round($up,1)))" -Map
    if ($first) { $first = $false; Shot 'a' ; try { (Get-Counter '\GPU Process Memory(*)\*' -ErrorAction Stop).CounterSamples | Where-Object InstanceName -like "pid_$((Mine).Id)_*" | ForEach-Object { Write-Host "    [MAPA] gpu $($_.Path) $($_.CookedValue)" } } catch { Write-Host "    sin contadores de gpu: $_" } }
}
Finish
