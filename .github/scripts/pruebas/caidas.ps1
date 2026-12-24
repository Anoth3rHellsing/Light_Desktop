# Qué pasa al perder la gráfica, tal como está hoy (diagnóstico temporal).
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
$order = Join-Path $Out 'caida.txt'; $env:LIGHTDESKTOP_CRASH_FILE = $order; $env:RUST_BACKTRACE = '1'
@{ first_run_done = $true } | ConvertTo-Json | Set-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Encoding utf8
$err = Join-Path $Out 'stderr.txt'
function Launch() {
    CloseLightDesktop
    $script:p = Start-Process $Exe -RedirectStandardError $err -PassThru; $null = $p.Handle
    $null = WaitFor { [T]::Seen('LightDesktop Bar') } 40; Start-Sleep -Seconds 5
}
function Report([string]$name) {
    Dato $name ("vivo: {0}, código: {1}, barra de Windows: {2}" -f (-not $p.HasExited), $(if ($p.HasExited) { '0x{0:x8}' -f $p.ExitCode }), [T]::IsShown('Shell_TrayWnd'))
    Dato "$name stderr" ((Get-Content $err -Raw) -replace '\s+', ' ')
}
foreach ($what in 'gpu', 'gpu', 'panic', 'native') {
    Launch; Set-Content $order $what
    $gone = WaitFor { $p.HasExited } 20
    Report $what; Shot "tras-$what"
}
Launch
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W { [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l); }
"@
foreach ($w in 4, 0x12, 7) { [void][W]::PostMessageW([IntPtr]0xffff, 0x218, [IntPtr]$w, [IntPtr]0); Start-Sleep -Seconds 2 }
Report 'WM_POWERBROADCAST'
$cards = @(Get-PnpDevice -Class Display -PresentOnly -ErrorAction SilentlyContinue)
Dato 'gráficas' ($cards | ForEach-Object { "$($_.FriendlyName) $($_.Status)" })
Dato 'dxcap' ([bool](Get-Command dxcap -ErrorAction SilentlyContinue))
foreach ($card in $cards) {
    pnputil /disable-device $card.InstanceId | Out-Host; Start-Sleep -Seconds 6
    Report "sin $($card.FriendlyName)"
    pnputil /enable-device $card.InstanceId | Out-Host; Start-Sleep -Seconds 8
    Report "con $($card.FriendlyName)"
}
Shot 'final'
Finish
