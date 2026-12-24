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
$new = $Exe; $old = Old
foreach ($dir in (Split-Path $new), (Split-Path $old)) { Get-ChildItem $x64 -Filter *.dll | Where-Object Name -in 'opengl32.dll', 'libgallium_wgl.dll', 'libglapi.dll', 'dxil.dll' | Copy-Item -Destination $dir -Force }
$env:GALLIUM_DRIVER = 'llvmpipe'
foreach ($v in @(@('v470', $old, @{}), @('todas', $new, @{ LD_TURNS = '0' }), @('solo vulkan', $new, @{ WGPU_BACKEND = 'vulkan' }), @('solo dx12 + 64k', $new, @{ WGPU_BACKEND = 'dx12'; LD_BIND = '65536' }), @('solo gl', $new, @{ WGPU_BACKEND = 'gl' }), @('vulkan+dx12', $new, @{ WGPU_BACKEND = 'vulkan,dx12' }), @('vulkan+gl', $new, @{ WGPU_BACKEND = 'vulkan,gl' }))) {
    Swap $v[1]; foreach ($k in $v[2].Keys) { Set-Item "env:$k" $v[2][$k] }
    StartLightDesktop @{}; Start-Sleep -Seconds 12
    foreach ($k in $v[2].Keys) { Remove-Item "env:$k" }
    Row $v[0] 'a los 16 s' -Map
    Write-Host "    módulos: $((Mine).Modules | Where-Object { $_.ModuleName -match 'vulkan|d3d|gallium|opengl|dxgi|warp|lvp' } | ForEach-Object ModuleName)"
}
Finish
