param([string]$Exe, [string]$Out)
. (Join-Path $PSScriptRoot 'comun.ps1'); . (Join-Path $PSScriptRoot '..\mem-comun.ps1')
# Con las tres bibliotecas de verdad cargables: Mesa hace de controlador de Vulkan y de OpenGL.
$zip = Join-Path $env:RUNNER_TEMP 'mesa.7z'
Invoke-WebRequest 'https://github.com/pal1000/mesa-dist-win/releases/download/25.0.1/mesa3d-25.0.1-release-msvc.7z' -OutFile $zip
$mesa = Join-Path $env:RUNNER_TEMP 'mesa'; & 7z x $zip "-o$mesa" -y | Select-Object -Last 3 | Out-Host
$x64 = Join-Path $mesa 'x64'; Get-ChildItem $x64 -Recurse -Include *.json, opengl32.dll, *wgl*.dll, vulkan_lvp.dll | ForEach-Object { Write-Host "  $($_.FullName) $($_.Length)" }
if (-not (Test-Path "$env:WINDIR\System32\vulkan-1.dll")) { Dato 'vulkan-1.dll' 'no está'; Invoke-WebRequest 'https://sdk.lunarg.com/sdk/download/1.4.304.0/windows/vulkan-runtime-components.zip' -OutFile "$env:RUNNER_TEMP\vk.zip"; Expand-Archive "$env:RUNNER_TEMP\vk.zip" "$env:RUNNER_TEMP\vk" -Force; Get-ChildItem "$env:RUNNER_TEMP\vk" -Recurse -Filter vulkan-1.dll | ForEach-Object { Write-Host "  $($_.FullName)" }; $dll = Get-ChildItem "$env:RUNNER_TEMP\vk" -Recurse -Filter vulkan-1.dll | Where-Object FullName -like '*x64*' | Select-Object -First 1; if ($dll) { Copy-Item $dll.FullName "$env:WINDIR\System32\vulkan-1.dll" } }
$icd = Get-ChildItem $x64 -Recurse -Filter 'lvp_icd*.json' | Select-Object -First 1
if ($icd) { New-Item 'HKLM:\SOFTWARE\Khronos\Vulkan\Drivers' -Force | Out-Null; New-ItemProperty 'HKLM:\SOFTWARE\Khronos\Vulkan\Drivers' -Name $icd.FullName -Value 0 -PropertyType DWord -Force | Out-Null }
# OpenGL como lo pone un fabricante: un controlador apuntado en el registro.
Copy-Item (Join-Path $x64 'libgallium_wgl.dll') "$env:WINDIR\System32\mesadrv.dll" -Force
Get-ChildItem $x64 -Filter *.dll | Where-Object Name -ne 'opengl32.dll' | Copy-Item -Destination "$env:WINDIR\System32" -ErrorAction SilentlyContinue
$key = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\OpenGLDrivers\MSOGL'; New-Item $key -Force | Out-Null
New-ItemProperty $key -Name DLL -Value 'mesadrv.dll' -PropertyType String -Force | Out-Null; foreach ($n in @(@('DriverVersion', 1), @('Flags', 1), @('Version', 2))) { New-ItemProperty $key -Name $n[0] -Value $n[1] -PropertyType DWord -Force | Out-Null }
$new = $Exe; $old = Old; $env:GALLIUM_DRIVER = 'llvmpipe'
# LD_SOFT deja que la elección una a una acepte el Vulkan por software, como si fuera una tarjeta.
$cases = @(@('v470', $old, @{}), @('nueva, una a una', $new, @{ LD_SOFT = '1' }))
foreach ($v in $cases + $cases + $cases) {
    Swap $v[1]; foreach ($k in $v[2].Keys) { Set-Item "env:$k" $v[2][$k] }
    StartLightDesktop @{}; Start-Sleep -Seconds 10
    foreach ($k in $v[2].Keys) { Remove-Item "env:$k" }
    Row $v[0] 'quieto'; Walk-Library; Row $v[0] 'biblioteca recorrida'; Post '/api/close' @{} | Out-Null; Start-Sleep -Seconds 6; Row $v[0] 'cerrado'
    Write-Host "    módulos: $((Mine).Modules | Where-Object { $_.ModuleName -match 'vulkan|d3d|gallium|opengl|dxgi|warp|lvp|mesa' } | ForEach-Object ModuleName)"
}
Finish
