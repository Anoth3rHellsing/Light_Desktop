# Diagnóstico (no se fusiona): qué prueba deja a Explorer sin su barra. $Exe, $Out y $names vienen de fuera.
. (Join-Path $PSScriptRoot 'pruebas\comun.ps1')
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$from = Get-Date
function Bar([string]$when) {
    $h = [T]::ByClass('Shell_TrayWnd'); $e = Get-Process explorer -ErrorAction SilentlyContinue | Sort-Object StartTime
    $inside = try { $all = [System.Windows.Automation.AutomationElement]::FromHandle($h).FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition); "$($all.Count): $(@($all | Select-Object -First 6 | ForEach-Object { $_.Current.ClassName }) -join ',')" } catch { "$_" }
    $stuck = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StuckRects3' -ErrorAction SilentlyContinue).Settings
    $modules = @($e | ForEach-Object { $_.Modules } | Where-Object { $_.ModuleName -match '(?i)taskbar|xaml|ExplorerExtensions' } | ForEach-Object { $_.ModuleName } | Sort-Object -Unique) -join ','
    Dato "barra · $when" ([ordered]@{ a_la_vista = [T]::IsShown('Shell_TrayWnd'); dentro = $inside; guardado = "$($stuck[8])"; trabajo = "$([System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea)"; explorer = "$($e.Count), hace $([int]((Get-Date) - $e[0].StartTime).TotalSeconds) s"; modulos = $modules })
    Shot ("barra-" + ($when -replace '[^a-z0-9]+', '-'))
}
$keys = 'HKCU\Software\Microsoft\Windows\CurrentVersion', 'HKCU\Software\Microsoft\Windows NT\CurrentVersion', 'HKCU\Control Panel', 'HKCU\Software\Classes', 'HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon', 'HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer', 'HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies'
function Registry() {
    $found = @{}
    foreach ($key in $keys) {
        $file = Join-Path $env:TEMP 'diag.reg'; & reg.exe export $key $file /y 2>&1 | Out-Null; $at = ''
        foreach ($line in [IO.File]::ReadAllText($file) -replace "\\\r\n\s*", '' -split "`r`n") { if ($line.StartsWith('[')) { $at = $line } elseif ($line) { $found["$at $(($line -split '=')[0])"] = $line } }
    }
    $found
}
function Changes($a, $b) {
    foreach ($k in ($b.Keys | Sort-Object)) { if ($a[$k] -ne $b[$k] -and $k -notmatch 'UserAssist|RecentDocs|SessionInfo|FeatureUsage|MuiCache|BagMRU|\\Bags|CloudStore|ContentDelivery|Search\\|IrisService|Diagnostics|AppModel') { Write-Host "[CAMBIO] $k : $("$($a[$k])".Substring(0, [math]::Min(110, "$($a[$k])".Length))) => $("$($b[$k])".Substring(0, [math]::Min(110, "$($b[$k])".Length)))" } }
    foreach ($k in ($a.Keys | Sort-Object)) { if (-not $b.ContainsKey($k) -and $k -notmatch 'UserAssist|RecentDocs|SessionInfo|FeatureUsage|MuiCache|BagMRU|\\Bags|CloudStore|Search\\') { Write-Host "[QUITADO] $k" } }
}
# Lo mismo que hace `pruebas.ps1` entre una y otra.
function Fresh([switch]$Restore) {
    Get-CimInstance Win32_Process -Filter "Name='LightDesktop.exe'" | Sort-Object { $_.CommandLine -notmatch '--shell-guard' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    if ($Restore) { $r = Start-Process $Exe -ArgumentList '--restore' -PassThru; $null = $r.WaitForExit(15000) }
    Stop-Process -Name explorer -Force -ErrorAction SilentlyContinue; Start-Sleep -Seconds 3
    if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe }
    Start-Sleep -Seconds 8
}
Bar 'al empezar'; Fresh; Bar 'explorer nuevo'
$before = Registry
foreach ($name in $names) {
    $dir = Join-Path $Out $name; New-Item -ItemType Directory -Force $dir | Out-Null
    $saved = $env:LIGHTDESKTOP_DATA_DIR; Remove-Item Env:LIGHTDESKTOP_DATA_DIR
    $p = Start-Process pwsh -ArgumentList "-NoProfile -STA -File `"$(Join-Path $PSScriptRoot "pruebas\$name.ps1")`" -Exe `"$Exe`" -Out `"$dir`"" -PassThru -RedirectStandardOutput (Join-Path $dir 'salida.txt'); $null = $p.Handle; $null = $p.WaitForExit(360000)
    Bar "tras $name, tal cual"
    Fresh -Restore; $env:LIGHTDESKTOP_DATA_DIR = $saved
    Bar "tras $name"
    $now = Registry; Write-Host "--- registro tras $name"; Changes $before $now; $before = $now
}
Fresh; Bar 'otro explorer'
Get-WinEvent -FilterHashtable @{ LogName = 'Application'; StartTime = $from } -ErrorAction SilentlyContinue | Where-Object { $_.Id -in 1000, 1001, 1002, 1026 -and $_.Message -match '(?i)explorer|taskbar|shell' } | Select-Object -First 12 | ForEach-Object { Write-Host "[SUCESO] $($_.TimeCreated.ToString('HH:mm:ss')) $($_.Id) $(($_.Message -replace '\s+', ' ').Substring(0, 300))" }
Finish
