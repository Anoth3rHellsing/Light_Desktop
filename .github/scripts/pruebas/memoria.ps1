# Cuánta memoria ocupa LightDesktop: recién abierto, tras usarlo, si crece vuelta a vuelta y con una
# imagen de fondo. Los topes van holgados: la máquina de pruebas dibuja con el procesador, y ahí las
# texturas y lo que compila el dibujante cuentan como memoria nuestra.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type 'using System; using System.Runtime.InteropServices; public static class Wheel { [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, int d, UIntPtr e); public static void Down() { mouse_event(0x800, 0, 0, -480, UIntPtr.Zero); } }'
function Post([string]$path, $body) { $null = Invoke-RestMethod "http://127.0.0.1:$(Port)$path" -Method Post -Body ($body | ConvertTo-Json) -ContentType 'application/json' -TimeoutSec 10 }
# «Activa» es la columna Memoria del Administrador de tareas; «reservada», toda la pedida a Windows.
function Memory([string]$when) {
    $p = Get-Process LightDesktop -ErrorAction SilentlyContinue | Sort-Object WorkingSet64 -Descending | Select-Object -First 1
    if (-not $p) { Check $when $false 'LightDesktop no está'; return }
    $raw = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)" -Property WorkingSetPrivate, PrivateBytes
    $now = [pscustomobject]@{ activa = [math]::Round($raw.WorkingSetPrivate / 1MB, 1); reservada = [math]::Round($raw.PrivateBytes / 1MB, 1); manejadores = $p.HandleCount; hilos = $p.Threads.Count }
    Dato $when $now; $now
}
function Below([string]$name, $now, [int]$active, [int]$reserved) {
    Check $name ($now -and $now.activa -le $active -and $now.reservada -le $reserved) "activa $($now.activa) MB (tope $active), reservada $($now.reservada) MB (tope $reserved)"
}
# El Director, la biblioteca de arriba abajo y cerrar.
function Lap() {
    Post '/api/open' @{ tab = 'director' }; Start-Sleep -Seconds 3
    Post '/api/open' @{ tab = 'library' }; Start-Sleep -Seconds 2; [T]::Move(960, 700)
    1..12 | ForEach-Object { [Wheel]::Down(); Start-Sleep -Milliseconds 250 }
    Post '/api/open' @{ tab = 'settings' }; Start-Sleep -Seconds 3
    Post '/api/close' @{}; Start-Sleep -Seconds 4
}
try {
    StartLightDesktop @{ desktop = @{ wallpaper = 'aurora' } }; Start-Sleep -Seconds 8
    $fresh = Memory 'recién abierto'
    Below 'recién abierto' $fresh 50 80
    $own = (State).own_memory
    Check 'la suya sale en /api/state' ($own.drawn_with -and [math]::Abs($own.active_mb - $fresh.activa) -le 5 -and [math]::Abs($own.reserved_mb - $fresh.reservada) -le 8) ($own | ConvertTo-Json -Compress)

    Lap; $first = Memory 'tras usarlo una vez'
    Below 'tras usarlo' $first 130 180
    2..5 | ForEach-Object { Lap }
    $fifth = Memory 'tras usarlo cinco veces'
    # La segunda vuelta aún puede traer iconos y letras que no salieron en la primera.
    Check 'no crece con el uso' ($fifth.reservada -le $first.reservada + 30 -and $fifth.manejadores -le $first.manejadores + 300) "de $($first.reservada) a $($fifth.reservada) MB reservados, de $($first.manejadores) a $($fifth.manejadores) manejadores"

    # Una imagen de 4K en un monitor de 1080 se guarda a la medida del monitor: 8 MB y no 32. Entera sumaba 32 aquí.
    $picture = Join-Path $Out 'fondo-4k.jpg'; $bmp = New-Object System.Drawing.Bitmap 3840, 2160; $g = [System.Drawing.Graphics]::FromImage($bmp); $g.Clear([System.Drawing.Color]::Teal); $g.Dispose()
    $bmp.Save($picture, [System.Drawing.Imaging.ImageFormat]::Jpeg); $bmp.Dispose()
    StartLightDesktop @{ desktop = @{ wallpaper = 'image'; image_path = $picture } }; Start-Sleep -Seconds 10
    Shot 'imagen'; $shot = New-Object System.Drawing.Bitmap (Join-Path $Out 'imagen.png'); $c = $shot.GetPixel(960, 700); $shot.Dispose()
    Check 'la imagen se ve' ($c.G -gt 60 -and $c.B -gt 60 -and $c.R -lt 60) "$c"
    $image = Memory 'con una imagen 4K de fondo'
    Check 'la imagen, a la medida del monitor' ($image.activa -le $fresh.activa + 24) "$($image.activa) MB activos, $($fresh.activa) sin ella"
} catch { Broken $_ }
Finish
