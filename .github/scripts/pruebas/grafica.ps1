# La elección de gráfica es solo de LightDesktop: ni se hereda de la versión que lo abre ni pasa a los programas
# que abre él. La máquina de pruebas no tiene gráfica, así que cuál elige no se puede mirar aquí.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
function Mcp([string]$method, $params) {
    $body = @{ jsonrpc = '2.0'; id = 1; method = $method; params = $params } | ConvertTo-Json -Depth 8
    Invoke-RestMethod "http://127.0.0.1:$(Port)/mcp" -Method Post -Body $body -ContentType 'application/json' -TimeoutSec 10
}
$seen = Join-Path $Out 'entorno.txt'; $link = Join-Path ([Environment]::GetFolderPath('Programs')) 'LDGrafica.lnk'
try {
    $app = BuildApp 'LDGrafica' 'using System; using System.IO; class P { static void Main(string[] a) { File.WriteAllText(a[0], "[" + Environment.GetEnvironmentVariable("WGPU_POWER_PREF") + "]"); } }'
    $s = (New-Object -ComObject WScript.Shell).CreateShortcut($link); $s.TargetPath = $app; $s.Arguments = "`"$seen`""; $s.Save()
    foreach ($case in @('low', '[]'), @('high', '[high]')) {
        # Así lo dejaba apuntado la versión anterior al dar paso a la nueva.
        $env:WGPU_POWER_PREF = $case[0]; Remove-Item $seen -ErrorAction SilentlyContinue
        StartLightDesktop @{ mcp = @{ allow_launch = $true } }
        $null = WaitFor { $r = Mcp 'tools/call' @{ name = 'app_launch'; arguments = @{ app = 'LDGrafica' } }; -not $r.result.isError } 30
        $null = WaitFor { Test-Path $seen } 15; Start-Sleep -Milliseconds 500
        $got = Get-Content $seen -Raw -ErrorAction SilentlyContinue
        Check "con $($case[0]) heredado, los programas reciben" ($got -eq $case[1]) "$got, y toca $($case[1])"
        Check 'dibuja' ([bool](State).own_memory.drawn_with) (State).own_memory.drawn_with
    }
} catch { Broken $_ } finally { Remove-Item Env:WGPU_POWER_PREF -ErrorAction SilentlyContinue; Remove-Item $link -ErrorAction SilentlyContinue }
Finish
