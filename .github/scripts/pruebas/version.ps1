# Una versión nueva que no consigue arrancar: vuelve la anterior sola, no se reinstala sola y, si se
# pide, se puede volver a poner. Todo contra un GitHub de mentira y sobre una copia del programa.
param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1')
$dir = Join-Path $Out 'version'; New-Item -ItemType Directory -Force $dir | Out-Null
$prog = Join-Path $dir 'LightDesktop.exe'; $new = Join-Path $dir 'nueva.bin'; $broken = Join-Path $dir 'rota.bin'
Copy-Item $Exe $prog -Force; Copy-Item $Exe $new -Force
$mark = [Text.Encoding]::ASCII.GetBytes('LIGHTDESKTOP-VERSION-DE-PRUEBA')
$stream = [IO.File]::Open($new, 'Append'); $stream.Write($mark, 0, $mark.Length); $stream.Close()
[IO.File]::WriteAllBytes($broken, [byte[]](@(0x4D, 0x5A) + @(7) * 8000))
function Sha([string]$path) { if (Test-Path $path) { (Get-FileHash $path).Hash } else { '' } }
$oldSha = Sha $prog; $newSha = Sha $new
function Publish([string]$tag, [string]$file) {
    if ($script:web) { Stop-Process -Id $script:web.Id -Force -ErrorAction SilentlyContinue }
    $script:web = Start-Process python -ArgumentList "`"$(Join-Path (Split-Path $PSScriptRoot) 'fake_github.py')`"", '47941', $tag, "`"$file`"", "`"$(Join-Path $Out 'version-peticiones.txt')`"" -WindowStyle Hidden -PassThru
    $null = WaitFor { try { (Invoke-WebRequest 'http://127.0.0.1:47941/' -TimeoutSec 2 -SkipHttpErrorCheck).StatusCode -eq 404 } catch { $false } } 20
}
# El proceso que atiende ahora, si no es ninguno de estos.
function Running([int[]]$not = @()) {
    try {
        $id = (Get-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'runtime.json') -Raw | ConvertFrom-Json).pid
        if ($not -notcontains $id -and (Get-Process -Id $id -ErrorAction Stop) -and (Invoke-RestMethod "http://127.0.0.1:$(Port)/health" -TimeoutSec 2)) { return [int]$id }
    } catch {}
    return 0
}
function Next([int[]]$not) { $script:id = 0; $null = WaitFor { $script:id = Running $not; $script:id -ne 0 } 60; return $script:id }
function Update() { try { (State).update } catch { $null } }
function Ask([string]$action) { try { Invoke-RestMethod -Method Post "http://127.0.0.1:$(Port)/api/update" -ContentType 'application/json' -Body "{`"action`":`"$action`"}" -TimeoutSec 10 | Out-Null } catch { Write-Host "$action`: $_" } }

$env:LIGHTDESKTOP_UPDATE_API = 'http://127.0.0.1:47941'; $env:LIGHTDESKTOP_GITHUB_TOKEN = 'token-inventado-de-ci'
try {
    CloseLightDesktop
    '{"first_run_done":true}' | Set-Content (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'config.json') -Encoding utf8
    Publish 'v98.0.0' $broken
    $p = Start-Process $prog '--update-install' -NoNewWindow -Wait -PassThru -RedirectStandardOutput (Join-Path $Out 'version-rota.json')
    Check 'lo que no se abre no se instala' ($p.ExitCode -ne 0 -and (Sha $prog) -eq $oldSha -and -not (Test-Path "$prog.*")) (Get-Content (Join-Path $Out 'version-rota.json') -Raw | ConvertFrom-Json).error

    Publish 'v99.0.0' $new
    Start-Process $prog; $first = Next @()
    $null = WaitFor { (Update).state -in 'ready', 'failed' } 90
    Check 'se instala' ((Update).state -eq 'ready' -and (Sha $prog) -eq $newSha -and (Test-Path "$prog.trial")) (Update).error
    # Se cierra de golpe cada vez que arranca: se relanza sola y, a la tercera, es la anterior.
    Ask 'restart'; $second = Next @($first)
    $was = Sha $prog; Stop-Process -Id $second -Force; $third = Next @($first, $second)
    Check 'se relanza tras cerrarse' ($second -ne 0 -and $third -ne 0 -and $was -eq $newSha -and (Sha $prog) -eq $newSha) "$first -> $second -> $third"
    Stop-Process -Id $third -Force; $fourth = Next @($first, $second, $third)
    Check 'vuelve la anterior' ($fourth -ne 0 -and (Sha $prog) -eq $oldSha -and -not (Test-Path "$prog.trial")) "-> $fourth"
    Start-Sleep -Seconds 1; Shot 'version-aviso'
    Check 'y no se reinstala sola' ((WaitFor { (Update).state -in 'available', 'ready', 'failed' } 60) -and (Update).state -eq 'available' -and (Sha $prog) -eq $oldSha) (Update).state

    # A mano sí, y si aguanta se queda.
    Ask 'install'
    Check 'a mano se instala' ((WaitFor { (Update).state -in 'ready', 'failed' } 60) -and (Sha $prog) -eq $newSha) (Update).state
    Stop-Process -Id $web.Id -Force # la publicada dice ser la 99 y no lo es: se instalaría otra vez
    Ask 'restart'; $fifth = Next @($first, $second, $third, $fourth)
    Check 'si aguanta, se queda' ($fifth -ne 0 -and (WaitFor { -not (Test-Path "$prog.*") } 90) -and (Running) -eq $fifth -and (Sha $prog) -eq $newSha) ((Get-ChildItem $dir).Name -join ' ')
    Shot 'version-final'
    Check 'sin procesos de más' (WaitFor { @(Get-Process LightDesktop).Count -eq 1 } 10)

    # Instalarla encima de la que está en marcha (`--install` desde otra carpeta).
    CloseLightDesktop; Start-Sleep -Seconds 1
    $local = $env:LOCALAPPDATA; $env:LOCALAPPDATA = Join-Path $dir 'local'
    $home2 = Join-Path $env:LOCALAPPDATA 'Programs\LightDesktop\LightDesktop.exe'; $down = Join-Path $dir 'descargas\LightDesktop.exe'
    New-Item -ItemType Directory -Force (Split-Path $home2), (Split-Path $down) | Out-Null
    Copy-Item $Exe $home2; Copy-Item $new $down
    Start-Process $home2; $sixth = Next @($fifth)
    $p = Start-Process $down '--install' -NoNewWindow -Wait -PassThru
    Check 'se instala encima de la que está abierta' ($sixth -ne 0 -and $p.ExitCode -eq 0 -and (Sha $home2) -eq $newSha -and (Running) -eq $sixth) "salida $($p.ExitCode)"
    Start-Process $down '--uninstall' -NoNewWindow -Wait; $env:LOCALAPPDATA = $local

    # Como shell de Windows, lo mismo: vuelve la anterior y sigue siendo el shell, sin abrir Explorer.
    # Entre una caída y el relanzamiento hay unos segundos sin shell. Si en ese hueco lo abre Windows, el
    # guardián se aparta, y hace bien: se repite. Si quien lo abre es LightDesktop, es un fallo.
    $log = Join-Path $env:LIGHTDESKTOP_DATA_DIR 'shell.log'; $seen = @($fifth, $sixth)
    foreach ($try in 1..2) {
        CloseLightDesktop; Start-Sleep -Seconds 1; Remove-Item (Join-Path $env:LIGHTDESKTOP_DATA_DIR 'shell-early-crashes') -ErrorAction SilentlyContinue
        if ((Sha $prog) -ne $newSha) { Copy-Item $new $prog -Force }
        Copy-Item $Exe "$prog.old" -Force; "99.0.0`n0`nLightDesktop.exe.old`n" | Set-Content "$prog.trial" -NoNewline -Encoding ascii
        & taskkill.exe /f /im explorer.exe 2>&1 | Out-Null; Start-Sleep -Seconds 3
        Start-Process $prog '--shell'
        foreach ($i in 1..2) { $id = Next $seen; $seen += $id; if ($id) { Stop-Process -Id $id -Force } }
        $last = Next $seen
        $shell = try { (State).shell.active } catch { $false }
        $others = @(Get-CimInstance Win32_Process -Filter "Name='explorer.exe'")
        foreach ($e in $others) { Dato "Explorer ha aparecido (intento $try)" "$($e.CreationDate.ToString('HH:mm:ss')) · $($e.CommandLine) · lo abre $($e.ParentProcessId) $((Get-Process -Id $e.ParentProcessId -ErrorAction SilentlyContinue).ProcessName)" }
        $ours = @($others | Where-Object { Select-String -Path $log -SimpleMatch "[$($_.ParentProcessId)]" -Quiet }).Count
        if ($last -ne 0 -or -not $others -or $ours) { break }
    }
    Check 'como shell también vuelve la anterior' ($last -ne 0 -and (Sha $prog) -eq $oldSha -and $shell -and -not $others) "$($seen -join ' -> ') -> $last · es el shell: $shell · Explorer: $($others.Count), de LightDesktop: $ours"
    Shot 'version-shell'
    Get-Content $log -ErrorAction SilentlyContinue | Out-Host
} catch { Broken $_ } finally {
    if ($web) { Stop-Process -Id $web.Id -Force -ErrorAction SilentlyContinue }
    CloseLightDesktop
    $env:LIGHTDESKTOP_UPDATE_API = $null; $env:LIGHTDESKTOP_GITHUB_TOKEN = $null
    Start-Process $Exe '--restore' -Wait
    Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
}
Finish
