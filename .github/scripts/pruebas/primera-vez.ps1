# Lo que se encuentra quien llega: elegir la imagen del fondo, buscar «apagar», salir por el menú y
# quitar el programa como cualquier otro.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$director = 'LightDesktop Director'
$picker = 'Elegir la imagen del fondo'
$A = [System.Windows.Automation.AutomationElement]
function Config() { Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Raw | ConvertFrom-Json }
function OpenAt([string]$tab) {
    Invoke-RestMethod "http://127.0.0.1:$(Port)/api/open" -Method Post -ContentType 'application/json' -Body (@{ tab = $tab } | ConvertTo-Json) -TimeoutSec 10 | Out-Null
    $null = WaitFor { [T]::GetForegroundWindow() -eq [T]::ByTitle($director) } 20; Start-Sleep -Seconds 1
}
# Un control del Director por su nombre, como lo busca un lector de pantalla.
function Named([string]$like, [int]$seconds = 20) {
    $script:hit = $null
    $null = WaitFor {
        try {
            $root = $A::FromHandle([T]::ByTitle($director))
            $script:hit = $root.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.Name -like $like } | Select-Object -First 1
        } catch { }
        $null -ne $script:hit
    } $seconds
    $script:hit
}

$photo = Join-Path $Out 'mi foto.png'
$bmp = New-Object System.Drawing.Bitmap 64, 64; $g = [System.Drawing.Graphics]::FromImage($bmp); $g.Clear([System.Drawing.Color]::OrangeRed); $g.Dispose(); $bmp.Save($photo); $bmp.Dispose()
StartLightDesktop @{ desktop = @{ wallpaper = 'image'; image_path = 'C:\no\existe.png' } }
OpenAt 'settings'
Check 'avisa-de-la-imagen-que-falta' ($null -ne (Named 'No se ha podido abrir esa imagen*'))
Shot 'imagen-que-falta'
$button = Named 'Elegir imagen*'
Check 'hay-boton-de-elegir' ($null -ne $button)
if ($button) {
    $r = $button.Current.BoundingRectangle; [T]::Click([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2))
    $shown = WaitFor { [T]::Seen($picker) } 20
    Start-Sleep -Seconds 2; Shot 'elegir-imagen'
    Check 'sale-la-ventana-de-windows' ($shown -and [T]::GetForegroundWindow() -eq [T]::ByTitle($picker))
    [System.Windows.Forms.SendKeys]::SendWait($photo); Start-Sleep -Seconds 1; Shot 'escrita'; [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
    $kept = WaitFor { $c = Config; $c.desktop.image_path -eq $photo -and $c.desktop.wallpaper -eq 'image' } 15
    Check 'la-imagen-queda-elegida' $kept (Config).desktop.image_path
    Check 'y-vuelve-el-director' (WaitFor { [T]::Seen($director) -and -not [T]::Seen($picker) } 15)
    Start-Sleep -Seconds 2
    Shot 'imagen-elegida'
}

# «apagar» solo abre el menú, con esa fila lista. Aquí no se mantiene nada pulsado.
OpenAt 'director'
[System.Windows.Forms.SendKeys]::SendWait('apagar'); Start-Sleep -Seconds 4; Shot 'buscar-apagar'
[System.Windows.Forms.SendKeys]::SendWait('{ENTER}'); $clock = [Diagnostics.Stopwatch]::StartNew()
# En una máquina lenta, con el Director entero a 1080p y sin gráfica, puede tardar más de diez segundos.
$row = Named 'Apagar: mant*' 30; Dato 'tarda en abrir el menú (ms)' $clock.ElapsedMilliseconds
Check 'apagar-abre-su-menu' ($null -ne $row -and (WaitFor { $row.Current.HasKeyboardFocus } 8))
Shot 'menu-apagar'
Check 'y-no-apaga-nada' ([bool](Get-Process LightDesktop -ErrorAction SilentlyContinue))
CloseLightDesktop

# Instalarlo, abrir el instalado y quitarlo con la orden que usa Windows.
$listed = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\LightDesktop'
$folder = Join-Path $env:LOCALAPPDATA 'Programs\LightDesktop'; $there = Join-Path $folder 'LightDesktop.exe'
Start-Process $Exe -ArgumentList '--install' -NoNewWindow -Wait
$entry = Get-ItemProperty $listed -ErrorAction SilentlyContinue
Check 'sale-en-aplicaciones-instaladas' ($entry.DisplayName -eq 'LightDesktop' -and $entry.UninstallString -eq "`"$there`" --uninstall") "$($entry.DisplayName) $($entry.DisplayVersion) · $($entry.EstimatedSize) KB"
Start-Process $there; $up = WaitFor { [T]::Seen('LightDesktop Bar') } 40; Start-Sleep -Seconds 3
Check 'el-instalado-arranca' $up
$watch = [Diagnostics.Stopwatch]::StartNew()
$p = Start-Process $there -ArgumentList '--uninstall' -PassThru; $done = $p.WaitForExit(40000)
Check 'se-desinstala' ($done -and $p.ExitCode -eq 0) "$($watch.ElapsedMilliseconds) ms, código $($p.ExitCode)"
Check 'se-cierra-el-que-estaba-abierto' (WaitFor { -not (Get-Process LightDesktop -ErrorAction SilentlyContinue) } 5)
Check 'no-queda-el-programa' (-not (Test-Path $folder)) "$(@(Get-ChildItem $folder -ErrorAction SilentlyContinue).Name -join ', ')"
Check 'ni-en-la-lista' (-not (Test-Path $listed))
$run = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue).LightDesktop
Check 'ni-arranca-con-windows' (-not $run) $run
Check 'vuelve-la-barra-de-windows' (WaitFor { [T]::IsShown('Shell_TrayWnd') } 10)
Check 'los-ajustes-se-quedan' ((Config).desktop.image_path -eq $photo)
Finish
