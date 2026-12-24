param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1'); . (Join-Path $PSScriptRoot '..\mem-comun.ps1')
. (Join-Path $PSScriptRoot '..\virtuales.ps1'); [Screens]::Exact()
$env:LD_BIND = '65536'; $new = $Exe; $old = Old
foreach ($n in 1, 2) {
    if ($n -eq 2) {
        $ok = AddDisplays 1 @('1920x1080'); Dato 'pantallas' "$ok $([Screens]::Names($false) -join ' ')"
        $names = [Screens]::Names($false) | ForEach-Object { ($_ -split '\|')[0] }
        if ($names.Count -lt 2) { $all = [Screens]::Names($true) | ForEach-Object { ($_ -split '\|')[0] }; [Screens]::Put($all[0], 0, 0, 1920, 1080, 0, $true); [Screens]::Put($all[1], 1920, 0, 1920, 1080, 0, $false); [Screens]::Apply(); Start-Sleep -Seconds 3 }
        Dato 'escritorio' ([Screens]::Desk() -join ',')
    }
    foreach ($v in @(@('v470', $old), @('nueva', $new), @('v470', $old), @('nueva', $new))) { Swap $v[1]; StartLightDesktop @{}; Start-Sleep -Seconds 14; Row "$($v[0]) con $n" 'a los 18 s' -Map:($v[0] -eq 'nueva') }
}
RemoveDisplays
Finish
