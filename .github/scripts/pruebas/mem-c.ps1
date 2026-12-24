param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1'); . (Join-Path $PSScriptRoot '..\mem-comun.ps1')
$env:LD_BIND = '65536'
# Cuánto tarda en abrirse, y en tener todos los iconos a la vista; y a qué ritmo dibuja después.
function Opening([string]$v, [string]$when) {
    [T]::Move(960, 700); $f = (State).ui.director_frames; $clock = [Diagnostics.Stopwatch]::StartNew(); Post '/api/open' @{ tab = 'library' } | Out-Null; $drawn = 0; $icons = 0; $last = 0
    while ($clock.ElapsedMilliseconds -lt 4000) { $s = State; if (-not $drawn -and $s.ui.director_frames -gt $f) { $drawn = $clock.ElapsedMilliseconds }; if ($s.own_memory.icons -ne $icons) { $icons = $s.own_memory.icons; $last = $clock.ElapsedMilliseconds }; Start-Sleep -Milliseconds 15 }
    $f = (State).ui.director_frames; $p = Mine; $cpu = $p.TotalProcessorTime.TotalMilliseconds; Start-Sleep -Seconds 4; $p.Refresh()
    Dato "$v · $when" "primer dibujo $drawn ms · último icono $last ms ($icons) · en 4 s $((State).ui.director_frames - $f) dibujos y $([math]::Round($p.TotalProcessorTime.TotalMilliseconds - $cpu)) ms de CPU"
    Post '/api/close' @{} | Out-Null; Start-Sleep -Seconds 1
}
$cases = @(@('base', @{}), @('bloques 4-8', @{ LD_BLOCK = '8' }), @('dos imágenes', @{ LD_SURF = '1' }))
foreach ($v in $cases + $cases) {
    foreach ($k in $v[1].Keys) { Set-Item "env:$k" $v[1][$k] }
    Swap $Exe; StartLightDesktop @{}; Start-Sleep -Seconds 6; foreach ($k in $v[1].Keys) { Remove-Item "env:$k" }
    $n = $v[0]; Row $n 'quieto'
    Walk-Library; Row $n 'biblioteca recorrida'
    Post '/api/close' @{} | Out-Null; Start-Sleep -Seconds 5; Row $n 'cerrado'
    Opening $n 'reabrir con iconos'
    Post '/api/mem' @{ op = 'olvidar' } | Out-Null; Start-Sleep -Seconds 4; Row $n 'iconos soltados'
    Opening $n 'reabrir sin iconos'
}
Finish
