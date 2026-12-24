param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1'); . (Join-Path $PSScriptRoot '..\mem-comun.ps1')
$new = $Exe; $old = Old
$bmp = New-Object System.Drawing.Bitmap 3840, 2160; $g = [System.Drawing.Graphics]::FromImage($bmp); $g.Clear([System.Drawing.Color]::Teal); $g.Dispose(); $pic = Join-Path $Out 'f.jpg'; $bmp.Save($pic, [System.Drawing.Imaging.ImageFormat]::Jpeg); $bmp.Dispose()
function Frames([string]$v, [string]$tab) {
    [T]::Move(960, 700); $f = (State).ui.director_frames; $clock = [Diagnostics.Stopwatch]::StartNew(); Post '/api/open' @{ tab = $tab } | Out-Null; while ((State).ui.director_frames -le $f -and $clock.ElapsedMilliseconds -lt 5000) { Start-Sleep -Milliseconds 5 }; $drawn = $clock.ElapsedMilliseconds
    $f = (State).ui.director_frames; Start-Sleep -Seconds 4; Dato "$v · abrir $tab" "$drawn ms · en 4 s $((State).ui.director_frames - $f) dibujos"; Post '/api/close' @{} | Out-Null; Start-Sleep -Seconds 1
}
foreach ($v in @('v470', $old), @('nueva', $new), @('v470', $old), @('nueva', $new)) {
    $n = $v[0]; Swap $v[1]; StartLightDesktop @{}; Start-Sleep -Seconds 8; Row $n 'quieto'
    $p = Mine; $u = (State).ui; $cpu = $p.TotalProcessorTime.TotalMilliseconds; Start-Sleep -Seconds 10; $p.Refresh(); $w = (State).ui; Dato "$n · 10 s quieto" "$([math]::Round($p.TotalProcessorTime.TotalMilliseconds - $cpu)) ms de CPU · fondo $($w.desktop_frames - $u.desktop_frames) dibujos · barra $($w.frames - $u.frames)"
    Frames $n 'director'; Frames $n 'director'; Frames $n 'library'
    Walk-Library; Post '/api/close' @{} | Out-Null; Start-Sleep -Seconds 5; Row $n 'cerrado'
    Post '/api/open' @{ tab = 'windows' } | Out-Null; Start-Sleep -Seconds 2; Row $n 'selector abierto'; [T]::Tap(0x1B); Start-Sleep -Seconds 1
    StartLightDesktop @{ desktop = @{ wallpaper = 'image'; image_path = $pic } }; Start-Sleep -Seconds 6; Row $n 'imagen 4K'
}
Finish
