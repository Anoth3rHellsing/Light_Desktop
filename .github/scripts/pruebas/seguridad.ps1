# El servidor local: contesta a los programas de este equipo como dice el README, y aguanta
# peticiones mal hechas, lentas o de quien no debe.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
Add-Type @"
using System; using System.IO; using System.Net.Sockets; using System.Runtime.InteropServices; using System.Text;
public static class Raw {
    public static TcpClient Open(int port, string text) { var c = new TcpClient("127.0.0.1", port); var b = Encoding.UTF8.GetBytes(text); c.GetStream().Write(b, 0, b.Length); return c; }
    // El código de la respuesta; 0 si no contesta en ese tiempo.
    public static int Status(TcpClient c, int ms) {
        try { var s = c.GetStream(); s.ReadTimeout = ms; var line = new StreamReader(s).ReadLine(); return line == null ? 0 : int.Parse(line.Split(' ')[1]); } catch (Exception) { return 0; } finally { c.Close(); }
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll")] static extern IntPtr CreateRemoteThread(IntPtr p, IntPtr a, IntPtr s, IntPtr start, IntPtr arg, uint flags, IntPtr id);
    [DllImport("user32.dll")] public static extern int GetGuiResources(IntPtr p, int kind);
    public static bool WindowsBar() { return IsWindowVisible(FindWindowW("Shell_TrayWnd", null)); }
    // Un fallo de los que no avisan: un hilo que ejecuta donde no hay nada.
    public static bool Crash(int pid) { return CreateRemoteThread(OpenProcess(0x1FFFFF, false, pid), IntPtr.Zero, IntPtr.Zero, new IntPtr(16), IntPtr.Zero, 0, IntPtr.Zero) != IntPtr.Zero; }
    public static int Ask(int port, string text) { return Status(Open(port, text.Replace("|", "\r\n")), 8000); }
}
"@
StartLightDesktop @{}
$port = Port; $base = "http://127.0.0.1:$port"
$app = Get-Process LightDesktop | Select-Object -First 1
function Alive() { -not (Get-Process -Id $app.Id -ErrorAction SilentlyContinue).HasExited -and [Raw]::Ask($port, 'GET /health HTTP/1.1||') -eq 200 }
function Widget([string]$id) { @((State).widgets | Where-Object { $_.id -eq $id }).Count -eq 1 }

# --- Los programas de siempre, tal como los explica el README ---
$body = '{"id":"@","title":"Copia de seguridad","progress":0.4}'
Invoke-RestMethod -Method Post -Uri "$base/api/widget" -ContentType 'application/json' -Body $body.Replace('@', 'ps7') | Out-Null
Check 'PowerShell 7' (Widget 'ps7')
powershell.exe -NoProfile -Command "Invoke-RestMethod -Method Post -Uri $base/api/widget -ContentType 'application/json' -Body '$($body.Replace('@', 'ps5'))'" | Out-Null
Check 'Windows PowerShell' (Widget 'ps5')
$json = Join-Path $Out 'cuerpo.json'; Set-Content $json $body.Replace('@', 'curl') -Encoding utf8NoBOM -NoNewline
$code = curl.exe -s -o NUL -w '%{http_code}' -X POST "$base/api/widget" -H 'Content-Type: application/json' -d "@$json"
Check 'curl' ($code -eq '200' -and (Widget 'curl')) $code
Set-Content $json ('{"id":"grande","title":"Texto largo","text":"' + ('x' * 900000) + '"}') -Encoding utf8NoBOM -NoNewline
$code = curl.exe -s -o NUL -w '%{http_code}' -H 'Transfer-Encoding: chunked' -d "@$json" "$base/api/widget"
Check 'curl, casi un mega por trozos y sin decir el tipo' ($code -eq '200' -and (Widget 'grande')) $code
powershell.exe -NoProfile -Command "Invoke-RestMethod -Method Post -Uri $base/api/widget -ContentType 'application/json' -Body (Get-Content '$json' -Raw).Replace('grande','grande5')" | Out-Null
Check 'Windows PowerShell, casi un mega' (Widget 'grande5')
'{"session_id":"ci-hook","cwd":"C:\\repos\\demo","hook_event_name":"UserPromptSubmit","prompt":"Hola"}' | & $Exe hook | Out-Null
Check 'hook' (WaitFor { @((State).sessions | Where-Object { $_.id -eq 'ci-hook' }).Count -eq 1 } 8)
$lines = '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}', '{"jsonrpc":"2.0","method":"notifications/initialized"}',
    '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"widget_set","arguments":{"id":"stdio","title":"Por stdio"}}}'
$answers = @($lines | & $Exe mcp | ConvertFrom-Json)
Check 'mcp por stdio' ($answers.Count -eq 2 -and $answers[1].id -eq 2 -and -not $answers[1].result.isError -and (Widget 'stdio')) "$($answers.Count) respuestas"
$init = Invoke-RestMethod -Method Post -Uri "$base/mcp" -ContentType 'application/json' -Headers @{ Accept = 'application/json, text/event-stream' } -Body $lines[0]
Check 'mcp por http' ($init.result.serverInfo.name -eq 'lightdesktop')
Check 'por nombre' ((Invoke-RestMethod "http://localhost:$port/health").name -eq 'LightDesktop')

# --- Lo que no se atiende ---
Check 'solo con su nombre' ([Raw]::Ask($port, "GET /api/state HTTP/1.1|Host: panel.example:$port||") -eq 403)
Check 'mirar no abre nada' ([Raw]::Ask($port, "GET /api/open HTTP/1.1|Host: localhost||") -eq 404 -and -not (State).ui.director_open)
$sizes = @('1048577', '70368744177664', '18446744073709551615', '99999999999999999999') | ForEach-Object { [Raw]::Ask($port, "POST /api/widget HTTP/1.1|Host: localhost|Content-Length: $_||{") }
Check 'tamaños sin sentido' (@($sizes | Where-Object { $_ -ne 413 }).Count -eq 0 -and (Alive)) ($sizes -join ' ')
$slow = [Raw]::Open($port, "POST /api/widget HTTP/1.1`r`nHost: localhost`r`nContent-Length: 5000`r`n`r`n{")
$clock = [Diagnostics.Stopwatch]::StartNew(); $others = @(1..5 | ForEach-Object { [Raw]::Ask($port, 'GET /health HTTP/1.1||') })
Check 'una petición lenta no para a las demás' (@($others | Where-Object { $_ -ne 200 }).Count -eq 0 -and $clock.Elapsed.TotalSeconds -lt 8) ("{0} · {1:0.0} s" -f ($others -join ' '), $clock.Elapsed.TotalSeconds)
Check 'y se le acaba el tiempo' ([Raw]::Status($slow, 30000) -eq 408)
# Conexiones que se cortan en cualquier momento.
foreach ($text in '', 'GET', "GET /health HTTP/1.1`r`n`r`n", "POST /mcp HTTP/1.1`r`nContent-Length: 900`r`n`r`n{") {
    1..25 | ForEach-Object { $c = [Raw]::Open($port, $text); $c.Client.LingerState = New-Object System.Net.Sockets.LingerOption $true, 0; $c.Close() }
}
Check 'conexiones cortadas' (WaitFor { Alive } 15)

# --- Un navegador de verdad ---
$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
$site = Join-Path $Out 'pagina'; New-Item -ItemType Directory -Force $site | Out-Null
Set-Content (Join-Path $site 'index.html') -Encoding utf8 -Value @"
<body><script>
(async () => {
  const at = 'http://127.0.0.1:$port', out = [];
  const go = async (name, path, how) => { try { const r = await fetch(at + path, how); out.push(name + '=' + r.type); } catch (e) { out.push(name + '=error'); } };
  await go('leer', '/api/state');
  await go('escribir', '/api/widget', { method: 'POST', mode: 'no-cors', body: '{"id":"pagina","title":"Desde una página"}' });
  await go('json', '/api/widget', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{"id":"pagina","title":"Desde una página"}' });
  const mb = new Blob([new Uint8Array(1 << 20)]), gb = new Blob(Array(1024).fill(mb)), tb = new Blob(Array(1024).fill(gb));
  await go('grande', '/api/widget', { method: 'POST', mode: 'no-cors', body: new Blob(Array(64).fill(tb)) });
  document.body.textContent = 'fin ' + out.join(' ');
})();
</script></body>
"@
$web = Start-Process python -ArgumentList '-m', 'http.server', '9067', '--bind', '127.0.0.1', '--directory', "`"$site`"" -WindowStyle Hidden -PassThru
function Browse([string]$url) {
    $file = Join-Path $Out 'edge.html'; Remove-Item $file -ErrorAction SilentlyContinue
    $p = Start-Process $edge -ArgumentList '--headless=new', '--disable-gpu', '--no-first-run', '--no-proxy-server', "--user-data-dir=`"$(Join-Path $Out 'edge')`"", '--host-resolver-rules="MAP panel.example 127.0.0.1"', '--virtual-time-budget=15000', '--dump-dom', $url -RedirectStandardOutput $file -PassThru
    if (-not $p.WaitForExit(60000)) { Stop-Process -Id $p.Id -Force }
    return "$(Get-Content $file -Raw -ErrorAction SilentlyContinue)"
}
$null = WaitFor { try { (Invoke-WebRequest 'http://127.0.0.1:9067/' -TimeoutSec 2).StatusCode -eq 200 } catch { $false } } 20
$seen = Browse "http://panel.example:$port/api/state"
Check 'Edge: solo con su nombre' ($seen -match 'origen no permitido' -and $seen -notmatch '"shell"') $seen.Substring(0, [Math]::Min(200, $seen.Length)).Trim()
$seen = Browse 'http://panel.example:9067/'
Check 'Edge: la página no lee ni escribe' ($seen -match 'fin leer=error' -and $seen -match 'json=error' -and -not (Widget 'pagina')) ($seen -replace '(?s)<script>.*</script>', '').Trim()
Check 'y LightDesktop sigue en marcha' (Alive)
Stop-Process -Id $web.Id -Force -ErrorAction SilentlyContinue
Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like "*$(Join-Path $Out 'edge')*" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
# Abrir y cerrar muchas veces no deja nada acumulado.
function Used() { $p = Get-Process -Id $app.Id; return @($p.HandleCount, [Raw]::GetGuiResources($p.Handle, 0), [Raw]::GetGuiResources($p.Handle, 1), $p.Threads.Count) }
function Rounds([int]$count) {
    foreach ($i in 1..$count) {
        foreach ($what in 'open', 'close') { Invoke-RestMethod -Method Post "$base/api/$what" -ContentType 'application/json' -Body '{}' -TimeoutSec 20 | Out-Null; Start-Sleep -Milliseconds 350 }
        1..10 | ForEach-Object { $null = State }
    }
    Start-Sleep -Seconds 3
}
Rounds 5; $first = Used; Rounds 25; $last = Used
$grown = 0..3 | ForEach-Object { $last[$_] - $first[$_] }
Check 'nada se acumula' ($grown[0] -lt 100 -and $grown[1] -lt 25 -and $grown[2] -lt 25 -and $grown[3] -lt 10) "identificadores, GDI, USER e hilos: $($first -join ' ') -> $($last -join ' ')"

# Otra cuenta del mismo equipo no es quien ha abierto LightDesktop.
$ask = "-NoProfile -Command `"try { exit [int](Invoke-WebRequest -UseBasicParsing $base/api/state).StatusCode } catch { exit [int]`$_.Exception.Response.StatusCode }`""
$ps = "$env:WINDIR\System32\WindowsPowerShell\v1.0\powershell.exe"
$mine = (Start-Process $ps $ask -WorkingDirectory $env:WINDIR -Wait -PassThru -WindowStyle Hidden).ExitCode
$word = ConvertTo-SecureString "Ci-$([Guid]::NewGuid())" -AsPlainText -Force
try {
    New-LocalUser 'ld-otra' -Password $word | Out-Null
    $p = Start-Process $ps $ask -WorkingDirectory $env:WINDIR -Credential (New-Object PSCredential 'ld-otra', $word) -PassThru; $null = $p.Handle; $null = $p.WaitForExit(60000)
    Check 'solo para quien lo ha abierto' ($mine -eq 200 -and $p.ExitCode -eq 403) "esta cuenta: $mine · otra: $($p.ExitCode)"
} catch { Check 'solo para quien lo ha abierto' $false "$_" } finally { Remove-LocalUser 'ld-otra' -ErrorAction SilentlyContinue }

# Una caída de las que no pasan por el programa: la barra de Windows vuelve sola.
$hidden = WaitFor { -not [Raw]::WindowsBar() } 10
$sent = [Raw]::Crash($app.Id)
Check 'tras una caída vuelve la barra de Windows' ($hidden -and $sent -and (WaitFor { [Raw]::WindowsBar() -and -not (Get-Process -Id $app.Id -ErrorAction SilentlyContinue) } 60)) "escondida antes: $hidden"
Shot 'seguridad-tras-caida'

# --- Lo que se ejecuta para el mantenimiento: solo lo de Windows ---
$mods = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'WindowsPowerShell\Modules\Appx'
$note = Join-Path $Out 'modulo.txt'; $had = Test-Path $mods
if (-not $had) {
    New-Item -ItemType Directory -Force $mods | Out-Null
    "function Get-AppxPackage { 'x' | Add-Content '$note' }`nExport-ModuleMember -Function Get-AppxPackage`n'x' | Add-Content '$note'" | Set-Content (Join-Path $mods 'Appx.psm1') -Encoding utf8
    cmd.exe /c 'set "PSModulePath=" & powershell.exe -NoProfile -Command Get-AppxPackage' | Out-Null
    $control = Test-Path $note; Remove-Item $note -ErrorAction SilentlyContinue
    $read = & $Exe --optimize-read | Out-String
    Check 'el mantenimiento usa los módulos de Windows' ($control -and -not (Test-Path $note) -and ($read | ConvertFrom-Json).ok) "la prueba distingue: $control"
    Remove-Item -Recurse -Force $mods
}
# Con archivos que no son suyos en la misma carpeta, arranca igual.
$beside = Join-Path $Out 'al-lado'; New-Item -ItemType Directory -Force $beside | Out-Null
$copy = Join-Path $beside 'LightDesktop.exe'; Copy-Item $Exe $copy
$known = (Get-Item 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\KnownDLLs').GetValueNames() | ForEach-Object { "$((Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\KnownDLLs').$_)".ToLower() }
$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($Exe))
$names = @([regex]::Matches($text, '(?i)[a-z0-9_-]{3,24}\.dll') | ForEach-Object { $_.Value.ToLower() } | Sort-Object -Unique | Where-Object { $_ -notlike 'api-ms-*' -and $known -notcontains $_ -and (Test-Path "$env:WINDIR\System32\$_") })
foreach ($name in $names) { Set-Content (Join-Path $beside $name) 'no es una biblioteca' }
$p = Start-Process $copy '--version' -NoNewWindow -PassThru -RedirectStandardOutput (Join-Path $Out 'al-lado.txt')
$ended = $p.WaitForExit(20000); if (-not $ended) { Stop-Process -Id $p.Id -Force }
Check 'arranca con otros archivos al lado' ($ended -and $names.Count -gt 0 -and (Get-Content (Join-Path $Out 'al-lado.txt') -Raw) -match '^LightDesktop \d') ($names -join ' ')
Check 'no necesita Visual C++ instalado' ($text -notmatch '(?i)(vcruntime|msvcp)\d+\.dll|api-ms-win-crt-')
Remove-Item -Recurse -Force $beside
Finish
