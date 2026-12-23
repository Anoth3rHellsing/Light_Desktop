# Diagnóstico temporal: memoria y CPU con el Director cerrado, después de abrirlo varias veces.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
function Post([string]$path, $body = @{}) { Invoke-RestMethod "http://127.0.0.1:$(Port)$path" -Method Post -ContentType 'application/json' -Body ($body | ConvertTo-Json) -TimeoutSec 10 | Out-Null }
$new = $Exe; $old = Join-Path $Out 'anterior.exe'
Invoke-WebRequest 'https://github.com/Anoth3rHellsing/Light_Desktop/releases/download/v0.2.275/LightDesktop.exe' -OutFile $old
$env:LIGHTDESKTOP_NEWS = 'off'
function Proc() { Get-Process | Where-Object { $_.Path -eq $script:Exe } | Sort-Object WorkingSet64 -Descending | Select-Object -First 1 }
function Row([string]$when) { $p = Proc; $u = (State).ui; "$when privada $([math]::Round($p.PrivateMemorySize64 / 1MB)) MB, en uso $([math]::Round($p.WorkingSet64 / 1MB)), manejadores $($p.HandleCount), hilos $($p.Threads.Count), escritorio $($u.desktop_frames), director $($u.director_frames), cpu $([math]::Round($p.TotalProcessorTime.TotalSeconds, 1)) s" }
foreach ($round in @(@('anterior', $old), @('nueva', $new), @('anterior', $old), @('nueva', $new))) {
    Get-Process | Where-Object { $_.Path -in $old, $new } | Stop-Process -Force; Start-Sleep -Seconds 3
    $script:Exe = $round[1]; StartLightDesktop @{}; Start-Sleep -Seconds 10
    Dato $round[0] (Row 'recién abierto:')
    for ($i = 1; $i -le 8; $i++) {
        foreach ($tab in 'director', 'library', 'ajustes') { $null = Post '/api/open' @{ tab = $tab }; Start-Sleep -Seconds 2 }
        $null = Post '/api/close' @{}; Start-Sleep -Seconds 2; $a = Row "vuelta $i, a los 2 s:"; Start-Sleep -Seconds 10
        Dato $round[0] $a; Dato $round[0] (Row "vuelta $i, a los 12 s:")
    }
    Start-Sleep -Seconds 40; Dato $round[0] (Row 'al minuto:')
}
Get-Process | Where-Object { $_.Path -eq $old } | Stop-Process -Force
Finish
