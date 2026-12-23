# El tamaño de texto de Windows (Accesibilidad › Tamaño del texto) en la barra, el panel del reloj y los
# avisos: se nota sin reiniciar, cada cosa crece hasta su tope, y al quitarlo todo vuelve a como estaba.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class X {
    [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Ri, B; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
    public static int[] Rect(IntPtr h) { R r; GetWindowRect(h, out r); return new int[] { r.L, r.T, r.Ri, r.B }; }
}
"@
$env:LIGHTDESKTOP_NEWS = 'off'
$bar = 'LightDesktop Bar'; $panel = 'LightDesktop Panel'; $toasts = 'LightDesktop Avisos'
$key = 'HKCU:\Software\Microsoft\Accessibility'; $made = -not (Test-Path $key)
$old = (Get-ItemProperty $key -Name TextScaleFactor -ErrorAction SilentlyContinue).TextScaleFactor
function SetText([int]$percent) { if (-not (Test-Path $key)) { New-Item $key -Force | Out-Null }; Set-ItemProperty $key -Name TextScaleFactor -Value $percent -Type DWord }
function UnsetText() { if ($null -ne $old) { SetText $old } else { Remove-ItemProperty $key -Name TextScaleFactor -ErrorAction SilentlyContinue } }
function Box([string]$title) { ,[X]::Rect([T]::ByTitle($title)) }
function Wide([string]$title) { $r = Box $title; $r[2] - $r[0] }
function Tall([string]$title) { $r = Box $title; $r[3] - $r[1] }
function Notify() { Invoke-RestMethod "http://127.0.0.1:$(Port)/api/notify" -Method Post -ContentType 'application/json' -Body '{"title":"Copia terminada","message":"Todo guardado.","seconds":25}' | Out-Null }
function Near([double]$a, [double]$b) { [math]::Abs($a - $b) -le 2 }

# Lo que mide todo con ese tamaño ya puesto: la barra y su hueco, un aviso y el panel.
function Measure([string]$name) {
    $m = [ordered]@{ texto = (State).ui.text_scale; barra = Tall $bar; hueco = @((State).shell.work_areas)[0][1] }
    Notify; $null = WaitFor { [T]::Seen($toasts) } 6; Start-Sleep -Milliseconds 700; $m.aviso = Wide $toasts
    # El reloj está al final de la barra: si el ratón no acertara con ella ampliada, no se abriría.
    $b = Box $bar; [T]::Click($b[2] - 50, [int](($b[1] + $b[3]) / 2))
    $null = WaitFor { [T]::Seen($panel) } 6; Start-Sleep -Milliseconds 900; $p = Box $panel; $t = Box $toasts
    $m.panel = $p[2] - $p[0]; $m.debajo = $p[1] -ge $b[3]; $m.dentro = $p[0] -ge 0 -and $p[2] -le 1920 -and $p[3] -le 1080
    $m.sin_pisarse = -not [T]::Seen($toasts) -or $t[2] -le $p[0]
    Shot $name; [T]::Tap(0x1B); $null = WaitFor { -not [T]::Seen($panel) } 5
    $null = WaitFor { -not [T]::Seen($toasts) } 30
    Dato $name $m
    return $m
}
function PanelFits($m, [double]$zoom) { (Near $m.panel (340 * $zoom)) -or (Near $m.panel (673 * $zoom)) }

try {
    UnsetText; if ($null -ne $old) { SetText 100 }
    StartLightDesktop @{ bar = @{ own_panel = $true } }
    $plain = Measure 'texto-100'
    Check 'texto-100-como-siempre' ($plain.barra -eq 44 -and $plain.hueco -eq 44 -and (Near $plain.aviso 380) -and (PanelFits $plain 1)) ($plain | ConvertTo-Json -Compress)

    $clock = [Diagnostics.Stopwatch]::StartNew(); SetText 150
    $live = WaitFor { (Tall $bar) -eq 66 -and @((State).shell.work_areas)[0][1] -eq 66 } 10
    Check 'texto-se-nota-sin-reiniciar' $live "barra: $(Tall $bar) · hueco: $(@((State).shell.work_areas)[0][1]) · $($clock.ElapsedMilliseconds) ms"
    $m = Measure 'texto-150'
    Check 'texto-150' ($m.barra -eq 66 -and (Near $m.aviso 570) -and (PanelFits $m 1.5) -and $m.debajo -and $m.dentro -and $m.sin_pisarse) ($m | ConvertTo-Json -Compress)

    # La barra se queda en la mitad más; lo que sale un momento crece hasta donde quepa.
    SetText 225; $null = WaitFor { (State).ui.text_scale -eq 225 } 10
    $m = Measure 'texto-225'
    Check 'texto-225' ($m.barra -eq 66 -and $m.hueco -eq 66 -and (Near $m.aviso 855) -and (PanelFits $m (1920 / 1083)) -and $m.debajo -and $m.dentro -and $m.sin_pisarse) ($m | ConvertTo-Json -Compress)

    # En reposo no cuesta: ni un dibujo de más por tener el texto grande.
    Start-Sleep -Seconds 3; $a = (State).ui; Start-Sleep -Seconds 10; $b = (State).ui
    Dato 'texto-en-reposo' @{ segundos = 10; barra = $b.frames - $a.frames; escritorio = $b.desktop_frames - $a.desktop_frames }

    # Sin el valor, que es como viene Windows.
    Remove-ItemProperty $key -Name TextScaleFactor -ErrorAction SilentlyContinue
    $back = WaitFor { (Tall $bar) -eq 44 -and @((State).shell.work_areas)[0][1] -eq 44 } 10
    Check 'texto-vuelve-a-lo-de-antes' ($back -and (Wide $bar) -eq 1920) "barra: $((Box $bar) -join ',') · hueco: $(@((State).shell.work_areas)[0][1])"
    Start-Sleep -Seconds 3; $a = (State).ui; Start-Sleep -Seconds 10; $b = (State).ui
    Dato 'texto-en-reposo-al-100' @{ segundos = 10; barra = $b.frames - $a.frames; escritorio = $b.desktop_frames - $a.desktop_frames }
} finally {
    UnsetText
    CloseLightDesktop
    if ($made) { Remove-Item $key -Force -ErrorAction SilentlyContinue }
}
Finish
