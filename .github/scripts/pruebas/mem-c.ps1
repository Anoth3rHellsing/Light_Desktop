param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1'); . (Join-Path $PSScriptRoot '..\mem-comun.ps1')
$env:LD_BIND = '65536'
function Go([hashtable]$cfg) { StartLightDesktop $cfg; Start-Sleep -Seconds 10 }
Swap $Exe; Go @{}
Row 'uso' 'quieto' -Map
Post '/api/open' @{ tab = 'director' } | Out-Null; Start-Sleep -Seconds 5; Row 'uso' 'director abierto' -Map
foreach ($tab in 'library', 'device', 'optimize', 'ajustes') { Post '/api/open' @{ tab = $tab } | Out-Null; Start-Sleep -Seconds 4; Row 'uso' "en $tab" }
Row 'uso' 'en ajustes' -Map
Post '/api/open' @{ tab = 'library' } | Out-Null; Start-Sleep -Seconds 2; [T]::Move(960, 700)
Add-Type 'using System; using System.Runtime.InteropServices; public static class W { [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, int d, UIntPtr e); public static void Down() { mouse_event(0x800, 0, 0, -480, UIntPtr.Zero); } }'
1..15 | ForEach-Object { [W]::Down(); Start-Sleep -Milliseconds 250 }
Row 'uso' 'biblioteca recorrida' -Map
Post '/api/close' @{} | Out-Null; Start-Sleep -Seconds 3; Row 'uso' 'cerrado 3 s'; Start-Sleep -Seconds 15; Row 'uso' 'cerrado 18 s' -Map
[T]::RightClick(700, 22); Start-Sleep -Seconds 2; Row 'uso' 'menú abierto'; [T]::Tap(0x1B); Start-Sleep -Seconds 1
for ($i = 0; $i -lt 6; $i++) { [T]::RightClick(700, 22); Start-Sleep -Milliseconds 700; [T]::Tap(0x1B); Start-Sleep -Milliseconds 400 }
Start-Sleep -Seconds 5; Row 'uso' 'tras 7 menús' -Map
foreach ($w in 'aurora', 'terrain', 'city', 'static', 'planets') { Go @{ desktop = @{ wallpaper = $w } }; Row "fondo $w" 'a los 14 s' }
$bmp = New-Object System.Drawing.Bitmap 3840, 2160; $g = [System.Drawing.Graphics]::FromImage($bmp); $g.Clear([System.Drawing.Color]::Teal); $g.Dispose(); $pic = Join-Path $Out 'f.jpg'; $bmp.Save($pic, [System.Drawing.Imaging.ImageFormat]::Jpeg); $bmp.Dispose()
Go @{ desktop = @{ wallpaper = 'image'; image_path = $pic } }; Row 'fondo imagen 4K' 'a los 14 s' -Map
Finish
